//! Pixel work shared by both platforms: the frozen, blurred, grayscale backdrop and compositing
//! the wheel on top of it.
//!
//! Frames are 32-bit `0x00RRGGBB` pixels (BGRX in memory), which is what both a Windows DIB section
//! and an X11 24-bit ZPixmap use, so a frame can be shown without converting it.

use crate::settings::Background;
use tiny_skia::Pixmap;

/// A screen-sized image of `0x00RRGGBB` pixels.
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

impl Frame {
    pub fn new(w: usize, h: usize) -> Frame {
        Frame { w, h, px: vec![0; w * h] }
    }
}

/// Integer rectangle (x, y, w, h).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    #[cfg_attr(windows, allow(dead_code))]
    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.right() && py < self.bottom()
    }
    pub fn center(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }
    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = self.right().min(o.right());
        let y1 = self.bottom().min(o.bottom());
        (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8)
}

/// Run `f(first_row, rows)` over horizontal bands of `px` in parallel.
fn par_rows<F>(px: &mut [u32], w: usize, f: F)
where
    F: Fn(usize, &mut [u32]) + Sync,
{
    let h = px.len().checked_div(w).unwrap_or(0);
    let n = threads().min(h.max(1));
    if n <= 1 || h < 64 {
        f(0, px);
        return;
    }
    let band = h.div_ceil(n);
    std::thread::scope(|s| {
        for (i, chunk) in px.chunks_mut(band * w).enumerate() {
            let f = &f;
            s.spawn(move || f(i * band, chunk));
        }
    });
}

/// The backdrop the screen fades to, in the given style. For the blurred styles this is the classic
/// trick: shrink to about 360 pixels wide, blur that, dim it, and stretch it back up.
pub fn frosted(shot: &Frame, dpi_scale: f32, style: Background) -> Frame {
    match style {
        Background::Clear => Frame { w: shot.w, h: shot.h, px: shot.px.clone() },
        Background::Dim => {
            let mut out = Frame { w: shot.w, h: shot.h, px: shot.px.clone() };
            let w = out.w.max(1);
            par_rows(&mut out.px, w, |_, rows| {
                for p in rows.iter_mut() {
                    *p = mix(*p, DIM_COLOR, 150);
                }
            });
            out
        }
        Background::Gray => blurred(shot, dpi_scale, false),
        Background::Color => blurred(shot, dpi_scale, true),
    }
}

/// #050608: the near-black the backdrop is dimmed towards.
const DIM_COLOR: u32 = 0x05_06_08;

