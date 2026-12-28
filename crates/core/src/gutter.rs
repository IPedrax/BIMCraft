//! Gutters (Revit's Roof: Gutter): a profile family's cross-section carried along a roof's level eaves, hung on the
//! horizontal edge that was picked there, as Revit hangs one on the edge clicked: the roof's edge at its underside (`on:
//! bottom`) or its top (`top`), or an edge of the fascia that runs along that eave (`fascia`, the `corner` of its profile:
//! each corner of a fascia's outline is an edge along the eave). Each gutter is the roof's own (`Roof::gutters`), names the
//! edges of its footprint it runs along, and is worked out from the roof and its fascias whenever it is drawn, so it follows
//! the roof's footprint, overhang, slope, level and offset, and the fascia's profile and offsets. Where the fascia it hangs
//! on is gone, or its corner, it hangs on the roof's edge at the underside instead.
//!
//! As in Revit, a gutter is of a gutter type ([`GutterType`], `types.gutter`), which holds the profile family's type it
//! carries and its material; the Type Selector picks it. Gutters are Roofs > Gutters (`roofgutter`), a subcategory a view
//! shows or hides, and `schedule {category: gutter}` lists them.
//!
//! The profile's origin sits on that edge, +x out from the roof and +y up. Two gutter runs mitre where their ends meet when
//! they are the same gutter (the same gutter type, host, flips, angle and offsets) and their origins are at the
//! same place (x, y and z). They may be runs of one gutter, of two on one roof, or of gutters on two roofs. A gutter never
//! mitres with a fascia or a wall sweep. There is no switch for it: anything else is cut square to the run, and closed by an
//! end cap: a plate across the trough, what the profile holds water in, up to its lower lip ([`trough`]).

pub(crate) mod starters;

use serde::{Deserialize, Serialize};

use crate::geom::{P2, Region};
use crate::ids::Id;
use crate::model::{Element, Model, Roof, TOL};
use crate::view3d::P3;
use crate::walls::sweeps::{Built, across};

/// How many gutters one roof holds.
pub const MAX_GUTTERS: usize = 64;
/// The most triangles a roof's gutters make together, as many as a family may have: past it, the gutters after are left out.
pub const MAX_GUTTER_TRIANGLES: usize = crate::family::MAX_TRIANGLES;

/// How thick an end cap is drawn, in mm, inside the end of the run it closes: a sheet, which adds nothing to its length.
pub const CAP: f64 = 2.0;
/// The least of its profile's height a trough is deep: less is a groove of the profile's, not a trough.
const TROUGH_SHARE: f64 = 0.125;
/// How far in from a dormer cut's notch the gutter's outlet stays, mm: half a wide downspout and the end cap.
const NOTCH_CLEAR: f64 = 60.0;

/// The horizontal edge a gutter hangs on along an eave: the roof's edge at its underside or at its top, or an edge (a
/// corner of the outline) of the fascia that runs there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GutterOn {
    #[default]
    Bottom,
    Top,
    Fascia,
}

/// A gutter type, as Revit's Gutter type: the profile family's type its gutters carry (`profile`, `profile_type`) and their
/// `material` (none, the roof's look). Its gutters place it; the Type Selector picks it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GutterType {
    pub profile: String,
    pub profile_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
}

impl GutterType {
    /// The names it holds of library entries.
    pub(crate) fn names_mut(&mut self, f: &mut crate::names::Sink) {
        let GutterType { profile, profile_type, material } = self;
        crate::names::profile(profile, profile_type, f);
        crate::names::material(material, crate::names::Slot::MATERIAL, f);
    }
}

/// A gutter along a roof's eaves: of gutter type `type_name` ([`GutterType`]: its profile and material), along the footprint's `edges` (numbered as
/// `gables` numbers them), its origin on the edge it hangs `on` (the fascia's `corner`; none, its outermost), moved
/// `horizontal` mm out and `vertical` mm up, its profile turned `angle` degrees about its origin (counter-clockwise, looking
/// along the run), mirrored across its y axis when `flip` (Revit's Flip About Vertical Axis) and its x axis when
/// `upside_down` (About Horizontal Axis), with a `mark`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gutter {
    /// Its id and GUID, as a part's: given when it's made, kept while it stays where it is in the roof's list.
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    #[serde(rename = "type")]
    pub type_name: String,
    pub edges: Vec<usize>,
    #[serde(default, skip_serializing_if = "is_bottom")]
    pub on: GutterOn,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner: Option<usize>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub horizontal: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub vertical: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub upside_down: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

fn is_bottom(o: &GutterOn) -> bool {
    *o == GutterOn::Bottom
}

impl crate::library::HasPart for Gutter {
    fn ident(&mut self) -> (&mut Id, &mut crate::ids::Guid) {
        (&mut self.id, &mut self.guid)
    }
}

/// How far a gutter's angle may turn it either way, in degrees.
pub const MAX_ANGLE: f64 = 360.0;

