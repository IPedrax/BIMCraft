//! A form of a family's own selected in its document (from the Project Browser's Forms list or the Forms tab's Select), shown
//! as Revit shows an Extrusion: its instance Properties (Constraints, Graphics, Materials and Finishes, Identity Data), its
//! Depth in the Options Bar, and Edit Work Plane on its contextual tab. Edits go to the draft, so the document's history
//! undoes them. Solid/Void and Edit Work Plane run the `family` and `edit_work_plane` commands on a private session holding
//! the draft's family, as Save Family does, and take the form back from it: the project is never touched.
use super::document::group;
use super::*;
use crate::adaptive_editor::{Field, Slot, associating, worth};
use crate::icons::Icon;
use crate::ribbon;
use bimcraft_core::family::Val;
use bimcraft_core::units::Units;

/// The largest length or angle a row takes, mm or degrees.
const LIMIT: f64 = 1e7;

impl FamilyEditor {
    /// The form selected, while it alone is and it is there.
    pub(crate) fn selected_form(&self) -> Option<usize> {
        match self.only_selected() {
            Some(super::select_box::Picked::Form(i)) => Some(i),
            _ => None,
        }
    }

    /// Form `i` selected, as a click on it selects it.
    pub(crate) fn select_form_at(&mut self, i: usize) {
        self.select_only_form(i);
    }

    /// Form `i` selected, as a click on it selects it.
    #[cfg(test)]
    pub(crate) fn select_form(&mut self, i: usize) {
        self.select_form_at(i);
    }

    /// Escape: Component placing put down, else what is selected let go. Whether there was either.
    pub(crate) fn let_form_go(&mut self) -> bool {
        if self.placing.take().is_some() {
            return true;
        }
        let any = !self.selection.is_empty();
        self.let_everything_go();
        any
    }

    /// Instance parameter `name` set to `v` by the instance previewed, as Replay Instance sets them.
    #[cfg(test)]
    pub(crate) fn set_preview_param(&mut self, name: &str, v: serde_json::Value) {
        self.preview_params.insert(name.to_string(), v);
    }

    /// The family as the draft has it now, built: what the document would load into the project.
    #[cfg(test)]
    pub(crate) fn draft_family(&self) -> Result<Family, String> {
        self.family()
    }

    /// `command` run on form `i` in a private session holding the draft's family (`params` given the family's name and the
    /// form's GUID there), and the form taken back from it, keeping the id and GUID the draft gave it.
    pub(super) fn through(
        &mut self,
        base: &Arc<Model>,
        i: usize,
        command: &str,
        params: impl FnOnce(&str, Value) -> Value,
    ) -> Result<(), String> {
        let p = self.command(base)?;
        let mut s = Session::new();
        s.model = Arc::clone(base);
        s.execute("family", &p)?;
        let name = self.name.trim().to_string();
        let form = |s: &Session| s.model.families.get(&name).and_then(|f| f.forms.get(i)).cloned();
        let gone = || tf("the family has no form {}", &[&(i + 1).to_string()]);
        let guid = form(&s).ok_or_else(gone)?.guid;
        s.execute(command, &params(&name, json!(guid)))?;
        let mut back = form(&s).ok_or_else(gone)?;
        let Some(was) = self.forms.get_mut(i) else { return Err(gone()) };
        (back.id, back.guid) = (was.original.id, was.original.guid);
        *was = FormText { tag: was.tag, ..FormText::of(&back) };
        Ok(())
    }
}

impl FamilyEditor {
    /// Whether symbol `i` is a line or an arc, which Convert Lines takes.
    pub(crate) fn symbol_is_line(&self, i: usize) -> bool {
        self.symbols.get(i).is_some_and(|y| matches!(y.part, Part::Line | Part::Arc))
    }

