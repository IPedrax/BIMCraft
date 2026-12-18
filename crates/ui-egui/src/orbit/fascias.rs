//! Roof: Fascia in the 3D view, as Revit's Place Fascia: the level eave under the cursor lights, with the fascia a click would
//! add shown halftone under the deck, mitred with what is there; a click adds it, and a click on an eave that has it already
//! takes it off (Revit's Add/Remove Segments). The eaves a click adds join the roof's fascia of the same profile, so one
//! fascia runs round a roof; they mitre with any other of the same profile whose origin meets theirs (`fascia.rs`, in the
//! core). The Options Bar picks the profile family and type, and whether its origin is at the roof edge's underside or top.

use super::*;
use bimcraft_core::fascia::{self, Fascia, FasciaAt};
use bimcraft_core::walls::sweeps;
use egui::ComboBox;
use serde_json::Value;

/// How near the eave's line, in pixels, the cursor must be to pick it.
const REACH: f64 = 10.0;

/// The eave a click would give or take a fascia: the roof, its edge, the eave's line, the command and what it is given, and the
/// fascia's triangles when it adds one.
pub(crate) struct FasciaAim {
    pub(crate) roof: Id,
    pub(crate) edge: usize,
    pub(crate) line: [P3; 2],
    pub(crate) command: &'static str,
    pub(crate) params: Value,
    pub(crate) removing: bool,
    pub(crate) tris: Vec<[P3; 3]>,
}

impl BimApp {
    /// The profile family and type Roof: Fascia places: the one picked in the Options Bar while the project still has it,
    /// else its first profile's first type.
    pub(crate) fn fascia_profile(&self) -> Option<(String, String)> {
        let all = sweeps::profiles(&self.session.model);
        let picked = self.fascia_pick.as_ref().filter(|(f, t)| all.iter().any(|(name, types)| name == f && types.contains(t)));
        picked.cloned().or_else(|| all.into_iter().find_map(|(f, types)| types.into_iter().next().map(|t| (f, t))))
    }

    fn fascia_at(&self) -> FasciaAt {
        if self.fascia_top { FasciaAt::Top } else { FasciaAt::Bottom }
    }

    /// Roof: Fascia's aim at pixel `at` of the 3D view showing `base`; none while another tool is on or off every eave.
    pub(super) fn fascia_hover(&mut self, base: &Model, at: Option<(f64, f64)>) {
        if self.tool != Tool::Fascia {
            self.orbit.fascia = None;
            return;
        }
        let cam = self.orbit.camera;
        self.orbit.fascia = at.zip(cam).and_then(|(at, cam)| {
            let (roof, edge) = fascia::eave_at(base, &cam, at, REACH, &|_| true)?;
            self.fascia_aim(base, roof, edge)
        });
    }

    /// What a click on eave `edge` of roof `roof` would run: a fascia of the picked profile added there, or the eave added to
    /// the roof's fascia of that profile, or taken off it where it has the eave already.
    fn fascia_aim(&self, base: &Model, roof: Id, edge: usize) -> Option<FasciaAim> {
        let Some(Element::Roof(r)) = base.elements.get(roof) else { return None };
        let (profile, type_name) = self.fascia_profile()?;
        let at = self.fascia_at();
        let line = fascia::eave_line(base, roof, edge, at)?;
        let probe = Fascia {
            id: 0,
            guid: Default::default(),
            profile: profile.clone(),
            type_name: type_name.clone(),
            edges: vec![edge],
            horizontal: 0.0,
            vertical: 0.0,
            at,
            flip: false,
            material: String::new(),
        };
        // The roof's own fascia of this profile, as the tool places it: what a click adds to or takes from.
        let own = r.fascias.iter().position(|f| {
            f.profile == profile
                && f.type_name == type_name
                && f.at == at
                && f.horizontal == 0.0
                && f.vertical == 0.0
                && !f.flip
                && f.material.is_empty()
        });
        let at_word = if self.fascia_top { "top" } else { "bottom" };
        let (command, params, removing) = match own.and_then(|j| r.fascias.get(j).map(|f| (j, f))) {
            Some((j, f)) if f.edges.contains(&edge) && f.edges.len() == 1 => ("fascia_remove", json!({"roof": roof, "fascia": j}), true),
            Some((j, f)) if f.edges.contains(&edge) => {
                let edges: Vec<usize> = f.edges.iter().copied().filter(|k| *k != edge).collect();
                ("fascia_modify", json!({"roof": roof, "fascia": j, "edges": edges}), true)
            }
            Some((j, f)) => {
                let mut edges = f.edges.clone();
                edges.push(edge);
                ("fascia_modify", json!({"roof": roof, "fascia": j, "edges": edges}), false)
            }
            None => (
                "fascia",
                json!({"roof": roof, "edges": [edge], "profile": profile, "type": type_name, "at": at_word}),
                false,
            ),
        };
        let tris = if removing { Vec::new() } else { fascia::preview(base, roof, &probe) };
        Some(FasciaAim { roof, edge, line, command, params, removing, tris })
    }

    /// The eave under the cursor lit, and the fascia a click would add, halftone, over the picture.
    pub(crate) fn paint_fascia(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some(aim) = self.orbit.fascia.as_ref() else { return };
        let fill = Color32::from_rgba_unmultiplied(128, 128, 128, 110);
        for t in &aim.tris {
            let q = t.map(screen);
            if q.iter().all(|v| v.is_finite()) {
                p.add(egui::Shape::convex_polygon(q.to_vec(), fill, Stroke::NONE));
            }
        }
        let [a, b] = aim.line.map(screen);
        if a.is_finite() && b.is_finite() {
            // Taking off is the danger colour; adding, the accent.
            let ink = if aim.removing { pal().error } else { pal().accent };
            p.line_segment([a, b], Stroke::new(3.0, ink));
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
        let _ = (aim.roof, aim.edge);
        self.run(aim.command, aim.params);
    }

    /// The fascia a click would add, its triangles, and whether the click would take one off instead.
    #[cfg(test)]
    pub(crate) fn fascia_ghost(&self) -> Option<(&[[P3; 3]], bool)> {
        self.orbit.fascia.as_ref().map(|a| (a.tris.as_slice(), a.removing))
    }

    /// Roof: Fascia's Options Bar: the profile and its type, and where on the eave's edge its origin sits.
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
        ui.separator();
        ui.label(t("Origin:"));
        if ui.selectable_label(!self.fascia_top, t("Under Deck")).clicked() {
            self.fascia_top = false;
        }
        if ui.selectable_label(self.fascia_top, t("Top of Roof")).clicked() {
            self.fascia_top = true;
        }
    }
}
