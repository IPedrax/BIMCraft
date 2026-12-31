//! The roofs of OpenStreetMap's Simple 3D Buildings that are no hip or gable: a flat roof's top folded by points and split lines
//! ([`crate::model::Shape`]), worked out from the footprint. Pure: a footprint is a counter-clockwise ring of points in mm.
//!
//! Skillion, gambrel, round and saltbox roofs are a profile run along the ridge, so they cover any footprint. A mansard is the hipped
//! roof of its footprint with its slopes broken part way up. A dome and an onion are the footprint drawn in toward its middle, ring by ring.

use std::f64::consts::{FRAC_PI_2, TAU};

use super::rectangle;
use crate::geom::{self, P2};
use crate::model::{MAX_SHAPE_POINTS, MAX_SLOPE, MAX_SPLIT_LINES, Shape, ShapePoint, SplitLine};

/// The slope, degrees, of a skillion that is told neither its angle nor its height: a lean-to's, not a gable's.
const SKILLION_SLOPE: f64 = 10.0;
/// The flat pieces a round roof is made of, eave to eave, and the rings of a dome.
const ROUND_PIECES: usize = 12;
const DOME_RINGS: usize = 6;
/// Points nearer than this are one, mm: a shape's have to be a millimetre apart.
const SAME: f64 = 2.0;
/// Where a slope breaks and a ridge lies, as shares of the way from the eave to the middle and of the roof's height.
const GAMBREL: [(f64, f64); 5] = [(-1.0, 0.0), (-0.65, 0.6), (0.0, 1.0), (0.65, 0.6), (1.0, 0.0)];
const SALTBOX: [(f64, f64); 3] = [(-1.0, 0.0), (-0.4, 1.0), (1.0, 0.0)];
const MANSARD: [(f64, f64); 3] = [(0.0, 0.0), (0.3, 0.7), (1.0, 1.0)];
/// An onion from its foot in to its tip: how far from the middle, and how high.
const ONION: [(f64, f64); 7] = [(1.0, 0.0), (0.95, 0.25), (0.8, 0.45), (0.5, 0.62), (0.25, 0.75), (0.1, 0.88), (0.0, 1.0)];

/// A slope of the hipped roof over the footprint at 45 degrees, which a mansard is made of: its outline, and at each corner how far
/// in from the eaves (and so how high) it is.
pub type Slope = Vec<(P2, f64)>;

/// What the roof is asked to be.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask<'a> {
    /// `roof:orientation`.
    pub orientation: &'a str,
    /// The way down `roof:direction` gives, in the plan.
    pub down: Option<P2>,
    pub height: Option<f64>,
    /// Its slope in degrees, which goes before its height.
    pub angle: Option<f64>,
}

/// A folded roof: its shape, and what was not as asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Fold {
    pub shape: Shape,
    pub notes: Vec<String>,
}

/// Whether `roof:shape` `tag` (lower case, trimmed) is made by [`fold`].
pub fn folds(tag: &str) -> bool {
    matches!(tag, "skillion" | "gambrel" | "round" | "saltbox" | "mansard" | "dome" | "onion")
}

