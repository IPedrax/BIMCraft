//! The Heading group of a type's dialog: the annotation family a heading draws, its type and
//! offset, the owner values its parameters read, and the built-in label and text offset.

use bimcraft_core::family::Family;
use bimcraft_core::headings::{Heading, HeadingFamily};
use bimcraft_core::model::Model;
use egui::{DragValue, TextEdit};

use crate::lang::t;
use crate::typeprops::Table;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeadingKind {
    Section,
    Elevation,
    Level,
    Spot,
}

impl HeadingKind {
    fn sources(self) -> &'static str {
        match self {
            HeadingKind::Section | HeadingKind::Elevation => "{number}, {name}, {type}, {scale}",
            HeadingKind::Level => "{name}, {level}, {value}, {elevation}, {type}, {scale}",
            HeadingKind::Spot => "{value}, {elevation}, {type}, {scale}",
        }
    }

    fn default_binding(self, parameter: &str) -> Option<&'static str> {
        let name = parameter.trim().to_ascii_lowercase();
        match self {
            HeadingKind::Section | HeadingKind::Elevation => match name.as_str() {
                "title" | "name" | "section" | "elevation" => Some("{name}"),
                "mark" | "number" | "no" => Some("{number}"),
                _ => None,
            },
            HeadingKind::Level => match name.as_str() {
                "name" | "title" | "level" => Some("{name}"),
                "elevation" | "value" | "height" => Some("{value}"),
                _ => None,
            },
            HeadingKind::Spot => match name.as_str() {
                "elevation" | "value" | "height" => Some("{value}"),
                _ => None,
            },
        }
    }
}

fn defaults(family: &Family, kind: HeadingKind) -> std::collections::BTreeMap<String, String> {
    family
        .parameters
        .iter()
        .filter(|p| p.instance && p.kind.text())
        .filter_map(|p| kind.default_binding(&p.name).map(|value| (p.name.clone(), value.to_string())))
        .collect()
}

pub(crate) fn heading_rows(tb: &mut Table, m: &Model, h: &mut Heading, kind: HeadingKind) {
    tb.group("Heading");
    let families: Vec<String> = std::iter::once(t("None").to_string())
        .chain(m.families.iter().filter(|(_, f)| f.is_annotation()).map(|(n, _)| n.clone()))
        .collect();
    let mut picked = h.family.as_ref().map_or_else(|| t("None").to_string(), |f| f.family.clone());
    tb.pick(t("Heading Family"), &mut picked, &families);
    if picked == t("None") {
        h.family = None;
    } else if h.family.as_ref().is_none_or(|f| f.family != picked) {
        if let Some(family) = m.families.get(&picked).filter(|f| f.is_annotation()) {
            h.family = Some(HeadingFamily {
                family: picked.clone(),
                type_name: family.types.keys().next().cloned(),
                offset: [0.0, 0.0],
                params: Default::default(),
                bindings: defaults(family, kind),
            });
        } else {
            h.family = None;
        }
    }
    if let Some(family_name) = h.family.as_ref().map(|f| f.family.clone())
        && let Some(family) = m.families.get(&family_name).filter(|f| f.is_annotation())
    {
        let mut ty =
            h.family.as_ref().and_then(|f| f.type_name.clone()).unwrap_or_else(|| family.types.keys().next().cloned().unwrap_or_default());
        if !family.types.contains_key(&ty) {
            ty = family.types.keys().next().cloned().unwrap_or_default();
        }
        let types: Vec<String> = family.types.keys().cloned().collect();
        tb.pick(t("Family Type"), &mut ty, &types);
        if let Some(f) = &mut h.family {
            f.type_name = Some(ty);
            tb.drag(t("Family Offset X"), DragValue::new(&mut f.offset[0]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
            tb.drag(t("Family Offset Y"), DragValue::new(&mut f.offset[1]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
        }
        let text_parameters: Vec<(String, bool)> =
            family.parameters.iter().filter(|p| p.instance).map(|p| (p.name.clone(), p.kind.text())).collect();
        if text_parameters.iter().any(|(_, text)| *text) {
            tb.group("Parameter Links");
            for (name, _) in text_parameters.iter().filter(|(_, text)| *text) {
                let mut value = h.family.as_ref().and_then(|f| f.bindings.get(name)).cloned().unwrap_or_default();
                tb.row(name, |ui, l| {
                    let response = ui.add(TextEdit::singleline(&mut value).hint_text("{name}").desired_width(ui.available_width()));
                    if let Some(f) = &mut h.family {
                        if value.trim().is_empty() {
                            f.bindings.remove(name);
                        } else {
                            f.bindings.insert(name.clone(), value.clone());
                        }
                    }
                    response.labelled_by(l)
                });
            }
            tb.shown("", kind.sources());
        }
    }
    tb.drag(t("Text Offset X"), DragValue::new(&mut h.text_offset[0]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
    tb.drag(t("Text Offset Y"), DragValue::new(&mut h.text_offset[1]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
    tb.row(t("Label"), |ui, l| {
        let mut label = h.label.clone().unwrap_or_default();
        let response = ui.add(TextEdit::singleline(&mut label).hint_text(kind.sources()).desired_width(ui.available_width()));
        h.label = (!label.trim().is_empty()).then_some(label);
        response.labelled_by(l)
    });
    tb.shown("", kind.sources());
}
