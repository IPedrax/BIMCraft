//! Revit's Inquiry, and more: elements found by what names them (Select by ID), and what names the elements selected (IDs of
//! Selection). An element is named by its id, its GUID (with or without its dashes and braces, in either case) or its IFC
//! GlobalId (its GUID in 22 characters), any number of them at once, as pasted from a schedule, a clash report or an IFC
//! viewer: separated by spaces, commas, semicolons or lines.

use std::collections::BTreeSet;

use crate::geom::P2;
use crate::model::{Element, Guid, Id, Model};

/// The most a list may say, in characters, and the most names it may hold.
pub const MAX_LIST: usize = 1 << 20;
pub const MAX_NAMES: usize = 10_000;

/// What a list found: the elements, each once, in the order named; the library's entries (types, materials…), which are
/// no elements to select; and what named none.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub ids: Vec<Id>,
    pub library: Vec<Id>,
    pub missing: Vec<String>,
}

/// The elements `text` names; too long a list is cut at [`MAX_LIST`] characters and [`MAX_NAMES`] names.
pub fn find(m: &Model, text: &str) -> Found {
    let mut out = Found::default();
    let mut seen = BTreeSet::new();
    for word in words(text) {
        match (one(m, word), library(m, word)) {
            (Some(id), _) if seen.insert(id) => out.ids.push(id),
            (None, Some(id)) if seen.insert(id) => out.library.push(id),
            (Some(_), _) | (None, Some(_)) => {}
            (None, None) => out.missing.push(word.to_string()),
        }
    }
    out
}

/// The names a list holds, as pasted: separated by spaces, commas, semicolons or lines; too long a list is cut at
/// [`MAX_LIST`] characters and [`MAX_NAMES`] names. What a family document's Select by ID reads too (`family::select`).
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    let end = (0..=MAX_LIST.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    let text = text.get(..end).unwrap_or_default();
    text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';')).filter(|w| !w.is_empty()).take(MAX_NAMES)
}

/// The element `word` names: an id, a GUID, or an IFC GlobalId.
pub fn one(m: &Model, word: &str) -> Option<Id> {
    m.elements.id(guid_of(word)?)
}

/// The library entry or part `word` names: its id, its GUID, or that GUID as an IFC GlobalId.
pub fn library(m: &Model, word: &str) -> Option<Id> {
    let g = guid_of(word)?;
    match g.pending() {
        Some(id) => m.library.taken(id).then_some(id),
        None => m.library.by_guid(g).map(|(id, _)| id).or_else(|| m.library.part_by_guid(g).map(|(id, _)| id)),
    }
}

/// The GUID `word` is, however written, or the id it is (a pending GUID).
pub(crate) fn guid_of(word: &str) -> Option<Guid> {
    let word = word.trim().trim_matches(|c| matches!(c, '"' | '\''));
    Guid::parse(word)
        .or_else(|| {
            // A GUID without its dashes: 32 hex digits.
            (word.len() == 32 && word.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| u128::from_str_radix(word, 16).ok())
                .flatten()
                .map(Guid::from_u128)
        })
        .or_else(|| crate::ifc::expand(word).map(Guid::from_u128))
}

/// What names element `id`: its id, its GUID, its IFC GlobalId; and what it is, its category and what it is called.
#[derive(Debug, Clone, PartialEq)]
pub struct Names {
    pub id: Id,
    pub guid: Guid,
    pub ifc: String,
    /// The element's category, or what the library entry is (`material`, `wall type`).
    pub category: String,
    pub name: String,
}

pub fn names(m: &Model, id: Id) -> Option<Names> {
    if let Some(p) = m.library.part(id) {
        let ifc = crate::ifc::compress(p.guid.as_u128());
        return Some(Names { id, guid: p.guid, ifc, category: p.what.to_string(), name: p.name() });
    }
    if let Some(e) = m.library.get(id) {
        let ifc = crate::ifc::compress(e.guid.as_u128());
        return Some(Names { id, guid: e.guid, ifc, category: e.kind.label(), name: e.name.clone() });
    }
    let e = m.elements.get(id)?;
    let guid = m.elements.guid(id)?;
    let j = crate::element_json(m, id);
    let name = ["name", "type", "number", "mark", "text"].iter().find_map(|k| j[*k].as_str().filter(|s| !s.is_empty())).unwrap_or_default();
    Some(Names { id, guid, ifc: crate::ifc::compress(guid.as_u128()), category: e.category().to_string(), name: name.to_string() })
}

