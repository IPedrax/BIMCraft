//! Stormwater on the site, asked for: `flow` (where the water runs), `catchments` (what ground drains to each outfall
//! and how much water that is) and `drainage_check` (ponding, water running at a wall, paving too flat to drain). The
//! following is [`crate::site::flow`]'s; the numbers are the building code's Stormwater Runoff
//! ([`crate::site::runoff`]) and Storm Drainage sections ([the site](../../../../docs/areas/site.md#stormwater)).

use serde_json::{Value, json};

use crate::commands::{absent, bad, choice, element_id, hundredth, m2, only, within};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_COORD, MAX_POINTS, Model};
use crate::site::flow::{self, Catch, Drain, End, Net, OutfallKind, SPACING};
use crate::site::runoff::{Pick, RunoffRules, Surface};

/// The surface a command asks about: `ids` when given (each a toposolid, a toposurface or a floor), and its drains.
fn asked(c: &str, m: &Model, p: &Value) -> Result<(std::sync::Arc<Net>, Vec<Drain>), String> {
    let ids: Option<Vec<Id>> = match p.get("ids") {
        v if absent(v) => None,
        Some(Value::Array(a)) if a.len() <= MAX_POINTS => Some(a.iter().map(|v| element_id(c, m, v)).collect::<Result<Vec<Id>, String>>()?),
        _ => return Err(bad(c, "`ids` is a list of toposolids, toposurfaces and floors")),
    };
    if let Some(id) = ids
        .iter()
        .flatten()
        .find(|id| !matches!(m.elements.get(**id), Some(Element::Toposolid(_) | Element::Toposurface(_) | Element::Floor(_))))
    {
        let what = m.elements.get(*id).map_or("nothing", Element::category);
        return Err(bad(c, format!("element {id} is a {what}: water is followed over toposolids, toposurfaces and floors")));
    }
    let net = Net::of(m, ids.as_deref()).map_err(|e| bad(c, e))?;
    if net.pieces.is_empty() {
        return Err(bad(
            c,
            "there is no ground to follow water over: make a toposolid (`toposolid`), bring in a toposurface, or mark a floor `exterior`",
        ));
    }
    let radius = match p.get("drain_radius") {
        v if absent(v) => None,
        _ => Some(within(c, p, "drain_radius", 0.0, 1.0, 100_000.0)?),
    };
    let drains = flow::drains(m, &net, radius);
    Ok((net, drains))
}

fn point(q: [f64; 3]) -> Value {
    json!([hundredth(q[0]), hundredth(q[1]), hundredth(q[2])])
}

fn kind(k: OutfallKind) -> &'static str {
    match k {
        OutfallKind::Drain(_) => "drain",
        OutfallKind::Sink => "sink",
        OutfallKind::Edge => "edge",
    }
}