    /// A profile's Line: in the outline's sketch (Edit Extrusion on its one form; a profile not drawn yet, a new one on Ref.
    /// Level that is its outline), or with `symbolic`, a symbolic line drawn in the plan.
    pub(crate) fn profile_line(&mut self, symbolic: bool) {
        if symbolic {
            self.start_line_tool();
            return;
        }
        if self.forms.is_empty() {
            let host = PlaneRef::Plane(bimcraft_core::family::REF_LEVEL);
            self.start_form_sketch(None, bimcraft_core::family::forms::FormKind::Extrusion, false, host, Vec::new());
            if let Some(s) = self.sketch.as_mut() {
                s.guid = bimcraft_core::family::profile::PROFILE_SKETCH;
            }
        } else if let Err(e) = self.edit_form_sketch(0) {
            self.views.status = Some(e);
        }
    }

    /// Convert Lines on a profile's draft, as the `convert_lines` command does to its family: the outline's every line made
    /// symbolic, or symbol `i` made profile lines. The draft takes the outline, the symbols and the dimensions back, nothing
    /// selected; how many lines became symbolic and how many profile lines, or why not.
    pub(crate) fn convert_lines(&mut self, base: &Arc<Model>, lines: &LinesOf) -> Result<(u64, u64), String> {
        let p = self.command(base)?;
        let mut s = Session::new();
        s.model = Arc::clone(base);
        s.execute("family", &p)?;
        let name = self.name.trim().to_string();
        let f = s.model.families.get(&name).ok_or_else(|| tf("the family {} is gone", &[&name]))?;
        let mut guids: Vec<String> = match &lines.outline {
            Some(picked) if picked.is_empty() => f.profile.iter().map(|l| l.guid.to_string()).collect(),
            Some(picked) => f.profile.iter().filter(|l| picked.contains(&l.guid)).map(|l| l.guid.to_string()).collect(),
            None => Vec::new(),
        };
        guids.extend(lines.symbols.iter().filter_map(|i| f.symbols.get(*i)).map(|y| y.guid.to_string()));
        if guids.is_empty() {
            return Err(t("Convert Lines: select a profile line or a symbolic line first").to_string());
        }
        let r = s.execute("convert_lines", &json!({"family": name, "lines": guids}))?;
        let back = s.model.families.get(&name).ok_or_else(|| tf("the family {} is gone", &[&name]))?;
        let fresh = FamilyEditor::of(&name, back);
        match (fresh.forms.first().cloned(), self.forms.first_mut()) {
            (Some(outline), Some(was)) => *was = FormText { tag: was.tag, ..outline },
            (Some(outline), None) => self.forms.push(outline),
            (None, _) => self.forms.clear(),
        }
        self.symbols = fresh.symbols;
        self.dimensions = fresh.dimensions;
        // A symbolic line made a profile line left its group.
        (self.groups, self.arrays) = (fresh.groups, fresh.arrays);
        self.selection.clear();
        Ok((r["symbolic"].as_u64().unwrap_or(0), r["profile"].as_u64().unwrap_or(0)))
    }

    /// The lines of a profile Modify | Lines takes: the outline (its lines picked one by one, or all of it) and the symbolic
    /// lines and arcs selected. None while anything else is selected, or nothing is.
    pub(crate) fn lines_selected(&self) -> Option<LinesOf> {
        if self.category != bimcraft_core::family::Category::Profile || self.selection.is_empty() {
            return None;
        }
        let mut lines = LinesOf::default();
        for p in self.selection.items() {
            match *p {
                super::select_box::Picked::Form(0) if self.forms.len() == 1 => lines.outline = Some(self.picked_outline_lines()),
                super::select_box::Picked::Symbol(i) if self.symbol_is_line(i) => lines.symbols.push(i),
                _ => return None,
            }
        }
        Some(lines)
    }

    /// The outline's lines picked one by one into the selection as it is now; none, the outline taken whole.
    pub(crate) fn picked_outline_lines(&self) -> Vec<bimcraft_core::ids::Guid> {
        match &self.outline_picks {
            Some((items, lines)) if items.as_slice() == self.selection.items() => lines.clone(),
            _ => Vec::new(),
        }
    }

