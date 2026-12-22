//! Пиксельное ядро: композитинг, цветокоррекция, фильтры, фигуры, текст.
use crate::model::*;
use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use image::{imageops, GrayImage, Luma, Rgba, RgbaImage};

pub type Col = [u8; 4];

// ---------- цвета ----------
const NAMED: &[(&str, Col)] = &[
    ("black", [0, 0, 0, 255]), ("white", [255, 255, 255, 255]), ("red", [230, 40, 40, 255]), ("green", [40, 170, 70, 255]),
    ("blue", [40, 90, 230, 255]), ("yellow", [250, 220, 40, 255]), ("cyan", [40, 210, 230, 255]), ("magenta", [220, 50, 200, 255]),
    ("orange", [250, 140, 30, 255]), ("purple", [140, 70, 200, 255]), ("pink", [250, 150, 190, 255]), ("gray", [128, 128, 128, 255]),
    ("grey", [128, 128, 128, 255]), ("brown", [130, 80, 40, 255]), ("teal", [20, 130, 130, 255]), ("navy", [20, 30, 100, 255]),
    ("lime", [140, 230, 40, 255]), ("maroon", [120, 20, 40, 255]), ("gold", [255, 200, 30, 255]), ("silver", [192, 192, 192, 255]),
    ("transparent", [0, 0, 0, 0]), ("none", [0, 0, 0, 0]),
];

pub fn parse_color(s: &str) -> Option<Col> {
    let t = s.trim().to_lowercase();
    if let Some(h) = t.strip_prefix('#') {
        if !h.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let v = |i: usize, n: usize| u8::from_str_radix(&h[i..i + n], 16).ok();
        return match h.len() {
            3 | 4 => {
                let d = |i: usize| v(i, 1).map(|x| x * 17);
                Some([d(0)?, d(1)?, d(2)?, if h.len() == 4 { d(3)? } else { 255 }])
            }
            6 => Some([v(0, 2)?, v(2, 2)?, v(4, 2)?, 255]),
            8 => Some([v(0, 2)?, v(2, 2)?, v(4, 2)?, v(6, 2)?]),
            _ => None,
        };
    }
    if let Some(inner) = t.strip_prefix("rgba(").or_else(|| t.strip_prefix("rgb(")).and_then(|r| r.strip_suffix(')')) {
        let n: Vec<f32> = inner.split(|c: char| c == ',' || c.is_whitespace()).filter(|x| !x.is_empty()).map(|x| x.trim_end_matches('%').parse().ok()).collect::<Option<_>>()?;
        if n.len() < 3 || n.len() > 4 {
            return None;
        }
        let a = n.get(3).map_or(255.0, |a| if *a <= 1.0 { a * 255.0 } else { *a });
        return Some([n[0] as u8, n[1] as u8, n[2] as u8, a.clamp(0.0, 255.0) as u8]);
    }
    NAMED.iter().find(|n| n.0 == t).map(|n| n.1)
}

// ---------- композитинг ----------
fn bl(m: Blend, b: f32, s: f32) -> f32 {
    match m {
        Blend::Normal => s,
        Blend::Multiply => b * s,
        Blend::Screen => b + s - b * s,
        Blend::Overlay => bl(Blend::HardLight, s, b),
        Blend::Darken => b.min(s),
        Blend::Lighten => b.max(s),
        Blend::Add => (b + s).min(1.0),
        Blend::Subtract => (b - s).max(0.0),
        Blend::Difference => (b - s).abs(),
        Blend::Exclusion => b + s - 2.0 * b * s,
        Blend::ColorDodge => if b <= 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) },
        Blend::ColorBurn => if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) },
        Blend::HardLight => if s <= 0.5 { b * 2.0 * s } else { let s2 = 2.0 * s - 1.0; b + s2 - b * s2 },
        Blend::SoftLight => if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            b + (2.0 * s - 1.0) * (d - b)
        },
    }
}

fn sample(img: &RgbaImage, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (fx, fy) = (u - 0.5, v - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let mut acc = [0f32; 4];
    for (dx, dy, wt) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
        let (x, y) = (x0 + dx, y0 + dy);
        if wt <= 0.0 || x < 0 || y < 0 || x >= w || y >= h {
            continue;
        }
        let p = img.get_pixel(x as u32, y as u32).0;
        let a = p[3] as f32 / 255.0 * wt;
        for k in 0..3 {
            acc[k] += p[k] as f32 * a;
        }
        acc[3] += a;
    }
    if acc[3] > 0.0 {
        for k in 0..3 {
            acc[k] /= acc[3] * 255.0;
        }
    }
    acc
}

/// Границы слоя на холсте (min_x, min_y, max_x, max_y).
pub fn bounds(l: &Layer) -> (f32, f32, f32, f32) {
    let (w, h) = l.size();
    let c = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|(a, b)| l.to_canvas(a, b));
    let f = |g: fn(f32, f32) -> f32, i: usize, init: f32| c.iter().fold(init, |m, p| g(m, if i == 0 { p.0 } else { p.1 }));
    (f(f32::min, 0, f32::MAX), f(f32::min, 1, f32::MAX), f(f32::max, 0, f32::MIN), f(f32::max, 1, f32::MIN))
}