/// `flow`.
pub fn flow(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "flow";
    only(c, p, &["ids", "spacing", "view", "drain_radius"])?;
    let m = &s.model;
    let (net, drains) = asked(c, m, p)?;
    let spacing = match (absent(p.get("spacing")), absent(p.get("view"))) {
        (false, _) => within(c, p, "spacing", 0.0, SPACING.0, SPACING.1)?,
        (true, false) => {
            let view = crate::commands::view_param(c, m, p, false)?;
            (flow::PAPER_SPACING * crate::graphics::scale_of(m, view)).clamp(SPACING.0, SPACING.1)
        }
        // 10 mm on paper at 1:200.
        (true, true) => flow::PAPER_SPACING * 200.0,
    };
    let (valleys, ridges, more) = net.lines();
    let (paths, used) = net.paths(&drains, spacing);
    let catch = net.catchments(&drains);
    let line = |(l, _): &flow::Edge| json!([point(l[0]), point(l[1])]);
    let sinks: Vec<Value> = catch
        .outfalls
        .iter()
        .filter(|o| o.kind == OutfallKind::Sink)
        .map(|o| {
            json!({
                "at": [hundredth(o.at.0), hundredth(o.at.1)],
                "z": hundredth(o.z),
                "area_m2": o.pond.map_or(0.0, |x| m2(x.area)),
                "depth": o.pond.map_or(0.0, |x| hundredth(x.depth)),
                "catchment_m2": m2(o.area),
            })
        })
        .collect();
    let outfalls: Vec<Value> = catch
        .outfalls
        .iter()
        .filter(|o| o.kind != OutfallKind::Sink)
        .map(|o| {
            let mut v = json!({"at": [hundredth(o.at.0), hundredth(o.at.1)], "z": hundredth(o.z), "kind": kind(o.kind)});
            if let OutfallKind::Drain(id) = o.kind {
                v["id"] = json!(id);
            }
            v
        })
        .collect();
    let ends = |e: &End| match e {
        End::Drain(_) => "drain",
        End::Sink | End::Flat(_) => "sink",
        End::Edge(..) | End::Rim => "edge",
        End::Lost => "lost",
    };
    Ok(json!({
        "pieces": net.pieces.len(),
        "spacing": hundredth(used),
        "sinks": sinks,
        "valleys": valleys.iter().map(line).collect::<Vec<_>>(),
        "ridges": ridges.iter().map(line).collect::<Vec<_>>(),
        "more_lines": more,
        "paths": paths.iter().map(|(l, _)| l.iter().map(|q| point(*q)).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "path_ends": paths.iter().map(|(_, e)| ends(e)).collect::<Vec<_>>(),
        "outfalls": outfalls,
        "drains": drains.iter().map(|d| d.id).collect::<Vec<_>>(),
    }))
}

/// The material on top of the element a piece is the top of, and whether it is a floor's (paving) or the ground's.
fn top_material(m: &Model, id: Id) -> (String, bool) {
    match m.elements.get(id) {
        Some(Element::Toposolid(t)) => {
            (m.type_layers("toposolid", &t.type_name).first().map(|l| l.material.clone()).unwrap_or_default(), false)
        }
        Some(Element::Toposurface(t)) => (t.material.clone(), false),
        Some(Element::Floor(f)) => (m.floor_layers_at(f, None).first().map(|l| l.material.clone()).unwrap_or_default(), true), // last phase
        _ => (String::new(), false),
    }
}

/// The kind of surface each piece of `net` is, by its element's top material and its own slope: its place among the
/// rules' surfaces.
pub fn surfaces<'r>(m: &Model, net: &Net, rules: &'r RunoffRules) -> Vec<Option<&'r Surface>> {
    let mut classes: std::collections::HashMap<Id, &str> = std::collections::HashMap::new();
    net.of
        .iter()
        .enumerate()
        .map(|(i, id)| {
            let class = *classes.entry(*id).or_insert_with(|| {
                let (material, floor) = top_material(m, *id);
                rules.class(m.language, &material, if floor { &rules.paving } else { &rules.ground })
            });
            rules.surface(class, net.plane(i as u32).g.length())
        })
        .collect()
}

fn pick(c: &str, p: &Value) -> Result<Pick, String> {
    Ok(match choice(c, p, "coefficient", &["low", "mid", "high"], "high")? {
        "low" => Pick::Low,
        "mid" => Pick::Mid,
        _ => Pick::High,
    })
}

/// Each outfall's catchment weighed: its area (m²) and its coefficient, by area.
fn weighed(net: &Net, catch: &Catch, surfaces: &[Option<&Surface>], pick: Pick) -> Vec<(f64, f64)> {
    catch
        .outfalls
        .iter()
        .map(|o| {
            let (mut area, mut run) = (0.0, 0.0);
            for p in &o.pieces {
                let a = net.area.get(*p as usize).copied().unwrap_or(0.0);
                area += a;
                run += a * surfaces.get(*p as usize).copied().flatten().map_or(0.0, |s| pick.of(s));
            }
            (m2(area), if area > 0.0 { run / area } else { 0.0 })
        })
        .collect()
}

