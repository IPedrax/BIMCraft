//! The commands of the project's revisions ([`crate::revisions`]): the list, its rows, their numberings and their clouds' arcs.
//! Each changes one row, so two people's edits of different rows both stand.

use super::*;
use crate::revisions::{CloudArc, Count, Numbering, PAPER, Revision, RevisionRef, Show, System};

/// `cloud` of a detail line: `paper`, or an arc length in mm.
pub(super) fn arc_param(c: &str, p: &Value) -> Result<Option<CloudArc>, String> {
    match p.get("cloud") {
        Some(Value::String(s)) if s == PAPER => Ok(Some(CloudArc::Paper)),
        Some(Value::String(s)) => Err(bad(c, format!("`cloud` is `{PAPER}` or an arc length in mm, not `{s}`"))),
        _ => Ok(num(c, p, "cloud")?.map(CloudArc::View)),
    }
}

/// The text a revision is named by under `key`: its id, its GUID or its number.
fn named_param(c: &str, p: &Value, key: &str) -> Result<Option<String>, String> {
    match p.get(key) {
        Some(Value::Number(n)) => Ok(Some(n.to_string())),
        _ => name_param(c, p, key),
    }
}

/// The revision `key` names, which is one of the list.
fn listed(c: &str, m: &Model, p: &Value, key: &str) -> Result<Guid, String> {
    let named = named_param(c, p, key)?.ok_or_else(|| bad(c, format!("`{key}` is required: a revision's id, GUID or number")))?;
    m.revision_named(&named).ok_or_else(|| bad(c, format!("there's no revision `{named}`; `revisions` lists them")))
}

/// The revision a new cloud is on: the one `p` names, or the last not issued, or one made for it.
pub(super) fn of_new_cloud(c: &str, s: &mut Session, p: &Value) -> Result<Option<RevisionRef>, String> {
    if p.get("revision").is_some_and(Value::is_null) {
        return Ok(None);
    }
    let Some(named) = named_param(c, p, "revision")? else {
        if let Some(g) = s.model.open_revision() {
            return Ok(Some(RevisionRef::Of(g)));
        }
        return Ok(Some(RevisionRef::Of(s.model_mut().start_revision())));
    };
    let Some(g) = s.model.revision_named(&named) else {
        // A replay can name a row that was deleted after the sketch was made.
        // Only a human-readable number may start a revision.
        return match RevisionRef::parse(&named) {
            RevisionRef::Of(_) => Err(bad(c, format!("there's no revision `{named}`; `revisions` lists them"))),
            number => Ok(Some(number)),
        };
    };
    if s.model.revision(g).is_some_and(|(_, r)| r.issued) {
        return Err(bad(c, format!("revision `{named}` is issued, so it takes no more clouds: clear its `issued`, or name another")));
    }
    Ok(Some(RevisionRef::Of(g)))
}

/// Why revision `g` is on sheet `sheet`, as an answer says it.
fn by(m: &Model, g: Guid, sheet: Guid) -> Vec<&'static str> {
    let why = m.why_on_sheet(g, sheet);
    [("cloud", why.cloud), ("added", why.ticked), ("issued", why.issued)].into_iter().filter(|(_, on)| *on).map(|(n, _)| n).collect()
}

/// The row of revision `g`, as `revisions` lists it.
fn row(m: &Model, g: Guid, numbers: &[String]) -> Value {
    let Some((i, r)) = m.revision(g) else { return Value::Null };
    let sequence = m.revision_sequence(i);
    let clouds = m.revision_targets(g, None).len();
    let on = |s: Guid| Some(json!({"id": m.elements.id(s)?, "number": m.sheet(s)?.number, "by": by(m, g, s)}));
    let mut sheets: Vec<Value> = m.sheets_of_revision(g).into_iter().filter_map(on).collect();
    sheets.sort_by(|a, b| a["number"].as_str().cmp(&b["number"].as_str()));
    let show = Show::ALL.iter().find(|(_, s)| *s == r.show).map_or("", |(n, _)| n);
    json!({
        "sequence": sequence, "id": r.id, "guid": r.guid, "system": r.system, "number": numbers.get(i), "typed": r.number.is_some(),
        "numbering": r.numbering, "date": r.date, "description": r.description, "issued": r.issued, "issued_to": r.issued_to,
        "issued_by": r.issued_by, "show": show, "clouds": clouds, "sheets": sheets,
    })
}

