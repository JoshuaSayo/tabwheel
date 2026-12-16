//! What the wheel shows and what the keys do, independent of the platform:
//! tabs (one per virtual desktop, plus PINNED), the starting selection, pinning.

use crate::settings::{Highlight, PinnedApp, Settings};
use crate::sounds::{self, Sound};
use crate::wheel::{DesktopId, Icon, Motion, Wheel, WheelItem};

const FLICK_RADIUS: f32 = 140.0; // DIPs: the hidden cursor is kept inside this circle
const DEAD_ZONE: f32 = 26.0; // DIPs: smaller movements don't change the selection

/// (flick radius, dead zone) in DIPs for a mouse sensitivity (1 = normal, 2 = twice as sensitive).
pub fn flick(sensitivity: f32) -> (f32, f32) {
    let s = sensitivity.clamp(0.25, 4.0);
    (FLICK_RADIUS / s, DEAD_ZONE / s)
}
const PINNED_HINT: &str = "No pinned apps yet.\nPress P on an app to pin it.";

/// What the Windows keyboard hook asks the UI thread to do. (Linux handles keys directly.)
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    OpenReverse,
    Next,
    Prev,
    Commit,
    Cancel,
    TabPrev,
    TabNext,
    TogglePin,
    PagePrev,
    PageNext,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Command {
    pub fn to_u32(self) -> u32 {
        self as u32
    }
    pub fn from_u32(v: u32) -> Option<Command> {
        use Command::*;
        [Open, OpenReverse, Next, Prev, Commit, Cancel, TabPrev, TabNext, TogglePin, PagePrev, PageNext].get(v as usize).copied()
    }
}

#[derive(Clone, Debug)]
pub struct Desktop {
    pub id: DesktopId,
    pub name: String,
}

struct TabDef {
    name: String,
    desktop: Option<DesktopId>, // None = every window
    pinned: bool,
}

/// Looks up an app icon by executable path (for pinned apps that aren't running).
pub trait IconSource {
    fn icon_for_exe(&mut self, exe: &str) -> Option<Icon>;
}

pub struct Session {
    pub wheel: Wheel,
    pub settings: Settings,
    all: Vec<WheelItem>,
    desktops: Vec<Desktop>,
    current: DesktopId,
    tabs: Vec<TabDef>,
    tab: usize,
    home_tab: usize,
}

/// Size, colour and motion from the settings.
pub fn apply_look(wheel: &mut Wheel, settings: &Settings) {
    wheel.radius = settings.radius();
    wheel.accent = settings.accent_rgb();
    wheel.motion = Motion {
        animation: settings.animation,
        speed: settings.animation_speed(),
        slide: settings.highlight == Highlight::Slide,
    };
}

