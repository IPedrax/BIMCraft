//! Symbols drawn on an upright plane of their family ([`super::Symbol::host`]): what its elevations and sections draw besides its
//! forms (a window's opening lines, a door's panels, a cabinet's drawers), as its plan draws the symbols on Ref. Level. They are
//! notation: 3D, IFC and quantities never have them. A view draws those whose plane it looks at ([`FacingLine::faces`]),
//! where nothing in front of their own element hides them ([`toward_eye`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use super::{Family, Frame, Mark, Symbol, Val, Visibility, nested, visibility};
use crate::view3d::{P3, add, cross, dot, mul, sub};

/// A triangle of a solid.
type Tri3 = [P3; 3];

/// Every line's runs, each with how far it goes toward the eye.
type LiftedLines = Arc<Vec<Vec<Lifted>>>;

/// The cosine of how far off its plane's normal a view may look and still draw a symbol: 85 degrees. A line on a face is seen as
/// the face is, foreshortened (a bay's side lights keep their opening lines), until it closes up edge on.
const FACING: f64 = 0.087_155_742_747_658_17;

/// How far in front of its element's solids a symbol is drawn, mm, so the face it lies on doesn't hide it.
const CLEAR: f64 = 1.0;

/// How many ways of looking a shape's lifts are kept for ([`FacingLines::lifts`]).
const MAX_LIFTS: usize = 64;

/// Which side of its upright plane a symbol is seen from: a window's opening lines from both, a cabinet's door panels from
/// their front alone, so its back shows none. The front is where the plane faces ([`Frame::z`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeenFrom {
    #[default]
    Both,
    Front,
    Back,
}

/// The elevation of a family that shows the front of a plane whose normal is `normal`, the one looking at it most squarely:
/// its back shows in the one opposite. None for a level plane.
pub fn front_in(normal: P3) -> Option<super::views::Side> {
    use super::views::{Side, Which};
    let toward = |s: Side| dot(normal, Which::Elevation(s).back());
    Side::ALL.into_iter().max_by(|a, b| toward(*a).total_cmp(&toward(*b))).filter(|s| toward(*s) > 1e-9)
}

impl SeenFrom {
    pub const ALL: [SeenFrom; 3] = [SeenFrom::Both, SeenFrom::Front, SeenFrom::Back];

    pub(super) fn is_both(&self) -> bool {
        *self == SeenFrom::Both
    }
}

/// A straight piece of a symbol on an upright plane, or a chord of its arc or its curve.
#[derive(Clone, Debug, PartialEq)]
pub struct FacingLine {
    pub ends: [P3; 2],
    /// Its plane's normal, out of its front.
    pub normal: P3,
    pub seen_from: SeenFrom,
    /// Its Visibility Settings, a symbol's default where it has none, and those of the nested instances it comes through.
    pub visibility: Visibility,
    /// The subcategory key it is drawn in; none, its family's category.
    pub subcategory: Option<&'static str>,
    pub color: Option<[u8; 3]>,
    /// The project's line style it is drawn in; none, its category's line.
    pub style: Option<Arc<str>>,
}

impl FacingLine {
    /// The same line with its points taken through `point` and its normal through `way`.
    pub(crate) fn placed(&self, point: impl Fn(P3) -> P3, way: impl Fn(P3) -> P3) -> FacingLine {
        FacingLine { ends: self.ends.map(point), normal: way(self.normal), ..self.clone() }
    }

    /// The run of it between two places along it, 0 at its start and 1 at its end.
    pub(crate) fn run(&self, run: [f64; 2]) -> FacingLine {
        FacingLine { ends: part(self.ends, run), ..self.clone() }
    }

    /// Whether a view whose eye lies along `back` (a unit vector) from what it looks at draws it.
    pub fn faces(&self, back: P3) -> bool {
        let toward = dot(self.normal, back);
        match self.seen_from {
            SeenFrom::Both => toward.abs() >= FACING,
            SeenFrom::Front => toward >= FACING,
            SeenFrom::Back => toward <= -FACING,
        }
    }
}

/// The part of `ends` between two places along it, 0 at its start and 1 at its end.
pub(crate) fn part([a, b]: [P3; 2], run: [f64; 2]) -> [P3; 2] {
    run.map(|s| add(a, mul(sub(b, a), s)))
}

