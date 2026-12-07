---
name: discord-snowflake-storage
description: >-
  Designs and implements lock-free 64-bit Snowflake IDs, safe JSON string
  serialization, and high-throughput SQLx PostgreSQL schemas with cursor-based
  message pagination. Use this skill when creating database tables, migrations,
  Snowflake generators, or message history queries.
---

# Discord Snowflake IDs & High-Throughput Storage (`discord-snowflake-storage`)

Guia prático para geração de IDs de 64 bits ordenáveis por tempo e modelagem de persistência em Rust (`sqlx` + PostgreSQL) sem degradação em canais gigantes.

## 1. Anatomia do Snowflake (64 bits)

Estrutura idêntica ao Discord (época customizada `RUSTCORD_EPOCH_MS = 1735689600000`, `2025-01-01T00:00:00Z`):
- **Bits `63..22` (42 bits)**: Milissegundos desde `RUSTCORD_EPOCH_MS` (~139 anos de vida útil).
- **Bits `21..17` (5 bits)**: `worker_id` (`0..31`).
- **Bits `16..12` (5 bits)**: `process_id` (`0..31`).
- **Bits `11..0` (12 bits)**: Contador atômico (`0..4095` IDs por milissegundo por nó = **4.096.000 IDs/s** por worker).

### Regra Crítica de Serialização JSON
Em JavaScript/TypeScript, `JSON.parse` converte números acima de $2^{53} - 1$ com perda silenciosa de bits finais!
- **SEMPRE** serialize `Snowflake` como `String` em JSON (`"184920192837465088"`).
- Aceite `String` e `u64`/`i64` no `Deserialize` para ergonomia em testes.
- No PostgreSQL (`sqlx`), armazene como `BIGINT` (`i64`) para índices B-Tree ultracompactos de 8 bytes.

## 2. Schema Core e Índices Obrigatórios

Tabelas essenciais:
- `users (id BIGINT PRIMARY KEY, username TEXT, display_name TEXT, email TEXT UNIQUE, password_hash TEXT, avatar_hash TEXT, flags BIGINT, created_at TIMESTAMPTZ)`
- `guilds (id BIGINT PRIMARY KEY, name TEXT, icon_hash TEXT, owner_id BIGINT REFERENCES users(id))`
- `channels (id BIGINT PRIMARY KEY, guild_id BIGINT REFERENCES guilds(id), parent_id BIGINT, kind SMALLINT, name TEXT, topic TEXT, position INT)`
- `roles (id BIGINT PRIMARY KEY, guild_id BIGINT REFERENCES guilds(id), name TEXT, color INT, hoist BOOL, position INT, permissions BIGINT)`
- `guild_members (guild_id BIGINT, user_id BIGINT, nickname TEXT, joined_at TIMESTAMPTZ, PRIMARY KEY (guild_id, user_id))`
- `member_roles (guild_id BIGINT, user_id BIGINT, role_id BIGINT, PRIMARY KEY (guild_id, user_id, role_id))`
- `channel_overwrites (channel_id BIGINT, target_id BIGINT, target_kind SMALLINT, allow_bits BIGINT, deny_bits BIGINT, PRIMARY KEY (channel_id, target_id))`
- `messages (id BIGINT PRIMARY KEY, channel_id BIGINT NOT NULL, author_id BIGINT NOT NULL, content TEXT NOT NULL, reply_to_id BIGINT, edited_at TIMESTAMPTZ, flags SMALLINT)`
- `read_states (user_id BIGINT, channel_id BIGINT, last_message_id BIGINT, mention_count INT, PRIMARY KEY (user_id, channel_id))`

### Índice Crítico de Mensagens
```sql
CREATE INDEX idx_messages_channel_id_desc ON messages (channel_id, id DESC);
```

## 3. Paginação por Cursor Snowflake (Zero `OFFSET`)

**Nunca** escreva `OFFSET $2`. Use o próprio `id` Snowflake (que já codifica o tempo!):

```sql
-- Buscar últimas N mensagens antes de um cursor (scroll para cima no chat):
SELECT id, channel_id, author_id, content, reply_to_id, edited_at
FROM messages
WHERE channel_id = $1
  AND ($2::BIGINT IS NULL OR id < $2)
ORDER BY id DESC
LIMIT $3; -- limite máximo recomendado: 50..100
```

## 4. Validação

- Teste unitário garantindo unicidade e monotonicidade estrita ao gerar `10_000` Snowflakes concorrentes em múltiplas threads.
- Teste round-trip `serde_json` verificando que `Snowflake(u64::MAX >> 1)` serializa entre aspas `"..."` e desserializa sem perda de nenhum bit.
