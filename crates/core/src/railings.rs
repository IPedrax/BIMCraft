//! Railings' parts and hosts: the rails, posts, balusters and panels a railing type stacks along a railing's line
//! (`RailingType`'s `rails`, `posts` and `panel`, or the older kind's one rail and balusters), and the heights a railing
//! with several hosts (a stair and the floor it comes up to) follows along its line.

use crate::geom::{self, P2};
use crate::model::{
    AtPosts, BracketTo, Element, Fitting, Grows, Guid, MAX_BALUSTERS, MAX_POINTS, Model, PanelPart, PartAt, PartShape, PlaceOn, Placing,
    PostKind, PostPart, PostStand, RailEnd, RailPart, RailProfile, RailRole, Railing, RailingPartEdit, RailingPartKind, RailingPlace,
    RailingType, RunOn, Transition,
};
use crate::runs::Geom;
use crate::view3d::P3;
use crate::walls::Plane;

pub mod brackets;
pub mod cap;
pub mod edges;
mod ends;
pub mod hand;
pub mod junction;
mod mesh;
pub mod path;
pub mod posts;
pub mod sample;
pub(crate) mod seat;
pub mod sides;
pub mod starters;
pub mod uprights;

pub use path::sweep;
use path::{circle, rectangle};

/// The older kind's one rail, which its balusters go up to.
pub const TOP_RAIL: &str = "Top Rail";

/// The most points looked up along one railing.
const MAX_SAMPLES: usize = 4000;
/// How far a railing's line turns, in degrees, at a corner a post stands on: less, it is a curve drawn in pieces.
const CORNER: f64 = 30.0;

/// A railing type's rails, uprights and panel: its own, or the older kind's one 50 mm square rail `height` up and 20 mm
/// balusters `spacing` apart, up to it.
pub fn stack(t: &RailingType) -> (Vec<RailPart>, Vec<PostPart>, Option<PanelPart>) {
    if !t.rails.is_empty() || !t.posts.is_empty() || t.panel.is_some() {
        return (t.rails.clone(), t.posts.clone(), t.panel.clone());
    }
    let rail = RailPart { name: TOP_RAIL.into(), width: 50.0, depth: 50.0, height: t.height, ..RailPart::default() };
    let balusters = (t.spacing > 0.0).then(|| PostPart {
        name: "Baluster".into(),
        kind: PostKind::Baluster,
        width: 20.0,
        depth: 20.0,
        spacing: t.spacing,
        top: Some(TOP_RAIL.into()),
        ..PostPart::default()
    });
    (vec![rail], balusters.into_iter().collect(), None)
}

/// How high a railing of type `t` stands: the top of its highest rail, or its `height` without rails.
pub fn height(t: &RailingType) -> f64 {
    t.rails.iter().map(|r| r.height).reduce(f64::max).unwrap_or(t.height)
}

/// How high a railing of type `t` stands as built in `m`: the top of its highest rail, a profiled rail's as its profile
/// places it (standing above or hanging below its origin), so it follows an edit of the profile family; what reads a
/// railing's height reads this, not the type's stored `height`.
pub fn built_height(m: &Model, t: &RailingType) -> f64 {
    height(&profiled(m, t).0)
}

/// How high a rail's section is: a circle's its diameter, a rectangle's its depth (its width, given none).
pub fn rail_depth(r: &RailPart) -> f64 {
    section(r.shape, r.width, r.depth)
}

fn section(shape: PartShape, width: f64, depth: f64) -> f64 {
    match shape {
        PartShape::Circle => width,
        PartShape::Rectangle if depth > 0.0 => depth,
        PartShape::Rectangle => width,
    }
}

/// A rail's section shaped by a profile family, as the rail's sweep takes it: each loop's outline across (to the left of
/// the rail's centre line) and up (from the middle of its height), the centre line through the middle of the outlines' box;
/// how wide and deep that box is, how far its middle stands to the left of the profile's origin, and how far its top stands
/// above the origin (as Revit draws a rail profile, hanging from its origin: 0). Holes are left out: a rail is closed, so what
/// a hole would leave is inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub rings: Vec<Vec<(f64, f64)>>,
    pub width: f64,
    pub depth: f64,
    pub across: f64,
    pub top: f64,
}

/// The section profile family type `p` gives a rail, or why it can't give one: the family the project's, a profile
/// family, the type its, and its lines closing into outlines.
pub fn profile_section(m: &Model, p: &RailProfile) -> Result<Section, String> {
    profile_section_seeded(m, p, None)
}

/// [`profile_section`], the family's parameter `seed` names set to its value.
pub fn profile_section_seeded(m: &Model, p: &RailProfile, seed: Option<(&str, f64)>) -> Result<Section, String> {
    let f = m
        .families
        .get(&p.family)
        .ok_or_else(|| format!("there's no family `{}`; load a profile family (`category: profile`) first", p.family))?;
    if !f.is_profile() {
        return Err(format!("`{}` isn't a profile family (`category: profile`)", p.family));
    }
    if !f.types.contains_key(&p.type_name) {
        let names: Vec<&str> = f.types.keys().map(String::as_str).collect();
        return Err(format!("profile `{}` has no type `{}` (there are: {})", p.family, p.type_name, names.join(", ")));
    }
    // Kept until the families change: a railing is made again at every edit near it and every snap over it.
    let regions = m
        .derived
        .profile_seeded(&m.families, &p.family, &p.type_name, seed)
        .unwrap_or_else(|| Ok(Default::default()))
        .map_err(|e| format!("profile `{}` type `{}` doesn't make an outline: {e}", p.family, p.type_name))?;
    let rings: Vec<&Vec<P2>> = regions.iter().map(|r| &r.outer).filter(|r| r.len() >= 3).collect();
    if rings.is_empty() {
        return Err(format!("profile `{}` type `{}` has no outline yet; draw its profile first", p.family, p.type_name));
    }
    if rings.iter().map(|r| r.len()).sum::<usize>() > MAX_POINTS {
        return Err(format!("profile `{}` type `{}` has more than {MAX_POINTS} points", p.family, p.type_name));
    }
    let (mut lo, mut hi) = (P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN));
    for q in rings.iter().flat_map(|r| r.iter()) {
        lo = P2(lo.0.min(q.0), lo.1.min(q.1));
        hi = P2(hi.0.max(q.0), hi.1.max(q.1));
    }
    let (width, depth) = (hi.0 - lo.0, hi.1 - lo.1);
    if !(width > 0.0 && depth > 0.0 && width.is_finite() && depth.is_finite() && width.max(depth) <= crate::model::MAX_COORD) {
        return Err(format!(
            "profile `{}` type `{}` is {width} by {depth} mm; a section swept along a line has a width and a depth",
            p.family, p.type_name
        ));
    }
    let mid = P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
    let rings = rings.into_iter().map(|r| r.iter().map(|q| (q.0 - mid.0, q.1 - mid.1)).collect()).collect();
    Ok(Section { rings, width, depth, across: mid.0, top: hi.1 })
}

/// Railing type `t` with each rail a profile family shapes sized by its profile's box, its `height` the top of that box as
/// the profile's origin stands at the rail's height (as Revit sweeps a rail's profile), so what stands on it or goes up to it
/// meets it; and each rail's section ([`stack`]'s rails, by place): none for one of its own shape, or one whose profile
/// can't be found, which keeps its own. Each post and baluster a family shapes is sized by what the family builds.
pub fn profiled(m: &Model, t: &RailingType) -> (RailingType, Vec<Option<Section>>) {
    let mut t = t.clone();
    let sections = t
        .rails
        .iter_mut()
        .map(|r| {
            let s = profile_section(m, r.profile.as_ref()?).ok()?;
            (r.width, r.depth) = (s.width, s.depth);
            r.height += s.top;
            Some(s)
        })
        .collect();
    t.posts.iter_mut().for_each(|p| uprights::sized(m, p));
    (t, sections)
}

/// `ring` mirrored across its up axis, still counter-clockwise.
fn mirrored(ring: &[(f64, f64)]) -> Vec<(f64, f64)> {
    ring.iter().rev().map(|&(x, y)| (-x, y)).collect()
}

/// A piece of a railing: a prism (its ring in plan between two planes), a tube along a line, or a section (`width`
/// across, `depth` high) swept along a path, mitred where it bends ([`sweep`]), or a form of the family a post or a baluster
/// is shaped by.
#[derive(Clone, Debug)]
pub enum Piece {
    Prism(Vec<P2>, Plane, Plane),
    Tube(Geom),
    Sweep {
        path: Vec<P3>,
        profile: Vec<(f64, f64)>,
        width: f64,
        depth: f64,
        round: bool,
    },
    Upright(uprights::Upright),
    /// A panel of wires: the sheet they stand in, and each of them.
    Mesh {
        sheet: Prism,
        wires: Vec<Prism>,
    },
}

/// What stands on an outline in plan, between two planes.
type Prism = (Vec<P2>, Plane, Plane);

/// Which of its type's parts a piece is of: a rail, a post or baluster (by where it is in the type's lists, as [`stack`]
/// gives them), or the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Rail(usize),
    Post(usize),
    Panel,
}

/// A piece of a railing, what it is made of ("" for the railing's grey), which part of its type it is and which of the
/// railing's.
#[derive(Clone, Debug)]
pub struct Part {
    pub piece: Piece,
    pub material: String,
    pub which: Which,
    /// Which it is of the railing's: what its own changes name it by.
    pub at: PartAt,
    /// Where along the railing it is.
    pub place: RailingPlace,
    /// The change that added it, of the railing's, if one did.
    pub added: Option<usize>,
    /// Whether it is a post taken out by hand: not there, listed to be put back.
    pub gone: bool,
    /// Whether it is a bracket of the rail it is of, not the rail: its own material stays, and it runs on nowhere.
    pub bracket: bool,
    /// The material its type gives it, which a family's form with none of its own takes.
    own: String,
}

/// A family's form as part `at` of a railing: of its own material, or else of what the railing type gives it (`own`).
fn upright_part(u: uprights::Upright, material: String, own: &str, which: Which, at: &PartAt, place: RailingPlace) -> Part {
    let material = if material.is_empty() { own.to_string() } else { material };
    Part {
        piece: Piece::Upright(u),
        material,
        which,
        at: at.clone(),
        place,
        added: None,
        gone: false,
        bracket: false,
        own: own.to_string(),
    }
}

impl Piece {
    /// As prisms: a tube or a family's form as its square box, a sweep as a box along each stretch of its path.
    pub fn prisms(&self) -> Vec<(Vec<P2>, Plane, Plane)> {
        match self {
            Piece::Prism(ring, bottom, top) => vec![(ring.clone(), *bottom, *top)],
            Piece::Tube(g) => vec![Geom { round: false, ..*g }.prism()],
            Piece::Upright(u) => u.prism().into_iter().collect(),
            Piece::Mesh { wires, .. } => wires.clone(),
            Piece::Sweep { path, width, depth, .. } => path
                .windows(2)
                .filter(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) > 1e-6)
                .map(|w| Geom { a: w[0], b: w[1], width: *width, depth: *depth, round: false, bent: None }.prism())
                .collect(),
        }
    }
}

/// A railing's line, measured along in plan.
struct Line {
    pts: Vec<(P2, f64)>,
    /// How far along each point is.
    at: Vec<f64>,
}

impl Line {
    fn new(line: Vec<(P2, f64)>) -> Line {
        let mut pts = line;
        pts.dedup_by(|b, a| a.0.dist(b.0) < 1e-6);
        let mut at = Vec::with_capacity(pts.len());
        let mut s = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if let Some(q) = i.checked_sub(1).and_then(|j| pts.get(j)) {
                s += q.0.dist(p.0);
            }
            at.push(s);
        }
        Line { pts, at }
    }

    fn length(&self) -> f64 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// The point `s` along, its height, and the way the line goes there.
    fn point(&self, s: f64) -> Option<(P2, f64, P2)> {
        let n = self.pts.len();
        if n < 2 {
            return None;
        }
        let i = self.at.partition_point(|a| *a <= s).clamp(1, n - 1);
        let (&(a, za), &(b, zb)) = (self.pts.get(i - 1)?, self.pts.get(i)?);
        let (sa, sb) = (*self.at.get(i - 1)?, *self.at.get(i)?);
        let k = if sb - sa > 1e-9 { ((s - sa) / (sb - sa)).clamp(0.0, 1.0) } else { 0.0 };
        Some((a + (b - a) * k, za + (zb - za) * k, (b - a).unit()))
    }

    /// As much of it as is up to `s` along.
    fn until(&self, s: f64) -> Line {
        let mut pts: Vec<(P2, f64)> = self.pts.iter().zip(&self.at).filter(|(_, at)| **at < s - 1e-6).map(|(p, _)| *p).collect();
        pts.extend(self.point(s).map(|(p, z, _)| (p, z)));
        Line::new(pts)
    }

    /// How far along it is nearest to `p` in plan.
    fn nearest(&self, p: P2) -> f64 {
        let on = |(w, at): (&[(P2, f64)], &f64)| {
            let (a, b) = (w.first()?.0, w.get(1)?.0);
            let k = geom::param_on_segment(p, a, b);
            Some((p.dist(a + (b - a) * k), at + a.dist(b) * k))
        };
        self.pts.windows(2).zip(&self.at).filter_map(on).min_by(|x, y| x.0.total_cmp(&y.0)).map_or(0.0, |x| x.1)
    }

    /// The point `s` along, straight on past its ends.
    fn beyond(&self, s: f64) -> Option<P2> {
        let (p, _, u) = self.point(s)?;
        Some(p + u * (s - s.clamp(0.0, self.length())))
    }

    /// How far along it `p` is where that is past one of its ends, square to the way it goes there; none beside it.
    fn past(&self, p: P2) -> Option<f64> {
        let (s, len) = (self.nearest(p), self.length());
        let over = self.point(s).map(|(q, _, u)| (p - q).dot(u))?;
        (s < 1e-6 && over < -1.0 || s > len - 1e-6 && over > 1.0).then_some(s + over)
    }

    /// Where a corner of it, if one is `s` along, is with the line moved `d` to its left: where a rail that far aside turns.
    fn aside(&self, s: f64, d: f64) -> Option<P2> {
        let i = self.at.iter().position(|a| (a - s).abs() < 1e-6)?;
        let round = self.pts.get(i.checked_sub(1)?..=i + 1)?;
        crate::stairs::offset(round, d).get(1).map(|(p, _)| *p)
    }

    /// How far along its ends and its corners are, where it turns in plan by [`CORNER`] or more (less, it curves).
    fn stations(&self) -> Vec<f64> {
        let mut out = vec![0.0];
        for (i, w) in self.pts.windows(3).enumerate() {
            let [(a, _), (b, _), (c, _)] = w else { continue };
            if (*b - *a).unit().dot((*c - *b).unit()) < CORNER.to_radians().cos() {
                out.extend(self.at.get(i + 1));
            }
        }
        out.push(self.length());
        out
    }
}

/// How far apart in height two places of a railing over one another are at least: a person passes between them.
const TURN: f64 = 1200.0;

/// How far centre line `path` is from `p` in plan where it is about `by` high; the most there is where it is nowhere so high.
fn apart(path: &[P3], p: P2, by: f64) -> f64 {
    let off = |w: &[P3]| match w {
        [a, b, ..] if a[2].min(b[2]) - by <= TURN && by - a[2].max(b[2]) <= TURN => {
            geom::dist_to_segment(p, P2(a[0], a[1]), P2(b[0], b[1]))
        }
        _ => f64::MAX,
    };
    path.windows(2).map(off).fold(f64::MAX, f64::min)
}

/// The most balusters on one tread.
pub const MAX_PER_TREAD: u32 = 10;
/// How shallow a tread is taken to be at least, in telling how many balusters a railing has about.
const SHALLOWEST: f64 = 150.0;

/// Where along `[a, b]` uprights at most `spacing` apart stand, evenly, its ends left out.
fn inside(a: f64, b: f64, spacing: f64) -> Vec<f64> {
    if spacing <= 0.0 || b - a <= spacing {
        return Vec::new();
    }
    let n = ((b - a) / spacing - 1e-9).ceil().min(MAX_BALUSTERS) as usize;
    (1..n).map(|i| a + (b - a) * i as f64 / n as f64).collect()
}

/// Where balusters `b`, each `along` deep, stand along a line `length` long over `stretches`, so many on each tread: the
/// first's face over the riser's, at the tread's lower end, the rest as far apart as the tread is deep over their number, so
/// a flight's are evenly apart from tread to tread, and none between the last of them and a post no farther off than that.
/// None too near a post in `posts` (its place, and how far a baluster's middle is from it at least). Off the treads, at most their
/// spacing apart (as far as on the treads, beside a flight) between the last of them and the posts (the line's ends, without
/// posts); beside a post it is the opening that counts, its face as near as a baluster's would be, so a wide newel has no
/// baluster crowded against it.
fn on_treads(b: &PostPart, stretches: &[Stretch], posts: &[(f64, f64)], length: f64, along: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    // How far apart they are on the treads.
    let mut apart = 0.0f64;
    for (i, x) in stretches.iter().enumerate().filter(|(_, x)| x.step()) {
        let (before, after) = (i.checked_sub(1).and_then(|j| stretches.get(j)), stretches.get(i + 1));
        let over = |y: Option<&Stretch>| y.filter(|y| y.under.is_some()).map(|y| y.z - x.z);
        // Its lower end is where the lower step is; an end one's, away from the higher.
        let down = over(before).is_some_and(|d| d > 0.5) || (over(before).is_none() && over(after).is_some_and(|d| d < -0.5));
        // One the line starts or ends partway along is as deep as the tread beside it.
        let own = x.to - x.from;
        let beside = |open: bool, y: Option<&Stretch>| y.filter(|y| open && y.step()).map_or(0.0, |y| y.to - y.from);
        let deep = own.max(beside(before.is_none(), after)).max(beside(after.is_none(), before));
        let riser = match (down, before.is_none(), after.is_none()) {
            (false, true, _) => x.to - deep,
            (false, ..) => x.from,
            (true, _, true) => x.from + deep,
            (true, ..) => x.to,
        };
        let gap = deep / f64::from(b.per_tread);
        apart = apart.max(gap);
        let places = (0..b.per_tread).map(|k| along / 2.0 + f64::from(k) * gap).map(|d| if down { riser - d } else { riser + d });
        out.extend(places.filter(|s| (x.from - 1e-6..=x.to + 1e-6).contains(s)));
    }
    out.retain(|s| posts.iter().all(|(p, clear)| (p - s).abs() >= clear - 1e-6));
    let on_tread = out.clone();
    // Each one's place, and how far in from it a baluster would stand whose face is a post's.
    let mut held: Vec<(f64, f64)> =
        out.iter().map(|s| (*s, 0.0)).chain(posts.iter().map(|(s, clear)| (*s, (clear - along).max(0.0)))).collect();
    if posts.is_empty() {
        // The ends of the line, where it isn't on a tread there.
        let on = |s: f64| stretches.iter().any(|x| x.step() && (x.from - 1.0..=x.to + 1.0).contains(&s));
        let ends: Vec<f64> = [0.0, length].into_iter().filter(|s| !on(*s)).collect();
        out.extend(&ends);
        held.extend(ends.into_iter().map(|s| (s, 0.0)));
    }
    held.sort_by(|a, b| a.0.total_cmp(&b.0));
    for w in held.windows(2) {
        let &[(s0, in0), (s1, in1)] = w else { continue };
        // Beside the last on a tread, no wider than those between two there, or by less than a baluster where the next one's
        // place is taken by the post: another would be crowded.
        let last = on_tread.iter().any(|s| (s - s0).abs() < 1e-9 || (s - s1).abs() < 1e-9);
        if last && (s1 - in1) - (s0 + in0) <= apart + along + 1e-6 {
            continue;
        }
        // A gap that reaches off the treads.
        if stretches.is_empty() || stretches.iter().any(|x| !x.step() && x.to.min(s1) - x.from.max(s0) > 1.0) {
            // Beside a flight, as far apart as on its treads where that is more.
            out.extend(inside(s0 + in0, s1 - in1, if last { b.spacing.max(apart) } else { b.spacing }));
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    out
}

/// Where balusters `b` stand in a bay from `a` to `z` (clear of its posts): one only, `shift` from its start, middle or
/// end; or a row of them their spacing apart from its start, round its middle or from its end, moved `shift` along.
fn placing(a: f64, z: f64, b: &PostPart) -> Vec<f64> {
    if z < a {
        return Vec::new();
    }
    let mid = (a + z) / 2.0;
    let first = match b.justify {
        Placing::Start => a + b.shift,
        Placing::End => z - b.shift,
        Placing::Centre | Placing::Spread => mid + b.shift,
    };
    if b.single || b.spacing <= 0.0 {
        return (first >= a - 1e-6 && first <= z + 1e-6).then_some(first).into_iter().collect();
    }
    let step = b.spacing;
    // Back from the first to the bay's start, then on to its end.
    let back = ((first - a) / step).floor().max(0.0);
    let from = first - back * step;
    let n = (((z - from) / step).floor() + 1.0).clamp(0.0, MAX_BALUSTERS) as usize;
    (0..n).map(|k| from + k as f64 * step).filter(|s| *s >= a - 1e-6 && *s <= z + 1e-6).collect()
}

/// A railing's pieces: its rails along its line, its posts and balusters, and its panels, as its type makes them and its
/// own changes leave them.
pub fn parts(m: &Model, rl: &Railing) -> Vec<Part> {
    let Some(t) = m.types.railing.get(&rl.type_name) else { return Vec::new() };
    let line = crate::stairs::railing(m, rl);
    let plan: Vec<P2> = line.iter().map(|(p, _)| *p).collect();
    let ground = Ground::under_railing(m, rl, t, &plan);
    let (t, sections) = profiled(m, t);
    let mut out = build(m, &t, &sections, line, &ground, rl.flip, Hand::of(rl)).0;
    edited(m, &t, &mut out, &rl.parts);
    out
}

/// `parts` as `edits` change them: one left out gone, another material, a post's or a baluster's height from its bottom,
/// a rail's ends run on. How many of a family's couldn't be
/// built at the height given and are plain.
pub fn edited(m: &Model, t: &RailingType, parts: &mut Vec<Part>, edits: &[RailingPartEdit]) -> usize {
    let mut plain_ones = 0;
    if edits.is_empty() {
        return plain_ones;
    }
    // Each change on the part that is where it was made.
    let edits: Vec<RailingPartEdit> =
        hand::resolved(edits, &hand::listed(parts)).into_iter().zip(edits).filter_map(|(at, e)| Some(hand::carried(e, &at?))).collect();
    parts.retain(|p| !p.gone && !edits.iter().any(|e| e.excluded && e.at == p.at));
    // A family's upright of another height is built again at that height, so its turning keeps its shape.
    for e in edits.iter().filter(|e| !e.excluded) {
        let Some(h) = e.height.filter(|h| *h > 0.0) else { continue };
        let Some(i) = parts.iter().position(|p| p.at == e.at) else { continue };
        let Some(Part { piece: Piece::Upright(u), which, own, place, added, .. }) = parts.get(i) else { continue };
        let (which, own, place, added) = (*which, own.clone(), *place, *added);
        let (foot, along) = (u.foot, u.along);
        let forms = match u.short {
            Some(short) => uprights::stand_grown(m, &u.family, foot, along, h, short),
            None => uprights::stand(m, &u.family, foot, along, h),
        };
        let plain = match which {
            Which::Post(pi) if forms.is_empty() => t.posts.get(pi),
            _ => None,
        };
        let made: Vec<Part> = match plain {
            // Too short or too tall for its family: plain, as one the type itself asks for would be.
            Some(p) => {
                plain_ones += 1;
                let piece = plain_upright(p, P2(foot[0], foot[1]), along, foot[2], foot[2] + h);
                vec![Part { piece, material: own.clone(), which, at: e.at.clone(), place, added, gone: false, bracket: false, own }]
            }
            None => forms.into_iter().map(|(u, material)| Part { added, ..upright_part(u, material, &own, which, &e.at, place) }).collect(),
        };
        if made.is_empty() {
            continue;
        }
        parts.retain(|p| p.at != e.at);
        let i = i.min(parts.len());
        parts.splice(i..i, made);
    }
    for p in parts.iter_mut().filter(|p| !p.bracket) {
        let Some(e) = edits.iter().find(|e| e.at == p.at) else { continue };
        if let Some(mat) = &e.material {
            p.material.clone_from(mat);
        }
        match &mut p.piece {
            Piece::Prism(_, bottom, top) => {
                if let Some(h) = e.height.filter(|h| *h > 0.0 && p.at.kind != RailingPartKind::Panel) {
                    *top = Plane::flat(bottom.z + h);
                }
            }
            Piece::Tube(g) => {
                if let Some(h) = e.height.filter(|h| *h > 0.0) {
                    g.b[2] = g.a[2] + h;
                }
            }
            Piece::Sweep { path, .. } => {
                // One that runs on past its stair was run on before it turned into its wall or its post ([`build`]).
                if !matches!(p.which, Which::Rail(ri) if t.rails.get(ri).is_some_and(|r| r.run_on.is_some())) {
                    *path = path::extended(path, e.extend_start, e.extend_end);
                }
            }
            Piece::Upright(_) | Piece::Mesh { .. } => {}
        }
    }
    plain_ones
}

/// A post or a baluster of its type's own shape, standing at `c` with its depth along unit `u`, from `bottom` up to `up`.
fn plain_upright(p: &PostPart, c: P2, u: P2, bottom: f64, up: f64) -> Piece {
    match p.shape {
        PartShape::Circle => {
            Piece::Tube(Geom { a: [c.0, c.1, bottom], b: [c.0, c.1, up], width: p.width, depth: p.width, round: true, bent: None })
        }
        PartShape::Rectangle => {
            let (a, n) = (u * (section(p.shape, p.width, p.depth) / 2.0), u.perp() * (p.width / 2.0));
            Piece::Prism(vec![c - a - n, c + a - n, c + a + n, c - a + n], Plane::flat(bottom), Plane::flat(up))
        }
    }
}

/// The steps of a flight, going up: each one's middle in plan; and how far from them a railing beside it may be.
/// What is under a point of a railing's line: a step (a run's tread, by run and number, or a winder's, by its landing
/// pad's place after the runs), a landing, or the ground (a ramp's slope, a floor's top), of which of its hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    Step(usize, usize, usize),
    Landing(usize, usize),
    Ground(usize),
}

/// A stretch of a railing's line over one thing: from and to how far along, what (none: nothing), how high its top is, and
/// for a step how high one riser is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    pub under: Option<Under>,
    pub z: f64,
    pub rise: f64,
}

