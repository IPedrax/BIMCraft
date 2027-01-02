//! Pictures of curbs' sections ([the site](../../../../docs/areas/site.md#curbs)): beside each curb type in the Type Selector,
//! and of each shape in Type Properties. They are drawn from the core's own section (`site::curb::section`), so a picture
//! is what the plan and the 3D view cut.

use bimcraft_core::model::{Model, RunType};
use bimcraft_core::profiles::{Profile, Shape as Section};
use egui::{Color32, ComboBox, Id as UiId, Painter, Rect, Response, Shape, Stroke, Ui, pos2};

use crate::lang::t;
use crate::plant_pick::{list_height, tiles};
use crate::style::pal;

/// How big a type's picture is in the Type Selector's list, enough to tell a rounded corner from a square one.
pub(crate) const LISTED: f32 = 34.0;
/// How big a shape's is beside its name in Type Properties.
const SMALL: f32 = 22.0;
const CONCRETE: Color32 = Color32::from_rgb(188, 188, 184);
const INK: Color32 = Color32::from_rgb(60, 60, 60);
const PAVING: Color32 = Color32::from_rgb(140, 140, 136);

/// The section of `of` standing in `rect` on white, as large as it fits, with the top of the paving it edges beside it, on
/// the side its splay, its batter or its rounded corner is.
pub(crate) fn paint(painter: &Painter, rect: Rect, of: &RunType) {
    let ring = bimcraft_core::site::curb::section(of);
    let (w, h) = (of.width as f32, of.depth as f32);
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) || ring.len() < 3 {
        return;
    }
    // Room for the paving's line on its right.
    let k = (rect.height() * 0.86 / h).min(rect.width() * 0.62 / w);
    let c = rect.center() - egui::vec2(rect.width() * 0.1, 0.0);
    let at = |x: f32, y: f32| pos2(c.x + x * k, c.y - y * k);
    let paved = (h / 2.0 - of.lift as f32).clamp(-h / 2.0, h / 2.0);
    let line = [at(w / 2.0, paved), pos2(rect.right() - 1.0, at(0.0, paved).y)];
    painter.line_segment(line, Stroke::new(1.5, PAVING));
    let points = ring.iter().map(|q| at(q.0 as f32, q.1 as f32)).collect();
    painter.add(Shape::convex_polygon(points, CONCRETE, Stroke::new(1.0, INK)));
}

/// [`paint`] on a white card.
pub(crate) fn card(painter: &Painter, rect: Rect, of: &RunType) {
    painter.rect_filled(rect, 2.0, Color32::WHITE);
    paint(painter, rect.shrink(1.5), of);
}

/// Curb type `name` of `m`.
pub(crate) fn type_of<'m>(m: &'m Model, name: &str) -> Option<&'m RunType> {
    m.types.runs.get("curb")?.get(name)
}

/// A curb of shape `key` in the proportions that show what the shape is, whatever sizes the type has: a batter of 15 mm in
/// 125 would be lost in a picture this small.
fn sample(m: &Model, key: &str) -> Option<RunType> {
    let mut of = m.types.runs.get("curb")?.values().next()?.clone();
    (of.width, of.depth, of.lift) = (150.0, 200.0, 80.0);
    of.profile = Section::parse(key).map(|shape| {
        let (web, flange, radius) = match shape {
            Section::Splayed => (75.0, 75.0, 0.0),
            Section::Battered => (45.0, 120.0, 0.0),
            _ => (0.0, 0.0, 60.0),
        };
        Profile { shape, name: String::new(), web, flange, thickness: 0.0, radius, slope: 0.0, turned: false }
    });
    Some(of)
}

/// The Shape of a curb type, picked from `shapes` (each its key and its name) by its picture.
pub(crate) fn shape_combo(
    ui: &mut Ui,
    m: &Model,
    label: UiId,
    shape: &mut &'static str,
    shapes: &[(&'static str, &'static str)],
) -> Response {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(SMALL), egui::Sense::hover());
        if let Some(of) = sample(m, shape) {
            card(ui.painter(), rect, &of);
        }
        let shown = shapes.iter().find(|(k, _)| k == shape).map_or("", |(_, n)| *n);
        let r = ComboBox::from_id_salt("curb-type-shape")
            .selected_text(t(shown))
            .width(ui.available_width())
            .height(list_height(shapes.len()))
            .show_ui(ui, |ui| {
                let on = |i: usize| shapes.get(i).is_some_and(|(k, _)| k == shape);
                let name = |i: usize| shapes.get(i).map_or_else(String::new, |(_, n)| t(n).to_string());
                let picture = |i: usize, p: &Painter, r: Rect| {
                    if let Some(of) = shapes.get(i).and_then(|(k, _)| sample(m, k)) {
                        paint(p, r, &of);
                    }
                };
                let picked = tiles(ui, shapes.len(), on, name, picture);
                if picked.is_some() {
                    ui.close();
                }
                picked
            });
        if let Some((k, _)) = r.inner.flatten().and_then(|i| shapes.get(i)) {
            *shape = k;
        }
        r.response.labelled_by(label)
    })
    .inner
}

/// The Type Selector's own picture of the type shown: its section, larger, with the selector's border round it.
pub(crate) fn swatch(painter: &Painter, rect: Rect, of: &RunType) {
    card(painter, rect, of);
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
}
