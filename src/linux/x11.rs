//! X11 plumbing: atoms, keyboard mapping, monitors, the EWMH window list, virtual desktops and
//! window activation.

use crate::gfx::{pixmap_from_argb, Rect};
use crate::session::Desktop;
use crate::wheel::{DesktopId, Icon, WheelItem};
use std::collections::HashMap;
use std::rc::Rc;
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

macro_rules! atoms {
    ($($name:ident),* $(,)?) => {
        #[allow(non_snake_case, dead_code)]
        pub struct Atoms { $(pub $name: Atom,)* }
        impl Atoms {
            #[allow(non_snake_case)]
            fn new(c: &RustConnection) -> Res<Atoms> {
                $( let $name = c.intern_atom(false, stringify!($name).as_bytes())?; )*
                Ok(Atoms { $($name: $name.reply()?.atom,)* })
            }
        }
    };
}

atoms!(
    UTF8_STRING,
    RESOURCE_MANAGER,
    _NET_SUPPORTED,
    _NET_CLIENT_LIST,
    _NET_CLIENT_LIST_STACKING,
    _NET_ACTIVE_WINDOW,
    _NET_WM_NAME,
    _NET_WM_PID,
    _NET_WM_ICON,
    _NET_WM_DESKTOP,
    _NET_NUMBER_OF_DESKTOPS,
    _NET_CURRENT_DESKTOP,
    _NET_DESKTOP_NAMES,
    _NET_WM_WINDOW_TYPE,
    _NET_WM_WINDOW_TYPE_NORMAL,
    _NET_WM_WINDOW_TYPE_DIALOG,
    _NET_WM_STATE,
    _NET_WM_STATE_SKIP_TASKBAR,
    _NET_SUPPORTING_WM_CHECK,
    WM_PROTOCOLS,
    WM_DELETE_WINDOW,
);

// Keysyms we care about.
pub const XK_TAB: u32 = 0xff09;
pub const XK_ISO_LEFT_TAB: u32 = 0xfe20;
pub const XK_ESCAPE: u32 = 0xff1b;
pub const XK_RETURN: u32 = 0xff0d;
pub const XK_KP_ENTER: u32 = 0xff8d;
pub const XK_LEFT: u32 = 0xff51;
pub const XK_UP: u32 = 0xff52;
pub const XK_RIGHT: u32 = 0xff53;
pub const XK_DOWN: u32 = 0xff54;
pub const XK_ALT_L: u32 = 0xffe9;
pub const XK_ALT_R: u32 = 0xffea;
pub const XK_META_L: u32 = 0xffe7;
pub const XK_META_R: u32 = 0xffe8;
pub const XK_HOME: u32 = 0xff50;
pub const XK_PAGE_UP: u32 = 0xff55;
pub const XK_PAGE_DOWN: u32 = 0xff56;
pub const XK_END: u32 = 0xff57;
pub const XK_Q: u32 = 0x71;
pub const XK_E: u32 = 0x65;
pub const XK_P: u32 = 0x70;

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    pub depth: u8,
    pub visual: Visualid,
    pub width: u16,
    pub height: u16,
    pub atoms: Atoms,
    /// Keysym (lowercase, first column) for each keycode.
    keysyms: HashMap<u8, u32>,
    pub tab_code: u8,
    pub alt_codes: Vec<u8>,
    /// The modifier bit that Alt sits on (usually Mod1).
    pub alt_mask: u16,
    pub num_lock_mask: u16,
    /// Last X server timestamp we saw (for focus requests).
    pub time: u32,
}

impl X {
    pub fn connect() -> Res<X> {
        let (conn, screen) = x11rb::connect(None)?;
        let s = &conn.setup().roots[screen];
        let (root, depth, visual, width, height) = (s.root, s.root_depth, s.root_visual, s.width_in_pixels, s.height_in_pixels);
        let atoms = Atoms::new(&conn)?;
        let mut x = X {
            conn,
            root,
            depth,
            visual,
            width,
            height,
            atoms,
            keysyms: HashMap::new(),
            tab_code: 0,
            alt_codes: Vec::new(),
            alt_mask: u16::from(ModMask::M1),
            num_lock_mask: u16::from(ModMask::M2),
            time: 0,
        };
        x.load_keymap()?;
        Ok(x)
    }

