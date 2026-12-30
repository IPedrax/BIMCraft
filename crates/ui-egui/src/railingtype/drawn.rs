//! What Edit Railing draws of the type being made: the railing on a level floor, up a stair with a landing, and cut across.
//! Each is the type's real pieces (`railings::build` and, on the stair, `railings::sample`), flattened to shapes in
//! millimetres once and kept: they are made again only when the type being made, or the project, is another. A frame that
//! changes nothing paints the kept shapes, and a click picks among them.

use std::sync::{Arc, Weak};

use bimcraft_core::geom::{P2, hull, triangulate};
use bimcraft_core::model::{Model, PartShape, PostKind, RailingType};
use bimcraft_core::railings::sample::Sample;
use bimcraft_core::railings::{self, Part, Piece, Which};

/// A point of a drawing, mm: how far along (or across), how high.
pub(super) type Q = [f64; 2];

/// One flat shape of a part.
#[derive(Clone, Debug)]
pub(super) enum Form {
    /// A convex outline, filled.
    Poly(Vec<Q>),
    /// A line as thick as the part is, mm.
    Line(Vec<Q>, f64),
    /// Triangles: a family's form, or a profile's outline.
    Tris(Vec<[Q; 3]>),
    /// A circle: its middle and its radius.
    Disc(Q, f64),
}

#[derive(Clone, Debug)]
pub(super) struct Shape {
    pub(super) which: Which,
    pub(super) form: Form,
}

/// One drawing: its shapes, what they stand on (a line along its top), and the box round them all.
#[derive(Clone, Debug, Default)]
pub(super) struct View {
    pub(super) shapes: Vec<Shape>,
    pub(super) ground: Vec<Q>,
    pub(super) min: Q,
    pub(super) max: Q,
}

/// The three drawings of one type.
#[derive(Clone, Debug)]
pub(super) struct Drawn {
    pub(super) level: View,
    pub(super) stair: View,
    pub(super) section: View,
    /// How high the railing is.
    pub(super) top: f64,
    /// The plain stretch of the section a break may leave out, from how high to how high: none where no stretch a third of the
    /// railing's height has nothing in it.
    pub(super) plain: Option<(f64, f64)>,
}

/// The drawings kept, with the stair they are tried on. A copy starts with none, and none tells two editors apart.
#[derive(Default)]
pub(super) struct Kept {
    model: Weak<Model>,
    sample: Option<Sample>,
    of: Option<RailingType>,
    drawn: Option<Arc<Drawn>>,
    /// How many times the drawings were made, for the tests.
    pub(super) made: usize,
}

impl Clone for Kept {
    fn clone(&self) -> Kept {
        Kept::default()
    }
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Kept")
    }
}

impl PartialEq for Kept {
    fn eq(&self, _: &Kept) -> bool {
        true
    }
}

impl Kept {
    /// The drawings of `draft` in project `m`: the ones kept, or made now.
    pub(super) fn of(&mut self, m: &Arc<Model>, draft: &RailingType) -> Arc<Drawn> {
        let same_model = self.model.upgrade().is_some_and(|was| Arc::ptr_eq(&was, m));
        if !same_model {
            self.model = Arc::downgrade(m);
            self.sample = Sample::new(m);
            self.drawn = None;
        }
        if let (Some(d), true) = (&self.drawn, self.of.as_ref() == Some(draft)) {
            return Arc::clone(d);
        }
        let d = Arc::new(make(m, draft, self.sample.as_mut()));
        self.made += 1;
        self.of = Some(draft.clone());
        self.drawn = Some(Arc::clone(&d));
        d
    }
}

/// How long the level drawing's railing is, mm: one bay of the posts' spacing, within reason.
fn bay(t: &RailingType) -> f64 {
    t.posts
        .iter()
        .filter(|p| p.kind == PostKind::Post && p.stands.is_empty() && p.spacing > 0.0)
        .map(|p| p.spacing)
        .reduce(f64::min)
        .unwrap_or(1200.0)
        .clamp(600.0, 1800.0)
}

/// How much floor shows past the stair's foot and head, and how thick a floor is drawn, mm.
const LEAD: f64 = 350.0;
const SLAB: f64 = 120.0;

