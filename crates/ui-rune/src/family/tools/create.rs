//! What the Create tools make (slice 6, egui's `views.rs` reference plane and line tools, `add_symbol`, `add_connector` and `nested.rs`
//! Component): a reference plane or a reference line by two clicks in a plan or an elevation, a symbolic line, arc, text or dot and a
//! connector of each kind with what it needs to be whole (made where egui's buttons make them, for Properties to give their numbers), and
//! an instance of a nested family put on a work plane by a click. Pure: each makes the part, and `edit::put` makes the draft hold it.

use bimcraft_core::family::views::{Side, Staged, Which, new_line, new_plane};
use bimcraft_core::family::{
    CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Category, Connector, ConnectorKind, ConnectorSystem, Domain, Expr, Family, Flow, Frame, Load,
    NestedInstance, PlaneRef, REF_LEVEL, RefLine, RefPlane, Symbol, nested,
};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use serde_json::json;

use crate::lang::t;

/// A reference plane drawn by two clicks `a` and `b` in view `which` (the view's mm): in plan upright, in an elevation square to what it
/// looks at. None for two clicks at one place.
pub fn plane(st: &Staged, which: Which, a: P2, b: P2) -> Option<RefPlane> {
    let (start, end, up) = new_plane(st, which, a, b)?;
    Some(RefPlane {
        id: 0,
        pinned: false,
        guid: Guid::new(),
        name: String::new(),
        start,
        end,
        up,
        reference: Default::default(),
        defines_origin: false,
        subcategory: None,
        level: false,
        pivot: None,
        turned: None,
    })
}

/// A reference line drawn by two clicks in view `which`, on the work plane `host` (its frame `on`), where the view looks onto it. None
/// for two clicks at one place; why not where the view sees the work plane edge on.
pub fn line(st: &Staged, which: Which, on: &Frame, host: PlaneRef, a: P2, b: P2) -> Result<Option<RefLine>, String> {
    match new_line(st, which, on, a, b) {
        Ok(Some((start, end))) => Ok(Some(RefLine { guid: Guid::new(), start, end, host, ..Default::default() })),
        Ok(None) => Ok(None),
        Err(_) => Err(t("The view sees its work plane edge on: set a work plane it sees flat (Work Plane > Set).").to_string()),
    }
}

/// The plane a view draws on until another is Set, as Revit's: Ref. Level in plan, the Center plane an elevation faces.
pub fn default_work_plane(which: Which) -> PlaneRef {
    match which {
        Which::Plan | Which::Ceiling => PlaneRef::Plane(REF_LEVEL),
        Which::Elevation(Side::Front | Side::Back) => PlaneRef::Plane(CENTER_FRONT_BACK),
        Which::Elevation(Side::Left | Side::Right) => PlaneRef::Plane(CENTER_LEFT_RIGHT),
    }
}

/// The work plane the tools draw on in view `which`: the one Work Plane > Set gave the document (`set`), else the view's own. (egui keeps
/// one for each view; the document keeps one, so Ref. Level, which is also what none set means, leaves the view's own.)
pub fn work_plane(set: PlaneRef, which: Which) -> PlaneRef {
    if set == PlaneRef::default() { default_work_plane(which) } else { set }
}

/// What a symbol is: a line, an arc, a text or a dot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Line,
    Arc,
    Text,
    Dot,
}

/// The symbols Create > Detail makes, with what each button is called, in English.
pub const PARTS: [(Part, &str, &str); 4] = [
    (Part::Line, "symbol-line", "Symbolic Line"),
    (Part::Arc, "symbol-arc", "Symbolic Arc"),
    (Part::Text, "symbol-text", "Text"),
    (Part::Dot, "symbol-dot", "Dot"),
];

/// A symbol of `part` as Detail draws a new one: a line up 900 mm from the origin, a quarter of a circle of 900 mm, the text A, a dot of
/// 20 mm, each at the family's origin.
pub fn symbol(part: Part) -> Result<Symbol, String> {
    let made = match part {
        Part::Line => json!({"line": [[0, 0], [0, 900]]}),
        Part::Arc => json!({"arc": {"centre": [0, 0], "radius": 900, "from": 0, "to": 90}}),
        Part::Text => json!({"text": {"at": [0, 0], "height": 100, "value": "A"}}),
        Part::Dot => json!({"dot": {"centre": [0, 0], "radius": 20}}),
    };
    serde_json::from_value(made).map_err(|e| e.to_string())
}

/// The kinds Create > Connectors places, each with its button's key and name, in English.
pub const KINDS: [(ConnectorKind, &str, &str); 5] = [
    (ConnectorKind::Pipe, "connector-pipe", "Pipe Connector"),
    (ConnectorKind::Power, "connector-power", "Power Connector"),
    (ConnectorKind::Switch, "connector-switch", "Switch Connector"),
    (ConnectorKind::Data, "connector-data", "Data Connector"),
    (ConnectorKind::Earthing, "connector-earthing", "Earthing Connector"),
];

/// A new connector of `kind` for a family of `category`, placed at the family's origin with what its kind needs to be whole: a pipe's
/// facing down, 15 mm, cold water (a fitting's or accessory's takes its pipe's); a device's balanced, 220 V.
pub fn connector(kind: ConnectorKind, category: Category) -> Connector {
    let fitting = matches!(category, Category::PipeFitting | Category::PipeAccessory);
    let pipe = kind == ConnectorKind::Pipe;
    Connector {
        id: Default::default(),
        pinned: false,
        guid: Default::default(),
        name: String::new(),
        kind,
        system: match kind {
            ConnectorKind::Power => Some(ConnectorSystem::PowerBalanced),
            ConnectorKind::Switch => Some(ConnectorSystem::Switch),
            _ => None,
        },
        domain: (pipe && !fitting).then_some(Domain::Cold),
        flow: Flow::Both,
        at: Some([Expr::Number(0.0), Expr::Number(0.0), Expr::Number(0.0)]),
        direction: pipe.then_some([Expr::Number(0.0), Expr::Number(0.0), Expr::Number(-1.0)]),
        size: pipe.then_some(Expr::Number(15.0)),
        shape: None,
        width: None,
        depth: None,
        poles: 1,
        voltage: Expr::Number(if kind.electrical() { 220.0 } else { 0.0 }),
        load_va: Load::One(Expr::Number(0.0)),
        power_factor: Expr::Number(1.0),
        classification: String::new(),
    }
}

/// Every type of every family nested in `f`, as (family, type): what Component places.
pub fn nested_types(f: &Family) -> Vec<(String, String)> {
    f.nested.iter().flat_map(|n| n.family.types.keys().map(|ty| (n.name.clone(), ty.clone()))).collect()
}

/// An instance of `family`'s type `type_name` on work plane `host` where point `p` of the family is on it (its place on the plane, and how
/// far off it along its normal, to the micron). None where the plane is not the family's.
pub fn nested_instance(f: &Family, family: &str, type_name: &str, host: PlaneRef, p: [f64; 3]) -> Option<NestedInstance> {
    let (at, offset) = nested::on_plane(f, &host, p)?;
    let round = |x: f64| (x * 1000.0).round() / 1000.0;
    Some(NestedInstance {
        family: family.to_string(),
        type_name: type_name.to_string(),
        host,
        at: [Expr::Number(round(at.0)), Expr::Number(round(at.1))],
        offset: Expr::Number(round(offset)),
        ..Default::default()
    })
}