/// Растеризует слой в прямоугольник холста [x0,x1)×[y0,y1), вызывая put(x,y,straight_rgba).
fn raster(l: &Layer, (x0, y0, x1, y1): (i32, i32, i32, i32), mut put: impl FnMut(i32, i32, [f32; 4])) {
    let (lw, lh) = l.size();
    let (cx, cy) = l.center();
    let (s, c) = l.rot.to_radians().sin_cos();
    let simple = l.sx == 1.0 && l.sy == 1.0 && l.rot == 0.0 && l.x.fract() == 0.0 && l.y.fract() == 0.0;
    for py in y0..y1 {
        for px in x0..x1 {
            let p = if simple {
                let (lx, ly) = (px - l.x as i32, py - l.y as i32);
                if lx < 0 || ly < 0 || lx >= lw as i32 || ly >= lh as i32 {
                    continue;
                }
                let q = l.img.get_pixel(lx as u32, ly as u32).0;
                [q[0] as f32 / 255.0, q[1] as f32 / 255.0, q[2] as f32 / 255.0, q[3] as f32 / 255.0]
            } else {
                let (dx, dy) = (px as f32 + 0.5 - cx, py as f32 + 0.5 - cy);
                let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
                let (u, v) = (u / l.sx + lw / 2.0, v / l.sy + lh / 2.0);
                if u < -0.5 || v < -0.5 || u > lw + 0.5 || v > lh + 0.5 {
                    continue;
                }
                sample(&l.img, u, v)
            };
            if p[3] > 0.0 {
                put(px, py, p);
            }
        }
    }
}

fn clip(l: &Layer, w: u32, h: u32) -> (i32, i32, i32, i32) {
    let b = bounds(l);
    ((b.0.floor() as i32).max(0), (b.1.floor() as i32).max(0), (b.2.ceil() as i32).min(w as i32), (b.3.ceil() as i32).min(h as i32))
}

/// Склейка видимых слоёв (или только `only`). `bg` — подложка (по умолчанию фон проекта).
pub fn render(p: &Project, only: Option<&[usize]>, bg: Option<Col>) -> RgbaImage {
    let (w, h) = (p.w, p.h);
    let bg = bg.unwrap_or(p.bg);
    let bgf = [bg[0] as f32 / 255.0, bg[1] as f32 / 255.0, bg[2] as f32 / 255.0, bg[3] as f32 / 255.0];
    let mut buf = vec![bgf; (w * h) as usize];
    for (i, l) in p.layers.iter().enumerate() {
        if !l.visible || l.opacity <= 0.0 || only.is_some_and(|o| !o.contains(&i)) {
            continue;
        }
        raster(l, clip(l, w, h), |x, y, s| {
            let a_s = s[3] * l.opacity;
            let b = &mut buf[(y as u32 * w + x as u32) as usize];
            let ab = b[3];
            let ar = a_s + ab * (1.0 - a_s);
            for k in 0..3 {
                let m = if l.blend == Blend::Normal { s[k] } else { bl(l.blend, b[k], s[k]) };
                b[k] = (a_s * (1.0 - ab) * s[k] + a_s * ab * m + (1.0 - a_s) * ab * b[k]) / ar;
            }
            b[3] = ar;
        });
    }
    let mut out = RgbaImage::new(w, h);
    for (o, b) in out.pixels_mut().zip(&buf) {
        *o = Rgba(b.map(|v| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8));
    }
    out
}

/// «Запекает» трансформацию слоя (масштаб/поворот) в пиксели.
pub fn bake(l: &Layer) -> (RgbaImage, f32, f32) {
    let b = bounds(l);
    let (x0, y0) = (b.0.floor() as i32, b.1.floor() as i32);
    let (w, h) = (((b.2.ceil() as i32 - x0).max(1)) as u32, ((b.3.ceil() as i32 - y0).max(1)) as u32);
    let mut out = RgbaImage::new(w, h);
    raster(l, (x0, y0, x0 + w as i32, y0 + h as i32), |x, y, s| out.put_pixel((x - x0) as u32, (y - y0) as u32, Rgba(s.map(|v| (v * 255.0 + 0.5) as u8))));
    (out, x0 as f32, y0 as f32)
}

// ---------- пиксельные утилиты ----------
pub fn premul(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        for k in 0..3 {
            p[k] = ((p[k] as u32 * a + 127) / 255) as u8;
        }
    }
}

