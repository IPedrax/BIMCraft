//! The project's plant databases: plants a user brought in from a file, made, or copied from the shipped library to
//! change, and the plants of the library its types link, kept as they were when linked
//! ([planting](../../../../docs/areas/planting.md)). A plant is found by its GUID in the project's databases first, then
//! in the shipped library, so a project's own word on a plant wins and a project holds only the plants it uses.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::family::Category;
use crate::ids::Guid;
use crate::model::Model;
use crate::plants::{Entry, fold, library};

/// A database of the project's: its name and its plants.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlantDatabase {
    pub name: String,
    #[serde(default)]
    pub entries: Vec<Entry>,
}

/// The database the library's plants go in when a type links them: as they were then, whatever a later library says.
pub const USED: &str = "Used from library";
/// The most databases a project holds, and the most plants one holds.
pub const MAX_DATABASES: usize = 64;
pub const MAX_PLANTS: usize = 20_000;

impl Model {
    /// The plant `g`, and the project database that holds it (none: the shipped library).
    pub fn plant(&self, g: Guid) -> Option<(&Entry, Option<&str>)> {
        if g.is_nil() {
            return None;
        }
        self.plant_databases
            .iter()
            .find_map(|d| d.entries.iter().find(|e| e.guid == g).map(|e| (e, Some(d.name.as_str()))))
            .or_else(|| by_guid().get(&g).and_then(|i| library()?.entries.get(*i)).map(|e| (e, None)))
    }

    /// The database named `name`.
    pub fn plant_database(&self, name: &str) -> Option<&PlantDatabase> {
        self.plant_databases.iter().find(|d| d.name == name)
    }
}

/// The shipped library's plants by GUID: their places in it.
fn by_guid() -> &'static BTreeMap<Guid, usize> {
    static BY: OnceLock<BTreeMap<Guid, usize>> = OnceLock::new();
    BY.get_or_init(|| library().map(|l| l.entries.iter().enumerate().map(|(i, e)| (e.guid, i)).collect()).unwrap_or_default())
}

/// What a search reads of each plant of the shipped library: its names, folded.
fn names() -> &'static Vec<String> {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| library().map(|l| l.entries.iter().map(names_of).collect()).unwrap_or_default())
}

/// Every name of `e` (botanical, synonyms, common names in every language), folded, a line each.
fn names_of(e: &Entry) -> String {
    let all = std::iter::once(&e.botanical).chain(&e.synonyms).chain(e.common.values());
    all.map(|n| fold(n)).collect::<Vec<_>>().join("\n")
}

/// The GUID of the project's plant the library names `database: botanical`.
pub fn guid_named(m: &Model, name: &str) -> Option<Guid> {
    m.plant_databases.iter().find_map(|d| {
        let botanical = name.strip_prefix(d.name.as_str())?.strip_prefix(": ")?;
        d.entries.iter().find(|e| e.botanical == botanical).map(|e| e.guid).filter(|g| !g.is_nil())
    })
}

/// The plant `text` names: a GUID, or a botanical name (an accepted one, else a synonym, whatever its case) looked up in
/// the project's databases and then in the shipped library. Refused when no plant has the name, or more than one has.
pub fn named(m: &Model, text: &str) -> Result<Guid, String> {
    let text = text.trim();
    // A project's plant named by its GUID reaches a command as the library names it: `database: botanical name`.
    if let Some(g) = guid_named(m, text) {
        return Ok(g);
    }
    if let Some(g) = Guid::parse(text).filter(|g| g.pending().is_none()) {
        return m.plant(g).map(|_| g).ok_or_else(|| format!("no plant {g}: no database of the project holds it, nor the library"));
    }
    let project = m.plant_databases.iter().flat_map(|d| d.entries.iter());
    let shipped = library().map(|l| l.entries.as_slice()).unwrap_or_default();
    for layer in [project.collect::<Vec<_>>(), shipped.iter().collect()] {
        for by_synonym in [false, true] {
            let found: BTreeSet<Guid> = layer
                .iter()
                .filter(|e| match by_synonym {
                    false => e.botanical.eq_ignore_ascii_case(text),
                    true => e.synonyms.iter().any(|s| s.eq_ignore_ascii_case(text)),
                })
                .map(|e| e.guid)
                .collect();
            match found.len() {
                0 => {}
                1 => return found.into_iter().next().ok_or_else(|| "no plant".to_string()),
                n => {
                    let which: Vec<&str> = layer.iter().filter(|e| found.contains(&e.guid)).map(|e| e.botanical.as_str()).collect();
                    return Err(format!("`{text}` names {n} plants ({}): name one by its accepted name or its GUID", which.join(", ")));
                }
            }
        }
    }
    Err(format!("no plant named `{text}`: `plant_search` finds plants by any of their names"))
}

