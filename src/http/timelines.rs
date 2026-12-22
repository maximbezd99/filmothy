//! Timelines: video edits on the open board. Make one, put clips of other items
//! on its tracks with edits, look at frames of it, hear how loud it is, and
//! render it to a video.

use super::ApiResult;
use crate::app::{EditHow, EditOut, ErrorOut, FramesQuery, LevelsOut, LiveOut, LivePart, Quality, NewTimeline, RenderBody, RenderOut, Shared, TimelineView};
use crate::board::timeline::{Op, Timeline, read_ops};
use axum::{
    Json,
    body::Body,
    extract::{Path as UrlPath, Query, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};

/// Make a timeline
///
/// A new timeline item: a preview, with a video track (V1) and an audio track
/// (A1). Give `ops` to put clips on it at once.
#[utoipa::path(post, path = "/api/timelines", tag = "timelines", request_body = NewTimeline,
    responses(
        (status = 200, description = "The new timeline's item (its `timeline` has the tracks)", body = crate::app::ItemOut),
        (status = 400, description = "A size, shape or edit that can't be", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn create(State(s): State<Shared>, Json(b): Json<NewTimeline>) -> ApiResult<Json<Value>> {
    Ok(Json(s.create_timeline(b).await?))
}

/// List timelines
#[utoipa::path(get, path = "/api/timelines", tag = "timelines",
    responses((status = 200, description = "Each timeline: id, name, page, duration, clips, size", body = Vec<Object>)))]
pub async fn list(State(s): State<Shared>) -> ApiResult<Json<Value>> {
    Ok(Json(serde_json::json!({ "timelines": s.timelines().await? })))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct GetQuery {
    /// Also say what changed since this revision (`since` in the answer): each clip moved,
    /// trimmed, added or removed, and what each edit since did. The app keeps a timeline's
    /// last 50 revisions or so, made since it started.
    since: Option<u64>,
}

/// Get a timeline
///
/// The timeline, each clip with what it shows, the gaps, what's wrong (and how to
/// fix it), and a summary in words. With `since`, what changed since that revision.
#[utoipa::path(get, path = "/api/timelines/{id}", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id"), GetQuery),
    responses(
        (status = 200, description = "The timeline", body = TimelineView),
        (status = 400, description = "What changed since that revision isn't known", body = ErrorOut),
        (status = 404, description = "No such item", body = ErrorOut),
        (status = 422, description = "Its file can't be read", body = ErrorOut),
    ))]
pub async fn get(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Query(q): Query<GetQuery>) -> ApiResult<Json<TimelineView>> {
    Ok(Json(s.timeline_since(&id, q.since).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct EditBody {
    /// The edits, made in order, all or none.
    #[serde(default)]
    #[schema(value_type = Vec<Op>)]
    ops: Vec<Value>,
    /// Make them only if the timeline is still at this revision (its `rev`).
    rev: Option<u64>,
    /// Only see what they'd make: the answer is the timeline as it would be; nothing is kept.
    #[serde(default)]
    dry_run: bool,
    /// Any text unique to this edit (say, a random id). Sent again with the same key, the edit
    /// isn't made again: its first answer is given. So an edit whose answer was lost can be retried.
    key: Option<String>,
    /// Go back to how the timeline was at this revision first (undo: the revision before
    /// the last edit is `rev - 1`), then make `ops`, if any. The app keeps a timeline's last
    /// 50 revisions or so, made since it started.
    revert_to: Option<u64>,
}

/// Edit a timeline
///
/// Edits made in order, all at once: if one can't be made, none is, and the
/// error says which (`edit 2 (move_clips)`), why, and what would work. Each edit
/// is an object with `op` (`add_clip`, `update_clip`, `remove_clip`, `split_clip`,
/// `move_clips`, `swap_clips`, `shift`, `remove_clips`, `close_gap`, `add_track`,
/// `update_track`, `move_track`, `remove_track`, `set`; see `Op`). A track is said
/// by its id, name or place (0 is the top); a clip by its id, its place on its
/// track (`V1#2`) or a moment (`V1@4.5`). Where a clip would overlap others,
/// `mode` says what happens: `fail` (the default), `overwrite` or `insert`. The
/// answer says what each edit did, what changed (`changes`), and the timeline now.
#[utoipa::path(post, path = "/api/timelines/{id}/edit", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id")),
    request_body = EditBody,
    responses(
        (status = 200, description = "What each edit did, and the timeline now", body = EditOut),
        (status = 400, description = "An edit that can't be made (nothing was changed)", body = ErrorOut),
        (status = 412, description = "It changed since revision `rev` (the error says what changed)", body = ErrorOut),
    ))]
pub async fn edit(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<EditBody>) -> ApiResult<Json<EditOut>> {
    Ok(Json(s.edit_timeline(&id, &read_ops(b.ops)?, b.rev, EditHow { dry_run: b.dry_run, key: b.key, revert_to: b.revert_to }).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ReplaceBody {
    timeline: Timeline,
    /// Replace it only if it's still at this revision.
    rev: Option<u64>,
}

/// Replace a timeline
///
/// A whole timeline in place of one (as `GET` gives it): checked as edits are.
#[utoipa::path(put, path = "/api/timelines/{id}", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id")),
    request_body = ReplaceBody,
    responses(
        (status = 200, description = "The timeline now", body = TimelineView),
        (status = 400, description = "It can't be (nothing was changed)", body = ErrorOut),
        (status = 412, description = "It changed since revision `rev`", body = ErrorOut),
    ))]
pub async fn replace(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<ReplaceBody>) -> ApiResult<Json<TimelineView>> {
    Ok(Json(s.replace_timeline(&id, b.timeline, b.rev).await?))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FrameQuery {
    /// The time, in seconds.
    t: f64,
    /// Width in pixels (default 960; 0: the timeline's own size).
    width: Option<u32>,
}

/// A frame of a timeline
///
/// What the timeline shows at `t`, as a JPEG, rendered as the video will be.
/// The `x-warnings` header lists what's left out of it (JSON).
#[utoipa::path(get, path = "/api/timelines/{id}/frame", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id"), FrameQuery),
    responses(
        (status = 200, description = "The frame", content_type = "image/jpeg", body = crate::http::items::FileBytes),
        (status = 400, description = "No such time", body = ErrorOut),
    ))]
pub async fn frame(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Query(q): Query<FrameQuery>) -> ApiResult<Response> {
    let (jpeg, warnings) = s.timeline_frame(&id, q.t, q.width.unwrap_or(960)).await?;
    Ok(picture("image/jpeg", jpeg, &[("x-warnings", serde_json::to_string(&warnings).unwrap())]))
}

/// Frames of a timeline, on one sheet
///
/// Several frames side by side (left to right, then down), as one JPEG: evenly
/// spread from `from` to `to`, or at `times`. The `x-times` header lists the
/// time of each (JSON), `x-warnings` what's left out.
#[utoipa::path(get, path = "/api/timelines/{id}/frames", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id"), FramesQuery),
    responses((status = 200, description = "The sheet", content_type = "image/jpeg", body = crate::http::items::FileBytes)))]