pub fn unpremul(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for k in 0..3 {
                p[k] = ((p[k] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

pub fn resample(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut t = img.clone();
    premul(&mut t);
    let mut o = imageops::resize(&t, w.max(1), h.max(1), imageops::FilterType::Lanczos3);
    unpremul(&mut o);
    o
}

/// Рисует цвет c с покрытием cov (0..1) в пиксель; erase — стирает альфу.
pub fn put(img: &mut RgbaImage, x: i32, y: i32, c: Col, cov: f32, erase: bool) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 || cov <= 0.0 {
        return;
    }
    let d = img.get_pixel_mut(x as u32, y as u32);
    let sa = c[3] as f32 / 255.0 * cov.min(1.0);
    let da = d[3] as f32 / 255.0;
    if erase {
        d[3] = (da * (1.0 - sa) * 255.0 + 0.5) as u8;
        return;
    }
    let ra = sa + da * (1.0 - sa);
    if ra <= 0.0 {
        return;
    }
    for k in 0..3 {
        d[k] = ((c[k] as f32 * sa + d[k] as f32 * da * (1.0 - sa)) / ra + 0.5) as u8;
    }
    d[3] = (ra * 255.0 + 0.5) as u8;
}

fn luma(r: f32, g: f32, b: f32) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

// ---------- цветокоррекция ----------
pub fn map_rgb(img: &mut RgbaImage, f: impl Fn([f32; 3]) -> [f32; 3]) {
    for p in img.pixels_mut() {
        if p[3] == 0 {
            continue;
        }
        let o = f([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]);
        for k in 0..3 {
            p[k] = (o[k] * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

pub fn brightness(img: &mut RgbaImage, v: f32) {
    map_rgb(img, |c| c.map(|x| x + v / 100.0));
}
pub fn contrast(img: &mut RgbaImage, v: f32) {
    let f = (1.0 + v / 100.0).max(0.0);
    let f = if v >= 100.0 { 20.0 } else { f };
    map_rgb(img, |c| c.map(|x| (x - 0.5) * f + 0.5));
}
pub fn saturation(img: &mut RgbaImage, v: f32) {
    let f = (1.0 + v / 100.0).max(0.0);
    map_rgb(img, |c| { let g = luma(c[0], c[1], c[2]); c.map(|x| g + (x - g) * f) });
}
pub fn hue(img: &mut RgbaImage, deg: f32) {
    let (s, c) = deg.to_radians().sin_cos();
    let m = [
        [0.213 + c * 0.787 - s * 0.213, 0.715 - c * 0.715 - s * 0.715, 0.072 - c * 0.072 + s * 0.928],
        [0.213 - c * 0.213 + s * 0.143, 0.715 + c * 0.285 + s * 0.140, 0.072 - c * 0.072 - s * 0.283],
        [0.213 - c * 0.213 - s * 0.787, 0.715 - c * 0.715 + s * 0.715, 0.072 + c * 0.928 + s * 0.072],
    ];
    map_rgb(img, |p| m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2]));
}
pub fn gamma(img: &mut RgbaImage, g: f32) {
    map_rgb(img, |c| c.map(|x| x.clamp(0.0, 1.0).powf(1.0 / g.max(0.01))));
}
/// levels: входные чёрная/белая (0..255), гамма, выходные чёрная/белая (0..255).
pub fn levels(img: &mut RgbaImage, ib: f32, iw: f32, g: f32, ob: f32, ow: f32) {
    let (ib, iw, ob, ow) = (ib / 255.0, iw / 255.0, ob / 255.0, ow / 255.0);
    map_rgb(img, |c| c.map(|x| ob + ((x - ib) / (iw - ib).max(1e-4)).clamp(0.0, 1.0).powf(1.0 / g.max(0.01)) * (ow - ob)));
}
pub fn invert(img: &mut RgbaImage) {
    map_rgb(img, |c| c.map(|x| 1.0 - x));
}
pub fn grayscale(img: &mut RgbaImage) {
    map_rgb(img, |c| [luma(c[0], c[1], c[2]); 3]);
}
pub fn sepia(img: &mut RgbaImage, amt: f32) {
    let a = (amt / 100.0).clamp(0.0, 1.0);
    map_rgb(img, |c| {
        let s = [0.393 * c[0] + 0.769 * c[1] + 0.189 * c[2], 0.349 * c[0] + 0.686 * c[1] + 0.168 * c[2], 0.272 * c[0] + 0.534 * c[1] + 0.131 * c[2]];
        [c[0] + (s[0] - c[0]) * a, c[1] + (s[1] - c[1]) * a, c[2] + (s[2] - c[2]) * a]
    });
}
pub fn threshold(img: &mut RgbaImage, t: f32) {
    map_rgb(img, |c| [if luma(c[0], c[1], c[2]) * 255.0 >= t { 1.0 } else { 0.0 }; 3]);
}
pub fn posterize(img: &mut RgbaImage, n: f32) {
    let n = n.clamp(2.0, 255.0) - 1.0;
    map_rgb(img, |c| c.map(|x| (x.clamp(0.0, 1.0) * n).round() / n));
}
pub fn temperature(img: &mut RgbaImage, t: f32) {
    let d = t / 100.0 * 0.25;
    map_rgb(img, |c| [c[0] + d, c[1] + d * 0.1, c[2] - d]);
}
pub fn colorize(img: &mut RgbaImage, tint: Col, amt: f32) {
    let t = [tint[0] as f32 / 255.0, tint[1] as f32 / 255.0, tint[2] as f32 / 255.0];
    let a = (amt / 100.0).clamp(0.0, 1.0);
    map_rgb(img, |c| {
        let g = luma(c[0], c[1], c[2]);
        let m = if g < 0.5 { t.map(|x| x * g * 2.0) } else { t.map(|x| x + (1.0 - x) * (g * 2.0 - 1.0)) };
        [c[0] + (m[0] - c[0]) * a, c[1] + (m[1] - c[1]) * a, c[2] + (m[2] - c[2]) * a]
    });
}
/// Вырезает цвет (хромакей): пиксели ближе tol (0..100 %) к цвету становятся прозрачными.
pub fn keyout(img: &mut RgbaImage, key: Col, tol: f32, feather: f32) {
    let (t, f) = (tol / 100.0 * 441.7, (feather / 100.0 * 441.7).max(0.001));
    for p in img.pixels_mut() {
        let d = ((0..3).map(|k| (p[k] as f32 - key[k] as f32).powi(2)).sum::<f32>()).sqrt();
        if d <= t {
            p[3] = 0;
        } else if d < t + f {
            p[3] = (p[3] as f32 * (d - t) / f) as u8;
        }
    }
}

// ---------- фильтры ----------
pub fn blur(img: &RgbaImage, sigma: f32) -> RgbaImage {
    if sigma <= 0.0 {
        return img.clone();
    }
    let mut t = img.clone();
    premul(&mut t);
    let mut o = imageproc::filter::gaussian_blur_f32(&t, sigma);
    unpremul(&mut o);
    o
}
pub fn sharpen(img: &mut RgbaImage, sigma: f32, amount: f32) {
    let b = blur(img, sigma.max(0.1));
    for (p, q) in img.pixels_mut().zip(b.pixels()) {
        if p[3] == 0 {
            continue;
        }
        for k in 0..3 {
            p[k] = (p[k] as f32 + amount / 100.0 * (p[k] as f32 - q[k] as f32)).clamp(0.0, 255.0) as u8;
        }
    }
}
pub fn median(img: &RgbaImage, r: u32) -> RgbaImage {
    imageproc::filter::median_filter(img, r, r)
}
pub fn pixelate(img: &mut RgbaImage, size: u32) {
    let s = size.max(1);
    let (w, h) = img.dimensions();
    for by in (0..h).step_by(s as usize) {
        for bx in (0..w).step_by(s as usize) {
            let (mut acc, mut n) = ([0f32; 4], 0f32);
            let (ex, ey) = ((bx + s).min(w), (by + s).min(h));
            for y in by..ey {
                for x in bx..ex {
                    let p = img.get_pixel(x, y).0;
                    let a = p[3] as f32;
                    for k in 0..3 {
                        acc[k] += p[k] as f32 * a;
                    }
                    acc[3] += a;
                    n += 1.0;
                }
            }
            let px = if acc[3] > 0.0 { [(acc[0] / acc[3]) as u8, (acc[1] / acc[3]) as u8, (acc[2] / acc[3]) as u8, (acc[3] / n) as u8] } else { [0; 4] };
            for y in by..ey {
                for x in bx..ex {
                    img.put_pixel(x, y, Rgba(px));
                }
            }
        }
    }
}
pub fn noise(img: &mut RgbaImage, amount: f32, mono: bool, seed: u64) {
    let mut s = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let mut rnd = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0
    };
    let a = amount / 100.0 * 255.0;
    for p in img.pixels_mut() {
        if p[3] == 0 {
            continue;
        }
        let m = rnd() * a;
        for k in 0..3 {
            let d = if mono { m } else { rnd() * a };
            p[k] = (p[k] as f32 + d).clamp(0.0, 255.0) as u8;
        }
    }
}
pub fn vignette(img: &mut RgbaImage, strength: f32, color: Col) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let r = (w * w + h * h).sqrt() / 2.0;
    for (x, y, p) in img.enumerate_pixels_mut() {
        let d = (((x as f32 + 0.5 - w / 2.0).powi(2) + (y as f32 + 0.5 - h / 2.0).powi(2)).sqrt() / r - 0.3).max(0.0) / 0.7;
        let m = (d * d * (3.0 - 2.0 * d.min(1.0))).min(1.0) * strength / 100.0;
        for k in 0..3 {
            p[k] = (p[k] as f32 + (color[k] as f32 - p[k] as f32) * m) as u8;
        }
    }
}
/// emboss / edges по яркости; альфа сохраняется.
pub fn relief(img: &mut RgbaImage, edges: bool, strength: f32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let l: Vec<f32> = img.pixels().map(|p| luma(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0).collect();
    let at = |x: i32, y: i32| l[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    let k = strength / 100.0 * 2.0;
    for y in 0..h {
        for x in 0..w {
            let gx = -at(x - 1, y - 1) - 2.0 * at(x - 1, y) - at(x - 1, y + 1) + at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1);
            let gy = -at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1) + at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1);
            let v = if edges { (gx * gx + gy * gy).sqrt() * k } else { 0.5 + (gx + gy) * 0.5 * k };
            let v = (v.clamp(0.0, 1.0) * 255.0) as u8;
            let a = img.get_pixel(x as u32, y as u32)[3];
            img.put_pixel(x as u32, y as u32, Rgba([v, v, v, a]));
        }
    }
}

// ---------- геометрия слоя ----------
pub fn pad(img: &RgbaImage, p: u32) -> RgbaImage {
    let mut o = RgbaImage::new(img.width() + 2 * p, img.height() + 2 * p);
    imageops::replace(&mut o, img, p as i64, p as i64);
    o
}
pub fn alpha_bbox(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 0 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > 0).then_some((x0, y0, x1 - x0, y1 - y0))
}
impl Layer {
    /// Заменяет буфер; центр слоя остаётся на месте (или переносится в (cx,cy)).
    pub fn set_img(&mut self, img: RgbaImage, center: Option<(f32, f32)>) {
        let (cx, cy) = center.unwrap_or_else(|| self.center());
        self.img = std::sync::Arc::new(img);
        self.text = None;
        let (w, h) = self.size();
        self.x = cx - w * self.sx / 2.0;
        self.y = cy - h * self.sy / 2.0;
    }
    /// Вырезает прямоугольник пикселей слоя, сохраняя положение содержимого на холсте.
    pub fn crop(&mut self, x: u32, y: u32, w: u32, h: u32) -> Result<(), String> {
        let (iw, ih) = self.img.dimensions();
        if w == 0 || h == 0 || x >= iw || y >= ih {
            return Err(format!("область обрезки вне слоя ({iw}x{ih})"));
        }
        let (w, h) = (w.min(iw - x), h.min(ih - y));
        let c = self.to_canvas(x as f32 + w as f32 / 2.0, y as f32 + h as f32 / 2.0);
        let out = imageops::crop_imm(&*self.img, x, y, w, h).to_image();
        self.set_img(out, Some(c));
        Ok(())
    }
}

// ---------- фигуры (SDF + антиалиасинг) ----------
pub struct Style {
    pub fill: Option<Col>,
    pub stroke: Option<(Col, f32)>,
    pub erase: bool,
}

/// Рисует область, заданную знаковым расстоянием sdf (<0 внутри), в bbox.
pub fn shape(img: &mut RgbaImage, bb: (f32, f32, f32, f32), st: &Style, sdf: impl Fn(f32, f32) -> f32) {
    let m = st.stroke.map_or(0.0, |s| s.1) + 2.0;
    let (x0, y0, x1, y1) = ((bb.0 - m).floor() as i32, (bb.1 - m).floor() as i32, (bb.2 + m).ceil() as i32, (bb.3 + m).ceil() as i32);
    for y in y0.max(0)..y1.min(img.height() as i32) {
        for x in x0.max(0)..x1.min(img.width() as i32) {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5);
            if let Some(c) = st.fill {
                put(img, x, y, c, (0.5 - d).clamp(0.0, 1.0), st.erase);
            }
            if let Some((c, w)) = st.stroke {
                put(img, x, y, c, (0.5 - d).clamp(0.0, 1.0) * (d + w + 0.5).clamp(0.0, 1.0), st.erase);
            }
        }
    }
}
pub fn rect_sdf(x: f32, y: f32, w: f32, h: f32, r: f32) -> impl Fn(f32, f32) -> f32 {
    let (cx, cy, hw, hh) = (x + w / 2.0, y + h / 2.0, w.abs() / 2.0, h.abs() / 2.0);
    let r = r.min(hw).min(hh).max(0.0);
    move |px, py| {
        let (qx, qy) = ((px - cx).abs() - hw + r, (py - cy).abs() - hh + r);
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
    }
}
pub fn ellipse_sdf(x: f32, y: f32, w: f32, h: f32) -> impl Fn(f32, f32) -> f32 {
    let (cx, cy, a, b) = (x + w / 2.0, y + h / 2.0, (w / 2.0).abs().max(0.01), (h / 2.0).abs().max(0.01));
    move |px, py| {
        let (dx, dy) = (px - cx, py - cy);
        let k = ((dx / a).powi(2) + (dy / b).powi(2)).sqrt();
        let g = ((dx / (a * a)).powi(2) + (dy / (b * b)).powi(2)).sqrt();
        if g < 1e-9 { -a.min(b) } else { k * (k - 1.0) / g }
    }
}
fn bbox_of(x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
    (x.min(x + w), y.min(y + h), x.max(x + w), y.max(y + h))
}
pub fn rect(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, r: f32, st: &Style) {
    shape(img, bbox_of(x, y, w, h), st, rect_sdf(x, y, w, h, r));
}
pub fn ellipse(img: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, st: &Style) {
    shape(img, bbox_of(x, y, w, h), st, ellipse_sdf(x, y, w, h));
}
pub fn line(img: &mut RgbaImage, a: (f32, f32), b: (f32, f32), width: f32, color: Col, erase: bool) {
    let st = Style { fill: Some(color), stroke: None, erase };
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = (dx * dx + dy * dy).max(1e-9);
    let hw = width / 2.0;
    shape(img, (a.0.min(b.0) - hw, a.1.min(b.1) - hw, a.0.max(b.0) + hw, a.1.max(b.1) + hw), &st, |px, py| {
        let t = (((px - a.0) * dx + (py - a.1) * dy) / l2).clamp(0.0, 1.0);
        ((px - a.0 - t * dx).powi(2) + (py - a.1 - t * dy).powi(2)).sqrt() - hw
    });
}
pub fn polygon(img: &mut RgbaImage, pts: &[(f32, f32)], st: &Style) {
    if pts.len() < 3 {
        return;
    }
    if let Some(c) = st.fill {
        let (x0, y0) = (pts.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor(), pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor());
        let (x1, y1) = (pts.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil(), pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil());
        let (w, h, ss) = ((x1 - x0) as u32 + 1, (y1 - y0) as u32 + 1, 3u32);
        let mut m = GrayImage::new(w * ss, h * ss);
        let mut poly: Vec<imageproc::point::Point<i32>> = pts.iter().map(|p| imageproc::point::Point::new(((p.0 - x0) * ss as f32) as i32, ((p.1 - y0) * ss as f32) as i32)).collect();
        if poly.first() == poly.last() {
            poly.pop();
        }
        if poly.len() >= 3 {
            imageproc::drawing::draw_polygon_mut(&mut m, &poly, Luma([255]));
        }
        for y in 0..h {
            for x in 0..w {
                let s: u32 = (0..ss * ss).map(|i| m.get_pixel(x * ss + i % ss, y * ss + i / ss)[0] as u32).sum();
                put(img, x as i32 + x0 as i32, y as i32 + y0 as i32, c, s as f32 / (255.0 * (ss * ss) as f32), st.erase);
            }
        }
    }
    if let Some((c, w)) = st.stroke {
        for i in 0..pts.len() {
            line(img, pts[i], pts[(i + 1) % pts.len()], w, c, st.erase);
        }
    }
}
/// kind: linear (angle° — 0 слева направо, 90 сверху вниз) или radial.
pub fn gradient(img: &mut RgbaImage, a: Col, b: Col, radial: bool, angle: f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (s, c) = angle.to_radians().sin_cos();
    let half = (w * c.abs() + h * s.abs()) / 2.0;
    let rad = (w * w + h * h).sqrt() / 2.0;
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (dx, dy) = (x as f32 + 0.5 - w / 2.0, y as f32 + 0.5 - h / 2.0);
            let t = if radial { (dx * dx + dy * dy).sqrt() / rad } else { ((dx * c + dy * s) / half.max(1e-6) + 1.0) / 2.0 }.clamp(0.0, 1.0);
            let col = [0, 1, 2, 3].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t) as u8);
            put(img, x as i32, y as i32, col, 1.0, false);
        }
    }
}
pub fn flood(img: &mut RgbaImage, sx: u32, sy: u32, color: Col, tol: f32) -> usize {
    if sx >= img.width() || sy >= img.height() {
        return 0;
    }
    let t = img.get_pixel(sx, sy).0;
    let lim = tol / 100.0 * 510.0;
    let dist = |p: [u8; 4]| ((0..4).map(|k| (p[k] as f32 - t[k] as f32).powi(2)).sum::<f32>()).sqrt();
    let (w, h) = img.dimensions();
    let mut seen = vec![false; (w * h) as usize];
    let (mut st, mut n) = (vec![(sx, sy)], 0);
    let mut hits = vec![];
    while let Some((x, y)) = st.pop() {
        let i = (y * w + x) as usize;
        if seen[i] || dist(img.get_pixel(x, y).0) > lim {
            continue;
        }
        seen[i] = true;
        hits.push((x, y));
        n += 1;
        if x > 0 { st.push((x - 1, y)); }
        if y > 0 { st.push((x, y - 1)); }
        if x + 1 < w { st.push((x + 1, y)); }
        if y + 1 < h { st.push((x, y + 1)); }
    }
    for (x, y) in hits {
        put(img, x as i32, y as i32, color, 1.0, false);
    }
    n
}

