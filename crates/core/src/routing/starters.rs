//! The built-in fittings (WP8): elbows, tees, wyes, crosses, transitions, unions, caps and taps for pipes, round and
//! rectangular ducts, cable trays and conduits. Each is BIMCraft's own drawing, generated here as a family definition:
//! forms (sweeps, extrusions and blends) driven by its parameters, a single-line symbol for coarse plans, and its fitting
//! contract ([`super::contract`]), which the starters keep as any user's family must. New projects start with them, named
//! in the project's language; the routing preferences of the starter run types name them.
//!
//! Every fitting stands as the contract says: its origin at the joint's point, connector 1 at −x facing −x. Its section's
//! width lies level and its depth up, as a connector's section does (`family::connector_section`).
//!
//! An elbow's centre line turns by `Angle` on an arc of radius R, so it takes off R·tan(Angle / 2) along each of its runs,
//! plus a pipe's or a conduit's socket.

use bimcraft_i18n::msg;
use serde_json::{Value, json};

use crate::language::Language;

/// A fitting's section: round (its diameter's parameter) or rectangular (its width's and its depth's), and the values a
/// new fitting takes.
#[derive(Clone)]
enum Sec {
    Round { d: String, value: f64 },
    Rect { w: String, h: String, values: [f64; 2] },
}

impl Sec {
    /// Its size parameters, set by the solver on each fitting.
    fn parameters(&self) -> Vec<Value> {
        match self {
            Sec::Round { d, value } => vec![length(d, *value)],
            Sec::Rect { w, h, values } => vec![length(w, values[0]), length(h, values[1])],
        }
    }

    /// Its size parameters' names, as the contract lists them for a connector.
    fn names(&self) -> Vec<String> {
        match self {
            Sec::Round { d, .. } => vec![d.clone()],
            Sec::Rect { w, h, .. } => vec![w.clone(), h.clone()],
        }
    }

    /// How far it reaches across, level: a round one's diameter, a rectangular one's width.
    fn across(&self) -> String {
        match self {
            Sec::Round { d, .. } => format!("({d})"),
            Sec::Rect { w, .. } => format!("({w})"),
        }
    }

    /// Its two sides as formulas: a round one's diameter twice, a rectangular one's width and depth.
    fn sides(&self) -> (String, String) {
        match self {
            Sec::Round { d, .. } => (format!("({d})"), format!("({d})")),
            Sec::Rect { w, h, .. } => (format!("({w})"), format!("({h})")),
        }
    }

    /// A connector of `kind` with this section, at `at`, facing `direction`.
    fn connector(&self, kind: &str, at: [String; 3], direction: [String; 3]) -> Value {
        let (at, direction) = (exprs(at), exprs(direction));
        match self {
            Sec::Round { d, .. } => json!({"kind": kind, "size": d, "at": at, "direction": direction}),
            Sec::Rect { w, h, .. } => json!({"kind": kind, "shape": "rect", "width": w, "depth": h, "at": at, "direction": direction}),
        }
    }

    /// Its outline as sketch lines about the origin of a plane, `grow` mm a side bigger: a circle, or a rectangle `first` by
    /// `second` across (the plane's first axis and its second).
    fn outline(&self, grow: &str, upright: bool) -> Vec<Value> {
        match self {
            Sec::Round { d, .. } => vec![json!({"centre": [0, 0], "radius": format!("({d}) / 2 + {grow}")})],
            Sec::Rect { w, h, .. } => {
                let (a, b) = if upright { (h, w) } else { (w, h) };
                let (a, b) = (format!("({a}) / 2 + {grow}"), format!("({b}) / 2 + {grow}"));
                rectangle(&a, &b)
            }
        }
    }
}

impl Sec {
    /// A tray's section, a floor between two sides open on top, `grow` mm a side bigger, as [`Sec::outline`] lays its
    /// rectangle: its width along the plane's first axis and its top toward the second; `upright`, its top toward the first.
    fn channel(&self, grow: &str, upright: bool) -> Vec<Value> {
        let (w, h) = self.sides();
        let (a, b, t) = (format!("({w} / 2 + {grow})"), format!("({h} / 2 + {grow})"), SHEET);
        let ring = [
            (format!("-{a}"), format!("-{b}")),
            (a.clone(), format!("-{b}")),
            (a.clone(), b.clone()),
            (format!("{a} - {t}"), b.clone()),
            (format!("{a} - {t}"), format!("{t} - {b}")),
            (format!("{t} - {a}"), format!("{t} - {b}")),
            (format!("{t} - {a}"), b.clone()),
            (format!("-{a}"), b),
        ];
        let at = |(x, y): &(String, String)| if upright { json!([y, x]) } else { json!([x, y]) };
        ring.iter().zip(ring.iter().cycle().skip(1)).map(|(p, q)| json!({"start": at(p), "end": at(q)})).collect()
    }

    /// The bodies of a straight or swept piece of this section, each made by `body` of the profile it is given: one for a
    /// pipe, a duct or a conduit; a tray's box at Medium and its channel at Fine.
    fn bodies(&self, kit: &Kit, grow: &str, upright: bool, body: impl Fn(Vec<Value>) -> Value) -> Vec<Value> {
        let whole = body(self.outline(grow, upright));
        if !kit.open {
            return vec![whole];
        }
        vec![at_detail(whole, false), at_detail(body(self.channel(grow, upright)), true)]
    }
}

/// A rectangle of half-sides `a` (first axis) and `b` (second), as four sketch lines.
fn rectangle(a: &str, b: &str) -> Vec<Value> {
    let p = |x: &str, y: &str| json!([x, y]);
    let (na, nb) = (format!("-({a})"), format!("-({b})"));
    vec![
        json!({"start": p(&na, &nb), "end": p(a, &nb)}),
        json!({"start": p(a, &nb), "end": p(a, b)}),
        json!({"start": p(a, b), "end": p(&na, b)}),
        json!({"start": p(&na, b), "end": p(&na, &nb)}),
    ]
}

fn exprs(v: [String; 3]) -> Value {
    Value::Array(v.into_iter().map(Value::String).collect())
}

fn length(name: &str, value: f64) -> Value {
    json!({"name": name, "instance": true, "value": value})
}

/// What a carrier's fittings share: their category, their connectors' kind, their material and the room a socket or a
/// collar takes past the body.
struct Kit {
    carrier: &'static str,
    category: &'static str,
    connector: &'static str,
    material: (String, String),
    /// How much bigger than its run, a side, its body is drawn: a pipe's socket, mm, as a formula of its diameter.
    grow: fn(&str) -> String,
    /// How far a socket or a collar reaches past where the body meets its run, as a formula of its size.
    collar: fn(&str) -> String,
    /// Whether its plan draws the single line at Medium too (a pipe's and a conduit's), not only at Coarse.
    single_at_medium: bool,
    /// A cable tray's: at Fine its body is the tray itself, a floor between two sides, open on top; at Medium its box. (At
    /// Coarse a view draws its lines, `routing::shape`.)
    open: bool,
}

/// How thick a tray fitting's sheet is drawn, mm.
const SHEET: &str = "2";

/// `form` drawn at Fine only, or (`fine` false) at Medium only.
fn at_detail(mut form: Value, fine: bool) -> Value {
    if let Some(o) = form.as_object_mut() {
        o.insert("visibility".into(), json!({"coarse": false, "medium": !fine, "fine": fine}));
    }
    form
}

/// The four lines of the rectangle from (`a.0`, `b.0`) to (`a.1`, `b.1`).
fn box_lines(a: (&str, &str), b: (&str, &str)) -> Vec<Value> {
    let p = |x: &str, y: &str| json!([x, y]);
    vec![
        json!({"start": p(a.0, b.0), "end": p(a.1, b.0)}),
        json!({"start": p(a.1, b.0), "end": p(a.1, b.1)}),
        json!({"start": p(a.1, b.1), "end": p(a.0, b.1)}),
        json!({"start": p(a.0, b.1), "end": p(a.0, b.0)}),
    ]
}

/// A plate of a tray's fitting: from (`x.0`, `y.0`) to (`x.1`, `y.1`) in plan, between heights `z`.
fn plate(x: (&str, &str), y: (&str, &str), z: (&str, &str)) -> Value {
    json!({"plane": "xy", "sketch": box_lines(x, y), "from": z.0, "to": z.1})
}

