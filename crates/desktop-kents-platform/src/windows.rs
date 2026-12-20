//! Windows adapter: monitor enumeration with work areas and per-monitor DPI, global cursor and
//! button polling, overlay window styles and autostart through the current user's `Run` key.
//!
//! Everything here is read-only with respect to the desktop: the adapter never changes real
//! files, icons, wallpapers or other applications' windows. The only persistent system change is
//! the optional autostart entry, and only when the user enables it in the settings.

use crate::windows_env::WindowsEnvironmentMonitor;
use crate::{DesktopPlatform, EnvironmentPollStats, MonitorInfo, MouseButtons, PlatformError};
use std::sync::Arc;
use desktop_kents_core::environment::{EnvironmentSettings, EnvironmentSnapshot};
use desktop_kents_core::geometry::{Vec2, WorkArea};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use winit::window::Window;
use windows_sys::core::{BOOL, PCWSTR};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME,
    WIN32_ERROR, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW,
    GWLP_WNDPROC, GWL_EXSTYLE, HTTRANSPARENT, LWA_ALPHA, WM_NCHITTEST, WNDPROC, WS_EX_APPWINDOW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

/// Registry key (relative to `HKEY_CURRENT_USER`) with the user's login programs.
pub const AUTOSTART_REG_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Name of the value under [`AUTOSTART_REG_KEY`].
pub const AUTOSTART_VALUE_NAME: &str = "DesktopKents";
/// `MONITORINFOF_PRIMARY` flag from `wingdi.h`.
const MONITORINFOF_PRIMARY: u32 = 1;

/// True while the overlay must be transparent to mouse input (clicks pass to the windows below).
static CLICK_THROUGH: AtomicBool = AtomicBool::new(false);
/// Original window procedure of the overlay window (winit's), saved when the hit-test hook is
/// installed. Zero while the hook is not installed.
static ORIGINAL_WNDPROC: AtomicIsize = AtomicIsize::new(0);

/// Window procedure hook of the overlay window.
///
/// While click-through is active it answers `WM_NCHITTEST` with `HTTRANSPARENT`: Windows then
/// routes mouse input (hover, clicks, wheel) to the window underneath, cross-process. This is
/// required because `WS_EX_TRANSPARENT` alone does not pass clicks to other processes, and
/// `WS_EX_LAYERED` cannot be combined with the DirectComposition swapchain used for transparency.
/// While the overlay is interactive the message is forwarded to winit's original procedure.
unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST && CLICK_THROUGH.load(Ordering::Relaxed) {
        return HTTRANSPARENT as LRESULT;
    }
    let original = ORIGINAL_WNDPROC.load(Ordering::Relaxed);
    if original != 0 {
        let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(original) };
        if let Some(proc) = proc {
            return unsafe { proc(hwnd, msg, wparam, lparam) };
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Installs [`overlay_wndproc`] on `hwnd` once (idempotent).
fn install_hittest_hook(hwnd: HWND) {
    if ORIGINAL_WNDPROC.load(Ordering::SeqCst) != 0 {
        return;
    }
    let hook: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = overlay_wndproc;
    let addr = hook as usize as isize;
    let previous = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, addr) };
    if previous != 0 {
        ORIGINAL_WNDPROC.store(previous, Ordering::SeqCst);
    }
}

/// Full Windows platform adapter.
#[derive(Clone, Debug)]
pub struct WindowsPlatform {
    autostart_key: String,
    autostart_value: String,
    /// Executable path written to the autostart entry (defaults to the current executable).
    autostart_command: Option<String>,
    /// Window/activity perception backend (SetWinEventHook + EnumWindows).
    environment: Arc<WindowsEnvironmentMonitor>,
}

