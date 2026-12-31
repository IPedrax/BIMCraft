//! The form a plugin function's `params` make: the window draws a field for each property of the schema, and the values
//! are the call's parameters. The schema is free JSON, so what the window doesn't understand is a text field that says
//! so: it never refuses a plugin whose parameters it can't read.

use bimcraft_core::model::{Element, Model};
use bimcraft_plugin::{Choice, Function};
use egui::{Align, ComboBox, Context, Id as UiId, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{Map, Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;

/// A field of a plugin function's form.
#[derive(Clone, Debug)]
struct PluginField {
    name: String,
    title: String,
    description: String,
    required: bool,
    kind: Kind,
    /// What the user typed, or the choice taken.
    text: String,
    on: bool,
    choice: Option<Value>,
    min: Option<f64>,
    max: Option<f64>,
    /// Shown only while another settings field has a value: settings windows alone; function params never set it.
    visible_when: Option<VisibleWhen>,
}

/// `visible_when: {"field": "mode", "equals": "debug"}`: the field is drawn only when the other field has the value.
#[derive(Clone, Debug)]
struct VisibleWhen {
    field: String,
    equals: Value,
}

/// What a field is: the schema's `type` and its `x-bimcraft` kinds.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Bool,
    Integer,
    Number,
    Text,
    Choice(Vec<Choice>),
    Level,
    View3D,
    Length,
    Area,
    Volume,
    Angle,
    Library(String),
    Selection,
    Path,
    /// A schema the host doesn't read: a text field that says so, and a refusal when it is required.
    Unsupported(String),
}

/// The values of a plugin function's parameters while the window is open, and what a run said was wrong.
#[derive(Clone, Debug, Default)]
pub struct PluginForm {
    pub label: String,
    fields: Vec<PluginField>,
    pub error: Option<String>,
    /// The `fields` the form was built from, as the answer gave them: a list row's schema may change between answers,
    /// and the window compares it with this to know whether the form still fits. Empty for a function's and a Settings
    /// window's form, whose schema doesn't change while the window is open.
    schema: Vec<Value>,
}

impl PluginForm {
    /// Whether the function's `params` name properties the window draws a form for. None: the function runs in one click,
    /// as every function of ABI 1 did.
    pub fn has_fields(function: &Function) -> bool {
        function.params.get("properties").and_then(Value::as_object).is_some_and(|p| !p.is_empty())
    }

    /// The form of `function`, its fields as they start: their defaults, the project's first level or library entry, or
    /// what the schema says.
    pub fn from_schema(function: &Function, model: &Model) -> PluginForm {
        let mut form = PluginForm { label: function.label.clone(), fields: Vec::new(), error: None, schema: Vec::new() };
        let Some(properties) = function.params.get("properties").and_then(Value::as_object) else { return form };
        let required: Vec<&str> = function
            .params
            .get("required")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let units = model.units;
        let levels: Vec<String> = model.levels().iter().map(|(_, level)| level.name.clone()).collect();
        for (name, property) in properties {
            let required = required.contains(&name.as_str());
            form.fields.push(field_of(name, property, required, units, &levels, model));
        }
        form
    }

    /// The form of a list row's fields: each an object with an `id` and the same schema a function's `params` property
    /// has. The values start at their defaults, the project's first level or entry. The fields keep the array's order.
    /// A row has no `visible_when`: that is a Settings window's alone.
    pub(crate) fn from_field_list(fields: &[Value], model: &Model) -> PluginForm {
        Self::from_fields(fields, model, false)
    }

    /// The form of a Settings window's `fields`: as [`PluginForm::from_field_list`], and a field may name another one
    /// with `visible_when` to be shown only while it has a value.
    pub(crate) fn from_settings(fields: &[Value], model: &Model) -> PluginForm {
        Self::from_fields(fields, model, true)
    }

    fn from_fields(fields: &[Value], model: &Model, settings: bool) -> PluginForm {
        let mut form = PluginForm { label: String::new(), fields: Vec::new(), error: None, schema: fields.to_vec() };
        let units = model.units;
        let levels: Vec<String> = model.levels().iter().map(|(_, level)| level.name.clone()).collect();
        for entry in fields {
            let Some(object) = entry.as_object() else { continue };
            let Some(name) = object.get("id").and_then(Value::as_str) else { continue };
            let mut property = object.clone();
            property.remove("id");
            let required = property.remove("required").and_then(|r| r.as_bool()).unwrap_or(false);
            let mut field = field_of(name, &Value::Object(property), required, units, &levels, model);
            if settings {
                field.visible_when = visible_when_of(object);
            }
            form.fields.push(field);
        }
        form
    }

    /// Whether a settings field is drawn now: no condition, or the field it names holds its value. An unknown field
    /// or an unreadable value leaves it visible, the safe choice.
    pub(crate) fn visible(&self, name: &str) -> bool {
        let Some(field) = self.fields.iter().find(|field| field.name == name) else { return true };
        field.visible_when.as_ref().is_none_or(|when| self.field_has_value(&when.field, &when.equals))
    }

    fn field_has_value(&self, name: &str, equals: &Value) -> bool {
        let Some(field) = self.fields.iter().find(|field| field.name == name) else { return true };
        match &field.kind {
            Kind::Bool => Value::Bool(field.on) == *equals,
            Kind::Choice(options) => field
                .choice
                .as_ref()
                .or_else(|| options.iter().find(|choice| choice.label == field.text).map(|choice| &choice.value))
                .is_some_and(|value| same_value(value, equals)),
            Kind::Integer | Kind::Number => field.text.trim().parse::<f64>().ok().is_some_and(|n| equals.as_f64() == Some(n)),
            _ => Value::String(field.text.clone()) == *equals,
        }
    }

    /// The parameters a call gets, as [`PluginForm`] resolves them: the fields' values in the units a command takes.
    pub(crate) fn resolve_values(&self, model: &Model) -> Result<Map<String, Value>, String> {
        self.resolve(model)
    }

    /// The values as the user has them now, best effort: unlike [`Self::resolve_values`], an empty or partly typed
    /// field is skipped instead of failing, so a redrawn dialog can keep unsaved edits.
    pub(crate) fn carried_values(&self) -> Map<String, Value> {
        let mut out = Map::new();
        for field in &self.fields {
            let value = match &field.kind {
                Kind::Bool => json!(field.on),
                Kind::Choice(_) => {
                    let Some(value) = &field.choice else { continue };
                    value.clone()
                }
                Kind::Integer | Kind::Number => {
                    let text = field.text.trim();
                    if text.is_empty() {
                        continue;
                    }
                    match text.parse::<i64>() {
                        Ok(n) => json!(n),
                        Err(_) => match text.parse::<f64>() {
                            Ok(n) if n.is_finite() => json!(n),
                            _ => continue,
                        },
                    }
                }
                Kind::Length | Kind::Area | Kind::Volume | Kind::Angle => {
                    let text = field.text.trim();
                    if text.is_empty() {
                        continue;
                    }
                    json!(text)
                }
                Kind::Level | Kind::Library(_) | Kind::View3D | Kind::Text | Kind::Path => {
                    let text = field.text.trim();
                    if text.is_empty() {
                        continue;
                    }
                    json!(text)
                }
                Kind::Selection | Kind::Unsupported(_) => continue,
            };
            out.insert(field.name.clone(), value);
        }
        out
    }

    /// The `fields` the form was built from: a list row's answer is compared with them, and a changed schema rebuilds the
    /// form, keeping the values of the fields that remain.
    pub(crate) fn schema(&self) -> &[Value] {
        &self.schema
    }

    /// The fields' ids top to bottom: the test of a settings window's order, which follows the manifest's array.
    #[cfg(test)]
    pub(crate) fn field_names(&self) -> Vec<&str> {
        self.fields.iter().map(|field| field.name.as_str()).collect()
    }

    /// Whether the form has a field named `name`: the fields a Save keeps, and the ones it drops.
    pub(crate) fn has_field(&self, name: &str) -> bool {
        self.fields.iter().any(|field| field.name == name)
    }

    /// Takes a choice by its label, as the window's list does: the test of a `visible_when` field that keeps its value.
    #[cfg(test)]
    pub(crate) fn select(&mut self, name: &str, label: &str) {
        if let Some(field) = self.fields.iter_mut().find(|field| field.name == name)
            && let Kind::Choice(options) = &field.kind
            && let Some(choice) = options.iter().find(|choice| choice.label == label)
        {
            field.choice = Some(choice.value.clone());
            field.text = choice.label.clone();
        }
    }

    /// Puts one field's text as the user typed it: a path chosen in the system's folder dialog.
    pub(crate) fn set_text(&mut self, name: &str, text: &str) {
        if let Some(field) = self.fields.iter_mut().find(|field| field.name == name) {
            field.text = text.to_string();
        }
    }

    /// Puts saved values into the fields: a Settings window's `state.json`, or what a row kept while its `fields` changed.
    /// A value is read as the field's kind says, and a number that arrives as text is kept as it was typed.
    pub(crate) fn apply_values(&mut self, values: &Map<String, Value>, model: &Model) {
        let units = model.units;
        for field in &mut self.fields {
            let Some(value) = values.get(&field.name) else { continue };
            match &field.kind {
                Kind::Bool => field.on = value.as_bool().unwrap_or_default(),
                // A value carried from a field that was text in the old schema is kept as it was typed, and the new field
                // reads it: a row whose schema changed has no other value for that id.
                Kind::Integer | Kind::Number => {
                    if let Some(n) = value.as_f64() {
                        field.text = n.to_string();
                    } else if let Some(text) = value.as_str() {
                        field.text = text.to_string();
                    }
                }
                Kind::Length => {
                    if let Some(mm) = value.as_f64() {
                        field.text = units.field(mm);
                    } else if let Some(text) = value.as_str() {
                        field.text = text.to_string();
                    }
                }
                Kind::Area => {
                    if let Some(mm) = value.as_f64() {
                        field.text = show_area(units, mm);
                    } else if let Some(text) = value.as_str() {
                        field.text = text.to_string();
                    }
                }
                Kind::Volume => {
                    if let Some(mm) = value.as_f64() {
                        field.text = show_volume(units, mm);
                    } else if let Some(text) = value.as_str() {
                        field.text = text.to_string();
                    }
                }
                Kind::Angle => {
                    if let Some(degrees) = value.as_f64() {
                        field.text = degrees.to_string();
                    } else if let Some(text) = value.as_str() {
                        field.text = text.to_string();
                    }
                }
                Kind::Choice(options) => {
                    field.choice = options.iter().find(|c| c.value == *value).map(|c| c.value.clone());
                    field.text =
                        field.choice.as_ref().map_or_else(String::new, |v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
                }
                Kind::Level | Kind::Library(_) | Kind::View3D | Kind::Text | Kind::Path => {
                    if let Some(text) = value.as_str() {
                        field.text = text.to_string();
                    }
                }
                Kind::Selection | Kind::Unsupported(_) => {}
            }
        }
    }

    /// The form drawn in a panel's row or a Settings window: its fields top to bottom, with a `visible_when` field
    /// left out while its condition is false. The condition is read as the frame draws it, so changing the field it names
    /// hides or shows this one at once. `scope` identifies this form among all the forms drawn in the same frame, so
    /// two rows with a field of the same name never share an egui widget id.
    pub(crate) fn draw(&mut self, ui: &mut Ui, model: &Model, scope: &str) {
        let info = FormInfo::of(model);
        for i in 0..self.fields.len() {
            let shown = self.fields[i].visible_when.as_ref().is_none_or(|when| self.field_has_value(&when.field, &when.equals));
            if !shown {
                continue;
            }
            field_ui(ui, &mut self.fields[i], &info, scope, i);
            ui.add_space(2.0);
        }
    }

    /// Refresh only explicit selection defaults, once when the user opens a command. They stay editable.
    /// Clear cached targets on an empty or ambiguous selection, including a member from a different host.
    pub(crate) fn prefill(
        &mut self,
        function: &Function,
        selection: &[bimcraft_core::model::Id],
        member: Option<&(bimcraft_core::model::Id, String)>,
    ) {
        let Some(properties) = function.params.get("properties").and_then(Value::as_object) else { return };
        let single = match selection {
            [id] => Some(*id),
            _ => None,
        };
        for field in &mut self.fields {
            if field.kind != Kind::Text {
                continue;
            }
            let Some(property) = properties.get(&field.name) else { continue };
            let hint = property.get("x-bimcraft").and_then(|v| v.get("prefill")).and_then(Value::as_str);
            field.text = match hint {
                Some("selected_element_id") => single.map(|id| id.to_string()).unwrap_or_default(),
                Some("selected_framing_key") => {
                    member.filter(|(id, _)| Some(*id) == single).map(|(_, key)| key.clone()).unwrap_or_default()
                }
                _ => continue,
            };
            self.error = None;
        }
    }

    /// The parameters a call gets: each field's value, in the units commands take (lengths in millimetres). A field that
    /// can't be read, or a required one left empty, is an error that names it.
    fn resolve(&self, model: &Model) -> Result<Map<String, Value>, String> {
        let units = model.units;
        let mut params = Map::new();
        for field in &self.fields {
            // A hidden settings field is not sent and not validated: an unavailable folder must not block embedded.
            if !self.visible(&field.name) {
                continue;
            }
            let what = &field.title;
            let value = match &field.kind {
                Kind::Bool => json!(field.on),
                Kind::Integer => {
                    let text = field.text.trim();
                    if text.is_empty() && !field.required {
                        continue;
                    }
                    let n = text.parse::<i64>().map_err(|_| tf("{}: A number is expected", &[what]))?;
                    json!(n)
                }
                Kind::Number => {
                    let text = field.text.trim();
                    if text.is_empty() && !field.required {
                        continue;
                    }
                    let n = text.parse::<f64>().map_err(|_| tf("{}: A number is expected", &[what]))?;
                    range(field, n)?;
                    json!(n)
                }
                Kind::Length => {
                    let text = field.text.trim();
                    if text.is_empty() && !field.required {
                        continue;
                    }
                    let mm = units.parse(text).ok_or_else(|| tf("{}: A number is expected", &[what]))?;
                    range(field, mm)?;
                    json!(mm)
                }
                Kind::Area | Kind::Volume | Kind::Angle => {
                    let text = field.text.trim();
                    if text.is_empty() && !field.required {
                        continue;
                    }
                    let value = read_unit(units, &field.kind, text).ok_or_else(|| tf("{}: A number is expected", &[what]))?;
                    range(field, value)?;
                    json!(value)
                }
                Kind::Choice(options) => field
                    .choice
                    .clone()
                    .or_else(|| options.iter().find(|c| c.label == field.text).map(|c| c.value.clone()))
                    .ok_or_else(|| tf("{}: This field is required", &[what]))?,
                Kind::Level | Kind::Library(_) | Kind::View3D | Kind::Text | Kind::Path => {
                    let text = field.text.trim();
                    if text.is_empty() {
                        if field.required {
                            return Err(tf("{}: This field is required", &[what]));
                        }
                        continue;
                    }
                    json!(text)
                }
                Kind::Selection => continue,
                Kind::Unsupported(schema) => {
                    if field.required {
                        return Err(tf("Unsupported field: {}", &[&format!("{} ({schema})", field.name)]));
                    }
                    continue;
                }
            };
            params.insert(field.name.clone(), value);
        }
        Ok(params)
    }
}

/// A schema property as a form field: the kind, its title and default, and the limits a number keeps.
fn field_of(
    name: &str,
    property: &Value,
    required: bool,
    units: bimcraft_core::units::Units,
    levels: &[String],
    model: &Model,
) -> PluginField {
    let kind = kind_of(property);
    let title = property.get("title").and_then(Value::as_str).filter(|t| !t.is_empty()).map_or_else(|| name.to_string(), str::to_string);
    let description = property.get("description").and_then(Value::as_str).unwrap_or_default().to_string();
    let default = property.get("default");
    let library = |kind: &str| -> Vec<String> {
        model.library.entries().filter(|(_, e)| e.kind.to_string() == kind).map(|(_, e)| e.name.clone()).collect()
    };
    let (text, choice) = match &kind {
        Kind::Bool => (String::new(), None),
        Kind::Choice(options) => {
            let value = default.cloned().or_else(|| options.first().map(|c| c.value.clone()));
            (value.as_ref().map_or_else(String::new, |v| v.as_str().map_or_else(|| v.to_string(), str::to_string)), value)
        }
        Kind::Level => {
            let value = default.and_then(Value::as_str).map(str::to_string).or_else(|| levels.first().cloned());
            (value.unwrap_or_default(), None)
        }
        Kind::View3D => {
            let views = view3d_names(model);
            let value = default
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty() && (*name == "{3D}" || views.iter().any(|view| view == *name)))
                .map(str::to_string)
                .or_else(|| if views.iter().any(|name| name == "{3D}") { Some("{3D}".to_string()) } else { views.first().cloned() });
            (value.unwrap_or_default(), None)
        }
        Kind::Library(kind) => {
            let names = library(kind);
            let value = default.and_then(Value::as_str).map(str::to_string).or_else(|| names.first().cloned());
            (value.unwrap_or_default(), None)
        }
        Kind::Length => {
            let mm = default.and_then(Value::as_f64).unwrap_or(0.0);
            (if default.is_some() { units.field(mm) } else { String::new() }, None)
        }
        Kind::Area => {
            let mm = default.and_then(Value::as_f64).unwrap_or(0.0);
            (if default.is_some() { show_area(units, mm) } else { String::new() }, None)
        }
        Kind::Volume => {
            let mm = default.and_then(Value::as_f64).unwrap_or(0.0);
            (if default.is_some() { show_volume(units, mm) } else { String::new() }, None)
        }
        Kind::Angle => (default.map_or_else(String::new, |v| v.to_string()), None),
        Kind::Integer | Kind::Number => (default.map_or_else(String::new, |v| v.to_string()), None),
        Kind::Text | Kind::Path => (default.and_then(Value::as_str).map_or_else(String::new, str::to_string), None),
        Kind::Selection => (String::new(), None),
        Kind::Unsupported(_) => (String::new(), None),
    };
    let on = default.and_then(Value::as_bool).unwrap_or(false);
    PluginField {
        name: name.to_string(),
        title,
        description,
        required,
        kind,
        text,
        on,
        choice,
        min: property.get("minimum").and_then(Value::as_f64),
        max: property.get("maximum").and_then(Value::as_f64),
        visible_when: None,
    }
}

/// `visible_when: {"field": "mode", "equals": "debug"}` of a settings field: the field is shown only while another
/// has that value. A condition the window can't read leaves the field visible.
fn visible_when_of(object: &Map<String, Value>) -> Option<VisibleWhen> {
    let when = object.get("visible_when")?.as_object()?;
    let field = when.get("field")?.as_str()?.to_string();
    let equals = when.get("equals")?.clone();
    Some(VisibleWhen { field, equals })
}

/// Two JSON values as one: a number and the same number written `1.0` are equal.
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

fn kind_of(property: &Value) -> Kind {
    if let Some(kind) = property.get("x-bimcraft").and_then(|x| x.get("kind")).and_then(Value::as_str) {
        return match kind {
            "level" => Kind::Level,
            "view3d" => Kind::View3D,
            "length" => Kind::Length,
            "area" => Kind::Area,
            "volume" => Kind::Volume,
            "angle" => Kind::Angle,
            "selection" => Kind::Selection,
            "path" => Kind::Path,
            other if other.starts_with("library:") => Kind::Library(other["library:".len()..].to_string()),
            other => Kind::Unsupported(format!("x-bimcraft kind `{other}`")),
        };
    }
    if let Some(unit) = property.get("unit").and_then(Value::as_str) {
        return match unit {
            "length" => Kind::Length,
            "area" => Kind::Area,
            "volume" => Kind::Volume,
            "angle" => Kind::Angle,
            "" | "none" => Kind::Number,
            other => Kind::Unsupported(format!("unit `{other}`")),
        };
    }
    match property.get("enum").and_then(Value::as_array) {
        Some(values) if matches!(property.get("type").and_then(Value::as_str), Some("string" | "integer")) => {
            let mut options = Vec::new();
            for value in values {
                let label = value.as_str().map_or_else(|| value.to_string(), str::to_string);
                options.push(Choice { value: value.clone(), label });
            }
            if !options.is_empty() {
                return Kind::Choice(options);
            }
        }
        Some(values) => return Kind::Unsupported(format!("enum {values:?}")),
        None => {}
    }
    match property.get("type").and_then(Value::as_str) {
        Some("boolean") => Kind::Bool,
        Some("integer") => Kind::Integer,
        Some("number") => Kind::Number,
        Some("string") => Kind::Text,
        Some(other) => Kind::Unsupported(format!("type `{other}`")),
        None => Kind::Unsupported(property.to_string()),
    }
}

fn range(field: &PluginField, value: f64) -> Result<(), String> {
    if field.min.is_some_and(|min| value < min) || field.max.is_some_and(|max| value > max) {
        return Err(tf("{}: Out of range", &[&field.title]));
    }
    Ok(())
}

/// An area as a field shows it: the project's square units.
fn show_area(units: bimcraft_core::units::Units, mm: f64) -> String {
    format!("{:.2}", mm * units.area(1.0).0)
}

/// A volume as a field shows it: cubic metres, or cubic feet.
fn show_volume(units: bimcraft_core::units::Units, mm: f64) -> String {
    format!("{:.3}", mm * units.area(1.0).0 / if units.imperial() { 304.8 } else { 1000.0 })
}

/// How many square or cubic millimetres, or degrees, one of the project's units is.
fn unit_factor(units: bimcraft_core::units::Units, kind: &Kind) -> f64 {
    let area = units.area(1.0).0;
    match kind {
        Kind::Area => 1.0 / area,
        Kind::Volume => {
            let linear = if units.imperial() { 304.8 } else { 1000.0 };
            linear / area
        }
        _ => 1.0,
    }
}

/// A number typed in an area, a volume or an angle, as the call gets it: square millimetres, cubic millimetres, degrees.
fn read_unit(units: bimcraft_core::units::Units, kind: &Kind, text: &str) -> Option<f64> {
    let n = plain_number(text)?;
    let value = n * unit_factor(units, kind);
    value.is_finite().then_some(value)
}

/// A number with a unit's sign after it (`42.5 m²`, `3 m³`, `90°`): read as the number.
fn plain_number(text: &str) -> Option<f64> {
    let text = text.trim();
    for suffix in ["m²", "m2", "m³", "m3", "ft²", "ft2", "ft³", "ft3", "°", "deg", "mm"] {
        if let Some(rest) = text.strip_suffix(suffix) {
            return rest.trim().parse().ok();
        }
    }
    text.parse().ok()
}

/// What the form's fields are drawn against: the project's levels and library, and its units.
struct FormInfo {
    model_levels: Vec<String>,
    model_views: Vec<String>,
    library: Vec<(String, String)>,
    units: bimcraft_core::units::Units,
}

/// The names of the model's 3D views, in model order: what a `view3d` field lists.
fn view3d_names(model: &Model) -> Vec<String> {
    model
        .lookup()
        .rare("view3d")
        .filter_map(|id| match model.elements.get(id) {
            Some(Element::View3D(view)) => Some(view.name.clone()),
            _ => None,
        })
        .collect()
}

impl FormInfo {
    fn of(model: &Model) -> FormInfo {
        FormInfo {
            model_levels: model.levels().iter().map(|(_, level)| level.name.clone()).collect(),
            model_views: view3d_names(model),
            library: model.library.entries().map(|(_, e)| (e.kind.to_string(), e.name.clone())).collect(),
            units: model.units,
        }
    }

    fn of_kind(&self, kind: &str) -> Vec<&str> {
        self.library.iter().filter(|(k, _)| k == kind).map(|(_, name)| name.as_str()).collect()
    }
}

impl crate::BimApp {
    /// The form of the function a click asked for, while it is open. Run takes its values to the call, which is one step
    /// of undo as a click always was; Cancel closes it, and what was typed stays for the next click.
    pub(crate) fn plugin_form_window(&mut self, ctx: &Context) {
        let Some(id) = self.plugin_form_open.clone() else { return };
        let Some(mut form) = self.plugin_forms.get(&id).cloned() else {
            self.plugin_form_open = None;
            return;
        };
        let info = FormInfo::of(&self.session.model);
        let (mut run, mut cancel) = (false, false);
        let r = Modal::new(UiId::unique("plugin-form"), form.label.clone()).icon(crate::icons::Icon::Code).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.label(RichText::new(t("Tick the fields and run the plugin's command")).color(pal().muted));
                ui.add_space(4.0);
                for (i, field) in form.fields.iter_mut().enumerate() {
                    field_ui(ui, field, &info, &format!("plugin-form-window:{id}"), i);
                    ui.add_space(2.0);
                }
                if let Some(error) = &form.error {
                    ui.add_space(4.0);
                    ui.add(Label::new(RichText::new(error).color(pal().error)).selectable(true));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    run = ui.add_enabled(!form.fields.is_empty(), egui::Button::new(t("Run"))).clicked();
                });
            });
        });
        self.plugin_forms.insert(id.clone(), form.clone());
        if cancel || r.should_close() {
            self.plugin_form_open = None;
            return;
        }
        if !run {
            return;
        }
        match form.resolve(&self.session.model) {
            Ok(params) => {
                self.plugin_form_open = None;
                self.finish_plugin_function(&id, form.label.clone(), params);
            }
            Err(why) => {
                form.error = Some(why);
                self.plugin_forms.insert(id, form);
            }
        }
    }
}

