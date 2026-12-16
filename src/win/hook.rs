//! Global low-level keyboard hook that takes over Alt+Tab.
//!
//! Runs on its own thread with its own message loop so a busy UI thread (capturing the screen,
//! say) can never make Windows drop the hook. Commands are posted to the UI thread's window.

use super::native::VK_DUMMY;
use crate::session::Command;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Message posted to the controller window; wParam is a [`Command`].
pub const WM_APP_COMMAND: u32 = WM_APP + 1;

/// True while the wheel is open via the keyboard. The UI clears it when it closes the wheel itself.
pub static ACTIVE: AtomicBool = AtomicBool::new(false);
/// When false, Alt+Tab passes through to Windows untouched.
pub static ENABLED: AtomicBool = AtomicBool::new(true);

static TARGET: AtomicIsize = AtomicIsize::new(0);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
static HOOK: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static L_ALT: Cell<bool> = const { Cell::new(false) };
    static R_ALT: Cell<bool> = const { Cell::new(false) };
    static SHIFT: Cell<bool> = const { Cell::new(false) };
}

/// Start the hook thread. Returns an error message if Windows refused the hook.
pub fn start(target: HWND) -> Result<(), String> {
    TARGET.store(target as isize, Ordering::SeqCst);
    let (tx, rx) = std::sync::mpsc::channel::<Result<(), u32>>();
    std::thread::Builder::new()
        .name("TabWheel keyboard hook".into())
        .spawn(move || unsafe {
            THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), GetModuleHandleW(std::ptr::null()), 0);
            if hook.is_null() {
                let _ = tx.send(Err(GetLastError()));
                return;
            }
            HOOK.store(hook as isize, Ordering::SeqCst);
            let _ = tx.send(Ok(()));
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            UnhookWindowsHookEx(hook);
        })
        .map_err(|e| e.to_string())?;
    match rx.recv() {
        Ok(Ok(())) => Ok(()),
        Ok(Err(code)) => Err(format!("Could not install the keyboard hook (error {code}).")),
        Err(_) => Err("Could not install the keyboard hook.".into()),
    }
}

pub fn stop() {
    let id = THREAD_ID.load(Ordering::SeqCst);
    if id != 0 {
        unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
    }
}

fn raise(cmd: Command) {
    let target = TARGET.load(Ordering::SeqCst) as HWND;
    unsafe { PostMessageW(target, WM_APP_COMMAND, cmd.to_u32() as WPARAM, 0) };
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let hook = HOOK.load(Ordering::Relaxed) as HHOOK;
    if code < 0 {
        return CallNextHookEx(hook, code, wparam, lparam);
    }
    let k = &*(lparam as *const KBDLLHOOKSTRUCT);
    let msg = wparam as u32;
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let vk = k.vkCode as u16;

    if vk == VK_DUMMY {
        return CallNextHookEx(hook, code, wparam, lparam);
    }

    match vk {
        VK_LMENU | VK_MENU => L_ALT.set(down),
        VK_RMENU => R_ALT.set(down),
        VK_LSHIFT | VK_RSHIFT | VK_SHIFT => SHIFT.set(down),
        _ => {}
    }

    // Alt released: equip the selected app. Let the key-up through so Windows' key state stays correct.
    if matches!(vk, VK_LMENU | VK_RMENU | VK_MENU) && !down {
        if ACTIVE.load(Ordering::SeqCst) && !L_ALT.get() && !R_ALT.get() {
            ACTIVE.store(false, Ordering::SeqCst);
            raise(Command::Commit);
        }
        return CallNextHookEx(hook, code, wparam, lparam);
    }

    if !ENABLED.load(Ordering::Relaxed) {
        return CallNextHookEx(hook, code, wparam, lparam);
    }

    let active = ACTIVE.load(Ordering::SeqCst);
    let alt = L_ALT.get() || R_ALT.get() || (k.flags & LLKHF_ALTDOWN) != 0;
    let shift = SHIFT.get();

    if vk == VK_TAB && (alt || active) {
        if down {
            if !active {
                ACTIVE.store(true, Ordering::SeqCst);
                raise(if shift { Command::OpenReverse } else { Command::Open });
            } else {
                raise(if shift { Command::Prev } else { Command::Next });
            }
        }
        return 1; // swallow: Windows never sees Alt+Tab
    }

    if active {
        let cmd = match vk {
            VK_ESCAPE => Some(Command::Cancel),
            VK_RETURN => Some(Command::Commit),
            VK_Q => Some(Command::TabPrev),
            VK_E => Some(Command::TabNext),
            VK_P => Some(Command::TogglePin),
            VK_LEFT | VK_UP => Some(Command::Prev),
            VK_RIGHT | VK_DOWN => Some(Command::Next),
            VK_PRIOR => Some(Command::PagePrev),
            VK_NEXT => Some(Command::PageNext),
            _ => None,
        };
        if let Some(c) = cmd {
            if down {
                if matches!(c, Command::Cancel | Command::Commit) {
                    ACTIVE.store(false, Ordering::SeqCst);
                }
                raise(c);
            }
            return 1;
        }
    }

    CallNextHookEx(hook, code, wparam, lparam)
}
