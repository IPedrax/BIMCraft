//! A part's solid: closed pieces side by side, as its host's own solid is, and what they measure.

use crate::csg::{self, Meter};
use crate::geom::P2;
use crate::view3d::{P3, cross, dot, mesh_volume, sub};
use crate::walls::{self, Plane};

type Tri = [P3; 3];

/// The cosine of how far a triangle of a flat main face may turn from the way the face looks: a fortieth of a degree.
pub(super) const FLAT: f64 = 1.0 - 1e-7;
/// The same of a curved one, whose flat pieces each turn a few degrees.
pub(super) const ROUND: f64 = 0.995;

/// A closed piece of a part: its triangles, each counter-clockwise seen from outside, and which are of the part's main face,
/// whose area is the part's (1, else 0). They are marked before anything is cut out, so the back of a niche is never taken for
/// the face the niche took.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub tris: Vec<Tri>,
    face: Vec<u32>,
}

impl Piece {
    /// `tris`, its main face those of them that `front` says are of it.
    pub fn new(tris: Vec<Tri>, front: impl Fn(&Tri) -> bool) -> Piece {
        let face = tris.iter().map(|t| u32::from(front(t))).collect();
        Piece { tris, face }
    }

    /// `tris`, with no main face.
    pub fn faceless(tris: Vec<Tri>) -> Piece {
        Piece { face: vec![0; tris.len()], tris }
    }

    /// The piece over `ring` in plan, from plane `bottom` up to `top`.
    pub fn prism(ring: &[P2], bottom: &Plane, top: &Plane, front: impl Fn(&Tri) -> bool) -> Piece {
        Piece::new(walls::slant::closed(bottom.lift(ring), top.lift(ring)), front)
    }

    /// The area of its main face, mm².
    pub fn area(&self) -> f64 {
        let area = |t: &Tri| {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            dot(n, n).sqrt() / 2.0
        };
        self.tris.iter().zip(&self.face).filter(|(_, f)| **f == 1).map(|(t, _)| area(t)).sum()
    }

    /// How much it holds, mm³.
    pub fn volume(&self) -> f64 {
        mesh_volume(&self.tris)
    }
}

/// Whether `t` looks the way `way` says at its middle in plan, to within the cosine `near`.
pub(super) fn looks(t: &Tri, way: impl Fn(P2) -> P3, near: f64) -> bool {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let mid = P2((t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0);
    dot(n, way(mid)) >= near * dot(n, n).sqrt()
}

/// `ring` without the edges that go out along a line and back over it: what clipping leaves where an outline turns along the
/// clip's own line, as a wall's does where its core runs through a corner. They hold nothing, but a solid raised over them has
/// two faces back to back there, which measure as faces and can't be cut.
pub(super) fn without_spikes(mut ring: Vec<P2>) -> Vec<P2> {
    const TINY: f64 = 1e-6;
    let spike = |r: &[P2]| {
        let n = r.len();
        (0..n).find(|&i| {
            let (u, v) = (r[i] - r[(i + n - 1) % n], r[(i + 1) % n] - r[i]);
            let long = u.length().max(v.length());
            u.length().min(v.length()) <= TINY || (u.dot(v) < 0.0 && u.cross(v).abs() <= TINY * long)
        })
    };
    while let Some(i) = spike(&ring) {
        ring.remove(i);
    }
    ring
}

/// `pieces` less what `voids` take of them. An error where they can't be cut (too many faces).
pub(super) fn less(pieces: Vec<Piece>, voids: &[Vec<Tri>]) -> Result<Vec<Piece>, String> {
    let mut meter = Meter::default();
    let mut out = Vec::with_capacity(pieces.len());
    for mut p in pieces {
        for void in voids {
            (p.tris, p.face) = csg::subtract_tagged(&p.tris, &p.face, void, &[], &mut meter)?;
        }
        out.push(p);
    }
    Ok(out)
}

/// What of `tris` lies in `slab`: both closed.
pub(super) fn within(tris: &[Tri], slab: &[Tri], meter: &mut Meter) -> Result<Vec<Tri>, String> {
    let rest = csg::subtract(tris, slab, meter)?;
    if rest.is_empty() { Ok(tris.to_vec()) } else { csg::subtract(tris, &rest, meter) }
}

/// The unit vector square to `plane`, up.
pub(super) fn normal(plane: &Plane) -> P3 {
    let len = plane.g.dot(plane.g).sqrt().hypot(1.0);
    [-plane.g.0 / len, -plane.g.1 / len, 1.0 / len]
}
