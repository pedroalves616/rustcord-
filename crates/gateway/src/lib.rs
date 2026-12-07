use dashmap::{DashMap, DashSet};
use rustcord_protocol::{
    GatewayEnvelope, GatewayOpcode, HelloPayload, PresenceStatus, ReadStateEntry, UserDto,
};
use rustcord_snowflake::Snowflake;
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::{self, error::TrySendError};

/// Intervalo padrão de Heartbeat enviado no `Opcode 10 (HELLO)` (41.25s, padrão Discord).
pub const HEARTBEAT_INTERVAL_MS: u64 = 41_250;

/// Tolerância adicional antes de encerrar conexões zumbis sem `HEARTBEAT`.
pub const HEARTBEAT_GRACE_MS: u64 = 15_000;

/// Timeout máximo para receber `IDENTIFY` ou `RESUME` após abertura do socket.
pub const IDENTIFY_TIMEOUT_MS: u64 = 10_000;

/// Capacidade máxima da fila outbound por sessão WebSocket (backpressure contra slow consumers).
pub const SESSION_CHANNEL_CAPACITY: usize = 256;

/// Quantidade máxima de eventos retidos em memória para `Opcode 6 (RESUME)`.
pub const REPLAY_BUFFER_CAPACITY: usize = 512;

/// Códigos de fechamento WebSocket compatíveis com a semântica do Discord Gateway.
pub mod close_codes {
    pub const UNKNOWN_ERROR: u16 = 4000;
    pub const UNKNOWN_OPCODE: u16 = 4001;
    pub const DECODE_ERROR: u16 = 4002;
    pub const NOT_AUTHENTICATED: u16 = 4003;
    pub const AUTHENTICATION_FAILED: u16 = 4004;
    pub const ALREADY_AUTHENTICATED: u16 = 4005;
    pub const INVALID_SEQ: u16 = 4007;
    pub const RATE_LIMITED_OR_SLOW_CONSUMER: u16 = 4008;
    pub const SESSION_TIMED_OUT: u16 = 4009;
}

/// Handle imutável/clonável de uma sessão WebSocket autenticada no Gateway.
#[derive(Debug, Clone)]
pub struct SessionHandle {
    pub session_id: Snowflake,
    pub user: UserDto,
    pub tx: mpsc::Sender<Arc<str>>,
}

#[derive(Debug, Clone)]
struct UserPresenceState {
    sessions: HashSet<Snowflake>,
    status: PresenceStatus,
}

impl Default for UserPresenceState {
    fn default() -> Self {
        Self {
            sessions: HashSet::new(),
            status: PresenceStatus::Offline,
        }
    }
}

#[derive(Debug, Clone)]
enum ReplayAudience {
    All,
    Users(HashSet<Snowflake>),
}

impl ReplayAudience {
    #[inline]
    fn allows(&self, user_id: Snowflake) -> bool {
        match self {
            Self::All => true,
            Self::Users(users) => users.contains(&user_id),
        }
    }
}

#[derive(Debug, Clone)]
struct ReplayEvent {
    seq: u64,
    audience: ReplayAudience,
    payload: Arc<str>,
}

#[derive(Debug, Default)]
struct ReplayBuffer {
    /// Maior `seq` já removido por estouro de capacidade (`REPLAY_BUFFER_CAPACITY`).
    evicted_max_seq: u64,
    events: VecDeque<ReplayEvent>,
}

#[derive(Debug)]
struct GatewayHubInner {
    seq: AtomicU64,
    /// Sessões ativas indexadas por `session_id`.
    /// Hierarquia estrita de locks quando combinado com `user_presence`:
    /// SEMPRE adquirir `user_presence` ANTES de `sessions`.
    sessions: DashMap<Snowflake, SessionHandle>,
    /// Sessões ativas e status de presença consolidado por `user_id` (suporte multi-aba).
    user_presence: DashMap<Snowflake, UserPresenceState>,
    /// Ring buffer protegido por lock curto para `Opcode 6 (RESUME)`.
    replay: Mutex<ReplayBuffer>,
    /// Serviço lock-free de Read States indexado por `(user_id, channel_id)`.
    read_states: DashMap<(Snowflake, Snowflake), ReadStateEntry>,
    /// Índice secundário `user_id -> Set<channel_id>` para leitura O(canais do usuário) no `READY`.
    user_read_state_channels: DashMap<Snowflake, HashSet<Snowflake>>,
    /// Conjunto de chaves `(user_id, channel_id)` modificadas pendentes de flush em lote (write-behind).
    dirty_read_states: DashSet<(Snowflake, Snowflake)>,
}

