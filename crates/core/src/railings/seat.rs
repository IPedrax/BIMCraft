//! What a railing's newels stand on: the one at a stair's foot on the floor in front of its first riser or on its first tread
//! ([`NewelSeat`]), and those at its landings, run down below them (`Railing.landing_drop`).

use super::{Stretch, section, uprights};
use crate::geom::P2;
use crate::model::{Element, Model, NewelSeat, PostKind, Railing, RailingType};

/// The floor the newel at the foot of railing `rl`'s stair stands on, and how deep half of that newel is; none where it stands
/// on the first tread, the railing goes along no stair's side, or its type `t` has no post at its start.
pub(super) fn floor(m: &Model, rl: &Railing, t: &RailingType) -> Option<(f64, f64)> {
    if rl.newel_seat != NewelSeat::Floor || rl.side.is_none() || !rl.path.is_empty() {
        return None;
    }
    let host = rl.host.and_then(|h| m.elements.get(h)).filter(|e| matches!(e, Element::Stair(_)))?;
    let posts = super::stack(t).1;
    let half = posts
        .iter()
        .filter(|p| p.kind == PostKind::Post && !p.skip_ends)
        .map(|p| {
            let shaped = p.start_family.as_ref().or(p.family.as_ref()).and_then(|f| uprights::size(m, f)).map(|(_, along)| along);
            shaped.unwrap_or_else(|| section(p.shape, p.width, p.depth)) / 2.0
        })
        .fold(0.0, f64::max);
    let foot = crate::stairs::layout(m, host)?.walk.first()?.1;
    (half > 0.0).then_some((foot + rl.base_offset, half))
}

/// `line` of railing `rl` begun at the middle of the newel on the floor, its back to the first riser: on from its start as it
/// goes there. As it is where no newel stands so, or where it starts on the level (at a landing).
pub(crate) fn from_floor(m: &Model, rl: &Railing, t: &RailingType, mut line: Vec<(P2, f64)>) -> Vec<(P2, f64)> {
    let Some((_, half)) = floor(m, rl, t) else { return line };
    let Some(((a, za), (b, zb))) = line.windows(2).find(|w| w[0].0.dist(w[1].0) > 1e-6).map(|w| (w[0], w[1])) else { return line };
    let (len, rise) = (a.dist(b), zb - za);
    if rise / len > 1e-3 {
        line.insert(0, (a - (b - a) * (half / len), za - rise * (half / len)));
    }
    line
}

/// How low the post at `s` goes, `half` deep along the railing, where it stands at a landing run down `drop` below: the landing's
/// top less that.
pub(super) fn dropped(stretches: &[Stretch], s: f64, half: f64, drop: f64) -> Option<f64> {
    let at = |x: &&Stretch| x.landing() && s >= x.from - half - 1.0 && s <= x.to + half + 1.0;
    stretches.iter().filter(at).map(|x| x.z - drop).reduce(f64::min).filter(|_| drop > 0.0)
}
