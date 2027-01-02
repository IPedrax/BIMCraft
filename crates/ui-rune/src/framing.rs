//! Framing systems and their members, the part that needs no window: the shape of the tool in hand (a contour being drawn, a
//! member being placed by two clicks), the names a system, a rule and a type may take, and what a report says of a host, a system
//! or a member. The core owns the systems (`framing_system`, `framing_members`, `framing`); everything here is either the
//! window's own state or a reading of the model for a dialog.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, FramingRule, Model, SystemKind};
use serde_json::Value;

/// A contour being drawn: the system it draws, and whether that system was made for it (so Cancel takes it away).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outline {
    pub system: Id,
    pub created: bool,
}

/// Place by 2 Clicks: where the member goes (a system or a host, neither for a free one), and the first click once it has been made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub system: Option<Id>,
    pub host: Option<Id>,
    pub start: Option<P2>,
}

/// What the window keeps of framing beside the project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Framing {
    /// The system whose contour is being drawn.
    pub outline: Option<Outline>,
    /// The member being placed by two clicks.
    pub place: Option<Place>,
    /// The rule Frame used last in this window: a choice among several rules is remembered until the window closes.
    pub frame_rule: Option<String>,
}

/// The kind of system a host makes: a wall's studs, a floor's joists or a roof's rafters.
pub fn kind_of_host(e: &Element) -> Option<SystemKind> {
    match e {
        Element::Wall(_) => Some(SystemKind::Wall),
        Element::Floor(_) => Some(SystemKind::Joists),
        Element::Roof(_) => Some(SystemKind::Rafters),
        _ => None,
    }
}

/// The framing system selected alone, if one is.
pub fn selected_system(m: &Model, selection: &[Id]) -> Option<Id> {
    match selection {
        [id] if matches!(m.elements.get(*id), Some(Element::FramingSystem(_))) => Some(*id),
        _ => None,
    }
}

/// The wall, floor or roof selected alone, if one is.
pub fn selected_host(m: &Model, selection: &[Id]) -> Option<Id> {
    match selection {
        [id] if m.elements.get(*id).and_then(kind_of_host).is_some() => Some(*id),
        _ => None,
    }
}

/// The framing member selected alone, if one is.
pub fn selected_member(m: &Model, selection: &[Id]) -> Option<Id> {
    match selection {
        [id] if matches!(m.elements.get(*id), Some(Element::FramingMember(_))) => Some(*id),
        _ => None,
    }
}

/// The framing system `id`, if it is one.
pub fn system(m: &Model, id: Id) -> Option<&bimcraft_core::model::FramingSystem> {
    match m.elements.get(id) {
        Some(Element::FramingSystem(sys)) => Some(sys),
        _ => None,
    }
}

/// A name of a kind that the project has not: `base` when it is free, else `base n` with the first n that is.
pub fn free_name<I: IntoIterator<Item = S>, S: AsRef<str>>(base: &str, taken: I) -> String {
    let taken: Vec<String> = taken.into_iter().map(|n| n.as_ref().to_lowercase()).collect();
    if !taken.iter().any(|n| n == &base.to_lowercase()) {
        return base.to_string();
    }
    for n in 1..=9999 {
        let name = format!("{base} {n}");
        if !taken.iter().any(|t| t == &name.to_lowercase()) {
            return name;
        }
    }
    base.to_string()
}

/// The rules a system may be made to: every framing type's name, in order.
pub fn rules(m: &Model) -> Vec<String> {
    m.types.framing.keys().cloned().collect()
}

/// The Framing System types the project has, in order.
pub fn system_types(m: &Model) -> Vec<String> {
    m.types.framing_system.keys().cloned().collect()
}

