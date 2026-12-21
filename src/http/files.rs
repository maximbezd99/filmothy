//! Files: the open board's (images, videos, keyframes…), smaller copies of
//! images, and pictures for the home screen from any board.

use super::{ApiResult, items::FileBytes};
use crate::app::{ErrorOut, Shared};
use crate::board::resolve_in;
use crate::error::Error;
use crate::media::{sniff::mime_for, thumbs::for_width};
use axum::{
    extract::{Path as UrlPath, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use std::path::Path;


/// Get a file
///
/// A file from the open board's folder, e.g. an item's image (see the item's
/// `url`).
#[utoipa::path(get, path = "/files/{path}", tag = "files",
    params(("path" = String, Path, description = "Path inside the board folder, e.g. `images/photo.jpg`")),
    responses(
        (status = 200, description = "The file", content_type = "application/octet-stream", body = FileBytes),
        (status = 404, description = "No such file, or no board is open", body = ErrorOut),
    ))]
pub async fn board_file(
    State(s): State<Shared>,
    UrlPath(rel): UrlPath<String>,
    Query(q): Query<SizeQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (path, root) = {
        let app = s.app.lock().await;
        let b = app.board().ok_or_else(|| Error::not_found("no board is open"))?;
        (b.resolve(&rel).ok_or_else(|| Error::not_found("not found"))?, b.root().to_path_buf())
    };
    // `?v=` names this exact version of the file (see the item's `url`), so the
    // browser may keep it without asking again.
    let forever = q.v.is_some();
    let path = match q.w {
        Some(w) => for_width(&root, &path, w, &s.thumbs).await,
        None => path,
    };
    let mut resp = serve_file(&path, &headers, s.settings.log_files).await?;
    if forever && resp.status().is_success() {
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    }
    Ok(resp)
}

/// `?w=<px>`: the width the image is shown at; a smaller copy is served if that's enough.
/// `?v=`: the file's version, from the item's `url`.
#[derive(Deserialize)]
pub struct SizeQuery {
    w: Option<u32>,
    v: Option<String>,
}

#[derive(Deserialize)]
pub struct PreviewQuery {
    board: String,
    file: String,
    w: Option<u32>,
}

/// Serve an image from any board in the library (not necessarily open), for home-screen thumbnails.
pub async fn preview_file(
    State(s): State<Shared>,
    Query(q): Query<PreviewQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let root = s.library.board_dir(&q.board)?;
    let path = resolve_in(&root, &q.file).ok_or_else(|| Error::not_found("not found"))?;
    let path = match q.w {
        Some(w) => for_width(&root, &path, w, &s.thumbs).await,
        None => path,
    };
    serve_file(&path, &headers, s.settings.log_files).await
}

/// The most sent for one range request; the browser asks for the rest as it plays.
const MAX_PART: u64 = 4 * 1024 * 1024;

/// A `Range` header for a file of `len` bytes: first and last byte to send,
/// `Some(None)` if it's outside the file, None if it's a kind we don't do
/// (several ranges at once: the whole file is sent instead).
fn parse_range(h: &str, len: u64) -> Option<Option<(u64, u64)>> {
    let (a, b) = h.strip_prefix("bytes=")?.trim().split_once('-')?;
    let num = |s: &str| if s.is_empty() { Some(None) } else { s.parse().ok().map(Some) };
    byte_range(num(a)?, num(b)?, len)
}

/// `parse_range` once the numbers are read: `bytes=from-to`, either left out.
pub fn byte_range(from: Option<u64>, to: Option<u64>, len: u64) -> Option<Option<(u64, u64)>> {
    let last = len.saturating_sub(1);
    let (from, to) = match (from, to) {
        (None, None) => return None,
        // (the last `n` bytes)
        (None, Some(0)) => return Some(None),
        (None, Some(n)) => (len.saturating_sub(n), last),
        (Some(a), None) => (a, last),
        (Some(a), Some(b)) => (a, b.min(last)),
    };
    if from >= len {
        return Some(None);
    }
    if from > to {
        return None;
    }
    Some(Some((from, to.min(from.saturating_add(MAX_PART - 1)))))
}

async fn serve_file(path: &Path, req: &HeaderMap, log: bool) -> ApiResult<Response> {
    // A tag from size + modification time, so the browser can ask "still the
    // same?" and get a tiny 304 instead of the whole file again.
    let meta = tokio::fs::metadata(path).await?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let etag = format!("\"{:x}-{:x}\"", meta.len(), mtime);
    let etag_value = HeaderValue::from_str(&etag).unwrap();
    if req.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|t| t.trim() == etag)) {
        if log {
            eprintln!("file {} 304", path.display());
        }
        let mut resp = StatusCode::NOT_MODIFIED.into_response();
        resp.headers_mut().insert(header::ETAG, etag_value);
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        return Ok(resp);
    }
    // Videos are asked for in parts (Safari plays them no other way).
    let range = req.get(header::RANGE).and_then(|v| v.to_str().ok())
        .filter(|_| req.get(header::IF_RANGE).is_none_or(|v| v == &etag_value))
        .and_then(|r| parse_range(r, meta.len()));
    if let Some(None) = range {
        let all = format!("bytes */{}", meta.len());
        return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, all)]).into_response());
    }
    let part = range.flatten();
    let bytes = match part {
        Some((from, to)) => {
            use tokio::io::{AsyncReadExt, AsyncSeekExt};
            let mut f = tokio::fs::File::open(path).await?;
            f.seek(std::io::SeekFrom::Start(from)).await?;
            let mut buf = vec![0; (to - from + 1) as usize];
            f.read_exact(&mut buf).await?;
            buf
        }
        None => tokio::fs::read(path).await?,
    };
    if log {
        eprintln!("file {} {} bytes", path.display(), bytes.len());
    }
    let mut resp = bytes.into_response();
    if let Some((from, to)) = part {
        *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
        let v = HeaderValue::from_str(&format!("bytes {from}-{to}/{}", meta.len())).unwrap();
        resp.headers_mut().insert(header::CONTENT_RANGE, v);
    }
    let h = resp.headers_mut();
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime_for(path)));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(header::ETAG, etag_value);
    // Downloaded SVGs could contain scripts; never let them run in our origin.
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'; img-src data:; style-src 'unsafe-inline'"),
    );
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    Ok(resp)
}
