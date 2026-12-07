use dashmap::DashMap;
use rand_core::{OsRng, RngCore};
use rustcord_protocol::{
    UserDto, VoiceServerUpdateDispatch, VoiceSignalPayload, VoiceStateDispatch, VoiceStateDto,
    VoiceStateUpdatePayload,
};
use rustcord_snowflake::Snowflake;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;
use tracing::{debug, info};

/// Taxa de amostragem padrão Opus no Rustcord/Discord (48 kHz fullband).
pub const OPUS_SAMPLE_RATE_HZ: u32 = 48_000;
/// Duração padrão de quadro Opus para baixa latência em salas SFU (20 ms).
pub const OPUS_FRAME_DURATION_MS: u8 = 20;
/// Canais estéreo Opus suportados pelo perfil WebRTC.
pub const OPUS_CHANNELS: u8 = 2;
/// Payload Type dinâmico RTP padrão negociado no SDP para Opus.
pub const OPUS_RTP_PAYLOAD_TYPE: u8 = 111;

/// Parâmetros recomendados de mídia Opus/WebRTC anunciados pelo SFU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpusSfuConfig {
    pub sample_rate_hz: u32,
    pub frame_duration_ms: u8,
    pub channels: u8,
    pub rtp_payload_type: u8,
    /// Discontinuous Transmission: reduz banda a quase zero em silêncio.
    pub enable_dtx: bool,
    /// Forward Error Correction in-band para redes com perda de pacotes UDP.
    pub enable_inband_fec: bool,
    pub target_bitrate_bps: u32,
}

impl Default for OpusSfuConfig {
    fn default() -> Self {
        Self {
            sample_rate_hz: OPUS_SAMPLE_RATE_HZ,
            frame_duration_ms: OPUS_FRAME_DURATION_MS,
            channels: OPUS_CHANNELS,
            rtp_payload_type: OPUS_RTP_PAYLOAD_TYPE,
            enable_dtx: true,
            enable_inband_fec: true,
            target_bitrate_bps: 64_000,
        }
    }
}

/// Resultado atômico de uma transição `VOICE_STATE_UPDATE` processada pelo `VoiceEngine`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceUpdateOutcome {
    /// Evento `VOICE_STATE_UPDATE` pronto para fan-out aos membros da Guild.
    pub dispatch: VoiceStateDispatch,
    /// Canal de voz anterior na mesma Guild (se o usuário trocou de sala ou saiu).
    pub previous_channel_id: Option<Snowflake>,
    /// Evento privado `VOICE_SERVER_UPDATE` enviado apenas ao próprio usuário
    /// quando ele entra em uma sala de voz ou troca de canal.
    pub server_update: Option<VoiceServerUpdateDispatch>,
}

/// Metadados efêmeros de sessão SFU e permissões efetivas de fala por `(guild_id, user_id)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceSessionToken {
    pub token: String,
    pub guild_id: Snowflake,
    pub channel_id: Snowflake,
    pub user_id: Snowflake,
    pub endpoint: String,
    pub can_speak: bool,
}

/// Erros de validação e roteamento server-side do plano de voz/SFU.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VoiceError {
    #[error(
        "usuário {user_id} não está conectado ao canal de voz {channel_id} na guild {guild_id}"
    )]
    SenderNotInChannel {
        user_id: Snowflake,
        guild_id: Snowflake,
        channel_id: Snowflake,
    },

    #[error(
        "transmissão de mídia bloqueada no servidor: usuário {user_id} sem permissão de fala ou mutado no canal {channel_id}"
    )]
    SenderMuted {
        user_id: Snowflake,
        guild_id: Snowflake,
        channel_id: Snowflake,
    },

    #[error(
        "destinatário {target_user_id} não está conectado ao mesmo canal de voz {channel_id} na guild {guild_id}"
    )]
    TargetNotInChannel {
        target_user_id: Snowflake,
        guild_id: Snowflake,
        channel_id: Snowflake,
    },

    #[error("tipo de sinalização de voz inválido ou vazio")]
    InvalidSignalType,

    #[error("payload de sinalização de voz excede os limites permitidos")]
    InvalidSignalPayload,
}

