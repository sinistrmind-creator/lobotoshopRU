//! Исполнитель команд: разбор аргументов (позиционных и именованных в любом порядке),
//! выбор слоёв, единицы измерения и таблица команд.
use crate::fx::{self, parse_color, Col, Style};
use crate::model::*;
use crate::script::{self, Stmt, Tok, ESC_DOLLAR};
use image::RgbaImage;
use std::collections::HashMap;

type R = Result<String, String>;

// ---------- спецификация параметров ----------
#[derive(Clone, Copy)]
enum K {
    Num,
    Col,
    Str,
    Flag,
    At,
    Word(&'static [&'static str]),
}
#[derive(Clone, Copy)]
struct P {
    n: &'static str,
    k: K,
    req: bool,
    named: bool,
}
const fn num(n: &'static str) -> P { P { n, k: K::Num, req: false, named: false } }
const fn col(n: &'static str) -> P { P { n, k: K::Col, req: false, named: false } }
const fn st(n: &'static str) -> P { P { n, k: K::Str, req: false, named: false } }
const fn flag(n: &'static str) -> P { P { n, k: K::Flag, req: false, named: true } }
const fn at() -> P { P { n: "at", k: K::At, req: false, named: false } }
const fn word(n: &'static str, w: &'static [&'static str]) -> P { P { n, k: K::Word(w), req: false, named: false } }
impl P {
    const fn req(mut self) -> P { self.req = true; self }
    const fn named(mut self) -> P { self.named = true; self }
}

struct Def {
    name: &'static str,
    alias: &'static [&'static str],
    ps: Vec<P>,
    usage: &'static str,
    mutates: bool,
    rest: bool,
    run: fn(&mut Doc, &Args) -> R,
}

#[derive(Default)]
pub struct Args {
    v: HashMap<&'static str, String>,
    layer: Option<String>,
    rest: Vec<String>,
}

// ---------- числа и единицы ----------
struct Nv {
    v: f32,
    pct: bool,
    rel: bool,
}
fn nv(s: &str) -> Option<Nv> {
    let t = s.trim().to_lowercase();
    let rel = t.starts_with('+') || t.starts_with('-');
    let t = t.trim_end_matches("px").trim_end_matches("deg").trim_end_matches('°');
    let (t, pct) = t.strip_suffix('%').map_or((t, false), |x| (x, true));
    t.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| Nv { v, pct, rel })
}
fn anchor(s: &str) -> Option<(f32, f32)> {
    let (mut hx, mut vy, mut any) = (0.5, 0.5, false);
    for p in s.to_lowercase().split(['-', '_']) {
        match p {
            "left" => hx = 0.0,
            "right" => hx = 1.0,
            "top" => vy = 0.0,
            "bottom" => vy = 1.0,
            "center" | "centre" | "middle" => {}
            _ => return None,
        }
        any = true;
    }
    any.then_some((hx, vy))
}
fn flag_of(s: &str) -> Option<bool> {
    match s.to_lowercase().as_str() {
        "true" | "on" | "yes" | "1" => Some(true),
        "false" | "off" | "no" | "0" => Some(false),
        _ => None,
    }
}
fn accepts(k: K, t: &Tok) -> bool {
    match k {
        K::Num => nv(&t.val).is_some(),
        K::Col => parse_color(&t.val).is_some(),
        K::Flag => matches!(t.val.to_lowercase().as_str(), "true" | "false" | "on" | "off" | "yes" | "no"),
        K::At => anchor(&t.val).is_some(),
        K::Word(w) => w.contains(&t.val.to_lowercase().replace('_', "-").as_str()),
        K::Str => true,
    }
}

impl Args {
    pub fn get(&self, k: &str) -> Option<&str> { self.v.get(k).map(|s| s.as_str()) }
    fn has(&self, k: &str) -> bool { self.v.contains_key(k) }
    fn nv(&self, k: &str) -> Result<Option<Nv>, String> {
        self.get(k).map(|s| nv(s).ok_or_else(|| format!("'{k}': ожидалось число, получено '{s}'"))).transpose()
    }
    /// Число без учёта единиц (50% -> 50).
    fn f(&self, k: &str, def: f32) -> Result<f32, String> { Ok(self.nv(k)?.map_or(def, |n| n.v)) }
    /// Размер/позиция: px, % от refv, +N/-N относительно cur.
    fn dim(&self, k: &str, refv: f32, cur: Option<f32>) -> Result<Option<f32>, String> {
        Ok(self.nv(k)?.map(|n| {
            let v = if n.pct { n.v / 100.0 * refv } else { n.v };
            if n.rel { cur.map_or(v, |c| c + v) } else { v }
        }))
    }
    fn size(&self, k: &str, refv: f32) -> Result<Option<f32>, String> { self.dim(k, refv, None) }
    fn axis(&self, k: &str, canvas: f32, item: f32, cur: Option<f32>, vert: bool) -> Result<Option<f32>, String> {
        if let Some(s) = self.get(k) {
            let (lo, hi) = if vert { ("top", "bottom") } else { ("left", "right") };
            let s = s.to_lowercase();
            if s == lo { return Ok(Some(0.0)) }
            if s == hi { return Ok(Some(canvas - item)) }
            if matches!(s.as_str(), "center" | "centre" | "middle") { return Ok(Some((canvas - item) / 2.0)) }
            if matches!(s.as_str(), "left" | "right" | "top" | "bottom") { return Err(format!("'{k}': '{s}' не подходит для этой оси")) }
        }
        self.dim(k, canvas, cur)
    }
    /// Позиция (x, y) из `at`, x=, y=.
    fn place(&self, cw: f32, ch: f32, iw: f32, ih: f32, cur: (Option<f32>, Option<f32>)) -> Result<(Option<f32>, Option<f32>), String> {
        let base = self.get("at").and_then(anchor).map(|(fx, fy)| ((cw - iw) * fx, (ch - ih) * fy));
        Ok((self.axis("x", cw, iw, cur.0, false)?.or(base.map(|b| b.0)), self.axis("y", ch, ih, cur.1, true)?.or(base.map(|b| b.1))))
    }
    fn col(&self, k: &str, def: Col) -> Result<Col, String> {
        self.get(k).map_or(Ok(def), |s| parse_color(s).ok_or_else(|| format!("'{k}': неизвестный цвет '{s}' (примеры: red, #ff8800, rgba(0,0,0,0.5))")))
    }
    fn opt_col(&self, k: &str) -> Result<Option<Col>, String> { self.has(k).then(|| self.col(k, [0; 4])).transpose() }
    fn flag(&self, k: &str, def: bool) -> Result<bool, String> {
        self.get(k).map_or(Ok(def), |s| flag_of(s).ok_or_else(|| format!("'{k}': ожидалось on/off, получено '{s}'")))
    }
    /// Доля 0..1: `50%`, `0.5`, `50` (>1 считается процентами); +/- — относительно cur.
    fn frac(&self, k: &str, cur: f32) -> Result<Option<f32>, String> {
        Ok(self.nv(k)?.map(|n| {
            let v = if n.pct || n.v.abs() > 1.0 { n.v / 100.0 } else { n.v };
            (if n.rel { cur + v } else { v }).clamp(0.0, 1.0)
        }))
    }
}

// ---------- выбор слоёв ----------
fn glob(p: &str, s: &str) -> bool {
    match p.split_once('*') {
        None => p == s,
        Some((a, b)) => s.starts_with(a) && s.len() >= a.len() && (b.is_empty() && true || (a.len()..=s.len()).any(|i| glob(b, &s[i..]))),
    }
}

pub fn select(p: &Project, sel: &str) -> Result<Vec<usize>, String> {
    let n = p.layers.len();
    if n == 0 {
        return Err("в проекте нет слоёв (создайте: layer-new или open)".into());
    }
    let mut out = vec![];
    for part in sel.split(',').map(|s| s.trim().trim_start_matches('@')).filter(|s| !s.is_empty()) {
        let low = part.to_lowercase();
        let ids: Vec<usize> = match low.as_str() {
            "active" | "current" => vec![p.active],
            "top" => vec![n - 1],
            "bottom" => vec![0],
            "last" => vec![p.layers.iter().position(|l| l.id == p.last_id).unwrap_or(n - 1)],
            "all" => (0..n).collect(),
            "visible" => (0..n).filter(|i| p.layers[*i].visible).collect(),
            "hidden" => (0..n).filter(|i| !p.layers[*i].visible).collect(),
            "above" if p.active + 1 < n => vec![p.active + 1],
            "below" if p.active > 0 => vec![p.active - 1],
            "above" | "below" => return Err(format!("выше/ниже активного слоя ничего нет ('{part}')")),
            _ => {
                if let Some(id) = low.strip_prefix("id:").and_then(|s| s.parse::<u32>().ok()) {
                    p.layers.iter().position(|l| l.id == id).into_iter().collect()
                } else if let Ok(i) = low.parse::<i64>() {
                    let idx = if i > 0 { i - 1 } else { n as i64 + i };
                    if i == 0 || idx < 0 || idx >= n as i64 {
                        return Err(format!("индекс слоя {i} вне диапазона (1..{n}, либо -1 = верхний)\n{}", layer_list(p)));
                    }
                    vec![idx as usize]
                } else {
                    let m = |f: &dyn Fn(&str) -> bool| (0..n).rev().filter(|i| f(&p.layers[*i].name.to_lowercase())).collect::<Vec<_>>();
                    let mut r = m(&|s| s == low);
                    if r.is_empty() { r = m(&|s| glob(&low, s)); }
                    if r.is_empty() { r = m(&|s| s.starts_with(&low)); }
                    if r.is_empty() { r = m(&|s| s.contains(&low)); }
                    if r.is_empty() { return Err(format!("слой '{part}' не найден\n{}", layer_list(p))) }
                    if !low.contains('*') { r.truncate(1) }
                    r
                }
            }
        };
        out.extend(ids);
    }
    out.dedup();
    if out.is_empty() { Err("пустой выбор слоёв".into()) } else { Ok(out) }
}

fn layer_list(p: &Project) -> String {
    let v: Vec<String> = p.layers.iter().enumerate().rev().map(|(i, l)| format!("{}:{}", i + 1, l.name)).collect();
    format!("Слои (сверху вниз): {}", v.join(", "))
}

fn targets(d: &Doc, a: &Args) -> Result<Vec<usize>, String> {
    match &a.layer {
        Some(s) => select(&d.proj, s),
        None => select(&d.proj, "active"),
    }
}

/// Применяет f к каждому целевому слою.
fn each(d: &mut Doc, a: &Args, mut f: impl FnMut(&mut Layer) -> Result<(), String>) -> Result<usize, String> {
    let t = targets(d, a)?;
    for &i in &t {
        f(&mut d.proj.layers[i])?;
    }
    Ok(t.len())
}
/// Применяет f к пикселям каждого целевого слоя.
fn pixels(d: &mut Doc, a: &Args, mut f: impl FnMut(&mut RgbaImage)) -> R {
    let sel = d.proj.sel.clone();
    let n = each(d, a, |l| { fx::masked(l, sel.as_deref(), |i| f(i)); Ok(()) })?;
    Ok(format!("ok ({n} сл.)"))
}

fn merge_img(p: &Project, idx: &[usize]) -> (RgbaImage, f32, f32) {
    let b = idx.iter().map(|i| fx::bounds(&p.layers[*i])).fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
    let (x0, y0) = (b.0.floor(), b.1.floor());
    let mut t = Project::new(((b.2.ceil() - x0) as u32).max(1), ((b.3.ceil() - y0) as u32).max(1));
    for &i in idx {
        let mut l = p.layers[i].clone();
        l.x -= x0;
        l.y -= y0;
        t.layers.push(l);
    }
    (fx::render(&t, None, Some([0; 4])), x0, y0)
}

fn new_layer(d: &mut Doc, name: &str, img: RgbaImage, x: f32, y: f32) -> usize {
    let name = d.proj.unique_name(name);
    let i = d.proj.add(&name, img, None);
    d.proj.layers[i].x = x;
    d.proj.layers[i].y = y;
    i
}

fn proj_size(d: &Doc) -> (f32, f32) { (d.proj.w as f32, d.proj.h as f32) }

fn parse_size(a: &Args, d: &Doc) -> Result<(u32, u32), String> {
    let (cw, ch) = proj_size(d);
    let w = a.size("w", cw)?.ok_or("не задана ширина (w)")?;
    let h = a.size("h", ch)?.unwrap_or(w);
    if !(1.0..=16384.0).contains(&w) || !(1.0..=16384.0).contains(&h) {
        return Err(format!("недопустимый размер {w}x{h} (1..16384)"));
    }
    Ok((w.round() as u32, h.round() as u32))
}

// ---------- таблица команд ----------
const EXT: &[&str] = &[];
const FITS: &[&str] = &["none", "contain", "cover", "stretch"];
const DIRS: &[&str] = &["h", "v", "horizontal", "vertical"];
const ORD: &[&str] = &["up", "down", "top", "bottom"];
const MODES: &[&str] = &["replace", "add", "sub", "subtract", "intersect"];
const ALIGN: &[&str] = &["left", "center", "right"];
const GRAD: &[&str] = &["linear", "radial"];
const BLEND_NAMES: &[&str] = &["normal", "multiply", "screen", "overlay", "darken", "lighten", "add", "subtract", "difference", "exclusion", "color-dodge", "color-burn", "soft-light", "hard-light"];

macro_rules! def {
    ($name:expr, [$($al:expr),*], [$($p:expr),*], $usage:expr, $m:expr, $run:expr) => {
        Def { name: $name, alias: &[$($al),*], ps: vec![$($p),*], usage: $usage, mutates: $m, rest: false, run: $run }
    };
}

fn defs() -> Vec<Def> {
    let _ = EXT;
    let mut v: Vec<Def> = vec![
        // ----- проект и холст -----
        def!("new", ["canvas-new"], [num("w").req(), num("h"), col("bg"), st("name").named()], "new W H [bg=color]   (напр. new 1920 1080 bg=white)", true, |d, a| {
            let (w, h) = parse_size(a, d)?;
            d.proj = Project::new(w, h);
            let bg = a.opt_col("bg")?;
            if let Some(c) = bg.filter(|c| c[3] > 0) {
                let mut img = d.proj.blank();
                img.pixels_mut().for_each(|p| p.0 = c);
                d.proj.add("Background", img, None);
            }
            Ok(format!("новый холст {w}x{h}"))
        }),
        def!("canvas-resize", ["canvas-size"], [num("w").req(), num("h"), at()], "canvas-resize W H [anchor=center|top-left|...]   (слои не масштабируются)", true, |d, a| {
            let (w, h) = parse_size(a, d)?;
            let (fx_, fy_) = a.get("at").and_then(anchor).unwrap_or((0.5, 0.5));
            let (dx, dy) = ((w as f32 - d.proj.w as f32) * fx_, (h as f32 - d.proj.h as f32) * fy_);
            d.proj.layers.iter_mut().for_each(|l| { l.x += dx; l.y += dy; });
            (d.proj.w, d.proj.h) = (w, h);
            Ok(format!("холст {w}x{h}"))
        }),
        def!("canvas-scale", [], [num("w").req(), num("h")], "canvas-scale W [H]   (масштабирует холст вместе со слоями; 50% = вдвое меньше)", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let w = a.size("w", cw)?.ok_or("нет ширины")?;
            let h = a.size("h", ch)?.unwrap_or(w / cw * ch);
            let (nw, nh) = (w.round().max(1.0), h.round().max(1.0));
            let (kx, ky) = (nw / cw, nh / ch);
            d.proj.layers.iter_mut().for_each(|l| { l.x *= kx; l.y *= ky; l.sx *= kx; l.sy *= ky; });
            (d.proj.w, d.proj.h) = (nw as u32, nh as u32);
            Ok(format!("холст {nw}x{nh}"))
        }),
        def!("canvas-crop", [], [num("x").req(), num("y").req(), num("w").req(), num("h").req()], "canvas-crop X Y W H", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let (x, y) = (a.size("x", cw)?.unwrap_or(0.0), a.size("y", ch)?.unwrap_or(0.0));
            let (w, h) = (a.size("w", cw)?.ok_or("нет w")?, a.size("h", ch)?.ok_or("нет h")?);
            if w < 1.0 || h < 1.0 { return Err("пустая область".into()) }
            d.proj.layers.iter_mut().for_each(|l| { l.x -= x; l.y -= y; });
            (d.proj.w, d.proj.h) = (w as u32, h as u32);
            Ok(format!("холст {}x{}", d.proj.w, d.proj.h))
        }),
        def!("canvas-bg", [], [col("color").req()], "canvas-bg color   (фон под слоями; transparent — прозрачный)", true, |d, a| {
            d.proj.bg = a.col("color", [0; 4])?;
            Ok("фон холста изменён".into())
        }),
        def!("open", ["import", "place"], [st("path").req(), st("name").named(), at(), num("x"), num("y"), word("fit", FITS), flag("canvas")], "open \"file.png\" [name=..] [fit=none|contain|cover|stretch] [at=center|x= y=] [canvas=on]", true, |d, a| {
            let path = a.get("path").unwrap();
            let img = image::open(path).map_err(|e| format!("не удалось открыть '{path}': {e}"))?.to_rgba8();
            let (iw, ih) = (img.width() as f32, img.height() as f32);
            if a.flag("canvas", false)? {
                d.proj.w = img.width();
                d.proj.h = img.height();
            }
            let (cw, ch) = proj_size(d);
            let k = match a.get("fit").unwrap_or("none") {
                "contain" => (cw / iw).min(ch / ih),
                "cover" => (cw / iw).max(ch / ih),
                _ => 1.0,
            };
            let stretch = a.get("fit") == Some("stretch");
            let (sx, sy) = if stretch { (cw / iw, ch / ih) } else { (k, k) };
            let name = a.get("name").map(String::from).unwrap_or_else(|| std::path::Path::new(path).file_stem().map_or("Image".into(), |s| s.to_string_lossy().into()));
            let i = new_layer(d, &name, img, 0.0, 0.0);
            let l = &mut d.proj.layers[i];
            (l.sx, l.sy) = (sx, sy);
            let (x, y) = a.place(cw, ch, iw * sx, ih * sy, (None, None))?;
            let (dfx, dfy) = if a.has("at") || a.has("x") || a.has("y") { (0.0, 0.0) } else { ((cw - iw * sx) / 2.0, (ch - ih * sy) / 2.0) };
            l.x = x.unwrap_or(dfx);
            l.y = y.unwrap_or(dfy);
            Ok(format!("слой '{}' {}x{}", l.name, iw, ih))
        }),
        def!("load", [], [st("path").req()], "load project.json", true, |d, a| {
            let path = a.get("path").unwrap();
            let s = std::fs::read_to_string(path).map_err(|e| format!("не удалось прочитать '{path}': {e}"))?;
            d.proj = serde_json::from_str(&s).map_err(|e| format!("некорректный проект '{path}': {e}"))?;
            d.path = Some(path.into());
            Ok(format!("загружен {path}: {}x{}, слоёв {}", d.proj.w, d.proj.h, d.proj.layers.len()))
        }),
        def!("save", [], [st("path")], "save [project.json]", false, |d, a| {
            let path = a.get("path").map(String::from).or(d.path.clone()).ok_or("укажите путь: save project.json")?;
            std::fs::write(&path, serde_json::to_string(&d.proj).map_err(|e| e.to_string())?).map_err(|e| format!("не удалось записать '{path}': {e}"))?;
            d.path = Some(path.clone());
            Ok(format!("сохранено в {path}"))
        }),
        def!("export", [], [st("path").req(), num("quality"), num("scale"), col("bg"), st("only").named()], "export out.png|jpg|webp [quality=90] [scale=50%] [bg=white] [only=@layer]", false, |d, a| {
            let path = a.get("path").unwrap();
            let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let jpg = matches!(ext.as_str(), "jpg" | "jpeg");
            if !jpg && !matches!(ext.as_str(), "png" | "webp") { return Err(format!("формат '.{ext}' не поддерживается (png, jpg, webp)")) }
            let only = a.get("only").map(|s| select(&d.proj, s)).transpose()?;
            let bg = a.opt_col("bg")?.or(jpg.then_some([255, 255, 255, 255]));
            let mut img = fx::render(&d.proj, only.as_deref(), bg);
            if let Some(s) = a.nv("scale")? {
                let k = if s.pct { s.v / 100.0 } else { s.v };
                if k <= 0.0 || k > 16.0 { return Err("scale вне диапазона".into()) }
                img = fx::resample(&img, (img.width() as f32 * k).round().max(1.0) as u32, (img.height() as f32 * k).round().max(1.0) as u32);
            }
            if jpg {
                let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
                let f = std::fs::File::create(path).map_err(|e| format!("'{path}': {e}"))?;
                let q = a.f("quality", 90.0)?.clamp(1.0, 100.0) as u8;
                image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), q)
                    .encode(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
            } else {
                img.save(path).map_err(|e| format!("'{path}': {e}"))?;
            }
            Ok(format!("экспорт: {path}"))
        }),
        def!("undo", [], [num("n")], "undo [N]", false, |d, a| {
            let n = a.f("n", 1.0)? as usize;
            let done = (0..n).take_while(|_| d.undo()).count();
            Ok(format!("отменено шагов: {done}"))
        }),
        def!("redo", [], [num("n")], "redo [N]", false, |d, a| {
            let n = a.f("n", 1.0)? as usize;
            let done = (0..n).take_while(|_| d.redo()).count();
            Ok(format!("повторено шагов: {done}"))
        }),
        def!("echo", ["print"], [st("text")], "echo \"сообщение\"", false, |_, a| Ok(a.get("text").unwrap_or("").to_string())),
        def!("info", ["list"], [], "info   (холст и список слоёв)", false, |d, _| {
            let p = &d.proj;
            let mut s = format!("холст {}x{}, активный слой: {}", p.w, p.h, p.layers.get(p.active).map_or("—".into(), |l| format!("{} ({})", p.active + 1, l.name)));
            for (i, l) in p.layers.iter().enumerate().rev() {
                s += &format!("\n  {:>2}{} {}{} [{}x{}] pos=({:.0},{:.0}) scale=({:.2},{:.2}) rot={:.0} opacity={:.0}% blend={}", i + 1, if i == p.active { "*" } else { " " }, if l.visible { "" } else { "(скрыт) " }, l.name, l.img.width(), l.img.height(), l.x, l.y, l.sx, l.sy, l.rot, l.opacity * 100.0, l.blend.name());
            }
            if let Some((x, y, w, h)) = p.sel.as_deref().and_then(fx::sel_bbox) { s += &format!("\n  выделение: {w}x{h} в ({x},{y})"); }
            Ok(s)
        }),
        // ----- слои -----
        def!("select", [], [], "select @слой   (сделать слой активным)", false, |d, a| {
            let t = targets(d, a)?;
            d.proj.active = t[0];
            Ok(format!("активный слой: {}", d.proj.layers[t[0]].name))
        }),
        def!("layer-new", ["new-layer"], [st("name"), num("w"), num("h"), col("fill"), at(), num("x"), num("y")], "layer-new [name] [w h] [fill=color] [x= y=]", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let (w, h) = (a.size("w", cw)?.unwrap_or(cw).max(1.0) as u32, a.size("h", ch)?.unwrap_or(ch).max(1.0) as u32);
            let mut img = RgbaImage::new(w, h);
            if let Some(c) = a.opt_col("fill")? { img.pixels_mut().for_each(|p| p.0 = c); }
            let (x, y) = a.place(cw, ch, w as f32, h as f32, (None, None))?;
            let i = new_layer(d, a.get("name").unwrap_or("Layer"), img, x.unwrap_or(0.0), y.unwrap_or(0.0));
            Ok(format!("слой {} '{}'", i + 1, d.proj.layers[i].name))
        }),
        def!("layer-dup", ["dup", "duplicate"], [st("name")], "layer-dup [@слой] [name]", true, |d, a| {
            let i = targets(d, a)?[0];
            let mut l = d.proj.layers[i].clone();
            l.id = d.proj.next_id;
            d.proj.next_id += 1;
            d.proj.last_id = l.id;
            l.name = d.proj.unique_name(a.get("name").unwrap_or(&format!("{} copy", l.name)));
            let n = l.name.clone();
            d.proj.layers.insert(i + 1, l);
            d.proj.active = i + 1;
            Ok(format!("копия '{n}'"))
        }),
        def!("layer-del", ["del", "delete", "remove"], [], "layer-del [@слой|@all]", true, |d, a| {
            let mut t = targets(d, a)?;
            t.sort_unstable();
            for i in t.iter().rev() { d.proj.layers.remove(*i); }
            d.proj.fix_active();
            Ok(format!("удалено слоёв: {}", t.len()))
        }),
        def!("layer-rename", ["rename"], [st("name").req()], "layer-rename [@слой] \"Новое имя\"", true, |d, a| {
            let n = a.get("name").unwrap().to_string();
            each(d, a, |l| { l.name = n.clone(); Ok(()) })?;
            Ok(format!("имя: {n}"))
        }),
        def!("layer-move", ["order", "reorder"], [word("dir", ORD), num("to")], "layer-move [@слой] up|down|top|bottom | to=N", true, |d, a| {
            let i = targets(d, a)?[0];
            let n = d.proj.layers.len();
            let j = match (a.get("dir"), a.nv("to")?) {
                (_, Some(t)) => (if t.v < 0.0 { n as f32 + t.v + 1.0 } else { t.v }).clamp(1.0, n as f32) as usize - 1,
                (Some("up"), _) => (i + 1).min(n - 1),
                (Some("down"), _) => i.saturating_sub(1),
                (Some("top"), _) => n - 1,
                (Some("bottom"), _) => 0,
                _ => return Err("укажите up|down|top|bottom или to=N".into()),
            };
            let l = d.proj.layers.remove(i);
            d.proj.layers.insert(j, l);
            d.proj.active = j;
            Ok(format!("слой теперь #{}", j + 1))
        }),
        def!("layer-merge", ["merge"], [], "layer-merge [@слой]   (слить с нижним)", true, |d, a| {
            let i = targets(d, a)?[0];
            if i == 0 { return Err("под слоем ничего нет".into()) }
            let (img, x, y) = merge_img(&d.proj, &[i - 1, i]);
            let name = d.proj.layers[i - 1].name.clone();
            d.proj.layers.remove(i);
            let l = &mut d.proj.layers[i - 1];
            *l = Layer { id: l.id, name, ..Layer::new(l.id, "", img) };
            (l.x, l.y) = (x, y);
            d.proj.active = i - 1;
            Ok("слои слиты".into())
        }),
        def!("flatten", [], [], "flatten   (все видимые слои -> один размером с холст)", true, |d, _| {
            let img = fx::render(&d.proj, None, Some([0; 4]));
            d.proj.layers.clear();
            d.proj.add("Flattened", img, None);
            Ok("изображение сведено".into())
        }),
        def!("layer-clear", ["clear"], [], "layer-clear [@слой]   (сделать прозрачным)", true, |d, a| pixels(d, a, |i| i.pixels_mut().for_each(|p| p.0 = [0; 4]))),
        def!("show", [], [], "show [@слой]", true, |d, a| { each(d, a, |l| { l.visible = true; Ok(()) })?; Ok("ok".into()) }),
        def!("hide", [], [], "hide [@слой]", true, |d, a| { each(d, a, |l| { l.visible = false; Ok(()) })?; Ok("ok".into()) }),
        def!("toggle", [], [], "toggle [@слой]   (видимость)", true, |d, a| { each(d, a, |l| { l.visible = !l.visible; Ok(()) })?; Ok("ok".into()) }),
        // ----- трансформации слоя -----
        def!("move", ["position", "pos"], [at(), num("x"), num("y")], "move [center|top-left|...] [x] [y]   (+20/-15 — сдвиг, 50% — от холста)", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let n = each(d, a, |l| {
                let b = fx::bounds(l);
                let (iw, ih) = (b.2 - b.0, b.3 - b.1);
                let (x, y) = a.place(cw, ch, iw, ih, (Some(b.0), Some(b.1)))?;
                l.x += x.map_or(0.0, |x| x - b.0);
                l.y += y.map_or(0.0, |y| y - b.1);
                Ok(())
            })?;
            Ok(format!("ok ({n} сл.)"))
        }),
        def!("scale", ["zoom"], [num("s"), num("sy"), num("w"), num("h")], "scale S | scale sx sy | scale w=px [h=px]   (2, 50%, +10%, около центра слоя)", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let n = each(d, a, |l| {
                let c = l.center();
                let (pw, ph) = l.size();
                let f = |k: &str, cur: f32| -> Result<Option<f32>, String> {
                    Ok(a.nv(k)?.map(|n| { let v = if n.pct { n.v / 100.0 } else { n.v }; if n.rel { cur + v } else { v } }))
                };
                let (osx, osy) = (l.sx, l.sy);
                if let Some(s) = f("s", l.sx)? { l.sx = s; l.sy = f("sy", l.sy)?.unwrap_or(s); }
                else if let Some(s) = f("sy", l.sy)? { l.sy = s; }
                let (w, h) = (a.dim("w", cw, Some(pw * osx.abs()))?, a.dim("h", ch, Some(ph * osy.abs()))?);
                match (w, h) {
                    (Some(w), Some(h)) => { l.sx = w / pw * l.sx.signum(); l.sy = h / ph * l.sy.signum(); }
                    (Some(w), None) => { let k = w / pw; l.sx = k * l.sx.signum(); l.sy = k * l.sy.signum(); }
                    (None, Some(h)) => { let k = h / ph; l.sx = k * l.sx.signum(); l.sy = k * l.sy.signum(); }
                    _ => {}
                }
                if l.sx == 0.0 || l.sy == 0.0 { return Err("масштаб не может быть 0".into()) }
                l.x = c.0 - pw * l.sx / 2.0;
                l.y = c.1 - ph * l.sy / 2.0;
                Ok(())
            })?;
            Ok(format!("ok ({n} сл.)"))
        }),
        def!("rotate", ["rot"], [num("angle").req()], "rotate 45 | rotate +15   (градусы по часовой, вокруг центра)", true, |d, a| {
            let n = a.nv("angle")?.unwrap();
            each(d, a, |l| { l.rot = if n.rel { l.rot + n.v } else { n.v }; Ok(()) })?;
            Ok("ok".into())
        }),
        def!("opacity", ["alpha"], [num("value").req()], "opacity 50% | 0.5 | +10%   (0..100%)", true, |d, a| {
            each(d, a, |l| { l.opacity = a.frac("value", l.opacity)?.unwrap(); Ok(()) })?;
            Ok("ok".into())
        }),
        def!("blend", ["mode"], [word("mode", BLEND_NAMES).req()], "blend multiply|screen|overlay|... [@слой]", true, |d, a| {
            let m = Blend::parse(a.get("mode").unwrap()).ok_or_else(|| format!("неизвестный режим. Доступны: {}", BLEND_NAMES.join(", ")))?;
            each(d, a, |l| { l.blend = m; Ok(()) })?;
            Ok(format!("режим {}", m.name()))
        }),
        def!("apply", ["bake", "rasterize"], [], "apply [@слой]   (запечь масштаб/поворот в пиксели)", true, |d, a| {
            each(d, a, |l| {
                let (img, x, y) = fx::bake(l);
                *l = Layer { x, y, sx: 1.0, sy: 1.0, rot: 0.0, text: None, img: std::sync::Arc::new(img), ..l.clone() };
                Ok(())
            })?;
            Ok("ok".into())
        }),
        def!("crop", [], [num("x").req(), num("y").req(), num("w").req(), num("h").req()], "crop X Y W H [@слой]   (в пикселях слоя; % — от размера слоя)", true, |d, a| {
            each(d, a, |l| {
                let (w, h) = l.size();
                let g = |k, r| a.size(k, r).map(|v| v.unwrap_or(0.0).max(0.0) as u32);
                l.crop(g("x", w)?, g("y", h)?, g("w", w)?, g("h", h)?)
            })?;
            Ok("ok".into())
        }),
        def!("trim", [], [], "trim [@слой]   (убрать прозрачные поля)", true, |d, a| {
            each(d, a, |l| {
                let (x, y, w, h) = fx::alpha_bbox(&l.img).ok_or("слой полностью прозрачен")?;
                l.crop(x, y, w, h)
            })?;
            Ok("ok".into())
        }),
        def!("flip", ["mirror"], [word("dir", DIRS).req()], "flip h|v [@слой]", true, |d, a| {
            let h = a.get("dir").unwrap().starts_with('h');
            each(d, a, |l| { l.text = None; let i = l.img_mut(); *i = if h { image::imageops::flip_horizontal(i) } else { image::imageops::flip_vertical(i) }; Ok(()) })?;
            Ok("ok".into())
        }),
        def!("fit", [], [word("mode", &["contain", "cover", "stretch"]), at()], "fit [contain|cover|stretch] [@слой]   (вписать слой в холст и центрировать)", true, |d, a| {
            let (cw, ch) = proj_size(d);
            each(d, a, |l| {
                let (w, h) = l.size();
                let (kx, ky) = (cw / w, ch / h);
                let (sx, sy) = match a.get("mode").unwrap_or("contain") { "cover" => (kx.max(ky), kx.max(ky)), "stretch" => (kx, ky), _ => (kx.min(ky), kx.min(ky)) };
                (l.sx, l.sy, l.rot) = (sx, sy, 0.0);
                let (fx_, fy_) = a.get("at").and_then(anchor).unwrap_or((0.5, 0.5));
                l.x = (cw - w * sx) * fx_;
                l.y = (ch - h * sy) * fy_;
                Ok(())
            })?;
            Ok("ok".into())
        }),
        // ----- цветокоррекция -----
        def!("brightness", [], [num("v").req()], "brightness -100..100 [@слой]", true, |d, a| { let v = a.f("v", 0.0)?; pixels(d, a, |i| fx::brightness(i, v)) }),
        def!("contrast", [], [num("v").req()], "contrast -100..100 [@слой]", true, |d, a| { let v = a.f("v", 0.0)?; pixels(d, a, |i| fx::contrast(i, v)) }),
        def!("saturation", ["saturate"], [num("v").req()], "saturation -100..100 [@слой]", true, |d, a| { let v = a.f("v", 0.0)?; pixels(d, a, |i| fx::saturation(i, v)) }),
        def!("hue", [], [num("deg").req()], "hue -180..180 [@слой]   (сдвиг оттенка)", true, |d, a| { let v = a.f("deg", 0.0)?; pixels(d, a, |i| fx::hue(i, v)) }),
        def!("gamma", [], [num("g").req()], "gamma 0.5..3 [@слой]   (>1 светлее)", true, |d, a| { let v = a.f("g", 1.0)?; pixels(d, a, |i| fx::gamma(i, v)) }),
        def!("levels", [], [num("black"), num("white"), num("gamma"), num("out_black"), num("out_white")], "levels [black=0] [white=255] [gamma=1] [out_black=0] [out_white=255]", true, |d, a| {
            let (b, w, g, ob, ow) = (a.f("black", 0.0)?, a.f("white", 255.0)?, a.f("gamma", 1.0)?, a.f("out_black", 0.0)?, a.f("out_white", 255.0)?);
            pixels(d, a, |i| fx::levels(i, b, w, g, ob, ow))
        }),
        def!("invert", ["negative"], [], "invert [@слой]", true, |d, a| pixels(d, a, fx::invert)),
        def!("grayscale", ["desaturate", "bw"], [], "grayscale [@слой]", true, |d, a| pixels(d, a, fx::grayscale)),
        def!("sepia", [], [num("amount")], "sepia [amount=100]", true, |d, a| { let v = a.f("amount", 100.0)?; pixels(d, a, |i| fx::sepia(i, v)) }),
        def!("threshold", [], [num("t")], "threshold [t=128]   (чёрно-белое)", true, |d, a| { let v = a.f("t", 128.0)?; pixels(d, a, |i| fx::threshold(i, v)) }),
        def!("posterize", [], [num("levels")], "posterize [levels=4]", true, |d, a| { let v = a.f("levels", 4.0)?; pixels(d, a, |i| fx::posterize(i, v)) }),
        def!("temperature", ["warmth"], [num("v").req()], "temperature -100(холоднее)..100(теплее)", true, |d, a| { let v = a.f("v", 0.0)?; pixels(d, a, |i| fx::temperature(i, v)) }),
        def!("colorize", ["tint"], [col("color").req(), num("amount")], "colorize color [amount=100]   (тонировка)", true, |d, a| {
            let (c, v) = (a.col("color", [0; 4])?, a.f("amount", 100.0)?);
            pixels(d, a, |i| fx::colorize(i, c, v))
        }),
        def!("keyout", ["chroma"], [col("color").req(), num("tol"), num("feather")], "keyout color [tol=10] [feather=5]   (сделать цвет прозрачным)", true, |d, a| {
            let (c, t, f) = (a.col("color", [0; 4])?, a.f("tol", 10.0)?, a.f("feather", 5.0)?);
            pixels(d, a, |i| fx::keyout(i, c, t, f))
        }),
        // ----- фильтры -----
        def!("blur", ["gaussian"], [num("radius").req(), flag("pad")], "blur radius [pad=off] [@слой]   (гаусс, sigma в px; pad по умолчанию расширяет слой)", true, |d, a| {
            let (r, pad) = (a.f("radius", 0.0)?, a.flag("pad", true)?);
            each(d, a, |l| {
                if pad && r > 0.0 { let p = (r * 3.0).ceil() as u32; let g = fx::pad(&l.img, p); l.set_img(g, None); }
                let b = fx::blur(&l.img, r);
                l.text = None;
                l.img = std::sync::Arc::new(b);
                Ok(())
            })?;
            Ok("ok".into())
        }),
        def!("sharpen", [], [num("amount"), num("radius")], "sharpen [amount=100] [radius=1.5]", true, |d, a| { let (m, r) = (a.f("amount", 100.0)?, a.f("radius", 1.5)?); pixels(d, a, |i| fx::sharpen(i, r, m)) }),
        def!("median", ["denoise"], [num("radius")], "median [radius=1]   (шумоподавление, медленно на больших слоях)", true, |d, a| { let r = a.f("radius", 1.0)?.clamp(1.0, 10.0) as u32; pixels(d, a, |i| *i = fx::median(i, r)) }),
        def!("pixelate", ["mosaic"], [num("size")], "pixelate [size=8]", true, |d, a| { let s = a.f("size", 8.0)?.max(1.0) as u32; pixels(d, a, |i| fx::pixelate(i, s)) }),
        def!("noise", ["grain"], [num("amount"), flag("mono"), num("seed")], "noise [amount=20] [mono=on] [seed=1]", true, |d, a| {
            let (m, mono, s) = (a.f("amount", 20.0)?, a.flag("mono", false)?, a.f("seed", 1.0)? as u64);
            pixels(d, a, |i| fx::noise(i, m, mono, s))
        }),
        def!("vignette", [], [num("strength"), col("color")], "vignette [strength=50] [color=black]", true, |d, a| { let (s, c) = (a.f("strength", 50.0)?, a.col("color", [0, 0, 0, 255])?); pixels(d, a, |i| fx::vignette(i, s, c)) }),
        def!("emboss", [], [num("strength")], "emboss [strength=100]", true, |d, a| { let s = a.f("strength", 100.0)?; pixels(d, a, |i| fx::relief(i, false, s)) }),
        def!("edges", ["outline-edges"], [num("strength")], "edges [strength=100]   (контуры)", true, |d, a| { let s = a.f("strength", 100.0)?; pixels(d, a, |i| fx::relief(i, true, s)) }),
        def!("shadow", ["glow"], [num("dx"), num("dy"), num("blur"), col("color")], "shadow [dx=8] [dy=8] [blur=8] [color=#00000099]   (glow: dx=0 dy=0 + яркий color)", true, |d, a| {
            let (dx, dy, b, c) = (a.f("dx", 8.0)?, a.f("dy", 8.0)?, a.f("blur", 8.0)?, a.col("color", [0, 0, 0, 153])?);
            let i = targets(d, a)?[0];
            let src = d.proj.layers[i].clone();
            let p = (b * 3.0).ceil() as u32;
            let mut m = fx::pad(&src.img, p);
            m.pixels_mut().for_each(|px| px.0 = [c[0], c[1], c[2], (px[3] as f32 * c[3] as f32 / 255.0) as u8]);
            let m = fx::blur(&m, b);
            let id = d.proj.next_id;
            d.proj.next_id += 1;
            let mut s = Layer { id, name: d.proj.unique_name(&format!("{} shadow", src.name)), ..src.clone() };
            s.img = std::sync::Arc::new(m);
            s.text = None;
            let cen = src.center();
            s.set_img((*s.img).clone(), Some((cen.0 + dx, cen.1 + dy)));
            d.proj.layers.insert(i, s);
            d.proj.active = i + 1;
            Ok("тень добавлена под слоем".into())
        }),
        // ----- рисование -----
        def!("fill", [], [col("color").req()], "fill color [@слой]   (залить весь слой)", true, |d, a| { let c = a.col("color", [0; 4])?; pixels(d, a, |i| i.pixels_mut().for_each(|p| p.0 = c)) }),
        def!("rect", ["rectangle", "box"], [num("x"), num("y"), num("w"), num("h"), at(), col("color"), col("stroke"), num("width"), num("radius"), flag("erase")], "rect x y w h [color] [stroke=color] [width=2] [radius=0] [erase=on] [at=center]", true, |d, a| {
            shape_cmd(d, a, |img, x, y, w, h, st, r| fx::rect(img, x, y, w, h, r, st))
        }),
        def!("ellipse", ["oval"], [num("x"), num("y"), num("w"), num("h"), at(), col("color"), col("stroke"), num("width"), flag("erase")], "ellipse x y w h [color] [stroke=color] [width=2] [at=center]", true, |d, a| {
            shape_cmd(d, a, |img, x, y, w, h, st, _| fx::ellipse(img, x, y, w, h, st))
        }),
        def!("circle", [], [num("cx").req(), num("cy").req(), num("r").req(), col("color"), col("stroke"), num("width"), flag("erase")], "circle cx cy r [color] [stroke=color] [width=2]", true, |d, a| {
            let sel = d.proj.sel.clone();
            let (st, _) = style(a)?;
            each(d, a, |l| {
                let (w, h) = l.size();
                let (cx, cy, r) = (a.size("cx", w)?.unwrap(), a.size("cy", h)?.unwrap(), a.size("r", w.min(h))?.unwrap());
                fx::masked(l, sel.as_deref(), |i| fx::ellipse(i, cx - r, cy - r, 2.0 * r, 2.0 * r, &st));
                Ok(())
            })?;
            Ok("ok".into())
        }),
        def!("line", [], [num("x1").req(), num("y1").req(), num("x2").req(), num("y2").req(), col("color"), num("width"), flag("erase")], "line x1 y1 x2 y2 [color] [width=2]", true, |d, a| {
            let (c, w, e) = (a.col("color", [0, 0, 0, 255])?, a.f("width", 2.0)?, a.flag("erase", false)?);
            let sel = d.proj.sel.clone();
            each(d, a, |l| {
                let (lw, lh) = l.size();
                let p = |k, r| a.size(k, r).map(|v| v.unwrap());
                let (x1, y1, x2, y2) = (p("x1", lw)?, p("y1", lh)?, p("x2", lw)?, p("y2", lh)?);
                fx::masked(l, sel.as_deref(), |i| fx::line(i, (x1, y1), (x2, y2), w, c, e));
                Ok(())
            })?;
            Ok("ok".into())
        }),
        def!("bucket", ["floodfill"], [num("x").req(), num("y").req(), col("color").req(), num("tol")], "bucket x y color [tol=10]   (заливка области)", true, |d, a| {
            let (c, t) = (a.col("color", [0; 4])?, a.f("tol", 10.0)?);
            let mut n = 0;
            let sel = d.proj.sel.clone();
            each(d, a, |l| {
                let (w, h) = l.size();
                let (x, y) = (a.size("x", w)?.unwrap().max(0.0) as u32, a.size("y", h)?.unwrap().max(0.0) as u32);
                fx::masked(l, sel.as_deref(), |i| n += fx::flood(i, x, y, c, t));
                Ok(())
            })?;
            Ok(format!("залито пикселей: {n}"))
        }),
        def!("gradient", [], [col("from").req(), col("to").req(), word("type", GRAD), num("angle"), num("x1"), num("y1"), num("x2"), num("y2")], "gradient from to [type=linear|radial] [angle=90] | [x1= y1= x2= y2=]   (angle 0 — слева направо, 90 — сверху вниз; точки задают начало и конец)", true, |d, a| {
            let (c1, c2, ang) = (a.col("from", [0; 4])?, a.col("to", [0; 4])?, a.f("angle", 90.0)?);
            let rad = a.get("type") == Some("radial");
            let pts = if a.has("x2") || a.has("y2") {
                let l = &d.proj.layers[targets(d, a)?[0]];
                let (w, h) = l.size();
                Some(((a.size("x1", w)?.unwrap_or(0.0), a.size("y1", h)?.unwrap_or(0.0)), (a.size("x2", w)?.unwrap_or(w), a.size("y2", h)?.unwrap_or(h))))
            } else { None };
            pixels(d, a, |i| match pts { Some((p0, p1)) => fx::gradient_between(i, c1, c2, rad, p0, p1), None => fx::gradient(i, c1, c2, rad, ang) })
        }),
    ];
    let mut selpoly = def!("sel-poly", ["select-poly", "lasso"], [word("mode", MODES), num("feather")], "sel-poly x1,y1 x2,y2 x3,y3 ... [mode=replace|add|sub|intersect] [feather=0]   (лассо по точкам, координаты холста)", true, |d, a| {
        let pts = points(a)?;
        let m = fx::mask_poly(d.proj.w, d.proj.h, &pts);
        set_sel(d, a, m)
    });
    selpoly.rest = true;
    v.push(selpoly);
    v.extend([
        def!("sel-rect", ["select-rect", "marquee"], [num("x"), num("y"), num("w"), num("h"), at(), num("radius"), word("mode", MODES), num("feather")], "sel-rect x y w h [radius=0] [feather=0] [mode=replace|add|sub|intersect] [at=center]   (координаты холста)", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let (w, h) = (a.size("w", cw)?.unwrap_or(cw), a.size("h", ch)?.unwrap_or(ch));
            let (x, y) = a.place(cw, ch, w, h, (None, None))?;
            let m = fx::mask_rect(d.proj.w, d.proj.h, x.unwrap_or(0.0), y.unwrap_or(0.0), w, h, a.f("radius", 0.0)?);
            set_sel(d, a, m)
        }),
        def!("sel-ellipse", ["select-ellipse"], [num("x"), num("y"), num("w"), num("h"), at(), word("mode", MODES), num("feather")], "sel-ellipse x y w h [feather=0] [mode=...] [at=center]", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let (w, h) = (a.size("w", cw)?.unwrap_or(cw), a.size("h", ch)?.unwrap_or(ch));
            let (x, y) = a.place(cw, ch, w, h, (None, None))?;
            let m = fx::mask_ellipse(d.proj.w, d.proj.h, x.unwrap_or(0.0), y.unwrap_or(0.0), w, h);
            set_sel(d, a, m)
        }),
        def!("sel-wand", ["wand"], [num("x").req(), num("y").req(), num("tol"), flag("contiguous"), word("sample", &["all", "layer"]), word("mode", MODES), num("feather")], "sel-wand x y [tol=20] [contiguous=on] [sample=all|layer] [mode=...]   (волшебная палочка)", true, |d, a| {
            let (cw, ch) = proj_size(d);
            let (x, y) = (a.size("x", cw)?.unwrap().max(0.0) as u32, a.size("y", ch)?.unwrap().max(0.0) as u32);
            let img = if a.get("sample") == Some("layer") {
                let (b, x0, y0) = fx::bake(&d.proj.layers[targets(d, a)?[0]]);
                let mut c = RgbaImage::new(d.proj.w, d.proj.h);
                image::imageops::replace(&mut c, &b, x0 as i64, y0 as i64);
                c
            } else { fx::render(&d.proj, None, None) };
            let m = fx::wand(&img, x, y, a.f("tol", 20.0)?, a.flag("contiguous", true)?);
            set_sel(d, a, m)
        }),
        def!("sel-layer", ["select-layer-alpha"], [word("mode", MODES)], "sel-layer [@слой]   (выделить непрозрачные пиксели слоя)", true, |d, a| {
            let i = targets(d, a)?[0];
            let img = fx::render(&d.proj, Some(&[i]), Some([0; 4]));
            let m = image::GrayImage::from_fn(img.width(), img.height(), |x, y| image::Luma([img.get_pixel(x, y)[3]]));
            set_sel(d, a, m)
        }),
        def!("sel-all", ["select-all"], [], "sel-all", true, |d, _| { d.proj.sel = Some(std::sync::Arc::new(image::GrayImage::from_pixel(d.proj.w, d.proj.h, image::Luma([255])))); Ok("выделено всё".into()) }),
        def!("sel-none", ["deselect", "select-none"], [], "sel-none", true, |d, _| { d.proj.sel = None; Ok("выделение снято".into()) }),
        def!("sel-invert", ["select-invert"], [], "sel-invert", true, |d, _| {
            let m = d.proj.sel.as_deref().map(fx::sel_invert).unwrap_or_else(|| image::GrayImage::from_pixel(d.proj.w, d.proj.h, image::Luma([255])));
            d.proj.sel = fx::mask_empty(&m).not_then(m);
            Ok("выделение инвертировано".into())
        }),
        def!("sel-feather", ["feather"], [num("radius").req()], "sel-feather R   (растушёвка границы)", true, |d, a| {
            let m = d.proj.sel.as_deref().ok_or("нет выделения")?;
            d.proj.sel = Some(std::sync::Arc::new(fx::sel_feather(m, a.f("radius", 0.0)?)));
            Ok("ok".into())
        }),
        def!("sel-to-layer", ["selection-to-layer"], [flag("cut")], "sel-to-layer [cut=on] [@слой]   (копия выделенной части слоя на новый слой; cut — вырезать)", true, |d, a| {
            let m = d.proj.sel.clone().ok_or("нет выделения")?;
            let i = targets(d, a)?[0];
            let src = d.proj.layers[i].clone();
            let w = fx::layer_weights(&src, &m);
            let mut piece = (*src.img).clone();
            piece.pixels_mut().enumerate().for_each(|(k, p)| p[3] = (p[3] as f32 * w[k]) as u8);
            let id = d.proj.next_id;
            d.proj.next_id += 1;
            d.proj.last_id = id;
            let mut nl = Layer { id, name: d.proj.unique_name(&format!("{} cutout", src.name)), text: None, ..src };
            nl.img = std::sync::Arc::new(piece);
            if a.flag("cut", false)? {
                let l = &mut d.proj.layers[i];
                l.text = None;
                l.img_mut().pixels_mut().enumerate().for_each(|(k, p)| p[3] = (p[3] as f32 * (1.0 - w[k])) as u8);
            }
            d.proj.layers.insert(i + 1, nl);
            d.proj.active = i + 1;
            Ok("новый слой из выделения".into())
        }),
        def!("delete", ["erase-selection", "clear-selection"], [], "delete [@слой]   (стереть выделенную область слоя)", true, |d, a| {
            let m = d.proj.sel.clone().ok_or("нет выделения (sel-rect, sel-ellipse, ...)")?;
            each(d, a, |l| {
                let w = fx::layer_weights(l, &m);
                l.text = None;
                l.img_mut().pixels_mut().enumerate().for_each(|(k, p)| p[3] = (p[3] as f32 * (1.0 - w[k])) as u8);
                Ok(())
            })?;
            Ok("ok".into())
        }),
        def!("crop-selection", ["canvas-crop-selection"], [], "crop-selection   (обрезать холст по границам выделения)", true, |d, _| {
            let (x, y, w, h) = fx::sel_bbox(d.proj.sel.as_deref().ok_or("нет выделения")?).ok_or("выделение пусто")?;
            d.proj.layers.iter_mut().for_each(|l| { l.x -= x as f32; l.y -= y as f32; });
            (d.proj.w, d.proj.h, d.proj.sel) = (w, h, None);
            Ok(format!("холст {w}x{h}"))
        }),
        def!("canvas-rotate", [], [num("angle").req()], "canvas-rotate 90|180|270|-90   (поворот всего холста со слоями)", true, |d, a| {
            let ang = a.f("angle", 90.0)?.rem_euclid(360.0).round() as i32;
            let (w, h) = proj_size(d);
            if ![90, 180, 270].contains(&ang) { return Err("допустимо 90, 180, 270 или -90".into()) }
            for l in &mut d.proj.layers {
                let (cx, cy) = l.center();
                let (nx, ny) = match ang { 90 => (h - cy, cx), 180 => (w - cx, h - cy), _ => (cy, w - cx) };
                let (lw, lh) = l.size();
                l.rot += ang as f32;
                l.x = nx - lw * l.sx / 2.0;
                l.y = ny - lh * l.sy / 2.0;
            }
            if ang != 180 { (d.proj.w, d.proj.h) = (h as u32, w as u32); }
            d.proj.sel = None;
            Ok(format!("холст {}x{}", d.proj.w, d.proj.h))
        }),
        def!("canvas-flip", [], [word("dir", DIRS).req()], "canvas-flip h|v   (зеркало всего холста)", true, |d, a| {
            let horiz = a.get("dir").unwrap().starts_with('h');
            let (w, h) = proj_size(d);
            for l in &mut d.proj.layers {
                let (cx, cy) = l.center();
                let (lw, lh) = l.size();
                l.rot = -l.rot;
                let (nx, ny) = if horiz { l.sx = -l.sx; (w - cx, cy) } else { l.sy = -l.sy; (cx, h - cy) };
                l.x = nx - lw * l.sx / 2.0;
                l.y = ny - lh * l.sy / 2.0;
            }
            d.proj.sel = None;
            Ok("ok".into())
        }),
        def!("stroke", ["outline"], [num("width"), col("color"), word("side", &["outside", "inside"])], "stroke [width=3] [color=black] [side=outside|inside] [@слой]   (обводка по контуру прозрачности)", true, |d, a| {
            let (wd, c, inside) = (a.f("width", 3.0)?, a.col("color", [0, 0, 0, 255])?, a.get("side") == Some("inside"));
            each(d, a, |l| {
                l.text = None;
                if !inside { let g = fx::pad(&l.img, wd.ceil() as u32 + 2); l.set_img(g, None); }
                let o = fx::outline(&l.img, wd, c, inside);
                l.img = std::sync::Arc::new(o);
                Ok(())
            })?;
            Ok("ok".into())
        }),
    ]);
    let mut poly = def!("polygon", ["poly"], [col("color"), col("stroke"), num("width"), flag("erase")], "polygon x1,y1 x2,y2 x3,y3 ... [color] [stroke=color] [width=2]", true, |d, a| {
        let pts = points(a)?;
        let (st, _) = style(a)?;
        let sel = d.proj.sel.clone();
        each(d, a, |l| { fx::masked(l, sel.as_deref(), |i| fx::polygon(i, &pts, &st)); Ok(()) })?;
        Ok("ok".into())
    });
    poly.rest = true;
    v.push(poly);
    v.push(def!("text", ["label"], [st("text").req(), at(), num("x"), num("y"), num("size"), col("color"), word("align", ALIGN), num("spacing"), num("outline"), col("outline_color"), flag("bold"), st("font").named(), st("name").named()], "text \"Привет\" [x y | at=] [size=48] [color=white] [align=left|center|right] [outline=2 outline_color=black] [bold=on] [font=file.ttf] [name=..]", true, |d, a| {
        let size = a.f("size", 48.0)?.clamp(1.0, 2000.0);
        let color = a.col("color", [255, 255, 255, 255])?;
        let bold = a.flag("bold", false)?;
        let info = TextInfo {
            text: a.get("text").unwrap().to_string(),
            size,
            color,
            align: match a.get("align") { Some("center") => 0.5, Some("right") => 1.0, _ => 0.0 },
            spacing: a.f("spacing", 1.25)?,
            outline: a.f("outline", if bold { size / 28.0 } else { 0.0 })?,
            outline_color: a.opt_col("outline_color")?.unwrap_or(if bold { color } else { [0, 0, 0, 255] }),
            font: a.get("font").map(String::from),
        };
        let img = fx::text_layer_image(&info)?;
        let (cw, ch) = proj_size(d);
        let (x, y) = a.place(cw, ch, img.width() as f32, img.height() as f32, (None, None))?;
        let name: String = a.get("name").map(String::from).unwrap_or_else(|| info.text.lines().next().unwrap_or("Text").chars().take(24).collect());
        let i = new_layer(d, &name, img, x.unwrap_or(0.0), y.unwrap_or(0.0));
        d.proj.layers[i].text = Some(info);
        Ok(format!("текст-слой {} '{}'", i + 1, d.proj.layers[i].name))
    }));
    v.push(def!("text-edit", ["retext"], [st("text"), num("size"), col("color"), word("align", ALIGN), num("spacing"), num("outline"), col("outline_color"), st("font").named()], "text-edit [\"новый текст\"] [size= color= align= spacing= outline= outline_color=] [@слой]   (только для текстовых слоёв)", true, |d, a| {
        each(d, a, |l| {
            let mut t = l.text.clone().ok_or("это не текстовый слой (создайте командой text)")?;
            if let Some(x) = a.get("text") { t.text = x.to_string(); }
            t.size = a.f("size", t.size)?.clamp(1.0, 2000.0);
            t.color = a.col("color", t.color)?;
            if let Some(x) = a.get("align") { t.align = match x { "center" => 0.5, "right" => 1.0, _ => 0.0 }; }
            t.spacing = a.f("spacing", t.spacing)?;
            t.outline = a.f("outline", t.outline)?;
            t.outline_color = a.col("outline_color", t.outline_color)?;
            if let Some(x) = a.get("font") { t.font = Some(x.into()); }
            l.img = std::sync::Arc::new(fx::text_layer_image(&t)?);
            l.text = Some(t);
            Ok(())
        })?;
        Ok("текст изменён".into())
    }));
    v.push(def!("help", ["?"], [st("command")], "help [команда]", false, |_, a| {
        let all = defs();
        match a.get("command") {
            Some(c) => find(&all, c).map(|d| format!("{}\n  синонимы: {}", d.usage, d.alias.join(", "))).ok_or_else(|| format!("нет команды '{c}'")),
            None => Ok(all.iter().map(|d| d.name).collect::<Vec<_>>().join(" ")),
        }
    }));
    v
}


