//! Ready-made schedules: a door, window, room finish, finish quantities or room areas schedule whole, by `schedule {template}`. Each is a
//! row of [`ALL`]: its columns, how it is sorted, and the project parameters it reads, which are made where the project has
//! none. What it makes is a schedule like any other, changed after as one likes.
//!
//! A parameter it makes has one GUID in every project, as Type Mark's has (`type_mark.rs`), so two files that both made it
//! agree on it. One the project has under the name already is used as it is and never made another kind.

use bimcraft_i18n::{msg, ui_msg};
use serde_json::{Map, Value, json};

use crate::family::{Group, Under};
use crate::library::Kind as LibKind;
use crate::model::{Guid, Model, ParameterKind, ProjectParameter, Schedule, Scope};
use crate::schedule::{self, Field, Kind, Sort};
use crate::type_mark;

/// A parameter a ready-made schedule reads that no project has from the start: text of each element.
struct Wanted {
    name: &'static str,
    guid: Guid,
    group: Group,
}

const FIRE_RATING: Wanted =
    Wanted { name: msg!("Fire Rating"), guid: Guid::from_u128(0x4c1e_7a92_08db_4f35_9d60_e2b7_51c8_3fa4), group: Group::IdentityData };
const HARDWARE_SET: Wanted =
    Wanted { name: msg!("Hardware Set"), guid: Guid::from_u128(0x93b5_d60f_2e47_4a18_b7c3_0f8a_6d29_e15b), group: Group::IdentityData };
const FLOOR_FINISH: Wanted = Wanted {
    name: msg!("Floor Finish"),
    guid: Guid::from_u128(0x0ad8_4f63_b19c_4e72_85fd_71c6_3e0b_a294),
    group: Group::MaterialsAndFinishes,
};
const BASE_FINISH: Wanted = Wanted {
    name: msg!("Base Finish"),
    guid: Guid::from_u128(0xd72c_95e1_640a_4b8f_a3e9_18d4_fb57_0c36),
    group: Group::MaterialsAndFinishes,
};
const WALL_FINISH: Wanted = Wanted {
    name: msg!("Wall Finish"),
    guid: Guid::from_u128(0x5e81_0b3d_f7a6_4c29_92b4_c60d_18ea_7f53),
    group: Group::MaterialsAndFinishes,
};
const CEILING_FINISH: Wanted = Wanted {
    name: msg!("Ceiling Finish"),
    guid: Guid::from_u128(0xb846_2fd9_1c70_4d5e_8a1b_9e35_a7f2_64c8),
    group: Group::MaterialsAndFinishes,
};