#[derive(Debug, Default)]
struct VoiceEngineInner {
    /// Estados ativos indexados por `(guild_id, user_id)`.
    states: DashMap<(Snowflake, Snowflake), VoiceStateDto>,
    /// Tokens efêmeros de sala de voz e cache de `can_speak` indexados por `(guild_id, user_id)`.
    sessions: DashMap<(Snowflake, Snowflake), VoiceSessionToken>,
    /// Configuração de áudio Opus anunciada pelo motor SFU.
    opus_config: OpusSfuConfig,
}

/// Motor lock-free de salas de voz, moderação server-side e roteamento de sinalização WebRTC/SFU.
///
/// Inspirado na arquitetura de voz em Rust do Discord:
/// - Desacopla `VOICE_STATE_UPDATE` + `VOICE_SERVER_UPDATE` da negociação SDP/ICE.
/// - Impõe `server_mute`, `self_mute` e a permissão `SPEAK` rigorosamente no servidor.
/// - Limpa salas órfãs automaticamente quando a última sessão WebSocket expira sem `RESUME`.
#[derive(Debug, Clone, Default)]
pub struct VoiceEngine {
    inner: Arc<VoiceEngineInner>,
}

impl VoiceEngine {
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn opus_config(&self) -> OpusSfuConfig {
        self.inner.opus_config
    }

    /// Processa `Opcode 4 (VOICE_STATE_UPDATE)` de entrada, troca de canal, atualização de mute/speaking ou saída.
    ///
    /// - Quando `payload.channel_id` é `None`, remove o usuário da sala atual na Guild, invalida o token SFU
    ///   e retorna `VoiceStateDispatch` com `channel_id: None` e `voice_state: None`.
    /// - Quando `payload.channel_id` é `Some(ch_id)`, preserva `server_mute`/`server_deaf` existentes na Guild,
    ///   força `speaking` estritamente no servidor e emite `VoiceServerUpdateDispatch` ao entrar ou trocar de canal.
    pub fn apply_voice_state_update(
        &self,
        user: UserDto,
        payload: VoiceStateUpdatePayload,
        can_speak: bool,
        endpoint: &str,
    ) -> VoiceUpdateOutcome {
        let guild_id = payload.guild_id;
        let user_id = user.id;
        let key = (guild_id, user_id);

        let Some(channel_id) = payload.channel_id else {
            self.inner.sessions.remove(&key);
            let previous_channel_id = self
                .inner
                .states
                .remove(&key)
                .map(|(_, prev_state)| prev_state.channel_id);

            if let Some(prev_ch) = previous_channel_id {
                info!(
                    %guild_id,
                    %user_id,
                    previous_channel_id = %prev_ch,
                    "Usuário desconectou do canal de voz"
                );
            }

            return VoiceUpdateOutcome {
                dispatch: VoiceStateDispatch {
                    guild_id,
                    user_id,
                    channel_id: None,
                    voice_state: None,
                },
                previous_channel_id,
                server_update: None,
            };
        };

        // Extrai estado prévio sem manter guard do DashMap aberto durante escritas subsequentes.
        let (previous_channel_id, server_mute, server_deaf) = self
            .inner
            .states
            .get(&key)
            .map(|entry| {
                let st = entry.value();
                (Some(st.channel_id), st.server_mute, st.server_deaf)
            })
            .unwrap_or((None, false, false));

        // Imposição estrita de fala no servidor Rust (nunca confia apenas no frontend).
        let speaking = payload.speaking
            && !payload.self_mute
            && !payload.self_deaf
            && !server_mute
            && !server_deaf
            && can_speak;

        let voice_state = VoiceStateDto {
            user,
            guild_id,
            channel_id,
            self_mute: payload.self_mute,
            self_deaf: payload.self_deaf,
            server_mute,
            server_deaf,
            speaking,
        };

        self.inner.states.insert(key, voice_state.clone());

        let channel_changed = previous_channel_id != Some(channel_id);
        let server_update = if channel_changed {
            let token = generate_voice_token();
            let session_token = VoiceSessionToken {
                token: token.clone(),
                guild_id,
                channel_id,
                user_id,
                endpoint: endpoint.to_owned(),
                can_speak,
            };
            self.inner.sessions.insert(key, session_token);

            info!(
                %guild_id,
                %user_id,
                %channel_id,
                ?previous_channel_id,
                can_speak,
                "Usuário entrou ou trocou de canal de voz; novo token SFU emitido"
            );

            Some(VoiceServerUpdateDispatch {
                token,
                guild_id,
                channel_id,
                endpoint: endpoint.to_owned(),
            })
        } else {
            // Mantém o token atual na mesma sala, atualizando apenas metadados de permissão/endpoint.
            if let Some(mut session) = self.inner.sessions.get_mut(&key) {
                session.can_speak = can_speak;
                if !endpoint.is_empty() {
                    session.endpoint = endpoint.to_owned();
                }
            } else {
                let token = generate_voice_token();
                self.inner.sessions.insert(
                    key,
                    VoiceSessionToken {
                        token,
                        guild_id,
                        channel_id,
                        user_id,
                        endpoint: endpoint.to_owned(),
                        can_speak,
                    },
                );
            }
            None
        };

        VoiceUpdateOutcome {
            dispatch: VoiceStateDispatch {
                guild_id,
                user_id,
                channel_id: Some(channel_id),
                voice_state: Some(voice_state),
            },
            previous_channel_id,
            server_update,
        }
    }

