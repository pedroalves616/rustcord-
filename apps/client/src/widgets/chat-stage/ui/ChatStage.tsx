import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  ArrowUp,
  AtSign,
  Download,
  FileText,
  Hash,
  MessageSquare,
  Paperclip,
  Pencil,
  RefreshCw,
  Reply,
  Send,
  SmilePlus,
  Trash2,
  Users,
  Wifi,
  WifiOff,
  X,
} from 'lucide-react';
import { useGatewayStore, type TypingEntry } from '../../../entities/gateway';
import { DesktopWindowControls } from '../../../features/desktop-controls';
import {
  computeMemberGuildPermissions,
  formatDiscordTimestamp,
  formatShortTime,
  getMemberTopRoleColor,
  hasPermission,
  PermissionBits,
} from '../../../shared/lib';
import { resolveMediaUrl } from '../../../shared/api';
import type {
  AttachmentUploadInput,
  ClientMessage,
  GuildMemberDto,
  RoleDto,
  Snowflake,
} from '../../../shared/types';

const EMPTY_MESSAGES: ClientMessage[] = [];
const EMPTY_MEMBERS: GuildMemberDto[] = [];
const EMPTY_ROLES: RoleDto[] = [];
const EMPTY_TYPING: Record<Snowflake, TypingEntry> = {};

const GROUP_WINDOW_MS = 5 * 60 * 1000;
const QUICK_EMOJIS = ['🦀', '🔥', '❤️', '🚀', '👍', '😂', '🎉', '👀'];

