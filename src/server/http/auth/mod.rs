//! The door, when signing in is on (`src/server/auth.rs`): all of the app is behind it but the few addresses here.
//!
//! Where a request comes from is no reason to let it in: behind a proxy, they all come from this computer.

mod oauth;
mod page;
mod tries;
mod visit;

use super::ApiError;
use crate::auth::{Auth, SESSION_LASTS, Token};
use crate::error::Error;
use axum::{
    Extension, Form, Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{Next, from_fn, from_fn_with_state},
    response::{IntoResponse, Redirect, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use visit::{Visit, header_of};

const COOKIE: &str = "filmothy";

pub struct Door {
    auth: Auth,
    tries: tries::Tries,
    codes: oauth::Codes,
}

type AtDoor = State<Arc<Door>>;

/// Who's signed in, for the page.
#[derive(Clone, Default, Serialize)]
pub struct Account {
    /// None: nobody has to.
    username: Option<String>,
}

pub async fn account(account: Option<Extension<Account>>) -> Json<Account> {
    Json(account.map(|a| a.0).unwrap_or_default())
}

/// `app`, all of it, for those who are signed in.
pub fn behind(auth: Auth, app: Router) -> Router {
    let door = Arc::new(Door { auth, tries: Default::default(), codes: Default::default() });
    let account = Account { username: Some(door.auth.username().to_string()) };
    let inside = app.layer(Extension(account)).layer(from_fn_with_state(door.clone(), only_signed_in));
    Router::new()
        .route("/login", post(sign_in))
        .route("/logout", post(sign_out))
        .merge(oauth::routes())
        .layer(DefaultBodyLimit::max(32 * 1024))
        .layer(from_fn(from_own_pages))
        .with_state(door)
        .fallback_service(inside)
}

/// What nobody but who asked may keep: a proxy that did would give it to those who aren't signed in.
fn keep_private(resp: &mut Response) {
    let said = header_of(resp.headers(), header::CACHE_CONTROL).unwrap_or("no-cache").replace("public", "private");
    let said = if said.contains("private") || said.contains("no-store") { said } else { format!("private, {said}") };
    if let Ok(v) = HeaderValue::from_str(&said) {
        resp.headers_mut().insert(header::CACHE_CONTROL, v);
    }
}

fn cookie(headers: &HeaderMap) -> Option<&str> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

impl Door {
    fn signed_in(&self, headers: &HeaderMap) -> bool {
        cookie(headers).and_then(|c| self.auth.read(c)).is_some_and(|t| matches!(t, Token::Session { .. }))
    }

    fn lets_in(&self, headers: &HeaderMap, path: &str) -> bool {
        let Some(given) = header_of(headers, header::AUTHORIZATION) else { return self.signed_in(headers) };
        let Some((scheme, token)) = given.split_once(' ') else { return false };
        scheme.eq_ignore_ascii_case("bearer") && match self.auth.read(token.trim()) {
            Some(Token::Key { .. }) => true,
            Some(Token::Access { .. }) => path == "/mcp",
            _ => false,
        }
    }

    fn give_cookie(&self, resp: &mut Response, visit: &Visit) {
        set_cookie(resp, &self.auth.session(), SESSION_LASTS, visit);
    }

    /// `Err`: what to say to whoever tried.
    async fn check(self: &Arc<Self>, who: &Who, visit: &Visit) -> Result<(), (StatusCode, &'static str)> {
        if !self.tries.may(&visit.from) {
            return Err((StatusCode::TOO_MANY_REQUESTS, "Too many tries. Wait 15 minutes and try again."));
        }
        let _turn = self.tries.turn().await;
        let (door, who) = (self.clone(), who.clone());
        let right = tokio::task::spawn_blocking(move || door.auth.knows(&who.username, &who.passcode)).await.unwrap_or(false);
        if !right {
            return Err((StatusCode::UNAUTHORIZED, "That username and passcode don’t match."));
        }
        self.tries.forget(&visit.from);
        Ok(())
    }
}

fn set_cookie(resp: &mut Response, value: &str, lasts: u64, visit: &Visit) {
    let secure = if visit.origin.starts_with("https:") { "; Secure" } else { "" };
    let cookie = format!("{COOKIE}={value}; Path=/; Max-Age={lasts}; HttpOnly; SameSite=Lax{secure}");
    resp.headers_mut().append(header::SET_COOKIE, HeaderValue::from_str(&cookie).expect("it's plain letters"));
}

async fn only_signed_in(State(door): AtDoor, visit: Visit, req: Request, next: Next) -> Response {
    let (headers, path) = (req.headers(), req.uri().path());
    if !door.lets_in(headers, path) {
        let mut resp = if req.method() == Method::GET && header_of(headers, header::ACCEPT).is_some_and(|a| a.contains("text/html")) {
            let wanted = req.uri().path_and_query().map_or("/", |p| p.as_str());
            (StatusCode::UNAUTHORIZED, page::sign_in(wanted, "", "")).into_response()
        } else {
            (StatusCode::UNAUTHORIZED, Json(json!({ "error": "sign in to Filmothy first" }))).into_response()
        };
        // This is how an assistant finds out where to sign in.
        let how = format!("Bearer realm=\"filmothy\", resource_metadata=\"{}{}\"", visit.origin, oauth::ABOUT_MCP);
        resp.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_str(&how).expect("an origin is plain letters"));
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        return resp;
    }
    let by_cookie = !headers.contains_key(header::AUTHORIZATION);
    if by_cookie && visit.elsewhere && !matches!(*req.method(), Method::GET | Method::HEAD) {
        return not_from_here();
    }
    let opened = by_cookie && path == "/";
    let mut resp = next.run(req).await;
    keep_private(&mut resp);
    if opened {
        door.give_cookie(&mut resp, &visit);
    }
    resp
}

fn not_from_here() -> Response {
    ApiError(Error::new(crate::error::ErrorKind::Forbidden, "that was sent by another site’s page")).into_response()
}

/// Another site's page mustn't sign anyone in or out, or allow an assistant.
async fn from_own_pages(visit: Visit, req: Request, next: Next) -> Response {
    let by_page = ["/login", "/logout", oauth::AUTHORIZE].contains(&req.uri().path());
    if by_page && visit.elsewhere && req.method() == Method::POST {
        return not_from_here();
    }
    next.run(req).await
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct Who {
    username: String,
    passcode: String,
}

#[derive(Deserialize)]
struct SignIn {
    #[serde(flatten)]
    who: Who,
    #[serde(default)]
    next: String,
}

/// Only to a page of ours.
fn own(next: &str) -> &str {
    let plain = next.bytes().all(|b| b.is_ascii_graphic() && b != b'\\');
    if plain && next.starts_with('/') && !next.starts_with("//") { next } else { "/" }
}

async fn sign_in(State(door): AtDoor, visit: Visit, Form(f): Form<SignIn>) -> Response {
    if let Err((status, why)) = door.check(&f.who, &visit).await {
        return (status, page::sign_in(own(&f.next), &f.who.username, why)).into_response();
    }
    let mut resp = Redirect::to(own(&f.next)).into_response();
    door.give_cookie(&mut resp, &visit);
    resp
}

async fn sign_out(visit: Visit) -> Response {
    let mut resp = super::ok().into_response();
    set_cookie(&mut resp, "", 0, &visit);
    resp
}
