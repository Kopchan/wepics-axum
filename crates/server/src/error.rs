use std::collections::BTreeMap;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Field name -> messages, rendered under each form input.
pub type ValidationErrors = BTreeMap<String, Vec<String>>;

/// Single error type for handlers: everything converts into a JSON response.
#[derive(Debug)]
pub enum AppError {
    NotFound,
    BadRequest(String),
    Conflict(String),
    TooManyRequests(String),
    Unauthorized(String),
    Forbidden(String),
    /// A signed media link was well-formed but its `exp` is in the past.
    LinkExpired,
    Validation(ValidationErrors),
    NotImplemented(String),
    Internal(String),
    Database(sqlx::Error),
    Io(std::io::Error),
}

impl AppError {
    /// One field error. Use [`ValidationErrors`] directly for several fields.
    pub fn field(field: &str, message: impl Into<String>) -> Self {
        let mut errors = ValidationErrors::new();
        errors.insert(field.to_string(), vec![message.into()]);
        Self::Validation(errors)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::NotFound => write!(f, "not found"),
            AppError::BadRequest(message) => write!(f, "bad request: {message}"),
            AppError::Conflict(message) => write!(f, "conflict: {message}"),
            AppError::TooManyRequests(message) => write!(f, "too many requests: {message}"),
            AppError::Unauthorized(message) => write!(f, "unauthorized: {message}"),
            AppError::Forbidden(message) => write!(f, "forbidden: {message}"),
            AppError::LinkExpired => write!(f, "media link expired"),
            AppError::Validation(errors) => write!(f, "validation failed: {errors:?}"),
            AppError::NotImplemented(message) => write!(f, "not implemented: {message}"),
            AppError::Internal(message) => write!(f, "internal error: {message}"),
            AppError::Database(err) => write!(f, "database error: {err}"),
            AppError::Io(err) => write!(f, "io error: {err}"),
        }
    }
}

impl std::error::Error for AppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AppError::NotFound
            | AppError::BadRequest(_)
            | AppError::Conflict(_)
            | AppError::TooManyRequests(_)
            | AppError::Unauthorized(_)
            | AppError::Forbidden(_)
            | AppError::LinkExpired
            | AppError::Validation(_)
            | AppError::NotImplemented(_)
            | AppError::Internal(_) => None,
            AppError::Database(err) => Some(err),
            AppError::Io(err) => Some(err),
        }
    }
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        match err {
            sqlx::Error::RowNotFound => AppError::NotFound,
            other => AppError::Database(other),
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        if err.kind() == std::io::ErrorKind::NotFound {
            AppError::NotFound
        } else {
            AppError::Io(err)
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, message, errors, code) = match self {
            AppError::NotFound => (StatusCode::NOT_FOUND, "not found".to_string(), None, None),
            AppError::BadRequest(message) => (StatusCode::BAD_REQUEST, message, None, None),
            AppError::Conflict(message) => (StatusCode::CONFLICT, message, None, None),
            AppError::TooManyRequests(message) => {
                (StatusCode::TOO_MANY_REQUESTS, message, None, None)
            }
            AppError::Unauthorized(message) => (StatusCode::UNAUTHORIZED, message, None, None),
            AppError::Forbidden(message) => (StatusCode::FORBIDDEN, message, None, None),
            AppError::LinkExpired => (
                StatusCode::FORBIDDEN,
                "media link expired".to_string(),
                None,
                Some("link_expired"),
            ),
            AppError::Validation(errors) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation failed".to_string(),
                Some(errors),
                None,
            ),
            AppError::NotImplemented(message) => {
                (StatusCode::NOT_IMPLEMENTED, message, None, None)
            }
            AppError::Internal(message) => {
                tracing::error!("internal error: {message}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal server error".to_string(),
                    None,
                    None,
                )
            }
            // Internal details stay in logs, not in the response.
            AppError::Database(err) => {
                tracing::error!("database error: {err}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal server error".to_string(),
                    None,
                    None,
                )
            }
            AppError::Io(err) => {
                tracing::error!("io error: {err}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal server error".to_string(),
                    None,
                    None,
                )
            }
        };

        let mut body = json!({ "error": message, "message": message });
        if let Some(code) = code {
            body["code"] = json!(code);
            body["reason"] = json!("expired");
        }
        if let Some(errors) = errors {
            body["errors"] = json!(errors);
        }
        (status, Json(body)).into_response()
    }
}
