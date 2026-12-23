# Contributing to ESP32_HardwareDash

Contributions, bug reports, and hardware verification notes are welcome.

## Prerequisites

For full local builds on Windows x64:

- **Rust** toolchain (`1.85+` / Rust 2021 edition) with MSVC target (`x86_64-pc-windows-msvc`)
- **Node.js** (`20+`) and `npm`
- **.NET 10 SDK** (`lhm-bridge` targets `net10.0`)
- **PlatformIO** (`pio` CLI) for ESP32 firmware builds and flashing
- **Python 3** (optional, for `tools/gen_backgrounds.py` and `tools/test_assets_and_schemas.py`)
- **Inno Setup 6** (`ISCC.exe`, optional, for building `ESP32_Hardware_Monitor_v2_Setup.exe`)

## Repository Structure

```text
assets/         # App icon (icon.ico), background source images, screenshots
firmware/       # PlatformIO C++ firmware for ESP32-2432S028R (LVGL 9)
host/           # Rust Windows tray daemon, serial engine, HTTP/WS server
installer/      # Inno Setup 6 script (InstallerScript.iss)
lhm-bridge/     # .NET 10 headless LibreHardwareMonitor NDJSON bridge
tools/          # Release build, background generator, and schema test scripts
web/            # Preact + TypeScript Web UI (embedded into host via rust-embed)
```

## Development & Verification Commands

Before opening a pull request, run the checks matching your changes:

1. **Web UI typecheck & bundle** (must run before compiling `host/` release embeds):
   ```powershell
   npm --prefix web run typecheck
   npm --prefix web run build
   ```
2. **Rust host unit tests & clippy:**
   ```powershell
   cargo test --manifest-path host\Cargo.toml
   cargo clippy --manifest-path host\Cargo.toml --all-targets -- -D warnings
   ```
3. **.NET bridge build** (pass `-r win-x64` locally so NuGet does not strip `win-x64` entries from `lhm-bridge/packages.lock.json`):
   ```powershell
   dotnet build lhm-bridge\LhmBridge.csproj -c Release -r win-x64 --no-restore
   ```
4. **ESP32 firmware native tests & compile** (and optional upload to `COM9`):
   ```powershell
   pio test -d firmware -e native
   pio run -d firmware -e esp32_2432s028r
   ```
5. **Asset & protocol schema checks:**
   ```powershell
   python tools\test_assets_and_schemas.py
   ```
6. **Full release package & installer build (optional):**
   ```powershell
   .\tools\build_release.ps1
   ```

The GitHub Actions workflow in [`.github/workflows/ci.yml`](.github/workflows/ci.yml) runs checks 1–5 on pushes and pull requests to `main` (without `-r win-x64 --no-restore` on the `windows-latest` .NET build). Automated CI does not cover:

- End-to-end Web UI / browser behavior
- Live `lhm-bridge` sensor polling or RTSS readings
- Windows installer, updater, and uninstall flows
- Physical `ESP32-2432S028R` display, touch, SD card, and serial hardware behavior

## Pull Request Guidelines

- Keep diffs focused on the issue being solved and avoid adding speculative dependencies.
- Keep `host/src/protocol.rs` and `firmware/src/protocol/serial_protocol.cpp` in sync when changing NDJSON frames or `PROTO_VERSION`.
- Note any changes tested on physical `ESP32-2432S028R` hardware vs simulated/unit tests.
- Use Conventional Commit prefixes where possible (`feat:`, `fix:`, `docs:`, `chore:`).
