import React, { useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  Crown,
  Hash,
  Headphones,
  LogOut,
  Mic,
  MicOff,
  PhoneOff,
  Plus,
  Radio,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import { useGatewayStore } from '../../../entities/gateway';
import {
  computeMemberGuildPermissions,
  hasPermission,
  isChannelUnread,
  PermissionBits,
} from '../../../shared/lib';
import type {
  ChannelDto,
  ChannelKind,
  GuildMemberDto,
  PresenceStatus,
  RoleDto,
  Snowflake,
  VoiceStateDto,
} from '../../../shared/types';

const EMPTY_ROLES: RoleDto[] = [];
const EMPTY_MEMBERS: GuildMemberDto[] = [];
const EMPTY_VOICE_LIST: VoiceStateDto[] = [];

const PRESENCE_META: Record<
  PresenceStatus,
  { label: string; dotClass: string; desc: string }
> = {
  online: {
    label: 'Disponível (Online)',
    dotClass: 'bg-[#23a55a]',
    desc: 'Visível em tempo real',
  },
  idle: {
    label: 'Ausente',
    dotClass: 'bg-[#f0b232]',
    desc: 'Temporariamente longe',
  },
  dnd: {
    label: 'Não Perturbe',
    dotClass: 'bg-[#f23f43]',
    desc: 'Silencia alertas visuais',
  },
  offline: {
    label: 'Invisível',
    dotClass: 'bg-[#80848e]',
    desc: 'Aparece como offline',
  },
};

export const ChannelSidebar: React.FC = () => {
  const selectedGuildId = useGatewayStore((s) => s.selectedGuildId);
  const guild = useGatewayStore((s) =>
    s.selectedGuildId ? s.guilds[s.selectedGuildId] ?? null : null
  );
  const channelsMap = useGatewayStore((s) => s.channels);
  const roles = useGatewayStore((s) =>
    s.selectedGuildId ? s.rolesByGuild[s.selectedGuildId] ?? EMPTY_ROLES : EMPTY_ROLES
  );
  const members = useGatewayStore((s) =>
    s.selectedGuildId
      ? s.membersByGuild[s.selectedGuildId] ?? EMPTY_MEMBERS
      : EMPTY_MEMBERS
  );
  const selectedChannelId = useGatewayStore((s) => s.selectedChannelId);
  const lastMessageIdByChannel = useGatewayStore((s) => s.lastMessageIdByChannel);
  const readStates = useGatewayStore((s) => s.readStates);
  const voiceStatesByChannel = useGatewayStore((s) => s.voiceStatesByChannel);

  const currentUser = useGatewayStore((s) => s.currentUser);
  const presences = useGatewayStore((s) => s.presences);
  const latencyMs = useGatewayStore((s) => s.latencyMs);

  const activeVoice = useGatewayStore((s) => s.activeVoice);
  const selfMute = useGatewayStore((s) => s.selfMute);
  const selfDeaf = useGatewayStore((s) => s.selfDeaf);
  const selfSpeaking = useGatewayStore((s) => s.selfSpeaking);
  const micMode = useGatewayStore((s) => s.micMode);
  const micNotice = useGatewayStore((s) => s.micNotice);
  const webrtcPeerCount = useGatewayStore((s) => s.webrtcPeerCount);

  const selectChannel = useGatewayStore((s) => s.selectChannel);
  const createChannel = useGatewayStore((s) => s.createChannel);
  const leaveVoice = useGatewayStore((s) => s.leaveVoice);
  const toggleSelfMute = useGatewayStore((s) => s.toggleSelfMute);
  const toggleSelfDeaf = useGatewayStore((s) => s.toggleSelfDeaf);
  const setSyntheticSpeaking = useGatewayStore((s) => s.setSyntheticSpeaking);
  const setMyPresence = useGatewayStore((s) => s.setMyPresence);
  const logout = useGatewayStore((s) => s.logout);

  const [collapsedCategories, setCollapsedCategories] = useState<
    Record<Snowflake, boolean>
  >({});
  const [copiedInvite, setCopiedInvite] = useState(false);
  const [statusMenuOpen, setStatusMenuOpen] = useState(false);

  // Estado do Modal Criar Canal
  const [channelModalOpen, setChannelModalOpen] = useState(false);
  const [newChanKind, setNewChanKind] = useState<ChannelKind>('text');
  const [newChanName, setNewChanName] = useState('');
  const [newChanTopic, setNewChanTopic] = useState('');
  const [newChanParentId, setNewChanParentId] = useState<Snowflake | ''>('');
  const [creatingChan, setCreatingChan] = useState(false);
  const [chanError, setChanError] = useState<string | null>(null);

  const canManageChannels = React.useMemo(() => {
    if (!guild || !currentUser) return false;
    const perms = computeMemberGuildPermissions(
      currentUser.id,
      guild.id,
      guild.owner_id,
      members,
      roles
    );
    return hasPermission(perms, PermissionBits.MANAGE_CHANNELS);
  }, [guild, currentUser, members, roles]);

  const guildChannels: ChannelDto[] = React.useMemo(() => {
    if (!guild) return [];
    return guild.channelIds
      .map((cid) => channelsMap[cid])
      .filter((c): c is ChannelDto => Boolean(c));
  }, [guild, channelsMap]);

  const categories = React.useMemo(
    () => guildChannels.filter((c) => c.kind === 'category'),
    [guildChannels]
  );

  const uncategorized = React.useMemo(
    () =>
      guildChannels.filter(
        (c) =>
          c.kind !== 'category' &&
          (!c.parent_id || !categories.some((cat) => cat.id === c.parent_id))
      ),
    [guildChannels, categories]
  );

  const copyGuildInviteId = async () => {
    if (!guild) return;
    try {
      await navigator.clipboard.writeText(guild.id);
      setCopiedInvite(true);
      window.setTimeout(() => setCopiedInvite(false), 2000);
    } catch {
      // Fallback caso clipboard seja restrito
    }
  };

  const openCreateChannelModal = (
    defaultKind: ChannelKind = 'text',
    parentId: Snowflake | '' = ''
  ) => {
    setNewChanKind(defaultKind);
    setNewChanName('');
    setNewChanTopic('');
    setNewChanParentId(parentId);
    setChanError(null);
    setChannelModalOpen(true);
  };

  const handleCreateChannelSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedGuildId) return;

    const rawName = newChanName.trim();
    if (rawName.length < 2) {
      setChanError('Informe um nome de canal com pelo menos 2 caracteres.');
      return;
    }

    const normalizedName =
      newChanKind === 'text'
        ? rawName.toLowerCase().replace(/\s+/g, '-')
        : rawName;

    setCreatingChan(true);
    setChanError(null);
    try {
      await createChannel(selectedGuildId, {
        name: normalizedName,
        kind: newChanKind,
        parent_id:
          newChanKind === 'category' || !newChanParentId
            ? null
            : newChanParentId,
        topic:
          newChanKind === 'text' && newChanTopic.trim()
            ? newChanTopic.trim()
            : null,
      });
      setChannelModalOpen(false);
    } catch (err) {
      setChanError(
        err instanceof Error ? err.message : 'Não foi possível criar o canal.'
      );
    } finally {
      setCreatingChan(false);
    }
  };

  const toggleCategory = (catId: Snowflake) => {
    setCollapsedCategories((prev) => ({
      ...prev,
      [catId]: !prev[catId],
    }));
  };

  const renderChannelItem = (channel: ChannelDto) => {
    if (channel.kind === 'text') {
      const isSelected = selectedChannelId === channel.id;
      const rs = readStates[channel.id];
      const lastMsgId = lastMessageIdByChannel[channel.id];
      const unread =
        !isSelected && isChannelUnread(lastMsgId, rs?.last_message_id);
      const mentions = rs?.mention_count ?? 0;

      return (
        <div key={channel.id} className="relative px-2 py-[1px]">
          {unread && (
            <span className="absolute left-0 top-1/2 h-2 w-1 -translate-y-1/2 rounded-r-full bg-white" />
          )}
          <button
            type="button"
            onClick={() => selectChannel(channel.id)}
            className={`group flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left transition ${
              isSelected
                ? 'bg-[#35373c] text-white'
                : unread
                  ? 'text-white hover:bg-[#2b2d31]'
                  : 'text-[#949ba4] hover:bg-[#2b2d31] hover:text-[#dbdee1]'
            }`}
          >
            <span className="flex min-w-0 items-center gap-1.5">
              <Hash
                className={`h-4 w-4 shrink-0 ${
                  isSelected || unread
                    ? 'text-[#dbdee1]'
                    : 'text-[#80848e] group-hover:text-[#dbdee1]'
                }`}
              />
              <span
                className={`truncate text-sm ${
                  isSelected || unread ? 'font-semibold' : 'font-medium'
                }`}
              >
                {channel.name}
              </span>
            </span>

            {mentions > 0 ? (
              <span className="ml-1 flex h-4 min-w-[16px] items-center justify-center rounded-full bg-[#f23f43] px-1 text-[10px] font-bold text-white">
                {mentions}
              </span>
            ) : unread ? (
              <span className="ml-1 h-2 w-2 shrink-0 rounded-full bg-white" />
            ) : null}
          </button>
        </div>
      );
    }

    if (channel.kind === 'voice') {
      const isConnectedHere = activeVoice?.channelId === channel.id;
      const occupants = voiceStatesByChannel[channel.id] ?? EMPTY_VOICE_LIST;

      return (
        <div key={channel.id} className="px-2 py-[1px]">
          <button
            type="button"
            onClick={() => selectChannel(channel.id)}
            className={`group flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left transition ${
              isConnectedHere
                ? 'bg-[#23a55a]/15 text-[#4ade80]'
                : 'text-[#949ba4] hover:bg-[#2b2d31] hover:text-[#dbdee1]'
            }`}
          >
            <span className="flex min-w-0 items-center gap-1.5">
              <Volume2
                className={`h-4 w-4 shrink-0 ${
                  isConnectedHere
                    ? 'text-[#23a55a]'
                    : 'text-[#80848e] group-hover:text-[#dbdee1]'
                }`}
              />
              <span className="truncate text-sm font-medium">{channel.name}</span>
            </span>

            {occupants.length > 0 && (
              <span className="rounded bg-[#111214] px-1.5 py-0.5 text-[10px] font-semibold text-[#b5bac1]">
                {occupants.length}
              </span>
            )}
          </button>

          {/* Participantes conectados ao vivo na sala de voz */}
          {occupants.length > 0 && (
            <div className="mt-0.5 space-y-0.5 pl-6 pr-1">
              {occupants.map((vs) => {
                const isMe = vs.user.id === currentUser?.id;
                const isSpeakingNow = isMe
                  ? selfSpeaking || vs.speaking
                  : vs.speaking;
                const isMuted = vs.self_mute || vs.server_mute;
                const isDeaf = vs.self_deaf || vs.server_deaf;

                return (
                  <div
                    key={vs.user.id}
                    className="flex items-center justify-between rounded px-1.5 py-1 hover:bg-[#2b2d31]/70"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <div
                        style={{
                          backgroundColor: vs.user.avatar_color || '#5865F2',
                        }}
                        className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[10px] font-bold uppercase text-white transition-shadow duration-100 ${
                          isSpeakingNow ? 'speaking-ring' : ''
                        }`}
                      >
                        {(
                          vs.user.display_name ||
                          vs.user.username ||
                          '?'
                        ).slice(0, 2)}
                      </div>
                      <span
                        className={`truncate text-xs ${
                          isSpeakingNow
                            ? 'font-semibold text-white'
                            : 'text-[#b5bac1]'
                        }`}
                      >
                        {vs.user.display_name || vs.user.username}
                      </span>
                    </div>

                    <div className="flex shrink-0 items-center gap-1 text-[#949ba4]">
                      {isMuted && (
                        <MicOff className="h-3.5 w-3.5 text-[#f23f43]" />
                      )}
                      {isDeaf && (
                        <VolumeX className="h-3.5 w-3.5 text-[#f23f43]" />
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      );
    }

    return null;
  };

  const myStatus: PresenceStatus =
    (currentUser && presences[currentUser.id]) ||
    currentUser?.status ||
    'online';

  const activeVoiceChannel = activeVoice
    ? channelsMap[activeVoice.channelId]
    : null;
  const activeVoiceGuild = activeVoice
    ? useGatewayStore.getState().guilds[activeVoice.guildId]
    : null;

  return (
    <>
      <aside className="flex h-full w-60 shrink-0 flex-col bg-[#1a1b1e]">
        {/* Header da Guild */}
        {guild ? (
          <div className="flex h-12 shrink-0 items-center justify-between border-b border-[#111214] px-3 shadow-sm">
            <div className="flex min-w-0 items-center gap-1.5">
              <h2 className="truncate text-[15px] font-bold text-white">
                {guild.name}
              </h2>
              {currentUser?.id === guild.owner_id && (
                <span title="Dono do Servidor">
                  <Crown className="h-3.5 w-3.5 shrink-0 text-[#f0b232]" />
                </span>
              )}
            </div>

            <div className="flex shrink-0 items-center gap-1">
              <button
                type="button"
                onClick={copyGuildInviteId}
                title="Copiar ID do Servidor para convidar amigos"
                className={`flex items-center gap-1 rounded px-1.5 py-1 text-[11px] font-semibold transition ${
                  copiedInvite
                    ? 'bg-[#23a55a]/20 text-[#4ade80]'
                    : 'text-[#b5bac1] hover:bg-[#2b2d31] hover:text-white'
                }`}
              >
                {copiedInvite ? (
                  <>
                    <Check className="h-3.5 w-3.5" />
                    <span>Copiado</span>
                  </>
                ) : (
                  <Copy className="h-3.5 w-3.5" />
                )}
              </button>

              {canManageChannels && (
                <button
                  type="button"
                  onClick={() => openCreateChannelModal('text', '')}
                  title="Criar Canal"
                  className="rounded p-1 text-[#b5bac1] transition hover:bg-[#2b2d31] hover:text-white"
                >
                  <Plus className="h-4 w-4" />
                </button>
              )}
            </div>
          </div>
        ) : (
          <div className="flex h-12 shrink-0 items-center border-b border-[#111214] px-4">
            <span className="text-sm font-bold text-white">Rustcord</span>
          </div>
        )}

        {/* Árvore Scrollável de Categorias e Canais */}
        <div className="flex-1 overflow-y-auto py-3">
          {!guild ? (
            <div className="px-4 py-8 text-center text-xs leading-relaxed text-[#949ba4]">
              Crie um novo servidor no botão{' '}
              <span className="font-bold text-[#23a55a]">+</span> à esquerda ou
              entre com um ID de convite!
            </div>
          ) : (
            <>
              {/* Canais sem categoria */}
              {uncategorized.length > 0 && (
                <div className="mb-3 space-y-0.5">
                  {uncategorized.map((ch) => renderChannelItem(ch))}
                </div>
              )}

              {/* Categorias Colapsáveis */}
              {categories.map((cat) => {
                const isCollapsed = Boolean(collapsedCategories[cat.id]);
                const children = guildChannels.filter(
                  (c) => c.kind !== 'category' && c.parent_id === cat.id
                );

                return (
                  <div key={cat.id} className="mb-3">
                    <div className="group flex items-center justify-between px-2 py-1">
                      <button
                        type="button"
                        onClick={() => toggleCategory(cat.id)}
                        className="flex min-w-0 flex-1 items-center gap-1 text-left text-[11px] font-bold uppercase tracking-wider text-[#949ba4] transition hover:text-[#dbdee1]"
                      >
                        {isCollapsed ? (
                          <ChevronRight className="h-3 w-3 shrink-0" />
                        ) : (
                          <ChevronDown className="h-3 w-3 shrink-0" />
                        )}
                        <span className="truncate">{cat.name}</span>
                      </button>

                      {canManageChannels && (
                        <button
                          type="button"
                          onClick={() => openCreateChannelModal('text', cat.id)}
                          title={`Criar canal em ${cat.name}`}
                          className="rounded p-0.5 text-[#949ba4] opacity-0 transition hover:text-white group-hover:opacity-100"
                        >
                          <Plus className="h-3.5 w-3.5" />
                        </button>
                      )}
                    </div>

                    {!isCollapsed && (
                      <div className="space-y-0.5">
                        {children.map((ch) => renderChannelItem(ch))}
                      </div>
                    )}
                  </div>
                );
              })}
            </>
          )}
        </div>

        {/* Painel de Voz Conectada (acima da User Control Bar) */}
        {activeVoice && (
          <div className="border-t border-[#111214] bg-[#16171a] px-3 py-2.5">
            <div className="flex items-start justify-between gap-2">
              <div className="min-w-0">
                <div className="flex items-center gap-1.5 text-xs font-bold text-[#23a55a]">
                  <Radio className="h-3.5 w-3.5 animate-pulse" />
                  <span>Voz Conectada</span>
                  {latencyMs !== null && (
                    <span className="font-mono text-[10px] font-normal text-[#4ade80]">
                      {latencyMs} ms
                    </span>
                  )}
                </div>
                <p className="mt-0.5 truncate text-[11px] text-[#949ba4]">
                  {activeVoiceChannel?.name ?? 'Sala de Voz'}
                  {activeVoiceGuild ? ` / ${activeVoiceGuild.name}` : ''}
                </p>
                <p className="mt-0.5 text-[10px] text-[#6d6f78]">
                  {micMode === 'live'
                    ? `Microfone ativo • WebRTC (${webrtcPeerCount} par${webrtcPeerCount === 1 ? '' : 'es'})`
                    : `Modo PTT WebRTC (${webrtcPeerCount} par${webrtcPeerCount === 1 ? '' : 'es'})`}
                </p>
              </div>

              <button
                type="button"
                onClick={leaveVoice}
                title="Desconectar da sala de voz"
                className="rounded-md bg-[#2b2d31] p-1.5 text-[#dbdee1] transition hover:bg-[#f23f43] hover:text-white"
              >
                <PhoneOff className="h-4 w-4" />
              </button>
            </div>

            {micNotice && (
              <p className="mt-1.5 rounded bg-[#111214] px-2 py-1 text-[10px] leading-snug text-[#f0b232]">
                {micNotice}
              </p>
            )}

            {/* Botão Segurar para Falar / Testar VAD */}
            <button
              type="button"
              disabled={selfMute || selfDeaf}
              onMouseDown={() => setSyntheticSpeaking(true)}
              onMouseUp={() => setSyntheticSpeaking(false)}
              onMouseLeave={() => {
                if (selfSpeaking) setSyntheticSpeaking(false);
              }}
              onTouchStart={() => setSyntheticSpeaking(true)}
              onTouchEnd={() => setSyntheticSpeaking(false)}
              className={`mt-2 flex w-full select-none items-center justify-center gap-1.5 rounded-md py-1.5 text-[11px] font-semibold transition ${
                selfMute || selfDeaf
                  ? 'cursor-not-allowed bg-[#2b2d31]/50 text-[#6d6f78]'
                  : selfSpeaking
                    ? 'bg-[#23a55a] text-white shadow-md shadow-[#23a55a]/30'
                    : 'bg-[#2b2d31] text-[#dbdee1] hover:bg-[#35373c]'
              }`}
            >
              <Mic className="h-3.5 w-3.5" />
              <span>
                {selfMute || selfDeaf
                  ? 'Desative o Mute para Falar'
                  : selfSpeaking
                    ? 'Transmitindo Voz (VAD Ativo)...'
                    : 'Segurar p/ Falar / Testar Voz'}
              </span>
            </button>
          </div>
        )}

        {/* User Control Bar fixa no rodapé */}
        {currentUser && (
          <div className="relative flex h-[54px] shrink-0 items-center justify-between border-t border-[#111214] bg-[#141517] px-2">
            {/* Popover Seletor de Status */}
            {statusMenuOpen && (
              <div className="absolute bottom-14 left-2 right-2 z-40 rounded-lg border border-[#2b2d31] bg-[#111214] p-1.5 shadow-2xl">
                <div className="px-2 py-1 text-[10px] font-bold uppercase tracking-wider text-[#949ba4]">
                  Definir Presença
                </div>
                {(
                  ['online', 'idle', 'dnd', 'offline'] as PresenceStatus[]
                ).map((st) => {
                  const meta = PRESENCE_META[st];
                  const active = myStatus === st;
                  return (
                    <button
                      key={st}
                      type="button"
                      onClick={() => {
                        setMyPresence(st);
                        setStatusMenuOpen(false);
                      }}
                      className={`flex w-full items-center gap-2.5 rounded-md px-2 py-1.5 text-left transition ${
                        active
                          ? 'bg-[#5865F2]/20 text-white'
                          : 'text-[#dbdee1] hover:bg-[#2b2d31]'
                      }`}
                    >
                      <span
                        className={`h-2.5 w-2.5 shrink-0 rounded-full ${meta.dotClass}`}
                      />
                      <div className="min-w-0 flex-1">
                        <div className="truncate text-xs font-semibold">
                          {meta.label}
                        </div>
                        <div className="truncate text-[10px] text-[#949ba4]">
                          {meta.desc}
                        </div>
                      </div>
                    </button>
                  );
                })}
              </div>
            )}

            {/* Avatar + Nome + Status */}
            <button
              type="button"
              onClick={() => setStatusMenuOpen((v) => !v)}
              title="Clique para alterar seu status de presença"
              className="flex min-w-0 flex-1 items-center gap-2 rounded-md p-1 text-left transition hover:bg-[#2b2d31]"
            >
              <div className="relative shrink-0">
                <div
                  style={{
                    backgroundColor: currentUser.avatar_color || '#5865F2',
                  }}
                  className="flex h-8 w-8 items-center justify-center rounded-full text-xs font-bold uppercase text-white"
                >
                  {(currentUser.display_name || currentUser.username).slice(0, 2)}
                </div>
                <span
                  className={`absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-[#141517] ${PRESENCE_META[myStatus].dotClass}`}
                />
              </div>

              <div className="min-w-0 flex-1">
                <div className="truncate text-xs font-bold leading-tight text-white">
                  {currentUser.display_name || currentUser.username}
                </div>
                <div className="truncate text-[10px] leading-tight text-[#949ba4]">
                  @{currentUser.username}
                </div>
              </div>
            </button>

            {/* Controles Mute, Deafen e Logout */}
            <div className="flex shrink-0 items-center gap-0.5">
              <button
                type="button"
                onClick={toggleSelfMute}
                title={selfMute ? 'Ativar Microfone' : 'Silenciar Microfone'}
                className={`rounded-md p-1.5 transition hover:bg-[#2b2d31] ${
                  selfMute ? 'text-[#f23f43]' : 'text-[#b5bac1] hover:text-white'
                }`}
              >
                {selfMute ? (
                  <MicOff className="h-4 w-4" />
                ) : (
                  <Mic className="h-4 w-4" />
                )}
              </button>

              <button
                type="button"
                onClick={toggleSelfDeaf}
                title={selfDeaf ? 'Reativar Áudio' : 'Desativar Áudio (Deafen)'}
                className={`rounded-md p-1.5 transition hover:bg-[#2b2d31] ${
                  selfDeaf ? 'text-[#f23f43]' : 'text-[#b5bac1] hover:text-white'
                }`}
              >
                {selfDeaf ? (
                  <VolumeX className="h-4 w-4" />
                ) : (
                  <Headphones className="h-4 w-4" />
                )}
              </button>

              <button
                type="button"
                onClick={logout}
                title="Sair da conta"
                className="rounded-md p-1.5 text-[#b5bac1] transition hover:bg-[#f23f43]/20 hover:text-[#f23f43]"
              >
                <LogOut className="h-4 w-4" />
              </button>
            </div>
          </div>
        )}
      </aside>

      {/* Modal Criar Canal */}
      {channelModalOpen && guild && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-[2px]"
          onClick={() => !creatingChan && setChannelModalOpen(false)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-[#2b2d31] bg-[#2b2d31] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-[#1e1f22] px-6 py-4">
              <div>
                <h2 className="text-lg font-bold text-white">Criar Canal</h2>
                <p className="text-xs text-[#949ba4]">em {guild.name}</p>
              </div>
              <button
                type="button"
                onClick={() => setChannelModalOpen(false)}
                className="rounded p-1 text-[#949ba4] hover:bg-[#35373c] hover:text-white"
              >
                <X className="h-5 w-5" />
              </button>
            </div>

            <form onSubmit={handleCreateChannelSubmit} className="space-y-4 p-6">
              {chanError && (
                <div className="rounded-md border border-[#f23f43]/40 bg-[#f23f43]/10 px-3 py-2 text-xs text-[#ffb4b6]">
                  {chanError}
                </div>
              )}

              <div>
                <label className="mb-2 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
                  Tipo de Canal
                </label>
                <div className="grid grid-cols-3 gap-2">
                  {(
                    [
                      { kind: 'text', label: 'Texto', icon: Hash },
                      { kind: 'voice', label: 'Voz', icon: Volume2 },
                      { kind: 'category', label: 'Categoria', icon: ChevronDown },
                    ] as const
                  ).map((opt) => {
                    const Icon = opt.icon;
                    const active = newChanKind === opt.kind;
                    return (
                      <button
                        key={opt.kind}
                        type="button"
                        onClick={() => setNewChanKind(opt.kind)}
                        className={`flex items-center justify-center gap-1.5 rounded-md border py-2 text-xs font-semibold transition ${
                          active
                            ? 'border-[#5865F2] bg-[#5865F2]/20 text-white'
                            : 'border-[#1e1f22] bg-[#1e1f22] text-[#949ba4] hover:text-white'
                        }`}
                      >
                        <Icon className="h-3.5 w-3.5" />
                        <span>{opt.label}</span>
                      </button>
                    );
                  })}
                </div>
              </div>

              {newChanKind !== 'category' && categories.length > 0 && (
                <div>
                  <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
                    Categoria
                  </label>
                  <select
                    value={newChanParentId}
                    onChange={(e) => setNewChanParentId(e.target.value)}
                    className="w-full rounded-md border border-[#1e1f22] bg-[#1e1f22] px-3 py-2 text-xs text-white outline-none focus:border-[#5865F2]"
                  >
                    <option value="">Sem categoria</option>
                    {categories.map((cat) => (
                      <option key={cat.id} value={cat.id}>
                        {cat.name}
                      </option>
                    ))}
                  </select>
                </div>
              )}

              <div>
                <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
                  Nome do {newChanKind === 'category' ? 'Grupo' : 'Canal'}
                </label>
                <input
                  type="text"
                  autoFocus
                  value={newChanName}
                  onChange={(e) => setNewChanName(e.target.value)}
                  placeholder={
                    newChanKind === 'text'
                      ? 'novo-canal'
                      : newChanKind === 'voice'
                        ? 'Sala de Voz'
                        : 'CATEGORIA'
                  }
                  className="w-full rounded-md border border-[#1e1f22] bg-[#1e1f22] px-3.5 py-2 text-sm text-white placeholder-[#6d6f78] outline-none focus:border-[#5865F2]"
                />
              </div>

              {newChanKind === 'text' && (
                <div>
                  <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
                    Tópico{' '}
                    <span className="font-normal normal-case text-[#949ba4]">
                      (opcional)
                    </span>
                  </label>
                  <input
                    type="text"
                    value={newChanTopic}
                    onChange={(e) => setNewChanTopic(e.target.value)}
                    placeholder="Sobre o que conversamos neste canal?"
                    className="w-full rounded-md border border-[#1e1f22] bg-[#1e1f22] px-3.5 py-2 text-xs text-white placeholder-[#6d6f78] outline-none focus:border-[#5865F2]"
                  />
                </div>
              )}

              <div className="flex items-center justify-end gap-3 pt-2">
                <button
                  type="button"
                  onClick={() => setChannelModalOpen(false)}
                  className="px-3 py-2 text-xs font-semibold text-[#b5bac1] hover:underline"
                >
                  Cancelar
                </button>
                <button
                  type="submit"
                  disabled={creatingChan}
                  className="rounded-md bg-[#5865F2] px-5 py-2 text-xs font-semibold text-white transition hover:bg-[#4752C4] disabled:opacity-60"
                >
                  {creatingChan ? 'Criando...' : 'Criar Canal'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </>
  );
};
