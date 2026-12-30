//! A layered type's layers drawn to scale beside their table in Type Properties: a wall's from its exterior at the top to its
//! interior at the bottom, a floor's, a roof's and a ceiling's from the top down, each in its row's order, so a row and its
//! layer are found by looking across. Each layer shows its material's cut pattern and colour; the core (the first structure
//! layer to the last) is bracketed with its thickness, and the whole with its own.

use bimcraft_core::model::Model;
use bimcraft_core::units::Units;
use egui::{Color32, FontId, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2};

pub(crate) use bimcraft_core::model::Function;

use crate::lang::t;
use crate::style::pal;

/// The least a layer that has any thickness is drawn, in points: a membrane in a thick wall is still a line of its own.
const LEAST: f32 = 1.5;

/// Where each layer stands in a drawing `height` tall, and the core.
#[derive(Debug, PartialEq)]
pub(crate) struct Stack {
    /// Each layer's near and far edge, from the drawing's top.
    pub(crate) bands: Vec<(f32, f32)>,
    /// The near edge of the first structure layer and the far edge of the last.
    pub(crate) core: Option<(f32, f32)>,
    /// The layers' thicknesses together, in millimetres.
    pub(crate) total: f64,
    /// The core's thickness, in millimetres.
    pub(crate) core_thickness: Option<f64>,
}

/// The layers, each by what it does and how thick it is, shared out over `height`: to scale, but that one too thin to see
/// takes [`LEAST`] from the others. A thickness that is no length, or none, takes no room.
pub(crate) fn stack(layers: &[(Function, f64)], height: f32) -> Stack {
    let thick: Vec<f64> = layers.iter().map(|l| if l.1.is_finite() && l.1 > 0.0 { l.1 } else { 0.0 }).collect();
    let total: f64 = thick.iter().sum();
    let height = if height.is_finite() { height.max(0.0) } else { 0.0 };
    let scale = if total > 0.0 { f64::from(height) / total } else { 0.0 };
    let mut tall: Vec<f32> = thick.iter().map(|t| (t * scale) as f32).collect();
    let thin = |k: usize, h: f32| thick[k] > 0.0 && h < LEAST;
    let lifted = tall.iter().enumerate().filter(|(k, h)| thin(*k, **h)).count();
    if lifted > 0 {
        let rest: f32 = tall.iter().enumerate().filter(|(k, h)| !thin(*k, **h)).map(|(_, h)| *h).sum();
        let room = height - LEAST * lifted as f32;
        if room > 0.0 && rest > 0.0 {
            let share = room / rest;
            tall = tall.iter().enumerate().map(|(k, h)| if thin(k, *h) { LEAST } else { h * share }).collect();
        }
    }
    let mut at = 0.0;
    let bands: Vec<(f32, f32)> = tall
        .iter()
        .map(|h| {
            let band = (at, at + h);
            at += h;
            band
        })
        .collect();
    let structure = |l: &(Function, f64)| l.0 == Function::Structure;
    let span = layers.iter().position(structure).zip(layers.iter().rposition(structure));
    let core = span.and_then(|(a, b)| Some((bands.get(a)?.0, bands.get(b)?.1)));
    let core_thickness = span.map(|(a, b)| thick.get(a..=b).map_or(0.0, |s| s.iter().sum()));
    Stack { bands, core, total, core_thickness }
}

/// Text read from the bottom up, its middle at `centre`.
fn upright(ui: &Ui, centre: egui::Pos2, text: String, colour: Color32) {
    let galley = ui.painter().layout_no_wrap(text, FontId::proportional(10.5), colour);
    let size = galley.size();
    let at = pos2(centre.x - size.y / 2.0, centre.y + size.x / 2.0);
    ui.painter().add(egui::epaint::TextShape::new(at, galley, colour).with_angle(-std::f32::consts::FRAC_PI_2));
}

/// Black or white, whichever is read on `ground`.
fn ink_on(ground: Color32) -> Color32 {
    let light = 0.299 * f32::from(ground.r()) + 0.587 * f32::from(ground.g()) + 0.114 * f32::from(ground.b());
    if light > 140.0 { Color32::from_black_alpha(190) } else { Color32::from_white_alpha(200) }
}

