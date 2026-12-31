//! Revit's Family Types (egui's `types_dialog.rs`): the family's types in a list with New Type, Rename Type and Delete Type beside it, a search
//! box, and one table of every parameter (Parameter, Value, Formula, Lock) under its group's heading, in the order the Properties palette
//! lists groups, each heading folding its rows. A type parameter's value is the type's, an instance parameter's (marked "(default)") the
//! value a new instance starts with; a value a formula works out shows what it comes to. Under the table New, Edit and Delete Parameter, Move
//! Up and Move Down within a group, and sorting every group.
//!
//! What is typed (a value, a formula, a lock) waits in the dialog's boxes until Apply or OK, which sends it as one `family` command (a
//! refusal, a formula that doesn't read or "Constraints are not satisfied", is said in the dialog and the draft stays as it was). New, Rename
//! and Delete Type, New, Edit and Delete Parameter, Move and Sort are one command each, run at once after Apply for what was typed; Cancel
//! undoes the commands made since the dialog opened or was last applied. Lookup tables and type catalogs are not here (nor in egui).

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_core::family::{Family, FamilyDimension, Kind, Parameter, Under, Val};
use bimcraft_core::model::Lock;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::param::{self, Editing, FILE, NAME, OWN, default_value, text_value, value_text};
use super::{MAX_REFUSAL, draft};
use crate::discipline::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::family::FamilyDoc;
use crate::forms::cut;
use crate::lang::{t, tf};

/// The widths of the table's columns: a parameter's name, its value, its formula and its lock.
const NAME_W: f32 = 230.0;
const VALUE_W: f32 = 150.0;
const FORMULA_W: f32 = 270.0;
const LOCK_W: f32 = 40.0;

/// The search box, then the boxes Parameter Properties shares (`param`), then a value and a formula for each parameter.
const SEARCH: usize = 0;
const ROWS: usize = 4;
/// The lists' places: the type, then Parameter Properties' own (`param`), then a material or picture list for each parameter.
const TYPE_PICK: usize = 0;
const VALUE_PICK: usize = 5;

fn value_at(k: usize) -> usize {
    ROWS + 2 * k
}

fn formula_at(k: usize) -> usize {
    ROWS + 2 * k + 1
}

/// What a parameter's boxes held when they were made: what Apply compares what is typed to.
struct Typed {
    value: String,
    formula: String,
}

/// A page over the table: the Name box (New Type, Rename Type), or Parameter Properties.
enum Sub {
    Naming { rename: bool },
    Param(Editing),
}

pub struct Types {
    /// The draft's family as it was when the dialog last read it.
    family: Family,
    materials: Vec<String>,
    pictures: Vec<(String, String)>,
    /// The types' names, and the one shown (the one the family's views preview).
    type_names: Vec<String>,
    ty: usize,
    /// What the type shown comes to, parameter by parameter.
    values: BTreeMap<String, Val>,
    edits: Vec<TextEdit>,
    typed: Vec<Typed>,
    /// The locks asked for, by parameter name, which Apply puts on the dimensions each labels.
    locks: BTreeMap<String, bool>,
    collapsed: BTreeSet<Under>,
    /// The parameter selected, by name: what Edit, Delete, Move Up and Move Down act on.
    selected: Option<String>,
    sub: Option<Sub>,
    /// The commands made since the dialog opened or was last applied, which Cancel takes back.
    steps: usize,
    error: Option<String>,
}

/// Whether `name` is one the search keeps: case aside, it holds what is typed (`search` is lower case and trimmed).
fn found(search: &str, name: &str) -> bool {
    search.is_empty() || name.to_lowercase().contains(search)
}

/// Parameter `name` moved up (`by` -1) or down (+1) within its group: the list as it becomes.
fn moved(params: &[Parameter], name: &str, by: isize) -> Option<Vec<Parameter>> {
    let at = params.iter().position(|p| p.name.trim() == name)?;
    let group = params.get(at)?.group();
    let same: Vec<usize> = params.iter().enumerate().filter(|(_, p)| p.group() == group).map(|(i, _)| i).collect();
    let k = same.iter().position(|i| *i == at)?;
    let other = *same.get(k.checked_add_signed(by)?)?;
    let mut out = params.to_vec();
    out.swap(at, other);
    Some(out)
}

