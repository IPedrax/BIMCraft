//! Areas ([`crate::areas`]): `area_line`, `area`, `area_type`, `area_set` and `area_plan`.

use super::*;
use crate::areas::{self, Area, AreaLine, AreaSet, AreaType, Areas, Taken};
use crate::model::Unbound;

/// The entry of `map` named `name`, in any case; the exact name first.
fn found<T>(map: &BTreeMap<String, T>, name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    map.get_key_value(name).or_else(|| map.iter().find(|(n, _)| n.to_lowercase() == lower)).map(|(n, _)| n.clone())
}

fn listed_names<T>(map: &BTreeMap<String, T>) -> String {
    map.keys().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
}

/// The area set `p` names, if it names one.
fn set_param(c: &str, m: &Model, p: &Value) -> Result<Option<String>, String> {
    let Some(n) = name_param(c, p, "set")? else { return Ok(None) };
    found(&m.area_sets, &n).map(Some).ok_or_else(|| {
        let there = listed_names(&m.area_sets);
        bad(c, format!("there's no area set `{n}`; there are: {there}"))
    })
}

/// The level `p` names and the set of the area plan it named it by, where it did.
fn level_and_set(c: &str, m: &Model, p: &Value) -> Result<(Guid, Option<String>), String> {
    let (level, view) = plan_param(c, m, p, "level")?;
    let given = set_param(c, m, p)?;
    Ok((level, given.or_else(|| view.and_then(|v| areas::set_shown(m, v)).map(String::from))))
}

/// `set`, else the project's default one.
fn or_default(c: &str, m: &Model, set: Option<String>) -> Result<String, String> {
    set.or_else(|| areas::default_set(m).map(String::from)).ok_or_else(|| bad(c, "the project has no area set; make one with `area_set`"))
}

fn face_param(c: &str, p: &Value) -> Result<Option<WallFace>, String> {
    match string(c, p, "face")? {
        Some(f) => WallFace::parse(f.trim()).map(Some).ok_or_else(|| bad(c, areas::face_error(&f))),
        None => Ok(None),
    }
}

pub(super) fn area_line(s: &mut Session, p: &Value) -> R {
    let c = "area_line";
    only(c, p, &[&["level", "set", "walls", "face", "offset", "side", "flip"], CURVE_KEYS].concat())?;
    let m = &s.model;
    let (level, set) = level_and_set(c, m, p)?;
    let set = or_default(c, m, set)?;
    let mut warnings: Vec<String> = Vec::new();
    let made: Vec<Taken> = match p.get("walls").filter(|v| !v.is_null()) {
        None => {
            if let Some(k) = ["face", "offset", "side", "flip"].into_iter().find(|k| !absent(p.get(*k))) {
                return Err(bad(c, format!("`{k}` is for lines taken from `walls`")));
            }
            // Points alone, a line for each stretch, as room separation lines are; any other shape, one line.
            match p.get("points") {
                Some(_) if absent(p.get("arcs")) => {
                    let mut pts = points(c, p, "points")?;
                    if pts.len() < 2 {
                        return Err(bad(c, "`points` needs at least 2 points"));
                    }
                    if flag(c, p, "closed")?
                        && let Some(&first) = pts.first()
                    {
                        pts.push(first);
                    }
                    let line = |w: &[P2]| Some((micron(*w.first()?), micron(*w.last()?)));
                    pts.windows(2)
                        .filter_map(line)
                        .filter(|(a, b)| a != b)
                        .map(|(a, b)| Taken { curve: crate::curves::Curve::line(a, b), picked: None })
                        .collect()
                }
                _ => vec![Taken { curve: curve_param(c, p)?, picked: None }],
            }
        }
        Some(walls) => {
            if let Some(k) = CURVE_KEYS.iter().find(|k| !absent(p.get(**k))) {
                return Err(bad(c, format!("give `walls` or `{k}`, not both")));
            }
            let face = face_param(c, p)?.or_else(|| m.area_sets.get(&set).map(|x| x.face)).unwrap_or_default();
            let offset = num(c, p, "offset")?.unwrap_or(0.0);
            if offset.abs() > MAX_COORD {
                return Err(bad(c, format!("`offset` is out of range: {offset} mm")));
            }
            let side = point_opt(c, p, "side")?;
            let flip = flag(c, p, "flip")?;
            let look = areas::WallLines::new(m, level, &set);
            let taken = match walls {
                Value::String(w) if w.trim().eq_ignore_ascii_case("exterior") => {
                    if side.is_some() || flip {
                        return Err(bad(c, "exterior walls face out of the building: `side` and `flip` are for walls named by id"));
                    }
                    look.outside(m, face, offset).map_err(|e| bad(c, e))?
                }
                Value::Array(_) => {
                    let ids = ids_param(c, m, &json!({"ids": walls}))?;
                    let mut taken = Vec::new();
                    for id in ids {
                        if m.wall(id).is_none() {
                            return Err(bad(c, format!("element {id} isn't a wall")));
                        }
                        let side = areas::Side { toward: side, flip };
                        let line = look.taken(m, id, face, offset, side).ok_or_else(|| bad(c, format!("wall {id} has no face there")))?;
                        taken.push(line);
                    }
                    taken
                }
                v => return Err(bad(c, format!("`walls` is \"exterior\" or a list of walls' ids, not {v}"))),
            };
            // A wall with no studs is measured at its finish, and says so once for its type.
            let bare: BTreeSet<&str> = taken
                .iter()
                .filter_map(|t| m.wall(t.picked?.wall))
                .filter(|w| areas::no_studs(m, w, face))
                .map(|w| w.type_name.as_str())
                .collect();
            for t in bare {
                warnings.push(format!("wall type `{t}` has no structural layer, so its lines are on its finish face"));
            }
            taken
        }
    };
    if made.is_empty() {
        return Err(bad(c, "`points` are all at one place, so there is no line to draw"));
    }
    let exterior = p.get("walls").is_some_and(Value::is_string);
    lay(s, level, &set, made, exterior, warnings, &areas::Spans::new())
}

