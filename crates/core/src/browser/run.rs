//! The browser organization's commands: `browser_organization`, `browser_scheme`, `browser_folder` and `browser_move`.

use serde_json::{Value, json};

use super::{DEFAULT_3D, Field, Folder, GroupBy, Item, MAX_NAME, Mode, Organization, Scheme, Tree, rows, to_folders};
use crate::commands::{bad, flag, name_param, only};
use crate::engine::Session;
use crate::ids::Guid;
use crate::library::Kind as LibKind;
use crate::model::Model;

type R = Result<Value, String>;

/// The organization as a reply: the mode, each tree's scheme in force and folders, and the schemes.
pub(crate) fn state(m: &Model) -> Value {
    fn folder(f: &Folder) -> Value {
        json!({"id": f.id, "guid": f.guid, "name": f.name, "folders": f.folders.iter().map(folder).collect::<Vec<_>>(), "items": f.items})
    }
    let mut out = serde_json::Map::new();
    out.insert("mode".into(), json!(m.browser.mode));
    for tree in Tree::ALL {
        let b = m.browser.branch(tree);
        out.insert(tree.key().into(), json!({"scheme": b.scheme, "folders": b.folders.iter().map(folder).collect::<Vec<_>>()}));
    }
    let schemes: Vec<Value> = m
        .browser_schemes
        .iter()
        .map(|(name, s)| json!({"name": name, "id": m.library.id(&LibKind::BrowserScheme, name), "tree": s.tree, "by": s.by}))
        .collect();
    out.insert("schemes".into(), json!(schemes));
    Value::Object(out)
}

fn tree_param(c: &str, p: &Value) -> Result<Option<Tree>, String> {
    match p.get("tree") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(t)) => {
            Tree::parse(t).map(Some).ok_or_else(|| bad(c, format!("`tree` is views, sheets or schedules, not `{t}`")))
        }
        Some(v) => Err(bad(c, format!("`tree` is views, sheets or schedules, not {v}"))),
    }
}

pub(crate) fn browser_organization(s: &mut Session, p: &Value) -> R {
    let c = "browser_organization";
    only(c, p, &["mode", "views", "sheets", "schedules"])?;
    let mode = match p.get("mode") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            serde_json::from_value::<Mode>(v.clone())
                .map_err(|_| bad(c, format!("`mode` is `parameters` (grouped by schemes) or `folders` (by hand), not {v}")))?,
        ),
    };
    let mut schemes: Vec<(Tree, Option<String>)> = Vec::new();
    for tree in Tree::ALL {
        match p.get(tree.key()) {
            None => {}
            Some(Value::Null) => schemes.push((tree, None)),
            Some(Value::String(name)) => {
                let name = name.trim().to_string();
                match s.model.browser_schemes.get(&name) {
                    Some(sc) if sc.tree == tree => schemes.push((tree, Some(name))),
                    Some(sc) => return Err(bad(c, format!("scheme `{name}` organizes {}, not {}", sc.tree.key(), tree.key()))),
                    None => {
                        return Err(bad(c, format!("there's no scheme `{name}`; `browser_scheme` makes one, null is the default")));
                    }
                }
            }
            Some(v) => return Err(bad(c, format!("`{}` is a scheme's name, or null for the default, not {v}", tree.key()))),
        }
    }
    if mode.is_none() && schemes.is_empty() {
        return Ok(state(&s.model));
    }
    let now = s.model.browser.mode;
    let next = mode.unwrap_or(now);
    if next == Mode::Folders && !schemes.is_empty() {
        return Err(bad(c, "a scheme groups the browser by parameters; organized in folders it has none"));
    }
    let mut reset = false;
    match (now, next) {
        (Mode::Parameters, Mode::Folders) => {
            // The grouping in force becomes the folders.
            let made: Vec<(Tree, Vec<Folder>)> = Tree::ALL.into_iter().map(|t| (t, to_folders(&s.model, t))).collect();
            let m = s.model_mut();
            m.browser.mode = Mode::Folders;
            for (t, folders) in made {
                let b = m.browser.branch_mut(t);
                b.folders = folders;
                b.scheme = None;
            }
        }
        (Mode::Folders, Mode::Parameters) => {
            // The folders go, and each tree is grouped by its default again.
            let m = s.model_mut();
            m.browser = Organization::default();
            reset = true;
        }
        _ => {}
    }
    if !schemes.is_empty() {
        let m = s.model_mut();
        for (tree, scheme) in schemes {
            m.browser.branch_mut(tree).scheme = scheme;
        }
    }
    let mut out = state(&s.model);
    if reset && let Some(o) = out.as_object_mut() {
        o.insert("reset".into(), json!(true));
    }
    Ok(out)
}