impl Default for GatewayHubInner {
    fn default() -> Self {
        Self {
            seq: AtomicU64::new(0),
            sessions: DashMap::new(),
            user_presence: DashMap::new(),
            replay: Mutex::new(ReplayBuffer {
                evicted_max_seq: 0,
                events: VecDeque::with_capacity(REPLAY_BUFFER_CAPACITY),
            }),
            read_states: DashMap::new(),
            user_read_state_channels: DashMap::new(),
            dirty_read_states: DashSet::new(),
        }
    }
}

/// Hub central Real-Time do Gateway e serviço em memória de Read States & Presença.
///
/// Envolto internamente em `Arc`, portanto `Clone` é O(1) e seguro entre tasks do Tokio.
#[derive(Debug, Clone, Default)]
pub struct GatewayHub {
    inner: Arc<GatewayHubInner>,
}

impl GatewayHub {
    pub fn new() -> Self {
        Self::default()
    }

    /// Retorna o último número de sequência (`s`) emitido pelo Gateway.
    #[inline]
    pub fn current_seq(&self) -> u64 {
        self.inner.seq.load(Ordering::Acquire)
    }

    /// Frame `Opcode 10 (HELLO)` pré-formatado com `HEARTBEAT_INTERVAL_MS`.
    pub fn hello_frame() -> Arc<str> {
        let env = GatewayEnvelope {
            op: GatewayOpcode::Hello.as_u8(),
            d: Some(HelloPayload {
                heartbeat_interval: HEARTBEAT_INTERVAL_MS,
            }),
            s: None,
            t: None,
        };
        Arc::from(serde_json::to_string(&env).expect("HELLO envelope must serialize"))
    }

    /// Frame `Opcode 11 (HEARTBEAT_ACK)`.
    pub fn heartbeat_ack_frame() -> Arc<str> {
        let env = GatewayEnvelope::<()> {
            op: GatewayOpcode::HeartbeatAck.as_u8(),
            d: None,
            s: None,
            t: None,
        };
        Arc::from(serde_json::to_string(&env).expect("HEARTBEAT_ACK envelope must serialize"))
    }

    /// Frame `Opcode 9 (INVALID_SESSION)` indicando se o cliente pode tentar `RESUME`.
    pub fn invalid_session_frame(resumable: bool) -> Arc<str> {
        let env = GatewayEnvelope {
            op: GatewayOpcode::InvalidSession.as_u8(),
            d: Some(resumable),
            s: None,
            t: None,
        };
        Arc::from(serde_json::to_string(&env).expect("INVALID_SESSION envelope must serialize"))
    }

    /// Frame `Opcode 7 (RECONNECT)`.
    pub fn reconnect_frame() -> Arc<str> {
        let env = GatewayEnvelope::<()> {
            op: GatewayOpcode::Reconnect.as_u8(),
            d: None,
            s: None,
            t: None,
        };
        Arc::from(serde_json::to_string(&env).expect("RECONNECT envelope must serialize"))
    }

    /// Serializa um evento `Opcode 0 (DISPATCH)` direto para uma sessão específica (ex: `READY`, `RESUMED`).
    pub fn encode_direct_dispatch<T: Serialize>(
        seq: Option<u64>,
        event_name: &str,
        data: &T,
    ) -> Arc<str> {
        let env = GatewayEnvelope {
            op: GatewayOpcode::Dispatch.as_u8(),
            d: Some(data),
            s: seq,
            t: Some(event_name.to_string()),
        };
        Arc::from(serde_json::to_string(&env).expect("direct DISPATCH envelope must serialize"))
    }

    // =========================================================================
    // Sessões & Presença Multi-Aba
    // =========================================================================

