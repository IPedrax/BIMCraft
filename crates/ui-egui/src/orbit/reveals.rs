//! Wall: Reveal: a groove cut along a wall's face by a profile. In a 3D view, a section or an elevation the face under the
//! cursor shows the strip a click would cut, at the cursor's height (or the height typed in the Options Bar), and a click
//! cuts it (one `wall_reveal`); with walls selected first, a click on one of them cuts them all. A groove has no body of its
//! own, so in Modify its whole strip lights when the pointer is on it or within the usual pixels of an edge, ahead of its
//! wall; a click then selects it, with its own Properties, and Delete takes it off, never the wall.

use super::*;
use bimcraft_core::walls::sweeps::reveals::{self, WallReveal};
use bimcraft_core::walls::sweeps::{self, SweepFace};
use bimcraft_core::walls::{self, Axis};
use egui::ComboBox;
use serde_json::Value;

/// Said in a view the tool can't place in: a note when it starts or arrives there, an error at a click.
pub(crate) const REVEAL_ELSEWHERE: &str = msg!("Wall: Reveal places in a 3D view, a section or an elevation. Open one to go on.");

/// The reveal a click would cut: what `wall_reveal` would be given, the walls it names, its strip on each, and its origin's
/// height in the model (none for a vertical one).
pub(crate) struct RevealAim {
    pub(crate) params: Value,
    strip: Vec<[P3; 3]>,
    z: Option<f64>,
    /// Of the walls selected, how many can't take it, the first of them and why.
    left: Option<(usize, Id, String)>,
    /// The wall under the pointer and why it can't take it, if it can't.
    why: Option<(Id, String)>,
    /// Whether that is because it has this very groove already.
    twice: bool,
    /// The wall whose groove it lines up with, where that is what set its height.
    level: Option<Id>,
    /// Where the pointer is on the face, and the height (or the distance along the wall) shown there.
    at: P3,
    label: String,
}

/// What the Wall: Reveal tool and the reveal picked remember.
#[derive(Default)]
pub(crate) struct RevealUi {
    /// The profile family and type picked in the Options Bar; none, the project's starter groove.
    pick: Option<(String, String)>,
    vertical: bool,
    /// The height typed in the Options Bar, as typed and in mm over each wall's base; none, the cursor's.
    height_text: String,
    height: Option<f64>,
    /// The height in the model of the last one placed, which the next ones keep until Restart, so their corners meet; on a wall
    /// that has that groove already the next is at the cursor's.
    lock: Option<f64>,
    pub(crate) aim: Option<RevealAim>,
    /// The reveal selected: its wall (the selection) and its index in the wall's reveals.
    pub(crate) sel: Option<(Id, usize)>,
    /// The one under the pointer in Modify, and the one Tab went on from, to its wall.
    pub(super) hot: Option<(Id, usize)>,
    pub(super) passed: Option<(Id, usize)>,
    under: Option<(Id, usize)>,
}

impl RevealUi {
    /// Modify's reveal under the pointer, where the pointer is on wall `hovered`: what lights in the wall's place and a click
    /// takes, till Tab goes on to the wall ([`Self::tab`]).
    pub(super) fn light(&mut self, hovered: Option<Id>, modify: bool) -> Option<Id> {
        let on = self.under.filter(|(id, _)| modify && hovered == Some(*id));
        if self.passed != on {
            self.passed = None;
        }
        self.hot = on.filter(|_| self.passed.is_none());
        self.hot.map(|(id, _)| id)
    }

    /// Tab was pressed: with a reveal lit it goes on to its wall, before anything else there. Whether it did.
    pub(crate) fn tab(&mut self) -> bool {
        let lit = self.hot.take();
        self.passed = lit.or(self.passed);
        lit.is_some()
    }

    /// The tool ended, or began again: the next run starts at the cursor's height, whatever this one held or was typed.
    pub(crate) fn finish(&mut self) {
        (self.aim, self.lock, self.height) = (None, None, None);
        self.height_text.clear();
    }
}