pub async fn frames(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Query(q): Query<FramesQuery>) -> ApiResult<Response> {
    let (jpeg, times, warnings) = s.timeline_frames(&id, q).await?;
    Ok(picture("image/jpeg", jpeg, &[("x-times", serde_json::to_string(&times).unwrap()), ("x-warnings", serde_json::to_string(&warnings).unwrap())]))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LiveQuery {
    /// `video` (the pictures, H.264) or `audio` (the sound, AAC).
    part: String,
    /// From this time, in seconds (default 0).
    t: Option<f64>,
    /// Pictures at most this wide (default 960), as a preview.
    width: Option<u32>,
    /// `preview` (default: at most `width` wide, made quickly) or `full` (as the export: the
    /// timeline's own size, as sharp, its sound as clear).
    quality: Option<String>,
    /// Who's asking (any id a page keeps for itself): asked again for the same part of the
    /// same timeline, what was asked for before stops.
    client: Option<String>,
}

/// A timeline, played as it's made
///
/// Its pictures or its sound from `t` on, as fragmented MP4, sent as they're
/// made (the page's preview plays them with a Media Source; `content-type`
/// says what they are, `x-start` the moment on the timeline they start at,
/// in seconds, and `x-size` the pictures' size, as 1280x720). They're made
/// only as fast as they're read. Only a few are made at once: past that, the
/// oldest ends.
#[utoipa::path(get, path = "/api/timelines/{id}/live", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id"), LiveQuery),
    responses(
        (status = 200, description = "Them, as they're made", content_type = "video/mp4", body = crate::http::items::FileBytes),
        (status = 400, description = "No such part, time or quality", body = ErrorOut),
    ))]
pub async fn live(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Query(q): Query<LiveQuery>) -> ApiResult<Response> {
    let part = match q.part.as_str() {
        "video" => LivePart::Video,
        "audio" => LivePart::Audio,
        _ => return Err(crate::error::Error::invalid("part is `video` or `audio`").into()),
    };
    let quality = match q.quality.as_deref() {
        None | Some("preview") => Quality::Preview(q.width.unwrap_or(960)),
        Some("full") => Quality::Full,
        _ => return Err(crate::error::Error::invalid("quality is `preview` or `full`").into()),
    };
    let LiveOut { kind, starts, size, pieces: rx } = s.timeline_live(&id, part, q.t.unwrap_or(0.0), quality, q.client).await?;
    let mut r = Body::from_stream(Pieces(rx)).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&kind).unwrap_or(HeaderValue::from_static("video/mp4")));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(v) = HeaderValue::from_str(&format!("{starts:.6}")) {
        h.insert("x-start", v);
    }
    if let Some(v) = size.and_then(|(w, ht)| HeaderValue::from_str(&format!("{w}x{ht}")).ok()) {
        h.insert("x-size", v);
    }
    Ok(r)
}

