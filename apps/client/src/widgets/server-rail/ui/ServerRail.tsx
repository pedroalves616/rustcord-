import React, { useState } from 'react';
import { Plus, Radio, UserPlus, X } from 'lucide-react';
import { useGatewayStore } from '../../../entities/gateway';
import { isChannelUnread } from '../../../shared/lib';
import type { Snowflake } from '../../../shared/types';

const GUILD_PALETTE = [
  '#5865F2',
  '#23a55a',
  '#eb459e',
  '#f0b232',
  '#e67e22',
  '#3498db',
  '#9b59b6',
];

function pickGuildAccent(id: Snowflake): string {
  let hash = 0;
  for (let i = 0; i < id.length; i += 1) {
    hash = (hash * 31 + id.charCodeAt(i)) >>> 0;
  }
  return GUILD_PALETTE[hash % GUILD_PALETTE.length];
}

export const ServerRail: React.FC = () => {
  const guildOrder = useGatewayStore((s) => s.guildOrder);
  const guilds = useGatewayStore((s) => s.guilds);
  const channels = useGatewayStore((s) => s.channels);
  const selectedGuildId = useGatewayStore((s) => s.selectedGuildId);
  const selectedChannelId = useGatewayStore((s) => s.selectedChannelId);
  const lastMessageIdByChannel = useGatewayStore((s) => s.lastMessageIdByChannel);
  const readStates = useGatewayStore((s) => s.readStates);
  const viewMode = useGatewayStore((s) => s.viewMode);
  const dmOrder = useGatewayStore((s) => s.dmOrder);
  const selectGuild = useGatewayStore((s) => s.selectGuild);
  const selectHomeDms = useGatewayStore((s) => s.selectHomeDms);
  const createGuild = useGatewayStore((s) => s.createGuild);
  const joinGuildById = useGatewayStore((s) => s.joinGuildById);

  const [modalOpen, setModalOpen] = useState(false);
  const [modalTab, setModalTab] = useState<'create' | 'join'>('create');
  const [guildName, setGuildName] = useState('');
  const [inviteGuildId, setInviteGuildId] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);

  const openModal = (tab: 'create' | 'join') => {
    setModalTab(tab);
    setGuildName('');
    setInviteGuildId('');
    setModalError(null);
    setModalOpen(true);
  };

  const handleGuildModalSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setModalError(null);
    setSubmitting(true);

    try {
      if (modalTab === 'create') {
        if (guildName.trim().length < 2) {
          setModalError('Digite um nome com pelo menos 2 caracteres.');
          setSubmitting(false);
          return;
        }
        await createGuild(guildName.trim());
      } else {
        const cleanId = inviteGuildId.trim();
        if (!/^\d+$/.test(cleanId)) {
          setModalError(
            'Informe um ID Snowflake numérico válido (copiado no topo de um servidor).'
          );
          setSubmitting(false);
          return;
        }
        await joinGuildById(cleanId);
      }
      setModalOpen(false);
    } catch (err) {
      setModalError(
        err instanceof Error ? err.message : 'Operação recusada pelo servidor.'
      );
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <>
      <aside className="flex h-full w-[72px] shrink-0 flex-col items-center bg-[#111214] py-3">
        {/* Ícone Rustcord no topo */}
        <div className="group relative mb-2 flex w-full items-center justify-center">
          <span
            className={`absolute left-0 w-1 rounded-r-full bg-white transition-all duration-150 ${
              viewMode === 'dms'
                ? 'h-10'
                : dmOrder.some((dmId) =>
                    isChannelUnread(
                      lastMessageIdByChannel[dmId],
                      readStates[dmId]?.last_message_id
                    )
                  )
                ? 'h-2 group-hover:h-5'
                : 'h-0 group-hover:h-5'
            }`}
          />
          <button
            type="button"
            onClick={() => selectHomeDms()}
            title="Mensagens Diretas e Início (Rustcord)"
            className={`relative flex h-12 w-12 items-center justify-center text-white shadow-md transition-all duration-150 ${
              viewMode === 'dms'
                ? 'rounded-[16px] bg-[#5865F2]'
                : 'rounded-[24px] bg-[#313338] hover:rounded-[16px] hover:bg-[#5865F2]'
            }`}
          >
            <Radio className="h-6 w-6" />
            {dmOrder.some((dmId) =>
              isChannelUnread(
                lastMessageIdByChannel[dmId],
                readStates[dmId]?.last_message_id
              )
            ) &&
              viewMode !== 'dms' && (
                <span className="absolute -bottom-0.5 -right-0.5 h-3.5 w-3.5 rounded-full border-[3px] border-[#111214] bg-[#f23f43]" />
              )}
          </button>
        </div>

        {/* Divisor horizontal */}
        <div className="mb-2 h-[2px] w-8 rounded-full bg-[#2b2d31]" />

        {/* Lista de Servidores (Guilds) */}
        <div className="no-scrollbar flex w-full flex-1 flex-col items-center gap-2 overflow-y-auto py-1">
          {guildOrder.map((gid) => {
            const guild = guilds[gid];
            if (!guild) return null;

            const isSelected = selectedGuildId === gid;

            let hasUnread = false;
            let totalMentions = 0;

            for (const cid of guild.channelIds) {
              const ch = channels[cid];
              if (!ch || ch.kind !== 'text') continue;
              const rs = readStates[cid];
              totalMentions += rs?.mention_count ?? 0;

              if (cid !== selectedChannelId) {
                const lastMsgId = lastMessageIdByChannel[cid];
                if (isChannelUnread(lastMsgId, rs?.last_message_id)) {
                  hasUnread = true;
                }
              }
            }

            const accent = pickGuildAccent(gid);

            return (
              <div
                key={gid}
                className="group relative flex w-full items-center justify-center"
              >
                {/* Pill lateral animada */}
                <span
                  className={`absolute left-0 w-1 rounded-r-full bg-white transition-all duration-150 ${
                    isSelected
                      ? 'h-10'
                      : hasUnread || totalMentions > 0
                        ? 'h-2 group-hover:h-5'
                        : 'h-0 group-hover:h-5'
                  }`}
                />

                <button
                  type="button"
                  onClick={() => selectGuild(gid)}
                  title={guild.name}
                  style={isSelected ? { backgroundColor: accent } : undefined}
                  className={`relative flex h-12 w-12 items-center justify-center text-sm font-bold tracking-tight transition-all duration-150 ${
                    isSelected
                      ? 'rounded-[16px] text-white shadow-lg'
                      : 'rounded-[24px] bg-[#313338] text-[#dbdee1] hover:rounded-[16px] hover:bg-[#5865F2] hover:text-white'
                  }`}
                >
                  <span className="select-none uppercase">
                    {(guild.icon_initials || guild.name.slice(0, 2)).slice(0, 3)}
                  </span>

                  {/* Badge vermelha de menções ou não lidos */}
                  {totalMentions > 0 ? (
                    <span className="absolute -bottom-1 -right-1 flex h-5 min-w-[20px] items-center justify-center rounded-full border-[3px] border-[#111214] bg-[#f23f43] px-1 text-[10px] font-extrabold text-white">
                      {totalMentions > 99 ? '99+' : totalMentions}
                    </span>
                  ) : hasUnread && !isSelected ? (
                    <span className="absolute -bottom-0.5 -right-0.5 h-3.5 w-3.5 rounded-full border-[3px] border-[#111214] bg-[#f23f43]" />
                  ) : null}
                </button>
              </div>
            );
          })}

          {/* Botão + Criar Servidor */}
          <div className="group relative mt-1 flex w-full items-center justify-center">
            <button
              type="button"
              onClick={() => openModal('create')}
              title="Criar um Servidor ou Entrar por ID"
              className="flex h-12 w-12 items-center justify-center rounded-[24px] bg-[#313338] text-[#23a55a] transition-all duration-150 hover:rounded-[16px] hover:bg-[#23a55a] hover:text-white"
            >
              <Plus className="h-6 w-6" />
            </button>
          </div>

          {/* Botão rápido Entrar por ID de Convite */}
          <div className="group relative flex w-full items-center justify-center">
            <button
              type="button"
              onClick={() => openModal('join')}
              title="Entrar em Servidor existente por ID Snowflake"
              className="flex h-12 w-12 items-center justify-center rounded-[24px] bg-[#313338] text-[#b5bac1] transition-all duration-150 hover:rounded-[16px] hover:bg-[#5865F2] hover:text-white"
            >
              <UserPlus className="h-5 w-5" />
            </button>
          </div>
        </div>
      </aside>

      {/* Modal Criar ou Entrar em Servidor */}
      {modalOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-[2px]"
          onClick={() => !submitting && setModalOpen(false)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-[#2b2d31] bg-[#2b2d31] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-[#1e1f22] px-6 py-4">
              <h2 className="text-lg font-bold text-white">
                {modalTab === 'create'
                  ? 'Criar um Servidor'
                  : 'Entrar por ID de Servidor'}
              </h2>
              <button
                type="button"
                onClick={() => setModalOpen(false)}
                className="rounded p-1 text-[#949ba4] hover:bg-[#35373c] hover:text-white"
              >
                <X className="h-5 w-5" />
              </button>
            </div>

            {/* Abas */}
            <div className="grid grid-cols-2 gap-1 bg-[#1e1f22] p-1.5">
              <button
                type="button"
                onClick={() => {
                  setModalTab('create');
                  setModalError(null);
                }}
                className={`rounded-md py-1.5 text-xs font-semibold transition ${
                  modalTab === 'create'
                    ? 'bg-[#5865F2] text-white'
                    : 'text-[#949ba4] hover:text-white'
                }`}
              >
                Criar Novo Servidor
              </button>
              <button
                type="button"
                onClick={() => {
                  setModalTab('join');
                  setModalError(null);
                }}
                className={`rounded-md py-1.5 text-xs font-semibold transition ${
                  modalTab === 'join'
                    ? 'bg-[#5865F2] text-white'
                    : 'text-[#949ba4] hover:text-white'
                }`}
              >
                Entrar com ID (Convite)
              </button>
            </div>

            <form onSubmit={handleGuildModalSubmit} className="p-6">
              {modalError && (
                <div className="mb-4 rounded-md border border-[#f23f43]/40 bg-[#f23f43]/10 px-3 py-2 text-xs text-[#ffb4b6]">
                  {modalError}
                </div>
              )}

              {modalTab === 'create' ? (
                <div>
                  <p className="mb-4 text-xs leading-relaxed text-[#b5bac1]">
                    Seu servidor é onde você e seus amigos conversam por texto e
                    voz com latência ultrabaixa em Rust.
                  </p>
                  <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
                    Nome do Servidor
                  </label>
                  <input
                    type="text"
                    autoFocus
                    value={guildName}
                    onChange={(e) => setGuildName(e.target.value)}
                    placeholder="Ex: Rustaceans Brasil"
                    className="w-full rounded-md border border-[#1e1f22] bg-[#1e1f22] px-3.5 py-2.5 text-sm text-white placeholder-[#6d6f78] outline-none focus:border-[#5865F2]"
                  />
                </div>
              ) : (
                <div>
                  <p className="mb-4 text-xs leading-relaxed text-[#b5bac1]">
                    Cole abaixo o ID Snowflake de 64 bits do servidor (qualquer
                    membro pode copiar o ID no topo da barra lateral do servidor).
                  </p>
                  <label className="mb-1.5 block text-[11px] font-bold uppercase tracking-wider text-[#b5bac1]">
                    ID do Servidor (Snowflake)
                  </label>
                  <input
                    type="text"
                    autoFocus
                    value={inviteGuildId}
                    onChange={(e) => setInviteGuildId(e.target.value)}
                    placeholder="Ex: 175628491029384704"
                    className="w-full rounded-md border border-[#1e1f22] bg-[#1e1f22] px-3.5 py-2.5 font-mono text-sm text-white placeholder-[#6d6f78] outline-none focus:border-[#5865F2]"
                  />
                </div>
              )}

              <div className="mt-6 flex items-center justify-end gap-3">
                <button
                  type="button"
                  onClick={() => setModalOpen(false)}
                  className="px-3 py-2 text-xs font-semibold text-[#b5bac1] hover:underline"
                >
                  Cancelar
                </button>
                <button
                  type="submit"
                  disabled={submitting}
                  className="rounded-md bg-[#5865F2] px-5 py-2 text-xs font-semibold text-white transition hover:bg-[#4752C4] disabled:opacity-60"
                >
                  {submitting
                    ? 'Processando...'
                    : modalTab === 'create'
                      ? 'Criar Servidor'
                      : 'Entrar no Servidor'}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </>
  );
};
