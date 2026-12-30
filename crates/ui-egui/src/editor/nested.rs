//! Nested families in the family document (T6a), as Revit's Family Editor has them: Insert > Load Family loads a family file
//! into the family, asking Family Already Exists and Shared Family Already Loaded against it (`exists.rs`); Create > Component
//! places an instance of one on the view's work plane by a click in a plan or an elevation; a selected instance's Properties
//! show its type, where it stands and each of its family's parameters, every number with Revit's "=" (Associate Family
//! Parameter, `Field::Nested`); the Project Browser's Families lists them, with Edit Family and Delete. Edit Family opens a
//! nested family's own document over its host's: its Load into Project loads it back into the host. The core does the work
//! (`family::nested`): the draft keeps the nested families and instances as the family holds them.
use super::document::group;
use super::*;
use crate::adaptive_editor::{Associating, Field, NestedSlot, Tied, associating, equals, worth};
use crate::icons::Icon;
use crate::ribbon;
use bimcraft_core::family::nested::{self, Nesting};
use bimcraft_core::family::profile::ProfileUse;
use bimcraft_core::family::{Keep, NestedInstance, Under, Val};
use bimcraft_core::units::Units;

/// The largest number a row takes, mm or degrees.
const LIMIT: f64 = 1e7;

impl FamilyEditor {
    /// The family type parameters nested instance `i` may be labelled with (T24): those whose category is its family's.
    pub(crate) fn label_choices(&self, i: usize) -> Vec<String> {
        let category = self.nested_instances.get(i).and_then(|inst| nested::find(&self.nested, &inst.family)).map(|n| n.family.category);
        self.params
            .iter()
            .filter(|p| p.kind == Holds::FamilyType && p.original.of.is_some() && p.original.of == category)
            .map(|p| p.name.trim().to_string())
            .collect()
    }

