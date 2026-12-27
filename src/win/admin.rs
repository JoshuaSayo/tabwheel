//! "Run as administrator".
//!
//! Windows keeps apps that run as administrator out of reach of normal apps: while one of them is
//! in front, a normal TabWheel never sees Alt+Tab and can't switch to it. An administrator copy
//! can. Asking for permission at every start would be a pain, so turning the setting on asks once
//! (the UAC prompt) and then:
//! - copies TabWheel.exe to `%ProgramFiles%\TabWheel`, where only administrators can change it (a
//!   task that ran a file anyone could replace would hand out administrator rights for free), and
//! - registers a scheduled task that runs that copy "with highest privileges" when asked to.
//!
//! From then on, starting TabWheel normally (at sign-in, from the Start menu) starts the task and
//! steps aside. Turning the setting off removes the task and the copy, and goes back to the normal
//! copy.

use super::native::{self, wide};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TokenUser, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER};
use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject, CREATE_NO_WINDOW};
use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SHGetKnownFolderPath, FOLDERID_ProgramFiles, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, SW_HIDE};

/// Exit codes of the `--admin-task` helper.
const OK: i32 = 0;
const ERR_COPY: i32 = 10;
const ERR_TASK: i32 = 11;
const ERR_USER: i32 = 12;
const ERR_NOT_ELEVATED: i32 = 13;
const ERR_USAGE: i32 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Install,
    Uninstall,
}

/// Is this process running as administrator?
pub fn is_elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, &mut e as *mut _ as *mut c_void, std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len) != 0;
        CloseHandle(token);
        ok && e.TokenIsElevated != 0
    })
}

/// The SID of the account this process runs as ("S-1-5-21-…").
fn user_sid() -> Option<String> {
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr() as *mut c_void, len, &mut len) != 0;
        CloseHandle(token);
        if !ok {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut s) == 0 || s.is_null() {
            return None;
        }
        let out = pwstr(s);
        LocalFree(s as HLOCAL);
        Some(out)
    }
}

unsafe fn pwstr(p: *const u16) -> String {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// One task per Windows account, in case several people use TabWheel on the same PC.
fn task_name() -> String {
    match std::env::var("USERNAME") {
        Ok(u) if !u.is_empty() && !u.contains('\\') => format!("TabWheel as administrator ({u})"),
        _ => "TabWheel as administrator".into(),
    }
}

/// Where the administrator copy lives: `C:\Program Files\TabWheel\TabWheel.exe`.
pub fn admin_exe() -> Option<PathBuf> {
    unsafe {
        let mut p: *mut u16 = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut p);
        if hr < 0 || p.is_null() {
            return None;
        }
        let dir = pwstr(p);
        CoTaskMemFree(p as *const c_void);
        Some(PathBuf::from(dir).join("TabWheel").join("TabWheel.exe"))
    }
}

fn system_folder(windows: bool) -> PathBuf {
    let mut buf = [0u16; 260];
    let n = unsafe {
        if windows {
            GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
        } else {
            GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
        }
    } as usize;
    if n == 0 || n >= buf.len() {
        return PathBuf::from(if windows { r"C:\Windows" } else { r"C:\Windows\System32" });
    }
    PathBuf::from(String::from_utf16_lossy(&buf[..n]))
}

/// Run schtasks.exe (by its full path, so nothing on PATH can stand in for it) without a window.
fn schtasks(args: &[&str]) -> bool {
    Command::new(system_folder(false).join("schtasks.exe"))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub fn task_exists() -> bool {
    schtasks(&["/Query", "/TN", &task_name()])
}

/// The task is there and so is the copy it runs.
pub fn task_ready() -> bool {
    admin_exe().is_some_and(|p| p.exists()) && task_exists()
}

/// Ask Task Scheduler to start the administrator copy (no prompt: that was the point).
pub fn start_task() -> bool {
    schtasks(&["/Run", "/TN", &task_name()])
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn task_xml(sid: &str, exe: &Path) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Author>TabWheel</Author>
    <Description>Starts TabWheel as administrator without a permission prompt, so the wheel also works over apps that run as administrator. Turn off "Run as administrator" in TabWheel's settings to remove this task.</Description>
  </RegistrationInfo>
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>4</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe}"</Command>
      <Arguments>--elevated</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        sid = xml_escape(sid),
        exe = xml_escape(&exe.display().to_string()),
    )
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Copy `from` over `to`, which may be running (a running exe can be renamed, not overwritten).
fn copy_over(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if to.exists() && std::fs::remove_file(to).is_err() {
        let old = to.with_file_name("TabWheel.old.exe");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(to, &old)?;
    }
    std::fs::copy(from, to).map(|_| ())
}

