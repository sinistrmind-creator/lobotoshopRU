//! Пиксельное ядро: композитинг, цветокоррекция, фильтры, фигуры, текст.
use crate::model::*;
use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use image::{imageops, GrayImage, Luma, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

pub type Col = [u8; 4];

// ---------- цвета ----------
const NAMED: &[(&str, Col)] = &[
    ("black", [0, 0, 0, 255]),
    ("white", [255, 255, 255, 255]),
    ("red", [230, 40, 40, 255]),
    ("green", [40, 170, 70, 255]),
    ("blue", [40, 90, 230, 255]),
    ("yellow", [250, 220, 40, 255]),
    ("cyan", [40, 210, 230, 255]),
    ("magenta", [220, 50, 200, 255]),
    ("orange", [250, 140, 30, 255]),
    ("purple", [140, 70, 200, 255]),
    ("pink", [250, 150, 190, 255]),
    ("gray", [128, 128, 128, 255]),
    ("grey", [128, 128, 128, 255]),
    ("brown", [130, 80, 40, 255]),
    ("teal", [20, 130, 130, 255]),
    ("navy", [20, 30, 100, 255]),
    ("lime", [140, 230, 40, 255]),
    ("maroon", [120, 20, 40, 255]),
    ("gold", [255, 200, 30, 255]),
    ("silver", [192, 192, 192, 255]),
    ("transparent", [0, 0, 0, 0]),
    ("none", [0, 0, 0, 0]),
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
    if let Some(inner) = t
        .strip_prefix("rgba(")
        .or_else(|| t.strip_prefix("rgb("))
        .and_then(|r| r.strip_suffix(')'))
    {
        let n: Vec<f32> = inner
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|x| !x.is_empty())
            .map(|x| x.trim_end_matches('%').parse().ok())
            .collect::<Option<_>>()?;
        if n.len() < 3 || n.len() > 4 {
            return None;
        }
        let a = n
            .get(3)
            .map_or(255.0, |a| if *a <= 1.0 { a * 255.0 } else { *a });
        return Some([
            n[0] as u8,
            n[1] as u8,
            n[2] as u8,
            a.clamp(0.0, 255.0) as u8,
        ]);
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
        Blend::ColorDodge => {
            if b <= 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }
        Blend::ColorBurn => {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }
        Blend::HardLight => {
            if s <= 0.5 {
                b * 2.0 * s
            } else {
                let s2 = 2.0 * s - 1.0;
                b + s2 - b * s2
            }
        }
        Blend::SoftLight => {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 {
                    ((16.0 * b - 12.0) * b + 4.0) * b
                } else {
                    b.sqrt()
                };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }
    }
}

fn sample(img: &RgbaImage, u: f32, v: f32) -> [f32; 4] {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let (fx, fy) = (u - 0.5, v - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i32, y0 as i32);
    let mut acc = [0f32; 4];
    for (dx, dy, wt) in [
        (0, 0, (1.0 - tx) * (1.0 - ty)),
        (1, 0, tx * (1.0 - ty)),
        (0, 1, (1.0 - tx) * ty),
        (1, 1, tx * ty),
    ] {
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
    let f = |g: fn(f32, f32) -> f32, i: usize, init: f32| {
        c.iter()
            .fold(init, |m, p| g(m, if i == 0 { p.0 } else { p.1 }))
    };
    (
        f(f32::min, 0, f32::MAX),
        f(f32::min, 1, f32::MAX),
        f(f32::max, 0, f32::MIN),
        f(f32::max, 1, f32::MIN),
    )
}

/// Растеризует слой в прямоугольник холста [x0,x1)×[y0,y1), вызывая put(x,y,straight_rgba).
fn raster(
    l: &Layer,
    (x0, y0, x1, y1): (i32, i32, i32, i32),
    mut put: impl FnMut(i32, i32, [f32; 4]),
) {
    let (lw, lh) = l.size();
    let (cx, cy) = l.center();
    let (s, c) = l.rot.to_radians().sin_cos();
    let simple =
        l.sx == 1.0 && l.sy == 1.0 && l.rot == 0.0 && l.x.fract() == 0.0 && l.y.fract() == 0.0;
    for py in y0..y1 {
        for px in x0..x1 {
            let p = if simple {
                let (lx, ly) = (px - l.x as i32, py - l.y as i32);
                if lx < 0 || ly < 0 || lx >= lw as i32 || ly >= lh as i32 {
                    continue;
                }
                let q = l.img.get_pixel(lx as u32, ly as u32).0;
                [
                    q[0] as f32 / 255.0,
                    q[1] as f32 / 255.0,
                    q[2] as f32 / 255.0,
                    q[3] as f32 / 255.0,
                ]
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
    (
        (b.0.floor() as i32).max(0),
        (b.1.floor() as i32).max(0),
        (b.2.ceil() as i32).min(w as i32),
        (b.3.ceil() as i32).min(h as i32),
    )
}

/// Склейка видимых слоёв (или только `only`). `bg` — подложка (по умолчанию фон проекта).
pub fn render(p: &Project, only: Option<&[usize]>, bg: Option<Col>) -> RgbaImage {
    let (w, h) = (p.w, p.h);
    let bg = bg.unwrap_or(p.bg);
    let bgf = [
        bg[0] as f32 / 255.0,
        bg[1] as f32 / 255.0,
        bg[2] as f32 / 255.0,
        bg[3] as f32 / 255.0,
    ];
    let mut buf = vec![bgf; (w * h) as usize];
    let mut base: Option<(usize, Vec<f32>)> = None;
    for (i, l) in p.layers.iter().enumerate() {
        if !l.visible || l.opacity <= 0.0 || only.is_some_and(|o| !o.contains(&i)) {
            continue;
        }
        // обтравка: основа — ближайший слой ниже без clip
        let mask: Option<&Vec<f32>> = if l.clip {
            match (0..i).rev().find(|j| !p.layers[*j].clip) {
                Some(j) if p.layers[j].visible => {
                    if base.as_ref().map(|b| b.0) != Some(j) {
                        let mut a = vec![0f32; (w * h) as usize];
                        raster(&p.layers[j], clip(&p.layers[j], w, h), |x, y, s| {
                            a[(y as u32 * w + x as u32) as usize] = s[3]
                        });
                        base = Some((j, a));
                    }
                    base.as_ref().map(|b| &b.1)
                }
                _ => continue,
            }
        } else {
            None
        };
        raster(l, clip(l, w, h), |x, y, s| {
            let mask_v = l.mask.as_ref().map_or(1.0, |mk| {
                mk.get_pixel(x as u32, y as u32)[0] as f32 / 255.0
            });
            let a_s = s[3]
                * l.opacity
                * mask.map_or(1.0, |m| m[(y as u32 * w + x as u32) as usize])
                * mask_v;
            if a_s <= 0.0 {
                return;
            }
            let b = &mut buf[(y as u32 * w + x as u32) as usize];
            let ab = b[3];
            let ar = a_s + ab * (1.0 - a_s);
            for k in 0..3 {
                let m = if l.blend == Blend::Normal {
                    s[k]
                } else {
                    bl(l.blend, b[k], s[k])
                };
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
    let (w, h) = (
        ((b.2.ceil() as i32 - x0).max(1)) as u32,
        ((b.3.ceil() as i32 - y0).max(1)) as u32,
    );
    let mut out = RgbaImage::new(w, h);
    raster(l, (x0, y0, x0 + w as i32, y0 + h as i32), |x, y, s| {
        out.put_pixel(
            (x - x0) as u32,
            (y - y0) as u32,
            Rgba(s.map(|v| (v * 255.0 + 0.5) as u8)),
        )
    });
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
        let o = f([
            p[0] as f32 / 255.0,
            p[1] as f32 / 255.0,
            p[2] as f32 / 255.0,
        ]);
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
    map_rgb(img, |c| {
        let g = luma(c[0], c[1], c[2]);
        c.map(|x| g + (x - g) * f)
    });
}
pub fn hue(img: &mut RgbaImage, deg: f32) {
    let (s, c) = deg.to_radians().sin_cos();
    let m = [
        [
            0.213 + c * 0.787 - s * 0.213,
            0.715 - c * 0.715 - s * 0.715,
            0.072 - c * 0.072 + s * 0.928,
        ],
        [
            0.213 - c * 0.213 + s * 0.143,
            0.715 + c * 0.285 + s * 0.140,
            0.072 - c * 0.072 - s * 0.283,
        ],
        [
            0.213 - c * 0.213 - s * 0.787,
            0.715 - c * 0.715 + s * 0.715,
            0.072 + c * 0.928 + s * 0.072,
        ],
    ];
    map_rgb(img, |p| m.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2]));
}
pub fn gamma(img: &mut RgbaImage, g: f32) {
    map_rgb(img, |c| {
        c.map(|x| x.clamp(0.0, 1.0).powf(1.0 / g.max(0.01)))
    });
}
/// levels: входные чёрная/белая (0..255), гамма, выходные чёрная/белая (0..255).
pub fn levels(img: &mut RgbaImage, ib: f32, iw: f32, g: f32, ob: f32, ow: f32) {
    let (ib, iw, ob, ow) = (ib / 255.0, iw / 255.0, ob / 255.0, ow / 255.0);
    map_rgb(img, |c| {
        c.map(|x| {
            ob + ((x - ib) / (iw - ib).max(1e-4))
                .clamp(0.0, 1.0)
                .powf(1.0 / g.max(0.01))
                * (ow - ob)
        })
    });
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
        let s = [
            0.393 * c[0] + 0.769 * c[1] + 0.189 * c[2],
            0.349 * c[0] + 0.686 * c[1] + 0.168 * c[2],
            0.272 * c[0] + 0.534 * c[1] + 0.131 * c[2],
        ];
        [
            c[0] + (s[0] - c[0]) * a,
            c[1] + (s[1] - c[1]) * a,
            c[2] + (s[2] - c[2]) * a,
        ]
    });
}
pub fn threshold(img: &mut RgbaImage, t: f32) {
    map_rgb(img, |c| {
        [if luma(c[0], c[1], c[2]) * 255.0 >= t {
            1.0
        } else {
            0.0
        }; 3]
    });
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
    let t = [
        tint[0] as f32 / 255.0,
        tint[1] as f32 / 255.0,
        tint[2] as f32 / 255.0,
    ];
    let a = (amt / 100.0).clamp(0.0, 1.0);
    map_rgb(img, |c| {
        let g = luma(c[0], c[1], c[2]);
        let m = if g < 0.5 {
            t.map(|x| x * g * 2.0)
        } else {
            t.map(|x| x + (1.0 - x) * (g * 2.0 - 1.0))
        };
        [
            c[0] + (m[0] - c[0]) * a,
            c[1] + (m[1] - c[1]) * a,
            c[2] + (m[2] - c[2]) * a,
        ]
    });
}
/// Вырезает цвет (хромакей): пиксели ближе tol (0..100 %) к цвету становятся прозрачными.
pub fn keyout(img: &mut RgbaImage, key: Col, tol: f32, feather: f32) {
    let (t, f) = (tol / 100.0 * 441.7, (feather / 100.0 * 441.7).max(0.001));
    for p in img.pixels_mut() {
        let d = ((0..3)
            .map(|k| (p[k] as f32 - key[k] as f32).powi(2))
            .sum::<f32>())
        .sqrt();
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
            p[k] = (p[k] as f32 + amount / 100.0 * (p[k] as f32 - q[k] as f32)).clamp(0.0, 255.0)
                as u8;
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
            let px = if acc[3] > 0.0 {
                [
                    (acc[0] / acc[3]) as u8,
                    (acc[1] / acc[3]) as u8,
                    (acc[2] / acc[3]) as u8,
                    (acc[3] / n) as u8,
                ]
            } else {
                [0; 4]
            };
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
        let d = (((x as f32 + 0.5 - w / 2.0).powi(2) + (y as f32 + 0.5 - h / 2.0).powi(2)).sqrt()
            / r
            - 0.3)
            .max(0.0)
            / 0.7;
        let m = (d * d * (3.0 - 2.0 * d.min(1.0))).min(1.0) * strength / 100.0;
        for k in 0..3 {
            p[k] = (p[k] as f32 + (color[k] as f32 - p[k] as f32) * m) as u8;
        }
    }
}
/// emboss / edges по яркости; альфа сохраняется.
pub fn relief(img: &mut RgbaImage, edges: bool, strength: f32) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let l: Vec<f32> = img
        .pixels()
        .map(|p| luma(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0)
        .collect();
    let at = |x: i32, y: i32| l[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    let k = strength / 100.0 * 2.0;
    for y in 0..h {
        for x in 0..w {
            let gx = -at(x - 1, y - 1) - 2.0 * at(x - 1, y) - at(x - 1, y + 1)
                + at(x + 1, y - 1)
                + 2.0 * at(x + 1, y)
                + at(x + 1, y + 1);
            let gy = -at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1)
                + at(x - 1, y + 1)
                + 2.0 * at(x, y + 1)
                + at(x + 1, y + 1);
            let v = if edges {
                (gx * gx + gy * gy).sqrt() * k
            } else {
                0.5 + (gx + gy) * 0.5 * k
            };
            let v = (v.clamp(0.0, 1.0) * 255.0) as u8;
            let a = img.get_pixel(x as u32, y as u32)[3];
            img.put_pixel(x as u32, y as u32, Rgba([v, v, v, a]));
        }
    }
}

/// Перекрасить по яркости через градиент (gradient map): mix — сила подмешивания 0..1.
pub fn gradient_map(img: &mut RgbaImage, g: &Grad, mix: f32) {
    for p in img.pixels_mut() {
        if p[3] == 0 {
            continue;
        }
        let l = (luma(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0).clamp(0.0, 1.0);
        let c = g.at(l);
        for k in 0..3 {
            p[k] = (p[k] as f32 + (c[k] as f32 - p[k] as f32) * mix).clamp(0.0, 255.0) as u8;
        }
    }
}

#[derive(Clone, Copy)]
pub enum NoiseStyle {
    Perlin,
    Voronoi,
    Cells,
}
fn cell_point(cx: i32, cy: i32, seed: u32) -> (f32, f32) {
    let jx = hash2(cx, cy, seed);
    let jy = hash2(cx, cy, seed.wrapping_add(97));
    (cx as f32 + jx, cy as f32 + jy)
}
fn voronoi_t(x: i32, y: i32, seed: u32, scale: f32) -> f32 {
    let scale = scale.max(1.0);
    let (xf, yf) = (x as f32 / scale, y as f32 / scale);
    let (cx, cy) = (xf.floor() as i32, yf.floor() as i32);
    let mut best = f32::MAX;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (px, py) = cell_point(cx + ox, cy + oy, seed);
            best = best.min((px - xf).hypot(py - yf));
        }
    }
    (best / 1.5).min(1.0)
}
fn cells_t(x: i32, y: i32, seed: u32, scale: f32) -> f32 {
    let scale = scale.max(1.0);
    let (xf, yf) = (x as f32 / scale, y as f32 / scale);
    let (cx, cy) = (xf.floor() as i32, yf.floor() as i32);
    let (mut best, mut bid) = (f32::MAX, (cx, cy));
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (px, py) = cell_point(cx + ox, cy + oy, seed);
            let d = (px - xf).hypot(py - yf);
            if d < best {
                best = d;
                bid = (cx + ox, cy + oy);
            }
        }
    }
    hash2(bid.0, bid.1, seed.wrapping_add(13))
}
/// Процедурная заливка (не читает исходные пиксели, полностью перезаписывает цвет/альфу).
pub fn noise_fill(img: &mut RgbaImage, style: NoiseStyle, scale: f32, seed: u32, c1: Col, c2: Col) {
    let (w, h) = img.dimensions();
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let t = match style {
                NoiseStyle::Perlin => grain(x, y, seed, scale),
                NoiseStyle::Voronoi => voronoi_t(x, y, seed, scale),
                NoiseStyle::Cells => cells_t(x, y, seed, scale),
            }
            .clamp(0.0, 1.0);
            let mut px = [0u8; 4];
            for k in 0..4 {
                px[k] = (c1[k] as f32 + (c2[k] as f32 - c1[k] as f32) * t).round() as u8;
            }
            img.put_pixel(x as u32, y as u32, Rgba(px));
        }
    }
}