/// How far a gutter may be moved off the edge it hangs on, either way, in mm: an offset is a gutter set off its edge, not
/// one put somewhere else in the model.
pub const MAX_OFFSET: f64 = 10_000.0;

impl Gutter {
    /// Whether it and `o` are the same gutter, so their runs mitre where their origins meet.
    fn same(&self, o: &Gutter) -> bool {
        self.type_name == o.type_name
            && self.flip == o.flip
            && self.upside_down == o.upside_down
            && self.on == o.on
            && self.corner == o.corner
            && (self.angle - o.angle).abs() <= 1e-9
            && (self.horizontal - o.horizontal).abs() <= TOL
            && (self.vertical - o.vertical).abs() <= TOL
    }
}

/// One straight run of a gutter: where its eave starts and ends, how far out from it its origin stands (on a fascia), and
/// how high.
#[derive(Clone, Copy)]
pub(crate) struct Run {
    a: P2,
    b: P2,
    out: f64,
    z: f64,
}

/// Where on roof `r`'s eave `k` a gutter hung `on` (a fascia's `corner`) has its origin: how far out from the roof's edge,
/// and how high. A fascia's corner: the one named while the fascia has it, else its outermost (the highest of those).
fn origin(m: &Model, r: &Roof, k: usize, on: GutterOn, corner: Option<usize>) -> (f64, f64) {
    let all = if on == GutterOn::Fascia { crate::fascia::corners(m, r, k) } else { Vec::new() };
    origin_among(m, r, k, on, corner, &all)
}

/// [`origin`], with the corners of the fascia along eave `k` worked out already (`all`, [`crate::fascia::corners`]): what
/// the Gutter tool's hover asks of every corner of an eave, which works the fascia's profile out once for them all.
fn origin_among(m: &Model, r: &Roof, k: usize, on: GutterOn, corner: Option<usize>, all: &[(f64, f64)]) -> (f64, f64) {
    // On that eave's own edge as its cut ends it, at its own height; hung plumb whatever the cut's tilt, to hold water.
    let edge = |at| {
        let on = crate::fascia::eave_origin(m, r, k, at);
        (-on.inward, on.z)
    };
    match on {
        GutterOn::Bottom => edge(crate::fascia::FasciaAt::Bottom),
        GutterOn::Top => edge(crate::fascia::FasciaAt::Top),
        GutterOn::Fascia => {
            let outer = || {
                all.iter().copied().fold(None, |b: Option<(f64, f64)>, q| match b {
                    Some(b) if b.0 > q.0 + TOL || ((b.0 - q.0).abs() <= TOL && b.1 >= q.1) => Some(b),
                    _ => Some(q),
                })
            };
            corner.and_then(|c| all.get(c).copied()).or_else(outer).unwrap_or_else(|| edge(crate::fascia::FasciaAt::Bottom))
        }
    }
}

/// Gutter `g`'s runs on roof `r`: one for each of its edges that is a level eave of the roof now (one that isn't, a roof
/// edited under it, is left out until it is again), each on the edge it hangs on there.
fn runs(m: &Model, r: &Roof, g: &Gutter) -> Vec<Run> {
    // As far along each edge as its own slope reaches, as a fascia's.
    let along = crate::fascia::edge_runs(m, r);
    g.edges
        .iter()
        .filter(|k| crate::fascia::not_an_eave(m, r, **k).is_none())
        .filter_map(|k| {
            let (a, b) = along.get(*k).copied().flatten()?;
            let (out, z) = origin(m, r, *k, g.on, g.corner);
            // Stopped each side of a dormer cut's notch.
            Some(crate::dormer_cut::past_notches(r, a, b).into_iter().map(move |(a, b)| Run { a, b, out, z }))
        })
        .flatten()
        .collect()
}

/// Why gutter `g` can't hang where it is set to along roof `r`'s eaves now, if it can't: `on: fascia` along an eave with no
/// fascia, or a `corner` that eave's fascia hasn't. What a command that sets them checks; a fascia edited or taken off
/// later is no error, and the gutter hangs on the outermost corner, else the roof's underside, until it fits again.
pub fn unhung(m: &Model, r: &Roof, g: &Gutter) -> Option<String> {
    if g.on != GutterOn::Fascia {
        return None;
    }
    g.edges.iter().filter(|k| crate::fascia::not_an_eave(m, r, **k).is_none()).find_map(|k| {
        let corners = crate::fascia::corners(m, r, *k).len();
        match g.corner {
            _ if corners == 0 => {
                Some(format!("edge {k} has no fascia to hang it on; add a fascia there first, or hang it `on: bottom` or `top`"))
            }
            Some(c) if c >= corners => {
                Some(format!("edge {k}'s fascia has no corner {c}: its outline has {corners} corners, 0 to {}", corners - 1))
            }
            _ => None,
        }
    })
}

