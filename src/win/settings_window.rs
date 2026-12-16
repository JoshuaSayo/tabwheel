//! The settings window on Windows: a normal top-level window whose client area shows the pixels
//! drawn by [`crate::ui::SettingsUi`].

use super::native::{self, wide};
use crate::gfx::Rect;
use crate::settings::Settings;
use crate::text::Fonts;
use crate::ui::{self, Env, Input, Key, SettingsUi};
use std::ffi::c_void;
use windows_sys::core::BOOL;
use std::time::Instant;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "TabWheelSettings";
pub const TIMER_ANIM: usize = 1;
/// Not exported where the other mouse messages are.
const WM_MOUSELEAVE: u32 = 0x02A3;
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;

pub fn register_class() {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let name = wide(CLASS);
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: LoadIconW(hinst, 1 as _), // the exe's icon resource
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: name.as_ptr(),
        };
        RegisterClassW(&wc);
    }
}

pub struct SettingsWindow {
    pub hwnd: HWND,
    pub ui: SettingsUi,
    /// Device pixels per logical pixel of the UI.
    scale: f32,
    mem_dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
    pm: Option<Pixmap>,
    last_tick: Instant,
    tracking: bool,
}

/// The UI scale for a monitor: its DPI, shrunk if the window wouldn't fit the work area.
fn fit_scale(work: Rect, dpi: f32) -> f32 {
    let w = work.w as f32 / dpi;
    let h = work.h as f32 / dpi;
    dpi * 1f32.min(w * 0.95 / ui::WIDTH).min((h * 0.92 - 40.0) / ui::HEIGHT).max(0.5)
}

impl SettingsWindow {
    pub fn open(welcome: bool) -> Option<SettingsWindow> {
        let (work, dpi) = native::work_area_at_cursor();
        let scale = fit_scale(work, dpi);
        let (cw, ch) = ((ui::WIDTH * scale).round() as i32, (ui::HEIGHT * scale).round() as i32);
        unsafe {
            let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, (dpi * 96.0).round() as u32);
            let (ww, wh) = (r.right - r.left, r.bottom - r.top);
            let x = work.x + (work.w - ww).max(0) / 2;
            let y = work.y + (work.h - wh).max(0) / 2;
            let title = wide(if welcome { "Welcome to TabWheel" } else { "TabWheel settings" });
            let class = wide(CLASS);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                title.as_ptr(),
                STYLE,
                x,
                y,
                ww,
                wh,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            // Dark title bar to match (Windows 10 2004+ / 11; ignored elsewhere).
            let on: BOOL = 1;
            DwmSetWindowAttribute(hwnd, 20, &on as *const BOOL as *const c_void, 4);
            let caption: u32 = 0x0012_0D0B; // #0B0D12 as COLORREF (Windows 11)
            DwmSetWindowAttribute(hwnd, 35, &caption as *const u32 as *const c_void, 4);

            let mut win = SettingsWindow {
                hwnd,
                ui: SettingsUi::new(welcome),
                scale,
                mem_dc: std::ptr::null_mut(),
                dib: std::ptr::null_mut(),
                old: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                w: 0,
                h: 0,
                pm: None,
                last_tick: Instant::now(),
                tracking: false,
            };
            win.alloc();
            SetTimer(hwnd, TIMER_ANIM, 10, None);
            Some(win)
        }
    }

    /// (Re)create the back buffer for the current client size.
    fn alloc(&mut self) {
        self.free();
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut r);
            let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
            let screen = GetDC(std::ptr::null_mut());
            self.mem_dc = CreateCompatibleDC(screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = std::ptr::null_mut();
            self.dib = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            ReleaseDC(std::ptr::null_mut(), screen);
            if self.dib.is_null() || bits.is_null() {
                self.free();
                return;
            }
            self.old = SelectObject(self.mem_dc, self.dib);
            self.bits = bits as *mut u32;
            self.w = w;
            self.h = h;
            self.pm = Pixmap::new(w as u32, h as u32);
        }
    }

    fn free(&mut self) {
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old.is_null() {
                    SelectObject(self.mem_dc, self.old);
                }
                DeleteDC(self.mem_dc);
            }
            if !self.dib.is_null() {
                DeleteObject(self.dib);
            }
        }
        self.mem_dc = std::ptr::null_mut();
        self.dib = std::ptr::null_mut();
        self.old = std::ptr::null_mut();
        self.bits = std::ptr::null_mut();
        self.pm = None;
    }

    pub fn to_logical(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp & 0xFFFF) as u16 as i16 as f32;
        let y = ((lp >> 16) & 0xFFFF) as u16 as i16 as f32;
        (x / self.scale, y / self.scale)
    }

    /// Draw everything and show it.
    pub fn render(&mut self, fonts: &mut Fonts, settings: &Settings, env: &Env) {
        let Some(pm) = self.pm.as_mut() else { return };
        self.ui.render(pm, fonts, self.scale, settings, env);
        self.present(0, 0, self.w, self.h);
    }

    /// Advance and redraw the preview (called from the animation timer).
    pub fn tick(&mut self, fonts: &mut Fonts, settings: &Settings) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32();
        self.last_tick = now;
        if unsafe { IsIconic(self.hwnd) } != 0 {
            return;
        }
        self.ui.tick(dt, settings);
        let Some(pm) = self.pm.as_mut() else { return };
        let (x, y, w, h) = self.ui.render_preview(pm, fonts, self.scale, settings);
        self.present(x, y, w, h);
    }

    /// Copy a region of the pixmap into the DIB and onto the screen.
    fn present(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let Some(pm) = self.pm.as_ref() else { return };
        if self.bits.is_null() {
            return;
        }
        let x0 = x.clamp(0, self.w);
        let y0 = y.clamp(0, self.h);
        let x1 = (x + w).clamp(0, self.w);
        let y1 = (y + h).clamp(0, self.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let stride = self.w as usize;
        let dst = unsafe { std::slice::from_raw_parts_mut(self.bits, stride * self.h as usize) };
        let src = pm.data();
        for row in y0..y1 {
            let o = row as usize * stride;
            for col in x0..x1 {
                let i = o + col as usize;
                let p = &src[i * 4..i * 4 + 4];
                dst[i] = ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32;
            }
        }
        unsafe {
            let dc = GetDC(self.hwnd);
            BitBlt(dc, x0, y0, x1 - x0, y1 - y0, self.mem_dc, x0, y0, SRCCOPY);
            ReleaseDC(self.hwnd, dc);
        }
    }

    pub fn paint(&mut self) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(self.hwnd, &mut ps);
            if !self.mem_dc.is_null() {
                BitBlt(dc, 0, 0, self.w, self.h, self.mem_dc, 0, 0, SRCCOPY);
            }
            EndPaint(self.hwnd, &ps);
        }
    }

    /// The window moved to a monitor with another DPI.
    pub fn dpi_changed(&mut self, suggested: &RECT) {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd) as f32 / 96.0;
            let (work, _) = native::work_area_at_cursor();
            self.scale = fit_scale(work, dpi);
            let (cw, ch) = ((ui::WIDTH * self.scale).round() as i32, (ui::HEIGHT * self.scale).round() as i32);
            let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
            AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, (dpi * 96.0).round() as u32);
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                suggested.left,
                suggested.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.alloc();
    }

    pub fn show(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNORMAL);
            SetForegroundWindow(self.hwnd);
        }
    }

    /// Bring it back to the front (it's already open).
    pub fn focus(&self) {
        unsafe {
            if IsIconic(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_RESTORE);
            }
            native::activate_window(self.hwnd);
        }
    }

    /// Ask for a WM_MOUSELEAVE when the pointer goes.
    pub fn track_leave(&mut self) {
        if self.tracking {
            return;
        }
        let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
        unsafe { TrackMouseEvent(&mut t) };
        self.tracking = true;
    }

    pub fn left(&mut self) {
        self.tracking = false;
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, TIMER_ANIM);
            DestroyWindow(self.hwnd);
        }
        self.free();
    }
}

