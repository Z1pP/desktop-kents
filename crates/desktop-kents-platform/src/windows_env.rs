//! Windows Environment Awareness backend: top-level window enumeration, process names/paths,
//! foreground window, extended frame geometry, fullscreen detection, last-input idle time and
//! a lightweight `SetWinEventHook` dirty flag so the host can poll earlier on OS window events.
//!
//! **Background worker:** Win32 snapshot collection runs on a dedicated `desktop-kents-env`
//! thread. The host only queues a request (`request_snapshot`) and takes the newest completed
//! snapshot (`take_snapshot`) without blocking the frame/render thread. The worker sleeps on a
//! condvar when idle (no timer, no polling while paused/privacy/disabled) and coalesces
//! not-yet-started requests. Capture duration and request→result latency are tracked in
//! [`crate::EnvironmentPollStats`].
//!
//! **Robustness:** UWP frame-host windows (`ApplicationFrameHost.exe`) are resolved to their
//! real hosted app process via the child `Windows.UI.Core.CoreWindow`; elevated/protected apps
//! whose `OpenProcess` is denied fall back to the ToolHelp process-name table (so they remain
//! classified/observed, only the optional executable-path hint is lost). Coordinates are
//! physical pixels (the app is per-monitor DPI aware via winit's event loop).
//!
//! Privacy: the adapter reads window titles only for windows that are visible, non-tool/non-shell
//! and whose process is not excluded by the passed [`EnvironmentSettings`] (ignored apps,
//! disabled categories, own process). It never reads keyboard input, clipboard or screen content.

