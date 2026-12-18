# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.0.1] - 2026-12-18

### Fixed
- **Firmware Backlight & Sleep:** Kept GPIO 21 LEDC PWM attached after `TFT_eSPI::begin()`, initialized `current_pct_` safely, and put the ILI9341 panel to sleep (`DISPOFF` / `SLPIN` on `OFF`, `SLPOUT` / `DISPON` on wake) while pausing LVGL/clock redraws during sleep.
- **Firmware Protocol & SD Transfer:** Enforced strict CRC-8 presence on `layout_set`/`cfg_set` frames, clamped saved brightness percentages (`<= 100`), refreshed RTC/TZ offset continuously on incoming ticks, doubled `sd_get` chunk size to `1024 B`, and avoided mutating open FATFS directory cursors in `sd_wipe`.
- **Host Serial Stability & Performance:** Prevented SD protocol errors from tearing down active serial sessions, lowered idle serial read timeout from `250 ms` to `20 ms` while coalescing queued ticks/previews, retried `hello` across CH340 auto-reset, pushed `WsEvent::Status` updates immediately, and capped SD transfers at `8 MiB`.
- **Sensor & NIC Accuracy:** Filtered Windows NDIS/WFP/QoS filter drivers and local pseudo adapters from Screen 3 NIC selection, disambiguated colliding `(hw, name)` sensor keys in `lhm-bridge`, and isolated physical `Total Memory` and dedicated GPU VRAM from `Virtual Memory` / `D3D Shared Memory`.
- **Security & Lifecycle Hardening:** Made `pin_auth_middleware` fail closed without `ConnectInfo` using constant-time PIN checks, validated `PUT /api/config` bounds, served `.log` files as `text/plain` with `X-Content-Type-Options: nosniff`, added a `10s` `lhm-bridge` poll timeout, bounds-checked RTSS shared memory via `VirtualQuery`, and handled web bind failures cleanly.
- **Native Windows Autostart & Browser Launch:** Replaced hidden `schtasks.exe` and `cmd.exe` spawns with the native Windows Task Scheduler 2.0 COM API (`ITaskService`) and Win32 `ShellExecuteW`, and populated PE `VersionInfo` metadata in `esp32-hwm-host.exe` to avoid Windows Defender `Behavior:Win32/Persistence.A!ml` false positives.
- **Web UI Responsiveness & Polling:** Added `ResizeObserver`-scaled canvases in `Display Mirror` and `Screen 1 Editor` (zero horizontal overflow at `390×844`), scrollable table wrappers, sequential `5s` `Log Viewer` polling with `AbortController` + stale-request guards, dynamic `Download Log` labeling on `.log` files, `NaN`-safe editor inputs, and inline `Invalid PIN` errors.

## [2.0.0] - 2026-12-17

### Added
- **Rust Host Daemon (`esp32-hwm-host.exe`):** Native Windows tray host with `460800` baud (default) USB-serial NDJSON + CRC-8/MAXIM transport, CH340/CP210x/FTDI COM auto-detection, `hello`/`hello_ack` board verification, PerMonitorV2 DPI-aware multi-size tray icon, single-click open debounce, and UAC `requireAdministrator` release manifest.
- **Headless `.NET 10` LibreHardwareMonitor Bridge (`lhm-bridge`):** Stdin/stdout NDJSON sensor collector exposing CPU, GPU, Memory, Motherboard/SuperIO fans, Controller, Storage, and Network adapters (filtering virtual interfaces and auto-selecting the busiest physical NIC).
- **Pure LVGL 9 ESP32 Firmware (`ESP32-2432S028R`):** Ground-up PlatformIO C++ firmware replacing SquareLine Studio with 3 touch-navigable screens:
  - **Screen 1:** Dynamic widget engine (up to 24 widgets: `label`, `arc`, `bar`, `sparkline`, `clock`, `panel`) with thermal color thresholds, LittleFS `/layout.json` persistence, and baked RGB565 flash backgrounds (`Slate` and `Obsidian Gold`).
  - **Screen 2:** Scrollable key/pinned sensor list (up to 24 rows).
  - **Screen 3:** Network Monitor showing live Download/Upload speeds, peaks, active adapter name, and 60-sample history chart.
- **Touch & Backlight Behavior:** Bit-bang `XPT2046` horizontal bidirectional swipe (`1 ↔ 2 ↔ 3`) with bottom page-indicator dots, plus strictly serial-driven LEDC PWM backlight (`dim_sec = 30`, `dim_bri = 15%`, `off_sec = 60`, no wake on touch).
- **microSD Circular ("Bucle") Logger:** Rotating `4 MB` CSV telemetry chunks (`/logs/telemetry/log_XXXXXX.csv`) capped at `1800 MB`, rotating `1 MB` event logs (`/logs/events.log` → `events.prev.log`), and remote `sd_ls` / `sd_get` / `sd_wipe` management commands.
- **Embedded ESP32 Web UI (Preact):** Served from the host binary on `127.0.0.1:8787` (with optional `Allow LAN` + 4–8 digit `LAN PIN`) featuring `Display Mirror`, `All Sensors` (CPU/GPU first + `Pin S2`), `Screen 1 Editor`, `Log Viewer` (5s auto-refresh), and `Settings & SD Logs`.
- **Release Packaging:** Automated `tools/build_release.ps1` producing `ESP32_Hardware_Monitor_v2_Setup.exe` (self-contained `.NET 10` runtime + elevated post-install `runascurrentuser` + uninstall task cleanup), `ESP32_Hardware_Monitor_v2_Portable_win-x64.zip`, and `ESP32_Firmware_v2.zip`.

### Changed
- Replaced Python/PyInstaller host, Tkinter slot configurator, and SquareLine Studio LVGL 8 UI with the unified Rust + `.NET 10` + Preact + LVGL 9 stack.
- Replaced the fixed 15-field `|`-delimited `115200` baud protocol with schema-versioned NDJSON + CRC-8/MAXIM framing.

## [1.0.0] - Legacy Baseline

### Summary
- Initial Windows Python/PyInstaller tray monitor using `LibreHardwareMonitorLib.dll` (`pythonnet`), Tkinter slot editor, `115200` baud pipe-delimited serial protocol, and static SquareLine Studio LVGL 8 firmware on `ESP32-2432S028R`.
