//! Updates: ask GitHub for the latest release, download its file for this platform, check the
//! download against the SHA-256 digest GitHub publishes, and hand the bytes to the platform code
//! to swap in. Runs on a worker thread; results come back as [`Event`]s.
//!
//! Only two requests are ever made, both to GitHub over HTTPS, and nothing is sent but the
//! request itself (with a "TabWheel/<version>" user agent).

use sha2::{Digest, Sha256};
use std::sync::mpsc::Sender;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/JoshuaSayo/tabwheel/releases/latest";
/// Where a release download is allowed to come from.
const DOWNLOAD_PREFIX: &str = "https://github.com/JoshuaSayo/tabwheel/releases/download/";
pub const USER_AGENT: &str = concat!("TabWheel/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// "0.4.0" (no leading v).
    pub version: String,
    /// A short plain-text summary of the release notes.
    pub notes: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

pub enum Event {
    Checked { manual: bool, result: Result<Option<Release>, String> },
    Downloaded { release: Release, result: Result<Vec<u8>, String> },
}

/// The release file for this platform.
pub fn asset_name() -> Option<&'static str> {
    if cfg!(windows) {
        Some("TabWheel.exe")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("TabWheel-linux-x86_64.tar.gz")
    } else {
        None
    }
}

#[cfg(windows)]
fn http_get(url: &str) -> Result<Vec<u8>, String> {
    crate::win::net::get(url, USER_AGENT)
}

#[cfg(target_os = "linux")]
fn http_get(url: &str) -> Result<Vec<u8>, String> {
    crate::linux::net::get(url, USER_AGENT)
}

/// Check in the background. `wake` is called after the event is sent.
pub fn spawn_check(manual: bool, tx: Sender<Event>, wake: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("tabwheel update check".into()).spawn(move || {
        let result = crate::settings::guard("the update check", check).unwrap_or_else(|| Err("Something went wrong.".into()));
        let _ = tx.send(Event::Checked { manual, result });
        wake();
    });
}

/// Download in the background.
pub fn spawn_download(release: Release, tx: Sender<Event>, wake: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("tabwheel update download".into()).spawn(move || {
        let result = crate::settings::guard("the update download", || download(&release)).unwrap_or_else(|| Err("Something went wrong.".into()));
        let _ = tx.send(Event::Downloaded { release, result });
        wake();
    });
}

/// Environment variable naming a folder that stands in for GitHub, for testing the whole update
/// path without publishing a release: it holds a `latest.json` (GitHub's format) and the release
/// file(s) it names. The copy started after an update doesn't inherit it.
pub const TEST_DIR_VAR: &str = "TABWHEEL_UPDATE_TEST_DIR";

/// Seconds before the first automatic check after starting.
pub fn first_check_secs() -> u64 {
    if test_dir().is_some() { 3 } else { 45 }
}

fn test_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(TEST_DIR_VAR).filter(|v| !v.is_empty()).map(std::path::PathBuf::from)
}

fn check() -> Result<Option<Release>, String> {
    let asset = asset_name().ok_or("There are no ready-made updates for this kind of computer.")?;
    let body = match test_dir() {
        Some(d) => std::fs::read(d.join("latest.json")).map_err(|e| e.to_string())?,
        None => http_get(LATEST)?,
    };
    let text = String::from_utf8_lossy(&body);
    // Only a newer release needs a file for this platform; an older one just means "up to date".
    if !is_newer(&latest_version(&text)?, CURRENT) {
        return Ok(None);
    }
    parse_latest(&text, asset).map(Some)
}

fn latest_version(json: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|_| "GitHub sent something unexpected.".to_string())?;
    match v.get("tag_name").and_then(|t| t.as_str()) {
        Some(tag) => Ok(tag.trim().trim_start_matches(['v', 'V']).to_string()),
        None => Err(match v.get("message").and_then(|m| m.as_str()) {
            Some(msg) => format!("GitHub said: {msg}"),
            None => "GitHub sent something unexpected.".into(),
        }),
    }
}

fn download(r: &Release) -> Result<Vec<u8>, String> {
    if let (Some(d), Some(asset)) = (test_dir(), asset_name()) {
        let bytes = std::fs::read(d.join(asset)).map_err(|e| e.to_string())?;
        verify(&bytes, r)?;
        return Ok(bytes);
    }
    if !r.url.starts_with(DOWNLOAD_PREFIX) {
        return Err("The update isn't hosted where TabWheel expects it, so it wasn't downloaded.".into());
    }
    let bytes = http_get(&r.url)?;
    verify(&bytes, r)?;
    Ok(bytes)
}

