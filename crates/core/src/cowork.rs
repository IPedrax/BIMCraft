//! Co-Work (COWORK-PLAN.md): what live co-editing needs of the engine, with no network. The host's session holds the one true
//! model. A guest's command runs on it through [`run_for_guest`], and what each command changed reaches a guest's copy as a
//! [`Delta`], which [`apply`] takes in. A guest's window runs what only reads on its own copy and sends the rest ([`place`]).
//! Each person undoes their own edits (`Session::author`, the `undo` command). The sockets, the handshake and the people are
//! the desktop's.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::engine::{REPLACES, Session, find, touches_files};
use crate::ids::{Changed, Guid, LINKED};
use crate::model::{Element, Id, Model};

/// What a guest's edit is refused with while the host lets guests only look.
pub const LOOK: &str = "the host lets guests only look: the host lets them edit in the Co-Work dialog, with Guests may edit";

/// What changed from one model to the next, as a guest's copy takes it in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "lowercase")]
pub enum Delta {
    /// Only elements changed: each one as it is now, each id gone, and the id the next element will get.
    Elements { next_id: Id, put: Vec<Put>, gone: Vec<Id> },
    /// Elements and settings changed (a type, a material, a line style, the units): the elements as in `Elements`, and each of
    /// the model's settings that changed, whole, by its name in a file, as the model holds it in memory (library entries by
    /// name). The rest, a project's pictures, scans, PDFs and drawings among it, stays where it is. A linked model that changed
    /// comes as a file holds it, by its path, and one gone as null.
    Settings {
        next_id: Id,
        put: Vec<Put>,
        gone: Vec<Id>,
        settings: Map<String, Value>,
        #[serde(default)]
        links: BTreeMap<String, Option<String>>,
        /// The heavy settings ([`HEAVY`]: pictures, PDFs, scans, CAD drawings, families) by entry: each entry that changed, as
        /// its setting holds it, by the setting's name and the entry's; and the names of those gone. The rest stays where it is.
        #[serde(default, skip_serializing_if = "Map::is_empty")]
        entries: Map<String, Value>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        dropped: BTreeMap<String, Vec<String>>,
    },
    /// Another project, or another format of one: the whole model, as a file holds it, and the models its links read, by their
    /// paths, which a file never holds and a guest's disk hasn't.
    Whole { model: String, links: BTreeMap<String, String> },
}

/// The model's settings: every field of [`Model`] but the elements, what the engine works out, and what a file of #386 held
/// (`building_code`, `stair_rules`, `building_codes`, read into `codes`, never written). Each is compared, sent whole when it
/// changed, and taken in by its name. A field added to `Model` fails to build here until it is listed, as a setting or not.
macro_rules! settings {
    ([$($f:ident),* $(,)?], heavy [$($h:ident),* $(,)?], not [$($n:ident),* $(,)?]) => {
        /// The heavy settings, which travel by entry.
        pub const HEAVY: &[&str] = &[$(stringify!($h)),*];

        /// What changed between `before` and `after`: the settings that differ, each as `after` has it; the heavy ones' entries
        /// that differ, as `after` has them; and the names of the heavy ones' entries gone.
        fn changed_settings(before: &Model, after: &Model) -> Result<Changes, String> {
            let mut out = Changes::default();
            $(
                if before.$f != after.$f {
                    out.settings.insert(stringify!($f).into(), serde_json::to_value(&after.$f).map_err(|e| e.to_string())?);
                }
            )*
            $(
                if before.$h != after.$h {
                    let mut part = Map::new();
                    for (k, v) in after.$h.iter() {
                        if before.$h.get(k) != Some(v) {
                            part.insert(k.clone(), serde_json::to_value(v).map_err(|e| e.to_string())?);
                        }
                    }
                    let gone: Vec<String> = before.$h.keys().filter(|k| !after.$h.contains_key(*k)).cloned().collect();
                    if !part.is_empty() {
                        out.entries.insert(stringify!($h).into(), Value::Object(part));
                    }
                    if !gone.is_empty() {
                        out.dropped.insert(stringify!($h).into(), gone);
                    }
                }
            )*
            Ok(out)
        }

        /// Whether `name` is a setting's, sent whole.
        fn is_setting(name: &str) -> bool {
            matches!(name, $(stringify!($f))|*)
        }

        /// `from`'s settings named in `names` put in `m`, and the heavy ones' entries in `entries`, with those `dropped` gone.
        fn take_settings(m: &mut Model, from: Model, names: &Map<String, Value>, entries: &Map<String, Value>, dropped: &BTreeMap<String, Vec<String>>) {
            let Model { $($f,)* $($h,)* $($n: _,)* } = from;
            $(
                if names.contains_key(stringify!($f)) {
                    m.$f = $f;
                }
            )*
            $(
                for k in dropped.get(stringify!($h)).into_iter().flatten() {
                    m.$h.remove(k);
                }
                if entries.contains_key(stringify!($h)) {
                    for (k, v) in $h.iter() {
                        m.$h.insert(k.clone(), v.clone());
                    }
                }
            )*
        }
    };
}