    /// Aplica moderação administrativa (`server_mute` / `server_deaf`) em tempo real no servidor.
    ///
    /// Caso o usuário esteja falando quando `server_mute` ou `server_deaf` é ativado,
    /// `speaking` é imediatamente forçado para `false`.
    pub fn set_server_moderation(
        &self,
        guild_id: Snowflake,
        target_user_id: Snowflake,
        server_mute: Option<bool>,
        server_deaf: Option<bool>,
    ) -> Option<VoiceStateDispatch> {
        let key = (guild_id, target_user_id);
        let can_speak = self
            .inner
            .sessions
            .get(&key)
            .map(|entry| entry.can_speak)
            .unwrap_or(true);

        let updated = {
            let mut state_ref = self.inner.states.get_mut(&key)?;
            if let Some(mute) = server_mute {
                state_ref.server_mute = mute;
            }
            if let Some(deaf) = server_deaf {
                state_ref.server_deaf = deaf;
            }
            if state_ref.server_mute || state_ref.server_deaf || !can_speak {
                state_ref.speaking = false;
            }
            state_ref.clone()
        };

        info!(
            %guild_id,
            %target_user_id,
            server_mute = updated.server_mute,
            server_deaf = updated.server_deaf,
            "Moderação de voz atualizada no servidor"
        );

        Some(VoiceStateDispatch {
            guild_id,
            user_id: target_user_id,
            channel_id: Some(updated.channel_id),
            voice_state: Some(updated),
        })
    }

    /// Remove o usuário de todas as salas de voz ativas em todas as Guilds.
    ///
    /// Deve ser invocado automaticamente pelo Gateway quando a última sessão WebSocket
    /// do usuário desconectar e expirar a janela de `RESUME`, evitando salas órfãs.
    pub fn disconnect_user_everywhere(&self, user_id: Snowflake) -> Vec<VoiceStateDispatch> {
        let mut keys_to_remove: Vec<(Snowflake, Snowflake)> = self
            .inner
            .states
            .iter()
            .filter_map(|entry| {
                let &(guild_id, uid) = entry.key();
                (uid == user_id).then_some((guild_id, uid))
            })
            .collect();

        keys_to_remove.sort_unstable_by_key(|&(guild_id, _)| guild_id);

        let mut dispatches = Vec::with_capacity(keys_to_remove.len());
        for key @ (guild_id, _) in keys_to_remove {
            self.inner.sessions.remove(&key);
            if self.inner.states.remove(&key).is_some() {
                info!(
                    %guild_id,
                    %user_id,
                    "Limpando estado de voz órfão após desconexão definitiva da sessão"
                );
                dispatches.push(VoiceStateDispatch {
                    guild_id,
                    user_id,
                    channel_id: None,
                    voice_state: None,
                });
            }
        }

        dispatches
    }

    /// Retorna todos os estados de voz ativos em uma Guild ordenados por `(channel_id, user_id)`.
    pub fn guild_voice_states(&self, guild_id: Snowflake) -> Vec<VoiceStateDto> {
        let mut states: Vec<VoiceStateDto> = self
            .inner
            .states
            .iter()
            .filter_map(|entry| {
                (entry.key().0 == guild_id).then(|| entry.value().clone())
            })
            .collect();

        states.sort_unstable_by_key(|st| (st.channel_id, st.user.id));
        states
    }