    /// The Options Bar's Label for selected nested instance `i` (T24): `<None>`, the family type parameters of its family's
    /// category, and Create Parameter…, which makes one of that category to label it with.
    pub(crate) fn nested_label_options(&mut self, ui: &mut Ui, i: usize) {
        let Some(inst) = self.nested_instances.get(i) else { return };
        let now = inst.label.clone();
        let category = nested::find(&self.nested, &inst.family).map(|n| n.family.category);
        let choices = self.label_choices(i);
        let l = ui.label(t("Label"));
        let shown = now.clone().unwrap_or_else(|| t("<None>").to_string());
        let (mut picked, mut create): (Option<Option<String>>, bool) = (None, false);
        let c = ComboBox::from_id_salt("family-nested-label").selected_text(shown).width(200.0).show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), t("<None>")).clicked() {
                picked = Some(None);
            }
            for name in &choices {
                if ui.selectable_label(now.as_deref() == Some(name.as_str()), name).clicked() {
                    picked = Some(Some(name.clone()));
                }
            }
            if category.is_some() && ui.selectable_label(false, t("Create Parameter…")).clicked() {
                create = true;
            }
        });
        c.response.labelled_by(l.id);
        if create && let Some(of) = category {
            self.views.creating = Some(super::dimensions::Creating::for_label(i, of));
        }
        if let Some(label) = picked
            && label != now
        {
            self.set_nested_label(i, label);
        }
    }

    /// Nested instance `i` labelled `label` (T24). Labelled, the parameter holds what it showed where it held none; unlabelled,
    /// the instance keeps the family and type it showed in the type previewed.
    pub(crate) fn set_nested_label(&mut self, i: usize, label: Option<String>) {
        let Some((family, type_name)) = self.shown_nested_type(i, &self.values()) else { return };
        let inst = &mut self.nested_instances[i];
        match label {
            None => {
                if let Some(n) = nested::find(&self.nested, &family) {
                    inst.params.retain(|name, _| n.family.parameters.iter().any(|p| p.name == *name));
                }
                (inst.family, inst.type_name) = (family, type_name);
                inst.label = None;
            }
            Some(name) => {
                if let Some(p) = self.params.iter_mut().find(|p| p.name.trim() == name && p.formula.trim().is_empty())
                    && super::text_choice(&p.value).is_null()
                {
                    p.value = super::choice_text(&json!({"family": family, "type": type_name}));
                }
                inst.label = Some(name);
            }
        }
    }

    /// The family and type an instance shows for the preview values.
    fn shown_nested_type(&self, i: usize, values: &BTreeMap<String, Val>) -> Option<(String, String)> {
        let inst = self.nested_instances.get(i)?;
        if inst.label.is_some()
            && let Ok(f) = self.family()
        {
            let (family, ty) = f.chosen(inst, values);
            return Some((family.to_string(), ty.to_string()));
        }
        Some((inst.family.clone(), inst.type_name.clone()))
    }

    /// Nested instance `i`'s family and type as shown in the preview, formatted as `Family : Type`.
    pub(crate) fn shown_type(&self, i: usize) -> Option<String> {
        let (family, ty) = self.shown_nested_type(i, &self.values())?;
        Some(format!("{family} : {ty}"))
    }

    /// The nested instance selected, while it alone is and it is there.
    pub(crate) fn selected_nested(&self) -> Option<usize> {
        match self.only_selected() {
            Some(super::select_box::Picked::Nested(i)) => Some(i),
            _ => None,
        }
    }

    /// Nested instance `i` alone selected, what else was selected let go; none, the nested instances selected let go.
    pub(crate) fn select_nested(&mut self, i: Option<usize>) {
        match i {
            Some(i) => self.select_only(super::select_box::Picked::Nested(i)),
            None => self.selection.retain(|p| !matches!(p, super::select_box::Picked::Nested(_))),
        }
    }

    /// The nested families an instance may be placed of: a profile is swept, never placed.
    pub(super) fn placeable(&self) -> impl Iterator<Item = &nested::NestedFamily> {
        self.nested.iter().filter(|n| !n.family.is_profile() && !n.family.is_truss())
    }

    /// Create > Component: the nested family and type it places, its first's first type to begin with, in a plan (from {3D},
    /// the floor plan opens, as Revit asks for a view to place in).
    pub(crate) fn component_tool(&mut self) {
        let first = self.placeable().next().and_then(|n| n.family.types.keys().next().map(|t| (n.name.clone(), t.clone())));
        self.placing = first;
        if self.placing.is_some() {
            self.views.modify = None;
            self.views.pasting = None;
            self.last_tool = Some("Component");
            self.last_component = self.placing.clone();
        }
        if self.placing.is_some() && self.views.shown.is_none() {
            self.views.show(Some(bimcraft_core::family::views::Which::Plan));
        }
    }

    /// An instance of the family and type in hand placed on `host` at `at`, `offset` along its normal, and selected: the tool
    /// is done, and the instance's Properties show (Component again places another).
    pub(crate) fn place_nested(&mut self, host: PlaneRef, at: (f64, f64), offset: f64) {
        let Some((family, type_name)) = self.placing.take() else { return };
        self.last_component = Some((family.clone(), type_name.clone()));
        let round = |x: f64| (x * 1000.0).round() / 1000.0;
        self.nested_instances.push(NestedInstance {
            family,
            type_name,
            host,
            at: [Expr::Number(round(at.0)), Expr::Number(round(at.1))],
            offset: Expr::Number(round(offset)),
            ..Default::default()
        });
        self.select_nested(Some(self.nested_instances.len() - 1));
    }

    /// What loading `incoming` as `name` into this family asks: whether it nests one of that name defined otherwise, and the
    /// shared families nested in `incoming` it has otherwise.
    pub(crate) fn nest_conflicts(&self, name: &str, incoming: &Family) -> (bool, Vec<String>) {
        nested::conflicts(incoming, name, &|n| nested::find(&self.nested, n).map(|f| f.family.clone()))
    }

    /// `incoming` loaded into this family as `name`, over one defined otherwise as `overwrite` says (`Some(true)`: keeping
    /// its values), its shared nested families as `answers` say.
    pub(crate) fn nest(
        &mut self,
        name: &str,
        incoming: Family,
        overwrite: Option<bool>,
        answers: &BTreeMap<String, Keep>,
    ) -> Result<Nesting, String> {
        if name.trim() == self.name.trim() || incoming.nests(self.name.trim()) {
            return Err(tf("{} can't be loaded into itself, nor into a family it nests", &[name]));
        }
        let done = nested::nest_with_instances(&mut self.nested, &mut self.nested_instances, name, incoming, overwrite, answers)?;
        self.profiles_reloaded();
        Ok(done)
    }

    /// Nested family `name` taken away, refused while an instance places it or a sweep takes its profile from it.
    pub(crate) fn delete_nested_family(&mut self, name: &str) -> Result<(), String> {
        if self.nested_instances.iter().any(|n| n.family == name) {
            return Err(tf("Instances of {} are placed in the family: delete them first.", &[name]));
        }
        if self.sweeps_of(name) > 0 {
            return Err(tf("A sweep of the family takes its profile from {}: give it another first.", &[name]));
        }
        self.nested.retain(|n| n.name != name);
        Ok(())
    }
}

