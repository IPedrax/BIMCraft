//! Where each layer of a wall ends at a join by what it is made of ([`crate::priority`]), as Archicad's walls do. A wall that ends
//! on another's side runs each layer on through the weaker layers of that wall, as far as the far side of its core, never into
//! the finish behind it. At a corner each wall's core ends within the other's, the stronger running on, and the finishes of both
//! go round it. Two alike walls keep their mitre.
//!
//! Only what the views draw of a wall by priority ([`crate::view3d::weave`]) ends so: its outline, its rooms, its quantities and
//! its dimensions keep the ends [`super::cap`] gives. What a layer runs on into, the other wall's weaker layers lose, by the rule
//! every overlap follows.

use super::{Arm, Axis, arms, boundaries, cap_heights, end_geometry};
use crate::geom::{self, P2};
use crate::ids::Guid;
use crate::model::{Element, Function, Id, Model, Wall};
use crate::view3d::{Solid, weave};

/// How near a corner of an outline is to a wall's end to be on it, mm.
const ON: f64 = 0.01;
/// The least two walls turn at a corner, or one from the other it ends on: the sine of the angle between them.
const LEAST_TURN: f64 = 0.2;

/// A layer of the wall another runs into, by how far the way across it lies.
#[derive(Clone, Copy, Debug)]
struct Band {
    lo: f64,
    hi: f64,
    strong: u16,
    function: Option<Function>,
}

/// Where the layers of a wall's end stand before any runs on.
#[derive(Clone, Debug)]
enum Seat {
    /// At the near face of the wall it ends on.
    Near,
    /// Square, at the point where a wall in line with it goes on.
    Square(P2),
    /// Round a corner: across the way of the other wall (`e`, as `d` is across this one's), the corner of the near faces, of the
    /// far sides of the cores, and of the far faces.
    Corner { across: P2, at: [P2; 3] },
}

#[derive(Clone, Debug)]
struct End {
    /// Its end as [`super::cap`] has it.
    cap: Vec<P2>,
    /// The way it runs on.
    on: P2,
    /// Across the other wall, the way it runs on through it.
    through: P2,
    seat: Seat,
    /// The other wall's layers, the nearest first; none where it runs on through nothing.
    bands: Vec<Band>,
    /// The far side of its core.
    core: f64,
}

/// A wall's ends in each band of height its joins are the same in ([`cap_heights`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct RunOn(Vec<(f64, f64, Vec<End>)>);

impl RunOn {
    /// Wall `id`'s ends among the walls `index` has.
    pub(crate) fn of(m: &Model, id: Id, index: Option<&super::Index>) -> RunOn {
        let Some(w) = m.wall(id).filter(|w| takes(m, id, w)) else { return RunOn::default() };
        let mut zs = vec![f64::NEG_INFINITY];
        zs.extend(cap_heights(m, id, index));
        zs.push(f64::INFINITY);
        let (lo, hi) = (m.base_z(w), m.top_z(w));
        let bands = zs.windows(2).filter_map(|z| {
            let &[a, b] = z else { return None };
            let mid = (a.max(lo) + b.min(hi)) / 2.0;
            let ends: Vec<End> = [false, true].into_iter().filter_map(|at_end| end(m, (id, w), at_end, index, mid)).collect();
            (!ends.is_empty()).then_some((a, b, ends))
        });
        RunOn(bands.collect())
    }

