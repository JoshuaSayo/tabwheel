//! Windows 10/11: keyboard hook, overlay windows, tray icon, virtual desktops.

mod admin;
mod desktops;
mod hook;
mod native;
pub mod net;
mod overlay;
mod settings_window;
pub mod sound;
mod tray;
mod winlist;

use crate::gfx::Rect;
use crate::session::{Command, IconSource, Session};
use crate::settings::{self, Settings};
use crate::sounds::{self, Sound};
use crate::text::Fonts;
use crate::ui::{Action, AdminState, Env, Input, UpdateState};
use crate::update;
use crate::wheel::{Icon, WheelItem};
use desktops::VirtualDesktops;
use native::wide;
use overlay::Overlay;
use settings_window::SettingsWindow;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;
use std::time::Instant;
use tiny_skia::Pixmap;
use tray::Tray;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The hidden window that receives hook commands, tray clicks and timers.
pub static CONTROLLER: AtomicIsize = AtomicIsize::new(0);
/// The single-instance mutex while this copy holds it.
static MUTEX: AtomicIsize = AtomicIsize::new(0);

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "TabWheel";
const TIMER_ACTIVATE: usize = 1;
const TIMER_UPDATE: usize = 2;
/// An update check finished on the worker thread.
const WM_APP_UPDATE: u32 = WM_APP + 3;
/// Another copy was started: show the settings window.
const WM_APP_SHOW_SETTINGS: u32 = WM_APP + 4;
/// Turning "Run as administrator" on or off finished on the worker thread.
const WM_APP_ADMIN: u32 = WM_APP + 5;
const MUTEX_NAME: &str = r"Local\TabWheel.SingleInstance";
const CONTROLLER_CLASS: &str = "TabWheelController";
const CHECK_EVERY_MS: u32 = 24 * 60 * 60 * 1000;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Run `f` on the app state, unless it's already in use further up the stack.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| {
        let mut guard = a.try_borrow_mut().ok()?;
        let app = guard.as_mut()?;
        settings::guard("the wheel", || f(app))
    })
}

struct Icons<'a>(&'a mut winlist::WindowList);

impl IconSource for Icons<'_> {
    fn icon_for_exe(&mut self, exe: &str) -> Option<Icon> {
        self.0.icon(exe)
    }
}

struct App {
    hwnd: HWND,
    session: Session,
    fonts: Fonts,
    list: winlist::WindowList,
    vd: VirtualDesktops,
    /// overlays[0] is the wheel's monitor; the rest are the other monitors.
    overlays: Vec<Overlay>,
    shown: usize,
    /// Accept queued commands even for a quick tap that never shows any overlays.
    open: bool,
    saved_cursor: (i32, i32),
    wheel_screen: Rect,
    dpi: f32,
    last_frame: Option<Instant>,
    canvas: Option<Pixmap>,
    pending_activate: Option<HWND>,
    tray: Tray,
    settings_win: Option<SettingsWindow>,
    startup: bool,
    update: UpdateState,
    update_tx: mpsc::Sender<update::Event>,
    update_rx: mpsc::Receiver<update::Event>,
    /// A verified download waiting for the wheel to close.
    pending_install: Option<Vec<u8>>,
    /// The last balloon was "update available": clicking it opens the Updates section.
    balloon_is_update: bool,
    /// "Run as administrator" is being turned on or off.
    admin_busy: bool,
    /// Shown under the "Run as administrator" switch (an error, say).
    admin_note: String,
    admin_tx: mpsc::Sender<(bool, Result<(), String>)>,
    admin_rx: mpsc::Receiver<(bool, Result<(), String>)>,
    /// The game we minimized out of exclusive fullscreen to show the wheel; cancelling goes back.
    fullscreen_game: Option<HWND>,
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    // Run by the UAC prompt to set up or remove "Run as administrator"; see admin.rs.
    if args.get(1).is_some_and(|a| a == "--admin-task") {
        std::process::exit(admin::helper(&args[2..]));
    }
    let updated = args.iter().any(|a| a == "--updated");
    // Started by the "Run as administrator" task, right after the normal copy stepped aside.
    let elevated_start = args.iter().any(|a| a == "--elevated");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = wide(MUTEX_NAME);
        // Right after an update or a switch-over the old copy may still be exiting: wait for it (up to 15 s).
        let tries = if updated || elevated_start { 75 } else { 1 };
        let mut mutex = std::ptr::null_mut();
        for i in 0..tries {
            mutex = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            if !mutex.is_null() && GetLastError() != ERROR_ALREADY_EXISTS {
                break;
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
                mutex = std::ptr::null_mut();
            }
            if i + 1 < tries {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        if mutex.is_null() {
            // Already running: ask that copy to show its settings, so starting TabWheel again
            // (from the Start menu, say) is how you find them.
            let class = wide(CONTROLLER_CLASS);
            let other = FindWindowW(class.as_ptr(), std::ptr::null());
            if !other.is_null() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(other, &mut pid);
                windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(pid);
                PostMessageW(other, WM_APP_SHOW_SETTINGS, 0, 0);
            }
            return;
        }
        MUTEX.store(mutex as isize, Ordering::SeqCst);
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    }
    if updated {
        remove_old_exe();
    }

