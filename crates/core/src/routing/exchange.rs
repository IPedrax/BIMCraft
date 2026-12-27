//! What exchange (IFC, WP14) writes of routing and reads back: every port of the model (each routed run's two ends, as
//! it is drawn, cut back to its fittings, and each component's connector of a carrier), which ports are joined, and the
//! IFC4 words for a port's flow, system and kind.
//!
//! A port is IFC4's `IfcDistributionPort`, nested in its product (`IfcRelNests`); two joined are an `IfcRelConnectsPorts`
//! (ISO 16739, the ports template). The area: `docs/areas/routing.md` ("Exchange").

use super::Carrier;
use crate::family::Flow;
use crate::ids::Guid;
use crate::model::{Element, Id, Model};
use crate::view3d::{P3, unit};

/// The most ports a file's ports are worked out for: past it, none are written (a building of a million runs is no file's).
pub const MAX_PORTS: usize = 2_000_000;

/// A port of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    /// The run or the component it is of.
    pub owner: Id,
    /// Its level, which its place is written over.
    pub level: Guid,
    /// Its place, mm.
    pub at: P3,
    /// The way out of its owner, a unit vector.
    pub out: P3,
    pub carrier: Carrier,
    pub flow: Flow,
    /// What it carries (a system's classification, a connector's domain): `cold`, `supply_air`, `power`…; none, unknown.
    pub domain: Option<String>,
    /// Which of its owner's: a run's start 0 and end 1; a component's connector's place among its family's.
    pub index: usize,
}

/// The classification of run `r`'s system, of `carrier`'s systems in the codes; none where it names none of them.
fn classification(m: &Model, carrier: Carrier, system: &str) -> Option<String> {
    if system.is_empty() {
        return None;
    }
    m.systems(carrier).get(system).map(|s| s.classification.clone())
}

/// Every port of `m`, by owner in id order: a routed run's two ends where it is drawn (cut back to its fittings), facing out
/// along it, its start a sink and its end a source (the drawing's way is the flow's, a drain's downhill); a component's
/// connectors of a carrier where they stand, facing the way they face, with their flow and domain (a fitting's taking its
/// runs'). Empty past [`MAX_PORTS`].
pub fn ports(m: &Model) -> Vec<Port> {
    let mut out = Vec::new();
    for (&id, e) in m.elements.iter() {
        if out.len() > MAX_PORTS {
            return Vec::new();
        }
        if let Some((carrier, r)) = super::preference::routed(e) {
            let Some(g) = m.run_geom(e) else { continue };
            let (d, _) = super::fitting::drawn(m, id, &g);
            let course = crate::irrigation::follow::course(m, e).unwrap_or_else(|| vec![d.a, d.b]);
            let [back, along] = crate::irrigation::follow::ways(&course);
            if [back, along].iter().any(|w| !w.iter().all(|x| x.is_finite()) || *w == [0.0; 3]) {
                continue;
            }
            let domain = classification(m, carrier, m.system_of(e));
            out.push(Port { owner: id, level: r.level, at: d.a, out: back, carrier, flow: Flow::In, domain: domain.clone(), index: 0 });
            out.push(Port { owner: id, level: r.level, at: d.b, out: along, carrier, flow: Flow::Out, domain, index: 1 });
            continue;
        }
        let Element::Component(c) = e else { continue };
        // A fitting's connector carries what the run it joins carries.
        let joined = |k: usize| -> Option<String> {
            let g = c.fitting.as_ref()?.joins.get(k).copied().flatten()?;
            let e = m.elements.id(g).and_then(|id| m.elements.get(id))?;
            classification(m, super::preference::routed(e)?.0, m.system_of(e))
        };
        for (k, (v, at, dir)) in m.component_connectors(c).into_iter().enumerate() {
            let (Some(carrier), Some(at), Some(dir)) = (v.kind.carrier(), at, dir) else { continue };
            let domain = v.domain.filter(|d| *d != crate::family::Domain::Other).map(|d| d.word().to_string()).or_else(|| joined(k));
            out.push(Port { owner: id, level: c.level, at, out: unit(dir), carrier, flow: v.flow, domain, index: k });
        }
    }
    out
}

