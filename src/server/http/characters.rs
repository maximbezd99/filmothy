use super::ApiResult;
use crate::app::{CharacterPatch, CharacterView, ErrorOut, NewCharacter, Shared};
use crate::board::character::{OwnStyle, StylePatch};
use crate::packs::Pack;
use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

/// List asset packs
#[utoipa::path(get, path = "/api/packs", tag = "characters",
    responses((status = 200, description = "Each pack: id, name, version, and how many items it has", body = Vec<Object>)))]
pub async fn packs(State(s): State<Shared>) -> Json<Value> {
    Json(s.packs.all().iter().map(|p| {
        let items: usize = p.categories.iter().map(|c| c.items.len()).sum();
        json!({ "id": p.id, "name": p.name, "version": p.version, "items": items })
    }).collect())
}

/// Get an asset pack
///
/// All of it: styles, sheet formats, and categories with their items. An item's picture is at
/// `/api/packs/{id}/thumbs/{item}`.
#[utoipa::path(get, path = "/api/packs/{id}", tag = "characters",
    params(("id" = String, Path, description = "The pack's id")),
    responses((status = 200, description = "The pack", body = Pack), (status = 404, description = "No such pack", body = ErrorOut)))]
pub async fn pack(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Response> {
    Ok(Json(s.pack(&id)?).into_response())
}

/// An asset's picture
#[utoipa::path(get, path = "/api/packs/{id}/thumbs/{item}", tag = "characters",
    params(("id" = String, Path, description = "The pack's id"), ("item" = String, Path, description = "The item's id")),
    responses(
        (status = 200, description = "256 px wide", content_type = "image/webp"),
        (status = 404, description = "No such picture", body = ErrorOut),
    ))]
pub async fn thumb(State(s): State<Shared>, UrlPath((id, item)): UrlPath<(String, String)>) -> ApiResult<Response> {
    let bytes = s.asset_thumb(&id, &item)?;
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("image/webp")),
        // Its address has the pack's version.
        (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=604800")),
    ];
    Ok((headers, bytes).into_response())
}

/// Make a character
///
/// A new character item. The basics (gender, age, hairstyle, clothes…) that aren't given get a
/// default, or everything is chosen at `random`. Nothing is generated: that's
/// `POST /api/images/generate`, with the character's `prompt`.
#[utoipa::path(post, path = "/api/characters", tag = "characters", request_body = NewCharacter,
    responses(
        (status = 200, description = "The new character's item", body = crate::app::ItemOut),
        (status = 400, description = "No such style, format, category, item or colour", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn create(State(s): State<Shared>, Json(b): Json<NewCharacter>) -> ApiResult<Json<Value>> {
    Ok(Json(s.create_character(b).await?))
}

/// Get a character
///
/// What's chosen, and the prompt it comes to.
#[utoipa::path(get, path = "/api/characters/{id}", tag = "characters",
    params(("id" = String, Path, description = "The character's item id")),
    responses((status = 200, description = "The character", body = CharacterView), (status = 404, description = "No such item", body = ErrorOut)))]
pub async fn get(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<CharacterView>> {
    Ok(Json(s.character_view(&id).await?))
}

/// Change a character
///
/// Its style, its format, or what's chosen in some categories; the others stay. What can't go with
/// something chosen is taken off, and `did` says so.
#[utoipa::path(patch, path = "/api/characters/{id}", tag = "characters", request_body = CharacterPatch,
    params(("id" = String, Path, description = "The character's item id")),
    responses(
        (status = 200, description = "The character now", body = CharacterView),
        (status = 400, description = "No such style, format, category, item or colour", body = ErrorOut),
        (status = 404, description = "No such item", body = ErrorOut),
    ))]
pub async fn update(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<CharacterPatch>) -> ApiResult<Json<CharacterView>> {
    Ok(Json(s.update_character(&id, b).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewStyle {
    name: String,
    /// What it looks like, in words, e.g. "loose ink lines on rough paper, muted watercolour".
    description: String,
}

/// Add a style
///
/// A style of the user's own, for characters on this board. `GET /api/board` lists them in
/// `styles`. No character has it yet: give it to one with `PATCH /api/characters/{id}`.
#[utoipa::path(post, path = "/api/styles", tag = "characters", request_body = NewStyle,
    responses(
        (status = 200, description = "The style", body = OwnStyle),
        (status = 400, description = "No name or description, or a style with that name exists", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn add_style(State(s): State<Shared>, Json(b): Json<NewStyle>) -> ApiResult<Json<OwnStyle>> {
    Ok(Json(s.add_style(&b.name, &b.description).await?))
}

/// Change a style
///
/// One of the user's own, for every character that has it. With `removed` it's not offered any
/// more, and characters that have it keep it.
#[utoipa::path(patch, path = "/api/styles/{id}", tag = "characters", request_body = StylePatch,
    params(("id" = String, Path, description = "Style id (or name)")),
    responses(
        (status = 200, description = "The style", body = OwnStyle),
        (status = 400, description = "No name or description, or a style with that name exists", body = ErrorOut),
        (status = 404, description = "No such style", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn update_style(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<StylePatch>) -> ApiResult<Json<OwnStyle>> {
    Ok(Json(s.update_style(&id, b).await?))
}

pub fn routes(r: axum::Router<Shared>) -> axum::Router<Shared> {
    use axum::routing::{get as on_get, patch as on_patch, post as on_post};
    r.route("/api/packs", on_get(packs))
        .route("/api/packs/{id}", on_get(pack))
        .route("/api/packs/{id}/thumbs/{item}", on_get(thumb))
        .route("/api/characters", on_post(create))
        .route("/api/characters/{id}", on_get(get).patch(update))
        .route("/api/styles", on_post(add_style))
        .route("/api/styles/{id}", on_patch(update_style))
}
