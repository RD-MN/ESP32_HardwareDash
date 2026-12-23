use crate::config::{save_config, AppConfig};
use crate::serial::DeviceStatus;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::TaskScheduler::{
    IActionCollection, IExecAction, ILogonTrigger, ITaskDefinition, ITaskFolder, ITaskService,
    TaskScheduler, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN,
    TASK_RUNLEVEL_HIGHEST, TASK_TRIGGER_LOGON,
};
use windows::Win32::System::Variant::VARIANT;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM,
    LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics,
    PeekMessageW, RegisterClassW, TranslateMessage, MSG, PM_REMOVE, SM_CXSMICON, SM_CYSMICON,
    SW_SHOWNORMAL, WM_CLOSE, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
};

const TASK_NAME: &str = "ESP32HWM_V2_AutoStart";
const APP_MUTEX_NAME: &str = "ESP32HardwareMonitorV2Mutex";
const OPEN_DEBOUNCE: Duration = Duration::from_millis(500);

static SHUTDOWN_FLAG: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();

pub struct InstanceLock(HANDLE);

impl Drop for InstanceLock {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

fn try_acquire_named_mutex(name: &str) -> Option<InstanceLock> {
    let wide: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    let err = unsafe { GetLastError() };
    if h.is_null() {
        // Keep running if creation failed for any reason other than access denied on existing mutex
        return if err == ERROR_ACCESS_DENIED {
            None
        } else {
            Some(InstanceLock(std::ptr::null_mut()))
        };
    }
    if err == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(h) };
        return None;
    }
    Some(InstanceLock(h))
}

pub fn try_acquire_instance_lock() -> Option<InstanceLock> {
    try_acquire_named_mutex(APP_MUTEX_NAME)
}

struct HiddenWindow(HWND);

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DestroyWindow(self.0) };
        }
    }
}

unsafe extern "system" fn shutdown_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE | WM_ENDSESSION => {
            if let Some(flag) = SHUTDOWN_FLAG.get() {
                flag.store(true, Ordering::Relaxed);
            }
            0
        }
        WM_QUERYENDSESSION => {
            if let Some(flag) = SHUTDOWN_FLAG.get() {
                flag.store(true, Ordering::Relaxed);
            }
            1
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_shutdown_window() -> HiddenWindow {
    let class_name: Vec<u16> = OsStr::new("ESP32HWM_MsgWnd")
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(shutdown_wnd_proc),
            hInstance: hinst,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        HiddenWindow(hwnd)
    }
}

