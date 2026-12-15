use axum::{body::Body,http::{StatusCode,header},response::{Response,IntoResponse},middleware::Next,extract::Request};
use serde_json::{Value,json};
pub const LIMIT:usize=20*1024*1024;
// Serialize before committing mutations; a rejected budget never hides a committed write.
pub fn encode(value:Value)->Result<Response,StatusCode>{
 let bytes=serde_json::to_vec(&value).map_err(|_|StatusCode::INTERNAL_SERVER_ERROR)?;
 if bytes.len()>LIMIT{return Err(StatusCode::INSUFFICIENT_STORAGE);}
 Ok(([(header::CONTENT_TYPE,"application/json")],Body::from(bytes)).into_response())
}
pub async fn errors(req:Request,next:Next)->Response{
 let response=next.run(req).await;
 let status=response.status();
 if !status.is_client_error()&&!status.is_server_error(){return response;}
 let (code,message)=match status{
 StatusCode::BAD_REQUEST=>("invalid_request","Invalid request."),
 StatusCode::UNAUTHORIZED=>("unauthorized","Authentication required."),
 StatusCode::FORBIDDEN=>("forbidden","Operation forbidden."),
 StatusCode::NOT_FOUND=>("not_found","Resource not found."),
 StatusCode::CONFLICT=>("conflict","Request conflicts with current state."),
 StatusCode::PAYLOAD_TOO_LARGE=>("body_too_large","Request body exceeds limit."),
 StatusCode::UNSUPPORTED_MEDIA_TYPE=>("unsupported_media_type","Expected JSON content type."),
 StatusCode::UNPROCESSABLE_ENTITY=>("invalid_json","Invalid JSON fields."),
 StatusCode::TOO_MANY_REQUESTS=>("rate_limited","Retry with bounded backoff."),
 StatusCode::INSUFFICIENT_STORAGE=>("response_budget_exceeded","Response exceeds budget; split mutation batch. No mutations committed."),
 _=>("internal_error","Synchronization request failed.")
 };
 (status,axum::Json(json!({"error":{"code":code,"message":message}}))).into_response()
}
