//! The commands of the project's revisions ([`crate::revisions`]): the list, its rows, their numberings and their clouds' arcs.
//! Each changes one row, so two people's edits of different rows both stand.

use super::*;
use crate::revisions::{CloudArc, Count, Numbering, PAPER, Revision, RevisionRef, Show};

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
        return Ok(Some(RevisionRef::Named(named)));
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
    let clouds = m.clouds_drawn().filter(|(_, l)| l.revision == Some(RevisionRef::Of(g))).count();
    let on = |s: Guid| Some(json!({"id": m.elements.id(s)?, "number": m.sheet(s)?.number, "by": by(m, g, s)}));
    let mut sheets: Vec<Value> = m.sheets_of_revision(g).into_iter().filter_map(on).collect();
    sheets.sort_by(|a, b| a["number"].as_str().cmp(&b["number"].as_str()));
    let show = Show::ALL.iter().find(|(_, s)| *s == r.show).map_or("", |(n, _)| n);
    json!({
        "sequence": i + 1, "id": r.id, "guid": r.guid, "number": numbers.get(i), "typed": r.number.is_some(),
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
    only(c, p, &["sheet"])?;
    let m = &s.model;
    let all: Vec<Guid> = m.revisions.iter().map(|r| r.guid).collect();
    let (shown, numbers) = match p.get("sheet") {
        Some(v) if !v.is_null() => {
            let sheet = sheet_named(c, m, v)?;
            (m.revisions_on(sheet).into_iter().filter_map(|i| all.get(i).copied()).collect(), m.revision_numbers_on(sheet))
        }
        _ => (all, m.revision_numbers()),
    };
    let rows: Vec<Value> = shown.into_iter().map(|g| row(m, g, &numbers)).collect();
    Ok(json!({"revisions": rows, "numberings": m.revision_numberings, "cloud_arc": m.cloud_arc,
        "by_sheet": m.revisions_by_sheet}))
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
    only(c, p, &["id", "number", "numbering", "date", "description", "issued", "issued_to", "issued_by", "show", "add_to", "remove_from"])?;
    let m = &s.model;
    let mut r: Revision = if absent(p.get("id")) {
        m.next_revision()
    } else {
        let g = listed(c, m, p, "id")?;
        m.revision(g).map(|(_, r)| r.clone()).unwrap_or_default()
    };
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
    match m.revisions.iter_mut().find(|o| o.guid == g) {
        Some(o) => *o = r,
        None => m.revisions.push(r),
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
        && let Some((_, o)) = numbers.iter().zip(&m.revisions).find(|(n, o)| *n == number && o.guid != g)
    {
        if r.number.is_some() && p.get("number").is_some() {
            return Err(bad(c, format!("revision {} is `{number}` already: give this one another number, or null to count it", o.id)));
        }
        out["note"] = json!(format!("revision {} is `{number}` too: type another number for one of them", o.id));
    }
    Ok(out)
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
    let len = s.model.revisions.len();
    let to = p
        .get("to")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| (1..=len).contains(n))
        .ok_or_else(|| bad(c, format!("`to` is a place in the list, 1 to {len}")))?;
    let m = s.model_mut();
    if let Some(from) = m.revisions.iter().position(|r| r.guid == g) {
        let r = m.revisions.remove(from);
        m.revisions.insert(to - 1, r);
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
    let mut ids = Vec::new();
    let mut clouds: Vec<Id> = Vec::new();
    for g in &gone {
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
        clouds.extend(m.clouds_of(*g, None));
        ids.push(id);
    }
    // A cloud's tags go with it.
    if !clouds.is_empty() {
        delete_ids(s, &clouds)?;
    }
    let m = s.model_mut();
    gone.iter().for_each(|g| m.untick_revision(*g));
    m.revisions.retain(|r| !gone.contains(&r.guid));
    Ok(json!({"deleted": ids, "clouds": clouds.len()}))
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
