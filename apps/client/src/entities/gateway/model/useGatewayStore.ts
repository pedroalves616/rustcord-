import { create } from 'zustand';
import { api, ApiClientError, getStoredToken, setStoredToken } from '../../../shared/api';
import { compareSnowflakes, isChannelUnread } from '../../../shared/lib/snowflake';
import type {
  AttachmentUploadInput,
  ChannelDto,
  ClientMessage,
  CreateChannelRequest,
  DmChannelDto,
  GuildDto,
  GuildMemberDto,
  MessageDeleteDispatch,
  MessageDto,
  MessageReactionsUpdateDispatch,
  PresenceDispatch,
  PresenceStatus,
  ReadyPayload,
  ReadStateEntry,
  RoleDto,
  Snowflake,
  TypingStartDispatch,
  UserDto,
  VoiceServerUpdateDispatch,
  VoiceStateDispatch,
  VoiceStateDto,
} from '../../../shared/types';
import { gatewayClient } from '../lib/gatewayClient';
import { voiceEngine } from '../lib/voiceWebRtc';

export interface GuildSummary {
  id: Snowflake;
  name: string;
  icon_initials: string;
  owner_id: Snowflake;
  channelIds: Snowflake[];
}

export interface TypingEntry {
  user: UserDto;
  expiresAt: number;
}

export interface ActiveVoiceConnection {
  guildId: Snowflake;
  channelId: Snowflake;
  connectedAt: number;
  endpoint?: string;
  token?: string;
}

export type ConnectionState = 'connecting' | 'connected' | 'reconnecting' | 'closed';
export type MicMode = 'idle' | 'live' | 'fallback-ptt';

interface GatewayStoreState {
  // Auth
  token: string | null;
  bootstrapping: boolean;
  authLoading: boolean;
  authError: string | null;

  // Gateway Connection
  connectionState: ConnectionState;
  sessionId: Snowflake | null;
  lastSeq: number | null;
  latencyMs: number | null;

  // Normalized Entities
  currentUser: UserDto | null;
  users: Record<Snowflake, UserDto>;
  presences: Record<Snowflake, PresenceStatus>;
  guildOrder: Snowflake[];
  guilds: Record<Snowflake, GuildSummary>;
  channels: Record<Snowflake, ChannelDto>;
  rolesByGuild: Record<Snowflake, RoleDto[]>;
  membersByGuild: Record<Snowflake, GuildMemberDto[]>;
  messagesByChannel: Record<Snowflake, ClientMessage[]>;
  hasMoreMessages: Record<Snowflake, boolean>;
  loadingMessages: Record<Snowflake, boolean>;
  lastMessageIdByChannel: Record<Snowflake, Snowflake>;
  readStates: Record<Snowflake, ReadStateEntry>;
  voiceStatesByChannel: Record<Snowflake, VoiceStateDto[]>;
  typingByChannel: Record<Snowflake, Record<Snowflake, TypingEntry>>;

  // UI Navigation
  viewMode: 'guild' | 'dms';
  dmOrder: Snowflake[];
  dmChannels: Record<Snowflake, DmChannelDto>;
  selectedDmChannelId: Snowflake | null;
  directoryUsers: UserDto[];
  selectedGuildId: Snowflake | null;
  selectedChannelByGuild: Record<Snowflake, Snowflake>;
  selectedChannelId: Snowflake | null;
  showMemberList: boolean;
  replyingToByChannel: Record<Snowflake, ClientMessage | null>;

  // Voice & Audio Controls
  activeVoice: ActiveVoiceConnection | null;
  selfMute: boolean;
  selfDeaf: boolean;
  selfSpeaking: boolean;
  micMode: MicMode;
  micNotice: string | null;
  webrtcPeerCount: number;

  // Auth Actions
  bootstrapSession: () => Promise<void>;
  login: (username: string, password: string) => Promise<void>;
  register: (username: string, password: string, displayName?: string) => Promise<void>;
  quickDemoLogin: () => Promise<void>;
  logout: () => void;
  clearAuthError: () => void;

  // Navigation & UI Actions
  selectHomeDms: () => void;
  selectDmChannel: (dmChannelId: Snowflake) => void;
  fetchDirectoryUsers: () => Promise<void>;
  openDirectMessage: (recipientId: Snowflake) => Promise<void>;
  selectGuild: (guildId: Snowflake) => void;
  selectChannel: (channelId: Snowflake) => void;
  toggleMemberList: () => void;
  setReplyingTo: (channelId: Snowflake, message: ClientMessage | null) => void;
  setMyPresence: (status: PresenceStatus) => void;

  // Guild & Channel REST Actions
  createGuild: (name: string) => Promise<GuildDto>;
  joinGuildById: (guildId: Snowflake) => Promise<GuildDto>;
  createChannel: (guildId: Snowflake, req: CreateChannelRequest) => Promise<ChannelDto>;

  // Messaging & Read State Actions
  fetchChannelMessages: (channelId: Snowflake, before?: Snowflake) => Promise<void>;
  sendMessage: (channelId: Snowflake, content: string, replyToId?: Snowflake | null, attachments?: AttachmentUploadInput[]) => Promise<void>;
  editMessage: (channelId: Snowflake, messageId: Snowflake, content: string) => Promise<void>;
  toggleReaction: (channelId: Snowflake, messageId: Snowflake, emoji: string) => Promise<void>;
  retryMessage: (channelId: Snowflake, tempMessageId: Snowflake) => Promise<void>;
  discardFailedMessage: (channelId: Snowflake, tempMessageId: Snowflake) => void;
  deleteMessage: (channelId: Snowflake, messageId: Snowflake) => Promise<void>;
  triggerTyping: (channelId: Snowflake) => void;
  ackChannelRead: (channelId: Snowflake, messageId: Snowflake) => Promise<void>;
  pruneExpiredTyping: () => void;

