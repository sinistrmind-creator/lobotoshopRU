//! Тёмный GUI: инструменты, холст, панель слоёв, диалоги коррекции и отдельное окно CLI.
use crate::fx;
use crate::icons::{self, Ic};
use crate::model::*;
use egui_phosphor::regular as ph;
use eframe::egui::{
    self, Color32, CornerRadius, Event, Key, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke,
    Vec2,
};
use image::{GrayImage, RgbaImage};
use std::collections::HashMap;
use std::sync::Arc;

const ACCENT: Color32 = Color32::from_rgb(214, 150, 40);
/// Значение brush_preset_idx, когда кисть отредактирована вручную и не совпадает ни с одним
/// пунктом списка (показывается как "Кастом").
const CUSTOM_PRESET: usize = usize::MAX;

#[derive(PartialEq, Clone, Copy)]
enum Tool {
    Move,
    Marquee,
    Ellipse,
    Lasso,
    Wand,
    Crop,
    Brush,
    Eraser,
    Bucket,
    Gradient,
    Pipette,
    Text,
    Shape,
    Hand,
    Zoom,
}

const TOOLS: [(Tool, Ic, &str, Key); 15] = [
    (
        Tool::Move,
        Ic::Move,
        "Перемещение / трансформация (V)",
        Key::V,
    ),
    (
        Tool::Marquee,
        Ic::Marquee,
        "Прямоугольное выделение (M)",
        Key::M,
    ),
    (
        Tool::Ellipse,
        Ic::MarqueeEllipse,
        "Овальное выделение (O)",
        Key::O,
    ),
    (Tool::Lasso, Ic::Lasso, "Лассо (L)", Key::L),
    (Tool::Wand, Ic::Wand, "Волшебная палочка (W)", Key::W),
    (Tool::Crop, Ic::Crop, "Кадрирование холста (C)", Key::C),
    (Tool::Brush, Ic::Brush, "Кисть (B)", Key::B),
    (Tool::Eraser, Ic::Eraser, "Ластик (E)", Key::E),
    (Tool::Bucket, Ic::Bucket, "Заливка (F)", Key::F),
    (Tool::Gradient, Ic::Gradient, "Градиент (G)", Key::G),
    (Tool::Pipette, Ic::Pipette, "Пипетка (I)", Key::I),
    (Tool::Text, Ic::Text, "Текст (T)", Key::T),
    (Tool::Shape, Ic::Shape, "Фигуры (U)", Key::U),
    (
        Tool::Hand,
        Ic::Hand,
        "Рука / панорама (H, или Пробел)",
        Key::H,
    ),
    (Tool::Zoom, Ic::Zoom, "Масштаб (Z)", Key::Z),
];

#[derive(PartialEq, Clone, Copy)]
enum ShapeKind {
    Rect,
    Ellipse,
    Line,
}

#[derive(Clone, Copy)]
enum Handle {
    Corner,
    Edge(usize),
    Rotate,
}

enum Drag {
    None,
    Move {
        start: (f32, f32),
        orig: (f32, f32),
    },
    Handle {
        h: Handle,
        c: (f32, f32),
        sx: f32,
        sy: f32,
        rot: f32,
        v0: (f32, f32),
    },
    Rubber {
        start: (f32, f32),
        cur: (f32, f32),
    },
    Lasso(Vec<(f32, f32)>),
    Paint(Box<fx::Stroke>),
}

struct TextDlg {
    x: f32,
    y: f32,
    text: String,
    size: f32,
}
struct Adj {
    title: &'static str,
    tmpl: &'static str,
    ctl: Vec<(&'static str, &'static str, f32, f32, f32)>,
    vals: Vec<f32>,
    base: Project,
    redo: Vec<Project>,
}
struct NewDlg {
    w: u32,
    h: u32,
    bg: usize,
}

type AdjDef = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str, f32, f32, f32)],
);
const ADJ: &[AdjDef] = &[
    (
        "Яркость / контраст",
        "brightness {b}\ncontrast {c}",
        &[
            ("b", "Яркость", -100.0, 100.0, 0.0),
            ("c", "Контраст", -100.0, 100.0, 0.0),
        ],
    ),
    (
        "Тон / насыщенность",
        "hue {h}\nsaturation {s}",
        &[
            ("h", "Тон", -180.0, 180.0, 0.0),
            ("s", "Насыщенность", -100.0, 100.0, 0.0),
        ],
    ),
    (
        "Температура",
        "temperature {t}",
        &[("t", "Холоднее ← → теплее", -100.0, 100.0, 0.0)],
    ),
    ("Гамма", "gamma {g}", &[("g", "Гамма", 0.3, 3.0, 1.0)]),
    (
        "Уровни",
        "levels black={b} white={w} gamma={g}",
        &[
            ("b", "Чёрная точка", 0.0, 254.0, 0.0),
            ("w", "Белая точка", 1.0, 255.0, 255.0),
            ("g", "Гамма", 0.3, 3.0, 1.0),
        ],
    ),
    (
        "Постеризация",
        "posterize {n}",
        &[("n", "Уровней", 2.0, 16.0, 4.0)],
    ),
    (
        "Порог",
        "threshold {t}",
        &[("t", "Порог", 0.0, 255.0, 128.0)],
    ),
    ("Сепия", "sepia {a}", &[("a", "Сила", 0.0, 100.0, 100.0)]),
    (
        "Размытие по Гауссу",
        "blur {r}",
        &[("r", "Радиус", 0.0, 80.0, 6.0)],
    ),
    (
        "Резкость",
        "sharpen amount={a} radius={r}",
        &[
            ("a", "Сила", 0.0, 300.0, 100.0),
            ("r", "Радиус", 0.3, 10.0, 1.5),
        ],
    ),
    (
        "Шум",
        "noise amount={a}",
        &[("a", "Сила", 0.0, 100.0, 20.0)],
    ),
    (
        "Пикселизация",
        "pixelate {s}",
        &[("s", "Размер", 1.0, 80.0, 8.0)],
    ),
    (
        "Виньетка",
        "vignette {s}",
        &[("s", "Сила", 0.0, 100.0, 50.0)],
    ),
    (
        "Тень / свечение",
        "shadow dx={x} dy={y} blur={b}",
        &[
            ("x", "Смещение X", -60.0, 60.0, 8.0),
            ("y", "Смещение Y", -60.0, 60.0, 8.0),
            ("b", "Размытие", 0.0, 60.0, 8.0),
        ],
    ),
    (
        "Обводка слоя",
        "stroke width={w}",
        &[("w", "Толщина", 1.0, 40.0, 4.0)],
    ),
];

pub struct App {
    doc: Doc,
    tex: Option<egui::TextureHandle>,
    tex_rev: u64,
    render_img: RgbaImage,
    sel_tex: Option<egui::TextureHandle>,
    sel_key: usize,
    thumbs: HashMap<u32, egui::TextureHandle>,
    thumb_rev: u64,
    zoom: f32,
    pan: Vec2,
    fit: bool,
    tool: Tool,
    drag: Drag,
    fg: Color32,
    bg: Color32,
    brush_size: f32,
    hardness: f32,
    brush_opacity: f32,
    tol: f32,
    contiguous: bool,
    sel_mode: usize,
    feather: f32,
    shape: ShapeKind,
    radius: f32,
    stroke_w: f32,
    fill_on: bool,
    stroke_on: bool,
    grad_style: fx::GradientStyle,
    fade: bool,
    autoselect: bool,
    snap: bool,
    grid: bool,
    guides: Vec<(bool, f32)>,
    crop: Option<(f32, f32, f32, f32)>,
    text_dlg: Option<TextDlg>,
    adj: Option<Adj>,
    new_dlg: Option<NewDlg>,
    cli_open: bool,
    cli_text: String,
    cli_log: Vec<(bool, String)>,
    keep_going: bool,
    clear_ok: bool,
    prompt: Option<String>,
    status: String,
    frames: u32,
    // Кисть: пресеты и динамика
    show_brush_panel: bool,
    brush_presets: Vec<fx::BrushPreset>,
    brush_preset_idx: usize,
    /// Рабочая копия пресета для окна "Настройки кисти" — живёт, пока окно открыто, чтобы
    /// слайдеры не откатывались каждый кадр (см. `dialogs`).
    brush_edit: fx::BrushPreset,
    /// Снимок на момент открытия окна — чтобы "Отмена" действительно отменяла правки.
    brush_edit_before: (fx::BrushPreset, usize),
}

