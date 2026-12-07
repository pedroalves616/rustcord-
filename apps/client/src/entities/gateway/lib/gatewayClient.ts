import { WS_GATEWAY_URL } from '../../../shared/api';
import { useGatewayStore } from '../model/useGatewayStore';
import {
  GatewayOpcode,
  type ChannelDto,
  type DmChannelDto,
  type GatewayEnvelope,
  type GuildDto,
  type GuildMemberDto,
  type HelloPayload,
  type MessageDeleteDispatch,
  type MessageDto,
  type MessageReactionsUpdateDispatch,
  type PresenceDispatch,
  type PresenceStatus,
  type ReadyPayload,
  type Snowflake,
  type TypingStartDispatch,
  type VoiceServerUpdateDispatch,
  type VoiceSignalPayload,
  type VoiceStateDispatch,
  type VoiceStateUpdatePayload,
} from '../../../shared/types';
import { voiceEngine } from './voiceWebRtc';

class RustcordGatewayClient {
  private ws: WebSocket | null = null;
  private token: string | null = null;
  private heartbeatTimer: number | null = null;
  private reconnectTimer: number | null = null;
  private reconnectAttempt = 0;
  private intentionalClose = false;
  private lastHeartbeatSentAt = 0;
  private seq: number | null = null;

  public connect(token: string): void {
    if (
      this.ws &&
      this.token === token &&
      (this.ws.readyState === WebSocket.OPEN ||
        this.ws.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }

    this.cleanupSocketOnly();
    this.token = token;
    this.intentionalClose = false;

    const store = useGatewayStore.getState();
    store.setConnectionMeta({
      connectionState: this.reconnectAttempt > 0 ? 'reconnecting' : 'connecting',
    });

    try {
      const socket = new WebSocket(WS_GATEWAY_URL);
      this.ws = socket;

      socket.onopen = () => {
        this.reconnectAttempt = 0;
      };

      socket.onmessage = (event) => {
        if (typeof event.data !== 'string') return;
        this.handleRawEnvelope(event.data);
      };

      socket.onerror = () => {
        // onclose tratará o backoff exponencial
      };

      socket.onclose = () => {
        this.stopHeartbeat();
        this.ws = null;

        if (this.intentionalClose || !this.token) {
          useGatewayStore.getState().setConnectionMeta({
            connectionState: 'closed',
          });
          return;
        }

        useGatewayStore.getState().setConnectionMeta({
          connectionState: 'reconnecting',
        });
        this.scheduleReconnect();
      };
    } catch {
      this.scheduleReconnect();
    }
  }

  public disconnect(): void {
    this.intentionalClose = true;
    this.token = null;
    this.seq = null;
    this.reconnectAttempt = 0;

    if (this.reconnectTimer !== null) {
      window.clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }

    this.cleanupSocketOnly();
  }

  public send<T>(op: number, d: T): boolean {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) {
      return false;
    }
    const envelope: GatewayEnvelope<T> = { op, d };
    try {
      this.ws.send(JSON.stringify(envelope));
      return true;
    } catch {
      return false;
    }
  }

  public sendPresenceUpdate(status: PresenceStatus): void {
    this.send(GatewayOpcode.PresenceUpdate, { status });
  }

  public sendVoiceState(payload: VoiceStateUpdatePayload): void {
    this.send(GatewayOpcode.VoiceStateUpdate, payload);
  }

  public sendVoiceSignal(payload: VoiceSignalPayload): void {
    this.send(GatewayOpcode.VoiceSignal, payload);
  }

  private cleanupSocketOnly(): void {
    this.stopHeartbeat();
    if (this.ws) {
      this.ws.onopen = null;
      this.ws.onmessage = null;
      this.ws.onerror = null;
      this.ws.onclose = null;
      try {
        this.ws.close();
      } catch {
        // Ignora erro ao encerrar socket antigo
      }
      this.ws = null;
    }
  }

  private stopHeartbeat(): void {
    if (this.heartbeatTimer !== null) {
      window.clearInterval(this.heartbeatTimer);
      this.heartbeatTimer = null;
    }
  }

  private startHeartbeat(intervalMs: number): void {
    this.stopHeartbeat();
    const safeInterval = Math.max(5000, intervalMs || 41250);

    // Envia primeiro pulso após pequeno jitter para medir RTT logo na abertura
    window.setTimeout(() => {
      this.sendHeartbeatPulse();
    }, 600);

    this.heartbeatTimer = window.setInterval(() => {
      this.sendHeartbeatPulse();
    }, safeInterval);
  }

