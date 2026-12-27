//! Wall reveals: grooves a profile family cuts along an upright wall's face, a joint, a rustication line or a drip. A reveal
//! ([`WallReveal`]) is placed as a sweep is and is the same profile turned the other way: what a sweep would stand out from
//! the face (the profile's +x), a reveal presses into the wall; what the profile has at -x cuts nothing. Each is the wall's own
//! (`Wall::reveals`), worked out as a closed mesh that cuts the wall after its openings' and niches' voids have, in a step of
//! its own, so a groove that can't be cut costs the wall nothing else.
//!
//! The same reveal on two walls meeting at a corner mitres there, as sweeps do. At an end of the wall that joins nothing it
//! runs out through the end; a door or a window it reaches has already taken the wall away, so it runs straight on through
//! the opening. A reveal cuts its wall only, and never stops a sweep: trim is set over a joint, and [`super::voids`] reads the
//! openings', niches' and cutters' voids, not these.

use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::{MAX_SWEEP_TRIANGLES, SweepFace, WallSweep, across, path::Run, right, run};
use crate::geom::{P2, Region};
use crate::ids::Id;
use crate::model::{Element, Model, TOL, Wall};
use crate::view3d::P3;
use crate::walls::{Axis, Index};

type Tri = [P3; 3];

/// A groove along a wall: profile family `profile`'s type `type_name` pressed into its `face`, its origin `height` mm over the
/// wall's base; or, `vertical`, from the wall's base to its top, `along` mm from its start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallReveal {
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    pub profile: String,
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "super::is_exterior")]
    pub face: SweepFace,
    /// Its origin over the wall's base, mm; unused by a vertical one.
    #[serde(default, skip_serializing_if = "super::is_zero")]
    pub height: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vertical: bool,
    #[serde(default, skip_serializing_if = "super::is_zero")]
    pub along: f64,
    /// How far short of the wall's start and of its end it stops, mm along the face.
    #[serde(default, skip_serializing_if = "super::is_zero")]
    pub start_offset: f64,
    #[serde(default, skip_serializing_if = "super::is_zero")]
    pub end_offset: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comments: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
}

