//! The `connection` command, and what `type {category: connection}` reads.

use serde_json::{Value, json};

use super::{Connection, ConnectionKind, ConnectionType, End, Side, at_end, extension, joint, nearer, shape};
use crate::commands::{bad, element_id, num, only, string};
use crate::engine::Session;
use crate::geom::P2;
use crate::ids::Id;
use crate::model::{Element, Model};

type R = Result<Value, String>;

/// Connection: a plate or angles with their bolts where a beam meets its support, or at a column's top or foot.
pub(crate) fn connection(s: &mut Session, p: &Value) -> R {
    let c = "connection";
    only(c, p, &["kind", "type", "member", "support", "end", "side", "gap"])?;
    let kind = kind_param(c, p)?;
    let type_name = match (string(c, p, "type")?, kind) {
        (Some(name), _) => name,
        (None, Some(kind)) => type_for(s, kind),
        (None, None) => return Err(bad(c, format!("`kind` ({}) or `type`, a connection type, is required", words()))),
    };
    // A starter asked for by its name, before the project has it.
    if !s.model.types.connection.contains_key(&type_name)
        && let Some(kind) = ConnectionKind::ALL.into_iter().find(|k| k.starter() == type_name)
    {
        type_for(s, kind);
    }
    let m = &s.model;
    let Some(t) = m.types.connection.get(&type_name) else {
        let names: Vec<&str> = m.types.connection.keys().map(String::as_str).collect();
        return Err(bad(
            c,
            format!(
                "there's no connection type `{type_name}` (there are: {}); give `kind` for one of the usual sizes, or make it with `type`",
                names.join(", ")
            ),
        ));
    };
    if kind.is_some_and(|k| k != t.kind) {
        return Err(bad(
            c,
            format!("connection type `{type_name}` is a {}, not a {}", t.kind.word(), kind.map_or("", ConnectionKind::word)),
        ));
    }
    let kind = t.kind;
    let member = element_id(c, m, p.get("member").unwrap_or(&Value::Null))
        .map_err(|e| format!("{e} (`member`: the beam or the structural column to connect)"))?;
    let support = match p.get("support").filter(|v| !v.is_null()) {
        Some(v) => Some(element_id(c, m, v)?),
        None => None,
    };
    // A cap plate said nothing of what is on it is under the beam that rests there, if one does.
    let support = support.or_else(|| {
        let looks = kind == ConnectionKind::CapPlate && p.get("support").is_none();
        looks.then(|| super::resting(m, member, &type_name)).flatten()
    });
    let end = match string(c, p, "end")?.as_deref() {
        Some("start") => Some(End::Start),
        Some("end") => Some(End::End),
        Some("base") => Some(End::Base),
        Some("top") => Some(End::Top),
        Some(other) => return Err(bad(c, format!("`end` is start or end of a beam, base or top of a column, not `{other}`"))),
        None => None,
    };
    let side = match string(c, p, "side")?.as_deref() {
        None | Some("left") => Side::Left,
        Some("right") => Side::Right,
        Some(other) => return Err(bad(c, format!("`side` is left or right of the beam's web, looking from its start, not `{other}`"))),
    };
    let mut made = Connection {
        type_name,
        member: m.guid(member),
        end: end.unwrap_or(match kind {
            ConnectionKind::BasePlate => End::Base,
            ConnectionKind::CapPlate => End::Top,
            _ => End::Start,
        }),
        support: support.map(|id| m.guid(id)),
        side,
        gap: None,
        params: Default::default(),
    };
    super::check(m, &made, "it").map_err(|e| bad(c, e))?;
    if !kind.on_column() && end.is_none() {
        made.end = end_on(m, &made, member, support);
    }
    if let Some(other) = at_end(m, made.member, made.end, None) {
        return Err(bad(c, format!("connection {other} is already at that end of {member}; delete it first, or `modify` its type")));
    }
    // What is asked, null for none; else a beam's end on a column is held off it, unless it was set by hand.
    let j = if kind.on_column() { None } else { Some(joint(m, &made).map_err(|e| bad(c, e))?) };
    made.gap = match p.get("gap") {
        Some(Value::Null) => None,
        Some(_) => num(c, p, "gap")?,
        None => j
            .filter(|j| j.extension == 0.0 && matches!(support.and_then(|id| m.elements.get(id)), Some(Element::StructuralColumn(_))))
            .map(|_| m.rules::<super::SteelConnections>().beam_gap),
    };
    super::check(m, &made, "it").map_err(|e| bad(c, e))?;
    if let Some((beam, to)) = extension(m, &made).map_err(|e| bad(c, e))? {
        super::ungrouped(m, beam).map_err(|e| bad(c, e))?;
        super::extend(s.model_mut(), beam, made.end, to);
    }
    let worked = shape(&s.model, &made).map_err(|e| bad(c, e))?;
    let (gap, end) = (made.gap, made.end);
    let id = s.model_mut().insert(Element::Connection(made));
    Ok(json!({
        "id": id, "kind": kind.word(), "member": member, "end": end, "support": support, "gap": gap,
        "parts": worked.parts.len(), "bolts": worked.bolts(), "weight_kg": hundredth(worked.weight()),
    }))
}