/// Each group's parameters by name, each group keeping the places it had.
fn sorted(params: &[Parameter], ascending: bool) -> Vec<Parameter> {
    let mut out = params.to_vec();
    for group in Under::listed(params.iter().map(Parameter::group)) {
        let places: Vec<usize> = params.iter().enumerate().filter(|(_, p)| p.group() == group).map(|(i, _)| i).collect();
        let mut rows: Vec<Parameter> = places.iter().filter_map(|i| params.get(*i).cloned()).collect();
        rows.sort_by_key(|p| p.name.trim().to_lowercase());
        if !ascending {
            rows.reverse();
        }
        for (i, p) in places.into_iter().zip(rows) {
            if let Some(slot) = out.get_mut(i) {
                *slot = p;
            }
        }
    }
    out
}

impl Types {
    /// Family Types opened on the document: on the type its views preview.
    pub fn open(doc: &FamilyDoc) -> Result<Types, String> {
        let family = doc.family().cloned().ok_or_else(|| t("The document has no family.").to_string())?;
        let materials = doc.model().materials.keys().cloned().collect();
        let pictures = doc.model().images.iter().map(|(key, p)| (key.clone(), p.name().to_string())).collect();
        let ty = family.types.keys().position(|n| *n == doc.preview_type()).unwrap_or(0);
        let mut s = Types {
            family,
            materials,
            pictures,
            type_names: Vec::new(),
            ty,
            values: BTreeMap::new(),
            edits: Vec::new(),
            typed: Vec::new(),
            locks: BTreeMap::new(),
            collapsed: BTreeSet::new(),
            selected: None,
            sub: None,
            steps: 0,
            error: None,
        };
        s.rebuild();
        Ok(s)
    }

    /// The boxes made again from the family as it is: a value and a formula for each parameter, for the type shown.
    fn rebuild(&mut self) {
        self.type_names = self.family.types.keys().cloned().collect();
        self.ty = self.ty.min(self.type_names.len().saturating_sub(1));
        let ty = self.type_names.get(self.ty).cloned();
        self.values = ty.as_deref().and_then(|n| self.family.values(n, &BTreeMap::new()).ok()).unwrap_or_default();
        self.edits.resize_with(ROWS, || TextEdit::new(""));
        self.typed.clear();
        self.locks.clear();
        let own = ty.as_ref().and_then(|n| self.family.types.get(n));
        for p in &self.family.parameters {
            // A type parameter's value is the type's own, else the family's; an instance's, a reporting one's (no type sets it) or one
            // of a family with no type is the family's.
            let typed = (!p.instance && !p.reporting).then(|| own.and_then(|set| set.get(&p.name))).flatten();
            let value = value_text(p.kind, typed.unwrap_or(&p.value));
            let formula = p.formula.clone().unwrap_or_default();
            self.edits.push(TextEdit::new(value.clone()));
            self.edits.push(TextEdit::new(formula.clone()));
            self.typed.push(Typed { value, formula });
        }
    }

    fn text(&self, i: usize) -> &str {
        self.edits.get(i).map_or("", |e| e.text.as_str())
    }

    /// What a value picker stores and what it displays.
    fn value_choices(&self, kind: Kind) -> Option<Vec<(&str, &str)>> {
        match kind {
            Kind::Material => Some(self.materials.iter().map(|name| (name.as_str(), name.as_str())).collect()),
            Kind::Image => Some(self.pictures.iter().map(|(key, name)| (key.as_str(), name.as_str())).collect()),
            _ => None,
        }
    }

    /// The headings the parameters are listed under, as the palette lists them: Revit's groups, then the family's own.
    fn headings(&self) -> Vec<Under> {
        let mut all = Under::listed(self.family.parameters.iter().map(Parameter::group));
        all.dedup();
        all
    }

    /// The selected parameter's place, if it is still in the family.
    fn selected_at(&self) -> Option<usize> {
        let name = self.selected.as_deref()?;
        self.family.parameters.iter().position(|p| p.name.trim() == name)
    }

