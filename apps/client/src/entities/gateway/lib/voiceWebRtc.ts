import { gatewayClient } from './gatewayClient';
import { compareSnowflakes } from '../../../shared/lib/snowflake';
import { useGatewayStore } from '../model/useGatewayStore';
import type {
  Snowflake,
  VoiceSignalPayload,
  VoiceStateDispatch,
} from '../../../shared/types';

const RTC_CONFIG: RTCConfiguration = {
  iceServers: [{ urls: 'stun:stun.l.google.com:19302' }],
};

const VAD_POLL_MS = 90;
const VAD_RMS_THRESHOLD = 0.018;
const VAD_HOLD_MS = 320;

interface PeerSession {
  pc: RTCPeerConnection;
  audioEl: HTMLAudioElement;
  pendingCandidates: RTCIceCandidateInit[];
  makingOffer: boolean;
}

class RustcordVoiceWebRtcEngine {
  private localStream: MediaStream | null = null;
  private audioCtx: AudioContext | null = null;
  private analyser: AnalyserNode | null = null;
  private syntheticGain: GainNode | null = null;
  private syntheticOsc: OscillatorNode | null = null;
  private vadTimer: number | null = null;
  private lastVoiceDetectedAt = 0;
  private manualSpeakingActive = false;
  private lastEmittedSpeaking = false;

  private peers = new Map<Snowflake, PeerSession>();

  /**
   * Conecta a uma sala de voz `🔊`:
   * 1. Emite `op: 4 VOICE_STATE_UPDATE` para o Gateway Rust.
   * 2. Tenta abrir microfone real (`getUserMedia`) com VAD via `AudioContext + AnalyserNode`.
   * 3. Caso bloqueado ou sem microfone físico, entra em modo ouvinte + Push-to-Talk sintetizado gracioso!
   * 4. Negocia conexões `RTCPeerConnection` com participantes da sala via `op: 12 VOICE_SIGNAL`.
   */
  public async joinChannel(guildId: Snowflake, channelId: Snowflake): Promise<void> {
    const store = useGatewayStore.getState();
    if (
      store.activeVoice &&
      store.activeVoice.guildId === guildId &&
      store.activeVoice.channelId === channelId
    ) {
      return;
    }

    // Limpa conexões da sala anterior se estiver trocando de canal
    this.cleanupLocalMediaAndPeers(false);

    store.setVoiceRuntimeMeta({
      activeVoice: {
        guildId,
        channelId,
        connectedAt: Date.now(),
      },
      selfSpeaking: false,
      micMode: 'idle',
      micNotice: null,
      webrtcPeerCount: 0,
    });

    // Anuncia imediatamente entrada na sala de voz
    gatewayClient.sendVoiceState({
      guild_id: guildId,
      channel_id: channelId,
      self_mute: store.selfMute,
      self_deaf: store.selfDeaf,
      speaking: false,
    });

    await this.acquireMediaWithFallback();

    // Verifica se o usuário ainda está na mesma sala após aguardar permissão do navegador
    const afterStore = useGatewayStore.getState();
    if (
      !afterStore.activeVoice ||
      afterStore.activeVoice.channelId !== channelId
    ) {
      this.cleanupLocalMediaAndPeers(false);
      return;
    }

    this.applyLocalTrackMute(afterStore.selfMute || afterStore.selfDeaf);
    this.syncPeersWithRoom();
  }

  public leaveChannel(): void {
    const store = useGatewayStore.getState();
    const prevVoice = store.activeVoice;

    this.cleanupLocalMediaAndPeers(false);

    if (prevVoice) {
      gatewayClient.sendVoiceState({
        guild_id: prevVoice.guildId,
        channel_id: null,
        self_mute: store.selfMute,
        self_deaf: store.selfDeaf,
        speaking: false,
      });
    }

    store.setVoiceRuntimeMeta({
      activeVoice: null,
      selfSpeaking: false,
      micMode: 'idle',
      micNotice: null,
      webrtcPeerCount: 0,
    });
  }

  public syncMuteDeafState(selfMute: boolean, selfDeaf: boolean): void {
    this.applyLocalTrackMute(selfMute || selfDeaf);

    for (const session of this.peers.values()) {
      session.audioEl.muted = selfDeaf;
    }

    const store = useGatewayStore.getState();
    if (selfMute || selfDeaf) {
      this.manualSpeakingActive = false;
      this.emitSpeakingIfChanged(false, true);
    } else if (store.activeVoice) {
      gatewayClient.sendVoiceState({
        guild_id: store.activeVoice.guildId,
        channel_id: store.activeVoice.channelId,
        self_mute: selfMute,
        self_deaf: selfDeaf,
        speaking: store.selfSpeaking,
      });
    }
  }