    /// Whether every layer ends where the wall does.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn at(&self, z: f64) -> &[End] {
        self.0.iter().find(|(a, b, _)| *a <= z && z < *b).map_or(&[], |(.., ends)| ends)
    }

    /// `ring`, of a layer `strong` as its material is, at height `z`, with its ends where they run on to; none where it stays.
    pub(crate) fn ring(&self, ring: &[P2], strong: u16, z: f64) -> Option<Vec<P2>> {
        let mut out: Option<Vec<P2>> = None;
        for end in self.at(z) {
            if let Some(r) = end.run(out.as_deref().unwrap_or(ring), strong) {
                out = Some(r);
            }
        }
        out.filter(|r| r.len() != ring.len() || r.iter().any(|p| !ring.iter().any(|q| q.dist(*p) < ON)))
    }

    /// `piece`, of one layer of wall `w`, with its ends where they run on to; none where it stays, or is no upright prism.
    pub(crate) fn piece(&self, m: &Model, w: &Wall, piece: &Solid, strong: u16) -> Option<Solid> {
        if self.is_empty() {
            return None;
        }
        let Solid::Prism { owner, color, tex, ring, bottom, top, curve: None, part, vis } = piece else { return None };
        let c = geom::centroid(ring);
        let made = self.ring(ring, strong, (bottom.at(c) + top.at(c)) / 2.0)?;
        // Under a roof, only as far as its slope goes on.
        let (under, over) = super::bounds(m, w);
        let level = |p: &super::Plane| p.g == P2(0.0, 0.0);
        let follows = |q: &P2| {
            (level(top) || (over.at(*q) - top.at(*q)).abs() < 1.0) && (level(bottom) || (under.at(*q) - bottom.at(*q)).abs() < 1.0)
        };
        made.iter().all(follows).then_some(Solid::Prism {
            owner: *owner,
            color: *color,
            tex: *tex,
            ring: made,
            bottom: *bottom,
            top: *top,
            curve: None,
            part: *part,
            vis: *vis,
        })
    }

    /// The farthest a layer may run on, mm.
    pub(crate) fn reach(&self) -> f64 {
        let far = |e: &End| {
            let near = e.cap.iter().map(|p| p.dot(e.through)).fold(f64::INFINITY, f64::min);
            let last = e.bands.last().map_or(near, |b| b.hi);
            (last - near).max(0.0) / e.on.dot(e.through).max(LEAST_TURN)
        };
        self.0.iter().flat_map(|(.., ends)| ends).map(far).fold(0.0, f64::max)
    }
}

/// Whether wall `w`'s layers may end by what they are made of: a straight, upright one that joins others and takes part.
fn takes(m: &Model, id: Id, w: &Wall) -> bool {
    w.join
        && w.arc == 0.0
        && w.slant == 0.0
        && w.profile.is_empty()
        && m.wall_framing(w).is_none()
        && weave::kind(m, id, &Element::Wall(w.clone())).is_some()
}

/// The way across a wall and what lies that way: its layers, the first met first.
fn bands(m: &Model, id: Id, w: &Wall, through: P2) -> Vec<Band> {
    let left = (w.end - w.start).unit().perp();
    let turned = left.dot(through) < 0.0;
    let from = w.start.dot(through);
    let at = |off: f64| from + if turned { -off } else { off };
    let layers = m.wall_layers_at(w, None);
    let Some(e) = m.elements.get(id) else { return Vec::new() };
    let mut out: Vec<Band> = boundaries(m, w)
        .windows(2)
        .enumerate()
        .filter_map(|(k, b)| {
            let (a, b) = (at(*b.first()?), at(*b.last()?));
            let layer = (!layers.is_empty()).then_some(k);
            let strong = weave::strength(m, id, e, layer, None)?;
            Some(Band { lo: a.min(b), hi: a.max(b), strong, function: layers.get(k).map(|l| l.function) })
        })
        .collect();
    out.sort_by(|a, b| a.lo.total_cmp(&b.lo).then(a.hi.total_cmp(&b.hi)));
    out
}

/// The far side of the core of a wall whose layers are `bands`: of its structure, or of all that is no finish.
fn far_side(bands: &[Band]) -> f64 {
    let last = |of: &dyn Fn(&Band) -> bool| bands.iter().rev().find(|b| of(b)).map(|b| b.hi);
    last(&|b| b.function == Some(Function::Structure))
        .or_else(|| last(&|b| b.function != Some(Function::Finish)))
        .or_else(|| last(&|_| true))
        .unwrap_or(f64::NEG_INFINITY)
}

/// Where the line of points `e` along `across` meets that of `d` along `through`.
fn meeting(across: P2, e: f64, through: P2, d: f64) -> Option<P2> {
    let det = across.0 * through.1 - across.1 * through.0;
    (det.abs() > 1e-6).then_some(P2((e * through.1 - d * across.1) / det, (d * across.0 - e * through.0) / det))
}

/// Whether no door or window of wall `id` stands between `from` and `to` along it.
fn clear(m: &Model, id: Id, (from, to): (f64, f64)) -> bool {
    let guid: Guid = m.guid(id);
    !m.lookup().referrers(&guid).any(|o| {
        let Some(e @ (Element::Door(o) | Element::Window(o))) = m.elements.get(o) else { return false };
        let (middle, _) = m.opening_middle(o);
        m.opening_type(e).is_none_or(|t| middle - t.width / 2.0 < to && from < middle + t.width / 2.0)
    })
}

