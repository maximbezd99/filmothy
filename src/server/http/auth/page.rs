//! The pages for signing in. They're whole in themselves: nothing else of the app is given to who isn't signed in.

use axum::{
    http::{HeaderValue, header},
    response::{Html, IntoResponse, Response},
};

const STYLE: &str = "\
:root{--bg:#f5f3ef;--surface:#fff;--ink:#23211e;--ink-2:#5d5953;--line:rgba(35,33,30,.12);--accent:#4a7cf7;--danger:#d2463a;color-scheme:light dark}\
@media(prefers-color-scheme:dark){:root{--bg:#1a1918;--surface:#252422;--ink:#eeebe6;--ink-2:#bdb8b0;--line:rgba(255,255,255,.12);\
--accent:#7ba0ff;--danger:#ff7366}}\
*{box-sizing:border-box}body{margin:0;min-height:100dvh;display:grid;place-items:center;padding:16px;background:var(--bg);color:var(--ink);\
font:15px/1.5 system-ui,sans-serif}\
form{width:100%;max-width:380px;background:var(--surface);border-radius:20px;padding:28px;box-shadow:0 10px 30px rgba(40,35,25,.09)}\
h1{font-size:24px;font-weight:600;letter-spacing:-.02em;margin:0 0 6px}p{margin:0 0 14px;color:var(--ink-2);font-size:14px;overflow-wrap:anywhere}\
b{color:var(--ink);font-weight:600}label{display:block;font-size:13px;color:var(--ink-2);margin-top:14px}\
input{width:100%;height:46px;margin-top:6px;padding:0 14px;border:1px solid var(--line);border-radius:12px;background:var(--bg);color:inherit;\
font:16px system-ui,sans-serif}input:focus{outline:2px solid var(--accent)}\
button,a{display:block;width:100%;height:44px;margin-top:22px;border:0;border-radius:99px;background:var(--ink);color:var(--bg);\
font:500 15px system-ui,sans-serif;cursor:pointer}a{margin-top:6px;background:none;color:var(--ink-2);text-align:center;line-height:44px;\
text-decoration:none}.error{color:var(--danger);margin:14px 0 0}";

/// The board is in the part of the address that only the browser knows: it's kept on the way through.
const KEEP_BOARD: &str = "document.forms[0].action+=location.hash";

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn page(title: &str, body: &str) -> Response {
    let nonce = crate::auth::random();
    let html = format!(
        "<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\">\
<title>{title}</title><style>{STYLE}</style>{body}<script nonce=\"{nonce}\">if(document.forms[0])\
{KEEP_BOARD}</script></html>"
    );
    let mut resp = Html(html).into_response();
    let h = resp.headers_mut();
    let policy = format!("default-src 'none'; style-src 'unsafe-inline'; script-src 'nonce-{nonce}'; frame-ancestors 'none'; base-uri 'none'");
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_str(&policy).expect("it's plain letters"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // Not `no-referrer`: browsers would then not say that the form is ours.
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    resp
}

fn fields(username: &str, error: &str) -> String {
    let (first, second) = if username.is_empty() { (" autofocus", "") } else { ("", " autofocus") };
    format!(
        "<label>Username<input name=username value=\"{}\" autocomplete=username autocapitalize=none spellcheck=false required{first}></label>\
<label>Passcode<input name=passcode type=password autocomplete=current-password required{second}></label>{}",
        escape(username), said(error),
    )
}

fn said(error: &str) -> String {
    if error.is_empty() { String::new() } else { format!("<p class=error role=alert>{}</p>", escape(error)) }
}

fn hidden(name: &str, value: &str) -> String {
    format!("<input type=hidden name=\"{name}\" value=\"{}\">", escape(value))
}

pub(super) fn sign_in(next: &str, username: &str, error: &str) -> Response {
    let body = format!(
        "<form method=post action=\"/login\"><h1>Filmothy</h1><p>Sign in to see the boards.</p>{}{}<button>Sign in</button></form>",
        hidden("next", next), fields(username, error),
    );
    page("Sign in to Filmothy", &body)
}

/// An assistant asks to be let in.
pub(super) struct Allow<'a> {
    pub name: &'a str,
    /// Where the browser goes with the answer.
    pub to: &'a str,
    pub refuse: &'a str,
    pub signed_in: bool,
    pub username: &'a str,
    pub error: &'a str,
}

pub(super) fn allow(a: &Allow, sent: &[(&str, &str)]) -> Response {
    let who = if a.signed_in { said(a.error) } else { fields(a.username, a.error) };
    let sent: String = sent.iter().map(|(name, value)| hidden(name, value)).collect();
    let body = format!(
        "<form method=post action=\"{}\"><h1>Let {} in?</h1><p>It will be able to see, change and delete everything on the boards, and generate, \
which costs money.</p><p>The answer goes to <b>{}</b>. Allow it only if you’ve just started this yourself.</p>{sent}{who}\
<button>Allow</button><a href=\"{}\">Cancel</a></form>",
        super::oauth::AUTHORIZE, escape(a.name), escape(a.to), escape(a.refuse),
    );
    page("Connect to Filmothy", &body)
}

pub(super) fn wrong(why: &str) -> Response {
    page("Can’t connect", &format!("<form><h1>Can’t connect</h1><p>{}</p></form>", escape(why)))
}
