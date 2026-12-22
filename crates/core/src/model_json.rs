//! An element as agents read it: its fields, id, GUID and derived values. Model code, not a command.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::geom;
use crate::geom::P2;
use crate::graphics;
use crate::ids::{Guid, Id};
use crate::library::Kind as LibKind;

use crate::model::{Column, Component, Floor, Level, Mass, PlanView, Section, TagOrientation, Unbound, Wall};
use crate::model::{Element, Model};
use crate::rebar;
use crate::sheet;
use crate::sketch;
use crate::stairs;
use crate::units::micron;
use crate::units::{hundredth, m2};
use crate::walls::Axis;

/// A stair's or a ramp's runs, each from its foot to its top, and where its last one ends.
fn runs(extra: &mut Map<String, Value>, l: &stairs::Layout) {
    let runs: Vec<[P2; 2]> = l.runs.iter().map(|r| [micron(r.start), micron(r.end())]).collect();
    extra.insert("end".into(), json!(runs.last().map(|r| r[1])));
    extra.insert("runs".into(), json!(runs));
}

/// A planar element's areas and volume as agents read them: `area_m2` (net), `openings_area_m2`,
/// `plan_area_m2` where it has a plan, and `volume_m3` (net).
fn planar_quantities(m: &Model, id: Id, extra: &mut Map<String, Value>) {
    let Some(q) = m.quantities(id) else { return };
    extra.insert("area_m2".into(), json!(m2(q.areas.net)));
    extra.insert("openings_area_m2".into(), json!(m2(q.areas.openings)));
    if let Some(plan) = q.plan {
        extra.insert("plan_area_m2".into(), json!(m2(plan)));
    }
    extra.insert("volume_m3".into(), json!((q.volume / 1e6).round() / 1e3));
}

/// Where point `at`, at height `z`, stands in the active location's shared coordinates, as `shared_east`, `shared_north` and
/// `shared_elevation`.
fn shared_at(m: &Model, extra: &mut Map<String, Value>, at: P2, z: f64) {
    let q = m.frames().to_shared([at.0, at.1, z]);
    for (k, v) in ["shared_east", "shared_north", "shared_elevation"].into_iter().zip(q) {
        extra.insert(k.into(), json!(hundredth(v)));
    }
}

/// Whether a drawing whose file says it is drawn at `scale` mm to its unit, its middle at `middle` in that unit, looks like map
/// coordinates in a unit its file gets wrong: its file says inches or feet, and its middle is more than 50 000 units off its
/// origin (a civil drawing in metres whose header was left at AutoCAD's imperial default). Some(true) for inches, which
/// map coordinates never are; Some(false) for feet, which US State Plane coordinates are.
/// A profiled member's take-off for its JSON (and so its schedule): its section's name, its area (cm²) and, when it is
/// `steel`, its weight per metre (kg/m) and its weight (kg) over `length` mm.
fn steel_take_off(extra: &mut Map<String, Value>, p: &crate::model::Profile, (width, depth): (f64, f64), length: f64, steel: bool) {
    let name = if p.name.is_empty() {
        let size = |x: f64| format!("{}", hundredth(x));
        format!("{} {} x {}", p.shape.word(), size(depth), size(width))
    } else {
        p.name.clone()
    };
    let area = p.area(width, depth);
    let per_metre = area * 1e-6 * crate::profiles::STEEL_DENSITY;
    extra.insert("profile".into(), json!(name));
    extra.insert("section_area_cm2".into(), json!(hundredth(area / 100.0)));
    if steel {
        extra.insert("weight_kg_m".into(), json!(hundredth(per_metre)));
        extra.insert("weight_kg".into(), json!(hundredth(per_metre * length / 1000.0)));
    }
}

/// A structural column's or a beam's `type` that the project hasn't got and the catalogue has (`IPE 300`): made, under the
/// name it was given, before the elements of it are (a beam's in the library's steel). The command rolls it back with them.
/// The families, each its category, its types and its parameters' names.
/// A connector, worked out, as JSON: an electrical one's load in VA in all and in each phase; a pipe one's domain, flow and
/// size; and, placed, where it is and the way it faces in the model.
fn connector_json((c, at, direction): &crate::family::PlacedConnector) -> Value {
    let mut o = json!({"id": c.id, "guid": c.guid, "kind": c.kind});
    if !c.name.is_empty() {
        o["name"] = json!(c.name);
    }
    if c.kind.electrical() {
        for (k, v) in [
            ("system", json!(c.system)),
            ("poles", json!(c.poles)),
            ("voltage", json!(c.voltage)),
            ("load_va", json!(c.load_va)),
            ("load_va_by_phase", json!(c.load_va_by_phase)),
            ("power_factor", json!(c.power_factor)),
            ("classification", json!(c.classification)),
        ] {
            o[k] = v;
        }
    }
    if let Some(d) = c.domain {
        o["domain"] = json!(d);
    }
    if c.kind == crate::family::ConnectorKind::Pipe || c.flow != crate::family::Flow::Both {
        o["flow"] = json!(c.flow);
    }
    if let Some(x) = c.size {
        o["size"] = json!(x);
    }
    if let Some(p) = at {
        o["at"] = json!(p);
    }
    if let Some(d) = direction {
        o["direction"] = json!(d);
    }
    o
}

/// A parameter's value worked out, as JSON: a number, a material's name or words, or a family type's
/// `{"family", "type"}` (null for none).
pub(crate) fn val(v: &crate::family::Val) -> Value {
    match v {
        crate::family::Val::Number(x) => json!(x),
        crate::family::Val::Text(t) => json!(t),
        v @ crate::family::Val::Choice { .. } => v.chosen().map_or(Value::Null, |(f, t)| json!({"family": f, "type": t})),
    }
}

/// A family's parameters' values, worked out, as JSON.
fn values_json(v: BTreeMap<String, crate::family::Val>) -> Value {
    Value::Object(
        v.into_iter()
            .map(|(k, v)| {
                let j = val(&v);
                (k, j)
            })
            .collect::<Map<String, Value>>(),
    )
}