/// What a command changed of the model's settings ([`changed_settings`]).
#[derive(Default)]
struct Changes {
    settings: Map<String, Value>,
    entries: Map<String, Value>,
    dropped: BTreeMap<String, Vec<String>>,
}

settings!(
    [
        format, name, uid, units, decimals, language, room_area, room_area_default, halftone, types, materials, parameters, dictionaries, parameter_map, classification, view_filters, view_templates, schedule_styles, schedule_style, phases, phase_filters,
        phase_overrides, option_sets, line_weights, standard, codes, object_styles, subcategories, line_patterns, line_styles, fill_patterns,
        region_types, area_sets, area_types, text_types, viewport_types, link_types, dimension_types, spot_coordinate_types, grid_types, detail_groups, model_groups, title_blocks,
        title_values, reinforcement, key_tables, print_sets, publish_sets, browser, browser_schemes, starting_view, spelling_words, plant_databases, voltages, distribution_systems, wire_types, georeference,
        spatial_guids, pinned, demand_factors, routing_settings, coordinates, library, signs, rounding, display, standards, adopt_dimension_types,
        spot_elevation_types, level_types, tag_types, tag_defaults, section_types, elevation_types, revisions, revision_numberings, revision_systems, revision_system, cloud_arc, revisions_by_sheet,
        material_priorities,
    ],
    heavy [images, pdfs, clouds, cads, families, schedule_snapshots],
    not [next_id, building_code, stair_rules, building_codes, elements, loaded, origins, derived, code_cache]
);

/// Whether what `s`'s last command changed from `before` is anyone else's for the moment: an element another person is editing
/// ([`Session::held`]), or the whole project while another has it ([`Session::project_held`]). The command is refused, naming who.
pub(crate) fn leased(s: &Session, before: &Model) -> Result<(), String> {
    if s.held.is_empty() && s.project_held.is_none() {
        return Ok(());
    }
    let mine = |who: &str| s.author.as_deref() == Some(who);
    if let Some((who, what)) = s.project_held.as_ref().filter(|(who, _)| !mine(who)) {
        return Err(format!("{who} has the project for a moment, changing {what}: edit again once {who} is done"));
    }
    let ids = match s.model.changed_since(before) {
        Changed::Ids(ids) => ids,
        Changed::All => s.model.diff(before).0,
    };
    for id in ids {
        let (now, was) = (s.model.elements.get(id), before.elements.get(id));
        if now == was && s.model.elements.guid(id) == before.elements.guid(id) {
            continue;
        }
        // A shared nested instance's element follows its host and its family, which are held on their own.
        if matches!(now.or(was), Some(Element::Nested(_))) {
            continue;
        }
        let Some(guid) = s.model.elements.guid(id).or_else(|| before.elements.guid(id)) else { continue };
        if let Some(who) = s.held.get(&guid).filter(|who| !mine(who)) {
            let what = now.or(was).map_or("element", |e| e.category());
            return Err(format!("{who} is editing {what} {id}: it is {who}'s for the moment, so edit it once {who} lets it go"));
        }
    }
    Ok(())
}

/// Where a guest's window runs a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// On its own copy: it only reads (an export writes the guest's own disk).
    Here,
    /// On the host's model: it changes it.
    Host,
    /// Not in a session, and why.
    Refused(String),
}

/// The commands that are no undo step of their own but change what the host's session does next, so a guest's go there: undo
/// and redo, Edit Group's (the group being edited is the session's, `Session::editing_group`), and `resolve_group`, whose
/// command makes the step.
pub const ON_HOST: [&str; 7] = ["undo", "redo", "edit_group", "add_to_group", "remove_from_group", "cancel_group", "resolve_group"];

