---
name: rust-discord-workspace
description: >-
  Guides setup, crate organization, dependency management, error handling, and
  compilation checks for a Discord-style Cargo workspace in Rust (Tokio, Axum,
  SQLx, Tracing). Use this skill whenever initializing the project, adding or
  refactoring Rust crates, fixing Windows/Rustup toolchain setup, or running
  workspace quality gates.
---

# Rust Discord Cargo Workspace (`rust-discord-workspace`)

Procedimento padrão para estruturar e manter o monorepo em Rust do **Rustcord**, inspirado na arquitetura orientada a performance e baixa latência do Discord.

## 1. Verificação do Ambiente Rust (Windows / Linux / macOS)

Antes de rodar comandos `cargo`, verifique se o toolchain está ativo no `PATH` ou em `~/.cargo/bin`:

```powershell
if (Test-Path "$HOME\.cargo\bin\cargo.exe") { $env:PATH = "$HOME\.cargo\bin;$env:PATH" }
rustc --version
cargo --version
```

Se o Rust ainda não estiver instalado na máquina do usuário:
- No Windows, oriente ou instale via `winget install Rustlang.Rustup` (requer *Visual Studio C++ Build Tools* para o linker `link.exe`, ou toolchain GNU `x86_64-pc-windows-gnu`).

## 2. Topologia Oficial do Cargo Workspace

Mantenha acoplamento unidirecional estrito (nunca crie dependências circulares):

```text
rustcord/
├── Cargo.toml                  # [workspace] resolver = "2" + [workspace.dependencies]
├── AGENTS.md                   # Regras globais de arquitetura do repositório
├── crates/
│   ├── snowflake/              # Geração lock-free de IDs 64-bit + serde string/int
│   ├── permissions/            # Bitflags u64 + cálculo de overwrites de canais
│   ├── protocol/               # DTOs REST, Opcodes/Eventos Gateway (depende de snowflake, permissions)
│   ├── storage/                # Repositórios SQLx/Postgres + cache concorrente (depende de protocol)
│   ├── gateway/                # Sessões WebSocket, Read States DashMap, PubSub fan-out
│   └── voice/                  # Sinalização de voz + SFU WebRTC/RTP em Rust
└── apps/
    ├── server/                 # Binário Axum + Tokio integrando REST + Gateway + Voice
    └── client/                 # Frontend React + TypeScript + Tailwind + Tauri v2
```

## 3. Padrões de Código Obrigatórios em Rust

1. **Dependências Centralizadas**: Declare versões apenas no `Cargo.toml` raiz em `[workspace.dependencies]` e referencie nos crates filhos com `{ workspace = true }`.
2. **Zero `.unwrap()` em Caminhos de Rede**:
   - Crie um enum `AppError` com `thiserror::Error` implementando `axum::response::IntoResponse`.
   - Retorne erros estruturados estilo Discord API: `{"code": 50013, "message": "Missing Permissions"}`.
3. **Concorrência sem Contenção**:
   - Estado global imutável no `Router` Axum via `Arc<AppState>`.
   - Mapas quentes (sessões conectadas, Read States, presenças) devem usar `DashMap` em vez de `RwLock<HashMap<...>>`.
4. **Instrumentação**:
   - Use `#[tracing::instrument(skip(state, payload))]` nos handlers críticos com `guild_id`, `channel_id` e `user_id`.

## 4. Validação Obrigatória

Sempre valide alterações em crates Rust com:

```powershell
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