/// Translate a key to the UI's keys.
fn key(vk: u16) -> Option<Key> {
    Some(match vk {
        VK_ESCAPE => Key::Escape,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Space,
        VK_TAB => Key::Tab { reverse: unsafe { GetKeyState(VK_SHIFT as i32) } < 0 },
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        _ => return None,
    })
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // The app state may be busy further up the stack (e.g. while the window is being created or
    // destroyed); then the default handling is fine.
    let handled = super::with_app(|a| {
        let w = a.settings_win.as_mut()?;
        if w.hwnd != hwnd {
            return None;
        }
        match msg {
            WM_PAINT => {
                w.paint();
                Some(0)
            }
            WM_ERASEBKGND => Some(1),
            WM_TIMER if wp == TIMER_ANIM => {
                a.settings_tick();
                Some(0)
            }
            WM_MOUSEMOVE => {
                w.track_leave();
                let (x, y) = w.to_logical(lp);
                a.settings_input(Input::Move(x, y));
                Some(0)
            }
            WM_MOUSELEAVE => {
                w.left();
                a.settings_input(Input::Leave);
                Some(0)
            }
            WM_LBUTTONDOWN => {
                SetCapture(hwnd);
                let (x, y) = w.to_logical(lp);
                a.settings_input(Input::Down(x, y));
                Some(0)
            }
            WM_LBUTTONUP => {
                ReleaseCapture();
                let (x, y) = w.to_logical(lp);
                a.settings_input(Input::Up(x, y));
                Some(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp >> 16) & 0xFFFF) as u16 as i16 as f32 / 120.0;
                a.settings_input(Input::Scroll(-delta));
                Some(0)
            }
            WM_KEYDOWN => {
                let k = key(wp as u16)?;
                a.settings_input(Input::Key(k));
                Some(0)
            }
            WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
                let cursor = if w.ui.wants_hand() { IDC_HAND } else { IDC_ARROW };
                SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
                Some(1)
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                w.dpi_changed(r);
                a.settings_redraw();
                Some(0)
            }
            WM_CLOSE => {
                a.close_settings();
                Some(0)
            }
            _ => None,
        }
    })
    .flatten();
    match handled {
        Some(r) => r,
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
