use bitflags::bitflags;
use rustcord_snowflake::Snowflake;
use serde::{Deserialize, Serialize};

bitflags! {
    /// Permissões RBAC de 64 bits estilo Discord.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct Permissions: u64 {
        const CREATE_INSTANT_INVITE = 1 << 0;
        const KICK_MEMBERS          = 1 << 1;
        const BAN_MEMBERS           = 1 << 2;
        const ADMINISTRATOR         = 1 << 3;
        const MANAGE_CHANNELS       = 1 << 4;
        const MANAGE_GUILD          = 1 << 5;
        const ADD_REACTIONS         = 1 << 6;
        const VIEW_CHANNEL          = 1 << 10;
        const SEND_MESSAGES         = 1 << 11;
        const MANAGE_MESSAGES       = 1 << 13;
        const ATTACH_FILES          = 1 << 15;
        const READ_MESSAGE_HISTORY  = 1 << 16;
        const MENTION_EVERYONE      = 1 << 17;
        const CONNECT               = 1 << 20;
        const SPEAK                 = 1 << 21;
        const MUTE_MEMBERS          = 1 << 22;
        const DEAFEN_MEMBERS        = 1 << 23;
        const MOVE_MEMBERS          = 1 << 24;
        const MANAGE_ROLES          = 1 << 28;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverwriteKind {
    Role,
    Member,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PermissionOverwrite {
    pub target_id: Snowflake,
    pub kind: OverwriteKind,
    pub allow: Permissions,
    pub deny: Permissions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RolePerm {
    pub id: Snowflake,
    pub position: i32,
    pub permissions: Permissions,
}

/// Fase 1: Calcula permissões base na Guild (`@everyone` + cargos do membro + bypass Owner/Admin).
pub fn compute_base_permissions(
    user_id: Snowflake,
    guild_id: Snowflake,
    guild_owner_id: Snowflake,
    member_role_ids: &[Snowflake],
    guild_roles: &[RolePerm],
) -> Permissions {
    if user_id == guild_owner_id {
        return Permissions::all();
    }

    let mut perms = guild_roles
        .iter()
        .find(|r| r.id == guild_id)
        .map(|r| r.permissions)
        .unwrap_or(Permissions::empty());

    for role in guild_roles {
        if member_role_ids.contains(&role.id) {
            perms |= role.permissions;
        }
    }

    if perms.contains(Permissions::ADMINISTRATOR) {
        return Permissions::all();
    }

    perms
}

/// Fase 2: Aplica Channel Permission Overwrites na ordem estrita do Discord:
/// `@everyone` -> soma de `roles` -> `member` específico -> dependências implícitas.
pub fn compute_channel_permissions(
    base_perms: Permissions,
    user_id: Snowflake,
    guild_id: Snowflake,
    member_role_ids: &[Snowflake],
    overwrites: &[PermissionOverwrite],
) -> Permissions {
    if base_perms.contains(Permissions::ADMINISTRATOR) {
        return Permissions::all();
    }

    let mut perms = base_perms;

    // 1. Overwrite @everyone (target_id == guild_id)
    if let Some(everyone_ow) = overwrites
        .iter()
        .find(|ow| ow.kind == OverwriteKind::Role && ow.target_id == guild_id)
    {
        perms &= !everyone_ow.deny;
        perms |= everyone_ow.allow;
    }

    // 2. Acumula todos os overwrites de roles do membro antes de aplicar
    let mut role_allow = Permissions::empty();
    let mut role_deny = Permissions::empty();
    for ow in overwrites {
        if ow.kind == OverwriteKind::Role && member_role_ids.contains(&ow.target_id) {
            role_allow |= ow.allow;
            role_deny |= ow.deny;
        }
    }
    perms &= !role_deny;
    perms |= role_allow;

    // 3. Overwrite específico do membro
    if let Some(member_ow) = overwrites
        .iter()
        .find(|ow| ow.kind == OverwriteKind::Member && ow.target_id == user_id)
    {
        perms &= !member_ow.deny;
        perms |= member_ow.allow;
    }

    // 4. Dependências implícitas de segurança
    if !perms.contains(Permissions::VIEW_CHANNEL) {
        return Permissions::empty();
    }
    if !perms.contains(Permissions::SEND_MESSAGES) {
        perms.remove(Permissions::MENTION_EVERYONE | Permissions::ATTACH_FILES);
    }

    perms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_allow_beats_conflicting_role_deny_and_view_channel_gates_all() {
        let guild_id = Snowflake::new(100);
        let owner_id = Snowflake::new(1);
        let user_id = Snowflake::new(2);
        let role_a = Snowflake::new(10);
        let role_b = Snowflake::new(11);

        let roles = vec![
            RolePerm {
                id: guild_id,
                position: 0,
                permissions: Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES,
            },
            RolePerm {
                id: role_a,
                position: 1,
                permissions: Permissions::empty(),
            },
            RolePerm {
                id: role_b,
                position: 2,
                permissions: Permissions::empty(),
            },
        ];

        let base = compute_base_permissions(user_id, guild_id, owner_id, &[role_a, role_b], &roles);

        // Role A nega SEND_MESSAGES, Role B permite SEND_MESSAGES -> Allow vence!
        let overwrites = vec![
            PermissionOverwrite {
                target_id: role_a,
                kind: OverwriteKind::Role,
                allow: Permissions::empty(),
                deny: Permissions::SEND_MESSAGES,
            },
            PermissionOverwrite {
                target_id: role_b,
                kind: OverwriteKind::Role,
                allow: Permissions::SEND_MESSAGES,
                deny: Permissions::empty(),
            },
        ];

        let effective =
            compute_channel_permissions(base, user_id, guild_id, &[role_a, role_b], &overwrites);
        assert!(effective.contains(Permissions::SEND_MESSAGES));

        // Negar VIEW_CHANNEL no membro zera todas as permissões do canal
        let hidden = vec![PermissionOverwrite {
            target_id: user_id,
            kind: OverwriteKind::Member,
            allow: Permissions::empty(),
            deny: Permissions::VIEW_CHANNEL,
        }];
        let effective_hidden =
            compute_channel_permissions(base, user_id, guild_id, &[role_a, role_b], &hidden);
        assert_eq!(effective_hidden, Permissions::empty());
    }
}