impl BimApp {
    /// The profile and type Wall: Reveal cuts: the one picked while the project has it, else the starter groove.
    fn reveal_profile(&self) -> (String, String) {
        let m = &self.session.model;
        let has = |(f, t): &&(String, String)| m.families.get(f).is_some_and(|x| x.is_profile() && x.types.contains_key(t));
        self.reveal.pick.as_ref().filter(has).cloned().unwrap_or_else(|| {
            let (f, t, _) = reveals::starter(m);
            (f, t.to_string())
        })
    }

    /// The tool's look, and Modify's, at what is under pixel `at` of the 3D view showing `base`.
    pub(super) fn reveal_hover(&mut self, base: &Model, at: Option<(f64, f64)>) {
        // Another pane has the pointer: what it found stands.
        if self.passive {
            return;
        }
        let hit = at.filter(|_| matches!(self.tool, Tool::WallReveal | Tool::Modify)).and_then(|at| {
            let cam = self.orbit.camera?;
            let scene = self.orbit.scene.as_ref().map(|(_, s)| s.as_ref());
            let hit = self.orbit.picker.as_ref()?.surface(scene, &cam, at)?;
            // The usual pixels' reach, in mm where the pointer is.
            let (a, b) = (cam.project(hit.at), cam.project([hit.at[0], hit.at[1], hit.at[2] + 100.0]));
            let px = f64::hypot(b.0 - a.0, b.1 - a.1) / 100.0;
            Some((hit, if px > 1e-6 { (f64::from(crate::canvas::PICK) / px).min(500.0) } else { 0.0 }, crate::canvas::SNAP / px.max(1e-6)))
        });
        self.reveal.under = hit
            .as_ref()
            .filter(|_| self.tool == Tool::Modify)
            .and_then(|(h, tol, _)| Some((h.id, reveals::which(base, h.id, h.at, *tol)?)));
        if self.tool != Tool::WallReveal {
            return;
        }
        self.reveal.aim = hit.and_then(|(h, _, reach)| {
            let w = base.wall(h.id)?;
            let exterior = Axis::of(w).project(P2(h.at[0], h.at[1])).1 >= walls::centre(base, w);
            let look = self.orbit.look(base);
            self.reveal_aim_on(base, h.id, h.at, exterior, reach, &|w| look.shows(w))
        });
    }

    /// The tool in a section or an elevation: the face the ray from `a` through `b` meets first of the walls
    /// `under` the cursor, a snap's pixels `reach` mm, in a view that draws the walls `shown`.
    pub(crate) fn reveal_hover_ray(
        &mut self,
        base: &Model,
        ray: Option<(P3, P3)>,
        reach: f64,
        under: &dyn Fn(Id) -> bool,
        shown: &dyn Fn(Id) -> bool,
    ) {
        let hit = ray.and_then(|(a, b)| sweeps::wall_on_ray(base, a, b, under));
        self.reveal.aim = hit.and_then(|(id, at, exterior)| self.reveal_aim_on(base, id, at, exterior, reach, shown));
    }

    /// Modify in a section or an elevation, the pointer on wall `hovered`: the reveal the ray from `a` through `b` meets on it,
    /// within `tol` mm, lights in the wall's place, whose id this gives.
    pub(crate) fn reveal_light_ray(&mut self, base: &Model, hovered: Option<Id>, ray: Option<(P3, P3)>, tol: f64) -> Option<Id> {
        let wall = hovered.filter(|id| base.wall(*id).is_some_and(|w| !w.reveals.is_empty()));
        self.reveal.under = wall.zip(ray).and_then(|(wall, (a, b))| {
            let (id, at, _) = sweeps::wall_on_ray(base, a, b, &|w| w == wall)?;
            Some((id, reveals::which(base, id, at, tol)?))
        });
        self.reveal.light(hovered, true)
    }