/// Where a guest runs `command` with `params`: what changes the project goes to the host, what only reads runs on the copy, and
/// what would replace the project, or bring a file of the guest's into it, isn't done.
pub fn place(command: &str, params: &Value) -> Place {
    let Some(c) = find(command) else { return Place::Host };
    if REPLACES.contains(&c.id) {
        return Place::Refused(format!("`{}` would replace the project: leave the Co-Work session first", c.id));
    }
    let files = touches_files(c, params).is_some();
    if c.undoable && files {
        return Place::Refused(format!(
            "`{}` would bring a file on your machine into the project, which in a Co-Work session the host does",
            c.id
        ));
    }
    if (c.undoable || ON_HOST.contains(&c.id)) && !files { Place::Host } else { Place::Here }
}

/// The whole of `m`, for a guest that joins or has lost step.
pub fn whole(m: &Model) -> Result<Delta, String> {
    let links = m.loaded.iter().map(|(path, l)| Ok((path.clone(), l.to_json_with_derived()?))).collect::<Result<_, String>>()?;
    // With its shared nested instances' elements, by the host's ids: worked out on the guest's side, they would take ids of its
    // own, and the next delta wouldn't fit.
    Ok(Delta::Whole { model: m.to_json_with_derived()?, links })
}

/// An element as it is now, with the id and GUID it has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Put {
    pub id: Id,
    pub guid: Guid,
    pub element: Element,
}

/// What changed from `before` to `after`, for a copy that has `before`: the elements alone when nothing else changed, else the
/// whole model.
pub fn delta(before: &Model, after: &Model) -> Result<Delta, String> {
    let ids = match after.changed_since(before) {
        Changed::Ids(ids) => ids,
        // Another project, or another format, goes whole.
        Changed::All if before.uid != after.uid || before.format != after.format => return whole(after),
        // The settings changed, or the elements can't say what (they compare each then).
        Changed::All => after.diff(before).0,
    };
    let (put, gone) = changed_elements(before, after, ids);
    let Changes { settings, entries, dropped } = changed_settings(before, after)?;
    let mut links = BTreeMap::new();
    for (path, l) in &after.loaded {
        if before.loaded.get(path).is_none_or(|b| !Arc::ptr_eq(b, l) && b != l) {
            links.insert(path.clone(), Some(l.to_json_with_derived()?));
        }
    }
    links.extend(before.loaded.keys().filter(|p| !after.loaded.contains_key(*p)).map(|p| (p.clone(), None)));
    if settings.is_empty() && links.is_empty() && entries.is_empty() && dropped.is_empty() {
        return Ok(Delta::Elements { next_id: after.next_id, put, gone });
    }
    Ok(Delta::Settings { next_id: after.next_id, put, gone, settings, links, entries, dropped })
}

/// The elements `delta` brings to `before` that someone worked on: not the viewports it only moves along, for what they show to
/// stay still on the paper as the views change. Those are nobody's edit, to light for the others or to hold for a moment. One
/// moved with nothing else changed was moved by hand.
pub fn worked_on(before: &Model, delta: &Delta) -> Vec<Id> {
    let (put, more) = match delta {
        Delta::Elements { put, gone, .. } => (put, !gone.is_empty()),
        Delta::Settings { put, .. } => (put, true),
        Delta::Whole { .. } => return Vec::new(),
    };
    let along = |p: &&Put| before.elements.get(p.id).is_some_and(|was| crate::revisions::stands_elsewhere(was, &p.element));
    let by_hand = !more && put.iter().all(|p| along(&p));
    put.iter().filter(|p| by_hand || !along(p)).map(|p| p.id).collect()
}

/// Each element of `ids` as `after` has it, and each gone.
fn changed_elements(before: &Model, after: &Model, ids: std::collections::BTreeSet<Id>) -> (Vec<Put>, Vec<Id>) {
    let (mut put, mut gone) = (Vec::new(), Vec::new());
    for id in ids {
        match (after.elements.get(id), after.elements.guid(id)) {
            (Some(e), Some(guid)) => {
                // Touched but the same needn't travel.
                if before.elements.get(id) != Some(e) || before.elements.guid(id) != Some(guid) {
                    put.push(Put { id, guid, element: e.clone() });
                }
            }
            _ if before.elements.contains_key(id) => gone.push(id),
            _ => {}
        }
    }
    (put, gone)
}