fn blurred(shot: &Frame, dpi_scale: f32, color: bool) -> Frame {
    let (w, h) = (shot.w.max(1), shot.h.max(1));
    if shot.px.len() < w * h {
        return Frame::new(w, h);
    }
    // Work on a small copy, about 360 pixels wide (like the WPF version did).
    let s = (360.0 / w as f32).min(1.0);
    let sw = ((w as f32 * s).round() as usize).max(1);
    let sh = ((h as f32 * s).round() as usize).max(1);

    // Box-average down to sw x sh: one channel (luma) for gray, three for colour.
    let chans = if color { 3 } else { 1 };
    let mut small = vec![vec![0f32; sw * sh]; chans];
    for sy in 0..sh {
        let y0 = sy * h / sh;
        let y1 = ((sy + 1) * h / sh).max(y0 + 1).min(h);
        for sx in 0..sw {
            let x0 = sx * w / sw;
            let x1 = ((sx + 1) * w / sw).max(x0 + 1).min(w);
            // Sample a sparse grid inside the box: plenty for something we're about to blur.
            let stepy = ((y1 - y0) / 4).max(1);
            let stepx = ((x1 - x0) / 4).max(1);
            let (mut acc, mut cnt) = ([0u32; 3], 0u32);
            let mut y = y0;
            while y < y1 {
                let row = &shot.px[y * shot.w..];
                let mut x = x0;
                while x < x1 {
                    let p = row[x];
                    let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
                    if color {
                        acc[0] += r;
                        acc[1] += g;
                        acc[2] += b;
                    } else {
                        acc[0] += (r * 77 + g * 150 + b * 29) >> 8;
                    }
                    cnt += 1;
                    x += stepx;
                }
                y += stepy;
            }
            for (c, ch) in small.iter_mut().enumerate() {
                ch[sy * sw + sx] = acc[c] as f32 / cnt.max(1) as f32;
            }
        }
    }

    // Blur: a 22-DIP Gaussian on the full-size screen is roughly this on the small copy.
    let sigma_small = 22.0 / 2.2 * dpi_scale * s;
    let radius = (sigma_small * 0.9).round().clamp(1.0, 20.0) as usize;
    for ch in small.iter_mut() {
        for _ in 0..3 {
            box_blur(ch, sw, sh, radius);
        }
    }

    // Dim: #050608 at 0x78 alpha, baked in.
    const DIM_A: f32 = 0x78 as f32 / 255.0;
    let dim = |v: f32, d: u32| (v * (1.0 - DIM_A) + d as f32 * DIM_A).round().clamp(0.0, 255.0) as u32;
    let packed: Vec<u32> = (0..sw * sh)
        .map(|i| {
            if color {
                (dim(small[0][i], 5) << 16) | (dim(small[1][i], 6) << 8) | dim(small[2][i], 8)
            } else {
                dim(small[0][i], 6) * 0x010101
            }
        })
        .collect();

    // Stretch back up with bilinear filtering.
    let mut out = Frame::new(w, h);
    let fx = sw as f32 / w as f32;
    let fy = sh as f32 / h as f32;
    let xs: Vec<(usize, usize, u32)> = (0..w)
        .map(|x| {
            let sx = ((x as f32 + 0.5) * fx - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            (x0, x1, ((sx - x0 as f32) * 256.0) as u32)
        })
        .collect();
    par_rows(&mut out.px, w, |first, rows| {
        for (i, row) in rows.chunks_mut(w).enumerate() {
            let y = first + i;
            let sy = ((y as f32 + 0.5) * fy - 0.5).clamp(0.0, (sh - 1) as f32);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(sh - 1);
            let wy = ((sy - y0 as f32) * 256.0) as u32;
            let r0 = &packed[y0 * sw..y0 * sw + sw];
            let r1 = &packed[y1 * sw..y1 * sw + sw];
            for (x, o) in row.iter_mut().enumerate() {
                let (x0, x1, wx) = xs[x];
                *o = mix(mix(r0[x0], r0[x1], wx), mix(r1[x0], r1[x1], wx), wy);
            }
        }
    });
    out
}

fn box_blur(v: &mut [f32], w: usize, h: usize, r: usize) {
    let mut tmp = vec![0f32; v.len()];
    let norm = 1.0 / (2 * r + 1) as f32;
    // Horizontal.
    for y in 0..h {
        let row = &v[y * w..y * w + w];
        let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize];
        let mut acc: f32 = (-(r as isize)..=r as isize).map(at).sum();
        for x in 0..w {
            tmp[y * w + x] = acc * norm;
            acc += at(x as isize + r as isize + 1) - at(x as isize - r as isize);
        }
    }
    // Vertical.
    for x in 0..w {
        let at = |i: isize| tmp[i.clamp(0, h as isize - 1) as usize * w + x];
        let mut acc: f32 = (-(r as isize)..=r as isize).map(at).sum();
        for y in 0..h {
            v[y * w + x] = acc * norm;
            acc += at(y as isize + r as isize + 1) - at(y as isize - r as isize);
        }
    }
}

/// `dst = sharp * (1 - t) + frosted * t`, t in 0..=256. Whole frame, in parallel.
pub fn blend_into(dst: &mut [u32], sharp: &[u32], frosted: &[u32], w: usize, t: u32) {
    let t = t.min(256);
    if t == 0 {
        dst.copy_from_slice(sharp);
        return;
    }
    if t == 256 {
        dst.copy_from_slice(frosted);
        return;
    }
    par_rows(dst, w, |first, rows| {
        let off = first * w;
        let s = &sharp[off..off + rows.len()];
        let f = &frosted[off..off + rows.len()];
        for ((o, &a), &b) in rows.iter_mut().zip(s).zip(f) {
            *o = mix(a, b, t);
        }
    });
}

#[inline(always)]
fn mix(a: u32, b: u32, t: u32) -> u32 {
    let it = 256 - t;
    let rb = ((a & 0x00FF_00FF) * it + (b & 0x00FF_00FF) * t) >> 8;
    let g = ((a & 0x0000_FF00) * it + (b & 0x0000_FF00) * t) >> 8;
    (rb & 0x00FF_00FF) | (g & 0x0000_FF00)
}

