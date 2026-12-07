use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use rustcord_core::{ChannelName, GuildName, Snowflake};
use rustcord_protocol::{
    ChannelDto, ChannelKind, CreateChannelRequest, CreateGuildRequest, GuildDto, GuildMemberDto,
};

use crate::{error::AppError, extractors::AuthedUser, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/guilds",
            get(list_guilds_handler).post(create_guild_handler),
        )
        .route("/api/v1/guilds/:guild_id/join", post(join_guild_handler))
        .route(
            "/api/v1/guilds/:guild_id/channels",
            post(create_channel_handler),
        )
}

async fn list_guilds_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
) -> Result<Json<Vec<GuildDto>>, AppError> {
    let guilds = state.storage.list_user_guilds(user.id).await?;
    let enriched = guilds
        .into_iter()
        .map(|g| state.enrich_guild_realtime(g))
        .collect();
    Ok(Json(enriched))
}

async fn create_guild_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Json(req): Json<CreateGuildRequest>,
) -> Result<(StatusCode, Json<GuildDto>), AppError> {
    let guild_name = GuildName::parse(&req.name)?;
    let sanitized_req = CreateGuildRequest {
        name: guild_name.into_inner(),
    };

    let guild = state.storage.create_guild(user.id, sanitized_req).await?;
    let enriched = state.enrich_guild_realtime(guild);
    state
        .gateway
        .dispatch_to_user(user.id, "GUILD_CREATE", &enriched);
    Ok((StatusCode::CREATED, Json(enriched)))
}

async fn join_guild_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path(guild_id): Path<Snowflake>,
) -> Result<Json<GuildDto>, AppError> {
    let guild = state.storage.join_guild(guild_id, user.id).await?;
    let enriched = state.enrich_guild_realtime(guild);

    if let Ok(member_ids) = state.storage.guild_member_ids(guild_id).await {
        let joined = GuildMemberDto {
            user: user.clone(),
            guild_id,
            nickname: None,
            role_ids: Vec::new(),
        };
        state
            .gateway
            .dispatch_to_users(&member_ids, "MEMBER_JOIN", &joined);
    }
    state
        .gateway
        .dispatch_to_user(user.id, "GUILD_CREATE", &enriched);

    Ok(Json(enriched))
}

async fn create_channel_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path(guild_id): Path<Snowflake>,
    Json(req): Json<CreateChannelRequest>,
) -> Result<(StatusCode, Json<ChannelDto>), AppError> {
    let channel_name = ChannelName::parse(&req.name, req.kind == ChannelKind::Text)?;
    let sanitized_req = CreateChannelRequest {
        name: channel_name.into_inner(),
        kind: req.kind,
        parent_id: req.parent_id,
        topic: req.topic,
    };

    let channel = state
        .storage
        .create_channel(user.id, guild_id, sanitized_req)
        .await?;

    if let Ok(member_ids) = state.storage.guild_member_ids(guild_id).await {
        state
            .gateway
            .dispatch_to_users(&member_ids, "CHANNEL_CREATE", &channel);
    }

    Ok((StatusCode::CREATED, Json(channel)))
}
