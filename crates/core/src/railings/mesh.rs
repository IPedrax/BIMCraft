//! Panels of welded wires ([`WireMesh`]): the wires in each stretch of a railing's panel.

use super::Prism;
use crate::geom::P2;
use crate::model::WireMesh;
use crate::walls::Plane;

/// The thickest wire, and the nearest and farthest apart they are, mm.
const MAX_WIRE: f64 = 50.0;
const NEAREST: f64 = 10.0;
const FARTHEST: f64 = 1000.0;
/// The most wires a railing's panels have.
const MAX_WIRES: f64 = 20_000.0;

/// Whether `mesh` can be made.
pub(super) fn check(what: &str, mesh: &WireMesh) -> Result<(), String> {
    if !(0.5..=MAX_WIRE).contains(&mesh.wire) {
        return Err(format!("{what}: a mesh's wires are 0.5 to {MAX_WIRE} mm thick, not {}", mesh.wire));
    }
    for v in [mesh.across, mesh.up] {
        if !(NEAREST..=FARTHEST).contains(&v) || v <= mesh.wire {
            return Err(format!("{what}: a mesh's wires stand {NEAREST} to {FARTHEST} mm apart, and farther than they are thick, not {v}"));
        }
    }
    Ok(())
}

/// Whether a railing `length` long and `height` high has too many of them.
pub(super) fn check_count(who: &str, mesh: &WireMesh, length: f64, height: f64) -> Result<(), String> {
    let n = length / mesh.across + height / mesh.up;
    if n > MAX_WIRES { Err(format!("{who}: its panels have {n:.0} wires, more than {MAX_WIRES}; space them wider")) } else { Ok(()) }
}

/// The wires of `mesh` in the stretch of a panel from `p` to `q`, `along` from where the panel starts, whose sheet is `sheet`: some
/// plumb, and some along its bottom, as many as fit under its top; one at each edge of it all but the last ones, which the
/// frame holds.
pub(super) fn wires(mesh: &WireMesh, [p, q]: [P2; 2], along: f64, (_, bottom, top): &Prism) -> Vec<Prism> {
    let len = p.dist(q);
    if len < 1e-6 {
        return Vec::new();
    }
    let u = (q - p) * (1.0 / len);
    let half = mesh.wire / 2.0;
    let n = u.perp() * half;
    let strip = |s: f64, t: f64| vec![p + u * s - n, p + u * t - n, p + u * t + n, p + u * s + n];
    let mut out = Vec::new();
    // Plumb ones, spaced from the panel's start whatever stretches it is in.
    let first = (along / mesh.across).ceil().max(0.0);
    let count = ((len + along) / mesh.across - first).floor();
    for k in 0..=count.clamp(-1.0, MAX_WIRES) as i64 {
        let s = (first + k as f64) * mesh.across - along;
        let (a, b) = ((s - half).max(0.0), (s + half).min(len));
        if b - a > 1e-3 {
            out.push((strip(a, b), *bottom, *top));
        }
    }
    let high = [p, q].iter().map(|c| top.at(*c) - bottom.at(*c)).fold(0.0, f64::max);
    for k in 0..=(high / mesh.up).floor().clamp(0.0, MAX_WIRES) as usize {
        let lift = k as f64 * mesh.up;
        let under = Plane { z: bottom.z + lift, ..*bottom };
        let over = Plane { z: under.z + mesh.wire, ..*bottom };
        // Where the top comes down to it, it ends.
        let room = |c: P2| top.at(c) - over.at(c);
        let (a, b) = (room(p), room(q));
        let (s, t) = match (a >= 0.0, b >= 0.0) {
            (true, true) => (0.0, len),
            (true, false) => (0.0, len * a / (a - b)),
            (false, true) => (len * a / (a - b), len),
            (false, false) => continue,
        };
        if t - s > 1e-3 {
            out.push((strip(s, t), under, over));
        }
    }
    out
}
