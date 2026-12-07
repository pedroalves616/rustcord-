---
name: discord-tauri-ui
description: >-
  Builds the high-performance Discord client interface and native Rust desktop
  shell using React, TypeScript, Tailwind CSS, Zustand, and Tauri v2. Use this
  skill when implementing Guild/Channel sidebars, virtualized chat feeds,
  optimistic messaging, WebSocket client stores, or Tauri desktop features.
---

# Discord Client UI & Tauri v2 Desktop (`discord-tauri-ui`)

Guia para construir um cliente estilo Discord responsivo (60/120fps), leve em RAM com **Tauri v2** (shell nativo em Rust) e compatível também no navegador web.

## 1. Arquitetura Visual (4 Colunas Clássicas Dark Theme)

Paleta base inspirada em ergonomia noturna de alta legibilidade:
- Rail de Servidores (`w-[72px]`, `#111214`): Ícones `48x48` que transicionam `rounded-[24px] -> rounded-[16px]` no hover/ativo (`transition-all duration-150`), com *pill* lateral branca animada.
- Sidebar de Canais (`w-60`, `#1a1b1e`): Topo com nome da Guild (`h-12`, borda sutil), lista scrollável de categorias e canais, e barra inferior do usuário (`#141517`) com microfone, fone e configurações.
- Palco Central (`flex-1`, `#222327`): Header do canal (`h-12`), lista de mensagens virtualizada (`@tanstack/react-virtual` ou scroll ancorado ao fundo `overflow-anchor: auto`), barra de digitação e caixa de mensagem expansível.
- Painel Lateral Direito (`w-60`, `#1a1b1e`, alternável): Lista de membros agrupada por cargos (`Online — 12`, `Offline — 45`) ou painel de Threads/Busca.

## 2. Store Normalizada em Zustand (Sem Re-render Global)

Nunca guarde mensagens aninhadas dentro do objeto `Guild`! Separe fatias independentes:

```typescript
export type Snowflake = string; // NUNCA number!

interface GatewayState {
  connectionState: 'connecting' | 'connected' | 'reconnecting' | 'closed';
  currentUser: User | null;
  guilds: Record<Snowflake, Guild>;
  channels: Record<Snowflake, Channel>;
  messagesByChannel: Record<Snowflake, Message[]>;
  readStates: Record<Snowflake, { lastMessageId: Snowflake; mentionCount: number }>;
  voiceStatesByChannel: Record<Snowflake, VoiceState[]>;
  typingUsers: Record<Snowflake, Record<Snowflake, number>>; // channelId -> userId -> expiresAt
}
```

Use seletores atômicos nos componentes (`useGatewayStore(s => s.messagesByChannel[channelId])`) para que uma mensagem no canal `#geral` não re-renderize a sidebar nem outros canais.

## 3. Envio Optimistic UI com `nonce`

1. Usuário pressiona `Enter` (sem `Shift`):
   - Gere `nonce = crypto.randomUUID()`.
   - Insira imediatamente a mensagem na store local com `status: 'sending'` (texto em cinza suave).
   - Dispare `POST /api/v1/channels/:id/messages` com `{ content, nonce, reply_to }`.
2. Quando o evento `MESSAGE_CREATE` chegar pelo WebSocket contendo o mesmo `nonce`:
   - Substitua o item temporário pela mensagem confirmada pelo servidor Rust (com o `Snowflake` oficial) sem *flicker* de layout!
3. Se o `POST` falhar (ex: `403 Missing Permissions` ou queda de rede), marque `status: 'failed'` em vermelho com botão **Tentar novamente**.

## 4. Integração Nativa Tauri v2 (Opcional / Desktop)

Ao empacotar com Tauri v2 (`src-tauri/`):
- Registre atalhos globais de **Push-to-Talk** e **Toggle Mute** (`tauri-plugin-global-shortcut`).
- Use notificações nativas do SO clicáveis levando direto para `(guild_id, channel_id)` (`tauri-plugin-notification`).
- Mantenha ícone na bandeja do sistema (*System Tray*) para minimizar sem encerrar conexões de voz.
