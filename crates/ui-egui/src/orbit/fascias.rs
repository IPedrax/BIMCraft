//! Roof: Fascia in the 3D view, as Revit's Place Fascia: the line of a level eave under the cursor lights along the whole
//! eave in the pre-selection colour, the line being the roof's underside or its top (Revit's two edges of an eave),
//! whichever is nearest; a click hangs a fascia from it, and a click on an eave that has it already takes it off
//! (Revit's Add/Remove Segments), lit in the error colour. The first click starts a fascia and the clicks after it go on with it on that
//! roof, until Restart Fascia (the Placement panel) starts another; fascias mitre with any other of the same profile whose
//! origin meets theirs (`fascia.rs`, in the core). The Options Bar picks the profile family and type.

use super::*;
use bimcraft_core::fascia::{self, Fascia, FasciaAt};
use bimcraft_core::walls::sweeps;
use egui::ComboBox;
use serde_json::Value;

/// How near the eave's line, in pixels, the cursor must be to pick it.
const REACH: f64 = 10.0;

/// The eave a click would give or take a fascia: the roof, its edge, the line on it, the command and what it is given.
pub(crate) struct FasciaAim {
    pub(crate) roof: Id,
    pub(crate) edge: usize,
    pub(crate) at: FasciaAt,
    pub(crate) line: [P3; 2],
    pub(crate) command: &'static str,
    pub(crate) params: Value,
    pub(crate) removing: bool,
}

impl BimApp {
    /// The profile family and type Roof: Fascia places: the one picked in the Options Bar while the project still has it,
    /// else its first profile's first type.
    pub(crate) fn fascia_profile(&self) -> Option<(String, String)> {
        let all = sweeps::profiles(&self.session.model);
        let picked = self.fascia_pick.as_ref().filter(|(f, t)| all.iter().any(|(name, types)| name == f && types.contains(t)));
        picked.cloned().or_else(|| all.into_iter().find_map(|(f, types)| types.into_iter().next().map(|t| (f, t))))
    }

    /// Roof: Fascia's aim at pixel `at` of the 3D view showing `base`; none while another tool is on or off every eave.
    pub(super) fn fascia_hover(&mut self, base: &Model, at: Option<(f64, f64)>) {
        if self.tool != Tool::Fascia {
            self.orbit.fascia = None;
            self.fascia_current = None;
            return;
        }
        let cam = self.orbit.camera;
        self.orbit.fascia = at.zip(cam).and_then(|(at, cam)| {
            let (roof, edge, line) = fascia::eave_at(base, &cam, at, REACH, &|_| true)?;
            self.fascia_aim(base, roof, edge, line)
        });
    }

    /// What a click on line `at` of eave `edge` of roof `roof` would run: the eave taken off the fascia of the picked
    /// profile on that line that has it, or added to the fascia the clicks go on with, or a new fascia of the picked
    /// profile there.
    fn fascia_aim(&self, base: &Model, roof: Id, edge: usize, at: FasciaAt) -> Option<FasciaAim> {
        let Some(Element::Roof(r)) = base.elements.get(roof) else { return None };
        let (profile, type_name) = self.fascia_profile()?;
        let line = fascia::eave_line(base, roof, edge, at)?;
        let this_profile = |f: &Fascia| f.profile == profile && f.type_name == type_name && f.at == at;
        // A fascia of this profile with the eave already: a click takes it off. Else the one the clicks go on with, on this
        // roof: a click adds the eave to it.
        let has = r.fascias.iter().position(|f| this_profile(f) && f.edges.contains(&edge));
        let current = self
            .fascia_current
            .filter(|(id, _)| *id == roof)
            .and_then(|(_, g)| r.fascias.iter().position(|f| f.guid == g && this_profile(f)));
        let (command, params, removing) = match (has, current.and_then(|j| r.fascias.get(j).map(|f| (j, f)))) {
            (Some(j), _) => match r.fascias.get(j) {
                Some(f) if f.edges.len() > 1 => {
                    let edges: Vec<usize> = f.edges.iter().copied().filter(|k| *k != edge).collect();
                    ("fascia_modify", json!({"roof": roof, "fascia": j, "edges": edges}), true)
                }
                _ => ("fascia_remove", json!({"roof": roof, "fascia": j}), true),
            },
            (None, Some((j, f))) => {
                let mut edges = f.edges.clone();
                edges.push(edge);
                ("fascia_modify", json!({"roof": roof, "fascia": j, "edges": edges}), false)
            }
            (None, None) => {
                let at = serde_json::to_value(at).unwrap_or(Value::Null);
                ("fascia", json!({"roof": roof, "edges": [edge], "profile": profile, "type": type_name, "at": at}), false)
            }
        };
        Some(FasciaAim { roof, edge, at, line, command, params, removing })
    }

