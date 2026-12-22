//! Векторные иконки, нарисованные painter'ом (не зависят от шрифта — никаких «квадратиков»).
use eframe::egui::{self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Ic {
    Move, Marquee, MarqueeEllipse, Lasso, Wand, Crop, Brush, Eraser, Bucket, Gradient, Pipette, Text, Shape, Hand, Zoom,
    New, Dup, Del, Up, Down, Merge, Swap,
    AlignL, AlignCx, AlignR, AlignT, AlignCy, AlignB,
}

/// Рисует иконку в квадрате r (сетка 16×16).
pub fn draw(p: &egui::Painter, r: Rect, ic: Ic, c: Color32) {
    let u = r.width() / 16.0;
    let o = r.min;
    let pt = |x: f32, y: f32| Pos2::new(o.x + x * u, o.y + y * u);
    let st = Stroke::new((1.3 * u).max(1.0), c);
    let ln = |a: (f32, f32), b: (f32, f32)| p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], st);
    let poly = |v: &[(f32, f32)], close: bool| {
        let pts: Vec<Pos2> = v.iter().map(|q| pt(q.0, q.1)).collect();
        p.add(if close { Shape::closed_line(pts, st) } else { Shape::line(pts, st) });
    };
    let fillp = |v: &[(f32, f32)], f: Color32| {
        p.add(Shape::convex_polygon(v.iter().map(|q| pt(q.0, q.1)).collect(), f, Stroke::NONE));
    };
    let dashed = |v: Vec<Pos2>| {
        p.extend(Shape::dashed_line(&v, st, 2.0 * u, 1.6 * u));
    };
    let circle = |cx: f32, cy: f32, rad: f32| (0..=24).map(|i| { let a = i as f32 / 24.0 * std::f32::consts::TAU; pt(cx + rad * a.cos(), cy + rad * a.sin()) }).collect::<Vec<_>>();
    let dim = c.gamma_multiply(0.45);
    match ic {
        Ic::Move => {
            ln((8., 1.5), (8., 14.5)); ln((1.5, 8.), (14.5, 8.));
            for (dx, dy) in [(0., -1.), (0., 1.), (-1., 0.), (1., 0.)] {
                let (cx, cy) = (8. + dx * 6.5, 8. + dy * 6.5);
                fillp(&[(cx + dx * 1.5, cy + dy * 1.5), (cx - dy * 2. - dx * 1.5, cy + dx * 2. - dy * 1.5), (cx + dy * 2. - dx * 1.5, cy - dx * 2. - dy * 1.5)], c);
            }
        }
        Ic::Marquee => dashed(vec![pt(2.5, 3.5), pt(13.5, 3.5), pt(13.5, 12.5), pt(2.5, 12.5), pt(2.5, 3.5)]),
        Ic::MarqueeEllipse => dashed(circle(8., 8., 5.8)),
        Ic::Lasso => {
            poly(&[(3., 6.), (5., 3.), (9., 2.5), (13., 4.), (13.5, 7.), (10., 9.5), (6., 9.5), (3.5, 8.)], true);
            poly(&[(6., 9.5), (5.5, 12.), (7., 14.)], false);
        }
        Ic::Wand => {
            ln((2.5, 13.5), (10., 6.));
            ln((11.5, 1.5), (11.5, 5.5)); ln((9.5, 3.5), (13.5, 3.5));
            ln((13., 8.), (13., 10.)); ln((12., 9.), (14., 9.));
        }
        Ic::Crop => { poly(&[(4., 1.5), (4., 12.), (14.5, 12.)], false); poly(&[(1.5, 4.), (12., 4.), (12., 14.5)], false); }
        Ic::Brush => {
            ln((14., 2.), (7., 9.));
            p.add(Shape::circle_filled(pt(5.2, 11.0), 3.2 * u, c));
        }
        Ic::Eraser => {
            poly(&[(2., 10.), (9., 3.), (14., 8.), (7., 15.), (4.5, 15.)], true);
            fillp(&[(5.5, 6.5), (9., 3.), (14., 8.), (10.5, 11.5)], dim);
        }
        Ic::Bucket => {
            poly(&[(3., 8.), (8., 3.), (13., 8.), (8., 13.)], true);
            ln((3., 8.), (13., 8.));
            p.add(Shape::circle_filled(pt(14., 12.5), 1.6 * u, c));
        }
        Ic::Gradient => {
            p.rect_stroke(Rect::from_min_max(pt(1.5, 3.5), pt(14.5, 12.5)), 0.0, st, egui::StrokeKind::Inside);
            for i in 0..6 {
                let x = 2.5 + i as f32 * 2.0;
                p.rect_filled(Rect::from_min_max(pt(x, 4.5), pt(x + 2.0, 11.5)), 0.0, c.gamma_multiply(0.1 + i as f32 * 0.17));
            }
        }
        Ic::Pipette => {
            ln((3., 13.), (10., 6.));
            fillp(&[(9., 4.), (12., 7.), (14., 5.), (11., 2.)], c);
            p.add(Shape::circle_filled(pt(2.8, 13.2), 1.1 * u, c));
        }
        Ic::Text => { ln((3., 3.), (13., 3.)); ln((8., 3.), (8., 13.)); ln((6., 13.), (10., 13.)); }
        Ic::Shape => {
            p.rect_stroke(Rect::from_min_max(pt(2., 3.), pt(10., 11.)), 0.0, st, egui::StrokeKind::Middle);
            p.add(Shape::line(circle(10.5, 10.5, 4.), st));
        }
        Ic::Hand => {
            poly(&[(4.5, 9.), (4.5, 4.5)], false); poly(&[(7., 8.), (7., 2.5)], false); poly(&[(9.5, 8.), (9.5, 3.5)], false); poly(&[(12., 9.), (12., 5.5)], false);
            poly(&[(4.5, 9.), (3., 7.5), (2.5, 8.5), (5., 13.), (9., 14.5), (12., 12.5), (12., 9.)], false);
        }
        Ic::Zoom => {
            p.add(Shape::line(circle(6.5, 6.5, 4.6), st));
            ln((10., 10.), (14., 14.));
            ln((4.5, 6.5), (8.5, 6.5)); ln((6.5, 4.5), (6.5, 8.5));
        }
        Ic::New => { p.rect_stroke(Rect::from_min_max(pt(3., 2.), pt(13., 14.)), 0.0, st, egui::StrokeKind::Middle); ln((8., 5.5), (8., 10.5)); ln((5.5, 8.), (10.5, 8.)); }
        Ic::Dup => {
            p.rect_stroke(Rect::from_min_max(pt(2., 2.), pt(10., 11.)), 0.0, st, egui::StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(pt(6., 5.), pt(14., 14.)), 0.0, st, egui::StrokeKind::Middle);
        }
        Ic::Del => { ln((2.5, 4.), (13.5, 4.)); poly(&[(4., 4.), (5., 14.), (11., 14.), (12., 4.)], false); poly(&[(6., 4.), (6., 2.), (10., 2.), (10., 4.)], false); ln((8., 6.5), (8., 12.)); }
        Ic::Up => { fillp(&[(8., 3.), (14., 12.), (2., 12.)], c); }
        Ic::Down => { fillp(&[(2., 4.), (14., 4.), (8., 13.)], c); }
        Ic::Merge => { ln((8., 2.), (8., 9.)); fillp(&[(4.5, 7.), (11.5, 7.), (8., 11.5)], c); ln((3., 14.), (13., 14.)); }
        Ic::Swap => { poly(&[(3., 6.), (3., 3.), (11., 3.)], false); fillp(&[(10., 1.), (14., 3.), (10., 5.)], c); poly(&[(13., 10.), (13., 13.), (5., 13.)], false); fillp(&[(6., 11.), (2., 13.), (6., 15.)], c); }
        Ic::AlignL => { ln((2., 2.), (2., 14.)); p.rect_filled(Rect::from_min_max(pt(4., 4.), pt(13., 7.)), 0.0, c); p.rect_filled(Rect::from_min_max(pt(4., 9.), pt(9., 12.)), 0.0, c); }
        Ic::AlignCx => { ln((8., 2.), (8., 14.)); p.rect_filled(Rect::from_min_max(pt(3., 4.), pt(13., 7.)), 0.0, c); p.rect_filled(Rect::from_min_max(pt(5., 9.), pt(11., 12.)), 0.0, c); }
        Ic::AlignR => { ln((14., 2.), (14., 14.)); p.rect_filled(Rect::from_min_max(pt(3., 4.), pt(12., 7.)), 0.0, c); p.rect_filled(Rect::from_min_max(pt(7., 9.), pt(12., 12.)), 0.0, c); }
        Ic::AlignT => { ln((2., 2.), (14., 2.)); p.rect_filled(Rect::from_min_max(pt(4., 4.), pt(7., 13.)), 0.0, c); p.rect_filled(Rect::from_min_max(pt(9., 4.), pt(12., 9.)), 0.0, c); }
        Ic::AlignCy => { ln((2., 8.), (14., 8.)); p.rect_filled(Rect::from_min_max(pt(4., 3.), pt(7., 13.)), 0.0, c); p.rect_filled(Rect::from_min_max(pt(9., 5.), pt(12., 11.)), 0.0, c); }
        Ic::AlignB => { ln((2., 14.), (14., 14.)); p.rect_filled(Rect::from_min_max(pt(4., 3.), pt(7., 12.)), 0.0, c); p.rect_filled(Rect::from_min_max(pt(9., 7.), pt(12., 12.)), 0.0, c); }
    }
}

/// Кнопка с иконкой; selected подсвечивает активный инструмент.
pub fn button(ui: &mut egui::Ui, ic: Ic, selected: bool, tip: &str) -> Response {
    button_sized(ui, ic, selected, tip, 28.0)
}

pub fn button_sized(ui: &mut egui::Ui, ic: Ic, selected: bool, tip: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let p = ui.painter();
    let bg = if selected { Color32::from_rgb(120, 82, 20) } else if resp.hovered() { Color32::from_gray(62) } else { Color32::from_gray(42) };
    p.rect_filled(rect, 0.0, bg);
    if selected {
        p.rect_stroke(rect, 0.0, Stroke::new(1.0, Color32::from_rgb(214, 150, 40)), egui::StrokeKind::Inside);
    }
    draw(p, rect.shrink(size * 0.17), ic, if selected { Color32::WHITE } else { Color32::from_gray(205) });
    resp.on_hover_text(tip)
}
