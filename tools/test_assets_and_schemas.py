#!/usr/bin/env python3
"""Verify background assets, default Screen 1 layout schema, and CRC8-MAXIM parity."""

import json
import re
from pathlib import Path
from PIL import Image

REPO_ROOT = Path(__file__).resolve().parent.parent


def crc8_maxim(data: bytes) -> int:
    crc = 0x00
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = ((crc >> 1) ^ 0x8C) if (crc & 0x01) else (crc >> 1)
    return crc


def test_backgrounds() -> None:
    for name in ("slate", "obsidian_gold"):
        jpg = REPO_ROOT / "assets" / "backgrounds" / f"{name}.jpg"
        assert jpg.exists(), f"Missing {jpg}"
        with Image.open(jpg) as im:
            assert im.size == (320, 240), f"{jpg} size {im.size} != (320, 240)"

        web_jpg = REPO_ROOT / "web" / "public" / "backgrounds" / f"{name}.jpg"
        assert web_jpg.exists(), f"Missing {web_jpg}"
        assert web_jpg.read_bytes() == jpg.read_bytes(), f"{web_jpg} differs from {jpg}"

        c_file = REPO_ROOT / "firmware" / "src" / "assets" / f"bg_{name}.c"
        text = c_file.read_text(encoding="utf-8")
        assert f"bg_{name}_map[153600]" in text
        assert "LV_IMAGE_HEADER_MAGIC" in text
        assert "LV_COLOR_FORMAT_RGB565" in text
        hex_count = len(re.findall(r"0x[0-9a-fA-F]{2}", text))
        assert hex_count == 153600, f"{c_file} byte count {hex_count} != 153600"


def test_default_layout_seed() -> None:
    cpp = (REPO_ROOT / "firmware" / "src" / "storage" / "storage_manager.cpp").read_text(encoding="utf-8")
    m = re.search(r'R"JSON\((.*?)\)JSON"', cpp, re.DOTALL)
    assert m, "Could not locate DEFAULT_LAYOUT_JSON in storage_manager.cpp"
    layout = json.loads(m.group(1))

    rs = (REPO_ROOT / "host" / "src" / "protocol.rs").read_text(encoding="utf-8")
    rm = re.search(r'pub fn default_v1_layout\(\) -> Layout \{.*?r##"(.*?)"##', rs, re.DOTALL)
    assert rm, "Could not locate default_v1_layout() JSON in host/src/protocol.rs"
    rust_layout = json.loads(rm.group(1))
    assert layout == rust_layout, "Firmware DEFAULT_LAYOUT_JSON and Rust default_v1_layout() differ"

    assert layout["bg"] in ("none", "slate", "obsidian_gold")
    widgets = layout["widgets"]
    assert 1 <= len(widgets) <= 24
    allowed_types = {"label", "arc", "bar", "sparkline", "clock", "panel"}
    allowed_fonts = {12, 14, 16, 18, 20, 22, 28, 36}

    for w in widgets:
        assert w["type"] in allowed_types
        if "font" in w:
            assert w["font"] in allowed_fonts
        assert 0 <= w["x"] and w["x"] + w["w"] <= 320, f"X out of bounds: {w}"
        assert 0 <= w["y"] and w["y"] + w["h"] <= 226, f"Y overlaps page dots: {w}"


def test_crc8_vectors() -> None:
    assert crc8_maxim(b"") == 0x00
    assert crc8_maxim(b"123456789") == 0xA1
    sample = b'{"t":"scr","id":2}'
    assert crc8_maxim(sample) == 0x1E


if __name__ == "__main__":
    test_backgrounds()
    test_default_layout_seed()
    test_crc8_vectors()
    print("ALL ASSET & SCHEMA CHECKS PASSED")
