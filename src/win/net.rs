//! HTTPS GET for the update check, with WinHTTP: built into Windows, uses the system's
//! certificates and proxy settings, and adds nothing to the exe.

use super::native::wide;
use std::ffi::c_void;
use windows_sys::Win32::Networking::WinHttp::*;

/// Closes a WinHTTP handle when dropped.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn last_error(what: &str) -> String {
    let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
    match code {
        12002 => "GitHub took too long to answer. TabWheel will try again later.".into(),     // TIMEOUT
        12007 | 12029 | 12030 => "Couldn't reach GitHub. Check your internet connection.".into(), // NAME_NOT_RESOLVED, CANNOT_CONNECT, CONNECTION_ERROR
        12175 | 12044 | 12045 | 12169 => "Couldn't make a secure connection to GitHub.".into(),
        _ => format!("Couldn't reach GitHub ({what} failed, error {code})."),
    }
}

pub fn get(url: &str, user_agent: &str, limit: u64) -> Result<Vec<u8>, String> {
    let rest = url.strip_prefix("https://").ok_or("Only HTTPS is allowed.")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    unsafe {
        let session = Handle(WinHttpOpen(wide(user_agent).as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        if session.0.is_null() {
            return Err(last_error("WinHttpOpen"));
        }
        WinHttpSetTimeouts(session.0, 20_000, 20_000, 30_000, 60_000);
        let protocols: u32 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        // TLS 1.3 isn't known to older Windows 10 builds; fall back to 1.2 only.
        if WinHttpSetOption(session.0, WINHTTP_OPTION_SECURE_PROTOCOLS, &protocols as *const u32 as *const c_void, 4) == 0 {
            let p12 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
            if WinHttpSetOption(session.0, WINHTTP_OPTION_SECURE_PROTOCOLS, &p12 as *const u32 as *const c_void, 4) == 0 {
                return Err(last_error("setting the TLS version"));
            }
        }
        let connect = Handle(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if connect.0.is_null() {
            return Err(last_error("WinHttpConnect"));
        }
        let verb = wide("GET");
        let request = Handle(WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            wide(path).as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(last_error("WinHttpOpenRequest"));
        }
        // Follow redirects (release files live on another host), but never from HTTPS to HTTP.
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        if WinHttpSetOption(request.0, WINHTTP_OPTION_REDIRECT_POLICY, &policy as *const u32 as *const c_void, 4) == 0 {
            return Err(last_error("requiring secure redirects"));
        }

        let headers = wide("Accept: application/vnd.github+json\r\n");
        if WinHttpSendRequest(request.0, headers.as_ptr(), u32::MAX, std::ptr::null(), 0, 0, 0) == 0 {
            return Err(last_error("sending the request"));
        }
        if WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0 {
            return Err(last_error("receiving the response"));
        }
        let mut status: u32 = 0;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut u32 as *mut c_void,
            &mut len,
            std::ptr::null_mut(),
        );
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(request.0, &mut avail) == 0 {
                return Err(last_error("downloading"));
            }
            if avail == 0 {
                break;
            }
            let start = body.len();
            if start as u64 + u64::from(avail) > limit {
                return Err("The download was unexpectedly large.".into());
            }
            body.resize(start + avail as usize, 0);
            let mut read = 0u32;
            if WinHttpReadData(request.0, body[start..].as_mut_ptr() as *mut c_void, avail, &mut read) == 0 {
                return Err(last_error("downloading"));
            }
            body.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        match status {
            200 => Ok(body),
            403 | 429 => Err("GitHub is busy right now. TabWheel will try again later.".into()),
            404 => Err("No release was found on GitHub.".into()),
            s => Err(format!("GitHub answered with an error ({s}).")),
        }
    }
}
