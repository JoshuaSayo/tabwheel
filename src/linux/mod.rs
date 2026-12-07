//! Linux desktop version (X11).
//!
//! Alt+Tab is taken with a passive key grab on the root window; while the wheel is open the whole
//! keyboard and pointer are grabbed. Windows come from the EWMH properties every mainstream window
//! manager publishes. Wayland sessions are refused with an explanation: Wayland doesn't let a
//! normal app grab global keys, capture the screen or list other apps' windows.

mod apps;
pub mod net;
pub mod audio;
mod overlay;
mod settings_window;
mod tray;
mod x11;

use crate::gfx::Rect;
use crate::session::{IconSource, Session};
use crate::settings::{self, Settings};
use crate::sounds::{self, Sound};
use crate::text::Fonts;
use crate::ui::{Action, Env, Input, UpdateState};
use crate::update::{self, Release};
use crate::wheel::{Icon, WheelItem};
use overlay::Overlay;
use settings_window::SettingsWindow;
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

  (no option)  start TabWheel (it stays running, with a tray icon if your desktop shows them).
               If it's already running, this opens its settings window.
  --quit       stop a running TabWheel
  --version    print the version

Hold Alt and press Tab to open the wheel. Settings are saved in ~/.config/tabwheel/settings.json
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
    let updated = args.first().map(|s| s.as_str()) == Some("--updated");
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
        Some("--updated") | None => {}
        Some(other) => {
            eprintln!("Unknown option {other}\n\n{HELP}");
            std::process::exit(2);
        }
    }

    let wayland = std::env::var("XDG_SESSION_TYPE").map(|v| v.eq_ignore_ascii_case("wayland")).unwrap_or(false);
    if wayland && std::env::var("TABWHEEL_ALLOW_XWAYLAND").as_deref() != Ok("1") {
        notify("TabWheel can't run on Wayland", NOT_X11);
        std::process::exit(1);
    }

    // One copy at a time. The socket also lets `tabwheel --quit` reach us. Right after an update
    // the old copy may still be exiting, so wait for it.
    let bind = || SocketAddr::from_abstract_name(socket_name()).and_then(|a| UnixListener::bind_addr(&a));
    let mut listener = bind();
    if updated {
        for _ in 0..75 {
            if listener.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
            listener = bind();
        }
    }
    let listener = match listener {
        Ok(l) => l,
        Err(_) => {
            // Already running: open its settings window instead.
            let ok = SocketAddr::from_abstract_name(socket_name())
                .and_then(|a| UnixStream::connect_addr(&a))
                .and_then(|mut s| s.write_all(b"settings\n"))
                .is_ok();
            eprintln!("TabWheel is already running{}. (tabwheel --quit stops it.)", if ok { "; opening its settings" } else { "" });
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
    sounds::set_volume(settings.volume);
    let enabled = settings.enabled;
    let welcome = settings.needs_setup();

    let (tx, rx) = mpsc::channel::<TrayCmd>();
    let (wake_rd, wake_wr) = UnixStream::pair().expect("socketpair");
    let _ = wake_rd.set_nonblocking(true);
    let tray = tray::spawn(enabled, settings.sounds, apps::autostart_enabled(), tx.clone(), wake_wr.try_clone().expect("socket clone"));

    let mut app = match App::new(x, settings, tx, wake_wr) {
        Ok(a) => a,
        Err(e) => {
            notify("TabWheel couldn't start", &e.to_string());
            std::process::exit(1);
        }
    };
    app.tray = tray;
    let grabbed = if enabled { app.grab_alt_tab() } else { Ok(()) };
    app.enabled = enabled && grabbed.is_ok();
    match grabbed {
        Err(msg) => {
            app.set_tray_enabled(false);
            notify("TabWheel is running, but can't use Alt+Tab yet", &msg);
        }
        Ok(()) if updated => notify(&format!("TabWheel is updated to {}", update::CURRENT), "Click the tray icon for settings."),
        Ok(()) if !welcome => notify("TabWheel is running", "Hold Alt and press Tab to open the wheel."),
        Ok(()) => {}
    }
    if welcome {
        app.open_settings(true, false);
    }
    app.run(listener, wake_rd, rx);
}

/// Replace the running binary with the one in a release tarball and start it. On success the
/// caller should exit. Renaming over a running binary is fine on Linux.
fn install_binary(tarball: &[u8]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = std::path::PathBuf::from(exe.to_string_lossy().trim_end_matches(" (deleted)"));
    let dir = exe.parent().ok_or("Can't tell where TabWheel is installed.")?.to_path_buf();

    // Pull the binary out with tar (feeding stdin from a thread so a full pipe can't deadlock).
    let mut child = Process::new("tar")
        .args(["-xzO", "-f", "-", "TabWheel-linux-x86_64/tabwheel"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "TabWheel needs the tar command to install updates.".to_string())?;
    let mut stdin = child.stdin.take().ok_or("tar failed")?;
    let data = tarball.to_vec();
    let feeder = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let _ = feeder.join();
    let bin = out.stdout;
    if !out.status.success() || bin.len() < 1024 || &bin[..4] != b"\x7fELF" {
        return Err("The update file didn't contain TabWheel.".into());
    }

    let tmp = dir.join(".tabwheel.new");
    let cant = || format!("TabWheel can't write to {}. Download the new version from tabwheel.vercel.app instead.", dir.display());
    std::fs::write(&tmp, &bin).map_err(|_| cant())?;
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
    if std::fs::rename(&tmp, &exe).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return Err(cant());
    }
    let mut p = Process::new(&exe);
    p.arg("--updated").env_remove(update::TEST_DIR_VAR).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    unsafe {
        p.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    p.spawn().map_err(|e| format!("Couldn't start the new version ({e})."))?;
    Ok(())
}

/// Ask whether to update, with an "Update now" button where the notification server supports
/// buttons (most do). Runs on its own thread because notify-send waits for an answer.
fn notify_update(version: String, tx: mpsc::Sender<TrayCmd>, wake: UnixStream) {
    std::thread::spawn(move || {
        let title = format!("TabWheel {version} is available");
        let out = Process::new("notify-send")
            .args(["-a", "TabWheel", "--action=update=Update now", "--action=default=See what's new", "--wait", &title, "Update now, or later from the tray icon."])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        let cmd = match out {
            Ok(o) if o.status.success() => match String::from_utf8_lossy(&o.stdout).trim() {
                "update" => Some(TrayCmd::InstallUpdate),
                "default" => Some(TrayCmd::ShowUpdate),
                _ => None,
            },
            // Older notify-send without buttons: a plain notification.
            _ => {
                notify(&title, "Open TabWheel's settings from the tray icon to update.");
                None
            }
        };
        if let Some(c) = cmd {
            let _ = tx.send(c);
            let mut w = &wake;
            let _ = w.write(&[1]);
        }
    });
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
    tray_tx: mpsc::Sender<TrayCmd>,
    /// Writing to this wakes the main loop (for worker threads).
    wake: UnixStream,
    settings_win: Option<SettingsWindow>,
    update: UpdateState,
    available: Option<Release>,
    update_tx: mpsc::Sender<update::Event>,
    update_rx: mpsc::Receiver<update::Event>,
    pending_install: Option<(Release, Vec<u8>)>,
    next_check: Instant,
}

const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

impl App {
    fn new(x: X, settings: Settings, tray_tx: mpsc::Sender<TrayCmd>, wake: UnixStream) -> Res<App> {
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
        let (update_tx, update_rx) = mpsc::channel();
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
            tray_tx,
            wake,
            settings_win: None,
            update: UpdateState::Idle,
            available: None,
            update_tx,
            update_rx,
            pending_install: None,
            next_check: Instant::now() + Duration::from_secs(update::first_check_secs()),
        })
    }

    fn waker(&self) -> impl Fn() + Send + 'static {
        let w = self.wake.try_clone().ok();
        move || {
            if let Some(mut w) = w.as_ref() {
                let _ = w.write(&[1]);
            }
        }
    }

    /// Keep the tray menu's checkmarks in step with the settings.
    fn sync_tray(&self) {
        if let Some(t) = &self.tray {
            let (enabled, sounds, autostart, update) =
                (self.enabled, self.session.settings.sounds, apps::autostart_enabled(), self.available.as_ref().map(|r| r.version.clone()));
            t.update(move |t| {
                t.enabled = enabled;
                t.sounds = sounds;
                t.autostart = autostart;
                t.update = update;
            });
        }
    }

    // ---------- settings window ----------

    fn ui_env(&self) -> Env {
        Env { startup: apps::autostart_enabled(), startup_label: "Start at login", update: self.update.clone(), admin: None, games: false }
    }

    fn open_settings(&mut self, welcome: bool, show_updates: bool) {
        if let Some(w) = self.settings_win.as_mut() {
            if show_updates {
                w.ui.show_updates();
            }
            w.focus(&self.x);
            self.settings_redraw();
            return;
        }
        match SettingsWindow::open(&self.x, welcome, self.use_shm) {
            Ok(mut w) => {
                if show_updates {
                    w.ui.show_updates();
                }
                w.ui.tick(0.0, &self.session.settings);
                w.show(&self.x);
                let env = self.ui_env();
                w.render(&self.x, &mut self.fonts, &self.session.settings, &env);
                self.settings_win = Some(w);
            }
            Err(e) => settings::log_error(&format!("couldn't open the settings window: {e}")),
        }
    }

    fn close_settings(&mut self) {
        if let Some(w) = self.settings_win.take() {
            if w.ui.welcome || self.session.settings.needs_setup() {
                self.session.settings.setup_done = settings::SETUP_VERSION;
            }
            self.session.settings.save();
            w.destroy(&self.x);
        }
    }

    fn settings_redraw(&mut self) {
        let env = self.ui_env();
        if let Some(w) = self.settings_win.as_mut() {
            w.render(&self.x, &mut self.fonts, &self.session.settings, &env);
        }
    }

    fn settings_input(&mut self, input: Input) {
        let env = self.ui_env();
        let Some(w) = self.settings_win.as_mut() else { return };
        let actions = w.ui.handle(input, &mut self.session.settings, &env);
        for a in actions {
            match a {
                Action::Changed { save } => self.apply_settings(save),
                Action::SetStartup(on) => {
                    apps::set_autostart(on);
                    self.sync_tray();
                }
                Action::SetAdmin(_) => {} // Windows only; the switch isn't shown here
                Action::CheckForUpdates => self.check_updates(true),
                Action::InstallUpdate => self.download_update(),
                Action::SkipUpdate => {
                    if let Some(r) = self.available.take() {
                        self.session.settings.skipped_version = r.version;
                        self.session.settings.save();
                    }
                    self.update = UpdateState::Idle;
                    self.sync_tray();
                }
                Action::OpenSettingsFile => {
                    self.session.settings.save();
                    spawn_detached("xdg-open", &[&settings::file_path().to_string_lossy()]);
                }
                Action::PlayTick => sounds::play(Sound::Tick),
                Action::Close => {
                    self.close_settings();
                    return;
                }
            }
        }
        self.settings_redraw();
    }

    /// Settings changed (settings window or tray): apply them everywhere.
    fn apply_settings(&mut self, save: bool) {
        let s = &self.session.settings;
        sounds::set_enabled(s.sounds);
        sounds::set_volume(s.volume);
        let want = s.enabled;
        self.session.apply_settings();
        if want != self.enabled {
            if want {
                match self.grab_alt_tab() {
                    Ok(()) => self.enabled = true,
                    Err(msg) => {
                        self.session.settings.enabled = false;
                        notify("Alt+Tab is taken", &msg);
                    }
                }
            } else {
                self.enabled = false;
                self.ungrab_alt_tab();
            }
        }
        if save {
            self.session.settings.save();
        }
        self.sync_tray();
        self.settings_redraw();
    }

    // ---------- updates ----------

    fn check_updates(&mut self, manual: bool) {
        if matches!(self.update, UpdateState::Checking | UpdateState::Downloading { .. }) {
            return;
        }
        if manual {
            self.update = UpdateState::Checking;
            self.settings_redraw();
        }
        update::spawn_check(manual, self.update_tx.clone(), self.waker());
    }

    fn download_update(&mut self) {
        let Some(r) = self.available.clone() else { return };
        if matches!(self.update, UpdateState::Downloading { .. }) {
            return;
        }
        self.update = UpdateState::Downloading { version: r.version.clone() };
        self.settings_redraw();
        update::spawn_download(r, self.update_tx.clone(), self.waker());
    }

    fn on_update_events(&mut self) {
        let mut any = false;
        while let Ok(ev) = self.update_rx.try_recv() {
            any = true;
            match ev {
                update::Event::Checked { manual, result } => match result {
                    Ok(Some(r)) => {
                        if !manual && r.version == self.session.settings.skipped_version {
                            self.update = UpdateState::Idle;
                            continue;
                        }
                        self.update = UpdateState::Available { version: r.version.clone(), notes: r.notes.clone() };
                        self.available = Some(r.clone());
                        self.sync_tray();
                        if !manual && self.session.settings.install_updates_automatically {
                            self.download_update();
                        } else if !manual {
                            let wake = self.wake.try_clone();
                            if let Ok(wake) = wake {
                                notify_update(r.version.clone(), self.tray_tx.clone(), wake);
                            }
                        }
                    }
                    Ok(None) => self.update = UpdateState::UpToDate,
                    Err(e) => {
                        settings::log_error(&format!("update check: {e}"));
                        self.update = if manual { UpdateState::Failed(e) } else { UpdateState::Idle };
                    }
                },
                update::Event::Downloaded { release, result } => match result {
                    Ok(bytes) => {
                        if self.open {
                            self.pending_install = Some((release, bytes));
                        } else {
                            self.install(release, bytes);
                        }
                    }
                    Err(e) => self.update_failed(e),
                },
            }
        }
        if any {
            self.settings_redraw();
        }
    }

    fn install(&mut self, release: Release, bytes: Vec<u8>) {
        match install_binary(&bytes) {
            Ok(()) => {
                self.close_settings();
                self.quit = true; // the new copy is waiting for our socket
            }
            Err(e) => {
                self.available = Some(release);
                self.update_failed(e);
            }
        }
    }

    fn update_failed(&mut self, e: String) {
        settings::log_error(&format!("update: {e}"));
        self.update = UpdateState::Failed(e.clone());
        notify("TabWheel couldn't update", &e);
        self.settings_redraw();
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
            self.on_update_events();
            if let Ok((mut s, _)) = listener.accept() {
                let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
                let mut msg = String::new();
                let _ = s.read_to_string(&mut msg);
                match msg.trim() {
                    "quit" => self.quit = true,
                    "settings" => self.open_settings(false, false),
                    _ => {}
                }
            }
            if self.quit {
                break;
            }

            let now = Instant::now();
            if now >= self.next_check {
                self.next_check = now + CHECK_EVERY;
                if self.session.settings.check_for_updates {
                    self.check_updates(false);
                }
            }
            let animating = self.open || self.settings_win.is_some();
            if animating && now >= next_frame {
                if self.open {
                    settings::guard("a frame", || self.frame());
                }
                if let Some(w) = self.settings_win.as_mut() {
                    let (x, fonts, s) = (&self.x, &mut self.fonts, &self.session.settings);
                    settings::guard("the settings window", || w.tick(x, fonts, s));
                }
                // The settings preview doesn't need more than 60 fps.
                let interval = if self.open { self.frame_interval } else { self.frame_interval.max(Duration::from_micros(16_600)) };
                next_frame = (next_frame + interval).max(now);
            }
            let _ = self.x.conn.flush();

            let until_check = self.next_check.saturating_duration_since(Instant::now()).as_millis().min(i32::MAX as u128) as i32;
            let timeout = if animating { next_frame.saturating_duration_since(Instant::now()).as_millis() as i32 } else { until_check };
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
        self.close_settings();
        self.ungrab_alt_tab();
        if let Some(t) = self.tray.take() {
            t.shutdown().wait();
        }
    }

    fn on_tray(&mut self, c: TrayCmd) {
        match c {
            TrayCmd::SetEnabled(on) => {
                self.session.settings.enabled = on;
                self.apply_settings(true);
            }
            TrayCmd::SetSounds(on) => {
                self.session.settings.sounds = on;
                self.apply_settings(true);
            }
            TrayCmd::SetAutostart(on) => {
                apps::set_autostart(on);
                self.settings_redraw();
            }
            TrayCmd::OpenSettings => self.open_settings(false, false),
            TrayCmd::ShowUpdate => self.open_settings(false, true),
            TrayCmd::InstallUpdate => self.download_update(),
            TrayCmd::Exit => self.quit = true,
        }
    }

    /// Events for the settings window. Returns false if the event wasn't for it.
    fn settings_event(&mut self, ev: &Event) -> bool {
        let Some(w) = self.settings_win.as_mut() else { return false };
        let win = w.win;
        match ev {
            Event::Expose(e) if e.window == win => {
                if e.count == 0 {
                    w.expose(&self.x);
                }
            }
            Event::MotionNotify(e) if e.event == win => {
                let (x, y) = w.to_logical(e.event_x, e.event_y);
                self.settings_input(Input::Move(x, y));
            }
            Event::LeaveNotify(e) if e.event == win => self.settings_input(Input::Leave),
            Event::ButtonPress(e) if e.event == win && !self.open => {
                self.x.time = e.time;
                let (x, y) = w.to_logical(e.event_x, e.event_y);
                match e.detail {
                    1 => self.settings_input(Input::Down(x, y)),
                    4 => self.settings_input(Input::Scroll(-1.0)),
                    5 => self.settings_input(Input::Scroll(1.0)),
                    _ => {}
                }
            }
            Event::ButtonRelease(e) if e.event == win && e.detail == 1 => {
                let (x, y) = w.to_logical(e.event_x, e.event_y);
                self.settings_input(Input::Up(x, y));
            }
            Event::KeyPress(e) if e.event == win && !self.open => {
                self.x.time = e.time;
                if let Some(k) = settings_window::key(self.x.keysym(e.detail)) {
                    self.settings_input(Input::Key(k));
                }
            }
            Event::ClientMessage(e) if e.window == win => {
                if e.data.as_data32()[0] == self.x.atoms.WM_DELETE_WINDOW {
                    self.close_settings();
                }
            }
            Event::DestroyNotify(e) if e.window == win => {
                self.settings_win = None;
            }
            _ => return false,
        }
        true
    }

    fn on_event(&mut self, ev: Event) {
        if self.settings_event(&ev) {
            return;
        }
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
            // Windows vanish between listing and asking about them; that's normal.
            Event::Error(e) if e.error_kind != ErrorKind::Window && e.error_kind != ErrorKind::Match => {
                settings::log_error(&format!("X error: {e:?}"));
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
        self.overlays[0].prepare(self.dpi, true, self.session.settings.background);
        for i in 0..others.len() {
            self.overlays[i + 1].prepare(self.dpi, false, self.session.settings.background);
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
        let (flick_radius, dead_zone) = self.session.flick();
        let len = (dx * dx + dy * dy).sqrt();
        if len > flick_radius {
            // Keep the (hidden) pointer near the centre so flicks always register, like a game wheel.
            let k = flick_radius / len;
            dx *= k;
            dy *= k;
            self.x.warp(cx + (dx * self.dpi).round() as i32, cy + (dy * self.dpi).round() as i32);
        }

        self.session.wheel.update(dt, dx, dy, dead_zone);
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
        if let Some((r, bytes)) = self.pending_install.take() {
            self.install(r, bytes);
        }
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