/// A column: a field there is, one with a total, or one a parameter gives.
enum Col {
    Own(&'static str),
    Total(&'static str),
    /// A field, under another heading.
    Headed(&'static str, &'static str),
    Needs(&'static Wanted),
}

/// What a ready-made schedule is made of.
struct Recipe {
    columns: &'static [Col],
    /// By these, in turn.
    sort: &'static [&'static str],
    grouped: bool,
}

/// A schedule `template` makes.
pub struct Ready {
    /// What `template` calls it.
    pub key: &'static str,
    /// Its schedule's name, in English.
    pub name: &'static str,
    /// What it is for, in a line.
    pub says: &'static str,
    pub category: &'static str,
    /// None for those with a command of their own behind them: areas, bars, quantities and plants.
    recipe: Option<Recipe>,
}

impl Ready {
    /// Whether New Schedule offers it: those that take nothing but a click.
    pub fn offered(&self) -> bool {
        self.recipe.is_some()
    }
}

/// All of them, in the order they are offered.
pub static ALL: [Ready; 15] = [
    Ready {
        key: "door_schedule",
        name: "Door Schedule",
        says: ui_msg!("One row for each door, by its mark"),
        category: "door",
        recipe: Some(Recipe {
            columns: &[
                Col::Own("Mark"),
                Col::Own("Width"),
                Col::Own("Height"),
                Col::Own("Type"),
                Col::Own("Operation"),
                Col::Needs(&FIRE_RATING),
                Col::Needs(&HARDWARE_SET),
                Col::Own("Comments"),
            ],
            sort: &["Mark"],
            grouped: false,
        }),
    },
    Ready {
        key: "window_schedule",
        name: "Window Schedule",
        says: ui_msg!("One row for each window size, with how many there are"),
        category: "window",
        recipe: Some(Recipe {
            columns: &[
                Col::Own("Type Mark"),
                Col::Total("Count"),
                Col::Own("Width"),
                Col::Own("Height"),
                Col::Own("Head Height"),
                Col::Own("Operation"),
                Col::Own("Type"),
                Col::Own("Comments"),
            ],
            sort: &["Type Mark", "Type", "Width", "Height", "Head Height"],
            grouped: true,
        }),
    },
    Ready {
        key: "room_finish_schedule",
        name: msg!("Room Finish Schedule"),
        says: ui_msg!("One row for each room, by its number, with its finishes"),
        category: "room",
        recipe: Some(Recipe {
            columns: &[
                Col::Own("Number"),
                Col::Own("Name"),
                Col::Needs(&FLOOR_FINISH),
                Col::Needs(&BASE_FINISH),
                Col::Needs(&WALL_FINISH),
                Col::Needs(&CEILING_FINISH),
                Col::Own("Comments"),
            ],
            sort: &["Number"],
            grouped: false,
        }),
    },
    Ready {
        key: "room_finish_quantities",
        name: msg!("Room Finish Quantities"),
        says: ui_msg!("How much of each finish every room takes, less its doors and windows"),
        category: "room",
        recipe: Some(Recipe {
            columns: &[
                Col::Own("Number"),
                Col::Own("Name"),
                Col::Needs(&FLOOR_FINISH),
                Col::Total("Floor Finish Area"),
                Col::Needs(&BASE_FINISH),
                Col::Total("Base Length"),
                Col::Needs(&WALL_FINISH),
                Col::Total("Wall Finish Area"),
                Col::Needs(&CEILING_FINISH),
                Col::Total("Ceiling Finish Area"),
                Col::Headed("Unbounded Height", "Height"),
            ],
            sort: &["Number"],
            grouped: false,
        }),
    },
    Ready {
        key: "floor_finish_totals",
        name: msg!("Floor Finish Totals"),
        says: ui_msg!("Each floor finish once, with its area in the whole building"),
        category: "room",
        recipe: Some(Recipe {
            columns: &[Col::Needs(&FLOOR_FINISH), Col::Total("Count"), Col::Total("Floor Finish Area")],
            sort: &["Floor Finish"],
            grouped: true,
        }),
    },
    Ready {
        key: "base_finish_totals",
        name: msg!("Base Finish Totals"),
        says: ui_msg!("Each base finish once, with its length in the whole building"),
        category: "room",
        recipe: Some(Recipe {
            columns: &[Col::Needs(&BASE_FINISH), Col::Total("Count"), Col::Total("Base Length")],
            sort: &["Base Finish"],
            grouped: true,
        }),
    },
    Ready {
        key: "wall_finish_totals",
        name: msg!("Wall Finish Totals"),
        says: ui_msg!("Each wall finish once, with its area in the whole building"),
        category: "room",
        recipe: Some(Recipe {
            columns: &[Col::Needs(&WALL_FINISH), Col::Total("Count"), Col::Total("Wall Finish Area")],
            sort: &["Wall Finish"],
            grouped: true,
        }),
    },
    Ready {
        key: "ceiling_finish_totals",
        name: msg!("Ceiling Finish Totals"),
        says: ui_msg!("Each ceiling finish once, with its area in the whole building"),
        category: "room",
        recipe: Some(Recipe {
            columns: &[Col::Needs(&CEILING_FINISH), Col::Total("Count"), Col::Total("Ceiling Finish Area")],
            sort: &["Ceiling Finish"],
            grouped: true,
        }),
    },
    Ready {
        key: "room_areas",
        name: msg!("Room Areas"),
        says: ui_msg!("Each room's area inside its walls, added up. The building's square footage is more"),
        category: "room",
        recipe: Some(Recipe {
            columns: &[Col::Own("Level"), Col::Own("Number"), Col::Own("Name"), Col::Total("Area")],
            sort: &["Level", "Number"],
            grouped: false,
        }),
    },
    Ready {
        key: "stair_schedule",
        name: msg!("Stair Schedule"),
        says: ui_msg!("One row for each storey of each stair, with its width, risers and treads"),
        category: "stairstorey",
        recipe: Some(Recipe {
            columns: &[
                Col::Own("Stair"),
                Col::Own("Level"),
                Col::Own("Top Level"),
                Col::Own("Width"),
                Col::Own("Height"),
                Col::Own("Risers"),
                Col::Own("Riser Height"),
                Col::Own("Treads"),
                Col::Own("Tread"),
                Col::Own("Type"),
            ],
            // Its rows come by the stairs' numbers, and up each stair, as they are.
            sort: &[],
            grouped: false,
        }),
    },
    Ready {
        key: "area_summary",
        name: "Area Summary",
        says: ui_msg!("The areas of an area set by name, with a total for each group"),
        category: "area",
        recipe: None,
    },
    Ready {
        key: "plant_list",
        name: "Plant List",
        says: ui_msg!("The plants by botanical name, with how many there are of each"),
        category: "planting",
        recipe: None,
    },
    Ready {
        key: "materials_summary",
        name: "Materials Summary",
        says: ui_msg!("Concrete, formwork and reinforcement, by level and category"),
        category: schedule::MULTI,
        recipe: None,
    },
    Ready {
        key: "steel_list",
        name: "Steel List",
        says: ui_msg!("The reinforcing bars by host and mark, with their lengths and weights"),
        category: "rebar",
        recipe: None,
    },
    Ready {
        key: "steel_summary",
        name: "Steel Summary",
        says: ui_msg!("The reinforcing bars by level, grade and diameter"),
        category: "rebar",
        recipe: None,
    },
];

/// Some of [`ALL`] that New Schedule offers as one entry and makes together, each still a schedule and a `template` of its own.
pub struct Set {
    /// What the entry is called, in English.
    pub name: &'static str,
    /// What they are for, in a line.
    pub says: &'static str,
    keys: &'static [&'static str],
}

impl Set {
    /// The schedules of it, in order.
    pub fn each(&self) -> impl Iterator<Item = &'static Ready> {
        self.keys.iter().filter_map(|key| of(key))
    }

