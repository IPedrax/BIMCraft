//! The pipe layer's commands (R-7): `slope` re-grades connected pipes, and the plumbing sizing commands given a `system`
//! size its pipes on the model (`routing::sizing`), setting their sizes with `apply`.

use super::{R, Session, Value, absent, bad, choice, element_id, flag, ids_param, json, only, string, within};
use crate::model::Id;
use crate::routing::sizing::{self, Found, Start, Tree};

pub(super) fn slope(s: &mut Session, p: &Value) -> R {
    const C: &str = "slope";
    if !p.is_object() {
        return Err(bad(C, "params must be an object"));
    }
    only(C, p, &["ids", "percent", "from"])?;
    let ids = ids_param(C, &s.model, p)?;
    if ids.is_empty() {
        return Err(bad(C, "`ids` names the pipes to re-grade"));
    }
    if absent(p.get("percent")) {
        return Err(bad(C, "`percent` is the slope they fall at, in per cent (2 is 2 %; negative rises away from `from`)"));
    }
    let percent = within(C, p, "percent", 0.0, -100.0, 100.0)?;
    let from = if absent(p.get("from")) { None } else { Some(element_id(C, &s.model, &p["from"])?) };
    let (graded, missed) = crate::routing::slope::regrade(s.model_mut(), &ids, percent, from).map_err(|e| bad(C, e))?;
    let warnings = crate::routing::slope::below_least(&s.model, &graded);
    Ok(json!({"graded": graded, "not_reached": missed, "warnings": warnings}))
}

/// The tree a sizing command's `system` and `from` say, started at its lowest or highest open end.
fn tree_of(c: &str, s: &Session, p: &Value, key: &str, from_key: &str, start: Start) -> Result<(String, Tree), String> {
    let m = &s.model;
    let system = string(c, p, key)?.ok_or_else(|| bad(c, format!("`{key}` names the pipe system")))?;
    let net = sizing::network(m).map_err(|e| bad(c, e))?;
    let from = if absent(p.get(from_key)) {
        None
    } else {
        let id = element_id(c, m, &p[from_key])?;
        Some(sizing::node_of(m, &net, id, &system).map_err(|e| bad(c, e))?)
    };
    let t = sizing::tree(m, net, &system, from, start).map_err(|e| bad(c, e))?;
    Ok((system, t))
}

/// The reply of a sizing on a system, with what `apply` set.
fn reply(s: &mut Session, c: &str, p: &Value, system: &str, t: &Tree, found: Vec<Found>, warnings: Vec<String>) -> R {
    let apply = flag(c, p, "apply")?;
    let (applied, not_applied) = if apply { sizing::apply(s.model_mut(), &found) } else { (Vec::new(), Vec::new()) };
    let at = t.net.nodes.get(t.root).map(|n| n.at);
    Ok(json!({
        "system": system,
        "start": at,
        "pipes": found.into_iter().map(|f| Value::Object(f.reply)).collect::<Vec<_>>(),
        "applied": applied,
        "not_applied": not_applied,
        "warnings": warnings,
    }))
}

pub(super) fn water(s: &mut Session, p: &Value) -> R {
    const C: &str = "water_size";
    only(C, p, &["system", "from", "method", "pressure", "apply"])?;
    let rules = s.model.rules::<crate::water::WaterRules>();
    let segment = crate::water::segment(&s.model, &rules).map_err(|e| bad(C, e))?;
    let said = choice(C, p, "method", &["weights", "sum"], "weights")?;
    let method = crate::water::Method::parse(if absent(p.get("method")) { rules.flow_method.as_str() } else { said })
        .unwrap_or(crate::water::Method::Weights);
    let pressure = if absent(p.get("pressure")) { None } else { Some(within(C, p, "pressure", 0.0, 0.0, 1.0e5)?) };
    let (system, t) = tree_of(C, s, p, "system", "from", Start::Highest)?;
    let water = sizing::Water { method, pressure, rules: &rules, fallback: &segment };
    let (found, critical, warnings) = water.size(&s.model, &t);
    let mut out = reply(s, C, p, &system, &t, found, warnings)?;
    out["critical"] = critical;
    Ok(out)
}

pub(super) fn drain(s: &mut Session, p: &Value) -> R {
    const C: &str = "drain_size";
    only(C, p, &["system", "from", "floors", "apply"])?;
    let rules = s.model.rules::<crate::drainage::DrainageRules>();
    let floors = if absent(p.get("floors")) { None } else { Some(within(C, p, "floors", 1.0, 1.0, 1000.0)?.round() as u32) };
    let (system, t) = tree_of(C, s, p, "system", "from", Start::Lowest)?;
    let (found, _, warnings) = sizing::Drain { rules: &rules, floors }.size(&s.model, &t);
    reply(s, C, p, &system, &t, found, warnings)
}