/// The sheet `v` names: its id, GUID or number.
pub(super) fn sheet_named(c: &str, m: &Model, v: &Value) -> Result<Guid, String> {
    let id = match v {
        Value::Number(n) => n.as_u64().filter(|id| m.sheet(*id).is_some()),
        Value::String(t) => match Guid::parse(t).filter(|g| g.pending().is_none()) {
            Some(g) => m.elements.id(g).filter(|id| m.sheet(*id).is_some()),
            None => m.sheet_numbered(t),
        },
        _ => None,
    };
    id.map(|id| m.guid(id)).ok_or_else(|| bad(c, format!("there's no sheet {v}")))
}

fn sheets_param(c: &str, m: &Model, p: &Value, key: &str) -> Result<Vec<Guid>, String> {
    match p.get(key) {
        v if absent(v) => Ok(Vec::new()),
        Some(Value::Array(a)) => a.iter().map(|v| sheet_named(c, m, v)).collect(),
        _ => Err(bad(c, format!("`{key}` is a list of sheets, by id or number"))),
    }
}

pub(super) fn revisions(s: &mut Session, p: &Value) -> R {
    let c = "revisions";
    only(c, p, &["sheet", "system"])?;
    let m = &s.model;
    let system = system_param(c, m, p, "system")?;
    if system.is_some() && !absent(p.get("sheet")) {
        return Err(bad(c, "`sheet` lists its revisions of the current system: give it or `system`, not both"));
    }
    let of = system.as_ref().unwrap_or(&m.revision_system);
    let all: Vec<Guid> = m.revisions.iter().map(|r| r.guid).collect();
    let (shown, numbers): (Vec<Guid>, Vec<String>) = match p.get("sheet") {
        Some(v) if !v.is_null() => {
            let sheet = sheet_named(c, m, v)?;
            (m.revisions_on(sheet).into_iter().filter_map(|i| all.get(i).copied()).collect(), m.revision_numbers_on(sheet))
        }
        _ => (m.revisions_of(of).map(|(_, r)| r.guid).collect(), m.revision_numbers()),
    };
    let rows: Vec<Value> = shown.into_iter().map(|g| row(m, g, &numbers)).collect();
    Ok(json!({"revisions": rows, "system": of, "systems": m.revision_systems.keys().collect::<Vec<_>>(),
        "numberings": m.revision_numberings, "cloud_arc": m.cloud_arc, "by_sheet": m.revisions_by_sheet}))
}

/// The revision system `key` names, which is one of the project's.
fn system_param(c: &str, m: &Model, p: &Value, key: &str) -> Result<Option<String>, String> {
    let named = name_param(c, p, key)?;
    match &named {
        Some(n) if !m.revision_systems.contains_key(n) => {
            let there: Vec<&str> = m.revision_systems.keys().map(String::as_str).collect();
            Err(bad(c, format!("there's no revision system `{n}` (there are: {})", there.join(", "))))
        }
        _ => Ok(named),
    }
}

