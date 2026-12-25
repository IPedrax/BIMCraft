//! Ground from flat contours: a survey's contour lines drawn with no heights, given them by lines drawn across them, each from
//! a height at the first contour it crosses, an interval more or less at each one after
//! ([the site](../../../../docs/areas/site.md#ground-from-flat-contours)). [`heights`] works them out; `flat_contours` says what
//! came of it, and `toposolid_import`'s `flat` makes ground of them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};

use crate::commands::{bad, hundredth, id_opt, num, only};
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, MAX_COORD, Model};
use crate::site::surface::Line;

/// Ends of two pieces within this of each other are one place, mm.
const TOUCH: f64 = 10.0;
/// How wide a gap in a contour is bridged unless `gap` says, mm: what a height written in it takes.
pub const GAP: f64 = 5000.0;
/// How far a piece on the other side of a gap may be turned off the way across it: the cosine.
const AHEAD: f64 = 0.8;
/// The most points of contours read, and the most lines across them, with the most points they have together.
const MAX_SEGMENTS: usize = 2_000_000;
pub const MAX_LINES: usize = 200;
const MAX_ACROSS: usize = 1000;
/// Every how many contours a main one is drawn, unless `major_every` says.
pub const MAJOR_EVERY: u32 = 5;
/// The most issues the reply lists.
const MAX_ISSUES: usize = 100;

/// A line drawn across contours: the height of the first it crosses, mm, and whether the ground falls along it from there.
#[derive(Clone, Debug, PartialEq)]
pub struct Across {
    pub points: Vec<P2>,
    pub start: f64,
    pub falls: bool,
}

/// What to give heights to, and by what.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    /// The layers of the contours, main and others; none, every layer.
    pub layers: Vec<String>,
    /// Which of them hold the main contours, and every how many contours one is.
    pub major_layers: Vec<String>,
    pub major_every: u32,
    /// The height between a contour and the next, mm.
    pub interval: f64,
    pub gap: f64,
    /// The survey's height that is the project's zero, mm.
    pub zero: f64,
    pub lines: Vec<Across>,
}

/// A contour: the pieces of the drawing it is made of, in the project's mm, and the height it was given.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contour {
    pub pieces: Vec<(Vec<P2>, bool)>,
    pub major: bool,
    pub z: Option<f64>,
}

/// Contours with their heights, and what to look at: where, and in words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heights {
    pub contours: Vec<Contour>,
    pub issues: Vec<(P2, String)>,
    /// What the starts would be moved by for the main contours to stand at whole multiples, where they all miss by as much.
    pub shift: Option<f64>,
}

impl Heights {
    /// The height the first contour that `across` crosses has, if it has one.
    pub fn first_height(&self, across: &[P2]) -> Option<f64> {
        self.contours.get(crossings(&self.contours, across).first()?.0)?.z
    }

    /// The contours with a height, as a terrain's lines, the survey's `zero` the project's.
    pub fn lines(&self, zero: f64) -> Vec<Line> {
        self.contours
            .iter()
            .filter_map(|c| Some((c, c.z?)))
            .flat_map(|(c, z)| {
                c.pieces.iter().map(move |(pts, closed)| Line { points: pts.clone(), z: vec![z - zero; pts.len()], closed: *closed })
            })
            .collect()
    }
}

/// The first of a chain of pieces found to be one contour.
fn first(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}

fn join(root: &mut [usize], a: usize, b: usize) {
    let (a, b) = (first(root, a), first(root, b));
    root[a.max(b)] = a.min(b);
}

/// An open piece's end: which piece, where, and the way out of it there.
struct End {
    piece: usize,
    at: P2,
    out: P2,
}

