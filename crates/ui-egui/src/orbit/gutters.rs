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

/// How near a gutter's surface, in mm, a point clicked on its roof must lie to be on it.
const ON_GUTTER: f64 = 5.0;

/// The type the tool places in a project with no gutter type, from the starters its first click brings (`gutter_starters`).
const FIRST_TYPE: &str = "Half Round 5 in";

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

/// The gutter of roof `hovered` under the pointer, where the pointer is on that roof now (`h.under`) and not on a fascia of
/// it, which comes first: what Modify lights and a click takes.
pub(super) fn hovered_gutter(m: &Model, hovered: Option<Id>, h: &sweep_edit::Hover) -> Option<(Id, usize)> {
    let (id, q) = h.under.filter(|(id, _)| hovered == Some(*id))?;
    if bimcraft_core::fascia::which(m, id, q, ON_GUTTER).is_some() {
        return None;
    }
    gutter::which(m, id, q, ON_GUTTER).map(|i| (id, i))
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
        let type_name = self.gutter_type().unwrap_or_else(|| FIRST_TYPE.into());
        self.orbit.gutter = at.zip(cam).and_then(|(at, cam)| {
            let (roof, edge, on, corner) = gutter::host_for(base, &cam, at, REACH, &|_| true, &type_name, self.gutter_current)?;
            self.gutter_aim(base, roof, edge, on, corner)
        });
        if self.orbit.gutter.as_ref().map(|a| a.line) != self.orbit.gutter_fresh {
            self.orbit.gutter_fresh = None;
        }
    }

    /// What a click on eave `edge` of roof `roof`, hanging `on` an edge (a fascia's `corner`), would run: the eave taken off
    /// the gutter of the picked type on that edge that has it, or added to the gutter the clicks go on with, or a new
    /// gutter of the picked type there.
    fn gutter_aim(&self, base: &Model, roof: Id, edge: usize, on: GutterOn, corner: Option<usize>) -> Option<GutterAim> {
        let Some(Element::Roof(r)) = base.elements.get(roof) else { return None };
        // With no type yet the edge lights all the same: the click brings the starter types (`place_gutter_3d`).
        let type_name = self.gutter_type().unwrap_or_else(|| FIRST_TYPE.into());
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
        // Just hung there: not at once in the colour of one to take off.
        if aim.removing && self.orbit.gutter_fresh.is_some() {
            return;
        }
        let [a, b] = aim.line.map(screen);
        if a.is_finite() && b.is_finite() {
            let ink = if aim.removing { canvas_pal().error } else { canvas_pal().hover };
            p.line_segment([a, b], Stroke::new(HALO, ink.gamma_multiply(0.3)));
            p.line_segment([a, b], Stroke::new(STRIP, ink));
        }
    }

    /// The gutter picked tinted as the selection is, over its roof, which isn't; and the one under the pointer, which a click
    /// would pick, in the hover's colour.
    pub(crate) fn paint_gutter_selected(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let m = &self.session.model;
        let tinted = |(roof, n): (Id, usize), c: Color32| {
            if let Some(Element::Roof(r)) = m.elements.get(roof)
                && let Some(g) = r.gutters.get(n)
            {
                let tint = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 150);
                sweep_edit::paint_tris(p, &gutter::preview(m, roof, g), screen, tint);
            }
        };
        if let Some(hot) = self.orbit.gutter_hot.filter(|h| Some(*h) != self.gutter_sel) {
            tinted(hot, canvas_pal().hover);
        }
        if let Some(picked) = self.gutter_sel {
            tinted(picked, pal().accent);
        }
    }

    /// The gutter under the pointer, by name, for the status bar in place of its roof: "Gutter of Roof 100024".
    pub(crate) fn gutter_hot_label(&self) -> Option<String> {
        let (roof, _) = self.orbit.gutter_hot?;
        let word = |c| crate::lang::category(c, false);
        Some(tf("{} of {} {}", &[&word("gutter"), &word("roof"), &roof.to_string()]))
    }

    /// A Modify click picked `picked`: the gutter under the cursor is selected with its roof, and not the roof; else none is. A
    /// wall sweep or a fascia picked first keeps it, and Tab goes on past the gutter to the roof.
    pub(super) fn gutter_pick_up(&mut self, base: &Model, picked: &[Id]) {
        self.gutter_sel = match picked {
            [id] if self.selection == [*id] && self.orbit.gutter_passed.is_none() => {
                hovered_gutter(base, Some(*id), &self.orbit.sweep_edit)
            }
            _ => None,
        };
    }

    /// Take gutter `n` off roof `roof`. Nothing is selected after, so that a second Delete doesn't take the roof.
    pub(crate) fn delete_gutter(&mut self, roof: Id, n: usize) {
        if self.run_gutter("gutter_remove", json!({"roof": roof, "gutter": n})) {
            self.selection.clear();
        }
    }

    /// Run a gutter command, and say so where downspouts went with the gutter. Whether it ran.
    fn run_gutter(&mut self, command: &str, params: Value) -> bool {
        let count = |app: &Self| app.session.model.elements.values().filter(|e| matches!(e, Element::Downspout(_))).count();
        let before = count(self);
        let ran = self.run(command, params).is_some();
        let gone = before.saturating_sub(count(self));
        if ran && gone > 0 {
            let text = tf("Downspouts deleted with their gutter: {}", &[&gone.to_string()]);
            self.status = Status { text, error: false, folders: Vec::new() };
        }
        ran
    }

    /// Gutter `n` of roof `roof` with `key` set to `value`, one `gutter_modify`.
    fn gutter_set(&mut self, roof: Id, n: usize, key: &str, value: Value) {
        let mut p = json!({"roof": roof, "gutter": n});
        p[key] = value;
        self.run("gutter_modify", p);
    }

    /// A selected gutter's Properties: its type, picked here, and its instance values (Vertical and Horizontal
    /// Profile Offset, Angle, Mark), with its Length read only; each edit one `gutter_modify`.
    pub(crate) fn gutter_properties(&mut self, ui: &mut Ui, roof: Id, n: usize) {
        let m = Arc::clone(&self.session.model);
        let Some(Element::Roof(r)) = m.elements.get(roof) else { return };
        let Some(f) = r.gutters.get(n) else { return };
        let mut picked = None;
        ui.horizontal(|ui| {
            let l = ui.label(t("Type"));
            let r = egui::ComboBox::from_id_salt(("gutter-type", roof, n)).selected_text(&f.type_name).width(ui.available_width()).show_ui(
                ui,
                |ui| {
                    for name in m.types.gutter.keys() {
                        if ui.selectable_label(*name == f.type_name, name).clicked() && *name != f.type_name {
                            picked = Some(name.clone());
                        }
                    }
                },
            );
            r.response.labelled_by(l.id);
        });
        if let Some(name) = picked {
            self.gutter_set(roof, n, "type", json!(name));
        }
        ui.horizontal(|ui| {
            ui.label(format!("{} (1)", crate::lang::category("gutter", true)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Edit Type")).clicked() {
                    self.edit_type();
                }
            });
        });
        let units = m.units;
        // The key each row edits, its label, the text it shows, and how what is typed reads.
        let length = |s: &str| units.parse(s).map(|v| json!(v));
        let angle = |s: &str| s.trim().trim_end_matches('°').trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| json!(v));
        let mark = |s: &str| Some(json!(s.trim()));
        type Read<'a> = &'a dyn Fn(&str) -> Option<Value>;
        // Under group headers, as a wall sweep's and a soffit's: where it hangs, how long it runs, what it is called.
        type Row<'a> = (&'a str, &'a str, String, Read<'a>);
        let groups: [(&str, &[Row]); 2] = [
            (
                msg!("Constraints"),
                &[
                    ("vertical", msg!("Vertical Profile Offset"), units.with_unit(f.vertical), &length),
                    ("horizontal", msg!("Horizontal Profile Offset"), units.with_unit(f.horizontal), &length),
                    ("angle", msg!("Angle"), format!("{}°", f.angle), &angle),
                ],
            ),
            (msg!("Identity Data"), &[("mark", msg!("Mark"), f.mark.clone(), &mark)]),
        ];
        let mut change = None;
        for (i, (group, rows)) in groups.into_iter().enumerate() {
            if i == 1 {
                crate::properties::group_header(ui, t("Dimensions"), true);
                crate::properties::grid(ui, ("gutter-dimensions", roof, n), |ui| {
                    ui.label(t("Length"));
                    ui.label(units.with_unit(gutter::length(&m, roof, n)));
                    ui.end_row();
                });
            }
            crate::properties::group_header(ui, t(group), true);
            crate::properties::grid(ui, ("gutter-properties", roof, n, i), |ui| {
                for (key, label, current, read) in rows {
                    let l = ui.label(t(label));
                    if let Some(typed) = self.field(ui, roof, &format!("gutter-{n}-{key}"), current.clone(), l.id, "") {
                        change = Some((*key, read(&typed), typed));
                    }
                    ui.end_row();
                }
            });
        }
        match change {
            Some((key, Some(v), _)) => self.gutter_set(roof, n, key, v),
            Some((_, None, typed)) => {
                self.status = Status { text: tf("`{}` is not a value here", &[typed.trim()]), error: true, folders: Vec::new() };
            }
            None => {}
        }
    }

    /// A click of Roof: Gutter in the 3D view: the edge under the cursor given its gutter, or one it has taken off. Says why
    /// where it can't be.
    pub(crate) fn place_gutter_3d(&mut self) {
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
        if self.gutter_type().is_some() {
            self.run_gutter(aim.command, aim.params);
        } else {
            // A project from before the starter types: they and its first gutter, one step to undo.
            let steps = [("gutter_starters", json!({})), (aim.command, aim.params)];
            self.status = match self.exec_batch(msg!("Roof: Gutter"), &steps) {
                Ok(_) => Status::default(),
                Err(text) => Status { text, error: true, folders: Vec::new() },
            };
        }
        self.orbit.gutter_fresh = (!aim.removing).then_some(aim.line);
        // A gutter just started is the one the clicks after go on with.
        if aim.command == "gutter"
            && self.session.history().len() > before
            && let Some(Element::Roof(r)) = self.session.model.elements.get(aim.roof)
            && let Some(g) = r.gutters.last()
        {
            self.gutter_current = Some((aim.roof, g.guid));
        }
    }

    /// Modify | Place Gutter's Placement panel while Roof: Gutter is on (Restart Gutter), and Modify | Gutters' Profile panel
    /// while a gutter is selected (the two flips).
    pub(crate) fn gutter_panels(&mut self, ui: &mut Ui) {
        if let Some((roof, n)) = self.gutter_sel {
            let Some(Element::Roof(r)) = self.session.model.elements.get(roof) else { return };
            let Some((upside_down, flip)) = r.gutters.get(n).map(|g| (g.upside_down, g.flip)) else { return };
            crate::ribbon::panel(ui, msg!("Profile"), |ui| {
                let tip = msg!("Flip About Horizontal Axis: the profile turned upside down about the gutter's run");
                if crate::big_button(ui, Icon::Flip, msg!("Flip About Horizontal Axis"), upside_down, tip).clicked() {
                    self.gutter_set(roof, n, "upside_down", json!(!upside_down));
                }
                let tip = msg!("Flip About Vertical Axis: the profile turned to face the other way, in toward the roof or out");
                if crate::big_button(ui, Icon::Flip, msg!("Flip About Vertical Axis"), flip, tip).clicked() {
                    self.gutter_set(roof, n, "flip", json!(!flip));
                }
            });
            return;
        }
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

    /// The gutter picked: its roof and its index.
    #[cfg(test)]
    pub(crate) fn gutter_selected(&self) -> Option<(Id, usize)> {
        self.gutter_sel
    }

    /// The gutter lit under the pointer in Modify.
    #[cfg(test)]
    pub(crate) fn gutter_hovered(&self) -> Option<(Id, usize)> {
        self.orbit.gutter_hot
    }

    /// Whether the edge under the cursor lights at all: not one a gutter was just hung on.
    #[cfg(test)]
    pub(crate) fn gutter_lights(&self) -> bool {
        self.orbit.gutter.as_ref().is_some_and(|a| !a.removing || self.orbit.gutter_fresh.is_none())
    }

    /// The edge a click would hang a gutter on (or take one off), lit: its line, what it is, and whether it would take one off.
    #[cfg(test)]
    pub(crate) fn gutter_lit(&self) -> Option<([P3; 2], GutterOn, Option<usize>, bool)> {
        self.orbit.gutter.as_ref().map(|a| (a.line, a.on, a.corner, a.removing))
    }
}