/// A scheme's levels as given: each a field's name (`type`, `level`…, `{field: "Drawn By"}` a sheet's title block field), or
/// `{by, chars}`.
fn levels(c: &str, v: &Value) -> Result<Vec<GroupBy>, String> {
    let Value::Array(list) = v else { return Err(bad(c, format!("`by` is a list of fields to group by, outermost first, not {v}"))) };
    if list.len() > super::MAX_LEVELS {
        return Err(bad(c, format!("a scheme groups by up to {} fields, not {}", super::MAX_LEVELS, list.len())));
    }
    list.iter()
        .map(|g| match g {
            Value::Object(o) if o.contains_key("by") => serde_json::from_value::<GroupBy>(g.clone()),
            _ => serde_json::from_value::<Field>(g.clone()).map(|by| GroupBy { by, chars: 0 }),
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| bad(c, format!("`by`: {e}")))
}

pub(crate) fn browser_scheme(s: &mut Session, p: &Value) -> R {
    let c = "browser_scheme";
    only(c, p, &["name", "tree", "by", "rename", "delete"])?;
    let Some(name) = name_param(c, p, "name")? else {
        return Ok(json!({"schemes": state(&s.model)["schemes"]}));
    };
    let tree = tree_param(c, p)?;
    let by = p.get("by").filter(|v| !v.is_null()).map(|v| levels(c, v)).transpose()?;
    let m = s.model_mut();
    if flag(c, p, "delete")? {
        if m.browser_schemes.remove(&name).is_none() {
            return Err(bad(c, format!("there's no scheme `{name}`")));
        }
        // A tree it organized is grouped by its default again.
        for t in Tree::ALL {
            let b = m.browser.branch_mut(t);
            if b.scheme.as_deref() == Some(&name) {
                b.scheme = None;
            }
        }
        return Ok(json!({"deleted": name}));
    }
    let mut scheme = match (m.browser_schemes.get(&name).cloned(), tree) {
        (Some(was), Some(t)) if was.tree != t => {
            return Err(bad(c, format!("scheme `{name}` organizes {}; its tree doesn't change", was.tree.key())));
        }
        (Some(was), _) => was,
        (None, Some(tree)) => Scheme { tree, by: Vec::new() },
        (None, None) => return Err(bad(c, format!("there's no scheme `{name}`; a new one needs `tree`: views, sheets or schedules"))),
    };
    if let Some(by) = by {
        scheme.by = by;
    }
    let name = match name_param(c, p, "rename")? {
        Some(to) if to != name => {
            if m.browser_schemes.contains_key(&to) {
                return Err(bad(c, format!("there's already a scheme `{to}`")));
            }
            if m.browser_schemes.remove(&name).is_some() {
                crate::commands::rename_entry(m, &LibKind::BrowserScheme, &name, &to);
            }
            to
        }
        _ => name,
    };
    scheme.check(&name).map_err(|e| bad(c, e))?;
    if !m.browser_schemes.contains_key(&name) && m.browser_schemes.len() >= super::MAX_SCHEMES {
        return Err(bad(c, format!("the project holds up to {} schemes", super::MAX_SCHEMES)));
    }
    m.browser_schemes.insert(name.clone(), scheme.clone());
    Ok(json!({"name": name, "tree": scheme.tree, "by": scheme.by}))
}

/// The folder `v` names: its id, its GUID, or its path in `tree` (`Plans/Level 1`).
fn folder_param(c: &str, m: &Model, v: &Value, tree: Option<Tree>) -> Result<(Tree, Vec<usize>), String> {
    if let Value::String(path) = v
        && serde_json::from_value::<Guid>(v.clone()).is_err()
    {
        let Some(tree) = tree else {
            return Err(bad(c, format!("folder `{path}` is a path: say its `tree`, or give the folder's id or GUID")));
        };
        let names: Vec<&str> = path.split('/').map(str::trim).filter(|n| !n.is_empty()).collect();
        return m
            .browser
            .find_path(tree, &names)
            .map(|at| (tree, at))
            .ok_or_else(|| bad(c, format!("the {} have no folder `{path}`", tree.key())));
    }
    let g = serde_json::from_value::<Guid>(v.clone())
        .ok()
        .filter(|g| !g.is_nil())
        .ok_or_else(|| bad(c, format!("a folder is its id, its GUID or its path, not {v}")))?;
    let (t, at) = m.browser.find(g).ok_or_else(|| bad(c, format!("no folder {v}")))?;
    if let Some(tree) = tree
        && tree != t
    {
        return Err(bad(c, format!("folder {v} is one of the {}, not of the {}", t.key(), tree.key())));
    }
    Ok((t, at))
}

fn folders_only(c: &str, m: &Model) -> Result<(), String> {
    if m.browser.mode != Mode::Folders {
        return Err(bad(c, "the browser is organized by parameters: `browser_organization {mode: \"folders\"}` turns it to folders first"));
    }
    Ok(())
}

fn path_of(m: &Model, tree: Tree, at: &[usize]) -> String {
    (1..=at.len()).filter_map(|n| m.browser.at(tree, &at[..n]).map(|f| f.name.clone())).collect::<Vec<_>>().join("/")
}

/// `from` put into `into`, a folder of the same name kept as one: its rows and its folders join the other's.
fn merge(into: &mut Vec<Folder>, from: Folder) {
    match into.iter_mut().find(|f| f.name == from.name) {
        Some(f) => {
            for i in from.items {
                if !f.items.contains(&i) {
                    f.items.push(i);
                }
            }
            for k in from.folders {
                merge(&mut f.folders, k);
            }
        }
        None => into.push(from),
    }
}

pub(crate) fn browser_folder(s: &mut Session, p: &Value) -> R {
    let c = "browser_folder";
    only(c, p, &["tree", "folder", "name", "in", "rename", "delete"])?;
    let tree = tree_param(c, p)?;
    let folder = p.get("folder").filter(|v| !v.is_null());
    let name = name_param(c, p, "name")?;
    if folder.is_none() && name.is_none() {
        return Ok(state(&s.model));
    }
    folders_only(c, &s.model)?;
    let named = |n: &str| -> Result<(), String> {
        if n.contains('/') || n.chars().count() > MAX_NAME {
            return Err(bad(c, format!("a folder's name is up to {MAX_NAME} characters with no `/`, not `{n}`")));
        }
        Ok(())
    };
    match (folder, name) {
        (None, Some(name)) => {
            named(&name)?;
            let parent = match p.get("in").filter(|v| !v.is_null()) {
                Some(v) => Some(folder_param(c, &s.model, v, tree)?),
                None => None,
            };
            let (tree, at) = match (parent, tree) {
                (Some((t, at)), _) => (t, at),
                (None, Some(t)) => (t, Vec::new()),
                (None, None) => return Err(bad(c, "a new folder needs `tree` (views, sheets or schedules) or the folder it goes `in`")),
            };
            let m = s.model_mut();
            let list = m.browser.list_mut(tree, &at).ok_or_else(|| bad(c, "no such folder"))?;
            if list.iter().any(|f| f.name == name) {
                return Err(bad(c, format!("there's already a folder `{name}` there")));
            }
            list.push(Folder::new(&name));
            let mut path = path_of(&s.model, tree, &at);
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(&name);
            Ok(json!({"tree": tree, "folder": path}))
        }
        (Some(v), _) => {
            if p.get("in").is_some() {
                return Err(bad(c, "`in` is where a new folder goes; `browser_move` moves one"));
            }
            let (tree, at) = folder_param(c, &s.model, v, tree)?;
            let Some((last, parent)) = at.split_last() else { return Err(bad(c, "no such folder")) };
            if flag(c, p, "delete")? {
                let m = s.model_mut();
                let list = m.browser.list_mut(tree, parent).ok_or_else(|| bad(c, "no such folder"))?;
                if *last >= list.len() {
                    return Err(bad(c, "no such folder"));
                }
                let gone = list.remove(*last);
                let name = gone.name.clone();
                // What it held goes up to the folder it was in, or to the top of the tree.
                for k in gone.folders {
                    merge(list, k);
                }
                if let Some(up) = m.browser.at_mut(tree, parent) {
                    for i in gone.items {
                        if !up.items.contains(&i) {
                            up.items.push(i);
                        }
                    }
                }
                return Ok(json!({"deleted": name, "tree": tree}));
            }
            let Some(to) = name_param(c, p, "rename")? else {
                return Err(bad(c, "give the folder `rename` or `delete: true`"));
            };
            named(&to)?;
            let m = s.model_mut();
            let list = m.browser.list_mut(tree, parent).ok_or_else(|| bad(c, "no such folder"))?;
            if list.iter().enumerate().any(|(i, f)| i != *last && f.name == to) {
                return Err(bad(c, format!("there's already a folder `{to}` there")));
            }
            let f = list.get_mut(*last).ok_or_else(|| bad(c, "no such folder"))?;
            let was = std::mem::replace(&mut f.name, to.clone());
            Ok(json!({"tree": tree, "renamed": was, "name": to, "id": f.id}))
        }
        (None, None) => Ok(state(&s.model)),
    }
}

/// The row `v` names, in its tree: a view, a sheet or a schedule by id or GUID (a level's for its floor plan), `{ceiling: id}`
/// a ceiling plan, `{3D}`, a schedule every project has by its name or category, or a view by its name, a sheet by its number.
pub(crate) fn row_param(c: &str, m: &Model, v: &Value) -> Result<(Tree, Item), String> {
    let found = |want: Item| -> Option<(Tree, Item)> {
        Tree::ALL.into_iter().find_map(|t| rows(m, t).into_iter().find(|r| r.is(&want)).map(|r| (t, r.item)))
    };
    let element = |v: &Value| serde_json::from_value::<Guid>(v.clone()).ok().and_then(|g| m.elements.id(g));
    let missing = || bad(c, format!("{v} is no view, sheet or schedule the browser lists"));
    match v {
        Value::Object(o) if o.len() == 1 && o.contains_key("ceiling") => {
            let id = o.get("ceiling").and_then(element).ok_or_else(missing)?;
            found(Item::Ceiling(m.guid(id))).ok_or_else(missing)
        }
        Value::String(n) if serde_json::from_value::<Guid>(v.clone()).is_err() => {
            let n = n.trim();
            if n == DEFAULT_3D {
                return found(Item::Builtin(DEFAULT_3D.into())).ok_or_else(missing);
            }
            if let Some((cat, _)) = crate::schedule::builtin(Some(n), None).or_else(|| crate::schedule::builtin(None, Some(n))) {
                return found(Item::Builtin(cat.into())).ok_or_else(missing);
            }
            let id = m.view_named(n).or_else(|| m.sheet_numbered(n)).ok_or_else(missing)?;
            found(Item::View(m.guid(id))).ok_or_else(missing)
        }
        _ => {
            let id = element(v).ok_or_else(missing)?;
            found(Item::View(m.guid(id))).ok_or_else(missing)
        }
    }
}

pub(crate) fn browser_move(s: &mut Session, p: &Value) -> R {
    let c = "browser_move";
    only(c, p, &["tree", "views", "folders", "to"])?;
    folders_only(c, &s.model)?;
    let tree = tree_param(c, p)?;
    let list = |key: &str| -> Result<Vec<Value>, String> {
        match p.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(a)) if a.len() <= super::MAX_ITEMS => Ok(a.clone()),
            Some(v) => Err(bad(c, format!("`{key}` is a list, not {v}"))),
        }
    };
    let (views, folders) = (list("views")?, list("folders")?);
    if views.is_empty() && folders.is_empty() {
        return Err(bad(c, "give the `views` (rows) or `folders` to move"));
    }
    let to = match p.get("to") {
        None => return Err(bad(c, "`to` is the folder they go into: its id, GUID or path, or null for the top of the tree")),
        Some(Value::Null) => None,
        Some(v) => Some(folder_param(c, &s.model, v, tree)?),
    };
    let m = &s.model;
    let rows_of: Vec<(Tree, Item)> = views.iter().map(|v| row_param(c, m, v)).collect::<Result<_, _>>()?;
    let mut folders_at: Vec<(Tree, Vec<usize>)> =
        folders.iter().map(|v| folder_param(c, m, v, tree.or(to.as_ref().map(|t| t.0)))).collect::<Result<_, _>>()?;
    let target_tree = to.as_ref().map(|t| t.0).or(tree);
    for (t, item) in &rows_of {
        if target_tree.is_some_and(|tt| tt != *t) {
            return Err(bad(c, format!("{} is one of the {}; it goes into a folder of theirs", super::item_text(item), t.key())));
        }
    }
    for (t, at) in &folders_at {
        if target_tree.is_some_and(|tt| tt != *t) {
            return Err(bad(c, format!("folder `{}` is one of the {}; it goes into a folder of theirs", path_of(m, *t, at), t.key())));
        }
        if let Some((_, dest)) = &to
            && dest.starts_with(at)
        {
            return Err(bad(c, format!("folder `{}` can't go into itself or a folder in it", path_of(m, *t, at))));
        }
    }
    // The aliases of each row, so a folder holding one by another name lets it go.
    let aliases = |t: Tree, item: &Item| -> Vec<Item> {
        rows(m, t)
            .into_iter()
            .find(|r| r.item == *item)
            .map(|r| std::iter::once(r.item.clone()).chain(r.aliases).collect())
            .unwrap_or_default()
    };
    let names: Vec<(Tree, Vec<Item>)> = rows_of.iter().map(|(t, i)| (*t, aliases(*t, i))).collect();
    let to_guid = to.as_ref().and_then(|(t, at)| m.browser.at(*t, at)).map(|f| f.guid);
    let to_tree = to.as_ref().map(|t| t.0);
    let model = s.model_mut();
    // The folders moved: taken out deepest and last first, so the places of the others hold.
    folders_at.sort();
    folders_at.dedup();
    // A folder inside another moved goes with it.
    let all = folders_at.clone();
    folders_at.retain(|(t, at)| !(1..at.len()).any(|n| all.iter().any(|(lt, la)| lt == t && la[..] == at[..n])));
    let mut moved: Vec<(Tree, Folder)> = Vec::new();
    for (t, at) in folders_at.iter().rev() {
        let Some((last, parent)) = at.split_last() else { continue };
        if let Some(list) = model.browser.list_mut(*t, parent)
            && *last < list.len()
        {
            moved.push((*t, list.remove(*last)));
        }
    }
    for (t, items) in &names {
        model.browser.take_out(*t, items);
    }
    // Where they go, found again by GUID: taking folders out moved the places.
    let dest_path = match (to_guid, to_tree) {
        (Some(g), _) => match model.browser.find(g) {
            Some((_, at)) => Some(at),
            None => return Err(bad(c, "the folder they go into was among those moved")),
        },
        _ => None,
    };
    for (t, f) in moved.into_iter().rev() {
        let list = match &dest_path {
            Some(at) => model.browser.list_mut(t, at),
            None => model.browser.list_mut(t, &[]),
        };
        let Some(list) = list else { continue };
        if list.iter().any(|o| o.name == f.name) {
            return Err(bad(c, format!("there's already a folder `{}` there", f.name)));
        }
        list.push(f);
    }
    if let Some(at) = &dest_path
        && let Some(t) = to_tree
        && let Some(dest) = model.browser.at_mut(t, at)
    {
        for (_, item) in &rows_of {
            if !dest.items.contains(item) {
                dest.items.push(item.clone());
            }
        }
    }
    let target = match (&dest_path, to_tree) {
        (Some(at), Some(t)) => json!(path_of(&s.model, t, at)),
        _ => Value::Null,
    };
    Ok(json!({"moved": {"views": rows_of.len(), "folders": folders.len()}, "to": target}))
}
