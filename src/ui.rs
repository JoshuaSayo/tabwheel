//! The settings window (also the welcome screen on first run), drawn with tiny-skia like the
//! wheel so it looks the same everywhere and needs no GUI toolkit.
//!
//! Platform code owns the actual window: it forwards mouse and key input to [`SettingsUi::handle`],
//! carries out the returned [`Action`]s, and shows the pixels from [`SettingsUi::render`] (the whole
//! window) and [`SettingsUi::render_preview`] (just the animated preview, every frame).

use crate::gfx::{self, Frame};
use crate::session::apply_look;
use crate::settings::{Animation, Background, Highlight, Settings};
use crate::text::{Fonts, Rgba, Weight};
use crate::wheel::{Wheel, WheelItem};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Point, Shader, SpreadMode,
    Stroke, Transform,
};

/// Window size in logical pixels.
pub const WIDTH: f32 = 920.0;
pub const HEIGHT: f32 = 620.0;
const LEFT_W: f32 = 500.0;
const FOOTER_H: f32 = 64.0;
const PAD: f32 = 28.0;
const CARD: (f32, f32, f32, f32) = (LEFT_W + 8.0, 24.0, WIDTH - LEFT_W - 8.0 - 24.0, HEIGHT - FOOTER_H - 24.0 - 16.0);

const BG: Rgba = Rgba::new(0x0B, 0x0D, 0x12, 1.0);
const TEXT: Rgba = Rgba::new(0xE8, 0xEA, 0xF0, 1.0);
const MUTED: Rgba = Rgba::new(0x9A, 0xA3, 0xB2, 1.0);
const FAINT: Rgba = Rgba::new(0x6B, 0x72, 0x80, 1.0);
const LINE: Rgba = Rgba::new(255, 255, 255, 0.07);
const HOVER: Rgba = Rgba::new(255, 255, 255, 0.035);
const TRACK: Rgba = Rgba::new(255, 255, 255, 0.12);
const KNOB_OFF: Rgba = Rgba::new(0xC9, 0xCE, 0xD8, 1.0);

/// Highlight colours offered as swatches.
pub const SWATCHES: [&str; 9] = ["#4FA3FF", "#8B5CF6", "#EC4899", "#EF4444", "#F97316", "#EAB308", "#22C55E", "#14B8A6", "#E5E7EB"];
const BACKGROUNDS: [(Background, &str); 4] =
    [(Background::Gray, "Gray blur"), (Background::Color, "Colour blur"), (Background::Dim, "Dim"), (Background::Clear, "Clear")];
const ANIMATIONS: [(Animation, &str); 5] =
    [(Animation::Pop, "Pop"), (Animation::Fade, "Fade"), (Animation::Zoom, "Zoom"), (Animation::Spin, "Spin"), (Animation::None, "None")];
const HIGHLIGHTS: [(Highlight, &str); 2] = [(Highlight::Slide, "Slide"), (Highlight::Snap, "Snap")];

pub use crate::update::UpdateState;

/// Things the window shows but doesn't own.
pub struct Env {
    /// Whether the app starts at login.
    pub startup: bool,
    /// "Start with Windows" or "Start at login".
    pub startup_label: &'static str,
    pub update: UpdateState,
    /// Windows only: the "Run as administrator" switch. None hides it.
    pub admin: Option<AdminState>,
    /// Windows only: show the "Fullscreen games" switch.
    pub games: bool,
}

/// The "Run as administrator" switch's state.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AdminState {
    pub on: bool,
    /// Waiting for the permission prompt or the switch-over.
    pub busy: bool,
    /// Replaces the switch's description (an error, say). Empty for the usual one.
    pub note: String,
}

/// What the platform should do after an input.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// The settings were changed in place. `save`: write settings.json now (false mid-drag).
    Changed { save: bool },
    SetStartup(bool),
    SetAdmin(bool),
    CheckForUpdates,
    InstallUpdate,
    SkipUpdate,
    OpenSettingsFile,
    /// Play a click so the volume can be heard.
    PlayTick,
    Close,
}

/// Mouse and key input in logical window coordinates.
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Move(f32, f32),
    Down(f32, f32),
    Up(f32, f32),
    Leave,
    /// Mouse wheel, in notches (positive = towards you, scrolls down).
    Scroll(f32),
    Key(Key),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    Enter,
    Space,
    Tab { reverse: bool },
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Id {
    Startup,
    Enabled,
    Admin,
    Fullscreen,
    Sounds,
    Volume,
    Accent(u8),
    Size,
    Background(u8),
    Animation(u8),
    Speed,
    Highlight(u8),
    Sensitivity,
    CheckUpdates,
    AutoInstall,
    UpdateButton,
    SkipUpdate,
    OpenFile,
    Primary,
}

#[derive(Clone, Copy, Debug)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Area {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// The settings window's state.
pub struct SettingsUi {
    /// First run: shows the welcome header and a "Start using TabWheel" button.
    pub welcome: bool,
    scroll: f32,
    content_h: f32,
    mouse: (f32, f32),
    hover: Option<Id>,
    pressed: Option<Id>,
    hits: Vec<(Id, Area)>,
    /// Enabled controls in reading order, including rows outside the scroll viewport.
    controls: Vec<(Id, Area)>,
    focus: Option<Id>,
    /// Slider tracks: (id, left, right) in logical x.
    tracks: Vec<(Id, f32, f32)>,
    updates_y: f32,
    scroll_to_updates: bool,
    preview: Preview,
}

impl SettingsUi {
    pub fn new(welcome: bool) -> SettingsUi {
        SettingsUi {
            welcome,
            scroll: 0.0,
            content_h: 0.0,
            mouse: (-1.0, -1.0),
            hover: None,
            pressed: None,
            hits: Vec::new(),
            controls: Vec::new(),
            focus: None,
            tracks: Vec::new(),
            updates_y: 0.0,
            scroll_to_updates: false,
            preview: Preview::new(),
        }
    }

    /// Scroll the Updates section into view on the next render.
    pub fn show_updates(&mut self) {
        self.focus = None;
        self.scroll_to_updates = true;
    }

    /// True while the pointer is over something clickable (for a hand cursor).
    pub fn wants_hand(&self) -> bool {
        self.hover.is_some()
    }

    /// Advance the preview animation.
    pub fn tick(&mut self, dt: f32, settings: &Settings) {
        self.preview.tick(dt, settings);
    }

    fn hit(&self, x: f32, y: f32) -> Option<Id> {
        self.hits.iter().rev().find(|(_, a)| a.contains(x, y)).map(|(id, _)| *id)
    }

    fn max_scroll(&self) -> f32 {
        (self.content_h - (HEIGHT - FOOTER_H)).max(0.0)
    }

    fn scroll_by(&mut self, d: f32) {
        self.focus = None;
        self.scroll = (self.scroll + d).clamp(0.0, self.max_scroll());
    }

