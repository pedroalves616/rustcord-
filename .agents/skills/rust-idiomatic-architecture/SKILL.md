---
name: rust-idiomatic-architecture
description: >-
  Guides production-grade idiomatic Rust backend architecture using Cargo
  Workspaces, Functional Core / Imperative Shell, Type-Driven Design ("Parse,
  Don't Validate" Newtypes & Typestates), Axum Vertical Feature Slices, and
  black-box integration testing. Use whenever designing, refactoring, or adding
  backend features in Rust.
---

# Idiomatic Production Rust Architecture (`rust-idiomatic-architecture`)

Guia oficial de arquitetura backend em Rust para o **Rustcord**, baseado no consenso real de sistemas em produção (*Zero to Production in Rust*, Tokio/Axum e engenharia do Discord).

## 1. Por Que NÃO Usar Hexagonal/Clean Architecture Estrita de Java em Rust

Em linguagens OOP com GC (Java/C#), cria-se `IUserRepository`, `UserServiceImpl`, `UserEntity`, `UserDto` e `UserRow` para quase tudo. Em **Rust**, aplicar isso cegamente gera:
- Alocações desnecessárias na heap (`Box<dyn Future>` via `async_trait`) em cada query;
- Atrito severo com *lifetimes* e o *Borrow Checker*;
- Explosão de `.clone()` e código manual de mapeamento entre 4 structs idênticas;
- Perda de ergonomia direta sobre `sqlx` para uma "troca de banco" que raramente existe.

**Regra Pragmática sobre Traits em Rust:** Só introduza uma `trait` (Port) quando existir **polimorfismo real** (ex: S3 vs Disco Local, múltiplos codecs/transports de mídia). Para o banco principal (`SQLx`) e caches `DashMap`, use structs concretas isoladas por **Cargo Crates**!

## 2. Os 4 Pilares da Arquitetura Idiomática em Rust

### Pilar 1 — Modular Monolith via Cargo Workspace (Fronteiras de Compilador)
O próprio `cargo` impõe isolamento físico e compila crates em paralelo sem permitir ciclos:

```text
rustcord/
├── crates/
│   ├── snowflake/     # Primitiva lock-free AtomicU64 de 64 bits
│   ├── permissions/   # Primitiva bitwise u64 de RBAC + Channel Overwrites
│   ├── core/          # FUNCTIONAL CORE: Newtypes validados ("Parse, Don't Validate"), zero I/O!
│   ├── protocol/      # Wire DTOs (REST + Opcodes do Gateway)
│   ├── storage/       # Motor SQLx concreto (SQLite WAL / Postgres) sem OFFSET
│   ├── gateway/       # Motor WebSocket Hub (DashMap Read States + Fan-out Arc<str>)
│   └── voice/         # Motor SFU / Sinalização WebRTC em memória
└── apps/
    └── server/        # IMPERATIVE SHELL: Binário Axum dividido em Vertical Slices
```

### Pilar 2 — Functional Core & Type-Driven Design (*"Parse, Don't Validate"*)
Em `crates/core`, codifique invariantes de negócio diretamente no sistema de tipos do Rust:
- Crie **Newtypes** com construtores falíveis (`Username::parse`, `ChannelName::parse`, `MessageContent::parse`, `GuildName::parse`).
- Uma vez construído um `Username`, nenhuma camada abaixo precisa revalidar tamanho ou caracteres proibidos — estados inválidos são **irrepresentáveis**!
- `crates/core` tem **ZERO** dependência de `tokio`, `sqlx` ou `axum`.

### Pilar 3 — Imperative Shell em Vertical Feature Slices (`apps/server/src/`)
Em vez de um `main.rs` gigante ou pastas horizontais (`controllers/`, `services/`), organize `apps/server/src/` por **fatias verticais de domínio**:

```text
apps/server/src/
├── main.rs            # Entrypoint mínimo (< 45 linhas): env, tracing, TcpListener
├── lib.rs / app.rs    # Composição de routers + entrega estática da UI
├── state.rs           # AppState compartilhado + background workers (ReadState flusher)
├── error.rs           # AppError (thiserror -> StatusCode + Discord API error JSON)
├── extractors.rs      # AuthedUser (extração Bearer token)
└── modules/           # Vertical Slices independentes
    ├── mod.rs
    ├── auth.rs        # Rotas e fluxos de registro, login e @me
    ├── guilds.rs      # Rotas de servidores, convites e criação de canais
    ├── messages.rs    # Histórico cursor-paginado, envio, delete, typing e ack
    └── gateway_ws.rs  # Ciclo de vida do WebSocket (/gateway/ws)
```

### Pilar 4 — Estratégia de Testes (*Zero to Production*)
1. **Unit Tests em `crates/core`, `permissions` e `snowflake`**: Testam 100% das regras de domínio puras em milissegundos sem nenhum mock.
2. **Black-Box Integration Tests em `storage` e `server`**: Instanciam o router/storage real sobre `sqlite::memory:` validando o comportamento real de ponta a ponta.
