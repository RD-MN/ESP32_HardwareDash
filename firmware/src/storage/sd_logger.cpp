#include "sd_logger.h"
#include "sd_filename.h"
#include <Arduino.h>
#include <SD.h>
#include <SPI.h>
#include <new>
#include <stdio.h>
#include <string.h>

namespace {
SPIClass g_sd_spi(VSPI);
File g_bg_tx_file;
File g_sd_read_file;
constexpr const char* LOG_ROOT = "/logs";
constexpr const char* TELEM_DIR = "/logs/telemetry";
constexpr const char* EVENTS_PATH = "/logs/events.log";
constexpr const char* EVENTS_PREV_PATH = "/logs/events.prev.log";
constexpr const char* BG_DIR = "/bg";
constexpr const char* BG_TMP_PATH = "/bg/_upload.tmp";
constexpr uint8_t MAX_SD_BGS = 10;
constexpr uint32_t BG_BIN_SIZE = 153612U;
constexpr const char* CSV_HEADER =
    "unix_ts,cpu_pct,cpu_temp,cpu_w,gpu_pct,gpu_temp,gpu_w,fps,ram_mb,vram_mb,net_down_bps,net_up_bps\n";

bool strip_bin_ext_safe(const char* raw_name, char* out, size_t out_len) {
    if (!raw_name || out_len == 0) return false;
    const char* base = strrchr(raw_name, '/');
    base = base ? base + 1 : raw_name;
    size_t len = strlen(base);
    if (len <= 4 || strcmp(base + len - 4, ".bin") != 0) return false;
    size_t stem_len = len - 4;
    if (stem_len >= out_len) return false;
    memcpy(out, base, stem_len);
    out[stem_len] = '\0';
    return is_safe_asset_name(out);
}

void chunk_path(uint32_t idx, char* out, size_t len) {
    snprintf(out, len, "%s/log_%06lu.csv", TELEM_DIR, static_cast<unsigned long>(idx));
}

bool parse_chunk_index(const char* name, uint32_t& idx_out) {
    return parse_sd_chunk_index(name, idx_out);
}
} // namespace

void SdRingLogger::update_quota() {
    uint64_t card_bytes = SD.totalBytes();
    if (card_bytes > 0) {
        uint64_t safe_cap = (card_bytes * 85ULL) / 100ULL;
        quota_bytes_ = safe_cap < SD_QUOTA_BYTES ? safe_cap : SD_QUOTA_BYTES;
    } else {
        quota_bytes_ = SD_QUOTA_BYTES;
    }
}

bool SdRingLogger::init() {
    g_sd_spi.begin(SD_SCK, SD_MISO, SD_MOSI, SD_CS);
    if (!SD.begin(SD_CS, g_sd_spi, SD_SPI_FREQ)) {
        sd_ok_ = false;
        return false;
    }
    sd_ok_ = true;
    flush_fail_count_ = 0;

    update_quota();

    if (!SD.exists(LOG_ROOT)) SD.mkdir(LOG_ROOT);
    if (!SD.exists(TELEM_DIR)) SD.mkdir(TELEM_DIR);

    scan_existing();
    ensure_active_chunk();
    last_flush_ms_ = millis();
    return true;
}

void SdRingLogger::scan_existing() {
    min_idx_ = UINT32_MAX;
    max_idx_ = 0;
    total_bytes_ = 0;
    active_size_ = 0;

    File dir = SD.open(TELEM_DIR);
    if (!dir || !dir.isDirectory()) {
        if (dir) dir.close();
        min_idx_ = 1;
        max_idx_ = 1;
        return;
    }

    File entry = dir.openNextFile();
    while (entry) {
        if (!entry.isDirectory()) {
            uint32_t idx = 0;
            if (parse_chunk_index(entry.name(), idx)) {
                uint32_t sz = entry.size();
                total_bytes_ += sz;
                if (idx < min_idx_) min_idx_ = idx;
                if (idx > max_idx_) {
                    max_idx_ = idx;
                    active_size_ = sz;
                }
            }
        }
        entry.close();
        entry = dir.openNextFile();
    }
    dir.close();

    if (max_idx_ == 0) {
        min_idx_ = 1;
        max_idx_ = 1;
        active_size_ = 0;
    }
}