    /// True if the server stores pixels as 32-bit little-endian BGRX, which is what we draw.
    pub fn pixel_format_ok(&self) -> bool {
        let setup = self.conn.setup();
        let bpp = setup.pixmap_formats.iter().find(|f| f.depth == self.depth).map(|f| f.bits_per_pixel);
        let le = setup.image_byte_order == ImageOrder::LSB_FIRST;
        let visual_ok = setup.roots.iter().flat_map(|s| &s.allowed_depths).flat_map(|d| &d.visuals).any(|v| {
            v.visual_id == self.visual && v.red_mask == 0xff0000 && v.green_mask == 0xff00 && v.blue_mask == 0xff
        });
        bpp == Some(32) && le && visual_ok && (self.depth == 24 || self.depth == 32)
    }

    pub fn load_keymap(&mut self) -> Res<()> {
        let setup = self.conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let map = self.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let per = map.keysyms_per_keycode as usize;
        self.keysyms.clear();
        for (i, chunk) in map.keysyms.chunks(per.max(1)).enumerate() {
            let code = min as usize + i;
            if let Some(&sym) = chunk.first() {
                if sym != 0 {
                    // Letters: store lowercase.
                    let sym = if (0x41..=0x5a).contains(&sym) { sym + 0x20 } else { sym };
                    self.keysyms.insert(code as u8, sym);
                }
            }
        }
        self.tab_code = self.keysyms.iter().find(|(_, &s)| s == XK_TAB).map(|(&c, _)| c).unwrap_or(23);
        self.alt_codes = self.keysyms.iter().filter(|(_, &s)| matches!(s, XK_ALT_L | XK_ALT_R | XK_META_L | XK_META_R)).map(|(&c, _)| c).collect();

        // Which ModN bits hold Alt and Num Lock.
        let mm = self.conn.get_modifier_mapping()?.reply()?;
        let per = mm.keycodes_per_modifier() as usize;
        for (bit, codes) in mm.keycodes.chunks(per.max(1)).enumerate() {
            for &c in codes {
                match self.keysyms.get(&c) {
                    Some(&XK_ALT_L) | Some(&XK_ALT_R) if bit >= 3 => self.alt_mask = 1 << bit,
                    Some(&0xff7f) if bit >= 3 => self.num_lock_mask = 1 << bit, // Num_Lock
                    _ => {}
                }
            }
        }
        Ok(())
    }

    pub fn keysym(&self, code: u8) -> u32 {
        self.keysyms.get(&code).copied().unwrap_or(0)
    }

    /// Is any Alt key down right now?
    pub fn alt_down(&self) -> bool {
        let Ok(Ok(keys)) = self.conn.query_keymap().map(|c| c.reply()) else { return false };
        self.alt_codes.iter().any(|&c| keys.keys[(c / 8) as usize] & (1 << (c % 8)) != 0)
    }

    // ---------- properties ----------

    fn prop32(&self, win: Window, atom: Atom) -> Vec<u32> {
        self.conn
            .get_property(false, win, atom, AtomEnum::ANY, 0, 1 << 20)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    fn prop_bytes(&self, win: Window, atom: Atom) -> Vec<u8> {
        self.conn
            .get_property(false, win, atom, AtomEnum::ANY, 0, 1 << 16)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.value)
            .unwrap_or_default()
    }

    pub fn active_window(&self) -> Option<Window> {
        self.prop32(self.root, self.atoms._NET_ACTIVE_WINDOW).first().copied().filter(|&w| w != 0)
    }

    pub fn stacking(&self) -> Vec<Window> {
        let s = self.prop32(self.root, self.atoms._NET_CLIENT_LIST_STACKING);
        if s.is_empty() { self.prop32(self.root, self.atoms._NET_CLIENT_LIST) } else { s }
    }

    /// Is an EWMH window manager running? Without one there's no window list to show.
    pub fn has_ewmh(&self) -> bool {
        !self.prop32(self.root, self.atoms._NET_SUPPORTING_WM_CHECK).is_empty()
    }