// ---------- текст ----------
pub fn load_font(path: Option<&str>) -> Result<FontArc, String> {
    let p = path.map(String::from).or_else(|| std::env::var("LOBO_FONT").ok());
    let bytes = match p {
        Some(p) => std::fs::read(&p).map_err(|e| format!("не удалось прочитать шрифт '{p}': {e}"))?,
        None => epaint_default_fonts::UBUNTU_LIGHT.to_vec(),
    };
    FontArc::try_from_vec(bytes).map_err(|e| format!("некорректный шрифт: {e}"))
}

pub struct TextOpts {
    pub size: f32,
    pub color: Col,
    pub align: f32, // 0 left, .5 center, 1 right
    pub spacing: f32,
    pub outline: f32,
    pub outline_color: Col,
}

pub fn text_image(font: &FontArc, text: &str, o: &TextOpts) -> RgbaImage {
    let sc = font.as_scaled(PxScale::from(o.size));
    let lines: Vec<&str> = text.split('\n').collect();
    let adv = |s: &str| {
        let (mut w, mut prev) = (0.0, None);
        for ch in s.chars() {
            let g = font.glyph_id(ch);
            if let Some(p) = prev {
                w += sc.kern(p, g);
            }
            w += sc.h_advance(g);
            prev = Some(g);
        }
        w
    };
    let widths: Vec<f32> = lines.iter().map(|l| adv(l)).collect();
    let maxw = widths.iter().cloned().fold(1.0, f32::max);
    let lh = o.size * o.spacing;
    let m = o.outline.ceil() + 2.0;
    let mut img = RgbaImage::new((maxw + 2.0 * m).ceil() as u32, ((lines.len() as f32 - 1.0) * lh + sc.height() + 2.0 * m).ceil() as u32);
    let glyph = |img: &mut RgbaImage, line: &str, ox: f32, oy: f32, col: Col| {
        let (mut cx, mut prev) = (ox, None);
        for ch in line.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = prev {
                cx += sc.kern(p, id);
            }
            let g = id.with_scale_and_position(PxScale::from(o.size), point(cx, oy + sc.ascent()));
            cx += sc.h_advance(id);
            prev = Some(id);
            if let Some(og) = font.outline_glyph(g) {
                let b = og.px_bounds();
                og.draw(|x, y, c| put(img, b.min.x as i32 + x as i32, b.min.y as i32 + y as i32, col, c, false));
            }
        }
    };
    for (i, l) in lines.iter().enumerate() {
        let (ox, oy) = (m + (maxw - widths[i]) * o.align, m + i as f32 * lh);
        if o.outline > 0.0 {
            for k in 0..16 {
                let a = k as f32 / 16.0 * std::f32::consts::TAU;
                glyph(&mut img, l, ox + a.cos() * o.outline, oy + a.sin() * o.outline, o.outline_color);
            }
        }
        glyph(&mut img, l, ox, oy, o.color);
    }
    img
}

