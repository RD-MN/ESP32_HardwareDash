# ESP32_HardwareDash

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/RD-MN/ESP32_HardwareDash/actions/workflows/ci.yml/badge.svg)](https://github.com/RD-MN/ESP32_HardwareDash/actions/workflows/ci.yml)
[![Rust Host](https://img.shields.io/badge/Host-Rust_2021-orange.svg)](host/Cargo.toml)
[![PlatformIO](https://img.shields.io/badge/Firmware-PlatformIO-f5822a.svg)](firmware/platformio.ini)
[![LVGL](https://img.shields.io/badge/LVGL-v9.6%2B-green.svg)](firmware/platformio.ini)
[![Windows x64](https://img.shields.io/badge/Platform-Windows_x64-0078d6.svg)](installer/InstallerScript.iss)

**Language:** English | [Español](README_es.md)

**ESP32 Hardware Monitor** — standalone PC hardware monitor for the **ESP32-2432S028R** ("Cheap Yellow Display", 2.8" 320×240 ILI9341 TFT), built in Rust, `.NET 10` (`LibreHardwareMonitorLib`), C++ (PlatformIO + LVGL 9), and Preact.

---

## Visual Showcase

### ESP32 Web UI

![Screen 1 Live Visual Editor](assets/screenshots/webui-screen1-editor.png)

| Display Mirror — Screen 2 (Sensors) | Display Mirror — Screen 3 (Network) | All Sensors Explorer |
| :---: | :---: | :---: |
| ![Display Mirror Screen 2](assets/screenshots/webui-mirror-screen2.png) | ![Display Mirror Screen 3](assets/screenshots/webui-mirror-screen3.png) | ![All Sensors](assets/screenshots/webui-all-sensors.png) |

| SD Card Log Viewer | Settings & SD Ring Logs |
| :---: | :---: |
| ![Log Viewer](assets/screenshots/webui-log-viewer.png) | ![Settings and SD Logs](assets/screenshots/webui-settings-sd.png) |

### Hardware Live View (ESP32-2432S028R)

| Screen 1 — Main Dashboard | Screen 2 — Key Sensors List | Screen 3 — Network Monitor |
| :---: | :---: | :---: |
| ![ESP32 Screen 1](assets/screenshots/esp32-live-screen1.jpeg) | ![ESP32 Screen 2](assets/screenshots/esp32-live-screen2.jpeg) | ![ESP32 Screen 3](assets/screenshots/esp32-live-screen3.jpeg) |

---

## Origin & Evolution

1. **Prototype:** Started as a small Python script polling LibreHardwareMonitor's local web server and forwarding plain-text values over serial.
2. **v1.0 (Legacy):** Evolved with AI assistance into a Windows PyInstaller tray app loading `LibreHardwareMonitorLib.dll`, paired with a Tkinter slot configurator and a static SquareLine Studio LVGL 8 interface.
3. **v2.0 (Ground-Up Rewrite):** Rebuilt from scratch to lower host resource overhead and allow live layout customization:
   - **Host:** Native Rust tray daemon (`esp32-hwm-host.exe`, single-instance guarded) paired with a headless `.NET 10` sidecar (`lhm-bridge`) reading LibreHardwareMonitor hardware nodes and SMBus-safe Win32 physical RAM over stdin/stdout NDJSON.
   - **Firmware:** PlatformIO C++ codebase using pure LVGL 9 (no SquareLine Studio), 3 touch screens, baked RGB565 presets + custom SD wallpapers, dynamic LittleFS `.bin` fonts, and circular microSD logging.
   - **Web UI:** Single-binary embedded Preact dashboard served over HTTP/WebSocket on port `8787` for live mirroring, sensor exploration, visual Screen 1 editing, and non-blocking SD log inspection.

---

## Key Features & Architecture

- **3 Touch-Navigable ESP32 Screens:** Editable dashboard (`Screen 1`), pinned sensor list (`Screen 2`, up to 24 rows), and Task Manager-style download/upload network graph (`Screen 3`).
- **Frameless NDJSON + CRC-8/MAXIM Serial Protocol:** Runs at `460800` baud by default (`115200` supported with dynamic sync and fallback probing) with automatic CH340/CP210x/FTDI detection, `hello`/`hello_ack` board verification, and ACK-gated asset transfers.
- **Live Screen 1 Visual Editor:** Drag, resize, grid-snap, bind sensors with an intuitive **Display Format** builder (Prefix, Decimals, Suffix + quick unit chips + live preview), pick custom font sizes (`8–64 px`), **Bold** / *Italic* styles, and installed Windows fonts (rasterized to LVGL `.bin` fonts in LittleFS `/fonts/`), configure color thresholds, and apply baked flash (`Slate`, `Obsidian Gold`), solid hex, or up to `10` uploaded SD-card backgrounds (`/bg/*.bin`) up to 24 widgets, persisted to LittleFS (`/layout.json`).
- **2 GB microSD Circular ("Bucle") Logging & Streaming Viewer:** Writes 4 MB CSV telemetry chunks capped at `1800 MB` and rotating `1 MB` event logs, deleting oldest chunks automatically without blocking if no card is inserted. `Log Viewer` loads the latest `64 KB` tail cleanly while live ESP32 serial updates continue uninterrupted.
- **Strict Serial-Driven Backlight & Sleep:** Dims LEDC PWM and puts the ILI9341 panel to sleep (`DISPOFF`/`SLPIN`) after serial silence so a dark display acts as a visual warning that host telemetry stopped.

```mermaid
flowchart LR
    LHM["LibreHardwareMonitorLib (.NET 10 lhm-bridge)"] -->|"NDJSON over stdout"| HOST["Rust Host Daemon (esp32-hwm-host)"]
    HOST <-->|"USB Serial NDJSON + CRC8 (460800 baud)"| ESP["ESP32-2432S028R (LVGL 9 + LittleFS + microSD)"]
    HOST <-->|"HTTP + WebSocket (127.0.0.1:8787 / LAN)"| WEB["Embedded ESP32 Web UI (Preact)"]
```

---

## Hardware & ESP32-2432S028R (CYD) Pinout

Defined in [`firmware/platformio.ini`](firmware/platformio.ini) and [`firmware/src/config.h`](firmware/src/config.h):

| Subsystem | Interface / Driver | GPIO Pins | Notes |
| :--- | :--- | :--- | :--- |
| **TFT Display** | `ILI9341_2_DRIVER` (`HSPI` @ 55 MHz) | `MISO=12`, `MOSI=13`, `SCLK=14`, `CS=15`, `DC=2`, `RST=-1` | `320×240` landscape (`TFT_ROTATION = 3`) |
| **Backlight** | LEDC PWM (Ch 0, 5 kHz, 8-bit) | `BL=21` (`HIGH` active) | Strictly serial-driven (`dim_sec=30`, `off_sec=60`) |
| **Touchscreen** | `XPT2046` (bit-bang SPI) | `CLK=25`, `CS=33`, `MOSI=32`, `MISO=39`, `IRQ=36` | Isolated from `HSPI`/`VSPI` |
| **MicroSD Slot** | `SD` (`VSPI` @ 20 MHz) | `SCK=18`, `MISO=19`, `MOSI=23`, `CS=5` | `FAT16` / `FAT32` cards supported |

---

## Installation & Quick Start

### 1. ESP32 Firmware

**Option A — Prebuilt Firmware (`ESP32_Firmware_v2.zip`)**

Extract `ESP32_Firmware_v2.zip` from [GitHub Releases](https://github.com/RD-MN/ESP32_HardwareDash/releases) and flash with `esptool.py` (replace `COM9` with your board's port):

```powershell
python -m esptool --chip esp32 --port COM9 --baud 921600 --before default_reset --after hard_reset write_flash -z --flash_mode dio --flash_freq 40m --flash_size 4MB `
  0x1000 bootloader.bin `
  0x8000 partitions.bin `
  0xe000 boot_app0.bin `
  0x10000 firmware.bin
```

**Option B — Build & Flash via PlatformIO**

```powershell
pio run -d firmware -e esp32_2432s028r -t upload
```

On startup, the Rust host scans serial ports (prioritizing `CH340`, `CP210x`, `FTDI`, `Arduino`, then generic USB serial) and verifies the board using a `hello` / `hello_ack` (`ESP32-2432S028R`, protocol `v2`) handshake.

### 2. Windows Host

- **Option A — Installer & In-Place Updater (`ESP32_Hardware_Monitor_v2_Setup.exe`, Recommended):**
  Includes `esp32-hwm-host.exe` and a self-contained `.NET 10` `lhm-bridge` runtime (no separate `.NET` install required). Requests UAC elevation for PawnIO/sensor access, auto-detects existing installs across any custom drive/folder (via registry, running process, or scheduled task) to update or repair in place while preserving `config.json`, closes and relaunches a running tray instance automatically, optionally launches elevated post-install, and removes the `ESP32HWM_V2_AutoStart` scheduled task on uninstall.
- **Option B — Portable (`ESP32_Hardware_Monitor_v2_Portable_win-x64.zip`):**
  Extract anywhere and run `esp32-hwm-host.exe` as Administrator. Create an empty/valid `config.json` next to `esp32-hwm-host.exe` to store configuration in portable mode; otherwise configuration is saved in `%APPDATA%\ESP32HardwareMonitor\config.json`.
- **Option C — Build from Source:**
  Clone [`RD-MN/ESP32_HardwareDash`](https://github.com/RD-MN/ESP32_HardwareDash) and run [`tools/build_release.ps1`](tools/build_release.ps1) (requires Node.js/npm, `.NET 10 SDK`, Rust + MSVC toolchain, PlatformIO, and Inno Setup 6 `ISCC.exe`):
  ```powershell
  git clone https://github.com/RD-MN/ESP32_HardwareDash.git
  cd ESP32_HardwareDash
  .\tools\build_release.ps1
  ```
  Outputs are written to `dist/installer/ESP32_Hardware_Monitor_v2_Setup.exe`, `dist/ESP32_Hardware_Monitor_v2_Portable_win-x64.zip`, and `dist/ESP32_Firmware_v2.zip`.

---

## Usage Guide

### ESP32 3-Screen Navigation

- **Switch Screens:** Swipe left or right (`1 ↔ 2 ↔ 3` wrapping in both directions) or tap the 3 bottom page-indicator dots.
- **Screen 1 (Main Dashboard):** Custom widget layout (labels, arcs, bars, sparklines, clock, panels) synced live from the Web UI.
- **Screen 2 (All / Key Sensors):** Scrollable list displaying up to 24 pinned sensors (`cpu_percent`, `cpu_temp`, `cpu_watt`, `gpu_*`, `fps`, `ram_used`, `vram_used`, `cpu_rpm`, `case_rpm` by default).
- **Screen 3 (Network Monitor):** Download & Upload cards with live speed, peak speed, active adapter name, and 60-sample LVGL time-series chart.
- **Backlight Warning:** Touch does **not** wake the screen. After `30s` (default) without valid host packets, brightness drops to `15%`; after `60s`, the backlight switches off and the display enters sleep (`DISPOFF`/`SLPIN`) until serial telemetry resumes.

### Windows System Tray & Web UI (`http://127.0.0.1:8787`)

- **Left-click** the tray icon to open `http://127.0.0.1:8787`.
- **Right-click** the tray icon for `Open ESP32 Web UI`, connection status, `Refresh Rate` (`250 ms` / `500 ms` / `1.0 second` / `2.0 seconds`), `Run at Startup` (Task Scheduler `/rl highest`), and `Exit`.

Web UI tabs:

1. **Mirror:** 1× / 2× / 3× live preview of Screens 1–3 synchronized bidirectionally with the physical screen (`scr` commands), plus a semantic device summary (`Serial Port`, `Firmware`, `SD Card`, `Layout`).
2. **Sensors:** Live hardware tree from LibreHardwareMonitor ordered with **CPU** and **GPU** first, search filter, `Copy Key` for Screen 1 bindings, and `Pin` to manage Screen 2 rows. Stacks into compact 2-column rows on narrow screens.
3. **Editor:** Visual canvas with grid snap (`1/4/8 px`), widget palette (`Label`, `Arc`, `Bar`, `Sparkline`, `Clock`, `Panel`, max 24 widgets), intuitive **Display Format** builder (Prefix, Decimals, Suffix, unit chips, live preview, collapsible raw template), custom font sizes (`8–64 px`), Windows font catalog + **B** / *I* styles synced to LittleFS (`/fonts/`, up to `160 KB` per font), live preview over serial (`150 ms` debounce), built-in backgrounds (`Slate`, `Obsidian Gold`), hex color fill, up to `10` custom uploaded SD-card backgrounds (`Cover` / `Contain`), `Reset Default`, and `Save to ESP32`.
4. **Logs:** Switch between `Telemetry` (`log_*.csv`) and `Events` (`events.log` / `events.prev.log`), loads the latest `64 KB` tail cleanly (with an on-demand **Load Full File** button when truncated), includes direct `Download CSV` / `Download Log` downloads, parses timestamps/metrics into formatted tables, and refreshes incremental `5 s` deltas automatically while live ESP32 serial updates keep running.
5. **Settings:** Unified hardware settings (`Serial & Polling` and `Backlight & System` under one `Save Settings` bar: COM port preserving disconnected pinned ports as `(offline)`, baud rate `460800` / `115200`, poll interval, Screen 3 network adapter/unit, backlight dim/off timeouts and brightness, SD log interval, `Allow LAN` requiring a 4–8 digit `LAN PIN` with 5-attempt lockout, and `Run on Startup`), an **Appearance** card (5 matte themes: `Slate Dark`, `Clean Light`, `Obsidian Gold`, `Nord Graphite`, `High Contrast`, `Table Density`, `Corners`, custom Web UI wallpaper with `Background Dim` and `Box Opacity` sliders, and `Reset Appearance`), and **SD Card Maintenance** (`Wipe SD Card`).

### SD Card Circular Logging

- Format the microSD card (tested up to `2 GB`) as **`FAT16`** or **`FAT32`**.
- Telemetry appends every `sd_sec` (`5s` default) to `/logs/telemetry/log_000001.csv` using a 4 KB write buffer flushed every `3584` bytes or `10s`.
- Files rotate at `4 MB`; once total telemetry exceeds `1800 MB`, the oldest `log_*.csv` chunks are automatically unlinked before creating new ones.
- Lifecycle/error events write to `/logs/events.log` (rotating at `1 MB` to `/logs/events.prev.log`).
- Custom SD wallpapers live in `/bg/*.bin` (`320×240` RGB565), outside `/logs/`, so telemetry rotation never overwrites them; **Wipe SD Card** deletes all files (including `/bg/`), clears cached previews, and resets any active SD wallpaper back to `Obsidian Gold`.
- If no SD card is inserted or mounting fails, telemetry and UI continue normally with zero blocking.

---

## Troubleshooting

| Symptom | Likely Cause | Fix |
| :--- | :--- | :--- |
| **ESP32 stays `Offline` / COM not found** | Missing USB-UART driver or baud mismatch (`460800` firmware default vs `115200`) | Install CH340/CP210x driver, check Device Manager COM port, or select port/baud explicitly in `Settings`. |
| **CPU temp or package power missing / `0`** | Missing Administrator rights or PawnIO driver blocked | Run `esp32-hwm-host.exe` as Administrator (release builds include `requireAdministrator`). |
| **Backlight dims or turns off while PC is running** | Host daemon closed, USB cable disconnected, or serial stall | Expected warning behavior; check tray icon connection status and USB cable. |
| **Phone/tablet cannot reach Web UI on LAN** | `Allow LAN` disabled, server not restarted, or Windows Firewall blocking TCP `8787` | Enable `Allow LAN`, restart the host app, and allow TCP port `8787` in Windows Defender Firewall. |
| **SD card shows `Not Mounted` (`sd_ok: false`)** | Card formatted as `exFAT` / `NTFS`, missing, or loose contact | Format the microSD card as `FAT32` (32 KB allocation unit) and reseat it. |

---

## AI-Assisted Development & Verification

### Development & Code Reviews

I co-developed this project with **Google Antigravity** for agentic AI-assisted coding. Neither the full codebase nor the design came purely from AI or purely by hand.

I also ran two rounds of independent AI-assisted code reviews using separate AI systems and applied the fixes I chose to take. Those passes were AI-assisted code reviews, not formal security audits, penetration tests, or correctness guarantees.

### Automated CI Checks

The GitHub Actions workflow in [`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs on pushes and pull requests to `main`:

- **Web UI (`ubuntu-latest`):** `npm --prefix web ci`, `npm --prefix web run typecheck`, `npm --prefix web run build`
- **Rust host (`windows-latest`):** `cargo test --manifest-path host/Cargo.toml`, `cargo clippy --manifest-path host/Cargo.toml --all-targets -- -D warnings`
- **.NET bridge (`windows-latest`):** `dotnet build lhm-bridge/LhmBridge.csproj -c Release`
- **Firmware & schemas (`ubuntu-latest`):** `python tools/test_assets_and_schemas.py`, `pio test -d firmware -e native`, `pio run -d firmware -e esp32_2432s028r`

CI does not run end-to-end browser tests, live `lhm-bridge` sensor polling, Windows installer execution, or tests on physical ESP32 hardware.

### Manual Testing (`v2.0.6`–`v2.0.8`)

**Test setup:** `Windows 11 Pro` (build `26300`), single USB-C `ESP32-2432S028R` (resistive touch), `2 GB` FAT32 microSD card, `460800` baud (with `115200` round-trip checked in `v2.0.7`).

On that setup, I tested and passed:

- Flashed firmware to the ESP32 and verified display output.
- Tested all three ESP32 screens, resistive touchscreen navigation, and serial-driven screen sleep/wake behavior.
- Tested all Web UI tabs (`Mirror`, `Sensors`, `Editor`, `Logs`, `Settings`) at `1280×900` and `390×844` with zero failed HTTP requests and zero horizontal overflow (`Mirror` scales inside the card and `Sensors` uses compact 2-column rows on narrow screens).
- In `v2.0.8`, verified all 5 matte themes (with `DisplayCanvas` kept dark under `Clean Light`), `Table Density` (`Comfortable` / `Compact`), `Corners` (`Sharp` / `Rounded` / `Soft`), custom Web UI wallpaper upload, `Background Dim`, `Box Opacity`, reload persistence, `Clear`, and `Reset Appearance`.
- Used `Editor` to move items, edit labels, and change fonts and backgrounds; in `v2.0.7`, verified the component-grouped `SensorPicker` (live values, search, `Escape`), live preview fill for a 55-char raw sensor key on `+ Bar`, `IntInput` focus stability across telemetry ticks, and inline `Min >= Max` validation.
- Verified layouts, fonts, backgrounds, and settings persist after restarting the host and power-cycling the ESP32.
- Verified live sensor readings (the ESP32 displays an FPS readout, though RTSS-specific source attribution was not isolated separately) and recovery after USB disconnect/reconnect, host restart, and ESP32 restart.
- Verified the `460800` ↔ `115200` baud round-trip reconnects cleanly (`~4 s` each way) with live telemetry continuing afterward.
- Tested SD logging, log viewing, missing/unreadable SD card handling, and `Wipe SD Card`.
- Tested LAN access, PIN protection (including the `v2.0.8` fix so missing-PIN probes do not trigger premature 5-attempt lockout), and local-only access when `Allow LAN` is disabled.
- Tested `Run at Startup`.
- Tested the Windows installer, in-place updates preserving settings, uninstall, and `ESP32_Hardware_Monitor_v2_Portable_win-x64.zip`.

### Known Issues & Verification Gaps

No open critical issues were observed during the `v2.0.8` check. Earlier `v2.0.6` issues (`115200` baud black screen and Screen 1 widget sensor binding / min-max editing) are fixed in `v2.0.7`, and premature LAN PIN lockout is fixed in `v2.0.8`.

**Not tested in this pass:**

- Full `1800 MB` SD circular ring wraparound and long-duration soak / `49.7`-day `millis()` rollover.
- Confirming that the displayed FPS value originates specifically from RTSS shared memory.
- Other Windows versions (such as Windows 10) or other `ESP32-2432S028R` board revisions and ESP32 variants.

---

## Disclaimer, Contributing & Licenses

> **Hobby Project Notice:** Built and maintained as a personal open-source hobby project with AI-assisted development and hardware testing on a physical `ESP32-2432S028R`. Provided as-is without warranty—review and test before relying on thermal alarms or automated workflows.

- **Contributing:** See [`CONTRIBUTING.md`](CONTRIBUTING.md) for prerequisites, build commands, and PR guidelines.
- **Changelog:** See [`CHANGELOG.md`](CHANGELOG.md) for release notes across `v2.0.8` through `v1.0.0`.
- **Project License:** [`MIT License`](LICENSE) © 2026 RD-MN.
- **Third-Party Notices:** See [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) (`LibreHardwareMonitorLib` MPL-2.0, `LVGL` MIT, `arduino-esp32` LGPL-2.1, `TFT_eSPI`, `ArduinoJson`, Rust/Preact crates).