    /// Registra uma nova sessão limitada (`SESSION_CHANNEL_CAPACITY = 256`), incrementa as
    /// sessões ativas de `user.id` e promove presença para `Online` caso estivesse `Offline`.
    ///
    /// Retorna `(rx, became_online)`.
    pub fn register_session(
        &self,
        session_id: Snowflake,
        mut user: UserDto,
    ) -> (mpsc::Receiver<Arc<str>>, bool) {
        let (tx, rx) = mpsc::channel(SESSION_CHANNEL_CAPACITY);
        let user_id = user.id;

        // Ordem estrita de locks: `user_presence` -> `sessions`.
        let mut presence_entry = self.inner.user_presence.entry(user_id).or_default();
        let became_online = if presence_entry.status == PresenceStatus::Offline {
            presence_entry.status = PresenceStatus::Online;
            true
        } else {
            false
        };
        presence_entry.sessions.insert(session_id);
        user.status = presence_entry.status;

        let handle = SessionHandle {
            session_id,
            user,
            tx,
        };
        self.inner.sessions.insert(session_id, handle);

        (rx, became_online)
    }

    /// Remove uma sessão ativa. Se o usuário não possuir mais nenhuma aba/sessão conectada,
    /// define sua presença como `PresenceStatus::Offline` e retorna `Some((user, true))`.
    pub fn unregister_session(&self, session_id: Snowflake) -> Option<(UserDto, bool)> {
        let user_id = self
            .inner
            .sessions
            .get(&session_id)
            .map(|entry| entry.user.id)?;

        // Ordem estrita de locks: `user_presence` -> `sessions`.
        let mut presence_entry = self.inner.user_presence.get_mut(&user_id)?;
        let (_, mut removed_handle) = self.inner.sessions.remove(&session_id)?;

        presence_entry.sessions.remove(&session_id);
        let went_offline = if presence_entry.sessions.is_empty() {
            let was_visible = presence_entry.status != PresenceStatus::Offline;
            presence_entry.status = PresenceStatus::Offline;
            was_visible
        } else {
            false
        };

        removed_handle.user.status = presence_entry.status;
        Some((removed_handle.user, went_offline))
    }

    /// Consulta o handle de uma sessão ativa.
    pub fn get_session(&self, session_id: Snowflake) -> Option<SessionHandle> {
        self.inner.sessions.get(&session_id).map(|s| s.clone())
    }

    /// Verifica se uma sessão específica continua registrada no Hub.
    #[inline]
    pub fn is_session_active(&self, session_id: Snowflake) -> bool {
        self.inner.sessions.contains_key(&session_id)
    }

    /// Total global de sessões WebSocket conectadas no momento.
    #[inline]
    pub fn active_session_count(&self) -> usize {
        self.inner.sessions.len()
    }

    /// Quantidade de sessões/abas simultâneas abertas por `user_id`.
    pub fn user_session_count(&self, user_id: Snowflake) -> usize {
        self.inner
            .user_presence
            .get(&user_id)
            .map(|s| s.sessions.len())
            .unwrap_or(0)
    }

    /// Envia um frame pré-serializado a uma única sessão, removendo-a em caso de backpressure.
    pub fn send_to_session(&self, session_id: Snowflake, payload: Arc<str>) -> bool {
        let send_result = self
            .inner
            .sessions
            .get(&session_id)
            .map(|handle| handle.tx.try_send(payload));

        match send_result {
            Some(Ok(())) => true,
            Some(Err(err)) => {
                if matches!(err, TrySendError::Full(_)) {
                    tracing::warn!(
                        session_id = %session_id,
                        capacity = SESSION_CHANNEL_CAPACITY,
                        "evicting slow gateway session on direct send"
                    );
                }
                let _ = self.unregister_session(session_id);
                false
            }
            None => false,
        }
    }

    /// Atualiza explicitamente o status de presença de `user_id` (`Online`, `Idle`, `Dnd`, `Offline`).
    pub fn set_presence(&self, user_id: Snowflake, status: PresenceStatus) {
        let mut presence_entry = self.inner.user_presence.entry(user_id).or_default();
        presence_entry.status = status;
        for &sid in &presence_entry.sessions {
            if let Some(mut session) = self.inner.sessions.get_mut(&sid) {
                session.user.status = status;
            }
        }
    }

    /// Obtém o status de presença atual de `user_id` (`Offline` por padrão).
    pub fn get_presence(&self, user_id: Snowflake) -> PresenceStatus {
        self.inner
            .user_presence
            .get(&user_id)
            .map(|s| s.status)
            .unwrap_or(PresenceStatus::Offline)
    }

