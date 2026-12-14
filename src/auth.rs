use axum::{extract::{State, Path}, http::{HeaderMap, StatusCode}, routing::{get, post, delete}, Json, Router};
use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash::{SaltString, PasswordHash}};
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Sha256, Digest};
use sqlx::SqlitePool;
use uuid::Uuid;

type Reply = Result<Json<Value>, StatusCode>;
fn internal<E>(_: E) -> StatusCode { StatusCode::INTERNAL_SERVER_ERROR }
fn id() -> String { Uuid::new_v4().to_string() }
fn secret() -> String { let mut bytes = [0u8;32]; OsRng.fill_bytes(&mut bytes); hex::encode(bytes) }
fn digest(s: &str) -> String { hex::encode(Sha256::digest(s.as_bytes())) }
fn validate(c: &Credentials) -> Result<(), StatusCode> {
    if !(3..=64).contains(&c.username.len()) || !c.username.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        || !(12..=256).contains(&c.password.len()) || c.device.trim().is_empty() || c.device.len()>128 {
        return Err(StatusCode::BAD_REQUEST);
    } Ok(())
}
#[derive(Deserialize)]
struct Credentials { username: String, password: String, device: String, invitation: Option<String> }
async fn hash(password: String) -> Result<String,StatusCode> {
    tokio::task::spawn_blocking(move || Argon2::default().hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng)).map(|h|h.to_string()).map_err(internal)).await.map_err(internal)?
}
async fn verify(password: String, stored: String) -> Result<bool,StatusCode> {
    tokio::task::spawn_blocking(move || PasswordHash::new(&stored).map(|h|Argon2::default().verify_password(password.as_bytes(), &h).is_ok()).unwrap_or(false)).await.map_err(internal)
}
async fn session(db: &mut sqlx::SqliteConnection, user: &str, name: &str) -> Reply {
    let token=secret(); let device=id();
    sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES(?,?,?,?)")
        .bind(&device).bind(user).bind(name).bind(digest(&token)).execute(db).await.map_err(internal)?;
    Ok(Json(json!({"token":token,"device_id":device,"user_id":user})))
}
async fn setup(State(db):State<SqlitePool>, headers:HeaderMap, Json(c):Json<Credentials>) -> Reply {
    let expected=std::env::var("GROOVEDL_SETUP_TOKEN").unwrap_or_default();
    let supplied=headers.get("x-setup-token").and_then(|v|v.to_str().ok()).unwrap_or("");
    if expected.len()<32 || digest(&expected)!=digest(supplied) { return Err(StatusCode::FORBIDDEN); }
    validate(&c)?;
    let password=hash(c.password).await?; let user=id();
    let mut tx=db.begin().await.map_err(internal)?;
    let result=sqlx::query("INSERT INTO users(id,username,password_hash,role) SELECT ?,?,?,'admin' WHERE NOT EXISTS(SELECT 1 FROM users)")
        .bind(&user).bind(&c.username).bind(password).execute(&mut *tx).await.map_err(internal)?;
    if result.rows_affected()!=1 { return Err(StatusCode::CONFLICT); }
    let reply=session(&mut tx,&user,&c.device).await?;
    tx.commit().await.map_err(internal)?; Ok(reply)
}
async fn register(State(db):State<SqlitePool>, Json(c):Json<Credentials>) -> Reply {
    validate(&c)?;
    let invite=c.invitation.ok_or(StatusCode::FORBIDDEN)?;
    let password=hash(c.password).await?; let user=id();
    let mut tx=db.begin().await.map_err(internal)?;
    let used=sqlx::query("UPDATE invitations SET used_at=unixepoch() WHERE token_hash=? AND used_at IS NULL AND expires_at>unixepoch()")
        .bind(digest(&invite)).execute(&mut *tx).await.map_err(internal)?;
    if used.rows_affected()!=1 { return Err(StatusCode::FORBIDDEN); }
    let result=sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?,?) ON CONFLICT(username) DO NOTHING")
        .bind(&user).bind(&c.username).bind(password).execute(&mut *tx).await.map_err(internal)?;
    if result.rows_affected()!=1 { return Err(StatusCode::CONFLICT); }
    let reply=session(&mut tx,&user,&c.device).await?;
    tx.commit().await.map_err(internal)?; Ok(reply)
}
async fn login(State(db):State<SqlitePool>, Json(c):Json<Credentials>) -> Reply {
    validate(&c)?;
    let row=sqlx::query_as::<_,(String,String)>("SELECT id,password_hash FROM users WHERE username=?").bind(&c.username).fetch_optional(&db).await.map_err(internal)?;
    let Some((user,stored))=row else { return Err(StatusCode::UNAUTHORIZED); };
    if !verify(c.password,stored).await? { return Err(StatusCode::UNAUTHORIZED); }
    let mut conn=db.acquire().await.map_err(internal)?;
    session(&mut conn,&user,&c.device).await
}
async fn identity(db:&SqlitePool, headers:&HeaderMap)->Result<(String,String,String,String),StatusCode> {
    let token=headers.get("authorization").and_then(|v|v.to_str().ok()).and_then(|v|v.strip_prefix("Bearer ")).ok_or(StatusCode::UNAUTHORIZED)?;
    sqlx::query_as("SELECT u.id,u.username,u.role,d.id FROM users u JOIN devices d ON d.user_id=u.id WHERE d.token_hash=? AND d.revoked_at IS NULL")
        .bind(digest(token)).fetch_optional(db).await.map_err(internal)?.ok_or(StatusCode::UNAUTHORIZED)
}
async fn me(State(db):State<SqlitePool>,headers:HeaderMap)->Reply {
    let (id,username,role,device_id)=identity(&db,&headers).await?;
    Ok(Json(json!({"id":id,"username":username,"role":role,"device_id":device_id})))
}
async fn invite(State(db):State<SqlitePool>,headers:HeaderMap)->Reply {
    let (user,_,role,_)=identity(&db,&headers).await?;
    if role!="admin" { return Err(StatusCode::FORBIDDEN); }
    let token=secret();
    sqlx::query("INSERT INTO invitations(token_hash,created_by,expires_at) VALUES(?,?,unixepoch()+86400)")
        .bind(digest(&token)).bind(user).execute(&db).await.map_err(internal)?;
    Ok(Json(json!({"invitation":token,"expires_in":86400})))
}
async fn devices(State(db):State<SqlitePool>,headers:HeaderMap)->Reply {
    let (user,_,_,_)=identity(&db,&headers).await?;
    let rows=sqlx::query_as::<_,(String,String,String,Option<String>)>("SELECT id,name,created_at,revoked_at FROM devices WHERE user_id=? ORDER BY created_at")
        .bind(user).fetch_all(&db).await.map_err(internal)?;
    Ok(Json(json!(rows.into_iter().map(|(id,name,created_at,revoked_at)|json!({"id":id,"name":name,"created_at":created_at,"revoked_at":revoked_at})).collect::<Vec<_>>())))
}
async fn revoke(State(db):State<SqlitePool>,headers:HeaderMap,Path(device):Path<String>)->Reply {
    let (user,_,_,_)=identity(&db,&headers).await?;
    let result=sqlx::query("UPDATE devices SET revoked_at=CURRENT_TIMESTAMP WHERE user_id=? AND id=? AND revoked_at IS NULL")
        .bind(user).bind(device).execute(&db).await.map_err(internal)?;
    if result.rows_affected()!=1 { return Err(StatusCode::NOT_FOUND); }
    Ok(Json(json!({"status":"revoked"})))
}
async fn logout(State(db):State<SqlitePool>,headers:HeaderMap)->Reply {
    let (_,_,_,device)=identity(&db,&headers).await?;
    revoke(State(db),headers,Path(device)).await
}
async fn users(State(db):State<SqlitePool>,headers:HeaderMap)->Reply {
    let (_,_,role,_)=identity(&db,&headers).await?;
    if role!="admin" { return Err(StatusCode::FORBIDDEN); }
    let rows=sqlx::query_as::<_,(String,String,String,String)>("SELECT id,username,role,created_at FROM users ORDER BY username")
        .fetch_all(&db).await.map_err(internal)?;
    Ok(Json(json!(rows.into_iter().map(|(id,username,role,created_at)|json!({"id":id,"username":username,"role":role,"created_at":created_at})).collect::<Vec<_>>())))
}
pub fn routes()->Router<SqlitePool> {
    Router::new()
        .route("/api/v1/users",get(users))
        .route("/api/v1/setup",post(setup))
        .route("/api/v1/register",post(register))
        .route("/api/v1/login",post(login))
        .route("/api/v1/me",get(me))
        .route("/api/v1/invitations",post(invite))
        .route("/api/v1/devices",get(devices))
        .route("/api/v1/devices/{id}",delete(revoke))
        .route("/api/v1/logout",post(logout))
}
