//! Wall: Sweep in the 3D view, as Revit's Place Wall Sweep: the wall under the cursor shows the sweep a click would add, at
//! the cursor's height on the face the cursor is on, halftone, following the cursor; a click adds it (one `wall_sweep`
//! command) and it draws solid as the wall's. The Options Bar picks the profile family and type, and Horizontal or Vertical:
//! a vertical one stands where the cursor is along the wall, from the wall's base to its top. In a section or an elevation
//! (`section.rs`) the face the cursor's ray meets first takes it the same way (`sweeps::wall_on_ray`).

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
    /// height over the wall's base (whole millimetres); with the sweep it would make.
    fn sweep_aim(&self, base: &Model, at: (f64, f64)) -> Option<SweepAim> {
        let orbit = &self.orbit;
        let cam = orbit.camera?;
        let scene = orbit.scene.as_ref().map(|(_, s)| s.as_ref());
        let hit = orbit.picker.as_ref()?.surface(scene, &cam, at)?;
        let w = base.wall(hit.id)?;
        // The wall's left is its exterior, as a sweep's faces go.
        let exterior = Axis::of(w).project(P2(hit.at[0], hit.at[1])).1 >= walls::centre(base, w);
        self.sweep_aim_on(base, hit.id, hit.at, exterior)
    }

    /// What `wall_sweep` would be given for wall `id` at `at` on its exterior or interior face, with the sweep it would make.
    fn sweep_aim_on(&self, base: &Model, id: Id, at: P3, exterior: bool) -> Option<SweepAim> {
        let w = base.wall(id)?;
        if w.slant != 0.0 {
            return None;
        }
        let hit = (id, at);
        let (profile, type_name) = self.sweep_profile()?;
        let axis = Axis::of(w);
        let along = axis.project(P2(at[0], at[1])).0.round().min(axis.length());
        let vertical = self.sweep_vertical;
        let height = (at[2] - base.base_z(w)).round();
        let side = if exterior { SweepFace::Exterior } else { SweepFace::Interior };
        let sweep = WallSweep {
            id: 0,
            guid: Default::default(),
            profile: profile.clone(),
            type_name: type_name.clone(),
            face: side,
            height: if vertical { 0.0 } else { height },
            offset: 0.0,
            flip: false,
            material: String::new(),
            returns: Default::default(),
            vertical,
            start_offset: 0.0,
            end_offset: 0.0,
            along: if vertical { along } else { 0.0 },
            comments: String::new(),
            mark: String::new(),
        };
        let face = if exterior { "exterior" } else { "interior" };
        let params = if vertical {
            json!({"walls": [hit.0], "profile": profile, "type": type_name, "vertical": true, "along": along, "face": face})
        } else {
            json!({"walls": [hit.0], "profile": profile, "type": type_name, "height": height, "face": face})
        };
        Some(SweepAim { params, tris: sweeps::preview(base, hit.0, &sweep) })
    }

    /// Wall: Sweep in a section or an elevation: the sweep on the face the ray from `a` through `b` (the cursor's, into the
    /// view) meets first. Off every wall the last one stays.
    pub(crate) fn sweep_hover_ray(&mut self, base: &Model, ray: Option<(P3, P3)>, shown: &dyn Fn(Id) -> bool) {
        if self.tool != Tool::WallSweep {
            self.orbit.sweep = None;
            return;
        }
        let hit = ray.and_then(|(a, b)| sweeps::wall_on_ray(base, a, b, shown));
        if let Some(aim) = hit.and_then(|(id, at, exterior)| self.sweep_aim_on(base, id, at, exterior)) {
            self.orbit.sweep = Some(aim);
        }
    }

    /// The sweep a click would add, halftone, over the picture.
    pub(crate) fn paint_sweep(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let Some(aim) = self.orbit.sweep.as_ref() else { return };
        p.add(ghost(aim.tris.iter().map(|t| t.map(screen))));
    }

    /// A click of Wall: Sweep in the 3D view: the sweep aimed at under the cursor, added. Says why where it can't be.
    pub(crate) fn place_sweep_3d(&mut self) {
        if self.sweep_profile().is_none() {
            self.status = Status {
                text: t("Load or make a profile family first (Family Editor, category Profile).").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        let Some(aim) = self.orbit.sweep.take() else {
            self.status = Status {
                text: t("Point to a wall: the sweep follows the cursor on the face it is on, halftone. Click to place it; Esc ends.")
                    .into(),
                error: true,
                folders: Vec::new(),
            };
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
    /// Wall: Sweep's Options Bar: the profile and its type, and Horizontal or Vertical.
    pub(crate) fn sweep_options(&mut self, ui: &mut Ui) {
        let all = sweeps::profiles(&self.session.model);
        let now = self.sweep_profile();
        let l = ui.label(t("Profile:"));
        let shown = now.as_ref().map_or_else(|| t("none in the project").to_string(), |(f, ty)| format!("{f} : {ty}"));
        let c = ComboBox::from_id_salt("sweep-profile").selected_text(shown).width(160.0).show_ui(ui, |ui| {
            for (f, types) in &all {
                for ty in types {
                    let on = now.as_ref().is_some_and(|(a, b)| a == f && b == ty);
                    if ui.selectable_label(on, format!("{f} : {ty}")).clicked() {
                        self.sweep_pick = Some((f.clone(), ty.clone()));
                    }
                }
            }
        });
        c.response.labelled_by(l.id);
        ui.separator();
        ui.label(t("Placement:"));
        if ui.selectable_label(!self.sweep_vertical, t("Horizontal")).clicked() {
            self.sweep_vertical = false;
        }
        if ui.selectable_label(self.sweep_vertical, t("Vertical")).clicked() {
            self.sweep_vertical = true;
        }
    }
}

/// The sweep to come, halftone, as one mesh. A polygon for each triangle would have its edges smoothed, which pushes the corners
/// of a thin one (a curved profile is full of them) far out of it, as stray lines over the picture.
fn ghost(tris: impl Iterator<Item = [Pos2; 3]>) -> egui::Shape {
    let fill = Color32::from_rgba_unmultiplied(128, 128, 128, 110);
    let mut mesh = egui::Mesh::default();
    for t in tris.filter(|t| t.iter().all(|v| v.is_finite())) {
        let i = mesh.vertices.len() as u32;
        for q in t {
            mesh.colored_vertex(q, fill);
        }
        mesh.add_triangle(i, i + 1, i + 2);
    }
    egui::Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_needle_of_a_curved_profile_paints_inside_itself() {
        // Triangles as thin as a round profile's are on screen, seen nearly edge on: a hair wide and 400 px long.
        let needles = [
            [Pos2::new(100.0, 100.0), Pos2::new(500.0, 100.2), Pos2::new(500.0, 100.25)],
            [Pos2::new(100.0, 200.0), Pos2::new(300.0, 200.01), Pos2::new(500.0, 200.0)],
        ];
        let shape = egui::epaint::ClippedShape::new(Rect::EVERYTHING, ghost(needles.into_iter()));
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
        let mut drawn = Rect::NOTHING;
        for p in ctx.tessellate(vec![shape], 1.0) {
            if let egui::epaint::Primitive::Mesh(mesh) = p.primitive {
                assert!(!mesh.vertices.is_empty());
                drawn = drawn.union(mesh.calc_bounds());
            }
        }
        assert!(
            drawn.is_positive() && Rect::from_min_max(Pos2::new(98.0, 98.0), Pos2::new(502.0, 202.0)).contains_rect(drawn),
            "{drawn:?}"
        );
    }
}
