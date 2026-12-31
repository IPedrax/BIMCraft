//! Ground from flat contours: a survey's contour lines drawn with no heights
//! ([the site](../../../../docs/areas/site.md#ground-from-flat-contours)). [`trace`] joins the pieces of each contour
//! (`flat/join.rs`) and sees which face each other; [`Traced::heights`] works out from that how the ground runs (`flat/rise.rs`)
//! and how high it is, by the heights written in the drawing (`flat/written.rs`), by one or two given, or by the lowest.
//! `flat_contours` says what came of it, and `toposolid_import`'s `flat` makes ground of them.

pub mod join;
pub mod rise;
pub mod written;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::commands::{bad, flag, hundredth, id_opt, num, only, point};
use crate::dxf::Shape;
use crate::engine::Session;
use crate::geom::P2;
use crate::model::{Element, Id, MAX_COORD, Model};
use crate::site::surface::Line;
use join::{Grid, Joined, TOUCH};
use rise::{Facing, Known, Rise};
use written::{Text, Written};

/// The most points of contours read, and the most heights given.
const MAX_SEGMENTS: usize = 2_000_000;
pub const MAX_KNOWN: usize = 100;
/// Every how many contours a main one is drawn, unless `major_every` says.
pub const MAJOR_EVERY: u32 = 5;
/// The most issues the reply lists.
const MAX_ISSUES: usize = 100;
/// How near a contour the place of a height given is, of the drawing's diagonal.
const NEAR: f64 = 0.05;

/// What to give heights to, and by what.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    /// The layers of the contours, main and others; none, every layer.
    pub layers: Vec<String>,
    /// Which of them hold the main contours, and every how many contours one is.
    pub major_layers: Vec<String>,
    pub major_every: u32,
    /// The height between a contour and the next, mm; none, as the heights written in the drawing have it.
    pub interval: Option<f64>,
    /// The widest gap bridged, mm; none, a few times the drawing's usual one.
    pub gap: Option<f64>,
    /// The survey's height that is the project's zero, mm.
    pub zero: f64,
    /// Heights given: the contour nearest a place, and its height, mm.
    pub known: Vec<(P2, f64)>,
    /// The height of the lowest contour, mm, where neither the drawing nor `known` says one.
    pub lowest: Option<f64>,
    /// Whether to turn the ground upside down where which way is up was a guess.
    pub flip: bool,
    /// Whether the heights written in the drawing are read.
    pub written: bool,
}

impl Query {
    /// Whether tracing the drawing for this and for `o` comes to the same.
    pub fn traces_as(&self, o: &Query) -> bool {
        (&self.layers, &self.major_layers, self.gap) == (&o.layers, &o.major_layers, o.gap)
    }
}

/// A contour in one line, in the project's mm, with the segments that bridge its gaps and the height it was given.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contour {
    pub points: Vec<P2>,
    pub closed: bool,
    pub bridges: Vec<[P2; 2]>,
    pub major: bool,
    pub z: Option<f64>,
}

/// What says how high the ground is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    /// The heights written in the drawing.
    Written,
    /// Heights given.
    Known,
    /// The height of the lowest contour, given or taken to be 0.
    #[default]
    Lowest,
}

impl By {
    pub fn name(self) -> &'static str {
        match self {
            By::Written => "written",
            By::Known => "known",
            By::Lowest => "lowest",
        }
    }
}

/// Contours with their heights, and what to look at: where, and in words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heights {
    pub contours: Vec<Contour>,
    pub issues: Vec<(P2, String)>,
    /// The height between a contour and the next, mm, and the same as the drawing's written heights have it.
    pub interval: f64,
    pub written_interval: Option<f64>,
    pub by: By,
    /// Whether which way is up is a guess by the contours' shape.
    pub guessed: bool,
    /// How many contours' written heights were read.
    pub read: usize,
    /// What every height would be moved by for the main contours to stand at whole multiples, where they all miss by as much.
    pub shift: Option<f64>,
    /// Whether the lines already have heights of their own in the drawing.
    pub elevated: bool,
}

impl Heights {
    /// The contours with a height, as a terrain's lines, the survey's `zero` the project's.
    pub fn lines(&self, zero: f64) -> Vec<Line> {
        self.contours.iter().filter_map(|c| Some(Line::contour(c.z? - zero, c.points.clone(), c.closed))).collect()
    }

