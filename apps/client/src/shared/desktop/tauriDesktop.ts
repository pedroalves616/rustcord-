export interface DesktopRuntimeInfo {
  is_tauri: boolean;
  shell: string;
  os: string;
  arch: string;
  pid: number;
  always_on_top: boolean;
  backend_auto_spawned: boolean;
}

interface TauriGlobal {
  core?: {
    invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
  };
}

declare global {
  interface Window {
    __TAURI__?: TauriGlobal;
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriDesktop(): boolean {
  return (
    typeof window !== 'undefined' &&
    Boolean(window.__TAURI__?.core?.invoke || window.__TAURI_INTERNALS__)
  );
}

async function invokeTauri<T>(
  cmd: string,
  args?: Record<string, unknown>
): Promise<T | null> {
  const invokeFn = window.__TAURI__?.core?.invoke;
  if (!invokeFn) return null;
  try {
    return await invokeFn<T>(cmd, args);
  } catch {
    return null;
  }
}

export const tauriDesktop = {
  getInfo(): Promise<DesktopRuntimeInfo | null> {
    return invokeTauri<DesktopRuntimeInfo>('get_desktop_info');
  },

  toggleAlwaysOnTop(): Promise<boolean | null> {
    return invokeTauri<boolean>('toggle_always_on_top');
  },

  minimizeToTray(): Promise<void | null> {
    return invokeTauri<void>('minimize_to_tray');
  },

  syncUnreadBadge(unreadChannels: number, mentionCount: number): Promise<void | null> {
    return invokeTauri<void>('sync_unread_badge', {
      unreadChannels,
      mentionCount,
    });
  },
};
