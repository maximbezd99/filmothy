//! OpenRouter's API: image and video models and generation, embeddings for
//! search, and signing in. Only the conversation with OpenRouter is here;
//! what's done with the answers is in the app.

mod auth;
pub mod embed;
pub mod images;
pub mod videos;

use crate::error::Error;

const API_URL: &str = "https://openrouter.ai/api/v1";
const AUTH_PAGE: &str = "https://openrouter.ai/auth";

/// Where OpenRouter is, and the connection to it.
#[derive(Clone)]
pub struct Client {
    pub http: reqwest::Client,
    /// The API's address: OpenRouter's, or another (a proxy, or a stand-in in tests).
    base: String,
    /// The page where users sign in.
    auth_page: String,
}

impl Client {
    /// `base`: another address for OpenRouter (e.g. a proxy), if any.
    pub fn new(http: reqwest::Client, base: Option<&str>) -> Client {
        match base.map(str::trim).filter(|u| !u.is_empty()) {
            Some(b) => Client { http, base: b.trim_end_matches('/').to_string(), auth_page: format!("{}/auth", b.trim_end_matches('/')) },
            None => Client { http, base: API_URL.to_string(), auth_page: AUTH_PAGE.to_string() },
        }
    }

    /// The address of one of the API's endpoints (`path` starts with `/`).
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// Whether a URL is OpenRouter's (only those are sent the key).
    pub fn trusted(&self, url: &str) -> bool {
        let host = |u: &str| reqwest::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string));
        host(url).is_some_and(|h| h == "openrouter.ai" || h.ends_with(".openrouter.ai") || Some(h) == host(&self.base))
    }
}

/// An error that OpenRouter couldn't be reached.
fn unreachable(e: reqwest::Error) -> Error {
    Error::upstream(format!("couldn't reach OpenRouter: {e}"))
}