    /// The lowest and the highest height given.
    pub fn range(&self) -> Option<(f64, f64)> {
        let zs = self.contours.iter().filter_map(|c| c.z);
        zs.fold(None, |r, z| Some(r.map_or((z, z), |(lo, hi): (f64, f64)| (lo.min(z), hi.max(z)))))
    }
}

/// A drawing's contours, each in one line, and what faces what: all that doesn't hang on heights.
#[derive(Clone, Debug, Default)]
pub struct Traced {
    contours: Vec<Joined>,
    major: Vec<bool>,
    facing: Vec<Facing>,
    /// Ends of contours inside the survey.
    loose: Vec<P2>,
    written: Vec<Written>,
    /// What one of the drawing's written units is, mm.
    unit: f64,
    elevated: bool,
}

/// The contours of placed drawing `import` that `q` asks for, joined, none with a height yet.
pub fn trace(m: &Model, import: Id, q: &Query) -> Result<Traced, String> {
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
    let fits = |p: &P2| p.is_finite() && p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD;
    let major: BTreeSet<&str> = q.major_layers.iter().map(String::as_str).collect();
    let wanted =
        |layer: &str| (q.layers.is_empty() && q.major_layers.is_empty()) || q.layers.iter().any(|l| l == layer) || major.contains(layer);
    let mut names: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut pieces, mut texts, mut segments) = (Vec::new(), Vec::new(), 0usize);
    let mut heights: BTreeSet<i64> = BTreeSet::new();
    for e in cad.dxf().entities.iter().filter(|e| cad.shows(e, &ci.hidden)) {
        if let Shape::Text { at, height, angle, text, align, .. } = &e.shape {
            texts.extend(written::text(*at, *height, *angle, text, *align).map(|t| Text { at: place(t.at), size: t.size * ci.scale, ..t }));
            continue;
        }
        if !wanted(&e.layer) || matches!(e.shape, Shape::Fill { .. }) {
            continue;
        }
        let n = names.len();
        let layer = *names.entry(&e.layer).or_insert(n);
        if heights.len() < 3 {
            heights.extend(e.z.as_ref().and_then(crate::dxf::Z::range).map(|(lo, _)| (lo * 1e3) as i64));
        }
        for (pts, closed) in crate::cad::paths(&e.shape) {
            let mut points: Vec<P2> = pts.into_iter().map(&place).collect();
            points.dedup_by(|a, b| a.dist(*b) < 0.01);
            // A line that ends where it starts goes round, whether or not the drawing says so.
            let round = points.len() > 3 && points.first().zip(points.last()).is_some_and(|(a, b)| a.dist(*b) <= TOUCH);
            if round {
                points.pop();
            }
            if points.len() < 2 || !points.iter().all(fits) {
                continue;
            }
            segments += points.len();
            if segments > MAX_SEGMENTS {
                return Err(format!("the drawing's contours have more than {MAX_SEGMENTS} points: choose fewer layers"));
            }
            pieces.push(Joined { points, closed: closed || round, layer, bridges: Vec::new() });
        }
    }
    if pieces.is_empty() {
        return Err("the drawing has no lines on those layers".into());
    }
    texts.retain(|t| fits(&t.at));
    texts.truncate(written::MAX_TEXTS);
    let (contours, loose) = join::joined(pieces, &texts.iter().map(|t| t.at).collect::<Vec<_>>(), q.gap);
    let mains: BTreeSet<usize> = names.iter().filter(|(n, _)| major.contains(*n)).map(|(_, k)| *k).collect();
    Ok(Traced {
        major: contours.iter().map(|c| mains.contains(&c.layer)).collect(),
        facing: rise::facing(&contours),
        written: written::read(&contours, &texts),
        loose,
        contours,
        // A survey in feet or inches has its heights in feet, any other in metres.
        unit: if matches!(cad.dxf().unit.as_str(), "in" | "ft" | "US survey feet" | "yards") { 304.8 } else { 1000.0 },
        elevated: heights.len() > 1,
    })
}