    /// Lista todos os `user_id`s cuja presença atual não é `Offline`.
    pub fn online_user_ids(&self) -> Vec<Snowflake> {
        let mut ids: Vec<Snowflake> = self
            .inner
            .user_presence
            .iter()
            .filter_map(|entry| {
                if entry.value().status != PresenceStatus::Offline {
                    Some(*entry.key())
                } else {
                    None
                }
            })
            .collect();
        ids.sort_unstable();
        ids
    }

    // =========================================================================
    // Fan-Out Zero-Copy (`Arc<str>`) & Replay Buffer (`Opcode 6 RESUME`)
    // =========================================================================

    fn publish_replay_event<T: Serialize>(
        &self,
        audience: ReplayAudience,
        event_name: &str,
        data: &T,
    ) -> (u64, Arc<str>) {
        let mut replay = self
            .inner
            .replay
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let seq = self.inner.seq.fetch_add(1, Ordering::AcqRel) + 1;
        let envelope = GatewayEnvelope {
            op: GatewayOpcode::Dispatch.as_u8(),
            d: Some(data),
            s: Some(seq),
            t: Some(event_name.to_string()),
        };
        let payload: Arc<str> = Arc::from(
            serde_json::to_string(&envelope).expect("gateway dispatch payload must serialize"),
        );

        if replay.events.len() >= REPLAY_BUFFER_CAPACITY {
            if let Some(evicted) = replay.events.pop_front() {
                replay.evicted_max_seq = replay.evicted_max_seq.max(evicted.seq);
            }
        }
        replay.events.push_back(ReplayEvent {
            seq,
            audience,
            payload: Arc::clone(&payload),
        });

        (seq, payload)
    }

    fn evict_failed_sessions(&self, event_name: &str, failed: Vec<(Snowflake, bool)>) {
        for (session_id, is_full) in failed {
            if is_full {
                tracing::warn!(
                    session_id = %session_id,
                    event = event_name,
                    capacity = SESSION_CHANNEL_CAPACITY,
                    "evicting slow consumer session (outbound mpsc buffer full)"
                );
            } else {
                tracing::debug!(
                    session_id = %session_id,
                    event = event_name,
                    "cleaning up closed session during gateway fan-out"
                );
            }
            let _ = self.unregister_session(session_id);
        }
    }

    /// Serializa o evento `Opcode 0 (DISPATCH)` **uma única vez** em `Arc<str>`, registra no
    /// replay buffer e realiza fan-out zero-copy apenas para sessões cujos usuários estão em `allowed_users`.
    ///
    /// Sessões com buffer esgotado (`Full`) ou fechado (`Closed`) são removidas imediatamente.
    pub fn dispatch_to_users<T: Serialize>(
        &self,
        allowed_users: &[Snowflake],
        event_name: &str,
        data: &T,
    ) -> u64 {
        let allowed_set: HashSet<Snowflake> = allowed_users.iter().copied().collect();
        let (seq, payload) = self.publish_replay_event(
            ReplayAudience::Users(allowed_set.clone()),
            event_name,
            data,
        );

        if allowed_set.is_empty() {
            return seq;
        }

        let mut target_sessions = Vec::new();
        for &user_id in &allowed_set {
            if let Some(presence) = self.inner.user_presence.get(&user_id) {
                target_sessions.extend(presence.sessions.iter().copied());
            }
        }

        let mut failed_sessions = Vec::new();
        for session_id in target_sessions {
            if let Some(handle) = self.inner.sessions.get(&session_id) {
                if let Err(err) = handle.tx.try_send(Arc::clone(&payload)) {
                    failed_sessions.push((session_id, matches!(err, TrySendError::Full(_))));
                }
            }
        }

        if !failed_sessions.is_empty() {
            self.evict_failed_sessions(event_name, failed_sessions);
        }

        seq
    }

    /// Realiza broadcast zero-copy (`Arc<str>`) de um evento `DISPATCH` para todas as sessões ativas.
    pub fn dispatch_to_all<T: Serialize>(&self, event_name: &str, data: &T) -> u64 {
        let (seq, payload) = self.publish_replay_event(ReplayAudience::All, event_name, data);

        let mut failed_sessions = Vec::new();
        for entry in self.inner.sessions.iter() {
            let session_id = *entry.key();
            if let Err(err) = entry.value().tx.try_send(Arc::clone(&payload)) {
                failed_sessions.push((session_id, matches!(err, TrySendError::Full(_))));
            }
        }

        if !failed_sessions.is_empty() {
            self.evict_failed_sessions(event_name, failed_sessions);
        }

        seq
    }

