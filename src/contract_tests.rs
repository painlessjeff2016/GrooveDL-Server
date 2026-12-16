use axum::{body::{Body,to_bytes},http::{Request,StatusCode},Router};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use tower::ServiceExt;
async fn call(app:&Router,method:&str,path:&str,body:Value)->(StatusCode,Value){
 call_raw(app,method,path,"Bearer 1111111111111111111111111111111111111111111111111111111111111111","application/json",body.to_string(),true).await
}
async fn call_raw(app:&Router,method:&str,path:&str,token:&str,content_type:&str,body:String,capture_success:bool)->(StatusCode,Value){
 let mut builder=Request::builder().method(method).uri(path).header("content-type",content_type);
 if !matches!(path,"/api/v1/login"|"/api/v1/register"){builder=builder.header("authorization",token);}
 let req=builder.body(Body::from(body)).unwrap();
 let r=app.clone().oneshot(req).await.unwrap();let s=r.status();
 let response_type=r.headers().get("content-type").and_then(|v|v.to_str().ok()).unwrap_or("").to_owned();
 let b=to_bytes(r.into_body(),20*1024*1024).await.unwrap();
 if (capture_success||s!=StatusCode::OK) && let Ok(file)=std::env::var("GROOVEDL_CONTRACT_CAPTURE"){
 use std::io::Write;
 let mut f=std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
 writeln!(f,"{}",json!({"method":method,"path":path,"status":s.as_u16(),"content_type":response_type,"raw":String::from_utf8_lossy(&b)})).unwrap();
 }
 (s,crate::exact_json::parse(std::str::from_utf8(&b).unwrap()).unwrap_or(Value::Null))
}
#[tokio::test]
async fn large_collections_paging_replay_and_conflicts(){
 let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
 sqlx::migrate!().run(&db).await.unwrap();
 sqlx::query("INSERT INTO users(id,username,password_hash) VALUES('contract','contract','unused')").execute(&db).await.unwrap();
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES('contract-device','contract','Test',?)").bind(hex::encode(Sha256::digest(b"1111111111111111111111111111111111111111111111111111111111111111"))).execute(&db).await.unwrap();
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
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES('contract-device','contract','Test',?),('other-device','other','Other','other-hash')").bind(hex::encode(Sha256::digest(b"1111111111111111111111111111111111111111111111111111111111111111"))).execute(&db).await.unwrap();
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

async fn fixture_db()->sqlx::SqlitePool{
 let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
 sqlx::migrate!().run(&db).await.unwrap();
 sqlx::query("INSERT INTO users(id,username,password_hash) VALUES('contract','contract','unused'),('other','other','unused')").execute(&db).await.unwrap();
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash,created_at) VALUES('contract-device','contract','Test',?,'2026-01-01 00:00:00'),('other-device','other','Other','other-hash','2026-01-01 00:00:00')").bind(hex::encode(Sha256::digest(b"1111111111111111111111111111111111111111111111111111111111111111"))).execute(&db).await.unwrap();
 db
}
#[tokio::test]
async fn executable_auth_fixtures(){
 let f:Value=serde_json::from_str(include_str!("../tests/fixtures/auth-example.json")).unwrap();
 for c in f["cases"].as_array().unwrap(){
 let db=fixture_db().await;
 match c["setup"].as_str().unwrap(){
 "revoked"=>{sqlx::query("UPDATE devices SET revoked_at=CURRENT_TIMESTAMP WHERE id='contract-device'").execute(&db).await.unwrap();},
 "throttled"=>{sqlx::query("INSERT INTO auth_limits(scope,attempts,expires_at) VALUES('login:user:contract',5,unixepoch()+300)").execute(&db).await.unwrap();},
 "two"|"inactive"=>{sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES('second','contract','Second','second-hash')").execute(&db).await.unwrap();if c["setup"]=="inactive"{sqlx::query("UPDATE devices SET revoked_at=CURRENT_TIMESTAMP WHERE id='second'").execute(&db).await.unwrap();}},
 "valid"=>{},_=>panic!("unknown setup")
 }
 let app=crate::auth::routes().with_state(db);
 let (s,mut result)=call(&app,c["method"].as_str().unwrap(),c["path"].as_str().unwrap(),c["body"].clone()).await;
 assert_eq!(s.as_u16() as u64,c["expected_status"].as_u64().unwrap(),"{}",c["name"]);
 if let Some(expected)=c.get("response"){
 if c["name"]=="devices"{assert!(result[0]["last_seen_at"].is_string());result[0].as_object_mut().unwrap().remove("last_seen_at");}
 assert_eq!(&result,expected,"{}",c["name"]);
 }
 }
}
#[tokio::test]
async fn runtime_contract_capture_and_boundaries(){
 let db=fixture_db().await;
 let app=crate::favourites::routes().merge(crate::profiles::routes()).merge(crate::library::routes()).merge(crate::songs::routes()).merge(crate::auth::routes()).merge(crate::capabilities::routes()).with_state(db);
 for (resource,kind,key,metadata) in [
 ("favourites","track","track:x",json!({"title":"Song"})),
 ("profiles","profile","profile:x",json!({"schema_version":1,"name":"Profile","artist_rules":[],"genre_rules":[]})),
 ("library","playlist","playlist:x",json!({"name":"Playlist","tracks":[]})),
 ("songs","track","youtube:AAAAAAAAAAA",json!({"title":"Song","youtube_id":"AAAAAAAAAAA"}))
 ]{
 let path=format!("/api/v1/{resource}");
 let (s,_)=call(&app,"POST",&format!("{path}/sync"),json!({"changes":[{"key":key,"kind":kind,"base_revision":0,"deleted":false,"metadata":metadata}]})).await;assert_eq!(s,200);
 for suffix in ["","/changes"]{let (s,_)=call(&app,"GET",&format!("{path}{suffix}"),Value::Null).await;assert_eq!(s,200);}
 }
 let (s,_)=call(&app,"GET","/api/v1/capabilities",Value::Null).await;assert_eq!(s,200);
 let (s,_)=call(&app,"DELETE","/api/v1/devices/contract-device",Value::Null).await;assert_eq!(s,200);
}
#[test]
fn int64_and_rust_whitespace_boundaries(){
 let fixture:Value=serde_json::from_str(include_str!("../tests/fixtures/int64-boundaries.json")).unwrap();
 for b in fixture.as_array().unwrap(){
 let parsed=serde_json::from_str::<i64>(b["raw"].as_str().unwrap()).ok().is_some_and(|n|n>=0);
 assert_eq!(parsed,b["valid"].as_bool().unwrap());
 }
 assert!("\u{0085}".trim().is_empty());assert!(!"\u{feff}".trim().is_empty());
}

#[tokio::test]
async fn bounded_conflicts_rollback_and_structured_errors(){
 async fn call(app:&Router,method:&str,path:&str,body:Value)->(StatusCode,Value){
 // Capture errors but avoid dumping multi-megabyte synthetic successful pages.
 call_raw(app,method,path,"Bearer 1111111111111111111111111111111111111111111111111111111111111111","application/json",body.to_string(),false).await
 }
 let db=fixture_db().await;
 let app=crate::library::routes().with_state(db);
 let p="/api/v1/library/sync";
 for i in 0..3{
 let m=json!({"key":format!("playlist:large{i}"),"kind":"playlist","base_revision":0,"deleted":false,"metadata":{"name":"Large","tracks":[],"padding":"x".repeat(7*1024*1024)}});
 let (s,_)=call(&app,"POST",p,json!({"changes":[m]})).await;assert_eq!(s,200);
 }
 let mut changes=vec![json!({"key":"playlist:rollback","kind":"playlist","base_revision":0,"deleted":false,"metadata":{"name":"Rollback","tracks":[]}})];
 for i in 0..3{changes.push(json!({"key":format!("playlist:large{i}"),"kind":"playlist","base_revision":0,"deleted":false,"metadata":{"name":"Conflict","tracks":[]}}));}
 let (s,e)=call(&app,"POST",p,json!({"changes":changes})).await;
 assert_eq!(s,507);assert_eq!(e["error"]["code"],"response_budget_exceeded");
 let (s,page)=call(&app,"GET","/api/v1/library/changes",Value::Null).await;assert_eq!(s,200);assert_eq!(page["changes"].as_array().unwrap().len(),2);assert_eq!(page["has_more"],true);
 let cursor=page["cursor"].as_i64().unwrap();
 let (_,page)=call(&app,"GET",&format!("/api/v1/library/changes?after={cursor}"),Value::Null).await;
 assert_eq!(page["changes"].as_array().unwrap().len(),1);assert_eq!(page["has_more"],false);
 let (s,e)=call(&app,"POST",p,json!({"changes":[{"invalid":true}]})).await;assert_eq!(s,422);assert_eq!(e["error"]["code"],"invalid_json");
 let (s,e)=call(&app,"GET","/api/v1/library?after=-1",Value::Null).await;assert_eq!(s,400);assert_eq!(e["error"]["code"],"invalid_request");
}

#[tokio::test]
async fn sync_error_capture_matrix(){
 let db=fixture_db().await;
 let app=crate::favourites::routes().merge(crate::profiles::routes()).merge(crate::library::routes()).merge(crate::songs::routes()).with_state(db);
 for (resource,request_limit) in [("favourites",1048576),("profiles",1048576),("library",10485760),("songs",2097152)]{
 let p=format!("/api/v1/{resource}");
 let push=format!("{p}/sync");
 for (method,path,token,content_type,body,status,code) in [
 ("GET",p.clone(),"Bearer invalid","application/json",String::new(),401,"unauthorized"),
 ("GET",format!("{p}?after=-1"),"Bearer 1111111111111111111111111111111111111111111111111111111111111111","application/json",String::new(),400,"invalid_request"),
 ("POST",push.clone(),"Bearer 1111111111111111111111111111111111111111111111111111111111111111","application/json","{".into(),400,"invalid_request"),
 ("POST",push.clone(),"Bearer 1111111111111111111111111111111111111111111111111111111111111111","text/plain","{}".into(),415,"unsupported_media_type"),
 ("POST",push.clone(),"Bearer 1111111111111111111111111111111111111111111111111111111111111111","application/json","{\"changes\":[{}]}".into(),422,"invalid_json"),
 ("POST",push.clone(),"Bearer 1111111111111111111111111111111111111111111111111111111111111111","application/json",format!("{{\"changes\":[],\"padding\":\"{}\"}}","x".repeat(request_limit)),413,"body_too_large")
 ]{
 let (s,v)=call_raw(&app,method,&path,token,content_type,body,true).await;
 assert_eq!(s.as_u16(),status,"{resource}: {code}");assert_eq!(v["error"]["code"],code);
 }
 }
}

#[tokio::test]
async fn mapping_contract_capture_paging_and_export(){
 let db=fixture_db().await;
 let app=crate::media_identity::routes().merge(crate::backups::routes()).with_state(db.clone());
 let f:Value=serde_json::from_str(include_str!("../tests/fixtures/media-identity.json")).unwrap();
 let source=f["source"].clone();let target=f["target"].clone();
 let set="/api/v1/media/mappings/set";let lookup="/api/v1/media/mappings/lookup";let changes="/api/v1/media/mappings/changes";
 let (s,r)=call(&app,"POST",set,json!({"source":source,"target":target,"base_revision":0})).await;assert_eq!(s,200);let rev=r["mapping"]["revision"].as_i64().unwrap();
 let (s,_)=call(&app,"POST",set,json!({"source":source,"base_revision":rev})).await;assert_eq!(s,422);
 let (_,r)=call(&app,"POST",lookup,json!({"sources":[source]})).await;assert_eq!(r["items"][0]["mapping"]["target"],target);assert_eq!(r["items"][0]["mapping"]["revision"],rev);
 let (_,r)=call(&app,"GET",changes,Value::Null).await;assert_eq!(r["changes"].as_array().unwrap().len(),1);
 for id in f["invalid_ids"].as_array().unwrap(){
 let (s,_)=call(&app,"POST",set,json!({"source":source,"target":{"provider":"tido","kind":"track","id":id},"base_revision":rev})).await;assert_eq!(s,400);
 }
 for i in 0..204{
 let id=format!("B{i:010}");
 let (s,_)=call(&app,"POST",set,json!({"source":{"provider":"youtube","kind":"track","id":id},"target":target,"base_revision":0})).await;assert_eq!(s,200);
 }
 let (_,r)=call(&app,"POST",set,json!({"source":source,"target":null,"base_revision":0})).await;assert_eq!(r["status"],"conflict");
 let (_,r)=call(&app,"POST",set,json!({"source":source,"target":null,"base_revision":rev})).await;assert_eq!(r["mapping"]["state"],"unmapped");let tomb=r["mapping"]["revision"].as_i64().unwrap();
 let (_,page)=call(&app,"GET",changes,Value::Null).await;assert_eq!(page["changes"].as_array().unwrap().len(),200);assert_eq!(page["has_more"],true);
 let (_,page)=call(&app,"GET",&format!("{changes}?after={}",page["cursor"]),Value::Null).await;assert_eq!(page["changes"].as_array().unwrap().len(),6);assert_eq!(page["has_more"],false);
 let (_,e)=call(&app,"GET","/api/v1/export",Value::Null).await;assert_eq!(e["media_mappings"].as_array().unwrap().len(),204);
 let (_,r)=call(&app,"POST",set,json!({"source":source,"target":target,"base_revision":tomb})).await;assert_eq!(r["status"],"applied");
 let (_,e)=call(&app,"GET","/api/v1/export",Value::Null).await;assert_eq!(e["media_mappings"].as_array().unwrap().len(),205);
 let (s,_)=call_raw(&app,"GET",changes,"Bearer invalid","application/json",String::new(),true).await;assert_eq!(s,401);
 let (s,_)=call(&app,"POST",lookup,json!({"sources":[source,source]})).await;assert_eq!(s,400);
 let (s,_)=call(&app,"GET",&format!("{changes}?after=-1"),Value::Null).await;assert_eq!(s,400);
}

#[tokio::test]
async fn history_retry_privacy_and_paging(){
 let db=fixture_db().await;
 let app=crate::history::routes().merge(crate::backups::routes()).with_state(db.clone());
 let e:Value=serde_json::from_str(include_str!("../tests/fixtures/listening-event.json")).unwrap();
 let p="/api/v1/history/append";let c="/api/v1/history/changes";let d="/api/v1/history/delete";
 let (s,r)=call(&app,"POST",p,json!({"events":[e.clone()]})).await;assert_eq!(s,200);assert_eq!(r["results"][0]["status"],"applied");let rev=r["results"][0]["revision"].clone();
 let (_,r)=call(&app,"POST",p,json!({"events":[e.clone()]})).await;assert_eq!(r["results"][0]["status"],"unchanged");assert_eq!(r["results"][0]["revision"],rev);
 let mut changed=e.clone();changed["heard_ms"]=json!(31000);
 let (_,r)=call(&app,"POST",p,json!({"events":[changed]})).await;assert_eq!(r["results"][0]["status"],"conflict");
 let mut invalid=e.clone();invalid["heard_ms"]=json!(1);
 let (s,_)=call(&app,"POST",p,json!({"events":[invalid]})).await;assert_eq!(s,400);
 for start in [2,102,202]{
 let events:Vec<_>=(start..(start+100).min(206)).map(|i|{let mut v=e.clone();v["event_id"]=json!(format!("00000000-0000-4000-8000-{i:012}"));v}).collect();
 let (s,r)=call(&app,"POST",p,json!({"events":events})).await;assert_eq!(s,200);assert!(r["results"].as_array().unwrap().iter().all(|x|x["status"]=="applied"));
 }
 let (_,page)=call(&app,"GET",c,Value::Null).await;assert_eq!(page["changes"].as_array().unwrap().len(),200);assert_eq!(page["has_more"],true);
 let (_,page)=call(&app,"GET",&format!("{c}?after={}",page["cursor"]),Value::Null).await;assert_eq!(page["changes"].as_array().unwrap().len(),5);
 let (_,r)=call(&app,"POST",d,json!({"event_ids":[e["event_id"]]})).await;assert_eq!(r["results"][0]["status"],"deleted");
 let (_,r)=call(&app,"POST",p,json!({"events":[e.clone()]})).await;assert_eq!(r["results"][0]["status"],"deleted");
 let (_,page)=call(&app,"GET",c,Value::Null).await;assert_eq!(page["changes"][0]["deleted"],true);assert!(page["changes"][0]["event"].is_null());
 let (_,export)=call(&app,"GET","/api/v1/export",Value::Null).await;assert_eq!(export["listening_history"].as_array().unwrap().len(),204);
 let (s,_)=call_raw(&app,"GET",c,"Bearer invalid","application/json",String::new(),true).await;assert_eq!(s,401);
 let (s,_)=call(&app,"GET",&format!("{c}?after=-1"),Value::Null).await;assert_eq!(s,400);
}

#[tokio::test]
async fn android_qualification_fixtures_and_v1_compatibility(){
 let db=fixture_db().await;
 let app=crate::history::routes().with_state(db.clone());
 let base:Value=serde_json::from_str(include_str!("../tests/fixtures/listening-event.json")).unwrap();
 let cases:Value=serde_json::from_str(include_str!("../tests/fixtures/listening-qualification.json")).unwrap();
 let p="/api/v1/history/append";let c="/api/v1/history/changes";
 let mut accepted=0;
 for (i,case) in cases.as_array().unwrap().iter().enumerate(){
 let mut e=base.clone();e["event_id"]=json!(format!("00000000-0000-4000-8000-{:012}",i+100));
 for k in ["duration_ms","heard_ms","provenance"]{e[k]=case[k].clone();}
 let (s,r)=call(&app,"POST",p,json!({"events":[e.clone()]})).await;
 if case["valid"]==true{assert_eq!(s,200,"{}",case["name"]);assert_eq!(r["results"][0]["status"],"applied");accepted+=1;}
 else{assert_eq!(s,400,"{}",case["name"]);}
 }
 let mut absent=base.clone();absent.as_object_mut().unwrap().remove("duration_ms");
 assert_eq!(call(&app,"POST",p,json!({"events":[absent]})).await.0,422);
 let mut legacy_v1=base.clone();legacy_v1["qualification_version"]=json!(1);legacy_v1.as_object_mut().unwrap().remove("provenance");
 legacy_v1["duration_ms"]=json!(1);legacy_v1["heard_ms"]=json!(1);
 let (s,r)=call(&app,"POST",p,json!({"events":[legacy_v1.clone()]})).await;assert_eq!(s,200);assert_eq!(r["results"][0]["status"],"applied");
 let (_,r)=call(&app,"POST",p,json!({"events":[legacy_v1.clone()]})).await;assert_eq!(r["results"][0]["status"],"unchanged");
 let (_,page)=call(&app,"GET",c,Value::Null).await;assert_eq!(page["changes"].as_array().unwrap().len(),accepted+1);assert_eq!(page["changes"][accepted]["event"],legacy_v1);
}
#[tokio::test]
async fn history_isolation_atomicity_and_unknown_delete(){
 let db=fixture_db().await;
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES('other-test','other','Other test',?)").bind(hex::encode(Sha256::digest(b"2222222222222222222222222222222222222222222222222222222222222222"))).execute(&db).await.unwrap();
 let app=crate::history::routes().merge(crate::backups::routes()).with_state(db);
 let e:Value=serde_json::from_str(include_str!("../tests/fixtures/listening-event.json")).unwrap();
 let p="/api/v1/history/append";let c="/api/v1/history/changes";let d="/api/v1/history/delete";
 let mut bad=e.clone();bad["event_id"]=json!("00000000-0000-4000-8000-000000000002");bad["heard_ms"]=json!(1);
 assert_eq!(call(&app,"POST",p,json!({"events":[e.clone(),bad]})).await.0,400);
 assert_eq!(call(&app,"POST",p,json!({"events":[e.clone(),e.clone()]})).await.0,400);
 let (_,page)=call(&app,"GET",c,Value::Null).await;assert_eq!(page["changes"],json!([]));
 let (_,r)=call(&app,"POST",p,json!({"events":[e.clone()]})).await;assert_eq!(r["results"][0]["status"],"applied");
 let (_,page)=call(&app,"GET",c,Value::Null).await;
 let (_,replay)=call(&app,"GET",c,Value::Null).await;assert_eq!(page,replay);
 let (_,other)=call_raw(&app,"GET",c,"Bearer 2222222222222222222222222222222222222222222222222222222222222222","application/json",String::new(),true).await;assert_eq!(other["changes"],json!([]));
 let (_,other)=call_raw(&app,"GET","/api/v1/export","Bearer 2222222222222222222222222222222222222222222222222222222222222222","application/json",String::new(),true).await;assert_eq!(other["listening_history"],json!([]));
 // Other account deletion reserves only its own UUID.
 let (_,r)=call_raw(&app,"POST",d,"Bearer 2222222222222222222222222222222222222222222222222222222222222222","application/json",json!({"event_ids":[e["event_id"]]}).to_string(),true).await;assert_eq!(r["results"][0]["status"],"deleted");
 let (_,own)=call(&app,"GET",c,Value::Null).await;assert_eq!(own["changes"][0]["event"],e);
 let unknown="00000000-0000-4000-8000-000000000003";
 let (_,r)=call(&app,"POST",d,json!({"event_ids":[unknown]})).await;
 let (_,retry)=call(&app,"POST",d,json!({"event_ids":[unknown]})).await;assert_eq!(r,retry);
 let mut delayed=e.clone();delayed["event_id"]=json!(unknown);
 let (_,r)=call(&app,"POST",p,json!({"events":[delayed]})).await;assert_eq!(r["results"][0]["status"],"deleted");
 let (_,r)=call(&app,"POST",d,json!({"event_ids":[e["event_id"]]})).await;
 let (_,retry)=call(&app,"POST",d,json!({"event_ids":[e["event_id"]]})).await;assert_eq!(r,retry);
 let (_,page)=call(&app,"GET",c,Value::Null).await;assert!(page["changes"].as_array().unwrap().iter().all(|v|v["event"].is_null()));
 let (_,export)=call(&app,"GET","/api/v1/export",Value::Null).await;assert_eq!(export["listening_history"],json!([]));
}

#[tokio::test]
async fn history_provenance_presence_matches_contract(){
 let db=fixture_db().await;
 let app=crate::history::routes().with_state(db);
 let v2:Value=serde_json::from_str(include_str!("../tests/fixtures/listening-event.json")).unwrap();
 let mut v1=v2.clone();v1["qualification_version"]=json!(1);v1.as_object_mut().unwrap().remove("provenance");
 let p="/api/v1/history/append";let c="/api/v1/history/changes";
 let (s,r)=call(&app,"POST",p,json!({"events":[v1.clone()]})).await;assert_eq!(s,200);assert_eq!(r["results"][0]["status"],"applied");
 let (_,before)=call(&app,"GET",c,Value::Null).await;
 for original in [&v1,&v2]{
  let mut invalid=original.clone();invalid["provenance"]=Value::Null;
  assert_eq!(call(&app,"POST",p,json!({"events":[invalid]})).await.0,422);
 }
 let mut invalid=v1.clone();invalid["provenance"]=json!("measured");
 assert_eq!(call(&app,"POST",p,json!({"events":[invalid]})).await.0,400);
 let mut missing=v2.clone();missing.as_object_mut().unwrap().remove("provenance");
 assert_eq!(call(&app,"POST",p,json!({"events":[missing]})).await.0,400);
 let (_,after)=call(&app,"GET",c,Value::Null).await;assert_eq!(before,after);
 let (_,r)=call(&app,"POST",p,json!({"events":[v1.clone()]})).await;assert_eq!(r["results"][0]["status"],"unchanged");
 let mut measured=v2.clone();measured["event_id"]=json!("00000000-0000-4000-8000-000000000002");
 let (s,r)=call(&app,"POST",p,json!({"events":[measured]})).await;assert_eq!(s,200);assert_eq!(r["results"][0]["status"],"applied");
 let mut legacy=v2.clone();legacy["event_id"]=json!("00000000-0000-4000-8000-000000000003");legacy["provenance"]=json!("legacy_qualified");legacy["duration_ms"]=Value::Null;
 let (s,r)=call(&app,"POST",p,json!({"events":[legacy]})).await;assert_eq!(s,200);assert_eq!(r["results"][0]["status"],"applied");
}

#[tokio::test]
async fn dataset_guard_rejects_old_generation_and_preserves_identity(){
 use crate::dataset::{Dataset,DEPLOYMENT,GENERATION};
 let db=fixture_db().await;
 let dir=std::env::temp_dir().join(format!("groovedl-dataset-{}",uuid::Uuid::new_v4()));std::fs::create_dir(&dir).unwrap();
 let path=dir.join("identity");
 let first=Dataset::load_or_create(&path).unwrap();assert_eq!(first,Dataset::load_or_create(&path).unwrap());
 let second=Dataset{deployment_id:first.deployment_id.clone(),generation:uuid::Uuid::new_v4().to_string()};
 std::fs::write(&path,format!("{} {}\n",second.deployment_id,second.generation)).unwrap();assert_eq!(second,Dataset::load_or_create(&path).unwrap());
 let app=crate::dataset::protect(crate::dataset::sync_routes(),db.clone(),second.clone()).merge(crate::dataset::routes(second.clone())).with_state(db.clone());
 let p="/api/v1/favourites/sync";let m=json!({"changes":[{"key":"track:stale","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"Song"}}]});
 async fn request(app:&Router,method:&str,path:&str,id:Option<&Dataset>,body:Value,token:&str)->(StatusCode,Value){
 let mut b=Request::builder().method(method).uri(path).header("authorization",token).header("content-type","application/json");
 if let Some(id)=id{b=b.header(DEPLOYMENT,&id.deployment_id).header(GENERATION,&id.generation);}
 let r=app.clone().oneshot(b.body(Body::from(body.to_string())).unwrap()).await.unwrap();
 let s=r.status();let headers=r.headers().clone();let bytes=to_bytes(r.into_body(),20*1024*1024).await.unwrap();let v:Value=serde_json::from_slice(&bytes).unwrap();
 assert!(headers.contains_key(DEPLOYMENT)&&headers.contains_key(GENERATION));
 assert_eq!(headers["cache-control"],"no-store");
 if let Ok(file)=std::env::var("GROOVEDL_CONTRACT_CAPTURE"){use std::io::Write;let mut f=std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();writeln!(f,"{}",json!({"method":method,"path":path,"status":s.as_u16(),"content_type":headers["content-type"].to_str().unwrap(),"raw":String::from_utf8_lossy(&bytes)})).unwrap();}
 (s,v)
 }
 let (_,v)=request(&app,"GET","/api/v1/dataset",None,Value::Null,"Bearer invalid").await;assert_eq!(v,json!(second));
 for id in [None,Some(&first)]{
 let (s,r)=request(&app,"POST",p,id,m.clone(),"Bearer 1111111111111111111111111111111111111111111111111111111111111111").await;assert_eq!(s,409);assert_eq!(r["error"]["code"],"reset_required");
 }
 let (s,_)=request(&app,"GET","/api/v1/favourites/changes?after=999",Some(&first),Value::Null,"Bearer 1111111111111111111111111111111111111111111111111111111111111111").await;assert_eq!(s,409);
 let (s,_)=request(&app,"POST",p,Some(&first),m.clone(),"Bearer invalid").await;assert_eq!(s,401);
 let (_,r)=request(&app,"GET","/api/v1/favourites/changes",Some(&second),Value::Null,"Bearer 1111111111111111111111111111111111111111111111111111111111111111").await;assert_eq!(r["changes"],json!([]));
 let (s,r)=request(&app,"POST",p,Some(&second),m,"Bearer 1111111111111111111111111111111111111111111111111111111111111111").await;assert_eq!(s,200);assert_eq!(r["results"][0]["status"],"applied");
 std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn production_dataset_guard_matrix_and_reused_revision(){
 use crate::dataset::{Dataset,DEPLOYMENT,GENERATION};
 let db=fixture_db().await;
 let current=Dataset::fresh();let old=Dataset{deployment_id:current.deployment_id.clone(),generation:uuid::Uuid::new_v4().to_string()};
 let app=crate::dataset::protect(crate::dataset::sync_routes(),db.clone(),current.clone()).with_state(db);
 async fn probe(app:&Router,id:&Dataset,pin:Option<&Dataset>,method:&str,path:&str,token:&str,body:Value)->(StatusCode,Value){
 let mut b=Request::builder().method(method).uri(path).header("authorization",token).header("content-type","application/json");
 if let Some(pin)=pin{b=b.header(DEPLOYMENT,pin.deployment_id.as_str()).header(GENERATION,pin.generation.as_str());}
 let response=app.clone().oneshot(b.body(Body::from(body.to_string())).unwrap()).await.unwrap();
 let s=response.status();let h=response.headers().clone();
 assert_eq!(h[DEPLOYMENT].to_str().unwrap(),id.deployment_id);assert_eq!(h[GENERATION].to_str().unwrap(),id.generation);assert_eq!(h["cache-control"],"no-store");
 let bytes=to_bytes(response.into_body(),20*1024*1024).await.unwrap();let v:Value=serde_json::from_slice(&bytes).unwrap();
 if let Ok(file)=std::env::var("GROOVEDL_CONTRACT_CAPTURE"){use std::io::Write;let mut f=std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();writeln!(f,"{}",json!({"method":method,"path":path,"status":s.as_u16(),"content_type":h["content-type"].to_str().unwrap(),"raw":String::from_utf8_lossy(&bytes),"guarded":true,"expected_dataset":id,"headers":{"X-GrooveDL-Deployment":h[DEPLOYMENT].to_str().unwrap(),"X-GrooveDL-Generation":h[GENERATION].to_str().unwrap(),"Cache-Control":h["cache-control"].to_str().unwrap()}})).unwrap();}
 (s,v)
 }
 let mut routes=Vec::new();
 for resource in ["favourites","profiles","library","songs"]{let p=format!("/api/v1/{resource}");routes.push(("GET",p.clone(),Value::Null));routes.push(("GET",format!("{p}/changes"),Value::Null));routes.push(("POST",format!("{p}/sync"),json!({"changes":[]})));}
 for (method,path,body) in [("POST","/api/v1/media/mappings/set",json!({"source":{"provider":"youtube","kind":"track","id":"AAAAAAAAAAA"},"target":{"provider":"tido","kind":"track","id":"test"},"base_revision":0})),("POST","/api/v1/media/mappings/lookup",json!({"sources":[]})),("GET","/api/v1/media/mappings/changes",Value::Null),("POST","/api/v1/history/append",json!({"events":[]})),("POST","/api/v1/history/delete",json!({"event_ids":[]})),("GET","/api/v1/history/changes",Value::Null)]{routes.push((method,path.to_owned(),body));}
 for (method,path,body) in routes{
 for pin in [None,Some(&old)]{let (s,v)=probe(&app,&current,pin,method,&path,"Bearer 1111111111111111111111111111111111111111111111111111111111111111",body.clone()).await;assert_eq!(s,409);assert_eq!(v["error"]["code"],"reset_required");}
 assert_eq!(probe(&app,&current,Some(&old),method,&path,"Bearer invalid",body.clone()).await.0,401);
 assert_eq!(probe(&app,&current,Some(&current),method,&path,"Bearer 1111111111111111111111111111111111111111111111111111111111111111",body).await.0,200);
 let (method,path,body)=if method=="GET"{("GET",format!("{path}?after=-1"),Value::Null)}else{("POST",path,json!({"invalid":true}))};
 let (s,_)=probe(&app,&current,Some(&current),method,&path,"Bearer 1111111111111111111111111111111111111111111111111111111111111111",body).await;assert!(s==400||s==422);
 }
 let p="/api/v1/favourites/sync";
 let mutation=json!({"changes":[{"key":"track:reused","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"Restored new record"}}]});
 let (_,v)=probe(&app,&current,Some(&current),"POST",p,"Bearer 1111111111111111111111111111111111111111111111111111111111111111",mutation).await;let rev=v["results"][0]["revision"].as_i64().unwrap();
 let delete=json!({"changes":[{"key":"track:reused","kind":"track","base_revision":rev,"deleted":true,"metadata":{}}]});
 assert_eq!(probe(&app,&current,Some(&old),"POST",p,"Bearer 1111111111111111111111111111111111111111111111111111111111111111",delete).await.0,409);
 let (_,v)=probe(&app,&current,Some(&current),"GET","/api/v1/favourites","Bearer 1111111111111111111111111111111111111111111111111111111111111111",Value::Null).await;assert_eq!(v["items"][0]["metadata"]["title"],"Restored new record");
}

#[tokio::test]
async fn browser_account_assertion_fences_cookie_owner(){
 use crate::dataset::{Dataset,DEPLOYMENT,GENERATION,ACCOUNT};
 let db=fixture_db().await;
 sqlx::query("INSERT INTO devices(id,user_id,name,token_hash,session_kind) VALUES('browser-other','other','Browser',?,'browser')").bind(hex::encode(Sha256::digest(b"3333333333333333333333333333333333333333333333333333333333333333"))).execute(&db).await.unwrap();
 let id=Dataset::fresh();let app=crate::dataset::protect(crate::dataset::sync_routes(),db.clone(),id.clone()).merge(crate::dataset::recovery_routes()).with_state(db.clone());
 let body=json!({"changes":[{"key":"track:wrong-account","kind":"track","base_revision":0,"deleted":false,"metadata":{"title":"Unsent draft"}}]});
 for (owner,expected) in [(Some("contract"),409),(None,409),(Some("other"),200)]{
 let mut b=Request::builder().method("POST").uri("/api/v1/favourites/sync").header("cookie","groovedl_session=3333333333333333333333333333333333333333333333333333333333333333").header("x-groovedl-web","1").header("content-type","application/json").header(DEPLOYMENT,id.deployment_id.as_str()).header(GENERATION,id.generation.as_str());
 if let Some(owner)=owner{b=b.header(ACCOUNT,owner);}
 let r=app.clone().oneshot(b.body(Body::from(body.to_string())).unwrap()).await.unwrap();assert_eq!(r.status().as_u16(),expected);
 let count:i64=sqlx::query_scalar("SELECT count(*) FROM favourites WHERE user_id='other'").fetch_one(&db).await.unwrap();assert_eq!(count,if expected==200{1}else{0});
 }
}

#[tokio::test]
async fn taste_runtime_quarantine_sanitize_export_and_rollback(){
 use crate::dataset::{Dataset,DEPLOYMENT,GENERATION,ACCOUNT};
 let db=fixture_db().await;
 let id=Dataset::fresh();
 let app=crate::dataset::protect(crate::dataset::sync_routes().merge(crate::taste_sanitize::routes()).merge(crate::backups::routes()),db.clone(),id.clone()).with_state(db.clone());
 async fn probe(app:&Router,id:&Dataset,method:&str,path:&str,owner:Option<&str>,token:&str,pin:&str,ct:&str,raw:&str,duplicate:bool)->(StatusCode,Value){
  let mut b=Request::builder().method(method).uri(path).header("authorization",token).header("content-type",ct).header(DEPLOYMENT,id.deployment_id.as_str()).header(GENERATION,pin);
  if let Some(owner)=owner{b=b.header(ACCOUNT,owner);if duplicate{b=b.header(ACCOUNT,owner);}}
  let r=app.clone().oneshot(b.body(Body::from(raw.to_owned())).unwrap()).await.unwrap();let status=r.status();let h=r.headers().clone();
  assert_eq!(h[DEPLOYMENT].to_str().unwrap(),id.deployment_id);assert_eq!(h[GENERATION].to_str().unwrap(),id.generation);assert_eq!(h["cache-control"],"no-store");
  let bytes=to_bytes(r.into_body(),20*1024*1024).await.unwrap();let v:Value=serde_json::from_slice(&bytes).unwrap();assert!(!String::from_utf8_lossy(&bytes).contains("SYNTHETIC_SECRET"));
  if let Ok(file)=std::env::var("GROOVEDL_CONTRACT_CAPTURE"){use std::io::Write;let mut f=std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();writeln!(f,"{}",json!({"method":method,"path":path,"status":status.as_u16(),"content_type":h["content-type"].to_str().unwrap(),"raw":String::from_utf8_lossy(&bytes),"guarded":true,"expected_dataset":id,"headers":{"X-GrooveDL-Deployment":h[DEPLOYMENT].to_str().unwrap(),"X-GrooveDL-Generation":h[GENERATION].to_str().unwrap(),"Cache-Control":"no-store"}})).unwrap();}
  (status,v)
 }
 let raw=r#"{"schema_version":1,"quality_intent":"standard","accountToken":"SYNTHETIC_SECRET","extension":{"keep":9007199254740993}}"#;
 let rev=sqlx::query("INSERT INTO library_changes(user_id,library_key,kind,metadata,deleted) VALUES('contract','settings','preferences',?,0)").bind(raw).execute(&db).await.unwrap().last_insert_rowid();
 sqlx::query("INSERT INTO library(user_id,library_key,kind,metadata,deleted,revision) VALUES('contract','settings','preferences',?,0,?)").bind(raw).bind(rev).execute(&db).await.unwrap();
 let req=json!({"resource":"library","key":"settings","base_revision":rev,"confirmed":true}).to_string();
 let san="/api/v1/taste/sanitize";let exp="/api/v1/export";let generation=id.generation.as_str();let ct="application/json";let token="Bearer 1111111111111111111111111111111111111111111111111111111111111111";let own=Some("contract");
 for (method,path,body) in [("POST",san,req.as_str()),("GET",exp,"")]{
  assert_eq!(probe(&app,&id,method,path,None,token,generation,ct,body,false).await.1["error"]["code"],"account_changed");
  assert_eq!(probe(&app,&id,method,path,Some("other"),token,generation,ct,body,false).await.1["error"]["code"],"account_changed");
  assert_eq!(probe(&app,&id,method,path,own,token,generation,ct,body,true).await.1["error"]["code"],"account_changed");
  assert_eq!(probe(&app,&id,method,path,own,token,"old",ct,body,false).await.1["error"]["code"],"reset_required");
  assert_eq!(probe(&app,&id,method,path,own,"Bearer invalid","old",ct,body,false).await.0,401);
 }
 let (_,page)=probe(&app,&id,"GET","/api/v1/library",own,token,generation,ct,"",false).await;
 assert_eq!(page["items"][0]["quarantined"],true);assert!(page["items"][0]["metadata"].is_null());
 let (_,export)=probe(&app,&id,"GET",exp,own,token,generation,ct,"",false).await;assert_eq!(export["format_version"],2);assert_eq!(export["library"][0]["quarantined"],true);
 let cases:Value=serde_json::from_str(include_str!("../tests/fixtures/taste-sanitize-wire-cases.json")).unwrap();
 for c in cases.as_array().unwrap(){let expected=c["status"].as_u64().unwrap();if expected!=200{assert_eq!(probe(&app,&id,"POST",san,own,token,generation,ct,c["raw"].as_str().unwrap(),false).await.0.as_u16() as u64,expected,"{}",c["name"]);}}
 assert_eq!(probe(&app,&id,"POST",san,own,token,generation,"text/plain",&"x".repeat(4097),false).await.0,415);
 assert_eq!(probe(&app,&id,"POST",san,own,token,generation,ct,&"x".repeat(4097),false).await.0,413);
 let missing=json!({"resource":"profiles","key":"missing","base_revision":1,"confirmed":true}).to_string();
 assert_eq!(probe(&app,&id,"POST",san,own,token,generation,ct,&missing,false).await.0,404);
 let stale=json!({"resource":"library","key":"settings","base_revision":rev+1,"confirmed":true}).to_string();
 assert_eq!(probe(&app,&id,"POST",san,own,token,generation,ct,&stale,false).await.0,409);
 let write=json!({"changes":[{"key":"settings","kind":"preferences","base_revision":rev,"deleted":false,"metadata":{"schema_version":1,"quality_intent":"standard"}}]}).to_string();
 assert_eq!(probe(&app,&id,"POST","/api/v1/library/sync",own,token,generation,ct,&write,false).await.0,400);
 let conflict=json!({"changes":[{"key":"settings","kind":"preferences","base_revision":0,"deleted":false,"metadata":{"schema_version":1,"quality_intent":"standard"}}]}).to_string();
 let (_,c)=probe(&app,&id,"POST","/api/v1/library/sync",own,token,generation,ct,&conflict,false).await;assert_eq!(c["results"][0]["current"]["quarantined"],true);
 // Force a write failure after journal insert, then verify transaction rollback.
 sqlx::query("CREATE TRIGGER fail_sanitize BEFORE UPDATE ON library BEGIN SELECT RAISE(ABORT,'test rollback'); END").execute(&db).await.unwrap();
 assert_eq!(probe(&app,&id,"POST",san,own,token,generation,ct,&req,false).await.0,500);
 let n:i64=sqlx::query_scalar("SELECT COUNT(*) FROM library_changes WHERE user_id='contract'").fetch_one(&db).await.unwrap();assert_eq!(n,1);
 let stored:String=sqlx::query_scalar("SELECT metadata FROM library WHERE user_id='contract' AND library_key='settings'").fetch_one(&db).await.unwrap();assert_eq!(stored,raw);
 sqlx::query("DROP TRIGGER fail_sanitize").execute(&db).await.unwrap();
 let (status,ok)=probe(&app,&id,"POST",san,own,token,generation,ct,&req,false).await;assert_eq!(status,200);assert_eq!(ok["status"],"applied");assert!(ok.get("metadata").is_none());
 let new=ok["revision"].as_i64().unwrap();assert!(new>rev);
 let (_,journal)=probe(&app,&id,"GET","/api/v1/library/changes",own,token,generation,ct,"",false).await;assert_eq!(journal["changes"][0]["quarantined"],true);assert_eq!(journal["changes"][1]["metadata"]["extension"]["keep"].as_i64(),Some(9007199254740993));assert_eq!(journal["cursor"],new);
 let clean=json!({"resource":"library","key":"settings","base_revision":new,"confirmed":true}).to_string();assert_eq!(probe(&app,&id,"POST",san,own,token,generation,ct,&clean,false).await.0,409);
 let (_,export)=probe(&app,&id,"GET",exp,own,token,generation,ct,"",false).await;assert_eq!(export["library"][0]["metadata"]["quality_intent"],"standard");
}

#[tokio::test]
async fn exact_opaque_objects_and_new_authoring_validation(){
 let db=fixture_db().await;
 let app=crate::dataset::sync_routes().merge(crate::backups::routes()).merge(crate::taste_sanitize::routes()).with_state(db.clone());
 let fixture=crate::exact_json::parse(include_str!("../tests/fixtures/exact-metadata.json")).unwrap();
 let tag="$serde_json::private::Number";
 for (resource,kind,key,metadata) in [
 ("profiles","profile","profile:bad",json!({"name":"New legacy","artist_rules":42,"notes":{"bad":"shape"}})),
 ("library","preferences","settings",json!({"quality_intent":"MAX"})),
 ("profiles","profile","profile:missing",json!({"name":"New legacy"})),
 ("library","preferences","settings",json!({})),
 ("profiles","profile","profile:bad",json!({"schema_version":1,"name":"Bad","artist_rules":42,"genre_rules":[]})),
 ("library","preferences","settings",json!({"schema_version":1,"quality_intent":"MAX"}))
 ]{
  let path=format!("/api/v1/{resource}/sync");
  assert_eq!(call(&app,"POST",&path,json!({"changes":[{"key":key,"kind":kind,"base_revision":0,"deleted":false,"metadata":metadata}]})).await.0,400);
 }
 let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM library").fetch_one(&db).await.unwrap();assert_eq!(count,0);
 let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM profiles").fetch_one(&db).await.unwrap();assert_eq!(count,0);
 for (resource,key,kind,mut md) in [
 ("favourites","track:opaque","track",json!({"title":"Track"})),
 ("songs","youtube:AAAAAAAAAAA","track",json!({"title":"Track","youtube_id":"AAAAAAAAAAA"})),
 ("library","playlist:opaque","playlist",json!({"name":"Playlist","tracks":[]}))
 ]{
  md["opaque"]=fixture.clone();
  let path=format!("/api/v1/{resource}/sync");
  let body=json!({"changes":[{"key":key,"kind":kind,"base_revision":0,"deleted":false,"metadata":md}]});
  let (status,r)=call(&app,"POST",&path,body.clone()).await;assert_eq!(status,200);assert_eq!(r["results"][0]["status"],"applied");
  let (_,r)=call(&app,"POST",&path,body).await;assert_eq!(r["results"][0]["status"],"unchanged");
  let (_,page)=call(&app,"GET",&format!("/api/v1/{resource}/changes"),Value::Null).await;
  assert!(page["changes"][0]["metadata"]["opaque"]["extension"].is_object());assert_eq!(page["changes"][0]["metadata"]["opaque"]["extension"][tag],"9007199254740993");
  assert!(crate::taste::equal(&page["changes"][0]["metadata"]["opaque"],&fixture));
 }
 let old=crate::exact_json::parse(&format!(r#"{{"quality":"lossless","opaque":{}}}"#,fixture)).unwrap();
 let rev=sqlx::query("INSERT INTO library_changes(user_id,library_key,kind,metadata,deleted) VALUES('contract','settings','preferences',?,0)").bind(old.to_string()).execute(&db).await.unwrap().last_insert_rowid();
 sqlx::query("INSERT INTO library(user_id,library_key,kind,metadata,deleted,revision) VALUES('contract','settings','preferences',?,0,?)").bind(old.to_string()).bind(rev).execute(&db).await.unwrap();
 let (_,page)=call(&app,"GET","/api/v1/library",Value::Null).await;
 let settings=page["items"].as_array().unwrap().iter().find(|x|x["key"]=="settings").unwrap();
 assert!(crate::taste::equal(&settings["metadata"],&old));
 let mut converted=old.clone();converted["schema_version"]=json!(1);
 let (status,r)=call(&app,"POST","/api/v1/library/sync",json!({"changes":[{"key":"settings","kind":"preferences","base_revision":rev,"deleted":false,"metadata":converted,"convert_legacy":true}]})).await;assert_eq!(status,200);let rev=r["results"][0]["revision"].as_i64().unwrap();
 converted["quality_intent"]=json!("standard");
 let (status,r)=call(&app,"POST","/api/v1/library/sync",json!({"changes":[{"key":"settings","kind":"preferences","base_revision":rev,"deleted":false,"metadata":converted}]})).await;assert_eq!(status,200);assert_eq!(r["results"][0]["status"],"applied");
 let (_,export)=call(&app,"GET","/api/v1/export",Value::Null).await;
 let settings=export["library"].as_array().unwrap().iter().find(|x|x["key"]=="settings").unwrap();
 assert!(crate::taste::equal(&settings["metadata"]["opaque"],&fixture));
 converted["accountToken"]=json!("SYNTHETIC_SECRET");
 let rev=sqlx::query("INSERT INTO library_changes(user_id,library_key,kind,metadata,deleted) VALUES('contract','settings','preferences',?,0)").bind(converted.to_string()).execute(&db).await.unwrap().last_insert_rowid();
 sqlx::query("UPDATE library SET metadata=?,revision=? WHERE user_id='contract' AND library_key='settings'").bind(converted.to_string()).bind(rev).execute(&db).await.unwrap();
 let (status,_)=call(&app,"POST","/api/v1/taste/sanitize",json!({"resource":"library","key":"settings","base_revision":rev,"confirmed":true})).await;assert_eq!(status,200);
 let raw:String=sqlx::query_scalar("SELECT metadata FROM library WHERE user_id='contract' AND library_key='settings'").fetch_one(&db).await.unwrap();
 let clean=crate::exact_json::parse(&raw).unwrap();assert!(crate::taste::equal(&clean["opaque"],&fixture));assert!(!crate::taste::sensitive(&clean));
}

#[tokio::test]
async fn quarantine_all_kinds_cookie_isolation_and_selection_rollback(){
 use crate::dataset::{Dataset,DEPLOYMENT,GENERATION,ACCOUNT};
 let db=fixture_db().await;
 let id=Dataset::fresh();
 let app=crate::dataset::protect(crate::dataset::sync_routes().merge(crate::taste_sanitize::routes()).merge(crate::backups::routes()),db.clone(),id.clone()).with_state(db.clone());
 for (user,token) in [("contract","4444444444444444444444444444444444444444444444444444444444444444"),("other","5555555555555555555555555555555555555555555555555555555555555555")]{
  sqlx::query("INSERT INTO devices(id,user_id,name,token_hash,session_kind) VALUES(?,?,'Browser',?,'browser')").bind(token).bind(user).bind(hex::encode(Sha256::digest(token.as_bytes()))).execute(&db).await.unwrap();
 }
 async fn request(app:&Router,id:&Dataset,method:&str,path:&str,owner:Option<&str>,cookie:&str,web:bool,body:Value)->(StatusCode,Value){
  let mut b=Request::builder().method(method).uri(path).header("cookie",format!("groovedl_session={cookie}")).header("content-type","application/json").header(DEPLOYMENT,id.deployment_id.as_str()).header(GENERATION,id.generation.as_str());
  if web{b=b.header("x-groovedl-web","1");}if let Some(owner)=owner{b=b.header(ACCOUNT,owner);}
  let r=app.clone().oneshot(b.body(Body::from(body.to_string())).unwrap()).await.unwrap();let status=r.status();
  assert_eq!(r.headers()[DEPLOYMENT].to_str().unwrap(),id.deployment_id);assert_eq!(r.headers()[GENERATION].to_str().unwrap(),id.generation);assert_eq!(r.headers()["cache-control"],"no-store");
  let bytes=to_bytes(r.into_body(),20*1024*1024).await.unwrap();let raw=std::str::from_utf8(&bytes).unwrap();assert!(!raw.contains("SYNTHETIC_PRIVATE"));
  (status,crate::exact_json::parse(raw).unwrap())
 }
 let kinds=[
 ("favourites","favourite_changes","favourite_key","track:a","track",json!({"title":"A"})),
 ("favourites","favourite_changes","favourite_key","artist:a","artist",json!({"title":"A"})),
 ("favourites","favourite_changes","favourite_key","album:a","album",json!({"title":"A"})),
 ("profiles","profile_changes","profile_key","profile:a","profile",json!({"schema_version":1,"name":"A","artist_rules":[],"genre_rules":[]})),
 ("profiles","profile_changes","profile_key","active","selection",json!({"profile_key":"profile:clean"})),
 ("library","library_changes","library_key","playlist:a","playlist",json!({"name":"A","tracks":[]})),
 ("library","library_changes","library_key","settings","preferences",json!({"schema_version":1,"quality_intent":"standard"})),
 ("songs","song_changes","song_key","youtube:AAAAAAAAAAA","track",json!({"title":"A","youtube_id":"AAAAAAAAAAA"}))
 ];
 let mut revisions=Vec::new();
 for (table,journal,column,key,kind,md) in &kinds{
  let mut raw=md.clone();raw["extension"]=json!([{"ACCOUNT_Token":"SYNTHETIC_PRIVATE"}]);
  let raw=raw.to_string();
  let rev=sqlx::query(&format!("INSERT INTO {journal}(user_id,{column},kind,metadata,deleted) VALUES(?,?,?,?,0)")).bind("contract").bind(key).bind(kind).bind(&raw).execute(&db).await.unwrap().last_insert_rowid();
  sqlx::query(&format!("INSERT INTO {table}(user_id,{column},kind,metadata,deleted,revision) VALUES(?,?,?,?,0,?)")).bind("contract").bind(key).bind(kind).bind(&raw).bind(rev).execute(&db).await.unwrap();
  revisions.push(rev);
 }
 let own=Some("contract");let cookie="4444444444444444444444444444444444444444444444444444444444444444";let exp="/api/v1/export";let san="/api/v1/taste/sanitize";
 for (method,path,body) in [("GET",exp,Value::Null),("POST",san,json!({"resource":"library","key":"settings","base_revision":revisions[6],"confirmed":true}))]{
  assert_eq!(request(&app,&id,method,path,own,cookie,false,body.clone()).await.0,401);
  assert_eq!(request(&app,&id,method,path,None,cookie,true,body.clone()).await.0,409);
  assert_eq!(request(&app,&id,method,path,own,"5555555555555555555555555555555555555555555555555555555555555555",true,body).await.0,409);
 }
 let (_,export)=request(&app,&id,"GET",exp,own,cookie,true,Value::Null).await;
 for (i,(table,_,_,key,kind,md)) in kinds.iter().enumerate(){
  let expected=json!({"key":key,"kind":kind,"revision":revisions[i],"deleted":false,"metadata":null,"quarantined":true});
  assert!(export[*table].as_array().unwrap().contains(&expected));
  let path=format!("/api/v1/{table}/changes?after={}",revisions[i]-1);
  let (_,page)=request(&app,&id,"GET",&path,own,cookie,true,Value::Null).await;assert_eq!(page["changes"][0],expected);
  let path=format!("/api/v1/{table}?after={}",revisions[i]-1);
  let (_,page)=request(&app,&id,"GET",&path,own,cookie,true,Value::Null).await;
  if *kind=="selection"{assert_eq!(page["selection"],expected);}else{assert!(page["items"].as_array().unwrap().contains(&expected));}
  let path=format!("/api/v1/{table}/sync");
  let (_,conflict)=request(&app,&id,"POST",&path,own,cookie,true,json!({"changes":[{"key":key,"kind":kind,"base_revision":0,"deleted":false,"metadata":md}]})).await;
  assert_eq!(conflict["results"][0]["current"],expected);
  assert_eq!(request(&app,&id,"POST",&path,own,cookie,true,json!({"changes":[{"key":key,"kind":kind,"base_revision":revisions[i],"deleted":false,"metadata":md}]})).await.0,400);
 }
 let (_,other)=request(&app,&id,"GET",exp,Some("other"),"5555555555555555555555555555555555555555555555555555555555555555",true,Value::Null).await;
 for table in ["favourites","profiles","library","songs"]{assert_eq!(other[table],json!([]));}
 // A quarantined selection must not be implicitly cleared by deleting its clean target.
 let clean=json!({"schema_version":1,"name":"Clean","artist_rules":[],"genre_rules":[]});
 let (_,created)=request(&app,&id,"POST","/api/v1/profiles/sync",own,cookie,true,json!({"changes":[{"key":"profile:clean","kind":"profile","base_revision":0,"deleted":false,"metadata":clean}]})).await;
 let rev=created["results"][0]["revision"].as_i64().unwrap();
 let before:i64=sqlx::query_scalar("SELECT count(*) FROM profile_changes").fetch_one(&db).await.unwrap();
 assert_eq!(request(&app,&id,"POST","/api/v1/profiles/sync",own,cookie,true,json!({"changes":[{"key":"profile:clean","kind":"profile","base_revision":rev,"deleted":true,"metadata":{}}]})).await.0,400);
 let after:i64=sqlx::query_scalar("SELECT count(*) FROM profile_changes").fetch_one(&db).await.unwrap();assert_eq!(before,after);
 let deleted:bool=sqlx::query_scalar("SELECT deleted FROM profiles WHERE user_id='contract' AND profile_key='profile:clean'").fetch_one(&db).await.unwrap();assert!(!deleted);
 let req=json!({"resource":"library","key":"settings","base_revision":revisions[6],"confirmed":true});
 assert_eq!(request(&app,&id,"POST",san,own,cookie,true,req).await.0,200);
 let (_,page)=request(&app,&id,"GET",exp,own,cookie,true,Value::Null).await;assert!(page["library"].as_array().unwrap().iter().any(|x|x["key"]=="settings"&&x["metadata"]["quality_intent"]=="standard"));
}

#[tokio::test]
async fn legacy_conversion_stale_revision_does_not_rebase(){
 let db=fixture_db().await;let app=crate::library::routes().with_state(db.clone());
 let raw=r#"{"quality":"lossless","extension":{"n":9007199254740993}}"#;
 let rev=sqlx::query("INSERT INTO library_changes(user_id,library_key,kind,metadata,deleted) VALUES('contract','settings','preferences',?,0)").bind(raw).execute(&db).await.unwrap().last_insert_rowid();
 sqlx::query("INSERT INTO library(user_id,library_key,kind,metadata,deleted,revision) VALUES('contract','settings','preferences',?,0,?)").bind(raw).bind(rev).execute(&db).await.unwrap();
 let mut old=crate::exact_json::parse(raw).unwrap();let mut converted=old.clone();converted["schema_version"]=json!(1);
 old["quality"]=json!("stereo");
 let path="/api/v1/library/sync";
 let (_,r)=call(&app,"POST",path,json!({"changes":[{"key":"settings","kind":"preferences","base_revision":rev,"deleted":false,"metadata":old}]})).await;
 let latest=r["results"][0]["revision"].as_i64().unwrap();
 let (_,r)=call(&app,"POST",path,json!({"changes":[{"key":"settings","kind":"preferences","base_revision":rev,"deleted":false,"metadata":converted,"convert_legacy":true}]})).await;
 assert_eq!(r["results"][0]["status"],"conflict");assert_eq!(r["results"][0]["current"]["revision"],latest);assert_eq!(r["results"][0]["current"]["metadata"]["quality"],"stereo");
 assert_eq!(call(&app,"POST",path,json!({"changes":[{"key":"settings","kind":"preferences","base_revision":latest,"deleted":false,"metadata":converted,"convert_legacy":true}]})).await.0,400);
 let n:i64=sqlx::query_scalar("SELECT count(*) FROM library_changes").fetch_one(&db).await.unwrap();assert_eq!(n,2);
}