/// The roof `tag` over `ring`; `slopes` are its hipped roof's, for a mansard. Why not, when this footprint takes none.
pub fn fold(ring: &[P2], tag: &str, ask: Ask, slopes: &[Slope]) -> Result<Fold, String> {
    let rect = rectangle(ring).ok_or("its footprint has no area")?;
    let mut notes = Vec::new();
    // Across the ridge: the way the roof falls.
    let square_on = if ask.orientation == "across" { rect.along } else { rect.along.perp() };
    let across = match ask.down {
        Some(d) => d,
        None => {
            if tag == "skillion" {
                notes.push("no roof:direction says which way it falls: it falls across the building".to_string());
            }
            square_on
        }
    };
    let (lo, hi) = ring.iter().map(|p| p.dot(across)).fold((f64::MAX, f64::MIN), |(lo, hi), t| (lo.min(t), hi.max(t)));
    let half = match tag {
        "skillion" => hi - lo,
        "mansard" => slopes.iter().flatten().map(|(_, d)| *d).fold(0.0, f64::max),
        "dome" | "onion" => rect.short / 2.0,
        _ => (hi - lo) / 2.0,
    };
    if !(half.is_finite() && half > SAME) {
        return Err("its footprint is too narrow".into());
    }
    let most = half * MAX_SLOPE.to_radians().tan();
    let mut height = match (ask.angle, ask.height) {
        (Some(a), _) => a.to_radians().tan() * half,
        (None, Some(h)) => h,
        (None, None) => (if tag == "skillion" { SKILLION_SLOPE } else { super::DEFAULT_SLOPE }).to_radians().tan() * half,
    };
    if !(height > 0.0 && height <= most) {
        notes.push(format!("a roof that high would be steeper than {MAX_SLOPE}°: cut to it"));
        height = most;
    }
    let mut made = Made { ring, points: Vec::new(), lines: Vec::new() };
    let mid = (lo + hi) / 2.0;
    let along_ridge = |made: &mut Made, profile: &[(f64, f64)]| {
        let face: Slope = ring.iter().map(|p| (*p, (p.dot(across) - mid) / half)).collect();
        made.slope(&face, profile, height);
    };
    match tag {
        "skillion" => {
            let face: Slope = ring.iter().map(|p| (*p, (hi - p.dot(across)) / half)).collect();
            made.slope(&face, &[(0.0, 0.0), (1.0, 1.0)], height);
        }
        "gambrel" => along_ridge(&mut made, &GAMBREL),
        "saltbox" => along_ridge(&mut made, &SALTBOX),
        "round" => {
            let mut profile = arc(half, height, ROUND_PIECES / 2);
            let far: Vec<(f64, f64)> = profile.iter().rev().skip(1).map(|&(x, z)| (-x, z)).collect();
            profile.extend(far);
            profile.reverse();
            along_ridge(&mut made, &profile);
        }
        "mansard" => {
            for s in slopes {
                let face: Slope = s.iter().map(|(p, d)| (*p, d / half)).collect();
                made.slope(&face, &MANSARD, height);
                made.outline(&face, &MANSARD, height);
            }
        }
        "dome" | "onion" => {
            // As many rings as a shape's points and lines leave room for.
            let rings = (MAX_SPLIT_LINES.min(MAX_SHAPE_POINTS) / (2 * ring.len().max(1))).saturating_sub(1);
            let profile = if tag == "onion" {
                notes.push("an onion's bulge past its walls is not made: it goes straight up".to_string());
                if rings < ONION.len() - 1 { arc(half, height, rings) } else { ONION.to_vec() }
            } else {
                arc(half, height, rings.min(DOME_RINGS))
            };
            if profile.len() < 3 {
                return Err(format!("its footprint has {} corners, too many for a {tag}", ring.len()));
            }
            made.rings(&profile, height).ok_or_else(|| format!("a {tag} needs a footprint whose middle sees all its corners"))?;
        }
        other => return Err(format!("roof:shape `{other}` is not folded")),
    }
    let shape = made.finish();
    if shape.points.len() > MAX_SHAPE_POINTS || shape.lines.len() > MAX_SPLIT_LINES {
        return Err(format!("its footprint has too many corners for a {tag} roof"));
    }
    Ok(Fold { shape, notes })
}

/// A quarter of a round roof from its foot (1, 0) in to its top (0, 1), in `pieces`: an arc of a circle, or where it is taller than it
/// is wide, of an ellipse.
fn arc(half: f64, height: f64, pieces: usize) -> Vec<(f64, f64)> {
    let radius = (half * half + height * height) / (2.0 * height);
    let turn = if height < half { (half / radius).clamp(0.0, 1.0).asin() } else { FRAC_PI_2 };
    (0..=pieces)
        .rev()
        .map(|k| {
            let a = turn * k as f64 / pieces.max(1) as f64;
            if k == pieces { (1.0, 0.0) } else { (a.sin() / turn.sin(), 1.0 - (1.0 - a.cos()) / (1.0 - turn.cos())) }
        })
        .collect()
}

/// `profile` (by its first number, rising) at `t`.
fn at(profile: &[(f64, f64)], t: f64) -> f64 {
    let (Some(first), Some(last)) = (profile.first(), profile.last()) else { return 0.0 };
    if t <= first.0 {
        return first.1;
    }
    profile
        .windows(2)
        .find_map(|w| if let [a, b] = *w { (t <= b.0).then_some(a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0)) } else { None })
        .unwrap_or(last.1)
}

/// The points and split lines made so far.
struct Made<'a> {
    ring: &'a [P2],
    points: Vec<(P2, f64)>,
    lines: Vec<(P2, P2)>,
}

