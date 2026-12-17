# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.0.0] - 2026-12-17

### Added
- **Rust Host Daemon (`esp32-hwm-host.exe`):** Native Windows tray host with `460800` baud (default) USB-serial NDJSON + CRC-8/MAXIM transport, CH340/CP210x/FTDI COM auto-detection, `hello`/`hello_ack` board verification, PerMonitorV2 DPI-aware multi-size tray icon, single-click open debounce, and UAC `requireAdministrator` release manifest.
- **Headless `.NET 10` LibreHardwareMonitor Bridge (`lhm-bridge`):** Stdin/stdout NDJSON sensor collector exposing CPU, GPU, Memory, Motherboard/SuperIO fans, Controller, Storage, and Network adapters (filtering virtual interfaces and auto-selecting the busiest physical NIC).
- **Pure LVGL 9 ESP32 Firmware (`ESP32-2432S028R`):** Ground-up PlatformIO C++ firmware replacing SquareLine Studio with 3 touch-navigable screens:
  - **Screen 1:** Dynamic widget engine (up to 24 widgets: `label`, `arc`, `bar`, `sparkline`, `clock`, `panel`) with thermal color thresholds, LittleFS `/config.json` persistence, and baked RGB565 flash backgrounds (`Slate` and `Obsidian Gold`).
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