    /// What a parameter of the type shown comes to, as the table shows a value a formula works out.
    fn shown(&self, name: &str) -> String {
        match self.values.get(name) {
            Some(Val::Number(x)) => format!("{x}"),
            Some(Val::Text(s)) => s.clone(),
            Some(Val::Currency(amount)) => amount.to_string(),
            Some(v @ Val::Choice { .. }) => bimcraft_core::family::said_choice(v),
            Some(Val::Empty) | None => String::new(),
        }
    }

    /// Whether parameter `k` may be locked, and whether it is (as asked): it can when it labels a dimension, no formula works it out and it
    /// is not a reporting one.
    fn lock_state(&self, k: usize, p: &Parameter) -> (bool, bool) {
        let name = p.name.trim();
        let labelled: Vec<&FamilyDimension> =
            self.family.dimensions.iter().filter(|d| d.label.as_deref() == Some(name) && !d.alignment).collect();
        let can = !labelled.is_empty() && self.text(formula_at(k)).trim().is_empty() && !p.reporting;
        let now = labelled.iter().all(|d| d.is_locked(0));
        (can, can && self.locks.get(name).copied().unwrap_or(now))
    }

    /// Row `k` of the table: its name (selecting it), its value, its formula and its lock.
    fn row(&self, k: usize) -> Vec<Cell> {
        let Some(p) = self.family.parameters.get(k) else { return Vec::new() };
        let name = p.name.trim();
        let mark = if self.selected.as_deref() == Some(name) { "[x]" } else { "[ ]" };
        // Revit marks an instance parameter's: what is typed is the value a new instance starts with.
        let label = if p.instance { format!("{name} {}", t("(default)")) } else { name.to_string() };
        let driven = self.typed.get(k).is_some_and(|b| !b.formula.trim().is_empty());
        let value = if driven {
            Cell::text(self.shown(name), VALUE_W)
        } else {
            match p.kind {
                Kind::FamilyType => Cell::text(t("(none)"), VALUE_W),
                Kind::YesNo => {
                    Cell::Check { action: "yesno", arg: k, label: String::new(), on: self.text(value_at(k)) == "1", enabled: true }
                }
                Kind::Material | Kind::Image => Cell::Pick { pick: VALUE_PICK + k, width: VALUE_W },
                Kind::MultilineText => Cell::Area {
                    edit: value_at(k),
                    name: format!("{} {name}", t("Parameter Value")),
                    hint: String::new(),
                    width: VALUE_W,
                    rows: 3,
                },
                _ => Cell::field(value_at(k), format!("{} {name}", t("Parameter Value")), "", VALUE_W),
            }
        };
        // Words take no formula, nor does a reporting parameter: its dimension says what it is.
        let formula = if p.kind.text() || p.reporting {
            Cell::text("", FORMULA_W)
        } else {
            Cell::field(formula_at(k), format!("{} {name}", t("Parameter Formula")), "", FORMULA_W)
        };
        let (can, on) = self.lock_state(k, p);
        vec![
            Cell::button("select", k, mark, true),
            Cell::text(label, NAME_W),
            value,
            formula,
            Cell::Check { action: "lock", arg: k, label: String::new(), on, enabled: can },
        ]
    }

