//! The starter irrigation families. The valves and sources first need no numbers but their pipes' sizes: a zone valve, a master
//! valve, a backflow preventer, a valve box, a quick coupler, a pump and a mains tap. The sprinklers are a type for each head of the irrigation code (`plumbing.sprinkler_heads`): a body in the ground, its
//! top flush with what it stands on, and its nozzle up by `Popup Height`. They stand on a toposolid, a floor or a level, and
//! take a pipe at the bottom of the body. Their plan symbols are [`super::symbol`]'s.

use bimcraft_i18n::msg;
use serde_json::{Map, Value, json};

use super::head::{self, HeadRow, Heads};
use super::zones;
use crate::language::Language;

/// How deep the body of a head goes for each mm its nozzle rises, and how much more, mm: room for the riser it hides.
const BODY: (f64, f64) = (1.0, 50.0);

/// The families by name, in `language`.
pub fn library(language: Language) -> Vec<(String, Value)> {
    let heads = crate::codes::library_rules::<Heads>();
    // What the code's names are said by; a family a project's code adds keeps its own.
    let _named = [msg!("Spray Sprinkler"), msg!("Rotor Sprinkler"), msg!("Impact Sprinkler"), msg!("Bubbler"), msg!("Drip Emitter")];
    let mut families: Vec<(&str, Vec<&HeadRow>)> = Vec::new();
    for row in &heads.rows {
        match families.iter_mut().find(|(f, _)| *f == row.family) {
            Some((_, rows)) => rows.push(row),
            None => families.push((&row.family, vec![row])),
        }
    }
    let mut out: Vec<(String, Value)> =
        families.into_iter().map(|(name, rows)| (language.word(name).to_string(), family(&rows, language))).collect();
    out.extend(valves(language));
    out.extend(sources(language));
    out
}

fn number(name: &str, instance: bool, value: f64) -> Value {
    json!({"name": name, "kind": "number", "instance": instance, "value": value})
}

fn length(name: &str, value: f64) -> Value {
    json!({"name": name, "kind": "length", "value": value})
}

/// A plain number as a number, anything else as a formula: as the Family Editor writes them, so that loading one back changes
/// nothing.
fn expr(x: &str) -> Value {
    x.parse::<f64>().map_or_else(|_| json!(x), |n| json!(n))
}

fn body(x: [&str; 2], y: [&str; 2], z: [&str; 2]) -> Value {
    let ([x0, x1], [y0, y1], [from, to]) = (x.map(expr), y.map(expr), z.map(expr));
    json!({"profile": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "from": from, "to": to, "material": "Material"})
}

fn post(r: &str, from: &str, to: &str) -> Value {
    json!({"circle": {"centre": [0, 0], "radius": r}, "from": expr(from), "to": expr(to), "material": "Material"})
}

fn pipe(name: &str, flow: &str, at: [&str; 3], direction: [i32; 3]) -> Value {
    json!({"name": name, "kind": "pipe", "domain": "irrigation", "flow": flow, "at": at.map(expr), "direction": direction, "size": CONNECTION})
}

/// The nominal sizes the valves and sources come in: those of the irrigation pipes they stand on.
const SIZES: [u32; 6] = [20, 25, 32, 40, 50, 63];

fn sizes() -> Value {
    Value::Object(SIZES.iter().map(|dn| (format!("DN {dn}"), json!({CONNECTION: dn}))).collect())
}

/// How thick a valve box's walls and its lid are, mm: a body for the drawings, no maker's.
pub const WALL: u32 = 15;
const LID: u32 = 25;

/// How far under the ground it stands on a valve's pipe lies, mm: the instance parameter every valve has.
pub const PIPE_DEPTH: &str = "Pipe Depth";
/// How deep a valve box is, from its lid to its foot, mm: its own, as risers make it deeper.
pub const BOX_DEPTH: &str = "Box Depth";
/// Whether a valve box's valves branch off both sides of its manifold: its own.
pub const BRANCHING: &str = "Branching";
/// How far a box goes under its pipes where nobody says how deep it is, mm.
pub const UNDER_PIPES: f64 = 150.0;

