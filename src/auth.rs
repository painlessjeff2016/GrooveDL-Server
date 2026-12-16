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

    // Actual HTTP requests driven by the independently accepted synthetic matrix.
    // Captures use disposable credentials only; never capture production requests.
    async fn capture(app:&Router,method:&str,path:&str,headers:Vec<(String,String)>,raw:String)->(StatusCode,Value,HeaderMap){
        let mut b=Request::builder().method(method).uri(path);
        for (name,value) in headers{b=b.header(name,value);}
        let r=app.clone().oneshot(b.body(Body::from(raw)).unwrap()).await.unwrap();
        let status=r.status();let h=r.headers().clone();
        assert_eq!(h[header::CACHE_CONTROL],"no-store");
        assert_eq!(h[header::CONTENT_TYPE],"application/json");
        if status==StatusCode::TOO_MANY_REQUESTS{assert_eq!(h[header::RETRY_AFTER],"300");}else{assert!(!h.contains_key(header::RETRY_AFTER));}
        let bytes=to_bytes(r.into_body(),2*1024*1024).await.unwrap();
        let value:Value=crate::exact_json::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
        if let Ok(file)=std::env::var("GROOVEDL_CONTRACT_CAPTURE"){
            use std::io::Write;
            let mut f=std::fs::OpenOptions::new().create(true).append(true).open(file).unwrap();
            let mut hs=json!({"Cache-Control":"no-store"});
            if status==StatusCode::TOO_MANY_REQUESTS{hs["Retry-After"]=json!("300");}
            // Replace issued secret in synthetic capture, retaining actual response shape.
            let mut captured=value.clone();if captured.get("token").is_some(){captured["token"]=json!("f".repeat(64));}
            writeln!(f,"{}",json!({"method":method,"path":path,"status":status.as_u16(),"content_type":"application/json","raw":captured.to_string(),"headers":hs,"auth_capture":true})).unwrap();
        }
        (status,value,h)
    }
    fn fixture()->Value{serde_json::from_str(include_str!("../tests/fixtures/auth-security-v2.json")).unwrap()}
    fn expected_error(f:&Value,status:u16)->Value{
        f["responses"].as_array().unwrap().iter().find(|x|x["status"].as_u64()==Some(status as u64)).unwrap()["body"].clone()
    }
    fn fields(v:&Value)->Vec<(String,String)>{
        v.as_array().map(|a|a.iter().map(|x|(x[0].as_str().unwrap().into(),x[1].as_str().unwrap().into())).collect()).unwrap_or_default()
    }
    async fn seed_account(db:&SqlitePool,user:&str,name:&str,password:&str){
        let stored=hash(password.into()).await.unwrap();
        sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?,?)").bind(user).bind(name).bind(stored).execute(db).await.unwrap();
    }
    async fn seed_device(db:&SqlitePool,user:&str,id:&str,token:&str,kind:&str,expires:Option<i64>,revoked:bool){
        sqlx::query("INSERT INTO devices(id,user_id,name,token_hash,session_kind,expires_at,revoked_at) VALUES(?,?,'Synthetic',?,?,?,CASE WHEN ? THEN CURRENT_TIMESTAMP ELSE NULL END)").bind(id).bind(user).bind(digest(token)).bind(kind).bind(expires).bind(revoked).execute(db).await.unwrap();
    }
    fn bearer(token:&str)->Vec<(String,String)>{vec![("authorization".into(),format!("Bearer {token}"))]}
    #[tokio::test]
    async fn accepted_credential_http_matrix(){
        let f=fixture();let db=db().await;
        sqlx::query("INSERT INTO users(id,username,password_hash) VALUES('opaque-existing-id','Example','unused')").execute(&db).await.unwrap();
        for (id,ch,kind,exp,revoked) in [("app",'a',"app",None,false),("browser",'b',"browser",None,false),("revoked",'d',"app",None,true),("expired",'e',"app",Some(0),false)]{
            seed_device(&db,"opaque-existing-id",id,&ch.to_string().repeat(64),kind,exp,revoked).await;
        }
        let app=routes().with_state(db.clone());
        for c in f["header_cases"].as_array().unwrap(){
            let (status,value,_)=capture(&app,"GET","/api/v1/me",fields(&c["headers"]),String::new()).await;
            assert_eq!(status.as_u16() as u64,c["status"].as_u64().unwrap(),"{}",c["name"]);
            if status==StatusCode::OK{assert_eq!(value["id"],"opaque-existing-id");assert_eq!(value["device_id"],c["kind"]);}else{assert_eq!(value,expected_error(&f,401));}
        }
    }
    #[tokio::test]
    async fn accepted_issuance_http_matrix(){
        let f=fixture();
        for c in f["requests"].as_array().unwrap(){
            let db=db().await;let endpoint=c["endpoint"].as_str().unwrap();
            let raw=c["raw"].as_str().unwrap();
            let expected=c["status"].as_u64().unwrap() as u16;
            let parsed:Value=serde_json::from_str(raw).unwrap_or(Value::Null);
            if endpoint=="login"&&expected==200{
                seed_account(&db,"opaque-existing-id",parsed["username"].as_str().unwrap(),parsed["password"].as_str().unwrap()).await;
            }
            if endpoint=="register"{
                seed_account(&db,"inviter","inviter","synthetic-inviter-password").await;
                sqlx::query("INSERT INTO invitations(token_hash,created_by,expires_at) VALUES(?,'inviter',unixepoch()+86400)").bind(digest("synthetic")).execute(&db).await.unwrap();
                if c["collision"]==true{seed_account(&db,"existing","Example","synthetic-existing-password").await;}
            }
            if c["throttled"]==true{
                let (scope,limit)=if endpoint=="register"{("register:global",20_i64)}else{("login:user:example",5_i64)};
                sqlx::query("INSERT INTO auth_limits(scope,attempts,expires_at) VALUES(?,?,unixepoch()+300)").bind(scope).bind(limit).execute(&db).await.unwrap();
            }
            let mut h=fields(&c["headers"]);if let Some(ct)=c["content_type"].as_str(){h.push(("content-type".into(),ct.into()));}
            let app=routes().with_state(db.clone());let path=format!("/api/v1/{endpoint}");
            let body=if let Some(n)=c["repeat"].as_u64(){"x".repeat(n as usize)}else{raw.into()};
            let (status,value,_)=capture(&app,"POST",&path,h,body).await;
            assert_eq!(status.as_u16(),expected,"{}",c["name"]);
            if expected==200{
                assert_eq!(value["session_kind"],"app");assert!(value["expires_at"].is_null());
                let token=value["token"].as_str().unwrap();assert!(token_valid(token));
                let device=value["device_id"].as_str().unwrap();assert_eq!(Uuid::parse_str(device).unwrap().get_version_num(),4);
                let (status,me,_)=capture(&app,"GET","/api/v1/me",bearer(token),String::new()).await;assert_eq!(status,200);
                assert_eq!(me["id"],value["user_id"]);assert_eq!(me["device_id"],value["device_id"]);
                if endpoint=="login"{assert_eq!(me["id"],"opaque-existing-id");}else{assert_eq!(Uuid::parse_str(me["id"].as_str().unwrap()).unwrap().get_version_num(),4);}
                let expiry:Option<i64>=sqlx::query_scalar("SELECT expires_at FROM devices WHERE id=?").bind(device).fetch_one(&db).await.unwrap();assert!(expiry.is_none());
            }else{assert_eq!(value,expected_error(&f,expected));}
        }
    }
    #[tokio::test]
    async fn actual_auth_lifecycle_and_web_rollback(){
        let f=fixture();let db=db().await;
        seed_account(&db,"opaque-existing-id","Example","synthetic-password").await;
        seed_account(&db,"other","other","synthetic-password").await;
        let token="a".repeat(64);let other="b".repeat(64);
        seed_device(&db,"opaque-existing-id","existing-device",&token,"app",None,false).await;
        seed_device(&db,"other","foreign-device",&other,"app",None,false).await;
        let app=routes().with_state(db.clone());
        let body=json!({"username":"Example","password":"synthetic-password","device":"Phone"}).to_string();
        let ct=vec![("content-type".into(),"application/json".into())];
        let (status,wrong,_)=capture(&app,"POST","/api/v1/login",ct.clone(),body.replace("synthetic-password","incorrect-password")).await;assert_eq!(status,401);
        let (status,unknown,_)=capture(&app,"POST","/api/v1/login",ct.clone(),body.replace("Example","Unknown")).await;assert_eq!(status,401);assert_eq!(wrong,unknown);
        let mut web=ct.clone();web.push(("x-groovedl-web".into(),"1".into()));
        let (status,issued,h)=capture(&app,"POST","/api/v1/web/login",web.clone(),body.clone()).await;assert_eq!(status,200);assert_eq!(issued["user_id"],"opaque-existing-id");assert!(issued.get("token").is_none());
        let cookie=h[header::SET_COOKIE].to_str().unwrap();assert!(cookie.contains("HttpOnly"));assert!(cookie.contains("SameSite=Strict"));assert!(cookie.contains("Max-Age=604800"));
        let browser_token=cookie.split(';').next().unwrap().strip_prefix("groovedl_session=").unwrap();
        let device=issued["device_id"].as_str().unwrap();
        let (kind,expiry):(String,i64)=sqlx::query_as("SELECT session_kind,expires_at FROM devices WHERE id=?").bind(device).fetch_one(&db).await.unwrap();assert_eq!(kind,"browser");let now:i64=sqlx::query_scalar("SELECT unixepoch()").fetch_one(&db).await.unwrap();assert!((604790..=604800).contains(&(expiry-now)));
        assert_eq!(capture(&app,"GET","/api/v1/me",bearer(browser_token),String::new()).await.0,401);
        let browser_headers=vec![("cookie".into(),format!("groovedl_session={browser_token}")),("x-groovedl-web".into(),"1".into())];
        assert_eq!(capture(&app,"GET","/api/v1/me",browser_headers.clone(),String::new()).await.0,200);
        let (status,list,_)=capture(&app,"GET","/api/v1/devices",bearer(&token),String::new()).await;assert_eq!(status,200);assert_eq!(list.as_array().unwrap().len(),2);
        assert_eq!(capture(&app,"DELETE","/api/v1/devices/foreign-device",bearer(&token),String::new()).await.0,404);
        assert_eq!(capture(&app,"DELETE","/api/v1/devices/foreign-device",bearer(&other),String::new()).await.0,200);
        let (status,r,_)=capture(&app,"POST","/api/v1/devices/revoke-others",bearer(&token),String::new()).await;assert_eq!(status,200);assert_eq!(r["revoked"],1);
        assert_eq!(capture(&app,"GET","/api/v1/me",browser_headers,String::new()).await.0,401);
        let (status,r,_)=capture(&app,"DELETE","/api/v1/devices/inactive",bearer(&token),String::new()).await;assert_eq!(status,200);assert_eq!(r["removed"],1);
        sqlx::query("INSERT INTO invitations(token_hash,created_by,expires_at) VALUES(?,'opaque-existing-id',unixepoch()+86400)").bind(digest("synthetic")).execute(&db).await.unwrap();
        sqlx::query("CREATE TRIGGER reject_browser BEFORE INSERT ON devices WHEN NEW.session_kind='browser' BEGIN SELECT RAISE(ABORT,'synthetic failure'); END").execute(&db).await.unwrap();
        let reg=json!({"username":"NewUser","password":"synthetic-password","device":"Phone","invitation":"synthetic"}).to_string();
        let (status,error,h)=capture(&app,"POST","/api/v1/web/register",web.clone(),reg.clone()).await;assert_eq!(status,500);assert_eq!(error,expected_error(&f,500));assert!(!h.contains_key(header::SET_COOKIE));
        let count:i64=sqlx::query_scalar("SELECT count(*) FROM users WHERE username='NewUser'").fetch_one(&db).await.unwrap();assert_eq!(count,0);
        let used:Option<i64>=sqlx::query_scalar("SELECT used_at FROM invitations WHERE token_hash=?").bind(digest("synthetic")).fetch_one(&db).await.unwrap();assert!(used.is_none());
        sqlx::query("DROP TRIGGER reject_browser").execute(&db).await.unwrap();
        let (status,issued,_)=capture(&app,"POST","/api/v1/web/register",web,reg).await;assert_eq!(status,200);assert_eq!(Uuid::parse_str(issued["user_id"].as_str().unwrap()).unwrap().get_version_num(),4);
        // Saturation is a real handler 429, not a synthetic error response.
        let permits=PASSWORD_WORK.acquire_many(2).await.unwrap();
        let (status,error,_)=capture(&app,"POST","/api/v1/login",ct,body).await;assert_eq!(status,429);assert_eq!(error,expected_error(&f,429));drop(permits);
        assert_eq!(capture(&app,"POST","/api/v1/logout",bearer(&token),String::new()).await.0,200);
        assert_eq!(capture(&app,"POST","/api/v1/logout",bearer(&token),String::new()).await.0,401);
        for (method,path) in [("GET","/api/v1/devices"),("DELETE","/api/v1/devices/existing-device"),("POST","/api/v1/devices/revoke-others"),("DELETE","/api/v1/devices/inactive")]{assert_eq!(capture(&app,method,path,bearer(&token),String::new()).await.0,401);}
    }

}