/// `catchments`.
pub fn catchments(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "catchments";
    only(c, p, &["ids", "rainfall", "coefficient", "drain_radius"])?;
    let m = &s.model;
    let (net, drains) = asked(c, m, p)?;
    let rules = m.rules::<RunoffRules>();
    let storm = m.rules::<crate::storm::StormRules>();
    let pick = pick(c, p)?;
    let catch = net.catchments(&drains);
    let weighed = weighed(&net, &catch, &surfaces(m, &net, &rules), pick);
    let total: f64 = weighed.iter().map(|(a, _)| a).sum();
    // The rain: given, the project's site's, or the code's for a small area.
    let site = m.codes.site.rain_intensity.filter(|r| *r > 0.0);
    let (rain, from) = if !absent(p.get("rainfall")) {
        (within(c, p, "rainfall", 0.0, f64::MIN_POSITIVE, 1000.0)?, "given")
    } else if let Some(r) = site {
        (r, "site")
    } else if total > storm.default_rain_max_area {
        return Err(bad(
            c,
            format!(
                "`rainfall` (mm/h, for the place and the return period) is required for {total:.0} m² of ground, or the project's Site and Climate (`site_climate`): the code's {} mm/h is for up to {} m²",
                storm.default_rain, storm.default_rain_max_area
            ),
        ));
    } else {
        (storm.default_rain, "default")
    };
    let outfalls: Vec<Value> = catch
        .outfalls
        .iter()
        .zip(&weighed)
        .map(|(o, (area, cw))| {
            let flow = crate::site::runoff::rational(*cw, rain, *area);
            let mut v = json!({
                "at": [hundredth(o.at.0), hundredth(o.at.1)],
                "z": hundredth(o.z),
                "kind": kind(o.kind),
                "area_m2": hundredth(*area),
                "c_weighted": (cw * 1000.0).round() / 1000.0,
                "flow_l_min": hundredth(flow),
                "storm_size_hint": {"kind": "horizontal", "flow": hundredth(flow)},
            });
            if let OutfallKind::Drain(id) = o.kind {
                v["id"] = json!(id);
            }
            if let Some(pond) = o.pond {
                v["ponding_m2"] = json!(m2(pond.area));
            }
            v
        })
        .collect();
    let unassigned = catch.to.iter().filter(|t| t.is_none()).count();
    Ok(json!({
        "rainfall": rain,
        "rainfall_from": from,
        "coefficient": match pick { Pick::Low => "low", Pick::Mid => "mid", Pick::High => "high" },
        "area_m2": hundredth(total),
        "outfalls": outfalls,
        "pieces_unassigned": unassigned,
    }))
}

/// Where the segment from `a` to `b` first meets `ring`, as how far along it (0 to 1); none when it doesn't, or starts inside.
fn meets(a: P2, b: P2, ring: &[P2]) -> Option<f64> {
    let d = b - a;
    let n = ring.len();
    (0..n)
        .filter_map(|k| {
            let (p, q) = (ring.get(k).copied()?, ring.get((k + 1) % n).copied()?);
            let e = q - p;
            let den = d.cross(e);
            if den.abs() < 1.0e-12 {
                return None;
            }
            let (t, u) = ((p - a).cross(e) / den, (p - a).cross(d) / den);
            ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
        })
        .min_by(f64::total_cmp)
}