  // Voice Actions
  joinVoice: (guildId: Snowflake, channelId: Snowflake) => Promise<void>;
  leaveVoice: () => void;
  toggleSelfMute: () => void;
  toggleSelfDeaf: () => void;
  setSyntheticSpeaking: (speaking: boolean) => void;

  // Internal Gateway Dispatch Handlers
  setConnectionMeta: (patch: {
    connectionState?: ConnectionState;
    sessionId?: Snowflake | null;
    lastSeq?: number | null;
    latencyMs?: number | null;
  }) => void;
  setVoiceRuntimeMeta: (patch: {
    activeVoice?: ActiveVoiceConnection | null;
    selfSpeaking?: boolean;
    micMode?: MicMode;
    micNotice?: string | null;
    webrtcPeerCount?: number;
  }) => void;
  handleReadyDispatch: (payload: ReadyPayload) => void;
  handleGuildUpsert: (guild: GuildDto, autoSelect?: boolean) => void;
  handleDmChannelUpsert: (dm: DmChannelDto, autoSelect?: boolean) => void;
  handleMessageUpdate: (message: MessageDto) => void;
  handleMessageReactionsUpdate: (payload: MessageReactionsUpdateDispatch) => void;
  handleChannelCreate: (channel: ChannelDto) => void;
  handleMemberJoin: (member: GuildMemberDto) => void;
  handleMessageCreate: (message: MessageDto) => void;
  handleMessageDelete: (payload: MessageDeleteDispatch) => void;
  handleTypingStart: (payload: TypingStartDispatch) => void;
  handlePresenceUpdate: (payload: PresenceDispatch) => void;
  handleVoiceStateUpdate: (payload: VoiceStateDispatch) => void;
  handleVoiceServerUpdate: (payload: VoiceServerUpdateDispatch) => void;
}