impl Stretch {
    fn step(&self) -> bool {
        matches!(self.under, Some(Under::Step(..)))
    }

    fn landing(&self) -> bool {
        matches!(self.under, Some(Under::Landing(..)))
    }
}

/// What a railing's posts and balusters stand on: the tops of its hosts' steps, landings and surfaces, and the flights of
/// steps its posts may be lined up with. None, they stand on its line.
pub struct Ground {
    /// Each with which of the railing's hosts it is.
    hosts: Vec<(usize, Host)>,
    lift: f64,
    /// The line with each landing at its own height and straight up at the flight, where a rail ends in its posts.
    low: Option<Line>,
    /// The line of the rails under those raised over landings ([`carried`]), where some are.
    under: Option<Line>,
    /// The floor at the foot of its stair and at its top, and how far its line runs past the first riser.
    ends: Option<(f64, f64)>,
    toe: f64,
    /// The floor under the newel at a stair's foot, where that stands in front of the first riser.
    foot: Option<f64>,
    /// How far the newels at landings run down below them.
    drop: f64,
    /// How much of the line, at its end, closes the stair's opening at the top floor: a guard's, no handrail's.
    closing: f64,
}

/// What is under a point, how high its top is and a step's riser, if anything is.
type Found = Option<(Under, f64, f64)>;

/// How far apart a line's heights are looked at, at most, to find where what is under it changes.
const FINE: f64 = 20.0;

impl Ground {
    /// Nothing under the line: the posts stand on it.
    pub fn none() -> Ground {
        Ground { hosts: Vec::new(), lift: 0.0, low: None, under: None, foot: None, drop: 0.0, ends: None, toe: 0.0, closing: 0.0 }
    }

    /// The hosts `hosts` under `plan`, `lift` added to their tops; of a stair of several storeys the one on `storey`, or all.
    pub fn of(m: &Model, hosts: &[Guid], plan: &[P2], lift: f64, storey: Option<Guid>) -> Ground {
        let hosts = hosts.iter().enumerate().filter_map(|(i, g)| Some((i, Host::of(m, *g, plan, storey.filter(|_| i == 0))?))).collect();
        Ground { hosts, lift, low: None, under: None, foot: None, drop: 0.0, ends: None, toe: 0.0, closing: 0.0 }
    }

    /// What railing `rl`, of type `t`, stands on along `plan`, and the line its rails under the high ones follow.
    fn under_railing(m: &Model, rl: &Railing, t: &RailingType, plan: &[P2]) -> Ground {
        let low = t.rails.iter().any(|r| r.at_posts == AtPosts::Stops).then(|| {
            let own = RailingType { transition: Transition::Gooseneck, extension: 0.0, ..t.clone() };
            Line::new(crate::stairs::railing_of(m, &Railing { junctions: Vec::new(), ..rl.clone() }, &own))
        });
        let under = junction::raises(rl, t).then(|| {
            let (rl, t) = junction::beneath(rl, t);
            Line::new(crate::stairs::railing_of(m, &rl, &t))
        });
        let seat = seat::floor(m, rl, t);
        let (foot, toe) = (seat.map(|(z, _)| z), seat.map_or(0.0, |(_, half)| half));
        let ends = t.rails.iter().any(|r| r.run_on.is_some()).then(|| {
            let l = crate::stairs::railing_layout(m, rl)?;
            let own = rl.middle.and_then(|at| l.runs.get(at.flight)).map(|r| r.z);
            let (z0, z1) = own.or(Some((l.walk.first()?.1, l.walk.last()?.1)))?;
            Some((z0 + rl.base_offset, z1 + rl.base_offset))
        });
        let closing = crate::stairs::closing(m, rl);
        let own = Ground::of(m, &hosts(rl), plan, rl.base_offset, rl.storey);
        Ground { low, under, foot, toe, ends: ends.flatten(), drop: rl.landing_drop, closing, ..own }
    }

    /// The top of what is under `p` where the railing is about `by` high there: a step, a landing or a surface.
    fn at(&self, p: P2, by: f64) -> Option<f64> {
        self.under(p, Some(by)).map(|(_, z, _)| z)
    }

    /// What is under `p` (the first host with anything there), the height of its top and a step's riser. Where a stair passes over
    /// itself, the turn of it that is about as high as `by`, what the railing came from; the lowest without.
    fn under(&self, p: P2, by: Option<f64>) -> Option<(Under, f64, f64)> {
        let by = by.map(|z| z - self.lift);
        self.hosts.iter().find_map(|(i, h)| h.under(*i, p, by)).map(|(u, z, r)| (u, z + self.lift, r))
    }

    /// How steep the steepest flight is, rise over going.
    fn pitch(&self) -> f64 {
        self.hosts.iter().map(|(_, h)| h.pitch()).fold(0.0, f64::max)
    }

    /// `plan` cut where what is under it changes: each stretch over one step, landing, ground or nothing, its ends found
    /// within a hundredth of a millimetre.
    pub fn stretches(&self, plan: &[P2]) -> Vec<Stretch> {
        if self.hosts.is_empty() {
            return Vec::new();
        }
        let total: f64 = plan.windows(2).map(|w| w[0].dist(w[1])).sum();
        let step = FINE.max(total / MAX_SAMPLES as f64);
        let key = |u: &Option<(Under, f64, f64)>| u.map(|(k, ..)| k);
        let mut out: Vec<Stretch> = Vec::new();
        let mut open: Option<(f64, Found)> = None;
        // How high the last thing found was: a stair passing over itself is climbed one turn after the other.
        let mut high: Option<f64> = None;
        let mut s0 = 0.0;
        for w in plan.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = a.dist(b);
            if len < 1e-9 {
                continue;
            }
            let n = (len / step).ceil().max(1.0) as usize;
            let mut was: Option<(f64, Found)> = None;
            for k in 0..=n {
                let t = k as f64 / n as f64;
                let here = self.under(a + (b - a) * t, high);
                let s = s0 + len * t;
                match open {
                    None => open = Some((s, here)),
                    Some((from, u)) if key(&u) != key(&here) => {
                        // Where it changes: halved between the last point looked at on this stretch and this one.
                        let (mut lo, mut hi) = (was.map_or(t, |(tw, _)| tw), t);
                        for _ in 0..32 {
                            let mid = (lo + hi) / 2.0;
                            if key(&self.under(a + (b - a) * mid, high)) == key(&u) {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        let at = s0 + len * (lo + hi) / 2.0;
                        let (under, z, rise) = u.map_or((None, 0.0, 0.0), |(k, z, r)| (Some(k), z, r));
                        out.push(Stretch { from, to: at, under, z, rise });
                        open = Some((at, here));
                    }
                    _ => {}
                }
                was = Some((t, here));
                high = here.map(|(_, z, _)| z).or(high);
            }
            s0 += len;
        }
        if let Some((from, u)) = open {
            let (under, z, rise) = u.map_or((None, 0.0, 0.0), |(k, z, r)| (Some(k), z, r));
            out.push(Stretch { from, to: s0, under, z, rise });
        }
        out.retain(|x| x.to - x.from > 1e-6);
        out
    }
}

/// The height of a stair's nosing line at each end of stretch `i`, a step: where it meets a higher step or landing, that
/// one's top; a lower one, its own; nothing (or the ground), its own top on its lower side, a riser over it on its higher.
fn nosed(all: &[Stretch], i: usize) -> (f64, f64) {
    let Some(x) = all.get(i) else { return (0.0, 0.0) };
    let side = |j: Option<usize>| -> Option<f64> {
        let y = all.get(j?)?;
        y.under.is_some().then_some(y.z.max(x.z))
    };
    // The slope of the step next to it on `j`'s side, where that one's ends are both known: an end open to nothing carries
    // it on, so a line starting short of its first riser (a curved one's) climbs as one slope.
    let next = |j: usize, k: usize| -> Option<f64> {
        let (y, z) = (all.get(j)?, all.get(k)?);
        let w = all.get(i)?;
        (y.step() && z.under.is_some() && y.to - y.from > 1.0).then(|| {
            let far = z.z.max(y.z);
            let near = w.z.max(y.z);
            (far - near) / (y.to - y.from)
        })
    };
    let len = x.to - x.from;
    let (a, b) = (side(i.checked_sub(1)), side(Some(i + 1)));
    match (a, b) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => {
            let k = i.checked_sub(2).and_then(|k| next(i - 1, k)).map(|g| -g);
            (a, k.map_or(if a > x.z + 0.5 { x.z } else { x.z + x.rise }, |g| a + g * len))
        }
        (None, Some(b)) => {
            let k = next(i + 1, i + 2);
            (k.map_or(if b > x.z + 0.5 { x.z } else { x.z + x.rise }, |g| b - g * len), b)
        }
        (None, None) => (x.z, x.z),
    }
}

/// The pieces of a railing of type `t` along `line`, each point of it with the height of what it runs along, its posts
/// and balusters standing on `ground`; each rail of its `sections` ([`profiled`]) swept as its profile is.
/// Flipped, each part's offset goes to the other side of the line, and a profile is mirrored. A post or a baluster shaped by
/// a family is built at the height it has there, and how the families fit is told apart. Its posts are moved, taken out and added
/// by `hand`, and the rest laid out between them; and the landings `hand` joins are joined so.
pub fn build(
    m: &Model,
    t: &RailingType,
    sections: &[Option<Section>],
    line: Vec<(P2, f64)>,
    ground: &Ground,
    flip: bool,
    hand: Hand,
) -> (Vec<Part>, uprights::Fit) {
    let (mut rails, mut posts, mut panel) = stack(t);
    if flip {
        rails.iter_mut().for_each(|r| r.offset = -r.offset);
        posts.iter_mut().for_each(|p| p.offset = -p.offset);
        if let Some(pn) = &mut panel {
            pn.offset = -pn.offset;
        }
    }
    let top = height(t);
    let line = Line::new(line);
    let main = &line;
    let mut fit = uprights::Fit::default();
    if line.length() <= 1e-6 {
        return (Vec::new(), fit);
    }
    let (mut heights, mut triangles) = (std::collections::BTreeSet::new(), 0usize);
    let mut out = Vec::new();
    // The line rail `r` runs along: one that ends in its posts, the low line; one under those raised over landings, theirs.
    let carried = carried(&rails, &posts);
    let along = |r: &RailPart| match r.at_posts {
        AtPosts::Stops => ground.low.as_ref().unwrap_or(&line),
        _ => ground.under.as_ref().filter(|_| r.height < carried).unwrap_or(&line),
    };
    // A handrail beside the guard ends with the stair, where the guard goes on round the opening at the top floor.
    let short = |r: &RailPart| {
        let ends = ground.closing > 0.0 && r.role == RailRole::Handrail && r.at_posts == AtPosts::Beside;
        ends.then(|| along(r).until(along(r).length() - ground.closing))
    };
    let rail = |name: &Option<String>| name.as_ref().and_then(|n| rails.iter().find(|r| &r.name == n));
    // The highest rail, which a post or a baluster goes up to where it names none.
    let highest = rails.iter().reduce(|a, b| if b.height > a.height { b } else { a });
    let plan: Vec<P2> = line.pts.iter().map(|(p, _)| *p).collect();
    let stretches = ground.stretches(&plan);
    let stations = line.stations();
    let len = line.length();
    // How the rails go at each landing: whether rail `r` is bent by curved fittings `s` along.
    let ways = junction::Ways::new(t, hand.junctions, &stretches, len);
    let curved = |r: &RailPart, s: f64| {
        let r = RailPart { fitting: ways.fitting(s).unwrap_or(r.fitting), ..r.clone() };
        fitting_of(ways.transition(s), &r, carried) == Fitting::Eased
    };
    // The usual post first: it takes the posts put by hand of kinds the type no longer has.
    let mut names: Vec<(bool, &str)> =
        posts.iter().filter(|p| p.kind == PostKind::Post).map(|p| (!p.stands.is_empty(), p.name.as_str())).collect();
    names.sort_by_key(|x| x.0);
    let names: Vec<&str> = names.into_iter().map(|x| x.1).collect();
    let mut uprights: Vec<(usize, &PostPart, hand::Stand)> = Vec::new();
    let cap = |p: &PostPart| {
        let over = rail(&p.top).or(highest.filter(|_| p.top.is_none()));
        over.filter(|r| r.at_posts == AtPosts::Over).map_or(0.0, |r| r.cap)
    };
    let kinds: Vec<(usize, &PostPart, Vec<f64>)> = posts::places(&posts, &cap, &line, &stations, &stretches)
        .into_iter()
        .filter_map(|(pi, rule)| Some((pi, posts.get(pi)?, rule)))
        .collect();
    let rules: Vec<(&str, Vec<f64>)> = kinds.iter().map(|(_, p, rule)| (p.name.as_str(), rule.clone())).collect();
    for ((pi, p, _), stands) in kinds.iter().zip(hand::posts(hand.parts, &rules, &names, &stretches, len)) {
        uprights.extend(stands.into_iter().map(|x| (*pi, *p, x)));
    }
    let mut at_posts: Vec<f64> = uprights.iter().filter(|(_, _, x)| !x.gone).map(|(_, _, x)| x.s).collect();
    at_posts.sort_by(f64::total_cmp);
    at_posts.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    // The bays between posts; without any, the stretches between the ends and corners.
    let posted = !at_posts.is_empty();
    // With no usual post, a kind at places of its own leaves the rest without: they end at the line's ends and corners there.
    let bare = posted && posts::usual(&posts).is_none();
    let mut edges = at_posts.clone();
    if bare {
        edges.extend(stations.iter().filter(|s| at_posts.iter().all(|p| (*p - **s).abs() >= 1.0)));
        edges.sort_by(f64::total_cmp);
    }
    let bays: Vec<(f64, f64)> = if posted {
        edges.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).collect()
    } else {
        stations.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).collect()
    };
    // How deep half of the post at `s` along the line is: what stands beside it is clear of that.
    let halves: Vec<(f64, f64)> = uprights
        .iter()
        .filter(|(_, _, x)| !x.gone)
        .map(|(_, p, x)| {
            let shaped = uprights::family_at(p, x.rule, len).and_then(|f| uprights::size(m, f)).map(|(_, along)| along);
            (x.s, shaped.unwrap_or_else(|| section(p.shape, p.width, p.depth)) / 2.0)
        })
        .collect();
    // Where rails end in their posts: each one's line, and how high the highest end is at each post.
    let low = ground.low.as_ref().unwrap_or(&line);
    let ended = if rails.iter().any(|r| r.at_posts == AtPosts::Stops) { ended_at_posts(low, &halves) } else { Ended::default() };
    // Each rail bent by fittings or capped, as it is drawn: what goes up to it goes up to that.
    let mut drawn: Vec<(&str, Vec<Vec<P3>>)> = Vec::new();
    // Where piece `k` of a rail is: at its middle; one all along is the railing's.
    let piece_place = |pieces: &[Vec<P3>], k: usize| {
        let middle = |path: &Vec<P3>| Some((path.first()?, path.last()?)).map(|(a, b)| (P2(a[0], a[1]) + P2(b[0], b[1])) * 0.5);
        match pieces.get(k).and_then(middle) {
            Some(c) if pieces.len() > 1 => hand::place(&stretches, len, line.nearest(c)),
            _ => RailingPlace::default(),
        }
    };
    // How the ends of the railing lie: which is the foot of a stair, how deep its treads are there, and the floor at each.
    let climbs = line.pts.first().zip(line.pts.last()).map_or(0.0, |(a, b)| b.1 - a.1);
    let tread = |start: bool| {
        let is_foot = if start { climbs > 1.0 } else { climbs < -1.0 };
        let step = |x: &&Stretch| x.step() && x.to - x.from > 1.0;
        let mut steps: Vec<f64> = stretches.iter().filter(step).map(|x| x.to - x.from).collect();
        // The usual tread: one cut short by where the railing begins is no measure.
        steps.sort_by(f64::total_cmp);
        steps.get(steps.len() / 2).copied().filter(|_| is_foot)
    };
    let feet = {
        let z = |p: Option<&(P2, f64)>| p.map_or(0.0, |p| p.1);
        let (a, b) = (z(line.pts.first()), z(line.pts.last()));
        ground.ends.map_or([a, b], |(low, high)| if climbs >= 0.0 { [low, high] } else { [high, low] })
    };
    let run_on = |r: &RailPart, line: &Line, mut pts: Vec<(P2, f64)>, (first, last): (bool, bool)| {
        let Some(run) = &r.run_on else { return pts };
        // One along a line of its own ends where that was drawn: there is no stair to run on past.
        let level = crate::model::RunOn { top: 0.0, bottom: 0.0, ..run.clone() };
        let run = if ground.ends.is_some() { run } else { &level };
        // What a hand has run on goes before the turn into a wall or a post, not after it.
        let by_hand = |start: bool| {
            let own = hand.parts.iter().filter(|e| e.at.kind == RailingPartKind::Rail && e.at.name == r.name);
            own.map(|e| if start { e.extend_start } else { e.extend_end }).fold(0.0, f64::max)
        };
        for (start, more) in [(true, r.extend_start), (false, r.extend_end)] {
            let on = if start { line.pts.first() } else { line.pts.last() };
            let Some((on, _)) = on.copied().filter(|_| if start { first } else { last }) else { continue };
            let past = if start { ground.toe } else { 0.0 };
            ends::run_on(&mut pts, r, run, &ends::End { start, on, tread: tread(start), past, more: more + by_hand(start) }, flip);
        }
        pts
    };
    for (ri, r) in rails.iter().enumerate() {
        let d = rail_depth(r);
        let short = short(r);
        let line = short.as_ref().unwrap_or_else(|| along(r));
        let profiled = sections.get(ri).and_then(Option::as_ref);
        let round = profiled.is_none() && r.shape == PartShape::Circle;
        // The solver makes its centre line from the railing's, moved across (to its profile's box's middle); the sweeper its
        // surface, of each of its outlines.
        let across = profiled.map_or(0.0, |s| if flip { -s.across } else { s.across });
        let moved = |line: &[(P2, f64)]| crate::stairs::offset(line, r.offset + across);
        let rings: Vec<Vec<(f64, f64)>> = match profiled {
            Some(s) if flip => s.rings.iter().map(|q| mirrored(q)).collect(),
            Some(s) => s.rings.clone(),
            None if round => vec![circle(r.width / 2.0)],
            None => vec![rectangle(r.width, d)],
        };
        // Rails apart where the line steps: each a sweep of its own, the higher running on over the lower.
        let capped = r.cap > 0.0 && r.at_posts == AtPosts::Over;
        let mut pieces: Vec<Vec<P3>> = match r.at_posts {
            AtPosts::Stops => {
                let last = ended.0.len().saturating_sub(1);
                let one = |(k, piece): (usize, &Vec<(P2, f64)>)| path::rail(&run_on(r, line, moved(piece), (k == 0, k == last)), r);
                ended.0.iter().enumerate().map(one).collect()
            }
            _ => {
                let level = if capped { cap::level_ends(line, r, &|s| curved(r, s), &at_posts) } else { line.pts.clone() };
                let apart = |p: P2| ways.transition(ways.station(line, p)) == Transition::Separate;
                let bent = |p: P2| curved(r, ways.station(line, p));
                path::rails(&run_on(r, line, moved(&level), (true, true)), r, &apart, ways.any(|s| curved(r, s)).then_some(&bent))
            }
        };
        if r.run_on.as_ref().is_some_and(|x| x.ends == RailEnd::Floor) {
            let [a, b] = feet;
            if let Some(path) = pieces.first_mut() {
                ends::to_floor(path, r, true, a);
            }
            if let Some(path) = pieces.last_mut() {
                ends::to_floor(path, r, false, b);
            }
        }
        if capped {
            for &s in &at_posts {
                let Some((at, z, u)) = line.point(s) else { continue };
                let shift = r.offset + across;
                let c = line.aside(s, shift).unwrap_or(at + u.perp() * shift);
                let Some((k, z)) = cap::seat(&pieces, c, u, r.cap, z + r.height) else { continue };
                let at = PartAt { kind: RailingPartKind::Rail, name: r.name.clone(), index: k };
                for (upright, _) in cap::over(m, r, profiled, [c.0, c.1, z], if flip { u * -1.0 } else { u }) {
                    out.push(upright_part(upright, r.material.clone(), &r.material, Which::Rail(ri), &at, piece_place(&pieces, k)));
                }
            }
        }
        if capped || (ways.any(|s| curved(r, s)) && r.at_posts != AtPosts::Stops) {
            // Along the rail's own line across, not its profile's middle.
            drawn.push((r.name.as_str(), pieces.clone()));
        }
        let last = pieces.len().saturating_sub(1);
        for (k, path) in pieces.iter().enumerate() {
            let place = piece_place(&pieces, k);
            let free = r.run_on.is_none();
            let (start, end) = (if free && k == 0 { r.extend_start } else { 0.0 }, if free && k == last { r.extend_end } else { 0.0 });
            let path = path::extended(path, start, end);
            for profile in &rings {
                out.push(Part {
                    piece: Piece::Sweep { path: path.clone(), profile: profile.clone(), width: r.width, depth: d, round },
                    material: r.material.clone(),
                    which: Which::Rail(ri),
                    at: PartAt { kind: RailingPartKind::Rail, name: r.name.clone(), index: k },
                    place,
                    added: None,
                    gone: false,
                    bracket: false,
                    own: r.material.clone(),
                });
            }
        }
        if let Some(b) = &r.bracket {
            let len = line.length();
            let posts: Vec<f64> = at_posts.iter().copied().filter(|s| *s <= len + 1.0).collect();
            for s in brackets::places(b, &posts, len).into_iter().take(MAX_BALUSTERS as usize) {
                for bar in brackets::at(b, r, line, s, r.offset + across, &pieces, flip) {
                    // Of the piece of the rail it carries.
                    let k = line.point(s).and_then(|(p, z, _)| nearest_piece(&pieces, p, z + r.height)).unwrap_or(0);
                    let w = bar.width;
                    out.push(Part {
                        piece: Piece::Sweep { path: bar.path, profile: circle(w / 2.0), width: w, depth: w, round: true },
                        material: b.material.clone(),
                        which: Which::Rail(ri),
                        at: PartAt { kind: RailingPartKind::Rail, name: r.name.clone(), index: k },
                        place: piece_place(&pieces, k),
                        added: None,
                        gone: false,
                        bracket: true,
                        own: b.material.clone(),
                    });
                }
            }
        }
    }
    let post_half = |s: f64| halves.iter().filter(|(at, _)| (at - s).abs() < 1.0).map(|(_, half)| *half).fold(0.0, f64::max);
    let row = |s: f64| hand::Stand { rule: s, s, place: hand::place(&stretches, len, s), index: usize::MAX, added: None, gone: false };
    for (bi, b) in posts.iter().enumerate().filter(|(_, p)| p.kind == PostKind::Baluster) {
        let along = b.family.as_ref().and_then(|f| uprights::size(m, f)).map_or(section(b.shape, b.width, b.depth), |(_, along)| along);
        if b.per_tread > 0 {
            let held: Vec<(f64, f64)> = at_posts.iter().map(|s| (*s, post_half(*s) + along / 2.0)).collect();
            uprights.extend(on_treads(b, &stretches, &held, line.length(), along).into_iter().map(|s| (bi, b, row(s))));
            continue;
        }
        let spread = b.justify == Placing::Spread && !b.single;
        if (!posted || bare) && spread {
            let free = stations.iter().filter(|s| at_posts.iter().all(|p| (*p - **s).abs() >= 1.0));
            uprights.extend(free.map(|s| (bi, b, row(*s))));
        }
        // How far in from a bay's end a baluster's middle may be: clear of the post there.
        let clear = |s: f64| if posted { post_half(s) + along / 2.0 } else { 0.0 };
        for &(s0, s1) in &bays {
            let placed = if spread { inside(s0, s1, b.spacing) } else { placing(s0 + clear(s0), s1 - clear(s1), b) };
            uprights.extend(placed.into_iter().map(|s| (bi, b, row(s))));
        }
    }
    uprights.truncate(MAX_BALUSTERS as usize);
    // Each named the how-manyth of its part it is along the line.
    uprights.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.s.total_cmp(&b.2.s)));
    let mut counted: Vec<usize> = vec![0; posts.len()];
    let mut stood: Vec<Stood> = Vec::with_capacity(uprights.len());
    for (pi, p, stand) in uprights {
        let s = stand.s;
        let over = rail(&p.top).or(highest.filter(|_| p.top.is_none()));
        let line = over.map_or(&line, along);
        let Some((at, z, u)) = line.point(s) else { continue };
        let counted = counted.get_mut(pi).map_or(0, |c| std::mem::replace(c, *c + 1));
        // A post's is its number by the rule, whatever a hand did to the ones before it.
        let index = if p.kind == PostKind::Post { stand.index } else { counted };
        let c = line.aside(s, p.offset).unwrap_or(at + u.perp() * p.offset);
        // A family's upright stands where the line is lowest under it and goes up to where it is highest over it, so on a
        // slope neither end leaves a gap: what is over is inside the rail.
        let family = uprights::family_at(p, stand.rule, len);
        let (across, along_line) = family.and_then(|f| uprights::size(m, f)).unwrap_or((p.width, section(p.shape, p.width, p.depth)));
        let (low, high) = match family {
            Some(_) => uprights::reach(line, s, along_line / 2.0).unwrap_or((z, z)),
            None => (z, z),
        };
        // On a rail, that rail's top. Lifted, over the railing's line (a stair's nosing line, a landing, a floor, run on
        // where it joins two heights) as a rail that high is, so a bottom rail and the balusters over it meet at every
        // tread. Else on the step, the landing or the floor under it (moved past the stair's side, on the tread the
        // railing's line is over there).
        let beneath = |under: &Line, half: f64| {
            if half > 0.0 { uprights::reach(under, s, half).map(|r| r.0) } else { under.point(s).map(|q| q.1) }
        };
        let bottom = match (p.kind, rail(&p.bottom)) {
            (PostKind::Baluster, Some(r)) => {
                beneath(along(r), if family.is_some() { along_line / 2.0 } else { 0.0 }).unwrap_or(low) + r.height + p.bottom_offset
            }
            (PostKind::Post, _) if s < 1.0 && ground.foot.is_some() => ground.foot.unwrap_or(z) + p.bottom_offset,
            (PostKind::Post, _) if let Some(low) = seat::dropped(&stretches, s, along_line / 2.0, ground.drop) => low + p.bottom_offset,
            _ if p.bottom_offset > 0.0 => {
                let under = ground.under.as_ref().unwrap_or(main);
                beneath(under, 0.0).unwrap_or(z) + p.bottom_offset
            }
            _ => ground.at(c, z).or_else(|| ground.at(at, z)).unwrap_or(z) + p.bottom_offset,
        };
        // Under curved fittings or a cap, up to where the rail is highest over it.
        let bent = |r: &RailPart| {
            let pieces = &drawn.iter().find(|(name, _)| *name == r.name)?.1;
            let half = u * (along_line / 2.0);
            let over =
                |q: P2| pieces.iter().filter_map(|path| path::height_at(path, q, rail_depth(r) / 2.0, Some(z + r.height))).reduce(f64::max);
            [c - half, c, c + half].into_iter().filter_map(over).reduce(f64::max)
        };
        // A post runs past the rail it goes up to where that ends in it, as high as the highest end there.
        let past = over.filter(|r| p.kind == PostKind::Post && r.at_posts == AtPosts::Stops).map(|r| {
            let end = ended.1.iter().filter(|(at, _)| (at - s).abs() < 1.0).map(|(_, z)| *z).reduce(f64::max);
            end.unwrap_or(high) + r.height + p.past.unwrap_or(crate::model::POST_PAST)
        });
        let up = match rail(&p.top) {
            _ if let Some(z) = past => z,
            Some(r) if p.kind == PostKind::Post && r.at_posts == AtPosts::Beside => high + r.height + p.top_offset,
            Some(r) if let Some(z) = bent(r) => z + p.top_offset,
            Some(r) => high + r.height - rail_depth(r) + p.top_offset,
            None => z + top + p.top_offset,
        };
        if up - bottom < 1.0 {
            continue;
        }
        let kind = if p.kind == PostKind::Post { RailingPartKind::Post } else { RailingPartKind::Baluster };
        let named = PartAt { kind, name: p.name.clone(), index };
        // Whether it could come out through a sloped rail over it.
        let through =
            rail(&p.top).is_some_and(|r| past.is_none() && high - z > 0.5 && (high - low > rail_depth(r) || across > r.width + 1e-6));
        stood.push(Stood { pi, p, family, c, u, bottom, up, named, through, stand });
    }
    // How high the shortest of each part's balusters is that grow at their foot: their family is built so high, and the others
    // are that with a longer foot.
    let mut short: std::collections::BTreeMap<usize, Option<f64>> = std::collections::BTreeMap::new();
    for (pi, p) in posts.iter().enumerate().filter(|(_, p)| p.kind == PostKind::Baluster && p.grows == Grows::Bottom) {
        let Some(f) = &p.family else { continue };
        let mut all: Vec<f64> = stood.iter().filter(|x| x.pi == pi).map(|x| x.up - x.bottom).collect();
        all.sort_by(f64::total_cmp);
        all.dedup_by(|a, b| (*a - *b).abs() < 0.1);
        short.insert(pi, uprights::shortest(m, f, &all));
    }
    for Stood { pi, p, family, c, u, bottom, up, named, through, stand } in stood {
        let (place, added, gone) = (stand.place, stand.added, stand.gone);
        if let Some(f) = family {
            heights.insert((pi, ((up - bottom) * 10.0).round() as i64));
            let forms = if heights.len() > uprights::MAX_HEIGHTS || triangles > uprights::MAX_TRIANGLES {
                Vec::new()
            } else {
                // Flipped, turned half round, so its left is on the other side.
                let (foot, along) = ([c.0, c.1, bottom], if flip { u * -1.0 } else { u });
                match short.get(&pi).copied().flatten() {
                    Some(short) => uprights::stand_grown(m, f, foot, along, up - bottom, short),
                    None => uprights::stand(m, f, foot, along, up - bottom),
                }
            };
            fit.count(&forms, up - bottom);
            if through && !forms.is_empty() {
                fit.through += 1;
            }
            if !forms.is_empty() {
                for (upright, material) in forms {
                    triangles += upright.count();
                    out.push(Part { added, gone, ..upright_part(upright, material, &p.material, Which::Post(pi), &named, place) });
                }
                continue;
            }
        }
        let piece = plain_upright(p, c, u, bottom, up);
        let own = p.material.clone();
        out.push(Part { piece, material: own.clone(), which: Which::Post(pi), at: named, place, added, gone, bracket: false, own });
    }
    if let Some(pn) = &panel {
        let rise = match rail(&pn.top) {
            Some(r) => r.height - rail_depth(r) - pn.top_gap,
            None => top - pn.top_gap,
        };
        // In from each post's face; its bottom over what the railing stands on (a stair's nosings, a landing), not over the rail's line, which may
        // run higher where it joins two heights.
        let floor = nosing_line(&line, &stretches);
        for (bay, &(s0, s1)) in bays.iter().enumerate() {
            let (a, b) = if posted {
                (s0 + post_half(s0) + pn.side_gap, s1 - post_half(s1) - pn.side_gap)
            } else {
                (s0 + pn.side_gap, s1 - pn.side_gap)
            };
            if b - a < 1.0 || rise - pn.bottom < 1.0 {
                continue;
            }
            // Cut where the rail's line bends and where the floor's does.
            let mut cuts: Vec<f64> = vec![a, b];
            cuts.extend(line.at.iter().copied().filter(|s| *s > a + 1e-6 && *s < b - 1e-6));
            cuts.extend(stretches.iter().flat_map(|x| [x.from, x.to]).filter(|s| *s > a + 1e-6 && *s < b - 1e-6));
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-3);
            for w in cuts.windows(2) {
                let &[sp, sq] = w else { continue };
                let (Some((p, zp, _)), Some((q, zq, _))) = (line.point(sp), line.point(sq)) else { continue };
                let len = p.dist(q);
                if len < 1e-6 {
                    continue;
                }
                let u = (q - p) * (1.0 / len);
                let (n, off) = (u.perp() * (pn.thickness / 2.0), u.perp() * pn.offset);
                let g = u * ((zq - zp) / len);
                let base = zp - g.dot(p);
                let ring = vec![p + off - n, q + off - n, q + off + n, p + off + n];
                // Each end as the stretch between them has it: where a landing meets a step, the step's height on the step's side.
                let near = ((sq - sp) / 2.0).min(0.01);
                let (fp, fq) = (floor(sp + near).unwrap_or(zp), floor(sq - near).unwrap_or(zq));
                let fg = u * ((fq - fp) / len);
                let bottom = Plane { z: fp - fg.dot(p) + pn.bottom, g: fg };
                let sheet = (ring, bottom, Plane { z: base + rise, g });
                let piece = match &pn.mesh {
                    Some(mesh) => Piece::Mesh { wires: mesh::wires(mesh, [p + off, q + off], sp - a, &sheet), sheet },
                    None => Piece::Prism(sheet.0, sheet.1, sheet.2),
                };
                out.push(Part {
                    piece,
                    material: pn.material.clone(),
                    which: Which::Panel,
                    at: PartAt { kind: RailingPartKind::Panel, name: String::new(), index: bay },
                    place: hand::place(&stretches, len, (s0 + s1) / 2.0),
                    added: None,
                    gone: false,
                    bracket: false,
                    own: pn.material.clone(),
                });
            }
        }
    }
    (out, fit)
}