void SdRingLogger::enforce_quota(uint32_t needed_bytes) {
    uint16_t misses = 0;
    bool rescanned = false;
    while ((total_bytes_ + needed_bytes > quota_bytes_) && (min_idx_ < max_idx_)) {
        char path[48];
        chunk_path(min_idx_, path, sizeof(path));
        if (SD.exists(path)) {
            misses = 0;
            File f = SD.open(path, FILE_READ);
            uint32_t sz = f ? f.size() : 0;
            if (f) f.close();
            if (SD.remove(path)) {
                total_bytes_ = (total_bytes_ >= sz) ? (total_bytes_ - sz) : 0;
            }
        } else if (++misses >= 64 && !rescanned) {
            // Jump sparse gaps in chunk indices without linear scanning
            rescanned = true;
            scan_existing();
            misses = 0;
            continue;
        }
        min_idx_++;
    }
}

void SdRingLogger::ensure_active_chunk() {
    char path[48];
    chunk_path(max_idx_, path, sizeof(path));
    if (!SD.exists(path)) {
        enforce_quota(SD_CHUNK_MAX_BYTES);
        File f = SD.open(path, FILE_WRITE);
        if (f) {
            size_t n = f.print(CSV_HEADER);
            f.close();
            active_size_ = static_cast<uint32_t>(n);
            total_bytes_ += active_size_;
        }
    }
}

void SdRingLogger::rotate_chunk() {
    max_idx_++;
    active_size_ = 0;
    ensure_active_chunk();
}

void SdRingLogger::append_telemetry(const SdTelemetrySample& s, uint32_t now_ms) {
    if (!sd_ok_) return;

    char row[144];
    int len = snprintf(
        row, sizeof(row),
        "%lu,%u,%.1f,%u,%u,%.1f,%u,%u,%lu,%lu,%lu,%lu\n",
        static_cast<unsigned long>(s.unix_ts),
        s.cpu_pct, s.cpu_temp, s.cpu_w,
        s.gpu_pct, s.gpu_temp, s.gpu_w,
        s.fps,
        static_cast<unsigned long>(s.ram_mb),
        static_cast<unsigned long>(s.vram_mb),
        static_cast<unsigned long>(s.net_down_bps),
        static_cast<unsigned long>(s.net_up_bps));
    if (len <= 0 || static_cast<size_t>(len) >= sizeof(row)) return;

    if (ram_len_ + static_cast<size_t>(len) >= sizeof(ram_buf_)) {
        flush();
    }
    memcpy(ram_buf_ + ram_len_, row, static_cast<size_t>(len));
    ram_len_ += static_cast<size_t>(len);

    if (ram_len_ >= SD_FLUSH_BYTES) {
        flush();
        last_flush_ms_ = now_ms;
    }
}

void SdRingLogger::close_read_cache() {
    if (g_sd_read_file) {
        g_sd_read_file.close();
    }
    read_path_[0] = '\0';
    read_pos_ = 0;
    read_size_ = 0;
    read_last_ms_ = 0;
}

void SdRingLogger::tick_flush(uint32_t now_ms) {
    if (g_sd_read_file && (now_ms - read_last_ms_ >= 5000UL)) {
        close_read_cache();
    }
    if (!sd_ok_ || ram_len_ == 0) return;
    if (now_ms - last_flush_ms_ >= SD_FLUSH_MS) {
        flush();
        last_flush_ms_ = now_ms;
    }
}