fn should_open_browser(last_open: &mut Option<Instant>, now: Instant) -> bool {
    if last_open.is_some_and(|prev| now.duration_since(prev) < OPEN_DEBOUNCE) {
        return false;
    }
    *last_open = Some(now);
    true
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self { should_uninit: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self { should_uninit: false })
        } else {
            Err(format!("CoInitializeEx failed: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Ensures every COM interface, VARIANT, BSTR, and Error inside `f` drops
/// strictly BEFORE `ComGuard::drop` calls `CoUninitialize()`.
fn with_com<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let _com = ComGuard::init()?;
    f()
}

pub fn set_run_on_startup(enable: bool) -> Result<(), String> {
    with_com(|| {
        let empty = VARIANT::default();

        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| format!("TaskScheduler COM init failed: {e}"))?;
        unsafe { service.Connect(&empty, &empty, &empty, &empty) }
            .map_err(|e| format!("TaskScheduler connect failed: {e}"))?;

        let root_path = BSTR::from("\\");
        let folder: ITaskFolder =
            unsafe { service.GetFolder(&root_path) }.map_err(|e| format!("GetFolder failed: {e}"))?;
        let task_name = BSTR::from(TASK_NAME);

        if !enable {
            if let Err(e) = unsafe { folder.DeleteTask(&task_name, 0) } {
                let code = e.code().0 as u32;
                // Ignore ERROR_FILE_NOT_FOUND / ERROR_PATH_NOT_FOUND when task does not exist
                if code != 0x8007_0002 && code != 0x8007_0003 {
                    return Err(format!("DeleteTask failed: {e}"));
                }
            }
            return Ok(());
        }

        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let task: ITaskDefinition =
            unsafe { service.NewTask(0) }.map_err(|e| format!("NewTask failed: {e}"))?;

        let reg = unsafe { task.RegistrationInfo() }.map_err(|e| e.to_string())?;
        unsafe { reg.SetAuthor(&BSTR::from("RD-MN")) }.map_err(|e| e.to_string())?;
        unsafe { reg.SetDescription(&BSTR::from("Starts ESP32 Hardware Monitor host daemon at Windows logon")) }
            .map_err(|e| e.to_string())?;

        let principal = unsafe { task.Principal() }.map_err(|e| e.to_string())?;
        unsafe { principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN) }.map_err(|e| e.to_string())?;
        unsafe { principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST) }.map_err(|e| e.to_string())?;

        let settings = unsafe { task.Settings() }.map_err(|e| e.to_string())?;
        unsafe { settings.SetStartWhenAvailable(VARIANT_TRUE) }.map_err(|e| e.to_string())?;
        unsafe { settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE) }.map_err(|e| e.to_string())?;
        unsafe { settings.SetStopIfGoingOnBatteries(VARIANT_FALSE) }.map_err(|e| e.to_string())?;
        unsafe { settings.SetExecutionTimeLimit(&BSTR::from("PT0S")) }.map_err(|e| e.to_string())?;

        let triggers = unsafe { task.Triggers() }.map_err(|e| e.to_string())?;
        let trigger = unsafe { triggers.Create(TASK_TRIGGER_LOGON) }.map_err(|e| e.to_string())?;
        unsafe { trigger.SetEnabled(VARIANT_TRUE) }.map_err(|e| e.to_string())?;
        let logon_trigger: ILogonTrigger = trigger.cast().map_err(|e| e.to_string())?;
        unsafe { logon_trigger.SetDelay(&BSTR::from("PT5S")) }.map_err(|e| e.to_string())?;

        let actions = unsafe { task.Actions() }.map_err(|e| e.to_string())?;
        let raw_action = unsafe { actions.Create(TASK_ACTION_EXEC) }.map_err(|e| e.to_string())?;
        let exec_action: IExecAction = raw_action.cast().map_err(|e| e.to_string())?;
        unsafe { exec_action.SetPath(&BSTR::from(exe.to_string_lossy().as_ref())) }
            .map_err(|e| e.to_string())?;
        if let Some(dir) = exe.parent() {
            unsafe { exec_action.SetWorkingDirectory(&BSTR::from(dir.to_string_lossy().as_ref())) }
                .map_err(|e| e.to_string())?;
        }

        unsafe {
            folder.RegisterTaskDefinition(
                &task_name,
                &task,
                TASK_CREATE_OR_UPDATE.0,
                &empty,
                &empty,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &empty,
            )
        }
        .map_err(|e| format!("RegisterTaskDefinition failed: {e}"))?;

        Ok(())
    })
}