/// How long gutter `n` of roof `id` is: its runs along their eaves, end to end, in mm (Revit's Length).
pub fn length(m: &Model, id: Id, n: usize) -> f64 {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return 0.0 };
    r.gutters.get(n).map_or(0.0, |g| runs(m, r, g).iter().map(|x| x.a.dist(x.b)).sum())
}

/// Which of roof `id`'s gutters point `p` lies on, within `reach` mm (at most 1 m) of one of its triangles: the nearest, as a
/// click in a 3D view selects a gutter rather than its roof. None off them all, or of a point not finite.
pub fn which(m: &Model, id: Id, p: P3, reach: f64) -> Option<usize> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return None };
    if !reach.is_finite() || p.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut best: Option<(f64, usize)> = None;
    for (i, g) in r.gutters.iter().enumerate() {
        for t in preview(m, id, g) {
            let miss = crate::fascia::tri_distance(p, &t);
            if miss <= reach.clamp(0.0, 1000.0) && best.is_none_or(|(d, _)| miss < d) {
                best = Some((miss, i));
            }
        }
    }
    best.map(|(_, i)| i)
}

/// The gutters a build of roof `r`'s may mitre with, with their runs, worked out once for the build rather than again at
/// each end it mitres.
pub(crate) type Everyone<'a> = Vec<(&'a Gutter, Vec<Run>)>;

/// The gutters, on any roof, that the gutters `ours` of roof `r` may meet: the same as one of `ours` (only those mitre), on
/// a roof whose footprint's box reaches `r`'s (a run's ends are its footprint's corners, so a roof apart has none to meet).
/// So building every roof costs as the roofs and their neighbours do, not the square of the roofs.
pub(crate) fn everyone<'a>(m: &'a Model, r: &Roof, ours: &[&Gutter]) -> Everyone<'a> {
    let boxed = |ring: &[P2]| {
        ring.iter()
            .fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(x0, y0, x1, y1), p| (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1)))
    };
    let (x0, y0, x1, y1) = boxed(&r.boundary);
    let mut all = Vec::new();
    for rid in m.rare("roof") {
        let Some(Element::Roof(o)) = m.elements.get(rid) else { continue };
        if !o.gutters.iter().any(|g| ours.iter().any(|h| h.same(g))) {
            continue;
        }
        let (a0, b0, a1, b1) = boxed(&o.boundary);
        if a0 > x1 + TOL || a1 < x0 - TOL || b0 > y1 + TOL || b1 < y0 - TOL {
            continue;
        }
        all.extend(o.gutters.iter().filter(|g| ours.iter().any(|h| h.same(g))).map(|g| (g, runs(m, o, g))));
    }
    all
}

/// The way the run of the same gutter that meets a run of `g` going `d` end to end at `at`, `out` from it and at height `z`,
/// runs, if one does: `g`'s own runs on its roof (`mine`) first, so a run keeps its own roof's corner where another roof's
/// gutter touches it, then any roof's (`all`). `ends_here` looks for one whose run ends at `at` (it comes before), else one
/// that starts there. A run going back along the same line (the other roof's side of an edge they share) meets nothing.
fn meeting(mine: &[Run], all: &Everyone<'_>, g: &Gutter, (at, d): (P2, P2), out: f64, z: f64, ends_here: bool) -> Option<P2> {
    let theirs = all.iter().filter(|(o, _)| o.same(g)).flat_map(|(_, runs)| runs);
    mine.iter().chain(theirs).find_map(|run| {
        let end = if ends_here { run.b } else { run.a };
        let way = (run.b - run.a).unit();
        (end.dist(at) <= TOL && (run.z - z).abs() <= TOL && (run.out - out).abs() <= TOL && way.dot(d) > -0.99).then_some(way)
    })
}

/// The trough of a gutter's profile as it is `placed` (its +y up): what water would fill in it, up to the lower of its two
/// lips, counter-clockwise. The largest where the profile has several. None where it holds none that is a fair share of the
/// profile's height ([`TROUGH_SHARE`]): a profile drawn solid, even with a groove in its top, turned over or open at the back.
///
/// From each low point of an outline the water rises until it spills over the lower of the highest points either way along the
/// outline, before the outline goes down past that low point again.
fn trough(placed: &[Region]) -> Option<Vec<P2>> {
    let ys = || placed.iter().flat_map(|r| r.outer.iter().map(|q| q.1));
    let height = ys().fold(f64::MIN, f64::max) - ys().fold(f64::MAX, f64::min);
    let mut best: Option<(f64, Vec<P2>)> = None;
    for region in placed {
        let mut ring = region.outer.clone();
        if crate::geom::area(&ring) < 0.0 {
            ring.reverse();
        }
        let n = ring.len();
        for (i, low) in ring.iter().enumerate() {
            // The outline from its low point round to it again, forwards and backwards.
            let ways = [true, false].map(|on| (1..n).map(move |k| if on { (i + k) % n } else { (i + n - k) % n }));
            let [ahead, back] = ways.map(|w| w.filter_map(|k| ring.get(k).copied()).collect::<Vec<P2>>());
            if [&ahead, &back].iter().any(|w| w.first().is_none_or(|q| q.1 < low.1 - 1e-9)) {
                continue;
            }
            let rise = |way: &[P2]| way.iter().take_while(|q| q.1 >= low.1 - 1e-9).fold(low.1, |t, q| t.max(q.1));
            let level = rise(&ahead).min(rise(&back));
            if level - low.1 < TROUGH_SHARE * height {
                continue;
            }
            let mut pool = shore(*low, &back, level);
            pool.reverse();
            pool.push(*low);
            pool.extend(shore(*low, &ahead, level));
            // The outline goes counter-clockwise round the metal, so clockwise round the water in it.
            let size = -crate::geom::area(&pool);
            if size > TOL && best.as_ref().is_none_or(|(s, _)| size > *s) {
                pool.reverse();
                best = Some((size, pool));
            }
        }
    }
    best.map(|(_, pool)| pool)
}

