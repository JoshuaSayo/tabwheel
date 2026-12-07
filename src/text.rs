//! Text for the wheel: system fonts rasterised with fontdue and blended into a tiny-skia pixmap.
//!
//! Fonts are loaded from the system at startup (Segoe UI on Windows, the desktop's sans-serif on
//! Linux), so the binary doesn't carry any.

use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

/// Straight (not premultiplied) colour with 0..1 alpha.
#[derive(Clone, Copy, Debug)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f32,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: f32) -> Rgba {
        Rgba { r, g, b, a }
    }
    pub fn with_alpha(self, a: f32) -> Rgba {
        Rgba { a, ..self }
    }
    pub fn fade(self, k: f32) -> Rgba {
        Rgba { a: self.a * k, ..self }
    }
}

pub struct Fonts {
    fonts: [Option<Font>; 3],
    cache: HashMap<(u8, char, u32), (Metrics, Vec<u8>)>,
}

impl Fonts {
    pub fn load() -> Fonts {
        let mut fonts: [Option<Font>; 3] = [None, None, None];
        for (i, w) in [Weight::Regular, Weight::Semibold, Weight::Bold].into_iter().enumerate() {
            for path in candidates(w) {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(f) = Font::from_bytes(bytes, FontSettings { scale: 40.0, ..FontSettings::default() }) {
                        fonts[i] = Some(f);
                        break;
                    }
                }
            }
        }
        // Fall back to whatever weight we did find.
        let any = fonts.iter().position(|f| f.is_some());
        if let Some(any) = any {
            for i in 0..3 {
                if fonts[i].is_none() {
                    fonts[i] = fonts[any].clone();
                }
            }
        } else {
            crate::settings::log_error("no usable system font found; the wheel will have no labels");
        }
        Fonts { fonts, cache: HashMap::new() }
    }

    fn font(&self, w: Weight) -> Option<&Font> {
        self.fonts[w as usize].as_ref()
    }

    /// Height of one line, like WPF's FormattedText.Height for a single line.
    pub fn line_height(&self, w: Weight, px: f32) -> f32 {
        self.font(w)
            .and_then(|f| f.horizontal_line_metrics(px))
            .map(|m| m.new_line_size)
            .unwrap_or(px * 1.33)
    }

    fn ascent(&self, w: Weight, px: f32) -> f32 {
        self.font(w).and_then(|f| f.horizontal_line_metrics(px)).map(|m| m.ascent).unwrap_or(px)
    }

    pub fn width(&self, w: Weight, px: f32, s: &str) -> f32 {
        let Some(f) = self.font(w) else { return 0.0 };
        let mut x = 0.0;
        let mut prev: Option<char> = None;
        for c in s.chars() {
            if let Some(p) = prev {
                x += f.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            x += f.metrics(c, px).advance_width;
            prev = Some(c);
        }
        x
    }

    /// `s` cut down with an ellipsis so it fits in `max_w`.
    pub fn ellipsize(&self, w: Weight, px: f32, s: &str, max_w: f32) -> String {
        if self.width(w, px, s) <= max_w {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let mut n = chars.len();
        while n > 0 {
            n -= 1;
            let t: String = chars[..n].iter().collect::<String>().trim_end().to_string() + "…";
            if self.width(w, px, &t) <= max_w {
                return t;
            }
        }
        "…".into()
    }

    /// Draw one line with its top-left at (x, y), in pixmap pixels.
    pub fn draw(&mut self, pm: &mut Pixmap, w: Weight, px: f32, s: &str, x: f32, y: f32, color: Rgba) {
        if color.a <= 0.0 || self.font(w).is_none() || px < 1.0 {
            return;
        }
        let key_px = (px * 4.0).round() as u32;
        let baseline = (y + self.ascent(w, px)).round();
        let mut pen = x;
        let mut prev: Option<char> = None;
        let chars: Vec<char> = s.chars().collect();
        if self.cache.len() > 4000 {
            self.cache.clear();
        }
        for c in chars {
            let font = self.fonts[w as usize].as_ref().unwrap();
            if let Some(p) = prev {
                pen += font.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            prev = Some(c);
            let entry = self.cache.entry((w as u8, c, key_px)).or_insert_with(|| font.rasterize(c, px));
            let (m, bitmap) = (&entry.0, &entry.1);
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (baseline - m.height as f32 - m.ymin as f32) as i32;
            blend_mask(pm, gx, gy, m.width, m.height, bitmap, color);
            pen += m.advance_width;
        }
    }

    /// Draw text centred in a box `max_w` wide whose top is at `y`, wrapping onto at most
    /// `max_lines` lines and ending with an ellipsis if it still doesn't fit.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_centered(&mut self, pm: &mut Pixmap, w: Weight, px: f32, s: &str, cx: f32, y: f32, max_w: f32, max_lines: usize, color: Rgba) {
        let lh = self.line_height(w, px);
        let lines = self.wrap(w, px, s, max_w, max_lines.max(1));
        for (i, line) in lines.iter().enumerate() {
            let lw = self.width(w, px, line);
            self.draw(pm, w, px, line, cx - lw / 2.0, y + i as f32 * lh, color);
        }
    }

    fn wrap(&self, w: Weight, px: f32, s: &str, max_w: f32, max_lines: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let paragraphs: Vec<&str> = s.split('\n').collect();
        'outer: for (pi, para) in paragraphs.iter().enumerate() {
            let mut line = String::new();
            let words: Vec<&str> = para.split(' ').collect();
            for (wi, word) in words.iter().enumerate() {
                let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if self.width(w, px, &candidate) <= max_w || line.is_empty() {
                    line = candidate;
                    continue;
                }
                out.push(std::mem::take(&mut line));
                if out.len() == max_lines {
                    // Out of room: ellipsize the last line with the rest of the text.
                    let rest: Vec<&str> = words[wi..].to_vec();
                    let last = out.pop().unwrap() + " " + &rest.join(" ");
                    out.push(self.ellipsize(w, px, &last, max_w));
                    break 'outer;
                }
                line = word.to_string();
            }
            out.push(self.ellipsize(w, px, &line, max_w));
            if out.len() == max_lines {
                if pi + 1 < paragraphs.len() {
                    let last = out.pop().unwrap();
                    out.push(self.ellipsize(w, px, &(last + "…"), max_w));
                }
                break;
            }
        }
        out
    }
}

