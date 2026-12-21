//! Signing in: OpenRouter hands the app a key of its own.
//! Docs: https://openrouter.ai/docs/guides/overview/auth/oauth

use super::{Client, unreachable};
use crate::error::{Error, Result};
use serde_json::{Value, json};

impl Client {
    /// The sign-in page, with `query`.
    pub fn sign_in_url(&self, query: &[(&str, &str)]) -> Result<String> {
        reqwest::Url::parse_with_params(&self.auth_page, query).map(String::from).map_err(|e| Error::upstream(format!("bad sign-in address: {e}")))
    }

    /// Trade the code the user came back with for a key.
    pub async fn key_for_code(&self, code: &str, verifier: &str) -> Result<String> {
        let resp = self.http.post(self.url("/auth/keys"))
            .json(&json!({ "code": code, "code_verifier": verifier, "code_challenge_method": "S256" }))
            .send().await.map_err(unreachable)?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or_default();
        match body["key"].as_str().filter(|_| status.is_success()) {
            Some(key) => Ok(key.to_string()),
            None => Err(Error::invalid(format!("OpenRouter didn't accept the code ({})", body["error"]["message"].as_str().unwrap_or(status.as_str())))),
        }
    }

    /// Check that OpenRouter takes a key.
    pub async fn check_key(&self, key: &str) -> Result<()> {
        let resp = self.http.get(self.url("/key")).bearer_auth(key).send().await.map_err(unreachable)?;
        match resp.status().as_u16() {
            200..=299 => Ok(()),
            401 | 403 => Err(Error::invalid("OpenRouter didn't accept that key")),
            code => Err(Error::upstream(format!("couldn't check the key with OpenRouter ({code})"))),
        }
    }
}