/// The outline along `way` from `low` up to where it first reaches `level`, that point included.
fn shore(low: P2, way: &[P2], level: f64) -> Vec<P2> {
    let mut out = Vec::new();
    let mut from = low;
    for q in way {
        if q.1 >= level - 1e-9 {
            let t = if q.1 - from.1 > 1e-9 { ((level - from.1) / (q.1 - from.1)).clamp(0.0, 1.0) } else { 1.0 };
            out.push(from + (*q - from) * t);
            break;
        }
        out.push(*q);
        from = *q;
    }
    out
}

/// Gutter `g` of roof `r`, worked out: one piece for each run, its ends mitred where the same gutter meets them, else square
/// and closed by an end cap.
fn mesh(m: &Model, all: &Everyone<'_>, r: &Roof, g: &Gutter) -> Result<Vec<Built>, String> {
    let t = m.types.gutter.get(&g.type_name).ok_or("no gutter type")?;
    let regions = m.profile_outline(&t.profile, &t.profile_type).ok_or("no profile")??;
    let (angle, flip) = turned(g);
    let mut out = Vec::new();
    let mine = runs(m, r, g);
    for run in &mine {
        let placed = crate::family::profile::placed(regions.to_vec(), P2(run.out + g.horizontal, g.vertical), angle, flip);
        let (lo, hi, bottom, top) = placed
            .iter()
            .flat_map(|x| x.outer.iter())
            .fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(lo, hi, b, t), q| (lo.min(q.0), hi.max(q.0), b.min(q.1), t.max(q.1)));
        if lo > hi {
            return Err("no profile".into());
        }
        let d = (run.b - run.a).unit();
        let before = meeting(&mine, all, g, (run.a, d), run.out, run.z, true);
        let after = meeting(&mine, all, g, (run.b, d), run.out, run.z, false);
        let at = |p: P2| [p.0, p.1, run.z];
        let flat = |v: P2| [v.0, v.1, 0.0];
        let sweep =
            |xa: P2, xb: P2| crate::family::forms::sweep_run(&placed, (at(run.a), flat(xa)), (at(run.b), flat(xb)), [0.0, 0.0, 1.0]);
        // A mitre that can't be swept (a run met at too sharp a turn) leaves that run cut square, not the whole gutter unbuilt.
        let (mut xa, mut xb) = (across(before.unwrap_or(d), d), across(d, after.unwrap_or(d)));
        let mut free = (before.is_none(), after.is_none());
        let mut tris = match sweep(xa, xb) {
            Ok(t) => t,
            Err(_) => {
                free = (true, true);
                (xa, xb) = (across(d, d), across(d, d));
                sweep(xa, xb)?
            }
        };
        if (free.0 || free.1)
            && let Some(outer) = trough(&placed)
        {
            let plate = [Region { outer, holes: Vec::new() }];
            let x = flat(across(d, d));
            let thick = d * CAP.min(run.a.dist(run.b) / 2.0);
            for (closes, from, to) in [(free.0, run.a, run.a + thick), (free.1, run.b - thick, run.b)] {
                if closes {
                    tris.extend(crate::family::forms::sweep_run(&plate, (at(from), x), (at(to), x), [0.0, 0.0, 1.0])?);
                }
            }
        }
        let mut footprint = vec![run.a + xa * lo, run.b + xb * lo, run.b + xb * hi, run.a + xa * hi];
        if crate::geom::area(&footprint) < 0.0 {
            footprint.reverse();
        }
        out.push(Built { tris, material: t.material.clone(), footprint, bottom: run.z + bottom, top: run.z + top, arc: None });
    }
    Ok(out)
}

