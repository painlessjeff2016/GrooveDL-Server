use axum::{routing::get,Router,Json,http::header};
use serde_json::{Value,json};
use sqlx::SqlitePool;
fn capabilities()->Value{
 let mut value:Value=serde_json::from_str(include_str!("../docs/capabilities.json")).expect("valid capability fixture");
 value["server_version"]=json!(env!("CARGO_PKG_VERSION"));
 value
}
async fn discover()->impl axum::response::IntoResponse{ ([(header::CACHE_CONTROL,"no-store")],Json(capabilities())) }
pub fn routes()->Router<SqlitePool>{Router::new().route("/api/v1/capabilities",get(discover))}
#[cfg(test)]
mod tests{
 use super::*;
 use axum::{body::{Body,to_bytes},http::Request};
 use tower::ServiceExt;
 #[tokio::test]
 async fn discovery_is_public_and_gated(){
 let db=sqlx::sqlite::SqlitePoolOptions::new().connect_lazy("sqlite::memory:").unwrap();
 let r=routes().with_state(db).oneshot(Request::builder().uri("/api/v1/capabilities").body(Body::empty()).unwrap()).await.unwrap();
 assert_eq!(r.status(),200);
 let body=to_bytes(r.into_body(),65536).await.unwrap();
 let v:Value=serde_json::from_slice(&body).unwrap();
 assert_eq!(v["server_version"],env!("CARGO_PKG_VERSION"));
 assert_eq!(v["mobile_sync_ready"],false);
 assert_eq!(v,serde_json::from_str::<Value>(include_str!("../tests/fixtures/capabilities-response.json")).unwrap());
 assert_eq!(v["resources"]["songs"]["request_bytes"],2097152);
 assert_eq!(v["resources"]["library"]["playlist_occurrences"],10000);
 }
}