/// `copy` with `delta` taken in, checked as a command's model is; an error, and `copy` as it was, when the delta doesn't fit it.
/// The host is as hostile as any file: what comes in is read strictly and must pass [`Model::check`].
pub fn apply(copy: &Model, delta: &Delta) -> Result<Model, String> {
    let (next_id, put, gone) = match delta {
        Delta::Whole { model, links } => {
            // Held to the memory this machine has free, as a file is (`memory.rs`); the wire held what came to it already.
            let read = |text: &str| {
                let budget = crate::memory::Budget::start(text.len() as u64, crate::memory::PROJECT)
                    .map_err(|e| format!("the host's project: {e}"))?
                    .unwrap_or_else(crate::memory::Budget::none);
                let (m, left_out) = Model::read_within(text, &budget).map_err(|e| match budget.check() {
                    Ok(()) => e,
                    Err(_) => format!("the host's project: {e}"),
                })?;
                match left_out.is_empty() {
                    true => Ok(m),
                    false => Err(format!("the host's model holds what this version doesn't know: {}", left_out.join(", "))),
                }
            };
            let mut m = read(model)?;
            for (path, text) in links {
                m.loaded.insert(path.clone(), Arc::new(read(text).map_err(|e| format!("the link {path}: {e}"))?));
            }
            m.check()?;
            return Ok(m);
        }
        Delta::Elements { next_id, put, gone } => (*next_id, put, gone),
        Delta::Settings { next_id, put, gone, settings, links, entries, dropped } => {
            let mut m = copy.clone();
            put_settings(&mut m, settings, links, entries, dropped)?;
            let mut m = put_elements(m, *next_id, put, gone)?;
            derived_again(&mut m, copy);
            // A library read holds its entries, not the index of the parts the model's settings and elements hold (a group's
            // members, a type's layers), which a setting's change moves without changing an entry: it is made again from them, as
            // a file's read makes it. The entries and the parts' ids are the host's, so none is given anew.
            m.sync_library();
            // What a setting changes reaches every element (a type's thickness, the units): all of it is checked.
            m.check()?;
            return Ok(m);
        }
    };
    let mut m = put_elements(copy.clone(), next_id, put, gone)?;
    derived_again(&mut m, copy);
    m.check_changed(copy)?;
    Ok(m)
}

/// The settings of a [`Delta::Settings`] put in `m`: read through the model's own reading of a file's fields, so each is read
/// as strictly, and only the settings named.
fn put_settings(
    m: &mut Model,
    settings: &Map<String, Value>,
    links: &BTreeMap<String, Option<String>>,
    entries: &Map<String, Value>,
    dropped: &BTreeMap<String, Vec<String>>,
) -> Result<(), String> {
    if let Some(k) = settings.keys().find(|k| !is_setting(k)) {
        return Err(format!("`{k}` isn't a setting of a model: ask for the whole model"));
    }
    if let Some(k) = entries.keys().chain(dropped.keys()).find(|k| !HEAVY.contains(&k.as_str())) {
        return Err(format!("`{k}` isn't a setting that goes by entry: ask for the whole model"));
    }
    if entries.values().any(|v| !v.is_object()) {
        return Err("a heavy setting's entries come as an object: ask for the whole model".into());
    }
    if settings.get("uid").is_some_and(|u| u.as_u64() != Some(m.uid)) || settings.contains_key("format") {
        return Err("another project, or another format of it, comes whole: ask for the whole model".into());
    }
    // What a model can't be read without, as the copy has it, and the settings over it.
    let mut patch = Map::new();
    patch.insert("name".into(), Value::from(m.name.clone()));
    patch.insert("uid".into(), Value::from(m.uid));
    patch.insert("next_id".into(), Value::from(m.next_id));
    patch.insert("elements".into(), Value::Object(Map::new()));
    if !settings.contains_key("types") {
        patch.insert("types".into(), serde_json::to_value(&m.types).map_err(|e| e.to_string())?);
    }
    patch.extend(settings.iter().map(|(k, v)| (k.clone(), v.clone())));
    // The heavy settings' entries that changed, read as their setting reads them: each one alone.
    patch.extend(entries.iter().map(|(k, v)| (k.clone(), v.clone())));
    let read = Model::deserialize(Value::Object(patch)).map_err(|e| format!("the host's settings don't read: {e}"))?;
    take_settings(m, read, settings, entries, dropped);
    for (path, text) in links {
        match text {
            Some(text) => {
                let budget = crate::memory::Budget::start(text.len() as u64, crate::memory::PROJECT)
                    .map_err(|e| format!("the link {path}: {e}"))?
                    .unwrap_or_else(crate::memory::Budget::none);
                let (l, left_out) = Model::read_within(text, &budget).map_err(|e| format!("the link {path}: {e}"))?;
                if !left_out.is_empty() {
                    return Err(format!("the link {path} holds what this version doesn't know: {}", left_out.join(", ")));
                }
                m.loaded.insert(path.clone(), Arc::new(l));
            }
            None => {
                m.loaded.remove(path);
            }
        }
    }
    Ok(())
}

