import type { GuildMemberDto, RoleDto, Snowflake } from '../types';

/** Flags RBAC 64-bit idênticas a `crates/permissions/src/lib.rs` usando `bigint`. */
export const PermissionBits = {
  CREATE_INSTANT_INVITE: 1n << 0n,
  KICK_MEMBERS: 1n << 1n,
  BAN_MEMBERS: 1n << 2n,
  ADMINISTRATOR: 1n << 3n,
  MANAGE_CHANNELS: 1n << 4n,
  MANAGE_GUILD: 1n << 5n,
  ADD_REACTIONS: 1n << 6n,
  VIEW_CHANNEL: 1n << 10n,
  SEND_MESSAGES: 1n << 11n,
  MANAGE_MESSAGES: 1n << 13n,
  ATTACH_FILES: 1n << 15n,
  READ_MESSAGE_HISTORY: 1n << 16n,
  MENTION_EVERYONE: 1n << 17n,
  CONNECT: 1n << 20n,
  SPEAK: 1n << 21n,
  MUTE_MEMBERS: 1n << 22n,
  DEAFEN_MEMBERS: 1n << 23n,
  MOVE_MEMBERS: 1n << 24n,
  MANAGE_ROLES: 1n << 28n,
} as const;

export function parsePermissionBits(raw?: string | null): bigint {
  if (!raw) return 0n;
  try {
    return BigInt(raw);
  } catch {
    return 0n;
  }
}

export function computeMemberGuildPermissions(
  userId: Snowflake,
  guildId: Snowflake,
  ownerId: Snowflake,
  members: GuildMemberDto[],
  roles: RoleDto[]
): bigint {
  if (userId === ownerId) {
    return ~0n;
  }

  const member = members.find((m) => m.user.id === userId);
  let bits = 0n;

  const everyoneRole = roles.find((r) => r.id === guildId);
  if (everyoneRole) {
    bits |= parsePermissionBits(everyoneRole.permissions_bits);
  }

  if (member) {
    const roleSet = new Set(member.role_ids);
    for (const role of roles) {
      if (roleSet.has(role.id)) {
        bits |= parsePermissionBits(role.permissions_bits);
      }
    }
  }

  if ((bits & PermissionBits.ADMINISTRATOR) !== 0n) {
    return ~0n;
  }

  return bits;
}

export function hasPermission(effectiveBits: bigint, flag: bigint): boolean {
  if ((effectiveBits & PermissionBits.ADMINISTRATOR) !== 0n) {
    return true;
  }
  return (effectiveBits & flag) === flag;
}

/**
 * Retorna a cor do cargo mais alto do membro (com cor customizada válida) para exibir no chat/sidebar.
 */
export function getMemberTopRoleColor(
  member: GuildMemberDto | undefined,
  roles: RoleDto[]
): string | null {
  if (!member || member.role_ids.length === 0) return null;
  const roleSet = new Set(member.role_ids);
  const matching = roles
    .filter(
      (r) =>
        roleSet.has(r.id) &&
        Boolean(r.color) &&
        r.color.toLowerCase() !== '#99aab5' &&
        r.color.toLowerCase() !== '#000000'
    )
    .sort((a, b) => b.position - a.position);

  return matching[0]?.color ?? null;
}
