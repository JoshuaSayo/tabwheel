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
use std::io::Write;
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
use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;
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
fn task_name() -> Option<String> {
    // Use the signed-in Windows account and preserve the names of existing tasks.
    let mut buf = [0u16; 257];
    let mut len = buf.len() as u32;
    if unsafe { GetUserNameW(buf.as_mut_ptr(), &mut len) } == 0 || len <= 1 {
        return None;
    }
    let user = String::from_utf16(&buf[..len as usize - 1]).ok()?;
    Some(format!("TabWheel as administrator ({user})"))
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

fn system_folder(windows: bool) -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let n = unsafe {
        if windows {
            GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
        } else {
            GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
        }
    } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    let dir = PathBuf::from(String::from_utf16(&buf[..n]).ok()?);
    dir.is_absolute().then_some(dir)
}

#[derive(Clone, Copy)]
enum Task<'a> {
    Query,
    Run,
    Create(&'a Path),
    Delete,
}

fn task_command(action: Task<'_>) -> Option<Command> {
    let mut cmd = Command::new(system_folder(false)?.join("schtasks.exe"));
    let verb = match action {
        Task::Query => "/Query",
        Task::Run => "/Run",
        Task::Create(_) => "/Create",
        Task::Delete => "/Delete",
    };
    cmd.args([verb, "/TN"]).arg(task_name()?);
    match action {
        Task::Create(path) => { cmd.arg("/XML").arg(path).arg("/F"); }
        Task::Delete => { cmd.arg("/F"); }
        _ => {}
    }
    cmd.creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Some(cmd)
}

fn schtasks(action: Task<'_>) -> Result<bool, i32> {
    let mut cmd = task_command(action).ok_or(ERR_TASK)?;
    cmd.status().map(|s| s.success()).map_err(|_| ERR_TASK)
}

/// If Windows cannot confirm the task is ready, continue in the normal app.
pub fn task_ready() -> bool {
    admin_exe().is_some_and(|p| p.is_file()) && schtasks(Task::Query) == Ok(true)
}