fn make(m: &Model, draft: &RailingType, sample: Option<&mut Sample>) -> Drawn {
    let (t, sections) = railings::profiled(m, draft);
    let top = railings::height(&t).max(100.0);
    let along = bay(&t);
    let pieces = railings::build(
        m,
        &t,
        &sections,
        vec![(P2(0.0, 0.0), 0.0), (P2(along, 0.0), 0.0)],
        &railings::Ground::none(),
        false,
        railings::Hand::default(),
    )
    .0;
    let mut level = View { ground: vec![[0.0, 0.0], [along, 0.0]], ..View::default() };
    for part in pieces.iter().filter(|p| !p.gone) {
        flat(part, &|q| [q[0], q[2]], &mut level.shapes);
    }
    level.fit();
    let mut stair = View::default();
    if let Some(s) = sample {
        let (long, high) = s.size();
        stair.ground =
            std::iter::once([-LEAD, 0.0]).chain(s.steps.iter().map(|&(a, z)| [a, z])).chain(std::iter::once([long + LEAD, high])).collect();
        let parts = s.parts(draft);
        for part in parts.iter().filter(|p| !p.gone) {
            flat(
                part,
                &|q| {
                    let v = s.seen(q);
                    [v[0], v[2]]
                },
                &mut stair.shapes,
            );
        }
    }
    stair.fit();
    let (section, plain) = cut(&t, &sections, &pieces, top);
    Drawn { level, stair, section, top, plain }
}

/// A piece flattened: each of its points where `see` puts it.
fn flat(part: &Part, see: &dyn Fn([f64; 3]) -> Q, out: &mut Vec<Shape>) {
    let which = part.which;
    let prism = |ring: &[P2], bottom: &bimcraft_core::walls::Plane, top: &bimcraft_core::walls::Plane| {
        let seen = ring.iter().flat_map(|&q| [see([q.0, q.1, bottom.at(q)]), see([q.0, q.1, top.at(q)])]).map(|q| P2(q[0], q[1])).collect();
        Form::Poly(hull(seen).into_iter().map(|q| [q.0, q.1]).collect())
    };
    match &part.piece {
        Piece::Prism(ring, bottom, top) => out.push(Shape { which, form: prism(ring, bottom, top) }),
        Piece::Tube(g) => out.push(Shape { which, form: Form::Line(vec![see(g.a), see(g.b)], g.width.max(1.0)) }),
        Piece::Sweep { path, depth, .. } => {
            out.push(Shape { which, form: Form::Line(path.iter().map(|&q| see(q)).collect(), depth.max(1.0)) });
        }
        Piece::Upright(u) => {
            out.push(Shape { which, form: Form::Tris(u.mesh().0.into_iter().map(|t| t.map(see)).collect()) });
        }
        Piece::Mesh { wires, .. } => {
            out.extend(wires.iter().map(|(ring, bottom, top)| Shape { which, form: prism(ring, bottom, top) }));
        }
    }
}

/// The railing cut across, looking along it: each part once, where the type puts it (its left on the cut's left), and the
/// plain stretch between the things a height or a gap sets.
fn cut(t: &RailingType, sections: &[Option<railings::Section>], pieces: &[Part], top: f64) -> (View, Option<(f64, f64)>) {
    let mut v = View { ground: vec![[-260.0, 0.0], [260.0, 0.0]], ..View::default() };
    // What is at a height: the plain stretch has none of these in it.
    let mut marks: Vec<(f64, f64)> = vec![(-SLAB, 0.0), (top, top)];
    let rect =
        |x: f64, w: f64, z0: f64, z1: f64| Form::Poly(vec![[x - w / 2.0, z0], [x + w / 2.0, z0], [x + w / 2.0, z1], [x - w / 2.0, z1]]);
    let rail_named = |n: &Option<String>| n.as_ref().and_then(|n| t.rails.iter().find(|r| &r.name == n));
    if let Some(pn) = &t.panel {
        let up = rail_named(&pn.top).map_or(top, |r| r.height - railings::rail_depth(r)) - pn.top_gap;
        v.shapes.push(Shape { which: Which::Panel, form: rect(-pn.offset, pn.thickness.max(4.0), pn.bottom, up) });
        marks.extend([(pn.bottom, pn.bottom), (up, up)]);
    }
    for (i, q) in t.posts.iter().enumerate() {
        // The first of a family's, as it stands.
        let first = pieces.iter().find(|p| p.which == Which::Post(i) && matches!(p.piece, Piece::Upright(_))).map(|p| &p.at);
        if let Some(first) = first {
            for part in pieces.iter().filter(|p| p.at == *first) {
                if let Piece::Upright(u) = &part.piece {
                    let form = Form::Tris(u.mesh().0.into_iter().map(|t| t.map(|q| [-q[1], q[2]])).collect());
                    v.shapes.push(Shape { which: part.which, form });
                }
            }
            continue;
        }
        let bottom = match (q.kind, rail_named(&q.bottom)) {
            (PostKind::Baluster, Some(r)) => r.height + q.bottom_offset,
            _ => q.bottom_offset,
        };
        let up = rail_named(&q.top).map_or(top + q.top_offset, |r| r.height - railings::rail_depth(r) + q.top_offset);
        v.shapes.push(Shape { which: Which::Post(i), form: rect(-q.offset, q.width, bottom, up) });
        marks.extend([(bottom, bottom), (up, up)]);
    }
    // A rail's brackets, the nearest the railing's start: they are all alike.
    let nearest = pieces.iter().filter(|p| p.bracket && !p.gone).filter_map(along).fold(f64::MAX, f64::min);
    for part in pieces.iter().filter(|p| p.bracket && !p.gone && along(p).is_some_and(|a| (a - nearest).abs() < 1.0)) {
        let before = v.shapes.len();
        flat(part, &|q| [-q[1], q[2]], &mut v.shapes);
        for s in &v.shapes[before..] {
            let (lo, hi) = s.form.bounds();
            marks.push((lo[1], hi[1]));
        }
    }
    for (i, r) in t.rails.iter().enumerate() {
        let d = railings::rail_depth(r);
        let which = Which::Rail(i);
        marks.push((r.height - d, r.height));
        match sections.get(i).and_then(Option::as_ref) {
            Some(sec) => {
                let middle = r.offset + sec.across;
                let at = |a: f64, b: f64| [-(middle + a), r.height - d / 2.0 + b];
                for ring in &sec.rings {
                    let plan: Vec<P2> = ring.iter().map(|&(a, b)| P2(a, b)).collect();
                    let tris = triangulate(&plan)
                        .into_iter()
                        .filter_map(|ix| Some([plan.get(ix[0])?, plan.get(ix[1])?, plan.get(ix[2])?].map(|q| at(q.0, q.1))))
                        .collect();
                    v.shapes.push(Shape { which, form: Form::Tris(tris) });
                }
            }
            None if r.shape == PartShape::Circle => {
                v.shapes.push(Shape { which, form: Form::Disc([-r.offset, r.height - d / 2.0], r.width / 2.0) });
            }
            None => v.shapes.push(Shape { which, form: rect(-r.offset, r.width, r.height - d, r.height) }),
        }
    }
    v.fit();
    (v, plain(marks, top))
}

