//! The radial wheel: its animation state and how it's drawn.
//!
//! Immediate-mode, like the WPF version: the overlay calls [`Wheel::update`] then [`Wheel::render`]
//! every frame. Coordinates are in DIPs (logical pixels) relative to the wheel centre; `render`
//! scales them to the monitor's DPI.

use crate::settings::Animation;
use crate::text::{Fonts, Rgba, Weight};
use std::rc::Rc;
use tiny_skia::{
    FillRule, FilterQuality, GradientStop, LineCap, Paint, PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, Shader,
    SpreadMode, Stroke, Transform,
};

pub type DesktopId = u128;
pub type Icon = Rc<Pixmap>;

/// One slice on the wheel.
#[derive(Clone)]
pub struct WheelItem {
    /// Window to switch to (0 = not running).
    pub win: u64,
    /// Used for icons, pinning and launching.
    pub exe: Option<String>,
    /// Big text in the centre.
    pub name: String,
    /// Window title in the centre.
    pub subtitle: String,
    pub icon: Option<Icon>,
    /// Virtual desktop the window is on.
    pub desktop: DesktopId,
    /// 1-based monitor number, 0 = unknown.
    pub screen: usize,
}

const MAX_SLOTS: usize = 16;

/// How the wheel moves (from the settings).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub animation: Animation,
    /// 1 = normal; 2 = twice as fast.
    pub speed: f32,
    /// Slide the highlight between slices (false: jump).
    pub slide: bool,
}

impl Default for Motion {
    fn default() -> Self {
        Motion { animation: Animation::Pop, speed: 1.0, slide: true }
    }
}

const BASE: Rgba = Rgba::new(0x15, 0x16, 0x1A, 0xEC as f32 / 255.0);
const INNER: Rgba = Rgba::new(0x0E, 0x0F, 0x12, 0xF4 as f32 / 255.0);
const RIM: Rgba = Rgba::new(255, 255, 255, 0x38 as f32 / 255.0);
const INNER_RIM: Rgba = Rgba::new(255, 255, 255, 0x24 as f32 / 255.0);
const SEP: Rgba = Rgba::new(255, 255, 255, 0x1E as f32 / 255.0);
const KEY: Rgba = Rgba::new(255, 255, 255, 0x55 as f32 / 255.0);
const WHITE: Rgba = Rgba::new(255, 255, 255, 1.0);
const DIM: Rgba = Rgba::new(255, 255, 255, 0xA0 as f32 / 255.0);
const FAINT: Rgba = Rgba::new(255, 255, 255, 0x70 as f32 / 255.0);
const BADGE: Rgba = Rgba::new(0x1C, 0x1E, 0x24, 0xF0 as f32 / 255.0);
const GHOST: Rgba = Rgba::new(255, 255, 255, 0x22 as f32 / 255.0);

pub struct Wheel {
    pub items: Vec<WheelItem>,
    pub selected: i32,
    pub tab: usize,
    pub tab_names: Vec<String>,
    /// Draw a small screen-number badge on each icon (more than one monitor).
    pub show_screen_badges: bool,
    pub empty_text: String,
    pub radius: f32,
    pub accent: (u8, u8, u8),
    pub motion: Motion,

    /// Raw open progress, 0..1.
    pub open_progress: f32,
    hover: [f32; MAX_SLOTS],
    hl_angle: f32,
    hl_snap: bool,
    last_mouse_slot: i32,
    toast: Option<String>,
    toast_time: f32,
    /// Set when the selection moved since the last call to [`Wheel::take_selection_changed`].
    selection_changed: bool,
}

impl Wheel {
    pub fn new(radius: f32, accent: (u8, u8, u8)) -> Wheel {
        Wheel {
            items: Vec::new(),
            selected: -1,
            tab: 0,
            tab_names: vec!["APPS".into(), "PINNED".into()],
            show_screen_badges: false,
            empty_text: String::new(),
            radius,
            accent,
            motion: Motion::default(),
            open_progress: 0.0,
            hover: [0.0; MAX_SLOTS],
            hl_angle: 0.0,
            hl_snap: true,
            last_mouse_slot: -1,
            toast: None,
            toast_time: 0.0,
            selection_changed: false,
        }
    }