impl Kit {
    fn material_parameter(&self) -> Value {
        json!({"name": self.material.0, "kind": "material", "value": self.material.1})
    }

    /// The single-line symbol's polyline, drawn at Coarse (and Medium for a pipe or a conduit).
    fn line(&self, points: Vec<[String; 2]>) -> Value {
        let line: Vec<Value> = points.into_iter().map(|[x, y]| json!([x, y])).collect();
        json!({"line": line, "visibility": {"coarse": true, "medium": self.single_at_medium, "fine": false}})
    }

    /// A family of `part` (its kind `kind`) with this kit's category, `parameters`, `types`, `forms`, `symbols`,
    /// `connectors` and contract.
    #[allow(clippy::too_many_arguments)]
    fn family(
        &self,
        kind: &str,
        parameters: Vec<Value>,
        types: Value,
        forms: Vec<Value>,
        symbols: Vec<Value>,
        connectors: Vec<Value>,
        routing: Value,
    ) -> Value {
        let mut parameters = parameters;
        parameters.push(self.material_parameter());
        let forms: Vec<Value> = forms
            .into_iter()
            .map(|mut f| {
                if let Some(o) = f.as_object_mut() {
                    o.insert("material".into(), json!(self.material.0));
                }
                f
            })
            .collect();
        json!({
            "category": self.category, "kind": kind, "parameters": parameters, "types": types, "forms": forms,
            "symbols": symbols, "connectors": connectors, "routing": routing
        })
    }
}

fn s(x: impl Into<String>) -> String {
    x.into()
}

fn zero() -> String {
    s("0")
}

/// Which way an elbow bends: level toward +y, or up (+z) or down (−z) in the xz plane (a cable tray's vertical bends).
#[derive(Clone, Copy, PartialEq)]
enum Bend {
    Level,
    Up,
    Down,
}

/// An elbow of `sec` turning by `angle` on a centre-line arc of radius `radius` (a formula), with `extra` parameters and
/// `types`, and a socket of `legs` (a formula) past each end of the arc, or none.
#[allow(clippy::too_many_arguments)]
fn elbow(kit: &Kit, sec: &Sec, angle: &str, radius: &str, extra: Vec<Value>, types: Value, legs: Option<String>, bend: Bend) -> Value {
    let t = format!("(({radius}) * tan(({angle}) / 2))");
    let l = match &legs {
        Some(g) => format!("({t} + {g})"),
        None => t.clone(),
    };
    let sign = if bend == Bend::Down { "-" } else { "" };
    let (c, sn) = (format!("cos({angle})"), format!("{sign}sin({angle})"));
    // The path in its plane's axes: the xy plane's (x, y), or the xz plane's (x, z) for a vertical bend.
    let along = |r: &str| [format!("{r} * {c}"), format!("{r} * {sn}")];
    let mut path = Vec::new();
    if legs.is_some() {
        path.push(json!({"start": [format!("-{l}"), 0], "end": [format!("-{t}"), 0]}));
    }
    let turn = if bend == Bend::Down { format!("-({angle})") } else { s(angle) };
    path.push(json!({"start": [format!("-{t}"), 0], "end": along(&t), "turn": turn}));
    if legs.is_some() {
        path.push(json!({"start": along(&t), "end": along(&l)}));
    }
    let upright = bend != Bend::Level;
    let forms = sec.bodies(kit, &(kit.grow)(&sec.across()), upright, |profile| {
        let mut form = json!({"sketch": path, "sweep": {"profile": profile}});
        if upright && let Some(o) = form.as_object_mut() {
            o.insert("plane".into(), json!("xz"));
        }
        form
    });
    let out = match bend {
        Bend::Level => [format!("{l} * {c}"), format!("{l} * {sn}"), zero()],
        _ => [format!("{l} * {c}"), zero(), format!("{l} * {sn}")],
    };
    let dir = match bend {
        Bend::Level => [c.clone(), sn.clone(), zero()],
        _ => [c.clone(), zero(), sn.clone()],
    };
    let connectors = vec![
        sec.connector(kit.connector, [format!("-{l}"), zero(), zero()], [s("-1"), zero(), zero()]),
        sec.connector(kit.connector, out, dir),
    ];
    // Its centre line in plan: the arc as chords, or, for a vertical bend, the straight it shows from above.
    let symbol = if bend == Bend::Level {
        let mut points = vec![[format!("-{l}"), zero()], [format!("-{t}"), zero()]];
        for k in 1..8 {
            let phi = format!("(({angle}) * {k} / 8)");
            points.push([format!("-{t} + ({radius}) * sin({phi})"), format!("({radius}) * (1 - cos({phi}))")]);
        }
        points.push([format!("{t} * {c}"), format!("{t} * {sn}")]);
        points.push([format!("{l} * {c}"), format!("{l} * {sn}")]);
        points
    } else {
        vec![[format!("-{l}"), zero()], [format!("{l} * {c}"), zero()]]
    };
    let mut parameters = sec.parameters();
    parameters.push(json!({"name": angle, "kind": "angle", "instance": true, "value": 90}));
    parameters.extend(extra);
    // A pipe's elbow turns a little past square too: a stack's foot onto a drain that falls (the solver's pitch).
    let most = if kit.carrier == "pipe" { 90.0 + super::solve::PITCH } else { 90.0 };
    let mut routing = json!({
        "carrier": kit.carrier, "part": "elbow", "angle": angle, "angle_range": [5.0, most], "sizes": [sec.names(), sec.names()]
    });
    if kit.carrier == "cabletray" {
        routing["orientation"] = json!(match bend {
            Bend::Level => "horizontal",
            Bend::Up => "vertical_inside",
            Bend::Down => "vertical_outside",
        });
    }
    kit.family("bend", parameters, types, forms, vec![kit.line(symbol)], connectors, routing)
}

/// A straight piece of `sec` along x from `a` to `b`, `grow` a side bigger.
fn along_x(sec: &Sec, grow: &str, a: &str, b: &str) -> Value {
    extrusion(sec, grow, "yz", a, b)
}

/// A straight piece of `sec` along y from `a` to `b`.
fn along_y(sec: &Sec, grow: &str, a: &str, b: &str) -> Value {
    extrusion(sec, grow, "xz", a, b)
}

fn extrusion(sec: &Sec, grow: &str, plane: &str, a: &str, b: &str) -> Value {
    json!({"plane": plane, "sketch": sec.outline(grow, false), "from": a, "to": b})
}

/// A tee (`cross` false) or a cross of main `main` and branch `branch`: the branch along +y (and −y).
fn junction(kit: &Kit, main: &Sec, branch: &Sec, types: Value, cross: bool) -> Value {
    let (ga, gb) = ((kit.grow)(&main.across()), (kit.grow)(&branch.across()));
    let l = format!("({} / 2 + {})", branch.across(), (kit.collar)(&branch.across()));
    let lb = format!("({} / 2 + {})", main.across(), (kit.collar)(&main.across()));
    let neg = |e: &str| format!("-{e}");
    let mut forms = vec![along_x(main, &ga, &neg(&l), &l)];
    let start = if cross { neg(&lb) } else { zero() };
    forms.push(along_y(branch, &gb, &start, &lb));
    if kit.open {
        forms = forms.into_iter().map(|f| at_detail(f, false)).collect();
        forms.extend(tray_junction(main, branch, &l, &lb, cross));
    }
    let mut connectors = vec![
        main.connector(kit.connector, [neg(&l), zero(), zero()], [s("-1"), zero(), zero()]),
        main.connector(kit.connector, [l.clone(), zero(), zero()], [s("1"), zero(), zero()]),
        branch.connector(kit.connector, [zero(), lb.clone(), zero()], [zero(), s("1"), zero()]),
    ];
    let tick = format!("{} / 4", branch.across());
    let half = format!("{lb} / 2");
    let mut symbols = vec![
        kit.line(vec![[neg(&l), zero()], [l.clone(), zero()]]),
        kit.line(vec![[zero(), if cross { neg(&lb) } else { zero() }], [zero(), lb.clone()]]),
        kit.line(vec![[neg(&tick), half.clone()], [tick.clone(), half.clone()]]),
    ];
    let mut sizes = vec![main.names(), main.names(), branch.names()];
    if cross {
        connectors.push(branch.connector(kit.connector, [zero(), neg(&lb), zero()], [zero(), s("-1"), zero()]));
        symbols.push(kit.line(vec![[neg(&tick), neg(&half)], [tick, neg(&half)]]));
        sizes.push(branch.names());
    }
    let mut parameters = main.parameters();
    parameters.extend(branch.parameters());
    let part = if cross { "cross" } else { "tee" };
    let routing = json!({"carrier": kit.carrier, "part": part, "sizes": sizes});
    kit.family(part, parameters, types, forms, symbols, connectors, routing)
}

