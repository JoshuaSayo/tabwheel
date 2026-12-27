//! Tray icon via StatusNotifierItem (KDE, XFCE, Cinnamon, MATE, and GNOME with the AppIndicator
//! extension). If nothing shows tray icons, the app still runs; `tabwheel --quit` stops it.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::Sender;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCmd {
    SetEnabled(bool),
    SetSounds(bool),
    SetAutostart(bool),
    OpenSettings,
    /// Open settings at the Updates section.
    ShowUpdate,
    /// "Update now" on the update notification.
    InstallUpdate(String),
    Exit,
}

pub struct Tray {
    pub enabled: bool,
    pub sounds: bool,
    pub autostart: bool,
    /// A newer version that's available.
    pub update: Option<String>,
    tx: Sender<TrayCmd>,
    wake: UnixStream,
}

impl Tray {
    fn send(&mut self, c: TrayCmd) {
        let _ = self.tx.send(c);
        let _ = self.wake.write(&[1]); // wake the main loop's poll()
    }
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "tabwheel".into()
    }
    fn title(&self) -> String {
        "TabWheel".into()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: "TabWheel".into(), description: "Alt+Tab weapon wheel".into(), ..Default::default() }
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [22u32, 32, 48, 64]
            .iter()
            .map(|&s| {
                let pm = crate::tray_icon(s);
                let mut data = Vec::with_capacity((s * s * 4) as usize);
                for p in pm.pixels() {
                    let c = p.demultiply();
                    data.extend_from_slice(&[c.alpha(), c.red(), c.green(), c.blue()]);
                }
                ksni::Icon { width: s as i32, height: s as i32, data }
            })
            .collect()
    }
    /// Left click on the icon.
    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        self.send(TrayCmd::OpenSettings);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let mut items: Vec<ksni::MenuItem<Self>> = vec![
            StandardItem { label: "Settings…".into(), activate: Box::new(|t: &mut Self, _| t.send(TrayCmd::OpenSettings)), ..Default::default() }.into(),
            MenuItem::Separator,
            CheckmarkItem {
                label: "Replace Alt+Tab".into(),
                checked: self.enabled,
                activate: Box::new(|t: &mut Self, _| {
                    t.enabled = !t.enabled;
                    let v = t.enabled;
                    t.send(TrayCmd::SetEnabled(v));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Click sounds".into(),
                checked: self.sounds,
                activate: Box::new(|t: &mut Self, _| {
                    t.sounds = !t.sounds;
                    let v = t.sounds;
                    t.send(TrayCmd::SetSounds(v));
                }),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Start at login".into(),
                checked: self.autostart,
                activate: Box::new(|t: &mut Self, _| {
                    t.autostart = !t.autostart;
                    let v = t.autostart;
                    t.send(TrayCmd::SetAutostart(v));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
        ];
        if let Some(v) = &self.update {
            items.push(
                StandardItem { label: format!("Update to {v}…"), activate: Box::new(|t: &mut Self, _| t.send(TrayCmd::ShowUpdate)), ..Default::default() }.into(),
            );
        }
        items.push(StandardItem { label: "Exit".into(), activate: Box::new(|t: &mut Self, _| t.send(TrayCmd::Exit)), ..Default::default() }.into());
        items
    }
}

/// Start the tray. Returns false if no tray host is available.
pub fn spawn(enabled: bool, sounds: bool, autostart: bool, tx: Sender<TrayCmd>, wake: UnixStream) -> Option<ksni::blocking::Handle<Tray>> {
    use ksni::blocking::TrayMethods;
    // X11 needs no activation token. Keep tray actions immediate on hosts that omit it.
    Tray { enabled, sounds, autostart, update: None, tx, wake }
        .xdg_token_timeout(std::time::Duration::ZERO)
        .spawn()
        .map_err(|e| crate::settings::log_error(&format!("no tray icon: {e}")))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ksni::{MenuItem, Tray as _};

    #[test]
    fn tray_clicks_dispatch_the_same_commands_with_or_without_a_token() {
        for token in [None, Some("session".to_owned())] {
            let (tx, rx) = std::sync::mpsc::channel();
            let (wake, _reader) = UnixStream::pair().unwrap();
            let mut tray = Tray { enabled: true, sounds: true, autostart: false, update: Some("0.6.0".into()), tx, wake };
            tray.activate(0, 0, token.clone());
            for item in tray.menu() {
                match item {
                    MenuItem::Standard(i) => (i.activate)(&mut tray, token.clone()),
                    MenuItem::Checkmark(i) => (i.activate)(&mut tray, token.clone()),
                    MenuItem::Separator => {}
                    _ => panic!("unexpected tray item"),
                }
            }
            assert_eq!(rx.try_iter().collect::<Vec<_>>(), [
                TrayCmd::OpenSettings, TrayCmd::OpenSettings, TrayCmd::SetEnabled(false),
                TrayCmd::SetSounds(false), TrayCmd::SetAutostart(true), TrayCmd::ShowUpdate, TrayCmd::Exit,
            ]);
        }
    }
}
