use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use rustcord_core::Username;
use rustcord_protocol::{AuthResponse, GuildMemberDto, LoginRequest, RegisterRequest, UserDto};

use crate::{error::AppError, extractors::AuthedUser, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/auth/register", post(register_handler))
        .route("/api/v1/auth/login", post(login_handler))
        .route("/api/v1/users/@me", get(me_handler))
}

async fn register_handler(
    State(state): State<AppState>,
    Json(req): Json<RegisterRequest>,
) -> Result<(StatusCode, Json<AuthResponse>), AppError> {
    let username = Username::parse(&req.username)?;
    let sanitized_req = RegisterRequest {
        username: username.into_inner(),
        display_name: req.display_name,
        password: req.password,
    };

    let (auth, default_guild) = state.storage.register_user(sanitized_req).await?;

    // Notifica membros conectados na comunidade inicial sobre o novo integrante
    if let Ok(member_ids) = state.storage.guild_member_ids(default_guild.id).await {
        let member_dto = GuildMemberDto {
            user: auth.user.clone(),
            guild_id: default_guild.id,
            nickname: None,
            role_ids: Vec::new(),
        };
        state
            .gateway
            .dispatch_to_users(&member_ids, "MEMBER_JOIN", &member_dto);
    }

    Ok((StatusCode::CREATED, Json(auth)))
}

async fn login_handler(
    State(state): State<AppState>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<AuthResponse>, AppError> {
    let auth = state.storage.login_user(req).await?;
    Ok(Json(auth))
}

async fn me_handler(AuthedUser(user): AuthedUser) -> Json<UserDto> {
    Json(user)
}
