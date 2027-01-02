//! Who uses a library entry, as `delete_type`'s refusal says it: each element with its family and type, its level and where it
//! stands; each type, heading, standard and group by its name and the part of it that names the entry. All of it is read off the
//! one list of names ([`Model::names_mut`], names.rs), so it adds up to what `Model::library_uses` counts, and a new holder of
//! names is told here without a line of its own ([families](../../../docs/areas/families.md)).

use crate::assets::{User, describe};
use crate::geom::P2;
use crate::ids::Id;
use crate::library::Kind;
use crate::model::{Element, Model};
use crate::names::{Holder, Part};

/// How many users a message shows before `and N more`.
pub(crate) const SHOWN: usize = 5;

/// One user of an entry, by one part of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UsedBy {
    user: User,
    /// Which part of a type, a heading or a standard names it; empty where there is no more to say.
    part: String,
    /// The `family: type` an element names it by, where it is a family or one's type.
    family_type: Option<String>,
    /// How many times it names it there.
    pub(crate) uses: usize,
}

/// Every user of the entry `target` of `kind`, each once, in the order of the list of names: the elements by id, then the
/// types, the headings, the groups, the standards and the project.
pub(crate) fn used_by(m: &Model, kind: &Kind, target: &str) -> Vec<UsedBy> {
    let mut out: Vec<UsedBy> = Vec::new();
    let types = format!("{target}: ");
    let mut type_of: Option<(Id, String)> = None;
    m.clone().names_mut(&mut |holder, slot, k, name| {
        // A family's name comes with its type's, before it or after it.
        if let (Holder::Element(id), Kind::Family, Kind::FamilyType) = (holder, kind, k)
            && name.starts_with(&types)
        {
            match out.last_mut().filter(|u| u.user == User::Element(*id) && u.family_type.is_none()) {
                Some(u) => u.family_type = Some(name.clone()),
                None => type_of = Some((*id, name.clone())),
            }
        }
        if k != kind || name != target {
            return;
        }
        let user = User::of(holder, slot);
        let part = match (holder, slot.part) {
            (Holder::Element(_), _) | (_, Part::Is("parameter")) => String::new(),
            (_, Part::Layer(i)) => format!("layer {}", i + 1),
            (_, Part::Is(part)) => part.to_string(),
        };
        // One holder's names come one after another.
        if let Some(last) = out.last_mut().filter(|u| u.user == user && u.part == part) {
            last.uses += 1;
            return;
        }
        let family_type = match (&user, kind) {
            (User::Element(_), Kind::FamilyType) => Some(name.clone()),
            (User::Element(id), _) => type_of.take().filter(|(of, _)| of == id).map(|(_, t)| t),
            _ => None,
        };
        out.push(UsedBy { user, part, family_type, uses: 1 });
    });
    out
}

/// The users in a message, `component 100234 (…), section type Section 1 (heading family) and 2 more`; none when nothing uses it.
pub(crate) fn refusal(m: &Model, kind: &Kind, target: &str) -> Option<String> {
    message(m, &used_by(m, kind, target))
}

/// [`refusal`] for a type's own command (`line_style`, `text_type`, …), which takes the type out of the project's standard
/// too: a standard's copy of it is no reason to keep it.
pub(crate) fn refusal_but_standards(m: &Model, kind: &Kind, target: &str) -> Option<String> {
    let mut list = used_by(m, kind, target);
    list.retain(|u| !matches!(&u.user, User::Entry { kind: Kind::Standard, .. }));
    message(m, &list)
}

fn message(m: &Model, list: &[UsedBy]) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let more = if list.len() > SHOWN { format!(" and {} more", list.len() - SHOWN) } else { String::new() };
    Some(format!("{}{more}", list.iter().take(SHOWN).map(|u| told(u, m)).collect::<Vec<_>>().join(", ")))
}

/// How one user reads: `component 100234 (Chair: Small, level Level 1, at [1000, 1000] mm) (2 uses)`.
fn told(u: &UsedBy, m: &Model) -> String {
    let mut text = plain(&describe(&u.user, m));
    let more = match &u.user {
        User::Element(id) => element_parts(m, *id, u.family_type.as_deref()),
        _ => u.part.clone(),
    };
    if !more.is_empty() {
        text.push_str(&format!(" ({more})"));
    }
    if u.uses > 1 {
        text.push_str(&format!(" ({} uses)", u.uses));
    }
    text
}

/// What helps to find an element: the family and type it names, its level and where it stands.
fn element_parts(m: &Model, id: Id, family_type: Option<&str>) -> String {
    let Some(e) = m.elements.get(id) else { return String::new() };
    let level = m.level_of(e).and_then(|l| m.level(l)).map(|l| l.name.trim()).filter(|n| !n.is_empty());
    let at = position(e).map(|at| format!("at [{}, {}] mm", millimetres(at.0), millimetres(at.1)));
    [family_type.map(plain), level.map(|l| format!("level {}", plain(l))), at].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Where an element stands in plan, when it has an insertion point.
fn position(e: &Element) -> Option<P2> {
    match e {
        Element::Component(x) => Some(x.at),
        Element::Annotation(x) => Some(x.at),
        Element::Column(x) | Element::StructuralColumn(x) | Element::Footing(x) => Some(x.at),
        Element::Spot(x) => Some(x.at),
        Element::Text(x) => Some(x.at),
        _ => None,
    }
}

/// A name as a message shows it: one line, with no control characters.
fn plain(name: &str) -> String {
    name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// A length in millimetres, to a hundredth and without trailing zeros: `1000`, `1000.5`.
fn millimetres(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    // Not `-0`.
    if r == 0.0 || !r.is_finite() { "0".into() } else { format!("{r}") }
}