/// Where the gutter of roof `r` nearest `at` in plan (along eave `edge`, when given) lets its water out there: the middle of the
/// lowest of its trough, or of its underside where it holds none.
pub(crate) fn outlet(m: &Model, r: &Roof, at: P2, edge: Option<usize>) -> Option<crate::downspout::Outlet> {
    let mut best: Option<(f64, &Gutter, usize, [P2; 3])> = None;
    if r.gutters.is_empty() {
        return None;
    }
    let along = crate::fascia::edge_runs(m, r);
    for g in &r.gutters {
        for &k in g.edges.iter().filter(|k| edge.is_none_or(|e| e == **k)) {
            if crate::fascia::not_an_eave(m, r, k).is_some() {
                continue;
            }
            let Some((a, b)) = along.get(k).copied().flatten().filter(|(a, b)| a.dist(*b) > TOL) else { continue };
            let whole = (a, b);
            for (a, b) in crate::dormer_cut::past_notches(r, a, b) {
                let gap = crate::geom::dist_to_segment(at, a, b);
                if best.as_ref().is_none_or(|(near, ..)| gap < near - TOL) {
                    // A dormer cut's notch ends the gutter short of the eave's end: its water leaves clear of the end cap there.
                    let (d, clear) = ((b - a).unit(), NOTCH_CLEAR.min(a.dist(b) / 2.0));
                    let (from, to) = (if a.dist(whole.0) > TOL { clear } else { 0.0 }, if b.dist(whole.1) > TOL { clear } else { 0.0 });
                    let along = (at - a).dot(d).clamp(from, a.dist(b) - to);
                    best = Some((gap, g, k, [a, b, a + d * along]));
                }
            }
        }
    }
    let (_, g, k, [a, b, at]) = best?;
    Some(outlet_on(m, r, g, k, (a, b), mouth(m, g)?, at))
}

/// Where gutter `g`'s profile lets its water out, from its origin: the middle of the lowest of its trough, or of its underside
/// where it holds none; and the lowest of its underside. The same along each of its eaves, so worked out once for them all.
pub(crate) fn mouth(m: &Model, g: &Gutter) -> Option<(P2, P2)> {
    let t = m.types.gutter.get(&g.type_name)?;
    let regions = m.profile_outline(&t.profile, &t.profile_type)?.ok()?.to_vec();
    let (angle, flip) = turned(g);
    let placed = crate::family::profile::placed(regions, P2(g.horizontal, g.vertical), angle, flip);
    let under = placed.iter().flat_map(|x| x.outer.iter().copied()).collect::<Vec<P2>>();
    let lowest = |ring: &[P2]| {
        let low = ring.iter().map(|q| q.1).fold(f64::MAX, f64::min);
        let flat = ring.iter().filter(|q| q.1 <= low + 1.0).map(|q| q.0);
        let (x0, x1) = flat.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
        (low < f64::MAX).then_some(P2((x0 + x1) / 2.0, low))
    };
    let base = lowest(&under)?;
    Some((trough(&placed).as_deref().and_then(lowest).unwrap_or(base), base))
}

/// [`outlet`] of gutter `g` along its eave `k`, whose run from `a` to `b` and whose [`mouth`] are known already.
pub(crate) fn outlet_on(
    m: &Model,
    r: &Roof,
    g: &Gutter,
    k: usize,
    (a, b): (P2, P2),
    (water, base): (P2, P2),
    at: P2,
) -> crate::downspout::Outlet {
    let corners = crate::fascia::corners(m, r, k);
    let (out, z) = origin_among(m, r, k, g.on, g.corner, &corners);
    let fascia = corners.iter().map(|c| c.1).fold(f64::MAX, f64::min);
    // Hung on the roof's top edge or high on a fascia, the gutter stands above the roof's underside there.
    let (_, roof) = origin(m, r, k, GutterOn::Bottom, None);
    let (d, len) = ((b - a).unit(), a.dist(b));
    crate::downspout::Outlet {
        edge: k,
        ends: [a, b],
        at: a + d * (at - a).dot(d).clamp(0.0, len),
        out: out + water.0,
        z: z + water.1,
        bottom: (z + base.1).min(fascia).min(roof),
    }
}

/// How gutter `g`'s profile is turned and whether it is mirrored: upside down is mirrored across its x axis, which is turned
/// half round and mirrored across its y, as a fascia is.
fn turned(g: &Gutter) -> (f64, bool) {
    (g.angle + if g.upside_down { 180.0 } else { 0.0 }, g.flip != g.upside_down)
}

/// Roof `id`'s gutters worked out ([`Built`], a piece for each run): those that can't be built left out, and those past
/// [`MAX_GUTTER_TRIANGLES`] together.
pub(crate) fn built(m: &Model, id: Id) -> Vec<Built> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Vec::new() };
    let ours: Vec<&Gutter> = r.gutters.iter().collect();
    let all = everyone(m, r, &ours);
    let mut total = 0;
    let mut out = Vec::new();
    for b in r.gutters.iter().filter_map(|g| mesh(m, &all, r, g).ok()) {
        total += b.iter().map(|x| x.tris.len()).sum::<usize>();
        if total > MAX_GUTTER_TRIANGLES {
            break;
        }
        out.extend(b);
    }
    out
}