impl Made<'_> {
    /// A point `z` up at `p`, or the corner or the point already there: where it stands.
    fn point(&mut self, p: P2, z: f64) -> P2 {
        let p = self.ring.iter().copied().find(|c| c.dist(p) <= SAME).unwrap_or(p);
        if let Some((there, _)) = self.points.iter().find(|(q, _)| q.dist(p) <= SAME) {
            return *there;
        }
        self.points.push((p, z));
        p
    }

    fn line(&mut self, a: P2, b: P2) {
        let on_edge = |a: P2, b: P2| {
            geom::ring_edges(self.ring).any(|(c, d)| geom::dist_to_segment(a, c, d) <= SAME && geom::dist_to_segment(b, c, d) <= SAME)
        };
        if a.dist(b) > SAME && !self.lines.iter().any(|&(c, d)| (a, b) == (c, d) || (a, b) == (d, c)) && !on_edge(a, b) {
            self.lines.push((a, b));
        }
    }

    /// The heights over `face`, whose corners say where along `profile` they are, and the creases where it breaks.
    fn slope(&mut self, face: &Slope, profile: &[(f64, f64)], height: f64) {
        for &(p, t) in face {
            self.point(p, at(profile, t) * height);
        }
        let n = face.len();
        for &(t, z) in profile.iter().skip(1).take(profile.len().saturating_sub(2)) {
            let mut crossings: Vec<P2> = Vec::new();
            for i in 0..n {
                let ((a, ta), (b, tb)) = (face[i], face[(i + 1) % n]);
                if (ta >= t) != (tb >= t) {
                    crossings.push(a + (b - a) * ((t - ta) / (tb - ta)));
                }
            }
            // Along the crease, in at one and out at the next.
            let (Some(&first), Some(&last)) =
                (crossings.first(), crossings.iter().max_by(|a, b| a.dist(crossings[0]).total_cmp(&b.dist(crossings[0]))))
            else {
                continue;
            };
            let way = last - first;
            crossings.sort_by(|a, b| a.dot(way).total_cmp(&b.dot(way)));
            for &[a, b] in crossings.as_chunks::<2>().0 {
                let (a, b) = (self.point(a, z * height), self.point(b, z * height));
                self.line(a, b);
            }
        }
    }

    /// The edges of `face` as creases, broken where `profile` breaks.
    fn outline(&mut self, face: &Slope, profile: &[(f64, f64)], height: f64) {
        let n = face.len();
        for i in 0..n {
            let ((a, ta), (b, tb)) = (face[i], face[(i + 1) % n]);
            let mut on: Vec<f64> = profile.iter().map(|(t, _)| (t - ta) / (tb - ta)).filter(|s| *s > 0.0 && *s < 1.0).collect();
            on.push(1.0);
            on.sort_by(f64::total_cmp);
            let mut from = self.point(a, at(profile, ta) * height);
            for s in on {
                let to = self.point(a + (b - a) * s, at(profile, ta + (tb - ta) * s) * height);
                self.line(from, to);
                from = to;
            }
        }
    }

    /// The footprint drawn in toward its middle at each step of `profile` (from its foot, 1, to its tip, 0). None when some corner
    /// does not see the middle.
    fn rings(&mut self, profile: &[(f64, f64)], height: f64) -> Option<()> {
        let ring = self.ring;
        let middle = geom::centroid(ring);
        if geom::ring_edges(ring).any(|(a, b)| (a - middle).cross(b - middle) <= 0.0) {
            return None;
        }
        let mut outer: Vec<P2> = ring.to_vec();
        for &(share, z) in profile.iter().skip(1) {
            let inner: Vec<P2> = ring.iter().map(|p| self.point(middle + (*p - middle) * share, z * height)).collect();
            for (i, (&o, &p)) in outer.iter().zip(&inner).enumerate() {
                self.line(o, p);
                self.line(p, inner[(i + 1) % inner.len()]);
            }
            outer = inner;
        }
        Some(())
    }

    /// A corner at the eaves needs no point: a shape's corners are there without one.
    fn finish(self) -> Shape {
        let ring = self.ring;
        let points = self.points.into_iter().filter(|(p, z)| *z > 0.01 || !ring.contains(p));
        Shape {
            points: points.map(|(at, z)| ShapePoint { at, z, ..Default::default() }).collect(),
            lines: self.lines.into_iter().map(|(a, b)| SplitLine { a, b, ..Default::default() }).collect(),
        }
    }
}

