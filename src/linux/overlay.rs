//! A full-screen, override-redirect window covering one monitor with a frozen copy of that monitor
//! that fades to blurred grayscale; the wheel's monitor also gets the wheel drawn on top.
//!
//! Pixels are drawn on the CPU into a MIT-SHM segment (falling back to plain PutImage over the
//! socket when SHM isn't available, e.g. over SSH).

use super::x11::{Res, X};
use crate::gfx::{self, Rect};
use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::wrapper::ConnectionExt as _;
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::*;

/// Shared memory segment attached to the X server.
struct Shm {
    seg: u32,
    addr: *mut u32,
    len: usize,
}

pub struct Overlay {
    pub win: Window,
    gc: Gcontext,
    pub bounds: Rect,
    shm: Option<Shm>,
    /// Used when SHM isn't available.
    plain: Vec<u32>,
    sharp: Vec<u32>,
    frosted: Vec<u32>,
    bg: Vec<u32>,
    last_t: Option<u32>,
    last_wheel: Option<Rect>,
    pub visible: bool,
}

pub fn shm_available(x: &X) -> bool {
    x.conn.shm_query_version().ok().and_then(|c| c.reply().ok()).is_some()
}

impl Overlay {
    pub fn new(x: &X) -> Res<Overlay> {
        let win = x.conn.generate_id()?;
        let aux = CreateWindowAux::new()
            .override_redirect(1)
            .background_pixel(0)
            .border_pixel(0)
            .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS);
        x.conn.create_window(x.depth, win, x.root, -32000, -32000, 1, 1, 0, WindowClass::INPUT_OUTPUT, x.visual, &aux)?;
        let gc = x.conn.generate_id()?;
        x.conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;
        let _ = x.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"TabWheel overlay");
        Ok(Overlay {
            win,
            gc,
            bounds: Rect::default(),
            shm: None,
            plain: Vec::new(),
            sharp: Vec::new(),
            frosted: Vec::new(),
            bg: Vec::new(),
            last_t: None,
            last_wheel: None,
            visible: false,
        })
    }

    fn pixels(&mut self) -> &mut [u32] {
        match &self.shm {
            Some(s) => unsafe { std::slice::from_raw_parts_mut(s.addr, s.len) },
            None => &mut self.plain,
        }
    }

    fn alloc(&mut self, x: &X, bounds: Rect, use_shm: bool) {
        self.free(x);
        self.bounds = bounds;
        let len = (bounds.w * bounds.h) as usize;
        if use_shm {
            if let Some(s) = create_shm(x, len * 4) {
                self.shm = Some(Shm { seg: s.0, addr: s.1, len });
                return;
            }
        }
        self.plain = vec![0; len];
    }

    fn free(&mut self, x: &X) {
        if let Some(s) = self.shm.take() {
            let _ = x.conn.shm_detach(s.seg);
            let _ = x.conn.sync();
            unsafe { libc::shmdt(s.addr as *const libc::c_void) };
        }
        self.plain = Vec::new();
    }

    /// Grab this monitor (before any of our windows cover it).
    pub fn capture(&mut self, x: &X, bounds: Rect, use_shm: bool) {
        self.last_t = None;
        self.last_wheel = None;
        self.alloc(x, bounds, use_shm);
        let ok = match &self.shm {
            Some(s) => x
                .conn
                .shm_get_image(x.root, bounds.x as i16, bounds.y as i16, bounds.w as u16, bounds.h as u16, !0, ImageFormat::Z_PIXMAP.into(), s.seg, 0)
                .ok()
                .and_then(|c| c.reply().ok())
                .is_some(),
            None => false,
        };
        if !ok {
            // No SHM: fetch over the socket, a band at a time to stay under the request size limit.
            let max = x.conn.maximum_request_bytes().max(1 << 16);
            let band = (max / (bounds.w as usize * 4)).clamp(1, bounds.h as usize) as i32;
            let mut y = 0;
            while y < bounds.h {
                let hgt = band.min(bounds.h - y);
                if let Some(r) = x
                    .conn
                    .get_image(ImageFormat::Z_PIXMAP, x.root, bounds.x as i16, (bounds.y + y) as i16, bounds.w as u16, hgt as u16, !0)
                    .ok()
                    .and_then(|c| c.reply().ok())
                {
                    let w = bounds.w as usize;
                    let px = self.pixels();
                    for (i, c) in r.data.chunks_exact(4).enumerate().take(w * hgt as usize) {
                        px[y as usize * w + i] = u32::from_le_bytes([c[0], c[1], c[2], 0]);
                    }
                }
                y += hgt;
            }
        }
        self.sharp = self.pixels().to_vec();
    }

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

    pub fn show(&mut self, x: &X) {
        let b = self.bounds;
        let aux = ConfigureWindowAux::new().x(b.x).y(b.y).width(b.w as u32).height(b.h as u32).stack_mode(StackMode::ABOVE);
        let _ = x.conn.configure_window(self.win, &aux);
        let _ = x.conn.map_window(self.win);
        let _ = x.conn.configure_window(self.win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        self.visible = true;
        self.present(x, Rect::new(0, 0, b.w, b.h));
    }

    fn update_backdrop(&mut self, t: u32) -> bool {
        if self.sharp.is_empty() || self.last_t == Some(t) {
            return false;
        }
        self.last_t = Some(t);
        let w = self.bounds.w as usize;
        let (sharp, frosted) = (std::mem::take(&mut self.sharp), std::mem::take(&mut self.frosted));
        if !self.bg.is_empty() {
            gfx::blend_into(&mut self.bg, &sharp, &frosted, w, t);
        } else {
            gfx::blend_into(self.pixels(), &sharp, &frosted, w, t);
        }
        self.sharp = sharp;
        self.frosted = frosted;
        true
    }

    pub fn frame_plain(&mut self, x: &X, t: u32) {
        if self.update_backdrop(t) {
            self.present(x, Rect::new(0, 0, self.bounds.w, self.bounds.h));
        }
    }

    pub fn frame_with_wheel(&mut self, x: &X, t: u32, wheel: &Pixmap, center: (i32, i32)) {
        let (w, h) = (self.bounds.w as usize, self.bounds.h as usize);
        if w == 0 || h == 0 {
            return;
        }
        let full = self.update_backdrop(t);
        let wx = center.0 - wheel.width() as i32 / 2;
        let wy = center.1 - wheel.height() as i32 / 2;
        let area = Rect::new(0, 0, self.bounds.w, self.bounds.h);
        let now = Rect::new(wx, wy, wheel.width() as i32, wheel.height() as i32).intersect(&area);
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
        gfx::composite(self.pixels(), w, h, wheel, wx, wy);
        self.last_wheel = now;
        self.present(x, dirty);
    }

    /// Redraw after an Expose.
    pub fn expose(&mut self, x: &X) {
        self.present(x, Rect::new(0, 0, self.bounds.w, self.bounds.h));
    }

    fn present(&mut self, x: &X, r: Rect) {
        if !self.visible || r.w <= 0 || r.h <= 0 {
            return;
        }
        let (bw, bh) = (self.bounds.w as u16, self.bounds.h as u16);
        if let Some(s) = &self.shm {
            let _ = x.conn.shm_put_image(
                self.win,
                self.gc,
                bw,
                bh,
                r.x as u16,
                r.y as u16,
                r.w as u16,
                r.h as u16,
                r.x as i16,
                r.y as i16,
                x.depth,
                ImageFormat::Z_PIXMAP.into(),
                false,
                s.seg,
                0,
            );
            // Wait until the server has read the segment before we draw the next frame into it.
            let _ = x.conn.sync();
            return;
        }
        let max = x.conn.maximum_request_bytes().saturating_sub(64).max(1 << 14);
        let band = (max / (r.w as usize * 4)).clamp(1, r.h as usize) as i32;
        let w = self.bounds.w as usize;
        let mut y = r.y;
        let mut buf = Vec::with_capacity(band as usize * r.w as usize * 4);
        while y < r.bottom() {
            let hgt = band.min(r.bottom() - y);
            buf.clear();
            for row in y..y + hgt {
                let start = row as usize * w + r.x as usize;
                for p in &self.plain[start..start + r.w as usize] {
                    buf.extend_from_slice(&p.to_le_bytes());
                }
            }
            let _ = x.conn.put_image(ImageFormat::Z_PIXMAP, self.win, self.gc, r.w as u16, hgt as u16, r.x as i16, y as i16, 0, x.depth, &buf);
            y += hgt;
        }
        let _ = x.conn.flush();
    }

    pub fn hide_and_clear(&mut self, x: &X) {
        let _ = x.conn.unmap_window(self.win);
        self.visible = false;
        self.free(x);
        self.sharp = Vec::new();
        self.frosted = Vec::new();
        self.bg = Vec::new();
        self.last_t = None;
        self.last_wheel = None;
    }
}

pub fn create_shm(x: &X, bytes: usize) -> Option<(u32, *mut u32)> {
    unsafe {
        let id = libc::shmget(libc::IPC_PRIVATE, bytes, libc::IPC_CREAT | 0o600);
        if id < 0 {
            return None;
        }
        let addr = libc::shmat(id, std::ptr::null(), 0);
        if addr as isize == -1 {
            libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
            return None;
        }
        let seg = x.conn.generate_id().ok()?;
        let attached = x.conn.shm_attach(seg, id as u32, false).ok().map(|c| c.check().is_ok()).unwrap_or(false);
        // Mark for deletion now: it goes away once both sides detach, even if we crash.
        libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
        if !attached {
            libc::shmdt(addr);
            return None;
        }
        Some((seg, addr as *mut u32))
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.right().max(b.right());
    let y1 = a.bottom().max(b.bottom());
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}