/// `flip` of area lines: each on its wall's other face, the lines it met run on or back to meet it.
pub(super) fn flip(s: &mut Session, ids: &[Id]) -> R {
    refuse_pinned("flip", &s.model, ids, "flip")?;
    let mut groups: BTreeMap<(Guid, String), Vec<Taken>> = BTreeMap::new();
    for &id in ids {
        let Some(Element::AreaLine(l)) = s.model.elements.get(id).cloned() else { continue };
        let to = areas::flipped(&s.model, id, &l).map_err(|e| bad("flip", e))?;
        // The line there is that face's now, still where it was: taking the face brings it over, and its joints with it.
        let was = AreaLine { picked: to.picked, ..l.clone() };
        groups.entry((l.level, l.set)).or_default().push(to);
        s.model_mut().elements.insert(id, Element::AreaLine(was));
    }
    let mut out = json!({"flipped": ids});
    for ((level, set), made) in groups {
        let Value::Object(told) = lay(s, level, &set, made, false, Vec::new(), &areas::Spans::new())? else { continue };
        for (k, v) in told {
            match (out.get_mut(&k).and_then(Value::as_array_mut), v) {
                (Some(there), Value::Array(more)) => there.extend(more),
                (_, v) => out[k.as_str()] = v,
            }
        }
    }
    Ok(out)
}

pub(super) fn area_check(s: &mut Session, p: &Value) -> R {
    let c = "area_check";
    only(c, p, &["level", "set"])?;
    let m = &s.model;
    let (level, set) = level_and_set(c, m, p)?;
    let set = or_default(c, m, set)?;
    let look = areas::Look::new(m, level, &set);
    let empty: Vec<Value> = look
        .empty()
        .iter()
        .map(|l| json!({"point": l.inside, "area_m2": l.region.area().round() / 1e6, "shown": areas::shown(m, l.region.area())}))
        .collect();
    Ok(json!({
        "level": m.elements.id(level),
        "set": set,
        "open": look.open(),
        "gaps": look.gaps(),
        "shared": look.shared(),
        "empty": empty,
        "off_walls": look.off_walls(),
        "out_of_date": look.out_of_date(),
    }))
}