/// One of `all` named under `key`.
fn one_of<T: Copy>(c: &str, p: &Value, key: &str, all: &[(&'static str, T)]) -> Result<Option<T>, String> {
    let Some(n) = name_param(c, p, key)? else { return Ok(None) };
    all.iter().find(|(k, _)| *k == n).map(|(_, v)| Some(*v)).ok_or_else(|| {
        let names: Vec<&str> = all.iter().map(|(k, _)| *k).collect();
        bad(c, format!("`{key}` is {}, not `{n}`", names.join(", ")))
    })
}

pub(super) fn revision(s: &mut Session, p: &Value) -> R {
    let c = "revision";
    only(
        c,
        p,
        &[
            "id",
            "system",
            "number",
            "numbering",
            "date",
            "description",
            "issued",
            "issued_to",
            "issued_by",
            "show",
            "add_to",
            "remove_from",
        ],
    )?;
    let m = &s.model;
    let system = system_param(c, m, p, "system")?;
    let mut r: Revision = if absent(p.get("id")) {
        m.next_revision_of(system.as_ref().unwrap_or(&m.revision_system))
    } else {
        let g = listed(c, m, p, "id")?;
        m.revision(g).map(|(_, r)| r.clone()).unwrap_or_default()
    };
    r.system = system.unwrap_or(r.system);
    if p.get("number").is_some() {
        r.number = named_param(c, p, "number")?;
    }
    if p.get("numbering").is_some() {
        r.numbering = name_param(c, p, "numbering")?;
    }
    for (key, field) in
        [("date", &mut r.date), ("description", &mut r.description), ("issued_to", &mut r.issued_to), ("issued_by", &mut r.issued_by)]
    {
        if p.get(key).is_some() {
            *field = string(c, p, key)?.unwrap_or_default().trim().to_string();
        }
    }
    if let Some(show) = one_of(c, p, "show", &Show::ALL)? {
        r.show = show;
    }
    let (add, remove) = (sheets_param(c, m, p, "add_to")?, sheets_param(c, m, p, "remove_from")?);
    let issued = optional_flag(c, p, "issued")?.unwrap_or(r.issued);
    let now = issued && !r.issued;
    if r.issued && issued && !(add.is_empty() && remove.is_empty()) {
        return Err(bad(c, "it is issued, so its sheets stay as they are: clear its `issued` first"));
    }
    r.issued = issued;
    let g = r.guid;
    let m = s.model_mut();
    // Moved to another system it goes last in that one, after those issued, whose numbers stay as they are.
    let at = m.revisions.iter().position(|o| o.guid == g);
    if let Some(i) = at.filter(|i| m.revisions.get(*i).is_some_and(|o| o.system != r.system)) {
        m.revisions.remove(i);
        m.revisions.push(r);
    } else if let Some(o) = at.and_then(|i| m.revisions.get_mut(i)) {
        *o = r;
    } else {
        m.revisions.push(r);
    }
    add.iter().for_each(|sheet| m.tick_revision(g, *sheet, true));
    remove.iter().for_each(|sheet| m.tick_revision(g, *sheet, false));
    if now {
        let on = m.sheets_of_revision(g);
        if let Some(r) = m.revisions.iter_mut().find(|o| o.guid == g) {
            r.issued_sheets = on;
        }
    }
    // Its id is given now, for the row to say.
    m.sync_library();
    let numbers = m.revision_numbers();
    let mut out = row(m, g, &numbers);
    // Two of one number can't be told apart on a sheet. Typed, it is refused; counted into one typed before, it is said.
    if let Some((i, r)) = m.revision(g)
        && let Some(number) = numbers.get(i).filter(|n| !n.is_empty())
        && let Some((_, o)) = numbers.iter().zip(&m.revisions).find(|(n, o)| *n == number && o.guid != g && o.system == r.system)
    {
        if r.number.is_some() && p.get("number").is_some() {
            return Err(bad(c, format!("revision {} is `{number}` already: give this one another number, or null to count it", o.id)));
        }
        out["note"] = json!(format!("revision {} is `{number}` too: type another number for one of them", o.id));
    }
    Ok(out)
}

/// Shortcut for a particular host. The identity returned is the project cloud, never the host.
pub(super) fn element_revision(s: &mut Session, p: &Value) -> R {
    let c = "element_revision";
    only(c, p, &["id", "revision", "views", "show", "remove"])?;
    let m = &s.model;
    let host = element_id(c, m, &p["id"])?;
    if !m.can_revise_element(host) {
        return Err(bad(c, format!("choose a model element for the cloud, not {host}")));
    }
    let g = listed(c, m, p, "revision")?;
    let mut params = p.clone();
    if let Some((id, cloud)) = m.cloud_for_host(m.guid(host), g) {
        params["id"] = json!(id);
        if flag(c, p, "remove")? && cloud.hosts.len() > 1 {
            only(c, p, &["id", "revision", "remove"])?;
            params["remove"] = json!(false);
            params["hosts"] = json!(cloud.hosts.iter().filter_map(|g| m.elements.id(*g)).filter(|n| *n != host).collect::<Vec<_>>());
        }
    } else {
        if flag(c, p, "remove")? {
            return Err(bad(c, "the element has no cloud for this revision"));
        }
        if let Some(o) = params.as_object_mut() {
            o.remove("id");
        }
        params["hosts"] = json!([host]);
    }
    revision_cloud(s, &params)
}

/// Make or change a project cloud. A box and a live set of hosts are alternative definitions of one element.
pub(super) fn revision_cloud(s: &mut Session, p: &Value) -> R {
    let c = "revision_cloud";
    only(c, p, &["id", "revision", "hosts", "region", "detach", "views", "show", "mark", "comments", "remove"])?;
    let id = p.get("id").map(|v| element_id(c, &s.model, v)).transpose()?;
    let old = id
        .map(|id| s.model.project_cloud(id).cloned().ok_or_else(|| bad(c, format!("{id} is not a project revision cloud"))))
        .transpose()?;
    let mut mark = old.unwrap_or_default();
    if let Some((_, r)) = s.model.revision(mark.revision)
        && r.issued
    {
        return Err(bad(c, format!("revision {} is issued: clear its `issued` first", r.id)));
    }
    if flag(c, p, "remove")? {
        only(c, p, &["id", "remove", "revision"])?;
        let id = id.ok_or_else(|| bad(c, "give the cloud id to remove"))?;
        if p.get("revision").is_some() && listed(c, &s.model, p, "revision")? != mark.revision {
            return Err(bad(c, "this cloud belongs to another revision"));
        }
        delete_ids(s, &[id])?;
        return Ok(json!({"id":id,"removed":true}));
    }
    if p.get("revision").is_some() {
        mark.revision = listed(c, &s.model, p, "revision")?;
    } else if id.is_none() {
        mark.revision = match s.model.open_revision() {
            Some(g) => g,
            None => {
                let m = s.model_mut();
                let g = m.start_revision();
                m.sync_library();
                g
            }
        };
    }
    let m = &s.model;
    let Some((_, r)) = m.revision(mark.revision) else {
        return Err(bad(c, "unknown revision"));
    };
    if r.issued {
        return Err(bad(c, format!("revision {} is issued: clear its `issued` first", r.id)));
    }
    let revision = r.id;
    let detach = flag(c, p, "detach")?;
    if let Some(id) = id
        && (p.get("hosts").is_some() || p.get("region").is_some() || detach)
    {
        refuse_pinned(c, m, &[id], "change the bounds or links of")?;
    }
    match (p.get("hosts"), p.get("region"), detach) {
        (Some(Value::Array(ids)), None, false) if !ids.is_empty() && ids.len() <= graphics::MAX_ENTRIES => {
            mark.hosts = ids.iter().map(|v| element_id(c, m, v).map(|id| m.guid(id))).collect::<Result<_, _>>()?;
            mark.region = None;
        }
        (None, Some(_), false) => {
            mark.region = shaped(c, p, "region", "[[min_x,min_y,min_z],[max_x,max_y,max_z]]")?;
            mark.hosts.clear();
        }
        (None, None, true) if !mark.hosts.is_empty() => {
            mark.region =
                Some(id.and_then(|id| m.project_cloud_region(id)).ok_or_else(|| bad(c, "the linked elements have no 3D bounds"))?);
            mark.hosts.clear();
        }
        (None, None, false) if id.is_some() => {}
        _ => return Err(bad(c, "choose a region, a nonempty host list, or detach a linked cloud")),
    }
    if let Some(text) = string(c, p, "mark")? {
        mark.mark = text;
    }
    if let Some(text) = string(c, p, "comments")? {
        mark.comments = text;
    }
    if let Some(show) = one_of(c, p, "show", &Show::ALL)? {
        mark.show = show;
    }
    if let Some(views) = p.get("views") {
        mark.views = match views {
            Value::Null => None,
            Value::Array(values) if values.len() <= graphics::MAX_ENTRIES => {
                let mut selected = BTreeSet::new();
                for v in values {
                    let id = match v {
                        Value::String(name) if Guid::parse(name).is_none() => {
                            m.view_named(name).ok_or_else(|| bad(c, format!("no view named `{name}`")))?
                        }
                        _ => element_id(c, m, v)?,
                    };
                    let view = m.guid(id);
                    if !m.revision_view(view) {
                        return Err(bad(c, format!("{v} is not a model view")));
                    }
                    selected.insert(m.revision_view_key(view));
                }
                Some(selected)
            }
            _ => return Err(bad(c, format!("give up to {} model views or null for all", graphics::MAX_ENTRIES))),
        };
    }
    mark.check(m).map_err(|why| bad(c, why))?;
    let element = Element::RevisionCloud(mark);
    let id = match id {
        Some(id) => {
            s.model_mut().elements.insert(id, element);
            id
        }
        None => s.model_mut().insert(element),
    };
    Ok(json!({"id":id, "guid":s.model.guid(id), "revision":revision, "cloud":s.model.project_cloud(id)}))
}

pub(super) fn sheet_revisions(s: &mut Session, p: &Value) -> R {
    let c = "sheet_revisions";
    only(c, p, &["sheets", "add", "remove"])?;
    let m = &s.model;
    let sheets = sheets_param(c, m, p, "sheets")?;
    if sheets.is_empty() {
        return Err(bad(c, "give `sheets`, a list of sheets by id or number"));
    }
    let named = |key: &str| -> Result<Vec<Guid>, String> {
        match p.get(key) {
            v if absent(v) => Ok(Vec::new()),
            Some(Value::Array(a)) => a.iter().map(|v| listed(c, m, &json!({"id": v}), "id")).collect(),
            _ => Err(bad(c, format!("`{key}` is a list of revisions, by id, GUID or number"))),
        }
    };
    let (add, remove) = (named("add")?, named("remove")?);
    if let Some(g) = add.iter().chain(&remove).find(|g| m.revision(**g).is_some_and(|(_, r)| r.issued)) {
        let id = m.revision(*g).map_or(0, |(_, r)| r.id);
        return Err(bad(c, format!("revision {id} is issued, so its sheets stay as they are: clear its `issued` first")));
    }
    if add.iter().any(|g| remove.contains(g)) {
        return Err(bad(c, "`add` and `remove` name the same revision"));
    }
    let m = s.model_mut();
    for sheet in &sheets {
        add.iter().for_each(|g| m.tick_revision(*g, *sheet, true));
        remove.iter().for_each(|g| m.tick_revision(*g, *sheet, false));
    }
    let m = &s.model;
    let said = |sheet: &Guid| {
        let numbers = m.revision_numbers_on(*sheet);
        let of = |i: usize| m.revisions.get(i).map(|r| json!({"id": r.id, "number": numbers.get(i), "by": by(m, r.guid, *sheet)}));
        let on: Vec<Value> = m.revisions_on(*sheet).into_iter().filter_map(of).collect();
        Some(json!({"id": m.elements.id(*sheet)?, "number": m.sheet(*sheet)?.number, "revisions": on}))
    };
    Ok(json!({"sheets": sheets.iter().filter_map(said).collect::<Vec<_>>()}))
}

pub(super) fn revision_move(s: &mut Session, p: &Value) -> R {
    let c = "revision_move";
    only(c, p, &["id", "to"])?;
    let g = listed(c, &s.model, p, "id")?;
    // Its place among its own system's, and those places in the project's list.
    let system = s.model.revision(g).map(|(_, r)| r.system.clone()).unwrap_or_default();
    let places: Vec<usize> = s.model.revisions_of(&system).map(|(i, _)| i).collect();
    let len = places.len();
    let to = p
        .get("to")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (1..=len).contains(n))
        .ok_or_else(|| bad(c, format!("`to` is a place in the list, 1 to {len}")))?;
    let m = s.model_mut();
    if let (Some(from), Some(at)) = (m.revisions.iter().position(|r| r.guid == g), places.get(to - 1)) {
        let r = m.revisions.remove(from);
        m.revisions.insert(*at, r);
    }
    Ok(row(m, g, &m.revision_numbers()))
}

pub(super) fn revision_merge(s: &mut Session, p: &Value) -> R {
    let c = "revision_merge";
    only(c, p, &["id", "into"])?;
    let (from, into) = (listed(c, &s.model, p, "id")?, listed(c, &s.model, p, "into")?);
    if from == into {
        return Err(bad(c, "`id` and `into` are the same revision"));
    }
    let system = |g: Guid| s.model.revision(g).map(|(_, r)| &r.system);
    if system(from) != system(into) {
        return Err(bad(c, "the two are of different revision systems: move one to the other's first (`revision {id, system}`)"));
    }
    for g in [from, into] {
        if let Some((_, r)) = s.model.revision(g)
            && r.issued
        {
            return Err(bad(c, format!("revision {} is issued: clear its `issued` first", r.id)));
        }
    }
    let m = s.model_mut();
    m.merge_revisions(from, into);
    Ok(row(m, into, &m.revision_numbers()))
}

pub(super) fn revision_delete(s: &mut Session, p: &Value) -> R {
    let c = "revision_delete";
    only(c, p, &["id", "ids", "clouds"])?;
    let m = &s.model;
    let named: Vec<Value> = match (p.get("id"), p.get("ids")) {
        (Some(v), ids) if !v.is_null() && absent(ids) => vec![v.clone()],
        (id, Some(Value::Array(a))) if absent(id) && !a.is_empty() && a.len() <= crate::revisions::MAX_REVISIONS => a.clone(),
        _ => return Err(bad(c, "give `id`, a revision, or `ids`, a list of them")),
    };
    let mut gone: Vec<Guid> = Vec::new();
    for v in named {
        let g = listed(c, m, &json!({"id": v}), "id")?;
        if !gone.contains(&g) {
            gone.push(g);
        }
    }
    let with = flag(c, p, "clouds")?;
    let (ids, clouds) = delete_rows(c, s, &gone, with)?;
    Ok(json!({"deleted": ids, "clouds": clouds}))
}

/// Revisions `gone` taken off the list, `with` their clouds and those clouds' tags: their ids and how many clouds went. All or none.
fn delete_rows(c: &str, s: &mut Session, gone: &[Guid], with: bool) -> Result<(Vec<Id>, usize), String> {
    let m = &s.model;
    let mut ids = Vec::new();
    let mut clouds: Vec<Id> = Vec::new();
    for g in gone {
        let Some((_, r)) = m.revision(*g) else { return Err(bad(c, "there's no such revision")) };
        let id = r.id;
        if r.issued {
            return Err(bad(c, format!("revision {id} is issued: clear its `issued` first")));
        }
        if !with && m.revision_clouded(*g) {
            return Err(bad(
                c,
                format!("revision {id} has clouds: `clouds: true` deletes them too, and `revision_merge` moves them to another"),
            ));
        }
        if let Some(name) = m.group_with_cloud_of(*g) {
            return Err(bad(
                c,
                format!("group type `{name}` has a cloud of revision {id}: take it out of the group, or merge the revision"),
            ));
        }
        clouds.extend(m.revision_targets(*g, None));
        ids.push(id);
    }
    // A cloud's tags go with it.
    if !clouds.is_empty() {
        delete_ids(s, &clouds)?;
    }
    let m = s.model_mut();
    gone.iter().for_each(|g| m.untick_revision(*g));
    m.revisions.retain(|r| !gone.contains(&r.guid));
    Ok((ids, clouds.len()))
}

/// What `revision_system` answers without a `name`: the project's systems, and the current one.
fn systems_listed(m: &Model) -> Value {
    let row = |name: &String| {
        let of: Vec<&Revision> = m.revisions_of(name).map(|(_, r)| r).collect();
        let clouds: usize = of.iter().map(|r| m.revision_targets(r.guid, None).len()).sum();
        json!({"name": name, "revisions": of.len(), "clouds": clouds, "issued": of.iter().filter(|r| r.issued).count()})
    };
    json!({"current": m.revision_system, "systems": m.revision_systems.keys().map(row).collect::<Vec<_>>()})
}

pub(super) fn revision_system(s: &mut Session, p: &Value) -> R {
    let c = "revision_system";
    only(c, p, &["name", "current", "rename", "duplicate", "delete", "clouds"])?;
    let Some(name) = name_param(c, p, "name")? else {
        if p.as_object().is_some_and(|o| !o.is_empty()) {
            return Err(bad(c, "`name` is required: the revision system to make or change"));
        }
        return Ok(systems_listed(&s.model));
    };
    let there = s.model.revision_systems.contains_key(&name);
    let (rename, copy) = (name_param(c, p, "rename")?, name_param(c, p, "duplicate")?);
    let (current, delete) = (flag(c, p, "current")?, flag(c, p, "delete")?);
    if [rename.is_some(), copy.is_some(), delete].into_iter().filter(|x| *x).count() > 1 {
        return Err(bad(c, "give one of `rename`, `duplicate` and `delete`"));
    }
    if !there && (rename.is_some() || copy.is_some() || delete) {
        system_param(c, &s.model, p, "name")?;
    }
    if delete {
        if current {
            return Err(bad(c, "one deleted can't be `current`"));
        }
        return delete_system(c, s, &name, flag(c, p, "clouds")?);
    }
    if let Some(to) = rename.as_ref().filter(|to| **to != name).or(copy.as_ref())
        && s.model.revision_systems.contains_key(to)
    {
        return Err(bad(c, format!("there's a revision system `{to}` already")));
    }
    let m = s.model_mut();
    let kept = match (rename, copy) {
        (Some(to), _) if to != name => {
            m.revision_systems.remove(&name);
            m.revision_systems.insert(to.clone(), System {});
            rename_entry(m, &LibKind::RevisionSystem, &name, &to);
            to
        }
        (_, Some(to)) => {
            m.revision_systems.insert(to.clone(), System {});
            // Its rows, not issued and on no sheet: the clouds and what was issued stay the first one's.
            let rows: Vec<Revision> = m.revisions_of(&name).map(|(_, r)| r.clone()).collect();
            for r in rows {
                let guid = m.elements.fresh();
                m.revisions.push(Revision { id: 0, guid, system: to.clone(), issued: false, issued_sheets: BTreeSet::new(), ..r });
            }
            to
        }
        _ => {
            m.revision_systems.entry(name.clone()).or_default();
            name
        }
    };
    if current {
        m.revision_system.clone_from(&kept);
    }
    Ok(json!({"name": kept, "current": m.revision_system, "revisions": m.revisions_of(&kept).count()}))
}

/// System `name` taken away with its revisions, and `with` their clouds; the current one leaves the project's first current.
fn delete_system(c: &str, s: &mut Session, name: &str, with: bool) -> R {
    if s.model.revision_systems.len() < 2 {
        return Err(bad(c, "a project has one revision system at the least: make another first"));
    }
    let gone: Vec<Guid> = s.model.revisions_of(name).map(|(_, r)| r.guid).collect();
    let (ids, clouds) = delete_rows(c, s, &gone, with)?;
    let m = s.model_mut();
    m.revision_systems.remove(name);
    if m.revision_system == name {
        m.revision_system = m.revision_systems.keys().next().cloned().unwrap_or_default();
    }
    Ok(json!({"deleted": name, "revisions": ids, "clouds": clouds, "current": m.revision_system}))
}

pub(super) fn revision_numbering(s: &mut Session, p: &Value) -> R {
    let c = "revision_numbering";
    only(c, p, &["name", "count", "start", "digits", "prefix", "suffix", "skip", "values", "rename", "duplicate", "delete"])?;
    let Some(name) = name_param(c, p, "name")? else {
        return Ok(json!({"numberings": s.model.revision_numberings}));
    };
    if flag(c, p, "delete")? {
        if s.model.revisions.iter().any(|r| r.numbering.as_ref() == Some(&name)) {
            return Err(bad(c, format!("revisions are numbered by `{name}`: give them another numbering first")));
        }
        return match s.model_mut().revision_numberings.remove(&name) {
            Some(_) => Ok(json!({"deleted": name})),
            None => Err(bad(c, format!("there's no revision numbering `{name}`"))),
        };
    }
    let was = s.model.revision_numberings.get(&name).cloned();
    let copy = name_param(c, p, "duplicate")?;
    if copy.is_some() && was.is_none() {
        return Err(bad(c, format!("there's no revision numbering `{name}` to duplicate")));
    }
    if copy.is_some() && !absent(p.get("rename")) {
        return Err(bad(c, "`duplicate` names the copy, and `rename` the one there is: give one of them"));
    }
    let mut n: Numbering = was.clone().unwrap_or_default();
    if let Some(count) = one_of(c, p, "count", &Count::ALL)? {
        // Revisions issued by it keep the kind of number they went out with.
        if let Some(was) = &was
            && was.count != count
        {
            let now = Count::ALL.iter().find(|(_, x)| *x == was.count).map_or("", |(k, _)| k);
            return Err(bad(c, format!("`{name}` counts by {now}, which stays as it was made: make a new one to count another way")));
        }
        n.count = count;
    }
    let small = |key: &str, most: u64| -> Result<Option<u64>, String> {
        match p.get(key) {
            v if absent(v) => Ok(None),
            v => v
                .and_then(Value::as_u64)
                .filter(|x| *x <= most)
                .map(Some)
                .ok_or_else(|| bad(c, format!("`{key}` is a whole number up to {most}"))),
        }
    };
    if let Some(x) = small("start", 1_000_000)?.and_then(|x| u32::try_from(x).ok()) {
        n.start = x;
    }
    if let Some(x) = small("digits", 9)?.and_then(|x| u8::try_from(x).ok()) {
        n.digits = x;
    }
    for (key, field) in [("prefix", &mut n.prefix), ("suffix", &mut n.suffix), ("skip", &mut n.skip)] {
        if p.get(key).is_some() {
            *field = string(c, p, key)?.unwrap_or_default();
        }
    }
    match p.get("values") {
        v if absent(v) => {}
        Some(Value::Array(a)) if a.len() <= crate::revisions::MAX_VALUES => {
            n.values = a
                .iter()
                .map(|v| v.as_str().map(String::from).ok_or_else(|| bad(c, format!("`values` is a list of text, not {v}"))))
                .collect::<Result<_, _>>()?;
        }
        _ => return Err(bad(c, format!("`values` is a list of up to {} texts", crate::revisions::MAX_VALUES))),
    }
    let rename = name_param(c, p, "rename")?.filter(|to| *to != name);
    if let Some(to) = rename.as_ref().or(copy.as_ref())
        && s.model.revision_numberings.contains_key(to)
    {
        return Err(bad(c, format!("there's a revision numbering `{to}` already")));
    }
    let m = s.model_mut();
    let kept = match rename {
        Some(to) => {
            if m.revision_numberings.remove(&name).is_some() {
                rename_entry(m, &LibKind::RevisionNumbering, &name, &to);
            }
            to
        }
        None => copy.unwrap_or(name),
    };
    m.revision_numberings.insert(kept.clone(), n);
    Ok(json!({"name": kept, "first": m.revision_numberings.get(&kept).and_then(|n| n.text(0))}))
}

pub(super) fn revision_settings(s: &mut Session, p: &Value) -> R {
    let c = "revision_settings";
    only(c, p, &["cloud_arc", "by_sheet"])?;
    if let Some(a) = num(c, p, "cloud_arc")? {
        s.model_mut().cloud_arc = a;
    }
    if let Some(on) = optional_flag(c, p, "by_sheet")? {
        s.model_mut().revisions_by_sheet = on;
    }
    Ok(json!({"cloud_arc": s.model.cloud_arc, "by_sheet": s.model.revisions_by_sheet}))
}