    /// A click on line `line` of a profile's outline, with `how` the keys held: it alone, it added to the lines picked, or
    /// it taken from them (the outline let go with the last). Whether the click is done with: else it is the selection's.
    pub(crate) fn click_outline_line(&mut self, line: bimcraft_core::ids::Guid, how: super::select_box::How) -> bool {
        use super::select_box::{How, Picked};
        let had = self.selection.contains(Picked::Form(0));
        let mut lines = self.picked_outline_lines();
        match how {
            How::Replace => {
                self.select_only_form(0);
                lines = vec![line];
            }
            // The outline selected whole stays whole: adding one of its lines adds nothing.
            How::Add if had && lines.is_empty() => {}
            How::Add => {
                self.selection.apply(&[Picked::Form(0)], How::Add);
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
            How::Remove if had && lines.len() > 1 => lines.retain(|g| *g != line),
            How::Remove => return false,
        }
        self.outline_picks = Some((self.selection.items().to_vec(), lines));
        true
    }
}

/// What Convert Lines takes in a profile: its outline (`Some`: the lines picked, none of them all of it) and its symbolic
/// lines and arcs by place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LinesOf {
    pub(crate) outline: Option<Vec<bimcraft_core::ids::Guid>>,
    pub(crate) symbols: Vec<usize>,
}

/// The name Properties' Work Plane gives the plane a form is drawn on, as Placement Plane lists it (`Planes::listed`).
fn host_label(planes: bimcraft_core::family::Planes, host: &PlaneRef) -> String {
    match planes.listed().into_iter().find(|(p, _)| p == host) {
        Some((_, label)) => t(&label).to_string(),
        // An unnamed plane of the family's own, which Revit does not list either.
        None => t("Reference Plane").to_string(),
    }
}

/// How wide a row's field is beside its "=".
fn width(ui: &Ui) -> f32 {
    (column(ui) - 34.0).max(40.0)
}

/// The value column's width, for a field with no "=" beside it.
fn column(ui: &Ui) -> f32 {
    ui.ctx().data(|w| w.get_temp::<f32>(UiId::unique("family-group-column"))).unwrap_or(160.0)
}

/// A number typed into a field labelled by `label`, kept as typed while the field has the focus (so "2." is not read back as
/// "2"), shown as `shown` otherwise: what was typed, read by `parse` on Enter or once the field is left, if it reads: a `3` on its way
/// to `3 1/2"` moves nothing. Esc leaves it as it was.
pub(super) fn typed(ui: &mut Ui, key: UiId, label: egui::Id, shown: String, w: f32, parse: impl Fn(&str) -> Option<f64>) -> Option<f64> {
    typed_field(ui, key, shown, w, parse, |r| r.labelled_by(label))
}

/// [`typed`], its field named by `name`.
pub(super) fn typed_field(
    ui: &mut Ui,
    key: UiId,
    shown: String,
    w: f32,
    parse: impl Fn(&str) -> Option<f64>,
    name: impl FnOnce(egui::Response) -> egui::Response,
) -> Option<f64> {
    typed_text(ui, key, shown, w, name).and_then(|text| parse(&text)).filter(|x| x.is_finite() && x.abs() <= LIMIT)
}

/// What was typed into such a field, once it is left with something else in it than it showed.
fn typed_text(ui: &mut Ui, key: UiId, shown: String, w: f32, name: impl FnOnce(egui::Response) -> egui::Response) -> Option<String> {
    let was = shown.clone();
    let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or(shown);
    let r = name(ui.add(TextEdit::singleline(&mut text).desired_width(w)));
    let left = r.lost_focus() && text != was && !ui.input(|i| i.key_pressed(egui::Key::Escape));
    let read = left.then(|| text.clone());
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(key, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(key));
    }
    read
}