void SdRingLogger::flush() {
    if (!sd_ok_ || ram_len_ == 0) return;
    close_read_cache();

    if (active_size_ + ram_len_ > SD_CHUNK_MAX_BYTES) {
        rotate_chunk();
    }

    char path[48];
    chunk_path(max_idx_, path, sizeof(path));
    File f = SD.open(path, FILE_APPEND);
    if (!f) {
        if (++flush_fail_count_ >= 3) {
            sd_ok_ = false;
            ram_len_ = 0;
        }
        return;
    }

    size_t written = f.write(reinterpret_cast<const uint8_t*>(ram_buf_), ram_len_);
    f.close();
    active_size_ += static_cast<uint32_t>(written);
    total_bytes_ += static_cast<uint32_t>(written);

    if (written == ram_len_) {
        ram_len_ = 0;
        flush_fail_count_ = 0;
    } else if (written > 0) {
        size_t rem = ram_len_ - written;
        memmove(ram_buf_, ram_buf_ + written, rem);
        ram_len_ = rem;
        flush_fail_count_++;
    } else {
        if (++flush_fail_count_ >= 3) {
            sd_ok_ = false;
            ram_len_ = 0;
        }
    }
}

void SdRingLogger::log_event(const char* level, const char* msg, uint32_t unix_ts) {
    if (!sd_ok_) return;
    close_read_cache();
    if (SD.exists(EVENTS_PATH)) {
        File chk = SD.open(EVENTS_PATH, FILE_READ);
        uint32_t sz = chk ? chk.size() : 0;
        if (chk) chk.close();
        if (sz >= SD_EVENTS_MAX_BYTES) {
            if (SD.exists(EVENTS_PREV_PATH)) SD.remove(EVENTS_PREV_PATH);
            SD.rename(EVENTS_PATH, EVENTS_PREV_PATH);
        }
    }
    File f = SD.open(EVENTS_PATH, FILE_APPEND);
    if (f) {
        f.printf("[%lu] [%s] %s\n", static_cast<unsigned long>(unix_ts), level, msg);
        f.close();
    }
}

bool SdRingLogger::is_safe_filename(const char* name) {
    return is_safe_sd_filename(name);
}

bool SdRingLogger::list_logs(JsonArray out) {
    if (!sd_ok_) return false;
    flush();

    if (SD.exists(EVENTS_PATH)) {
        File f = SD.open(EVENTS_PATH, FILE_READ);
        if (f) {
            JsonObject obj = out.add<JsonObject>();
            obj["n"] = "events.log";
            obj["b"] = f.size();
            f.close();
        }
    }
    if (SD.exists(EVENTS_PREV_PATH)) {
        File f = SD.open(EVENTS_PREV_PATH, FILE_READ);
        if (f) {
            JsonObject obj = out.add<JsonObject>();
            obj["n"] = "events.prev.log";
            obj["b"] = f.size();
            f.close();
        }
    }

    File dir = SD.open(TELEM_DIR);
    if (!dir || !dir.isDirectory()) {
        if (dir) dir.close();
        return true;
    }
    File entry = dir.openNextFile();
    while (entry) {
        if (!entry.isDirectory()) {
            const char* base = strrchr(entry.name(), '/');
            base = base ? base + 1 : entry.name();
            JsonObject obj = out.add<JsonObject>();
            obj["n"] = base;
            obj["b"] = entry.size();
        }
        entry.close();
        entry = dir.openNextFile();
    }
    dir.close();
    return true;
}

