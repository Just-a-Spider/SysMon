use sysinfo::{Components, System};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub cpu_percent: f32,
}

#[derive(Serialize, Clone)]
pub struct TelemetryData {
    pub cpu_fan: i32,
    pub gpu_fan: i32,
    pub cpu_temp: f32,
    pub gpu_temp: f32,
    pub gpu_name: String,
    pub gpu_usage: Option<f32>,
    pub free_ram: f32,
    pub total_ram: f32,
    pub ram_percent: f32,
    pub cpu_usage: String,
    pub top_procs: Vec<ProcessInfo>,
    pub has_notification: bool,
    pub weather: String,
    pub now_playing: String,
    pub volume: u8,
    pub brightness: u8,
    pub stream_port: u16,
}

#[derive(Debug, PartialEq)]
pub struct DedicatedGpuData {
    pub name: String,
    pub temp: f32,
    pub usage: Option<f32>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct MacroDef {
    pub button: Option<String>,
    #[serde(alias = "kind", alias = "type", rename = "type")]
    pub kind: String,
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub icon: String,
}

pub struct SysPoller {
    sys: System,
    components: Components,
    #[allow(dead_code)]
    cpu_fan_path: Option<PathBuf>,
    #[allow(dead_code)]
    gpu_fan_path: Option<PathBuf>,
    #[allow(dead_code)]
    gpu_busy_path: Option<PathBuf>,
    #[allow(dead_code)]
    linux_gpu_names: HashMap<String, String>,
}

impl SysPoller {
    pub fn new() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();
        
        let components = Components::new_with_refreshed_list();
        
        #[allow(unused_mut)]
        let mut cpu_fan_path = None;
        #[allow(unused_mut)]
        let mut gpu_fan_path = None;
        #[allow(unused_mut)]
        let mut linux_gpu_names = HashMap::new();
        
        #[cfg(target_os = "linux")]
        if let Ok(entries) = std::fs::read_dir("/sys/class/hwmon/") {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Ok(name) = std::fs::read_to_string(path.join("name")) {
                    let name = name.trim().to_lowercase();
                    
                    if name == "amdgpu" || name == "nouveau" || name == "radeon" || name.contains("gpu") {
                        if let Some(p) = Self::find_first_file(&path, "fan", "_input") {
                            gpu_fan_path = Some(p);
                        }
                    }

                    if matches!(name.as_str(), "nouveau" | "amdgpu" | "radeon" | "xe" | "i915") {
                        if let Some(gpu_name) = probe_linux_hwmon_gpu_name(&path) {
                            linux_gpu_names.entry(name.clone()).or_insert(gpu_name);
                        }
                    }
                    
                    if name == "nct6775" || name == "it87" || name == "nct6798" || name.contains("asus") {
                        let fans = Self::find_all_files(&path, "fan", "_input");
                        if fans.len() > 0 {
                            cpu_fan_path = Some(fans[0].clone());
                        }
                        if fans.len() > 1 && gpu_fan_path.is_none() {
                            gpu_fan_path = Some(fans[1].clone());
                        }
                    }
                }
            }
        }

        #[cfg(target_os = "linux")]
        let gpu_busy_path = probe_linux_gpu_busy_path();
        #[cfg(not(target_os = "linux"))]
        let gpu_busy_path = None;

        crate::logging::log_system_diagnostics(&sys, &components);