  /**
   * Permite testar / transmitir atividade de voz ("Segurar para Falar / Testar Voz")
   * mesmo em ambientes sem microfone físico ou permissão bloqueada.
   */
  public setManualSpeaking(active: boolean): void {
    const store = useGatewayStore.getState();
    if (!store.activeVoice) return;
    if (active && (store.selfMute || store.selfDeaf)) return;

    this.manualSpeakingActive = active;

    if (this.audioCtx && this.audioCtx.state === 'suspended') {
      void this.audioCtx.resume().catch(() => undefined);
    }

    if (this.syntheticGain && this.audioCtx) {
      this.syntheticGain.gain.setTargetAtTime(
        active ? 0.04 : 0,
        this.audioCtx.currentTime,
        0.02
      );
    }

    this.emitSpeakingIfChanged(active, false);
  }

  public handleRemoteVoiceState(dispatch: VoiceStateDispatch): void {
    const store = useGatewayStore.getState();
    const active = store.activeVoice;
    const myId = store.currentUser?.id;
    if (!active || !myId) return;

    if (dispatch.user_id === myId) {
      return;
    }

    // Se o usuário remoto saiu da nossa sala, encerra o RTCPeerConnection dele
    if (dispatch.channel_id !== active.channelId) {
      this.closePeer(dispatch.user_id);
      return;
    }

    // Se entrou na nossa sala, garante negociação WebRTC
    this.syncPeersWithRoom();
  }

  public syncPeersWithRoom(): void {
    const store = useGatewayStore.getState();
    const active = store.activeVoice;
    const myId = store.currentUser?.id;
    if (!active || !myId) return;

    const participants = store.voiceStatesByChannel[active.channelId] ?? [];
    const activeRemoteIds = new Set<Snowflake>();

    for (const vs of participants) {
      if (vs.user.id === myId) continue;
      activeRemoteIds.add(vs.user.id);

      if (!this.peers.has(vs.user.id)) {
        const shouldInitiateOffer = compareSnowflakes(myId, vs.user.id) > 0;
        const peer = this.getOrCreatePeer(
          vs.user.id,
          active.guildId,
          active.channelId
        );
        if (shouldInitiateOffer) {
          void this.initiateOffer(
            vs.user.id,
            peer,
            active.guildId,
            active.channelId
          );
        }
      }
    }

    // Remove peers que não estão mais na sala
    for (const remoteId of Array.from(this.peers.keys())) {
      if (!activeRemoteIds.has(remoteId)) {
        this.closePeer(remoteId);
      }
    }
  }

  public async handleIncomingSignal(payload: VoiceSignalPayload): Promise<void> {
    const store = useGatewayStore.getState();
    const active = store.activeVoice;
    const myId = store.currentUser?.id;
    if (!active || !myId) return;

    if (payload.channel_id !== active.channelId) return;
    if (payload.target_user_id && payload.target_user_id !== myId) return;

    const remoteId = payload.from_user_id;
    if (!remoteId || remoteId === myId) return;

    const peer = this.getOrCreatePeer(remoteId, active.guildId, active.channelId);

    try {
      if (payload.signal_type === 'offer') {
        const offerDesc = payload.data as RTCSessionDescriptionInit;
        const polite = compareSnowflakes(myId, remoteId) < 0;
        const offerCollision =
          peer.makingOffer || peer.pc.signalingState !== 'stable';

        if (offerCollision && !polite) {
          return;
        }

        await peer.pc.setRemoteDescription(new RTCSessionDescription(offerDesc));
        await this.flushPendingCandidates(peer);

        const answer = await peer.pc.createAnswer();
        await peer.pc.setLocalDescription(answer);

        gatewayClient.sendVoiceSignal({
          guild_id: active.guildId,
          channel_id: active.channelId,
          target_user_id: remoteId,
          from_user_id: myId,
          signal_type: 'answer',
          data: peer.pc.localDescription,
        });
      } else if (payload.signal_type === 'answer') {
        const answerDesc = payload.data as RTCSessionDescriptionInit;
        if (peer.pc.signalingState === 'have-local-offer') {
          await peer.pc.setRemoteDescription(
            new RTCSessionDescription(answerDesc)
          );
          await this.flushPendingCandidates(peer);
        }
      } else if (payload.signal_type === 'ice-candidate' && payload.data) {
        const candidateInit = payload.data as RTCIceCandidateInit;
        if (peer.pc.remoteDescription && peer.pc.remoteDescription.type) {
          await peer.pc.addIceCandidate(new RTCIceCandidate(candidateInit));
        } else {
          peer.pendingCandidates.push(candidateInit);
        }
      }
    } catch {
      // Protege contra falhas de SDP/ICE em navegadores restritos
    }
  }

