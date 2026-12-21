//! Signing in to OpenRouter in the browser, instead of pasting a key: it then
//! hands the app a key of its own.
//! Docs: https://openrouter.ai/docs/guides/overview/auth/oauth
//!
//! It sends the browser back to the app with a code, but only to an https or
//! localhost address. When the app is open at any other address (over the
//! network), OpenRouter shows the code and the user brings it back.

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

/// How long a sign-in can take before it has to be started again.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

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

impl AppState {
    /// Start signing in to `service`, from a page open at `origin`. Returns the
    /// address to open, and how the code comes back: `auto`, or `code` if the
    /// user has to paste it.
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
        all.retain(|_, i| i.started.elapsed() < PATIENCE);
        all.insert(id.clone(), SignIn { verifier, started: Instant::now(), progress: Progress::Waiting });
        Ok(json!({ "id": id, "url": url, "back": back }))
    }

    /// How a sign-in is going (the page that started it asks).
    pub fn sign_in_status(&self, id: &str) -> Value {
        match self.sign_ins.0.lock().unwrap().get(id).map(|i| i.progress.clone()) {
            Some(Progress::Waiting | Progress::Busy) => json!({ "status": "waiting" }),
            Some(Progress::Done) => json!({ "status": "done" }),
            Some(Progress::Failed(e)) => json!({ "status": "failed", "error": e }),
            None => json!({ "status": "failed", "error": "that sign-in has expired: start it again" }),
        }
    }

    /// The service said no (`why`) to sign-in `id`.
    pub fn sign_in_refused(&self, id: &str, why: &str) {
        if let Some(i) = self.sign_ins.0.lock().unwrap().get_mut(id) {
            i.progress = Progress::Failed(why.to_string());
        }
    }

    /// Exchange the code for access, and keep that.
    pub async fn finish_sign_in(&self, id: &str, code: &str) -> Result<()> {
        let verifier = {
            let mut all = self.sign_ins.0.lock().unwrap();
            let i = all.get_mut(id).filter(|i| i.started.elapsed() < PATIENCE).ok_or_else(|| Error::invalid("that sign-in has expired: start it again"))?;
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

/// The code out of what was pasted, which may be the whole address.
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