    /// What a click at `at` on wall `id`'s exterior or interior face would cut, where a snap's pixels are `reach` mm and the
    /// view draws the walls `shown`.
    fn reveal_aim_on(&self, base: &Model, id: Id, at: P3, exterior: bool, reach: f64, shown: &dyn Fn(Id) -> bool) -> Option<RevealAim> {
        let w = base.wall(id)?;
        if w.slant != 0.0 || bimcraft_core::curtain::pattern(base, w).is_some() {
            return None;
        }
        let (profile, type_name) = self.reveal_profile();
        let axis = Axis::of(w);
        let step = reveals::step(base, reach);
        let round = |mm: f64| (mm / step).round() * step;
        let along = round(axis.project(P2(at[0], at[1])).0).clamp(0.0, axis.length());
        let base_z = base.base_z(w);
        let vertical = self.reveal.vertical;
        let groove = |height: f64| WallReveal {
            face: if exterior { SweepFace::Exterior } else { SweepFace::Interior },
            height: if vertical { 0.0 } else { height },
            vertical,
            along: if vertical { along } else { 0.0 },
            ..WallReveal::named(&profile, &type_name)
        };
        // The cursor's height: on this very groove, where a click would cut one beside it by a hair, the groove's own; near
        // another wall's that this one can take, that one's.
        let cursor = || {
            let near = reach * f64::from(crate::canvas::PICK) / crate::canvas::SNAP;
            let on = reveals::which(base, id, at, near).and_then(|i| w.reveals.get(i)).filter(|o| o.same_place(&groove(o.height)));
            if let Some(o) = on {
                return (o.height, None);
            }
            let level = reveals::level_with(base, id, at[2], reach, shown).map(|(o, z)| (z - base_z, Some(o)));
            level.filter(|(h, _)| reveals::refusal(base, id, &groove(*h)).is_none()).unwrap_or_else(|| (round(at[2] - base_z), None))
        };
        // The run goes on at the last one's height, till this wall has a groove there.
        let there = |z: &f64| w.reveals.iter().any(|o| !o.vertical && o.face == groove(*z).face && (o.height - z).abs() <= TOL);
        let last = self.reveal.lock.map(|z| z - base_z).filter(|z| !there(z));
        let (height, level) = match self.reveal.height.or(last) {
            _ if vertical => (0.0, None),
            Some(held) => (held, None),
            None => cursor(),
        };
        let reveal = groove(height);
        // With this wall one of several selected, every one of them that can take it. This one stays, so that a click on it says
        // why it can't.
        let (mut on, mut left) = (vec![id], None);
        if !vertical && self.selection.contains(&id) {
            for (o, wall) in self.selection.iter().filter(|o| **o != id).filter_map(|o| Some((*o, base.wall(*o)?))) {
                let why = if (base.base_z(wall) - base_z).abs() > TOL {
                    Some(t("it stands on another base").to_string())
                } else {
                    reveals::refusal(base, o, &reveal)
                };
                match why {
                    None => on.push(o),
                    Some(why) => left = left.map_or(Some((1, o, why)), |(n, first, said)| Some((n + 1, first, said))),
                }
            }
        }
        let mut params = json!({"walls": on, "face": if exterior { "exterior" } else { "interior" }});
        if base.families.contains_key(&profile) {
            (params["profile"], params["type"]) = (json!(profile), json!(type_name));
        }
        if vertical {
            (params["vertical"], params["along"]) = (json!(true), json!(along));
        } else {
            params["height"] = json!(height);
        }
        let why = reveals::refusal(base, id, &reveal);
        let twice = w.reveals.iter().any(|o| o.same_place(&reveal));
        let cut = reveals::reach_of(base, &profile, &type_name).filter(|_| why.is_none());
        let strip = cut.map_or_else(Vec::new, |r| on.iter().flat_map(|o| reveals::strip(base, *o, &reveal, r)).collect());
        let label = base.with_unit(if vertical { along } else { height });
        Some(RevealAim {
            params,
            strip,
            z: (!vertical).then_some(base_z + height),
            left,
            why: why.map(|why| (id, why)),
            twice,
            level,
            at,
            label,
        })
    }