        Self { 
            sys, 
            components, 
            cpu_fan_path, 
            gpu_fan_path,
            gpu_busy_path,
            linux_gpu_names,
        }
    }

    pub fn poll_data(&mut self, weather: String, sort_by_ram: bool, stream_port: u16) -> TelemetryData {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        self.components.refresh(true);

        let cpu_usage = self.sys.global_cpu_usage();
        let total_bytes = self.sys.total_memory();
        let available_bytes = self.sys.available_memory();
        let (free_ram, total_ram, ram_percent) = compute_ram_metrics(total_bytes, available_bytes);

        let total_mem = total_bytes as f32;
        let mut procs = Vec::new();
        for (pid, process) in self.sys.processes() {
            let cpu_val = if sort_by_ram {
                if total_mem > 0.0 { (process.memory() as f32 / total_mem) * 100.0 } else { 0.0 }
            } else {
                process.cpu_usage()
            };
            
            procs.push(ProcessInfo {
                pid: pid.as_u32(),
                name: process.name().to_string_lossy().to_string(),
                cpu_percent: cpu_val,
            });
        }
        procs.sort_by(|a, b| b.cpu_percent.partial_cmp(&a.cpu_percent).unwrap_or(std::cmp::Ordering::Equal));
        procs.truncate(5);

        let sensor_pairs: Vec<(&str, Option<f32>)> = self
            .components
            .list()
            .iter()
            .map(|c| (c.label(), c.temperature()))
            .collect();

        #[allow(unused_mut)]
        let mut cpu_temp = select_cpu_temp(&sensor_pairs);

        let amd_data = crate::amd_adl::get_amd_gpu_data();

        #[cfg(target_os = "windows")]
        if cpu_temp == 0.0 {
            // 1. Try LibreHardwareMonitor Web Server bridge FIRST (http://127.0.0.1:<lhm_port>/data.json)
            if let Some(lhm_temp) = crate::win_hw::get_lhm_http_cpu_temp() {
                cpu_temp = lhm_temp;
            }

            // 2. Try WMI bridge (LibreHardwareMonitor / OpenHardwareMonitor)
            if cpu_temp == 0.0 {
                if let Some(wmi_temp) = crate::win_hw::get_wmi_cpu_temp() {
                    cpu_temp = wmi_temp;
                }
            }

            // 3. Try AMD ADL PMLog sensor 32
            if cpu_temp == 0.0 {
                if let Some(amd_cpu) = amd_data.as_ref().and_then(|d| d.cpu_temp) {
                    cpu_temp = amd_cpu;
                }
            }

            // 4. Fall back to ACPI thermal zone only if all above returned nothing
            if cpu_temp == 0.0 {
                let mut best_tz = 0.0f32;
                for component in self.components.list() {
                    let label = component.label().to_lowercase();
                    if label.contains("thermalzone") {
                        let temp = component.temperature().unwrap_or(0.0);
                        if temp > 0.0 && temp < 115.0 {
                            best_tz = best_tz.max(temp);
                        }
                    }
                }
                if best_tz > 0.0 {
                    cpu_temp = best_tz;
                }
            }
        }

        #[allow(unused_mut)]
        let mut cpu_fan = 0;
        let mut gpu_fan = 0;

        let (gpu_name, gpu_temp, mut gpu_usage) = if let Some(d) = get_dedicated_gpu_data() {
            (d.name, d.temp, d.usage)
        } else if let Some(ref amd) = amd_data {
            if amd.fan_rpm > 0 {
                gpu_fan = amd.fan_rpm;
            }
            (amd.name.clone(), amd.temp, amd.usage)
        } else {
            let dxgi_name = crate::win_hw::get_dxgi_gpu_name();
            let (name, temp) = select_fallback_gpu(&sensor_pairs, dxgi_name.as_deref(), &self.linux_gpu_names);
            (name, temp, None)
        };

        #[cfg(target_os = "linux")]
        if gpu_usage.is_none() {
            if let Some(ref path) = self.gpu_busy_path {
                if let Ok(content) = std::fs::read_to_string(path) {
                    gpu_usage = parse_gpu_busy_percent(&content);
                }
            }
        }

        #[cfg(target_os = "windows")]
        if gpu_usage.is_none() {
            gpu_usage = crate::win_hw::get_lhm_http_gpu_usage();
        }
        
        #[cfg(target_os = "linux")]
        {
            if let Some(ref path) = self.cpu_fan_path {
                if let Ok(content) = std::fs::read_to_string(path) {
                    cpu_fan = content.trim().parse::<i32>().unwrap_or(0);
                }
            }
            if let Some(ref path) = self.gpu_fan_path {
                if let Ok(content) = std::fs::read_to_string(path) {
                    gpu_fan = content.trim().parse::<i32>().unwrap_or(0);
                }
            }
        }

        #[cfg(target_os = "linux")]
        let mut now_playing = "".to_string();
        #[cfg(target_os = "linux")]
        if let Ok(player_finder) = mpris::PlayerFinder::new() {
            if let Ok(player) = player_finder.find_active() {
                if let Ok(metadata) = player.get_metadata() {
                    let title = metadata.title().unwrap_or("Unknown");
                    let artist = metadata.artists().unwrap_or(Vec::new()).join(", ");
                    if artist.is_empty() {
                        now_playing = title.to_string();
                    } else {
                        now_playing = format!("{} - {}", title, artist);
                    }
                }
            }
        }
        #[cfg(target_os = "windows")]
        let now_playing = get_windows_now_playing();
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let now_playing = "".to_string();

        TelemetryData {
            cpu_fan,
            gpu_fan,
            cpu_temp,
            gpu_temp,
            gpu_name,
            gpu_usage,
            free_ram,
            total_ram,
            ram_percent,
            cpu_usage: format!("{:.1}", cpu_usage),
            top_procs: procs,
            has_notification: false,
            weather,
            now_playing,
            volume: get_volume_level(),
            brightness: get_brightness_level(),
            stream_port,
        }
    }

    #[allow(dead_code)]
    fn find_first_file(path: &Path, prefix: &str, suffix: &str) -> Option<PathBuf> {
        if let Ok(entries) = std::fs::read_dir(path) {
            for entry in entries.flatten() {
                let file_name = entry.file_name();
                let name = file_name.to_string_lossy();
                if name.starts_with(prefix) && name.ends_with(suffix) {
                    return Some(entry.path());
                }
            }
        }
        None
    }

    #[allow(dead_code)]
    fn find_all_files(path: &Path, prefix: &str, suffix: &str) -> Vec<PathBuf> {
        let mut vals = Vec::new();
        if let Ok(entries) = std::fs::read_dir(path) {
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                if name.starts_with(prefix) && name.ends_with(suffix) {
                    vals.push(p);
                }
            }
        }
        vals
    }
}