fn hundredth(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn words() -> String {
    ConnectionKind::ALL.map(ConnectionKind::word).join(", ")
}

fn kind_param(c: &str, p: &Value) -> Result<Option<ConnectionKind>, String> {
    match string(c, p, "kind")? {
        None => Ok(None),
        Some(k) => ConnectionKind::parse(&k).map(Some).ok_or_else(|| bad(c, format!("`kind` is one of {}, not `{k}`", words()))),
    }
}

/// The project's type of `kind`: its starter, else its first, else the starter made now, in the structural code's sizes.
fn type_for(s: &mut Session, kind: ConnectionKind) -> String {
    let have = &s.model.types.connection;
    if have.get(kind.starter()).is_some_and(|t| t.kind == kind) {
        return kind.starter().to_string();
    }
    if let Some((name, _)) = have.iter().find(|(_, t)| t.kind == kind) {
        return name.clone();
    }
    let mut t = s.model.rules::<super::SteelConnections>().starter(kind);
    let steel = s.model.language.word("Steel");
    if s.model.materials.contains_key(steel) {
        t.material = steel.to_string();
    }
    let mut name = kind.starter().to_string();
    // The name of a type of another kind.
    while s.model.types.connection.contains_key(&name) {
        name.push_str(" 2");
    }
    s.model_mut().types.connection.insert(name.clone(), t);
    name
}

/// The end of beam `member` that meets `support`: the one a connection works out at, else the nearer.
fn end_on(m: &Model, c: &Connection, member: Id, support: Option<Id>) -> End {
    let at = |end| Connection { end, ..c.clone() };
    let near = match (m.elements.get(member).and_then(|e| m.run_geom(e)), support.and_then(|id| m.elements.get(id))) {
        (Some(g), Some(Element::StructuralColumn(col))) => nearer(&g, col.at),
        (Some(g), Some(on)) => m.run_geom(on).map_or(End::Start, |o| {
            let away = |p: [f64; 3]| crate::geom::dist_to_segment(P2(p[0], p[1]), P2(o.a[0], o.a[1]), P2(o.b[0], o.b[1]));
            if away(g.a) <= away(g.b) { End::Start } else { End::End }
        }),
        _ => End::Start,
    };
    let other = if near == End::Start { End::End } else { End::Start };
    if joint(m, &at(near)).is_err() && joint(m, &at(other)).is_ok() { other } else { near }
}

/// `type {category: connection}`: a new type from its kind's usual sizes, or `name`'s changed.
pub(crate) fn type_from(s: &Model, c: &str, p: &Value, old: Option<ConnectionType>) -> Result<ConnectionType, String> {
    let kind = kind_param(c, p)?;
    let mut t = match (old, kind) {
        (Some(t), None) => t,
        (Some(t), Some(k)) if t.kind == k => t,
        (Some(t), Some(k)) => {
            return Err(bad(c, format!("it is a {} type; make a type of another name for a {}", t.kind.word(), k.word())));
        }
        (None, Some(k)) => s.rules::<super::SteelConnections>().starter(k),
        (None, None) => return Err(bad(c, format!("`kind` is required for a new connection type: {}", words()))),
    };
    for (key, slot) in [
        ("thickness", &mut t.thickness),
        ("leg", &mut t.leg),
        ("width", &mut t.width),
        ("depth", &mut t.depth),
        ("overhang", &mut t.overhang),
        ("bolt", &mut t.bolt),
        ("pitch", &mut t.pitch),
        ("edge", &mut t.edge),
        ("embed", &mut t.embed),
    ] {
        if let Some(v) = num(c, p, key)? {
            *slot = v;
        }
    }
    for (key, slot) in [("rows", &mut t.rows), ("columns", &mut t.columns)] {
        if let Some(v) = num(c, p, key)? {
            if v.fract() != 0.0 || !(0.0..=f64::from(super::MAX_BOLTS)).contains(&v) {
                return Err(bad(c, format!("`{key}` is a whole number of bolts, 0 (worked out) to {}, not {v}", super::MAX_BOLTS)));
            }
            *slot = v as u32;
        }
    }
    if let Some(v) = string(c, p, "material")? {
        t.material = v;
    }
    Ok(t)
}

/// What `elements` says of a connection beside its fields.
pub(crate) fn said(m: &Model, x: &Connection) -> Vec<(&'static str, Value)> {
    let kind = m.types.connection.get(&x.type_name).map(|t| t.kind.word());
    let mut out = vec![("kind", json!(kind))];
    match shape(m, x) {
        Ok(w) => out.extend([
            ("bolts", json!(w.bolts())),
            ("weight_kg", json!(hundredth(w.weight()))),
            (
                "parts",
                json!(
                    w.parts
                        .iter()
                        .map(|p| {
                            let mut o = json!({"key": p.key, "part": format!("{:?}", p.kind).to_lowercase()});
                            if p.length > 0.0 {
                                o["length"] = json!(hundredth(p.length));
                            }
                            if p.diameter > 0.0 {
                                o["diameter"] = json!(p.diameter);
                            }
                            o
                        })
                        .collect::<Vec<_>>()
                ),
            ),
        ]),
        Err(why) => out.push(("note", json!(why))),
    }
    out
}