/// Which pieces are one contour, by the first of each: those that touch end to end, two at a place, and those across a gap from
/// each other that run on the same way. Only pieces of one layer join.
fn joined(pieces: &[(Vec<P2>, bool)], layers: &[usize], gap: f64) -> Vec<usize> {
    let mut root: Vec<usize> = (0..pieces.len()).collect();
    let ends: Vec<End> = pieces
        .iter()
        .enumerate()
        .filter(|(_, (_, closed))| !closed)
        .flat_map(|(piece, (pts, _))| {
            let end = |a: Option<&P2>, b: Option<&P2>| Some(End { piece, at: *a?, out: (*a? - *b?).unit() });
            [end(pts.first(), pts.get(1)), end(pts.last(), pts.len().checked_sub(2).and_then(|i| pts.get(i)))]
        })
        .flatten()
        .collect();
    // The ends by square, so each looks only at those near it.
    let near = |size: f64, free: &dyn Fn(usize) -> bool| {
        let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (i, e) in ends.iter().enumerate().filter(|(i, _)| free(*i)) {
            cells.entry(((e.at.0 / size).floor() as i64, (e.at.1 / size).floor() as i64)).or_default().push(i);
        }
        cells
    };
    let around = |cells: &HashMap<(i64, i64), Vec<usize>>, size: f64, i: usize| -> Vec<usize> {
        let at = ends[i].at;
        let (x, y) = ((at.0 / size).floor() as i64, (at.1 / size).floor() as i64);
        let mut out = Vec::new();
        for cell in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy))) {
            out.extend(
                cells
                    .get(&cell)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|j| *j != i && layers[ends[*j].piece] == layers[ends[i].piece] && ends[*j].at.dist(at) <= size),
            );
        }
        out
    };
    let touching = near(TOUCH, &|_| true);
    let mut met = vec![false; ends.len()];
    for i in 0..ends.len() {
        let there = around(&touching, TOUCH, i);
        met[i] = !there.is_empty();
        if let [j] = there[..] {
            join(&mut root, ends[i].piece, ends[j].piece);
        }
    }
    if gap > TOUCH {
        let free = near(gap, &|i| !met[i]);
        // The nearest end ahead, where each is the other's.
        let ahead: Vec<Option<usize>> = (0..ends.len())
            .map(|i| {
                if met[i] {
                    return None;
                }
                let e = &ends[i];
                let on = |j: &usize| {
                    let way = (ends[*j].at - e.at).unit();
                    way.dot(e.out) >= AHEAD && way.dot(ends[*j].out) <= -AHEAD
                };
                around(&free, gap, i).into_iter().filter(on).min_by(|a, b| ends[*a].at.dist(e.at).total_cmp(&ends[*b].at.dist(e.at)))
            })
            .collect();
        for (i, j) in ahead.iter().enumerate().filter_map(|(i, j)| Some((i, (*j)?))) {
            if i < j && ahead[j] == Some(i) {
                join(&mut root, ends[i].piece, ends[j].piece);
            }
        }
    }
    (0..pieces.len()).map(|i| first(&mut root, i)).collect()
}

/// The contours of placed drawing `import` that `q` asks for, joined, none with a height yet.
fn contours(m: &Model, import: Id, q: &Query) -> Result<Vec<Contour>, String> {
    let Some(Element::CadImport(ci)) = m.elements.get(import) else {
        return Err(format!("{import} is not a cadimport"));
    };
    let cad = m.cads.get(&ci.cad).ok_or_else(|| format!("the drawing `{}` of cadimport {import} is missing", ci.cad))?;
    if let Some(l) =
        q.layers.iter().chain(&q.major_layers).find(|l| cad.dxf().layer(l).is_none() && !cad.dxf().entities.iter().any(|e| e.layer == **l))
    {
        return Err(format!("the drawing `{}` has no layer `{l}`", ci.cad));
    }
    let place = crate::model::cad_place(ci);
    let major: BTreeSet<&str> = q.major_layers.iter().map(String::as_str).collect();
    let wanted =
        |layer: &str| (q.layers.is_empty() && q.major_layers.is_empty()) || q.layers.iter().any(|l| l == layer) || major.contains(layer);
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut pieces, mut layers, mut segments) = (Vec::new(), Vec::new(), 0usize);
    for e in cad.dxf().entities.iter().filter(|e| cad.shows(e, &ci.hidden) && wanted(&e.layer)) {
        if matches!(e.shape, crate::dxf::Shape::Fill { .. }) {
            continue;
        }
        let n = names.len();
        let layer = *names.entry(&e.layer).or_insert(n);
        for (pts, closed) in crate::cad::paths(&e.shape) {
            let mut pts: Vec<P2> = pts.into_iter().map(&place).collect();
            pts.dedup_by(|a, b| a.dist(*b) < 0.01);
            // A line that ends where it starts goes round, whether or not the drawing says so.
            let round = pts.len() > 3 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.dist(*b) <= TOUCH);
            if round {
                pts.pop();
            }
            if pts.len() < 2 || !pts.iter().all(|p| p.is_finite() && p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD) {
                continue;
            }
            segments += pts.len();
            if segments > MAX_SEGMENTS {
                return Err(format!("the drawing's contours have more than {MAX_SEGMENTS} points: choose fewer layers"));
            }
            pieces.push((pts, closed || round));
            layers.push((layer, major.contains(e.layer.as_str())));
        }
    }
    if pieces.is_empty() {
        return Err("the drawing has no lines on those layers".into());
    }
    let of = joined(&pieces, &layers.iter().map(|l| l.0).collect::<Vec<_>>(), q.gap);
    let mut out: BTreeMap<usize, Contour> = BTreeMap::new();
    for ((piece, root), (_, major)) in pieces.into_iter().zip(of).zip(layers) {
        let c = out.entry(root).or_default();
        c.major = major;
        c.pieces.push(piece);
    }
    Ok(out.into_values().collect())
}