    let settings = Settings::load();
    // "Run as administrator" is on, but this is the normal copy: start the administrator one and step aside.
    let mut admin_failed = false;
    // (Not if the task itself started this copy without rights, or it would start itself forever.)
    if settings.run_as_admin && !admin::is_elevated() && !elevated_start {
        if hand_off_to_admin() {
            return;
        }
        admin_failed = true;
        settings::log_error("couldn't start the administrator copy");
    }
    sounds::set_enabled(settings.sounds);
    sounds::set_volume(settings.volume);
    hook::ENABLED.store(settings.enabled, Ordering::SeqCst);
    sound::init();
    refresh_startup_path();
    settings_window::register_class();

    overlay::register_class();
    let hwnd = create_controller();
    CONTROLLER.store(hwnd as isize, Ordering::SeqCst);
    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) });
    // An administrator copy only gets these from normal apps (Explorer, a second TabWheel) if it says so.
    for msg in [WM_APP_SHOW_SETTINGS, tray::WM_TRAY, TASKBAR_CREATED.get()] {
        unsafe { ChangeWindowMessageFilterEx(hwnd, msg, MSGFLT_ALLOW, std::ptr::null_mut()) };
    }

    // Create every window we'll need up front so the first Alt+Tab is instant.
    let overlays: Vec<Overlay> = (0..native::screens().len().max(1)).map(|_| Overlay::new()).collect();
    let (update_tx, update_rx) = mpsc::channel();
    let (admin_tx, admin_rx) = mpsc::channel();

    let app = App {
        hwnd,
        session: Session::new(settings),
        fonts: Fonts::load(),
        list: winlist::WindowList::default(),
        vd: VirtualDesktops::new(),
        overlays,
        shown: 0,
        open: false,
        saved_cursor: (0, 0),
        wheel_screen: Rect::default(),
        dpi: 1.0,
        last_frame: None,
        canvas: None,
        pending_activate: None,
        tray: Tray::new(hwnd),
        settings_win: None,
        startup: startup_enabled(),
        update: UpdateState::Idle,
        update_tx,
        update_rx,
        pending_install: None,
        balloon_is_update: false,
        admin_busy: false,
        admin_note: if admin_failed { "Couldn't start as administrator. Turn this off and on to fix it.".into() } else { String::new() },
        admin_tx,
        admin_rx,
        fullscreen_game: None,
    };
    APP.with(|a| *a.borrow_mut() = Some(app));

    if let Err(e) = hook::start(hwnd) {
        settings::log_error(&e);
        native::message_box(&e);
        return;
    }
    let reopen_settings = take_reopen_marker();
    with_app(|a| {
        let welcome = a.session.settings.needs_setup();
        a.tray.add();
        if reopen_settings {
            a.open_settings(false, false); // after switching to or from "Run as administrator"
        } else if admin_failed {
            a.tray.balloon("TabWheel couldn't start as administrator", "It's running normally. Click here to open the settings.");
        } else if updated {
            a.tray.balloon(&format!("TabWheel is updated to {}", update::CURRENT), "Click the tray icon for settings.");
        } else if welcome {
            a.open_settings(true, false);
        } else {
            a.tray.balloon("TabWheel is running", "Hold Alt and press Tab to open the wheel.");
        }
        unsafe { SetTimer(a.hwnd, TIMER_UPDATE, (update::first_check_secs() * 1000) as u32, None) };
    });

    message_loop();

    hook::stop();
    APP.with(|a| a.borrow_mut().take()); // removes the tray icon
}

