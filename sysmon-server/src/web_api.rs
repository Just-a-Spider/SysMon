use axum::{
    routing::{get, post},
    Router, Json, extract::{State, ConnectInfo}, response::Html, http::StatusCode
};
use serde::Serialize;
use std::sync::Arc;
use tokio::sync::Mutex;
use crate::AppState;
use std::net::SocketAddr;

#[derive(Serialize)]
struct DiagnosticsResponse {
    server_version: &'static str,
    uptime_secs: u64,
    lan_ips: Vec<String>,
    tcp_port: u16,
    web_port: u16,
    controller_port: u16,
    stream_port: u16,
    active_clients: usize,
    last_client_addr: Option<String>,
    last_telemetry_ok_secs_ago: Option<u64>,
    last_client_msg_secs_ago: Option<u64>,
    last_controller_pkt_secs_ago: Option<u64>,
    gpu_usage_supported: bool,
}

fn require_loopback(addr: &SocketAddr) -> Result<(), StatusCode> {
    if addr.ip().is_loopback() {
        Ok(())
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

pub async fn run_web_server(state: Arc<Mutex<AppState>>, port: u16) {
    let app = Router::new()
        .route("/", get(serve_index))
        .route("/config", get(serve_config))
        .route("/favicon.png", get(serve_favicon))
        .route("/api/config", get(get_config).post(update_config))
        .route("/api/macros", get(get_macros).post(update_macros))
        .route("/api/telemetry", get(get_telemetry))
        .route("/api/diagnostics", get(get_diagnostics))
        .route("/api/test-notify", post(test_notify))
        .route("/api/stream/sources", get(get_stream_sources))
        .route("/api/stream/picker", get(trigger_screencast_picker).post(trigger_screencast_picker))
        .route("/api/stream/toggle", get(toggle_stream).post(toggle_stream))
        .route("/api/stream/status", get(get_stream_status))
        .route("/api/logs", get(get_logs))
        .with_state(state);

    let addr = format!("0.0.0.0:{}", port);
    if let Ok(listener) = tokio::net::TcpListener::bind(&addr).await {
        tracing::info!("Web config dashboard listening on {}", addr);
        let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
    } else {
        tracing::error!("Failed to bind web config to {}", addr);
    }
}

async fn serve_index() -> Html<&'static str> {
    Html(include_str!("../../sysmon-web/index.html"))
}

async fn serve_favicon() -> ([(axum::http::header::HeaderName, &'static str); 1], &'static [u8]) {
    (
        [(axum::http::header::CONTENT_TYPE, "image/png")],
        include_bytes!("../../sysmon-3ds/icon.png"),
    )
}

async fn serve_config(ConnectInfo(addr): ConnectInfo<SocketAddr>) -> Result<Html<&'static str>, StatusCode> {
    if addr.ip().is_loopback() {
        Ok(Html(include_str!("../../sysmon-web/config.html")))
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

async fn get_config(ConnectInfo(addr): ConnectInfo<SocketAddr>, State(state): State<Arc<Mutex<AppState>>>) -> Result<Json<crate::AppConfig>, StatusCode> {
    if !addr.ip().is_loopback() { return Err(StatusCode::FORBIDDEN); }
    let s = state.lock().await;
    Ok(Json(s.config.clone()))
}

async fn update_config(ConnectInfo(addr): ConnectInfo<SocketAddr>, State(state): State<Arc<Mutex<AppState>>>, Json(mut payload): Json<crate::AppConfig>) -> Result<Json<bool>, StatusCode> {
    if !addr.ip().is_loopback() { return Err(StatusCode::FORBIDDEN); }
    if payload.lhm_port == 0 {
        payload.lhm_port = 8085;
    }
    let mut s = state.lock().await;
    s.config = payload;
    s.should_restart_server = true;
    s.save_config();
    Ok(Json(true))
}

async fn get_macros(ConnectInfo(addr): ConnectInfo<SocketAddr>, State(state): State<Arc<Mutex<AppState>>>) -> Result<Json<Vec<crate::sys::MacroDef>>, StatusCode> {
    if !addr.ip().is_loopback() { return Err(StatusCode::FORBIDDEN); }
    let s = state.lock().await;
    Ok(Json(s.macros.clone()))
}

async fn update_macros(ConnectInfo(addr): ConnectInfo<SocketAddr>, State(state): State<Arc<Mutex<AppState>>>, Json(payload): Json<Vec<crate::sys::MacroDef>>) -> Result<Json<bool>, StatusCode> {
    if !addr.ip().is_loopback() { return Err(StatusCode::FORBIDDEN); }
    let mut s = state.lock().await;
    s.macros = payload;
    s.save_macros();
    Ok(Json(true))
}

async fn get_telemetry(State(state): State<Arc<Mutex<AppState>>>) -> Json<Option<crate::sys::TelemetryData>> {
    let s = state.lock().await;
    Json(s.latest_telemetry.clone())
}

async fn get_stream_sources() -> Json<Vec<crate::streamer::StreamSource>> {
    Json(crate::streamer::list_sources())
}

async fn trigger_screencast_picker(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<Mutex<AppState>>>,
) -> Result<Json<String>, StatusCode> {
    require_loopback(&addr)?;
    let s = state.lock().await;
    let st = s.streamer_state.clone();
    match crate::streamer::trigger_os_screencast_picker(st).await {
        Ok(desc) => Ok(Json(desc)),
        Err(e) => Ok(Json(format!("Error: {}", e))),
    }
}

async fn toggle_stream(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<Mutex<AppState>>>,
) -> Result<Json<bool>, StatusCode> {
    require_loopback(&addr)?;
    let s = state.lock().await;
    let cur = s.streamer_state.is_sharing_enabled.load(std::sync::atomic::Ordering::SeqCst);
    s.streamer_state.is_sharing_enabled.store(!cur, std::sync::atomic::Ordering::SeqCst);
    Ok(Json(!cur))
}

async fn get_diagnostics(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<Mutex<AppState>>>,
) -> Result<Json<DiagnosticsResponse>, StatusCode> {
    require_loopback(&addr)?;
    let (tcp_port, web_port, controller_port, stream_port, gpu_usage_supported, diag) = {
        let s = state.lock().await;
        let gpu_ok = s
            .latest_telemetry
            .as_ref()
            .is_some_and(|t| t.gpu_usage.is_some());
        (
            s.config.port,
            s.config.web_port,
            s.config.controller_port,
            s.active_stream_port,
            gpu_ok,
            s.diagnostics.clone(),
        )
    };

    Ok(Json(DiagnosticsResponse {
        server_version: env!("CARGO_PKG_VERSION"),
        uptime_secs: diag.uptime_secs(),
        lan_ips: crate::get_local_ipv4_addrs(),
        tcp_port,
        web_port,
        controller_port,
        stream_port,
        active_clients: diag.active_clients(),
        last_client_addr: diag.last_client_addr(),
        last_telemetry_ok_secs_ago: diag.last_telemetry_ok_secs_ago(),
        last_client_msg_secs_ago: diag.last_client_msg_secs_ago(),
        last_controller_pkt_secs_ago: diag.last_controller_pkt_secs_ago(),
        gpu_usage_supported,
    }))
}

async fn test_notify(ConnectInfo(addr): ConnectInfo<SocketAddr>) -> Result<Json<bool>, StatusCode> {
    require_loopback(&addr)?;
    crate::sys::trigger_notify();
    Ok(Json(true))
}

async fn get_stream_status(State(state): State<Arc<Mutex<AppState>>>) -> Json<crate::streamer::StreamStatus> {
    let s = state.lock().await;
    let st = &s.streamer_state;
    let sources = crate::streamer::list_sources();
    let src_idx = st.source_idx.load(std::sync::atomic::Ordering::SeqCst);
    let src_name = sources.get(src_idx % sources.len().max(1)).map(|x| x.name.clone()).unwrap_or_else(|| "Primary Display".to_string());

    Json(crate::streamer::StreamStatus {
        is_sharing_enabled: st.is_sharing_enabled.load(std::sync::atomic::Ordering::SeqCst),
        is_active: st.is_active.load(std::sync::atomic::Ordering::SeqCst),
        port: st.stream_port.load(std::sync::atomic::Ordering::SeqCst),
        source_name: src_name,
        mode: st.mode.load(std::sync::atomic::Ordering::SeqCst),
        zoom: st.zoom.load(std::sync::atomic::Ordering::SeqCst),
    })
}

async fn get_logs(ConnectInfo(addr): ConnectInfo<SocketAddr>) -> Result<(axum::http::HeaderMap, String), StatusCode> {
    if !addr.ip().is_loopback() {
        return Err(StatusCode::FORBIDDEN);
    }
    let log_path = crate::get_config_dir().join("sysmon.log");
    let content = std::fs::read_to_string(&log_path).unwrap_or_else(|_| "No logs recorded yet.\n".to_string());
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        "text/plain; charset=utf-8".parse().unwrap(),
    );
    Ok((headers, content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    fn make_state() -> Arc<Mutex<AppState>> {
        let cfg = crate::AppConfig::default();
        let stream_port = cfg.stream_port;
        Arc::new(Mutex::new(AppState {
            config: cfg,
            is_server_running: true,
            should_restart_server: false,
            weather_string: "--C".to_string(),
            last_ping: std::time::Instant::now(),
            macros: Vec::new(),
            latest_telemetry: None,
            active_stream_port: stream_port,
            streamer_state: Arc::new(crate::streamer::StreamerState::new(stream_port)),
            diagnostics: Arc::new(crate::DiagnosticsTracker::new()),
        }))
    }

    #[test]
    fn test_require_loopback() {
        let local = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 12345);
        let remote = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), 12345);
        assert_eq!(require_loopback(&local), Ok(()));
        assert_eq!(require_loopback(&remote), Err(StatusCode::FORBIDDEN));
    }

    #[tokio::test]
    async fn test_stream_endpoints_reject_non_loopback() {
        let state = make_state();
        let remote = ConnectInfo(SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), 4444));
        assert_eq!(toggle_stream(remote, State(state.clone())).await.err(), Some(StatusCode::FORBIDDEN));
        assert_eq!(
            trigger_screencast_picker(remote, State(state.clone())).await.err(),
            Some(StatusCode::FORBIDDEN)
        );
        assert_eq!(get_diagnostics(remote, State(state)).await.err(), Some(StatusCode::FORBIDDEN));
        assert_eq!(test_notify(remote).await.err(), Some(StatusCode::FORBIDDEN));
    }

    #[tokio::test]
    async fn test_toggle_stream_and_diagnostics_allow_loopback() {
        let state = make_state();
        let local = ConnectInfo(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 5555));
        let enabled = toggle_stream(local, State(state.clone())).await.unwrap();
        assert!(enabled.0);
        let diag = get_diagnostics(local, State(state)).await.unwrap();
        assert_eq!(diag.0.server_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(diag.0.active_clients, 0);
        assert!(!diag.0.gpu_usage_supported);
    }
}