fn field_ui(ui: &mut Ui, field: &mut PluginField, info: &FormInfo, scope: &str, index: usize) {
    match &field.kind {
        Kind::Bool => {
            let r = ui.checkbox(&mut field.on, &field.title);
            if !field.description.is_empty() {
                r.on_hover_text(&field.description);
            }
        }
        Kind::Selection => {
            caption(ui, field);
            let text = if let Ok(n) = field.text.parse::<usize>() {
                tf("{} selected", &[&n.to_string()])
            } else {
                t("Nothing selected").to_string()
            };
            ui.label(RichText::new(text).color(pal().muted));
        }
        Kind::Unsupported(schema) => {
            caption(ui, field);
            ui.add(Label::new(RichText::new(tf("Unsupported field: {}", &[schema])).color(pal().muted)));
        }
        Kind::Choice(options) => {
            let named = caption(ui, field);
            let shown = field
                .choice
                .as_ref()
                .and_then(|value| options.iter().find(|c| &c.value == value))
                .map_or_else(|| field.text.clone(), |c| c.label.clone());
            ComboBox::from_id_salt(("plugin-form-choice", scope, index, &field.name))
                .selected_text(shown)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for choice in options {
                        if ui.selectable_label(field.choice.as_ref() == Some(&choice.value), &choice.label).clicked() {
                            field.choice = Some(choice.value.clone());
                            field.text = choice.label.clone();
                        }
                    }
                })
                .response
                .labelled_by(named);
        }
        Kind::Level | Kind::Library(_) | Kind::View3D => {
            let named = caption(ui, field);
            let names: Vec<String> = match &field.kind {
                Kind::Level => info.model_levels.clone(),
                Kind::View3D => info.model_views.clone(),
                Kind::Library(kind) => info.of_kind(kind).into_iter().map(str::to_string).collect(),
                _ => Vec::new(),
            };
            // A form kept across a project switch can still name a 3D view from the previous project.
            if matches!(field.kind, Kind::View3D) && !names.iter().any(|name| name == &field.text) {
                field.text =
                    if names.iter().any(|name| name == "{3D}") { "{3D}".to_string() } else { names.first().cloned().unwrap_or_default() };
            }
            ComboBox::from_id_salt(("plugin-form-list", scope, index, &field.name))
                .selected_text(field.text.clone())
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for name in &names {
                        ui.selectable_value(&mut field.text, name.clone(), name).labelled_by(named);
                    }
                })
                .response
                .labelled_by(named);
        }
        Kind::Integer | Kind::Number | Kind::Length | Kind::Area | Kind::Volume | Kind::Angle | Kind::Text | Kind::Path => {
            let named = caption(ui, field);
            let hint = match field.kind {
                Kind::Length => info.units.length(0.0),
                Kind::Area => info.units.area(1.0).1.to_string(),
                Kind::Volume => {
                    if info.units.imperial() {
                        "ft³".to_string()
                    } else {
                        "m³".to_string()
                    }
                }
                Kind::Angle => "°".to_string(),
                _ => String::new(),
            };
            let edit = TextEdit::singleline(&mut field.text).hint_text(hint).desired_width(ui.available_width());
            let r = ui.add(edit).labelled_by(named);
            if !field.description.is_empty() {
                r.on_hover_text(&field.description);
            }
        }
    }
}

