## Summary

Describe the changes in this pull request and link any related issue (e.g. `Fixes #123`).

## Affected Components

- [ ] Firmware (`firmware/`)
- [ ] Rust Host (`host/`)
- [ ] Web UI (`web/`)
- [ ] LHM Bridge (`lhm-bridge/`)
- [ ] Packaging / CI / Tools (`installer/`, `tools/`, `.github/`)
- [ ] Documentation (`README*.md`, `CHANGELOG.md`, `CONTRIBUTING.md`)

## Verification Checklist

Run the checks applicable to your changes (see [CONTRIBUTING.md](CONTRIBUTING.md)):

- [ ] `npm --prefix web run typecheck && npm --prefix web run build`
- [ ] `cargo test --manifest-path host/Cargo.toml`
- [ ] `cargo clippy --manifest-path host/Cargo.toml --all-targets -- -D warnings`
- [ ] `dotnet build lhm-bridge/LhmBridge.csproj -c Release`
- [ ] `pio run -d firmware -e esp32_2432s028r`
- [ ] `python tools/test_assets_and_schemas.py`
- [ ] Hardware tested on physical `ESP32-2432S028R` (if applicable)