/// Where line `across` crosses the contours, in order along it: the contour and the place.
fn crossings(contours: &[Contour], across: &[P2]) -> Vec<(usize, P2)> {
    let mut found: Vec<(f64, usize, P2)> = Vec::new();
    let mut before = 0.0;
    for w in across.windows(2) {
        let &[a, b] = w else { continue };
        let (lo, hi) = (P2(a.0.min(b.0), a.1.min(b.1)), P2(a.0.max(b.0), a.1.max(b.1)));
        let u = b - a;
        for (k, c) in contours.iter().enumerate() {
            for (pts, closed) in &c.pieces {
                let beside = |of: fn(&P2) -> f64, lo: f64, hi: f64| pts.iter().all(|p| of(p) < lo) || pts.iter().all(|p| of(p) > hi);
                if beside(|p| p.0, lo.0, hi.0) || beside(|p| p.1, lo.1, hi.1) {
                    continue;
                }
                let last = if *closed { pts.last().copied().zip(pts.first().copied()) } else { None };
                for (c, d) in pts.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).chain(last) {
                    if c.0.max(d.0) < lo.0 || c.0.min(d.0) > hi.0 || c.1.max(d.1) < lo.1 || c.1.min(d.1) > hi.1 {
                        continue;
                    }
                    let v = d - c;
                    let turn = u.cross(v);
                    if turn == 0.0 {
                        continue;
                    }
                    let (s, t) = ((c - a).cross(v) / turn, (c - a).cross(u) / turn);
                    if (0.0..=1.0).contains(&s) && (0.0..=1.0).contains(&t) {
                        found.push((before + s * u.length(), k, a + u * s));
                    }
                }
            }
        }
        before += u.length();
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    // A corner of a contour on the line is one crossing, not two.
    found.dedup_by(|b, a| a.1 == b.1 && b.0 - a.0 < 0.1);
    found.into_iter().map(|(_, k, p)| (k, p)).collect()
}

/// A height as an issue says it: in metres.
fn metres(z: f64) -> String {
    format!("{}", hundredth(z / 10.0) / 100.0)
}

/// The contours of placed drawing `import`, each with the height the lines across them give it.
pub fn heights(m: &Model, import: Id, q: &Query) -> Result<Heights, String> {
    let mut contours = contours(m, import, q)?;
    let mut issues: Vec<(P2, String)> = Vec::new();
    for (n, line) in q.lines.iter().enumerate() {
        let across = crossings(&contours, &line.points);
        let Some(&(k, at)) = across.first() else {
            let at = line.points.first().copied().unwrap_or_default();
            issues.push((at, format!("line {} crosses no contour", n + 1)));
            continue;
        };
        let mut way = if line.falls { -q.interval } else { q.interval };
        if let Some(z) = contours[k].z.filter(|z| (z - line.start).abs() > 0.5) {
            issues
                .push((at, format!("line {} starts at {} m on a contour another line has at {} m", n + 1, metres(line.start), metres(z))));
        }
        let mut z = *contours[k].z.get_or_insert(line.start);
        for w in across.windows(2) {
            let &[(was, _), (k, at)] = w else { continue };
            // The same contour again: the line went over a top or through a bottom, and goes on the other way.
            if k == was {
                way = -way;
                continue;
            }
            let next = z + way;
            match contours[k].z {
                None => contours[k].z = Some(next),
                Some(has) if (has - next).abs() <= 0.5 => {}
                // One it has come over before, or another line gave a height: a step back is a top or a bottom between them.
                Some(has) if (has - (z - way)).abs() <= 0.5 || (has - z).abs() <= 0.5 => way = -way,
                Some(has) => issues.push((
                    at,
                    format!(
                        "line {} comes to a contour of {} m where {} m is next: a contour is missing, broken, or crossed twice",
                        n + 1,
                        metres(has),
                        metres(next)
                    ),
                )),
            }
            z = contours[k].z.unwrap_or(next);
        }
    }
    // The main contours stand at whole multiples of their own interval.
    let step = q.interval * f64::from(q.major_every);
    let off = |z: f64| {
        let r = z.rem_euclid(step);
        if r > step - 0.5 || r < 0.5 { 0.0 } else { r }
    };
    let mains: Vec<(f64, P2)> =
        contours.iter().filter(|c| c.major).filter_map(|c| Some((off(c.z?), c.pieces.first()?.0.first().copied()?))).collect();
    let mut shift = None;
    if let Some((r, at)) = mains.first().copied() {
        if mains.iter().all(|(x, _)| (x - r).abs() <= 0.5) {
            if r > 0.0 {
                let by = if r > step / 2.0 { step - r } else { -r };
                shift = Some(by);
                issues.push((
                    at,
                    format!("no main contour is at a multiple of {} m: every start may be {} m off", metres(step), metres(by.abs())),
                ));
            }
        } else {
            for (_, at) in mains.iter().filter(|(r, _)| *r > 0.0) {
                issues.push((*at, format!("a main contour here is not at a multiple of {} m: one may be missing beside it", metres(step))));
            }
        }
    }
    Ok(Heights { contours, issues, shift })
}

