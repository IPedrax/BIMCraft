//! A plant type's look picked in Type Properties ([planting](../../../docs/areas/planting.md#the-plant-family)): its 3D
//! model and its plan symbol, each from a list whose every entry shows a picture of it, and the two side by side as the
//! type is. The pictures are drawn from the core's own shapes: a model's canopy profile and trunk
//! (`plants::generic::MODELS`) and a symbol's marks (`plants::symbol::marks`), so they are what the plan and the 3D
//! view draw.

use bimcraft_core::family::Mark;
use bimcraft_core::plants::generic::{MODELS, Shape as Model3d, model};
use bimcraft_core::plants::symbol::{self, SYMBOLS};
use egui::{Color32, ComboBox, Id as UiId, Painter, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2, pos2};

use crate::lang::t;
use crate::style::pal;

/// How big an entry's picture is in a list, and the type's own two side by side.
const ENTRY: f32 = 34.0;
const LARGE: f32 = 84.0;
const FOLIAGE: Color32 = Color32::from_rgb(92, 132, 74);
const BARK: Color32 = Color32::from_rgb(112, 92, 72);

/// Symbol `name` drawn into `rect`, as a plant of its width: its canopy's lines and its trunk's, its dots.
pub(crate) fn paint_symbol(painter: &Painter, rect: Rect, name: &str, ink: Color32) {
    let k = rect.width().min(rect.height()) * 0.46 / 500.0;
    let c = rect.center();
    let at = |x: f64, y: f64| pos2(c.x + x as f32 * k, c.y - y as f32 * k);
    let stroke = Stroke::new(1.0, ink);
    for (mark, _, _) in symbol::marks(name, 1000.0, 60.0, 7) {
        match mark {
            Mark::Line(pts) => {
                painter.add(Shape::line(pts.iter().map(|p| at(p.0, p.1)).collect(), stroke));
            }
            Mark::Dot { centre, radius } => {
                painter.circle_filled(at(centre.0, centre.1), (radius as f32 * k).max(1.0), ink);
            }
            _ => {}
        }
    }
}

/// Model `g` seen from the side, standing in `rect`: its trunk, then its canopy, its height and spread in the
/// proportion a type of it starts with.
pub(crate) fn paint_model(painter: &Painter, rect: Rect, g: &Model3d) {
    let (h, w) = (g.size.0 as f32, g.size.1 as f32);
    let k = (rect.height() * 0.9 / h).min(rect.width() * 0.9 / w);
    let (cx, foot) = (rect.center().x, rect.center().y + h * k / 2.0);
    let at = |r: f64, z: f64, side: f32| pos2(cx + side * r as f32 * w * k / 2.0, foot - z as f32 * h * k);
    if let Some((top, radius)) = g.trunk {
        let half = (radius as f32 * h * k).max(1.0);
        painter.rect_filled(Rect::from_min_max(pos2(cx - half, foot - top as f32 * h * k), pos2(cx + half, foot)), 0.0, BARK);
    }
    // The canopy turned about its trunk, seen from the side: each step of its profile a band across, mirrored.
    for pair in g.canopy.windows(2) {
        let ((r0, z0), (r1, z1)) = (pair[0], pair[1]);
        let band = vec![at(r0, z0, -1.0), at(r0, z0, 1.0), at(r1, z1, 1.0), at(r1, z1, -1.0)];
        painter.add(Shape::convex_polygon(band, FOLIAGE, Stroke::NONE));
    }
    let edge = Stroke::new(1.0, FOLIAGE.gamma_multiply(0.6));
    for side in [-1.0, 1.0] {
        painter.add(Shape::line(g.canopy.iter().map(|(r, z)| at(*r, *z, side)).collect(), edge));
    }
}

/// A list entry: its picture, then its name; either clicked, it is the one picked.
fn entry(ui: &mut Ui, on: bool, name: &str, paint: impl Fn(&Painter, Rect)) -> bool {
    ui.horizontal(|ui| {
        let (picture, r) = ui.allocate_exact_size(Vec2::splat(ENTRY), Sense::click());
        ui.painter().rect_filled(picture, 2.0, Color32::WHITE);
        if on {
            ui.painter().rect_stroke(picture, 2.0, Stroke::new(1.5, pal().accent), egui::StrokeKind::Inside);
        }
        paint(ui.painter(), picture.shrink(2.0));
        let label = ui.selectable_label(on, t(name));
        r.clicked() || label.clicked()
    })
    .inner
}

/// The 3D model of a type, picked from [`MODELS`] by name; whether it changed.
pub(crate) fn model_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: UiId, current: &mut String) -> bool {
    let mut changed = false;
    let shown = model(current).map_or(current.clone(), |(_, g)| t(g.name).to_string());
    let r =
        ComboBox::from_id_salt(("plant-model", salt)).selected_text(shown).width(ui.available_width()).height(420.0).show_ui(ui, |ui| {
            for g in &MODELS {
                if entry(ui, model(current).is_some_and(|(_, m)| m.name == g.name), g.name, |p, r| paint_model(p, r, g)) {
                    *current = g.name.to_string();
                    changed = true;
                }
            }
        });
    r.response.labelled_by(label);
    changed
}

/// The plan symbol of a type, picked from [`SYMBOLS`]; whether it changed.
pub(crate) fn symbol_combo(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, label: UiId, current: &mut String) -> bool {
    let mut changed = false;
    let shown = symbol::named(current).map_or(current.clone(), |s| t(s).to_string());
    let r =
        ComboBox::from_id_salt(("plant-symbol", salt)).selected_text(shown).width(ui.available_width()).height(420.0).show_ui(ui, |ui| {
            for name in SYMBOLS {
                if entry(ui, symbol::named(current) == Some(name), name, |p, r| paint_symbol(p, r, name, Color32::from_gray(40))) {
                    *current = name.to_string();
                    changed = true;
                }
            }
        });
    r.response.labelled_by(label);
    changed
}

/// The type as it is drawn: its plan symbol and its 3D model, side by side, each under its name.
pub(crate) fn previews(ui: &mut Ui, model_name: &str, symbol_name: &str) {
    ui.horizontal(|ui| {
        for (plan, caption) in [(true, t("Plan")), (false, t("3D Model"))] {
            ui.vertical(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(LARGE), Sense::hover());
                ui.painter().rect_filled(rect, 3.0, Color32::WHITE);
                ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
                if plan {
                    paint_symbol(ui.painter(), rect, symbol::named(symbol_name).unwrap_or(SYMBOLS[0]), Color32::from_gray(40));
                } else if let Some((_, g)) = model(model_name) {
                    paint_model(ui.painter(), rect, g);
                }
                ui.label(RichText::new(caption).small().color(pal().muted));
            });
        }
    });
}