/// An element as agents read it: its fields (what it points at by GUID) plus its `id`, its `guid` and derived values.
pub fn element_json(m: &Model, id: Id) -> Value {
    element_json_with(m, id, &crate::rooms::Rooms::new(m))
}

/// [`element_json`], a room's boundary found among `rooms`: what one look at many elements shares.
pub fn element_json_with(m: &Model, id: Id, rooms: &crate::rooms::Rooms) -> Value {
    let Some(e) = m.elements.get(id) else { return Value::Null };
    let mut extra = Map::new();
    extra.insert("id".into(), json!(id));
    extra.insert("guid".into(), json!(m.guid(id)));
    // Crop Region Visible, which a file leaves out while it is on.
    if let Element::Level(Level { crop_visible, .. })
    | Element::PlanView(PlanView { crop_visible, .. })
    | Element::Section(Section { crop_visible, .. })
    | Element::Elevation(Section { crop_visible, .. }) = e
    {
        extra.insert("crop_visible".into(), json!(crop_visible));
    }
    // Room Bounding, which a file leaves out while it is on.
    if let Element::Wall(Wall { room_bounding, .. })
    | Element::Column(Column { room_bounding, .. })
    | Element::StructuralColumn(Column { room_bounding, .. }) = e
    {
        extra.insert("room_bounding".into(), json!(room_bounding));
    }
    // A wall's own room measurement, which a file leaves out while the project's setting is what it follows.
    if let Element::Wall(w) = e {
        extra.insert("room_area".into(), w.room_area.map_or(Value::Null, |a| json!(a.name())));
    }
    // Its family's OmniClass number and title, where it has one.
    if let Some(o) = m.family_of(e).and_then(|f| f.omniclass.as_ref()) {
        extra.insert("omniclass".into(), json!(o));
    }
    if m.is_pinned(id) {
        extra.insert("pinned".into(), json!(true));
    }
    // A ramp, a door or a room held to the project's building code: in short, and each finding (a stair's are below).
    if matches!(e, Element::Ramp(_) | Element::Door(_) | Element::Room(_)) {
        let outside = crate::codes::findings(m, id, e);
        let said = match outside.len() {
            0 => "Inside the rules".to_string(),
            1 => "Outside 1 rule".to_string(),
            n => format!("Outside {n} rules"),
        };
        extra.insert("code_check".into(), json!(said));
        if !outside.is_empty() {
            extra.insert("code_findings".into(), json!(outside));
        }
    }
    // Its type's and its family's GUIDs, beside their names; a framed wall's framing type's too.
    e.clone().lib_refs_mut(&mut |kind, name| {
        let key = match kind {
            LibKind::Type(c) if c == "framing" => "framing_guid",
            LibKind::Type(_) => "type_guid",
            LibKind::Family => "family_guid",
            _ => return,
        };
        if let Some(g) = m.library.guid(kind, name) {
            extra.insert(key.into(), json!(g));
        }
    });
    // The room a component is in, as Revit's Room parameter (`Rooms::component`: its family's room calculation point, else its
    // insertion point, in a room's volume): by GUID, with its number and name for schedules and tags; left out outside every room.
    if let Element::Component(c) = e
        && let Some(id) = rooms.component(c)
        && let Some(Element::Room(r)) = m.elements.get(id)
    {
        extra.insert("room".into(), json!(m.guid(id)));
        extra.insert("room_number".into(), json!(r.number));
        extra.insert("room_name".into(), json!(r.name));
    }
    // A plant's parameters, as its type has them: its plant's of the database, or those typed for it.
    if let Element::Component(c) = e
        && let Some(told) = m.families.get(&c.family).and_then(|f| crate::plants::params::told(m, f, &c.type_name))
    {
        extra.insert("plant".into(), told);
    }
    // How big a plant that grows is shown, and from what: its age, the height it is planted at, or its mature size.
    if let Element::Component(c) = e
        && let Some(shown) = m.families.get(&c.family).and_then(|f| crate::plants::generic::shown(m, f, c))
    {
        extra.insert("shown_height".into(), json!(hundredth(shown.height)));
        extra.insert("shown_spread".into(), json!(hundredth(shown.spread)));
        extra.insert("mature_height".into(), json!(hundredth(shown.mature.0)));
        extra.insert("mature_spread".into(), json!(hundredth(shown.mature.1)));
        extra.insert("age".into(), json!(shown.age));
        extra.insert("planted_height".into(), json!(shown.planted_height));
        extra.insert("sized_by".into(), json!(shown.by.word()));
        extra.insert("years_to_mature".into(), json!(shown.years.map(hundredth)));
        extra.insert("years_estimated".into(), json!(shown.years_estimated));
    }
    // What a board's circuits load: worked out from them, never saved.
    if let Some(t) = crate::electrical::board_totals(m, id) {
        extra.insert("installed_va".into(), json!(t.installed_va));
        extra.insert("demand_va".into(), json!(t.demand_va));
        if let Some(a) = t.current_a {
            extra.insert("current_a".into(), json!(a));
        }
    }
    // A distribution board's data, by the names of Revit's parameters, which schedules and agents read it by.
    if let Element::Component(Component { panel: Some(p), .. }) = e {
        if let Some(d) = &p.distribution {
            extra.insert("distribution_system".into(), json!(d));
        }
        if let Some(a) = p.mains {
            extra.insert("mains".into(), json!(a));
        }
        if let Some(n) = p.slots {
            extra.insert("slots".into(), json!(n));
        }
        if let Some(g) = p.supply_from {
            extra.insert("supply_from".into(), json!(g));
        }
    }
    match e {
        Element::Image(im) => {
            if let Some(p) = m.images.get(&im.picture) {
                let (w, h) = p.size();
                extra.insert("source".into(), json!(p.name()));
                extra.insert("size".into(), json!([w, h]));
            }
            extra.insert("height".into(), json!(im.height(m)));
            if let Some([w, h]) = im.paper(m) {
                extra.insert("paper".into(), json!(format!("{} × {} mm", w.round(), h.round())));
                extra.insert("scale".into(), json!((im.width / w * 100.0).round() / 100.0));
            }
            #[cfg(feature = "pdf")]
            if let Some(missing) = m.pdfs.get(&im.picture).map(|d| d.missing_fonts()).filter(|f| !f.is_empty()) {
                extra.insert("missing_fonts".into(), json!(missing.join(", ")));
            }
            if let Some(path) = &im.path {
                extra.insert("linked".into(), json!(path));
            }
        }
        // An annotation's view, by the sheet's number or the view's name: how `elements` says where it is.
        Element::Annotation(a) => {
            if let Some(sh) = m.sheet(a.view) {
                extra.insert("sheet".into(), json!(sh.number));
            } else if let Some(name) = m.view_name(a.view) {
                extra.insert("view_name".into(), json!(name));
            }
            if let Some(f) = m.families.get(&a.family) {
                extra.insert("scale_with_view".into(), json!(f.scale_with_view));
                extra.insert("text_upright".into(), json!(f.text_upright));
                extra.insert("text_rotates".into(), json!(f.text_rotates));
                if let Ok(values) = f.values(&a.type_name, &a.params)
                    && let Ok(Some([lo, hi])) = crate::family::annotation::bounds(f, &values)
                {
                    let size = P2(hi.0 - lo.0, hi.1 - lo.1);
                    extra.insert("size".into(), json!([size.0, size.1]));
                    let sheet = m.sheet(a.view).is_some();
                    let k = if sheet || !f.scale_with_view { 1.0 } else { graphics::scale_of(m, a.view) };
                    extra.insert("size_model".into(), json!([size.0 * k, size.1 * k]));
                }
            }
        }
        Element::CadImport(ci) => {
            if let Some(cad) = m.cads.get(&ci.cad) {
                extra.insert("source".into(), json!(cad.source()));
                extra.insert("entities".into(), json!(cad.dxf().entities.len()));
                extra.insert("layers".into(), json!(cad.dxf().layers.len()));
                extra.insert("unit".into(), json!(cad.dxf().unit));
                if let Some(path) = cad.path() {
                    extra.insert("linked".into(), json!(path));
                }
            }
            if let Some(b) = m.cad_box(id) {
                extra.insert("extents".into(), json!(b));
            }
        }
        Element::PlantingArea(a) => crate::site::planting::told(m, a, &mut extra),
        Element::PropertyLine(pl) => {
            extra.insert("area_m2".into(), json!(m2(geom::area(&pl.points).abs())));
            extra.insert("perimeter_m".into(), json!((geom::perimeter(&pl.points) / 10.0).round() / 100.0));
            // From north on the map, where the project lies on one turned.
            let rotation = m.georeference.as_ref().map_or(0.0, |g| g.rotation);
            let segments: Vec<Value> = geom::ring_edges(&pl.points)
                .map(|(a, b)| {
                    let (bearing, azimuth) = crate::site::bearing(a, b, rotation);
                    json!({"from": a, "to": b, "length": hundredth(a.dist(b)), "bearing": bearing, "azimuth": azimuth})
                })
                .collect();
            extra.insert("segments".into(), json!(segments));
        }
        Element::Toposolid(t) => {
            let (lo, hi) = m.toposolid_range(t);
            let thickness = m.toposolid_thickness(t);
            extra.insert("area_m2".into(), json!(m2(m.toposolid_area(t))));
            extra.insert("volume_m3".into(), json!((m.toposolid_volume(t) / 1e6).round() / 1e3));
            extra.insert("top".into(), json!([hundredth(lo), hundredth(hi)]));
            // Its underside's lowest and highest: under its top by its thickness, or where its level bottom is.
            let (low, high) = m
                .toposolid_slabs(t)
                .iter()
                .flat_map(|s| s.ring.iter().map(move |q| s.bottom.at(*q)))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(z), b.max(z)));
            let under =
                if low.is_finite() { [hundredth(low), hundredth(high)] } else { [hundredth(lo - thickness), hundredth(hi - thickness)] };
            extra.insert("bottom".into(), json!(under));
            extra.insert("thickness".into(), json!(thickness));
            extra.insert("interval".into(), json!(t.interval));
            // A sub-division: its toposolid, and what its offset digs out of it. Either: what its cutters take out of it.
            let cut = crate::site::excavate::volume(m, t);
            if let Some(h) = t.host {
                extra.insert("host".into(), json!(m.elements.id(h)));
                extra.insert("excavation_m3".into(), json!(((crate::site::topo::excavation(t) + cut) / 1e6).round() / 1e3));
            } else if !t.excavated_by.is_empty() {
                extra.insert("excavation_m3".into(), json!((cut / 1e6).round() / 1e3));
                let ids = |of: &[Guid]| json!(of.iter().filter_map(|g| m.elements.id(*g)).collect::<Vec<_>>());
                extra.insert("excavated_by".into(), ids(&t.excavated_by));
                if !t.dug_open.is_empty() {
                    extra.insert("dug_open".into(), ids(&t.dug_open));
                }
                if !t.filled_under.is_empty() {
                    extra.insert("filled_under".into(), ids(&t.filled_under));
                    extra.insert("fill_m3".into(), json!((crate::site::excavate::fill_volume(m, t) / 1e6).round() / 1e3));
                }
            }
            // Whether its bottom is level at a height of its own (`flat_bottom`), as a switch reads it.
            if t.host.is_none() {
                extra.insert("flat".into(), json!(t.flat_bottom.is_some()));
            }
            // A path's centreline's length, and its curbs' and its outline's curbs' length.
            if let Some(spec) = &t.path {
                let run: f64 = spec.centreline.windows(2).map(|w| w[0].dist(w[1])).sum();
                extra.insert("path_m".into(), json!((run / 10.0).round() / 100.0));
            }
            if t.path.as_ref().is_some_and(|s| !s.curbs.is_none()) || !t.curbs.is_empty() {
                extra.insert("curb_m".into(), json!((crate::site::path::length(m, t) / 10.0).round() / 100.0));
            }
            // A graded region: the ground it was graded from, and what the grading cuts and fills.
            if let Some(r) = crate::site::cutfill::of(m, t) {
                let m3 = |mm3: f64| (mm3 / 1e6).round() / 1e3;
                extra.insert("graded_from".into(), json!(t.graded_from.and_then(|g| m.elements.id(g))));
                extra.insert("cut_m3".into(), json!(m3(r.cut)));
                extra.insert("fill_m3".into(), json!(m3(r.fill)));
                extra.insert("net_cut_fill_m3".into(), json!(m3(r.fill - r.cut)));
            }
            // Where its top's model pattern starts and how far it's turned: shown at their defaults too, to be set by modify.
            extra.insert("pattern_origin".into(), json!(t.pattern_origin));
            extra.insert("pattern_angle".into(), json!(t.pattern_angle));
        }
        Element::RoomSeparator(rs) => {
            extra.insert("length".into(), json!(hundredth(rs.start.dist(rs.end))));
        }
        Element::Rebar(rb) => {
            let length = rebar::length(&rb.path);
            extra.insert("length".into(), json!(hundredth(length)));
            extra.insert("weight_kg".into(), json!((rebar::weight_kg(rb.diameter, length) * 1000.0).round() / 1000.0));
            // Its mark among its host's bars, its host's mark, and its shape (`steel.rs`).
            for (key, value) in crate::steel::describe(m, rooms.takeoff(), id, rb) {
                extra.insert(key.into(), value);
            }
        }
        Element::PointCloud(pc) => {
            // Shown at their defaults too, to be set by modify.
            extra.insert("transparency".into(), json!(pc.transparency));
            extra.insert("visible".into(), json!(pc.visible));
            if let Some(cloud) = m.clouds.get(&pc.cloud) {
                extra.insert("points".into(), json!(cloud.len()));
                extra.insert("source".into(), json!(cloud.source()));
                if !cloud.stations().is_empty() {
                    extra.insert("stations".into(), json!(cloud.stations()));
                }
            }
        }
        Element::Wall(w) => {
            let axis = Axis::of(w);
            extra.insert("length".into(), json!(hundredth(axis.length() * 1e4) / 1e4));
            extra.insert("height".into(), json!(hundredth(m.top_z(w) - m.base_z(w))));
            extra.insert("thickness".into(), json!(m.thickness(w)));
            // Whether its type is a curtain wall's, worked out for agents and plugins: read, never saved, never modified.
            extra.insert("curtain_wall".into(), json!(m.types.wall.get(&w.type_name).is_some_and(|t| t.curtain.is_some())));
            if let Some(r) = axis.radius() {
                extra.insert("radius".into(), json!(hundredth(r)));
            }
            planar_quantities(m, id, &mut extra);
        }
        Element::Door(o) | Element::Window(o) => {
            if let (Some(t), Some(w)) = (m.opening_type(e), m.wall(o.host)) {
                extra.insert("width".into(), json!(t.width));
                extra.insert("height".into(), json!(t.height));
                if let Some(op) = t.operation {
                    extra.insert("operation".into(), json!(op.name()));
                }
                extra.insert("level".into(), json!(w.level));
                extra.insert("at".into(), json!(m.anchor(id)));
                // Of a family: every parameter's value, worked out. A door or a window of a project type has none: its
                // Opening Area is the rectangle of its Width and Height.
                let mut values = o
                    .family
                    .as_ref()
                    .and_then(|n| m.families.get(n))
                    .and_then(|f| f.values_in(&o.type_name, &o.params, m.thickness(w)).ok());
                let area = values
                    .as_ref()
                    .and_then(|v| v.get(crate::family::OPENING_AREA))
                    .and_then(|v| match v {
                        crate::family::Val::Number(x) => Some(*x),
                        _ => None,
                    })
                    .unwrap_or(t.width * t.height);
                values.get_or_insert_with(BTreeMap::new).insert(crate::family::OPENING_AREA.to_string(), crate::family::Val::Number(area));
                extra.insert("values".into(), values_json(values.unwrap_or_default()));
            }
        }
        Element::Dimension(d) => {
            extra.insert("values".into(), json!(m.dimension_values(d).into_iter().map(hundredth).collect::<Vec<_>>()));
            extra.insert("labels".into(), json!(m.dimension_labels(d)));
        }
        // A shared nested instance (T6b): what it is part of, and its family's values for its type.
        Element::Nested(n) => {
            extra.insert("host_component".into(), json!(m.elements.id(n.host)));
            if let Some((_, v)) = m.nested_definition(n) {
                extra.insert("values".into(), values_json(v));
            }
        }
        // Every parameter's value, worked out, and how high it reaches over its base.
        Element::Component(cp) => {
            if let Some(v) = m.families.get(&cp.family).and_then(|f| m.component_values(f, cp).ok()) {
                extra.insert("values".into(), values_json(v));
            }
            // What it draws and where it joins a system, as its family's connectors say for its type, placed where it
            // stands: none for a family with none.
            let cs = m.component_connectors(cp);
            if !cs.is_empty() {
                extra.insert("connectors".into(), Value::Array(cs.iter().map(connector_json).collect()));
            }
            let base = m.elevation(cp.level) + cp.offset;
            let top = m.component_pieces(cp).iter().map(|p| p.top).fold(base, f64::max);
            extra.insert("height".into(), json!(hundredth(top - base)));
            // Its work plane, as Properties shows it, and its Offset from Host: on a level, its height over it.
            extra.insert("work_plane".into(), json!(m.work_plane_name(cp)));
            extra.insert("offset_from_host".into(), json!(cp.host.map_or(cp.offset, |h| h.offset)));
            // What it is hosted on, a face's element or a reference plane (Revit's Host); none on a level.
            if let Some(h) = cp.host {
                extra.insert("host_element".into(), json!(h.host.guid()));
            }
            shared_at(m, &mut extra, cp.at, base);
        }
        Element::Column(col) | Element::StructuralColumn(col) | Element::Footing(col) => {
            let (bottom, top) = m.column_span(e);
            extra.insert("height".into(), json!(top - bottom));
            shared_at(m, &mut extra, col.at, bottom);
            if let Some(t) = m.column_type(e) {
                extra.insert("width".into(), json!(t.width));
                extra.insert("depth".into(), json!(t.depth));
                extra.insert("round".into(), json!(t.round));
                if let Some(pr) = &t.profile {
                    steel_take_off(&mut extra, pr, (t.width, t.depth), top - bottom, true);
                }
            }
        }
        // Its section, how long it runs along its axis, and the heights of its centre line's ends.
        crate::model::run_arm!(_) => {
            if let (Some(t), Some(g)) = (m.run_type(e), m.run_geom(e)) {
                extra.insert("width".into(), json!(t.width));
                extra.insert("depth".into(), json!(t.depth));
                extra.insert("round".into(), json!(t.round));
                extra.insert("length".into(), json!(hundredth(g.length())));
                extra.insert("axis".into(), json!([g.a, g.b].map(|p| p.map(hundredth))));
                if let Some(pr) = &t.profile {
                    // shortcut: a beam of no material is weighed as steel too, until materials carry a density.
                    let steel = t.material.is_empty() || t.material == m.language.word("Metal");
                    steel_take_off(&mut extra, pr, (t.width, t.depth), g.length(), steel);
                }
            }
        }
        Element::Stair(st) => {
            let (n, each, length) = m.flight(st);
            let (bottom, top) = m.stair_span(st);
            extra.insert("height".into(), json!(top - bottom));
            extra.insert("risers".into(), json!(n));
            extra.insert("riser_height".into(), json!(hundredth(each)));
            extra.insert("length".into(), json!(length));
            // Where it is outside the project's building code, in words: a sign for whoever reads its properties.
            // Whether it stands on each level on its way (always said, so a front end can switch it); and its storeys.
            extra.insert("multistorey".into(), json!(st.multistorey));
            // Its location line and how far it stands from it, said when they are the usual ones too.
            extra.insert("line".into(), json!(st.line));
            extra.insert("offset".into(), json!(st.offset));
            extra.insert("base_offset".into(), json!(st.base_offset));
            extra.insert("top_offset".into(), json!(st.top_offset));
            extra.insert("lock_going".into(), json!(st.lock_going));
            if st.multistorey {
                let storeys: Vec<Value> = (m.storeys(st).into_iter())
                    .map(|(level, base, rise)| {
                        let (n, each, _) = m.flight_of(st, rise);
                        json!({"level": level, "elevation": base, "risers": n, "riser_height": hundredth(each)})
                    })
                    .collect();
                extra.insert("storeys".into(), json!(storeys));
            }
            // In short, and each finding of its own: a front end lists them.
            let outside = crate::codes::stair_findings(m, st);
            let said = match outside.len() {
                0 => "Inside the rules".to_string(),
                1 => "Outside 1 rule".to_string(),
                n => format!("Outside {n} rules"),
            };
            extra.insert("code_check".into(), json!(said));
            if !outside.is_empty() {
                extra.insert("code_findings".into(), json!(outside));
            }
            runs(&mut extra, &stairs::stair(m, st));
        }
        Element::Ramp(r) => {
            let (bottom, top) = m.span(r.level, 0.0, r.top_level, r.height);
            let l = stairs::ramp(m, r);
            let height = if r.path.is_empty() { top - bottom } else { crate::ramps::path_rise(r) };
            extra.insert("height".into(), json!(hundredth(height)));
            let flights: Vec<Value> = crate::ramps::pieces(m, r)
                .iter()
                .map(|p| {
                    json!({"landing": p.landing, "length": hundredth(p.length()), "rise": hundredth((p.z.1 - p.z.0).abs()),
                           "slope": hundredth(p.slope()), "segment": p.seg})
                })
                .collect();
            extra.insert("pieces".into(), json!(flights));
            extra.insert("length".into(), json!(hundredth(l.runs.iter().map(|r| r.length).sum())));
            runs(&mut extra, &l);
        }
        Element::Railing(rl) => {
            // Its line as drawn (a stair's side, a path), a straight run one line: not the points its heights are found at.
            let path: Vec<P2> = stairs::railing_plan(m, rl).into_iter().map(micron).collect();
            extra.insert("path".into(), json!(path));
            extra.insert("level".into(), json!(m.level_of(e)));
            extra.insert("height".into(), json!(m.types.railing.get(&rl.type_name).map(crate::railings::height)));
            extra.insert(
                "followed".into(),
                json!(crate::railings::hosts(rl).into_iter().filter_map(|g| m.elements.id(g)).collect::<Vec<_>>()),
            );
        }
        Element::Roof(r) => {
            let faces = m.roof_faces(r).unwrap_or_default();
            let ridge = faces
                .iter()
                .flat_map(|(loops, p)| loops.iter().flatten().map(|q| p.at(*q)))
                .fold(m.elevation(r.level) + r.offset, f64::max);
            let outline = m.roof_outline(r);
            extra.insert("ridge".into(), json!(hundredth(ridge)));
            // Its framing type's name, its own or its type's.
            extra.insert("framing".into(), json!(m.roof_framing(r)));
            extra.insert("thickness".into(), json!(m.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness)));
            planar_quantities(m, id, &mut extra);
            extra.insert("outline".into(), json!(outline.into_iter().map(micron).collect::<Vec<_>>()));
        }
        Element::Sheet(sh) => {
            // The title block family placed on it, `Family: Type`, and its id; none, null. Its paper is the type's.
            match m.title_block_on(id) {
                Some((tb, a)) => {
                    extra.insert("title_block".into(), json!(format!("{}: {}", a.family, a.type_name)));
                    extra.insert("title_block_id".into(), json!(tb));
                    if let Ok(said) = crate::family::title_block::lettered(m, id) {
                        extra.insert("lettered".into(), json!(said));
                    }
                }
                None => {
                    extra.insert("title_block".into(), Value::Null);
                }
            }
            extra.insert("orientation".into(), json!(sh.orientation));
            extra.insert("paper".into(), json!(m.sheet_paper(id)));
            let on: Vec<Id> =
                m.elements.iter().filter(|(_, e)| matches!(e, Element::Viewport(v) if m.same(v.sheet, id))).map(|(id, _)| *id).collect();
            extra.insert("viewports".into(), json!(on));
        }
        Element::Viewport(v) => {
            extra.insert("title".into(), json!(m.view_name(v.view)));
            extra.insert("size".into(), json!(sheet::size(m, v.view, v.scale)));
            extra.insert("follow_scale".into(), json!(v.follow_scale));
            extra.insert("title_visible".into(), json!(v.title_visible));
            extra.insert("title_offset".into(), json!(v.title_offset));
            extra.insert("title_margin".into(), json!(v.title_margin));
            extra.insert("title_type".into(), json!(v.title_type));
            extra.insert("title_text".into(), json!(v.title_text));
            extra.insert("title_rendered".into(), json!(sheet::title_text(m, id)));
        }
        Element::Section(v) => {
            let l = v.looking();
            extra.insert("length".into(), json!(v.start.dist(v.end)));
            // `+ 0.0`: no `-0`.
            extra.insert("looking".into(), json!([l.0 + 0.0, l.1 + 0.0]));
            // Its near clip, which a file leaves out at 0: said as 0. Its far clip is its own field, null when none.
            extra.insert("near".into(), json!(v.near.unwrap_or(0.0)));
            extra.insert(
                "type".into(),
                json!(v.type_name.clone().or_else(|| crate::headings::default_section_type(&m.section_types).cloned())),
            );
            extra.insert("number".into(), json!(v.number));
            extra.insert("heading_text".into(), json!(m.section_heading_text(v)));
        }
        Element::Elevation(v) => {
            let l = v.looking();
            extra.insert("length".into(), json!(v.start.dist(v.end)));
            extra.insert("looking".into(), json!([l.0 + 0.0, l.1 + 0.0]));
            // Its near clip, which a file leaves out at 0: said as 0. Its far clip is its own field, null when none.
            extra.insert("near".into(), json!(v.near.unwrap_or(0.0)));
            extra.insert(
                "type".into(),
                json!(v.type_name.clone().or_else(|| crate::headings::default_elevation_type(&m.elevation_types).cloned())),
            );
            extra.insert("number".into(), json!(v.number));
            extra.insert("heading_text".into(), json!(m.elevation_heading_text(v)));
        }
        Element::DetailView(v) => {
            extra.insert("kind".into(), json!("detail"));
            extra.insert("parent".into(), json!(v.parent));
            extra.insert("parent_id".into(), json!(m.elements.id(v.parent)));
            extra.insert("parent_name".into(), json!(m.elements.id(v.parent).and_then(|p| m.view_name(p))));
            extra.insert("number".into(), json!(v.number));
            extra.insert("region".into(), json!(v.region));
            extra.insert("scale".into(), json!(v.scale));
            extra.insert("mark".into(), json!(v.mark));
        }
        Element::Tag(t) => {
            extra.insert("text".into(), json!(m.tag_text_with(t, rooms)));
            extra.insert("level".into(), json!(m.level_of(e)));
            extra.insert("at".into(), json!(m.anchor(t.host).map(|a| a + t.offset)));
            // The way its lettering lies, and a Model tag's turn in the model: its own, else its host's direction.
            extra.insert("orientation".into(), json!(t.orientation));
            if t.orientation == TagOrientation::Model {
                extra.insert("turn".into(), json!(m.tag_direction(t.host).map(hundredth)));
            }
        }
        // Areas less the openings and shafts through them.
        Element::Floor(f) => {
            planar_quantities(m, id, &mut extra);
            extra.insert("thickness".into(), json!(m.types.floor.get(&f.type_name).map_or(0.0, |t| t.thickness)));
            // A hardscape: the ground it lies on, how far over it, and the line it was drawn by.
            if let Some(h) = &f.hardscape {
                extra.insert("host".into(), json!(h.ground.and_then(|g| m.elements.id(g))));
                if h.ground.is_some() {
                    extra.insert("offset_from_ground".into(), json!(h.lift));
                }
                if !h.centreline.is_empty() {
                    extra.insert("centreline".into(), json!(h.centreline));
                    extra.insert("width".into(), json!(h.width));
                    extra.insert("length".into(), json!(hundredth(h.centreline.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>())));
                }
            }
            // Its framing type's name, its own or its type's.
            extra.insert("framing".into(), json!(m.floor_framing(f)));
            // How high its top is, at its lowest and its highest, its shape's points too.
            extra.insert("top".into(), top_range(m, f));
            // Where its top's model pattern starts and how far it's turned: shown at their defaults too, to be set by modify.
            extra.insert("pattern_origin".into(), json!(f.pattern_origin));
            extra.insert("pattern_angle".into(), json!(f.pattern_angle));
            // The room it follows, when it is a room's own.
            if let Some((room, _)) = m.finish_of(id) {
                extra.insert("room".into(), json!(room));
            }
        }
        Element::Ceiling(cl) => {
            planar_quantities(m, id, &mut extra);
            if let Some(t) = m.types.ceiling.get(&cl.type_name) {
                extra.insert("thickness".into(), json!(t.thickness));
                extra.insert("grid".into(), json!(t.grid));
            }
            if let Some((room, _)) = m.finish_of(id) {
                extra.insert("room".into(), json!(room));
            }
        }
        Element::Shaft(sh) => {
            let (bottom, top) = m.span(sh.level, sh.base_offset, sh.top_level, sh.height);
            extra.insert("height".into(), json!(top - bottom));
            extra.insert("area_m2".into(), json!(m2(geom::area(&sh.boundary).abs())));
        }
        Element::Mass(ms) => {
            let (area, height, volume) = mass_size(m, ms);
            extra.insert("area_m2".into(), json!(area));
            extra.insert("height".into(), json!(height));
            extra.insert("volume_m3".into(), json!(volume));
            let gross: f64 = m.mass_slices(ms).iter().map(|(_, z, _)| geom::area(&m.mass_outline(ms, *z)).abs()).sum();
            extra.insert("gross_floor_area_m2".into(), json!(m2(gross)));
            extra.insert("levels".into(), json!(m.mass_slices(ms).iter().map(|(l, _, _)| *l).collect::<Vec<Id>>()));
        }
        Element::Room(r) => {
            let bound = rooms.bound(r, m.room_area);
            if let Err(Unbound::Shared(other)) = bound {
                extra.insert("shares_space_with".into(), json!(other));
            }
            let region = bound.ok();
            extra.insert("enclosed".into(), json!(region.is_some()));
            extra.insert("area_m2".into(), json!(region.as_ref().map_or(0.0, |g| m2(g.area()))));
            extra.insert("perimeter_m".into(), json!(region.as_ref().map_or(0.0, |g| (g.perimeter() / 10.0).round() / 100.0)));
            let height = m.room_height(r);
            extra.insert("unbounded_height".into(), json!(height));
            extra.insert("volume_m3".into(), json!(region.as_ref().map_or(0.0, |g| (g.area() * height / 1e7).round() / 100.0)));
        }
        Element::Text(n) => {
            extra.insert("level".into(), json!(m.level_of(e)));
            extra.insert("size".into(), json!(m.text_types.get(&n.type_name).map(|t| t.size)));
        }
        Element::Table(t) => {
            let sh = crate::table::shown(m, t);
            let (w, h) = crate::table::size(m, t);
            extra.insert("level".into(), json!(m.level_of(e)));
            extra.insert("kind".into(), json!(t.kind.category()));
            extra.insert("size".into(), json!([w, h]));
            extra.insert("columns".into(), json!(sh.headings));
            extra.insert("rows".into(), json!(sh.rows));
        }
        Element::NorthArrow(_) => {
            extra.insert("level".into(), json!(m.level_of(e)));
        }
        // Its size and its edges (numbered as `scope_box_edge` takes them), and what follows it.
        Element::ScopeBox(b) => {
            let [lo, hi] = b.bounds();
            extra.insert("bounds".into(), json!([lo, hi]));
            extra.insert("area_m2".into(), json!(m2(geom::area(&b.outline).abs())));
            extra.insert("turn".into(), json!(hundredth(b.turn())));
            let edges: Vec<Value> = geom::ring_edges(&b.outline)
                .enumerate()
                .map(|(k, (a, b))| json!({"edge": k, "from": a, "to": b, "length": hundredth(a.dist(b))}))
                .collect();
            extra.insert("edges".into(), json!(edges));
            let guid = m.guid(id);
            let on: Vec<Id> = m
                .lookup()
                .referrers(&guid)
                .filter(|r| m.elements.get(*r).is_some_and(|e| crate::scope_box::followed(e).any(|g| g == guid)))
                .collect();
            extra.insert("followed_by".into(), json!(on));
        }
        Element::DetailGroup(_) | Element::ModelGroup(_) => {
            extra.insert("member_ids".into(), json!(crate::groups::members(m, id)));
            extra.insert(
                "excluded".into(),
                json!(crate::groups::instance(e).map_or(0, |i| i.members.iter().filter(|s| s.excluded).count())),
            );
            extra.insert("level".into(), json!(m.level_of(e)));
        }
        Element::RepeatingDetail(r) => {
            extra.insert("count".into(), json!(r.places().map_or(0, |v| v.len())));
            extra.insert("level".into(), json!(m.level_of(e)));
        }
        Element::FilledRegion(r) => {
            let area = sketch::solve(&r.sketch).map_or(0.0, |p| p.area());
            extra.insert("area_m2".into(), json!(m2(area)));
            extra.insert("level".into(), json!(m.level_of(e)));
            extra.insert("pattern_origin".into(), json!(r.pattern_origin));
            extra.insert("pattern_angle".into(), json!(r.pattern_angle));
        }
        Element::DetailLine(l) => {
            let length = l.curve.length();
            extra.insert("shape".into(), json!(l.curve.kind()));
            extra.insert("length".into(), json!(hundredth(length)));
            extra.insert("level".into(), json!(m.level_of(e)));
        }
        Element::Spot(sp) if sp.slope => {
            let read = m.spot_slope(sp);
            extra.insert("slope".into(), json!(read.map(|(f, _)| hundredth(f))));
            extra.insert("toward".into(), json!(read.and_then(|(_, d)| d).map(|d| [hundredth(d.0), hundredth(d.1)])));
            extra.insert("level".into(), json!(m.level_of(e)));
        }
        Element::Spot(sp) if sp.coordinate => {
            let read = m.spot_coordinate_reads(sp);
            extra.insert("east".into(), json!(read.map(|r| hundredth(r.east))));
            extra.insert("north".into(), json!(read.map(|r| hundredth(r.north))));
            extra.insert("elevation".into(), json!(read.and_then(|r| r.elevation).map(hundredth)));
            extra.insert("text".into(), json!(m.spot_coordinate_text(sp)));
            extra.insert(
                "type".into(),
                json!(sp.type_name.clone().or_else(|| crate::spots::default_type(&m.spot_coordinate_types, sp.origin).cloned())),
            );
            extra.insert("leader".into(), json!(sp.leader));
            extra.insert("shoulder".into(), json!(sp.shoulder));
            extra.insert("level".into(), json!(m.level_of(e)));
        }
        Element::Spot(sp) => {
            extra.insert("elevation".into(), json!(m.spot_reads(sp).map(hundredth)));
            extra.insert("text".into(), json!(m.elevation_text(sp)));
            extra.insert("heading_text".into(), json!(m.spot_heading_text(sp)));
            extra.insert(
                "type".into(),
                json!(sp.type_name.clone().or_else(|| crate::elevation_types::default_spot_type(&m.spot_elevation_types).cloned())),
            );
            extra.insert("level".into(), json!(m.level_of(e)));
        }
        Element::Link(l) => {
            extra.insert("loaded".into(), json!(m.loaded.contains_key(&l.path)));
            extra.insert("elements".into(), json!(m.loaded.get(&l.path).map(|o| o.elements.len())));
        }
        // Its Computation Height, which its JSON leaves out at the usual 1200 mm.
        Element::Level(l) => {
            extra.insert("computation_height".into(), json!(l.computation_height));
            extra.insert("elevation_shown".into(), json!(hundredth(m.level_shown(l))));
            extra.insert("elevation_text".into(), json!(m.level_elevation_text(l)));
            extra.insert("heading_text".into(), json!(m.level_heading_text(l)));
            extra.insert(
                "type".into(),
                json!(l.type_name.clone().or_else(|| crate::elevation_types::default_level_type(&m.level_types).cloned())),
            );
        }
        Element::Dimension3D(d) => {
            extra.insert("length".into(), json!(hundredth(crate::dims3d::length(d))));
        }
        Element::Circuit(c) => {
            extra.insert("panel_id".into(), json!(m.elements.id(c.panel)));
            extra.insert("device_ids".into(), json!(c.devices.iter().filter_map(|g| m.elements.id(*g)).collect::<Vec<Id>>()));
            extra.insert("level".into(), json!(m.level_of(e)));
            extra.insert("demand_factor".into(), json!(c.demand_factor));
            if let Ok((name, v)) = crate::electrical::circuit_voltage(m, c) {
                extra.insert("voltage_name".into(), json!(name));
                extra.insert("voltage_v".into(), json!(v.nominal));
            }
            if let Some(t) = crate::electrical::circuit_totals(m, c) {
                extra.insert("installed_va".into(), json!(t.installed_va));
                extra.insert("demand_va".into(), json!(t.demand_va));
                extra.insert("current_a".into(), json!(t.current_a));
                extra.insert("pole_va".into(), json!(t.pole_va));
            }
        }
        Element::PanelSchedule(ps) => {
            if let Some(b) = m.elements.id(ps.panel) {
                extra.insert("panel_id".into(), json!(b));
                extra.insert("slots".into(), json!(crate::electrical::slot_count(m, b)));
            }
        }
        Element::RebarDetail(rd) => {
            if let Some(h) = m.elements.id(rd.host) {
                extra.insert("host_id".into(), json!(h));
            }
        }
        Element::FramingMember(mb) => {
            extra.insert("kind".into(), json!("framing"));
            extra.insert("key".into(), json!(mb.key));
            extra.insert("role".into(), json!(mb.role.name()));
            extra.insert("host".into(), json!(mb.host));
            extra.insert("system".into(), json!(mb.system));
            extra.insert("section".into(), json!(mb.section()));
            extra.insert("plies".into(), json!(mb.plies));
            extra.insert("width".into(), json!(mb.width));
            extra.insert("depth".into(), json!(mb.depth));
            extra.insert("length".into(), json!((mb.length() * 1000.0).round() / 1000.0));
            extra.insert("volume_m3".into(), json!((mb.volume() / 1e9 * 1e6).round() / 1e6));
            extra.insert("mass_kg".into(), json!(mb.mass().map(|x| (x * 1000.0).round() / 1000.0)));
            extra.insert("material".into(), json!(mb.material));
            extra.insert("level".into(), json!(m.level_of(e)));
            extra.insert("start".into(), json!(mb.start));
            extra.insert("end".into(), json!(mb.end));
            // What it frames, by its type: a wall's, a floor's or a roof's.
            let host = mb.host.and_then(|h| m.elements.get(h));
            let host_type = host.map(|h| match h {
                Element::Wall(w) => w.type_name.clone(),
                Element::Floor(f) => f.type_name.clone(),
                Element::Roof(r) => r.type_name.clone(),
                _ => String::new(),
            });
            extra.insert("host_type".into(), json!(host_type));
        }
        Element::FramingSystem(sys) => {
            extra.insert("kind".into(), json!(sys.kind.name()));
            extra.insert("type".into(), json!(sys.type_name));
            extra.insert("name".into(), json!(sys.name));
            extra.insert("host".into(), json!(sys.host));
            extra.insert("path".into(), json!(sys.path));
            extra.insert("at".into(), json!(sys.at));
            extra.insert("rule".into(), json!(sys.rule));
            extra.insert("members".into(), json!(sys.members));
            extra.insert("count".into(), json!(sys.members.len()));
            extra.insert("mass_kg".into(), json!(m.framing_system_mass(m.guid(id)).map(|x| (x * 1000.0).round() / 1000.0)));
        }
        // Its points and triangles are told as how many there are: a survey's hundreds of thousands are no reply.
        Element::Toposurface(t) => {
            let (lo, hi) = t.range();
            extra.insert("area_m2".into(), json!(m2(t.area())));
            extra.insert("top".into(), json!([hundredth(lo), hundredth(hi)]));
            extra.insert("points".into(), json!(t.points.len()));
            extra.insert("triangles".into(), json!(t.triangles.len()));
            extra.insert("breaklines".into(), json!(t.breaklines.len()));
        }
        Element::Grid(_)
        | Element::RefPlane(_)
        | Element::Schedule(_)
        | Element::View3D(_)
        | Element::PlanView(_)
        | Element::ProjectInfo(_) => {}
    }
    // What a member comes to in concrete and in formwork, where it has them (`quantities`).
    extra.extend(crate::quantities::fields(m, rooms, id, e).into_iter().map(|(k, v)| (k.to_string(), v)));
    // A toposurface's numbers are not serialised only to be replaced by their counts.
    let mut v = match e {
        Element::Toposurface(t) => serde_json::to_value(Element::Toposurface(t.clone_light())).unwrap_or_default(),
        _ => serde_json::to_value(e).unwrap_or_default(),
    };
    if let Some(o) = v.as_object_mut() {
        o.extend(extra);
    }
    v
}

pub(crate) fn top_range(m: &Model, f: &Floor) -> Value {
    let (lo, hi) = m
        .floor_faces(f)
        .iter()
        .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
    json!([hundredth(lo), hundredth(hi)])
}

pub(crate) fn mass_size(m: &Model, ms: &Mass) -> (f64, f64, f64) {
    let (bottom, top) = m.span(ms.level, ms.base_offset, ms.top_level, ms.height);
    (m2(geom::area(&ms.boundary).abs()), top - bottom, (m.mass_volume(ms, bottom, top) / 1e7).round() / 100.0)
}
