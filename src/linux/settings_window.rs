//! The settings window on Linux: a normal X11 top-level window showing the pixels drawn by
//! [`crate::ui::SettingsUi`], through MIT-SHM when available.

use super::overlay::create_shm;
use super::x11::{Res, X};
use crate::gfx::Rect;
use crate::settings::Settings;
use crate::text::Fonts;
use crate::ui::{self, Env, Key, SettingsUi};
use std::time::Instant;
use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::wrapper::ConnectionExt as _;

pub struct SettingsWindow {
    pub win: Window,
    gc: Gcontext,
    pub ui: SettingsUi,
    scale: f32,
    w: u16,
    h: u16,
    pm: Option<Pixmap>,
    shm: Option<(u32, *mut u32)>,
    plain: Vec<u32>,
    last_tick: Instant,
    hand: Cursor,
    hand_shown: bool,
}

impl SettingsWindow {
    pub fn open(x: &X, welcome: bool, use_shm: bool) -> Res<SettingsWindow> {
        // Centre on the monitor with the pointer, shrinking the UI if it wouldn't fit.
        let (px, py) = x.pointer();
        let monitors = x.monitors();
        let mon = monitors
            .iter()
            .copied()
            .find(|m| m.contains(px, py))
            .or_else(|| monitors.first().copied())
            .unwrap_or(Rect::new(0, 0, x.width as i32, x.height as i32));
        let dpi = x.dpi_scale();
        let fit = 1f32
            .min(mon.w as f32 / dpi * 0.95 / ui::WIDTH)
            .min((mon.h as f32 / dpi * 0.9 - 40.0) / ui::HEIGHT)
            .max(0.5);
        let scale = dpi * fit;
        let (w, h) = ((ui::WIDTH * scale).round() as u16, (ui::HEIGHT * scale).round() as u16);
        let (wx, wy) = (mon.x + (mon.w - w as i32).max(0) / 2, mon.y + (mon.h - h as i32).max(0) / 2);

        let win = x.conn.generate_id()?;
        let aux = CreateWindowAux::new().background_pixel(0x0B0D12).border_pixel(0).event_mask(
            EventMask::EXPOSURE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::LEAVE_WINDOW
                | EventMask::KEY_PRESS
                | EventMask::STRUCTURE_NOTIFY,
        );
        x.conn.create_window(x.depth, win, x.root, wx as i16, wy as i16, w, h, 0, WindowClass::INPUT_OUTPUT, x.visual, &aux)?;
        let gc = x.conn.generate_id()?;
        x.conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0))?;

        let title = if welcome { "Welcome to TabWheel" } else { "TabWheel settings" };
        x.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, title.as_bytes())?;
        x.conn.change_property8(PropMode::REPLACE, win, x.atoms._NET_WM_NAME, x.atoms.UTF8_STRING, title.as_bytes())?;
        x.conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"tabwheel\0TabWheel\0")?;
        x.conn.change_property32(PropMode::REPLACE, win, x.atoms.WM_PROTOCOLS, AtomEnum::ATOM, &[x.atoms.WM_DELETE_WINDOW])?;
        // Fixed size, and our position (USPosition | PMinSize | PMaxSize).
        let mut hints = [0u32; 18];
        hints[0] = 1 | 16 | 32;
        hints[1] = wx as u32;
        hints[2] = wy as u32;
        hints[5] = w as u32;
        hints[6] = h as u32;
        hints[7] = w as u32;
        hints[8] = h as u32;
        x.conn.change_property32(PropMode::REPLACE, win, AtomEnum::WM_NORMAL_HINTS, AtomEnum::WM_SIZE_HINTS, &hints)?;
        let mut icon: Vec<u32> = Vec::new();
        for size in [32u32, 64] {
            let pm = crate::tray_icon(size);
            icon.push(size);
            icon.push(size);
            icon.extend(pm.pixels().iter().map(|p| {
                let c = p.demultiply();
                ((c.alpha() as u32) << 24) | ((c.red() as u32) << 16) | ((c.green() as u32) << 8) | c.blue() as u32
            }));
        }
        x.conn.change_property32(PropMode::REPLACE, win, x.atoms._NET_WM_ICON, AtomEnum::CARDINAL, &icon)?;
        let pid = std::process::id();
        x.conn.change_property32(PropMode::REPLACE, win, x.atoms._NET_WM_PID, AtomEnum::CARDINAL, &[pid])?;

        // A hand cursor for buttons, from the standard cursor font (XC_hand2 = 60).
        let font = x.conn.generate_id()?;
        x.conn.open_font(font, b"cursor")?;
        let hand = x.conn.generate_id()?;
        x.conn.create_glyph_cursor(hand, font, font, 60, 61, 0, 0, 0, 0xFFFF, 0xFFFF, 0xFFFF)?;
        x.conn.close_font(font)?;

        let len = w as usize * h as usize;
        let shm = if use_shm { create_shm(x, len * 4) } else { None };
        let plain = if shm.is_none() { vec![0u32; len] } else { Vec::new() };
        Ok(SettingsWindow {
            win,
            gc,
            ui: SettingsUi::new(welcome),
            scale,
            w,
            h,
            pm: Pixmap::new(w as u32, h as u32),
            shm,
            plain,
            last_tick: Instant::now(),
            hand,
            hand_shown: false,
        })
    }

    pub fn show(&self, x: &X) {
        let _ = x.conn.map_window(self.win);
        let _ = x.conn.flush();
    }

    pub fn focus(&self, x: &X) {
        let _ = x.conn.map_window(self.win);
        x.activate(self.win);
    }

    pub fn to_logical(&self, px: i16, py: i16) -> (f32, f32) {
        (px as f32 / self.scale, py as f32 / self.scale)
    }

    pub fn render(&mut self, x: &X, fonts: &mut Fonts, settings: &Settings, env: &Env) {
        let Some(pm) = self.pm.as_mut() else { return };
        self.ui.render(pm, fonts, self.scale, settings, env);
        self.present(x, Rect::new(0, 0, self.w as i32, self.h as i32));
        self.update_cursor(x);
    }

    pub fn tick(&mut self, x: &X, fonts: &mut Fonts, settings: &Settings) {
        let now = Instant::now();
        let dt = (now - self.last_tick).as_secs_f32();
        self.last_tick = now;
        self.ui.tick(dt, settings);
        let Some(pm) = self.pm.as_mut() else { return };
        let (rx, ry, rw, rh) = self.ui.render_preview(pm, fonts, self.scale, settings);
        self.present(x, Rect::new(rx, ry, rw, rh));
    }

    /// Repaint after an Expose.
    pub fn expose(&mut self, x: &X) {
        self.present(x, Rect::new(0, 0, self.w as i32, self.h as i32));
    }

    fn update_cursor(&mut self, x: &X) {
        let want = self.ui.wants_hand();
        if want != self.hand_shown {
            self.hand_shown = want;
            let c = if want { self.hand } else { x11rb::NONE };
            let _ = x.conn.change_window_attributes(self.win, &ChangeWindowAttributesAux::new().cursor(c));
        }
    }

    fn present(&mut self, x: &X, r: Rect) {
        let Some(pm) = self.pm.as_ref() else { return };
        let Some(r) = r.intersect(&Rect::new(0, 0, self.w as i32, self.h as i32)) else { return };
        let stride = self.w as usize;
        let dst: &mut [u32] = match self.shm {
            Some((_, addr)) => unsafe { std::slice::from_raw_parts_mut(addr, stride * self.h as usize) },
            None => &mut self.plain,
        };
        let src = pm.data();
        for row in r.y..r.bottom() {
            let o = row as usize * stride;
            for col in r.x..r.right() {
                let i = o + col as usize;
                let p = &src[i * 4..i * 4 + 4];
                dst[i] = ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32;
            }
        }
        if let Some((seg, _)) = self.shm {
            let _ = x.conn.shm_put_image(
                self.win,
                self.gc,
                self.w,
                self.h,
                r.x as u16,
                r.y as u16,
                r.w as u16,
                r.h as u16,
                r.x as i16,
                r.y as i16,
                x.depth,
                ImageFormat::Z_PIXMAP.into(),
                false,
                seg,
                0,
            );
            let _ = x.conn.sync();
            return;
        }
        let max = x.conn.maximum_request_bytes().saturating_sub(64).max(1 << 14);
        let band = (max / (r.w as usize * 4)).clamp(1, r.h as usize) as i32;
        let mut y = r.y;
        let mut buf = Vec::with_capacity(band as usize * r.w as usize * 4);
        while y < r.bottom() {
            let hgt = band.min(r.bottom() - y);
            buf.clear();
            for row in y..y + hgt {
                let start = row as usize * stride + r.x as usize;
                for p in &self.plain[start..start + r.w as usize] {
                    buf.extend_from_slice(&p.to_le_bytes());
                }
            }
            let _ = x.conn.put_image(ImageFormat::Z_PIXMAP, self.win, self.gc, r.w as u16, hgt as u16, r.x as i16, y as i16, 0, x.depth, &buf);
            y += hgt;
        }
        let _ = x.conn.flush();
    }

    pub fn destroy(mut self, x: &X) {
        if let Some((seg, addr)) = self.shm.take() {
            let _ = x.conn.shm_detach(seg);
            let _ = x.conn.sync();
            unsafe { libc::shmdt(addr as *const libc::c_void) };
        }
        let _ = x.conn.free_gc(self.gc);
        let _ = x.conn.free_cursor(self.hand);
        let _ = x.conn.destroy_window(self.win);
        let _ = x.conn.flush();
    }
}

/// Translate a keysym to the UI's keys.
pub fn key(sym: u32, shift: bool) -> Option<Key> {
    use super::x11::*;
    Some(match sym {
        XK_ESCAPE => Key::Escape,
        XK_RETURN | XK_KP_ENTER => Key::Enter,
        0x20 => Key::Space,
        XK_TAB | XK_ISO_LEFT_TAB => Key::Tab { reverse: shift || sym == XK_ISO_LEFT_TAB },
        XK_LEFT => Key::Left,
        XK_RIGHT => Key::Right,
        XK_UP => Key::Up,
        XK_DOWN => Key::Down,
        XK_PAGE_UP => Key::PageUp,
        XK_PAGE_DOWN => Key::PageDown,
        XK_HOME => Key::Home,
        XK_END => Key::End,
        _ => return None,
    })
}
