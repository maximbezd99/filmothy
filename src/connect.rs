//! Signing in to OpenRouter in the browser, instead of pasting a key: it then
//! hands the app a key of its own.
//! Docs: https://openrouter.ai/docs/guides/overview/auth/oauth
//!
//! It sends the browser back to the app with a code, but only to an https or
//! localhost address. When the app is open at any other address (over the
//! network), OpenRouter shows the code and the user brings it back.

use crate::generate::{self, upstream};
use crate::ops::{ApiError, AppState, OpResult, Shared, bad, not_found};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
    response::Html,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

/// How long a sign-in can take before it has to be started again.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

// ---------- signing in ----------

#[derive(Clone, PartialEq)]
enum Progress {
    Waiting,
    /// The code is being exchanged: it only works once.
    Busy,
    Done,
    Failed(String),
}

struct SignIn {
    verifier: String,
    started: Instant,
    progress: Progress,
}

/// Sign-ins under way, by their `state`: a random string only this app and the
/// service know, which ties the answer to the question.
static SIGN_INS: LazyLock<Mutex<HashMap<String, SignIn>>> = LazyLock::new(Mutex::default);

fn random() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("the system has no random numbers");
    URL_SAFE_NO_PAD.encode(b)
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

fn with_query(url: &str, query: &[(&str, &str)]) -> OpResult<String> {
    reqwest::Url::parse_with_params(url, query).map(String::from).map_err(|e| upstream(format!("bad sign-in address: {e}")))
}

#[derive(Deserialize)]
pub struct StartBody {
    /// The address the app is open at in the browser (`location.origin`).
    origin: String,
}

/// The app's own address for the browser to come back to, and whether the
/// browser can actually reach the app there.
fn way_back(origin: &str, port: u16) -> (String, bool) {
    let url = reqwest::Url::parse(origin).ok();
    let host = url.as_ref().and_then(|u| u.host_str()).unwrap_or_default();
    match &url {
        Some(u) if matches!(host, "localhost" | "127.0.0.1" | "[::1]") => (format!("http://localhost:{}", u.port_or_known_default().unwrap_or(port)), true),
        _ => (format!("http://localhost:{port}"), false),
    }
}

/// Start signing in. Returns the address to open, and how the code comes
/// back: `auto`, or `code` if the user has to paste it.
pub async fn start(State(s): State<Shared>, Path(service): Path<String>, Json(b): Json<StartBody>) -> Result<Json<Value>, ApiError> {
    let (id, verifier) = (random(), random());
    let (home, reachable) = way_back(&b.origin, s.port);
    let pkce = [("code_challenge", challenge(&verifier)), ("code_challenge_method", "S256".to_string())];
    let mut query: Vec<(&str, &str)> = pkce.iter().map(|(k, v)| (*k, v.as_str())).collect();
    if service != "openrouter" {
        return Err(not_found("no such service"));
    }
    let callback = format!("{home}/oauth/openrouter");
    if reachable {
        query.extend([("callback_url", callback.as_str()), ("state", id.as_str())]);
    }
    let page = match std::env::var("OPENROUTER_BASE_URL").ok().filter(|u| !u.is_empty()) {
        Some(base) => format!("{}/auth", base.trim_end_matches('/')),
        None => "https://openrouter.ai/auth".into(),
    };
    let url = with_query(&page, &query)?;
    let back = if reachable { "auto" } else { "code" };
    let mut all = SIGN_INS.lock().unwrap();
    all.retain(|_, i| i.started.elapsed() < PATIENCE);
    all.insert(id.clone(), SignIn { verifier, started: Instant::now(), progress: Progress::Waiting });
    Ok(Json(json!({ "id": id, "url": url, "back": back })))
}

/// How a sign-in is going (the page that started it asks).
pub async fn status(Path(id): Path<String>) -> Json<Value> {
    Json(match SIGN_INS.lock().unwrap().get(&id).map(|i| i.progress.clone()) {
        Some(Progress::Waiting | Progress::Busy) => json!({ "status": "waiting" }),
        Some(Progress::Done) => json!({ "status": "done" }),
        Some(Progress::Failed(e)) => json!({ "status": "failed", "error": e }),
        None => json!({ "status": "failed", "error": "that sign-in has expired: start it again" }),
    })
}