/// Направленное размытие (угол в градусах, 0 — вправо; distance — px).
pub fn motion_blur(img: &RgbaImage, angle: f32, distance: f32) -> RgbaImage {
    if distance <= 0.1 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    let steps = (distance.ceil() as usize).clamp(2, 64);
    let (dx, dy) = (angle.to_radians().cos(), angle.to_radians().sin());
    let mut src = img.clone();
    premul(&mut src);
    let mut acc = vec![[0f32; 4]; (w * h) as usize];
    for s in 0..steps {
        let t = (s as f32 / (steps as f32 - 1.0).max(1.0) - 0.5) * distance;
        let (ox, oy) = (dx * t, dy * t);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let sxi = (x as f32 - ox).round().clamp(0.0, (w - 1) as f32) as u32;
                let syi = (y as f32 - oy).round().clamp(0.0, (h - 1) as f32) as u32;
                let p = src.get_pixel(sxi, syi);
                let idx = (y as u32 * w + x as u32) as usize;
                for k in 0..4 {
                    acc[idx][k] += p[k] as f32;
                }
            }
        }
    }
    let mut out = RgbaImage::new(w, h);
    for (idx, p) in out.pixels_mut().enumerate() {
        for k in 0..4 {
            p.0[k] = (acc[idx][k] / steps as f32).round().clamp(0.0, 255.0) as u8;
        }
    }
    unpremul(&mut out);
    out
}

/// Зум-размытие от точки (cx,cy) в пикселях слоя; strength 0..100.
pub fn radial_blur(img: &RgbaImage, strength: f32, cx: f32, cy: f32) -> RgbaImage {
    if strength <= 0.1 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    let steps = 12usize;
    let mut src = img.clone();
    premul(&mut src);
    let mut acc = vec![[0f32; 4]; (w * h) as usize];
    let amt = (strength / 100.0 * 0.5).min(0.49);
    for s in 0..steps {
        let f = 1.0 - amt * (s as f32 / (steps as f32 - 1.0));
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let sx = cx + (x as f32 - cx) * f;
                let sy = cy + (y as f32 - cy) * f;
                let sxi = sx.round().clamp(0.0, (w - 1) as f32) as u32;
                let syi = sy.round().clamp(0.0, (h - 1) as f32) as u32;
                let p = src.get_pixel(sxi, syi);
                let idx = (y as u32 * w + x as u32) as usize;
                for k in 0..4 {
                    acc[idx][k] += p[k] as f32;
                }
            }
        }
    }
    let mut out = RgbaImage::new(w, h);
    for (idx, p) in out.pixels_mut().enumerate() {
        for k in 0..4 {
            p.0[k] = (acc[idx][k] / steps as f32).round().clamp(0.0, 255.0) as u8;
        }
    }
    unpremul(&mut out);
    out
}

/// Сглаживание с сохранением краёв (surface/selective blur): усредняет только похожие по цвету соседи.
pub fn surface_blur(img: &RgbaImage, radius: u32, threshold: f32) -> RgbaImage {
    let r = radius.max(1) as i32;
    let (w, h) = (img.width() as i32, img.height() as i32);
    let thr = threshold.max(0.1);
    let mut out = img.clone();
    for y in 0..h {
        for x in 0..w {
            let c0 = img.get_pixel(x as u32, y as u32);
            let mut acc = [0f32; 4];
            let mut wsum = 0f32;
            for dy in -r..=r {
                for dx in -r..=r {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let c = img.get_pixel(nx as u32, ny as u32);
                    let diff = ((c[0] as f32 - c0[0] as f32).powi(2)
                        + (c[1] as f32 - c0[1] as f32).powi(2)
                        + (c[2] as f32 - c0[2] as f32).powi(2))
                    .sqrt();
                    if diff <= thr {
                        for k in 0..4 {
                            acc[k] += c[k] as f32;
                        }
                        wsum += 1.0;
                    }
                }
            }
            if wsum > 0.0 {
                let mut px = [0u8; 4];
                for k in 0..4 {
                    px[k] = (acc[k] / wsum).round().clamp(0.0, 255.0) as u8;
                }
                out.put_pixel(x as u32, y as u32, Rgba(px));
            }
        }
    }
    out
}

/// Хроматические аберрации: сдвиг R/B каналов от центра на `amount` px (может быть отрицательным).
pub fn chromatic_aberration(img: &mut RgbaImage, amount: f32) {
    if amount.abs() < 0.01 {
        return;
    }
    let (w, h) = img.dimensions();
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let src = img.clone();
    let sample = |ch: usize, x: f32, y: f32| -> u8 {
        let xi = x.round().clamp(0.0, (w - 1) as f32) as u32;
        let yi = y.round().clamp(0.0, (h - 1) as f32) as u32;
        src.get_pixel(xi, yi)[ch]
    };
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        let (nx, ny) = (dx / cx.max(1.0), dy / cy.max(1.0));
        let rp = (x as f32 + nx * amount, y as f32 + ny * amount);
        let bp = (x as f32 - nx * amount, y as f32 - ny * amount);
        p[0] = sample(0, rp.0, rp.1);
        p[2] = sample(2, bp.0, bp.1);
    }
}

/// Сдвиг пикселей по карте смещения (map: R-канал -> X, G-канал -> Y, 128 — без сдвига).
pub fn displace(img: &mut RgbaImage, map: &RgbaImage, amount: f32, axis_x: bool, axis_y: bool) {
    let (w, h) = img.dimensions();
    let src = img.clone();
    for (x, y, p) in img.enumerate_pixels_mut() {
        let mp = map.get_pixel(x, y);
        let ox = if axis_x {
            (mp[0] as f32 / 255.0 - 0.5) * 2.0 * amount
        } else {
            0.0
        };
        let oy = if axis_y {
            (mp[1] as f32 / 255.0 - 0.5) * 2.0 * amount
        } else {
            0.0
        };
        let sx = (x as f32 + ox).round().clamp(0.0, (w - 1) as f32) as u32;
        let sy = (y as f32 + oy).round().clamp(0.0, (h - 1) as f32) as u32;
        *p = *src.get_pixel(sx, sy);
    }
}

