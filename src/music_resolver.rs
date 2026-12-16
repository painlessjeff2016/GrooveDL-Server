use axum::{extract::State,http::{HeaderMap,StatusCode},routing::post,Json,Router};
use serde::Deserialize;
use serde_json::{json,Value};
use sqlx::SqlitePool;
use std::time::Duration;
use crate::{auth::identity,youtube::valid_id};
static GATE:tokio::sync::Mutex<()>=tokio::sync::Mutex::const_new(());
#[derive(Deserialize)]
struct Input{ids:Vec<String>}
fn text(v:&Value)->String{
 v["runs"].as_array().map(|runs|runs.iter().filter_map(|r|r["text"].as_str()).collect::<Vec<_>>().join("")).unwrap_or_else(||v["simpleText"].as_str().unwrap_or("").to_owned())
}
fn find_track(v:&Value,id:&str)->Option<Value>{
 if let Some(p)=v.get("playlistPanelVideoRenderer"){
  if p["videoId"].as_str()==Some(id){
   let title=text(&p["title"]);
   let mut artists=Vec::<String>::new();let mut album=String::new();
   for field in ["longBylineText","shortBylineText"]{
    if let Some(runs)=p[field]["runs"].as_array(){for r in runs{
     let name=r["text"].as_str().unwrap_or("").trim();
     let endpoint=&r["navigationEndpoint"]["browseEndpoint"];
     let page=endpoint["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"].as_str().unwrap_or("");
     let browse=endpoint["browseId"].as_str().unwrap_or("");
     if name.is_empty(){continue;}
     if page=="MUSIC_PAGE_TYPE_ARTIST"||page=="MUSIC_PAGE_TYPE_USER_CHANNEL"{
      if page=="MUSIC_PAGE_TYPE_ARTIST"&&!artists.iter().any(|x|x==name){artists.push(name.to_owned());}
     }else if (page=="MUSIC_PAGE_TYPE_ALBUM"||browse.starts_with("MPRE"))&&album.is_empty(){album=name.to_owned();}
    }}
   }
   if !title.is_empty()&&(!artists.is_empty()||!album.is_empty()){
    return Some(json!({"title":title.chars().take(150).collect::<String>(),"artist":artists.join(", "),"artists":artists,"album":album,"metadata_source":"youtube_music"}));
   }
  }
 }
 match v{
  Value::Object(map)=>map.values().find_map(|child|find_track(child,id)),
  Value::Array(items)=>items.iter().find_map(|child|find_track(child,id)),
  _=>None
 }
}
async fn resolve(State(db):State<SqlitePool>,headers:HeaderMap,Json(input):Json<Input>)->Result<Json<Value>,StatusCode>{
 let (user,_,role,_)=identity(&db,&headers).await?;
 if role!="admin"{return Err(StatusCode::FORBIDDEN);}
 if input.ids.is_empty()||input.ids.len()>5||input.ids.iter().any(|id|!valid_id(id)){return Err(StatusCode::BAD_REQUEST);}
 let _guard=GATE.try_lock().map_err(|_|StatusCode::TOO_MANY_REQUESTS)?;
 let client=reqwest::Client::builder().timeout(Duration::from_secs(15)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|StatusCode::BAD_GATEWAY)?;
 let mut items=serde_json::Map::new();let mut cached=0;let mut attempted=0;let mut deferred=0;let mut warning="";
 for id in input.ids{
  if items.contains_key(&id){continue;}
  let row:Option<(String,i64)>=sqlx::query_as("SELECT metadata,expires_at FROM music_metadata_cache WHERE user_id=? AND video_id=? AND expires_at>unixepoch()").bind(&user).bind(&id).fetch_optional(&db).await.map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
  if let Some((raw,_))=row{
   let value:Value=crate::exact_json::parse(&raw).map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
   if value.is_object()&&!crate::taste::sensitive(&value){items.insert(id,value);cached+=1;}else{deferred+=1;}
   continue;
  }
  tokio::time::sleep(Duration::from_millis(1100)).await;
  attempted+=1;
  let response=client.post("https://music.youtube.com/youtubei/v1/next")
   .header("Origin","https://music.youtube.com")
   .header("User-Agent","Mozilla/5.0")
   .json(&json!({"context":{"client":{"clientName":"WEB_REMIX","clientVersion":"1.20261201.01.00","hl":"en","gl":"CA"}},"videoId":id,"playlistId":format!("RDAMVM{id}"),"isAudioOnly":true}))
   .send().await;
  let response=match response{Ok(r)=>r,Err(_)=>{warning="Network lookup failed; retry later.";break;}};
  if !response.status().is_success(){warning="YouTube Music rejected the request; lookup stopped.";break;}
  // Limit response size before JSON parsing.
  let mut response=response;let mut body=Vec::new();
  loop{match response.chunk().await{
   Ok(Some(chunk))=>{if body.len()+chunk.len()>4*1024*1024{return Err(StatusCode::BAD_GATEWAY);}body.extend_from_slice(&chunk);}
   Ok(None)=>break,
   Err(_)=>return Err(StatusCode::BAD_GATEWAY)
  }}
  let value:Value=match serde_json::from_slice(&body){Ok(v)=>v,Err(_)=>{warning="Unexpected YouTube Music response.";break;}};
  let found=find_track(&value,&id).filter(|m|m.to_string().len()<=8192);
  let ttl=if found.is_some(){30*86400}else{3600};
  let encoded=found.as_ref().unwrap_or(&Value::Null).to_string();
  sqlx::query("INSERT INTO music_metadata_cache(user_id,video_id,metadata,expires_at) VALUES(?,?,?,unixepoch()+?) ON CONFLICT(user_id,video_id) DO UPDATE SET metadata=excluded.metadata,expires_at=excluded.expires_at").bind(&user).bind(&id).bind(encoded).bind(ttl).execute(&db).await.map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
  if let Some(m)=found{items.insert(id,m);}
 }
 Ok(Json(json!({"items":items,"cached":cached,"attempted":attempted,"deferred":deferred,"warning":warning})))
}
pub fn routes()->Router<SqlitePool>{Router::new().route("/api/v1/import/youtube/music",post(resolve))}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn exact_id_and_structured_credits(){
 let v=json!({"contents":[{"playlistPanelVideoRenderer":{"videoId":"AAAAAAAAAAA","title":{"runs":[{"text":"Wrong"}]},"longBylineText":{"runs":[{"text":"Wrong artist","navigationEndpoint":{"browseEndpoint":{"browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}}]}}},{"playlistPanelVideoRenderer":{"videoId":"BBBBBBBBBBB","title":{"runs":[{"text":"Song"}]},"longBylineText":{"runs":[{"text":"Artist","navigationEndpoint":{"browseEndpoint":{"browseEndpointContextSupportedConfigs":{"browseEndpointContextMusicConfig":{"pageType":"MUSIC_PAGE_TYPE_ARTIST"}}}}},{"text":" • "},{"text":"Album","navigationEndpoint":{"browseEndpoint":{"browseId":"MPREexample"}}}]}}}]});
 let m=find_track(&v,"BBBBBBBBBBB").unwrap();assert_eq!(m["artist"],"Artist");assert_eq!(m["album"],"Album");assert!(find_track(&v,"CCCCCCCCCCC").is_none());
 }
 #[test]fn never_infer_artist_from_plain_channel(){
 let v=json!({"playlistPanelVideoRenderer":{"videoId":"AAAAAAAAAAA","title":{"runs":[{"text":"Song"}]},"longBylineText":{"runs":[{"text":"Uploader"}]}}});assert!(find_track(&v,"AAAAAAAAAAA").is_none());
 }
}
