mod dataset;
mod taste;
mod exact_json;
mod taste_sanitize;
mod history;
mod media_identity;
mod sync_response;
mod capabilities;
#[cfg(test)] mod contract_tests;
mod music_resolver;
mod songs;
mod youtube;
mod backups;
mod library;
mod profiles;
mod favourites;
mod web;
mod auth;
use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use sqlx::{sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions}, SqlitePool};
use std::{env, str::FromStr};

async fn health(State(db): State<SqlitePool>) -> (StatusCode, Json<serde_json::Value>) {
    let ok = sqlx::query("SELECT 1").execute(&db).await.is_ok();
    (if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE },
     Json(serde_json::json!({"status": if ok {"ok"} else {"unavailable"}, "version": env!("CARGO_PKG_VERSION")})))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite://groovedl.db".into());
    let options = SqliteConnectOptions::from_str(&url)?
        .create_if_missing(true).foreign_keys(true).journal_mode(SqliteJournalMode::Wal);
    let identity_path=options.get_filename().with_extension("dataset");
    let dataset=dataset::Dataset::load_or_create(&identity_path)?;
    let db = SqlitePoolOptions::new().max_connections(5).connect_with(options).await?;
    sqlx::migrate!().run(&db).await?;
    let sync=dataset::protect(dataset::sync_routes().merge(taste_sanitize::routes()).merge(backups::routes()),db.clone(),dataset.clone());
    let app = Router::new().route("/health", get(health)).merge(auth::routes()).merge(web::routes()).merge(youtube::routes()).merge(music_resolver::routes()).merge(capabilities::routes()).merge(dataset::routes(dataset)).merge(dataset::recovery_routes()).merge(sync).with_state(db);
    let bind = env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8787".into());
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    println!("GrooveDL Server listening on {bind}");
    axum::serve(listener, app).await?;
    Ok(())
}