/// The layers param `key` names.
fn layers(c: &str, p: &Value, key: &str) -> Result<Vec<String>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) if a.len() <= crate::model::MAX_HIDDEN => {
            a.iter().map(|v| v.as_str().map(String::from).ok_or_else(|| bad(c, format!("`{key}` lists layers by name, not {v}")))).collect()
        }
        Some(v) => Err(bad(c, format!("`{key}` is a list of up to {} layer names, not {v}", crate::model::MAX_HIDDEN))),
    }
}

/// `p`'s fields of a [`Query`]; those that must be there are `interval` and, but where `none` lets there be none, `lines`.
pub fn query(c: &str, p: &Value, none: bool) -> Result<Query, String> {
    let interval =
        num(c, p, "interval")?.ok_or_else(|| bad(c, "`interval`, the height between a contour and the next, mm, is required"))?;
    if !(1.0..=1.0e6).contains(&interval) {
        return Err(bad(c, format!("`interval` is from 1 to 1000000 mm, not {interval}")));
    }
    let gap = num(c, p, "gap")?.unwrap_or(GAP);
    if !(0.0..=1.0e6).contains(&gap) {
        return Err(bad(c, format!("`gap` is from 0 to 1000000 mm, not {gap}")));
    }
    let major_every = match num(c, p, "major_every")? {
        None => MAJOR_EVERY,
        Some(n) if n.fract() == 0.0 && (1.0..=100.0).contains(&n) => n as u32,
        Some(n) => return Err(bad(c, format!("`major_every` is a whole number from 1 to 100, not {n}"))),
    };
    let list = match p.get("lines") {
        None | Some(Value::Null) if none => &Vec::new(),
        Some(Value::Array(a)) if a.len() <= MAX_LINES && (none || !a.is_empty()) => a,
        _ => return Err(bad(c, format!("`lines` is [{{line: [[x, y], …], start, falls?}}, …], up to {MAX_LINES}"))),
    };
    let zero = num(c, p, "zero")?.unwrap_or(0.0);
    if zero.abs() > MAX_COORD {
        return Err(bad(c, format!("`zero` is within {MAX_COORD} mm, not {zero}")));
    }
    let mut lines: Vec<Across> = Vec::with_capacity(list.len());
    for (i, l) in list.iter().enumerate() {
        only(c, l, &["line", "start", "falls"])?;
        let points = crate::commands::points(c, l, "line").map_err(|e| format!("{e} (line {})", i + 1))?;
        if points.len() < 2
            || points.len() + lines.iter().map(|l| l.points.len()).sum::<usize>() > MAX_ACROSS
            || points.windows(2).map(|w| w[0].dist(w[1])).sum::<f64>() < TOUCH
        {
            return Err(bad(
                c,
                format!("line {} is 2 points or more that run across the contours, all lines up to {MAX_ACROSS} together", i + 1),
            ));
        }
        let start = num(c, l, "start")?.filter(|z| z.abs() <= MAX_COORD);
        let start =
            start.ok_or_else(|| bad(c, format!("line {}: `start`, the height of the first contour it crosses, mm, is required", i + 1)))?;
        lines.push(Across { points, start, falls: crate::commands::flag(c, l, "falls")? });
    }
    Ok(Query { layers: layers(c, p, "layers")?, major_layers: layers(c, p, "major_layers")?, major_every, interval, gap, zero, lines })
}