/// A tray's tee or cross at Fine: the floors of its run and of its branches, and their sides, the run's broken where a
/// branch opens into it. The run reaches `l` either way, a branch `lb`.
fn tray_junction(main: &Sec, branch: &Sec, l: &str, lb: &str, cross: bool) -> Vec<Value> {
    let ((w, h), (bw, bh)) = (main.sides(), branch.sides());
    let half = |x: &str| (format!("-{x} / 2"), format!("{x} / 2"));
    let ((y0, y1), (z0, z1)) = (half(&w), half(&h));
    let ((x0, x1), (bz0, bz1)) = (half(&bw), half(&bh));
    let (floor, branch_floor) = (format!("{z0} + {SHEET}"), format!("{bz0} + {SHEET}"));
    let nl = format!("-{l}");
    let mut out = vec![plate((&nl, l), (&y0, &y1), (&z0, &floor))];
    for side in ["", "-"] {
        // This side's face of the run, and a sheet in from it.
        let (face, inner) = if side.is_empty() { (y1.clone(), format!("{y1} - {SHEET}")) } else { (y0.clone(), format!("{y0} + {SHEET}")) };
        let y: (&str, &str) = if side.is_empty() { (&inner, &face) } else { (&face, &inner) };
        if !side.is_empty() && !cross {
            out.push(plate((&nl, l), y, (&z0, &z1)));
            continue;
        }
        out.push(plate((&nl, &x0), y, (&z0, &z1)));
        out.push(plate((&x1, l), y, (&z0, &z1)));
        let far = format!("{side}{lb}");
        let y: (&str, &str) = if side.is_empty() { (&face, &far) } else { (&far, &face) };
        out.push(plate((&x0, &x1), y, (&bz0, &branch_floor)));
        out.push(plate((&x0, &format!("{x0} + {SHEET}")), y, (&bz0, &bz1)));
        out.push(plate((&format!("{x1} - {SHEET}"), &x1), y, (&bz0, &bz1)));
    }
    out.into_iter().map(|f| at_detail(f, true)).collect()
}

/// A wye: main `main` along x, branch `branch` turning from +x toward +y by `angle`.
fn wye(kit: &Kit, main: &Sec, branch: &Sec, angle: &str, types: Value) -> Value {
    let (ga, gb) = ((kit.grow)(&main.across()), (kit.grow)(&branch.across()));
    // The main reaches past where the branch leaves it; the branch past the main's side, at any angle in its range.
    let l = format!("({} / 2 / sin({angle}) + {})", branch.across(), (kit.collar)(&branch.across()));
    let lb = format!("({} / 2 / sin({angle}) + {})", main.across(), (kit.collar)(&main.across()));
    let (c, sn) = (format!("cos({angle})"), format!("sin({angle})"));
    let neg = |e: &str| format!("-{e}");
    let forms = vec![
        along_x(main, &ga, &neg(&l), &l),
        json!({
            "sketch": [{"start": [0, 0], "end": [format!("{lb} * {c}"), format!("{lb} * {sn}")]}],
            "sweep": {"profile": branch.outline(&gb, false)}
        }),
    ];
    let connectors = vec![
        main.connector(kit.connector, [neg(&l), zero(), zero()], [s("-1"), zero(), zero()]),
        main.connector(kit.connector, [l.clone(), zero(), zero()], [s("1"), zero(), zero()]),
        branch.connector(kit.connector, [format!("{lb} * {c}"), format!("{lb} * {sn}"), zero()], [c.clone(), sn.clone(), zero()]),
    ];
    let symbols = vec![
        kit.line(vec![[neg(&l), zero()], [l.clone(), zero()]]),
        kit.line(vec![[zero(), zero()], [format!("{lb} * {c}"), format!("{lb} * {sn}")]]),
    ];
    let mut parameters = main.parameters();
    parameters.extend(branch.parameters());
    parameters.push(json!({"name": angle, "kind": "angle", "instance": true, "value": 45}));
    let routing = json!({
        "carrier": kit.carrier, "part": "wye", "angle": angle, "angle_range": [15, 75],
        "sizes": [main.names(), main.names(), branch.names()]
    });
    kit.family("wye", parameters, types, forms, symbols, connectors, routing)
}

/// A drain's sanitary tee: a tee whose branch sweeps into the run toward +x, the way the flow goes on (the solver sets
/// its inlet, connector 1, on the run's higher side), so what comes down the branch turns with the flow.
fn sanitary_tee(kit: &Kit, main: &Sec, branch: &Sec, types: Value) -> Value {
    let (ga, gb) = ((kit.grow)(&main.across()), (kit.grow)(&branch.across()));
    // The sweep's radius clears its own profile, so it never folds over itself; the run reaches past where it lands.
    let r = format!("({} / 2 + {gb} + 5)", branch.across());
    let l = format!("max({} / 2 + {}, {r} + {})", branch.across(), (kit.collar)(&branch.across()), (kit.collar)(&branch.across()));
    let lb = format!("max({} / 2 + {}, {r} + 10)", main.across(), (kit.collar)(&main.across()));
    let neg = |e: &str| format!("-({e})");
    let forms = vec![
        along_x(main, &ga, &neg(&l), &l),
        json!({
            "sketch": [
                {"start": [0, lb.clone()], "end": [0, r.clone()]},
                {"start": [0, r.clone()], "end": [r.clone(), 0], "turn": 90}
            ],
            "sweep": {"profile": branch.outline(&gb, false)}
        }),
    ];
    let connectors = vec![
        main.connector(kit.connector, [neg(&l), zero(), zero()], [s("-1"), zero(), zero()]),
        main.connector(kit.connector, [l.clone(), zero(), zero()], [s("1"), zero(), zero()]),
        branch.connector(kit.connector, [zero(), lb.clone(), zero()], [zero(), s("1"), zero()]),
    ];
    // Its single line: the run, and the branch's sweep into it.
    let mut sweep = vec![[zero(), lb.clone()], [zero(), r.clone()]];
    for k in 1..4 {
        let phi = format!("({} * {k} / 4)", 90);
        sweep.push([format!("{r} * (1 - cos({phi}))"), format!("{r} * (1 - sin({phi}))")]);
    }
    sweep.push([r.clone(), zero()]);
    let symbols = vec![kit.line(vec![[neg(&l), zero()], [l.clone(), zero()]]), kit.line(sweep)];
    let mut parameters = main.parameters();
    parameters.extend(branch.parameters());
    let routing = json!({"carrier": kit.carrier, "part": "tee", "sizes": [main.names(), main.names(), branch.names()]});
    kit.family("tee", parameters, types, forms, symbols, connectors, routing)
}

