# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [2.0.8] - 2026-12-30

### Added
- **Web UI Themes, Appearance Controls & Custom Wallpaper (`host/`, `web/`):** Added 5 matte, high-contrast themes (`Slate Dark`, `Clean Light`, `Obsidian Gold`, `Nord Graphite`, `High Contrast`), `Table Density` (`Comfortable` / `Compact`), `Corners` (`Sharp` / `Rounded` / `Soft`), `Background Dim` (`40%–95%`) and `Box Opacity` (`55%–100%`) sliders, a topbar quick `Theme` selector, `Reset Appearance`, and zero-flash `localStorage` startup. Custom Web UI backgrounds (up to `10 MB` PNG/JPEG/WebP/BMP/GIF) are downscaled proportionally to at most `1920×1080`, re-encoded to JPEG (stripping EXIF metadata), and stored beside `config.json` via PIN-protected `/api/ui` and `/api/ui/background` endpoints without sending `PushConfig` to the ESP32 or affecting ESP32 SD backgrounds.

### Fixed
- **LAN PIN Premature Lockout (`host/src/web/mod.rs`, `web/src/App.tsx`):** Stopped counting requests with no PIN supplied toward the 5-attempt lockout while keeping missing-PIN requests failing closed with `401`. Frontend bootstrap now probes `GET /api/config` before calling `/api/status`, `/api/fonts`, or opening `/ws`, and empty PIN submissions are rejected locally.
- **Narrow-Viewport Responsive Layouts (`web/src/tabs/MirrorTab.tsx`, `web/src/tabs/SensorsTab.tsx`, `web/src/styles.css`):** Switched `Mirror` to a CSS grid layout that scales cleanly within `390×844` without clipping, and switched `Sensors` tables below `680px` to compact 2-column grid rows with wrapped sensor keys and zero horizontal scrolling.

### Changed
- **Web UI Structure, Semantics & Accessibility (`web/`):** Renamed tabs concisely (`Mirror`, `Sensors`, `Editor`, `Logs`, `Settings`), unified `Serial & Polling` and `Backlight & System` under one shared `Save Settings` footer, moved CSV/log downloading (`Download CSV` / `Download Log`) into `Logs` and removed the duplicate SD file table from `Settings`, replaced stretched pill rows in `Mirror` with a semantic `<dl>` spec list, converted the LAN PIN unlock prompt to a native `<dialog>`, added `:focus-visible` outlines, explicit `htmlFor`/`id` label associations, and `<th scope="col">` table headers, removed radial background gradients, blur filters, glowing dots, gradient buttons, and unbundled `'Inter'`, and kept `.display-frame` strictly dark-isolated across all themes.

## [2.0.7] - 2026-12-24

### Added
- **Component-Grouped Sensor Picker (`web/src/components/SensorPicker.tsx`, `web/src/tabs/EditorTab.tsx`):** Replaced the flat alphabetical `<select>` in `Screen 1 Editor` with a searchable popover grouped `Quick / Common` -> `CPU` -> `GPU` -> `RAM / Memory` -> `Network` -> `Disk` -> `Motherboard & Fans` -> `Other` -> `Virtual / Filter Network`, sorting sensors by usefulness (`Load`, `Temperature`, `Power`, `Fan`, `Clock`, etc.), matching keyword aliases (`ssd`, `nvme`, `hdd`, `ram`, `wifi`, `fan`), and showing live values with units right-aligned.

### Fixed
- **Touchscreen Y-Axis Orientation (`firmware/src/touch/xpt2046_bitbang.cpp`):** Inverted XPT2046 vertical mapping (`SCREEN_H - 1` -> `0`) for `TFT_ROTATION = 3` so tapping the 3 bottom page-indicator dots and scrolling Screen 2 align with the display while preserving existing horizontal swipe navigation.
- **Dynamic `460800` / `115200` Baud Sync (`firmware/`, `host/`):** Persisted `baud` in firmware LittleFS (`RuntimeConfig`), booted `Serial.begin(g_cfg.baud)`, applied runtime switches via `Serial.updateBaudRate()` after flushing `cfg_ack`, awaited `cfg_ack` before host reconnects, and added alternate-baud fallback probing (`460800` <-> `115200`) to prevent black screens when switching baud rates.
- **Screen 1 Sensor Binding, Live Preview Telemetry & Min/Max Editing (`firmware/`, `host/`, `web/`):** Heap-allocated `Screen1Main::bindings_` and widened sensor keys from `32` to `128` chars (also raising `validate_layout` from `64` to `128` chars, lowering ESP32 RAM from `37.9%` to `36.8%`); rounded gauge/bar/sparkline floats to nearest integer; tracked `preview_layout` over WebSocket (`layout_preview` / `layout_preview_clear`) so unsaved widgets receive live telemetry and `Storage`/`Controller` polling; merged `liveValues` into `editorS1Data` and tracked sparkline history for preview widgets; added `IntInput` to prevent 1 s telemetry re-renders from snapping back cleared number inputs; auto-suggested widget ranges (`suggestRangeForSensor`); and blocked preview/save with an inline warning when `Min >= Max`.
- **Web UI Polish (`web/`):** Preserved offline saved `nic_mode` values with `(offline)` in `SettingsTab`, wrapped `ResizeObserver` width updates in `requestAnimationFrame` in `MirrorTab`/`EditorTab` (eliminating `"ResizeObserver loop completed with undelivered notifications."`), and shortened `LAN PIN` and `All Sensors` filter placeholders so they fit cleanly at `1280×900` and `390×844`.