fn rgba(c: Color32) -> [u8; 4] {
    c.to_srgba_unmultiplied()
}
fn hex(c: Color32) -> String {
    let v = rgba(c);
    format!("#{:02x}{:02x}{:02x}{:02x}", v[0], v[1], v[2], v[3])
}
fn esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('$', "\\$")
}
fn num(v: f32) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
const MODES: [(&str, fx::SelMode); 4] = [
    ("Новое", fx::SelMode::Replace),
    ("Добавить", fx::SelMode::Add),
    ("Вычесть", fx::SelMode::Sub),
    ("Пересечение", fx::SelMode::Intersect),
];
const SWATCHES: [u32; 20] = [
    0x000000, 0xffffff, 0x808080, 0xc0c0c0, 0xe63232, 0xfa8c1e, 0xfadc28, 0x8ce628, 0x28aa46,
    0x28d2e6, 0x285ae6, 0x4b3cc8, 0x8c46c8, 0xdc32c8, 0xfa96be, 0x825028, 0x143c64, 0xffd24a,
    0x7b2ff7, 0x0f1020,
];

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, script: Option<String>) -> App {
        cc.egui_ctx.all_styles_mut(|s| {
            let v = &mut s.visuals;
            *v = egui::Visuals::dark();
            v.panel_fill = Color32::from_gray(30);
            v.window_fill = Color32::from_gray(34);
            v.extreme_bg_color = Color32::from_gray(18);
            v.override_text_color = Some(Color32::from_gray(205));
            v.selection.bg_fill = Color32::from_rgb(120, 82, 20);
            v.selection.stroke = Stroke::new(1.0, ACCENT);
            for w in [
                &mut v.widgets.noninteractive,
                &mut v.widgets.inactive,
                &mut v.widgets.hovered,
                &mut v.widgets.active,
                &mut v.widgets.open,
            ] {
                w.corner_radius = CornerRadius::ZERO;
            }
            v.widgets.inactive.bg_fill = Color32::from_gray(48);
            v.widgets.inactive.weak_bg_fill = Color32::from_gray(48);
            v.widgets.hovered.weak_bg_fill = Color32::from_gray(66);
            v.window_corner_radius = CornerRadius::ZERO;
            s.spacing.item_spacing = Vec2::new(6.0, 4.0);
        });
        let mut fonts = egui::FontDefinitions::default();
        egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
        cc.egui_ctx.set_fonts(fonts);
        let builtins = fx::builtin_brushes();
        let mut app = App {
            doc: Doc::new(),
            tex: None,
            tex_rev: 0,
            render_img: RgbaImage::new(1, 1),
            sel_tex: None,
            sel_key: 0,
            thumbs: HashMap::new(),
            thumb_rev: 0,
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit: true,
            tool: Tool::Move,
            drag: Drag::None,
            fg: Color32::BLACK,
            bg: Color32::WHITE,
            brush_size: 24.0,
            hardness: 70.0,
            brush_opacity: 100.0,
            tol: 24.0,
            contiguous: true,
            sel_mode: 0,
            feather: 0.0,
            shape: ShapeKind::Rect,
            radius: 0.0,
            stroke_w: 4.0,
            fill_on: true,
            stroke_on: false,
            grad_style: fx::GradientStyle::Linear,
            fade: false,
            autoselect: true,
            snap: true,
            grid: false,
            guides: vec![],
            crop: None,
            text_dlg: None,
            adj: None,
            new_dlg: None,
            cli_open: true,
            cli_text: String::new(),
            cli_log: vec![(
                false,
                "Вставьте пачку команд и нажмите Ctrl+Enter. Справка: help".into(),
            )],
            keep_going: false,
            clear_ok: true,
            prompt: None,
            status: "готово".into(),
            frames: 0,
            show_brush_panel: false,
            brush_presets: builtins,
            brush_preset_idx: 0,
            brush_edit: fx::BrushPreset::default(),
            brush_edit_before: (fx::BrushPreset::default(), 0),
        };
        app.doc.run("new 1280 720 bg=white", false);
        app.doc.undo.clear();
        if let Some(s) = script {
            let r = app.doc.run(&s, true);
            app.cli_log = r.log;
        }
        app
    }

    fn run(&mut self, src: &str) {
        let r = self.doc.run(src, self.keep_going);
        self.status = if r.errors == 0 {
            format!("выполнено команд: {}", r.executed)
        } else {
            format!("ошибок: {}", r.errors)
        };
        self.cli_log = r.log;
        self.thumb_rev = 0;
    }

    /// Выполнить команду из меню и показать ошибку в статусе.
    fn cmd(&mut self, c: &str) {
        let r = self.doc.run(c, false);
        self.status = r.log.last().map_or(String::new(), |l| l.1.clone());
        self.thumb_rev = 0;
    }

    fn commit(&mut self, r: &egui::Response, before: &Project) {
        if r.drag_started() || (r.changed() && !r.dragged()) {
            self.doc.push_undo(before.clone());
        }
        if r.changed() {
            self.doc.rev += 1;
        }
    }

    fn open_adj(&mut self, i: usize) {
        let (title, tmpl, ctl) = ADJ[i];
        self.adj = Some(Adj {
            title,
            tmpl,
            ctl: ctl.to_vec(),
            vals: ctl.iter().map(|c| c.4).collect(),
            base: self.doc.proj.clone(),
            redo: std::mem::take(&mut self.doc.redo),
        });
    }

    fn adj_preview(&mut self) {
        let Some(a) = &self.adj else { return };
        let mut cmd = a.tmpl.to_string();
        for (c, v) in a.ctl.iter().zip(&a.vals) {
            cmd = cmd.replace(&format!("{{{}}}", c.0), &num(*v));
        }
        self.doc.proj = a.base.clone();
        let u = self.doc.undo.len();
        let r = self.doc.run(&cmd, false);
        self.doc.undo.truncate(u);
        self.status = r.log.last().map_or(String::new(), |l| l.1.clone());
    }

    fn mi(&mut self, ui: &mut egui::Ui, label: &str, cmd: &str) {
        if ui.button(label).clicked() {
            self.cmd(cmd);
            ui.close();
        }
    }
    fn mp(&mut self, ui: &mut egui::Ui, label: &str, cmd: &str) {
        if ui.button(label).clicked() {
            self.prompt = Some(cmd.into());
            ui.close();
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Файл", |ui| {
                if ui.button("Новый холст…").clicked() {
                    self.new_dlg = Some(NewDlg {
                        w: 1920,
                        h: 1080,
                        bg: 0,
                    });
                    ui.close();
                }
                self.mp(ui, "Открыть изображение…", "open \"photo.png\" fit=contain");
                self.mp(ui, "Открыть проект…", "load \"project.json\"");
                self.mp(ui, "Сохранить проект…", "save \"project.json\"");
                self.mp(ui, "Экспорт PNG / JPG / WEBP…", "export \"out.png\"");
            });
            ui.menu_button("Правка", |ui| {
                if ui.button("Отменить   Ctrl+Z").clicked() {
                    self.doc.undo();
                    ui.close();
                }
                if ui.button("Повторить   Ctrl+Shift+Z").clicked() {
                    self.doc.redo();
                    ui.close();
                }
                ui.separator();
                self.mi(ui, "Стереть выделенное   Del", "delete");
            });
            ui.menu_button("Изображение", |ui| {
                self.mp(ui, "Размер холста…", "canvas-resize 1920 1080");
                self.mp(ui, "Масштаб холста…", "canvas-scale 50%");
                self.mi(ui, "Кадрировать по выделению", "crop-selection");
                ui.separator();
                self.mi(ui, "Повернуть на 90° по часовой", "canvas-rotate 90");
                self.mi(ui, "Повернуть на 90° против часовой", "canvas-rotate -90");
                self.mi(ui, "Повернуть на 180°", "canvas-rotate 180");
                self.mi(ui, "Отразить по горизонтали", "canvas-flip h");
                self.mi(ui, "Отразить по вертикали", "canvas-flip v");
                self.mp(ui, "Фон холста…", "canvas-bg white");
            });
            ui.menu_button("Слой", |ui| {
                self.mi(ui, "Новый слой", "layer-new");
                self.mi(ui, "Дубликат   Ctrl+J", "layer-dup");
                self.mi(ui, "Удалить", "layer-del");
                self.mi(ui, "Слить с нижним", "layer-merge");
                self.mi(ui, "Свести все", "flatten");
                ui.separator();
                self.mi(ui, "Запечь трансформацию", "apply");
                self.mi(ui, "Обрезать прозрачные поля", "trim");
                self.mi(ui, "Отразить по горизонтали", "flip h");
                self.mi(ui, "Отразить по вертикали", "flip v");
                self.mi(ui, "Подогнать под холст", "fit contain");
                ui.separator();
                if ui.button("Тень / свечение…").clicked() {
                    self.open_adj(13);
                    ui.close();
                }
                if ui.button("Обводка…").clicked() {
                    self.open_adj(14);
                    ui.close();
                }
            });
            ui.menu_button("Коррекция", |ui| {
                for i in 0..8 {
                    if ui.button(format!("{}…", ADJ[i].0)).clicked() {
                        self.open_adj(i);
                        ui.close();
                    }
                }
                ui.separator();
                self.mi(ui, "Инверсия", "invert");
                self.mi(ui, "Чёрно-белое", "grayscale");
            });
            ui.menu_button("Фильтры", |ui| {
                for i in 8..13 {
                    if ui.button(format!("{}…", ADJ[i].0)).clicked() {
                        self.open_adj(i);
                        ui.close();
                    }
                }
                ui.separator();
                self.mi(ui, "Рельеф", "emboss");
                self.mi(ui, "Контуры", "edges");
                self.mi(ui, "Убрать шум (медиана)", "median");
            });
            ui.menu_button("Выделение", |ui| {
                self.mi(ui, "Всё   Ctrl+A", "sel-all");
                self.mi(ui, "Снять   Ctrl+D", "sel-none");
                self.mi(ui, "Инвертировать   Ctrl+Shift+I", "sel-invert");
                self.mp(ui, "Растушёвка…", "sel-feather 8");
                self.mi(ui, "По прозрачности слоя", "sel-layer");
                ui.separator();
                self.mi(ui, "Копировать на новый слой", "sel-to-layer");
                self.mi(ui, "Вырезать на новый слой", "sel-to-layer cut=on");
            });
            ui.menu_button("Кисть", |ui| {
                if ui.button("Настройки кисти…").clicked() {
                    self.brush_edit = self.active_brush_preset();
                    self.brush_edit_before = (self.brush_edit.clone(), self.brush_preset_idx);
                    self.show_brush_panel = true;
                    ui.close();
                }
                if ui.button("Список пресетов").clicked() {
                    self.cmd("brush-presets");
                    ui.close();
                }
                ui.separator();
                let mut last_group = "";
                for (i, p) in self.brush_presets.iter().enumerate() {
                    if p.group != last_group {
                        ui.label(egui::RichText::new(&p.group).weak().small());
                        last_group = &p.group;
                    }
                    if ui
                        .selectable_value(&mut self.brush_preset_idx, i, &p.name)
                        .clicked()
                    {
                        self.doc.proj.brush_preset = Some(p.clone());
                        self.brush_size = p.size;
                        self.hardness = p.hardness * 100.0;
                        self.brush_opacity = p.opacity * 100.0;
                        ui.close();
                    }
                }
            });
            ui.menu_button("Вид", |ui| {
                if ui.button("Вписать в окно").clicked() {
                    self.fit = true;
                    ui.close();
                }
                if ui.button("100%").clicked() {
                    self.zoom = 1.0;
                    self.pan = Vec2::ZERO;
                    ui.close();
                }
                ui.checkbox(&mut self.grid, "Сетка");
                ui.checkbox(&mut self.snap, "Привязка и направляющие");
                ui.checkbox(&mut self.cli_open, "Окно CLI");
            });
        });
    }

    // ---------- геометрия и поиск ----------
    fn active(&self) -> Option<&Layer> {
        self.doc.proj.layers.get(self.doc.proj.active)
    }

    fn hit_layer(&self, c: (f32, f32)) -> Option<usize> {
        self.doc
            .proj
            .layers
            .iter()
            .enumerate()
            .rev()
            .find(|(_, l)| {
                if !l.visible {
                    return false;
                }
                let (u, v) = l.to_local(c.0, c.1);
                let (w, h) = l.size();
                u >= 0.0 && v >= 0.0 && u < w && v < h && l.img.get_pixel(u as u32, v as u32)[3] > 8
            })
            .map(|(i, _)| i)
    }

    /// Точки рамки трансформации в координатах холста: 4 угла, 4 середины рёбер, ручка вращения.
    fn handle_pts(&self, l: &Layer) -> ([(f32, f32); 4], [(f32, f32); 4], (f32, f32)) {
        let (w, h) = l.size();
        let c = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|p| l.to_canvas(p.0, p.1));
        let e = [(w / 2.0, 0.0), (w, h / 2.0), (w / 2.0, h), (0.0, h / 2.0)]
            .map(|p| l.to_canvas(p.0, p.1));
        let cen = l.center();
        let (dx, dy) = (e[0].0 - cen.0, e[0].1 - cen.1);
        let n = (dx * dx + dy * dy).sqrt().max(1e-3);
        let off = 28.0 / self.zoom;
        (c, e, (e[0].0 + dx / n * off, e[0].1 + dy / n * off))
    }

    fn hit_handle(&self, mc: (f32, f32)) -> Option<Handle> {
        let l = self.active().filter(|l| l.visible)?;
        let (c, e, r) = self.handle_pts(l);
        let tol = 9.0 / self.zoom;
        let near = |p: (f32, f32)| (p.0 - mc.0).abs() < tol && (p.1 - mc.1).abs() < tol;
        if near(r) {
            return Some(Handle::Rotate);
        }
        (0..4)
            .find(|i| near(c[*i]))
            .map(|_| Handle::Corner)
            .or_else(|| (0..4).find(|i| near(e[*i])).map(Handle::Edge))
    }

    fn set_sel(&mut self, m: GrayImage, mode: fx::SelMode) {
        self.doc.checkpoint();
        self.doc.proj.sel = fx::sel_combine(self.doc.proj.sel.as_deref(), m, mode).map(Arc::new);
    }

    fn mode(&self, mods: Modifiers) -> fx::SelMode {
        if mods.command || mods.ctrl {
            fx::SelMode::Add
        } else if mods.alt {
            fx::SelMode::Sub
        } else {
            MODES[self.sel_mode].1
        }
    }

    // ---------- инструменты ----------
    fn begin_drag(&mut self, s: (f32, f32), mods: Modifiers) {
        match self.tool {
            Tool::Move => {
                if let Some(h) = self.hit_handle(s) {
                    let l = self.active().unwrap();
                    let c = l.center();
                    let d = Drag::Handle {
                        h,
                        c,
                        sx: l.sx,
                        sy: l.sy,
                        rot: l.rot,
                        v0: (s.0 - c.0, s.1 - c.1),
                    };
                    self.doc.checkpoint();
                    self.drag = d;
                    return;
                }
                if self.autoselect || mods.command {
                    if let Some(i) = self.hit_layer(s) {
                        self.doc.proj.active = i;
                    }
                }
                if let Some(l) = self.active() {
                    let d = Drag::Move {
                        start: s,
                        orig: (l.x, l.y),
                    };
                    self.doc.checkpoint();
                    self.drag = d;
                }
            }
            Tool::Marquee | Tool::Ellipse | Tool::Crop | Tool::Shape | Tool::Gradient => {
                self.drag = Drag::Rubber { start: s, cur: s }
            }
            Tool::Lasso => self.drag = Drag::Lasso(vec![s]),
            Tool::Brush | Tool::Eraser => {
                let (i, sel) = (self.doc.proj.active, self.doc.proj.sel.clone());
                if let Some(l) = self.doc.proj.layers.get(i).filter(|l| l.visible) {
                    // Тип/динамика — из выбранного пресета, размер/жёсткость/непрозрачность — из
                    // быстрых слайдеров тулбара (см. active_brush_preset).
                    let preset = self.active_brush_preset();
                    let mut st = fx::Stroke::new_with_preset(
                        l,
                        sel.as_deref(),
                        rgba(self.fg),
                        self.tool == Tool::Eraser,
                        &preset,
                    );
                    st.add(l.to_local(s.0, s.1));
                    self.doc.checkpoint();
                    let l = &mut self.doc.proj.layers[i];
                    l.text = None;
                    st.apply(l);
                    self.drag = Drag::Paint(Box::new(st));
                }
            }
            _ => {}
        }
    }

    fn update_drag(
        &mut self,
        ui: &egui::Ui,
        mc: (f32, f32),
        mods: Modifiers,
        to_c: &dyn Fn(Pos2) -> (f32, f32),
    ) {
        let i = self.doc.proj.active;
        let (cw, ch) = (self.doc.proj.w as f32, self.doc.proj.h as f32);
        let mut guides = vec![];
        match &mut self.drag {
            Drag::Move { start, orig } => {
                let (nx, ny) = (orig.0 + mc.0 - start.0, orig.1 + mc.1 - start.1);
                let others: Vec<(f32, f32, f32, f32)> = self
                    .doc
                    .proj
                    .layers
                    .iter()
                    .enumerate()
                    .filter(|(k, l)| *k != i && l.visible)
                    .map(|(_, l)| fx::bounds(l))
                    .collect();
                if let Some(l) = self.doc.proj.layers.get_mut(i) {
                    l.x = nx;
                    l.y = ny;
                    if self.snap && !mods.alt {
                        let b = fx::bounds(l);
                        let th = 8.0 / self.zoom;
                        let mut xs = vec![0.0, cw / 2.0, cw];
                        let mut ys = vec![0.0, ch / 2.0, ch];
                        for o in &others {
                            xs.extend([o.0, (o.0 + o.2) / 2.0, o.2]);
                            ys.extend([o.1, (o.1 + o.3) / 2.0, o.3]);
                        }
                        let best = |mine: [f32; 3], t: &[f32]| {
                            mine.iter()
                                .flat_map(|m| t.iter().map(move |x| (*x - *m, *x)))
                                .filter(|d| d.0.abs() < th)
                                .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
                        };
                        if let Some((d, g)) = best([b.0, (b.0 + b.2) / 2.0, b.2], &xs) {
                            l.x += d;
                            guides.push((true, g));
                        }
                        if let Some((d, g)) = best([b.1, (b.1 + b.3) / 2.0, b.3], &ys) {
                            l.y += d;
                            guides.push((false, g));
                        }
                    }
                }
                self.doc.rev += 1;
            }
            Drag::Handle {
                h,
                c,
                sx,
                sy,
                rot,
                v0,
            } => {
                if let Some(l) = self.doc.proj.layers.get_mut(i) {
                    let (w, hh) = l.size();
                    let v = (mc.0 - c.0, mc.1 - c.1);
                    let (s, co) = rot.to_radians().sin_cos();
                    let (u, t) = (v.0 * co + v.1 * s, -v.0 * s + v.1 * co);
                    match h {
                        Handle::Rotate => {
                            let mut a = v.1.atan2(v.0).to_degrees() + 90.0;
                            if mods.shift {
                                a = (a / 15.0).round() * 15.0;
                            }
                            l.rot = a;
                        }
                        Handle::Corner if !(mods.command || mods.ctrl) => {
                            let k = (v.0.hypot(v.1) / v0.0.hypot(v0.1).max(1e-3)).max(0.01);
                            l.sx = *sx * k;
                            l.sy = *sy * k;
                        }
                        Handle::Corner => {
                            l.sx = sx.signum() * (u.abs() / (w / 2.0)).max(0.01);
                            l.sy = sy.signum() * (t.abs() / (hh / 2.0)).max(0.01);
                        }
                        Handle::Edge(k) => {
                            if *k % 2 == 0 {
                                l.sy = sy.signum() * (t.abs() / (hh / 2.0)).max(0.01);
                            } else {
                                l.sx = sx.signum() * (u.abs() / (w / 2.0)).max(0.01);
                            }
                        }
                    }
                    l.x = c.0 - w * l.sx / 2.0;
                    l.y = c.1 - hh * l.sy / 2.0;
                }
                self.doc.rev += 1;
            }
            Drag::Rubber { cur, .. } => *cur = mc,
            Drag::Lasso(p) => {
                if p.last()
                    .is_none_or(|q| (q.0 - mc.0).hypot(q.1 - mc.1) > 1.5 / self.zoom)
                {
                    p.push(mc);
                }
            }
            Drag::Paint(st) => {
                let pts: Vec<(f32, f32)> = ui.input(|inp| {
                    inp.events
                        .iter()
                        .filter_map(|e| {
                            if let Event::PointerMoved(p) = e {
                                Some(to_c(*p))
                            } else {
                                None
                            }
                        })
                        .collect()
                });
                if let Some(l) = self.doc.proj.layers.get_mut(i) {
                    for p in if pts.is_empty() { vec![mc] } else { pts } {
                        st.add(l.to_local(p.0, p.1));
                    }
                    st.apply(l);
                }
                self.doc.rev += 1;
            }
            Drag::None => {}
        }
        self.guides = guides;
    }

    fn end_drag(&mut self, mods: Modifiers) {
        let d = std::mem::replace(&mut self.drag, Drag::None);
        self.guides.clear();
        self.thumb_rev = 0;
        let (cw, ch) = (self.doc.proj.w, self.doc.proj.h);
        match d {
            Drag::Paint(mut st) => {
                st.finish();
                let i = self.doc.proj.active;
                if let Some(l) = self.doc.proj.layers.get_mut(i) {
                    st.apply(l);
                }
                self.doc.rev += 1;
            }
            Drag::Rubber { start, cur } => {
                let (mut x1, mut y1) = cur;
                if mods.shift && self.tool != Tool::Gradient {
                    let s = (x1 - start.0).abs().max((y1 - start.1).abs());
                    x1 = start.0 + s * (x1 - start.0).signum();
                    y1 = start.1 + s * (y1 - start.1).signum();
                }
                let (x0, y0, xa, ya) = (
                    start.0.min(x1),
                    start.1.min(y1),
                    start.0.max(x1),
                    start.1.max(y1),
                );
                let (w, h) = (xa - x0, ya - y0);
                match self.tool {
                    Tool::Marquee | Tool::Ellipse if w >= 2.0 && h >= 2.0 => {
                        let m = if self.tool == Tool::Marquee {
                            fx::mask_rect(cw, ch, x0, y0, w, h, 0.0)
                        } else {
                            fx::mask_ellipse(cw, ch, x0, y0, w, h)
                        };
                        let m = fx::sel_feather(&m, self.feather);
                        let mode = self.mode(mods);
                        self.set_sel(m, mode);
                    }
                    Tool::Crop if w >= 4.0 && h >= 4.0 => {
                        self.crop = Some((
                            x0.max(0.0),
                            y0.max(0.0),
                            xa.min(cw as f32),
                            ya.min(ch as f32),
                        ))
                    }
                    Tool::Shape => self.make_shape(start, (x1, y1), mods.shift),
                    Tool::Gradient => self.apply_gradient(start, cur),
                    _ => {}
                }
            }
            Drag::Lasso(p) if p.len() >= 3 => {
                let m = fx::sel_feather(&fx::mask_poly(cw, ch, &p), self.feather);
                let mode = self.mode(mods);
                self.set_sel(m, mode);
            }
            _ => {}
        }
    }

    fn click(&mut self, mc: (f32, f32), mods: Modifiers) {
        let (cw, ch) = (self.doc.proj.w, self.doc.proj.h);
        let inside = mc.0 >= 0.0 && mc.1 >= 0.0 && mc.0 < cw as f32 && mc.1 < ch as f32;
        match self.tool {
            Tool::Move => {
                if let Some(i) = self.hit_layer(mc) {
                    self.doc.proj.active = i;
                }
            }
            Tool::Marquee | Tool::Ellipse | Tool::Lasso => {
                if self.doc.proj.sel.is_some() {
                    self.doc.checkpoint();
                    self.doc.proj.sel = None;
                }
            }
            Tool::Wand if inside => {
                let m = fx::sel_feather(
                    &fx::wand(
                        &self.render_img,
                        mc.0 as u32,
                        mc.1 as u32,
                        self.tol,
                        self.contiguous,
                    ),
                    self.feather,
                );
                let mode = self.mode(mods);
                self.set_sel(m, mode);
            }
            Tool::Bucket => {
                let (i, sel, c, tol) = (
                    self.doc.proj.active,
                    self.doc.proj.sel.clone(),
                    rgba(self.fg),
                    self.tol,
                );
                if self.doc.proj.layers.get(i).is_some() {
                    self.doc.checkpoint();
                    let l = &mut self.doc.proj.layers[i];
                    let (u, v) = l.to_local(mc.0, mc.1);
                    let (w, h) = l.size();
                    if u >= 0.0 && v >= 0.0 && u < w && v < h {
                        fx::masked(l, sel.as_deref(), |im| {
                            fx::flood(im, u as u32, v as u32, c, tol);
                        });
                    }
                    self.doc.rev += 1;
                }
            }
            Tool::Pipette if inside => {
                let p = self.render_img.get_pixel(mc.0 as u32, mc.1 as u32).0;
                let c = Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]);
                if mods.alt {
                    self.bg = c
                } else {
                    self.fg = c
                }
            }
            Tool::Text => {
                self.text_dlg = Some(TextDlg {
                    x: mc.0,
                    y: mc.1,
                    text: String::new(),
                    size: 64.0,
                })
            }
            Tool::Zoom => {
                self.zoom = (self.zoom * if mods.alt { 0.66 } else { 1.5 }).clamp(0.02, 32.0)
            }
            Tool::Brush | Tool::Eraser => {
                self.begin_drag(mc, mods);
                self.end_drag(mods);
            }
            _ => {}
        }
        self.thumb_rev = 0;
    }

    fn make_shape(&mut self, a: (f32, f32), mut b: (f32, f32), shift: bool) {
        if self.shape == ShapeKind::Line && shift {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let ang =
                (dy.atan2(dx) / (std::f32::consts::PI / 4.0)).round() * std::f32::consts::PI / 4.0;
            let len = dx.hypot(dy);
            b = (a.0 + len * ang.cos(), a.1 + len * ang.sin());
        }
        let (x0, y0, x1, y1) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        let (w, h) = (x1 - x0, y1 - y0);
        if w < 2.0 && h < 2.0 {
            return;
        }
        let m = self.stroke_w + 3.0;
        let mut img = RgbaImage::new((w + 2.0 * m).ceil() as u32, (h + 2.0 * m).ceil() as u32);
        let st = fx::Style {
            fill: self.fill_on.then(|| rgba(self.fg)),
            stroke: self.stroke_on.then(|| (rgba(self.bg), self.stroke_w)),
            erase: false,
        };
        let name = match self.shape {
            ShapeKind::Rect => {
                fx::rect(&mut img, m, m, w, h, self.radius, &st);
                "Rectangle"
            }
            ShapeKind::Ellipse => {
                fx::ellipse(&mut img, m, m, w, h, &st);
                "Ellipse"
            }
            ShapeKind::Line => {
                fx::line(
                    &mut img,
                    (a.0 - x0 + m, a.1 - y0 + m),
                    (b.0 - x0 + m, b.1 - y0 + m),
                    self.stroke_w.max(1.0),
                    rgba(self.fg),
                    false,
                );
                "Line"
            }
        };
        self.doc.checkpoint();
        let n = self.doc.proj.unique_name(name);
        let i = self.doc.proj.add(&n, img, None);
        self.doc.proj.layers[i].x = x0 - m;
        self.doc.proj.layers[i].y = y0 - m;
    }

    /// Пресет, которым реально рисуем: тип наконечника и динамика — из выбранного пресета,
    /// а размер/жёсткость/непрозрачность — из быстрых слайдеров тулбара (они должны их перекрывать).
    fn active_brush_preset(&self) -> fx::BrushPreset {
        let base = self.doc.proj.brush_preset.clone().unwrap_or_default();
        fx::BrushPreset {
            size: self.brush_size,
            hardness: self.hardness / 100.0,
            opacity: self.brush_opacity / 100.0,
            ..base
        }
    }

    fn apply_gradient(&mut self, a: (f32, f32), b: (f32, f32)) {
        let i = self.doc.proj.active;
        if self.doc.proj.layers.get(i).is_none() || (a.0 - b.0).hypot(a.1 - b.1) < 2.0 {
            return;
        }
        let (c1, mut c2) = (rgba(self.fg), rgba(self.bg));
        if self.fade {
            c2 = [c1[0], c1[1], c1[2], 0];
        }
        let (sel, style) = (self.doc.proj.sel.clone(), self.grad_style);
        self.doc.checkpoint();
        let l = &mut self.doc.proj.layers[i];
        let (p0, p1) = (l.to_local(a.0, a.1), l.to_local(b.0, b.1));
        fx::masked(l, sel.as_deref(), |im| {
            fx::gradient_between(im, c1, c2, style, p0, p1)
        });
        self.doc.rev += 1;
    }

    // ---------- холст ----------
    fn canvas(&mut self, ui: &mut egui::Ui) {
        let rect = ui.available_rect_before_wrap();
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let (cw, ch) = (self.doc.proj.w as f32, self.doc.proj.h as f32);
        if self.fit {
            self.zoom = ((rect.width() - 60.0) / cw)
                .min((rect.height() - 60.0) / ch)
                .clamp(0.02, 16.0);
            self.pan = Vec2::ZERO;
            self.fit = false;
        }
        if resp.hovered() {
            let (scroll, pinch, hover) = ui.input(|i| {
                (
                    i.smooth_scroll_delta.y,
                    i.zoom_delta(),
                    i.pointer.hover_pos(),
                )
            });
            let k = pinch * (1.0 + scroll * 0.002).max(0.1);
            if (k - 1.0).abs() > 1e-4 {
                let old = self.zoom;
                self.zoom = (old * k).clamp(0.02, 32.0);
                if let Some(h) = hover {
                    let o = rect.center() + self.pan - Vec2::new(cw, ch) * old / 2.0;
                    let c = (h - o) / old;
                    let n = rect.center() + self.pan - Vec2::new(cw, ch) * self.zoom / 2.0;
                    self.pan += h - (n + c * self.zoom);
                }
            }
        }
        let (space, mods) = ui.input(|i| (i.key_down(Key::Space), i.modifiers));
        let panning = resp.dragged_by(PointerButton::Middle)
            || resp.dragged_by(PointerButton::Secondary)
            || (resp.dragged_by(PointerButton::Primary) && (space || self.tool == Tool::Hand));
        if panning {
            self.pan += resp.drag_delta();
        }
        let (zoom, origin) = (
            self.zoom,
            rect.center() + self.pan - Vec2::new(cw, ch) * self.zoom / 2.0,
        );
        let to_c = move |p: Pos2| ((p.x - origin.x) / zoom, (p.y - origin.y) / zoom);
        let to_s = move |c: (f32, f32)| Pos2::new(origin.x + c.0 * zoom, origin.y + c.1 * zoom);
        let mc = resp.hover_pos().or(resp.interact_pointer_pos()).map(to_c);

        if !panning && !space {
            if resp.drag_started_by(PointerButton::Primary) {
                if let Some(s) = ui.input(|i| i.pointer.press_origin()).map(to_c) {
                    self.begin_drag(s, mods);
                }
            }
            if resp.dragged_by(PointerButton::Primary) {
                if let Some(m) = mc {
                    self.update_drag(ui, m, mods, &to_c);
                }
            }
            if resp.drag_stopped_by(PointerButton::Primary) {
                self.end_drag(mods);
            }
            if resp.clicked_by(PointerButton::Primary) {
                if let Some(m) = mc {
                    self.click(m, mods);
                }
            }
        }

        // композит и оверлей выделения
        if self.tex.is_none() || self.tex_rev != self.doc.rev {
            self.render_img = fx::render(&self.doc.proj, None, None);
            let ci = egui::ColorImage::from_rgba_unmultiplied(
                [
                    self.render_img.width() as usize,
                    self.render_img.height() as usize,
                ],
                self.render_img.as_raw(),
            );
            match &mut self.tex {
                Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                None => {
                    self.tex = Some(ui.ctx().load_texture(
                        "canvas",
                        ci,
                        egui::TextureOptions::LINEAR,
                    ))
                }
            }
            self.tex_rev = self.doc.rev;
        }
        let key = self
            .doc
            .proj
            .sel
            .as_ref()
            .map_or(0, |s| Arc::as_ptr(s) as usize);
        if key != self.sel_key {
            self.sel_key = key;
            self.sel_tex = self.doc.proj.sel.as_deref().map(|m| {
                let (w, h) = m.dimensions();
                let on = |x: i32, y: i32| {
                    x >= 0
                        && y >= 0
                        && x < w as i32
                        && y < h as i32
                        && m.get_pixel(x as u32, y as u32)[0] > 127
                };
                let mut px = vec![Color32::TRANSPARENT; (w * h) as usize];
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        if on(x, y)
                            && !(on(x - 1, y) && on(x + 1, y) && on(x, y - 1) && on(x, y + 1))
                        {
                            px[(y as u32 * w + x as u32) as usize] = if (x + y) / 4 % 2 == 0 {
                                Color32::WHITE
                            } else {
                                Color32::BLACK
                            };
                        }
                    }
                }
                ui.ctx().load_texture(
                    "sel",
                    egui::ColorImage::new([w as usize, h as usize], px),
                    egui::TextureOptions::NEAREST,
                )
            });
        }

        let cr = Rect::from_min_size(origin, Vec2::new(cw, ch) * zoom);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_gray(22));
        let vis = cr.intersect(rect);
        let t = 12.0;
        if vis.width() > 0.0 && vis.height() > 0.0 {
            let (i0, i1) = (
                ((vis.left() - cr.left()) / t).floor() as i32,
                ((vis.right() - cr.left()) / t).ceil() as i32,
            );
            let (j0, j1) = (
                ((vis.top() - cr.top()) / t).floor() as i32,
                ((vis.bottom() - cr.top()) / t).ceil() as i32,
            );
            for j in j0..j1.min(j0 + 4000) {
                for i in i0..i1.min(i0 + 4000) {
                    let r = Rect::from_min_size(
                        Pos2::new(cr.left() + i as f32 * t, cr.top() + j as f32 * t),
                        Vec2::splat(t),
                    )
                    .intersect(vis);
                    if r.width() > 0.0 && r.height() > 0.0 {
                        painter.rect_filled(
                            r,
                            0.0,
                            Color32::from_gray(if (i + j).rem_euclid(2) == 0 { 64 } else { 84 }),
                        );
                    }
                }
            }
        }
        let full = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        if let Some(tex) = &self.tex {
            painter.image(tex.id(), cr, full, Color32::WHITE);
        }
        if self.grid {
            let step = (50.0 * zoom).max(8.0);
            let mut gx = cr.left();
            while gx <= cr.right() && step > 1.0 {
                painter.line_segment(
                    [Pos2::new(gx, vis.top()), Pos2::new(gx, vis.bottom())],
                    Stroke::new(1.0, Color32::from_white_alpha(22)),
                );
                gx += step;
            }
            let mut gy = cr.top();
            while gy <= cr.bottom() && step > 1.0 {
                painter.line_segment(
                    [Pos2::new(vis.left(), gy), Pos2::new(vis.right(), gy)],
                    Stroke::new(1.0, Color32::from_white_alpha(22)),
                );
                gy += step;
            }
        }
        painter.rect_stroke(
            cr,
            0.0,
            Stroke::new(1.0, Color32::from_gray(100)),
            egui::StrokeKind::Outside,
        );
        if let Some(t) = &self.sel_tex {
            painter.image(t.id(), cr, full, Color32::WHITE);
        }

        // рамка трансформации и ручки
        if let Some(l) = self.active().filter(|l| l.visible) {
            let (c, e, r) = self.handle_pts(l);
            let st = Stroke::new(1.0, ACCENT);
            painter.add(egui::Shape::closed_line(
                c.iter().map(|p| to_s(*p)).collect(),
                st,
            ));
            if self.tool == Tool::Move {
                painter.line_segment([to_s(e[0]), to_s(r)], st);
                painter.circle_filled(to_s(r), 5.0, ACCENT);
                for p in c.iter().chain(e.iter()) {
                    let q = to_s(*p);
                    painter.rect_filled(
                        Rect::from_center_size(q, Vec2::splat(8.0)),
                        0.0,
                        Color32::WHITE,
                    );
                    painter.rect_stroke(
                        Rect::from_center_size(q, Vec2::splat(8.0)),
                        0.0,
                        Stroke::new(1.0, Color32::BLACK),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
        // умные направляющие
        for (vert, pos) in &self.guides {
            let g = Stroke::new(1.0, Color32::from_rgb(255, 60, 200));
            if *vert {
                painter.line_segment([to_s((*pos, 0.0)), to_s((*pos, ch))], g);
            } else {
                painter.line_segment([to_s((0.0, *pos)), to_s((cw, *pos))], g);
            }
        }
        // предпросмотр тяни-и-рисуй
        let dash = Stroke::new(1.0, Color32::WHITE);
        match &self.drag {
            Drag::Rubber { start, cur } => {
                let (a, b) = (to_s(*start), to_s(*cur));
                let rr = Rect::from_two_pos(a, b);
                match self.tool {
                    Tool::Ellipse => {
                        painter.add(egui::Shape::closed_line(
                            (0..48)
                                .map(|i| {
                                    let t = i as f32 / 48.0 * std::f32::consts::TAU;
                                    rr.center()
                                        + Vec2::new(
                                            t.cos() * rr.width() / 2.0,
                                            t.sin() * rr.height() / 2.0,
                                        )
                                })
                                .collect(),
                            dash,
                        ));
                    }
                    Tool::Gradient => {
                        painter.line_segment([a, b], Stroke::new(2.0, ACCENT));
                        painter.circle_filled(a, 4.0, Color32::WHITE);
                        painter.circle_filled(b, 4.0, Color32::BLACK);
                    }
                    Tool::Shape if self.shape == ShapeKind::Line => {
                        painter.line_segment(
                            [a, b],
                            Stroke::new((self.stroke_w * zoom).max(1.0), self.fg),
                        );
                    }
                    Tool::Shape if self.shape == ShapeKind::Ellipse => {
                        painter.add(egui::Shape::closed_line(
                            (0..48)
                                .map(|i| {
                                    let t = i as f32 / 48.0 * std::f32::consts::TAU;
                                    rr.center()
                                        + Vec2::new(
                                            t.cos() * rr.width() / 2.0,
                                            t.sin() * rr.height() / 2.0,
                                        )
                                })
                                .collect(),
                            Stroke::new(1.0, self.fg),
                        ));
                    }
                    _ => {
                        painter.rect_stroke(rr, 0.0, dash, egui::StrokeKind::Middle);
                    }
                }
            }
            Drag::Lasso(p) => {
                painter.add(egui::Shape::line(
                    p.iter().map(|q| to_s(*q)).collect(),
                    dash,
                ));
            }
            _ => {}
        }
        if let Some((x0, y0, x1, y1)) = self.crop {
            let (a, b) = (to_s((x0, y0)), to_s((x1, y1)));
            let dim = Color32::from_black_alpha(150);
            painter.rect_filled(
                Rect::from_min_max(cr.min, Pos2::new(cr.max.x, a.y)),
                0.0,
                dim,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(cr.min.x, b.y), cr.max),
                0.0,
                dim,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(cr.min.x, a.y), Pos2::new(a.x, b.y)),
                0.0,
                dim,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(b.x, a.y), Pos2::new(cr.max.x, b.y)),
                0.0,
                dim,
            );
            painter.rect_stroke(
                Rect::from_min_max(a, b),
                0.0,
                Stroke::new(1.5, ACCENT),
                egui::StrokeKind::Middle,
            );
        }
        if let Some(h) = resp.hover_pos() {
            if let Some(m) = mc {
                self.status = format!("x {:.0}  y {:.0}", m.0, m.1);
            }
            if matches!(self.tool, Tool::Brush | Tool::Eraser) {
                painter.circle_stroke(
                    h,
                    (self.brush_size * zoom / 2.0).max(2.0),
                    Stroke::new(1.0, Color32::BLACK),
                );
                painter.circle_stroke(
                    h,
                    (self.brush_size * zoom / 2.0).max(2.0) + 1.0,
                    Stroke::new(1.0, Color32::WHITE),
                );
            }
            if self.tool == Tool::Move {
                if let Some(m) = mc {
                    ui.ctx().set_cursor_icon(match self.hit_handle(m) {
                        Some(Handle::Rotate) => egui::CursorIcon::Alias,
                        Some(_) => egui::CursorIcon::ResizeNwSe,
                        None => egui::CursorIcon::Default,
                    });
                }
            } else if self.tool == Tool::Hand {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
    }

    // ---------- панели ----------
    fn options_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let sel_opts = |s: &mut Self, ui: &mut egui::Ui| {
                egui::ComboBox::from_id_salt("selmode").selected_text(MODES[s.sel_mode].0).width(100.0).show_ui(ui, |ui| {
                    for (i, m) in MODES.iter().enumerate() { ui.selectable_value(&mut s.sel_mode, i, m.0); }
                });
            };
            match self.tool {
                Tool::Move => {
                    ui.checkbox(&mut self.autoselect, "Автовыбор слоя");
                    ui.checkbox(&mut self.snap, "Привязка (Alt — выкл.)");
                    ui.label("Ручки: угол — масштаб (Ctrl — свободно), кружок — поворот (Shift — шаг 15°)");
                }
                Tool::Marquee | Tool::Ellipse | Tool::Lasso => {
                    sel_opts(self, ui);
                    ui.label("Растушёвка");
                    ui.add(egui::DragValue::new(&mut self.feather).range(0.0..=100.0).suffix(" px"));
                    ui.label("Shift — квадрат, Ctrl — добавить, Alt — вычесть");
                }
                Tool::Wand => {
                    sel_opts(self, ui);
                    ui.label("Допуск");
                    ui.add(egui::Slider::new(&mut self.tol, 0.0..=100.0));
                    ui.checkbox(&mut self.contiguous, "Смежные");
                    ui.label("Растушёвка");
                    ui.add(egui::DragValue::new(&mut self.feather).range(0.0..=100.0).suffix(" px"));
                }
                Tool::Crop => {
                    ui.label("Выделите область на холсте.");
                    if ui.add_enabled(self.crop.is_some(), egui::Button::new("Применить (Enter)")).clicked() { self.apply_crop(); }
                    if ui.add_enabled(self.crop.is_some(), egui::Button::new("Отмена (Esc)")).clicked() { self.crop = None; }
                }
                Tool::Brush | Tool::Eraser => {
                    // Пресеты кистей
                    egui::ComboBox::from_id_salt("brush_preset")
                        .selected_text(self.brush_presets.get(self.brush_preset_idx).map(|p| p.name.as_str()).unwrap_or("Кастом"))
                        .width(140.0)
                        .show_ui(ui, |ui| {
                            let mut last_group = "";
                            for (i, p) in self.brush_presets.iter().enumerate() {
                                if p.group != last_group {
                                    ui.label(egui::RichText::new(&p.group).weak().small());
                                    last_group = &p.group;
                                }
                                if ui.selectable_value(&mut self.brush_preset_idx, i, &p.name).clicked() {
                                    if let Some(preset) = self.brush_presets.get(i) {
                                        self.brush_size = preset.size;
                                        self.hardness = preset.hardness * 100.0;
                                        self.brush_opacity = preset.opacity * 100.0;
                                        // Синхронизируем с проектом
                                        self.doc.proj.brush_preset = Some(preset.clone());
                                    }
                                }
                            }
                        });
                    if ui.small_button(ph::GEAR).on_hover_text("Настройки кисти").clicked() {
                        if !self.show_brush_panel {
                            self.brush_edit = self.active_brush_preset();
                            self.brush_edit_before = (self.brush_edit.clone(), self.brush_preset_idx);
                        }
                        self.show_brush_panel = !self.show_brush_panel;
                    }
                    ui.separator();
                    ui.label("Размер");
                    let mut quick_changed = ui.add(egui::Slider::new(&mut self.brush_size, 1.0..=400.0).logarithmic(true).suffix(" px")).changed();
                    ui.label("Жёсткость");
                    quick_changed |= ui.add(egui::Slider::new(&mut self.hardness, 0.0..=100.0).suffix("%")).changed();
                    ui.label("Непрозр.");
                    quick_changed |= ui.add(egui::Slider::new(&mut self.brush_opacity, 1.0..=100.0).suffix("%")).changed();
                    if quick_changed {
                        // Быстрые слайдеры перекрывают размер/жёсткость/непрозрачность выбранного
                        // пресета (см. active_brush_preset) — отмечаем выбор как "Кастом".
                        self.brush_preset_idx = CUSTOM_PRESET;
                    }
                }
                Tool::Bucket => {
                    ui.label("Допуск");
                    ui.add(egui::Slider::new(&mut self.tol, 0.0..=100.0));
                }
                Tool::Gradient => {
                    ui.label("Стиль");
                    egui::ComboBox::from_id_salt("grad_style")
                        .selected_text(match self.grad_style {
                            fx::GradientStyle::Linear => "Линейный",
                            fx::GradientStyle::Radial => "Радиальный",
                            fx::GradientStyle::Reflected => "Зеркальный",
                            fx::GradientStyle::Angle => "Угловой",
                            fx::GradientStyle::Diamond => "Ромбовидный",
                        })
                        .width(120.0)
                        .show_ui(ui, |ui| {
                            for (s, n) in [
                                (fx::GradientStyle::Linear, "Линейный"),
                                (fx::GradientStyle::Radial, "Радиальный"),
                                (fx::GradientStyle::Reflected, "Зеркальный"),
                                (fx::GradientStyle::Angle, "Угловой"),
                                (fx::GradientStyle::Diamond, "Ромбовидный"),
                            ] {
                                ui.selectable_value(&mut self.grad_style, s, n);
                            }
                        });
                    if ui
                        .small_button("⟳")
                        .on_hover_text(format!("Следующий стиль ({})", self.grad_style.next().name()))
                        .clicked()
                    {
                        self.grad_style = self.grad_style.next();
                    }
                    ui.checkbox(&mut self.fade, "Основной → прозрачный");
                    ui.label("Тяните линию от начала к концу.");
                }
                Tool::Shape => {
                    for (k, n) in [(ShapeKind::Rect, "Прямоугольник"), (ShapeKind::Ellipse, "Эллипс"), (ShapeKind::Line, "Линия")] {
                        ui.selectable_value(&mut self.shape, k, n);
                    }
                    ui.checkbox(&mut self.fill_on, "Заливка");
                    ui.checkbox(&mut self.stroke_on, "Обводка (цвет фона)");
                    ui.label("Толщина");
                    ui.add(egui::DragValue::new(&mut self.stroke_w).range(1.0..=100.0));
                    if self.shape == ShapeKind::Rect {
                        ui.label("Скругление");
                        ui.add(egui::DragValue::new(&mut self.radius).range(0.0..=1000.0));
                    }
                }
                Tool::Text => { ui.label("Щёлкните на холсте, чтобы добавить текст. Существующий текст редактируется в панели слоя."); }
                Tool::Pipette => { ui.label("Клик — основной цвет, Alt+клик — цвет фона."); }
                Tool::Hand | Tool::Zoom => {
                    if ui.button("Вписать").clicked() { self.fit = true; }
                    if ui.button("100%").clicked() { self.zoom = 1.0; self.pan = Vec2::ZERO; }
                }
            }
        });
    }

    fn apply_crop(&mut self) {
        if let Some((x0, y0, x1, y1)) = self.crop.take() {
            self.cmd(&format!(
                "canvas-crop {} {} {} {}",
                x0.round(),
                y0.round(),
                (x1 - x0).round(),
                (y1 - y0).round()
            ));
            self.fit = true;
        }
    }

    fn tools_panel(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        egui::Grid::new("tools").spacing([4.0, 4.0]).show(ui, |ui| {
            for (n, (t, ic, tip, _)) in TOOLS.iter().enumerate() {
                if icons::button(ui, *ic, self.tool == *t, tip).clicked() {
                    self.tool = *t;
                }
                if n % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(6.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.color_edit_button_srgba(&mut self.fg)
                .on_hover_text("Основной цвет");
            ui.color_edit_button_srgba(&mut self.bg)
                .on_hover_text("Цвет фона");
        });
        ui.horizontal(|ui| {
            if icons::button(ui, Ic::Swap, false, "Поменять цвета (X)").clicked() {
                std::mem::swap(&mut self.fg, &mut self.bg);
            }
            if ui
                .small_button("Ч/Б")
                .on_hover_text("Чёрный и белый (D)")
                .clicked()
            {
                (self.fg, self.bg) = (Color32::BLACK, Color32::WHITE);
            }
        });
        ui.separator();
        egui::Grid::new("sw").spacing([3.0, 3.0]).show(ui, |ui| {
            for (i, c) in SWATCHES.iter().enumerate() {
                let col = Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, *c as u8);
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::click());
                ui.painter().rect_filled(r, 0.0, col);
                ui.painter().rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.0, Color32::from_gray(80)),
                    egui::StrokeKind::Inside,
                );
                if resp.clicked() {
                    self.fg = col;
                }
                if resp.secondary_clicked() {
                    self.bg = col;
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
    }

    fn refresh_thumbs(&mut self, ctx: &egui::Context) {
        if self.thumb_rev == self.doc.rev || !matches!(self.drag, Drag::None) {
            return;
        }
        self.thumb_rev = self.doc.rev;
        self.thumbs.clear();
        for l in &self.doc.proj.layers {
            let (w, h) = l.img.dimensions();
            let k = (40.0 / w as f32).min(30.0 / h as f32).min(1.0);
            let (tw, th) = (
                ((w as f32 * k) as u32).max(1),
                ((h as f32 * k) as u32).max(1),
            );
            let t = image::imageops::thumbnail(&*l.img, tw, th);
            let ci =
                egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], t.as_raw());
            self.thumbs.insert(
                l.id,
                ctx.load_texture(format!("th{}", l.id), ci, egui::TextureOptions::LINEAR),
            );
        }
    }

    fn layers(&mut self, ui: &mut egui::Ui) {
        self.refresh_thumbs(&ui.ctx().clone());
        let before = self.doc.proj.clone();
        let mut changed: Vec<egui::Response> = vec![];
        let ai = self.doc.proj.active;
        if let Some(l) = self.doc.proj.layers.get_mut(ai) {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("blend")
                    .selected_text(l.blend.name())
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for (n, b) in BLENDS {
                            if ui.selectable_value(&mut l.blend, b, n).changed() {
                                changed.push(ui.label(""));
                                changed.last_mut().unwrap().mark_changed();
                            }
                        }
                    });
                changed.push(
                    ui.add(
                        egui::Slider::new(&mut l.opacity, 0.0..=1.0)
                            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                            .custom_parser(|s| {
                                s.trim_end_matches('%')
                                    .parse::<f64>()
                                    .ok()
                                    .map(|v| v / 100.0)
                            }),
                    ),
                );
            });
        }
        ui.horizontal(|ui| {
            for (ic, tip, cmd) in [
                (Ic::New, "Новый слой", "layer-new"),
                (Ic::Dup, "Дубликат (Ctrl+J)", "layer-dup"),
                (Ic::Del, "Удалить слой", "layer-del"),
                (Ic::Up, "Выше", "layer-move up"),
                (Ic::Down, "Ниже", "layer-move down"),
                (Ic::Merge, "Слить с нижним", "layer-merge"),
            ] {
                if icons::button_sized(ui, ic, false, tip, 24.0).clicked() {
                    self.cmd(cmd);
                }
            }
        });
        let mut pick = None;
        egui::ScrollArea::vertical()
            .id_salt("layers")
            .max_height(ui.available_height() * 0.45)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for i in (0..self.doc.proj.layers.len()).rev() {
                    let active = i == self.doc.proj.active;
                    let l = &mut self.doc.proj.layers[i];
                    let (row, resp) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
                    let p = ui.painter();
                    if active {
                        p.rect_filled(row, 0.0, Color32::from_rgb(70, 50, 16));
                    } else if resp.hovered() {
                        p.rect_filled(row, 0.0, Color32::from_gray(40));
                    }
                    let eye = Rect::from_center_size(
                        row.left_center() + Vec2::new(12.0, 0.0),
                        Vec2::splat(14.0),
                    );
                    p.rect_stroke(
                        eye,
                        0.0,
                        Stroke::new(1.0, Color32::from_gray(120)),
                        egui::StrokeKind::Inside,
                    );
                    if l.visible {
                        p.rect_filled(eye.shrink(3.0), 0.0, ACCENT);
                    }
                    let th = Rect::from_min_size(
                        row.left_top() + Vec2::new(28.0, 2.0),
                        Vec2::new(40.0, 30.0),
                    );
                    p.rect_filled(th, 0.0, Color32::from_gray(66));
                    if let Some(t) = self.thumbs.get(&l.id) {
                        let s = t.resolution_vec2();
                        p.image(
                            t.id(),
                            Rect::from_center_size(th.center(), s),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    let tc = if l.visible {
                        Color32::from_gray(215)
                    } else {
                        Color32::from_gray(110)
                    };
                    p.text(
                        row.left_center() + Vec2::new(74.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        if l.text.is_some() {
                            format!("T  {}", l.name)
                        } else {
                            l.name.clone()
                        },
                        egui::FontId::proportional(13.0),
                        tc,
                    );
                    if resp.clicked() {
                        let on_eye = resp
                            .interact_pointer_pos()
                            .is_some_and(|q| q.x < row.left() + 24.0);
                        if on_eye {
                            l.visible = !l.visible;
                            changed.push(resp.clone());
                            changed.last_mut().unwrap().mark_changed();
                        } else {
                            pick = Some(i);
                        }
                    }
                }
            });
        if let Some(i) = pick {
            self.doc.proj.active = i;
        }
        ui.separator();
        let i = self.doc.proj.active;
        let mut align = None;
        if let Some(l) = self.doc.proj.layers.get_mut(i) {
            changed.push(ui.text_edit_singleline(&mut l.name));
            egui::Grid::new("props").num_columns(2).show(ui, |ui| {
                ui.label("x, y");
                ui.horizontal(|ui| {
                    changed.push(ui.add(egui::DragValue::new(&mut l.x).speed(1.0)));
                    changed.push(ui.add(egui::DragValue::new(&mut l.y).speed(1.0)));
                });
                ui.end_row();
                ui.label("масштаб");
                ui.horizontal(|ui| {
                    changed.push(
                        ui.add(
                            egui::DragValue::new(&mut l.sx)
                                .speed(0.01)
                                .range(-50.0..=50.0),
                        ),
                    );
                    changed.push(
                        ui.add(
                            egui::DragValue::new(&mut l.sy)
                                .speed(0.01)
                                .range(-50.0..=50.0),
                        ),
                    );
                });
                ui.end_row();
                ui.label("поворот");
                changed.push(ui.add(egui::DragValue::new(&mut l.rot).speed(0.5).suffix("°")));
                ui.end_row();
            });
            changed.push(ui.checkbox(&mut l.clip, "Обтравочная маска"));
            ui.horizontal(|ui| {
                for (ic, tip, c) in [
                    (Ic::AlignL, "По левому краю", "move x=left"),
                    (Ic::AlignCx, "По центру (гор.)", "move x=center"),
                    (Ic::AlignR, "По правому краю", "move x=right"),
                    (Ic::AlignT, "По верху", "move y=top"),
                    (Ic::AlignCy, "По центру (верт.)", "move y=center"),
                    (Ic::AlignB, "По низу", "move y=bottom"),
                ] {
                    if icons::button_sized(ui, ic, false, tip, 24.0).clicked() {
                        align = Some(c);
                    }
                }
            });
        }
        // текстовый слой: редактирование текста
        let mut text_resp = None;
        if let Some(l) = self.doc.proj.layers.get_mut(i) {
            if let Some(t) = l.text.as_mut() {
                ui.separator();
                let old = t.clone();
                let r = ui.add(
                    egui::TextEdit::multiline(&mut t.text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    ui.label("размер");
                    ui.add(egui::DragValue::new(&mut t.size).range(4.0..=1500.0));
                    let mut c = Color32::from_rgba_unmultiplied(
                        t.color[0], t.color[1], t.color[2], t.color[3],
                    );
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        t.color = c.to_srgba_unmultiplied();
                    }
                    for (a, ic) in [(0.0, Ic::AlignL), (0.5, Ic::AlignCx), (1.0, Ic::AlignR)] {
                        if icons::button_sized(ui, ic, t.align == a, "Выравнивание текста", 22.0)
                            .clicked()
                        {
                            t.align = a;
                        }
                    }
                });
                if *t != old {
                    if let Ok(img) = fx::text_layer_image(t) {
                        l.img = Arc::new(img);
                    }
                    text_resp = Some((r.gained_focus() || r.has_focus(), r.clone()));
                }
            }
        }
        if let Some((_, r)) = text_resp {
            if r.gained_focus() || !r.has_focus() {
                self.doc.push_undo(before.clone());
            }
            self.doc.rev += 1;
        }
        if let Some(c) = align {
            self.cmd(c);
        }
        let blend_changed = self
            .doc
            .proj
            .layers
            .get(i)
            .zip(before.layers.get(i))
            .is_some_and(|(a, b)| a.blend != b.blend);
        for r in &changed {
            self.commit(r, &before);
        }
        if blend_changed && !changed.iter().any(|r| r.changed()) {
            self.doc.push_undo(before);
            self.doc.rev += 1;
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        // панель настроек кисти
        if self.show_brush_panel {
            let mut keep = true;
            let mut changed = false;
            let mut picked = false;
            let mut cancel = false;
            let preset = &mut self.brush_edit;
            egui::Window::new("Настройки кисти")
                .collapsible(false)
                .resizable(true)
                .default_size([380.0, 500.0])
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Пресет:");
                        let title = if self.brush_preset_idx == CUSTOM_PRESET {
                            "Кастом"
                        } else {
                            &preset.name
                        };
                        egui::ComboBox::from_id_salt("brush_preset_dialog")
                            .selected_text(title)
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                let mut last_group = "";
                                for (i, p) in self.brush_presets.iter().enumerate() {
                                    if p.group != last_group {
                                        ui.label(egui::RichText::new(&p.group).weak().small());
                                        last_group = &p.group;
                                    }
                                    if ui
                                        .selectable_value(&mut self.brush_preset_idx, i, &p.name)
                                        .clicked()
                                    {
                                        *preset = p.clone();
                                        picked = true;
                                    }
                                }
                            });
                        if ui.small_button("Сохранить как...").clicked() {
                            // TODO: диалог сохранения пресета
                        }
                    });
                    ui.separator();

                    egui::Grid::new("brush_basic")
                        .num_columns(2)
                        .spacing([8.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Тип наконечника:");
                            ui.horizontal(|ui| {
                                for (tip, name) in [
                                    (fx::BrushTip::Round, "Круг"),
                                    (fx::BrushTip::Square, "Квадрат"),
                                    (fx::BrushTip::Calligraphy, "Каллиграфия"),
                                    (fx::BrushTip::Scatter, "Разброс"),
                                    (fx::BrushTip::Texture, "Текстура"),
                                ] {
                                    changed |= ui.radio_value(&mut preset.tip, tip, name).changed();
                                }
                            });
                            ui.end_row();

                            ui.label("Размер:");
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut preset.size, 1.0..=500.0)
                                        .logarithmic(true)
                                        .suffix(" px"),
                                )
                                .changed();
                            ui.end_row();

                            ui.label("Жёсткость:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.hardness, 0.0..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Непрозрачность:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.opacity, 0.0..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Расстояние (spacing):");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.spacing, 0.01..=1.0))
                                .changed();
                            ui.end_row();

                            if matches!(preset.tip, fx::BrushTip::Calligraphy | fx::BrushTip::Square) {
                                ui.label("По направлению движения:");
                                changed |= ui
                                    .checkbox(&mut preset.dynamics.follow_direction, "")
                                    .changed();
                                ui.end_row();
                            }
                            if preset.tip == fx::BrushTip::Calligraphy {
                                ui.label("Угол каллиграфии:");
                                changed |= ui
                                    .add(
                                        egui::Slider::new(
                                            &mut preset.calligraphy_angle,
                                            -180.0..=180.0,
                                        )
                                        .suffix("°"),
                                    )
                                    .changed();
                                ui.end_row();
                                ui.label("Округлость:");
                                changed |= ui
                                    .add(egui::Slider::new(
                                        &mut preset.calligraphy_roundness,
                                        0.01..=1.0,
                                    ))
                                    .changed();
                                ui.end_row();
                            }

                            if preset.tip == fx::BrushTip::Texture {
                                ui.label("Текстура (процедурное зерно, имя):");
                                changed |= ui
                                    .text_edit_singleline(preset.texture.get_or_insert(String::new()))
                                    .changed();
                                ui.end_row();
                            }
                        });

                    ui.separator();
                    ui.label("Динамика (jitter):");
                    egui::Grid::new("brush_dynamics")
                        .num_columns(2)
                        .spacing([8.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Разброс размера:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.size_jitter, 0.0..=1.0))
                                .changed();
                            ui.end_row();
                            ui.label("Мин. размер:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.min_size, 0.01..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Разброс непрозрачности:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.opacity_jitter, 0.0..=1.0))
                                .changed();
                            ui.end_row();
                            ui.label("Мин. непрозрачность:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.min_opacity, 0.01..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Разброс угла:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.angle_jitter, 0.0..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Разброс округлости:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.roundness_jitter, 0.0..=1.0))
                                .changed();
                            ui.end_row();
                            ui.label("Мин. округлость:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.min_roundness, 0.01..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Разброс позиции (scatter):");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.scatter, 0.0..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Разброс цвета:");
                            changed |= ui
                                .add(egui::Slider::new(&mut preset.dynamics.color_jitter, 0.0..=1.0))
                                .changed();
                            ui.end_row();

                            ui.label("Airbrush (накопление):");
                            changed |= ui.checkbox(&mut preset.dynamics.airbrush, "").changed();
                            ui.end_row();
                        });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Применить").clicked() {
                            keep = false;
                        }
                        if ui.button("Отмена").clicked() {
                            keep = false;
                            changed = false;
                            picked = false;
                            cancel = true;
                        }
                    });
                });
            if cancel {
                let (before, idx) = self.brush_edit_before.clone();
                self.brush_edit = before.clone();
                self.brush_preset_idx = idx;
                self.doc.proj.brush_preset = Some(before.clone());
                self.brush_size = before.size;
                self.hardness = before.hardness * 100.0;
                self.brush_opacity = before.opacity * 100.0;
            } else {
                if changed && !picked {
                    // Правки слайдеров применяются сразу (не только по кнопке), иначе они визуально
                    // откатываются на следующий кадр; как только что-то поправили руками — "Кастом".
                    self.brush_preset_idx = CUSTOM_PRESET;
                    self.brush_edit.name = "Кастом".into();
                }
                if changed || picked {
                    self.doc.proj.brush_preset = Some(self.brush_edit.clone());
                    self.brush_size = self.brush_edit.size;
                    self.hardness = self.brush_edit.hardness * 100.0;
                    self.brush_opacity = self.brush_edit.opacity * 100.0;
                }
            }
            if !keep {
                self.show_brush_panel = false;
            }
        }
        // текст
        if let Some(mut d) = self.text_dlg.take() {
            let mut keep = true;
            egui::Window::new("Текст")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut d.text)
                            .desired_rows(4)
                            .desired_width(300.0)
                            .hint_text("Введите текст"),
                    );
                    ui.horizontal(|ui| {
                        ui.label("Размер");
                        ui.add(egui::DragValue::new(&mut d.size).range(4.0..=1500.0));
                        ui.label("Цвет — основной");
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Создать").clicked() && !d.text.trim().is_empty() {
                            let c = format!(
                                "text \"{}\" x={} y={} size={} color={}",
                                esc(&d.text),
                                d.x.round(),
                                d.y.round(),
                                d.size,
                                hex(self.fg)
                            );
                            self.cmd(&c);
                            keep = false;
                        }
                        if ui.button("Отмена").clicked() {
                            keep = false;
                        }
                    });
                });
            if keep {
                self.text_dlg = Some(d);
            }
        }
        // новый холст
        if let Some(mut d) = self.new_dlg.take() {
            let mut keep = true;
            egui::Window::new("Новый холст")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut d.w).range(1..=16000));
                        ui.label("×");
                        ui.add(egui::DragValue::new(&mut d.h).range(1..=16000));
                        ui.label("px");
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (n, w, h) in [
                            ("HD 1920×1080", 1920, 1080),
                            ("Квадрат 1080", 1080, 1080),
                            ("История 1080×1920", 1080, 1920),
                            ("4K", 3840, 2160),
                            ("A4 300dpi", 2480, 3508),
                        ] {
                            if ui.button(n).clicked() {
                                d.w = w;
                                d.h = h;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Фон");
                        for (i, n) in ["Белый", "Чёрный", "Прозрачный", "Основной цвет"]
                            .iter()
                            .enumerate()
                        {
                            ui.selectable_value(&mut d.bg, i, *n);
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Создать").clicked() {
                            let bg = match d.bg {
                                0 => " bg=white".to_string(),
                                1 => " bg=black".into(),
                                2 => String::new(),
                                _ => format!(" bg={}", hex(self.fg)),
                            };
                            self.cmd(&format!("new {} {}{}", d.w, d.h, bg));
                            self.fit = true;
                            keep = false;
                        }
                        if ui.button("Отмена").clicked() {
                            keep = false;
                        }
                    });
                });
            if keep {
                self.new_dlg = Some(d);
            }
        }
        // коррекции с живым предпросмотром
        if let Some(mut a) = self.adj.take() {
            let (mut ok, mut cancel, mut changed) = (false, false, false);
            egui::Window::new(a.title)
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    for (c, v) in a.ctl.iter().zip(a.vals.iter_mut()) {
                        ui.label(c.1);
                        changed |= ui.add(egui::Slider::new(v, c.2..=c.3)).changed();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Применить").clicked() {
                            ok = true;
                        }
                        if ui.button("Отмена").clicked() {
                            cancel = true;
                        }
                        if ui.button("Сброс").clicked() {
                            for (c, v) in a.ctl.iter().zip(a.vals.iter_mut()) {
                                *v = c.4;
                            }
                            changed = true;
                        }
                    });
                });
            let first = !changed
                && !ok
                && !cancel
                && a.base.layers.len() == self.doc.proj.layers.len()
                && false;
            let _ = first;
            self.adj = Some(a);
            if changed {
                self.adj_preview();
            }
            if ok || cancel {
                let a = self.adj.take().unwrap();
                if ok {
                    self.doc.push_undo(a.base);
                } else {
                    self.doc.proj = a.base;
                    self.doc.redo = a.redo;
                }
                self.doc.rev += 1;
                self.thumb_rev = 0;
            }
        }
    }

    fn shortcuts(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let free = !ctx.egui_wants_keyboard_input();
        let (undo, redo, desel, all, inv, dup, del, enter, esc_k) = ui.input_mut(|i| {
            let redo = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y);
            let inv = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::I);
            (
                i.consume_key(Modifiers::COMMAND, Key::Z),
                redo,
                i.consume_key(Modifiers::COMMAND, Key::D),
                i.consume_key(Modifiers::COMMAND, Key::A),
                inv,
                i.consume_key(Modifiers::COMMAND, Key::J),
                free && i.consume_key(Modifiers::NONE, Key::Delete),
                free && i.consume_key(Modifiers::NONE, Key::Enter),
                free && i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if undo {
            self.doc.undo();
        }
        if redo {
            self.doc.redo();
        }
        if desel {
            self.cmd("sel-none");
        }
        if all {
            self.cmd("sel-all");
        }
        if inv {
            self.cmd("sel-invert");
        }
        if dup {
            self.cmd("layer-dup");
        }
        if del && self.doc.proj.sel.is_some() {
            self.cmd("delete");
        }
        if enter && self.crop.is_some() {
            self.apply_crop();
        }
        if esc_k {
            self.crop = None;
        }
        if !ctx.egui_wants_keyboard_input() {
            let pressed = ui.input(|i| {
                if i.modifiers.any() {
                    vec![]
                } else {
                    TOOLS
                        .iter()
                        .filter(|t| i.key_pressed(t.3))
                        .map(|t| t.0)
                        .collect::<Vec<_>>()
                }
            });
            if let Some(t) = pressed.first() {
                self.tool = *t;
            }
            ui.input(|i| {
                if i.modifiers.any() {
                    return;
                }
                if i.key_pressed(Key::X) {
                    std::mem::swap(&mut self.fg, &mut self.bg);
                }
                if i.key_pressed(Key::D) {
                    (self.fg, self.bg) = (Color32::BLACK, Color32::WHITE);
                }
                if i.key_pressed(Key::OpenBracket) {
                    self.brush_size = (self.brush_size * 0.8).max(1.0);
                }
                if i.key_pressed(Key::CloseBracket) {
                    self.brush_size = (self.brush_size * 1.25).min(400.0);
                }
            });
        }
    }

    fn cli_window(&mut self, ctx: &egui::Context) {
        let mut run = None;
        let mut open = true;
        let (text, log, keep, clear_ok) = (
            &mut self.cli_text,
            &self.cli_log,
            &mut self.keep_going,
            &mut self.clear_ok,
        );
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("lobotoshop_cli"),
            egui::ViewportBuilder::default().with_title("Lobotoshop — CLI").with_inner_size([580.0, 680.0]),
            |ui, _| {
                if ui.ctx().input(|i| i.viewport().close_requested()) { open = false; }
                egui::CentralPanel::default().show(ui, |ui| {
                    let ctrl_enter = ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Выполнить (Ctrl+Enter)").clicked() || ctrl_enter { run = Some(text.clone()); }
                        if ui.button("Очистить").clicked() { text.clear(); }
                        ui.checkbox(keep, "продолжать при ошибках");
                        ui.checkbox(clear_ok, "очищать после успеха");
                        if ui.button("Копировать промпт для нейросети").clicked() { ui.ctx().copy_text(PROMPT.into()); }
                    });
                    let h = ui.available_height();
                    egui::ScrollArea::vertical().id_salt("cli_in").max_height(h * 0.58).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(text).code_editor().desired_width(f32::INFINITY).desired_rows(18).hint_text("# вставьте сюда пачку команд от нейросети\nnew 1920 1080 bg=white\ntext \"Привет\" at=center size=120 color=black"));
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().id_salt("cli_out").auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
                        for (err, l) in log {
                            let c = if *err { Color32::from_rgb(240, 110, 100) } else { Color32::from_gray(160) };
                            ui.label(egui::RichText::new(l).monospace().color(c));
                        }
                    });
                });
            },
        );
        self.cli_open = open;
        if let Some(src) = run {
            self.run(&src);
            if self.clear_ok && !self.cli_log.iter().any(|l| l.0) {
                self.cli_text.clear();
            }
        }
    }
}

