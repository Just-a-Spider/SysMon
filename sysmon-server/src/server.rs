use std::sync::Arc;
use tokio::sync::Mutex;
use crate::AppState;
use std::net::SocketAddr;
use crate::sys::{SysPoller, trigger_macro, kill_proc, trigger_notify_event, set_brightness_level, set_volume_level};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::task::JoinSet;
use serde::Deserialize;
use std::collections::HashSet;

const MAX_CLIENT_LINE_BYTES: usize = 4096;

#[derive(Deserialize, Debug, PartialEq, Eq)]
struct ClientMessage {
    action: String,
    btn: Option<String>,
    pid: Option<u32>,
    pin: Option<String>,
    target: Option<String>,
    value: Option<u8>,
    event: Option<String>,
}

struct ClientGuard {
    diagnostics: Arc<crate::DiagnosticsTracker>,
}

impl Drop for ClientGuard {
    fn drop(&mut self) {
        self.diagnostics.client_disconnected();
    }
}

fn is_valid_pin(received: Option<&str>, expected: &str) -> bool {
    received == Some(expected)
}

async fn read_bounded_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    out: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<Option<bool>> {
    out.clear();
    let mut overflow = false;

    loop {
        let buf = reader.fill_buf().await?;
        if buf.is_empty() {
            if out.is_empty() && !overflow {
                return Ok(None);
            }
            return Ok(Some(!overflow));
        }

        if let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let chunk = &buf[..pos];
            if !overflow && out.len() + chunk.len() <= max_bytes {
                out.extend_from_slice(chunk);
            } else {
                overflow = true;
            }
            reader.consume(pos + 1);
            if !overflow && out.last() == Some(&b'\r') {
                out.pop();
            }
            return Ok(Some(!overflow));
        } else {
            let len = buf.len();
            if !overflow && out.len() + len <= max_bytes {
                out.extend_from_slice(buf);
            } else {
                overflow = true;
            }
            reader.consume(len);
        }
    }
}

#[derive(Clone)]
struct ServerState {
    app_state: Arc<Mutex<AppState>>,
    sys_poller: Arc<Mutex<SysPoller>>,
    running_macros: Arc<Mutex<HashSet<String>>>,
    enigo: Option<Arc<tokio::sync::Mutex<enigo::Enigo>>>,
}