    /// Envia um evento `DISPATCH` zero-copy para todas as sessões ativas de um único `user_id`.
    pub fn dispatch_to_user<T: Serialize>(
        &self,
        user_id: Snowflake,
        event_name: &str,
        data: &T,
    ) -> u64 {
        self.dispatch_to_users(&[user_id], event_name, data)
    }

    /// Recupera todos os payloads `seq > last_seq` autorizados para `user_id` caso `last_seq`
    /// ainda esteja dentro da janela de `REPLAY_BUFFER_CAPACITY` (`512` eventos).
    ///
    /// Retorna `None` quando `last_seq` já expirou do buffer ou está no futuro (sessão não resumível).
    pub fn replay_since(&self, user_id: Snowflake, last_seq: u64) -> Option<Vec<Arc<str>>> {
        let replay = self
            .inner
            .replay
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let current_seq = self.inner.seq.load(Ordering::Acquire);
        if last_seq > current_seq || last_seq < replay.evicted_max_seq {
            return None;
        }

        if last_seq == current_seq {
            return Some(Vec::new());
        }

        let missed = replay
            .events
            .iter()
            .filter(|ev| ev.seq > last_seq && ev.audience.allows(user_id))
            .map(|ev| Arc::clone(&ev.payload))
            .collect();

        Some(missed)
    }

    // =========================================================================
    // Serviço Lock-Free de Read States (DashMap + Write-Behind Batching)
    // =========================================================================

    #[inline]
    fn register_user_channel_index(&self, user_id: Snowflake, channel_id: Snowflake) {
        self.inner
            .user_read_state_channels
            .entry(user_id)
            .or_default()
            .insert(channel_id);
    }

    /// Hidrata os Read States carregados do banco para `user_id` sem marcá-los como `dirty`.
    /// Preserva estados em memória mais recentes caso já existam alterações pendentes de flush.
    pub fn hydrate_user_read_states(&self, user_id: Snowflake, entries: Vec<ReadStateEntry>) {
        if entries.is_empty() {
            return;
        }

        let mut channel_ids = Vec::with_capacity(entries.len());
        for entry in entries {
            let channel_id = entry.channel_id;
            let key = (user_id, channel_id);
            channel_ids.push(channel_id);

            let is_dirty = self.inner.dirty_read_states.contains(&key);
            self.inner
                .read_states
                .entry(key)
                .and_modify(|existing| {
                    if !is_dirty && entry.last_message_id > existing.last_message_id {
                        *existing = entry.clone();
                    }
                })
                .or_insert(entry);
        }

        let mut index = self
            .inner
            .user_read_state_channels
            .entry(user_id)
            .or_default();
        index.extend(channel_ids);
    }

    /// Confirma leitura até `message_id` em `channel_id`, zerando `mention_count` e
    /// marcando `(user_id, channel_id)` como `dirty` para persistência assíncrona em lote.
    pub fn ack_message(
        &self,
        user_id: Snowflake,
        channel_id: Snowflake,
        message_id: Snowflake,
    ) -> ReadStateEntry {
        let key = (user_id, channel_id);
        let updated = {
            let entry = self
                .inner
                .read_states
                .entry(key)
                .and_modify(|state| {
                    if message_id > state.last_message_id {
                        state.last_message_id = message_id;
                    }
                    state.mention_count = 0;
                })
                .or_insert(ReadStateEntry {
                    channel_id,
                    last_message_id: message_id,
                    mention_count: 0,
                });
            entry.clone()
        };

        self.register_user_channel_index(user_id, channel_id);
        // Ordem write-behind: muta `read_states` ANTES de inserir em `dirty_read_states`.
        self.inner.dirty_read_states.insert(key);
        updated
    }

