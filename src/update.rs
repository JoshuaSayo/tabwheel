//! Updates: ask GitHub for the latest release, download its file for this platform, check the
//! download against the SHA-256 digest GitHub publishes, and hand the bytes to the platform code
//! to swap in. Runs on a worker thread; results come back as [`Event`]s.
//!
//! Only two requests are ever made, both to GitHub over HTTPS, and nothing is sent but the
//! request itself (with a "TabWheel/<version>" user agent).

use crate::settings::Settings;
use sha2::{Digest, Sha256};
use std::sync::mpsc::Sender;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/JoshuaSayo/tabwheel/releases/latest";
/// Where a release download is allowed to come from.
const DOWNLOAD_PREFIX: &str = "https://github.com/JoshuaSayo/tabwheel/releases/download/";
pub const USER_AGENT: &str = concat!("TabWheel/", env!("CARGO_PKG_VERSION"));
const MAX_METADATA_BYTES: u64 = 4 << 20;
pub const MAX_DOWNLOAD_BYTES: u64 = 256 << 20;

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
    Downloaded(Result<Vec<u8>, String>),
}

/// Single source of truth for both the tray and settings. Only Available can start a download.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { version: String, automatic: bool },
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub enum Next {
    None,
    Notify(String),
    Download,
}

impl UpdateState {
    pub fn available(&self) -> Option<&Release> {
        if let Self::Available(r) = self { Some(r) } else { None }
    }

    pub fn begin_check(&mut self) -> bool {
        if matches!(self, Self::Checking | Self::Downloading { .. }) {
            return false;
        }
        *self = Self::Checking;
        true
    }

    pub fn checked(&mut self, manual: bool, result: Result<Option<Release>, String>, s: &Settings) -> Next {
        if !manual && !s.check_for_updates {
            *self = Self::Idle;
            return Next::None;
        }
        *self = match result {
            Ok(Some(r)) if !manual && r.version == s.skipped_version => Self::Idle,
            Ok(Some(r)) => {
                let next = if manual {
                    Next::None
                } else if s.install_updates_automatically {
                    Next::Download
                } else {
                    Next::Notify(r.version.clone())
                };
                *self = Self::Available(r);
                return next;
            }
            Ok(None) => Self::UpToDate,
            Err(e) => {
                crate::settings::log_error(&format!("update check: {e}"));
                if manual { Self::Failed(e) } else { Self::Idle }
            }
        };
        Next::None
    }

    pub fn begin_download(&mut self, automatic: bool) -> Option<Release> {
        let release = self.available()?.clone();
        *self = Self::Downloading { version: release.version.clone(), automatic };
        Some(release)
    }

    /// Recheck preferences after the worker finishes, including installs deferred by the wheel.
    pub fn can_install(&self, s: &Settings) -> bool {
        match self {
            Self::Downloading { automatic, .. } => !automatic || (s.check_for_updates && s.install_updates_automatically),
            _ => false,
        }
    }
}

/// Create a fresh file on the target volume. Failed installs drop it automatically.
pub fn stage_executable(dir: &std::path::Path, bytes: &[u8]) -> std::io::Result<tempfile::TempPath> {
    use std::io::Write;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file().set_permissions(std::fs::Permissions::from_mode(0o755))?;
    }
    file.as_file().sync_all()?;
    Ok(file.into_temp_path())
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
fn http_get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    crate::win::net::get(url, USER_AGENT, limit)
}

#[cfg(target_os = "linux")]
fn http_get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    crate::linux::net::get(url, USER_AGENT, limit)
}

/// Check in the background. `wake` is called after the event is sent.
pub fn spawn_check(manual: bool, tx: Sender<Event>, wake: impl Fn() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new().name("tabwheel update check".into()).spawn(move || {
        let result = crate::settings::guard("the update check", check).unwrap_or_else(|| Err("Something went wrong.".into()));
        let _ = tx.send(Event::Checked { manual, result });
        wake();
    })?;
    Ok(())
}

/// Download in the background.
pub fn spawn_download(release: Release, tx: Sender<Event>, wake: impl Fn() + Send + 'static) -> std::io::Result<()> {
    std::thread::Builder::new().name("tabwheel update download".into()).spawn(move || {
        let result = crate::settings::guard("the update download", || download(&release)).unwrap_or_else(|| Err("Something went wrong.".into()));
        let _ = tx.send(Event::Downloaded(result));
        wake();
    })?;
    Ok(())
}

/// Environment variable naming a folder that stands in for GitHub, for testing the whole update
/// path without publishing a release: it holds a `latest.json` (GitHub's format) and the release
/// file(s) it names. The copy started after an update doesn't inherit it.
pub const TEST_DIR_VAR: &str = "TABWHEEL_UPDATE_TEST_DIR";

/// Seconds before the first automatic check after starting.
pub fn first_check_secs() -> u64 {
    if test_dir().is_some() { 3 } else { 45 }
}

#[cfg(debug_assertions)]
fn test_dir() -> Option<std::path::PathBuf> {
    std::env::var_os(TEST_DIR_VAR).filter(|v| !v.is_empty()).map(std::path::PathBuf::from)
}

#[cfg(not(debug_assertions))]
fn test_dir() -> Option<std::path::PathBuf> {
    None
}