/// Takes area lines after the walls the command moved from under them, in its own step, and adds to its reply `v` the lines that
/// went (`area_lines`), the areas that went with their loop (`areas`), those whose label a wall went over (`area_labels`), those left with no loop (`areas_lost`) and what they no longer reach. Where they can't be laid the walls still move, and the reply says which
/// lines are off them.
pub(crate) fn follow(s: &mut Session, before: &Model, mut v: Value) -> Value {
    for (id, picked) in areas::turned_ties(&s.model, before) {
        if let Some(Element::AreaLine(l)) = s.model_mut().elements.get_mut(id) {
            l.picked = Some(picked);
        }
    }
    let all = areas::follow(&s.model, before);
    let walls_went = !all.is_empty();
    if !walls_went && (s.model.lookup().rare("area").next().is_none() || !areas::lines_changed(&s.model, before)) {
        return v;
    }
    let walls = s.model.elements.state();
    #[cfg(test)]
    let stood = s.model.elements.clone();
    // First, so that no side of a porch that went with its house is run on to meet it.
    let drawn = if walls_went { areas::carried_drawn(&s.model, before) } else { Vec::new() };
    let mut lines: Vec<Value> = Vec::new();
    for d in &drawn {
        if matches!(s.model.elements.get(d.id), Some(Element::AreaLine(l)) if areas::same_line(&l.curve, &d.curve)) {
            continue;
        }
        if let Some(Element::AreaLine(l)) = s.model_mut().elements.get_mut(d.id) {
            l.curve = d.curve.clone();
            lines.push(json!(d.id));
        }
    }
    for again in all {
        // A copy to go back to, not a second hold on the model: that would have the first line laid copy the model away from the
        // one the command was given, and what the command changed would be lost to the check, which then goes through everything.
        // Going back to it is that slow way, and rare: only lines that can't be laid do.
        let was = Model::clone(&s.model);
        for (made, exterior) in [(again.outline, true), (again.carried, false)] {
            if made.is_empty() {
                continue;
            }
            let Ok(told) = lay(s, again.level, &again.set, made, exterior, Vec::new(), &again.spans) else {
                s.model = std::sync::Arc::new(was);
                break;
            };
            let Some(o) = v.as_object_mut() else { continue };
            for (from, to) in [("refreshed", "area_lines"), ("ids", "area_lines"), ("warnings", "warnings")] {
                if let Some(more) = told.get(from).and_then(Value::as_array) {
                    add(o, to, more);
                }
            }
        }
    }
    let mut names: Vec<Value> = Vec::new();
    if walls_went {
        let went = areas::carried_areas(&s.model, before, &drawn);
        place(s, went, &mut names);
    }
    let touched = areas::by_changed_lines(&s.model, before);
    let kept = areas::kept_loops(&s.model, before, &touched);
    place(s, kept, &mut names);
    let labels = areas::labels_back_in(&s.model, before, &touched);
    for (id, at) in &labels {
        if let Some(Element::Area(a)) = s.model_mut().elements.get_mut(*id) {
            a.label = Some(*at);
        }
    }
    if let Some(o) = v.as_object_mut() {
        add(o, "area_labels", &labels.iter().map(|(id, _)| json!(id)).collect::<Vec<_>>());
        add(o, "area_lines", &lines);
        add(o, "areas", &names);
        // A joint of one round may be gone with the next.
        if let Some(list) = o.get_mut("area_lines").and_then(Value::as_array_mut) {
            list.retain(|id| id.as_u64().and_then(|id| Id::try_from(id).ok()).is_some_and(|id| s.model.elements.contains_key(id)));
        }
        let (lost, said): (Vec<Value>, Vec<Value>) = lost_loops(&s.model, before, &touched).into_iter().unzip();
        add(o, "areas_lost", &lost);
        add(o, "warnings", said.get(..10).unwrap_or(&said));
    }
    // Nothing but area lines and areas went: what is kept of the walls is still so, for the check and the next command.
    #[cfg(test)]
    for id in stood.keys().chain(s.model.elements.keys()) {
        let (a, b) = (stood.get(*id), s.model.elements.get(*id));
        let ours = |e: Option<&Element>| e.is_none_or(|e| matches!(e, Element::AreaLine(_) | Element::Area(_)));
        assert!(a == b || ours(a) && ours(b), "element {id} changed while area lines followed their walls");
    }
    s.model.derived.walls_stand(walls, s.model.elements.state());
    v
}

/// Each area of `to` put at its point, its label where that says, and named in `names`.
fn place(s: &mut Session, to: Vec<(Id, P2, Option<P2>)>, names: &mut Vec<Value>) {
    for (id, point, label) in to {
        if let Some(Element::Area(a)) = s.model_mut().elements.get_mut(id) {
            (a.point, a.label) = (point, label);
            names.push(json!(id));
        }
    }
}