impl crate::library::HasPart for WallReveal {
    fn ident(&mut self) -> (&mut Id, &mut crate::ids::Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl WallReveal {
    /// Profile family `profile`'s type `type_name` along the exterior face at the wall's base, nothing else said of it.
    pub fn named(profile: &str, type_name: &str) -> WallReveal {
        WallReveal::of(&WallSweep::named(profile, type_name))
    }

    /// Whether this and `o`, both of one wall, are the same groove in the same place.
    pub fn same_place(&self, o: &WallReveal) -> bool {
        let apart = if self.vertical { self.along - o.along } else { self.height - o.height };
        let alike = self.face == o.face && self.vertical == o.vertical && self.profile == o.profile && self.type_name == o.type_name;
        alike && apart.abs() <= TOL
    }

    /// The sweep that runs where it does, whose path and checks it takes.
    pub fn as_sweep(&self) -> WallSweep {
        WallSweep {
            id: self.id,
            guid: self.guid,
            face: self.face,
            height: self.height,
            vertical: self.vertical,
            along: self.along,
            start_offset: self.start_offset,
            end_offset: self.end_offset,
            comments: self.comments.clone(),
            mark: self.mark.clone(),
            ..WallSweep::named(&self.profile, &self.type_name)
        }
    }

    /// The groove where sweep `s` runs: the way back from [`WallReveal::as_sweep`], and what a tool that places either makes.
    pub fn of(s: &WallSweep) -> WallReveal {
        WallReveal {
            id: s.id,
            guid: s.guid,
            profile: s.profile.clone(),
            type_name: s.type_name.clone(),
            face: s.face,
            height: s.height,
            vertical: s.vertical,
            along: s.along,
            start_offset: s.start_offset,
            end_offset: s.end_offset,
            comments: s.comments.clone(),
            mark: s.mark.clone(),
        }
    }

    /// It once its wall runs the other way, as [`WallSweep::reversed`].
    pub(crate) fn reversed(&self, length: f64, other_face: bool) -> WallReveal {
        WallReveal::of(&self.as_sweep().reversed(length, other_face))
    }
}

/// How far a reveal's mesh stands out of the wall's face, mm, so that none of its faces lies in the wall's.
const LIP: f64 = 1.0;
/// How far it runs on past an end of the wall that joins nothing, and past the wall's base and top when vertical, mm.
const PAST: f64 = 10.0;

/// The profile of reveal `s` as it is cut: pressed in (its +x into the wall), and each edge that lies along the face carried
/// [`LIP`] out of it. An outline that doesn't reach the face is left out: it would be a hollow in the wall nobody sees.
fn pressed(m: &Model, s: &WallReveal) -> Result<Vec<Region>, String> {
    let regions = match m.profile_outline(&s.profile, &s.type_name) {
        Some(outline) => outline?.to_vec(),
        // The starter groove before the first click has put it in the project: what that click cuts.
        None => match starter(m) {
            (name, type_name, size) if name == s.profile && type_name == s.type_name && !m.families.contains_key(&name) => {
                let half = size / 2.0;
                vec![Region { outer: vec![P2(0.0, -half), P2(size, -half), P2(size, half), P2(0.0, half)], holes: Vec::new() }]
            }
            _ => return Err("its profile is gone".into()),
        },
    };
    let mut regions = crate::family::profile::placed(regions, P2(0.0, 0.0), 0.0, true);
    if !regions.iter().flat_map(|r| &r.outer).any(|p| p.0 < -TOL) {
        return Err(format!("profile `{}` has nothing at +x of its origin, which is the side a reveal presses into the wall", s.profile));
    }
    regions.retain(|r| r.outer.iter().any(|p| p.0 >= -TOL) && r.outer.iter().any(|p| p.0 < -TOL));
    if regions.is_empty() {
        return Err(format!(
            "profile `{}` doesn't reach its origin's line (x = 0), so it would be a hollow inside the wall, not a groove",
            s.profile
        ));
    }
    let lipped = |ring: &[P2]| -> Vec<P2> {
        let mut out = Vec::with_capacity(ring.len() + 4);
        for (a, b) in crate::geom::ring_edges(ring) {
            out.push(a);
            if a.0.abs() <= TOL && b.0.abs() <= TOL && (a.1 - b.1).abs() > TOL {
                out.extend([P2(LIP, a.1), P2(LIP, b.1)]);
            }
        }
        out
    };
    Ok(regions.into_iter().map(|r| Region { outer: lipped(&r.outer), holes: r.holes }).collect())
}

/// Whether reveals `a` and `b` are the same one, so they mitre where their origins meet.
fn same(a: &WallReveal, b: &WallReveal) -> bool {
    !a.vertical && !b.vertical && a.profile == b.profile && a.type_name == b.type_name && a.face == b.face
}

/// How deep `regions`, a profile [`pressed`], cuts, and how far under and over its origin it reaches, mm.
fn reach(regions: &[Region]) -> (f64, f64, f64) {
    let corners = regions.iter().flat_map(|r| &r.outer);
    corners.fold((0.0, f64::MAX, f64::MIN), |(d, lo, hi), p| (f64::max(d, -p.0), lo.min(p.1), hi.max(p.1)))
}

/// What reveal `s` covers of its face: along the wall from its start, and up from its base, mm.
fn patch(w: &Wall, s: &WallReveal, (bottom, top): (f64, f64)) -> [(f64, f64); 2] {
    if s.vertical {
        return [(s.along + bottom, s.along + top), (f64::MIN, f64::MAX)];
    }
    [(s.start_offset, Axis::of(w).length() - s.end_offset), (s.height + bottom, s.height + top)]
}

/// Whether reveals `a` and `b` of wall `w`, on opposite faces, meet back to back and leave nothing of the wall between them.
pub(crate) fn through(m: &Model, w: &Wall, a: &WallReveal, b: &WallReveal) -> bool {
    if a.face == b.face {
        return false;
    }
    let (Ok(ra), Ok(rb)) = (pressed(m, a), pressed(m, b)) else { return false };
    let ((da, la, ha), (db, lb, hb)) = (reach(&ra), reach(&rb));
    let (pa, pb) = (patch(w, a, (la, ha)), patch(w, b, (lb, hb)));
    da + db >= m.thickness(w) - TOL && (0..2).all(|k| pa[k].0 < pb[k].1 - TOL && pb[k].0 < pa[k].1 - TOL)
}

/// The lowest and the highest wall `w` reaches along its length in the model: a wall attached to a roof or a floor stands to
/// that, not to its own top. Read at its ends and [`LOOKS`] places between, and a wall's own top and base always count.
fn heights(m: &Model, w: &Wall) -> (f64, f64) {
    let (mut low, mut high) = (m.base_z(w), m.top_z(w));
    if w.attach_top.is_some() || w.attach_base.is_some() {
        let axis = Axis::of(w);
        let (base, top) = crate::walls::bounds(m, w);
        for k in 0..=LOOKS {
            let q = axis.at(axis.length() * k as f64 / LOOKS as f64, 0.0);
            (low, high) = (low.min(base.at(q)), high.max(top.at(q)));
        }
    }
    (low, high)
}

/// How many stretches [`heights`] looks along an attached wall in.
const LOOKS: usize = 32;

/// Why reveal `s` of wall `w` can't be cut as the wall stands, if it can't: a profile that is all in front of the face, one as
/// deep as the wall, one clear of its height, or one past its end. No error of the model: a wall made thinner or lower under
/// a reveal keeps it, uncut, and [`Model::warnings`] says so.
pub(crate) fn why_not(m: &Model, id: Id, w: &Wall, s: &WallReveal, index: Option<&Index>) -> Option<String> {
    if crate::walls::slant::lofted(m, id, index) {
        return Some("the wall leans, or meets one that does at a corner".into());
    }
    let (hi, bottom, top) = match pressed(m, s) {
        Ok(regions) => reach(&regions),
        Err(why) => return Some(why),
    };
    // Of two that would meet back to back, the one placed first is cut.
    if let Some(k) = w.reveals.iter().take_while(|r| r.guid != s.guid).position(|r| through(m, w, r, s)) {
        return Some(format!(
            "with reveal {k} on the wall's other face it would cut the wall in two there; use shallower profiles or move one"
        ));
    }
    let thick = m.thickness(w);
    if hi >= thick - TOL {
        return Some(format!("it is {hi:.1} mm deep and the wall is {thick:.1} mm thick; use a shallower profile"));
    }
    let base = m.base_z(w);
    let (foot, over) = heights(m, w);
    if s.vertical {
        let length = Axis::of(w).length();
        return (s.along + bottom >= length - TOL && s.along + top >= length - TOL || s.along + top <= TOL)
            .then(|| format!("it stands {:.1} mm along a wall {length:.1} mm long", s.along));
    }
    let z = base + s.height;
    if z + bottom >= over - TOL || z + top <= foot + TOL {
        return Some(format!(
            "it runs from {:.1} to {:.1} mm over the wall's base, clear of the wall, which reaches {:.1} mm up",
            s.height + bottom,
            s.height + top,
            over - base
        ));
    }
    let length = run(m, id, w, &s.as_sweep(), index).map(Run::length)?;
    (s.start_offset + s.end_offset >= length - TOL).then(|| format!("its end offsets leave nothing of a face {length:.1} mm long"))
}

/// The way the same reveal on a wall joined to wall `id` runs, where it meets this one's run end to end at `at`: `ends_here`
/// for one that ends there, else one that starts there.
fn meeting(m: &Model, id: Id, s: &WallReveal, z: f64, at: P2, ends_here: bool, index: Option<&Index>) -> Option<P2> {
    let mut others: Vec<Id> = [false, true].into_iter().flat_map(|e| crate::walls::joined(m, id, e).0).collect();
    others.sort_unstable();
    others.dedup();
    others.into_iter().find_map(|o| {
        let w = m.wall(o).filter(|w| cuttable(m, w))?;
        w.reveals.iter().filter(|r| same(r, s) && (m.base_z(w) + r.height - z).abs() <= TOL).find_map(|r| {
            // It must reach the corner, not stop short of it.
            let at_wall_start = (r.face == SweepFace::Exterior) == ends_here;
            if (if at_wall_start { r.start_offset } else { r.end_offset }) > TOL || why_not(m, o, w, r, index).is_some() {
                return None;
            }
            let path = run(m, o, w, &r.as_sweep(), index)?;
            let station = if ends_here { path.length() } else { 0.0 };
            (path.at(station).dist(at) <= TOL).then(|| path.tangent(station))
        })
    })
}

/// Whether wall `w` is of a kind a reveal cuts: upright, and no curtain wall.
fn cuttable(m: &Model, w: &Wall) -> bool {
    w.slant == 0.0 && crate::curtain::pattern(m, w).is_none()
}

/// The closed mesh reveal `s` cuts wall `id` with, in the model's axes; an error says why it cuts nothing.
pub(crate) fn cutter(m: &Model, id: Id, w: &Wall, s: &WallReveal, index: Option<&Index>) -> Result<Vec<Tri>, String> {
    if !cuttable(m, w) {
        return Err("only an upright wall that isn't a curtain wall can have reveals".into());
    }
    if let Some(why) = why_not(m, id, w, s, index) {
        return Err(why);
    }
    let regions: Arc<[Region]> = pressed(m, s)?.into();
    let path = run(m, id, w, &s.as_sweep(), index).ok_or("the wall has no face there")?;
    if s.vertical {
        return vertical(m, w, s, &regions, path);
    }
    if !path.valid_profile(&regions) {
        return Err("it is deeper than the wall's curve allows".into());
    }
    let length = path.length();
    let z = m.base_z(w) + s.height;
    // An exterior run goes from the wall's end to its start.
    let exterior = s.face == SweepFace::Exterior;
    let (first, last) = if exterior { (s.end_offset, s.start_offset) } else { (s.start_offset, s.end_offset) };
    let (from, to) = (first.max(0.0), length - last.max(0.0));
    let mut frames: Vec<(P2, P2)> = Vec::new();
    // At the wall's own ends: the mitre with the same reveal, on through an end that joins nothing, else square.
    let free = |at_wall_end: bool| !crate::walls::joined_at(m, id, at_wall_end, index);
    let (da, db) = (path.tangent(from), path.tangent(to));
    if from > TOL {
        frames.push(path.square(from));
    } else if let Some(before) = meeting(m, id, s, z, path.at(0.0), true, index) {
        frames.push((path.at(0.0), across(before, da)));
    } else if free(exterior) {
        frames.extend([(path.at(0.0) - da * PAST, right(da)), path.square(0.0)]);
    } else {
        frames.push(path.square(0.0));
    }
    // Along a curved face, square to it where the wall's own strips and its layers' turn, so that a groove as deep as a layer
    // follows the same chords and takes the whole of it. Clear of a joined end, where a mitre's slant would cross the next one.
    let deep = reach(&regions).0 + LIP;
    let clear = |cut: bool, at_wall_end: bool| if cut || free(at_wall_end) { TOL } else { deep };
    let (after, before) = (from + clear(from > TOL, exterior), to - clear(last > TOL, !exterior));
    let axis = Axis::of(w);
    let mut turns: Vec<f64> = if axis.radius().is_some() {
        axis.stations(0.0, axis.length()).into_iter().map(|t| path.station(axis.at(t, 0.0))).collect()
    } else {
        Vec::new()
    };
    turns.retain(|t| *t > after && *t < before);
    turns.sort_by(f64::total_cmp);
    frames.extend(turns.into_iter().map(|t| path.square(t)));
    if last > TOL {
        frames.push(path.square(to));
    } else if let Some(after) = meeting(m, id, s, z, path.at(length), false, index) {
        frames.push((path.at(length), across(db, after)));
    } else if free(!exterior) {
        frames.extend([path.square(length), (path.at(length) + db * PAST, right(db))]);
    } else {
        frames.push(path.square(length));
    }
    let frames: Vec<_> = frames.into_iter().map(|(p, x)| ([p.0, p.1, z], [x.0, x.1, 0.0])).collect();
    crate::family::forms::sweep_frames(&regions, &frames, [0.0, 0.0, 1.0])
}

/// A vertical reveal: up the face from under the wall's base to over its top, `along` from the wall's start.
fn vertical(m: &Model, w: &Wall, s: &WallReveal, regions: &[Region], path: Run) -> Result<Vec<Tri>, String> {
    let axis = Axis::of(w);
    let u = axis.tangent(s.along);
    let out = if s.face == SweepFace::Exterior { u.perp() } else { right(u) };
    let c = path.at(path.station(axis.at(s.along, 0.0)));
    let (low, high) = heights(m, w);
    let (low, high) = (low - PAST, high + PAST);
    let x = [out.0, out.1, 0.0];
    crate::family::forms::sweep_run(regions, ([c.0, c.1, low], x), ([c.0, c.1, high], x), [u.0, u.1, 0.0])
}

/// Wall `id`'s reveals as the closed meshes that cut it, each by its place in `Wall::reveals`. Those that can't be cut are
/// left out ([`why_not`]), and those past [`MAX_SWEEP_TRIANGLES`] together.
pub(crate) fn cutters(m: &Model, id: Id, index: Option<&Index>) -> Vec<(usize, Vec<Tri>)> {
    let Some(w) = m.wall(id).filter(|w| !w.reveals.is_empty()) else { return Vec::new() };
    let mut total = 0;
    let mut out = Vec::new();
    for (i, s) in w.reveals.iter().enumerate() {
        let Ok(tris) = cutter(m, id, w, s, index) else { continue };
        total += tris.len();
        if total > MAX_SWEEP_TRIANGLES {
            break;
        }
        out.push((i, tris));
    }
    out
}

/// Those meshes alone, for whatever cuts the wall with them.
pub(crate) fn meshes(m: &Model, id: Id, index: Option<&Index>) -> Vec<Vec<Tri>> {
    cutters(m, id, index).into_iter().map(|(_, t)| t).collect()
}

/// Why wall `id` can't take reveal `s` were it added, if it can't: what lets a tool cut the others of several walls.
pub fn refusal(m: &Model, id: Id, s: &WallReveal) -> Option<String> {
    let w = m.wall(id)?;
    if w.reveals.iter().any(|r| r.same_place(s)) {
        return Some("it has that reveal there".into());
    }
    cutter(m, id, w, s, None).err()
}

/// The step a reveal's height, or a vertical one's distance, takes from a pointer whose few pixels are `reach` mm: a snapped
/// point's ([`crate::snap::step`]), or in a project in feet or inches the fraction of an inch near it, 1" to 1/8".
pub fn step(m: &Model, reach: f64) -> f64 {
    let step = crate::snap::step(crate::snap::Reach { point: reach, line: reach });
    if !m.units.imperial() {
        return step;
    }
    let part = match step {
        s if s >= 10.0 => 1.0,
        s if s >= 5.0 => 2.0,
        s if s >= 2.0 => 4.0,
        _ => 8.0,
    };
    25.4 / part
}

/// The horizontal reveal nearest `z` in the model, within `reach` mm of it, on a wall `shown` other than `id`: its wall and its
/// height in the model. What a tool snaps to, so a groove lines up with the next wall's.
pub fn level_with(m: &Model, id: Id, z: f64, reach: f64, shown: &dyn Fn(Id) -> bool) -> Option<(Id, f64)> {
    let lookup = m.lookup();
    let near = lookup.walls_between(z - reach, z + reach).into_iter().filter(|o| *o != id);
    let grooved = near.filter_map(|o| m.wall(o).filter(|w| !w.reveals.is_empty() && shown(o)).map(|w| (o, w)));
    let heights = grooved.flat_map(|(o, w)| w.reveals.iter().filter(|r| !r.vertical).map(move |r| (o, m.base_z(w) + r.height)));
    heights.filter(|(_, h)| (h - z).abs() <= reach).min_by(|(_, a), (_, b)| (a - z).abs().total_cmp(&(b - z).abs()))
}

/// The reveals not cut, each in a sentence: a wall made thinner, lower or shorter than its reveal needs, and a wall whose
/// grooves together can't be cut.
pub(crate) fn warnings(m: &Model) -> Vec<String> {
    let mut out = Vec::new();
    let mut index = None;
    for (id, e) in m.elements.iter() {
        let Element::Wall(w) = e else { continue };
        if w.reveals.is_empty() {
            continue;
        }
        let index = &*index.get_or_insert_with(|| m.wall_index());
        for (i, s) in w.reveals.iter().enumerate() {
            if let Some(why) = why_not(m, *id, w, s, Some(index)) {
                out.push(format!(
                    "wall {id}'s reveal {i} isn't cut: {why}. Change it with `wall_reveal_set` or take it off with `wall_reveal_remove`"
                ));
            }
        }
        if crate::view3d::grooves_fail(m, *id, index) {
            out.push(format!(
                "wall {id}'s reveals couldn't be cut out of it, so it is drawn whole: use a simpler profile, or take some off with `wall_reveal_remove`"
            ));
        }
    }
    out
}

/// The groove a project with no profile of its own starts with, named and sized in its units: the family, its type, and its
/// depth and height in mm, its origin at mid height.
pub fn starter(m: &Model) -> (String, &'static str, f64) {
    let (type_name, size) = if m.units.imperial() { ("3/4\" x 3/4\"", 19.05) } else { ("20 x 20", 20.0) };
    (m.language.word(bimcraft_i18n::msg!("Reveal")).to_string(), type_name, size)
}

/// How far under and over its origin profile `family`'s type `type_name` cuts as a reveal, mm; the starter's before it is in
/// the project. None for a profile a reveal can't cut.
pub fn reach_of(m: &Model, family: &str, type_name: &str) -> Option<(f64, f64)> {
    let (_, bottom, top) = reach(&pressed(m, &WallReveal::named(family, type_name)).ok()?);
    Some((bottom, top))
}

/// Where reveal `s` of wall `id` opens on its face, whose profile cuts from `bottom` to `top` about its origin: each stretch
/// between doors and windows as its frames along the run, a point on the face at the origin's height and the way up or along
/// the wall the profile's y runs.
fn mouths(m: &Model, id: Id, s: &WallReveal, (bottom, top): (f64, f64)) -> Vec<Vec<(P3, P3)>> {
    let Some(w) = m.wall(id).filter(|w| cuttable(m, w)) else { return Vec::new() };
    let sweep = s.as_sweep();
    let Some(path) = run(m, id, w, &sweep, None) else { return Vec::new() };
    let cuts = super::Cuts::of(m, id, w, None);
    let base = m.base_z(w);
    if s.vertical {
        let axis = Axis::of(w);
        if s.along < -TOL || s.along > axis.length() + TOL {
            return Vec::new();
        }
        let u = axis.tangent(s.along);
        let c = path.at(path.station(axis.at(s.along, 0.0)));
        // A hair-thin profile across the reveal's width: only where it stands between heads and sills is asked of it.
        let thin = Region { outer: vec![P2(0.0, bottom), P2(1.0, bottom), P2(1.0, top), P2(0.0, top)], holes: Vec::new() };
        return super::vertical(m, w, &sweep, &[thin], path, &cuts)
            .unwrap_or_default()
            .iter()
            .map(|b| [b.bottom, b.top].map(|z| ([c.0, c.1, z], [u.0, u.1, 0.0])).to_vec())
            .collect();
    }
    let z = base + s.height;
    let (first, last) = if s.face == SweepFace::Exterior { (s.end_offset, s.start_offset) } else { (s.start_offset, s.end_offset) };
    super::pieces(m, w, path, (z, (z + bottom, z + top)), &cuts)
        .into_iter()
        .map(|(a, b)| (a.max(first), b.min(path.length() - last)))
        .filter(|(a, b)| b - a > TOL)
        .map(|(a, b)| {
            let mut at = path.stations(a, b);
            at.retain(|t| *t > a + TOL && *t < b - TOL);
            at.insert(0, a);
            at.push(b);
            at.into_iter().map(|t| path.at(t)).map(|p| ([p.0, p.1, z], [0.0, 0.0, 1.0])).collect()
        })
        .collect()
}

/// Reveal `s` of wall `id` as the strip it opens on the wall's face, whose profile cuts `reach` about its origin: what a tool
/// lights, for a groove has no body of its own.
pub fn strip(m: &Model, id: Id, s: &WallReveal, reach: (f64, f64)) -> Vec<Tri> {
    let off = |(p, y): &(P3, P3), d: f64| -> P3 { std::array::from_fn(|k| p[k] + y[k] * d) };
    let mut out = Vec::new();
    for run in mouths(m, id, s, reach) {
        for pair in run.windows(2) {
            let [a, b] = pair else { continue };
            let (a0, a1, b0, b1) = (off(a, reach.0), off(a, reach.1), off(b, reach.0), off(b, reach.1));
            out.extend([[a0, b0, b1], [a0, b1, a1]]);
        }
    }
    out
}

/// How long reveal `s` of wall `id` is on its face, mm, less the doors and windows that interrupt it.
pub fn length(m: &Model, id: Id, s: &WallReveal) -> Option<f64> {
    let reach = reach_of(m, &s.profile, &s.type_name)?;
    let of =
        |run: &Vec<(P3, P3)>| -> f64 { run.windows(2).map(|p| (0..3).map(|k| (p[1].0[k] - p[0].0[k]).powi(2)).sum::<f64>().sqrt()).sum() };
    Some(mouths(m, id, s, reach).iter().map(of).sum())
}

/// Which of wall `id`'s reveals point `q` on its face (or down in the groove) is on, or within `tol` mm of an edge of: the
/// nearest, the last placed of two as near.
pub fn which(m: &Model, id: Id, q: P3, tol: f64) -> Option<usize> {
    let w = m.wall(id).filter(|w| !w.reveals.is_empty() && cuttable(m, w))?;
    let (along, left) = Axis::of(w).project(P2(q[0], q[1]));
    let side = if left >= crate::walls::centre(m, w) { SweepFace::Exterior } else { SweepFace::Interior };
    let up = q[2] - m.base_z(w);
    let mut best: Option<(f64, usize)> = None;
    for (i, s) in w.reveals.iter().enumerate().filter(|(_, s)| s.face == side) {
        if why_not(m, id, w, s, None).is_some() {
            continue;
        }
        let Some(reach) = reach_of(m, &s.profile, &s.type_name) else { continue };
        let [x, y] = patch(w, s, reach);
        let out = |v: f64, (lo, hi): (f64, f64)| (lo - v).max(v - hi).max(0.0);
        let d = out(along, x).max(out(up, y));
        if d <= tol && best.is_none_or(|(b, _)| d <= b) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| i)
}