    /// Registra efeitos em memória do envio de uma mensagem em `channel_id`:
    /// - avança `last_message_id` (e zera `mention_count`) para `author_id`;
    /// - incrementa `mention_count` para usuários mencionados autorizados (`mentions_everyone_or_user`).
    pub fn record_channel_message(
        &self,
        recipients: &[Snowflake],
        author_id: Snowflake,
        channel_id: Snowflake,
        message_id: Snowflake,
        mentions_everyone_or_user: &[Snowflake],
    ) {
        // 1. Autor já leu a própria mensagem recém-enviada.
        let _ = self.ack_message(author_id, channel_id, message_id);

        if mentions_everyone_or_user.is_empty() {
            return;
        }

        let recipient_filter: Option<HashSet<Snowflake>> = if recipients.is_empty() {
            None
        } else {
            Some(recipients.iter().copied().collect())
        };

        let unique_mentions: HashSet<Snowflake> =
            mentions_everyone_or_user.iter().copied().collect();

        for mentioned_user_id in unique_mentions {
            if mentioned_user_id == author_id {
                continue;
            }
            if let Some(ref allowed) = recipient_filter {
                if !allowed.contains(&mentioned_user_id) {
                    continue;
                }
            }

            let key = (mentioned_user_id, channel_id);
            {
                self.inner
                    .read_states
                    .entry(key)
                    .and_modify(|state| {
                        state.mention_count = state.mention_count.saturating_add(1);
                    })
                    .or_insert(ReadStateEntry {
                        channel_id,
                        last_message_id: Snowflake::new(0),
                        mention_count: 1,
                    });
            }

            self.register_user_channel_index(mentioned_user_id, channel_id);
            self.inner.dirty_read_states.insert(key);
        }
    }

    /// Retorna todos os `ReadStateEntry` conhecidos em memória para `user_id` (para `READY`).
    pub fn user_read_states(&self, user_id: Snowflake) -> Vec<ReadStateEntry> {
        let Some(channels_ref) = self.inner.user_read_state_channels.get(&user_id) else {
            return Vec::new();
        };
        let mut channel_ids: Vec<Snowflake> = channels_ref.iter().copied().collect();
        drop(channels_ref);

        channel_ids.sort_unstable();
        let mut states = Vec::with_capacity(channel_ids.len());
        for channel_id in channel_ids {
            if let Some(entry) = self.inner.read_states.get(&(user_id, channel_id)) {
                states.push(entry.clone());
            }
        }
        states
    }

