//! Installed apps (.desktop files): friendly names and icons, plus "start at login".

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    icon: Option<String>,
}

#[derive(Default)]
pub struct AppIndex {
    loaded: bool,
    by_key: HashMap<String, Entry>,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn data_dirs() -> Vec<PathBuf> {
    let mut v = vec![std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".local/share"))];
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').map(PathBuf::from));
    v.push(home().join(".local/share/flatpak/exports/share"));
    v.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    v.push(PathBuf::from("/var/lib/snapd/desktop"));
    v.dedup();
    v
}

fn basename(s: &str) -> String {
    Path::new(s).file_name().map(|f| f.to_string_lossy().to_lowercase()).unwrap_or_default()
}

impl AppIndex {
    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        // Earlier directories win (user overrides system), so walk them in reverse and overwrite.
        for dir in data_dirs().iter().rev() {
            let Ok(rd) = std::fs::read_dir(dir.join("applications")) else { continue };
            for f in rd.flatten() {
                let path = f.path();
                if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                self.add(&path, &text);
            }
        }
    }

    fn add(&mut self, path: &Path, text: &str) {
        let (mut name, mut icon, mut exec, mut wm_class) = (None, None, None, None);
        let mut in_entry = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_entry = line == "[Desktop Entry]";
                continue;
            }
            if !in_entry {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "Name" => name = Some(v.trim().to_string()),
                "Icon" => icon = Some(v.trim().to_string()),
                "Exec" => exec = Some(v.trim().to_string()),
                "StartupWMClass" => wm_class = Some(v.trim().to_lowercase()),
                _ => {}
            }
        }
        let Some(name) = name else { return };
        let entry = Entry { name, icon };
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut keys = vec![stem.clone()];
        if let Some(last) = stem.rsplit('.').next() {
            keys.push(last.to_string()); // org.gnome.Nautilus -> nautilus
        }
        if let Some(c) = wm_class {
            keys.push(c);
        }
        if let Some(e) = exec {
            // First real word of Exec, skipping "env VAR=x" prefixes.
            let cmd = e.split_whitespace().find(|w| *w != "env" && !w.contains('=')).unwrap_or("");
            keys.push(basename(cmd.trim_matches('"')));
        }
        for k in keys.into_iter().filter(|k| !k.is_empty()) {
            self.by_key.insert(k, entry.clone());
        }
    }

    fn find(&mut self, instance: &str, class: &str, exe: Option<&str>) -> Option<Entry> {
        self.load();
        let keys = [class.to_lowercase(), instance.to_lowercase(), exe.map(basename).unwrap_or_default()];
        keys.iter().filter(|k| !k.is_empty()).find_map(|k| self.by_key.get(k).cloned())
    }

    /// The app's friendly name ("Files" rather than "org.gnome.Nautilus").
    pub fn name(&mut self, instance: &str, class: &str, exe: Option<&str>) -> Option<String> {
        self.find(instance, class, exe).map(|e| e.name).filter(|n| n.chars().count() <= 28)
    }

    pub fn icon_for_class(&mut self, instance: &str, class: &str, exe: Option<&str>) -> Option<tiny_skia::Pixmap> {
        let icon = self.find(instance, class, exe)?.icon?;
        load_icon(&icon)
    }

    pub fn icon_for_exe(&mut self, exe: &str) -> Option<tiny_skia::Pixmap> {
        self.icon_for_class("", "", Some(exe))
    }
}

/// Find a PNG for an icon name in the usual theme folders (SVG-only icons get the letter tile).
fn load_icon(name: &str) -> Option<tiny_skia::Pixmap> {
    let try_png = |p: &Path| std::fs::read(p).ok().and_then(|d| tiny_skia::Pixmap::decode_png(&d).ok());
    if name.starts_with('/') {
        return try_png(Path::new(name));
    }
    let mut roots = vec![home().join(".icons")];
    roots.extend(data_dirs().into_iter().map(|d| d.join("icons")));
    let themes = ["hicolor", "Adwaita", "breeze", "Papirus", "Yaru", "elementary", "gnome"];
    let sizes = ["48x48", "64x64", "96x96", "128x128", "256x256", "32x32", "512x512"];
    for root in &roots {
        for theme in themes {
            for size in sizes {
                if let Some(pm) = try_png(&root.join(theme).join(size).join("apps").join(format!("{name}.png"))) {
                    return Some(pm);
                }
            }
        }
    }
    try_png(&PathBuf::from(format!("/usr/share/pixmaps/{name}.png")))
}

// ---------- start at login ----------

fn autostart_file() -> PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| home().join(".config"));
    config.join("autostart").join("tabwheel.desktop")
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

pub fn set_autostart(on: bool) {
    let path = autostart_file();
    if !on {
        let _ = std::fs::remove_file(path);
        return;
    }
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "tabwheel".into());
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=TabWheel\nComment=Alt+Tab, but it's a weapon wheel\nExec=\"{exe}\"\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    );
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_file_keys() {
        let mut idx = AppIndex { loaded: true, ..Default::default() };
        idx.add(
            Path::new("/usr/share/applications/org.gnome.Nautilus.desktop"),
            "[Desktop Entry]\nName=Files\nExec=nautilus --new-window %U\nIcon=org.gnome.Nautilus\n[Desktop Action new]\nName=New Window\n",
        );
        idx.add(Path::new("/x/code.desktop"), "[Desktop Entry]\nName=Visual Studio Code\nExec=env FOO=1 /usr/share/code/code %F\nStartupWMClass=Code\n");
        assert_eq!(idx.name("org.gnome.Nautilus", "org.gnome.Nautilus", None).as_deref(), Some("Files"));
        assert_eq!(idx.name("nautilus", "", None).as_deref(), Some("Files"));
        assert_eq!(idx.name("code", "Code", None).as_deref(), Some("Visual Studio Code"));
        assert_eq!(idx.name("", "", Some("/usr/share/code/code")).as_deref(), Some("Visual Studio Code"));
    }
}
