mod server;
mod streamer;
mod sys;
mod web_api;
mod controller;
mod logging;
mod amd_adl;
mod win_hw;

use std::sync::Arc;
use tokio::sync::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;
use tray_icon::{TrayIconBuilder, Icon, TrayIconEvent};
use muda::{Menu, MenuItem, PredefinedMenuItem, MenuEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};

const NEVER_MS: u64 = u64::MAX;

pub struct DiagnosticsTracker {
    started_at: Instant,
    active_clients: AtomicUsize,
    last_telemetry_ok_ms: AtomicU64,
    last_client_msg_ms: AtomicU64,
    last_controller_pkt_ms: AtomicU64,
    last_client_addr: std::sync::Mutex<Option<String>>,
}

impl DiagnosticsTracker {
    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            active_clients: AtomicUsize::new(0),
            last_telemetry_ok_ms: AtomicU64::new(NEVER_MS),
            last_client_msg_ms: AtomicU64::new(NEVER_MS),
            last_controller_pkt_ms: AtomicU64::new(NEVER_MS),
            last_client_addr: std::sync::Mutex::new(None),
        }
    }

    fn elapsed_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    fn secs_ago(&self, slot: &AtomicU64) -> Option<u64> {
        let recorded = slot.load(Ordering::Relaxed);
        if recorded == NEVER_MS {
            None
        } else {
            Some(self.elapsed_ms().saturating_sub(recorded) / 1000)
        }
    }

    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    pub fn client_connected(&self, addr: String) {
        self.active_clients.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut lock) = self.last_client_addr.lock() {
            *lock = Some(addr);
        }
    }

    pub fn client_disconnected(&self) {
        let mut current = self.active_clients.load(Ordering::Relaxed);
        loop {
            let next = current.saturating_sub(1);
            match self.active_clients.compare_exchange_weak(
                current,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => current = actual,
            }
        }
    }

    pub fn active_clients(&self) -> usize {
        self.active_clients.load(Ordering::Relaxed)
    }

    pub fn last_client_addr(&self) -> Option<String> {
        self.last_client_addr.lock().ok().and_then(|l| l.clone())
    }

    pub fn record_telemetry_ok(&self) {
        self.last_telemetry_ok_ms.store(self.elapsed_ms(), Ordering::Relaxed);
    }

    pub fn record_client_msg(&self) {
        self.last_client_msg_ms.store(self.elapsed_ms(), Ordering::Relaxed);
    }

    pub fn record_controller_packet(&self) {
        self.last_controller_pkt_ms.store(self.elapsed_ms(), Ordering::Relaxed);
    }

    pub fn last_telemetry_ok_secs_ago(&self) -> Option<u64> {
        self.secs_ago(&self.last_telemetry_ok_ms)
    }

    pub fn last_client_msg_secs_ago(&self) -> Option<u64> {
        self.secs_ago(&self.last_client_msg_ms)
    }

    pub fn last_controller_pkt_secs_ago(&self) -> Option<u64> {
        self.secs_ago(&self.last_controller_pkt_ms)
    }
}

pub fn get_local_ipv4_addrs() -> Vec<String> {
    let mut addrs = Vec::new();
    let networks = sysinfo::Networks::new_with_refreshed_list();
    for (_name, data) in &networks {
        for ip_net in data.ip_networks() {
            if let std::net::IpAddr::V4(v4) = ip_net.addr {
                if !v4.is_loopback() && !v4.is_unspecified() && !v4.is_link_local() {
                    let s = v4.to_string();
                    if !addrs.contains(&s) {
                        addrs.push(s);
                    }
                }
            }
        }
    }
    if addrs.is_empty() {
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if sock.connect("192.0.2.1:80").is_ok() {
                if let Ok(std::net::SocketAddr::V4(local)) = sock.local_addr() {
                    let ip = *local.ip();
                    if !ip.is_loopback() && !ip.is_unspecified() {
                        addrs.push(ip.to_string());
                    }
                }
            }
        }
    }
    addrs.sort();
    addrs
}

