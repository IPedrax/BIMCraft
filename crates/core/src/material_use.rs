//! What elements are made of: the materials of a selection, which the Materials window marks (Archicad shows the building
//! materials of what is selected the same way) and `materials_used` lists. Off the one list of names ([`crate::names`]): what an
//! element names itself and what its type, and what that is made of, names in turn, so no holder of a material is missed. What
//! is made as a family is asked for its solids instead, as a family names its other types' materials too.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use crate::component_geometry::Components;
use crate::family::Piece;
use crate::ids::Id;
use crate::library::Kind;
use crate::model::{Element, Model};
use crate::priority;

/// One material of a selection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Used {
    /// The selected elements made of it.
    pub elements: BTreeSet<Id>,
    /// The layers it is, by their type: counted from 1, as Edit Type lists them.
    pub layers: BTreeSet<(String, usize)>,
}

/// The materials elements `ids` are made of, by name: a group's are its members'. A name the library hasn't got is left out.
pub fn of(m: &Model, ids: &[Id]) -> BTreeMap<String, Used> {
    let mut out: BTreeMap<String, Used> = BTreeMap::new();
    let mut entries = Entries { m: None, known: HashMap::new(), shapes: Components::new(m), openings: HashMap::new() };
    for &id in ids {
        let Some(e) = m.elements.get(id) else { continue };
        let members = crate::groups::members(m, id);
        let whole =
            if members.is_empty() { vec![(id, e)] } else { members.iter().filter_map(|x| Some((*x, m.elements.get(*x)?))).collect() };
        for (_, e) in whole {
            if let Element::Part(p) = e {
                if let Some(name) = m.part_material(p).filter(|n| m.materials.contains_key(n.as_ref())) {
                    let used = out.entry(name.to_string()).or_default();
                    used.elements.insert(id);
                    if p.material.is_none()
                        && let Ok(Some((k, layer))) = m.part_layer(p)
                        && layer.material == name
                        && let Some((_, of_type, _)) = m.elements.get(p.host).and_then(|host| crate::takeoff::layers_of(m, host))
                    {
                        used.layers.insert((of_type.to_string(), k + 1));
                    }
                }
                continue;
            }
            for name in made_of(m, e, &mut entries) {
                if m.materials.contains_key(&name) {
                    out.entry(name).or_default().elements.insert(id);
                }
            }
            let (_, of_type, layers) = crate::takeoff::layers_of(m, e).unwrap_or(("", "", std::borrow::Cow::Borrowed(&[])));
            for (k, l) in layers.iter().enumerate() {
                if let Some(used) = out.get_mut(&l.material) {
                    used.layers.insert((of_type.to_string(), k + 1));
                }
            }
        }
    }
    out
}

/// What the entries of the library are made of, each asked once: a type of a thousand walls is looked at for the first.
struct Entries<'a> {
    /// The model copied, as the walk over names may change what it is given; it copies only what it opens.
    m: Option<Model>,
    known: HashMap<(Kind, String), BTreeSet<String>>,
    /// The components' solids, a shape built once for all that have it.
    shapes: Components<'a>,
    /// What doors and windows build, by their family, their type and their own values.
    openings: HashMap<(Option<String>, String, String), BTreeSet<String>>,
}

impl Entries<'_> {
    /// The materials entry `name` of `kind` names, and those of what it is made of.
    fn of(&mut self, m: &Model, kind: &Kind, name: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut todo = vec![(kind.clone(), name.to_string())];
        let mut seen: BTreeSet<(Kind, String)> = todo.iter().cloned().collect();
        if let Some(known) = self.known.get(&(kind.clone(), name.to_string())) {
            return known.clone();
        }
        while let Some((k, n)) = todo.pop() {
            let copy = self.m.get_or_insert_with(|| m.clone());
            copy.entry_names_mut(&k, &n, &mut |k, n| match k {
                Kind::Material => drop(out.insert(n.clone())),
                Kind::Type(_) | Kind::Family if seen.insert((k.clone(), n.clone())) => todo.push((k.clone(), n.clone())),
                _ => {}
            });
        }
        self.known.insert((kind.clone(), name.to_string()), out.clone());
        out
    }
}

/// The materials element `e` is made of.
fn made_of(m: &Model, e: &Element, entries: &mut Entries) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut named: Vec<(Kind, String)> = Vec::new();
    e.clone().names_mut(&mut |_, k, n| match k {
        Kind::Material => drop(out.insert(n.clone())),
        Kind::Type(_) | Kind::Family => named.push((k.clone(), n.clone())),
        _ => {}
    });
    // What its family builds for its own type and sizes, where it builds anything.
    let of = |pieces: &[Piece]| pieces.iter().map(|p| p.material.clone()).filter(|n| !n.is_empty()).collect::<BTreeSet<String>>();
    let built = match e {
        Element::Component(c) => of(entries.shapes.local(c)),
        Element::Door(o) | Element::Window(o) => {
            let key = (o.family.clone(), o.type_name.clone(), serde_json::to_string(&o.params).unwrap_or_default());
            let build = || of(&m.opening_local(e).map(|(pieces, _)| pieces).unwrap_or_default());
            entries.openings.entry(key).or_insert_with(build).clone()
        }
        _ => BTreeSet::new(),
    };
    if !built.is_empty() {
        named.retain(|(k, _)| *k != Kind::Family);
        out.extend(built);
    }
    for (k, n) in named {
        out.extend(entries.of(m, &k, &n));
    }
    out
}

pub(crate) fn command(s: &mut crate::engine::Session, p: &Value) -> Result<Value, String> {
    let c = "materials_used";
    let ids = crate::commands::ids_param(c, &s.model, p)?;
    let m = &*s.model;
    let list: Vec<Value> = of(m, &ids)
        .into_iter()
        .map(|(name, used)| {
            let layers: Vec<Value> = used.layers.iter().map(|(t, k)| json!({"type": t, "layer": k})).collect();
            json!({"name": name, "priority": priority::of(m, &name), "elements": used.elements, "layers": layers})
        })
        .collect();
    Ok(json!({"materials": list}))
}
