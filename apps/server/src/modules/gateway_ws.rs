use axum::{
    extract::{
        ws::{CloseFrame, Message as WsMessage, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
    routing::get,
    Router,
};
use futures_util::StreamExt;
use rustcord_gateway::{
    close_codes, GatewayHub, HEARTBEAT_GRACE_MS, HEARTBEAT_INTERVAL_MS, IDENTIFY_TIMEOUT_MS,
};
use rustcord_permissions::Permissions;
use rustcord_protocol::{
    ChannelKind, GatewayEnvelope, GatewayOpcode, IdentifyPayload, PresenceDispatch, PresenceStatus,
    PresenceUpdatePayload, ReadyPayload, ResumePayload, UserDto, VoiceSignalPayload,
    VoiceStateUpdatePayload,
};
use rustcord_snowflake::Snowflake;
use std::{sync::Arc, time::Duration};
use tracing::warn;

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new().route("/gateway/ws", get(gateway_ws_handler))
}

async fn gateway_ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| run_gateway_session(socket, state))
}

enum HandshakeResult {
    Authenticated {
        session_id: Snowflake,
        user: UserDto,
        rx: tokio::sync::mpsc::Receiver<Arc<str>>,
    },
    Closed,
}

async fn run_gateway_session(mut socket: WebSocket, state: AppState) {
    // 1. Envia Opcode 10 (HELLO) imediatamente
    let hello = GatewayHub::hello_frame();
    if socket
        .send(WsMessage::Text((*hello).to_owned()))
        .await
        .is_err()
    {
        return;
    }

    // 2. Aguarda IDENTIFY ou RESUME dentro de IDENTIFY_TIMEOUT_MS (10s)
    let handshake = tokio::time::timeout(
        Duration::from_millis(IDENTIFY_TIMEOUT_MS),
        perform_handshake(&mut socket, &state),
    )
    .await;

    let (session_id, mut current_user, mut rx) = match handshake {
        Ok(HandshakeResult::Authenticated {
            session_id,
            user,
            rx,
        }) => (session_id, user, rx),
        Ok(HandshakeResult::Closed) => return,
        Err(_) => {
            let _ = socket
                .send(WsMessage::Close(Some(CloseFrame {
                    code: close_codes::SESSION_TIMED_OUT,
                    reason: "IDENTIFY timed out".into(),
                })))
                .await;
            return;
        }
    };

    // 3. Loop principal tokio::select! (outbound zero-copy + inbound opcodes + heartbeat watchdog)
    let mut watchdog = tokio::time::interval(Duration::from_millis(
        HEARTBEAT_INTERVAL_MS + HEARTBEAT_GRACE_MS,
    ));
    watchdog.tick().await;
    let mut awaiting_heartbeat = false;

    loop {
        tokio::select! {
            outbound = rx.recv() => {
                match outbound {
                    Some(frame) => {
                        if socket.send(WsMessage::Text((*frame).to_owned())).await.is_err() {
                            break;
                        }
                    }
                    None => {
                        // Canal fechado pelo GatewayHub (slow consumer desconectado com 4008)
                        let _ = socket
                            .send(WsMessage::Close(Some(CloseFrame {
                                code: close_codes::RATE_LIMITED_OR_SLOW_CONSUMER,
                                reason: "Outbound buffer overflow".into(),
                            })))
                            .await;
                        break;
                    }
                }
            }
            inbound = socket.next() => {
                match inbound {
                    Some(Ok(WsMessage::Text(raw))) => {
                        let Ok(env) = serde_json::from_str::<GatewayEnvelope>(&raw) else {
                            continue;
                        };
                        match env.op {
                            op if op == GatewayOpcode::Heartbeat.as_u8() => {
                                awaiting_heartbeat = false;
                                let ack = GatewayHub::heartbeat_ack_frame();
                                if socket.send(WsMessage::Text((*ack).to_owned())).await.is_err() {
                                    break;
                                }
                            }
                            op if op == GatewayOpcode::PresenceUpdate.as_u8() => {
                                if let Some(d) = env.d {
                                    if let Ok(req) = serde_json::from_value::<PresenceUpdatePayload>(d) {
                                        current_user.status = req.status;
                                        state.gateway.set_presence(current_user.id, req.status);
                                        let _ = state.storage.update_user_status(current_user.id, req.status).await;
                                        let peers = state.peers_sharing_guilds_with(current_user.id).await;
                                        state.gateway.dispatch_to_users(
                                            &peers,
                                            "PRESENCE_UPDATE",
                                            &PresenceDispatch {
                                                user_id: current_user.id,
                                                status: req.status,
                                            },
                                        );
                                    }
                                }
                            }
                            op if op == GatewayOpcode::VoiceStateUpdate.as_u8() => {
                                if let Some(d) = env.d {
                                    if let Ok(req) = serde_json::from_value::<VoiceStateUpdatePayload>(d) {
                                        handle_voice_state_opcode(&state, &current_user, session_id, req).await;
                                    }
                                }
                            }
                            op if op == GatewayOpcode::VoiceSignal.as_u8() => {
                                if let Some(d) = env.d {
                                    if let Ok(signal) = serde_json::from_value::<VoiceSignalPayload>(d) {
                                        handle_voice_signal_opcode(&state, current_user.id, signal);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    Some(Ok(WsMessage::Ping(p))) => {
                        if socket.send(WsMessage::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            _ = watchdog.tick() => {
                if awaiting_heartbeat {
                    warn!(%session_id, user_id = %current_user.id, "Sessão encerrada por falta de HEARTBEAT");
                    break;
                }
                awaiting_heartbeat = true;
            }
        }
    }

    // 4. Limpeza determinística da sessão e salas de voz órfãs se todas as abas fecharam
    if let Some((user, went_offline)) = state.gateway.unregister_session(session_id) {
        if went_offline {
            let _ = state
                .storage
                .update_user_status(user.id, PresenceStatus::Offline)
                .await;
            let peers = state.peers_sharing_guilds_with(user.id).await;
            state.gateway.dispatch_to_users(
                &peers,
                "PRESENCE_UPDATE",
                &PresenceDispatch {
                    user_id: user.id,
                    status: PresenceStatus::Offline,
                },
            );

            for voice_dispatch in state.voice.disconnect_user_everywhere(user.id) {
                if let Ok(member_ids) = state
                    .storage
                    .guild_member_ids(voice_dispatch.guild_id)
                    .await
                {
                    state.gateway.dispatch_to_users(
                        &member_ids,
                        "VOICE_STATE_UPDATE",
                        &voice_dispatch,
                    );
                }
            }
        }
    }
}

async fn perform_handshake(socket: &mut WebSocket, state: &AppState) -> HandshakeResult {
    while let Some(Ok(msg)) = socket.next().await {
        let WsMessage::Text(raw) = msg else {
            if matches!(msg, WsMessage::Close(_)) {
                return HandshakeResult::Closed;
            }
            continue;
        };

        let Ok(env) = serde_json::from_str::<GatewayEnvelope>(&raw) else {
            let _ = socket
                .send(WsMessage::Close(Some(CloseFrame {
                    code: close_codes::DECODE_ERROR,
                    reason: "Malformed JSON envelope".into(),
                })))
                .await;
            return HandshakeResult::Closed;
        };

        if env.op == GatewayOpcode::Heartbeat.as_u8() {
            let ack = GatewayHub::heartbeat_ack_frame();
            if socket.send(WsMessage::Text((*ack).to_owned())).await.is_err() {
                return HandshakeResult::Closed;
            }
            continue;
        }

        if env.op == GatewayOpcode::Identify.as_u8() {
            let Some(d) = env.d else {
                return HandshakeResult::Closed;
            };
            let Ok(ident) = serde_json::from_value::<IdentifyPayload>(d) else {
                return HandshakeResult::Closed;
            };

            let Ok(mut user) = state.storage.authenticate_token(&ident.token).await else {
                let _ = socket
                    .send(WsMessage::Close(Some(CloseFrame {
                        code: close_codes::AUTHENTICATION_FAILED,
                        reason: "Invalid authentication token".into(),
                    })))
                    .await;
                return HandshakeResult::Closed;
            };

            let session_id = state.snowflakes.next_id();
            user.status = PresenceStatus::Online;

            if let Ok(saved_rs) = state.storage.get_user_read_states(user.id).await {
                state.gateway.hydrate_user_read_states(user.id, saved_rs);
            }

            let (rx, became_online) = state.gateway.register_session(session_id, user.clone());
            user.status = state.gateway.get_presence(user.id);

            let guilds = state
                .storage
                .list_user_guilds(user.id)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|g| state.enrich_guild_realtime(g))
                .collect();

            let mut dm_channels = state.storage.list_user_dms(user.id).await.unwrap_or_default();
            for dm in &mut dm_channels {
                let live = state.gateway.get_presence(dm.recipient.id);
                if live != PresenceStatus::Offline {
                    dm.recipient.status = live;
                }
            }

            let ready = ReadyPayload {
                session_id,
                user: user.clone(),
                guilds,
                dm_channels,
                read_states: state.gateway.user_read_states(user.id),
                online_user_ids: state.gateway.online_user_ids(),
            };

            let ready_frame =
                GatewayHub::encode_direct_dispatch(Some(state.gateway.current_seq()), "READY", &ready);
            if socket
                .send(WsMessage::Text((*ready_frame).to_owned()))
                .await
                .is_err()
            {
                state.gateway.unregister_session(session_id);
                return HandshakeResult::Closed;
            }

            if became_online {
                let _ = state
                    .storage
                    .update_user_status(user.id, PresenceStatus::Online)
                    .await;
                let peers = state.peers_sharing_guilds_with(user.id).await;
                state.gateway.dispatch_to_users(
                    &peers,
                    "PRESENCE_UPDATE",
                    &PresenceDispatch {
                        user_id: user.id,
                        status: PresenceStatus::Online,
                    },
                );
            }

            return HandshakeResult::Authenticated {
                session_id,
                user,
                rx,
            };
        }

        if env.op == GatewayOpcode::Resume.as_u8() {
            let Some(d) = env.d else {
                return HandshakeResult::Closed;
            };
            let Ok(resume) = serde_json::from_value::<ResumePayload>(d) else {
                return HandshakeResult::Closed;
            };

            let Ok(mut user) = state.storage.authenticate_token(&resume.token).await else {
                let _ = socket
                    .send(WsMessage::Close(Some(CloseFrame {
                        code: close_codes::AUTHENTICATION_FAILED,
                        reason: "Invalid token on RESUME".into(),
                    })))
                    .await;
                return HandshakeResult::Closed;
            };

            if let Some(missed_frames) = state.gateway.replay_since(user.id, resume.seq) {
                let session_id = resume.session_id;
                user.status = PresenceStatus::Online;
                let (rx, became_online) = state.gateway.register_session(session_id, user.clone());

                for frame in missed_frames {
                    if socket
                        .send(WsMessage::Text((*frame).to_owned()))
                        .await
                        .is_err()
                    {
                        state.gateway.unregister_session(session_id);
                        return HandshakeResult::Closed;
                    }
                }

                let resumed = GatewayHub::encode_direct_dispatch(
                    Some(state.gateway.current_seq()),
                    "RESUMED",
                    &serde_json::json!({ "replayed": true }),
                );
                if socket
                    .send(WsMessage::Text((*resumed).to_owned()))
                    .await
                    .is_err()
                {
                    state.gateway.unregister_session(session_id);
                    return HandshakeResult::Closed;
                }

                if became_online {
                    let peers = state.peers_sharing_guilds_with(user.id).await;
                    state.gateway.dispatch_to_users(
                        &peers,
                        "PRESENCE_UPDATE",
                        &PresenceDispatch {
                            user_id: user.id,
                            status: PresenceStatus::Online,
                        },
                    );
                }

                return HandshakeResult::Authenticated {
                    session_id,
                    user,
                    rx,
                };
            } else {
                // Fora da janela de replay: envia Opcode 9 (INVALID_SESSION) para o cliente fazer IDENTIFY limpo
                let invalid = GatewayHub::invalid_session_frame(false);
                if socket
                    .send(WsMessage::Text((*invalid).to_owned()))
                    .await
                    .is_err()
                {
                    return HandshakeResult::Closed;
                }
            }
        }
    }

    HandshakeResult::Closed
}

async fn handle_voice_state_opcode(
    state: &AppState,
    user: &UserDto,
    session_id: Snowflake,
    payload: VoiceStateUpdatePayload,
) {
    let can_speak = if let Some(ch_id) = payload.channel_id {
        let Ok((channel_guild_id, kind, perms)) = state
            .storage
            .compute_member_channel_permissions(ch_id, user.id)
            .await
        else {
            return;
        };

        if channel_guild_id != payload.guild_id
            || kind != ChannelKind::Voice
            || !perms.contains(Permissions::VIEW_CHANNEL | Permissions::CONNECT)
        {
            return;
        }
        perms.contains(Permissions::SPEAK)
    } else {
        false
    };

    let outcome =
        state
            .voice
            .apply_voice_state_update(user.clone(), payload, can_speak, &state.ws_endpoint);

    if let Ok(member_ids) = state
        .storage
        .guild_member_ids(outcome.dispatch.guild_id)
        .await
    {
        state
            .gateway
            .dispatch_to_users(&member_ids, "VOICE_STATE_UPDATE", &outcome.dispatch);
    }

    if let Some(server_update) = outcome.server_update {
        let direct = GatewayHub::encode_direct_dispatch(
            Some(state.gateway.current_seq()),
            "VOICE_SERVER_UPDATE",
            &server_update,
        );
        state.gateway.send_to_session(session_id, direct);
    }
}

fn handle_voice_signal_opcode(state: &AppState, sender_id: Snowflake, signal: VoiceSignalPayload) {
    if let Ok((targets, stamped_signal)) = state.voice.route_voice_signal(sender_id, signal) {
        if !targets.is_empty() {
            state
                .gateway
                .dispatch_to_users(&targets, "VOICE_SIGNAL", &stamped_signal);
        }
    }
}
