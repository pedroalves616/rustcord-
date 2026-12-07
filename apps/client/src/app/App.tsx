import React, { useEffect } from 'react';
import { Radio } from 'lucide-react';
import { useGatewayStore } from '../entities/gateway';
import { AuthPage } from '../pages/auth';
import { WorkspacePage } from '../pages/workspace';
import { isTauriDesktop, tauriDesktop } from '../shared/desktop';
import { isChannelUnread } from '../shared/lib';

export const App: React.FC = () => {
  const token = useGatewayStore((s) => s.token);
  const currentUser = useGatewayStore((s) => s.currentUser);
  const bootstrapping = useGatewayStore((s) => s.bootstrapping);
  const lastMessageIdByChannel = useGatewayStore((s) => s.lastMessageIdByChannel);
  const readStates = useGatewayStore((s) => s.readStates);
  const selectedChannelId = useGatewayStore((s) => s.selectedChannelId);
  const bootstrapSession = useGatewayStore((s) => s.bootstrapSession);
  const pruneExpiredTyping = useGatewayStore((s) => s.pruneExpiredTyping);

  useEffect(() => {
    void bootstrapSession();
  }, [bootstrapSession]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      pruneExpiredTyping();
    }, 1500);
    return () => window.clearInterval(timer);
  }, [pruneExpiredTyping]);

  // Sincroniza badge de não lidos / menções com a janela nativa do Tauri v2 no Windows
  useEffect(() => {
    if (!isTauriDesktop() || !currentUser) return;

    let unreadChannels = 0;
    let totalMentions = 0;

    for (const [cid, lastMsgId] of Object.entries(lastMessageIdByChannel)) {
      if (cid === selectedChannelId) continue;
      const rs = readStates[cid];
      if (isChannelUnread(lastMsgId, rs?.last_message_id)) {
        unreadChannels += 1;
      }
    }
    for (const rs of Object.values(readStates)) {
      totalMentions += rs.mention_count ?? 0;
    }

    void tauriDesktop.syncUnreadBadge(unreadChannels, totalMentions);
  }, [currentUser, lastMessageIdByChannel, readStates, selectedChannelId]);

  if (bootstrapping) {
    return (
      <div className="flex h-screen w-screen flex-col items-center justify-center bg-[#111214] text-[#dbdee1]">
        <div className="mb-4 flex h-16 w-16 animate-pulse items-center justify-center rounded-2xl bg-[#5865F2] shadow-lg shadow-[#5865F2]/30">
          <Radio className="h-8 w-8 text-white" />
        </div>
        <p className="text-sm font-semibold text-white">
          Iniciando Rustcord...
        </p>
        <p className="mt-1 text-xs text-[#949ba4]">
          Sincronizando Gateway WebSocket & Snowflakes 64-bit
        </p>
      </div>
    );
  }

  if (!token || !currentUser) {
    return <AuthPage />;
  }

  return <WorkspacePage />;
};

export default App;