/// What the host's shared nested instances' elements (`crate::nested_elements`) leave out when they travel, their plan marks,
/// worked out again on `m` for those the delta put: in place, by the ids the host gave them. None is made or taken away here;
/// the host's deltas do that.
fn derived_again(m: &mut Model, copy: &Model) {
    if let Some(c) = m.nested_changes_since(Some(copy)) {
        m.apply_nested(c.changed_only());
    }
}

/// `m` with the elements of a delta put in and taken out, and the next id it gives.
fn put_elements(mut m: Model, next_id: Id, put: &[Put], gone: &[Id]) -> Result<Model, String> {
    for &id in gone {
        m.elements.remove(id).ok_or_else(|| format!("element {id} is gone, but this copy never had it: ask for the whole model"))?;
    }
    for p in put {
        if p.id >= LINKED {
            return Err(format!("element {} has an id past where a project's ids end", p.id));
        }
        m.elements.insert_as(p.id, p.guid, p.element.clone())?;
    }
    if next_id > LINKED || m.elements.keys().next_back().is_some_and(|last| *last >= next_id) {
        return Err(format!("the next id, {next_id}, isn't past every element's and below {LINKED}: ask for the whole model"));
    }
    m.next_id = next_id;
    Ok(m)
}

/// Runs a guest's command on the host's session: as `guest`, whose steps say so and whose `undo` takes back only theirs, in the
/// phase and option the guest makes things in, and the phase they come down in (`made_in`), and only reading when the host lets guests only look (`edit`
/// false). A guest never replaces the project, and never reads or writes a file on the host's machine, however the command
/// asks (`Session::execute` refuses it while the guest's command runs, a plugin's too). The session is the host's again after.
pub fn run_for_guest(
    session: &mut Session,
    guest: &str,
    command: &str,
    params: &Value,
    made_in: crate::engine::MadeIn,
    edit: bool,
) -> Result<Value, String> {
    may(command, edit)?;
    as_guest(session, guest, made_in, edit, |s| s.execute(command, params))
}

/// [`run_for_guest`] of several commands as one undo step named `label`, the guest's, all or nothing.
pub fn batch_for_guest(
    session: &mut Session,
    guest: &str,
    label: &str,
    commands: &[(String, Value)],
    made_in: crate::engine::MadeIn,
    edit: bool,
) -> Result<Vec<Value>, String> {
    commands.iter().try_for_each(|(c, _)| may(c, edit))?;
    as_guest(session, guest, made_in, edit, |s| s.transaction(label, |s| commands.iter().map(|(c, p)| s.execute(c, p)).collect()))
}

/// The commands a guest brings a file of its own into the project with. The file goes to the host, which reads it once from a
/// temporary folder of its own and keeps nothing of it but what the command makes; a link would point at that folder, so linking
/// is the host's.
pub const IMPORTS: [&str; 5] = ["insert", "import_cad", "import_mesh", "point_cloud", "import_fill_patterns"];
/// How a guest's window writes the file it sends: base64, as [`import_for_guest`] reads it.
pub use crate::commands::base64;

/// The biggest file a guest sends to be imported, in bytes.
pub const MAX_IMPORT: usize = 32 << 20;

/// The file on the guest's machine that `command` with `params` imports, when it is a guest's import: one of [`IMPORTS`], one
/// file at `path`, no link and nothing saved.
pub fn guest_import(command: &str, params: &Value) -> Option<String> {
    find(command).filter(|c| IMPORTS.contains(&c.id))?;
    let link = params.get("link").is_some_and(|l| *l == Value::Bool(true));
    let save = params.get("save").is_some_and(|v| !v.is_null());
    if link || save {
        return None;
    }
    params["path"].as_str().map(str::to_string)
}