/// The planting types that link plant `g`, each as `family: type`.
pub fn linked_by(m: &Model, g: Guid) -> Vec<String> {
    m.families
        .iter()
        .flat_map(|(name, f)| f.plants.iter().filter(move |(_, t)| t.plant == Some(g)).map(move |(ty, _)| format!("{name}: {ty}")))
        .collect()
}

/// The library's plant `g` copied into [`USED`], unless a database of the project holds it already.
pub fn keep(m: &mut Model, g: Guid) {
    if m.plant_databases.iter().any(|d| d.entries.iter().any(|e| e.guid == g)) {
        return;
    }
    let Some(entry) = by_guid().get(&g).and_then(|i| library()?.entries.get(*i)).cloned() else { return };
    match m.plant_databases.iter_mut().find(|d| d.name == USED) {
        Some(d) => {
            d.entries.push(entry);
            d.entries.sort_by(|a, b| a.botanical.cmp(&b.botanical));
        }
        None => m.plant_databases.push(PlantDatabase { name: USED.into(), entries: vec![entry] }),
    }
}

/// An error saying what to fix, unless the project's plant databases and its types' plants are sound: each database
/// named once, each plant sound and in one database, each planting type's plant one a database or the library holds.
pub fn check(m: &Model) -> Result<(), String> {
    let linked = m.families.values().any(|f| !f.plants.is_empty());
    if m.plant_databases.is_empty() && !linked {
        return Ok(());
    }
    if m.plant_databases.len() > MAX_DATABASES {
        return Err(format!("the project has {} plant databases; it holds up to {MAX_DATABASES}", m.plant_databases.len()));
    }
    let mut names = BTreeSet::new();
    let mut plants: BTreeMap<Guid, &str> = BTreeMap::new();
    for d in &m.plant_databases {
        let named =
            !d.name.trim().is_empty() && d.name.chars().count() <= 120 && !d.name.chars().any(char::is_control) && !d.name.contains(": ");
        if !named || Guid::parse(&d.name).is_some() {
            return Err(format!("plant database `{}`: a name of 1 to 120 characters, with no `: ` in it, that is no id", d.name));
        }
        if !names.insert(d.name.as_str()) {
            return Err(format!("two plant databases are named `{}`: rename one", d.name));
        }
        if d.entries.len() > MAX_PLANTS {
            return Err(format!("plant database `{}` holds {} plants; one holds up to {MAX_PLANTS}", d.name, d.entries.len()));
        }
        let mut botanical = BTreeSet::new();
        for e in &d.entries {
            crate::plants::check_entry(e, None).map_err(|why| format!("plant database `{}`: {why}", d.name))?;
            if e.guid.is_nil() || e.guid.pending().is_some() {
                return Err(format!("plant database `{}`: plant `{}` has no GUID", d.name, e.botanical));
            }
            if e.botanical.contains(": ") {
                return Err(format!("plant database `{}`: plant `{}` has `: ` in its name", d.name, e.botanical));
            }
            if !botanical.insert(e.botanical.as_str()) {
                return Err(format!("plant database `{}` has plant `{}` twice", d.name, e.botanical));
            }
            if let Some(other) = plants.insert(e.guid, d.name.as_str()) {
                return Err(format!(
                    "plant `{}` is in database `{other}` and in `{}`: a plant is in one database of a project",
                    e.botanical, d.name
                ));
            }
        }
    }
    for (name, f) in &m.families {
        if f.plants.is_empty() {
            continue;
        }
        if f.category != Category::Planting {
            return Err(format!("family `{name}` is no planting family: only a planting family's types have plants"));
        }
        for (ty, of) in &f.plants {
            if !f.types.contains_key(ty) {
                return Err(format!("family `{name}` has a plant for type `{ty}`, which it hasn't"));
            }
            match of.plant {
                Some(g) if m.plant(g).is_none() => {
                    return Err(format!("Type `{name}: {ty}` links plant {g}, which no database holds: relink it or import its database"));
                }
                Some(_) if !of.own.is_empty() => {
                    return Err(format!(
                        "type `{name}: {ty}` is linked to a plant: its values are the plant's, and none of its own are kept"
                    ));
                }
                _ => of.own.check().map_err(|why| format!("type `{name}: {ty}`: {why}"))?,
            }
        }
    }
    Ok(())
}

