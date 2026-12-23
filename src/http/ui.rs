//! The UI's own files, built into the app by `build.rs`.

use crate::app::Shared;
use crate::media::hash_bytes;
use axum::{
    Router,
    extract::Path,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use std::sync::Arc;

include!(concat!(env!("OUT_DIR"), "/ui.rs"));

/// All but the page are served under `/v/<version>/`, so browsers keep them until the app is updated.
pub struct Ui {
    /// Open pages reload when this changes.
    pub version: String,
    page: String,
}

impl Default for Ui {
    fn default() -> Ui {
        let bodies: String = UI.iter().map(|f| f.2).collect();
        let version = format!("{:016x}", hash_bytes(bodies.as_bytes()));
        let page = page(&version);
        Ui { version, page }
    }
}

/// `index.html`, with where its files are, and all its modules named: found one import at a time,
/// they'd take a round trip for each level of imports.
fn page(version: &str) -> String {
    let mut page = UI.iter().find(|f| f.0 == "/").unwrap().2.to_string();
    let mut modules = String::new();
    for (path, ..) in UI.iter().filter(|f| f.0 != "/") {
        page = page.replace(&format!("\"{path}\""), &format!("\"/v/{version}{path}\""));
        if path.ends_with(".js") {
            modules += &format!("<link rel=\"modulepreload\" href=\"/v/{version}{path}\">\n");
        }
    }
    page.replacen("</head>", &(modules + "</head>"), 1)
}

pub fn routes(router: Router<Shared>, ui: Ui) -> Router<Shared> {
    let ui = Arc::new(ui);
    let at_root = ui.clone();
    router
        .route("/", get(move |h: HeaderMap| async move { at_root.page(&h) }))
        .route("/v/{version}/{*path}", get(move |Path((version, path)): Path<(String, String)>| async move { ui.file(&version, &path) }))
}

impl Ui {
    fn page(&self, req: &HeaderMap) -> Response {
        let tag = format!("\"{}\"", self.version);
        let known = req.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains(&tag));
        let headers = [(header::ETAG, HeaderValue::from_str(&tag).unwrap())];
        if known {
            return (StatusCode::NOT_MODIFIED, headers).into_response();
        }
        (headers, axum::response::Html(self.page.clone())).into_response()
    }

    fn file(&self, version: &str, path: &str) -> Response {
        let Some((_, mime, body)) = UI.iter().find(|f| f.0[1..] == *path && f.0 != "/") else {
            return StatusCode::NOT_FOUND.into_response();
        };
        // A page opened before an update gets today's file, which mustn't be kept under its version.
        let keep = if version == self.version { "public, max-age=31536000, immutable" } else { "no-cache" };
        ([(header::CONTENT_TYPE, HeaderValue::from_static(mime)), (header::CACHE_CONTROL, HeaderValue::from_static(keep))], *body).into_response()
    }
}