    fn table(&self) -> Vec<Section> {
        let some = !self.type_names.is_empty();
        let mut top = vec![
            vec![
                Cell::text(t("Type name:"), 90.0),
                Cell::Pick { pick: TYPE_PICK, width: 200.0 },
                Cell::button("new_type", 0, t("New Type"), true),
                Cell::button("rename_type", 0, t("Rename Type"), some),
                Cell::button("delete_type", 0, t("Delete Type"), some),
            ],
            vec![Cell::text(t("Search parameters"), 130.0), Cell::field(SEARCH, t("Search parameters"), t("Search…"), 260.0)],
        ];
        if self.family.category.hosted() {
            let note = t("A door or a window needs lengths named Width and Height; its formulas can read Wall Thickness, the wall's.");
            top.push(vec![Cell::text(note, NAME_W + VALUE_W + FORMULA_W)]);
        }
        let heads = vec![
            Cell::head(t("Parameter"), NAME_W + 40.0),
            Cell::head(t("Value"), VALUE_W),
            Cell::head(t("Formula"), FORMULA_W),
            Cell::head(t("Lock"), LOCK_W),
        ];
        let mut out = vec![Section::new("", top), Section::new("", vec![heads])];
        let search = self.text(SEARCH).trim().to_lowercase();
        let mut shown = false;
        for (gi, g) in self.headings().iter().enumerate() {
            let rows: Vec<usize> = self
                .family
                .parameters
                .iter()
                .enumerate()
                .filter(|(_, p)| p.group() == *g && found(&search, &p.name))
                .map(|(k, _)| k)
                .collect();
            if rows.is_empty() {
                continue;
            }
            shown = true;
            let open = !self.collapsed.contains(g);
            let mut lines = vec![vec![Cell::button("fold", gi, format!("{} {}", if open { "-" } else { "+" }, t(g.label())), true)]];
            if open {
                lines.extend(rows.into_iter().map(|k| self.row(k)));
            }
            out.push(Section::new("", lines));
        }
        if !shown {
            out.push(Section::new("", vec![vec![Cell::text(t("Nothing matches the search."), NAME_W)]]));
        }
        let chosen = self.selected_at().is_some();
        out.push(Section::new(
            "",
            vec![vec![
                Cell::button("new_param", 0, t("New Parameter"), true),
                Cell::button("edit_param", 0, t("Edit Parameter"), chosen),
                Cell::button("delete_param", 0, t("Delete Parameter"), chosen),
                Cell::button("up", 0, t("Move Up"), chosen),
                Cell::button("down", 0, t("Move Down"), chosen),
                Cell::button("sort", 1, t("Ascending"), true),
                Cell::button("sort", 0, t("Descending"), true),
            ]],
        ));
        out
    }

    /// The Name page: a new type's name (a copy of the type shown) or the type's new name.
    fn naming(&self) -> Vec<Section> {
        vec![Section::new(t("Name"), vec![vec![Cell::text(t("Name:"), 90.0), Cell::field(NAME, t("Name:"), "", 240.0)]])]
    }

    /// Tells the document's views which type to preview: the one picked here.
    fn preview(&self, host: &mut dyn Host) {
        if let Some(name) = self.type_names.get(self.ty) {
            let _ = host.execute("preview_type", &json!({"name": name}));
        }
    }

    /// One `family` command on the draft, then the dialog reads the family again. A refusal is the core's words.
    fn run(&mut self, host: &mut dyn Host, patch: Value) -> Result<(), String> {
        host.execute("family", &patch).map_err(|why| cut(&why, MAX_REFUSAL))?;
        self.steps += 1;
        if let Some(family) = draft(&*host) {
            self.family = family;
        }
        self.rebuild();
        Ok(())
    }