int SdRingLogger::read_chunk(const char* filename, uint32_t offset, uint32_t tail_bytes,
                               uint8_t* out_buf, size_t max_len,
                               uint32_t& actual_off_out, uint32_t& file_size_out) {
    actual_off_out = offset;
    file_size_out = 0;
    if (!sd_ok_ || !is_safe_filename(filename)) return -1;

    char path[64];
    if (strcmp(filename, "events.log") == 0 || strcmp(filename, "events.prev.log") == 0) {
        snprintf(path, sizeof(path), "%s/%s", LOG_ROOT, filename);
    } else {
        snprintf(path, sizeof(path), "%s/%s", TELEM_DIR, filename);
    }

    bool reuse = g_sd_read_file && strcmp(read_path_, path) == 0 && tail_bytes == 0 && offset == read_pos_;
    if (!reuse) {
        close_read_cache();
        flush();

        g_sd_read_file = SD.open(path, FILE_READ);
        if (!g_sd_read_file || g_sd_read_file.isDirectory()) {
            close_read_cache();
            return -1;
        }
        strlcpy(read_path_, path, sizeof(read_path_));
        read_size_ = g_sd_read_file.size();

        uint32_t eff_off = offset;
        if (offset == 0 && tail_bytes > 0 && read_size_ > tail_bytes) {
            eff_off = read_size_ - tail_bytes;
            if (!g_sd_read_file.seek(eff_off)) {
                close_read_cache();
                return -1;
            }
            // Align to the next complete CSV/event row after the tail jump.
            uint8_t scan[256];
            int sr = g_sd_read_file.read(scan, sizeof(scan));
            if (sr > 0) {
                for (int i = 0; i < sr; ++i) {
                    if (scan[i] == '\n') {
                        eff_off += static_cast<uint32_t>(i + 1);
                        break;
                    }
                }
            }
            if (eff_off < read_size_ && !g_sd_read_file.seek(eff_off)) {
                close_read_cache();
                return -1;
            }
        } else if (eff_off > 0 && eff_off < read_size_) {
            if (!g_sd_read_file.seek(eff_off)) {
                close_read_cache();
                return -1;
            }
        }
        read_pos_ = eff_off;
    }

    actual_off_out = read_pos_;
    file_size_out = read_size_;
    if (read_pos_ >= read_size_) {
        close_read_cache();
        return 0;
    }

    int n = g_sd_read_file.read(out_buf, max_len);
    read_last_ms_ = millis();
    if (n <= 0) {
        close_read_cache();
        return n;
    }
    read_pos_ += static_cast<uint32_t>(n);
    if (read_pos_ >= read_size_) {
        close_read_cache();
    }
    return n;
}

namespace {
constexpr size_t WIPE_BATCH_CAP = 16;

bool format_child_path(const char* dir_path, const char* base, char* out, size_t out_len) {
    int n = (strcmp(dir_path, "/") == 0)
                ? snprintf(out, out_len, "/%s", base)
                : snprintf(out, out_len, "%s/%s", dir_path, base);
    return n > 0 && static_cast<size_t>(n) < out_len;
}

bool wipe_dir_recursive(const char* dir_path, uint8_t depth, char (*file_batch)[160], size_t batch_cap) {
    if (depth > 6) return false;

    for (uint16_t iter = 0; iter < 4096; ++iter) {
        File dir = SD.open(dir_path);
        if (!dir || !dir.isDirectory()) {
            if (dir) dir.close();
            return false;
        }

        size_t batch_count = 0;
        char single_file[160]{};
        char subdir[160]{};
        bool subdir_found = false;

        while (true) {
            File entry = dir.openNextFile();
            if (!entry) break;
            const char* raw_name = entry.name();
            const char* base = strrchr(raw_name, '/');
            base = base ? base + 1 : raw_name;
            bool is_dir = entry.isDirectory();
            entry.close();

            if (!base[0] || strcmp(base, ".") == 0 || strcmp(base, "..") == 0) {
                continue;
            }
            if (is_dir) {
                if (!subdir_found && batch_count == 0) {
                    if (!format_child_path(dir_path, base, subdir, sizeof(subdir))) {
                        dir.close();
                        return false;
                    }
                    subdir_found = true;
                    break;
                }
            } else if (file_batch && batch_cap > 0) {
                if (!format_child_path(dir_path, base, file_batch[batch_count], sizeof(file_batch[0]))) {
                    dir.close();
                    return false;
                }
                batch_count++;
                if (batch_count >= batch_cap) {
                    break;
                }
            } else {
                if (!format_child_path(dir_path, base, single_file, sizeof(single_file))) {
                    dir.close();
                    return false;
                }
                break;
            }
        }
        dir.close();

        if (batch_count > 0) {
            for (size_t i = 0; i < batch_count; ++i) {
                if (!SD.remove(file_batch[i])) {
                    return false;
                }
            }
            continue;
        }
        if (single_file[0]) {
            if (!SD.remove(single_file)) {
                return false;
            }
            continue;
        }
        if (subdir_found) {
            if (!wipe_dir_recursive(subdir, depth + 1, file_batch, batch_cap) || !SD.rmdir(subdir)) {
                return false;
            }
            continue;
        }
        return true;
    }
    return false;
}
} // namespace

