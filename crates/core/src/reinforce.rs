//! Bars by rules: the bars, stirrups and meshes an engineer tells for a host, laid out in its own frame inside the cover. The
//! rules here are geometry only: that what is asked fits the section, with room between the bars. How many bars, how thick and
//! how far apart is the engineer's, not this module's; no standard's table is in it.

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::geom::P2;
use crate::model::{Column, Element, Id, MAX_COORD, MAX_TEXT, Model, TOL, heading};
use crate::rebar::{DIAMETERS, GRADE, MAX_BARS};
use crate::view3d::{P3, add, mul, sub, unit};
use crate::walls::Plane;

pub mod detailing;
pub mod norm;
use norm::{ConcreteRules, Norm, Said};

/// A bar to make: on `layer` of its host's, `diameter` mm thick, of steel `grade`, along `path` (mm, over the host's level).
pub struct Bar {
    pub layer: &'static str,
    pub diameter: f64,
    pub grade: String,
    pub path: Vec<P3>,
}

/// A host's own axes: `a` along it, `b` across and `c` up in its section, from the point `o`. Lengths of a bar are measured
/// along them.
pub(crate) struct Frame {
    pub(crate) o: P3,
    pub(crate) a: P3,
    pub(crate) b: P3,
    pub(crate) c: P3,
}

impl Frame {
    fn at(&self, a: f64, b: f64, c: f64) -> P3 {
        add(add(add(self.o, mul(self.a, a)), mul(self.b, b)), mul(self.c, c))
    }
}

/// What a member is, which decides the pictures of its detail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Beam,
    Column,
    Footing,
    Floor,
}

/// A member's own axes and size, which its bars and its detail drawing are measured in: `length` along `frame.a`, `width` along
/// `frame.b` and `depth` along `frame.c`, the concrete's lowest corner at `lo` in those axes.
pub(crate) struct Located {
    pub(crate) kind: Kind,
    pub(crate) frame: Frame,
    pub(crate) length: f64,
    pub(crate) width: f64,
    pub(crate) depth: f64,
    pub(crate) round: bool,
    pub(crate) lo: P3,
    /// A floor's outline and then its openings, in the plan; none for the rest.
    pub(crate) rings: Vec<Vec<P2>>,
}

/// A column's axes: up from its foot, its width across and its depth the other way, turned by its angle.
fn column_frame(m: &Model, col: &Column, bottom: f64) -> Frame {
    let u = heading(col.angle);
    Frame { o: [col.at.0, col.at.1, bottom - m.elevation(col.level)], a: [0.0, 0.0, 1.0], b: [u.0, u.1, 0.0], c: [-u.1, u.0, 0.0] }
}

/// A footing's axes: its width along its angle, its depth across, up from its underside.
fn footing_frame(m: &Model, col: &Column, bottom: f64) -> Frame {
    let u = heading(col.angle);
    Frame { o: [col.at.0, col.at.1, bottom - m.elevation(col.level)], a: [u.0, u.1, 0.0], b: [-u.1, u.0, 0.0], c: [0.0, 0.0, 1.0] }
}

/// The frame of beam `host` (its centre line's start, along it, across it and up), over its level; none for what has no type.
pub(crate) fn beam_frame(m: &Model, host: &Element) -> Option<Located> {
    let g = m.run_geom(host)?;
    let along = unit(sub(g.b, g.a));
    let across = unit([-along[1], along[0], 0.0]);
    let up = crate::view3d::cross(along, across);
    let level = m.level_of(host).map_or(0.0, |l| m.elevation(l));
    let frame = Frame { o: [g.a[0], g.a[1], g.a[2] - level], a: along, b: across, c: up };
    let (length, width, depth) = (g.length(), g.width, g.depth);
    Some(Located {
        kind: Kind::Beam,
        frame,
        length,
        width,
        depth,
        round: g.round,
        lo: [0.0, -width / 2.0, -depth / 2.0],
        rings: Vec::new(),
    })
}

/// The frame of any member a detail can be of: a beam, a column, a footing or a floor. A column's `length` is its height, a footing's
/// its width and its `depth` its thickness; a floor's frame is the plan's own, its `length` and `width` the outline's extent in x and
/// y, with the outline and the openings in `rings`. None for what has no type or no outline.
pub(crate) fn member_frame(m: &Model, host: &Element) -> Option<Located> {
    match host {
        Element::Beam(_) => beam_frame(m, host),
        Element::Column(col) | Element::StructuralColumn(col) => {
            let (width, depth, round) = m.column_size(host)?;
            let (bottom, top) = m.column_span(host);
            let mut frame = column_frame(m, col, bottom);
            // One that leans is seen along its own line.
            if let Some(s) = m.member_path(host).filter(|_| col.slant.angle != 0.0).and_then(|p| p.stations.first().copied()) {
                (frame.a, frame.b, frame.c) = (s.along, s.x, s.y);
            }
            Some(Located {
                kind: Kind::Column,
                frame,
                length: (top - bottom) * col.lean().length().hypot(1.0),
                width,
                depth,
                round,
                lo: [0.0, -width / 2.0, -depth / 2.0],
                rings: Vec::new(),
            })
        }
        Element::Footing(col) => {
            let t = m.column_type(host)?;
            let (bottom, top) = m.column_span(host);
            let (length, width) = if t.round { (t.width, t.width) } else { (t.width, t.depth) };
            Some(Located {
                kind: Kind::Footing,
                frame: footing_frame(m, col, bottom),
                length,
                width,
                depth: top - bottom,
                round: t.round,
                lo: [-length / 2.0, -width / 2.0, 0.0],
                rings: Vec::new(),
            })
        }
        Element::Floor(fl) => {
            let (Some((x0, x1)), Some((y0, y1))) = (span(fl.boundary.iter().map(|p| p.0)), span(fl.boundary.iter().map(|p| p.1))) else {
                return None;
            };
            let frame = Frame { o: [0.0; 3], a: [1.0, 0.0, 0.0], b: [0.0, 1.0, 0.0], c: [0.0, 0.0, 1.0] };
            let mut rings = vec![fl.boundary.clone()];
            rings.extend(fl.openings.iter().cloned());
            Some(Located { kind: Kind::Floor, frame, length: x1 - x0, width: y1 - y0, depth: 0.0, round: false, lo: [x0, y0, 0.0], rings })
        }
        _ => None,
    }
}

/// How far the concrete reaches past a bar's outer face: at the top and bottom faces of a beam, a footing or a floor (the ends
/// of a column), and all round the rest.
struct Cover {
    top: f64,
    bottom: f64,
    sides: f64,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CoverArg {
    All(f64),
    Faces(Faces),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Faces {
    top: Option<f64>,
    bottom: Option<f64>,
    sides: Option<f64>,
}

/// `count` bars of `diameter` mm in a row, with a hook at each end if told.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    count: usize,
    diameter: f64,
    hook: Option<Value>,
    /// Some of a bottom row's bars, bent up at each end.
    bent: Option<Bent>,
}

/// `count` of a bottom row's inner bars, bent up at each end: they run `top` mm along the top face from the end of the beam
/// (a fifth of its length unless told), slope down `angle` degrees (45 unless told) to the bottom and run along it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bent {
    count: usize,
    angle: Option<f64>,
    top: Option<f64>,
}

/// Bars `diameter` mm thick no further apart than `spacing` mm.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pitch {
    diameter: f64,
    spacing: f64,
}

/// Closer stirrups for `length` mm at each end.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ends {
    length: f64,
    spacing: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stirrup {
    diameter: f64,
    spacing: f64,
    ends: Option<Ends>,
    /// The straight tail of each end, mm; none unless told.
    hook: Option<f64>,
}

/// How far a beam's bars run past its ends, mm; flush with a face when 0, a cover short when not told.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BeamAnchor {
    start: Option<f64>,
    end: Option<f64>,
}

/// A column's bars: `diameter` mm, `x` of them along each face across its width and `y` along each face across its depth
/// (corners counted), two each unless told.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnBars {
    diameter: f64,
    x: Option<usize>,
    y: Option<usize>,
    /// For a round column: how many, evenly round its circle.
    count: Option<usize>,
    hook: Option<Value>,
    jog: Option<Jog>,
}

/// Bars that step `by` mm in toward the axis near the top, to leave room for the bars of the column above: the step starts
/// `from_top` mm below the top and runs `slope` mm along the column for each mm across it (6, the usual 1 in 6, unless told).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Jog {
    by: f64,
    from_top: f64,
    slope: Option<f64>,
}

/// How far a column's bars run past its base and its top, mm: flush when 0, a cover short when not told.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnAnchor {
    below: Option<f64>,
    above: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ties {
    diameter: f64,
    /// The straight tail, mm, each end turns into the section.
    hook: Option<f64>,
}

/// A footing's mesh: bars along its width (`x`, spread across its depth) and along its depth (`y`), the lower layer first, with
/// their ends turned up `hook` mm.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mesh {
    x: Option<Pitch>,
    y: Option<Pitch>,
    hook: Option<f64>,
}

/// A floor's mesh: bars along east (`x`) and along north (`y`), their ends turned `hook` mm up (a bottom mesh) or down (a top one).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grid {
    x: Option<Pitch>,
    y: Option<Pitch>,
    hook: Option<f64>,
}

/// What every host takes, read before its own: the cover and the steel, and the room between bars.
struct Common {
    cover: Cover,
    grade: String,
    grade_stirrup: String,
    clearance: Option<f64>,
}

/// The parameters of a command, taken by key; what is left over is not a parameter of the host.
struct Args {
    map: Map<String, Value>,
}

impl Args {
    fn new(p: &Value) -> Result<Args, String> {
        let mut map = p.as_object().cloned().ok_or("reinforce: the parameters must be an object")?;
        map.remove("host");
        map.remove("hosts");
        Ok(Args { map })
    }

