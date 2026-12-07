use rustcord_gateway::GatewayHub;
use rustcord_permissions::Permissions;
use rustcord_protocol::{GuildDto, PresenceStatus};
use rustcord_snowflake::{Snowflake, SnowflakeGenerator};
use rustcord_storage::{Storage, StorageError};
use rustcord_voice::VoiceEngine;
use std::{collections::HashSet, sync::Arc, time::Duration};
use tracing::error;

/// Estado central compartilhado entre rotas REST e sessões WebSocket do Tokio.
#[derive(Clone)]
pub struct AppState {
    pub storage: Storage,
    pub gateway: GatewayHub,
    pub voice: VoiceEngine,
    pub snowflakes: Arc<SnowflakeGenerator>,
    pub ws_endpoint: Arc<str>,
}

impl AppState {
    pub async fn new(db_url: &str, ws_endpoint: &str) -> Result<Self, StorageError> {
        let snowflakes = Arc::new(SnowflakeGenerator::new(1, 1));
        let storage = Storage::connect(db_url, Arc::clone(&snowflakes)).await?;
        let gateway = GatewayHub::new();
        let voice = VoiceEngine::new();

        Ok(Self {
            storage,
            gateway,
            voice,
            snowflakes,
            ws_endpoint: Arc::from(ws_endpoint),
        })
    }

    /// Inicia o worker write-behind que persiste Read States sujos em lote no SQLite WAL.
    pub fn spawn_read_state_flusher(&self) {
        let gateway = self.gateway.clone();
        let storage = self.storage.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(3));
            loop {
                ticker.tick().await;
                let dirty = gateway.drain_dirty_read_states();
                if !dirty.is_empty() {
                    if let Err(err) = storage.upsert_read_states_batch(&dirty).await {
                        error!(?err, count = dirty.len(), "Falha ao persistir lote de Read States");
                    }
                }
            }
        });
    }

    /// Enriquece um `GuildDto` com estados de presença e salas de voz em tempo real.
    pub fn enrich_guild_realtime(&self, mut guild: GuildDto) -> GuildDto {
        for member in &mut guild.members {
            let live = self.gateway.get_presence(member.user.id);
            if live != PresenceStatus::Offline || member.user.username != "rustcord" {
                member.user.status = live;
            }
        }
        guild.voice_states = self.voice.guild_voice_states(guild.id);
        guild
    }

    /// Retorna todos os membros da Guild que possuem `VIEW_CHANNEL` efetivo no canal alvo.
    pub async fn authorized_channel_viewers(
        &self,
        guild_id: Snowflake,
        channel_id: Snowflake,
    ) -> Vec<Snowflake> {
        if guild_id == rustcord_core::DM_SENTINEL_GUILD_ID {
            return self.storage.dm_participant_ids(channel_id).await.unwrap_or_default();
        }
        let Ok(member_ids) = self.storage.guild_member_ids(guild_id).await else {
            return Vec::new();
        };
        let mut allowed = Vec::with_capacity(member_ids.len());
        for uid in member_ids {
            if let Ok((_, _, perms)) = self
                .storage
                .compute_member_channel_permissions(channel_id, uid)
                .await
            {
                if perms.contains(Permissions::VIEW_CHANNEL) {
                    allowed.push(uid);
                }
            }
        }
        allowed
    }

    /// Retorna o conjunto deduplicado de todos os usuários que compartilham ao menos uma Guild com `user_id`.
    pub async fn peers_sharing_guilds_with(&self, user_id: Snowflake) -> Vec<Snowflake> {
        let Ok(guilds) = self.storage.list_user_guilds(user_id).await else {
            let mut peers = HashSet::new();
            peers.insert(user_id);
            if let Ok(dms) = self.storage.list_user_dms(user_id).await {
                for dm in dms {
                    peers.insert(dm.recipient.id);
                }
            }
            return peers.into_iter().collect();
        };
        let mut peers = HashSet::new();
        peers.insert(user_id);
        for g in guilds {
            for m in g.members {
                peers.insert(m.user.id);
            }
        }
        if let Ok(dms) = self.storage.list_user_dms(user_id).await {
            for dm in dms {
                peers.insert(dm.recipient.id);
            }
        }
        peers.into_iter().collect()
    }
}