/// The pieces as they come (a body sent as it's made).
struct Pieces(tokio::sync::mpsc::Receiver<Vec<u8>>);

impl futures_core::Stream for Pieces {
    type Item = Result<Vec<u8>, std::io::Error>;
    fn poll_next(mut self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<Option<Self::Item>> {
        self.0.poll_recv(cx).map(|p| p.map(Ok))
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LevelsQuery {
    /// From this time, in seconds (default 0).
    from: Option<f64>,
    /// To this time (default: the end).
    to: Option<f64>,
    /// Seconds in each stretch (default 0.5).
    step: Option<f64>,
}

/// How loud a timeline is
///
/// The mix's loudness along the way (RMS and peak, in dB below full scale), as
/// the rendered video will sound.
#[utoipa::path(get, path = "/api/timelines/{id}/levels", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id"), LevelsQuery),
    responses((status = 200, description = "The levels", body = LevelsOut)))]
pub async fn levels(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Query(q): Query<LevelsQuery>) -> ApiResult<Json<LevelsOut>> {
    Ok(Json(s.timeline_levels(&id, q.from, q.to, q.step).await?))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CardQuery {
    /// The text clip's id.
    clip: String,
    /// Width in pixels (default 960).
    width: Option<u32>,
}

/// A text clip's title card
///
/// The see-through PNG a text clip is rendered as (the app's preview shows it).
#[utoipa::path(get, path = "/api/timelines/{id}/card", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id"), CardQuery),
    responses((status = 200, description = "The card", content_type = "image/png", body = crate::http::items::FileBytes)))]
pub async fn card(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Query(q): Query<CardQuery>) -> ApiResult<Response> {
    let png = s.title_card(&id, &q.clip, q.width.unwrap_or(960)).await?;
    Ok(picture("image/png", png, &[]))
}

/// Render a timeline
///
/// Renders the timeline (or `from`–`to` of it) to an MP4 video in the
/// background. Follow it with `GET /api/renders/{id}`. The whole timeline's
/// video goes on the board beside it.
#[utoipa::path(post, path = "/api/timelines/{id}/render", tag = "timelines",
    params(("id" = String, Path, description = "The timeline's item id")),
    request_body = RenderBody,
    responses(
        (status = 200, description = "The render, started", body = RenderOut),
        (status = 400, description = "Nothing to render there", body = ErrorOut),
    ))]
pub async fn render(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<RenderBody>) -> ApiResult<Json<RenderOut>> {
    Ok(Json(s.start_render(&id, b).await?))
}

/// A render
///
/// How far a render is, and once it's done, the video (`item`, `url`).
#[utoipa::path(get, path = "/api/renders/{id}", tag = "timelines",
    params(("id" = String, Path, description = "The render's id")),
    responses(
        (status = 200, description = "The render", body = RenderOut),
        (status = 404, description = "No such render", body = ErrorOut),
    ))]
pub async fn render_status(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<RenderOut>> {
    Ok(Json(s.render_status(&id)?))
}

/// Stop a render
#[utoipa::path(delete, path = "/api/renders/{id}", tag = "timelines",
    params(("id" = String, Path, description = "The render's id")),
    responses((status = 200, description = "The render", body = RenderOut)))]
pub async fn stop_render(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<RenderOut>> {
    Ok(Json(s.stop_render(&id)?))
}

fn picture(mime: &'static str, bytes: Vec<u8>, headers: &[(&'static str, String)]) -> Response {
    let mut r = ([(header::CONTENT_TYPE, HeaderValue::from_static(mime)), (header::CACHE_CONTROL, HeaderValue::from_static("no-store"))], bytes).into_response();
    for (k, v) in headers {
        if let Ok(v) = HeaderValue::from_str(v) {
            r.headers_mut().insert(*k, v);
        }
    }
    r
}

/// The timelines' routes.
pub fn routes(r: axum::Router<Shared>) -> axum::Router<Shared> {
    use axum::routing::{get as on_get, post as on_post};
    r.route("/api/timelines", on_post(create).get(list))
        .route("/api/timelines/{id}", on_get(get).put(replace))
        .route("/api/timelines/{id}/edit", on_post(edit))
        .route("/api/timelines/{id}/frame", on_get(frame))
        .route("/api/timelines/{id}/frames", on_get(frames))
        .route("/api/timelines/{id}/live", on_get(live))
        .route("/api/timelines/{id}/levels", on_get(levels))
        .route("/api/timelines/{id}/card", on_get(card))
        .route("/api/timelines/{id}/render", on_post(render))
        .route("/api/renders/{id}", on_get(render_status).delete(stop_render))
}