/// How wall `w` ends at its start (or `at_end`, its end) at height `z`; none where it ends as it always does.
fn end(m: &Model, (id, w): (Id, &Wall), at_end: bool, index: Option<&super::Index>, z: f64) -> Option<End> {
    let stands = |o: &Wall| m.base_z(o) <= z && z < m.top_z(o);
    let (arms, through) = arms(m, id, at_end, index, &stands, true, None, None);
    let me = arms.iter().find(|a| a.id == id)?;
    let others: Vec<&Arm> = arms.iter().filter(|a| a.id != id).collect();
    if others.is_empty() || others.iter().any(|a| a.butts || !m.wall(a.id).is_some_and(|o| takes(m, a.id, o))) {
        return None;
    }
    // Join Geometry has its own say between the walls it joins.
    if arms.iter().enumerate().any(|(i, a)| arms.iter().skip(i + 1).any(|b| a.id != b.id && weave::joined_by_hand(m, a.id, b.id))) {
        return None;
    }
    let cap = end_geometry(m, id, at_end, index, &stands, None, None).outline;
    let on = me.way * -1.0;
    let seat = |o: P2| {
        let n = o.perp();
        if n.dot(on) < 0.0 { n * -1.0 } else { n }
    };
    if through {
        // The one wall there both ways.
        let mut both = others.iter().filter(|a| others.iter().any(|b| b.id == a.id && b.way.dot(a.way) < 0.0));
        let over = both.next()?;
        if both.any(|a| a.id != over.id) {
            return None;
        }
        return onto(m, over.id, (cap, on, seat(over.way)), 0.0);
    }
    if let [other] = others[..] {
        return corner(m, (me, w), other, cap, on, false);
    }
    // Three walls or four, two of them (or two and two) one wall in two parts.
    let node = if at_end { w.end } else { w.start };
    let partner = |a: &Arm| arms.iter().find(|b| in_line(m, a, b));
    let pairs = arms.iter().filter(|a| partner(a).is_some()).count();
    let loose = arms.len() - pairs;
    if (pairs, loose) == (0, 3) {
        return beside(m, (me, w), &arms, cap, on);
    }
    if !matches!((pairs, loose), (2, 1) | (4, 0)) {
        return None;
    }
    if partner(me).is_some() {
        return Some(End { cap, on, through: on, seat: Seat::Square(node), bands: Vec::new(), core: f64::NEG_INFINITY });
    }
    let over = arms.iter().find(|a| partner(a).is_some())?;
    let mut end = onto(m, over.id, (Vec::new(), on, seat(over.way)), 0.0)?;
    end.cap = cap;
    Some(end)
}

/// Whether the walls of `a` and `b` are one wall in two parts, meeting end to end: of one type, their layers in line.
fn in_line(m: &Model, a: &Arm, b: &Arm) -> bool {
    let (Some(v), Some(w)) = (m.wall(a.id), m.wall(b.id)) else { return false };
    let far = |w: &Wall| Axis::of(w).length();
    let n = a.way.perp();
    a.id != b.id
        && a.way.dot(b.way) < -1.0 + 1e-9
        && v.type_name == w.type_name
        && (if a.at_end { v.end } else { v.start }).dist(if b.at_end { w.end } else { w.start }) < 1e-6
        && far(v).min(far(w)) > 4.0 * a.thick
        && {
            let (x, y) = (bands(m, a.id, v, n), bands(m, b.id, w, n));
            x.len() == y.len()
                && x.iter().zip(&y).all(|(x, y)| (x.lo - y.lo).abs() < ON && (x.hi - y.hi).abs() < ON && x.strong == y.strong)
        }
}