#[cfg(target_os = "linux")]
fn get_volume_level() -> u8 {
    if let Ok(output) = Command::new("wpctl").args(&["get-volume", "@DEFAULT_AUDIO_SINK@"]).output() {
        let s = String::from_utf8_lossy(&output.stdout);
        if let Some(vol) = s.split_whitespace().nth(1) {
            if let Ok(v) = vol.parse::<f32>() {
                return (v * 100.0) as u8;
            }
        }
    }
    if let Ok(output) = Command::new("amixer").args(&["sget", "Master"]).output() {
        let s = String::from_utf8_lossy(&output.stdout);
        if let Some(start) = s.find('[') {
            if let Some(end) = s[start..].find('%') {
                if let Ok(v) = s[start+1..start+end].parse::<u8>() {
                    return v;
                }
            }
        }
    }
    72
}

#[cfg(target_os = "windows")]
fn get_volume_level() -> u8 {
    use windows::Win32::System::Com::{CoInitializeEx, CoCreateInstance, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::Media::Audio::{MMDeviceEnumerator, IMMDeviceEnumerator, eRender, eConsole};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator = match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            Ok(e) => e,
            Err(_) => return 72,
        };
        let device = match enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
            Ok(d) => d,
            Err(_) => return 72,
        };
        let endpoint: IAudioEndpointVolume = match device.Activate(CLSCTX_ALL, None) {
            Ok(ep) => ep,
            Err(_) => return 72,
        };
        if let Ok(level) = endpoint.GetMasterVolumeLevelScalar() {
            return (level * 100.0).round() as u8;
        }
        72
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn get_volume_level() -> u8 {
    72
}

#[cfg(target_os = "linux")]
fn get_brightness_level() -> u8 {
    if let Ok(output) = Command::new("brightnessctl").arg("get").output() {
        let val_s = String::from_utf8_lossy(&output.stdout);
        if let Ok(val) = val_s.trim().parse::<f32>() {
            if let Ok(max_output) = Command::new("brightnessctl").arg("m").output() {
                let max_s = String::from_utf8_lossy(&max_output.stdout);
                if let Ok(max_val) = max_s.trim().parse::<f32>() {
                    if max_val > 0.0 {
                        return ((val / max_val) * 100.0) as u8;
                    }
                }
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/sys/class/backlight") {
        for entry in entries.flatten() {
            let path = entry.path();
            if let (Ok(val_str), Ok(max_str)) = (
                std::fs::read_to_string(path.join("brightness")),
                std::fs::read_to_string(path.join("max_brightness")),
            ) {
                if let (Ok(val), Ok(max)) = (val_str.trim().parse::<f32>(), max_str.trim().parse::<f32>()) {
                    if max > 0.0 {
                        return ((val / max) * 100.0) as u8;
                    }
                }
            }
        }
    }
    48
}

#[cfg(target_os = "windows")]
static WINDOWS_BRIGHTNESS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(50);

#[cfg(target_os = "windows")]
fn get_brightness_level() -> u8 {
    use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::Devices::Display::{GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, DestroyPhysicalMonitors, GetMonitorBrightness, PHYSICAL_MONITOR};

    unsafe {
        let hwnd = GetDesktopWindow();
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_ok() && count > 0 {
            let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
            if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_ok() {
                let mut min_b = 0u32;
                let mut cur_b = 0u32;
                let mut max_b = 0u32;
                let res = GetMonitorBrightness(monitors[0].hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b);
                let _ = DestroyPhysicalMonitors(&monitors);
                if res != 0 && max_b > min_b {
                    let pct = (((cur_b - min_b) as f32 / (max_b - min_b) as f32) * 100.0) as u8;
                    WINDOWS_BRIGHTNESS.store(pct, std::sync::atomic::Ordering::Relaxed);
                    return pct;
                }
            }
        }
    }
    WINDOWS_BRIGHTNESS.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn get_brightness_level() -> u8 {
    50
}

pub fn trigger_notify() {
    trigger_notify_event(None);
}

pub fn trigger_notify_event(event: Option<&str>) {
    let body = match event {
        Some("pomo_focus_done") => "Focus complete - take a break!",
        Some("pomo_short_break_done") => "Short break finished - back to focus.",
        Some("pomo_long_break_done") => "Long break finished - ready for a new cycle.",
        _ => "Time to stretch!",
    };
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("notify-send")
            .args(&["SysMon Pomodoro", body])
            .spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let msg = format!("msg * SysMon Pomodoro: {}", body);
        let _ = Command::new("cmd")
            .args(&["/C", &msg])
            .spawn();
    }
}

#[cfg(target_os = "windows")]
pub fn get_windows_now_playing() -> String {
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, BOOL};
    use std::sync::Mutex;

    static FOUND_TITLE: Mutex<String> = Mutex::new(String::new());

    unsafe extern "system" fn enum_proc(hwnd: HWND, _: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                let mut buf = [0u16; 512];
                let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), 512);
                if len > 0 {
                    let title = String::from_utf16_lossy(&buf[..len as usize]);
                    let title_low = title.to_lowercase();
                    if title_low.contains(" - youtube") 
                        || title_low.contains("spotify") 
                        || title_low.contains("vlc media player")
                        || title_low.contains(" - soundcloud") {
                        if let Ok(mut lock) = FOUND_TITLE.lock() {
                            let cleaned = title
                                .replace(" - YouTube - Microsoft​ Edge", "")
                                .replace(" - YouTube - Microsoft Edge", "")
                                .replace(" - YouTube - Google Chrome", "")
                                .replace(" - YouTube - Mozilla Firefox", "")
                                .replace(" - VLC media player", "");
                            *lock = cleaned;
                        }
                        return 0; // stop enumerating
                    }
                }
            }
        }
        1
    }

    if let Ok(mut lock) = FOUND_TITLE.lock() {
        *lock = String::new();
    }
    unsafe { EnumWindows(Some(enum_proc), 0); }
    FOUND_TITLE.lock().map(|s| s.clone()).unwrap_or_default()
}

