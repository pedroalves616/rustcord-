import React, { useEffect, useState } from 'react';
import { Cpu, Minimize2, Pin } from 'lucide-react';
import {
  type DesktopRuntimeInfo,
  isTauriDesktop,
  tauriDesktop,
} from '../../../shared/desktop';

const DesktopRuntimePill: React.FC = () => (
  <div className="flex items-center gap-1 rounded-full border border-[#de5833]/40 bg-[#de5833]/15 px-2.5 py-1 text-[11px] font-semibold text-[#ff9b7d]">
    <Cpu className="h-3.5 w-3.5 shrink-0" />
    <span className="hidden lg:inline">Tauri v2</span>
  </div>
);

export const DesktopWindowControls: React.FC = () => {
  const [desktopInfo, setDesktopInfo] = useState<DesktopRuntimeInfo | null>(
    null
  );
  const [pinnedTop, setPinnedTop] = useState(false);

  useEffect(() => {
    if (!isTauriDesktop()) return;
    void tauriDesktop.getInfo().then((info) => {
      if (info) {
        setDesktopInfo(info);
        setPinnedTop(info.always_on_top);
      }
    });
  }, []);

  const handleTogglePin = async () => {
    const next = await tauriDesktop.toggleAlwaysOnTop();
    if (typeof next === 'boolean') {
      setPinnedTop(next);
    }
  };

  if (!desktopInfo) {
    return null;
  }

  return (
    <div className="flex shrink-0 items-center gap-1.5">
      <DesktopRuntimePill />

      <button
        type="button"
        onClick={handleTogglePin}
        title={
          pinnedTop
            ? 'Desafixar janela do topo'
            : 'Fixar janela sempre no topo (Tauri Native)'
        }
        className={`rounded-md p-1.5 transition ${
          pinnedTop
            ? 'bg-[#de5833]/25 text-[#ff9b7d]'
            : 'text-[#b5bac1] hover:bg-[#2b2d31] hover:text-white'
        }`}
      >
        <Pin className="h-4 w-4" />
      </button>

      <button
        type="button"
        onClick={() => void tauriDesktop.minimizeToTray()}
        title="Minimizar para a Bandeja do Sistema (System Tray)"
        className="rounded-md p-1.5 text-[#b5bac1] transition hover:bg-[#2b2d31] hover:text-white"
      >
        <Minimize2 className="h-4 w-4" />
      </button>
    </div>
  );
};