impl Default for WindowsPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self {
            autostart_key: AUTOSTART_REG_KEY.to_string(),
            autostart_value: AUTOSTART_VALUE_NAME.to_string(),
            autostart_command: None,
            environment: Arc::new(WindowsEnvironmentMonitor::new()),
        }
    }

    /// Creates an adapter that uses a different registry location / command. Used by tests to
    /// exercise the registry logic inside `HKCU\Software` without touching the real Run entry.
    pub fn with_autostart_location(key: &str, value: &str, command: Option<String>) -> Self {
        Self {
            autostart_key: key.to_string(),
            autostart_value: value.to_string(),
            autostart_command: command,
            environment: Arc::new(WindowsEnvironmentMonitor::new()),
        }
    }

    /// Full registry path (`HKCU\<key>`) for diagnostics.
    pub fn autostart_key(&self) -> &str {
        &self.autostart_key
    }

    pub fn autostart_value(&self) -> &str {
        &self.autostart_value
    }

    fn autostart_command_line(&self) -> Result<String, PlatformError> {
        if let Some(cmd) = &self.autostart_command {
            return Ok(cmd.clone());
        }
        let exe = std::env::current_exe()?;
        Ok(format!("\"{}\"", exe.display()))
    }
}

/// Encodes a string as NUL-terminated UTF-16 for wide Win32 APIs.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Extracts the raw `HWND` from a winit window.
fn hwnd_of(window: &Window) -> Result<HWND, PlatformError> {
    let handle = window
        .window_handle()
        .map_err(|e| PlatformError::Overlay(format!("window handle unavailable: {e}")))?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Ok(h.hwnd.get() as HWND),
        other => Err(PlatformError::Overlay(format!(
            "expected a Win32 window handle, got {other:?}"
        ))),
    }
}

struct MonitorEnumState {
    handles: Vec<usize>,
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    unsafe {
        let state = &mut *(lparam as *mut MonitorEnumState);
        state.handles.push(hmonitor as usize);
    }
    1
}

/// Queries work area, device name, primary flag and DPI for one monitor handle.
fn describe_monitor(handle: usize) -> Option<MonitorInfo> {
    let hmonitor = handle as HMONITOR;
    unsafe {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let ok = GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut MONITORINFO);
        if ok == 0 {
            return None;
        }
        let name_len = info
            .szDevice
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..name_len]);

        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let hr = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale_factor = if hr == 0 && dpi_x > 0 {
            dpi_x as f64 / 96.0
        } else {
            1.0
        };

        let rc = info.monitorInfo.rcWork;
        let work_area = WorkArea::new(
            rc.left as f32,
            rc.top as f32,
            (rc.right - rc.left).max(1) as f32,
            (rc.bottom - rc.top).max(1) as f32,
        );
        Some(MonitorInfo {
            name,
            work_area,
            scale_factor,
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        })
    }
}

