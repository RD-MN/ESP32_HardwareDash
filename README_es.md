# ESP32_HardwareDash

[![Licencia: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![CI](https://github.com/RD-MN/ESP32_HardwareDash/actions/workflows/ci.yml/badge.svg)](https://github.com/RD-MN/ESP32_HardwareDash/actions/workflows/ci.yml)
[![Host Rust](https://img.shields.io/badge/Host-Rust_2021-orange.svg)](host/Cargo.toml)
[![PlatformIO](https://img.shields.io/badge/Firmware-PlatformIO-f5822a.svg)](firmware/platformio.ini)
[![LVGL](https://img.shields.io/badge/LVGL-v9.6%2B-green.svg)](firmware/platformio.ini)
[![Windows x64](https://img.shields.io/badge/Platform-Windows_x64-0078d6.svg)](installer/InstallerScript.iss)

**Idioma:** [English](README.md) | Español

**ESP32 Hardware Monitor** — monitor de hardware independiente para PC pensado para la placa **ESP32-2432S028R** ("Cheap Yellow Display", pantalla TFT ILI9341 de 2.8" 320×240), desarrollado en Rust, `.NET 10` (`LibreHardwareMonitorLib`), C++ (PlatformIO + LVGL 9) y Preact.

---

## Galería Visual

### ESP32 Web UI

![Editor Visual en Vivo (Pantalla 1)](assets/screenshots/webui-screen1-editor.png)

| Display Mirror — Pantalla 2 (Sensores) | Display Mirror — Pantalla 3 (Red) | Explorador de Sensores |
| :---: | :---: | :---: |
| ![Espejo Pantalla 2](assets/screenshots/webui-mirror-screen2.png) | ![Espejo Pantalla 3](assets/screenshots/webui-mirror-screen3.png) | ![Todos los Sensores](assets/screenshots/webui-all-sensors.png) |

| Visor de Logs microSD | Ajustes y Logs SD |
| :---: | :---: |
| ![Visor de Logs](assets/screenshots/webui-log-viewer.png) | ![Ajustes y SD](assets/screenshots/webui-settings-sd.png) |

### Vista en Vivo del Hardware (ESP32-2432S028R)

| Pantalla 1 — Dashboard Principal | Pantalla 2 — Lista de Sensores | Pantalla 3 — Monitor de Red |
| :---: | :---: | :---: |
| ![ESP32 Pantalla 1](assets/screenshots/esp32-live-screen1.jpeg) | ![ESP32 Pantalla 2](assets/screenshots/esp32-live-screen2.jpeg) | ![ESP32 Pantalla 3](assets/screenshots/esp32-live-screen3.jpeg) |

---

## Origen y Evolución

1. **Prototipo:** Comenzó como un script simple en Python consultando el servidor web local de LibreHardwareMonitor y enviando texto plano por puerto serie.
2. **v1.0 (Legado):** Evolucionó con asistencia de IA hacia una aplicación de bandeja en Windows (Python/PyInstaller + `LibreHardwareMonitorLib.dll`), un configurador de slots en Tkinter y una interfaz estática en SquareLine Studio con LVGL 8.
3. **v2.0 (Reescritura desde Cero):** Reconstruido por completo para reducir al mínimo el consumo en PC y permitir edición visual en tiempo real:
   - **Host:** Servicio nativo en Rust (`esp32-hwm-host.exe`, con bloqueo de instancia única) junto a un puente headless `.NET 10` (`lhm-bridge`) que entrega sensores de LibreHardwareMonitor y RAM física sin bloqueo SMBus por stdin/stdout en NDJSON.
   - **Firmware:** Código PlatformIO en C++ con LVGL 9 puro (sin SquareLine Studio), 3 pantallas táctiles, fondos RGB565 en flash + fondos personalizados en SD, fuentes dinámicas `.bin` en LittleFS y registro circular en microSD.
   - **Web UI:** Interfaz Preact embebida en el binario de Rust (puerto `8787`) con espejo en tiempo real, explorador completo de sensores, editor visual de Pantalla 1 y visor de logs SD sin bloqueos.

---

## Características y Arquitectura

- **3 Pantallas Táctiles en el ESP32:** Panel editable (`Pantalla 1`), lista de sensores fijados (`Pantalla 2`, hasta 24 filas) y monitor de red estilo Administrador de Tareas (`Pantalla 3`).
- **Protocolo Serie NDJSON + CRC-8/MAXIM:** Velocidad por defecto de `460800` baudios (soporta `115200` con sincronización dinámica y detección automática alternativa) con autodetección CH340/CP210x/FTDI, handshake `hello`/`hello_ack` y transferencias confirmadas por ACK.
- **Editor Visual en Vivo (Pantalla 1):** Arrastra, redimensiona, ajusta a grilla, vincula sensores con el constructor intuitivo **Display Format** (prefijo, decimales, sufijo, chips de unidad y vista previa), elige tamaños de fuente personalizados (`8–64 px`), estilos **Bold** / *Italic* y fuentes de Windows (rasterizadas a `.bin` LVGL en LittleFS `/fonts/`), configura umbrales de color y usa fondos en flash (`Slate`, `Obsidian Gold`), color sólido o hasta `10` fondos subidos a la microSD (`/bg/*.bin`) hasta 24 widgets, guardando en LittleFS (`/layout.json`).
- **Registro Circular ("Bucle") en microSD de 2 GB y Visor Fluido:** Escribe archivos CSV rotativos de 4 MB con tope de `1800 MB` y `events.log` rotativo de `1 MB`, borrando automáticamente los más antiguos y sin bloquear si no hay tarjeta SD. `Log Viewer` carga los últimos `64 KB` sin interrumpir la telemetría en vivo del ESP32.
- **Retroiluminación y Reposo Controlados por Serie:** Atenúa el PWM y pone el panel ILI9341 en reposo (`DISPOFF`/`SLPIN`) cuando dejan de llegar datos del host, sirviendo como indicador visual de desconexión.

```mermaid
flowchart LR
    LHM["LibreHardwareMonitorLib (.NET 10 lhm-bridge)"] -->|"NDJSON por stdout"| HOST["Daemon Host en Rust (esp32-hwm-host)"]
    HOST <-->|"Serie USB NDJSON + CRC8 (460800 baudios)"| ESP["ESP32-2432S028R (LVGL 9 + LittleFS + microSD)"]
    HOST <-->|"HTTP + WebSocket (127.0.0.1:8787 / LAN)"| WEB["ESP32 Web UI Embebida (Preact)"]
```

---

## Hardware y Pinout ESP32-2432S028R (CYD)

Definido en [`firmware/platformio.ini`](firmware/platformio.ini) y [`firmware/src/config.h`](firmware/src/config.h):

| Subsistema | Interfaz / Driver | Pines GPIO | Notas |
| :--- | :--- | :--- | :--- |
| **Pantalla TFT** | `ILI9341_2_DRIVER` (`HSPI` @ 55 MHz) | `MISO=12`, `MOSI=13`, `SCLK=14`, `CS=15`, `DC=2`, `RST=-1` | `320×240` horizontal (`TFT_ROTATION = 3`) |
| **Retroiluminación** | LEDC PWM (Canal 0, 5 kHz, 8 bits) | `BL=21` (activo en `HIGH`) | Solo por puerto serie (`dim_sec=30`, `off_sec=60`) |
| **Panel Táctil** | `XPT2046` (SPI bit-bang) | `CLK=25`, `CS=33`, `MOSI=32`, `MISO=39`, `IRQ=36` | Separado de `HSPI`/`VSPI` |
| **Ranura microSD** | `SD` (`VSPI` @ 20 MHz) | `SCK=18`, `MISO=19`, `MOSI=23`, `CS=5` | Tarjetas `FAT16` / `FAT32` |

---

## Instalación e Inicio Rápido

### 1. Firmware del ESP32

**Opción A — Binarios Compilados (`ESP32_Firmware_v2.zip`)**

Descomprime `ESP32_Firmware_v2.zip` desde [GitHub Releases](https://github.com/RD-MN/ESP32_HardwareDash/releases) y flashea con `esptool.py` (cambia `COM9` por tu puerto):

```powershell
python -m esptool --chip esp32 --port COM9 --baud 921600 --before default_reset --after hard_reset write_flash -z --flash_mode dio --flash_freq 40m --flash_size 4MB `
  0x1000 bootloader.bin `
  0x8000 partitions.bin `
  0xe000 boot_app0.bin `
  0x10000 firmware.bin
```

**Opción B — Compilar y Subir con PlatformIO**

```powershell
pio run -d firmware -e esp32_2432s028r -t upload
```

Al iniciar, el host busca puertos serie disponibles (priorizando `CH340`, `CP210x`, `FTDI`, `Arduino` y luego puertos USB serie) y valida la placa mediante el handshake `hello` / `hello_ack` (`ESP32-2432S028R`, protocolo `v2`).

### 2. Host en Windows

- **Opción A — Instalador y Actualizador en Sitio (`ESP32_Hardware_Monitor_v2_Setup.exe`, Recomendado):**
  Incluye `esp32-hwm-host.exe` y el runtime autocontenido `.NET 10` de `lhm-bridge` (no requiere instalar `.NET` aparte). Solicita UAC para acceso a PawnIO/sensores, detecta automáticamente instalaciones previas en cualquier unidad o carpeta (registro, proceso activo o tarea programada) para actualizar o reparar sin borrar `config.json`, cierra y relanza la app en ejecución automáticamente, permite iniciar elevado tras instalar y elimina `ESP32HWM_V2_AutoStart` al desinstalar.
- **Opción B — Versión Portable (`ESP32_Hardware_Monitor_v2_Portable_win-x64.zip`):**
  Extrae el zip y ejecuta `esp32-hwm-host.exe` como Administrador. Si colocas un archivo `config.json` junto al ejecutable se usará modo portable; de lo contrario, se guarda en `%APPDATA%\ESP32HardwareMonitor\config.json`.
- **Opción C — Compilar desde el Código Fuente:**
  Clona [`RD-MN/ESP32_HardwareDash`](https://github.com/RD-MN/ESP32_HardwareDash) y ejecuta [`tools/build_release.ps1`](tools/build_release.ps1) (requiere Node.js/npm, `.NET 10 SDK`, Rust + MSVC, PlatformIO e Inno Setup 6 `ISCC.exe`):
  ```powershell
  git clone https://github.com/RD-MN/ESP32_HardwareDash.git
  cd ESP32_HardwareDash
  .\tools\build_release.ps1
  ```
  Genera `dist/installer/ESP32_Hardware_Monitor_v2_Setup.exe`, `dist/ESP32_Hardware_Monitor_v2_Portable_win-x64.zip` y `dist/ESP32_Firmware_v2.zip`.

---

## Guía de Uso

### Navegación de 3 Pantallas en el ESP32

- **Cambiar Pantalla:** Desliza horizontalmente hacia izquierda o derecha (`1 ↔ 2 ↔ 3` cíclico) o toca cualquiera de los 3 puntos inferiores.
- **Pantalla 1 (Dashboard Principal):** Widgets editables (etiquetas, arcos, barras, sparklines, reloj, paneles) sincronizados desde la Web UI.
- **Pantalla 2 (Sensores Clave):** Lista desplazable de hasta 24 sensores fijados (`cpu_percent`, `cpu_temp`, `cpu_watt`, `gpu_*`, `fps`, `ram_used`, `vram_used`, `cpu_rpm`, `case_rpm` por defecto).
- **Pantalla 3 (Monitor de Red):** Tarjetas de descarga y subida con velocidad actual, pico máximo, nombre del adaptador y gráfica histórica de 60 puntos.
- **Aviso por Retroiluminación:** Tocar la pantalla **no** la despierta. Tras `30s` sin paquetes válidos baja al `15%`, y tras `60s` se apaga y el panel entra en reposo (`DISPOFF`/`SLPIN`) hasta que vuelva la telemetría serie.

### Bandeja de Windows y ESP32 Web UI (`http://127.0.0.1:8787`)

- **Clic izquierdo** en el icono de bandeja para abrir `http://127.0.0.1:8787`.
- **Clic derecho** para abrir el menú (`Open ESP32 Web UI`, estado del dispositivo, `Refresh Rate`, `Run at Startup` sin prompt UAC vía Programador de Tareas, y `Exit`).

Pestañas de la Web UI:

1. **Mirror:** Espejo en escala 1× / 2× / 3× sincronizado en ambos sentidos con la pantalla física (`scr`), junto con un resumen semántico del dispositivo (`Serial Port`, `Firmware`, `SD Card`, `Layout`).
2. **Sensors:** Lista completa de LibreHardwareMonitor ordenada con **CPU** y **GPU** al principio, filtro de búsqueda, botón `Copy Key` y `Pin` para fijar filas en Pantalla 2. En pantallas estrechas se adapta a filas compactas de 2 columnas.
3. **Editor:** Editor visual con ajuste a grilla (`1/4/8 px`), barra de widgets (`Label`, `Arc`, `Bar`, `Sparkline`, `Clock`, `Panel`, máx. 24), constructor intuitivo **Display Format** (prefijo, decimales, sufijo, chips de unidad, vista previa y plantilla avanzada colapsable), tamaños de fuente personalizados (`8–64 px`), catálogo de fuentes de Windows + estilos **B** / *I* sincronizados a LittleFS (`/fonts/`, hasta `160 KB` por fuente), previsualización en vivo (`150 ms`), fondos integrados (`Slate`, `Obsidian Gold`), color sólido, hasta `10` fondos personalizados en microSD (`Cover` / `Contain`), `Reset Default` y `Save to ESP32`.
4. **Logs:** Permite elegir entre `Telemetry` (`log_*.csv`) y `Events` (`events.log` / `events.prev.log`), carga los últimos `64 KB` de forma rápida (con botón **Load Full File** si está recortado), incluye descarga directa (`Download CSV` / `Download Log`), muestra tablas formateadas con fecha/hora local y actualiza incrementos cada **5 segundos** sin congelar la pantalla del ESP32.
5. **Settings:** Ajustes unificados de hardware (`Serial & Polling` y `Backlight & System` bajo una sola barra `Save Settings`: puerto COM mostrando puertos desconectados como `(offline)`, baudios `460800` / `115200`, frecuencia de sondeo, adaptador/unidad de red, tiempos/brillo de retroiluminación, intervalo de SD, `Allow LAN` con `LAN PIN` de 4–8 dígitos y bloqueo tras 5 intentos, y `Run on Startup`), tarjeta **Appearance** (5 temas mate: `Slate Dark`, `Clean Light`, `Obsidian Gold`, `Nord Graphite`, `High Contrast`, `Table Density`, `Corners`, fondo personalizado de la Web UI con `Background Dim` y `Box Opacity`, y `Reset Appearance`) y **SD Card Maintenance** (`Wipe SD Card`).

### Registro Circular en microSD

- Usa una tarjeta microSD (probada hasta `2 GB`) formateada en **`FAT16`** o **`FAT32`**.
- Guarda muestras cada `sd_sec` (`5s` por defecto) en `/logs/telemetry/log_000001.csv` usando un buffer de 4 KB con volcado cada `3584` bytes o `10s`.
- Rota archivos cada `4 MB` y borra automáticamente los `log_*.csv` más antiguos al alcanzar `1800 MB`.
- Los eventos del firmware se guardan en `/logs/events.log` (rotando a `events.prev.log` al llegar a `1 MB`).
- Los fondos personalizados en SD se guardan en `/bg/*.bin` (`320×240` RGB565), fuera de `/logs/`, para que la rotación nunca los borre; **Wipe SD Card** elimina todo (incluido `/bg/`), limpia las vistas previas en caché y restablece el fondo activo a `Obsidian Gold`.
- Si no hay tarjeta microSD insertada, el sistema continúa funcionando normalmente sin bloqueos.

---

## Solución de Problemas

| Síntoma | Causa Probable | Solución |
| :--- | :--- | :--- |
| **ESP32 aparece `Offline` / sin puerto COM** | Falta driver USB-UART o baudios distintos (`460800` por defecto vs `115200`) | Instala el driver CH340/CP210x, revisa el puerto COM en el Administrador de Dispositivos o selecciónalo en `Settings`. |
| **Temperatura o vatios de CPU en `0` / ausentes** | Sin privilegios de Administrador o driver PawnIO bloqueado | Ejecuta `esp32-hwm-host.exe` como Administrador (la versión release incluye manifiesto `requireAdministrator`). |
| **La pantalla se atenúa o apaga con el PC encendido** | Host cerrado, cable USB desconectado o corte serie | Comportamiento de aviso esperado; verifica el estado en la bandeja del sistema y el cable USB. |
| **Otro dispositivo en la red no abre la Web UI** | `Allow LAN` desactivado, falta reinicio o Firewall de Windows bloqueando TCP `8787` | Activa `Allow LAN`, reinicia la app host y permite el puerto TCP `8787` en Windows Defender Firewall. |
| **La microSD figura sin montar (`sd_ok: false`)** | Tarjeta en `exFAT` / `NTFS`, mal insertada o sin tarjeta | Formatea la tarjeta en `FAT32` (unidad de asignación de 32 KB) y vuelve a insertarla. |

---

## Desarrollo Asistido por IA y Verificación

### Desarrollo y Revisiones de Código

Desarrollé este proyecto junto con **Google Antigravity** para programación agéntica asistida por IA. Ni todo el código ni todo el diseño provienen únicamente de IA ni únicamente de escritura manual.

También completé dos rondas de revisiones de código independientes asistidas por IA usando sistemas distintos y apliqué los cambios que decidí corregir. Esas pasadas fueron revisiones asistidas por IA, no auditorías formales de seguridad, pruebas de penetración ni garantías de corrección.

### Comprobaciones Automáticas en CI

El flujo de GitHub Actions en [`.github/workflows/ci.yml`](.github/workflows/ci.yml) se ejecuta en cada push y pull request hacia `main`:

- **Web UI (`ubuntu-latest`):** `npm --prefix web ci`, `npm --prefix web run typecheck`, `npm --prefix web run build`
- **Host Rust (`windows-latest`):** `cargo test --manifest-path host/Cargo.toml`, `cargo clippy --manifest-path host/Cargo.toml --all-targets -- -D warnings`
- **Puente .NET (`windows-latest`):** `dotnet build lhm-bridge/LhmBridge.csproj -c Release`
- **Firmware y esquemas (`ubuntu-latest`):** `python tools/test_assets_and_schemas.py`, `pio test -d firmware -e native`, `pio run -d firmware -e esp32_2432s028r`

CI no ejecuta pruebas end-to-end en navegador, sondeo real de sensores en `lhm-bridge`, ejecución del instalador de Windows ni pruebas sobre hardware físico ESP32.

### Pruebas Manuales (`v2.0.6`–`v2.0.8`)

**Entorno de prueba:** `Windows 11 Pro` (compilación `26300`), `ESP32-2432S028R` de un solo USB-C (táctil resistivo), microSD de `2 GB` en FAT32 y `460800` baudios (con prueba de ida y vuelta a `115200` en `v2.0.7`).

En ese entorno, probé y verifiqué:

- Flasheo del firmware al ESP32 y salida de pantalla.
- Las tres pantallas del ESP32, navegación táctil resistiva y reposo/reactivación de pantalla por serie.
- Todas las pestañas de la Web UI (`Mirror`, `Sensors`, `Editor`, `Logs`, `Settings`) en `1280×900` y `390×844` sin errores HTTP ni desbordamiento horizontal (`Mirror` escala dentro de la tarjeta y `Sensors` usa filas compactas de 2 columnas en móvil).
- En `v2.0.8`, los 5 temas mate (manteniendo `DisplayCanvas` oscuro en `Clean Light`), `Table Density` (`Comfortable` / `Compact`), `Corners` (`Sharp` / `Rounded` / `Soft`), carga de fondo personalizado para la Web UI, `Background Dim`, `Box Opacity`, persistencia al recargar, `Clear` y `Reset Appearance`.
- Edición en `Editor` para mover elementos, editar etiquetas y cambiar fuentes y fondos; en `v2.0.7`, verifiqué el selector `SensorPicker` agrupado por componente (valores en vivo, búsqueda, `Escape`), vista previa en vivo con una clave de 55 caracteres en `+ Bar`, estabilidad de `IntInput` durante ticks de telemetría y validación inline de `Min >= Max`.
- Persistencia de diseños, fuentes, fondos y ajustes tras reiniciar el host y apagar/encender el ESP32.
- Lecturas de sensores en vivo (el ESP32 muestra un valor de FPS, aunque no se verificó por separado si proviene exactamente de RTSS) y recuperación tras desconectar/reconectar USB, reiniciar el host y reiniciar el ESP32.
- Cambio de ida y vuelta `460800` ↔ `115200` baudios reconectando correctamente (`~4 s` por sentido) con telemetría en vivo continua.
- Registro en microSD, visor de logs, comportamiento ante tarjeta ausente o ilegible y `Wipe SD Card`.
- Acceso LAN, protección por PIN (incluida la corrección de `v2.0.8` para que las peticiones sin PIN no consuman el bloqueo tras 5 intentos) y acceso solo local con `Allow LAN` desactivado.
- `Run at Startup`.
- Instalador de Windows, actualización en sitio conservando ajustes, desinstalación y `ESP32_Hardware_Monitor_v2_Portable_win-x64.zip`.

### Problemas Conocidos y Límites de Verificación

No se observaron problemas críticos abiertos en la revisión de `v2.0.8`. Los problemas previos de `v2.0.6` (pantalla negra en `115200` baudios y asociación de sensores / min-max en Screen 1 Editor) quedaron corregidos en `v2.0.7`, y el bloqueo prematuro del PIN LAN quedó corregido en `v2.0.8`.

**No probado en esta pasada:**

- Rotación circular completa de `1800 MB` en microSD y pruebas de larga duración / desbordamiento de `millis()` a los `49.7` días.
- Confirmación independiente de que el FPS mostrado provenga específicamente de memoria compartida de RTSS.
- Otras versiones de Windows (como Windows 10) u otras revisiones de `ESP32-2432S028R` y variantes de ESP32.

---

## Aviso, Contribución y Licencias

> **Proyecto Hobby:** Desarrollado y mantenido como proyecto open-source personal con asistencia de IA y pruebas sobre hardware físico `ESP32-2432S028R`. Se entrega tal cual, sin garantías; revisa y prueba antes de depender de él para alertas térmicas.

- **Contribuir:** Consulta [`CONTRIBUTING.md`](CONTRIBUTING.md) para requisitos de compilación y guía de PRs.
- **Historial de Cambios:** Consulta [`CHANGELOG.md`](CHANGELOG.md) para ver el detalle desde `v2.0.8` hasta `v1.0.0`.
- **Licencia del Proyecto:** [`MIT License`](LICENSE) © 2026 RD-MN.
- **Licencias de Terceros:** Consulta [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) (`LibreHardwareMonitorLib` MPL-2.0, `LVGL` MIT, `arduino-esp32` LGPL-2.1, `TFT_eSPI`, `ArduinoJson`, crates Rust y paquetes Preact).
