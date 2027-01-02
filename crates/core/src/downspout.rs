//! Downspouts: a pipe from a gutter's trough down to the ground, an element of its own, hosted on the roof whose gutter it
//! drains. It keeps a place in plan along the eave (`at`), the wall it stands against, and the level and offset of its foot;
//! the rest is worked out whenever it is drawn, from the gutter's profile, the fascia behind it and the wall's face, so it
//! follows them: out of the trough, back to the wall through two elbows, down the wall, and out at the foot.
//!
//! The elbows' angle and the gap to the wall are the tool's own. How far back from the gutter the pipe runs is worked out from
//! the wall, 0 with none, unless the downspout is given a distance of its own (`back`): to a porch's column, say. One whose
//! gutter is taken off goes with it ([`keep`]), and the command's reply says so.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::ids::{Guid, Id};
use crate::model::{Element, Model, Roof, TOL};
use crate::view3d::{P3, Sight};
use crate::walls;

/// The type a new project has.
pub const DEFAULT_TYPE: &str = "Round 3 in";
/// The clear space between a downspout and the wall behind it, mm.
pub const GAP: f64 = 25.0;
/// How far an elbow turns the pipe from plumb, degrees; less where it goes back too little for two such bends ([`turn`]).
pub const ELBOW: f64 = 60.0;
/// How near an eave's end the tool puts a downspout, mm.
const CORNER: f64 = 50.0;
/// How far behind its gutter a wall may stand for a downspout to go back to it, and the most its own `back` may be, mm.
const REACH: f64 = 3000.0;
/// The least and the most a downspout measures across, mm.
pub const SIZES: (f64, f64) = (10.0, 1000.0);
/// How many flat sides a round downspout is drawn with.
const SIDES: usize = 24;
/// How many pieces an elbow's bend is drawn in.
const BEND: usize = 4;

/// A downspout type: round, `width` mm across, or rectangular, `width` along the wall by `depth` out from it; and its material.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownspoutType {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
    pub width: f64,
    pub depth: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

impl DownspoutType {
    /// The names it holds of library entries.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        let DownspoutType { round: _, width: _, depth: _, material } = self;
        crate::names::material(material, crate::names::Slot::MATERIAL, f);
    }
}

/// A downspout of type `type_name` on `roof`'s gutter, at the place along its eave nearest `at`; against `wall`, or straight
/// down without one; its foot `offset` mm above `level`. Its pipe runs `back` mm behind the gutter's outlet, centre to centre,
/// where given, whatever the wall; else as far as the wall has it, 0 with none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Downspout {
    #[serde(rename = "type")]
    pub type_name: String,
    pub roof: Guid,
    pub at: P2,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<Guid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<f64>,
    pub level: Guid,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
    /// Its values of the project's parameters, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, serde_json::Value>,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// The type a new project has, its material `copper` where the library has it.
pub(crate) fn default_type(m: &Model) -> DownspoutType {
    let copper = m.language.word("Copper");
    let material = if m.materials.contains_key(copper) { copper.to_string() } else { String::new() };
    DownspoutType { round: true, width: 76.2, depth: 76.2, material }
}

/// Where a gutter lets its water out at a place along an eave.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Outlet {
    /// The eave's number, and its line's ends, the roof on its left.
    pub edge: usize,
    pub ends: [P2; 2],
    /// The place on that line.
    pub at: P2,
    /// How far out from the line the trough's lowest place is, how high it is, and how low the gutter, and the fascia and
    /// the roof's edge behind it, reach.
    pub out: f64,
    pub z: f64,
    pub bottom: f64,
}

impl Outlet {
    fn along(&self) -> P2 {
        (self.ends[1] - self.ends[0]).unit()
    }
    /// The way out from the roof.
    fn outward(&self) -> P2 {
        let d = self.along();
        P2(d.1, -d.0)
    }
}