pub fn compute_ram_metrics(total_bytes: u64, available_bytes: u64) -> (f32, f32, f32) {
    let free_gb = available_bytes as f32 / 1_000_000_000.0;
    let total_gb = total_bytes as f32 / 1_000_000_000.0;
    let used_pct = if total_bytes == 0 {
        0.0
    } else {
        let used = total_bytes.saturating_sub(available_bytes);
        ((used as f32 / total_bytes as f32) * 100.0).clamp(0.0, 100.0)
    };
    (free_gb, total_gb, used_pct)
}

pub fn parse_gpu_busy_percent(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("[n/a]") || trimmed.eq_ignore_ascii_case("n/a") {
        return None;
    }
    trimmed.parse::<f32>().ok().map(|v| v.clamp(0.0, 100.0))
}

#[cfg(target_os = "linux")]
fn probe_linux_gpu_busy_path() -> Option<PathBuf> {
    let drm = std::fs::read_dir("/sys/class/drm").ok()?;
    let mut paths: Vec<PathBuf> = drm
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("card") && !n.contains('-'))
        })
        .collect();
    paths.sort();

    for card in paths {
        let busy = card.join("device").join("gpu_busy_percent");
        if busy.exists() && std::fs::read_to_string(&busy).is_ok() {
            return Some(busy);
        }
    }
    None
}

pub fn parse_nvidia_smi_line(line: &str) -> Option<DedicatedGpuData> {
    let parts: Vec<&str> = line.split(',').collect();
    if parts.len() < 2 {
        return None;
    }
    let name = parts[0]
        .trim()
        .replace("NVIDIA GeForce ", "")
        .replace("GeForce ", "")
        .replace("with Max-Q Design", "Max-Q")
        .replace("Laptop GPU", "")
        .trim()
        .to_string();
    let temp = parts[1].trim().parse::<f32>().ok()?;
    let usage = parts.get(2).and_then(|u| parse_gpu_busy_percent(u));
    Some(DedicatedGpuData { name, temp, usage })
}

pub fn get_dedicated_gpu_data() -> Option<DedicatedGpuData> {
    if let Ok(output) = Command::new("nvidia-smi")
        .args(&["--query-gpu=name,temperature.gpu,utilization.gpu", "--format=csv,noheader,nounits"])
        .output()
    {
        if output.status.success() {
            let s = String::from_utf8_lossy(&output.stdout);
            if let Some(line) = s.lines().next() {
                return parse_nvidia_smi_line(line);
            }
        }
    }
    None
}

pub fn kill_proc(pid: u32) {
    let mut sys = System::new();
    let p_id = sysinfo::Pid::from_u32(pid);
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[p_id]), true);
    if let Some(p) = sys.process(p_id) {
        p.kill();
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill").args(&["/F", "/PID", &pid.to_string()]).spawn();
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill").arg("-9").arg(pid.to_string()).spawn();
    }
}

fn clamp_percent(value: u8) -> u8 {
    value.min(100)
}

#[cfg(target_os = "linux")]
fn run_first_available(commands: &[(&str, Vec<String>)]) {
    for (program, args) in commands {
        if Command::new(program).args(args).spawn().is_ok() {
            return;
        }
    }
}

