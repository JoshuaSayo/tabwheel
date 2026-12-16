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

/// What happens to the screen behind the wheel.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// Blurred and grayscale (the classic look).
    #[default]
    Gray,
    /// Blurred, keeping the colours.
    Color,
    /// Darkened, not blurred.
    Dim,
    /// Left as it is.
    Clear,
}

/// How the wheel appears.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Animation {
    /// Grows in with a little overshoot.
    #[default]
    Pop,
    /// Fades in at full size.
    Fade,
    /// Zooms in from small.
    Zoom,
    /// The slices swirl into place.
    Spin,
    /// Appears instantly.
    None,
}

/// How the highlight moves between slices.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Highlight {
    #[default]
    Slide,
    Snap,
}

/// Bump to show the welcome screen again to everyone (e.g. after adding important settings).
pub const SETUP_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    #[serde(deserialize_with = "lenient_true")]
    pub sounds: bool,
    /// Click sound volume, 0-100.
    #[serde(deserialize_with = "lenient")]
    pub volume: u32,
    /// Accent colour of the highlighted slice, as #RRGGBB.
    #[serde(deserialize_with = "read_accent")]
    pub accent: String,
    /// Wheel outer radius in DIPs (logical pixels).
    #[serde(deserialize_with = "read_radius")]
    pub radius: f64,
    /// "Replace Alt+Tab": off gives the system switcher back.
    #[serde(deserialize_with = "lenient")]
    pub enabled: bool,
    #[serde(deserialize_with = "lenient")]
    pub background: Background,
    #[serde(deserialize_with = "lenient")]
    pub animation: Animation,
    /// Multiplier for every animation, 0.5 (slow) to 2 (fast).
    #[serde(deserialize_with = "lenient")]
    pub animation_speed: f64,
    #[serde(deserialize_with = "lenient")]
    pub highlight: Highlight,
    /// Mouse sensitivity for picking a slice, 0.5 to 2.
    #[serde(deserialize_with = "lenient")]
    pub sensitivity: f64,
    /// Look for a new version on GitHub once a day.
    #[serde(deserialize_with = "lenient")]
    pub check_for_updates: bool,
    /// Install new versions without asking first.
    #[serde(deserialize_with = "lenient")]
    pub install_updates_automatically: bool,
    /// A version the user chose to skip ("1.2.3"), or empty.
    #[serde(deserialize_with = "lenient")]
    pub skipped_version: String,
    /// The welcome screen version last seen (see [`SETUP_VERSION`]).
    #[serde(deserialize_with = "lenient")]
    pub setup_done: u32,
    /// Windows: run an administrator copy (started by a scheduled task) so the wheel also works
    /// while an app that runs as administrator is in front.
    #[serde(deserialize_with = "lenient")]
    pub run_as_admin: bool,
    /// Windows: minimize a game in exclusive fullscreen before showing the wheel, since nothing
    /// can draw over it. Off: draw over it anyway (fine for borderless and most modern games).
    #[serde(deserialize_with = "lenient_true")]
    pub fullscreen_games: bool,
    #[serde(deserialize_with = "read_pins")]
    pub pinned: Vec<PinnedApp>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            sounds: true,
            volume: 100,
            accent: "#4FA3FF".into(),
            radius: 250.0,
            enabled: true,
            background: Background::Gray,
            animation: Animation::Pop,
            animation_speed: 1.0,
            highlight: Highlight::Slide,
            sensitivity: 1.0,
            check_for_updates: true,
            install_updates_automatically: false,
            skipped_version: String::new(),
            setup_done: 0,
            run_as_admin: false,
            fullscreen_games: true,
            pinned: Vec::new(),
        }
    }
}

fn read_accent<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value.as_str().filter(|s| parse_hex_color(s).is_some()).map(str::to_owned).unwrap_or_else(|| Settings::default().accent))
}

fn read_radius<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value.as_f64().unwrap_or_else(|| Settings::default().radius))
}