/// Blend an 8-bit coverage mask of `color` into a premultiplied RGBA pixmap.
fn blend_mask(pm: &mut Pixmap, x: i32, y: i32, w: usize, h: usize, mask: &[u8], color: Rgba) {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    let ca = (color.a.clamp(0.0, 1.0) * 255.0) as u32;
    for row in 0..h as i32 {
        let py = y + row;
        if py < 0 || py >= ph {
            continue;
        }
        for col in 0..w as i32 {
            let px = x + col;
            if px < 0 || px >= pw {
                continue;
            }
            let cov = mask[(row as usize) * w + col as usize] as u32;
            if cov == 0 {
                continue;
            }
            let sa = cov * ca / 255;
            if sa == 0 {
                continue;
            }
            let i = ((py * pw + px) * 4) as usize;
            let ia = 255 - sa;
            let d = &mut data[i..i + 4];
            d[0] = ((color.r as u32 * sa) / 255 + (d[0] as u32 * ia) / 255).min(255) as u8;
            d[1] = ((color.g as u32 * sa) / 255 + (d[1] as u32 * ia) / 255).min(255) as u8;
            d[2] = ((color.b as u32 * sa) / 255 + (d[2] as u32 * ia) / 255).min(255) as u8;
            d[3] = (sa + (d[3] as u32 * ia) / 255).min(255) as u8;
        }
    }
}

#[cfg(windows)]
fn candidates(w: Weight) -> Vec<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let names: &[&str] = match w {
        Weight::Regular => &["segoeui.ttf", "arial.ttf"],
        Weight::Semibold => &["seguisb.ttf", "segoeui.ttf", "arial.ttf"],
        Weight::Bold => &["segoeuib.ttf", "arialbd.ttf"],
    };
    names.iter().map(|n| dir.join(n)).collect()
}

#[cfg(not(windows))]
fn candidates(w: Weight) -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut v = Vec::new();
    // Ask fontconfig for the desktop's sans-serif first.
    let pattern = match w {
        Weight::Regular => "sans-serif:weight=regular",
        Weight::Semibold => "sans-serif:weight=semibold",
        Weight::Bold => "sans-serif:weight=bold",
    };
    if let Ok(out) = std::process::Command::new("fc-match").args(["-f", "%{file}", pattern]).output() {
        if out.status.success() {
            let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
            // fontdue reads TrueType/OpenType but not variable-font instances or .pcf bitmaps.
            if p.ends_with(".ttf") || p.ends_with(".otf") {
                v.push(PathBuf::from(p));
            }
        }
    }
    let fallbacks: &[&str] = match w {
        Weight::Regular => &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
        ],
        Weight::Semibold | Weight::Bold => &[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
        ],
    };
    v.extend(fallbacks.iter().map(PathBuf::from));
    v
}