    /// Xft.dpi from the X resources, as a scale factor (1.0 = 96 DPI).
    pub fn dpi_scale(&self) -> f32 {
        let res = String::from_utf8_lossy(&self.prop_bytes(self.root, self.atoms.RESOURCE_MANAGER)).into_owned();
        for line in res.lines() {
            if let Some(v) = line.strip_prefix("Xft.dpi:") {
                if let Ok(dpi) = v.trim().parse::<f32>() {
                    return (dpi / 96.0).clamp(0.5, 4.0);
                }
            }
        }
        std::env::var("GDK_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0).clamp(0.5, 4.0)
    }

    // ---------- monitors ----------

    /// Monitors, numbered left to right.
    pub fn monitors(&self) -> Vec<Rect> {
        let mut v: Vec<Rect> = self
            .conn
            .randr_get_monitors(self.root, true)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.monitors.iter().map(|m| Rect::new(m.x as i32, m.y as i32, m.width as i32, m.height as i32)).collect())
            .unwrap_or_default();
        v.retain(|r| r.w > 0 && r.h > 0);
        if v.is_empty() {
            v.push(Rect::new(0, 0, self.width as i32, self.height as i32));
        }
        v.sort_by_key(|r| (r.x, r.y));
        v
    }

    /// Fastest refresh rate of any active output, in Hz (60 if unknown).
    pub fn refresh_rate(&self) -> f32 {
        let Ok(Ok(res)) = self.conn.randr_get_screen_resources_current(self.root).map(|c| c.reply()) else { return 60.0 };
        let mut best = 0.0f32;
        for &crtc in &res.crtcs {
            let Ok(Ok(info)) = self.conn.randr_get_crtc_info(crtc, res.config_timestamp).map(|c| c.reply()) else { continue };
            if info.mode == 0 {
                continue;
            }
            if let Some(m) = res.modes.iter().find(|m| m.id == info.mode) {
                let total = m.htotal as f32 * m.vtotal as f32;
                if total > 0.0 {
                    best = best.max(m.dot_clock as f32 / total);
                }
            }
        }
        if best >= 20.0 { best.min(360.0) } else { 60.0 }
    }

    pub fn pointer(&self) -> (i32, i32) {
        self.conn
            .query_pointer(self.root)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| (r.root_x as i32, r.root_y as i32))
            .unwrap_or((0, 0))
    }

    pub fn warp(&self, x: i32, y: i32) {
        let _ = self.conn.warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, x as i16, y as i16);
    }

    // ---------- desktops ----------

    /// Desktops in order, and the current one. Ids are index + 1 (0 = unknown).
    pub fn desktops(&self) -> (Vec<Desktop>, DesktopId) {
        let count = self.prop32(self.root, self.atoms._NET_NUMBER_OF_DESKTOPS).first().copied().unwrap_or(0) as usize;
        let current = self.prop32(self.root, self.atoms._NET_CURRENT_DESKTOP).first().map(|&c| c as DesktopId + 1).unwrap_or(0);
        let names_raw = self.prop_bytes(self.root, self.atoms._NET_DESKTOP_NAMES);
        let names: Vec<String> = names_raw.split(|&b| b == 0).map(|s| String::from_utf8_lossy(s).trim().to_string()).collect();
        let list = (0..count.min(64))
            .map(|i| Desktop {
                id: i as DesktopId + 1,
                name: names.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("Desk {}", i + 1)),
            })
            .collect();
        (list, current)
    }

    fn client_message(&self, win: Window, atom: Atom, data: [u32; 5]) {
        let ev = ClientMessageEvent::new(32, win, atom, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let _ = self.conn.send_event(false, self.root, mask, ev);
    }

    pub fn switch_desktop(&self, index: usize) {
        self.client_message(self.root, self.atoms._NET_CURRENT_DESKTOP, [index as u32, self.time, 0, 0, 0]);
    }

    /// Ask the window manager to focus a window (raising, un-minimising and switching desktops as needed).
    pub fn activate(&self, win: Window) {
        // Source indication 2 = "pager": a direct user request, so focus-stealing prevention allows it.
        self.client_message(win, self.atoms._NET_ACTIVE_WINDOW, [2, self.time, 0, 0, 0]);
        let _ = self.conn.flush();
    }
}

// ---------- the window list ----------

