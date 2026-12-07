import React from 'react';
import { ChannelSidebar } from '../../../widgets/channel-sidebar';
import { DmSidebar } from '../../../widgets/dm-sidebar';
import { ChatStage } from '../../../widgets/chat-stage';
import { MemberList } from '../../../widgets/member-list';
import { ServerRail } from '../../../widgets/server-rail';
import { useGatewayStore } from '../../../entities/gateway';

export const WorkspacePage: React.FC = () => {
  const viewMode = useGatewayStore((s) => s.viewMode);

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#111214] text-[#dbdee1]">
      {/* Coluna 1: Rail de Servidores & Home (72px) */}
      <ServerRail />

      {/* Coluna 2: DmSidebar (se DMs) ou ChannelSidebar (se Guild) (240px) */}
      {viewMode === 'dms' ? <DmSidebar /> : <ChannelSidebar />}

      {/* Coluna 3: Palco Principal de Chat (flex-1) */}
      <ChatStage />

      {/* Coluna 4: Lista de Membros (visível apenas em Guilds) */}
      {viewMode === 'guild' && <MemberList />}
    </div>
  );
};