fn read_pins<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<PinnedApp>, D::Error> {
    let entries: Vec<serde_json::Value> = lenient(d)?;
    Ok(entries.into_iter()
        .filter_map(|entry| PinnedApp::deserialize(entry).ok())
        .filter(|pin| !pin.path.trim().is_empty())
        .collect())
}

/// Like [`lenient`], for a flag that's on unless the file says otherwise.
fn lenient_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_bool().unwrap_or(true))
}

/// Use the default for a value of the wrong type instead of throwing the whole file away.
fn lenient<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let v = serde_json::Value::deserialize(d)?;
    Ok(T::deserialize(v).unwrap_or_default())
}

/// `%AppData%\TabWheel` on Windows, `$XDG_CONFIG_HOME/tabwheel` (usually `~/.config/tabwheel`) on Linux.
pub fn folder() -> PathBuf {
    // For testing a copy without touching your real settings.
    if let Some(dir) = std::env::var_os("TABWHEEL_CONFIG_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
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
            // Write a temp file and rename it over, so a crash can't leave half a file.
            let tmp = folder().join("settings.json.tmp");
            if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, file_path()).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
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

    pub fn animation_speed(&self) -> f32 {
        clamp_or(self.animation_speed, 0.25, 4.0, 1.0)
    }

    pub fn sensitivity(&self) -> f32 {
        clamp_or(self.sensitivity, 0.25, 4.0, 1.0)
    }

    pub fn needs_setup(&self) -> bool {
        self.setup_done < SETUP_VERSION
    }
}

fn clamp_or(v: f64, lo: f64, hi: f64, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v.clamp(lo, hi) as f32
    } else {
        fallback
    }
}

fn parse_hex_color(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim();
    let h = s.strip_prefix('#').unwrap_or(s);
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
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
        assert!(s.sounds && s.enabled && s.check_for_updates && !s.install_updates_automatically);
        assert_eq!(s.accent_rgb(), (0x4F, 0xA3, 0xFF));
        assert_eq!(s.radius(), 250.0);
        assert_eq!((s.animation, s.background, s.highlight), (Animation::Pop, Background::Gray, Highlight::Slide));
        assert!(s.needs_setup());
        assert!(s.fullscreen_games && !s.run_as_admin);
    }

    #[test]
    fn bad_fields_keep_valid_pins_and_preferences() {
        let s: Settings = serde_json::from_str(r#"{
            "Sounds":null, "Accent":42, "Radius":"large", "CheckForUpdates":false,
            "Pinned":[null, {"Path":5}, {}, {"Path":"app.exe","Name":"App"}]
        }"#).unwrap();
        assert!(s.sounds && !s.check_for_updates);
        assert_eq!(s.radius(), 250.0);
        assert_eq!(s.accent, Settings::default().accent);
        assert_eq!(s.pinned.len(), 1);
        assert_eq!(s.pinned[0].path, "app.exe");
    }

    #[test]
    fn only_hex_digits_are_valid_including_the_optional_alpha() {
        assert_eq!(parse_hex_color("#AAff8844"), Some((255, 136, 68)));
        assert_eq!(parse_hex_color("#zzff8844"), None);
        assert_eq!(parse_hex_color("#€12345"), None);
    }

    #[test]
    fn bad_values_fall_back_one_field_at_a_time() {
        let s: Settings = serde_json::from_str(r##"{"Animation":"Wobble","Volume":"loud","AnimationSpeed":0,"Accent":"#FF0000","Background":"Dim","FullscreenGames":"yes","RunAsAdmin":1}"##).unwrap();
        assert!(s.fullscreen_games && !s.run_as_admin);
        assert_eq!(s.animation, Animation::Pop);
        assert_eq!(s.volume, 0); // wrong type: u32's default
        assert_eq!(s.animation_speed(), 1.0);
        assert_eq!(s.accent_rgb(), (255, 0, 0));
        assert_eq!(s.background, Background::Dim);
        let back = serde_json::to_string(&s).unwrap();
        assert!(back.contains("\"Background\":\"Dim\"") && back.contains("\"Animation\":\"Pop\""));
    }
}