/// A post or a baluster where it stands: which part it is, the family it has there, its place, the way the railing goes, its
/// bottom and top, and whether it could come out through a sloped rail.
struct Stood<'a> {
    pi: usize,
    p: &'a PostPart,
    family: Option<&'a RailProfile>,
    c: P2,
    u: P2,
    bottom: f64,
    up: f64,
    named: PartAt,
    through: bool,
    stand: hand::Stand,
}

/// Rails' lines, each point with the height of what it runs along; and how high the highest is at each post one ends in.
type Ended = (Vec<Vec<(P2, f64)>>, Vec<(f64, f64)>);

/// The lines of rails that end in their posts, each with the heights of what it runs along, and how high the highest is at
/// each post one ends in: `line` cut at each of `posts` (its place, and how deep half of it is) where it turns or steps
/// inside the post, each piece run on straight to the post's middle; and at a step with no post.
fn ended_at_posts(line: &Line, posts: &[(f64, f64)]) -> Ended {
    let len = line.length();
    let pts: Vec<(f64, P2, f64)> = line.at.iter().zip(&line.pts).map(|(s, (p, z))| (*s, *p, *z)).collect();
    // Each cut: the post's middle if one is there, and the first and the last point of the line in it.
    let mut cuts: Vec<(Option<f64>, usize, usize)> = Vec::new();
    for (i, w) in pts.windows(3).enumerate() {
        let &[a, b, c] = w else { continue };
        let slope = |p: (f64, P2, f64), q: (f64, P2, f64)| (q.2 - p.2) / (q.0 - p.0).max(1e-9);
        let step = |p: (f64, P2, f64), q: (f64, P2, f64)| q.0 - p.0 <= 1.0 + 1e-9 && (q.2 - p.2).abs() > 1.0;
        let turns = (b.1 - a.1).unit().dot((c.1 - b.1).unit()) < 0.9998;
        if !turns && !step(a, b) && !step(b, c) && (slope(a, b) - slope(b, c)).abs() < 0.01 {
            continue;
        }
        let post = posts
            .iter()
            // One whose slope changes just before the post (a landing's edge) still runs straight on into it.
            .filter(|(s, half)| *s > 1.0 && *s < len - 1.0 && (s - b.0).abs() <= if turns { half + 2.0 } else { 2.0 * half + 2.0 })
            .min_by(|x, y| (x.0 - b.0).abs().total_cmp(&(y.0 - b.0).abs()))
            .map(|(s, _)| *s);
        match cuts.last_mut() {
            Some((Some(s), _, last)) if post.is_some_and(|p| (p - *s).abs() < 1.0) => *last = i + 1,
            _ if post.is_some() => cuts.push((post, i + 1, i + 1)),
            _ if step(b, c) => cuts.push((None, i + 1, i + 2)),
            _ => {}
        }
    }
    let mut ends: Vec<(f64, f64)> =
        posts.iter().filter_map(|(s, _)| (*s <= 1.0 || *s >= len - 1.0).then(|| line.point(*s)).flatten().map(|q| (*s, q.1))).collect();
    // A piece with its end `s` along, cut there or run on straight; `from` its start, else its end.
    let to = |mut piece: Vec<(f64, P2, f64)>, s: f64, from: bool| -> Vec<(f64, P2, f64)> {
        if from {
            piece.reverse();
        }
        let sign = if from { -1.0 } else { 1.0 };
        while piece.len() > 2 && piece.iter().rev().nth(1).is_some_and(|q| (q.0 - s) * sign >= -5.0) {
            piece.pop();
        }
        if let [.., a, b] = piece.as_mut_slice()
            && (b.0 - a.0).abs() > 1e-9
        {
            let k = (s - a.0) / (b.0 - a.0);
            *b = (s, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k);
        }
        if from {
            piece.reverse();
        }
        piece
    };
    let mut out = Vec::new();
    let (mut from, mut start) = (0usize, None);
    for (post, first, last) in cuts.into_iter().chain([(None, pts.len().saturating_sub(1), pts.len())]) {
        let mut piece = pts.get(from..=first).map(<[_]>::to_vec).unwrap_or_default();
        if let Some(s) = start {
            piece = to(piece, s, true);
        }
        if let Some(s) = post {
            piece = to(piece, s, false);
        }
        if let (Some(a), Some(b)) = (piece.first(), piece.last())
            && b.0 - a.0 > 1.0
        {
            ends.extend(start.map(|s| (s, a.2)));
            ends.extend(post.map(|s| (s, b.2)));
            out.push(piece.into_iter().map(|(_, p, z)| (p, z)).collect());
        }
        (from, start) = (last, post);
    }
    (out, ends)
}

/// The height of what a railing stands on `s` along `line`: a stair's nosing line, a landing's top; the railing's line
/// where it stands on nothing it knows.
fn nosing_line<'a>(line: &'a Line, stretches: &'a [Stretch]) -> impl Fn(f64) -> Option<f64> + 'a {
    move |s: f64| {
        let i = stretches.iter().position(|x| s >= x.from - 1e-6 && s <= x.to + 1e-6)?;
        let x = stretches.get(i)?;
        match x.under? {
            Under::Step(..) => {
                let (za, zb) = nosed(stretches, i);
                let k = if x.to - x.from > 1e-9 { ((s - x.from) / (x.to - x.from)).clamp(0.0, 1.0) } else { 0.0 };
                Some(za + (zb - za) * k)
            }
            Under::Landing(..) => Some(x.z),
            Under::Ground(_) => line.point(s).map(|(_, z, _)| z),
        }
    }
}

/// Where along `line` post `p` (`depth` along it) stands: at the line's ends; at its corners; where each landing starts,
/// turns and ends, all of these but the `taken`, which other kinds of post have; on the first and last step of each flight; on every so many steps, counted again from each post; and
/// between, where the line is not on steps lined up with, at most its spacing apart. Two closer than the post is deep
/// are one. `others`: where posts of other kinds stand already and how near one of `p` may be to each, which it counts and spaces from.
fn post_places(
    p: &PostPart,
    depth: f64,
    line: &Line,
    stations: &[f64],
    stretches: &[Stretch],
    (taken, others): (&[PostStand], &[(f64, f64)]),
) -> Vec<f64> {
    let len = line.length();
    let half = depth / 2.0;
    let over = |s: f64| stretches.iter().find(|x| s >= x.from - 1e-6 && s <= x.to + 1e-6);
    let mut fixed: Vec<f64> = Vec::new();
    let has = |x: PostStand| {
        let skipped = match x {
            PostStand::Start | PostStand::End => p.skip_ends,
            PostStand::Landings => p.skip_landings,
            PostStand::Corners => false,
        };
        !skipped && !taken.contains(&x)
    };
    fixed.extend([(PostStand::Start, 0.0), (PostStand::End, len)].into_iter().filter(|(x, _)| has(*x)).map(|(_, s)| s));
    for &c in stations.iter().filter(|c| **c > 1e-6 && **c < len - 1e-6) {
        match over(c) {
            Some(x) if x.landing() && !has(PostStand::Landings) => {}
            Some(x) if x.step() => {}
            Some(x) if !x.landing() && !has(PostStand::Corners) => {}
            None if !has(PostStand::Corners) => {}
            _ => fixed.push(c),
        }
    }
    if has(PostStand::Landings) {
        for x in stretches.iter().filter(|x| x.landing()) {
            if x.to - x.from <= 2.0 * depth + 20.0 {
                // Too short for one at each end: one, at its corner if it turns there (an inside corner), else its middle.
                let corner = stations.iter().copied().find(|c| *c > x.from && *c < x.to);
                fixed.push(corner.unwrap_or((x.from + x.to) / 2.0));
            } else {
                // A corner that near has the post: it stands under the rail's own turn.
                let corner = |s: f64| stations.iter().any(|c| *c > 1e-6 && *c < len - 1e-6 && (c - s).abs() < depth.max(1.0));
                fixed.extend([x.from + half, x.to - half].into_iter().filter(|s| !corner(*s)));
            }
        }
    }
    // The flights: their steps' middles, in order along the line, each flight's apart.
    let mut flights: Vec<Vec<f64>> = Vec::new();
    for (i, x) in stretches.iter().enumerate() {
        if !x.step() {
            continue;
        }
        let mid = (x.from + x.to) / 2.0;
        let joined = i.checked_sub(1).and_then(|j| stretches.get(j)).is_some_and(|y| y.step() && (y.to - x.from).abs() < 1e-3);
        match flights.last_mut() {
            Some(f) if joined => f.push(mid),
            _ => flights.push(vec![mid]),
        }
    }
    if p.flight_ends {
        for f in &flights {
            fixed.extend(f.first());
            fixed.extend(f.last());
        }
    }
    let clear = |s: &f64| others.iter().all(|(at, near)| (at - s).abs() >= near.max(1.0));
    fixed.retain(clear);
    fixed.sort_by(f64::total_cmp);
    fixed.dedup_by(|a, b| (*a - *b).abs() < depth.max(1.0));
    fixed.extend(others.iter().map(|x| x.0));
    fixed.sort_by(f64::total_cmp);
    let mut here = fixed.clone();
    if p.steps > 0 {
        // Counted from each post: a post on the step that is the so-manyth since the last.
        let mut k = 0;
        let mut count = 0;
        for &s in flights.iter().flatten() {
            let mut on_post = false;
            while let Some(&f) = fixed.get(k) {
                if f > s + half.max(1.0) {
                    break;
                }
                on_post |= (f - s).abs() <= half.max(1.0);
                count = 0;
                k += 1;
            }
            if on_post {
                continue;
            }
            count += 1;
            if count == p.steps as usize {
                here.push(s);
                count = 0;
            }
        }
    }
    here.sort_by(f64::total_cmp);
    // Those of other kinds stay, to space from.
    let other = |s: f64| others.iter().any(|x| (x.0 - s).abs() < 1e-9);
    here.dedup_by(|a, b| (*a - *b).abs() < depth.max(1.0) && !other(*a) && !other(*b));
    // Between, at most their spacing apart: off steps the posts are lined up with.
    let mut filled = here.clone();
    for w in here.windows(2) {
        let &[a, b] = w else { continue };
        if p.steps > 0 && over((a + b) / 2.0).is_some_and(Stretch::step) {
            continue;
        }
        filled.extend(inside(a, b, p.spacing));
    }
    filled.sort_by(f64::total_cmp);
    filled.into_iter().filter(|s| *s >= -1e-6 && *s <= len + 1e-6 && clear(s)).collect()
}

/// A host a railing's heights follow: a stair (its flights' runs, its landings and winders, and how high a riser is), a
/// ramp (its walk line and half its width), or a surface (a floor's, a roof's or a toposolid's top, as the 3D view has
/// it).
enum Host {
    /// `floors`: which of its pads are the floors its storeys meet at.
    Stair {
        runs: Vec<crate::stairs::Run>,
        pads: Vec<crate::stairs::Pad>,
        floors: Vec<usize>,
        rise: f64,
    },
    Ramp(Vec<(P2, f64)>, f64),
    Surface(Vec<crate::view3d::Solid>),
}

/// How near the walk line, past half a stair's width, a point is still over it.
const NEAR: f64 = 1.0;
/// How far outside a landing or a winder a point is still taken as on it: a curved flight's railing, whose line cuts
/// each tread's arc short.
const NEAR_PAD: f64 = 60.0;

impl Host {
    /// Host `g`, of what lies near `plan`; of a stair, its storey on level `storey`, or all it has.
    fn of(m: &Model, g: Guid, plan: &[P2], storey: Option<Guid>) -> Option<Host> {
        let e = m.elements.get(g)?;
        match e {
            Element::Stair(st) => {
                let (l, floors) = crate::stairs::with_floors(m, st, storey)?;
                Some(Host::Stair { runs: l.runs, pads: l.pads, floors, rise: m.flight(st).1 })
            }
            Element::Ramp(_) => {
                let l = crate::stairs::layout(m, e)?;
                Some(Host::Ramp(l.walk, l.width / 2.0))
            }
            Element::Floor(_) | Element::Roof(_) | Element::Toposolid(_) => {
                let id = m.elements.id(g)?;
                let (lo, hi) = plan.iter().fold((P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN)), |(lo, hi), p| {
                    (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)))
                });
                Some(Host::Surface(crate::view3d::top_solids(m, id, (lo, hi))))
            }
            _ => None,
        }
    }

    /// Where on walk line `walk` `p` is nearest, how far from it, and its height there.
    fn on_walk(walk: &[(P2, f64)], p: P2) -> Option<(f64, f64)> {
        walk.windows(2)
            .filter_map(|w| {
                let (&(a, za), &(b, zb)) = (w.first()?, w.get(1)?);
                let k = geom::param_on_segment(p, a, b);
                Some((p.dist(a + (b - a) * k), za + (zb - za) * k))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
    }

    /// Where `p` is over each run of a stair's steps: how far along it from its first riser, which run it is, and the run.
    fn on_runs(runs: &[crate::stairs::Run], p: P2) -> impl Iterator<Item = (f64, usize, &crate::stairs::Run)> {
        runs.iter().enumerate().filter_map(move |(i, r)| {
            let (a, c) = ((p - r.start).dot(r.u), (p - r.start).dot(r.u.perp()));
            (a >= -1e-6 && a <= r.length + 1e-6 && c.abs() <= r.width / 2.0 + NEAR && r.risers > 1).then_some((a, i, r))
        })
    }

    /// What of it is under `p` (it being host `i`), how high its top is there, and for a step how high a riser is: a
    /// run's tread, a winder, a landing; a ramp's slope; a surface's top. Where a stair passes over itself, a spiral past a full
    /// turn or flights one over another, what is within two risers of being as near to `by` high as any.
    fn under(&self, i: usize, p: P2, by: Option<f64>) -> Option<(Under, f64, f64)> {
        match self {
            Host::Stair { runs, pads, floors, rise } => {
                let steps = Host::on_runs(runs, p).map(|(a, ri, r)| {
                    let each = (r.z.1 - r.z.0) / f64::from(r.risers);
                    let going = r.going();
                    let k = if going > 0.0 { (a / going).floor().clamp(0.0, f64::from(r.risers - 2)) } else { 0.0 };
                    (Under::Step(i, ri, k as usize), (r.z.0 + each * (k + 1.0)).min(r.z.1), each)
                });
                // A landing flat; a winder (a spiral's step, a curved flight's) a step of its own. Past its flights,
                // landings and winders (before its foot, past its top) it is no host: what is there is.
                let off = |q: &crate::stairs::Pad| if geom::contains(&q.ring, p) { 0.0 } else { edge_distance(&q.ring, p).max(1e-9) };
                // A floor over the stair's foot is not what a railing beginning there stands on.
                let far = |j: usize, z: f64| floors.contains(&j) && by.is_none_or(|by| (z - by).abs() > TURN);
                let mut near: Vec<(f64, usize, &crate::stairs::Pad)> =
                    pads.iter().enumerate().map(|(j, q)| (off(q), j, q)).filter(|x| x.0 <= NEAR_PAD && !far(x.1, x.2.z)).collect();
                near.sort_by(|x, y| x.0.total_cmp(&y.0));
                let on = |(_, j, q): (f64, usize, &crate::stairs::Pad)| {
                    if q.tread { (Under::Step(i, runs.len() + j, 0), q.z, *rise) } else { (Under::Landing(i, j), q.z, 0.0) }
                };
                let all: Vec<(Under, f64, f64)> = steps.chain(near.into_iter().map(on)).collect();
                // A railing begins on the lowest turn there.
                let by = by.unwrap_or(f64::MIN);
                let by = all.iter().map(|x| x.1).fold(f64::MAX, f64::min).max(by);
                let nearest = all.iter().map(|x| (x.1 - by).abs()).fold(f64::MAX, f64::min);
                all.into_iter().find(|x| (x.1 - by).abs() <= nearest + 2.0 * rise)
            }
            Host::Ramp(walk, half) => {
                let (d, z) = Host::on_walk(walk, p)?;
                (d <= half + NEAR).then_some((Under::Ground(i), z, 0.0))
            }
            Host::Surface(solids) => surface(solids, p).map(|z| (Under::Ground(i), z, 0.0)),
        }
    }

    /// How steep its steepest flight is, rise over going: 0 but for a stair.
    fn pitch(&self) -> f64 {
        let Host::Stair { runs, .. } = self else { return 0.0 };
        runs.iter()
            .filter(|r| r.risers > 1 && r.going() > 0.0)
            .map(|r| (r.z.1 - r.z.0) / f64::from(r.risers) / r.going())
            .fold(0.0, f64::max)
    }
}

/// Which of a rail's centre lines `pieces` passes nearest to `p` in plan.
fn nearest_piece(pieces: &[Vec<P3>], p: P2, by: f64) -> Option<usize> {
    let far = |path: &Vec<P3>| apart(path, p, by);
    pieces.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(k, _)| k)
}

/// How far `p` is from the edge of `ring`.
fn edge_distance(ring: &[P2], p: P2) -> f64 {
    (0..ring.len()).filter_map(|k| Some(geom::dist_to_segment(p, *ring.get(k)?, *ring.get((k + 1) % ring.len())?))).fold(f64::MAX, f64::min)
}

