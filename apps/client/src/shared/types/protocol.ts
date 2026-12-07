/**
 * Contratos TypeScript espelhados 1:1 de `crates/protocol/src/lib.rs`.
 * Regra Inegociável: Todos os Snowflakes de 64 bits são tratados como `string`!
 */
export type Snowflake = string;

export const GatewayOpcode = {
  Dispatch: 0,
  Heartbeat: 1,
  Identify: 2,
  PresenceUpdate: 3,
  VoiceStateUpdate: 4,
  Resume: 6,
  Reconnect: 7,
  InvalidSession: 9,
  Hello: 10,
  HeartbeatAck: 11,
  VoiceSignal: 12,
} as const;

export type GatewayOpcodeValue = (typeof GatewayOpcode)[keyof typeof GatewayOpcode];

export interface GatewayEnvelope<T = unknown> {
  op: number;
  d?: T;
  s?: number | null;
  t?: string | null;
}

export interface HelloPayload {
  heartbeat_interval: number;
}

export interface IdentifyPayload {
  token: string;
}

export interface ResumePayload {
  token: string;
  session_id: Snowflake;
  seq: number;
}

export type PresenceStatus = 'online' | 'idle' | 'dnd' | 'offline';

export interface PresenceUpdatePayload {
  status: PresenceStatus;
}

export interface PresenceDispatch {
  user_id: Snowflake;
  status: PresenceStatus;
}

export interface UserDto {
  id: Snowflake;
  username: string;
  display_name: string;
  avatar_color: string;
  status: PresenceStatus;
}

export interface AuthResponse {
  token: string;
  user: UserDto;
}

export interface RegisterRequest {
  username: string;
  display_name?: string;
  password: string;
}

export interface LoginRequest {
  username: string;
  password: string;
}

export type ChannelKind = 'category' | 'text' | 'voice' | 'dm';

export interface PermissionOverwrite {
  target_id: Snowflake;
  kind: 'Role' | 'Member';
  allow: unknown;
  deny: unknown;
}

export interface ChannelDto {
  id: Snowflake;
  guild_id: Snowflake;
  parent_id?: Snowflake | null;
  kind: ChannelKind;
  name: string;
  topic?: string | null;
  position: number;
  overwrites: PermissionOverwrite[];
}

export interface DmChannelDto {
  id: Snowflake;
  guild_id: Snowflake;
  recipient: UserDto;
  last_message_id?: Snowflake | null;
}

export interface OpenDmRequest {
  recipient_id: Snowflake;
}

export interface RoleDto {
  id: Snowflake;
  guild_id: Snowflake;
  name: string;
  color: string;
  hoist: boolean;
  position: number;
  permissions: unknown;
  permissions_bits: string;
}

export interface GuildMemberDto {
  user: UserDto;
  guild_id: Snowflake;
  nickname?: string | null;
  role_ids: Snowflake[];
}

export interface VoiceStateDto {
  user: UserDto;
  guild_id: Snowflake;
  channel_id: Snowflake;
  self_mute: boolean;
  self_deaf: boolean;
  server_mute: boolean;
  server_deaf: boolean;
  speaking: boolean;
}

export interface VoiceStateUpdatePayload {
  guild_id: Snowflake;
  channel_id: Snowflake | null;
  self_mute: boolean;
  self_deaf: boolean;
  speaking: boolean;
}

export interface VoiceStateDispatch {
  guild_id: Snowflake;
  user_id: Snowflake;
  channel_id?: Snowflake | null;
  voice_state?: VoiceStateDto | null;
}

export interface VoiceServerUpdateDispatch {
  token: string;
  guild_id: Snowflake;
  channel_id: Snowflake;
  endpoint: string;
}

export interface VoiceSignalPayload {
  guild_id: Snowflake;
  channel_id: Snowflake;
  target_user_id?: Snowflake | null;
  from_user_id?: Snowflake | null;
  signal_type: 'offer' | 'answer' | 'ice-candidate' | string;
  data: unknown;
}

export interface GuildDto {
  id: Snowflake;
  name: string;
  icon_initials: string;
  owner_id: Snowflake;
  channels: ChannelDto[];
  roles: RoleDto[];
  members: GuildMemberDto[];
  voice_states: VoiceStateDto[];
}

export interface CreateGuildRequest {
  name: string;
}

export interface CreateChannelRequest {
  name: string;
  kind: ChannelKind;
  parent_id?: Snowflake | null;
  topic?: string | null;
}

export interface AttachmentDto {
  id: Snowflake;
  filename: string;
  content_type: string;
  size_bytes: number;
  url: string;
  is_image: boolean;
}

export interface AttachmentUploadInput {
  filename: string;
  content_type: string;
  data_base64: string;
}

export interface ReactionGroupDto {
  emoji: string;
  count: number;
  user_ids: Snowflake[];
}

export interface ToggleReactionRequest {
  emoji: string;
}

export interface MessageReactionsUpdateDispatch {
  message_id: Snowflake;
  channel_id: Snowflake;
  guild_id: Snowflake;
  reactions: ReactionGroupDto[];
}

export interface MessageDto {
  id: Snowflake;
  channel_id: Snowflake;
  guild_id: Snowflake;
  author: UserDto;
  content: string;
  reply_to_id?: Snowflake | null;
  timestamp_ms: number;
  edited_at_ms?: number | null;
  nonce?: string | null;
  attachments: AttachmentDto[];
  reactions: ReactionGroupDto[];
}

export interface ClientMessage extends MessageDto {
  clientStatus?: 'sending' | 'sent' | 'failed';
  errorMessage?: string;
}

export interface CreateMessageRequest {
  content: string;
  reply_to_id?: Snowflake | null;
  nonce?: string | null;
  attachments?: AttachmentUploadInput[];
}

export interface EditMessageRequest {
  content: string;
}

export interface MessageDeleteDispatch {
  id: Snowflake;
  channel_id: Snowflake;
  guild_id: Snowflake;
}

export interface TypingStartDispatch {
  channel_id: Snowflake;
  guild_id: Snowflake;
  user: UserDto;
  timestamp_ms: number;
}

export interface ReadStateEntry {
  channel_id: Snowflake;
  last_message_id: Snowflake;
  mention_count: number;
}

export interface AckMessageRequest {
  message_id: Snowflake;
}

export interface ReadyPayload {
  session_id: Snowflake;
  user: UserDto;
  guilds: GuildDto[];
  dm_channels?: DmChannelDto[];
  read_states: ReadStateEntry[];
  online_user_ids: Snowflake[];
}

export interface ApiErrorBody {
  code: number;
  message: string;
}