    /// What was typed (values, formulas, locks) as one `family` patch, or none when nothing changed; why it can't be read.
    fn patch(&self) -> Result<Option<Value>, String> {
        let ty = self.type_names.get(self.ty);
        let mut parameters = self.family.parameters.clone();
        let mut changed = false;
        let mut own = Map::new();
        for (k, p) in parameters.iter_mut().enumerate() {
            let Some(was) = self.typed.get(k) else { continue };
            let (value, formula) = (self.text(value_at(k)), self.text(formula_at(k)).trim());
            if formula != was.formula.trim() && !(p.kind.text() || p.reporting) {
                p.formula = Some(formula.to_string()).filter(|f| !f.is_empty());
                changed = true;
            }
            // A value a formula works out is not typed.
            let value_changed = if p.kind == Kind::MultilineText { value != was.value } else { value.trim() != was.value.trim() };
            if value_changed && p.formula.is_none() && p.kind != Kind::FamilyType {
                let read = text_value(p.kind, value, &p.name)?;
                if !p.instance && !p.reporting && ty.is_some() {
                    // A type's note cleared goes back to the family's, as any other blank value does.
                    let read = read.filter(|_| !(p.kind == Kind::MultilineText && value.is_empty()));
                    own.insert(p.name.clone(), read.unwrap_or(Value::Null));
                } else {
                    p.value = read.unwrap_or_else(|| default_value(p.kind));
                    changed = true;
                }
            }
        }
        let mut dimensions = self.family.dimensions.clone();
        let mut locked = false;
        for d in &mut dimensions {
            let Some(name) = d.label.clone() else { continue };
            let Some(want) = self.locks.get(&name).copied() else { continue };
            if d.alignment || d.is_locked(0) == want {
                continue;
            }
            d.locked.retain(|l| l.segment != 0);
            if want {
                let length = match self.values.get(&name) {
                    Some(Val::Number(x)) if x.is_finite() && *x >= 0.0 => *x,
                    _ => 0.0,
                };
                d.locked.insert(0, Lock { segment: 0, length });
            }
            locked = true;
        }
        let mut patch = Map::new();
        if changed {
            patch.insert("parameters".into(), serde_json::to_value(&parameters).map_err(|e| e.to_string())?);
        }
        if let (false, Some(ty)) = (own.is_empty(), ty) {
            let mut types = Map::new();
            types.insert(ty.clone(), Value::Object(own));
            patch.insert("types".into(), Value::Object(types));
        }
        if locked {
            patch.insert("dimensions".into(), serde_json::to_value(&dimensions).map_err(|e| e.to_string())?);
        }
        Ok((!patch.is_empty()).then_some(Value::Object(patch)))
    }

    /// Apply: what was typed goes to the draft as one command. False when it was refused (said in the dialog; nothing changed).
    fn apply(&mut self, host: &mut dyn Host) -> bool {
        let patch = match self.patch() {
            Ok(patch) => patch,
            Err(why) => {
                self.error = Some(why);
                return false;
            }
        };
        if let Some(patch) = patch
            && let Err(why) = self.run(host, patch)
        {
            self.error = Some(why);
            return false;
        }
        self.error = None;
        true
    }

    /// Cancel: the commands made since the dialog opened or was last applied are taken back.
    fn cancel(&mut self, host: &mut dyn Host) {
        for _ in 0..std::mem::take(&mut self.steps) {
            let _ = host.execute("undo", &json!({}));
        }
    }

    /// The Name page's OK: a type added as a copy of the one shown, or the one shown renamed.
    fn name_ok(&mut self, rename: bool, host: &mut dyn Host) -> Result<(), String> {
        let name = self.text(NAME).trim().to_string();
        let now = self.type_names.get(self.ty).cloned().unwrap_or_default();
        if name.is_empty() {
            return Err(t("A type needs a name.").to_string());
        }
        if self.type_names.iter().any(|n| *n == name && !(rename && *n == now)) {
            return Err(tf("The family has a type named {} already.", &[&name]));
        }
        // What was typed for the type shown belongs to it: it goes first.
        if !self.apply(host) {
            return Err(self.error.clone().unwrap_or_default());
        }
        let values = self.family.types.get(&now).cloned().unwrap_or_default();
        let mut types = Map::new();
        if rename {
            types.insert(now, Value::Null);
        }
        types.insert(name.clone(), Value::Object(values.into_iter().collect()));
        let mut patch = Map::new();
        patch.insert("types".into(), Value::Object(types));
        self.run(host, Value::Object(patch))?;
        // Revit's New Type starts from the type shown; the new one is the one shown now.
        self.ty = self.type_names.iter().position(|n| *n == name).unwrap_or(0);
        self.rebuild();
        self.preview(host);
        Ok(())
    }

    /// Parameter Properties' OK: the parameter added or changed.
    fn param_ok(&mut self, e: &Editing, host: &mut dyn Host) -> Result<(), String> {
        let patch = param::commit(e, self.text(NAME), self.text(OWN), &self.family)?;
        if !self.apply(host) {
            return Err(self.error.clone().unwrap_or_default());
        }
        self.run(host, patch)?;
        self.selected = Some(self.text(NAME).trim().to_string());
        Ok(())
    }

