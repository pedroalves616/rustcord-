---
name: discord-gateway-protocol
description: >-
  Implements and extends the real-time Discord-style WebSocket Gateway in Rust
  using Tokio and Axum, including Opcodes, Heartbeat/ACK, Identify/Resume,
  zero-copy fan-out, and lock-free Read States. Use this skill whenever working
  on WebSockets, real-time events, presence, typing indicators, or Read States.
---

# Discord Gateway & Read States Protocol (`discord-gateway-protocol`)

Runbook para construir e evoluir o Gateway WebSocket em tempo real e o serviço de **Read States** em Rust sem pausas de GC e sem serialização redundante.

## 1. Tabela de Opcodes do Gateway

| Opcode | Nome | Direção | Propósito |
| :--- | :--- | :--- | :--- |
| `0` | `DISPATCH` | Server -> Client | Entrega eventos de domínio (`READY`, `MESSAGE_CREATE`, `GUILD_CREATE`, etc.) com `s` (sequence) e `t` (event name) |
| `1` | `HEARTBEAT` | Bidirecional | Mantém conexão viva e confirma último número de sequência `s` recebido |
| `2` | `IDENTIFY` | Client -> Server | Autentica a sessão inicial com `token` e propriedades do cliente |
| `3` | `PRESENCE_UPDATE` | Client -> Server | Atualiza status (`online`, `idle`, `dnd`, `invisible`) e atividade |
| `4` | `VOICE_STATE_UPDATE` | Client -> Server | Entra, sai ou altera `self_mute`/`self_deaf` em canal de voz |
| `6` | `RESUME` | Client -> Server | Retoma sessão desconectada enviando `token`, `session_id` e `seq` |
| `7` | `RECONNECT` | Server -> Client | Solicita que o cliente reconecte imediatamente (deploy/drain sem perda) |
| `9` | `INVALID_SESSION` | Server -> Client | Informa que `IDENTIFY` ou `RESUME` falhou (`d: bool` indica se pode resumir) |
| `10` | `HELLO` | Server -> Client | Enviado imediatamente ao abrir o socket com `{"heartbeat_interval": 41250}` |
| `11` | `HEARTBEAT_ACK` | Server -> Client | Confirma recebimento de `HEARTBEAT`; ausência até o próximo ciclo indica conexão zumbi |

## 2. Arquitetura da Sessão (`tokio::select!`)

Cada socket conectado roda em uma task leve do Tokio com canais **limitados** (`mpsc::channel::<OutboundFrame>(256)`):

1. Ao conectar em `GET /gateway/ws`:
   - Envie imediatamente `Opcode 10 (HELLO)`.
   - Exija `IDENTIFY` ou `RESUME` dentro de um timeout de `10s` (`tokio::time::timeout`); caso contrário, feche com código `4009` (*Session timed out*) ou `4003` (*Not authenticated*).
2. No loop principal `tokio::select!`:
   - **Ramo 1 (Socket Inbound)**: Parse do envelope `GatewayPayload`, atualização de `last_heartbeat_ack`, despacho de `HEARTBEAT`, `PRESENCE_UPDATE` ou `VOICE_STATE_UPDATE`.
   - **Ramo 2 (Outbound Queue)**: Recebe `Arc<str>` pré-serializado do Hub e envia frame Text/Binary no WebSocket. Se o canal encher (`TrySendError::Full`), desconecte o *slow consumer* com `4008` para proteger a memória do servidor!
   - **Ramo 3 (Heartbeat Watchdog)**: `tokio::time::interval(Duration::from_millis(41250))`; se o cliente não enviou `HEARTBEAT` na janela anterior + tolerância (`15s`), encerre o socket.

## 3. Fan-Out Zero-Copy por Guild/Canal

Nunca serialize um evento por destinatário:

```rust
// 1. Serialize o payload UMA única vez em memória compartilhada imutável:
let serialized: Arc<str> = Arc::from(serde_json::to_string(&dispatch_event)?);

// 2. Filtre apenas membros conectados que possuem Permissão VIEW_CHANNEL no canal alvo:
for session_handle in guild_hub.subscribers_for_channel(channel_id, &permissions_cache) {
    let _ = session_handle.tx.try_send(Arc::clone(&serialized));
}
```

## 4. Read States sem GC Spikes (Estilo Migração Real do Discord)

- Mantenha `DashMap<(Snowflake, Snowflake), ReadState>` indexado por `(user_id, channel_id)`:
  - `last_read_message_id: Snowflake`
  - `mention_count: u32`
  - `dirty: bool`
- Atualizações de leitura (`POST /channels/:id/messages/:msg_id/ack`) atualizam o `DashMap` em microsegundos e enfileiram a chave em um *flusher* em background que persiste em lote (`UNNEST` / `ON CONFLICT DO UPDATE`) a cada `2–5 segundos`.

## 5. Validação

- Escreva testes de integração com `tokio-tungstenite` validando: `HELLO` -> `IDENTIFY` -> `READY` -> `HEARTBEAT`/`HEARTBEAT_ACK` -> `MESSAGE_CREATE` recebido em < 5ms entre dois clientes conectados.
