//! A full-screen, never-focused, topmost window covering one monitor with a frozen copy of that
//! monitor that fades to blurred grayscale. The wheel's monitor also gets the wheel drawn on top.
//!
//! Everything is drawn on the CPU into a DIB section and blitted with GDI, which is plenty fast
//! for one fade and a ~700px wheel, and means no GPU runtime to ship.

use super::native::wide;
use super::CONTROLLER;
use crate::gfx::{self, Rect};
use crate::session::Command;
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "TabWheelOverlay";

pub struct Overlay {
    pub hwnd: HWND,
    pub bounds: Rect,
    mem_dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    sharp: Vec<u32>,
    frosted: Vec<u32>,
    /// The backdrop without the wheel (wheel monitor only), so the wheel can be redrawn cheaply.
    bg: Vec<u32>,
    last_t: Option<u32>,
    last_wheel: Option<Rect>,
    pub visible: bool,
}

pub fn register_class() {
    unsafe {
        let name = wide(CLASS);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: name.as_ptr(),
        };
        RegisterClassW(&wc);
    }
}

fn post(cmd: Command) {
    // As with the keyboard hook, end the gesture at the input source. Clearing ACTIVE
    // later in the controller could cancel the next Alt+Tab already queued by the hook.
    if matches!(cmd, Command::Commit | Command::Cancel) {
        super::hook::ACTIVE.store(false, Ordering::SeqCst);
    }
    let target = CONTROLLER.load(Ordering::SeqCst) as HWND;
    unsafe { PostMessageW(target, super::hook::WM_APP_COMMAND, cmd.to_u32() as WPARAM, 0) };
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(std::ptr::null_mut());
            1
        }
        WM_LBUTTONDOWN => {
            post(Command::Commit);
            0
        }
        WM_RBUTTONDOWN => {
            post(Command::Cancel);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as u16 as i16;
            post(if delta > 0 { Command::PagePrev } else { Command::PageNext });
            0
        }
        WM_ERASEBKGND => 1,
        WM_DPICHANGED => 0, // we place ourselves; don't let Windows resize us
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mem = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as HDC;
            let r = ps.rcPaint;
            if !mem.is_null() {
                BitBlt(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top, mem, r.left, r.top, SRCCOPY);
            } else {
                let black = GetStockObject(BLACK_BRUSH);
                FillRect(hdc, &r, black as HBRUSH);
            }
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl Overlay {
    pub fn new() -> Overlay {
        let class = wide(CLASS);
        let title = wide("TabWheel overlay");
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                -32000,
                -32000,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        Overlay {
            hwnd,
            bounds: Rect::default(),
            mem_dc: std::ptr::null_mut(),
            dib: std::ptr::null_mut(),
            old: std::ptr::null_mut(),
            bits: std::ptr::null_mut(),
            sharp: Vec::new(),
            frosted: Vec::new(),
            bg: Vec::new(),
            last_t: None,
            last_wheel: None,
            visible: false,
        }
    }

    fn pixels(&mut self) -> &mut [u32] {
        if self.bits.is_null() {
            return &mut [];
        }
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.bounds.w * self.bounds.h) as usize) }
    }

    fn alloc(&mut self, bounds: Rect) -> bool {
        self.free();
        self.bounds = bounds;
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            self.mem_dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = bounds.w;
            bi.bmiHeader.biHeight = -bounds.h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = std::ptr::null_mut();
            self.dib = CreateDIBSection(self.mem_dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if self.dib.is_null() || bits.is_null() {
                self.free();
                return false;
            }
            self.bits = bits as *mut u32;
            self.old = SelectObject(self.mem_dc, self.dib);
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, self.mem_dc as isize);
        }
        true
    }

    fn free(&mut self) {
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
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
    }

    /// Grab this monitor (before any of our windows cover it).
    pub fn capture(&mut self, bounds: Rect) {
        self.last_t = None;
        self.last_wheel = None;
        if !self.alloc(bounds) {
            self.sharp.clear();
            return;
        }
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            // Fails on the secure desktop and the like: we just show black then.
            BitBlt(self.mem_dc, 0, 0, bounds.w, bounds.h, screen, bounds.x, bounds.y, SRCCOPY);
            ReleaseDC(std::ptr::null_mut(), screen);
        }
        self.sharp = self.pixels().to_vec();
    }

    /// Build the blurred copy. Separate from capture so every monitor is grabbed first.
    pub fn prepare(&mut self, dpi: f32, with_wheel: bool, style: crate::settings::Background) {
        if self.sharp.is_empty() {
            return;
        }
        let shot = gfx::Frame { w: self.bounds.w as usize, h: self.bounds.h as usize, px: std::mem::take(&mut self.sharp) };
        self.frosted = gfx::frosted(&shot, dpi, style).px;
        self.sharp = shot.px;
        if with_wheel {
            self.bg = self.sharp.clone();
        }
    }

    pub fn show(&mut self) {
        let b = self.bounds;
        unsafe {
            SetWindowPos(self.hwnd, HWND_TOPMOST, b.x, b.y, b.w, b.h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.visible = true;
    }

    /// Fade the backdrop to `t` (0..=256). Returns true if anything changed.
    fn update_backdrop(&mut self, t: u32) -> bool {
        if self.sharp.is_empty() || self.last_t == Some(t) {
            return false;
        }
        self.last_t = Some(t);
        let w = self.bounds.w as usize;
        if !self.bg.is_empty() {
            gfx::blend_into(&mut self.bg, &self.sharp, &self.frosted, w, t);
        } else {
            let (sharp, frosted) = (std::mem::take(&mut self.sharp), std::mem::take(&mut self.frosted));
            gfx::blend_into(self.pixels(), &sharp, &frosted, w, t);
            self.sharp = sharp;
            self.frosted = frosted;
        }
        true
    }

    /// A monitor without the wheel: just the fade.
    pub fn frame_plain(&mut self, t: u32) {
        if self.update_backdrop(t) {
            self.present(Rect::new(0, 0, self.bounds.w, self.bounds.h));
        }
    }

    /// The wheel's monitor: fade, then the wheel pixmap centred at `center` (window coordinates).
    pub fn frame_with_wheel(&mut self, t: u32, wheel: &Pixmap, center: (i32, i32)) {
        if self.bits.is_null() {
            return;
        }
        let (w, h) = (self.bounds.w as usize, self.bounds.h as usize);
        let full = self.update_backdrop(t);
        let x = center.0 - wheel.width() as i32 / 2;
        let y = center.1 - wheel.height() as i32 / 2;
        let area = Rect::new(0, 0, self.bounds.w, self.bounds.h);
        let now = Rect::new(x, y, wheel.width() as i32, wheel.height() as i32).intersect(&area);
        let dirty = if full {
            Some(area)
        } else {
            match (now, self.last_wheel) {
                (Some(a), Some(b)) => Some(union(a, b)),
                (a, b) => a.or(b),
            }
        };
        let Some(dirty) = dirty else { return };
        let bg = std::mem::take(&mut self.bg);
        if !bg.is_empty() {
            gfx::copy_rect(self.pixels(), &bg, w, dirty);
        }
        self.bg = bg;
        gfx::composite(self.pixels(), w, h, wheel, x, y);
        self.last_wheel = now;
        self.present(dirty);
    }

    fn present(&self, r: Rect) {
        if self.mem_dc.is_null() || !self.visible {
            return;
        }
        unsafe {
            let hdc = GetDC(self.hwnd);
            BitBlt(hdc, r.x, r.y, r.w, r.h, self.mem_dc, r.x, r.y, SRCCOPY);
            ReleaseDC(self.hwnd, hdc);
        }
    }

    pub fn hide_and_clear(&mut self) {
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        self.visible = false;
        self.free();
        // Give the memory back: a 4K monitor is ~33 MB per copy.
        self.sharp = Vec::new();
        self.frosted = Vec::new();
        self.bg = Vec::new();
        self.last_t = None;
        self.last_wheel = None;
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.right().max(b.right());
    let y1 = a.bottom().max(b.bottom());
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}