/// The bearing `roof:direction` gives, degrees clockwise from north, and how far off a wall's square it may be and still mean it:
/// a point of the compass says less than a number does.
pub fn bearing(text: &str) -> Option<(f64, f64)> {
    const POINTS: [&str; 16] = ["n", "nne", "ne", "ene", "e", "ese", "se", "sse", "s", "ssw", "sw", "wsw", "w", "wnw", "nw", "nnw"];
    let text = text.trim().trim_end_matches('°').to_lowercase();
    if let Some(k) = POINTS.iter().position(|p| *p == text) {
        return Some((k as f64 * 22.5, 22.5));
    }
    text.parse::<f64>().ok().filter(|b| b.is_finite() && b.abs() <= 360.0).map(|b| (b.rem_euclid(360.0), 10.0))
}

/// `down` square to a side of the smallest rectangle round `ring` when it is within `slack` degrees of it, so that a bearing rounded
/// by whoever mapped it doesn't leave the eaves askew.
pub fn squared(ring: &[P2], down: P2, slack: f64) -> P2 {
    let Some(rect) = rectangle(ring) else { return down };
    let v = rect.along.perp();
    let sides = [rect.along, v, rect.along * -1.0, v * -1.0];
    let least = (slack.min(360.0) / 360.0 * TAU).cos();
    sides.into_iter().filter(|s| s.dot(down) >= least).max_by(|a, b| a.dot(down).total_cmp(&b.dot(down))).unwrap_or(down)
}

/// The colour a `*:colour` tag says, and the name of the material made of it: a name of CSS's, or `#rgb` or `#rrggbb`. Of several
/// (`white;red`), the first.
pub fn colour(text: &str) -> Option<([u8; 3], String)> {
    let first = text.split(';').next().unwrap_or_default();
    let plain: String = first.chars().filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-')).flat_map(char::to_lowercase).collect();
    if let Some((name, rgb)) = crate::standard_colors::CSS.iter().find(|(name, _)| *name == plain) {
        return Some((*rgb, format!("CSS {name}")));
    }
    let digits: Vec<u8> = plain.strip_prefix('#')?.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    let rgb = match digits[..] {
        [r, g, b] => [r * 17, g * 17, b * 17],
        [a, b, c, d, e, f] => [a * 16 + b, c * 16 + d, e * 16 + f],
        _ => return None,
    };
    Some((rgb, format!("OSM #{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direction_is_a_point_of_the_compass_or_degrees() {
        assert_eq!(bearing("SW"), Some((225.0, 22.5)));
        assert_eq!(bearing(" 94° "), Some((94.0, 10.0)));
        assert_eq!(bearing("-90"), Some((270.0, 10.0)));
        for bad in ["", "up", "1e999", "NaN", "720"] {
            assert_eq!(bearing(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_colour_is_a_css_name_or_hex() {
        assert_eq!(colour("light_grey"), Some(([211, 211, 211], "CSS lightgrey".into())));
        assert_eq!(colour("#FFF;red"), Some(([255, 255, 255], "OSM #ffffff".into())));
        assert_eq!(colour("#a0522d"), Some(([160, 82, 45], "OSM #a0522d".into())));
        for bad in ["", "#", "#12", "#12é", "#ggg", "brickish", "123456"] {
            assert_eq!(colour(bad), None, "{bad}");
        }
    }

    #[test]
    fn no_footprint_or_number_breaks_a_fold() {
        let rings: Vec<Vec<P2>> = vec![
            vec![],
            vec![P2(0.0, 0.0), P2(1.0, 0.0), P2(0.0, 1.0)],
            vec![P2(0.0, 0.0), P2(9000.0, 0.0), P2(9000.0, 1.0), P2(0.0, 1.0)],
            (0..2000).map(|i| f64::from(i) / 2000.0 * TAU).map(|a| P2(a.cos() * 9e3, a.sin() * 9e3)).collect(),
        ];
        for ring in &rings {
            for tag in ["skillion", "gambrel", "round", "saltbox", "mansard", "dome", "onion", "x"] {
                for height in [None, Some(0.0), Some(f64::NAN), Some(1e300)] {
                    if let Ok(f) = fold(ring, tag, Ask { height, ..Default::default() }, &[]) {
                        assert!(f.shape.points.iter().all(|p| p.z.is_finite() && p.at.0.is_finite() && p.at.1.is_finite()));
                        assert!(f.shape.points.len() <= MAX_SHAPE_POINTS && f.shape.lines.len() <= MAX_SPLIT_LINES);
                    }
                }
            }
        }
    }
}
