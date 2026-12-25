use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use crab_core::{AResult, App, AppError};
use serde_json::json;
use std::sync::Arc;

pub struct ApiError(pub StatusCode, pub String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

impl From<AppError> for ApiError {
    fn from(e: AppError) -> Self {
        match e {
            AppError::NotFound(m) => ApiError(StatusCode::NOT_FOUND, m),
            AppError::Conflict(m) => ApiError(StatusCode::CONFLICT, m),
            AppError::BadRequest(m) => ApiError(StatusCode::BAD_REQUEST, m),
            AppError::Other(e) => internal(format_args!("{e:#}")),
        }
    }
}

/// A 500: the details (paths, SQLite errors) go to the log, not to the client.
pub fn internal(e: impl std::fmt::Display) -> ApiError {
    tracing::error!("{e}");
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal error; the server log has the details".into(),
    )
}

pub type ApiResult<T> = Result<T, ApiError>;

/// Runs blocking work (SQLite, filesystem) off the async runtime.
pub async fn run<T, F>(app: &Arc<App>, f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce(&App) -> AResult<T> + Send + 'static,
{
    let app = app.clone();
    tokio::task::spawn_blocking(move || f(&app))
        .await
        .map_err(internal)?
        .map_err(ApiError::from)
}

/// Runs arbitrary blocking work off the async runtime.
pub async fn run_blocking<T, F>(f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> AResult<T> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(internal)?
        .map_err(ApiError::from)
}