bool SdRingLogger::wipe_card(uint32_t unix_ts, const char*& err_out) {
    close_read_cache();
    if (!sd_ok_) {
        if (!SD.begin(SD_CS, g_sd_spi, SD_SPI_FREQ)) {
            err_out = "sd_not_mounted";
            return false;
        }
        sd_ok_ = true;
    }
    update_quota();

    ram_len_ = 0;
    abort_bg_write();
    auto* file_batch = new (std::nothrow) char[WIPE_BATCH_CAP][160];
    size_t batch_cap = file_batch ? WIPE_BATCH_CAP : 0;
    bool wiped = wipe_dir_recursive("/", 0, file_batch, batch_cap);
    delete[] file_batch;
    if (!wiped) {
        err_out = "wipe_dir_failed";
        return false;
    }

    min_idx_ = 1;
    max_idx_ = 1;
    total_bytes_ = 0;
    active_size_ = 0;
    last_flush_ms_ = millis();

    if (!SD.exists(LOG_ROOT) && !SD.mkdir(LOG_ROOT)) {
        err_out = "mkdir_logs_failed";
        return false;
    }
    if (!SD.exists(TELEM_DIR) && !SD.mkdir(TELEM_DIR)) {
        err_out = "mkdir_telemetry_failed";
        return false;
    }

    ensure_active_chunk();
    log_event("INFO", "sd_wiped", unix_ts);
    err_out = nullptr;
    return true;
}

bool SdRingLogger::list_backgrounds(JsonArray out) {
    if (!sd_ok_) return false;
    File dir = SD.open(BG_DIR);
    if (!dir || !dir.isDirectory()) {
        if (dir) dir.close();
        return true;
    }

    uint8_t count = 0;
    File entry = dir.openNextFile();
    while (entry && count < MAX_SD_BGS) {
        if (!entry.isDirectory() && entry.size() == BG_BIN_SIZE) {
            char stem[28];
            if (strip_bin_ext_safe(entry.name(), stem, sizeof(stem))) {
                out.add(stem);
                count++;
            }
        }
        entry.close();
        entry = dir.openNextFile();
    }
    if (entry) entry.close();
    dir.close();
    return true;
}

bool SdRingLogger::bg_exists(const char* name) const {
    if (!sd_ok_ || !is_safe_asset_name(name)) return false;
    char path[48];
    snprintf(path, sizeof(path), "%s/%s.bin", BG_DIR, name);
    return SD.exists(path);
}

void SdRingLogger::abort_bg_write() {
    if (g_bg_tx_file) {
        g_bg_tx_file.close();
    }
    if (sd_ok_ && SD.exists(BG_TMP_PATH)) {
        SD.remove(BG_TMP_PATH);
    }
    bg_tx_name_[0] = '\0';
    bg_tx_written_ = 0;
    bg_tx_expected_ = 0;
}

