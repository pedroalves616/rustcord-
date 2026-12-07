use axum::{
    extract::State,
    http::StatusCode,
    routing::get,
    Json, Router,
};
use rustcord_protocol::{DmChannelDto, OpenDmRequest, PresenceStatus, UserDto};

use crate::{error::AppError, extractors::AuthedUser, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/users", get(list_users_handler))
        .route("/api/v1/dms", get(list_dms_handler).post(open_dm_handler))
}

async fn list_users_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<Vec<UserDto>>, AppError> {
    let users = state.storage.list_directory_users(user.id).await?;
    let mut enriched = Vec::with_capacity(users.len());
    for mut u in users {
        let live = state.gateway.get_presence(u.id);
        if live != PresenceStatus::Offline {
            u.status = live;
        }
        enriched.push(u);
    }
    Ok(Json(enriched))
}

async fn list_dms_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<Vec<DmChannelDto>>, AppError> {
    let dms = state.storage.list_user_dms(user.id).await?;
    let mut enriched = Vec::with_capacity(dms.len());
    for mut dm in dms {
        let live = state.gateway.get_presence(dm.recipient.id);
        if live != PresenceStatus::Offline {
            dm.recipient.status = live;
        }
        enriched.push(dm);
    }
    Ok(Json(enriched))
}

async fn open_dm_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Json(req): Json<OpenDmRequest>,
) -> Result<(StatusCode, Json<DmChannelDto>), AppError> {
    let (mut dm_actor, mut dm_recipient, _created) = state
        .storage
        .open_or_create_dm(user.id, req.recipient_id)
        .await?;

    let live_actor = state.gateway.get_presence(dm_actor.recipient.id);
    if live_actor != PresenceStatus::Offline {
        dm_actor.recipient.status = live_actor;
    }
    let live_recipient = state.gateway.get_presence(dm_recipient.recipient.id);
    if live_recipient != PresenceStatus::Offline {
        dm_recipient.recipient.status = live_recipient;
    }

    state
        .gateway
        .dispatch_to_user(user.id, "DM_CHANNEL_CREATE", &dm_actor);
    state
        .gateway
        .dispatch_to_user(req.recipient_id, "DM_CHANNEL_CREATE", &dm_recipient);

    Ok((StatusCode::OK, Json(dm_actor)))
}
