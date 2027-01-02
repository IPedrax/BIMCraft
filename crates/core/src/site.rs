//! Property boundary geometry. Coordinates are the project's millimetres, x east and y north, which a georeference may turn
//! from the map's ([`bearing`]).
use crate::geom::P2;

pub mod analysis;
pub mod colours;
pub mod contours;
pub mod creeper;
pub mod curb;
pub mod cutfill;
pub mod drape;
pub mod excavate;
pub mod flat;
pub mod flow;
pub mod grade;
pub mod graded;
pub mod ground;
pub mod hardscape;
pub mod hedge;
pub mod heights;
pub mod import;
pub mod landxml;
pub mod limits;
pub mod numbering;
pub mod path;
pub mod pieces;
pub mod planting;
pub mod points;
pub mod retaining;
pub mod runoff;
pub mod scanned;
pub mod scatter;
pub mod season;
pub mod simplify;
pub mod sloped;
pub mod split;
pub mod stormwater;
pub mod subdivide;
pub mod surface;
pub mod topo;
pub mod toposurface;

/// Survey bearing (north/south toward east/west), and azimuth clockwise from north, of the line from `a` to `b`.
/// A survey measures from north on the map, not the project's +y: `rotation` is the georeference's
/// ([`crate::model::Georeference::rotation`], degrees counterclockwise from the map's east to the project's x axis), and the
/// project's directions turn by it as its map conversion turns them; 0 for a project with none, whose +y is north.
/// Both are rounded to the nearest second; integer arithmetic carries seconds into minutes/degrees.
pub fn bearing(a: P2, b: P2, rotation: f64) -> (String, f64) {
    let (sin, cos) = rotation.to_radians().sin_cos();
    let d = b - a;
    let d = P2(d.0 * cos - d.1 * sin, d.0 * sin + d.1 * cos);
    let azimuth = d.0.atan2(d.1).to_degrees().rem_euclid(360.0);
    let seconds = (azimuth * 3600.0).round() as i64 % (360 * 3600);
    let (ns, angle, ew) = match seconds {
        s if s <= 90 * 3600 => ("N", s, "E"),
        s if s <= 180 * 3600 => ("S", 180 * 3600 - s, "E"),
        s if s <= 270 * 3600 => ("S", s - 180 * 3600, "W"),
        s => ("N", 360 * 3600 - s, "W"),
    };
    (format!("{ns} {}°{:02}'{:02}\" {ew}", angle / 3600, angle / 60 % 60, angle % 60), seconds as f64 / 3600.0)
}

/// Reuse the bounded sketch solver: reject crossings, touching nonadjacent edges, spikes and zero-length edges.
/// Unlike legacy slab outlines, property lines have no historical malformed geometry to preserve.
pub(crate) fn check(who: &str, points: &[P2]) -> Result<(), String> {
    crate::sketch::solve_one(&crate::sketch::lines_of(points, &[]))
        .map(|_| ())
        .map_err(|problems| format!("{who}: its boundary isn't simple: {}", crate::sketch::say(&problems, &|i| format!("edge {i}"))))
}