/// What a search asks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// Words every one of which some name of the plant holds, whatever the case and the accents.
    pub text: String,
    /// A habit, or `tree` for any of the trees.
    pub habit: Option<String>,
    pub leaf: Option<String>,
    pub water_need: Option<String>,
    pub light: Option<String>,
    pub uses: Option<String>,
    /// A region it is native to.
    pub region: Option<String>,
    /// The cold it must bear, °C.
    pub min_temp_c: Option<f64>,
    /// The heights it may grow to, mm.
    pub height: Option<[f64; 2]>,
    /// Only this layer: a database's name, or `library`.
    pub source: Option<String>,
}

impl Query {
    fn takes(&self, e: &Entry, names: &str) -> bool {
        let has = |list: &Option<Vec<String>>, want: &Option<String>| {
            want.as_ref().is_none_or(|w| list.as_ref().is_some_and(|l| l.iter().any(|x| x == w)))
        };
        let is = |value: &Option<String>, want: &Option<String>| want.as_ref().is_none_or(|w| value.as_ref() == Some(w));
        self.habit.as_ref().is_none_or(|h| e.habit == *h || (h == "tree" && e.habit.starts_with("tree_")))
            && is(&e.leaf, &self.leaf)
            && is(&e.water_need, &self.water_need)
            && has(&e.light, &self.light)
            && has(&e.uses, &self.uses)
            && has(&e.native, &self.region)
            && self.min_temp_c.is_none_or(|t| e.min_temp_c.is_some_and(|bears| bears <= t))
            && self.height.is_none_or(|[lo, hi]| e.mature_height[1] >= lo && e.mature_height[0] <= hi)
            && fold(&self.text).split_whitespace().all(|word| names.contains(word))
    }
}

/// A plant a search found: the entry and the project database it is in (none: the shipped library).
pub type Found<'a> = (&'a Entry, Option<&'a str>);

/// The plants `q` takes, of the project's databases and then of the shipped library less those a database holds its
/// own word on: those whose name starts with the text first, then in order of their names.
pub fn search<'a>(m: &'a Model, q: &Query) -> Vec<Found<'a>> {
    let mut found: Vec<Found<'a>> = Vec::new();
    let mut own: BTreeSet<Guid> = BTreeSet::new();
    for d in &m.plant_databases {
        own.extend(d.entries.iter().map(|e| e.guid));
        if q.source.as_ref().is_none_or(|s| *s == d.name) {
            found.extend(d.entries.iter().filter(|e| q.takes(e, &names_of(e))).map(|e| (e, Some(d.name.as_str()))));
        }
    }
    if q.source.as_ref().is_none_or(|s| s == "library")
        && let Some(l) = library()
    {
        let names = names();
        found.extend(
            l.entries
                .iter()
                .zip(names)
                .filter(|(e, _)| q.source.is_some() || !own.contains(&e.guid))
                .filter(|(e, names)| q.takes(e, names))
                .map(|(e, _)| (e, None)),
        );
    }
    let text = fold(q.text.trim());
    if text.is_empty() {
        found.sort_by(|a, b| a.0.botanical.cmp(&b.0.botanical));
        return found;
    }
    // Whether a name starts with the text, worked out once for each.
    let mut ranked: Vec<(bool, Found<'a>)> = found
        .into_iter()
        .map(|f| (!(fold(&f.0.botanical).starts_with(&text) || f.0.common.values().any(|c| fold(c).starts_with(&text))), f))
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.0.botanical.cmp(&b.1.0.botanical)));
    ranked.into_iter().map(|(_, f)| f).collect()
}