/// The highest top of `solids` over `p`, or within 2 mm of it (a railing along a floor's edge).
fn surface(solids: &[crate::view3d::Solid], p: P2) -> Option<f64> {
    let at = |q: P2| solids.iter().filter(|s| s.over(q)).map(|s| s.z_at(q).1).reduce(f64::max);
    at(p).or_else(|| [P2(2.0, 0.0), P2(-2.0, 0.0), P2(0.0, 2.0), P2(0.0, -2.0)].into_iter().find_map(|d| at(p + d)))
}

/// A point of a line: where it is in plan, its height, and whether it is a corner of the line's own.
type Point = (P2, f64, bool);

/// A run-on walked into the lower side: the points it raises and to what, and the point where it meets the line there,
/// with the place it goes in.
type Walked = (Vec<(usize, f64)>, Option<(usize, Point)>);

/// How far apart in plan the two points of a jump in a line's heights are: one each side of where it steps.
const JUMP: f64 = 0.5;

/// `line` with each jump (heights changing faster than twice the steepest flight between two points) joined as a railing
/// is built: the higher side's line run on at its own slope into the lower side until it meets the line there, every
/// point it passes raised to it, as long as it stays within `extra` over it; where that side does not slope down into the
/// lower one, or it would rise more than `extra` over the line, a joining slope twice as steep as the steepest flight
/// instead.
fn envelope(mut line: Vec<Point>, steepest: f64, extra: f64) -> Vec<Point> {
    let n = line.len();
    let mut along = vec![0.0; n];
    for i in 1..n {
        along[i] = along[i - 1] + line[i].0.dist(line[i - 1].0);
    }
    let z: Vec<f64> = line.iter().map(|q| q.1).collect();
    // The jumps, found on the heights as the hosts give them: between `i` and `i + 1`.
    let jumps: Vec<usize> = (0..n.saturating_sub(1))
        .filter(|&i| {
            let run = along[i + 1] - along[i];
            run > 1e-6 && (z[i + 1] - z[i]).abs() > 2.0 * steepest * run + 1.0
        })
        .collect();
    let mut inserts: Vec<(usize, Point)> = Vec::new();
    for i in jumps {
        let up = z[i + 1] > z[i];
        // The higher side's point at the jump, the one past it on that side, and the way into the lower side.
        let (high, beyond) = if up { (i + 1, i + 2) } else { (i, i.wrapping_sub(1)) };
        let (Some(&zh), Some(&sh)) = (z.get(high), along.get(high)) else { continue };
        // How fast the higher line falls going into the lower side.
        let fall = match (z.get(beyond), along.get(beyond)) {
            (Some(&zb), Some(&sb)) if (sb - sh).abs() > 1e-6 => (zb - zh) / (sb - sh).abs(),
            _ => 0.0,
        };
        let step = (z[i + 1] - z[i]).abs();
        let going = step / steepest.max(1e-9);
        let reach = 1.5 * going;
        // Walked from the step into the lower side at `rate`: the points raised and where it meets the line there. The
        // higher line run on goes as far as it stays within `extra` of the line under it (over a flight beside it at an
        // inner corner, all the way, one straight line); a joining slope, within `reach`.
        let order: Vec<usize> = if up { (0..=i).rev().collect() } else { (i + 1..n).collect() };
        let walk = |(rate, own): (f64, bool)| -> Option<Walked> {
            let mut raised = Vec::new();
            let mut before: Option<usize> = None;
            for &j in &order {
                let away = (along[j] - sh).abs();
                let e = zh - rate * away;
                if e > z[j] + 1e-9 {
                    if if own { e - z[j] > extra + 1e-6 } else { away > reach } {
                        return None;
                    }
                    raised.push((j, e));
                    before = Some(j);
                    continue;
                }
                let meet = before.map(|k| {
                    let (dj, dk) = (e - z[j], zh - rate * (along[k] - sh).abs() - z[k]);
                    let t = if (dk - dj).abs() > 1e-12 { -dj / (dk - dj) } else { 0.0 };
                    let (pj, pk) = (line[j].0, line[k].0);
                    (j.max(k), (pj + (pk - pj) * t, z[j] + (z[k] - z[j]) * t, false))
                });
                return Some((raised, meet));
            }
            Some((raised, None))
        };
        // The higher line run on at its own slope where the step is at most `extra`; else (or where it never meets the
        // lower line near, an inner corner's flight running beside it) joining slopes steeper and steeper.
        let run_on = (fall > 1e-3 && step <= extra + 1e-6).then_some((fall, true));
        let found = run_on.into_iter().chain([2.0, 3.0, 5.0, 8.0].map(|k| (k * steepest, false))).find_map(walk);
        if let Some((raised, meet)) = found {
            for (j, e) in raised {
                if let Some(q) = line.get_mut(j) {
                    q.1 = q.1.max(e);
                }
            }
            inserts.extend(meet);
        }
    }
    // The meeting points, each between the two points it lies between.
    inserts.sort_by_key(|q| std::cmp::Reverse(q.0));
    for (at, point) in inserts {
        line.insert(at.min(line.len()), point);
    }
    line
}

/// `line` with each jump (two points [`JUMP`] apart in plan, at different heights) moved `overhang` into the lower side,
/// the higher side's height held over that stretch: the higher part runs on over the lower, never the lower under the
/// higher.
fn upright(line: Vec<Point>, overhang: f64) -> Vec<Point> {
    let n = line.len();
    let mut along = vec![0.0; n];
    for i in 1..n {
        along[i] = along[i - 1] + line[i].0.dist(line[i - 1].0);
    }
    let total = along.last().copied().unwrap_or(0.0);
    // Each jump: where it moves to, the stretch the higher height holds over, and the two heights.
    let mut jumps: Vec<(f64, (f64, f64), f64, f64)> = Vec::new();
    for i in 1..n {
        let (q, p) = (&line[i - 1], &line[i]);
        if p.0.dist(q.0) <= 1.0 + 1e-9 && (p.1 - q.1).abs() > 1.0 {
            let mid = (along[i - 1] + along[i]) / 2.0;
            let at = if p.1 > q.1 { mid - overhang } else { mid + overhang };
            let at = at.clamp(JUMP, (total - JUMP).max(JUMP));
            let held = if at < mid { (at, mid) } else { (mid, at) };
            jumps.push((at, held, q.1, p.1));
        }
    }
    if jumps.is_empty() || overhang <= 0.0 {
        return line;
    }
    let point = |s: f64| -> (P2, P2) {
        let k = along.partition_point(|a| *a <= s).clamp(1, n.saturating_sub(1).max(1));
        let (Some(&(a, ..)), Some(&(b, ..))) = (line.get(k - 1), line.get(k)) else { return (P2(0.0, 0.0), P2(1.0, 0.0)) };
        let (sa, sb) = (along.get(k - 1).copied().unwrap_or(0.0), along.get(k).copied().unwrap_or(0.0));
        let t = if sb > sa { (s - sa) / (sb - sa) } else { 0.0 };
        (a + (b - a) * t, (b - a).unit())
    };
    let mut out: Vec<Point> = Vec::with_capacity(n + 2 * jumps.len());
    let mut next = jumps.iter().peekable();
    for (i, &(p, z, own)) in line.iter().enumerate() {
        let s = along[i];
        while let Some(&&(at, _, before, after)) = next.peek() {
            if at > s {
                break;
            }
            let (q, u) = point(at);
            out.push((q - u * (JUMP / 2.0), before, false));
            out.push((q + u * (JUMP / 2.0), after, false));
            next.next();
        }
        // Over the stretch the step moved across, the higher side's height.
        let z = jumps
            .iter()
            .fold(z, |z, &(_, (lo, hi), before, after)| if s > lo - 1e-9 && s < hi + 1e-9 { z.max(before.max(after)) } else { z });
        out.push((p, z, own));
    }
    out
}

/// A landing a rail crosses level: from and to how far along the line is as high as `z`, which is past the landing's end into
/// the upper flight as far as the rail's corner and its easing there need, so nowhere is it lower than the flight's line.
struct Level {
    from: f64,
    to: f64,
    z: f64,
}

/// How high the lowest rail is that takes type `t`'s level line over its landings: the one its posts and balusters go up to,
/// else its highest. What is under it (a bottom rail) keeps each landing's own height.
fn carried(rails: &[RailPart], posts: &[PostPart]) -> f64 {
    let named = |n: &String| rails.iter().find(|r| r.name == *n).map(|r| r.height);
    let tops = posts.iter().filter_map(|p| p.top.as_ref().and_then(named)).reduce(f64::min);
    tops.or_else(|| rails.iter().map(|r| r.height).reduce(f64::max)).unwrap_or(0.0)
}

/// How rail `r` makes its changes of slope where rails are joined by `transition`: where it doesn't say, curved if it is one of those raised over the
/// landings (`carried` high or more), else mitred.
fn fitting_of(transition: Transition, r: &RailPart, carried: f64) -> Fitting {
    match r.fitting {
        Fitting::Usual if transition == Transition::Raised && r.height >= carried && r.at_posts != AtPosts::Stops => Fitting::Eased,
        Fitting::Usual => Fitting::Mitred,
        own => own,
    }
}

/// The landings between flights, or before an upper one, that type `t`'s rails cross level at the upper flight's height;
/// and how far before each the drop to the lower flight stands, so the rail's corner and its turn down fit there. `corners`
/// are the line's turns in plan: how far along, and the tangent of half the turn (to the left over 0).
fn levels(m: &Model, t: &RailingType, stretches: &[Stretch], corners: &[(f64, f64)]) -> (Vec<Level>, f64) {
    let (mut rails, posts, _) = stack(&profiled(m, t).0);
    let carried = carried(&rails, &posts);
    rails.retain(|r| r.height >= carried && r.at_posts != AtPosts::Stops);
    // How much of a level stretch a rail takes past a corner: half its width, further where the corner turns to its side.
    // or as far as its cap over the post there reaches.
    let posted = posts.iter().any(|p| p.kind == PostKind::Post);
    let past = |r: &RailPart, tan: f64| {
        let cap = if posted && r.at_posts == AtPosts::Over { r.cap / 2.0 } else { 0.0 };
        ((r.width / 2.0 + r.corner) * tan.abs() + r.offset * tan).max(cap)
    };
    let most = |f: &dyn Fn(&RailPart) -> f64| rails.iter().map(f).fold(0.0, f64::max);
    let eased = |r: &RailPart| fitting_of(t.transition, r, carried) == Fitting::Eased;
    let mut out = Vec::new();
    let mut before = 0.0f64;
    let mut i = 0;
    while i < stretches.len() {
        let n = stretches.iter().skip(i).take_while(|x| x.landing()).count();
        let (Some(first), Some(last)) = (stretches.get(i), stretches.get(i + n.saturating_sub(1))) else { break };
        if n == 0 {
            i += 1;
            continue;
        }
        // The flights either side: how high the nosing line is where each meets the landing, how steep, and its stretch.
        let side = |j: Option<usize>, start: bool| {
            let j = j?;
            let x = stretches.get(j).filter(|x| x.step() && x.to - x.from > 1.0)?;
            let (a, b) = nosed(stretches, j);
            Some((if start { a } else { b }, (b - a).abs() / (x.to - x.from), x.to - x.from))
        };
        let (down, up) = (side(i.checked_sub(1), false), side(Some(i + n), true));
        i += n;
        let forward = match (down, up) {
            (Some(d), Some(u)) => u.0 >= d.0,
            (None, Some(_)) => true,
            _ => false,
        };
        let Some((z, slope, tread)) = (if forward { up } else { down }).filter(|s| s.0 > last.z + 1.0) else { continue };
        // The corner nearest the upper flight and the one nearest the lower, and how far each is from its flight.
        let on = |s: f64| s > first.from - 1.0 && s < last.to + 1.0;
        let here: Vec<(f64, f64)> = corners.iter().copied().filter(|c| on(c.0)).collect();
        let (start, end) = (here.first().map(|c| (c.0 - first.from, c.1)), here.last().map(|c| (last.to - c.0, c.1)));
        let (upper, lower) = if forward { (end, start) } else { (start, end) };
        let need = |corner: Option<(f64, f64)>, of: &dyn Fn(&RailPart) -> f64| {
            corner.map_or(0.0, |(room, tan)| most(&|r| past(r, tan) + of(r)) - room.max(0.0)).max(0.0)
        };
        let half = (slope.atan() / 2.0).tan();
        // The rail's middle bends nearer to the corner than its top does, by half its depth.
        let middle = |r: &RailPart| rail_depth(r) / 2.0;
        let on_flight = need(upper, &|r| (if eased(r) { path::fittings(r).0 } else { r.bend } + middle(r)) * half).min(tread / 2.0);
        before = before.max(need(lower, &|r| if eased(r) { path::fittings(r).1 } else { r.bend } + middle(r)));
        let (from, to) = if forward { (first.from, last.to + on_flight) } else { (first.from - on_flight, last.to) };
        out.push(Level { from, to, z: z + slope * on_flight });
    }
    (out, before)
}

/// The hosts a railing's heights follow: its stair or ramp first, then its `hosts`.
pub fn hosts(rl: &Railing) -> Vec<Guid> {
    rl.host.into_iter().chain(rl.hosts.iter().copied()).collect()
}

/// `line`, the line [`follow`] gives railing `rl` along `plan` as type `t` joins it, each landing joined by hand as `rl` says.
pub fn by_hand(
    m: &Model,
    rl: &Railing,
    plan: &[P2],
    t: &RailingType,
    line: Vec<(P2, f64)>,
    follow: impl Fn(&RailingType) -> Vec<(P2, f64)>,
) -> Vec<(P2, f64)> {
    if rl.junctions.is_empty() {
        return line;
    }
    let len = plan.windows(2).filter_map(|w| Some(w.first()?.dist(*w.get(1)?))).sum();
    let stretches = Ground::of(m, &hosts(rl), plan, rl.base_offset, rl.storey).stretches(plan);
    type Way = (Option<Transition>, Option<Fitting>);
    // Each way of joining once, however many landings are joined so.
    let mut made: Vec<(Way, Vec<(P2, f64)>)> = Vec::new();
    junction::zones(&rl.junctions, &stretches, len).iter().fold(line, |line, z| {
        let way = (z.by.transition, z.by.fitting);
        if !made.iter().any(|(k, _)| *k == way) {
            made.push((way, follow(&junction::joined(t, z.by))));
        }
        match made.iter().find(|(k, _)| *k == way) {
            Some((_, other)) => junction::spliced(&line, other, z.from, z.to),
            None => line,
        }
    })
}

/// `plan`, its points given the heights of `hosts` under them (the first over each), `lift` above, as railing type `t`
/// makes its line: a stair's steps by their nosing line, each landing level, the ground's own heights looked up every
/// [`FINE`] along it (where over none, the height it had last, the first it has, or `fallback` over none at all); where
/// the heights jump (a flight a riser over the landing before it), joined as the type's `transition` says
/// ([`envelope`], [`upright`]), or level over a landing ([`levels`]); and a point kept only where the heights bend ([`straighten`] within half a millimetre).
pub fn follow(m: &Model, rl: &Railing, plan: &[P2], fallback: f64, t: &RailingType) -> Vec<(P2, f64)> {
    let ground = Ground::of(m, &hosts(rl), plan, rl.base_offset, rl.storey);
    let stretches = ground.stretches(plan);
    // How far along each of the line's own points is.
    let mut own: Vec<(f64, P2)> = Vec::with_capacity(plan.len());
    let mut s = 0.0;
    for (i, p) in plan.iter().enumerate() {
        if let Some(q) = i.checked_sub(1).and_then(|j| plan.get(j)) {
            s += q.dist(*p);
        }
        own.push((s, *p));
    }
    let total = s;
    let at = |s: f64| -> P2 {
        let k = own.partition_point(|(a, _)| *a <= s).clamp(1, own.len().saturating_sub(1).max(1));
        match (own.get(k - 1), own.get(k)) {
            (Some(&(sa, a)), Some(&(sb, b))) if sb - sa > 1e-12 => a + (b - a) * ((s - sa) / (sb - sa)).clamp(0.0, 1.0),
            (Some(&(_, a)), _) => a,
            _ => P2(0.0, 0.0),
        }
    };
    let step = FINE.max(total / MAX_SAMPLES as f64);
    // Each stretch's points: its ends, the line's own corners on it, and on the ground, every so far.
    let first = stretches.iter().find(|x| x.under.is_some()).map_or(fallback, |x| x.z);
    let mut line: Vec<Point> = Vec::with_capacity(plan.len() + 4 * stretches.len());
    let mut held = first;
    let push = |line: &mut Vec<Point>, s: f64, z: f64, corner: bool| {
        let p = at(s);
        if let Some(last) = line.last_mut()
            && last.0.dist(p) < 1e-6
            && (last.1 - z).abs() < 1e-6
        {
            last.2 |= corner;
            return;
        }
        line.push((p, z, corner));
    };
    if stretches.is_empty() {
        return plan.iter().map(|p| (*p, fallback)).collect();
    }
    let (levels, before) = if t.transition == Transition::Raised {
        let turns: Vec<(f64, f64)> = own
            .windows(3)
            .filter_map(|w| {
                let &[(_, a), (s, b), (_, c)] = w else { return None };
                let (u, v) = ((b - a).unit(), (c - b).unit());
                (u.dot(v) < CORNER.to_radians().cos()).then(|| (s, (u.cross(v).atan2(u.dot(v)) / 2.0).tan().clamp(-10.0, 10.0)))
            })
            .collect();
        levels(m, t, &stretches, &turns)
    } else {
        (Vec::new(), t.extension.max(0.0))
    };
    // Level over a landing, never lower than what is under it.
    let raised = |s: f64, z: f64| levels.iter().filter(|l| s > l.from - 1e-6 && s < l.to + 1e-6).fold(z, |z, l| z.max(l.z));
    for (i, x) in stretches.iter().enumerate() {
        let corners: Vec<f64> = own.iter().map(|(s, _)| *s).filter(|s| *s > x.from + 1e-6 && *s < x.to - 1e-6).collect();
        // Each side of where two stretches meet at different heights, a point JUMP apart.
        let (from, to) =
            (if i == 0 { x.from } else { x.from + JUMP / 2.0 }, if i + 1 == stretches.len() { x.to } else { x.to - JUMP / 2.0 });
        let z_at: Box<dyn Fn(f64) -> f64> = match x.under {
            Some(Under::Step(..)) => {
                let (za, zb) = nosed(&stretches, i);
                let (a, b) = (x.from, x.to);
                Box::new(move |s: f64| if b - a > 1e-9 { za + (zb - za) * ((s - a) / (b - a)).clamp(0.0, 1.0) } else { za })
            }
            Some(Under::Landing(..)) => {
                let z = x.z;
                Box::new(move |_| z)
            }
            Some(Under::Ground(_)) => {
                let (h, g) = (held, &ground);
                Box::new(move |s: f64| g.under(at(s), Some(h)).map_or(h, |(_, z, _)| z))
            }
            None => {
                let z = held;
                Box::new(move |_| z)
            }
        };
        let mut points: Vec<(f64, bool)> = vec![(from, own.iter().any(|(s, _)| (*s - x.from).abs() < 1e-6))];
        if matches!(x.under, Some(Under::Ground(_))) {
            let n = ((to - from) / step).ceil().max(1.0) as usize;
            points.extend((1..n).map(|k| (from + (to - from) * k as f64 / n as f64, false)));
        }
        points.extend(corners.into_iter().map(|s| (s, true)));
        points.extend(levels.iter().flat_map(|l| [l.from, l.to]).filter(|s| *s > from + 1e-6 && *s < to - 1e-6).map(|s| (s, false)));
        points.push((to, own.iter().any(|(s, _)| (*s - x.to).abs() < 1e-6)));
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (s, corner) in points {
            push(&mut line, s, raised(s, z_at(s)), corner);
        }
        if x.under.is_some() {
            held = z_at(to);
        }
    }
    // Where a flight begins a riser over the landing before it, the heights jump. Joined, the higher line runs on at its
    // own slope over the lower part until it meets that part's line (higher there than it need be, by at most the step);
    // a gooseneck or rails apart, it goes straight up or down.
    let steepest = match ground.pitch() {
        p if p > 0.0 => p,
        _ => stretches.iter().filter(|x| x.step() && x.to - x.from > 1.0).map(|x| x.rise / (x.to - x.from)).fold(0.0, f64::max),
    };
    if steepest > 0.0 && t.transition != Transition::Continuous {
        line = upright(line, before);
    } else if steepest > 0.0 {
        line = envelope(line, steepest, t.extra.max(0.0));
    }
    // Each part's line straight as it is: a point kept only where the heights bend.
    straighten(&line, 0.5)
}

/// `line` (each point with the least height it may have, and whether it is a corner of its own) made of straight
/// sections: from where each begins, the longest that stays no lower than the line and at most `extra` higher, as low
/// as it can be. A new one begins at its end, at each corner in plan, and after an upright step (two points within a
/// millimetre in plan), which stays as it is.
pub fn straighten(line: &[(P2, f64, bool)], extra: f64) -> Vec<(P2, f64)> {
    let n = line.len();
    let pts: Vec<(P2, f64)> = line.iter().map(|&(p, z, _)| (p, z)).collect();
    if n < 3 {
        return pts;
    }
    let mut at = vec![0.0; n];
    for i in 1..n {
        at[i] = at[i - 1] + pts[i].0.dist(pts[i - 1].0);
    }
    let upright = |i: usize| pts[i].0.dist(pts[i + 1].0) <= 1.0 + 1e-9 && (pts[i].1 - pts[i + 1].1).abs() > 1.0;
    let turns = |i: usize| {
        let (u, v) = ((pts[i].0 - pts[i - 1].0).unit(), (pts[i + 1].0 - pts[i].0).unit());
        i + 1 < n && u.dot(v) < 0.9998
    };
    let mut out = vec![pts[0]];
    let (mut start, mut zs) = (0usize, pts[0].1);
    while start < n - 1 {
        if upright(start) {
            start += 1;
            zs = pts[start].1;
            out.push(pts[start]);
            continue;
        }
        let (mut lo, mut hi) = (f64::MIN, f64::MAX);
        let (mut end, mut slope) = (start + 1, 0.0);
        for j in start + 1..n {
            if j > start + 1 && upright(j - 1) {
                break;
            }
            let ds = at[j] - at[start];
            if ds <= 1e-9 {
                continue;
            }
            let (nlo, nhi) = (lo.max((pts[j].1 - zs) / ds), hi.min((pts[j].1 + extra - zs) / ds));
            if nlo > nhi + 1e-9 && j > start + 1 {
                break;
            }
            (lo, hi, end, slope) = (nlo, nhi.max(nlo), j, nlo);
            if j + 1 < n && turns(j) {
                break;
            }
        }
        let z = zs + slope * (at[end] - at[start]);
        out.push((pts[end].0, z.max(pts[end].1)));
        start = end;
        zs = z.max(pts[end].1);
    }
    out
}

/// How far a handrail runs on past the top of its stair, at most, mm.
pub const MAX_RUN_ON: f64 = 3000.0;

/// How a handrail runs on by the project's building code, `ends` how it ends.
pub fn run_on_code(m: &Model, ends: RailEnd) -> RunOn {
    let code = m.rules::<crate::codes::handrails::HandrailRules>();
    RunOn { top: code.extension_top, bottom: code.extension_bottom_treads, ends }
}

/// How wide a bracket's arm is, how far it drops and how far it reaches, at most, mm.
const MAX_BRACKET: f64 = 1000.0;
/// The widest cap a rail has over a post, and the farthest a post runs past a rail that ends in it, mm.
const MAX_CAP: f64 = 1000.0;
const MAX_PAST: f64 = 2000.0;

fn number(what: &str, v: f64) -> Result<(), String> {
    if v.is_finite() && v.abs() <= crate::model::MAX_COORD { Ok(()) } else { Err(format!("{what}: {v} is not a usable number")) }
}

fn above_zero(what: &str, v: f64) -> Result<(), String> {
    number(what, v)?;
    if v > 0.0 { Ok(()) } else { Err(format!("{what} must be above zero, got {v}")) }
}

