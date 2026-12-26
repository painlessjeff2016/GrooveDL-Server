use axum::{extract::{State,Request},http::{StatusCode,HeaderMap,HeaderValue,header},middleware::Next,response::{Response,IntoResponse},routing::get,Router,Json};
use serde::{Serialize,Deserialize};
use serde_json::json;
use sqlx::SqlitePool;
use std::{path::Path,io::{self,Write}};
use uuid::Uuid;
pub const DEPLOYMENT:&str="x-groovedl-deployment";
pub const GENERATION:&str="x-groovedl-generation";
pub const ACCOUNT:&str="x-groovedl-account";
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Dataset{pub deployment_id:UuidString,pub generation:UuidString}
type UuidString=String;
fn valid(s:&str)->bool{Uuid::parse_str(s).is_ok_and(|id|id.get_version_num()==4&&id.get_variant()==uuid::Variant::RFC4122&&id.to_string()==s)}
impl Dataset{
 pub fn fresh()->Self{Self{deployment_id:Uuid::new_v4().to_string(),generation:Uuid::new_v4().to_string()}}
 pub fn load(path:&Path)->io::Result<Self>{
  let raw=std::fs::read_to_string(path)?;
  let mut parts=raw.split_whitespace();
  let deployment_id=parts.next().unwrap_or("").to_owned();
  let generation=parts.next().unwrap_or("").to_owned();
  if !valid(&deployment_id)||!valid(&generation)||parts.next().is_some(){return Err(io::Error::new(io::ErrorKind::InvalidData,"invalid dataset identity file"));}
  Ok(Self{deployment_id,generation})
 }
 pub fn load_or_create(path:&Path)->io::Result<Self>{
  match Self::load(path){Ok(id)=>Ok(id),Err(e) if e.kind()==io::ErrorKind::NotFound=>{
   let id=Self::fresh();let mut f=std::fs::OpenOptions::new().create_new(true).write(true).open(path)?;
   writeln!(f,"{} {}",id.deployment_id,id.generation)?;f.sync_all()?;Ok(id)
  },Err(e)=>Err(e)}
 }
 pub fn headers(&self,headers:&mut HeaderMap){
  headers.insert(DEPLOYMENT,HeaderValue::from_str(&self.deployment_id).expect("UUID"));
  headers.insert(GENERATION,HeaderValue::from_str(&self.generation).expect("UUID"));
  headers.insert(header::CACHE_CONTROL,HeaderValue::from_static("no-store"));
 }
}
async fn discover(State(id):State<Dataset>)->Response{
 let mut response=Json(&id).into_response();id.headers(response.headers_mut());response
}
pub fn routes(id:Dataset)->Router<SqlitePool>{Router::new().route("/api/v1/dataset",get(discover)).with_state(id)}
async fn recovery(State(db):State<SqlitePool>,headers:HeaderMap)->Result<Json<serde_json::Value>,StatusCode>{
 let (user,_,_,_)=crate::auth::identity(&db,&headers).await?;
 if !header_matches(&headers,ACCOUNT,&user){return Err(StatusCode::CONFLICT);}
 Ok(Json(json!({"account_id":user})))
}
// Recovery is deliberately independent of the dataset guard during reset. Its
// cache policy must still cover authentication failures and method fallbacks.
async fn recovery_no_store(req:Request,next:Next)->Response {
 let mut response=next.run(req).await;
 response.headers_mut().insert(header::CACHE_CONTROL,HeaderValue::from_static("no-store"));
 response
}
pub fn recovery_routes()->Router<SqlitePool>{Router::new().route("/api/v1/dataset/recovery",get(recovery)).route_layer(axum::middleware::from_fn(recovery_no_store))}
#[cfg(test)]
#[path="dataset_tests.rs"]
mod tests;
#[derive(Clone)]
struct Guard{db:SqlitePool,id:Dataset}
fn header_matches(headers:&HeaderMap,name:&str,value:&str)->bool{
 let mut all=headers.get_all(name).iter();
 all.next().and_then(|v|v.to_str().ok())==Some(value)&&all.next().is_none()
}
async fn guard(State(s):State<Guard>,req:Request,next:Next)->Response{
 // Request body is Send but not Sync; borrow only the owned header clone across await.
 let headers=req.headers().clone();
 // Authenticate first: restoration can also invalidate sessions, independently of generation.
 let mut response=match crate::auth::identity(&s.db,&headers).await{
 Err(status)=>{
 (status,Json(json!({"error":{"code":if status==StatusCode::UNAUTHORIZED{"unauthorized"}else{"internal_error"},"message":"Synchronization authentication failed."}}))).into_response()
 },
 Ok((user,_,_,_))=>{
 if (matches!(req.uri().path(),"/api/v1/taste/sanitize"|"/api/v1/export")||!headers.contains_key(header::AUTHORIZATION))&&!header_matches(&headers,ACCOUNT,&user){
 (StatusCode::CONFLICT,Json(json!({"error":{"code":"account_changed","message":"Account changed or account assertion missing. Sign in to the intended account."}}))).into_response()
 }else if !header_matches(&headers,DEPLOYMENT,&s.id.deployment_id)||!header_matches(&headers,GENERATION,&s.id.generation){
 (StatusCode::CONFLICT,Json(json!({"error":{"code":"reset_required","message":"Dataset identity changed or is missing. Stop synchronization and reconcile before retrying."},"dataset":s.id}))).into_response()
 }else{next.run(req).await}
 }
 };
 s.id.headers(response.headers_mut());response
}
pub fn protect(router:Router<SqlitePool>,db:SqlitePool,id:Dataset)->Router<SqlitePool>{
 router.layer(axum::middleware::from_fn_with_state(Guard{db,id},guard))
}
pub fn sync_routes()->Router<SqlitePool>{
 crate::favourites::routes().merge(crate::profiles::routes()).merge(crate::library::routes()).merge(crate::songs::routes()).merge(crate::media_identity::routes()).merge(crate::history::routes())
}