use crate::EnvironmentPollStats;
use desktop_kents_core::environment::{
    process_key, EnvironmentSettings, EnvironmentSnapshot, WindowInfo, WindowRect, OWN_PROCESS_NAME,
};
use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{
    CloseHandle, HWND, LPARAM, RECT, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Accessibility::{
    SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowPlacement, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, EVENT_OBJECT_CREATE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, GWL_STYLE, WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT,
    WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// Process key of the UWP frame host that owns classic UWP top-level windows.
const UWP_FRAME_HOST_KEY: &str = "applicationframehost";
/// Class name of the real app child window hosted inside an `ApplicationFrameHost` frame.
const UWP_CORE_WINDOW_CLASS: &str = "Windows.UI.Core.CoreWindow";

/// Set by the WinEvent hook callback whenever a window is created/destroyed/shown/hidden/moved or
/// the foreground/minimized state changes. Consumed by [`DesktopPlatform::environment_event_pending`].
static ENV_EVENT_DIRTY: AtomicBool = AtomicBool::new(false);

/// Out-of-context WinEvent callback: only raises a lock-free dirty flag (safe and cheap).
unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    ENV_EVENT_DIRTY.store(true, Ordering::Relaxed);
}

/// Pending/ready state shared between the host and the perception worker.
#[derive(Default)]
struct WorkerState {
    /// Latest not-yet-started request (replaced by newer requests → coalescing).
    pending: Option<(EnvironmentSettings, Instant)>,
    /// Newest completed snapshot not yet taken by the host.
    ready: Option<EnvironmentSnapshot>,
    shutdown: bool,
    stats: EnvironmentPollStats,
}

struct WorkerShared {
    state: Mutex<WorkerState>,
    wake: Condvar,
    /// Fast lock-free hint checked every frame before touching the state mutex.
    result_ready: AtomicBool,
}

impl WorkerShared {
    fn lock(&self) -> MutexGuard<'_, WorkerState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn environment_worker_loop(shared: Arc<WorkerShared>) {
    loop {
        let (settings, requested_at) = {
            let mut state = shared.lock();
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(request) = state.pending.take() {
                    break request;
                }
                state = shared
                    .wake
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        let started = Instant::now();
        let snapshot = collect_snapshot(&settings);
        let elapsed = started.elapsed();
        let latency = requested_at.elapsed();
        let capture_us = elapsed.as_micros().min(u64::MAX as u128) as u64;
        let latency_us = latency.as_micros().min(u64::MAX as u128) as u64;

        let mut state = shared.lock();
        if state.shutdown {
            return;
        }
        state.stats.captures = state.stats.captures.saturating_add(1);
        state.stats.last_capture_us = capture_us;
        state.stats.max_capture_us = state.stats.max_capture_us.max(capture_us);
        state.stats.last_latency_us = latency_us;
        state.stats.max_latency_us = state.stats.max_latency_us.max(latency_us);
        if state.ready.replace(snapshot).is_some() {
            state.stats.dropped = state.stats.dropped.saturating_add(1);
        }
        drop(state);
        shared.result_ready.store(true, Ordering::Release);
    }
}

/// Window-event hook state and background perception worker for [`crate::windows::WindowsPlatform`].
pub struct WindowsEnvironmentMonitor {
    hooks: Vec<usize>,
    shared: Arc<WorkerShared>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for WindowsEnvironmentMonitor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsEnvironmentMonitor")
            .field("hooks", &self.hooks.len())
            .field("worker", &self.worker.is_some())
            .finish()
    }
}

impl Default for WindowsEnvironmentMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsEnvironmentMonitor {
    pub fn new() -> Self {
        let mut hooks = Vec::new();
        // WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS (0x0002).
        let flags = WINEVENT_OUTOFCONTEXT | 0x0002;
        for (min, max) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE),
        ] {
            let hook = unsafe {
                SetWinEventHook(
                    min,
                    max,
                    std::ptr::null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    flags,
                )
            };
            if !hook.is_null() {
                hooks.push(hook as usize);
            }
        }
        let shared = Arc::new(WorkerShared {
            state: Mutex::new(WorkerState::default()),
            wake: Condvar::new(),
            result_ready: AtomicBool::new(false),
        });
        let worker = {
            let shared = shared.clone();
            match std::thread::Builder::new()
                .name("desktop-kents-env".to_string())
                .spawn(move || environment_worker_loop(shared))
            {
                Ok(handle) => Some(handle),
                Err(err) => {
                    tracing::warn!(
                        "cannot start environment perception worker: {err}; falling back to synchronous capture"
                    );
                    None
                }
            }
        };
        Self {
            hooks,
            shared,
            worker,
        }
    }

    /// True when the background worker thread is running.
    pub fn is_async(&self) -> bool {
        self.worker.is_some()
    }

    pub fn event_pending(&self) -> bool {
        ENV_EVENT_DIRTY.swap(false, Ordering::Relaxed)
    }

    /// Queues one background capture. Never blocks on Win32; not-yet-started requests coalesce.
    /// Returns false when the worker is unavailable, awareness is off or Privacy Mode is on.
    pub fn request_snapshot(&self, settings: &EnvironmentSettings) -> bool {
        if !settings.enabled || settings.privacy_mode {
            return false;
        }
        let mut state = self.shared.lock();
        if state.shutdown {
            return false;
        }
        state.stats.requests = state.stats.requests.saturating_add(1);
        if state.pending.is_some() {
            state.stats.coalesced = state.stats.coalesced.saturating_add(1);
        }
        state.pending = Some((settings.clone(), Instant::now()));
        drop(state);
        self.shared.wake.notify_one();
        true
    }

    /// Takes the newest completed background snapshot without blocking.
    pub fn take_snapshot(&self) -> Option<EnvironmentSnapshot> {
        if !self.shared.result_ready.swap(false, Ordering::AcqRel) {
            return None;
        }
        let mut state = self.shared.lock();
        state.ready.take()
    }

    /// Worker counters (requests, captures, coalescing/drops and duration/latency in µs).
    pub fn stats(&self) -> EnvironmentPollStats {
        self.shared.lock().stats
    }

    /// Synchronous capture for direct callers/tests (the host uses the background worker).
    pub fn snapshot(&self, settings: &EnvironmentSettings) -> EnvironmentSnapshot {
        collect_snapshot(settings)
    }
}