    fn take<T: DeserializeOwned>(&mut self, key: &str) -> Result<Option<T>, String> {
        match self.map.remove(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => serde_json::from_value(v).map(Some).map_err(|e| format!("reinforce: `{key}`: {e}")),
        }
    }

    fn done(self, host: &str) -> Result<(), String> {
        match self.map.keys().next() {
            Some(k) => Err(format!("reinforce: `{k}` isn't a parameter of {host}")),
            None => Ok(()),
        }
    }
}

fn too_many() -> String {
    format!("reinforce: that is more than the {MAX_BARS} bars a command makes: widen a spacing or use fewer bars")
}

/// `x` mm, over 0 and no more than the model reaches.
fn length(key: &str, x: f64) -> Result<f64, String> {
    if x > 0.0 && x <= MAX_COORD { Ok(x) } else { Err(format!("reinforce: `{key}` must be over 0 and up to {MAX_COORD} mm, got {x}")) }
}

fn diameter(key: &str, d: f64) -> Result<f64, String> {
    let (thin, thick) = DIAMETERS;
    if (thin..=thick).contains(&d) { Ok(d) } else { Err(format!("reinforce: `{key}` diameter {d} mm isn't between {thin} and {thick} mm")) }
}

/// A spacing of bars `d` mm thick: more than they are thick.
fn spacing(key: &str, s: f64, d: f64) -> Result<f64, String> {
    if s > d && s <= MAX_COORD {
        Ok(s)
    } else {
        Err(format!("reinforce: `{key}` spacing {s} mm must be more than the {d} mm diameter, and up to {MAX_COORD}"))
    }
}

fn count(key: &str, n: usize) -> Result<usize, String> {
    if (1..=MAX_BARS).contains(&n) { Ok(n) } else { Err(format!("reinforce: `{key}` count {n} isn't 1 to {MAX_BARS}")) }
}

/// How far a bar runs past a face, mm: 0 or more.
fn reach(key: &str, x: Option<f64>) -> Result<Option<f64>, String> {
    match x {
        Some(v) if !(0.0..=MAX_COORD).contains(&v) => Err(format!("reinforce: `{key}` {v} mm must be 0 or more, up to {MAX_COORD}")),
        other => Ok(other),
    }
}

/// The legs of a bar's two hooks, mm, from `hook`: a length for both, or an object with a length for each end (`ends` names
/// them); none where there is none.
fn legs(key: &str, hook: Option<&Value>, ends: [&str; 2]) -> Result<(f64, f64), String> {
    let bad = || format!("reinforce: `{key}` must be a length in mm, or {{{}, {}}}", ends[0], ends[1]);
    let leg = |v: Option<&Value>| match v {
        None | Some(Value::Null) => Ok(0.0),
        Some(v) => v.as_f64().ok_or_else(bad).and_then(|x| reach(key, Some(x)).map(|x| x.unwrap_or(0.0))),
    };
    match hook {
        None | Some(Value::Null) => Ok((0.0, 0.0)),
        Some(Value::Object(o)) => match o.keys().find(|k| !ends.contains(&k.as_str())) {
            Some(_) => Err(bad()),
            None => Ok((leg(o.get(ends[0]))?, leg(o.get(ends[1]))?)),
        },
        Some(v) => {
            let x = leg(Some(v))?;
            Ok((x, x))
        }
    }
}

/// A bar's points from `a` to `b`, with a leg at either end, `first` and `last` (where it has one).
fn with_legs(first: Option<P3>, a: P3, b: P3, last: Option<P3>) -> Vec<P3> {
    first.into_iter().chain([a, b]).chain(last).collect()
}

fn cover(arg: Option<CoverArg>, own: Option<f64>) -> Result<Cover, String> {
    let (top, bottom, sides) = match arg {
        Some(CoverArg::All(x)) => (Some(x), Some(x), Some(x)),
        Some(CoverArg::Faces(f)) => (f.top, f.bottom, f.sides),
        None => (None, None, None),
    };
    let face = |name: &str, x: Option<f64>| {
        let x = x.or(own).ok_or_else(|| {
            format!("reinforce: no cover for the {name}: give `cover` in mm (a number, or top, bottom and sides), or give the host a Cobrimento parameter")
        })?;
        length("cover", x)
    };
    Ok(Cover { top: face("top", top)?, bottom: face("bottom", bottom)?, sides: face("sides", sides)? })
}

/// `n` places from `lo` to `hi`, evenly; the middle when there is one.
fn spread_n(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    if n <= 1 {
        return vec![(lo + hi) / 2.0];
    }
    (0..n).map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64).collect()
}

/// Places from `lo` to `hi`, the first at one and the last at the other, evenly and no further apart than `step`.
fn spread(lo: f64, hi: f64, step: f64) -> Result<Vec<f64>, String> {
    let span = hi - lo;
    if span <= TOL {
        return Ok(vec![(lo + hi) / 2.0]);
    }
    let gaps = (span / step).ceil();
    if gaps > MAX_BARS as f64 {
        return Err(too_many());
    }
    let gaps = gaps.max(1.0) as usize;
    Ok((0..=gaps).map(|i| lo + span * i as f64 / gaps as f64).collect())
}

/// Where stirrups go from `lo` to `hi`: no further apart than `spacing`, and than `ends.spacing` in the first and last
/// `ends.length` mm when told.
fn stations(lo: f64, hi: f64, spacing: f64, ends: Option<&Ends>) -> Result<Vec<f64>, String> {
    let Some(e) = ends.filter(|e| 2.0 * e.length < hi - lo - TOL) else {
        // Ends that fill the whole span are the whole span.
        let step = ends.map_or(spacing, |e| spacing.min(e.spacing));
        return spread(lo, hi, step);
    };
    let (first, last) = (spread(lo, lo + e.length, e.spacing)?, spread(hi - e.length, hi, e.spacing)?);
    let middle = spread(lo + e.length, hi - e.length, spacing)?;
    let inner = middle.len().saturating_sub(2);
    Ok(first.into_iter().chain(middle.into_iter().skip(1).take(inner)).chain(last).collect())
}

/// A stirrup round `corners` (in order round the section, three or more): a closed loop, or with a `hook` a loop that goes on
/// past its first corner to a tail turned into the section at each end, as the two ends of a stirrup are.
fn stirrup(f: &Frame, t: f64, corners: &[(f64, f64)], hook: f64) -> Vec<P3> {
    let mut pts: Vec<P3> = corners.iter().map(|&(b, c)| f.at(t, b, c)).collect();
    let (Some(&p0), Some(&p1), Some(&last)) = (pts.first(), pts.get(1), pts.last()) else { return pts };
    pts.push(p0);
    if hook <= TOL {
        return pts;
    }
    // Toward the inside from the first corner: halfway between its two sides.
    let tail = add(p0, mul(unit(add(unit(sub(p1, p0)), unit(sub(last, p0)))), hook));
    std::iter::once(tail).chain(pts).chain([tail]).collect()
}

/// A tie from `a` to `b`, with a tail of `hook` mm at each end, turned toward `side` at the first and away from it at the last.
fn tie(a: P3, b: P3, side: P3, hook: f64) -> Vec<P3> {
    if hook <= TOL {
        return vec![a, b];
    }
    let (along, back) = (unit(sub(b, a)), unit(sub(a, b)));
    vec![add(a, mul(unit(add(along, side)), hook)), a, b, add(b, mul(unit(add(back, mul(side, -1.0))), hook))]
}

/// The room a row of `n` bars of `d` mm leaves, at best: they go in `half` mm either side of the middle, and `gap` is the least
/// a bar may be from the next.
fn row(half: f64, n: usize, d: f64, gap: f64, what: &str) -> Result<Vec<f64>, String> {
    if half < 0.0 {
        return Err(format!("reinforce: the section is too narrow for the {what} bars of {d} mm with that cover and stirrup"));
    }
    let places = spread_n(-half, half, n);
    if n > 1 {
        let clear = 2.0 * half / (n - 1) as f64 - d;
        if clear < gap - TOL {
            return Err(format!(
                "reinforce: {n} {what} bars of {d} mm leave {clear:.1} mm between them, less than the {gap} mm clearance: use fewer or thinner bars"
            ));
        }
    }
    Ok(places)
}

/// Bars along a host and the layers they are on, as they are made.
struct Out {
    bars: Vec<Bar>,
}

impl Out {
    fn push(&mut self, layer: &'static str, diameter: f64, grade: &str, path: Vec<P3>) -> Result<(), String> {
        if self.bars.len() >= MAX_BARS {
            return Err(too_many());
        }
        self.bars.push(Bar { layer, diameter, grade: grade.to_string(), path });
        Ok(())
    }
}

/// What a command makes for `host`: the bars, in the host's level, the notes of the standard it was told to check against,
/// and what that check couldn't check, and why.
pub struct Made {
    pub bars: Vec<Bar>,
    pub notes: Vec<String>,
    pub not_checked: Vec<String>,
}

/// A standard's name as `check` compares it: its letters and digits, in lower case, so `nbr6118:2014` is NBR 6118's.
fn plain(name: &str) -> String {
    name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()
}

/// The surface of a bar of steel `grade` as the project's structural code has it (`plain`, `indented`, `ribbed`: the name
/// of its bond factor), what its anchorage is worked out with; none where the code has no bond rules.
pub(crate) fn bar_surface(m: &Model, grade: &str) -> Option<String> {
    m.rules::<ConcreteRules>().bond.as_ref().map(|b| b.surface_of(grade).to_string())
}