/// How far along the railing a piece is: its first point's.
fn along(p: &Part) -> Option<f64> {
    match &p.piece {
        Piece::Prism(ring, ..) => ring.first().map(|q| q.0),
        Piece::Tube(g) => Some(g.a[0]),
        Piece::Sweep { path, .. } => path.first().map(|q| q[0]),
        Piece::Upright(u) => u.mesh().0.first().map(|t| t[0][0]),
        Piece::Mesh { sheet, .. } => sheet.0.first().map(|q| q.0),
    }
}

/// What a break keeps of a plain stretch at each of its ends, mm.
const KEPT: f64 = 70.0;

/// The longest stretch none of `marks` (each from a height to a height) reaches into, less what a break keeps at its ends:
/// none where it is under a third of `top`.
fn plain(mut marks: Vec<(f64, f64)>, top: f64) -> Option<(f64, f64)> {
    marks.retain(|(a, b)| a.is_finite() && b.is_finite());
    marks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best: Option<(f64, f64)> = None;
    let mut reached = f64::MIN;
    for (lo, hi) in marks {
        if reached > f64::MIN && lo - reached > best.map_or(0.0, |(a, b)| b - a) {
            best = Some((reached, lo));
        }
        reached = reached.max(hi.max(lo));
    }
    let (lo, hi) = best?;
    (hi - lo >= top / 3.0 && hi - lo > 4.0 * KEPT).then_some((lo + KEPT, hi - KEPT))
}

impl Form {
    /// The box round it.
    pub(super) fn bounds(&self) -> (Q, Q) {
        let mut b = ([f64::MAX; 2], [f64::MIN; 2]);
        let mut take = |q: Q, r: f64| {
            b.0 = [b.0[0].min(q[0] - r), b.0[1].min(q[1] - r)];
            b.1 = [b.1[0].max(q[0] + r), b.1[1].max(q[1] + r)];
        };
        match self {
            Form::Poly(ps) => ps.iter().for_each(|&q| take(q, 0.0)),
            Form::Line(ps, w) => ps.iter().for_each(|&q| take(q, w / 2.0)),
            Form::Tris(ts) => ts.iter().flatten().for_each(|&q| take(q, 0.0)),
            Form::Disc(c, r) => take(*c, *r),
        }
        b
    }

    /// Whether `p` is on it, or within `reach` of it; and how big it is, so the smallest under a click is the one picked.
    fn holds(&self, p: Q, reach: f64) -> Option<f64> {
        let (lo, hi) = self.bounds();
        let boxed = p[0] >= lo[0] - reach && p[0] <= hi[0] + reach && p[1] >= lo[1] - reach && p[1] <= hi[1] + reach;
        if !boxed {
            return None;
        }
        let area = (hi[0] - lo[0]).max(1.0) * (hi[1] - lo[1]).max(1.0);
        match self {
            Form::Poly(ps) => (inside(ps, p) || near(ps, true, p) <= reach).then_some(area),
            Form::Line(ps, w) => {
                let long: f64 = ps.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
                (near(ps, false, p) <= w / 2.0 + reach).then_some(long.max(1.0) * w)
            }
            Form::Tris(_) => Some(area),
            Form::Disc(c, r) => ((p[0] - c[0]).hypot(p[1] - c[1]) <= r + reach).then_some(area),
        }
    }
}