pub fn start_task() -> bool {
    schtasks(Task::Run) == Ok(true)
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
fn install(sid: &str) -> Result<(), i32> {
    if !is_elevated() {
        return Err(ERR_NOT_ELEVATED);
    }

    let target = admin_exe().ok_or(ERR_COPY)?;
    let me = std::env::current_exe().map_err(|_| ERR_COPY)?;
    if !same_file(&me, &target) {
        copy_over(&me, &target).map_err(|_| ERR_COPY)?;
    }
    // Keep the definition in the protected installation folder, never a shared task.xml.
    let dir = target.parent().ok_or(ERR_COPY)?;
    let mut xml = tempfile::Builder::new().suffix(".xml").tempfile_in(dir).map_err(|_| ERR_TASK)?;
    let mut bytes = vec![0xFF, 0xFE]; // UTF-16 LE, as schtasks expects
    for u in task_xml(sid, &target).encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    xml.write_all(&bytes).map_err(|_| ERR_TASK)?;
    let path = xml.into_temp_path();
    if schtasks(Task::Create(&path))? {
        Ok(())
    } else {
        Err(ERR_TASK)
    }
}

fn remove_task(mut run: impl FnMut(Task<'_>) -> Result<bool, i32>) -> Result<(), i32> {
    if !run(Task::Delete)? || run(Task::Query)? {
        return Err(ERR_TASK);
    }
    Ok(())
}

/// Leave the protected copy intact unless Windows confirms removal of the task.
fn uninstall() -> Result<(), i32> {
    if !is_elevated() {
        return Err(ERR_NOT_ELEVATED);
    }
    let target = admin_exe().ok_or(ERR_COPY)?;
    remove_task(schtasks)?;
    delete_soon(&target);
    delete_soon(&target.with_file_name("TabWheel.old.exe"));
    delete_soon(&target.with_file_name("TabWheel.new.exe"));
    if let Some(dir) = target.parent() {
        delete_soon(dir);
    }
    Ok(())
}

fn helper_request(args: &[String]) -> Result<(Op, &str), i32> {
    let [verb, sid] = args else { return Err(ERR_USAGE) };
    if sid.is_empty() {
        return Err(ERR_USAGE);
    }
    let op = match verb.as_str() {
        "install" => Op::Install,
        "uninstall" => Op::Uninstall,
        _ => return Err(ERR_USAGE),
    };
    Ok((op, sid))
}

/// Reject a different account at the Windows permission prompt for either operation.
pub fn helper(args: &[String]) -> i32 {
    let result = helper_request(args).and_then(|(op, expected)| {
        let sid = user_sid().ok_or(ERR_USER)?;
        if !sid.eq_ignore_ascii_case(expected) {
            return Err(ERR_USER);
        }
        match op {
            Op::Install => install(&sid),
            Op::Uninstall => uninstall(),
        }
    });
    result.err().unwrap_or(OK)
}

fn message(code: i32) -> String {
    match code {
        ERR_COPY => "Couldn't copy TabWheel into Program Files.".into(),
        ERR_TASK => "Windows couldn't confirm the scheduled task change.".into(),
        ERR_USER => "This needs your own account to be an administrator.".into(),
        ERR_NOT_ELEVATED => "Windows didn't give administrator rights.".into(),
        _ => format!("Setup failed (code {code})."),
    }
}

/// Install or uninstall: right here if this copy is already an administrator, otherwise through
/// the helper, which shows Windows' permission prompt. Blocks until done, so call it off the UI
/// thread. `parent`: the window the prompt belongs to.
pub fn setup(op: Op, parent: HWND) -> Result<(), String> {
    let sid = user_sid().ok_or_else(|| message(ERR_USER))?;
    if is_elevated() {
        let r = match op {
            Op::Install => install(&sid),
            Op::Uninstall => uninstall(),
        };
        return r.map_err(message);
    }
    if op == Op::Uninstall && !schtasks(Task::Query).map_err(message)? {
        let copy = admin_exe().ok_or_else(|| message(ERR_COPY))?;
        if !copy.try_exists().map_err(|_| message(ERR_COPY))? {
            return Ok(()); // Nothing was set up. No permission prompt needed.
        }
    }
    let params = match op {
        Op::Install => format!("--admin-task install {sid}"),
        Op::Uninstall => format!("--admin-task uninstall {sid}"),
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
    system_folder(true).is_some_and(|dir| Command::new(dir.join("explorer.exe")).arg(path).spawn().is_ok())
}

/// Never give an editor administrator rights if opening the file through Explorer failed.
pub fn open_in_notepad(path: &str) -> bool {
    !is_elevated() && system_folder(false).is_some_and(|dir| Command::new(dir.join("notepad.exe")).arg(path).spawn().is_ok())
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
    fn removal_requires_a_successful_delete_and_confirmation() {
        let check = |delete, query| remove_task(|action| match action {
            Task::Delete => delete,
            Task::Query => query,
            _ => panic!("unrelated operation"),
        });
        assert_eq!(check(Ok(true), Ok(false)), Ok(()));
        assert_eq!(check(Ok(false), Ok(false)), Err(ERR_TASK));
        assert_eq!(check(Err(ERR_TASK), Ok(false)), Err(ERR_TASK));
        assert_eq!(check(Ok(true), Err(ERR_TASK)), Err(ERR_TASK));
        assert_eq!(check(Ok(true), Ok(true)), Err(ERR_TASK));
    }

    #[test]
    fn admin_helper_requires_an_exact_operation_and_an_account() {
        for verb in ["install", "uninstall"] {
            let sid = "S-1-5-21-1";
            let args = [verb.to_string(), sid.to_string()];
            let op = if verb == "install" { Op::Install } else { Op::Uninstall };
            assert_eq!(helper_request(&args), Ok((op, sid)));
            assert_eq!(helper_request(&args[..1]), Err(ERR_USAGE));
            assert_eq!(helper_request(&[verb.into(), String::new()]), Err(ERR_USAGE));
            assert_eq!(helper_request(&[verb.into(), sid.into(), "extra".into()]), Err(ERR_USAGE));
        }
        assert_eq!(helper_request(&["other".into(), "S-1-5-21-1".into()]), Err(ERR_USAGE));
    }

    #[test]
    fn helper_refuses_other_accounts_before_touching_the_scheduler() {
        for verb in ["install", "uninstall"] {
            assert_eq!(helper(&[verb.into(), "not-a-windows-sid".into()]), ERR_USER);
        }
    }

    #[test]
    fn scheduler_targets_the_current_account_in_the_windows_system_folder() {
        let name = task_name().unwrap();
        let xml = Path::new(r"C:\Program Files\TabWheel\definition.xml");
        for (action, verb) in [(Task::Query, "/Query"), (Task::Run, "/Run"), (Task::Create(xml), "/Create"), (Task::Delete, "/Delete")] {
            let cmd = task_command(action).unwrap();
            assert_eq!(cmd.get_program(), system_folder(false).unwrap().join("schtasks.exe"));
            let args: Vec<_> = cmd.get_args().collect();
            assert_eq!(args[..3], [verb, "/TN", &name]);
            match action {
                Task::Create(_) => assert_eq!(args[3..], ["/XML", xml.to_str().unwrap(), "/F"]),
                Task::Delete => assert_eq!(args[3..], ["/F"]),
                _ => assert_eq!(args.len(), 3),
            }
        }
    }

    #[test]
    fn task_xml_is_escaped() {
        let xml = task_xml("S-1-5-21-1", Path::new(r"C:\Program Files\A&B\TabWheel.exe"));
        assert!(xml.contains(r#"<Command>"C:\Program Files\A&amp;B\TabWheel.exe"</Command>"#));
        assert!(xml.contains("<UserId>S-1-5-21-1</UserId>") && xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
    }
}
