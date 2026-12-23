use super::ApiError;
use crate::app::Shared;
use crate::error::Error;
use crate::takes;
use axum::extract::{FromRequest, FromRequestParts, Query, RawPathParams, Request};
use axum::http::request::Parts;
use axum::body::Bytes;
use serde::de::DeserializeOwned;
use utoipa::{PartialSchema, ToSchema};

/// A JSON body, read by its schema: a field that isn't there is refused, naming those that are.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned + ToSchema + PartialSchema> FromRequest<Shared> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, s: &Shared) -> Result<Body<T>, ApiError> {
        let bytes = Bytes::from_request(req, s).await.map_err(|e| Error::invalid(e.body_text()))?;
        let given = if bytes.is_empty() { serde_json::Value::Null } else {
            serde_json::from_slice(&bytes).map_err(|e| Error::invalid(format!("the body isn't JSON: {e}")))?
        };
        Ok(Body(takes::read(given)?))
    }
}

/// What an address says after its `?`.
pub struct Params<T>(pub T);

impl<T: DeserializeOwned> FromRequestParts<Shared> for Params<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, s: &Shared) -> Result<Params<T>, ApiError> {
        let Query(q) = Query::from_request_parts(parts, s).await.map_err(|e| Error::invalid(e.body_text()))?;
        Ok(Params(q))
    }
}

/// The `{id}` in an address.
pub struct Id(pub String);

impl FromRequestParts<Shared> for Id {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, s: &Shared) -> Result<Id, ApiError> {
        let all = RawPathParams::from_request_parts(parts, s).await.map_err(|e| Error::invalid(e.body_text()))?;
        let id = all.iter().find(|p| p.0 == "id").map(|p| p.1.to_string());
        Ok(Id(id.ok_or_else(|| Error::internal("the address has no id"))?))
    }
}