fn message_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let open = with_app(|a| a.open && a.shown > 0).unwrap_or(false);
            if open {
                // Wheel is up: pump messages, draw a frame, wait for the next vblank.
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                with_app(|a| a.frame());
                if DwmFlush() < 0 {
                    std::thread::sleep(std::time::Duration::from_millis(7));
                }
            } else {
                if GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) <= 0 {
                    return;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

fn create_controller() -> HWND {
    unsafe {
        let class = wide(CONTROLLER_CLASS);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(controller_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let title = wide("TabWheel");
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    }
}

unsafe extern "system" fn controller_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        hook::WM_APP_COMMAND => {
            if let Some(cmd) = Command::from_u32(wp as u32) {
                with_app(|a| a.handle(cmd));
            }
            0
        }
        tray::WM_TRAY => {
            let event = (lp & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                tray_menu();
            } else if event == WM_LBUTTONUP {
                with_app(|a| a.open_settings(false, false));
            } else if event == tray::NIN_BALLOONUSERCLICK {
                // Any of our notifications: open the settings (at Updates for an update).
                with_app(|a| a.open_settings(false, a.balloon_is_update));
            }
            0
        }
        WM_APP_UPDATE => {
            with_app(|a| a.on_update_events());
            0
        }
        WM_APP_SHOW_SETTINGS => {
            with_app(|a| a.open_settings(false, false));
            0
        }
        WM_APP_ADMIN => {
            with_app(|a| a.on_admin_done());
            0
        }
        WM_TIMER if wp == TIMER_UPDATE => {
            SetTimer(hwnd, TIMER_UPDATE, CHECK_EVERY_MS, None);
            with_app(|a| {
                if a.session.settings.check_for_updates {
                    a.check_updates(false);
                }
            });
            0
        }
        WM_TIMER if wp == TIMER_ACTIVATE => {
            KillTimer(hwnd, TIMER_ACTIVATE);
            with_app(|a| {
                if let Some(h) = a.pending_activate.take() {
                    native::activate_window(h);
                }
            });
            0
        }
        WM_DISPLAYCHANGE => {
            with_app(|a| {
                let n = native::screens().len().max(1);
                while a.overlays.len() < n {
                    a.overlays.push(Overlay::new());
                }
            });
            0
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => {
            with_app(|a| a.tray.add());
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn startup_enabled() -> bool {
    native::reg_get_string(RUN_KEY, RUN_VALUE).is_some()
}

fn startup_command() -> String {
    format!("\"{}\"", startup_target())
}

/// What signing in should start: this exe, or for the administrator copy, the normal copy that
/// hands over to it (the Program Files copy is only ever started by the task).
fn startup_target() -> String {
    if admin::is_elevated() {
        if let Some(l) = admin::launcher() {
            return l;
        }
    }
    native::exe_path()
}

/// If start-with-Windows is on but points at another copy (an older version, or this exe before it
/// was moved), point it at this one, so logging in starts the version you're running.
fn refresh_startup_path() {
    if admin::is_elevated() {
        return; // the administrator copy leaves the entry pointing at the normal copy
    }
    if let Some(current) = native::reg_get_string(RUN_KEY, RUN_VALUE) {
        let wanted = startup_command();
        if !current.trim().eq_ignore_ascii_case(&wanted) {
            native::reg_set_string(RUN_KEY, RUN_VALUE, &wanted);
        }
    }
}

fn release_mutex() {
    let m = MUTEX.swap(0, Ordering::SeqCst);
    if m != 0 {
        unsafe { CloseHandle(m as HANDLE) };
    }
}

/// Take the single-instance mutex again. False if another copy has it now.
fn take_mutex() -> bool {
    unsafe {
        let name = wide(MUTEX_NAME);
        let m = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if m.is_null() {
            return false;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(m);
            return false;
        }
        MUTEX.store(m as isize, Ordering::SeqCst);
        true
    }
}

/// Start the administrator copy through its task and step aside. True if it's running; then this
/// copy should exit. False if it didn't start; this copy carries on (and holds the mutex again).
fn hand_off_to_admin() -> bool {
    if !admin::task_ready() {
        return false;
    }
    admin::remember_launcher();
    release_mutex();
    if admin::start_task() && admin::wait_for_other(CONTROLLER_CLASS, 10) {
        return true;
    }
    // Late, but it did start after all: it has the mutex.
    !take_mutex()
}

/// Set when switching to or from the administrator copy, so the new copy opens the settings again.
fn reopen_marker() -> std::path::PathBuf {
    settings::folder().join("reopen-settings")
}

fn set_reopen_marker() {
    let _ = std::fs::create_dir_all(settings::folder());
    let _ = std::fs::write(reopen_marker(), b"");
}

fn take_reopen_marker() -> bool {
    let p = reopen_marker();
    let fresh = std::fs::metadata(&p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |e| e.as_secs() < 120));
    let _ = std::fs::remove_file(&p);
    fresh
}

fn set_startup(on: bool) {
    if on {
        native::reg_set_string(RUN_KEY, RUN_VALUE, &startup_command());
    } else {
        native::reg_delete(RUN_KEY, RUN_VALUE);
    }
}

/// Delete the copy an update replaced (it may take a moment to exit).
fn remove_old_exe() {
    let Ok(exe) = std::env::current_exe() else { return };
    let old = old_exe_path(&exe);
    std::thread::spawn(move || {
        for _ in 0..50 {
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    });
}

fn old_exe_path(exe: &std::path::Path) -> std::path::PathBuf {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "TabWheel".into());
    exe.with_file_name(format!("{stem}.old.exe"))
}

/// Swap the running exe for `bytes` and start the new one. On success the caller should exit.
/// A running exe can be renamed (not deleted), so: write new, rename running to .old, rename new
/// into place, start it. Any failure puts things back.
fn install_exe(bytes: &[u8]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    replace_exe(&exe, bytes, || {
        std::process::Command::new(&exe).arg("--updated").env_remove(update::TEST_DIR_VAR).spawn().map(|_| ())
    })
}

fn move_without_overwriting(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;

    let path = |p: &std::path::Path| p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
    if unsafe { MoveFileW(path(from).as_ptr(), path(to).as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn replace_exe(exe: &std::path::Path, bytes: &[u8], restart: impl FnOnce() -> std::io::Result<()>) -> Result<(), String> {
    let dir = exe.parent().ok_or("Can't tell where TabWheel is installed.")?;
    let new = update::stage_executable(dir, bytes).map_err(|e| format!("Couldn't write the update in {} ({e}).", dir.display()))?;
    let old = old_exe_path(exe);
    move_without_overwriting(exe, &old).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            format!("A backup already exists at {}. Close older copies, move the backup elsewhere and retry.", old.display())
        } else {
            format!("Couldn't back up TabWheel.exe ({e}).")
        }
    })?;
    put_update_in_place(new, exe, &old)?;
    if let Err(e) = lock_verified_exe(exe, bytes).and_then(|_guard| restart()) {
        if let Err(restore) = std::fs::rename(&old, exe) {
            return Err(format!("Couldn't start the update ({e}) or restore the previous copy at {} ({restore}).", old.display()));
        }
        return Err(format!("Couldn't start the new version ({e}). The previous version was restored."));
    }
    Ok(())
}

fn put_update_in_place(new: tempfile::TempPath, exe: &std::path::Path, old: &std::path::Path) -> Result<(), String> {
    if let Err(e) = new.persist_noclobber(exe) {
        // Another file may have appeared after we moved the running copy. Leave both intact.
        if let Err(restore) = move_without_overwriting(old, exe) {
            return Err(format!("Couldn't replace TabWheel.exe ({}). The previous copy is at {} ({restore}).", e.error, old.display()));
        }
        return Err(format!("Couldn't replace TabWheel.exe ({}). The previous version was restored.", e.error));
    }
    Ok(())
}

/// Keep the verified file open without write or delete sharing until Windows starts it.
fn lock_verified_exe(exe: &std::path::Path, expected: &[u8]) -> std::io::Result<std::fs::File> {
    use std::io::{Error, ErrorKind, Read};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

    let mut file = std::fs::File::options().read(true).share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(exe)?;
    let info = file.metadata()?;
    let changed = || Error::new(ErrorKind::InvalidData, "the installed file does not match the verified download");
    if !info.is_file() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || info.len() != expected.len() as u64 {
        return Err(changed());
    }
    let mut buffer = [0; 16384];
    for chunk in expected.chunks(buffer.len()) {
        let actual = &mut buffer[..chunk.len()];
        file.read_exact(actual)?;
        if actual != chunk {
            return Err(changed());
        }
    }
    Ok(file)
}

/// The tray menu runs a modal loop, so the app state isn't borrowed while it's open.
fn tray_menu() {
    let Some((enabled, sounds_on, update)) = with_app(|a| {
        (hook::ENABLED.load(Ordering::SeqCst), a.session.settings.sounds, a.update.available().map(|r| r.version.clone()))
    }) else {
        return;
    };
    let id = tray::show_menu(CONTROLLER.load(Ordering::SeqCst) as HWND, enabled, sounds_on, startup_enabled(), update.as_deref());
    with_app(|a| match id {
        tray::ID_SETTINGS => a.open_settings(false, false),
        tray::ID_ENABLED => {
            a.session.settings.enabled = !enabled;
            a.apply_settings(true);
        }
        tray::ID_SOUNDS => {
            a.session.settings.sounds = !sounds_on;
            a.apply_settings(true);
        }
        tray::ID_STARTUP => {
            set_startup(!startup_enabled());
            a.startup = startup_enabled();
            a.settings_redraw();
        }
        tray::ID_UPDATE => a.open_settings(false, true),
        tray::ID_EXIT => unsafe { PostQuitMessage(0) },
        _ => {}
    });
}

impl App {
    // ---------- settings window ----------

    fn ui_env(&self) -> Env {
        Env {
            startup: self.startup,
            startup_label: "Start with Windows",
            update: self.update.clone(),
            admin: Some(AdminState { on: self.session.settings.run_as_admin, busy: self.admin_busy, note: self.admin_note.clone() }),
            games: true,
        }
    }

    fn open_settings(&mut self, welcome: bool, show_updates: bool) {
        if let Some(w) = self.settings_win.as_mut() {
            if show_updates {
                w.ui.show_updates();
            }
            w.focus();
            self.settings_redraw();
            return;
        }
        self.startup = startup_enabled();
        let Some(mut w) = SettingsWindow::open(welcome) else { return };
        if show_updates {
            w.ui.show_updates();
        }
        let env = self.ui_env();
        w.ui.tick(0.0, &self.session.settings);
        w.render(&mut self.fonts, &self.session.settings, &env);
        w.show();
        self.settings_win = Some(w);
    }

    fn close_settings(&mut self) {
        if let Some(w) = self.settings_win.take() {
            if w.ui.welcome || self.session.settings.needs_setup() {
                self.session.settings.setup_done = settings::SETUP_VERSION;
            }
            self.session.settings.save();
            drop(w); // destroys the window
        }
    }

    fn settings_redraw(&mut self) {
        let env = self.ui_env();
        if let Some(w) = self.settings_win.as_mut() {
            w.render(&mut self.fonts, &self.session.settings, &env);
        }
    }

    fn settings_tick(&mut self) {
        if let Some(w) = self.settings_win.as_mut() {
            w.tick(&mut self.fonts, &self.session.settings);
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
                    set_startup(on);
                    self.startup = startup_enabled();
                }
                Action::SetAdmin(on) => self.set_admin(on),
                Action::CheckForUpdates => self.check_updates(true),
                Action::InstallUpdate => self.download_update(false),
                Action::SkipUpdate => {
                    if let Some(r) = self.update.available() {
                        self.session.settings.skipped_version = r.version.clone();
                        self.session.settings.save();
                    }
                    self.update = UpdateState::Idle;
                }
                Action::OpenSettingsFile => {
                    self.session.settings.save();
                    let path = settings::file_path().to_string_lossy().into_owned();
                    if !native::shell_open(&path) && !admin::open_in_notepad(&path) {
                        native::message_box(&format!("Couldn't open the settings file. You can edit it at {path}."));
                    }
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
        hook::ENABLED.store(s.enabled, Ordering::SeqCst);
        self.session.apply_settings();
        if save {
            self.session.settings.save();
        }
        self.settings_redraw();
    }

    // ---------- run as administrator ----------

    fn set_admin(&mut self, on: bool) {
        if self.admin_busy {
            return;
        }
        self.admin_busy = true;
        self.admin_note.clear();
        let parent = self.settings_win.as_ref().map_or(0, |w| w.hwnd as isize);
        let hwnd = self.hwnd as isize;
        let tx = self.admin_tx.clone();
        std::thread::spawn(move || {
            let r = admin::setup(if on { admin::Op::Install } else { admin::Op::Uninstall }, parent as HWND);
            let _ = tx.send((on, r));
            unsafe { PostMessageW(hwnd as HWND, WM_APP_ADMIN, 0, 0) };
        });
        self.settings_redraw();
    }

    fn on_admin_done(&mut self) {
        while let Ok((on, r)) = self.admin_rx.try_recv() {
            self.admin_busy = false;
            match r {
                Err(e) => {
                    settings::log_error(&format!("run as administrator: {e}"));
                    self.admin_note = e;
                }
                Ok(()) => {
                    self.session.settings.run_as_admin = on;
                    self.session.settings.save();
                    if on && !admin::is_elevated() {
                        self.switch_to_admin();
                        return;
                    }
                    if !on && admin::is_elevated() && admin::launcher().is_some() {
                        self.switch_to_normal();
                        return;
                    }
                }
            }
        }
        self.settings_redraw();
    }

    /// Set up: hand over to the administrator copy, which opens the settings again.
    fn switch_to_admin(&mut self) {
        set_reopen_marker();
        self.close_settings();
        if hand_off_to_admin() {
            unsafe { PostQuitMessage(0) };
            return;
        }
        let _ = std::fs::remove_file(reopen_marker());
        self.admin_note = "Set up, but the administrator copy didn't start. Turn this off and on to try again.".into();
        self.open_settings(false, false);
    }

    /// Turned off in the administrator copy: start the normal copy again and exit.
    fn switch_to_normal(&mut self) {
        let Some(target) = admin::launcher() else { return };
        set_reopen_marker();
        self.close_settings();
        release_mutex();
        if admin::open_unelevated(&target) {
            unsafe { PostQuitMessage(0) };
            return;
        }
        let _ = std::fs::remove_file(reopen_marker());
        take_mutex();
        self.admin_note = "Turned off. Restart TabWheel to run it normally.".into();
        self.open_settings(false, false);
    }

    // ---------- updates ----------

    fn check_updates(&mut self, manual: bool) {
        if !self.update.begin_check() {
            return;
        }
        self.balloon_is_update = false;
        let hwnd = self.hwnd as isize;
        if let Err(e) = update::spawn_check(manual, self.update_tx.clone(), move || unsafe {
            PostMessageW(hwnd as HWND, WM_APP_UPDATE, 0, 0);
        }) {
            self.update_failed(e.to_string());
        }
        self.settings_redraw();
    }

    fn download_update(&mut self, automatic: bool) {
        let Some(r) = self.update.begin_download(automatic) else { return };
        let hwnd = self.hwnd as isize;
        if let Err(e) = update::spawn_download(r, self.update_tx.clone(), move || unsafe {
            PostMessageW(hwnd as HWND, WM_APP_UPDATE, 0, 0);
        }) {
            self.update_failed(e.to_string());
        }
        self.settings_redraw();
    }

    fn on_update_events(&mut self) {
        while let Ok(ev) = self.update_rx.try_recv() {
            match ev {
                update::Event::Checked { manual, result } => match self.update.checked(manual, result, &self.session.settings) {
                    update::Next::None => {}
                    update::Next::Download => self.download_update(true),
                    update::Next::Notify(version) => {
                        self.balloon_is_update = true;
                        self.tray.balloon(&format!("TabWheel {version} is available"), "Click here to see what's new and update.");
                    }
                },
                update::Event::Downloaded(result) => match result {
                    Ok(bytes) if self.open => self.pending_install = Some(bytes),
                    Ok(bytes) => self.install(bytes),
                    Err(e) => self.update_failed(e),
                },
            }
        }
        self.settings_redraw();
    }

    fn install(&mut self, bytes: Vec<u8>) {
        if !self.update.can_install(&self.session.settings) {
            self.update = UpdateState::Idle;
            self.settings_redraw();
            return;
        }
        match install_exe(&bytes) {
            Ok(()) => {
                // The new copy is waiting for us to exit.
                self.close_settings();
                unsafe { PostQuitMessage(0) };
            }
            Err(e) => self.update_failed(e),
        }
    }

    fn update_failed(&mut self, e: String) {
        settings::log_error(&format!("update: {e}"));
        self.update = UpdateState::Failed(e.clone());
        self.balloon_is_update = false;
        self.tray.balloon("TabWheel couldn't update", &e);
        self.settings_redraw();
    }

    // ---------- the wheel ----------

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Open => self.open_wheel(false),
            Command::OpenReverse => self.open_wheel(true),
            _ if !self.open => {}
            Command::Commit | Command::Cancel => self.finish(cmd),
            Command::Next => self.session.wheel.step(1),
            Command::Prev => self.session.wheel.step(-1),
            Command::TabPrev => self.session.switch_tab(-1, &mut Icons(&mut self.list)),
            Command::TabNext => self.session.switch_tab(1, &mut Icons(&mut self.list)),
            Command::TogglePin => self.session.toggle_pin(&mut Icons(&mut self.list)),
            Command::PagePrev => self.session.wheel.change_page(-1),
            Command::PageNext => self.session.wheel.change_page(1),
        }
        if self.session.wheel.take_selection_changed() {
            sounds::play(Sound::Tick);
        }
    }

    fn load(&mut self, screens: &[native::Screen]) {
        let desktops = self.vd.desktops();
        let current = if desktops.len() > 1 { self.vd.current() } else { 0 };
        let desktops = if desktops.iter().any(|d| d.id == current) { desktops } else { Vec::new() };
        let others: Vec<_> = desktops.iter().filter(|d| d.id != current).map(|d| d.id).collect();
        let exclude: Vec<HWND> = self.overlays.iter().map(|o| o.hwnd).chain(std::iter::once(self.hwnd)).collect();
        let windows = self.list.windows(&self.vd, &exclude, current, &others, screens);
        self.session.load(desktops, current, windows);
    }

    fn open_wheel(&mut self, reverse: bool) {
        if self.open {
            return;
        }
        // The foreground app saw Alt go down; give it a harmless key so Alt-up doesn't open its menu bar.
        native::tap_dummy_key();

        let screens = native::screens();
        self.load(&screens);

        // Alt-up, Enter and Esc all clear ACTIVE. Only the queued command tells us which
        // happened. Process it (and any intervening Tab presses) in order without showing UI.
        self.session.begin(reverse, screens.len() > 1, &mut Icons(&mut self.list));
        if !hook::ACTIVE.load(Ordering::SeqCst) {
            self.open = true;
            return;
        }

        // Nothing can draw over a game in exclusive fullscreen, so step out of it first, the way
        // Windows' own Alt+Tab does. The window list was read above, with the game first.
        self.fullscreen_game = None;
        let mut screens = screens;
        if self.session.settings.fullscreen_games && native::exclusive_fullscreen() {
            let game = unsafe { GetForegroundWindow() };
            if !game.is_null() {
                native::leave_fullscreen(game);
                self.fullscreen_game = Some(game);
                screens = native::screens(); // the game may have changed the resolution
            }
        }

        let (wheel_screen, dpi) = native::monitor_at_cursor();
        self.saved_cursor = native::cursor_pos();
        self.wheel_screen = wheel_screen;
        self.dpi = dpi;

        let others: Vec<Rect> = screens.iter().map(|s| s.bounds).filter(|b| *b != wheel_screen).collect();
        while self.overlays.len() < others.len() + 1 {
            self.overlays.push(Overlay::new());
        }

        // Grab every screen before any of our windows appear on top of them.
        self.overlays[0].capture(wheel_screen);
        for (i, b) in others.iter().enumerate() {
            self.overlays[i + 1].capture(*b);
        }
        self.overlays[0].prepare(dpi, true, self.session.settings.background);
        for i in 0..others.len() {
            self.overlays[i + 1].prepare(dpi, false, self.session.settings.background);
        }
        self.shown = others.len() + 1;

        let size = self.session.wheel.canvas_size(dpi);
        self.canvas = Pixmap::new(size, size);

        self.open = true;
        for i in (0..self.shown).rev() {
            self.overlays[i].show(); // the wheel's monitor last, so it's on top
        }
        let (cx, cy) = wheel_screen.center();
        native::set_cursor_pos(cx, cy);
        self.last_frame = None;
        sounds::play(Sound::Open);
        self.session.wheel.take_selection_changed();
        self.frame();
    }

    fn frame(&mut self) {
        if !self.open || self.shown == 0 {
            return;
        }
        let now = Instant::now();
        let dt = self.last_frame.map(|l| (now - l).as_secs_f32().clamp(0.0, 0.05)).unwrap_or(1.0 / 120.0);
        self.last_frame = Some(now);

        let (cx, cy) = self.wheel_screen.center();
        let (px, py) = native::cursor_pos();
        let mut dx = (px - cx) as f32 / self.dpi;
        let mut dy = (py - cy) as f32 / self.dpi;
        let (flick_radius, dead_zone) = self.session.flick();
        let len = (dx * dx + dy * dy).sqrt();
        if len > flick_radius {
            // Keep the (hidden) cursor near the centre so flicks always register, like a game wheel.
            let k = flick_radius / len;
            dx *= k;
            dy *= k;
            native::set_cursor_pos(cx + (dx * self.dpi).round() as i32, cy + (dy * self.dpi).round() as i32);
        }

        self.session.wheel.update(dt, dx, dy, dead_zone);
        if self.session.wheel.take_selection_changed() {
            sounds::play(Sound::Tick);
        }
        let t = (self.session.wheel.open_ease() * 256.0).round() as u32;

        for i in 1..self.shown {
            self.overlays[i].frame_plain(t);
        }
        if let Some(pm) = self.canvas.as_mut() {
            self.session.wheel.render(pm, &mut self.fonts, self.dpi);
            let center = (self.wheel_screen.w / 2, self.wheel_screen.h / 2);
            self.overlays[0].frame_with_wheel(t, pm, center);
        }
    }

    fn finish(&mut self, cmd: Command) {
        let item = self.session.selection_for(cmd);
        self.open = false;
        if self.shown > 0 {
            for i in 0..self.shown {
                self.overlays[i].hide_and_clear();
            }
            self.shown = 0;
            self.canvas = None;
            native::set_cursor_pos(self.saved_cursor.0, self.saved_cursor.1);
        }
        let game = self.fullscreen_game.take();
        if let Some(item) = item {
            self.equip(item);
        } else if let Some(game) = game {
            // Esc, right click, or releasing Alt on an empty tab.
            native::activate_window(game);
        }
        if let Some(bytes) = self.pending_install.take() {
            self.install(bytes);
        }
    }

    fn equip(&mut self, item: WheelItem) {
        sounds::play(Sound::Equip);
        let hwnd = item.win as HWND;
        if item.win != 0 && unsafe { IsWindow(hwnd) } != 0 {
            if let Some((from, to)) = self.session.desktop_move(&item) {
                // Slide over to the window's desktop the normal way, then focus it once we've arrived.
                let steps = VirtualDesktops::switch(from, to);
                self.pending_activate = Some(hwnd);
                unsafe { SetTimer(self.hwnd, TIMER_ACTIVATE, (180 + 120 * steps) as u32, None) };
                return;
            }
            native::activate_window(hwnd);
        } else if let Some(exe) = item.exe.as_deref() {
            native::shell_open(exe); // a pinned app that isn't running (or was uninstalled: nothing happens)
        }
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    use std::fs;

    #[test]
    fn protect_the_verified_copy_until_restart() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Test app.exe");
        let sibling = dir.path().join("Test app.new.exe");
        fs::write(&exe, b"original").unwrap();
        fs::write(&sibling, b"unrelated").unwrap();
        replace_exe(&exe, b"verified", || {
            assert_eq!(fs::read(&exe)?, b"verified");
            assert!(fs::OpenOptions::new().write(true).open(&exe).is_err());
            assert!(fs::rename(&exe, dir.path().join("moved")).is_err());
            Ok(())
        }).unwrap();
        assert_eq!(fs::read(&sibling).unwrap(), b"unrelated");
        assert_eq!(fs::read(old_exe_path(&exe)).unwrap(), b"original");
        assert_eq!(fs::read(&exe).unwrap(), b"verified");
    }

    #[test]
    fn failed_restart_restores_the_previous_executable() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("App.exe");
        fs::write(&exe, b"original").unwrap();
        assert!(replace_exe(&exe, b"verified", || Err(std::io::Error::other("start failed"))).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn reject_changed_bytes_or_length_and_preserve_an_existing_backup() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("App.exe");
        let backup = old_exe_path(&exe);
        fs::write(&exe, b"original").unwrap();
        fs::write(&backup, b"unrelated").unwrap();
        assert!(lock_verified_exe(&exe, b"changed!").is_err());
        assert!(lock_verified_exe(&exe, b"short").is_err());
        let error = replace_exe(&exe, b"verified", || panic!("should not start")).unwrap_err();
        assert!(error.contains("App.old.exe"));
        assert_eq!(fs::read(&exe).unwrap(), b"original");
        assert_eq!(fs::read(&backup).unwrap(), b"unrelated");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_conflicting_destination_is_not_overwritten_during_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("App.exe");
        let backup = old_exe_path(&exe);
        fs::write(&backup, b"original").unwrap();
        let new = update::stage_executable(dir.path(), b"verified").unwrap();
        fs::write(&exe, b"conflict").unwrap();
        let error = put_update_in_place(new, &exe, &backup).unwrap_err();
        assert!(error.contains("App.old.exe"));
        assert_eq!(fs::read(&exe).unwrap(), b"conflict");
        assert_eq!(fs::read(&backup).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn windows_can_launch_the_locked_test_runner() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Test runner.exe");
        fs::write(&exe, b"original").unwrap();
        let runner = fs::read(std::env::current_exe().unwrap()).unwrap();
        replace_exe(&exe, &runner, || {
            // List tests only. Do not launch the app or run the tests recursively.
            let output = std::process::Command::new(&exe).arg("--list").output()?;
            assert!(output.status.success());
            assert!(String::from_utf8_lossy(&output.stdout).contains("windows_can_launch_the_locked_test_runner"));
            Ok(())
        }).unwrap();
    }
}
