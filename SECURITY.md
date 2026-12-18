# Security Policy

## Supported Versions

Only the `2.0.x` release line receives bug fixes and security updates. Legacy `1.0.x` Python/SquareLine releases are no longer supported.

| Version | Supported |
| :--- | :--- |
| `2.0.x` | Yes |
| `1.0.x` | No |

## Reporting a Vulnerability

**Do not open public GitHub issues or pull requests for security vulnerabilities.**

Report vulnerabilities privately through GitHub Security Advisories:

- <https://github.com/RD-MN/ESP32_HardwareDash/security/advisories/new>

Include as much of the following as possible:

- Affected component (`firmware/`, `host/`, `lhm-bridge/`, `web/`, or `installer/`).
- Exact version (`fw` version / `esp32-hwm-host` version) and environment details.
- Clear reproduction steps or proof-of-concept payload.
- Impact assessment.

## Response Timeline

This is a single-maintainer open-source hobby project, handled on a best-effort basis:

- **Initial acknowledgment:** within **7 days**.
- **Triage & fix coordination:** target **30 days** depending on severity and hardware verification requirements.

## Scope & Trust Boundaries

Reports covering the following components and boundaries are in scope:

- **ESP32 Serial Protocol (`firmware/src/protocol/`):** NDJSON frame parsing, CRC-8/MAXIM validation, LittleFS `/layout.json` / `/config.json` writes, and microSD file access (`sd_ls`, `sd_get`, `sd_wipe`).
- **Host Web Server (`host/src/web/`):** Bound to `127.0.0.1:8787` by default; optional `Allow LAN` (`0.0.0.0:8787`) protected by constant-time `LAN PIN` authentication (`X-Pin` / `?pin=`), config bounds validation (`PUT /api/config`), and SD log download path/size guards.
- **Host Privilege & IPC (`host/src/sensor/`, `lhm-bridge/`, `host/build.rs`):** Release builds request UAC `requireAdministrator` for PawnIO / LibreHardwareMonitor hardware access, communicate with headless `.NET 10` `lhm-bridge` over stdin/stdout, and read `RTSSSharedMemoryV2` bounds-checked via `VirtualQuery`.
