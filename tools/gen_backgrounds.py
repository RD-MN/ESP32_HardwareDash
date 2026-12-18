#!/usr/bin/env python3
"""Convert wallpapers into 320x240 JPEGs and LVGL 9 RGB565 C arrays."""

import argparse
import shutil
from pathlib import Path
from PIL import Image

TARGET_W = 320
TARGET_H = 240
REPO_ROOT = Path(__file__).resolve().parent.parent
ASSETS_BG_DIR = REPO_ROOT / "assets" / "backgrounds"
FW_ASSETS_DIR = REPO_ROOT / "firmware" / "src" / "assets"
WEB_BG_DIR = REPO_ROOT / "web" / "public" / "backgrounds"

PRESETS = ("slate", "obsidian_gold")


def center_crop_resize(src_path: Path) -> Image.Image:
    with Image.open(src_path) as img:
        rgb = img.convert("RGB")
        w, h = rgb.size
        target_ratio = TARGET_W / TARGET_H
        src_ratio = w / h
        if src_ratio > target_ratio:
            new_w = int(round(h * target_ratio))
            left = (w - new_w) // 2
            box = (left, 0, left + new_w, h)
        else:
            new_h = int(round(w / target_ratio))
            top = (h - new_h) // 2
            box = (0, top, w, top + new_h)
        cropped = rgb.crop(box)
        return cropped.resize((TARGET_W, TARGET_H), Image.Resampling.LANCZOS)


def to_rgb565_bytes(img: Image.Image) -> bytes:
    out = bytearray(TARGET_W * TARGET_H * 2)
    idx = 0
    pixels = img.get_flattened_data() if hasattr(img, "get_flattened_data") else img.getdata()
    for r, g, b in pixels:
        val = ((r & 0xF8) << 8) | ((g & 0xFC) << 3) | (b >> 3)
        out[idx] = val & 0xFF
        out[idx + 1] = (val >> 8) & 0xFF
        idx += 2
    return bytes(out)


def write_lvgl_c_array(name: str, data: bytes, out_path: Path) -> None:
    symbol = f"bg_{name}"
    map_name = f"{symbol}_map"
    lines = [
        '#include "backgrounds.h"',
        "",
        f"static const uint8_t {map_name}[{len(data)}] = {{",
    ]
    for i in range(0, len(data), 16):
        chunk = ", ".join(f"0x{b:02x}" for b in data[i : i + 16])
        lines.append(f"    {chunk},")
    lines.extend(
        [
            "};",
            "",
            f"const lv_image_dsc_t {symbol} = {{",
            "    .header = {",
            "        .magic = LV_IMAGE_HEADER_MAGIC,",
            "        .cf = LV_COLOR_FORMAT_RGB565,",
            "        .flags = 0,",
            f"        .w = {TARGET_W},",
            f"        .h = {TARGET_H},",
            f"        .stride = {TARGET_W * 2},",
            "        .reserved_2 = 0,",
            "    },",
            f"    .data_size = sizeof({map_name}),",
            f"    .data = {map_name},",
            "    .reserved = NULL,",
            "};",
            "",
        ]
    )
    out_path.write_text("\n".join(lines), encoding="utf-8")


def write_header(out_path: Path) -> None:
    lines = [
        "#ifndef BACKGROUNDS_H",
        "#define BACKGROUNDS_H",
        "",
        "#include <lvgl.h>",
        "#include <stdint.h>",
        "",
        "#ifdef __cplusplus",
        'extern "C" {',
        "#endif",
        "",
    ]
    for name in PRESETS:
        lines.append(f"extern const lv_image_dsc_t bg_{name};")
    lines.extend(["", "#ifdef __cplusplus", "}", "#endif", "", "#endif // BACKGROUNDS_H", ""])
    out_path.write_text("\n".join(lines), encoding="utf-8")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--import-slate", type=Path, help="Source image to import as slate.jpg")
    parser.add_argument("--import-obsidian", type=Path, help="Source image to import as obsidian_gold.jpg")
    args = parser.parse_args()

    ASSETS_BG_DIR.mkdir(parents=True, exist_ok=True)
    FW_ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    WEB_BG_DIR.mkdir(parents=True, exist_ok=True)

    explicit_imports = {
        "slate": args.import_slate,
        "obsidian_gold": args.import_obsidian,
    }

    write_header(FW_ASSETS_DIR / "backgrounds.h")

    for name, import_src in explicit_imports.items():
        jpg_out = ASSETS_BG_DIR / f"{name}.jpg"
        if import_src is not None:
            if not import_src.exists():
                raise FileNotFoundError(f"Missing source image for '{name}': {import_src}")
            resized = center_crop_resize(import_src)
            resized.save(jpg_out, format="JPEG", quality=92, optimize=True)
        else:
            if not jpg_out.exists():
                raise FileNotFoundError(f"Missing existing image for '{name}': {jpg_out}")
            with Image.open(jpg_out) as existing:
                resized = existing.convert("RGB")
                if resized.size != (TARGET_W, TARGET_H):
                    resized = center_crop_resize(jpg_out)
        shutil.copy2(jpg_out, WEB_BG_DIR / f"{name}.jpg")
        rgb565 = to_rgb565_bytes(resized)
        c_out = FW_ASSETS_DIR / f"bg_{name}.c"
        write_lvgl_c_array(name, rgb565, c_out)
        print(f"Generated {name}: {jpg_out.name} ({TARGET_W}x{TARGET_H}), {c_out.name} ({len(rgb565)} bytes)")


if __name__ == "__main__":
    main()
