use crate::{default_everyone_permissions, Storage, StorageError};
use rustcord_protocol::ChannelKind;
use sqlx::Row;
use tracing::info;

const SCHEMA_STATEMENTS: &[&str] = &[
    r#"
    CREATE TABLE IF NOT EXISTS users (
        id BIGINT PRIMARY KEY,
        username TEXT NOT NULL UNIQUE COLLATE NOCASE,
        display_name TEXT NOT NULL,
        password_hash TEXT NOT NULL,
        avatar_color TEXT NOT NULL,
        status TEXT NOT NULL DEFAULT 'online',
        created_at_ms BIGINT NOT NULL
    )
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS sessions (
        token_hash TEXT PRIMARY KEY,
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        created_at_ms BIGINT NOT NULL
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_sessions_user_id ON sessions (user_id)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS guilds (
        id BIGINT PRIMARY KEY,
        name TEXT NOT NULL,
        icon_initials TEXT NOT NULL,
        owner_id BIGINT NOT NULL REFERENCES users(id),
        created_at_ms BIGINT NOT NULL
    )
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS channels (
        id BIGINT PRIMARY KEY,
        guild_id BIGINT NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
        parent_id BIGINT REFERENCES channels(id) ON DELETE SET NULL,
        kind SMALLINT NOT NULL,
        name TEXT NOT NULL,
        topic TEXT,
        position INTEGER NOT NULL
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_channels_guild_pos ON channels (guild_id, position ASC, id ASC)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS roles (
        id BIGINT PRIMARY KEY,
        guild_id BIGINT NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        color TEXT NOT NULL,
        hoist BOOLEAN NOT NULL DEFAULT 0,
        position INTEGER NOT NULL,
        permissions BIGINT NOT NULL
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_roles_guild_pos ON roles (guild_id, position DESC, id ASC)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS guild_members (
        guild_id BIGINT NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        nickname TEXT,
        joined_at_ms BIGINT NOT NULL,
        PRIMARY KEY (guild_id, user_id)
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_guild_members_user ON guild_members (user_id, guild_id)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS member_roles (
        guild_id BIGINT NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        role_id BIGINT NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
        PRIMARY KEY (guild_id, user_id, role_id)
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_member_roles_guild_user ON member_roles (guild_id, user_id)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS channel_overwrites (
        channel_id BIGINT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        target_id BIGINT NOT NULL,
        target_kind SMALLINT NOT NULL,
        allow_bits BIGINT NOT NULL DEFAULT 0,
        deny_bits BIGINT NOT NULL DEFAULT 0,
        PRIMARY KEY (channel_id, target_id)
    )
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS messages (
        id BIGINT PRIMARY KEY,
        channel_id BIGINT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        guild_id BIGINT NOT NULL REFERENCES guilds(id) ON DELETE CASCADE,
        author_id BIGINT NOT NULL REFERENCES users(id),
        content TEXT NOT NULL,
        reply_to_id BIGINT,
        created_at_ms BIGINT NOT NULL,
        edited_at_ms BIGINT
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_messages_channel_id_desc ON messages (channel_id, id DESC)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS read_states (
        user_id BIGINT NOT NULL,
        channel_id BIGINT NOT NULL,
        last_message_id BIGINT NOT NULL,
        mention_count INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (user_id, channel_id)
    )
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS dm_pairs (
        user_low_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        user_high_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        channel_id BIGINT NOT NULL UNIQUE REFERENCES channels(id) ON DELETE CASCADE,
        PRIMARY KEY (user_low_id, user_high_id)
    )
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS dm_participants (
        channel_id BIGINT NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        peer_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        PRIMARY KEY (channel_id, user_id)
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_dm_participants_user ON dm_participants (user_id, channel_id)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS message_attachments (
        id BIGINT PRIMARY KEY,
        message_id BIGINT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        filename TEXT NOT NULL,
        content_type TEXT NOT NULL,
        size_bytes BIGINT NOT NULL,
        url TEXT NOT NULL,
        is_image BOOLEAN NOT NULL DEFAULT 0
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_message_attachments_msg ON message_attachments (message_id, id ASC)
    "#,
    r#"
    CREATE TABLE IF NOT EXISTS message_reactions (
        message_id BIGINT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
        emoji TEXT NOT NULL,
        created_at_ms BIGINT NOT NULL,
        PRIMARY KEY (message_id, user_id, emoji)
    )
    "#,
    r#"
    CREATE INDEX IF NOT EXISTS idx_message_reactions_msg ON message_reactions (message_id, created_at_ms ASC)
    "#,
];

impl Storage {
    pub(crate) async fn init_schema(&self) -> Result<(), StorageError> {
        for stmt in SCHEMA_STATEMENTS {
            sqlx::query(stmt).execute(&self.pool).await?;
        }
        Ok(())
    }

    pub(crate) async fn seed_default_community(&self) -> Result<(), StorageError> {
        let existing_count: i64 = sqlx::query("SELECT COUNT(1) AS cnt FROM guilds WHERE id != 1")
            .fetch_one(&self.pool)
            .await?
            .try_get("cnt")?;

        if existing_count > 0 {
            return Ok(());
        }

        let mut tx = self.pool.begin().await?;

        let count_in_tx: i64 = sqlx::query("SELECT COUNT(1) AS cnt FROM guilds")
            .fetch_one(&mut *tx)
            .await?
            .try_get("cnt")?;

        if count_in_tx > 0 {
            tx.commit().await?;
            return Ok(());
        }

        // 1. Bot / sistema owner "rustcord"
        let bot_id = self.snowflakes.next_id();
        let now_ms = bot_id.timestamp_ms() as i64;

        sqlx::query(
            r#"
            INSERT INTO users (id, username, display_name, password_hash, avatar_color, status, created_at_ms)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(bot_id.as_i64())
        .bind("rustcord")
        .bind("Rustcord")
        .bind("!system-locked-account!")
        .bind("#DE5833")
        .bind("online")
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;

        // 2. Guild padrão "Rustcord HQ"
        let guild_id = self.snowflakes.next_id();
        sqlx::query(
            r#"
            INSERT INTO guilds (id, name, icon_initials, owner_id, created_at_ms)
            VALUES (?, ?, ?, ?, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind("Rustcord HQ")
        .bind("RH")
        .bind(bot_id.as_i64())
        .bind(guild_id.timestamp_ms() as i64)
        .execute(&mut *tx)
        .await?;

        // 3. Role @everyone (invariante Discord: role.id == guild.id) e "Core Rustacean"
        let everyone_perms = default_everyone_permissions();
        sqlx::query(
            r#"
            INSERT INTO roles (id, guild_id, name, color, hoist, position, permissions)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind(guild_id.as_i64())
        .bind("@everyone")
        .bind("#99AAB5")
        .bind(false)
        .bind(0_i32)
        .bind(everyone_perms.bits() as i64)
        .execute(&mut *tx)
        .await?;

        let core_role_id = self.snowflakes.next_id();
        sqlx::query(
            r#"
            INSERT INTO roles (id, guild_id, name, color, hoist, position, permissions)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(core_role_id.as_i64())
        .bind(guild_id.as_i64())
        .bind("Core Rustacean")
        .bind("#DE5833")
        .bind(true)
        .bind(1_i32)
        .bind(everyone_perms.bits() as i64)
        .execute(&mut *tx)
        .await?;

        // Owner membro da guild com a role destacada "Core Rustacean"
        sqlx::query(
            r#"
            INSERT INTO guild_members (guild_id, user_id, nickname, joined_at_ms)
            VALUES (?, ?, ?, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind(bot_id.as_i64())
        .bind(Option::<String>::None)
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO member_roles (guild_id, user_id, role_id)
            VALUES (?, ?, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind(bot_id.as_i64())
        .bind(core_role_id.as_i64())
        .execute(&mut *tx)
        .await?;

        // 4. Categorias e Canais (Texto + Voz)
        let cat_text_id = self.snowflakes.next_id();
        let ch_welcome_id = self.snowflakes.next_id();
        let ch_general_id = self.snowflakes.next_id();
        let ch_arch_id = self.snowflakes.next_id();
        let cat_voice_id = self.snowflakes.next_id();
        let ch_lounge_id = self.snowflakes.next_id();
        let ch_pair_id = self.snowflakes.next_id();

        let seed_channels: &[(i64, Option<i64>, i16, &str, Option<&str>, i32)] = &[
            (
                cat_text_id.as_i64(),
                None,
                ChannelKind::Category.to_i16(),
                "CANAIS DE TEXTO",
                None,
                0,
            ),
            (
                ch_welcome_id.as_i64(),
                Some(cat_text_id.as_i64()),
                ChannelKind::Text.to_i16(),
                "boas-vindas",
                Some("Boas-vindas à comunidade oficial do Rustcord HQ!"),
                1,
            ),
            (
                ch_general_id.as_i64(),
                Some(cat_text_id.as_i64()),
                ChannelKind::Text.to_i16(),
                "geral",
                Some("Bate-papo geral sobre engenharia em Rust, WebSockets e sistemas distribuídos."),
                2,
            ),
            (
                ch_arch_id.as_i64(),
                Some(cat_text_id.as_i64()),
                ChannelKind::Text.to_i16(),
                "arquitetura-rust",
                Some("Discussões sobre Tokio, Axum, SQLx zero-OFFSET, Snowflakes e RBAC bitwise."),
                3,
            ),
            (
                cat_voice_id.as_i64(),
                None,
                ChannelKind::Category.to_i16(),
                "CANAIS DE VOZ",
                None,
                4,
            ),
            (
                ch_lounge_id.as_i64(),
                Some(cat_voice_id.as_i64()),
                ChannelKind::Voice.to_i16(),
                "Lounge Geral",
                None,
                5,
            ),
            (
                ch_pair_id.as_i64(),
                Some(cat_voice_id.as_i64()),
                ChannelKind::Voice.to_i16(),
                "Pair Programming",
                None,
                6,
            ),
        ];

        for &(id, parent_id, kind, name, topic, pos) in seed_channels {
            sqlx::query(
                r#"
                INSERT INTO channels (id, guild_id, parent_id, kind, name, topic, position)
                VALUES (?, ?, ?, ?, ?, ?, ?)
                "#,
            )
            .bind(id)
            .bind(guild_id.as_i64())
            .bind(parent_id)
            .bind(kind)
            .bind(name)
            .bind(topic)
            .bind(pos)
            .execute(&mut *tx)
            .await?;
        }

        // 5. Duas mensagens iniciais de boas-vindas em #boas-vindas e #geral
        let msg_welcome_id = self.snowflakes.next_id();
        sqlx::query(
            r#"
            INSERT INTO messages (id, channel_id, guild_id, author_id, content, reply_to_id, created_at_ms, edited_at_ms)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(msg_welcome_id.as_i64())
        .bind(ch_welcome_id.as_i64())
        .bind(guild_id.as_i64())
        .bind(bot_id.as_i64())
        .bind("Bem-vindo ao **Rustcord HQ**! Este servidor roda 100% em Rust com Snowflakes de 64 bits, RBAC bitwise em nanosegundos e Gateway WebSocket zero-copy.")
        .bind(Option::<i64>::None)
        .bind(msg_welcome_id.timestamp_ms() as i64)
        .bind(Option::<i64>::None)
        .execute(&mut *tx)
        .await?;

        let msg_general_id = self.snowflakes.next_id();
        sqlx::query(
            r#"
            INSERT INTO messages (id, channel_id, guild_id, author_id, content, reply_to_id, created_at_ms, edited_at_ms)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(msg_general_id.as_i64())
        .bind(ch_general_id.as_i64())
        .bind(guild_id.as_i64())
        .bind(bot_id.as_i64())
        .bind("Olá, Rustaceans! Usem este canal para testar mensagens em tempo real, Read States e salas de voz WebRTC.")
        .bind(Option::<i64>::None)
        .bind(msg_general_id.timestamp_ms() as i64)
        .bind(Option::<i64>::None)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        info!(%guild_id, "Comunidade inicial 'Rustcord HQ' criada com sucesso");
        Ok(())
    }

    pub(crate) async fn ensure_dm_sentinel(&self) -> Result<(), StorageError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query(
            r#"
            INSERT OR IGNORE INTO users (id, username, display_name, password_hash, avatar_color, status, created_at_ms)
            VALUES (1, '__dm_system__', 'Direct Messages', '!locked!', '#5865F2', 'offline', 0)
            "#,
        )
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT OR IGNORE INTO guilds (id, name, icon_initials, owner_id, created_at_ms)
            VALUES (1, '@me', 'DM', 1, 0)
            "#,
        )
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