    /// A button of the table.
    fn press_table(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "fold" => {
                if let Some(g) = self.headings().get(arg).cloned()
                    && !self.collapsed.remove(&g)
                {
                    self.collapsed.insert(g);
                }
            }
            "select" => self.selected = self.family.parameters.get(arg).map(|p| p.name.trim().to_string()),
            "yesno" => {
                if let Some(e) = self.edits.get_mut(value_at(arg)) {
                    let on = e.text == "1";
                    e.replace_text((if on { "0" } else { "1" }).to_string());
                }
            }
            "lock" => {
                if let Some(p) = self.family.parameters.get(arg) {
                    let (can, on) = self.lock_state(arg, p);
                    if can {
                        self.locks.insert(p.name.trim().to_string(), !on);
                    }
                }
            }
            "new_type" | "rename_type" => {
                let rename = action == "rename_type";
                let now = self.type_names.get(self.ty).cloned().unwrap_or_default();
                let start = if rename {
                    now
                } else {
                    (2..).map(|k| format!("{now} {k}")).find(|x| !self.type_names.contains(x)).unwrap_or_default()
                };
                if let Some(e) = self.edits.get_mut(NAME) {
                    e.replace_text(start);
                    e.focused = true;
                }
                self.sub = Some(Sub::Naming { rename });
            }
            "delete_type" => {
                if self.type_names.len() <= 1 {
                    self.error = Some(t("The last type can't be deleted: a family needs a type to place.").to_string());
                } else if self.apply(host) {
                    let mut types = Map::new();
                    types.insert(self.type_names.get(self.ty).cloned().unwrap_or_default(), Value::Null);
                    let mut patch = Map::new();
                    patch.insert("types".into(), Value::Object(types));
                    match self.run(host, Value::Object(patch)) {
                        Ok(()) => self.preview(host),
                        Err(why) => self.error = Some(why),
                    }
                }
            }
            "new_param" | "edit_param" => {
                let editing = if action == "new_param" {
                    Some(Editing::new())
                } else {
                    self.selected_at().and_then(|k| self.family.parameters.get(k)).map(Editing::of)
                };
                if let Some(e) = editing {
                    let name = e.was.clone().unwrap_or_default();
                    for (i, text) in [(NAME, name), (OWN, String::new()), (FILE, String::new())] {
                        if let Some(b) = self.edits.get_mut(i) {
                            b.replace_text(text);
                        }
                    }
                    self.sub = Some(Sub::Param(e));
                }
            }
            "delete_param" => {
                if let Some(name) = self.selected.clone()
                    && self.apply(host)
                {
                    let mut patch = Map::new();
                    patch.insert("delete_parameter".into(), json!([name]));
                    match self.run(host, Value::Object(patch)) {
                        Ok(()) => self.selected = None,
                        Err(why) => self.error = Some(tf("{} can't be deleted: {}", &[&name, &why])),
                    }
                }
            }
            "up" | "down" => {
                let by = if action == "up" { -1 } else { 1 };
                let list = self.selected.as_deref().and_then(|name| moved(&self.family.parameters, name, by));
                if let Some(list) = list {
                    self.reorder(list, host);
                }
            }
            "sort" => {
                let list = sorted(&self.family.parameters, arg == 1);
                self.reorder(list, host);
            }
            "apply" => {
                if self.apply(host) {
                    self.steps = 0;
                }
            }
            "ok" => {
                if self.apply(host) {
                    return Outcome::Close;
                }
            }
            "cancel" | "escape" => {
                self.cancel(host);
                return Outcome::Close;
            }
            _ => {}
        }
        Outcome::Keep
    }

    /// The parameters in a new order: one command, after what was typed.
    fn reorder(&mut self, list: Vec<Parameter>, host: &mut dyn Host) {
        if list == self.family.parameters || !self.apply(host) {
            return;
        }
        let patch = serde_json::to_value(&list).map(|v| json!({ "parameters": v }));
        match patch.map_err(|e| e.to_string()).and_then(|p| self.run(host, p)) {
            Ok(()) => {}
            Err(why) => self.error = Some(why),
        }
    }
}