/// A height as an issue says it: in metres.
fn metres(z: f64) -> String {
    format!("{}", hundredth(z / 10.0) / 100.0)
}

/// How a set of contours is turned and moved to stand at the heights known of some of them.
struct Placed {
    down: bool,
    by: i64,
    /// Whether the heights known say which way is up.
    sure: bool,
}

/// `set` of `r` as the heights known of its contours, counted in intervals, have it; none where none is known.
fn placed(r: &Rise, set: usize, heights: &[Option<i64>]) -> Option<Placed> {
    let known: Vec<(i64, i64)> =
        r.level.iter().zip(heights).zip(&r.set).filter(|(_, s)| **s == set).filter_map(|((l, h), _)| Some((*l, (*h)?))).collect();
    let (first, _) = known.first()?;
    // The way most agree with; where as many agree with both, the way they miss less.
    let fit = |sign: i64| {
        let mut by: BTreeMap<i64, usize> = BTreeMap::new();
        known.iter().for_each(|(l, h)| *by.entry(h - sign * l).or_default() += 1);
        let (by, n) = by.into_iter().max_by_key(|(_, n)| *n).unwrap_or_default();
        let miss: i64 = known.iter().map(|(l, h)| (h - sign * l - by).saturating_abs()).fold(0, i64::saturating_add);
        (n, -miss, by)
    };
    let (up, down) = (fit(1), fit(-1));
    let turned = (down.0, down.1) > (up.0, up.1);
    Some(Placed { down: turned, by: if turned { down.2 } else { up.2 }, sure: known.iter().any(|(l, _)| l != first) })
}

impl Traced {
    /// How the contours lie, with the heights that are known.
    fn rise(&self, heights: Vec<Option<i64>>, every: u32) -> Rise {
        // Where the drawing has main contours only, or none, they say nothing of those between.
        let both = self.major.iter().any(|m| *m) && self.major.iter().any(|m| !m);
        let major = (both && every > 1).then(|| (self.major.clone(), i64::from(every)));
        rise::rise(self.contours.len(), &self.facing, &Known { heights, major })
    }