fn default_web_port() -> u16 { 7342 }
fn default_stream_port() -> u16 { 7340 }
fn default_controller_port() -> u16 { 7339 }
fn default_lhm_port() -> u16 { 8085 }

fn default_macros() -> Vec<crate::sys::MacroDef> {
    vec![
        crate::sys::MacroDef {
            button: Some("T1".to_string()),
            label: "TaskMgr".to_string(),
            kind: "keys".to_string(),
            value: "ctrl+shift+esc".to_string(),
            color: "#00E5FF".to_string(),
            icon: "".to_string(),
        },
        crate::sys::MacroDef {
            button: Some("T2".to_string()),
            label: "Calc".to_string(),
            kind: "cmd".to_string(),
            #[cfg(windows)]
            value: "calc.exe".to_string(),
            #[cfg(not(windows))]
            value: "gnome-calculator || kcalc || xcalc".to_string(),
            color: "#FF5252".to_string(),
            icon: "".to_string(),
        },
        crate::sys::MacroDef {
            button: Some("T3".to_string()),
            label: "Google".to_string(),
            kind: "open".to_string(),
            value: "https://google.com".to_string(),
            color: "#69F0AE".to_string(),
            icon: "".to_string(),
        },
        crate::sys::MacroDef {
            button: Some("T4".to_string()),
            label: "Notepad".to_string(),
            kind: "cmd".to_string(),
            #[cfg(windows)]
            value: "notepad.exe".to_string(),
            #[cfg(not(windows))]
            value: "gedit || kwrite || mousepad || nano".to_string(),
            color: "#FFD700".to_string(),
            icon: "".to_string(),
        },
    ]
}

#[derive(Serialize, Deserialize, Clone)]
pub struct AppConfig {
    pub pin: String,
    pub port: u16,
    pub update_interval_ms: u64,
    #[serde(default = "default_web_port")]
    pub web_port: u16,
    #[serde(default = "default_stream_port")]
    pub stream_port: u16,
    #[serde(default = "default_controller_port")]
    pub controller_port: u16,
    #[serde(default = "default_lhm_port")]
    pub lhm_port: u16,
    #[serde(default)]
    pub sort_by_ram: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            pin: "1234".to_string(),
            port: 7341,
            stream_port: 7340,
            controller_port: 7339,
            lhm_port: 8085,
            update_interval_ms: 1500,
            web_port: 7342,
            sort_by_ram: false,
        }
    }
}

pub struct AppState {
    pub config: AppConfig,
    pub is_server_running: bool,
    pub should_restart_server: bool,
    pub weather_string: String,
    pub last_ping: Instant,
    pub macros: Vec<crate::sys::MacroDef>,
    pub latest_telemetry: Option<crate::sys::TelemetryData>,
    pub active_stream_port: u16,
    pub streamer_state: Arc<crate::streamer::StreamerState>,
    pub diagnostics: Arc<DiagnosticsTracker>,
}

fn get_config_dir() -> std::path::PathBuf {
    let mut dir = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    dir.push("sysmon-server");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

impl AppState {
    pub fn save_config(&self) {
        let path = get_config_dir().join("config.json");
        if let Ok(json) = serde_json::to_string_pretty(&self.config) {
            let _ = std::fs::write(path, json);
        }
    }
    
    pub fn save_macros(&self) {
        let path = get_config_dir().join("macros.json");
        if let Ok(json) = serde_json::to_string_pretty(&self.macros) {
            let _ = std::fs::write(path, json);
        }
    }
}

fn has_headless_flag<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .any(|a| matches!(a.as_ref(), "--headless" | "--no-tray"))
}

fn has_version_flag<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .any(|a| matches!(a.as_ref(), "--version" | "-V"))
}

fn extract_panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "unknown panic".to_string()
    }
}

