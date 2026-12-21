//! Signing in to OpenRouter in the browser (see `app::connect`): starting,
//! asking how it's going, and where the browser comes back to.

use super::ApiResult;
use crate::app::{Shared, pasted_code};
use crate::error::Error;
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Html,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct StartBody {
    /// The address the app is open at in the browser (`location.origin`).
    origin: String,
}

/// Start signing in. Returns the address to open, and how the code comes
/// back: `auto`, or `code` if the user has to paste it.
pub async fn start(State(s): State<Shared>, Path(service): Path<String>, Json(b): Json<StartBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.start_sign_in(&service, &b.origin)?))
}

/// How a sign-in is going (the page that started it asks).
pub async fn status(State(s): State<Shared>, Path(id): Path<String>) -> Json<Value> {
    Json(s.sign_in_status(&id))
}

#[derive(Deserialize)]
pub struct Answer {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Where OpenRouter sends the browser back to.
pub async fn callback(State(s): State<Shared>, Query(a): Query<Answer>) -> (StatusCode, Html<String>) {
    let result = match (&a.code, &a.state) {
        (Some(code), Some(id)) => {
            // On its own task: closing the tab mustn't lose a code that's been used.
            let (s, id, code) = (s.clone(), id.clone(), code.clone());
            tokio::spawn(async move { s.finish_sign_in(&id, &code).await.map_err(|e| e.msg) }).await.unwrap_or_else(|e| Err(e.to_string()))
        }
        _ => {
            let why = a.error_description.or(a.error).unwrap_or_else(|| "access wasn't given".into());
            s.sign_in_refused(a.state.as_deref().unwrap_or_default(), &why);
            Err(why)
        }
    };
    let (status, title, text) = match result {
        Ok(()) => (StatusCode::OK, "Connected", "You can close this tab and go back to Moodboard.".to_string()),
        Err(e) => (StatusCode::BAD_REQUEST, "Not connected", format!("{}. Go back to Moodboard to try again.", escape(&e))),
    };
    (status, Html(format!(
        "<!DOCTYPE html><meta charset=utf-8><meta name=viewport content='width=device-width'><meta name=color-scheme content='light dark'><title>{title}</title>\
<body style='font:16px/1.5 system-ui;display:grid;place-content:center;height:90vh;margin:0 24px;text-align:center'><h1 style='font-size:22px;margin:0'>{title}</h1><p>{text}</p>\
<script>history.replaceState(null,'',location.pathname);{}</script>",
        if status == StatusCode::OK { "setTimeout(()=>window.close(),800)" } else { "" }
    )))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[derive(Deserialize)]
pub struct PastedBody {
    /// The code, or the whole address the browser ended up at.
    pasted: String,
}

/// Finish with what the user pasted.
pub async fn paste(State(s): State<Shared>, Path(id): Path<String>, Json(b): Json<PastedBody>) -> ApiResult<Json<Value>> {
    let code = pasted_code(&b.pasted, &id)?;
    tokio::spawn(async move { s.finish_sign_in(&id, &code).await }).await.map_err(|e| Error::internal(e.to_string()))??;
    Ok(Json(json!({ "status": "done" })))
}