trait NotThen { fn not_then(self, m: image::GrayImage) -> Option<std::sync::Arc<image::GrayImage>>; }
impl NotThen for bool {
    fn not_then(self, m: image::GrayImage) -> Option<std::sync::Arc<image::GrayImage>> { if self { None } else { Some(std::sync::Arc::new(m)) } }
}

fn points(a: &Args) -> Result<Vec<(f32, f32)>, String> {
    let nums: Vec<f32> = a.rest.iter().flat_map(|s| s.split([',', ' '])).filter(|s| !s.is_empty()).map(|s| nv(s).map(|n| n.v).ok_or_else(|| format!("точка '{s}': ожидалось число"))).collect::<Result<_, _>>()?;
    if nums.len() < 6 || nums.len() % 2 != 0 { return Err("нужно минимум 3 точки (пары x,y)".into()) }
    Ok(nums.chunks(2).map(|c| (c[0], c[1])).collect())
}

fn set_sel(d: &mut Doc, a: &Args, mut m: image::GrayImage) -> R {
    let mode = a.get("mode").map_or(Some(fx::SelMode::Replace), fx::SelMode::parse).ok_or("неверный mode")?;
    let f = a.f("feather", 0.0)?;
    if f > 0.0 { m = fx::sel_feather(&m, f); }
    d.proj.sel = fx::sel_combine(d.proj.sel.as_deref(), m, mode).map(std::sync::Arc::new);
    Ok(match d.proj.sel.as_deref().and_then(fx::sel_bbox) {
        Some((x, y, w, h)) => format!("выделение: {w}x{h} в ({x},{y})"),
        None => "выделение пусто".into(),
    })
}