impl Drop for WindowsEnvironmentMonitor {
    fn drop(&mut self) {
        if let Some(handle) = self.worker.take() {
            {
                let mut state = self.shared.lock();
                state.shutdown = true;
                state.pending = None;
            }
            self.shared.wake.notify_all();
            let _ = handle.join();
        }
        for raw in self.hooks.drain(..) {
            let hook = raw as HWINEVENTHOOK;
            unsafe {
                UnhookWinEvent(hook);
            }
        }
    }
}

/// Collects one raw environment snapshot (runs on the perception worker in the app, or
/// synchronously in direct tests).
fn collect_snapshot(settings: &EnvironmentSettings) -> EnvironmentSnapshot {
    // Privacy Mode / disabled Awareness: do not touch the OS at all.
    if !settings.enabled || settings.privacy_mode {
        return EnvironmentSnapshot::default();
    }
    let captured_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let foreground = unsafe { GetForegroundWindow() };
    let foreground_hwnd = hwnd_to_u64(foreground);
    let idle_seconds = last_input_idle_seconds();

    let mut handles: Vec<usize> = Vec::new();
    unsafe {
        EnumWindows(
            Some(enum_windows_proc),
            &mut handles as *mut Vec<usize> as LPARAM,
        );
    }
    let own_pid = std::process::id();
    let process_names = toolhelp_process_names();
    let mut windows = Vec::with_capacity(handles.len());

    for raw in handles {
        let hwnd = raw as HWND;
        unsafe {
            if IsWindowVisible(hwnd) == 0 {
                continue;
            }
            // Tool windows / no-activate helpers (including our own overlay) are not user apps.
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex_style & (WS_EX_TOOLWINDOW as u32 | WS_EX_NOACTIVATE as u32) != 0 {
                continue;
            }
            let mut cloaked: u32 = 0;
            let hr = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                &mut cloaked as *mut u32 as *mut std::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            if hr >= 0 && cloaked != 0 {
                continue;
            }
            let mut class_buf = [0u16; 256];
            let class_len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
            let class_name = if class_len > 0 {
                OsString::from_wide(&class_buf[..class_len as usize])
                    .to_string_lossy()
                    .to_string()
            } else {
                String::new()
            };
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Button"
            ) {
                continue;
            }

            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 || pid == own_pid {
                continue;
            }
            let mut identity = resolve_process_identity(
                process_image_path(pid),
                process_names.get(&pid).map(String::as_str),
            );
            // UWP apps hosted by ApplicationFrameHost: resolve the real app process from the
            // child CoreWindow so the frame host (a shell helper) is not what gets classified
            // or ignored. Unresolved frames fall through and are excluded by SHELL_PROCESSES.
            if identity
                .as_ref()
                .is_some_and(|(name, _)| is_uwp_frame_host(name))
            {
                if let Some(child_pid) = hosted_app_pid(hwnd, pid) {
                    if child_pid != own_pid {
                        if let Some(child_identity) = resolve_process_identity(
                            process_image_path(child_pid),
                            process_names.get(&child_pid).map(String::as_str),
                        ) {
                            if !is_uwp_frame_host(&child_identity.0) {
                                pid = child_pid;
                                identity = Some(child_identity);
                            }
                        }
                    }
                }
            }
            let Some((process_name, process_path)) = identity else {
                continue;
            };
            // Exclusion happens BEFORE reading the window title: ignored apps / disabled
            // categories / own process are never inspected.
            if process_matches_own(&process_name)
                || settings.is_excluded(&process_name, process_path.as_deref())
            {
                continue;
            }

            let title_len = GetWindowTextLengthW(hwnd).clamp(0, 512) as usize;
            let mut title = String::new();
            if title_len > 0 {
                let mut title_buf = vec![0u16; title_len + 1];
                let n = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
                if n > 0 {
                    title = OsString::from_wide(&title_buf[..n as usize])
                        .to_string_lossy()
                        .to_string();
                }
            }
            // Visible top-level windows without a title are tool/background helpers; skip
            // them from the analyzable list (minimized apps keep their title and rect).
            if title.trim().is_empty() {
                continue;
            }

            let minimized = IsIconic(hwnd) != 0;
            let mut rect = window_rect(hwnd, minimized);
            if !rect.is_valid() {
                let mut raw_rect = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetWindowRect(hwnd, &mut raw_rect) != 0 {
                    rect = WindowRect::new(
                        raw_rect.left,
                        raw_rect.top,
                        raw_rect.right - raw_rect.left,
                        raw_rect.bottom - raw_rect.top,
                    );
                }
            }
            let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
            placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            let maximized =
                GetWindowPlacement(hwnd, &mut placement) != 0 && placement.showCmd == 3;
            let fullscreen = !minimized && is_fullscreen_rect(hwnd, &rect);
            let active = foreground_hwnd == Some(raw as u64);
            let display_name =
                desktop_kents_core::environment::display_name_for_process(&process_name);
            windows.push(WindowInfo {
                hwnd: raw as u64,
                pid,
                process_name,
                display_name,
                executable_path: process_path,
                title,
                rect,
                visible: true,
                minimized,
                maximized,
                fullscreen,
                active,
                system_window: false,
            });
        }
    }

    // Stable order independent of EnumWindows z-order: by process then hwnd.
    windows.sort_by(|a, b| {
        process_key(&a.process_name)
            .cmp(&process_key(&b.process_name))
            .then(a.hwnd.cmp(&b.hwnd))
    });
    let mut snapshot = EnvironmentSnapshot {
        available: true,
        captured_at_ms,
        windows,
        foreground_hwnd,
        idle_seconds,
    };
    snapshot.mark_active();
    // Foreground window may have been filtered out (ignored/own/minimized helper).
    if snapshot.foreground_hwnd.is_some() && snapshot.active_window().is_none() {
        snapshot.foreground_hwnd = None;
    }
    snapshot
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if hwnd.is_null() {
        return 1;
    }
    let list = unsafe { &mut *(lparam as *mut Vec<usize>) };
    list.push(hwnd as usize);
    1
}