/// The rule a system starts from: the type's own with the project's framing types worked in, or the first framing type's, or
/// the core's default numbers when the project has no framing type at all.
pub fn start_rule(m: &Model, type_name: Option<&str>) -> FramingRule {
    if let Some(t) = type_name.and_then(|n| m.types.framing_system.get(n)) {
        let rule = t.rule(m);
        // One that lays beams gives a system no rule: what the system says is its own, over its type's.
        if t.lays_beams() || rule.framing_type.is_some() || rule.spacing.is_some() {
            return rule;
        }
    }
    let framing_type = m.types.framing.keys().next().cloned();
    match framing_type.as_deref().and_then(|n| m.types.framing.get(n)) {
        Some(t) => FramingRule {
            framing_type,
            spacing: Some(t.spacing),
            thickness: Some(t.thickness),
            depth: Some(t.depth),
            header_height: None,
            openings: None,
            direction: t.direction.clone(),
            offset: None,
            length: None,
            material: t.material.clone(),
            density: None,
            beam_type: None,
            layout: None,
            spacing_rule: None,
            start: None,
            end: None,
        },
        None => FramingRule {
            framing_type: None,
            spacing: Some(406.0),
            thickness: Some(38.0),
            depth: Some(89.0),
            header_height: None,
            openings: None,
            direction: None,
            offset: None,
            length: None,
            material: None,
            density: None,
            beam_type: None,
            layout: None,
            spacing_rule: None,
            start: None,
            end: None,
        },
    }
}

/// The roles a member may take, in the order the lists give them.
pub fn roles() -> Vec<&'static str> {
    bimcraft_core::framing::Role::ALL.iter().map(|r| r.name()).collect()
}

/// A role's label for a person, from its core name (`bottom_plate` → `Bottom Plate`).
pub fn role_label(name: &str) -> String {
    name.split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The heading of a markdown table cell: `|` and a line break would break it.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\n', '\r'], " ")
}

/// A markdown row of `cells`.
fn row(cells: &[String]) -> String {
    format!("| {} |", cells.iter().map(|c| cell(c)).collect::<Vec<_>>().join(" | "))
}

/// The report of a host's framing: what `framing {id}` replied, as markdown. A host of no framing says so.
pub fn host_report(id: Id, reply: &Value) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Framing Members\n\nHost: {} ({})\n\n", id, reply["type"].as_str().unwrap_or("")));
    let members = reply["members"].as_array().cloned().unwrap_or_default();
    out.push_str(&format!("Members: {}\n\n", members.len()));
    if members.is_empty() {
        out.push_str("Nothing is framed here.\n");
    } else {
        out.push_str(&row(&["Key".into(), "Role".into(), "Section".into(), "Plies".into(), "Length".into()]));
        out.push('\n');
        out.push_str(&row(&["---".into(), "---".into(), "---".into(), "---".into(), "---".into()]));
        out.push('\n');
        for m in &members {
            let section = m["section"].as_array().cloned().unwrap_or_default();
            let section = if section.len() == 2 {
                format!("{} x {}", section[0].as_f64().unwrap_or(0.0), section[1].as_f64().unwrap_or(0.0))
            } else {
                String::new()
            };
            out.push_str(&row(&[
                m["key"].as_str().unwrap_or("").to_string(),
                role_label(m["role"].as_str().unwrap_or("")),
                section,
                m["plies"].as_u64().unwrap_or(1).to_string(),
                format!("{:.0}", m["length"].as_f64().unwrap_or(0.0)),
            ]));
            out.push('\n');
        }
        let cuts = reply["cut_list"].as_array().cloned().unwrap_or_default();
        if !cuts.is_empty() {
            out.push_str("\n## Cut List\n\n");
            out.push_str(&row(&["Role".into(), "Section".into(), "Plies".into(), "Length".into(), "Count".into()]));
            out.push('\n');
            out.push_str(&row(&["---".into(), "---".into(), "---".into(), "---".into(), "---".into()]));
            out.push('\n');
            for c in &cuts {
                let section = c["section"].as_array().cloned().unwrap_or_default();
                let section = if section.len() == 2 {
                    format!("{} x {}", section[0].as_f64().unwrap_or(0.0), section[1].as_f64().unwrap_or(0.0))
                } else {
                    String::new()
                };
                out.push_str(&row(&[
                    role_label(c["role"].as_str().unwrap_or("")),
                    section,
                    c["plies"].as_u64().unwrap_or(1).to_string(),
                    format!("{:.0}", c["length"].as_f64().unwrap_or(0.0)),
                    c["count"].as_u64().unwrap_or(0).to_string(),
                ]));
                out.push('\n');
            }
        }
    }
    if let Some(warnings) = reply["warnings"].as_array().filter(|w| !w.is_empty()) {
        out.push_str("\n## Warnings\n\n");
        for w in warnings {
            out.push_str(&format!("- {}\n", w.as_str().unwrap_or("")));
        }
    }
    out
}