fn style(a: &Args) -> Result<(Style, f32), String> {
    let stroke = a.opt_col("stroke")?;
    let fill = a.opt_col("color")?.or(if stroke.is_none() { Some([0, 0, 0, 255]) } else { None });
    Ok((Style { fill, stroke: stroke.map(|c| (c, a.f("width", 2.0).unwrap_or(2.0))), erase: a.flag("erase", false)? }, a.f("radius", 0.0)?))
}

fn shape_cmd(d: &mut Doc, a: &Args, f: impl Fn(&mut RgbaImage, f32, f32, f32, f32, &Style, f32)) -> R {
    let (st, r) = style(a)?;
    let sel = d.proj.sel.clone();
    let n = each(d, a, |l| {
        let (lw, lh) = l.size();
        let w = a.size("w", lw)?.unwrap_or(if a.has("h") { 0.0 } else { lw });
        let h = a.size("h", lh)?.unwrap_or(w);
        let w = if w == 0.0 { h } else { w };
        let (x, y) = a.place(lw, lh, w, h, (None, None))?;
        fx::masked(l, sel.as_deref(), |i| f(i, x.unwrap_or(0.0), y.unwrap_or(0.0), w, h, &st, r));
        Ok(())
    })?;
    Ok(format!("ok ({n} сл.)"))
}