/// The fields `flat_contours` and `toposolid_import`'s `flat` share; `layers` is beside `flat` there.
const FIELDS: [&str; 6] = ["interval", "lines", "major_layers", "major_every", "gap", "zero"];

/// `toposolid_import`'s `flat`, with the `layers` beside it: the drawing's contours as a terrain's lines, and what to say.
pub(crate) fn import(c: &str, m: &Model, import: Id, p: &Value) -> Result<(Vec<Line>, Value), String> {
    let mut flat = p.get("flat").cloned().unwrap_or_default();
    only(c, &flat, &FIELDS)?;
    if let (Some(o), Some(l)) = (flat.as_object_mut(), p.get("layers")) {
        o.insert("layers".into(), l.clone());
    }
    let q = query(c, &flat, false)?;
    let h = heights(m, import, &q).map_err(|e| bad(c, e))?;
    let lines = h.lines(q.zero);
    if lines.is_empty() {
        return Err(bad(c, "`flat`: no line crosses a contour, so none has a height"));
    }
    Ok((lines, said(&h)))
}

/// Which of a drawing's `layers` hold its main contours and which the others, by the words offices name them with; both empty
/// where no name says.
pub fn guess<'a>(layers: impl Iterator<Item = &'a str>) -> (Vec<String>, Vec<String>) {
    const MAIN: [&str; 9] = ["major", "main", "index", "master", "primary", "thick", "haupt", "maestr", "princip"];
    const OTHER: [&str; 9] = ["minor", "sub", "intermed", "second", "regular", "thin", "neben", "zwischen", "contour"];
    // A layer of heights written in, of spot heights or of the sheet is no contour's.
    const NONE: [&str; 9] = ["text", "txt", "label", "anno", "elev-pt", "spot", "point", "frame", "border"];
    let has = |l: &str, words: &[&str]| words.iter().any(|w| l.contains(w));
    let (mut main, mut other) = (Vec::new(), Vec::new());
    for l in layers {
        let low = l.to_lowercase();
        if has(&low, &NONE) {
            continue;
        }
        if has(&low, &MAIN) {
            main.push(l.to_string());
        } else if has(&low, &OTHER) {
            other.push(l.to_string());
        }
    }
    (main, other)
}

/// `flat_contours {import, interval, lines?, layers?, major_layers?, major_every?, gap?}`: what heights the lines give a
/// drawing's flat contours, nothing made.
pub fn flat_contours(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "flat_contours";
    only(c, p, &[&["import", "layers"][..], &FIELDS].concat())?;
    let key = id_opt(c, p, "import")?.ok_or_else(|| bad(c, "`import`, the placed drawing, is required"))?;
    let import = s.model.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
    let q = query(c, p, true)?;
    Ok(said(&heights(&s.model, import, &q).map_err(|e| bad(c, e))?))
}

/// What `h` tells: how many contours have a height and which, those with none, and what to look at.
fn said(h: &Heights) -> Value {
    let mut by: BTreeMap<i64, (usize, bool)> = BTreeMap::new();
    for (c, z) in h.contours.iter().filter_map(|c| Some((c, c.z?))) {
        let e = by.entry((z * 100.0).round() as i64).or_default();
        (e.0, e.1) = (e.0 + 1, e.1 || c.major);
    }
    let unset: Vec<P2> = h.contours.iter().filter(|c| c.z.is_none()).filter_map(|c| c.pieces.first()?.0.first().copied()).collect();
    json!({
        "contours": h.contours.len(),
        "major": h.contours.iter().filter(|c| c.major).count(),
        "set": h.contours.len() - unset.len(),
        "unset": unset.len(),
        "unset_at": unset.iter().take(MAX_ISSUES).collect::<Vec<_>>(),
        "heights": by.iter().map(|(z, (n, major))| json!({"z": *z as f64 / 100.0, "contours": n, "major": major})).collect::<Vec<_>>(),
        "shift": h.shift.map(hundredth),
        "issue_count": h.issues.len(),
        "issues": h.issues.iter().take(MAX_ISSUES).map(|(at, message)| json!({"at": at, "message": message})).collect::<Vec<_>>(),
    })
}
