//! Wall: Sweep in the 3D view, as Revit's Place Wall Sweep: the wall under the cursor shows the sweep a click would add, at
//! the cursor's height on the face the cursor is on, halftone, following the cursor; a click adds it (one `wall_sweep`
//! command) and it draws solid as the wall's. The Options Bar picks the profile family and type, and Horizontal (Vertical
//! is not built yet).

use super::*;
use bimcraft_core::walls::sweeps::{self, SweepFace, WallSweep};
use bimcraft_core::walls::{self, Axis};
use egui::ComboBox;
use serde_json::Value;

/// The sweep a click in the 3D view would add: what `wall_sweep` would be given, and its triangles where it builds.
pub(crate) struct SweepAim {
    pub(crate) params: Value,
    pub(crate) tris: Vec<[P3; 3]>,
}

impl BimApp {
    /// The profile family and type the Wall: Sweep tool places: the one picked in the Options Bar while the project still has
    /// it, else its first profile's first type.
    pub(crate) fn sweep_profile(&self) -> Option<(String, String)> {
        let all = sweeps::profiles(&self.session.model);
        let picked = self.sweep_pick.as_ref().filter(|(f, t)| all.iter().any(|(name, types)| name == f && types.contains(t)));
        picked.cloned().or_else(|| all.into_iter().find_map(|(f, types)| types.into_iter().next().map(|t| (f, t))))
    }

    /// The Wall: Sweep tool's sweep at pixel `at` of the 3D view showing `base`; none while another tool is on. Off every
    /// wall the last one stays, so a click just off it still places it.
    pub(super) fn sweep_hover(&mut self, base: &Model, at: Option<(f64, f64)>) {
        if self.tool != Tool::WallSweep {
            self.orbit.sweep = None;
            return;
        }
        if let Some(aim) = at.and_then(|at| self.sweep_aim(base, at)) {
            self.orbit.sweep = Some(aim);
        }
    }

    /// What `wall_sweep` would be given for the wall under pixel `at`: the wall, its face on the cursor's side, the cursor's
    /// height over the wall's base (whole millimetres); with the sweep it would make. None off every straight, upright wall.
    fn sweep_aim(&self, base: &Model, at: (f64, f64)) -> Option<SweepAim> {
        let orbit = &self.orbit;
        let cam = orbit.camera?;
        let scene = orbit.scene.as_ref().map(|(_, s)| s.as_ref());
        let hit = orbit.picker.as_ref()?.surface(scene, &cam, at)?;
        let w = base.wall(hit.id)?;
        if w.arc != 0.0 || w.slant != 0.0 {
            return None;
        }
        let (profile, type_name) = self.sweep_profile()?;
        // The wall's left is its exterior, as a sweep's faces go.
        let exterior = Axis::of(w).project(P2(hit.at[0], hit.at[1])).1 >= walls::centre(base, w);
        let height = (hit.at[2] - base.base_z(w)).round();
        let face = if exterior { SweepFace::Exterior } else { SweepFace::Interior };
        let sweep = WallSweep {
            profile: profile.clone(),
            type_name: type_name.clone(),
            face,
            height,
            offset: 0.0,
            flip: false,
            material: String::new(),
            returns: Default::default(),
        };
        let params = json!({
            "walls": [hit.id], "profile": profile, "type": type_name, "height": height,
            "face": if exterior { "exterior" } else { "interior" },
        });
        Some(SweepAim { params, tris: sweeps::preview(base, hit.id, &sweep) })
    }

    /// The sweep a click would add, halftone, over the picture.
    pub(super) fn paint_sweep(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some(aim) = self.orbit.sweep.as_ref() else { return };
        let fill = Color32::from_rgba_unmultiplied(128, 128, 128, 110);
        for t in &aim.tris {
            let q = t.map(screen);
            if q.iter().all(|v| v.is_finite()) {
                p.add(egui::Shape::convex_polygon(q.to_vec(), fill, Stroke::NONE));
            }
        }
    }

    /// A click of Wall: Sweep in the 3D view: the sweep aimed at under the cursor, added. Says why where it can't be.
    pub(super) fn place_sweep_3d(&mut self) {
        if self.sweep_profile().is_none() {
            self.status = Status { text: t("Load or make a profile family first (Family Editor, category Profile).").into(), error: true };
            return;
        }
        let Some(aim) = self.orbit.sweep.take() else {
            self.status = Status { text: t("Click a straight wall to place the sweep on it.").into(), error: true };
            return;
        };
        self.run("wall_sweep", aim.params);
    }

    /// The triangles of the sweep a click would add.
    #[cfg(test)]
    pub(crate) fn sweep_ghost(&self) -> Option<&[[P3; 3]]> {
        self.orbit.sweep.as_ref().map(|a| a.tris.as_slice())
    }
}

impl BimApp {
    /// Wall: Sweep's Options Bar: the profile and its type, and Horizontal (Vertical comes later).
    pub(crate) fn sweep_options(&mut self, ui: &mut Ui) {
        let all = sweeps::profiles(&self.session.model);
        let now = self.sweep_profile();
        let l = ui.label(t("Profile:"));
        let shown = now.as_ref().map_or_else(|| t("none in the project").to_string(), |(f, ty)| format!("{f}: {ty}"));
        let c = ComboBox::from_id_salt("sweep-profile").selected_text(shown).width(220.0).show_ui(ui, |ui| {
            for (f, types) in &all {
                for ty in types {
                    let on = now.as_ref().is_some_and(|(a, b)| a == f && b == ty);
                    if ui.selectable_label(on, format!("{f}: {ty}")).clicked() {
                        self.sweep_pick = Some((f.clone(), ty.clone()));
                    }
                }
            }
        });
        c.response.labelled_by(l.id);
        ui.separator();
        ui.label(t("Placement:"));
        let _ = ui.selectable_label(true, t("Horizontal"));
        ui.add_enabled(false, egui::Button::selectable(false, t("Vertical")))
            .on_disabled_hover_text(t("Vertical sweeps aren't built yet."));
    }
}