struct HostedAppSearch {
    frame_pid: u32,
    child_pid: Option<u32>,
}

/// Finds the real UWP app process inside an `ApplicationFrameHost` frame window.
unsafe extern "system" fn hosted_app_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if hwnd.is_null() {
        return 1;
    }
    let search = unsafe { &mut *(lparam as *mut HostedAppSearch) };
    if search.child_pid.is_some() {
        return 0;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 || pid == search.frame_pid {
        return 1;
    }
    let mut class_buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32) };
    if len > 0 {
        let class = OsString::from_wide(&class_buf[..len as usize])
            .to_string_lossy()
            .to_string();
        if class == UWP_CORE_WINDOW_CLASS {
            search.child_pid = Some(pid);
            return 0;
        }
    }
    1
}

/// PID of the real UWP app hosted by `frame_hwnd` (if a child CoreWindow exists).
fn hosted_app_pid(frame_hwnd: HWND, frame_pid: u32) -> Option<u32> {
    let mut search = HostedAppSearch {
        frame_pid,
        child_pid: None,
    };
    unsafe {
        EnumChildWindows(
            frame_hwnd,
            Some(hosted_app_child_proc),
            &mut search as *mut HostedAppSearch as LPARAM,
        );
    }
    search.child_pid
}

fn is_uwp_frame_host(process_name: &str) -> bool {
    process_key(process_name) == UWP_FRAME_HOST_KEY
}

/// Chooses the process identity from an optional executable path and the ToolHelp name table.
///
/// Elevated / protected processes may deny `OpenProcess`, leaving only the ToolHelp process
/// name (path `None`). Keeping the name lets classification and window events continue to work;
/// only path-based classification hints are unavailable.
fn resolve_process_identity(
    path: Option<String>,
    fallback_name: Option<&str>,
) -> Option<(String, Option<String>)> {
    let path = path.filter(|p| !p.trim().is_empty());
    if let Some(full_path) = path.as_deref() {
        if let Some(name) = full_path
            .rsplit(['\\', '/'])
            .next()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            return Some((name.to_string(), path));
        }
    }
    let name = fallback_name
        .map(str::trim)
        .filter(|n| !n.is_empty())?
        .to_string();
    Some((name, None))
}