/// `more` put into list `key` of `o`, less what it holds already.
fn add(o: &mut Map<String, Value>, key: &str, more: &[Value]) {
    if more.is_empty() {
        return;
    }
    if let Some(list) = o.entry(key).or_insert_with(|| json!([])).as_array_mut() {
        for x in more {
            if !list.contains(x) {
                list.push(x.clone());
            }
        }
    }
}

/// Those of `of` that had a loop of their own `before` a command and have none now, each with what to say of it.
fn lost_loops(m: &Model, before: &Model, of: &[Id]) -> Vec<(Value, Value)> {
    let (was, now) = (Areas::new(before), Areas::new(m));
    let said = |id: Id| {
        let (Some(Element::Area(old)), Some(Element::Area(a))) = (before.elements.get(id), m.elements.get(id)) else { return None };
        let lost = now.bound(id, a).err()?;
        was.bound(id, old).ok()?;
        let said = match lost {
            Unbound::NotEnclosed => format!("area {id} `{}` is no longer enclosed: its lines leave a gap, or left it outside", a.name),
            Unbound::Shared(o) => format!("area {id} `{}` is now in the same loop as area {o}, so it has no number of its own", a.name),
        };
        Some((json!(id), json!(said)))
    };
    of.iter().copied().filter_map(said).collect()
}

/// Lays `made` among the lines of `set` on `level`, and says what came of it: `area_line`'s reply.
fn lay(s: &mut Session, level: Guid, set: &str, made: Vec<Taken>, exterior: bool, mut warnings: Vec<String>, spans: &areas::Spans) -> R {
    let mut done = Drawn::default();
    draw(s, level, set, made, exterior, spans, &mut done)?;
    // An inside wall's line that met one that has moved goes after it, as far as its wall does.
    let first = done.before.clone();
    let there = done.there;
    // One that now runs past the line it met is cut back to it; its loop is closed either way.
    for (id, curve) in areas::overshot(&s.model, level, set, &first, &done.gone) {
        if let Some(Element::AreaLine(l)) = s.model_mut().elements.get_mut(id) {
            let was = std::mem::replace(&mut l.curve, curve);
            if !done.ids.contains(&id) {
                done.before.entry(id).or_insert(was);
            }
        }
    }
    let short = areas::left_short(&s.model, level, set, &first);
    if !short.is_empty() {
        let again = |id: &Id| match s.model.elements.get(*id) {
            Some(Element::AreaLine(AreaLine { picked: Some(p), .. })) => {
                areas::from_wall(&s.model, s.model.elements.id(p.wall)?, p.face, p.offset)
            }
            _ => None,
        };
        let made: Vec<Taken> = short.iter().filter_map(again).collect();
        draw(s, level, set, made, false, spans, &mut done)?;
        let short = areas::left_short(&s.model, level, set, &first);
        if !short.is_empty() {
            let shown = short.iter().take(10).map(Id::to_string).collect::<Vec<_>>().join(", ");
            warnings.push(format!("area line(s) {shown} no longer reach the line they met, so the loops they closed are open there"));
        }
    }
    // One drawn by hand that met a line that has moved still meets it.
    for (id, curve) in areas::drawn_to(&s.model, level, set, &done.before) {
        if let Some(Element::AreaLine(l)) = s.model_mut().elements.get_mut(id) {
            done.before.insert(id, std::mem::replace(&mut l.curve, curve));
        }
    }
    let m = &s.model;
    let moved = |(id, was): (&Id, &crate::curves::Curve)| match m.elements.get(*id) {
        Some(Element::AreaLine(l)) if !areas::same_line(&l.curve, was) => Some(*id),
        _ => None,
    };
    let refreshed: Vec<Id> = done.before.iter().filter_map(moved).collect();
    // A joint of the first round may be gone with the second.
    done.ids.retain(|id| m.elements.contains_key(id));
    done.joints.retain(|id| m.elements.contains_key(id));
    done.extended.retain(|id| !done.before.contains_key(id));
    let mut out = json!({"ids": done.ids, "set": set, "warnings": warnings});
    for (key, of) in [("refreshed", &refreshed), ("removed", &done.removed), ("extended", &done.extended), ("joints", &done.joints)] {
        if !of.is_empty() {
            out[key] = json!(of);
        }
    }
    if there > 0 {
        out["already_there"] = json!(there);
    }
    Ok(out)
}