impl Discipline for Types {
    fn title(&self) -> String {
        t("Family Types").to_string()
    }

    fn width(&self) -> f32 {
        900.0
    }

    fn sections(&self) -> Vec<Section> {
        match &self.sub {
            Some(Sub::Naming { .. }) => self.naming(),
            Some(Sub::Param(e)) => param::sections(e, &self.edits),
            None => self.table(),
        }
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        if let Some(Sub::Param(e)) = &self.sub {
            return param::choice(e, pick, &self.family);
        }
        if self.sub.is_some() {
            return None;
        }
        if pick == TYPE_PICK {
            return Some(Choice {
                name: t("Type Name").to_string(),
                options: self.type_names.clone(),
                current: Some(self.ty).filter(|i| *i < self.type_names.len()),
            });
        }
        let k = pick.checked_sub(VALUE_PICK)?;
        let p = self.family.parameters.get(k)?;
        let mut options = vec![t("(none)").to_string()];
        let entries = self.value_choices(p.kind)?;
        options.extend(entries.iter().map(|(_, label)| (*label).to_string()));
        let now = self.text(value_at(k)).trim();
        let current = if now.is_empty() { Some(0) } else { entries.iter().position(|(key, _)| *key == now).map(|i| i + 1) };
        Some(Choice { name: format!("{} {}", t("Parameter Value"), p.name.trim()), options, current })
    }

    fn choose(&mut self, pick: usize, option: usize, host: &mut dyn Host) {
        if let Some(Sub::Param(e)) = self.sub.as_mut() {
            param::choose(e, pick, option, &self.family, &mut self.edits);
            return;
        }
        if self.sub.is_some() {
            return;
        }
        if pick == TYPE_PICK {
            // What was typed for the type shown is applied before another is shown.
            if option < self.type_names.len() && self.apply(host) {
                self.ty = option;
                self.rebuild();
                self.preview(host);
            }
            return;
        }
        let Some(k) = pick.checked_sub(VALUE_PICK) else { return };
        let Some(entries) = self.family.parameters.get(k).and_then(|p| self.value_choices(p.kind)) else { return };
        let name = if option == 0 {
            String::new()
        } else {
            let Some((key, _)) = entries.get(option - 1) else { return };
            (*key).to_string()
        };
        if let Some(e) = self.edits.get_mut(value_at(k)) {
            e.replace_text(name);
        }
    }

    fn picked(&mut self, action: &str, _arg: usize, path: std::path::PathBuf, _host: &mut dyn Host) -> Outcome {
        if action == "shared_file" {
            let text = path.to_string_lossy().into_owned();
            if let Some(e) = self.edits.get_mut(FILE) {
                e.replace_text(text.clone());
            }
            if let Some(Sub::Param(e)) = self.sub.as_mut() {
                param::read_file(e, &text);
            }
        }
        Outcome::Keep
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        self.error = None;
        let Some(sub) = self.sub.take() else { return self.press_table(action, arg, host) };
        match sub {
            Sub::Naming { rename } => match action {
                "sub_ok" => {
                    if let Err(why) = self.name_ok(rename, host) {
                        self.error = Some(why);
                        self.sub = Some(Sub::Naming { rename });
                    }
                }
                "sub_cancel" | "cancel" | "escape" => {}
                _ => self.sub = Some(Sub::Naming { rename }),
            },
            Sub::Param(mut e) => match action {
                "sub_ok" => {
                    if let Err(why) = self.param_ok(&e, host) {
                        self.error = Some(why);
                        self.sub = Some(Sub::Param(e));
                    }
                }
                "sub_cancel" | "cancel" | "escape" => {}
                other => {
                    param::press(&mut e, other, arg, &self.edits);
                    self.sub = Some(Sub::Param(e));
                }
            },
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        if self.sub.is_some() {
            return vec![Foot::new("sub_cancel", t("Cancel"), false), Foot::new("sub_ok", t("OK"), true)];
        }
        vec![Foot::new("cancel", t("Cancel"), false), Foot::new("apply", t("Apply"), false), Foot::new("ok", t("OK"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
