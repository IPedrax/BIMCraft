//! Viewport Type Properties: a viewport type's title, automatic scale line, rule, alignment, margin, offset, its own
//! lettering format and title template, with Duplicate, Rename and OK/Apply, as Revit's type dialogs. Changing a type
//! changes every viewport of it; OK also gives the viewports it opened for the type shown.

use std::sync::Arc;

use bimcraft_core::model::{Element, Id, Model, TitleAlign};
use bimcraft_core::viewport::{TitleSource, ViewportType};
use egui::{Context, Id as UiId};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::typeprops::{self, Head, Naming};

/// Viewport Type Properties, while it's open.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ViewportTypeDialog {
    name: String,
    t: ViewportType,
    /// The viewports it opened for: OK gives them the type shown.
    elements: Vec<Id>,
    naming: Naming,
    /// What stopped OK, Apply, Duplicate or Rename, from the command.
    error: Option<String>,
    /// A number typed in the table that doesn't parse, while it stays so.
    field_error: Option<String>,
    /// The font list's search text, while it is narrowed.
    find: String,
}

impl ViewportTypeDialog {
    pub(crate) fn new(m: &Model, name: String, elements: Vec<Id>) -> ViewportTypeDialog {
        let t = m.viewport_types.get(&name).cloned().unwrap_or_default();
        ViewportTypeDialog { name, t, elements, naming: Naming::None, error: None, field_error: None, find: String::new() }
    }

    /// The `viewport_type` command for the type as typed, under `name` (from the one shown, for a duplicate).
    fn params(&self, name: &str) -> Value {
        let mut p = serde_json::to_value(&self.t).unwrap_or_default();
        if let Some(o) = p.as_object_mut() {
            o.insert("name".into(), json!(name));
            o.insert("like".into(), json!(self.name));
        }
        p
    }
}

