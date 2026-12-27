//! Posts and balusters shaped by a family of [`Category::Baluster`] (a turned baluster, a newel): the family stands on its
//! origin, z up, its x along the railing. The railing gives each its `Height` parameter, and the family's own formulas say
//! what of it stretches (a square end) and what doesn't (a turning).

use std::sync::Arc;

use super::Line;
use crate::family::{self, Category, Val};
use crate::geom::P2;
use crate::model::{Model, PostPart, RailProfile};
use crate::view3d::P3;
use crate::walls::Plane;

/// The parameter a railing sets, where a family has it: how high the upright is, from what it stands on to what it goes up to.
pub const HEIGHT: &str = "Height";
/// The most different heights one railing's families are built at; its other uprights keep their plain shape.
pub const MAX_HEIGHTS: usize = 500;
/// The most triangles the families' shapes make in one railing.
pub const MAX_TRIANGLES: usize = 2_000_000;
/// How far an upright may end from where it should before it is said not to fit, mm.
const FITS: f64 = 1.0;

/// One form of a family standing as an upright: where its foot is, which way its x goes in plan, and how high the whole
/// upright was asked to be.
#[derive(Clone, Debug)]
pub struct Upright {
    pub family: RailProfile,
    pub foot: P3,
    pub along: P2,
    pub height: f64,
    /// How high its family is built where the rest of its height is in its foot ([`Grows::Bottom`](crate::model::Grows)).
    pub(super) short: Option<f64>,
    shape: Arc<Vec<family::Piece>>,
    piece: usize,
}

impl Upright {
    /// The form, in the family's own axes.
    fn local(&self) -> Option<&family::Piece> {
        self.shape.get(self.piece)
    }

    fn plan(&self, q: P2) -> P2 {
        P2(self.foot[0], self.foot[1]) + self.along * q.0 + self.along.perp() * q.1
    }

    /// Its triangles where it stands, and how many of them close its ends.
    pub fn mesh(&self) -> (Vec<[P3; 3]>, usize) {
        let Some(p) = self.local() else { return (Vec::new(), 0) };
        let place = |v: P3| {
            let q = self.plan(P2(v[0], v[1]));
            [q.0, q.1, self.foot[2] + v[2]]
        };
        (p.tris.iter().map(|t| t.map(place)).collect(), p.caps)
    }

    /// Whether it is the same kept shape as `other`, not one made again.
    #[cfg(test)]
    pub(super) fn shares(&self, other: &Upright) -> bool {
        Arc::ptr_eq(&self.shape, &other.shape)
    }

    /// Whether it is round, so its sides are drawn smooth.
    pub fn round(&self) -> bool {
        self.local().is_some_and(|p| p.round)
    }

    /// How many triangles it is.
    pub(super) fn count(&self) -> usize {
        self.local().map_or(0, |p| p.tris.len())
    }

    /// Its outline seen from above.
    pub fn outline(&self) -> Vec<P2> {
        self.local().map_or_else(Vec::new, |p| p.outline.iter().map(|q| self.plan(*q)).collect())
    }

    /// How high its bottom is.
    pub fn bottom(&self) -> f64 {
        self.foot[2] + self.local().map_or(0.0, |p| p.bottom)
    }

    /// The box round it, square to the railing.
    pub fn prism(&self) -> Option<(Vec<P2>, Plane, Plane)> {
        let p = self.local()?;
        let (mut lo, mut hi) = (P2(f64::MAX, f64::MAX), P2(f64::MIN, f64::MIN));
        for q in &p.outline {
            lo = P2(lo.0.min(q.0), lo.1.min(q.1));
            hi = P2(hi.0.max(q.0), hi.1.max(q.1));
        }
        (hi.0 > lo.0 && hi.1 > lo.1).then(|| {
            let ring = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(|q| self.plan(q)).to_vec();
            (ring, Plane::flat(self.foot[2] + p.bottom), Plane::flat(self.foot[2] + p.top))
        })
    }
}