/// How many triangles roof `id`'s gutters would make together, uncapped: what a command checks against
/// [`MAX_GUTTER_TRIANGLES`] before it adds one.
pub(crate) fn triangles(m: &Model, id: Id) -> usize {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return 0 };
    let ours: Vec<&Gutter> = r.gutters.iter().collect();
    let all = everyone(m, r, &ours);
    r.gutters.iter().filter_map(|g| mesh(m, &all, r, g).ok()).flatten().map(|b| b.tris.len()).sum()
}

/// What gutter `g` would be on roof `id` were it added: its triangles, as a tool shows one before the click.
pub fn preview(m: &Model, id: Id, g: &Gutter) -> Vec<[P3; 3]> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Vec::new() };
    mesh(m, &everyone(m, r, &[g]), r, g).map(|b| b.into_iter().flat_map(|b| b.tris).collect()).unwrap_or_default()
}

/// The edge along eave `k` of roof `id` a gutter hung `on` (a fascia's `corner`) would have its origin on: the line the
/// Gutter tool lights under the cursor.
pub fn host_line(m: &Model, id: Id, k: usize, on: GutterOn, corner: Option<usize>) -> Option<[P3; 2]> {
    let Some(Element::Roof(r)) = m.elements.get(id) else { return None };
    crate::fascia::not_an_eave(m, r, k).is_none().then_some(())?;
    let all = if on == GutterOn::Fascia { crate::fascia::corners(m, r, k) } else { Vec::new() };
    line_among(m, r, k, crate::fascia::edge_runs(m, r).get(k).copied().flatten()?, on, corner, &all)
}

/// [`host_line`] on an eave already known to be one, its run from `a` to `b` and the corners of its fascia worked out already
/// (`all`).
fn line_among(m: &Model, r: &Roof, k: usize, (a, b): (P2, P2), on: GutterOn, corner: Option<usize>, all: &[(f64, f64)]) -> Option<[P3; 2]> {
    let (out, z) = origin_among(m, r, k, on, corner, all);
    let d = (b - a).unit();
    let n = P2(d.1, -d.0) * out;
    Some([[a.0 + n.0, a.1 + n.1, z], [b.0 + n.0, b.1 + n.1, z]])
}

/// The horizontal edge a gutter can hang on nearest pixel `at` of a 3D view seen by `cam`, within `within` pixels, of the
/// roofs `shown`: a roof's eave at its underside or top, or an edge of the fascia there (a corner of its outline), as the
/// roof's id, the eave's number, which, and the fascia's corner. Of two as near, the nearer the camera; what the Gutter
/// tool picks, as Revit hangs a gutter on the edge clicked.
pub fn host_at(
    m: &Model,
    cam: &crate::view3d::Camera,
    at: (f64, f64),
    within: f64,
    shown: &dyn Fn(Id) -> bool,
) -> Option<(Id, usize, GutterOn, Option<usize>)> {
    let mut best: Option<(f64, f64, Id, usize, GutterOn, Option<usize>)> = None;
    for rid in m.rare("roof") {
        let Some(Element::Roof(r)) = m.elements.get(rid) else { continue };
        if !shown(rid) {
            continue;
        }
        let along = crate::fascia::edge_runs(m, r);
        for k in crate::fascia::eaves(m, r) {
            let Some(run) = along.get(k).copied().flatten() else { continue };
            // The fascia's profile worked out once for the eave, not again for each of its corners.
            let all = crate::fascia::corners(m, r, k);
            let hosts =
                [(GutterOn::Bottom, None), (GutterOn::Top, None)].into_iter().chain((0..all.len()).map(|c| (GutterOn::Fascia, Some(c))));
            for (on, corner) in hosts {
                let Some([p, q]) = line_among(m, r, k, run, on, corner, &all) else { continue };
                let (p, q) = (cam.project(p), cam.project(q));
                if ![p.0, p.1, p.2, q.0, q.1, q.2].iter().all(|v| v.is_finite()) {
                    continue;
                }
                let gap = crate::geom::dist_to_segment(P2(at.0, at.1), P2(p.0, p.1), P2(q.0, q.1));
                let near = p.2.max(q.2);
                if gap <= within && best.is_none_or(|(bg, bn, ..)| gap < bg - 0.5 || (gap <= bg + 0.5 && near > bn)) {
                    best = Some((gap, near, rid, k, on, corner));
                }
            }
        }
    }
    best.map(|(.., id, k, on, corner)| (id, k, on, corner))
}

/// How near an edge, in pixels, the cursor is right on it: it is the edge meant, whichever the run is on.
const RIGHT_ON: f64 = 3.0;