/// The box round elements `ids` in the model, its least corner and its greatest: a run's ends, what a component builds and its
/// connectors, and of anything else its bounds. None where none of them has a place.
pub fn around(m: &Model, ids: &[Id]) -> Option<[crate::view3d::P3; 2]> {
    let mut cache = crate::bounds::BoundsCache::new(1 << 20);
    let mut all: Vec<crate::view3d::P3> = Vec::new();
    for &id in ids {
        if let crate::bounds::Bounds::Box(b) = cache.get(m, id) {
            all.extend(b);
        }
        match m.elements.get(id) {
            Some(Element::Component(c)) => {
                all.push(m.component_placement(c).insertion);
                all.extend(m.component_connectors(c).into_iter().filter_map(|(_, at, _)| at));
            }
            Some(e) => all.extend(m.run_geom(e).into_iter().flat_map(|g| [g.a, g.b])),
            None => {}
        }
    }
    let mut all = all.into_iter().filter(|p| p.iter().all(|x| x.is_finite()));
    let first = all.next()?;
    Some(all.fold([first, first], |[lo, hi], p| {
        [std::array::from_fn(|i| f64::min(lo[i], p[i])), std::array::from_fn(|i| f64::max(hi[i], p[i]))]
    }))
}

/// The plan to show elements `ids` in, and the rectangle they take in it, south-west corner then north-east: the plan of the
/// level the first standing on one stands on (a level's own; grids and the rest, the lowest), where they are drawn there.
/// None when the plan draws none of them (sheets, schedules, what its view hides).
pub fn shown(m: &Model, ids: &[Id]) -> Option<(Id, [P2; 2])> {
    let on = |id: &Id| match m.elements.get(*id)? {
        Element::Level(_) => Some(*id),
        e => m.level_of(e).and_then(|l| m.elements.id(l)),
    };
    let level = ids.iter().find_map(on).or_else(|| m.levels().first().map(|(id, _)| *id))?;
    let d = crate::render::plan(m, level, 2000, 2000);
    drawn(&d, ids).map(|place| (level, place))
}

/// The view `named` names, by its name (a sheet by its number too), its id or its GUID, as a command's `view` does.
pub fn view(m: &Model, named: &serde_json::Value) -> Result<Id, String> {
    crate::commands::view_param("show", m, &serde_json::json!({ "view": named }), true)
}

/// The rectangle elements `ids` take in the drawing `d`, south-west corner then north-east. None where it draws none of them.
pub fn drawn(d: &crate::render::Drawing, ids: &[Id]) -> Option<[P2; 2]> {
    let wanted: BTreeSet<Id> = ids.iter().copied().collect();
    let owned = d.prims.iter().zip(&d.owners).filter(|(_, o)| o.is_some_and(|o| wanted.contains(&o)));
    let mut points = owned.flat_map(|(p, _)| p.points()).map(|q| d.view.mm(q));
    let first = points.next()?;
    let (lo, hi) = points.fold((first, first), |(lo, hi), q| (P2(lo.0.min(q.0), lo.1.min(q.1)), P2(hi.0.max(q.0), hi.1.max(q.1))));
    Some([lo, hi])
}

/// The box round what the 3D view holds of elements `ids`, walls and floors with it, as `query_elements`' `bounds` has them; of what it
/// holds none of, [`around`].
pub fn solid(m: &Model, ids: &[Id]) -> Option<[crate::view3d::P3; 2]> {
    let boxes = crate::view3d::bounds_among(m, &ids.iter().copied().collect());
    let grown = |[lo, hi]: [crate::view3d::P3; 2], [a, b]: [crate::view3d::P3; 2]| {
        [std::array::from_fn(|i| f64::min(lo[i], a[i])), std::array::from_fn(|i| f64::max(hi[i], b[i]))]
    };
    let held = boxes.into_values().reduce(grown);
    held.or_else(|| around(m, ids))
}