/// Delete a file now, or at the next restart if it's in use (the running copy).
fn delete_soon(p: &Path) {
    if p.exists() && std::fs::remove_file(p).is_err() && std::fs::remove_dir(p).is_err() {
        let w = wide(&p.display().to_string());
        unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) };
    }
}

/// Copy this exe into Program Files and register the task. Needs administrator rights.
/// `expected_sid`: the account that asked; refuse if Windows elevated a different one.
fn install(expected_sid: Option<&str>) -> Result<(), i32> {
    if !is_elevated() {
        return Err(ERR_NOT_ELEVATED);
    }
    let sid = user_sid().ok_or(ERR_USER)?;
    if expected_sid.is_some_and(|e| !e.eq_ignore_ascii_case(&sid)) {
        // Someone else's administrator password was typed in: the task would run as them.
        return Err(ERR_USER);
    }
    let target = admin_exe().ok_or(ERR_COPY)?;
    let me = std::env::current_exe().map_err(|_| ERR_COPY)?;
    if !same_file(&me, &target) {
        copy_over(&me, &target).map_err(|_| ERR_COPY)?;
    }
    // Written next to the copy, where only administrators can change it before schtasks reads it.
    let xml_path = target.with_file_name("task.xml");
    let mut bytes = vec![0xFF, 0xFE]; // UTF-16 LE, as schtasks expects
    for u in task_xml(&sid, &target).encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    std::fs::write(&xml_path, bytes).map_err(|_| ERR_TASK)?;
    let ok = schtasks(&["/Create", "/TN", &task_name(), "/XML", &xml_path.display().to_string(), "/F"]);
    let _ = std::fs::remove_file(&xml_path);
    if ok {
        Ok(())
    } else {
        Err(ERR_TASK)
    }
}

/// Remove the task and the Program Files copy. Needs administrator rights.
fn uninstall() -> Result<(), i32> {
    if !is_elevated() {
        return Err(ERR_NOT_ELEVATED);
    }
    schtasks(&["/Delete", "/TN", &task_name(), "/F"]);
    if let Some(target) = admin_exe() {
        // In this order: Windows empties the folder before removing it at the next restart.
        delete_soon(&target);
        delete_soon(&target.with_file_name("TabWheel.old.exe"));
        delete_soon(&target.with_file_name("TabWheel.new.exe"));
        if let Some(dir) = target.parent() {
            delete_soon(dir);
        }
    }
    if task_exists() {
        Err(ERR_TASK)
    } else {
        Ok(())
    }
}

fn helper_request(args: &[String]) -> Result<(Op, Option<&str>), i32> {
    match args.first().map(String::as_str) {
        Some("install") => Ok((Op::Install, args.get(1).map(String::as_str))),
        Some("uninstall") => Ok((Op::Uninstall, None)),
        _ => Err(ERR_USAGE),
    }
}

/// The command issued after the Windows permission prompt.
pub fn helper(args: &[String]) -> i32 {
    let r = helper_request(args).and_then(|(op, sid)| match op {
        Op::Install => install(sid),
        Op::Uninstall => uninstall(),
    });
    r.err().unwrap_or(OK)
}

fn message(code: i32) -> String {
    match code {
        ERR_COPY => "Couldn't copy TabWheel into Program Files.".into(),
        ERR_TASK => "Windows wouldn't set up the scheduled task.".into(),
        ERR_USER => "This needs your own account to be an administrator.".into(),
        ERR_NOT_ELEVATED => "Windows didn't give administrator rights.".into(),
        _ => format!("Setup failed (code {code})."),
    }
}