fn verify(bytes: &[u8], r: &Release) -> Result<(), String> {
    if r.size != 0 && bytes.len() as u64 != r.size {
        return Err(format!("The download was incomplete ({} of {} bytes).", bytes.len(), r.size));
    }
    let got = hex(&Sha256::digest(bytes));
    if !got.eq_ignore_ascii_case(&r.sha256) {
        return Err("The download didn't match GitHub's checksum, so it wasn't installed.".into());
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Read GitHub's "latest release" JSON.
pub fn parse_latest(json: &str, asset: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|_| "GitHub sent something unexpected.".to_string())?;
    if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
        if v.get("tag_name").is_none() {
            return Err(format!("GitHub said: {msg}"));
        }
    }
    let tag = v.get("tag_name").and_then(|t| t.as_str()).ok_or("GitHub sent something unexpected.")?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    let a = v
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|list| list.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset)))
        .ok_or_else(|| format!("Version {version} has no {asset} yet."))?;
    let url = a.get("browser_download_url").and_then(|u| u.as_str()).unwrap_or_default().to_string();
    let sha256 = a
        .get("digest")
        .and_then(|d| d.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or_else(|| format!("Version {version} has no checksum, so it can't be installed safely."))?
        .to_string();
    let size = a.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
    let notes = summarize(v.get("body").and_then(|b| b.as_str()).unwrap_or_default());
    Ok(Release { version, notes, url, sha256, size })
}

/// Turn release notes (Markdown) into one or two plain sentences for the settings window.
fn summarize(body: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for line in body.trim_start_matches('\u{feff}').lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with("**Full Changelog") || l.starts_with("<!--") {
            continue;
        }
        let l = l.trim_start_matches(['*', '-', '+', ' ']).replace("**", "").replace('`', "");
        // Drop the " by @user in https://..." tail that generated notes add.
        let l = match l.find(" by @") {
            Some(i) => l[..i].to_string(),
            None => l,
        };
        let l = l.trim().trim_end_matches('.').to_string();
        if !l.is_empty() {
            parts.push(l);
        }
        if parts.len() == 3 {
            break;
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        parts.join(". ") + "."
    }
}

/// Is version `a` newer than `b`? Compares dot-separated numbers ("0.10.0" > "0.9.3").
pub fn is_newer(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.split(['-', '+']).next().unwrap_or("").split('.').map(|p| p.trim().parse::<u64>().unwrap_or(0)).collect()
    };
    let (mut x, mut y) = (parse(a), parse(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x > y
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "tag_name": "v0.4.0",
        "body": "﻿## What's Changed\n* Settings window and auto update by @someone in https://github.com/x/y/pull/4\n* Faster wheel\n\n**Full Changelog**: https://github.com/x/y/compare/v0.3.0...v0.4.0\r\n",
        "assets": [
            {"name": "TabWheel.exe", "size": 3, "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
             "browser_download_url": "https://github.com/JoshuaSayo/tabwheel/releases/download/v0.4.0/TabWheel.exe"},
            {"name": "TabWheel-linux-x86_64.tar.gz", "size": 10, "digest": null,
             "browser_download_url": "https://github.com/JoshuaSayo/tabwheel/releases/download/v0.4.0/TabWheel-linux-x86_64.tar.gz"}
        ]
    }"#;

    #[test]
    fn versions() {
        assert!(is_newer("0.4.0", "0.3.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.99.1"));
        assert!(!is_newer("0.3.0", "0.3.0"));
        assert!(!is_newer("0.2.9", "0.3.0"));
    }

    #[test]
    fn parses_release_and_verifies() {
        let r = parse_latest(SAMPLE, "TabWheel.exe").unwrap();
        assert_eq!(r.version, "0.4.0");
        assert_eq!(r.notes, "Settings window and auto update. Faster wheel.");
        assert!(r.url.starts_with(DOWNLOAD_PREFIX));
        assert!(verify(b"abc", &r).is_ok()); // sha256("abc")
        assert!(verify(b"abd", &r).is_err());
        assert!(verify(b"abcd", &r).is_err());
        // No digest: refuse.
        assert!(parse_latest(SAMPLE, "TabWheel-linux-x86_64.tar.gz").unwrap_err().contains("checksum"));
        assert!(parse_latest(SAMPLE, "nope.zip").is_err());
        assert!(parse_latest(r#"{"message":"API rate limit exceeded"}"#, "TabWheel.exe").unwrap_err().contains("rate limit"));
        assert!(latest_version(r#"{"message":"API rate limit exceeded"}"#).unwrap_err().contains("rate limit"));
        assert_eq!(latest_version(SAMPLE).unwrap(), "0.4.0");
    }

    #[test]
    fn checksum_lines_stay_out_of_the_summary() {
        // What packaging/release/publish.sh and virustotal.sh write: one PR, then heading lines.
        let body = "## What's Changed\n* Run as administrator and fullscreen games by @JoshuaSayo in https://github.com/x/y/pull/5\n\n\n**Full Changelog**: https://github.com/x/y/compare/v0.3.0...v0.4.0\n\n### Check your download\n#### `TabWheel.exe` SHA-256 `cd47` · [VirusTotal scan](https://www.virustotal.com/gui/file/cd47)\n#### VirusTotal at release time: TabWheel.exe: 0 of 70 engines flag it\n";
        assert_eq!(summarize(body), "Run as administrator and fullscreen games.");
    }
}