/// A row of the form being sketched, one of its ends: a number shown and typed in the project's units (a revolve's angles,
/// `units` none, in degrees), or a formula (`formulas`). Finish checks what it is.
pub(super) fn end_row(ui: &mut Ui, units: Option<Units>, formulas: &super::Formulas, label: &str, text: &mut String) {
    let l = ui.label(t(label));
    let number = text.trim().parse::<f64>().ok().filter(|x| x.is_finite());
    let shown = match (number, units) {
        (Some(x), Some(u)) => u.field(x),
        (None, Some(_)) => formulas.shown(text, Holds::Length),
        _ => text.clone(),
    };
    if let Some(typed) = typed_text(ui, ui.make_persistent_id(("sketch-end", label)), shown, 120.0, |r| r.labelled_by(l.id)) {
        let read = units.and_then(|u| u.parse(&typed)).filter(|x| x.is_finite() && x.abs() <= LIMIT);
        *text = match read {
            Some(x) => number_text(x),
            None if units.is_some() => formulas.typed(&typed, Holds::Length),
            None => typed,
        };
    }
    ui.end_row();
}

/// A row of a form's lengths (or a revolve's angles, `units` none) with Revit's "=" at its end: a number is typed in the
/// project's units; tied to a parameter or worked out by a formula, it shows what that comes to, greyed, and takes no typing.
fn number_row(
    ui: &mut Ui,
    units: Option<Units>,
    label: &str,
    text: &mut String,
    values: &BTreeMap<String, Val>,
    links: &mut association::Controls,
    (row, driven): ((Field, usize), Option<f64>),
) {
    let l = ui.label(t(label));
    let w = width(ui);
    let show = move |x: f64| units.map_or_else(|| number_text(x), |u| u.length(x));
    let free = text.trim().parse::<f64>().is_ok_and(f64::is_finite);
    ui.horizontal(|ui| {
        // Set by a dimension it is locked or measured to (F7): what that comes to, greyed.
        if let Some(x) = driven {
            let mut shown = show(x);
            ui.add_enabled(false, TextEdit::singleline(&mut shown).desired_width(w))
                .labelled_by(l.id)
                .on_disabled_hover_text(t("A dimension sets it: unlock it to change it here."));
            return;
        }
        if free {
            let shown = worth(&text_expr(text), values).map(show).unwrap_or_default();
            let parse = move |s: &str| match units {
                Some(u) => u.parse(s),
                None => s.trim().parse().ok(),
            };
            if let Some(x) = typed(ui, ui.make_persistent_id(("form-row", label)), l.id, shown, w, parse) {
                *text = number_text(x);
            }
        } else {
            let mut shown = worth(&text_expr(text), values).map(show).unwrap_or_else(|| "?".into());
            ui.add_enabled(false, TextEdit::singleline(&mut shown).desired_width(w)).labelled_by(l.id);
        }
        let kind = if units.is_some() { Holds::Length } else { Holds::Angle };
        links.button(ui, t(label).to_string(), text, kind, row);
    });
    ui.end_row();
}