/// Whether `p` is inside convex outline `ps`.
fn inside(ps: &[Q], p: Q) -> bool {
    if ps.len() < 3 {
        return false;
    }
    let mut sign = 0.0;
    for (i, a) in ps.iter().enumerate() {
        let b = ps[(i + 1) % ps.len()];
        let cross = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        if cross != 0.0 {
            if sign != 0.0 && cross.signum() != sign {
                return false;
            }
            sign = cross.signum();
        }
    }
    true
}

/// How far `p` is from line `ps`, closed or not.
fn near(ps: &[Q], closed: bool, p: Q) -> f64 {
    let n = ps.len();
    let count = if closed { n } else { n.saturating_sub(1) };
    let mut best = ps.first().map_or(f64::MAX, |a| (p[0] - a[0]).hypot(p[1] - a[1]));
    for i in 0..count {
        let (a, b) = (ps[i], ps[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx * dx + dy * dy;
        let k = if len > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min((p[0] - a[0] - k * dx).hypot(p[1] - a[1] - k * dy));
    }
    best
}

impl View {
    /// The box round its shapes and its ground.
    fn fit(&mut self) {
        let mut b = ([f64::MAX; 2], [f64::MIN; 2]);
        let all = self.shapes.iter().map(|s| s.form.bounds()).chain(self.ground.iter().map(|&q| (q, q)));
        for (lo, hi) in all {
            if lo[0] <= hi[0] && lo[1] <= hi[1] {
                b.0 = [b.0[0].min(lo[0]), b.0[1].min(lo[1])];
                b.1 = [b.1[0].max(hi[0]), b.1[1].max(hi[1])];
            }
        }
        if b.0[0] > b.1[0] {
            b = ([0.0; 2], [1.0; 2]);
        }
        // Panels under, then what stands, then the rails, so a rail is never hidden by a baluster.
        self.shapes.sort_by_key(|s| match s.which {
            Which::Panel => 0,
            Which::Post(_) => 1,
            Which::Rail(_) => 2,
        });
        (self.min, self.max) = b;
    }

    /// The part at `p`, or within `reach` of it: the smallest there.
    pub(super) fn pick(&self, p: Q, reach: f64) -> Option<Which> {
        self.shapes.iter().filter_map(|s| Some((s.form.holds(p, reach)?, s.which))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, w)| w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plain_stretch_is_the_longest_with_nothing_in_it_and_none_where_bars_fill_the_height() {
        // A top rail, a handrail under it, the floor: the stretch under the handrail.
        let got = plain(vec![(-120.0, 0.0), (1000.0, 1050.0), (850.0, 900.0), (1050.0, 1050.0)], 1050.0);
        assert_eq!(got, Some((KEPT, 850.0 - KEPT)));
        // Five bars a hand apart: nothing worth leaving out.
        let bars = (1..=5).map(|i| (f64::from(i) * 175.0, f64::from(i) * 175.0 + 12.0)).chain([(-120.0, 0.0), (1050.0, 1050.0)]);
        assert_eq!(plain(bars.collect(), 1050.0), None);
    }

    #[test]
    fn a_click_picks_the_smallest_shape_under_it() {
        let rect = |x0: f64, x1: f64, z0: f64, z1: f64| Form::Poly(vec![[x0, z0], [x1, z0], [x1, z1], [x0, z1]]);
        let mut v = View {
            shapes: vec![
                Shape { which: Which::Panel, form: rect(0.0, 1000.0, 100.0, 900.0) },
                Shape { which: Which::Post(0), form: rect(490.0, 510.0, 0.0, 1000.0) },
                Shape { which: Which::Rail(0), form: Form::Line(vec![[0.0, 1000.0], [1000.0, 1500.0]], 40.0) },
            ],
            ..View::default()
        };
        v.fit();
        assert_eq!(v.pick([500.0, 500.0], 5.0), Some(Which::Post(0)), "the baluster in front of the panel");
        assert_eq!(v.pick([200.0, 500.0], 5.0), Some(Which::Panel));
        assert_eq!(v.pick([500.0, 1250.0], 5.0), Some(Which::Rail(0)), "a sloping rail, on its line");
        assert_eq!(v.pick([900.0, 1100.0], 5.0), None, "inside the rail's box, off its line");
    }
}