/// Whether railing type `n` holds together: its parts' sizes usable numbers, its rails named once each, what its posts,
/// balusters and panel stand on or go up to among its rails, and its materials the project's.
pub fn check_type(m: &Model, n: &str, t: &RailingType) -> Result<(), String> {
    let who = format!("railing type `{n}`");
    above_zero(&format!("{who} height"), t.height)?;
    if !(t.spacing == 0.0 || (50.0..=crate::model::MAX_COORD).contains(&t.spacing)) {
        return Err(format!("{who}: spacing {} mm; balusters stand 50 mm apart or more, or 0 for none", t.spacing));
    }
    let material = |what: &str, name: &str| {
        if name.is_empty() || m.materials.contains_key(name) {
            Ok(())
        } else {
            Err(format!("{who}: {what}'s material `{name}` isn't one of the project's"))
        }
    };
    for (k, v) in [("extra", t.extra), ("extension", t.extension)] {
        number(&format!("{who} {k}"), v)?;
        if v < 0.0 {
            return Err(format!("{who}: {k} {v} mm; it is 0 or more"));
        }
    }
    posts::check(&who, t)?;
    let mut names = std::collections::BTreeSet::new();
    for r in &t.rails {
        let what = format!("{who} rail `{}`", r.name);
        if r.name.trim().is_empty() || r.name.len() > crate::model::MAX_TEXT {
            return Err(format!("{who}: each rail has a name, up to {} characters", crate::model::MAX_TEXT));
        }
        if !names.insert(r.name.as_str()) {
            return Err(format!("{who}: two rails are named `{}`; name each once, as posts go up to them by name", r.name));
        }
        match &r.profile {
            Some(p) => {
                profile_section(m, p).map_err(|e| format!("{what}: {e}"))?;
            }
            None => above_zero(&format!("{what} width"), r.width)?,
        }
        number(&format!("{what} depth"), r.depth)?;
        if r.depth < 0.0 {
            return Err(format!("{what}: depth {} mm; 0 makes it as deep as it is wide", r.depth));
        }
        above_zero(&format!("{what} height"), r.height)?;
        for (k, v) in
            [("offset", r.offset), ("bend", r.bend), ("corner", r.corner), ("extend_start", r.extend_start), ("extend_end", r.extend_end)]
        {
            number(&format!("{what} {k}"), v)?;
        }
        if r.cap != 0.0 {
            if !(0.0..=MAX_CAP).contains(&r.cap) {
                return Err(format!("{what}: a cap is from the rail's width to {MAX_CAP} mm wide, or 0 for none"));
            }
            let width = r.profile.as_ref().and_then(|p| profile_section(m, p).ok()).map_or(r.width, |s| s.width);
            if r.cap < width {
                return Err(format!(
                    "{what}: a cap {} mm wide is narrower than the rail ({width} mm); make it wider, or 0 for none",
                    r.cap
                ));
            }
            if r.at_posts != AtPosts::Over {
                return Err(format!(
                    "{what}: only a rail that runs over the posts has a cap on them; leave `cap` out, or set `at_posts` to over"
                ));
            }
        }
        if r.extend_start < 0.0 || r.extend_end < 0.0 {
            return Err(format!("{what}: a rail runs on 0 mm or more past its ends"));
        }
        if let Some(x) = &r.run_on {
            if !(0.0..=MAX_RUN_ON).contains(&x.top) || !(0.0..=10.0).contains(&x.bottom) {
                return Err(format!("{what}: it runs on 0 to {MAX_RUN_ON} mm past the top of a stair, and 0 to 10 treads past its foot"));
            }
            match x.ends {
                RailEnd::Wall if r.bracket.as_ref().is_none_or(|b| b.to != BracketTo::Wall) => {
                    return Err(format!(
                        "{what}: it ends in the wall its brackets are on; give it a `bracket` to the wall, or end it another way"
                    ));
                }
                RailEnd::Guard if r.offset.abs() <= r.width => {
                    return Err(format!(
                        "{what}: it ends back in the guard it stands beside; give it an `offset` past its width, or end it another way"
                    ));
                }
                _ => {}
            }
        }
        if let Some(b) = &r.bracket {
            for (k, v) in [("width", b.width), ("drop", b.drop)] {
                if !(1.0..=MAX_BRACKET).contains(&v) {
                    return Err(format!("{what}: its bracket's `{k}` is from 1 to {MAX_BRACKET} mm, not {v}"));
                }
            }
            if !(0.0..=MAX_BRACKET).contains(&b.reach) || (b.to == BracketTo::Wall && b.reach < b.width) {
                return Err(format!(
                    "{what}: its bracket's `reach`, how far the wall is from the rail's middle, is up to {MAX_BRACKET} mm and more than the arm is wide"
                ));
            }
            if b.spacing != 0.0 && !(50.0..=crate::model::MAX_COORD).contains(&b.spacing) {
                return Err(format!("{what}: its brackets stand 50 mm apart or more, or 0 for one at each post"));
            }
            if b.spacing == 0.0 && (b.to == BracketTo::Wall || !t.posts.iter().any(|p| p.kind == PostKind::Post)) {
                return Err(format!("{what}: with no post to carry it, its brackets say how far apart they stand (`spacing`)"));
            }
            if r.at_posts == AtPosts::Stops {
                return Err(format!(
                    "{what}: a rail that stops at the posts is carried by them; take its bracket off, or set `at_posts` to beside"
                ));
            }
            material(&format!("{what} bracket"), &b.material)?;
        }
        material(&what, &r.material)?;
        check_values(m, &what, RailingPartKind::Rail.category(), &r.params, crate::model::Scope::Type)?;
    }
    let rail = |what: &str, name: &Option<String>| match name {
        Some(x) if !names.contains(x.as_str()) => Err(format!("{what}: there is no rail `{x}` in the type")),
        _ => Ok(()),
    };
    for p in &t.posts {
        let what = format!("{who} {} `{}`", if p.kind == PostKind::Post { "post" } else { "baluster" }, p.name);
        if p.family.is_none() {
            above_zero(&format!("{what} width"), p.width)?;
        }
        for f in p.families() {
            uprights::check(m, f).map_err(|e| format!("{what}: {e}"))?;
        }
        if p.kind == PostKind::Baluster && (p.start_family.is_some() || p.end_family.is_some()) {
            return Err(format!("{what}: only a post has a `start_family` or an `end_family`"));
        }
        if p.past.is_some_and(|v| !(0.0..=MAX_PAST).contains(&v) || p.kind == PostKind::Baluster) {
            return Err(format!("{what}: `past` is how far a post runs past the rails that end in it, 0 to {MAX_PAST} mm"));
        }
        if p.per_tread > 0 && (p.kind == PostKind::Post || p.single) {
            return Err(format!(
                "{what}: `per_tread` is for a row of balusters; a post stands on every so many `steps`, a `single` one alone"
            ));
        }
        if p.per_tread > MAX_PER_TREAD {
            return Err(format!("{what}: {} on each tread; at most {MAX_PER_TREAD}", p.per_tread));
        }
        number(&format!("{what} depth"), p.depth)?;
        for (k, v) in [("bottom_offset", p.bottom_offset), ("top_offset", p.top_offset), ("offset", p.offset), ("shift", p.shift)] {
            number(&format!("{what} {k}"), v)?;
        }
        match p.kind {
            PostKind::Post if !(p.spacing == 0.0 || (50.0..=crate::model::MAX_COORD).contains(&p.spacing)) => {
                return Err(format!("{what}: spacing {} mm; posts stand 50 mm apart or more, or 0 for ends and corners only", p.spacing));
            }
            PostKind::Baluster if !p.single && !(50.0..=crate::model::MAX_COORD).contains(&p.spacing) => {
                return Err(format!("{what}: spacing {} mm; balusters stand 50 mm apart or more", p.spacing));
            }
            PostKind::Post if p.bottom.is_some() => {
                return Err(format!("{what}: a post stands on the host; make it a baluster to stand it on a rail"));
            }
            _ => {}
        }
        rail(&what, &p.bottom)?;
        rail(&what, &p.top)?;
        material(&what, &p.material)?;
        let category = if p.kind == PostKind::Post { RailingPartKind::Post } else { RailingPartKind::Baluster }.category();
        check_values(m, &what, category, &p.params, crate::model::Scope::Type)?;
    }
    if let Some(pn) = &t.panel {
        let what = format!("{who} panel");
        above_zero(&format!("{what} thickness"), pn.thickness)?;
        for (k, v) in [("offset", pn.offset), ("bottom", pn.bottom), ("top_gap", pn.top_gap), ("side_gap", pn.side_gap)] {
            number(&format!("{what} {k}"), v)?;
        }
        if let Some(x) = &pn.mesh {
            mesh::check(&what, x)?;
        }
        rail(&what, &pn.top)?;
        material(&what, &pn.material)?;
        check_values(m, &what, RailingPartKind::Panel.category(), &pn.params, crate::model::Scope::Type)?;
    }
    Ok(())
}

/// Where along railing `rl` the point of its line nearest to `p` in plan is, a post to be added there.
pub fn place_near(m: &Model, rl: &Railing, p: P2) -> RailingPlace {
    let line = Line::new(crate::stairs::railing(m, rl));
    let plan: Vec<P2> = line.pts.iter().map(|(p, _)| *p).collect();
    let stretches = m.types.railing.get(&rl.type_name).map(|t| Ground::under_railing(m, rl, t, &plan).stretches(&plan)).unwrap_or_default();
    hand::place(&stretches, line.length(), line.nearest(p))
}

/// What a railing has by hand, apart from its type: parts changed, and landings joined.
#[derive(Clone, Copy, Default)]
pub struct Hand<'a> {
    pub parts: &'a [RailingPartEdit],
    pub junctions: &'a [crate::model::RailingJunction],
}

impl<'a> Hand<'a> {
    pub fn of(rl: &'a Railing) -> Hand<'a> {
        Hand { parts: &rl.parts, junctions: &rl.junctions }
    }
}

/// The landings railing `rl` crosses, each by which of its hosts it is on and which landing there, its middle along the
/// railing in plan, and how high it is; a turning landing under one flight's end is one.
pub fn landings(m: &Model, rl: &Railing) -> Vec<(usize, usize, P2, f64)> {
    let line = Line::new(crate::stairs::railing(m, rl));
    let plan: Vec<P2> = line.pts.iter().map(|(p, _)| *p).collect();
    let mut out: Vec<(usize, usize, P2, f64)> = Vec::new();
    let ground = Ground::of(m, &hosts(rl), &plan, rl.base_offset, rl.storey);
    for x in ground.stretches(&plan) {
        if let Some(Under::Landing(host, landing)) = x.under
            && !out.iter().any(|l| (l.0, l.1) == (host, landing))
            && let Some((p, z, _)) = line.point((x.from + x.to) / 2.0)
        {
            out.push((host, landing, p, ground.at(p, z).unwrap_or(z)));
        }
    }
    out
}

/// The most parts of one railing changed by hand.
pub const MAX_EDITS: usize = 4096;

/// Every part of railing `rl` as its type makes it, before its own changes but those to where its posts stand, a post taken out
/// among them ([`Part::gone`]).
pub fn made(m: &Model, rl: &Railing) -> Vec<Part> {
    let Some(t) = m.types.railing.get(&rl.type_name) else { return Vec::new() };
    let line = crate::stairs::railing(m, rl);
    let plan: Vec<P2> = line.iter().map(|(p, _)| *p).collect();
    let (t, sections) = profiled(m, t);
    build(m, &t, &sections, line, &Ground::under_railing(m, rl, &t, &plan), rl.flip, Hand::of(rl)).0
}

/// Gives each change of a file from before changes had places the place of the part its number named, its posts and balusters
/// laid out as they were then, by the type alone.
pub(crate) fn place_edits(m: &mut Model) {
    let bare = |rl: &Railing| rl.parts.iter().any(|e| e.place.is_none());
    let mut found: Vec<(crate::ids::Id, Vec<Option<RailingPlace>>)> = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Railing(rl) = e else { continue };
        if !bare(rl) {
            continue;
        }
        let made = made(m, &Railing { parts: Vec::new(), ..rl.clone() });
        found.push((*id, rl.parts.iter().map(|e| made.iter().find(|p| p.at == e.at).map(|p| p.place)).collect()));
    }
    for (id, places) in found {
        if let Some(Element::Railing(rl)) = m.elements.get_mut(id) {
            for (e, place) in rl.parts.iter_mut().zip(places) {
                e.place = e.place.or(place);
            }
        }
    }
}

/// The least two posts stand apart, whatever their size, and how far off a railing one may be asked for, mm.
const APART: f64 = 10.0;
const REACH: f64 = 1000.0;

/// How far `p` is from railing `rl`'s line in plan, refused past a metre, where a post added there would be nowhere near.
pub fn reach(m: &Model, rl: &Railing, p: P2) -> Result<(), String> {
    let line = Line::new(crate::stairs::railing(m, rl));
    let off = line.point(line.nearest(p)).map_or(f64::MAX, |(q, ..)| q.dist(p));
    if off <= REACH {
        return Ok(());
    }
    Err(format!("[{}, {}] is {off:.0} mm from the railing; give a point on it, or within {REACH} mm", p.0, p.1))
}

/// Why the posts the changes `edits` of railing `rl` put somewhere can't stand there: past its ends, or in another post.
pub fn check_posts(m: &Model, rl: &Railing, edits: &[usize]) -> Result<(), String> {
    let made = made(m, rl);
    let Some(t) = m.types.railing.get(&rl.type_name) else { return Ok(()) };
    let line = Line::new(crate::stairs::railing(m, rl));
    let plan: Vec<P2> = line.pts.iter().map(|(p, _)| *p).collect();
    let stretches = Ground::under_railing(m, rl, t, &plan).stretches(&plan);
    let len = line.length();
    let of = hand::edits_of(&rl.parts, &made);
    let posts = stack(t).1;
    // Each post there is: which, how far along it stands, how far it was asked for, and how deep it is.
    let mut seen = std::collections::BTreeSet::new();
    let stands: Vec<(&PartAt, f64, f64, f64)> = made
        .iter()
        .filter(|p| p.at.kind == RailingPartKind::Post && !p.gone && seen.insert(&p.at))
        .filter_map(|p| {
            let s = hand::station(&p.place, &stretches, len)?;
            let moved = of.get(&p.at).and_then(|k| rl.parts.get(*k)).map_or(0.0, |e| e.moved);
            // One added by hand has its place where it stands.
            let asked = if p.added.is_some() { s } else { s + moved };
            let deep = match p.which {
                Which::Post(pi) => posts.get(pi).map_or(0.0, |x| {
                    let shaped = x.family.as_ref().and_then(|f| uprights::size(m, f)).map(|(_, along)| along);
                    shaped.unwrap_or_else(|| section(x.shape, x.width, x.depth))
                }),
                _ => 0.0,
            };
            Some((&p.at, asked.clamp(0.0, len), asked, deep))
        })
        .collect();
    for (at, s, asked, deep) in &stands {
        if !of.get(*at).is_some_and(|k| edits.contains(k)) {
            continue;
        }
        if *asked < -0.5 || *asked > len + 0.5 {
            return Err(format!("{} would stand {asked:.0} mm along a railing {len:.0} mm long; move it less", named(at)));
        }
        let near =
            stands.iter().filter(|(other, ..)| other != at).find(|(_, x, _, d)| (x - s).abs() < ((deep + d) / 2.0).max(APART) - 0.01);
        if let Some((other, x, ..)) = near {
            return Err(format!(
                "{} would stand in {}, {:.0} mm from its middle; move it further, or leave the other one out",
                named(at),
                named(other),
                (x - s).abs()
            ));
        }
    }
    Ok(())
}

/// The railings of `m` whose own path was redrawn since `before`, each with what a hand changed on its plain line kept where it
/// stood, not as far from the railing's start: a path begun earlier or drawn the other way leaves a short baluster in its place.
/// A path moved or turned as it is takes them along.
pub(crate) fn redrawn(m: &Model, before: &Model, changed: &[crate::ids::Id]) -> Vec<(crate::ids::Id, Railing)> {
    let mut out = Vec::new();
    for &id in changed {
        let (Some(Element::Railing(now)), Some(Element::Railing(was))) = (m.elements.get(id), before.elements.get(id)) else { continue };
        if now.parts.is_empty() || was.path.is_empty() || now.path.is_empty() || now.path == was.path {
            continue;
        }
        let same = |a: &P2, b: &P2| a.dist(*b) < 0.01;
        let turned = now.path.len() == was.path.len() && now.path.iter().zip(was.path.iter().rev()).all(|(a, b)| same(a, b));
        let each = |p: &[P2]| p.windows(2).map(|w| w.first().zip(w.get(1)).map_or(0.0, |(a, b)| a.dist(*b))).collect::<Vec<_>>();
        let (a, b) = (each(&now.path), each(&was.path));
        if !turned && a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 0.01) {
            continue;
        }
        let old = Line::new(crate::stairs::railing(before, was));
        let line = Line::new(crate::stairs::railing(m, now));
        let mut rl = now.clone();
        for e in &mut rl.parts {
            if turned {
                e.moved = -e.moved + 0.0;
                std::mem::swap(&mut e.extend_start, &mut e.extend_end);
            }
            let Some(at) = e.place.filter(|_| e.at.kind != RailingPartKind::Rail) else { continue };
            e.place = match at.on {
                PlaceOn::Start if turned => Some(RailingPlace { on: PlaceOn::End, ..at }),
                PlaceOn::End if turned => Some(RailingPlace { on: PlaceOn::Start, ..at }),
                // Past an end of the railing as it is now, it waits there.
                PlaceOn::Line => old.beyond(at.along).map(|p| match line.past(p) {
                    Some(along) => RailingPlace { along: (along * 100.0).round() / 100.0, ..at },
                    None => place_near(m, now, p),
                }),
                _ => Some(at),
            }
            .or(Some(at));
        }
        if rl != *now {
            out.push((id, rl));
        }
    }
    out
}

/// What `parts` of railing `rl` have in the storey of its stair between the floors `z`: posts, balusters and panels that stand in it, and
/// the rails as long as what they run over is in it; `last`, the storey under the top floor, with what stands on that.
pub fn between(m: &Model, rl: &Railing, parts: &[Part], (low, high): (f64, f64), last: bool) -> Vec<Part> {
    let rails = m.types.railing.get(&rl.type_name).map(|t| stack(t).0).unwrap_or_default();
    let (low, high) = (low + rl.base_offset, high + rl.base_offset);
    let stands = |z: f64| z >= low - 1.0 && (last || z < high - 1.0);
    let mut out = Vec::new();
    for part in parts {
        let over = |z: f64| z - rails.iter().find(|r| r.name == part.at.name).map_or(0.0, |r| r.height);
        let rail = part.at.kind == RailingPartKind::Rail;
        match &part.piece {
            Piece::Sweep { path, profile, width, depth, round } if !part.bracket => {
                let mut run: Vec<P3> = Vec::new();
                let mut runs = Vec::new();
                for w in path.windows(2) {
                    let &[a, b] = w else { continue };
                    // The part of this stretch that is between the two.
                    let (za, zb) = (over(a[2]), over(b[2]));
                    let k = |z: f64| if (zb - za).abs() > 1e-9 { ((z - za) / (zb - za)).clamp(0.0, 1.0) } else { 0.0 };
                    let (lo, hi) = (low - 1.0, high + 1.0);
                    if za.max(zb) < lo || za.min(zb) > hi {
                        runs.push(std::mem::take(&mut run));
                        continue;
                    }
                    let from = if za < lo {
                        k(lo)
                    } else if za > hi {
                        k(hi)
                    } else {
                        0.0
                    };
                    let to = if zb < lo {
                        k(lo)
                    } else if zb > hi {
                        k(hi)
                    } else {
                        1.0
                    };
                    let at = |k: f64| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k);
                    if from > 0.0 || run.is_empty() {
                        runs.push(std::mem::replace(&mut run, vec![at(from)]));
                    }
                    run.push(at(to));
                    if to < 1.0 {
                        runs.push(std::mem::take(&mut run));
                    }
                }
                runs.push(run);
                out.extend(runs.into_iter().filter(|r| r.len() > 1).map(|path| Part {
                    piece: Piece::Sweep { path, profile: profile.clone(), width: *width, depth: *depth, round: *round },
                    ..part.clone()
                }));
            }
            Piece::Sweep { path, .. } => {
                let z = path.iter().map(|q| q[2]).fold(f64::MIN, f64::max);
                out.extend(stands(over(z)).then(|| part.clone()));
            }
            Piece::Upright(u) => out.extend(stands(if rail { over(u.bottom()) } else { u.bottom() }).then(|| part.clone())),
            Piece::Tube(g) => out.extend(stands(g.a[2].min(g.b[2])).then(|| part.clone())),
            Piece::Prism(ring, bottom, _) | Piece::Mesh { sheet: (ring, bottom, _), .. } => {
                let z = ring.iter().map(|q| bottom.at(*q)).fold(f64::MAX, f64::min);
                out.extend(stands(z).then(|| part.clone()));
            }
        }
    }
    out
}

/// How the families shaping railing `rl`'s posts and balusters fit it; nothing where none does.
pub fn fit(m: &Model, rl: &Railing) -> uprights::Fit {
    let Some(t) = m.types.railing.get(&rl.type_name).filter(|t| t.posts.iter().any(|p| p.families().next().is_some())) else {
        return uprights::Fit::default();
    };
    let line = crate::stairs::railing(m, rl);
    let plan: Vec<P2> = line.iter().map(|(p, _)| *p).collect();
    let (t, sections) = profiled(m, t);
    let (mut parts, mut fit) = build(m, &t, &sections, line, &Ground::under_railing(m, rl, &t, &plan), rl.flip, Hand::of(rl));
    fit.plain += edited(m, &t, &mut parts, &rl.parts);
    fit
}

/// Part `at` of railing `rl` as it stands: its pieces' edges, each a closed or open line of points, for a view to mark it.
pub fn part_edges(m: &Model, rl: &Railing, at: &PartAt) -> Vec<Vec<P3>> {
    let mut out = Vec::new();
    for part in parts(m, rl).iter().filter(|p| p.at == *at) {
        match &part.piece {
            Piece::Sweep { path, width, depth, .. } => {
                // Its centre line, and the line along each of its top corners.
                let (hw, hd) = (width / 2.0, depth / 2.0);
                for (across, up) in [(0.0, 0.0), (hw, hd), (-hw, hd), (hw, -hd), (-hw, -hd)] {
                    let line: Vec<P3> = path
                        .iter()
                        .enumerate()
                        .map(|(i, q)| {
                            let (a, b) = (path.get(i.saturating_sub(1)).unwrap_or(q), path.get(i + 1).unwrap_or(q));
                            let u = P2(b[0] - a[0], b[1] - a[1]).unit();
                            let n = u.perp() * across;
                            [q[0] + n.0, q[1] + n.1, q[2] + up]
                        })
                        .collect();
                    out.push(line);
                }
            }
            piece => {
                for (ring, bottom, top) in piece.prisms() {
                    let lo: Vec<P3> = ring.iter().map(|q| [q.0, q.1, bottom.at(*q)]).collect();
                    let hi: Vec<P3> = ring.iter().map(|q| [q.0, q.1, top.at(*q)]).collect();
                    for (a, b) in lo.iter().zip(&hi) {
                        out.push(vec![*a, *b]);
                    }
                    out.push(lo.iter().chain(lo.first()).copied().collect());
                    out.push(hi.iter().chain(hi.first()).copied().collect());
                }
            }
        }
    }
    out
}

/// The parts of railing `rl` a ray from `a` through `b` passes through, nearest first, each once.
pub fn parts_on_ray(m: &Model, rl: &Railing, a: P3, b: P3) -> Vec<PartAt> {
    let mut out: Vec<PartAt> = Vec::new();
    for (_, at) in hits(m, rl, a, b) {
        if !out.contains(&at) {
            out.push(at);
        }
    }
    out
}

/// Where in plan the ray from `a` to `b` first meets railing `rl`.
pub fn point_on_ray(m: &Model, rl: &Railing, a: P3, b: P3) -> Option<P2> {
    let t = hits(m, rl, a, b).first()?.0;
    Some(P2(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
}

/// Each part of railing `rl` the ray from `a` to `b` meets, and how far along it, from 0 at `a` to 1 at `b`, nearest first.
fn hits(m: &Model, rl: &Railing, a: P3, b: P3) -> Vec<(f64, PartAt)> {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let mut hits: Vec<(f64, PartAt)> = Vec::new();
    for part in parts(m, rl) {
        let tris: Vec<[P3; 3]> = match &part.piece {
            Piece::Sweep { path, profile, .. } => sweep(path, profile).0,
            Piece::Upright(u) => u.mesh().0,
            piece => piece.prisms().iter().flat_map(|(ring, bottom, top)| prism_tris(ring, bottom, top)).collect(),
        };
        if let Some(t) = tris.iter().filter_map(|t| ray_hit(a, d, t)).reduce(f64::min) {
            hits.push((t, part.at));
        }
    }
    hits.sort_by(|x, y| x.0.total_cmp(&y.0));
    hits
}

/// The parts of railing `rl` over `p` in plan, or within `reach` of it: posts and balusters first, then rails, then
/// panels, nearest first among each.
pub fn parts_near(m: &Model, rl: &Railing, p: P2, reach: f64) -> Vec<PartAt> {
    let mut hits: Vec<(u8, f64, PartAt)> = Vec::new();
    for part in parts(m, rl) {
        let d = part
            .piece
            .prisms()
            .iter()
            .map(|(ring, ..)| if geom::contains(ring, p) { 0.0 } else { edge_distance(ring, p) })
            .fold(f64::MAX, f64::min);
        if d <= reach {
            let rank = match part.at.kind {
                RailingPartKind::Post | RailingPartKind::Baluster => 0,
                RailingPartKind::Rail => 1,
                RailingPartKind::Panel => 2,
            };
            hits.push((rank, d, part.at));
        }
    }
    hits.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)));
    let mut out: Vec<PartAt> = Vec::new();
    for (.., at) in hits {
        if !out.contains(&at) {
            out.push(at);
        }
    }
    out
}

/// A prism's skin as triangles, turned out: its sides and its two ends, by ears (fanned where its ring has none).
pub(crate) fn prism_tris(ring: &[P2], bottom: &Plane, top: &Plane) -> Vec<[P3; 3]> {
    let lo: Vec<P3> = ring.iter().map(|q| [q.0, q.1, bottom.at(*q)]).collect();
    let hi: Vec<P3> = ring.iter().map(|q| [q.0, q.1, top.at(*q)]).collect();
    let n = ring.len();
    let mut ears = crate::geom::triangulate(ring);
    if ears.len() + 2 != n {
        ears = (1..n.saturating_sub(1)).map(|k| [0, k, k + 1]).collect();
    }
    let mut out = Vec::with_capacity(4 * n);
    for k in 0..n {
        let j = (k + 1) % n;
        out.push([lo[k], lo[j], hi[j]]);
        out.push([lo[k], hi[j], hi[k]]);
    }
    for [a, b, c] in ears {
        out.push([lo[a], lo[c], lo[b]]);
        out.push([hi[a], hi[b], hi[c]]);
    }
    out
}