/// A combination wye: a 45° wye with a bend on its branch, so the branch comes in at `angle` (90° in its usual form, a
/// combination wye and eighth bend). The branch leaves the run at 45° upstream of the joint's point and turns on a bend
/// of its own diameter's radius onto the line out of that point, as the convention asks of a wye's third connector.
fn combination_wye(kit: &Kit, main: &Sec, branch: &Sec, angle: &str, types: Value) -> Value {
    let (ga, gb) = ((kit.grow)(&main.across()), (kit.grow)(&branch.across()));
    let a = angle;
    let h = "0.70710678";
    // The 45° leg, long enough to clear the run; the bend's radius; where the leg leaves the run (s0, upstream).
    let q = format!("({} * {h} + {})", main.across(), (kit.collar)(&main.across()));
    let r = format!("({})", branch.across());
    let ey = format!("({q} * {h} + {r} * ({h} - cos({a})))");
    let s0 = format!("({ey} * cos({a}) / sin({a}) - {q} * {h} - {r} * (sin({a}) - {h}))");
    let p1 = [format!("({s0} + {q} * {h})"), format!("({q} * {h})")];
    let ex = format!("({s0} + {q} * {h} + {r} * (sin({a}) - {h}))");
    let e = format!("({ex} * cos({a}) + {ey} * sin({a}))");
    let lb = format!("({e} + {})", (kit.collar)(&branch.across()));
    let l = format!("(-{s0} + {} * {h} + {})", branch.across(), (kit.collar)(&branch.across()));
    let out = [format!("{lb} * cos({a})"), format!("{lb} * sin({a})")];
    let neg = |x: &str| format!("-{x}");
    let forms = vec![
        along_x(main, &ga, &neg(&l), &l),
        json!({
            "sketch": [
                {"start": [s0.clone(), 0], "end": p1.clone()},
                {"start": p1.clone(), "end": [ex.clone(), ey.clone()], "turn": format!("({a}) - 45")},
                {"start": [ex.clone(), ey.clone()], "end": out.clone()}
            ],
            "sweep": {"profile": branch.outline(&gb, false)}
        }),
    ];
    let connectors = vec![
        main.connector(kit.connector, [neg(&l), zero(), zero()], [s("-1"), zero(), zero()]),
        main.connector(kit.connector, [l.clone(), zero(), zero()], [s("1"), zero(), zero()]),
        branch.connector(kit.connector, [out[0].clone(), out[1].clone(), zero()], [format!("cos({a})"), format!("sin({a})"), zero()]),
    ];
    let symbols = vec![
        kit.line(vec![[neg(&l), zero()], [l.clone(), zero()]]),
        kit.line(vec![[s0.clone(), zero()], p1.clone(), [ex.clone(), ey.clone()], out.clone()]),
    ];
    let mut parameters = main.parameters();
    parameters.extend(branch.parameters());
    parameters.push(json!({"name": angle, "kind": "angle", "instance": true, "value": 90}));
    let routing = json!({
        "carrier": kit.carrier, "part": "wye", "angle": angle, "angle_range": [50, 90],
        "sizes": [main.names(), main.names(), branch.names()]
    });
    kit.family("wye", parameters, types, forms, symbols, connectors, routing)
}

/// A transition from `from` (at −x) to `to` (at +x): a blend between their sections. With `side`, the parameter of the
/// steepest its sides may slope from the axis (a duct's, set from the mechanical code), the blend is as long as that slope
/// asks of the widest change, with a collar past each end.
fn transition(kit: &Kit, from: &Sec, to: &Sec, types: Value, side: Option<&str>) -> Value {
    let (ga, gb) = ((kit.grow)(&from.across()), (kit.grow)(&to.across()));
    let collar = (kit.collar)(&from.across());
    let (half, l) = match side {
        Some(a) => {
            let ((fw, fd), (tw, td)) = (from.sides(), to.sides());
            let half = format!("max(max(abs({fw} - {tw}), abs({fd} - {td})) / 4 / tan({a}), 5)");
            (half.clone(), format!("({half} + {collar})"))
        }
        None => {
            let l = format!("(max({}, {}) * 0.5 + {collar})", from.across(), to.across());
            (l.clone(), l)
        }
    };
    let neg = format!("-{l}");
    let mut forms = vec![
        json!({"plane": "yz", "sketch": from.outline(&ga, false), "top": to.outline(&gb, false), "from": format!("-{half}"), "to": half}),
    ];
    if side.is_some() {
        forms.push(along_x(from, &ga, &neg, &format!("-{half}")));
        forms.push(along_x(to, &gb, &half, &l));
    }
    if kit.open {
        forms = forms.into_iter().map(|f| at_detail(f, false)).collect();
        // Its floor and its two sides, each a sheet from one section's to the other's.
        let ((fw, fd), (tw, td)) = (from.sides(), to.sides());
        let sheets = |w: &str, d: &str| {
            let (y0, y1, z0, z1) = (format!("-{w} / 2"), format!("{w} / 2"), format!("-{d} / 2"), format!("{d} / 2"));
            [
                box_lines((&y0, &y1), (&z0, &format!("{z0} + {SHEET}"))),
                box_lines((&y0, &format!("{y0} + {SHEET}")), (&z0, &z1)),
                box_lines((&format!("{y1} - {SHEET}"), &y1), (&z0, &z1)),
            ]
        };
        for (a, b) in sheets(&fw, &fd).into_iter().zip(sheets(&tw, &td)) {
            forms.push(at_detail(json!({"plane": "yz", "sketch": a, "top": b, "from": format!("-{half}"), "to": half}), true));
        }
    }
    let connectors = vec![
        from.connector(kit.connector, [neg.clone(), zero(), zero()], [s("-1"), zero(), zero()]),
        to.connector(kit.connector, [l.clone(), zero(), zero()], [s("1"), zero(), zero()]),
    ];
    // Its single line, and the little triangle that says it narrows.
    let (mid, width) = (format!("{l} / 2"), format!("{} / 4", from.across()));
    let symbols = vec![
        kit.line(vec![[neg.clone(), zero()], [l.clone(), zero()]]),
        kit.line(vec![
            [format!("-{mid}"), width.clone()],
            [mid.clone(), zero()],
            [format!("-{mid}"), format!("-{width}")],
            [format!("-{mid}"), width],
        ]),
    ];
    let mut parameters = from.parameters();
    parameters.extend(to.parameters());
    let mut routing = json!({"carrier": kit.carrier, "part": "transition", "sizes": [from.names(), to.names()]});
    if let Some(a) = side {
        let most = crate::codes::library_rules::<super::carriers::DuctFittings>().transition_angle;
        parameters.push(json!({"name": a, "kind": "angle", "instance": true, "value": if most > 0.0 { most } else { 30.0 }}));
        routing["side_angle"] = json!(a);
    }
    kit.family("transition", parameters, types, forms, symbols, connectors, routing)
}

/// A union (a coupling): a sleeve over the joint of two runs of `sec`.
fn union(kit: &Kit, sec: &Sec, types: Value) -> Value {
    let g = (kit.grow)(&sec.across());
    let l = format!("({})", (kit.collar)(&sec.across()));
    let neg = format!("-{l}");
    let tick = format!("{} / 2 + {g}", sec.across());
    let forms = sec.bodies(kit, &g, false, |profile| json!({"plane": "yz", "sketch": profile, "from": neg, "to": l}));
    let connectors = vec![
        sec.connector(kit.connector, [neg.clone(), zero(), zero()], [s("-1"), zero(), zero()]),
        sec.connector(kit.connector, [l.clone(), zero(), zero()], [s("1"), zero(), zero()]),
    ];
    let symbols = vec![kit.line(vec![[neg, zero()], [l, zero()]]), kit.line(vec![[zero(), format!("-({tick})")], [zero(), tick]])];
    let routing = json!({"carrier": kit.carrier, "part": "union", "sizes": [sec.names(), sec.names()]});
    kit.family("coupling", sec.parameters(), types, forms, symbols, connectors, routing)
}

/// A cap closing a run of `sec`: its body from the connector to the joint's point.
fn cap(kit: &Kit, sec: &Sec, types: Value) -> Value {
    let g = (kit.grow)(&sec.across());
    let l = format!("({})", (kit.collar)(&sec.across()));
    let neg = format!("-{l}");
    let tick = format!("{} / 2 + {g}", sec.across());
    let mut forms = sec.bodies(kit, &g, false, |profile| json!({"plane": "yz", "sketch": profile, "from": neg, "to": "0"}));
    if kit.open {
        // The plate that closes its end.
        forms.push(at_detail(extrusion(sec, &g, "yz", &format!("-{SHEET}"), "0"), true));
    }
    let connectors = vec![sec.connector(kit.connector, [neg.clone(), zero(), zero()], [s("-1"), zero(), zero()])];
    let symbols = vec![kit.line(vec![[neg, zero()], [zero(), zero()]]), kit.line(vec![[zero(), format!("-({tick})")], [zero(), tick]])];
    let routing = json!({"carrier": kit.carrier, "part": "cap", "sizes": [sec.names()]});
    kit.family("cap", sec.parameters(), types, forms, symbols, connectors, routing)
}

