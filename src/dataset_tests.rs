use super::*;
use axum::{body::Body,http::Request};
use serde_json::{Value,json};
use sha2::{Digest,Sha256};
use tower::ServiceExt;

fn fixture()->Value{serde_json::from_str(include_str!("../tests/fixtures/recovery-cache.json")).unwrap()}
async fn fixture_db()->SqlitePool {
 let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
 sqlx::migrate!().run(&db).await.unwrap();
 for user in ["G_recovery_owner","G_recovery_other"] {
  sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?, 'unused-synthetic')").bind(user).bind(user).execute(&db).await.unwrap();
 }
 for (digit,user,kind,revoked,expires) in [(1,"G_recovery_owner","app",false,None),(2,"G_recovery_other","app",false,None),(3,"G_recovery_owner","browser",false,Some(4102444800_i64)),(4,"G_recovery_owner","app",true,None),(5,"G_recovery_owner","app",false,Some(1_i64))] {
  let token=digit.to_string().repeat(64);
  sqlx::query("INSERT INTO devices(id,user_id,name,token_hash,session_kind,revoked_at,expires_at) VALUES(?,?,'Synthetic',?,?,?,?)")
   .bind(format!("G_device_{digit}")).bind(user).bind(hex::encode(Sha256::digest(token.as_bytes()))).bind(kind).bind(if revoked{Some("2026-01-01 00:00:00")}else{None}).bind(expires).execute(&db).await.unwrap();
 }
 db
}
fn app(db:SqlitePool)->Router {
 // Same independently merged recovery/auth route construction as main; no proxy/middleware header repair.
 Router::new().merge(crate::auth::routes()).merge(recovery_routes())
  .route("/G_cache_scope",get(||async{([(header::CACHE_CONTROL,"public, max-age=60")],"unrelated synthetic response")})).with_state(db)
}
fn write_capture(case:&Value,status:u16,h:&HeaderMap,raw:&[u8]) {
 if let Ok(path)=std::env::var("GROOVEDL_CONTRACT_CAPTURE") {
  use std::io::Write;
  let mut f=std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
  let caches:Vec<_>=h.get_all(header::CACHE_CONTROL).iter().map(|v|v.to_str().unwrap()).collect();
  writeln!(f,"{}",json!({"recovery_capture":true,"name":case["name"],"method":case["method"],"path":"/api/v1/dataset/recovery","status":status,"cache_control":caches,"content_type":h.get(header::CONTENT_TYPE).map(|v|v.to_str().unwrap()),"raw":std::str::from_utf8(raw).unwrap()})).unwrap();
 }
}
#[tokio::test]
async fn recovery_actual_http_cache_matrix_preserves_auth_status_and_bodies() {
 let db=fixture_db().await;let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let addr=listener.local_addr().unwrap();
 let task=tokio::spawn(axum::serve(listener,app(db.clone())).into_future());
 let client=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).build().unwrap();
 let f=fixture();let mut failed_db=false;
 for case in f["cases"].as_array().unwrap() {
  if case["database_unavailable"]==true&&!failed_db{db.close().await;failed_db=true;}
  let method=case["method"].as_str().unwrap();
  let mut req=client.request(method.parse::<reqwest::Method>().unwrap(),format!("http://{addr}/api/v1/dataset/recovery"));
  // Repeated header fields are transmitted, not collapsed into an invented combined string.
  let mut headers=HeaderMap::new();
  for pair in case["headers"].as_array().unwrap(){headers.append(axum::http::HeaderName::from_bytes(pair[0].as_str().unwrap().as_bytes()).unwrap(),HeaderValue::from_str(pair[1].as_str().unwrap()).unwrap());}
  req=req.headers(headers);
  let response=req.send().await.unwrap();let status=response.status().as_u16();let h=response.headers().clone();let bytes=response.bytes().await.unwrap();
  assert_eq!(status,case["status"].as_u64().unwrap() as u16,"{}",case["name"]);
  assert_eq!(h.get_all(header::CACHE_CONTROL).iter().collect::<Vec<_>>(),vec![&HeaderValue::from_static("no-store")],"{}",case["name"]);
  for absent in [header::ETAG,header::LAST_MODIFIED,header::SET_COOKIE,header::LOCATION]{assert!(!h.contains_key(absent),"{}",case["name"]);}
  if method=="HEAD"||status!=200{assert!(bytes.is_empty(),"unchanged empty body: {}",case["name"]);}
  else {
   let expected=if case["name"]=="opaque other account owner"{"G_recovery_other"}else{"G_recovery_owner"};
   assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(),json!({"account_id":expected}));
  }
  write_capture(case,status,&h,&bytes);
 }
 task.abort();
}
#[tokio::test]
async fn recovery_cache_layer_is_scoped_and_covers_non_utf8_assertion() {
 let db=fixture_db().await;let routes=app(db.clone());
 let unrelated=routes.clone().oneshot(Request::builder().uri("/G_cache_scope").body(Body::empty()).unwrap()).await.unwrap();
 assert_eq!(unrelated.headers()[header::CACHE_CONTROL],"public, max-age=60");
 let r=routes.oneshot(Request::builder().uri("/api/v1/dataset/recovery").header(header::AUTHORIZATION,format!("Bearer {}","1".repeat(64))).header(ACCOUNT,HeaderValue::from_bytes(b"\xff").unwrap()).body(Body::empty()).unwrap()).await.unwrap();
 assert_eq!(r.status(),StatusCode::CONFLICT);assert_eq!(r.headers()[header::CACHE_CONTROL],"no-store");
}
