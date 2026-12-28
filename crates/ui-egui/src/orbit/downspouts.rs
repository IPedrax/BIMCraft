//! Roof: Downspout in the 3D view: the gutter under the cursor takes a downspout where a click puts it. Before the click, the
//! line it will run down lights in the pre-selection colour, from the gutter back to the wall and down to its foot. The Type
//! Selector picks its type. Nothing else to set: its foot and its wall are the tool's to find, and Properties changes them.

use super::*;
use bimcraft_core::downspout;

/// How near a gutter, in pixels, the cursor must be to pick it.
const REACH: f64 = 14.0;
/// How wide the line that lights is, in points, and its translucent halo.
const STRIP: f32 = 4.0;
const HALO: f32 = 10.0;

/// Where a click would put a downspout: the roof, the place on its eave, and its centre line there or why it can't be.
pub(crate) struct DownspoutAim {
    pub(crate) roof: Id,
    pub(crate) at: P2,
    pub(crate) line: Result<Vec<P3>, String>,
}

/// Whether pixel `at` is on a gutter, whichever way it faces the view of `aim`.
pub(super) fn on_an_edge(aim: &by_camera::Aim, at: (f64, f64)) -> bool {
    downspout::pick(aim.model, aim.sight.uncut(), at, REACH, aim.shown).is_some()
}

impl BimApp {
    /// The downspout type the tool places: the Type Selector's while the project still has it, else its first. None in a
    /// project from before downspouts, which gets one with its first.
    fn downspout_type(&self) -> Option<String> {
        let all = &self.session.model.types.downspout;
        self.types.get("downspout").filter(|t| all.contains_key(*t)).cloned().or_else(|| all.keys().next().cloned())
    }

    /// The tool's aim in the view of `aim`; none while another tool is on or off every gutter.
    pub(super) fn downspout_hover(&mut self, aim: &by_camera::Aim) {
        let base = aim.model;
        self.orbit.downspout = None;
        if self.tool != Tool::Downspout {
            return;
        }
        let Some((roof, at)) = aim.at.and_then(|at| downspout::pick(base, aim.sight, at, REACH, aim.shown)) else {
            return;
        };
        let name = self.downspout_type().unwrap_or_else(|| downspout::DEFAULT_TYPE.to_string());
        let line = downspout::preview(base, roof, at, &name);
        self.orbit.downspout = Some(DownspoutAim { roof, at, line });
    }

    /// The line the downspout would run down, lit.
    pub(crate) fn paint_downspout(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some(DownspoutAim { line: Ok(line), .. }) = self.orbit.downspout.as_ref() else { return };
        let points: Vec<Pos2> = line.iter().map(|q| screen(*q)).collect();
        if points.iter().all(|q| q.is_finite()) {
            let ink = canvas_pal().hover;
            p.line(points.clone(), Stroke::new(HALO, ink.gamma_multiply(0.3)));
            p.line(points, Stroke::new(STRIP, ink));
        }
    }

    /// A click of the tool: a downspout where it is lit. Says why where it can't be.
    pub(crate) fn place_downspout(&mut self) {
        let Some(aim) = self.orbit.downspout.take() else {
            self.status = Status { text: t("Click a roof's gutter to run a downspout from it.").into(), error: true, folders: Vec::new() };
            return;
        };
        let mut p = json!({"roof": aim.roof, "at": [aim.at.0, aim.at.1]});
        if let Some(name) = self.downspout_type() {
            p["type"] = json!(name);
        }
        let last = |app: &BimApp| app.session.model.rare("downspout").into_iter().max();
        let before = last(self);
        self.run("downspout", p);
        // Past the wall's end, or in front of none: it stands clear of the house, which isn't plain from every side.
        let made = last(self).filter(|id| Some(*id) != before);
        if let Some(Element::Downspout(d)) = made.and_then(|id| self.session.model.elements.get(id))
            && d.wall.is_none()
        {
            let text = t("No wall stands behind the gutter here, so the downspout runs straight down.").into();
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// The line lit, if one is.
    #[cfg(test)]
    pub(crate) fn downspout_lit(&self) -> Option<&[P3]> {
        self.orbit.downspout.as_ref().and_then(|a| a.line.as_deref().ok())
    }
}
