# 🦀 Rustcord

Clone nativo e de alta performance do **Discord** construído em **Rust (Tokio + Axum + SQLx)** e **Tauri v2 (React 18 + TypeScript + Tailwind CSS + Zustand)**, inspirado nas decisões reais de engenharia de sistemas distribuídos do Discord.

---

## ✨ Funcionalidades

- **Autenticação Segura**: Registro e login com hash **Argon2id** (`spawn_blocking`) e sessões autenticadas via SHA-256.
- **Servidores (Guilds) & Canais**: Criação e entrada em servidores, canais de texto (`#`), categorias e canais de voz.
- **Mensagens Diretas (DMs 1:1)**: Diretório de usuários, abertura instantânea de DMs privadas com isolamento RBAC estrito e sincronização em tempo real (`DM_CHANNEL_CREATE`).
- **Chat Rico em Tempo Real**:
  - Envio otimista (*optimistic UI*) com reconciliação por `nonce`.
  - **Edição inline** restrita ao autor (`MESSAGE_UPDATE`) e exclusão de mensagens (`MESSAGE_DELETE`).
  - **Reações de emoji ao vivo** com contadores reativos (`MESSAGE_REACTIONS_UPDATE`).
  - **Upload de imagens e arquivos** (botão, *drag-and-drop* e `Ctrl+V`) com validação de metadados e preview em Lightbox.
  - Indicadores de digitação (`TYPING_START`) e menções.
- **Gateway WebSocket & Read States**: Protocolo baseado em Opcodes (Hello, Identify, Resume, Heartbeat/ACK), presença multi-sessão (`online`, `idle`, `dnd`, `offline`) e cache *lock-free* de mensagens não lidas com *write-behind* em lote.
- **Salas de Voz (WebRTC + VAD)**: Sinalização SDP/ICE via Gateway, detecção automática de fala (*Voice Activity Detection*), mute/deafen e moderação server-side.
- **Desktop Nativo (Tauri v2)**: Shell nativo leve em Rust com bandeja do sistema (*System Tray*), *Always on Top*, badge de menções na janela e inicialização automática do backend local.

---

## 🏗️ Arquitetura

### Backend — Rust Idiomático (*Modular Monolith + Functional Core / Imperative Shell*)

Organizado em um **Cargo Workspace** sem abstrações OOP artificiais, separando regras puras de domínio dos motores de I/O:

```text
rustcord/
├── crates/
│   ├── core/          # Functional Core puro (zero I/O) — Newtypes ("Parse, Don't Validate")
│   ├── snowflake/     # Gerador lock-free de IDs Snowflake 64-bit ordenáveis no tempo
│   ├── permissions/   # Motor RBAC bitwise de 64 bits (hierarquia de roles + channel overwrites)
│   ├── protocol/      # Contratos tipados REST & Gateway Opcodes (serde)
│   ├── storage/       # Persistência SQLx (SQLite WAL), migrações e paginação por cursor
│   ├── gateway/       # Hub WebSocket concorrente (DashMap), fan-out zero-copy e Read States
│   └── voice/         # Estado de salas de voz e roteamento de sinalização WebRTC
└── apps/
    ├── server/        # Imperative Shell (Axum) em Vertical Feature Slices (auth, guilds, messages, dms, gateway_ws)
    └── client/        # Frontend React + TypeScript (FSD) + Desktop Shell Tauri v2
```

### Invariantes Técnicas (Padrão Discord)

1. **Snowflakes 64-bit**: Armazenados como `INTEGER`/`BIGINT` no banco e sempre serializados como `String` em JSON (`BigInt` no TypeScript) para evitar perda de precisão IEEE-754.
2. **Paginação Zero `OFFSET`**: Histórico de mensagens paginado exclusivamente por cursor Snowflake (`before` / `after`) sobre índice composto `(channel_id, id DESC)`.
3. **Fan-Out Zero-Copy**: Eventos do Gateway são serializados uma única vez em `Arc<str>` e compartilhados entre sessões destinatárias sem clonagem de `String` por cliente.
4. **Backpressure Estrito**: Sessões WebSocket usam canais limitados (`mpsc::channel(256)`), desconectando consumidores lentos sem degradar o restante do cluster.
5. **RBAC Bitwise (`u64`)**: Todas as rotas REST, eventos de canal e ações de voz validam permissões efetivas em `O(1)` via bitflags.

### Frontend — Feature-Sliced Design (FSD)

`apps/client/src/` segue camadas unidirecionais estritas (`app -> pages -> widgets -> features -> entities -> shared`):

- `app/`: Inicialização e estilos globais.
- `pages/`: `auth` (Login/Registro) e `workspace` (Layout principal estilo Discord).
- `widgets/`: `server-rail`, `dm-sidebar`, `channel-sidebar`, `chat-stage` e `member-list`.
- `features/`: `desktop-controls` (integração nativa com janela/bandeja do Tauri v2).
- `entities/`: Cliente WebSocket com reconexão/resume, WebRTC de voz e store Zustand do Gateway.
- `shared/`: Cliente HTTP tipado, utilitários de Snowflake/Permissões e ponte IPC do Tauri.

---

## 🚀 Como Executar

### Pré-requisitos

- **Rust** (`rustup`, edição 2021+)
- **Node.js** 20+ & `npm`

### 1. Rodar os Testes do Workspace Rust

```bash
cargo test --workspace
```

### 2. Executar o Servidor Backend (REST + WebSocket Gateway)

```bash
cargo run --bin rustcord-server
```

Por padrão, o servidor escuta em `http://127.0.0.1:4000` (REST + `ws://127.0.0.1:4000/gateway/ws`) e cria automaticamente o banco `rustcord.db` em modo WAL com o servidor inicial **Rustcord HQ**.

### 3. Executar o Cliente Web (Modo Desenvolvimento)

```bash
cd apps/client
npm install
npm run dev
```

### 4. Executar / Compilar o App Desktop Nativo (Tauri v2)

```bash
cd apps/client
npm run build
npx tauri dev
```

---

## 📄 Licença

Distribuído sob a licença **MIT**.