## [2.0.6] - 2026-12-23

### Fixed
- **Editor Preview & SD State Sync (`web/`, `host/src/web/mod.rs`):** Isolated live `Screen 1 Editor` preview drafts from host-authoritative `config.layout` so abandoned edits cannot silently persist on Settings saves; `POST /api/sd/wipe` and `DELETE /api/backgrounds/{name}` now clear cached preview PNGs and reset an active `sd:` background in `config.json`, pushing the fallback layout to the ESP32 and syncing the Web UI.
- **LittleFS Font Pruning & ACK Gating (`host/src/serial/mod.rs`):** Protected open LVGL font handles during `flash_full` recovery by keeping `active ∪ target` font IDs, gated `exec_font_prune`, `device_fonts`, and `layout_ver` updates on `layout_ack` (including waiting for `layout_ack` on `ResetLayout` before pruning), and verified `layout_ack` on `PreviewLayout`.
- **Large Custom Fonts (`firmware/`, `host/`):** Raised `MAX_FONT_BIN_BYTES` from `96 KB` to `160 KB` for bold/italic `56–64 px` fonts and validated `prepare_layout()` inside `PUT /api/layout` so oversized/unreadable fonts fail visibly with `400 Bad Request` instead of silently falling back.
- **Single-Instance Mutex (`host/src/main.rs`, `host/src/tray/mod.rs`):** Acquired `ESP32HardwareMonitorV2Mutex` (`ERROR_ALREADY_EXISTS`) at startup before font scanning, COM probing, or `lhm-bridge` spawn; duplicate launches open the dashboard URL and exit immediately.
- **Web UI Reliability (`web/`):** Threw errors on failed font fetches (`401`/non-OK) so `loadedFontFaces` retries cleanly, reset `customSizeMode` when switching selected widgets, cleared the `<input type="file">` after SD background uploads, and displayed unplugged saved COM ports as `(offline)` in Settings.

### Changed / Performance
- **SD Wipe Batching & Quota Recalibration (`firmware/src/storage/sd_logger.cpp`, `host/src/serial/mod.rs`):** Batched `wipe_dir_recursive` (`16` entries/pass), recalibrated `85%` card quota when mounting hot-inserted cards on `sd_wipe`, and returned `sd_wipe timeout` as a protocol error instead of resetting the serial link.
- **Lazy SFNT Font Scanning (`host/src/assets/fonts.rs`):** Read only the 12-byte SFNT header, table directory, and `name` table instead of loading ~188.5 MB of full Windows `.ttf`/`.otf` files at startup.
- **1 Hz Hot-Path & Screen 2 Polling (`host/`, `lhm-bridge/Program.cs`):** Borrowed `s1`/`s2`/`s3` in `TickMsg`, skipped `WsEvent::Telemetry` when no browser clients are connected, removed `"Memory"` from `required_extra_hw`, and added `PollMode::AllValues` (`"values"`) so Screen 2 skips building/serializing the 200+ sensor `tree`.
- **Firmware Screen 1 Redraw & Format Parity (`firmware/`, `web/`):** Cached `last_ival`/`last_color`/`has_val` and compared `lv_label_get_text()` in `Screen1Main` to skip unchanged LVGL redraws/SD reads without adding `.dram0.bss` overhead, and reused `previewFmt` in `DisplayCanvas.tsx`.
- **Non-Blocking SD Log Viewer (`firmware/`, `host/`, `web/`):** Cached the active SD read `File` handle in `SdRingLogger` (eliminating per-chunk `SD.open`/`O(N²)` FAT32 seek overhead), skipped idle `delay(5)` during serial RX, added line-aligned `tail` + `sz` metadata to `sd_get`, interleaved `SendTick` frames every `500 ms` with immediate HTTP-cancel abort during SD transfers, exposed optional `?tail=` / `?offset=` params on `GET /api/sd/logs/{name}`, and switched `Log Viewer` to load the latest `64 KB` by default (with an on-demand **Load Full File** button) plus incremental `5 s` delta auto-refresh.