fn caption(ui: &mut Ui, field: &PluginField) -> egui::Id {
    let label = if field.required { format!("{} *", field.title) } else { field.title.clone() };
    let r = ui.label(RichText::new(label).small().color(pal().muted));
    let id = r.id;
    if !field.description.is_empty() {
        r.on_hover_text(&field.description);
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;

    #[test]
    fn prefill_is_an_editable_snapshot_and_keeps_unrelated_fields() {
        let session = Session::new();
        let model = &session.model;
        let function: Function = serde_json::from_value(json!({
            "id": "inspect", "label": "Inspect",
            "params": {"type":"object", "properties": {
                "target":{"type":"string","x-bimcraft":{"prefill":"selected_element_id"}},
                "part":{"type":"string","x-bimcraft":{"prefill":"selected_framing_key"}},
                "note":{"type":"string","default":"remember me"},
                "count":{"type":"array","x-bimcraft":{"kind":"selection"}}
            }}
        }))
        .unwrap();
        let mut form = PluginForm::from_schema(&function, model);
        let picked = (42, "stud/3".to_string());
        form.prefill(&function, &[42], Some(&picked));
        let params = form.resolve(model).unwrap();
        assert_eq!(json!(params), json!({"target":"42","part":"stud/3","note":"remember me"}));
        form.fields.iter_mut().find(|f| f.name == "target").unwrap().text = "123".into();
        assert_eq!(form.resolve(model).unwrap()["target"], "123");
        form.prefill(&function, &[17], Some(&picked));
        assert_eq!(json!(form.resolve(model).unwrap()), json!({"target":"17","note":"remember me"}));
        for selection in [&[17, 42][..], &[]] {
            form.prefill(&function, &[42], Some(&picked));
            form.prefill(&function, selection, Some(&picked));
            assert_eq!(json!(form.resolve(model).unwrap()), json!({"note":"remember me"}));
        }
    }
}
