//! `hanger`: what a duct, a pipe, a conduit, a tray or a unit hangs by from the structure over it ([`crate::hangers`]).

use super::*;
use crate::family::Category;

/// The most hangers one command makes.
const MOST_HANGERS: usize = 1000;

/// The project's hanger family of `kind`, the first by name; the starters' where it has none.
fn starter(s: &mut Session, kind: &str) -> Result<String, String> {
    let of_kind = |m: &Model| {
        m.families.iter().find(|(_, f)| f.category == Category::Hanger && f.kind.as_deref() == Some(kind)).map(|(n, _)| n.clone())
    };
    if let Some(name) = of_kind(&s.model) {
        return Ok(name);
    }
    let library = crate::starters::own(s.model.language);
    let name = of_kind(&library.model).ok_or_else(|| format!("the starters have no {kind} hanger"))?;
    // One of the project's own by that name is of something else, and stays.
    crate::starters::add(s.model_mut(), &library, &[(crate::library::Kind::Family, name)], crate::bima::Existing::Rename)?;
    of_kind(&s.model).ok_or_else(|| format!("the {kind} hanger family could not be added; give `family`"))
}

pub(super) fn hanger(s: &mut Session, p: &Value) -> R {
    let c = "hanger";
    only(c, p, &["ids", "id", "at", "count", "spacing", "family", "type"])?;
    let m = &s.model;
    let hosts = ids_param(c, m, p)?;
    let count = match num(c, p, "count")? {
        None => None,
        Some(n) if n.fract() == 0.0 && (1.0..=MOST_HANGERS as f64).contains(&n) => Some(n as usize),
        Some(n) => return Err(bad(c, format!("`count` is a whole number from 1 to {MOST_HANGERS}, not {n}"))),
    };
    let spacing = match num(c, p, "spacing")? {
        Some(v) if v < 10.0 => return Err(bad(c, format!("`spacing` is 10 mm or more, not {v}"))),
        v => v,
    };
    let at = if absent(p.get("at")) { None } else { Some(points(c, p, "at")?) };
    if [at.is_some(), count.is_some(), spacing.is_some()].into_iter().filter(|x| *x).count() > 1 {
        return Err(bad(c, "give one of `at`, `count` and `spacing`: each says where the hangers go"));
    }
    // Where on each host, before anything is made.
    let mut places: Vec<(Guid, [f64; 2])> = Vec::new();
    for id in &hosts {
        let g = m.guid(*id);
        if let Some(why) = m.hanger_refusal(g) {
            return Err(bad(c, why));
        }
        let e = m.elements.get(*id).ok_or_else(|| bad(c, format!("no element {id}")))?;
        let run = m.run_geom(e);
        let corners = if run.is_none() { m.hanger_corners(g) } else { Vec::new() };
        if run.is_none() && corners.is_empty() {
            return Err(bad(c, format!("component {id} has no shape to hang")));
        }
        match (&at, &run) {
            (Some(pts), _) => {
                if places.len() + pts.len() > MOST_HANGERS {
                    return Err(bad(c, format!("that is more than {MOST_HANGERS} hangers: give fewer `ids`, or fewer points in `at`")));
                }
                for q in pts {
                    let here = m
                        .hanger_at(g, *q)
                        .ok_or_else(|| bad(c, format!("component {id} stands on edge: leave out `at`, and it hangs by its corners")))?;
                    // On a run, on its line; on a unit, at the point.
                    let here = match &run {
                        Some(r) if here[0] < -TOL || here[0] > r.plan_length() + TOL => {
                            return Err(bad(c, format!("[{}, {}] is off the end of {} {id}", q.0, q.1, e.category())));
                        }
                        Some(_) => [here[0], 0.0],
                        None => here,
                    };
                    places.push((g, here));
                }
            }
            (None, Some(r)) => {
                let along = crate::hangers::spread(r.plan_length(), count, spacing.map(|s| s.max(r.plan_length() / 1e6)));
                if places.len() + along.len() > MOST_HANGERS {
                    return Err(bad(c, format!("that is more than {MOST_HANGERS} hangers: give a wider `spacing`, or fewer `ids`")));
                }
                places.extend(along.into_iter().map(|x| (g, [(x * 1e3).round() / 1e3, 0.0])));
            }
            (None, None) => {
                if count.is_some() || spacing.is_some() {
                    return Err(bad(c, format!("component {id} hangs by its corners or `at` points: `count` and `spacing` are a run's")));
                }
                places.extend(corners.into_iter().map(|q| (g, q)));
            }
        }
    }
    if places.is_empty() || places.len() > MOST_HANGERS {
        return Err(bad(c, format!("1 to {MOST_HANGERS} hangers are made at once, not {}", places.len())));
    }
    let family = string(c, p, "family")?;
    if let Some(n) = &family {
        match m.families.get(n) {
            None => return Err(bad(c, format!("there's no family `{n}`"))),
            Some(f) if f.category != Category::Hanger => return Err(bad(c, format!("family `{n}` isn't of category hanger"))),
            Some(_) => {}
        }
    }
    let type_name = string(c, p, "type")?;
    let mut made = Vec::new();
    for (host, at) in places {
        // Under something with a flat bottom a trapeze, round a pipe a clevis, at a unit's corner a rod.
        let kind = match s.model.elements.get(host) {
            Some(e) => match s.model.run_geom(e) {
                Some(g) if g.round => "clevis",
                Some(_) => "trapeze",
                None => "rod",
            },
            None => "rod",
        };
        let family = match &family {
            Some(n) => n.clone(),
            None => starter(s, kind).map_err(|e| bad(c, e))?,
        };
        let m = s.model_mut();
        let f = m.families.get(&family);
        let type_name = match &type_name {
            Some(t) if f.is_some_and(|f| f.types.contains_key(t)) => t.clone(),
            Some(t) => return Err(bad(c, format!("family `{family}` has no type `{t}`"))),
            None => f.and_then(|f| f.types.keys().next().cloned()).unwrap_or_default(),
        };
        let level = m.elements.get(host).and_then(|e| m.level_of(e)).ok_or_else(|| bad(c, "what it holds is on no level"))?;
        made.push(m.insert(Element::Component(Component {
            adaptive: None,
            family,
            type_name,
            level,
            at: P2(0.0, 0.0),
            angle: 0.0,
            offset: 0.0,
            mirrored: false,
            tilt: None,
            params: BTreeMap::new(),
            host: None,
            panel: None,
            hangs: Some(crate::hangers::Hangs { host, at }),
            void_cuts: Vec::new(),
            top_level: None,
            top_offset: 0.0,
            face_paint: Vec::new(),
            fitting: None,
            in_box: None,
        })));
    }
    // Placed now, so the reply says what each hangs from; the engine keeps them so after every command.
    let hung = s.model.placed_hangers(&made);
    s.model_mut().settle(hung);
    let m = &s.model;
    let hangers: Vec<Value> = made
        .iter()
        .map(|id| {
            let rod = m.hanger_rod(*id);
            json!({"id": id, "support": m.hanger_support(*id), "rod_length": rod})
        })
        .collect();
    let mut out = json!({"ids": made, "hangers": hangers});
    let warnings = m.hanger_words(&made);
    if !warnings.is_empty() {
        out["warnings"] = json!(warnings);
    }
    Ok(out)
}
