# Rustcord — Guia Oficial de Arquitetura & Orquestração de Agentes (v2)

Este repositório segue **Arquitetura Idiomática de Produção em Rust** no backend, **Feature-Sliced Design (FSD)** no frontend/desktop **Tauri v2**, e **Orquestração Hierárquica de Modelos** (`pro` para planejamento -> `flash` / `flash_lite` para execução).

---

## 1. Fluxo de Agentes (`Carbon / pro` Planner -> `Argon / flash_lite` Executors)

| Papel | Agente | Modelo UI / Swarm | `invoke_subagent` `Model` | Quando Usar |
| :--- | :--- | :--- | :--- | :--- |
| **Arquiteto / Planejador** | `rustcord-lead-planner` | **Carbon (High)** | `"pro"` | Lê o repositório e gera o *Implementation Blueprint* detalhado sem gastar tokens escrevendo boilerplate. |
| **Executor Backend Rust** | `rustcord-backend-executor` | **Argon** | `"flash_lite"` | Implementa `crates/core`, motores de infra e `apps/server/src/modules/*` a partir do Blueprint. |
| **Executor Frontend FSD** | `rustcord-frontend-executor` | **Argon** | `"flash_lite"` | Implementa `apps/client/src/{shared,entities,features,widgets,pages,app}` a partir do Blueprint. |
| **Executor de QA & Testes** | `rustcord-qa-executor` | **Argon** | `"flash_lite"` | Cria testes unitários puros / black-box e roda `cargo test --workspace` + `npm run build`. |
| **Especialistas** | `discord-gateway-engineer`, `discord-storage-permissions`, `discord-voice-media`, `discord-rust-architect` | **Argon** / **Carbon** | `"flash_lite"` ou `"pro"` | Consultoria/implementação profunda em WebSockets, SQLx/RBAC, WebRTC SFU e concorrência. |

---

## 2. Arquitetura Backend em Rust (Functional Core / Imperative Shell + Vertical Slices)

Inspirada em *Zero to Production in Rust* (Luca Palmieri) e na engenharia real do Discord — evitando o anti-padrão de Hexagonal OOP pesada (`dyn Trait` desnecessário) em favor do sistema de tipos do Rust e isolamento por crates:

- **`crates/core` (Functional Core — *Parse, Don't Validate*)**: Tipos de domínio validados na construção (`Username`, `DisplayName`, `GuildName`, `ChannelName`, `MessageContent`) + re-export de `Snowflake` e `Permissions`. Zero I/O, zero `sqlx`, zero `axum`.
- **`crates/snowflake` & `crates/permissions`**: Primitivas lock-free `AtomicU64` e RBAC bitwise `u64`.
- **`crates/protocol`**: Contratos serializáveis REST e Gateway Opcodes.
- **`crates/storage`, `crates/gateway`, `crates/voice`**: Motores concretos de infraestrutura (`SqlitePool` WAL sem `OFFSET`, `DashMap` Read States + fan-out zero-copy `Arc<str>`, salas de voz SFU).
- **`apps/server` (Imperative Shell em Vertical Slices)**:
  - `src/main.rs` (boot enxuto), `src/app.rs` (router raiz + UI estática), `src/state.rs`, `src/error.rs`, `src/extractors.rs`
  - `src/modules/auth.rs`, `src/modules/guilds.rs`, `src/modules/messages.rs`, `src/modules/gateway_ws.rs`

---

## 3. Arquitetura Frontend & Desktop (`apps/client` — Feature-Sliced Design)

Direção estrita de dependência `app -> pages -> widgets -> features -> entities -> shared`:
- `src/app/`: Bootstrap global, estilos e sincronização de badges nativos no Tauri v2.
- `src/pages/`: `auth` e `workspace` (layout 4 colunas).
- `src/widgets/`: `server-rail`, `channel-sidebar`, `chat-stage`, `member-list`.
- `src/features/`: `desktop-controls` (Pino *Always-on-Top*, bandeja do sistema) e ações focadas.
- `src/entities/`: `gateway` (store Zustand normalizada, cliente WebSocket e motor WebRTC + VAD).
- `src/shared/`: `api`, `desktop` (`tauriDesktop`), `lib` (`snowflake`, `permissions`) e `types`.
