mod app;
mod error;
mod extractors;
mod modules;
mod state;

use std::net::SocketAddr;
use tracing::info;

use crate::state::AppState;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            std::env::var("RUST_LOG")
                .unwrap_or_else(|_| "rustcord_server=info,rustcord_storage=info,rustcord_gateway=info,rustcord_voice=info".to_string()),
        )
        .init();

    let port: u16 = std::env::var("RUSTCORD_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4000);
    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "sqlite://rustcord.db?mode=rwc".to_string());
    let ws_endpoint = format!("ws://127.0.0.1:{port}/gateway/ws");

    let state = AppState::new(&db_url, &ws_endpoint)
        .await
        .expect("falha ao inicializar banco de dados e estado do Rustcord");
    state.spawn_read_state_flusher();

    let app = app::build_router(state);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    info!("Rustcord Server (REST + Gateway + Voice SFU) escutando em http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("falha ao vincular porta TCP");
    axum::serve(listener, app)
        .await
        .expect("erro fatal no servidor Axum");
}
