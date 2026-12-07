import React, { useState } from 'react';
import { Plus, Radio, Search, Users, X, MessageSquare, LogOut, Mic, MicOff, Headphones } from 'lucide-react';
import { useGatewayStore } from '../../../entities/gateway';
import { isChannelUnread } from '../../../shared/lib';
import type { Snowflake, UserDto } from '../../../shared/types';

export const DmSidebar: React.FC = () => {
  const dmOrder = useGatewayStore((s) => s.dmOrder);
  const dmChannels = useGatewayStore((s) => s.dmChannels);
  const selectedDmChannelId = useGatewayStore((s) => s.selectedDmChannelId);
  const selectDmChannel = useGatewayStore((s) => s.selectDmChannel);
  const openDirectMessage = useGatewayStore((s) => s.openDirectMessage);
  const directoryUsers = useGatewayStore((s) => s.directoryUsers);
  const fetchDirectoryUsers = useGatewayStore((s) => s.fetchDirectoryUsers);
  const lastMessageIdByChannel = useGatewayStore((s) => s.lastMessageIdByChannel);
  const readStates = useGatewayStore((s) => s.readStates);
  const presences = useGatewayStore((s) => s.presences);

  const currentUser = useGatewayStore((s) => s.currentUser);
  const activeVoice = useGatewayStore((s) => s.activeVoice);
  const leaveVoice = useGatewayStore((s) => s.leaveVoice);
  const selfMute = useGatewayStore((s) => s.selfMute);
  const selfDeaf = useGatewayStore((s) => s.selfDeaf);
  const toggleSelfMute = useGatewayStore((s) => s.toggleSelfMute);
  const toggleSelfDeaf = useGatewayStore((s) => s.toggleSelfDeaf);
  const logout = useGatewayStore((s) => s.logout);
  const setMyPresence = useGatewayStore((s) => s.setMyPresence);

  const [modalOpen, setModalOpen] = useState(false);
  const [searchFilter, setSearchFilter] = useState('');
  const [presenceMenuOpen, setPresenceMenuOpen] = useState(false);

  const handleOpenDmModal = async () => {
    await fetchDirectoryUsers();
    setSearchFilter('');
    setModalOpen(true);
  };

  const filteredDirectory = directoryUsers.filter((u) => {
    if (currentUser && u.id === currentUser.id) return false;
    const q = searchFilter.toLowerCase();
    return (
      u.username.toLowerCase().includes(q) ||
      (u.display_name && u.display_name.toLowerCase().includes(q))
    );
  });

  return (
    <aside className="flex h-full w-[240px] shrink-0 flex-col bg-[#2b2d31] select-none">
      {/* Topo / Título */}
      <div className="flex h-12 items-center justify-between border-b border-[#1f2023] px-4 shadow-[0_1px_2px_rgba(0,0,0,0.2)]">
        <span className="text-sm font-semibold text-white">Mensagens Diretas</span>
        <button
          type="button"
          onClick={() => void handleOpenDmModal()}
          title="Nova Mensagem Direta"
          className="rounded p-1 text-[#949ba4] hover:bg-[#35373c] hover:text-white transition"
        >
          <Plus className="h-5 w-5" />
        </button>
      </div>

      {/* Lista de Conversas DMs */}
      <div className="no-scrollbar flex-1 overflow-y-auto px-2 py-3 space-y-0.5">
        {dmOrder.length === 0 ? (
          <div className="px-3 py-6 text-center text-xs text-[#949ba4]">
            Nenhuma conversa iniciada. Clique em <strong className="text-white">+</strong> para conversar com usuários.
          </div>
        ) : (
          dmOrder.map((dmId) => {
            const dm = dmChannels[dmId];
            if (!dm) return null;
            const recipient = dm.recipient;
            const isSelected = selectedDmChannelId === dmId;
            const lastMsgId = lastMessageIdByChannel[dmId];
            const rs = readStates[dmId];
            const hasUnread = isChannelUnread(lastMsgId, rs?.last_message_id);
            const status = presences[recipient.id] || recipient.status || 'offline';

            return (
              <button
                key={dmId}
                type="button"
                onClick={() => selectDmChannel(dmId)}
                className={`group flex w-full items-center gap-3 rounded-md px-2.5 py-2 text-left transition ${
                  isSelected
                    ? 'bg-[#35373c] text-white'
                    : 'text-[#949ba4] hover:bg-[#35373c]/60 hover:text-[#dbdee1]'
                }`}
              >
                <div className="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-[#5865F2] font-semibold text-white text-xs">
                  {recipient.display_name?.slice(0, 2).toUpperCase() ||
                    recipient.username.slice(0, 2).toUpperCase()}
                  <span
                    className={`absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-[#2b2d31] ${
                      status === 'online'
                        ? 'bg-[#23a55a]'
                        : status === 'idle'
                        ? 'bg-[#f0b232]'
                        : status === 'dnd'
                        ? 'bg-[#f23f43]'
                        : 'bg-[#80848e]'
                    }`}
                  />
                </div>
                <div className="flex flex-1 flex-col truncate">
                  <span
                    className={`text-sm font-medium truncate ${
                      hasUnread && !isSelected ? 'text-white font-bold' : ''
                    }`}
                  >
                    {recipient.display_name || recipient.username}
                  </span>
                  <span className="text-[11px] text-[#949ba4] truncate">
                    @{recipient.username}
                  </span>
                </div>
                {hasUnread && !isSelected && (
                  <span className="h-2 w-2 rounded-full bg-[#f23f43]" />
                )}
              </button>
            );
          })
        )}
      </div>

      {/* Barra de Voz Conectada (se ativa) */}
      {activeVoice && (
        <div className="border-b border-[#1f2023] bg-[#111214]/80 p-2.5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 truncate">
              <Radio className="h-4 w-4 shrink-0 text-[#23a55a] animate-pulse" />
              <div className="truncate">
                <p className="text-xs font-semibold text-[#23a55a]">Voz Conectada</p>
                <p className="text-[10px] text-[#949ba4] truncate">Canal de Voz Ativo</p>
              </div>
            </div>
            <button
              type="button"
              onClick={() => leaveVoice()}
              className="rounded bg-[#f23f43]/20 px-2 py-1 text-[11px] font-semibold text-[#f23f43] hover:bg-[#f23f43] hover:text-white transition"
            >
              Desconectar
            </button>
          </div>
        </div>
      )}

      {/* User Control Bar (Rodapé) */}
      {currentUser && (
        <div className="relative flex h-[52px] items-center justify-between bg-[#232428] px-2">
          {presenceMenuOpen && (
            <div className="absolute bottom-14 left-2 z-50 w-48 rounded-lg border border-[#1f2023] bg-[#111214] p-1.5 shadow-xl">
              <button
                type="button"
                onClick={() => {
                  setMyPresence('online');
                  setPresenceMenuOpen(false);
                }}
                className="flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-xs text-white hover:bg-[#5865F2]"
              >
                <span className="h-2.5 w-2.5 rounded-full bg-[#23a55a]" /> Online
              </button>
              <button
                type="button"
                onClick={() => {
                  setMyPresence('idle');
                  setPresenceMenuOpen(false);
                }}
                className="flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-xs text-white hover:bg-[#5865F2]"
              >
                <span className="h-2.5 w-2.5 rounded-full bg-[#f0b232]" /> Ausente
              </button>
              <button
                type="button"
                onClick={() => {
                  setMyPresence('dnd');
                  setPresenceMenuOpen(false);
                }}
                className="flex w-full items-center gap-2 rounded px-2.5 py-1.5 text-xs text-white hover:bg-[#5865F2]"
              >
                <span className="h-2.5 w-2.5 rounded-full bg-[#f23f43]" /> Não Perturbe
              </button>
            </div>
          )}

          <div
            onClick={() => setPresenceMenuOpen(!presenceMenuOpen)}
            className="flex items-center gap-2 cursor-pointer rounded p-1 hover:bg-[#35373c] transition truncate mr-1"
          >
            <div className="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-[#5865F2] font-bold text-white text-xs">
              {currentUser.display_name?.slice(0, 2).toUpperCase() ||
                currentUser.username.slice(0, 2).toUpperCase()}
              <span
                className={`absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-[#232428] ${
                  currentUser.status === 'online'
                    ? 'bg-[#23a55a]'
                    : currentUser.status === 'idle'
                    ? 'bg-[#f0b232]'
                    : currentUser.status === 'dnd'
                    ? 'bg-[#f23f43]'
                    : 'bg-[#80848e]'
                }`}
              />
            </div>
            <div className="flex flex-col truncate">
              <span className="text-xs font-semibold text-white truncate">
                {currentUser.display_name || currentUser.username}
              </span>
              <span className="text-[10px] text-[#949ba4] truncate">
                @{currentUser.username}
              </span>
            </div>
          </div>

          <div className="flex items-center gap-0.5">
            <button
              type="button"
              onClick={toggleSelfMute}
              title={selfMute ? 'Ativar Microfone' : 'Mutar Microfone'}
              className={`rounded p-1.5 transition ${
                selfMute ? 'text-[#f23f43] bg-[#f23f43]/10' : 'text-[#b5bac1] hover:bg-[#35373c] hover:text-white'
              }`}
            >
              {selfMute ? <MicOff className="h-4 w-4" /> : <Mic className="h-4 w-4" />}
            </button>
            <button
              type="button"
              onClick={toggleSelfDeaf}
              title={selfDeaf ? 'Ativar Áudio' : 'Ensurdecer'}
              className={`rounded p-1.5 transition ${
                selfDeaf ? 'text-[#f23f43] bg-[#f23f43]/10' : 'text-[#b5bac1] hover:bg-[#35373c] hover:text-white'
              }`}
            >
              <Headphones className="h-4 w-4" />
            </button>
            <button
              type="button"
              onClick={logout}
              title="Sair (Logout)"
              className="rounded p-1.5 text-[#b5bac1] hover:bg-[#35373c] hover:text-[#f23f43] transition"
            >
              <LogOut className="h-4 w-4" />
            </button>
          </div>
        </div>
      )}

      {/* Modal Nova Conversa / Listar Diretório de Usuários */}
      {modalOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-[2px]"
          onClick={() => setModalOpen(false)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-xl border border-[#2b2d31] bg-[#2b2d31] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-[#1e1f22] px-6 py-4">
              <h2 className="text-lg font-bold text-white flex items-center gap-2">
                <Users className="h-5 w-5 text-[#5865F2]" /> Iniciar Conversa Direta
              </h2>
              <button
                type="button"
                onClick={() => setModalOpen(false)}
                className="rounded p-1 text-[#949ba4] hover:bg-[#35373c] hover:text-white"
              >
                <X className="h-5 w-5" />
              </button>
            </div>

            <div className="p-4">
              <div className="relative mb-4">
                <Search className="absolute left-3 top-3 h-4 w-4 text-[#949ba4]" />
                <input
                  type="text"
                  autoFocus
                  value={searchFilter}
                  onChange={(e) => setSearchFilter(e.target.value)}
                  placeholder="Pesquisar por nome ou @username"
                  className="w-full rounded-md border border-[#1e1f22] bg-[#1e1f22] pl-9 pr-3.5 py-2 text-sm text-white placeholder-[#6d6f78] outline-none focus:border-[#5865F2]"
                />
              </div>

              <div className="no-scrollbar max-h-72 overflow-y-auto space-y-1">
                {filteredDirectory.length === 0 ? (
                  <div className="py-6 text-center text-xs text-[#949ba4]">
                    Nenhum usuário encontrado.
                  </div>
                ) : (
                  filteredDirectory.map((u: UserDto) => {
                    const status = presences[u.id] || u.status || 'offline';
                    return (
                      <div
                        key={u.id}
                        className="flex items-center justify-between rounded-lg p-2 hover:bg-[#35373c] transition"
                      >
                        <div className="flex items-center gap-3 truncate">
                          <div className="relative flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-[#5865F2] font-semibold text-white text-xs">
                            {u.display_name?.slice(0, 2).toUpperCase() ||
                              u.username.slice(0, 2).toUpperCase()}
                            <span
                              className={`absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-[#2b2d31] ${
                                status === 'online'
                                  ? 'bg-[#23a55a]'
                                  : status === 'idle'
                                  ? 'bg-[#f0b232]'
                                  : status === 'dnd'
                                  ? 'bg-[#f23f43]'
                                  : 'bg-[#80848e]'
                              }`}
                            />
                          </div>
                          <div className="truncate">
                            <p className="text-sm font-semibold text-white truncate">
                              {u.display_name || u.username}
                            </p>
                            <p className="text-xs text-[#949ba4] truncate">@{u.username}</p>
                          </div>
                        </div>

                        <button
                          type="button"
                          onClick={() => {
                            setModalOpen(false);
                            void openDirectMessage(u.id);
                          }}
                          className="flex items-center gap-1 rounded bg-[#5865F2] px-3 py-1.5 text-xs font-semibold text-white hover:bg-[#4752C4] transition"
                        >
                          <MessageSquare className="h-3.5 w-3.5" /> Conversar
                        </button>
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          </div>
        </div>
      )}
    </aside>
  );
};