/// A downspout worked out: its centre line in the upright plane square to the eave, each point as how far out from the eave's
/// line it is and how high.
#[derive(Clone, Debug)]
pub struct Shape {
    at: P2,
    along: P2,
    outward: P2,
    line: Vec<P2>,
    width: f64,
    depth: f64,
    round: bool,
    /// How far back from the gutter's outlet its pipe runs, centre to centre, mm.
    pub back: f64,
    /// Why it isn't as it should be: it can't reach back as far as it should in the height it has, or it runs into its wall.
    pub note: Option<&'static str>,
}

impl Shape {
    fn lift(&self, q: P2) -> P3 {
        let p = self.at + self.outward * q.0;
        [p.0, p.1, q.1]
    }
    /// Its centre line, from the gutter down.
    pub fn centre(&self) -> Vec<P3> {
        self.line.iter().map(|q| self.lift(*q)).collect()
    }
    /// The middle of its mouth: where a drain would take it on.
    pub fn foot(&self) -> P3 {
        self.line.last().map_or([0.0; 3], |q| self.lift(*q))
    }
    /// How long it is along its centre line, mm.
    pub fn length(&self) -> f64 {
        self.line.windows(2).map(|w| w[0].dist(w[1])).sum()
    }
    /// Whether it is a round pipe.
    pub fn round(&self) -> bool {
        self.round
    }
    /// How low and how high it reaches, mm.
    pub fn span(&self) -> (f64, f64) {
        self.line.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)))
    }
    /// Its section's corners: along the wall, and out from it.
    fn section(&self) -> Vec<P2> {
        let (w, d) = (self.width / 2.0, self.depth / 2.0);
        if !self.round {
            return vec![P2(-w, -d), P2(w, -d), P2(w, d), P2(-w, d)];
        }
        let step = std::f64::consts::TAU / SIDES as f64;
        (0..SIDES).map(|k| (step * k as f64).sin_cos()).map(|(s, c)| P2(w * c, w * s)).collect()
    }
    /// The area of its section, mm².
    pub fn area(&self) -> f64 {
        if self.round { std::f64::consts::PI * self.width * self.width / 4.0 } else { self.width * self.depth }
    }
    /// It as a closed solid, its section carried down its line and mitred at each turn.
    pub fn tris(&self) -> Vec<[P3; 3]> {
        let section = self.section();
        let ways: Vec<P2> = self.line.windows(2).map(|w| (w[1] - w[0]).unit()).collect();
        let square = |v: P2| P2(-v.1, v.0);
        let rings: Vec<Vec<P3>> = self
            .line
            .iter()
            .enumerate()
            .filter_map(|(i, q)| {
                let before = i.checked_sub(1).and_then(|k| ways.get(k)).or(ways.first())?;
                let after = ways.get(i).or(ways.last())?;
                let (a, b) = (square(*before), square(*after));
                let across = (a + b) * (1.0 / (1.0 + a.dot(b)).max(0.1));
                let ring = section.iter().map(|c| {
                    let [x, y, z] = self.lift(*q + across * c.1);
                    [x + self.along.0 * c.0, y + self.along.1 * c.0, z]
                });
                Some(ring.collect())
            })
            .collect();
        let mut out = Vec::new();
        for pair in rings.windows(2) {
            let [a, b] = pair else { continue };
            for k in 0..section.len() {
                let next = (k + 1) % section.len();
                if let (Some(p), Some(q), Some(r), Some(s)) = (a.get(k), a.get(next), b.get(next), b.get(k)) {
                    out.extend([[*p, *q, *r], [*p, *r, *s]]);
                }
            }
        }
        for (ring, top) in [(rings.first(), true), (rings.last(), false)] {
            let Some((first, rest)) = ring.and_then(|r| r.split_first()) else { continue };
            for w in rest.windows(2) {
                if let [a, b] = w {
                    out.push(if top { [*first, *b, *a] } else { [*first, *a, *b] });
                }
            }
        }
        // Facing out, whichever way its section went round.
        if volume(&out) < 0.0 {
            out.iter_mut().for_each(|t| t.swap(1, 2));
        }
        out
    }
    /// What it covers in plan: its pipe against the wall, and all of it from the gutter to the foot.
    pub fn plan(&self) -> Vec<P2> {
        let (lo, hi) = self.line.iter().fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.0), hi.max(q.0)));
        let (w, d) = (self.width / 2.0, self.depth / 2.0);
        let mut ring = Vec::new();
        if self.round && hi - lo <= TOL {
            return self.section().iter().map(|c| self.at + self.along * c.0 + self.outward * (lo + c.1)).collect();
        }
        for (s, u) in [(-w, lo - d), (w, lo - d), (w, hi + d), (-w, hi + d)] {
            ring.push(self.at + self.along * s + self.outward * u);
        }
        crate::model::ccw(&ring)
    }
}