impl DesktopPlatform for WindowsPlatform {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn monitors(&self) -> Vec<MonitorInfo> {
        let mut state = MonitorEnumState { handles: Vec::new() };
        unsafe {
            let ok = EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(monitor_enum_proc),
                &mut state as *mut MonitorEnumState as LPARAM,
            );
            if ok == 0 {
                return Vec::new();
            }
        }
        let mut monitors: Vec<MonitorInfo> = state
            .handles
            .into_iter()
            .filter_map(describe_monitor)
            .collect();
        // Primary monitor first for stable UI defaults; the rest keep OS enumeration order.
        monitors.sort_by_key(|m| !m.primary);
        if !monitors.iter().any(|m| m.primary) {
            if let Some(first) = monitors.first_mut() {
                first.primary = true;
            }
        }
        monitors
    }

    fn cursor_position(&self) -> Option<Vec2> {
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut pt) != 0 {
                Some(Vec2::new(pt.x as f32, pt.y as f32))
            } else {
                None
            }
        }
    }

    fn mouse_buttons(&self) -> MouseButtons {
        unsafe {
            // High bit set = key is currently down (GetAsyncKeyState returns i16).
            let left = (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0;
            let right = (GetAsyncKeyState(VK_RBUTTON as i32) as u16 & 0x8000) != 0;
            MouseButtons { left, right }
        }
    }

    fn environment_available(&self) -> bool {
        true
    }

    fn environment_snapshot(&self, settings: &EnvironmentSettings) -> EnvironmentSnapshot {
        self.environment.snapshot(settings)
    }

    fn environment_event_pending(&self) -> bool {
        self.environment.event_pending()
    }

    fn environment_collection_async(&self) -> bool {
        self.environment.is_async()
    }

    fn request_environment_snapshot(&self, settings: &EnvironmentSettings) {
        self.environment.request_snapshot(settings);
    }

    fn take_environment_snapshot(&self) -> Option<EnvironmentSnapshot> {
        self.environment.take_snapshot()
    }

    fn environment_stats(&self) -> EnvironmentPollStats {
        self.environment.stats()
    }

    fn local_hour(&self) -> f32 {
        // Read-only local wall-clock time for the soft daily routine; no window/keyboard/file
        // inspection is involved.
        unsafe {
            let mut st = std::mem::zeroed::<SYSTEMTIME>();
            GetLocalTime(&mut st);
            let hour = (st.wHour as f32) + (st.wMinute as f32) / 60.0 + (st.wSecond as f32) / 3600.0;
            if hour.is_finite() {
                hour.rem_euclid(24.0)
            } else {
                12.0
            }
        }
    }

    fn prepare_overlay_window(&self, window: &Window) -> Result<(), PlatformError> {
        let hwnd = hwnd_of(window)?;
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            // No activation on click, no taskbar button, stays out of Alt+Tab.
            let new_ex = (ex | WS_EX_NOACTIVATE as isize | WS_EX_TOOLWINDOW as isize)
                & !(WS_EX_APPWINDOW as isize);
            if new_ex != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
            }
        }
        install_hittest_hook(hwnd);
        Ok(())
    }

    fn set_click_through(&self, window: &Window, click_through: bool) -> Result<(), PlatformError> {
        // Cross-process mouse pass-through on Windows requires the layered + transparent styles
        // together with LWA_ALPHA (WS_EX_TRANSPARENT alone does not pass clicks to other
        // processes, and WM_NCHITTEST -> HTTRANSPARENT only reaches windows of the same thread).
        // The overlay still renders through its DirectComposition visual while layered.
        // When the overlay is interactive the layered/transparent styles are removed again so
        // the window receives mouse input (and keeps its normal hit-testing).
        let hwnd = hwnd_of(window)?;
        install_hittest_hook(hwnd);
        CLICK_THROUGH.store(click_through, Ordering::Relaxed);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let new_ex = if click_through {
                ex | WS_EX_LAYERED as isize | WS_EX_TRANSPARENT as isize
            } else {
                ex & !(WS_EX_LAYERED as isize) & !(WS_EX_TRANSPARENT as isize)
            };
            if new_ex != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
            }
            if click_through {
                // Constant alpha 255: the window stays fully visible and only becomes click-through.
                SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            }
        }
        Ok(())
    }

    fn autostart_enabled(&self) -> Result<bool, PlatformError> {
        let subkey = wide(&self.autostart_key);
        let value = wide(&self.autostart_value);
        let mut buf = vec![0u16; 2048];
        let mut cb: u32 = (buf.len() * std::mem::size_of::<u16>()) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr() as PCWSTR,
                value.as_ptr() as PCWSTR,
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                &mut cb,
            )
        };
        Ok(status == ERROR_SUCCESS)
    }

    fn set_autostart(&self, enabled: bool) -> Result<(), PlatformError> {
        let subkey = wide(&self.autostart_key);
        let value = wide(&self.autostart_value);
        if enabled {
            let command = self.autostart_command_line()?;
            let command_w = wide(&command);
            let mut hkey: HKEY = std::ptr::null_mut();
            let status: WIN32_ERROR = unsafe {
                RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr() as PCWSTR, &mut hkey)
            };
            if status != ERROR_SUCCESS {
                return Err(PlatformError::Autostart(format!(
                    "cannot open or create registry key: error {status}"
                )));
            }
            let bytes = command_w.len() * std::mem::size_of::<u16>();
            let status = unsafe {
                RegSetValueExW(
                    hkey,
                    value.as_ptr() as PCWSTR,
                    0,
                    REG_SZ,
                    command_w.as_ptr() as *const u8,
                    bytes as u32,
                )
            };
            unsafe {
                RegCloseKey(hkey);
            }
            if status != ERROR_SUCCESS {
                return Err(PlatformError::Autostart(format!(
                    "cannot write autostart value: error {status}"
                )));
            }
            Ok(())
        } else {
            let mut hkey: HKEY = std::ptr::null_mut();
            let status = unsafe {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr() as PCWSTR,
                    0,
                    KEY_QUERY_VALUE | KEY_SET_VALUE,
                    &mut hkey,
                )
            };
            if status == ERROR_FILE_NOT_FOUND {
                return Ok(());
            }
            if status != ERROR_SUCCESS {
                return Err(PlatformError::Autostart(format!(
                    "cannot open registry key: error {status}"
                )));
            }
            let status = unsafe { RegDeleteValueW(hkey, value.as_ptr() as PCWSTR) };
            unsafe {
                RegCloseKey(hkey);
            }
            // Deleting an absent value (already disabled) is fine.
            if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
                return Err(PlatformError::Autostart(format!(
                    "cannot delete autostart value: error {status}"
                )));
            }
            Ok(())
        }
    }
}

