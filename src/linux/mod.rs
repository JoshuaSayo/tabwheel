//! Linux desktop version (X11).
//!
//! Alt+Tab is taken with a passive key grab on the root window; while the wheel is open the whole
//! keyboard and pointer are grabbed. Windows come from the EWMH properties every mainstream window
//! manager publishes. Wayland sessions are refused with an explanation: Wayland doesn't let a
//! normal app grab global keys, capture the screen or list other apps' windows.

mod apps;
pub mod audio;
mod overlay;
mod tray;
mod x11;

use crate::gfx::Rect;
use crate::session::{IconSource, Session, DEAD_ZONE, FLICK_RADIUS};
use crate::settings::{self, Settings};
use crate::sounds::{self, Sound};
use crate::text::Fonts;
use crate::wheel::{Icon, WheelItem};
use overlay::Overlay;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::process::{Command as Process, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use tray::TrayCmd;
use x11::*;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::xproto::*;
use x11rb::protocol::{ErrorKind, Event};

const HELP: &str = "TabWheel: Alt+Tab, but it's a weapon wheel.

Usage: tabwheel [--quit | --version | --help]

  (no option)  start TabWheel (it stays running, with a tray icon if your desktop shows them)
  --quit       stop a running TabWheel
  --version    print the version

Hold Alt and press Tab to open the wheel. Settings: ~/.config/tabwheel/settings.json
More: https://github.com/JoshuaSayo/tabwheel#linux";

const NOT_X11: &str = "TabWheel needs an X11 session. Wayland doesn't let apps take over Alt+Tab, capture the screen or list other apps' windows. \
At the login screen, pick the \"Xorg\" or \"X11\" session (for example \"GNOME on Xorg\" or \"Plasma (X11)\"), then start TabWheel again.";

const ALT_TAB_TAKEN: &str = "Alt+Tab is still taken by your desktop's own switcher. Turn that shortcut off in your keyboard settings, \
then tick \"Replace Alt+Tab\" in the TabWheel tray menu (or start TabWheel again). Help: github.com/JoshuaSayo/tabwheel#linux";

fn socket_name() -> String {
    format!("tabwheel-{}", unsafe { libc::getuid() })
}

fn notify(title: &str, body: &str) {
    eprintln!("tabwheel: {title}. {body}");
    let _ = Process::new("notify-send").args(["-a", "TabWheel", title, body]).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Start a program detached from us (its own session, no inherited stdio).
fn spawn_detached(cmd: &str, args: &[&str]) {
    let mut p = Process::new(cmd);
    p.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        p.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if let Err(e) = p.spawn() {
        settings::log_error(&format!("could not start {cmd}: {e}"));
    }
}

pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--version" | "-V") => {
            println!("tabwheel {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return;
        }
        Some("--quit") => {
            let ok = SocketAddr::from_abstract_name(socket_name())
                .and_then(|a| UnixStream::connect_addr(&a))
                .and_then(|mut s| s.write_all(b"quit\n"))
                .is_ok();
            if !ok {
                eprintln!("TabWheel isn't running.");
                std::process::exit(1);
            }
            return;
        }
        Some(other) => {
            eprintln!("Unknown option {other}\n\n{HELP}");
            std::process::exit(2);
        }
        None => {}
    }

    let wayland = std::env::var("XDG_SESSION_TYPE").map(|v| v.eq_ignore_ascii_case("wayland")).unwrap_or(false);
    if wayland && std::env::var("TABWHEEL_ALLOW_XWAYLAND").as_deref() != Ok("1") {
        notify("TabWheel can't run on Wayland", NOT_X11);
        std::process::exit(1);
    }

    // One copy at a time. The socket also lets `tabwheel --quit` reach us.
    let listener = match SocketAddr::from_abstract_name(socket_name()).and_then(|a| UnixListener::bind_addr(&a)) {
        Ok(l) => l,
        Err(_) => {
            eprintln!("TabWheel is already running. (tabwheel --quit stops it.)");
            return;
        }
    };
    let _ = listener.set_nonblocking(true);

    let x = match X::connect() {
        Ok(x) => x,
        Err(e) => {
            notify("TabWheel couldn't start", &format!("Couldn't connect to the X server ({e}). TabWheel needs an X11 desktop session."));
            std::process::exit(1);
        }
    };
    if !x.pixel_format_ok() {
        notify("TabWheel couldn't start", "This X server uses a pixel format TabWheel doesn't support (it needs 24-bit TrueColor).");
        std::process::exit(1);
    }
    if !x.has_ewmh() {
        settings::log_error("no EWMH window manager detected; the window list may be empty");
    }

    let settings = Settings::load();
    sounds::set_enabled(settings.sounds);

    let (tx, rx) = mpsc::channel::<TrayCmd>();
    let (wake_rd, wake_wr) = UnixStream::pair().expect("socketpair");
    let _ = wake_rd.set_nonblocking(true);
    let tray = tray::spawn(true, settings.sounds, apps::autostart_enabled(), tx, wake_wr);

    let mut app = match App::new(x, settings) {
        Ok(a) => a,
        Err(e) => {
            notify("TabWheel couldn't start", &e.to_string());
            std::process::exit(1);
        }
    };
    app.tray = tray;
    match app.grab_alt_tab() {
        Ok(()) => notify("TabWheel is running", "Hold Alt and press Tab to open the wheel."),
        Err(msg) => {
            app.set_tray_enabled(false);
            notify("TabWheel is running, but can't use Alt+Tab yet", &msg);
        }
    }
    app.run(listener, wake_rd, rx);
}