/// A family's symbols on upright planes for its values, in its own axes, and its solids, which they are drawn in front of.
#[derive(Debug, Default)]
pub struct FacingLines {
    pub lines: Vec<FacingLine>,
    solids: Vec<Tri3>,
    /// Each line's runs and how far they go toward the eye, for the ways views have looked at it, each way to a millionth.
    lifts: Mutex<HashMap<[i64; 3], LiftedLines>>,
}

impl FacingLines {
    /// What it takes of memory, about.
    pub(crate) fn bytes(&self) -> usize {
        208 + size_of::<FacingLine>() * self.lines.len() + size_of::<Tri3>() * self.solids.len()
    }

    /// Each line in runs, each as far toward the eye, along `back`, as stands clear of the solids over it ([`toward_eye`]),
    /// and none for one that way doesn't draw: worked out once for a way of looking, however many of the shape a view draws and however often.
    pub(crate) fn lifts(&self, back: P3) -> LiftedLines {
        let way = back.map(|x| (x * 1e6).round() as i64);
        if let Ok(kept) = self.lifts.lock()
            && let Some(lifts) = kept.get(&way)
        {
            return Arc::clone(lifts);
        }
        let lift = |l: &FacingLine| if l.faces(back) { toward_eye(l.ends, back, &self.solids) } else { Vec::new() };
        let made = Arc::new(self.lines.iter().map(lift).collect::<Vec<_>>());
        if let Ok(mut kept) = self.lifts.lock() {
            if kept.len() >= MAX_LIFTS {
                kept.clear();
            }
            kept.insert(way, Arc::clone(&made));
        }
        made
    }
}

/// A run of a line and how far toward the eye it is drawn at each of its ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lifted {
    /// Where it starts and ends along the line, 0 at the line's start and 1 at its end.
    pub(crate) run: [f64; 2],
    pub(crate) by: [f64; 2],
}

/// The line in runs, each with how far toward the eye, along `back`, it goes to stand clear in front of `solids`: past the
/// farthest of them over that run as the view sees it, and no farther. So what stands in a notch of its element beside it still
/// hides it, and so does the wall's reveal on an angled bay, whatever the sill does under the line's other end. The view being
/// parallel, it is drawn where it was.
fn toward_eye([a, b]: [P3; 2], back: P3, solids: &[Tri3]) -> Vec<Lifted> {
    // The strip the line sweeps going toward the eye: `a + s (b - a) + t back`, s from 0 to 1 and t from 0.
    let along = sub(b, a);
    let across = cross(along, back);
    let wide = dot(across, across);
    if wide < 1e-12 {
        return vec![Lifted { run: [0.0, 1.0], by: [CLEAR, CLEAR] }];
    }
    // Where a point of the strip's plane is on it.
    let on = |p: P3| {
        let d = sub(p, a);
        (dot(cross(d, back), across) / wide, dot(cross(along, d), across) / wide)
    };
    let near = 1e-6 * wide.sqrt();
    // The stretches of the solids' faces over the line, each from its lower s to its higher.
    let mut over: Vec<[(f64, f64); 2]> = Vec::new();
    for tri in solids {
        let off = tri.map(|p| dot(sub(p, a), across));
        if off.iter().all(|d| *d > near) || off.iter().all(|d| *d < -near) {
            continue;
        }
        // The triangle's edges cut by the strip's plane: points of a stretch of it, taken two by two.
        let mut met: [(f64, f64); 6] = [(0.0, 0.0); 6];
        let mut n = 0;
        for i in 0..3 {
            let j = (i + 1) % 3;
            let mut meet = |p: P3| {
                if let Some(m) = met.get_mut(n) {
                    *m = on(p);
                    n += 1;
                }
            };
            if off[i].abs() <= near {
                meet(tri[i]);
            }
            if (off[i] > near && off[j] < -near) || (off[i] < -near && off[j] > near) {
                meet(add(tri[i], mul(sub(tri[j], tri[i]), off[i] / (off[i] - off[j]))));
            }
        }
        let met = &met[..n];
        for (i, p) in met.iter().enumerate() {
            for q in &met[i + 1..] {
                let (p, q) = if p.0 <= q.0 { (*p, *q) } else { (*q, *p) };
                // One seen end on is over a point of the line alone, and the faces beside it reach as far there.
                if q.0 - p.0 > SAME && q.0 > 0.0 && p.0 < 1.0 && (p.1 > 0.0 || q.1 > 0.0) {
                    over.push([p, q]);
                }
            }
        }
    }
    lifted(&over)
}

