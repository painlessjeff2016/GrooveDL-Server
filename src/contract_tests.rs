use axum::{body::{Body,to_bytes},http::{Request,StatusCode},Router};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use tower::ServiceExt;
async fn call(app:&Router,method:&str,path:&str,body:Value)->(StatusCode,Value){
 let req=Request::builder().method(method).uri(path).header("authorization","Bearer contract-token").header("content-type","application/json").body(Body::from(body.to_string())).unwrap();
 let r=app.clone().oneshot(req).await.unwrap();let s=r.status();
 let b=to_bytes(r.into_body(),20*1024*1024).await.unwrap();(s,serde_json::from_slice(&b).unwrap_or(Value::Null))
}
#[tokio::test]
async fn large_collections_paging_replay_and_conflicts(){
 let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
 sqlx::migrate!().run(&db).await.unwrap();
 sqlx::query("INSERT INTO users(id,username,password_hash) VALUES('contract','contract','unused')").execute(&db).await.unwrap();
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES('contract-device','contract','Test',?)").bind(hex::encode(Sha256::digest(b"contract-token"))).execute(&db).await.unwrap();
 let app=crate::favourites::routes().merge(crate::library::routes()).merge(crate::auth::routes()).with_state(db);
 let path="/api/v1/favourites/sync";
 let fixture:Value=serde_json::from_str(include_str!("../tests/fixtures/sync-example.json")).unwrap();
 let (s,first)=call(&app,"POST",path,fixture["create"].clone()).await;assert_eq!(s,StatusCode::OK);assert_eq!(first["results"][0]["status"],"applied");
 for start in (0..601).step_by(100){
 let changes:Vec<_>=(start..(start+100).min(601)).map(|i|json!({"key":format!("track:{i}"),"kind":"track","base_revision":0,"deleted":false,"metadata":{"title":format!("Song {i}")}})).collect();
 let (s,r)=call(&app,"POST",path,json!({"changes":changes})).await;assert_eq!(s,StatusCode::OK);assert!(r["results"].as_array().unwrap().iter().all(|x|x["status"]=="applied"));
 }
 let mut cursor=0;let mut count=0;
 loop{
 let path=format!("/api/v1/favourites/changes?after={cursor}");
 let (s,p)=call(&app,"GET",&path,Value::Null).await;assert_eq!(s,StatusCode::OK);
 let (_,replay)=call(&app,"GET",&path,Value::Null).await;assert_eq!(p,replay);
 count+=p["changes"].as_array().unwrap().len();cursor=p["cursor"].as_i64().unwrap();if p["has_more"]==false{break;}
 }
 assert_eq!(count,602);
 let (_,retry)=call(&app,"POST",path,json!({"changes":[{"key":"track:0","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"Song 0"}}]})).await;assert_eq!(retry["results"][0]["status"],"unchanged");
 let (_,conflict)=call(&app,"POST",path,json!({"changes":[{"key":"track:0","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"Stale edit"}}]})).await;assert_eq!(conflict["results"][0]["status"],"conflict");
 let tracks:Vec<_>=(0..1815).map(|i|json!({"id":format!("entry-{i}"),"title":"Repeated song","youtube_id":"AAAAAAAAAAA"})).collect();
 let playlist=json!({"changes":[{"key":"playlist:test","kind":"playlist","base_revision":0,"deleted":false,"metadata":{"name":"Large playlist","tracks":tracks}}]});
 let (s,p)=call(&app,"POST","/api/v1/library/sync",playlist).await;assert_eq!(s,StatusCode::OK);assert_eq!(p["results"][0]["status"],"applied");
 let (_,p)=call(&app,"GET","/api/v1/library/changes",Value::Null).await;let entries=p["changes"][0]["metadata"]["tracks"].as_array().unwrap();assert_eq!(entries.len(),1815);assert_eq!(entries[1814]["id"],"entry-1814");
}

#[tokio::test]
async fn atomic_validation_mixed_results_and_tombstone_restore(){
 let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
 sqlx::migrate!().run(&db).await.unwrap();
 sqlx::query("INSERT INTO users(id,username,password_hash) VALUES('contract','contract','unused'),('other','other','unused')").execute(&db).await.unwrap();
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES('contract-device','contract','Test',?),('other-device','other','Other','other-hash')").bind(hex::encode(Sha256::digest(b"contract-token"))).execute(&db).await.unwrap();
 let app=crate::favourites::routes().merge(crate::auth::routes()).with_state(db);
 let p="/api/v1/favourites/sync";
 let m=json!({"key":"track:a","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"Song"}});
 let bad=json!({"key":"track:b","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"é".repeat(257)}});
 let (s,_)=call(&app,"POST",p,json!({"changes":[m.clone(),bad]})).await;assert_eq!(s,StatusCode::BAD_REQUEST);
 let (_,page)=call(&app,"GET","/api/v1/favourites/changes",Value::Null).await;assert_eq!(page["changes"],json!([]));
 let (_,r)=call(&app,"POST",p,json!({"changes":[m.clone()]})).await;let rev=r["results"][0]["revision"].as_i64().unwrap();
 let mut stale=m.clone();stale["metadata"]["title"]=json!("Different");
 let mut new=m.clone();new["key"]=json!("track:b");
 let (_,r)=call(&app,"POST",p,json!({"changes":[stale,new]})).await;assert_eq!(r["results"][0]["status"],"conflict");assert_eq!(r["results"][1]["status"],"applied");
 let mut dead=m.clone();dead["base_revision"]=json!(rev);dead["deleted"]=json!(true);dead["metadata"]=json!({});
 let (_,r)=call(&app,"POST",p,json!({"changes":[dead]})).await;let tomb=r["results"][0]["revision"].as_i64().unwrap();
 let mut restore=m;restore["base_revision"]=json!(tomb);
 let (_,r)=call(&app,"POST",p,json!({"changes":[restore]})).await;assert_eq!(r["results"][0]["status"],"applied");
 let (s,_)=call(&app,"DELETE","/api/v1/devices/other-device",Value::Null).await;assert_eq!(s,StatusCode::NOT_FOUND);
 let (s,_)=call(&app,"POST","/api/v1/logout",Value::Null).await;assert_eq!(s,StatusCode::OK);
 let (s,_)=call(&app,"POST","/api/v1/logout",Value::Null).await;assert_eq!(s,StatusCode::UNAUTHORIZED);
 let (s,_)=call(&app,"GET","/api/v1/me",Value::Null).await;assert_eq!(s,StatusCode::UNAUTHORIZED);
}