/// The Concrete section a `check` names, by its `standard`: the project's structural code's, then one of the project's own
/// codes', then one of BIMCraft's library's (EN 1992-1-1 is the Eurocode's), each with what the project changed where it is
/// one of the project's layers. And the standards it could have named, for a refusal.
fn concrete(m: &Model, name: &str) -> (Option<Arc<ConcreteRules>>, Vec<String>) {
    let key = plain(name);
    let names = |r: &ConcreteRules| {
        let s = plain(&r.standard);
        !s.is_empty() && key.starts_with(&s)
    };
    let mine = m.rules::<ConcreteRules>();
    let mut known = vec![mine.standard.clone()];
    if names(&mine) {
        return (Some(mine), known);
    }
    let structural = crate::codes::Discipline::Structural;
    let holds =
        |c: &crate::codes::BuildingCode| c.discipline == structural && c.section(<ConcreteRules as crate::codes::Section>::KEY).is_some();
    let mut codes: Vec<String> = m.codes.own.iter().filter(|c| holds(c)).map(|c| c.code.clone()).collect();
    codes.extend(crate::codes::of(structural).filter(|c| holds(c)).map(|c| c.code.clone()));
    for code in codes {
        if let Some(r) = m.rules_in::<ConcreteRules>(&code) {
            if names(&r) {
                return (Some(r), known);
            }
            if !known.contains(&r.standard) {
                known.push(r.standard.clone());
            }
        }
    }
    (None, known)
}

/// The check `check` asks for, with the class (`aggressiveness`, the code's class by number from 1, or `exposure`, by its
/// name) and the strengths it is told: one set of checks, whatever the standard, reading its numbers from the code's
/// Concrete section.
fn norm(a: &mut Args, m: &Model) -> Result<Option<Norm>, String> {
    let check = a.take::<String>("check")?;
    let class = a.take::<u8>("aggressiveness")?;
    let fck = a.take::<f64>("fck")?;
    let exposure = a.take::<String>("exposure")?;
    let fyk = a.take::<f64>("fyk")?;
    let aggregate = a.take::<f64>("aggregate")?;
    let quoted = |known: &[String]| known.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join(" or ");
    let Some(name) = check else {
        if class.is_none() && fck.is_none() && exposure.is_none() && fyk.is_none() && aggregate.is_none() {
            return Ok(None);
        }
        let (_, known) = concrete(m, "");
        return Err(format!(
            "reinforce: `aggressiveness`, `exposure`, `fck`, `fyk` and `aggregate` go with `check`: give `check` {}",
            quoted(&known)
        ));
    };
    let (rules, known) = concrete(m, &name);
    let Some(rules) = rules else {
        return Err(format!("reinforce: `check` {name:?} isn't one this knows: it is {}", quoted(&known)));
    };
    if fck.is_some_and(|c| !(10.0..=100.0).contains(&c)) {
        return Err("reinforce: `fck` is the concrete's strength in MPa, 10 to 100".into());
    }
    if fyk.is_some_and(|y| !(200.0..=1000.0).contains(&y)) {
        return Err("reinforce: `fyk` is the steel's yield strength in MPa, 200 to 1000".into());
    }
    if aggregate.is_some_and(|g| !(1.0..=125.0).contains(&g)) {
        return Err("reinforce: `aggregate` is the largest size of the aggregate (dg), 1 to 125 mm".into());
    }
    let classes = rules.classes.join(", ");
    let class = match (class, exposure) {
        (Some(_), Some(_)) => {
            return Err("reinforce: give the class as `aggressiveness` (a number) or `exposure` (a name), not both".into());
        }
        (Some(c), None) => match usize::from(c).checked_sub(1).filter(|i| *i < rules.classes.len()) {
            Some(i) => Some(i),
            None => {
                return Err(format!("reinforce: `aggressiveness` is {}'s class 1 to {} ({classes})", rules.standard, rules.classes.len()));
            }
        },
        (None, Some(e)) => match rules.classes.iter().position(|c| c.eq_ignore_ascii_case(e.trim())) {
            Some(i) => Some(i),
            None => return Err(format!("reinforce: `exposure` is one of {}'s classes: {classes}", rules.standard)),
        },
        (None, None) => None,
    };
    Ok(Some(Norm { class, fck, fyk, aggregate, rules }))
}

/// The bars of `host`, element `id`, by the rules in `p`, in the core of its section, never in the finish round it. Of a column
/// or a beam of several segments, each of a plain section is armed on its own, or the one `segment` (counted from 1) names.
pub fn bars(m: &Model, id: Id, host: &Element, p: &Value) -> Result<Made, String> {
    if m.is_member_family(host) {
        return Err("reinforce: this one is drawn as a family, with no section of its own to arm; put the bars in the family".into());
    }
    let asked = match p.get("segment") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64().filter(|n| *n >= 1 && *n <= m.segment_count(host) as u64) {
            Some(n) => Some(n),
            None => return Err(format!("reinforce: `segment` is one of the host's {}, counted from 1, got {v}", m.segment_count(host))),
        },
    };
    let mut p = p.clone();
    if let Some(o) = p.as_object_mut() {
        o.remove("segment");
    }
    if m.segment_count(host) < 2 {
        return bars_in(m, id, host, &p);
    }
    let mut out = Made { bars: Vec::new(), notes: Vec::new(), not_checked: Vec::new() };
    let mut armed = false;
    for part in m.member_parts(host) {
        let at = part.column().and_then(|c| c.segment).or_else(|| part.run().and_then(|r| r.segment)).map_or(1, |i| u64::from(i) + 1);
        let steel = m.column_type(&part).map(|t| t.profile.is_some()).or_else(|| m.run_type(&part).map(|t| t.profile.is_some()));
        if asked.is_some_and(|n| n != at) || (steel == Some(true) && asked.is_none()) {
            continue;
        }
        if steel == Some(true) {
            return Err(format!("reinforce: segment {at} is a steel section, which takes no bars"));
        }
        let own = bars_in(m, id, &part, &p).map_err(|e| format!("{e} (segment {at})"))?;
        armed = true;
        out.bars.extend(own.bars);
        out.notes.extend(own.notes.into_iter().map(|n| format!("segment {at}: {n}")));
        out.not_checked.extend(own.not_checked.into_iter().filter(|n| !out.not_checked.contains(n)).collect::<Vec<_>>());
        if out.bars.len() > MAX_BARS {
            return Err(too_many());
        }
    }
    if armed { Ok(out) } else { Err("reinforce: none of its segments is a plain section that stands: there is nothing to arm".into()) }
}

