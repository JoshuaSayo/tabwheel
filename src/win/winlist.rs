//! App windows in Alt+Tab order, their names and 48px shell icons.

use super::desktops::VirtualDesktops;
use super::native::{from_wide, process_path, screen_of, wide, window_pid, Screen};
use crate::gfx::pixmap_from_argb;
use crate::wheel::{DesktopId, Icon, WheelItem};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use windows_sys::core::GUID;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows_sys::Win32::UI::Controls::{ImageList_GetIcon, ILD_TRANSPARENT};
use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHGetImageList, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Cloaked by the shell: how Windows hides windows that live on another virtual desktop.
const DWM_CLOAKED_SHELL: u32 = 0x2;
const IID_IIMAGELIST: GUID = GUID::from_u128(0x46EB5926_582E_4017_9FDF_E8998DAA0950);

#[derive(Default)]
pub struct WindowList {
    names: HashMap<String, String>,
    icons: HashMap<String, Option<Icon>>,
}

fn cloaked(hwnd: HWND) -> u32 {
    let mut v = 0u32;
    let hr = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut v as *mut u32 as *mut c_void, 4) };
    if hr == 0 { v } else { 0 }
}

fn window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

fn enum_windows(mut f: impl FnMut(HWND) -> bool, parent: Option<HWND>) {
    unsafe extern "system" fn cb(h: HWND, data: LPARAM) -> BOOL {
        let f = &mut *(data as *mut &mut dyn FnMut(HWND) -> bool);
        f(h) as BOOL
    }
    let mut dynf: &mut dyn FnMut(HWND) -> bool = &mut f;
    let data = &mut dynf as *mut _ as LPARAM;
    unsafe {
        match parent {
            None => EnumWindows(Some(cb), data),
            Some(p) => EnumChildWindows(p, Some(cb), data),
        };
    }
}

fn file_stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

impl WindowList {
    /// App windows in Alt+Tab order (most recently used first), from every virtual desktop.
    /// Windows on the current desktop get `current` as their desktop id.
    pub fn windows(&mut self, vd: &VirtualDesktops, exclude: &[HWND], current: DesktopId, others: &[DesktopId], screens: &[Screen]) -> Vec<WheelItem> {
        let mut result = Vec::new();
        let shell = unsafe { GetShellWindow() };
        let my_pid = std::process::id();
        let mut hwnds = Vec::new();
        enum_windows(
            |h| {
                hwnds.push(h);
                true
            },
            None,
        );

        for h in hwnds {
            unsafe {
                if h == shell || exclude.contains(&h) || IsWindowVisible(h) == 0 {
                    continue;
                }
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                if ex & WS_EX_APPWINDOW == 0 {
                    if ex & WS_EX_TOOLWINDOW != 0 || ex & WS_EX_NOACTIVATE != 0 {
                        continue;
                    }
                    if !GetWindow(h, GW_OWNER).is_null() {
                        continue;
                    }
                }
            }

            // Windows hides ("cloaks") windows on other virtual desktops. Keep those, skip anything else that's cloaked.
            let mut desktop = current;
            let c = cloaked(h);
            if c != 0 {
                if c & DWM_CLOAKED_SHELL == 0 || others.is_empty() {
                    continue;
                }
                desktop = vd.window_desktop(h);
                if desktop == current || !others.contains(&desktop) {
                    continue;
                }
            }

            let title = window_text(h);
            if title.is_empty() {
                continue;
            }
            let pid = window_pid(h);
            if pid == my_pid {
                continue;
            }
            let mut exe = process_path(pid);

            // Store apps live inside ApplicationFrameHost; find the real app process from a child window.
            if exe.as_deref().map(|e| file_stem(e).eq_ignore_ascii_case("ApplicationFrameHost")).unwrap_or(false) {
                let mut real = 0u32;
                enum_windows(
                    |child| {
                        let cp = window_pid(child);
                        if cp != pid {
                            real = cp;
                            return false;
                        }
                        true
                    },
                    Some(h),
                );
                if real != 0 {
                    if let Some(p) = process_path(real) {
                        exe = Some(p);
                    }
                }
            }

            let name = match &exe {
                Some(e) => self.app_name(e, &title),
                None => title.clone(),
            };
            let icon = exe.as_deref().and_then(|e| self.icon(e));
            result.push(WheelItem {
                win: h as u64,
                exe,
                name,
                subtitle: title,
                icon,
                desktop,
                screen: if screens.len() > 1 { screen_of(h, screens) } else { 0 },
            });
        }
        result
    }

    fn app_name(&mut self, exe: &str, fallback: &str) -> String {
        let key = exe.to_lowercase();
        if let Some(n) = self.names.get(&key) {
            return n.clone();
        }
        let mut name = version_string(exe, "FileDescription")
            .or_else(|| version_string(exe, "ProductName"))
            .unwrap_or_else(|| if fallback.is_empty() { file_stem(exe) } else { file_stem(exe) });
        if name.chars().count() > 28 {
            name = file_stem(exe);
        }
        self.names.insert(key, name.clone());
        name
    }