/// What drawing area lines did, for the reply.
#[derive(Default)]
struct Drawn {
    /// The new lines, joints among them.
    ids: Vec<Id>,
    joints: Vec<Id>,
    /// Lines there before that ran on to meet the new ones.
    extended: Vec<Id>,
    /// Lines and joints the new ones took the place of.
    removed: Vec<Id>,
    /// Where those lay.
    gone: Vec<crate::curves::Curve>,
    /// Where each line there already was, of those that are brought to their walls.
    before: BTreeMap<Id, crate::curves::Curve>,
    /// How many were there already, in place.
    there: usize,
}

/// Puts `made` among the lines of `set` on `level`. A wall has one line on a face: taken again, the one there goes where the
/// wall is now. A line there already, such as the one two areas share, is not drawn again.
fn draw(
    s: &mut Session,
    level: Guid,
    set: &str,
    made: Vec<Taken>,
    exterior: bool,
    spans: &areas::Spans,
    done: &mut Drawn,
) -> Result<(), String> {
    let c = "area_line";
    let retaken = areas::retake(&s.model, level, set, made, exterior, spans);
    if areas::lines(&s.model, level, set).count() + retaken.new.len() > areas::MAX_LINES {
        return Err(bad(c, format!("`{set}` would have over {} area lines on this level", areas::MAX_LINES)));
    }
    if !retaken.gone.is_empty() {
        done.gone.extend(retaken.gone.iter().filter_map(|id| match s.model.elements.get(*id) {
            Some(Element::AreaLine(l)) => Some(l.curve.clone()),
            _ => None,
        }));
        delete_ids(s, &retaken.gone)?;
        // One this very command made is no line that was there.
        done.removed.extend(retaken.gone.iter().filter(|id| !done.ids.contains(id)));
    }
    done.there += retaken.there;
    let m = s.model_mut();
    let of = |curve, picked| Element::AreaLine(AreaLine { level, set: set.to_string(), curve, picked });
    // The lines walls gave, which run on to meet the others.
    let mut from_walls: BTreeSet<Id> = BTreeSet::new();
    for (id, curve, picked) in retaken.kept {
        from_walls.insert(id);
        if let Some(Element::AreaLine(l)) = m.elements.get(id)
            && (l.curve != curve || l.picked != picked)
        {
            if !done.ids.contains(&id) {
                done.before.entry(id).or_insert_with(|| l.curve.clone());
            }
            m.elements.insert(id, of(curve, picked));
        }
    }
    for t in retaken.new {
        let from_wall = t.picked.is_some();
        let id = m.insert(of(t.curve, t.picked));
        if from_wall {
            from_walls.insert(id);
        }
        done.ids.push(id);
    }
    let met = areas::met(m, level, set, &from_walls);
    for (id, curve) in met.moved {
        if !done.ids.contains(&id) && !done.extended.contains(&id) {
            done.extended.push(id);
        }
        if let Some(Element::AreaLine(l)) = m.elements.get_mut(id) {
            l.curve = curve;
        }
    }
    for curve in met.joints {
        let id = m.insert(of(curve, None));
        done.ids.push(id);
        done.joints.push(id);
    }
    Ok(())
}

