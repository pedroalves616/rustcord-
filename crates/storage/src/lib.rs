mod error;
mod phase2;
mod schema;

pub use error::StorageError;
pub use phase2::PreparedAttachment;

use argon2::{Algorithm, Argon2, Params, Version};
use password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use rand_core::{OsRng, RngCore};
use rustcord_permissions::{
    compute_base_permissions, compute_channel_permissions, OverwriteKind, PermissionOverwrite,
    Permissions, RolePerm,
};
use rustcord_protocol::{
    AuthResponse, ChannelDto, ChannelKind, CreateChannelRequest, CreateGuildRequest,
    CreateMessageRequest, GuildDto, GuildMemberDto, LoginRequest, MessageDeleteDispatch,
    MessageDto, PresenceStatus, ReadStateEntry, RegisterRequest, RoleDto, UserDto,
};
use rustcord_snowflake::{Snowflake, SnowflakeGenerator};
use sha2::{Digest, Sha256};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteRow},
    Row,
};
use std::{
    collections::HashMap,
    str::FromStr,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const AVATAR_PALETTE: &[&str] = &[
    "#5865F2", "#57F287", "#FEE75C", "#EB459E", "#ED4245", "#DE5833", "#3BA55C", "#FAA61A",
];

/// Permissões padrão da role `@everyone` nas guilds do Rustcord.
pub fn default_everyone_permissions() -> Permissions {
    Permissions::VIEW_CHANNEL
        | Permissions::SEND_MESSAGES
        | Permissions::READ_MESSAGE_HISTORY
        | Permissions::ADD_REACTIONS
        | Permissions::ATTACH_FILES
        | Permissions::CONNECT
        | Permissions::SPEAK
}

/// Camada de persistência assíncrona (SQLite WAL + Snowflakes 64-bit + Argon2id + RBAC Bitwise).
#[derive(Clone)]
pub struct Storage {
    pub(crate) pool: SqlitePool,
    pub(crate) snowflakes: Arc<SnowflakeGenerator>,
}

impl Storage {
    /// Conecta ao banco SQLite (arquivo WAL ou `sqlite::memory:`), inicializa o schema
    /// com índice composto `(channel_id, id DESC)` e popula a guild inicial `"Rustcord HQ"`.
    pub async fn connect(
        db_url: &str,
        snowflakes: Arc<SnowflakeGenerator>,
    ) -> Result<Self, StorageError> {
        let connect_opts = SqliteConnectOptions::from_str(db_url)?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));

        let is_memory = db_url.contains(":memory:");
        let pool = if is_memory {
            SqlitePoolOptions::new()
                .max_connections(1)
                .min_connections(1)
                .idle_timeout(None)
                .max_lifetime(None)
                .connect_with(connect_opts)
                .await?
        } else {
            SqlitePoolOptions::new()
                .max_connections(16)
                .connect_with(connect_opts)
                .await?
        };

        let storage = Self { pool, snowflakes };
        storage.init_schema().await?;
        storage.seed_default_community().await?;
        storage.ensure_dm_sentinel().await?;
        Ok(storage)
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn snowflakes(&self) -> &Arc<SnowflakeGenerator> {
        &self.snowflakes
    }

    // =========================================================================
    // Autenticação Segura (Argon2id em spawn_blocking + Sessões SHA-256)
    // =========================================================================

    pub async fn register_user(
        &self,
        req: RegisterRequest,
    ) -> Result<(AuthResponse, GuildDto), StorageError> {
        let username = req.username.trim().to_string();
        let username_len = username.chars().count();
        if !(3..=32).contains(&username_len) {
            return Err(StorageError::Validation(
                "username must be between 3 and 32 characters".to_string(),
            ));
        }
        if username.chars().any(char::is_whitespace) {
            return Err(StorageError::Validation(
                "username cannot contain whitespace".to_string(),
            ));
        }
        if req.password.is_empty() {
            return Err(StorageError::Validation(
                "password cannot be empty".to_string(),
            ));
        }

        let existing = sqlx::query("SELECT id FROM users WHERE username = ?")
            .bind(&username)
            .fetch_optional(&self.pool)
            .await?;
        if existing.is_some() {
            return Err(StorageError::UsernameTaken);
        }

        let password_hash = hash_password_argon2id(req.password).await?;

        let user_id = self.snowflakes.next_id();
        let now_ms = user_id.timestamp_ms() as i64;
        let display_name = req
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&username)
            .to_string();
        let avatar_color = avatar_color_for(user_id).to_string();
        let (raw_token, token_hash) = generate_session_token();

        let mut tx = self.pool.begin().await?;

        let insert_res = sqlx::query(
            r#"
            INSERT INTO users (id, username, display_name, password_hash, avatar_color, status, created_at_ms)
            VALUES (?, ?, ?, ?, ?, 'online', ?)
            "#,
        )
        .bind(user_id.as_i64())
        .bind(&username)
        .bind(&display_name)
        .bind(&password_hash)
        .bind(&avatar_color)
        .bind(now_ms)
        .execute(&mut *tx)
        .await;

        if let Err(err) = insert_res {
            if let sqlx::Error::Database(ref db_err) = err {
                if db_err.message().contains("UNIQUE") {
                    return Err(StorageError::UsernameTaken);
                }
            }
            return Err(StorageError::Database(err));
        }

        let default_guild_row = sqlx::query(
            r#"
            SELECT id FROM guilds
            ORDER BY CASE WHEN name = 'Rustcord HQ' THEN 0 ELSE 1 END, id ASC
            LIMIT 1
            "#,
        )
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| StorageError::NotFound("default guild 'Rustcord HQ' not found".into()))?;

        let default_guild_id = Snowflake::new(default_guild_row.try_get::<i64, _>("id")? as u64);

        sqlx::query(
            r#"
            INSERT OR IGNORE INTO guild_members (guild_id, user_id, nickname, joined_at_ms)
            VALUES (?, ?, NULL, ?)
            "#,
        )
        .bind(default_guild_id.as_i64())
        .bind(user_id.as_i64())
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO sessions (token_hash, user_id, created_at_ms)
            VALUES (?, ?, ?)
            "#,
        )
        .bind(&token_hash)
        .bind(user_id.as_i64())
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        let default_guild = self.get_guild(default_guild_id).await?;
        let user = UserDto {
            id: user_id,
            username,
            display_name,
            avatar_color,
            status: PresenceStatus::Online,
        };

        Ok((
            AuthResponse {
                token: raw_token,
                user,
            },
            default_guild,
        ))
    }

    pub async fn login_user(&self, req: LoginRequest) -> Result<AuthResponse, StorageError> {
        let username = req.username.trim();
        if username.is_empty() || req.password.is_empty() {
            return Err(StorageError::InvalidCredentials);
        }

        let row = sqlx::query(
            r#"
            SELECT id, username, display_name, password_hash, avatar_color, status
            FROM users
            WHERE username = ?
            "#,
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(StorageError::InvalidCredentials)?;

        let stored_hash: String = row.try_get("password_hash")?;
        if stored_hash.starts_with('!') {
            return Err(StorageError::InvalidCredentials);
        }

        let user = map_user_row(&row)?;
        let valid = verify_password_argon2id(req.password, stored_hash).await?;
        if !valid {
            return Err(StorageError::InvalidCredentials);
        }

        let (raw_token, token_hash) = generate_session_token();
        let now_ms = unix_now_ms() as i64;

        sqlx::query(
            r#"
            INSERT INTO sessions (token_hash, user_id, created_at_ms)
            VALUES (?, ?, ?)
            "#,
        )
        .bind(&token_hash)
        .bind(user.id.as_i64())
        .bind(now_ms)
        .execute(&self.pool)
        .await?;

        Ok(AuthResponse {
            token: raw_token,
            user,
        })
    }

    pub async fn authenticate_token(&self, raw_token: &str) -> Result<UserDto, StorageError> {
        let trimmed = raw_token.trim();
        let clean = trimmed
            .strip_prefix("Bearer ")
            .or_else(|| trimmed.strip_prefix("bearer "))
            .unwrap_or(trimmed)
            .trim();

        if clean.is_empty() {
            return Err(StorageError::Unauthorized);
        }

        let token_hash = hash_session_token(clean);
        let row = sqlx::query(
            r#"
            SELECT u.id, u.username, u.display_name, u.avatar_color, u.status
            FROM sessions s
            JOIN users u ON u.id = s.user_id
            WHERE s.token_hash = ?
            "#,
        )
        .bind(&token_hash)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(StorageError::Unauthorized)?;

        map_user_row(&row)
    }

    pub async fn revoke_token(&self, raw_token: &str) -> Result<(), StorageError> {
        let trimmed = raw_token.trim();
        let clean = trimmed
            .strip_prefix("Bearer ")
            .or_else(|| trimmed.strip_prefix("bearer "))
            .unwrap_or(trimmed)
            .trim();
        if clean.is_empty() {
            return Ok(());
        }
        let token_hash = hash_session_token(clean);
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(&token_hash)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn get_user(&self, user_id: Snowflake) -> Result<UserDto, StorageError> {
        let row = sqlx::query(
            r#"
            SELECT id, username, display_name, avatar_color, status
            FROM users
            WHERE id = ?
            "#,
        )
        .bind(user_id.as_i64())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| StorageError::NotFound("user not found".into()))?;

        map_user_row(&row)
    }

    pub async fn update_user_status(
        &self,
        user_id: Snowflake,
        status: PresenceStatus,
    ) -> Result<(), StorageError> {
        sqlx::query("UPDATE users SET status = ? WHERE id = ?")
            .bind(status.as_str())
            .bind(user_id.as_i64())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    // =========================================================================
    // Guilds, Canais e Membros
    // =========================================================================

    pub async fn list_user_guilds(
        &self,
        user_id: Snowflake,
    ) -> Result<Vec<GuildDto>, StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT g.id
            FROM guilds g
            JOIN guild_members gm ON gm.guild_id = g.id
            WHERE gm.user_id = ?
            ORDER BY gm.joined_at_ms ASC, g.id ASC
            "#,
        )
        .bind(user_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut guilds = Vec::with_capacity(rows.len());
        for row in rows {
            let guild_id = Snowflake::new(row.try_get::<i64, _>("id")? as u64);
            guilds.push(self.get_guild(guild_id).await?);
        }
        Ok(guilds)
    }

    pub async fn get_guild(&self, guild_id: Snowflake) -> Result<GuildDto, StorageError> {
        let guild_row = sqlx::query(
            r#"
            SELECT id, name, icon_initials, owner_id
            FROM guilds
            WHERE id = ?
            "#,
        )
        .bind(guild_id.as_i64())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| StorageError::NotFound(format!("guild {guild_id} not found")))?;

        let name: String = guild_row.try_get("name")?;
        let icon_initials: String = guild_row.try_get("icon_initials")?;
        let owner_id = Snowflake::new(guild_row.try_get::<i64, _>("owner_id")? as u64);

        // Overwrites de todos os canais da guild em uma única consulta
        let ow_rows = sqlx::query(
            r#"
            SELECT co.channel_id, co.target_id, co.target_kind, co.allow_bits, co.deny_bits
            FROM channel_overwrites co
            JOIN channels c ON c.id = co.channel_id
            WHERE c.guild_id = ?
            ORDER BY co.channel_id ASC, co.target_id ASC
            "#,
        )
        .bind(guild_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut overwrites_by_channel: HashMap<Snowflake, Vec<PermissionOverwrite>> = HashMap::new();
        for row in ow_rows {
            let ch_id = Snowflake::new(row.try_get::<i64, _>("channel_id")? as u64);
            let ow = map_overwrite_row(&row)?;
            overwrites_by_channel.entry(ch_id).or_default().push(ow);
        }

        // Canais ordenados por position ASC
        let channel_rows = sqlx::query(
            r#"
            SELECT id, guild_id, parent_id, kind, name, topic, position
            FROM channels
            WHERE guild_id = ?
            ORDER BY position ASC, id ASC
            "#,
        )
        .bind(guild_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut channels = Vec::with_capacity(channel_rows.len());
        for row in channel_rows {
            let ch_id = Snowflake::new(row.try_get::<i64, _>("id")? as u64);
            let parent_id = row
                .try_get::<Option<i64>, _>("parent_id")?
                .map(|raw| Snowflake::new(raw as u64));
            let kind_raw = row.try_get::<i16, _>("kind")?;
            let overwrites = overwrites_by_channel.remove(&ch_id).unwrap_or_default();

            channels.push(ChannelDto {
                id: ch_id,
                guild_id,
                parent_id,
                kind: ChannelKind::from_i16(kind_raw),
                name: row.try_get("name")?,
                topic: row.try_get("topic")?,
                position: row.try_get("position")?,
                overwrites,
            });
        }

        // Roles ordenadas por position DESC
        let role_rows = sqlx::query(
            r#"
            SELECT id, guild_id, name, color, hoist, position, permissions
            FROM roles
            WHERE guild_id = ?
            ORDER BY position DESC, id ASC
            "#,
        )
        .bind(guild_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut roles = Vec::with_capacity(role_rows.len());
        for row in role_rows {
            let role_id = Snowflake::new(row.try_get::<i64, _>("id")? as u64);
            let raw_perms = row.try_get::<i64, _>("permissions")? as u64;
            let perms = Permissions::from_bits_truncate(raw_perms);
            roles.push(RoleDto {
                id: role_id,
                guild_id,
                name: row.try_get("name")?,
                color: row.try_get("color")?,
                hoist: row.try_get("hoist")?,
                position: row.try_get("position")?,
                permissions: perms,
                permissions_bits: perms.bits().to_string(),
            });
        }

        // Roles atribuídas por membro
        let mr_rows = sqlx::query(
            r#"
            SELECT user_id, role_id
            FROM member_roles
            WHERE guild_id = ?
            ORDER BY role_id ASC
            "#,
        )
        .bind(guild_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut roles_by_member: HashMap<Snowflake, Vec<Snowflake>> = HashMap::new();
        for row in mr_rows {
            let uid = Snowflake::new(row.try_get::<i64, _>("user_id")? as u64);
            let rid = Snowflake::new(row.try_get::<i64, _>("role_id")? as u64);
            roles_by_member.entry(uid).or_default().push(rid);
        }

        // Membros da guild
        let member_rows = sqlx::query(
            r#"
            SELECT gm.nickname, u.id, u.username, u.display_name, u.avatar_color, u.status
            FROM guild_members gm
            JOIN users u ON u.id = gm.user_id
            WHERE gm.guild_id = ?
            ORDER BY gm.joined_at_ms ASC, u.id ASC
            "#,
        )
        .bind(guild_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut members = Vec::with_capacity(member_rows.len());
        for row in member_rows {
            let user = map_user_row(&row)?;
            let role_ids = roles_by_member.remove(&user.id).unwrap_or_default();
            members.push(GuildMemberDto {
                user,
                guild_id,
                nickname: row.try_get("nickname")?,
                role_ids,
            });
        }

        Ok(GuildDto {
            id: guild_id,
            name,
            icon_initials,
            owner_id,
            channels,
            roles,
            members,
            voice_states: Vec::new(),
        })
    }

    pub async fn is_guild_member(
        &self,
        guild_id: Snowflake,
        user_id: Snowflake,
    ) -> Result<bool, StorageError> {
        let row = sqlx::query(
            "SELECT 1 FROM guild_members WHERE guild_id = ? AND user_id = ?",
        )
        .bind(guild_id.as_i64())
        .bind(user_id.as_i64())
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.is_some())
    }

    pub async fn guild_member_ids(
        &self,
        guild_id: Snowflake,
    ) -> Result<Vec<Snowflake>, StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT user_id
            FROM guild_members
            WHERE guild_id = ?
            ORDER BY joined_at_ms ASC, user_id ASC
            "#,
        )
        .bind(guild_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut ids = Vec::with_capacity(rows.len());
        for row in rows {
            ids.push(Snowflake::new(row.try_get::<i64, _>("user_id")? as u64));
        }
        Ok(ids)
    }

    pub async fn create_guild(
        &self,
        owner_id: Snowflake,
        req: CreateGuildRequest,
    ) -> Result<GuildDto, StorageError> {
        let name = req.name.trim().to_string();
        if !(1..=100).contains(&name.chars().count()) {
            return Err(StorageError::Validation(
                "guild name must be between 1 and 100 characters".to_string(),
            ));
        }

        let owner_exists = sqlx::query("SELECT 1 FROM users WHERE id = ?")
            .bind(owner_id.as_i64())
            .fetch_optional(&self.pool)
            .await?;
        if owner_exists.is_none() {
            return Err(StorageError::NotFound("owner user not found".into()));
        }

        let guild_id = self.snowflakes.next_id();
        let general_text_id = self.snowflakes.next_id();
        let general_voice_id = self.snowflakes.next_id();
        let now_ms = guild_id.timestamp_ms() as i64;
        let icon_initials = compute_icon_initials(&name);
        let everyone_perms = default_everyone_permissions();

        let mut tx = self.pool.begin().await?;

        sqlx::query(
            r#"
            INSERT INTO guilds (id, name, icon_initials, owner_id, created_at_ms)
            VALUES (?, ?, ?, ?, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind(&name)
        .bind(&icon_initials)
        .bind(owner_id.as_i64())
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;

        // Role @everyone: id == guild.id
        sqlx::query(
            r#"
            INSERT INTO roles (id, guild_id, name, color, hoist, position, permissions)
            VALUES (?, ?, '@everyone', '#99AAB5', 0, 0, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind(guild_id.as_i64())
        .bind(everyone_perms.bits() as i64)
        .execute(&mut *tx)
        .await?;

        // Canal #geral (Text)
        sqlx::query(
            r#"
            INSERT INTO channels (id, guild_id, parent_id, kind, name, topic, position)
            VALUES (?, ?, NULL, ?, 'geral', NULL, 0)
            "#,
        )
        .bind(general_text_id.as_i64())
        .bind(guild_id.as_i64())
        .bind(ChannelKind::Text.to_i16())
        .execute(&mut *tx)
        .await?;

        // Canal Geral Voz (Voice)
        sqlx::query(
            r#"
            INSERT INTO channels (id, guild_id, parent_id, kind, name, topic, position)
            VALUES (?, ?, NULL, ?, 'Geral Voz', NULL, 1)
            "#,
        )
        .bind(general_voice_id.as_i64())
        .bind(guild_id.as_i64())
        .bind(ChannelKind::Voice.to_i16())
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO guild_members (guild_id, user_id, nickname, joined_at_ms)
            VALUES (?, ?, NULL, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind(owner_id.as_i64())
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        self.get_guild(guild_id).await
    }

    pub async fn join_guild(
        &self,
        guild_id: Snowflake,
        user_id: Snowflake,
    ) -> Result<GuildDto, StorageError> {
        if guild_id == rustcord_core::DM_SENTINEL_GUILD_ID {
            return Err(StorageError::NotFound(format!("guild {guild_id} not found")));
        }
        let guild_exists = sqlx::query("SELECT 1 FROM guilds WHERE id = ?")
            .bind(guild_id.as_i64())
            .fetch_optional(&self.pool)
            .await?;
        if guild_exists.is_none() {
            return Err(StorageError::NotFound(format!("guild {guild_id} not found")));
        }

        let user_exists = sqlx::query("SELECT 1 FROM users WHERE id = ?")
            .bind(user_id.as_i64())
            .fetch_optional(&self.pool)
            .await?;
        if user_exists.is_none() {
            return Err(StorageError::NotFound(format!("user {user_id} not found")));
        }

        let now_ms = unix_now_ms() as i64;
        sqlx::query(
            r#"
            INSERT OR IGNORE INTO guild_members (guild_id, user_id, nickname, joined_at_ms)
            VALUES (?, ?, NULL, ?)
            "#,
        )
        .bind(guild_id.as_i64())
        .bind(user_id.as_i64())
        .bind(now_ms)
        .execute(&self.pool)
        .await?;

        self.get_guild(guild_id).await
    }

    pub async fn create_channel(
        &self,
        actor_id: Snowflake,
        guild_id: Snowflake,
        req: CreateChannelRequest,
    ) -> Result<ChannelDto, StorageError> {
        let perms = self
            .compute_member_guild_permissions(guild_id, actor_id)
            .await?;
        if !perms.contains(Permissions::MANAGE_CHANNELS) {
            return Err(StorageError::MissingPermissions(
                Permissions::MANAGE_CHANNELS,
            ));
        }

        let raw_name = req.name.trim();
        let cleaned_name = if req.kind == ChannelKind::Text {
            raw_name.trim_start_matches('#').trim()
        } else {
            raw_name
        };

        if !(1..=100).contains(&cleaned_name.chars().count()) {
            return Err(StorageError::Validation(
                "channel name must be between 1 and 100 characters".to_string(),
            ));
        }

        if let Some(parent_id) = req.parent_id {
            let parent_row = sqlx::query(
                "SELECT guild_id, kind FROM channels WHERE id = ?",
            )
            .bind(parent_id.as_i64())
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| StorageError::NotFound("parent category channel not found".into()))?;

            let parent_guild_id = Snowflake::new(parent_row.try_get::<i64, _>("guild_id")? as u64);
            let parent_kind = ChannelKind::from_i16(parent_row.try_get::<i16, _>("kind")?);
            if parent_guild_id != guild_id || parent_kind != ChannelKind::Category {
                return Err(StorageError::Validation(
                    "parent_id must reference a category in the same guild".to_string(),
                ));
            }
        }

        let pos_row = sqlx::query(
            "SELECT COALESCE(MAX(position), -1) + 1 AS next_pos FROM channels WHERE guild_id = ?",
        )
        .bind(guild_id.as_i64())
        .fetch_one(&self.pool)
        .await?;
        let position: i32 = pos_row.try_get("next_pos")?;

        let channel_id = self.snowflakes.next_id();
        let topic = req
            .topic
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned);

        sqlx::query(
            r#"
            INSERT INTO channels (id, guild_id, parent_id, kind, name, topic, position)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(channel_id.as_i64())
        .bind(guild_id.as_i64())
        .bind(req.parent_id.map(Snowflake::as_i64))
        .bind(req.kind.to_i16())
        .bind(cleaned_name)
        .bind(&topic)
        .bind(position)
        .execute(&self.pool)
        .await?;

        Ok(ChannelDto {
            id: channel_id,
            guild_id,
            parent_id: req.parent_id,
            kind: req.kind,
            name: cleaned_name.to_string(),
            topic,
            position,
            overwrites: Vec::new(),
        })
    }

    pub async fn get_channel_meta(
        &self,
        channel_id: Snowflake,
    ) -> Result<(ChannelDto, Snowflake), StorageError> {
        let row = sqlx::query(
            r#"
            SELECT id, guild_id, parent_id, kind, name, topic, position
            FROM channels
            WHERE id = ?
            "#,
        )
        .bind(channel_id.as_i64())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| StorageError::NotFound(format!("channel {channel_id} not found")))?;

        let guild_id = Snowflake::new(row.try_get::<i64, _>("guild_id")? as u64);
        let parent_id = row
            .try_get::<Option<i64>, _>("parent_id")?
            .map(|raw| Snowflake::new(raw as u64));
        let kind = ChannelKind::from_i16(row.try_get::<i16, _>("kind")?);

        let ow_rows = sqlx::query(
            r#"
            SELECT target_id, target_kind, allow_bits, deny_bits
            FROM channel_overwrites
            WHERE channel_id = ?
            ORDER BY target_id ASC
            "#,
        )
        .bind(channel_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut overwrites = Vec::with_capacity(ow_rows.len());
        for ow_row in ow_rows {
            overwrites.push(map_overwrite_row(&ow_row)?);
        }

        let channel = ChannelDto {
            id: channel_id,
            guild_id,
            parent_id,
            kind,
            name: row.try_get("name")?,
            topic: row.try_get("topic")?,
            position: row.try_get("position")?,
            overwrites,
        };

        Ok((channel, guild_id))
    }

    // =========================================================================
    // Motor de Permissões RBAC Bitwise Integrado ao Banco
    // =========================================================================

    pub async fn compute_member_guild_permissions(
        &self,
        guild_id: Snowflake,
        user_id: Snowflake,
    ) -> Result<Permissions, StorageError> {
        let guild_row = sqlx::query("SELECT owner_id FROM guilds WHERE id = ?")
            .bind(guild_id.as_i64())
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| StorageError::NotFound(format!("guild {guild_id} not found")))?;

        let owner_id = Snowflake::new(guild_row.try_get::<i64, _>("owner_id")? as u64);
        if user_id == owner_id {
            return Ok(Permissions::all());
        }

        if !self.is_guild_member(guild_id, user_id).await? {
            return Ok(Permissions::empty());
        }

        let (guild_roles, member_role_ids) =
            self.load_roles_and_member_roles(guild_id, user_id).await?;

        Ok(compute_base_permissions(
            user_id,
            guild_id,
            owner_id,
            &member_role_ids,
            &guild_roles,
        ))
    }

    pub async fn compute_member_channel_permissions(
        &self,
        channel_id: Snowflake,
        user_id: Snowflake,
    ) -> Result<(Snowflake, ChannelKind, Permissions), StorageError> {
        let row = sqlx::query(
            r#"
            SELECT c.guild_id, c.kind, g.owner_id
            FROM channels c
            JOIN guilds g ON g.id = c.guild_id
            WHERE c.id = ?
            "#,
        )
        .bind(channel_id.as_i64())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| StorageError::NotFound(format!("channel {channel_id} not found")))?;

        let guild_id = Snowflake::new(row.try_get::<i64, _>("guild_id")? as u64);
        let kind = ChannelKind::from_i16(row.try_get::<i16, _>("kind")?);
        let owner_id = Snowflake::new(row.try_get::<i64, _>("owner_id")? as u64);

        if kind == ChannelKind::Dm {
            let dm_row = sqlx::query(
                "SELECT 1 FROM dm_participants WHERE channel_id = ? AND user_id = ?",
            )
            .bind(channel_id.as_i64())
            .bind(user_id.as_i64())
            .fetch_optional(&self.pool)
            .await?;
            let perms = if dm_row.is_some() {
                default_everyone_permissions()
            } else {
                Permissions::empty()
            };
            return Ok((rustcord_core::DM_SENTINEL_GUILD_ID, ChannelKind::Dm, perms));
        }

        if user_id == owner_id {
            return Ok((guild_id, kind, Permissions::all()));
        }

        if !self.is_guild_member(guild_id, user_id).await? {
            return Ok((guild_id, kind, Permissions::empty()));
        }

        let (guild_roles, member_role_ids) =
            self.load_roles_and_member_roles(guild_id, user_id).await?;

        let base_perms = compute_base_permissions(
            user_id,
            guild_id,
            owner_id,
            &member_role_ids,
            &guild_roles,
        );

        let ow_rows = sqlx::query(
            r#"
            SELECT target_id, target_kind, allow_bits, deny_bits
            FROM channel_overwrites
            WHERE channel_id = ?
            "#,
        )
        .bind(channel_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut overwrites = Vec::with_capacity(ow_rows.len());
        for ow_row in ow_rows {
            overwrites.push(map_overwrite_row(&ow_row)?);
        }

        let effective = compute_channel_permissions(
            base_perms,
            user_id,
            guild_id,
            &member_role_ids,
            &overwrites,
        );

        Ok((guild_id, kind, effective))
    }

    /// Define ou atualiza um Channel Permission Overwrite validando `MANAGE_ROLES` / `MANAGE_CHANNELS`
    /// e prevenindo escalada de privilégio (não-admins só podem conceder bits que já possuem).
    pub async fn upsert_channel_overwrite(
        &self,
        actor_id: Snowflake,
        channel_id: Snowflake,
        overwrite: PermissionOverwrite,
    ) -> Result<(), StorageError> {
        let (_guild_id, _kind, actor_perms) = self
            .compute_member_channel_permissions(channel_id, actor_id)
            .await?;

        if !actor_perms.intersects(Permissions::MANAGE_ROLES | Permissions::MANAGE_CHANNELS) {
            return Err(StorageError::MissingPermissions(Permissions::MANAGE_ROLES));
        }

        if !actor_perms.contains(Permissions::ADMINISTRATOR)
            && !actor_perms.contains(overwrite.allow)
        {
            return Err(StorageError::MissingPermissions(
                overwrite.allow.difference(actor_perms),
            ));
        }

        let target_kind: i16 = match overwrite.kind {
            OverwriteKind::Role => 0,
            OverwriteKind::Member => 1,
        };

        sqlx::query(
            r#"
            INSERT INTO channel_overwrites (channel_id, target_id, target_kind, allow_bits, deny_bits)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT(channel_id, target_id) DO UPDATE SET
                target_kind = excluded.target_kind,
                allow_bits = excluded.allow_bits,
                deny_bits = excluded.deny_bits
            "#,
        )
        .bind(channel_id.as_i64())
        .bind(overwrite.target_id.as_i64())
        .bind(target_kind)
        .bind(overwrite.allow.bits() as i64)
        .bind(overwrite.deny.bits() as i64)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    async fn load_roles_and_member_roles(
        &self,
        guild_id: Snowflake,
        user_id: Snowflake,
    ) -> Result<(Vec<RolePerm>, Vec<Snowflake>), StorageError> {
        let role_rows = sqlx::query(
            "SELECT id, position, permissions FROM roles WHERE guild_id = ?",
        )
        .bind(guild_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut guild_roles = Vec::with_capacity(role_rows.len());
        for r in role_rows {
            let id = Snowflake::new(r.try_get::<i64, _>("id")? as u64);
            let position: i32 = r.try_get("position")?;
            let bits = r.try_get::<i64, _>("permissions")? as u64;
            guild_roles.push(RolePerm {
                id,
                position,
                permissions: Permissions::from_bits_truncate(bits),
            });
        }

        let mr_rows = sqlx::query(
            "SELECT role_id FROM member_roles WHERE guild_id = ? AND user_id = ?",
        )
        .bind(guild_id.as_i64())
        .bind(user_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut member_role_ids = Vec::with_capacity(mr_rows.len());
        for mr in mr_rows {
            member_role_ids.push(Snowflake::new(mr.try_get::<i64, _>("role_id")? as u64));
        }

        Ok((guild_roles, member_role_ids))
    }

    // =========================================================================
    // Mensagens com Cursor Snowflake (ZERO OFFSET!)
    // =========================================================================

    pub async fn create_message(
        &self,
        author_id: Snowflake,
        channel_id: Snowflake,
        req: CreateMessageRequest,
    ) -> Result<MessageDto, StorageError> {
        self.create_message_with_attachments(author_id, channel_id, req, Vec::new())
            .await
    }

    pub async fn list_messages(
        &self,
        actor_id: Snowflake,
        channel_id: Snowflake,
        before: Option<Snowflake>,
        after: Option<Snowflake>,
        limit: u32,
    ) -> Result<Vec<MessageDto>, StorageError> {
        let (_guild_id, _kind, perms) = self
            .compute_member_channel_permissions(channel_id, actor_id)
            .await?;

        let required = Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY;
        if !perms.contains(required) {
            return Err(StorageError::MissingPermissions(required));
        }

        let clamped_limit = if limit == 0 {
            50_i64
        } else {
            limit.clamp(1, 100) as i64
        };

        let (rows, needs_reverse) = match (before, after) {
            (None, Some(after_id)) => {
                let fetched = sqlx::query(
                    r#"
                    SELECT m.id, m.channel_id, m.guild_id, m.content, m.reply_to_id,
                           m.created_at_ms, m.edited_at_ms,
                           u.id AS author_id, u.username, u.display_name, u.avatar_color, u.status
                    FROM messages m
                    JOIN users u ON u.id = m.author_id
                    WHERE m.channel_id = ? AND m.id > ?
                    ORDER BY m.id ASC
                    LIMIT ?
                    "#,
                )
                .bind(channel_id.as_i64())
                .bind(after_id.as_i64())
                .bind(clamped_limit)
                .fetch_all(&self.pool)
                .await?;
                (fetched, false)
            }
            (Some(before_id), Some(after_id)) => {
                let fetched = sqlx::query(
                    r#"
                    SELECT m.id, m.channel_id, m.guild_id, m.content, m.reply_to_id,
                           m.created_at_ms, m.edited_at_ms,
                           u.id AS author_id, u.username, u.display_name, u.avatar_color, u.status
                    FROM messages m
                    JOIN users u ON u.id = m.author_id
                    WHERE m.channel_id = ? AND m.id < ? AND m.id > ?
                    ORDER BY m.id DESC
                    LIMIT ?
                    "#,
                )
                .bind(channel_id.as_i64())
                .bind(before_id.as_i64())
                .bind(after_id.as_i64())
                .bind(clamped_limit)
                .fetch_all(&self.pool)
                .await?;
                (fetched, true)
            }
            (Some(before_id), None) => {
                let fetched = sqlx::query(
                    r#"
                    SELECT m.id, m.channel_id, m.guild_id, m.content, m.reply_to_id,
                           m.created_at_ms, m.edited_at_ms,
                           u.id AS author_id, u.username, u.display_name, u.avatar_color, u.status
                    FROM messages m
                    JOIN users u ON u.id = m.author_id
                    WHERE m.channel_id = ? AND m.id < ?
                    ORDER BY m.id DESC
                    LIMIT ?
                    "#,
                )
                .bind(channel_id.as_i64())
                .bind(before_id.as_i64())
                .bind(clamped_limit)
                .fetch_all(&self.pool)
                .await?;
                (fetched, true)
            }
            (None, None) => {
                let fetched = sqlx::query(
                    r#"
                    SELECT m.id, m.channel_id, m.guild_id, m.content, m.reply_to_id,
                           m.created_at_ms, m.edited_at_ms,
                           u.id AS author_id, u.username, u.display_name, u.avatar_color, u.status
                    FROM messages m
                    JOIN users u ON u.id = m.author_id
                    WHERE m.channel_id = ?
                    ORDER BY m.id DESC
                    LIMIT ?
                    "#,
                )
                .bind(channel_id.as_i64())
                .bind(clamped_limit)
                .fetch_all(&self.pool)
                .await?;
                (fetched, true)
            }
        };

        let mut messages = Vec::with_capacity(rows.len());
        for row in rows {
            messages.push(map_message_row(&row)?);
        }

        if needs_reverse {
            messages.reverse();
        }

        self.hydrate_messages_extras(&mut messages).await?;

        Ok(messages)
    }

    pub async fn delete_message(
        &self,
        actor_id: Snowflake,
        channel_id: Snowflake,
        message_id: Snowflake,
    ) -> Result<MessageDeleteDispatch, StorageError> {
        let (guild_id, _kind, perms) = self
            .compute_member_channel_permissions(channel_id, actor_id)
            .await?;

        let msg_row = sqlx::query(
            "SELECT author_id FROM messages WHERE id = ? AND channel_id = ?",
        )
        .bind(message_id.as_i64())
        .bind(channel_id.as_i64())
        .fetch_optional(&self.pool)
        .await?
        .ok_or_else(|| StorageError::NotFound(format!("message {message_id} not found")))?;

        let msg_author_id = Snowflake::new(msg_row.try_get::<i64, _>("author_id")? as u64);

        if msg_author_id == actor_id {
            if !perms.contains(Permissions::VIEW_CHANNEL) {
                return Err(StorageError::MissingPermissions(Permissions::VIEW_CHANNEL));
            }
        } else if !perms.contains(Permissions::MANAGE_MESSAGES) {
            return Err(StorageError::MissingPermissions(
                Permissions::MANAGE_MESSAGES,
            ));
        }

        sqlx::query("DELETE FROM messages WHERE id = ? AND channel_id = ?")
            .bind(message_id.as_i64())
            .bind(channel_id.as_i64())
            .execute(&self.pool)
            .await?;

        Ok(MessageDeleteDispatch {
            id: message_id,
            channel_id,
            guild_id,
        })
    }

    // =========================================================================
    // Read States
    // =========================================================================

    pub async fn get_user_read_states(
        &self,
        user_id: Snowflake,
    ) -> Result<Vec<ReadStateEntry>, StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT channel_id, last_message_id, mention_count
            FROM read_states
            WHERE user_id = ?
            ORDER BY channel_id ASC
            "#,
        )
        .bind(user_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut states = Vec::with_capacity(rows.len());
        for row in rows {
            let channel_id = Snowflake::new(row.try_get::<i64, _>("channel_id")? as u64);
            let last_message_id = Snowflake::new(row.try_get::<i64, _>("last_message_id")? as u64);
            let mention_raw = row.try_get::<i32, _>("mention_count")?;
            states.push(ReadStateEntry {
                channel_id,
                last_message_id,
                mention_count: mention_raw.max(0) as u32,
            });
        }
        Ok(states)
    }

    pub async fn upsert_read_states_batch(
        &self,
        entries: &[(Snowflake, ReadStateEntry)],
    ) -> Result<(), StorageError> {
        if entries.is_empty() {
            return Ok(());
        }

        let mut tx = self.pool.begin().await?;
        for (user_id, entry) in entries {
            sqlx::query(
                r#"
                INSERT INTO read_states (user_id, channel_id, last_message_id, mention_count)
                VALUES (?, ?, ?, ?)
                ON CONFLICT(user_id, channel_id) DO UPDATE SET
                    last_message_id = MAX(read_states.last_message_id, excluded.last_message_id),
                    mention_count = excluded.mention_count
                "#,
            )
            .bind(user_id.as_i64())
            .bind(entry.channel_id.as_i64())
            .bind(entry.last_message_id.as_i64())
            .bind(entry.mention_count as i32)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

// =============================================================================
// Utilitários Internos de Criptografia e Mapeamento SQLx
// =============================================================================

async fn hash_password_argon2id(password: String) -> Result<String, StorageError> {
    tokio::task::spawn_blocking(move || {
        let mut salt_bytes = [0u8; 16];
        let mut rng = OsRng;
        rng.fill_bytes(&mut salt_bytes);

        let salt = SaltString::encode_b64(&salt_bytes)
            .map_err(|e| StorageError::Internal(format!("salt encoding failed: {e}")))?;

        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default());
        let phc = argon2
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| StorageError::Internal(format!("argon2id hash failed: {e}")))?
            .to_string();

        Ok(phc)
    })
    .await
    .map_err(|e| StorageError::Internal(format!("argon2id task join error: {e}")))?
}

async fn verify_password_argon2id(
    password: String,
    password_hash_phc: String,
) -> Result<bool, StorageError> {
    tokio::task::spawn_blocking(move || {
        let parsed = PasswordHash::new(&password_hash_phc)
            .map_err(|e| StorageError::Internal(format!("invalid password hash format: {e}")))?;

        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::default());
        Ok(argon2
            .verify_password(password.as_bytes(), &parsed)
            .is_ok())
    })
    .await
    .map_err(|e| StorageError::Internal(format!("argon2id task join error: {e}")))?
}

fn generate_session_token() -> (String, String) {
    let mut raw_bytes = [0u8; 32];
    let mut rng = OsRng;
    rng.fill_bytes(&mut raw_bytes);
    let raw_token = hex::encode(raw_bytes);
    let token_hash = hash_session_token(&raw_token);
    (raw_token, token_hash)
}

fn hash_session_token(raw_token: &str) -> String {
    let digest = Sha256::digest(raw_token.as_bytes());
    hex::encode(digest)
}

fn avatar_color_for(id: Snowflake) -> &'static str {
    let idx = (id.as_u64() as usize) % AVATAR_PALETTE.len();
    AVATAR_PALETTE[idx]
}

fn compute_icon_initials(name: &str) -> String {
    let mut initials = String::new();
    for word in name.split_whitespace() {
        if let Some(ch) = word.chars().find(|c| c.is_alphanumeric()) {
            for upper in ch.to_uppercase() {
                initials.push(upper);
            }
            if initials.chars().count() >= 2 {
                break;
            }
        }
    }

    if initials.is_empty() {
        "RC".to_string()
    } else {
        initials
    }
}

pub(crate) fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before UNIX_EPOCH")
        .as_millis() as u64
}

pub(crate) fn map_user_row(row: &SqliteRow) -> Result<UserDto, StorageError> {
    let id = Snowflake::new(row.try_get::<i64, _>("id")? as u64);
    let status_raw: String = row.try_get("status")?;
    Ok(UserDto {
        id,
        username: row.try_get("username")?,
        display_name: row.try_get("display_name")?,
        avatar_color: row.try_get("avatar_color")?,
        status: PresenceStatus::from_str_lossy(&status_raw),
    })
}

fn map_overwrite_row(row: &SqliteRow) -> Result<PermissionOverwrite, StorageError> {
    let target_id = Snowflake::new(row.try_get::<i64, _>("target_id")? as u64);
    let kind_raw = row.try_get::<i16, _>("target_kind")?;
    let kind = if kind_raw == 1 {
        OverwriteKind::Member
    } else {
        OverwriteKind::Role
    };
    let allow_bits = row.try_get::<i64, _>("allow_bits")? as u64;
    let deny_bits = row.try_get::<i64, _>("deny_bits")? as u64;
    Ok(PermissionOverwrite {
        target_id,
        kind,
        allow: Permissions::from_bits_truncate(allow_bits),
        deny: Permissions::from_bits_truncate(deny_bits),
    })
}

pub(crate) fn map_message_row(row: &SqliteRow) -> Result<MessageDto, StorageError> {
    let id = Snowflake::new(row.try_get::<i64, _>("id")? as u64);
    let channel_id = Snowflake::new(row.try_get::<i64, _>("channel_id")? as u64);
    let guild_id = Snowflake::new(row.try_get::<i64, _>("guild_id")? as u64);
    let author_id = Snowflake::new(row.try_get::<i64, _>("author_id")? as u64);
    let status_raw: String = row.try_get("status")?;
    let reply_to_id = row
        .try_get::<Option<i64>, _>("reply_to_id")?
        .map(|raw| Snowflake::new(raw as u64));
    let timestamp_ms = row.try_get::<i64, _>("created_at_ms")? as u64;
    let edited_at_ms = row
        .try_get::<Option<i64>, _>("edited_at_ms")?
        .map(|raw| raw as u64);

    Ok(MessageDto {
        id,
        channel_id,
        guild_id,
        author: UserDto {
            id: author_id,
            username: row.try_get("username")?,
            display_name: row.try_get("display_name")?,
            avatar_color: row.try_get("avatar_color")?,
            status: PresenceStatus::from_str_lossy(&status_raw),
        },
        content: row.try_get("content")?,
        reply_to_id,
        timestamp_ms,
        edited_at_ms,
        nonce: None,
        attachments: Vec::new(),
        reactions: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn setup_memory_storage() -> Storage {
        let snowflakes = Arc::new(SnowflakeGenerator::new(1, 1));
        Storage::connect("sqlite::memory:", snowflakes)
            .await
            .expect("sqlite::memory: storage should initialize")
    }

    #[tokio::test]
    async fn seed_creates_rustcord_hq_roles_channels_and_welcome_messages() {
        let storage = setup_memory_storage().await;

        let (auth, guild) = storage
            .register_user(RegisterRequest {
                username: "ferris".to_string(),
                display_name: Some("Ferris the Crab".to_string()),
                password: "crab-password-42".to_string(),
            })
            .await
            .expect("register_user should succeed");

        assert_eq!(guild.name, "Rustcord HQ");
        assert_eq!(guild.icon_initials, "RH");

        // Role @everyone (id == guild.id) e "Core Rustacean" (hoist = true, #DE5833) ordenadas position DESC
        assert_eq!(guild.roles.len(), 2);
        assert_eq!(guild.roles[0].name, "Core Rustacean");
        assert!(guild.roles[0].hoist);
        assert_eq!(guild.roles[0].color, "#DE5833");
        assert_eq!(guild.roles[1].id, guild.id);
        assert_eq!(guild.roles[1].name, "@everyone");

        let channel_names: Vec<&str> = guild.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            channel_names,
            vec![
                "CANAIS DE TEXTO",
                "boas-vindas",
                "geral",
                "arquitetura-rust",
                "CANAIS DE VOZ",
                "Lounge Geral",
                "Pair Programming",
            ]
        );

        let welcome_ch = guild
            .channels
            .iter()
            .find(|c| c.name == "boas-vindas")
            .unwrap();
        let general_ch = guild.channels.iter().find(|c| c.name == "geral").unwrap();

        let welcome_msgs = storage
            .list_messages(auth.user.id, welcome_ch.id, None, None, 50)
            .await
            .unwrap();
        let general_msgs = storage
            .list_messages(auth.user.id, general_ch.id, None, None, 50)
            .await
            .unwrap();

        assert_eq!(welcome_msgs.len(), 1);
        assert_eq!(general_msgs.len(), 1);
        assert_eq!(welcome_msgs[0].author.username, "rustcord");
    }

    #[tokio::test]
    async fn register_login_and_token_authentication_flow() {
        let storage = setup_memory_storage().await;

        // Valida username curto (< 3 chars)
        let short_err = storage
            .register_user(RegisterRequest {
                username: "ab".to_string(),
                display_name: None,
                password: "valid-password".to_string(),
            })
            .await
            .unwrap_err();
        assert!(matches!(short_err, StorageError::Validation(_)));

        let (reg_auth, default_guild) = storage
            .register_user(RegisterRequest {
                username: "alice".to_string(),
                display_name: Some("Alice Rust".to_string()),
                password: "super-secret-argon2id".to_string(),
            })
            .await
            .unwrap();

        assert_eq!(reg_auth.token.len(), 64);
        assert!(storage
            .is_guild_member(default_guild.id, reg_auth.user.id)
            .await
            .unwrap());

        // Username duplicado (case-insensitive)
        let dup_err = storage
            .register_user(RegisterRequest {
                username: "ALICE".to_string(),
                display_name: None,
                password: "another-password".to_string(),
            })
            .await
            .unwrap_err();
        assert!(matches!(dup_err, StorageError::UsernameTaken));

        // Login com senha incorreta
        let bad_login = storage
            .login_user(LoginRequest {
                username: "alice".to_string(),
                password: "wrong-password".to_string(),
            })
            .await
            .unwrap_err();
        assert!(matches!(bad_login, StorageError::InvalidCredentials));

        // Login válido + autenticação via SHA-256
        let login_auth = storage
            .login_user(LoginRequest {
                username: "alice".to_string(),
                password: "super-secret-argon2id".to_string(),
            })
            .await
            .unwrap();
        assert_ne!(login_auth.token, reg_auth.token);

        let authed_user = storage.authenticate_token(&login_auth.token).await.unwrap();
        assert_eq!(authed_user.id, reg_auth.user.id);
        assert_eq!(authed_user.display_name, "Alice Rust");

        let invalid_tok = storage.authenticate_token("deadbeef").await.unwrap_err();
        assert!(matches!(invalid_tok, StorageError::Unauthorized));
    }

    #[tokio::test]
    async fn cursor_pagination_before_and_after_without_offset() {
        let storage = setup_memory_storage().await;

        let (auth, _) = storage
            .register_user(RegisterRequest {
                username: "paginator".to_string(),
                display_name: None,
                password: "password123".to_string(),
            })
            .await
            .unwrap();

        let custom_guild = storage
            .create_guild(
                auth.user.id,
                CreateGuildRequest {
                    name: "Cursor Lab".to_string(),
                },
            )
            .await
            .unwrap();
        let text_ch = custom_guild
            .channels
            .iter()
            .find(|c| c.kind == ChannelKind::Text)
            .unwrap();

        let mut sent_ids = Vec::new();
        for idx in 1..=7 {
            let msg = storage
                .create_message(
                    auth.user.id,
                    text_ch.id,
                    CreateMessageRequest {
                        content: format!("msg-{idx}"),
                        reply_to_id: None,
                        nonce: Some(format!("nonce-{idx}")),
                        attachments: Vec::new(),
                    },
                )
                .await
                .unwrap();
            sent_ids.push(msg.id);
        }

        // Página mais recente (limit = 3 -> msg 5, 6, 7 em ordem cronológica crescente)
        let page1 = storage
            .list_messages(auth.user.id, text_ch.id, None, None, 3)
            .await
            .unwrap();
        let page1_ids: Vec<Snowflake> = page1.iter().map(|m| m.id).collect();
        assert_eq!(page1_ids, vec![sent_ids[4], sent_ids[5], sent_ids[6]]);

        // Scroll para cima: before = page1[0].id -> msg 2, 3, 4
        let page2 = storage
            .list_messages(auth.user.id, text_ch.id, Some(page1[0].id), None, 3)
            .await
            .unwrap();
        let page2_ids: Vec<Snowflake> = page2.iter().map(|m| m.id).collect();
        assert_eq!(page2_ids, vec![sent_ids[1], sent_ids[2], sent_ids[3]]);

        // Última página para cima: before = page2[0].id -> msg 1
        let page3 = storage
            .list_messages(auth.user.id, text_ch.id, Some(page2[0].id), None, 3)
            .await
            .unwrap();
        assert_eq!(page3.len(), 1);
        assert_eq!(page3[0].id, sent_ids[0]);

        // Cursor after: buscando mensagens após msg 2 com limit = 2 -> msg 3, 4
        let forward = storage
            .list_messages(auth.user.id, text_ch.id, None, Some(sent_ids[1]), 2)
            .await
            .unwrap();
        let forward_ids: Vec<Snowflake> = forward.iter().map(|m| m.id).collect();
        assert_eq!(forward_ids, vec![sent_ids[2], sent_ids[3]]);
    }

    #[tokio::test]
    async fn rbac_enforces_missing_permissions_and_channel_overwrites() {
        let storage = setup_memory_storage().await;

        let (owner_auth, hq_guild) = storage
            .register_user(RegisterRequest {
                username: "owner_user".to_string(),
                display_name: None,
                password: "password123".to_string(),
            })
            .await
            .unwrap();

        let (member_auth, _) = storage
            .register_user(RegisterRequest {
                username: "regular_member".to_string(),
                display_name: None,
                password: "password123".to_string(),
            })
            .await
            .unwrap();

        // Em "Rustcord HQ", owner é o bot "rustcord", então usuário comum não tem MANAGE_CHANNELS
        let forbidden_ch = storage
            .create_channel(
                member_auth.user.id,
                hq_guild.id,
                CreateChannelRequest {
                    name: "hacked-channel".to_string(),
                    kind: ChannelKind::Text,
                    parent_id: None,
                    topic: None,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(
            forbidden_ch,
            StorageError::MissingPermissions(p) if p.contains(Permissions::MANAGE_CHANNELS)
        ));

        // Cria uma guild própria onde owner_user é dono
        let guild = storage
            .create_guild(
                owner_auth.user.id,
                CreateGuildRequest {
                    name: "RBAC Fortress".to_string(),
                },
            )
            .await
            .unwrap();

        let announcements = storage
            .create_channel(
                owner_auth.user.id,
                guild.id,
                CreateChannelRequest {
                    name: "#avisos".to_string(),
                    kind: ChannelKind::Text,
                    parent_id: None,
                    topic: Some("Somente leitura para membros".to_string()),
                },
            )
            .await
            .unwrap();
        assert_eq!(announcements.name, "avisos");

        // Antes de entrar na guild, regular_member não pode ler nem enviar mensagens
        let outsider_err = storage
            .list_messages(member_auth.user.id, announcements.id, None, None, 20)
            .await
            .unwrap_err();
        assert!(matches!(outsider_err, StorageError::MissingPermissions(_)));

        storage
            .join_guild(guild.id, member_auth.user.id)
            .await
            .unwrap();

        let owner_msg = storage
            .create_message(
                owner_auth.user.id,
                announcements.id,
                CreateMessageRequest {
                    content: "Comunicado oficial".to_string(),
                    reply_to_id: None,
                    nonce: None,
                    attachments: Vec::new(),
                },
            )
            .await
            .unwrap();

        // Membro comum não pode deletar mensagem de outro usuário sem MANAGE_MESSAGES
        let del_err = storage
            .delete_message(member_auth.user.id, announcements.id, owner_msg.id)
            .await
            .unwrap_err();
        assert!(matches!(
            del_err,
            StorageError::MissingPermissions(p) if p.contains(Permissions::MANAGE_MESSAGES)
        ));

        // Overwrite @everyone negando SEND_MESSAGES em #avisos
        storage
            .upsert_channel_overwrite(
                owner_auth.user.id,
                announcements.id,
                PermissionOverwrite {
                    target_id: guild.id,
                    kind: OverwriteKind::Role,
                    allow: Permissions::empty(),
                    deny: Permissions::SEND_MESSAGES,
                },
            )
            .await
            .unwrap();

        // Membro bloqueado de enviar mensagens, mas Owner bypassa overwrite deny
        let send_denied = storage
            .create_message(
                member_auth.user.id,
                announcements.id,
                CreateMessageRequest {
                    content: "Tentando postar em canal somente leitura".to_string(),
                    reply_to_id: None,
                    nonce: None,
                    attachments: Vec::new(),
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(send_denied, StorageError::MissingPermissions(_)));

        storage
            .create_message(
                owner_auth.user.id,
                announcements.id,
                CreateMessageRequest {
                    content: "Owner ignora deny!".to_string(),
                    reply_to_id: None,
                    nonce: None,
                    attachments: Vec::new(),
                },
            )
            .await
            .expect("guild owner must bypass channel deny overwrites");

        // Overwrite negando VIEW_CHANNEL bloqueia até leitura de histórico
        storage
            .upsert_channel_overwrite(
                owner_auth.user.id,
                announcements.id,
                PermissionOverwrite {
                    target_id: member_auth.user.id,
                    kind: OverwriteKind::Member,
                    allow: Permissions::empty(),
                    deny: Permissions::VIEW_CHANNEL,
                },
            )
            .await
            .unwrap();

        let view_denied = storage
            .list_messages(member_auth.user.id, announcements.id, None, None, 20)
            .await
            .unwrap_err();
        assert!(matches!(view_denied, StorageError::MissingPermissions(_)));
    }

    #[tokio::test]
    async fn read_states_monotonic_batch_upsert() {
        let storage = setup_memory_storage().await;

        let (auth, guild) = storage
            .register_user(RegisterRequest {
                username: "reader".to_string(),
                display_name: None,
                password: "password123".to_string(),
            })
            .await
            .unwrap();

        let general_ch = guild.channels.iter().find(|c| c.name == "geral").unwrap();

        let m1 = storage
            .create_message(
                auth.user.id,
                general_ch.id,
                CreateMessageRequest {
                    content: "primeira".to_string(),
                    reply_to_id: None,
                    nonce: None,
                    attachments: Vec::new(),
                },
            )
            .await
            .unwrap();
        let m2 = storage
            .create_message(
                auth.user.id,
                general_ch.id,
                CreateMessageRequest {
                    content: "segunda".to_string(),
                    reply_to_id: None,
                    nonce: None,
                    attachments: Vec::new(),
                },
            )
            .await
            .unwrap();

        // Tentar regredir last_message_id para m1 mantém m2 via MAX(...)
        storage
            .upsert_read_states_batch(&[(
                auth.user.id,
                ReadStateEntry {
                    channel_id: general_ch.id,
                    last_message_id: m1.id,
                    mention_count: 3,
                },
            )])
            .await
            .unwrap();

        let states = storage.get_user_read_states(auth.user.id).await.unwrap();
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].channel_id, general_ch.id);
        assert_eq!(states[0].last_message_id, m2.id);
        assert_eq!(states[0].mention_count, 3);
    }
}
