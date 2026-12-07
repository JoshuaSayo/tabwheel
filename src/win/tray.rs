//! Tray icon and its menu.

use super::native::wide;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_TRAY: u32 = WM_APP + 2;

pub const ID_ENABLED: usize = 1;
pub const ID_SOUNDS: usize = 2;
pub const ID_STARTUP: usize = 3;
pub const ID_SETTINGS: usize = 4;
pub const ID_EXIT: usize = 5;
pub const ID_UPDATE: usize = 6;

/// Sent to the tray callback when the user clicks a balloon notification.
pub const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

fn copy_into(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

pub struct Tray {
    hwnd: HWND,
    icon: HICON,
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        Tray { hwnd, icon: make_icon() }
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        nid
    }

    /// Add the icon (again, after Explorer restarts).
    pub fn add(&self) {
        let mut nid = self.data();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = self.icon;
        copy_into(&mut nid.szTip, "TabWheel (Alt+Tab weapon wheel)");
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
    }

    /// Show a notification from the tray icon. Clicking it sends NIN_BALLOONUSERCLICK.
    pub fn balloon(&self, title: &str, text: &str) {
        let mut nid = self.data();
        nid.uFlags = NIF_INFO;
        copy_into(&mut nid.szInfoTitle, title);
        copy_into(&mut nid.szInfo, text);
        nid.dwInfoFlags = NIIF_NONE;
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    pub fn remove(&self) {
        let nid = self.data();
        unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
    }

}

/// Show the menu at the cursor and return the chosen item id (0 = none).
pub fn show_menu(hwnd: HWND, enabled: bool, sounds: bool, startup: bool, update: Option<&str>) -> usize {
        unsafe {
            let m = CreatePopupMenu();
            let add = |flags: u32, id: usize, text: &str| {
                let t = wide(text);
                AppendMenuW(m, flags, id, t.as_ptr());
            };
            let check = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
            add(MF_STRING, ID_SETTINGS, "Settings…");
            SetMenuDefaultItem(m, ID_SETTINGS as u32, 0);
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            add(MF_STRING | check(enabled), ID_ENABLED, "Replace Alt+Tab");
            add(MF_STRING | check(sounds), ID_SOUNDS, "Click sounds");
            add(MF_STRING | check(startup), ID_STARTUP, "Start with Windows");
            AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
            if let Some(v) = update {
                add(MF_STRING, ID_UPDATE, &format!("Update to {v}…"));
            }
            add(MF_STRING, ID_EXIT, "Exit");

            let mut p = POINT { x: 0, y: 0 };
            GetCursorPos(&mut p);
            // Required so the menu closes when you click elsewhere.
            SetForegroundWindow(hwnd);
            let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, 0, hwnd, std::ptr::null());
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(m);
            id as usize
        }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
        if !self.icon.is_null() {
            unsafe { DestroyIcon(self.icon) };
        }
    }
}

/// The wheel icon from `crate::tray_icon`, as an HICON.
fn make_icon() -> HICON {
    let size = 32u32;
    let pm = crate::tray_icon(size);
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = size as i32;
        bi.bmiHeader.biHeight = -(size as i32);
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dc = GetDC(std::ptr::null_mut());
        let color = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        ReleaseDC(std::ptr::null_mut(), dc);
        if color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let out = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        for (o, p) in out.iter_mut().zip(pm.pixels()) {
            let c = p.demultiply();
            *o = ((c.alpha() as u32) << 24) | ((c.red() as u32) << 16) | ((c.green() as u32) << 8) | c.blue() as u32;
        }
        let mask_bits = vec![0u8; (size * size / 8) as usize];
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, mask_bits.as_ptr() as *const c_void);
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}