pub(super) fn area(s: &mut Session, p: &Value) -> R {
    let c = "area";
    only(c, p, &["point", "name", "type", "level", "set", "comments"])?;
    let m = &s.model;
    let (level, mut set) = level_and_set(c, m, p)?;
    let point = micron(point_req(c, p, "point")?);
    let name = name_param(c, p, "name")?.ok_or_else(|| bad(c, "`name` is required: what this area is called, such as MAIN LEVEL"))?;
    let in_set = |t: &str| set.as_deref().is_none_or(|s| m.area_types.get(t).is_some_and(|t| t.set == s));
    let lower = name.to_lowercase();
    // The type given; else the one an area of this name has; else the type of this name.
    let type_name = match name_param(c, p, "type")? {
        Some(t) => found(&m.area_types, &t)
            .ok_or_else(|| bad(c, format!("there's no area type `{t}`; there are: {}", listed_names(&m.area_types))))?,
        None => m
            .lookup()
            .rare("area")
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::Area(a)) if a.name.trim().to_lowercase() == lower && in_set(&a.type_name) => Some(a.type_name.clone()),
                _ => None,
            })
            .next()
            .or_else(|| found(&m.area_types, &name).filter(|t| in_set(t)))
            .ok_or_else(|| {
                bad(c, format!("`type` is required: no area is called `{name}` yet; the area types are: {}", listed_names(&m.area_types)))
            })?,
    };
    if !in_set(&type_name) {
        let of = m.area_types.get(&type_name).map_or("", |t| t.set.as_str());
        return Err(bad(c, format!("area type `{type_name}` is of area set `{of}`, not `{}`", set.unwrap_or_default())));
    }
    set = m.area_types.get(&type_name).map(|t| t.set.clone());
    let area = Area { level, name, type_name, point, label: None, comments: string(c, p, "comments")?.unwrap_or_default() };
    let id = s.model_mut().insert(Element::Area(area));
    // Clicked close to a wall, its name still stands clear of it.
    let clear = match s.model.elements.get(id) {
        Some(Element::Area(a)) => Areas::new(&s.model).bound(id, a).ok().and_then(|g| areas::label_clear(&s.model, a, &g)),
        _ => None,
    };
    if clear.is_some()
        && let Some(Element::Area(a)) = s.model_mut().elements.get_mut(id)
    {
        a.label = clear;
    }
    let m = &s.model;
    let mut out = told(m, id);
    out["id"] = json!(id);
    let mut warnings = Vec::new();
    if let Some(Element::Area(a)) = m.elements.get(id) {
        match Areas::new(m).bound(id, a) {
            Ok(_) => {}
            Err(Unbound::Shared(other)) => warnings.push(format!(
                "area {other} is already in this loop, so this one has no area: draw an area line between them, or delete one"
            )),
            Err(Unbound::NotEnclosed) => {
                warnings.push(format!("no loop of `{}` area lines closes round this point, so it has no area yet", set.unwrap_or_default()))
            }
        }
    }
    if let Some(set) = m.elements.get(id).and_then(|e| if let Element::Area(a) = e { a.set(m) } else { None }) {
        warnings.extend(areas::off_walls(m, Some(level), set));
    }
    out["warnings"] = json!(warnings);
    Ok(out)
}

/// What the `area` command replies of area `id`.
fn told(m: &Model, id: Id) -> Value {
    let Some(Element::Area(a)) = m.elements.get(id) else { return json!({}) };
    let mut extra = Map::new();
    describe(m, &Areas::new(m), id, a, &mut extra);
    extra.insert("name".into(), json!(a.name));
    extra.insert("type".into(), json!(a.type_name));
    Value::Object(extra)
}

/// What is worked out of area `a`, for its JSON: its set and group, and what it covers.
pub(super) fn describe(m: &Model, areas: &Areas, id: Id, a: &Area, extra: &mut Map<String, Value>) {
    let bound = areas.bound(id, a);
    if let Err(Unbound::Shared(other)) = bound {
        extra.insert("shares_loop_with".into(), json!(other));
    }
    let region = bound.ok();
    extra.insert("set".into(), json!(a.set(m)));
    extra.insert("group".into(), json!(m.area_types.get(&a.type_name).map(|t| t.group.as_str())));
    extra.insert("spelled".into(), json!(areas.spelled(a)));
    extra.insert("enclosed".into(), json!(region.is_some()));
    // To the square millimetre, for sums that round only at their end; none where it isn't enclosed, which is no zero.
    extra.insert("area_m2".into(), json!(region.as_ref().map(|g| g.area().round() / 1e6)));
    extra.insert("perimeter_m".into(), json!(region.as_ref().map_or(0.0, |g| (g.perimeter() / 10.0).round() / 100.0)));
    if let Some(g) = &region {
        extra.insert("shown".into(), json!(areas::shown(m, g.area())));
    }
}