/// What starts the `id` of a row of a finished sweep's profile, its form's place after it (`sweep 3/Width`), by end.
pub(super) const SWEEP: [&str; 2] = ["sweep ", "swept to "];
/// The `id` of the profile of the sweep being made, by end.
pub(super) const MAKING: [&str; 2] = ["making", "ending"];

/// Associate Family Parameter's rows of the family's nested instances, and of the profile families its sweeps take.
pub(super) struct NestedRows<'a> {
    pub(super) instances: &'a mut [NestedInstance],
    pub(super) forms: &'a mut [FormText],
    /// The profiles picked for the sweep being made, by end.
    pub(super) making: [Option<&'a mut ProfileUse>; 2],
}

/// Which instance (and which of its family's parameters) a row's `id` names: `3` or `3/Width`.
fn row_of(id: &str) -> Option<(usize, Option<&str>)> {
    match id.split_once('/') {
        Some((i, p)) => Some((i.parse().ok()?, Some(p))),
        None => Some((id.parse().ok()?, None)),
    }
}

impl NestedRows<'_> {
    fn expr(&mut self, a: &Associating) -> Option<&mut Expr> {
        let Field::Nested(slot) = a.field else { return None };
        // A sweep's profile: where it goes on its plane, or one of its sizes.
        let after = |of: [&str; 2]| of.iter().enumerate().find_map(|(end, start)| Some((end, a.id.strip_prefix(start)?)));
        let used = match (after(MAKING), after(SWEEP)) {
            (Some((end, rest)), _) => Some((self.making[end].as_deref_mut()?, rest.strip_prefix('/'))),
            (None, Some((end, rest))) => {
                let (i, param) = row_of(rest)?;
                let sweep = self.forms.get_mut(i)?.original.sweep.as_mut()?;
                Some((super::sweep_profile::used_at(sweep, end).as_mut()?, param))
            }
            (None, None) => None,
        };
        if let Some((u, param)) = used {
            return match slot {
                NestedSlot::X => Some(&mut u.offset[0]),
                NestedSlot::Y => Some(&mut u.offset[1]),
                NestedSlot::Angle => Some(&mut u.angle),
                NestedSlot::Param => Some(u.params.entry(param?.to_string()).or_insert(Expr::Number(0.0))),
                NestedSlot::Offset | NestedSlot::Visible => None,
            };
        }
        let (i, param) = row_of(&a.id)?;
        let inst = self.instances.get_mut(i)?;
        Some(match slot {
            NestedSlot::X => &mut inst.at[0],
            NestedSlot::Y => &mut inst.at[1],
            NestedSlot::Offset => &mut inst.offset,
            NestedSlot::Angle => &mut inst.angle,
            NestedSlot::Visible => inst.visible.get_or_insert(Expr::Number(1.0)),
            NestedSlot::Param => inst.params.entry(param?.to_string()).or_insert(Expr::Number(0.0)),
        })
    }
}

/// What `e`, a row holding a `kind`, comes to for the host's `values`, as typed.
fn worked_out(e: &Expr, kind: Holds, values: &BTreeMap<String, Val>) -> String {
    match (kind.text(), e) {
        (true, Expr::Formula(s)) => match values.get(s.as_str()) {
            Some(Val::Text(t)) => t.clone(),
            Some(Val::Currency(x)) => x.to_string(),
            Some(Val::Empty) => String::new(),
            _ => s.clone(),
        },
        _ => worth(e, values).map(number_text).unwrap_or_else(|| expr_text(e)),
    }
}

