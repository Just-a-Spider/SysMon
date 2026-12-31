# SysMon

<p align="center">
  <img src="assets/github_banner_dark.png" alt="SysMon — Hardware Telemetry & 3DS Macro Deck" width="100%" />
</p>

<p align="center">
  <a href="https://db.universal-team.net/3ds/sysmon"><img src="https://img.shields.io/badge/Universal--DB-SysMon-blue" alt="Universal-DB" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-yellow.svg" alt="License: MIT" /></a>
  <a href="https://github.com/devkitPro/libctru"><img src="https://img.shields.io/badge/Platform-Nintendo%203DS-red" alt="Platform: 3DS" /></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/Server-Rust%202024-orange" alt="Backend: Rust" /></a>
  <a href="https://github.com/sponsors/Just-a-Spider"><img src="https://img.shields.io/badge/Sponsor-GitHub%20Sponsors-ea4aaa?logo=githubsponsors&logoColor=white" alt="Sponsor" /></a>
  <a href="https://ko-fi.com/justaspider"><img src="https://img.shields.io/badge/Ko--fi-Support-FF5E5B?logo=ko-fi&logoColor=white" alt="Ko-fi" /></a>
</p>

SysMon turns your Nintendo 3DS into a secondary PC telemetry monitor, wireless macro pad, and virtual gamepad controller. Built in Rust and C.

The project connects your PC (Linux or Windows) and Nintendo 3DS over Wi-Fi, displaying real-time hardware metrics on the top screen while providing interactive tools and touch controls on the bottom screen.

<p align="center">
  <img src="assets/screenshots/sysmon_dual_hud.png" alt="SysMon Dual Screen Interface" width="450" />
</p>

---

## Installation via Universal-Updater (3DS)

