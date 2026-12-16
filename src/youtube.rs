use axum::{extract::{State,DefaultBodyLimit},http::{HeaderMap,StatusCode},routing::post,Json,Router};
use serde::Deserialize;
use serde_json::{json,Value};
use sqlx::SqlitePool;
use crate::auth::identity;
use std::collections::{HashMap,HashSet};
type Reply=Result<Json<Value>,StatusCode>;
pub(crate) fn valid_id(s:&str)->bool{s.len()==11&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')}
#[derive(Deserialize)]
struct CsvInput{filename:String,csv:String}
fn parse(input:CsvInput)->Result<Value,StatusCode>{
 let name=input.filename.strip_suffix("-videos.csv").or_else(||input.filename.strip_suffix(".csv")).unwrap_or(&input.filename).trim();
 if name.is_empty()||name.len()>256{return Err(StatusCode::BAD_REQUEST);}
 let mut reader=csv::ReaderBuilder::new().trim(csv::Trim::All).flexible(false).from_reader(input.csv.trim_start_matches('\u{feff}').as_bytes());
 let headers=reader.headers().map_err(|_|StatusCode::BAD_REQUEST)?.clone();
 let index=headers.iter().position(|x|x=="Video ID").ok_or(StatusCode::BAD_REQUEST)?;
 let timestamp=headers.iter().position(|x|x=="Playlist Video Creation Timestamp");
 let mut tracks=Vec::new();let mut unique=HashSet::new();
 for row in reader.records(){
  let row=row.map_err(|_|StatusCode::BAD_REQUEST)?;
  let id=row.get(index).unwrap_or("").trim();
  if row.iter().all(|s|s.trim().is_empty()){continue;}
  if !valid_id(id)||tracks.len()>=10000{return Err(StatusCode::BAD_REQUEST);}
  unique.insert(id.to_owned());
  tracks.push(json!({"youtube_id":id,"added_at":timestamp.and_then(|i|row.get(i)).unwrap_or("")}));
 }
 Ok(json!({"name":name,"unique_count":unique.len(),"tracks":tracks}))
}
fn parse_songs(input:CsvInput)->Result<Value,StatusCode>{
 let mut reader=csv::ReaderBuilder::new().trim(csv::Trim::All).flexible(false).from_reader(input.csv.trim_start_matches('\u{feff}').as_bytes());
 let h=reader.headers().map_err(|_|StatusCode::BAD_REQUEST)?.clone();
 let id=h.iter().position(|s|s=="Video ID").ok_or(StatusCode::BAD_REQUEST)?;
 let title=h.iter().position(|s|s=="Song Title").ok_or(StatusCode::BAD_REQUEST)?;
 let album=h.iter().position(|s|s=="Album Title").ok_or(StatusCode::BAD_REQUEST)?;
 let credits:Vec<usize>=h.iter().enumerate().filter(|(_,s)|s.starts_with("Artist Name ")).map(|(i,_)|i).collect();
 let mut tracks=Vec::new();let mut seen=HashSet::new();let mut duplicates=0;
 for row in reader.records(){
  let row=row.map_err(|_|StatusCode::BAD_REQUEST)?;
  if row.iter().all(|s|s.is_empty()){continue;}
  let video=row.get(id).unwrap_or("");
  if !valid_id(video)||tracks.len()>=50000{return Err(StatusCode::BAD_REQUEST);}
  if !seen.insert(video.to_owned()){duplicates+=1;continue;}
  let raw=row.get(title).unwrap_or("");
  let name=if raw.is_empty(){format!("YouTube: {video}")}else{raw.to_owned()};
  let artists:Vec<&str>=credits.iter().filter_map(|i|row.get(*i)).filter(|s|!s.is_empty()).collect();
  let metadata=json!({"youtube_id":video,"title":name,"album":row.get(album).unwrap_or(""),"artist":artists.join(", "),"artists":artists,"metadata_resolved":!raw.is_empty(),"metadata_source":"youtube_takeout"});
  if metadata.to_string().len()>16384||name.len()>2048{return Err(StatusCode::BAD_REQUEST);}
  tracks.push(metadata);
 }
 Ok(json!({"tracks":tracks,"duplicates":duplicates}))
}
async fn songs_preview(State(db):State<SqlitePool>,headers:HeaderMap,Json(input):Json<CsvInput>)->Reply{
 identity(&db,&headers).await?;Ok(Json(parse_songs(input)?))
}
async fn local_lookup(State(db):State<SqlitePool>,headers:HeaderMap,Json(input):Json<Resolve>)->Reply{
 let (user,_,_,_)=identity(&db,&headers).await?;
 if input.ids.len()>500||input.ids.iter().any(|s|!valid_id(s)){return Err(StatusCode::BAD_REQUEST);}
 let mut builder=sqlx::QueryBuilder::<sqlx::Sqlite>::new("SELECT song_key,metadata FROM songs WHERE deleted=0 AND user_id=");
 builder.push_bind(user);
 if input.ids.is_empty(){return Ok(Json(json!({"items":{}})));}
 builder.push(" AND song_key IN (");
 {let mut separated=builder.separated(",");for id in input.ids{separated.push_bind(format!("youtube:{id}"));}}
 builder.push(")");
 let rows=builder.build_query_as::<(String,String)>().fetch_all(&db).await.map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 let mut items=HashMap::new();
 for (key,raw) in rows{
  let value:Value=crate::exact_json::parse(&raw).map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
  if !crate::taste::sensitive(&value)&&value["metadata_resolved"]!=false{items.insert(key.trim_start_matches("youtube:").to_owned(),value);}
 }
 Ok(Json(json!({"items":items})))
}
async fn preview(State(db):State<SqlitePool>,headers:HeaderMap,Json(input):Json<CsvInput>)->Reply{
 identity(&db,&headers).await?;Ok(Json(parse(input)?))
}
#[derive(Deserialize)]
struct Resolve{ids:Vec<String>}
static LOOKUP:tokio::sync::Semaphore=tokio::sync::Semaphore::const_new(2);
async fn resolve(State(db):State<SqlitePool>,headers:HeaderMap,Json(input):Json<Resolve>)->Reply{
 let (_,_,role,_)=identity(&db,&headers).await?;
 // Shared Google quota is administrator-controlled.
 if role!="admin"{return Err(StatusCode::FORBIDDEN);}
 if input.ids.is_empty()||input.ids.len()>50||input.ids.iter().any(|s|!valid_id(s)){return Err(StatusCode::BAD_REQUEST);}
 let key=std::env::var("GROOVEDL_YOUTUBE_API_KEY").unwrap_or_default();
 if key.trim().is_empty(){return Ok(Json(json!({"configured":false,"items":{}})));}
 let _permit=LOOKUP.try_acquire().map_err(|_|StatusCode::TOO_MANY_REQUESTS)?;
 let client=reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|StatusCode::BAD_GATEWAY)?;
 let ids=input.ids.join(",");
 let response=client.get("https://www.googleapis.com/youtube/v3/videos").query(&[("part","snippet"),("id",ids.as_str()),("key",key.as_str()),("fields","items(id,snippet(title,channelTitle))")]).send().await.map_err(|_|StatusCode::BAD_GATEWAY)?;
 if !response.status().is_success(){return Err(StatusCode::BAD_GATEWAY);}
 let data:Value=response.json().await.map_err(|_|StatusCode::BAD_GATEWAY)?;
 let mut items=HashMap::new();
 if let Some(rows)=data["items"].as_array(){for row in rows{
  if let (Some(id),Some(title))=(row["id"].as_str(),row["snippet"]["title"].as_str()){
   if input.ids.iter().any(|x|x==id)&&!title.trim().is_empty(){
    items.insert(id.to_owned(),json!({"title":title.chars().take(150).collect::<String>(),"channel":row["snippet"]["channelTitle"].as_str().unwrap_or("").chars().take(150).collect::<String>()}));
   }
  }
 }}
 Ok(Json(json!({"configured":true,"items":items})))
}
pub fn routes()->Router<SqlitePool>{Router::new().route("/api/v1/import/youtube/preview",post(preview)).route("/api/v1/import/youtube/resolve",post(resolve)).route("/api/v1/import/youtube/songs",post(songs_preview)).route("/api/v1/import/youtube/local",post(local_lookup)).layer(DefaultBodyLimit::max(8*1024*1024))}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn csv_preserves_order_and_repeats(){
 let p=parse(CsvInput{filename:"Favorite Songs-videos.csv".into(),csv:"Video ID,Playlist Video Creation Timestamp\r\n HJ_GuBpiJb0,2025-06-02T20:05:10+00:00\r\n -WNhpF7NIdw,2025-06-02T20:05:12+00:00\r\nHJ_GuBpiJb0,\r\n".into()}).unwrap();
 assert_eq!(p["name"],"Favorite Songs");assert_eq!(p["unique_count"],2);assert_eq!(p["tracks"].as_array().unwrap().len(),3);assert_eq!(p["tracks"][1]["youtube_id"],"-WNhpF7NIdw");
 }
 #[test]fn music_library_credits_and_missing_title(){
 let p=parse_songs(CsvInput{filename:"music library songs.csv".into(),csv:"Video ID,Song Title,Album Title,Artist Name 1,Artist Name 2\nHJ_GuBpiJb0,Song,Album,Artist A,Artist B\n-WNhpF7NIdw,,,,\n".into()}).unwrap();
 assert_eq!(p["tracks"][0]["artists"],json!(["Artist A","Artist B"]));assert_eq!(p["tracks"][1]["metadata_resolved"],false);
 }
 #[test]fn rejects_invalid_id(){assert!(parse(CsvInput{filename:"x.csv".into(),csv:"Video ID\ninvalid!\n".into()}).is_err());}
 #[test]fn validates_id_format(){assert!(valid_id("not-a-video"));assert!(!valid_id("short"));assert!(!valid_id("HJ_GuBpiJb!"));assert!(!valid_id("HJ_GuBpiJb00"));}
 #[test]fn accepts_large_playlist(){let mut csv="Video ID,Playlist Video Creation Timestamp\n".to_owned();for _ in 0..1815{csv.push_str("HJ_GuBpiJb0,2025-06-02T20:05:10+00:00\n");}assert_eq!(parse(CsvInput{filename:"x.csv".into(),csv}).unwrap()["tracks"].as_array().unwrap().len(),1815);}
}