impl Tied for NestedRows<'_> {
    fn tie(&mut self, a: &Associating, values: &BTreeMap<String, Val>) {
        let kind = a.kind;
        // A family type untied is taken away: it is the host's to set by "=" alone (T24).
        if kind == Holds::FamilyType && a.chosen.is_none() {
            if let Some((i, Some(p))) = row_of(&a.id)
                && let Some(inst) = self.instances.get_mut(i)
            {
                inst.params.remove(p);
            }
            return;
        }
        let Some(e) = self.expr(a) else { return };
        *e = match &a.chosen {
            Some(p) => Expr::Formula(p.clone()),
            None if kind.text() => Expr::Formula(worked_out(e, kind, values)),
            None => Expr::Number(worth(e, values).unwrap_or(0.0)),
        };
    }

    fn value_now(&mut self, a: &Associating, values: &BTreeMap<String, Val>) -> String {
        let kind = a.kind;
        if kind == Holds::FamilyType {
            return a
                .chosen
                .as_ref()
                .and_then(|name| values.get(name))
                .and_then(Val::chosen)
                .map(|(family, ty)| super::choice_text(&json!({"family": family, "type": ty})))
                .unwrap_or_default();
        }
        self.expr(a).map(|e| worked_out(e, kind, values)).unwrap_or_default()
    }
}

/// How wide a row's field is beside its "=".
pub(super) fn width(ui: &Ui) -> f32 {
    let column = ui.ctx().data(|w| w.get_temp::<f32>(UiId::unique("family-group-column"))).unwrap_or(160.0);
    (column - 34.0).max(40.0)
}

/// A number typed into a field labelled by `label`, kept as typed while the field has the focus, shown as `shown` otherwise:
/// what was typed, read by `parse`, when it changed and reads.
fn typed(ui: &mut Ui, key: UiId, label: egui::Id, shown: String, w: f32, parse: impl Fn(&str) -> Option<f64>) -> Option<f64> {
    let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or(shown);
    let r = ui.add(TextEdit::singleline(&mut text).desired_width(w)).labelled_by(label);
    let read = r.changed().then(|| parse(&text)).flatten().filter(|x| x.is_finite() && x.abs() <= LIMIT);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(key, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(key));
    }
    read
}

/// What a row of a nested instance, or of a sweep's profile, draws with: the host's parameters and values, the
/// project's units and materials, and the association asked for.
pub(super) struct Rows<'a> {
    pub(super) params: &'a [(String, Holds)],
    pub(super) values: &'a BTreeMap<String, Val>,
    pub(super) units: Units,
    pub(super) materials: &'a [String],
    pub(super) asked: Option<Associating>,
}