/// A tap: a branch of `sec` cut into a run's side, its origin on that side, a collar up +y and a flange (`flange` mm
/// past it, a side, and `thick` thick) against the run. With `host`, the parameter of the round run's diameter it is cut
/// into, a round tap has no flat flange: its collar reaches down to the run's circle, so its base lies on it.
fn tap(kit: &Kit, sec: &Sec, flange: &str, thick: &str, types: Value, host: Option<&str>) -> Value {
    let g = (kit.grow)(&sec.across());
    let l = format!("({} + 25)", (kit.collar)(&sec.across()));
    let connectors = vec![sec.connector(kit.connector, [zero(), l.clone(), zero()], [zero(), s("1"), zero()])];
    let tick = format!("{} / 2 + {flange}", sec.across());
    let symbols =
        vec![kit.line(vec![[zero(), zero()], [zero(), l.clone()]]), kit.line(vec![[format!("-({tick})"), zero()], [tick, zero()]])];
    let mut parameters = sec.parameters();
    let mut routing = json!({"carrier": kit.carrier, "part": "tap", "sizes": [sec.names()]});
    let forms = match (host, sec) {
        (Some(m), Sec::Round { d, .. }) => {
            // How far the main's circle falls away under the collar's edge, from the top of the main.
            let (r, t) = (format!("(max({m}, {d}) / 2)"), format!("(({d}) / 2)"));
            let sag = format!("({r} - sqrt({r} * {r} - {t} * {t}))");
            parameters.push(length(m, 400.0));
            routing["host"] = json!([m]);
            vec![along_y(sec, &g, &format!("-{sag}"), &l)]
        }
        _ => vec![along_y(sec, &g, "0", &l), along_y(sec, flange, "0", thick)],
    };
    kit.family("tap", parameters, types, forms, symbols, connectors, routing)
}

/// A swing-joint riser: from a lateral's side (connector 1, facing −x, `Offset` back from the riser) along to the riser and
/// up `Rise` to a sprinkler (connector 2, facing +z). It keeps no fitting contract, so the solver never places one; a
/// sprinkler is set on it.
fn swing_joint(kit: &Kit, sec: &Sec, w: &dyn Fn(&str) -> String, types: Value) -> Value {
    let g = (kit.grow)(&sec.across());
    let (offset, rise) = (w(msg!("Offset")), w(msg!("Rise")));
    let back = format!("-{offset}");
    let forms = vec![along_x(sec, &g, &back, "0"), extrusion(sec, &g, "xy", "0", &rise)];
    let connectors = vec![
        sec.connector(kit.connector, [back.clone(), zero(), zero()], [s("-1"), zero(), zero()]),
        sec.connector(kit.connector, [zero(), zero(), rise.clone()], [zero(), zero(), s("1")]),
    ];
    let tick = format!("{} / 2 + {g}", sec.across());
    let symbols = vec![kit.line(vec![[back, zero()], [zero(), zero()]]), kit.line(vec![[format!("-({tick})"), zero()], [tick, zero()]])];
    let mut parameters = sec.parameters();
    parameters.push(json!({"name": offset, "kind": "length", "instance": true, "value": 150}));
    parameters.push(json!({"name": rise, "kind": "length", "instance": true, "value": 300}));
    kit.family("coupling", parameters, types, forms, symbols, connectors, Value::Null)
}

