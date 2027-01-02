//! `connect` (Revit's Connect Into): a component's connector joined to a run by new runs of the run's type, a drop or a rise
//! and a straight run onto its side, which the solver step after the command fits with an elbow and a tee (or a tap). The
//! shortest legal path round obstacles is `route`'s (R-8); this is the straight one.

use super::{R, Session, Value, absent, bad, element_id, json, only};
use crate::model::{Element, Id, Justify, Run, TOL};
use crate::routing::{Carrier, Size, preference};
use crate::view3d::P3;

/// How far from either end of the run a branch may land on its side: a fitting's room, at least, so its tee fits.
fn margin(len: f64, width: f64) -> f64 {
    (2.0 * width).min(len / 2.0)
}

pub(super) fn connect(s: &mut Session, p: &Value) -> R {
    const C: &str = "connect";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(C, p, &["from", "to", "size"])?;
    let m = &s.model;
    let from = p.get("from").filter(|v| v.is_object()).ok_or_else(|| bad(C, "`from` is {id, connector?}: the component to join"))?;
    only(C, from, &["id", "connector"]).map_err(|e| bad(C, format!("`from`: {e}")))?;
    let to = p.get("to").filter(|v| v.is_object()).ok_or_else(|| bad(C, "`to` is {id}: the run to join it into"))?;
    only(C, to, &["id"]).map_err(|e| bad(C, format!("`to`: {e}")))?;
    let comp = element_id(C, m, &from["id"])?;
    let target = element_id(C, m, &to["id"])?;
    let Some(Element::Component(c)) = m.elements.get(comp) else {
        return Err(bad(C, format!("{comp} is no component: `from` names a fixture or equipment with a connector")));
    };
    let Some(te) = m.elements.get(target) else { return Err(bad(C, format!("no element {target}"))) };
    let Some((carrier, run)) = preference::routed(te) else {
        return Err(bad(C, format!("{target} is no pipe, duct, cable tray or conduit: `to` names the run to join into")));
    };
    let run = run.clone();
    let system = m.system_of(te).to_string();
    let placed = m.component_connectors(c);
    let domain = (!system.is_empty()).then(|| m.systems(carrier).get(&system).map(|s| s.classification.clone())).flatten();
    // Its connectors of the run's carrier, by their place among the family's.
    let mine: Vec<(usize, &crate::family::PlacedConnector)> =
        placed.iter().enumerate().filter(|(_, (v, at, d))| v.kind.carrier() == Some(carrier) && at.is_some() && d.is_some()).collect();
    let k = match from.get("connector").filter(|v| !absent(Some(*v))) {
        None => mine
            .iter()
            .find(|(_, (v, ..))| domain.as_deref().is_some_and(|d| v.domain.is_some_and(|x| x.word() == d)))
            .or_else(|| mine.first())
            .map(|(k, _)| *k)
            .ok_or_else(|| bad(C, format!("component {comp} has no {} connector", carrier.noun())))?,
        Some(v) => {
            let k = v
                .as_u64()
                .and_then(|k| usize::try_from(k).ok())
                .ok_or_else(|| bad(C, "`from.connector` is a connector's place among the family's, from 0"))?;
            if !mine.iter().any(|(i, _)| *i == k) {
                let have: Vec<String> = mine.iter().map(|(i, _)| i.to_string()).collect();
                return Err(bad(
                    C,
                    format!("connector {k} of component {comp} is no {} connector: it has {}", carrier.noun(), have.join(", ")),
                ));
            }
            k
        }
    };
    let (cv, at, dir) = &placed[k];
    let (Some(at), Some(dir)) = (*at, *dir) else { return Err(bad(C, "the connector has no place")) };
    let geom = m.run_geom(te).ok_or_else(|| bad(C, format!("run {target} has no line")))?;
    let (a, b) = (geom.a, geom.b);
    let plan: P3 = [b[0] - a[0], b[1] - a[1], 0.0];
    let len2 = plan[0] * plan[0] + plan[1] * plan[1];
    if len2 <= TOL * TOL {
        return Err(bad(C, format!("run {target} stands upright: join into a run that lies along the plan")));
    }
    let len = len2.sqrt();
    let t = ((at[0] - a[0]) * plan[0] + (at[1] - a[1]) * plan[1]) / len2 * len;
    let room = margin(len, geom.width.max(geom.depth));
    let t = t.clamp(room, len - room) / len;
    let foot: P3 = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    // Down (or up) first where the connector faces up or down; along first where it faces sideways.
    let n = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    let upright = n > 0.0 && (dir[2] / n).abs() >= 0.7;
    let bend = if upright { [at[0], at[1], foot[2]] } else { [foot[0], foot[1], at[2]] };
    let mut pts = vec![at];
    for q in [bend, foot] {
        if pts.last().is_some_and(|l| crate::routing::fitting::dist(*l, q) > TOL) {
            pts.push(q);
        }
    }
    if pts.len() < 2 {
        return Err(bad(C, format!("the connector already stands on run {target}")));
    }
    let level = c.level;
    // Its size: as asked, else the connector's where the run's type lists it, else the run's.
    // The runs it makes are of the target's category (an irrigation pipe's, into one).
    let cat = te.category();
    let ts = m.types.runs.get(cat).and_then(|ts| ts.get(&run.type_name));
    let Some(t) = ts else { return Err(bad(C, format!("no {cat} type `{}`", run.type_name))) };
    let size = match p.get("size").filter(|v| !absent(Some(*v))) {
        None => cv
            .size
            .map(|dn| Size::Round { dn })
            .filter(|sz| preference::check_size(m, cat, &run.type_name, t, sz).is_ok() && t.routing.is_some())
            .or(run.size),
        Some(v) => {
            let sz = Size::parse(v).map_err(|e| bad(C, e))?;
            preference::check_size(m, cat, &run.type_name, t, &sz).map_err(|e| bad(C, e))?;
            Some(sz)
        }
    };
    // Round what stands in the way where `route` finds a way; straight where it finds none.
    if let Some(routed) = super::route::connect_path(s, (comp, at, dir, level), target, &run, size, carrier) {
        pts = routed;
    }
    let m = &s.model;
    let base = m.elevation(run.level);
    let made: Vec<Element> = pts
        .windows(2)
        .filter_map(|w| {
            let [u, q] = [w[0], w[1]];
            let (zu, zq) = (u[2] - base, q[2] - base);
            Element::of_run(
                cat,
                Run {
                    size,
                    roll: 0.0,
                    slope_arrow: true,
                    follow: None,
                    drip: None,
                    imported: None,
                    type_name: run.type_name.clone(),
                    level: run.level,
                    start: crate::geom::P2(u[0], u[1]),
                    end: crate::geom::P2(q[0], q[1]),
                    offset: zu,
                    end_offset: ((zq - zu).abs() > 1e-6).then_some(zq),
                    justify: Justify::Centre,
                    join: true,
                    system: run.system.clone(),
                    params: Default::default(),
                    compositions: Vec::new(),
                    curb: None,
                    start_extension: 0.0,
                    end_extension: 0.0,
                    segment: None,
                    curve: Default::default(),
                },
            )
        })
        .collect();
    let mm = s.model_mut();
    let ids: Vec<Id> = made.into_iter().map(|e| mm.insert(e)).collect();
    Ok(json!({"ids": ids, "connector": k, "carrier": Carrier::category(carrier)}))
}
