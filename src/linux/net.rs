//! HTTPS GET for the update check, through curl (or wget), which every desktop has. That keeps a
//! TLS stack out of the binary and uses the system's certificates and proxy settings.

use std::process::{Command, Stdio};

pub fn get(url: &str, user_agent: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("Only HTTPS is allowed.".into());
    }
    let accept = "Accept: application/vnd.github+json";
    let curl = Command::new("curl")
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20", "--max-time", "300"])
        .args(["-A", user_agent, "-H", accept, url])
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match curl {
        Ok(out) if out.status.success() => return Ok(out.stdout),
        Ok(out) => return Err(describe(&String::from_utf8_lossy(&out.stderr))),
        Err(_) => {} // no curl: try wget
    }
    let wget = Command::new("wget")
        .args(["-q", "-O", "-", "--https-only", "--timeout=60"])
        .arg(format!("--user-agent={user_agent}"))
        .arg(format!("--header={accept}"))
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    match wget {
        Ok(out) if out.status.success() => Ok(out.stdout),
        Ok(_) => Err("Couldn't reach GitHub. Check your internet connection.".into()),
        Err(_) => Err("Install curl so TabWheel can check for updates.".into()),
    }
}

fn describe(stderr: &str) -> String {
    let s = stderr.trim();
    if s.contains("Could not resolve") || s.contains("Failed to connect") || s.contains("timed out") {
        "Couldn't reach GitHub. Check your internet connection.".into()
    } else if s.contains("403") || s.contains("429") {
        "GitHub is busy right now. TabWheel will try again later.".into()
    } else if s.contains("404") {
        "No release was found on GitHub.".into()
    } else {
        "Couldn't reach GitHub. Check your internet connection.".into()
    }
}