/// The volume triangles close in, below 0 where they face in.
pub(crate) fn volume(tris: &[[P3; 3]]) -> f64 {
    let Some(o) = tris.first().map(|t| t[0]) else { return 0.0 };
    let from = |p: P3| [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
    tris.iter()
        .map(|t| {
            let [a, b, c] = t.map(from);
            a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum::<f64>()
        / 6.0
}

/// How far out from the eave's line wall `w`'s outer face stands behind outlet `o`, if it is a straight wall along the eave
/// that runs behind it, out to its mitred corners.
fn face_behind(m: &Model, id: Id, o: &Outlet) -> Option<f64> {
    face_beside(m, id, o, 0.0).and_then(|(face, aside)| (aside.dist(P2(0.0, 0.0)) <= TOL).then_some(face))
}

/// As [`face_behind`], of a wall that may end short of `o`: with it, how far to move along the eave to stand before the wall,
/// `clear` of its end. (0, 0) where the wall runs behind `o` already.
fn face_beside(m: &Model, id: Id, o: &Outlet, clear: f64) -> Option<(f64, P2)> {
    let Some(Element::Wall(w)) = m.elements.get(id) else { return None };
    if w.arc != 0.0 || w.panel_of.is_some() {
        return None;
    }
    let axis = walls::Axis::of(w);
    let (d, n) = ((w.end - w.start).unit(), o.outward());
    if d.dot(n).abs() > 0.01 {
        return None;
    }
    let along = |p: P2| (p - w.start).dot(d);
    let s = along(o.at);
    let (from, to) = walls::outline(m, id).into_iter().map(along).fold((f64::MAX, f64::MIN), |(a, b), t| (a.min(t), b.max(t)));
    let aside = if s < from - TOL || s > to + TOL {
        let clear = clear.min((to - from) / 2.0);
        d * (s.clamp(from + clear, to - clear) - s)
    } else {
        P2(0.0, 0.0)
    };
    let (a, b) = walls::faces(m, w);
    let face = [a, b].map(|off| (axis.at(s, off) - o.at).dot(n)).into_iter().fold(f64::MIN, f64::max);
    (face <= o.out && face >= o.out - REACH).then_some((face, aside))
}

/// The walls near behind `o` that stand between it and height `foot`.
fn walls_between(m: &Model, o: &Outlet, foot: f64) -> Vec<Id> {
    let far = o.at + o.outward() * (o.out - REACH);
    let near = o.at + o.outward() * o.out;
    let span = [far.0.min(near.0), far.1.min(near.1), far.0.max(near.0), far.1.max(near.1)];
    let mut found: Vec<Id> = m.lookup().walls_near(span, REACH).into_iter().collect();
    found.retain(|id| {
        let Some(Element::Wall(w)) = m.elements.get(*id) else { return false };
        let (lo, hi) = walls::heights(m, w);
        hi > foot + TOL && lo < o.bottom - TOL
    });
    found
}

/// Where along the eave a downspout `width` wide asked for at `o`, past the end of every wall, stands before the nearest: no
/// farther aside than that wall is behind the gutter, which is a corner's overhang. None where a wall is behind it already,
/// or none is so near.
fn onto_wall(m: &Model, o: &Outlet, foot: f64, width: f64) -> Option<P2> {
    let mut best: Option<(f64, P2)> = None;
    for id in walls_between(m, o, foot) {
        let Some((face, aside)) = face_beside(m, id, o, width / 2.0) else { continue };
        let far = aside.dist(P2(0.0, 0.0));
        if far <= TOL {
            return None;
        }
        if far <= o.out - face + width && best.is_none_or(|(f, _)| far < f) {
            best = Some((far, o.at + aside));
        }
    }
    best.map(|(_, at)| at)
}

/// The wall a downspout from `o` down to height `foot` goes back to: of those behind it that stand between the two, the one
/// whose face is farthest out, so the pipe clears them all.
fn wall_behind(m: &Model, o: &Outlet, foot: f64) -> Option<Id> {
    let mut best: Option<(f64, Id)> = None;
    for id in walls_between(m, o, foot) {
        if let Some(face) = face_behind(m, id, o)
            && best.is_none_or(|(f, _)| face > f + TOL)
        {
            best = Some((face, id));
        }
    }
    best.map(|(_, id)| id)
}

/// The level nearest height 0 of those under `z`: the ground's, where a downspout's foot goes when none is given.
pub(crate) fn ground(m: &Model, z: f64) -> Option<Id> {
    let under = m.levels().into_iter().filter(|(_, l)| l.elevation < z - TOL);
    under.min_by(|(_, a), (_, b)| a.elevation.abs().total_cmp(&b.elevation.abs())).map(|(id, _)| id)
}

/// How far, in radians, the two elbows turn a pipe `depth` deep that goes back `off`: [`ELBOW`], or as much less as lets both
/// bends keep a radius of `depth` where it goes back less than that takes. Tighter, their insides would fold.
fn turn(off: f64, depth: f64) -> f64 {
    (1.0 - off / (2.0 * depth)).clamp(-1.0, 1.0).acos().min(ELBOW.to_radians())
}

/// The centre line `points` with each corner bent round a radius of `r`, or as much of one as its two legs have room for: half
/// of a leg with a bend at each end, all of the first and the last. No two points it gives are within [`TOL`] of each other,
/// but for its ends: between two such, the pipe's way would be chance.
fn bent(points: &[P2], r: f64) -> Vec<P2> {
    let mut out: Vec<P2> = points.first().copied().into_iter().collect();
    for (i, w) in points.windows(3).enumerate() {
        let [a, b, c] = w else { continue };
        let (d, e) = ((*b - *a).unit(), (*c - *b).unit());
        let turn = d.cross(e).atan2(d.dot(e));
        let half = (turn.abs() / 2.0).tan();
        let share = |whole: bool| if whole { 1.0 } else { 0.5 };
        let room = (a.dist(*b) * share(i == 0)).min(b.dist(*c) * share(i + 3 == points.len()));
        let back = (r * half).min(room);
        if half < 1e-6 || back <= TOL {
            out.push(*b);
            continue;
        }
        let (r, start) = (back / half, *b - d * back);
        let to_centre = P2(-d.1, d.0) * (r * turn.signum());
        for k in 0..=BEND {
            let (s, c) = (turn * k as f64 / BEND as f64).sin_cos();
            let v = to_centre * -1.0;
            let p = start + to_centre + P2(v.0 * c - v.1 * s, v.0 * s + v.1 * c);
            if out.last().is_none_or(|q| q.dist(p) > TOL) {
                out.push(p);
            }
        }
    }
    out.extend(points.last().copied());
    out
}

/// Downspout type `name`: in a project from before downspouts, which has none yet, the one its first brings.
fn type_of(m: &Model, name: &str) -> Option<DownspoutType> {
    let first = || (m.types.downspout.is_empty() && name == DEFAULT_TYPE).then(|| default_type(m));
    m.types.downspout.get(name).cloned().or_else(first)
}

/// Downspout `d` worked out as the model is now; why it can't be, if it can't.
pub fn shape(m: &Model, d: &Downspout) -> Result<Shape, &'static str> {
    let t = type_of(m, &d.type_name).ok_or("it has no type")?;
    let Some(Element::Roof(r)) = m.elements.id(d.roof).and_then(|id| m.elements.get(id)) else { return Err("its roof is gone") };
    let o = crate::gutter::outlet(m, r, d.at, None).ok_or("its roof has no gutter there")?;
    let (width, depth) = (t.width, if t.round { t.width } else { t.depth });
    let (sin, cos) = ELBOW.to_radians().sin_cos();
    let floor = m.elevation(d.level) + d.offset;
    // Out at the foot: the lowest place of its mouth at the foot's height.
    let kick = depth * 1.5;
    let mouth = floor + sin * depth / 2.0;
    let shoe = mouth + kick * cos;
    // Out of the gutter, clear of it and of the fascia and the roof's edge behind it.
    let neck = o.bottom - depth;
    if neck < shoe + depth {
        return Err("its foot is too near the gutter for a pipe between them");
    }
    let face = d.wall.and_then(|g| m.elements.id(g)).and_then(|w| face_behind(m, w, &o));
    // Its own distance as given; the wall's only where there is something to go back for: else it already hangs by the wall.
    let by = match d.back {
        Some(back) => (back > TOL).then_some(o.out - back),
        None => face.map(|face| face + GAP + depth / 2.0).filter(|by| o.out - by > GAP),
    };
    let mut line = vec![P2(o.out, o.z)];
    let (mut down, mut note) = (o.out, None);
    if let Some(by) = by {
        let fall = (o.out - by) / turn(o.out - by, depth).tan();
        if neck - fall >= shoe + depth {
            line.extend([P2(o.out, neck), P2(by, neck - fall)]);
            down = by;
        } else {
            note = Some(match d.back {
                Some(_) => "it hasn't the height to go that far back from the gutter, so it runs straight down",
                None => "it hasn't the height to go back to its wall, so it runs straight down",
            });
        }
    }
    if note.is_none() && face.is_some_and(|face| down - depth / 2.0 < face - TOL) {
        note = Some("it runs into its wall, which leaves it no room behind the gutter there");
    }
    line.extend([P2(down, shoe), P2(down + kick * sin, mouth)]);
    let line = bent(&line, depth);
    Ok(Shape { at: o.at, along: o.along(), outward: o.outward(), line, width, depth, round: t.round, back: o.out - down, note })
}

/// A new downspout on roof `id` nearest `at`: against the wall behind it unless `wall` names another or none, its foot on
/// `level`, or the ground's, its pipe `back` from the gutter where given; why it can't be, if it can't.
pub(crate) fn place(
    m: &Model,
    id: Id,
    at: P2,
    type_name: String,
    wall: Option<Option<Guid>>,
    back: Option<f64>,
    (level, offset): (Option<Guid>, f64),
) -> Result<Downspout, String> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Err(format!("{id} isn't a roof")) };
    let mut o = crate::gutter::outlet(m, r, at, None)
        .ok_or_else(|| format!("roof {id} has no gutter for a downspout to drain; add one with `gutter` first"))?;
    let level = match level {
        Some(l) => l,
        None => ground(m, o.bottom).map(|l| m.guid(l)).ok_or("there's no level under the gutter for its foot; give `level`")?,
    };
    let foot = m.elevation(level) + offset;
    // In a corner's overhang, past the wall's end: onto the wall, where it can be fixed to something.
    if wall.is_none()
        && let Some(at) = onto_wall(m, &o, foot, type_of(m, &type_name).map_or(0.0, |t| t.width))
        && let Some(on) = crate::gutter::outlet(m, r, at, Some(o.edge)).filter(|on| on.at.dist(at) <= TOL)
    {
        o = on;
    }
    // Two in one place: a second click where the first was.
    let width = |name: &str| type_of(m, name).map_or(0.0, |t| t.width);
    for other in m.rare("downspout") {
        if let Some(Element::Downspout(d)) = m.elements.get(other)
            && d.roof == m.guid(id)
            && d.at.dist(o.at) < (width(&d.type_name) + width(&type_name)) / 2.0
        {
            return Err(format!("downspout {other} is already there; put this one farther along the gutter"));
        }
    }
    let wall = wall.unwrap_or_else(|| wall_behind(m, &o, foot).map(|w| m.guid(w)));
    let d = Downspout { type_name, roof: m.guid(id), at: o.at, wall, back, level, offset, mark: String::new(), params: BTreeMap::new() };
    shape(m, &d).map(|_| d).map_err(str::to_string)
}

