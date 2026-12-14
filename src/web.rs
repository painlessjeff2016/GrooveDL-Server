use axum::{http::header, response::Html, routing::get, Router};
use sqlx::SqlitePool;
async fn page() -> impl axum::response::IntoResponse {
    ([(header::CACHE_CONTROL,"no-store"),(header::CONTENT_SECURITY_POLICY,"default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")], Html(include_str!("web/index.html")))
}
async fn css() -> impl axum::response::IntoResponse {
    ([(header::CONTENT_TYPE,"text/css; charset=utf-8"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")],include_str!("web/style.css"))
}
async fn js() -> impl axum::response::IntoResponse {
    ([(header::CONTENT_TYPE,"text/javascript; charset=utf-8"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")],include_str!("web/app.js"))
}
pub fn routes()->Router<SqlitePool> {
    Router::new().route("/",get(page)).route("/assets/style.css",get(css)).route("/assets/app.js",get(js))
}