    /// The contour nearest `at`, if one is near.
    fn at(&self, grid: &Grid, at: P2) -> Option<usize> {
        let near = grid.across() * NEAR;
        grid.near(at, near).into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k)| k)
    }

    /// The contours each with its height.
    pub fn heights(&self, q: &Query) -> Result<Heights, String> {
        let n = self.contours.len();
        let mut issues: Vec<(P2, String)> = Vec::new();
        let none = || vec![None; n];
        // What the written heights are apart, one contour from the next, goes by how the contours lie without them.
        let fit = if q.written { written::fit(&self.written, &self.rise(none(), q.major_every)) } else { None };
        let mut unit = self.unit;
        if let (Some(f), Some(i)) = (&fit, q.interval) {
            let same = |u: f64| (f.step * u - i).abs() <= i * 1e-3;
            unit = [unit, 1.0, 10.0, 304.8, 1000.0].into_iter().find(|u| same(*u)).unwrap_or(unit);
        }
        let written_interval = fit.as_ref().map(|f| f.step * unit);
        let interval = q.interval.or(written_interval).filter(|i| i.is_finite() && *i > 0.0).ok_or(
            "no heights that tell the interval are written in the drawing: give `interval`, the height between a contour and the next, mm",
        )?;
        if let Some(w) = written_interval.filter(|w| (w - interval).abs() > interval * 1e-3) {
            let at = self.written.first().and_then(|w| self.contours.get(w.contour)?.points.first().copied()).unwrap_or_default();
            issues.push((at, format!("the heights written are {} m apart, not {} m", metres(w), metres(interval))));
        }
        // Heights counted in intervals from `from`: those written, and over them those given.
        let mut heights: Vec<Option<i64>> = none();
        let mut from = None;
        if let Some(f) = &fit {
            from = Some(f.base * unit);
            for w in &self.written {
                let k = (w.value - f.base) / f.step;
                if (k - k.round()).abs() < 0.01 && k.abs() < 1e6 {
                    heights[w.contour] = Some(k.round() as i64);
                }
            }
        } else if let ([w, ..], true, true) = (&self.written[..], q.written, q.known.is_empty()) {
            // Heights written that tell no interval still say how high one contour is, where they all agree.
            if self.written.iter().all(|x| x.contour == w.contour && x.value == w.value) {
                (from, heights[w.contour]) = (Some(w.value * unit), Some(0));
            }
        }
        let read = heights.iter().flatten().count();
        let grid = Grid::new(rise::segments(&self.contours));
        for (at, z) in &q.known {
            let Some(k) = self.at(&grid, *at) else {
                issues.push((*at, format!("no contour is near the height given of {} m", metres(*z))));
                continue;
            };
            let base = *from.get_or_insert(*z);
            let steps = (z - base) / interval;
            if (steps - steps.round()).abs() > 0.05 || steps.abs() > 1e6 {
                let (z, base, interval) = (metres(*z), metres(base), metres(interval));
                issues.push((*at, format!("{z} m is not a whole number of intervals of {interval} m from {base} m")));
            }
            heights[k] = Some(steps.clamp(-1e6, 1e6).round() as i64);
        }
        let mut r = self.rise(heights.clone(), q.major_every);
        // Each set of contours that face one another, turned and moved to its heights; without any, the largest alone.
        let mut sets: BTreeMap<usize, usize> = BTreeMap::new();
        r.set.iter().for_each(|s| *sets.entry(*s).or_default() += 1);
        let largest = sets.iter().max_by_key(|(_, n)| **n).map(|(s, _)| *s);
        let up = rise::upright(&self.contours, &r, &self.facing);
        let turned = (up < 0.0) != q.flip;
        let mut guessed = false;
        let mut place: BTreeMap<usize, (bool, i64)> = BTreeMap::new();
        for &set in sets.keys() {
            match placed(&r, set, &heights) {
                Some(p) if p.sure => {
                    place.insert(set, (p.down, p.by));
                }
                p if p.is_some() || (from.is_none() && Some(set) == largest) => {
                    guessed = true;
                    // The one contour known stays where it is, whichever way the ground runs from it.
                    let pin = r.set.iter().zip(&r.level).zip(&heights).find_map(|((s, l), h)| (*s == set).then_some((*l, (*h)?)));
                    let sign = if turned { -1 } else { 1 };
                    place.insert(set, (turned, pin.map_or(0, |(l, h)| h - sign * l)));
                }
                _ => {}
            }
        }
        let level: Vec<Option<i64>> =
            r.level.iter().zip(&r.set).map(|(l, s)| place.get(s).map(|(down, by)| if *down { by - l } else { by + l })).collect();
        let lowest = level.iter().flatten().min().copied().unwrap_or(0);
        let zs = |base: f64| -> Vec<Option<f64>> { level.iter().map(|l| l.map(|l| base + l as f64 * interval)).collect() };
        let base = from.unwrap_or(q.lowest.unwrap_or(0.0) - lowest as f64 * interval);
        let mut z = zs(base);
        // The main contours stand at whole multiples of their own interval.
        let mut shift = None;
        let both = self.major.iter().any(|m| *m) && self.major.iter().any(|m| !m);
        if both && q.major_every > 1 {
            let (by, wrong) = self.mains(&z, interval * f64::from(q.major_every));
            match by {
                Some(by) if from.is_none() && q.lowest.is_none() => z = zs(base + by),
                by => shift = by,
            }
            issues.extend(wrong);
        }
        for (k, h) in heights.iter().enumerate() {
            if let (Some(h), Some(l), Some(from)) = (h, level[k], from)
                && *h != l
            {
                let at = self.contours[k].points.get(self.contours[k].points.len() / 2).copied().unwrap_or_default();
                let (said, is) = (metres(from + *h as f64 * interval), metres(from + l as f64 * interval));
                issues.push((
                    at,
                    format!("a contour said to be at {said} m lies at {is} m by the others: one may be missing or joined wrongly"),
                ));
            }
        }
        r.torn.dedup_by(|a, b| a.dist(*b) < 1.0);
        issues.extend(
            r.torn
                .iter()
                .map(|at| (*at, "the contours here do not fit together: one is missing, or two were joined that are not one".to_string())),
        );
        issues.extend(self.loose.iter().map(|at| (*at, "a contour ends here inside the survey".to_string())));
        let contours = (self.contours.iter().zip(z).zip(&self.major))
            .map(|((c, z), major)| Contour { points: c.points.clone(), closed: c.closed, bridges: c.bridges.clone(), major: *major, z })
            .collect();
        let by = match () {
            () if fit.is_some() || (read > 0 && q.known.is_empty()) => By::Written,
            () if from.is_some() => By::Known,
            () => By::Lowest,
        };
        Ok(Heights { contours, issues, interval, written_interval, by, guessed, read, shift, elevated: self.elevated })
    }

    /// What the main contours are all off whole multiples of `step` by, if by as much, and the ones that are off otherwise.
    fn mains(&self, z: &[Option<f64>], step: f64) -> (Option<f64>, Vec<(P2, String)>) {
        let off = |z: f64| {
            let r = z.rem_euclid(step);
            if r > step - 0.5 || r < 0.5 { 0.0 } else { r }
        };
        let mains: Vec<(f64, P2)> = (self.contours.iter().zip(z).zip(&self.major))
            .filter(|(_, major)| **major)
            .filter_map(|((c, z), _)| Some((off((*z)?), c.points.first().copied()?)))
            .collect();
        let Some((r, _)) = mains.first().copied() else { return (None, Vec::new()) };
        if mains.iter().all(|(x, _)| (x - r).abs() <= 0.5) {
            return ((r > 0.0).then_some(if r > step / 2.0 { step - r } else { -r }), Vec::new());
        }
        let mut by: BTreeMap<i64, usize> = BTreeMap::new();
        mains.iter().for_each(|(r, _)| *by.entry(r.round() as i64).or_default() += 1);
        let most = by.into_iter().max_by_key(|(_, n)| *n).map_or(0, |(r, _)| r);
        let message =
            || format!("a main contour here is not a multiple of {} m from the others: one may be missing beside it", metres(step));
        (None, mains.iter().filter(|(r, _)| r.round() as i64 != most).map(|(_, at)| (*at, message())).collect())
    }
}

