//! settings.json, the error log, and where they live.
//!
//! The JSON layout matches the old C# version, so existing settings files keep working.

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct PinnedApp {
    pub path: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    pub sounds: bool,
    /// Accent colour of the highlighted slice, as #RRGGBB.
    pub accent: String,
    /// Wheel outer radius in DIPs (logical pixels).
    pub radius: f64,
    pub pinned: Vec<PinnedApp>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { sounds: true, accent: "#4FA3FF".into(), radius: 250.0, pinned: Vec::new() }
    }
}

/// `%AppData%\TabWheel` on Windows, `$XDG_CONFIG_HOME/tabwheel` (usually `~/.config/tabwheel`) on Linux.
pub fn folder() -> PathBuf {
    #[cfg(windows)]
    {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        base.join("TabWheel")
    }
    #[cfg(not(windows))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("tabwheel")
    }
}

pub fn file_path() -> PathBuf {
    folder().join("settings.json")
}

impl Settings {
    pub fn load() -> Settings {
        match std::fs::read_to_string(file_path()) {
            Ok(text) => {
                // Tolerate a UTF-8 BOM (Notepad likes to add one).
                let text = text.trim_start_matches('\u{feff}');
                serde_json::from_str(text).unwrap_or_else(|e| {
                    log_error(&format!("settings.json could not be read, using defaults: {e}"));
                    Settings::default()
                })
            }
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self) {
        let _ = std::fs::create_dir_all(folder());
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(file_path(), json);
        }
    }

    /// The accent colour as (r, g, b), falling back to the default blue.
    pub fn accent_rgb(&self) -> (u8, u8, u8) {
        parse_hex_color(&self.accent).unwrap_or((0x4F, 0xA3, 0xFF))
    }

    pub fn radius(&self) -> f32 {
        if self.radius.is_finite() {
            self.radius.clamp(120.0, 600.0) as f32
        } else {
            250.0
        }
    }
}

fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let h = s.trim().trim_start_matches('#');
    let h = match h.len() {
        6 => h,
        8 => &h[2..], // #AARRGGBB, like WPF accepts
        _ => return None,
    };
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// Append a line to error.log next to settings.json (and to stderr).
pub fn log_error(msg: &str) {
    eprintln!("tabwheel: {msg}");
    let _ = std::fs::create_dir_all(folder());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(folder().join("error.log")) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[unix {secs}] {msg}\n");
    }
}

/// Log panics instead of losing them: the app runs without a console.
pub fn install_panic_log() {
    std::panic::set_hook(Box::new(|info| {
        log_error(&format!("panic: {info}"));
    }));
}

/// Run `f`, logging and swallowing a panic. Losing the app mid-Alt+Tab would be worse than a glitch.
pub fn guard<R>(what: &str, f: impl FnOnce() -> R) -> Option<R> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(r) => Some(r),
        Err(_) => {
            log_error(&format!("recovered from a crash in {what}"));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_old_csharp_format() {
        let json = r##"{
          "Sounds": false,
          "Accent": "#FF8800",
          "Radius": 300,
          "Pinned": [ { "Path": "C:\\Program Files\\Mozilla Firefox\\firefox.exe", "Name": "Firefox" } ]
        }"##;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert!(!s.sounds);
        assert_eq!(s.accent_rgb(), (0xFF, 0x88, 0x00));
        assert_eq!(s.radius(), 300.0);
        assert_eq!(s.pinned[0].name, "Firefox");
        let back = serde_json::to_string(&s).unwrap();
        assert!(back.contains("\"Pinned\"") && back.contains("\"Path\""));
    }

    #[test]
    fn missing_fields_get_defaults() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert!(s.sounds);
        assert_eq!(s.accent_rgb(), (0x4F, 0xA3, 0xFF));
        assert_eq!(s.radius(), 250.0);
    }
}