fn create_tray_icon() -> Result<Icon, String> {
    let icon_data = include_bytes!("../../sysmon-3ds/icon.png");
    let img = image::load_from_memory(icon_data)
        .map_err(|e| format!("Failed to decode embedded icon: {}", e))?
        .into_rgba8();
    let width = img.width();
    let height = img.height();
    Icon::from_rgba(img.into_raw(), width, height)
        .map_err(|e| format!("Failed to build tray icon: {}", e))
}

struct TrayUi {
    event_loop: tao::event_loop::EventLoop<()>,
    tray_icon: tray_icon::TrayIcon,
    web_i: MenuItem,
    logs_i: MenuItem,
    start_i: MenuItem,
    stop_i: MenuItem,
    quit_i: MenuItem,
    #[cfg(feature = "cam")]
    status_i: MenuItem,
    #[cfg(feature = "cam")]
    source_i: MenuItem,
    #[cfg(feature = "cam")]
    pick_os_i: MenuItem,
    #[cfg(feature = "cam")]
    toggle_stream_i: MenuItem,
    #[cfg(feature = "cam")]
    zoom_i: MenuItem,
    #[cfg(feature = "cam")]
    next_src_i: MenuItem,
    #[cfg(feature = "cam")]
    prev_src_i: MenuItem,
}

fn init_tray_ui() -> Result<TrayUi, String> {
    let event_loop = EventLoopBuilder::new().build();

    let tray_menu = Menu::new();
    #[cfg(feature = "cam")]
    let status_i = MenuItem::new("Stream: STANDBY", false, None);
    #[cfg(feature = "cam")]
    let source_i = MenuItem::new("Source: None Selected", false, None);
    #[cfg(feature = "cam")]
    let pick_os_i = MenuItem::new("Choose Window / Screen (OS Dialog)...", true, None);
    #[cfg(feature = "cam")]
    let toggle_stream_i = MenuItem::new("Start Screen Sharing", true, None);
    #[cfg(feature = "cam")]
    let zoom_i = MenuItem::new("Zoom: FIT (Triangle)", true, None);
    #[cfg(feature = "cam")]
    let next_src_i = MenuItem::new("Stream: Next Monitor", true, None);
    #[cfg(feature = "cam")]
    let prev_src_i = MenuItem::new("Stream: Prev Monitor", true, None);

    let web_i = MenuItem::new("Open Web Config", true, None);
    let logs_i = MenuItem::new("Open Log File", true, None);
    let start_i = MenuItem::new("Start Server", true, None);
    let stop_i = MenuItem::new("Stop Server", true, None);
    let quit_i = MenuItem::new("Quit", true, None);

    #[cfg(feature = "cam")]
    {
        let _ = tray_menu.append(&status_i);
        let _ = tray_menu.append(&source_i);
        let _ = tray_menu.append(&PredefinedMenuItem::separator());
        let _ = tray_menu.append(&pick_os_i);
        let _ = tray_menu.append(&toggle_stream_i);
        let _ = tray_menu.append(&zoom_i);
        let _ = tray_menu.append(&next_src_i);
        let _ = tray_menu.append(&prev_src_i);
        let _ = tray_menu.append(&PredefinedMenuItem::separator());
    }

    let _ = tray_menu.append(&web_i);
    let _ = tray_menu.append(&logs_i);
    let _ = tray_menu.append(&start_i);
    let _ = tray_menu.append(&stop_i);
    let _ = tray_menu.append(&PredefinedMenuItem::separator());
    let _ = tray_menu.append(&quit_i);

    let tray_icon = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_tooltip("SysMon Companion")
        .with_icon(create_tray_icon()?)
        .build()
        .map_err(|e| e.to_string())?;

    Ok(TrayUi {
        event_loop,
        tray_icon,
        web_i,
        logs_i,
        start_i,
        stop_i,
        quit_i,
        #[cfg(feature = "cam")]
        status_i,
        #[cfg(feature = "cam")]
        source_i,
        #[cfg(feature = "cam")]
        pick_os_i,
        #[cfg(feature = "cam")]
        toggle_stream_i,
        #[cfg(feature = "cam")]
        zoom_i,
        #[cfg(feature = "cam")]
        next_src_i,
        #[cfg(feature = "cam")]
        prev_src_i,
    })
}

