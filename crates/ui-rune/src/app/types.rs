//! Type Properties' state and what its handlers do, a slice of `App` (the dialog is `ui/types.rs`, the types as a form are
//! `typeprops.rs`): the selected element's type, its scalar fields typed in boxes, and Apply, which sends the `type` command only
//! the fields that differ. A refusal, or a field that is no number, is said in the dialog.

use rune::TextEdit;
use serde_json::{Value, json};

use super::App;
use crate::forms;
use crate::framing;
use crate::lang::t;
use crate::props::{Kind, Row};
use crate::typeprops::{self, TypeKey};

/// The most characters of a refusal the dialog shows.
const MAX_REFUSAL: usize = 2_000;

/// One field of the type that can be typed, with the text being typed in it.
pub struct TypeField {
    pub name: String,
    pub kind: Kind,
    pub edit: TextEdit,
}

/// A layer of a wall, floor or roof type: the fields this dialog edits, and the layer as the project has it (its id, GUID and
/// function kept as they are).
pub struct LayerRow {
    pub json: Value,
    pub function: TextEdit,
    pub material: TextEdit,
    pub thickness: TextEdit,
    pub framed: bool,
}

/// The Framing row of a wall, floor or roof type: the type chosen, the names it may be, and its layers.
pub struct FramingEdit {
    pub current: String,
    pub names: Vec<String>,
    pub layers: Vec<LayerRow>,
    pub open: bool,
}

/// The one Framing Rule of a Framing System type: the rule chosen and the names it may be.
pub struct RuleEdit {
    pub current: String,
    pub names: Vec<String>,
    pub open: bool,
}

/// A row of a Framing Rule's Sections by role.
pub struct SectionRow {
    pub role: String,
    pub width: TextEdit,
    pub depth: TextEdit,
    pub plies: TextEdit,
    pub plies_axis: String,
    pub material: TextEdit,
    pub density: TextEdit,
}

/// Type Properties, open on one type.
pub struct TypeDialog {
    pub key: TypeKey,
    /// The names of the category's types: what the dialog can show instead.
    pub names: Vec<String>,
    /// The project's units, to read the lengths typed here.
    pub units: bimcraft_core::units::Units,
    /// The type as the project holds it: what Apply compares the typed fields with.
    pub json: Value,
    pub fields: Vec<TypeField>,
    /// Every field of the type, as the Properties panel shows an element's.
    pub rows: Vec<Row>,
    /// The list of types is open.
    pub open: bool,
    /// Framing and its layers, of a wall, a floor or a roof type.
    pub framing: Option<FramingEdit>,
    /// The rule of a Framing System type.
    pub rule: Option<RuleEdit>,
    /// The Sections by role of a Framing Rule.
    pub sections: Option<Vec<SectionRow>>,
    /// The Framing System type this rule is edited from: OK or Cancel returns to it.
    pub back: Option<TypeKey>,
    /// The section row whose role list is open, and whose plies axis list is.
    pub section_open: Option<usize>,
    pub axis_open: Option<usize>,
    pub error: Option<String>,
    /// The last Apply went through (or had nothing to change).
    pub done: bool,
}

impl App {
    /// Opens Type Properties on `key`; false when the project has no such type.
    pub fn open_type(&mut self, key: TypeKey) -> bool {
        self.open_type_from(key, None)
    }