const RichMessageText: React.FC<{ content: string; myUsername?: string }> = ({
  content,
  myUsername,
}) => {
  const segments = useMemo(() => {
    const codeBlockRegex = /```([a-zA-Z0-9_+-]*)\n?([\s\S]*?)```/g;
    const parts: Array<
      | { type: 'text'; value: string }
      | { type: 'codeblock'; lang: string; code: string }
    > = [];

    let lastIndex = 0;
    let match: RegExpExecArray | null = codeBlockRegex.exec(content);
    while (match !== null) {
      if (match.index > lastIndex) {
        parts.push({
          type: 'text',
          value: content.slice(lastIndex, match.index),
        });
      }
      parts.push({
        type: 'codeblock',
        lang: match[1] || 'rust',
        code: match[2].replace(/\n$/, ''),
      });
      lastIndex = codeBlockRegex.lastIndex;
      match = codeBlockRegex.exec(content);
    }

    if (lastIndex < content.length) {
      parts.push({ type: 'text', value: content.slice(lastIndex) });
    }
    return parts;
  }, [content]);

  const renderInlineTokens = (text: string, keyPrefix: string) => {
    const tokenRegex =
      /(`[^`\n]+`|\*\*[^*\n]+\*\*|@[a-zA-Z0-9_.-]+|https?:\/\/[^\s<]+)/g;
    const nodes: React.ReactNode[] = [];
    let last = 0;
    let idx = 0;
    let m: RegExpExecArray | null = tokenRegex.exec(text);

    while (m !== null) {
      if (m.index > last) {
        nodes.push(text.slice(last, m.index));
      }
      const token = m[0];
      const key = `${keyPrefix}-${idx++}`;

      if (token.startsWith('`') && token.endsWith('`')) {
        nodes.push(
          <code
            key={key}
            className="rounded bg-[#141517] px-1.5 py-0.5 font-mono text-[12.5px] text-[#e3e5e8]"
          >
            {token.slice(1, -1)}
          </code>
        );
      } else if (token.startsWith('**') && token.endsWith('**')) {
        nodes.push(
          <strong key={key} className="font-bold text-white">
            {token.slice(2, -2)}
          </strong>
        );
      } else if (token.startsWith('@')) {
        const mentioned = token.slice(1).toLowerCase();
        const isMeOrEveryone =
          mentioned === 'everyone' ||
          (myUsername && mentioned === myUsername.toLowerCase());
        nodes.push(
          <span
            key={key}
            className={`rounded px-1 py-0.5 font-medium ${
              isMeOrEveryone
                ? 'bg-[#f0b232]/25 text-[#fde047]'
                : 'bg-[#5865F2]/25 text-[#c9cdfb]'
            }`}
          >
            {token}
          </span>
        );
      } else if (token.startsWith('http://') || token.startsWith('https://')) {
        nodes.push(
          <a
            key={key}
            href={token}
            target="_blank"
            rel="noreferrer noopener"
            className="text-[#00a8fc] hover:underline"
          >
            {token}
          </a>
        );
      } else {
        nodes.push(token);
      }

      last = tokenRegex.lastIndex;
      m = tokenRegex.exec(text);
    }

    if (last < text.length) {
      nodes.push(text.slice(last));
    }

    return nodes;
  };

  return (
    <div className="selectable-text whitespace-pre-wrap break-words text-[15px] leading-[1.38] text-[#dbdee1]">
      {segments.map((seg, i) => {
        if (seg.type === 'codeblock') {
          return (
            <div
              key={`cb-${i}`}
              className="my-1.5 overflow-hidden rounded-md border border-[#141517] bg-[#16171a]"
            >
              {seg.lang && (
                <div className="border-b border-[#141517] bg-[#111214] px-3 py-1 font-mono text-[10px] uppercase tracking-wider text-[#949ba4]">
                  {seg.lang}
                </div>
              )}
              <pre className="overflow-x-auto p-3 font-mono text-xs leading-relaxed text-[#e3e5e8]">
                <code>{seg.code}</code>
              </pre>
            </div>
          );
        }
        return (
          <React.Fragment key={`tx-${i}`}>
            {renderInlineTokens(seg.value, `in-${i}`)}
          </React.Fragment>
        );
      })}
    </div>
  );
};

export const ChatStage: React.FC = () => {
  const selectedGuildId = useGatewayStore((s) => s.selectedGuildId);
  const selectedChannelId = useGatewayStore((s) => s.selectedChannelId);
  const viewMode = useGatewayStore((s) => s.viewMode);
  const dmChannels = useGatewayStore((s) => s.dmChannels);
  const guild = useGatewayStore((s) =>
    s.selectedGuildId ? s.guilds[s.selectedGuildId] ?? null : null
  );
  const channel = useGatewayStore((s) =>
    s.selectedChannelId ? s.channels[s.selectedChannelId] ?? null : null
  );
  const messages = useGatewayStore((s) =>
    s.selectedChannelId
      ? s.messagesByChannel[s.selectedChannelId] ?? EMPTY_MESSAGES
      : EMPTY_MESSAGES
  );
  const hasMore = useGatewayStore((s) =>
    s.selectedChannelId ? Boolean(s.hasMoreMessages[s.selectedChannelId]) : false
  );
  const loadingHistory = useGatewayStore((s) =>
    s.selectedChannelId ? Boolean(s.loadingMessages[s.selectedChannelId]) : false
  );
  const replyingTo = useGatewayStore((s) =>
    s.selectedChannelId
      ? s.replyingToByChannel[s.selectedChannelId] ?? null
      : null
  );
  const typingMap = useGatewayStore((s) =>
    s.selectedChannelId
      ? s.typingByChannel[s.selectedChannelId] ?? EMPTY_TYPING
      : EMPTY_TYPING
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
  const connectionState = useGatewayStore((s) => s.connectionState);
  const latencyMs = useGatewayStore((s) => s.latencyMs);
  const showMemberList = useGatewayStore((s) => s.showMemberList);

  const toggleMemberList = useGatewayStore((s) => s.toggleMemberList);
  const fetchChannelMessages = useGatewayStore((s) => s.fetchChannelMessages);
  const sendMessage = useGatewayStore((s) => s.sendMessage);
  const editMessage = useGatewayStore((s) => s.editMessage);
  const toggleReaction = useGatewayStore((s) => s.toggleReaction);
  const retryMessage = useGatewayStore((s) => s.retryMessage);
  const discardFailedMessage = useGatewayStore((s) => s.discardFailedMessage);
  const deleteMessage = useGatewayStore((s) => s.deleteMessage);
  const setReplyingTo = useGatewayStore((s) => s.setReplyingTo);
  const triggerTyping = useGatewayStore((s) => s.triggerTyping);

  const [draft, setDraft] = useState('');
  const [highlightedMsgId, setHighlightedMsgId] = useState<Snowflake | null>(
    null
  );
  const [editingMsgId, setEditingMsgId] = useState<Snowflake | null>(null);
  const [editDraft, setEditDraft] = useState('');
  const [selectedAttachments, setSelectedAttachments] = useState<
    Array<AttachmentUploadInput & { previewUrl?: string }>
  >([]);
  const [emojiPickerMsgId, setEmojiPickerMsgId] = useState<Snowflake | null>(
    null
  );
  const [lightboxUrl, setLightboxUrl] = useState<string | null>(null);

  const feedRef = useRef<HTMLDivElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const stickToBottomRef = useRef(true);
  const prevScrollHeightRef = useRef<number | null>(null);
  const prevChannelIdRef = useRef<Snowflake | null>(null);

  const dmRecipient = useMemo(() => {
    if (!channel || channel.kind !== 'dm') return null;
    const dm = dmChannels[channel.id];
    return dm?.recipient ?? null;
  }, [channel, dmChannels]);

  const canManageMessages = useMemo(() => {
    if (!guild || !currentUser) return false;
    const bits = computeMemberGuildPermissions(
      currentUser.id,
      guild.id,
      guild.owner_id,
      members,
      roles
    );
    return hasPermission(bits, PermissionBits.MANAGE_MESSAGES);
  }, [guild, currentUser, members, roles]);

  const memberByUserId = useMemo(() => {
    const map = new Map<Snowflake, GuildMemberDto>();
    for (const m of members) {
      map.set(m.user.id, m);
    }
    return map;
  }, [members]);

  const messageById = useMemo(() => {
    const map = new Map<Snowflake, ClientMessage>();
    for (const m of messages) {
      map.set(m.id, m);
    }
    return map;
  }, [messages]);

  useEffect(() => {
    if (selectedChannelId !== prevChannelIdRef.current) {
      prevChannelIdRef.current = selectedChannelId;
      stickToBottomRef.current = true;
      prevScrollHeightRef.current = null;
      setEditingMsgId(null);
      setSelectedAttachments([]);
      setEmojiPickerMsgId(null);
      if (feedRef.current) {
        feedRef.current.scrollTop = feedRef.current.scrollHeight;
      }
      textareaRef.current?.focus();
    }
  }, [selectedChannelId]);

  useEffect(() => {
    if (replyingTo) {
      textareaRef.current?.focus();
    }
  }, [replyingTo]);

  useLayoutEffect(() => {
    const el = feedRef.current;
    if (!el) return;

    if (prevScrollHeightRef.current !== null) {
      const diff = el.scrollHeight - prevScrollHeightRef.current;
      el.scrollTop += diff;
      prevScrollHeightRef.current = null;
      return;
    }

    if (stickToBottomRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [messages]);

  const handleFeedScroll = () => {
    const el = feedRef.current;
    if (!el) return;
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    stickToBottomRef.current = distanceFromBottom < 90;
  };

  const handleLoadOlder = async () => {
    if (!selectedChannelId || loadingHistory) return;
    const oldestReal = messages.find((m) => !m.id.startsWith('temp-'));
    if (!oldestReal) return;

    if (feedRef.current) {
      prevScrollHeightRef.current = feedRef.current.scrollHeight;
    }
    await fetchChannelMessages(selectedChannelId, oldestReal.id);
  };

  const scrollToMessage = (targetId: Snowflake) => {
    const node = document.getElementById(`msg-${targetId}`);
    if (node) {
      node.scrollIntoView({ behavior: 'smooth', block: 'center' });
      setHighlightedMsgId(targetId);
      window.setTimeout(() => {
        setHighlightedMsgId((cur) => (cur === targetId ? null : cur));
      }, 1800);
    }
  };

  const handleComposerChange = (e: React.ChangeEvent<HTMLTextAreaElement>) => {
    const val = e.target.value;
    setDraft(val);

    if (selectedChannelId && val.trim().length > 0) {
      triggerTyping(selectedChannelId);
    }
  };

  const processFiles = (files: FileList | File[]) => {
    const arr = Array.from(files).slice(0, 4 - selectedAttachments.length);
    for (const file of arr) {
      if (file.size > 4 * 1024 * 1024) {
        alert(`O arquivo ${file.name} excede o limite de 4MB.`);
        continue;
      }
      const reader = new FileReader();
      reader.onload = () => {
        const result = reader.result as string;
        const commaIdx = result.indexOf(',');
        const base64 = commaIdx >= 0 ? result.slice(commaIdx + 1) : result;
        const isImage = file.type.startsWith('image/');
        setSelectedAttachments((prev) => [
          ...prev,
          {
            filename: file.name,
            content_type: file.type || 'application/octet-stream',
            data_base64: base64,
            previewUrl: isImage ? result : undefined,
          },
        ]);
      };
      reader.readAsDataURL(file);
    }
  };

  const handleFileSelect = (e: React.ChangeEvent<HTMLInputElement>) => {
    if (e.target.files && e.target.files.length > 0) {
      processFiles(e.target.files);
      e.target.value = '';
    }
  };

  const handlePaste = (e: React.ClipboardEvent<HTMLTextAreaElement>) => {
    if (e.clipboardData.files && e.clipboardData.files.length > 0) {
      e.preventDefault();
      processFiles(e.clipboardData.files);
    }
  };

  const handleDrop = (e: React.DragEvent) => {
    e.preventDefault();
    if (e.dataTransfer.files && e.dataTransfer.files.length > 0) {
      processFiles(e.dataTransfer.files);
    }
  };

  const submitMessage = () => {
    if (!selectedChannelId) return;
    const clean = draft.trim();
    if (!clean && selectedAttachments.length === 0) return;

    stickToBottomRef.current = true;
    setDraft('');
    const uploads = selectedAttachments.map((a) => ({
      filename: a.filename,
      content_type: a.content_type,
      data_base64: a.data_base64,
    }));
    setSelectedAttachments([]);
    void sendMessage(
      selectedChannelId,
      clean,
      replyingTo?.id ?? null,
      uploads.length > 0 ? uploads : undefined
    );
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Escape' && replyingTo && selectedChannelId) {
      e.preventDefault();
      setReplyingTo(selectedChannelId, null);
      return;
    }

    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      submitMessage();
    }
  };

  const activeTypers = useMemo(() => {
    const now = Date.now();
    return Object.values(typingMap)
      .filter((t) => t.expiresAt > now && t.user.id !== currentUser?.id)
      .map((t) => t.user.display_name || t.user.username);
  }, [typingMap, currentUser?.id]);

  const typingText = useMemo(() => {
    if (activeTypers.length === 0) return null;
    if (activeTypers.length === 1) {
      return `${activeTypers[0]} está digitando...`;
    }
    if (activeTypers.length === 2) {
      return `${activeTypers[0]} e ${activeTypers[1]} estão digitando...`;
    }
    return `${activeTypers[0]}, ${activeTypers[1]} e mais ${
      activeTypers.length - 2
    } estão digitando...`;
  }, [activeTypers]);

  return (
    <main
      onDragOver={(e) => e.preventDefault()}
      onDrop={handleDrop}
      className="flex h-full min-w-0 flex-1 flex-col bg-[#222327]"
    >
      {/* Topbar do Canal ou DM */}
      <header className="flex h-12 shrink-0 items-center justify-between gap-2 overflow-hidden border-b border-[#16171a] px-4 shadow-sm">
        <div className="flex min-w-0 flex-1 items-center gap-2 overflow-hidden">
          {channel ? (
            channel.kind === 'dm' && dmRecipient ? (
              <>
                <div className="relative flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-[#5865F2] font-bold text-white text-[10px]">
                  {dmRecipient.display_name?.slice(0, 2).toUpperCase() ||
                    dmRecipient.username.slice(0, 2).toUpperCase()}
                  <span
                    className={`absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full border-2 border-[#222327] ${
                      (presences[dmRecipient.id] || dmRecipient.status) ===
                      'online'
                        ? 'bg-[#23a55a]'
                        : (presences[dmRecipient.id] || dmRecipient.status) ===
                          'idle'
                        ? 'bg-[#f0b232]'
                        : (presences[dmRecipient.id] || dmRecipient.status) ===
                          'dnd'
                        ? 'bg-[#f23f43]'
                        : 'bg-[#80848e]'
                    }`}
                  />
                </div>
                <AtSign className="h-4 w-4 shrink-0 text-[#80848e]" />
                <h1 className="truncate text-[15px] font-bold text-white">
                  {dmRecipient.display_name || dmRecipient.username}
                </h1>
                <span className="text-xs text-[#949ba4] truncate">
                  @{dmRecipient.username}
                </span>
              </>
            ) : (
              <>
                <Hash className="h-5 w-5 shrink-0 text-[#80848e]" />
                <h1 className="truncate text-[15px] font-bold text-white">
                  {channel.name}
                </h1>
                {channel.topic && (
                  <>
                    <span className="mx-1 hidden h-4 w-px shrink-0 bg-[#35373c] xl:block" />
                    <p className="hidden truncate text-xs text-[#949ba4] xl:block">
                      {channel.topic}
                    </p>
                  </>
                )}
              </>
            )
          ) : (
            <span className="text-sm font-semibold text-[#949ba4]">
              Selecione um canal
            </span>
          )}
        </div>

        {/* Status do Gateway + Janela Tauri + Toggle Membros */}
        <div className="flex shrink-0 items-center gap-2">
          <div
            className={`flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] font-medium ${
              connectionState === 'connected'
                ? 'border-[#23a55a]/30 bg-[#23a55a]/10 text-[#4ade80]'
                : connectionState === 'connecting' ||
                  connectionState === 'reconnecting'
                ? 'border-[#f0b232]/30 bg-[#f0b232]/10 text-[#fde047]'
                : 'border-[#f23f43]/30 bg-[#f23f43]/10 text-[#ffb4b6]'
            }`}
          >
            {connectionState === 'connected' ? (
              <>
                <Wifi className="h-3.5 w-3.5 shrink-0" />
                <span className="hidden xl:inline">Conectado em Rust Tokio</span>
                {latencyMs !== null && (
                  <span className="font-mono text-[10px] opacity-85">
                    <span className="hidden xl:inline">• </span>
                    {latencyMs} ms
                  </span>
                )}
              </>
            ) : connectionState === 'connecting' ||
              connectionState === 'reconnecting' ? (
              <>
                <RefreshCw className="h-3 w-3 shrink-0 animate-spin" />
                <span className="hidden xl:inline">Reconectando...</span>
              </>
            ) : (
              <>
                <WifiOff className="h-3.5 w-3.5 shrink-0" />
                <span className="hidden xl:inline">Offline</span>
              </>
            )}
          </div>

          <DesktopWindowControls />

          {selectedGuildId && viewMode === 'guild' && (
            <button
              type="button"
              onClick={toggleMemberList}
              title={
                showMemberList
                  ? 'Ocultar Lista de Membros'
                  : 'Mostrar Lista de Membros'
              }
              className={`rounded-md p-1.5 transition ${
                showMemberList
                  ? 'bg-[#35373c] text-white'
                  : 'text-[#b5bac1] hover:bg-[#2b2d31] hover:text-white'
              }`}
            >
              <Users className="h-5 w-5" />
            </button>
          )}
        </div>
      </header>

      {/* Estado sem canal selecionado */}
      {!channel ? (
        <div className="flex flex-1 flex-col items-center justify-center px-6 text-center">
          <div className="mb-4 flex h-16 w-16 items-center justify-center rounded-2xl bg-[#2b2d31] text-[#5865F2]">
            <MessageSquare className="h-8 w-8" />
          </div>
          <h2 className="text-lg font-bold text-white">
            Bem-vindo(a) ao Rustcord!
          </h2>
          <p className="mt-1.5 max-w-md text-sm text-[#949ba4]">
            Selecione uma Mensagem Direta ou um Servidor à esquerda para
            conversar em tempo real com Snowflakes 64-bit, anexos e reações.
          </p>
        </div>
      ) : (
        <>
          {/* Feed de Mensagens */}
          <div
            ref={feedRef}
            onScroll={handleFeedScroll}
            className="flex-1 overflow-y-auto px-4 pb-2 pt-4"
          >
            {hasMore ? (
              <div className="mb-4 flex justify-center">
                <button
                  type="button"
                  disabled={loadingHistory}
                  onClick={handleLoadOlder}
                  className="flex items-center gap-1.5 rounded-full border border-[#35373c] bg-[#2b2d31] px-4 py-1.5 text-xs font-semibold text-[#dbdee1] transition hover:bg-[#35373c] hover:text-white disabled:opacity-60"
                >
                  {loadingHistory ? (
                    <>
                      <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                      <span>Carregando histórico...</span>
                    </>
                  ) : (
                    <>
                      <ArrowUp className="h-3.5 w-3.5" />
                      <span>Carregar mensagens anteriores</span>
                    </>
                  )}
                </button>
              </div>
            ) : (
              <div className="mb-6 border-b border-[#2b2d31] pb-5 pt-4">
                <div className="mb-3 flex h-16 w-16 items-center justify-center rounded-full bg-[#2b2d31] text-white">
                  {channel.kind === 'dm' ? (
                    <Users className="h-8 w-8 text-[#5865F2]" />
                  ) : (
                    <Hash className="h-10 w-10" />
                  )}
                </div>
                <h2 className="text-2xl font-extrabold text-white">
                  {channel.kind === 'dm' && dmRecipient
                    ? `@${dmRecipient.display_name || dmRecipient.username}`
                    : `Bem-vindo(a) a #${channel.name}!`}
                </h2>
                <p className="mt-1 text-sm text-[#949ba4]">
                  {channel.kind === 'dm' && dmRecipient
                    ? `Esta é o início do seu histórico de mensagens diretas com @${dmRecipient.username}.`
                    : `Este é o começo do canal #${channel.name}.${
                        channel.topic ? ` ${channel.topic}` : ''
                      }`}
                </p>
              </div>
            )}

            <div className="space-y-0.5">
              {messages.map((msg, idx) => {
                const prev = idx > 0 ? messages[idx - 1] : null;
                const isGrouped = Boolean(
                  prev &&
                    !msg.reply_to_id &&
                    prev.author.id === msg.author.id &&
                    msg.timestamp_ms - prev.timestamp_ms < GROUP_WINDOW_MS
                );

                const member = memberByUserId.get(msg.author.id);
                const roleColor = getMemberTopRoleColor(member, roles);
                const authorLabel =
                  member?.nickname ||
                  msg.author.display_name ||
                  msg.author.username;

                const repliedMsg = msg.reply_to_id
                  ? messageById.get(msg.reply_to_id)
                  : undefined;

                const isOptimisticSending = msg.clientStatus === 'sending';
                const isFailed = msg.clientStatus === 'failed';
                const isRealId = !msg.id.startsWith('temp-');
                const isMyMessage = currentUser && msg.author.id === currentUser.id;
                const canDeleteThis =
                  isRealId && (isMyMessage || canManageMessages);
                const isEditing = editingMsgId === msg.id;

                return (
                  <div
                    key={msg.id}
                    id={`msg-${msg.id}`}
                    className={`group relative -mx-2 rounded-md px-2 transition-colors ${
                      isGrouped ? 'py-0.5' : 'mt-3.5 py-1'
                    } ${
                      highlightedMsgId === msg.id
                        ? 'bg-[#5865F2]/20'
                        : 'hover:bg-[#1e1f22]/70'
                    }`}
                  >
                    {msg.reply_to_id && (
                      <div className="mb-1 flex items-center gap-2 pl-12 text-xs text-[#949ba4]">
                        <span className="-ml-7 h-3 w-6 rounded-tl-md border-l-2 border-t-2 border-[#4e5058]" />
                        {repliedMsg ? (
                          <button
                            type="button"
                            onClick={() => scrollToMessage(repliedMsg.id)}
                            className="flex min-w-0 items-center gap-1.5 text-left hover:text-white"
                          >
                            <span
                              style={{
                                backgroundColor:
                                  repliedMsg.author.avatar_color || '#5865F2',
                              }}
                              className="flex h-4 w-4 shrink-0 items-center justify-center rounded-full text-[8px] font-bold uppercase text-white"
                            >
                              {(
                                repliedMsg.author.display_name ||
                                repliedMsg.author.username
                              ).slice(0, 1)}
                            </span>
                            <span className="shrink-0 font-semibold text-[#dbdee1] hover:underline">
                              @
                              {repliedMsg.author.display_name ||
                                repliedMsg.author.username}
                            </span>
                            <span className="truncate text-[#949ba4]">
                              {repliedMsg.content}
                            </span>
                          </button>
                        ) : (
                          <span className="italic text-[#6d6f78]">
                            Mensagem original fora da janela carregada
                          </span>
                        )}
                      </div>
                    )}

                    <div className="flex items-start gap-3">
                      {isGrouped ? (
                        <div className="w-10 shrink-0 select-none pt-1 text-right font-mono text-[10px] text-[#6d6f78] opacity-0 group-hover:opacity-100">
                          {formatShortTime(msg.timestamp_ms)}
                        </div>
                      ) : (
                        <div
                          style={{
                            backgroundColor:
                              msg.author.avatar_color || '#5865F2',
                          }}
                          className="mt-0.5 flex h-10 w-10 shrink-0 select-none items-center justify-center rounded-full text-sm font-bold uppercase text-white"
                        >
                          {authorLabel.slice(0, 2)}
                        </div>
                      )}

                      <div className="min-w-0 flex-1">
                        {!isGrouped && (
                          <div className="mb-0.5 flex items-baseline gap-2">
                            <span
                              style={
                                roleColor ? { color: roleColor } : undefined
                              }
                              className="text-[15px] font-semibold text-white"
                            >
                              {authorLabel}
                            </span>
                            <span className="text-[11px] text-[#949ba4]">
                              {formatDiscordTimestamp(msg.timestamp_ms)}
                            </span>
                          </div>
                        )}

                        {/* Edição Inline ou Rich Text */}
                        {isEditing ? (
                          <div className="mt-1">
                            <textarea
                              rows={2}
                              autoFocus
                              value={editDraft}
                              onChange={(e) => setEditDraft(e.target.value)}
                              onKeyDown={async (e) => {
                                if (e.key === 'Escape') {
                                  setEditingMsgId(null);
                                } else if (e.key === 'Enter' && !e.shiftKey) {
                                  e.preventDefault();
                                  if (editDraft.trim()) {
                                    await editMessage(
                                      channel.id,
                                      msg.id,
                                      editDraft.trim()
                                    );
                                    setEditingMsgId(null);
                                  }
                                }
                              }}
                              className="w-full rounded-md border border-[#5865F2] bg-[#383a40] p-2 text-sm text-white outline-none"
                            />
                            <div className="mt-1 flex items-center gap-2 text-[11px] text-[#949ba4]">
                              <span>Esc para cancelar</span>
                              <span>•</span>
                              <span>Enter para salvar</span>
                            </div>
                          </div>
                        ) : (
                          <div
                            className={
                              isOptimisticSending
                                ? 'opacity-55'
                                : isFailed
                                ? 'text-[#f23f43]'
                                : ''
                            }
                          >
                            <RichMessageText
                              content={msg.content}
                              myUsername={currentUser?.username}
                            />
                            {msg.edited_at_ms && (
                              <span className="ml-1.5 text-[10px] text-[#949ba4]">
                                (editado)
                              </span>
                            )}
                          </div>
                        )}

                        {/* Anexos (Imagens e Arquivos) */}
                        {msg.attachments && msg.attachments.length > 0 && (
                          <div className="mt-2 flex flex-wrap gap-2">
                            {msg.attachments.map((att) => {
                              const mediaUrl = resolveMediaUrl(att.url);
                              if (att.is_image) {
                                return (
                                  <div
                                    key={att.id}
                                    className="overflow-hidden rounded-lg border border-[#2b2d31] bg-[#111214] max-w-sm cursor-pointer"
                                    onClick={() => setLightboxUrl(mediaUrl)}
                                  >
                                    <img
                                      src={mediaUrl}
                                      alt={att.filename}
                                      className="max-h-72 w-full object-contain hover:opacity-95 transition"
                                    />
                                    <div className="bg-[#2b2d31]/80 px-2.5 py-1 text-[11px] text-[#dbdee1] truncate">
                                      {att.filename}
                                    </div>
                                  </div>
                                );
                              }
                              return (
                                <a
                                  key={att.id}
                                  href={mediaUrl}
                                  target="_blank"
                                  rel="noreferrer noopener"
                                  className="flex items-center gap-3 rounded-lg border border-[#35373c] bg-[#2b2d31] p-3 text-white hover:bg-[#35373c] transition"
                                >
                                  <FileText className="h-6 w-6 shrink-0 text-[#5865F2]" />
                                  <div className="truncate">
                                    <p className="text-xs font-semibold truncate">
                                      {att.filename}
                                    </p>
                                    <p className="text-[10px] text-[#949ba4]">
                                      {(att.size_bytes / 1024).toFixed(1)} KB
                                    </p>
                                  </div>
                                  <Download className="h-4 w-4 shrink-0 text-[#949ba4]" />
                                </a>
                              );
                            })}
                          </div>
                        )}

                        {/* Reações com Emojis */}
                        {msg.reactions && msg.reactions.length > 0 && (
                          <div className="mt-2 flex flex-wrap gap-1.5">
                            {msg.reactions.map((r) => {
                              const reactedByMe = currentUser
                                ? r.user_ids.includes(currentUser.id)
                                : false;
                              return (
                                <button
                                  key={r.emoji}
                                  type="button"
                                  onClick={() =>
                                    void toggleReaction(channel.id, msg.id, r.emoji)
                                  }
                                  className={`flex items-center gap-1.5 rounded-lg border px-2 py-1 text-xs font-medium transition ${
                                    reactedByMe
                                      ? 'border-[#5865F2] bg-[#5865F2]/20 text-white'
                                      : 'border-[#35373c] bg-[#2b2d31] text-[#b5bac1] hover:bg-[#35373c]'
                                  }`}
                                >
                                  <span>{r.emoji}</span>
                                  <span>{r.count}</span>
                                </button>
                              );
                            })}
                          </div>
                        )}

                        {isFailed && (
                          <div className="mt-1 flex flex-wrap items-center gap-2 text-xs text-[#f23f43]">
                            <AlertCircle className="h-3.5 w-3.5" />
                            <span>
                              {msg.errorMessage || 'Falha ao enviar.'}
                            </span>
                            <button
                              type="button"
                              onClick={() =>
                                retryMessage(channel.id, msg.id)
                              }
                              className="font-semibold underline hover:text-white"
                            >
                              Tentar novamente
                            </button>
                            <span>•</span>
                            <button
                              type="button"
                              onClick={() =>
                                discardFailedMessage(channel.id, msg.id)
                              }
                              className="text-[#949ba4] hover:underline"
                            >
                              Descartar
                            </button>
                          </div>
                        )}
                      </div>
                    </div>

                    {/* Barra Flutuante de Ações no Hover (Reagir, Editar, Responder, Excluir) */}
                    {isRealId && (
                      <div className="absolute -top-3 right-2 hidden items-center rounded-md border border-[#1e1f22] bg-[#2b2d31] p-0.5 shadow-md group-hover:flex">
                        <button
                          type="button"
                          onClick={() =>
                            setEmojiPickerMsgId(
                              emojiPickerMsgId === msg.id ? null : msg.id
                            )
                          }
                          title="Adicionar Reação"
                          className="rounded p-1.5 text-[#b5bac1] transition hover:bg-[#35373c] hover:text-white"
                        >
                          <SmilePlus className="h-4 w-4" />
                        </button>
                        <button
                          type="button"
                          onClick={() => setReplyingTo(channel.id, msg)}
                          title="Responder"
                          className="rounded p-1.5 text-[#b5bac1] transition hover:bg-[#35373c] hover:text-white"
                        >
                          <Reply className="h-4 w-4" />
                        </button>
                        {isMyMessage && (
                          <button
                            type="button"
                            onClick={() => {
                              setEditingMsgId(msg.id);
                              setEditDraft(msg.content);
                            }}
                            title="Editar mensagem"
                            className="rounded p-1.5 text-[#b5bac1] transition hover:bg-[#35373c] hover:text-white"
                          >
                            <Pencil className="h-4 w-4" />
                          </button>
                        )}
                        {canDeleteThis && (
                          <button
                            type="button"
                            onClick={() => deleteMessage(channel.id, msg.id)}
                            title="Excluir mensagem"
                            className="rounded p-1.5 text-[#b5bac1] transition hover:bg-[#f23f43]/20 hover:text-[#f23f43]"
                          >
                            <Trash2 className="h-4 w-4" />
                          </button>
                        )}
                      </div>
                    )}

                    {/* Popover Seletor Rápido de Emojis */}
                    {emojiPickerMsgId === msg.id && (
                      <div className="absolute right-4 top-8 z-50 flex items-center gap-1 rounded-xl border border-[#1e1f22] bg-[#111214] p-2 shadow-2xl">
                        {QUICK_EMOJIS.map((emoji) => (
                          <button
                            key={emoji}
                            type="button"
                            onClick={() => {
                              void toggleReaction(channel.id, msg.id, emoji);
                              setEmojiPickerMsgId(null);
                            }}
                            className="flex h-8 w-8 items-center justify-center rounded-lg hover:bg-[#35373c] text-base transition"
                          >
                            {emoji}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          </div>

          {/* Composer & Anexos & Preview */}
          <div className="shrink-0 px-4 pb-5 pt-1">
            <div className="flex h-5 items-center gap-2 px-1 text-xs text-[#b5bac1]">
              {typingText && (
                <>
                  <span className="inline-flex items-center gap-0.5">
                    <span className="h-1.5 w-1.5 animate-bounce-dot-1 rounded-full bg-white" />
                    <span className="h-1.5 w-1.5 animate-bounce-dot-2 rounded-full bg-white" />
                    <span className="h-1.5 w-1.5 animate-bounce-dot-3 rounded-full bg-white" />
                  </span>
                  <span className="truncate font-medium">{typingText}</span>
                </>
              )}
            </div>

            {replyingTo && (
              <div className="flex items-center justify-between rounded-t-lg border-b border-[#222327] bg-[#2b2d31] px-3.5 py-2 text-xs text-[#b5bac1]">
                <div className="flex min-w-0 items-center gap-1.5">
                  <Reply className="h-3.5 w-3.5 shrink-0 text-[#5865F2]" />
                  <span>Respondendo a</span>
                  <span className="truncate font-bold text-white">
                    @
                    {replyingTo.author.display_name ||
                      replyingTo.author.username}
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() => setReplyingTo(channel.id, null)}
                  title="Cancelar resposta (Esc)"
                  className="rounded-full p-0.5 text-[#949ba4] hover:bg-[#35373c] hover:text-white"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            )}

            {/* Chips / Thumbnails de Anexos Selecionados */}
            {selectedAttachments.length > 0 && (
              <div className="flex flex-wrap gap-2 rounded-t-lg bg-[#2b2d31] p-2.5 border-b border-[#1f2023]">
                {selectedAttachments.map((att, i) => (
                  <div
                    key={i}
                    className="relative flex items-center gap-2 rounded-md border border-[#35373c] bg-[#111214] px-2.5 py-1.5 text-xs text-white"
                  >
                    {att.previewUrl ? (
                      <img
                        src={att.previewUrl}
                        alt={att.filename}
                        className="h-8 w-8 rounded object-cover"
                      />
                    ) : (
                      <FileText className="h-6 w-6 text-[#5865F2]" />
                    )}
                    <span className="max-w-[120px] truncate">{att.filename}</span>
                    <button
                      type="button"
                      onClick={() =>
                        setSelectedAttachments((prev) =>
                          prev.filter((_, idx) => idx !== i)
                        )
                      }
                      className="rounded-full p-0.5 text-[#949ba4] hover:bg-[#35373c] hover:text-white"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            )}

            <div
              className={`flex items-end gap-2 bg-[#313338] px-3.5 py-2.5 ${
                replyingTo || selectedAttachments.length > 0
                  ? 'rounded-b-lg'
                  : 'rounded-lg'
              }`}
            >
              <input
                type="file"
                multiple
                ref={fileInputRef}
                onChange={handleFileSelect}
                className="hidden"
              />
              <button
                type="button"
                onClick={() => fileInputRef.current?.click()}
                title="Adicionar arquivo ou imagem (Anexo)"
                className="rounded p-1.5 text-[#b5bac1] hover:bg-[#35373c] hover:text-white transition mb-0.5"
              >
                <Paperclip className="h-5 w-5" />
              </button>

              <textarea
                ref={textareaRef}
                rows={1}
                value={draft}
                onChange={handleComposerChange}
                onKeyDown={handleKeyDown}
                onPaste={handlePaste}
                placeholder={
                  channel.kind === 'dm' && dmRecipient
                    ? `Conversar com @${dmRecipient.username}`
                    : `Conversar em #${channel.name}`
                }
                className="max-h-36 flex-1 resize-none bg-transparent py-0.5 text-sm leading-relaxed text-[#dbdee1] placeholder-[#6d6f78] outline-none"
              />
              <button
                type="button"
                disabled={!draft.trim() && selectedAttachments.length === 0}
                onClick={submitMessage}
                title="Enviar mensagem (Enter)"
                className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-[#5865F2] text-white transition hover:bg-[#4752C4] disabled:cursor-not-allowed disabled:bg-[#35373c] disabled:text-[#6d6f78]"
              >
                <Send className="h-4 w-4" />
              </button>
            </div>
          </div>
        </>
      )}

      {/* Lightbox Modal de Imagem Ampliada */}
      {lightboxUrl && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/80 p-4 backdrop-blur-sm"
          onClick={() => setLightboxUrl(null)}
        >
          <div className="relative max-h-[90vh] max-w-[90vw]">
            <button
              type="button"
              onClick={() => setLightboxUrl(null)}
              className="absolute -top-10 right-0 rounded p-2 text-white hover:bg-white/10"
            >
              <X className="h-6 w-6" />
            </button>
            <img
              src={lightboxUrl}
              alt="Ampliada"
              className="max-h-[85vh] max-w-[85vw] rounded-lg object-contain shadow-2xl"
              onClick={(e) => e.stopPropagation()}
            />
          </div>
        </div>
      )}
    </main>
  );
};
