use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
    MEMORY_BASIC_INFORMATION,
};

#[repr(C)]
#[derive(Copy, Clone)]
struct RtssHeader {
    signature: u32,        // 'RTSS' = 0x52545353
    version: u32,
    app_entry_size: u32,
    app_arr_offset: u32,
    app_arr_size: u32,
    osd_entry_size: u32,
    osd_arr_offset: u32,
    osd_arr_size: u32,
    osd_slot_offset: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct RtssAppEntry {
    process_id: u32,
    name: [u8; 260],
    flags: u32,
    time0: u32,
    time1: u32,
    frames: u32,
    frame_time: u32, // microseconds per frame
}

const RTSS_SIG: u32 = 0x5254_5353;

/// Parses RTSS shared memory using unaligned value copies so live cross-process
/// mutations or unaligned offsets never create invalid Rust references.
///
/// # Safety
/// `base` must be readable for at least `region_size` bytes.
unsafe fn parse_rtss_buffer(base: *const u8, region_size: usize) -> Option<i32> {
    if base.is_null() || region_size < std::mem::size_of::<RtssHeader>() {
        return None;
    }
    let hdr = std::ptr::read_unaligned(base as *const RtssHeader);
    let entry_min = std::mem::size_of::<RtssAppEntry>();
    let arr_size = hdr.app_arr_size as usize;

    if hdr.signature != RTSS_SIG || arr_size > 256 || (hdr.app_entry_size as usize) < entry_min {
        return None;
    }

    let stride = hdr.app_entry_size as usize;
    let arr_off = hdr.app_arr_offset as usize;
    let mut best_fps: Option<i32> = None;

    for i in 0..arr_size {
        let Some(elem_off) = i.checked_mul(stride).and_then(|o| arr_off.checked_add(o)) else {
            break;
        };
        let Some(elem_end) = elem_off.checked_add(entry_min) else {
            break;
        };
        if elem_end > region_size {
            break;
        }
        let entry = std::ptr::read_unaligned(base.add(elem_off) as *const RtssAppEntry);
        if entry.process_id != 0 && entry.frame_time > 0 {
            let fps = (1_000_000.0f64 / entry.frame_time as f64).round() as i32;
            if (1..=1000).contains(&fps) {
                best_fps = Some(best_fps.map_or(fps, |cur| cur.max(fps)));
            }
        }
    }
    best_fps
}

/// Reads active game FPS from RivaTuner Statistics Server shared memory if running.
pub fn read_rtss_fps() -> Option<i32> {
    let wide: Vec<u16> = OsStr::new("RTSSSharedMemoryV2")
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        let handle = OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr());
        if handle.is_null() {
            return None;
        }
        let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
        if view.Value.is_null() {
            CloseHandle(handle);
            return None;
        }

        let mut mbi: MEMORY_BASIC_INFORMATION = std::mem::zeroed();
        let queried = VirtualQuery(view.Value, &mut mbi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>());
        let region_size = if queried >= std::mem::size_of::<MEMORY_BASIC_INFORMATION>() {
            mbi.RegionSize
        } else {
            0
        };

        let best_fps = parse_rtss_buffer(view.Value as *const u8, region_size);
        UnmapViewOfFile(view);
        CloseHandle(handle);
        best_fps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_sample(sig: u32, arr_size: u32, frame_time_us: u32) -> Vec<u8> {
        let hdr_sz = std::mem::size_of::<RtssHeader>();
        let ent_sz = std::mem::size_of::<RtssAppEntry>();
        let hdr = RtssHeader {
            signature: sig,
            version: 1,
            app_entry_size: ent_sz as u32,
            app_arr_offset: hdr_sz as u32,
            app_arr_size: arr_size,
            osd_entry_size: 0,
            osd_arr_offset: 0,
            osd_arr_size: 0,
            osd_slot_offset: 0,
        };
        let entry = RtssAppEntry {
            process_id: 1234,
            name: [0u8; 260],
            flags: 0,
            time0: 0,
            time1: 0,
            frames: 60,
            frame_time: frame_time_us,
        };
        let mut buf = vec![0u8; hdr_sz + ent_sz];
        unsafe {
            std::ptr::write_unaligned(buf.as_mut_ptr() as *mut RtssHeader, hdr);
            std::ptr::write_unaligned(buf.as_mut_ptr().add(hdr_sz) as *mut RtssAppEntry, entry);
        }
        buf
    }

    #[test]
    fn parse_rtss_handles_unaligned_and_invalid_buffers() {
        let sample = build_sample(RTSS_SIG, 1, 16_667); // ~60 FPS
        unsafe {
            assert_eq!(parse_rtss_buffer(sample.as_ptr(), sample.len()), Some(60));
            // Shift by +1 byte to verify unaligned read safety
            let mut shifted = vec![0xAAu8];
            shifted.extend_from_slice(&sample);
            assert_eq!(parse_rtss_buffer(shifted.as_ptr().add(1), sample.len()), Some(60));

            // Bad signature / truncated / oversized arr_size
            let bad_sig = build_sample(0x1234_5678, 1, 16_667);
            assert_eq!(parse_rtss_buffer(bad_sig.as_ptr(), bad_sig.len()), None);
            assert_eq!(parse_rtss_buffer(sample.as_ptr(), 8), None);
            let too_big = build_sample(RTSS_SIG, 300, 16_667);
            assert_eq!(parse_rtss_buffer(too_big.as_ptr(), too_big.len()), None);
        }
    }
}
