//! Wall sweeps (Revit's Wall Sweep): a profile family's cross-section carried along a straight wall's exterior or interior
//! face, its origin on the face at a height over the wall's base, moved out from the face by an offset, standing out from
//! the wall (the profile's +x away from the face, its +y up). Each is the wall's own (`Wall::sweeps`) and is worked out from
//! the wall whenever it is drawn, so it follows the wall's ends, joins and height.
//!
//! Where two sweeps meet at a corner they mitre when they are the same sweep: the same profile family and type, the same
//! face, flip and offset, and their origins at the same place (the same height in the model, the two face lines meeting
//! there). That is the only rule, as in Revit: nothing joins them otherwise, and a sweep whose end isn't met so is cut
//! square to the wall, butting or overlapping the other. A sweep on another wall's face that runs into its side is cut
//! square too.

use serde::{Deserialize, Serialize};

use super::Face;
use super::Index;
use crate::geom::{P2, Region};
use crate::ids::Id;
use crate::model::{Model, TOL, Wall};
use crate::view3d::P3;

/// How many sweeps one wall holds.
pub const MAX_SWEEPS: usize = 32;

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
}

fn is_exterior(f: &SweepFace) -> bool {
    *f == SweepFace::Exterior
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

impl WallSweep {
    /// Whether it and `o` are the same sweep, so they mitre where their origins meet.
    fn same(&self, o: &WallSweep) -> bool {
        self.profile == o.profile
            && self.type_name == o.type_name
            && self.face == o.face
            && self.flip == o.flip
            && (self.offset - o.offset).abs() <= TOL
    }
}

/// Why wall `w`'s sweeps can't be, if they can't: too many, a number out of the model's limits, a wall that isn't straight and
/// upright, a profile that isn't a profile family of the project's or a type it hasn't, a material the library hasn't.
pub(crate) fn check(m: &Model, w: &Wall, who: &str) -> Result<(), String> {
    if w.sweeps.is_empty() {
        return Ok(());
    }
    if w.sweeps.len() > MAX_SWEEPS {
        return Err(format!("{who}: it has {} sweeps; a wall holds up to {MAX_SWEEPS}", w.sweeps.len()));
    }
    if w.arc != 0.0 || w.slant != 0.0 {
        return Err(format!("{who}: a curved or slanted wall can't have sweeps yet; clear its `sweeps` or make it straight and upright"));
    }
    for (i, s) in w.sweeps.iter().enumerate() {
        let what = format!("{who} sweep {i}");
        for (k, v) in [("height", s.height), ("offset", s.offset)] {
            if !v.is_finite() || v.abs() > crate::model::MAX_COORD {
                return Err(format!("{what}: `{k}` is a length in mm within the model's limits, not {v}"));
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
        if !s.material.is_empty() && !m.materials.contains_key(&s.material) {
            return Err(format!("{what}: material `{}` isn't in the library; add it with `material`", s.material));
        }
    }
    Ok(())
}

/// The face line sweep `s` of wall `id` runs along, in the way it runs (the face on its right, the profile's +x out from the
/// wall): its two ends. A wall's exterior is to the left of its start to its end, so an exterior sweep runs from its end to its
/// start.
fn run(m: &Model, id: Id, w: &Wall, s: &WallSweep, index: Option<&Index>) -> Option<(P2, P2)> {
    let face = match s.face {
        SweepFace::Exterior => Face::ExteriorFinish,
        SweepFace::Interior => Face::InteriorFinish,
    };
    let crate::curves::Curve::Poly { points, .. } = super::face_line_in(m, id, face, 0.0, index)? else { return None };
    let (a, b) = (*points.first()?, *points.last()?);
    if a.dist(b) <= TOL {
        return None;
    }
    // Along the wall's own way: start to end.
    let (a, b) = if (b - a).dot(w.end - w.start) >= 0.0 { (a, b) } else { (b, a) };
    Some(match s.face {
        SweepFace::Exterior => (b, a),
        SweepFace::Interior => (a, b),
    })
}

/// The right of `d` in plan, square to it.
fn right(d: P2) -> P2 {
    P2(d.1, -d.0)
}

/// The way a sweep's profile x runs across its end at `at` (`before` the way it comes in, `after` the way it goes on): square
/// to the run where nothing meets it, else the mitre's, as long as it must be to keep the profile's size.
fn across(before: P2, after: P2) -> P2 {
    let m = (right(before) + right(after)).unit();
    let c = m.dot(right(before));
    if c < 0.05 { right(before) } else { m * (1.0 / c) }
}

/// The run of the same sweep on another wall joined to wall `id` that meets this one's run end to end at `at`: the way it
/// runs, if one does. `ends_here` looks for one whose run ends at `at` (it comes before), else one that starts there.
fn meeting(m: &Model, id: Id, s: &WallSweep, z: f64, at: P2, ends_here: bool, index: Option<&Index>) -> Option<P2> {
    let mut others = Vec::new();
    for at_end in [false, true] {
        others.extend(super::joined(m, id, at_end).0);
    }
    others.sort_unstable();
    others.dedup();
    for o in others {
        let Some(ow) = m.wall(o) else { continue };
        if ow.arc != 0.0 || ow.slant != 0.0 {
            continue;
        }
        for os in ow.sweeps.iter().filter(|os| os.same(s) && (m.base_z(ow) + os.height - z).abs() <= TOL) {
            let Some((a, b)) = run(m, o, ow, os, index) else { continue };
            let end = if ends_here { b } else { a };
            if end.dist(at) <= TOL {
                return Some((b - a).unit());
            }
        }
    }
    None
}

/// A wall sweep worked out: its triangles in the model, the material it names, what it covers seen from above (a ring,
/// counter-clockwise) and the heights it spans.
pub(crate) struct Built {
    pub(crate) tris: Vec<[P3; 3]>,
    pub(crate) material: String,
    pub(crate) footprint: Vec<P2>,
    pub(crate) bottom: f64,
    pub(crate) top: f64,
}

/// Wall `id`'s sweeps, each as its triangles in the model and the material it names: those that can't be built (a profile
/// gone, a face line with no length) left out.
pub(crate) fn meshes(m: &Model, id: Id, index: Option<&Index>) -> Vec<(Vec<[P3; 3]>, String)> {
    built(m, id, index).into_iter().map(|b| (b.tris, b.material)).collect()
}

/// Wall `id`'s sweeps worked out ([`Built`]): those that can't be built left out.
pub(crate) fn built(m: &Model, id: Id, index: Option<&Index>) -> Vec<Built> {
    let Some(w) = m.wall(id) else { return Vec::new() };
    if w.sweeps.is_empty() || w.arc != 0.0 || w.slant != 0.0 {
        return Vec::new();
    }
    w.sweeps.iter().filter_map(|s| mesh(m, id, w, s, index).ok()).collect()
}

/// Sweep `s` of wall `id`, worked out.
fn mesh(m: &Model, id: Id, w: &Wall, s: &WallSweep, index: Option<&Index>) -> Result<Built, String> {
    let f = m.families.get(&s.profile).ok_or("no profile")?;
    let regions: Vec<Region> = f.profile_regions(&s.type_name, &Default::default())?;
    let regions = crate::family::profile::placed(regions, P2(s.offset, 0.0), 0.0, s.flip);
    let (a, b) = run(m, id, w, s, index).ok_or("no face line")?;
    let d = (b - a).unit();
    let z = m.base_z(w) + s.height;
    let before = meeting(m, id, s, z, a, true, index).unwrap_or(d);
    let after = meeting(m, id, s, z, b, false, index).unwrap_or(d);
    let (xa, xb) = (across(before, d), across(d, after));
    let at = |p: P2| [p.0, p.1, z];
    let flat = |v: P2| [v.0, v.1, 0.0];
    let tris = crate::family::forms::sweep_run(&regions, (at(a), flat(xa)), (at(b), flat(xb)), [0.0, 0.0, 1.0])?;
    let corners = regions.iter().flat_map(|r| r.outer.iter());
    let (lo, hi, bottom, top) =
        corners.fold((f64::MAX, f64::MIN, f64::MAX, f64::MIN), |(lo, hi, b, t), q| (lo.min(q.0), hi.max(q.0), b.min(q.1), t.max(q.1)));
    let mut footprint = vec![a + xa * lo, b + xb * lo, b + xb * hi, a + xa * hi];
    if crate::geom::area(&footprint) < 0.0 {
        footprint.reverse();
    }
    Ok(Built { tris, material: s.material.clone(), footprint, bottom: z + bottom, top: z + top })
}