/// Why downspout `d` can't be, if it can't.
pub(crate) fn check(m: &Model, d: &Downspout, who: &str) -> Result<(), String> {
    if !m.types.downspout.contains_key(&d.type_name) {
        let names: Vec<&str> = m.types.downspout.keys().map(String::as_str).collect();
        return Err(format!("{who}: there's no downspout type `{}` (there are: {})", d.type_name, names.join(", ")));
    }
    if !matches!(m.elements.id(d.roof).and_then(|id| m.elements.get(id)), Some(Element::Roof(_))) {
        return Err(format!("{who}: its `roof` isn't a roof"));
    }
    if d.wall.is_some_and(|w| m.wall(w).is_none()) {
        return Err(format!("{who}: its `wall` isn't a wall; give null for none"));
    }
    if m.level(d.level).is_none() {
        return Err(format!("{who}: its `level` isn't a level"));
    }
    crate::model::point(&format!("{who} at"), d.at)?;
    crate::model::coord(&format!("{who} offset"), d.offset)?;
    if d.back.is_some_and(|b| !(0.0..=REACH).contains(&b)) {
        let most = m.units.length_with_unit(REACH);
        let mm = if m.units.imperial() { format!(" ({REACH} mm)") } else { String::new() };
        return Err(format!("{who}: its distance back from the gutter (`back`) is 0 to {most}{mm}; clear it (null) to have it worked out"));
    }
    if d.mark.len() > crate::model::MAX_TEXT {
        return Err(format!("{who}: `mark` is up to {} bytes", crate::model::MAX_TEXT));
    }
    Ok(())
}