/// The contours of placed drawing `import`, each with its height.
pub fn heights(m: &Model, import: Id, q: &Query) -> Result<Heights, String> {
    trace(m, import, q)?.heights(q)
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

/// `p`'s fields of a [`Query`].
pub fn query(c: &str, p: &Value) -> Result<Query, String> {
    let between = |key: &str, lo: f64, hi: f64| match num(c, p, key)? {
        Some(n) if !(lo..=hi).contains(&n) => Err(bad(c, format!("`{key}` is from {lo} to {hi} mm, not {n}"))),
        n => Ok(n),
    };
    let interval = between("interval", 1.0, 1.0e6)?;
    let gap = between("gap", 0.0, 1.0e6)?;
    let lowest = between("lowest", -MAX_COORD, MAX_COORD)?;
    let zero = between("zero", -MAX_COORD, MAX_COORD)?.unwrap_or(0.0);
    let major_every = match num(c, p, "major_every")? {
        None => MAJOR_EVERY,
        Some(n) if n.fract() == 0.0 && (1.0..=100.0).contains(&n) => n as u32,
        Some(n) => return Err(bad(c, format!("`major_every` is a whole number from 1 to 100, not {n}"))),
    };
    let known = match p.get("known") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(a)) if a.len() <= MAX_KNOWN => a
            .iter()
            .enumerate()
            .map(|(i, k)| {
                only(c, k, &["at", "z"])?;
                let at = k.get("at").and_then(point).ok_or_else(|| bad(c, format!("`known` {}: `at` is [x, y]", i + 1)))?;
                let z = num(c, k, "z")?.filter(|z| z.abs() <= MAX_COORD);
                Ok((at, z.ok_or_else(|| bad(c, format!("`known` {}: `z`, the height of the contour there, mm, is required", i + 1)))?))
            })
            .collect::<Result<_, String>>()?,
        _ => return Err(bad(c, format!("`known` is [{{at: [x, y], z}}, …], up to {MAX_KNOWN}"))),
    };
    let written = p.get("written").is_none_or(Value::is_null) || flag(c, p, "written")?;
    let flip = flag(c, p, "flip")?;
    let (layers, major_layers) = (layers(c, p, "layers")?, layers(c, p, "major_layers")?);
    Ok(Query { layers, major_layers, major_every, interval, gap, zero, known, lowest, flip, written })
}

