//! Who uses a library entry, for `delete_type`'s refusal: each element with its family, type, level and position, each type
//! heading, standard, type and group member that names it. They are found where `Model::lib_refs_mut` visits them, so the
//! list adds up to what `Model::library_uses` counts ([families](../../../docs/areas/families.md)).

use crate::curtain::MullionProfile;
use crate::geom::P2;
use crate::ids::Id;
use crate::library::Kind;
use crate::model::{Element, Model};

/// How many users a message shows before `and N more`.
pub(crate) const SHOWN: usize = 5;

/// One user of an entry, and how many references it holds of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct UsedBy {
    pub(crate) owner: Owner,
    pub(crate) uses: usize,
}

/// Who holds a reference, in the order a message lists them: elements by id, then type headings, standards, types and
/// groups.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Owner {
    Element(Id),
    Section { type_name: String, part: SectionPart },
    ElevationType(String),
    LevelType(String),
    SpotElevationType(String),
    GridType(String),
    Standard { name: String, part: StandardPart },
    Type { category: String, name: String, what: String },
    Group { name: String, member: Id },
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SectionPart {
    Heading,
    Start,
    End,
}

impl SectionPart {
    fn what(&self) -> &'static str {
        match self {
            SectionPart::Heading => "heading",
            SectionPart::Start => "start",
            SectionPart::End => "end",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum StandardPart {
    Annotation,
    SectionType(String),
    ElevationType(String),
    LevelType(String),
    SpotElevationType(String),
}

impl StandardPart {
    fn what(&self) -> String {
        match self {
            StandardPart::Annotation => "annotation family".to_string(),
            StandardPart::SectionType(n) => format!("section type {} heading family", quoted(n)),
            StandardPart::ElevationType(n) => format!("elevation type {} heading family", quoted(n)),
            StandardPart::LevelType(n) => format!("level type {} heading family", quoted(n)),
            StandardPart::SpotElevationType(n) => format!("spot elevation type {} heading family", quoted(n)),
        }
    }
}

/// Every user of entry `target` of `kind`, each once with its number of references, in no particular order.
pub(crate) fn used_by(m: &Model, kind: &Kind, target: &str) -> Vec<UsedBy> {
    let mut out = Vec::new();
    for (id, e) in m.elements.iter() {
        let uses = references(e, kind, target);
        if uses > 0 {
            out.push(UsedBy { owner: Owner::Element(*id), uses });
        }
    }
    for (name, group) in m.detail_groups.iter().chain(m.model_groups.iter()) {
        for member in &group.members {
            let uses = references(&member.element, kind, target);
            if uses > 0 {
                out.push(UsedBy { owner: Owner::Group { name: name.clone(), member: member.id }, uses });
            }
        }
    }
    model_users(m, kind, target, &mut out);
    out
}

/// The users as one message tail, `component 100234 (…) and 2 more`, or none when nothing uses it.
pub(crate) fn refusal(m: &Model, kind: &Kind, target: &str) -> Option<String> {
    let mut list = used_by(m, kind, target);
    list.sort();
    // One owner may come from two places of the same kind (a family in a group's type and its placed member): the
    // descriptions are the same, so they are one record with their references added.
    list.dedup_by(|later, earlier| {
        if earlier.owner == later.owner {
            earlier.uses += later.uses;
            true
        } else {
            false
        }
    });
    if list.is_empty() {
        return None;
    }
    let mut text = list.iter().take(SHOWN).map(|u| describe(u, m, kind, target)).collect::<Vec<_>>().join(", ");
    if list.len() > SHOWN {
        text.push_str(&format!(" and {} more", list.len() - SHOWN));
    }
    Some(text)
}

/// How one user reads: `component 100234 (Chair: Small, level "Level 1", at [1000, 1000] mm) (2 uses)`.
pub(crate) fn describe(u: &UsedBy, m: &Model, kind: &Kind, target: &str) -> String {
    let mut text = match &u.owner {
        Owner::Element(id) => element_text(m, *id, kind, target),
        Owner::Section { type_name, part } => format!("section type {} ({} family)", quoted(type_name), part.what()),
        Owner::ElevationType(n) => format!("elevation type {} (heading family)", quoted(n)),
        Owner::LevelType(n) => format!("level type {} (heading family)", quoted(n)),
        Owner::SpotElevationType(n) => format!("spot elevation type {} (heading family)", quoted(n)),
        Owner::GridType(n) => format!("grid type {} (heading family)", quoted(n)),
        Owner::Standard { name, part } => format!("standard {} ({})", quoted(name), part.what()),
        Owner::Type { category, name, what } => format!("{category} type {} ({what})", quoted(name)),
        Owner::Group { name, member } if *member == 0 => format!("group {} (member)", quoted(name)),
        Owner::Group { name, member } => format!("group {} (member {member})", quoted(name)),
    };
    if u.uses > 1 {
        text.push_str(&format!(" ({} uses)", u.uses));
    }
    text
}

/// How many references `e` holds of `target` of `kind`: what its own visitor counts.
fn references(e: &Element, kind: &Kind, target: &str) -> usize {
    let mut e = e.clone();
    let mut uses = 0;
    e.lib_refs_mut(&mut |k, n| {
        if k == kind && n.as_str() == target {
            uses += 1;
        }
    });
    uses
}

/// The references of the model's own holders, outside its elements: type headings, standards, type to type, groups.
fn model_users(m: &Model, kind: &Kind, target: &str, out: &mut Vec<UsedBy>) {
    if matches!(kind, Kind::Family | Kind::FamilyType) {
        mullion_users(m, kind, target, out);
        fascia_users(m, kind, target, out);
    }
    if *kind == Kind::Family {
        heading_users(m, target, out);
        standard_users(m, target, out);
    }
    if let Kind::Type(category) = kind {
        type_users(m, category, target, out);
    }
}

fn add(out: &mut Vec<UsedBy>, owner: Owner, uses: usize) {
    if uses > 0 {
        out.push(UsedBy { owner, uses });
    }
}

fn mullion_users(m: &Model, kind: &Kind, target: &str, out: &mut Vec<UsedBy>) {
    for (category, types) in [("mullion", &m.types.mullion), ("cornermullion", &m.types.corner_mullion)] {
        for (name, x) in types {
            let MullionProfile::Family { family, type_name } = &x.profile else { continue };
            let (held, what) = match kind {
                Kind::Family => (family == target, "profile family"),
                Kind::FamilyType => (format!("{family}: {type_name}") == target, "profile type"),
                _ => (false, ""),
            };
            if held {
                add(out, Owner::Type { category: category.to_string(), name: name.clone(), what: what.to_string() }, 1);
            }
        }
    }
}

fn fascia_users(m: &Model, kind: &Kind, target: &str, out: &mut Vec<UsedBy>) {
    for (name, x) in &m.types.fascia {
        let (held, what) = match kind {
            Kind::Family => (x.profile == target, "profile family"),
            Kind::FamilyType => (format!("{}: {}", x.profile, x.profile_type) == target, "profile type"),
            _ => (false, ""),
        };
        if held {
            add(out, Owner::Type { category: "fascia".to_string(), name: name.clone(), what: what.to_string() }, 1);
        }
    }
}

fn heading_users(m: &Model, target: &str, out: &mut Vec<UsedBy>) {
    let holds = |h: &Option<crate::headings::HeadingFamily>| h.as_ref().is_some_and(|h| h.family == target);
    for (name, t) in &m.section_types {
        for (part, family) in
            [(SectionPart::Heading, &t.heading.family), (SectionPart::Start, &t.start_family), (SectionPart::End, &t.end_family)]
        {
            if holds(family) {
                add(out, Owner::Section { type_name: name.clone(), part }, 1);
            }
        }
    }
    for (name, t) in &m.elevation_types {
        if holds(&t.heading.family) {
            add(out, Owner::ElevationType(name.clone()), 1);
        }
    }
    for (name, t) in &m.level_types {
        if holds(&t.heading.family) {
            add(out, Owner::LevelType(name.clone()), 1);
        }
    }
    for (name, t) in &m.spot_elevation_types {
        if holds(&t.heading.family) {
            add(out, Owner::SpotElevationType(name.clone()), 1);
        }
    }
    for (name, t) in &m.grid_types {
        if holds(&t.heading.family) {
            add(out, Owner::GridType(name.clone()), 1);
        }
    }
}

fn standard_users(m: &Model, target: &str, out: &mut Vec<UsedBy>) {
    let holds = |h: &Option<crate::headings::HeadingFamily>| h.as_ref().is_some_and(|h| h.family == target);
    for (name, d) in &m.standards {
        if d.annotation_families.contains_key(target) {
            add(out, Owner::Standard { name: name.clone(), part: StandardPart::Annotation }, 1);
        }
        for (type_name, t) in &d.section_types {
            if holds(&t.heading.family) {
                add(out, Owner::Standard { name: name.clone(), part: StandardPart::SectionType(type_name.clone()) }, 1);
            }
        }
        for (type_name, t) in &d.elevation_types {
            if holds(&t.heading.family) {
                add(out, Owner::Standard { name: name.clone(), part: StandardPart::ElevationType(type_name.clone()) }, 1);
            }
        }
        for (type_name, t) in &d.level_heads {
            if holds(&t.heading.family) {
                add(out, Owner::Standard { name: name.clone(), part: StandardPart::LevelType(type_name.clone()) }, 1);
            }
        }
        for (type_name, t) in &d.spot_elevations {
            if holds(&t.heading.family) {
                add(out, Owner::Standard { name: name.clone(), part: StandardPart::SpotElevationType(type_name.clone()) }, 1);
            }
        }
    }
}

fn type_users(m: &Model, category: &str, target: &str, out: &mut Vec<UsedBy>) {
    match category {
        "framing" => {
            for (name, x) in &m.types.framing_system {
                if x.framing_type.as_deref() == Some(target) {
                    add(
                        out,
                        Owner::Type { category: "framingsystem".to_string(), name: name.clone(), what: "framing rule".to_string() },
                        1,
                    );
                }
            }
            for (name, x) in &m.types.wall {
                if x.framing.as_deref() == Some(target) {
                    add(out, Owner::Type { category: "wall".to_string(), name: name.clone(), what: "framing".to_string() }, 1);
                }
            }
            for (name, x) in &m.types.floor {
                if x.framing.as_deref() == Some(target) {
                    add(out, Owner::Type { category: "floor".to_string(), name: name.clone(), what: "framing".to_string() }, 1);
                }
            }
            for (name, x) in &m.types.roof {
                if x.framing.as_deref() == Some(target) {
                    add(out, Owner::Type { category: "roof".to_string(), name: name.clone(), what: "framing".to_string() }, 1);
                }
            }
        }
        "floor" | "ceiling" => {
            for (name, x) in &m.types.room {
                let held = if category == "floor" { x.floor.as_deref() } else { x.ceiling.as_deref() } == Some(target);
                if held {
                    add(out, Owner::Type { category: "room".to_string(), name: name.clone(), what: category.to_string() }, 1);
                }
            }
        }
        "curtainpanel" | "mullion" | "cornermullion" => {
            let kind = Kind::Type(category.to_string());
            for (name, x) in &m.types.wall {
                if let Some(layout) = &x.curtain {
                    let uses = curtain_references(layout, &kind, target);
                    add(out, Owner::Type { category: "wall".to_string(), name: name.clone(), what: "curtain".to_string() }, uses);
                }
            }
        }
        _ => {}
    }
}

/// How many references of `target` a wall type's curtain layout holds.
fn curtain_references(layout: &crate::curtain::CurtainLayout, kind: &Kind, target: &str) -> usize {
    let mut layout = layout.clone();
    let mut uses = 0;
    layout.names_mut(&mut |k, n| {
        if k == kind && n.as_str() == target {
            uses += 1;
        }
    });
    uses
}

/// An element as a message names it: its category and id, then its family and type, level and position.
fn element_text(m: &Model, id: Id, kind: &Kind, target: &str) -> String {
    let Some(e) = m.elements.get(id) else { return format!("element {id}") };
    let mut parts = Vec::new();
    if matches!(kind, Kind::Family | Kind::FamilyType)
        && let Some((family, type_name)) = element_family(e, kind, target)
    {
        parts.push(format!("{}: {}", plain(&family), plain(&type_name)));
    }
    if let Some(level) = level_name(m, e) {
        parts.push(format!("level {}", quoted(&level)));
    }
    if let Some(at) = position(e) {
        parts.push(format!("at [{}, {}] mm", millimetres(at.0), millimetres(at.1)));
    }
    let mut text = format!("{} {id}", e.category());
    if !parts.is_empty() {
        text.push_str(&format!(" ({})", parts.join(", ")));
    }
    text
}

/// The family and type an element names `target` through, when that is a family or a family type.
fn element_family(e: &Element, kind: &Kind, target: &str) -> Option<(String, String)> {
    let holds = |family: &str, type_name: &str| match kind {
        Kind::Family => family == target,
        Kind::FamilyType => format!("{family}: {type_name}") == target,
        _ => false,
    };
    match e {
        Element::Component(x) => holds(&x.family, &x.type_name).then(|| (x.family.clone(), x.type_name.clone())),
        Element::Annotation(x) => holds(&x.family, &x.type_name).then(|| (x.family.clone(), x.type_name.clone())),
        Element::Door(x) | Element::Window(x) => {
            let family = x.family.as_deref()?;
            holds(family, &x.type_name).then(|| (family.to_string(), x.type_name.clone()))
        }
        Element::PlantingArea(x) => x.mix.iter().find(|p| holds(&p.family, &p.type_name)).map(|p| (p.family.clone(), p.type_name.clone())),
        Element::Wall(x) => {
            x.sweeps.iter().find(|sw| holds(&sw.profile, &sw.type_name)).map(|sw| (sw.profile.clone(), sw.type_name.clone()))
        }
        _ => None,
    }
}

/// The name of the level an element is on, when it has one and it is named.
fn level_name(m: &Model, e: &Element) -> Option<String> {
    let level = m.level(m.level_of(e)?)?;
    (!level.name.trim().is_empty()).then(|| level.name.clone())
}

/// Where an element stands in plan, when it has an insertion point.
fn position(e: &Element) -> Option<P2> {
    match e {
        Element::Component(x) => Some(x.at),
        Element::Annotation(x) => Some(x.at),
        Element::Column(x) | Element::StructuralColumn(x) | Element::Footing(x) => Some(x.at),
        Element::Spot(x) => Some(x.at),
        Element::Dimension(x) => Some(x.at),
        Element::Text(x) => Some(x.at),
        Element::PointCloud(x) => Some(x.at),
        Element::CadImport(x) => Some(x.at),
        Element::Image(x) => Some(x.at),
        Element::NorthArrow(x) => Some(x.at),
        Element::Link(x) => Some(x.at),
        Element::Viewport(x) => Some(x.at),
        _ => None,
    }
}

/// A name as a message shows it: one line, with no control characters.
fn plain(name: &str) -> String {
    name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// A name in double quotes.
fn quoted(name: &str) -> String {
    format!("\"{}\"", plain(name))
}

/// A length in millimetres, to a hundredth and without trailing zeros: `1000`, `1000.5`.
fn millimetres(x: f64) -> String {
    if !x.is_finite() {
        return "0".to_string();
    }
    let r = (x * 100.0).round() / 100.0;
    if r == 0.0 {
        return "0".to_string();
    }
    let mut text = format!("{r:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}