/// Why the project's downspout types can't be, if they can't.
pub(crate) fn check_types(m: &Model) -> Result<(), String> {
    for (name, t) in &m.types.downspout {
        for (what, v) in [("width", t.width), ("depth", t.depth)] {
            if !v.is_finite() || !(SIZES.0..=SIZES.1).contains(&v) {
                return Err(format!("downspout type `{name}`: its {what} is {} to {} mm, not {v}", SIZES.0, SIZES.1));
            }
        }
        if !t.material.is_empty() && !m.materials.contains_key(&t.material) {
            return Err(format!("downspout type `{name}`: material `{}` isn't in the library; add it with `material`", t.material));
        }
    }
    Ok(())
}

/// Where the downspout of `was` at `old` is on the roof as it is `now`: as far from the corner of its footprint's edge it was
/// nearer to, brought onto the gutter there. From the corner, not from the end of the gutter's run, which comes and goes with
/// how far the eave's slope reaches. `edges` are those the edge is now. None where its gutter, or its eave, is gone.
fn carried(m: &Model, was: &Roof, now: &Roof, old: &Outlet, edges: &[usize]) -> Option<P2> {
    let (p, q) = crate::fascia::rake::edge_run(was, old.edge)?;
    let (from_a, from_b) = (p.dist(old.at), q.dist(old.at));
    // A round eave drawn in more edges than before has two for one: the one the pipe is nearer on.
    let places = edges.iter().filter_map(|edge| {
        let (a, b) = crate::fascia::rake::edge_run(now, *edge)?;
        let (d, len) = ((b - a).unit(), a.dist(b));
        let at = if from_a <= from_b { a + d * from_a.min(len) } else { b - d * from_b.min(len) };
        crate::gutter::outlet(m, now, at, Some(*edge)).map(|o| o.at)
    });
    places.min_by(|a, b| a.dist(old.at).total_cmp(&b.dist(old.at)))
}