/// `drainage_check`.
pub fn drainage_check(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "drainage_check";
    only(c, p, &["ids", "tolerance_m2", "spacing", "reach", "drain_radius"])?;
    let m = &s.model;
    let (net, drains) = asked(c, m, p)?;
    let rules = m.rules::<RunoffRules>();
    let tolerance = within(c, p, "tolerance_m2", 0.0, 0.0, 1.0e9)?;
    let spacing = within(c, p, "spacing", flow::PAPER_SPACING * 200.0, SPACING.0, SPACING.1)?;
    let reach = within(c, p, "reach", 0.0, 0.0, MAX_COORD)?;
    let mut warnings: Vec<Value> = Vec::new();
    // Ponding: a low point no drain takes the water of.
    let catch = net.catchments(&drains);
    for o in catch.outfalls.iter().filter(|o| o.kind == OutfallKind::Sink) {
        let Some(pond) = o.pond.filter(|x| m2(x.area) > tolerance) else { continue };
        let ids: std::collections::BTreeSet<Id> = o.pieces.iter().filter_map(|p| net.of.get(*p as usize).copied()).collect();
        warnings.push(json!({
            "kind": "ponding",
            "at": [hundredth(o.at.0), hundredth(o.at.1)],
            "ids": ids,
            "area_m2": m2(pond.area),
            "depth": hundredth(pond.depth),
            "message": format!(
                "Water stands here over {:.2} m², up to {:.0} mm deep, before it spills: {:.1} m² of ground drains to this low point and no drain takes it. Put a drain there, or regrade so it falls away.",
                m2(pond.area), pond.depth, m2(o.area)
            ),
        }));
    }
    // Water running at a wall: a path from open ground that comes to a wall standing in the ground it runs on.
    let look = m.lookup();
    let covered: Vec<&[P2]> = m
        .elements
        .iter()
        .filter_map(|(_, e)| match e {
            Element::Floor(f) if !f.exterior => Some(f.boundary.as_slice()),
            _ => None,
        })
        .collect();
    let (paths, _) = net.paths(&drains, spacing);
    let mut hit: std::collections::BTreeMap<Id, (P2, usize)> = std::collections::BTreeMap::new();
    let mut outlines: std::collections::HashMap<Id, (Vec<P2>, f64, f64)> = std::collections::HashMap::new();
    for (line, _) in &paths {
        let Some(start) = line.first() else { continue };
        // Under the building the ground is dry.
        if covered.iter().any(|ring| geom::contains(ring, P2(start[0], start[1]))) {
            continue;
        }
        'path: for w in line.windows(2) {
            let (Some(a), Some(b)) = (w.first(), w.get(1)) else { continue };
            let (pa, pb) = (P2(a[0], a[1]), P2(b[0], b[1]));
            let around = [pa.0.min(pb.0), pa.1.min(pb.1), pa.0.max(pb.0), pa.1.max(pb.1)];
            for id in look.walls_near(around, reach + 1.0) {
                let Some(Element::Wall(wall)) = m.elements.get(id) else { continue };
                let (ring, base, top) = outlines.entry(id).or_insert_with(|| {
                    let (base, top) = m.span(wall.level, wall.base_offset, wall.top_level, wall.height);
                    let ring = crate::walls::outline(m, id);
                    let ring = if geom::area(&ring) < 0.0 { ring.into_iter().rev().collect() } else { ring };
                    (if reach > 0.0 { geom::grow(&ring, reach) } else { ring }, base, top)
                });
                // Already inside it, the path began there: not water coming to it.
                if geom::contains(ring, pa) {
                    continue;
                }
                let Some(t) = meets(pa, pb, ring) else { continue };
                let z = a[2] + (b[2] - a[2]) * t;
                if z < *base - 1.0 || z > *top {
                    continue;
                }
                let at = pa + (pb - pa) * t;
                hit.entry(id).and_modify(|h| h.1 += 1).or_insert((at, 1));
                break 'path;
            }
        }
    }
    for (id, (at, count)) in hit {
        warnings.push(json!({
            "kind": "toward_wall",
            "at": [hundredth(at.0), hundredth(at.1)],
            "ids": [id],
            "paths": count,
            "message": format!(
                "Water runs at wall {id}: {count} of the paths followed over the ground end against it. Grade the ground to fall away from the wall, or take the water before it gets there."
            ),
        }));
    }
    // Paving too flat to drain.
    let kinds = surfaces(m, &net, &rules);
    let mut flat: std::collections::BTreeMap<Id, (f64, f64, P2, f64)> = std::collections::BTreeMap::new();
    for (i, kind) in kinds.iter().enumerate() {
        let (Some(kind), Some(id), Some(area)) = (kind, net.of.get(i), net.area.get(i)) else { continue };
        let slope = net.plane(i as u32).g.length();
        if !kind.paved || slope >= rules.paving_min_slope {
            continue;
        }
        let ring = net.pieces.get(i).map_or(&[][..], |(r, _)| r.as_slice());
        let e = flat.entry(*id).or_insert((0.0, f64::INFINITY, geom::centroid(ring), 0.0));
        e.0 += area;
        e.1 = e.1.min(slope);
        if *area > e.3 {
            (e.2, e.3) = (geom::centroid(ring), *area);
        }
    }
    for (id, (area, least, at, _)) in flat {
        warnings.push(json!({
            "kind": "flat_paving",
            "at": [hundredth(at.0), hundredth(at.1)],
            "ids": [id],
            "area_m2": m2(area),
            "slope": (least * 1.0e5).round() / 1.0e5,
            "min_slope": rules.paving_min_slope,
            "message": format!(
                "{:.1} m² of the paving of element {id} falls {:.2} %, under the {:.2} % the building code gives a paved surface (Plumbing > Stormwater Runoff): water stays on it. Give it more fall.",
                m2(area), least * 100.0, rules.paving_min_slope * 100.0
            ),
        }));
    }
    Ok(json!({
        "warnings": warnings,
        "sinks": catch.outfalls.iter().filter(|o| o.kind == OutfallKind::Sink).count(),
        "drains": drains.iter().map(|d| d.id).collect::<Vec<_>>(),
        "paths": paths.len(),
        "paving_min_slope": rules.paving_min_slope,
    }))
}