    fn focus_next(&mut self, reverse: bool, s: &Settings) {
        // One Tab stop per group. Left and Right move within the group.
        let stop = |id: Id| match id {
            Id::Accent(i) => i as usize == SWATCHES.iter().position(|c| hex(c) == s.accent_rgb()).unwrap_or(0),
            Id::Background(i) => BACKGROUNDS[i as usize].0 == s.background,
            Id::Animation(i) => ANIMATIONS[i as usize].0 == s.animation,
            Id::Highlight(i) => HIGHLIGHTS[i as usize].0 == s.highlight,
            _ => true,
        };
        let mut stops = self.controls.iter().copied().filter(|(id, _)| stop(*id)).collect::<Vec<_>>();
        if reverse {
            stops.reverse();
        }
        let next = stops.iter().position(|(id, _)| Some(*id) == self.focus).map_or(0, |i| i + 1);
        let Some(&(id, a)) = stops.get(next).or_else(|| stops.first()) else { return };
        self.focus = Some(id);
        if !matches!(id, Id::OpenFile | Id::Primary) {
            // Leave room for the label above a slider or a row of choices.
            let top = a.y - 40.0;
            let bottom = a.y + a.h + 8.0 - (HEIGHT - FOOTER_H);
            self.scroll = self.scroll.max(bottom).min(top).clamp(0.0, self.max_scroll());
        }
    }

    fn adjust_focused(&mut self, forward: bool, s: &mut Settings, env: &Env, out: &mut Vec<Action>) {
        let Some(id) = self.focus else { return };
        if is_slider(id) {
            let step = slider_spec(id).step;
            let value = slider_value(id, s) + if forward { step } else { -step };
            if self.set_slider(id, value, s) {
                out.push(Action::Changed { save: true });
                if id == Id::Volume {
                    out.push(Action::PlayTick);
                }
            }
            return;
        }
        let adjacent = |i: u8, n: usize| {
            let n = n as u8;
            (i + if forward { 1 } else { n - 1 }) % n
        };
        let next = match id {
            Id::Accent(i) => Id::Accent(adjacent(i, SWATCHES.len())),
            Id::Background(i) => Id::Background(adjacent(i, BACKGROUNDS.len())),
            Id::Animation(i) => Id::Animation(adjacent(i, ANIMATIONS.len())),
            Id::Highlight(i) => Id::Highlight(adjacent(i, HIGHLIGHTS.len())),
            _ => return,
        };
        self.focus = Some(next);
        self.activate(next, s, env, out);
    }

    /// Handle one input. Returns what the platform should do; changes to `settings` are made here.
    /// Re-render after any input (cheap) so hover and pressed states show.
    pub fn handle(&mut self, input: Input, settings: &mut Settings, env: &Env) -> Vec<Action> {
        let mut out = Vec::new();
        match input {
            Input::Move(x, y) => {
                self.mouse = (x, y);
                match self.pressed {
                    Some(id) if is_slider(id) => {
                        if self.set_slider_from_x(id, x, settings) {
                            out.push(Action::Changed { save: false });
                        }
                    }
                    _ => self.hover = self.hit(x, y).filter(|id| enabled(*id, settings)),
                }
            }
            Input::Down(x, y) => {
                self.focus = None;
                self.mouse = (x, y);
                let id = self.hit(x, y).filter(|id| enabled(*id, settings));
                self.pressed = id;
                if let Some(id) = id.filter(|id| is_slider(*id)) {
                    if self.set_slider_from_x(id, x, settings) {
                        out.push(Action::Changed { save: false });
                    }
                }
            }
            Input::Up(x, y) => {
                self.mouse = (x, y);
                if let Some(id) = self.pressed.take() {
                    if is_slider(id) {
                        out.push(Action::Changed { save: true });
                        if id == Id::Volume {
                            out.push(Action::PlayTick);
                        }
                    } else if self.hit(x, y) == Some(id) {
                        self.activate(id, settings, env, &mut out);
                    }
                }
                self.hover = self.hit(x, y).filter(|id| enabled(*id, settings));
            }
            Input::Leave => {
                if self.pressed.is_none() {
                    self.hover = None;
                }
                self.mouse = (-1.0, -1.0);
            }
            Input::Scroll(notches) => {
                self.scroll_by(notches * 56.0);
                self.hover = None; // recomputed after the next render
            }
            Input::Key(k) => match k {
                Key::Escape => out.push(Action::Close),
                Key::Tab { reverse } => self.focus_next(reverse, settings),
                Key::Enter | Key::Space => {
                    if let Some(id) = self.focus {
                        self.activate(id, settings, env, &mut out);
                    } else if k == Key::Enter {
                        out.push(Action::Close);
                    }
                }
                Key::Left | Key::Right => self.adjust_focused(k == Key::Right, settings, env, &mut out),
                Key::Up | Key::Down if self.focus.is_some_and(is_slider) => {
                    self.adjust_focused(k == Key::Up, settings, env, &mut out);
                }
                Key::Up => self.scroll_by(-56.0),
                Key::Down => self.scroll_by(56.0),
                Key::PageUp => self.scroll_by(-(HEIGHT - FOOTER_H - 60.0)),
                Key::PageDown => self.scroll_by(HEIGHT - FOOTER_H - 60.0),
                Key::Home => self.scroll_by(-self.max_scroll()),
                Key::End => self.scroll_by(self.max_scroll()),
            },
        }
        out
    }

    fn activate(&mut self, id: Id, s: &mut Settings, env: &Env, out: &mut Vec<Action>) {
        let changed = Action::Changed { save: true };
        match id {
            Id::Startup => out.push(Action::SetStartup(!env.startup)),
            Id::Admin => {
                if let Some(a) = env.admin.as_ref().filter(|a| !a.busy) {
                    out.push(Action::SetAdmin(!a.on));
                }
            }
            Id::Fullscreen => {
                s.fullscreen_games = !s.fullscreen_games;
                out.push(changed);
            }
            Id::Enabled => {
                s.enabled = !s.enabled;
                out.push(changed);
            }
            Id::Sounds => {
                s.sounds = !s.sounds;
                out.push(changed);
                if s.sounds {
                    out.push(Action::PlayTick);
                }
            }
            Id::Accent(i) => {
                if let Some(c) = SWATCHES.get(i as usize) {
                    s.accent = c.to_string();
                    out.push(changed);
                }
            }
            Id::Background(i) => {
                s.background = BACKGROUNDS[i as usize].0;
                out.push(changed);
            }
            Id::Animation(i) => {
                s.animation = ANIMATIONS[i as usize].0;
                self.preview.replay();
                out.push(changed);
            }
            Id::Highlight(i) => {
                s.highlight = HIGHLIGHTS[i as usize].0;
                out.push(changed);
            }
            Id::CheckUpdates => {
                s.check_for_updates = !s.check_for_updates;
                out.push(changed);
            }
            Id::AutoInstall => {
                s.install_updates_automatically = !s.install_updates_automatically;
                out.push(changed);
            }
            Id::UpdateButton => match env.update {
                UpdateState::Available(_) => out.push(Action::InstallUpdate),
                UpdateState::Checking | UpdateState::Downloading { .. } => {}
                _ => out.push(Action::CheckForUpdates),
            },
            Id::SkipUpdate => out.push(Action::SkipUpdate),
            Id::OpenFile => out.push(Action::OpenSettingsFile),
            Id::Primary => out.push(Action::Close),
            Id::Volume | Id::Size | Id::Speed | Id::Sensitivity => {}
        }
    }

