use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
    MEMORY_BASIC_INFORMATION,
};

#[repr(C)]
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

        let mut best_fps: Option<i32> = None;
        if region_size >= std::mem::size_of::<RtssHeader>() {
            let base = view.Value as *const u8;
            let hdr = &*(base as *const RtssHeader);
            let entry_min = std::mem::size_of::<RtssAppEntry>();

            if hdr.signature == RTSS_SIG
                && hdr.app_arr_size <= 256
                && (hdr.app_entry_size as usize) >= entry_min
            {
                let stride = hdr.app_entry_size as usize;
                let arr_off = hdr.app_arr_offset as usize;
                for i in 0..(hdr.app_arr_size as usize) {
                    let Some(elem_off) = i.checked_mul(stride).and_then(|o| arr_off.checked_add(o)) else {
                        break;
                    };
                    let Some(elem_end) = elem_off.checked_add(entry_min) else {
                        break;
                    };
                    if elem_end > region_size {
                        break;
                    }
                    let ptr = base.add(elem_off);
                    let entry = &*(ptr as *const RtssAppEntry);
                    if entry.process_id != 0 && entry.frame_time > 0 {
                        let fps = (1_000_000.0f64 / entry.frame_time as f64).round() as i32;
                        if (1..=1000).contains(&fps) {
                            best_fps = Some(best_fps.map_or(fps, |cur| cur.max(fps)));
                        }
                    }
                }
            }
        }

        UnmapViewOfFile(view);
        CloseHandle(handle);
        best_fps
    }
}