fn bars_in(m: &Model, id: Id, host: &Element, p: &Value) -> Result<Made, String> {
    // One that leans, bows or is cut its own way is armed as if it were straight, and its bars follow it, inside its core.
    if m.is_shaped(host) {
        let none = || "reinforce: the member has no line to follow".to_string();
        let straight = m.member_straight(host).ok_or_else(none)?;
        let mut made = bars_in(m, id, &straight, p)?;
        for bar in &mut made.bars {
            bar.path = m.member_bent(host, &bar.path).ok_or_else(none)?;
        }
        return Ok(made);
    }
    let mut a = Args::new(p)?;
    let own = host.params().and_then(|v| ["Cobrimento", "ConcreteCover"].iter().find_map(|k| v.get(*k))).and_then(Value::as_f64);
    let grade = a.take::<String>("grade")?.unwrap_or_else(|| GRADE.into());
    let grade_stirrup = a.take::<String>("grade_stirrup")?.unwrap_or_else(|| grade.clone());
    if grade.trim().is_empty() || grade_stirrup.trim().is_empty() {
        return Err("reinforce: a `grade` can't be blank".into());
    }
    let clearance = match a.take::<f64>("clearance")? {
        Some(x) => Some(length("clearance", x)?),
        None => None,
    };
    let check = norm(&mut a, m)?;
    let cv = cover(a.take("cover")?, own)?;
    let x = Common { cover: cv, grade, grade_stirrup, clearance };
    let (bars, said): (_, Said) = match host {
        Element::Beam(_) => {
            let b = beam_frame(m, host).ok_or("reinforce: the beam has no type")?;
            if b.round {
                return Err("reinforce: a round beam isn't reinforced yet; a rectangular one is".into());
            }
            let bars = beam(&b.frame, b.length, (b.width, b.depth), &x, a)?;
            let said = check.map(|n| n.beam((b.length, b.width, b.depth), &x.cover, &b.frame, &bars)).unwrap_or_default();
            (bars, said)
        }
        Element::Column(col) | Element::StructuralColumn(col) => {
            let t = m.column_type(host).ok_or("reinforce: the column has no type")?;
            let (bottom, top) = m.column_span(host);
            let f = column_frame(m, col, bottom);
            let bars = column(&f, top - bottom, (t.width, t.depth), t.round, &x, a)?;
            let said = check.map(|n| n.column((top - bottom, t.width, t.depth), t.round, &x.cover, &f, &bars)).unwrap_or_default();
            (bars, said)
        }
        Element::Footing(col) => {
            let t = m.column_type(host).ok_or("reinforce: the footing has no type")?;
            let (bottom, top) = m.column_span(host);
            let f = footing_frame(m, col, bottom);
            let bars = footing(&f, top - bottom, (t.width, t.depth), t.round, &x, a)?;
            let said = check.map(|n| n.footing(top - bottom, &x.cover, &f, &bars)).unwrap_or_default();
            (bars, said)
        }
        Element::StripFooting(_) => {
            let g = beam_frame(m, host).ok_or("reinforce: the strip footing has no type")?;
            if g.round {
                return Err("reinforce: a round strip footing isn't reinforced; a rectangular one is".into());
            }
            let geom = m.run_geom(host).ok_or("reinforce: the strip footing has no type")?;
            // The concrete the bars along it may run into at each end: its own outline and those of the strips meeting it there.
            let mut rings = vec![crate::runs::outline(m, id)];
            for at_end in [false, true] {
                for (_, _, other) in crate::runs::meeting(m, id, at_end, &geom) {
                    rings.push(crate::runs::outline(m, other));
                }
            }
            let reach = |at_end| {
                crate::runs::meeting(m, id, at_end, &geom).into_iter().fold(0.0, |most: f64, (w, way, _)| {
                    // How far along this strip the other's body reaches from their meeting: its half width, slanted.
                    let sine = g.frame.a[0] * way.1 - g.frame.a[1] * way.0;
                    if sine.abs() < MIN_SINE { most } else { most.max(w / 2.0 / sine.abs()) }
                })
            };
            // Where strips meet, the bars along the one running more nearly north lie on the other's, a bar higher, so the two
            // never cut through each other, whichever is armed first. Due north-east or south-east, the north-east one.
            let (ax, ay) = (g.frame.a[0], g.frame.a[1]);
            let north = ay.abs() > ax.abs() + EPS_DIR || ((ay.abs() - ax.abs()).abs() <= EPS_DIR && ax * ay > 0.0);
            let lift = north && crate::runs::met(m, id, &geom);
            let nodes = [P2(geom.a[0], geom.a[1]), P2(geom.b[0], geom.b[1])];
            // The ways from each end into the strips met there: along one that ends there, both ways along one it ends on.
            let ways = [false, true].map(|at_end| {
                let node = nodes[usize::from(at_end)];
                let mut out = Vec::new();
                for (w, along, other) in crate::runs::meeting(m, id, at_end, &geom) {
                    let Some(og) = m.elements.get(other).and_then(|o| m.run_geom(o)) else { continue };
                    let (oa, ob) = (P2(og.a[0], og.a[1]), P2(og.b[0], og.b[1]));
                    if oa.dist(node) <= TOL {
                        out.push((along, w));
                    } else if ob.dist(node) <= TOL {
                        out.push((P2(-along.0, -along.1), w));
                    } else {
                        out.push((along, w));
                        out.push((P2(-along.0, -along.1), w));
                    }
                }
                out
            });
            let ends = Meets { meet: [reach(false), reach(true)], width: g.width, rings, ways, nodes };
            let bars = strip(&g.frame, g.length, (g.width, g.depth), &ends, lift, &x, a)?;
            let said = check.map(|n| n.strip(g.depth, &x.cover, &g.frame, &bars)).unwrap_or_default();
            (bars, said)
        }
        Element::Floor(fl) => {
            // A shaped floor's structure is level under a variable layer above it: its bars keep to it, between the
            // underside and the layers over it. Without one, or with one under its structure, the structure follows the top.
            if !fl.shape.is_empty() {
                let layers = m.floor_layers_at(fl, None); // no view: the last phase's composition
                let flat = m.floor_under(fl).filter(|(_, v)| {
                    !layers.iter().enumerate().any(|(k, l)| k <= v.index && l.function == crate::model::Function::Structure)
                });
                let Some((under, v)) = flat else {
                    return Err("reinforce: a shaped floor's structure isn't level: give its type a variable layer over its \
                         structure (`type` with `variable: true` on its screed), or `reset_shape` it"
                        .into());
                };
                let top = Plane { z: under.z + v.below, ..under };
                let bars = slab(fl, &top, m.elevation(fl.level), v.below, &x, a)?;
                let said = check.map(|n| n.floor(v.below, &x.cover, &bars)).unwrap_or_default();
                return Ok(Made { bars, notes: said.notes, not_checked: said.not_checked });
            }
            // Its thickness is square to its top, which may slope; the cover and the bars are measured from it.
            // `floor_depth` is the plumb depth (the last phase's composition's, where it has one), so square it back.
            let thick = m.floor_depth(fl) * fl.slope.to_radians().cos();
            if thick <= TOL {
                return Err("reinforce: the floor's type has no thickness".into());
            }
            let bars = slab(fl, &m.floor_top(fl), m.elevation(fl.level), thick, &x, a)?;
            let said = check.map(|n| n.floor(thick, &x.cover, &bars)).unwrap_or_default();
            (bars, said)
        }
        other => {
            return Err(format!(
                "reinforce: a {} can't be armed: a beam, a column, a footing, a strip footing or a floor can",
                other.category()
            ));
        }
    };
    Ok(Made { bars, notes: said.notes, not_checked: said.not_checked })
}

fn beam(f: &Frame, len: f64, (w, h): (f64, f64), x: &Common, mut a: Args) -> Result<Vec<Bar>, String> {
    let bottom = a.take::<Row>("bottom")?;
    let top = a.take::<Row>("top")?;
    let stir = a.take::<Stirrup>("stirrup")?;
    let skin = a.take::<Pitch>("skin")?;
    let anchor = a.take::<BeamAnchor>("anchor")?;
    a.done("a beam; it takes cover, grade, grade_stirrup, clearance, bottom, top, stirrup, skin and anchor")?;
    if bottom.is_none() && top.is_none() && stir.is_none() {
        return Err("reinforce: nothing to reinforce with: give `bottom` or `top` bars, or a `stirrup`".into());
    }
    let cv = &x.cover;
    let dst = stir.as_ref().map(|s| diameter("stirrup", s.diameter)).transpose()?.unwrap_or(0.0);
    // Inside the stirrups, where the bars go: half the width, and from the lowest centre to the highest.
    let (half_w, c_lo, c_hi) = (w / 2.0 - cv.sides - dst, -h / 2.0 + cv.bottom + dst, h / 2.0 - cv.top - dst);
    if half_w <= 0.0 || c_hi - c_lo <= 0.0 {
        return Err("reinforce: the section is too narrow or too shallow for that cover and stirrup".into());
    }
    let anchor = anchor.unwrap_or(BeamAnchor { start: None, end: None });
    let (start, end) = (reach("anchor start", anchor.start)?, reach("anchor end", anchor.end)?);
    let (s0, s1) = (-start.unwrap_or(-cv.sides), len + end.unwrap_or(-cv.sides));
    if s1 - s0 <= TOL {
        return Err("reinforce: the beam is too short for that cover".into());
    }
    let gap = |d: f64, other: f64| x.clearance.unwrap_or_else(|| d.max(other).max(20.0));
    let mut out = Out { bars: Vec::new() };
    let mut levels = Vec::new();
    // Where the bent-up bars and the top bars stand across the section at the top, (b, c, diameter), to keep them apart.
    let (mut bent_spots, mut top_spots) = (Vec::new(), Vec::new());
    let (mut c_bottom, mut c_top) = (c_lo, c_hi);
    for (layer, rows, at) in [("bottom", &bottom, c_lo), ("top", &top, c_hi)] {
        let Some(r) = rows else { continue };
        let (d, n) = (diameter(layer, r.diameter)?, count(layer, r.count)?);
        if d > c_hi - c_lo {
            return Err(format!("reinforce: a {d} mm {layer} bar doesn't fit inside the stirrup, {:.1} mm deep", c_hi - c_lo));
        }
        let c = if layer == "bottom" { at + d / 2.0 } else { at - d / 2.0 };
        levels.push((c, d));
        if layer == "bottom" {
            c_bottom = c;
        } else {
            c_top = c;
        }
        // Hooks turn up from the bottom bars and down from the top ones, and stay inside the stirrup.
        let (h0, h1) = legs(&format!("{layer} hook"), r.hook.as_ref(), ["start", "end"])?;
        let turn = if layer == "bottom" { 1.0 } else { -1.0 };
        for leg in [h0, h1] {
            let tip = c + turn * leg;
            if leg > TOL && !(c_lo - TOL..=c_hi + TOL).contains(&tip) {
                return Err(format!(
                    "reinforce: a {layer} hook of {leg} mm doesn't fit inside the stirrup, which is {:.1} mm deep from the bars",
                    c_hi - c_lo
                ));
            }
        }
        let lift = match (&r.bent, layer) {
            (Some(_), "top") => return Err("reinforce: only bottom bars are bent up: put `bent` in `bottom`".into()),
            (Some(bt), _) => Some(bent_up(bt, n, d, (c, c_hi - d / 2.0), s1 - s0)?),
            _ => None,
        };
        for (i, b) in row(half_w - d / 2.0, n, d, gap(d, 0.0), layer)?.into_iter().enumerate() {
            if let Some((_, run, top)) = lift.as_ref().filter(|l| l.0.contains(&i)) {
                // Along the top for `top` from the end, down the slope for `run`, then along the bottom, and the same at the other end.
                let ct = c_hi - d / 2.0;
                let path = [(s0, ct), (s0 + top, ct), (s0 + top + run, c), (s1 - top - run, c), (s1 - top, ct), (s1, ct)];
                out.push("bent", d, &x.grade, path.iter().map(|&(a, cc)| f.at(a, b, cc)).collect())?;
                bent_spots.push((b, ct, d));
                continue;
            }
            if layer == "top" {
                top_spots.push((b, c, d));
            }
            let leg = |at: f64, leg: f64| (leg > TOL).then(|| f.at(at, b, c + turn * leg));
            out.push(layer, d, &x.grade, with_legs(leg(s0, h0), f.at(s0, b, c), f.at(s1, b, c), leg(s1, h1)))?;
        }
    }
    for &(bb, cb, db) in &bent_spots {
        for &(bt, ct, dt) in &top_spots {
            let clear = (bb - bt).hypot(cb - ct) - (db + dt) / 2.0;
            if clear < gap(db, dt) - TOL {
                return Err(format!(
                    "reinforce: a bent-up bar meets a top bar: {clear:.1} mm between them, less than the {} mm clearance: bend up other bars or use fewer top bars",
                    gap(db, dt)
                ));
            }
        }
    }
    if let [(low, dl), (high, dh)] = *levels.as_slice() {
        let between = (high - dh / 2.0) - (low + dl / 2.0);
        if between < gap(dl, dh) - TOL {
            return Err(format!(
                "reinforce: the bars at the top and the bottom meet: {between:.1} mm between them, less than the {} mm clearance",
                gap(dl, dh)
            ));
        }
    }
    if let Some(sk) = skin {
        let d = diameter("skin", sk.diameter)?;
        let sp = spacing("skin", sk.spacing, d)?;
        let (lo, hi) = (c_bottom, c_top);
        let side = half_w - d / 2.0;
        if side <= 0.0 {
            return Err("reinforce: the section is too narrow for skin bars with that cover and stirrup".into());
        }
        let rows = ((hi - lo) / sp).ceil();
        if rows > MAX_BARS as f64 {
            return Err(too_many());
        }
        for k in 1..(rows.max(1.0) as usize) {
            let c = lo + (hi - lo) * k as f64 / rows;
            for b in [-side, side] {
                out.push("skin", d, &x.grade, vec![f.at(s0, b, c), f.at(s1, b, c)])?;
            }
        }
    }
    if let Some(st) = stir {
        let sp = spacing("stirrup", st.spacing, dst)?;
        let hook = reach("hook", st.hook)?.unwrap_or(0.0);
        if let Some(e) = &st.ends {
            length("ends length", e.length).map_err(|_| format!("reinforce: `ends` length {} mm must be over 0", e.length))?;
            spacing("ends", e.spacing, dst)?;
        }
        let (bs, lo, hi) = (w / 2.0 - cv.sides - dst / 2.0, c_lo - dst / 2.0, c_hi + dst / 2.0);
        let t0 = cv.sides + dst / 2.0;
        if len - 2.0 * t0 <= TOL {
            return Err("reinforce: the beam is too short for a stirrup inside that cover".into());
        }
        for t in stations(t0, len - t0, sp, st.ends.as_ref())? {
            out.push("stirrup", dst, &x.grade_stirrup, stirrup(f, t, &[(-bs, hi), (bs, hi), (bs, lo), (-bs, lo)], hook))?;
        }
    }
    Ok(out.bars)
}

