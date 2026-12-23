use super::{ApiResult, ok};
use crate::app::{ErrorOut, GenerateBody, GenerationsOut, ImageModel, ItemOut, OkOut, Shared, VideoBody, VideoModel};
use crate::board::Generation;
use crate::error::Error;
use axum::{
    Json,
    extract::{Path as UrlPath, State},
};
use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

/// List generations
///
/// Every image and video generated on the open board, newest first, with prompt,
/// model, cost, and how long it took. Failed attempts are included, and videos
/// still being made (`running`).
#[utoipa::path(get, path = "/api/generations", tag = "generate",
    responses(
        (status = 200, description = "The generation log", body = GenerationsOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn generations(State(s): State<Shared>) -> ApiResult<Json<GenerationsOut>> {
    Ok(Json(s.generations().await?))
}

/// List image models
///
/// Image generation models available on OpenRouter, newest first.
#[utoipa::path(get, path = "/api/images/models", tag = "generate",
    responses(
        (status = 200, description = "Image models, newest first", body = Vec<ImageModel>),
        (status = 502, description = "OpenRouter couldn't be reached", body = ErrorOut),
    ))]
pub async fn image_models(State(s): State<Shared>) -> ApiResult<Json<Vec<ImageModel>>> {
    Ok(Json(s.image_models().await?))
}

/// Generate an image
///
/// Generates an image with OpenRouter and adds it to the open board. Needs an
/// OpenRouter API key, set in the app. Can take up to a few minutes, and is
/// billed to the OpenRouter account. With `wait: false` it answers right away
/// with the generation's record instead, and a placeholder shows where the image will go.
#[utoipa::path(post, path = "/api/images/generate", tag = "generate", request_body = GenerateBody,
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 400, description = "Empty prompt", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 428, description = "No OpenRouter API key is set", body = ErrorOut),
        (status = 502, description = "OpenRouter or the model failed", body = ErrorOut),
    ))]
pub async fn generate_image(State(s): State<Shared>, Json(b): Json<GenerateBody>) -> ApiResult<Json<Value>> {
    if b.wait == Some(false) {
        // On its own task: if the browser goes away halfway, a paid image is still recorded.
        let g = tokio::spawn(async move { s.start_image(b).await }).await.map_err(|e| Error::internal(e.to_string()))??;
        return Ok(Json(serde_json::to_value(g).map_err(|e| Error::internal(e.to_string()))?));
    }
    Ok(Json(s.generate_image(b).await?))
}

/// List video models
///
/// The video models that can be used, with what each one can do and its price.
#[utoipa::path(get, path = "/api/videos/models", tag = "generate",
    responses(
        (status = 200, description = "Video models, the default first", body = Vec<VideoModel>),
        (status = 502, description = "OpenRouter couldn't be reached", body = ErrorOut),
    ))]
pub async fn video_models(State(s): State<Shared>) -> ApiResult<Json<Vec<VideoModel>>> {
    Ok(Json(s.video_models().await?))
}

/// Generate a video
///
/// Starts making a video with OpenRouter, from a prompt and optionally its first
/// and last frame. Answers as soon as the job is accepted, with a record whose
/// `status` is `running`; the video is added to the open board when it's done,
/// usually after a few minutes (see `GET /api/generations`). Needs an
/// OpenRouter API key, set in the app, and is billed to that account.
#[utoipa::path(post, path = "/api/videos/generate", tag = "generate", request_body = VideoBody,
    responses(
        (status = 200, description = "The video is being made", body = Generation),
        (status = 400, description = "Empty prompt, or something the model can't do", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 428, description = "No OpenRouter API key is set", body = ErrorOut),
        (status = 502, description = "OpenRouter refused or couldn't be reached", body = ErrorOut),
    ))]
pub async fn generate_video(State(s): State<Shared>, Json(b): Json<VideoBody>) -> ApiResult<Json<Generation>> {
    // On its own task: if the browser goes away halfway, a paid job is still recorded.
    let r = tokio::spawn(async move { s.start_video(b).await }).await;
    Ok(Json(r.map_err(|e| Error::internal(e.to_string()))??))
}

/// Dismiss a failed generation
///
/// Takes the placeholder of a failed image or video off the board. It stays in the generation log.
#[utoipa::path(delete, path = "/api/generations/{id}/placeholder", tag = "generate",
    params(("id" = String, Path, description = "Generation id")),
    responses(
        (status = 200, description = "Dismissed", body = OkOut),
        (status = 400, description = "It's still being made", body = ErrorOut),
        (status = 404, description = "No such generation", body = ErrorOut),
    ))]
pub async fn dismiss_failed(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    s.dismiss_job(&id).await?;
    Ok(ok())
}

#[derive(Deserialize, ToSchema)]
pub struct MoveBody {
    /// Left edge, in canvas px.
    pub x: Option<f64>,
    /// Top edge, in canvas px.
    pub y: Option<f64>,
    /// Width, in canvas px (the height follows).
    pub w: Option<f64>,
}

/// Move a placeholder
///
/// Moves or resizes what's still being made: the image or video will take that place.
/// If it's there already, it's moved itself.
#[utoipa::path(patch, path = "/api/generations/{id}/placeholder", tag = "generate", request_body = MoveBody,
    params(("id" = String, Path, description = "Generation id")),
    responses(
        (status = 200, description = "Moved", body = OkOut),
        (status = 404, description = "No such generation, or it's no longer on the board", body = ErrorOut),
    ))]
pub async fn move_placeholder(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<MoveBody>) -> ApiResult<Json<Value>> {
    s.move_job(&id, b.x, b.y, b.w).await?;
    Ok(ok())
}

pub async fn get_settings(State(s): State<Shared>) -> Json<Value> {
    Json(s.get_settings().await)
}

#[derive(Deserialize)]
pub struct KeyBody {
    key: Option<String>,
    /// Path of a file holding the key, which stays where it is.
    file: Option<String>,
}

pub async fn set_key(State(s): State<Shared>, Json(b): Json<KeyBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.set_key(b.key.as_deref(), b.file.as_deref()).await?))
}

pub async fn remove_key(State(s): State<Shared>) -> Json<Value> {
    Json(s.remove_key().await)
}