fn hwnd_to_u64(hwnd: HWND) -> Option<u64> {
    if hwnd.is_null() {
        None
    } else {
        Some(hwnd as usize as u64)
    }
}

fn process_matches_own(process_name: &str) -> bool {
    desktop_kents_core::environment::process_matches(process_name, OWN_PROCESS_NAME)
}

fn last_input_idle_seconds() -> f32 {
    unsafe {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if GetLastInputInfo(&mut info) != 0 {
            let now = GetTickCount();
            let elapsed_ms = now.wrapping_sub(info.dwTime);
            (elapsed_ms as f32 / 1000.0).max(0.0)
        } else {
            0.0
        }
    }
}

fn toolhelp_process_names() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return map;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = OsString::from_wide(&entry.szExeFile[..end])
                    .to_string_lossy()
                    .to_string();
                if !name.is_empty() {
                    map.entry(entry.th32ProcessID).or_insert(name);
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    map
}

fn process_image_path(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok != 0 && size > 0 {
            Some(
                OsString::from_wide(&buf[..size as usize])
                    .to_string_lossy()
                    .to_string(),
            )
        } else {
            None
        }
    }
}

fn window_rect(hwnd: HWND, minimized: bool) -> WindowRect {
    unsafe {
        if minimized {
            // Minimized windows are moved to (-32000,-32000): report their restore position.
            let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
            placement.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(hwnd, &mut placement) != 0 {
                let r = placement.rcNormalPosition;
                return WindowRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
            }
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut rect as *mut RECT as *mut std::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        );
        if hr < 0 {
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return WindowRect::default();
            }
        }
        WindowRect::new(
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )
    }
}