    /// The strip a click would cut, or the one under the pointer and the one selected, over the picture.
    pub(crate) fn paint_reveal(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let tint = |c: Color32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 170);
        let pal = crate::style::canvas_pal();
        if let Some(aim) = &self.reveal.aim {
            paint_strip(p, &aim.strip, screen, tint(pal.hover), pal.panel);
            let at = screen(aim.at);
            // Where a click can't cut, the height still says which one was held or typed.
            if at.is_finite() {
                let ink = if aim.strip.is_empty() { pal.muted } else { pal.text };
                let label = match aim.level {
                    Some(wall) => tf("{} · level with Wall {}", &[&aim.label, &wall.to_string()]),
                    None => aim.label.clone(),
                };
                let text = p.layout_no_wrap(label, egui::FontId::proportional(12.0), ink);
                let place = egui::Rect::from_min_size(at + egui::vec2(18.0, 14.0), text.size()).expand2(egui::vec2(5.0, 3.0));
                p.rect_filled(place, 4.0, pal.panel);
                p.galley(place.min + egui::vec2(5.0, 3.0), text, ink);
            }
        }
        let m = &self.session.model;
        let lit = [(self.reveal.hot.filter(|h| Some(*h) != self.reveal.sel), pal.hover), (self.reveal.sel, pal.accent)];
        for (which, color) in lit {
            if let Some((id, i)) = which
                && let Some(r) = m.wall(id).and_then(|w| w.reveals.get(i))
                && let Some(reach) = reveals::reach_of(m, &r.profile, &r.type_name)
            {
                paint_strip(p, &reveals::strip(m, id, r, reach), screen, tint(color), pal.panel);
            }
        }
    }

    /// A click of Wall: Reveal: the groove aimed at, cut. Off every wall the tool ends.
    pub(crate) fn place_reveal(&mut self) {
        let Some(aim) = self.reveal.aim.take() else {
            self.set_tool(Tool::Modify);
            return;
        };
        if aim.twice {
            // Nothing went wrong: a note, not an error.
            let text = tf("This wall already has this reveal at {}.", &[&aim.label]);
            self.status = Status { text, error: false, folders: Vec::new() };
            return;
        }
        if let Some((wall, why)) = aim.why {
            let text = tf("Wall {} can't take the groove there: {}", &[&wall.to_string(), &why]);
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        let before = self.session.history().len();
        let cut = aim.params["walls"].as_array().map_or(0, Vec::len);
        self.run("wall_reveal", aim.params);
        if self.session.history().len() > before {
            self.reveal.lock = aim.z.or(self.reveal.lock);
            if let Some((n, wall, why)) = aim.left {
                let (cut, all, wall) = (cut.to_string(), (cut + n).to_string(), wall.to_string());
                let text = tf("Cut in {} of {} walls. Wall {} can't take it: {}", &[&cut, &all, &wall, &why]);
                self.status = Status { text, error: false, folders: Vec::new() };
            }
        }
    }

    /// A Modify click picked `picked`: the reveal under the pointer is selected with its wall, else none is.
    pub(crate) fn reveal_pick_up(&mut self, picked: &[Id]) {
        let free = self.reveal.passed.is_none() && self.sweep_sel.is_none();
        self.reveal.sel = self.reveal.under.filter(|(id, _)| free && picked == [*id] && self.selection == [*id]);
    }

    /// The profiles and types Wall: Reveal offers, the starter groove first.
    fn reveal_choices(model: &Model) -> Vec<(String, String)> {
        let (f, ty, _) = reveals::starter(model);
        let mut all = vec![(f, ty.to_string())];
        for c in bimcraft_core::family::profile::choices(model) {
            let c = (c.family, c.type_name);
            if !all.contains(&c) {
                all.push(c);
            }
        }
        all
    }

    /// Wall: Reveal's Options Bar: its profile and type, the starter groove first, and the height.
    pub(crate) fn reveal_options(&mut self, ui: &mut Ui) {
        let model = Arc::clone(&self.session.model);
        let all = Self::reveal_choices(&model);
        let now = self.reveal_profile();
        let label = |(f, ty): &(String, String)| format!("{f} : {ty}");
        let l = ui.label(t("Profile:"));
        let c = ComboBox::from_id_salt("reveal-profile").selected_text(label(&now)).width(160.0).truncate().show_ui(ui, |ui| {
            // Real profiles have long names: the list is as wide as they are, and the button says its own in full.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for one in &all {
                if ui.selectable_label(*one == now, label(one)).clicked() {
                    self.reveal.pick = Some(one.clone());
                }
            }
        });
        c.response.labelled_by(l.id).on_hover_text(label(&now));
        if self.reveal.vertical {
            return;
        }
        ui.separator();
        let l = ui.add(egui::Label::new(t("Height:")).selectable(false).sense(egui::Sense::click()));
        let hint = if self.reveal.lock.is_some() { t("As the last") } else { t("At cursor") };
        let edit = egui::TextEdit::singleline(&mut self.reveal.height_text).desired_width(80.0).hint_text(hint);
        let r = ui.add(edit).labelled_by(l.id);
        if l.clicked() {
            r.request_focus();
        }
        if r.changed() {
            self.reveal.height = model.units.parse(&self.reveal.height_text);
        }
        if r.lost_focus() && !self.reveal.height_text.trim().is_empty() {
            match self.reveal.height {
                Some(mm) => self.reveal.height_text = model.with_unit(mm),
                None => {
                    let text = tf("`{}` is not a length", &[self.reveal.height_text.trim()]);
                    self.status = Status { text, error: true, folders: Vec::new() };
                }
            }
        }
    }

    /// Place Wall Reveal's Placement panel: Horizontal, Vertical and Restart Wall Reveal.
    pub(crate) fn reveal_panels(&mut self, ui: &mut Ui) {
        if self.tool != Tool::WallReveal {
            return;
        }
        crate::ribbon::panel(ui, msg!("Placement"), |ui| {
            let tip = msg!("Horizontal: the groove runs along the wall at the cursor's height");
            if crate::big_button(ui, Icon::WallReveal, msg!("Horizontal"), !self.reveal.vertical, tip).clicked() {
                self.reveal.vertical = false;
            }
            let tip = msg!("Vertical: the groove runs up the wall from its base to its top where the cursor is");
            if crate::big_button(ui, Icon::RevealVertical, msg!("Vertical"), self.reveal.vertical, tip).clicked() {
                (self.reveal.vertical, self.reveal.lock) = (true, None);
            }
            let tip = msg!(
                "Restart Wall Reveal: the next click starts a new groove at the cursor's height, rather than going on at the last one's"
            );
            if crate::big_button(ui, Icon::RevealRestart, msg!("Restart Wall Reveal"), false, tip).clicked() {
                self.reveal.finish();
            }
        });
    }

    /// What the status bar calls the reveal under the pointer, or the one selected while the pointer is on nothing else.
    pub(crate) fn reveal_label(&self) -> Option<String> {
        let m = &self.session.model;
        let alone = || self.reveal.sel.filter(|_| self.project_tab.label(m).is_none());
        let (id, i) = self.reveal.hot.or_else(alone)?;
        let r = m.wall(id)?.reveals.get(i)?;
        Some(tf("Wall Reveal · {} : {}, in Wall {}", &[&r.profile, &r.type_name, &id.to_string()]))
    }

    /// Properties while Wall: Reveal places: the profile the next click cuts, to pick and edit, and where it would go.
    fn reveal_new_properties(&mut self, ui: &mut Ui) {
        let model = Arc::clone(&self.session.model);
        let all = Self::reveal_choices(&model);
        let label = |(f, ty): &(String, String)| format!("{f} : {ty}");
        let options: Vec<String> = all.iter().map(label).collect();
        let now = self.reveal_profile();
        if let Some(picked) = crate::properties::selector_card(ui, Icon::WallReveal, t("Wall Reveal"), &label(&now), &options) {
            self.reveal.pick = all.iter().find(|one| label(one) == picked).cloned();
        }
        ui.horizontal(|ui| {
            ui.label(t("New Wall Reveal"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // The starter groove is a family once the first click has cut it.
                let made = model.families.contains_key(&now.0);
                if ui.add_enabled(made, egui::Button::new(t("Edit Type"))).clicked() {
                    let (f, ty) = now.clone();
                    self.family_dialog = Some(crate::properties::FamilyDialog::new(&model, f, ty, Vec::new(), self.show_units));
                }
            });
        });
        ui.add_space(4.0);
        crate::properties::group_header(ui, t("Constraints"), true);
        crate::properties::grid(ui, "reveal-new", |ui| {
            let name = if self.reveal.vertical { t("Distance Along Wall") } else { t("Offset From Level") };
            let label = ui.label(name);
            let mut value = self.reveal.aim.as_ref().map(|a| a.label.clone()).unwrap_or_default();
            ui.add_enabled(false, egui::TextEdit::singleline(&mut value).desired_width(f32::INFINITY)).labelled_by(label.id);
            ui.end_row();
        });
    }

    /// The selected reveal's Properties, laid out as a wall sweep's; each change one `wall_reveal_set`. While Wall: Reveal
    /// places, the new one's. False while there is neither.
    pub(crate) fn reveal_properties(&mut self, ui: &mut Ui) -> bool {
        if self.tool == Tool::WallReveal {
            self.reveal_new_properties(ui);
            return true;
        }
        let Some((wall, n)) = self.reveal.sel else { return false };
        let model = Arc::clone(&self.session.model);
        let Some(w) = model.wall(wall) else { return false };
        let Some(r) = w.reveals.get(n) else { return false };
        let show_units = self.show_units;
        let length_text = |mm: f64| crate::properties::length_text(&model, mm, show_units);
        let mut change: Option<Value> = None;
        let label = |f: &str, ty: &str| format!("{f} : {ty}");
        let profiles: Vec<(String, String)> =
            bimcraft_core::family::profile::choices(&model).into_iter().map(|c| (c.family, c.type_name)).collect();
        let options: Vec<String> = profiles.iter().map(|(f, ty)| label(f, ty)).collect();
        let now = label(&r.profile, &r.type_name);
        if let Some(picked) = crate::properties::selector_card(ui, Icon::WallReveal, t("Wall Reveal"), &now, &options)
            && let Some((f, ty)) = profiles.iter().find(|(f, ty)| label(f, ty) == picked)
        {
            change = Some(json!({"profile": f, "type": ty}));
        }
        ui.horizontal(|ui| {
            ui.label(tf("Wall Reveals ({})", &["1"]));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Its type is its profile family's: Edit Type edits that.
                if ui.button(t("Edit Type")).clicked() {
                    let (f, ty) = (r.profile.clone(), r.type_name.clone());
                    self.family_dialog = Some(crate::properties::FamilyDialog::new(&model, f, ty, Vec::new(), show_units));
                }
            });
        });
        ui.add_space(4.0);
        let read_only = |ui: &mut Ui, name: &str, value: String| {
            let label = ui.label(name);
            ui.add_enabled(false, egui::TextEdit::singleline(&mut value.clone()).desired_width(f32::INFINITY)).labelled_by(label.id);
            ui.end_row();
        };
        crate::properties::group_header(ui, t("Constraints"), true);
        crate::properties::grid(ui, ("reveal-constraints", wall, n), |ui| {
            read_only(ui, t("Level"), model.level(w.level).map(|l| l.name.clone()).unwrap_or_default());
            let rows: &[(&str, &str, f64)] = if r.vertical {
                &[("along", t("Distance Along Wall"), r.along)]
            } else {
                &[
                    ("height", t("Offset From Level"), r.height),
                    ("start_offset", t("Start Offset"), r.start_offset),
                    ("end_offset", t("End Offset"), r.end_offset),
                ]
            };
            for (key, name, value) in rows {
                let label = ui.label(*name);
                if let Some(typed) = self.field(ui, wall, &format!("reveal-{n}-{key}"), length_text(*value), label.id, "") {
                    match model.units.parse(&typed) {
                        Some(v) => change = Some(json!({*key: v})),
                        None => {
                            self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() }
                        }
                    }
                }
                ui.end_row();
            }
            let label = ui.label(t("Face"));
            let faces = [t("Exterior").to_string(), t("Interior").to_string()];
            let now = if r.face == SweepFace::Exterior { &faces[0] } else { &faces[1] };
            if let Some(picked) = crate::properties::combo(ui, (wall, "reveal-face"), label.id, now, &faces) {
                change = Some(json!({"face": if picked == faces[0] { "exterior" } else { "interior" }}));
            }
            ui.end_row();
        });
        crate::properties::group_header(ui, t("Dimensions"), true);
        let length = reveals::length(&model, wall, r).unwrap_or(0.0);
        crate::properties::grid(ui, ("reveal-dimensions", wall, n), |ui| read_only(ui, t("Length"), length_text(length)));
        crate::properties::group_header(ui, t("Identity Data"), true);
        crate::properties::grid(ui, ("reveal-identity", wall, n), |ui| {
            for (key, name, value) in [("comments", t("Comments"), &r.comments), ("mark", t("Mark"), &r.mark)] {
                let label = ui.label(name);
                if let Some(typed) = self.field(ui, wall, &format!("reveal-{n}-{key}"), value.clone(), label.id, "") {
                    change = Some(json!({key: typed}));
                }
                ui.end_row();
            }
        });
        if let Some(Value::Object(mut p)) = change {
            p.insert("wall".into(), json!(wall));
            p.insert("reveal".into(), json!(n));
            self.run("wall_reveal_set", Value::Object(p));
            // The same one stays selected: its index doesn't move.
            self.reveal.sel = Some((wall, n));
        }
        true
    }

    /// The strip a click would cut now, the reveal lit under the pointer and the height typed, for the tests.
    #[cfg(test)]
    pub(crate) fn reveal_strip(&self) -> usize {
        self.reveal.aim.as_ref().map_or(0, |a| a.strip.len())
    }

    /// The wall whose groove the next one lines up with.
    #[cfg(test)]
    pub(crate) fn reveal_level(&self) -> Option<Id> {
        self.reveal.aim.as_ref()?.level
    }

    #[cfg(test)]
    pub(crate) fn reveal_lit(&self) -> Option<(Id, usize)> {
        self.reveal.hot
    }
}

