use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    routing::{get, patch, post},
    Json, Router,
};
use base64::Engine;
use rustcord_core::{MessageContent, Permissions, Snowflake, ValidatedAttachmentMeta};
use rustcord_protocol::{
    AckMessageRequest, ChannelKind, CreateMessageRequest, EditMessageRequest, MessageDto,
    MessageReactionsUpdateDispatch, PresenceStatus, ReadStateEntry, ToggleReactionRequest,
    TypingStartDispatch,
};
use rustcord_storage::{PreparedAttachment, StorageError};
use serde::Deserialize;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{error::AppError, extractors::AuthedUser, state::AppState};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/v1/channels/:channel_id/messages",
            get(list_messages_handler).post(create_message_handler),
        )
        .route(
            "/api/v1/channels/:channel_id/messages/:message_id",
            patch(edit_message_handler).delete(delete_message_handler),
        )
        .route(
            "/api/v1/channels/:channel_id/messages/:message_id/reactions/toggle",
            post(toggle_reaction_handler),
        )
        .route("/api/v1/channels/:channel_id/typing", post(typing_handler))
        .route("/api/v1/channels/:channel_id/ack", post(ack_handler))
}

#[derive(Debug, Deserialize)]
struct MessagePaginationQuery {
    before: Option<Snowflake>,
    after: Option<Snowflake>,
    limit: Option<u32>,
}

async fn list_messages_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path(channel_id): Path<Snowflake>,
    Query(query): Query<MessagePaginationQuery>,
) -> Result<Json<Vec<MessageDto>>, AppError> {
    let limit = query.limit.unwrap_or(50);
    let mut messages = state
        .storage
        .list_messages(user.id, channel_id, query.before, query.after, limit)
        .await?;

    for msg in &mut messages {
        let live = state.gateway.get_presence(msg.author.id);
        if live != PresenceStatus::Offline {
            msg.author.status = live;
        }
    }

    Ok(Json(messages))
}

async fn create_message_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path(channel_id): Path<Snowflake>,
    Json(req): Json<CreateMessageRequest>,
) -> Result<(StatusCode, Json<MessageDto>), AppError> {
    if req.attachments.len() > rustcord_core::MAX_ATTACHMENTS_PER_MESSAGE {
        return Err(AppError::from(
            rustcord_core::DomainValidationError::InvalidAttachment(
                "too many attachments".into(),
            ),
        ));
    }

    let mut prepared = Vec::with_capacity(req.attachments.len());
    if !req.attachments.is_empty() {
        tokio::fs::create_dir_all("uploads").await?;
        for att in req.attachments {
            let base64_data = if let Some(idx) = att.data_base64.find(";base64,") {
                &att.data_base64[idx + 8..]
            } else {
                &att.data_base64
            };
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(base64_data)
                .map_err(|_| {
                    rustcord_core::DomainValidationError::InvalidAttachment(
                        "invalid base64 encoding".into(),
                    )
                })?;
            let meta = ValidatedAttachmentMeta::validate(
                &att.filename,
                &att.content_type,
                bytes.len(),
            )?;
            let att_id = state.snowflakes.next_id();
            let file_name = format!("{}_{}", att_id, meta.safe_filename);
            let file_path = std::path::Path::new("uploads").join(&file_name);
            tokio::fs::write(&file_path, &bytes).await?;

            prepared.push(PreparedAttachment {
                id: att_id,
                filename: meta.safe_filename,
                content_type: meta.content_type,
                size_bytes: meta.size_bytes as u64,
                url: format!("/uploads/{}", file_name),
                is_image: meta.is_image,
            });
        }
    }

    let parsed_content = MessageContent::parse_with_attachments(&req.content, !prepared.is_empty())?;
    let has_everyone_mention = parsed_content.mentions_everyone();
    let sanitized_req = CreateMessageRequest {
        content: parsed_content.into_inner(),
        reply_to_id: req.reply_to_id,
        nonce: req.nonce,
        attachments: Vec::new(),
    };

    let mut message = state
        .storage
        .create_message_with_attachments(user.id, channel_id, sanitized_req, prepared)
        .await?;
    message.author.status = {
        let live = state.gateway.get_presence(user.id);
        if live == PresenceStatus::Offline {
            PresenceStatus::Online
        } else {
            live
        }
    };

    let viewers = state
        .authorized_channel_viewers(message.guild_id, channel_id)
        .await;

    let can_mention_everyone = if has_everyone_mention {
        state
            .storage
            .compute_member_channel_permissions(channel_id, user.id)
            .await
            .map(|(_, _, perms)| perms.contains(Permissions::MENTION_EVERYONE))
            .unwrap_or(false)
    } else {
        false
    };

    let mentioned: Vec<Snowflake> = if can_mention_everyone {
        viewers
            .iter()
            .copied()
            .filter(|&uid| uid != user.id)
            .collect()
    } else {
        Vec::new()
    };

    state.gateway.record_channel_message(
        &viewers,
        user.id,
        channel_id,
        message.id,
        &mentioned,
    );

    // Fan-out zero-copy: serializa JSON 1 única vez em Arc<str> e envia só para quem tem VIEW_CHANNEL!
    state
        .gateway
        .dispatch_to_users(&viewers, "MESSAGE_CREATE", &message);

    Ok((StatusCode::CREATED, Json(message)))
}