  private sendHeartbeatPulse(): void {
    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) return;
    this.lastHeartbeatSentAt = performance.now();
    this.send(GatewayOpcode.Heartbeat, this.seq);
  }

  private scheduleReconnect(): void {
    if (this.reconnectTimer !== null || this.intentionalClose || !this.token) {
      return;
    }
    const baseDelay = Math.min(1000 * Math.pow(1.8, this.reconnectAttempt), 10000);
    const jitter = Math.floor(Math.random() * 400);
    this.reconnectAttempt += 1;

    this.reconnectTimer = window.setTimeout(() => {
      this.reconnectTimer = null;
      if (this.token && !this.intentionalClose) {
        this.connect(this.token);
      }
    }, baseDelay + jitter);
  }

  private handleRawEnvelope(raw: string): void {
    let env: GatewayEnvelope;
    try {
      env = JSON.parse(raw) as GatewayEnvelope;
    } catch {
      return;
    }

    if (typeof env.s === 'number') {
      this.seq = env.s;
      useGatewayStore.getState().setConnectionMeta({ lastSeq: env.s });
    }

    switch (env.op) {
      case GatewayOpcode.Hello: {
        const hello = env.d as HelloPayload | undefined;
        this.startHeartbeat(hello?.heartbeat_interval ?? 41250);
        this.authenticateOrResume();
        break;
      }

      case GatewayOpcode.HeartbeatAck: {
        if (this.lastHeartbeatSentAt > 0) {
          const rtt = Math.max(
            1,
            Math.round(performance.now() - this.lastHeartbeatSentAt)
          );
          useGatewayStore.getState().setConnectionMeta({ latencyMs: rtt });
        }
        break;
      }

      case GatewayOpcode.Heartbeat: {
        this.sendHeartbeatPulse();
        break;
      }

      case GatewayOpcode.Reconnect: {
        this.cleanupSocketOnly();
        this.scheduleReconnect();
        break;
      }

      case GatewayOpcode.InvalidSession: {
        this.seq = null;
        useGatewayStore.getState().setConnectionMeta({
          sessionId: null,
          lastSeq: null,
        });
        if (this.token) {
          window.setTimeout(() => {
            if (this.token) {
              this.send(GatewayOpcode.Identify, { token: this.token });
            }
          }, 300);
        }
        break;
      }

      case GatewayOpcode.VoiceSignal: {
        if (env.d) {
          void voiceEngine.handleIncomingSignal(env.d as VoiceSignalPayload);
        }
        break;
      }

      case GatewayOpcode.Dispatch: {
        this.handleDispatch(env.t ?? '', env.d);
        break;
      }

      default:
        break;
    }
  }

  private authenticateOrResume(): void {
    if (!this.token) return;
    const state = useGatewayStore.getState();
    const existingSession: Snowflake | null = state.sessionId;

    if (existingSession && this.seq !== null) {
      this.send(GatewayOpcode.Resume, {
        token: this.token,
        session_id: existingSession,
        seq: this.seq,
      });
    } else {
      this.send(GatewayOpcode.Identify, {
        token: this.token,
      });
    }
  }

  private handleDispatch(eventType: string, data: unknown): void {
    const store = useGatewayStore.getState();

    switch (eventType) {
      case 'READY':
        store.handleReadyDispatch(data as ReadyPayload);
        break;

      case 'RESUMED':
        store.setConnectionMeta({ connectionState: 'connected' });
        break;

      case 'MESSAGE_CREATE':
        store.handleMessageCreate(data as MessageDto);
        break;

      case 'MESSAGE_UPDATE':
        store.handleMessageUpdate(data as MessageDto);
        break;

      case 'MESSAGE_REACTIONS_UPDATE':
        store.handleMessageReactionsUpdate(data as MessageReactionsUpdateDispatch);
        break;

      case 'DM_CHANNEL_CREATE':
        store.handleDmChannelUpsert(data as DmChannelDto, false);
        break;

      case 'MESSAGE_DELETE':
        store.handleMessageDelete(data as MessageDeleteDispatch);
        break;

      case 'GUILD_CREATE':
      case 'GUILD_UPDATE':
        store.handleGuildUpsert(data as GuildDto, false);
        break;

      case 'CHANNEL_CREATE':
      case 'CHANNEL_UPDATE':
        store.handleChannelCreate(data as ChannelDto);
        break;

      case 'MEMBER_JOIN':
      case 'GUILD_MEMBER_ADD':
        store.handleMemberJoin(data as GuildMemberDto);
        break;

      case 'TYPING_START':
        store.handleTypingStart(data as TypingStartDispatch);
        break;

      case 'PRESENCE_UPDATE':
        store.handlePresenceUpdate(data as PresenceDispatch);
        break;

      case 'VOICE_STATE_UPDATE':
        store.handleVoiceStateUpdate(data as VoiceStateDispatch);
        break;

      case 'VOICE_SERVER_UPDATE':
        store.handleVoiceServerUpdate(data as VoiceServerUpdateDispatch);
        break;

      case 'VOICE_SIGNAL':
        void voiceEngine.handleIncomingSignal(data as VoiceSignalPayload);
        break;

      default:
        break;
    }
  }
}

export const gatewayClient = new RustcordGatewayClient();