impl Rows<'_> {
    /// Whether `e` names one of the host's parameters of `kind`: the row is tied to it.
    fn bound(&self, e: &Expr, kind: Holds) -> bool {
        matches!(e, Expr::Formula(f) if self.params.iter().any(|(n, k)| n == f.trim() && *k == kind))
    }

    /// A row of a number (`kind` a length, shown in the project's units; else as it is), with Revit's "=" at its end: tied to
    /// a parameter or worked out by a formula, it shows what that comes to, greyed.
    pub(super) fn number(&mut self, ui: &mut Ui, label: &str, e: &mut Expr, kind: Holds, id: String, slot: NestedSlot) {
        let l = ui.label(label);
        let w = width(ui);
        let units = self.units;
        let length = kind == Holds::Length;
        let show = move |x: f64| if length { units.length(x) } else { number_text(x) };
        ui.horizontal(|ui| {
            match e {
                Expr::Number(x) => {
                    let parse = move |s: &str| if length { units.parse(s) } else { s.trim().parse().ok() };
                    if let Some(x) = typed(ui, ui.make_persistent_id(("nested-row", &id, label)), l.id, show(*x), w, parse) {
                        *e = Expr::Number(x);
                    }
                }
                Expr::Formula(_) => {
                    let mut shown = worth(e, self.values).map(show).unwrap_or_else(|| "?".into());
                    ui.add_enabled(false, TextEdit::singleline(&mut shown).desired_width(w)).labelled_by(l.id);
                }
            }
            if equals(ui, label, self.bound(e, kind)) {
                let now = match e {
                    Expr::Formula(f) => Some(f.clone()),
                    Expr::Number(_) => None,
                };
                self.asked = Some(associating(&id, Field::Nested(slot), kind, label, now.as_deref(), self.params));
            }
        });
        ui.end_row();
    }

    /// A row of a family type (T24) of one of the nested family's parameters: what it is tied to, greyed, and "=" alone, which
    /// ties it to one of the host's family type parameters of its category, `of`.
    fn choice(&mut self, ui: &mut Ui, p: &Parameter, e: Option<&Expr>, default: Option<&Val>, id: String) {
        let label = &p.name;
        let l = ui.label(label);
        let w = width(ui);
        ui.horizontal(|ui| {
            let bound = match e {
                Some(Expr::Formula(name)) => Some(name.as_str()),
                _ => None,
            };
            let value = match bound {
                Some(name) => self.values.get(name),
                None => default,
            };
            let mut shown =
                value.map(bimcraft_core::family::said_choice).filter(|s| !s.is_empty()).unwrap_or_else(|| t("<None>").to_string());
            ui.add_enabled(false, TextEdit::singleline(&mut shown).desired_width(w)).labelled_by(l.id);
            if equals(ui, label, bound.is_some()) {
                let mut a = associating(&id, Field::Nested(NestedSlot::Param), Holds::FamilyType, label, bound, self.params);
                a.of = p.of;
                self.asked = Some(a);
            }
        });
        ui.end_row();
    }

    /// A row of words (a material, text, a URL) of one of the nested family's parameters, with Revit's "=": tied, it shows what
    /// the host's parameter holds, greyed; a material is picked from the project's.
    fn words(&mut self, ui: &mut Ui, label: &str, e: &mut Expr, kind: Holds, id: String) {
        let l = ui.label(label);
        let w = width(ui);
        ui.horizontal(|ui| {
            let mut text = match e {
                Expr::Formula(s) => s.clone(),
                Expr::Number(x) => number_text(*x),
            };
            if self.bound(e, kind) {
                let mut shown = worked_out(e, kind, self.values);
                ui.add_enabled(false, TextEdit::singleline(&mut shown).desired_width(w)).labelled_by(l.id);
            } else if kind == Holds::Material {
                let c =
                    ComboBox::from_id_salt(("nested-material", &id)).selected_text(text.clone()).width(w).truncate().show_ui(ui, |ui| {
                        for m in self.materials {
                            if ui.selectable_label(*m == text, m).clicked() {
                                *e = Expr::Formula(m.clone());
                            }
                        }
                    });
                c.response.labelled_by(l.id);
            } else if ui.add(TextEdit::singleline(&mut text).desired_width(w)).labelled_by(l.id).changed() {
                *e = Expr::Formula(text.clone());
            }
            if equals(ui, label, self.bound(e, kind)) {
                let now = match e {
                    Expr::Formula(f) => Some(f.clone()),
                    Expr::Number(_) => None,
                };
                self.asked = Some(associating(&id, Field::Nested(NestedSlot::Param), kind, label, now.as_deref(), self.params));
            }
        });
        ui.end_row();
    }
}

/// Whether a use of a nested family sets its parameter `p`: not one worked out, nor a family type.
pub(super) fn settable(p: &Parameter) -> bool {
    p.formula.is_none() && !p.reporting && p.kind != Holds::FamilyType
}

/// Whether a nested instance lists nested parameter `p`: those of [`settable`], and a family type, which "=" alone sets (T24).
fn bindable(p: &Parameter) -> bool {
    settable(p) || (p.kind == Holds::FamilyType && p.formula.is_none() && !p.reporting)
}