SysMon is officially indexed in **[Universal-DB](https://db.universal-team.net/3ds/sysmon)**!

1. Open **[Universal-Updater](https://universal-team.net/projects/universal-updater)** on your Nintendo 3DS.
2. Search for **`SysMon`**.
3. Select and install the `.cia` (installed directly to HOME Menu) or `.3dsx` (for Homebrew Launcher).

*Alternatively, download pre-built binaries from GitHub Releases or compile from source.*

---

## How It Works

SysMon consists of three core components:
- **`sysmon-server`**: A lightweight Rust daemon that lives in your Linux or Windows system tray. It gathers hardware statistics (CPU, GPU, RAM, sensors), dispatches macro commands, manages the virtual gamepad (via Linux kernel `/dev/uinput` or Windows ViGEmBus), and communicates with the 3DS.
- **`sysmon-web`**: An embedded web dashboard served by the background daemon for configuring ports, PINs, RAM sorting, and macros locally, or viewing live telemetry on mobile devices.
- **`sysmon-3ds`**: A native Nintendo 3DS homebrew application written in C using `citro2d` / `citro3d` with sound effects and custom theme support.

---

## Features

### Top Screen: Live Telemetry HUD

<p align="center">
  <img src="assets/screenshots/telemetry_top.png" alt="SysMon Top Screen Telemetry HUD" width="460" />
</p>

The top screen presents an overview of host PC hardware status organized into four HUD panels and a status footer:

| Panel | Metric Displayed | Visual Bar / Gauge | Details & Behavior |
|---|---|---|---|
| **Top-Left (CPU)** | CPU Utilization (`%`) | **20-segment bar** | Real-time processor load across all CPU cores (`0%` to `100%`). |
| **Top-Left (CPU)** | CPU Temp (`°C`) & Fan (`RPM`) | **20-segment thermal bar** | Core package temperature and active fan speed. Color transitions: **Normal** (<60°C), **Warm** (60–80°C), **Danger** (>80°C). |
| **Top-Right (GPU)** | GPU Model Name | Header text | Detects active dedicated GPU (NVIDIA, AMD Radeon, or Intel Arc). |
| **Top-Right (GPU)** | GPU Usage (`%`), Temp (`°C`) & Fan (`RPM`) | **Usage + thermal bars** | Live GPU utilization (`N/A` if unsupported by driver) over the 20-segment thermal bar and fan RPM readout. |
| **Top-Right (RAM)** | Memory Usage (`%` & Free GB) | Numeric readout | Shows percentage of RAM used and available physical RAM on the host. |
| **Bottom-Left** | Thermal History Graph | **2-line real-time chart** | Displays temperature trends over the last 10 polling intervals using the active theme's primary (CPU) and secondary (GPU) accents. |
| **Bottom-Right** | Digital Clock & Weather | Digital clock + wrapped text | Synchronized local time (`HH:MM`) and live weather condition/temperature fetched from wttr.in (wrapped across two lines). |
| **Footer (Left)** | Connection State | Status text indicator | `TCP: CONNECTED`, `TCP: CONNECTING`, or `TCP: ERROR`, plus `(PAUSED)` / `(DESK)` indicators. Tap `SELECT` to pause/resume or reconnect; hold `SELECT` for Desk Mode. |
| **Footer (Right)** | 3DS Battery & Power | Battery percentage text | 3DS battery gauge (`BAT 20%`–`BAT 100%`) or active charging status (`CHG`). |

---

### Bottom Screen: Interactive Touch Tabs

<p align="center">
  <img src="assets/screenshots/macro_bot.png" alt="SysMon Macro Pad Tab" width="280" />
  &nbsp;&nbsp;&nbsp;&nbsp;
  <img src="assets/screenshots/sysmon_dual_ctrl.png" alt="SysMon Gamepad Controller" width="280" />
</p>

1. **`POMO` (Pomodoro Timer)**: Focus -> Short Break (5m) -> Long Break (15m) cycles with a 4-cycle indicator, progress bar, synthesized completion chimes (rising 3-note for focus, descending 2-note for break), and desktop notification sync (`A`: Start/Pause, `Y`: Reset phase, `B`: Skip phase, `X`: Mute toggle, `L`/`R`: Preset, `D-UP`/`D-DOWN`: Custom +/-5m).
2. **`LEVEL` (Audio & Brightness Sliders)**: Real-time PC master volume and visual audio meter, plus display brightness controls.
3. **`KILL` (Process Manager)**: Live process list showing the heaviest CPU/RAM consumers. Tap any process and confirm with `A` to terminate it (`SIGKILL`).
4. **`MACRO` (Macro Pad)**: Touch macro pad (`T1`–`T8`) to trigger shell commands, key combos, URLs, or text inputs defined in Web Config.
5. **`MEDIA` (Media Controls)**: Native MPRIS (Linux) and window-title media player integration (Spotify, YouTube, VLC) with Play/Pause, Next, Previous, and volume adjustments.
6. **`CTRL` (Virtual Gamepad)**: Turns your 3DS into a low-latency PC game controller via Linux `/dev/uinput` or Windows ViGEmBus (Circle Pad, D-Pad, ABXY, L/R, ZL/ZR). Includes a Desk Mode screen-off toggle (`BOT OFF` / `BOTH OFF`). Emergency exit: hold **`L + R + SELECT`** for 1 second.
7. **`SET` (Settings & Profiles)**:
   - **Themes**: Switch between built-in color schemes (Cyberpunk Amber, Matrix Green, Midnight Blue, Solarized, Monochrome) or create/edit custom palettes with live swatch previews.
   - **Servers**: Multi-server profile manager to configure and switch between multiple host PCs directly on the 3DS.
8. **`CAM` (Screen Streaming - *Optional / Experimental*)**: Mirrors your PC monitor to the 3DS top screen using PipeWire / Wayland portal or X11 capture with delta compression.
   > **Note:** Created purely as an experiment; tested on an Old 3DS with awful results due to hardware/Wi-Fi bottlenecks. Not recommended.

---

## Hardware Telemetry & Architecture

SysMon follows a **driverless architecture** for host security and stability (no unsigned kernel drivers or Ring-0 kernel modules):

### Linux
- **CPU & Motherboard**: Queried directly through `/sys/class/hwmon` and standard kernel interfaces.
- **GPU**: Native NVIDIA (`nvidia-smi`), AMD Radeon (`hwmon` / `drm`), and Intel Arc metrics.
- **Virtual Gamepad**: Handled via native kernel `/dev/uinput`.

### Windows
- **GPU Telemetry**:
  - **NVIDIA**: Automatic `nvidia-smi` query (temperature, fan RPM, GPU model name).
  - **AMD Radeon**: Native AMD Display Library (ADL) integration supporting Overdrive 5/6 and modern Performance Monitoring Logging (PMLog) for RDNA 1, 2, and 3 architectures (e.g. RX 6000 and RX 7000 series).
  - **Intel Arc / DXGI**: Primary display adapter detection via DXGI.
- **CPU Telemetry (Non-Invasive)**:
  - Windows does not expose direct desktop CPU temperatures to user-space without kernel drivers, and many desktop motherboard BIOSes do not expose ACPI ThermalZone entries.
  - To remain non-invasive and driverless, SysMon integrates with **LibreHardwareMonitor**:
    1. Run [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) as Administrator.
    2. Enable **Options -> Remote Web Server -> Run** (port `8085` by default).
    3. SysMon connects to `http://127.0.0.1:8085/data.json` and extracts scored CPU package/core temperatures automatically (supports both Celsius and Fahrenheit).
    4. The bridge port can be customized in SysMon Web Config (`http://127.0.0.1:7342/config`).
  - If no thermal sensor is detected, the HUD displays `N/A` instead of a misleading zero.
- **Virtual Gamepad**: Low-latency Xbox 360 controller emulation via [ViGEmBus](https://github.com/nefarius/ViGEmBus).

---

## Network & Firewall Configuration

SysMon uses the following ports:

| Port | Protocol | Purpose | Default / Optional |
|---|---|---|---|
| **`7341`** | TCP | 3DS Telemetry & Remote Commands | **Required** |
| **`7342`** | TCP / HTTP | Web Config (`/config`) & Mobile Telemetry (`/`) | **Required** |
| **`7339`** | UDP | Virtual Gamepad Input & LAN Server Auto-Discovery | **Required for `CTRL` & LAN Scan** |
| **`7340`** | TCP / UDP | Screen Streaming Video Feed | *Optional (CAM build only)* |
| **`8085`** | TCP / HTTP | LibreHardwareMonitor Web Server Bridge | *Optional (Windows only, localhost)* |

### Open Ports in Firewall

**firewalld (Fedora / RHEL / openSUSE):**
```bash
sudo firewall-cmd --add-port=7341/tcp --add-port=7342/tcp --add-port=7339/udp --permanent
sudo firewall-cmd --reload
```

**UFW (Ubuntu / Debian / Arch):**
```bash
sudo ufw allow 7341/tcp comment 'SysMon Telemetry'
sudo ufw allow 7342/tcp comment 'SysMon Web'
sudo ufw allow 7339/udp comment 'SysMon Gamepad'
```

---

## Build & Installation

### 1. Linux Host Server (`sysmon-server`)

The server is built with Rust (Cargo). The **Standard Build (Default)** is lightweight (No-Cam) with minimal dependencies.

#### Option A: Native `.deb` Package (Debian / Ubuntu)
Download `sysmon-server-*.deb` from [GitHub Releases](https://github.com/Just-a-Spider/SysMon/releases) and install it with `apt` (pulls in `libayatana-appindicator3-1 | libappindicator3-1` for the system tray automatically):
```bash
sudo apt install ./sysmon-server-*.deb
```

#### Option B: Native RPM Package (Fedora / RHEL / openSUSE)
```bash
cd sysmon-server
cargo build --release
cargo generate-rpm
sudo rpm -i target/generate-rpm/sysmon-server-*.rpm
```

#### Option C: Arch Linux / CachyOS / Manjaro
Run the universal installer script:
```bash
./install-arch.sh
```
Or build the native package using `makepkg`:
```bash
cd sysmon-server/packaging
makepkg -si
```

#### Option D: Run Directly via Cargo
```bash
cd sysmon-server
cargo run --release
```
*(Useful flags: `--headless` / `--no-tray` runs without a system tray icon; `--version` prints the server version.)*

#### Uninstalling `sysmon-server` (Linux)
- **Debian / Ubuntu:** `sudo apt remove sysmon-server`
- **Fedora / RHEL:** `sudo rpm -e sysmon-server`
- **Arch (`makepkg`):** `sudo pacman -R sysmon-server`
- **Arch (`./install-arch.sh`):** remove `~/.local/bin/sysmon-server`, `~/.local/share/applications/sysmon-server.desktop`, and `~/.local/share/icons/hicolor/48x48/apps/sysmon-server.png` (and optionally `/etc/udev/rules.d/99-sysmon-uinput.rules` and `/etc/modules-load.d/uinput.conf`).
- Config & logs are stored under `~/.config/sysmon-server/` (or `%APPDATA%\sysmon-server\` on Windows).

#### Optional: Building with Screen Streaming (CAM Feature)
If you wish to compile the experimental screen streamer on PC:
```bash
cd sysmon-server
cargo build --release --features cam
cargo generate-rpm --variant cam
sudo rpm -i target/generate-rpm/sysmon-server-cam-*.rpm
```

---

### 2. Windows Host Server (`sysmon-server`)

#### Option A: Pre-built Binary (Recommended)
1. Download `sysmon-server-windows-x86_64.zip` from [GitHub Releases](https://github.com/Just-a-Spider/SysMon/releases).
2. Extract the archive and run `sysmon-server.exe` (run as Administrator).
3. To use the Virtual Gamepad (`CTRL` tab), install the [ViGEmBus driver](https://github.com/nefarius/ViGEmBus/releases).

#### Option B: Compile from Source
```powershell
cd sysmon-server
cargo build --release
```

---

### 3. Linux Virtual Gamepad Setup (`/dev/uinput`)

To use the 3DS as a PC controller without running the server as `root`, grant non-root permissions to `/dev/uinput` using the included udev rule:

```bash
sudo cp sysmon-server/packaging/99-sysmon-uinput.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
sudo usermod -aG input $USER
```
*(Note: Installing via RPM packages sets up these permissions automatically).*

---

### 4. Nintendo 3DS Client (`sysmon-3ds`)

Requires `devkitARM` and `libctru` installed in your environment (e.g. `/opt/devkitpro`).

#### Standard Build (Default - Lightweight / No-Cam):
```bash
cd sysmon-3ds

# Build .cia for FBI installation:
make cia

# Build .3dsx for Homebrew Launcher:
make
```

#### Optional Experimental Build (with CAM tab):
```bash
# Build Screen-Streaming .cia:
make cia-cam

# Build Screen-Streaming .3dsx:
make cam
```

---

## Configuration & Web Dashboard

`sysmon-server` sits headlessly in your Linux system tray.

To configure server settings:
1. Click the SysMon tray icon and choose **"Open Web Config"**.
2. Or navigate in your browser to `http://127.0.0.1:7342/config` (accessible only from `localhost` for security).
3. Set your **Auth PIN**, adjust ports, toggle RAM process sorting, and manage custom macros.

> **Mobile Telemetry Dashboard:** Open `http://<YOUR_PC_IP>:7342/` on your phone, tablet, or secondary device connected to the same Wi-Fi network for a read-only browser HUD.

### Configuring Macros
Macros can be created from the Web Config dashboard. Supported actions:
- `cmd`: Executes a shell script or terminal command (e.g. `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle`).
- `keys`: Native keyboard shortcut simulation via enigo *(Note: On Wayland compositors, global shortcuts may be restricted; use `cmd` with `ydotool` or desktop shortcuts if needed).*
- `open`: Instantly opens URLs or local file paths in default desktop apps.
- `text`: Types out a predefined string of text and presses Enter.

---

## Using the 3DS Client

1. **First Launch Connection (LAN Auto-Discovery)**:
   - On first launch (when `sdmc:/config/sysmon/sysmon_cfg.txt` does not exist), SysMon scans your LAN over UDP port `7339` and displays any running `sysmon-server` hosts.
   - Select a discovered PC and enter your **Auth PIN**, or choose **`Y: MANUAL`** to type the IP address, Port (`7341`), and PIN manually.
   - You can scan again anytime from **`SET -> SERVER -> X: MANAGE -> SCAN LAN`**.
   - Configuration files are saved inside `sdmc:/config/sysmon/` (legacy `sdmc:/sysmon_*.txt` files at the SD root are migrated automatically).
2. **Global Hotkeys (outside `CTRL` tab)**:
   - **`START`**: Cleanly disconnect and exit to 3DS HOME Menu / Homebrew Launcher.
   - **Tap `SELECT`**: Toggle pause/resume telemetry (or retry immediately when in `TCP: ERROR`).
   - **Hold `SELECT` (0.8s)**: Toggle **Desk Mode** (turns off the bottom screen backlight — or both screens, configurable inside the **`CTRL`** tab via `DESK: BOT OFF` / `DESK: BOTH OFF`). While in **`MACRO`**, physical buttons continue firing macros with the screen off; touch or hold `SELECT` to wake.
3. **Gamepad Emergency Exit**:
   - When using the `CTRL` (Gamepad) tab, hardware button inputs are captured and transmitted to the PC. To force-exit gamepad mode, **hold `L + R + SELECT` for 1 second** (or tap **`EXIT CONTROLLER`** on the touch screen).

---

## Uninstalling the 3DS Client

SysMon does not create any save data archives (`SaveDataSize: 0KB`) or extdata on the 3DS. To remove it completely:

1. **Remove the application**:
   - **`.cia` install (HOME Menu / Universal-Updater / FBI):** Go to **System Settings -> Data Management -> Nintendo 3DS -> Software**, select **SysMon**, and choose **Delete** (or in FBI: **Titles -> SysMon (`0004000000133700`) -> Delete Title and Ticket**). If you copied the installer manually, also remove the leftover `.cia` file (e.g. `sdmc:/cias/sysmon-3ds.cia`).
   - **`.3dsx` install (Homebrew Launcher):** Delete `sysmon-3ds.3dsx` (and `sysmon-3ds.smdh`, if present) from `sdmc:/3ds/` (or its subfolder inside `sdmc:/3ds/`).
2. **Delete the configuration directory from your SD card** (using a PC or **FBI -> SD**):
   - `sdmc:/config/sysmon/` (contains `sysmon_cfg.txt`, `sysmon_pomo.txt`, `sysmon_theme.txt`, and `sysmon_desk.txt`)
   - If upgrading from an older version (`<= v0.3.6`) that has not been launched since updating, also remove any leftover `sdmc:/sysmon_cfg.txt`, `sdmc:/sysmon_pomo.txt`, or `sdmc:/sysmon_theme.txt` from the SD root.

> **Resetting without reinstalling:** Delete `sdmc:/config/sysmon/`. On the next launch, SysMon starts first-launch LAN discovery again.

---

## Support

<p align="center">
  <a href="https://github.com/sponsors/Just-a-Spider">
    <img src="assets/kumo_sysmon_sponsors_banner.png" alt="Support SysMon on GitHub Sponsors" width="640" />
  </a>
</p>

<p align="center">
  <a href="https://github.com/sponsors/Just-a-Spider"><img src="https://img.shields.io/badge/Sponsor-GitHub%20Sponsors-ea4aaa?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="GitHub Sponsors" /></a>
  <a href="https://ko-fi.com/justaspider"><img src="https://img.shields.io/badge/Tip%20on-Ko--fi-FF5E5B?style=for-the-badge&logo=ko-fi&logoColor=white" alt="Ko-fi" /></a>
</p>

---

## Credits & Acknowledgments

- **[devkitPro](https://devkitpro.org/)** & **[libctru](https://github.com/devkitPro/libctru)** for the 3DS homebrew toolchain.
- **[Universal-Team](https://universal-team.net/)** for **Universal-DB** and **Universal-Updater**.
- **[bannertool](https://github.com/Steveice10/bannertool)** by **Steveice10**
- **[makerom](https://github.com/3DSGuy/Project_CTR/tree/master/makerom)** by **profi200** / 3DSGuy
- **[Monocraft](https://github.com/IdreesInc/Monocraft)** font by **IdreesInc** (SIL Open Font License 1.1).

---

## License

Distributed under the [MIT License](LICENSE).