/// The built-in fittings, as family definitions by name, in `language`.
pub fn library(language: Language) -> Vec<(String, Value)> {
    let w = |e: &str| language.word(e).to_string();
    let standard = || json!({ w(msg!("Standard")): {} });
    let (angle, ratio, radius) = (w(msg!("Angle")), w(msg!("Radius Ratio")), w(msg!("Radius")));
    let ratio_of = |value: f64| json!({"name": ratio, "kind": "number", "value": value});
    let mut out = Vec::new();

    // Pipes: a PVC fitting's body a socket's wall bigger than its pipe, a socket of half its diameter past each end.
    let pipe = Kit {
        carrier: "pipe",
        category: "pipefitting",
        connector: "pipe",
        material: (w("Material"), w(msg!("PVC"))),
        grow: |d| format!("({d} * 0.06 + 2)"),
        collar: |d| format!("({d} * 0.5 + 10)"),
        single_at_medium: true,
        open: false,
    };
    let (nd, bd, nd2) = (w(msg!("Nominal Diameter")), w(msg!("Branch Diameter")), w(msg!("Nominal Diameter 2")));
    let main = Sec::Round { d: nd.clone(), value: 50.0 };
    let branch = Sec::Round { d: bd.clone(), value: 50.0 };
    let socket = Some(format!("({nd} * 0.5 + 10)"));
    out.push((
        w(msg!("Pipe Elbow")),
        elbow(&pipe, &main, &angle, &format!("{ratio} * {nd}"), vec![ratio_of(1.5)], standard(), socket, Bend::Level),
    ));
    out.push((w(msg!("Pipe Tee")), junction(&pipe, &main, &branch, standard(), false)));
    out.push((w(msg!("Pipe Wye")), wye(&pipe, &main, &branch, &angle, standard())));
    out.push((w(msg!("Pipe Sanitary Tee")), sanitary_tee(&pipe, &main, &branch, standard())));
    out.push((w(msg!("Pipe Combination Wye")), combination_wye(&pipe, &main, &branch, &angle, standard())));
    out.push((w(msg!("Pipe Cross")), junction(&pipe, &main, &branch, standard(), true)));
    out.push((w(msg!("Pipe Reducer")), transition(&pipe, &main, &Sec::Round { d: nd2, value: 40.0 }, standard(), None)));
    out.push((w(msg!("Pipe Coupling")), union(&pipe, &main, standard())));
    out.push((w(msg!("Pipe Cap")), cap(&pipe, &main, standard())));
    out.push((
        w(msg!("Pipe Saddle Tap")),
        tap(&pipe, &Sec::Round { d: nd.clone(), value: 25.0 }, &format!("{nd} * 0.4 + 10"), "15", standard(), None),
    ));

    // Irrigation: insert fittings for PE pipe, a barbed body a little bigger than its pipe and a long insert past each end;
    // a short-radius elbow; and the swing-joint riser a sprinkler stands on (no contract: the solver never places one).
    let irrigation = Kit {
        carrier: "pipe",
        category: "pipefitting",
        connector: "pipe",
        material: (w("Material"), w(msg!("PVC"))),
        grow: |d| format!("({d} * 0.12 + 2)"),
        collar: |d| format!("({d} * 0.8 + 10)"),
        single_at_medium: true,
        open: false,
    };
    let insert = Some(format!("({nd} * 0.8 + 10)"));
    out.push((
        w(msg!("Insert Elbow")),
        elbow(&irrigation, &main, &angle, &format!("{ratio} * {nd}"), vec![ratio_of(1.0)], standard(), insert, Bend::Level),
    ));
    out.push((w(msg!("Insert Tee")), junction(&irrigation, &main, &branch, standard(), false)));
    out.push((w(msg!("Irrigation End Cap")), cap(&irrigation, &main, standard())));
    out.push((
        w(msg!("Irrigation Saddle Tap")),
        tap(&irrigation, &Sec::Round { d: nd.clone(), value: 20.0 }, &format!("{nd} * 0.4 + 10"), "10", standard(), None),
    ));
    out.push((w(msg!("Swing Joint Riser")), swing_joint(&irrigation, &main, &w, standard())));

    // Ducts, round and rectangular: galvanised sheet, its body its duct's size, a collar past each joint.
    let duct = Kit {
        carrier: "duct",
        category: "ductfitting",
        connector: "duct",
        material: (w("Material"), w("Metal")),
        grow: |_| s("0"),
        collar: |_| s("50"),
        single_at_medium: false,
        open: false,
    };
    let (d, bd, d2) = (w("Diameter"), w(msg!("Branch Diameter")), w(msg!("Diameter 2")));
    let round = Sec::Round { d: d.clone(), value: 200.0 };
    let round_branch = Sec::Round { d: bd, value: 150.0 };
    out.push((
        w(msg!("Round Duct Elbow")),
        elbow(&duct, &round, &angle, &format!("{ratio} * {d}"), vec![ratio_of(1.5)], standard(), None, Bend::Level),
    ));
    out.push((w(msg!("Round Duct Tee")), junction(&duct, &round, &round_branch, standard(), false)));
    out.push((w(msg!("Round Duct Wye")), wye(&duct, &round, &round_branch, &angle, standard())));
    out.push((w(msg!("Round Duct Cross")), junction(&duct, &round, &round_branch, standard(), true)));
    let side = w(msg!("Side Angle"));
    out.push((w(msg!("Round Duct Reducer")), transition(&duct, &round, &Sec::Round { d: d2, value: 160.0 }, standard(), Some(&side))));
    out.push((w(msg!("Round Duct Coupling")), union(&duct, &round, standard())));
    out.push((w(msg!("Round Duct Cap")), cap(&duct, &round, standard())));
    let main_d = w(msg!("Main Diameter"));
    out.push((w(msg!("Round Duct Tap")), tap(&duct, &Sec::Round { d: d.clone(), value: 150.0 }, "25", "3", standard(), Some(&main_d))));

    let (width, depth) = (w("Width"), w("Depth"));
    let (bw, bh) = (w(msg!("Branch Width")), w(msg!("Branch Depth")));
    let (w2, h2) = (w(msg!("Width 2")), w(msg!("Depth 2")));
    let rect = Sec::Rect { w: width.clone(), h: depth.clone(), values: [400.0, 200.0] };
    let rect_branch = Sec::Rect { w: bw, h: bh, values: [300.0, 200.0] };
    // A radius elbow's types, one for each ratio the mechanical code tries (`mechanical.duct_fittings`).
    let duct_code = crate::codes::library_rules::<super::carriers::DuctFittings>();
    let mut ratios = serde_json::Map::new();
    for r in &duct_code.elbow_ratios {
        ratios.insert(super::carriers::ratio_name(*r), json!({&ratio: r}));
    }
    let first = duct_code.elbow_ratios.first().copied().unwrap_or(1.0);
    let ratios = if ratios.is_empty() { standard() } else { Value::Object(ratios) };
    out.push((
        w(msg!("Rectangular Duct Elbow")),
        elbow(&duct, &rect, &angle, &format!("{ratio} * {width}"), vec![ratio_of(first)], ratios, None, Bend::Level),
    ));
    out.push((w(msg!("Rectangular Duct Square Throat Elbow")), square_throat(&duct, &rect, &angle, standard())));
    out.push((w(msg!("Rectangular Duct Tee")), junction(&duct, &rect, &rect_branch, standard(), false)));
    out.push((w(msg!("Rectangular Duct Wye")), wye(&duct, &rect, &rect_branch, &angle, standard())));
    out.push((w(msg!("Rectangular Duct Cross")), junction(&duct, &rect, &rect_branch, standard(), true)));
    out.push((
        w(msg!("Rectangular Duct Transition")),
        transition(&duct, &rect, &Sec::Rect { w: w2, h: h2, values: [300.0, 200.0] }, standard(), Some(&side)),
    ));
    out.push((
        w(msg!("Rectangular to Round Transition")),
        transition(&duct, &rect, &Sec::Round { d: w(msg!("Diameter 2")), value: 250.0 }, standard(), Some(&side)),
    ));
    out.push((w(msg!("Rectangular Duct Coupling")), union(&duct, &rect, standard())));
    out.push((w(msg!("Rectangular Duct Cap")), cap(&duct, &rect, standard())));
    out.push((
        w(msg!("Rectangular Duct Tap")),
        tap(&duct, &Sec::Rect { w: width.clone(), h: depth.clone(), values: [300.0, 150.0] }, "25", "3", standard(), None),
    ));

    // Cable trays: their body their tray's section, the bends' radius their type's.
    let tray = Kit {
        carrier: "cabletray",
        category: "cabletrayfitting",
        connector: "tray",
        material: (w("Material"), w("Metal")),
        grow: |_| s("0"),
        collar: |_| s("100"),
        single_at_medium: false,
        open: true,
    };
    let tray_sec = Sec::Rect { w: width.clone(), h: depth.clone(), values: [300.0, 100.0] };
    let tray_branch = Sec::Rect { w: w(msg!("Branch Width")), h: w(msg!("Branch Depth")), values: [300.0, 100.0] };
    // Its bends' types, one for each radius the electrical code gives (`electrical.cable_tray_bends`).
    let tray_radii = crate::codes::library_rules::<super::carriers::CableTrayBends>().radii.clone();
    let radii = || {
        let mut o = serde_json::Map::new();
        for r in &tray_radii {
            o.insert(format!("R{r}"), json!({&radius: r}));
        }
        if o.is_empty() { standard() } else { Value::Object(o) }
    };
    let radius_parameter = || json!({"name": radius, "value": tray_radii.first().copied().unwrap_or(300.0)});
    for (name, bend) in [
        (msg!("Cable Tray Horizontal Bend"), Bend::Level),
        (msg!("Cable Tray Vertical Inside Bend"), Bend::Up),
        (msg!("Cable Tray Vertical Outside Bend"), Bend::Down),
    ] {
        out.push((w(name), elbow(&tray, &tray_sec, &angle, &radius, vec![radius_parameter()], radii(), None, bend)));
    }
    out.push((w(msg!("Cable Tray Tee")), junction(&tray, &tray_sec, &tray_branch, standard(), false)));
    out.push((w(msg!("Cable Tray Cross")), junction(&tray, &tray_sec, &tray_branch, standard(), true)));
    out.push((
        w(msg!("Cable Tray Reducer")),
        transition(&tray, &tray_sec, &Sec::Rect { w: w(msg!("Width 2")), h: w(msg!("Depth 2")), values: [200.0, 100.0] }, standard(), None),
    ));

    let splice = Kit { grow: |_| s(SHEET), ..tray };
    out.push((w(msg!("Cable Tray Coupler")), union(&splice, &tray_sec, standard())));
    out.push((w(msg!("Cable Tray End Cap")), cap(&splice, &tray_sec, standard())));

    // Conduits: a PVC elbow bent on a radius of several diameters, and the coupling that joins two lengths.
    let conduit = Kit {
        carrier: "conduit",
        category: "conduitfitting",
        connector: "conduit",
        material: (w("Material"), w(msg!("PVC"))),
        grow: |d| format!("({d} * 0.08 + 1)"),
        collar: |d| format!("({d} * 0.75 + 10)"),
        single_at_medium: true,
        open: false,
    };
    let conduit_sec = Sec::Round { d: nd.clone(), value: 25.0 };
    out.push((w(msg!("Conduit Elbow")), conduit_elbow(&conduit, &conduit_sec, &angle, &radius, standard())));
    let conduit_branch = Sec::Round { d: w(msg!("Branch Diameter")), value: 25.0 };
    out.push((w(msg!("Conduit Tee")), junction(&conduit, &conduit_sec, &conduit_branch, standard(), false)));
    out.push((w(msg!("Conduit Cross")), junction(&conduit, &conduit_sec, &conduit_branch, standard(), true)));
    out.push((
        w(msg!("Conduit Reducer")),
        transition(&conduit, &conduit_sec, &Sec::Round { d: w(msg!("Nominal Diameter 2")), value: 20.0 }, standard(), None),
    ));
    out.push((w(msg!("Conduit Coupling")), union(&conduit, &conduit_sec, standard())));
    out.push((w(msg!("Conduit Cap")), cap(&conduit, &conduit_sec, standard())));
    out
}

/// A conduit's elbow: bent on `radius`, an instance parameter the solver sets to the electrical code's least bend radius
/// for the conduit's size (`electrical.conduit_bends`).
fn conduit_elbow(kit: &Kit, sec: &Sec, angle: &str, radius: &str, types: Value) -> Value {
    let least = crate::codes::library_rules::<super::carriers::ConduitBends>().rows.first().map_or(100.0, |r| r.radius);
    let parameter = json!({"name": radius, "instance": true, "value": least});
    let mut v = elbow(kit, sec, angle, radius, vec![parameter], types, None, Bend::Level);
    v["routing"]["radius"] = json!(radius);
    v
}

