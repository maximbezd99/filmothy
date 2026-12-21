//! The UI's own files (page, scripts, styles), built into the app (see
//! `build.rs`), each with a tag that changes with its content, so a browser
//! that has it already gets a tiny "unchanged" reply.

use crate::app::Shared;
use crate::media::hash_bytes;
use axum::{
    Router,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use std::sync::Arc;

include!(concat!(env!("OUT_DIR"), "/ui.rs"));

/// Each file's tag, in the order of `UI`.
pub struct Ui {
    tags: Vec<String>,
}

impl Default for Ui {
    fn default() -> Ui {
        Ui { tags: UI.iter().map(|f| content_tag(f.2)).collect() }
    }
}

impl Ui {

    /// Changes when any of the UI's files do: open pages then load the new ones.
    pub fn version(&self) -> String {
        content_tag(&self.tags.concat()).trim_matches('"').to_string()
    }

    fn file(&self, n: usize, req: &HeaderMap) -> Response {
        let ((_, mime, body), etag) = (UI[n], self.tags[n].as_str());
        let tag = HeaderValue::from_str(etag).unwrap();
        if req.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|t| t.trim() == etag)) {
            return (StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response();
        }
        ([(header::CONTENT_TYPE, HeaderValue::from_static(mime)), (header::ETAG, tag)], body).into_response()
    }
}

fn content_tag(body: &str) -> String {
    format!("\"{:016x}\"", hash_bytes(body.as_bytes()))
}

/// A route for each of the UI's files.
pub fn routes(mut router: Router<Shared>, ui: Ui) -> Router<Shared> {
    let ui = Arc::new(ui);
    for (n, (path, ..)) in UI.iter().enumerate() {
        let ui = ui.clone();
        router = router.route(path, get(move |h: HeaderMap| async move { ui.file(n, &h) }));
    }
    router
}
