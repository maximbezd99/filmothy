//! Docs: https://openrouter.ai/docs/guides/overview/auth/oauth
//!
//! OpenRouter sends the browser back to the app at localhost. With the app open at any other
//! address, it shows the code and the user pastes it.

use super::AppState;
use crate::error::{Error, Result};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

const SIGN_IN_LASTS: Duration = Duration::from_secs(15 * 60);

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

/// By OAuth `state`.
#[derive(Default)]
pub struct SignIns(Mutex<HashMap<String, SignIn>>);

fn random() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("the system has no random numbers");
    URL_SAFE_NO_PAD.encode(b)
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

/// -> the address, and whether the browser can reach the app there.
fn way_back(origin: &str, port: u16) -> (String, bool) {
    let url = reqwest::Url::parse(origin).ok();
    let host = url.as_ref().and_then(|u| u.host_str()).unwrap_or_default();
    match &url {
        Some(u) if matches!(host, "localhost" | "127.0.0.1" | "[::1]") => (format!("http://localhost:{}", u.port_or_known_default().unwrap_or(port)), true),
        _ => (format!("http://localhost:{port}"), false),
    }
}

impl AppState {
    pub fn start_sign_in(&self, service: &str, origin: &str) -> Result<Value> {
        let (id, verifier) = (random(), random());
        let (home, reachable) = way_back(origin, self.port);
        let pkce = [("code_challenge", challenge(&verifier)), ("code_challenge_method", "S256".to_string())];
        let mut query: Vec<(&str, &str)> = pkce.iter().map(|(k, v)| (*k, v.as_str())).collect();
        if service != "openrouter" {
            return Err(Error::not_found("no such service"));
        }
        let callback = format!("{home}/oauth/openrouter");
        if reachable {
            query.extend([("callback_url", callback.as_str()), ("state", id.as_str())]);
        }
        let url = self.openrouter.sign_in_url(&query)?;
        let back = if reachable { "auto" } else { "code" };
        let mut all = self.sign_ins.0.lock().unwrap();
        all.retain(|_, i| i.started.elapsed() < SIGN_IN_LASTS);
        all.insert(id.clone(), SignIn { verifier, started: Instant::now(), progress: Progress::Waiting });
        Ok(json!({ "id": id, "url": url, "back": back }))
    }

    pub fn sign_in_status(&self, id: &str) -> Value {
        match self.sign_ins.0.lock().unwrap().get(id).map(|i| i.progress.clone()) {
            Some(Progress::Waiting | Progress::Busy) => json!({ "status": "waiting" }),
            Some(Progress::Done) => json!({ "status": "done" }),
            Some(Progress::Failed(e)) => json!({ "status": "failed", "error": e }),
            None => json!({ "status": "failed", "error": "that sign-in has expired: start it again" }),
        }
    }

    pub fn sign_in_refused(&self, id: &str, why: &str) {
        if let Some(i) = self.sign_ins.0.lock().unwrap().get_mut(id) {
            i.progress = Progress::Failed(why.to_string());
        }
    }

    pub async fn finish_sign_in(&self, id: &str, code: &str) -> Result<()> {
        let verifier = {
            let mut all = self.sign_ins.0.lock().unwrap();
            let i = all.get_mut(id).filter(|i| i.started.elapsed() < SIGN_IN_LASTS).ok_or_else(|| Error::invalid("that sign-in has expired: start it again"))?;
            match i.progress {
                Progress::Done => return Ok(()),
                Progress::Busy => return Err(Error::invalid("already signing in")),
                _ => i.progress = Progress::Busy,
            }
            i.verifier.clone()
        };
        let result = match self.openrouter.key_for_code(code, &verifier).await {
            Ok(key) => self.store_key(&key, None).await,
            Err(e) => Err(e),
        };
        if let Some(i) = self.sign_ins.0.lock().unwrap().get_mut(id) {
            i.progress = match &result {
                Ok(()) => Progress::Done,
                Err(e) => Progress::Failed(e.msg.clone()),
            };
        }
        result
    }
}

/// `text` is the code alone, or the whole address it came in.
pub fn pasted_code(text: &str, id: &str) -> Result<String> {
    let text = text.trim();
    let Some(q) = text.split_once('?').map(|(_, q)| q) else {
        return if text.is_empty() || text.contains(['/', ' ']) { Err(Error::invalid("that doesn't have the code in it")) } else { Ok(text.to_string()) };
    };
    let url = reqwest::Url::parse(&format!("http://localhost/?{q}")).map_err(|_| Error::invalid("that isn't a whole address"))?;
    let get = |k: &str| url.query_pairs().find(|p| p.0 == k).map(|p| p.1.into_owned());
    if get("state").is_some_and(|s| s != id) {
        return Err(Error::invalid("that address is from another sign-in: use the one from the tab that was just opened"));
    }
    get("code").ok_or_else(|| match get("error_description").or(get("error")) {
        Some(e) => Error::invalid(e),
        None => Error::invalid("that address doesn't have the code in it: copy it after approving access"),
    })
}