    /// Consulta o estado de voz atual de um usuário específico em uma Guild.
    pub fn get_voice_state(
        &self,
        guild_id: Snowflake,
        user_id: Snowflake,
    ) -> Option<VoiceStateDto> {
        self.inner
            .states
            .get(&(guild_id, user_id))
            .map(|entry| entry.value().clone())
    }

    /// Retorna os IDs de todos os participantes conectados a `(guild_id, channel_id)`,
    /// opcionalmente excluindo `exclude_user`.
    pub fn channel_peer_ids(
        &self,
        guild_id: Snowflake,
        channel_id: Snowflake,
        exclude_user: Option<Snowflake>,
    ) -> Vec<Snowflake> {
        let mut peers: Vec<Snowflake> = self
            .inner
            .states
            .iter()
            .filter_map(|entry| {
                let &(gid, uid) = entry.key();
                if gid == guild_id
                    && entry.value().channel_id == channel_id
                    && exclude_user != Some(uid)
                {
                    Some(uid)
                } else {
                    None
                }
            })
            .collect();

        peers.sort_unstable();
        peers
    }

    /// Retorna os IDs dos ouvintes aptos a receber áudio RTP Opus na sala
    /// (`!self_deaf && !server_deaf`), conforme política SFU de encaminhamento seletivo.
    pub fn channel_audio_listener_ids(
        &self,
        guild_id: Snowflake,
        channel_id: Snowflake,
        exclude_user: Option<Snowflake>,
    ) -> Vec<Snowflake> {
        let mut listeners: Vec<Snowflake> = self
            .inner
            .states
            .iter()
            .filter_map(|entry| {
                let &(gid, uid) = entry.key();
                let st = entry.value();
                if gid == guild_id
                    && st.channel_id == channel_id
                    && exclude_user != Some(uid)
                    && !st.self_deaf
                    && !st.server_deaf
                {
                    Some(uid)
                } else {
                    None
                }
            })
            .collect();

        listeners.sort_unstable();
        listeners
    }

    /// Valida em tempo constante o token efêmero emitido em `VOICE_SERVER_UPDATE`.
    pub fn validate_session_token(
        &self,
        guild_id: Snowflake,
        channel_id: Snowflake,
        user_id: Snowflake,
        candidate_token: &str,
    ) -> bool {
        let Some(entry) = self.inner.sessions.get(&(guild_id, user_id)) else {
            return false;
        };
        entry.channel_id == channel_id
            && constant_time_eq(entry.token.as_bytes(), candidate_token.as_bytes())
    }

    /// Remove todos os participantes conectados a um canal específico (ex: deleção do canal).
    pub fn remove_channel(
        &self,
        guild_id: Snowflake,
        channel_id: Snowflake,
    ) -> Vec<VoiceStateDispatch> {
        let mut users_in_channel: Vec<Snowflake> = self
            .inner
            .states
            .iter()
            .filter_map(|entry| {
                let &(gid, uid) = entry.key();
                (gid == guild_id && entry.value().channel_id == channel_id).then_some(uid)
            })
            .collect();

        users_in_channel.sort_unstable();

        let mut dispatches = Vec::with_capacity(users_in_channel.len());
        for user_id in users_in_channel {
            let key = (guild_id, user_id);
            self.inner.sessions.remove(&key);
            if self.inner.states.remove(&key).is_some() {
                dispatches.push(VoiceStateDispatch {
                    guild_id,
                    user_id,
                    channel_id: None,
                    voice_state: None,
                });
            }
        }
        dispatches
    }