fn normalize_windows_path(raw: &str) -> String {
    let s = raw.trim().trim_matches('"').trim();
    let s = s.strip_prefix(r"\\?\").unwrap_or(s);
    s.replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

pub fn task_registered_exe() -> Result<Option<String>, String> {
    with_com(|| {
        let empty = VARIANT::default();

        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| format!("TaskScheduler COM init failed: {e}"))?;
        unsafe { service.Connect(&empty, &empty, &empty, &empty) }
            .map_err(|e| format!("TaskScheduler connect failed: {e}"))?;

        let root_path = BSTR::from("\\");
        let folder: ITaskFolder =
            unsafe { service.GetFolder(&root_path) }.map_err(|e| format!("GetFolder failed: {e}"))?;
        let task_name = BSTR::from(TASK_NAME);

        let task = match unsafe { folder.GetTask(&task_name) } {
            Ok(t) => t,
            Err(e) => {
                let code = e.code().0 as u32;
                if code == 0x8007_0002 || code == 0x8007_0003 {
                    return Ok(None);
                }
                return Err(format!("GetTask failed: {e}"));
            }
        };

        let def: ITaskDefinition =
            unsafe { task.Definition() }.map_err(|e| format!("Definition failed: {e}"))?;
        let actions: IActionCollection =
            unsafe { def.Actions() }.map_err(|e| format!("Actions failed: {e}"))?;
        let mut count: i32 = 0;
        unsafe { actions.Count(&mut count) }.map_err(|e| format!("Actions::Count failed: {e}"))?;
        for idx in 1..=count {
            let action = unsafe { actions.get_Item(idx) }
                .map_err(|e| format!("Actions::get_Item failed: {e}"))?;
            if let Ok(exec) = action.cast::<IExecAction>() {
                let mut path = BSTR::new();
                unsafe { exec.Path(&mut path) }
                    .map_err(|e| format!("IExecAction::Path failed: {e}"))?;
                return Ok(Some(path.to_string()));
            }
        }
        Ok(Some(String::new()))
    })
}

/// Returns `true` if `cfg.run_on_startup` was changed and must be persisted.
fn reconcile_startup_task_with<F, R>(
    cfg: &mut AppConfig,
    current_exe: &str,
    check_registered_exe: F,
    register: R,
) -> bool
where
    F: FnOnce() -> Result<Option<String>, String>,
    R: FnOnce() -> Result<(), String>,
{
    if !cfg.run_on_startup {
        return false;
    }
    match check_registered_exe() {
        Ok(Some(ref reg))
            if !reg.is_empty()
                && normalize_windows_path(reg) == normalize_windows_path(current_exe) =>
        {
            false
        }
        Ok(None) => {
            tracing::warn!(
                "scheduled task {TASK_NAME} missing while run_on_startup=true; re-registering"
            );
            if let Err(e) = register() {
                tracing::warn!(
                    "failed to re-register {TASK_NAME}: {e}; setting run_on_startup=false"
                );
                cfg.run_on_startup = false;
                return true;
            }
            false
        }
        Ok(Some(ref reg)) => {
            tracing::warn!(
                "scheduled task {TASK_NAME} points to stale path '{reg}' instead of '{current_exe}'; re-registering"
            );
            if let Err(e) = register() {
                tracing::warn!(
                    "failed to re-register {TASK_NAME}: {e}; setting run_on_startup=false"
                );
                cfg.run_on_startup = false;
                return true;
            }
            false
        }
        Err(e) => {
            tracing::warn!("could not verify scheduled task {TASK_NAME}: {e}");
            false
        }
    }
}

pub fn reconcile_startup_task(config_path: &std::path::Path, cfg: &mut AppConfig) {
    let current_exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    if reconcile_startup_task_with(cfg, &current_exe, task_registered_exe, || {
        set_run_on_startup(true)
    }) {
        if let Err(e) = save_config(config_path, cfg) {
            tracing::warn!("failed to save reconciled run_on_startup config: {e}");
        }
    }
}

pub fn open_dashboard_in_browser(port: u16) {
    // Route via explorer.exe so the browser runs under the user's medium-integrity shell
    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let exe: Vec<u16> = OsStr::new("explorer.exe").encode_wide().chain(Some(0)).collect();
    let url: Vec<u16> = OsStr::new(&format!("http://127.0.0.1:{port}"))
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            exe.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Extract the best-matching single frame from a multi-size ICO into a valid 1-entry ICO.
fn single_entry_ico(ico_bytes: &[u8], target_px: u32) -> Option<Vec<u8>> {
    if ico_bytes.len() < 6 || u16::from_le_bytes([ico_bytes[2], ico_bytes[3]]) != 1 {
        return None;
    }
    let count = u16::from_le_bytes([ico_bytes[4], ico_bytes[5]]) as usize;
    let dir_end = 6usize.checked_add(count.checked_mul(16)?)?;
    if count == 0 || ico_bytes.len() < dir_end {
        return None;
    }

    let mut best_ge: Option<(u32, usize, usize, usize)> = None;
    let mut best_max: Option<(u32, usize, usize, usize)> = None;
    for i in 0..count {
        let entry_off = 6 + i * 16;
        let entry = &ico_bytes[entry_off..entry_off + 16];
        let w = if entry[0] == 0 { 256 } else { entry[0] as u32 };
        let h = if entry[1] == 0 { 256 } else { entry[1] as u32 };
        let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let data_off = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        if data_off.checked_add(size).is_none_or(|end| end > ico_bytes.len()) {
            continue;
        }
        let dim = w.max(h);
        if dim >= target_px && best_ge.is_none_or(|(d, ..)| dim < d) {
            best_ge = Some((dim, entry_off, data_off, size));
        }
        if best_max.is_none_or(|(d, ..)| dim > d) {
            best_max = Some((dim, entry_off, data_off, size));
        }
    }

    let (_, entry_off, data_off, size) = best_ge.or(best_max)?;
    let mut out = Vec::with_capacity(22 + size);
    out.extend_from_slice(&ico_bytes[..4]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&ico_bytes[entry_off..entry_off + 12]);
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(&ico_bytes[data_off..data_off + size]);
    Some(out)
}

fn load_tray_icon() -> tray_icon::Icon {
    let (cx, cy) = unsafe {
        (
            GetSystemMetrics(SM_CXSMICON).max(16) as u32,
            GetSystemMetrics(SM_CYSMICON).max(16) as u32,
        )
    };
    if let Ok(icon) = tray_icon::Icon::from_resource(1, Some((cx, cy))) {
        return icon;
    }

    let ico_bytes = include_bytes!("../../../assets/icon.ico");
    let selected = single_entry_ico(ico_bytes, cx.max(cy));
    let src = selected.as_deref().unwrap_or(ico_bytes);
    let img = image::load_from_memory_with_format(src, image::ImageFormat::Ico)
        .expect("valid assets/icon.ico")
        .into_rgba8();
    let (w, h) = img.dimensions();
    tray_icon::Icon::from_rgba(img.into_raw(), w, h).expect("create tray icon")
}

pub fn run_tray_loop(
    config_path: PathBuf,
    config: Arc<RwLock<AppConfig>>,
    device_status: Arc<RwLock<DeviceStatus>>,
    shutdown: Arc<AtomicBool>,
) {
    let _ = SHUTDOWN_FLAG.set(shutdown.clone());
    let _msg_wnd = create_shutdown_window();

    let menu = Menu::new();
    let open_item = MenuItem::new("Open ESP32 Web UI", true, None);
    let status_item = MenuItem::new("ESP32: Searching...", false, None);

    let rate_sub = Submenu::new("Refresh Rate", true);
    let rate_250 = CheckMenuItem::new("250 ms", true, false, None);
    let rate_500 = CheckMenuItem::new("500 ms", true, false, None);
    let rate_1000 = CheckMenuItem::new("1.0 second", true, false, None);
    let rate_2000 = CheckMenuItem::new("2.0 seconds", true, false, None);
    let _ = rate_sub.append_items(&[&rate_250, &rate_500, &rate_1000, &rate_2000]);

    let initial_cfg = config.blocking_read().clone();
    let startup_item = CheckMenuItem::new("Run at Startup", true, initial_cfg.run_on_startup, None);
    let exit_item = MenuItem::new("Exit", true, None);

    let sync_rate_checks = |poll_ms: u64| {
        rate_250.set_checked(poll_ms == 250);
        rate_500.set_checked(poll_ms == 500);
        rate_1000.set_checked(poll_ms == 1000);
        rate_2000.set_checked(poll_ms == 2000);
    };
    sync_rate_checks(initial_cfg.poll_ms);

    let _ = menu.append_items(&[
        &open_item,
        &status_item,
        &PredefinedMenuItem::separator(),
        &rate_sub,
        &startup_item,
        &PredefinedMenuItem::separator(),
        &exit_item,
    ]);

    let icon = load_tray_icon();
    let mut tray = None;
    for attempt in 1..=10 {
        match TrayIconBuilder::new()
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .with_tooltip("ESP32 Hardware Monitor")
            .with_icon(icon.clone())
            .build()
        {
            Ok(t) => {
                tray = Some(t);
                break;
            }
            Err(e) => {
                tracing::warn!("tray icon build failed (attempt {attempt}/10): {e}");
                if shutdown.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }

    let Some(tray) = tray else {
        tracing::warn!("continuing headless without system tray icon");
        while !shutdown.load(Ordering::Relaxed) {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_CLOSE || msg.message == WM_QUERYENDSESSION || msg.message == WM_ENDSESSION {
                        shutdown.store(true, Ordering::Relaxed);
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        return;
    };

    let menu_rx = MenuEvent::receiver();
    let tray_rx = TrayIconEvent::receiver();
    let mut last_status_txt = String::new();
    let mut last_open: Option<Instant> = None;
    let mut tick_count: u32 = 0;

    while !shutdown.load(Ordering::Relaxed) {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_CLOSE || msg.message == WM_QUERYENDSESSION || msg.message == WM_ENDSESSION {
                    shutdown.store(true, Ordering::Relaxed);
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        while let Ok(ev) = tray_rx.try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                if should_open_browser(&mut last_open, Instant::now()) {
                    let port = config.blocking_read().port;
                    open_dashboard_in_browser(port);
                }
            }
        }

        while let Ok(ev) = menu_rx.try_recv() {
            if ev.id == open_item.id() {
                if should_open_browser(&mut last_open, Instant::now()) {
                    let port = config.blocking_read().port;
                    open_dashboard_in_browser(port);
                }
            } else if ev.id == exit_item.id() {
                shutdown.store(true, Ordering::Relaxed);
            } else if ev.id == startup_item.id() {
                let target = !config.blocking_read().run_on_startup;
                match set_run_on_startup(target) {
                    Ok(()) => {
                        let mut cfg = config.blocking_write();
                        cfg.run_on_startup = target;
                        let _ = save_config(&config_path, &cfg);
                        startup_item.set_checked(target);
                    }
                    Err(_) => {
                        startup_item.set_checked(!target);
                    }
                }
            } else {
                let new_rate = if ev.id == rate_250.id() {
                    Some(250)
                } else if ev.id == rate_500.id() {
                    Some(500)
                } else if ev.id == rate_1000.id() {
                    Some(1000)
                } else if ev.id == rate_2000.id() {
                    Some(2000)
                } else {
                    None
                };
                if let Some(ms) = new_rate {
                    let mut cfg = config.blocking_write();
                    cfg.poll_ms = ms;
                    let _ = save_config(&config_path, &cfg);
                    sync_rate_checks(ms);
                }
            }
        }

        tick_count = tick_count.wrapping_add(1);
        if tick_count.is_multiple_of(20) {
            let st = device_status.blocking_read();
            let next_txt = if st.connected {
                format!("ESP32: Connected ({})", st.port.as_deref().unwrap_or("USB"))
            } else {
                "ESP32: Searching...".to_string()
            };
            if next_txt != last_status_txt {
                status_item.set_text(&next_txt);
                let _ = tray.set_tooltip(Some(&next_txt));
                last_status_txt = next_txt;
            }
            let cur_cfg = config.blocking_read();
            sync_rate_checks(cur_cfg.poll_ms);
            startup_item.set_checked(cur_cfg.run_on_startup);
        }

        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    drop(tray);
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    #[test]
    fn single_entry_ico_selects_native_small_frames() {
        let ico_bytes = include_bytes!("../../../assets/icon.ico");
        for (target, expected) in [(16, 16), (20, 24), (24, 24), (32, 32)] {
            let single = single_entry_ico(ico_bytes, target).expect("valid ico frame");
            let img = image::load_from_memory_with_format(&single, image::ImageFormat::Ico)
                .expect("decode single ico frame");
            assert_eq!(img.dimensions(), (expected, expected));
        }
    }

    #[test]
    fn load_tray_icon_succeeds() {
        let _icon = load_tray_icon();
    }

    #[test]
    fn open_browser_debounce_blocks_rapid_duplicate_clicks() {
        let mut last_open = None;
        let t0 = Instant::now();
        assert!(should_open_browser(&mut last_open, t0));
        assert!(!should_open_browser(&mut last_open, t0 + Duration::from_millis(100)));
        assert!(should_open_browser(&mut last_open, t0 + Duration::from_millis(500)));
    }

    #[test]
    fn named_mutex_blocks_duplicate_until_dropped() {
        let uniq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let name = format!("ESP32HWM_TestMutex_{uniq}");
        let first = try_acquire_named_mutex(&name);
        assert!(first.is_some());
        assert!(try_acquire_named_mutex(&name).is_none());
        drop(first);
        assert!(try_acquire_named_mutex(&name).is_some());
    }

    #[test]
    fn reconcile_startup_task_handles_all_states() {
        let exe = r"D:\ESP32 Hardware Monitor V2\esp32-hwm-host.exe";

        // 1. Disabled in config: no check, no save
        let mut cfg = AppConfig { run_on_startup: false, ..AppConfig::default() };
        assert!(!reconcile_startup_task_with(
            &mut cfg,
            exe,
            || panic!("should not check"),
            || Ok(()),
        ));

        // 2. Enabled and registered path matches (case/quote/slash/verbatim normalized): no re-register, no save
        let mut cfg = AppConfig { run_on_startup: true, ..AppConfig::default() };
        assert!(!reconcile_startup_task_with(
            &mut cfg,
            exe,
            || Ok(Some(r#""\\?\d:/esp32 hardware monitor v2/esp32-hwm-host.exe""#.into())),
            || panic!("should not register"),
        ));
        assert!(cfg.run_on_startup);

        // 3. Enabled, stale/different path: re-registers, stays true, no save
        let mut cfg = AppConfig { run_on_startup: true, ..AppConfig::default() };
        let mut registered = false;
        assert!(!reconcile_startup_task_with(
            &mut cfg,
            exe,
            || Ok(Some(r"C:\Old Portable\esp32-hwm-host.exe".into())),
            || {
                registered = true;
                Ok(())
            },
        ));
        assert!(registered);
        assert!(cfg.run_on_startup);

        // 4. Enabled, task missing, re-register succeeds: stays true, no save
        let mut cfg = AppConfig { run_on_startup: true, ..AppConfig::default() };
        let mut registered = false;
        assert!(!reconcile_startup_task_with(
            &mut cfg,
            exe,
            || Ok(None),
            || {
                registered = true;
                Ok(())
            },
        ));
        assert!(registered);
        assert!(cfg.run_on_startup);

        // 5. Enabled, task missing, re-register fails: flips false and requests save
        let mut cfg = AppConfig { run_on_startup: true, ..AppConfig::default() };
        assert!(reconcile_startup_task_with(
            &mut cfg,
            exe,
            || Ok(None),
            || Err("access denied".into()),
        ));
        assert!(!cfg.run_on_startup);

        // 6. Transient check error: keeps run_on_startup=true and does not overwrite config
        let mut cfg = AppConfig { run_on_startup: true, ..AppConfig::default() };
        assert!(!reconcile_startup_task_with(
            &mut cfg,
            exe,
            || Err("COM error".into()),
            || panic!("should not register"),
        ));
        assert!(cfg.run_on_startup);
    }

    #[test]
    fn task_registered_exe_does_not_crash_on_fresh_com_thread() {
        for _ in 0..2 {
            let res = std::thread::spawn(task_registered_exe)
                .join()
                .expect("COM thread must not crash during CoUninitialize");
            assert!(res.is_ok(), "task_registered_exe failed: {res:?}");
        }
    }
}