    /// Whether `ready` is the first of them: where in the list the entry stands.
    pub fn starts_at(&self, ready: &Ready) -> bool {
        self.keys.first() == Some(&ready.key)
    }
}

static SETS: [Set; 1] = [Set {
    name: ui_msg!("Finish Totals"),
    says: ui_msg!("Each finish once, with how much of it the whole building takes"),
    keys: &["floor_finish_totals", "base_finish_totals", "wall_finish_totals", "ceiling_finish_totals"],
}];

/// The set `ready` is offered in; none where it is an entry of its own.
pub fn set_of(ready: &Ready) -> Option<&'static Set> {
    SETS.iter().find(|s| s.keys.contains(&ready.key))
}

/// The one `template` calls `key`, where it is made here.
pub fn of(key: &str) -> Option<&'static Ready> {
    ALL.iter().find(|r| r.key == key && r.recipe.is_some())
}

/// What making `ready` in a project would do, worked out before anything is changed: what a window shows of it, and what
/// `schedule` then does.
pub struct Plan {
    /// Its name: the project's own Door Schedule while that is as every project has it, else one not taken.
    pub name: String,
    /// Whether that is one the project has, to be filled.
    pub fills: bool,
    pub fields: Vec<Field>,
    pub sort: Vec<Sort>,
    pub grouped: bool,
    /// The parameters it adds, by name.
    pub adds: Vec<String>,
    /// The parameters there are that come to be for its category too.
    pub widens: Vec<String>,
    /// The columns it had to leave out, by the recipe's names, and why.
    pub left: Vec<(&'static str, String)>,
    /// What to look at first.
    pub first: Vec<String>,
    /// The recipe's name of each of `fields`.
    columns: Vec<&'static str>,
}

impl Plan {
    /// What it had to leave out and why, and what to look at first.
    pub fn notes(&self) -> Vec<String> {
        self.left.iter().map(|(_, why)| why).chain(&self.first).cloned().collect()
    }
}

/// Where a wanted parameter comes from.
enum Source {
    /// A field its category has, by this name.
    There(String),
    /// A parameter of other categories, by this name, which can be this one's too.
    Widen(String),
    Make(String),
    /// None: a parameter in the way, and why.
    Not(String),
}

fn source(m: &Model, cat: &str, w: &Wanted, has: &dyn Fn(&str) -> bool) -> Source {
    let ours = m.library.by_guid(w.guid).filter(|(_, e)| e.kind == LibKind::Parameter).map(|(_, e)| e.name.clone());
    let word = m.language.word(w.name).to_string();
    let names: Vec<String> = match ours {
        Some(n) => vec![n],
        None => vec![word.clone(), w.name.to_string()],
    };
    if let Some(n) = names.iter().find(|n| has(n)) {
        return Source::There(n.clone());
    }
    match names.iter().find_map(|n| m.parameters.get(n).map(|p| (n, p))) {
        Some((n, p)) if p.scope == Scope::Instance && p.kind == ParameterKind::Text => Source::Widen(n.clone()),
        Some((n, _)) => Source::Not(in_the_way(m, cat, n)),
        None => Source::Make(word),
    }
}

/// Why there's no column `name`, and what to do for one.
fn in_the_way(m: &Model, cat: &str, name: &str) -> String {
    let Some(p) = m.parameters.get(name) else { return format!("{name} is left out: {cat}s have none") };
    let kind = if p.scope == Scope::Type { "type" } else { crate::parameters::kind_word(p.kind) };
    let of = match p.categories.as_slice() {
        [one] => format!("{one}s"),
        [one, two] => format!("{one}s and {two}s"),
        _ => "other elements".to_string(),
    };
    format!(
        "{name} is left out. The project's {name} is a {kind} parameter of {of}. To get the column, add {cat}s to it in Project Parameters."
    )
}

/// What making `ready` in `m` does.
pub fn plan(m: &Model, ready: &Ready) -> Plan {
    let there = schedule::fields(m, ready.category);
    let has = |name: &str| there.iter().any(|(n, _)| n == name);
    // What a door's family has of its own is that family's doors' alone: the others have the project's.
    let every = |name: &str| {
        schedule::own_field(ready.category, name)
            || m.parameters.get(name).is_some_and(|p| p.categories.iter().any(|c| c == ready.category))
    };
    let (name, fills) = free_name(m, ready);
    let mut plan = Plan {
        name,
        fills,
        fields: Vec::new(),
        sort: Vec::new(),
        grouped: false,
        adds: Vec::new(),
        widens: Vec::new(),
        left: Vec::new(),
        first: Vec::new(),
        columns: Vec::new(),
    };
    let Some(recipe) = &ready.recipe else { return plan };
    plan.grouped = recipe.grouped;
    for col in recipe.columns {
        let column = match col {
            Col::Own(name) | Col::Total(name) | Col::Headed(name, _) => name,
            Col::Needs(w) => w.name,
        };
        let (name, total) = match col {
            Col::Own(name) | Col::Total(name) | Col::Headed(name, _) => {
                // Type Mark and Comments, by what the project calls them.
                let name = type_mark::named(m, name).unwrap_or(name).to_string();
                if !has(&name) {
                    plan.left.push((column, in_the_way(m, ready.category, &name)));
                    continue;
                }
                // A parameter of the project's under the name may hold text, which has no total.
                let adds = there.iter().any(|(n, k)| *n == name && !matches!(k, Kind::Text | Kind::YesNo | Kind::Image));
                (name, matches!(col, Col::Total(_)) && adds)
            }
            Col::Needs(w) => match source(m, ready.category, w, &every) {
                Source::There(name) => (name, false),
                Source::Widen(name) => {
                    plan.widens.push(name.clone());
                    (name, false)
                }
                Source::Make(name) => {
                    plan.adds.push(name.clone());
                    (name, false)
                }
                Source::Not(why) => {
                    plan.left.push((column, why));
                    continue;
                }
            },
        };
        let heading = if let Col::Headed(_, heading) = col { Some(m.language.word(heading).to_string()) } else { None };
        plan.fields.push(Field { name, total, heading, ..Field::default() });
        plan.columns.push(column);
    }
    if !plan.adds.is_empty() && !m.dictionaries.is_empty() {
        let names: Vec<&str> = m.dictionaries.keys().map(String::as_str).collect();
        plan.first.push(format!("If the {} dictionary has {}, import from it first.", names.join(" or "), plan.adds.join(" or ")));
    }
    plan.sort = recipe
        .sort
        .iter()
        // By the recipe's name of the column: the project may call it otherwise, in its own language.
        .filter_map(|name| plan.columns.iter().position(|c| c == name).and_then(|i| plan.fields.get(i)))
        .map(|f| Sort { field: f.name.clone(), ..Sort::default() })
        .collect();
    plan
}

/// `fields`, a schedule's made of `ready`, with those of the `left` out columns there can be now, each in its recipe's place;
/// and the names of the ones added. None where there's nothing to add.
pub fn add_left(plan: &Plan, left: &[&str], fields: &[Field]) -> Option<(Vec<String>, Vec<Field>)> {
    let (mut fields, mut added) = (fields.to_vec(), Vec::new());
    let at = |fields: &[Field], name: &str| fields.iter().position(|f| f.name == name);
    for (i, (column, field)) in plan.columns.iter().zip(&plan.fields).enumerate() {
        if !left.contains(column) || at(&fields, &field.name).is_some() {
            continue;
        }
        // After the nearest column before it that is still there.
        let before = plan.fields.iter().take(i).rev().find_map(|f| at(&fields, &f.name));
        fields.insert(before.map_or(0, |b| b + 1), field.clone());
        added.push(field.name.clone());
    }
    (!added.is_empty()).then_some((added, fields))
}

/// Whether `sc` is as every project has it in its language: placed on a sheet or not, nothing of it has been changed.
pub fn untouched(m: &Model, sc: &Schedule) -> bool {
    let name = schedule::builtin(None, Some(&sc.of)).map(|(_, n)| m.language.word(n).to_string());
    name.is_some_and(|name| *sc == Schedule { name, of: sc.of.clone(), standard: sc.standard, ..Schedule::default() })
}

/// A name for a new one, its own or with a number after it where the project has a view of that name, and whether it is
/// no new one: a schedule every project has is filled while it is untouched.
fn free_name(m: &Model, ready: &Ready) -> (String, bool) {
    let base = m.language.word(ready.name).to_string();
    let standard = schedule::builtin(Some(ready.name), None);
    if let Some((cat, _)) = standard {
        let (_, sc) = schedule::standard(m, cat);
        if untouched(m, &sc) {
            return (sc.name, true);
        }
    }
    let taken = |n: &str| schedule::builtin(Some(n), None).is_some() || m.elements.keys().any(|id| m.view_name(id) == Some(n));
    let name = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}"))).find(|n| !taken(n)).unwrap_or(base);
    (name, false)
}