async fn edit_message_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path((channel_id, message_id)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<EditMessageRequest>,
) -> Result<Json<MessageDto>, AppError> {
    let mut updated = state
        .storage
        .edit_message(user.id, channel_id, message_id, &req.content)
        .await?;
    let live = state.gateway.get_presence(updated.author.id);
    if live != PresenceStatus::Offline {
        updated.author.status = live;
    }

    let viewers = state
        .authorized_channel_viewers(updated.guild_id, channel_id)
        .await;
    state
        .gateway
        .dispatch_to_users(&viewers, "MESSAGE_UPDATE", &updated);

    Ok(Json(updated))
}

async fn toggle_reaction_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path((channel_id, message_id)): Path<(Snowflake, Snowflake)>,
    Json(req): Json<ToggleReactionRequest>,
) -> Result<Json<MessageReactionsUpdateDispatch>, AppError> {
    let dispatch = state
        .storage
        .toggle_reaction(user.id, channel_id, message_id, &req.emoji)
        .await?;
    let viewers = state
        .authorized_channel_viewers(dispatch.guild_id, channel_id)
        .await;
    state
        .gateway
        .dispatch_to_users(&viewers, "MESSAGE_REACTIONS_UPDATE", &dispatch);

    Ok(Json(dispatch))
}

async fn delete_message_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path((channel_id, message_id)): Path<(Snowflake, Snowflake)>,
) -> Result<StatusCode, AppError> {
    let deleted = state
        .storage
        .delete_message(user.id, channel_id, message_id)
        .await?;

    let viewers = state
        .authorized_channel_viewers(deleted.guild_id, channel_id)
        .await;
    state
        .gateway
        .dispatch_to_users(&viewers, "MESSAGE_DELETE", &deleted);

    Ok(StatusCode::NO_CONTENT)
}

async fn typing_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path(channel_id): Path<Snowflake>,
) -> Result<StatusCode, AppError> {
    let (guild_id, kind, perms) = state
        .storage
        .compute_member_channel_permissions(channel_id, user.id)
        .await?;

    if !(kind == ChannelKind::Text || kind == ChannelKind::Dm)
        || !perms.contains(Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES)
    {
        return Err(AppError::from(StorageError::MissingPermissions(
            Permissions::SEND_MESSAGES,
        )));
    }

    let viewers = state.authorized_channel_viewers(guild_id, channel_id).await;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let payload = TypingStartDispatch {
        channel_id,
        guild_id,
        user,
        timestamp_ms: now_ms,
    };
    state
        .gateway
        .dispatch_to_users(&viewers, "TYPING_START", &payload);

    Ok(StatusCode::NO_CONTENT)
}

async fn ack_handler(
    State(state): State<AppState>,
    AuthedUser(user): AuthedUser,
    Path(channel_id): Path<Snowflake>,
    Json(req): Json<AckMessageRequest>,
) -> Result<Json<ReadStateEntry>, AppError> {
    let (_, _, perms) = state
        .storage
        .compute_member_channel_permissions(channel_id, user.id)
        .await?;
    if !perms.contains(Permissions::VIEW_CHANNEL) {
        return Err(AppError::from(StorageError::MissingPermissions(
            Permissions::VIEW_CHANNEL,
        )));
    }

    let entry = state
        .gateway
        .ack_message(user.id, channel_id, req.message_id);
    Ok(Json(entry))
}