fn try_init_tray_ui() -> Result<TrayUi, String> {
    let prev_hook = Arc::new(std::panic::take_hook());
    let hook_clone = prev_hook.clone();
    let main_tid = std::thread::current().id();

    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() != main_tid {
            hook_clone(info);
        }
    }));

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(init_tray_ui));

    std::panic::set_hook(Box::new(move |info| {
        prev_hook(info);
    }));

    match result {
        Ok(inner) => inner,
        Err(payload) => Err(extract_panic_message(payload)),
    }
}

fn main() {
    let cli_args: Vec<String> = std::env::args().skip(1).collect();
    if has_version_flag(&cli_args) {
        println!("sysmon-server {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let config_dir = get_config_dir();
    let _log_guard = logging::init_logging(&config_dir);
    tracing::info!("SysMon Server v{} initializing...", env!("CARGO_PKG_VERSION"));
    tracing::info!("Configuration & log directory: {:?}", config_dir);

    let headless_requested = has_headless_flag(&cli_args);

    #[cfg(target_os = "linux")]
    let gui_available = if headless_requested {
        tracing::info!("Headless mode requested via CLI flag; system tray disabled.");
        false
    } else {
        let has_display = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        if !has_display {
            tracing::warn!("No DISPLAY or WAYLAND_DISPLAY detected; starting in headless mode (system tray disabled).");
            false
        } else {
            // On Wayland compositors (COSMIC, GNOME, KDE), libayatana-appindicator / GtkStatusIcon
            // requires the X11/XWayland backend to connect with StatusNotifierWatcher
            // and avoid Gtk-CRITICAL scale factor assertion failures.
            gtk::gdk::set_allowed_backends("x11");
            match gtk::init() {
                Ok(()) => true,
                Err(e) => {
                    tracing::warn!("Failed to initialize GTK ({}); starting in headless mode (system tray disabled).", e);
                    false
                }
            }
        }
    };

    #[cfg(not(target_os = "linux"))]
    let gui_available = !headless_requested;

    let config_path = config_dir.join("config.json");
    let mut config = AppConfig::default();
    if let Ok(content) = std::fs::read_to_string(config_path) {
        if let Ok(parsed) = serde_json::from_str::<AppConfig>(&content) {
            config = parsed;
        }
    }

    let macros_path = get_config_dir().join("macros.json");
    let mut macros: Vec<crate::sys::MacroDef> = if let Ok(content) = std::fs::read_to_string(&macros_path) {
        serde_json::from_str(&content).unwrap_or_default()
    } else {
        Vec::new()
    };

    if macros.is_empty() {
        macros = default_macros();
        let _ = std::fs::write(&macros_path, serde_json::to_string_pretty(&macros).unwrap_or_default());
    }

    let initial_stream_port = config.stream_port;
    let web_port_for_log = config.web_port;
    let streamer_state = Arc::new(streamer::StreamerState::new(initial_stream_port));

    let diagnostics = Arc::new(DiagnosticsTracker::new());

    let state = Arc::new(Mutex::new(AppState {
        config,
        is_server_running: true,
        should_restart_server: false,
        weather_string: "--C".to_string(),
        last_ping: Instant::now() - std::time::Duration::from_secs(100),
        macros,
        latest_telemetry: None,
        active_stream_port: initial_stream_port,
        streamer_state: streamer_state.clone(),
        diagnostics: diagnostics.clone(),
    }));

    let server_state = state.clone();
    
    // We need to keep this thread alive, and we must clone the state to pass to web server
    let web_state = state.clone();
    #[cfg(feature = "cam")]
    let streamer_state_clone = streamer_state.clone();
    let streamer_app_state = state.clone();

    let server_thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
        rt.block_on(async {
            // Listen for SIGINT / Ctrl+C in terminal console
            tokio::spawn(async {
                if let Ok(()) = tokio::signal::ctrl_c().await {
                    tracing::info!("Shutting down SysMon Server...");
                    std::process::exit(0);
                }
            });

            // Spawn the web config server
            let web_port = web_state.lock().await.config.web_port;
            tokio::spawn(async move {
                web_api::run_web_server(web_state, web_port).await;
            });

            // Spawn the screen streamer server (if cam feature enabled)
            #[cfg(feature = "cam")]
            {
                let stream_port = streamer_app_state.lock().await.config.stream_port;
                let streamer_st = streamer_state_clone.clone();
                let st_app = streamer_app_state.clone();
                tokio::spawn(async move {
                    let st_clone = streamer_st.clone();
                    let bind_task = tokio::spawn(async move {
                        streamer::run_streamer(st_clone, stream_port).await;
                    });
                    
                    // Wait briefly for port binding, then sync active_stream_port
                    tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
                    let actual_port = streamer_st.stream_port.load(std::sync::atomic::Ordering::SeqCst);
                    {
                        let mut s = st_app.lock().await;
                        s.active_stream_port = actual_port;
                    }
                    let _ = bind_task.await;
                });
            }

            // Spawn the UDP Controller & LAN Discovery server (port 7339)
            let (ctrl_port, tcp_port, ctrl_pin) = {
                let s = streamer_app_state.lock().await;
                (s.config.controller_port, s.config.port, s.config.pin.parse::<u32>().unwrap_or(1234))
            };
            let ctrl_diag = diagnostics.clone();
            tokio::spawn(async move {
                controller::run_controller_server(ctrl_port, tcp_port, ctrl_pin, Some(ctrl_diag)).await;
            });

            // TCP Server loop
            let mut server_task: Option<tokio::task::JoinHandle<()>> = None;
            loop {
                let (should_run, port, should_restart) = {
                    let mut s = server_state.lock().await;
                    let restart = s.should_restart_server;
                    if restart {
                        s.should_restart_server = false;
                    }
                    (s.is_server_running, s.config.port, restart)
                };

                if should_restart {
                    if let Some(task) = server_task.take() {
                        task.abort();
                    }
                }

                if should_run && server_task.is_none() {
                    let st = server_state.clone();
                    server_task = Some(tokio::spawn(async move {
                        server::run_server(st, port).await;
                    }));
                } else if !should_run && server_task.is_some() {
                    if let Some(task) = server_task.take() {
                        task.abort();
                    }
                }

                tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;
            }
        });
    });

    let tray_ui = if gui_available {
        match try_init_tray_ui() {
            Ok(ui) => Some(ui),
            Err(reason) => {
                tracing::warn!("System tray unavailable ({}). Continuing in headless mode.", reason);
                #[cfg(target_os = "linux")]
                if reason.to_ascii_lowercase().contains("appindicator") {
                    tracing::warn!(
                        "Install AppIndicator runtime library to enable the system tray (Debian/Ubuntu: 'sudo apt install libayatana-appindicator3-1', Fedora: 'sudo dnf install libayatana-appindicator-gtk3', Arch: 'sudo pacman -S libayatana-appindicator')."
                    );
                }
                None
            }
        }
    } else {
        None
    };

    let Some(TrayUi {
        event_loop,
        tray_icon: _tray_icon,
        web_i,
        logs_i,
        start_i,
        stop_i,
        quit_i,
        #[cfg(feature = "cam")]
        status_i,
        #[cfg(feature = "cam")]
        source_i,
        #[cfg(feature = "cam")]
        pick_os_i,
        #[cfg(feature = "cam")]
        toggle_stream_i,
        #[cfg(feature = "cam")]
        zoom_i,
        #[cfg(feature = "cam")]
        next_src_i,
        #[cfg(feature = "cam")]
        prev_src_i,
    }) = tray_ui else {
        tracing::info!(
            "SysMon Server running in headless mode (no system tray). Web config: http://127.0.0.1:{}/config - press Ctrl+C to stop.",
            web_port_for_log
        );
        let _ = server_thread.join();
        return;
    };

    let menu_channel = MenuEvent::receiver();
    let _tray_channel = TrayIconEvent::receiver();

    #[cfg(feature = "cam")]
    let tray_streamer = streamer_state.clone();
    #[cfg(feature = "cam")]
    let mut last_tray_update = std::time::Instant::now();

    event_loop.run(move |_, _, control_flow| {
        let _ = &_tray_icon;
        *control_flow = ControlFlow::WaitUntil(std::time::Instant::now() + std::time::Duration::from_millis(100));

        // Periodic dynamic tray update (every 250ms, if cam enabled)
        #[cfg(feature = "cam")]
        if last_tray_update.elapsed() >= std::time::Duration::from_millis(250) {
            last_tray_update = std::time::Instant::now();
            let is_sharing = tray_streamer.is_sharing_enabled.load(std::sync::atomic::Ordering::SeqCst);
            let is_active = tray_streamer.is_active.load(std::sync::atomic::Ordering::SeqCst);
            let zoom = tray_streamer.zoom.load(std::sync::atomic::Ordering::SeqCst);
            let src_name = tray_streamer.active_source_name.lock().map(|s| s.clone()).unwrap_or_else(|_| "Standby".to_string());

            let status_txt = if is_sharing && is_active {
                "[ACTIVE] Stream: Sending to 3DS"
            } else if is_sharing {
                "[READY] Stream: Waiting for 3DS"
            } else {
                "[PAUSED] Stream: Standby"
            };

            let toggle_txt = if is_sharing {
                "Pause Screen Sharing"
            } else {
                "Start Screen Sharing"
            };

            let zoom_txt = if zoom == 1 {
                "Zoom: 1:1 PIXEL CROP"
            } else {
                "Zoom: FIT (Triangle)"
            };

            let source_txt = format!("Source: {}", src_name);

            status_i.set_text(status_txt);
            source_i.set_text(source_txt);
            toggle_stream_i.set_text(toggle_txt);
            zoom_i.set_text(zoom_txt);
        }

        if let Ok(event) = menu_channel.try_recv() {
            if event.id == quit_i.id() {
                *control_flow = ControlFlow::Exit;
                std::process::exit(0);
            } else if event.id == web_i.id() {
                let web_port = state.blocking_lock().config.web_port;
                let _ = open::that(format!("http://127.0.0.1:{}/config", web_port));
            } else if event.id == logs_i.id() {
                let log_path = get_config_dir().join("sysmon.log");
                let _ = open::that(log_path);
            } else if event.id == start_i.id() {
                state.blocking_lock().is_server_running = true;
            } else if event.id == stop_i.id() {
                state.blocking_lock().is_server_running = false;
            }
            #[cfg(feature = "cam")]
            {
                if event.id == pick_os_i.id() {
                    let st_pick = tray_streamer.clone();
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Runtime::new().unwrap();
                        rt.block_on(async {
                            let _ = streamer::trigger_os_screencast_picker(st_pick).await;
                        });
                    });
                } else if event.id == toggle_stream_i.id() {
                    let cur = tray_streamer.is_sharing_enabled.load(std::sync::atomic::Ordering::SeqCst);
                    tray_streamer.is_sharing_enabled.store(!cur, std::sync::atomic::Ordering::SeqCst);
                } else if event.id == next_src_i.id() {
                    tray_streamer.active_pw_node.store(0, std::sync::atomic::Ordering::SeqCst);
                    let count = streamer::list_sources().len().max(1);
                    let cur = tray_streamer.source_idx.load(std::sync::atomic::Ordering::SeqCst);
                    let next_idx = (cur + 1) % count;
                    tray_streamer.source_idx.store(next_idx, std::sync::atomic::Ordering::SeqCst);
                    let sources = streamer::list_sources();
                    if let Ok(mut name) = tray_streamer.active_source_name.lock() {
                        *name = sources.get(next_idx).map(|s| s.name.clone()).unwrap_or_else(|| format!("Display {}", next_idx + 1));
                    }
                    tray_streamer.is_sharing_enabled.store(true, std::sync::atomic::Ordering::SeqCst);
                    tray_streamer.source_version.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                } else if event.id == prev_src_i.id() {
                    tray_streamer.active_pw_node.store(0, std::sync::atomic::Ordering::SeqCst);
                    let count = streamer::list_sources().len().max(1);
                    let cur = tray_streamer.source_idx.load(std::sync::atomic::Ordering::SeqCst);
                    let prev_idx = if cur == 0 { count - 1 } else { cur - 1 };
                    tray_streamer.source_idx.store(prev_idx, std::sync::atomic::Ordering::SeqCst);
                    let sources = streamer::list_sources();
                    if let Ok(mut name) = tray_streamer.active_source_name.lock() {
                        *name = sources.get(prev_idx).map(|s| s.name.clone()).unwrap_or_else(|| format!("Display {}", prev_idx + 1));
                    }
                    tray_streamer.is_sharing_enabled.store(true, std::sync::atomic::Ordering::SeqCst);
                    tray_streamer.source_version.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                } else if event.id == zoom_i.id() {
                    let cur = tray_streamer.zoom.load(std::sync::atomic::Ordering::SeqCst);
                    tray_streamer.zoom.store(if cur == 0 { 1 } else { 0 }, std::sync::atomic::Ordering::SeqCst);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_tray_icon_decodes_embedded_png() {
        assert!(create_tray_icon().is_ok());
    }

    #[test]
    fn test_has_headless_flag() {
        assert!(has_headless_flag(["--headless"]));
        assert!(has_headless_flag(["--foo", "--no-tray"]));
        assert!(!has_headless_flag(["--port", "7341"]));
        assert!(!has_headless_flag::<[&str; 0], &str>([]));
    }

    #[test]
    fn test_has_version_flag() {
        assert!(has_version_flag(["--version"]));
        assert!(has_version_flag(["--headless", "-V"]));
        assert!(!has_version_flag(["--headless"]));
        assert!(!has_version_flag::<[&str; 0], &str>([]));
    }

    #[test]
    fn test_diagnostics_tracker_lifecycle() {
        let diag = DiagnosticsTracker::new();
        assert_eq!(diag.active_clients(), 0);
        assert_eq!(diag.last_client_addr(), None);
        assert_eq!(diag.last_telemetry_ok_secs_ago(), None);
        assert_eq!(diag.last_client_msg_secs_ago(), None);
        assert_eq!(diag.last_controller_pkt_secs_ago(), None);

        diag.client_connected("192.168.1.50:12345".to_string());
        assert_eq!(diag.active_clients(), 1);
        assert_eq!(diag.last_client_addr().as_deref(), Some("192.168.1.50:12345"));

        diag.record_telemetry_ok();
        diag.record_client_msg();
        diag.record_controller_packet();
        assert!(diag.last_telemetry_ok_secs_ago().is_some());
        assert!(diag.last_client_msg_secs_ago().is_some());
        assert!(diag.last_controller_pkt_secs_ago().is_some());

        diag.client_disconnected();
        diag.client_disconnected();
        assert_eq!(diag.active_clients(), 0);
    }

    #[test]
    fn test_extract_panic_message() {
        assert_eq!(extract_panic_message(Box::new("boom")), "boom");
        assert_eq!(extract_panic_message(Box::new(String::from("oops"))), "oops");
        assert_eq!(extract_panic_message(Box::new(42i32)), "unknown panic");
    }
}