    /// The eave's line under the cursor lit along the whole eave, as Revit lights what a click would pick: in the
    /// pre-selection colour, or the error colour where the click takes a fascia off.
    pub(crate) fn paint_fascia(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some(aim) = self.orbit.fascia.as_ref() else { return };
        let [a, b] = aim.line.map(screen);
        if a.is_finite() && b.is_finite() {
            // The canvas's pre-selection colour, a 6 px strip with a translucent halo, as Roof: Gutter lights its edge.
            let ink = if aim.removing { canvas_pal().error } else { canvas_pal().hover };
            p.line_segment([a, b], Stroke::new(12.0, ink.gamma_multiply(0.3)));
            p.line_segment([a, b], Stroke::new(6.0, ink));
        }
    }

    /// A click of Roof: Fascia in the 3D view: the eave under the cursor given its fascia, or one it has taken off. Says why
    /// where it can't be.
    pub(crate) fn place_fascia_3d(&mut self) {
        if self.fascia_profile().is_none() {
            self.status = Status {
                text: t("Load or make a profile family first (Family Editor, category Profile).").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        let Some(aim) = self.orbit.fascia.take() else {
            self.status =
                Status { text: t("Click a roof's level eave to run the fascia along it.").into(), error: true, folders: Vec::new() };
            return;
        };
        let _ = (aim.edge, aim.at);
        let before = self.session.history().len();
        self.run(aim.command, aim.params);
        // A fascia just started is the one the clicks after go on with.
        if aim.command == "fascia"
            && self.session.history().len() > before
            && let Some(Element::Roof(r)) = self.session.model.elements.get(aim.roof)
            && let Some(f) = r.fascias.last()
        {
            self.fascia_current = Some((aim.roof, f.guid));
        }
    }

    /// Modify | Place Fascia's Placement panel while Roof: Fascia is on: Restart Fascia.
    pub(crate) fn fascia_panels(&mut self, ui: &mut Ui) {
        if self.tool != Tool::Fascia {
            return;
        }
        crate::ribbon::panel(ui, msg!("Placement"), |ui| {
            let tip = msg!("Restart Fascia: the next click starts a new fascia, rather than going on with the last one");
            if crate::big_button(ui, Icon::SweepRestart, msg!("Restart Fascia"), false, tip).clicked() {
                self.fascia_current = None;
            }
        });
    }

    /// The line a click would hang a fascia from (or take one off), lit, and whether it would take one off.
    #[cfg(test)]
    pub(crate) fn fascia_lit(&self) -> Option<([P3; 2], FasciaAt, bool)> {
        self.orbit.fascia.as_ref().map(|a| (a.line, a.at, a.removing))
    }

    /// Roof: Fascia's Options Bar: the profile and its type. Where on the eave's edge its origin sits is picked by pointing.
    pub(crate) fn fascia_options(&mut self, ui: &mut Ui) {
        let all = sweeps::profiles(&self.session.model);
        let now = self.fascia_profile();
        let l = ui.label(t("Profile:"));
        let shown = now.as_ref().map_or_else(|| t("none in the project").to_string(), |(f, ty)| format!("{f} : {ty}"));
        let c = ComboBox::from_id_salt("fascia-profile").selected_text(shown).width(160.0).show_ui(ui, |ui| {
            for (f, types) in &all {
                for ty in types {
                    let on = now.as_ref().is_some_and(|(a, b)| a == f && b == ty);
                    if ui.selectable_label(on, format!("{f} : {ty}")).clicked() {
                        self.fascia_pick = Some((f.clone(), ty.clone()));
                    }
                }
            }
        });
        c.response.labelled_by(l.id);
    }
}