pub fn same_exe(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

impl Session {
    pub fn new(settings: Settings) -> Session {
        let wheel = Wheel::new(settings.radius(), settings.accent_rgb());
        let mut s = Session { wheel, settings, all: Vec::new(), desktops: Vec::new(), current: 0, tabs: Vec::new(), tab: 0, home_tab: 0 };
        s.apply_settings();
        s
    }

    /// Push the look and motion settings into the wheel (after the settings window changes them).
    pub fn apply_settings(&mut self) {
        apply_look(&mut self.wheel, &self.settings);
    }

    /// (flick radius, dead zone) for the current mouse sensitivity.
    pub fn flick(&self) -> (f32, f32) {
        flick(self.settings.sensitivity())
    }

    /// Take a fresh snapshot of desktops and windows. `desktops` is in the order the system shows
    /// them; pass an empty list (or one desktop) when virtual desktops aren't in use.
    pub fn load(&mut self, desktops: Vec<Desktop>, current: DesktopId, windows: Vec<WheelItem>) {
        self.desktops = if desktops.len() > 1 && desktops.iter().any(|d| d.id == current) { desktops } else { Vec::new() };
        self.current = current;
        self.all = windows;
        self.tabs.clear();
        if self.desktops.len() > 1 {
            for d in &self.desktops {
                self.tabs.push(TabDef { name: d.name.clone(), desktop: Some(d.id), pinned: false });
            }
            self.home_tab = self.desktops.iter().position(|d| d.id == current).unwrap_or(0);
        } else {
            self.tabs.push(TabDef { name: "Apps".into(), desktop: None, pinned: false });
            self.home_tab = 0;
        }
        self.tabs.push(TabDef { name: "Pinned".into(), desktop: None, pinned: true });
        self.wheel.tab_names = self.tabs.iter().map(|t| t.name.clone()).collect();
    }

    fn items_for(&self, tab: usize, icons: &mut dyn IconSource) -> Vec<WheelItem> {
        let t = &self.tabs[tab];
        if t.pinned {
            return self.build_pinned(icons);
        }
        match t.desktop {
            None => self.all.clone(),
            Some(id) => self.all.iter().filter(|w| w.desktop == id).cloned().collect(),
        }
    }

    /// Only an explicit commit can switch windows, including during a quick tap.
    pub fn selection_for(&self, cmd: Command) -> Option<WheelItem> {
        match cmd {
            Command::Commit => self.wheel.selected_item().cloned(),
            _ => None,
        }
    }

    /// Fill the wheel for a fresh open on the desktop you're on.
    pub fn begin(&mut self, reverse: bool, multi_screen: bool, icons: &mut dyn IconSource) {
        let home = self.items_for(self.home_tab, icons);
        let sel = start_index(home.len(), reverse);
        self.tab = self.home_tab;
        self.apply_tab();
        self.wheel.show_screen_badges = multi_screen;
        self.wheel.reset(home, sel as i32);
    }

    fn apply_tab(&mut self) {
        let t = &self.tabs[self.tab];
        self.wheel.tab = self.tab;
        self.wheel.empty_text = if t.pinned {
            PINNED_HINT.into()
        } else if t.desktop.is_some() {
            "No windows on this desktop".into()
        } else {
            "No open windows".into()
        };
    }

    pub fn switch_tab(&mut self, dir: i32, icons: &mut dyn IconSource) {
        let n = self.tabs.len() as i32;
        if n == 0 {
            return;
        }
        self.tab = (((self.tab as i32 + dir) % n + n) % n) as usize;
        let items = self.items_for(self.tab, icons);
        // On your own desktop, start on the previous window (the first one is where you are now).
        let sel = if self.tab == self.home_tab && items.len() > 1 { 1 } else { 0 };
        self.apply_tab();
        self.wheel.set_items(items, sel);
        sounds::play(Sound::Tick);
    }

    fn build_pinned(&self, icons: &mut dyn IconSource) -> Vec<WheelItem> {
        self.settings
            .pinned
            .iter()
            .map(|p| {
                // Prefer a window on the desktop you're on.
                let win = self
                    .all
                    .iter()
                    .filter(|w| w.exe.as_deref().is_some_and(|e| same_exe(e, &p.path)))
                    .min_by_key(|w| if w.desktop == self.current { 0 } else { 1 });
                WheelItem {
                    win: win.map(|w| w.win).unwrap_or(0),
                    exe: Some(p.path.clone()),
                    name: p.name.clone(),
                    subtitle: win.map(|w| w.subtitle.clone()).unwrap_or_else(|| "Not running · release to launch".into()),
                    icon: win.and_then(|w| w.icon.clone()).or_else(|| icons.icon_for_exe(&p.path)),
                    desktop: win.map(|w| w.desktop).unwrap_or(self.current),
                    screen: win.map(|w| w.screen).unwrap_or(0),
                }
            })
            .collect()
    }

    pub fn toggle_pin(&mut self, icons: &mut dyn IconSource) {
        let Some(item) = self.wheel.selected_item().cloned() else { return };
        let Some(exe) = item.exe.clone() else {
            self.wheel.show_toast("Can't pin this one");
            return;
        };
        if let Some(i) = self.settings.pinned.iter().position(|p| same_exe(&p.path, &exe)) {
            self.settings.pinned.remove(i);
            self.wheel.show_toast(format!("Unpinned {}", item.name));
        } else {
            self.settings.pinned.push(PinnedApp { path: exe, name: item.name.clone() });
            self.wheel.show_toast(format!("Pinned {}", item.name));
        }
        self.settings.save();
        sounds::play(Sound::Tick);

        if self.tabs[self.tab].pinned {
            let sel = (self.wheel.selected - 1).max(0);
            let items = self.build_pinned(icons);
            self.wheel.set_items(items, sel);
        }
    }

    /// Desktop indexes (from, to) if equipping `item` means moving to another virtual desktop.
    pub fn desktop_move(&self, item: &WheelItem) -> Option<(usize, usize)> {
        let from = self.desktops.iter().position(|d| d.id == self.current)?;
        let to = self.desktops.iter().position(|d| d.id == item.desktop)?;
        (from != to).then_some((from, to))
    }
}

/// Start on the previous window (index 1), or the last one when Shift is held.
fn start_index(len: usize, reverse: bool) -> usize {
    if len > 1 {
        if reverse { len - 1 } else { 1 }
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoIcons;
    impl IconSource for NoIcons {
        fn icon_for_exe(&mut self, _: &str) -> Option<Icon> {
            None
        }
    }

    fn win(id: u64, exe: &str, desk: DesktopId) -> WheelItem {
        WheelItem { win: id, exe: Some(exe.into()), name: exe.into(), subtitle: format!("{exe} window"), icon: None, desktop: desk, screen: 1 }
    }

    #[test]
    fn tabs_follow_desktops() {
        sounds::set_enabled(false);
        let mut s = Session::new(Settings::default());
        let desks = vec![Desktop { id: 10, name: "Work".into() }, Desktop { id: 20, name: "Play".into() }];
        s.load(desks, 20, vec![win(1, "a", 20), win(2, "b", 10), win(3, "c", 20)]);
        assert_eq!(s.wheel.tab_names, vec!["Work", "Play", "Pinned"]);
        s.begin(false, false, &mut NoIcons);
        assert_eq!(s.wheel.tab, 1);
        assert_eq!(s.wheel.items.len(), 2);
        assert_eq!(s.wheel.selected_item().unwrap().win, 3);
        s.switch_tab(-1, &mut NoIcons);
        assert_eq!(s.wheel.items[0].win, 2);
        let target = s.wheel.selected_item().unwrap().clone();
        assert_eq!(s.desktop_move(&target), Some((1, 0)));
    }

    #[test]
    fn single_desktop_and_quick_pick() {
        let mut s = Session::new(Settings::default());
        s.load(vec![], 0, vec![win(1, "a", 0), win(2, "b", 0), win(3, "c", 0)]);
        assert_eq!(s.wheel.tab_names, vec!["Apps", "Pinned"]);
        s.begin(false, false, &mut NoIcons);
        assert!(s.selection_for(Command::Cancel).is_none());
        assert_eq!(s.selection_for(Command::Commit).unwrap().win, 2);
        s.wheel.step(1);
        assert_eq!(s.selection_for(Command::Commit).unwrap().win, 3);
        s.begin(true, false, &mut NoIcons);
        assert_eq!(s.selection_for(Command::Commit).unwrap().win, 3);
        s.switch_tab(1, &mut NoIcons);
        assert!(s.selection_for(Command::Commit).is_none());
    }
}
