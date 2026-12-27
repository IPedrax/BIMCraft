//! Wall sweeps carry a profile family's cross-section along a straight or curved wall's exterior or interior
//! face, its origin on the face at a height over the wall's base, moved out from the face by an offset, standing out from
//! the wall (the profile's +x away from the face, its +y up). Each is the wall's own (`Wall::sweeps`) and is worked out from
//! the wall whenever it is drawn, so it follows the wall's ends, joins and height.
//!
//! Where two sweeps meet at a corner they mitre when they are the same sweep: the same profile family and type, the same
//! face, flip and offset, and their origins at the same place (the same height in the model, the two face lines meeting
//! there). That is the only rule, as in Revit: nothing joins them otherwise, and a sweep whose end isn't met so is cut
//! square to the wall, butting or overlapping the other. A sweep on another wall's face that runs into its side is cut
//! square too.

pub(crate) mod cuts;
mod path;
pub(crate) mod quantity;
pub mod reveals;
mod voids;

pub(super) use path::{Run, run, run_in_phase};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
pub(super) use voids::Cuts;

use super::Face;
use super::Index;
use crate::geom::{P2, Region};
use crate::ids::Id;
use crate::model::{Element, Model, TOL, Wall};
use crate::view3d::P3;

impl Cuts {
    /// [`Cuts::of`] in `phase` (`None`: the last phase): the holes are the openings' in that phase
    /// ([`super::hole_in_phase`]) and their families' voids are cut for the wall's thickness there.
    pub(in crate::walls) fn of_in_phase(m: &Model, id: Id, w: &Wall, index: Option<&Index>, phase: Option<&str>) -> Self {
        let axis = super::Axis::of(w);
        let mut voids = Vec::new();
        let mut holes = Vec::new();
        for e in super::openings_of(m, id, index) {
            let (Element::Door(o) | Element::Window(o)) = e else { continue };
            let Some(hole) = super::hole_in_phase(m, w, e, o, phase) else { continue };
            let own = m.opening_voids_in_phase(e, phase);
            let voided = (!own.is_empty()).then(|| {
                let s = (hole.s0 + hole.s1) / 2.0;
                let (mid, u) = (axis.at(s, 0.0), axis.tangent(s));
                own.iter()
                    .filter(|v| {
                        let along = |q: &P3| (P2(q[0], q[1]) - mid).dot(u);
                        v.iter().flatten().any(|q| along(q) < 0.0) && v.iter().flatten().any(|q| along(q) > 0.0)
                    })
                    .flatten()
                    .flatten()
                    .map(|q| q[2])
                    .fold(None, |lo: Option<f64>, z| Some(lo.map_or(z, |lo| lo.min(z))))
                    .unwrap_or(hole.bottom)
            });
            holes.push(voids::Opened { hole, door: matches!(e, Element::Door(_)), voided });
            voids.extend(own);
        }
        voids.extend(m.hosted_voids(id).into_iter().flat_map(|(_, v)| v));
        Cuts { holes, voids, doors_to_floor: true }
    }
}

/// How many sweeps one wall holds.
pub const MAX_SWEEPS: usize = 32;
/// The most triangles a wall's sweeps make together, as many as a family may have: past it, the sweeps after are left out.
pub const MAX_SWEEP_TRIANGLES: usize = crate::family::MAX_TRIANGLES;

/// Which face of its wall a sweep runs along.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SweepFace {
    #[default]
    Exterior,
    Interior,
}

/// A sweep along a wall: profile family `profile`'s type `type_name`, on its `face`, its origin `height` mm over the wall's
/// base and `offset` mm out from the face, mirrored across its y axis when `flip`, in `material` (none, the wall's look).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallSweep {
    /// Its id and GUID, as a part's (a wall type's layer's): given when it's made, kept while it stays where it is in the
    /// wall's list, and what a command may name it by.
    #[serde(default, skip_serializing_if = "crate::ids::unset")]
    pub id: crate::ids::Id,
    #[serde(default, skip_serializing_if = "crate::ids::Guid::is_nil")]
    pub guid: crate::ids::Guid,
    pub profile: String,
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "is_exterior")]
    pub face: SweepFace,
    pub height: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub material: String,
    /// Which of its free ends return into the wall (Revit's Modify Returns); the rest are cut square.
    #[serde(default, skip_serializing_if = "SweepReturns::is_none")]
    pub returns: SweepReturns,
    /// Revit's Vertical placement: it runs up the face from the wall's base to its top, `along` mm from the wall's start
    /// (measured along its location line), the profile's +y the wall's own way; `height` is then unused.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub vertical: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub along: f64,
    /// How far short of the wall's start and of its end it stops, mm along the wall (Revit's drag of a sweep's end).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub start_offset: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub end_offset: f64,
    /// Revit's Identity Data for the sweep: Comments and Mark, free text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comments: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mark: String,
}

/// The ends of a sweep that return into the wall, mitred on themselves, instead of stopping square: at the wall's start, at
/// its end, and at the jambs of the doors and windows that stop it. An end that mitres with another sweep never returns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepReturns {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub start: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub end: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub openings: bool,
    /// The angle each returns at, in degrees, toward the wall (Revit's Return Angle): none is 90.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_angle: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openings_angle: Option<f64>,
}

impl SweepReturns {
    fn is_none(&self) -> bool {
        *self == SweepReturns::default()
    }

    /// The angles of its start, end and jambs' returns, in degrees.
    pub fn angles(&self) -> [f64; 3] {
        [self.start_angle, self.end_angle, self.openings_angle].map(|a| a.unwrap_or(90.0))
    }
}

