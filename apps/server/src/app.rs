use axum::{
    extract::{Path, State},
    http::{header::CONTENT_TYPE, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use tower_http::cors::CorsLayer;

use crate::{modules, state::AppState};

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health_handler))
        .merge(modules::auth::router())
        .merge(modules::guilds::router())
        .merge(modules::messages::router())
        .merge(modules::dms::router())
        .merge(modules::gateway_ws::router())
        .route("/", get(ui_index_handler))
        .route("/assets/:asset_name", get(ui_asset_handler))
        .route("/uploads/:file_key", get(uploaded_file_handler))
        .fallback(get(ui_index_handler))
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn health_handler(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "service": "rustcord-server",
        "engine": "rust-tokio-axum-sqlx",
        "active_sessions": state.gateway.active_session_count(),
        "voice_opus": state.voice.opus_config(),
    }))
}

fn resolve_ui_dist_dir() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let local_ui = dir.join("ui-dist");
            if local_ui.join("index.html").is_file() {
                return local_ui;
            }
            let workspace_ui = dir.join("..\\..\\apps\\client\\dist");
            if workspace_ui.join("index.html").is_file() {
                return workspace_ui;
            }
        }
    }
    std::path::PathBuf::from("apps/client/dist")
}

async fn ui_index_handler() -> Response {
    let index_path = resolve_ui_dist_dir().join("index.html");
    match tokio::fs::read(index_path).await {
        Ok(bytes) => (
            StatusCode::OK,
            [(CONTENT_TYPE, "text/html; charset=utf-8")],
            bytes,
        )
            .into_response(),
        Err(_) => (
            StatusCode::NOT_FOUND,
            "UI bundle not found (run npm run build in apps/client)",
        )
            .into_response(),
    }
}

async fn uploaded_file_handler(Path(file_key): Path<String>) -> Response {
    if file_key.contains("..") || file_key.contains('/') || file_key.contains('\\') {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let file_path = std::path::Path::new("uploads").join(&file_key);
    let lower = file_key.to_ascii_lowercase();
    let content_type = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "application/octet-stream"
    };

    match tokio::fs::read(file_path).await {
        Ok(bytes) => {
            if content_type == "application/octet-stream" {
                (
                    StatusCode::OK,
                    [
                        (CONTENT_TYPE, content_type),
                        (
                            axum::http::header::CONTENT_DISPOSITION,
                            "attachment",
                        ),
                    ],
                    bytes,
                )
                    .into_response()
            } else {
                (StatusCode::OK, [(CONTENT_TYPE, content_type)], bytes).into_response()
            }
        }
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn ui_asset_handler(Path(asset_name): Path<String>) -> Response {
    if asset_name.contains("..") || asset_name.contains('/') || asset_name.contains('\\') {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let file_path = resolve_ui_dist_dir().join("assets").join(&asset_name);
    let content_type = if asset_name.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if asset_name.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if asset_name.ends_with(".svg") {
        "image/svg+xml"
    } else if asset_name.ends_with(".png") {
        "image/png"
    } else {
        "application/octet-stream"
    };

    match tokio::fs::read(file_path).await {
        Ok(bytes) => (StatusCode::OK, [(CONTENT_TYPE, content_type)], bytes).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}