/// What a family gives an upright `height` high (none: as it is drawn), or why it can't.
fn made(m: &Model, f: &RailProfile, height: Option<f64>) -> Result<Vec<family::Piece>, String> {
    let fam = m
        .families
        .get(&f.family)
        .ok_or_else(|| format!("there's no family `{}`; load a baluster family (`category: baluster`) first", f.family))?;
    if fam.category != Category::Baluster {
        return Err(format!("`{}` isn't a baluster family (`category: baluster`)", f.family));
    }
    if !fam.types.contains_key(&f.type_name) {
        let names: Vec<&str> = fam.types.keys().map(String::as_str).collect();
        return Err(format!("baluster family `{}` has no type `{}` (there are: {})", f.family, f.type_name, names.join(", ")));
    }
    let seeds = height.map(|h| (HEIGHT.to_string(), Val::Number(h))).into_iter().collect();
    let why = |e: String| format!("baluster family `{}` type `{}` can't be built: {e}", f.family, f.type_name);
    let values = fam.values_seeded(&f.type_name, &Default::default(), family::DEFAULT_WALL, &seeds).map_err(why)?;
    let mut pieces = fam.pieces(&values).map_err(why)?;
    pieces.retain(|p| !p.tris.is_empty());
    let usable = |v: f64| v.is_finite() && v.abs() <= crate::model::MAX_COORD;
    if !pieces.iter().all(|p| p.tris.iter().flatten().flatten().all(|v| usable(*v))) {
        return Err(why("it reaches past what a model may hold".into()));
    }
    Ok(pieces)
}

/// A family's forms at `height`, kept with the model's other family shapes, so each is built once until a family changes.
/// None where it can't be built.
fn shape(m: &Model, f: &RailProfile, height: Option<f64>) -> Option<Arc<Vec<family::Piece>>> {
    let key = (f.family.clone(), f.type_name.clone(), false, format!("upright {height:?}"));
    let kept = m.derived.shape(&m.families, &key, || made(m, f, height).unwrap_or_default());
    (!kept.pieces().is_empty()).then(|| kept.shared())
}

/// Why family type `f` can't shape an upright, if it can't: it is no baluster family of the project's, or has nothing in it.
pub fn check(m: &Model, f: &RailProfile) -> Result<(), String> {
    if shape(m, f, None).is_some() {
        return Ok(());
    }
    made(m, f, None)?;
    Err(format!("baluster family `{}` type `{}` has no solid form yet; draw one first", f.family, f.type_name))
}

/// How wide (across the railing) and how deep (along it) what family `f` builds is: each twice the farthest it reaches from
/// its origin, so what stands beside it stays clear of it.
pub fn size(m: &Model, f: &RailProfile) -> Option<(f64, f64)> {
    let pieces = shape(m, f, None)?;
    let (mut along, mut across) = (0.0_f64, 0.0_f64);
    for v in pieces.iter().flat_map(|p| p.tris.iter().flatten()) {
        (along, across) = (along.max(v[0].abs()), across.max(v[1].abs()));
    }
    (along > 0.0 && across > 0.0).then_some((across * 2.0, along * 2.0))
}

/// Sizes an upright shaped by a family by what the family builds.
pub(super) fn sized(m: &Model, p: &mut PostPart) {
    if let Some(size) = p.family.as_ref().and_then(|f| size(m, f)) {
        (p.width, p.depth) = size;
    }
}

/// The family of the one of `p` that stands `s` along a railing `length` long: at its start or its end, the one it has there.
pub(super) fn family_at(p: &PostPart, s: f64, length: f64) -> Option<&RailProfile> {
    let own = match s {
        s if s < 1.0 => p.start_family.as_ref(),
        s if s > length - 1.0 => p.end_family.as_ref(),
        _ => None,
    };
    own.or(p.family.as_ref())
}

/// How many triangles one upright of family `f` is, as it is drawn.
pub(super) fn triangles(m: &Model, f: &RailProfile) -> usize {
    shape(m, f, None).map_or(0, |s| s.iter().map(|p| p.tris.len()).sum())
}

/// How many heights are tried for the shortest one a family can be built at.
const TRIES: usize = 8;

/// The shortest of `heights` (sorted) family `f` can be built at.
pub(super) fn shortest(m: &Model, f: &RailProfile, heights: &[f64]) -> Option<f64> {
    heights.iter().take(TRIES).map(|h| rounded(*h)).find(|h| shape(m, f, Some(*h)).is_some())
}

/// A height as families are built at it: up to the next tenth, so an upright never ends short of what it goes up to.
fn rounded(height: f64) -> f64 {
    (height * 10.0 - 1e-6).ceil() / 10.0
}

/// [`stand`], the family built `short` high and its foot run down the rest: its turnings keep their place under its top.
pub(super) fn stand_grown(m: &Model, f: &RailProfile, foot: P3, along: P2, height: f64, short: f64) -> Vec<(Upright, String)> {
    let height = rounded(height);
    let more = height - short;
    let said = |mut forms: Vec<(Upright, String)>| {
        forms.iter_mut().for_each(|(u, _)| u.short = Some(short));
        forms
    };
    if more <= 0.0 {
        return said(stand(m, f, foot, along, height));
    }
    let key = (f.family.clone(), f.type_name.clone(), false, format!("upright {height:?} over {short:?}"));
    let kept = m.derived.shape(&m.families, &key, || {
        let mut pieces = made(m, f, Some(short)).unwrap_or_default();
        let low = pieces.iter().map(|p| p.bottom).fold(f64::MAX, f64::min);
        let up = |z: &mut f64| *z += if *z > low + FOOT { more } else { 0.0 };
        for p in &mut pieces {
            p.tris.iter_mut().flatten().for_each(|q| up(&mut q[2]));
            up(&mut p.bottom);
            up(&mut p.top);
        }
        pieces
    });
    if kept.pieces().is_empty() { Vec::new() } else { said(whole(f, foot, along, height, &kept.shared())) }
}

