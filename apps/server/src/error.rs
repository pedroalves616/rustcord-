use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use rustcord_core::DomainValidationError;
use rustcord_protocol::ApiErrorBody;
use rustcord_storage::StorageError;

/// Erro HTTP estruturado estilo Discord API (`{"code": ..., "message": ...}`).
#[derive(Debug)]
pub struct AppError {
    status: StatusCode,
    body: ApiErrorBody,
}

impl From<StorageError> for AppError {
    fn from(value: StorageError) -> Self {
        let status =
            StatusCode::from_u16(value.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = value.to_api_error();
        Self { status, body }
    }
}

impl From<DomainValidationError> for AppError {
    fn from(value: DomainValidationError) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            body: ApiErrorBody {
                code: value.api_code(),
                message: value.to_string(),
            },
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            body: ApiErrorBody {
                code: 50000,
                message: format!("file storage error: {value}"),
            },
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        (self.status, Json(self.body)).into_response()
    }
}