/// A row for each of a nested family's parameters `listed`: what `set`, its use `id`, has for it, or left as its type has it
/// (`own`). A family type's is tied by "=" alone.
pub(super) fn parameter_rows<'p>(
    ui: &mut Ui,
    rows: &mut Rows,
    listed: impl Iterator<Item = &'p Parameter>,
    own: &BTreeMap<String, Val>,
    set: &mut BTreeMap<String, Expr>,
    id: &str,
) {
    for p in listed {
        let row = format!("{id}/{}", p.name);
        if p.kind == Holds::FamilyType {
            rows.choice(ui, p, set.get(&p.name), own.get(&p.name), row);
            continue;
        }
        // Unset, it is what its type gives it; typed, it is the use's own.
        let had = set.get(&p.name).cloned();
        let was = had.is_some();
        let mut value = had.unwrap_or_else(|| match own.get(&p.name) {
            Some(Val::Number(x)) => Expr::Number(*x),
            Some(Val::Text(s)) => Expr::Formula(s.clone()),
            Some(Val::Currency(n)) => Expr::Formula(n.to_string()),
            Some(Val::Empty) => Expr::Formula(String::new()),
            Some(v @ Val::Choice { .. }) => Expr::Formula(bimcraft_core::family::said_choice(v)),
            None => Expr::Number(0.0),
        });
        let before = value.clone();
        if p.kind.text() {
            rows.words(ui, &p.name, &mut value, p.kind, row);
        } else {
            rows.number(ui, &p.name, &mut value, p.kind, row, NestedSlot::Param);
        }
        if was || value != before {
            set.insert(p.name.clone(), value);
        }
    }
}

impl BimApp {
    /// A selected nested instance's Properties: its type (any nested family's), Constraints (its Work Plane, X, Y, Offset and
    /// Angle, each with "="), Graphics (Visible with "="), and its family's parameters under their groups, each set here (a
    /// number, words, or "=" tied to one of the host's) or left as its type has it.
    pub(super) fn nested_properties(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, i: usize) {
        let units = self.session.model.units;
        let materials: Vec<String> = self.session.model.materials.keys().cloned().collect();
        let (values, params) = (ed.values(), ed.parameter_kinds());
        let host = host_label(ed.plane_set(), &ed.nested_instances[i].host);
        let types: Vec<(String, String)> =
            ed.placeable().flat_map(|n| n.family.types.keys().map(|t| (n.name.clone(), t.clone()))).collect();
        let nested = ed.nested.clone();
        let Some((family, ty)) = ed.shown_nested_type(i, &values) else { return };
        let Some(inst) = ed.nested_instances.get_mut(i) else { return };
        let mut rows = Rows { params: &params, values: &values, units, materials: &materials, asked: None };
        let id = i.to_string();
        group(ui, msg!("Constraints"), |ui| {
            let l = ui.label(t("Type"));
            let labelled = inst.label.clone();
            let shown = format!("{family} : {ty}");
            let enabled = labelled.is_none();
            let c = ui.add_enabled_ui(enabled, |ui| {
                ComboBox::from_id_salt(("nested-type", i)).selected_text(&shown).width(width(ui) + 26.0).truncate().show_ui(ui, |ui| {
                    for (f, ty) in &types {
                        if ui.selectable_label(*f == inst.family && *ty == inst.type_name, format!("{f} : {ty}")).clicked() {
                            // Another family's: what it set of the one before that this one hasn't goes.
                            if *f != inst.family
                                && let Some(n) = nested::find(&nested, f)
                            {
                                inst.params.retain(|k, _| n.family.parameters.iter().any(|p| p.name == *k));
                            }
                            (inst.family, inst.type_name) = (f.clone(), ty.clone());
                        }
                    }
                })
            });
            c.inner.response.labelled_by(l.id).widget_info(|| {
                let mut info = WidgetInfo::new(Role::ComboBox);
                info.enabled = enabled;
                info.current_text_value = Some(shown.clone());
                info
            });
            ui.end_row();
            if let Some(p) = &labelled {
                ui.label("");
                ui.label(RichText::new(tf("Labelled by {}", &[p])).color(pal().muted));
                ui.end_row();
            }
            ui.label(t("Work Plane"));
            ui.label(&host);
            ui.end_row();
            let [x, y] = &mut inst.at;
            rows.number(ui, t("X"), x, Holds::Length, id.clone(), NestedSlot::X);
            rows.number(ui, t("Y"), y, Holds::Length, id.clone(), NestedSlot::Y);
            rows.number(ui, t("Offset"), &mut inst.offset, Holds::Length, id.clone(), NestedSlot::Offset);
            rows.number(ui, t("Angle"), &mut inst.angle, Holds::Angle, id.clone(), NestedSlot::Angle);
        });
        group(ui, msg!("Graphics"), |ui| {
            let label = t("Visible");
            let l = ui.label(label);
            ui.horizontal(|ui| {
                let tied = inst.visible.as_ref().is_some_and(|e| rows.bound(e, Holds::YesNo));
                let mut on = inst.visible.as_ref().is_none_or(|e| worth(e, &values) != Some(0.0));
                let free = matches!(inst.visible, None | Some(Expr::Number(_)));
                if ui.add_enabled(free && !tied, egui::Checkbox::without_text(&mut on)).labelled_by(l.id).changed() {
                    inst.visible = (!on).then_some(Expr::Number(0.0));
                }
                if equals(ui, label, tied) {
                    let now = match &inst.visible {
                        Some(Expr::Formula(f)) => Some(f.clone()),
                        _ => None,
                    };
                    rows.asked = Some(associating(&id, Field::Nested(NestedSlot::Visible), Holds::YesNo, label, now.as_deref(), &params));
                }
            });
            ui.end_row();
        });
        // Its family's parameters, as Revit lists a nested instance's: under their groups, those that may be set from here.
        let (family, ty) = if inst.label.is_some() { (&family, &ty) } else { (&inst.family, &inst.type_name) };
        if let Some(n) = nested::find(&nested, family) {
            let own = n.family.values(ty, &BTreeMap::new()).unwrap_or_default();
            for g in Under::listed(n.family.parameters.iter().map(|p| p.group())) {
                let listed: Vec<&Parameter> = n.family.parameters.iter().filter(|p| p.group() == g && bindable(p)).collect();
                if listed.is_empty() {
                    continue;
                }
                group(ui, g.label(), |ui| {
                    parameter_rows(ui, &mut rows, listed.into_iter(), &own, &mut inst.params, &id);
                });
            }
        }
        if rows.asked.is_some() {
            ed.associating = rows.asked;
        }
    }

