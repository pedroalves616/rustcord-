# Abre o aplicativo desktop nativo standalone Rustcord.exe (Tauri v2)
# - Sem janela preta de console (windows_subsystem = "windows")
# - Frontend embutido dentro do próprio Rustcord.exe (não precisa de Node/Vite!)
# - Sobe automaticamente o rustcord-server.exe em 127.0.0.1:4000 caso ainda não esteja rodando
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Start-Process -FilePath "$root\dist-desktop\Rustcord.exe" -WorkingDirectory "$root\dist-desktop"