/// Install or uninstall: right here if this copy is already an administrator, otherwise through
/// the helper, which shows Windows' permission prompt. Blocks until done, so call it off the UI
/// thread. `parent`: the window the prompt belongs to.
pub fn setup(op: Op, parent: HWND) -> Result<(), String> {
    if is_elevated() {
        let r = match op {
            Op::Install => install(None),
            Op::Uninstall => uninstall(),
        };
        return r.map_err(message);
    }
    let params = match op {
        Op::Install => format!("--admin-task install {}", user_sid().unwrap_or_default()),
        Op::Uninstall => "--admin-task uninstall".into(),
    };
    let (verb, file, params) = (wide("runas"), wide(&native::exe_path()), wide(&params));
    unsafe {
        CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let mut sei: SHELLEXECUTEINFOW = std::mem::zeroed();
        sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        sei.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        sei.hwnd = parent;
        sei.lpVerb = verb.as_ptr();
        sei.lpFile = file.as_ptr();
        sei.lpParameters = params.as_ptr();
        sei.nShow = SW_HIDE;
        if ShellExecuteExW(&mut sei) == 0 {
            return Err(if GetLastError() == ERROR_CANCELLED {
                "Not changed: Windows needs your permission for this.".into()
            } else {
                "Windows couldn't ask for permission.".into()
            });
        }
        if sei.hProcess.is_null() {
            return Err("Windows couldn't ask for permission.".into());
        }
        WaitForSingleObject(sei.hProcess, 120_000);
        let mut code = 1u32;
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
        match code as i32 {
            OK => Ok(()),
            c => Err(message(c)),
        }
    }
}

fn launcher_file() -> PathBuf {
    crate::settings::folder().join("launcher.txt")
}

/// Remember this (normal) copy's path, so the administrator copy can go back to it.
pub fn remember_launcher() {
    let me = PathBuf::from(native::exe_path());
    if admin_exe().is_some_and(|a| same_file(&me, &a)) {
        return; // that's the administrator copy itself, started without rights
    }
    let _ = std::fs::create_dir_all(crate::settings::folder());
    let _ = std::fs::write(launcher_file(), native::exe_path());
}

/// The normal copy that started the administrator one, if it's still there.
pub fn launcher() -> Option<String> {
    let p = std::fs::read_to_string(launcher_file()).ok()?;
    let p = p.trim().to_string();
    (!p.is_empty() && Path::new(&p).is_file()).then_some(p)
}

/// From an administrator copy, open a file or start an app as a normal one: Explorer opens it
/// for us, so it doesn't inherit administrator rights.
pub fn open_unelevated(path: &str) -> bool {
    Command::new(system_folder(true).join("explorer.exe")).arg(path).spawn().is_ok()
}

/// Wait up to `secs` for another process's window of `class` (the copy we just started).
pub fn wait_for_other(class: &str, secs: u64) -> bool {
    let class = wide(class);
    let me = std::process::id();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        let mut h: HWND = std::ptr::null_mut();
        loop {
            h = unsafe { FindWindowExW(std::ptr::null_mut(), h, class.as_ptr(), std::ptr::null()) };
            if h.is_null() {
                break;
            }
            if native::window_pid(h) != me {
                return true;
            }
        }
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_helper_requires_an_exact_operation_and_an_account() {
        for verb in ["install", "uninstall"] {
            let sid = "S-1-5-21-1";
            let args = [verb.to_string(), sid.to_string()];
            let op = if verb == "install" { Op::Install } else { Op::Uninstall };
            assert_eq!(helper_request(&args), Ok((op, Some(sid))));
            assert_eq!(helper_request(&args[..1]), Err(ERR_USAGE));
            assert_eq!(helper_request(&[verb.into(), String::new()]), Err(ERR_USAGE));
            assert_eq!(helper_request(&[verb.into(), sid.into(), "extra".into()]), Err(ERR_USAGE));
        }
        assert_eq!(helper_request(&["other".into(), "S-1-5-21-1".into()]), Err(ERR_USAGE));
    }

    #[test]
    fn task_xml_is_escaped() {
        let xml = task_xml("S-1-5-21-1", Path::new(r"C:\Program Files\A&B\TabWheel.exe"));
        assert!(xml.contains(r#"<Command>"C:\Program Files\A&amp;B\TabWheel.exe"</Command>"#));
        assert!(xml.contains("<UserId>S-1-5-21-1</UserId>") && xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
    }
}
