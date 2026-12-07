//! Text for the wheel: system fonts rasterised with ab_glyph and blended into a tiny-skia pixmap.
//!
//! Fonts are loaded from the system at startup (Segoe UI on Windows, the desktop's sans-serif on
//! Linux), so the binary doesn't carry any.

use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont, VariableFont};
use std::collections::HashMap;
use tiny_skia::Pixmap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

impl Weight {
    fn wght(self) -> f32 {
        match self {
            Weight::Regular => 400.0,
            Weight::Semibold => 600.0,
            Weight::Bold => 700.0,
        }
    }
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
    pub fn fade(self, k: f32) -> Rgba {
        Rgba { a: self.a * k, ..self }
    }
}

/// A rasterised glyph: coverage mask and its offset from the pen position on the baseline.
struct Glyph {
    x: i32,
    y: i32,
    w: usize,
    h: usize,
    mask: Vec<u8>,
}

pub struct Fonts {
    fonts: [Option<FontVec>; 3],
    cache: HashMap<(u8, u16, u32), Option<Glyph>>,
}

impl Fonts {
    pub fn load() -> Fonts {
        let mut fonts: [Option<FontVec>; 3] = [None, None, None];
        for (i, w) in [Weight::Regular, Weight::Semibold, Weight::Bold].into_iter().enumerate() {
            for path in candidates(w) {
                let Ok(bytes) = std::fs::read(&path) else { continue };
                let Ok(mut f) = FontVec::try_from_vec(bytes) else { continue };
                // Variable fonts (Segoe UI Variable, many Linux defaults): pick the weight.
                f.set_variation(b"wght", w.wght());
                f.set_variation(b"opsz", if w == Weight::Regular { 10.5 } else { 36.0 });
                fonts[i] = Some(f);
                break;
            }
        }
        if fonts.iter().all(|f| f.is_none()) {
            crate::settings::log_error("no usable system font found; the wheel will have no labels");
        }
        Fonts { fonts, cache: HashMap::new() }
    }

    /// The font for a weight, falling back to any weight we did find.
    fn font(&self, w: Weight) -> Option<(&FontVec, u8)> {
        pick(&self.fonts, w)
    }

    /// ab_glyph scales by ascent-to-descent height; WPF and CSS sizes are the em size.
    fn scale(f: &FontVec, px: f32) -> PxScale {
        let upem = f.units_per_em().unwrap_or(1000.0);
        PxScale::from(px * f.height_unscaled() / upem)
    }

    /// Height of one line, like WPF's FormattedText.Height for a single line.
    pub fn line_height(&self, w: Weight, px: f32) -> f32 {
        match self.font(w) {
            Some((f, _)) => {
                let s = f.as_scaled(Self::scale(f, px));
                s.ascent() - s.descent() + s.line_gap()
            }
            None => px * 1.33,
        }
    }

    pub fn width(&self, w: Weight, px: f32, s: &str) -> f32 {
        let Some((f, _)) = self.font(w) else { return 0.0 };
        let sf = f.as_scaled(Self::scale(f, px));
        let mut x = 0.0;
        let mut prev: Option<GlyphId> = None;
        for c in s.chars() {
            let id = sf.glyph_id(c);
            if let Some(p) = prev {
                x += sf.kern(p, id);
            }
            x += sf.h_advance(id);
            prev = Some(id);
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
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, pm: &mut Pixmap, w: Weight, px: f32, s: &str, x: f32, y: f32, color: Rgba) {
        if color.a <= 0.0 || px < 1.0 {
            return;
        }
        let Some((f, fi)) = pick(&self.fonts, w) else { return };
        let cache = &mut self.cache;
        let scale = Self::scale(f, px);
        let sf = f.as_scaled(scale);
        let baseline = (y + sf.ascent()).round() as i32;
        let key_px = (px * 4.0).round() as u32;
        if cache.len() > 4000 {
            cache.clear();
        }
        let mut pen = x;
        let mut prev: Option<GlyphId> = None;
        for c in s.chars() {
            let id = sf.glyph_id(c);
            if let Some(p) = prev {
                pen += sf.kern(p, id);
            }
            prev = Some(id);
            let glyph = cache.entry((fi, id.0, key_px)).or_insert_with(|| rasterize(f, id, scale));
            if let Some(g) = glyph {
                blend_mask(pm, pen.round() as i32 + g.x, baseline + g.y, g.w, g.h, &g.mask, color);
            }
            pen += sf.h_advance(id);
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

    pub fn wrap(&self, w: Weight, px: f32, s: &str, max_w: f32, max_lines: usize) -> Vec<String> {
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
                    let last = out.pop().unwrap() + " " + &words[wi..].join(" ");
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

/// The font for a weight, falling back to any weight we did find.
fn pick(fonts: &[Option<FontVec>; 3], w: Weight) -> Option<(&FontVec, u8)> {
    let i = w as usize;
    if let Some(f) = &fonts[i] {
        return Some((f, i as u8));
    }
    fonts.iter().enumerate().find_map(|(j, f)| f.as_ref().map(|f| (f, j as u8)))
}

fn rasterize(f: &FontVec, id: GlyphId, scale: PxScale) -> Option<Glyph> {
    let outlined = f.outline_glyph(id.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0)))?;
    let b = outlined.px_bounds();
    let (w, h) = (b.width() as usize, b.height() as usize);
    if w == 0 || h == 0 {
        return None;
    }
    let mut mask = vec![0u8; w * h];
    outlined.draw(|x, y, c| {
        let i = y as usize * w + x as usize;
        if i < mask.len() {
            mask[i] = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
    Some(Glyph { x: b.min.x as i32, y: b.min.y as i32, w, h, mask })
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
        Weight::Regular => &["SegUIVar.ttf", "segoeui.ttf", "arial.ttf"],
        Weight::Semibold => &["SegUIVar.ttf", "seguisb.ttf", "segoeui.ttf", "arial.ttf"],
        Weight::Bold => &["SegUIVar.ttf", "segoeuib.ttf", "arialbd.ttf"],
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
            // TrueType/OpenType only (not .pcf bitmap fonts).
            if p.ends_with(".ttf") || p.ends_with(".otf") || p.ends_with(".ttc") {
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
