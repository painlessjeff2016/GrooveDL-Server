use axum::{extract::{State,Query,DefaultBodyLimit},http::{HeaderMap,StatusCode},routing::{get,post},Router,Json,response::Response};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sqlx::SqlitePool;
use crate::{auth::identity,media_identity::MediaRef,sync_response::encode};
type Reply=Result<Response,StatusCode>;
fn internal<E>(_:E)->StatusCode{StatusCode::INTERNAL_SERVER_ERROR}
#[derive(Debug,Clone,Deserialize,Serialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Event{event_id:String,installation_id:String,track:MediaRef,at_ms:i64,heard_ms:i64,#[serde(deserialize_with="required_duration")] duration_ms:Option<i64>,qualification_version:i64,#[serde(default,deserialize_with="nonnull_provenance",skip_serializing_if="Option::is_none")] provenance:Option<String>}
// Missing provenance is allowed for v1; explicitly null is never valid.
fn nonnull_provenance<'de,D:serde::Deserializer<'de>>(d:D)->Result<Option<String>,D::Error>{String::deserialize(d).map(Some)}
fn required_duration<'de,D:serde::Deserializer<'de>>(d:D)->Result<Option<i64>,D::Error>{Option::<i64>::deserialize(d)}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch{events:Vec<Event>}
#[derive(Deserialize)]
struct Pull{#[serde(default)]after:i64}
fn uuid(s:&str)->bool{uuid::Uuid::parse_str(s).is_ok_and(|id|id.get_version_num()==4&&id.get_variant()==uuid::Variant::RFC4122&&id.to_string()==s)}
fn valid(e:&Event,now:i64)->bool{
 if !uuid(&e.event_id)||!uuid(&e.installation_id)||!e.track.valid()||e.track.provider!="tido"||e.track.kind!="track"||e.at_ms<=0||e.at_ms>now.saturating_add(86400000)||e.heard_ms<=0||e.heard_ms>86400000{return false;}
 match (e.qualification_version,e.provenance.as_deref(),e.duration_ms){
 // Original server draft, retained for exact replay and reading existing installations.
 (1,None,Some(d)) if (1..=86400000).contains(&d)=>e.heard_ms>=30000.min((d+1)/2),
 (2,Some("measured"),Some(d)) if (1..=86400000).contains(&d)=>e.heard_ms>=30000.min(1000.max(d/2)),
 (2,Some("measured"),None)=>e.heard_ms>=30000,
 // Historical Android tracker emitted a qualified event but did not preserve player duration.
 (2,Some("legacy_qualified"),None)=>e.heard_ms>=1000,
 _=>false
 }
}
async fn append(State(db):State<SqlitePool>,headers:HeaderMap,Json(batch):Json<Batch>)->Reply{
 let (user,_,_,_)=identity(&db,&headers).await?;
 let now=sqlx::query_scalar::<_,i64>("SELECT unixepoch()*1000").fetch_one(&db).await.map_err(internal)?;
 let mut seen=std::collections::HashSet::new();
 if batch.events.len()>100||batch.events.iter().any(|e|!valid(e,now)||!seen.insert(e.event_id.clone())){return Err(StatusCode::BAD_REQUEST);}
 let mut tx=db.begin().await.map_err(internal)?;
 sqlx::query("UPDATE users SET id=id WHERE id=?").bind(&user).execute(&mut *tx).await.map_err(internal)?;
 let mut results=Vec::new();
 for e in batch.events{
 let old=sqlx::query_as::<_,(i64,Option<String>)>("SELECT revision,event_json FROM listening_events WHERE user_id=? AND event_id=?").bind(&user).bind(&e.event_id).fetch_optional(&mut *tx).await.map_err(internal)?;
 if let Some((rev,raw))=old{
 let status=match raw{None=>"deleted",Some(raw)=>{let previous:Event=serde_json::from_str(&raw).map_err(internal)?;if previous==e{"unchanged"}else{"conflict"}}};
 results.push(json!({"event_id":e.event_id,"status":status,"revision":rev}));continue;
 }
 let raw=serde_json::to_string(&e).map_err(internal)?;
 let rev=sqlx::query("INSERT INTO listening_changes(user_id,event_id,event_json) VALUES(?,?,?)").bind(&user).bind(&e.event_id).bind(&raw).execute(&mut *tx).await.map_err(internal)?.last_insert_rowid();
 sqlx::query("INSERT INTO listening_events(user_id,event_id,event_json,revision) VALUES(?,?,?,?)").bind(&user).bind(&e.event_id).bind(raw).bind(rev).execute(&mut *tx).await.map_err(internal)?;
 results.push(json!({"event_id":e.event_id,"status":"applied","revision":rev}));
 }
 let response=encode(json!({"results":results}))?;tx.commit().await.map_err(internal)?;Ok(response)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Remove{event_ids:Vec<String>}
async fn remove(State(db):State<SqlitePool>,headers:HeaderMap,Json(p):Json<Remove>)->Reply{
 let (user,_,_,_)=identity(&db,&headers).await?;
 let mut seen=std::collections::HashSet::new();
 if p.event_ids.len()>100||p.event_ids.iter().any(|id|!uuid(id)||!seen.insert(id.clone())){return Err(StatusCode::BAD_REQUEST);}
 let mut tx=db.begin().await.map_err(internal)?;
 sqlx::query("UPDATE users SET id=id WHERE id=?").bind(&user).execute(&mut *tx).await.map_err(internal)?;
 let mut results=Vec::new();
 for id in p.event_ids{
 let old=sqlx::query_as::<_,(i64,Option<String>)>("SELECT revision,event_json FROM listening_events WHERE user_id=? AND event_id=?").bind(&user).bind(&id).fetch_optional(&mut *tx).await.map_err(internal)?;
 if let Some((rev,None))=old{results.push(json!({"event_id":id,"status":"deleted","revision":rev}));continue;}
 // Reserve even an unknown UUID: an offline replay must not resurrect explicitly deleted history.
 // Scrub old journal payloads while keeping revision positions for existing cursors.
 sqlx::query("UPDATE listening_changes SET event_json=NULL WHERE user_id=? AND event_id=?").bind(&user).bind(&id).execute(&mut *tx).await.map_err(internal)?;
 let rev=sqlx::query("INSERT INTO listening_changes(user_id,event_id,event_json) VALUES(?,?,NULL)").bind(&user).bind(&id).execute(&mut *tx).await.map_err(internal)?.last_insert_rowid();
 sqlx::query("INSERT INTO listening_events(user_id,event_id,event_json,revision) VALUES(?,?,NULL,?) ON CONFLICT(user_id,event_id) DO UPDATE SET event_json=NULL,revision=excluded.revision").bind(&user).bind(&id).bind(rev).execute(&mut *tx).await.map_err(internal)?;
 results.push(json!({"event_id":id,"status":"deleted","revision":rev}));
 }
 let response=encode(json!({"results":results}))?;tx.commit().await.map_err(internal)?;Ok(response)
}
async fn changes(State(db):State<SqlitePool>,headers:HeaderMap,Query(p):Query<Pull>)->Reply{
 let (user,_,_,_)=identity(&db,&headers).await?;
 if p.after<0{return Err(StatusCode::BAD_REQUEST);}
 let rows=sqlx::query_as::<_,(i64,String,Option<String>)>("SELECT revision,event_id,event_json FROM listening_changes WHERE user_id=? AND revision>? ORDER BY revision LIMIT 201").bind(user).bind(p.after).fetch_all(&db).await.map_err(internal)?;
 let more=rows.len()>200;let mut cursor=p.after;let mut changes=Vec::new();
 for (rev,id,raw) in rows.into_iter().take(200){
 let event=raw.map(|s|serde_json::from_str::<Event>(&s)).transpose().map_err(internal)?;
 changes.push(json!({"revision":rev,"event_id":id,"deleted":event.is_none(),"event":event}));cursor=rev;
 }
 encode(json!({"changes":changes,"cursor":cursor,"has_more":more}))
}
pub fn routes()->Router<SqlitePool>{Router::new().route("/api/v1/history/append",post(append)).route("/api/v1/history/delete",post(remove)).route("/api/v1/history/changes",get(changes)).layer(DefaultBodyLimit::max(256*1024)).layer(axum::middleware::from_fn(crate::sync_response::errors))}