/// Exchange the code for access, and keep that.
async fn finish(s: &Shared, id: &str, code: &str) -> OpResult<()> {
    let verifier = {
        let mut all = SIGN_INS.lock().unwrap();
        let i = all.get_mut(id).filter(|i| i.started.elapsed() < PATIENCE).ok_or_else(|| bad("that sign-in has expired: start it again"))?;
        match i.progress {
            Progress::Done => return Ok(()),
            Progress::Busy => return Err(bad("already signing in")),
            _ => i.progress = Progress::Busy,
        }
        i.verifier.clone()
    };
    let result = openrouter_key(s, code, &verifier).await;
    if let Some(i) = SIGN_INS.lock().unwrap().get_mut(id) {
        i.progress = match &result {
            Ok(()) => Progress::Done,
            Err(e) => Progress::Failed(e.1.clone()),
        };
    }
    result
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
            tokio::spawn(async move { finish(&s, &id, &code).await.map_err(|e| e.1) }).await.unwrap_or_else(|e| Err(e.to_string()))
        }
        _ => {
            let why = a.error_description.or(a.error).unwrap_or_else(|| "access wasn't given".into());
            if let Some(i) = SIGN_INS.lock().unwrap().get_mut(a.state.as_deref().unwrap_or_default()) {
                i.progress = Progress::Failed(why.clone());
            }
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

/// The code out of what was pasted, which may be the whole address.
fn pasted_code(text: &str, id: &str) -> OpResult<String> {
    let text = text.trim();
    let Some(q) = text.split_once('?').map(|(_, q)| q) else {
        return if text.is_empty() || text.contains(['/', ' ']) { Err(bad("that doesn't have the code in it")) } else { Ok(text.to_string()) };
    };
    let url = reqwest::Url::parse(&format!("http://localhost/?{q}")).map_err(|_| bad("that isn't a whole address"))?;
    let get = |k: &str| url.query_pairs().find(|p| p.0 == k).map(|p| p.1.into_owned());
    if get("state").is_some_and(|s| s != id) {
        return Err(bad("that address is from another sign-in: use the one from the tab that was just opened"));
    }
    get("code").ok_or_else(|| match get("error_description").or(get("error")) {
        Some(e) => bad(e),
        None => bad("that address doesn't have the code in it: copy it after approving access"),
    })
}

/// Finish with what the user pasted.
pub async fn paste(State(s): State<Shared>, Path(id): Path<String>, Json(b): Json<PastedBody>) -> Result<Json<Value>, ApiError> {
    let code = pasted_code(&b.pasted, &id)?;
    tokio::spawn(async move { finish(&s, &id, &code).await }).await.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
    Ok(Json(json!({ "status": "done" })))
}

// ---------- OpenRouter ----------

async fn openrouter_key(s: &AppState, code: &str, verifier: &str) -> OpResult<()> {
    let resp = s.http.post(format!("{}/auth/keys", generate::api()))
        .json(&json!({ "code": code, "code_verifier": verifier, "code_challenge_method": "S256" }))
        .send().await.map_err(|e| upstream(format!("couldn't reach OpenRouter: {e}")))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or_default();
    match body["key"].as_str().filter(|_| status.is_success()) {
        Some(key) => generate::save_key(s, key).await,
        None => Err(bad(format!("OpenRouter didn't accept the code ({})", body["error"]["message"].as_str().unwrap_or(status.as_str())))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce() {
        // the example of RFC 7636
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert!(random().len() == 43 && random() != random());
    }

    #[test]
    fn where_the_browser_comes_back() {
        assert_eq!(way_back("http://127.0.0.1:9000", 7878), ("http://localhost:9000".into(), true));
        assert_eq!(way_back("http://localhost:7878", 7878), ("http://localhost:7878".into(), true));
        assert_eq!(way_back("http://192.168.1.10:7878", 7878), ("http://localhost:7878".into(), false));
    }

    #[test]
    fn reads_what_was_pasted() {
        assert_eq!(pasted_code(" abc ", "s").unwrap(), "abc");
        assert_eq!(pasted_code("http://localhost:7878/oauth/openrouter?code=a%2Bb&state=s", "s").unwrap(), "a+b");
        for wrong in ["", "http://localhost:7878/", "http://localhost/?code=a&state=other", "http://localhost/?error=access_denied&state=s"] {
            assert!(pasted_code(wrong, "s").is_err(), "{wrong}");
        }
    }
}