/// The valves, each standing on the ground with its body `Pipe Depth` straight under it, so on a slope it stays on its pipe:
/// water goes through from its inlet, on the side its x comes from, to its outlet. A valve box is four walls, a manifold down its
/// middle that its valves stand on, `Box Depth` deep, and a lid flush with the ground, which its `Lid` takes off.
fn valves(language: Language) -> Vec<(String, Value)> {
    let (c, material) = (CONNECTION, json!({"name": "Material", "kind": "material", "value": language.word("PVC")}));
    let depth = json!({"name": PIPE_DEPTH, "kind": "length", "instance": true, "value": 300.0});
    let axis = format!("-({PIPE_DEPTH})");
    let up = |by: f64| format!("{c} * {by} - {PIPE_DEPTH}");
    let (hub, back, r, left) = (format!("{c} * 2"), format!("-({c} * 2)"), format!("{c} * 0.7"), format!("-({c} * 0.7)"));
    let through = |kind: &str, own: Vec<Value>, top: f64| {
        let mut parameters = own;
        parameters.extend([length(c, 25.0), depth.clone(), material.clone()]);
        json!({
            "category": "irrigationvalve", "kind": kind, "work_plane_based": true, "parameters": parameters, "types": sizes(),
            "forms": [body([&back, &hub], [&left, &r], [&up(-0.7), &up(0.7)]), post(&format!("{c} * 1.2"), &up(0.7), &up(top))],
            "connectors": [pipe("Inlet", "in", [&back, "0", &axis], [-1, 0, 0]), pipe("Outlet", "out", [&hub, "0", &axis], [1, 0, 0])]
        })
    };
    let zone = json!({"name": zones::ZONE, "kind": "text", "instance": true, "value": ""});
    let boxes = json!({
        "250 x 250": {"Length": 250, "Width": 250},
        "430 x 300": {"Length": 430, "Width": 300},
        "630 x 400": {"Length": 630, "Width": 400},
        "1000 x 500": {"Length": 1000, "Width": 500},
        "1200 x 600": {"Length": 1200, "Width": 600}
    });
    let floor = format!("-({BOX_DEPTH})");
    let (long, wide) = (["-Length / 2", "Length / 2"], ["-Width / 2", "Width / 2"]);
    let mut lid = body(long, wide, [&format!("-{LID}"), "0"]);
    lid["visible"] = json!("Lid");
    let side = |x: [&str; 2], y: [&str; 2]| body(x, y, [&floor, &format!("-{LID}")]);
    let ends = [format!("-Length / 2 + {WALL}"), format!("Length / 2 - {WALL}")];
    let sides = [format!("-Width / 2 + {WALL}"), format!("Width / 2 - {WALL}")];
    let between = [sides[0].as_str(), sides[1].as_str()];
    let valve_box = json!({
        "category": "irrigationvalve", "kind": "valve_box", "work_plane_based": true,
        "parameters": [length("Length", 430.0), length("Width", 300.0), number(zones::CAPACITY, true, 3.0),
                       {"name": BRANCHING, "kind": "yesno", "instance": true, "value": false},
                       {"name": BOX_DEPTH, "kind": "length", "instance": true, "value": 300.0 + UNDER_PIPES}, length(c, 32.0), depth.clone(),
                       {"name": "Lid", "kind": "yesno", "instance": true, "value": true}, material.clone()],
        "types": boxes,
        "forms": [
            side(long, [wide[0], &sides[0]]),
            side(long, [&sides[1], wide[1]]),
            side([long[0], &ends[0]], between),
            side([&ends[1], long[1]], between),
            body([long[0], &ends[1]], [&format!("-({c} / 2)"), &format!("{c} / 2")], [&up(-0.5), &up(0.5)]),
            lid
        ],
        "connectors": [pipe("Inlet", "in", ["-Length / 2", "0", &axis], [-1, 0, 0])]
    });
    let coupler = json!({
        "category": "irrigationvalve", "kind": "quick_coupler", "work_plane_based": true,
        "parameters": [length(c, 25.0), depth.clone(), material.clone()], "types": sizes(),
        "forms": [post(&r, &axis, "0"), post(&format!("{c} * 1.5"), "-40", "0")],
        "connectors": [pipe("Inlet", "in", ["0", "0", &axis], [0, 0, -1])]
    });
    vec![
        (language.word(msg!("Zone Valve")).to_string(), through("zone_valve", vec![zone], 3.0)),
        (language.word(msg!("Master Valve")).to_string(), through("master_valve", Vec::new(), 4.0)),
        (language.word(msg!("Backflow Preventer")).to_string(), through("backflow", Vec::new(), 2.0)),
        (language.word(msg!("Valve Box")).to_string(), valve_box),
        (language.word(msg!("Quick Coupler")).to_string(), coupler),
    ]
}