#[derive(Default)]
pub struct WindowList {
    /// Most recently focused first, maintained from _NET_ACTIVE_WINDOW changes.
    pub mru: Vec<Window>,
    icons: HashMap<Window, Option<Icon>>,
    exe_icons: HashMap<String, Icon>,
    apps: super::apps::AppIndex,
}

struct Raw {
    win: Window,
    title: String,
    class: (String, String),
    pid: Option<u32>,
    desktop: Option<u32>,
    types: Vec<Atom>,
    states: Vec<Atom>,
    transient: bool,
}

impl WindowList {
    pub fn note_active(&mut self, w: Window) {
        self.mru.retain(|&x| x != w);
        self.mru.insert(0, w);
        self.mru.truncate(256);
    }

    pub fn seed(&mut self, x: &X) {
        let mut stack = x.stacking();
        stack.reverse(); // top first
        self.mru = stack;
        if let Some(a) = x.active_window() {
            self.note_active(a);
        }
    }

    pub fn icon_for_exe(&mut self, exe: &str) -> Option<Icon> {
        if let Some(i) = self.exe_icons.get(exe) {
            return Some(i.clone());
        }
        let icon = self.apps.icon_for_exe(exe).map(Rc::new)?;
        self.exe_icons.insert(exe.to_string(), icon.clone());
        Some(icon)
    }

    /// App windows, most recently used first, from every desktop. Requests are pipelined so a
    /// long list costs one round trip, not dozens.
    pub fn windows(&mut self, x: &X, exclude: &[Window], current: DesktopId, monitors: &[Rect]) -> Vec<WheelItem> {
        let a = &x.atoms;
        let mut clients = x.prop32(x.root, a._NET_CLIENT_LIST);
        clients.retain(|w| !exclude.contains(w));
        let my_pid = std::process::id();

        type C<'a> = Option<x11rb::cookie::Cookie<'a, RustConnection, GetPropertyReply>>;
        let get = |w: Window, atom: Atom, len: u32| -> C<'_> { x.conn.get_property(false, w, atom, AtomEnum::ANY, 0, len).ok() };
        let cookies: Vec<_> = clients
            .iter()
            .map(|&w| {
                (
                    w,
                    get(w, a._NET_WM_NAME, 1024),
                    get(w, u32::from(AtomEnum::WM_NAME), 1024),
                    get(w, u32::from(AtomEnum::WM_CLASS), 256),
                    get(w, a._NET_WM_PID, 1),
                    get(w, a._NET_WM_DESKTOP, 1),
                    get(w, a._NET_WM_WINDOW_TYPE, 32),
                    get(w, a._NET_WM_STATE, 32),
                    get(w, u32::from(AtomEnum::WM_TRANSIENT_FOR), 1),
                    x.conn.translate_coordinates(w, x.root, 0, 0).ok(),
                    x.conn.get_geometry(w).ok(),
                )
            })
            .collect();

        let bytes = |c: C| c.and_then(|c| c.reply().ok()).map(|r| r.value).unwrap_or_default();
        let words = |c: C| c.and_then(|c| c.reply().ok()).and_then(|r| r.value32().map(|v| v.collect::<Vec<u32>>())).unwrap_or_default();

        let mut raws: Vec<(Raw, Option<(i32, i32)>)> = Vec::new();
        for (w, name, wm_name, class, pid, desk, types, states, transient, pos, geo) in cookies {
            let mut title = String::from_utf8_lossy(&bytes(name)).into_owned();
            if title.is_empty() {
                title = String::from_utf8_lossy(&bytes(wm_name)).into_owned();
            }
            let class_raw = bytes(class);
            let mut parts = class_raw.split(|&b| b == 0).map(|s| String::from_utf8_lossy(s).into_owned());
            let class = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            let center = match (pos.and_then(|c| c.reply().ok()), geo.and_then(|c| c.reply().ok())) {
                (Some(p), Some(g)) => Some((p.dst_x as i32 + g.width as i32 / 2, p.dst_y as i32 + g.height as i32 / 2)),
                _ => None,
            };
            raws.push((
                Raw {
                    win: w,
                    title,
                    class,
                    pid: words(pid).first().copied(),
                    desktop: words(desk).first().copied(),
                    types: words(types),
                    states: words(states),
                    transient: !words(transient).is_empty(),
                },
                center,
            ));
        }

        let mut items = Vec::new();
        for (r, center) in raws {
            // Same idea as Windows' Alt+Tab rules: normal app windows only.
            if r.states.contains(&a._NET_WM_STATE_SKIP_TASKBAR) {
                continue;
            }
            let normal = r.types.is_empty() || r.types.contains(&a._NET_WM_WINDOW_TYPE_NORMAL);
            let dialog = r.types.contains(&a._NET_WM_WINDOW_TYPE_DIALOG);
            if !(normal || dialog && !r.transient) {
                continue;
            }
            if r.pid == Some(my_pid) {
                continue;
            }
            let desktop = match r.desktop {
                Some(0xFFFF_FFFF) | None => current, // sticky: on every desktop
                Some(d) => d as DesktopId + 1,
            };
            let exe = r.pid.and_then(|p| std::fs::read_link(format!("/proc/{p}/exe")).ok()).map(|p| p.to_string_lossy().into_owned());
            let name = self.apps.name(&r.class.0, &r.class.1, exe.as_deref()).unwrap_or_else(|| pretty_class(&r.class.1, &r.title));
            let icon = self.window_icon(x, r.win, &r.class, exe.as_deref());
            if let (Some(e), Some(i)) = (&exe, &icon) {
                self.exe_icons.entry(e.clone()).or_insert_with(|| i.clone());
            }
            let screen = if monitors.len() > 1 {
                center.and_then(|(cx, cy)| monitors.iter().position(|m| m.contains(cx, cy))).map(|i| i + 1).unwrap_or(0)
            } else {
                0
            };
            items.push(WheelItem { win: r.win as u64, exe, name, subtitle: r.title, icon, desktop, screen });
        }

        // Most recently used first; windows we haven't seen focused keep stacking order after them.
        let stack = x.stacking();
        let rank = |w: Window| -> (usize, usize) {
            match self.mru.iter().position(|&m| m == w) {
                Some(i) => (0, i),
                None => (1, stack.len() - stack.iter().position(|&s| s == w).unwrap_or(0)),
            }
        };
        items.sort_by_key(|i| rank(i.win as Window));
        let alive: Vec<Window> = items.iter().map(|i| i.win as Window).collect();
        self.icons.retain(|w, _| alive.contains(w));
        items
    }