fn sample_gray(m: &GrayImage, x: i32, y: i32) -> f32 {
    let (w, h) = m.dimensions();
    let xi = x.clamp(0, w as i32 - 1) as u32;
    let yi = y.clamp(0, h as i32 - 1) as u32;
    m.get_pixel(xi, yi)[0] as f32
}
/// Скос/рельеф по альфа-краю: подсвечивает/затемняет пиксели у границы прозрачности в направлении
/// света `angle` (градусы). depth — сила, soft — сглаживание границы (px, 0 — резко).
pub fn bevel(img: &mut RgbaImage, depth: f32, soft: f32, angle: f32) {
    let (w, h) = img.dimensions();
    let alpha = GrayImage::from_fn(w, h, |x, y| Luma([img.get_pixel(x, y)[3]]));
    let blurred = if soft > 0.0 {
        imageproc::filter::gaussian_blur_f32(&alpha, soft)
    } else {
        alpha
    };
    let (lx, ly) = (angle.to_radians().cos(), angle.to_radians().sin());
    let d = depth.max(0.0);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            if img.get_pixel(x as u32, y as u32)[3] == 0 {
                continue;
            }
            let gx = sample_gray(&blurred, x + 1, y) - sample_gray(&blurred, x - 1, y);
            let gy = sample_gray(&blurred, x, y + 1) - sample_gray(&blurred, x, y - 1);
            let shade = (gx * lx + gy * ly) * d / 255.0 * 4.0;
            let p = img.get_pixel_mut(x as u32, y as u32);
            for k in 0..3 {
                p[k] = (p[k] as f32 + shade).clamp(0.0, 255.0) as u8;
            }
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
pub fn shape(
    img: &mut RgbaImage,
    bb: (f32, f32, f32, f32),
    st: &Style,
    sdf: impl Fn(f32, f32) -> f32,
) {
    let m = st.stroke.map_or(0.0, |s| s.1) + 2.0;
    let (x0, y0, x1, y1) = (
        (bb.0 - m).floor() as i32,
        (bb.1 - m).floor() as i32,
        (bb.2 + m).ceil() as i32,
        (bb.3 + m).ceil() as i32,
    );
    for y in y0.max(0)..y1.min(img.height() as i32) {
        for x in x0.max(0)..x1.min(img.width() as i32) {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5);
            if let Some(c) = st.fill {
                put(img, x, y, c, (0.5 - d).clamp(0.0, 1.0), st.erase);
            }
            if let Some((c, w)) = st.stroke {
                put(
                    img,
                    x,
                    y,
                    c,
                    (0.5 - d).clamp(0.0, 1.0) * (d + w + 0.5).clamp(0.0, 1.0),
                    st.erase,
                );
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
    let (cx, cy, a, b) = (
        x + w / 2.0,
        y + h / 2.0,
        (w / 2.0).abs().max(0.01),
        (h / 2.0).abs().max(0.01),
    );
    move |px, py| {
        let (dx, dy) = (px - cx, py - cy);
        let k = ((dx / a).powi(2) + (dy / b).powi(2)).sqrt();
        let g = ((dx / (a * a)).powi(2) + (dy / (b * b)).powi(2)).sqrt();
        if g < 1e-9 {
            -a.min(b)
        } else {
            k * (k - 1.0) / g
        }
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
pub fn line(
    img: &mut RgbaImage,
    a: (f32, f32),
    b: (f32, f32),
    width: f32,
    color: Col,
    erase: bool,
) {
    let st = Style {
        fill: Some(color),
        stroke: None,
        erase,
    };
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = (dx * dx + dy * dy).max(1e-9);
    let hw = width / 2.0;
    shape(
        img,
        (
            a.0.min(b.0) - hw,
            a.1.min(b.1) - hw,
            a.0.max(b.0) + hw,
            a.1.max(b.1) + hw,
        ),
        &st,
        |px, py| {
            let t = (((px - a.0) * dx + (py - a.1) * dy) / l2).clamp(0.0, 1.0);
            ((px - a.0 - t * dx).powi(2) + (py - a.1 - t * dy).powi(2)).sqrt() - hw
        },
    );
}
pub fn polygon(img: &mut RgbaImage, pts: &[(f32, f32)], st: &Style) {
    if pts.len() < 3 {
        return;
    }
    if let Some(c) = st.fill {
        let (x0, y0) = (
            pts.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor(),
            pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor(),
        );
        let (x1, y1) = (
            pts.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil(),
            pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil(),
        );
        let (w, h, ss) = ((x1 - x0) as u32 + 1, (y1 - y0) as u32 + 1, 3u32);
        let mut m = GrayImage::new(w * ss, h * ss);
        let mut poly: Vec<imageproc::point::Point<i32>> = pts
            .iter()
            .map(|p| {
                imageproc::point::Point::new(
                    ((p.0 - x0) * ss as f32) as i32,
                    ((p.1 - y0) * ss as f32) as i32,
                )
            })
            .collect();
        if poly.first() == poly.last() {
            poly.pop();
        }
        if poly.len() >= 3 {
            imageproc::drawing::draw_polygon_mut(&mut m, &poly, Luma([255]));
        }
        for y in 0..h {
            for x in 0..w {
                let s: u32 = (0..ss * ss)
                    .map(|i| m.get_pixel(x * ss + i % ss, y * ss + i / ss)[0] as u32)
                    .sum();
                put(
                    img,
                    x as i32 + x0 as i32,
                    y as i32 + y0 as i32,
                    c,
                    s as f32 / (255.0 * (ss * ss) as f32),
                    st.erase,
                );
            }
        }
    }
    if let Some((c, w)) = st.stroke {
        for i in 0..pts.len() {
            line(img, pts[i], pts[(i + 1) % pts.len()], w, c, st.erase);
        }
    }
}
/// style: linear (angle° — 0 слева направо, 90 сверху вниз), radial, reflected, angle, diamond.
pub fn gradient(img: &mut RgbaImage, a: Col, b: Col, style: GradientStyle, angle: f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (dx, dy) = (x as f32 + 0.5 - w / 2.0, y as f32 + 0.5 - h / 2.0);
            let t = gradient_t(style, angle, w, h, dx, dy);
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
    let dist = |p: [u8; 4]| {
        ((0..4)
            .map(|k| (p[k] as f32 - t[k] as f32).powi(2))
            .sum::<f32>())
        .sqrt()
    };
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
        if x > 0 {
            st.push((x - 1, y));
        }
        if y > 0 {
            st.push((x, y - 1));
        }
        if x + 1 < w {
            st.push((x + 1, y));
        }
        if y + 1 < h {
            st.push((x, y + 1));
        }
    }
    for (x, y) in hits {
        put(img, x as i32, y as i32, color, 1.0, false);
    }
    n
}

// ---------- текст ----------
pub fn load_font(path: Option<&str>) -> Result<FontArc, String> {
    let p = path
        .map(String::from)
        .or_else(|| std::env::var("LOBO_FONT").ok());
    let bytes = match p {
        Some(p) => {
            std::fs::read(&p).map_err(|e| format!("не удалось прочитать шрифт '{p}': {e}"))?
        }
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
    let mut img = RgbaImage::new(
        (maxw + 2.0 * m).ceil() as u32,
        ((lines.len() as f32 - 1.0) * lh + sc.height() + 2.0 * m).ceil() as u32,
    );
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
                og.draw(|x, y, c| {
                    put(
                        img,
                        b.min.x as i32 + x as i32,
                        b.min.y as i32 + y as i32,
                        col,
                        c,
                        false,
                    )
                });
            }
        }
    };
    for (i, l) in lines.iter().enumerate() {
        let (ox, oy) = (m + (maxw - widths[i]) * o.align, m + i as f32 * lh);
        if o.outline > 0.0 {
            for k in 0..16 {
                let a = k as f32 / 16.0 * std::f32::consts::TAU;
                glyph(
                    &mut img,
                    l,
                    ox + a.cos() * o.outline,
                    oy + a.sin() * o.outline,
                    o.outline_color,
                );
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

pub fn mask_from_sdf(
    w: u32,
    h: u32,
    bb: (f32, f32, f32, f32),
    sdf: impl Fn(f32, f32) -> f32,
) -> GrayImage {
    let mut m = GrayImage::new(w, h);
    let (x0, y0) = (
        (bb.0.floor() as i32 - 1).max(0),
        (bb.1.floor() as i32 - 1).max(0),
    );
    let (x1, y1) = (
        (bb.2.ceil() as i32 + 1).min(w as i32),
        (bb.3.ceil() as i32 + 1).min(h as i32),
    );
    for y in y0..y1 {
        for x in x0..x1 {
            let d = sdf(x as f32 + 0.5, y as f32 + 0.5);
            m.put_pixel(
                x as u32,
                y as u32,
                Luma([((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8]),
            );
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
    polygon(
        &mut t,
        pts,
        &Style {
            fill: Some([255; 4]),
            stroke: None,
            erase: false,
        },
    );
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
    GrayImage::from_fn(m.width(), m.height(), |x, y| {
        Luma([255 - m.get_pixel(x, y)[0]])
    })
}
pub fn sel_feather(m: &GrayImage, r: f32) -> GrayImage {
    if r <= 0.0 {
        m.clone()
    } else {
        imageproc::filter::gaussian_blur_f32(m, r)
    }
}
/// Приближённый рост/сжатие маски покрытия на `n` пикселей (4-окрестность, без новых зависимостей).
/// n>0 — растёт (дилатация), n<0 — сжимается (эрозия). Форма углов ромбовидная, не евклидова —
/// достаточно для `path-offset`, но не истинный offset-контур Безье.
pub fn grow_mask(m: &GrayImage, n: i32) -> GrayImage {
    if n == 0 {
        return m.clone();
    }
    let grow = n > 0;
    let (w, h) = m.dimensions();
    let mut cur = m.clone();
    for _ in 0..n.unsigned_abs() {
        let src = cur.clone();
        let get = |x: i32, y: i32| -> u8 {
            if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                if grow {
                    0
                } else {
                    255
                }
            } else {
                src.get_pixel(x as u32, y as u32)[0]
            }
        };
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let mut v = get(x, y);
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let n2 = get(x + dx, y + dy);
                    v = if grow { v.max(n2) } else { v.min(n2) };
                }
                cur.put_pixel(x as u32, y as u32, Luma([v]));
            }
        }
    }
    cur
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
    let ok = |p: [u8; 4]| {
        ((0..4)
            .map(|k| (p[k] as f32 - t[k] as f32).powi(2))
            .sum::<f32>())
        .sqrt()
            <= lim
    };
    if !contiguous {
        for (x, y, p) in img.enumerate_pixels() {
            if ok(p.0) {
                m.put_pixel(x, y, Luma([255]));
            }
        }
        return m;
    }
    let mut st = vec![(sx, sy)];
    while let Some((x, y)) = st.pop() {
        if m.get_pixel(x, y)[0] != 0 || !ok(img.get_pixel(x, y).0) {
            continue;
        }
        m.put_pixel(x, y, Luma([255]));
        if x > 0 {
            st.push((x - 1, y));
        }
        if y > 0 {
            st.push((x, y - 1));
        }
        if x + 1 < w {
            st.push((x + 1, y));
        }
        if y + 1 < h {
            st.push((x, y + 1));
        }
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

// ---------- кисть: пресеты и динамика ----------
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum BrushTip {
    Round,
    Square,
    Calligraphy,
    Texture,
    Scatter,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrushDynamics {
    /// Разброс размера (0..1)
    pub size_jitter: f32,
    /// Разброс непрозрачности (0..1)
    pub opacity_jitter: f32,
    /// Разброс угла (0..1)
    pub angle_jitter: f32,
    /// Разброс округлости (0..1)
    pub roundness_jitter: f32,
    /// Разброс позиции (scatter) (0..1)
    pub scatter: f32,
    /// Разброс цвета (hue/sat/bright) (0..1)
    pub color_jitter: f32,
    /// Минимальный размер (0..1 от базового)
    pub min_size: f32,
    /// Минимальная непрозрачность (0..1)
    pub min_opacity: f32,
    /// Минимальная округлость (0..1)
    pub min_roundness: f32,
    /// Режим airbrush (накопление при удержании)
    pub airbrush: bool,
    /// Расстояние между отпечатками (0..1 от размера)
    pub spacing: f32,
    /// Наконечник (Calligraphy/Square) поворачивается по направлению движения мыши, а
    /// calligraphy_angle становится смещением к этому направлению — без этого каллиграфия и
    /// "природные" кисти (трава, листва, щетина) рисуют одной и той же формой в любую сторону.
    #[serde(default)]
    pub follow_direction: bool,
}

impl Default for BrushDynamics {
    fn default() -> Self {
        BrushDynamics {
            size_jitter: 0.0,
            opacity_jitter: 0.0,
            angle_jitter: 0.0,
            roundness_jitter: 0.0,
            scatter: 0.0,
            color_jitter: 0.0,
            min_size: 0.1,
            min_opacity: 0.1,
            min_roundness: 0.1,
            airbrush: false,
            spacing: 0.25,
            follow_direction: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BrushPreset {
    pub name: String,
    /// Категория в паке пресетов (для группировки в UI).
    #[serde(default = "default_group")]
    pub group: String,
    pub tip: BrushTip,
    pub size: f32,
    pub hardness: f32,
    pub opacity: f32,
    pub dynamics: BrushDynamics,
    /// Для Texture — имя процедурной зернистости ("paper", "canvas", "charcoal", ...; любая
    /// строка даёт свой детерминированный узор, см. `grain`).
    pub texture: Option<String>,
    /// Угол наконечника (градусы): ориентация каллиграфического пера или повёрнутого квадрата.
    pub calligraphy_angle: f32,
    /// Округлость каллиграфии (0..1, 1 — круг, меньше — более плоское перо).
    pub calligraphy_roundness: f32,
}

fn default_group() -> String {
    "Общие".into()
}

impl Default for BrushPreset {
    fn default() -> Self {
        BrushPreset {
            name: "Round".into(),
            group: default_group(),
            tip: BrushTip::Round,
            size: 24.0,
            hardness: 0.7,
            opacity: 1.0,
            dynamics: BrushDynamics::default(),
            texture: None,
            calligraphy_angle: 0.0,
            calligraphy_roundness: 1.0,
        }
    }
}

impl BrushPreset {
    pub fn round(size: f32, hardness: f32, opacity: f32) -> Self {
        BrushPreset {
            name: "Round".into(),
            tip: BrushTip::Round,
            size,
            hardness,
            opacity,
            ..Default::default()
        }
    }
    pub fn square(size: f32, hardness: f32, opacity: f32) -> Self {
        BrushPreset {
            name: "Square".into(),
            tip: BrushTip::Square,
            size,
            hardness,
            opacity,
            ..Default::default()
        }
    }
    pub fn calligraphy(size: f32, angle: f32, roundness: f32, opacity: f32) -> Self {
        BrushPreset {
            name: "Calligraphy".into(),
            tip: BrushTip::Calligraphy,
            size,
            hardness: 1.0,
            opacity,
            calligraphy_angle: angle,
            calligraphy_roundness: roundness,
            ..Default::default()
        }
    }
    pub fn scatter(size: f32, scatter: f32, opacity: f32) -> Self {
        let mut d = BrushDynamics::default();
        d.scatter = scatter;
        d.size_jitter = 0.3;
        d.opacity_jitter = 0.2;
        BrushPreset {
            name: "Scatter".into(),
            tip: BrushTip::Scatter,
            size,
            hardness: 0.5,
            opacity,
            dynamics: d,
            ..Default::default()
        }
    }
    pub fn texture(size: f32, texture: String, opacity: f32) -> Self {
        BrushPreset {
            name: "Texture".into(),
            tip: BrushTip::Texture,
            size,
            hardness: 0.5,
            opacity,
            texture: Some(texture),
            ..Default::default()
        }
    }
}

// ---------- пак встроенных пресетов ----------
// Состав и параметры адаптированы из пака кистей photocraft (MIT/Apache-2.0, crates/paint/src/presets.rs:
// General/Dry Media/Wet Media/Special Effects Brushes) под движок этого проекта: там, где photocraft
// использует сэмплированные образы наконечников (procedural.rs), здесь — процедурное зерно `grain`
// и геометрические наконечники (Square/Calligraphy), плюс дрожание параметров (BrushDynamics).
pub fn builtin_brushes() -> Vec<BrushPreset> {
    fn p(group: &str, name: &str, preset: BrushPreset) -> BrushPreset {
        BrushPreset {
            name: name.into(),
            group: group.into(),
            ..preset
        }
    }
    fn d(f: impl FnOnce(&mut BrushDynamics)) -> BrushDynamics {
        let mut v = BrushDynamics::default();
        f(&mut v);
        v
    }
    const GENERAL: &str = "Общие";
    const DRY: &str = "Сухие материалы";
    const WET: &str = "Мокрые материалы";
    const FX: &str = "Спецэффекты";
    vec![
        // ----- General Brushes -----
        p(GENERAL, "Мягкая круглая", BrushPreset::round(30.0, 0.25, 1.0)),
        p(GENERAL, "Жёсткая круглая", BrushPreset::round(16.0, 1.0, 1.0)),
        p(
            GENERAL,
            "Аэрограф мягкий",
            BrushPreset {
                tip: BrushTip::Round,
                size: 64.0,
                hardness: 0.12,
                opacity: 0.35,
                dynamics: d(|v| {
                    v.airbrush = true;
                    v.spacing = 0.06;
                    v.opacity_jitter = 0.15;
                    v.min_opacity = 0.5;
                }),
                ..Default::default()
            },
        ),
        p(
            GENERAL,
            "Каллиграфическое перо",
            BrushPreset::calligraphy(28.0, 45.0, 0.22, 1.0),
        ),
        p(
            GENERAL,
            "Плоская кисть",
            BrushPreset::calligraphy(42.0, 0.0, 0.16, 1.0),
        ),
        // ----- Dry Media Brushes -----
        p(
            DRY,
            "Твёрдый карандаш",
            BrushPreset {
                tip: BrushTip::Round,
                size: 6.0,
                hardness: 1.0,
                opacity: 0.9,
                dynamics: d(|v| v.spacing = 0.08),
                ..Default::default()
            },
        ),
        p(
            DRY,
            "Мягкий карандаш",
            BrushPreset {
                tip: BrushTip::Round,
                size: 10.0,
                hardness: 0.6,
                opacity: 0.7,
                dynamics: d(|v| {
                    v.size_jitter = 0.15;
                    v.min_size = 0.6;
                }),
                ..Default::default()
            },
        ),
        p(
            DRY,
            "Мел",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 34.0,
                hardness: 0.4,
                opacity: 0.55,
                dynamics: d(|v| {
                    v.size_jitter = 0.4;
                    v.opacity_jitter = 0.3;
                    v.roundness_jitter = 0.3;
                    v.scatter = 0.3;
                    v.min_size = 0.3;
                    v.min_opacity = 0.3;
                }),
                ..Default::default()
            },
        ),
        p(
            DRY,
            "Уголь",
            BrushPreset {
                tip: BrushTip::Texture,
                size: 46.0,
                hardness: 0.35,
                opacity: 0.8,
                texture: Some("charcoal".into()),
                dynamics: d(|v| {
                    v.size_jitter = 0.25;
                    v.angle_jitter = 0.5;
                    v.color_jitter = 0.05;
                }),
                ..Default::default()
            },
        ),
        p(
            DRY,
            "Пастель",
            BrushPreset {
                tip: BrushTip::Texture,
                size: 50.0,
                hardness: 0.3,
                opacity: 0.7,
                texture: Some("paper".into()),
                dynamics: d(|v| {
                    v.size_jitter = 0.2;
                    v.opacity_jitter = 0.2;
                }),
                ..Default::default()
            },
        ),
        p(
            DRY,
            "Восковой мелок",
            BrushPreset {
                tip: BrushTip::Texture,
                size: 38.0,
                hardness: 0.5,
                opacity: 0.75,
                texture: Some("wax".into()),
                dynamics: d(|v| v.roundness_jitter = 0.3),
                ..Default::default()
            },
        ),
        p(
            DRY,
            "Сухая щетина",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 44.0,
                hardness: 0.45,
                opacity: 0.6,
                dynamics: d(|v| {
                    v.scatter = 0.5;
                    v.size_jitter = 0.3;
                    v.angle_jitter = 1.0;
                    v.roundness_jitter = 0.4;
                    v.min_roundness = 0.2;
                }),
                ..Default::default()
            },
        ),
        p(
            DRY,
            "Грабли",
            BrushPreset {
                tip: BrushTip::Calligraphy,
                size: 50.0,
                hardness: 0.8,
                opacity: 1.0,
                calligraphy_roundness: 0.12,
                dynamics: d(|v| {
                    v.scatter = 0.15;
                    v.size_jitter = 0.1;
                    v.follow_direction = true;
                }),
                ..Default::default()
            },
        ),
        // ----- Wet Media Brushes -----
        p(
            WET,
            "Акварель заливка",
            BrushPreset {
                tip: BrushTip::Round,
                size: 70.0,
                hardness: 0.1,
                opacity: 0.25,
                dynamics: d(|v| v.airbrush = true),
                ..Default::default()
            },
        ),
        p(
            WET,
            "Акварель — мокрый край",
            BrushPreset {
                tip: BrushTip::Texture,
                size: 55.0,
                hardness: 0.2,
                opacity: 0.4,
                texture: Some("wet-edge".into()),
                dynamics: d(|v| {
                    v.opacity_jitter = 0.2;
                    v.scatter = 0.1;
                }),
                ..Default::default()
            },
        ),
        p(
            WET,
            "Акварель — соль",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 36.0,
                hardness: 0.3,
                opacity: 0.5,
                dynamics: d(|v| {
                    v.scatter = 0.6;
                    v.size_jitter = 0.5;
                    v.opacity_jitter = 0.4;
                    v.min_size = 0.2;
                    v.min_opacity = 0.2;
                }),
                ..Default::default()
            },
        ),
        p(
            WET,
            "Чернильное перо",
            BrushPreset {
                tip: BrushTip::Round,
                size: 8.0,
                hardness: 1.0,
                opacity: 1.0,
                dynamics: d(|v| v.spacing = 0.05),
                ..Default::default()
            },
        ),
        p(
            WET,
            "Тушь — размыв",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 60.0,
                hardness: 0.15,
                opacity: 0.3,
                dynamics: d(|v| {
                    v.scatter = 0.2;
                    v.opacity_jitter = 0.3;
                }),
                ..Default::default()
            },
        ),
        p(
            WET,
            "Масляная щетина",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 42.0,
                hardness: 0.6,
                opacity: 0.85,
                dynamics: d(|v| {
                    v.scatter = 0.25;
                    v.angle_jitter = 0.3;
                    v.size_jitter = 0.2;
                    v.roundness_jitter = 0.2;
                }),
                ..Default::default()
            },
        ),
        p(
            WET,
            "Гуашь плоская",
            BrushPreset::calligraphy(36.0, 90.0, 0.4, 1.0),
        ),
        // ----- Special Effects Brushes -----
        p(
            FX,
            "Брызги",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 26.0,
                hardness: 0.5,
                opacity: 0.9,
                dynamics: d(|v| {
                    v.scatter = 1.0;
                    v.size_jitter = 0.6;
                    v.opacity_jitter = 0.4;
                    v.min_size = 0.15;
                    v.min_opacity = 0.3;
                }),
                ..Default::default()
            },
        ),
        p(
            FX,
            "Точки",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 10.0,
                hardness: 1.0,
                opacity: 1.0,
                dynamics: d(|v| {
                    v.scatter = 1.0;
                    v.size_jitter = 0.3;
                    v.min_size = 0.4;
                    v.spacing = 1.0;
                }),
                ..Default::default()
            },
        ),
        p(
            FX,
            "Конфетти",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 14.0,
                hardness: 0.8,
                opacity: 1.0,
                dynamics: d(|v| {
                    v.scatter = 1.0;
                    v.color_jitter = 0.6;
                    v.size_jitter = 0.4;
                    v.angle_jitter = 1.0;
                    v.min_size = 0.3;
                }),
                ..Default::default()
            },
        ),
        p(
            FX,
            "Листва",
            BrushPreset {
                tip: BrushTip::Calligraphy,
                size: 30.0,
                hardness: 0.7,
                opacity: 1.0,
                calligraphy_angle: 30.0,
                calligraphy_roundness: 0.2,
                dynamics: d(|v| {
                    v.scatter = 0.4;
                    v.angle_jitter = 0.6;
                    v.color_jitter = 0.15;
                    v.size_jitter = 0.3;
                    v.follow_direction = true;
                }),
                ..Default::default()
            },
        ),
        p(
            FX,
            "Трава",
            BrushPreset {
                tip: BrushTip::Calligraphy,
                size: 24.0,
                hardness: 0.7,
                opacity: 1.0,
                calligraphy_angle: 90.0,
                calligraphy_roundness: 0.1,
                dynamics: d(|v| {
                    v.scatter = 0.5;
                    v.angle_jitter = 0.4;
                    v.size_jitter = 0.3;
                    v.min_roundness = 0.05;
                    v.follow_direction = true;
                }),
                ..Default::default()
            },
        ),
        p(
            FX,
            "Блёстки",
            BrushPreset {
                tip: BrushTip::Scatter,
                size: 12.0,
                hardness: 1.0,
                opacity: 1.0,
                dynamics: d(|v| {
                    v.scatter = 1.0;
                    v.size_jitter = 0.5;
                    v.color_jitter = 0.3;
                    v.opacity_jitter = 0.3;
                    v.min_size = 0.2;
                    v.min_opacity = 0.4;
                }),
                ..Default::default()
            },
        ),
        p(
            FX,
            "Текстура холста",
            BrushPreset {
                tip: BrushTip::Texture,
                size: 48.0,
                hardness: 0.4,
                opacity: 0.6,
                texture: Some("canvas".into()),
                ..Default::default()
            },
        ),
        p(
            FX,
            "Текстура губки",
            BrushPreset {
                tip: BrushTip::Texture,
                size: 40.0,
                hardness: 0.35,
                opacity: 0.55,
                texture: Some("sponge".into()),
                dynamics: d(|v| {
                    v.scatter = 0.2;
                    v.size_jitter = 0.2;
                }),
                ..Default::default()
            },
        ),
    ]
}

// ---------- кисть ----------
// Движок: круглый отпечаток с мягким спадом (гаусс за ядром), шаг по дистанции (spacing),
// сглаживание входа (экспоненциальное), накопление непрозрачности до потолка opacity.
// Таблица жёсткости и шаг по умолчанию взяты из photocraft (MIT/Apache-2.0, crates/paint).
const TIP_TABLE: [(f32, f32); 11] = [
    (0.00, 0.664),
    (0.14, 0.58),
    (0.28, 0.50),
    (0.40, 0.44),
    (0.52, 0.36),
    (0.63, 0.29),
    (0.70, 0.24),
    (0.78, 0.19),
    (0.84, 0.15),
    (0.89, 0.11),
    (1.00, 0.0),
];
const TIP_EDGE_PX: f32 = 1.2;
/// Ядро (полная непрозрачность) и ширина мягкого края в пикселях для радиуса r и жёсткости 0..1.
pub fn tip_shape(r: f32, hard: f32) -> (f32, f32) {
    let h = (if hard.is_nan() {
        0.0
    } else {
        hard.clamp(0.0, 1.0)
    }) * 10.0;
    let i = (h.floor() as usize).min(9);
    let t = h - i as f32;
    let (a, b) = (TIP_TABLE[i], TIP_TABLE[i + 1]);
    let (r0, sh) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let r = if r.is_finite() { r.max(0.0) } else { 0.0 };
    let edge = TIP_EDGE_PX.min(0.3 * r).max(0.25);
    (
        (r0 * r).min(r - edge).max(0.0),
        (sh * r).max(edge).max(1e-3),
    )
}
/// Спад отпечатка на расстоянии d от центра (1 в ядре, гаусс в мягком крае).
pub fn tip_falloff(d: f32, r0: f32, sh: f32) -> f32 {
    if d <= r0 {
        1.0
    } else {
        let x = (d - r0) / sh;
        (-x * x).exp()
    }
}
/// Доля пути, которую сглаживание проходит за один отсчёт мыши (1 — без сглаживания).
pub fn smooth_pull(amount: f32) -> f32 {
    (1.0 - amount.clamp(0.0, 0.95)).max(0.05)
}

// ---------- форма наконечника, дрожание параметров, процедурное зерно ----------
// Генератор отпечатков для Square/Calligraphy (эллиптическая/чебышёвская метрика расстояния вместо
// круглой) и дрожание параметров по пресету (BrushDynamics) адаптированы по духу с подхода photocraft
// (crates/paint/src/render.rs — расстояние зависит от формы наконечника, dynamics.rs — дрожание по
// отпечатку); процедурная зернистость `grain` — минимальный аналог photocraft/procedural.rs
// (там — tileable value-noise текстуры без файлов-образов; здесь — тот же принцип однослойным шумом).

/// Расстояние от центра отпечатка с учётом формы наконечника: Round — евклидово, Square — чебышёвское
/// (повёрнутое на angle_deg), Calligraphy — эллиптическое (сплющено по perpendicular-оси в 1/roundness раз).
fn tip_distance(tip: BrushTip, dx: f32, dy: f32, angle_deg: f32, roundness: f32) -> f32 {
    match tip {
        BrushTip::Square => {
            let (s, c) = angle_deg.to_radians().sin_cos();
            let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
            u.abs().max(v.abs())
        }
        BrushTip::Calligraphy => {
            let (s, c) = angle_deg.to_radians().sin_cos();
            let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
            (u * u + (v / roundness.max(0.02)).powi(2)).sqrt()
        }
        _ => dx.hypot(dy),
    }
}

/// Детерминированный xorshift32: следующее число 0..1 и обновление состояния.
fn jitter01(state: &mut u32) -> f32 {
    let mut x = if *state == 0 { 0x9E3779B9 } else { *state };
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    (x >> 8) as f32 / 16_777_216.0
}

/// Хэш пары координат + зерно в 0..1 (используется и для rng-посева, и для процедурного шума).
fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    h ^= h >> 13;
    h = h.wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 0x00FF_FFFF as f32
}

/// Сид по строке имени текстуры — у разных имён разное зерно.
fn texture_seed(name: &Option<String>) -> u32 {
    name.as_deref().map_or(0, |s| {
        s.bytes()
            .fold(2_166_136_261u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619))
    })
}

/// Процедурная billinear-сглаженная зернистость в точке (x,y): аналог photocraft `procedural::pattern`
/// без файлов-ассетов — повторяемый value-noise, масштаб в пикселях задаёт зерно/крупность.
pub fn grain(x: i32, y: i32, seed: u32, scale: f32) -> f32 {
    let scale = scale.max(1.0);
    let (xf, yf) = (x as f32 / scale, y as f32 / scale);
    let (x0, y0) = (xf.floor() as i32, yf.floor() as i32);
    let (tx, ty) = (xf - x0 as f32, yf - y0 as f32);
    let sm = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (sm(tx), sm(ty));
    let v00 = hash2(x0, y0, seed);
    let v10 = hash2(x0 + 1, y0, seed);
    let v01 = hash2(x0, y0 + 1, seed);
    let v11 = hash2(x0 + 1, y0 + 1, seed);
    let a = v00 + (v10 - v00) * sx;
    let b = v01 + (v11 - v01) * sx;
    a + (b - a) * sy
}

/// Дрожание цвета отпечатка (оттенок/насыщенность/яркость) силой amount (0..1).
fn jitter_color(c: Col, amount: f32, rng: &mut u32) -> Col {
    if amount <= 0.0 {
        return c;
    }
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let maxc = r.max(g).max(b);
    let minc = r.min(g).min(b);
    let dlt = maxc - minc;
    let mut h = if dlt <= 1e-6 {
        0.0
    } else if maxc == r {
        60.0 * (((g - b) / dlt).rem_euclid(6.0))
    } else if maxc == g {
        60.0 * ((b - r) / dlt + 2.0)
    } else {
        60.0 * ((r - g) / dlt + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let s = if maxc <= 1e-6 { 0.0 } else { dlt / maxc };
    let v = maxc;
    let h2 = (h + (jitter01(rng) * 2.0 - 1.0) * 60.0 * amount).rem_euclid(360.0);
    let s2 = (s + (jitter01(rng) * 2.0 - 1.0) * 0.5 * amount).clamp(0.0, 1.0);
    let v2 = (v + (jitter01(rng) * 2.0 - 1.0) * 0.3 * amount).clamp(0.0, 1.0);
    let cc = v2 * s2;
    let x = cc * (1.0 - ((h2 / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v2 - cc;
    let (r1, g1, b1) = match (h2 / 60.0) as i32 {
        0 => (cc, x, 0.0),
        1 => (x, cc, 0.0),
        2 => (0.0, cc, x),
        3 => (0.0, x, cc),
        4 => (x, 0.0, cc),
        _ => (cc, 0.0, x),
    };
    [
        ((r1 + m) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
        c[3],
    ]
}

pub struct Stroke {
    before: RgbaImage,
    /// Накопленная непрозрачность штриха (0..opacity).
    cov: Vec<f32>,
    /// Последний цвет, попавший в пиксель (используется только при color_jitter > 0).
    colbuf: Vec<Col>,
    wsel: Option<Vec<f32>>,
    pub color: Col,
    pub erase: bool,
    opacity: f32,
    flow: f32,
    r: f32,
    hard: f32,
    step: f32,
    pull: f32,
    /// Форма наконечника и её дрожание по пресету (BrushPreset::tip/dynamics/calligraphy_*).
    tip: BrushTip,
    cal_angle: f32,
    cal_round: f32,
    /// Направление движения (градусы) по последнему реальному шагу — используется, когда
    /// dynamics.follow_direction включён (см. tip_distance/stamp_one).
    last_dir: f32,
    dynamics: BrushDynamics,
    texture_seed: u32,
    rng: u32,
    raw: Option<(f32, f32)>,
    pos: Option<(f32, f32)>,
    dab: Option<(f32, f32)>,
    dirty: (i32, i32, i32, i32),
}

impl Stroke {
    /// size — диаметр в пикселях холста; hardness, opacity — 0..1 (opacity — потолок штриха).
    pub fn new(
        l: &Layer,
        sel: Option<&GrayImage>,
        color: Col,
        erase: bool,
        size: f32,
        hardness: f32,
        opacity: f32,
    ) -> Stroke {
        let k = ((l.sx.abs() + l.sy.abs()) / 2.0).max(1e-3);
        let r = (size / 2.0 / k).max(0.5);
        let (w, h) = l.img.dimensions();
        Stroke {
            before: (*l.img).clone(),
            cov: vec![0.0; (w * h) as usize],
            colbuf: vec![color; (w * h) as usize],
            wsel: sel.map(|m| layer_weights(l, m)),
            color,
            erase,
            opacity: opacity.clamp(0.0, 1.0),
            flow: 0.5,
            r,
            hard: hardness.clamp(0.0, 1.0),
            step: (2.0 * r * 0.25).max(0.5),
            pull: smooth_pull(0.35),
            tip: BrushTip::Round,
            cal_angle: 0.0,
            cal_round: 1.0,
            last_dir: 0.0,
            dynamics: BrushDynamics::default(),
            texture_seed: 0,
            rng: hash2(size as i32, (opacity * 1000.0) as i32, 1).to_bits(),
            raw: None,
            pos: None,
            dab: None,
            dirty: (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
        }
    }

    /// Создаёт новый штрих с пресетом кисти: форма наконечника (tip) и дрожание параметров
    /// (dynamics) пресета применяются к каждому отпечатку — см. `stamp_one`.
    pub fn new_with_preset(
        l: &Layer,
        sel: Option<&GrayImage>,
        color: Col,
        erase: bool,
        preset: &BrushPreset,
    ) -> Stroke {
        let k = ((l.sx.abs() + l.sy.abs()) / 2.0).max(1e-3);
        let r = (preset.size / 2.0 / k).max(0.5);
        let (w, h) = l.img.dimensions();
        // Airbrush: у нас нет "времени простоя", поэтому приближаем накопление под курсором
        // более частыми перекрывающимися отпечатками вдоль пути (меньший шаг).
        let spacing = preset.dynamics.spacing * if preset.dynamics.airbrush { 0.4 } else { 1.0 };
        let seed = preset
            .name
            .bytes()
            .fold(0x811C_9DC5u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619))
            ^ (preset.size.to_bits());
        Stroke {
            before: (*l.img).clone(),
            cov: vec![0.0; (w * h) as usize],
            colbuf: vec![color; (w * h) as usize],
            wsel: sel.map(|m| layer_weights(l, m)),
            color,
            erase,
            opacity: preset.opacity.clamp(0.0, 1.0),
            flow: 0.5,
            r,
            hard: preset.hardness.clamp(0.0, 1.0),
            step: (2.0 * r * spacing).max(0.5),
            pull: smooth_pull(0.35),
            tip: preset.tip,
            cal_angle: preset.calligraphy_angle,
            cal_round: preset.calligraphy_roundness.clamp(0.02, 1.0),
            last_dir: 0.0,
            dynamics: preset.dynamics,
            texture_seed: texture_seed(&preset.texture),
            rng: if seed == 0 { 1 } else { seed },
            raw: None,
            pos: None,
            dab: None,
            dirty: (i32::MAX, i32::MAX, i32::MIN, i32::MIN),
        }
    }

    /// Один основной отпечаток в точке c, плюс дополнительные рассеянные отпечатки (Scatter).
    fn stamp(&mut self, c: (f32, f32)) {
        if !(c.0.is_finite() && c.1.is_finite()) {
            return;
        }
        self.stamp_one(c, 1.0);
        if self.tip == BrushTip::Scatter && self.dynamics.scatter > 0.0 {
            let extra = 1 + (self.dynamics.scatter * 3.0).round() as i32;
            for _ in 0..extra {
                let ang = jitter01(&mut self.rng) * std::f32::consts::TAU;
                let dist = jitter01(&mut self.rng) * self.dynamics.scatter * self.r * 1.6;
                let off = (c.0 + ang.cos() * dist, c.1 + ang.sin() * dist);
                self.stamp_one(off, 0.65);
            }
        }
    }

    /// Ставит один отпечаток в точке c с весом weight (0..1, используется для вторичных
    /// рассеянных отпечатков), применяя дрожание параметров (BrushDynamics) этого пресета.
    fn stamp_one(&mut self, c: (f32, f32), weight: f32) {
        if !(c.0.is_finite() && c.1.is_finite()) {
            return;
        }
        let (w, h) = self.before.dimensions();
        let dy = &self.dynamics;
        let size_k = (1.0 - dy.size_jitter * jitter01(&mut self.rng)).max(dy.min_size);
        let op_k = (1.0 - dy.opacity_jitter * jitter01(&mut self.rng)).max(dy.min_opacity);
        let round_k = (self.cal_round * (1.0 - dy.roundness_jitter * jitter01(&mut self.rng)))
            .max(dy.min_roundness.min(self.cal_round));
        let base_angle = if dy.follow_direction {
            self.last_dir + self.cal_angle
        } else {
            self.cal_angle
        };
        let angle_k = base_angle + (jitter01(&mut self.rng) * 2.0 - 1.0) * 180.0 * dy.angle_jitter;
        let r_i = (self.r * size_k).max(0.3);
        let (r0, sh) = tip_shape(r_i, self.hard);
        let reach = r0 + 2.6 * sh;
        // Чебышёвская метрика (Square) повёрнута — её осевые границы шире на sqrt(2).
        let margin = if self.tip == BrushTip::Square {
            std::f32::consts::SQRT_2
        } else {
            1.0
        };
        let reach_b = reach * margin;
        let col = if dy.color_jitter > 0.0 {
            jitter_color(self.color, dy.color_jitter, &mut self.rng)
        } else {
            self.color
        };
        let ceiling = (self.opacity * op_k * weight).clamp(0.0, self.opacity);
        let (x0, y0) = (
            ((c.0 - reach_b - 1.0).floor() as i32).max(0),
            ((c.1 - reach_b - 1.0).floor() as i32).max(0),
        );
        let (x1, y1) = (
            ((c.0 + reach_b + 1.0).ceil() as i32).min(w as i32),
            ((c.1 + reach_b + 1.0).ceil() as i32).min(h as i32),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy_) = (x as f32 + 0.5 - c.0, y as f32 + 0.5 - c.1);
                let d = tip_distance(self.tip, dx, dy_, angle_k, round_k);
                let mut f = tip_falloff(d, r0, sh) * self.flow;
                if self.tip == BrushTip::Texture {
                    let g = grain(x, y, self.texture_seed, (r_i * 0.6).max(2.0));
                    f *= 0.35 + 0.65 * g;
                }
                if f <= 0.0 {
                    continue;
                }
                let i = (y as u32 * w + x as u32) as usize;
                // накопление к потолку: каждый отпечаток добавляет долю (ceiling - cov)
                self.cov[i] = (self.cov[i] + (ceiling - self.cov[i]) * f).clamp(0.0, self.opacity);
                if dy.color_jitter > 0.0 {
                    self.colbuf[i] = col;
                }
            }
        }
        self.dirty = (
            self.dirty.0.min(x0),
            self.dirty.1.min(y0),
            self.dirty.2.max(x1),
            self.dirty.3.max(y1),
        );
    }

    /// Ставит отпечатки вдоль пути от последнего до target с шагом step.
    fn walk_to(&mut self, target: (f32, f32)) {
        let Some(mut cur) = self.dab else { return };
        loop {
            let (dx, dy) = (target.0 - cur.0, target.1 - cur.1);
            let d = dx.hypot(dy);
            if d < self.step {
                break;
            }
            self.last_dir = dy.atan2(dx).to_degrees();
            cur = (cur.0 + dx / d * self.step, cur.1 + dy / d * self.step);
            self.stamp(cur);
        }
        self.dab = Some(cur);
    }

    /// Добавляет точку (в координатах слоя). Сглаживание: позиция догоняет курсор долей pull.
    pub fn add(&mut self, p: (f32, f32)) {
        if !(p.0.is_finite() && p.1.is_finite()) {
            return;
        }
        self.raw = Some(p);
        match (self.pos, self.dab) {
            (Some(q), Some(_)) => {
                let np = (q.0 + (p.0 - q.0) * self.pull, q.1 + (p.1 - q.1) * self.pull);
                self.pos = Some(np);
                self.walk_to(np);
            }
            _ => {
                self.pos = Some(p);
                self.dab = Some(p);
                self.stamp(p);
            }
        }
    }

    /// Дотягивает сглаженную линию до последней точки курсора.
    pub fn finish(&mut self) {
        if let Some(r) = self.raw {
            self.pos = Some(r);
            self.walk_to(r);
        }
    }

    /// Записывает штрих в слой поверх исходного состояния (вызывается после каждой точки).
    pub fn apply(&self, l: &mut Layer) {
        let (x0, y0, x1, y1) = (
            self.dirty.0.max(0),
            self.dirty.1.max(0),
            self.dirty.2,
            self.dirty.3,
        );
        let w = self.before.width();
        let img = l.img_mut();
        let jitter_col = self.dynamics.color_jitter > 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y as u32 * w + x as u32) as usize;
                let mut c = self.cov[i];
                if c <= 0.0 {
                    continue;
                }
                c *= self.wsel.as_ref().map_or(1.0, |s| s[i]);
                img.put_pixel(
                    x as u32,
                    y as u32,
                    *self.before.get_pixel(x as u32, y as u32),
                );
                let col = if jitter_col { self.colbuf[i] } else { self.color };
                put(img, x, y, col, c, self.erase);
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
    let a = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
            0.0
        } else {
            img.get_pixel(x as u32, y as u32)[3] as f32 / 255.0
        }
    };
    let emit = |x: i32, y: i32| if inside { 1.0 - a(x, y) } else { a(x, y) };
    let offs: Vec<(i32, i32, f32)> = (-ri..=ri)
        .flat_map(|dy| (-ri..=ri).map(move |dx| (dx, dy)))
        .filter_map(|(dx, dy)| {
            let wt = (r + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
            (wt > 0.0).then_some((dx, dy, wt))
        })
        .collect();
    let mut m = vec![0f32; (w * h) as usize];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let e = emit(x, y);
            if e <= 0.0
                || (e >= 1.0
                    && ![(1, 0), (-1, 0), (0, 1), (0, -1)]
                        .iter()
                        .any(|(dx, dy)| emit(x + dx, y + dy) < 1.0))
            {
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
    let mut out = if inside {
        img.clone()
    } else {
        RgbaImage::new(w, h)
    };
    for y in 0..h {
        for x in 0..w {
            let k = m[(y * w + x) as usize];
            if inside {
                put(
                    &mut out,
                    x as i32,
                    y as i32,
                    color,
                    k * img.get_pixel(x, y)[3] as f32 / 255.0,
                    false,
                );
            } else {
                put(&mut out, x as i32, y as i32, color, k, false);
                put(
                    &mut out,
                    x as i32,
                    y as i32,
                    img.get_pixel(x, y).0,
                    1.0,
                    false,
                );
            }
        }
    }
    out
}

/// Градиент между двумя точками (p0 — начало/центр, p1 — конец/край). Для Linear/Reflected —
/// p0→p1 задаёт направление и длину одного прохода; для Radial/Diamond — p0 центр, |p1-p0| радиус;
/// для Angle — p0 центр, направление на p1 задаёт угол нулевой фазы.
pub fn gradient_between(img: &mut RgbaImage, a: Col, b: Col, style: GradientStyle, p0: (f32, f32), p1: (f32, f32)) {
    let (ddx, ddy) = (p1.0 - p0.0, p1.1 - p0.1);
    let len = ddx.hypot(ddy).max(1e-6);
    let angle_rad = ddy.atan2(ddx);
    let (sn, co) = angle_rad.sin_cos();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (px, py) = (x as f32 + 0.5 - p0.0, y as f32 + 0.5 - p0.1);
            let along = px * co + py * sn;
            let across = -px * sn + py * co;
            let t = match style {
                GradientStyle::Linear => along / len,
                GradientStyle::Reflected => (along / len).abs(),
                GradientStyle::Radial => (px * px + py * py).sqrt() / len,
                GradientStyle::Diamond => (along.abs() + across.abs()) / len,
                GradientStyle::Angle => {
                    ((angle_rad - (-py).atan2(px)) / std::f32::consts::TAU).rem_euclid(1.0)
                }
            }
            .clamp(0.0, 1.0);
            let c = [0, 1, 2, 3].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t) as u8);
            put(img, x as i32, y as i32, c, 1.0, false);
        }
    }
}

pub fn text_layer_image(t: &TextInfo) -> Result<RgbaImage, String> {
    let font = load_font(t.font.as_deref())?;
    Ok(text_image(
        &font,
        &t.text,
        &TextOpts {
            size: t.size,
            color: t.color,
            align: t.align,
            spacing: t.spacing,
            outline: t.outline,
            outline_color: t.outline_color,
        },
    ))
}

// ---------- градиенты с несколькими стопами ----------
// Стили, полутон между стопами и дизеринг адаптированы по духу с photocraft (MIT/Apache-2.0,
// crates/compose/src/gradient_fill.rs — Ramp/midpoint/dither; crates/compose/src/effects/paint.rs —
// GradientMapping/gradient_t: linear/radial/angle/reflected/diamond через общий параметр t).
pub type Pt = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum GradientStyle {
    Linear,
    Radial,
    Reflected,
    Angle,
    Diamond,
}
impl GradientStyle {
    pub const ALL: [GradientStyle; 5] = [
        Self::Linear,
        Self::Radial,
        Self::Reflected,
        Self::Angle,
        Self::Diamond,
    ];
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "linear" => Self::Linear,
            "radial" => Self::Radial,
            "reflected" => Self::Reflected,
            "angle" => Self::Angle,
            "diamond" => Self::Diamond,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Radial => "radial",
            Self::Reflected => "reflected",
            Self::Angle => "angle",
            Self::Diamond => "diamond",
        }
    }
    /// Центр + радиус (а не направление + длина) задают форму: Radial/Diamond.
    pub fn centered(self) -> bool {
        matches!(self, Self::Radial | Self::Diamond)
    }
    /// Следующий стиль по кругу — удобно для переключения инструмента в GUI.
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&s| s == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Параметр t (0..1) вдоль градиента в точке (dx,dy) относительно центра области bw×bh (градусы —
/// angle). Порт идеи photocraft `GradientMapping::t`: все пять стилей — проекции одной и той же
/// повёрнутой системы координат (along/across) на отрезок [0,1].
pub fn gradient_t(style: GradientStyle, angle: f32, bw: f32, bh: f32, dx: f32, dy: f32) -> f32 {
    let (sn, co) = angle.to_radians().sin_cos();
    let along = dx * co + dy * sn;
    let across = -dx * sn + dy * co;
    let half = (bw * co.abs() + bh * sn.abs()).max(1e-6) / 2.0;
    let len = (bw * bw + bh * bh).sqrt().max(1e-6);
    let t = match style {
        GradientStyle::Linear => along / half / 2.0 + 0.5,
        GradientStyle::Reflected => (along / half).abs(),
        GradientStyle::Radial => (dx * dx + dy * dy).sqrt() / (len / 2.0),
        GradientStyle::Diamond => (along.abs() + across.abs()) / (len / 2.0),
        GradientStyle::Angle => {
            ((angle.to_radians() - (-dy).atan2(dx)) / std::f32::consts::TAU).rem_euclid(1.0)
        }
    };
    t.clamp(0.0, 1.0)
}

/// Где на отрезке [0,1] лежит цвет на доле u, если полутон сдвинут в m (0.5 — без сдвига): на
/// m — ровно половина пути по цвету, линейно по обе стороны (как полутон стопа в Photoshop).
fn midpoint_remap(u: f32, m: f32) -> f32 {
    let m = m.clamp(0.05, 0.95);
    if (m - 0.5).abs() < 1e-6 {
        u
    } else if u <= m {
        0.5 * u / m
    } else {
        0.5 + 0.5 * (u - m) / (1.0 - m)
    }
}

/// Общий шум для лёгкого дизеринга градиента (та же точка — то же значение для всех каналов),
/// чтобы не плодить полосы на широких плавных переходах.
fn dither_color(c: Col, x: i32, y: i32) -> Col {
    let n = hash2(x, y, 0xD17A_ED11) - 0.5; // -0.5..0.5
    let j = |v: u8| (v as f32 + n).round().clamp(0.0, 255.0) as u8;
    [j(c[0]), j(c[1]), j(c[2]), c[3]]
}

#[derive(Clone)]
pub struct Grad {
    pub style: GradientStyle,
    pub angle: f32,
    pub stops: Vec<(f32, Col)>,
    /// Полутон между стопом k и k+1 (0.5 — без сдвига), длина = stops.len()-1.
    pub mids: Vec<f32>,
    /// Лёгкий дизеринг, чтобы скрыть полосы бандинга.
    pub dither: bool,
}
pub enum Paint {
    Solid(Col),
    Grad(Grad),
}

fn split_top(s: &str, sep: char) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (vec![], String::new(), 0i32);
    for ch in s.chars() {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
        }
        if ch == sep && depth == 0 {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    out.push(cur);
    out.into_iter()
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

/// `linear(90, #f00 0%, #ff0 50%, #0f0 100%)`, `radial(#fff, #000)`, также `reflected(...)`,
/// `angle(...)`, `diamond(...)`; необязательно: `dither` отдельным элементом, и у любого стопа —
/// полутон до следующего через `@`, напр. `#f00 0%@30%`.
pub fn parse_grad(spec: &str) -> Result<Grad, String> {
    let (kind, inner) = spec
        .trim()
        .split_once('(')
        .and_then(|(k, r)| r.strip_suffix(')').map(|i| (k.trim().to_lowercase(), i)))
        .ok_or("градиент: ожидалось linear(угол, цвет 0%, цвет 100%) или radial(цвет, цвет)")?;
    let style = GradientStyle::parse(&kind).ok_or_else(|| {
        format!("градиент: неизвестный тип '{kind}' (linear, radial, reflected, angle, diamond)")
    })?;
    let mut parts = split_top(inner, ',');
    let mut angle = 90.0;
    if !style.centered() {
        let first = parts
            .first()
            .and_then(|p| p.trim_end_matches("deg").trim().parse::<f32>().ok());
        if let Some(a) = first {
            angle = a;
            parts.remove(0);
        }
    }
    let mut dither = false;
    parts.retain(|p| {
        if p.eq_ignore_ascii_case("dither") {
            dither = true;
            false
        } else {
            true
        }
    });
    let mut raw: Vec<(Option<f32>, Option<f32>, Col)> = vec![];
    for p in &parts {
        let (p, mid) = match p.rsplit_once('@') {
            Some((head, m)) => (
                head.trim(),
                m.trim()
                    .trim_end_matches('%')
                    .parse::<f32>()
                    .ok()
                    .map(|v| v / 100.0),
            ),
            None => (p.as_str(), None),
        };
        let (cs, pos) = match p.rsplit_once(char::is_whitespace) {
            Some((c, last))
                if last.ends_with('%') && last.trim_end_matches('%').parse::<f32>().is_ok() =>
            {
                (
                    c.trim(),
                    last.trim_end_matches('%')
                        .parse::<f32>()
                        .ok()
                        .map(|v| v / 100.0),
                )
            }
            _ => (p, None),
        };
        let col = parse_color(cs).ok_or_else(|| format!("градиент: неизвестный цвет '{cs}'"))?;
        raw.push((pos, mid, col));
    }
    let n = raw.len();
    if n < 2 {
        return Err("градиент: нужно минимум 2 цвета".into());
    }
    let mut pos: Vec<Option<f32>> = raw.iter().map(|r| r.0).collect();
    if pos[0].is_none() {
        pos[0] = Some(0.0);
    }
    if pos[n - 1].is_none() {
        pos[n - 1] = Some(1.0);
    }
    let mut i = 0;
    while i < n {
        if pos[i].is_none() {
            let j = (i..n).find(|k| pos[*k].is_some()).unwrap_or(n - 1);
            let (a, b) = (pos[i - 1].unwrap_or(0.0), pos[j].unwrap_or(1.0));
            for k in i..j {
                pos[k] = Some(a + (b - a) * (k - i + 1) as f32 / (j - i + 1) as f32);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    let mut idx: Vec<usize> = (0..n).collect();
    idx.sort_by(|&a, &b| {
        pos[a]
            .unwrap_or(0.0)
            .total_cmp(&pos[b].unwrap_or(0.0))
    });
    let stops: Vec<(f32, Col)> = idx
        .iter()
        .map(|&k| (pos[k].unwrap_or(0.0).clamp(0.0, 1.0), raw[k].2))
        .collect();
    let mids: Vec<f32> = (0..n.saturating_sub(1))
        .map(|k| raw[idx[k]].1.unwrap_or(0.5))
        .collect();
    Ok(Grad {
        style,
        angle,
        stops,
        mids,
        dither,
    })
}

impl Grad {
    pub fn at(&self, t: f32) -> Col {
        let s = &self.stops;
        if t <= s[0].0 {
            return s[0].1;
        }
        for (i, w) in s.windows(2).enumerate() {
            if t <= w[1].0 {
                let u = ((t - w[0].0) / (w[1].0 - w[0].0).max(1e-6)).clamp(0.0, 1.0);
                let k = midpoint_remap(u, self.mids.get(i).copied().unwrap_or(0.5));
                return [0usize, 1, 2, 3].map(|c| {
                    (w[0].1[c] as f32 + (w[1].1[c] as f32 - w[0].1[c] as f32) * k + 0.5) as u8
                });
            }
        }
        s[s.len() - 1].1
    }
}

/// Красит по маске покрытия; bb (x0,y0,x1,y1) — область, к которой привязан градиент.
pub fn paint_mask(
    img: &mut RgbaImage,
    m: &GrayImage,
    paint: &Paint,
    bb: (f32, f32, f32, f32),
    erase: bool,
) {
    let (w, h) = img.dimensions();
    let (cx, cy) = ((bb.0 + bb.2) / 2.0, (bb.1 + bb.3) / 2.0);
    let (bw, bh) = ((bb.2 - bb.0).max(1.0), (bb.3 - bb.1).max(1.0));
    for y in 0..h.min(m.height()) {
        for x in 0..w.min(m.width()) {
            let cov = m.get_pixel(x, y)[0];
            if cov == 0 {
                continue;
            }
            let col = match paint {
                Paint::Solid(s) => *s,
                Paint::Grad(g) => {
                    let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                    let t = gradient_t(g.style, g.angle, bw, bh, dx, dy);
                    let c = g.at(t);
                    if g.dither {
                        dither_color(c, x as i32, y as i32)
                    } else {
                        c
                    }
                }
            };
            put(img, x as i32, y as i32, col, cov as f32 / 255.0, erase);
        }
    }
}

// ---------- SVG path ----------
#[derive(Clone, Copy)]
enum Tk {
    C(char),
    N(f32),
}

fn dist(a: Pt, b: Pt) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn path_tokens(d: &str) -> Result<Vec<Tk>, String> {
    let cs: Vec<char> = d.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < cs.len() {
        let c = cs[i];
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            out.push(Tk::C(c));
            i += 1;
        } else if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' {
            let st = i;
            i += 1;
            let mut dot = c == '.';
            while i < cs.len() {
                let ch = cs[i];
                if ch.is_ascii_digit() {
                    i += 1;
                } else if ch == '.' && !dot {
                    dot = true;
                    i += 1;
                } else if (ch == 'e' || ch == 'E')
                    && cs
                        .get(i + 1)
                        .is_some_and(|n| n.is_ascii_digit() || *n == '-' || *n == '+')
                {
                    i += 2;
                } else {
                    break;
                }
            }
            let t: String = cs[st..i].iter().collect();
            out.push(Tk::N(
                t.parse()
                    .map_err(|_| format!("path: неверное число '{t}'"))?,
            ));
        } else if c.is_whitespace() || c == ',' {
            i += 1;
        } else {
            return Err(format!("path: неожиданный символ '{c}'"));
        }
    }
    Ok(out)
}

fn take(tk: &[Tk], i: &mut usize) -> Result<f32, String> {
    match tk.get(*i) {
        Some(Tk::N(v)) => {
            *i += 1;
            Ok(*v)
        }
        _ => Err("path: не хватает чисел в команде".into()),
    }
}

fn cubic(out: &mut Vec<Pt>, p0: Pt, p1: Pt, p2: Pt, p3: Pt) {
    let n = (((dist(p0, p1) + dist(p1, p2) + dist(p2, p3)) / 2.0).ceil() as usize).clamp(8, 400);
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        out.push((
            u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
        ));
    }
}

fn quad(out: &mut Vec<Pt>, p0: Pt, p1: Pt, p2: Pt) {
    let n = (((dist(p0, p1) + dist(p1, p2)) / 2.0).ceil() as usize).clamp(8, 400);
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        out.push((
            u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0,
            u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1,
        ));
    }
}

fn svg_arc(
    out: &mut Vec<Pt>,
    p0: Pt,
    rx: f32,
    ry: f32,
    rot: f32,
    large: bool,
    sweep: bool,
    p1: Pt,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if p0 == p1 {
        return;
    }
    if rx < 1e-6 || ry < 1e-6 {
        out.push(p1);
        return;
    }
    let (s, c) = rot.to_radians().sin_cos();
    let (dx, dy) = ((p0.0 - p1.0) / 2.0, (p0.1 - p1.1) / 2.0);
    let (x1, y1) = (c * dx + s * dy, -s * dx + c * dy);
    let lam = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if lam > 1.0 {
        let k = lam.sqrt();
        rx *= k;
        ry *= k;
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = if den > 0.0 {
        (num / den).max(0.0).sqrt()
    } else {
        0.0
    };
    if large == sweep {
        k = -k;
    }
    let (cxp, cyp) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (
        c * cxp - s * cyp + (p0.0 + p1.0) / 2.0,
        s * cxp + c * cyp + (p0.1 + p1.1) / 2.0,
    );
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let th1 = ang(1.0, 0.0, (x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut dth = ang(
        (x1 - cxp) / rx,
        (y1 - cyp) / ry,
        (-x1 - cxp) / rx,
        (-y1 - cyp) / ry,
    );
    if !sweep && dth > 0.0 {
        dth -= std::f32::consts::TAU;
    }
    if sweep && dth < 0.0 {
        dth += std::f32::consts::TAU;
    }
    let n = ((dth.abs() * rx.max(ry) / 2.0).ceil() as usize).clamp(8, 720);
    for k in 1..=n {
        let a = th1 + dth * k as f32 / n as f32;
        let (ex, ey) = (rx * a.cos(), ry * a.sin());
        out.push((c * ex - s * ey + cx, s * ex + c * ey + cy));
    }
    if let Some(l) = out.last_mut() {
        *l = p1;
    }
}

/// SVG path (M L H V C S Q T A Z, строчные — относительные) -> подпути-ломаные (точки, замкнут ли).
pub fn parse_path(d: &str) -> Result<Vec<(Vec<Pt>, bool)>, String> {
    let tk = path_tokens(d)?;
    let (mut i, mut subs): (usize, Vec<(Vec<Pt>, bool)>) = (0, vec![]);
    let mut cur: Vec<Pt> = vec![];
    let (mut p, mut start): (Pt, Pt) = ((0.0, 0.0), (0.0, 0.0));
    let mut cmd = ' ';
    let (mut last_c, mut last_q): (Option<Pt>, Option<Pt>) = (None, None);
    while i < tk.len() {
        if let Tk::C(c) = tk[i] {
            cmd = c;
            i += 1;
            if c == 'Z' || c == 'z' {
                if cur.len() > 1 {
                    subs.push((std::mem::take(&mut cur), true));
                }
                cur = vec![start];
                (p, last_c, last_q) = (start, None, None);
                continue;
            }
        } else if cmd == ' ' {
            return Err("path: строка должна начинаться с команды M".into());
        }
        let rel = cmd.is_ascii_lowercase();
        let up = cmd.to_ascii_uppercase();
        let (ox, oy) = if rel { p } else { (0.0, 0.0) };
        if cur.is_empty() && up != 'M' {
            cur.push(p);
        }
        match up {
            'M' => {
                let e = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                if cur.len() > 1 {
                    subs.push((std::mem::take(&mut cur), false));
                }
                cur = vec![e];
                (p, start, last_c, last_q) = (e, e, None, None);
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let e = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                cur.push(e);
                (p, last_c, last_q) = (e, None, None);
            }
            'H' => {
                let e = (take(&tk, &mut i)? + ox, p.1);
                cur.push(e);
                (p, last_c, last_q) = (e, None, None);
            }
            'V' => {
                let e = (p.0, take(&tk, &mut i)? + oy);
                cur.push(e);
                (p, last_c, last_q) = (e, None, None);
            }
            'C' => {
                let c1 = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                let c2 = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                let e = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                cubic(&mut cur, p, c1, c2, e);
                (p, last_c, last_q) = (e, Some(c2), None);
            }
            'S' => {
                let c1 = last_c.map_or(p, |c| (2.0 * p.0 - c.0, 2.0 * p.1 - c.1));
                let c2 = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                let e = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                cubic(&mut cur, p, c1, c2, e);
                (p, last_c, last_q) = (e, Some(c2), None);
            }
            'Q' => {
                let c1 = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                let e = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                quad(&mut cur, p, c1, e);
                (p, last_c, last_q) = (e, None, Some(c1));
            }
            'T' => {
                let c1 = last_q.map_or(p, |q| (2.0 * p.0 - q.0, 2.0 * p.1 - q.1));
                let e = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                quad(&mut cur, p, c1, e);
                (p, last_c, last_q) = (e, None, Some(c1));
            }
            'A' => {
                let (rx, ry, rot) = (take(&tk, &mut i)?, take(&tk, &mut i)?, take(&tk, &mut i)?);
                let (large, sweep) = (take(&tk, &mut i)? != 0.0, take(&tk, &mut i)? != 0.0);
                let e = (take(&tk, &mut i)? + ox, take(&tk, &mut i)? + oy);
                svg_arc(&mut cur, p, rx, ry, rot, large, sweep, e);
                (p, last_c, last_q) = (e, None, None);
            }
            o => {
                return Err(format!(
                    "path: неизвестная команда '{o}' (допустимы M L H V C S Q T A Z)"
                ))
            }
        }
    }
    if cur.len() > 1 {
        subs.push((cur, false));
    }
    Ok(subs)
}

/// Заливка контуров (nonzero / evenodd) с антиалиасингом -> маска покрытия.
pub fn mask_path(w: u32, h: u32, subs: &[(Vec<Pt>, bool)], evenodd: bool) -> GrayImage {
    const SS: u32 = 4;
    let mut edges: Vec<(f32, f32, f32, f32, i32)> = vec![];
    for (pts, _) in subs {
        if pts.len() < 2 {
            continue;
        }
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            if (a.1 - b.1).abs() < 1e-6 {
                continue;
            }
            if a.1 < b.1 {
                edges.push((a.0, a.1, b.0, b.1, 1));
            } else {
                edges.push((b.0, b.1, a.0, a.1, -1));
            }
        }
    }
    if edges.is_empty() {
        return GrayImage::new(w, h);
    }
    let (ymin, ymax) = edges
        .iter()
        .fold((f32::MAX, f32::MIN), |m, e| (m.0.min(e.1), m.1.max(e.3)));
    let (y0, y1) = (
        (ymin.floor() as i32).max(0),
        (ymax.ceil() as i32).min(h as i32),
    );
    let wt = 1.0 / SS as f32;
    let mut acc = vec![0f32; (w * h) as usize];
    let mut xs: Vec<(f32, i32)> = vec![];
    for y in y0..y1 {
        for s in 0..SS {
            let sy = y as f32 + (s as f32 + 0.5) * wt;
            xs.clear();
            for e in &edges {
                if sy >= e.1 && sy < e.3 {
                    xs.push((e.0 + (sy - e.1) / (e.3 - e.1) * (e.2 - e.0), e.4));
                }
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut wind = 0;
            for k in 0..xs.len().saturating_sub(1) {
                wind += xs[k].1;
                let inside = if evenodd { k % 2 == 0 } else { wind != 0 };
                if inside {
                    let (xa, xb) = (xs[k].0.max(0.0), xs[k + 1].0.min(w as f32));
                    if xb > xa {
                        let row = (y as u32 * w) as usize;
                        for x in (xa.floor() as u32)..(xb.ceil() as u32).min(w) {
                            let cov = (xb.min(x as f32 + 1.0) - xa.max(x as f32)).max(0.0);
                            acc[row + x as usize] += cov * wt;
                        }
                    }
                }
            }
        }
    }
    GrayImage::from_fn(w, h, |x, y| {
        Luma([(acc[(y * w + x) as usize].min(1.0) * 255.0 + 0.5) as u8])
    })
}

/// Ломаная переменной толщины (x, y, толщина) с круглыми концами -> маска покрытия.
pub fn mask_stroke(w: u32, h: u32, pts: &[(f32, f32, f32)]) -> GrayImage {
    let mut m = GrayImage::new(w, h);
    if pts.is_empty() {
        return m;
    }
    let segs: Vec<((f32, f32, f32), (f32, f32, f32))> = if pts.len() == 1 {
        vec![(pts[0], pts[0])]
    } else {
        pts.windows(2).map(|q| (q[0], q[1])).collect()
    };
    for (a, b) in segs {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = (dx * dx + dy * dy).max(1e-9);
        let rmax = a.2.max(b.2) / 2.0 + 1.0;
        let (x0, y0) = (
            ((a.0.min(b.0) - rmax).floor() as i32).max(0),
            ((a.1.min(b.1) - rmax).floor() as i32).max(0),
        );
        let (x1, y1) = (
            ((a.0.max(b.0) + rmax).ceil() as i32).min(w as i32),
            ((a.1.max(b.1) + rmax).ceil() as i32).min(h as i32),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = (((px - a.0) * dx + (py - a.1) * dy) / l2).clamp(0.0, 1.0);
                let d = ((px - a.0 - t * dx).powi(2) + (py - a.1 - t * dy).powi(2)).sqrt()
                    - (a.2 + (b.2 - a.2) * t) / 2.0;
                let c = ((0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
                let q = m.get_pixel_mut(x as u32, y as u32);
                if c > q[0] {
                    q[0] = c;
                }
            }
        }
    }
    m
}

/// Толщина линейно меняется от w0 до w1 вдоль длины ломаной.
pub fn with_widths(pts: &[Pt], w0: f32, w1: f32) -> Vec<(f32, f32, f32)> {
    let total: f32 = pts
        .windows(2)
        .map(|q| dist(q[0], q[1]))
        .sum::<f32>()
        .max(1e-6);
    let mut acc = 0.0;
    pts.iter()
        .enumerate()
        .map(|(i, q)| {
            if i > 0 {
                acc += dist(pts[i - 1], *q);
            }
            (q.0, q.1, w0 + (w1 - w0) * acc / total)
        })
        .collect()
}

/// Сглаживание Catmull-Rom (x, y, толщина), per — точек на сегмент.
pub fn smooth(p: &[(f32, f32, f32)], per: usize) -> Vec<(f32, f32, f32)> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let n = p.len() as isize;
    let g = |i: isize| p[i.clamp(0, n - 1) as usize];
    let mut out = vec![p[0]];
    for i in 0..n - 1 {
        let (p0, p1, p2, p3) = (g(i - 1), g(i), g(i + 1), g(i + 2));
        for k in 1..=per {
            let t = k as f32 / per as f32;
            let (t2, t3) = (t * t, t * t * t);
            let f = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            out.push((
                f(p0.0, p1.0, p2.0, p3.0),
                f(p0.1, p1.1, p2.1, p3.1),
                f(p0.2, p1.2, p2.2, p3.2).max(0.1),
            ));
        }
    }
    out
}

#[cfg(test)]
mod brush_gradient_tests {
    use super::*;

    fn layer(w: u32, h: u32) -> Layer {
        Layer::new(1, "test", RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0])))
    }

    /// Каждый встроенный пресет (все формы наконечника и все виды дрожания, что есть в паке)
    /// должен рисовать штрих без паники и оставлять в слое ненулевые пиксели.
    #[test]
    fn every_builtin_preset_paints_something() {
        let presets = builtin_brushes();
        assert!(presets.len() >= 24, "пак пресетов должен быть представительным");
        for preset in &presets {
            let mut l = layer(160, 160);
            let mut st = Stroke::new_with_preset(&l, None, [220, 40, 40, 255], false, preset);
            st.add((20.0, 80.0));
            st.add((60.0, 70.0));
            st.add((100.0, 90.0));
            st.add((140.0, 80.0));
            st.finish();
            st.apply(&mut l);
            let painted = l.img.pixels().any(|p| p.0[3] > 0);
            assert!(painted, "пресет '{}' ({:?}) не нарисовал ни одного пикселя", preset.name, preset.tip);
        }
    }

    /// Группы пака не пустые и у каждого пресета есть непустая группа.
    #[test]
    fn builtin_pack_has_groups() {
        let presets = builtin_brushes();
        let groups: std::collections::HashSet<_> = presets.iter().map(|p| p.group.clone()).collect();
        assert!(groups.len() >= 3, "ожидались несколько категорий пака, получили {groups:?}");
        assert!(presets.iter().all(|p| !p.group.is_empty()));
    }

    /// Scatter-кисть кладёт больше одного отпечатка за вызов add (проверяем по разбросу пикселей).
    #[test]
    fn scatter_tip_spreads_dabs() {
        let mut l = layer(120, 120);
        let preset = BrushPreset {
            tip: BrushTip::Scatter,
            size: 10.0,
            hardness: 0.8,
            opacity: 1.0,
            dynamics: BrushDynamics { scatter: 1.0, ..Default::default() },
            ..Default::default()
        };
        let mut st = Stroke::new_with_preset(&l, None, [0, 0, 0, 255], false, &preset);
        st.add((60.0, 60.0));
        st.finish();
        st.apply(&mut l);
        let hit: Vec<(u32, u32)> = l
            .img
            .enumerate_pixels()
            .filter(|(_, _, p)| p.0[3] > 0)
            .map(|(x, y, _)| (x, y))
            .collect();
        assert!(hit.len() > 1, "scatter должен разбрасывать несколько отпечатков");
        let (minx, maxx) = (
            hit.iter().map(|p| p.0).min().unwrap(),
            hit.iter().map(|p| p.0).max().unwrap(),
        );
        assert!(maxx - minx > 1, "отпечатки scatter не должны совпадать в одной точке");
    }

    /// Square и Calligraphy действительно рисуют другую форму, чем Round (не совпадают пиксель в пиксель).
    #[test]
    fn tip_shapes_differ_from_round() {
        let paint = |tip: BrushTip| {
            let mut l = layer(60, 60);
            let preset = BrushPreset {
                tip,
                size: 40.0,
                hardness: 1.0,
                opacity: 1.0,
                calligraphy_angle: 30.0,
                calligraphy_roundness: 0.25,
                ..Default::default()
            };
            let mut st = Stroke::new_with_preset(&l, None, [255, 255, 255, 255], false, &preset);
            st.add((30.0, 30.0));
            st.finish();
            st.apply(&mut l);
            l.img.pixels().map(|p| p.0[3]).collect::<Vec<_>>()
        };
        let round = paint(BrushTip::Round);
        let square = paint(BrushTip::Square);
        let calli = paint(BrushTip::Calligraphy);
        assert_ne!(round, square, "Square должен давать другую маску, чем Round");
        assert_ne!(round, calli, "Calligraphy должен давать другую маску, чем Round");
    }

    #[test]
    fn parse_grad_all_styles_and_midpoint_and_dither() {
        for s in ["linear(45, #ff0000 0%, #00ff00 100%)",
                  "radial(#fff, #000)",
                  "reflected(10, #f00 0%, #0f0 100%)",
                  "angle(#f00, #0f0, #00f)",
                  "diamond(#fff 0%, #000 100%)",
                  "linear(0, dither, #f00 0%@30%, #0f0 100%)"] {
            let g = parse_grad(s).unwrap_or_else(|e| panic!("не разобрал '{s}': {e}"));
            assert!(g.stops.len() >= 2);
            assert_eq!(g.mids.len(), g.stops.len() - 1);
        }
        let g = parse_grad("linear(0, dither, #f00 0%@30%, #0f0 100%)").unwrap();
        assert!(g.dither);
        assert!((g.mids[0] - 0.3).abs() < 1e-5);
        assert!(GradientStyle::parse("bogus").is_none());
    }

    #[test]
    fn gradient_between_endpoints_match_colors_for_linear() {
        let mut img = RgbaImage::from_pixel(100, 10, Rgba([0, 0, 0, 0]));
        let (a, b) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        gradient_between(&mut img, a, b, GradientStyle::Linear, (0.0, 5.0), (99.0, 5.0));
        let first = img.get_pixel(0, 5).0;
        assert!(first[0] > 240 && first[2] < 15, "начало линейного градиента должно быть близко к a, получили {first:?}");
        let last = img.get_pixel(99, 5).0;
        assert!(last[2] > 200 && last[0] < 60, "конец линейного градиента должен быть близок к b, получили {last:?}");
    }

    /// Радиальный/ромбовидный/зеркальный/угловой градиент не должен падать и должен давать
    /// неоднородную картинку (не заливку одним цветом) — проверяем все 5 стилей через paint_mask.
    #[test]
    fn paint_mask_all_styles_vary() {
        let (w, h) = (50u32, 50u32);
        let m = GrayImage::from_pixel(w, h, Luma([255]));
        for style in GradientStyle::ALL {
            let mut img = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
            let g = Grad {
                style,
                angle: 30.0,
                stops: vec![(0.0, [255, 0, 0, 255]), (1.0, [0, 255, 0, 255])],
                mids: vec![0.5],
                dither: false,
            };
            paint_mask(&mut img, &m, &Paint::Grad(g), (0.0, 0.0, w as f32, h as f32), false);
            let first = img.get_pixel(0, 0).0;
            let differs = img.pixels().any(|p| p.0 != first);
            assert!(differs, "{style:?}: градиент должен давать более одного цвета");
        }
    }

    #[test]
    fn builtin_round_trip_still_works_after_pack_change() {
        // старое API (round/square/calligraphy/scatter/texture конструкторы) должно остаться рабочим
        let _ = BrushPreset::round(10.0, 0.5, 1.0);
        let _ = BrushPreset::square(10.0, 0.5, 1.0);
        let _ = BrushPreset::calligraphy(10.0, 45.0, 0.3, 1.0);
        let _ = BrushPreset::scatter(10.0, 0.5, 1.0);
        let _ = BrushPreset::texture(10.0, "paper".into(), 1.0);
    }
}