/// Line patterns laid along lines as a view draws them, one line going on where the last ended (an arc's chords, a panel's
/// sides): what makes a symbol's dashes.
#[derive(Default)]
pub(crate) struct Dashes {
    /// Where the last line ended, and how far into the pattern.
    last: Option<(P3, f64)>,
}

/// How many dashes one line is drawn in at most: past it, solid.
const MAX_DASHES: f64 = 4096.0;

impl Dashes {
    /// The parts of `ends` drawn, each from 0 at its start to 1 at its end, for `pattern`'s on and off lengths, model mm as a
    /// view whose eye lies along `back` sees them; none, all of it.
    pub(crate) fn along(&mut self, [a, b]: [P3; 2], back: P3, pattern: Option<&[f64]>) -> Vec<[f64; 2]> {
        let way = sub(b, a);
        let across = cross(way, back);
        let long = dot(across, across).sqrt();
        let repeat: f64 = pattern.unwrap_or_default().iter().sum();
        let near = |p: P3| dot(sub(p, a), sub(p, a)) < 1e-6;
        let start = self.last.take().filter(|(p, _)| near(*p)).map_or(0.0, |(_, into)| into);
        let Some(pattern) = pattern.filter(|p| repeat > 0.0 && long > 1e-9 && long / repeat * (p.len() as f64) < MAX_DASHES) else {
            return vec![[0.0, 1.0]];
        };
        let end = start + long;
        self.last = Some((b, end % repeat));
        // From the start of the repeat it begins in, each length in turn, on and off.
        let (mut out, mut from) = (Vec::new(), 0.0);
        for (i, l) in pattern.iter().cycle().enumerate() {
            let to = from + l;
            if i % 2 == 0 && to > start {
                out.push([(f64::max(from, start) - start) / long, (to.min(end) - start) / long]);
            }
            from = to;
            if from >= end {
                break;
            }
        }
        out
    }
}

/// Two places along a line nearer than this, as parts of it, are one.
const SAME: f64 = 1e-7;

/// How many runs a line is cut into at most: past it, the cuts are even ones, each run going as far as the most of all that is over any of it.
const MAX_RUNS: usize = 128;

/// The runs of a line under `over`, the stretches of faces over it: cut where one starts or ends, and joined again where the
/// next goes on as the last did, to within half of [`CLEAR`].
fn lifted(over: &[[(f64, f64); 2]]) -> Vec<Lifted> {
    let mut cuts: Vec<f64> = over.iter().flatten().map(|p| p.0).filter(|s| *s > SAME && *s < 1.0 - SAME).chain([0.0, 1.0]).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|next, last| *next - *last < SAME);
    let even = cuts.len() > MAX_RUNS + 1;
    if even {
        cuts = (0..=MAX_RUNS).map(|i| i as f64 / MAX_RUNS as f64).collect();
    }
    let mut runs: Vec<Lifted> = Vec::new();
    for w in cuts.windows(2) {
        let [from, to] = [w[0], w[1]];
        // At each end the farthest of those over the run: straight between them, it is past every one all along.
        let mut by = [0.0_f64; 2];
        for [p, q] in over.iter().filter(|[p, q]| p.0 < to - SAME && q.0 > from + SAME) {
            let at = |s: f64| p.1 + (q.1 - p.1) * (s.clamp(p.0, q.0) - p.0) / (q.0 - p.0);
            by = [by[0].max(at(from)), by[1].max(at(to))];
        }
        // An even cut may fall inside a stretch, which then ends inside a run: only the most over any of it is past them all.
        let by = if even { [by[0].max(by[1]); 2] } else { by }.map(|t| t + CLEAR);
        if let Some(last) = runs.last_mut() {
            let part = (from - last.run[0]) / (to - last.run[0]);
            let straight = last.by[0] + (by[1] - last.by[0]) * part;
            if [last.by[1], by[0]].iter().all(|t| (t - straight).abs() < CLEAR / 2.0) {
                (last.run[1], last.by[1]) = (to, by[1]);
                continue;
            }
        }
        runs.push(Lifted { run: [from, to], by });
    }
    runs
}

/// Whether what is drawn on `frame` is a plan's: it lies level.
fn level(frame: &Frame) -> bool {
    frame.z[2].abs() > 1.0 - 1e-9
}