#[cfg(target_os = "linux")]
pub fn set_volume_level(level: u8) {
    let level = clamp_percent(level);
    let level_str = format!("{}%", level);
    run_first_available(&[
        ("wpctl", vec!["set-volume".into(), "@DEFAULT_AUDIO_SINK@".into(), level_str.clone()]),
        ("pactl", vec!["set-sink-volume".into(), "@DEFAULT_SINK@".into(), level_str.clone()]),
        ("amixer", vec!["-D".into(), "pulse".into(), "sset".into(), "Master".into(), level_str]),
    ]);
}

#[cfg(target_os = "windows")]
pub fn set_volume_level(level: u8) {
    let scalar = (clamp_percent(level) as f32 / 100.0).clamp(0.0, 1.0);
    use windows::Win32::System::Com::{CoInitializeEx, CoCreateInstance, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::Media::Audio::{MMDeviceEnumerator, IMMDeviceEnumerator, eRender, eConsole};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let enumerator: IMMDeviceEnumerator = match CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            Ok(e) => e,
            Err(_) => return,
        };
        let device = match enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
            Ok(d) => d,
            Err(_) => return,
        };
        let endpoint: IAudioEndpointVolume = match device.Activate(CLSCTX_ALL, None) {
            Ok(ep) => ep,
            Err(_) => return,
        };
        let _ = endpoint.SetMasterVolumeLevelScalar(scalar, std::ptr::null());
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn set_volume_level(_level: u8) {}

#[cfg(target_os = "linux")]
pub fn set_brightness_level(level: u8) {
    let level = clamp_percent(level);
    let level_str = format!("{}%", level);
    
    if Command::new("brightnessctl").args(&["set", &level_str]).spawn().is_ok() { return; }
    if Command::new("xbacklight").args(&["-set", &level_str]).spawn().is_ok() { return; }
    
    if let Ok(entries) = std::fs::read_dir("/sys/class/backlight") {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if let Ok(max_str) = std::fs::read_to_string(path.join("max_brightness")) {
                if let Ok(max) = max_str.trim().parse::<f32>() {
                    let target_val = ((level as f32 / 100.0) * max) as u32;
                    let _ = Command::new("busctl")
                        .args(&[
                            "call", "org.freedesktop.login1",
                            "/org/freedesktop/login1/session/auto",
                            "org.freedesktop.login1.Session",
                            "SetBrightness", "ssu", "backlight", &name,
                            &target_val.to_string()
                        ])
                        .spawn();
                    return;
                }
            }
        }
    }
}

