//! The Heading group of a type's dialog: the annotation family a heading draws, its type and
//! offset, the owner values its parameters read, and the built-in label and text offset.

use bimcraft_core::family::Family;
use bimcraft_core::headings::{Heading, HeadingFamily};
use bimcraft_core::model::Model;
use bimcraft_i18n::msg;
use egui::{DragValue, TextEdit};

use crate::lang::t;
use crate::typeprops::Table;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeadingKind {
    Section,
    Elevation,
    Level,
    Spot,
    Grid,
    Viewport,
}

impl HeadingKind {
    fn sources(self) -> &'static str {
        match self {
            HeadingKind::Section => "{number}, {name}, {type}, {scale}, {sheet}, {detail_number}",
            HeadingKind::Elevation => "{number}, {name}, {type}, {scale}",
            HeadingKind::Level => "{name}, {level}, {value}, {elevation}, {type}, {scale}",
            HeadingKind::Spot => "{value}, {elevation}, {type}, {scale}",
            HeadingKind::Grid => "{name}, {type}, {scale}",
            HeadingKind::Viewport => bimcraft_core::viewport::TITLE_FIELDS,
        }
    }

    fn default_binding(self, parameter: &str) -> Option<&'static str> {
        if self == HeadingKind::Viewport {
            return bimcraft_core::viewport::title_binding_default(parameter);
        }
        let name = parameter.trim().to_ascii_lowercase();
        match self {
            // Where a section is drawn: its sheet, and its number there.
            HeadingKind::Section if matches!(name.as_str(), "sheet" | "sheet number") => Some("{sheet}"),
            HeadingKind::Section if name == "detail number" => Some("{detail_number}"),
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
            HeadingKind::Grid => match name.as_str() {
                "title" | "name" | "grid" => Some("{name}"),
                _ => None,
            },
            HeadingKind::Viewport => None,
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

/// The family picker, its type, its offset and its parameter links. `group` names the family block,
/// `links_group` the parameter links in it, so a section's two ends can say which is which.
/// `enabled` false draws the rows greyed and untouchable, as a section end does while its marker
/// isn't `Annotation Family`.
pub(crate) fn family_rows(
    tb: &mut Table,
    m: &Model,
    group: &str,
    links_group: &str,
    family: &mut Option<HeadingFamily>,
    kind: HeadingKind,
    enabled: bool,
) {
    tb.group(group);
    tb.enabled(enabled);
    let title = kind == HeadingKind::Viewport;
    let families: Vec<String> = if title {
        m.families.iter().filter(|(_, f)| f.is_annotation()).map(|(n, _)| n.clone()).collect()
    } else {
        std::iter::once(t("None").to_string()).chain(m.families.iter().filter(|(_, f)| f.is_annotation()).map(|(n, _)| n.clone())).collect()
    };
    let mut picked = match family.as_ref() {
        Some(f) if !title || m.families.get(&f.family).is_some_and(|x| x.is_annotation()) => f.family.clone(),
        _ if title => families.first().cloned().unwrap_or_default(),
        _ => t("None").to_string(),
    };
    tb.pick(if title { t("Title Family") } else { t("Heading Family") }, &mut picked, &families);
    if !title && picked == t("None") {
        *family = None;
    } else if family.as_ref().is_none_or(|f| f.family != picked) {
        if let Some(found) = m.families.get(&picked).filter(|f| f.is_annotation()) {
            *family = Some(HeadingFamily {
                family: picked.clone(),
                type_name: found.types.keys().next().cloned(),
                offset: [0.0, 0.0],
                params: Default::default(),
                bindings: defaults(found, kind),
            });
        } else {
            *family = None;
        }
    }
    if let Some(family_name) = family.as_ref().map(|f| f.family.clone())
        && let Some(found) = m.families.get(&family_name).filter(|f| f.is_annotation())
    {
        let mut ty =
            family.as_ref().and_then(|f| f.type_name.clone()).unwrap_or_else(|| found.types.keys().next().cloned().unwrap_or_default());
        if !found.types.contains_key(&ty) {
            ty = found.types.keys().next().cloned().unwrap_or_default();
        }
        let types: Vec<String> = found.types.keys().cloned().collect();
        tb.pick(t("Family Type"), &mut ty, &types);
        if let Some(f) = family {
            f.type_name = Some(ty);
            tb.drag(t("Family Offset X"), DragValue::new(&mut f.offset[0]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
            tb.drag(t("Family Offset Y"), DragValue::new(&mut f.offset[1]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
        }
        let text_parameters: Vec<String> =
            found.parameters.iter().filter(|p| p.instance && p.kind.text()).map(|p| p.name.clone()).collect();
        if !text_parameters.is_empty() {
            tb.group(links_group);
            for name in &text_parameters {
                let mut value = family.as_ref().and_then(|f| f.bindings.get(name)).cloned().unwrap_or_default();
                tb.row(name, |ui, l| {
                    let response = ui.add(TextEdit::singleline(&mut value).hint_text(kind.sources()).desired_width(ui.available_width()));
                    if let Some(f) = family {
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
    tb.enabled(true);
}

/// The built-in label and text offset, which draw when no family does.
pub(crate) fn text_rows(tb: &mut Table, h: &mut Heading, kind: HeadingKind) {
    tb.group("Heading Text");
    tb.drag(t("Text Offset X"), DragValue::new(&mut h.text_offset[0]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
    tb.drag(t("Text Offset Y"), DragValue::new(&mut h.text_offset[1]).range(-1000.0..=1000.0).speed(0.1).suffix(" mm"));
    tb.row(t("Label"), |ui, l| {
        let mut label = h.label.clone().unwrap_or_default();
        let response = ui.add(TextEdit::singleline(&mut label).hint_text(kind.sources()).desired_width(ui.available_width()));
        h.label = (!label.trim().is_empty()).then_some(label);
        response.labelled_by(l)
    });
    tb.shown("", kind.sources());
    if matches!(kind, HeadingKind::Section | HeadingKind::Elevation) {
        tb.shown("", t("{number} is the view's Number in Properties, or Numbering: Automatic."));
    }
}

/// A level's, spot's or elevation's one heading: its family (enabled or greyed) and its text.
pub(crate) fn heading_rows(tb: &mut Table, m: &Model, h: &mut Heading, kind: HeadingKind, family_enabled: bool) {
    family_rows(tb, m, msg!("Heading Family"), msg!("Parameter Links"), &mut h.family, kind, family_enabled);
    text_rows(tb, h, kind);
}
