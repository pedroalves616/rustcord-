import type {
  AuthResponse,
  ChannelDto,
  CreateChannelRequest,
  CreateGuildRequest,
  CreateMessageRequest,
  DmChannelDto,
  EditMessageRequest,
  GuildDto,
  LoginRequest,
  MessageDto,
  MessageReactionsUpdateDispatch,
  ReadStateEntry,
  RegisterRequest,
  Snowflake,
  UserDto,
} from '../types';

const rawApiUrl = (import.meta.env.VITE_API_URL ?? 'http://127.0.0.1:4000').trim();
export const API_BASE_URL = rawApiUrl.replace(/\/+$/, '');

export const WS_GATEWAY_URL = (() => {
  const customWs = import.meta.env.VITE_WS_URL?.trim();
  if (customWs) return customWs;
  const wsOrigin = API_BASE_URL.replace(/^http:\/\//i, 'ws://').replace(
    /^https:\/\//i,
    'wss://'
  );
  return `${wsOrigin}/gateway/ws`;
})();

export const TOKEN_STORAGE_KEY = 'rustcord_token';

export class ApiClientError extends Error {
  public readonly status: number;
  public readonly code: number;

  constructor(message: string, status: number, code = 0) {
    super(message);
    this.name = 'ApiClientError';
    this.status = status;
    this.code = code;
  }
}

export function resolveMediaUrl(url: string): string {
  if (!url) return '';
  if (url.startsWith('/')) {
    return `${API_BASE_URL}${url}`;
  }
  return url;
}

export function getStoredToken(): string | null {
  try {
    return localStorage.getItem(TOKEN_STORAGE_KEY);
  } catch {
    return null;
  }
}

export function setStoredToken(token: string | null): void {
  try {
    if (token) {
      localStorage.setItem(TOKEN_STORAGE_KEY, token);
    } else {
      localStorage.removeItem(TOKEN_STORAGE_KEY);
    }
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

async function request<T>(
  path: string,
  options: RequestInit = {},
  tokenOverride?: string | null
): Promise<T> {
  const token = tokenOverride !== undefined ? tokenOverride : getStoredToken();
  const headers = new Headers(options.headers ?? undefined);

  if (options.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  if (token) {
    headers.set('Authorization', `Bearer ${token}`);
  }

  let response: Response;
  try {
    response = await fetch(`${API_BASE_URL}${path}`, {
      ...options,
      headers,
    });
  } catch {
    throw new ApiClientError(
      `Não foi possível conectar ao servidor Rustcord (${API_BASE_URL}). Verifique se o backend está rodando na porta 4000.`,
      0,
      0
    );
  }

  if (response.status === 204) {
    return undefined as T;
  }

  const text = await response.text();
  let parsed: unknown = null;
  if (text) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = null;
    }
  }

  if (!response.ok) {
    const errObj = parsed as { code?: number; message?: string; error?: string } | null;
    const message =
      errObj?.message ||
      errObj?.error ||
      `Erro HTTP ${response.status} (${response.statusText || 'Requisição recusada'})`;
    throw new ApiClientError(message, response.status, errObj?.code ?? response.status);
  }

  return parsed as T;
}

export const api = {
  register(payload: RegisterRequest): Promise<AuthResponse> {
    return request<AuthResponse>(
      '/api/v1/auth/register',
      {
        method: 'POST',
        body: JSON.stringify(payload),
      },
      null
    );
  },

  login(payload: LoginRequest): Promise<AuthResponse> {
    return request<AuthResponse>(
      '/api/v1/auth/login',
      {
        method: 'POST',
        body: JSON.stringify(payload),
      },
      null
    );
  },

  getMe(token?: string): Promise<UserDto> {
    return request<UserDto>('/api/v1/users/@me', { method: 'GET' }, token);
  },

  getGuilds(): Promise<GuildDto[]> {
    return request<GuildDto[]>('/api/v1/guilds', { method: 'GET' });
  },

  createGuild(payload: CreateGuildRequest): Promise<GuildDto> {
    return request<GuildDto>('/api/v1/guilds', {
      method: 'POST',
      body: JSON.stringify(payload),
    });
  },

  joinGuild(guildId: Snowflake): Promise<GuildDto> {
    return request<GuildDto>(`/api/v1/guilds/${encodeURIComponent(guildId)}/join`, {
      method: 'POST',
      body: JSON.stringify({}),
    });
  },

  createChannel(guildId: Snowflake, payload: CreateChannelRequest): Promise<ChannelDto> {
    return request<ChannelDto>(
      `/api/v1/guilds/${encodeURIComponent(guildId)}/channels`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      }
    );
  },

  getMessages(
    channelId: Snowflake,
    options?: { before?: Snowflake; limit?: number }
  ): Promise<MessageDto[]> {
    const params = new URLSearchParams();
    if (options?.before) {
      params.set('before', options.before);
    }
    params.set('limit', String(options?.limit ?? 50));
    const qs = params.toString();
    return request<MessageDto[]>(
      `/api/v1/channels/${encodeURIComponent(channelId)}/messages${qs ? `?${qs}` : ''}`,
      { method: 'GET' }
    );
  },

  sendMessage(channelId: Snowflake, payload: CreateMessageRequest): Promise<MessageDto> {
    return request<MessageDto>(
      `/api/v1/channels/${encodeURIComponent(channelId)}/messages`,
      {
        method: 'POST',
        body: JSON.stringify(payload),
      }
    );
  },

  deleteMessage(channelId: Snowflake, messageId: Snowflake): Promise<void> {
    return request<void>(
      `/api/v1/channels/${encodeURIComponent(channelId)}/messages/${encodeURIComponent(messageId)}`,
      { method: 'DELETE' }
    );
  },

  sendTyping(channelId: Snowflake): Promise<void> {
    return request<void>(
      `/api/v1/channels/${encodeURIComponent(channelId)}/typing`,
      {
        method: 'POST',
        body: JSON.stringify({}),
      }
    );
  },

  ackChannel(channelId: Snowflake, messageId: Snowflake): Promise<ReadStateEntry> {
    return request<ReadStateEntry>(
      `/api/v1/channels/${encodeURIComponent(channelId)}/ack`,
      {
        method: 'POST',
        body: JSON.stringify({ message_id: messageId }),
      }
    );
  },

  editMessage(
    channelId: Snowflake,
    messageId: Snowflake,
    payload: EditMessageRequest
  ): Promise<MessageDto> {
    return request<MessageDto>(
      `/api/v1/channels/${encodeURIComponent(channelId)}/messages/${encodeURIComponent(messageId)}`,
      {
        method: 'PATCH',
        body: JSON.stringify(payload),
      }
    );
  },

  toggleReaction(
    channelId: Snowflake,
    messageId: Snowflake,
    emoji: string
  ): Promise<MessageReactionsUpdateDispatch> {
    return request<MessageReactionsUpdateDispatch>(
      `/api/v1/channels/${encodeURIComponent(channelId)}/messages/${encodeURIComponent(messageId)}/reactions/toggle`,
      {
        method: 'POST',
        body: JSON.stringify({ emoji }),
      }
    );
  },

  listUsers(): Promise<UserDto[]> {
    return request<UserDto[]>('/api/v1/users', { method: 'GET' });
  },

  getDms(): Promise<DmChannelDto[]> {
    return request<DmChannelDto[]>('/api/v1/dms', { method: 'GET' });
  },

  openDm(recipientId: Snowflake): Promise<DmChannelDto> {
    return request<DmChannelDto>('/api/v1/dms', {
      method: 'POST',
      body: JSON.stringify({ recipient_id: recipientId }),
    });
  },
};