### Removed
- Deleted unused `SensorProvider` trait (direct `async fn LhmSidecarProvider::poll`), `NicSample.{is_wifi, util}`, `BgItem.has_preview`, unread `latest_s1`/`latest_s2`/`latest_s3` locks, `Xpt2046Touch::update_calibration`, `api.getLayout`, and `wsClient.reconnect()`.

## [2.0.5] - 2026-12-23

### Added
- **In-Place Windows Installer Updater (`installer/InstallerScript.iss`):** Auto-detects existing installations across any custom drive or directory via registry (`HKLM64`/`HKLM32`/`HKCU`), running `ESP32HWM_MsgWnd` process path, or `ESP32HWM_V2_AutoStart` scheduled task path; skips Folder/Group/Tasks pages on updates; cleanly closes and relaunches a running tray instance (`WM_CLOSE` + fallback kill); purges stale `lhm-bridge/` DLLs before extraction while keeping `config.json` intact; supports same-version reinstall/repair and prompts before downgrades.
- **Startup Task Path Reconciliation (`host/src/tray/mod.rs`):** Upgraded `task_exists()` to `task_registered_exe()` so `ESP32HWM_V2_AutoStart` automatically updates its executable path if the app moves or upgrades from a portable folder.
- **Intuitive Screen 1 Format Builder (`web/src/tabs/EditorTab.tsx`, `web/src/utils/formatBuilder.ts`):** Replaces raw `{}` / `{:.1}` input with Prefix, Decimals (`Whole` / `1 decimal`), Suffix/Unit + quick unit chips, auto-suggested sensor defaults, live preview, and a collapsible `Advanced template` toggle.
- **Custom SD-Card Backgrounds (`/bg/*.bin`, up to 10):** Upload any PNG/JPG/WebP/BMP/GIF in the Screen 1 Editor (`Cover` or `Contain` fit); Rust converts it to LVGL 9.6.1 `320×240` RGB565 `.bin` and uploads chunks over CRC8-verified serial; ESP32 streams scanlines directly from SD (`S:` LVGL FS driver, `LV_BIN_DECODER_RAM_LOAD 0`) outside `/logs/` so ring rotation never deletes backgrounds.
- **Custom Font Sizes (`8–64 px`), Windows Font Catalog & Bold/Italic Styles:** Pick exact pixel sizes (`8–64 px`), curated `25` built-in Windows fonts or any installed TTF/OTF, plus **B** / ***I*** styles (native + synthetic); Rust rasterizes missing styles via `fontdue` into LVGL 9.6.1 `.bin` fonts and syncs/prunes `/fonts/` on ESP32 LittleFS (`L:` LVGL FS driver) with matching `@font-face` browser previews.

## [2.0.4] - 2026-12-21

### Fixed
- **SMBus Memory Deadlock in `lhm-bridge`:** Disabled `IsMemoryEnabled` in `lhm-bridge/Program.cs` so `LibreHardwareMonitorLib` (`RAMSPDToolkit`) never blocks on the `Global\Access_SMBUS.HTP.Method` mutex when third-party RGB or fan-control services (`LightingService`, `FanControl`, motherboard utilities) hold SMBus access, which previously caused repeated 10-second bridge timeouts, empty sensor/NIC snapshots, and missing serial telemetry to the ESP32.
- **Native Physical Memory Telemetry:** Added Win32 `GlobalMemoryStatusEx` reporting in `lhm-bridge/Program.cs` (`PopulateSystemMemory`) preserving `ram_used` (`Derived.RamUsed` in MB), `total_memory_memory_used` (GB), `total_memory_memory_available` (GB), `total_memory_memory` (%), and the `Total Memory` hardware tree node without touching SMBus.

## [2.0.3] - 2026-12-19

### Fixed
- **Windows Logon Autostart Crash (`0xC0000005`):** Wrapped `set_run_on_startup()` and `task_exists()` in a `with_com()` scope helper in `host/src/tray/mod.rs` so COM interfaces (`ITaskService`, `ITaskFolder`, `IRegisteredTask`, `ITaskDefinition`, `VARIANT`, and `windows::core::Error`) drop strictly before `ComGuard::drop` calls `CoUninitialize()`, preventing an access violation at Windows logon when Task Scheduler launches `esp32-hwm-host.exe` cleanly on a fresh process.