/// The report of a system's members: a table of its members by role and section, with the count. None when `id` is no system.
pub fn system_report(m: &Model, id: Id) -> Option<String> {
    let sys = system(m, id)?;
    let mut out = format!("# Framing Members\n\nSystem: {} ({})\n\n", sys.name, sys.kind.name());
    if let Some(host) = sys.host {
        out.push_str(&format!("Host: {}\n", host));
    }
    if let Some(at) = sys.at {
        out.push_str(&format!("Location: {}, {}\n", at[0], at[1]));
    }
    out.push_str(&format!("Type: {}\n\n", sys.type_name));
    let members: Vec<&bimcraft_core::model::FramingMember> = m
        .elements
        .values()
        .filter_map(|e| match e {
            Element::FramingMember(mb) if mb.system == Some(m.guid(id)) => Some(mb),
            _ => None,
        })
        .collect();
    out.push_str(&format!("Members: {}\n\n", members.len()));
    if members.is_empty() {
        out.push_str("Nothing is laid here yet.\n");
    } else {
        out.push_str(&row(&["Key".into(), "Role".into(), "Section".into(), "Plies".into(), "Length".into()]));
        out.push('\n');
        out.push_str(&row(&["---".into(), "---".into(), "---".into(), "---".into(), "---".into()]));
        out.push('\n');
        for mb in members {
            out.push_str(&row(&[
                mb.key.clone(),
                role_label(mb.role.name()),
                mb.section(),
                mb.plies.to_string(),
                format!("{:.0}", mb.length()),
            ]));
            out.push('\n');
        }
    }
    Some(out)
}

/// The report of one member: its fields.
pub fn member_report(m: &Model, id: Id) -> Option<String> {
    let Element::FramingMember(mb) = m.elements.get(id)? else { return None };
    let mut out = "# Framing Member\n\n".to_string();
    out.push_str(&row(&["Field".into(), "Value".into()]));
    out.push('\n');
    out.push_str(&row(&["---".into(), "---".into()]));
    out.push('\n');
    for (name, value) in [
        ("Key", mb.key.clone()),
        ("Role", role_label(mb.role.name())),
        ("Section", mb.section()),
        ("Plies", mb.plies.to_string()),
        ("Start", format!("{:.0}, {:.0}, {:.0}", mb.start[0], mb.start[1], mb.start[2])),
        ("End", format!("{:.0}, {:.0}, {:.0}", mb.end[0], mb.end[1], mb.end[2])),
        ("Length", format!("{:.0}", mb.length())),
        ("Material", mb.material.clone()),
        ("Density", mb.density.map_or_else(String::new, |d| format!("{d}"))),
        ("Mass", mb.mass().map_or_else(String::new, |x| format!("{:.1}", x))),
    ] {
        out.push_str(&row(&[name.to_string(), value]));
        out.push('\n');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_made_free_of_the_ones_taken() {
        assert_eq!(free_name("Framing System", ["A"]), "Framing System");
        assert_eq!(free_name("Framing System", ["framing system"]), "Framing System 1");
        assert_eq!(free_name("X", ["X", "X 1"]), "X 2");
    }

    #[test]
    fn a_role_reads_as_words() {
        assert_eq!(role_label("bottom_plate"), "Bottom Plate");
        assert_eq!(role_label("stud"), "Stud");
        assert_eq!(role_label(""), "");
    }

    #[test]
    fn the_start_rule_falls_back_to_the_core_defaults() {
        let app = crate::app::App::sample();
        let m = &app.session.model;
        let rule = start_rule(m, None);
        assert!(rule.spacing.is_some());
        assert!(rule.framing_type.is_some(), "the sample house has framing types");
        assert!(!rules(m).is_empty());
    }
}