/// What a click at pixel `at` hangs a gutter of type `type_name` on: the edge [`host_at`] finds, but on the same edge of its
/// eave (its underside, its top or its fascia's corner) as the gutter `hung` the clicks go on with, and else on its underside
/// rather than its top, so that the gutters of neighbouring eaves meet at the corner. Right on another edge, or where that
/// edge has a gutter of the type already, which the click takes off, it is the edge found.
pub fn host_for(
    m: &Model,
    cam: &crate::view3d::Camera,
    at: (f64, f64),
    within: f64,
    shown: &dyn Fn(Id) -> bool,
    type_name: &str,
    hung: Option<(Id, crate::ids::Guid)>,
) -> Option<(Id, usize, GutterOn, Option<usize>)> {
    let found = host_at(m, cam, at, within, shown)?;
    let (id, k, on, corner) = found;
    let Some(Element::Roof(r)) = m.elements.get(id) else { return Some(found) };
    let run = hung.filter(|(roof, _)| *roof == id).and_then(|(_, guid)| r.gutters.iter().find(|g| g.guid == guid));
    let same = match run.filter(|g| g.type_name == type_name) {
        Some(g) => (g.on, g.corner),
        None if on == GutterOn::Top => (GutterOn::Bottom, None),
        None => return Some(found),
    };
    let has = r.gutters.iter().any(|g| g.type_name == type_name && g.on == on && g.corner == corner && g.edges.contains(&k));
    let gap = |on, corner| -> Option<f64> {
        let [p, q] = host_line(m, id, k, on, corner)?.map(|p| cam.project(p));
        let gap = crate::geom::dist_to_segment(P2(at.0, at.1), P2(p.0, p.1), P2(q.0, q.1));
        gap.is_finite().then_some(gap)
    };
    if has || gap(on, corner).is_some_and(|g| g <= RIGHT_ON) || gap(same.0, same.1).is_none_or(|g| g > 3.0 * within) {
        return Some(found);
    }
    Some((id, k, same.0, same.1))
}

/// Why roof `r`'s gutters can't be, if they can't: too many, a number out of the model's limits, an edge named twice or
/// none, a profile that isn't a profile family of the project's or a type it hasn't, a material the library hasn't. An edge
/// that isn't a level eave now (the roof edited under it) is no error: that run isn't built until it is one again.
pub(crate) fn check(m: &Model, r: &Roof, who: &str) -> Result<(), String> {
    if r.gutters.is_empty() {
        return Ok(());
    }
    if r.gutters.len() > MAX_GUTTERS {
        return Err(format!("{who}: it has {} gutters; a roof holds up to {MAX_GUTTERS}", r.gutters.len()));
    }
    for (i, g) in r.gutters.iter().enumerate() {
        let what = format!("{who} gutter {i}");
        for (k, v) in [("horizontal", g.horizontal), ("vertical", g.vertical)] {
            if !v.is_finite() || v.abs() > MAX_OFFSET {
                return Err(format!("{what}: `{k}` moves it off its edge, in mm from -{MAX_OFFSET} to {MAX_OFFSET}, not {v}"));
            }
        }
        if !g.angle.is_finite() || g.angle.abs() > MAX_ANGLE {
            return Err(format!("{what}: `angle` turns its profile from -{MAX_ANGLE}° to {MAX_ANGLE}°, not {}", g.angle));
        }
        if g.edges.is_empty() || g.edges.len() > crate::model::MAX_ROOF_POINTS {
            return Err(format!("{what}: it runs along 1 to {} of the roof's edges", crate::model::MAX_ROOF_POINTS));
        }
        for (n, k) in g.edges.iter().enumerate() {
            if g.edges[..n].contains(k) {
                return Err(format!("{what}: edge {k} is named twice"));
            }
        }
        // The same gutter twice along one eave would lie in itself: one gutter runs there, and takes more eaves instead.
        if let Some((j, k)) = r.gutters[..i]
            .iter()
            .enumerate()
            .filter(|(_, o)| o.same(g))
            .find_map(|(j, o)| g.edges.iter().find(|k| o.edges.contains(k)).map(|k| (j, *k)))
        {
            return Err(format!(
                "{what}: edge {k} already has the same gutter, gutter {j}; give it other eaves, or change gutter {j}'s `edges`"
            ));
        }
        if !m.types.gutter.contains_key(&g.type_name) {
            let names: Vec<&str> = m.types.gutter.keys().map(String::as_str).collect();
            return Err(format!(
                "{what}: there's no gutter type `{}` (there are: {}); make one with `type {{category: gutter, name, profile, profile_type}}`",
                g.type_name,
                names.join(", ")
            ));
        }
        if g.mark.len() > crate::model::MAX_TEXT {
            return Err(format!("{what}: `mark` is up to {} bytes", crate::model::MAX_TEXT));
        }
        if g.corner.is_some_and(|c| c > crate::model::MAX_POINTS) {
            return Err(format!("{what}: `corner` is a corner of the fascia's outline, 0 to {}", crate::model::MAX_POINTS));
        }
        if g.corner.is_some() && g.on != GutterOn::Fascia {
            return Err(format!("{what}: `corner` names a fascia's edge; give it with `on: fascia`"));
        }
    }
    Ok(())
}