struct Icons<'a>(&'a mut WindowList);

impl IconSource for Icons<'_> {
    fn icon_for_exe(&mut self, exe: &str) -> Option<Icon> {
        self.0.icon_for_exe(exe)
    }
}

struct App {
    x: X,
    session: Session,
    fonts: Fonts,
    list: WindowList,
    overlays: Vec<Overlay>,
    shown: usize,
    open: bool,
    quit: bool,
    enabled: bool,
    saved_cursor: (i32, i32),
    wheel_screen: Rect,
    dpi: f32,
    last_frame: Option<Instant>,
    canvas: Option<Pixmap>,
    blank_cursor: Cursor,
    use_shm: bool,
    frame_interval: Duration,
    tray: Option<ksni::blocking::Handle<tray::Tray>>,
}

impl App {
    fn new(x: X, settings: Settings) -> Res<App> {
        // Watch focus changes on the root window to keep the most-recently-used order.
        x.conn.change_window_attributes(x.root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;

        // An invisible cursor for while the wheel is up.
        let pix = x.conn.generate_id()?;
        x.conn.create_pixmap(1, pix, x.root, 1, 1)?;
        let blank_cursor = x.conn.generate_id()?;
        x.conn.create_cursor(blank_cursor, pix, pix, 0, 0, 0, 0, 0, 0, 0, 0)?;
        x.conn.free_pixmap(pix)?;

        let mut list = WindowList::default();
        list.seed(&x);
        let use_shm = overlay::shm_available(&x);
        let frame_interval = Duration::from_secs_f32(1.0 / x.refresh_rate());
        let overlays = x.monitors().iter().map(|_| Overlay::new(&x)).collect::<Res<Vec<_>>>()?;
        x.conn.flush()?;
        Ok(App {
            x,
            session: Session::new(settings),
            fonts: Fonts::load(),
            list,
            overlays,
            shown: 0,
            open: false,
            quit: false,
            enabled: true,
            saved_cursor: (0, 0),
            wheel_screen: Rect::default(),
            dpi: 1.0,
            last_frame: None,
            canvas: None,
            blank_cursor,
            use_shm,
            frame_interval,
            tray: None,
        })
    }

    fn set_tray_enabled(&mut self, on: bool) {
        self.enabled = on;
        if let Some(t) = &self.tray {
            t.update(|t| t.enabled = on);
        }
    }

    /// Every modifier combination we grab Tab with: Alt (+Shift), ignoring Caps Lock and Num Lock.
    fn grab_combos(&self) -> Vec<u16> {
        let alt = self.x.alt_mask;
        let lock = u16::from(ModMask::LOCK);
        let num = self.x.num_lock_mask;
        let shift = u16::from(ModMask::SHIFT);
        let mut v = Vec::new();
        for extra in [0, shift] {
            for l in [0, lock, num, lock | num] {
                v.push(alt | extra | l);
            }
        }
        v
    }

    fn grab_alt_tab(&mut self) -> Result<(), String> {
        let code = self.x.tab_code;
        let cookies: Vec<_> = self
            .grab_combos()
            .into_iter()
            .filter_map(|m| self.x.conn.grab_key(false, self.x.root, ModMask::from(m), code, GrabMode::ASYNC, GrabMode::ASYNC).ok())
            .collect();
        let mut taken = false;
        for c in cookies {
            if let Err(ReplyError::X11Error(e)) = c.check() {
                taken |= e.error_kind == ErrorKind::Access;
            }
        }
        if taken {
            self.ungrab_alt_tab();
            return Err(ALT_TAB_TAKEN.into());
        }
        Ok(())
    }

    fn ungrab_alt_tab(&mut self) {
        let code = self.x.tab_code;
        for m in self.grab_combos() {
            let _ = self.x.conn.ungrab_key(code, self.x.root, ModMask::from(m));
        }
        let _ = self.x.conn.flush();
    }

    fn run(&mut self, listener: UnixListener, mut wake: UnixStream, rx: mpsc::Receiver<TrayCmd>) {
        let xfd = self.x.conn.stream().as_raw_fd();
        let mut next_frame = Instant::now();
        while !self.quit {
            loop {
                match self.x.conn.poll_for_event() {
                    Ok(Some(ev)) => {
                        settings::guard("an X event", || self.on_event(ev));
                    }
                    Ok(None) => break,
                    Err(e) => {
                        settings::log_error(&format!("lost the X connection: {e}"));
                        return;
                    }
                }
            }
            while let Ok(c) = rx.try_recv() {
                self.on_tray(c);
            }
            let mut buf = [0u8; 64];
            while matches!(wake.read(&mut buf), Ok(n) if n > 0) {}
            if let Ok((mut s, _)) = listener.accept() {
                let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
                let mut msg = String::new();
                let _ = s.read_to_string(&mut msg);
                if msg.trim() == "quit" {
                    self.quit = true;
                }
            }
            if self.quit {
                break;
            }

            let now = Instant::now();
            if self.open && now >= next_frame {
                settings::guard("a frame", || self.frame());
                next_frame = (next_frame + self.frame_interval).max(now);
            }
            let _ = self.x.conn.flush();

            let timeout = if self.open { next_frame.saturating_duration_since(Instant::now()).as_millis() as i32 } else { -1 };
            let mut fds = [
                libc::pollfd { fd: xfd, events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: wake.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: listener.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            ];
            unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        }
        if self.open {
            self.close();
        }
        self.ungrab_alt_tab();
        if let Some(t) = self.tray.take() {
            t.shutdown().wait();
        }
    }

    fn on_tray(&mut self, c: TrayCmd) {
        match c {
            TrayCmd::SetEnabled(true) => {
                self.enabled = true;
                if let Err(msg) = self.grab_alt_tab() {
                    self.set_tray_enabled(false);
                    notify("Alt+Tab is taken", &msg);
                }
            }
            TrayCmd::SetEnabled(false) => {
                self.enabled = false;
                self.ungrab_alt_tab();
            }
            TrayCmd::SetSounds(on) => {
                self.session.settings.sounds = on;
                sounds::set_enabled(on);
                self.session.settings.save();
            }
            TrayCmd::SetAutostart(on) => apps::set_autostart(on),
            TrayCmd::OpenSettings => {
                self.session.settings.save(); // make sure it exists
                spawn_detached("xdg-open", &[&settings::file_path().to_string_lossy()]);
            }
            TrayCmd::Exit => self.quit = true,
        }
    }

    fn on_event(&mut self, ev: Event) {
        match ev {
            Event::KeyPress(e) => {
                self.x.time = e.time;
                self.key_press(e.detail, u16::from(e.state));
            }
            Event::KeyRelease(e) => {
                self.x.time = e.time;
                if self.open && self.x.alt_codes.contains(&e.detail) && !self.x.alt_down() {
                    self.commit(); // Alt released: equip
                }
            }
            Event::ButtonPress(e) if self.open => {
                self.x.time = e.time;
                match e.detail {
                    1 => self.commit(),
                    3 => self.close(),
                    4 => self.session.wheel.change_page(-1),
                    5 => self.session.wheel.change_page(1),
                    _ => {}
                }
            }
            Event::PropertyNotify(e) if e.window == self.x.root && e.atom == self.x.atoms._NET_ACTIVE_WINDOW => {
                self.x.time = e.time;
                if let Some(w) = self.x.active_window() {
                    self.list.note_active(w);
                }
            }
            Event::Expose(e) if e.count == 0 => {
                let x = &self.x;
                if let Some(o) = self.overlays.iter_mut().find(|o| o.win == e.window && o.visible) {
                    o.expose(x);
                }
            }
            Event::MappingNotify(_) => {
                let was = self.enabled;
                if was {
                    self.ungrab_alt_tab();
                }
                let _ = self.x.load_keymap();
                if was {
                    let _ = self.grab_alt_tab();
                }
            }
            Event::Error(e) => {
                // Windows vanish between listing and asking about them; that's normal.
                if e.error_kind != ErrorKind::Window && e.error_kind != ErrorKind::Match {
                    settings::log_error(&format!("X error: {e:?}"));
                }
            }
            _ => {}
        }
        if self.session.wheel.take_selection_changed() {
            sounds::play(Sound::Tick);
        }
    }

    fn key_press(&mut self, code: u8, state: u16) {
        let sym = self.x.keysym(code);
        let shift = state & u16::from(ModMask::SHIFT) != 0;
        if !self.open {
            if (sym == XK_TAB || sym == XK_ISO_LEFT_TAB) && self.enabled {
                self.open_wheel(shift);
            }
            return;
        }
        let icons = &mut Icons(&mut self.list);
        match sym {
            XK_TAB | XK_ISO_LEFT_TAB => self.session.wheel.step(if shift { -1 } else { 1 }),
            XK_ESCAPE => self.close(),
            XK_RETURN | XK_KP_ENTER => self.commit(),
            XK_Q => self.session.switch_tab(-1, icons),
            XK_E => self.session.switch_tab(1, icons),
            XK_P => self.session.toggle_pin(icons),
            XK_LEFT | XK_UP => self.session.wheel.step(-1),
            XK_RIGHT | XK_DOWN => self.session.wheel.step(1),
            _ => {}
        }
    }

    fn load(&mut self, monitors: &[Rect]) {
        let (desktops, current) = self.x.desktops();
        let current = if desktops.len() > 1 { current } else { 0 };
        let exclude: Vec<Window> = self.overlays.iter().map(|o| o.win).collect();
        let windows = self.list.windows(&self.x, &exclude, current, monitors);
        self.session.load(desktops, current, windows);
    }

    fn ungrab_input(&self) {
        let _ = self.x.conn.ungrab_pointer(x11rb::CURRENT_TIME);
        let _ = self.x.conn.ungrab_keyboard(x11rb::CURRENT_TIME);
        let _ = self.x.conn.flush();
    }

    fn open_wheel(&mut self, reverse: bool) {
        if self.open {
            return;
        }
        // Take the whole keyboard while the wheel is up, so Q/E/P/Esc and the Alt release come to us.
        let _ = self.x.conn.grab_keyboard(false, self.x.root, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC).map(|c| c.reply());

        let monitors = self.x.monitors();
        self.load(&monitors);

        // Quick tap (Alt already released): behave like classic Alt+Tab and jump to the previous window.
        if !self.x.alt_down() {
            self.ungrab_input();
            if let Some(item) = self.session.quick_pick(reverse, &mut Icons(&mut self.list)) {
                self.equip(item);
            }
            return;
        }

        let _ = self
            .x
            .conn
            .grab_pointer(false, self.x.root, EventMask::BUTTON_PRESS, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, self.blank_cursor, x11rb::CURRENT_TIME)
            .map(|c| c.reply());

        let (px, py) = self.x.pointer();
        self.saved_cursor = (px, py);
        let wheel_screen = monitors.iter().copied().find(|m| m.contains(px, py)).unwrap_or(monitors[0]);
        self.wheel_screen = wheel_screen;
        self.dpi = self.x.dpi_scale();

        let others: Vec<Rect> = monitors.iter().copied().filter(|m| *m != wheel_screen).collect();
        while self.overlays.len() < others.len() + 1 {
            match Overlay::new(&self.x) {
                Ok(o) => self.overlays.push(o),
                Err(_) => break,
            }
        }
        let others: Vec<Rect> = others.into_iter().take(self.overlays.len() - 1).collect();

        // Grab every screen before any of our windows appear on top of them.
        let (x, shm) = (&self.x, self.use_shm);
        self.overlays[0].capture(x, wheel_screen, shm);
        for (i, b) in others.iter().enumerate() {
            self.overlays[i + 1].capture(x, *b, shm);
        }
        self.overlays[0].prepare(self.dpi, true);
        for i in 0..others.len() {
            self.overlays[i + 1].prepare(self.dpi, false);
        }
        self.shown = others.len() + 1;

        self.session.begin(reverse, monitors.len() > 1, &mut Icons(&mut self.list));
        let size = self.session.wheel.canvas_size(self.dpi);
        self.canvas = Pixmap::new(size, size);

        self.open = true;
        for i in (0..self.shown).rev() {
            self.overlays[i].show(x); // the wheel's monitor last, so it's on top
        }
        let (cx, cy) = wheel_screen.center();
        self.x.warp(cx, cy);
        self.last_frame = None;
        sounds::play(Sound::Open);
        self.session.wheel.take_selection_changed();
        self.frame();
    }

    fn frame(&mut self) {
        if !self.open {
            return;
        }
        let now = Instant::now();
        let dt = self.last_frame.map(|l| (now - l).as_secs_f32().clamp(0.0, 0.05)).unwrap_or(1.0 / 120.0);
        self.last_frame = Some(now);

        let (cx, cy) = self.wheel_screen.center();
        let (px, py) = self.x.pointer();
        let mut dx = (px - cx) as f32 / self.dpi;
        let mut dy = (py - cy) as f32 / self.dpi;
        let len = (dx * dx + dy * dy).sqrt();
        if len > FLICK_RADIUS {
            // Keep the (hidden) pointer near the centre so flicks always register, like a game wheel.
            let k = FLICK_RADIUS / len;
            dx *= k;
            dy *= k;
            self.x.warp(cx + (dx * self.dpi).round() as i32, cy + (dy * self.dpi).round() as i32);
        }

        self.session.wheel.update(dt, dx, dy, DEAD_ZONE);
        if self.session.wheel.take_selection_changed() {
            sounds::play(Sound::Tick);
        }
        let t = (self.session.wheel.open_ease() * 256.0).round() as u32;
        let x = &self.x;
        for i in 1..self.shown {
            self.overlays[i].frame_plain(x, t);
        }
        if let Some(pm) = self.canvas.as_mut() {
            self.session.wheel.render(pm, &mut self.fonts, self.dpi);
            let center = (self.wheel_screen.w / 2, self.wheel_screen.h / 2);
            self.overlays[0].frame_with_wheel(x, t, pm, center);
        }
    }

    fn commit(&mut self) {
        if !self.open {
            return;
        }
        let item = self.session.wheel.selected_item().cloned();
        self.close();
        if let Some(item) = item {
            self.equip(item);
        }
    }

    fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        let x = &self.x;
        for i in 0..self.shown {
            self.overlays[i].hide_and_clear(x);
        }
        self.shown = 0;
        self.canvas = None;
        self.x.warp(self.saved_cursor.0, self.saved_cursor.1);
        self.ungrab_input();
    }

    fn equip(&mut self, item: WheelItem) {
        sounds::play(Sound::Equip);
        if item.win != 0 {
            if let Some((_, to)) = self.session.desktop_move(&item) {
                self.x.switch_desktop(to);
            }
            self.x.activate(item.win as Window);
            self.list.note_active(item.win as Window);
        } else if let Some(exe) = item.exe.as_deref() {
            spawn_detached(exe, &[]); // a pinned app that isn't running
        }
    }
}