    /// The panels of a selected nested instance's contextual tab: Edit Family, which opens its family's document over this one.
    pub(super) fn nested_mode_panel(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, i: usize) {
        ribbon::panel(ui, msg!("Mode"), |ui| {
            let tip = msg!("Edit Family: the nested family opens over this one; its Load into Project loads it back here");
            if crate::big_button(ui, Icon::FamilyEditor, msg!("Edit Family"), false, tip).clicked() {
                ed.open_nested = ed.nested_instances.get(i).map(|n| n.family.clone());
            }
        });
    }

    /// The Project Browser's Families: the families nested in the open one, each with its types; its right-click menu has Edit
    /// Family and Delete.
    pub(super) fn nested_browser(&mut self, ui: &mut Ui) {
        let Some(ed) = self.active_family() else { return };
        if ed.nested.is_empty() {
            return;
        }
        let listed: Vec<(String, Vec<String>, bool)> =
            ed.nested.iter().map(|n| (n.name.clone(), n.family.types.keys().cloned().collect(), n.cut_host)).collect();
        let mut changed_cut = None;
        let mut asked: Option<(String, bool)> = None;
        egui::CollapsingHeader::new(t("Families")).id_salt("family-nested").default_open(true).show(ui, |ui| {
            for (name, types, cutting) in &listed {
                let r = egui::CollapsingHeader::new(name.as_str()).id_salt(("family-nested", name)).default_open(true).show(ui, |ui| {
                    for ty in types {
                        ui.label(ty);
                    }
                });
                r.header_response.context_menu(|ui| {
                    let mut on = *cutting;
                    if ui.checkbox(&mut on, t("Cut Host with Voids")).changed() {
                        changed_cut = Some((name.clone(), on));
                        ui.close();
                    }
                    if ui.button(t("Edit Family")).clicked() {
                        asked = Some((name.clone(), true));
                        ui.close();
                    }
                    if ui.button(t("Delete")).clicked() {
                        asked = Some((name.clone(), false));
                        ui.close();
                    }
                });
            }
        });
        let Some(ed) = self.active_family_mut() else { return };
        if let Some((name, on)) = changed_cut
            && let Some(entry) = ed.nested.iter_mut().find(|n| n.name == name)
        {
            entry.cut_host = on;
        }
        match asked {
            Some((name, true)) => ed.open_nested = Some(name),
            Some((name, false)) => {
                if let Err(text) = ed.delete_nested_family(&name) {
                    self.status = Status { text, error: true, folders: Vec::new() };
                }
            }
            None => {}
        }
    }