/// How far `p` is from the frame's origin along `axis`.
pub(crate) fn along(f: &Frame, axis: P3, p: P3) -> f64 {
    let v = sub(p, f.o);
    v[0] * axis[0] + v[1] * axis[1] + v[2] * axis[2]
}

/// A column bar's jog: how far it steps in, where up the bars the step starts and how far it runs.
fn step(j: &Jog, len: f64, (a0, a1): (f64, f64)) -> Result<(f64, f64, f64), String> {
    let (by, from_top) = (length("jog by", j.by)?, length("jog from_top", j.from_top)?);
    let slope = j.slope.unwrap_or(6.0);
    if !(1.0..=50.0).contains(&slope) {
        return Err(format!("reinforce: `jog` slope {slope} isn't between 1 and 50 mm along the column for each mm across"));
    }
    let (start, run) = (len - from_top, by * slope);
    if start <= a0 + TOL || start + run >= a1 - TOL {
        return Err(format!(
            "reinforce: the jog doesn't fit the bars: it starts {from_top} mm below the top and runs {run:.0} mm up, and the bars run from {a0:.0} to {a1:.0} mm"
        ));
    }
    Ok((by, start, run))
}

/// `path` with the bar stepped by `shift` over the `run` that starts at `at` up the frame: the points above it move with it.
fn stepped(f: &Frame, path: &[P3], (at, run): (f64, f64), shift: P3) -> Vec<P3> {
    let put = |p: P3| add(p, mul(shift, ((along(f, f.a, p) - at) / run).clamp(0.0, 1.0)));
    let mut out = Vec::with_capacity(path.len() + 2);
    for (i, &p) in path.iter().enumerate() {
        if let Some(&q) = i.checked_sub(1).and_then(|j| path.get(j)) {
            let (u, v) = (along(f, f.a, q), along(f, f.a, p));
            for cut in [at, at + run] {
                if u + TOL < cut && cut < v - TOL {
                    out.push(put(add(q, mul(sub(p, q), (cut - u) / (v - u)))));
                }
            }
        }
        out.push(put(p));
    }
    out
}

/// Which of `n` bottom bars of `d` mm bend up and how: `bt.count` of the inner ones (the two at the corners hold the stirrups), spread
/// evenly among them, rising from the bottom centre `c.0` to the top one `c.1` over a run along the beam. Returns their places in the
/// row, the run of each slope and the length along the top at each end.
fn bent_up(bt: &Bent, n: usize, d: f64, c: (f64, f64), len: f64) -> Result<(Vec<usize>, f64, f64), String> {
    let (k, inner) = (bt.count, n.saturating_sub(2));
    if k == 0 || k > inner {
        return Err(format!(
            "reinforce: `bent` count {k} must be 1 to {inner}: the two bars at the corners stay straight to hold the stirrups, and the bottom row has {n}"
        ));
    }
    let angle = bt.angle.unwrap_or(45.0);
    if !(15.0..=75.0).contains(&angle) {
        return Err(format!("reinforce: `bent` angle {angle} degrees isn't between 15 and 75"));
    }
    let rise = c.1 - c.0;
    if rise <= TOL {
        return Err(format!(
            "reinforce: there's no room to bend a bar of {d} mm up: it can't rise from the bottom to the top inside the stirrup"
        ));
    }
    let run = rise / angle.to_radians().tan();
    let top = match bt.top {
        Some(t) => length("bent top", t)?,
        None => len / 5.0,
    };
    if 2.0 * (top + run) >= len - TOL {
        return Err(format!(
            "reinforce: the bent bars meet in the middle: each end takes {:.0} mm of the {len:.0} mm: give a shorter `top` or a steeper `angle`",
            top + run
        ));
    }
    let places = (0..k)
        .map(|i| 1 + if k == 1 { (inner - 1) / 2 } else { (i as f64 * (inner - 1) as f64 / (k - 1) as f64).round() as usize })
        .collect();
    Ok((places, run, top))
}

