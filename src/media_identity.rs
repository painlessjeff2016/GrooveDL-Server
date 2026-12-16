use axum::{extract::{State,Query,DefaultBodyLimit},http::{HeaderMap,StatusCode},routing::{get,post},Router,Json,response::Response};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sqlx::{SqlitePool,FromRow};
use crate::auth::identity;
type Reply=Result<Response,StatusCode>;
fn internal<E>(_:E)->StatusCode{StatusCode::INTERNAL_SERVER_ERROR}
#[derive(Debug,Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct MediaRef{pub provider:String,pub kind:String,pub id:String}
impl MediaRef{
 pub fn valid(&self)->bool{
 match self.provider.as_str(){
 "youtube"=>self.kind=="track"&&crate::youtube::valid_id(&self.id),
 "tido"=>matches!(self.kind.as_str(),"track"|"artist"|"album")&&!self.id.is_empty()&&self.id.len()<=240&&self.id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._:-".contains(&b)),
 _=>false
 }}
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mutation{source:MediaRef,#[serde(deserialize_with="required_target")] target:Option<MediaRef>,base_revision:i64}
fn required_target<'de,D:serde::Deserializer<'de>>(d:D)->Result<Option<MediaRef>,D::Error>{Option::<MediaRef>::deserialize(d)}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lookup{sources:Vec<MediaRef>}
#[derive(Deserialize)]
struct Pull{#[serde(default)]after:i64}
#[derive(FromRow)]
struct Mapping{source_id:String,target_id:Option<String>,revision:i64}
impl Mapping{
 fn wire(&self)->Value{json!({"source":{"provider":"youtube","kind":"track","id":self.source_id},"target":self.target_id.as_ref().map(|id|json!({"provider":"tido","kind":"track","id":id})),"state":if self.target_id.is_some(){"user_confirmed"}else{"unmapped"},"revision":self.revision})}
}
fn source_valid(r:&MediaRef)->bool{r.valid()&&r.provider=="youtube"&&r.kind=="track"}
fn target_valid(r:&MediaRef)->bool{r.valid()&&r.provider=="tido"&&r.kind=="track"}
async fn set(State(db):State<SqlitePool>,headers:HeaderMap,Json(m):Json<Mutation>)->Reply{
 let (user,_,_,_)=identity(&db,&headers).await?;
 if !source_valid(&m.source)||m.target.as_ref().is_some_and(|r|!target_valid(r))||m.base_revision<0{return Err(StatusCode::BAD_REQUEST);}
 let mut tx=db.begin().await.map_err(internal)?;
 sqlx::query("UPDATE users SET id=id WHERE id=?").bind(&user).execute(&mut *tx).await.map_err(internal)?;
 let old=sqlx::query_as::<_,Mapping>("SELECT source_id,target_id,revision FROM media_mappings WHERE user_id=? AND source_id=?").bind(&user).bind(&m.source.id).fetch_optional(&mut *tx).await.map_err(internal)?;
 let target=m.target.as_ref().map(|t|t.id.clone());
 if let Some(ref row)=old{if row.target_id==target{return crate::sync_response::encode(json!({"status":"unchanged","mapping":row.wire()}));}}
 if old.as_ref().map(|r|r.revision).unwrap_or(0)!=m.base_revision||old.is_none()&&target.is_none(){
 return crate::sync_response::encode(json!({"status":"conflict","current":old.as_ref().map(Mapping::wire)}));
 }
 let rev=sqlx::query("INSERT INTO media_mapping_changes(user_id,source_id,target_id) VALUES(?,?,?)").bind(&user).bind(&m.source.id).bind(&target).execute(&mut *tx).await.map_err(internal)?.last_insert_rowid();
 sqlx::query("INSERT INTO media_mappings(user_id,source_id,target_id,revision) VALUES(?,?,?,?) ON CONFLICT(user_id,source_id) DO UPDATE SET target_id=excluded.target_id,revision=excluded.revision").bind(&user).bind(&m.source.id).bind(&target).bind(rev).execute(&mut *tx).await.map_err(internal)?;
 let response=crate::sync_response::encode(json!({"status":"applied","mapping":Mapping{source_id:m.source.id,target_id:target,revision:rev}.wire()}))?;
 tx.commit().await.map_err(internal)?;Ok(response)
}
async fn lookup(State(db):State<SqlitePool>,headers:HeaderMap,Json(p):Json<Lookup>)->Reply{
 let (user,_,_,_)=identity(&db,&headers).await?;
 if p.sources.len()>200||p.sources.iter().any(|r|!source_valid(r)){return Err(StatusCode::BAD_REQUEST);}
 let mut seen=std::collections::HashSet::new();let mut items=Vec::new();
 for s in p.sources{if !seen.insert(s.id.clone()){return Err(StatusCode::BAD_REQUEST);}
 let row=sqlx::query_as::<_,Mapping>("SELECT source_id,target_id,revision FROM media_mappings WHERE user_id=? AND source_id=?").bind(&user).bind(&s.id).fetch_optional(&db).await.map_err(internal)?;
 items.push(json!({"source":s,"mapping":row.as_ref().map(Mapping::wire)}));
 }
 crate::sync_response::encode(json!({"items":items}))
}
async fn changes(State(db):State<SqlitePool>,headers:HeaderMap,Query(p):Query<Pull>)->Reply{
 let (user,_,_,_)=identity(&db,&headers).await?;
 if p.after<0{return Err(StatusCode::BAD_REQUEST);}
 let rows=sqlx::query_as::<_,Mapping>("SELECT source_id,target_id,revision FROM media_mapping_changes WHERE user_id=? AND revision>? ORDER BY revision LIMIT 201").bind(&user).bind(p.after).fetch_all(&db).await.map_err(internal)?;
 let more=rows.len()>200;
 let items:Vec<_>=rows.iter().take(200).map(Mapping::wire).collect();
 let cursor=rows.iter().take(200).last().map(|r|r.revision).unwrap_or(p.after);
 crate::sync_response::encode(json!({"changes":items,"cursor":cursor,"has_more":more}))
}
pub fn routes()->Router<SqlitePool>{Router::new().route("/api/v1/media/mappings/set",post(set)).route("/api/v1/media/mappings/lookup",post(lookup)).route("/api/v1/media/mappings/changes",get(changes)).layer(DefaultBodyLimit::max(128*1024)).layer(axum::middleware::from_fn(crate::sync_response::errors))}
#[cfg(test)]
mod tests{
 use super::*;
 use axum::{body::{Body,to_bytes},http::Request};
 use tower::ServiceExt;
 use sha2::{Digest,Sha256};
 async fn call(app:&Router,token:&str,method:&str,path:&str,body:Value)->(StatusCode,Value){
 let r=app.clone().oneshot(Request::builder().method(method).uri(path).header("authorization",format!("Bearer {}",hex::encode(Sha256::digest(token.as_bytes())))).header("content-type","application/json").body(Body::from(body.to_string())).unwrap()).await.unwrap();
 let s=r.status();let b=to_bytes(r.into_body(),1024*1024).await.unwrap();(s,serde_json::from_slice(&b).unwrap())
 }
 #[tokio::test]
 async fn mapping_is_explicit_reversible_and_private(){
 let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
 sqlx::migrate!().run(&db).await.unwrap();
 for user in ["alice","bob"]{
 sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?,'unused')").bind(user).bind(user).execute(&db).await.unwrap();
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES(?,?,'Test',?)").bind(user).bind(user).bind(hex::encode(Sha256::digest(hex::encode(Sha256::digest(user.as_bytes())).as_bytes()))).execute(&db).await.unwrap();
 }
 let app=routes().with_state(db.clone());let set="/api/v1/media/mappings/set";let lookup="/api/v1/media/mappings/lookup";
 let source=json!({"provider":"youtube","kind":"track","id":"AAAAAAAAAAA"});let target=json!({"provider":"tido","kind":"track","id":"AAAAAAAAAAA"});
 let (_,r)=call(&app,"alice","POST",lookup,json!({"sources":[source.clone()]})).await;assert!(r["items"][0]["mapping"].is_null());
 let (_,r)=call(&app,"alice","POST",set,json!({"source":source.clone(),"target":target.clone(),"base_revision":0})).await;assert_eq!(r["status"],"applied");assert_eq!(r["mapping"]["state"],"user_confirmed");let rev=r["mapping"]["revision"].as_i64().unwrap();
 let (_,r)=call(&app,"alice","POST",set,json!({"source":source.clone(),"target":target.clone(),"base_revision":0})).await;assert_eq!(r["status"],"unchanged");
 let (_,r)=call(&app,"bob","POST",lookup,json!({"sources":[source.clone()]})).await;assert!(r["items"][0]["mapping"].is_null());
 let (s,_)=call(&app,"alice","POST",set,json!({"source":source.clone(),"target":source.clone(),"base_revision":rev})).await;assert_eq!(s,400);
 let (_,r)=call(&app,"alice","POST",set,json!({"source":source.clone(),"target":null,"base_revision":0})).await;assert_eq!(r["status"],"conflict");
 let (_,r)=call(&app,"alice","POST",set,json!({"source":source.clone(),"target":null,"base_revision":rev})).await;assert_eq!(r["mapping"]["state"],"unmapped");assert!(r["mapping"]["target"].is_null());
 let (_,r)=call(&app,"alice","GET","/api/v1/media/mappings/changes",Value::Null).await;assert_eq!(r["changes"].as_array().unwrap().len(),2);
 let (_,r)=call(&app,"bob","GET","/api/v1/media/mappings/changes",Value::Null).await;assert_eq!(r["changes"],json!([]));
 let (s,_)=call(&app,"alice","POST",set,json!({"source":source,"target":{"provider":"tido","kind":"track","id":"https://example.org/token"},"base_revision":rev})).await;assert_eq!(s,400);
 }
}