impl BimApp {
    pub(crate) fn viewport_type_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.viewport_type_dialog.take() else { return };
        let model = Arc::clone(&self.session.model);
        let names: Vec<String> = model.viewport_types.keys().cloned().collect();
        let left = t("Left").to_string();
        let centre = t("Centre").to_string();
        let right = t("Right").to_string();
        let fonts = bimcraft_core::text::families();
        let mut find = std::mem::take(&mut d.find);
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let r = Modal::new(UiId::unique("viewport-type-properties"), t("Type Properties")).width(typeprops::WIDTH).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                asked = typeprops::head(
                    ui,
                    "viewport-type",
                    &tf("System Family: {}", &[t("Viewport")]),
                    &names,
                    &d.name,
                    &mut d.naming,
                    true,
                    true,
                );
                let below = typeprops::foot_height(ui, d.error.is_some() || d.field_error.is_some());
                let mut draft = d.t.clone();
                let mut bad: Option<String> = None;
                typeprops::table(ui, "viewport-type", below, |tb| {
                    tb.group("Title");
                    let standard = t("Standard").to_string();
                    let annotation = t("Annotation Family").to_string();
                    let mut source = match draft.title_source {
                        TitleSource::Standard => standard.clone(),
                        TitleSource::Family => annotation.clone(),
                    };
                    tb.pick(t("Title Source"), &mut source, &[standard.clone(), annotation.clone()]);
                    draft.title_source = if source == annotation { TitleSource::Family } else { TitleSource::Standard };
                    if draft.title_source == TitleSource::Standard {
                        tb.check(t("Show Title"), &mut draft.title_visible);
                        tb.check(t("Show Scale"), &mut draft.title_scale_visible);
                        tb.check(t("Show Rule"), &mut draft.title_rule_visible);
                        let mut align = match draft.title_alignment {
                            TitleAlign::Left => left.clone(),
                            TitleAlign::Center => centre.clone(),
                            TitleAlign::Right => right.clone(),
                        };
                        tb.pick(t("Title Alignment"), &mut align, &[left.clone(), centre.clone(), right.clone()]);
                        draft.title_alignment = if align == centre {
                            TitleAlign::Center
                        } else if align == right {
                            TitleAlign::Right
                        } else {
                            TitleAlign::Left
                        };
                        tb.text(t("Title Text"), &mut draft.title_text, "{View Name}");
                        let mut title_format = draft.title_format.clone().unwrap_or_else(bimcraft_core::text::builtin_title);
                        let before_format = title_format.clone();
                        crate::textformat::text_format_controls(tb, &mut title_format, &fonts, &mut find);
                        if title_format != before_format {
                            draft.title_format = Some(title_format);
                        }
                        let mut margin = format!("{}", draft.title_margin);
                        tb.text(t("Title Margin"), &mut margin, "mm");
                        match margin.trim().parse::<f64>() {
                            Ok(v) if v.is_finite() && v >= 0.0 => draft.title_margin = v,
                            _ => bad = Some(tf("`{}` is not a number 0 or more", &[margin.trim()])),
                        }
                        let mut extra = format!("{}", draft.title_rule_extra);
                        tb.text(t("Title Rule Extra"), &mut extra, "mm");
                        match extra.trim().parse::<f64>() {
                            Ok(v) if v.is_finite() && v >= 0.0 => draft.title_rule_extra = v,
                            _ => bad = Some(tf("`{}` is not a number 0 or more", &[extra.trim()])),
                        }
                        let mut offset_x = format!("{}", draft.title_offset.0);
                        tb.text(t("Title Offset X"), &mut offset_x, "mm");
                        match offset_x.trim().parse::<f64>() {
                            Ok(v) if v.is_finite() => draft.title_offset.0 = v,
                            _ => bad = Some(tf("`{}` is not a number", &[offset_x.trim()])),
                        }
                        let mut offset_y = format!("{}", draft.title_offset.1);
                        tb.text(t("Title Offset Y"), &mut offset_y, "mm");
                        match offset_y.trim().parse::<f64>() {
                            Ok(v) if v.is_finite() => draft.title_offset.1 = v,
                            _ => bad = Some(tf("`{}` is not a number", &[offset_y.trim()])),
                        }
                    } else {
                        crate::headingui::family_rows(
                            tb,
                            &model,
                            t("Title Family"),
                            t("Parameter Links"),
                            &mut draft.title_family,
                            crate::headingui::HeadingKind::Viewport,
                            true,
                        );
                    }
                });
                if let Some(e) = bad {
                    d.field_error = Some(e);
                } else {
                    d.field_error = None;
                    d.t = draft;
                }
                typeprops::error(ui, d.error.as_deref().or(d.field_error.as_deref()));
            });
            crate::popup::footer(ui, |ui| {
                (ok, cancel, apply) = typeprops::foot(ui);
            });
        });
        d.find = find;
        if cancel || r.should_close() {
            return;
        }
        let elements = d.elements.clone();
        if (ok || apply) && d.field_error.is_some() {
            self.viewport_type_dialog = Some(d);
            return;
        }
        match asked {
            Some(Head::Switch(name)) => {
                d = ViewportTypeDialog::new(&self.session.model, name, elements.clone());
            }
            Some(Head::Duplicate(name)) => match self.exec("viewport_type", &d.params(&name)) {
                Ok(_) => d = ViewportTypeDialog::new(&self.session.model, name, elements.clone()),
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match self.exec("viewport_type", &json!({"name": d.name, "rename": to})) {
                Ok(_) => {
                    let typed = d.t.clone();
                    d = ViewportTypeDialog::new(&self.session.model, to, elements.clone());
                    d.t = typed;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        if ok || apply {
            let name = d.name.clone();
            let mut commands: Vec<(&str, Value)> = Vec::new();
            if model.viewport_types.get(&name) != Some(&d.t) {
                commands.push(("viewport_type", d.params(&name)));
            }
            if ok {
                let moved: Vec<Id> = elements
                    .iter()
                    .copied()
                    .filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Viewport(v)) if v.type_name != name))
                    .collect();
                if !moved.is_empty() {
                    commands.push(("modify", json!({"ids": moved, "type": name})));
                }
            }
            let result = match commands.as_slice() {
                [] => Ok(Vec::new()),
                [one] => self.exec(one.0, &one.1).map(|v| vec![v]),
                many => self.exec_batch("Viewport Type", many),
            };
            match result {
                Ok(_) if ok => return,
                Ok(_) => d.error = None,
                Err(e) => d.error = Some(e),
            }
        }
        self.viewport_type_dialog = Some(d);
    }
}
