//! The sign of a mode that has to be finished (a sketch, a toposolid's points, a ceiling's slopes, a dormer cut), beyond its
//! green tab: the ribbon in a muted green, a thin green frame round the view, and the mode's name in the view's corner. Edit
//! Group has a frame and a banner of its own (`groups.rs`).

use egui::{Align2, Color32, FontId, Stroke, StrokeKind, Ui, vec2};

use crate::style::pal;
use crate::{BimApp, Tool};

/// How much of the tab's green the ribbon takes in a mode: enough to see at a glance, in a light look.
const LIGHT: f32 = 0.09;
/// In a dark look, half as strong: a green ground under light lettering tires.
const DARK: f32 = 0.05;
/// What a black ground's green rises by: the plain black look's panels are black, where the share alone can't be seen.
const FLOOR: u8 = 14;

/// `base` with a little of `green` over it: the ribbon's ground in a mode.
pub(crate) fn muted(base: Color32, green: Color32, dark: bool) -> Color32 {
    let k = if dark { DARK } else { LIGHT };
    let mix = |b: u8, g: u8| (f32::from(b) + (f32::from(g) - f32::from(b)) * k).round().clamp(0.0, 255.0) as u8;
    let mixed = Color32::from_rgb(mix(base.r(), green.r()), mix(base.g(), green.g()), mix(base.b(), green.b()));
    // On black the share is too little to see: the same hue, at the least rise.
    if dark && base.r().max(base.g()).max(base.b()) < 8 {
        let scale = f32::from(FLOOR) / f32::from(green.g().max(1));
        let lift = |b: u8, g: u8| b.saturating_add((f32::from(g) * scale).round() as u8);
        return Color32::from_rgb(lift(base.r(), green.r()), lift(base.g(), green.g()), lift(base.b(), green.b()));
    }
    mixed
}

impl BimApp {
    /// The name of the mode that is open and has to be finished or cancelled, as its green tab says it after "Modify | ".
    pub(crate) fn mode_sign(&self) -> Option<String> {
        let mode = self.sketch.is_some()
            || matches!(self.tool, Tool::ToposolidPoints { .. } | Tool::CeilingSlopes(_) | Tool::DormerCut | Tool::AlignMaterial);
        if !mode {
            return None;
        }
        let tab = self.context()?;
        Some(tab.split_once(" | ").map_or(tab.clone(), |(_, name)| name.to_string()))
    }

    /// A panel's ground: the ribbon's, muted green while a mode is open.
    pub(crate) fn mode_ground(&self, base: Color32) -> Color32 {
        if self.mode_sign().is_some() { muted(base, pal().context, crate::style::dark()) } else { base }
    }

    /// The thin green frame round the view while a mode is open, and the mode's name in the view's lower left corner, over
    /// the view's own name where the plan shows one.
    pub(crate) fn mode_frame(&self, ui: &Ui) {
        let Some(name) = self.mode_sign() else { return };
        let rect = self.view_rect;
        let p = ui.painter_at(rect);
        let ink = pal().context;
        p.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, ink), StrokeKind::Inside);
        let galley = p.layout_no_wrap(name, FontId::proportional(12.0), pal().on_context);
        // One line above the view's name (`canvas.rs` `corner_name`), which stands over the view control bar.
        let at = rect.left_bottom() + vec2(12.0, -(self.bar_cover(ui.ctx()) + 8.0 + 24.0));
        let tag = Align2::LEFT_BOTTOM.anchor_size(at, galley.size());
        p.rect_filled(tag.expand2(vec2(6.0, 3.0)), 3.0, ink);
        p.galley(tag.min, galley, pal().on_context);
    }
}