bool SdRingLogger::begin_bg_write(const char* name, uint32_t expected_size, const char*& err_out) {
    close_read_cache();
    abort_bg_write();
    if (!sd_ok_) {
        err_out = "sd_not_mounted";
        return false;
    }
    if (!is_safe_asset_name(name)) {
        err_out = "bad_name";
        return false;
    }
    if (expected_size != BG_BIN_SIZE) {
        err_out = "bad_size";
        return false;
    }
    if (!SD.exists(BG_DIR) && !SD.mkdir(BG_DIR)) {
        err_out = "mkdir_bg_failed";
        return false;
    }

    char target[48];
    snprintf(target, sizeof(target), "%s/%s.bin", BG_DIR, name);
    if (!SD.exists(target)) {
        uint8_t existing = 0;
        File dir = SD.open(BG_DIR);
        if (dir && dir.isDirectory()) {
            File entry = dir.openNextFile();
            while (entry) {
                if (!entry.isDirectory() && entry.size() == BG_BIN_SIZE) {
                    char stem[28];
                    if (strip_bin_ext_safe(entry.name(), stem, sizeof(stem))) {
                        existing++;
                    }
                }
                entry.close();
                entry = dir.openNextFile();
            }
            dir.close();
        } else if (dir) {
            dir.close();
        }
        if (existing >= MAX_SD_BGS) {
            err_out = "bg_limit_reached";
            return false;
        }
    }

    g_bg_tx_file = SD.open(BG_TMP_PATH, FILE_WRITE);
    if (!g_bg_tx_file) {
        err_out = "open_tmp_failed";
        return false;
    }
    strlcpy(bg_tx_name_, name, sizeof(bg_tx_name_));
    bg_tx_written_ = 0;
    bg_tx_expected_ = expected_size;
    err_out = nullptr;
    return true;
}

bool SdRingLogger::write_bg_chunk(uint32_t offset, const uint8_t* data, size_t len, const char*& err_out) {
    if (!g_bg_tx_file || !bg_tx_name_[0]) {
        err_out = "no_active_upload";
        return false;
    }
    if (offset != bg_tx_written_) {
        err_out = "bad_offset";
        return false;
    }
    if (len == 0 || bg_tx_written_ + len > bg_tx_expected_) {
        err_out = "overflow";
        return false;
    }
    size_t wrote = g_bg_tx_file.write(data, len);
    if (wrote != len) {
        abort_bg_write();
        err_out = "write_failed";
        return false;
    }
    bg_tx_written_ += static_cast<uint32_t>(wrote);
    err_out = nullptr;
    return true;
}

bool SdRingLogger::finish_bg_write(const char*& err_out) {
    if (!g_bg_tx_file || !bg_tx_name_[0]) {
        err_out = "no_active_upload";
        return false;
    }
    g_bg_tx_file.flush();
    g_bg_tx_file.close();
    if (bg_tx_written_ != bg_tx_expected_) {
        abort_bg_write();
        err_out = "size_mismatch";
        return false;
    }

    char target[48];
    snprintf(target, sizeof(target), "%s/%s.bin", BG_DIR, bg_tx_name_);
    if (SD.exists(target) && !SD.remove(target)) {
        abort_bg_write();
        err_out = "replace_failed";
        return false;
    }
    if (!SD.rename(BG_TMP_PATH, target)) {
        abort_bg_write();
        err_out = "rename_failed";
        return false;
    }
    bg_tx_name_[0] = '\0';
    bg_tx_written_ = 0;
    bg_tx_expected_ = 0;
    err_out = nullptr;
    return true;
}

bool SdRingLogger::delete_bg(const char* name, const char*& err_out) {
    close_read_cache();
    if (!sd_ok_) {
        err_out = "sd_not_mounted";
        return false;
    }
    if (!is_safe_asset_name(name)) {
        err_out = "bad_name";
        return false;
    }
    char target[48];
    snprintf(target, sizeof(target), "%s/%s.bin", BG_DIR, name);
    if (SD.exists(target) && !SD.remove(target)) {
        err_out = "remove_failed";
        return false;
    }
    err_out = nullptr;
    return true;
}