/// The sources: a pump and a mains tap, what each gives its own to say. The pump goes to IFC as a pump.
fn sources(language: Language) -> Vec<(String, Value)> {
    let c = CONNECTION;
    let gives = |material: &str| {
        json!([
            number(zones::FLOW, true, 0.0),
            number(zones::SUPPLY, true, 0.0),
            length(c, 32.0),
            {"name": "Material", "kind": "material", "value": language.word(material)}
        ])
    };
    let pump = json!({
        "category": "generic", "ifc": {"class": "IFCPUMP"}, "parameters": gives("Metal"), "types": sizes(),
        "forms": [body(["-200", "200"], ["-125", "125"], ["0", "40"]), body(["-180", "100"], ["-90", "90"], ["40", "240"])],
        "connectors": [pipe("Outlet", "out", ["200", "0", "140"], [1, 0, 0])]
    });
    let tap = json!({
        "category": "pipeaccessory", "parameters": gives("Metal"), "types": sizes(),
        "forms": [post(&format!("{c} * 1.5"), "0", &format!("{c} * 4"))],
        "connectors": [pipe("Outlet", "out", ["0", "0", "0"], [0, 0, -1])]
    });
    vec![(language.word(msg!("Irrigation Pump")).to_string(), pump), (language.word(msg!("Mains Tap")).to_string(), tap)]
}

fn family(rows: &[&HeadRow], language: Language) -> Value {
    let first = rows.first().copied();
    let kind = first.map_or("spray", |r| r.kind.as_str());
    let values = |r: &HeadRow| -> Map<String, Value> {
        let round = |x: f64| (x * 1e4).round() / 1e4;
        let mut t = Map::new();
        for (name, x) in [
            (head::MIN_RADIUS, r.radius_mm[0]),
            (head::MAX_RADIUS, r.radius_mm[1]),
            (head::MIN_ARC, r.arc_deg[0]),
            (head::MAX_ARC, r.arc_deg[1]),
            (head::MIN_FLOW, round(r.full_flow(r.radius_mm[0]))),
            (head::MAX_FLOW, round(r.full_flow(r.radius_mm[1]))),
            (head::PRESSURE, r.pressure_kpa),
            (CONNECTION, r.dn),
        ] {
            t.insert(name.to_string(), json!(x));
        }
        t
    };
    let types: Map<String, Value> = rows.iter().map(|r| (r.name.clone(), Value::Object(values(r)))).collect();
    let of = |name: &str| first.map(&values).and_then(|t| t.get(name).cloned()).unwrap_or(json!(0));
    let length = |name: &str| json!({"name": name, "kind": "length", "value": of(name)});
    let angle = |name: &str, instance: bool, value: Value| json!({"name": name, "kind": "angle", "instance": instance, "value": value});
    let number = |name: &str, instance: bool, value: Value| json!({"name": name, "kind": "number", "instance": instance, "value": value});
    let plastic = language.word("PVC").to_string();
    let depth = format!("-({} * {} + {})", head::POPUP, BODY.0, BODY.1);
    let post = |r: String, from: Value, to: Value| json!({"circle": {"centre": [0, 0], "radius": r}, "from": from, "to": to, "material": "Material"});
    json!({
        "category": "irrigationsprinkler",
        "kind": kind,
        "work_plane_based": true,
        "parameters": [
            {"name": head::RADIUS, "kind": "length", "instance": true, "value": 0},
            angle(head::ARC, true, json!(360)),
            angle(head::START, true, json!(0)),
            number(head::NOZZLE_FLOW, true, json!(0)),
            {"name": head::POPUP, "kind": "length", "instance": true, "value": first.map_or(100.0, |r| r.popup_mm)},
            length(head::MIN_RADIUS),
            length(head::MAX_RADIUS),
            angle(head::MIN_ARC, false, of(head::MIN_ARC)),
            angle(head::MAX_ARC, false, of(head::MAX_ARC)),
            number(head::MIN_FLOW, false, of(head::MIN_FLOW)),
            number(head::MAX_FLOW, false, of(head::MAX_FLOW)),
            number(head::PRESSURE, false, of(head::PRESSURE)),
            length(CONNECTION),
            {"name": "Material", "kind": "material", "value": plastic}
        ],
        "types": types,
        "forms": [
            post(format!("{CONNECTION} + 5"), json!(depth), json!(0)),
            post(format!("{CONNECTION} / 2"), json!(0), json!(head::POPUP))
        ],
        "connectors": [{
            "name": "Supply", "kind": "pipe", "domain": "irrigation", "flow": "in",
            "at": [0, 0, depth], "direction": [0, 0, -1], "size": CONNECTION
        }]
    })
}

/// The type parameter that is its connector's nominal diameter.
pub const CONNECTION: &str = "Connection Size";