fn column(f: &Frame, len: f64, (w, d): (f64, f64), round: bool, x: &Common, mut a: Args) -> Result<Vec<Bar>, String> {
    let bars = a.take::<ColumnBars>("bars")?;
    let stir = a.take::<Stirrup>("stirrup")?;
    let ties = a.take::<Ties>("ties")?;
    let anchor = a.take::<ColumnAnchor>("anchor")?;
    a.done("a column; it takes cover, grade, grade_stirrup, clearance, bars, stirrup, ties and anchor")?;
    if bars.is_none() && stir.is_none() {
        return Err("reinforce: nothing to reinforce with: give `bars` or a `stirrup`".into());
    }
    if round && ties.is_some() {
        return Err("reinforce: a round column has no ties: they go across a rectangular section".into());
    }
    let cv = &x.cover;
    let dst = stir.as_ref().map(|s| diameter("stirrup", s.diameter)).transpose()?.unwrap_or(0.0);
    // Inside the stirrups: half the width and half the depth (round, the radius, in the width).
    let (half_b, half_c) = (w / 2.0 - cv.sides - dst, d / 2.0 - cv.sides - dst);
    if half_b <= 0.0 || half_c <= 0.0 {
        return Err("reinforce: the section is too narrow for that cover and stirrup".into());
    }
    let anchor = anchor.unwrap_or(ColumnAnchor { below: None, above: None });
    let (below, above) = (reach("anchor below", anchor.below)?, reach("anchor above", anchor.above)?);
    let (a0, a1) = (-below.unwrap_or(-cv.bottom), len + above.unwrap_or(-cv.top));
    if a1 - a0 <= TOL {
        return Err("reinforce: the column is too short for that cover".into());
    }
    let mut out = Out { bars: Vec::new() };
    // Where the bars are: along the width at each face across the depth, along the depth at each face across the width.
    let mut across: (Vec<f64>, Vec<f64>, f64, f64) = (Vec::new(), Vec::new(), 0.0, 0.0);
    if let Some(r) = bars {
        let dia = diameter("bars", r.diameter)?;
        let gap = x.clearance.unwrap_or_else(|| dia.max(20.0));
        let (h0, h1) = legs("bars hook", r.hook.as_ref(), ["below", "above"])?;
        let jog = r.jog.as_ref().map(|j| step(j, len, (a0, a1))).transpose()?;
        // Where the bars end up in the section, (b, c), to keep them apart after a jog.
        let mut spots: Vec<(f64, f64)> = Vec::new();
        // A bar at (b, c) turned `inward` (a direction across the section, 0 or 1 or -1 each way) when it jogs.
        let mut put = |out: &mut Out, (b, c): (f64, f64), inward: (f64, f64), path: Vec<P3>| -> Result<(), String> {
            let Some((by, at, run)) = jog else { return out.push("bars", dia, &x.grade, path) };
            spots.push((b + by * inward.0, c + by * inward.1));
            let shift = add(mul(f.b, by * inward.0), mul(f.c, by * inward.1));
            out.push("bars", dia, &x.grade, stepped(f, &path, (at, run), shift))
        };
        if round {
            if r.x.is_some() || r.y.is_some() {
                return Err("reinforce: a round column takes `count` bars round its circle, not `x` and `y`".into());
            }
            let n = r.count.ok_or("reinforce: a round column needs `bars` count: how many round its circle")?;
            if !(3..=MAX_BARS).contains(&n) {
                return Err(format!("reinforce: `bars` count {n} isn't 3 to {MAX_BARS}"));
            }
            let rb = half_b - dia / 2.0;
            if rb < 0.0 {
                return Err(format!("reinforce: the section is too narrow for the bars of {dia} mm with that cover and stirrup"));
            }
            let clear = 2.0 * rb * (std::f64::consts::PI / n as f64).sin() - dia;
            if clear < gap - TOL {
                return Err(format!(
                    "reinforce: {n} bars of {dia} mm leave {clear:.1} mm between them round the circle, less than the {gap} mm clearance: use fewer or thinner bars"
                ));
            }
            for leg in [h0, h1] {
                if leg > 2.0 * rb + TOL {
                    return Err(format!(
                        "reinforce: a bars hook of {leg} mm doesn't fit in a section {:.1} mm across between the bars",
                        2.0 * rb
                    ));
                }
            }
            for i in 0..n {
                let angle = std::f64::consts::TAU * i as f64 / n as f64;
                let (b, c) = (rb * angle.cos(), rb * angle.sin());
                // A leg runs straight toward the middle.
                let leg = |at: f64, leg: f64| (leg > TOL).then(|| f.at(at, b * (rb - leg) / rb, c * (rb - leg) / rb));
                put(&mut out, (b, c), (-b / rb, -c / rb), with_legs(leg(a0, h0), f.at(a0, b, c), f.at(a1, b, c), leg(a1, h1)))?;
            }
        } else {
            if r.count.is_some() {
                return Err("reinforce: a rectangular column takes `x` and `y` bars along its faces, not `count`".into());
            }
            let (nx, ny) = (r.x.unwrap_or(2), r.y.unwrap_or(2));
            for (key, n) in [("bars x", nx), ("bars y", ny)] {
                if !(2..=MAX_BARS).contains(&n) {
                    return Err(format!("reinforce: `{key}` is {n} bars along a face; it is 2 (the corners) to {MAX_BARS}"));
                }
            }
            let (bb, cc) = (half_b - dia / 2.0, half_c - dia / 2.0);
            let (xs, ys) = (row(bb, nx, dia, gap, "x face")?, row(cc, ny, dia, gap, "y face")?);
            // Hooks at the foot and the top turn into the section, along the way across the face the bar is on, and stop short of
            // the middle.
            for (leg, room) in [(h0, 2.0 * cc.min(bb)), (h1, 2.0 * cc.min(bb))] {
                if leg > room + TOL {
                    return Err(format!(
                        "reinforce: a bars hook of {leg} mm doesn't fit in a section {room:.1} mm across between the bars"
                    ));
                }
            }
            for c in [-cc, cc] {
                for &b in &xs {
                    let leg = |at: f64, leg: f64| (leg > TOL).then(|| f.at(at, b, c - c.signum() * leg));
                    // A corner bar steps in along both faces, the others only away from their own.
                    let inward = (if b.abs() >= bb - TOL { -b.signum() } else { 0.0 }, -c.signum());
                    put(&mut out, (b, c), inward, with_legs(leg(a0, h0), f.at(a0, b, c), f.at(a1, b, c), leg(a1, h1)))?;
                }
            }
            for b in [-bb, bb] {
                for &c in ys.iter().skip(1).take(ny.saturating_sub(2)) {
                    let leg = |at: f64, leg: f64| (leg > TOL).then(|| f.at(at, b - b.signum() * leg, c));
                    put(&mut out, (b, c), (-b.signum(), 0.0), with_legs(leg(a0, h0), f.at(a0, b, c), f.at(a1, b, c), leg(a1, h1)))?;
                }
            }
            across = (
                xs.into_iter().skip(1).take(nx.saturating_sub(2)).collect(),
                ys.into_iter().skip(1).take(ny.saturating_sub(2)).collect(),
                bb + dia / 2.0,
                cc + dia / 2.0,
            );
        }
        for (i, p) in spots.iter().enumerate() {
            for q in spots.iter().skip(i + 1) {
                let clear = (p.0 - q.0).hypot(p.1 - q.1) - dia;
                if clear < gap - TOL {
                    return Err(format!(
                        "reinforce: after the jog two bars are {clear:.1} mm apart, less than the {gap} mm clearance: give a smaller `by`, or fewer bars"
                    ));
                }
            }
        }
    }
    if let Some(st) = stir {
        let sp = spacing("stirrup", st.spacing, dst)?;
        let hook = reach("hook", st.hook)?.unwrap_or(0.0);
        if let Some(e) = &st.ends {
            length("ends length", e.length).map_err(|_| format!("reinforce: `ends` length {} mm must be over 0", e.length))?;
            spacing("ends", e.spacing, dst)?;
        }
        let (bs, cs) = (w / 2.0 - cv.sides - dst / 2.0, d / 2.0 - cv.sides - dst / 2.0);
        // A hoop of a round column is a polygon of 24 sides on the circle.
        let corners: Vec<(f64, f64)> = if round {
            (0..24).map(|k| std::f64::consts::TAU * f64::from(k) / 24.0).map(|angle| (bs * angle.cos(), bs * angle.sin())).collect()
        } else {
            vec![(-bs, cs), (bs, cs), (bs, -cs), (-bs, -cs)]
        };
        let (t0, t1) = (cv.bottom + dst / 2.0, len - cv.top - dst / 2.0);
        if t1 - t0 <= TOL {
            return Err("reinforce: the column is too short for a stirrup inside that cover".into());
        }
        let tied = match ties {
            Some(t) => Some((diameter("ties", t.diameter)?, reach("ties hook", t.hook)?.unwrap_or(0.0))),
            None => None,
        };
        if tied.is_some() && (across.0.is_empty() && across.1.is_empty()) {
            return Err("reinforce: no tie to make: ties go across the section between bars that are not at a corner, so `bars` needs x or y over 2".into());
        }
        let (extra_b, extra_c) = (across.2, across.3);
        for t in stations(t0, t1, sp, st.ends.as_ref())? {
            out.push("stirrup", dst, &x.grade_stirrup, stirrup(f, t, &corners, hook))?;
            if let Some((td, tail)) = tied {
                for &b in &across.0 {
                    out.push("tie", td, &x.grade_stirrup, tie(f.at(t, b, -extra_c), f.at(t, b, extra_c), f.b, tail))?;
                }
                for &c in &across.1 {
                    out.push("tie", td, &x.grade_stirrup, tie(f.at(t, -extra_b, c), f.at(t, extra_b, c), f.c, tail))?;
                }
            }
        }
    } else if ties.is_some() {
        return Err("reinforce: ties go with the stirrups: give a `stirrup` too".into());
    }
    Ok(out.bars)
}

/// Places for a layer of bars `p.diameter` thick from `lo` to `hi`, no further apart than `p.spacing`, with room between.
fn layer_at(lo: f64, hi: f64, p: &Pitch, gap: Option<f64>, what: &str) -> Result<(f64, Vec<f64>), String> {
    let d = diameter(what, p.diameter)?;
    let sp = spacing(what, p.spacing, d)?;
    if hi < lo - TOL {
        return Err(format!("reinforce: the {what} bars don't fit inside that cover"));
    }
    let places = spread(lo, hi, sp)?;
    let need = gap.unwrap_or_else(|| d.max(20.0));
    if let [a, b, ..] = places[..] {
        let clear = b - a - d;
        if clear < need - TOL {
            return Err(format!(
                "reinforce: {what} bars of {d} mm each {:.1} mm leave {clear:.1} mm between them, less than the {need} mm clearance: widen the spacing",
                b - a
            ));
        }
    }
    Ok((d, places))
}

/// What a strip footing's ends meet: how far along it the strips meeting each end (its start, its end) reach from the meeting, 0
/// where none does, and the outlines in plan of it and of them, the concrete its bars along it may run into.
struct Meets {
    meet: [f64; 2],
    width: f64,
    rings: Vec<Vec<P2>>,
    /// At each end (its start, its end), the ways in plan from the meeting into the strips met there, each with that strip's
    /// width: one where a strip ends there, two where the end lies on a strip's body (a T).
    ways: [Vec<(P2, f64)>; 2],
    /// The meeting points in plan, at its start and at its end.
    nodes: [P2; 2],
}

/// How long the arm a bar along a strip footing bends by into the strip it meets: mm, or a count of the bar's diameters.
#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
enum Arm {
    Mm(f64),
    Bars { diameters: f64 },
}

impl Meets {
    /// How far past its end (with `at_end`, else past its start) the line `q` mm across a strip `len` long in frame `f` leaves the
    /// concrete of `rings` taken together: from well inside, the first gap between the crossings of its edges that lies inside
    /// none of them.
    fn leaves(&self, f: &Frame, len: f64, q: f64, at_end: bool) -> f64 {
        let way = if at_end { P2(f.a[0], f.a[1]) } else { P2(-f.a[0], -f.a[1]) };
        // Back from the end by the most any meeting strip reaches and the strip's own width, so the walk starts in concrete.
        let back = self.meet.iter().fold(0.0, |m: f64, x| m.max(*x)) + self.width;
        let s0 = if at_end { (len - back).max(len / 2.0) } else { back.min(len / 2.0) };
        let p = f.at(s0, q, 0.0);
        let from = P2(p[0], p[1]);
        // A walk this long passes every edge of strips that meet at one end.
        let far = len + 4.0 * back;
        let mut ts: Vec<f64> = self
            .rings
            .iter()
            .flat_map(|r| (0..r.len()).filter_map(move |i| Some((*r.get(i)?, *r.get((i + 1) % r.len())?))))
            .filter_map(|(a, b)| crate::geom::crossing(from, from + way * far, a, b))
            .map(|t| t * far)
            .filter(|t| *t > TOL)
            .collect();
        ts.sort_by(f64::total_cmp);
        let inside = |t: f64| self.rings.iter().any(|r| crate::geom::contains(r, from + way * t));
        let mut last = 0.0;
        for t in ts {
            if !inside((last + t) / 2.0) {
                break;
            }
            last = t;
        }
        let done = if at_end { len - s0 } else { s0 };
        last - done
    }