/// The end of wall `w`, `me`, where three walls meet and two of one type make a corner: those two mitred as if the third weren't
/// there, which ends on the outer side of the one it comes square to.
fn beside(m: &Model, (me, w): (&Arm, &Wall), arms: &[Arm], cap: Vec<P2>, on: P2) -> Option<End> {
    let of = |a: &Arm| m.wall(a.id).map(|w| w.type_name.as_str());
    let turns = |a: &Arm, b: &Arm| a.way.perp().dot(b.way).abs() >= LEAST_TURN;
    let mut pairs = arms.iter().enumerate().flat_map(|(i, a)| arms.iter().skip(i + 1).map(move |b| (a, b)));
    let alike = |(a, b): &(&Arm, &Arm)| a.id != b.id && of(a) == of(b);
    let (a, b) = pairs.clone().find(alike).filter(|(a, b)| turns(a, b))?;
    let third = arms.iter().find(|x| x.id != a.id && x.id != b.id)?;
    if pairs.any(|p| alike(&p) && (p.0.id == third.id || p.1.id == third.id)) {
        return None;
    }
    // The one it comes to from outside the corner, the other going on the way it goes; of two, the squarer.
    let go = third.way * -1.0;
    let through = |over: &Arm| if over.way.perp().dot(go) < 0.0 { over.way.perp() * -1.0 } else { over.way.perp() };
    let outside = |(over, other): &(&Arm, &Arm)| through(over).dot(go) > 0.7 && other.way.dot(through(over)) > 0.7;
    let (over, other) =
        [(a, b), (b, a)].into_iter().filter(outside).max_by(|x, y| through(x.0).dot(go).total_cmp(&through(y.0).dot(go)))?;
    // The third's end lies on it, its own end drawn on round the corner by as much as the other is thick.
    let (o, t) = (m.wall(over.id)?, m.wall(third.id)?);
    let more = other.thick / over.way.perp().dot(other.way).abs() + ON;
    let sides = vec![third.cw, third.ccw];
    let bands = bands(m, over.id, o, through(over));
    let near = bands.first()?.lo;
    let at = |p: P2| p + go * ((near - p.dot(through(over))) / go.dot(through(over)));
    let mut end = onto(m, over.id, (sides.into_iter().map(at).collect(), go, through(over)), more)?;
    // The corner of the two is one with nothing in its way.
    let (oa, ob) = (m.wall(a.id)?, m.wall(b.id)?);
    corner(m, (a, oa), b, Vec::new(), a.way * -1.0, true)?;
    corner(m, (b, ob), a, Vec::new(), b.way * -1.0, true)?;
    if Axis::of(t).length() < 4.0 * (third.thick + over.thick) {
        return None;
    }
    if me.id == third.id {
        end.cap = cap;
        return Some(end);
    }
    let (_, mate) = if me.id == a.id { (a, b) } else { (b, a) };
    corner(m, (me, w), mate, cap, on, true)
}

/// The end of a wall on wall `over`'s side, which may go on `more` past its ends.
fn onto(m: &Model, over: Id, (cap, on, through): (Vec<P2>, P2, P2), more: f64) -> Option<End> {
    let o = m.wall(over)?;
    let turn = on.dot(through);
    if turn < LEAST_TURN {
        return None;
    }
    let bands = bands(m, over, o, through);
    let near = bands.first()?.lo;
    // It ends at that wall's face, not where a third one stops it.
    if cap.iter().any(|p| (p.dot(through) - near).abs() > ON) {
        return None;
    }
    let core = far_side(&bands);
    // An opening there would show what ran on into it.
    let axis = Axis::of(o);
    let along = cap.iter().flat_map(|p| [*p, *p + on * ((core - near) / turn)]).map(|p| axis.project(p).0);
    let (from, to) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s), b.max(s)));
    if from <= to && (from < -more || to > axis.length() + more || !clear(m, over, (from, to))) {
        return None;
    }
    Some(End { cap, on, through, seat: Seat::Near, bands, core })
}

/// The end of wall `w`, `me`, at a corner with `other`: both walls are asked the same, so both or neither end by it. `forced`, also
/// where the two are alike and where they aren't mitred now, a third in their way.
fn corner(m: &Model, (me, w): (&Arm, &Wall), other: &Arm, cap: Vec<P2>, on: P2, forced: bool) -> Option<End> {
    let o = m.wall(other.id)?;
    let their = other.way * -1.0;
    let turned = |n: P2, to: P2| if n.dot(to) < 0.0 { n * -1.0 } else { n };
    let (through, across) = (turned(other.way.perp(), on), turned(me.way.perp(), their));
    if on.dot(through) < LEAST_TURN || their.dot(across) < LEAST_TURN {
        return None;
    }
    let (theirs, mine) = (bands(m, other.id, o, through), bands(m, me.id, w, across));
    let alike = theirs.len() == mine.len()
        && theirs
            .iter()
            .zip(&mine)
            .all(|(a, b)| ((a.hi - a.lo) - (b.hi - b.lo)).abs() < ON && a.strong == b.strong && a.function == b.function);
    if alike && !forced {
        return None;
    }
    let (d, e) = ((theirs.first()?.lo, far_side(&theirs), theirs.last()?.hi), (mine.first()?.lo, far_side(&mine), mine.last()?.hi));
    let at = [meeting(across, e.0, through, d.0)?, meeting(across, e.1, through, d.1)?, meeting(across, e.2, through, d.2)?];
    // Mitred there now, from the corner of their near faces to that of their far ones.
    if !forced {
        let ends = [*cap.first()?, *cap.last()?];
        let is = |a: P2, b: P2| a.dist(at[0]) < ON && b.dist(at[2]) < ON;
        if !is(ends[0], ends[1]) && !is(ends[1], ends[0]) {
            return None;
        }
    }
    // Both long enough, with no opening where they cross; and under one plane, where a roof is over them.
    let square = [at[0], at[2], meeting(across, e.0, through, d.2)?, meeting(across, e.2, through, d.0)?];
    for (id, w, at_end) in [(me.id, w, me.at_end), (other.id, o, other.at_end)] {
        let axis = Axis::of(w);
        let len = axis.length();
        let back = |p: &P2| if at_end { len - axis.project(*p).0 } else { axis.project(*p).0 };
        let deep = square.iter().map(back).fold(0.0, f64::max) + 1.0;
        if deep > len / 2.0 || !clear(m, id, if at_end { (len - deep, f64::INFINITY) } else { (f64::NEG_INFINITY, deep) }) {
            return None;
        }
    }
    if [w, o].iter().any(|w| w.attach_top.is_some() || w.attach_base.is_some()) {
        let ((ub, ut), (vb, vt)) = (super::bounds(m, w), super::bounds(m, o));
        for (u, v) in [(&ub, &vb), (&ut, &vt)] {
            let z = square.map(|p| u.at(p));
            if square.iter().zip(z).any(|(p, z)| (v.at(*p) - z).abs() > 1.0) || (z[0] + z[1] - z[2] - z[3]).abs() > 1.0 {
                return None;
            }
        }
    }
    Some(End { cap, on, through, seat: Seat::Corner { across, at }, bands: theirs, core: d.1 })
}

