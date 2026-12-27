//! A connector selected, as Revit's Connector Element shows it (egui's `editor/connectors.rs`): Identity Data (its name), what it carries
//! (a pipe's Mechanical rows, another's System: the system, a pipe's domain, a pipe's, data's or earthing's flow and size), Constraints
//! (its place and the way it faces, in the family's axes: x along it, y to its left, z up from its base) and, for a device, Electrical
//! (poles, voltage, load, power factor, classification). The numbers are boxes that take a number or a formula over the family's
//! parameters. The `family` command has no patch for one connector, so an edit gives the list again, each connector with its id and
//! GUID, which `keep_parts` leaves as they are.

use bimcraft_core::family::{Connector, ConnectorKind, ConnectorSystem, Domain, Expr, Flow, Load};
use serde_json::{Value, json};

use super::num::{MAX_TYPED, expr_text, free, split_top};
use super::{Ctx, Edit, Field, Group, Panel, Row, stale};
use crate::lang::{t, tf};

/// The domains a connector of `kind` may carry, none first: a fitting's or an accessory's takes its pipe's.
fn domains(kind: ConnectorKind) -> Vec<Option<Domain>> {
    std::iter::once(None).chain(Domain::of(kind).iter().copied().map(Some)).collect()
}

const FLOWS: [Flow; 3] = [Flow::In, Flow::Out, Flow::Both];

/// A word of the file's for an enum: `pipe`, `waste`, `power-balanced`.
fn word(v: Value) -> String {
    v.as_str().map(str::to_string).unwrap_or_default()
}

/// What a connector's kind is called, as Create > Connectors and Properties' selector name it.
pub fn kind_name(kind: ConnectorKind) -> &'static str {
    match kind {
        ConnectorKind::Pipe => "Pipe Connector",
        ConnectorKind::Power => "Power Connector",
        ConnectorKind::Switch => "Switch Connector",
        ConnectorKind::Data => "Data Connector",
        ConnectorKind::Earthing => "Earthing Connector",
        ConnectorKind::Duct => "Duct Connector",
        ConnectorKind::Tray => "Cable Tray Connector",
        ConnectorKind::Conduit => "Conduit Connector",
    }
}

/// A rectangular or an oval duct's or tray's section: `rect 400 × 200`.
fn section(c: &Connector) -> Option<String> {
    Some(format!("{} {} × {}", word(json!(c.shape?)), expr_text(c.width.as_ref()?), expr_text(c.depth.as_ref()?)))
}

/// A connector in a line, as the browser lists it: what it is, what it carries, and where it is and faces in the family's axes.
pub fn describe(c: &Connector) -> String {
    let xyz = |p: &[Expr; 3]| format!("({}, {}, {})", expr_text(&p[0]), expr_text(&p[1]), expr_text(&p[2]));
    let mut parts = vec![word(json!(c.kind))];
    if !c.name.is_empty() {
        parts.insert(0, c.name.clone());
    }
    if let Some(s) = c.system {
        parts.push(word(json!(s)));
    }
    if let Some(d) = c.domain {
        parts.push(word(json!(d)));
    }
    if c.flow != Flow::Both {
        parts.push(word(json!(c.flow)));
    }
    if let Some(e) = &c.size {
        parts.push(format!("{} {}", t("Size"), expr_text(e)));
    }
    parts.extend(section(c));
    if let Some(p) = &c.at {
        parts.push(format!("{} {}", t("at"), xyz(p)));
    }
    if let Some(p) = &c.direction {
        parts.push(format!("{} {}", t("facing"), xyz(p)));
    }
    parts.join(" · ")
}

fn load_text(load: &Load) -> String {
    match load {
        Load::One(e) => expr_text(e),
        Load::PerPhase(v) => v.iter().map(expr_text).collect::<Vec<_>>().join(", "),
    }
}

