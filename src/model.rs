//! Единый стейт проекта: слои, холст, история. Общий для GUI и CLI.
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Add,
    Subtract,
    Difference,
    Exclusion,
    ColorDodge,
    ColorBurn,
    SoftLight,
    HardLight,
}

pub const BLENDS: [(&str, Blend); 14] = [
    ("normal", Blend::Normal),
    ("multiply", Blend::Multiply),
    ("screen", Blend::Screen),
    ("overlay", Blend::Overlay),
    ("darken", Blend::Darken),
    ("lighten", Blend::Lighten),
    ("add", Blend::Add),
    ("subtract", Blend::Subtract),
    ("difference", Blend::Difference),
    ("exclusion", Blend::Exclusion),
    ("color-dodge", Blend::ColorDodge),
    ("color-burn", Blend::ColorBurn),
    ("soft-light", Blend::SoftLight),
    ("hard-light", Blend::HardLight),
];

impl Blend {
    pub fn name(self) -> &'static str {
        BLENDS
            .iter()
            .find(|b| b.1 == self)
            .map_or("normal", |b| b.0)
    }
    pub fn parse(s: &str) -> Option<Blend> {
        let s = s.to_lowercase().replace('_', "-");
        BLENDS.iter().find(|b| b.0 == s).map(|b| b.1)
    }
}

/// Параметры текстового слоя — позволяют редактировать текст после создания.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TextInfo {
    pub text: String,
    pub size: f32,
    pub color: [u8; 4],
    pub align: f32,
    pub spacing: f32,
    pub outline: f32,
    pub outline_color: [u8; 4],
    pub font: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Layer {
    pub id: u32,
    pub name: String,
    /// Левый верхний угол (масштабированного, неповёрнутого) слоя на холсте.
    pub x: f32,
    pub y: f32,
    pub sx: f32,
    pub sy: f32,
    /// Градусы по часовой стрелке вокруг центра слоя.
    pub rot: f32,
    pub opacity: f32,
    pub blend: Blend,
    pub visible: bool,
    /// Обтравочная маска: слой виден только там, где непрозрачен слой ниже.
    #[serde(default)]
    pub clip: bool,
    #[serde(default)]
    pub text: Option<TextInfo>,
    /// Немодулируемая маска слоя (canvas-size, 0=скрыт..255=виден). Неразрушающая.
    #[serde(default, with = "pix_mask")]
    pub mask: Option<Arc<image::GrayImage>>,
    #[serde(with = "pix")]
    pub img: Arc<RgbaImage>,
}

impl Layer {
    pub fn new(id: u32, name: &str, img: RgbaImage) -> Layer {
        Layer {
            id,
            name: name.into(),
            x: 0.0,
            y: 0.0,
            sx: 1.0,
            sy: 1.0,
            rot: 0.0,
            opacity: 1.0,
            blend: Blend::Normal,
            visible: true,
            clip: false,
            text: None,
            mask: None,
            img: Arc::new(img),
        }
    }
    pub fn size(&self) -> (f32, f32) {
        (self.img.width() as f32, self.img.height() as f32)
    }
    /// Центр слоя на холсте.
    pub fn center(&self) -> (f32, f32) {
        let (w, h) = self.size();
        (self.x + w * self.sx / 2.0, self.y + h * self.sy / 2.0)
    }
    /// Точка холста -> координаты пикселей слоя.
    pub fn to_local(&self, px: f32, py: f32) -> (f32, f32) {
        let (w, h) = self.size();
        let (cx, cy) = self.center();
        let (s, c) = self.rot.to_radians().sin_cos();
        let (dx, dy) = (px - cx, py - cy);
        let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
        (u / nz(self.sx) + w / 2.0, v / nz(self.sy) + h / 2.0)
    }
    /// Пиксели слоя -> точка холста.
    pub fn to_canvas(&self, lx: f32, ly: f32) -> (f32, f32) {
        let (w, h) = self.size();
        let (cx, cy) = self.center();
        let (u, v) = ((lx - w / 2.0) * self.sx, (ly - h / 2.0) * self.sy);
        let (s, c) = self.rot.to_radians().sin_cos();
        (cx + u * c - v * s, cy + u * s + v * c)
    }
    pub fn img_mut(&mut self) -> &mut RgbaImage {
        Arc::make_mut(&mut self.img)
    }
}