impl BimApp {
    /// The selected form's Properties, as Revit's for an Extrusion: Constraints (Extrusion End and Start, each with "=", and
    /// the Work Plane it is drawn on, read-only), Graphics (Visible with "="; Visibility/Graphics Overrides' Edit…, F8's Visibility Settings),
    /// Materials and Finishes (Material with "="), Identity Data (Solid/Void). A revolve's are its angles, a mesh's none.
    pub(super) fn form_properties(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, i: usize) {
        let units = self.session.model.units;
        let mut materials = vec![String::new()];
        materials.extend(self.session.model.materials.keys().cloned());
        let (values, params) = (ed.values(), ed.parameter_kinds());
        let mut links = association::Controls::new(ed);
        let host = host_label(ed.plane_set(), &ed.forms[i].host);
        let hosted = ed.category.hosted();
        let [from, to] = ed.driven_ends(i);
        // Where its dimensions and locks put it for the type previewed, otherwise than it is drawn: said, as its sketch and the
        // dimensions change it, not a field here.
        let held = held_forms(ed, &values).get(i).is_some_and(Option::is_some);
        let type_name = ed.types.get(ed.picked).map(|(n, _)| n.clone()).unwrap_or_default();
        // The subcategories a solid form may be drawn in, as a symbol may: its category's built-in ones, then its own.
        let subs: Vec<String> = bimcraft_core::graphics::subcategories(ed.category.graphics_category())
            .map(|s| s.name.to_string())
            .chain(ed.subcategories.iter().map(|s| s.name.clone()))
            .collect();
        let Some(f) = ed.forms.get_mut(i) else { return };
        if held {
            let edit = t(edit_label(f.original.kind()));
            let note = tf("Set by its dimensions and locks for the type {}: {} or the dimensions change it.", &[type_name.as_str(), edit]);
            ui.add(egui::Label::new(RichText::new(note).color(pal().muted)).wrap());
            ui.add_space(4.0);
        }
        let (mut visible, mut void, mut edit_visibility, mut edit_code) = (false, None, false, false);
        group(ui, msg!("Constraints"), |ui| {
            if f.code() {
                // Where its code puts it, in the family's own axes: no plane or ends of its own.
                let l = ui.label(t("Model by Code"));
                let lines = f.original.code.lines().count().to_string();
                let r = ui.button(t("Edit Code…")).labelled_by(l.id).on_hover_text(tf("{} lines of code", &[&lines]));
                edit_code = r.clicked();
                ui.end_row();
                return;
            }
            if f.mesh() {
                ui.label(t("Mesh"));
                ui.label(RichText::new(tf("{} triangles, from a file", &[&f.original.mesh.len().to_string()])).color(pal().muted));
                ui.end_row();
                return;
            }
            use bimcraft_core::family::forms::FormKind;
            let kind = f.original.kind();
            let (end, start, u) = match kind {
                _ if f.revolve => (msg!("End Angle"), msg!("Start Angle"), None),
                FormKind::Blend => (msg!("Second End"), msg!("First End"), Some(units)),
                _ => (msg!("Extrusion End"), msg!("Extrusion Start"), Some(units)),
            };
            // A sweep has no ends of its own: its path says where it goes (F6), and its profiles what it sweeps, each a sketch
            // Edit Sweep or Edit Swept Blend draws again.
            if kind.swept() {
                let lines = |n: usize| tf("Sketch, {} lines and arcs", &[&n.to_string()]);
                let sweep = f.original.sweep.clone().unwrap_or_default();
                let path = match sweep.path.len() {
                    0 => lines(f.original.sketch.len()),
                    n => tf("Edges picked: {}", &[&n.to_string()]),
                };
                let mut rows = vec![(msg!("Path"), path)];
                // One taken from a profile family has a group of its own (`family_sweep_properties`).
                let blends = kind == FormKind::SweptBlend;
                if sweep.family.is_none() {
                    rows.push((if blends { msg!("Profile 1") } else { msg!("Profile") }, lines(sweep.profile.len())));
                }
                if blends && sweep.end_family.is_none() {
                    rows.push((msg!("Profile 2"), lines(sweep.end.len())));
                }
                for (label, said) in rows {
                    ui.label(t(label));
                    ui.label(RichText::new(said).color(pal().muted));
                    ui.end_row();
                }
            } else {
                number_row(ui, u, end, &mut f.to, &values, &mut links, ((Field::Form(Slot::To), i), to));
                number_row(ui, u, start, &mut f.from, &values, &mut links, ((Field::Form(Slot::From), i), from));
            }
            ui.label(t("Work Plane"));
            ui.label(&host);
            ui.end_row();
        });
        // A sweep's profile, taken from a profile family.
        self.family_sweep_properties(ui, ed, i);
        let Some(f) = ed.forms.get_mut(i) else { return };
        group(ui, msg!("Graphics"), |ui| {
            visible = visible_row(ui, &mut f.visible, t("Visible").to_string(), &values);
            // F8: Family Element Visibility Settings.
            let l = ui.label(t("Visibility/Graphics Overrides"));
            let tip = msg!("Family Element Visibility Settings: the views and detail levels it is drawn in");
            edit_visibility = ui.button(t("Edit…")).labelled_by(l.id).on_hover_text(t(tip)).clicked();
            ui.end_row();
        });
        group(ui, msg!("Materials and Finishes"), |ui| {
            let label = msg!("Material");
            let l = ui.label(t(label));
            let w = width(ui);
            ui.horizontal(|ui| {
                if links.bound(&f.material, Holds::Material) {
                    let mut shown = match values.get(f.material.trim()) {
                        Some(Val::Text(m)) => m.clone(),
                        _ => String::new(),
                    };
                    ui.add_enabled(false, TextEdit::singleline(&mut shown).desired_width(w)).labelled_by(l.id);
                } else {
                    let shown = if f.material.is_empty() { t("(none)").to_string() } else { f.material.clone() };
                    let c = ComboBox::from_id_salt(("form-material", i)).selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                        for m in &materials {
                            if ui.selectable_label(*m == f.material, if m.is_empty() { t("(none)") } else { m }).clicked() {
                                f.material.clone_from(m);
                            }
                        }
                    });
                    c.response.labelled_by(l.id);
                }
                links.button(ui, t(label).to_string(), &f.material, Holds::Material, (Field::Form(Slot::Material), i));
            });
            ui.end_row();
        });
        group(ui, msg!("Identity Data"), |ui| {
            // Drawn in a subcategory a view hides or restyles apart, or the category; a void is never drawn, and has none.
            let sub = f.original.subcategory.clone().unwrap_or_default();
            if !f.void && (!subs.is_empty() || !sub.is_empty()) {
                let l = ui.label(t("Subcategory"));
                let shown = if sub.is_empty() { t("None").to_string() } else { t(&sub).to_string() };
                let mut picked = sub.clone();
                let c = ComboBox::from_id_salt(("form-sub", i)).selected_text(shown).width(width(ui)).truncate().show_ui(ui, |ui| {
                    ui.selectable_value(&mut picked, String::new(), t("None"));
                    for name in &subs {
                        ui.selectable_value(&mut picked, name.clone(), t(name));
                    }
                });
                c.response.labelled_by(l.id);
                if picked != sub {
                    f.original.subcategory = (!picked.is_empty()).then_some(picked);
                }
                ui.end_row();
            }
            let l = ui.label(t("Solid/Void"));
            let name = |v: bool| if v { t("Void") } else { t("Solid") };
            let c =
                ComboBox::from_id_salt(("form-solid-void", i)).selected_text(name(f.void)).width(width(ui)).truncate().show_ui(ui, |ui| {
                    for v in [false, true] {
                        if ui.selectable_label(f.void == v, name(v)).clicked() && f.void != v {
                            void = Some(v);
                        }
                    }
                });
            c.response.labelled_by(l.id);
            ui.end_row();
            // F10d: what a door's or a window's void cuts: the forms listed before it and the wall, whatever its place in
            // the list; the wall alone (an opening's void round its frame); or the forms alone (a sash's light).
            if f.void && hosted {
                use bimcraft_core::family::Cuts;
                let l = ui.label(t("Cuts"));
                let name = |c: Cuts| match c {
                    Cuts::Both => t("Forms and Host"),
                    Cuts::Host => t("Host"),
                    Cuts::Forms => t("Forms"),
                };
                let now = f.original.cuts();
                let tip = msg!("What the void cuts: the solid forms listed before it, and the wall the door or window stands in");
                let c = ComboBox::from_id_salt(("form-cuts", i)).selected_text(name(now)).width(column(ui).max(40.0)).show_ui(ui, |ui| {
                    for c in [Cuts::Both, Cuts::Host, Cuts::Forms] {
                        if ui.selectable_label(now == c, name(c)).clicked() {
                            f.original.cuts = (c != Cuts::Both).then_some(c);
                        }
                    }
                });
                c.response.labelled_by(l.id).on_hover_text(t(tip));
                ui.end_row();
            }
        });
        if visible {
            let typed = f.visible.trim().to_string();
            ed.associating =
                Some(associating(&i.to_string(), Field::Form(Slot::Visible), Holds::YesNo, msg!("Visible"), Some(&typed), &params));
        }
        if links.request.is_some() {
            ed.associating = links.request;
        }
        if edit_visibility {
            ed.open_visibility(super::visibility::Target::Form(i));
        }
        if edit_code {
            ed.open_code(i);
        }
        if let Some(v) = void {
            let base = Arc::clone(&self.session.model);
            if let Err(e) =
                // A void has no subcategory: made one, it leaves the one it had.
                ed.through(&base, i, "family", |name, guid| {
                    let mut form = json!({"guid": guid, "void": v, "cuts": null});
                    if v {
                        form["subcategory"] = serde_json::Value::Null;
                    }
                    json!({"name": name, "form": form})
                })
            {
                self.status = Status { text: e, error: true, folders: Vec::new() };
            }
        }
    }

    /// Revit's Work Plane panel on a selected form's contextual tab: Edit Work Plane opens the Work Plane dialog for the form
    /// (T12); the plane it takes runs `edit_work_plane`, so the form moves with its plane.
    pub(super) fn form_work_plane_panel(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, i: usize) {
        let Some(f) = ed.forms.get(i) else { return };
        let mesh = f.fixed();
        ribbon::panel(ui, msg!("Work Plane"), |ui| {
            let tip = msg!("Edit Work Plane: the form onto another of the family's planes, moving with it (the Work Plane dialog)");
            let r = ui.add_enabled_ui(!mesh, |ui| crate::big_button(ui, Icon::WorkPlane, msg!("Edit Work Plane"), false, tip)).inner;
            if r.clicked() {
                ed.open_work_plane_dialog(super::work_plane::Target::Form(i));
            }
        });
    }
}

