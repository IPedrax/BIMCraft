//! Windows joined into one: those of a wall whose frames touch, read as one unit by the fields its windows have for it. Worked out
//! from the wall's openings, never stored; the typed value Window Unit joins or parts them where touching guesses wrong.

use bimcraft_i18n::msg;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::geom::P2;
use crate::ids::Key;
use crate::library::{Entry, Kind as LibKind};
use crate::model::{Element, Guid, Id, Model, ParameterKind, ProjectParameter, TOL, Tag};
use crate::phasing;
use crate::schedule::Kind;

/// The widest gap between two openings that a mull fills, mm: under a stud, which parts two windows framed side by side.
const MULL: f64 = 25.0;
/// The farthest apart two windows may be and be joined by the value typed on both, mm: a wide post.
const POST: f64 = 300.0;

/// The value that joins or parts windows, until the project renames it: a text parameter of windows, made when one is first given it.
pub const WINDOW_UNIT: &str = msg!("Window Unit");
/// What it says it is.
const SAYS: &str = msg!("Windows side by side with the same text are one unit; with another text they are not");
/// The parameter's GUID in every project.
pub const GUID: Guid = Guid::from_u128(0x3d1f_6a0b_92c4_4e57_8b16_5f0c_7ae2_d943);

/// The fields a window has of its unit: a window alone is a unit of one.
const FIELDS: [(&str, Kind); 8] = [
    (msg!("Unit Width"), Kind::Length),
    (msg!("Unit Height"), Kind::Length),
    (msg!("Unit Count"), Kind::Number),
    (msg!("Unit Mark"), Kind::Text),
    (msg!("Unit Size"), Kind::Text),
    (msg!("Unit Overall Size"), Kind::Text),
    (msg!("Unit Head Height"), Kind::Length),
    (msg!("Unit Sill Height"), Kind::Length),
];

/// Windows of one wall that read as one: along the wall from its start, the lower of two over each other first.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub members: Vec<Id>,
    /// From where to where along the wall's line, and from what height to what over its base, mm.
    pub along: [f64; 2],
    pub up: [f64; 2],
}

/// An opening as the wall holds it.
struct Placed<'a> {
    id: Id,
    along: [f64; 2],
    up: [f64; 2],
    /// Whether it may be of a unit: a window not touching a door.
    joins: bool,
    /// The phases it stands in and its design option.
    stands: (usize, Option<usize>, Option<&'a str>),
    said: Option<&'a str>,
}

/// How far `b` starts past the end of `a`; negative where one lies over the other.
fn gap(a: [f64; 2], b: [f64; 2]) -> f64 {
    (b[0] - a[1]).max(a[0] - b[1])
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= TOL
}

/// Whether two openings touch as mulled ones do, by where they are alone: beside each other with the same head or sill, or one over the
/// other with a side in line. `most` is the widest gap.
fn touch(a: &Placed<'_>, b: &Placed<'_>, most: f64) -> bool {
    let (beside, over) = (gap(a.along, b.along), gap(a.up, b.up));
    let lined = |a: [f64; 2], b: [f64; 2]| same(a[0], b[0]) || same(a[1], b[1]);
    ((-TOL..=most + TOL).contains(&beside) && over < -TOL && lined(a.up, b.up))
        || ((-TOL..=most + TOL).contains(&over) && beside < -TOL && lined(a.along, b.along))
}

