//! How an assistant signs in: OAuth 2.1 as the MCP specification has it, with the app as its own authorization server.
//! <https://modelcontextprotocol.io/specification/2025-11-25/basic/authorization>
//!
//! It registers itself (RFC 7591), sends the user's browser here to allow it, and trades the code it gets for tokens.

use super::{AtDoor, Door, Who, visit::Visit, page};
use crate::auth::{ACCESS_LASTS, Token, random};
use axum::{
    Form, Json, Router,
    extract::{Query, State, rejection::{FormRejection, JsonRejection}},
    http::{StatusCode, header},
    response::{IntoResponse, Redirect, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, sync::{Arc, Mutex}, time::{Duration, Instant}};

pub(super) const AUTHORIZE: &str = "/oauth/authorize";
pub(super) const ABOUT_MCP: &str = "/.well-known/oauth-protected-resource/mcp";
const CODE_LASTS: Duration = Duration::from_secs(5 * 60);

/// Given out and not yet traded for tokens.
#[derive(Default)]
pub(super) struct Codes(Mutex<HashMap<String, Code>>);

struct Code {
    client: String,
    back: String,
    challenge: String,
    given: Instant,
}

pub(super) fn routes() -> Router<Arc<Door>> {
    Router::new()
        .route(ABOUT_MCP, get(about_mcp))
        .route("/.well-known/oauth-protected-resource", get(about_mcp))
        .route("/.well-known/oauth-authorization-server", get(about))
        .route("/oauth/register", post(register))
        .route(AUTHORIZE, get(ask).post(answer))
        .route("/oauth/token", post(token))
}

async fn about_mcp(visit: Visit) -> Json<Value> {
    let origin = visit.origin;
    Json(json!({
        "resource": format!("{origin}/mcp"),
        "resource_name": "Filmothy",
        "authorization_servers": [origin],
        "bearer_methods_supported": ["header"],
    }))
}

async fn about(visit: Visit) -> Json<Value> {
    let origin = visit.origin;
    Json(json!({
        "issuer": origin,
        "authorization_endpoint": format!("{origin}{AUTHORIZE}"),
        "token_endpoint": format!("{origin}/oauth/token"),
        "registration_endpoint": format!("{origin}/oauth/register"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "authorization_response_iss_parameter_supported": true,
    }))
}

fn refused(error: &str, why: &str) -> Response {
    let said = json!({ "error": error, "error_description": why });
    (StatusCode::BAD_REQUEST, [(header::CACHE_CONTROL, "no-store")], Json(said)).into_response()
}

fn on_this_computer(url: &Url) -> bool {
    url.scheme() == "http" && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// An assistant's own site, a program on the user's computer, or an app that has given itself a scheme (`cursor://`).
fn may_go_to(back: &str) -> bool {
    let Ok(url) = Url::parse(back) else { return false };
    let page = ["javascript", "data", "vbscript", "blob", "file", "about", "http"].contains(&url.scheme());
    url.fragment().is_none() && url.username().is_empty() && (!page || on_this_computer(&url))
}

/// A program on the user's computer takes any port that's free when it asks (RFC 8252, 7.3).
fn same_place(registered: &str, asked: &str) -> bool {
    let any_port = |s: &str| Url::parse(s).ok().filter(on_this_computer).and_then(|mut u| u.set_port(None).ok().map(|()| u));
    registered == asked || any_port(registered).is_some_and(|r| any_port(asked) == Some(r))
}

#[derive(Deserialize)]
struct Registering {
    #[serde(default)]
    client_name: String,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

async fn register(State(door): AtDoor, body: Result<Json<Registering>, JsonRejection>) -> Response {
    let Ok(Json(r)) = body else { return refused("invalid_client_metadata", "that isn't a client's metadata as JSON") };
    let long = r.redirect_uris.len() > 10 || r.redirect_uris.iter().map(String::len).sum::<usize>() > 2000;
    if r.redirect_uris.is_empty() || long || !r.redirect_uris.iter().all(|u| may_go_to(u)) {
        return refused("invalid_redirect_uri", "redirect_uris takes 1 to 10 addresses: https, http on localhost, or an app's own scheme");
    }
    let name: String = r.client_name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    let name = if name.is_empty() { "An assistant".to_string() } else { name };
    let id = door.auth.sign(&Token::Client { name: name.clone(), back: r.redirect_uris.clone() });
    let said = json!({
        "client_id": id,
        "client_name": name,
        "redirect_uris": r.redirect_uris,
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    (StatusCode::CREATED, [(header::CACHE_CONTROL, "no-store")], Json(said)).into_response()
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Wish {
    response_type: String,
    client_id: String,
    redirect_uri: String,
    code_challenge: String,
    code_challenge_method: String,
    state: Option<String>,
    resource: Option<String>,
}

/// `url` with more in its query.
fn with(url: &str, more: &[(&str, &str)]) -> String {
    let mut url = Url::parse(url).expect("it was read when it was registered");
    url.query_pairs_mut().extend_pairs(more);
    url.into()
}

/// `{origin}/mcp`, however its end is written.
fn is_ours(resource: &Option<String>, visit: &Visit) -> bool {
    resource.as_deref().is_none_or(|r| {
        let r = r.trim_end_matches('/');
        r.eq_ignore_ascii_case(&visit.origin) || r.eq_ignore_ascii_case(&format!("{}/mcp", visit.origin))
    })
}

impl Wish {
    /// Who asks. `Err`: the answer. It's only sent on to where the assistant said once that's known to be its own.
    fn asker(&self, door: &Door, visit: &Visit) -> Result<String, Box<Response>> {
        let wrong = |why| Box::new((StatusCode::BAD_REQUEST, page::wrong(why)).into_response());
        let Some(Token::Client { name, back }) = door.auth.read(&self.client_id) else {
            return Err(wrong("Filmothy doesn’t know this assistant, perhaps because the passcode was changed. Remove the connection there and add it again."));
        };
        if !back.iter().any(|b| same_place(b, &self.redirect_uri)) {
            return Err(wrong("The answer would go to an address this assistant hasn’t registered."));
        }
        let refuse = |error, why| Err(Box::new(Redirect::to(&self.back(visit, &[("error", error), ("error_description", why)])).into_response()));
        if self.response_type != "code" {
            return refuse("unsupported_response_type", "response_type must be code");
        }
        if self.code_challenge_method != "S256" || self.code_challenge.len() != 43 {
            return refuse("invalid_request", "PKCE with S256 is needed");
        }
        if !is_ours(&self.resource, visit) {
            return refuse("invalid_target", "resource must be the address of this MCP server");
        }
        Ok(name)
    }

    fn back(&self, visit: &Visit, said: &[(&str, &str)]) -> String {
        let mut said = said.to_vec();
        said.extend(self.state.as_deref().map(|s| ("state", s)));
        said.push(("iss", &visit.origin));
        with(&self.redirect_uri, &said)
    }

    fn page(&self, name: &str, visit: &Visit, signed_in: bool, username: &str, error: &str) -> Response {
        let to = Url::parse(&self.redirect_uri).ok();
        let to = to.as_ref().map_or("", |u| if on_this_computer(u) { "a program on your computer" } else { u.host_str().unwrap_or(u.scheme()) });
        let mut sent = vec![
            ("response_type", self.response_type.as_str()), ("client_id", &self.client_id), ("redirect_uri", &self.redirect_uri),
            ("code_challenge", &self.code_challenge), ("code_challenge_method", &self.code_challenge_method),
        ];
        sent.extend(self.state.as_deref().map(|s| ("state", s)));
        sent.extend(self.resource.as_deref().map(|r| ("resource", r)));
        let refuse = self.back(visit, &[("error", "access_denied")]);
        page::allow(&page::Allow { name, to, refuse: &refuse, signed_in, username, error }, &sent)
    }
}

async fn ask(State(door): AtDoor, visit: Visit, headers: axum::http::HeaderMap, Query(wish): Query<Wish>) -> Response {
    match wish.asker(&door, &visit) {
        Ok(name) => wish.page(&name, &visit, door.signed_in(&headers), "", ""),
        Err(said) => *said,
    }
}

#[derive(Deserialize)]
struct Allowed {
    #[serde(flatten)]
    wish: Wish,
    #[serde(flatten)]
    who: Who,
}

async fn answer(State(door): AtDoor, visit: Visit, headers: axum::http::HeaderMap, Form(Allowed { wish, who }): Form<Allowed>) -> Response {
    let name = match wish.asker(&door, &visit) {
        Ok(name) => name,
        Err(said) => return *said,
    };
    let signed_in = door.signed_in(&headers);
    if !signed_in && let Err((status, why)) = door.check(&who, &visit).await {
        return (status, wish.page(&name, &visit, false, &who.username, why)).into_response();
    }
    let code = random();
    let mut resp = Redirect::to(&wish.back(&visit, &[("code", &code)])).into_response();
    if !signed_in {
        door.give_cookie(&mut resp, &visit);
    }
    let mut codes = door.codes.0.lock().unwrap();
    codes.retain(|_, c| c.given.elapsed() < CODE_LASTS);
    codes.insert(code, Code { client: wish.client_id, back: wish.redirect_uri, challenge: wish.code_challenge, given: Instant::now() });
    resp
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Trade {
    grant_type: String,
    client_id: String,
    code: String,
    redirect_uri: String,
    code_verifier: String,
    refresh_token: String,
    resource: Option<String>,
}

impl Code {
    fn is_for(&self, t: &Trade) -> bool {
        self.given.elapsed() < CODE_LASTS && self.client == t.client_id && self.back == t.redirect_uri
            && self.challenge == URL_SAFE_NO_PAD.encode(Sha256::digest(&t.code_verifier))
    }
}

async fn token(State(door): AtDoor, visit: Visit, form: Result<Form<Trade>, FormRejection>) -> Response {
    let Ok(Form(t)) = form else { return refused("invalid_request", "send it as application/x-www-form-urlencoded") };
    if !is_ours(&t.resource, &visit) {
        return refused("invalid_target", "resource must be the address of this MCP server");
    }
    let given = match t.grant_type.as_str() {
        "authorization_code" => {
            // Taken out whether it's right or not: a code works once.
            let code = door.codes.0.lock().unwrap().remove(&t.code);
            code.filter(|c| c.is_for(&t)).map(|_| door.auth.allow(&t.client_id)).transpose()
        }
        "refresh_token" => door.auth.refresh(&t.refresh_token, &t.client_id),
        _ => return refused("unsupported_grant_type", "grant_type is authorization_code or refresh_token"),
    };
    match given {
        Ok(Some((access, refresh))) => {
            let said = json!({ "access_token": access, "token_type": "Bearer", "expires_in": ACCESS_LASTS, "refresh_token": refresh });
            ([(header::CACHE_CONTROL, "no-store")], Json(said)).into_response()
        }
        Ok(None) => refused("invalid_grant", "it has expired, was used already, or isn't this client's: sign in again"),
        Err(e) => super::ApiError(e).into_response(),
    }
}