    /// How far from `from`, a point in the concrete, a walk along `way` (a unit vector) goes before it leaves `rings` taken
    /// together; 0 where it starts outside them.
    fn exit(&self, from: P2, way: P2) -> f64 {
        let far = self.rings.iter().flatten().map(|p| (*p - from).length()).fold(0.0, f64::max) * 2.0 + 1.0;
        let mut ts: Vec<f64> = self
            .rings
            .iter()
            .flat_map(|r| (0..r.len()).filter_map(move |i| Some((*r.get(i)?, *r.get((i + 1) % r.len())?))))
            .filter_map(|(a, b)| crate::geom::crossing(from, from + way * far, a, b))
            .map(|t| t * far)
            .filter(|t| *t > TOL)
            .collect();
        ts.sort_by(f64::total_cmp);
        let inside = |t: f64| self.rings.iter().any(|r| crate::geom::contains(r, from + way * t));
        let mut last = 0.0;
        for t in ts {
            if !inside((last + t) / 2.0) {
                break;
            }
            last = t;
        }
        last
    }

    /// Where a bar along the strip (frame `f`, `len` long), `q` across it, bends into the strip met at its end (with `at_end`,
    /// else at its start), and the way it bends: on the line of the strip met that lies as far across it as the bar lies across
    /// its own, measured to the left of the way each runs from the bars' side, so the bars nest and never cross; at a T toward
    /// the side the bar lies on. `inset` keeps the line inside the strip met (its side cover and the bar's half). None where
    /// nothing is met there or the two lines don't cross.
    fn bend(&self, f: &Frame, len: f64, q: f64, at_end: bool, inset: f64) -> Option<(P2, P2)> {
        let i = usize::from(at_end);
        let a = P2(f.a[0], f.a[1]);
        let (into, q_into) = if at_end { (a, q) } else { (P2(-a.0, -a.1), -q) };
        let left = |v: P2| P2(-v.1, v.0);
        let (way, width) = *self.ways[i].iter().max_by(|x, y| {
            let side = |w: &P2| w.dot(left(into)) * if q_into < 0.0 { -1.0 } else { 1.0 };
            side(&x.0).total_cmp(&side(&y.0))
        })?;
        let most = (width / 2.0 - inset).max(0.0);
        let t = q_into.clamp(-most, most);
        let node = self.nodes[i];
        let p = f.at(if at_end { len } else { 0.0 }, q, 0.0);
        let on = node + left(way) * t;
        let s = crate::geom::line_intersection(P2(p[0], p[1]), P2(p[0], p[1]) + into, on, on + way)?;
        Some((s, way))
    }
}

/// A strip footing `len` long, `w` wide and `h` thick, in the frame `f` of its centre line (`a` along it, `b` across, `c` up, the
/// section centred on it): `transverse` bars across it on the bottom cover, spaced along it, their ends turned `hook` mm up, and
/// `longitudinal` bars along it over them, spaced across it. The side cover holds at its ends too, but where another strip
/// footing meets an end, `meet` mm of it along this one (at its start, at its end): there the bars along it run on across the
/// other to a cover short of its far face, and the bars across it stop at its near face, so the two strips' bars along them
/// mesh where they cross, and no bars across are laid there twice.
///
/// With `lift`, the bars along it lie a bar higher, on the ones along the strip it meets, which are taken to be alike.
fn strip(f: &Frame, len: f64, (w, h): (f64, f64), ends: &Meets, lift: bool, x: &Common, mut a: Args) -> Result<Vec<Bar>, String> {
    let meet = ends.meet;
    let across = a.take::<Pitch>("transverse")?;
    let along = a.take::<Pitch>("longitudinal")?;
    let hook = reach("hook", a.take::<f64>("hook")?)?.unwrap_or(0.0);
    let arm = a.take::<Arm>("corner_arm")?;
    a.done("a strip footing; it takes cover, grade, clearance, transverse, longitudinal, hook and corner_arm")?;
    if across.is_none() && along.is_none() {
        return Err("reinforce: nothing to reinforce with: give `transverse` or `longitudinal` bars".into());
    }
    let cv = &x.cover;
    if cv.bottom + cv.top >= h - TOL {
        return Err(format!(
            "reinforce: a cover of {} mm below and {} mm above leaves nothing of a strip footing {h} mm thick",
            cv.bottom, cv.top
        ));
    }
    let (half, top) = (w / 2.0 - cv.sides, h / 2.0 - cv.top);
    if half <= TOL || len - 2.0 * cv.sides <= TOL {
        return Err("reinforce: the strip footing is too small for that cover".into());
    }
    let mut out = Out { bars: Vec::new() };
    // The layers one on the other from the bottom cover up.
    let mut level = -h / 2.0 + cv.bottom;
    if let Some(p) = across {
        let from = |m: f64| if m > 0.0 { m } else { cv.sides };
        let (lo, hi) = (from(meet[0]) + p.diameter / 2.0, len - from(meet[1]) - p.diameter / 2.0);
        let (dia, places) = layer_at(lo, hi, &p, x.clearance, "transverse")?;
        let c = level + dia / 2.0;
        level += dia;
        if c + hook + dia / 2.0 > top + TOL {
            return Err(format!(
                "reinforce: a hook of {hook} mm turned up from the transverse bars reaches past the top cover of a strip footing {h} mm thick"
            ));
        }
        for q in places {
            let mut path = vec![f.at(q, -half, c), f.at(q, half, c)];
            if hook > 0.0 {
                path.insert(0, f.at(q, -half, c + hook));
                path.push(f.at(q, half, c + hook));
            }
            out.push("transverse", dia, &x.grade, path)?;
        }
    }
    if let Some(p) = along {
        let (dia, places) = layer_at(-half + p.diameter / 2.0, half - p.diameter / 2.0, &p, x.clearance, "longitudinal")?;
        let c = level + dia / 2.0 + if lift { dia } else { 0.0 };
        if c + dia / 2.0 > top + TOL {
            let raised = if lift { ", a bar higher where it meets another strip footing," } else { "" };
            return Err(format!("reinforce: the longitudinal bars{raised} don't fit under the top cover of a strip footing {h} mm thick"));
        }
        let arm = match arm {
            None => None,
            Some(Arm::Mm(v)) => Some(v),
            Some(Arm::Bars { diameters }) => Some(diameters * dia),
        };
        if arm.is_some_and(|v| !v.is_finite() || v <= 0.0 || v > MAX_COORD) {
            return Err(format!("reinforce: `corner_arm` is a length over 0 mm, in mm or in `diameters`, up to {MAX_COORD} mm"));
        }
        for q in places {
            // Into a strip it meets, each bar runs to a cover short of where its own line leaves the concrete; else a cover short
            // of its own end.
            let start = if meet[0] > 0.0 { ends.leaves(f, len, q, false) - cv.sides } else { -cv.sides };
            let end = if meet[1] > 0.0 { ends.leaves(f, len, q, true) - cv.sides } else { -cv.sides };
            let (from, to) = (f.at(-start, q, c), f.at(len + end, q, c));
            let mut path = vec![from, to];
            // With an arm, it bends in plan into the strip it meets instead: on that strip's line, then on along it by the arm,
            // or a cover short of where the concrete ends.
            if let Some(arm) = arm {
                for at_end in [false, true] {
                    if meet[usize::from(at_end)] <= 0.0 {
                        continue;
                    }
                    let Some((p, way)) = ends.bend(f, len, q, at_end, cv.sides + dia / 2.0) else { continue };
                    let leg = arm.min(ends.exit(p, way) - cv.sides);
                    if leg <= TOL {
                        continue;
                    }
                    let (bend, tip) = ([p.0, p.1, from[2]], [p.0 + way.0 * leg, p.1 + way.1 * leg, from[2]]);
                    if at_end {
                        let n = path.len();
                        path[n - 1] = bend;
                        path.push(tip);
                    } else {
                        path[0] = bend;
                        path.insert(0, tip);
                    }
                }
            }
            out.push("longitudinal", dia, &x.grade, path)?;
        }
    }
    Ok(out.bars)
}

fn footing(f: &Frame, thick: f64, (w, d): (f64, f64), round: bool, x: &Common, mut a: Args) -> Result<Vec<Bar>, String> {
    let mesh = a.take::<Mesh>("mesh")?;
    a.done("a footing; it takes cover, grade, clearance and mesh")?;
    let Some(mesh) = mesh.filter(|m| m.x.is_some() || m.y.is_some()) else {
        return Err("reinforce: nothing to reinforce with: give a `mesh` with `x` or `y` bars".into());
    };
    let hook = reach("hook", mesh.hook)?.unwrap_or(0.0);
    let cv = &x.cover;
    let mut out = Out { bars: Vec::new() };
    // The layers one on the other from the bottom cover up.
    let mut level = cv.bottom;
    for (layer, p, along, across) in [("mesh x", mesh.x, w, d), ("mesh y", mesh.y, d, w)] {
        let Some(p) = p else { continue };
        // Round, a bar stops at the circle, 450 from the middle of a 1000 footing with 50 of cover.
        let reach_ = along / 2.0 - cv.sides;
        let (lo, hi) = (-across / 2.0 + cv.sides + p.diameter / 2.0, across / 2.0 - cv.sides - p.diameter / 2.0);
        let (dia, places) = layer_at(lo, hi, &p, x.clearance, layer)?;
        if reach_ <= TOL {
            return Err("reinforce: the footing is too small for that cover".into());
        }
        let c = level + dia / 2.0;
        level += dia;
        if hook > 0.0 && c + hook + dia / 2.0 > thick - cv.top {
            return Err(format!(
                "reinforce: a hook of {hook} mm turned up from the {layer} bars reaches past the top cover of a footing {thick} mm thick"
            ));
        }
        for q in places {
            let half = if round { (reach_ * reach_ - q * q).max(0.0).sqrt() } else { reach_ };
            if half <= TOL {
                continue;
            }
            // x bars run along the footing's width at q across it; y bars along its depth.
            let end = |s: f64, c: f64| if layer == "mesh x" { f.at(s, q, c) } else { f.at(q, s, c) };
            let mut path = vec![end(-half, c), end(half, c)];
            if hook > 0.0 {
                path.insert(0, end(-half, c + hook));
                path.push(end(half, c + hook));
            }
            out.push(layer, dia, &x.grade, path)?;
        }
    }
    if level + cv.top > thick + TOL {
        return Err(format!("reinforce: the mesh doesn't fit the footing's {thick} mm thickness between the covers"));
    }
    Ok(out.bars)
}