/// How far along ray `a` + t·`d` it meets triangle `t`, if it does ahead of `a`.
fn ray_hit(a: P3, d: P3, t: &[P3; 3]) -> Option<f64> {
    let sub = |x: P3, y: P3| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let cross = |x: P3, y: P3| [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let dot = |x: P3, y: P3| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let h = cross(d, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / det;
    let s = sub(a, t[0]);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = f * dot(d, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let k = f * dot(e2, q);
    (k > 1e-9).then_some(k)
}

/// How IFC has a part of a railing: its class and its kind, and a user-defined kind's name.
pub fn ifc_class(kind: RailingPartKind) -> (&'static str, &'static str, Option<&'static str>) {
    match kind {
        RailingPartKind::Rail => ("IFCRAILING", "HANDRAIL", None),
        RailingPartKind::Post => ("IFCMEMBER", "POST", None),
        RailingPartKind::Baluster => ("IFCMEMBER", "USERDEFINED", Some("BALUSTER")),
        RailingPartKind::Panel => ("IFCPLATE", "USERDEFINED", Some("INFILLPANEL")),
    }
}

/// Whether `values` are values of the project's parameters for `category` of `scope`, each of its kind.
pub fn check_values(
    m: &Model,
    who: &str,
    category: &str,
    values: &std::collections::BTreeMap<String, serde_json::Value>,
    scope: crate::model::Scope,
) -> Result<(), String> {
    for (k, v) in values {
        let p = m
            .parameters
            .get(k)
            .filter(|p| p.categories.iter().any(|c| c == category))
            .ok_or_else(|| format!("{who}: `{k}` isn't a parameter of {category}s; add it with `parameter`"))?;
        if p.scope != scope {
            let (is, set) = if p.scope == crate::model::Scope::Type {
                ("type", "its railing type's part")
            } else {
                ("instance", "the part, with `railing_part`")
            };
            return Err(format!("{who}: `{k}` is an {is} parameter; set it on {set}"));
        }
        if !p.holds(v) {
            return Err(format!("{who}: `{k}` holds {}, not {v}", crate::parameters::kind_word(p.kind)));
        }
    }
    Ok(())
}

/// Whether railing `rl`'s parts changed by hand hold together: each named once, a height for a post or a baluster only and
/// above zero, a run-on for a rail only and not below zero, a material of the project's, and values of the project's
/// instance parameters for its category.
pub fn check_edits(m: &Model, who: &str, rl: &Railing) -> Result<(), String> {
    if rl.parts.len() > MAX_EDITS {
        return Err(format!("{who}: {} parts changed by hand; a railing has up to {MAX_EDITS}", rl.parts.len()));
    }
    if rl.junctions.len() > junction::MAX_JUNCTIONS {
        return Err(format!("{who}: {} landings joined by hand; a railing has up to {}", rl.junctions.len(), junction::MAX_JUNCTIONS));
    }
    let mut landings = std::collections::BTreeSet::new();
    if let Some(j) = rl.junctions.iter().find(|j| !landings.insert((j.host, j.landing))) {
        return Err(format!("{who}: its landing {} is joined by hand twice; join it once", j.landing));
    }
    for (i, e) in rl.parts.iter().enumerate() {
        let what = format!("{who} {}", named(&e.at));
        let twice = |x: &RailingPartEdit| !x.added && !e.added && x.at == e.at && x.place == e.place;
        if rl.parts.get(..i).is_some_and(|before| before.iter().any(twice)) {
            return Err(format!("{what}: it is changed twice; change it once"));
        }
        if e.at.name.len() > crate::model::MAX_TEXT {
            return Err(format!("{what}: its name is longer than {} characters", crate::model::MAX_TEXT));
        }
        number(&format!("{what} moved"), e.moved)?;
        if e.place.is_some_and(|p| !p.along.is_finite() || p.along.abs() > crate::model::MAX_COORD) {
            return Err(format!("{what}: its place is not a usable number"));
        }
        if (e.moved != 0.0 || e.added) && e.at.kind != RailingPartKind::Post {
            return Err(format!("{what}: only a post is moved along or added; balusters are laid out between posts"));
        }
        if e.added && e.place.is_none() {
            return Err(format!("{what}: a post added says where, in `place`"));
        }
        if let Some(h) = e.height {
            above_zero(&format!("{what} height"), h)?;
            if !matches!(e.at.kind, RailingPartKind::Post | RailingPartKind::Baluster) {
                return Err(format!("{what}: only a post or a baluster has a height of its own"));
            }
        }
        for (k, v) in [("extend_start", e.extend_start), ("extend_end", e.extend_end)] {
            number(&format!("{what} {k}"), v)?;
            if v < 0.0 {
                return Err(format!("{what}: {k} {v} mm; it is 0 or more"));
            }
            if v > 0.0 && e.at.kind != RailingPartKind::Rail {
                return Err(format!("{what}: only a rail runs on past its ends"));
            }
        }
        if let Some(mat) = e.material.as_ref().filter(|x| !x.is_empty() && !m.materials.contains_key(*x)) {
            return Err(format!("{what}: material `{mat}` isn't one of the project's"));
        }
        check_values(m, &what, e.at.kind.category(), &e.params, crate::model::Scope::Instance)?;
    }
    Ok(())
}

/// A part of a railing as a message names it: "post `Post` 3".
pub fn named(at: &PartAt) -> String {
    let kind = match at.kind {
        RailingPartKind::Rail => "rail",
        RailingPartKind::Post => "post",
        RailingPartKind::Baluster => "baluster",
        RailingPartKind::Panel => "panel",
    };
    if at.name.is_empty() { format!("{kind} {}", at.index) } else { format!("{kind} `{}` {}", at.name, at.index) }
}

/// How many uprights railing `rl` of type `t` has about, along `length` mm: an error past [`MAX_BALUSTERS`].
pub fn check_count(m: &Model, who: &str, t: &RailingType, length: f64) -> Result<(), String> {
    let (_, posts, _) = stack(t);
    let along = |p: &PostPart| {
        let spaced = if p.spacing > 0.0 { length / p.spacing } else { 0.0 };
        spaced.max(length / SHALLOWEST * f64::from(p.per_tread))
    };
    let n: f64 = posts.iter().map(along).sum();
    if n > MAX_BALUSTERS {
        return Err(format!("{who}: {n:.0} posts and balusters, more than {MAX_BALUSTERS}; space them wider"));
    }
    if let Some(x) = t.panel.as_ref().and_then(|p| p.mesh.as_ref()) {
        mesh::check_count(who, x, length, height(t))?;
    }
    let count = |p: &PostPart| along(p).max(2.0);
    let triangles: f64 = posts.iter().flat_map(|p| p.families().map(move |f| uprights::triangles(m, f) as f64 * count(p))).sum();
    if triangles > uprights::MAX_TRIANGLES as f64 {
        return Err(format!(
            "{who}: its posts' and balusters' families make {triangles:.0} triangles, more than {}; space them wider or draw them simpler",
            uprights::MAX_TRIANGLES
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::engine::Session;
    use crate::model::Pattern;

    fn run(s: &mut Session, id: &str, p: serde_json::Value) -> serde_json::Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    #[test]
    fn a_type_stacks_rails_posts_between_balusters_and_panels() {
        let mut s = Session::new();
        let t = run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Bars", "rails": [
                {"name": "Top", "shape": "circle", "width": 50, "height": 1000},
                {"name": "Rail1", "width": 40, "depth": 40, "height": 200}],
              "posts": [
                {"name": "Post", "width": 60, "spacing": 1200},
                {"name": "Bar", "kind": "baluster", "width": 15, "spacing": 120, "bottom": "Rail1", "top": "Top"}]}),
        );
        assert_eq!(s.model.types.railing["Bars"].height, 1000.0, "the top of its highest rail: {t}");
        let id = run(&mut s, "railing", json!({"path": [[0, 0], [3000, 0]], "type": "Bars"}))["ids"][0].as_u64().unwrap();
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let pieces = parts(&s.model, rl);
        // Two rails; posts at 0, 1000, 2000 and 3000 (1200 apart at most); 8 bars in each of the 3 bays.
        assert_eq!(pieces.len(), 2 + 4 + 24);
        let round = pieces.iter().filter(|p| matches!(p.piece, Piece::Sweep { round: true, .. })).count();
        assert_eq!(round, 1, "the round top rail");
        // A bar stands on Rail1's top (200) and goes up to Top's underside (950).
        let (_, bottom, top) = pieces.last().unwrap().piece.prisms()[0].clone();
        assert_eq!((bottom.z, top.z), (200.0, 950.0));
        // A panel in each bay instead of the bars, 10 in from each post's face.
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Bars", "posts": [{"name": "Post", "width": 60, "spacing": 1200}],
            "panel": {"thickness": 12, "bottom": 100, "top": "Top", "side_gap": 10}}),
        );
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let pieces = parts(&s.model, rl);
        assert_eq!(pieces.len(), 2 + 4 + 3);
        let (ring, bottom, top) = pieces.last().unwrap().piece.prisms()[0].clone();
        assert_eq!((bottom.z, top.z), (100.0, 950.0));
        assert!((ring[0].0 - 2040.0).abs() < 1e-6, "from 2000 + 30 + 10: {ring:?}");
        // A post can't stand on a rail, and a baluster goes up to a rail the type has.
        let bad = json!({"category": "railing", "name": "Bars", "posts": [{"name": "B", "kind": "baluster", "width": 15, "spacing": 120, "top": "Nope"}]});
        assert!(s.execute("type", &bad).unwrap_err().contains("no rail `Nope`"));
    }

    #[test]
    fn a_railing_over_a_stair_and_the_floor_it_comes_up_to_follows_both() {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000}))["id"].as_u64().unwrap();
        let l = crate::stairs::layout(&s.model, s.model.elements.get(stair).unwrap()).unwrap();
        let &(top, z_top) = l.walk.last().unwrap();
        let (_, z_foot) = l.walk[0];
        let floor = run(
            &mut s,
            "floor",
            json!({"level": "Level 2", "boundary": [[-2000, top.1], [2000, top.1], [2000, top.1 + 3000.0], [-2000, top.1 + 3000.0]]}),
        )["id"]
            .as_u64()
            .unwrap();
        let id = run(&mut s, "railing", json!({"path": [[-450, 0], [-450, top.1 + 2000.0]]}))["ids"][0].as_u64().unwrap();
        let flat = |s: &Session| {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            crate::stairs::railing(&s.model, rl)
        };
        assert!(flat(&s).iter().all(|(_, z)| *z == 0.0), "on its level, without hosts");
        assert_eq!(run(&mut s, "railing_hosts", json!({"id": id, "add": [stair, floor]}))["hosts"], json!([stair, floor]));
        let line = flat(&s);
        assert!((line.first().unwrap().1 - z_foot - 3000.0 / 17.0).abs() < 1e-6, "over the first nosing, one riser up");
        let end = line.last().unwrap();
        assert_eq!(end.1, s.model.levels()[1].1.elevation, "on the floor's top");
        // At the stair's top, no lower than the floor there and at most the type's extra 100 mm over it.
        let at = |y: f64| {
            let w = line.windows(2).find(|w| (w[0].0.1 - y) * (w[1].0.1 - y) <= 0.0).unwrap();
            let k = if (w[1].0.1 - w[0].0.1).abs() > 1e-9 { (y - w[0].0.1) / (w[1].0.1 - w[0].0.1) } else { 0.0 };
            w[0].1 + (w[1].1 - w[0].1) * k
        };
        let z = at(top.1);
        assert!(z >= z_top - 1e-6 && z <= z_top + 100.0 + 1e-6, "up the stair: {z} at its top, {z_top}: {line:?}");
        // The floor goes: the railing keeps the stair, and the stair's top height past it.
        run(&mut s, "delete", json!({"ids": [floor]}));
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        assert_eq!(hosts(rl).len(), 1);
    }

    /// Where railing `id`'s posts stand, their middles in plan and their bottoms.
    fn post_spots(s: &Session, id: u64) -> Vec<(P2, f64)> {
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        parts(&s.model, rl)
            .iter()
            .filter(|p| p.at.kind == RailingPartKind::Post)
            .map(|p| {
                let (ring, bottom, _) = p.piece.prisms()[0].clone();
                (geom::centroid(&ring), bottom.z)
            })
            .collect()
    }

    #[test]
    fn posts_line_up_with_every_so_many_steps_counted_from_each_post_and_stand_on_the_treads() {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1200}))["id"].as_u64().unwrap();
        let typed = |s: &mut Session, post: serde_json::Value| {
            run(
                s,
                "type",
                json!({"category": "railing", "name": "Stepped", "rails": [{"name": "Top", "width": 50, "height": 900}],
                "posts": [post]}),
            );
        };
        typed(&mut s, json!({"name": "Post", "width": 40, "steps": 3, "top": "Top"}));
        let id = run(&mut s, "railing", json!({"host": stair, "side": "left", "type": "Stepped"}))["ids"][0].as_u64().unwrap();
        // 17 risers, 16 treads 280 deep. A post at the railing's start (on the floor, its back to the
        // first riser) and end; between, on every third tread counted from
        // the start's: treads 3, 6, 9, 12 and 15, each in the middle of its tread and on its top.
        let each = 3000.0 / 17.0;
        let tread = |y: f64| (y / 280.0 - 0.5).round() + 1.0;
        let posts = post_spots(&s, id);
        let ys: Vec<f64> = posts.iter().map(|(c, _)| c.1.round()).collect();
        assert_eq!(ys, vec![-20.0, 700.0, 1540.0, 2380.0, 3220.0, 4060.0, 4480.0], "{posts:?}");
        for (c, z) in &posts[1..6] {
            assert!((z - tread(c.1) * each).abs() < 1e-6, "on its tread's top: {z} at {}", c.1);
        }
        // With each flight's first and last step: the count starts again from the first.
        typed(&mut s, json!({"name": "Post", "width": 40, "steps": 3, "flight_ends": true, "top": "Top"}));
        let steps: Vec<f64> = post_spots(&s, id).iter().map(|(c, _)| c.1).filter(|y| *y > 1.0 && *y < 4479.0).map(tread).collect();
        assert_eq!(steps, vec![1.0, 4.0, 7.0, 10.0, 13.0, 16.0]);
        // Without the ends: every third step from the stair's foot.
        typed(&mut s, json!({"name": "Post", "width": 40, "steps": 3, "skip_ends": true, "top": "Top"}));
        let steps: Vec<f64> = post_spots(&s, id).iter().map(|(c, _)| tread(c.1)).collect();
        assert_eq!(steps, vec![3.0, 6.0, 9.0, 12.0, 15.0]);
    }

    /// A stair going up north six risers, a landing turning left, six more west, a landing turning right, and the rest
    /// north: a Z.
    fn z_stair(s: &mut Session) -> u64 {
        run(s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1200, "landings": [{"at": 6, "turn": 90}, {"at": 12, "turn": -90}]}))
            ["id"]
            .as_u64()
            .unwrap()
    }

    #[test]
    fn on_a_z_stair_posts_stand_where_each_landing_starts_turns_and_ends_and_the_count_starts_again_after_them() {
        let mut s = Session::new();
        let stair = z_stair(&mut s);
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Z", "rails": [{"name": "Top", "width": 50, "height": 900}],
            "posts": [{"name": "Post", "width": 40, "steps": 2, "spacing": 1000, "top": "Top"}],
            "panel": {"thickness": 10, "bottom": 100, "top": "Top"}}),
        );
        let l = crate::stairs::layout(&s.model, s.model.elements.get(stair).unwrap()).unwrap();
        for side in ["left", "right"] {
            let id = run(&mut s, "railing", json!({"host": stair, "side": side, "type": "Z"}))["ids"][0].as_u64().unwrap();
            let posts = post_spots(&s, id);
            // Each landing has a post on it: at its start, its corner and its end on the outer side; at its one corner
            // on the inner side, where the landing is only as long as the railing is in from the stair's edge.
            for pad in l.pads.iter().filter(|p| !p.tread) {
                let on: Vec<&(P2, f64)> = posts.iter().filter(|(c, _)| geom::contains(&pad.ring, *c)).collect();
                assert!(!on.is_empty(), "{side}: a post on the landing at {}: {posts:?}", pad.z);
                assert!(on.iter().all(|(_, z)| (*z - pad.z).abs() < 1e-6), "{side}: standing on it");
            }
            // No bay of panel is longer than three treads on a flight (the posts are on every second step after each), or
            // than the spacing on a landing.
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let mut bays: std::collections::BTreeMap<usize, f64> = Default::default();
            for p in parts(&s.model, rl).iter().filter(|p| p.at.kind == RailingPartKind::Panel) {
                for (ring, ..) in p.piece.prisms() {
                    *bays.entry(p.at.index).or_default() += ring[0].dist(ring[1]);
                }
            }
            assert!(bays.values().all(|len| *len < 1000.0), "{side}: {bays:?}");
        }
    }

    #[test]
    fn a_curved_stair_s_railing_climbs_smoothly_over_its_nosings_and_its_posts_line_up_with_its_steps() {
        let mut s = Session::new();
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "C", "rails": [{"name": "Top", "width": 50, "height": 900}],
            "posts": [{"name": "Post", "width": 40, "steps": 3, "top": "Top"}]}),
        );
        let spiral =
            run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "spiral": {"radius": 1200}}))["id"].as_u64().unwrap();
        let arc = run(&mut s, "stair", json!({"start": [8000, 0], "path": [{"to": [8000, 3000], "arc": 120}]}))["id"].as_u64().unwrap();
        for st in [spiral, arc] {
            let treads =
                crate::stairs::layout(&s.model, s.model.elements.get(st).unwrap()).unwrap().pads.iter().filter(|p| p.tread).count();
            for side in ["left", "right"] {
                let id = run(&mut s, "railing", json!({"host": st, "side": side, "type": "C"}))["ids"][0].as_u64().unwrap();
                let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
                let line = crate::stairs::railing(&s.model, rl);
                // Going up all the way, never down, and with no step in it: each stretch's slope near the next one's.
                let slopes: Vec<f64> =
                    line.windows(2).filter(|w| w[0].0.dist(w[1].0) > 1.0).map(|w| (w[1].1 - w[0].1) / w[0].0.dist(w[1].0)).collect();
                assert!(slopes.iter().all(|g| *g > -1e-6), "{side}: never down: {line:?}");
                let (lo, hi) = slopes.iter().fold((f64::MAX, f64::MIN), |(lo, hi), g| (lo.min(*g), hi.max(*g)));
                assert!(hi - lo < 0.05, "{side}: one slope all the way, {lo} to {hi}: {line:?}");
                // Posts on every third step, and at the ends: not one at each corner the curve is drawn in.
                let posts = post_spots(&s, id).len();
                assert!(posts <= treads / 3 + 2 && posts >= treads / 3, "{side}: {posts} posts for {treads} steps");
            }
        }
    }

    #[test]
    fn a_part_of_a_railing_is_deleted_its_height_changed_its_ends_run_on_and_its_material_its_own() {
        let mut s = Session::new();
        run(&mut s, "material", json!({"name": "Oak", "color": [150, 100, 50]}));
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 1000, "extend_end": 300}],
            "posts": [{"name": "Post", "width": 40, "spacing": 1000}, {"name": "Bar", "kind": "baluster", "width": 20, "spacing": 200, "top": "Top"}]}),
        );
        let id = run(&mut s, "railing", json!({"path": [[0, 0], [3000, 0]], "type": "B"}))["ids"][0].as_u64().unwrap();
        let got = |s: &Session| {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            parts(&s.model, rl)
        };
        // Its type runs the rail on 300 past its end, level.
        let rail_end = |s: &Session| {
            let all = got(s);
            let Piece::Sweep { path, .. } = &all.iter().find(|p| p.at.kind == RailingPartKind::Rail).unwrap().piece else { panic!() };
            path.last().unwrap()[0]
        };
        assert!((rail_end(&s) - 3300.0).abs() < 1e-6);
        let posts = got(&s).iter().filter(|p| p.at.kind == RailingPartKind::Post).count();
        assert_eq!(posts, 4);
        let listed = run(&mut s, "railing_part", json!({"id": id}));
        let names: Vec<String> = listed["parts"].as_array().unwrap().iter().map(|p| format!("{}/{}", p["category"], p["ifc"])).collect();
        assert!(names.contains(&"\"railingpost\"/\"IFCMEMBER.POST\"".to_string()), "{names:?}");
        run(&mut s, "railing_part", json!({"id": id, "part": {"kind": "post", "name": "Post", "index": 1}, "exclude": true}));
        assert_eq!(got(&s).iter().filter(|p| p.at.kind == RailingPartKind::Post).count(), 3, "one left out");
        run(
            &mut s,
            "railing_part",
            json!({"id": id, "part": {"kind": "post", "name": "Post", "index": 2}, "height": 1500, "material": "Oak"}),
        );
        let tall = got(&s).into_iter().find(|p| p.at == PartAt { kind: RailingPartKind::Post, name: "Post".into(), index: 2 }).unwrap();
        let (_, bottom, top) = tall.piece.prisms()[0].clone();
        assert_eq!((top.z - bottom.z, tall.material.as_str()), (1500.0, "Oak"));
        run(
            &mut s,
            "railing_part",
            json!({"id": id, "part": {"kind": "rail", "name": "Top", "index": 0}, "extend_start": 200, "extend_end": 100}),
        );
        assert!((rail_end(&s) - 3400.0).abs() < 1e-6, "the railing's 100 on top of its type's 300");
        // A rail has no height of its own, and a part the railing doesn't have is named.
        let bad = s.execute("railing_part", &json!({"id": id, "part": {"kind": "rail", "name": "Top", "index": 0}, "height": 5}));
        assert!(bad.unwrap_err().contains("only a post or a baluster"));
        let none = s.execute("railing_part", &json!({"id": id, "part": {"kind": "post", "name": "Post", "index": 40}, "exclude": true}));
        assert!(none.unwrap_err().contains("has no post `Post` 40"));
        // A parameter of posts, each its own.
        run(&mut s, "parameter", json!({"name": "Finish", "kind": "text", "categories": ["railingpost"]}));
        run(
            &mut s,
            "railing_part",
            json!({"id": id, "part": {"kind": "post", "name": "Post", "index": 0}, "params": {"Finish": "Galvanised"}}),
        );
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        assert_eq!(
            rl.parts.iter().find(|e| e.at.index == 0 && e.at.kind == RailingPartKind::Post).unwrap().params["Finish"],
            json!("Galvanised")
        );
        assert!(rl.parts.iter().all(|e| e.id != 0), "each change a part with an id");
        // Put back as the type makes it.
        run(
            &mut s,
            "railing_part",
            json!({"id": id, "parts": [{"kind": "post", "name": "Post", "index": 1}, {"kind": "post", "name": "Post", "index": 2}], "reset": true}),
        );
        assert_eq!(got(&s).iter().filter(|p| p.at.kind == RailingPartKind::Post).count(), 4);
        // In IFC: the railing made of its parts, each of its own class.
        let file = crate::ifc::export(&s.model);
        for class in ["IFCRAILING(", "IFCMEMBER(", ".POST.", "'BALUSTER'", ".HANDRAIL."] {
            assert!(file.contains(class), "{class}");
        }
    }

    #[test]
    fn a_railing_climbs_on_where_its_stair_passes_over_itself() {
        // A spiral of a turn and a half, and three flights back and forth, the third over the first.
        let spiral = json!({"start": [0, 0], "angle": 90, "width": 1000, "height": 4200, "spiral": {"radius": 900, "sweep": 540}});
        let turn = |at: u32, way: i32| json!({"at": at, "turn": way});
        let over = json!({"start": [0, 0], "angle": 90, "width": 1000, "height": 4500, "landings": [turn(9, -180), turn(18, 180)]});
        for (stair, sides) in [(spiral, ["left", "right"]), (over, ["left", "right"])] {
            let mut s = Session::new();
            let id = run(&mut s, "stair", stair.clone())["id"].as_u64().unwrap();
            let (foot, top) = {
                let l = crate::stairs::layout(&s.model, s.model.elements.get(id).unwrap()).unwrap();
                (l.walk[0].1, l.walk.last().unwrap().1)
            };
            for side in sides {
                let rl = run(&mut s, "railing", json!({"host": id, "side": side}))["ids"][0].as_u64().unwrap();
                let Some(Element::Railing(rl)) = s.model.elements.get(rl) else { panic!() };
                let line = crate::stairs::railing(&s.model, rl);
                let fell = line.windows(2).map(|w| w[0].1 - w[1].1).fold(0.0, f64::max);
                assert!(fell < 1.0, "{side} of {stair}: falls {fell}: {line:?}");
                assert!(line[0].1 < foot + 400.0 && line.last().unwrap().1 > top - 400.0, "{side} of {stair}: {foot} to {top}: {line:?}");
                // Its balusters stand under it, none a turn below.
                let tall = parts(&s.model, rl)
                    .iter()
                    .filter(|p| p.at.kind == RailingPartKind::Baluster)
                    .flat_map(|p| p.piece.prisms())
                    .map(|(ring, low, high)| high.at(ring[0]) - low.at(ring[0]))
                    .fold(0.0, f64::max);
                assert!((500.0..1400.0).contains(&tall), "{side} of {stair}: a baluster {tall} high");
            }
        }
    }

    #[test]
    fn a_railing_follows_a_sloped_floor_and_a_shaped_one() {
        let mut s = Session::new();
        let floor = run(
            &mut s,
            "floor",
            json!({"boundary": [[0, 0], [6000, 0], [6000, 3000], [0, 3000]],
            "slope": 5, "arrow": [[0, 1500], [6000, 1500]]}),
        )["id"]
            .as_u64()
            .unwrap();
        let id = run(&mut s, "railing", json!({"path": [[0, 100], [6000, 100]], "hosts": [floor]}))["ids"][0].as_u64().unwrap();
        let line = |s: &Session| {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            crate::stairs::railing(&s.model, rl)
        };
        let end = line(&s).last().unwrap().1;
        assert!((end - 6000.0 * 5f64.to_radians().tan()).abs() < 1.0, "up the slope: {end}");
        // A point raised in the middle of a flat floor: the railing goes over it, up and down.
        run(&mut s, "modify", json!({"id": floor, "slope": 0, "arrow": null}));
        run(&mut s, "add_point", json!({"id": floor, "at": [3000, 100], "z": 300}));
        let z: Vec<f64> = line(&s).iter().map(|(_, z)| *z).collect();
        let high = z.iter().copied().fold(f64::MIN, f64::max);
        // Straight up to it and down: never under the floor, at most 100 mm over it (the type's extra).
        assert!((300.0..=400.0).contains(&high) && z[0].abs() < 1.0 && z.last().unwrap().abs() < 1.0, "{z:?}");
    }

    #[test]
    fn a_rail_round_a_circular_or_curved_stair_is_one_fine_smooth_curve_at_its_own_radius() {
        // Each rail turns at most a few degrees a facet along its own curve, and is one closed piece: no ends inside it,
        // where the 3D view would draw a line across the rail.
        let mut s = Session::new();
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "C", "rails": [{"name": "Top", "width": 60, "depth": 30, "height": 900}]}),
        );
        for stair in [
            json!({"start": [0, 0], "angle": 90, "width": 1000, "spiral": {"radius": 1200}}),
            json!({"start": [8000, 0], "width": 1000, "path": [{"to": [8000, 3000], "arc": 120}]}),
        ] {
            let st = run(&mut s, "stair", stair.clone())["id"].clone();
            for side in ["left", "right"] {
                let id = run(&mut s, "railing", json!({"host": st, "side": side, "type": "C"}))["ids"][0].as_u64().unwrap();
                let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
                let all = parts(&s.model, rl);
                let Some(Piece::Sweep { path, profile, .. }) = all.iter().find(|p| p.at.kind == RailingPartKind::Rail).map(|p| &p.piece)
                else {
                    panic!("a swept rail")
                };
                let ways: Vec<(f64, f64)> = path
                    .windows(2)
                    .map(|w| (w[1][0] - w[0][0], w[1][1] - w[0][1]))
                    .filter(|d| d.0.hypot(d.1) > 1e-6)
                    .map(|d| (d.0 / d.0.hypot(d.1), d.1 / d.0.hypot(d.1)))
                    .collect();
                let worst =
                    ways.windows(2).map(|w| (w[0].0 * w[1].0 + w[0].1 * w[1].1).clamp(-1.0, 1.0).acos().to_degrees()).fold(0.0, f64::max);
                assert!(worst <= 3.0, "{stair} {side}: a facet turns {worst:.1}°");
                let (tris, caps) = sweep(path, profile);
                assert!(caps <= 2 * profile.len(), "{stair} {side}: its two ends only, {caps} triangles closing it");
                assert!(!tris.is_empty());
            }
        }
    }

    #[test]
    fn a_curved_railing_s_path_is_redrawn_by_its_arcs_not_by_its_facets() {
        use crate::curves::Curve;
        let mut s = Session::new();
        let mut curves = |stair: serde_json::Value| {
            let st = run(&mut s, "stair", stair)["id"].clone();
            let id = run(&mut s, "railing", json!({"host": st, "side": "left"}))["ids"][0].as_u64().unwrap();
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            (crate::stairs::railing_curves(&s.model, rl), crate::stairs::railing_plan(&s.model, rl))
        };
        let swept = |c: &Curve| match c {
            Curve::Poly { arcs, .. } => arcs.iter().sum::<f64>(),
            _ => panic!("{c:?}"),
        };
        // An arc flight: one arc, along the plan's own points.
        let (arc, plan) = curves(json!({"start": [8000, 0], "width": 1000, "path": [{"to": [8000, 3000], "arc": 120}]}));
        assert!(arc.len() == 1 && swept(&arc[0]) > 100.0 && plan.len() > 40, "{arc:?}, {} points", plan.len());
        let fine = arc[0].points();
        for p in &plan {
            let off = fine.windows(2).map(|w| crate::geom::dist_to_segment(*p, w[0], w[1])).fold(f64::MAX, f64::min);
            assert!(off < 5.0, "{p:?} is {off} off");
        }
        // A spiral: arcs of half a turn at most, end to end from its first point to its last.
        let (round, plan) = curves(json!({"start": [0, 0], "angle": 90, "width": 1000, "spiral": {"radius": 1200}}));
        assert!(round.len() <= 3 && round.iter().all(|c| swept(c).abs() < 181.0 && swept(c) != 0.0), "{round:?}");
        assert!(round[0].points()[0].dist(plan[0]) < 1e-6);
        assert!(round[round.len() - 1].points().last().unwrap().dist(plan[plan.len() - 1]) < 1e-6);
        // A straight stair and one turning a corner: lines, as before.
        let (straight, _) = curves(json!({"start": [20000, 0], "end": [24000, 0], "width": 1000}));
        assert!(straight.len() == 1 && swept(&straight[0]) == 0.0, "{straight:?}");
    }

    #[test]
    fn a_rail_is_one_sweep_mitred_at_its_corners() {
        let (tris, caps) = sweep(&[[0.0, 0.0, 1000.0], [1000.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0]], &rectangle(40.0, 40.0));
        assert_eq!((tris.len(), caps), (2 * 4 + 2 * 4 * 2, 8));
        // The outer corner of the mitre: 20 out from each stretch.
        let corner = tris.iter().flatten().any(|p| (p[0] - 1020.0).abs() < 1e-9 && (p[1] + 20.0).abs() < 1e-9);
        assert!(corner, "mitred, not overlapped");
    }

    #[test]
    fn a_path_is_its_lines_joined_end_to_end_whichever_way_they_were_drawn() {
        use crate::sketch::{SketchLine, open_path};
        let lines = [
            SketchLine::new(P2(1000.0, 0.0), P2(1000.0, 1000.0)),
            SketchLine::new(P2(1000.0, 0.0), P2(0.0, 0.0)),
            SketchLine::new(P2(2000.0, 1000.0), P2(1000.0, 1000.0)),
        ];
        let path = open_path(&lines).unwrap();
        assert_eq!(path, vec![P2(0.0, 0.0), P2(1000.0, 0.0), P2(1000.0, 1000.0), P2(2000.0, 1000.0)]);
        let apart = [SketchLine::new(P2(0.0, 0.0), P2(1.0, 0.0)), SketchLine::new(P2(5.0, 0.0), P2(9.0, 0.0))];
        assert!(open_path(&apart).unwrap_err().contains("join end to end"));
    }

    #[test]
    fn a_gooseneck_goes_level_to_the_flight_then_straight_up() {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 8, "turn": -90}]}))["id"]
            .as_u64()
            .unwrap();
        let id = run(&mut s, "railing", json!({"host": stair, "side": "left"}))["ids"][0].as_u64().unwrap();
        let line = |s: &Session| {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            crate::stairs::railing(&s.model, rl)
        };
        let upright = |l: &[(P2, f64)]| l.windows(2).any(|w| w[0].0.dist(w[1].0) <= 1.0 + 1e-9 && (w[1].1 - w[0].1) > 100.0);
        assert!(!upright(&line(&s)), "climbing on a slope, by default");
        let name = "Railing - 1000mm";
        run(&mut s, "type", json!({"category": "railing", "name": name, "transition": "gooseneck"}));
        let l = line(&s);
        assert!(upright(&l), "straight up where the next flight starts: {l:?}");
    }

    #[test]
    fn a_line_goes_straight_while_it_may_be_higher_and_breaks_past_that() {
        // Flat for a metre, then up 50 mm on a gentle wave, then flat: sampled every 100 mm.
        let line: Vec<(P2, f64, bool)> = (0..=30)
            .map(|i| {
                let x = f64::from(i) * 100.0;
                let z = if x < 1000.0 {
                    0.0
                } else if x < 2000.0 {
                    50.0 * ((x - 1000.0) / 1000.0)
                } else {
                    50.0
                };
                (P2(x, 0.0), z, i == 0 || i == 30)
            })
            .collect();
        let check = |out: &[(P2, f64)], extra: f64| {
            for (p, z, _) in &line {
                let w = out.windows(2).find(|w| w[0].0.0 <= p.0 + 1e-9 && w[1].0.0 >= p.0 - 1e-9).unwrap();
                let k = (p.0 - w[0].0.0) / (w[1].0.0 - w[0].0.0);
                let on = w[0].1 + (w[1].1 - w[0].1) * k;
                assert!(on >= z - 1e-6 && on <= z + extra + 1e-6, "{on} over {z} at {}", p.0);
            }
        };
        // 100 mm allowed: one straight section, end to end.
        let wide = straighten(&line, 100.0);
        assert_eq!(wide.len(), 2, "{wide:?}");
        check(&wide, 100.0);
        // 5 mm: it breaks where it would rise further over the line.
        let tight = straighten(&line, 5.0);
        assert!(tight.len() > 2, "{tight:?}");
        check(&tight, 5.0);
    }

    #[test]
    fn balusters_stand_from_the_start_round_the_middle_or_alone_and_a_railing_flips() {
        let mut s = Session::new();
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "B", "rails": [{"name": "Top", "width": 50, "height": 1000, "offset": 100}],
            "posts": [{"name": "Post", "width": 40, "spacing": 1000},
                      {"name": "Bar", "kind": "baluster", "width": 20, "spacing": 300, "justify": "start", "shift": 50, "top": "Top"}]}),
        );
        let id = run(&mut s, "railing", json!({"path": [[0, 0], [1000, 0]], "type": "B"}))["ids"][0].as_u64().unwrap();
        let bars = |s: &Session| -> Vec<f64> {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            parts(&s.model, rl)
                .iter()
                .filter(|p| p.which == Which::Post(1))
                .map(|p| (geom::centroid(&p.piece.prisms()[0].0).0 * 1000.0).round() / 1000.0)
                .collect()
        };
        // Clear of the posts (20 + 10 in from each end), from the start, 50 on, 300 apart.
        assert_eq!(bars(&s), vec![80.0, 380.0, 680.0]);
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "B", "posts": [{"name": "Post", "width": 40, "spacing": 1000},
            {"name": "Bar", "kind": "baluster", "width": 20, "spacing": 300, "justify": "centre", "top": "Top"}]}),
        );
        assert_eq!(bars(&s), vec![200.0, 500.0, 800.0]);
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "B", "posts": [{"name": "Post", "width": 40, "spacing": 1000},
            {"name": "Bar", "kind": "baluster", "width": 20, "single": true, "justify": "end", "shift": 100, "top": "Top"}]}),
        );
        assert_eq!(bars(&s), vec![870.0]);
        // Flipped, the rail 100 to the left goes 100 to the right.
        let rail_y = |s: &Session| {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let Piece::Sweep { path, .. } = &parts(&s.model, rl)[0].piece else { panic!() };
            path[0][1]
        };
        assert_eq!(rail_y(&s), 100.0);
        run(&mut s, "modify", json!({"id": id, "flip": true}));
        assert_eq!(rail_y(&s), -100.0);
        // One usual kind of post only.
        let two = json!({"category": "railing", "name": "B", "posts": [{"name": "A", "width": 40}, {"name": "C", "width": 40}]});
        assert!(s.execute("type", &two).unwrap_err().contains("both its usual post"));
    }

    #[test]
    fn rails_apart_end_at_a_step_the_higher_running_on() {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 8, "turn": -90}]}))["id"]
            .as_u64()
            .unwrap();
        let name = "Railing - 1000mm";
        run(&mut s, "type", json!({"category": "railing", "name": name, "transition": "separate"}));
        let id = run(&mut s, "railing", json!({"host": stair, "side": "left"}))["ids"][0].as_u64().unwrap();
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let rails = parts(&s.model, rl).iter().filter(|p| p.which == Which::Rail(0)).count();
        assert_eq!(rails, 2, "the landing's rail and the flight's, apart");
    }

    /// A straight stair with a landing half way, and its left railing's line: each point's distance up the stair (y)
    /// and height; the landing's two ends, its height, a riser and a going.
    /// The line up the stair (y, height), the landing's ends, its height, a riser and a going.
    type Landing = (Vec<(f64, f64)>, (f64, f64), f64, f64, f64);

    fn landing_line(transition: &str) -> Landing {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1200, "landings": [{"at": 8, "turn": 0}]}))["id"]
            .as_u64()
            .unwrap();
        let name = "Railing - 1000mm";
        run(&mut s, "type", json!({"category": "railing", "name": name, "transition": transition}));
        let id = run(&mut s, "railing", json!({"host": stair, "side": "left"}))["ids"][0].as_u64().unwrap();
        let l = crate::stairs::layout(&s.model, s.model.elements.get(stair).unwrap()).unwrap();
        let (a, b) = (&l.runs[0], &l.runs[1]);
        let each = (a.z.1 - a.z.0) / f64::from(a.risers);
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let line = crate::stairs::railing(&s.model, rl).into_iter().map(|(p, z)| (p.1, z)).collect();
        (line, (a.end().1, b.start.1), a.z.1, each, a.going())
    }

    /// The line's height `y` up the stair.
    fn height_at(line: &[(f64, f64)], y: f64) -> f64 {
        let w = line.windows(2).find(|w| w[0].0 <= y + 1e-9 && w[1].0 >= y - 1e-9).unwrap();
        if w[1].0 - w[0].0 > 1e-9 { w[0].1 + (w[1].1 - w[0].1) * (y - w[0].0) / (w[1].0 - w[0].0) } else { w[1].1 }
    }

    #[test]
    fn over_a_landing_the_line_is_level_and_the_next_flight_runs_on_over_it() {
        let (line, (from, to), landing, each, going) = landing_line("continuous");
        // The line is the top of what the rails stand over: the landing's top, the nosings.
        let h = 0.0;
        // Level over the landing from where the flight below arrives, up to a going before the next flight.
        for y in [from + 1.0, (from + to) / 2.0, to - going - 1.0] {
            assert!((height_at(&line, y) - (landing + h)).abs() < 0.6, "level over the landing at {y}: {line:?}");
        }
        // Over the last going of the landing, the next flight's line run on at its slope: half a riser up half way.
        assert!((height_at(&line, to - going / 2.0) - (landing + h + each / 2.0)).abs() < 1.0, "{line:?}");
        // And on up the flight over its nosings, a riser up at its first.
        assert!((height_at(&line, to) - (landing + h + each)).abs() < 1.0);
        // Straight pieces only: up the flight, level, the run-on, up the next flight.
        assert!(line.len() <= 6, "{line:?}");
    }

    #[test]
    fn a_gooseneck_runs_level_past_the_step_and_goes_straight_up() {
        let (line, (_, to), landing, each, _) = landing_line("gooseneck");
        let h = 0.0;
        // Up straight 50 mm (the extension) before the flight, the higher side level over that 50.
        let rise = line.windows(2).find(|w| (w[1].0 - w[0].0).abs() <= 1.0 + 1e-9 && w[1].1 - w[0].1 > 100.0).unwrap();
        assert!((rise[0].0 - (to - 50.0)).abs() < 1.0, "{line:?}");
        assert!((rise[0].1 - (landing + h)).abs() < 0.6 && (rise[1].1 - (landing + h + each)).abs() < 0.6);
        assert!((height_at(&line, to - 20.0) - (landing + h + each)).abs() < 0.6, "level over the extension");
    }

    /// A U stair with a railing up its well, its type's rails crossing the landing as `transition` says: its line, its top
    /// rail's path, and the landing's height.
    /// The settings `way` stands for: a type's `transition`, and its rails' `fitting` and `at_posts`.
    fn way(way: &str) -> (&str, &str, &str) {
        match way {
            "easings" => ("raised", "usual", "over"),
            "mitred" => ("raised", "mitred", "over"),
            "posts" => ("continuous", "usual", "stops"),
            own => (own, "usual", "over"),
        }
    }

    fn u_well(how: &str) -> (Session, u64, f64) {
        let (transition, fitting, at_posts) = way(how);
        let mut s = Session::new();
        let path = json!([{"to": [2240, 0]}, {"to": [2740, 0], "landing": true}, {"to": [2740, -1300], "landing": true},
            {"to": [2240, -1300], "landing": true}, {"to": [-300, -1300]}]);
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "width": 1000, "height": 3000, "path": path}))["id"].as_u64().unwrap();
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Well", "transition": transition,
                "rails": [{"name": "Top", "width": 60, "depth": 50, "height": 900, "fitting": fitting, "at_posts": at_posts}],
                "posts": [{"name": "Baluster", "kind": "baluster", "width": 20, "spacing": 100, "top": "Top"}]}),
        );
        let id = run(&mut s, "railing", json!({"host": stair, "side": "right", "type": "Well"}))["ids"][0].as_u64().unwrap();
        let l = crate::stairs::layout(&s.model, s.model.elements.get(stair).unwrap()).unwrap();
        (s, id, l.runs[0].z.1)
    }

    fn top_rail(s: &Session, id: u64) -> Vec<P3> {
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let paths = parts(&s.model, rl).into_iter().filter_map(|p| match p.piece {
            Piece::Sweep { path, .. } => Some(path),
            _ => None,
        });
        paths.into_iter().next().unwrap()
    }

    #[test]
    fn easings_take_a_rail_level_over_a_landing_and_down_to_the_lower_flight() {
        for transition in ["easings", "mitred"] {
            let (s, id, landing) = u_well(transition);
            let path = top_rail(&s, id);
            // Across the well, over the landing's edge: one height, at least a riser over the landing's own rail.
            let across: Vec<P3> = path.iter().copied().filter(|p| p[1] < -510.0 && p[1] > -790.0 || p[0] > 2200.0).collect();
            let top = path.windows(2).filter(|w| (w[0][1] - w[1][1]).abs() > 200.0).collect::<Vec<_>>();
            assert_eq!(top.len(), 1, "one straight stretch across the well: {across:?}");
            assert!((top[0][0][2] - top[0][1][2]).abs() < 0.01, "{transition}: level");
            assert!(top[0][0][2] - 875.0 > landing + 150.0, "{transition}: at the upper flight's height");
            // It goes straight up from the lower flight, before the landing.
            let rise = path.windows(2).find(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]) < 1.1 && w[1][2] - w[0][2] > 20.0).unwrap();
            assert!(rise[0][0] < 2240.0 && rise[0][0] > 1900.0, "{transition}: {rise:?}");
            // Never down on the way up.
            assert!(path.windows(2).all(|w| w[1][2] > w[0][2] - 0.01), "{transition}: {path:?}");
        }
    }

    #[test]
    fn easings_curve_every_bend_of_slope_and_mitred_ones_are_sharp() {
        let sharpest = |transition: &str| {
            let (s, id, _) = u_well(transition);
            let way = |a: P3, b: P3| {
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let n = d.iter().map(|v| v * v).sum::<f64>().sqrt();
                (d.map(|v| v / n), d[0].hypot(d[1]))
            };
            let path = top_rail(&s, id);
            path.windows(3)
                .filter_map(|w| {
                    let ((u, _), (v, _)) = (way(w[0], w[1]), way(w[1], w[2]));
                    // Turns in plan are mitred either way.
                    let level = u[2].abs() < 1e-3 && v[2].abs() < 1e-3;
                    (!level).then(|| (u[0] * v[0] + u[1] * v[1] + u[2] * v[2]).clamp(-1.0, 1.0).acos().to_degrees())
                })
                .fold(0.0, f64::max)
        };
        assert!(sharpest("easings") < 10.0, "{}", sharpest("easings"));
        assert!(sharpest("mitred") > 45.0);
    }

    #[test]
    fn no_stretch_of_a_level_crossing_both_turns_in_plan_and_climbs() {
        for transition in ["easings", "mitred"] {
            let (s, id, _) = u_well(transition);
            let path = top_rail(&s, id);
            for w in path.windows(3) {
                let (u, v) = ((P2(w[1][0], w[1][1]) - P2(w[0][0], w[0][1])), (P2(w[2][0], w[2][1]) - P2(w[1][0], w[1][1])));
                if u.length() > 1.1 && v.length() > 1.1 && u.unit().dot(v.unit()) < 0.999 {
                    let climb = (w[1][2] - w[0][2]).abs().max((w[2][2] - w[1][2]).abs());
                    assert!(climb < 0.6, "{transition}: turns where it climbs, at {w:?} of {path:?}");
                }
            }
        }
    }

    #[test]
    fn a_railing_drawn_down_the_stair_crosses_its_landing_as_one_drawn_up_it_does() {
        for transition in ["easings", "mitred"] {
            let (mut s, id, _) = u_well(transition);
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let host = s.model.elements.id(rl.host.unwrap()).unwrap();
            let mut plan: Vec<[f64; 2]> = vec![];
            for (p, _) in crate::stairs::railing(&s.model, rl) {
                // Its ends and corners only.
                if plan.len() > 1 {
                    let [a, b] = [2, 1].map(|k| P2(plan[plan.len() - k][0], plan[plan.len() - k][1]));
                    if (b - a).unit().dot((p - b).unit()) > 0.999 || p.dist(b) < 1.1 {
                        plan.pop();
                    }
                }
                plan.push([p.0, p.1]);
            }
            let up = top_rail(&s, id);
            plan.reverse();
            let down = run(&mut s, "railing", json!({"path": plan, "hosts": [host], "type": "Well"}))["ids"][0].as_u64().unwrap();
            let mut down = top_rail(&s, down);
            down.reverse();
            for p in &up {
                let z = path::height_at(&down, P2(p[0], p[1]), 0.0, None).unwrap();
                let own = path::height_at(&up, P2(p[0], p[1]), 0.0, None).unwrap();
                assert!((z - own).abs() < 2.0, "{transition}: at {p:?} {own} up, {z} down");
            }
        }
    }

    #[test]
    fn a_bottom_rail_keeps_the_landing_s_own_height_under_a_level_crossing() {
        let (mut s, id, landing) = u_well("easings");
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Well", "rails": [{"name": "Top", "width": 60, "depth": 50, "height": 900},
                {"name": "Bottom", "width": 40, "depth": 40, "height": 120}],
                "posts": [{"name": "Baluster", "kind": "baluster", "width": 20, "spacing": 100, "top": "Top", "bottom": "Bottom"}]}),
        );
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let across = P2(2240.0, -650.0);
        let mut heights = Vec::new();
        let mut balusters = 0;
        for part in parts(&s.model, rl) {
            match part.piece {
                Piece::Sweep { path, .. } => heights.push(path::height_at(&path, across, 0.0, None).unwrap()),
                Piece::Prism(ring, bottom, _) => {
                    let c = ring.iter().fold(P2(0.0, 0.0), |a, p| a + *p) * (1.0 / ring.len() as f64);
                    if (c.1 + 650.0).abs() < 100.0 && c.0 > 2100.0 {
                        balusters += 1;
                        assert!((bottom.at(c) - (landing + 120.0)).abs() < 1.0, "on the bottom rail: {}", bottom.at(c) - landing);
                    }
                }
                _ => {}
            }
        }
        assert!((heights[1] - (landing + 100.0)).abs() < 1.0, "{heights:?} over {landing}");
        assert!(heights[0] > landing + 875.0 + 150.0);
        assert!(balusters > 0);
    }

    #[test]
    fn a_short_lower_flight_s_fittings_shrink_and_never_fold() {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1000, "landings": [{"at": 2, "turn": -90}]}))["id"]
            .as_u64()
            .unwrap();
        for (depth, bend) in [(50, 0), (120, 0), (50, 2000)] {
            run(
                &mut s,
                "type",
                json!({"category": "railing", "name": "Well", "transition": "raised",
                    "rails": [{"name": "Top", "width": 60, "depth": depth, "height": 900, "bend": bend}]}),
            );
            for side in ["left", "right"] {
                let id = run(&mut s, "railing", json!({"host": stair, "side": side, "type": "Well"}))["ids"][0].as_u64().unwrap();
                let path = top_rail(&s, id);
                assert!(path.windows(2).all(|w| w[1][2] > w[0][2] - 0.01), "{depth} {bend} {side}: never back down: {path:?}");
                for w in path.windows(3) {
                    let d = |a: P3, b: P3| [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let (u, v) = (d(w[0], w[1]), d(w[1], w[2]));
                    let dot: f64 = (0..3).map(|i| u[i] * v[i]).sum();
                    assert!(dot > -1e-6, "{depth} {bend} {side}: never back on itself: {w:?}");
                }
            }
        }
    }

    #[test]
    fn a_gooseneck_s_two_corners_are_bent_by_the_rail_s_bend() {
        let (mut s, id, _) = u_well("gooseneck");
        let sharp = top_rail(&s, id).len();
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Well",
            "rails": [{"name": "Top", "shape": "circle", "width": 40, "height": 900, "bend": 60}]}),
        );
        assert!(top_rail(&s, id).len() >= sharp + 8, "bent pipe at the rise's foot and its head");
    }

    #[test]
    fn a_rail_round_a_well_as_narrow_as_it_or_none_stays_by_the_stair() {
        let mut s = Session::new();
        let path = json!([{"to": [2240, 0]}, {"to": [2850, 0], "landing": true}, {"to": [2850, -1117.6], "landing": true},
            {"to": [2240, -1117.6], "landing": true}, {"to": [-300, -1117.6]}]);
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "width": 1000, "height": 3000, "path": path}))["id"].as_u64().unwrap();
        let id = run(&mut s, "railing", json!({"host": stair, "side": "right"}))["ids"][0].as_u64().unwrap();
        let mut away = Vec::new();
        for how in ["continuous", "gooseneck", "separate", "easings", "mitred", "posts"] {
            let (transition, fitting, at_posts) = way(how);
            for offset in [0, 31, -31] {
                let name = "Railing - 1000mm";
                run(
                    &mut s,
                    "type",
                    json!({"category": "railing", "name": name, "transition": transition,
                        "rails": [{"name": "Top", "width": 64, "depth": 56, "height": 900, "offset": offset, "fitting": fitting, "at_posts": at_posts}]}),
                );
                for width in [1092.0, 1150.0, 1155.0, 1217.6, 1218.0, 1219.2, 1230.0, 1300.0] {
                    run(&mut s, "modify", json!({"id": stair, "width": width}));
                    let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
                    for part in parts(&s.model, rl) {
                        let Piece::Sweep { path, profile, .. } = part.piece else { continue };
                        let far = path::sweep(&path, &profile).0.into_iter().flatten().fold(0.0f64, |far, p| {
                            far.max(-p[2]).max(p[2] - 4200.0).max(-600.0 - p[0]).max(p[0] - 3700.0).max((p[1] + 558.8).abs() - 1500.0)
                        });
                        if far > 0.0 {
                            away.push((how, offset, width, far.round()));
                        }
                    }
                }
            }
        }
        assert!(away.is_empty(), "{away:?}");
    }

    #[test]
    fn no_baluster_is_crowded_between_the_last_on_a_tread_and_a_landing_s_newel() {
        let mut s = Session::new();
        run(
            &mut s,
            "type",
            json!({"category": "stair", "name": "Boards", "construction": "stringers", "tread_thickness": 27, "riser_thickness": 19,
                "stringer_width": 50, "stringer_depth": 286}),
        );
        let plain = s.model.default_type("stair").unwrap().to_string();
        // In from the edge, and over the middle of a closed stringer, its corner's newel nearer the next flight's riser.
        let kinds = [(plain.as_str(), 90, 32), ("Boards", 64, 20), ("Boards", 90, 32)];
        let sizes = [(1300.0, 254.0), (1117.6, 254.0), (1117.6, 279.4), (1117.6, 292.1)];
        for ((kind, newel, baluster), (well, tread)) in kinds.into_iter().flat_map(|k| sizes.map(|z| (k, z))) {
            let end = 8.0 * tread;
            let path = json!([{"to": [end, 0]}, {"to": [end + 600.0, 0], "landing": true}, {"to": [end + 600.0, -well], "landing": true},
                {"to": [end, -well], "landing": true}, {"to": [end - 8.0 * tread, -well]}]);
            let stair = run(
                &mut s,
                "stair",
                json!({"start": [0, 0], "width": 1000, "height": 3000, "tread": tread, "type": kind, "path": path}),
            )["id"]
                .as_u64()
                .unwrap();
            run(
                &mut s,
                "type",
                json!({"category": "railing", "name": "Pairs", "rails": [{"name": "Top", "width": 60, "depth": 50, "height": 900}],
                    "posts": [{"name": "Baluster", "kind": "baluster", "width": baluster, "per_tread": 2, "spacing": 100, "top": "Top"},
                        {"name": "Newel", "width": newel, "spacing": 0, "top": "Top"}]}),
            );
            for side in ["left", "right"] {
                let id = run(&mut s, "railing", json!({"host": stair, "side": side, "type": "Pairs"}))["ids"][0].as_u64().unwrap();
                let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
                let made = parts(&s.model, rl);
                let mids = |name: &str| -> Vec<P2> {
                    let of = made.iter().filter(|part| part.at.name == name);
                    of.filter_map(|part| if let Piece::Prism(ring, ..) = &part.piece { Some(crate::geom::centroid(ring)) } else { None })
                        .collect()
                };
                let (newels, balusters) = (mids("Newel"), mids("Baluster"));
                // The lower flight's, and the upper one's, each side of the well's middle.
                for upper in [false, true] {
                    let mut along: Vec<f64> = balusters.iter().filter(|c| c.0 < end && (c.1 < -well / 2.0) == upper).map(|c| c.0).collect();
                    along.sort_by(f64::total_cmp);
                    assert!(along.len() >= 13, "{along:?}");
                    let near = |x: f64| {
                        let beside = newels.iter().filter(|c| c.0 > x && (c.1 < -well / 2.0) == upper);
                        beside.map(|c| c.0 - x).fold(f64::MAX, f64::min)
                    };
                    for w in along.windows(2) {
                        // One of its own only where the opening beside the newel would be wider than those on the treads.
                        let open = near(w[0]) - f64::from(newel + baluster) / 2.0;
                        let filler = open > tread / 2.0 && w[1] - w[0] > 0.6 * tread / 2.0;
                        assert!(
                            (w[1] - w[0] - tread / 2.0).abs() < 0.01 || filler,
                            "{kind} {newel}, well {well}, tread {tread}, {side}, upper {upper}: {along:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rails_that_end_at_posts_run_straight_from_post_to_post() {
        let (mut s, id, up) = u_well("posts");
        let with = |past: serde_json::Value| {
            json!({"category": "railing", "name": "Well",
                "rails": [{"name": "Top", "width": 60, "depth": 50, "height": 900, "at_posts": "stops"},
                    {"name": "Bottom", "width": 40, "depth": 30, "height": 130, "at_posts": "stops"}],
                "posts": [{"name": "Newel", "width": 90, "spacing": 0, "top": "Top", "past": past},
                    {"name": "Baluster", "kind": "baluster", "width": 20, "spacing": 100, "top": "Top", "bottom": "Bottom"}]})
        };
        for (past, runs_past) in [(json!(null), 60.0), (json!(100), 100.0)] {
            run(&mut s, "type", with(past));
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let made = parts(&s.model, rl);
            let newels: Vec<(P2, f64)> = made
                .iter()
                .filter(|p| p.at.kind == RailingPartKind::Post)
                .filter_map(|p| match &p.piece {
                    Piece::Prism(ring, _, top) => Some((crate::geom::centroid(ring), top.z)),
                    _ => None,
                })
                .collect();
            let mut tops: Vec<Vec<P3>> = Vec::new();
            for p in &made {
                let Piece::Sweep { path, .. } = &p.piece else { continue };
                assert_eq!(path.len(), 2, "{}: straight, no turn or step out in the open: {path:?}", p.at.name);
                for end in path {
                    assert!(
                        newels.iter().any(|(at, _)| (at.0 - end[0]).abs() < 1.0 && (at.1 - end[1]).abs() < 1.0),
                        "{} ends in the middle of a newel, not at {end:?}: {newels:?}",
                        p.at.name
                    );
                }
                if p.at.name == "Top" {
                    tops.push(path.clone());
                }
            }
            // A flight, the landing between its two newels, level at its own height, and the next flight.
            let level: Vec<_> = tops.iter().filter(|p| (p[0][2] - p[1][2]).abs() < 0.01).collect();
            assert!(level.len() == 1 && tops.len() == 3 && level.iter().all(|p| (p[0][2] - (up + 900.0 - 25.0)).abs() < 0.6), "{tops:?}");
            // Each newel runs past the highest rail in it, whose top is over its middle by half its depth, square to its slope.
            for (at, top) in &newels {
                let over = |p: &Vec<P3>| {
                    let slope = (p[1][2] - p[0][2]) / P2(p[0][0], p[0][1]).dist(P2(p[1][0], p[1][1]));
                    let ends = p.iter().filter(|q| P2(q[0], q[1]).dist(*at) < 1.0);
                    ends.map(|q| q[2] + 25.0 * slope.hypot(1.0)).collect::<Vec<_>>()
                };
                let highest = tops.iter().flat_map(over).fold(f64::MIN, f64::max);
                assert!((top - highest - runs_past).abs() < 0.6, "{at:?}: {top} over {highest}");
            }
        }
        let bad = s.execute("type", &with(json!(-1))).err().unwrap().to_string();
        assert!(bad.contains("past"), "{bad}");
    }

    /// Each cap over a post: where it stands, how far it reaches, its bottom and top.
    fn caps(s: &Session, id: u64) -> Vec<(P2, f64, f64, f64)> {
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let made = parts(&s.model, rl);
        let caps = made.iter().filter(|p| p.at.kind == RailingPartKind::Rail).filter_map(|p| match &p.piece {
            Piece::Upright(u) => Some(u.mesh().0),
            _ => None,
        });
        caps.map(|tris| {
            // Closed, its faces outward: as much inside as a solid of its own.
            let inside: f64 = tris
                .iter()
                .map(|[a, b, c]| {
                    let o = tris[0][0];
                    let [a, b, c] = [a, b, c].map(|p| [p[0] - o[0], p[1] - o[1], p[2] - o[2]]);
                    (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0
                })
                .sum();
            assert!(inside > 0.0, "{inside}");
            let pts: Vec<P3> = tris.into_iter().flatten().collect();
            let span = |k: usize| pts.iter().map(|p| p[k]).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let (x, y, z) = (span(0), span(1), span(2));
            assert!((x.1 - x.0 - (y.1 - y.0)).abs() < 0.01, "round");
            (P2((x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0), (x.1 - x.0) / 2.0, z.0, z.1)
        })
        .collect()
    }

    #[test]
    fn a_rail_over_the_posts_widens_to_a_round_cap_over_each_it_is_level_on() {
        let (mut s, id, _) = u_well("easings");
        let with = |cap: f64, at_posts: &str, fitting: &str| {
            json!({"category": "railing", "name": "Well", "transition": "raised",
                "rails": [{"name": "Top", "width": 60, "depth": 50, "height": 900, "cap": cap, "at_posts": at_posts, "fitting": fitting}],
                "posts": [{"name": "Newel", "width": 90, "spacing": 0, "top": "Top"},
                    {"name": "Baluster", "kind": "baluster", "width": 20, "spacing": 100, "top": "Top"}]})
        };
        for fitting in ["usual", "mitred"] {
            run(&mut s, "type", with(130.0, "over", fitting));
            let path = top_rail(&s, id);
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let newels: Vec<(P2, f64)> = parts(&s.model, rl)
                .iter()
                .filter(|p| p.at.kind == RailingPartKind::Post)
                .filter_map(|p| match &p.piece {
                    Piece::Prism(ring, _, top) => Some((crate::geom::centroid(ring), top.z)),
                    _ => None,
                })
                .collect();
            let made = caps(&s, id);
            assert_eq!(made.len(), newels.len(), "{made:?} on {newels:?}");
            for (at, reach, bottom, top) in &made {
                assert!((reach - 65.0).abs() < 0.01 && (top - bottom - 50.0).abs() < 0.01, "{reach} {bottom} {top}");
                let (_, up) = newels.iter().find(|(c, _)| c.dist(*at) < 1.0).unwrap_or_else(|| panic!("{at:?} on {newels:?}"));
                assert!((up - bottom).abs() < 0.6, "the newel comes up to it: {up}, {bottom}");
                let rail = path::height_at(&path, *at, 0.0, None).unwrap();
                assert!((rail + 25.0 - top).abs() < 0.6, "as high as the rail there");
            }
            // At the start the rail comes off the cap level before it follows the flight.
            let level = path.windows(2).next().map(|w| (P2(w[0][0], w[0][1]).dist(P2(w[1][0], w[1][1])), w[1][2] - w[0][2])).unwrap();
            assert!(level.0 > 64.0 && level.1.abs() < 0.01, "{level:?}: {path:?}");
        }
        for (bad, why) in [
            (with(40.0, "over", "usual"), "narrower"),
            (with(130.0, "stops", "usual"), "at_posts"),
            (with(-1.0, "over", "usual"), "1000"),
            (with(1e9, "over", "usual"), "1000"),
        ] {
            let e = s.execute("type", &bad).err().unwrap().to_string();
            assert!(e.contains(why), "{e}");
        }
        // One shape for every cap, kept while nothing changes: drawing it again makes none.
        let kept = |s: &Session| -> Vec<uprights::Upright> {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let caps = parts(&s.model, rl).into_iter().filter_map(|p| match p.piece {
                Piece::Upright(u) => Some(u),
                _ => None,
            });
            caps.collect()
        };
        let (first, again) = (kept(&s), kept(&s));
        assert!(first.iter().chain(&again).all(|u| u.shares(&first[0])));
    }

    #[test]
    fn the_newel_a_railing_turns_round_at_a_landing_has_its_cap_whatever_the_room() {
        let mut s = Session::new();
        let path =
            json!([{"to": [1680, 0]}, {"to": [2180, 0], "landing": true}, {"to": [2180, 500], "landing": true}, {"to": [2180, 3300]}]);
        let stair = json!({"start": [0, 0], "path": path, "width": 1000, "height": 3000, "tread": 280});
        let stair = run(&mut s, "stair", stair)["id"].as_u64().unwrap();
        for fitting in ["usual", "mitred"] {
            run(
                &mut s,
                "type",
                json!({"category": "railing", "name": "Turn", "transition": "raised",
                    "rails": [{"name": "Top", "width": 60, "depth": 62, "height": 915, "cap": 125, "fitting": fitting}],
                    "posts": [{"name": "Newel", "width": 90, "spacing": 0, "top": "Top"}]}),
            );
            let id = run(&mut s, "railing", json!({"host": stair, "side": "left", "type": "Turn"}))["ids"][0].as_u64().unwrap();
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let newels = parts(&s.model, rl).iter().filter(|p| p.at.kind == RailingPartKind::Post).count();
            assert_eq!((newels, caps(&s, id).len()), (3, 3), "{fitting}: {:?}", top_rail(&s, id));
        }
    }

    #[test]
    fn two_posts_nearer_than_their_caps_are_wide_are_one_under_one_cap() {
        let (mut s, id, _) = u_well("easings");
        let count = |s: &mut Session, cap: f64| {
            run(
                s,
                "type",
                json!({"category": "railing", "name": "Well", "transition": "raised",
                    "rails": [{"name": "Top", "width": 60, "depth": 50, "height": 900, "cap": cap}],
                    "posts": [{"name": "Newel", "width": 90, "spacing": 0, "top": "Top"}]}),
            );
            let made = caps(s, id);
            let apart = made.iter().enumerate().flat_map(|(i, a)| made.iter().skip(i + 1).map(move |b| a.0.dist(b.0)));
            assert!(apart.fold(f64::MAX, f64::min) > cap, "no two run into each other: {made:?}");
            made.len()
        };
        // The well's two corners are 400 mm apart.
        let two = count(&mut s, 130.0);
        assert_eq!(count(&mut s, 450.0), two - 1);
    }

    #[test]
    fn a_cap_wants_its_rail_level_so_a_post_along_a_flight_has_none() {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "end": [4000, 0], "width": 1000, "height": 2800}))["id"].as_u64().unwrap();
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Capped",
                "rails": [{"name": "Top", "width": 60, "shape": "circle", "height": 900, "cap": 120}],
                "posts": [{"name": "Newel", "width": 80, "spacing": 1200, "top": "Top"}]}),
        );
        let id = run(&mut s, "railing", json!({"host": stair, "side": "right", "type": "Capped"}))["ids"][0].as_u64().unwrap();
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let newels = parts(&s.model, rl).iter().filter(|p| p.at.kind == RailingPartKind::Post).count();
        assert!(newels > 2, "{newels}");
        assert_eq!(caps(&s, id).len(), 2, "one at each end: {:?}", top_rail(&s, id));
    }

    #[test]
    fn each_rail_meets_the_posts_in_its_own_way() {
        let (mut s, id, _) = u_well("gooseneck");
        let with = |top: &str, middle: &str| {
            json!({"category": "railing", "name": "Well", "transition": "gooseneck",
                "rails": [{"name": "Top", "width": 60, "depth": 50, "height": 900, "at_posts": top},
                    {"name": "Middle", "width": 40, "depth": 30, "height": 500, "at_posts": middle}],
                "posts": [{"name": "Newel", "width": 90, "spacing": 0, "top": "Top"}]})
        };
        let look = |s: &Session| {
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let made = parts(&s.model, rl);
            let runs = |n: &str| made.iter().filter(|p| p.at.name == n && matches!(p.piece, Piece::Sweep { .. })).count();
            let end = made.iter().find_map(|p| match &p.piece {
                Piece::Prism(_, _, top) if p.at.kind == RailingPartKind::Post => Some(top.z),
                _ => None,
            });
            (runs("Top"), runs("Middle"), end.unwrap())
        };
        run(&mut s, "type", with("over", "stops"));
        let (top, middle, over) = look(&s);
        assert_eq!((top, middle), (1, 3), "the top runs on, the middle ends at each post");
        run(&mut s, "type", with("beside", "stops"));
        let (top, _, beside) = look(&s);
        assert!(top == 1 && (beside - over - 50.0).abs() < 0.6, "up to its top, not its underside: {beside} {over}");
        run(&mut s, "type", with("stops", "over"));
        let (top, middle, past) = look(&s);
        assert_eq!((top, middle), (3, 1));
        assert!(past > beside + 50.0, "past the rail that ends in it: {past} {beside}");
    }

    #[test]
    fn balusters_go_up_to_a_rail_s_easings() {
        let (s, id, _) = u_well("easings");
        let path = top_rail(&s, id);
        let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
        let mut seen = 0;
        for part in parts(&s.model, rl) {
            let Piece::Prism(ring, _, top) = part.piece else { continue };
            let c = ring.iter().fold(P2(0.0, 0.0), |a, p| a + *p) * (1.0 / ring.len() as f64);
            let rail = path::height_at(&path, c, 0.0, None).unwrap();
            seen += 1;
            // Into the rail (50 deep), or to its underside: no gap.
            assert!(top.at(c) > rail - 25.0 * 1.75 && top.at(c) < rail + 25.0, "{c:?}: {} under {rail}", top.at(c));
        }
        assert!(seen > 30);
    }

    #[test]
    fn every_baluster_stands_on_the_tread_under_it_or_lifted_its_bottom_offset_over_the_nosing_line_wherever_across_the_railing_it_is() {
        let mut s = Session::new();
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90, "width": 1200}))["id"].as_u64().unwrap();
        let each = 3000.0 / 17.0;
        let tread = |y: f64| (y / 280.0 - 0.5).round() + 1.0;
        // The nosing line: through each tread's front edge, a riser over the tread at its back.
        let nosing = |y: f64| (y / 280.0 + 1.0) * each;
        for (offset, lift) in [(0.0, 0.0), (40.0, 0.0), (-40.0, 0.0), (40.0, 30.0), (0.0, -20.0), (80.0, 0.0), (-80.0, 25.0)] {
            run(
                &mut s,
                "type",
                json!({"category": "railing", "name": "Bars", "rails": [{"name": "Top", "width": 50, "height": 900}],
                "posts": [{"name": "Bar", "kind": "baluster", "width": 15, "spacing": 110, "offset": offset,
                    "bottom_offset": lift, "top": "Top"}]}),
            );
            for side in ["left", "right"] {
                let id = run(&mut s, "railing", json!({"host": stair, "side": side, "type": "Bars"}))["ids"][0].as_u64().unwrap();
                let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
                let bars: Vec<(P2, f64)> = parts(&s.model, rl)
                    .iter()
                    .filter(|p| p.at.kind == RailingPartKind::Baluster)
                    .map(|p| {
                        let (ring, bottom, _) = p.piece.prisms()[0].clone();
                        (geom::centroid(&ring), bottom.z)
                    })
                    .collect();
                // Those wholly over a tread, clear of its nosing by more than half a bar.
                let over: Vec<&(P2, f64)> = bars
                    .iter()
                    .filter(|(c, _)| c.1 > 10.0 && c.1 < 4470.0 && (c.1 / 280.0 - (c.1 / 280.0).round()).abs() * 280.0 > 10.0)
                    .collect();
                assert!(over.len() > 20, "{bars:?}");
                for (c, z) in over {
                    // Lifted, it is as far over the nosing line as a rail that high, never through it; else on its tread.
                    let want = if lift > 0.0 { nosing(c.1) + lift } else { tread(c.1) * each + lift };
                    assert!((z - want).abs() < 1e-6, "{side}, offset {offset}, {lift} up: {z} at {c:?}, wanted {want}");
                }
                run(&mut s, "delete", json!({"ids": [id]}));
            }
        }
    }

    #[test]
    fn balusters_lifted_as_high_as_a_bottom_rail_stand_on_it_along_flights_landings_and_corners_never_through_it() {
        // The stair of a user's project: three flights turning on two landings, a stick railing each side with a rail
        // 150 high and balusters 150 off the stair.
        let mut s = Session::new();
        let stair = run(
            &mut s,
            "stair",
            json!({"start": [-4780, 1340], "path": [{"to": [-3610, 1340]}, {"to": [-3610, 2830]}, {"to": [-3610, 3420]}, {"to": [2440, 3420]}],
                "width": 1000, "riser": 180, "tread": 280}),
        )["id"]
            .as_u64()
            .unwrap();
        run(
            &mut s,
            "type",
            json!({"category": "railing", "name": "Stick", "height": 1000, "spacing": 120,
                "rails": [{"name": "Top Rail", "width": 50, "depth": 50, "height": 1000}, {"name": "Rail", "width": 40, "depth": 40, "height": 150}],
                "posts": [{"name": "Baluster", "kind": "baluster", "width": 20, "depth": 20, "spacing": 120, "bottom_offset": 150, "top": "Top Rail"},
                    {"name": "Post", "kind": "post", "width": 60, "depth": 60, "spacing": 1200, "steps": 3, "top": "Top Rail"}]}),
        );
        for side in ["left", "right"] {
            let id = run(&mut s, "railing", json!({"host": stair, "side": side, "type": "Stick"}))["ids"][0].as_u64().unwrap();
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let all = parts(&s.model, rl);
            let rail: Vec<P3> = all
                .iter()
                .filter(|p| p.at.kind == RailingPartKind::Rail && p.at.name == "Rail")
                .flat_map(|p| match &p.piece {
                    Piece::Sweep { path, .. } => path.clone(),
                    _ => Vec::new(),
                })
                .collect();
            // The rail's middle over plan point `c`: on the nearest piece of its centre line.
            let middle = |c: P2| -> f64 {
                let mut best = (f64::INFINITY, f64::NAN);
                for w in rail.windows(2) {
                    let (a, b) = (P2(w[0][0], w[0][1]), P2(w[1][0], w[1][1]));
                    let ab = b - a;
                    let t = if ab.dot(ab) > 1e-9 { ((c - a).dot(ab) / ab.dot(ab)).clamp(0.0, 1.0) } else { 0.0 };
                    let d = (a + ab * t).dist(c);
                    if d < best.0 {
                        best = (d, w[0][2] + (w[1][2] - w[0][2]) * t);
                    }
                }
                best.1
            };
            let bars: Vec<(P2, f64)> = all
                .iter()
                .filter(|p| p.at.kind == RailingPartKind::Baluster)
                .map(|p| {
                    let (ring, bottom, _) = p.piece.prisms()[0].clone();
                    (geom::centroid(&ring), bottom.z)
                })
                .collect();
            assert!(bars.len() > 30, "{side}: {bars:?}");
            for (c, z) in &bars {
                let m = middle(*c);
                assert!(*z >= m, "{side}: a baluster at {c:?} starts at {z}, below the bottom rail's middle {m}");
            }
            run(&mut s, "delete", json!({"ids": [id]}));
        }
    }

    #[test]
    fn a_new_project_has_a_stick_railing_and_a_glass_panel_railing_in_light_grey() {
        let mut s = Session::new();
        let grey = s.model.materials.get("RAL 7035 Light grey").cloned().expect("the grey");
        assert_eq!((grey.color, grey.cut, grey.surface), ([197, 199, 196], Pattern::Solid, Pattern::Solid));
        assert_eq!((grey.cut_color, grey.surface_color), (Some([197, 199, 196]), Some([197, 199, 196])));
        let stick = s.model.types.railing.get("Stick Railing - 1000mm").cloned().expect("the stick railing");
        let names = |t: &RailingType| -> Vec<(String, f64, String)> {
            t.rails.iter().map(|r| (r.name.clone(), r.height, r.material.clone())).collect()
        };
        assert_eq!(
            names(&stick),
            [("Top Rail".into(), 1000.0, "RAL 7035 Light grey".into()), ("Rail".into(), 150.0, "RAL 7035 Light grey".into())]
        );
        let bar = stick.posts.iter().find(|p| p.kind == PostKind::Baluster).expect("balusters");
        assert_eq!((bar.width, bar.spacing, bar.bottom_offset, bar.top.as_deref()), (20.0, 120.0, 150.0, Some("Top Rail")));
        let post = stick.posts.iter().find(|p| p.kind == PostKind::Post).expect("posts");
        assert_eq!((post.width, post.spacing, post.steps), (60.0, 1200.0, 3));
        let glass = s.model.types.railing.get("Panel Railing - 1000mm").cloned().expect("the panel railing");
        let panel = glass.panel.clone().expect("a panel");
        assert_eq!(
            (panel.thickness, panel.bottom, panel.material.as_str(), panel.top.as_deref()),
            (12.0, 100.0, "Glass", Some("Top Rail"))
        );
        assert!(glass.posts.iter().all(|p| p.kind == PostKind::Post));
        // Each stands along a stair with every part it has.
        let stair = run(&mut s, "stair", json!({"start": [0, 0], "angle": 90}))["id"].as_u64().unwrap();
        for (name, kinds) in [
            ("Stick Railing - 1000mm", vec![RailingPartKind::Rail, RailingPartKind::Post, RailingPartKind::Baluster]),
            ("Panel Railing - 1000mm", vec![RailingPartKind::Rail, RailingPartKind::Post, RailingPartKind::Panel]),
        ] {
            let id = run(&mut s, "railing", json!({"host": stair, "side": "left", "type": name}))["ids"][0].as_u64().unwrap();
            let Some(Element::Railing(rl)) = s.model.elements.get(id) else { panic!() };
            let all = parts(&s.model, rl);
            for k in kinds {
                assert!(all.iter().any(|p| p.at.kind == k && !p.material.is_empty()), "{name}: no {k:?} {all:?}");
            }
        }
    }
}