/// How near a family's lowest point a corner of it is at its foot, mm.
const FOOT: f64 = 0.01;

/// The forms of an upright of family `f` from `foot`, `height` high, its x going `along`, each with the material it names;
/// none where the family can't be built so high.
pub(super) fn stand(m: &Model, f: &RailProfile, foot: P3, along: P2, height: f64) -> Vec<(Upright, String)> {
    let height = rounded(height);
    let Some(shape) = shape(m, f, Some(height)) else { return Vec::new() };
    whole(f, foot, along, height, &shape)
}

/// Every form of `shape` as an upright from `foot`, each with the material it names.
pub(super) fn whole(f: &RailProfile, foot: P3, along: P2, height: f64, shape: &Arc<Vec<family::Piece>>) -> Vec<(Upright, String)> {
    (0..shape.len())
        .map(|piece| {
            let material = shape.get(piece).map_or_else(String::new, |p| p.material.clone());
            (Upright { family: f.clone(), foot, along, height, short: None, shape: Arc::clone(shape), piece }, material)
        })
        .collect()
}

/// The lowest and the highest `line` goes within `half` of `s` along it, not past a step it goes straight up or down.
pub(super) fn reach(line: &Line, s: f64, half: f64) -> Option<(f64, f64)> {
    let (_, z, _) = line.point(s)?;
    let (mut lo, mut hi) = (z, z);
    let mut see = |z: f64| (lo, hi) = (lo.min(z), hi.max(z));
    let step = |i: usize| match (line.pts.get(i), line.pts.get(i + 1)) {
        (Some(a), Some(b)) => a.0.dist(b.0) <= 1.0 + 1e-9 && (a.1 - b.1).abs() > 1.0,
        _ => true,
    };
    let after = line.at.partition_point(|a| *a <= s);
    // On along it, then back.
    let (mut i, mut open) = (after, after == 0 || !step(after - 1));
    while let (true, Some(a)) = (open, line.at.get(i)) {
        if *a >= s + half {
            line.point(s + half).into_iter().for_each(|(_, z, _)| see(z));
            break;
        }
        line.pts.get(i).into_iter().for_each(|(_, z)| see(*z));
        open = !step(i);
        i += 1;
    }
    let mut i = after;
    while let Some(k) = i.checked_sub(1).filter(|k| !step(*k)) {
        let Some(a) = line.at.get(k) else { break };
        if *a <= s - half {
            line.point(s - half).into_iter().for_each(|(_, z, _)| see(z));
            break;
        }
        line.pts.get(k).into_iter().for_each(|(_, z)| see(*z));
        i = k;
    }
    Some((lo, hi))
}

/// How a railing's families fit it: how many uprights they shape, and how many of those couldn't be built so high (and keep
/// their plain shape), end over or under what they go up to, or could come out through a sloped rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fit {
    pub shaped: usize,
    pub plain: usize,
    pub off: usize,
    pub through: usize,
}

impl Fit {
    /// Counts one built as `forms`, asked to be `height` high.
    pub(super) fn count(&mut self, forms: &[(Upright, String)], height: f64) {
        self.shaped += 1;
        let top = forms.iter().filter_map(|(u, _)| u.local()).map(|p| p.top).reduce(f64::max);
        match top {
            None => self.plain += 1,
            Some(t) if (t - height).abs() > FITS => self.off += 1,
            Some(_) => {}
        }
    }

    /// What to tell whoever made the railing, one line for each thing amiss.
    pub fn notes(&self) -> Vec<String> {
        let n = self.shaped;
        [
            (self.plain, "can't be built as high as they stand, so they are drawn plain; shorten what the family keeps fixed"),
            (self.off, "end over or under what they go up to; the family needs a `Height` parameter that its forms follow"),
            (self.through, "may come out through the sloped rail over them; use a deeper or wider rail, or a narrower top"),
        ]
        .into_iter()
        .filter(|(k, _)| *k > 0)
        .map(|(k, what)| format!("{k} of {n} posts and balusters shaped by a family {what}"))
        .collect()
    }
}
