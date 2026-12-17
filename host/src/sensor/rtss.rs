use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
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

        let base = view.Value as *const u8;
        let hdr = &*(base as *const RtssHeader);
        let mut best_fps: Option<i32> = None;

        if hdr.signature == RTSS_SIG
            && hdr.app_arr_size <= 256
            && hdr.app_entry_size as usize >= std::mem::size_of::<RtssAppEntry>()
        {
            for i in 0..hdr.app_arr_size {
                let ptr = base.add(hdr.app_arr_offset as usize + (i * hdr.app_entry_size) as usize);
                let entry = &*(ptr as *const RtssAppEntry);
                if entry.process_id != 0 && entry.frame_time > 0 {
                    let fps = (1_000_000.0f64 / entry.frame_time as f64).round() as i32;
                    if (1..=1000).contains(&fps) {
                        best_fps = Some(best_fps.map_or(fps, |cur| cur.max(fps)));
                    }
                }
            }
        }

        UnmapViewOfFile(view);
        CloseHandle(handle);
        best_fps
    }
}