fn is_fullscreen_rect(hwnd: HWND, rect: &WindowRect) -> bool {
    if !rect.is_valid() {
        return false;
    }
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if monitor.is_null() {
            return false;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return false;
        }
        let m = info.rcMonitor;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        // Covering the whole monitor (within 2 px) is treated as fullscreen; a classic caption
        // is allowed only for borderless-looking maximized windows if they really cover the monitor.
        let covers = rect.x <= m.left + 2
            && rect.y <= m.top + 2
            && rect.right() >= m.right - 2
            && rect.bottom() >= m.bottom - 2;
        let layered = (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED as u32) != 0;
        let _ = (style & WS_CAPTION as u32, layered);
        covers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use desktop_kents_core::environment::ApplicationCategory;
    use std::time::Duration;

    #[test]
    fn snapshot_respects_privacy_and_disabled_without_touching_os() {
        let env = WindowsEnvironmentMonitor::new();
        let mut settings = EnvironmentSettings::default();
        settings.privacy_mode = true;
        let snap = env.snapshot(&settings);
        assert!(!snap.available && snap.windows.is_empty());
        settings.privacy_mode = false;
        settings.enabled = false;
        let snap = env.snapshot(&settings);
        assert!(!snap.available);
    }

    #[test]
    fn windows_snapshot_is_available_and_well_formed() {
        let env = WindowsEnvironmentMonitor::new();
        let mut settings = EnvironmentSettings::default();
        // Request a real snapshot; the function must never panic and must exclude our own
        // process, shell helpers and unresolved UWP frame hosts.
        let snap = env.snapshot(&settings);
        assert!(snap.available);
        assert!(snap.idle_seconds.is_finite() && snap.idle_seconds >= 0.0);
        assert!(snap.captured_at_ms > 0);
        for w in &snap.windows {
            assert!(w.visible);
            assert!(!w.title.trim().is_empty());
            assert!(!process_matches_own(&w.process_name));
            assert!(!is_uwp_frame_host(&w.process_name));
            assert_ne!(w.pid, std::process::id());
            assert!(w.hwnd != 0);
            assert!(!desktop_kents_core::environment::SHELL_PROCESSES
                .iter()
                .any(|p| desktop_kents_core::environment::process_matches(p, &w.process_name)));
        }
        // With all categories disabled even system/unknown windows are excluded.
        for c in ApplicationCategory::ALL {
            settings.set_category_enabled(c, false);
        }
        let snap_empty = env.snapshot(&settings);
        assert!(snap_empty.windows.is_empty());
    }

    #[test]
    fn resolve_process_identity_prefers_path_and_keeps_elevated_toolhelp_fallback() {
        let full_path = r"C:\Program Files\JetBrains\PyCharm\pycharm64.exe".to_string();
        let (name, path) = resolve_process_identity(Some(full_path.clone()), Some("pycharm64.exe"))
            .expect("path identity");
        assert_eq!(name, "pycharm64.exe");
        assert_eq!(path.as_deref(), Some(full_path.as_str()));

        // Elevated/protected app: OpenProcess denied → path None, ToolHelp name survives.
        let (name, path) = resolve_process_identity(None, Some("HighIntegrityApp.exe"))
            .expect("toolhelp fallback");
        assert_eq!(name, "HighIntegrityApp.exe");
        assert!(path.is_none(), "no path-dependent classification hint available");

        // Path without a file name also falls back to ToolHelp.
        let (name, path) = resolve_process_identity(Some(r"C:\broken\".into()), Some("fallback.exe"))
            .expect("fallback despite malformed path");
        assert_eq!(name, "fallback.exe");
        assert!(path.is_none());

        assert!(resolve_process_identity(None, None).is_none());
        assert!(resolve_process_identity(Some("   ".into()), Some("  ")).is_none());
    }

    #[test]
    fn uwp_frame_host_detection_is_case_insensitive() {
        assert!(is_uwp_frame_host("ApplicationFrameHost.exe"));
        assert!(is_uwp_frame_host("ApplicationFrameHost"));
        assert!(is_uwp_frame_host("APPLICATIONFRAMEHOST.EXE"));
        assert!(!is_uwp_frame_host("CalculatorApp.exe"));
        assert!(!is_uwp_frame_host("Code.exe"));
        assert!(!is_uwp_frame_host(""));
    }

    #[test]
    fn worker_collects_snapshots_off_thread_and_reports_latency_stats() {
        let monitor = WindowsEnvironmentMonitor::new();
        assert!(monitor.is_async(), "perception worker thread must start");
        let settings = EnvironmentSettings::default();

        // Privacy Mode / disabled: requests are rejected without touching the worker stats.
        let mut private = settings.clone();
        private.privacy_mode = true;
        let requests_before = monitor.stats().requests;
        assert!(!monitor.request_snapshot(&private));
        assert_eq!(monitor.stats().requests, requests_before);
        let mut disabled = settings.clone();
        disabled.enabled = false;
        assert!(!monitor.request_snapshot(&disabled));
        assert_eq!(monitor.stats().requests, requests_before);

        // Requesting must return immediately; the worker collects on its own thread.
        let started = Instant::now();
        assert!(monitor.request_snapshot(&settings));
        let request_time = started.elapsed();
        assert!(
            request_time < Duration::from_millis(50),
            "request_snapshot must not block on Win32: {request_time:?}"
        );

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut snapshot = None;
        while Instant::now() < deadline {
            if let Some(taken) = monitor.take_snapshot() {
                snapshot = Some(taken);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let snapshot = snapshot.expect("worker completes the snapshot");
        assert!(snapshot.available);
        assert!(snapshot.captured_at_ms > 0);

        let stats = monitor.stats();
        assert!(stats.requests >= 1);
        assert!(stats.captures >= 1);
        assert!(stats.max_capture_us >= stats.last_capture_us);
        assert!(stats.max_latency_us >= stats.last_latency_us);
        assert!(stats.last_latency_us >= stats.last_capture_us);

        // The worker remains usable for consecutive captures.
        assert!(monitor.request_snapshot(&settings));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut second = None;
        while Instant::now() < deadline {
            if let Some(taken) = monitor.take_snapshot() {
                second = Some(taken);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(second.is_some(), "second background capture completes");
        assert!(monitor.stats().captures >= 2);
        // Dropping `monitor` joins the worker thread; must not hang.
    }
}
