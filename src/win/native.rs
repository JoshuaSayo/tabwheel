//! Small Win32 helpers.

use crate::gfx::Rect;
use std::ffi::c_void;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Null-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn rect(r: &RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn set_cursor_pos(x: i32, y: i32) {
    unsafe { SetCursorPos(x, y) };
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub handle: HMONITOR,
    pub bounds: Rect,
    /// 1-based, numbered left to right.
    pub number: usize,
}

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> BOOL {
        let list = &mut *(data as *mut Vec<Screen>);
        list.push(Screen { handle: h, bounds: rect(&*r), number: 0 });
        1
    }
    let mut list: Vec<Screen> = Vec::new();
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(cb), &mut list as *mut _ as LPARAM) };
    list.sort_by_key(|s| (s.bounds.x, s.bounds.y));
    for (i, s) in list.iter_mut().enumerate() {
        s.number = i + 1;
    }
    list
}

/// Which screen (1-based) a window is on, or 0 if unknown.
pub fn screen_of(hwnd: HWND, screens: &[Screen]) -> usize {
    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    screens.iter().find(|s| s.handle == mon).map(|s| s.number).unwrap_or(0)
}

/// The monitor under the cursor: its bounds and DPI scale (1.0 = 96 DPI).
/// Work area (screen minus taskbar) and DPI scale of the monitor under the cursor.
pub fn work_area_at_cursor() -> (Rect, f32) {
    let (x, y) = cursor_pos();
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) != 0 {
            dx = 96;
        }
        (rect(&mi.rcWork), dx as f32 / 96.0)
    }
}

pub fn monitor_at_cursor() -> (Rect, f32) {
    let (x, y) = cursor_pos();
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) != 0 {
            dx = 96;
        }
        (rect(&mi.rcMonitor), dx as f32 / 96.0)
    }
}

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut size) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..size as usize]))
    }
}

pub fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

/// Bring a window to the front, working around the foreground-lock rules.
pub fn activate_window(hwnd: HWND) {
    unsafe {
        if IsWindow(hwnd) == 0 {
            return;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        let fg_thread = if fg.is_null() { 0 } else { GetWindowThreadProcessId(fg, std::ptr::null_mut()) };
        let my_thread = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != my_thread && AttachThreadInput(my_thread, fg_thread, 1) != 0;
        SetForegroundWindow(hwnd);
        BringWindowToTop(hwnd);
        if attached {
            AttachThreadInput(my_thread, fg_thread, 0);
        }
        if GetForegroundWindow() != hwnd {
            SwitchToThisWindow(hwnd, 1);
        }
    }
}

/// Unassigned virtual key, injected so a lone Alt release doesn't open the target app's menu bar.
pub const VK_DUMMY: u16 = 0xE8;

fn key(vk: u16, up: bool, extended: bool) {
    let mut flags = 0;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    unsafe { keybd_event(vk as u8, 0, flags, 0) };
}

pub fn tap_dummy_key() {
    key(VK_DUMMY, false, false);
    key(VK_DUMMY, true, false);
}

/// Press Ctrl+Win+Left/Right, the built-in shortcut for moving between virtual desktops,
/// so Windows plays its normal slide animation.
pub fn tap_switch_desktop(right: bool) {
    let arrow = if right { VK_RIGHT } else { VK_LEFT };
    key(VK_LCONTROL, false, false);
    key(VK_LWIN, false, true);
    key(arrow, false, true);
    key(arrow, true, true);
    key(VK_LWIN, true, true);
    key(VK_LCONTROL, true, false);
}

// ---------- registry (HKCU) ----------

pub fn reg_get_binary(subkey: &str, value: &str) -> Option<Vec<u8>> {
    reg_get(subkey, value, RRF_RT_REG_BINARY)
}

pub fn reg_get_string(subkey: &str, value: &str) -> Option<String> {
    let bytes = reg_get(subkey, value, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)?;
    let words: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(from_wide(&words))
}

fn reg_get(subkey: &str, value: &str, flags: u32) -> Option<Vec<u8>> {
    let (k, v) = (wide(subkey), wide(value));
    unsafe {
        let mut size = 0u32;
        let rc = RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), std::ptr::null_mut(), &mut size);
        if rc != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let rc = RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), flags, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut size);
        if rc != ERROR_SUCCESS {
            return None;
        }
        buf.truncate(size as usize);
        Some(buf)
    }
}

pub fn reg_set_string(subkey: &str, value: &str, data: &str) -> bool {
    let (k, v, d) = (wide(subkey), wide(value), wide(data));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), REG_SZ, d.as_ptr() as *const c_void, (d.len() * 2) as u32) == ERROR_SUCCESS }
}

pub fn reg_delete(subkey: &str, value: &str) {
    let (k, v) = (wide(subkey), wide(value));
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr()) };
}

pub fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn shell_open(path: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    if super::admin::is_elevated() {
        // Don't hand administrator rights to whatever we open (a pinned app, the settings file).
        return super::admin::open_unelevated(path);
    }
    let (verb, file) = (wide("open"), wide(path));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    r as isize > 32
}

pub fn message_box(text: &str) {
    let (t, c) = (wide(text), wide("TabWheel"));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR) };
}

/// Is a Direct3D app (a game, usually) in exclusive fullscreen? Then it owns the screen and
/// nothing else, our overlay included, can draw over it.
pub fn exclusive_fullscreen() -> bool {
    use windows_sys::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
    let mut state = 0;
    unsafe { SHQueryUserNotificationState(&mut state) >= 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN }
}

/// Minimize a game in exclusive fullscreen so it gives the screen back, and wait (up to 3 s) until
/// it has. Games leave fullscreen when minimized, the same as when Windows' Alt+Tab switches away.
pub fn leave_fullscreen(hwnd: HWND) {
    unsafe { ShowWindowAsync(hwnd, SW_MINIMIZE) };
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if !exclusive_fullscreen() && unsafe { IsIconic(hwnd) } != 0 {
            break;
        }
    }
    // Let a resolution change settle before the screen is captured.
    std::thread::sleep(std::time::Duration::from_millis(250));
}