/// The stretches of the line across `c` (along x, else along y) inside `rings` taken together, so a ring inside another is a
/// hole, each shortened by `inset` at both ends.
fn chords(rings: &[&[P2]], c: f64, along_x: bool, inset: f64) -> Vec<(f64, f64)> {
    let key = |p: &P2| if along_x { (p.0, p.1) } else { (p.1, p.0) };
    let mut hits = Vec::new();
    for ring in rings {
        for (i, p) in ring.iter().enumerate() {
            let Some(q) = ring.get((i + 1) % ring.len()) else { continue };
            let ((u0, v0), (u1, v1)) = (key(p), key(q));
            if (v0 <= c) != (v1 <= c) {
                hits.push(u0 + (c - v0) * (u1 - u0) / (v1 - v0));
            }
        }
    }
    hits.sort_by(f64::total_cmp);
    hits.chunks(2).filter_map(|w| if let [a, b] = w { Some((a + inset, b - inset)) } else { None }).filter(|(a, b)| b - a > TOL).collect()
}

/// A floor's mesh. Its top may slope (`plane`, `base` the level's height): each layer is `off` mm below the top face, square to it,
/// which is `off` times the secant of the slope plumb; a leg of a hook runs square to it too.
fn slab(fl: &crate::model::Floor, plane: &Plane, base: f64, thick: f64, x: &Common, mut a: Args) -> Result<Vec<Bar>, String> {
    let bottom = a.take::<Grid>("bottom")?.filter(|g| g.x.is_some() || g.y.is_some());
    let upper = a.take::<Grid>("top")?.filter(|g| g.x.is_some() || g.y.is_some());
    a.done("a floor; it takes cover, grade, clearance, bottom and top")?;
    if bottom.is_none() && upper.is_none() {
        return Err("reinforce: nothing to reinforce with: give a `bottom` or a `top` mesh with `x` or `y` bars".into());
    }
    let cv = &x.cover;
    let (Some((x0, x1)), Some((y0, y1))) = (span(fl.boundary.iter().map(|p| p.0)), span(fl.boundary.iter().map(|p| p.1))) else {
        return Err("reinforce: the floor has no outline".into());
    };
    let mut rings: Vec<&[P2]> = vec![&fl.boundary];
    rings.extend(fl.openings.iter().map(Vec::as_slice));
    // Each layer's distance below the top face, from the bottom face up and from the top face down, x bars before y.
    struct Layer {
        name: &'static str,
        along_x: bool,
        pitch: Pitch,
        off: f64,
        down: bool,
        hook: f64,
    }
    let mut layers: Vec<Layer> = Vec::new();
    let (mut up, mut down) = (cv.bottom, cv.top);
    for (name, grid) in [("bottom", bottom.as_ref()), ("top", upper.as_ref())] {
        let Some(g) = grid else { continue };
        let hook = reach("hook", g.hook)?.unwrap_or(0.0);
        for (axis, p) in [("x", g.x.as_ref()), ("y", g.y.as_ref())] {
            let Some(p) = p else { continue };
            let d = diameter(name, p.diameter)?;
            let layer: &'static str = match (name, axis) {
                ("bottom", "x") => "bottom x",
                ("bottom", _) => "bottom y",
                (_, "x") => "top x",
                _ => "top y",
            };
            let off = if name == "bottom" { thick - up - d / 2.0 } else { down + d / 2.0 };
            if name == "bottom" {
                up += d;
            } else {
                down += d;
            }
            layers.push(Layer {
                name: layer,
                along_x: axis == "x",
                pitch: Pitch { diameter: p.diameter, spacing: p.spacing },
                off,
                down: name == "top",
                hook,
            });
        }
    }
    let widest = layers.iter().map(|l| l.pitch.diameter).fold(0.0, f64::max);
    let gap = x.clearance.unwrap_or_else(|| widest.max(20.0));
    if bottom.is_some() && upper.is_some() {
        let between = (thick - up) - down;
        if between < gap - TOL {
            return Err(format!(
                "reinforce: the meshes at the top and the bottom meet: {between:.1} mm between them, less than the {gap} mm clearance"
            ));
        }
    } else if (bottom.is_some() && up + cv.top > thick + TOL) || (upper.is_some() && down + cv.bottom > thick + TOL) {
        return Err(format!("reinforce: the mesh doesn't fit the floor's {thick} mm thickness between the covers"));
    }
    // The way square to the top, up: the slope leans it, and the secant stretches a distance from it plumb.
    let secant = (1.0 + plane.g.dot(plane.g)).sqrt();
    let normal = [-plane.g.0 / secant, -plane.g.1 / secant, 1.0 / secant];
    let mut out = Out { bars: Vec::new() };
    for l in layers {
        let (lo, hi) = if l.along_x {
            (y0 + cv.sides + l.pitch.diameter / 2.0, y1 - cv.sides - l.pitch.diameter / 2.0)
        } else {
            (x0 + cv.sides + l.pitch.diameter / 2.0, x1 - cv.sides - l.pitch.diameter / 2.0)
        };
        let (dia, places) = layer_at(lo, hi, &l.pitch, x.clearance, l.name)?;
        // A leg turns up from a bottom layer and down from a top one, and stays inside the other face's cover.
        let room = if l.down { thick - cv.bottom - dia / 2.0 - l.off } else { l.off - cv.top - dia / 2.0 };
        if l.hook > room + TOL {
            return Err(format!(
                "reinforce: a hook of {} mm doesn't fit the {} bars, which have {room:.1} mm to the cover on the other face",
                l.hook, l.name
            ));
        }
        let turn = if l.down { -1.0 } else { 1.0 };
        let grade = &x.grade;
        for q in places {
            for (s, e) in chords(&rings, q, l.along_x, cv.sides) {
                let at = |s: f64| {
                    let p = if l.along_x { P2(s, q) } else { P2(q, s) };
                    [p.0, p.1, plane.at(p) - base - l.off * secant]
                };
                let leg = |p: P3| (l.hook > TOL).then(|| add(p, mul(normal, turn * l.hook)));
                let (a, b) = (at(s), at(e));
                out.push(l.name, dia, grade, with_legs(leg(a), a, b, leg(b)))?;
            }
        }
    }
    Ok(out.bars)
}

/// The least and the most of `xs`.
fn span(xs: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    xs.fold(None, |s: Option<(f64, f64)>, x| Some(s.map_or((x, x), |(lo, hi)| (lo.min(x), hi.max(x)))))
}

/// Under this sine of the angle between two strip footings that meet, they run on nearly in line: the bars of one lap with the
/// other's rather than cross it, and its end is left square.
const MIN_SINE: f64 = 0.1;
/// How near two components of a strip footing's way in plan count as equal, for which of two meeting strips runs more nearly north.
const EPS_DIR: f64 = 1e-9;

/// The kinds of host a preset is for.
pub const KINDS: [&str; 5] = ["beam", "column", "footing", "strip_footing", "floor"];
/// The most presets a project holds, and the most bytes one's parameters take as JSON.
pub const MAX_PRESETS: usize = 256;
const MAX_PRESET_BYTES: usize = 16 * 1024;

/// A name for a set of the parameters `reinforce` takes for one kind of host (everything but the host itself), kept in the
/// project to arm others alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub kind: String,
    pub params: Map<String, Value>,
}

/// The kind of host `e` is, if it is one `reinforce` arms.
pub fn kind_of(e: &Element) -> Option<&'static str> {
    match e {
        Element::Beam(_) => Some("beam"),
        Element::Column(_) | Element::StructuralColumn(_) => Some("column"),
        Element::Footing(_) => Some("footing"),
        Element::StripFooting(_) => Some("strip_footing"),
        Element::Floor(_) => Some("floor"),
        _ => None,
    }
}

/// The parameters a host of `kind` takes besides the ones every host takes.
fn own(kind: &str) -> &'static [&'static str] {
    match kind {
        "beam" => &["bottom", "top", "stirrup", "skin", "anchor"],
        "column" => &["bars", "stirrup", "ties", "anchor"],
        "footing" => &["mesh"],
        "strip_footing" => &["transverse", "longitudinal", "hook"],
        _ => &["bottom", "top"],
    }
}

impl Preset {
    /// Whether the preset is one the project may hold, by `name`: a kind of host, parameters of that kind and no other, in a
    /// size the file may carry. It is checked against a host only when it arms one.
    pub fn check(&self, name: &str) -> Result<(), String> {
        if name.trim().is_empty() || name.chars().count() > MAX_TEXT {
            return Err(format!(
                "reinforcement preset `{}`: its name is 1 to {MAX_TEXT} characters",
                name.chars().take(40).collect::<String>()
            ));
        }
        if !KINDS.contains(&self.kind.as_str()) {
            return Err(format!("reinforcement preset `{name}`: `kind` is one of {}, not `{}`", KINDS.join(", "), self.kind));
        }
        let common = ["cover", "grade", "grade_stirrup", "clearance"];
        if let Some(k) = self.params.keys().find(|k| !common.contains(&k.as_str()) && !own(&self.kind).contains(&k.as_str())) {
            return Err(format!(
                "reinforcement preset `{name}`: `{k}` isn't a parameter of a {}: {}, {}",
                self.kind,
                common.join(", "),
                own(&self.kind).join(", ")
            ));
        }
        if serde_json::to_string(&self.params).map_or(usize::MAX, |s| s.len()) > MAX_PRESET_BYTES {
            return Err(format!("reinforcement preset `{name}`: its params take more than {MAX_PRESET_BYTES} bytes"));
        }
        Ok(())
    }
}