/// Whether windows `a` and `b` of `all` are of one unit.
fn joined(a: &Placed<'_>, b: &Placed<'_>, all: &[Placed<'_>]) -> bool {
    if !a.joins || !b.joins || a.stands != b.stands || a.said != b.said {
        return false;
    }
    if touch(a, b, MULL) {
        return true;
    }
    if a.said.is_none() {
        return false;
    }
    // Next to each other, with no opening between.
    let (beside, over) = (gap(a.along, b.along), gap(a.up, b.up));
    let near = |g: f64| (-TOL..=POST + TOL).contains(&g);
    let between = |x: [f64; 2], y: [f64; 2]| if x[0] <= y[0] { [x[1], y[0]] } else { [y[1], x[0]] };
    let both = |x: [f64; 2], y: [f64; 2]| [x[0].max(y[0]), x[1].min(y[1])];
    let (along, up) = if near(beside) && over < -TOL {
        (between(a.along, b.along), both(a.up, b.up))
    } else if near(over) && beside < -TOL {
        (both(a.along, b.along), between(a.up, b.up))
    } else {
        return false;
    };
    // `all` goes by where each starts: past the gap there is none to look at.
    let end = all.partition_point(|o| o.along[0] < along[1] - TOL);
    !all[..end].iter().any(|o| o.id != a.id && o.id != b.id && gap(o.along, along) < -TOL && gap(o.up, up) < -TOL)
}

impl Model {
    /// The unit window `id` is of, itself alone where nothing touches it; none for what isn't a window in a wall.
    pub fn window_unit(&self, id: impl Key) -> Option<Unit> {
        let id = self.elements.id(id)?;
        let Some(Element::Window(o)) = self.elements.get(id) else { return None };
        self.window_units(o.host).iter().find(|u| u.members.contains(&id)).cloned()
    }

    /// The units of wall `wall`'s windows, kept until the elements, the types or the families change.
    pub fn window_units(&self, wall: Guid) -> Arc<Vec<Unit>> {
        self.derived.window_units(self, wall, || self.find_window_units(wall))
    }

    /// The windows tag `t` names as one, where its type names them whole and there are several.
    pub(crate) fn tagged_unit(&self, t: &Tag) -> Option<Unit> {
        self.tag_type(t).filter(|ty| ty.whole_unit)?;
        self.window_unit(t.host).filter(|u| u.members.len() > 1)
    }

    /// Everything tag `t` names: what it is on, and the windows joined with it where its type names them whole.
    pub(crate) fn tag_names(&self, t: &Tag) -> Vec<Guid> {
        self.tagged_unit(t).map_or_else(|| vec![t.host], |u| u.members.iter().map(|id| self.guid(*id)).collect())
    }

    /// The middle of `unit`, of the wall window `host` is in, on the wall's line.
    pub(crate) fn unit_middle(&self, host: Guid, unit: &Unit) -> Option<P2> {
        let Some(Element::Window(o)) = self.elements.get(host) else { return None };
        self.wall(o.host).map(|w| crate::walls::Axis::of(w).at((unit.along[0] + unit.along[1]) / 2.0, 0.0))
    }

    /// [`Model::tag_point`] of what tag `t` names: the middle of the windows it names as one, where it does.
    pub(crate) fn tagged_point(&self, t: &Tag) -> Option<[f64; 3]> {
        let at = self.tag_point(t.host)?;
        let Some(unit) = self.tagged_unit(t) else { return Some(at) };
        let e = self.elements.get(t.host)?;
        let Element::Window(o) = e else { return Some(at) };
        // As far from the host's own middle as the unit's is, along the wall and up.
        let by = self.unit_middle(t.host, &unit)? - self.anchor(t.host)?;
        let own = self.opening_middle(o).1 + self.opening_type(e).map_or(0.0, |t| t.height / 2.0);
        Some([at[0] + by.0, at[1] + by.1, at[2] + (unit.up[0] + unit.up[1]) / 2.0 - own])
    }

    /// What Window Unit is called in the project.
    fn window_unit_name(&self) -> &str {
        self.library.by_guid(GUID).filter(|(_, e)| e.kind == LibKind::Parameter).map_or(WINDOW_UNIT, |(_, e)| e.name.as_str())
    }

    fn find_window_units(&self, wall: Guid) -> Vec<Unit> {
        let name = self.window_unit_name();
        let mut all: Vec<Placed<'_>> = Vec::new();
        let mut doors: Vec<usize> = Vec::new();
        for id in self.lookup().referrers(&wall) {
            // What fills a curtain wall's panel is the curtain wall's.
            let Some(e @ (Element::Door(o) | Element::Window(o))) = self.elements.get(id) else { continue };
            if o.host != wall || o.cell.is_some() {
                continue;
            }
            let Some(t) = self.opening_type(e) else { continue };
            let (middle, sill) = self.opening_middle(o);
            let phase = |key| phasing::value(self, e, key).and_then(|n| phasing::index(self, n));
            let place = [middle - t.width / 2.0, middle + t.width / 2.0, sill, sill + t.height];
            if !place.iter().all(|v| v.is_finite()) {
                continue;
            }
            all.push(Placed {
                id,
                along: [place[0], place[1]],
                up: [place[2], place[3]],
                joins: matches!(e, Element::Window(_)),
                stands: (phase(phasing::CREATED).unwrap_or(0), phase(phasing::DEMOLISHED), phasing::value(self, e, phasing::OPTION)),
                said: o.params.get(name).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()),
            });
        }
        all.sort_by(|a, b| a.along[0].total_cmp(&b.along[0]).then(a.up[0].total_cmp(&b.up[0])).then(a.id.cmp(&b.id)));
        doors.extend(all.iter().enumerate().filter(|(_, o)| !o.joins).map(|(k, _)| k));
        // A window by a door is the door's sidelight or transom, and no unit's.
        for d in doors {
            let (along, up) = (all[d].along, all[d].up);
            for o in all.iter_mut().filter(|o| gap(o.along, along) <= MULL + TOL && gap(o.up, up) <= MULL + TOL) {
                o.joins = false;
            }
        }
        // Each window's unit, as the first of it: joined to those that start before it ends.
        let mut of: Vec<usize> = (0..all.len()).collect();
        fn first(of: &mut [usize], mut k: usize) -> usize {
            while of[k] != k {
                of[k] = of[of[k]];
                k = of[k];
            }
            k
        }
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                if all[j].along[0] > all[i].along[1] + POST + TOL {
                    break;
                }
                let (a, b) = (first(&mut of, i), first(&mut of, j));
                if a != b && joined(&all[i], &all[j], &all) {
                    of[a.max(b)] = a.min(b);
                }
            }
        }
        let mut units: BTreeMap<usize, Unit> = BTreeMap::new();
        for (k, o) in all.iter().enumerate() {
            if !matches!(self.elements.get(o.id), Some(Element::Window(_))) {
                continue;
            }
            let unit = units.entry(first(&mut of, k)).or_insert_with(|| Unit { members: Vec::new(), along: o.along, up: o.up });
            unit.members.push(o.id);
            unit.along = [unit.along[0].min(o.along[0]), unit.along[1].max(o.along[1])];
            unit.up = [unit.up[0].min(o.up[0]), unit.up[1].max(o.up[1])];
        }
        units.into_values().collect()
    }

    /// A size as a tag letters it: 3⁰5⁰ in feet, else 900 x 1500.
    fn size_said(&self, width: f64, height: f64) -> String {
        if self.units.imperial() {
            format!("{}{}", crate::size_text::feet_inches(width), crate::size_text::feet_inches(height))
        } else {
            format!("{} x {}", self.units.length(width), self.units.length(height))
        }
    }

    /// The sizes of a unit's windows as a tag letters them, alike ones said once: 3⁰5⁰ alone, (3) 3⁰5⁰ for three, (2) 3⁰5⁰, 5⁰5⁰ for
    /// two and another; 900 x 1500 in a metric project.
    fn unit_size(&self, unit: &Unit) -> String {
        let mut sizes: Vec<(String, usize)> = Vec::new();
        for id in &unit.members {
            let Some(t) = self.elements.get(*id).and_then(|e| self.opening_type(e)) else { continue };
            let size = self.size_said(t.width, t.height);
            match sizes.iter_mut().find(|(s, _)| *s == size) {
                Some((_, n)) => *n += 1,
                None => sizes.push((size, 1)),
            }
        }
        sizes.into_iter().map(|(s, n)| if n > 1 { format!("({n}) {s}") } else { s }).collect::<Vec<_>>().join(", ")
    }

    /// What field `name` of window `id`'s unit holds.
    pub(crate) fn window_unit_field(&self, id: Id, name: &str) -> Value {
        let Some(unit) = self.window_unit(id) else { return Value::Null };
        let hundredth = |x: f64| (x * 100.0).round() / 100.0;
        // Above the level the window is on, as its own Sill Height and Head Height are.
        let base = -self.elements.get(id).map_or(0.0, |e| self.sill_datum(e));
        match name {
            "Unit Width" => json!(hundredth(unit.along[1] - unit.along[0])),
            "Unit Height" => json!(hundredth(unit.up[1] - unit.up[0])),
            "Unit Count" => json!(unit.members.len()),
            "Unit Head Height" => json!(hundredth(base + unit.up[1])),
            "Unit Sill Height" => json!(hundredth(base + unit.up[0])),
            "Unit Size" => json!(self.unit_size(&unit)),
            "Unit Overall Size" => json!(self.size_said(unit.along[1] - unit.along[0], unit.up[1] - unit.up[0])),
            "Unit Mark" => {
                let said = |o: &crate::model::Opening| {
                    o.params.get(self.window_unit_name()).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty()).map(String::from)
                };
                let Some(Element::Window(o)) = unit.members.first().and_then(|id| self.elements.get(*id)) else { return Value::Null };
                said(o).or_else(|| Some(o.mark.clone()).filter(|v| !v.trim().is_empty())).map_or(Value::Null, Value::String)
            }
            _ => Value::Null,
        }
    }
}

