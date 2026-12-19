//! Roof: Gutter in the 3D view, as Revit's Place Gutter: the horizontal edge under the cursor that a gutter can hang on
//! lights along its whole length in the pre-selection colour, with no preview of the gutter (as Revit lights what a click
//! picks): a roof's eave at its underside or its top, or any edge of a fascia along an eave (a corner of its outline),
//! whichever is nearest. A click hangs a gutter on that edge, and a click on an eave that a gutter of that type and edge
//! has already takes it off (Revit's Add/Remove Segments), lit in the error colour. The first click starts a gutter and the
//! clicks after it go on with it on that roof, until Restart Gutter (the Placement panel) starts another; a gutter mitres
//! only with another gutter the same whose origin meets its own (`gutter.rs`, in the core). The Type Selector picks the
//! gutter type, which holds the profile and the material, as Revit's; the Options Bar has nothing of its own.

use super::*;
use bimcraft_core::gutter::{self, Gutter, GutterOn};
use serde_json::Value;

/// How near the edge's line, in pixels, the cursor must be to pick it.
const REACH: f64 = 10.0;

/// How wide the strip that lights the edge to be picked is, in points, and its translucent halo: as Roof: Fascia's.
const STRIP: f32 = 6.0;
const HALO: f32 = 12.0;

/// Where a click would give or take a gutter: the roof, the line it hangs on and what that is, the command and what it is
/// given.
pub(crate) struct GutterAim {
    pub(crate) roof: Id,
    pub(crate) line: [P3; 2],
    pub(crate) on: GutterOn,
    pub(crate) corner: Option<usize>,
    pub(crate) command: &'static str,
    pub(crate) params: Value,
    pub(crate) removing: bool,
}

impl BimApp {
    /// The gutter type Roof: Gutter places, as Revit's: the one the Type Selector picked while the project still has it, else
    /// its first.
    pub(crate) fn gutter_type(&self) -> Option<String> {
        let all = &self.session.model.types.gutter;
        self.types.get("gutter").filter(|t| all.contains_key(*t)).cloned().or_else(|| all.keys().next().cloned())
    }

    /// Roof: Gutter's aim at pixel `at` of the 3D view showing `base`; none while another tool is on or off every edge.
    pub(super) fn gutter_hover(&mut self, base: &Model, at: Option<(f64, f64)>) {
        if self.tool != Tool::Gutter {
            self.orbit.gutter = None;
            self.gutter_current = None;
            return;
        }
        let cam = self.orbit.camera;
        self.orbit.gutter = at.zip(cam).and_then(|(at, cam)| {
            let (roof, edge, on, corner) = gutter::host_at(base, &cam, at, REACH, &|_| true)?;
            self.gutter_aim(base, roof, edge, on, corner)
        });
    }

    /// What a click on eave `edge` of roof `roof`, hanging `on` an edge (a fascia's `corner`), would run: the eave taken off
    /// the gutter of the picked type on that edge that has it, or added to the gutter the clicks go on with, or a new
    /// gutter of the picked type there.
    fn gutter_aim(&self, base: &Model, roof: Id, edge: usize, on: GutterOn, corner: Option<usize>) -> Option<GutterAim> {
        let Some(Element::Roof(r)) = base.elements.get(roof) else { return None };
        let type_name = self.gutter_type()?;
        let line = gutter::host_line(base, roof, edge, on, corner)?;
        let this = |g: &Gutter| g.type_name == type_name && g.on == on && g.corner == corner;
        // A gutter of this type on this edge with the eave already: a click takes it off. Else the one the clicks go on
        // with, on this roof: a click adds the eave to it.
        let has = r.gutters.iter().position(|g| this(g) && g.edges.contains(&edge));
        let current = self
            .gutter_current
            .filter(|(id, _)| *id == roof)
            .and_then(|(_, guid)| r.gutters.iter().position(|g| g.guid == guid && this(g)));
        let (command, params, removing) = match (has, current.and_then(|j| r.gutters.get(j).map(|g| (j, g)))) {
            (Some(j), _) => match r.gutters.get(j) {
                Some(g) if g.edges.len() > 1 => {
                    let edges: Vec<usize> = g.edges.iter().copied().filter(|k| *k != edge).collect();
                    ("gutter_modify", json!({"roof": roof, "gutter": j, "edges": edges}), true)
                }
                _ => ("gutter_remove", json!({"roof": roof, "gutter": j}), true),
            },
            (None, Some((j, g))) => {
                let mut edges = g.edges.clone();
                edges.push(edge);
                ("gutter_modify", json!({"roof": roof, "gutter": j, "edges": edges}), false)
            }
            (None, None) => {
                let mut p = json!({"roof": roof, "edges": [edge], "type": type_name});
                p["on"] = serde_json::to_value(on).unwrap_or(Value::Null);
                if let Some(c) = corner {
                    p["corner"] = json!(c);
                }
                ("gutter", p, false)
            }
        };
        Some(GutterAim { roof, line, on, corner, command, params, removing })
    }

    /// The edge the gutter would hang on, lit along its whole length as Revit lights what a click would pick: in the
    /// pre-selection colour, or the error colour where the click takes a gutter off.
    pub(crate) fn paint_gutter(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some(aim) = self.orbit.gutter.as_ref() else { return };
        let [a, b] = aim.line.map(screen);
        if a.is_finite() && b.is_finite() {
            let ink = if aim.removing { canvas_pal().error } else { canvas_pal().hover };
            p.line_segment([a, b], Stroke::new(HALO, ink.gamma_multiply(0.3)));
            p.line_segment([a, b], Stroke::new(STRIP, ink));
        }
    }

    /// A click of Roof: Gutter in the 3D view: the edge under the cursor given its gutter, or one it has taken off. Says why
    /// where it can't be.
    pub(crate) fn place_gutter_3d(&mut self) {
        if self.gutter_type().is_none() {
            self.status = Status {
                text: t("Make a gutter type first: load a profile family (category Profile), then a gutter type of it.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        let Some(aim) = self.orbit.gutter.take() else {
            self.status = Status {
                text: t("Click a fascia's edge or a roof's level eave to hang the gutter on it.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        };
        let _ = (aim.on, aim.corner);
        let before = self.session.history().len();
        self.run(aim.command, aim.params);
        // A gutter just started is the one the clicks after go on with.
        if aim.command == "gutter"
            && self.session.history().len() > before
            && let Some(Element::Roof(r)) = self.session.model.elements.get(aim.roof)
            && let Some(g) = r.gutters.last()
        {
            self.gutter_current = Some((aim.roof, g.guid));
        }
    }

    /// Modify | Place Gutter's Placement panel while Roof: Gutter is on: Restart Gutter.
    pub(crate) fn gutter_panels(&mut self, ui: &mut Ui) {
        if self.tool != Tool::Gutter {
            return;
        }
        crate::ribbon::panel(ui, msg!("Placement"), |ui| {
            let tip = msg!("Restart Gutter: the next click starts a new gutter, rather than going on with the last one");
            if crate::big_button(ui, Icon::SweepRestart, msg!("Restart Gutter"), false, tip).clicked() {
                self.gutter_current = None;
            }
        });
    }

    /// The edge a click would hang a gutter on (or take one off), lit: its line, what it is, and whether it would take one off.
    #[cfg(test)]
    pub(crate) fn gutter_lit(&self) -> Option<([P3; 2], GutterOn, Option<usize>, bool)> {
        self.orbit.gutter.as_ref().map(|a| (a.line, a.on, a.corner, a.removing))
    }
}