    /// Edit Family on nested family `name` of `host`: its own document opens over the host's, which waits under it.
    pub(super) fn open_nested_family(&mut self, mut host: FamilyEditor, name: &str) {
        let parent = self.active_doc();
        let found = nested::find(&host.nested, name).map(|n| n.family.clone());
        host.placing = None;
        self.put_family(host);
        let Some(family) = found else { return };
        // Open already over this family: brought forward.
        if let Some(open) =
            self.families.iter().find(|d| d.host == parent && d.ed.as_ref().is_some_and(|ed| ed.title() == name)).map(|d| d.id)
        {
            self.activate_doc(open);
            return;
        }
        let mut child = FamilyEditor::of(name, &family);
        child.into_host = true;
        let id = self.open_family_document(child, None);
        if let Some(d) = self.families.iter_mut().find(|d| d.id == id) {
            d.host = parent;
        }
    }

    /// Insert > Import CAD in family document `doc`: the dialog opened on the drawing at `path`, its layers listed; why not,
    /// said in the status bar.
    pub(crate) fn open_cad_dialog(&mut self, doc: tabs::DocId, path: std::path::PathBuf) {
        let base = std::sync::Arc::clone(&self.session.model);
        let Some(ed) = self.family_of_mut(doc) else {
            self.document_closed();
            return;
        };
        let profile = ed.category == bimcraft_core::family::Category::Profile;
        match super::cad_dialog::CadDialog::read(&base, path, profile) {
            Ok(d) => ed.cad_dialog = Some(d),
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
    }

    /// Insert > Load Family in family document `doc`: the family in the file at `path` loaded into it, whichever tab is active,
    /// asking first when it nests one of that name otherwise, or a shared family the file nests otherwise. Closed meanwhile,
    /// nothing is loaded anywhere.
    pub(crate) fn nest_family_file(&mut self, doc: tabs::DocId, path: &std::path::Path) {
        if self.doc(doc).is_none() {
            self.document_closed();
            return;
        }
        match read_family_file(path) {
            Ok((name, family)) => self.nest_family(name, family, exists::After::Nest { doc, sweep: false }),
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
    }
}

/// The Options Bar while Component places: the nested family and type it places.
pub(super) fn placing_options(ui: &mut Ui, ed: &mut FamilyEditor) {
    let Some((family, type_name)) = ed.placing.clone() else { return };
    let types: Vec<(String, String)> = ed.placeable().flat_map(|n| n.family.types.keys().map(|t| (n.name.clone(), t.clone()))).collect();
    ui.separator();
    let l = ui.label(t("Type"));
    let c = ComboBox::from_id_salt("nested-placing").selected_text(format!("{family} : {type_name}")).width(240.0).show_ui(ui, |ui| {
        for (f, ty) in types {
            let on = f == family && ty == type_name;
            let shown = format!("{f} : {ty}");
            if ui.selectable_label(on, shown).clicked() {
                ed.placing = Some((f.clone(), ty.clone()));
                ed.last_component = Some((f, ty));
            }
        }
    });
    c.response.labelled_by(l.id);
}

/// The name Properties' Work Plane gives the plane an instance stands on, as Placement Plane lists it (`Planes::listed`).
fn host_label(planes: bimcraft_core::family::Planes, host: &PlaneRef) -> String {
    match planes.listed().into_iter().find(|(p, _)| p == host) {
        Some((_, label)) => t(&label).to_string(),
        None => t("Reference Plane").to_string(),
    }
}
