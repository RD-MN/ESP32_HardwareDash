# ESP32 Hardware Monitor

Standalone PC hardware monitor targeting the **ESP32-2432S028R** (320×240 ILI9341 TFT), rebuilt from the ground up for minimal host resource usage and live customization.

## Planned Architecture (v2)

- **Firmware:** PlatformIO (C++ + pure LVGL 9, no SquareLine Studio)
- **Host Agent:** Lightweight Rust Windows daemon for hardware sensor collection and USB-serial communication
- **Web UI:** Embedded web interface for live ESP32 display mirroring, full system sensor inspection, and live display layout editing

## License

Licensed under the [MIT License](LICENSE).