/// A guest's import, as the host runs it: the file's `bytes` (base64) written as `name` in a temporary folder of the host's, the
/// command run on it as the guest's step, and the folder removed.
#[allow(clippy::too_many_arguments)]
pub fn import_for_guest(
    session: &mut Session,
    guest: &str,
    command: &str,
    params: &Value,
    name: &str,
    bytes: &str,
    made_in: crate::engine::MadeIn,
    edit: bool,
) -> Result<Value, String> {
    let c = find(command)
        .filter(|_| guest_import(command, params).is_some())
        .ok_or_else(|| format!("`{command}` isn't a file a guest imports: the host links, saves and opens"))?;
    may(c.id, edit)?;
    let bytes = crate::texture::unbase64(bytes)
        .filter(|b| b.len() <= MAX_IMPORT)
        .ok_or_else(|| format!("the file didn't come whole, or is bigger than {} MB", MAX_IMPORT >> 20))?;
    // Only the file's own name, of plain characters: never a path into the host's disk.
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = base.chars().filter(|c| c.is_alphanumeric() || "._- ()".contains(*c)).take(100).collect();
    if name.trim_start_matches('.').is_empty() {
        return Err("the file has no name the host can keep it by".into());
    }
    // Give the temporary directory a content prefix. Importers still see the guest's sanitized file name.
    let key = crate::central::folder::content_name(&bytes, "tmp")?;
    let prefix = format!("bimcraft-cowork-{}-", &key[..12]);
    let dir = tempfile::Builder::new().prefix(&prefix).tempdir().map_err(|e| format!("the host couldn't keep the file: {e}"))?;
    let path = dir.path().join(&name);
    std::fs::write(&path, bytes).map_err(|e| format!("the host couldn't keep the file: {e}"))?;
    let mut params = params.clone();
    params["path"] = Value::String(path.to_string_lossy().into_owned());
    as_guest(session, guest, made_in, edit, |s| {
        // This one file, which the guest sent: the fence is back up after it.
        s.no_files = false;
        s.execute(c.id, &params)
    })
}

/// A guest's script (Manage > Run Script) as one undo step, `Script`, the guest's: run only once its dry run passes, which refuses
/// a line that would replace the project, undo, redo or touch a file before anything runs.
pub fn script_for_guest(
    session: &mut Session,
    guest: &str,
    text: &str,
    made_in: crate::engine::MadeIn,
    edit: bool,
) -> Result<Vec<Value>, String> {
    as_guest(session, guest, made_in, edit, |s| {
        s.script_dry_run(text)?;
        s.script_atomic(text)
    })
}

/// What a guest may not ask whatever its params: to replace the project, or to change it while the host lets guests only look.
fn may(command: &str, edit: bool) -> Result<(), String> {
    let found = find(command);
    if let Some(c) = found.filter(|c| REPLACES.contains(&c.id)) {
        return Err(format!("`{}` would replace the project the host has open: a guest leaves the session to open another", c.id));
    }
    if !edit && found.is_none_or(|c| c.undoable || ON_HOST.contains(&c.id)) {
        return Err(format!("`{command}` would change the project, and {LOOK}"));
    }
    Ok(())
}

/// `f` run on the session as `guest`, kept from files and, when `edit` is false, only reading; then the session as it was.
fn as_guest<T>(
    session: &mut Session,
    guest: &str,
    made_in: crate::engine::MadeIn,
    edit: bool,
    f: impl FnOnce(&mut Session) -> Result<T, String>,
) -> Result<T, String> {
    let author = session.author.replace(guest.to_string());
    let mine = session.made_in();
    session.make_in(made_in);
    let no_files = std::mem::replace(&mut session.no_files, true);
    let result = if edit { f(session) } else { session.reading(LOOK, f) };
    (session.author, session.no_files) = (author, no_files);
    session.make_in(mine);
    result
}

/// The most elements a person's selection is shown with.
pub const MAX_SELECTION: usize = 10_000;

/// What one person in a session shows the others: the view on their screen, where their pointer is on it, how their plan is
/// zoomed, their 3D camera, and what they have selected. A window sends its own when it changes and draws the others'.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presence {
    #[serde(default)]
    pub view: Option<On>,
    /// The pointer, in the drawing of the view it is over: a model point on a plan, a point of a section's drawing or of a sheet's
    /// paper, in mm.
    #[serde(default)]
    pub cursor: Option<crate::geom::P2>,
    /// A plan's middle and pixels per mm, which a window following this person copies.
    #[serde(default)]
    pub zoom: Option<(f64, f64, f64)>,
    #[serde(default)]
    pub camera: Option<Look>,
    #[serde(default)]
    pub selection: Vec<Guid>,
}

