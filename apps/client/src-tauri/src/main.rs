#![windows_subsystem = "windows"]

use serde::Serialize;
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command},
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex,
    },
    thread,
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Manager, UserAttentionType, Window,
};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn log_step(msg: &str) {
    let log_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("rustcord-desktop.log")))
        .unwrap_or_else(|| PathBuf::from("rustcord-desktop.log"));

    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_path) {
        let _ = writeln!(f, "{msg}");
    }
}

struct ManagedBackend {
    child: Mutex<Option<Child>>,
    spawned_by_shell: bool,
    last_mentions: AtomicU32,
}

impl ManagedBackend {
    fn stop(&self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut proc) = guard.take() {
                let _ = proc.kill();
                let _ = proc.wait();
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DesktopRuntimeInfo {
    pub is_tauri: bool,
    pub shell: &'static str,
    pub os: &'static str,
    pub arch: &'static str,
    pub pid: u32,
    pub always_on_top: bool,
    pub backend_auto_spawned: bool,
}

#[tauri::command]
fn get_desktop_info(
    window: Window,
    state: tauri::State<'_, ManagedBackend>,
) -> DesktopRuntimeInfo {
    let always_on_top = window.is_always_on_top().unwrap_or(false);
    DesktopRuntimeInfo {
        is_tauri: true,
        shell: "Tauri v2 (Rust Native)",
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        pid: std::process::id(),
        always_on_top,
        backend_auto_spawned: state.spawned_by_shell,
    }
}

#[tauri::command]
fn toggle_always_on_top(window: Window) -> Result<bool, String> {
    let current = window.is_always_on_top().map_err(|e| e.to_string())?;
    let next = !current;
    window
        .set_always_on_top(next)
        .map_err(|e| e.to_string())?;
    Ok(next)
}

#[tauri::command]
fn minimize_to_tray(window: Window) -> Result<(), String> {
    window.hide().map_err(|e| e.to_string())
}

#[tauri::command]
fn sync_unread_badge(
    window: Window,
    state: tauri::State<'_, ManagedBackend>,
    unread_channels: u32,
    mention_count: u32,
) -> Result<(), String> {
    let title = if mention_count > 0 {
        format!("({mention_count}) Rustcord")
    } else if unread_channels > 0 {
        format!("• Rustcord ({unread_channels} não lidos)")
    } else {
        "Rustcord".to_string()
    };

    window.set_title(&title).map_err(|e| e.to_string())?;

    let prev = state.last_mentions.swap(mention_count, Ordering::Relaxed);
    if mention_count > prev {
        let is_focused = window.is_focused().unwrap_or(true);
        if !is_focused {
            let _ = window.request_user_attention(Some(UserAttentionType::Informational));
        }
    }

    Ok(())
}

fn find_rustcord_server_binary() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("rustcord-server.exe"));
            candidates.push(dir.join("..\\..\\..\\..\\..\\target\\debug\\rustcord-server.exe"));
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("rustcord-server.exe"));
        candidates.push(cwd.join("target\\debug\\rustcord-server.exe"));
    }

    candidates.into_iter().find(|p| p.is_file())
}

fn wait_for_port_4000(max_attempts: usize) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], 4000));
    for _ in 0..max_attempts {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
            return true;
        }
        thread::sleep(Duration::from_millis(120));
    }
    false
}

fn ensure_local_backend_running() -> (Option<Child>, bool) {
    let addr = SocketAddr::from(([127, 0, 0, 1], 4000));
    if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
        log_step("Backend already running on 127.0.0.1:4000");
        return (None, false);
    }

    let Some(server_bin) = find_rustcord_server_binary() else {
        log_step("ERROR: rustcord-server.exe not found");
        return (None, false);
    };

    log_step(&format!("Spawning backend: {}", server_bin.display()));
    let mut cmd = Command::new(&server_bin);
    if let Some(parent_dir) = server_bin.parent() {
        cmd.current_dir(parent_dir);
    }

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    match cmd.spawn() {
        Ok(child) => {
            let ready = wait_for_port_4000(35);
            log_step(&format!("Backend ready check: {ready}"));
            (Some(child), true)
        }
        Err(err) => {
            log_step(&format!("Failed to spawn backend: {err}"));
            (None, false)
        }
    }
}