/// After a command: each downspout keeps to its gutter and its wall as the command left them. One whose gutter is gone goes;
/// one whose wall is gone, or no longer behind it, goes back to the one that is, or runs straight down. What happened to any
/// that the reply should tell of, as `{id, note}`.
pub(crate) fn keep(
    s: &mut crate::engine::Session,
    before: &Model,
    redrawn: bool,
    followed: &crate::pick_walls::Roofs,
) -> Vec<serde_json::Value> {
    let m = &s.model;
    let changed = match m.changed_since(before) {
        crate::ids::Changed::Ids(ids) => Some(ids),
        crate::ids::Changed::All => None,
    };
    let touched = |g: Guid| match &changed {
        Some(ids) => m.elements.id(g).is_none_or(|id| ids.contains(&id)),
        None => true,
    };
    let mut changes: Vec<(Id, Option<Downspout>)> = Vec::new();
    let mut notes = Vec::new();
    for id in m.rare("downspout") {
        let Some(Element::Downspout(d)) = m.elements.get(id) else { continue };
        if !touched(m.guid(id)) && !touched(d.roof) && !d.wall.is_some_and(touched) {
            continue;
        }
        let Some(roof) = m.elements.id(d.roof) else { continue };
        let Some(Element::Roof(now)) = m.elements.get(roof) else { continue };
        let was = match before.elements.get(id) {
            Some(Element::Downspout(was)) if was.at == d.at && was.roof == d.roof => Some(was),
            _ => None,
        };
        // Left where it was: it travels with its eave. Moved, or made, by the command: it goes to the gutter nearest.
        let old = was.and_then(|_| match before.elements.id(d.roof).and_then(|r| before.elements.get(r)) {
            Some(Element::Roof(r)) => crate::gutter::outlet(before, r, d.at, None).map(|o| (r, o)),
            _ => None,
        });
        let at = match old {
            Some((r, o)) => carried(m, r, now, &o, &crate::pick_walls::edges_now(followed, roof, (r, now), o.edge, redrawn)),
            None => crate::gutter::outlet(m, now, d.at, None).map(|o| o.at),
        };
        let Some(at) = at else {
            // Pinned: it stays, and is drawn again when its gutter is back.
            if m.is_pinned(id) {
                notes.push(serde_json::json!({"id": id, "note": "its gutter is gone; it is pinned, so it stays, not drawn"}));
                continue;
            }
            notes.push(serde_json::json!({"id": id, "note": "deleted: its gutter is gone"}));
            changes.push((id, None));
            continue;
        };
        let mut next = Downspout { at, ..d.clone() };
        if let (Some(g), Some(o)) = (d.wall, crate::gutter::outlet(m, now, at, None))
            && m.elements.id(g).and_then(|w| face_behind(m, w, &o)).is_none()
        {
            next.wall = wall_behind(m, &o, m.elevation(d.level) + d.offset).map(|w| m.guid(w));
            if next.wall.is_none() && next.back.is_none() {
                notes.push(serde_json::json!({"id": id, "note": "runs straight down: its wall is no longer behind it"}));
            }
        }
        // What was so before the command, of a downspout it left as it was, was said then.
        let why = |m: &Model, d: &Downspout| shape(m, d).map_or_else(Some, |s| s.note);
        let said = was.filter(|was| *was == d).and_then(|was| why(before, was));
        match why(m, &next) {
            Some(why) if said != Some(why) => notes.push(serde_json::json!({"id": id, "note": why})),
            _ => {}
        }
        if next != *d {
            changes.push((id, Some(next)));
        }
    }
    let gone: Vec<Id> = changes.iter().filter(|(_, d)| d.is_none()).map(|(id, _)| *id).collect();
    if !changes.is_empty() {
        let model = s.model_mut();
        for (id, next) in changes {
            if let (Some(next), Some(Element::Downspout(d))) = (next, model.elements.get_mut(id)) {
                *d = next;
            }
        }
    }
    if !gone.is_empty()
        && let Err(e) = crate::commands::delete_ids(s, &gone)
    {
        notes.push(serde_json::json!({"note": e}));
    }
    notes
}