// ---------- выделение ----------
#[derive(Clone, Copy, PartialEq)]
pub enum SelMode {
    Replace,
    Add,
    Sub,
    Intersect,
}
impl SelMode {
    pub fn parse(s: &str) -> Option<SelMode> {
        match s.to_lowercase().as_str() {
            "replace" | "new" => Some(SelMode::Replace),
            "add" | "union" => Some(SelMode::Add),
            "sub" | "subtract" => Some(SelMode::Sub),
            "intersect" => Some(SelMode::Intersect),
            _ => None,
        }
    }
}

pub fn mask_from_sdf(w: u32, h: u32, bb: (f32, f32, f32, f32), sdf: impl Fn(f32, f32) -> f32) -> GrayImage {
    let mut m = GrayImage::new(w, h);
    let (x0, y0) = ((bb.0.floor() as i32 - 1).max(0), (bb.1.floor() as i32 - 1).max(0));
    let (x1, y1) = ((bb.2.ceil() as i32 + 1).min(w as i32), (bb.3.ceil() as i32 + 1).min(h as i32));
    for y in y0..y1 {
        for x in x0..x1 {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5);
            m.put_pixel(x as u32, y as u32, Luma([((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8]));
        }
    }
    m
}
pub fn mask_rect(w: u32, h: u32, x: f32, y: f32, rw: f32, rh: f32, r: f32) -> GrayImage {
    mask_from_sdf(w, h, bbox_of(x, y, rw, rh), rect_sdf(x, y, rw, rh, r))
}
pub fn mask_ellipse(w: u32, h: u32, x: f32, y: f32, ew: f32, eh: f32) -> GrayImage {
    mask_from_sdf(w, h, bbox_of(x, y, ew, eh), ellipse_sdf(x, y, ew, eh))
}
pub fn mask_poly(w: u32, h: u32, pts: &[(f32, f32)]) -> GrayImage {
    let mut t = RgbaImage::new(w, h);
    polygon(&mut t, pts, &Style { fill: Some([255; 4]), stroke: None, erase: false });
    GrayImage::from_fn(w, h, |x, y| Luma([t.get_pixel(x, y)[3]]))
}
pub fn mask_empty(m: &GrayImage) -> bool {
    m.as_raw().iter().all(|v| *v == 0)
}
/// Объединяет новую маску со старой; None, если результат пуст.
pub fn sel_combine(old: Option<&GrayImage>, new: GrayImage, mode: SelMode) -> Option<GrayImage> {
    let out = match (old, mode) {
        (None, SelMode::Sub) => GrayImage::new(new.width(), new.height()),
        (None, _) | (_, SelMode::Replace) => new,
        (Some(o), m) => GrayImage::from_fn(o.width(), o.height(), |x, y| {
            let (a, b) = (o.get_pixel(x, y)[0] as u32, new.get_pixel(x, y)[0] as u32);
            Luma([match m {
                SelMode::Add => a.max(b),
                SelMode::Sub => a * (255 - b) / 255,
                _ => a * b / 255,
            } as u8])
        }),
    };
    (!mask_empty(&out)).then_some(out)
}
pub fn sel_invert(m: &GrayImage) -> GrayImage {
    GrayImage::from_fn(m.width(), m.height(), |x, y| Luma([255 - m.get_pixel(x, y)[0]]))
}
pub fn sel_feather(m: &GrayImage, r: f32) -> GrayImage {
    if r <= 0.0 { m.clone() } else { imageproc::filter::gaussian_blur_f32(m, r) }
}
pub fn sel_bbox(m: &GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in m.enumerate_pixels() {
        if p[0] > 0 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
        }
    }
    (x1 > 0).then_some((x0, y0, x1 - x0, y1 - y0))
}
/// Волшебная палочка по изображению img (tol — % цветового расстояния).
pub fn wand(img: &RgbaImage, sx: u32, sy: u32, tol: f32, contiguous: bool) -> GrayImage {
    let (w, h) = img.dimensions();
    let mut m = GrayImage::new(w, h);
    if sx >= w || sy >= h {
        return m;
    }
    let t = img.get_pixel(sx, sy).0;
    let lim = tol / 100.0 * 510.0;
    let ok = |p: [u8; 4]| ((0..4).map(|k| (p[k] as f32 - t[k] as f32).powi(2)).sum::<f32>()).sqrt() <= lim;
    if !contiguous {
        for (x, y, p) in img.enumerate_pixels() {
            if ok(p.0) { m.put_pixel(x, y, Luma([255])); }
        }
        return m;
    }
    let mut st = vec![(sx, sy)];
    while let Some((x, y)) = st.pop() {
        if m.get_pixel(x, y)[0] != 0 || !ok(img.get_pixel(x, y).0) {
            continue;
        }
        m.put_pixel(x, y, Luma([255]));
        if x > 0 { st.push((x - 1, y)); }
        if y > 0 { st.push((x, y - 1)); }
        if x + 1 < w { st.push((x + 1, y)); }
        if y + 1 < h { st.push((x, y + 1)); }
    }
    m
}
/// Вес выделения для каждого пикселя слоя (по положению на холсте).
pub fn layer_weights(l: &Layer, sel: &GrayImage) -> Vec<f32> {
    let (lw, lh) = l.img.dimensions();
    let (mw, mh) = (sel.width() as i32, sel.height() as i32);
    let mut v = vec![0f32; (lw * lh) as usize];
    for y in 0..lh {
        for x in 0..lw {
            let (cx, cy) = l.to_canvas(x as f32 + 0.5, y as f32 + 0.5);
            let (ix, iy) = (cx.floor() as i32, cy.floor() as i32);
            if ix >= 0 && iy >= 0 && ix < mw && iy < mh {
                v[(y * lw + x) as usize] = sel.get_pixel(ix as u32, iy as u32)[0] as f32 / 255.0;
            }
        }
    }
    v
}
/// Применяет f к пикселям слоя только внутри выделения (если оно есть).
pub fn masked(l: &mut Layer, sel: Option<&GrayImage>, f: impl FnOnce(&mut RgbaImage)) {
    l.text = None;
    let Some(m) = sel else {
        f(l.img_mut());
        return;
    };
    let wts = layer_weights(l, m);
    let before = (*l.img).clone();
    f(l.img_mut());
    let w = before.width();
    for (i, (p, b)) in l.img_mut().pixels_mut().zip(before.pixels()).enumerate() {
        let k = wts[i];
        let _ = w;
        for c in 0..4 {
            p[c] = (b[c] as f32 + (p[c] as f32 - b[c] as f32) * k + 0.5) as u8;
        }
    }
}