/// The rectangle the box round elements `ids` takes in section or elevation `view`: along its line from its start, and up.
pub fn in_section(m: &Model, view: Id, ids: &[Id]) -> Option<[P2; 2]> {
    let (v, [lo, hi]) = (m.section_geometry(view)?, solid(m, ids)?);
    let u = (v.end - v.start).unit();
    let along = [(lo[0], lo[1]), (lo[0], hi[1]), (hi[0], lo[1]), (hi[0], hi[1])].map(|(x, y)| (P2(x, y) - v.start).dot(u));
    let (left, right) = along.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    Some([P2(left, lo[2]), P2(right, hi[2])])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::engine::Session;

    fn house() -> (Session, Vec<Id>) {
        let mut s = Session::new();
        let r = s.execute("wall", &json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true})).unwrap();
        let walls = r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        (s, walls)
    }

    #[test]
    fn an_element_is_found_by_its_id_its_guid_however_written_or_its_ifc_globalid() {
        let (s, walls) = house();
        let w = walls[1];
        let g = s.model.guid(w).to_string();
        let ifc = crate::ifc::compress(s.model.guid(w).as_u128());
        for word in [w.to_string(), g.clone(), g.to_uppercase(), format!("{{{g}}}"), g.replace('-', ""), ifc, format!("\"{w}\"")] {
            assert_eq!(one(&s.model, &word), Some(w), "{word}");
        }
        for word in ["", "x", "99", "100099", "00000000-0000-4000-8000-000000000000", "0123456789abcdefghijkl"] {
            assert_eq!(one(&s.model, word), None, "{word}");
        }
    }

    #[test]
    fn a_list_finds_each_element_once_in_order_and_says_what_named_none() {
        let (s, walls) = house();
        let g = s.model.guid(walls[2]).to_string();
        let text = format!("{}, {g};{}\n{}  nowhere 100099 {}", walls[3], walls[0], walls[3], walls[2]);
        assert_eq!(
            find(&s.model, &text),
            Found { ids: vec![walls[3], walls[2], walls[0]], library: Vec::new(), missing: vec!["nowhere".into(), "100099".into()] }
        );
        assert_eq!(find(&s.model, " \n,, ;"), Found::default());
        // A hostile list: long, and of many names, is cut short, never a hang or a panic.
        let long = "100000 ".repeat(MAX_LIST);
        assert_eq!(find(&s.model, &long).ids, [100_000]);
        let many = (0..2 * MAX_NAMES).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
        assert_eq!(find(&s.model, &many).missing.len(), MAX_NAMES);
        assert!(find(&s.model, &"é".repeat(MAX_LIST)).ids.is_empty(), "cut on a character's edge");
    }

    #[test]
    fn an_element_is_named_by_its_id_guid_and_ifc_globalid() {
        let (s, walls) = house();
        let n = names(&s.model, walls[0]).unwrap();
        assert_eq!((n.id, n.guid, n.category.as_str(), n.name.as_str()), (walls[0], s.model.guid(walls[0]), "wall", "Generic - 200mm"));
        assert_eq!(n.ifc.len(), 22);
        assert_eq!(crate::ifc::expand(&n.ifc), Some(n.guid.as_u128()));
        assert_eq!(names(&s.model, 100_000).unwrap().name, "Level 1");
        assert_eq!(names(&s.model, 5), None);
    }

    #[test]
    fn elements_show_in_the_plan_of_their_level_where_they_are_drawn() {
        let (mut s, walls) = house();
        // The east wall, on Level 1: from its outer face to its inner one, south to north.
        let (level, [lo, hi]) = shown(&s.model, &[walls[1]]).unwrap();
        assert_eq!(level, 100_000);
        assert!((lo.0 - 7900.0).abs() < 50.0 && (hi.0 - 8100.0).abs() < 50.0 && lo.1 < 0.0 && hi.1 > 6000.0, "{lo:?} {hi:?}");
        let up = s.execute("wall", &json!({"points": [[0, 0], [3000, 0]], "level": "Level 2"})).unwrap()["ids"][0].as_u64().unwrap();
        assert_eq!(shown(&s.model, &[up, walls[0]]).unwrap().0, 100_001, "the first's level");
        assert_eq!(shown(&s.model, &[100_001]).map(|(l, _)| l), None, "a level draws nothing in its own plan");
        let sheet = s.execute("sheet", &json!({})).unwrap()["id"].as_u64().unwrap();
        assert_eq!(shown(&s.model, &[sheet]), None);
    }

    #[test]
    fn the_commands_find_and_name_elements_and_change_nothing() {
        let (mut s, walls) = house();
        let (steps, before) = (s.history().len(), s.model.clone());
        let g = s.model.guid(walls[0]).to_string();
        let r = s.execute("select_by_id", &json!({"text": format!("{g} {} nope", walls[1])})).unwrap();
        assert_eq!(
            (r["ids"].clone(), r["missing"].clone(), r["plan"].clone()),
            (json!([walls[0], walls[1]]), json!(["nope"]), json!(100_000))
        );
        assert!(r["extent"][0][0].as_f64().unwrap() < 0.0 && r["extent"][1][0].as_f64().unwrap() > 8000.0, "{r}");
        let r = s.execute("select_by_id", &json!({"text": [walls[2], g]})).unwrap();
        assert_eq!(r["ids"], json!([walls[2], walls[0]]), "a list of them too");
        let r = s.execute("ids_of", &json!({"ids": [walls[0], 100_000]})).unwrap();
        assert_eq!(r["elements"][0]["guid"], json!(g));
        assert_eq!(r["elements"][1]["category"], "level");
        assert_eq!(r["elements"][0]["ifc"].as_str().map(str::len), Some(22));
        for bad in [json!({}), json!({"text": 5}), json!(null)] {
            assert!(s.execute("select_by_id", &bad).is_err(), "{bad}");
        }
        assert!(s.execute("ids_of", &json!({"ids": [5]})).is_err());
        assert_eq!((s.history().len(), &s.model), (steps, &before), "reading changes nothing and is no undo step");
    }
}