    /// Drena atomicamente os Read States marcados como `dirty` para gravação em lote no banco.
    pub fn drain_dirty_read_states(&self) -> Vec<(Snowflake, ReadStateEntry)> {
        let dirty_keys: Vec<(Snowflake, Snowflake)> = self
            .inner
            .dirty_read_states
            .iter()
            .map(|entry| *entry)
            .collect();

        let mut batch = Vec::with_capacity(dirty_keys.len());
        for key in dirty_keys {
            // Ordem write-behind inversa: remove flag `dirty` ANTES de ler o snapshot mais recente.
            if self.inner.dirty_read_states.remove(&key).is_some() {
                if let Some(state) = self.inner.read_states.get(&key) {
                    batch.push((key.0, state.clone()));
                }
            }
        }
        batch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcord_protocol::PresenceDispatch;

    fn sample_user(id: u64, name: &str) -> UserDto {
        UserDto {
            id: Snowflake::new(id),
            username: name.to_string(),
            display_name: name.to_uppercase(),
            avatar_color: "#5865F2".to_string(),
            status: PresenceStatus::Offline,
        }
    }

    #[tokio::test]
    async fn zero_copy_fanout_shares_single_arc_allocation() {
        let hub = GatewayHub::new();
        let u1 = sample_user(101, "alice");
        let u2 = sample_user(102, "bob");
        let u3 = sample_user(103, "mallory");

        let (mut rx_u1_tab1, _) = hub.register_session(Snowflake::new(1), u1.clone());
        let (mut rx_u1_tab2, _) = hub.register_session(Snowflake::new(2), u1.clone());
        let (mut rx_u2, _) = hub.register_session(Snowflake::new(3), u2.clone());
        let (mut rx_u3, _) = hub.register_session(Snowflake::new(4), u3.clone());

        let seq = hub.dispatch_to_users(
            &[u1.id, u2.id],
            "PRESENCE_UPDATE",
            &PresenceDispatch {
                user_id: u1.id,
                status: PresenceStatus::Online,
            },
        );
        assert_eq!(seq, 1);

        let frame_u1_a = rx_u1_tab1.recv().await.expect("u1 tab1 should receive");
        let frame_u1_b = rx_u1_tab2.recv().await.expect("u1 tab2 should receive");
        let frame_u2 = rx_u2.recv().await.expect("u2 should receive");

        // Garantia estrita de Zero-Copy: todas as sessões apontam para a MESMA alocação em heap!
        assert!(Arc::ptr_eq(&frame_u1_a, &frame_u1_b));
        assert!(Arc::ptr_eq(&frame_u1_a, &frame_u2));

        // Usuário não autorizado (`u3`) não recebe nada.
        assert!(rx_u3.try_recv().is_err());

        let parsed: GatewayEnvelope<PresenceDispatch> =
            serde_json::from_str(&frame_u1_a).expect("valid gateway JSON envelope");
        assert_eq!(parsed.op, GatewayOpcode::Dispatch.as_u8());
        assert_eq!(parsed.s, Some(1));
        assert_eq!(parsed.t.as_deref(), Some("PRESENCE_UPDATE"));
        assert_eq!(parsed.d.unwrap().user_id, u1.id);
    }

    #[tokio::test]
    async fn slow_consumer_is_isolated_and_evicted_on_buffer_overflow() {
        let hub = GatewayHub::new();
        let fast_user = sample_user(201, "fast");
        let slow_user = sample_user(202, "slow");

        let s_fast = Snowflake::new(10);
        let s_slow = Snowflake::new(20);

        let (mut rx_fast, _) = hub.register_session(s_fast, fast_user.clone());
        let (mut rx_slow, _) = hub.register_session(s_slow, slow_user.clone());

        // Preenche exatamente a capacidade de 256 mensagens do consumidor lento.
        for i in 0..SESSION_CHANNEL_CAPACITY {
            hub.dispatch_to_users(&[fast_user.id, slow_user.id], "PING_EVENT", &i);
            let _ = rx_fast.recv().await.expect("fast consumer keeps up");
        }
        assert!(hub.is_session_active(s_slow));
        assert_eq!(hub.get_presence(slow_user.id), PresenceStatus::Online);

        // A 257ª mensagem estoura o canal limitado de `s_slow` -> deve desconectá-lo sem afetar `s_fast`.
        hub.dispatch_to_users(&[fast_user.id, slow_user.id], "OVERFLOW_EVENT", &999u32);

        let fast_msg = rx_fast
            .recv()
            .await
            .expect("fast consumer unaffected by slow peer");
        assert!(fast_msg.contains("OVERFLOW_EVENT"));

        assert!(!hub.is_session_active(s_slow));
        assert_eq!(hub.get_presence(slow_user.id), PresenceStatus::Offline);

        // Após drenar os 256 frames já enfileirados, o canal de `s_slow` encontra-se encerrado (`None`).
        for _ in 0..SESSION_CHANNEL_CAPACITY {
            assert!(rx_slow.recv().await.is_some());
        }
        assert!(rx_slow.recv().await.is_none());
    }

    #[tokio::test]
    async fn multi_tab_presence_transitions_correctly() {
        let hub = GatewayHub::new();
        let user = sample_user(301, "multitab");
        let uid = user.id;

        assert_eq!(hub.get_presence(uid), PresenceStatus::Offline);
        assert!(hub.online_user_ids().is_empty());

        let (_rx1, became_online_1) = hub.register_session(Snowflake::new(100), user.clone());
        assert!(became_online_1);
        assert_eq!(hub.get_presence(uid), PresenceStatus::Online);
        assert_eq!(hub.online_user_ids(), vec![uid]);

        let (_rx2, became_online_2) = hub.register_session(Snowflake::new(101), user.clone());
        assert!(!became_online_2);
        assert_eq!(hub.user_session_count(uid), 2);

        hub.set_presence(uid, PresenceStatus::Dnd);
        assert_eq!(hub.get_presence(uid), PresenceStatus::Dnd);
        assert_eq!(hub.online_user_ids(), vec![uid]);

        // Fechar a aba 1 mantém o usuário online/DND pois a aba 2 segue ativa.
        let (_, went_offline_1) = hub
            .unregister_session(Snowflake::new(100))
            .expect("session 100 existed");
        assert!(!went_offline_1);
        assert_eq!(hub.get_presence(uid), PresenceStatus::Dnd);
        assert_eq!(hub.user_session_count(uid), 1);

        // Fechar a última aba transiciona para Offline.
        let (closed_user, went_offline_2) = hub
            .unregister_session(Snowflake::new(101))
            .expect("session 101 existed");
        assert!(went_offline_2);
        assert_eq!(closed_user.status, PresenceStatus::Offline);
        assert_eq!(hub.get_presence(uid), PresenceStatus::Offline);
        assert!(hub.online_user_ids().is_empty());
    }

    #[tokio::test]
    async fn lock_free_read_states_ack_mentions_and_dirty_batch_drain() {
        let hub = GatewayHub::new();
        let u1 = Snowflake::new(1);
        let u2 = Snowflake::new(2);
        let u3 = Snowflake::new(3);
        let ch = Snowflake::new(500);

        // Hidratação do banco não deve sujar o write-behind buffer.
        hub.hydrate_user_read_states(
            u1,
            vec![ReadStateEntry {
                channel_id: ch,
                last_message_id: Snowflake::new(1000),
                mention_count: 0,
            }],
        );
        assert!(hub.drain_dirty_read_states().is_empty());

        // u1 envia mensagem 1010 mencionando u2.
        hub.record_channel_message(&[u1, u2, u3], u1, ch, Snowflake::new(1010), &[u2]);
        // u3 envia mensagem 1020 mencionando u2 e a si mesmo (auto-menção deve ser ignorada).
        hub.record_channel_message(&[u1, u2, u3], u3, ch, Snowflake::new(1020), &[u2, u3]);

        let u1_states = hub.user_read_states(u1);
        assert_eq!(u1_states.len(), 1);
        assert_eq!(u1_states[0].last_message_id, Snowflake::new(1010));
        assert_eq!(u1_states[0].mention_count, 0);

        let u2_states = hub.user_read_states(u2);
        assert_eq!(u2_states.len(), 1);
        assert_eq!(u2_states[0].mention_count, 2);

        let u3_states = hub.user_read_states(u3);
        assert_eq!(u3_states.len(), 1);
        assert_eq!(u3_states[0].last_message_id, Snowflake::new(1020));
        assert_eq!(u3_states[0].mention_count, 0);

        // u2 clica no canal e confirma leitura de 1020 -> zera menções.
        let acked = hub.ack_message(u2, ch, Snowflake::new(1020));
        assert_eq!(acked.last_message_id, Snowflake::new(1020));
        assert_eq!(acked.mention_count, 0);

        // Drena o lote dirty para persistência SQLx.
        let dirty_batch = hub.drain_dirty_read_states();
        assert_eq!(dirty_batch.len(), 3);
        assert!(hub.drain_dirty_read_states().is_empty());
    }

    #[tokio::test]
    async fn resume_replay_buffer_filters_permissions_and_enforces_window() {
        let hub = GatewayHub::new();
        let u1 = Snowflake::new(42);
        let u2 = Snowflake::new(99);

        let (mut rx_u1, _) = hub.register_session(Snowflake::new(1), sample_user(42, "u1"));

        let s1 = hub.dispatch_to_all("GLOBAL_1", &"all");
        let s2 = hub.dispatch_to_user(u1, "DIRECT_U1", &"only_u1");
        let _s3 = hub.dispatch_to_user(u2, "SECRET_U2", &"only_u2");
        let s4 = hub.dispatch_to_users(&[u1, u2], "SHARED_4", &"both");

        assert_eq!((s1, s2, s4), (1, 2, 4));
        let live_s1 = rx_u1.recv().await.unwrap();
        let live_s2 = rx_u1.recv().await.unwrap();
        let _live_s4 = rx_u1.recv().await.unwrap();
        let _ = live_s1;

        // Se u1 desconectou após receber `s1` (last_seq = 1), deve receber apenas s2 e s4 (nunca s3!).
        let replayed = hub
            .replay_since(u1, 1)
            .expect("seq 1 is inside replay window");
        assert_eq!(replayed.len(), 2);
        assert!(Arc::ptr_eq(&replayed[0], &live_s2));
        assert!(replayed[0].contains("DIRECT_U1"));
        assert!(replayed[1].contains("SHARED_4"));

        // Estoura a janela de 512 eventos para invalidar cursores antigos.
        for idx in 0..REPLAY_BUFFER_CAPACITY {
            hub.dispatch_to_all("FILLER", &idx);
        }

        assert!(
            hub.replay_since(u1, 1).is_none(),
            "expired sequence must return None so server emits Opcode 9 INVALID_SESSION"
        );

        let latest = hub.current_seq();
        let recent_replay = hub
            .replay_since(u1, latest - 3)
            .expect("recent sequence within 512 window must succeed");
        assert_eq!(recent_replay.len(), 3);
    }
}