// ---------- кисть ----------
pub struct Stroke {
    before: RgbaImage,
    cov: Vec<f32>,
    wsel: Option<Vec<f32>>,
    pub color: Col,
    pub erase: bool,
    opacity: f32,
    r: f32,
    hard: f32,
    step: f32,
    p0: Option<(f32, f32)>,
    ctrl: (f32, f32),
    dirty: (i32, i32, i32, i32),
}

impl Stroke {
    /// size — диаметр в пикселях холста, hardness/opacity — 0..1.
    pub fn new(l: &Layer, sel: Option<&GrayImage>, color: Col, erase: bool, size: f32, hardness: f32, opacity: f32) -> Stroke {
        let k = ((l.sx.abs() + l.sy.abs()) / 2.0).max(1e-3);
        let r = (size / 2.0 / k).max(0.5);
        let (w, h) = l.img.dimensions();
        Stroke {
            before: (*l.img).clone(),
            cov: vec![0.0; (w * h) as usize],
            wsel: sel.map(|m| layer_weights(l, m)),
            color,
            erase,
            opacity,
            r,
            hard: hardness.clamp(0.0, 1.0),
            step: (r * 0.2).max(0.6),
            p0: None,
            ctrl: (0.0, 0.0),
            dirty: (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
        }
    }
    fn dab(&mut self, cx: f32, cy: f32) {
        let (w, h) = self.before.dimensions();
        let r = self.r;
        let (x0, y0, x1, y1) = (((cx - r - 1.0).floor() as i32).max(0), ((cy - r - 1.0).floor() as i32).max(0), ((cx + r + 1.0).ceil() as i32).min(w as i32), ((cy + r + 1.0).ceil() as i32).min(h as i32));
        let hr = self.hard * r;
        for y in y0..y1 {
            for x in x0..x1 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let c = if self.hard >= 0.99 {
                    (r - d + 0.5).clamp(0.0, 1.0)
                } else if d <= hr {
                    1.0
                } else {
                    let t = ((d - hr) / (r - hr).max(1e-3)).clamp(0.0, 1.0);
                    1.0 - t * t * (3.0 - 2.0 * t)
                };
                let i = (y as u32 * w + x as u32) as usize;
                if c > self.cov[i] {
                    self.cov[i] = c;
                }
            }
        }
        self.dirty = (self.dirty.0.min(x0), self.dirty.1.min(y0), self.dirty.2.max(x1), self.dirty.3.max(y1));
    }
    fn curve(&mut self, a: (f32, f32), c: (f32, f32), m: (f32, f32)) {
        let len = ((c.0 - a.0).hypot(c.1 - a.1)) + ((m.0 - c.0).hypot(m.1 - c.1));
        let n = (len / self.step).ceil().max(1.0) as i32;
        for i in 1..=n {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            self.dab(u * u * a.0 + 2.0 * u * t * c.0 + t * t * m.0, u * u * a.1 + 2.0 * u * t * c.1 + t * t * m.1);
        }
    }
    /// Добавляет точку пути (в координатах слоя) со сглаживанием квадратичной кривой.
    pub fn add(&mut self, p: (f32, f32)) {
        match self.p0 {
            None => {
                self.dab(p.0, p.1);
                self.p0 = Some(p);
                self.ctrl = p;
            }
            Some(a) => {
                let m = ((self.ctrl.0 + p.0) / 2.0, (self.ctrl.1 + p.1) / 2.0);
                self.curve(a, self.ctrl, m);
                self.p0 = Some(m);
                self.ctrl = p;
            }
        }
    }
    pub fn finish(&mut self) {
        if let Some(a) = self.p0 {
            let c = self.ctrl;
            self.curve(a, c, c);
        }
    }
    /// Записывает штрих в слой (поверх исходного состояния до штриха).
    pub fn apply(&self, l: &mut Layer) {
        let (x0, y0, x1, y1) = (self.dirty.0.max(0), self.dirty.1.max(0), self.dirty.2, self.dirty.3);
        let w = self.before.width();
        let img = l.img_mut();
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y as u32 * w + x as u32) as usize;
                let mut c = self.cov[i];
                if c <= 0.0 {
                    continue;
                }
                c *= self.opacity * self.wsel.as_ref().map_or(1.0, |s| s[i]);
                img.put_pixel(x as u32, y as u32, *self.before.get_pixel(x as u32, y as u32));
                put(img, x, y, self.color, c, self.erase);
            }
        }
    }
}