/// Copy `rect` (in frame coordinates) from `src` into `dst`. Both frames have the same size.
pub fn copy_rect(dst: &mut [u32], src: &[u32], w: usize, r: Rect) {
    for y in r.y..r.bottom() {
        let a = y as usize * w + r.x as usize;
        let b = a + r.w as usize;
        dst[a..b].copy_from_slice(&src[a..b]);
    }
}

/// Draw a premultiplied-RGBA pixmap over a frame with its top-left at (x, y). Returns the touched rect.
pub fn composite(dst: &mut [u32], w: usize, h: usize, pm: &Pixmap, x: i32, y: i32) -> Option<Rect> {
    let area = Rect::new(0, 0, w as i32, h as i32);
    let r = Rect::new(x, y, pm.width() as i32, pm.height() as i32).intersect(&area)?;
    let src = pm.data();
    let pw = pm.width() as usize;
    for row in r.y..r.bottom() {
        let sy = (row - y) as usize;
        let sx0 = (r.x - x) as usize;
        let d = &mut dst[row as usize * w + r.x as usize..row as usize * w + r.right() as usize];
        let s = &src[(sy * pw + sx0) * 4..(sy * pw + sx0 + r.w as usize) * 4];
        for (o, p) in d.iter_mut().zip(s.chunks_exact(4)) {
            let a = p[3] as u32;
            if a == 0 {
                continue;
            }
            let (sr, sg, sb) = (p[0] as u32, p[1] as u32, p[2] as u32);
            if a == 255 {
                *o = (sr << 16) | (sg << 8) | sb;
                continue;
            }
            let ia = 255 - a;
            let dv = *o;
            let dr = (dv >> 16) & 255;
            let dg = (dv >> 8) & 255;
            let db = dv & 255;
            let nr = sr + (dr * ia + 127) / 255;
            let ng = sg + (dg * ia + 127) / 255;
            let nb = sb + (db * ia + 127) / 255;
            *o = (nr.min(255) << 16) | (ng.min(255) << 8) | nb.min(255);
        }
    }
    Some(r)
}

/// Convert straight-alpha BGRA (Windows icons) or ARGB words (X11 icons) into a premultiplied pixmap.
pub fn pixmap_from_argb(w: u32, h: u32, argb: impl Iterator<Item = u32>) -> Option<Pixmap> {
    let mut pm = Pixmap::new(w, h)?;
    for (o, p) in pm.data_mut().chunks_exact_mut(4).zip(argb) {
        let a = p >> 24;
        let pre = |c: u32| ((c * a + 127) / 255) as u8;
        o[0] = pre((p >> 16) & 255);
        o[1] = pre((p >> 8) & 255);
        o[2] = pre(p & 255);
        o[3] = a as u8;
    }
    Some(pm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_endpoints() {
        assert_eq!(mix(0x123456, 0xABCDEF, 0), 0x123456);
        let m = mix(0x000000, 0xFFFFFF, 128);
        assert!((0x7E..=0x80).contains(&(m & 255)));
    }

    #[test]
    fn frosted_is_gray_and_sized() {
        let mut f = Frame::new(640, 360);
        for (i, p) in f.px.iter_mut().enumerate() {
            *p = if (i / 20) % 2 == 0 { 0xFF0000 } else { 0x00FF00 };
        }
        let fr = frosted(&f, 1.0, Background::Gray);
        assert_eq!((fr.w, fr.h, fr.px.len()), (640, 360, 640 * 360));
        let p = fr.px[1000];
        assert_eq!((p >> 16) & 255, p & 255);

        // Colour keeps a red/green tint, Dim darkens without blurring, Clear changes nothing.
        let c = frosted(&f, 1.0, Background::Color).px[1000];
        assert!((c >> 16) & 255 > 20 && (c >> 8) & 255 > 20 && c & 255 < 20);
        let d = frosted(&f, 1.0, Background::Dim);
        assert!((d.px[0] >> 8) & 255 < 8);
        assert!((d.px[0] >> 16) & 255 < 140);
        assert_eq!(frosted(&f, 1.0, Background::Clear).px, f.px);
    }

    #[test]
    fn composite_clips() {
        let mut dst = vec![0u32; 10 * 10];
        let mut pm = Pixmap::new(4, 4).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let r = composite(&mut dst, 10, 10, &pm, 8, -2).unwrap();
        assert_eq!(r, Rect::new(8, 0, 2, 2));
        assert_eq!(dst[8], 0xFF0000);
        assert_eq!(dst[7], 0);
    }
}
