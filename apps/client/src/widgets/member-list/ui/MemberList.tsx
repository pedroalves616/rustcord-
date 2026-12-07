import React from 'react';
import { Crown, MessageCircle } from 'lucide-react';
import { useGatewayStore } from '../../../entities/gateway';
import { getMemberTopRoleColor } from '../../../shared/lib';
import type {
  GuildMemberDto,
  PresenceStatus,
  RoleDto,
} from '../../../shared/types';

const EMPTY_MEMBERS: GuildMemberDto[] = [];
const EMPTY_ROLES: RoleDto[] = [];

const STATUS_DOT: Record<PresenceStatus, string> = {
  online: 'bg-[#23a55a]',
  idle: 'bg-[#f0b232]',
  dnd: 'bg-[#f23f43]',
  offline: 'bg-[#80848e]',
};

interface MemberSection {
  key: string;
  title: string;
  members: GuildMemberDto[];
  dimmed?: boolean;
}

export const MemberList: React.FC = () => {
  const showMemberList = useGatewayStore((s) => s.showMemberList);
  const selectedGuildId = useGatewayStore((s) => s.selectedGuildId);
  const guild = useGatewayStore((s) =>
    s.selectedGuildId ? s.guilds[s.selectedGuildId] ?? null : null
  );
  const members = useGatewayStore((s) =>
    s.selectedGuildId
      ? s.membersByGuild[s.selectedGuildId] ?? EMPTY_MEMBERS
      : EMPTY_MEMBERS
  );
  const roles = useGatewayStore((s) =>
    s.selectedGuildId
      ? s.rolesByGuild[s.selectedGuildId] ?? EMPTY_ROLES
      : EMPTY_ROLES
  );
  const presences = useGatewayStore((s) => s.presences);
  const currentUser = useGatewayStore((s) => s.currentUser);
  const openDirectMessage = useGatewayStore((s) => s.openDirectMessage);

  const sections: MemberSection[] = React.useMemo(() => {
    if (!selectedGuildId || !guild) return [];

    const hoistedRoles = [...roles]
      .filter((r) => r.hoist && r.id !== guild.id)
      .sort((a, b) => b.position - a.position);

    const bucketByRole = new Map<string, GuildMemberDto[]>();
    for (const r of hoistedRoles) {
      bucketByRole.set(r.id, []);
    }

    const onlineUngrouped: GuildMemberDto[] = [];
    const offlineMembers: GuildMemberDto[] = [];

    const sortedMembers = [...members].sort((a, b) => {
      const nameA = (a.nickname || a.user.display_name || a.user.username).toLowerCase();
      const nameB = (b.nickname || b.user.display_name || b.user.username).toLowerCase();
      return nameA.localeCompare(nameB);
    });

    for (const member of sortedMembers) {
      const status: PresenceStatus =
        presences[member.user.id] ?? member.user.status ?? 'offline';

      if (status === 'offline') {
        offlineMembers.push(member);
        continue;
      }

      const memberRoleSet = new Set(member.role_ids);
      const topHoist = hoistedRoles.find((r) => memberRoleSet.has(r.id));
      if (topHoist) {
        bucketByRole.get(topHoist.id)?.push(member);
      } else {
        onlineUngrouped.push(member);
      }
    }

    const result: MemberSection[] = [];

    for (const r of hoistedRoles) {
      const list = bucketByRole.get(r.id) ?? [];
      if (list.length > 0) {
        result.push({
          key: `role-${r.id}`,
          title: `${r.name.toUpperCase()} — ${list.length}`,
          members: list,
        });
      }
    }

    if (onlineUngrouped.length > 0) {
      result.push({
        key: 'online',
        title: `ONLINE — ${onlineUngrouped.length}`,
        members: onlineUngrouped,
      });
    }

    if (offlineMembers.length > 0) {
      result.push({
        key: 'offline',
        title: `OFFLINE — ${offlineMembers.length}`,
        members: offlineMembers,
        dimmed: true,
      });
    }

    return result;
  }, [selectedGuildId, guild, members, roles, presences]);

  if (!showMemberList || !guild) {
    return null;
  }

  return (
    <aside className="flex h-full w-60 shrink-0 flex-col border-l border-[#16171a] bg-[#1a1b1e]">
      <div className="flex-1 overflow-y-auto px-2 py-4">
        {sections.map((section) => (
          <div key={section.key} className="mb-5">
            <h3 className="mb-1.5 px-2 text-[11px] font-bold uppercase tracking-wider text-[#949ba4]">
              {section.title}
            </h3>

            <div className="space-y-0.5">
              {section.members.map((member) => {
                const status: PresenceStatus =
                  presences[member.user.id] ?? member.user.status ?? 'offline';
                const roleColor = getMemberTopRoleColor(member, roles);
                const displayName =
                  member.nickname ||
                  member.user.display_name ||
                  member.user.username;
                const isOwner = guild.owner_id === member.user.id;

                return (
                  <div
                    key={member.user.id}
                    className={`group/member relative flex items-center justify-between rounded-md px-2 py-1.5 transition hover:bg-[#2b2d31] ${
                      section.dimmed ? 'opacity-55 hover:opacity-100' : ''
                    }`}
                  >
                    <div className="flex items-center gap-2.5 truncate min-w-0 flex-1">
                      <div className="relative shrink-0">
                        <div
                          style={{
                            backgroundColor:
                              member.user.avatar_color || '#5865F2',
                          }}
                          className="flex h-8 w-8 items-center justify-center rounded-full text-xs font-bold uppercase text-white"
                        >
                          {displayName.slice(0, 2)}
                        </div>
                        <span
                          className={`absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-[#1a1b1e] ${STATUS_DOT[status]}`}
                        />
                      </div>

                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1">
                          <span
                            style={roleColor ? { color: roleColor } : undefined}
                            className="truncate text-sm font-medium text-[#dbdee1]"
                          >
                            {displayName}
                          </span>
                          {isOwner && (
                            <span title="Dono do Servidor">
                              <Crown className="h-3.5 w-3.5 shrink-0 text-[#f0b232]" />
                            </span>
                          )}
                        </div>
                        <div className="truncate text-[10px] text-[#80848e]">
                          @{member.user.username}
                        </div>
                      </div>
                    </div>

                    {currentUser &&
                      member.user.id !== currentUser.id &&
                      member.user.id !== '1' && (
                        <button
                          type="button"
                          onClick={() => void openDirectMessage(member.user.id)}
                          title="Enviar Mensagem Direta"
                          className="opacity-0 group-hover/member:opacity-150 rounded p-1 text-[#949ba4] hover:bg-[#35373c] hover:text-white transition"
                        >
                          <MessageCircle className="h-4 w-4" />
                        </button>
                      )}
                  </div>
                );
              })}
            </div>
          </div>
        ))}
      </div>
    </aside>
  );
};