    /// Valida e roteia pacotes `Opcode 12 (VOICE_SIGNAL)` estritamente dentro da mesma sala de voz.
    ///
    /// Regras aplicadas no servidor:
    /// 1. Confirma que `sender_id` está conectado em `(signal.guild_id, signal.channel_id)`.
    /// 2. Para sinais de áudio/mídia, bloqueia no servidor caso `server_mute`, `self_mute` ou `!can_speak`.
    /// 3. Sobrescreve `from_user_id = Some(sender_id)` para impedir falsificação de identidade.
    /// 4. Se `target_user_id` for `Some(target)` (SDP Offer/Answer/ICE direcionado), garante que `target`
    ///    esteja conectado na mesma sala; caso contrário faz broadcast apenas aos demais peers da sala.
    pub fn route_voice_signal(
        &self,
        sender_id: Snowflake,
        mut signal: VoiceSignalPayload,
    ) -> Result<(Vec<Snowflake>, VoiceSignalPayload), VoiceError> {
        if signal.signal_type.trim().is_empty() {
            return Err(VoiceError::InvalidSignalType);
        }

        if matches!(&signal.data, serde_json::Value::String(raw) if raw.len() > 262_144) {
            return Err(VoiceError::InvalidSignalPayload);
        }

        let key = (signal.guild_id, sender_id);
        let sender_state = self
            .inner
            .states
            .get(&key)
            .map(|entry| entry.value().clone())
            .ok_or(VoiceError::SenderNotInChannel {
                user_id: sender_id,
                guild_id: signal.guild_id,
                channel_id: signal.channel_id,
            })?;

        if sender_state.channel_id != signal.channel_id {
            return Err(VoiceError::SenderNotInChannel {
                user_id: sender_id,
                guild_id: signal.guild_id,
                channel_id: signal.channel_id,
            });
        }

        if is_audio_or_media_signal(&signal.signal_type) {
            let can_speak = self
                .inner
                .sessions
                .get(&key)
                .map(|entry| entry.can_speak)
                .unwrap_or(true);

            if sender_state.server_mute || sender_state.self_mute || !can_speak {
                debug!(
                    %sender_id,
                    guild_id = %signal.guild_id,
                    channel_id = %signal.channel_id,
                    signal_type = %signal.signal_type,
                    server_mute = sender_state.server_mute,
                    self_mute = sender_state.self_mute,
                    can_speak,
                    "Sinal de áudio/mídia descartado no servidor SFU por mute/permissão"
                );
                return Err(VoiceError::SenderMuted {
                    user_id: sender_id,
                    guild_id: signal.guild_id,
                    channel_id: signal.channel_id,
                });
            }
        }

        // Impede spoofing de origem: o servidor sempre carimba o remetente autenticado.
        signal.from_user_id = Some(sender_id);

        let recipients = match signal.target_user_id {
            Some(target_user_id) => {
                let in_same_channel = self
                    .inner
                    .states
                    .get(&(signal.guild_id, target_user_id))
                    .map(|entry| entry.value().channel_id == signal.channel_id)
                    .unwrap_or(false);

                if !in_same_channel {
                    return Err(VoiceError::TargetNotInChannel {
                        target_user_id,
                        guild_id: signal.guild_id,
                        channel_id: signal.channel_id,
                    });
                }

                vec![target_user_id]
            }
            None => self.channel_peer_ids(signal.guild_id, signal.channel_id, Some(sender_id)),
        };

        Ok((recipients, signal))
    }
}

/// Identifica se `signal_type` transporta quadros de áudio/mídia ou estado de fala
/// (sujeitos ao bloqueio server-side de `self_mute`, `server_mute` e permissão `SPEAK`),
/// distinguindo-os de mensagens de negociação de controle WebRTC (SDP Offer/Answer/ICE).
pub fn is_audio_or_media_signal(signal_type: &str) -> bool {
    let kind = signal_type.trim().to_ascii_lowercase();
    matches!(
        kind.as_str(),
        "audio" | "opus" | "pcm" | "voice" | "media" | "rtp" | "speaking" | "vad"
    ) || kind.starts_with("audio-")
        || kind.starts_with("audio_")
        || kind.starts_with("opus-")
        || kind.starts_with("opus_")
        || kind.starts_with("pcm-")
        || kind.starts_with("pcm_")
        || kind.starts_with("voice-")
        || kind.starts_with("voice_")
        || kind.starts_with("media-")
        || kind.starts_with("media_")
        || kind.starts_with("rtp-")
        || kind.starts_with("rtp_")
}