pub async fn run_server(state: Arc<Mutex<AppState>>, port: u16) {
    let sys_poller = Arc::new(Mutex::new(SysPoller::new()));
    let running_macros = Arc::new(Mutex::new(HashSet::new()));

    let mut tasks = JoinSet::new();

    // Weather task
    let weather_state = state.clone();
    tasks.spawn(async move {
        loop {
            if let Ok(res) = reqwest::get("https://wttr.in/?format=\"%t+%C\"").await {
                if let Ok(text) = res.text().await {
                    let text = text.trim().replace("\"", "").replace("°", "");
                    if let Ok(mut s) = weather_state.try_lock() {
                        s.weather_string = text;
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(600)).await;
        }
    });

    // LibreHardwareMonitor Web Server bridge task
    #[cfg(target_os = "windows")]
    {
        let lhm_state = state.clone();
        tasks.spawn(async move {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_millis(500))
                .build()
                .unwrap_or_default();

            static LHM_CONNECTED_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            static LHM_NO_CPU_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            static LHM_UNREACHABLE_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

            loop {
                let lhm_port = {
                    let s = lhm_state.lock().await;
                    if s.config.lhm_port == 0 { 8085 } else { s.config.lhm_port }
                };
                let url = format!("http://127.0.0.1:{}/data.json", lhm_port);
                let retry_delay = match client.get(&url).send().await {
                    Ok(resp) if resp.status().is_success() => {
                        let text = resp.text().await.unwrap_or_default();
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                            crate::win_hw::update_lhm_http_gpu_usage(crate::win_hw::parse_lhm_gpu_load(&json));
                            if let Some(temp) = crate::win_hw::parse_lhm_json(&json) {
                                crate::win_hw::update_lhm_http_cpu_temp(Some(temp));
                                if !LHM_CONNECTED_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                    tracing::info!(
                                        "LibreHardwareMonitor Web Server bridge connected at {} (CPU temp: {:.1} C)",
                                        url, temp
                                    );
                                }
                                Duration::from_millis(1500)
                            } else {
                                crate::win_hw::update_lhm_http_cpu_temp(None);
                                if !LHM_NO_CPU_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                    tracing::info!(
                                        "LibreHardwareMonitor Web Server connected at {}, but no CPU temperature sensor matched in JSON",
                                        url
                                    );
                                }
                                Duration::from_secs(5)
                            }
                        } else {
                            crate::win_hw::update_lhm_http_cpu_temp(None);
                            crate::win_hw::update_lhm_http_gpu_usage(None);
                            Duration::from_secs(5)
                        }
                    }
                    _ => {
                        crate::win_hw::update_lhm_http_cpu_temp(None);
                        crate::win_hw::update_lhm_http_gpu_usage(None);
                        if !LHM_UNREACHABLE_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                            tracing::info!(
                                "LibreHardwareMonitor Web Server bridge unreachable at {} (is Options -> Remote Web Server -> Run active in LibreHardwareMonitor?)",
                                url
                            );
                        }
                        Duration::from_secs(10)
                    }
                };
                tokio::time::sleep(retry_delay).await;
            }
        });
    }

    let enigo = match enigo::Enigo::new(&enigo::Settings::default()) {
        Ok(e) => {
            tracing::debug!("Input simulator (enigo) initialized successfully");
            Some(Arc::new(tokio::sync::Mutex::new(e)))
        }
        Err(e) => {
            tracing::warn!(
                "Could not initialize input simulator (enigo): {:?}. Key/text macros are disabled; telemetry, cmd/open macros, and virtual gamepad continue normally.",
                e
            );
            None
        }
    };

    let srv_state = ServerState {
        app_state: state,
        sys_poller,
        running_macros,
        enigo,
    };

    let poller_srv = srv_state.clone();
    tasks.spawn(async move {
        loop {
            let interval_ms = {
                let s = poller_srv.app_state.lock().await;
                s.config.update_interval_ms
            };
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
            
            let (weather, is_running, sort_by_ram, stream_port) = {
                let s = poller_srv.app_state.lock().await;
                (s.weather_string.clone(), s.is_server_running, s.config.sort_by_ram, s.active_stream_port)
            };
            
            if !is_running {
                break;
            }
            
            let data = {
                let mut poller = poller_srv.sys_poller.lock().await;
                poller.poll_data(weather, sort_by_ram, stream_port)
            };
            
            {
                let mut s = poller_srv.app_state.lock().await;
                s.latest_telemetry = Some(data);
            }
        }
    });

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = match TcpListener::bind(addr).await {
        Ok(l) => {
            tracing::info!("TCP Server listening on {}", addr);
            l
        }
        Err(e) => {
            tracing::error!("Failed to bind TCP Server on {}: {}", addr, e);
            return;
        }
    };

    loop {
        tokio::select! {
            accept_res = listener.accept() => {
                if let Ok((socket, peer_addr)) = accept_res {
                    let _ = socket.set_nodelay(true);
                    tracing::info!("3DS TCP connection established from {}", peer_addr);
                    let srv = srv_state.clone();
                    tasks.spawn(async move {
                        handle_connection(socket, peer_addr, srv).await;
                    });
                }
            }
            Some(_) = tasks.join_next() => {
                // Task finished, ignore. We just wait so dead connection tasks are cleaned up
            }
        }
    }
}