/// `p`, a call of `schedule` with template `ready`, as the call without one that makes it, its parameters made in `m`; and
/// what the reply says besides.
pub(crate) fn fill(m: &mut Model, ready: &Ready, p: &Value) -> Result<(Value, Map<String, Value>), String> {
    let mut plan = plan(m, ready);
    let mut q = p.as_object().cloned().unwrap_or_default();
    q.remove("template");
    // No columns at all is not a choice of them.
    let given = |key: &str| q.get(key).is_some_and(|v| !v.is_null() && !(key == "fields" && v.as_array().is_some_and(Vec::is_empty)));
    let mut says = Map::new();
    let name = q.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
    let fills = name.map_or(plan.fills, |n| schedule::builtin(Some(n), None).is_some() || schedule::named(m, n).is_some());
    says.insert(if fills { "filled" } else { "made" }.into(), json!(name.unwrap_or(&plan.name)));
    let own = given("fields");
    if own {
        // Of its columns only the given ones are there, and what those need.
        let named = |n: &String| {
            q.get("fields").and_then(Value::as_array).into_iter().flatten().any(|f| f.as_str().or_else(|| f["name"].as_str()) == Some(n))
        };
        // One that can't be is refused with its reason, unless a family's own is meant.
        let there = schedule::fields(m, ready.category);
        let is = |n: &str| there.iter().any(|(t, _)| t == n);
        if let Some((_, why)) = plan
            .left
            .iter()
            .find(|(column, _)| [column.to_string(), m.language.word(column).to_string()].iter().any(|n| named(n) && !is(n)))
        {
            return Err(why.clone());
        }
        plan.adds.retain(named);
        plan.widens.retain(named);
        (plan.left, plan.first) = Default::default();
    }
    for name in &plan.widens {
        if let Some(param) = m.parameters.get_mut(name) {
            param.categories.push(ready.category.to_string());
            param.categories.sort();
        }
    }
    for (name, w) in wanted(m, ready, &plan.adds) {
        let param = ProjectParameter {
            kind: ParameterKind::Text,
            categories: vec![ready.category.to_string()],
            group: Some(Under::Group(w.group)),
            ..ProjectParameter::default()
        };
        type_mark::make(m, name, w.guid, param)?;
    }
    if !plan.adds.is_empty() {
        says.insert("parameters_added".into(), json!(plan.adds));
    }
    if !plan.widens.is_empty() {
        says.insert("parameters_widened".into(), json!(plan.widens));
    }
    if !plan.notes().is_empty() {
        says.insert("notes".into(), json!(plan.notes()));
    }
    let sorts = !given("fields") || given("sort");
    let mut or = |key: &str, v: Value| {
        if q.get(key).is_none_or(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty)) {
            q.insert(key.into(), v);
        }
    };
    or("name", json!(plan.name));
    or("fields", serde_json::to_value(&plan.fields).map_err(|e| e.to_string())?);
    if sorts {
        or("sort", serde_json::to_value(&plan.sort).map_err(|e| e.to_string())?);
        or("grouped", json!(plan.grouped));
    }
    // One there is, given its columns, keeps how it works things out.
    if !(own && fills) {
        or("calculate", json!("shown"));
    }
    q.insert("category".into(), json!(ready.category));
    Ok((Value::Object(q), says))
}

/// Which of `ready`'s wanted parameters `adds` names.
fn wanted<'a>(m: &Model, ready: &Ready, adds: &'a [String]) -> Vec<(&'a str, &'static Wanted)> {
    let columns = ready.recipe.as_ref().map_or(&[][..], |r| r.columns);
    let of = |name: &str| {
        columns.iter().find_map(|c| match c {
            Col::Needs(w) if m.language.word(w.name) == name => Some(*w),
            _ => None,
        })
    };
    adds.iter().filter_map(|name| Some((name.as_str(), of(name)?))).collect()
}