    fn accent(&self, a: f32) -> Rgba {
        Rgba::new(self.accent.0, self.accent.1, self.accent.2, a)
    }

    // ---------- layout of items onto pages ----------

    pub fn page_size(&self) -> usize {
        if self.items.len() <= 10 { self.items.len().max(1) } else { 8 }
    }
    pub fn slots(&self) -> usize {
        if self.items.len() <= 10 { self.items.len().max(4) } else { 8 }
    }
    pub fn page(&self) -> usize {
        if self.selected < 0 { 0 } else { self.selected as usize / self.page_size() }
    }
    pub fn page_count(&self) -> usize {
        1.max(self.items.len().div_ceil(self.page_size()))
    }
    pub fn selected_item(&self) -> Option<&WheelItem> {
        if self.selected >= 0 { self.items.get(self.selected as usize) } else { None }
    }
    pub fn open_ease(&self) -> f32 {
        ease_out_cubic(self.open_progress)
    }

    /// True once if the selection changed (for the tick sound).
    pub fn take_selection_changed(&mut self) -> bool {
        std::mem::take(&mut self.selection_changed)
    }

    /// Start a fresh open animation with these items.
    pub fn reset(&mut self, items: Vec<WheelItem>, selected: i32) {
        self.open_progress = 0.0;
        self.toast = None;
        self.set_items(items, selected);
    }

    /// Swap the item list (e.g. switching tabs) without replaying the open animation.
    pub fn set_items(&mut self, items: Vec<WheelItem>, selected: i32) {
        self.selected = if items.is_empty() { -1 } else { selected.clamp(0, items.len() as i32 - 1) };
        self.items = items;
        self.hover = [0.0; MAX_SLOTS];
        self.hl_snap = true;
        self.last_mouse_slot = -1;
    }

    pub fn step(&mut self, dir: i32) {
        if self.items.is_empty() {
            return;
        }
        let n = self.items.len() as i32;
        let old_page = self.page();
        self.selected = ((self.selected + dir) % n + n) % n;
        if self.page() != old_page {
            self.hl_snap = true;
            self.hover = [0.0; MAX_SLOTS];
        }
        self.selection_changed = true;
    }

    pub fn change_page(&mut self, dir: i32) {
        let pc = self.page_count() as i32;
        if pc <= 1 {
            return;
        }
        let p = ((self.page() as i32 + dir) % pc + pc) % pc;
        self.selected = (p * self.page_size() as i32).min(self.items.len() as i32 - 1);
        self.hl_snap = true;
        self.hover = [0.0; MAX_SLOTS];
        self.selection_changed = true;
    }

    pub fn show_toast(&mut self, text: impl Into<String>) {
        self.toast = Some(text.into());
        self.toast_time = 1.6;
    }

    /// Advance animations. (dx, dy) is the cursor offset from the wheel centre, in DIPs.
    pub fn update(&mut self, dt: f32, dx: f32, dy: f32, deadzone: f32) {
        let speed = self.motion.speed.clamp(0.25, 4.0);
        self.open_progress = if self.motion.animation == Animation::None {
            1.0
        } else {
            (self.open_progress + dt * speed / 0.16).min(1.0)
        };
        let n = self.slots();
        let span = 360.0 / n as f32;

        // Mouse "flick": the direction of the cursor from the centre picks the slice.
        if dx * dx + dy * dy <= deadzone * deadzone {
            // Re-arm the same direction without overriding a keyboard selection at rest.
            self.last_mouse_slot = -1;
        } else if !self.items.is_empty() {
            let mut a = dx.atan2(-dy).to_degrees();
            if a < 0.0 {
                a += 360.0;
            }
            let slot = (((a + span / 2.0) % 360.0) / span) as i32;
            if slot != self.last_mouse_slot {
                self.last_mouse_slot = slot;
                let idx = (self.page() * self.page_size()) as i32 + slot;
                if (slot as usize) < self.page_size() && (idx as usize) < self.items.len() && idx != self.selected {
                    self.selected = idx;
                    self.selection_changed = true;
                }
            }
        }

        let sel = if self.selected < 0 { -1 } else { self.selected - (self.page() * self.page_size()) as i32 };
        let k = 1.0 - (-dt * 22.0 * speed).exp();
        for (i, h) in self.hover.iter_mut().enumerate().take(n.min(MAX_SLOTS)) {
            let target = if i as i32 == sel { 1.0 } else { 0.0 };
            *h += (target - *h) * k;
        }

        if sel >= 0 {
            let target = sel as f32 * span;
            if self.hl_snap || !self.motion.slide {
                self.hl_angle = target;
                self.hl_snap = false;
            } else {
                let d = ((target - self.hl_angle + 540.0) % 360.0) - 180.0; // shortest way round
                self.hl_angle += d * (1.0 - (-dt * 30.0 * speed).exp());
                self.hl_angle = (self.hl_angle % 360.0 + 360.0) % 360.0;
            }
        }

        if self.toast.is_some() {
            self.toast_time -= dt;
            if self.toast_time <= 0.0 {
                self.toast = None;
            }
        }
    }