    pub fn icon(&mut self, exe: &str) -> Option<Icon> {
        let key = exe.to_lowercase();
        if let Some(i) = self.icons.get(&key) {
            return i.clone();
        }
        let icon = shell_icon(exe).map(Rc::new);
        self.icons.insert(key, icon.clone());
        icon
    }
}

/// A string from the exe's version resource (e.g. "FileDescription").
fn version_string(exe: &str, field: &str) -> Option<String> {
    let path = wide(exe);
    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(path.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr() as *mut c_void) == 0 {
            return None;
        }
        let mut langs: Vec<(u16, u16)> = Vec::new();
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let tr = wide(r"\VarFileInfo\Translation");
        if VerQueryValueW(data.as_ptr() as *const c_void, tr.as_ptr(), &mut ptr, &mut len) != 0 && !ptr.is_null() {
            let pairs = std::slice::from_raw_parts(ptr as *const u16, (len / 2) as usize);
            for c in pairs.chunks_exact(2) {
                langs.push((c[0], c[1]));
            }
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)]);
        for (lang, cp) in langs {
            let q = wide(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\{field}"));
            let mut p: *mut c_void = std::ptr::null_mut();
            let mut l = 0u32;
            if VerQueryValueW(data.as_ptr() as *const c_void, q.as_ptr(), &mut p, &mut l) != 0 && !p.is_null() && l > 0 {
                let s = from_wide(std::slice::from_raw_parts(p as *const u16, l as usize));
                let s = s.trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }
}

/// 48x48 icon from the system image list (much crisper than the 32px associated icon).
fn shell_icon(path: &str) -> Option<tiny_skia::Pixmap> {
    let p = wide(path);
    unsafe {
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        let size = std::mem::size_of::<SHFILEINFOW>() as u32;
        if SHGetFileInfoW(p.as_ptr(), 0, &mut sfi, size, SHGFI_SYSICONINDEX) != 0 {
            let mut list: *mut c_void = std::ptr::null_mut();
            if SHGetImageList(SHIL_EXTRALARGE as i32, &IID_IIMAGELIST, &mut list) >= 0 && !list.is_null() {
                let hicon = ImageList_GetIcon(list as _, sfi.iIcon, ILD_TRANSPARENT);
                // SHGetImageList hands back a COM object; drop our reference.
                let vtbl = *(list as *const *const [usize; 3]);
                let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute((*vtbl)[2]);
                release(list);
                if !hicon.is_null() {
                    let pm = icon_to_pixmap(hicon);
                    DestroyIcon(hicon);
                    if pm.is_some() {
                        return pm;
                    }
                }
            }
        }
        // Fallback: the 32px associated icon.
        let mut sfi: SHFILEINFOW = std::mem::zeroed();
        if SHGetFileInfoW(p.as_ptr(), 0, &mut sfi, size, SHGFI_ICON | SHGFI_LARGEICON) != 0 && !sfi.hIcon.is_null() {
            let pm = icon_to_pixmap(sfi.hIcon);
            DestroyIcon(sfi.hIcon);
            return pm;
        }
        None
    }
}

unsafe fn icon_to_pixmap(hicon: HICON) -> Option<tiny_skia::Pixmap> {
    let mut info: ICONINFO = std::mem::zeroed();
    if GetIconInfo(hicon, &mut info) == 0 {
        return None;
    }
    let result = (|| {
        let color = info.hbmColor;
        if color.is_null() {
            return None;
        }
        let mut bm: BITMAP = std::mem::zeroed();
        if GetObjectW(color, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut c_void) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        if w <= 0 || h <= 0 {
            return None;
        }
        let px = read_bits(color, w, h)?;
        let mut argb: Vec<u32> = px.clone();
        if argb.iter().all(|p| p >> 24 == 0) {
            // No alpha channel: use the AND mask (black = opaque).
            let mask = if info.hbmMask.is_null() { None } else { read_bits(info.hbmMask, w, h) };
            for (i, p) in argb.iter_mut().enumerate() {
                let transparent = mask.as_ref().map(|m| m[i] & 0xFFFFFF != 0).unwrap_or(false);
                *p = if transparent { 0 } else { *p | 0xFF00_0000 };
            }
        }
        pixmap_from_argb(w as u32, h as u32, argb.into_iter())
    })();
    if !info.hbmColor.is_null() {
        DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.is_null() {
        DeleteObject(info.hbmMask);
    }
    result
}

unsafe fn read_bits(bmp: HBITMAP, w: i32, h: i32) -> Option<Vec<u32>> {
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h; // top-down
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    let mut px = vec![0u32; (w * h) as usize];
    let dc = GetDC(std::ptr::null_mut());
    let n = GetDIBits(dc, bmp, 0, h as u32, px.as_mut_ptr() as *mut c_void, &mut bi, DIB_RGB_COLORS);
    ReleaseDC(std::ptr::null_mut(), dc);
    (n != 0).then_some(px)
}
