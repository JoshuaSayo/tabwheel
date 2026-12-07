//! Windows 10/11: keyboard hook, overlay windows, tray icon, virtual desktops.

mod desktops;
mod hook;
mod native;
mod overlay;
pub mod sound;
mod tray;
mod winlist;

use crate::gfx::Rect;
use crate::session::{Command, IconSource, Session, DEAD_ZONE, FLICK_RADIUS};
use crate::settings::{self, Settings};
use crate::sounds::{self, Sound};
use crate::text::Fonts;
use crate::wheel::{Icon, WheelItem};
use desktops::VirtualDesktops;
use native::wide;
use overlay::Overlay;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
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

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "TabWheel";
const TIMER_ACTIVATE: usize = 1;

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
    open: bool,
    saved_cursor: (i32, i32),
    wheel_screen: Rect,
    dpi: f32,
    last_frame: Option<Instant>,
    canvas: Option<Pixmap>,
    pending_activate: Option<HWND>,
    tray: Tray,
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = wide(r"Local\TabWheel.SingleInstance");
        let mutex = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return; // already running
        }
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    }

    let settings = Settings::load();
    sounds::set_enabled(settings.sounds);
    sound::init();
    refresh_startup_path();

    overlay::register_class();
    let hwnd = create_controller();
    CONTROLLER.store(hwnd as isize, Ordering::SeqCst);
    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) });

    // Create every window we'll need up front so the first Alt+Tab is instant.
    let overlays: Vec<Overlay> = (0..native::screens().len().max(1)).map(|_| Overlay::new()).collect();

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
    };
    APP.with(|a| *a.borrow_mut() = Some(app));

    if let Err(e) = hook::start(hwnd) {
        settings::log_error(&e);
        native::message_box(&e);
        return;
    }
    with_app(|a| a.tray.add(true));

    message_loop();

    hook::stop();
    APP.with(|a| a.borrow_mut().take()); // removes the tray icon
}

fn message_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let open = with_app(|a| a.open).unwrap_or(false);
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
        let class = wide("TabWheelController");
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
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU || event == WM_LBUTTONUP {
                tray_menu();
            }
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
            with_app(|a| a.tray.add(false));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn startup_enabled() -> bool {
    native::reg_get_string(RUN_KEY, RUN_VALUE).is_some()
}

fn startup_command() -> String {
    format!("\"{}\"", native::exe_path())
}

/// If start-with-Windows is on but points at another copy (an older version, or this exe before it
/// was moved), point it at this one, so logging in starts the version you're running.
fn refresh_startup_path() {
    if let Some(current) = native::reg_get_string(RUN_KEY, RUN_VALUE) {
        let wanted = startup_command();
        if !current.trim().eq_ignore_ascii_case(&wanted) {
            native::reg_set_string(RUN_KEY, RUN_VALUE, &wanted);
        }
    }
}

/// The tray menu runs a modal loop, so the app state isn't borrowed while it's open.
fn tray_menu() {
    let Some((enabled, sounds_on)) = with_app(|a| (hook::ENABLED.load(Ordering::SeqCst), a.session.settings.sounds)) else { return };
    let id = tray::show_menu(CONTROLLER.load(Ordering::SeqCst) as HWND, enabled, sounds_on, startup_enabled());
    match id {
        tray::ID_ENABLED => hook::ENABLED.store(!enabled, Ordering::SeqCst),
        tray::ID_SOUNDS => {
            with_app(|a| {
                a.session.settings.sounds = !sounds_on;
                sounds::set_enabled(!sounds_on);
                a.session.settings.save();
            });
        }
        tray::ID_STARTUP => {
            if startup_enabled() {
                native::reg_delete(RUN_KEY, RUN_VALUE);
            } else {
                native::reg_set_string(RUN_KEY, RUN_VALUE, &startup_command());
            }
        }
        tray::ID_SETTINGS => {
            with_app(|a| a.session.settings.save()); // make sure it exists
            let path = settings::file_path().to_string_lossy().into_owned();
            if !native::shell_open(&path) {
                let _ = std::process::Command::new("notepad.exe").arg(&path).spawn();
            }
        }
        tray::ID_EXIT => unsafe { PostQuitMessage(0) },
        _ => {}
    }
}

impl App {
    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Open => self.open_wheel(false),
            Command::OpenReverse => self.open_wheel(true),
            Command::Commit => self.commit(),
            Command::Cancel => self.close(),
            _ if !self.open => {}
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

        // Quick tap (Alt already released): behave like classic Alt+Tab and jump to the previous window.
        if !hook::ACTIVE.load(Ordering::SeqCst) {
            if let Some(item) = self.session.quick_pick(reverse, &mut Icons(&mut self.list)) {
                self.equip(item);
            }
            return;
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
        self.overlays[0].prepare(dpi, true);
        for i in 0..others.len() {
            self.overlays[i + 1].prepare(dpi, false);
        }
        self.shown = others.len() + 1;

        self.session.begin(reverse, screens.len() > 1, &mut Icons(&mut self.list));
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
        if !self.open {
            return;
        }
        let now = Instant::now();
        let dt = self.last_frame.map(|l| (now - l).as_secs_f32().clamp(0.0, 0.05)).unwrap_or(1.0 / 120.0);
        self.last_frame = Some(now);

        let (cx, cy) = self.wheel_screen.center();
        let (px, py) = native::cursor_pos();
        let mut dx = (px - cx) as f32 / self.dpi;
        let mut dy = (py - cy) as f32 / self.dpi;
        let len = (dx * dx + dy * dy).sqrt();
        if len > FLICK_RADIUS {
            // Keep the (hidden) cursor near the centre so flicks always register, like a game wheel.
            let k = FLICK_RADIUS / len;
            dx *= k;
            dy *= k;
            native::set_cursor_pos(cx + (dx * self.dpi).round() as i32, cy + (dy * self.dpi).round() as i32);
        }

        self.session.wheel.update(dt, dx, dy, DEAD_ZONE);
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
        hook::ACTIVE.store(false, Ordering::SeqCst);
        for i in 0..self.shown {
            self.overlays[i].hide_and_clear();
        }
        self.shown = 0;
        self.canvas = None;
        native::set_cursor_pos(self.saved_cursor.0, self.saved_cursor.1);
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
