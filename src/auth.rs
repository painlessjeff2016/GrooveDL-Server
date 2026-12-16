use axum::{extract::{State, Path}, http::{HeaderMap, StatusCode}, routing::{get, post, delete}, Json, Router};
use argon2::{Argon2, PasswordHasher, PasswordVerifier, password_hash::{SaltString, PasswordHash}};
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Sha256, Digest};
use sqlx::SqlitePool;
use uuid::Uuid;

use axum::{response::{IntoResponse,Response}, http::header};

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
// Bound expensive password operations even when requests arrive concurrently.
static PASSWORD_WORK: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
async fn throttle(db: &SqlitePool, scope: &str, limit: i64) -> Result<(), StatusCode> {
    let mut tx = db.begin().await.map_err(internal)?;
    sqlx::query("DELETE FROM auth_limits WHERE expires_at <= unixepoch()").execute(&mut *tx).await.map_err(internal)?;
    let changed = sqlx::query("INSERT INTO auth_limits(scope,attempts,expires_at) VALUES(?,1,unixepoch()+300) ON CONFLICT(scope) DO UPDATE SET attempts=attempts+1 WHERE attempts < ?")
        .bind(scope).bind(limit).execute(&mut *tx).await.map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    if changed.rows_affected()==0 { return Err(StatusCode::TOO_MANY_REQUESTS); }
    Ok(())
}
async fn hash(password: String) -> Result<String,StatusCode> {
    let permit = PASSWORD_WORK.try_acquire().map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    tokio::task::spawn_blocking(move || { let _permit=permit; Argon2::default().hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng)).map(|h|h.to_string()).map_err(internal) }).await.map_err(internal)?
}
async fn verify(password: String, stored: String) -> Result<bool,StatusCode> {
    let permit = PASSWORD_WORK.try_acquire().map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
    tokio::task::spawn_blocking(move || { let _permit=permit; PasswordHash::new(&stored).map(|h|Argon2::default().verify_password(password.as_bytes(), &h).is_ok()).unwrap_or(false) }).await.map_err(internal)
}
async fn session(db: &mut sqlx::SqliteConnection, user: &str, name: &str, browser:bool) -> Reply {
    let token=secret(); let device=id();
    sqlx::query("INSERT INTO devices(id,user_id,name,token_hash,session_kind,expires_at,last_seen_at) VALUES(?,?,?,?,?,CASE WHEN ? THEN unixepoch()+604800 ELSE NULL END,CASE WHEN ? THEN CURRENT_TIMESTAMP ELSE NULL END)")
        .bind(&device).bind(user).bind(name).bind(digest(&token)).bind(if browser{"browser"}else{"app"}).bind(browser).bind(browser).execute(db).await.map_err(internal)?;
    Ok(Json(json!({"token":token,"device_id":device,"user_id":user,"session_kind":if browser{"browser"}else{"app"},"expires_at":null})))
}
async fn setup(State(db):State<SqlitePool>, headers:HeaderMap, Json(c):Json<Credentials>) -> Reply {
    throttle(&db,"setup:global",10).await?;
    let expected=std::env::var("GROOVEDL_SETUP_TOKEN").unwrap_or_default();
    let supplied=headers.get("x-setup-token").and_then(|v|v.to_str().ok()).unwrap_or("");
    if expected.len()<32 || digest(&expected)!=digest(supplied) { return Err(StatusCode::FORBIDDEN); }
    validate(&c)?;
    let password=hash(c.password).await?; let user=id();
    let mut tx=db.begin().await.map_err(internal)?;
    let result=sqlx::query("INSERT INTO users(id,username,password_hash,role) SELECT ?,?,?,'admin' WHERE NOT EXISTS(SELECT 1 FROM users)")
        .bind(&user).bind(&c.username).bind(password).execute(&mut *tx).await.map_err(internal)?;
    if result.rows_affected()!=1 { return Err(StatusCode::CONFLICT); }
    let reply=session(&mut tx,&user,&c.device,false).await?;
    tx.commit().await.map_err(internal)?; Ok(reply)
}
async fn register_inner(db:SqlitePool,c:Credentials,browser:bool) -> Reply {
    validate(&c)?;
    throttle(&db,"register:global",20).await?;
    let invite=c.invitation.ok_or(StatusCode::UNPROCESSABLE_ENTITY)?;
    let valid: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM invitations WHERE token_hash=? AND used_at IS NULL AND expires_at>unixepoch()").bind(digest(&invite)).fetch_one(&db).await.map_err(internal)?;
    if valid==0 { return Err(StatusCode::FORBIDDEN); }
    let password=hash(c.password).await?; let user=id();
    let mut tx=db.begin().await.map_err(internal)?;
    let used=sqlx::query("UPDATE invitations SET used_at=unixepoch() WHERE token_hash=? AND used_at IS NULL AND expires_at>unixepoch()")
        .bind(digest(&invite)).execute(&mut *tx).await.map_err(internal)?;
    if used.rows_affected()!=1 { return Err(StatusCode::FORBIDDEN); }
    let result=sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?,?) ON CONFLICT(username) DO NOTHING")
        .bind(&user).bind(&c.username).bind(password).execute(&mut *tx).await.map_err(internal)?;
    if result.rows_affected()!=1 { return Err(StatusCode::CONFLICT); }
    let reply=session(&mut tx,&user,&c.device,browser).await?;
    tx.commit().await.map_err(internal)?; Ok(reply)
}
async fn login_inner(db:SqlitePool,c:Credentials,browser:bool) -> Reply {
    validate(&c)?;
    throttle(&db,"login:global",60).await?;
    throttle(&db,&format!("login:user:{}",c.username.to_ascii_lowercase()),5).await?;
    let row=sqlx::query_as::<_,(String,String)>("SELECT id,password_hash FROM users WHERE username=?").bind(&c.username).fetch_optional(&db).await.map_err(internal)?;
    let Some((user,stored))=row else { let _=hash(c.password).await?; return Err(StatusCode::UNAUTHORIZED); };
    if !verify(c.password,stored).await? { return Err(StatusCode::UNAUTHORIZED); }
    let mut conn=db.acquire().await.map_err(internal)?;
    session(&mut conn,&user,&c.device,browser).await
}
fn token_valid(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
fn browser_request(headers:&HeaderMap)->bool {
    let mut web=headers.get_all("x-groovedl-web").iter();
    let mut site=headers.get_all("sec-fetch-site").iter();
    web.next().and_then(|v|v.to_str().ok())==Some("1")&&web.next().is_none()
    &&site.next().is_none_or(|v|v.to_str().ok()==Some("same-origin"))&&site.next().is_none()
}
fn cookie_token(headers:&HeaderMap)->Result<Option<&str>,StatusCode>{
    let mut token=None;
    for field in headers.get_all(header::COOKIE).iter(){
        let raw=field.to_str().map_err(|_|StatusCode::UNAUTHORIZED)?;
        for pair in raw.split(';'){
            let pair=pair.trim();
            let (name,value)=pair.split_once('=').unwrap_or((pair,""));
            if name.trim()!="groovedl_session"{continue}
            if token.is_some()||name!="groovedl_session"||!token_valid(value){return Err(StatusCode::UNAUTHORIZED)}
            token=Some(value);
        }
    }
    Ok(token)
}
fn credential(headers:&HeaderMap)->Result<(&str,&'static str),StatusCode>{
    let cookie=cookie_token(headers)?;
    let mut auth=headers.get_all(header::AUTHORIZATION).iter();
    if let Some(value)=auth.next(){
        if auth.next().is_some()||cookie.is_some(){return Err(StatusCode::UNAUTHORIZED)}
        let (scheme,token)=value.to_str().ok().and_then(|v|v.split_once(' ')).ok_or(StatusCode::UNAUTHORIZED)?;
        if !scheme.eq_ignore_ascii_case("Bearer")||!token_valid(token){return Err(StatusCode::UNAUTHORIZED)}
        Ok((token,"app"))
    }else{
        if !browser_request(headers){return Err(StatusCode::UNAUTHORIZED)}
        Ok((cookie.ok_or(StatusCode::UNAUTHORIZED)?,"browser"))
    }
}
fn issuance_headers(headers:&HeaderMap,web:bool)->Result<(),StatusCode>{
    if web&&!browser_request(headers){return Err(StatusCode::FORBIDDEN)}
    if headers.contains_key(header::AUTHORIZATION){return Err(StatusCode::UNAUTHORIZED)}
    let cookie=cookie_token(headers)?;
    if !web&&cookie.is_some(){return Err(StatusCode::UNAUTHORIZED)}
    Ok(())
}
pub(crate) async fn identity(db:&SqlitePool, headers:&HeaderMap)->Result<(String,String,String,String),StatusCode> {
    let (token,kind)=credential(headers)?;
    let row: (String,String,String,String)=sqlx::query_as("SELECT u.id,u.username,u.role,d.id FROM users u JOIN devices d ON d.user_id=u.id WHERE d.token_hash=? AND d.session_kind=? AND d.revoked_at IS NULL AND (d.expires_at IS NULL OR d.expires_at>unixepoch())")
        .bind(digest(token)).bind(kind).fetch_optional(db).await.map_err(internal)?.ok_or(StatusCode::UNAUTHORIZED)?;
    sqlx::query("UPDATE devices SET last_seen_at=CURRENT_TIMESTAMP WHERE id=? AND (last_seen_at IS NULL OR last_seen_at<datetime('now','-60 seconds'))").bind(&row.3).execute(db).await.map_err(internal)?;
    Ok(row)
}
fn cookie(value:&str,age:u32)->String{
    let secure=if std::env::var("GROOVEDL_COOKIE_SECURE").as_deref()==Ok("false"){""}else{"; Secure"};
    format!("groovedl_session={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={age}{secure}")
}
async fn browser_session(reply:Json<Value>)->Result<Response,StatusCode>{
    let device=reply.0["device_id"].as_str().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let token=reply.0["token"].as_str().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(([(header::SET_COOKIE,cookie(token,604800)),(header::CACHE_CONTROL,"no-store".into())],Json(json!({"device_id":device,"user_id":reply.0["user_id"]}))).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginBody{username:String,password:String,device:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterBody{username:String,password:String,device:String,invitation:String}
fn parse_issuance(raw:&[u8],register:bool)->Result<Credentials,StatusCode>{
    let invalid=|_|StatusCode::UNPROCESSABLE_ENTITY;
    if raw.iter().copied().find(|b|!matches!(b,b' '|b'\n'|b'\r'|b'\t'))!=Some(b'{'){return Err(StatusCode::UNPROCESSABLE_ENTITY)}
    if register{
        let c:RegisterBody=serde_json::from_slice(raw).map_err(invalid)?;
        Ok(Credentials{username:c.username,password:c.password,device:c.device,invitation:Some(c.invitation)})
    }else{
        let c:LoginBody=serde_json::from_slice(raw).map_err(invalid)?;
        Ok(Credentials{username:c.username,password:c.password,device:c.device,invitation:None})
    }
}
async fn issue_request(db:SqlitePool,req:axum::extract::Request,register:bool,web:bool)->Result<Response,StatusCode>{
    issuance_headers(req.headers(),web)?;
    let mut types=req.headers().get_all(header::CONTENT_TYPE).iter();
    if !types.next().and_then(|v|v.to_str().ok()).is_some_and(|s|s.split(';').next().is_some_and(|x|x.trim().eq_ignore_ascii_case("application/json")))||types.next().is_some(){return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE)}
    let raw=axum::body::to_bytes(req.into_body(),2*1024*1024).await.map_err(|_|StatusCode::PAYLOAD_TOO_LARGE)?;
    let mut c=parse_issuance(&raw,register)?;
    if web{c.device="Web dashboard".into();}
    let reply=if register{register_inner(db,c,web).await?}else{login_inner(db,c,web).await?};
    if web{browser_session(reply).await}else{Ok(reply.into_response())}
}
async fn login(State(db):State<SqlitePool>,req:axum::extract::Request)->Result<Response,StatusCode>{issue_request(db,req,false,false).await}
async fn register(State(db):State<SqlitePool>,req:axum::extract::Request)->Result<Response,StatusCode>{issue_request(db,req,true,false).await}
async fn web_login(State(db):State<SqlitePool>,req:axum::extract::Request)->Result<Response,StatusCode>{issue_request(db,req,false,true).await}
async fn web_register(State(db):State<SqlitePool>,req:axum::extract::Request)->Result<Response,StatusCode>{issue_request(db,req,true,true).await}
async fn web_logout(State(db):State<SqlitePool>,headers:HeaderMap)->Result<Response,StatusCode>{
    issuance_headers(&headers,true)?;
    if let Some(token)=cookie_token(&headers)?{
        sqlx::query("UPDATE devices SET revoked_at=CURRENT_TIMESTAMP WHERE token_hash=? AND session_kind='browser' AND revoked_at IS NULL").bind(digest(token)).execute(&db).await.map_err(internal)?;
    }
    Ok(([(header::SET_COOKIE,cookie("",0)),(header::CACHE_CONTROL,"no-store".into())],Json(json!({"status":"revoked"}))).into_response())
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
    let rows=sqlx::query_as::<_,(String,String,String,Option<String>,String,Option<String>,Option<i64>,bool)>("SELECT id,name,created_at,revoked_at,session_kind,last_seen_at,expires_at,(expires_at IS NOT NULL AND expires_at<=unixepoch()) FROM devices WHERE user_id=? ORDER BY created_at DESC")
        .bind(user).fetch_all(&db).await.map_err(internal)?;
    Ok(Json(json!(rows.into_iter().map(|(id,name,created_at,revoked_at,session_kind,last_seen_at,expires_at,expired)|json!({"id":id,"name":name,"created_at":created_at,"revoked_at":revoked_at,"session_kind":session_kind,"last_seen_at":last_seen_at,"expires_at":expires_at,"expired":expired})).collect::<Vec<_>>())))
}
async fn clear_inactive(State(db):State<SqlitePool>,headers:HeaderMap)->Reply{
    let (user,_,_,_)=identity(&db,&headers).await?;
    let n=sqlx::query("DELETE FROM devices WHERE user_id=? AND (revoked_at IS NOT NULL OR expires_at<=unixepoch())").bind(user).execute(&db).await.map_err(internal)?.rows_affected();
    Ok(Json(json!({"removed":n})))
}
async fn revoke_others(State(db):State<SqlitePool>,headers:HeaderMap)->Reply{
    let (user,_,_,device)=identity(&db,&headers).await?;
    let n=sqlx::query("UPDATE devices SET revoked_at=CURRENT_TIMESTAMP WHERE user_id=? AND id<>? AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>unixepoch())").bind(user).bind(device).execute(&db).await.map_err(internal)?.rows_affected();
    Ok(Json(json!({"revoked":n})))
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

async fn auth_response(req:axum::extract::Request,next:axum::middleware::Next)->Response{
    let mut response=next.run(req).await;
    let status=response.status();
    if status.is_client_error()||status.is_server_error(){
        let (code,message)=match status.as_u16(){
            400=>("invalid_request","Invalid request."),
            401=>("unauthorized","Authentication required."),
            403=>("forbidden","Access denied."),
            404=>("not_found","Not found."),
            409=>("conflict","Request conflict."),
            413=>("body_too_large","Request body too large."),
            415=>("unsupported_media_type","Unsupported media type."),
            422=>("invalid_json","Invalid JSON fields."),
            429=>("rate_limited","Too many requests."),
            _=>("internal_error","Internal server error.")
        };
        response=(status,Json(json!({"error":{"code":code,"message":message}}))).into_response();
        if status==StatusCode::TOO_MANY_REQUESTS{response.headers_mut().insert(header::RETRY_AFTER,header::HeaderValue::from_static("300"));}
    }
    response.headers_mut().insert(header::CACHE_CONTROL,header::HeaderValue::from_static("no-store"));
    response
}

pub fn routes()->Router<SqlitePool> {
    Router::new()
        .route("/api/v1/web/login",post(web_login))
        .route("/api/v1/web/register",post(web_register))
        .route("/api/v1/web/logout",post(web_logout))
        .route("/api/v1/devices/inactive",delete(clear_inactive))
        .route("/api/v1/devices/revoke-others",post(revoke_others))
        .route("/api/v1/users",get(users))
        .route("/api/v1/setup",post(setup))
        .route("/api/v1/register",post(register))
        .route("/api/v1/login",post(login))
        .route("/api/v1/me",get(me))
        .route("/api/v1/invitations",post(invite))
        .route("/api/v1/devices",get(devices))
        .route("/api/v1/devices/{id}",delete(revoke))
        .route("/api/v1/logout",post(logout))
        .layer(axum::middleware::from_fn(auth_response))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::{Body,to_bytes}, http::{Request,Method}};
    use tower::ServiceExt;
    async fn db() -> SqlitePool {
        let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!().run(&db).await.unwrap();
        db
    }
    async fn call(db:&SqlitePool, method:Method, path:&str, token:Option<&str>, body:Value)->(StatusCode,Value) {
        let mut req=Request::builder().method(method).uri(path).header("content-type","application/json");
        if let Some(t)=token {req=req.header("authorization",format!("Bearer {t}"));}
        let r=routes().with_state(db.clone()).oneshot(req.body(Body::from(body.to_string())).unwrap()).await.unwrap();
        let status=r.status();
        let bytes=to_bytes(r.into_body(),1024*1024).await.unwrap();
        (status,serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
    #[tokio::test]
    async fn throttle_limits_and_expires() {
        let db=db().await;
        assert!(throttle(&db,"test",2).await.is_ok());
        assert!(throttle(&db,"test",2).await.is_ok());
        assert_eq!(throttle(&db,"test",2).await,Err(StatusCode::TOO_MANY_REQUESTS));
        sqlx::query("UPDATE auth_limits SET expires_at=0").execute(&db).await.unwrap();
        assert!(throttle(&db,"test",2).await.is_ok());
    }
    #[tokio::test]
    async fn login_invite_isolation_and_revocation() {
        let db=db().await;
        let password="long-test-password";
        let stored=hash(password.into()).await.unwrap();
        sqlx::query("INSERT INTO users(id,username,password_hash,role) VALUES('admin-id','admin',?,'admin')").bind(stored).execute(&db).await.unwrap();
        let credentials=json!({"username":"admin","password":password,"device":"Test"});
        assert_eq!(call(&db,Method::GET,"/api/v1/me",None,Value::Null).await.0,StatusCode::UNAUTHORIZED);
        let (s,a)=call(&db,Method::POST,"/api/v1/login",None,credentials).await;
        assert_eq!(s,StatusCode::OK);
        let token=a["token"].as_str().unwrap();
        let (s,i)=call(&db,Method::POST,"/api/v1/invitations",Some(token),Value::Null).await;
        assert_eq!(s,StatusCode::OK);
        let registration=json!({"username":"regular","password":password,"device":"Phone","invitation":i["invitation"]});
        let (s,u)=call(&db,Method::POST,"/api/v1/register",None,registration.clone()).await;
        assert_eq!(s,StatusCode::OK);
        let regular=u["token"].as_str().unwrap();
        assert_eq!(call(&db,Method::POST,"/api/v1/register",None,registration).await.0,StatusCode::FORBIDDEN);
        assert_eq!(call(&db,Method::GET,"/api/v1/users",Some(regular),Value::Null).await.0,StatusCode::FORBIDDEN);
        let (s,d)=call(&db,Method::GET,"/api/v1/devices",Some(regular),Value::Null).await;
        assert_eq!(s,StatusCode::OK);
        assert_eq!(d.as_array().unwrap().len(),1);
        assert_eq!(d[0]["id"],u["device_id"]);
        let path=format!("/api/v1/devices/{}",a["device_id"].as_str().unwrap());
        assert_eq!(call(&db,Method::DELETE,&path,Some(regular),Value::Null).await.0,StatusCode::NOT_FOUND);
        assert_eq!(call(&db,Method::POST,"/api/v1/logout",Some(regular),Value::Null).await.0,StatusCode::OK);
        assert_eq!(call(&db,Method::GET,"/api/v1/me",Some(regular),Value::Null).await.0,StatusCode::UNAUTHORIZED);
    }
}