### Changed
- **Dependency Alert Cleanup:** Removed unused `@preact/preset-vite` in `web/` (eliminating `css-what` `CVE-2026-141401` with Vite native Preact JSX compilation) and upgraded `tray-icon` to `0.28` with `default-features = false` in `host/Cargo.toml` (removing Linux-only `glib`/`gtk`/`libappindicator` from `Cargo.lock`).

## [2.0.2] - 2026-12-18

### Security
- **Sidecar & Dependency Pinning:** Locked `LibreHardwareMonitorLib` to `0.9.6` with `packages.lock.json`, and restricted release `lhm-bridge.exe` lookup strictly to `<exe_dir>` (ignoring `LHM_BRIDGE_PATH`, CWD probes, and `PATH` fallbacks).
- **Web Auth, CSRF & DNS Rebinding Protection:** Required a `4–8` digit `LAN PIN` whenever `Allow LAN` is enabled, redacted raw `lan_pin` from `GET/PUT /api/config` (`lan_pin_set: bool`), added `Host` and `Origin` validation on `/ws` and mutating routes, required `X-Requested-With: esp32-hwm` on mutating endpoints, restricted `?pin=` strictly to `/ws`, added per-IP PIN rate limiting (`5` failures → `60s` lockout, `429`), and switched SD downloads to authenticated `Blob` fetches.
- **Layout & Config Validation:** Replaced unchecked `i32` bounds math in `validate_layout` with `checked_add`, validated colors/lengths/ranges/thresholds, validated `com_port`, `net_unit`, `slot_mappings`, and `pinned_sensors`, and backed up corrupt/migrated `config.json` to `config.json.bak`.
- **Strict Serial Framing & CRC-8:** Verified `,"crc":<u8>}` strictly as the final JSON property (blocking trailing unauthenticated fields), required CRC-8 on `sd_wipe` and `layout_reset`, and woke the backlight only after command/CRC validation.

### Fixed
- **Host Concurrency & Lifecycle:** Added `shutdown_tx` watch shutdown for WebSocket handlers and joined the serial worker on exit; made `save_config` atomic via `SAVE_LOCK` + `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`; wrapped blocking COM/disk/port calls in `spawn_blocking`; copied RTSS shared memory via `std::ptr::read_unaligned`; added `ESP32HardwareMonitorV2Mutex`, hidden `WM_CLOSE`/`WM_QUERYENDSESSION` window, tray build retry, and `explorer.exe` browser launch.
- **Serial & Bridge Resilience:** Added bounded `read_line_bounded`, non-USB port fallback + `15s` probe cooldown, `try_clone` failure handling, `0`-byte `sd_chunk` rejection, `ScrMsg` forwarding during SD transfers, `lhm-bridge` fast-mode filtering, clamped speed conversions, GB→MB `SensorType.Data` scaling, and `PollComputer` error catching.
- **Firmware Hardware & Storage:** Added `rx_overflow_` recovery + `4096 B` / `4`-frame poll cap; blocked `.`/hidden SD filenames and checked `isDirectory()`/`seek()`; added LittleFS `measureJson` checks + `.bak` fallback; fixed XPT2046 `24`-clock BUSY bit framing; capped SD quota to `85%` of card size with sparse-gap rescan and safe partial-flush retry; guarded `NaN`/`Inf` casts, OOM (`LV_USE_ASSERT_MALLOC 0`), clock `--:--` until synced, Screen 2 overflow/scroll reset, and `49.7`-day `millis()` rollover latch while `OFF`.
- **Web UI State & Races:** Synced `EditorTab` via `layoutRev`, cleared preview debounce on save/reset, cleaned up drag listeners on unmount, avoided stale drag closures, generated collision-free widget IDs, bounded numeric settings inputs, paginated `Log Viewer` (`200` rows/page) with list `AbortController`, validated WS payloads, used `Object.hasOwn`/null-prototype maps, and handled pin/clipboard failures cleanly.

### Added & Changed
- Added native Unity firmware tests (`firmware/test/test_core/test_main.cpp`) wired into CI (`pio test -d firmware -e native`), exact `lib_deps` pins + `-Wall -Wextra`, strengthened `tools/test_assets_and_schemas.py`, preserved JPEG quality in `tools/gen_backgrounds.py`, aligned `web/package-lock.json` to `2.0.2`, bundled `LICENSE` and `THIRD_PARTY_LICENSES.md` in all release packages, updated Inno Setup `AppMutex`/`shellexec`, and updated `tools/build_release.ps1` with full checks and `SHA256SUMS.txt`.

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