pub fn panel(ctx: &Ctx, i: usize) -> Option<Panel> {
    let c = ctx.family.connectors.get(i)?;
    let kind = c.kind;
    let xyz = |p: &Option<[Expr; 3]>, k: usize| p.as_ref().and_then(|p| p.get(k)).map(expr_text).unwrap_or_default();
    let identity = vec![Row::text(Field::ConnectorName, "Name", c.name.clone())];
    let mut carries = vec![Row::read("Kind", t(kind_name(kind)).to_string())];
    match kind {
        ConnectorKind::Power => {
            let now = usize::from(c.system == Some(ConnectorSystem::PowerUnbalanced));
            let options = vec![word(json!(ConnectorSystem::PowerBalanced)), word(json!(ConnectorSystem::PowerUnbalanced))];
            carries.push(Row::choice(Field::ConnectorSystem, "System", Some(now), options));
        }
        _ if kind.routed() => {
            let all = domains(kind);
            let now = all.iter().position(|d| *d == c.domain);
            let options = all.iter().map(|d| d.map_or_else(|| t("(none)").to_string(), |d| word(json!(d)))).collect();
            carries.push(Row::choice(Field::ConnectorDomain, "Domain", now, options));
        }
        _ => {}
    }
    if !kind.electrical() {
        let now = FLOWS.iter().position(|f| *f == c.flow);
        carries.push(Row::choice(Field::ConnectorFlow, "Flow", now, FLOWS.iter().map(|f| word(json!(f))).collect()));
        match section(c) {
            Some(section) => carries.push(Row::read("Size", section)),
            None => carries.push(Row::text(Field::ConnectorSize, "Size", c.size.as_ref().map(expr_text).unwrap_or_default())),
        }
    }
    let mut constraints = Vec::new();
    for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        constraints.push(Row::text(Field::ConnectorAt(k), &format!("{} {axis}", t("Location")), xyz(&c.at, k)));
    }
    for (k, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        constraints.push(Row::text(Field::ConnectorDirection(k), &format!("{} {axis}", t("Direction")), xyz(&c.direction, k)));
    }
    let mut groups = vec![
        Group::new("Identity Data", identity),
        Group::new(if matches!(kind, ConnectorKind::Pipe | ConnectorKind::Duct) { "Mechanical" } else { "System" }, carries),
        Group::new("Constraints", constraints),
    ];
    if kind.electrical() {
        let poles = vec!["1".to_string(), "2".to_string(), "3".to_string()];
        let mut electrical = vec![
            Row::choice(Field::ConnectorPoles, "Number of Poles", usize::from(c.poles).checked_sub(1).filter(|p| *p < 3), poles),
            Row::text(Field::ConnectorVoltage, "Voltage", expr_text(&c.voltage)),
        ];
        if kind == ConnectorKind::Power {
            electrical.push(Row::text(Field::ConnectorLoad, "Apparent Load (VA)", load_text(&c.load_va)));
            electrical.push(Row::text(Field::ConnectorFactor, "Power Factor", expr_text(&c.power_factor)));
        }
        electrical.push(Row::text(Field::ConnectorClass, "Classification", c.classification.clone()));
        groups.push(Group::new("Electrical", electrical));
    }
    Some(Panel { heading: t(kind_name(kind)).to_string(), groups, notes: Vec::new() })
}

/// `p` with coordinate `k` set to `e`; where it had no place yet, the others are 0. A blank that leaves every coordinate 0 is no place.
fn with_axis(p: Option<[Expr; 3]>, k: usize, e: Expr, blank: bool) -> Result<Option<[Expr; 3]>, String> {
    let mut p = p.unwrap_or([Expr::Number(0.0), Expr::Number(0.0), Expr::Number(0.0)]);
    *p.get_mut(k).ok_or_else(stale)? = e;
    Ok(if blank && p.iter().all(|e| *e == Expr::Number(0.0)) { None } else { Some(p) })
}

/// The patch an edit of a connector's row makes: the connectors again, with that one changed.
pub fn patch(ctx: &Ctx, i: usize, field: &Field, edit: Edit) -> Result<Value, String> {
    if let Edit::Text(s) = edit
        && s.chars().count() > MAX_TYPED
    {
        return Err(tf("`{}` is too long", &["…"]));
    }
    let mut connectors = ctx.family.connectors.clone();
    let c = connectors.get_mut(i).ok_or_else(stale)?;
    match (field, edit) {
        (Field::ConnectorName, Edit::Text(s)) => c.name = s.trim().to_string(),
        (Field::ConnectorSystem, Edit::Choice(k)) => {
            c.system = Some(match k {
                0 => ConnectorSystem::PowerBalanced,
                1 => ConnectorSystem::PowerUnbalanced,
                _ => return Err(stale()),
            });
        }
        (Field::ConnectorDomain, Edit::Choice(k)) => c.domain = *domains(c.kind).get(k).ok_or_else(stale)?,
        (Field::ConnectorFlow, Edit::Choice(k)) => c.flow = *FLOWS.get(k).ok_or_else(stale)?,
        (Field::ConnectorSize, Edit::Text(s)) => c.size = if s.trim().is_empty() { None } else { Some(free(s)?) },
        (Field::ConnectorAt(k), Edit::Text(s)) => c.at = with_axis(c.at.take(), *k, free(s)?, s.trim().is_empty())?,
        (Field::ConnectorDirection(k), Edit::Text(s)) => c.direction = with_axis(c.direction.take(), *k, free(s)?, s.trim().is_empty())?,
        (Field::ConnectorPoles, Edit::Choice(k)) => c.poles = u8::try_from(k + 1).ok().filter(|p| (1..=3).contains(p)).ok_or_else(stale)?,
        (Field::ConnectorVoltage, Edit::Text(s)) => c.voltage = free(s)?,
        (Field::ConnectorLoad, Edit::Text(s)) => {
            let parts = split_top(s);
            c.load_va = if parts.len() > 1 {
                Load::PerPhase(parts.iter().map(|p| free(p)).collect::<Result<Vec<_>, _>>()?)
            } else {
                Load::One(free(s)?)
            };
        }
        (Field::ConnectorFactor, Edit::Text(s)) => c.power_factor = if s.trim().is_empty() { Expr::Number(1.0) } else { free(s)? },
        (Field::ConnectorClass, Edit::Text(s)) => c.classification = s.trim().to_string(),
        _ => return Err(stale()),
    }
    Ok(json!({"connectors": connectors}))
}