    fn window_icon(&mut self, x: &X, win: Window, class: &(String, String), exe: Option<&str>) -> Option<Icon> {
        if let Some(i) = self.icons.get(&win) {
            return i.clone();
        }
        let icon = net_wm_icon(x, win)
            .or_else(|| self.apps.icon_for_class(&class.0, &class.1, exe))
            .map(Rc::new);
        self.icons.insert(win, icon.clone());
        icon
    }
}

/// The _NET_WM_ICON image closest to 48px (preferring bigger).
fn net_wm_icon(x: &X, win: Window) -> Option<tiny_skia::Pixmap> {
    let r = x.conn.get_property(false, win, x.atoms._NET_WM_ICON, AtomEnum::CARDINAL, 0, 1 << 22).ok()?.reply().ok()?;
    let data: Vec<u32> = r.value32()?.collect();
    let mut best: Option<(usize, u32, u32)> = None;
    let mut i = 0;
    while i + 2 <= data.len() {
        let (w, h) = (data[i], data[i + 1]);
        let n = (w as usize).saturating_mul(h as usize);
        if w == 0 || h == 0 || i + 2 + n > data.len() {
            break;
        }
        let score = |s: u32| if s >= 48 { s - 48 } else { (48 - s) * 4 };
        if best.map(|(_, bw, _)| score(w) < score(bw)).unwrap_or(true) {
            best = Some((i + 2, w, h));
        }
        i += 2 + n;
    }
    let (start, w, h) = best?;
    pixmap_from_argb(w, h, data[start..start + (w * h) as usize].iter().copied())
}

/// "gnome-terminal-server" -> "Gnome-terminal-server"; falls back to the title.
fn pretty_class(class: &str, title: &str) -> String {
    let mut c = class.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => title.to_string(),
    }
}