    /// Size in device pixels of the square pixmap [`Wheel::render`] draws into.
    pub fn canvas_size(&self, dpi: f32) -> u32 {
        // Shadow reaches R + 70; the open animation overshoots by a hair.
        (((self.radius + 76.0) * 2.0 * 1.02) * dpi).ceil() as u32 + 2
    }

    // ---------- drawing ----------

    /// Draw the wheel centred in `pm` (cleared first). `dpi` is device pixels per DIP.
    pub fn render(&self, pm: &mut Pixmap, fonts: &mut Fonts, dpi: f32) {
        pm.fill(tiny_skia::Color::TRANSPARENT);
        let e = self.open_ease();
        let p = self.open_progress;
        // Scale and slice rotation for the opening animation.
        let (scale, rot) = match self.motion.animation {
            Animation::Pop => (0.86 + 0.14 * ease_out_back(p), 0.0),
            Animation::Fade | Animation::None => (1.0, 0.0),
            Animation::Zoom => (0.35 + 0.65 * ease_out_cubic(p), 0.0),
            Animation::Spin => (0.92 + 0.08 * e, -110.0 * (1.0 - e)),
        };
        let k = dpi * scale;
        let (cx, cy) = ((pm.width() / 2) as f32, (pm.height() / 2) as f32);
        let ts = Transform::from_row(k, 0.0, 0.0, k, cx, cy);
        // DIP point (relative to the centre) -> pixmap pixel.
        let to_px = |x: f32, y: f32| (cx + x * k, cy + y * k);

        let big_r = self.radius;
        let r = self.radius * 0.42;
        let n = self.slots();
        let span = 360.0 / n as f32;
        let page = self.page();
        let ps = self.page_size();
        let sel = if self.selected < 0 { -1 } else { self.selected - (page * ps) as i32 };

        // Drop shadow and base disc.
        if let Some(shader) = RadialGradient::new(
            Point::from_xy(0.0, 0.0),
            0.0,
            Point::from_xy(0.0, 0.0),
            big_r + 70.0,
            vec![
                GradientStop::new(0.0, color(Rgba::new(0, 0, 0, 0x90 as f32 / 255.0).fade(e))),
                GradientStop::new(0.80, color(Rgba::new(0, 0, 0, 0x70 as f32 / 255.0).fade(e))),
                GradientStop::new(1.0, color(Rgba::new(0, 0, 0, 0.0))),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            fill_circle(pm, 0.0, 0.0, big_r + 70.0, shader, ts);
        }
        fill_circle(pm, 0.0, 0.0, big_r, solid(BASE.fade(e)), ts);
        stroke_circle(pm, 0.0, 0.0, big_r, RIM.fade(e), 1.0, ts);

        // Highlighted wedge: slides between slices and pops out past the rim.
        if sel >= 0 {
            let pop = 14.0 * e;
            let r1 = big_r + pop;
            let a0 = self.hl_angle + rot - span / 2.0 + 0.5;
            let a1 = self.hl_angle + rot + span / 2.0 - 0.5;
            if let Some(shader) = RadialGradient::new(
                Point::from_xy(0.0, 0.0),
                0.0,
                Point::from_xy(0.0, 0.0),
                r1,
                vec![
                    GradientStop::new(r / r1, color(self.accent(0x10 as f32 / 255.0 * e))),
                    GradientStop::new(0.78, color(self.accent(0x50 as f32 / 255.0 * e))),
                    GradientStop::new(1.0, color(self.accent(0xC8 as f32 / 255.0 * e))),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let mut pb = PathBuilder::new();
                let (x, y) = polar(r + 2.0, a0);
                pb.move_to(x, y);
                let (x, y) = polar(r1, a0);
                pb.line_to(x, y);
                arc_to(&mut pb, r1, a0, a1);
                let (x, y) = polar(r + 2.0, a1);
                pb.line_to(x, y);
                arc_to(&mut pb, r + 2.0, a1, a0);
                pb.close();
                if let Some(path) = pb.finish() {
                    pm.fill_path(&path, &paint(shader), FillRule::Winding, ts, None);
                }
            }
            let mut pb = PathBuilder::new();
            let (x, y) = polar(r1, a0 + 1.0);
            pb.move_to(x, y);
            arc_to(&mut pb, r1, a0 + 1.0, a1 - 1.0);
            if let Some(path) = pb.finish() {
                let stroke = Stroke { width: 3.0, line_cap: LineCap::Round, ..Stroke::default() };
                pm.stroke_path(&path, &paint(solid(self.accent(e))), &stroke, ts, None);
            }
        }

        // Slice separators.
        {
            let mut pb = PathBuilder::new();
            for i in 0..n {
                let a = i as f32 * span - span / 2.0 + rot;
                let (x0, y0) = polar(r, a);
                let (x1, y1) = polar(big_r, a);
                pb.move_to(x0, y0);
                pb.line_to(x1, y1);
            }
            if let Some(path) = pb.finish() {
                let stroke = Stroke { width: 1.0, ..Stroke::default() };
                pm.stroke_path(&path, &paint(solid(SEP.fade(e))), &stroke, ts, None);
            }
        }

        fill_circle(pm, 0.0, 0.0, r, solid(INNER.fade(e)), ts);
        stroke_circle(pm, 0.0, 0.0, r, INNER_RIM.fade(e), 1.0, ts);

        // Icons + "n/total" labels.
        for i in 0..n {
            let idx = page * ps + i;
            let a = i as f32 * span + rot;
            if i >= ps || idx >= self.items.len() {
                let (x, y) = polar((r + big_r) / 2.0, a);
                fill_circle(pm, x, y, 2.5, solid(GHOST.fade(e)), ts);
                continue;
            }
            let item = &self.items[idx];
            let hv = if i < MAX_SLOTS { self.hover[i] } else { 0.0 };
            let (px, py) = polar((r + big_r) / 2.0 + hv * 8.0, a);
            let size = 38.0 + hv * 12.0;
            let op = e * (0.6 + 0.4 * hv);
            let (ix, iy) = (px - size / 2.0, py - size / 2.0 - 6.0);

            match &item.icon {
                Some(icon) => {
                    let sx = size / icon.width() as f32;
                    let sy = size / icon.height() as f32;
                    let t = ts.pre_translate(ix, iy).pre_scale(sx, sy);
                    let pp = PixmapPaint { opacity: op, quality: FilterQuality::Bicubic, ..PixmapPaint::default() };
                    pm.draw_pixmap(0, 0, icon.as_ref().as_ref(), &pp, t, None);
                }
                None => {
                    let rr = size * 0.22;
                    if let Some(path) = rounded_rect(ix, iy, size, size, rr) {
                        pm.fill_path(&path, &paint(solid(self.accent(0x90 as f32 / 255.0 * op))), FillRule::Winding, ts, None);
                    }
                    let letter: String = item.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
                    let fpx = size * 0.5;
                    let lw = fonts.width(Weight::Bold, fpx * k, &letter) / k;
                    let lh = fonts.line_height(Weight::Bold, fpx * k) / k;
                    let (tx, ty) = to_px(px - lw / 2.0, iy + (size - lh) / 2.0);
                    fonts.draw(pm, Weight::Bold, fpx * k, &letter, tx, ty, WHITE.fade(op));
                }
            }

            if self.show_screen_badges && item.screen > 0 {
                let (bx, by) = (ix + size - 2.0, iy + size - 2.0);
                fill_circle(pm, bx, by, 7.0, solid(BADGE.fade(op)), ts);
                stroke_circle(pm, bx, by, 7.0, self.accent(op), 1.2, ts);
                let t = item.screen.to_string();
                let tw = fonts.width(Weight::Bold, 8.5 * k, &t) / k;
                let th = fonts.line_height(Weight::Bold, 8.5 * k) / k;
                let (tx, ty) = to_px(bx - tw / 2.0, by - th / 2.0);
                fonts.draw(pm, Weight::Bold, 8.5 * k, &t, tx, ty, WHITE.fade(op));
            }

            let label = format!("{}/{}", idx + 1, self.items.len());
            let lw = fonts.width(Weight::Regular, 9.5 * k, &label) / k;
            let (tx, ty) = to_px(px - lw / 2.0, iy + size + 3.0);
            fonts.draw(pm, Weight::Regular, 9.5 * k, &label, tx, ty, if hv > 0.5 { WHITE } else { FAINT }.fade(op));
        }

        // Centre: app name, window title, tabs.
        let text_w = r * 2.0 - 44.0;
        if let Some(s) = self.selected_item() {
            let (tx, ty) = to_px(0.0, -40.0);
            fonts.draw_centered(pm, Weight::Semibold, 19.0 * k, &s.name, tx, ty, text_w * k, 1, WHITE.fade(e));
            let (tx, ty) = to_px(0.0, -13.0);
            fonts.draw_centered(pm, Weight::Regular, 11.5 * k, &s.subtitle, tx, ty, text_w * k, 1, DIM.fade(e));
        } else {
            let (tx, ty) = to_px(0.0, -36.0);
            fonts.draw_centered(pm, Weight::Regular, 12.0 * k, &self.empty_text, tx, ty, text_w * k, 3, DIM.fade(e));
        }

        self.draw_tabs(pm, fonts, ts, k, e);

        if self.page_count() > 1 {
            let pc = self.page_count();
            let dots_w = (pc - 1) as f32 * 10.0;
            for i in 0..pc {
                let c = if i == page { WHITE } else { FAINT };
                fill_circle(pm, -dots_w / 2.0 + i as f32 * 10.0, 62.0, 2.2, solid(c.fade(e)), ts);
            }
        }

        if let Some(toast) = &self.toast {
            let (tx, ty) = to_px(0.0, -66.0);
            let a = (self.toast_time / 0.3).min(1.0);
            fonts.draw_centered(pm, Weight::Semibold, 11.0 * k, toast, tx, ty, text_w * k, 1, self.accent(e * a));
        }
    }

    fn draw_tabs(&self, pm: &mut Pixmap, fonts: &mut Fonts, ts: Transform, k: f32, e: f32) {
        let n = self.tab_names.len();
        if n == 0 {
            return;
        }
        let y = 24.0;
        let r = self.radius * 0.42;
        let gap = 12.0;
        let fpx = 9.5;
        let labels: Vec<String> = self.tab_names.iter().map(|t| short_label(t)).collect();
        let widths: Vec<f32> = labels.iter().map(|l| fonts.width(Weight::Bold, fpx * k, l) / k).collect();
        let h = fonts.line_height(Weight::Bold, fpx * k) / k;
        let total: f32 = widths.iter().sum::<f32>() + gap * (n - 1) as f32;

        // Room inside the centre disc at this height, minus space for the Q / E key hints.
        let dy = 24.0 + h;
        let room = 2.0 * (r * r - dy * dy).max(0.0).sqrt() - 50.0;
        let to_px = |x: f32, yy: f32| (ts.tx + x * k, ts.ty + yy * k);
        let tab = self.tab.min(n - 1);

        let (left, right);
        if total <= room {
            // All tabs in a row, active one underlined.
            let mut x = -total / 2.0;
            left = x;
            for i in 0..n {
                let c = if i == tab { WHITE } else { FAINT };
                let (tx, ty) = to_px(x, y);
                fonts.draw(pm, Weight::Bold, fpx * k, &labels[i], tx, ty, c.fade(e));
                if i == tab {
                    if let Some(p) = rounded_rect(x, y + h + 3.0, widths[i], 2.0, 1.0) {
                        pm.fill_path(&p, &paint(solid(self.accent(e))), FillRule::Winding, ts, None);
                    }
                }
                x += widths[i] + gap;
            }
            right = x - gap;
        } else {
            // Too many to fit: show the active tab, with a dot per tab underneath.
            let aw = widths[tab];
            left = -aw / 2.0;
            right = aw / 2.0;
            let (tx, ty) = to_px(left, y);
            fonts.draw(pm, Weight::Bold, fpx * k, &labels[tab], tx, ty, WHITE.fade(e));
            if let Some(p) = rounded_rect(left, y + h + 3.0, aw, 2.0, 1.0) {
                pm.fill_path(&p, &paint(solid(self.accent(e))), FillRule::Winding, ts, None);
            }
            let dots_w = (n - 1) as f32 * 8.0;
            for i in 0..n {
                let c = if i == tab { WHITE } else { FAINT };
                fill_circle(pm, -dots_w / 2.0 + i as f32 * 8.0, y + h + 13.0, 1.8, solid(c.fade(e)), ts);
            }
        }

        for (key, x) in [("Q", left - 17.0), ("E", right + 17.0)] {
            let cy = y + h / 2.0;
            if let Some(p) = rounded_rect(x - 8.0, cy - 8.0, 16.0, 16.0, 3.5) {
                let stroke = Stroke { width: 1.0, ..Stroke::default() };
                pm.stroke_path(&p, &paint(solid(KEY.fade(e))), &stroke, ts, None);
            }
            let tw = fonts.width(Weight::Bold, 9.0 * k, key) / k;
            let th = fonts.line_height(Weight::Bold, 9.0 * k) / k;
            let (tx, ty) = to_px(x - tw / 2.0, cy - th / 2.0);
            fonts.draw(pm, Weight::Bold, 9.0 * k, key, tx, ty, FAINT.fade(e));
        }
    }
}

fn short_label(name: &str) -> String {
    let up = name.to_uppercase();
    if up.chars().count() <= 12 {
        up
    } else {
        up.chars().take(11).collect::<String>() + "…"
    }
}

// ---------- drawing helpers ----------

fn color(c: Rgba) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.r, c.g, c.b, (c.a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn solid(c: Rgba) -> Shader<'static> {
    Shader::SolidColor(color(c))
}

fn paint(shader: Shader<'_>) -> Paint<'_> {
    Paint { shader, anti_alias: true, ..Paint::default() }
}

fn fill_circle(pm: &mut Pixmap, x: f32, y: f32, r: f32, shader: Shader, ts: Transform) {
    if let Some(p) = PathBuilder::from_circle(x, y, r) {
        pm.fill_path(&p, &paint(shader), FillRule::Winding, ts, None);
    }
}

fn stroke_circle(pm: &mut Pixmap, x: f32, y: f32, r: f32, c: Rgba, width: f32, ts: Transform) {
    if let Some(p) = PathBuilder::from_circle(x, y, r) {
        let stroke = Stroke { width, ..Stroke::default() };
        pm.stroke_path(&p, &paint(solid(c)), &stroke, ts, None);
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Point at `radius` from the centre, angle in degrees clockwise from 12 o'clock.
fn polar(radius: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (a.sin() * radius, -a.cos() * radius)
}

/// Arc around the centre from angle `a0` to `a1` (degrees, clockwise from 12 o'clock; either direction).
/// The path must already be at `polar(r, a0)`.
fn arc_to(pb: &mut PathBuilder, r: f32, a0: f32, a1: f32) {
    let sweep = a1 - a0;
    let segs = (sweep.abs() / 90.0).ceil().max(1.0) as usize;
    let step = sweep / segs as f32;
    for i in 0..segs {
        let s = a0 + step * i as f32;
        let t = s + step;
        let kk = 4.0 / 3.0 * (step.to_radians() / 4.0).tan() * r;
        let (sx, sy) = polar(r, s);
        let (tx, ty) = polar(r, t);
        // Tangent of (sin a, -cos a) is (cos a, sin a).
        let (ds, dt) = (s.to_radians(), t.to_radians());
        pb.cubic_to(sx + kk * ds.cos(), sy + kk * ds.sin(), tx - kk * dt.cos(), ty - kk * dt.sin(), tx, ty);
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_out_back(t: f32) -> f32 {
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> WheelItem {
        WheelItem { win: 1, exe: None, name: name.into(), subtitle: String::new(), icon: None, desktop: 0, screen: 0 }
    }

    #[test]
    fn paging() {
        let mut w = Wheel::new(250.0, (0x4F, 0xA3, 0xFF));
        w.reset((0..12).map(|i| item(&i.to_string())).collect(), 1);
        assert_eq!((w.page_size(), w.slots(), w.page_count()), (8, 8, 2));
        w.change_page(1);
        assert_eq!(w.selected, 8);
        w.step(-1);
        assert_eq!((w.selected, w.page()), (7, 0));
        w.step(-8);
        assert_eq!(w.selected, 11);
    }

    #[test]
    fn same_direction_counts_again_after_returning_to_center() {
        let mut w = Wheel::new(250.0, (0x4F, 0xA3, 0xFF));
        w.reset((0..4).map(|i| item(&i.to_string())).collect(), 0);
        w.update(0.01, 100.0, 0.0, 26.0);
        w.step(1);
        w.update(0.01, 100.0, 0.0, 26.0);
        assert_eq!(w.selected, 2, "a stationary pointer must not undo a key press");
        w.update(0.01, 0.0, 0.0, 26.0);
        assert_eq!(w.selected, 2);
        w.update(0.01, 100.0, 0.0, 26.0);
        assert_eq!(w.selected, 1);
    }

    #[test]
    fn flick_selects_slice() {
        let mut w = Wheel::new(250.0, (0x4F, 0xA3, 0xFF));
        w.reset((0..4).map(|i| item(&i.to_string())).collect(), 0);
        w.update(0.01, 100.0, 0.0, 26.0); // straight right = slot 1 of 4
        assert_eq!(w.selected, 1);
        assert!(w.take_selection_changed());
        w.update(0.01, 0.0, 100.0, 26.0); // straight down = slot 2
        assert_eq!(w.selected, 2);
        w.update(0.01, 5.0, 5.0, 26.0); // inside the dead zone: no change
        assert_eq!(w.selected, 2);
    }
}

#[cfg(test)]
mod preview {
    use super::*;

    /// `cargo test render_preview -- --ignored` writes target/wheel-preview.png.
    #[test]
    #[ignore]
    fn render_preview() {
        let mut fonts = Fonts::load();
        let mut w = Wheel::new(250.0, (0x4F, 0xA3, 0xFF));
        let names = ["Firefox", "Terminal", "Files", "Visual Studio Code", "Spotify", "Discord"];
        let items = names
            .iter()
            .enumerate()
            .map(|(i, n)| WheelItem {
                win: i as u64 + 1,
                exe: Some(n.to_string()),
                name: n.to_string(),
                subtitle: format!("{n} - a fairly long window title that needs trimming"),
                icon: None,
                desktop: 0,
                screen: i % 2 + 1,
            })
            .collect();
        w.tab_names = vec!["Main".into(), "Games".into(), "Pinned".into()];
        w.show_screen_badges = true;
        w.reset(items, 1);
        for _ in 0..40 {
            w.update(1.0 / 60.0, 60.0, 30.0, 26.0);
        }
        let dpi = 1.5;
        let s = w.canvas_size(dpi);
        let mut pm = Pixmap::new(s, s).unwrap();
        w.render(&mut pm, &mut fonts, dpi);
        let mut bg = Pixmap::new(s, s).unwrap();
        bg.fill(tiny_skia::Color::from_rgba8(60, 64, 70, 255));
        bg.draw_pixmap(0, 0, pm.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        bg.save_png(concat!(env!("CARGO_MANIFEST_DIR"), "/target/wheel-preview.png")).unwrap();
    }
}