/// A strip laid over the picture in `tint`, edged in `halo` so that it shows on a wall lit as selected too: only the
/// triangles on screen or near it.
fn paint_strip(p: &egui::Painter, tris: &[[P3; 3]], screen: &dyn Fn(P3) -> Pos2, tint: Color32, halo: Color32) {
    let near = p.clip_rect().expand(p.clip_rect().size().max_elem().max(1.0) * 4.0);
    let mut mesh = egui::Mesh::default();
    let mut edges = Vec::new();
    // A strip narrower than a line is still seen: its two long edges are drawn as lines too.
    for t in tris.iter().take(sweeps::MAX_SWEEP_TRIANGLES) {
        let q = t.map(screen);
        if q.iter().all(|v| v.is_finite() && near.contains(*v)) {
            let base = mesh.vertices.len() as u32;
            for v in q {
                mesh.colored_vertex(v, tint);
            }
            mesh.add_triangle(base, base + 1, base + 2);
            let long = if q[0].distance(q[1]) >= q[1].distance(q[2]) { [q[0], q[1]] } else { [q[1], q[2]] };
            edges.push(long);
        }
    }
    for edge in &edges {
        p.line_segment(*edge, Stroke::new(5.0, halo));
    }
    if !mesh.is_empty() {
        p.add(egui::Shape::mesh(mesh));
    }
    for edge in edges {
        p.line_segment(edge, Stroke::new(1.5, tint));
    }
}
