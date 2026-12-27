//! Measured lengths and volumes of wall sweep runs.

use super::{SweepFace, WallSweep, pieces, profile, run};
use crate::geom::{Region, ring_edges};
use crate::ids::Id;
use crate::model::{Model, TOL, Wall};
use crate::walls::Index;

pub(crate) struct Measure {
    /// Developed length in mm, measured through the area centroid of the placed profile.
    pub(crate) length: f64,
    /// Nominal run volume, in mm³.
    pub(crate) volume: f64,
}

/// Length and volume of the sweep between its stops. The horizontal run accounts for end offsets and openings,
/// with the same measurements as if the ends were square.
pub(crate) fn measure(m: &Model, id: Id, w: &Wall, s: &WallSweep, index: Option<&Index>) -> Option<Measure> {
    if w.slant != 0.0 || crate::curtain::pattern(m, w).is_some() {
        return None;
    }
    let run = run(m, id, w, s, index)?;
    let regions = profile(m, s).ok()?;
    if !s.vertical && !run.valid_profile(&regions) {
        return None;
    }
    let (area, x) = section(&regions)?;
    let cuts = super::Cuts::of(m, id, w, index);
    let length = if s.vertical {
        super::vertical(m, w, s, &regions, run, &cuts).ok()?.iter().map(|b| b.top - b.bottom).sum()
    } else {
        let z = m.base_z(w) + s.height;
        let (bottom, top) =
            regions.iter().flat_map(|r| &r.outer).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.1), hi.max(p.1)));
        let (first, end_offset) = match s.face {
            SweepFace::Exterior => (s.end_offset, s.start_offset),
            SweepFace::Interior => (s.start_offset, s.end_offset),
        };
        let (first, last) = (first.max(0.0), run.length() - end_offset.max(0.0));
        let face_length = pieces(m, w, run, (z, (z + bottom, z + top)), &cuts)
            .into_iter()
            .map(|(a, b)| b.min(last) - a.max(first))
            .filter(|&span| span > TOL)
            .sum::<f64>();
        face_length * run.scale(x)
    };
    let volume = length * area;
    (length > 0.0 && length.is_finite() && volume.is_finite()).then_some(Measure { length, volume })
}

/// Area and outward coordinate of the centroid. Each ring contributes its signed area and first moment,
/// so holes subtract and separate islands add. Work relative to the profile to keep precision after moving it.
fn section(regions: &[Region]) -> Option<(f64, f64)> {
    let origin = *regions.first()?.outer.first()?;
    let (twice_area, moment) = regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).flat_map(|r| ring_edges(r)).fold(
        (0.0, 0.0),
        |(area, moment), (a, b)| {
            let (a, b) = (a - origin, b - origin);
            let cross = a.cross(b);
            (area + cross, moment + (a.0 + b.0) * cross)
        },
    );
    (twice_area > 0.0).then_some((twice_area / 2.0, origin.0 + moment / (3.0 * twice_area)))
}
