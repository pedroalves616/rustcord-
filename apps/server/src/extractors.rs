use axum::{
    async_trait,
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use rustcord_protocol::{PresenceStatus, UserDto};
use rustcord_storage::StorageError;

use crate::{error::AppError, state::AppState};

/// Extrator Axum que autentica `Authorization: Bearer <token>` no banco.
pub struct AuthedUser(pub UserDto);

#[async_trait]
impl FromRequestParts<AppState> for AuthedUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| AppError::from(StorageError::Unauthorized))?;

        let raw_token = auth_header
            .strip_prefix("Bearer ")
            .or_else(|| auth_header.strip_prefix("bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| AppError::from(StorageError::Unauthorized))?;

        let mut user = state.storage.authenticate_token(raw_token).await?;
        let live = state.gateway.get_presence(user.id);
        if live != PresenceStatus::Offline {
            user.status = live;
        }
        Ok(AuthedUser(user))
    }
}