/// A rectangular duct's square-throat elbow: two straights meeting at the joint's point, mitred where they meet, with
/// turning vanes along the mitre (three blades, each turning by the elbow's angle).
fn square_throat(kit: &Kit, sec: &Sec, angle: &str, types: Value) -> Value {
    let l = format!("({} / 2 * tan(({angle}) / 2) + {})", sec.across(), (kit.collar)(&sec.across()));
    let (c, sn) = (format!("cos({angle})"), format!("sin({angle})"));
    let neg = format!("-{l}");
    let out = [format!("{l} * {c}"), format!("{l} * {sn}")];
    let mut forms = vec![json!({
        "sketch": [{"start": [&neg, 0], "end": [0, 0]}, {"start": [0, 0], "end": out}],
        "sweep": {"profile": sec.outline("0", false)}
    })];
    // The vanes: along the mitre, whose line runs (−sin(A/2), cos(A/2)) through the origin across the duct's width,
    // each an arc of a sixth of the width turning by the angle, a blade 1.5 mm thick and as deep as the duct.
    let (w, h) = sec.sides();
    let reach = format!("({w} / 2 / cos(({angle}) / 2))");
    let chord = format!("({w} / 6 * tan(({angle}) / 2))");
    for f in ["-0.5", "0", "0.5"] {
        let (mx, my) = (format!("(-({f}) * {reach} * sin(({angle}) / 2))"), format!("(({f}) * {reach} * cos(({angle}) / 2))"));
        forms.push(json!({
            "sketch": [{
                "start": [format!("{mx} - {chord}"), my.clone()],
                "end": [format!("{mx} + {chord} * {c}"), format!("{my} + {chord} * {sn}")],
                "turn": angle
            }],
            "sweep": {"profile": rectangle("0.75", &format!("{h} / 2"))}
        }));
    }
    let connectors = vec![
        sec.connector(kit.connector, [neg.clone(), zero(), zero()], [s("-1"), zero(), zero()]),
        sec.connector(kit.connector, [out[0].clone(), out[1].clone(), zero()], [c.clone(), sn.clone(), zero()]),
    ];
    let symbols = vec![kit.line(vec![[neg, zero()], [zero(), zero()], [out[0].clone(), out[1].clone()]])];
    let mut parameters = sec.parameters();
    parameters.push(json!({"name": angle, "kind": "angle", "instance": true, "value": 90}));
    let routing = json!({
        "carrier": kit.carrier, "part": "elbow", "angle": angle, "angle_range": [5, 90], "sizes": [sec.names(), sec.names()]
    });
    kit.family("bend", parameters, types, forms, symbols, connectors, routing)
}

/// The segments of the starter drain: a building's PVC sewage pipe (NBR 5688) up to DN 150, and PVC-U sewer pipe
/// (EN 1401-1) above it.
const SEWER_SMALL: &str = "PVC esgoto (NBR 5688)";
const SEWER_LARGE: &str = "PVC-U SN4 sewer (EN 1401-1)";

/// The starter drain's preference: its two segments, where the codes define them, and its junctions as a drain takes them
/// (the plumbing code's fittings by direction refuse what its rules don't): a 45° wye where a branch is drawn at 45°, a
/// sanitary tee where a horizontal branch drops into a stack, a combination wye for a square branch otherwise.
fn sewer(p: &mut super::RoutingPreference, segments: &std::collections::BTreeMap<String, super::Segment>, w: &dyn Fn(&str) -> String) {
    use super::dwv::Orientation::{Horizontal, Vertical};
    use super::{FittingRule, SegmentRange, When};
    let mut ranges = Vec::new();
    if segments.contains_key(SEWER_SMALL) {
        ranges.push(SegmentRange { segment: SEWER_SMALL.into(), min: None, max: Some(150.0) });
    }
    if segments.contains_key(SEWER_LARGE) {
        let min = if ranges.is_empty() { None } else { Some(200.0) };
        ranges.push(SegmentRange { segment: SEWER_LARGE.into(), min, max: None });
    }
    if !ranges.is_empty() {
        p.segments = ranges;
    }
    let rule = |name: &str, when: Option<When>| FittingRule { family: w(name), when, ..Default::default() };
    let drop = When { domain: Vec::new(), from: Some(Horizontal), to: Some(Vertical), fits: false };
    p.junction = vec![
        rule(msg!("Pipe Wye"), None),
        rule(msg!("Pipe Sanitary Tee"), Some(drop)),
        rule(msg!("Pipe Combination Wye"), None),
        rule(msg!("Pipe Tee"), None),
    ];
}

/// A rectangular duct's elbows as the mechanical code orders them (`mechanical.duct_fittings`): a radius elbow of each ratio
/// it tries, in order, each only where it fits, then the square throat with vanes, which takes off least. A ratio the
/// elbow family has no type for is passed over.
fn elbows_by_code(p: &mut super::RoutingPreference, m: &crate::model::Model, w: &dyn Fn(&str) -> String) {
    use super::{FittingRule, When};
    let (radius, square) = (w(msg!("Rectangular Duct Elbow")), w(msg!("Rectangular Duct Square Throat Elbow")));
    let Some(family) = m.families.get(&radius) else { return };
    let mut rules: Vec<FittingRule> = m
        .rules::<super::carriers::DuctFittings>()
        .elbow_ratios
        .iter()
        .map(|r| super::carriers::ratio_name(*r))
        .filter(|t| family.types.contains_key(t))
        .map(|t| FittingRule {
            family: radius.clone(),
            type_name: Some(t),
            when: Some(When { fits: true, ..Default::default() }),
            ..Default::default()
        })
        .collect();
    rules.push(FittingRule { family: square, ..Default::default() });
    p.elbow = rules;
}

/// The built-in fittings of a carrier's round or rectangular section, by the part they play: elbows, junctions, crosses,
/// transitions, unions, caps and taps, each part's in the order they are tried.
type Parts = [&'static [&'static str]; 7];

const PIPE: Parts = [
    &[msg!("Pipe Elbow")],
    &[msg!("Pipe Tee"), msg!("Pipe Wye")],
    &[msg!("Pipe Cross")],
    &[msg!("Pipe Reducer")],
    &[msg!("Pipe Coupling")],
    &[msg!("Pipe Cap")],
    &[msg!("Pipe Saddle Tap")],
];
const ROUND_DUCT: Parts = [
    &[msg!("Round Duct Elbow")],
    &[msg!("Round Duct Tee"), msg!("Round Duct Wye")],
    &[msg!("Round Duct Cross")],
    &[msg!("Round Duct Reducer"), msg!("Rectangular to Round Transition")],
    &[msg!("Round Duct Coupling")],
    &[msg!("Round Duct Cap")],
    &[msg!("Round Duct Tap")],
];
const RECT_DUCT: Parts = [
    &[msg!("Rectangular Duct Elbow"), msg!("Rectangular Duct Square Throat Elbow")],
    &[msg!("Rectangular Duct Tee"), msg!("Rectangular Duct Wye")],
    &[msg!("Rectangular Duct Cross")],
    &[msg!("Rectangular Duct Transition"), msg!("Rectangular to Round Transition")],
    &[msg!("Rectangular Duct Coupling")],
    &[msg!("Rectangular Duct Cap")],
    &[msg!("Rectangular Duct Tap")],
];
const TRAY: Parts = [
    &[msg!("Cable Tray Horizontal Bend"), msg!("Cable Tray Vertical Inside Bend"), msg!("Cable Tray Vertical Outside Bend")],
    &[msg!("Cable Tray Tee")],
    &[msg!("Cable Tray Cross")],
    &[msg!("Cable Tray Reducer")],
    &[msg!("Cable Tray Coupler")],
    &[msg!("Cable Tray End Cap")],
    &[],
];
const CONDUIT: Parts = [
    &[msg!("Conduit Elbow")],
    &[msg!("Conduit Tee")],
    &[msg!("Conduit Cross")],
    &[msg!("Conduit Reducer")],
    &[msg!("Conduit Coupling")],
    &[msg!("Conduit Cap")],
    &[],
];