/// The cell of a point on a millimetre grid.
fn cell(p: P3) -> [i64; 3] {
    p.map(|x| if x.is_finite() { (x / crate::model::TOL).round() as i64 } else { i64::MAX })
}

/// Which ports of `ports` are joined, each pair once in order: those of one carrier and of other owners within the model's
/// tolerance (a fitting's connector and its run's cut end, two runs meeting at a mitre, a fixture's connector and the run
/// that ends on it). Where more than two meet, the first is joined to each of the rest.
pub fn joined(ports: &[Port]) -> Vec<(usize, usize)> {
    let mut by_cell: std::collections::HashMap<[i64; 3], Vec<usize>> = std::collections::HashMap::new();
    for (i, p) in ports.iter().enumerate() {
        by_cell.entry(cell(p.at)).or_default().push(i);
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (i, p) in ports.iter().enumerate() {
        if !seen.insert(i) {
            continue;
        }
        let [x, y, z] = cell(p.at);
        let mut near: Vec<usize> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &j in by_cell.get(&[x + dx, y + dy, z + dz]).into_iter().flatten() {
                        let q = &ports[j];
                        if j != i
                            && q.carrier == p.carrier
                            && q.owner != p.owner
                            && super::fitting::dist(q.at, p.at) <= crate::model::TOL
                            && !seen.contains(&j)
                        {
                            near.push(j);
                        }
                    }
                }
            }
        }
        near.sort_unstable();
        near.dedup();
        for j in near {
            seen.insert(j);
            out.push((i, j));
        }
    }
    out
}

/// IFC4's flow direction of a port (`IfcFlowDirectionEnum`).
pub fn ifc_flow(f: Flow) -> &'static str {
    match f {
        Flow::In => ".SINK.",
        Flow::Out => ".SOURCE.",
        Flow::Both => ".SOURCEANDSINK.",
    }
}

/// The flow a port of IFC4 direction `e` is; none for one it doesn't know.
pub fn flow_of_ifc(e: &str) -> Flow {
    match e.trim_matches('.') {
        "SINK" => Flow::In,
        "SOURCE" => Flow::Out,
        _ => Flow::Both,
    }
}

/// IFC4's kind of port of a carrier (`IfcDistributionPortTypeEnum`): a pipe's and a duct's their own, a tray's and a
/// conduit's a cable carrier's.
pub fn ifc_port_type(c: Carrier) -> &'static str {
    match c {
        Carrier::Pipe => ".PIPE.",
        Carrier::Duct => ".DUCT.",
        Carrier::CableTray | Carrier::Conduit => ".CABLECARRIER.",
    }
}

/// IFC4's system of what a port carries (`IfcDistributionSystemEnum`); `$` for none.
pub fn ifc_system(domain: Option<&str>) -> &'static str {
    match domain {
        Some("cold") => ".DOMESTICCOLDWATER.",
        Some("hot" | "recirculation") => ".DOMESTICHOTWATER.",
        Some("waste") => ".SEWAGE.",
        Some("vent") => ".VENT.",
        Some("storm") => ".STORMWATER.",
        Some("gas") => ".GAS.",
        Some("fire") => ".FIREPROTECTION.",
        Some("irrigation") => ".WATERSUPPLY.",
        Some("hydronic_supply" | "hydronic_return") => ".HEATING.",
        Some("supply_air" | "return_air" | "outside_air") => ".VENTILATION.",
        Some("exhaust_air") => ".EXHAUST.",
        Some("power" | "emergency") => ".ELECTRICAL.",
        Some("lighting") => ".LIGHTING.",
        Some("data") => ".DATA.",
        Some("control") => ".CONTROL.",
        Some(_) => ".USERDEFINED.",
        None => "$",
    }
}
