use rustcord_permissions::{PermissionOverwrite, Permissions};
use rustcord_snowflake::Snowflake;
use serde::{Deserialize, Serialize};

/// Opcodes do Gateway em Tempo Real (compatível com a semântica do Discord).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum GatewayOpcode {
    Dispatch = 0,
    Heartbeat = 1,
    Identify = 2,
    PresenceUpdate = 3,
    VoiceStateUpdate = 4,
    Resume = 6,
    Reconnect = 7,
    InvalidSession = 9,
    Hello = 10,
    HeartbeatAck = 11,
    VoiceSignal = 12,
}

impl GatewayOpcode {
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayEnvelope<T = serde_json::Value> {
    pub op: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub s: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelloPayload {
    pub heartbeat_interval: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentifyPayload {
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumePayload {
    pub token: String,
    pub session_id: Snowflake,
    pub seq: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresenceStatus {
    Online,
    Idle,
    Dnd,
    Offline,
}

impl PresenceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Idle => "idle",
            Self::Dnd => "dnd",
            Self::Offline => "offline",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.to_ascii_lowercase().as_str() {
            "online" => Self::Online,
            "idle" => Self::Idle,
            "dnd" => Self::Dnd,
            _ => Self::Offline,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresenceUpdatePayload {
    pub status: PresenceStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresenceDispatch {
    pub user_id: Snowflake,
    pub status: PresenceStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserDto {
    pub id: Snowflake,
    pub username: String,
    pub display_name: String,
    pub avatar_color: String,
    pub status: PresenceStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserDto,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub display_name: Option<String>,
    pub password: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Category,
    Text,
    Voice,
    Dm,
}

impl ChannelKind {
    pub const fn to_i16(self) -> i16 {
        match self {
            Self::Category => 0,
            Self::Text => 1,
            Self::Voice => 2,
            Self::Dm => 3,
        }
    }

    pub const fn from_i16(v: i16) -> Self {
        match v {
            0 => Self::Category,
            2 => Self::Voice,
            3 => Self::Dm,
            _ => Self::Text,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelDto {
    pub id: Snowflake,
    pub guild_id: Snowflake,
    pub parent_id: Option<Snowflake>,
    pub kind: ChannelKind,
    pub name: String,
    pub topic: Option<String>,
    pub position: i32,
    pub overwrites: Vec<PermissionOverwrite>,
}

/// Canal privado de Mensagem Direta (1:1 DM) entre o usuário autenticado e `recipient`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmChannelDto {
    pub id: Snowflake,
    pub guild_id: Snowflake,
    pub recipient: UserDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message_id: Option<Snowflake>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenDmRequest {
    pub recipient_id: Snowflake,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleDto {
    pub id: Snowflake,
    pub guild_id: Snowflake,
    pub name: String,
    pub color: String,
    pub hoist: bool,
    pub position: i32,
    pub permissions: Permissions,
    /// Bits u64 serializados como String decimal para uso seguro com BigInt no frontend.
    pub permissions_bits: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuildMemberDto {
    pub user: UserDto,
    pub guild_id: Snowflake,
    pub nickname: Option<String>,
    pub role_ids: Vec<Snowflake>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceStateDto {
    pub user: UserDto,
    pub guild_id: Snowflake,
    pub channel_id: Snowflake,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub server_mute: bool,
    pub server_deaf: bool,
    pub speaking: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceStateUpdatePayload {
    pub guild_id: Snowflake,
    pub channel_id: Option<Snowflake>,
    #[serde(default)]
    pub self_mute: bool,
    #[serde(default)]
    pub self_deaf: bool,
    #[serde(default)]
    pub speaking: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceStateDispatch {
    pub guild_id: Snowflake,
    pub user_id: Snowflake,
    pub channel_id: Option<Snowflake>,
    pub voice_state: Option<VoiceStateDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceServerUpdateDispatch {
    pub token: String,
    pub guild_id: Snowflake,
    pub channel_id: Snowflake,
    pub endpoint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceSignalPayload {
    pub guild_id: Snowflake,
    pub channel_id: Snowflake,
    pub target_user_id: Option<Snowflake>,
    pub from_user_id: Option<Snowflake>,
    pub signal_type: String,
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuildDto {
    pub id: Snowflake,
    pub name: String,
    pub icon_initials: String,
    pub owner_id: Snowflake,
    pub channels: Vec<ChannelDto>,
    pub roles: Vec<RoleDto>,
    pub members: Vec<GuildMemberDto>,
    pub voice_states: Vec<VoiceStateDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateGuildRequest {
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateChannelRequest {
    pub name: String,
    pub kind: ChannelKind,
    pub parent_id: Option<Snowflake>,
    pub topic: Option<String>,
}

/// Anexo persistido e servido via `/uploads/:file_key`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentDto {
    pub id: Snowflake,
    pub filename: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub url: String,
    pub is_image: bool,
}

/// Entrada de upload de anexo enviada junto à criação de mensagem (Base64).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentUploadInput {
    pub filename: String,
    pub content_type: String,
    pub data_base64: String,
}

/// Grupo agregado de reações por emoji compatível com fan-out zero-copy (`Arc<str>`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactionGroupDto {
    pub emoji: String,
    pub count: u32,
    pub user_ids: Vec<Snowflake>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToggleReactionRequest {
    pub emoji: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageReactionsUpdateDispatch {
    pub message_id: Snowflake,
    pub channel_id: Snowflake,
    pub guild_id: Snowflake,
    pub reactions: Vec<ReactionGroupDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDto {
    pub id: Snowflake,
    pub channel_id: Snowflake,
    pub guild_id: Snowflake,
    pub author: UserDto,
    pub content: String,
    pub reply_to_id: Option<Snowflake>,
    pub timestamp_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edited_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    #[serde(default)]
    pub attachments: Vec<AttachmentDto>,
    #[serde(default)]
    pub reactions: Vec<ReactionGroupDto>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateMessageRequest {
    #[serde(default)]
    pub content: String,
    pub reply_to_id: Option<Snowflake>,
    pub nonce: Option<String>,
    #[serde(default)]
    pub attachments: Vec<AttachmentUploadInput>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EditMessageRequest {
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDeleteDispatch {
    pub id: Snowflake,
    pub channel_id: Snowflake,
    pub guild_id: Snowflake,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypingStartDispatch {
    pub channel_id: Snowflake,
    pub guild_id: Snowflake,
    pub user: UserDto,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadStateEntry {
    pub channel_id: Snowflake,
    pub last_message_id: Snowflake,
    pub mention_count: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AckMessageRequest {
    pub message_id: Snowflake,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadyPayload {
    pub session_id: Snowflake,
    pub user: UserDto,
    pub guilds: Vec<GuildDto>,
    #[serde(default)]
    pub dm_channels: Vec<DmChannelDto>,
    pub read_states: Vec<ReadStateEntry>,
    pub online_user_ids: Vec<Snowflake>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiErrorBody {
    pub code: u32,
    pub message: String,
}