fn show_and_focus_main(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        // Contorna o primeiro ShowWindow ignorado quando o processo pai passa STARTUPINFO SW_HIDE no Windows
        let _ = win.hide();
        let _ = win.show();
        let _ = win.unminimize();
        let was_top = win.is_always_on_top().unwrap_or(false);
        let _ = win.set_always_on_top(true);
        if !was_top {
            let _ = win.set_always_on_top(false);
        }
        let _ = win.set_focus();
    }
}

/// Garante instância única do Tauri Desktop: se já houver uma aberta, envia sinal para trazê-la à frente!
fn acquire_single_instance_or_wakeup() -> Option<TcpListener> {
    let single_addr = SocketAddr::from(([127, 0, 0, 1], 4001));
    match TcpListener::bind(single_addr) {
        Ok(listener) => Some(listener),
        Err(_) => {
            if let Ok(mut stream) = TcpStream::connect_timeout(&single_addr, Duration::from_millis(300)) {
                let _ = stream.write_all(b"SHOW");
            }
            None
        }
    }
}

fn init_system_tray(app: &tauri::App) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "open", "Abrir Rustcord", true, None::<&str>)?;
    let pin_item = MenuItem::with_id(app, "pin", "Alternar Sempre no Topo", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Sair do Rustcord", true, None::<&str>)?;
    let tray_menu = Menu::with_items(app, &[&open_item, &pin_item, &quit_item])?;

    let mut tray_builder = TrayIconBuilder::new()
        .menu(&tray_menu)
        .tooltip("Rustcord — Discord em Rust + Tauri v2")
        .on_menu_event(|app_handle, event| match event.id.as_ref() {
            "open" => show_and_focus_main(app_handle),
            "pin" => {
                if let Some(win) = app_handle.get_webview_window("main") {
                    let cur = win.is_always_on_top().unwrap_or(false);
                    let _ = win.set_always_on_top(!cur);
                }
            }
            "quit" => {
                if let Some(managed) = app_handle.try_state::<ManagedBackend>() {
                    managed.stop();
                }
                app_handle.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_and_focus_main(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        tray_builder = tray_builder.icon(icon);
    }

    let tray = tray_builder.build(app)?;
    // Mantém o TrayIcon vivo durante todo o ciclo de vida do App
    app.manage(tray);
    Ok(())
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        log_step(&format!("PANIC: {info}"));
    }));
    log_step("=== Rustcord Tauri v2 starting ===");

    let Some(instance_listener) = acquire_single_instance_or_wakeup() else {
        log_step("Existing Rustcord instance woken up; exiting duplicate process.");
        return;
    };

    let (child, spawned_by_shell) = ensure_local_backend_running();

    let build_res = tauri::Builder::default()
        .manage(ManagedBackend {
            child: Mutex::new(child),
            spawned_by_shell,
            last_mentions: AtomicU32::new(0),
        })
        .setup(move |app| {
            log_step(&format!(
                "Setup hook: webview windows count = {}",
                app.webview_windows().len()
            ));

            if let Err(err) = init_system_tray(app) {
                log_step(&format!("Tray init warning (non-fatal): {err}"));
            } else {
                log_step("Tray initialized OK");
            }

            let handle_for_ipc = app.handle().clone();
            thread::spawn(move || {
                for incoming in instance_listener.incoming().flatten() {
                    let mut buf = [0u8; 8];
                    let mut s = incoming;
                    let _ = s.read(&mut buf);
                    show_and_focus_main(&handle_for_ipc);
                }
            });

            show_and_focus_main(app.handle());
            log_step("Main window forced visible and focused");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_desktop_info,
            toggle_always_on_top,
            minimize_to_tray,
            sync_unread_badge
        ])
        .build(tauri::generate_context!());

    match build_res {
        Ok(app) => {
            log_step("Entering Tauri event loop");
            app.run(|app_handle, event| {
                if let tauri::RunEvent::Exit = event {
                    log_step("App exiting cleanly");
                    if let Some(managed) = app_handle.try_state::<ManagedBackend>() {
                        managed.stop();
                    }
                }
            });
        }
        Err(err) => {
            log_step(&format!("FATAL Tauri build error: {err}"));
        }
    }
}