  public cleanupLocalMediaAndPeers(_keepActiveState: boolean): void {
    if (this.vadTimer !== null) {
      window.clearInterval(this.vadTimer);
      this.vadTimer = null;
    }

    this.manualSpeakingActive = false;
    this.lastEmittedSpeaking = false;
    this.lastVoiceDetectedAt = 0;

    for (const remoteId of Array.from(this.peers.keys())) {
      this.closePeer(remoteId);
    }
    this.peers.clear();

    if (this.syntheticOsc) {
      try {
        this.syntheticOsc.stop();
        this.syntheticOsc.disconnect();
      } catch {
        // Ignora
      }
      this.syntheticOsc = null;
    }
    this.syntheticGain = null;
    this.analyser = null;

    if (this.localStream) {
      for (const track of this.localStream.getTracks()) {
        track.stop();
      }
      this.localStream = null;
    }

    if (this.audioCtx) {
      void this.audioCtx.close().catch(() => undefined);
      this.audioCtx = null;
    }
  }

  private async acquireMediaWithFallback(): Promise<void> {
    const store = useGatewayStore.getState();

    if (
      typeof navigator !== 'undefined' &&
      navigator.mediaDevices &&
      typeof navigator.mediaDevices.getUserMedia === 'function'
    ) {
      try {
        const stream = await navigator.mediaDevices.getUserMedia({
          audio: {
            echoCancellation: true,
            noiseSuppression: true,
            autoGainControl: true,
          },
          video: false,
        });

        this.localStream = stream;
        this.setupVadAnalyser(stream);

        store.setVoiceRuntimeMeta({
          micMode: 'live',
          micNotice: null,
        });
        return;
      } catch {
        // Cai graciosamente para o modo ouvinte / simulador Push-to-Talk abaixo
      }
    }

    this.setupSyntheticFallbackStream();
    store.setVoiceRuntimeMeta({
      micMode: 'fallback-ptt',
      micNotice:
        'Sem microfone físico ou permissão — use "Segurar p/ Falar" para testar voz!',
    });
  }

  private setupVadAnalyser(stream: MediaStream): void {
    try {
      const AudioContextCtor =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext })
          .webkitAudioContext;
      const ctx = new AudioContextCtor();
      const source = ctx.createMediaStreamSource(stream);
      const analyser = ctx.createAnalyser();
      analyser.fftSize = 512;
      analyser.smoothingTimeConstant = 0.35;
      source.connect(analyser);

      this.audioCtx = ctx;
      this.analyser = analyser;

      const samples = new Float32Array(analyser.fftSize);