impl Symbol {
    /// Whether it is drawn on a plane of its own rather than Ref. Level, the plan's.
    pub fn hosted(&self) -> bool {
        self.host != super::PlaneRef::default()
    }
}

impl Family {
    /// Whether views may find any symbol on an upright plane in it, or in a family it nests: cheap, before any is worked out.
    pub fn draws_in_elevation(&self) -> bool {
        self.symbols.iter().any(Symbol::hosted) || self.nested.iter().any(|n| n.family.draws_in_elevation())
    }

    /// Whether its plan draws any symbol of its own.
    pub fn draws_in_plan(&self) -> bool {
        self.symbols.iter().filter(|s| s.flip.is_none()).any(|s| !s.hosted() || self.frame(&s.host).is_ok_and(|f| level(&f)))
    }

    /// `mark`, drawn on symbol `sym`'s host, in the family's x and y as its plan has it; none where that plane isn't level.
    pub(super) fn in_plan(&self, sym: &Symbol, mark: Mark) -> Result<Option<Mark>, String> {
        if !sym.hosted() {
            return Ok(Some(mark));
        }
        let on = self.frame(&sym.host)?;
        Ok(level(&on).then(|| {
            mark.map(|p| {
                let q = on.point(p, 0.0);
                crate::geom::P2(q[0], q[1])
            })
        }))
    }

    /// Symbol `i` on its upright plane, sized by `values`, as lines in the family's axes: none for a plan's, or where its
    /// Visible leaves it out. The family is given flexed.
    fn symbol_facing<'a>(
        &'a self,
        i: usize,
        values: &BTreeMap<String, Val>,
        read: &mut HashMap<&'a str, Result<super::Node, String>>,
    ) -> Result<Vec<FacingLine>, String> {
        let Some(sym) = self.symbols.get(i).filter(|s| s.hosted()) else { return Ok(Vec::new()) };
        let on = self.frame(&sym.host)?;
        if level(&on) {
            return Ok(Vec::new());
        }
        let Some((Mark::Line { pts, .. }, subcategory, color)) = self.symbol_drawn(i, values, None, read)? else { return Ok(Vec::new()) };
        let visibility = sym.visibility.unwrap_or(visibility::SYMBOL_DEFAULT);
        let style: Option<Arc<str>> = sym.style.as_deref().map(Arc::from);
        let line = |w: &[crate::geom::P2]| {
            let [a, b] = w else { return None };
            let ends = [on.point(*a, 0.0), on.point(*b, 0.0)];
            Some(FacingLine { ends, normal: on.z, seen_from: sym.seen_from, visibility, subcategory, color, style: style.clone() })
        };
        Ok(pts.windows(2).filter_map(line).collect())
    }

    /// Its symbols on upright planes, its own and those of the families it nests, sized by `values`, in its own axes: where its
    /// constraints put the planes they are drawn on.
    pub fn facing_lines(&self, values: &BTreeMap<String, Val>) -> Result<Vec<FacingLine>, String> {
        self.facing_metered(values, &mut nested::Meter::default())
    }

    pub(super) fn facing_metered(&self, values: &BTreeMap<String, Val>, meter: &mut nested::Meter) -> Result<Vec<FacingLine>, String> {
        if !self.draws_in_elevation() {
            return Ok(Vec::new());
        }
        let flexed = self.flexed(values).map_err(|e| e.to_string())?;
        let (mut read, mut out) = (HashMap::new(), Vec::new());
        for i in 0..flexed.symbols.len() {
            out.extend(flexed.symbol_facing(i, values, &mut read)?);
        }
        out.extend(flexed.nested_facing(values, meter)?);
        Ok(out)
    }

    /// Its own symbols on upright planes, each line with the place of its symbol in the list, but for those of `without`: what a
    /// front end outlines, picks and snaps to them by in an elevation. None of a family that doesn't stand for `values`.
    pub fn own_facing_lines(&self, values: &BTreeMap<String, Val>, without: &dyn Fn(usize) -> bool) -> Vec<(usize, FacingLine)> {
        if !self.symbols.iter().any(Symbol::hosted) {
            return Vec::new();
        }
        let Ok(flexed) = self.flexed(values) else { return Vec::new() };
        let mut read = HashMap::new();
        let mut out = Vec::new();
        for i in (0..flexed.symbols.len()).filter(|i| !without(*i)) {
            out.extend(flexed.symbol_facing(i, values, &mut read).unwrap_or_default().into_iter().map(|l| (i, l)));
        }
        out
    }

    /// Its symbols on upright planes for `values`, with `pieces`, its solids for them.
    pub(crate) fn facing(&self, values: &BTreeMap<String, Val>, pieces: &[super::Piece]) -> FacingLines {
        let lines = self.facing_lines(values).unwrap_or_default();
        let solids = if lines.is_empty() { Vec::new() } else { pieces.iter().flat_map(|p| p.tris.iter().copied()).collect() };
        FacingLines { lines, solids, lifts: Mutex::default() }
    }

    /// Whether symbol `sym` may be drawn on what it names: a line, an arc or a curve, on a plane or a reference line's plane the family
    /// has, in a family of the model rather than of paper.
    pub(super) fn check_symbol_host(&self, sym: &Symbol) -> Result<(), String> {
        if !sym.hosted() {
            return if sym.seen_from.is_both() {
                Ok(())
            } else {
                Err("`seen_from` is for a line, an arc or a curve on an upright `host`: give it one, or leave `seen_from` out".into())
            };
        }
        if self.is_paper() || self.is_profile() || self.is_truss() {
            return Err("this family is drawn flat, in its plan alone: leave its `host` out".into());
        }
        if sym.text.is_some() || sym.dot.is_some() || sym.fill.is_some() {
            return Err(
                "a `line`, an `arc` or a `curve` may be drawn on a `host`; a text, a dot and a fill are the plan's: leave its `host` out"
                    .into(),
            );
        }
        let on = self.frame(&sym.host).map_err(|e| format!("what it is drawn on, {e}"))?;
        if level(&on) && !sym.seen_from.is_both() {
            return Err("its `host` lies level, so the plan draws it and it has no sides: leave `seen_from` out".into());
        }
        Ok(())
    }
}