const PROMPT: &str = "Ты помогаешь управлять растровым редактором Lobotoshop. Прочитай файл COMMANDS.md в репозитории (ссылка ниже) и напиши пачку команд для моей задачи. Отвечай одним блоком кода без пояснений.\nРепозиторий: <ВСТАВЬТЕ ССЫЛКУ>\nЗадача: ";

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // самотест: LOBO_SMOKE=N — отрисовать N кадров, сообщить и выйти
        if let Some(n) = std::env::var("LOBO_SMOKE")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
        {
            self.frames += 1;
            if self.frames >= n {
                eprintln!("smoke ok: {} frames", self.frames);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
        self.shortcuts(ui);
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            let p = f.path().to_string_lossy().replace('"', "");
            let cmd = if p.ends_with(".json") {
                format!("load \"{p}\"")
            } else {
                format!("open \"{p}\" fit=contain")
            };
            self.run(&cmd);
        }
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("opts").show(ui, |ui| self.options_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let sel = self
                    .doc
                    .proj
                    .sel
                    .as_deref()
                    .and_then(fx::sel_bbox)
                    .map_or(String::new(), |b| format!("  |  выделено {}×{}", b.2, b.3));
                ui.label(format!(
                    "{}×{}  |  {:.0}%  |  слоёв: {}{}",
                    self.doc.proj.w,
                    self.doc.proj.h,
                    self.zoom * 100.0,
                    self.doc.proj.layers.len(),
                    sel
                ));
                ui.separator();
                ui.label(&self.status);
            });
        });
        if let Some(mut cmd) = self.prompt.take() {
            let mut keep = true;
            egui::Panel::bottom("prompt").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("команда:");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut cmd)
                            .desired_width(ui.available_width() - 150.0)
                            .font(egui::TextStyle::Monospace),
                    );
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                        || ui.button("Выполнить").clicked()
                    {
                        self.cmd(&cmd);
                        keep = false;
                    }
                    if ui.button("Закрыть").clicked() {
                        keep = false;
                    }
                });
            });
            if keep {
                self.prompt = Some(cmd);
            }
        }
        egui::Panel::left("tools")
            .exact_size(76.0)
            .resizable(false)
            .show(ui, |ui| self.tools_panel(ui));
        egui::Panel::right("layers")
            .default_size(270.0)
            .show(ui, |ui| self.layers(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.canvas(ui));
        self.dialogs(&ctx);
        if self.cli_open {
            self.cli_window(&ctx);
        }
    }
}