      this.vadTimer = window.setInterval(() => {
        const st = useGatewayStore.getState();
        if (!st.activeVoice) return;

        if (st.selfMute || st.selfDeaf) {
          this.emitSpeakingIfChanged(false, false);
          return;
        }

        if (this.manualSpeakingActive) {
          this.emitSpeakingIfChanged(true, false);
          return;
        }

        if (!this.analyser) return;
        this.analyser.getFloatTimeDomainData(samples);

        let sumSquares = 0;
        for (let i = 0; i < samples.length; i += 1) {
          sumSquares += samples[i] * samples[i];
        }
        const rms = Math.sqrt(sumSquares / samples.length);
        const now = Date.now();

        if (rms >= VAD_RMS_THRESHOLD) {
          this.lastVoiceDetectedAt = now;
          this.emitSpeakingIfChanged(true, false);
        } else if (now - this.lastVoiceDetectedAt > VAD_HOLD_MS) {
          this.emitSpeakingIfChanged(false, false);
        }
      }, VAD_POLL_MS);
    } catch {
      // Se AudioContext falhar, mantém stream ativo e permite botão PTT
    }
  }

  private setupSyntheticFallbackStream(): void {
    try {
      const AudioContextCtor =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext })
          .webkitAudioContext;
      const ctx = new AudioContextCtor();
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      const dest = ctx.createMediaStreamDestination();

      osc.type = 'sine';
      osc.frequency.value = 220;
      gain.gain.value = 0;

      osc.connect(gain);
      gain.connect(dest);
      osc.start();

      this.audioCtx = ctx;
      this.syntheticOsc = osc;
      this.syntheticGain = gain;
      this.localStream = dest.stream;
    } catch {
      this.localStream = null;
    }
  }

  private applyLocalTrackMute(muted: boolean): void {
    if (!this.localStream) return;
    for (const track of this.localStream.getAudioTracks()) {
      track.enabled = !muted;
    }
  }

  private emitSpeakingIfChanged(speaking: boolean, forceSend: boolean): void {
    if (!forceSend && speaking === this.lastEmittedSpeaking) {
      return;
    }

    this.lastEmittedSpeaking = speaking;
    const store = useGatewayStore.getState();
    const active = store.activeVoice;
    const myId = store.currentUser?.id;

    store.setVoiceRuntimeMeta({ selfSpeaking: speaking });

    if (!active || !myId) return;

    // Atualiza imediatamente o anel verde local na lista da sala
    const currentRoomList = store.voiceStatesByChannel[active.channelId] ?? [];
    const myExistingVs = currentRoomList.find((vs) => vs.user.id === myId);
    if (myExistingVs && myExistingVs.speaking !== speaking) {
      store.handleVoiceStateUpdate({
        guild_id: active.guildId,
        user_id: myId,
        channel_id: active.channelId,
        voice_state: {
          ...myExistingVs,
          self_mute: store.selfMute,
          self_deaf: store.selfDeaf,
          speaking,
        },
      });
    }

    gatewayClient.sendVoiceState({
      guild_id: active.guildId,
      channel_id: active.channelId,
      self_mute: store.selfMute,
      self_deaf: store.selfDeaf,
      speaking,
    });
  }

  private getOrCreatePeer(
    remoteUserId: Snowflake,
    guildId: Snowflake,
    channelId: Snowflake
  ): PeerSession {
    const existing = this.peers.get(remoteUserId);
    if (existing) return existing;

    const pc = new RTCPeerConnection(RTC_CONFIG);
    const audioEl = document.createElement('audio');
    audioEl.autoplay = true;
    audioEl.setAttribute('playsinline', 'true');
    audioEl.muted = useGatewayStore.getState().selfDeaf;

    if (this.localStream) {
      for (const track of this.localStream.getTracks()) {
        pc.addTrack(track, this.localStream);
      }
    }

    pc.onicecandidate = (ev) => {
      if (!ev.candidate) return;
      const myId = useGatewayStore.getState().currentUser?.id;
      gatewayClient.sendVoiceSignal({
        guild_id: guildId,
        channel_id: channelId,
        target_user_id: remoteUserId,
        from_user_id: myId ?? null,
        signal_type: 'ice-candidate',
        data: ev.candidate.toJSON(),
      });
    };

    pc.ontrack = (ev) => {
      const [remoteStream] = ev.streams;
      if (remoteStream) {
        audioEl.srcObject = remoteStream;
        void audioEl.play().catch(() => undefined);
      }
    };

    pc.onconnectionstatechange = () => {
      this.updateConnectedPeerCount();
      if (
        pc.connectionState === 'failed' ||
        pc.connectionState === 'closed'
      ) {
        this.closePeer(remoteUserId);
      }
    };

    const session: PeerSession = {
      pc,
      audioEl,
      pendingCandidates: [],
      makingOffer: false,
    };

    this.peers.set(remoteUserId, session);
    this.updateConnectedPeerCount();
    return session;
  }

  private async initiateOffer(
    remoteUserId: Snowflake,
    peer: PeerSession,
    guildId: Snowflake,
    channelId: Snowflake
  ): Promise<void> {
    try {
      peer.makingOffer = true;
      const offer = await peer.pc.createOffer({
        offerToReceiveAudio: true,
      });
      await peer.pc.setLocalDescription(offer);
      const myId = useGatewayStore.getState().currentUser?.id;

      gatewayClient.sendVoiceSignal({
        guild_id: guildId,
        channel_id: channelId,
        target_user_id: remoteUserId,
        from_user_id: myId ?? null,
        signal_type: 'offer',
        data: peer.pc.localDescription,
      });
    } catch {
      // Ignora colisão inicial
    } finally {
      peer.makingOffer = false;
    }
  }

  private async flushPendingCandidates(peer: PeerSession): Promise<void> {
    while (peer.pendingCandidates.length > 0) {
      const next = peer.pendingCandidates.shift();
      if (next) {
        try {
          await peer.pc.addIceCandidate(new RTCIceCandidate(next));
        } catch {
          // Ignora candidato obsoleto
        }
      }
    }
  }

  private closePeer(remoteUserId: Snowflake): void {
    const peer = this.peers.get(remoteUserId);
    if (!peer) return;
    this.peers.delete(remoteUserId);

    peer.pc.onicecandidate = null;
    peer.pc.ontrack = null;
    peer.pc.onconnectionstatechange = null;

    try {
      peer.audioEl.pause();
      peer.audioEl.srcObject = null;
    } catch {
      // Ignora
    }

    try {
      peer.pc.close();
    } catch {
      // Ignora
    }

    this.updateConnectedPeerCount();
  }

  private updateConnectedPeerCount(): void {
    let connected = 0;
    for (const p of this.peers.values()) {
      if (
        p.pc.connectionState === 'connected' ||
        p.pc.iceConnectionState === 'connected' ||
        p.pc.iceConnectionState === 'completed'
      ) {
        connected += 1;
      }
    }
    useGatewayStore.getState().setVoiceRuntimeMeta({
      webrtcPeerCount: connected,
    });
  }
}

export const voiceEngine = new RustcordVoiceWebRtcEngine();