function generateNonce(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID();
  }
  return `${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

function sortChannels(list: ChannelDto[]): ChannelDto[] {
  return [...list].sort((a, b) => {
    if (a.position !== b.position) return a.position - b.position;
    return compareSnowflakes(a.id, b.id);
  });
}

function reconcileMessagesList(
  existing: ClientMessage[],
  incoming: MessageDto
): ClientMessage[] {
  const confirmed: ClientMessage = {
    ...incoming,
    clientStatus: 'sent',
    errorMessage: undefined,
  };

  let replaced = false;
  const next: ClientMessage[] = [];

  for (const item of existing) {
    if (item.id === incoming.id) {
      if (!replaced) {
        next.push(confirmed);
        replaced = true;
      }
      continue;
    }
    if (incoming.nonce && item.nonce && item.nonce === incoming.nonce) {
      if (!replaced) {
        next.push(confirmed);
        replaced = true;
      }
      continue;
    }
    next.push(item);
  }

  if (!replaced) {
    next.push(confirmed);
  }

  next.sort((a, b) => compareSnowflakes(a.id, b.id));
  return next;
}

const lastTypingSentByChannel: Record<Snowflake, number> = {};
const lastAckedByChannel: Record<Snowflake, Snowflake> = {};

export const useGatewayStore = create<GatewayStoreState>((set, get) => ({
  token: getStoredToken(),
  bootstrapping: Boolean(getStoredToken()),
  authLoading: false,
  authError: null,

  connectionState: 'closed',
  sessionId: null,
  lastSeq: null,
  latencyMs: null,

  currentUser: null,
  users: {},
  presences: {},
  guildOrder: [],
  guilds: {},
  channels: {},
  rolesByGuild: {},
  membersByGuild: {},
  messagesByChannel: {},
  hasMoreMessages: {},
  loadingMessages: {},
  lastMessageIdByChannel: {},
  readStates: {},
  voiceStatesByChannel: {},
  typingByChannel: {},

  selectedGuildId: null,
  selectedChannelByGuild: {},
  selectedChannelId: null,
  showMemberList: true,
  replyingToByChannel: {},

  viewMode: 'guild',
  dmOrder: [],
  dmChannels: {},
  selectedDmChannelId: null,
  directoryUsers: [],

  activeVoice: null,
  selfMute: false,
  selfDeaf: false,
  selfSpeaking: false,
  micMode: 'idle',
  micNotice: null,
  webrtcPeerCount: 0,

  clearAuthError: () => set({ authError: null }),

  bootstrapSession: async () => {
    const token = get().token;
    if (!token) {
      set({ bootstrapping: false });
      return;
    }

    set({ bootstrapping: true, authError: null });
    try {
      const me = await api.getMe(token);
      set((state) => ({
        currentUser: me,
        users: { ...state.users, [me.id]: me },
        presences: { ...state.presences, [me.id]: me.status },
        bootstrapping: false,
      }));

      gatewayClient.connect(token);

      // Carrega guilds via REST em paralelo para exibição instantânea
      try {
        const guilds = await api.getGuilds();
        for (const g of guilds) {
          get().handleGuildUpsert(g, false);
        }
        const st = get();
        if (!st.selectedGuildId && guilds.length > 0) {
          get().selectGuild(guilds[0].id);
        }
      } catch {
        // READY do Gateway suprirá as guilds caso a rota ainda esteja sincronizando
      }
    } catch (err) {
      if (err instanceof ApiClientError && (err.status === 401 || err.status === 403)) {
        setStoredToken(null);
        set({
          token: null,
          currentUser: null,
          bootstrapping: false,
        });
      } else {
        set({
          bootstrapping: false,
          authError: err instanceof Error ? err.message : 'Falha ao restaurar sessão.',
        });
        // Mesmo em oscilação momentânea, tenta conectar o WebSocket
        gatewayClient.connect(token);
      }
    }
  },

  login: async (username, password) => {
    set({ authLoading: true, authError: null });
    try {
      const res = await api.login({ username: username.trim(), password });
      setStoredToken(res.token);
      set((state) => ({
        token: res.token,
        currentUser: res.user,
        users: { ...state.users, [res.user.id]: res.user },
        presences: { ...state.presences, [res.user.id]: res.user.status },
        authLoading: false,
        bootstrapping: false,
      }));
      gatewayClient.connect(res.token);
    } catch (err) {
      set({
        authLoading: false,
        authError: err instanceof Error ? err.message : 'Falha ao autenticar.',
      });
      throw err;
    }
  },

  register: async (username, password, displayName) => {
    set({ authLoading: true, authError: null });
    try {
      const cleanDisplay = displayName?.trim();
      const res = await api.register({
        username: username.trim(),
        password,
        ...(cleanDisplay ? { display_name: cleanDisplay } : {}),
      });
      setStoredToken(res.token);
      set((state) => ({
        token: res.token,
        currentUser: res.user,
        users: { ...state.users, [res.user.id]: res.user },
        presences: { ...state.presences, [res.user.id]: res.user.status },
        authLoading: false,
        bootstrapping: false,
      }));
      gatewayClient.connect(res.token);
    } catch (err) {
      set({
        authLoading: false,
        authError: err instanceof Error ? err.message : 'Falha ao criar conta.',
      });
      throw err;
    }
  },

  quickDemoLogin: async () => {
    const suffix = Math.floor(1000 + Math.random() * 9000);
    const username = `ferris_${suffix}`;
    const displayName = `Ferris #${suffix}`;
    const password = `rustcord_demo_${suffix}`;
    await get().register(username, password, displayName);
  },

  logout: () => {
    voiceEngine.cleanupLocalMediaAndPeers(false);
    gatewayClient.disconnect();
    setStoredToken(null);
    set({
      token: null,
      bootstrapping: false,
      authLoading: false,
      authError: null,
      connectionState: 'closed',
      sessionId: null,
      lastSeq: null,
      latencyMs: null,
      currentUser: null,
      guildOrder: [],
      guilds: {},
      channels: {},
      rolesByGuild: {},
      membersByGuild: {},
      messagesByChannel: {},
      hasMoreMessages: {},
      loadingMessages: {},
      lastMessageIdByChannel: {},
      readStates: {},
      voiceStatesByChannel: {},
      typingByChannel: {},
      selectedGuildId: null,
      selectedChannelByGuild: {},
      selectedChannelId: null,
      replyingToByChannel: {},
      activeVoice: null,
      selfSpeaking: false,
      micMode: 'idle',
      micNotice: null,
      webrtcPeerCount: 0,
    });
  },

  selectGuild: (guildId) => {
    const state = get();
    const guild = state.guilds[guildId];
    if (!guild) return;

    const remembered = state.selectedChannelByGuild[guildId];
    let nextChannelId: Snowflake | null =
      remembered && state.channels[remembered]?.kind === 'text' ? remembered : null;

    if (!nextChannelId) {
      const firstText = guild.channelIds
        .map((cid) => state.channels[cid])
        .filter((c): c is ChannelDto => Boolean(c) && c.kind === 'text')[0];
      nextChannelId = firstText?.id ?? null;
    }

    set((prev) => ({
      viewMode: 'guild',
      selectedGuildId: guildId,
      selectedChannelId: nextChannelId,
      selectedChannelByGuild: nextChannelId
        ? { ...prev.selectedChannelByGuild, [guildId]: nextChannelId }
        : prev.selectedChannelByGuild,
    }));

    if (nextChannelId) {
      void get().fetchChannelMessages(nextChannelId);
    }
  },

  selectHomeDms: () => {
    const state = get();
    const firstDmId = state.dmOrder[0] ?? null;
    set({
      viewMode: 'dms',
      selectedDmChannelId: firstDmId,
      selectedChannelId: firstDmId,
    });
    if (firstDmId) {
      const msgs = state.messagesByChannel[firstDmId];
      if (!msgs) {
        void get().fetchChannelMessages(firstDmId);
      } else {
        const latestId = state.lastMessageIdByChannel[firstDmId];
        if (latestId) {
          void get().ackChannelRead(firstDmId, latestId);
        }
      }
    }
  },

  selectDmChannel: (dmChannelId) => {
    const state = get();
    const dm = state.dmChannels[dmChannelId];
    if (!dm) return;

    set({
      viewMode: 'dms',
      selectedDmChannelId: dmChannelId,
      selectedChannelId: dmChannelId,
    });

    const msgs = state.messagesByChannel[dmChannelId];
    if (!msgs) {
      void get().fetchChannelMessages(dmChannelId);
    } else {
      const latestId = state.lastMessageIdByChannel[dmChannelId];
      if (latestId) {
        void get().ackChannelRead(dmChannelId, latestId);
      }
    }
  },

  fetchDirectoryUsers: async () => {
    try {
      const users = await api.listUsers();
      set({ directoryUsers: users });
    } catch {
      // ignore
    }
  },

  openDirectMessage: async (recipientId) => {
    try {
      const dm = await api.openDm(recipientId);
      get().handleDmChannelUpsert(dm, true);
      get().selectDmChannel(dm.id);
    } catch {
      // ignore
    }
  },

  selectChannel: (channelId) => {
    const state = get();
    const channel = state.channels[channelId];
    if (!channel) return;

    if (channel.kind === 'voice') {
      void get().joinVoice(channel.guild_id, channel.id);
      return;
    }

    if (channel.kind !== 'text') return;

    set((prev) => ({
      selectedGuildId: channel.guild_id,
      selectedChannelId: channelId,
      selectedChannelByGuild: {
        ...prev.selectedChannelByGuild,
        [channel.guild_id]: channelId,
      },
    }));

    const existingMsgs = state.messagesByChannel[channelId];
    if (!existingMsgs) {
      void get().fetchChannelMessages(channelId);
    } else {
      const latestId = state.lastMessageIdByChannel[channelId];
      const readState = state.readStates[channelId];
      if (latestId && isChannelUnread(latestId, readState?.last_message_id)) {
        void get().ackChannelRead(channelId, latestId);
      }
    }
  },

  toggleMemberList: () => set((s) => ({ showMemberList: !s.showMemberList })),

  setReplyingTo: (channelId, message) =>
    set((s) => ({
      replyingToByChannel: {
        ...s.replyingToByChannel,
        [channelId]: message,
      },
    })),

  setMyPresence: (status) => {
    const me = get().currentUser;
    if (!me) return;
    set((s) => ({
      currentUser: s.currentUser ? { ...s.currentUser, status } : null,
      users: { ...s.users, [me.id]: { ...me, status } },
      presences: { ...s.presences, [me.id]: status },
    }));
    gatewayClient.sendPresenceUpdate(status);
  },

  createGuild: async (name) => {
    const guild = await api.createGuild({ name: name.trim() });
    get().handleGuildUpsert(guild, true);
    return guild;
  },

  joinGuildById: async (guildId) => {
    const guild = await api.joinGuild(guildId.trim());
    get().handleGuildUpsert(guild, true);
    return guild;
  },

  createChannel: async (guildId, req) => {
    const channel = await api.createChannel(guildId, req);
    get().handleChannelCreate(channel);
    if (channel.kind === 'text') {
      get().selectChannel(channel.id);
    }
    return channel;
  },

  fetchChannelMessages: async (channelId, before) => {
    if (get().loadingMessages[channelId]) return;

    set((s) => ({
      loadingMessages: { ...s.loadingMessages, [channelId]: true },
    }));

    try {
      const limit = 50;
      const fetched = await api.getMessages(channelId, { before, limit });

      set((state) => {
        const current = state.messagesByChannel[channelId] ?? [];
        const byId = new Map<Snowflake, ClientMessage>();

        for (const msg of current) {
          byId.set(msg.id, msg);
        }
        for (const msg of fetched) {
          byId.set(msg.id, { ...msg, clientStatus: 'sent' });
        }

        const merged = Array.from(byId.values()).sort((a, b) =>
          compareSnowflakes(a.id, b.id)
        );

        const realSnowflakes = merged.filter((m) => !m.id.startsWith('temp-'));
        const latestReal = realSnowflakes[realSnowflakes.length - 1];
        const prevLatest = state.lastMessageIdByChannel[channelId];
        const nextLatest =
          latestReal &&
          (!prevLatest || compareSnowflakes(latestReal.id, prevLatest) > 0)
            ? latestReal.id
            : prevLatest;

        const nextUsers = { ...state.users };
        for (const msg of fetched) {
          nextUsers[msg.author.id] = msg.author;
        }

        return {
          users: nextUsers,
          messagesByChannel: {
            ...state.messagesByChannel,
            [channelId]: merged,
          },
          hasMoreMessages: {
            ...state.hasMoreMessages,
            [channelId]: fetched.length >= limit,
          },
          lastMessageIdByChannel: nextLatest
            ? { ...state.lastMessageIdByChannel, [channelId]: nextLatest }
            : state.lastMessageIdByChannel,
          loadingMessages: { ...state.loadingMessages, [channelId]: false },
        };
      });

      const afterState = get();
      if (!before && afterState.selectedChannelId === channelId) {
        const latestId = afterState.lastMessageIdByChannel[channelId];
        if (latestId) {
          void get().ackChannelRead(channelId, latestId);
        }
      }
    } catch {
      set((s) => ({
        loadingMessages: { ...s.loadingMessages, [channelId]: false },
      }));
    }
  },

  sendMessage: async (channelId, content, replyToId, attachments) => {
    const trimmed = content.trim();
    if (!trimmed && (!attachments || attachments.length === 0)) return;

    const state = get();
    const me = state.currentUser;
    const channel = state.channels[channelId];
    if (!me || !channel) return;

    const nonce = generateNonce();
    const tempId = `temp-${nonce}`;
    const optimisticMsg: ClientMessage = {
      id: tempId,
      channel_id: channelId,
      guild_id: channel.guild_id,
      author: me,
      content: trimmed,
      reply_to_id: replyToId ?? null,
      timestamp_ms: Date.now(),
      nonce,
      clientStatus: 'sending',
      attachments: [],
      reactions: [],
    };

    set((prev) => ({
      messagesByChannel: {
        ...prev.messagesByChannel,
        [channelId]: [...(prev.messagesByChannel[channelId] ?? []), optimisticMsg],
      },
      replyingToByChannel: {
        ...prev.replyingToByChannel,
        [channelId]: null,
      },
    }));

    try {
      const confirmed = await api.sendMessage(channelId, {
        content: trimmed,
        reply_to_id: replyToId ?? null,
        nonce,
        attachments: attachments ?? [],
      });

      set((prev) => {
        const reconciled = reconcileMessagesList(
          prev.messagesByChannel[channelId] ?? [],
          confirmed
        );
        const prevLatest = prev.lastMessageIdByChannel[channelId];
        const nextLatest =
          !prevLatest || compareSnowflakes(confirmed.id, prevLatest) > 0
            ? confirmed.id
            : prevLatest;

        return {
          messagesByChannel: {
            ...prev.messagesByChannel,
            [channelId]: reconciled,
          },
          lastMessageIdByChannel: {
            ...prev.lastMessageIdByChannel,
            [channelId]: nextLatest,
          },
          readStates: {
            ...prev.readStates,
            [channelId]: {
              channel_id: channelId,
              last_message_id: confirmed.id,
              mention_count: 0,
            },
          },
        };
      });
    } catch (err) {
      const errMsg =
        err instanceof Error ? err.message : 'Falha ao enviar mensagem.';
      set((prev) => ({
        messagesByChannel: {
          ...prev.messagesByChannel,
          [channelId]: (prev.messagesByChannel[channelId] ?? []).map((m) =>
            m.id === tempId
              ? { ...m, clientStatus: 'failed', errorMessage: errMsg }
              : m
          ),
        },
      }));
    }
  },

  editMessage: async (channelId, messageId, content) => {
    try {
      const updated = await api.editMessage(channelId, messageId, { content });
      get().handleMessageUpdate(updated);
    } catch {
      // ignore
    }
  },

  toggleReaction: async (channelId, messageId, emoji) => {
    try {
      const res = await api.toggleReaction(channelId, messageId, emoji);
      get().handleMessageReactionsUpdate(res);
    } catch {
      // ignore
    }
  },

  retryMessage: async (channelId, tempMessageId) => {
    const list = get().messagesByChannel[channelId] ?? [];
    const target = list.find((m) => m.id === tempMessageId);
    if (!target) return;

    get().discardFailedMessage(channelId, tempMessageId);
    await get().sendMessage(channelId, target.content, target.reply_to_id);
  },

  discardFailedMessage: (channelId, tempMessageId) => {
    set((prev) => ({
      messagesByChannel: {
        ...prev.messagesByChannel,
        [channelId]: (prev.messagesByChannel[channelId] ?? []).filter(
          (m) => m.id !== tempMessageId
        ),
      },
    }));
  },

  deleteMessage: async (channelId, messageId) => {
    const previous = get().messagesByChannel[channelId] ?? [];
    set((s) => ({
      messagesByChannel: {
        ...s.messagesByChannel,
        [channelId]: previous.filter((m) => m.id !== messageId),
      },
    }));

    try {
      await api.deleteMessage(channelId, messageId);
    } catch {
      // Restaura caso o servidor recuse (ex: permissão insuficiente)
      set((s) => ({
        messagesByChannel: {
          ...s.messagesByChannel,
          [channelId]: previous,
        },
      }));
    }
  },

  triggerTyping: (channelId) => {
    const now = Date.now();
    const last = lastTypingSentByChannel[channelId] ?? 0;
    if (now - last < 4000) return;
    lastTypingSentByChannel[channelId] = now;
    void api.sendTyping(channelId).catch(() => undefined);
  },

  ackChannelRead: async (channelId, messageId) => {
    if (!messageId || messageId.startsWith('temp-')) return;
    const prevAck = lastAckedByChannel[channelId];
    if (prevAck && compareSnowflakes(messageId, prevAck) <= 0) {
      set((s) => ({
        readStates: {
          ...s.readStates,
          [channelId]: {
            channel_id: channelId,
            last_message_id: prevAck,
            mention_count: 0,
          },
        },
      }));
      return;
    }

    lastAckedByChannel[channelId] = messageId;
    set((s) => ({
      readStates: {
        ...s.readStates,
        [channelId]: {
          channel_id: channelId,
          last_message_id: messageId,
          mention_count: 0,
        },
      },
    }));

    try {
      const updated = await api.ackChannel(channelId, messageId);
      set((s) => ({
        readStates: {
          ...s.readStates,
          [channelId]: updated,
        },
      }));
    } catch {
      // Estado local permanece atualizado de forma otimista
    }
  },

  pruneExpiredTyping: () => {
    const now = Date.now();
    set((state) => {
      let mutated = false;
      const nextTyping: Record<Snowflake, Record<Snowflake, TypingEntry>> = {};

      for (const [cid, map] of Object.entries(state.typingByChannel)) {
        const filtered: Record<Snowflake, TypingEntry> = {};
        for (const [uid, entry] of Object.entries(map)) {
          if (entry.expiresAt > now) {
            filtered[uid] = entry;
          } else {
            mutated = true;
          }
        }
        if (Object.keys(filtered).length > 0) {
          nextTyping[cid] = filtered;
        }
      }

      return mutated ? { typingByChannel: nextTyping } : state;
    });
  },

  joinVoice: async (guildId, channelId) => {
    await voiceEngine.joinChannel(guildId, channelId);
  },

  leaveVoice: () => {
    voiceEngine.leaveChannel();
  },

  toggleSelfMute: () => {
    const nextMute = !get().selfMute;
    const nextDeaf = nextMute ? get().selfDeaf : false;
    set({
      selfMute: nextMute,
      selfDeaf: nextDeaf,
      ...(nextMute ? { selfSpeaking: false } : {}),
    });
    voiceEngine.syncMuteDeafState(nextMute, nextDeaf);
  },

  toggleSelfDeaf: () => {
    const nextDeaf = !get().selfDeaf;
    const nextMute = nextDeaf ? true : false;
    set({
      selfDeaf: nextDeaf,
      selfMute: nextMute,
      ...(nextDeaf ? { selfSpeaking: false } : {}),
    });
    voiceEngine.syncMuteDeafState(nextMute, nextDeaf);
  },

  setSyntheticSpeaking: (speaking) => {
    voiceEngine.setManualSpeaking(speaking);
  },

  setConnectionMeta: (patch) => set((state) => ({ ...state, ...patch })),

  setVoiceRuntimeMeta: (patch) => set((state) => ({ ...state, ...patch })),

  handleReadyDispatch: (payload) => {
    const onlineSet = new Set<Snowflake>(payload.online_user_ids);
    const nextUsers: Record<Snowflake, UserDto> = {
      [payload.user.id]: payload.user,
    };
    const nextPresences: Record<Snowflake, PresenceStatus> = {
      [payload.user.id]:
        payload.user.status === 'offline' ? 'online' : payload.user.status,
    };
    const nextGuildOrder: Snowflake[] = [];
    const nextGuilds: Record<Snowflake, GuildSummary> = {};
    const nextChannels: Record<Snowflake, ChannelDto> = {};
    const nextRolesByGuild: Record<Snowflake, RoleDto[]> = {};
    const nextMembersByGuild: Record<Snowflake, GuildMemberDto[]> = {};
    const nextVoiceStates: Record<Snowflake, VoiceStateDto[]> = {};
    const nextReadStates: Record<Snowflake, ReadStateEntry> = {};
    const nextDmChannels: Record<Snowflake, DmChannelDto> = {};
    const nextDmOrder: Snowflake[] = [];
    const nextLastMessageIds: Record<Snowflake, Snowflake> = {};

    for (const rs of payload.read_states) {
      nextReadStates[rs.channel_id] = rs;
      lastAckedByChannel[rs.channel_id] = rs.last_message_id;
    }

    if (payload.dm_channels) {
      for (const dm of payload.dm_channels) {
        nextDmOrder.push(dm.id);
        nextDmChannels[dm.id] = dm;
        nextUsers[dm.recipient.id] = dm.recipient;
        nextPresences[dm.recipient.id] = dm.recipient.status;
        nextChannels[dm.id] = {
          id: dm.id,
          guild_id: dm.guild_id,
          parent_id: null,
          kind: 'dm',
          name: dm.recipient.display_name || dm.recipient.username,
          topic: `@${dm.recipient.username}`,
          position: 0,
          overwrites: [],
        };
        if (dm.last_message_id) {
          nextLastMessageIds[dm.id] = dm.last_message_id;
        }
      }
    }

    for (const g of payload.guilds) {
      nextGuildOrder.push(g.id);
      const orderedChannels = sortChannels(g.channels);
      for (const ch of orderedChannels) {
        nextChannels[ch.id] = ch;
      }
      nextGuilds[g.id] = {
        id: g.id,
        name: g.name,
        icon_initials: g.icon_initials,
        owner_id: g.owner_id,
        channelIds: orderedChannels.map((c) => c.id),
      };
      nextRolesByGuild[g.id] = [...g.roles].sort((a, b) => b.position - a.position);
      nextMembersByGuild[g.id] = g.members;

      for (const m of g.members) {
        nextUsers[m.user.id] = m.user;
        if (onlineSet.has(m.user.id)) {
          nextPresences[m.user.id] =
            m.user.status === 'offline' ? 'online' : m.user.status;
        } else {
          nextPresences[m.user.id] = m.user.status;
        }
      }

      for (const vs of g.voice_states) {
        nextUsers[vs.user.id] = vs.user;
        const list = nextVoiceStates[vs.channel_id] ?? [];
        list.push(vs);
        nextVoiceStates[vs.channel_id] = list;
      }
    }

    for (const onlineId of payload.online_user_ids) {
      if (!nextPresences[onlineId] || nextPresences[onlineId] === 'offline') {
        nextPresences[onlineId] = 'online';
      }
    }

    const prevState = get();
    const validPrevGuild =
      prevState.selectedGuildId && nextGuilds[prevState.selectedGuildId]
        ? prevState.selectedGuildId
        : nextGuildOrder[0] ?? null;

    let selectedChannelId: Snowflake | null = null;
    if (validPrevGuild) {
      const prevChan = prevState.selectedChannelId;
      if (
        prevChan &&
        nextChannels[prevChan]?.guild_id === validPrevGuild &&
        nextChannels[prevChan]?.kind === 'text'
      ) {
        selectedChannelId = prevChan;
      } else {
        const firstText = nextGuilds[validPrevGuild].channelIds
          .map((cid) => nextChannels[cid])
          .find((c) => c && c.kind === 'text');
        selectedChannelId = firstText?.id ?? null;
      }
    }

    set({
      bootstrapping: false,
      connectionState: 'connected',
      sessionId: payload.session_id,
      currentUser: payload.user,
      users: { ...prevState.users, ...nextUsers },
      presences: nextPresences,
      guildOrder: nextGuildOrder,
      guilds: nextGuilds,
      channels: nextChannels,
      dmOrder: nextDmOrder,
      dmChannels: nextDmChannels,
      rolesByGuild: nextRolesByGuild,
      membersByGuild: nextMembersByGuild,
      voiceStatesByChannel: nextVoiceStates,
      lastMessageIdByChannel: {
        ...prevState.lastMessageIdByChannel,
        ...nextLastMessageIds,
      },
      readStates: { ...prevState.readStates, ...nextReadStates },
      selectedGuildId: validPrevGuild,
      selectedChannelId,
      selectedChannelByGuild:
        validPrevGuild && selectedChannelId
          ? {
              ...prevState.selectedChannelByGuild,
              [validPrevGuild]: selectedChannelId,
            }
          : prevState.selectedChannelByGuild,
    });

    if (selectedChannelId) {
      void get().fetchChannelMessages(selectedChannelId);
    }

    // Se havia sala de voz ativa antes de reconectar, re-anuncia estado
    const activeVoice = get().activeVoice;
    if (activeVoice) {
      gatewayClient.sendVoiceState({
        guild_id: activeVoice.guildId,
        channel_id: activeVoice.channelId,
        self_mute: get().selfMute,
        self_deaf: get().selfDeaf,
        speaking: get().selfSpeaking,
      });
      voiceEngine.syncPeersWithRoom();
    }
  },

  handleDmChannelUpsert: (dm, autoSelect = false) => {
    set((state) => {
      const exists = state.dmOrder.includes(dm.id);
      const nextOrder = exists ? state.dmOrder : [dm.id, ...state.dmOrder];
      const syntheticChannel: ChannelDto = {
        id: dm.id,
        guild_id: dm.guild_id,
        parent_id: null,
        kind: 'dm',
        name: dm.recipient.display_name || dm.recipient.username,
        topic: `@${dm.recipient.username}`,
        position: 0,
        overwrites: [],
      };

      const nextLastMsg = dm.last_message_id
        ? { ...state.lastMessageIdByChannel, [dm.id]: dm.last_message_id }
        : state.lastMessageIdByChannel;

      return {
        dmOrder: nextOrder,
        dmChannels: { ...state.dmChannels, [dm.id]: dm },
        channels: { ...state.channels, [dm.id]: syntheticChannel },
        users: { ...state.users, [dm.recipient.id]: dm.recipient },
        presences: { ...state.presences, [dm.recipient.id]: dm.recipient.status },
        lastMessageIdByChannel: nextLastMsg,
      };
    });

    if (autoSelect) {
      get().selectDmChannel(dm.id);
    }
  },

  handleMessageUpdate: (message) => {
    set((state) => {
      const list = state.messagesByChannel[message.channel_id] ?? [];
      const updated = list.map((m) =>
        m.id === message.id ? { ...m, ...message, clientStatus: 'sent' as const } : m
      );
      return {
        messagesByChannel: {
          ...state.messagesByChannel,
          [message.channel_id]: updated,
        },
      };
    });
  },

  handleMessageReactionsUpdate: (payload) => {
    set((state) => {
      const list = state.messagesByChannel[payload.channel_id] ?? [];
      const updated = list.map((m) =>
        m.id === payload.message_id ? { ...m, reactions: payload.reactions } : m
      );
      return {
        messagesByChannel: {
          ...state.messagesByChannel,
          [payload.channel_id]: updated,
        },
      };
    });
  },

  handleGuildUpsert: (guild, autoSelect = false) => {
    set((state) => {
      const orderedChannels = sortChannels(guild.channels);
      const nextChannels = { ...state.channels };
      for (const ch of orderedChannels) {
        nextChannels[ch.id] = ch;
      }

      const nextUsers = { ...state.users };
      const nextPresences = { ...state.presences };
      for (const m of guild.members) {
        nextUsers[m.user.id] = m.user;
        if (!nextPresences[m.user.id]) {
          nextPresences[m.user.id] = m.user.status;
        }
      }

      // Atualiza voice_states dos canais desta guild
      const nextVoiceStates = { ...state.voiceStatesByChannel };
      for (const ch of orderedChannels) {
        if (ch.kind === 'voice') {
          nextVoiceStates[ch.id] = [];
        }
      }
      for (const vs of guild.voice_states) {
        nextUsers[vs.user.id] = vs.user;
        nextVoiceStates[vs.channel_id] = [
          ...(nextVoiceStates[vs.channel_id] ?? []),
          vs,
        ];
      }

      const existsInOrder = state.guildOrder.includes(guild.id);
      const nextOrder = existsInOrder
        ? state.guildOrder
        : [...state.guildOrder, guild.id];

      return {
        guildOrder: nextOrder,
        guilds: {
          ...state.guilds,
          [guild.id]: {
            id: guild.id,
            name: guild.name,
            icon_initials: guild.icon_initials,
            owner_id: guild.owner_id,
            channelIds: orderedChannels.map((c) => c.id),
          },
        },
        channels: nextChannels,
        rolesByGuild: {
          ...state.rolesByGuild,
          [guild.id]: [...guild.roles].sort((a, b) => b.position - a.position),
        },
        membersByGuild: {
          ...state.membersByGuild,
          [guild.id]: guild.members,
        },
        users: nextUsers,
        presences: nextPresences,
        voiceStatesByChannel: nextVoiceStates,
      };
    });

    if (autoSelect || !get().selectedGuildId) {
      get().selectGuild(guild.id);
    }
  },

  handleChannelCreate: (channel) => {
    set((state) => {
      const nextChannels = { ...state.channels, [channel.id]: channel };
      const guild = state.guilds[channel.guild_id];
      if (!guild) {
        return { channels: nextChannels };
      }

      const allGuildChannels = Array.from(
        new Set([...guild.channelIds, channel.id])
      )
        .map((cid) => nextChannels[cid])
        .filter((c): c is ChannelDto => Boolean(c));

      const sortedIds = sortChannels(allGuildChannels).map((c) => c.id);

      return {
        channels: nextChannels,
        guilds: {
          ...state.guilds,
          [guild.id]: {
            ...guild,
            channelIds: sortedIds,
          },
        },
      };
    });
  },

  handleMemberJoin: (member) => {
    set((state) => {
      const existing = state.membersByGuild[member.guild_id] ?? [];
      const filtered = existing.filter((m) => m.user.id !== member.user.id);
      return {
        users: { ...state.users, [member.user.id]: member.user },
        presences: {
          ...state.presences,
          [member.user.id]:
            state.presences[member.user.id] ?? member.user.status ?? 'online',
        },
        membersByGuild: {
          ...state.membersByGuild,
          [member.guild_id]: [...filtered, member],
        },
      };
    });
  },

  handleMessageCreate: (message) => {
    const state = get();
    const isCurrentChannel = state.selectedChannelId === message.channel_id;
    const isMe = state.currentUser?.id === message.author.id;
    const myUsername = state.currentUser?.username?.toLowerCase();
    const mentionsMe =
      !isMe &&
      Boolean(
        (myUsername && message.content.toLowerCase().includes(`@${myUsername}`)) ||
          message.content.includes('@everyone')
      );

    // Se for DM, atualiza dmOrder para trazer o canal para o topo
    let nextDmOrder = state.dmOrder;
    if (state.dmChannels[message.channel_id]) {
      const filtered = state.dmOrder.filter((id) => id !== message.channel_id);
      nextDmOrder = [message.channel_id, ...filtered];
    }

    set((prev) => {
      const updatedList = reconcileMessagesList(
        prev.messagesByChannel[message.channel_id] ?? [],
        message
      );

      const prevLatest = prev.lastMessageIdByChannel[message.channel_id];
      const nextLatest =
        !prevLatest || compareSnowflakes(message.id, prevLatest) > 0
          ? message.id
          : prevLatest;

      // Limpa indicador de digitação do autor da mensagem
      const chanTyping = { ...(prev.typingByChannel[message.channel_id] ?? {}) };
      delete chanTyping[message.author.id];

      const prevRead = prev.readStates[message.channel_id];
      let nextReadStates = prev.readStates;

      if (isMe || isCurrentChannel) {
        nextReadStates = {
          ...prev.readStates,
          [message.channel_id]: {
            channel_id: message.channel_id,
            last_message_id: message.id,
            mention_count: 0,
          },
        };
      } else if (mentionsMe) {
        nextReadStates = {
          ...prev.readStates,
          [message.channel_id]: {
            channel_id: message.channel_id,
            last_message_id: prevRead?.last_message_id ?? '0',
            mention_count: (prevRead?.mention_count ?? 0) + 1,
          },
        };
      }

      return {
        users: { ...prev.users, [message.author.id]: message.author },
        messagesByChannel: {
          ...prev.messagesByChannel,
          [message.channel_id]: updatedList,
        },
        lastMessageIdByChannel: {
          ...prev.lastMessageIdByChannel,
          [message.channel_id]: nextLatest,
        },
        typingByChannel: {
          ...prev.typingByChannel,
          [message.channel_id]: chanTyping,
        },
        readStates: nextReadStates,
        dmOrder: nextDmOrder,
      };
    });

    if (isCurrentChannel && !isMe) {
      void get().ackChannelRead(message.channel_id, message.id);
    }
  },

  handleMessageDelete: (payload) => {
    set((state) => ({
      messagesByChannel: {
        ...state.messagesByChannel,
        [payload.channel_id]: (
          state.messagesByChannel[payload.channel_id] ?? []
        ).filter((m) => m.id !== payload.id),
      },
    }));
  },

  handleTypingStart: (payload) => {
    if (payload.user.id === get().currentUser?.id) return;
    set((state) => ({
      users: { ...state.users, [payload.user.id]: payload.user },
      typingByChannel: {
        ...state.typingByChannel,
        [payload.channel_id]: {
          ...(state.typingByChannel[payload.channel_id] ?? {}),
          [payload.user.id]: {
            user: payload.user,
            expiresAt: Date.now() + 7500,
          },
        },
      },
    }));
  },

  handlePresenceUpdate: (payload) => {
    set((state) => {
      const existingUser = state.users[payload.user_id];
      const nextDmChannels = { ...state.dmChannels };
      for (const [dmId, dm] of Object.entries(nextDmChannels)) {
        if (dm.recipient.id === payload.user_id) {
          nextDmChannels[dmId] = {
            ...dm,
            recipient: { ...dm.recipient, status: payload.status },
          };
        }
      }

      return {
        presences: {
          ...state.presences,
          [payload.user_id]: payload.status,
        },
        users: existingUser
          ? {
              ...state.users,
              [payload.user_id]: { ...existingUser, status: payload.status },
            }
          : state.users,
        currentUser:
          state.currentUser?.id === payload.user_id
            ? { ...state.currentUser, status: payload.status }
            : state.currentUser,
        dmChannels: nextDmChannels,
      };
    });
  },

  handleVoiceStateUpdate: (payload) => {
    set((state) => {
      const nextVoiceStates: Record<Snowflake, VoiceStateDto[]> = {};

      // Remove o usuário de qualquer canal anterior (na mesma guild ou em outra)
      for (const [cid, list] of Object.entries(state.voiceStatesByChannel)) {
        nextVoiceStates[cid] = list.filter(
          (vs) => vs.user.id !== payload.user_id
        );
      }

      if (payload.channel_id && payload.voice_state) {
        const targetList = nextVoiceStates[payload.channel_id] ?? [];
        nextVoiceStates[payload.channel_id] = [
          ...targetList,
          payload.voice_state,
        ];
      }

      return {
        voiceStatesByChannel: nextVoiceStates,
        users: payload.voice_state
          ? {
              ...state.users,
              [payload.voice_state.user.id]: payload.voice_state.user,
            }
          : state.users,
      };
    });

    voiceEngine.handleRemoteVoiceState(payload);
  },

  handleVoiceServerUpdate: (payload) => {
    set((state) => ({
      activeVoice:
        state.activeVoice && state.activeVoice.channelId === payload.channel_id
          ? {
              ...state.activeVoice,
              endpoint: payload.endpoint,
              token: payload.token,
            }
          : state.activeVoice,
    }));
  },
}));