fn find<'a>(all: &'a [Def], name: &str) -> Option<&'a Def> {
    all.iter().find(|d| d.name == name || d.alias.contains(&name))
}

fn norm(s: &str) -> String { s.to_lowercase().replace(['_', '.'], "-") }

fn levenshtein(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push((prev[j] + (ca != *cb) as usize).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

// ---------- разбор аргументов ----------
fn bind(def: &Def, toks: &[Tok]) -> Result<Args, String> {
    let mut a = Args::default();
    let mut pos: Vec<Tok> = vec![];
    for t in toks {
        let mut t = t.clone();
        if let Some(k) = t.key.take() {
            let k = norm(&k).replace('-', "_");
            let canon = match k.as_str() {
                "layer" | "l" | "target" => { a.layer = Some(t.val); continue }
                "colour" | "fill" | "col" | "c" | "colour_fill" => "color",
                "anchor" => "at",
                "r" | "rad" => "radius",
                "opacity" if def.ps.iter().all(|p| p.n != "opacity") => "value",
                o => o,
            };
            match def.ps.iter().find(|p| p.n == k || p.n == canon) {
                Some(p) => { a.v.insert(p.n, t.val); }
                None => {
                    let names: Vec<&str> = def.ps.iter().map(|p| p.n).chain(["layer"]).collect();
                    let best = names.iter().min_by_key(|n| levenshtein(n, &k)).filter(|n| levenshtein(n, &k) <= 2);
                    return Err(format!("неизвестная опция '{k}'{}. Доступны: {}", best.map_or(String::new(), |b| format!(" (возможно, '{b}'?)")), names.join(", ")));
                }
            }
        } else if let (Some(p), true) = (t.val.strip_prefix('@'), !t.quoted) {
            a.layer = Some(p.to_string());
        } else {
            // «1920x1080» -> два числа
            if let Some((w, h)) = t.val.to_lowercase().split_once('x').filter(|(w, h)| !t.quoted && w.parse::<u32>().is_ok() && h.parse::<u32>().is_ok()) {
                pos.push(Tok { key: None, val: w.into(), quoted: false });
                pos.push(Tok { key: None, val: h.into(), quoted: false });
            } else {
                pos.push(t);
            }
        }
    }
    for t in pos {
        let free = |a: &Args, p: &&P| !a.v.contains_key(p.n) && !p.named;
        let slot = if t.quoted { def.ps.iter().find(|p| free(&a, p) && matches!(p.k, K::Str)) } else { None }
            .or_else(|| def.ps.iter().find(|p| free(&a, p) && !matches!(p.k, K::Str) && accepts(p.k, &t)))
            .or_else(|| def.ps.iter().find(|p| free(&a, p) && matches!(p.k, K::Str)));
        match slot {
            Some(p) => { a.v.insert(p.n, t.val); }
            None if def.rest => a.rest.push(t.val),
            None => return Err(format!("лишний или неподходящий аргумент '{}'", t.val)),
        }
    }
    if let Some(p) = def.ps.iter().find(|p| p.req && !a.v.contains_key(p.n)) {
        return Err(format!("не хватает обязательного аргумента '{}'", p.n));
    }
    Ok(a)
}

// ---------- исполнение скриптов ----------
pub struct Report {
    pub log: Vec<(bool, String)>, // (is_error, text)
    pub errors: usize,
    pub executed: usize,
}

impl Doc {
    fn lookup(&self, name: &str) -> Option<f64> {
        if let Some(v) = self.vars.get(name) { return Some(*v) }
        let p = &self.proj;
        let l = p.layers.get(p.active);
        Some(match name {
            "cw" => p.w as f64,
            "ch" => p.h as f64,
            "cx" => p.w as f64 / 2.0,
            "cy" => p.h as f64 / 2.0,
            "n" => p.layers.len() as f64,
            "lw" => l?.img.width() as f64,
            "lh" => l?.img.height() as f64,
            "lx" => l?.x as f64,
            "ly" => l?.y as f64,
            _ => return None,
        })
    }

    fn resolve(&self, t: &Tok) -> Result<Tok, String> {
        let mut out = String::new();
        let cs: Vec<char> = t.val.chars().collect();
        let mut i = 0;
        while i < cs.len() {
            if cs[i] == '$' && !(t.val.starts_with('(') && !t.quoted) {
                let braced = cs.get(i + 1) == Some(&'{');
                let st = i + 1 + braced as usize;
                let mut e = st;
                while e < cs.len() && (cs[e].is_alphanumeric() || cs[e] == '_') { e += 1; }
                let name: String = cs[st..e].iter().collect();
                if name.is_empty() { out.push('$'); i += 1; continue }
                let v = self.lookup(&name).ok_or_else(|| format!("неизвестная переменная '${name}' (задайте: set {name} = ...)"))?;
                out += &fmtnum(v);
                i = e + braced as usize;
            } else {
                out.push(cs[i]);
                i += 1;
            }
        }
        if !t.quoted && !out.is_empty() && out.chars().all(|c| c.is_alphanumeric() || c == '_') && !out.starts_with(|c: char| c.is_ascii_digit()) {
            if let Some(v) = self.lookup(&out) { out = fmtnum(v); }
        }
        if !t.quoted && out.starts_with('(') && out.ends_with(')') {
            out = fmtnum(script::eval(&out, &|n| self.lookup(n)).map_err(|e| format!("выражение {}: {e}", t.val))?);
        }
        Ok(Tok { key: t.key.clone(), val: out.replace(ESC_DOLLAR, "$"), quoted: t.quoted })
    }

    fn run_cmd(&mut self, toks: &[Tok]) -> R {
        let mut toks: Vec<Tok> = toks.iter().map(|t| self.resolve(t)).collect::<Result<_, _>>()?;
        let first = toks.remove(0);
        if first.val.starts_with('@') && !first.quoted {
            toks.insert(0, Tok { key: None, val: first.val, quoted: false });
            return self.run_cmd_named("select", toks);
        }
        self.run_cmd_named(&norm(&first.val), toks)
    }

    fn run_cmd_named(&mut self, name: &str, mut toks: Vec<Tok>) -> R {
        let name = name.to_string();
        if name == "set" {
            let mut pairs = vec![];
            let mut it = toks.iter().peekable();
            while let Some(t) = it.next() {
                if let Some(k) = &t.key { pairs.push((k.clone(), t.val.clone())) }
                else {
                    if it.peek().is_some_and(|n| n.val == "=" && n.key.is_none()) { it.next(); }
                    let v = it.next().ok_or_else(|| format!("set: нет значения для '{}'. Синтаксис: set имя = значение", t.val))?;
                    pairs.push((t.val.clone(), v.val.clone()));
                }
            }
            if pairs.is_empty() { return Err("set: Синтаксис: set имя = число   (или set a=1 b=2)".into()) }
            for (k, v) in &pairs {
                let n = nv(v).ok_or_else(|| format!("set: '{v}' — не число"))?;
                if !k.chars().all(|c| c.is_alphanumeric() || c == '_') { return Err(format!("set: недопустимое имя '{k}'")) }
                self.vars.insert(k.clone(), n.v as f64);
            }
            return Ok(pairs.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" "));
        }
        let all = defs();
        let mut def = find(&all, &name);
        // «layer new» -> layer-new
        if def.is_none() {
            if let Some(i) = toks.iter().position(|t| t.key.is_none() && !t.quoted && !t.val.starts_with('@')) {
                let two = format!("{name}-{}", norm(&toks[i].val));
                if let Some(df) = find(&all, &two) { def = Some(df); toks.remove(i); }
            }
        }
        let def = def.ok_or_else(|| {
            let best = all.iter().flat_map(|d| std::iter::once(d.name).chain(d.alias.iter().copied())).min_by_key(|n| levenshtein(n, &name));
            format!("неизвестная команда '{name}'{} (список: help)", best.filter(|b| levenshtein(b, &name) <= 3).map_or(String::new(), |b| format!(", возможно '{b}'")))
        })?;
        let hint = |e: String| format!("{e}\n    синтаксис: {}", def.usage);
        let args = bind(def, &toks).map_err(hint)?;
        if def.mutates { self.checkpoint(); }
        (def.run)(self, &args).map_err(hint)
    }

    fn exec(&mut self, stmts: &[Stmt], rep: &mut Report, keep: bool) -> bool {
        for s in stmts {
            match s {
                Stmt::Cmd { line, toks } => match self.run_cmd(toks) {
                    Ok(m) => { rep.executed += 1; rep.log.push((false, format!("{line}: {m}"))) }
                    Err(e) => {
                        rep.errors += 1;
                        rep.log.push((true, format!("строка {line}: {e}")));
                        if !keep { return false }
                    }
                },
                Stmt::Repeat { line, count, var, body } => {
                    let n = self.resolve(count).and_then(|t| nv(&t.val).map(|n| n.v as i64).ok_or(format!("repeat: '{}' — не число", t.val)));
                    match n {
                        Ok(n) if (0..=100_000).contains(&n) => {
                            let (mark, ex0) = (rep.log.len(), rep.executed);
                            for i in 0..n {
                                self.vars.insert(var.clone(), i as f64);
                                if !self.exec(body, rep, keep) { return false }
                            }
                            let errs: Vec<_> = rep.log.drain(mark..).filter(|l| l.0).collect();
                            rep.log.push((false, format!("{line}: repeat {n}× выполнено команд: {}", rep.executed - ex0)));
                            rep.log.extend(errs);
                        }
                        Ok(n) => { rep.errors += 1; rep.log.push((true, format!("строка {line}: repeat {n} вне диапазона 0..100000"))); if !keep { return false } }
                        Err(e) => { rep.errors += 1; rep.log.push((true, format!("строка {line}: {e}"))); if !keep { return false } }
                    }
                }
            }
        }
        true
    }

    /// Выполняет пачку команд как один шаг истории. Синтаксические ошибки — до выполнения.
    pub fn run(&mut self, src: &str, keep_going: bool) -> Report {
        let mut rep = Report { log: vec![], errors: 0, executed: 0 };
        let stmts = match script::parse(src) {
            Ok(s) => s,
            Err(es) => {
                for (l, e) in es { rep.log.push((true, format!("строка {l}: {e}"))); }
                rep.errors = rep.log.len();
                rep.log.push((true, "Скрипт не выполнен: исправьте синтаксические ошибки".into()));
                return rep;
            }
        };
        let base = self.undo.len();
        self.exec(&stmts, &mut rep, keep_going);
        if self.undo.len() > base + 1 { self.undo.drain(base + 1..); }
        self.proj.fix_active();
        self.rev += 1;
        rep
    }
}

fn fmtnum(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e12 { format!("{}", v as i64) } else { format!("{v}") }
}