    /// Opens Type Properties on `key`, with `back` the type a rule returns to when it is closed.
    pub fn open_type_from(&mut self, key: TypeKey, back: Option<TypeKey>) -> bool {
        let Some(f) = typeprops::fields(&self.session.model, &key) else { return false };
        let names = typeprops::names(&self.session.model, &key.category);
        let m = &self.session.model;
        let units = m.units;
        // The fields this dialog edits itself are left out of the plain ones.
        let special: &[&str] = match key.category.as_str() {
            "wall" | "floor" | "roof" => &["framing"],
            "framingsystem" => &["framing_type"],
            _ => &[],
        };
        let fields: Vec<TypeField> = f
            .editable
            .into_iter()
            .filter(|(name, ..)| !special.contains(&name.as_str()))
            .map(|(name, kind, text)| TypeField { name, kind, edit: TextEdit::new(text) })
            .collect();
        let framing = matches!(key.category.as_str(), "wall" | "floor" | "roof").then(|| {
            let layers: Vec<LayerRow> = f.json["layers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| LayerRow {
                    function: TextEdit::new(l["function"].as_str().unwrap_or("")),
                    material: TextEdit::new(l["material"].as_str().unwrap_or("")),
                    thickness: TextEdit::new(l["thickness"].as_f64().map_or_else(String::new, |x| units.length(x))),
                    framed: l["framed"].as_bool().unwrap_or(false),
                    json: l.clone(),
                })
                .collect();
            FramingEdit {
                current: f.json["framing"].as_str().unwrap_or("").to_string(),
                names: typeprops::names(m, "framing"),
                layers,
                open: false,
            }
        });
        let rule = (key.category == "framingsystem").then(|| RuleEdit {
            current: f.json["framing_type"].as_str().unwrap_or("").to_string(),
            names: typeprops::names(m, "framing"),
            open: false,
        });
        let sections = (key.category == "framing").then(|| {
            let mut rows = Vec::new();
            let sections = &f.json["sections"];
            if let Value::Object(map) = sections {
                // The roles in the order the core lists them, then any a file added.
                let mut keys: Vec<String> = framing::roles().into_iter().map(String::from).collect();
                for k in map.keys() {
                    if !keys.contains(k) {
                        keys.push(k.clone());
                    }
                }
                for role in keys {
                    let Some(s) = map.get(&role) else { continue };
                    rows.push(SectionRow {
                        role: role.clone(),
                        width: TextEdit::new(s["width"].as_f64().map_or_else(String::new, |x| units.length(x))),
                        depth: TextEdit::new(s["depth"].as_f64().map_or_else(String::new, |x| units.length(x))),
                        plies: TextEdit::new(s["plies"].as_u64().unwrap_or(1).to_string()),
                        plies_axis: s["plies_axis"].as_str().unwrap_or("width").to_string(),
                        material: TextEdit::new(s["material"].as_str().unwrap_or("")),
                        density: TextEdit::new(s["density"].as_f64().map_or_else(String::new, |x| format!("{x}"))),
                    });
                }
            }
            rows
        });
        self.close_menu();
        self.dialogs.clear();
        self.dialogs.types = Some(TypeDialog {
            key,
            names,
            units,
            json: f.json,
            fields,
            rows: f.rows,
            open: false,
            framing,
            rule,
            sections,
            back,
            section_open: None,
            axis_open: None,
            error: None,
            done: false,
        });
        true
    }

    /// Edit Type: Type Properties on the type of the selected element. Says in the status bar when that is not one element with a type.
    pub fn open_type_of_selection(&mut self) -> bool {
        let key = match self.selection.as_slice() {
            [id] => typeprops::of_element(&self.session.model, *id),
            _ => None,
        };
        match key {
            Some(key) => self.open_type(key),
            None => {
                self.message = Some(t("Select one element that has a type first").to_string());
                false
            }
        }
    }

    /// Shows another type of the same category.
    pub fn switch_type(&mut self, name: &str) -> bool {
        let Some(d) = &self.dialogs.types else { return false };
        let key = TypeKey { category: d.key.category.clone(), name: name.to_string() };
        self.open_type(key)
    }

    pub fn toggle_type_list(&mut self) {
        if let Some(d) = self.dialogs.types.as_mut() {
            d.open = !d.open;
        }
    }

    pub fn close_type_list(&mut self) {
        if let Some(d) = self.dialogs.types.as_mut() {
            d.open = false;
        }
    }

    /// Apply: the fields that differ from the type go to the core in one `type` command, which changes the type everywhere it is used.
    /// The dialog then shows the type as the project now holds it. True when it went through, or there was nothing to change.
    pub fn apply_type(&mut self) -> bool {
        let Some(d) = self.dialogs.types.as_mut() else { return false };
        let typed: Vec<(String, Kind, String)> = d.fields.iter().map(|f| (f.name.clone(), f.kind, f.edit.text.clone())).collect();
        let mut params = match typeprops::differing(&d.json, &typed) {
            Ok(params) => params,
            Err(why) => {
                (d.error, d.done) = (Some(why), false);
                return false;
            }
        };
        // The Framing row and its layers, of a wall, a floor or a roof.
        if let Some(framing) = &d.framing {
            if !framing.current.is_empty() && !framing.layers.iter().any(|l| l.framed) {
                (d.error, d.done) = (Some(t("Mark a structural layer Framed before choosing a framing type.").to_string()), false);
                return false;
            }
            let was = d.json["framing"].as_str().unwrap_or("").to_string();
            if was != framing.current {
                params.insert("framing".into(), if framing.current.is_empty() { Value::Null } else { json!(framing.current) });
            }
            if framing.layers.is_empty() {
            } else {
                let mut layers = Vec::new();
                for row in &framing.layers {
                    let mut layer = row.json.clone();
                    let function = row.function.text.trim().to_lowercase();
                    if !["structure", "substrate", "thermal", "membrane", "finish"].contains(&function.as_str()) {
                        (d.error, d.done) =
                            (Some(t("A layer's function is Structure, Substrate, Thermal, Membrane or Finish.").to_string()), false);
                        return false;
                    }
                    let thickness = match d.units_parse(&row.thickness.text, t("Thickness")) {
                        Ok(x) => x,
                        Err(why) => {
                            (d.error, d.done) = (Some(why), false);
                            return false;
                        }
                    };
                    layer["function"] = json!(function);
                    layer["material"] = json!(row.material.text.trim());
                    layer["thickness"] = json!(thickness);
                    layer["framed"] = json!(row.framed);
                    layers.push(layer);
                }
                params.insert("layers".into(), Value::Array(layers));
            }
        }
        // The one rule of a Framing System type.
        if let Some(rule) = &d.rule {
            if rule.current.is_empty() {
                (d.error, d.done) = (Some(t("A Framing System type needs a Framing Rule.").to_string()), false);
                return false;
            }
            params.insert("framing_type".into(), json!(rule.current));
        }
        // A Framing Rule's Sections by role.
        if let Some(sections) = &d.sections {
            let mut map = serde_json::Map::new();
            for row in sections {
                let width = match d.units_parse(&row.width.text, t("Width")) {
                    Ok(x) if x > 0.0 => x,
                    Ok(_) => {
                        (d.error, d.done) = (Some(t("A section's width is above zero.").to_string()), false);
                        return false;
                    }
                    Err(why) => {
                        (d.error, d.done) = (Some(why), false);
                        return false;
                    }
                };
                let depth = match d.units_parse(&row.depth.text, t("Depth")) {
                    Ok(x) if x > 0.0 => x,
                    Ok(_) => {
                        (d.error, d.done) = (Some(t("A section's depth is above zero.").to_string()), false);
                        return false;
                    }
                    Err(why) => {
                        (d.error, d.done) = (Some(why), false);
                        return false;
                    }
                };
                let plies = match row.plies.text.trim().parse::<u32>() {
                    Ok(n) if (1..=8).contains(&n) => n,
                    _ => {
                        (d.error, d.done) = (Some(t("A section's plies are a whole number from 1 to 8.").to_string()), false);
                        return false;
                    }
                };
                let density = row.density.text.trim();
                let density = if density.is_empty() {
                    Value::Null
                } else {
                    match density.replace(',', ".").parse::<f64>() {
                        Ok(x) if x.is_finite() && x >= 0.0 => json!(x),
                        _ => {
                            (d.error, d.done) = (Some(t("A section's density is kg/m³.").to_string()), false);
                            return false;
                        }
                    }
                };
                map.insert(
                    row.role.clone(),
                    json!({
                        "width": width,
                        "depth": depth,
                        "plies": plies,
                        "plies_axis": row.plies_axis,
                        "material": row.material.text.trim(),
                        "density": density
                    }),
                );
            }
            params.insert("sections".into(), Value::Object(map));
        }
        if params.is_empty() {
            (d.error, d.done) = (None, true);
            return true;
        }
        params.insert("category".into(), json!(d.key.category));
        params.insert("name".into(), json!(d.key.name));
        let (key, back) = (d.key.clone(), d.back.clone());
        let params = Value::Object(params);
        match self.execute("type", &params) {
            Ok(_) => {
                // A system type or a rule changed: the systems it makes are laid out again.
                self.rebuild_framing_systems(&key.category, &key.name);
                if let Some(back) = back {
                    self.open_type(back);
                } else {
                    self.open_type(key);
                }
                if let Some(d) = self.dialogs.types.as_mut() {
                    d.done = true;
                }
                true
            }
            Err(why) => {
                if let Some(d) = self.dialogs.types.as_mut() {
                    (d.error, d.done) = (Some(forms::cut(&why, MAX_REFUSAL)), false);
                }
                false
            }
        }
    }

    /// Close: a rule edited from a system type returns to it, else the dialog closes.
    pub fn close_type(&mut self) {
        let back = self.dialogs.types.as_ref().and_then(|d| d.back.clone());
        match back {
            Some(back) => {
                self.open_type(back);
            }
            None => self.close_dialogs(),
        }
    }

    /// Whether a section's or a layer's list is the one open.
    pub fn toggle_framing_list(&mut self, open: &str) {
        if let Some(d) = self.dialogs.types.as_mut() {
            match open {
                "rule" => {
                    if let Some(r) = d.rule.as_mut() {
                        r.open = !r.open;
                    }
                }
                "framing" => {
                    if let Some(f) = d.framing.as_mut() {
                        f.open = !f.open;
                    }
                }
                _ => {}
            }
        }
    }

    pub fn close_framing_list(&mut self) {
        if let Some(d) = self.dialogs.types.as_mut() {
            if let Some(r) = d.rule.as_mut() {
                r.open = false;
            }
            if let Some(f) = d.framing.as_mut() {
                f.open = false;
            }
        }
    }

    /// The rule of a Framing System type chosen.
    pub fn choose_framing_rule(&mut self, name: &str) {
        if let Some(d) = self.dialogs.types.as_mut()
            && let Some(r) = d.rule.as_mut()
        {
            r.current = name.to_string();
            r.open = false;
        }
    }

    /// The framing type of a wall, a floor or a roof chosen (empty: None).
    pub fn choose_framing(&mut self, name: &str) {
        if let Some(d) = self.dialogs.types.as_mut()
            && let Some(f) = d.framing.as_mut()
        {
            f.current = name.to_string();
            f.open = false;
        }
    }

    /// A layer's Framed ticked: only one layer of a type is.
    pub fn toggle_layer_framed(&mut self, row: usize) {
        if let Some(d) = self.dialogs.types.as_mut()
            && let Some(f) = d.framing.as_mut()
        {
            let on = f.layers.get(row).is_some_and(|l| !l.framed);
            for (i, layer) in f.layers.iter_mut().enumerate() {
                layer.framed = on && i == row;
            }
        }
    }

    /// Edit: Type Properties of the rule, which returns here when it closes.
    pub fn edit_framing_rule(&mut self) {
        let Some(d) = self.dialogs.types.as_ref() else { return };
        let name = d.rule.as_ref().map(|r| r.current.clone()).unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let back = Some(d.key.clone());
        self.open_type_from(TypeKey { category: "framing".into(), name }, back);
    }

    /// New: a framing rule with a free name, opened, which returns here when it closes.
    pub fn new_framing_rule(&mut self) -> bool {
        let Some(d) = self.dialogs.types.as_ref() else { return false };
        let base = framing::free_name("2x4 @ 406", self.session.model.types.framing.keys());
        let back = Some(d.key.clone());
        match self.execute("type", &json!({"category": "framing", "name": base})) {
            Ok(_) => self.open_type_from(TypeKey { category: "framing".into(), name: base }, back),
            Err(why) => {
                if let Some(d) = self.dialogs.types.as_mut() {
                    d.error = Some(forms::cut(&why, MAX_REFUSAL));
                }
                false
            }
        }
    }

    /// Delete: the rule the Framing System type names, which the core refuses while a type uses it.
    pub fn delete_framing_rule(&mut self) {
        let Some(d) = self.dialogs.types.as_ref() else { return };
        let name = d.rule.as_ref().map(|r| r.current.clone()).unwrap_or_default();
        let key = d.key.clone();
        if name.is_empty() {
            return;
        }
        match self.execute("delete_type", &json!({"category": "framing", "type": name})) {
            Ok(_) => {
                let category = key.category.clone();
                let name = key.name.clone();
                self.rebuild_framing_systems(&category, &name);
                self.open_type(key);
            }
            Err(why) => {
                if let Some(d) = self.dialogs.types.as_mut() {
                    d.error = Some(forms::cut(&why, MAX_REFUSAL));
                }
            }
        }
    }

    /// Insert Section: a new role's section, with the core's defaults.
    pub fn add_section(&mut self) {
        if let Some(d) = self.dialogs.types.as_mut() {
            let taken: Vec<&str> = d.sections.as_ref().into_iter().flatten().map(|s| s.role.as_str()).collect();
            let Some(role) = framing::roles().into_iter().find(|r| !taken.contains(r)) else { return };
            let units = self.session.model.units;
            if let Some(sections) = d.sections.as_mut() {
                sections.push(SectionRow {
                    role: role.to_string(),
                    width: TextEdit::new(units.length(38.0)),
                    depth: TextEdit::new(units.length(89.0)),
                    plies: TextEdit::new("1"),
                    plies_axis: "width".to_string(),
                    material: TextEdit::new(""),
                    density: TextEdit::new(""),
                });
            }
        }
    }

    /// The × of a section.
    pub fn remove_section(&mut self, row: usize) {
        if let Some(d) = self.dialogs.types.as_mut()
            && let Some(sections) = d.sections.as_mut()
            && row < sections.len()
        {
            sections.remove(row);
        }
    }

    /// A section's role chosen.
    pub fn choose_section_role(&mut self, row: usize, role: &str) {
        if let Some(d) = self.dialogs.types.as_mut()
            && let Some(sections) = d.sections.as_mut()
            && let Some(s) = sections.get_mut(row)
        {
            s.role = role.to_string();
        }
        if let Some(d) = self.dialogs.types.as_mut() {
            d.section_open = None;
        }
    }

    /// A section's role list is opened or closed.
    pub fn toggle_section_open(&mut self, row: usize) {
        if let Some(d) = self.dialogs.types.as_mut() {
            d.section_open = if d.section_open == Some(row) { None } else { Some(row) };
            d.axis_open = None;
        }
    }

    /// A section's plies axis list is opened or closed.
    pub fn toggle_axis_open(&mut self, row: usize) {
        if let Some(d) = self.dialogs.types.as_mut() {
            d.axis_open = if d.axis_open == Some(row) { None } else { Some(row) };
            d.section_open = None;
        }
    }

    pub fn close_section_lists(&mut self) {
        if let Some(d) = self.dialogs.types.as_mut() {
            d.section_open = None;
            d.axis_open = None;
        }
    }

    /// A section's plies axis chosen.
    pub fn choose_plies_axis(&mut self, row: usize, axis: &str) {
        if let Some(d) = self.dialogs.types.as_mut()
            && let Some(sections) = d.sections.as_mut()
            && let Some(s) = sections.get_mut(row)
        {
            s.plies_axis = if axis == t("Depth") { "depth".to_string() } else { "width".to_string() };
        }
        if let Some(d) = self.dialogs.types.as_mut() {
            d.axis_open = None;
        }
    }
}

impl TypeDialog {
    /// A length typed in the project's units, as `type` takes it: mm.
    fn units_parse(&self, text: &str, what: &str) -> Result<f64, String> {
        let text = text.trim();
        self.units.parse(text).filter(|x| x.is_finite()).ok_or_else(|| format!("{}: `{}` is not a length", what, text))
    }
}

#[cfg(test)]
mod tests;
