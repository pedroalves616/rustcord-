use rustcord_core::Permissions;
use rustcord_protocol::{
    AttachmentDto, ChannelKind, CreateMessageRequest, DmChannelDto, MessageDto,
    MessageReactionsUpdateDispatch, ReactionGroupDto, UserDto,
};
use rustcord_snowflake::Snowflake;
use sqlx::Row;

#[derive(Debug, Clone)]
pub struct PreparedAttachment {
    pub id: Snowflake,
    pub filename: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub url: String,
    pub is_image: bool,
}

impl crate::Storage {
    pub async fn dm_participant_ids(
        &self,
        channel_id: Snowflake,
    ) -> Result<Vec<Snowflake>, crate::StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT user_id FROM dm_participants WHERE channel_id = ? ORDER BY user_id ASC
            "#,
        )
        .bind(channel_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut ids = Vec::with_capacity(rows.len());
        for r in rows {
            let raw: i64 = r.try_get("user_id")?;
            ids.push(Snowflake::new(raw as u64));
        }
        Ok(ids)
    }

    pub async fn create_message_with_attachments(
        &self,
        author_id: Snowflake,
        channel_id: Snowflake,
        req: CreateMessageRequest,
        attachments: Vec<PreparedAttachment>,
    ) -> Result<MessageDto, crate::StorageError> {
        let (guild_id, kind, perms) = self
            .compute_member_channel_permissions(channel_id, author_id)
            .await?;

        if !perms.contains(Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES) {
            return Err(crate::StorageError::MissingPermissions(
                Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES,
            ));
        }

        if kind != ChannelKind::Text && kind != ChannelKind::Dm {
            return Err(crate::StorageError::Validation(
                "cannot send message in this channel type".into(),
            ));
        }

        if !attachments.is_empty() && !perms.contains(Permissions::ATTACH_FILES) {
            return Err(crate::StorageError::MissingPermissions(
                Permissions::ATTACH_FILES,
            ));
        }

        let parsed = rustcord_core::MessageContent::parse_with_attachments(
            &req.content,
            !attachments.is_empty(),
        )
        .map_err(|e| crate::StorageError::Validation(e.to_string()))?;
        let content = parsed.into_inner();

        let msg_id = self.snowflakes.next_id();
        let timestamp_ms = msg_id.timestamp_ms();
        let now_ms = timestamp_ms as i64;

        let mut tx = self.pool.begin().await?;

        sqlx::query(
            r#"
            INSERT INTO messages (id, channel_id, guild_id, author_id, content, reply_to_id, created_at_ms, edited_at_ms)
            VALUES (?, ?, ?, ?, ?, ?, ?, NULL)
            "#,
        )
        .bind(msg_id.as_i64())
        .bind(channel_id.as_i64())
        .bind(guild_id.as_i64())
        .bind(author_id.as_i64())
        .bind(&content)
        .bind(req.reply_to_id.map(|s| s.as_i64()))
        .bind(now_ms)
        .execute(&mut *tx)
        .await?;

        let mut att_dtos = Vec::with_capacity(attachments.len());
        for att in attachments {
            sqlx::query(
                r#"
                INSERT INTO message_attachments (id, message_id, filename, content_type, size_bytes, url, is_image)
                VALUES (?, ?, ?, ?, ?, ?, ?)
                "#,
            )
            .bind(att.id.as_i64())
            .bind(msg_id.as_i64())
            .bind(&att.filename)
            .bind(&att.content_type)
            .bind(att.size_bytes as i64)
            .bind(&att.url)
            .bind(att.is_image)
            .execute(&mut *tx)
            .await?;

            att_dtos.push(AttachmentDto {
                id: att.id,
                filename: att.filename,
                content_type: att.content_type,
                size_bytes: att.size_bytes,
                url: att.url,
                is_image: att.is_image,
            });
        }

        // Upsert read state
        sqlx::query(
            r#"
            INSERT INTO read_states (user_id, channel_id, last_message_id, mention_count)
            VALUES (?, ?, ?, 0)
            ON CONFLICT(user_id, channel_id) DO UPDATE SET last_message_id = excluded.last_message_id
            "#,
        )
        .bind(author_id.as_i64())
        .bind(channel_id.as_i64())
        .bind(msg_id.as_i64())
        .execute(&mut *tx)
        .await?;

        let author_row = sqlx::query(
            r#"
            SELECT id, username, display_name, avatar_color, status FROM users WHERE id = ?
            "#,
        )
        .bind(author_id.as_i64())
        .fetch_one(&mut *tx)
        .await?;

        let author = crate::map_user_row(&author_row)?;

        tx.commit().await?;

        Ok(MessageDto {
            id: msg_id,
            channel_id,
            guild_id,
            author,
            content,
            reply_to_id: req.reply_to_id,
            timestamp_ms,
            edited_at_ms: None,
            nonce: req.nonce,
            attachments: att_dtos,
            reactions: Vec::new(),
        })
    }

    pub(crate) async fn hydrate_messages_extras(
        &self,
        messages: &mut [MessageDto],
    ) -> Result<(), crate::StorageError> {
        if messages.is_empty() {
            return Ok(());
        }

        for msg in messages {
            // Fetch attachments
            let att_rows = sqlx::query(
                r#"
                SELECT id, filename, content_type, size_bytes, url, is_image
                FROM message_attachments
                WHERE message_id = ?
                ORDER BY id ASC
                "#,
            )
            .bind(msg.id.as_i64())
            .fetch_all(&self.pool)
            .await?;

            let mut attachments = Vec::with_capacity(att_rows.len());
            for r in att_rows {
                let id_raw: i64 = r.try_get("id")?;
                let size_raw: i64 = r.try_get("size_bytes")?;
                let is_img: bool = r.try_get("is_image")?;
                attachments.push(AttachmentDto {
                    id: Snowflake::new(id_raw as u64),
                    filename: r.try_get("filename")?,
                    content_type: r.try_get("content_type")?,
                    size_bytes: size_raw as u64,
                    url: r.try_get("url")?,
                    is_image: is_img,
                });
            }
            msg.attachments = attachments;

            // Fetch reactions grouped preserving insertion order
            let reaction_rows = sqlx::query(
                r#"
                SELECT emoji, user_id FROM message_reactions
                WHERE message_id = ?
                ORDER BY created_at_ms ASC, user_id ASC
                "#,
            )
            .bind(msg.id.as_i64())
            .fetch_all(&self.pool)
            .await?;

            let mut reactions: Vec<ReactionGroupDto> = Vec::new();
            for r in reaction_rows {
                let emoji: String = r.try_get("emoji")?;
                let uid = Snowflake::new(r.try_get::<i64, _>("user_id")? as u64);
                if let Some(group) = reactions.iter_mut().find(|g| g.emoji == emoji) {
                    group.user_ids.push(uid);
                    group.count += 1;
                } else {
                    reactions.push(ReactionGroupDto {
                        emoji,
                        count: 1,
                        user_ids: vec![uid],
                    });
                }
            }
            msg.reactions = reactions;
        }

        Ok(())
    }

    pub async fn edit_message(
        &self,
        actor_id: Snowflake,
        channel_id: Snowflake,
        message_id: Snowflake,
        new_content: &str,
    ) -> Result<MessageDto, crate::StorageError> {
        let (_guild_id, _kind, perms) = self
            .compute_member_channel_permissions(channel_id, actor_id)
            .await?;

        if !perms.contains(Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES) {
            return Err(crate::StorageError::MissingPermissions(
                Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES,
            ));
        }

        let row = sqlx::query(
            r#"
            SELECT author_id FROM messages WHERE id = ? AND channel_id = ?
            "#,
        )
        .bind(message_id.as_i64())
        .bind(channel_id.as_i64())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(crate::StorageError::NotFound("message not found".into()))?;

        let author_i64: i64 = row.try_get("author_id")?;
        let msg_author_id = Snowflake::new(author_i64 as u64);

        if msg_author_id != actor_id {
            return Err(crate::StorageError::MissingPermissions(
                Permissions::MANAGE_MESSAGES,
            ));
        }

        let count_row = sqlx::query(
            r#"
            SELECT COUNT(1) AS cnt FROM message_attachments WHERE message_id = ?
            "#,
        )
        .bind(message_id.as_i64())
        .fetch_one(&self.pool)
        .await?;
        let cnt: i64 = count_row.try_get("cnt")?;

        let parsed = rustcord_core::MessageContent::parse_with_attachments(new_content, cnt > 0)
            .map_err(|e| crate::StorageError::Validation(e.to_string()))?;
        let content = parsed.into_inner();

        let now_ms = crate::unix_now_ms() as i64;

        sqlx::query(
            r#"
            UPDATE messages SET content = ?, edited_at_ms = ? WHERE id = ? AND channel_id = ?
            "#,
        )
        .bind(&content)
        .bind(now_ms)
        .bind(message_id.as_i64())
        .bind(channel_id.as_i64())
        .execute(&self.pool)
        .await?;

        let updated_row = sqlx::query(
            r#"
            SELECT m.id, m.channel_id, m.guild_id, m.content, m.reply_to_id, m.created_at_ms, m.edited_at_ms,
                   u.id AS author_id, u.username, u.display_name, u.avatar_color, u.status
            FROM messages m
            JOIN users u ON u.id = m.author_id
            WHERE m.id = ?
            "#,
        )
        .bind(message_id.as_i64())
        .fetch_one(&self.pool)
        .await?;

        let mut dto = crate::map_message_row(&updated_row)?;
        self.hydrate_messages_extras(std::slice::from_mut(&mut dto))
            .await?;

        Ok(dto)
    }

    pub async fn toggle_reaction(
        &self,
        actor_id: Snowflake,
        channel_id: Snowflake,
        message_id: Snowflake,
        raw_emoji: &str,
    ) -> Result<MessageReactionsUpdateDispatch, crate::StorageError> {
        let emoji = rustcord_core::ReactionEmoji::parse(raw_emoji)
            .map_err(|e| crate::StorageError::Validation(e.to_string()))?;

        let (guild_id, _kind, perms) = self
            .compute_member_channel_permissions(channel_id, actor_id)
            .await?;

        if !perms.contains(Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY) {
            return Err(crate::StorageError::MissingPermissions(
                Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY,
            ));
        }

        let exists_msg = sqlx::query(
            r#"
            SELECT id FROM messages WHERE id = ? AND channel_id = ?
            "#,
        )
        .bind(message_id.as_i64())
        .bind(channel_id.as_i64())
        .fetch_optional(&self.pool)
        .await?
        .is_some();

        if !exists_msg {
            return Err(crate::StorageError::NotFound("message not found".into()));
        }

        let existing_reaction = sqlx::query(
            r#"
            SELECT 1 FROM message_reactions WHERE message_id = ? AND user_id = ? AND emoji = ?
            "#,
        )
        .bind(message_id.as_i64())
        .bind(actor_id.as_i64())
        .bind(emoji.as_str())
        .fetch_optional(&self.pool)
        .await?
        .is_some();

        if existing_reaction {
            sqlx::query(
                r#"
                DELETE FROM message_reactions WHERE message_id = ? AND user_id = ? AND emoji = ?
                "#,
            )
            .bind(message_id.as_i64())
            .bind(actor_id.as_i64())
            .bind(emoji.as_str())
            .execute(&self.pool)
            .await?;
        } else {
            let any_with_emoji = sqlx::query(
                r#"
                SELECT 1 FROM message_reactions WHERE message_id = ? AND emoji = ? LIMIT 1
                "#,
            )
            .bind(message_id.as_i64())
            .bind(emoji.as_str())
            .fetch_optional(&self.pool)
            .await?
            .is_some();

            if !any_with_emoji && !perms.contains(Permissions::ADD_REACTIONS) {
                return Err(crate::StorageError::MissingPermissions(
                    Permissions::ADD_REACTIONS,
                ));
            }

            let now_ms = crate::unix_now_ms() as i64;
            sqlx::query(
                r#"
                INSERT INTO message_reactions (message_id, user_id, emoji, created_at_ms)
                VALUES (?, ?, ?, ?)
                "#,
            )
            .bind(message_id.as_i64())
            .bind(actor_id.as_i64())
            .bind(emoji.as_str())
            .bind(now_ms)
            .execute(&self.pool)
            .await?;
        }

        // Fetch updated reactions
        let reaction_rows = sqlx::query(
            r#"
            SELECT emoji, user_id FROM message_reactions
            WHERE message_id = ?
            ORDER BY created_at_ms ASC, user_id ASC
            "#,
        )
        .bind(message_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut reactions: Vec<ReactionGroupDto> = Vec::new();
        for r in reaction_rows {
            let em: String = r.try_get("emoji")?;
            let uid = Snowflake::new(r.try_get::<i64, _>("user_id")? as u64);
            if let Some(group) = reactions.iter_mut().find(|g| g.emoji == em) {
                group.user_ids.push(uid);
                group.count += 1;
            } else {
                reactions.push(ReactionGroupDto {
                    emoji: em,
                    count: 1,
                    user_ids: vec![uid],
                });
            }
        }

        Ok(MessageReactionsUpdateDispatch {
            message_id,
            channel_id,
            guild_id,
            reactions,
        })
    }

    pub async fn list_directory_users(
        &self,
        exclude_user_id: Snowflake,
    ) -> Result<Vec<UserDto>, crate::StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT id, username, display_name, avatar_color, status
            FROM users
            WHERE id != ? AND id != 1 AND username != 'rustcord'
            ORDER BY display_name COLLATE NOCASE ASC
            "#,
        )
        .bind(exclude_user_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut users = Vec::with_capacity(rows.len());
        for r in rows {
            users.push(crate::map_user_row(&r)?);
        }
        Ok(users)
    }

    pub async fn open_or_create_dm(
        &self,
        actor_id: Snowflake,
        recipient_id: Snowflake,
    ) -> Result<(DmChannelDto, DmChannelDto, bool), crate::StorageError> {
        if actor_id == recipient_id || recipient_id.as_u64() == 1 {
            return Err(crate::StorageError::Validation(
                "invalid DM recipient".into(),
            ));
        }

        let actor = self.get_user(actor_id).await?;
        let recipient = self.get_user(recipient_id).await?;

        let (low, high) = if actor_id < recipient_id {
            (actor_id, recipient_id)
        } else {
            (recipient_id, actor_id)
        };

        let existing = sqlx::query(
            r#"
            SELECT channel_id FROM dm_pairs WHERE user_low_id = ? AND user_high_id = ?
            "#,
        )
        .bind(low.as_i64())
        .bind(high.as_i64())
        .fetch_optional(&self.pool)
        .await?;

        let (ch_id, created) = if let Some(row) = existing {
            let raw: i64 = row.try_get("channel_id")?;
            (Snowflake::new(raw as u64), false)
        } else {
            let ch_id = self.snowflakes.next_id();
            let mut tx = self.pool.begin().await?;

            sqlx::query(
                r#"
                INSERT INTO channels (id, guild_id, parent_id, kind, name, topic, position)
                VALUES (?, 1, NULL, ?, 'dm', NULL, 0)
                "#,
            )
            .bind(ch_id.as_i64())
            .bind(ChannelKind::Dm.to_i16())
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                r#"
                INSERT INTO dm_pairs (user_low_id, user_high_id, channel_id)
                VALUES (?, ?, ?)
                "#,
            )
            .bind(low.as_i64())
            .bind(high.as_i64())
            .bind(ch_id.as_i64())
            .execute(&mut *tx)
            .await?;

            sqlx::query(
                r#"
                INSERT INTO dm_participants (channel_id, user_id, peer_id)
                VALUES (?, ?, ?), (?, ?, ?)
                "#,
            )
            .bind(ch_id.as_i64())
            .bind(actor_id.as_i64())
            .bind(recipient_id.as_i64())
            .bind(ch_id.as_i64())
            .bind(recipient_id.as_i64())
            .bind(actor_id.as_i64())
            .execute(&mut *tx)
            .await?;

            tx.commit().await?;
            (ch_id, true)
        };

        let last_msg_row = sqlx::query(
            r#"
            SELECT MAX(id) AS last_id FROM messages WHERE channel_id = ?
            "#,
        )
        .bind(ch_id.as_i64())
        .fetch_one(&self.pool)
        .await?;

        let last_message_id: Option<Snowflake> = last_msg_row
            .try_get::<Option<i64>, _>("last_id")?
            .map(|v| Snowflake::new(v as u64));

        let actor_dm = DmChannelDto {
            id: ch_id,
            guild_id: rustcord_core::DM_SENTINEL_GUILD_ID,
            recipient: recipient.clone(),
            last_message_id,
        };

        let recipient_dm = DmChannelDto {
            id: ch_id,
            guild_id: rustcord_core::DM_SENTINEL_GUILD_ID,
            recipient: actor.clone(),
            last_message_id,
        };

        Ok((actor_dm, recipient_dm, created))
    }

    pub async fn list_user_dms(
        &self,
        user_id: Snowflake,
    ) -> Result<Vec<DmChannelDto>, crate::StorageError> {
        let rows = sqlx::query(
            r#"
            SELECT dp.channel_id, u.id, u.username, u.display_name, u.avatar_color, u.status,
                   (SELECT MAX(m.id) FROM messages m WHERE m.channel_id = dp.channel_id) AS last_msg_id
            FROM dm_participants dp
            JOIN users u ON u.id = dp.peer_id
            WHERE dp.user_id = ?
            ORDER BY COALESCE(last_msg_id, dp.channel_id) DESC
            "#,
        )
        .bind(user_id.as_i64())
        .fetch_all(&self.pool)
        .await?;

        let mut dms = Vec::with_capacity(rows.len());
        for r in rows {
            let ch_raw: i64 = r.try_get("channel_id")?;
            let last_raw: Option<i64> = r.try_get("last_msg_id")?;
            let recipient = crate::map_user_row(&r)?;

            dms.push(DmChannelDto {
                id: Snowflake::new(ch_raw as u64),
                guild_id: rustcord_core::DM_SENTINEL_GUILD_ID,
                recipient,
                last_message_id: last_raw.map(|v| Snowflake::new(v as u64)),
            });
        }
        Ok(dms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustcord_protocol::{CreateMessageRequest, RegisterRequest};
    use rustcord_snowflake::SnowflakeGenerator;
    use std::sync::Arc;

    #[tokio::test]
    async fn dm_privacy_edit_reactions_and_attachments() {
        let storage = crate::Storage::connect(
            "sqlite::memory:",
            Arc::new(SnowflakeGenerator::new(1, 1)),
        )
        .await
        .unwrap();

        let alice_id = storage
            .register_user(RegisterRequest {
                username: "alice".into(),
                display_name: Some("Alice".into()),
                password: "secret123".into(),
            })
            .await
            .unwrap()
            .0
            .user
            .id;

        let bob_id = storage
            .register_user(RegisterRequest {
                username: "bob".into(),
                display_name: Some("Bob".into()),
                password: "secret123".into(),
            })
            .await
            .unwrap()
            .0
            .user
            .id;

        let mallory_id = storage
            .register_user(RegisterRequest {
                username: "mallory".into(),
                display_name: Some("Mallory".into()),
                password: "secret123".into(),
            })
            .await
            .unwrap()
            .0
            .user
            .id;

        let (alice_dm, _, _) = storage.open_or_create_dm(alice_id, bob_id).await.unwrap();
        let dm_channel_id = alice_dm.id;

        // Mallory tries to read/post in Alice & Bob's DM -> empty permissions
        let mallory_perms = storage
            .compute_member_channel_permissions(dm_channel_id, mallory_id)
            .await
            .unwrap();
        assert_eq!(mallory_perms.2, Permissions::empty());

        let mallory_post = storage
            .create_message_with_attachments(
                mallory_id,
                dm_channel_id,
                CreateMessageRequest {
                    content: "hacker msg".into(),
                    reply_to_id: None,
                    nonce: None,
                    attachments: vec![],
                },
                vec![],
            )
            .await;
        assert!(mallory_post.is_err());

        // Alice sends message with attachment to Bob
        let att_id = storage.snowflakes.next_id();
        let prep_att = PreparedAttachment {
            id: att_id,
            filename: "rust.png".into(),
            content_type: "image/png".into(),
            size_bytes: 2048,
            url: format!("/uploads/{}", att_id),
            is_image: true,
        };

        let msg = storage
            .create_message_with_attachments(
                alice_id,
                dm_channel_id,
                CreateMessageRequest {
                    content: "Olhe este anexo em Rust!".into(),
                    reply_to_id: None,
                    nonce: Some("nonce-1".into()),
                    attachments: vec![],
                },
                vec![prep_att],
            )
            .await
            .unwrap();

        assert_eq!(msg.content, "Olhe este anexo em Rust!");
        assert_eq!(msg.attachments.len(), 1);
        assert_eq!(msg.attachments[0].filename, "rust.png");

        // Alice edits her message successfully
        let edited = storage
            .edit_message(alice_id, dm_channel_id, msg.id, "Olhe este anexo editado!")
            .await
            .unwrap();
        assert_eq!(edited.content, "Olhe este anexo editado!");
        assert!(edited.edited_at_ms.is_some());

        // Bob tries to edit Alice's message -> MissingPermissions(MANAGE_MESSAGES)
        let bob_edit = storage
            .edit_message(bob_id, dm_channel_id, msg.id, "Hacked by bob")
            .await;
        assert!(bob_edit.is_err());

        // Toggle reactions 🦀 by Alice and Bob
        let r1 = storage
            .toggle_reaction(alice_id, dm_channel_id, msg.id, "🦀")
            .await
            .unwrap();
        assert_eq!(r1.reactions.len(), 1);
        assert_eq!(r1.reactions[0].count, 1);

        let r2 = storage
            .toggle_reaction(bob_id, dm_channel_id, msg.id, "🦀")
            .await
            .unwrap();
        assert_eq!(r2.reactions.len(), 1);
        assert_eq!(r2.reactions[0].count, 2);

        // Alice toggles again to remove her reaction, count drops to 1
        let r3 = storage
            .toggle_reaction(alice_id, dm_channel_id, msg.id, "🦀")
            .await
            .unwrap();
        assert_eq!(r3.reactions.len(), 1);
        assert_eq!(r3.reactions[0].count, 1);
        assert_eq!(r3.reactions[0].user_ids, vec![bob_id]);
    }
}