async fn handle_connection(socket: TcpStream, peer_addr: SocketAddr, srv: ServerState) {
    let diagnostics = {
        let s = srv.app_state.lock().await;
        s.diagnostics.clone()
    };
    diagnostics.client_connected(peer_addr.to_string());
    let _client_guard = ClientGuard {
        diagnostics: diagnostics.clone(),
    };

    let (reader, mut writer) = socket.into_split();
    let mut conn_tasks = JoinSet::new();

    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(10);
    
    let interval_ms = {
        let s = srv.app_state.lock().await;
        s.config.update_interval_ms
    };

    let srv_clone = srv.clone();
    conn_tasks.spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(interval_ms));
        loop {
            interval.tick().await;
            let (is_running, data_opt) = {
                let s = srv_clone.app_state.lock().await;
                (s.is_server_running, s.latest_telemetry.clone())
            };
            
            if !is_running {
                break;
            }
            
            if let Some(data) = data_opt {
                if let Ok(json) = serde_json::to_string(&data) {
                    let msg = format!("{}\n", json);
                    if tx.send(msg).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let srv_write = srv.clone();
    let write_diag = diagnostics.clone();
    conn_tasks.spawn(async move {
        let macros_json = {
            let s = srv_write.app_state.lock().await;
            serde_json::to_string(&s.macros).unwrap_or_else(|_| "[]".to_string())
        };
        let init_msg = format!("{{\"type\":\"macros\",\"data\":{}}}\n", macros_json);
        let _ = writer.write_all(init_msg.as_bytes()).await;

        while let Some(msg) = rx.recv().await {
            if writer.write_all(msg.as_bytes()).await.is_err() {
                break;
            }
            write_diag.record_telemetry_ok();
            if let Ok(mut s) = srv_write.app_state.try_lock() {
                s.last_ping = std::time::Instant::now();
            }
        }
    });

    let srv_read = srv.clone();
    let read_diag = diagnostics.clone();
    conn_tasks.spawn(async move {
        let mut buf_reader = BufReader::new(reader);
        let mut line = Vec::with_capacity(256);
        loop {
            match read_bounded_line(&mut buf_reader, &mut line, MAX_CLIENT_LINE_BYTES).await {
                Ok(None) => break,
                Ok(Some(false)) => {
                    tracing::warn!("[SysMon Server] Dropping oversized client message (> {} bytes)", MAX_CLIENT_LINE_BYTES);
                    continue;
                }
                Ok(Some(true)) => {
                    if line.is_empty() {
                        continue;
                    }
                    if let Ok(msg) = serde_json::from_slice::<ClientMessage>(&line) {
                        handle_message(&srv_read, &read_diag, msg).await;
                    } else {
                        tracing::debug!("[SysMon Server] Ignoring malformed client JSON line");
                    }
                }
                Err(_) => break,
            }
        }
    });

    while let Some(_) = conn_tasks.join_next().await {
        break; // Stop other tasks if any of them finish (e.g., read socket closes)
    }
    conn_tasks.abort_all();
}

async fn handle_message(srv: &ServerState, diag: &crate::DiagnosticsTracker, msg: ClientMessage) {
    let pin = {
        let s = srv.app_state.lock().await;
        s.config.pin.clone()
    };

    if !is_valid_pin(msg.pin.as_deref(), &pin) {
        tracing::warn!("[SysMon Server] Auth failed: invalid PIN received");
        return;
    }
    diag.record_client_msg();

    tracing::info!("[SysMon Server] Action received: '{}', btn: {:?}, pid: {:?}", msg.action, msg.btn, msg.pid);

    match msg.action.as_str() {
        "button" => {
            if let Some(btn) = msg.btn {
                let macro_opt = {
                    let s = srv.app_state.lock().await;
                    s.macros.iter().find(|m| m.button.as_deref() == Some(&btn)).cloned()
                };
                
                if let Some(mac) = macro_opt {
                    tracing::info!("[SysMon Server] Triggering macro '{}' ({}): {:?}", mac.label, mac.kind, mac.value);
                    let mut rm = srv.running_macros.lock().await;
                    if rm.insert(btn.clone()) {
                        let rm_clone = srv.running_macros.clone();
                        let enigo_clone = srv.enigo.clone();
                        tokio::spawn(async move {
                            trigger_macro(&mac, enigo_clone).await;
                            let mut rm = rm_clone.lock().await;
                            rm.remove(&btn);
                        });
                    }
                } else {
                    tracing::warn!("[SysMon Server] No macro found mapped to button '{}'", btn);
                }
            }
        },
        "media" => {
            if let Some(btn) = msg.btn {
                tracing::info!("[SysMon Server] Dispatching media command: '{}'", btn);
                crate::sys::media_command(&btn, srv.enigo.clone()).await;
            }
        },
        "kill" => {
            if let Some(pid) = msg.pid {
                tracing::info!("[SysMon Server] Killing process PID: {}", pid);
                kill_proc(pid);
            }
        },
        "notify" => {
            trigger_notify_event(msg.event.as_deref());
        }
        "set_level" => {
            if let (Some(target), Some(value)) = (msg.target.as_deref(), msg.value) {
                match target {
                    "volume" => set_volume_level(value),
                    "brightness" => set_brightness_level(value),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_is_valid_pin() {
        assert!(is_valid_pin(Some("1234"), "1234"));
        assert!(!is_valid_pin(Some("9999"), "1234"));
        assert!(!is_valid_pin(None, "1234"));
        assert!(!is_valid_pin(Some(""), "1234"));
    }

    #[tokio::test]
    async fn test_read_bounded_line_coalesced_and_crlf() {
        let raw = b"{\"action\":\"notify\",\"pin\":\"1234\"}\r\n{\"action\":\"button\",\"btn\":\"A\",\"pin\":\"1234\"}\n";
        let mut reader = BufReader::with_capacity(8, Cursor::new(&raw[..]));
        let mut line = Vec::new();

        assert_eq!(read_bounded_line(&mut reader, &mut line, 128).await.unwrap(), Some(true));
        let m1: ClientMessage = serde_json::from_slice(&line).unwrap();
        assert_eq!(m1.action, "notify");

        assert_eq!(read_bounded_line(&mut reader, &mut line, 128).await.unwrap(), Some(true));
        let m2: ClientMessage = serde_json::from_slice(&line).unwrap();
        assert_eq!(m2.action, "button");
        assert_eq!(m2.btn.as_deref(), Some("A"));

        assert_eq!(read_bounded_line(&mut reader, &mut line, 128).await.unwrap(), None);
    }

    #[tokio::test]
    async fn test_read_bounded_line_drops_oversized_and_recovers() {
        let mut raw = vec![b'x'; 64];
        raw.extend_from_slice(b"\n{\"action\":\"notify\",\"pin\":\"1234\"}\n");
        let mut reader = BufReader::new(Cursor::new(raw));
        let mut line = Vec::new();

        assert_eq!(read_bounded_line(&mut reader, &mut line, 32).await.unwrap(), Some(false));
        assert_eq!(read_bounded_line(&mut reader, &mut line, 64).await.unwrap(), Some(true));
        let msg: ClientMessage = serde_json::from_slice(&line).unwrap();
        assert_eq!(msg.action, "notify");
    }

    #[tokio::test]
    async fn test_read_bounded_line_final_without_newline() {
        let raw = b"{\"action\":\"notify\",\"pin\":\"1234\"}";
        let mut reader = BufReader::new(Cursor::new(&raw[..]));
        let mut line = Vec::new();

        assert_eq!(read_bounded_line(&mut reader, &mut line, 128).await.unwrap(), Some(true));
        let msg: ClientMessage = serde_json::from_slice(&line).unwrap();
        assert_eq!(msg.action, "notify");
        assert_eq!(read_bounded_line(&mut reader, &mut line, 128).await.unwrap(), None);
    }
}