fn nz(v: f32) -> f32 {
    if v.abs() < 1e-6 {
        1e-6
    } else {
        v
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Project {
    pub w: u32,
    pub h: u32,
    /// Цвет фона холста (RGBA); прозрачный по умолчанию.
    pub bg: [u8; 4],
    /// Снизу вверх: layers[0] — нижний слой.
    pub layers: Vec<Layer>,
    pub active: usize,
    pub next_id: u32,
    pub last_id: u32,
    /// Выделение: маска размером с холст (0..255). Не сохраняется в JSON.
    #[serde(skip)]
    pub sel: Option<Arc<image::GrayImage>>,
    /// Текущий пресет кисти
    #[serde(skip)]
    pub brush_preset: Option<crate::fx::BrushPreset>,
    /// Направляющие: (горизонтальная?, позиция в пикселях холста). Именованные через индекс+1.
    #[serde(default)]
    pub guides: Vec<(bool, f32)>,
}

impl Project {
    pub fn new(w: u32, h: u32) -> Project {
        Project {
            w,
            h,
            bg: [0; 4],
            layers: vec![],
            active: 0,
            next_id: 1,
            last_id: 0,
            sel: None,
            brush_preset: Some(crate::fx::BrushPreset::round(24.0, 0.7, 1.0)),
            guides: vec![],
        }
    }
    pub fn add(&mut self, name: &str, img: RgbaImage, at: Option<usize>) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.last_id = id;
        let idx = at
            .unwrap_or_else(|| {
                if self.layers.is_empty() {
                    0
                } else {
                    self.active + 1
                }
            })
            .min(self.layers.len());
        self.layers.insert(idx, Layer::new(id, name, img));
        self.active = idx;
        idx
    }
    pub fn blank(&self) -> RgbaImage {
        RgbaImage::new(self.w, self.h)
    }
    pub fn fix_active(&mut self) {
        self.active = self.active.min(self.layers.len().saturating_sub(1));
    }
    pub fn unique_name(&self, base: &str) -> String {
        if !self.layers.iter().any(|l| l.name == base) {
            return base.into();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !self.layers.iter().any(|l| &l.name == n))
            .unwrap()
    }
}

/// Документ = проект + история + переменные скриптов.
pub struct Doc {
    pub proj: Project,
    pub undo: Vec<Project>,
    pub redo: Vec<Project>,
    pub vars: HashMap<String, f64>,
    /// Открытые группы: (имя, next_id на момент открытия).
    pub groups: Vec<(String, u32)>,
    pub path: Option<String>,
    /// Растёт при каждом изменении (GUI перерисовывает холст).
    pub rev: u64,
}

impl Doc {
    pub fn new() -> Doc {
        Doc {
            proj: Project::new(1280, 720),
            undo: vec![],
            redo: vec![],
            vars: HashMap::new(),
            groups: vec![],
            path: None,
            rev: 1,
        }
    }
    pub fn checkpoint(&mut self) {
        self.push_undo(self.proj.clone());
    }
    pub fn push_undo(&mut self, p: Project) {
        self.undo.push(p);
        if self.undo.len() > 40 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.rev += 1;
    }
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(p) => {
                self.redo.push(std::mem::replace(&mut self.proj, p));
                self.rev += 1;
                true
            }
            None => false,
        }
    }
    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(p) => {
                self.undo.push(std::mem::replace(&mut self.proj, p));
                self.rev += 1;
                true
            }
            None => false,
        }
    }
}

// --- сериализация RGBA-буфера: PNG в base64 ---
mod pix {
    use image::{ImageFormat, RgbaImage};
    use serde::{Deserialize, Deserializer, Serializer};
    use std::{io::Cursor, sync::Arc};

    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn serialize<S: Serializer>(img: &Arc<RgbaImage>, s: S) -> Result<S::Ok, S::Error> {
        let mut buf = Cursor::new(vec![]);
        img.write_to(&mut buf, ImageFormat::Png)
            .map_err(serde::ser::Error::custom)?;
        let mut out = String::new();
        for c in buf.into_inner().chunks(3) {
            let n = (c[0] as u32) << 16
                | (*c.get(1).unwrap_or(&0) as u32) << 8
                | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= c.len() {
                    out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        s.serialize_str(&out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Arc<RgbaImage>, D::Error> {
        let s = String::deserialize(d)?;
        let (mut bytes, mut acc, mut bits) = (vec![], 0u32, 0);
        for ch in s.bytes().filter(|c| *c != b'=') {
            let v = T
                .iter()
                .position(|t| *t == ch)
                .ok_or_else(|| serde::de::Error::custom("bad base64"))? as u32;
            acc = acc << 6 | v;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                bytes.push((acc >> bits & 0xff) as u8);
            }
        }
        let img = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
            .map_err(serde::de::Error::custom)?;
        Ok(Arc::new(img.to_rgba8()))
    }
}

/// Как `pix`, но для опциональной одноканальной маски слоя (GrayImage).
mod pix_mask {
    use image::{GrayImage, ImageFormat};
    use serde::{Deserialize, Deserializer, Serializer};
    use std::{io::Cursor, sync::Arc};

    pub fn serialize<S: Serializer>(
        m: &Option<Arc<GrayImage>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        match m {
            None => s.serialize_none(),
            Some(img) => {
                let mut buf = Cursor::new(vec![]);
                img.write_to(&mut buf, ImageFormat::Png)
                    .map_err(serde::ser::Error::custom)?;
                s.serialize_some(&base64::encode(&buf.into_inner()))
            }
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Arc<GrayImage>>, D::Error> {
        let opt: Option<String> = Option::deserialize(d)?;
        match opt {
            None => Ok(None),
            Some(s) => {
                let bytes = base64::decode(&s).map_err(serde::de::Error::custom)?;
                let img = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
                    .map_err(serde::de::Error::custom)?;
                Ok(Some(Arc::new(img.to_luma8())))
            }
        }
    }

    mod base64 {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        pub fn encode(data: &[u8]) -> String {
            let mut out = String::new();
            for c in data.chunks(3) {
                let n = (c[0] as u32) << 16
                    | (*c.get(1).unwrap_or(&0) as u32) << 8
                    | *c.get(2).unwrap_or(&0) as u32;
                for i in 0..4 {
                    if i <= c.len() {
                        out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                    } else {
                        out.push('=');
                    }
                }
            }
            out
        }
        pub fn decode(s: &str) -> Result<Vec<u8>, String> {
            let (mut bytes, mut acc, mut bits) = (vec![], 0u32, 0);
            for ch in s.bytes().filter(|c| *c != b'=') {
                let v = T
                    .iter()
                    .position(|t| *t == ch)
                    .ok_or_else(|| "bad base64".to_string())? as u32;
                acc = acc << 6 | v;
                bits += 6;
                if bits >= 8 {
                    bits -= 8;
                    bytes.push((acc >> bits & 0xff) as u8);
                }
            }
            Ok(bytes)
        }
    }
}
