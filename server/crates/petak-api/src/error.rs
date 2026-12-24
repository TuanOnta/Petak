//! One shape for every error: a code for programs, and a message that is safe to show.

use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection, QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use petak_store::StoreError;
use serde::Serialize;
use serde_json::{Map, Value};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorBody {
    /// Such as `asset_not_found`.
    pub code: &'static str,
    /// Plain words, safe to show.
    pub message: String,
    #[schema(value_type = Object)]
    pub details: Value,
}

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    body: Box<ErrorBody>,
}

pub type Answer<T> = Result<Json<T>, ApiError>;

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self { status, body: Box::new(ErrorBody { code, message: message.into(), details: Value::Object(Map::new()) }) }
    }

    #[must_use]
    pub fn with(mut self, details: Value) -> Self {
        self.body.details = details;
        self
    }

    pub fn not_signed_in() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "not_signed_in", "Sign in to continue.")
    }

    pub fn wrong_sign_in() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "wrong_sign_in", "That email and password do not match.")
    }

    pub fn not_allowed(message: &str) -> Self {
        Self::new(StatusCode::FORBIDDEN, "not_allowed", message)
    }

    pub fn not_found(code: &'static str, message: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, code, message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    pub fn bad_input(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, code, message)
    }

    pub fn too_large(message: &str) -> Self {
        Self::new(StatusCode::PAYLOAD_TOO_LARGE, "too_large", message)
    }

    pub fn wait(seconds: u64) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "try_later",
            format!("Too many tries. Wait {seconds} seconds and try again."),
        )
        .with(serde_json::json!({ "seconds": seconds }))
    }

    pub fn broken() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "server_error",
            "Something went wrong in petak. Try again in a moment.",
        )
    }

    /// A store error that means the usual thing. `NotFound` and `Taken` get the words that fit the request.
    pub fn store(error: StoreError, missing: (&'static str, &str), taken: (&'static str, &str)) -> Self {
        match error {
            StoreError::NotFound => Self::not_found(missing.0, missing.1),
            StoreError::Taken => Self::conflict(taken.0, taken.1),
            StoreError::Busy => Self::conflict("sync_running", "Another sync of this source is still running."),
            StoreError::Database(_) | StoreError::Migrate(_) | StoreError::Unreadable(_) => error.into(),
        }
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::NotFound => Self::not_found("not_found", "This does not exist any more."),
            StoreError::Taken => Self::conflict("already_exists", "This already exists."),
            StoreError::Busy => Self::conflict("sync_running", "Another sync of this source is still running."),
            StoreError::Database(_) | StoreError::Migrate(_) | StoreError::Unreadable(_) => {
                tracing::error!(error = &error as &dyn std::error::Error, "the store failed");
                Self::broken()
            }
        }
    }
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Self::too_large("This is too large.")
        } else {
            Self::bad_input("bad_input", "petak could not read this request.")
                .with(serde_json::json!({ "reason": rejection.body_text() }))
        }
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        Self::bad_input("bad_input", "petak could not read this address.")
            .with(serde_json::json!({ "reason": rejection.body_text() }))
    }
}

impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        Self::not_found("not_found", "This does not exist.")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}
