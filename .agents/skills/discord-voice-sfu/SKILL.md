---
name: discord-voice-sfu
description: >-
  Guides implementation of low-latency Discord voice channels, video, and screen
  sharing in Rust using WebRTC SFU architecture (str0m or webrtc-rs), Opus audio
  framing, and Gateway voice signaling. Use this skill when building voice rooms,
  SDP/ICE negotiation, speaking indicators, or media forwarding.
---

# Discord Voice, Video & SFU Media Engine (`discord-voice-sfu`)

Runbook para implementar salas de voz, vídeo e compartilhamento de tela em Rust usando **Selective Forwarding Unit (SFU)** de baixa latência.

## 1. Escolha da Crate WebRTC em Rust

- **Opção Recomendada (`str0m`)**: Implementação WebRTC *sans-IO* 100% Rust. Você controla o socket UDP no Tokio (`tokio::net::UdpSocket`) e alimenta a máquina de estados determinística — zero threads ocultas, facílimo de testar e perfilar latência.
- **Alternativa (`webrtc` / `webrtc-rs`)**: API assíncrona baseada em Tokio familiar à `PeerConnection` do navegador.

## 2. Fluxo Completo de Entrada em Canal de Voz

1. **Verificação de Permissão**: Confira `VIEW_CHANNEL | CONNECT` via `discord-rbac-bitflags` antes de aceitar entrada na sala.
2. **Gateway Principal (`VOICE_STATE_UPDATE`)**:
   - Cliente envia `Op 4`: `{"guild_id": "...", "channel_id": "...", "self_mute": false, "self_deaf": false}`.
   - Servidor move o usuário (se já estava em outra sala da Guild, remove da anterior primeiro!), transmite `VOICE_STATE_UPDATE` a todos da Guild (atualizando avatares na sidebar em tempo real) e envia `VOICE_SERVER_UPDATE` apenas ao usuário com `{"token": "...", "guild_id": "...", "endpoint": "..."}`.
3. **Handshake WebRTC com o SFU**:
   - Cliente abre conexão de sinalização de voz apresentando o `token` temporário.
   - Troca de SDP Offer/Answer + Trickle ICE (ou ICE Lite no servidor SFU com IP/porta UDP dedicada para reduzir tempo de conexão em ~50%!).
4. **Encaminhamento RTP (Zero Transcoding)**:
   - O SFU recebe pacotes RTP Opus (`payload_type = 111`, `48kHz`, `20ms`) do locutor `A`.
   - Se `A.server_mute == true`, descarta no SFU imediatamente.
   - Para cada participante `B != A` na mesma `channel_id` onde `B.self_deaf == false && B.server_deaf == false`: reescreve cabeçalhos SSRC/sequence/timestamp da trilha de saída de `B` e envia pelo socket UDP.

## 3. Indicador de Fala (`SPEAKING`) e VAD

- No cliente, aplique *Voice Activity Detection* (WebAudio / AudioWorklet ou RNNoise) antes de enviar pacotes, ativando `DTX` no Opus para consumir quase zero banda em silêncio.
- Notifique transições `speaking: true/false` para iluminar o anel verde ao redor do avatar em tempo real sem inundar o Gateway principal.

## 4. Saída Limpa (`channel_id: null`)

- Se o WebSocket principal do usuário cair e expirar sem `RESUME`, o Gateway **deve** remover automaticamente o `VoiceState` da sala e fechar a sessão SFU órfã.