/// The place on a gutter nearest pixel `at` of a view as `sight` sees it, within `within` pixels, of the roofs `shown`: the
/// roof's id and the place on its eave, to the millimetre, as `downspout` takes them. What the Downspout tool picks; of two as
/// near, the nearer the camera.
pub fn pick(m: &Model, sight: impl Into<Sight>, at: (f64, f64), within: f64, shown: &dyn Fn(Id) -> bool) -> Option<(Id, P2)> {
    let sight = sight.into();
    let mut best: Option<(f64, f64, Id, P2)> = None;
    for id in m.rare("roof") {
        let Some(Element::Roof(r)) = m.elements.get(id) else { continue };
        if r.gutters.is_empty() || !shown(id) {
            continue;
        }
        // The first gutter along each eave, with where its profile lets the water out.
        let mut edges = std::collections::BTreeMap::new();
        for (g, mouth) in r.gutters.iter().filter_map(|g| Some((g, crate::gutter::mouth(m, g)?))) {
            for k in &g.edges {
                edges.entry(*k).or_insert((g, mouth));
            }
        }
        let along = crate::fascia::edge_runs(m, r);
        // Each eave's stretches either side of a dormer cut's notch: no gutter hangs across one.
        let stretches = edges.into_iter().flat_map(|(k, on)| {
            let run = along.get(k).copied().flatten().filter(|_| crate::fascia::not_an_eave(m, r, k).is_none());
            let past = run.map(|(a, b)| crate::dormer_cut::past_notches(r, a, b)).unwrap_or_default();
            past.into_iter().map(move |ends| (k, on, ends))
        });
        for (k, (g, mouth), (a, b)) in stretches {
            if !sight.faces(crate::fascia::outward((a, b))) {
                continue;
            }
            let o = crate::gutter::outlet_on(m, r, g, k, (a, b), mouth, a);
            let lift = |q: P2| {
                let q = q + o.outward() * o.out;
                [q.0, q.1, o.z]
            };
            let Some([p, q]) = sight.line([lift(a), lift(b)]) else { continue };
            let t = crate::geom::param_on_segment(P2(at.0, at.1), P2(p.0, p.1), P2(q.0, q.1)).clamp(0.0, 1.0);
            let on = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
            let gap = P2(at.0, at.1).dist(P2(on.0, on.1));
            let near = p.2 + (q.2 - p.2) * t;
            if gap > within || best.is_some_and(|(g, n, ..)| gap > g + 0.5 || (gap >= g - 0.5 && near <= n)) {
                continue;
            }
            // Nearness runs straight across the picture of a line, so this is the place under that pixel.
            let [x, y, _] = sight.point_at(on, near);
            // Clear of its ends, where two eaves are as near and the pipe would hang from the mitre.
            let clear = CORNER.min(a.dist(b) / 2.0);
            let along = (P2(x, y) - a).dot(o.along()).round().clamp(clear, a.dist(b) - clear);
            best = Some((gap, near, id, a + o.along() * along));
        }
    }
    best.map(|(.., id, at)| (id, at))
}

/// What a click of the Downspout tool there would make: its centre line from the gutter down; why it can't be, if it can't.
pub fn preview(m: &Model, id: Id, at: P2, type_name: &str) -> Result<Vec<P3>, String> {
    let d = place(m, id, at, type_name.to_string(), None, None, (None, 0.0))?;
    shape(m, &d).map(|s| s.centre()).map_err(str::to_string)
}
