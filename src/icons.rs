//! Иконки из библиотеки Phosphor (egui-phosphor, MIT/Apache-2.0) — шрифт, без нарисованных вручную фигур.
use eframe::egui::{self, Align2, Color32, FontId, Response, Sense, Stroke, Vec2};
use egui_phosphor::regular as ph;

#[derive(Clone, Copy, PartialEq)]
pub enum Ic {
    Move,
    Marquee,
    MarqueeEllipse,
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
    New,
    Dup,
    Del,
    Up,
    Down,
    Merge,
    Swap,
    AlignL,
    AlignCx,
    AlignR,
    AlignT,
    AlignCy,
    AlignB,
}

impl Ic {
    pub fn glyph(self) -> &'static str {
        match self {
            Ic::Move => ph::ARROWS_OUT_CARDINAL,
            Ic::Marquee => ph::RECTANGLE_DASHED,
            Ic::MarqueeEllipse => ph::CIRCLE_DASHED,
            Ic::Lasso => ph::LASSO,
            Ic::Wand => ph::MAGIC_WAND,
            Ic::Crop => ph::CROP,
            Ic::Brush => ph::PAINT_BRUSH,
            Ic::Eraser => ph::ERASER,
            Ic::Bucket => ph::PAINT_BUCKET,
            Ic::Gradient => ph::GRADIENT,
            Ic::Pipette => ph::EYEDROPPER,
            Ic::Text => ph::TEXT_T,
            Ic::Shape => ph::SHAPES,
            Ic::Hand => ph::HAND,
            Ic::Zoom => ph::MAGNIFYING_GLASS,
            Ic::New => ph::PLUS,
            Ic::Dup => ph::COPY,
            Ic::Del => ph::TRASH,
            Ic::Up => ph::ARROW_UP,
            Ic::Down => ph::ARROW_DOWN,
            Ic::Merge => ph::STACK,
            Ic::Swap => ph::ARROWS_LEFT_RIGHT,
            Ic::AlignL => ph::ALIGN_LEFT,
            Ic::AlignCx => ph::ALIGN_CENTER_HORIZONTAL,
            Ic::AlignR => ph::ALIGN_RIGHT,
            Ic::AlignT => ph::ALIGN_TOP,
            Ic::AlignCy => ph::ALIGN_CENTER_VERTICAL,
            Ic::AlignB => ph::ALIGN_BOTTOM,
        }
    }
}

pub fn button(ui: &mut egui::Ui, ic: Ic, selected: bool, tip: &str) -> Response {
    button_sized(ui, ic, selected, tip, 28.0)
}

pub fn button_sized(ui: &mut egui::Ui, ic: Ic, selected: bool, tip: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let p = ui.painter();
    let bg = if selected {
        Color32::from_rgb(120, 82, 20)
    } else if resp.hovered() {
        Color32::from_gray(62)
    } else {
        Color32::from_gray(42)
    };
    p.rect_filled(rect, 0.0, bg);
    if selected {
        p.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, Color32::from_rgb(214, 150, 40)),
            egui::StrokeKind::Inside,
        );
    }
    let col = if selected {
        Color32::WHITE
    } else {
        Color32::from_gray(205)
    };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        ic.glyph(),
        FontId::proportional(size * 0.62),
        col,
    );
    resp.on_hover_text(tip)
}