/// A view: its kind (`plan`, `ceiling`, `3d`, `section`, `sheet`, `schedule`) and the GUID of its level, section, sheet or
/// schedule (none for the default 3D view).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct On {
    pub kind: String,
    #[serde(default)]
    pub of: Option<Guid>,
}

/// A 3D view's camera as it travels: every field of [`crate::view3d::Camera`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    pub azimuth: f64,
    pub elevation: f64,
    pub scale: f64,
    pub target: crate::view3d::P3,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub lens: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oblique: Option<crate::model::Oblique>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oblique_angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oblique_scale: Option<f64>,
}

impl Look {
    pub fn of(c: &crate::view3d::Camera) -> Look {
        Look {
            azimuth: c.azimuth,
            elevation: c.elevation,
            scale: c.scale,
            target: c.target,
            width: c.width,
            height: c.height,
            lens: c.lens,
            oblique: c.oblique.map(|o| o.kind),
            oblique_angle: c.oblique.map(|o| o.angle),
            oblique_scale: c.oblique.map(|o| o.scale),
        }
    }

    pub fn camera(&self) -> crate::view3d::Camera {
        let Look { azimuth, elevation, scale, target, width, height, lens, oblique, oblique_angle, oblique_scale } = *self;
        let oblique = oblique.map(|kind| crate::view3d::ObliqueView::new(kind, oblique_angle, oblique_scale));
        crate::view3d::Camera { azimuth, elevation, scale, target, width, height, lens, oblique }
    }

    /// Where it looks from, to draw it in another's 3D view: the eye in perspective; in a parallel view, which has none, back
    /// from its target along its line by as much model as its picture is wide.
    pub fn eye(&self) -> crate::view3d::P3 {
        let c = self.camera();
        c.eye().unwrap_or_else(|| {
            let (back, ..) = c.axes();
            let far = f64::from(self.width) / self.scale;
            [0, 1, 2].map(|i| self.target[i] + back[i] * far)
        })
    }
}

impl Presence {
    /// Whether it can be drawn: every number finite and in the model's range, a camera a 3D view could have, a selection of
    /// GUIDs no longer than [`MAX_SELECTION`]. What comes from another window is checked so before it is kept.
    pub fn check(&self) -> Result<(), String> {
        let near = |v: f64| v.is_finite() && v.abs() <= crate::model::MAX_COORD;
        let scale = |s: f64| s.is_finite() && s > 0.0 && s <= 1e6;
        if let Some(v) = &self.view
            && (v.kind.is_empty() || v.kind.len() > 16 || !v.kind.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
        {
            return Err("a view's kind is a short word".into());
        }
        if self.cursor.is_some_and(|p| !(near(p.0) && near(p.1))) {
            return Err("the pointer is out of the model".into());
        }
        if self.zoom.is_some_and(|(x, y, s)| !(near(x) && near(y) && scale(s))) {
            return Err("a plan's zoom is no zoom".into());
        }
        if let Some(c) = &self.camera {
            let lens = c.lens.is_none_or(|l| (crate::view3d::MIN_LENS..=crate::view3d::MAX_LENS).contains(&l));
            let size = (1..=16_384).contains(&c.width) && (1..=16_384).contains(&c.height);
            let oblique = c
                .oblique_angle
                .is_none_or(|a| a.is_finite() && (crate::view3d::MIN_OBLIQUE_ANGLE..=crate::view3d::MAX_OBLIQUE_ANGLE).contains(&a))
                && c.oblique_scale
                    .is_none_or(|s| s.is_finite() && (crate::view3d::MIN_OBLIQUE_SCALE..=crate::view3d::MAX_OBLIQUE_SCALE).contains(&s));
            if !(c.azimuth.is_finite()
                && (-90.0..=90.0).contains(&c.elevation)
                && scale(c.scale)
                && c.target.iter().all(|v| near(*v))
                && lens
                && size
                && oblique)
            {
                return Err("a camera no 3D view could have".into());
            }
        }
        if self.selection.len() > MAX_SELECTION || self.selection.iter().any(|g| g.is_nil() || g.pending().is_some()) {
            return Err(format!("a selection is at most {MAX_SELECTION} elements' GUIDs"));
        }
        Ok(())
    }
}