pub(super) fn area_type(s: &mut Session, p: &Value) -> R {
    let c = "area_type";
    only(c, p, &["name", "set", "color", "group", "rename", "delete"])?;
    let Some(name) = name_param(c, p, "name")? else {
        return Ok(json!({"types": s.model.area_types}));
    };
    let set = set_param(c, &s.model, p)?;
    let m = s.model_mut();
    let there = found(&m.area_types, &name);
    let user = |m: &Model, n: &str| {
        m.rare("area").into_iter().find(|id| matches!(m.elements.get(*id), Some(Element::Area(a)) if a.type_name == n))
    };
    if flag(c, p, "delete")? {
        let name = there.ok_or_else(|| bad(c, format!("there's no area type `{name}`")))?;
        if let Some(id) = user(m, &name) {
            return Err(bad(c, format!("area {id} is of type `{name}`; give it another type first")));
        }
        m.area_types.remove(&name);
        return Ok(json!({"deleted": name}));
    }
    let name = there.clone().unwrap_or(name);
    let mut t = match m.area_types.get(&name) {
        Some(t) => t.clone(),
        // A new one is totalled in a group of its own name until told another.
        None => AreaType { set: or_default(c, m, None)?, color: [230, 230, 230], group: name.clone() },
    };
    if let Some(set) = set.filter(|n| *n != t.set) {
        if there.is_some()
            && let Some(id) = user(m, &name)
        {
            return Err(bad(c, format!("area {id} is of type `{name}`, among the lines of `{}`; its type can't change sets", t.set)));
        }
        t.set = set;
    }
    if let Some(v) = p.get("color").filter(|v| !v.is_null()) {
        t.color = colour(v).ok_or_else(|| bad(c, format!("`color` is \"#rrggbb\" or [r, g, b], each 0 to 255, not {v}")))?;
    }
    if let Some(g) = name_param(c, p, "group")? {
        // Totals are by group: one written in other capitals is the same one.
        let same = m.area_types.values().map(|x| &x.group).find(|x| x.to_lowercase() == g.to_lowercase());
        t.group = same.cloned().unwrap_or(g);
    }
    let name = match name_param(c, p, "rename")? {
        Some(to) if to != name => {
            if found(&m.area_types, &to).is_some_and(|n| n != name) {
                return Err(bad(c, format!("there's already an area type `{to}`")));
            }
            m.area_types.remove(&name);
            rename_entry(m, &LibKind::AreaType, &name, &to);
            to
        }
        _ => name,
    };
    if m.area_types.get(&name) != Some(&t) {
        m.area_types.insert(name.clone(), t.clone());
    }
    Ok(json!({"name": name, "type": t}))
}

pub(super) fn area_set(s: &mut Session, p: &Value) -> R {
    let c = "area_set";
    only(c, p, &["name", "face", "sheet", "rename", "delete"])?;
    let Some(name) = name_param(c, p, "name")? else {
        return Ok(json!({"sets": s.model.area_sets}));
    };
    let face = face_param(c, p)?;
    let read = optional_flag(c, p, "sheet")?;
    let m = s.model_mut();
    let there = found(&m.area_sets, &name);
    if flag(c, p, "delete")? {
        let name = there.ok_or_else(|| bad(c, format!("there's no area set `{name}`")))?;
        let uses = |e: &Element| match e {
            Element::Area(a) => m.area_types.get(&a.type_name).is_some_and(|t| t.set == name),
            Element::AreaLine(l) => l.set == name,
            Element::PlanView(v) => v.area_set.as_deref() == Some(name.as_str()),
            _ => false,
        };
        let some = ["area", "arealine", "planview"].into_iter().flat_map(|k| m.rare(k));
        if let Some((id, e)) = some.filter_map(|id| Some((id, m.elements.get(id)?))).find(|(_, e)| uses(e)) {
            return Err(bad(
                c,
                format!("{} {id} is of area set `{name}`; delete its areas, area lines and area plans first", e.category()),
            ));
        }
        m.area_sets.remove(&name);
        m.area_types.retain(|_, t| t.set != name);
        return Ok(json!({"deleted": name}));
    }
    let name = there.unwrap_or(name);
    let mut set = m.area_sets.get(&name).cloned().unwrap_or(AreaSet { face: WallFace::ExteriorCore, sheet: m.area_sets.is_empty() });
    if let Some(face) = face {
        set.face = face;
    }
    if let Some(read) = read {
        set.sheet = read;
        if read {
            m.area_sets.values_mut().for_each(|x| x.sheet = false);
        }
    }
    let name = match name_param(c, p, "rename")? {
        Some(to) if to != name => {
            if found(&m.area_sets, &to).is_some_and(|n| n != name) {
                return Err(bad(c, format!("there's already an area set `{to}`")));
            }
            m.area_sets.remove(&name);
            rename_entry(m, &LibKind::AreaSet, &name, &to);
            to
        }
        _ => name,
    };
    if m.area_sets.get(&name) != Some(&set) {
        m.area_sets.insert(name.clone(), set.clone());
    }
    Ok(json!({"name": name, "set": set}))
}