/// The routing preference a type of `carrier` has unless it is given another: the built-in fittings of every part, those of
/// a `round` section or a rectangular one, over `segments` (none, a type of one size). Only what the project has: a family
/// it lacks (a project made before it) is left out, which [`load`] brings in.
pub fn standard(
    m: &crate::model::Model,
    carrier: super::Carrier,
    round: bool,
    segments: Vec<super::SegmentRange>,
) -> super::RoutingPreference {
    use super::{Carrier, FittingRule};
    let w = |e: &str| m.language.word(e).to_string();
    let parts = match (carrier, round) {
        (Carrier::Pipe, _) => PIPE,
        (Carrier::Duct, true) => ROUND_DUCT,
        (Carrier::Duct, false) => RECT_DUCT,
        (Carrier::CableTray, _) => TRAY,
        (Carrier::Conduit, _) => CONDUIT,
    };
    let [elbow, junction, cross, transition, union, cap, tap] =
        parts.map(|names| names.iter().map(|n| FittingRule { family: w(n), ..Default::default() }).collect::<Vec<_>>());
    let mut p = super::RoutingPreference {
        carrier,
        segments,
        elbow,
        junction,
        cross,
        transition,
        union,
        cap,
        tap,
        preferred_junction: Default::default(),
        angles: Vec::new(),
        bend_in_run: false,
    };
    if carrier == Carrier::Duct && !round {
        elbows_by_code(&mut p, m, &w);
    }
    let fits = |group: &str, r: &FittingRule| {
        m.families.get(&r.family).and_then(|f| f.routing.as_ref()).is_some_and(|x| x.carrier == carrier && x.part.group() == group)
    };
    let kept: Vec<(&'static str, Vec<FittingRule>)> =
        p.groups().iter().map(|(g, rules)| (*g, rules.iter().filter(|r| fits(g, r)).cloned().collect())).collect();
    for (group, rules) in kept {
        match group {
            "elbow" => p.elbow = rules,
            "junction" => p.junction = rules,
            "cross" => p.cross = rules,
            "transition" => p.transition = rules,
            "union" => p.union = rules,
            "cap" => p.cap = rules,
            _ => p.tap = rules,
        }
    }
    p
}

/// The built-in fittings of `carrier` the project lacks, put among its families, named in its language.
pub fn load(m: &mut crate::model::Model, carrier: super::Carrier) {
    for (name, definition) in library(m.language) {
        if m.families.contains_key(&name) {
            continue;
        }
        let Ok(f) = serde_json::from_value::<crate::family::Family>(definition) else { continue };
        if f.routing.as_ref().is_some_and(|r| r.carrier == carrier) {
            m.families.insert(name, f);
        }
    }
}

/// The system the runs of starter type `name` of `carrier` are of.
fn system_of(carrier: super::Carrier, name: &str) -> &'static str {
    use super::Carrier;
    match (carrier, name) {
        (Carrier::Pipe, "PVC Sewer" | "PVC 110") => "Sanitary",
        (Carrier::Pipe, "Copper" | "Copper 22") => "Domestic Hot Water",
        (Carrier::Pipe, _) => "Domestic Cold Water",
        (Carrier::Duct, _) => "Supply Air",
        (Carrier::CableTray | Carrier::Conduit, _) => "Power",
    }
}

/// The starter pipe, duct, tray and conduit types of one size, given the built-in fittings and their systems.
pub fn complete(m: &mut crate::model::Model) {
    for carrier in super::Carrier::ALL {
        let systems = m.systems(carrier);
        let names: Vec<(String, bool)> =
            m.types.runs.get(carrier.category()).into_iter().flatten().map(|(n, t)| (n.clone(), t.round)).collect();
        for (name, round) in names {
            let system = Some(system_of(carrier, &name)).filter(|s| systems.contains_key(*s)).unwrap_or_default();
            let routing = standard(m, carrier, round, Vec::new());
            let Some(t) = m.types.runs.get_mut(carrier.category()).and_then(|ts| ts.get_mut(&name)) else { continue };
            t.routing.get_or_insert(routing);
            t.system = system.to_string();
        }
    }
}

/// The run types a new project starts with whose routing preferences take their sizes from a segment and name the built-in
/// fittings: for each, its category, its name and the type. One whose segment the project's codes don't define is left out.
pub fn run_types(m: &crate::model::Model, language: Language) -> Vec<(&'static str, String, crate::model::RunType)> {
    use super::{Carrier, SegmentRange};
    let w = |e: &str| language.word(e).to_string();
    let starters = [
        (Carrier::Pipe, "PVC Water", "PVC soldável (NBR 5648)", "PVC"),
        (Carrier::Pipe, "PVC Sewer", SEWER_SMALL, "PVC"),
        (Carrier::Pipe, "PE Water", "PE 100 SDR 11", "PVC"),
        (Carrier::Pipe, "Copper", "Copper R250", "Copper"),
        (Carrier::Pipe, "Steel EN 10255", "Steel EN 10255 M", "Metal"),
        (Carrier::Duct, "Round Duct", "Galvanised Steel Round", "Metal"),
        (Carrier::Duct, "Rectangular Duct", "Galvanised Steel Rectangular", "Metal"),
        (Carrier::CableTray, "Ladder Tray", "Ladder Tray", "Metal"),
        (Carrier::CableTray, "Perforated Tray", "Perforated Tray", "Metal"),
        (Carrier::Conduit, "PVC Conduit", "PVC Rígido Roscável", "PVC"),
    ];
    let mut out = Vec::new();
    for (carrier, name, segment, material) in starters {
        let segments = m.segments(carrier);
        let Some(seg) = segments.get(segment) else { continue };
        let (width, depth, round) = match seg.sizes.first() {
            Some(z) => (z.outer, z.outer, true),
            None => match (seg.widths.first(), seg.depths.first()) {
                (Some(w), Some(d)) => (*w, *d, false),
                _ => continue,
            },
        };
        let mut routing = standard(m, carrier, round, vec![SegmentRange { segment: segment.to_string(), min: None, max: None }]);
        if name == "PVC Sewer" {
            sewer(&mut routing, &segments, &w);
        }
        // Only a preference that holds with the project's families and codes.
        if routing.check(carrier.category(), &segments, m).is_err() {
            continue;
        }
        let system = Some(system_of(carrier, name)).filter(|s| m.systems(carrier).contains_key(*s)).unwrap_or_default();
        let t = crate::model::RunType {
            routing: Some(routing),
            width,
            depth,
            round,
            material: language.word(material).into(),
            profile: None,
            clear_section: None,
            lift: 0.0,
            system: system.to_string(),
            insulation: None,
            drip: None,
            ..Default::default()
        };
        out.push((carrier.category(), name.to_string(), t));
    }
    out.extend(irrigation_types(m, language));
    out
}

/// The irrigation pipe types a new project starts with: PE laterals with insert fittings, a PVC main with a pipe's, and a drip
/// line for each the irrigation code lists, of its segment's size, its emitters giving its rate.
fn irrigation_types(m: &crate::model::Model, language: Language) -> Vec<(&'static str, String, crate::model::RunType)> {
    use super::{Carrier, FittingRule, RoutingPreference, SegmentRange};
    let w = |e: &str| language.word(e).to_string();
    let rules = |names: &[&str]| -> Vec<FittingRule> { names.iter().map(|n| FittingRule { family: w(n), ..Default::default() }).collect() };
    let segments = m.segments(Carrier::Pipe);
    let system = if m.systems(Carrier::Pipe).contains_key("Irrigation") { "Irrigation" } else { "" };
    let insert = |over: SegmentRange| RoutingPreference {
        elbow: rules(&["Insert Elbow"]),
        junction: rules(&["Insert Tee"]),
        cross: Vec::new(),
        union: rules(&["Pipe Coupling"]),
        cap: rules(&["Irrigation End Cap"]),
        tap: rules(&["Irrigation Saddle Tap"]),
        ..standard(m, Carrier::Pipe, true, vec![over])
    };
    let whole = |segment: &str| SegmentRange { segment: segment.to_string(), min: None, max: None };
    let first = |segment: &str| segments.get(segment).and_then(|s| s.sizes.first()).map(|z| z.outer);
    let (pe, pvc) = ("PE 100 SDR 11", "PVC soldável (NBR 5648)");
    let mut types: Vec<(String, Option<f64>, RoutingPreference, Option<crate::irrigation::Drip>)> = vec![
        ("PE Irrigation".into(), first(pe), insert(whole(pe)), None),
        ("PVC Irrigation Main".into(), first(pvc), standard(m, Carrier::Pipe, true, vec![whole(pvc)]), None),
    ];
    for row in &m.rules::<crate::irrigation::DripLines>().rows {
        let outer = segments.get(&row.segment).and_then(|s| s.sizes.iter().find(|z| (z.dn - row.dn).abs() < 1e-9)).map(|z| z.outer);
        let over = SegmentRange { segment: row.segment.clone(), min: Some(row.dn), max: Some(row.dn) };
        let routing = RoutingPreference { transition: Vec::new(), tap: Vec::new(), ..insert(over) };
        types.push((row.name.clone(), outer, routing, Some(row.drip())));
    }
    types
        .into_iter()
        .filter_map(|(name, outer, routing, drip)| {
            let outer = outer?;
            // Only a preference that holds with the project's families and codes.
            routing.check(crate::irrigation::PIPE, &segments, m).ok()?;
            let t = crate::model::RunType {
                routing: Some(routing),
                width: outer,
                depth: outer,
                round: true,
                material: w("PVC"),
                profile: None,
                clear_section: None,
                lift: 0.0,
                system: system.into(),
                insulation: None,
                drip,
                ..Default::default()
            };
            Some((crate::irrigation::PIPE, name, t))
        })
        .collect()
}
