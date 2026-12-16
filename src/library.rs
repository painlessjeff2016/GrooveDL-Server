use axum::{extract::{State,Query,DefaultBodyLimit},http::{HeaderMap,StatusCode},routing::{get,post},Json,Router};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sqlx::{SqlitePool,FromRow};
use crate::auth::identity;

type Reply=Result<axum::response::Response,StatusCode>;
fn internal<E>(_:E)->StatusCode{StatusCode::INTERNAL_SERVER_ERROR}
#[derive(Deserialize)]
struct Pull { #[serde(default)] after:i64 }
#[derive(Deserialize)]
struct Mutation { key:String, kind:String, base_revision:i64, deleted:bool, #[serde(deserialize_with="crate::exact_json::deserialize")] metadata:Value, #[serde(default)] convert_legacy:bool }
#[derive(Deserialize)]
struct Push { changes:Vec<Mutation> }
#[derive(FromRow)]
struct Record { library_key:String,kind:String,metadata:String,deleted:bool,revision:i64 }
#[derive(Serialize)]
struct Wire { key:String,kind:String,metadata:Value,deleted:bool,revision:i64,#[serde(skip_serializing_if="Option::is_none")] quarantined:Option<bool> }
impl Record {
    fn wire(self)->Result<Wire,StatusCode>{
        let md:Value=crate::exact_json::parse(&self.metadata).map_err(internal)?;
        let quarantined=!self.deleted&&crate::taste::sensitive(&md);
        Ok(Wire{key:self.library_key,kind:self.kind,metadata:if self.deleted{json!({})}else if quarantined{Value::Null}else{md},deleted:self.deleted,revision:self.revision,quarantined:quarantined.then_some(true)})
    }
}
fn validate(m:&Mutation)->Result<(),StatusCode>{
    if m.convert_legacy&&(m.kind!="preferences"||m.deleted||m.base_revision<=0){return Err(StatusCode::BAD_REQUEST);}
    if crate::taste::sensitive(&m.metadata){return Err(StatusCode::BAD_REQUEST);}
    if m.key.is_empty() || m.key.len()>256 || !m.key.bytes().all(|b|b.is_ascii_alphanumeric()||b":._-".contains(&b))
      || !matches!(m.kind.as_str(),"playlist"|"preferences") || m.base_revision<0 || !m.metadata.is_object() || m.metadata.to_string().len()>8*1024*1024 {
        return Err(StatusCode::BAD_REQUEST);
    }
    if m.kind=="preferences" {
        if m.key!="settings" || m.deleted {return Err(StatusCode::BAD_REQUEST);}
    } else {
        if m.key=="settings" {return Err(StatusCode::BAD_REQUEST);}
        if !m.deleted {
            if !m.metadata.get("name").and_then(Value::as_str).is_some_and(|s|!s.trim().is_empty()&&s.len()<=256) {return Err(StatusCode::BAD_REQUEST);}
            let tracks=m.metadata.get("tracks").and_then(Value::as_array).ok_or(StatusCode::BAD_REQUEST)?;
            if tracks.len()>10000{return Err(StatusCode::BAD_REQUEST);}
            let mut ids=std::collections::HashSet::new();
            for track in tracks {
                let id=track.get("id").and_then(Value::as_str).filter(|s|!s.is_empty()&&s.len()<=256).ok_or(StatusCode::BAD_REQUEST)?;
                if !ids.insert(id)||!track.get("title").and_then(Value::as_str).is_some_and(|s|!s.trim().is_empty()&&s.len()<=512){return Err(StatusCode::BAD_REQUEST);}
            }
        }
    }
    Ok(())
}
async fn pull(State(db):State<SqlitePool>,headers:HeaderMap,Query(p):Query<Pull>)->Reply{
    let (user,_,_,_)=identity(&db,&headers).await?;
    if p.after<0{return Err(StatusCode::BAD_REQUEST);}
    let rows=sqlx::query_as::<_,Record>("SELECT library_key,kind,metadata,deleted,revision FROM library_changes WHERE user_id=? AND revision>? ORDER BY revision LIMIT 3").bind(user).bind(p.after).fetch_all(&db).await.map_err(internal)?;
    let more=rows.len()>2;
    let changes=rows.into_iter().take(2).map(Record::wire).collect::<Result<Vec<_>,_>>()?;
    let cursor=changes.last().map(|c|c.revision).unwrap_or(p.after);
    crate::sync_response::encode(json!({"changes":changes,"cursor":cursor,"has_more":more}))
}
async fn list(State(db):State<SqlitePool>,headers:HeaderMap,Query(p):Query<Pull>)->Reply{
    let (user,_,_,_)=identity(&db,&headers).await?;
    if p.after<0{return Err(StatusCode::BAD_REQUEST);}
    let rows=sqlx::query_as::<_,Record>("SELECT library_key,kind,metadata,deleted,revision FROM library WHERE user_id=? AND deleted=0 AND revision>? ORDER BY revision LIMIT 3").bind(&user).bind(p.after).fetch_all(&db).await.map_err(internal)?;
    let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM library WHERE user_id=? AND deleted=0").bind(user).fetch_one(&db).await.map_err(internal)?;
    let more=rows.len()>2;
    let items=rows.into_iter().take(2).map(Record::wire).collect::<Result<Vec<_>,_>>()?;
    let cursor=items.last().map(|c|c.revision).unwrap_or(p.after);
    crate::sync_response::encode(json!({"items":items,"count":count,"cursor":cursor,"has_more":more}))
}
async fn push(State(db):State<SqlitePool>,headers:HeaderMap,Json(p):Json<Push>)->Reply{
    let (user,_,_,_)=identity(&db,&headers).await?;
    if p.changes.len()>10{return Err(StatusCode::BAD_REQUEST);}
    let mut keys=std::collections::HashSet::new();
    for m in &p.changes {validate(m)?;if !keys.insert(&m.key){return Err(StatusCode::BAD_REQUEST);}}
    let mut tx=db.begin().await.map_err(internal)?;
    // Acquire SQLite's writer lock before reading current revisions.
    sqlx::query("UPDATE users SET id=id WHERE id=?").bind(&user).execute(&mut *tx).await.map_err(internal)?;
    let mut results=Vec::new();
    for m in p.changes{
        let current=sqlx::query_as::<_,Record>("SELECT library_key,kind,metadata,deleted,revision FROM library WHERE user_id=? AND library_key=?").bind(&user).bind(&m.key).fetch_optional(&mut *tx).await.map_err(internal)?;
        let revision=current.as_ref().map(|r|r.revision).unwrap_or(0);
        let metadata=if m.deleted {json!({})}else{m.metadata};
        if let Some(r)=current.as_ref(){
            let old:Value=crate::exact_json::parse(&r.metadata).map_err(internal)?;
            if !crate::taste::sensitive(&old) && r.kind==m.kind && r.deleted==m.deleted && crate::taste::equal(&old,&metadata){
                results.push(json!({"key":m.key,"status":"unchanged","revision":revision}));continue;
            }
        }
        if revision!=m.base_revision || current.as_ref().is_some_and(|r|r.kind!=m.kind) || (current.is_none()&&m.deleted){
            let wire=current.map(Record::wire).transpose()?;
            results.push(json!({"key":m.key,"status":"conflict","current":wire}));continue;
        }
        let old:Option<Value>=current.as_ref().filter(|r|!r.deleted).map(|r|crate::exact_json::parse(&r.metadata)).transpose().map_err(internal)?;
        if old.as_ref().is_some_and(crate::taste::sensitive){return Err(StatusCode::BAD_REQUEST);}
        if m.kind=="preferences" && !m.deleted {
            if m.convert_legacy {
                if !old.as_ref().is_some_and(|v|crate::taste::convert_legacy(v,&metadata,false)){return Err(StatusCode::BAD_REQUEST);}
            }else if !crate::taste::accept_preferences(old.as_ref(),&metadata){return Err(StatusCode::BAD_REQUEST);}
        }
        let encoded=metadata.to_string();
        let result=sqlx::query("INSERT INTO library_changes(user_id,library_key,kind,metadata,deleted) VALUES(?,?,?,?,?)").bind(&user).bind(&m.key).bind(&m.kind).bind(&encoded).bind(m.deleted).execute(&mut *tx).await.map_err(internal)?;
        let revision=result.last_insert_rowid();
        sqlx::query("INSERT INTO library(user_id,library_key,kind,metadata,deleted,revision) VALUES(?,?,?,?,?,?) ON CONFLICT(user_id,library_key) DO UPDATE SET metadata=excluded.metadata,deleted=excluded.deleted,revision=excluded.revision")
            .bind(&user).bind(&m.key).bind(&m.kind).bind(&encoded).bind(m.deleted).bind(revision).execute(&mut *tx).await.map_err(internal)?;
        results.push(json!({"key":m.key,"status":"applied","revision":revision}));
    }
    let response=crate::sync_response::encode(json!({"results":results}))?;
    tx.commit().await.map_err(internal)?;
    Ok(response)
}
pub fn routes()->Router<SqlitePool>{
    Router::new().route("/api/v1/library",get(list))
        .route("/api/v1/library/changes",get(pull))
        .route("/api/v1/library/sync",post(push))
        .layer(DefaultBodyLimit::max(10*1024*1024))
        .layer(axum::middleware::from_fn(crate::sync_response::errors))
}
#[cfg(test)]
mod tests{
    use super::*;
    use axum::{body::{Body,to_bytes},http::Request};
    use tower::ServiceExt;
    use sha2::{Sha256,Digest};
    async fn call(db:&SqlitePool,method:&str,path:&str,token:&str,body:Value)->(StatusCode,Value){
        let req=Request::builder().method(method).uri(path).header("authorization",format!("Bearer {token}")).header("content-type","application/json").body(Body::from(body.to_string())).unwrap();
        let response=routes().with_state(db.clone()).oneshot(req).await.unwrap();
        let status=response.status();
        let data=to_bytes(response.into_body(),1024*1024).await.unwrap();
        (status,crate::exact_json::parse(std::str::from_utf8(&data).unwrap()).unwrap_or(Value::Null))
    }
    #[tokio::test]
    async fn restore_conflict_deletion_and_isolation(){
        let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!().run(&db).await.unwrap();
        for (user,token) in [("alice","6666666666666666666666666666666666666666666666666666666666666666"),("bob","7777777777777777777777777777777777777777777777777777777777777777")]{
            sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?,'unused')").bind(user).bind(user).execute(&db).await.unwrap();
            sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES(?,?,'Test',?)").bind(user).bind(user).bind(hex::encode(Sha256::digest(token.as_bytes()))).execute(&db).await.unwrap();
        }
        let path="/api/v1/library/sync";
        let add=json!({"changes":[{"key":"playlist:example","kind":"playlist","base_revision":0,"deleted":false,"metadata":{"name":"Example","tracks":[{"id":"one","title":"First"},{"id":"two","title":"Second"}]}}]});
        let (s,r)=call(&db,"POST",path,"6666666666666666666666666666666666666666666666666666666666666666",add.clone()).await;
        assert_eq!(s,StatusCode::OK);assert_eq!(r["results"][0]["status"],"applied");
        let rev=r["results"][0]["revision"].as_i64().unwrap();
        let (_,r)=call(&db,"POST",path,"6666666666666666666666666666666666666666666666666666666666666666",add.clone()).await;assert_eq!(r["results"][0]["status"],"unchanged");
        let (_,r)=call(&db,"POST",path,"6666666666666666666666666666666666666666666666666666666666666666",json!({"changes":[]})).await;assert_eq!(r["results"].as_array().unwrap().len(),0);
        let (_,r)=call(&db,"GET","/api/v1/library/changes?after=0","6666666666666666666666666666666666666666666666666666666666666666",Value::Null).await;assert_eq!(r["changes"].as_array().unwrap().len(),1);
        let (_,r)=call(&db,"GET","/api/v1/library","7777777777777777777777777777777777777777777777777777777777777777",Value::Null).await;assert_eq!(r["count"],0);
        let (_,r)=call(&db,"POST",path,"6666666666666666666666666666666666666666666666666666666666666666",json!({"changes":[{"key":"playlist:example","kind":"playlist","base_revision":rev,"deleted":false,"metadata":{"name":"Renamed","tracks":[{"id":"two","title":"Second"},{"id":"one","title":"First"}]}}]})).await;
        assert_eq!(r["results"][0]["status"],"applied");
        let rev=r["results"][0]["revision"].as_i64().unwrap();
        let (_,r)=call(&db,"GET","/api/v1/library","6666666666666666666666666666666666666666666666666666666666666666",Value::Null).await;
        assert_eq!(r["items"][0]["metadata"]["tracks"][0]["id"],"two");
        let (_,r)=call(&db,"POST",path,"6666666666666666666666666666666666666666666666666666666666666666",json!({"changes":[{"key":"playlist:example","kind":"playlist","base_revision":rev,"deleted":true,"metadata":{}}]})).await;
        assert_eq!(r["results"][0]["status"],"applied");
        let (_,r)=call(&db,"POST",path,"6666666666666666666666666666666666666666666666666666666666666666",add).await;assert_eq!(r["results"][0]["status"],"conflict");
        let (_,r)=call(&db,"GET",&format!("/api/v1/library/changes?after={rev}"),"6666666666666666666666666666666666666666666666666666666666666666",Value::Null).await;assert_eq!(r["changes"][0]["deleted"],true);
        let (_,r)=call(&db,"GET","/api/v1/library","6666666666666666666666666666666666666666666666666666666666666666",Value::Null).await;assert_eq!(r["count"],0);
        let settings=json!({"changes":[{"key":"settings","kind":"preferences","base_revision":0,"deleted":false,"metadata":{"schema_version":1,"quality_intent":"lossless_preferred"}}]});
        let (s,r)=call(&db,"POST",path,"6666666666666666666666666666666666666666666666666666666666666666",settings).await;
        assert_eq!(s,StatusCode::OK);assert_eq!(r["results"][0]["status"],"applied");
        let (_,r)=call(&db,"GET","/api/v1/library","7777777777777777777777777777777777777777777777777777777777777777",Value::Null).await;assert_eq!(r["count"],0);
        assert_eq!(call(&db,"GET","/api/v1/library","invalid",Value::Null).await.0,StatusCode::UNAUTHORIZED);
    }
}