fn check() -> Result<Option<Release>, String> {
    let asset = asset_name().ok_or("There are no ready-made updates for this kind of computer.")?;
    let body = match test_dir() {
        Some(d) => std::fs::read(d.join("latest.json")).map_err(|e| e.to_string())?,
        None => http_get(LATEST, MAX_METADATA_BYTES)?,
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
    let bytes = http_get(&r.url, r.size)?;
    verify(&bytes, r)?;
    Ok(bytes)
}

fn verify(bytes: &[u8], r: &Release) -> Result<(), String> {
    if bytes.len() as u64 != r.size {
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
    if !version.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        || v["draft"] == true || v["prerelease"] == true
    {
        return Err("Expected a stable TabWheel release.".into());
    }
    let a = v
        .get("assets")
        .and_then(|a| a.as_array())
        .and_then(|list| list.iter().find(|a| a.get("name").and_then(|n| n.as_str()) == Some(asset)))
        .ok_or_else(|| format!("Version {version} has no {asset} yet."))?;
    let url = a.get("browser_download_url").and_then(|u| u.as_str()).unwrap_or_default().to_string();
    if url != format!("{DOWNLOAD_PREFIX}{tag}/{asset}") {
        return Err("The download link doesn't match this TabWheel release.".into());
    }
    let sha256 = a
        .get("digest")
        .and_then(|d| d.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| format!("Version {version} has no checksum, so it can't be installed safely."))?
        .to_string();
    let size = a.get("size").and_then(|s| s.as_u64()).filter(|n| (1..=MAX_DOWNLOAD_BYTES).contains(n))
        .ok_or_else(|| format!("Version {version} has no valid file size."))?;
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
    fn release_sizes_are_bounded_before_download() {
        let sample = |n: u64| SAMPLE.replace("\"size\": 3", &format!("\"size\": {n}"));
        assert!(parse_latest(&sample(256 << 20), "TabWheel.exe").is_ok());
        assert!(parse_latest(&sample((256 << 20) + 1), "TabWheel.exe").is_err());
        assert!(parse_latest(&sample(u64::MAX), "TabWheel.exe").is_err());
    }

    #[test]
    fn requires_matching_url_size_and_full_checksum() {
        for bad in [
            SAMPLE.replace("releases/download/v0.4.0/", "releases/download/v0.3.0/"),
            SAMPLE.replace("TabWheel.exe\"", "other.exe\"").replacen("other.exe", "TabWheel.exe", 1),
            SAMPLE.replace("\"size\": 3", "\"size\": 0"),
            SAMPLE.replace("\"size\": 3,", ""),
            SAMPLE.replace("sha256:ba78", "sha256:"),
            SAMPLE.replace("sha256:ba78", "sha256:zzzz"),
            SAMPLE.replace("\"tag_name\"", "\"prerelease\":true, \"tag_name\""),
            SAMPLE.replace("v0.4.0", "v0.4.0-beta"),
        ] {
            assert!(parse_latest(&bad, "TabWheel.exe").is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn checks_never_overlap_or_keep_a_stale_download() {
        let r = parse_latest(SAMPLE, "TabWheel.exe").unwrap();
        let s = Settings::default();
        let mut state = UpdateState::Idle;
        assert!(state.begin_check());
        assert!(!state.begin_check());
        assert_eq!(state.checked(false, Ok(Some(r.clone())), &s), Next::Notify(r.version.clone()));
        assert_eq!(state.available(), Some(&r));
        assert!(state.begin_check());
        assert!(state.begin_download(false).is_none());
        assert_eq!(state.checked(true, Ok(None), &s), Next::None);
        assert_eq!(state, UpdateState::UpToDate);
        assert!(state.available().is_none());
    }

    #[test]
    fn automatic_work_respects_current_preferences_and_manual_checks_override_skip() {
        let r = parse_latest(SAMPLE, "TabWheel.exe").unwrap();
        let mut s = Settings { install_updates_automatically: true, ..Settings::default() };
        let mut state = UpdateState::Checking;
        s.check_for_updates = false;
        assert_eq!(state.checked(false, Ok(Some(r.clone())), &s), Next::None);
        assert!(state.available().is_none());
        s.check_for_updates = true;
        s.skipped_version = r.version.clone();
        state.begin_check();
        assert_eq!(state.checked(false, Ok(Some(r.clone())), &s), Next::None);
        assert!(state.available().is_none());
        state.begin_check();
        assert_eq!(state.checked(true, Ok(Some(r.clone())), &s), Next::None);
        assert_eq!(state.begin_download(false), Some(r.clone()));
        assert!(!state.begin_check());
        assert!(state.can_install(&s));

        s.skipped_version.clear();
        state = UpdateState::Checking;
        assert_eq!(state.checked(false, Ok(Some(r.clone())), &s), Next::Download);
        assert_eq!(state.begin_download(true), Some(r));
        assert!(state.can_install(&s));
        s.install_updates_automatically = false;
        assert!(!state.can_install(&s));
        s.install_updates_automatically = true;
        s.check_for_updates = false;
        assert!(!state.can_install(&s));
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn release_builds_ignore_local_update_fixtures() {
        assert!(test_dir().is_none());
        assert_eq!(first_check_secs(), 45);
    }

    #[test]
    fn checksum_lines_stay_out_of_the_summary() {
        // What packaging/release/publish.sh and virustotal.sh write: one PR, then heading lines.
        let body = "## What's Changed\n* Run as administrator and fullscreen games by @JoshuaSayo in https://github.com/x/y/pull/5\n\n\n**Full Changelog**: https://github.com/x/y/compare/v0.3.0...v0.4.0\n\n### Check your download\n#### `TabWheel.exe` SHA-256 `cd47` · [VirusTotal scan](https://www.virustotal.com/gui/file/cd47)\n#### VirusTotal at release time: TabWheel.exe: 0 of 70 engines flag it\n";
        assert_eq!(summarize(body), "Run as administrator and fullscreen games.");
    }
}