impl End {
    /// `ring` with its end where a layer as `strong` as it is runs on to; none where it has no end here, or none of its own.
    fn run(&self, ring: &[P2], strong: u16) -> Option<Vec<P2>> {
        let n = ring.len();
        let on_cap = |p: &P2| self.cap.windows(2).any(|s| matches!(s, [a, b] if geom::dist_to_segment(*p, *a, *b) < ON));
        let on: Vec<bool> = ring.iter().map(on_cap).collect();
        let count = on.iter().filter(|x| **x).count();
        if count < 2 || count + 2 > n {
            return None;
        }
        // Its corners from the first on the cap on: those there, then the rest.
        let first = (0..n).find(|i| on[*i] && !on[(i + n - 1) % n])?;
        let turned: Vec<P2> = (0..n).filter_map(|k| ring.get((first + k) % n)).copied().collect();
        if (0..count).any(|k| !on[(first + k) % n]) {
            return None;
        }
        let (chain, rest) = turned.split_at(count);
        let (a, b) = (*chain.first()?, *chain.last()?);
        let turn = self.on.dot(self.through);
        let to = |p: P2, d: f64| p + self.on * ((d - p.dot(self.through)) / turn);
        let (p, q) = match &self.seat {
            Seat::Square(node) => {
                let to = |p: P2| p + self.on * (*node - p).dot(self.on);
                (to(a), to(b))
            }
            Seat::Near => {
                let near = self.bands.first()?.lo;
                (to(a, near), to(b, near))
            }
            Seat::Corner { across, at } => {
                let [inner, core, outer] = at.map(|p| (p.dot(*across), p.dot(self.through)));
                let (ea, eb) = (a.dot(*across), b.dot(*across));
                let ((e0, d0), (e1, d1)) = if (ea + eb) / 2.0 <= core.0 { (inner, core) } else { (core, outer) };
                if e1 - e0 < 1e-6 {
                    return None;
                }
                let at = |p: P2, e: f64| to(p, d0 + (d1 - d0) * ((e - e0) / (e1 - e0)).clamp(0.0, 1.0));
                (at(a, ea), at(b, eb))
            }
        };
        let (dp, dq) = (p.dot(self.through), q.dot(self.through));
        // On through every layer weaker than it, from the first it stands in.
        let mut far = f64::NEG_INFINITY;
        for band in self.bands.iter().filter(|b| b.hi > dp.min(dq) + ON) {
            if band.hi > self.core + ON || band.strong >= strong {
                break;
            }
            far = band.hi;
        }
        let mut made = vec![if dp < far { to(p, far) } else { p }];
        if (dp < far) != (dq < far) {
            made.push(p + (q - p) * ((far - dp) / (dq - dp)));
        }
        made.push(if dq < far { to(q, far) } else { q });
        // It must still be a piece of wall: its end past the rest of it.
        let back = rest.iter().map(|p| p.dot(self.on)).fold(f64::NEG_INFINITY, f64::max);
        if made.iter().any(|p| p.dot(self.on) < back + ON) {
            return None;
        }
        made.extend(rest);
        made.dedup_by(|a, b| a.dist(*b) < 1e-6);
        (made.len() >= 3 && geom::area(&made) * geom::area(ring) > 0.0).then_some(made)
    }
}