/// Serialises registry access in tests that share a temporary registry key.
#[allow(dead_code)]
static REGISTRY_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::RegDeleteKeyW;

    /// Unique temporary subkey under `HKCU\Software` removed after the test.
    struct TempKey(String);

    impl TempKey {
        fn new(tag: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = format!(r"Software\DesktopKentsTest-{tag}-{}-{nanos}", std::process::id());
            Self(path)
        }
    }

    impl Drop for TempKey {
        fn drop(&mut self) {
            let sub = wide(&self.0);
            unsafe {
                RegDeleteKeyW(HKEY_CURRENT_USER, sub.as_ptr() as PCWSTR);
            }
        }
    }

    #[test]
    fn monitor_enumeration_returns_at_least_one_monitor_with_a_work_area() {
        let p = WindowsPlatform::new();
        let monitors = p.monitors();
        assert!(!monitors.is_empty(), "Windows always has at least one monitor");
        assert_eq!(monitors.iter().filter(|m| m.primary).count(), 1, "exactly one primary monitor");
        for m in &monitors {
            assert!(m.work_area.w > 0.0 && m.work_area.h > 0.0, "valid work area: {m:?}");
            assert!(m.scale_factor >= 1.0 && m.scale_factor <= 5.0, "plausible DPI: {m:?}");
            assert!(!m.name.is_empty());
        }
        // The primary monitor's work area contains the origin (taskbar is at the bottom/top).
        let primary = monitors.iter().find(|m| m.primary).unwrap();
        assert!(primary.work_area.x <= 0.0 && primary.work_area.x + primary.work_area.w > 0.0);
    }

    #[test]
    fn cursor_and_buttons_can_be_polled() {
        let p = WindowsPlatform::new();
        // No assertion on the concrete position (it depends on the session), but polling must
        // work without panicking and return finite coordinates when a cursor exists.
        if let Some(pos) = p.cursor_position() {
            assert!(pos.x.is_finite() && pos.y.is_finite());
        }
        let _ = p.mouse_buttons();
    }

    #[test]
    fn autostart_roundtrip_in_a_temporary_registry_key() {
        let _guard = REGISTRY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let key = TempKey::new("autostart");
        let p = WindowsPlatform::with_autostart_location(
            &key.0,
            "DesktopKentsTestValue",
            Some("\"C:\\Program Files\\Desktop Kents\\desktop-kents-app.exe\"".to_string()),
        );
        // Clean state: the value does not exist yet.
        assert!(!p.autostart_enabled().unwrap());
        // Disabling when nothing is registered is not an error.
        p.set_autostart(false).unwrap();

        p.set_autostart(true).unwrap();
        assert!(p.autostart_enabled().unwrap());

        // Read back the exact command string from the registry.
        let subkey = wide(&p.autostart_key);
        let value = wide(&p.autostart_value);
        let mut buf = vec![0u16; 512];
        let mut cb = (buf.len() * 2) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                &mut cb,
            )
        };
        assert_eq!(status, ERROR_SUCCESS);
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        let stored = String::from_utf16_lossy(&buf[..len]);
        assert_eq!(stored, "\"C:\\Program Files\\Desktop Kents\\desktop-kents-app.exe\"");

        // Writing twice is idempotent; disabling removes the value.
        p.set_autostart(true).unwrap();
        assert!(p.autostart_enabled().unwrap());
        p.set_autostart(false).unwrap();
        assert!(!p.autostart_enabled().unwrap());
        p.set_autostart(false).unwrap();
        assert!(!p.autostart_enabled().unwrap());
    }

    #[test]
    fn default_platform_uses_the_current_user_run_key() {
        let p = WindowsPlatform::new();
        assert_eq!(p.autostart_key(), AUTOSTART_REG_KEY);
        assert_eq!(p.autostart_value(), AUTOSTART_VALUE_NAME);
    }
}
