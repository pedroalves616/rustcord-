---
name: discord-rbac-bitflags
description: >-
  Implements and audits Discord's 64-bit bitwise RBAC permission system in Rust,
  including role hierarchy, @everyone defaults, channel permission overwrites,
  and privilege escalation guards. Use this skill whenever adding permissions,
  protecting REST/Gateway endpoints, or managing roles and channels.
---

# Discord 64-Bit Bitflags RBAC (`discord-rbac-bitflags`)

Procedimento exato para implementar permissões de cargos e canais usando `bitflags` (`u64`), espelhando o algoritmo oficial do Discord com custo de CPU de poucos nanosegundos.

## 1. Flags Fundamentais (`u64`)

Use `bitflags::bitflags!` sobre `u64`:
- `CREATE_INSTANT_INVITE = 1 << 0`
- `KICK_MEMBERS          = 1 << 1`
- `BAN_MEMBERS           = 1 << 2`
- `ADMINISTRATOR         = 1 << 3`
- `MANAGE_CHANNELS       = 1 << 4`
- `MANAGE_GUILD          = 1 << 5`
- `ADD_REACTIONS         = 1 << 6`
- `VIEW_CHANNEL          = 1 << 10`
- `SEND_MESSAGES         = 1 << 11`
- `MANAGE_MESSAGES       = 1 << 13`
- `ATTACH_FILES          = 1 << 15`
- `READ_MESSAGE_HISTORY  = 1 << 16`
- `MENTION_EVERYONE      = 1 << 17`
- `CONNECT               = 1 << 20` (Voz)
- `SPEAK                 = 1 << 21` (Voz)
- `MUTE_MEMBERS          = 1 << 22` (Voz)
- `DEAFEN_MEMBERS        = 1 << 23` (Voz)
- `MOVE_MEMBERS          = 1 << 24` (Voz)
- `MANAGE_ROLES          = 1 << 28`

## 2. Algoritmo Exato em 2 Fases (Não Altere a Ordem!)

### Fase A: `compute_base_permissions(member, guild, roles)`
1. Se `guild.owner_id == member.user_id`, retorne `Permissions::all()`.
2. Obtenha a role `@everyone` (`role.id == guild.id`) e inicialize `let mut perms = role_everyone.permissions;`.
3. Para cada `role_id` em `member.roles`: `perms |= role.permissions;`.
4. Se `perms.contains(Permissions::ADMINISTRATOR)`, retorne `Permissions::all()`.
5. Retorne `perms`.

### Fase B: `compute_overwrites(base_perms, member, guild_id, channel_overwrites)`
1. Se `base_perms.contains(Permissions::ADMINISTRATOR)`, retorne `Permissions::all()` (administradores ignoram *deny* de canal).
2. `let mut perms = base_perms;`
3. **Passo 1 — Overwrite `@everyone`** (`target_id == guild_id`):
   - `perms &= !ow.deny;`
   - `perms |= ow.allow;`
4. **Passo 2 — Overwrites de Roles do Membro** (acumule primeiro, aplique depois!):
   - `let mut allow = Permissions::empty(); let mut deny = Permissions::empty();`
   - Para cada overwrite de role que o membro possui: `allow |= ow.allow; deny |= ow.deny;`
   - `perms &= !deny;`
   - `perms |= allow;`
   *(Nota: se uma role do membro permite `VIEW_CHANNEL` e outra role nega, o `allow` vence porque é aplicado após `!deny`!)*
5. **Passo 3 — Overwrite Específico do Membro** (`target_id == member.user_id`):
   - `perms &= !ow_member.deny;`
   - `perms |= ow_member.allow;`
6. **Dependências Implícitas**:
   - Se `!perms.contains(Permissions::VIEW_CHANNEL)`, retorne `Permissions::empty()` (quem não vê o canal não pode enviar mensagens, ler histórico nem conectar à voz!).
   - Se `!perms.contains(Permissions::SEND_MESSAGES)`, remova `MENTION_EVERYONE` e `ATTACH_FILES`.
7. Retorne `perms`.

## 3. Guardas Anti-Escalada de Privilégio

Sempre valide antes de mutações de moderação (`KICK`, `BAN`, `MANAGE_ROLES`):
- `actor_highest_role.position > target_highest_role.position` (exceto se `actor == guild.owner_id`).
- Ao criar/editar uma role ou overwrite, um usuário sem `ADMINISTRATOR` **não pode** conceder bits de permissão que ele próprio não possua.

## 4. Validação Obrigatória

Mantenha uma suíte de testes cobrindo:
1. Owner bypassa qualquer overwrite `deny`.
2. Conflito entre 2 roles no mesmo canal (`allow` vence `deny`).
3. Overwrite de membro individual sobrescreve roles.
4. Negação de `VIEW_CHANNEL` zera todas as ações de texto e voz naquele canal.