// ---------- обводка, градиент по точкам, текстовый слой ----------
/// Обводка по альфа-каналу. inside=false — снаружи (слой надо заранее расширить).
pub fn outline(img: &RgbaImage, width: f32, color: Col, inside: bool) -> RgbaImage {
    let (w, h) = img.dimensions();
    let r = width.max(0.5);
    let ri = r.ceil() as i32 + 1;
    let a = |x: i32, y: i32| -> f32 { if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { 0.0 } else { img.get_pixel(x as u32, y as u32)[3] as f32 / 255.0 } };
    let emit = |x: i32, y: i32| if inside { 1.0 - a(x, y) } else { a(x, y) };
    let offs: Vec<(i32, i32, f32)> = (-ri..=ri).flat_map(|dy| (-ri..=ri).map(move |dx| (dx, dy))).filter_map(|(dx, dy)| {
        let wt = (r + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
        (wt > 0.0).then_some((dx, dy, wt))
    }).collect();
    let mut m = vec![0f32; (w * h) as usize];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let e = emit(x, y);
            if e <= 0.0 || (e >= 1.0 && ![(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| emit(x + dx, y + dy) < 1.0)) {
                continue;
            }
            for (dx, dy, wt) in &offs {
                let (px, py) = (x + dx, y + dy);
                if px >= 0 && py >= 0 && px < w as i32 && py < h as i32 {
                    let i = (py as u32 * w + px as u32) as usize;
                    m[i] = m[i].max(e * wt);
                }
            }
        }
    }
    let mut out = if inside { img.clone() } else { RgbaImage::new(w, h) };
    for y in 0..h {
        for x in 0..w {
            let k = m[(y * w + x) as usize];
            if inside {
                put(&mut out, x as i32, y as i32, color, k * img.get_pixel(x, y)[3] as f32 / 255.0, false);
            } else {
                put(&mut out, x as i32, y as i32, color, k, false);
                put(&mut out, x as i32, y as i32, img.get_pixel(x, y).0, 1.0, false);
            }
        }
    }
    out
}

pub fn gradient_between(img: &mut RgbaImage, a: Col, b: Col, radial: bool, p0: (f32, f32), p1: (f32, f32)) {
    let (dx, dy) = (p1.0 - p0.0, p1.1 - p0.1);
    let l2 = (dx * dx + dy * dy).max(1e-6);
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (px, py) = (x as f32 + 0.5 - p0.0, y as f32 + 0.5 - p0.1);
            let t = if radial { (px * px + py * py).sqrt() / l2.sqrt() } else { (px * dx + py * dy) / l2 }.clamp(0.0, 1.0);
            let c = [0, 1, 2, 3].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t) as u8);
            put(img, x as i32, y as i32, c, 1.0, false);
        }
    }
}

pub fn text_layer_image(t: &TextInfo) -> Result<RgbaImage, String> {
    let font = load_font(t.font.as_deref())?;
    Ok(text_image(&font, &t.text, &TextOpts { size: t.size, color: t.color, align: t.align, spacing: t.spacing, outline: t.outline, outline_color: t.outline_color }))
}