fn generate_voice_token() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&lhs, &rhs) in a.iter().zip(b.iter()) {
        diff |= lhs ^ rhs;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcord_protocol::PresenceStatus;
    use serde_json::json;

    fn sample_user(id: u64, name: &str) -> UserDto {
        UserDto {
            id: Snowflake::new(id),
            username: name.to_owned(),
            display_name: name.to_uppercase(),
            avatar_color: "#5865F2".to_owned(),
            status: PresenceStatus::Online,
        }
    }

    #[test]
    fn join_switch_and_leave_voice_channel_lifecycle() {
        let engine = VoiceEngine::new();
        let guild_id = Snowflake::new(10);
        let ch_lobby = Snowflake::new(100);
        let ch_gaming = Snowflake::new(200);
        let alice = sample_user(1, "alice");

        // 1. Entrada inicial na sala Lobby -> emite VOICE_SERVER_UPDATE com token efêmero.
        let joined = engine.apply_voice_state_update(
            alice.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(ch_lobby),
                self_mute: false,
                self_deaf: false,
                speaking: true,
            },
            true,
            "sfu-br-1.rustcord.local:4000",
        );

        assert_eq!(joined.previous_channel_id, None);
        assert_eq!(joined.dispatch.channel_id, Some(ch_lobby));
        assert!(joined.dispatch.voice_state.as_ref().unwrap().speaking);

        let first_server_update = joined
            .server_update
            .expect("deve emitir VOICE_SERVER_UPDATE ao entrar na sala");
        assert_eq!(first_server_update.channel_id, ch_lobby);
        assert_eq!(first_server_update.token.len(), 48);
        assert!(engine.validate_session_token(
            guild_id,
            ch_lobby,
            alice.id,
            &first_server_update.token
        ));

        // 2. Atualização de estado na MESMA sala -> não rotaciona nem reemite VOICE_SERVER_UPDATE.
        let same_room = engine.apply_voice_state_update(
            alice.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(ch_lobby),
                self_mute: false,
                self_deaf: false,
                speaking: false,
            },
            true,
            "sfu-br-1.rustcord.local:4000",
        );
        assert_eq!(same_room.previous_channel_id, Some(ch_lobby));
        assert!(same_room.server_update.is_none());
        assert!(engine.validate_session_token(
            guild_id,
            ch_lobby,
            alice.id,
            &first_server_update.token
        ));

        // 3. Troca de sala na mesma Guild -> remove da anterior e gera novo token para a nova sala.
        let switched = engine.apply_voice_state_update(
            alice.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(ch_gaming),
                self_mute: false,
                self_deaf: false,
                speaking: false,
            },
            true,
            "sfu-br-1.rustcord.local:4000",
        );
        assert_eq!(switched.previous_channel_id, Some(ch_lobby));
        assert_eq!(switched.dispatch.channel_id, Some(ch_gaming));
        let second_server_update = switched
            .server_update
            .expect("deve emitir novo VOICE_SERVER_UPDATE ao trocar de canal");
        assert_ne!(first_server_update.token, second_server_update.token);
        assert!(engine.channel_peer_ids(guild_id, ch_lobby, None).is_empty());
        assert_eq!(
            engine.channel_peer_ids(guild_id, ch_gaming, None),
            vec![alice.id]
        );
        assert_eq!(engine.guild_voice_states(guild_id).len(), 1);

        // 4. Saída limpa (channel_id: None) -> remove estado e invalida token.
        let left = engine.apply_voice_state_update(
            alice.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: None,
                self_mute: false,
                self_deaf: false,
                speaking: false,
            },
            true,
            "sfu-br-1.rustcord.local:4000",
        );
        assert_eq!(left.previous_channel_id, Some(ch_gaming));
        assert_eq!(left.dispatch.channel_id, None);
        assert!(left.dispatch.voice_state.is_none());
        assert!(left.server_update.is_none());
        assert!(engine.guild_voice_states(guild_id).is_empty());
        assert!(!engine.validate_session_token(
            guild_id,
            ch_gaming,
            alice.id,
            &second_server_update.token
        ));
    }

    #[test]
    fn enforces_server_side_speaking_restrictions_and_moderation() {
        let engine = VoiceEngine::new();
        let guild_id = Snowflake::new(20);
        let channel_id = Snowflake::new(300);
        let bob = sample_user(2, "bob");

        // Sem permissão SPEAK (can_speak == false): servidor força speaking = false.
        let no_perm = engine.apply_voice_state_update(
            bob.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(channel_id),
                self_mute: false,
                self_deaf: false,
                speaking: true,
            },
            false,
            "sfu.local",
        );
        assert!(!no_perm.dispatch.voice_state.unwrap().speaking);

        // Com self_mute == true: servidor força speaking = false mesmo com can_speak == true.
        let self_muted = engine.apply_voice_state_update(
            bob.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(channel_id),
                self_mute: true,
                self_deaf: false,
                speaking: true,
            },
            true,
            "sfu.local",
        );
        assert!(!self_muted.dispatch.voice_state.unwrap().speaking);

        // Com self_deaf == true: servidor força speaking = false.
        let self_deafened = engine.apply_voice_state_update(
            bob.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(channel_id),
                self_mute: false,
                self_deaf: true,
                speaking: true,
            },
            true,
            "sfu.local",
        );
        assert!(!self_deafened.dispatch.voice_state.unwrap().speaking);

        // Desmutado e com permissão SPEAK: speaking = true permitido.
        let active_speaking = engine.apply_voice_state_update(
            bob.clone(),
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(channel_id),
                self_mute: false,
                self_deaf: false,
                speaking: true,
            },
            true,
            "sfu.local",
        );
        assert!(active_speaking.dispatch.voice_state.unwrap().speaking);

        // Moderador aplica server_mute = true: derruba speaking imediatamente e preserva na troca de canal.
        let mod_dispatch = engine
            .set_server_moderation(guild_id, bob.id, Some(true), None)
            .expect("usuário conectado deve receber moderação");
        let mod_state = mod_dispatch.voice_state.unwrap();
        assert!(mod_state.server_mute);
        assert!(!mod_state.speaking);

        let switched_still_muted = engine.apply_voice_state_update(
            bob,
            VoiceStateUpdatePayload {
                guild_id,
                channel_id: Some(Snowflake::new(301)),
                self_mute: false,
                self_deaf: false,
                speaking: true,
            },
            true,
            "sfu.local",
        );
        let st = switched_still_muted.dispatch.voice_state.unwrap();
        assert!(st.server_mute);
        assert!(!st.speaking);
    }

    #[test]
    fn routes_voice_signals_isolated_by_room_and_blocks_muted_media() {
        let engine = VoiceEngine::new();
        let guild_id = Snowflake::new(30);
        let room_a = Snowflake::new(400);
        let room_b = Snowflake::new(500);

        let alice = sample_user(1, "alice");
        let bob = sample_user(2, "bob");
        let charlie = sample_user(3, "charlie");
        let outsider_id = Snowflake::new(99);

        for (user, room) in [
            (alice.clone(), room_a),
            (bob.clone(), room_a),
            (charlie.clone(), room_b),
        ] {
            engine.apply_voice_state_update(
                user,
                VoiceStateUpdatePayload {
                    guild_id,
                    channel_id: Some(room),
                    self_mute: false,
                    self_deaf: false,
                    speaking: false,
                },
                true,
                "sfu.local",
            );
        }

        // Broadcast na room_a alcança apenas Bob (exclui Alice e isola Charlie da room_b),
        // sobrescrevendo qualquer tentativa de spoofing em from_user_id.
        let (peers, routed) = engine
            .route_voice_signal(
                alice.id,
                VoiceSignalPayload {
                    guild_id,
                    channel_id: room_a,
                    target_user_id: None,
                    from_user_id: Some(charlie.id),
                    signal_type: "webrtc-offer".to_owned(),
                    data: json!({ "sdp": "v=0..." }),
                },
            )
            .expect("broadcast na mesma sala deve suceder");
        assert_eq!(peers, vec![bob.id]);
        assert_eq!(routed.from_user_id, Some(alice.id));

        // Sinal direcionado (ICE Candidate) para peer da mesma sala funciona.
        let (direct_peers, _) = engine
            .route_voice_signal(
                bob.id,
                VoiceSignalPayload {
                    guild_id,
                    channel_id: room_a,
                    target_user_id: Some(alice.id),
                    from_user_id: None,
                    signal_type: "ice-candidate".to_owned(),
                    data: json!({ "candidate": "candidate:1 1 UDP ..." }),
                },
            )
            .expect("ICE direcionado na mesma sala deve suceder");
        assert_eq!(direct_peers, vec![alice.id]);

        // Sinal direcionado cruzando salas diferentes é bloqueado.
        let cross_room_err = engine
            .route_voice_signal(
                alice.id,
                VoiceSignalPayload {
                    guild_id,
                    channel_id: room_a,
                    target_user_id: Some(charlie.id),
                    from_user_id: None,
                    signal_type: "sdp-offer".to_owned(),
                    data: json!({}),
                },
            )
            .unwrap_err();
        assert_eq!(
            cross_room_err,
            VoiceError::TargetNotInChannel {
                target_user_id: charlie.id,
                guild_id,
                channel_id: room_a,
            }
        );

        // Usuário desconectado tentando injetar sinal na sala é bloqueado.
        let outsider_err = engine
            .route_voice_signal(
                outsider_id,
                VoiceSignalPayload {
                    guild_id,
                    channel_id: room_a,
                    target_user_id: None,
                    from_user_id: None,
                    signal_type: "ice-candidate".to_owned(),
                    data: json!({}),
                },
            )
            .unwrap_err();
        assert_eq!(
            outsider_err,
            VoiceError::SenderNotInChannel {
                user_id: outsider_id,
                guild_id,
                channel_id: room_a,
            }
        );

        // Quando mutado no servidor (ou self_mute), ICE continua liberado mas pacotes de áudio são barrados!
        engine.set_server_moderation(guild_id, alice.id, Some(true), None);

        assert!(engine
            .route_voice_signal(
                alice.id,
                VoiceSignalPayload {
                    guild_id,
                    channel_id: room_a,
                    target_user_id: Some(bob.id),
                    from_user_id: None,
                    signal_type: "ice-candidate".to_owned(),
                    data: json!({ "candidate": "..." }),
                },
            )
            .is_ok());

        let muted_audio_err = engine
            .route_voice_signal(
                alice.id,
                VoiceSignalPayload {
                    guild_id,
                    channel_id: room_a,
                    target_user_id: None,
                    from_user_id: None,
                    signal_type: "opus_frame".to_owned(),
                    data: json!({ "payload": "AAAA" }),
                },
            )
            .unwrap_err();
        assert_eq!(
            muted_audio_err,
            VoiceError::SenderMuted {
                user_id: alice.id,
                guild_id,
                channel_id: room_a,
            }
        );
    }

    #[test]
    fn disconnect_user_everywhere_cleans_all_orphan_rooms() {
        let engine = VoiceEngine::new();
        let guild_one = Snowflake::new(101);
        let guild_two = Snowflake::new(202);
        let room_one = Snowflake::new(1001);
        let room_two = Snowflake::new(2002);

        let alice = sample_user(1, "alice");
        let bob = sample_user(2, "bob");

        engine.apply_voice_state_update(
            alice.clone(),
            VoiceStateUpdatePayload {
                guild_id: guild_one,
                channel_id: Some(room_one),
                self_mute: false,
                self_deaf: false,
                speaking: false,
            },
            true,
            "sfu.local",
        );
        engine.apply_voice_state_update(
            alice.clone(),
            VoiceStateUpdatePayload {
                guild_id: guild_two,
                channel_id: Some(room_two),
                self_mute: false,
                self_deaf: false,
                speaking: false,
            },
            true,
            "sfu.local",
        );
        engine.apply_voice_state_update(
            bob.clone(),
            VoiceStateUpdatePayload {
                guild_id: guild_one,
                channel_id: Some(room_one),
                self_mute: false,
                self_deaf: false,
                speaking: false,
            },
            true,
            "sfu.local",
        );

        let dispatches = engine.disconnect_user_everywhere(alice.id);
        assert_eq!(dispatches.len(), 2);
        assert_eq!(dispatches[0].guild_id, guild_one);
        assert_eq!(dispatches[0].channel_id, None);
        assert!(dispatches[0].voice_state.is_none());
        assert_eq!(dispatches[1].guild_id, guild_two);
        assert_eq!(dispatches[1].channel_id, None);
        assert!(dispatches[1].voice_state.is_none());

        // Alice foi removida das duas Guilds; Bob permanece intacto na guild_one.
        assert_eq!(
            engine.channel_peer_ids(guild_one, room_one, None),
            vec![bob.id]
        );
        assert!(engine.guild_voice_states(guild_two).is_empty());
        assert!(engine.disconnect_user_everywhere(alice.id).is_empty());
    }
}