/// The Options Bar's Depth of a selected extrusion: its End less its Start, in the project's units. Typed, Start stays and
/// End moves; End tied to a parameter or worked out by a formula, it is shown greyed and takes no typing.
pub(super) fn depth(ui: &mut Ui, units: Units, f: &mut FormText, values: &BTreeMap<String, Val>, driven: [Option<f64>; 2]) {
    let l = ui.label(t("Depth"));
    let from = driven[0].or_else(|| worth(&text_expr(&f.from), values));
    let to = driven[1].or_else(|| worth(&text_expr(&f.to), values));
    let shown = from.zip(to).map(|(a, b)| units.length(b - a)).unwrap_or_else(|| "?".into());
    // An end a dimension sets takes no typing here.
    let free = f.to.trim().parse::<f64>().is_ok_and(f64::is_finite) && driven.iter().all(Option::is_none);
    // Its own width, whatever the Options Bar held before: the bar's card is as wide as it was last, and a field laid out in
    // what is left of it would come out too narrow for its value and stay so.
    let size = vec2(90.0, ui.spacing().interact_size.y);
    match from {
        Some(start) if free => {
            let typed =
                ui.allocate_ui(size, |ui| typed(ui, UiId::unique("family-options-depth"), l.id, shown, 90.0, |s| units.parse(s))).inner;
            if let Some(d) = typed {
                f.to = number_text(start + d);
            }
        }
        _ => {
            let mut shown = shown;
            ui.add_enabled_ui(false, |ui| ui.add_sized(size, TextEdit::singleline(&mut shown)).labelled_by(l.id));
        }
    }
}

/// The Mode panel's Edit tool for a form of `kind`, as Revit names it.
pub(crate) fn edit_label(kind: bimcraft_core::family::forms::FormKind) -> &'static str {
    use bimcraft_core::family::forms::FormKind;
    match kind {
        FormKind::Revolve => msg!("Edit Revolve"),
        FormKind::Blend => msg!("Edit Blend"),
        FormKind::Sweep => msg!("Edit Sweep"),
        FormKind::SweptBlend => msg!("Edit Swept Blend"),
        FormKind::Extrusion => msg!("Edit Extrusion"),
        FormKind::Code => msg!("Edit Code"),
    }
}