pub(super) fn vent(s: &mut Session, p: &Value) -> R {
    const C: &str = "vent_size";
    only(C, p, &["system", "from", "drain", "drain_from", "floors", "apply"])?;
    let rules = s.model.rules::<crate::drainage::DrainageRules>();
    let (system, vent) = tree_of(C, s, p, "system", "from", Start::Highest)?;
    let drain_name = match string(C, p, "drain")? {
        Some(d) => d,
        None => drain_meeting(s, &vent, &system).map_err(|e| bad(C, e))?,
    };
    let mut q = p.clone();
    q["system"] = json!(drain_name);
    if let Some(f) = p.get("drain_from") {
        q["from"] = f.clone();
    } else if let Some(o) = q.as_object_mut() {
        o.remove("from");
    }
    let (_, drain) = tree_of(C, s, &q, "system", "from", Start::Lowest)?;
    let floors = if absent(p.get("floors")) { None } else { Some(within(C, p, "floors", 1.0, 1.0, 1000.0)?.round() as u32) };
    let (drained, loads, mut warnings) = sizing::Drain { rules: &rules, floors }.size(&s.model, &drain);
    let dns: std::collections::BTreeMap<Id, f64> = drained.iter().filter_map(|f| f.dn.map(|d| (f.id, d))).collect();
    let (found, more) = sizing::Vent { rules: &rules }.size(&s.model, &vent, &drain, &loads, &dns);
    warnings.extend(more);
    let mut out = reply(s, C, p, &system, &vent, found, warnings)?;
    out["drain"] = json!(drain_name);
    Ok(out)
}

/// The drain system a vent's pipes meet: the only waste system among the pipes at its nodes.
fn drain_meeting(s: &Session, vent: &Tree, system: &str) -> Result<String, String> {
    let m = &s.model;
    let systems = m.systems(crate::routing::Carrier::Pipe);
    let mut found = std::collections::BTreeSet::new();
    for &n in &vent.order {
        for j in &vent.net.nodes[n].joints {
            let run = match j {
                crate::routing::graph::Joint::RunEnd { run, .. } | crate::routing::graph::Joint::RunSide { run } => *run,
                _ => continue,
            };
            let Some(r) = m.elements.get(run).and_then(|e| e.run()) else { continue };
            let own = m.run_system("pipe", r);
            if own != system && systems.get(own).is_some_and(|d| d.classification == "waste") {
                found.insert(own.to_string());
            }
        }
    }
    match found.len() {
        1 => Ok(found.into_iter().next().unwrap_or_default()),
        0 => Err(format!("no drain meets vent system `{system}`: name the drain it vents with `drain`")),
        _ => Err(format!(
            "vent system `{system}` meets drains of {}: name the one it vents with `drain`",
            found.into_iter().collect::<Vec<_>>().join(", ")
        )),
    }
}

pub(super) fn storm(s: &mut Session, p: &Value) -> R {
    const C: &str = "storm_size";
    only(C, p, &["system", "from", "area", "flow", "rainfall", "gutter", "outlet", "material", "apply"])?;
    let rules = s.model.rules::<crate::storm::StormRules>();
    let per_drain = if !absent(p.get("flow")) {
        if !absent(p.get("area")) || !absent(p.get("rainfall")) {
            return Err(bad(C, "`flow` (L/min a drain) and `area` with `rainfall` are two ways to give the flow: give one"));
        }
        within(C, p, "flow", 0.0, f64::MIN_POSITIVE, 1.0e9)?
    } else {
        let area = within(C, p, "area", 0.0, 0.0, 1.0e7)?;
        if area <= 0.0 {
            return Err(bad(C, "`area` (m² of roof each roof drain takes) or `flow` (L/min each) is required"));
        }
        let site = s.model.codes.site.rain_intensity.filter(|r| *r > 0.0);
        let rain = if !absent(p.get("rainfall")) {
            within(C, p, "rainfall", rules.default_rain, f64::MIN_POSITIVE, 1000.0)?
        } else if let Some(r) = site {
            r
        } else if area > rules.default_rain_max_area {
            return Err(bad(
                C,
                format!(
                    "`rainfall` (mm/h) is required above {} m² a drain, or the project's Site and Climate",
                    rules.default_rain_max_area
                ),
            ));
        } else {
            rules.default_rain
        };
        crate::storm::design_flow(rain, area)
    };
    let outlet = crate::storm::Outlet::parse(choice(C, p, "outlet", &["edge", "funnel"], "edge")?).unwrap_or(crate::storm::Outlet::Edge);
    let [lo, hi] = rules.depth_range;
    let gutter = within(C, p, "gutter", lo, lo, hi)?;
    let materials: Vec<&str> = rules.roughness.iter().map(|r| r.material.as_str()).collect();
    let material = string(C, p, "material")?.unwrap_or_else(|| materials.first().map_or_else(String::new, |m| m.to_string()));
    let n = rules.n(&material).ok_or_else(|| bad(C, format!("`material` is one of {}", materials.join(", "))))?;
    let (system, t) = tree_of(C, s, p, "system", "from", Start::Lowest)?;
    let (found, warnings) = sizing::Storm { rules: &rules, per_drain, n, outlet, gutter }.size(&s.model, &t);
    let mut out = reply(s, C, p, &system, &t, found, warnings)?;
    out["flow_per_drain_lpm"] = json!((per_drain * 100.0).round() / 100.0);
    out["gutter_mm"] = json!(gutter);
    Ok(out)
}