/// The fields `flat_contours` and `toposolid_import`'s `flat` share; `layers` is beside `flat` there.
const FIELDS: [&str; 9] = ["interval", "known", "lowest", "flip", "written", "major_layers", "major_every", "gap", "zero"];

/// `toposolid_import`'s `flat`, with the `layers` beside it: the drawing's contours as a terrain's lines, and what to say.
pub(crate) fn import(c: &str, m: &Model, import: Id, p: &Value) -> Result<(Vec<Line>, Value), String> {
    let mut flat = p.get("flat").cloned().unwrap_or_default();
    only(c, &flat, &FIELDS)?;
    if let (Some(o), Some(l)) = (flat.as_object_mut(), p.get("layers")) {
        o.insert("layers".into(), l.clone());
    }
    let q = query(c, &flat)?;
    let h = heights(m, import, &q).map_err(|e| bad(c, e))?;
    Ok((h.lines(q.zero), said(&h)))
}

/// Which of a drawing's `layers` hold its main contours and which the others, by the words offices name them with; both empty
/// where no name says.
pub fn guess<'a>(layers: impl Iterator<Item = &'a str>) -> (Vec<String>, Vec<String>) {
    const MAIN: [&str; 10] = ["major", "main", "index", "master", "primary", "thick", "haupt", "maestr", "mestr", "princip"];
    const OTHER: [&str; 16] = [
        "minor", "sub", "intermed", "second", "secund", "regular", "thin", "neben", "zwischen", "contour", "curva", "courbe", "isoh",
        "höhenl", "hoehenl", "nivel",
    ];
    // A layer of heights written in, of spot heights or of the sheet is no contour's.
    const NONE: [&str; 11] = ["text", "txt", "label", "anno", "elev-pt", "spot", "point", "frame", "border", "cota", "marco"];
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

/// `flat_contours {import, interval?, known?, lowest?, flip?, written?, layers?, major_layers?, major_every?, gap?}`: what heights
/// a drawing's flat contours have, nothing made.
pub fn flat_contours(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "flat_contours";
    only(c, p, &[&["import", "layers"][..], &FIELDS].concat())?;
    let key = id_opt(c, p, "import")?.ok_or_else(|| bad(c, "`import`, the placed drawing, is required"))?;
    let import = s.model.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
    let q = query(c, p)?;
    Ok(said(&heights(&s.model, import, &q).map_err(|e| bad(c, e))?))
}

/// What `h` tells: how many contours have a height and which, those with none, and what to look at.
fn said(h: &Heights) -> Value {
    let mut by: BTreeMap<i64, (usize, bool, Option<P2>)> = BTreeMap::new();
    for (c, z) in h.contours.iter().filter_map(|c| Some((c, c.z?))) {
        let e = by.entry((z * 100.0).round() as i64).or_default();
        (e.0, e.1, e.2) = (e.0 + 1, e.1 || c.major, e.2.or(c.points.get(c.points.len() / 2).copied()));
    }
    let unset: Vec<P2> = h.contours.iter().filter(|c| c.z.is_none()).filter_map(|c| c.points.first().copied()).collect();
    json!({
        "contours": h.contours.len(),
        "major": h.contours.iter().filter(|c| c.major).count(),
        "bridged": h.contours.iter().map(|c| c.bridges.len()).sum::<usize>(),
        "set": h.contours.len() - unset.len(),
        "unset": unset.len(),
        "unset_at": unset.iter().take(MAX_ISSUES).collect::<Vec<_>>(),
        "interval": hundredth(h.interval),
        "by": h.by.name(),
        "read": h.read,
        "guessed_up": h.guessed,
        "elevated": h.elevated,
        "heights": by.iter().map(|(z, (n, major, at))| json!({"z": *z as f64 / 100.0, "contours": n, "major": major, "at": at})).collect::<Vec<_>>(),
        "shift": h.shift.map(hundredth),
        "issue_count": h.issues.len(),
        "issues": h.issues.iter().take(MAX_ISSUES).map(|(at, message)| json!({"at": at, "message": message})).collect::<Vec<_>>(),
    })
}