pub(super) fn area_plan(s: &mut Session, p: &Value) -> R {
    let c = "area_plan";
    only(c, p, &["level", "set", "name"])?;
    let m = &s.model;
    let (level, set) = level_and_set(c, m, p)?;
    let set = or_default(c, m, set)?;
    let of = m.level(level).ok_or_else(|| bad(c, "there's no such level"))?;
    let name = match name_param(c, p, "name")? {
        Some(n) => n,
        None => {
            let base = format!("{} {}", of.name, m.language.word(msg!("Area Plan")));
            let base = if areas::default_set(m) == Some(set.as_str()) { base } else { format!("{base} ({set})") };
            m.free_view_name(&base, false)
        }
    };
    // The building behind the areas in halftone, and none of its rooms: as a start, for Visibility/Graphics to change.
    let look = |hidden: bool| Override { hidden, halftone: !hidden, ..Override::default() };
    let categories = graphics::MODEL
        .iter()
        .filter(|k| !matches!(**k, "area" | "arealine"))
        .map(|k| (k.to_string(), look(matches!(*k, "room" | "roomseparator"))))
        .collect();
    let view = PlanView {
        level,
        name: name.clone(),
        primary: false,
        ceiling: false,
        view_range: of.view_range,
        crop: None,
        crop_visible: true,
        graphics: Graphics { categories, scale: of.graphics.scale, ..Graphics::default() },
        parent: None,
        section_box: false,
        underlay: None,
        scope_box: None,
        area_set: Some(set.clone()),
        annotation_crop: None,
    };
    let id = s.model_mut().insert(Element::PlanView(view));
    let warnings: Vec<String> = areas::off_walls(&s.model, Some(level), &set).into_iter().collect();
    Ok(json!({"id": id, "name": name, "set": set, "warnings": warnings}))
}

/// The Area Summary as `schedule` makes it: the areas of the set sheets read (or of `set`), a row for each name and a total for
/// each group, with no grand total, which would add a porch to what is lived in.
pub(super) fn area_summary(s: &mut Session, p: &Value) -> R {
    let c = "schedule";
    let m = &s.model;
    if string(c, p, "category")?.is_some_and(|k| category(&k) != "area") {
        return Err(bad(c, "`area_summary` is a schedule of areas"));
    }
    let set = or_default(c, m, set_param(c, m, p)?)?;
    let word = m.language.word(msg!("Area Summary"));
    let title = if areas::default_set(m) == Some(set.as_str()) { word.to_string() } else { format!("{word} ({set})") };
    let mut q = p.as_object().cloned().unwrap_or_default();
    q.remove("template");
    q.remove("set");
    q.entry("name").or_insert_with(|| json!(title));
    q.insert("category".into(), json!("area"));
    let format = json!({"decimals": areas::places(m), "thousands": true, "show_units": false});
    q.entry("fields").or_insert_with(|| json!(["Name", {"name": "Area", "total": true, "alignment": "right", "format": format}]));
    q.entry("filters").or_insert_with(|| json!([{"field": "Area Set", "op": "equals", "value": set}]));
    q.entry("sort").or_insert_with(|| json!([{"field": "Total Group", "footer": true}, "Type", "Name"]));
    q.entry("grouped").or_insert_with(|| json!(true));
    // The groups' totals stand out from the rows they add, on paper too.
    q.entry("appearance").or_insert_with(|| json!({"total": {"background": [232, 232, 232]}}));
    q.entry("grand_total").or_insert_with(|| json!(false));
    let mut out = schedule(s, &Value::Object(q))?;
    if let Some(off) = areas::off_walls(&s.model, None, &set) {
        match out.get_mut("warnings").and_then(Value::as_array_mut) {
            Some(list) => list.push(json!(off)),
            None => out["warnings"] = json!([off]),
        }
    }
    Ok(out)
}
