//! Where a building is mapped, kept on its mass under [`PLACE`]: three corners of its outline by their numbers, each with its
//! longitude and latitude. The mass may be moved, turned, mirrored or scaled after the import, and what is fetched for it later
//! (`osm_floor_plans`) is asked for where it is mapped and put where it stands.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::geo::Projector;
use crate::geom::{self, P2, Similarity};

/// The parameter: `0 13.0712340 52.1234560; 2 ...`, a corner's number, its longitude and its latitude, degrees.
pub(crate) const PLACE: &str = "OSM Place";
/// How far a corner may be from where the others say it is and the outline still be the one mapped, mm.
const SLACK: f64 = 10.0;

/// What to keep of outline `ring`, which stands where it is mapped: its first corner, the one farthest from it and the one
/// farthest from the line between the two.
pub(crate) fn text(map: &Projector, ring: &[P2]) -> Option<String> {
    let first = *ring.first()?;
    let most = |by: &dyn Fn(P2) -> f64| (0..ring.len()).max_by(|i, j| by(ring[*i]).total_cmp(&by(ring[*j])));
    let far = most(&|p| p.dist(first))?;
    let along = *ring.get(far)? - first;
    let aside = most(&|p| (p - first).cross(along).abs())?;
    let corner = |i: usize| {
        let (lon, lat) = map.lonlat(*ring.get(i)?).ok()?;
        // A tenth of a millimetre.
        Some(format!("{i} {lon:.9} {lat:.9}"))
    };
    Some([corner(0)?, corner(far)?, corner(aside)?].join("; "))
}

/// The corners `params` holds: each one's number and its longitude and latitude. None where they hold none, or not as written here.
fn corners(params: &BTreeMap<String, Value>) -> Option<[(usize, f64, f64); 3]> {
    let mut parts = params.get(PLACE)?.as_str()?.split(';').map(|part| {
        let mut words = part.split_whitespace();
        let (i, lon, lat): (usize, f64, f64) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?, words.next()?.parse().ok()?);
        let on_earth = |x: f64, most: f64| x.is_finite() && x.abs() <= most;
        (words.next().is_none() && on_earth(lon, 180.0) && on_earth(lat, 90.0)).then_some((i, lon, lat))
    });
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}

/// The corners' numbers in `params` changed by `to`, for an outline whose corners are listed otherwise now. What isn't one of its
/// corners is left.
pub(crate) fn renumber(params: &mut BTreeMap<String, Value>, to: impl Fn(usize) -> Option<usize>) {
    let Some(all) = corners(params) else { return };
    let new: Option<Vec<String>> = all.iter().map(|(i, lon, lat)| Some(format!("{} {lon:.9} {lat:.9}", to(*i)?))).collect();
    if let Some(new) = new {
        params.insert(PLACE.into(), json!(new.join("; ")));
    }
}

/// Where an outline is mapped, and where it stands.
pub(crate) struct Stands {
    /// Each corner kept, where it is mapped in the project.
    pub mapped: Vec<P2>,
    /// What took the outline there from where it is mapped; none where its shape was changed since.
    pub to: Option<Similarity>,
}

/// Where outline `ring`, whose mass holds `params`, stands. None where the mass doesn't say where it is mapped, as one imported
/// before it was kept.
pub(crate) fn stands(map: &Projector, params: &BTreeMap<String, Value>, ring: &[P2]) -> Option<Stands> {
    let all = corners(params)?;
    let mapped: Vec<P2> = all.iter().map(|(_, lon, lat)| map.point(*lon, *lat).ok()).collect::<Option<_>>()?;
    let now: Option<Vec<P2>> = all.iter().map(|(i, ..)| ring.get(*i).copied()).collect();
    let to = now.and_then(|now| {
        let pairs: Vec<(P2, P2)> = mapped.iter().copied().zip(now.iter().copied()).collect();
        Similarity::of(&pairs, (geom::area(&mapped) < 0.0) != (geom::area(&now) < 0.0), SLACK)
    });
    Some(Stands { mapped, to })
}