    /// Returns true if the value changed.
    fn set_slider_from_x(&mut self, id: Id, x: f32, s: &mut Settings) -> bool {
        let Some(&(_, x0, x1)) = self.tracks.iter().find(|(t, _, _)| *t == id) else { return false };
        let spec = slider_spec(id);
        let f = ((x - x0) / (x1 - x0).max(1.0)).clamp(0.0, 1.0);
        let raw = spec.min + f * (spec.max - spec.min);
        self.set_slider(id, raw, s)
    }

    fn set_slider(&mut self, id: Id, raw: f32, s: &mut Settings) -> bool {
        let spec = slider_spec(id);
        let v = ((raw / spec.step).round() * spec.step).clamp(spec.min, spec.max);
        let old = slider_value(id, s);
        if (old - v).abs() < spec.step / 2.0 {
            return false;
        }
        match id {
            Id::Volume => s.volume = v.round() as u32,
            Id::Size => s.radius = v.round() as f64,
            Id::Speed => {
                s.animation_speed = (v as f64 * 10.0).round() / 10.0;
                self.preview.replay();
            }
            Id::Sensitivity => s.sensitivity = (v as f64 * 10.0).round() / 10.0,
            _ => return false,
        }
        true
    }

    /// Draw the whole window into `pm` (sized WIDTH x HEIGHT times `dpi`).
    pub fn render(&mut self, pm: &mut Pixmap, fonts: &mut Fonts, dpi: f32, settings: &Settings, env: &Env) {
        pm.fill(color(BG));
        self.hits.clear();
        self.controls.clear();
        self.tracks.clear();

        // The scrolling left column, drawn into its own pixmap so it's clipped above the footer.
        let view_h = HEIGHT - FOOTER_H;
        if let Some(mut left) = Pixmap::new((LEFT_W * dpi).ceil() as u32, (view_h * dpi).ceil() as u32) {
            left.fill(color(BG));
            if self.scroll_to_updates {
                // Lay out once to learn where Updates is, then draw for real.
                self.draw_left(&mut left, fonts, dpi, settings, env);
                self.scroll = (self.updates_y - 12.0).clamp(0.0, self.max_scroll());
                self.scroll_to_updates = false;
                self.hits.clear();
                self.tracks.clear();
                left.fill(color(BG));
            }
            self.scroll = self.scroll.clamp(0.0, self.max_scroll());
            self.draw_left(&mut left, fonts, dpi, settings, env);
            pm.draw_pixmap(0, 0, left.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }

        // Scrollbar.
        let max = self.max_scroll();
        if max > 0.0 {
            let thumb_h = (view_h * view_h / self.content_h).max(40.0);
            let y = 6.0 + (view_h - 12.0 - thumb_h) * (self.scroll / max);
            let mut p = Painter { pm, fonts, k: dpi, oy: 0.0 };
            p.rect(LEFT_W - 8.0, y, 4.0, thumb_h, 2.0, Rgba::new(255, 255, 255, 0.16));
        }

        let footer_start = self.hits.len();
        self.draw_footer(pm, fonts, dpi, settings);
        self.controls.extend_from_slice(&self.hits[footer_start..]);
        if let Some(id) = self.focus {
            if let Some((_, a)) = self.hits.iter().find(|(hit, _)| *hit == id) {
                let mut p = Painter { pm, fonts, k: dpi, oy: 0.0 };
                p.stroke_rect(a.x - 2.0, a.y - 2.0, a.w + 4.0, a.h + 4.0, 9.0, TEXT, 2.0);
            } else {
                // An action may have removed or disabled the focused control.
                self.focus = None;
            }
        }
        self.render_preview(pm, fonts, dpi, settings);

        // Things may have moved under the pointer (scrolling): recompute what it's over. The
        // highlight itself shows on the next render.
        if self.pressed.is_none() && self.mouse.0 >= 0.0 {
            self.hover = self.hit(self.mouse.0, self.mouse.1).filter(|id| enabled(*id, settings));
        }
    }

    /// Redraw just the preview card. Returns the device-pixel rect (x, y, w, h) that changed.
    pub fn render_preview(&mut self, pm: &mut Pixmap, fonts: &mut Fonts, dpi: f32, settings: &Settings) -> (i32, i32, i32, i32) {
        let (cx, cy, cw, ch) = CARD;
        let (x, y) = ((cx * dpi).round() as i32, (cy * dpi).round() as i32);
        let (w, h) = ((cw * dpi).round() as i32, (ch * dpi).round() as i32);
        if let Some(card) = self.preview.render(w as u32, h as u32, fonts, dpi, settings) {
            // Clear what was there (the card has rounded corners), then draw it.
            let mut p = Painter { pm, fonts, k: dpi, oy: 0.0 };
            p.rect(cx - 1.0, cy - 1.0, cw + 2.0, ch + 2.0, 0.0, BG);
            pm.draw_pixmap(x, y, card.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            let mut p = Painter { pm, fonts, k: dpi, oy: 0.0 };
            p.stroke_rect(cx + 0.5, cy + 0.5, cw - 1.0, ch - 1.0, 14.0, Rgba::new(255, 255, 255, 0.10), 1.0);
        }
        (x - 2, y - 2, w + 4, h + 4)
    }

    fn push_hit(&mut self, id: Id, x: f32, y: f32, w: f32, h: f32) {
        // Left-column hits are stored in window coordinates and clipped to the visible part.
        let top = (y - self.scroll).max(0.0);
        let bottom = (y + h - self.scroll).min(HEIGHT - FOOTER_H);
        if bottom > top {
            self.hits.push((id, Area { x, y: top, w, h: bottom - top }));
        }
    }

    fn draw_left(&mut self, pm: &mut Pixmap, fonts: &mut Fonts, dpi: f32, s: &Settings, env: &Env) {
        let accent = accent_rgba(s);
        let right = LEFT_W - PAD;
        let width = right - PAD;
        let mut y = 26.0;
        let hover = self.hover;
        let pressed = self.pressed;
        let mut p = Painter { pm, fonts, k: dpi, oy: self.scroll };

        // Header.
        if self.welcome {
            p.text(Weight::Bold, 26.0, "Welcome to TabWheel", PAD, y, TEXT);
            y += 40.0;
            let msg = "Hold Alt and tap Tab to open the wheel. Make it yours below. You can come back here any time from the tray icon.";
            y += p.wrapped(Weight::Regular, 13.5, msg, PAD, y, width, 3, MUTED) + 8.0;
        } else {
            p.text(Weight::Bold, 24.0, "Settings", PAD, y, TEXT);
            y += 36.0;
            p.text(Weight::Regular, 13.0, "Changes apply right away.", PAD, y, MUTED);
            y += 28.0;
        }

        let mut rows: Vec<(Id, Area)> = Vec::new();
        let mut tracks: Vec<(Id, f32, f32)> = Vec::new();

        // A section title.
        let section = |p: &mut Painter, y: &mut f32, title: &str| {
            *y += 18.0;
            p.text_spaced(Weight::Bold, 11.0, title, PAD, *y, accent.fade(0.9), 1.2);
            *y += 26.0;
        };
        let toggle = |p: &mut Painter, y: &mut f32, rows: &mut Vec<(Id, Area)>, id: Id, title: &str, sub: &str, on: bool, active: bool| {
            let h = 58.0;
            let a = Area { x: PAD - 12.0, y: *y, w: width + 24.0, h };
            if active && (hover == Some(id) || pressed == Some(id)) {
                p.rect(a.x, a.y, a.w, a.h, 10.0, HOVER);
            }
            let fade = if active { 1.0 } else { 0.4 };
            p.text(Weight::Semibold, 14.0, title, PAD, *y + 10.0, TEXT.fade(fade));
            p.text(Weight::Regular, 12.0, sub, PAD, *y + 31.0, MUTED.fade(fade));
            let (sw, sh) = (40.0, 22.0);
            let (sx, sy) = (right - sw, *y + (h - sh) / 2.0);
            p.rect(sx, sy, sw, sh, sh / 2.0, if on { accent.fade(fade) } else { TRACK.fade(fade) });
            let kx = if on { sx + sw - sh / 2.0 } else { sx + sh / 2.0 };
            p.circle(kx, sy + sh / 2.0, 8.0, if on { Rgba::new(255, 255, 255, fade) } else { KNOB_OFF.fade(fade) });
            if active {
                rows.push((id, a));
            }
            *y += h;
        };
        let slider = |p: &mut Painter, y: &mut f32, rows: &mut Vec<(Id, Area)>, tracks: &mut Vec<(Id, f32, f32)>, id: Id, title: &str, value: &str, active: bool, s: &Settings| {
            let fade = if active { 1.0 } else { 0.4 };
            p.text(Weight::Semibold, 14.0, title, PAD, *y + 8.0, TEXT.fade(fade));
            p.text_right(Weight::Semibold, 13.0, value, right, *y + 9.0, MUTED.fade(fade));
            let ty = *y + 42.0;
            let spec = slider_spec(id);
            let f = ((slider_value(id, s) - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0);
            let kx = PAD + 8.0 + f * (width - 16.0);
            p.rect(PAD, ty - 2.0, width, 4.0, 2.0, TRACK.fade(fade));
            p.rect(PAD, ty - 2.0, kx - PAD, 4.0, 2.0, accent.fade(fade));
            let big = active && (hover == Some(id) || pressed == Some(id));
            p.circle(kx, ty, if big { 9.0 } else { 8.0 }, Rgba::new(255, 255, 255, fade));
            if active {
                rows.push((id, Area { x: PAD - 10.0, y: *y + 26.0, w: width + 20.0, h: 32.0 }));
                tracks.push((id, PAD + 8.0, PAD + width - 8.0));
            }
            *y += 66.0;
        };
        let segmented = |p: &mut Painter, y: &mut f32, rows: &mut Vec<(Id, Area)>, title: &str, labels: &[&str], selected: usize, make: fn(u8) -> Id| {
            p.text(Weight::Semibold, 14.0, title, PAD, *y + 8.0, TEXT);
            let (by, bh, gap) = (*y + 34.0, 34.0, 6.0);
            let n = labels.len() as f32;
            let bw = (width - gap * (n - 1.0)) / n;
            for (i, label) in labels.iter().enumerate() {
                let id = make(i as u8);
                let bx = PAD + i as f32 * (bw + gap);
                let on = i == selected;
                let hot = hover == Some(id) || pressed == Some(id);
                if on {
                    p.rect(bx, by, bw, bh, 9.0, accent.fade(0.22));
                    p.stroke_rect(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, 9.0, accent.fade(0.9), 1.0);
                } else {
                    p.rect(bx, by, bw, bh, 9.0, Rgba::new(255, 255, 255, if hot { 0.08 } else { 0.04 }));
                    p.stroke_rect(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, 9.0, LINE, 1.0);
                }
                let tw = p.text_w(Weight::Semibold, 12.5, label);
                p.text(Weight::Semibold, 12.5, label, bx + (bw - tw) / 2.0, by + 9.0, if on { TEXT } else { MUTED });
                rows.push((id, Area { x: bx, y: by, w: bw, h: bh }));
            }
            *y += 82.0;
        };

        section(&mut p, &mut y, "GENERAL");
        toggle(&mut p, &mut y, &mut rows, Id::Startup, env.startup_label, "Open TabWheel automatically when you sign in", env.startup, true);
        toggle(&mut p, &mut y, &mut rows, Id::Enabled, "Replace Alt+Tab", "Turn off to get the normal switcher back", s.enabled, true);
        if let Some(admin) = &env.admin {
            let sub = if !admin.note.is_empty() {
                admin.note.as_str()
            } else if admin.busy {
                "Switching over…"
            } else {
                "So it also works in apps and games run as admin"
            };
            toggle(&mut p, &mut y, &mut rows, Id::Admin, "Run as administrator", sub, admin.on, !admin.busy);
        }
        if env.games {
            toggle(&mut p, &mut y, &mut rows, Id::Fullscreen, "Show over fullscreen games", "Minimizes a game in exclusive fullscreen first", s.fullscreen_games, true);
        }

        section(&mut p, &mut y, "SOUND");
        toggle(&mut p, &mut y, &mut rows, Id::Sounds, "Click sounds", "Ticks as you move between apps", s.sounds, true);
        slider(&mut p, &mut y, &mut rows, &mut tracks, Id::Volume, "Volume", &format!("{}%", s.volume.min(100)), s.sounds, s);

        section(&mut p, &mut y, "LOOK");
        {
            p.text(Weight::Semibold, 14.0, "Highlight colour", PAD, y + 8.0, TEXT);
            let current = s.accent_rgb();
            let mut swatches: Vec<(Option<u8>, (u8, u8, u8))> =
                SWATCHES.iter().enumerate().map(|(i, c)| (Some(i as u8), hex(c))).collect();
            if !swatches.iter().any(|(_, c)| *c == current) {
                swatches.push((None, current)); // a custom colour from settings.json
            }
            let (r, gap) = (13.0, 12.0);
            let cy = y + 50.0;
            for (i, (idx, c)) in swatches.iter().enumerate() {
                let x = PAD + r + i as f32 * (2.0 * r + gap);
                let on = *c == current;
                if on {
                    p.ring(x, cy, r + 4.5, Rgba::new(255, 255, 255, 0.9), 2.0);
                } else if idx.is_some_and(|k| hover == Some(Id::Accent(k))) {
                    p.ring(x, cy, r + 4.5, Rgba::new(255, 255, 255, 0.3), 2.0);
                }
                p.circle(x, cy, r, Rgba::new(c.0, c.1, c.2, 1.0));
                if let Some(k) = idx {
                    rows.push((Id::Accent(*k), Area { x: x - r - 4.0, y: cy - r - 4.0, w: 2.0 * r + 8.0, h: 2.0 * r + 8.0 }));
                }
            }
            y += 80.0;
        }
        let pct = (s.radius() / 250.0 * 100.0).round();
        slider(&mut p, &mut y, &mut rows, &mut tracks, Id::Size, "Wheel size", &format!("{pct}%"), true, s);
        let bi = BACKGROUNDS.iter().position(|(b, _)| *b == s.background).unwrap_or(0);
        segmented(&mut p, &mut y, &mut rows, "Background", &BACKGROUNDS.map(|(_, l)| l), bi, Id::Background);

        section(&mut p, &mut y, "MOTION");
        let ai = ANIMATIONS.iter().position(|(a, _)| *a == s.animation).unwrap_or(0);
        segmented(&mut p, &mut y, &mut rows, "Opening animation", &ANIMATIONS.map(|(_, l)| l), ai, Id::Animation);
        slider(&mut p, &mut y, &mut rows, &mut tracks, Id::Speed, "Animation speed", &format!("{:.1}×", s.animation_speed()), true, s);
        let hi = HIGHLIGHTS.iter().position(|(h, _)| *h == s.highlight).unwrap_or(0);
        segmented(&mut p, &mut y, &mut rows, "Highlight movement", &HIGHLIGHTS.map(|(_, l)| l), hi, Id::Highlight);

        section(&mut p, &mut y, "CONTROLS");
        slider(&mut p, &mut y, &mut rows, &mut tracks, Id::Sensitivity, "Mouse sensitivity", &format!("{:.1}×", s.sensitivity()), true, s);

        self.updates_y = y;
        section(&mut p, &mut y, "UPDATES");
        toggle(&mut p, &mut y, &mut rows, Id::CheckUpdates, "Check for updates", "Once a day, from GitHub. Nothing about you is sent.", s.check_for_updates, true);
        toggle(
            &mut p,
            &mut y,
            &mut rows,
            Id::AutoInstall,
            "Install updates automatically",
            "When off, a notification asks you first",
            s.install_updates_automatically && s.check_for_updates,
            s.check_for_updates,
        );

        // Update status and button.
        {
            let version = env!("CARGO_PKG_VERSION");
            let (title, detail, button, busy): (String, String, &str, bool) = match &env.update {
                UpdateState::Idle => (format!("You have version {version}"), String::new(), "Check now", false),
                UpdateState::Checking => ("Checking for updates…".into(), String::new(), "Checking…", true),
                UpdateState::UpToDate => (format!("You're up to date ({version})"), String::new(), "Check again", false),
                UpdateState::Available(r) => (format!("Version {} is available", r.version), r.notes.clone(), "Update now", false),
                UpdateState::Downloading { version: v, .. } => (format!("Installing version {v}…"), "TabWheel restarts by itself when it's done.".into(), "Updating…", true),
                UpdateState::Failed(e) => ("Update failed".into(), e.clone(), "Try again", false),
            };
            let bw = p.text_w(Weight::Semibold, 13.0, button) + 32.0;
            let text_w = width - bw - 16.0;
            let top = y + 8.0;
            p.text(Weight::Semibold, 14.0, &title, PAD, top, TEXT);
            let mut ty = top + 22.0;
            if !detail.is_empty() {
                ty += p.wrapped(Weight::Regular, 12.0, &detail, PAD, ty, text_w, 3, MUTED);
            }
            let (bx, by, bh) = (right - bw, top - 4.0, 34.0);
            let hot = !busy && (hover == Some(Id::UpdateButton) || pressed == Some(Id::UpdateButton));
            let primary = env.update.available().is_some();
            if primary {
                p.rect(bx, by, bw, bh, 9.0, if hot { accent.lighten(0.15) } else { accent });
                let tw = p.text_w(Weight::Semibold, 13.0, button);
                p.text(Weight::Semibold, 13.0, button, bx + (bw - tw) / 2.0, by + 9.0, on_accent(accent));
            } else {
                p.rect(bx, by, bw, bh, 9.0, Rgba::new(255, 255, 255, if hot { 0.10 } else { 0.05 }));
                p.stroke_rect(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, 9.0, LINE, 1.0);
                let tw = p.text_w(Weight::Semibold, 13.0, button);
                p.text(Weight::Semibold, 13.0, button, bx + (bw - tw) / 2.0, by + 9.0, if busy { FAINT } else { TEXT });
            }
            if !busy {
                rows.push((Id::UpdateButton, Area { x: bx, y: by, w: bw, h: bh }));
            }
            if primary {
                let label = "Skip this version";
                let lw = p.text_w(Weight::Regular, 12.0, label);
                let ly = ty + 4.0;
                let c = if hover == Some(Id::SkipUpdate) { TEXT } else { MUTED };
                p.text(Weight::Regular, 12.0, label, PAD, ly, c);
                p.rect(PAD, ly + 16.0, lw, 1.0, 0.0, c.fade(0.6));
                rows.push((Id::SkipUpdate, Area { x: PAD - 4.0, y: ly - 4.0, w: lw + 8.0, h: 24.0 }));
                ty = ly + 22.0;
            }
            y = ty.max(by + bh) + 28.0;
        }

        self.content_h = y;
        for &(id, a) in &rows {
            self.push_hit(id, a.x, a.y, a.w, a.h);
        }
        self.controls = rows;
        self.tracks = tracks;
    }

    fn draw_footer(&mut self, pm: &mut Pixmap, fonts: &mut Fonts, dpi: f32, s: &Settings) {
        let accent = accent_rgba(s);
        let top = HEIGHT - FOOTER_H;
        let mut p = Painter { pm, fonts, k: dpi, oy: 0.0 };
        p.rect(0.0, top, WIDTH, 1.0, 0.0, LINE);

        let link = "Open settings file";
        let lw = p.text_w(Weight::Regular, 12.5, link);
        let ly = top + 24.0;
        let c = if self.hover == Some(Id::OpenFile) { TEXT } else { MUTED };
        p.text(Weight::Regular, 12.5, link, PAD, ly, c);
        p.rect(PAD, ly + 17.0, lw, 1.0, 0.0, c.fade(0.5));
        self.hits.push((Id::OpenFile, Area { x: PAD - 4.0, y: ly - 6.0, w: lw + 8.0, h: 28.0 }));
        p.text(Weight::Regular, 12.5, &format!("TabWheel {}", env!("CARGO_PKG_VERSION")), PAD + lw + 24.0, ly, FAINT);

        let label = if self.welcome { "Start using TabWheel" } else { "Done" };
        let bw = p.text_w(Weight::Semibold, 14.0, label) + 44.0;
        let (bx, by, bh) = (WIDTH - 24.0 - bw, top + 12.0, 40.0);
        let hot = self.hover == Some(Id::Primary) || self.pressed == Some(Id::Primary);
        p.rect(bx, by, bw, bh, 10.0, if hot { accent.lighten(0.15) } else { accent });
        let tw = p.text_w(Weight::Semibold, 14.0, label);
        p.text(Weight::Semibold, 14.0, label, bx + (bw - tw) / 2.0, by + 11.0, on_accent(accent));
        self.hits.push((Id::Primary, Area { x: bx, y: by, w: bw, h: bh }));
    }
}

fn is_slider(id: Id) -> bool {
    matches!(id, Id::Volume | Id::Size | Id::Speed | Id::Sensitivity)
}

fn enabled(id: Id, s: &Settings) -> bool {
    match id {
        Id::Volume => s.sounds,
        Id::AutoInstall => s.check_for_updates,
        _ => true,
    }
}

struct SliderSpec {
    min: f32,
    max: f32,
    step: f32,
}

fn slider_spec(id: Id) -> SliderSpec {
    match id {
        Id::Volume => SliderSpec { min: 0.0, max: 100.0, step: 5.0 },
        Id::Size => SliderSpec { min: 170.0, max: 360.0, step: 10.0 },
        Id::Speed => SliderSpec { min: 0.5, max: 2.0, step: 0.1 },
        _ => SliderSpec { min: 0.5, max: 2.0, step: 0.1 },
    }
}

fn slider_value(id: Id, s: &Settings) -> f32 {
    match id {
        Id::Volume => s.volume.min(100) as f32,
        Id::Size => s.radius(),
        Id::Speed => s.animation_speed(),
        Id::Sensitivity => s.sensitivity(),
        _ => 0.0,
    }
}

fn hex(s: &str) -> (u8, u8, u8) {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0x4FA3FF);
    ((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn accent_rgba(s: &Settings) -> Rgba {
    let (r, g, b) = s.accent_rgb();
    Rgba::new(r, g, b, 1.0)
}

/// Dark text on light accents, white on dark ones.
fn on_accent(c: Rgba) -> Rgba {
    let lum = 0.2126 * c.r as f32 + 0.7152 * c.g as f32 + 0.0722 * c.b as f32;
    if lum > 140.0 { Rgba::new(0x0B, 0x0D, 0x12, 1.0) } else { Rgba::new(255, 255, 255, 1.0) }
}

trait Lighten {
    fn lighten(self, k: f32) -> Rgba;
}

impl Lighten for Rgba {
    fn lighten(self, k: f32) -> Rgba {
        let l = |v: u8| (v as f32 + (255.0 - v as f32) * k).round() as u8;
        Rgba::new(l(self.r), l(self.g), l(self.b), self.a)
    }
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, (c.a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn paint(c: Rgba) -> Paint<'static> {
    Paint { shader: Shader::SolidColor(color(c)), anti_alias: true, ..Paint::default() }
}

/// Draws in logical coordinates: device = (logical - (0, oy)) * k.
struct Painter<'a> {
    pm: &'a mut Pixmap,
    fonts: &'a mut Fonts,
    k: f32,
    oy: f32,
}

#[allow(clippy::too_many_arguments)]
impl Painter<'_> {
    fn ts(&self) -> Transform {
        Transform::from_row(self.k, 0.0, 0.0, self.k, 0.0, -self.oy * self.k)
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        if let Some(path) = rounded_rect(x, y, w, h, r) {
            let ts = self.ts();
            self.pm.fill_path(&path, &paint(c), FillRule::Winding, ts, None);
        }
    }

    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba, width: f32) {
        if let Some(path) = rounded_rect(x, y, w, h, r) {
            let ts = self.ts();
            self.pm.stroke_path(&path, &paint(c), &Stroke { width, ..Stroke::default() }, ts, None);
        }
    }

    fn circle(&mut self, x: f32, y: f32, r: f32, c: Rgba) {
        if let Some(path) = PathBuilder::from_circle(x, y, r) {
            let ts = self.ts();
            self.pm.fill_path(&path, &paint(c), FillRule::Winding, ts, None);
        }
    }

    fn ring(&mut self, x: f32, y: f32, r: f32, c: Rgba, width: f32) {
        if let Some(path) = PathBuilder::from_circle(x, y, r) {
            let ts = self.ts();
            self.pm.stroke_path(&path, &paint(c), &Stroke { width, ..Stroke::default() }, ts, None);
        }
    }

    fn text_w(&self, w: Weight, size: f32, s: &str) -> f32 {
        self.fonts.width(w, size * self.k, s) / self.k
    }

    fn text(&mut self, w: Weight, size: f32, s: &str, x: f32, y: f32, c: Rgba) {
        let (dx, dy) = (x * self.k, (y - self.oy) * self.k);
        if dy > self.pm.height() as f32 + 4.0 || dy < -size * self.k * 2.0 {
            return; // scrolled out of view
        }
        self.fonts.draw(self.pm, w, size * self.k, s, dx, dy, c);
    }

    fn text_right(&mut self, w: Weight, size: f32, s: &str, right: f32, y: f32, c: Rgba) {
        let tw = self.text_w(w, size, s);
        self.text(w, size, s, right - tw, y, c);
    }

    /// Letter-spaced text (section titles).
    fn text_spaced(&mut self, w: Weight, size: f32, s: &str, x: f32, y: f32, c: Rgba, spacing: f32) {
        let mut pen = x;
        let mut buf = [0u8; 4];
        for ch in s.chars() {
            let g = ch.encode_utf8(&mut buf);
            self.text(w, size, g, pen, y, c);
            pen += self.text_w(w, size, g) + spacing;
        }
    }

    /// Left-aligned wrapped text. Returns the height used.
    fn wrapped(&mut self, w: Weight, size: f32, s: &str, x: f32, y: f32, max_w: f32, max_lines: usize, c: Rgba) -> f32 {
        let lines = self.fonts.wrap(w, size * self.k, s, max_w * self.k, max_lines);
        let lh = self.fonts.line_height(w, size * self.k) / self.k;
        for (i, line) in lines.iter().enumerate() {
            self.text(w, size, line, x, y + i as f32 * lh, c);
        }
        lines.len() as f32 * lh
    }
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(tiny_skia::Rect::from_xywh(x, y, w, h)?));
    }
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

// ---------- the live preview ----------

const CYCLE: f32 = 5.4;
const GAP: f32 = 0.7;
const STEP: f32 = 0.85;

/// A pretend desktop with the wheel opening over it, replayed in a loop with the current settings.
struct Preview {
    wheel: Wheel,
    clock: f32,
    steps: u32,
    open: bool,
    /// (width, height, the sharp desktop) in device pixels.
    desktop: Option<(u32, u32, Frame)>,
    /// The backdrop for `desktop` in `backdrop_style`.
    backdrop: Option<(Background, Frame)>,
    mask: Option<(u32, u32, Mask)>,
    canvas: Option<Pixmap>,
}

impl Preview {
    fn new() -> Preview {
        let mut wheel = Wheel::new(250.0, (0x4F, 0xA3, 0xFF));
        wheel.tab_names = vec!["Apps".into(), "Pinned".into()];
        Preview { wheel, clock: GAP - 0.05, steps: 0, open: false, desktop: None, backdrop: None, mask: None, canvas: None }
    }

    /// Show the opening animation again (after its style or speed changed).
    fn replay(&mut self) {
        self.clock = GAP - 0.05;
        self.open = false;
    }

    fn tick(&mut self, dt: f32, settings: &Settings) {
        apply_look(&mut self.wheel, settings);
        self.clock += dt.clamp(0.0, 0.1);
        if self.clock >= CYCLE {
            self.clock = 0.0;
            self.open = false;
        }
        if !self.open && self.clock >= GAP {
            self.open = true;
            self.steps = 0;
            self.wheel.reset(sample_items(), 0);
        }
        if self.open {
            let want = ((self.clock - GAP) / STEP) as u32;
            while self.steps < want.min(4) {
                self.wheel.step(1);
                self.steps += 1;
            }
            self.wheel.update(dt.clamp(0.0, 0.1), 0.0, 0.0, 1e9);
            self.wheel.take_selection_changed();
        }
    }

    fn render(&mut self, w: u32, h: u32, fonts: &mut Fonts, dpi: f32, s: &Settings) -> Option<Pixmap> {
        if w == 0 || h == 0 {
            return None;
        }
        // Fit the largest wheel the size slider allows; smaller settings then look smaller.
        let pscale = (w as f32 / dpi) / ((360.0 + 34.0) * 2.0);
        let pdpi = dpi * pscale;
        if self.desktop.as_ref().is_none_or(|d| d.0 != w || d.1 != h) {
            self.desktop = Some((w, h, fake_desktop(w, h, dpi)));
            self.backdrop = None;
        }
        let (_, _, sharp) = self.desktop.as_ref()?;
        if self.backdrop.as_ref().is_none_or(|b| b.0 != s.background) {
            self.backdrop = Some((s.background, gfx::frosted(sharp, pdpi, s.background)));
        }
        let (_, frosted) = self.backdrop.as_ref()?;

        let t = if self.open { (self.wheel.open_ease() * 256.0).round() as u32 } else { 0 };
        let mut px = vec![0u32; sharp.px.len()];
        gfx::blend_into(&mut px, &sharp.px, &frosted.px, w as usize, t);
        let mut card = Pixmap::new(w, h)?;
        for (o, p) in card.data_mut().chunks_exact_mut(4).zip(&px) {
            o.copy_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
        }

        if self.open {
            let size = self.wheel.canvas_size(pdpi);
            if self.canvas.as_ref().is_none_or(|c| c.width() != size) {
                self.canvas = Pixmap::new(size, size);
            }
            if let Some(canvas) = self.canvas.as_mut() {
                self.wheel.render(canvas, fonts, pdpi);
                let x = (w as i32 - size as i32) / 2;
                let y = (h as i32 - size as i32) / 2 - (14.0 * dpi) as i32;
                card.draw_pixmap(x, y, canvas.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            }
        }

        // Labels on top.
        {
            let mut p = Painter { pm: &mut card, fonts, k: dpi, oy: 0.0 };
            let label = "PREVIEW";
            let lw = p.text_w(Weight::Bold, 10.0, label) + 7.0 * 1.0;
            p.rect(14.0, 14.0, lw + 18.0, 22.0, 11.0, Rgba::new(0, 0, 0, 0.45));
            p.text_spaced(Weight::Bold, 10.0, label, 23.0, 19.5, Rgba::new(255, 255, 255, 0.85), 1.0);
            let hint = "Hold Alt and tap Tab to try it for real";
            let cw = w as f32 / dpi;
            let ch = h as f32 / dpi;
            let tw = p.text_w(Weight::Regular, 12.0, hint);
            // Just above the pretend taskbar (the bottom 8%), so it doesn't cover its icons.
            let top = ch * 0.92 - 36.0;
            p.rect((cw - tw) / 2.0 - 12.0, top, tw + 24.0, 26.0, 13.0, Rgba::new(0, 0, 0, 0.45));
            p.text(Weight::Regular, 12.0, hint, (cw - tw) / 2.0, top + 5.5, Rgba::new(255, 255, 255, 0.8));
        }

        // Round the corners.
        if self.mask.as_ref().is_none_or(|m| m.0 != w || m.1 != h) {
            let mut mask = Mask::new(w, h)?;
            let r = 14.0 * dpi;
            if let Some(path) = rounded_rect(0.0, 0.0, w as f32, h as f32, r) {
                mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
            }
            self.mask = Some((w, h, mask));
        }
        if let Some((_, _, mask)) = &self.mask {
            card.apply_mask(mask);
        }
        Some(card)
    }
}

fn sample_items() -> Vec<WheelItem> {
    [("Browser", "Weekend plans - Search"), ("Code", "main.rs - tabwheel"), ("Music", "Now playing"), ("Chat", "Team"), ("Files", "Downloads"), ("Terminal", "~/projects")]
        .iter()
        .enumerate()
        .map(|(i, (n, t))| WheelItem {
            win: i as u64 + 1,
            exe: None,
            name: n.to_string(),
            subtitle: t.to_string(),
            icon: None,
            desktop: 0,
            screen: 0,
        })
        .collect()
}

/// A colourful pretend desktop with a couple of windows on it.
fn fake_desktop(w: u32, h: u32, dpi: f32) -> Frame {
    let mut out = Frame::new(w as usize, h as usize);
    let Some(mut pm) = Pixmap::new(w, h) else { return out };
    let (fw, fh) = (w as f32, h as f32);
    if let Some(shader) = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(fw * 0.4, fh),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0x1E, 0x3A, 0x8A, 255)),
            GradientStop::new(0.55, Color::from_rgba8(0x5B, 0x21, 0xB6, 255)),
            GradientStop::new(1.0, Color::from_rgba8(0xDB, 0x27, 0x77, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        pm.fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, fw, fh).unwrap(), &Paint { shader, ..Paint::default() }, Transform::identity(), None);
    }
    let fill = |pm: &mut Pixmap, x: f32, y: f32, ww: f32, hh: f32, r: f32, c: Rgba| {
        if let Some(path) = rounded_rect(x * fw, y * fh, ww * fw, hh * fh, r * dpi) {
            pm.fill_path(&path, &paint(c), FillRule::Winding, Transform::identity(), None);
        }
    };
    // A light window (a page with text lines).
    fill(&mut pm, 0.07, 0.08, 0.62, 0.46, 8.0, Rgba::new(0xF3, 0xF4, 0xF6, 1.0));
    fill(&mut pm, 0.07, 0.08, 0.62, 0.05, 8.0, Rgba::new(0xE2, 0xE5, 0xEA, 1.0));
    for (i, c) in [Rgba::new(0xEF, 0x44, 0x44, 1.0), Rgba::new(0xEA, 0xB3, 0x08, 1.0), Rgba::new(0x22, 0xC5, 0x5E, 1.0)].iter().enumerate() {
        fill(&mut pm, 0.09 + i as f32 * 0.03, 0.097, 0.018, 0.018, 4.0, *c);
    }
    fill(&mut pm, 0.11, 0.17, 0.30, 0.035, 3.0, Rgba::new(0x1F, 0x29, 0x37, 1.0));
    for i in 0..6 {
        let ww = [0.50, 0.46, 0.52, 0.38, 0.48, 0.30][i];
        fill(&mut pm, 0.11, 0.24 + i as f32 * 0.045, ww, 0.018, 3.0, Rgba::new(0xCB, 0xD5, 0xE1, 1.0));
    }
    fill(&mut pm, 0.45, 0.17, 0.2, 0.12, 6.0, Rgba::new(0x93, 0xC5, 0xFD, 1.0));
    // A dark window (code).
    fill(&mut pm, 0.36, 0.40, 0.58, 0.42, 8.0, Rgba::new(0x11, 0x18, 0x27, 1.0));
    fill(&mut pm, 0.36, 0.40, 0.58, 0.05, 8.0, Rgba::new(0x1F, 0x29, 0x37, 1.0));
    let code = [Rgba::new(0x60, 0xA5, 0xFA, 1.0), Rgba::new(0xF4, 0x72, 0xB6, 1.0), Rgba::new(0x34, 0xD3, 0x99, 1.0), Rgba::new(0xFB, 0xBF, 0x24, 1.0)];
    for i in 0..7 {
        let indent = [0.0, 0.03, 0.06, 0.06, 0.03, 0.0, 0.03][i];
        let ww = [0.22, 0.30, 0.18, 0.26, 0.14, 0.20, 0.32][i];
        fill(&mut pm, 0.39 + indent, 0.49 + i as f32 * 0.042, ww, 0.016, 3.0, code[i % code.len()]);
    }
    // Taskbar.
    fill(&mut pm, 0.0, 0.92, 1.0, 0.08, 0.0, Rgba::new(0x0F, 0x17, 0x2A, 0.92));
    for i in 0..5 {
        let c = [Rgba::new(0x60, 0xA5, 0xFA, 1.0), Rgba::new(0xF9, 0x73, 0x16, 1.0), Rgba::new(0x22, 0xC5, 0x5E, 1.0), Rgba::new(0xA7, 0x8B, 0xFA, 1.0), Rgba::new(0xE5, 0xE7, 0xEB, 1.0)][i];
        fill(&mut pm, 0.36 + i as f32 * 0.06, 0.935, 0.035, 0.035 * fw / fh * (fh / fw) * 1.0, 4.0, c);
    }
    for (o, p) in out.px.iter_mut().zip(pm.pixels()) {
        *o = ((p.red() as u32) << 16) | ((p.green() as u32) << 8) | p.blue() as u32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env() -> Env {
        Env { startup: false, startup_label: "Start with Windows", update: UpdateState::Idle, admin: Some(AdminState::default()), games: true }
    }

    fn rendered(ui: &mut SettingsUi, s: &Settings) {
        let mut fonts = Fonts::load();
        let mut pm = Pixmap::new(WIDTH as u32, HEIGHT as u32).unwrap();
        ui.render(&mut pm, &mut fonts, 1.0, s, &env());
    }

    fn click_on(ui: &mut SettingsUi, id: Id, s: &mut Settings) -> Vec<Action> {
        let a = ui.hits.iter().find(|(h, _)| *h == id).map(|(_, a)| *a).expect("widget visible");
        let (x, y) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
        let mut out = ui.handle(Input::Down(x, y), s, &env());
        out.extend(ui.handle(Input::Up(x, y), s, &env()));
        out
    }

    #[test]
    fn toggles_choices_and_close() {
        let mut ui = SettingsUi::new(true);
        let mut s = Settings::default();
        rendered(&mut ui, &s);
        assert_eq!(click_on(&mut ui, Id::Startup, &mut s), vec![Action::SetStartup(true)]);
        assert_eq!(click_on(&mut ui, Id::Admin, &mut s), vec![Action::SetAdmin(true)]);
        assert_eq!(click_on(&mut ui, Id::Fullscreen, &mut s), vec![Action::Changed { save: true }]);
        assert!(!s.fullscreen_games);
        ui.handle(Input::Scroll(3.0), &mut s, &env());
        rendered(&mut ui, &s);
        assert_eq!(click_on(&mut ui, Id::Sounds, &mut s), vec![Action::Changed { save: true }]);
        assert!(!s.sounds);
        // Volume is disabled while sounds are off.
        rendered(&mut ui, &s);
        assert!(!ui.hits.iter().any(|(h, _)| *h == Id::Volume));
        click_on(&mut ui, Id::Accent(2), &mut s);
        assert_eq!(s.accent, SWATCHES[2]);
        assert_eq!(click_on(&mut ui, Id::Primary, &mut s), vec![Action::Close]);
        assert_eq!(ui.handle(Input::Key(Key::Escape), &mut s, &env()), vec![Action::Close]);
    }

    #[test]
    fn keyboard_reaches_every_group_skips_disabled_controls_and_wraps() {
        let mut ui = SettingsUi::new(false);
        let mut s = Settings { sounds: false, check_for_updates: false, ..Settings::default() };
        let mut env = env();
        env.admin = None;
        env.games = false;
        let mut fonts = Fonts::load();
        let mut pm = Pixmap::new(WIDTH as u32, HEIGHT as u32).unwrap();
        ui.render(&mut pm, &mut fonts, 1.0, &s, &env);
        let tab = Input::Key(Key::Tab { reverse: false });
        for id in [
            Id::Startup, Id::Enabled, Id::Sounds, Id::Accent(0), Id::Size, Id::Background(0),
            Id::Animation(0), Id::Speed, Id::Highlight(0), Id::Sensitivity, Id::CheckUpdates,
            Id::UpdateButton, Id::OpenFile, Id::Primary, Id::Startup,
        ] {
            ui.handle(tab, &mut s, &env);
            ui.render(&mut pm, &mut fonts, 1.0, &s, &env);
            assert_eq!(ui.focus, Some(id));
            assert!(ui.hits.iter().any(|(hit, _)| *hit == id));
            if id == Id::Accent(0) {
                ui.handle(Input::Key(Key::Right), &mut s, &env);
                assert_eq!(s.accent, SWATCHES[1]);
            } else if id == Id::Size {
                ui.handle(Input::Key(Key::Left), &mut s, &env);
                assert_eq!(s.radius(), 240.0);
            } else if id == Id::UpdateButton {
                assert_eq!(ui.handle(Input::Key(Key::Space), &mut s, &env), vec![Action::CheckForUpdates]);
            }
        }
        ui.handle(Input::Key(Key::Tab { reverse: true }), &mut s, &env);
        assert_eq!(ui.focus, Some(Id::Primary));
        assert_eq!(ui.handle(Input::Key(Key::Enter), &mut s, &env), vec![Action::Close]);
    }

    #[test]
    fn slider_drag_and_scroll_to_updates() {
        let mut ui = SettingsUi::new(false);
        let mut s = Settings::default();
        rendered(&mut ui, &s);
        let &(_, x0, x1) = ui.tracks.iter().find(|(t, _, _)| *t == Id::Volume).unwrap();
        let a = ui.hits.iter().find(|(h, _)| *h == Id::Volume).unwrap().1;
        let y = a.y + a.h / 2.0;
        ui.handle(Input::Down(x0 + (x1 - x0) * 0.5, y), &mut s, &env());
        assert_eq!(s.volume, 50);
        ui.handle(Input::Move(x0 - 50.0, y), &mut s, &env());
        assert_eq!(s.volume, 0);
        let out = ui.handle(Input::Up(x0 - 50.0, y), &mut s, &env());
        assert_eq!(out, vec![Action::Changed { save: true }, Action::PlayTick]);

        ui.show_updates();
        rendered(&mut ui, &s);
        assert!(ui.scroll > 0.0);
        assert!(ui.hits.iter().any(|(h, _)| *h == Id::UpdateButton));
    }

    /// `cargo test render_settings -- --ignored` writes target/settings-*.png.
    #[test]
    #[ignore]
    fn render_settings() {
        let mut fonts = Fonts::load();
        let dpi = 1.5;
        for (name, welcome, update, scroll) in [
            ("welcome", true, UpdateState::Idle, false),
            ("keyboard", false, UpdateState::Idle, false),
            ("updates", false, UpdateState::Available(crate::update::Release {
                version: "0.4.0".into(), notes: "Faster wheel, new Spin animation and a settings window.".into(),
                url: String::new(), sha256: String::new(), size: 0,
            }), true),
        ] {
            let mut ui = SettingsUi::new(welcome);
            let s = Settings::default();
            for _ in 0..80 {
                ui.tick(1.0 / 60.0, &s);
            }
            if scroll {
                ui.show_updates();
            }
            let mut pm = Pixmap::new((WIDTH * dpi) as u32, (HEIGHT * dpi) as u32).unwrap();
            let env = Env { startup: true, startup_label: "Start with Windows", update, admin: Some(AdminState::default()), games: true };
            if name == "keyboard" {
                ui.render(&mut pm, &mut fonts, dpi, &s, &env);
                ui.focus_next(false, &s);
            }
            ui.render(&mut pm, &mut fonts, dpi, &s, &env);
            pm.save_png(format!("{}/target/settings-{name}.png", env!("CARGO_MANIFEST_DIR"))).unwrap();
        }
    }
}