#[cfg(target_os = "windows")]
pub fn set_brightness_level(level: u8) {
    let level = clamp_percent(level);
    WINDOWS_BRIGHTNESS.store(level, std::sync::atomic::Ordering::Relaxed);

    use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::Devices::Display::{GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, DestroyPhysicalMonitors, SetMonitorBrightness, PHYSICAL_MONITOR};

    let mut handled_via_dxva2 = false;
    unsafe {
        let hwnd = GetDesktopWindow();
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_ok() && count > 0 {
            let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
            if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_ok() {
                for m in &monitors {
                    if SetMonitorBrightness(m.hPhysicalMonitor, level as u32) != 0 {
                        handled_via_dxva2 = true;
                    }
                }
                let _ = DestroyPhysicalMonitors(&monitors);
            }
        }
    }

    if !handled_via_dxva2 {
        // Fallback for laptop internal displays via WMI PowerShell
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let script = format!(
            "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods).WmiSetBrightness(1, {})",
            level
        );
        let _ = Command::new("powershell")
            .args(&["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn set_brightness_level(_level: u8) {}

use enigo::{Enigo, Keyboard, Key, Direction};
use std::sync::Arc;

fn parse_key(k: &str) -> Option<Key> {
    match k.to_lowercase().as_str() {
        "return" | "enter" => Some(Key::Return),
        "escape" | "esc" => Some(Key::Escape),
        "space" => Some(Key::Space),
        "backspace" => Some(Key::Backspace),
        "up" => Some(Key::UpArrow),
        "down" => Some(Key::DownArrow),
        "left" => Some(Key::LeftArrow),
        "right" => Some(Key::RightArrow),
        "tab" => Some(Key::Tab),
        "f1" => Some(Key::F1),
        "f2" => Some(Key::F2),
        "f3" => Some(Key::F3),
        "f4" => Some(Key::F4),
        "f5" => Some(Key::F5),
        "f6" => Some(Key::F6),
        "f7" => Some(Key::F7),
        "f8" => Some(Key::F8),
        "f9" => Some(Key::F9),
        "f10" => Some(Key::F10),
        "f11" => Some(Key::F11),
        "f12" => Some(Key::F12),
        _ => {
            if k.len() == 1 {
                Some(Key::Unicode(k.chars().next().unwrap()))
            } else {
                None
            }
        }
    }
}

fn press_key_combo(combo: &str, enigo: &mut Enigo) {
    let parts: Vec<&str> = combo.split('+').collect();
    let mut held = Vec::new();
    
    for (i, p) in parts.iter().enumerate() {
        let p = p.trim();
        let key = match p.to_lowercase().as_str() {
            "ctrl" | "control" => Some(Key::Control),
            "alt" => Some(Key::Option), // Option acts as Alt across platforms
            "shift" => Some(Key::Shift),
            "super" | "meta" | "windows" => Some(Key::Meta),
            _ => parse_key(p),
        };
        
        if let Some(k) = key {
            if i == parts.len() - 1 {
                let _ = enigo.key(k, Direction::Click);
            } else {
                let _ = enigo.key(k, Direction::Press);
                held.push(k);
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
    
    for k in held.into_iter().rev() {
        let _ = enigo.key(k, Direction::Release);
    }
}

pub async fn trigger_macro(mac: &MacroDef, enigo: Option<Arc<tokio::sync::Mutex<Enigo>>>) {
    match mac.kind.as_str() {
        "cmd" => {
            #[cfg(unix)]
            {
                let _ = Command::new("sh").arg("-c").arg(&mac.value).spawn();
            }
            #[cfg(windows)]
            {
                let _ = Command::new("cmd.exe").args(&["/C", &mac.value]).spawn();
            }
        }
        "keys" => {
            if let Some(enigo) = enigo {
                let mut e = enigo.lock().await;
                press_key_combo(&mac.value, &mut e);
            } else {
                tracing::warn!(
                    "[SysMon Server] Skipping 'keys' macro '{}': input simulator unavailable in current session",
                    mac.label
                );
            }
        }
        "open" => {
            let _ = open::that(&mac.value);
        }
        "text" | "chat" => {
            if let Some(enigo) = enigo {
                let mut e = enigo.lock().await;
                let _ = e.text(&mac.value);
                let _ = e.key(Key::Return, Direction::Click);
            } else {
                tracing::warn!(
                    "[SysMon Server] Skipping '{}' macro '{}': input simulator unavailable in current session",
                    mac.kind,
                    mac.label
                );
            }
        }
        _ => {}
    }
}

pub async fn media_command(btn: &str, _enigo: Option<Arc<tokio::sync::Mutex<Enigo>>>) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(player_finder) = mpris::PlayerFinder::new() {
            if let Ok(player) = player_finder.find_active() {
                match btn {
                    "playpause" => { let _ = player.play_pause(); },
                    "play" => { let _ = player.play(); },
                    "pause" => { let _ = player.pause(); },
                    "next" => { let _ = player.next(); },
                    "prev" => { let _ = player.previous(); },
                    _ => {}
                }
                return;
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        if let Some(enigo_arc) = _enigo {
            let mut e = enigo_arc.lock().await;
            let key = match btn {
                "playpause" | "play" | "pause" => Some(Key::MediaPlayPause),
                "next" => Some(Key::MediaNextTrack),
                "prev" => Some(Key::MediaPrevTrack),
                _ => None,
            };
            if let Some(k) = key {
                let _ = e.key(k, Direction::Press);
                tokio::time::sleep(tokio::time::Duration::from_millis(40)).await;
                let _ = e.key(k, Direction::Release);
            }
        }
    }
}

#[allow(dead_code)]
fn parse_pci_slot_from_uevent(content: &str) -> Option<String> {
    for line in content.lines() {
        if let Some(slot) = line.strip_prefix("PCI_SLOT_NAME=") {
            let trimmed = slot.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

#[allow(dead_code)]
fn clean_gpu_display_name(raw: &str) -> String {
    let bracket_part = raw
        .find('[')
        .and_then(|start| raw[start + 1..].find(']').map(|end| &raw[start + 1..start + 1 + end]))
        .unwrap_or(raw);

    let mut s = bracket_part
        .replace("NVIDIA Corporation ", "")
        .replace("NVIDIA GeForce ", "")
        .replace("GeForce ", "")
        .replace("AMD Radeon ", "Radeon ")
        .replace("Advanced Micro Devices ", "")
        .replace("with Max-Q Design", "Max-Q")
        .replace("Mobile / Max-Q", "Max-Q")
        .replace("Laptop GPU", "");

    if let Some((first, _)) = s.split_once(" / ") {
        s = first.to_string();
    }

    let collapsed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    trimmed.chars().take(28).collect()
}

#[allow(dead_code)]
fn parse_lspci_mm_gpu_name(line: &str) -> Option<String> {
    let mut quoted = Vec::new();
    let mut in_quotes = false;
    let mut cur = String::new();

    for ch in line.chars() {
        if ch == '"' {
            if in_quotes {
                quoted.push(std::mem::take(&mut cur));
                in_quotes = false;
            } else {
                in_quotes = true;
            }
        } else if in_quotes {
            cur.push(ch);
        }
    }

    let device = quoted.get(2)?;
    let cleaned = clean_gpu_display_name(device);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

#[cfg(target_os = "linux")]
fn probe_linux_hwmon_gpu_name(hwmon_path: &Path) -> Option<String> {
    let uevent = std::fs::read_to_string(hwmon_path.join("device").join("uevent")).ok()?;
    let slot = parse_pci_slot_from_uevent(&uevent)?;
    let out = Command::new("lspci").args(["-mm", "-s", &slot]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let first_line = stdout.lines().next()?;
    parse_lspci_mm_gpu_name(first_line)
}

fn select_cpu_temp(sensors: &[(&str, Option<f32>)]) -> f32 {
    for (raw_label, temp_opt) in sensors {
        let label = raw_label.to_lowercase();
        if label.contains("tctl") || label.contains("tdie") || label.contains("package") || label.contains("cpu package") {
            if let Some(t) = temp_opt {
                if *t > 0.0 {
                    return *t;
                }
            }
        }
    }

    for (raw_label, temp_opt) in sensors {
        let label = raw_label.to_lowercase();
        if label.contains("cpu") || label.contains("core") {
            if let Some(t) = temp_opt {
                if *t > 0.0 {
                    return *t;
                }
            }
        }
    }

    0.0
}

fn classify_gpu_sensor(label: &str) -> Option<(&'static str, &'static str)> {
    if label.contains("nouveau") {
        Some(("nouveau", "NVIDIA"))
    } else if label.contains("radeon") {
        Some(("radeon", "Radeon"))
    } else if label.contains("amdgpu") || label.contains("amd") || label.contains("edge") || label.contains("junction") {
        Some(("amdgpu", "Radeon"))
    } else if label.contains("intel") || label.contains("i915") || label.contains("xe") {
        Some(("i915", "Intel"))
    } else if label.contains("gpu") {
        Some(("gpu", "GPU"))
    } else {
        None
    }
}

fn select_fallback_gpu(
    sensors: &[(&str, Option<f32>)],
    dxgi_name: Option<&str>,
    linux_gpu_names: &HashMap<String, String>,
) -> (String, f32) {
    let mut fallback_temp = 0.0f32;
    let mut matched_driver: Option<&'static str> = None;
    let mut inferred_name: Option<&'static str> = None;

    for (raw_label, temp_opt) in sensors {
        let label = raw_label.to_lowercase();
        let Some((driver_key, vendor_name)) = classify_gpu_sensor(&label) else {
            continue;
        };

        if matched_driver.is_none() {
            matched_driver = Some(driver_key);
            inferred_name = Some(vendor_name);
        }

        if fallback_temp == 0.0 {
            if let Some(t) = temp_opt {
                if *t > 0.0 && *t < 150.0 {
                    fallback_temp = *t;
                    matched_driver = Some(driver_key);
                    inferred_name = Some(vendor_name);
                }
            }
        }
    }

    let gpu_name = if let Some(name) = dxgi_name.filter(|n| !n.is_empty()) {
        name.to_string()
    } else if let Some(name) = matched_driver.and_then(|drv| linux_gpu_names.get(drv)) {
        name.clone()
    } else if let Some(name) = ["nouveau", "amdgpu", "radeon", "xe", "i915"]
        .iter()
        .find_map(|drv| linux_gpu_names.get(*drv))
    {
        name.clone()
    } else if let Some(name) = inferred_name {
        name.to_string()
    } else {
        "GPU".to_string()
    };

    (gpu_name, fallback_temp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_select_cpu_temp_prefers_package_over_core() {
        let sensors = [
            ("nouveau temp1", None),
            ("asus temp1", Some(36.05)),
            ("acpitz temp1", Some(36.0)),
            ("coretemp Core 0", Some(37.0)),
            ("coretemp Package id 0", Some(38.0)),
            ("coretemp Core 1", Some(34.0)),
            ("pch_haswell temp1", Some(32.5)),
        ];
        assert_eq!(select_cpu_temp(&sensors), 38.0);
    }

    #[test]
    fn test_select_cpu_temp_ryzen_tctl() {
        let sensors = [
            ("amdgpu edge", Some(50.0)),
            ("k10temp Tctl", Some(67.625)),
        ];
        assert_eq!(select_cpu_temp(&sensors), 67.625);
    }

    #[test]
    fn test_select_cpu_temp_core_fallback() {
        let sensors = [
            ("coretemp Core 0", Some(42.0)),
            ("coretemp Core 1", Some(41.0)),
        ];
        assert_eq!(select_cpu_temp(&sensors), 42.0);
    }

    #[test]
    fn test_select_fallback_gpu_nouveau_active() {
        let sensors = [("nouveau temp1", Some(54.5))];
        let mut names = HashMap::new();
        names.insert("nouveau".to_string(), "840M".to_string());
        assert_eq!(
            select_fallback_gpu(&sensors, None, &names),
            ("840M".to_string(), 54.5)
        );
    }

    #[test]
    fn test_select_fallback_gpu_nouveau_suspended_pm() {
        let sensors = [("nouveau temp1", None)];
        let mut names = HashMap::new();
        names.insert("nouveau".to_string(), "840M".to_string());
        assert_eq!(
            select_fallback_gpu(&sensors, None, &names),
            ("840M".to_string(), 0.0)
        );

        let empty_names = HashMap::new();
        assert_eq!(
            select_fallback_gpu(&sensors, None, &empty_names),
            ("NVIDIA".to_string(), 0.0)
        );
    }

    #[test]
    fn test_select_fallback_gpu_amdgpu_edge() {
        let sensors = [("amdgpu edge", Some(61.0))];
        let empty_names = HashMap::new();
        assert_eq!(
            select_fallback_gpu(&sensors, None, &empty_names),
            ("Radeon".to_string(), 61.0)
        );
    }

    #[test]
    fn test_parse_pci_slot_from_uevent() {
        let uevent = "DRIVER=nouveau\nPCI_CLASS=30200\nPCI_SLOT_NAME=0000:01:00.0\n";
        assert_eq!(
            parse_pci_slot_from_uevent(uevent),
            Some("0000:01:00.0".to_string())
        );
        assert_eq!(parse_pci_slot_from_uevent("DRIVER=asus\n"), None);
    }

    #[test]
    fn test_parse_lspci_mm_gpu_name() {
        let gtx = r#"01:00.0 "3D controller" "NVIDIA Corporation" "TU117M [GeForce GTX 1650 Mobile / Max-Q]" -ra1 -p00 "ASUSTeK Computer Inc." "Device 149c""#;
        assert_eq!(parse_lspci_mm_gpu_name(gtx), Some("GTX 1650 Max-Q".to_string()));

        let gf840 = r#"01:00.0 "3D controller" "NVIDIA Corporation" "GM108M [GeForce 840M]" -ra2 -p00 "ASUSTeK Computer Inc." "Device 1234""#;
        assert_eq!(parse_lspci_mm_gpu_name(gf840), Some("840M".to_string()));

        let vega = r#"08:00.0 "VGA compatible controller" "Advanced Micro Devices, Inc. [AMD/ATI]" "Cezanne [Radeon Vega Series / Radeon Vega Mobile Series]" -rc4 -p00 "ASUSTeK Computer Inc." "Device 149c""#;
        assert_eq!(
            parse_lspci_mm_gpu_name(vega),
            Some("Radeon Vega Series".to_string())
        );
    }

    #[test]
    fn test_parse_nvidia_smi_line() {
        assert_eq!(
            parse_nvidia_smi_line("NVIDIA GeForce RTX 4070 Laptop GPU, 61, 47"),
            Some(DedicatedGpuData {
                name: "RTX 4070".to_string(),
                temp: 61.0,
                usage: Some(47.0),
            })
        );
        assert_eq!(
            parse_nvidia_smi_line("NVIDIA GeForce GTX 1650 with Max-Q Design, 54, [N/A]"),
            Some(DedicatedGpuData {
                name: "GTX 1650 Max-Q".to_string(),
                temp: 54.0,
                usage: None,
            })
        );
        assert_eq!(
            parse_nvidia_smi_line("GeForce RTX 3060, 50"),
            Some(DedicatedGpuData {
                name: "RTX 3060".to_string(),
                temp: 50.0,
                usage: None,
            })
        );
        assert_eq!(parse_nvidia_smi_line("bad line"), None);
    }

    #[test]
    fn test_parse_gpu_busy_percent() {
        assert_eq!(parse_gpu_busy_percent("42\n"), Some(42.0));
        assert_eq!(parse_gpu_busy_percent("150"), Some(100.0));
        assert_eq!(parse_gpu_busy_percent("-5"), Some(0.0));
        assert_eq!(parse_gpu_busy_percent(" [N/A] "), None);
        assert_eq!(parse_gpu_busy_percent(""), None);
    }

    #[test]
    fn test_compute_ram_metrics() {
        let (free, total, pct) = compute_ram_metrics(16_000_000_000, 6_000_000_000);
        assert!((free - 6.0).abs() < 0.01);
        assert!((total - 16.0).abs() < 0.01);
        assert!((pct - 62.5).abs() < 0.01);

        assert_eq!(compute_ram_metrics(0, 0), (0.0, 0.0, 0.0));
        let (_, _, clamped) = compute_ram_metrics(8_000_000_000, 10_000_000_000);
        assert_eq!(clamped, 0.0);
    }
}

