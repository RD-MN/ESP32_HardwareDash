# Third-Party Licenses & Attributions

**ESP32_HardwareDash** (ESP32 Hardware Monitor) is licensed under the [MIT License](LICENSE). The components and libraries below retain their respective licenses.

## Hardware Monitoring & Bridge (`lhm-bridge/`)

| Component | Version / Package | License | Notes |
| :--- | :--- | :--- | :--- |
| [LibreHardwareMonitorLib](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) | `0.9.6` (NuGet, locked) | **MPL-2.0** | Core Windows hardware sensor library. May invoke the PawnIO kernel driver on Windows when elevated for CPU MSR/thermal telemetry. |
| [.NET 10 Runtime](https://github.com/dotnet/runtime) | `10.0` (`win-x64`, self-contained) | **MIT** | Bundled inside `lhm-bridge/` in release installer and portable ZIP packages. |

## ESP32 Firmware (`firmware/`)

| Component | Version / Package | License | Notes |
| :--- | :--- | :--- | :--- |
| [LVGL](https://github.com/lvgl/lvgl) | `9.6.1` | **MIT** | Embedded graphics and widget library (`lvgl 9`). |
| [arduino-esp32](https://github.com/espressif/arduino-esp32) | PlatformIO `espressif32 @ 6.10.0` | **LGPL-2.1** | Arduino core for ESP32 (`SPI`, `SD`, `LittleFS`, `FS`). |
| [TFT_eSPI](https://github.com/Bodmer/TFT_eSPI) | `2.5.43` | **FreeBSD** | High-speed SPI display driver configured for `ILI9341_2_DRIVER`. |
| [ArduinoJson](https://github.com/bblanchon/ArduinoJson) | `7.4.3` | **MIT** | JSON serializer/deserializer used for NDJSON frames and LittleFS config. |

## Rust Host Daemon (`host/`)

| Crate | Purpose | License |
| :--- | :--- | :--- |
| [axum](https://crates.io/crates/axum) | HTTP & WebSocket server | **MIT** |
| [tokio](https://crates.io/crates/tokio) | Async runtime | **MIT** |
| [serde](https://crates.io/crates/serde) / [serde_json](https://crates.io/crates/serde_json) | Serialization | **MIT OR Apache-2.0** |
| [serialport](https://crates.io/crates/serialport) | Serial port enumeration & I/O | **MPL-2.0** |
| [tray-icon](https://crates.io/crates/tray-icon) | Windows system tray & menu | **MIT OR Apache-2.0** |
| [image](https://crates.io/crates/image) | Tray icon ICO decoding & SD custom background RGB565 conversion | **MIT OR Apache-2.0** |
| [fontdue](https://crates.io/crates/fontdue) | TrueType/OpenType glyph rasterization for custom LVGL `.bin` fonts | **MIT OR Apache-2.0 OR Zlib** |
| [rust-embed](https://crates.io/crates/rust-embed) | Embedding `web/dist` into binary | **MIT** |
| [chrono](https://crates.io/crates/chrono) | Local time & TZ offset calculation | **MIT OR Apache-2.0** |
| [dirs](https://crates.io/crates/dirs) | Windows `%APPDATA%` path resolution | **MIT OR Apache-2.0** |
| [base64](https://crates.io/crates/base64) | SD log chunk decoding | **MIT OR Apache-2.0** |
| [mime_guess](https://crates.io/crates/mime_guess) | Static asset MIME types | **MIT** |
| [tracing](https://crates.io/crates/tracing) / [tracing-subscriber](https://crates.io/crates/tracing-subscriber) | Structured logging | **MIT** |
| [windows](https://crates.io/crates/windows) | `0.62` — Windows Task Scheduler 2.0 COM API | **MIT OR Apache-2.0** |
| [windows-sys](https://crates.io/crates/windows-sys) | Win32 tray message loop, mutex, file replace & DPI metrics | **MIT OR Apache-2.0** |
| [winresource](https://crates.io/crates/winresource) | Embedding Windows icon & manifest (build) | **MIT** |

## Web UI (`web/`) & Packaging (`installer/`)

| Component | Purpose | License |
| :--- | :--- | :--- |
| [Preact](https://preactjs.com/) | UI components & hooks | **MIT** |
| [Vite](https://vitejs.dev/) | Frontend bundler | **MIT** |
| [TypeScript](https://www.typescriptlang.org/) | Static type checking | **Apache-2.0** |
| [Inno Setup 6](https://jrsoftware.org/isinfo.php) | Windows installer compiler (`ISCC.exe`) | **Inno Setup License** |
