//! How a handrail runs on past the ends of its stair ([`RunOn`]): level at the top, at the stair's slope at the foot, and turned
//! back into the wall, the guard or the floor, so none ends in the air.

use super::path;
use crate::geom::P2;
use crate::model::{BracketTo, RailEnd, RailPart, RunOn};
use crate::view3d::P3;

/// One end of a railing.
pub(super) struct End {
    /// Whether it is the railing's start.
    pub start: bool,
    /// The railing's own line there, with no part's offset.
    pub on: P2,
    /// Whether it is the foot of a stair, and how deep a tread is there.
    pub tread: Option<f64>,
    /// How far the railing's line already runs past the first riser there (to a newel on the floor).
    pub past: f64,
    /// Further by hand and by the type.
    pub more: f64,
}

/// `line` of rail `r` run on past `end` as `run` says, and turned to the wall or the guard; the wall to the left of the railing,
/// or to the right of one `flip`ped.
pub(super) fn run_on(line: &mut Vec<(P2, f64)>, r: &RailPart, run: &RunOn, end: &End, flip: bool) {
    if end.start {
        line.reverse();
    }
    let last = line.last().copied();
    let before = last.and_then(|(p, _)| line.iter().rev().find(|(q, _)| q.dist(p) > 1.0).copied());
    if let (Some((p, z)), Some((q, zq))) = (last, before) {
        let u = (p - q).unit();
        let (by, slope) = match end.tread {
            Some(going) => ((run.bottom * going - end.past).max(0.0), (z - zq) / p.dist(q)),
            None => (run.top, 0.0),
        };
        let mut at = (p, z);
        for (by, slope) in [(by, slope), (end.more, 0.0)] {
            if by > 1.0 {
                at = (at.0 + u * by, at.1 + slope * by);
                line.push(at);
            }
        }
        // To the left of the railing as it runs, whichever way its end looks.
        let left = if end.start { u.perp() * -1.0 } else { u.perp() };
        match run.ends {
            RailEnd::Wall => {
                let reach = r.bracket.as_ref().filter(|b| b.to == BracketTo::Wall).map_or(0.0, |b| b.reach);
                if reach > 1.0 {
                    line.push((at.0 + left * if flip { -reach } else { reach }, at.1));
                }
            }
            RailEnd::Guard => {
                // Across to the railing's own line, and back along it into the guard's last post.
                let over = at.0 + left * (end.on - p).dot(left);
                if over.dist(at.0) > 1.0 {
                    line.push((over, at.1));
                    if over.dist(end.on) > 1.0 {
                        line.push((end.on, at.1));
                    }
                }
            }
            RailEnd::Open | RailEnd::Floor => {}
        }
    }
    if end.start {
        line.reverse();
    }
}

/// Rail `r`'s centre line `path` turned down at its start or its end to the floor `z` high.
pub(super) fn to_floor(path: &mut Vec<P3>, r: &RailPart, start: bool, z: f64) {
    if start {
        path.reverse();
    }
    let n = path.len();
    if let Some(&end) = path.last()
        && n >= 2
        && end[2] - z > r.width
        && let Some(before) = path.get(n - 2).copied()
    {
        let turned = path::rounded(&[before, end, [end[0], end[1], z]], r.corner.max(1.5 * r.width));
        path.truncate(n - 2);
        path.extend(turned);
    }
    if start {
        path.reverse();
    }
}
