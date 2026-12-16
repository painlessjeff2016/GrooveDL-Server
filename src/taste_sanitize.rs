use axum::{body::Bytes,extract::{State,DefaultBodyLimit},http::{HeaderMap,StatusCode,header},response::Response,routing::post,Router};
use serde::Deserialize;
use serde_json::{Value,json};
use sqlx::SqlitePool;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request{resource:String,key:String,base_revision:i64,confirmed:bool}
fn invalid<E>(_:E)->StatusCode{StatusCode::UNPROCESSABLE_ENTITY}
fn internal<E>(_:E)->StatusCode{StatusCode::INTERNAL_SERVER_ERROR}
fn parse(raw:&[u8])->Result<Request,StatusCode>{
 // Serde struct deserialization rejects duplicate decoded field names, missing/unknown
 // fields and integer tokens with fractional/exponent syntax, without f64 conversion.
 let r:Request=serde_json::from_slice(raw).map_err(invalid)?;
 if !r.confirmed||r.base_revision<=0{return Err(StatusCode::UNPROCESSABLE_ENTITY)}
 if r.key.is_empty()||r.key.len()>256||!r.key.bytes().all(|b|b.is_ascii_alphanumeric()||b":._-".contains(&b))||!match r.resource.as_str(){"profiles"=>r.key!="active","library"=>r.key=="settings",_=>false}{return Err(StatusCode::BAD_REQUEST)}
 Ok(r)
}
async fn sanitize(State(db):State<SqlitePool>,headers:HeaderMap,body:Bytes)->Result<Response,StatusCode>{
 let (user,_,_,_)=crate::auth::identity(&db,&headers).await?;
 let content=headers.get(header::CONTENT_TYPE).and_then(|x|x.to_str().ok()).unwrap_or("");
 if !content.split(';').next().is_some_and(|x|x.trim().eq_ignore_ascii_case("application/json")){return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)}
 if body.len()>4096{return Err(StatusCode::PAYLOAD_TOO_LARGE)}
 let r=parse(&body)?;
 let (select,insert,update,kind)=if r.resource=="profiles"{
 ("SELECT kind,metadata,deleted,revision FROM profiles WHERE user_id=? AND profile_key=?",
 "INSERT INTO profile_changes(user_id,profile_key,kind,metadata,deleted) VALUES(?,?,?,?,0)",
 "UPDATE profiles SET metadata=?,revision=? WHERE user_id=? AND profile_key=?","profile")
 }else{
 ("SELECT kind,metadata,deleted,revision FROM library WHERE user_id=? AND library_key=?",
 "INSERT INTO library_changes(user_id,library_key,kind,metadata,deleted) VALUES(?,?,?,?,0)",
 "UPDATE library SET metadata=?,revision=? WHERE user_id=? AND library_key=?","preferences")
 };
 let mut tx=db.begin().await.map_err(internal)?;
 sqlx::query("UPDATE users SET id=id WHERE id=?").bind(&user).execute(&mut *tx).await.map_err(internal)?;
 let row:Option<(String,String,bool,i64)>=sqlx::query_as(select).bind(&user).bind(&r.key).fetch_optional(&mut *tx).await.map_err(internal)?;
 let Some((actual,raw,deleted,revision))=row else{return Err(StatusCode::NOT_FOUND)};
 if deleted||actual!=kind{return Err(StatusCode::NOT_FOUND)}
 if revision!=r.base_revision{return Err(StatusCode::CONFLICT)}
 let old:Value=crate::exact_json::parse(&raw).map_err(internal)?;
 if !crate::taste::sensitive(&old){return Err(StatusCode::CONFLICT)}
 let cleaned=crate::taste::cleaned(&old).to_string();
 let rev=sqlx::query(insert).bind(&user).bind(&r.key).bind(kind).bind(&cleaned).execute(&mut *tx).await.map_err(internal)?.last_insert_rowid();
 if rev<=0{return Err(StatusCode::INTERNAL_SERVER_ERROR)}
 sqlx::query(update).bind(&cleaned).bind(rev).bind(&user).bind(&r.key).execute(&mut *tx).await.map_err(internal)?;
 let response=crate::sync_response::encode(json!({"status":"applied","revision":rev}))?;
 tx.commit().await.map_err(internal)?;
 Ok(response)
}
pub fn routes()->Router<SqlitePool>{
 Router::new().route("/api/v1/taste/sanitize",post(sanitize))
 // Reject content type before reading body, then enforce a small extraction cap.
 .layer(DefaultBodyLimit::max(4096))
 .layer(axum::middleware::from_fn(content_type))
 .layer(axum::middleware::from_fn(crate::sync_response::errors))
}
async fn content_type(req:axum::extract::Request,next:axum::middleware::Next)->Result<Response,StatusCode>{
 let ct=req.headers().get(header::CONTENT_TYPE).and_then(|x|x.to_str().ok()).unwrap_or("");
 if !ct.split(';').next().is_some_and(|x|x.trim().eq_ignore_ascii_case("application/json")){return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)}
 Ok(next.run(req).await)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]
 fn shared_raw_request_cases(){
 let cases:Value=serde_json::from_str(include_str!("../tests/fixtures/taste-sanitize-wire-cases.json")).unwrap();
 for c in cases.as_array().unwrap(){
 let status=parse(c["raw"].as_str().unwrap().as_bytes()).map(|_|StatusCode::OK).unwrap_or_else(|e|e);
 assert_eq!(status.as_u16() as u64,c["status"].as_u64().unwrap(),"{}",c["name"]);
 }
 }
}