/// The drawing over `rect`: `layers` as (function, material, thickness in mm) from `sides.0` down to `sides.1`, the layer
/// `lit` (its row is under the pointer) marked. The layer under the pointer here, for its row to be marked in turn.
pub(crate) fn paint(
    ui: &mut Ui,
    rect: Rect,
    model: &Model,
    layers: &[(Function, &str, f64)],
    sides: (&str, &str),
    lit: Option<usize>,
) -> Option<usize> {
    let whole = ui.interact(rect, ui.scope_id().with("layer-section"), Sense::hover());
    whole.widget_info(|| WidgetInfo::labeled(Role::Image, true, t("Layers, drawn to scale")));
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let units: Units = model.units;
    let p = pal();
    let painter = ui.painter_at(rect);
    painter.rect(rect, 4.0, p.control, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let label = |y: f32, text: &str| {
        painter.text(pos2(rect.center().x, y), egui::Align2::CENTER_CENTER, text.to_uppercase(), FontId::proportional(9.5), p.muted);
    };
    label(rect.top() + 11.0, sides.0);
    label(rect.bottom() - 11.0, sides.1);
    // The layers in the middle, the core's bracket to their left and the whole's to their right.
    let column = Rect::from_min_max(pos2(rect.left() + 34.0, rect.top() + 22.0), pos2(rect.right() - 30.0, rect.bottom() - 22.0));
    if column.width() < 8.0 || column.height() < 8.0 {
        return None;
    }
    let s = stack(&layers.iter().map(|l| (l.0, l.2)).collect::<Vec<_>>(), column.height());
    let mut under = None;
    for (k, (band, layer)) in s.bands.iter().zip(layers).enumerate() {
        let r = Rect::from_min_max(pos2(column.left(), column.top() + band.0), pos2(column.right(), column.top() + band.1));
        if r.height() <= 0.0 {
            continue;
        }
        let material = model.materials.get(layer.1);
        let ground = material.map_or(p.surface, |m| Color32::from_rgb(m.color[0], m.color[1], m.color[2]));
        painter.rect_filled(r, 0.0, ground);
        if let Some(m) = material {
            let ink = m.cut_color.map_or_else(|| ink_on(ground), |c| Color32::from_rgb(c[0], c[1], c[2]));
            crate::materials::paint_choice(ui, r, model, (m.cut, m.cut_pattern.as_ref()), ink);
        }
        painter.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, ink_on(ground)));
        if lit == Some(k) {
            painter.rect(r, 0.0, p.accent.gamma_multiply(0.25), Stroke::new(2.0, p.accent), StrokeKind::Inside);
        }
        if ui.interact(r, ui.scope_id().with(("layer-band", k)), Sense::hover()).hovered() {
            under = Some(k);
        }
    }
    painter.rect_stroke(column, 0.0, Stroke::new(1.0, p.text), StrokeKind::Outside);
    let tick = |x: f32, y: f32, stroke: Stroke| painter.line_segment([pos2(x - 4.0, y), pos2(x + 4.0, y)], stroke);
    if let (Some((near, far)), Some(thickness)) = (s.core, s.core_thickness)
        && thickness > 0.0
    {
        let (y0, y1) = (column.top() + near, column.top() + far);
        let stroke = Stroke::new(1.0, p.accent);
        for y in [y0, y1] {
            painter.line_segment([pos2(column.left() - 14.0, y), pos2(column.right() + 6.0, y)], stroke);
        }
        let x = column.left() - 10.0;
        painter.line_segment([pos2(x, y0), pos2(x, y1)], stroke);
        upright(ui, pos2(x - 10.0, (y0 + y1) / 2.0), units.length(thickness), p.accent_ink);
    }
    if s.total > 0.0 {
        let x = column.right() + 10.0;
        let stroke = Stroke::new(1.0, p.muted);
        painter.line_segment([pos2(x, column.top()), pos2(x, column.bottom())], stroke);
        tick(x, column.top(), stroke);
        tick(x, column.bottom(), stroke);
        upright(ui, pos2(x + 10.0, column.center().y), units.length(s.total), p.muted);
    }
    under
}