/// The part of `ends` a section's view may show, `depth` giving how near the eye a point lies and `near` and `far` its clips:
/// moved toward the eye along `back`, `by` at each end, but never past the near clip, which would cut it away. None where all of it lies
/// outside the clips where it really stands.
pub(crate) fn clipped_toward(
    ends: [P3; 2],
    (back, by): (P3, [f64; 2]),
    depth: impl Fn(P3) -> f64,
    (near, far): (f64, Option<f64>),
) -> Option<[P3; 2]> {
    let [a, b] = ends;
    let (da, db) = (depth(a), depth(b));
    if !(da.is_finite() && db.is_finite()) {
        return None;
    }
    // The run of it between the clips, 0 at its start and 1 at its end.
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    let low = far.map_or(f64::NEG_INFINITY, |f| near - f);
    for (d0, d1) in [(da - low, db - low), (near - da, near - db)] {
        if d0 < 0.0 && d1 < 0.0 {
            return None;
        }
        if d0 < 0.0 {
            from = from.max(d0 / (d0 - d1));
        } else if d1 < 0.0 {
            to = to.min(d0 / (d0 - d1));
        }
    }
    if from > to {
        return None;
    }
    let along = |t: f64| add(a, mul(sub(b, a), t));
    let forward = |t: f64| {
        let p = along(t);
        add(p, mul(back, (by[0] + (by[1] - by[0]) * t).min((near - depth(p) - 1e-3).max(0.0))))
    };
    Some([forward(from), forward(to)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// More faces over a line than it is cut into runs for, each rising to its end: no run passes under one anywhere.
    #[test]
    fn a_line_under_more_faces_than_its_runs_clears_every_one() {
        let n = MAX_RUNS * 2 + 7;
        let over: Vec<[(f64, f64); 2]> = (0..n)
            .map(|i| {
                let at = |k: f64| (i as f64 + k) / n as f64;
                [(at(0.0), 0.0), (at(0.9), 10.0 + (i % 5) as f64)]
            })
            .collect();
        let runs = lifted(&over);
        assert!(runs.len() <= MAX_RUNS);
        for [p, q] in &over {
            for k in 1..20 {
                let part = f64::from(k) / 20.0;
                let (s, height) = (p.0 + (q.0 - p.0) * part, p.1 + (q.1 - p.1) * part);
                let run = runs.iter().find(|r| r.run[0] <= s && s <= r.run[1]).unwrap();
                let by = run.by[0] + (run.by[1] - run.by[0]) * (s - run.run[0]) / (run.run[1] - run.run[0]);
                assert!(by >= height, "{by} at {s} under {height}");
            }
        }
    }
}
