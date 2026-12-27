//! The brackets that carry a rail: an arm under it out to the posts it stands off or to the wall beside it, turned up into the
//! rail, with a round plate where it meets a wall. Each is part of the rail it carries.

use super::{Line, path};
use crate::geom::P2;
use crate::model::{Bracket, BracketTo, RailPart};
use crate::view3d::P3;

/// How far from the railing's ends the first and the last of a row of brackets stand, at most, mm.
const END: f64 = 300.0;
/// How thick the plate on the wall is, and how much wider than the arm, mm and times.
const PLATE: (f64, f64) = (6.0, 5.0);

/// A round bar of a bracket: its middle, and how wide it is.
pub(super) struct Bar {
    pub path: Vec<P3>,
    pub width: f64,
}

/// How far along a railing `len` long rail brackets `b` stand: at each of its `posts`, or `spacing` apart at most, as far from
/// both ends.
pub(super) fn places(b: &Bracket, posts: &[f64], len: f64) -> Vec<f64> {
    if b.spacing <= 0.0 {
        return posts.to_vec();
    }
    let end = END.min(b.spacing / 2.0).min(len / 4.0);
    let mut out = vec![end];
    out.extend(super::inside(end, len - end, b.spacing));
    out.push(len - end);
    out
}

/// The bracket `b` of rail `r`, `s` along the railing's `line`, the rail's middle `shift` to its left there and its centre lines
/// `pieces`; the wall to the left, or to the right of a railing `flip`ped. None where the rail isn't, or where it already stands
/// where the bracket would go.
pub(super) fn at(b: &Bracket, r: &RailPart, line: &Line, s: f64, shift: f64, pieces: &[Vec<P3>], flip: bool) -> Vec<Bar> {
    let Some((on, _, u)) = line.point(s) else { return Vec::new() };
    let c = line.aside(s, shift).unwrap_or(on + u.perp() * shift);
    let out = match b.to {
        BracketTo::Post => line.aside(s, 0.0).unwrap_or(on),
        BracketTo::Wall => c + u.perp() * if flip { -b.reach } else { b.reach },
    };
    let near = |path: &&Vec<P3>| {
        let off = |w: &[P3]| match w {
            [a, b, ..] => crate::geom::dist_to_segment(c, P2(a[0], a[1]), P2(b[0], b[1])),
            _ => f64::MAX,
        };
        path.windows(2).map(off).fold(f64::MAX, f64::min)
    };
    let Some(path) = pieces.iter().min_by(|x, y| near(x).total_cmp(&near(y))).filter(|p| near(p) < r.width.max(1.0)) else {
        return Vec::new();
    };
    let Some(under) = path::height_at(path, c, super::rail_depth(r) / 2.0) else { return Vec::new() };
    if out.dist(c) < b.width {
        return Vec::new();
    }
    let low = under - b.drop;
    // Into the rail by the arm's own width, so none shows light under a sloped or a round one.
    let arm = [[out.0, out.1, low], [c.0, c.1, low], [c.0, c.1, under + b.width]];
    let mut bars = vec![Bar { path: path::rounded(&arm, (b.drop / 2.0).max(b.width)), width: b.width }];
    if b.to == BracketTo::Wall {
        let on = out + (c - out).unit() * PLATE.0;
        bars.push(Bar { path: vec![[out.0, out.1, low], [on.0, on.1, low]], width: b.width * PLATE.1 });
    }
    bars
}