fn is_exterior(f: &SweepFace) -> bool {
    *f == SweepFace::Exterior
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

impl crate::library::HasPart for WallSweep {
    fn ident(&mut self) -> (&mut Id, &mut crate::ids::Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl WallSweep {
    /// Profile family `profile`'s type `type_name` along the exterior face at the wall's base, nothing else said of it.
    pub(crate) fn named(profile: &str, type_name: &str) -> WallSweep {
        WallSweep {
            id: 0,
            guid: crate::ids::Guid::default(),
            profile: profile.into(),
            type_name: type_name.into(),
            face: SweepFace::Exterior,
            height: 0.0,
            offset: 0.0,
            flip: false,
            material: String::new(),
            returns: SweepReturns::default(),
            vertical: false,
            along: 0.0,
            start_offset: 0.0,
            end_offset: 0.0,
            comments: String::new(),
            mark: String::new(),
        }
    }

    /// It as it stands once its wall runs the other way, `length` long (flipped, or a mirror image): the same place along
    /// the wall from the other end, its start's offset and return the end's and the other way round. `other_face` where the
    /// wall's exterior is now the side its interior was (a flip), so it stays on the face it was on.
    pub(crate) fn reversed(&self, length: f64, other_face: bool) -> WallSweep {
        let mut s = self.clone();
        if s.vertical {
            s.along = length - s.along;
        }
        (s.start_offset, s.end_offset) = (self.end_offset, self.start_offset);
        let r = &self.returns;
        s.returns = SweepReturns { start: r.end, end: r.start, start_angle: r.end_angle, end_angle: r.start_angle, ..*r };
        if other_face {
            s.face = match s.face {
                SweepFace::Exterior => SweepFace::Interior,
                SweepFace::Interior => SweepFace::Exterior,
            };
        }
        s
    }

    /// It shared out between a wall's two parts when the wall `length` long is split `at` along it: what stays on the first
    /// (from the start to the cut) and what goes to the second (from the cut, measured from there), none on a part it doesn't
    /// reach. The cut is a join, so neither part's end there is cut back or returns.
    pub(crate) fn split(&self, at: f64, length: f64) -> (Option<WallSweep>, Option<WallSweep>) {
        if self.vertical {
            if self.along <= at {
                return (Some(self.clone()), None);
            }
            return (None, Some(WallSweep { along: self.along - at, ..self.clone() }));
        }
        let rest = length - at;
        let first = (self.start_offset < at - TOL).then(|| {
            let mut s = self.clone();
            s.end_offset = (self.end_offset - rest).max(0.0);
            if self.end_offset <= rest {
                (s.returns.end, s.returns.end_angle) = (false, None);
            }
            s
        });
        let second = (self.end_offset < rest - TOL).then(|| {
            let mut s = self.clone();
            s.start_offset = (self.start_offset - at).max(0.0);
            if self.start_offset <= at {
                (s.returns.start, s.returns.start_angle) = (false, None);
            }
            s
        });
        (first, second)
    }

    /// Whether it and `o` are the same sweep, so they mitre where their origins meet.
    fn same(&self, o: &WallSweep) -> bool {
        !self.vertical
            && !o.vertical
            && self.profile == o.profile
            && self.type_name == o.type_name
            && self.face == o.face
            && self.flip == o.flip
            && (self.offset - o.offset).abs() <= TOL
    }
}

/// Why wall `w`'s sweeps can't be, if they can't: too many, a number out of the model's limits, a wall that isn't upright,
/// a profile that isn't a profile family of the project's or a type it hasn't, a material the library hasn't.
pub fn check(m: &Model, w: &Wall, who: &str) -> Result<(), String> {
    check_list(m, w, who, &w.sweeps, false)?;
    let reveals: Vec<WallSweep> = w.reveals.iter().map(reveals::WallReveal::as_sweep).collect();
    check_list(m, w, who, &reveals, true)
}

/// [`check`] of one of the wall's two lists: its sweeps, or its reveals (`reveal`), which reach the other way from the face.
fn check_list(m: &Model, w: &Wall, who: &str, list: &[WallSweep], reveal: bool) -> Result<(), String> {
    let kind = if reveal { "reveal" } else { "sweep" };
    if list.is_empty() {
        return Ok(());
    }
    if list.len() > MAX_SWEEPS {
        return Err(format!("{who}: it has {} {kind}s; a wall holds up to {MAX_SWEEPS}", list.len()));
    }
    if w.slant != 0.0 {
        return Err(format!("{who}: a slanted wall can't have {kind}s yet; clear its `{kind}s` or make it upright"));
    }
    if crate::curtain::pattern(m, w).is_some() {
        return Err(format!("{who}: a curtain wall has no face for a {kind} to run along; clear its `{kind}s`"));
    }
    for (i, s) in list.iter().enumerate() {
        let what = format!("{who} {kind} {i}");
        for (k, v) in
            [("height", s.height), ("offset", s.offset), ("along", s.along), ("start_offset", s.start_offset), ("end_offset", s.end_offset)]
        {
            if !v.is_finite() || v.abs() > crate::model::MAX_COORD {
                return Err(format!("{what}: `{k}` is a length in mm within the model's limits, not {v}"));
            }
        }
        for (k, v) in [("start_offset", s.start_offset), ("end_offset", s.end_offset)] {
            if v < 0.0 {
                return Err(format!("{what}: `{k}` is how far short of the wall's end it stops, 0 or more mm, not {v}"));
            }
        }
        for (k, v) in ["start_angle", "end_angle", "openings_angle"].into_iter().zip(s.returns.angles()) {
            if !(v > 0.0 && v < 180.0) {
                return Err(format!("{what}: `returns.{k}` is an angle between 0 and 180 degrees, not {v}"));
            }
        }
        if s.vertical {
            // Past the wall's end (a wall shortened after) it isn't built, rather than refuse the edit.
            if s.along < 0.0 {
                return Err(format!("{what}: `along` is where it stands from the wall's start, 0 or more mm, not {}", s.along));
            }
            if s.returns != SweepReturns::default() || s.start_offset != 0.0 || s.end_offset != 0.0 {
                return Err(format!("{what}: a vertical {kind} has no returns or end offsets; clear its `returns` and offsets"));
            }
        }
        let f = m
            .families
            .get(&s.profile)
            .ok_or_else(|| format!("{what}: there's no family `{}`; load a profile family (`category: profile`) first", s.profile))?;
        if !f.is_profile() {
            return Err(format!("{what}: `{}` isn't a profile family (`category: profile`)", s.profile));
        }
        if !f.types.contains_key(&s.type_name) {
            let names: Vec<&str> = f.types.keys().map(String::as_str).collect();
            return Err(format!("{what}: profile `{}` has no type `{}` (there are: {})", s.profile, s.type_name, names.join(", ")));
        }
        match m.profile_outline(&s.profile, &s.type_name).unwrap_or_else(|| Err("no profile".into())) {
            Ok(r) if !r.is_empty() => {
                if !s.vertical
                    && let Some((_, radius, _, turn)) = super::Axis::of(w).arc()
                {
                    let exterior = s.face == SweepFace::Exterior;
                    let (ext, int) = super::faces(m, w);
                    let offset = if exterior { ext } else { int };
                    // A reveal reaches in from the face where a sweep reaches out.
                    let sign = if exterior != reveal { 1.0 } else { -1.0 };
                    let regions = crate::family::profile::placed(r.to_vec(), P2(s.offset, 0.0), 0.0, s.flip);
                    if regions.iter().flat_map(|reg| &reg.outer).any(|p| radius - turn.signum() * (offset + sign * p.0) <= TOL) {
                        return Err(format!(
                            "{what}: the profile reaches the centre of the arc, reduce its depth or offset or increase the wall radius"
                        ));
                    }
                }
            }
            Ok(_) => {
                return Err(format!("{what}: profile `{}` type `{}` has no outline yet; draw its profile first", s.profile, s.type_name));
            }
            Err(e) => return Err(format!("{what}: profile `{}` type `{}` doesn't make an outline: {e}", s.profile, s.type_name)),
        }
        for (k, v) in [("comments", &s.comments), ("mark", &s.mark)] {
            if v.len() > crate::model::MAX_TEXT {
                return Err(format!("{what}: `{k}` is at most {} bytes, not {}", crate::model::MAX_TEXT, v.len()));
            }
        }
        if !s.material.is_empty() && !m.materials.contains_key(&s.material) {
            return Err(format!("{what}: material `{}` isn't in the library; add it with `material`", s.material));
        }
    }
    Ok(())
}

/// The line of wall `id`'s `face` a sweep runs along, from its end at the wall's start to its end at the wall's end: what a
/// sweep's height and offsets are measured from, as [`run_length`] measures it (a curved wall's: its ends). None for no such
/// wall, or a wall with no face there.
pub fn face_run(m: &Model, id: Id, face: SweepFace) -> Option<(P2, P2)> {
    let w = m.wall(id)?;
    let probe = WallSweep {
        id: Default::default(),
        guid: Default::default(),
        profile: String::new(),
        type_name: String::new(),
        face,
        height: 0.0,
        offset: 0.0,
        flip: false,
        material: String::new(),
        comments: String::new(),
        mark: String::new(),
        returns: SweepReturns::default(),
        vertical: false,
        along: 0.0,
        start_offset: 0.0,
        end_offset: 0.0,
    };
    let path = run(m, id, w, &probe, None)?;
    let (a, b) = (path.at(0.0), path.at(path.length()));
    if a.dist(b) <= TOL {
        return None;
    }
    Some(match face {
        SweepFace::Exterior => (b, a),
        SweepFace::Interior => (a, b),
    })
}

/// How long the face is that sweep `i` of wall `id` runs on, what its offsets are measured along: past the location line
/// where a corner's join takes the face on, short of it where one cuts it back. None for no such sweep, or no face.
pub fn run_length(m: &Model, id: Id, i: usize) -> Option<f64> {
    let w = m.wall(id)?;
    run(m, id, w, w.sweeps.get(i)?, None).map(Run::length)
}

/// Where plan point `p` is along the face sweep `s` of wall `id` runs on, from the end at the wall's start, and how long that
/// face is: what a split there shares the sweep's offsets by.
pub(crate) fn along_face(m: &Model, id: Id, s: &WallSweep, p: P2) -> Option<(f64, f64)> {
    let w = m.wall(id)?;
    let path = run(m, id, w, s, None)?;
    let t = path.station(p);
    let at = if s.face == SweepFace::Exterior { path.length() - t } else { t };
    Some((at, path.length()))
}

/// The right of `d` in plan, square to it.
pub(crate) fn right(d: P2) -> P2 {
    P2(d.1, -d.0)
}

/// The way a sweep's profile x runs across its end at `at` (`before` the way it comes in, `after` the way it goes on): square
/// to the run where nothing meets it, else the mitre's, as long as it must be to keep the profile's size.
pub(crate) fn across(before: P2, after: P2) -> P2 {
    let m = (right(before) + right(after)).unit();
    let c = m.dot(right(before));
    if c < 0.05 { right(before) } else { m * (1.0 / c) }
}

/// The run of the same sweep on another wall joined to wall `id` that meets this one's run end to end at `at`: the way it
/// runs, if one does. `ends_here` looks for one whose run ends at `at` (it comes before), else one that starts there.
#[allow(clippy::too_many_arguments)]
pub(super) fn meeting(
    m: &Model,
    id: Id,
    s: &WallSweep,
    z: f64,
    at: P2,
    ends_here: bool,
    index: Option<&Index>,
    phase: Option<&str>,
) -> Option<P2> {
    let mut others = Vec::new();
    for at_end in [false, true] {
        others.extend(super::joined(m, id, at_end).0);
    }
    others.sort_unstable();
    others.dedup();
    for o in others {
        let Some(ow) = m.wall(o) else { continue };
        if ow.slant != 0.0 {
            continue;
        }
        // Only a sweep that's built: one its wall, lowered, no longer reaches leaves this end free.
        for os in ow.sweeps.iter().filter(|os| os.same(s) && (m.base_z(ow) + os.height - z).abs() <= TOL && on_wall(m, ow, os)) {
            let Some(path) = run_in_phase(m, o, ow, os, index, phase) else { continue };
            let length = path.length();
            let station = if ends_here { length } else { 0.0 };
            let end = path.at(station);
            if end.dist(at) > TOL {
                continue;
            }
            // It must reach the corner: not cut back from it, nor stopped short of it by a door or window there.
            let at_wall_start = (os.face == SweepFace::Exterior) == ends_here;
            if (if at_wall_start { os.start_offset } else { os.end_offset }) > TOL {
                continue;
            }
            let Some((_, _, bottom, top)) = extents(m, os) else { continue };
<<<<<<< Updated upstream
            let parts = pieces(m, o, ow, path, (z + bottom, z + top), index, phase);
=======
            let parts = pieces(m, ow, path, (z, (z + bottom, z + top)), &Cuts::of_in_phase(m, o, ow, index, phase));
>>>>>>> Stashed changes
            let reaches =
                if ends_here { parts.last().is_some_and(|p| p.1 >= length - TOL) } else { parts.first().is_some_and(|p| p.0 <= TOL) };
            if reaches {
                return Some(path.tangent(station));
            }
        }
    }
    None
}

/// How far sweep `s`'s profile reaches out from its face (`lo`, `hi`) and below and above its origin (`bottom`, `top`).
fn extents(m: &Model, s: &WallSweep) -> Option<(f64, f64, f64, f64)> {
    let regions = m.profile_outline(&s.profile, &s.type_name)?.ok()?;
    let regions = crate::family::profile::placed(regions.to_vec(), P2(s.offset, 0.0), 0.0, s.flip);
    let e = regions
        .iter()
        .flat_map(|r| r.outer.iter())
        .fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(lo, hi, b, t), q| (lo.min(q.0), hi.max(q.0), b.min(q.1), t.max(q.1)));
    (e.0 <= e.1 && e.2 <= e.3).then_some(e)
}

/// Where horizontal sweep `s`'s profile reaches up the wall, from its bottom to its top in the model, and the wall's base and top:
/// what [`on_wall`] compares. None for a vertical sweep, or a profile that doesn't build.
pub(crate) fn heights(m: &Model, w: &Wall, s: &WallSweep) -> Option<((f64, f64), (f64, f64))> {
    if s.vertical {
        return None;
    }
    let (_, _, bottom, top) = extents(m, s)?;
    let z = m.base_z(w) + s.height;
    Some(((z + bottom, z + top), (m.base_z(w), m.top_z(w))))
}

/// Whether horizontal sweep `s`'s profile touches wall `w` between its base and its top: a cornice on the top or a band
/// hanging under the base does, one wholly over or under it would float, and isn't built (as a wall too short for its
/// sweep). A vertical sweep, or one whose profile doesn't build, says yes: it has its own checks.
pub(crate) fn on_wall(m: &Model, w: &Wall, s: &WallSweep) -> bool {
    heights(m, w, s).is_none_or(|((lo, hi), (base, top))| lo <= top + TOL && hi >= base - TOL)
}

/// A wall sweep worked out: its triangles in the model, the material it names, what it covers seen from above (a ring,
/// counter-clockwise) and the heights it spans.
pub(crate) struct Built {
    pub(crate) tris: Vec<[P3; 3]>,
    pub(crate) material: String,
    pub(crate) footprint: Vec<P2>,
    pub(crate) arc: Option<cuts::ArcSweep>,
    pub(crate) bottom: f64,
    pub(crate) top: f64,
}

/// Wall `id`'s sweeps, each as its triangles in the model and the material it names: those that can't be built (a profile
/// gone, a face line with no length) left out.
#[cfg(test)]
pub(crate) fn meshes(m: &Model, id: Id, index: Option<&Index>) -> Vec<(Vec<[P3; 3]>, String)> {
    built(m, id, index).into_iter().map(|b| (b.tris, b.material)).collect()
}

/// Wall `id`'s sweeps worked out ([`Built`]): those that can't be built left out.
#[cfg(test)]
pub(crate) fn built(m: &Model, id: Id, index: Option<&Index>) -> Vec<Built> {
    built_in_phase(m, id, index, None)
}

/// [`built`], along the faces of the composition in force in `phase` (`None`: the last phase).
pub(crate) fn built_in_phase(m: &Model, id: Id, index: Option<&Index>, phase: Option<&str>) -> Vec<Built> {
    built_each_in_phase(m, id, index, phase).into_iter().flat_map(|(_, b)| b).collect()
}

/// Wall `id`'s sweeps worked out, each by its index in the wall's `sweeps` with its pieces: what IFC writes a product of
/// each. Those that can't be built are left out, and those past [`MAX_SWEEP_TRIANGLES`] together, as [`built`] leaves them.
pub(crate) fn built_each(m: &Model, id: Id, index: Option<&Index>) -> Vec<(usize, Vec<Built>)> {
<<<<<<< Updated upstream
    built_each_in_phase(m, id, index, None)
=======
    built_as_in_phase(m, id, index, true, None)
>>>>>>> Stashed changes
}

/// [`built_each`] in `phase` (`None`: the last phase).
pub(crate) fn built_each_in_phase(m: &Model, id: Id, index: Option<&Index>, phase: Option<&str>) -> Vec<(usize, Vec<Built>)> {
<<<<<<< Updated upstream
=======
    built_as_in_phase(m, id, index, true, phase)
}

/// [`built_each`], a door's hole counting down to its floor or not (`doors_to_floor`).
fn built_as(m: &Model, id: Id, index: Option<&Index>, doors_to_floor: bool) -> Vec<(usize, Vec<Built>)> {
    built_as_in_phase(m, id, index, doors_to_floor, None)
}

/// [`built_as`] in `phase` (`None`: the last phase): the sweeps along that phase's faces, cut by its holes.
fn built_as_in_phase(m: &Model, id: Id, index: Option<&Index>, doors_to_floor: bool, phase: Option<&str>) -> Vec<(usize, Vec<Built>)> {
>>>>>>> Stashed changes
    let Some(w) = m.wall(id) else { return Vec::new() };
    if w.sweeps.is_empty() || w.slant != 0.0 || crate::curtain::pattern(m, w).is_some() {
        return Vec::new();
    }
    let cuts = Cuts { doors_to_floor, ..Cuts::of_in_phase(m, id, w, index, phase) };
    let mut total = 0;
    let mut out = Vec::new();
<<<<<<< Updated upstream
    for (i, b) in w.sweeps.iter().enumerate().filter_map(|(i, s)| Some((i, mesh(m, id, w, s, index, phase).ok()?))) {
=======
    for (i, b) in w.sweeps.iter().enumerate().filter_map(|(i, s)| Some((i, mesh(m, id, w, s, &cuts, index, phase).ok()?))) {
>>>>>>> Stashed changes
        total += b.iter().map(|x| x.tris.len()).sum::<usize>();
        if total > MAX_SWEEP_TRIANGLES {
            break;
        }
        out.push((i, b));
    }
    out
}

/// Sweep `i` of wall `id` as the model builds it, with the others: its triangles, mitred where it meets the same sweep. None (empty)
/// where it can't be built.
pub fn built_sweep(m: &Model, id: Id, i: usize) -> Vec<[P3; 3]> {
    built_sweeps(m, id).into_iter().filter(|(k, _)| *k == i).flat_map(|(_, t)| t).collect()
}

/// Each of wall `id`'s sweeps as the model builds them together, by its index: what [`built_sweep`] gives each, the wall built once.
pub fn built_sweeps(m: &Model, id: Id) -> Vec<(usize, Vec<[P3; 3]>)> {
    built_each(m, id, None).into_iter().map(|(k, b)| (k, b.into_iter().flat_map(|b| b.tris).collect())).collect()
}

/// [`built_sweeps`], were a door to cut a sweep only where its opening itself stands, as a window does: a baseboard under a raised
/// sill or a threshold runs on. What a reader holds another program's baseboard to, which may run on there; the model never
/// builds it so.
pub fn built_sweeps_under_doors(m: &Model, id: Id) -> Vec<(usize, Vec<[P3; 3]>)> {
    built_as(m, id, None, false).into_iter().map(|(k, b)| (k, b.into_iter().flat_map(|b| b.tris).collect())).collect()
}

/// How many triangles wall `id`'s sweeps would make together, uncapped: what a command checks against
/// [`MAX_SWEEP_TRIANGLES`] before it adds one.
pub(crate) fn triangles(m: &Model, id: Id) -> usize {
    let Some(w) = m.wall(id) else { return 0 };
    let cuts = Cuts::of(m, id, w, None);
    let mut count = 0;
    for s in &w.sweeps {
<<<<<<< Updated upstream
        match mesh(m, id, w, s, None, None) {
=======
        match mesh(m, id, w, s, &cuts, None, None) {
>>>>>>> Stashed changes
            Ok(pieces) => count += pieces.iter().map(|b| b.tris.len()).sum::<usize>(),
            Err(e) if e.contains("triangles") => return MAX_SWEEP_TRIANGLES + 1,
            Err(_) => continue,
        }
        if count > MAX_SWEEP_TRIANGLES {
            break;
        }
    }
    count
}

/// What sweep `s` would be on wall `id` were it added: its triangles, as a tool shows a sweep before the click. None on a wall
/// that can't have one (slanted, gone) or a profile that doesn't build.
pub fn preview(m: &Model, id: Id, s: &WallSweep) -> Vec<[P3; 3]> {
    let Some(w) = m.wall(id) else { return Vec::new() };
    if w.slant != 0.0 || crate::curtain::pattern(m, w).is_some() {
        return Vec::new();
    }
<<<<<<< Updated upstream
    mesh(m, id, w, s, None, None).map(|b| b.into_iter().flat_map(|b| b.tris).collect()).unwrap_or_default()
=======
    mesh(m, id, w, s, &Cuts::of(m, id, w, None), None, None).map(|b| b.into_iter().flat_map(|b| b.tris).collect()).unwrap_or_default()
>>>>>>> Stashed changes
}

/// The face of an upright wall that a ray from `a` through `b` meets first (at or past `a`), as an elevation or a
/// section looks: the wall, where on it, and whether it is the wall's exterior face. What Wall: Sweep places on there. Only
/// walls `shown` says the view shows are met, and each face as far as it runs, past the location line at a corner's join.
pub fn wall_on_ray(m: &Model, a: P3, b: P3, shown: &dyn Fn(Id) -> bool) -> Option<(Id, P3, bool)> {
    // `t` counts the ray's own length: what is behind its start by more than a model tolerance is behind the eye.
    let ray = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    if ray <= 1e-9 {
        return None;
    }
    let behind = TOL / ray;
    // Each face's plane the ray crosses within its wall's height, from the cheap tests alone: how far along it and where.
    let mut crossed: Vec<(f64, Id, P3, bool, f64)> = Vec::new();
    for (id, e) in m.elements.iter() {
        let Element::Wall(w) = e else { continue };
        if w.slant != 0.0 || w.start.dist(w.end) <= TOL || crate::curtain::pattern(m, w).is_some() || !shown(*id) {
            continue;
        }
        if w.arc != 0.0 {
            let from = P2(a[0], a[1]);
            let delta = P2(b[0], b[1]) - from;
            for side in [SweepFace::Exterior, SweepFace::Interior] {
                let Some(path) = path::finish(m, *id, w, side, None) else { continue };
                for t in path.intersections(from, delta) {
                    let z = a[2] + (b[2] - a[2]) * t;
                    if t >= -behind && (m.base_z(w)..=m.top_z(w)).contains(&z) {
                        // A curved face's path is the face itself: no run to check, so NaN for how far along it.
                        let p = from + delta * t;
                        crossed.push((t, *id, [p.0, p.1, z], side == SweepFace::Exterior, f64::NAN));
                    }
                }
            }
            continue;
        }
        // Along it from its start and to its left, unclamped: a straight wall's axis is a line.
        let u = (w.end - w.start).unit();
        let left = P2(-u.1, u.0);
        let (sa, la) = ((P2(a[0], a[1]) - w.start).dot(u), (P2(a[0], a[1]) - w.start).dot(left));
        let (sb, lb) = ((P2(b[0], b[1]) - w.start).dot(u), (P2(b[0], b[1]) - w.start).dot(left));
        if (lb - la).abs() <= 1e-12 {
            continue;
        }
        let (z0, z1) = (m.base_z(w), m.top_z(w));
        let (ext, int) = super::faces(m, w);
        for (left, exterior) in [(ext, true), (int, false)] {
            let t = (left - la) / (lb - la);
            let z = a[2] + (b[2] - a[2]) * t;
            if t < -behind || !(z0..=z1).contains(&z) {
                continue;
            }
            let at = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, z];
            crossed.push((t, *id, at, exterior, sa + (sb - sa) * t));
        }
    }
    // Nearest first, the first whose face runs as far as where the ray crosses it is the one met: how far a face runs (its face
    // line, through the joins at its ends) is worked out only for those nearer than it.
    crossed.sort_by(|p, q| p.0.total_cmp(&q.0));
    crossed.into_iter().find_map(|(_, id, at, exterior, along)| {
        if along.is_nan() {
            return Some((id, at, exterior));
        }
        let w = m.wall(id)?;
        let u = (w.end - w.start).unit();
        let face = if exterior { Face::ExteriorFinish } else { Face::InteriorFinish };
        #[cfg(test)]
        SPANS.with(|n| n.set(n.get() + 1));
        // How far the face runs along the wall: its face line's ends, else the location line's.
        let span = match super::face_line_in(m, id, face, 0.0, None) {
            Some(crate::curves::Curve::Poly { points, .. }) if points.len() >= 2 => {
                points.iter().map(|p| (*p - w.start).dot(u)).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
            }
            _ => (0.0, w.start.dist(w.end)),
        };
        (span.0 - TOL..=span.1 + TOL).contains(&along).then_some((id, at, exterior))
    })
}

#[cfg(test)]
thread_local! {
    static SPANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many faces' runs [`wall_on_ray`] has worked out on this thread: what a test reads to see it works out only those it needs.
#[cfg(test)]
pub(crate) fn spans_measured() -> usize {
    SPANS.with(|n| n.get())
}

fn profile(m: &Model, s: &WallSweep) -> Result<Vec<Region>, String> {
    let regions = m.profile_outline(&s.profile, &s.type_name).ok_or("no profile")??;
    Ok(crate::family::profile::placed(regions.to_vec(), P2(s.offset, 0.0), 0.0, s.flip))
}

/// Carry a profile along the finish face between openings and cut its ends at joins or returns.
<<<<<<< Updated upstream
fn mesh(m: &Model, id: Id, w: &Wall, s: &WallSweep, index: Option<&Index>, phase: Option<&str>) -> Result<Vec<Built>, String> {
    let regions: Arc<[Region]> = profile(m, s)?.into();
    let path = run_in_phase(m, id, w, s, index, phase).ok_or("no face line")?;
    if s.vertical {
        return vertical(m, id, w, s, &regions, path, index, phase);
=======
fn mesh(m: &Model, id: Id, w: &Wall, s: &WallSweep, cuts: &Cuts, index: Option<&Index>, phase: Option<&str>) -> Result<Vec<Built>, String> {
    let regions: Arc<[Region]> = profile(m, s)?.into();
    let path = run_in_phase(m, id, w, s, index, phase).ok_or("no face line")?;
    if s.vertical {
        return vertical(m, w, s, &regions, path, cuts);
>>>>>>> Stashed changes
    }
    if !on_wall(m, w, s) {
        return Err("it misses the wall's height".into());
    }
    if !path.valid_profile(&regions) {
        return Err("profile exceeds the wall radius".into());
    }
    let length = path.length();
    let (a, b) = (path.at(0.0), path.at(length));
    let z = m.base_z(w) + s.height;
    let corners = regions.iter().flat_map(|r| r.outer.iter());
    let (lo, hi, bottom, top) =
        corners.fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(lo, hi, b, t), q| (lo.min(q.0), hi.max(q.0), b.min(q.1), t.max(q.1)));
    let before = meeting(m, id, s, z, a, true, index, phase);
    let after = meeting(m, id, s, z, b, false, index, phase);
    let (da, db) = (path.tangent(0.0), path.tangent(length));
    let (xa, xb) = (across(before.unwrap_or(da), da), across(db, after.unwrap_or(db)));
    // Which of the wall's ends the run's start and end are: an exterior sweep runs from the wall's end to its start.
    let [start_angle, end_angle, openings_angle] = s.returns.angles();
    let ((ret_a, deg_a, off_a), (ret_b, deg_b, off_b)) = match s.face {
        SweepFace::Exterior => ((s.returns.end, end_angle, s.end_offset), (s.returns.start, start_angle, s.start_offset)),
        SweepFace::Interior => ((s.returns.start, start_angle, s.start_offset), (s.returns.end, end_angle, s.end_offset)),
    };
    let at = |p: P2| [p.0, p.1, z];
    let flat = |v: P2| [v.0, v.1, 0.0];
    let piece = |(p, xp): (P2, P2), (q, xq): (P2, P2)| -> Result<Built, String> {
        let tris = crate::family::forms::sweep_run(&regions, (at(p), flat(xp)), (at(q), flat(xq)), [0.0, 0.0, 1.0])?;
        let mut footprint = vec![p + xp * lo, q + xq * lo, q + xq * hi, p + xp * hi];
        if crate::geom::area(&footprint) < 0.0 {
            footprint.reverse();
        }
        Ok(Built { tris, material: s.material.clone(), footprint, arc: None, bottom: z + bottom, top: z + top })
    };
    // A return turns the run into the wall at its angle: the run stops short so that the profile, turned and cut by the
    // wall's face, ends where the run would have, mitred, and a wedge fills from the mitre to the face.
    let depth = hi.max(0.0);
    let (first, last) = (off_a.max(0.0), length - off_b.max(0.0));
    let mut out = Vec::new();
    let mut total = 0;
<<<<<<< Updated upstream
    for (t0, t1) in pieces(m, id, w, path, (z + bottom, z + top), index, phase) {
=======
    for (t0, t1) in pieces(m, w, path, (z, (z + bottom, z + top)), cuts) {
>>>>>>> Stashed changes
        let n = out.len();
        let (t0, t1) = (t0.max(first), t1.min(last));
        if t1 - t0 <= TOL {
            continue;
        }
        // The sweep's own ends, and whether another sweep mitres there (only at the wall's end itself).
        let (end_a, end_b) = (t0 <= first + TOL, t1 >= last - TOL);
        let joined_a = end_a && first <= TOL && before.is_some();
        let joined_b = end_b && last >= length - TOL && after.is_some();
        let (deg0, deg1) = (if end_a { deg_a } else { openings_angle }, if end_b { deg_b } else { openings_angle });
        let (reach0, reach1) = (depth / deg0.to_radians().sin(), depth / deg1.to_radians().sin());
        let turn_a = !joined_a && if end_a { ret_a } else { s.returns.openings };
        let turn_b = !joined_b && if end_b { ret_b } else { s.returns.openings };
        let need = if turn_a { reach0 } else { 0.0 } + if turn_b { reach1 } else { 0.0 };
        let room = depth > TOL && t1 - t0 > need + TOL;
        let (mut u0, mut u1) = (t0, t1);
        let mut x0 = if joined_a { xa } else { right(path.tangent(t0)) };
        let mut x1 = if joined_b { xb } else { right(path.tangent(t1)) };
        if turn_a && room {
            u0 += reach0;
            let c = path.at(u0);
            let d = path.tangent(u0);
            let outward = right(d);
            // Out of the wall at its angle, then along it: from the face's cut to the mitre.
            let (sin, cos) = deg0.to_radians().sin_cos();
            x0 = across(d * cos + outward * sin, d);
            out.push(piece((c, (path.at(t0) - c) * (1.0 / depth)), (c, x0))?);
        }
        if turn_b && room {
            u1 -= reach1;
            let c = path.at(u1);
            let d = path.tangent(u1);
            let into = right(d) * -1.0;
            let (sin, cos) = deg1.to_radians().sin_cos();
            x1 = across(d, d * cos + into * sin);
            out.push(piece((c, x1), (c, (path.at(t1) - c) * (1.0 / depth)))?);
        }
        let ends = [(path.at(u0), x0), (path.at(u1), x1)];
        if path.arc(u0, u1).is_some() {
            out.push(curved_piece(path, [u0, u1], ends, &regions, s, [lo, hi, z, bottom, top])?);
        } else {
            out.push(piece(ends[0], ends[1])?);
        }
        total += out[n..].iter().map(|b| b.tris.len()).sum::<usize>();
        if total > MAX_SWEEP_TRIANGLES {
            return Err("too many sweep triangles".into());
        }
    }
    Ok(out)
}

/// Build a single closed strip on each stretch. Exclude intermediate frames inside an oblique
/// end cut, so that a deep profile cannot double back on itself at a close mitre.
fn curved_piece(
    path: Run,
    [from, to]: [f64; 2],
    ends: [(P2, P2); 2],
    regions: &Arc<[Region]>,
    s: &WallSweep,
    [lo, hi, z, bottom, top]: [f64; 5],
) -> Result<Built, String> {
    let arc = path.arc(from, to).ok_or("no circular face")?;
    let (c, r, _, _) = arc;
    let adjusted = |i: usize, t: f64| {
        let (p, x) = ends[i];
        (p.dist(c) - r).abs() > 1e-6 || x.dist(right(path.tangent(t))) > 1e-9
    };
    let oblique = [adjusted(0, from), adjusted(1, to)];
    let cut = |i: usize, x: f64| {
        let (p, dir) = ends[i];
        path.station(p + dir * x)
    };
    let first = from.max(cut(0, lo)).max(cut(0, hi));
    let last = to.min(cut(1, lo)).min(cut(1, hi));
    let mut frames = vec![ends[0]];
    for t in path.stations(from, to) {
        if t > first + TOL && t < last - TOL {
            frames.push(path.square(t));
        }
    }
    frames.push(ends[1]);
    let metadata = if frames.len() < 2 + usize::from(oblique[0]) + usize::from(oblique[1]) {
        None
    } else {
        let transition = [oblique[0].then_some(frames[1]), oblique[1].then_some(frames[frames.len() - 2])];
        Some(cuts::ArcSweep::new(arc, z, regions.clone(), ends, transition))
    };
    let positions: Vec<_> = frames.iter().map(|(p, x)| ([p.0, p.1, z], [x.0, x.1, 0.0])).collect();
    let tris = crate::family::forms::sweep_frames(regions, &positions, [0.0, 0.0, 1.0])?;
    let edge = |x: f64| frames.iter().map(move |(p, v)| *p + *v * x);
    let mut footprint: Vec<_> = edge(lo).chain(edge(hi).rev()).collect();
    if crate::geom::area(&footprint) < 0.0 {
        footprint.reverse();
    }
    Ok(Built { tris, material: s.material.clone(), footprint, arc: metadata, bottom: z + bottom, top: z + top })
}

/// A vertical sweep `s` of wall `w`, whose face runs from `a` to `b` (the face on the right): up the face where the wall's
/// location line is `along` from its start, the profile's +x out from the face and +y the wall's own way, cut square at both
/// ends; from the wall's base to its top, or where its edited profile covers it there, less the doors' and windows' holes and the voids that
/// reach across the profile's width (each piece stopping square at a head or a sill).
<<<<<<< Updated upstream
#[allow(clippy::too_many_arguments)]
fn vertical(
    m: &Model,
    id: Id,
    w: &Wall,
    s: &WallSweep,
    regions: &[Region],
    path: Run,
    index: Option<&Index>,
    phase: Option<&str>,
) -> Result<Vec<Built>, String> {
=======
fn vertical(m: &Model, w: &Wall, s: &WallSweep, regions: &[Region], path: Run, cuts: &Cuts) -> Result<Vec<Built>, String> {
>>>>>>> Stashed changes
    let axis = super::Axis::of(w);
    let u = axis.tangent(s.along);
    let out = if s.face == SweepFace::Exterior { u.perp() } else { right(u) };
    let c = path.at(path.station(axis.at(s.along, 0.0)));
    if s.along > axis.length() + TOL {
        return Err("it stands past the wall's end".into());
    }
    let base = m.base_z(w);
    let (z0, z1) = (base, m.top_z(w));
    if z1 - z0 <= TOL {
        return Err("the wall has no height".into());
    }
    // Its width along the wall, as the profile's y runs.
    let (wide0, wide1) = regions.iter().flat_map(|r| r.outer.iter()).fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.1), hi.max(q.1)));
    if wide0 > wide1 {
        return Err("no profile".into());
    }
    let mut spans: Vec<(f64, f64)> = if w.profile.is_empty() {
        vec![(z0, z1)]
    } else {
        super::profile::heights_at(w, s.along + (wide0 + wide1) / 2.0).into_iter().map(|(lo, hi)| (base + lo, base + hi)).collect()
    };
<<<<<<< Updated upstream
    let holes: Vec<(f64, f64)> = super::openings_of(m, id, index)
        .filter_map(|e| match e {
            Element::Door(o) | Element::Window(o) => super::hole_in_phase(m, w, e, o, phase),
            _ => None,
        })
        .filter(|h| {
            let (p, q) = (h.s0, h.s1);
            p.min(q) < s.along + wide1 - TOL && p.max(q) > s.along + wide0 + TOL
        })
=======
    let mut holes: Vec<(f64, f64)> = cuts
        .holes
        .iter()
        .filter(|o| o.voided.is_none())
        .map(|o| o.hole)
        .filter(|h| origin_crosses(h.s0.min(h.s1), h.s0.max(h.s1), s.along, (s.along + wide0, s.along + wide1), false))
>>>>>>> Stashed changes
        .map(|h| (h.bottom, h.top))
        .collect();
    if !cuts.voids.is_empty() {
        // Up the face just inside it, a hair either side of the origin line: a void cuts where it holds both.
        let up = |along: f64| -> Vec<(f64, P3)> {
            let p = path.at(path.station(axis.at(along, 0.0))) - out * voids::INSET;
            vec![(z0, [p.0, p.1, z0]), (z1, [p.0, p.1, z1])]
        };
        let (before, after) = (up(s.along - OPENING_EDGE), up(s.along + OPENING_EDGE));
        holes.extend(voids::cut_by(&cuts.voids, &before, Some(after.as_slice())));
    }
    for (lo, hi) in holes {
        spans = spans.into_iter().flat_map(|(p, q)| [(p, q.min(lo)), (p.max(hi), q)]).filter(|(p, q)| q - p > TOL).collect();
    }
    let mut built = Vec::new();
    for (p, q) in spans {
        let tris = crate::family::forms::sweep_run(
            regions,
            ([c.0, c.1, p], [out.0, out.1, 0.0]),
            ([c.0, c.1, q], [out.0, out.1, 0.0]),
            [u.0, u.1, 0.0],
        )?;
        let mut footprint = crate::geom::hull(regions.iter().flat_map(|r| r.outer.iter()).map(|r| c + out * r.0 + u * r.1).collect());
        if crate::geom::area(&footprint) < 0.0 {
            footprint.reverse();
        }
        built.push(Built { tris, material: s.material.clone(), footprint, arc: None, bottom: p, top: q });
    }
    Ok(built)
}

<<<<<<< Updated upstream
/// The stretches, as distances along a sweep's finish face, that the holes of wall `id`'s doors and
/// windows leave of it, where a hole reaches up into `span` (the sweep's bottom and top): the run whole without one.
pub(super) fn pieces(
    m: &Model,
    id: Id,
    w: &Wall,
    path: Run,
    span: (f64, f64),
    index: Option<&Index>,
    phase: Option<&str>,
) -> Vec<(f64, f64)> {
    let axis = super::Axis::of(w);
    let length = path.length();
    let mut gaps: Vec<(f64, f64)> = super::openings_of(m, id, index)
        .filter_map(|e| match e {
            Element::Door(o) | Element::Window(o) => super::hole_in_phase(m, w, e, o, phase),
            _ => None,
=======
/// How far inside an opening's edge a sweep's origin line must run before the opening cuts it, in mm: a sweep set on a head,
/// or a rounding error under it, runs on whole; anything clearly inside the opening splits it.
pub(crate) const OPENING_EDGE: f64 = 0.15;

/// Whether a sweep whose origin line stands at `origin` sits on an opening's bottom edge `lo` and its profile reaches up into
/// the opening from there (`reach_up`): a baseboard on the floor at a door. Such a sweep is cut, as one inside it is.
fn on_bottom_edge_reaching_in(lo: f64, origin: f64, reach_up: f64) -> bool {
    (origin - lo).abs() <= OPENING_EDGE && reach_up > origin + TOL
}

/// Whether an opening spanning `lo..hi` cuts a sweep whose origin line stands at `origin` and whose profile reaches from
/// `reach.0` to `reach.1` across it: only where the origin line runs through the opening, more than
/// [`OPENING_EDGE`] inside it, whatever else of the profile the opening meets; an origin on or just inside its top edge runs
/// on whole. On the bottom edge (`bottom_edge`, a horizontal sweep's sill or floor) it is cut when the profile reaches up into
/// the opening from there ([`on_bottom_edge_reaching_in`]).
pub(super) fn origin_crosses(lo: f64, hi: f64, origin: f64, reach: (f64, f64), bottom_edge: bool) -> bool {
    hi - lo > TOL
        && origin < hi - OPENING_EDGE
        && (origin > lo + OPENING_EDGE || (bottom_edge && on_bottom_edge_reaching_in(lo, origin, reach.1)))
}

/// The stretches, as distances along a sweep's finish face, that the holes of wall `id`'s doors and windows leave of it,
/// where the sweep's origin line (`span.0` its height in the model) runs through a hole ([`origin_crosses`], `span.1` the
/// profile's bottom and top) or one of the wall's real voids ([`voids`]): the run whole without one. A door's hole counts down to the floor it opens onto, so a baseboard
/// always stops at a door, even one whose sill raises its opening.
pub(super) fn pieces(m: &Model, w: &Wall, path: Run, (origin, span): (f64, (f64, f64)), cuts: &Cuts) -> Vec<(f64, f64)> {
    let axis = super::Axis::of(w);
    let length = path.length();
    let foot = m.base_z(w);
    let levels: Vec<f64> = m.levels().into_iter().map(|(_, l)| l.elevation).collect();
    let mut gaps: Vec<(f64, f64)> = cuts
        .holes
        .iter()
        .filter_map(|o| {
            if !o.door || !cuts.doors_to_floor {
                return o.voided.is_none().then_some(o.hole);
            }
            // A door stops a baseboard whatever its sill: its hole counts down to the floor it opens onto (the highest level
            // at or under its bottom, never under the wall's foot), so one high in a tall wall leaves the floors below alone.
            // A door with voids of its own keeps that strip up to where they begin, over its sill or a threshold; they cut
            // the rest. It laps them by a hair, so no origin falls between the two.
            let h = o.hole;
            let floor = levels.iter().copied().filter(|z| *z <= h.bottom + OPENING_EDGE).fold(foot, f64::max);
            // A subfloor, a level or the wall's own foot, lies less than the baseboard's own height under that floor: one that
            // stands on it (its origin between the two) and reaches over the floor is that floor's baseboard. A band from lower
            // down runs on.
            let stands_on = |z: f64| z < floor && floor - z < span.1 - origin && origin >= z - OPENING_EDGE && span.1 > floor + TOL;
            let floor = levels.iter().copied().chain([foot]).filter(|z| stands_on(*z)).fold(floor, f64::min);
            Some(super::Hole { bottom: h.bottom.min(floor), top: o.voided.map_or(h.top, |from| from + 3.0 * OPENING_EDGE), ..h })
>>>>>>> Stashed changes
        })
        .filter(|h| origin_crosses(h.bottom, h.top, origin, span, true))
        .map(|h| {
            let (u, v) = (path.station(axis.at(h.s0, 0.0)), path.station(axis.at(h.s1, 0.0)));
            (u.min(v).max(0.0), u.max(v).min(length))
        })
        .filter(|(u, v)| v - u > TOL)
        .collect();
    if !cuts.voids.is_empty() {
        // The origin line just inside the face, a hair over and under the origin: a void cuts where it holds the line over,
        // and the line under too unless the profile reaches up into it (the edge rule of `origin_crosses`).
        let line = |z: f64| -> Vec<(f64, P3)> {
            path.stations(0.0, length)
                .into_iter()
                .map(|t| {
                    let p = path.at(t) - right(path.tangent(t)) * voids::INSET;
                    (t, [p.0, p.1, z])
                })
                .collect()
        };
        let (over, under) = (line(origin + OPENING_EDGE), line(origin - OPENING_EDGE));
        let reaches_up = span.1 > origin + TOL;
        let cut = voids::cut_by(&cuts.voids, &over, (!reaches_up).then_some(under.as_slice()));
        gaps.extend(cut.into_iter().map(|(u, v)| (u.max(0.0), v.min(length))).filter(|(u, v)| v - u > TOL));
    }
    // An edited profile: where the wall doesn't cover the sweep's whole height, a gap as an opening's.
    if !w.profile.is_empty() {
        let base = m.base_z(w);
        let (lo, hi) = super::profile::extent(w).unwrap_or((0.0, 0.0));
        let (b, t) = ((span.0 - base).max(lo) + 1e-3, (span.1 - base).min(hi) - 1e-3);
        let covered = |up: f64| super::profile::spans_at_height(w, up);
        let (under, over) = (covered(b), covered(t));
        let mut kept: Vec<(f64, f64)> = Vec::new();
        if b < t {
            for (p, q) in &under {
                for (r, v) in &over {
                    let (x, y) = (p.max(*r), q.min(*v));
                    if y - x > TOL {
                        kept.push((x, y));
                    }
                }
            }
        }
        kept.sort_by(|x, y| x.0.total_cmp(&y.0));
        // Along the wall from its start, as distances along the run.
        let run = |s: f64| path.station(axis.at(s, 0.0));
        let mut from = f64::MIN;
        let mut cover: Vec<(f64, f64)> = kept.iter().map(|(x, y)| (run(*x).min(run(*y)), run(*x).max(run(*y)))).collect();
        cover.sort_by(|x, y| x.0.total_cmp(&y.0));
        for (x, y) in cover {
            if x > from {
                gaps.push((from.max(-1.0), x.min(length + 1.0)));
            }
            from = from.max(y);
        }
        gaps.push((from.max(-1.0), length + 1.0));
        gaps.retain(|(x, y)| y - x > TOL && *y > 0.0 && *x < length);
        for g in &mut gaps {
            (g.0, g.1) = (g.0.max(0.0), g.1.min(length));
        }
    }
    gaps.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out = Vec::new();
    let mut from = 0.0;
    for (u, v) in gaps {
        if u - from > TOL {
            out.push((from, u));
        }
        from = f64::max(from, v);
    }
    if length - from > TOL {
        out.push((from, length));
    }
    out
}

/// A symbolic line of a sweep's profile where a section cuts the sweep: its points in the section's axes, and the project's
/// line style and the colour its symbol gives it (none, as the view draws the wall's lines).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SymbolicLine {
    pub(crate) pts: Vec<P2>,
    pub(crate) style: Option<String>,
    pub(crate) color: Option<[u8; 3]>,
}

/// Wall `id`'s sweeps' symbolic lines where a section's line from `start` along `u` (a unit) cuts them square to their run:
/// each profile family's own symbols (lines and arcs, Revit's lines a profile draws but never builds), placed as its outline
/// is, as polylines in the section's axes (along `u` from `start`, and up). A cut that isn't square to a sweep's run, a
/// vertical sweep, and a cut where a door or a window stops a sweep, draw none: only a section square to the run shows them.
pub(crate) fn symbolic(m: &Model, id: Id, start: P2, u: P2, index: Option<&Index>) -> Vec<SymbolicLine> {
    let Some(w) = m.wall(id) else { return Vec::new() };
    if w.sweeps.is_empty() || w.arc != 0.0 || w.slant != 0.0 || crate::curtain::pattern(m, w).is_some() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for s in w.sweeps.iter().filter(|s| !s.vertical) {
        let Some(f) = m.families.get(&s.profile).filter(|f| !f.symbols.is_empty()) else { continue };
        let Ok(values) = f.values(&s.type_name, &Default::default()) else { continue };
        // Its symbolic lines as its type's locks carry them with the outline.
        let Ok(f) = f.flexed(&values) else { continue };
        let Ok(marks) = crate::family::annotation::marks_indexed(&f, &values) else { continue };
        let Some(path) = run(m, id, w, s, index) else { continue };
        let length = path.length();
        if length <= TOL {
            continue;
        }
        let (a, d) = (path.at(0.0), path.tangent(0.0));
        // Square to the run: the section's line runs across it, and crosses it within its length.
        if d.dot(u).abs() > 1e-6 {
            continue;
        }
        let n = u.perp();
        let along = (start - a).dot(n) / d.dot(n);
        let (first, last) = match s.face {
            SweepFace::Exterior => (s.end_offset.max(0.0), length - s.start_offset.max(0.0)),
            SweepFace::Interior => (s.start_offset.max(0.0), length - s.end_offset.max(0.0)),
        };
        if !along.is_finite() || along < first - TOL || along > last + TOL {
            continue;
        }
        let z = m.base_z(w) + s.height;
        let Some(bottom_top) = f
            .profile_regions(&s.type_name, &Default::default())
            .ok()
            .map(|r| r.iter().flat_map(|r| r.outer.iter()).fold((f64::MAX, f64::MIN), |(lo, hi), q| (lo.min(q.1), hi.max(q.1))))
        else {
            continue;
        };
        if !pieces(m, w, path, (z, (z + bottom_top.0, z + bottom_top.1)), &Cuts::of(m, id, w, index))
            .iter()
            .any(|(t0, t1)| (*t0 - TOL..=*t1 + TOL).contains(&along))
        {
            continue;
        }
        let (c, square) = (a + d * along, right(d));
        let at = |p: P2| {
            let x = s.offset + if s.flip { -p.0 } else { p.0 };
            P2((c + square * x - start).dot(u), z + p.1)
        };
        for (i, mark) in marks {
            if let crate::family::annotation::PaperMark::Line { pts, style } = mark
                && pts.len() >= 2
                && pts.iter().all(|p| p.0.is_finite() && p.1.is_finite())
            {
                let color = f.symbols.get(i).and_then(|y| y.color);
                out.push(SymbolicLine { pts: pts.into_iter().map(at).collect(), style, color });
            }
        }
    }
    out
}