/// Why the project's gutter types can't be, if they can't: a profile that isn't a profile family of the project's, a type it
/// hasn't or one with no outline, a material the library hasn't.
pub(crate) fn check_types(m: &Model) -> Result<(), String> {
    for (name, t) in &m.types.gutter {
        let what = format!("gutter type `{name}`");
        let fam = m
            .families
            .get(&t.profile)
            .ok_or_else(|| format!("{what}: there's no family `{}`; load a profile family (`category: profile`) first", t.profile))?;
        if !fam.is_profile() {
            return Err(format!("{what}: `{}` isn't a profile family (`category: profile`)", t.profile));
        }
        if !fam.types.contains_key(&t.profile_type) {
            let names: Vec<&str> = fam.types.keys().map(String::as_str).collect();
            return Err(format!("{what}: profile `{}` has no type `{}` (there are: {})", t.profile, t.profile_type, names.join(", ")));
        }
        match m.profile_outline(&t.profile, &t.profile_type).unwrap_or_else(|| Err("no profile".into())) {
            Ok(g) if !g.is_empty() => {}
            Ok(_) => {
                return Err(format!(
                    "{what}: profile `{}` type `{}` has no outline yet; draw its profile first",
                    t.profile, t.profile_type
                ));
            }
            Err(e) => return Err(format!("{what}: profile `{}` type `{}` doesn't make an outline: {e}", t.profile, t.profile_type)),
        }
        if !t.material.is_empty() && !m.materials.contains_key(&t.material) {
            return Err(format!("{what}: material `{}` isn't in the library; add it with `material`", t.material));
        }
    }
    Ok(())
}

/// `gutters` of a roof whose edges are numbered again as it follows its walls, each kept to its own as its fascias are
/// ([`crate::fascia::carried`]).
pub(crate) fn carried(gutters: &[Gutter], from: &[Vec<usize>]) -> Vec<Gutter> {
    crate::fascia::carried_edges(gutters, from, |g| &g.edges, Gutter::same).map(|(g, edges)| Gutter { edges, ..g.clone() }).collect()
}

/// After a command: the gutters of each roof it changed the footprint of numbered again for its edges now
/// ([`crate::fascia::remap_edges`], as fascias are: by where they lie when the command gave the outline again, `redrawn`), and, as in Revit, a gutter hung on a fascia taken off each eave the
/// command took the last fascia from (a fascia removed, or its segments removed); a gutter left on none goes.
pub(crate) fn keep(s: &mut crate::engine::Session, before: &Model, redrawn: bool) {
    let changed: Vec<(Id, Roof)> = s
        .model
        .rare("roof")
        .into_iter()
        .filter_map(|id| {
            let Some(Element::Roof(now)) = s.model.elements.get(id) else { return None };
            let Some(Element::Roof(old)) = before.elements.get(id) else { return None };
            let moved = old.boundary != now.boundary || old.courtyards != now.courtyards;
            (!now.gutters.is_empty() && (moved || old.fascias != now.fascias)).then(|| (id, old.clone()))
        })
        .collect();
    let mut dropped = false;
    for (id, old) in changed {
        let Some(Element::Roof(now)) = s.model.elements.get(id) else { continue };
        let fasciaed = |r: &Roof| {
            let mut all: Vec<usize> = r.fascias.iter().flat_map(|f| f.edges.iter().copied()).collect();
            all.sort_unstable();
            all.dedup();
            all
        };
        let had = crate::fascia::remap_edges(&old, now, &fasciaed(&old), redrawn);
        let has = fasciaed(now);
        let lost: Vec<usize> = had.into_iter().filter(|k| !has.contains(k)).collect();
        let edges: Vec<Vec<usize>> = now
            .gutters
            .iter()
            .map(|g| {
                let e = crate::fascia::remap_edges(&old, now, &g.edges, redrawn);
                if g.on == GutterOn::Fascia { e.into_iter().filter(|k| !lost.contains(k)).collect() } else { e }
            })
            .collect();
        if now.gutters.iter().zip(&edges).all(|(g, e)| g.edges == *e) {
            continue;
        }
        if let Some(Element::Roof(r)) = s.model_mut().elements.get_mut(id) {
            for (g, e) in r.gutters.iter_mut().zip(edges) {
                g.edges = e;
            }
            let n = r.gutters.len();
            r.gutters.retain(|g| !g.edges.is_empty());
            dropped |= r.gutters.len() < n;
        }
    }
    // A gutter gone takes its id and GUID out of the library.
    if dropped && !s.model.library_in_step() {
        s.model_mut().sync_library();
    }
}
