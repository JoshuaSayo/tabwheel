//! TabWheel: Alt+Tab, but it's a weapon wheel.
//!
//! Shared pieces live at the top level (the wheel, text, backdrop pixels, sounds, settings).
//! Everything that talks to the OS is in `win` (Windows 10/11) or `linux` (X11).

#![cfg_attr(windows, windows_subsystem = "windows")]

mod gfx;
mod session;
mod settings;
mod sounds;
mod text;
mod wheel;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod win;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("TabWheel runs on Windows and Linux (X11).");

/// The little wheel used for the tray icon, drawn in code so there's no icon file to ship.
pub fn tray_icon(size: u32) -> tiny_skia::Pixmap {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let s = size as f32 / 32.0;
    let ts = Transform::from_scale(s, s);
    let paint = |c: Color| Paint { shader: tiny_skia::Shader::SolidColor(c), anti_alias: true, ..Paint::default() };
    let disc = Color::from_rgba8(30, 32, 38, 255);
    if let Some(p) = PathBuilder::from_circle(16.0, 16.0, 15.0) {
        pm.fill_path(&p, &paint(disc), FillRule::Winding, ts, None);
    }
    // The highlighted slice, pointing up (-112.5 deg to -67.5 deg from 3 o'clock).
    let mut pb = PathBuilder::new();
    pb.move_to(16.0, 16.0);
    let steps = 12;
    for i in 0..=steps {
        let a = (-112.5f32 + 45.0 * i as f32 / steps as f32).to_radians();
        pb.line_to(16.0 + 15.0 * a.cos(), 16.0 + 15.0 * a.sin());
    }
    pb.close();
    if let Some(p) = pb.finish() {
        pm.fill_path(&p, &paint(Color::from_rgba8(0x4F, 0xA3, 0xFF, 255)), FillRule::Winding, ts, None);
    }
    if let Some(p) = PathBuilder::from_circle(16.0, 16.0, 6.0) {
        pm.fill_path(&p, &paint(disc), FillRule::Winding, ts, None);
    }
    if let Some(p) = PathBuilder::from_circle(16.0, 16.0, 15.0) {
        let stroke = Stroke { width: 1.5, ..Stroke::default() };
        pm.stroke_path(&p, &paint(Color::from_rgba8(255, 255, 255, 200)), &stroke, ts, None);
    }
    pm
}

fn main() {
    settings::install_panic_log();
    #[cfg(windows)]
    win::run();
    #[cfg(target_os = "linux")]
    linux::run();
}