/// The fields of a window's unit that category `cat` has in `m`: a project's own parameter of the name is what the name means.
pub(crate) fn fields<'a>(m: &'a Model, cat: &'a str) -> impl Iterator<Item = (&'static str, Kind)> + 'a {
    FIELDS.into_iter().filter(move |(n, _)| cat == "window" && !held(m, n))
}

/// Whether `name` is what a field of a window's unit is called, in any project.
pub(crate) fn is_named(name: &str) -> bool {
    FIELDS.iter().any(|(n, _)| *n == name)
}

/// Whether `name` is a field of a window's unit.
pub(crate) fn is_field(m: &Model, name: &str) -> bool {
    fields(m, "window").any(|(n, _)| n == name)
}

/// Whether windows have a project parameter `name`.
fn held(m: &Model, name: &str) -> bool {
    m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == "window"))
}

/// Whether `name` is the value that joins windows, in a project that has no parameter for it yet.
pub(crate) fn unset(m: &Model, cat: &str, name: &str) -> bool {
    cat == "window" && name == WINDOW_UNIT && m.library.by_guid(GUID).is_none() && !m.parameters.contains_key(name)
}

/// Make the parameter, for a window about to be given its first.
pub(crate) fn declare(m: &mut Model) -> Result<(), String> {
    if m.parameters.len() >= crate::model::MAX_PROJECT_PARAMETERS {
        return Err("the project has as many parameters as it holds".into());
    }
    let p = ProjectParameter {
        kind: ParameterKind::Text,
        categories: vec!["window".into()],
        description: m.language.word(SAYS).into(),
        group: crate::family::Under::read("Identity Data"),
        ..ProjectParameter::default()
    };
    m.parameters.insert(WINDOW_UNIT.into(), p);
    let id = m.fresh_library_id();
    m.library.insert(id, Entry { kind: LibKind::Parameter, name: WINDOW_UNIT.into(), guid: GUID })
}
