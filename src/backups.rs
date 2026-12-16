use axum::{extract::State,http::{HeaderMap,StatusCode,header},response::{IntoResponse,Response},routing::get,Router};
use serde_json::{Value,json};
use sqlx::{SqlitePool,SqliteConnection};
use crate::auth::identity;

fn internal<E>(_:E)->StatusCode{StatusCode::INTERNAL_SERVER_ERROR}
async fn records(conn:&mut SqliteConnection,user:&str,sql:&str)->Result<Vec<Value>,StatusCode>{
    let rows=sqlx::query_as::<_,(String,String,String,i64)>(sql).bind(user).fetch_all(conn).await.map_err(internal)?;
    rows.into_iter().map(|(key,kind,metadata,revision)|{
        let metadata:Value=crate::exact_json::parse(&metadata).map_err(internal)?;
        Ok(crate::taste::project(key,kind,revision,false,metadata))
    }).collect()
}
async fn export(State(db):State<SqlitePool>,headers:HeaderMap)->Result<Response,StatusCode>{
    let (user,_,_,_)=identity(&db,&headers).await?;
    let mut tx=db.begin().await.map_err(internal)?;
    let favourites=records(&mut tx,&user,"SELECT favourite_key,kind,metadata,revision FROM favourites WHERE user_id=? AND deleted=0 ORDER BY revision").await?;
    let profiles=records(&mut tx,&user,"SELECT profile_key,kind,metadata,revision FROM profiles WHERE user_id=? AND deleted=0 ORDER BY revision").await?;
    let library=records(&mut tx,&user,"SELECT library_key,kind,metadata,revision FROM library WHERE user_id=? AND deleted=0 ORDER BY revision").await?;
    let songs=records(&mut tx,&user,"SELECT song_key,kind,metadata,revision FROM songs WHERE user_id=? AND deleted=0 ORDER BY revision").await?;
    let mapping_rows=sqlx::query_as::<_,(String,String,i64)>("SELECT source_id,target_id,revision FROM media_mappings WHERE user_id=? AND target_id IS NOT NULL ORDER BY revision").bind(&user).fetch_all(&mut *tx).await.map_err(internal)?;
    let media_mappings:Vec<Value>=mapping_rows.into_iter().map(|(source,target,revision)|json!({"source":{"provider":"youtube","kind":"track","id":source},"target":{"provider":"tido","kind":"track","id":target},"state":"user_confirmed","revision":revision})).collect();
    let history_rows=sqlx::query_as::<_,(i64,String)>("SELECT revision,event_json FROM listening_events WHERE user_id=? AND event_json IS NOT NULL ORDER BY revision").bind(&user).fetch_all(&mut *tx).await.map_err(internal)?;
    let listening_history=history_rows.into_iter().map(|(revision,raw)|crate::exact_json::parse(&raw).map(|event|json!({"revision":revision,"event":event}))).collect::<Result<Vec<_>,_>>().map_err(internal)?;
    if media_mappings.iter().chain(listening_history.iter()).any(crate::taste::sensitive){return Err(StatusCode::INTERNAL_SERVER_ERROR);}
    let exported_at:String=sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%SZ','now')").fetch_one(&mut *tx).await.map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    let body=serde_json::to_vec_pretty(&json!({"format":"groovedl-personal-export","format_version":2,"exported_at":exported_at,"favourites":favourites,"profiles":profiles,"library":library,"songs":songs,"media_mappings":media_mappings,"listening_history":listening_history})).map_err(internal)?;
    Ok(([(header::CONTENT_TYPE,"application/json"),(header::CONTENT_DISPOSITION,"attachment; filename=groovedl-library.json"),(header::CACHE_CONTROL,"no-store"),(header::X_CONTENT_TYPE_OPTIONS,"nosniff")],body).into_response())
}
pub fn routes()->Router<SqlitePool>{Router::new().route("/api/v1/export",get(export)).layer(axum::middleware::from_fn(crate::sync_response::errors))}
#[cfg(test)]
mod tests{
    use super::*;
    use axum::{body::{Body,to_bytes},http::Request};
    use tower::ServiceExt;
    use sha2::{Sha256,Digest};
    #[tokio::test]
    async fn export_is_private_and_excludes_deleted(){
        let db=sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!().run(&db).await.unwrap();
        for (user,token) in [("alice","6666666666666666666666666666666666666666666666666666666666666666"),("bob","7777777777777777777777777777777777777777777777777777777777777777")]{
            sqlx::query("INSERT INTO users(id,username,password_hash) VALUES(?,?,'secret-hash')").bind(user).bind(user).execute(&db).await.unwrap();
            sqlx::query("INSERT INTO devices(id,user_id,name,token_hash) VALUES(?,?,'Test',?)").bind(user).bind(user).bind(hex::encode(Sha256::digest(token.as_bytes()))).execute(&db).await.unwrap();
            sqlx::query("INSERT INTO favourites(user_id,favourite_key,kind,metadata,deleted,revision) VALUES(?,'track:1','track',?,0,1)").bind(user).bind(json!({"title":user}).to_string()).execute(&db).await.unwrap();
        }
        sqlx::query("INSERT INTO favourites(user_id,favourite_key,kind,metadata,deleted,revision) VALUES('alice','track:2','track','{}',1,2)").execute(&db).await.unwrap();
        let request=Request::builder().uri("/api/v1/export").header("authorization","Bearer 6666666666666666666666666666666666666666666666666666666666666666").body(Body::empty()).unwrap();
        let response=routes().with_state(db.clone()).oneshot(request).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let bytes=to_bytes(response.into_body(),1024*1024).await.unwrap();
        let v:Value=serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["favourites"].as_array().unwrap().len(),1);
        assert_eq!(v["favourites"][0]["metadata"]["title"],"alice");
        let text=String::from_utf8(bytes.to_vec()).unwrap();
        assert!(!text.contains("secret-hash"));assert!(!text.contains("bob"));
        let response=routes().with_state(db).oneshot(Request::builder().uri("/api/v1/export").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(),StatusCode::UNAUTHORIZED);
    }
}
