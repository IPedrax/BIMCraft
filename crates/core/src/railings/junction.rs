//! A railing's landings joined by hand, each apart from its type: how the rails cross that landing, and by what fittings. The line
//! of the railing is its type's but round such a landing, from half way along the flight before it to half way along the one after
//! it, where it is the line the type would make joined that way.

use super::{Stretch, Under};
use crate::geom::P2;
use crate::model::{Fitting, Railing, RailingJunction, RailingType, Transition};

/// The most landings of one railing joined by hand.
pub const MAX_JUNCTIONS: usize = 1000;

/// A landing joined by hand: from and to how far along the railing it says how the rails go, and what it says.
pub(super) struct Zone<'a> {
    pub from: f64,
    pub to: f64,
    pub by: &'a RailingJunction,
}

/// Each run of landings of `stretches` (a turning one may be more than one stretch): its first and last stretch.
fn runs(stretches: &[Stretch]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, _) in stretches.iter().enumerate().filter(|(_, x)| x.landing()) {
        match out.last_mut() {
            Some(last) if last.1 + 1 == i => last.1 = i,
            _ => out.push((i, i)),
        }
    }
    out
}

/// The zones `by` joins by hand along a line `len` long over `stretches`: one each run of landings, the first of `by` that names
/// one of its landings. One whose landing the railing doesn't cross now waits.
pub(super) fn zones<'a>(by: &'a [RailingJunction], stretches: &[Stretch], len: f64) -> Vec<Zone<'a>> {
    if by.is_empty() {
        return Vec::new();
    }
    let runs = runs(stretches);
    let mut out = Vec::new();
    for (k, &(first, last)) in runs.iter().enumerate() {
        let on = |j: &&RailingJunction| {
            let here = Some(Under::Landing(j.host, j.landing));
            stretches.get(first..=last).is_some_and(|run| run.iter().any(|x| x.under == here))
        };
        let (Some(by), Some(a), Some(b)) = (by.iter().find(on), stretches.get(first), stretches.get(last)) else { continue };
        let before = k.checked_sub(1).and_then(|k| stretches.get(runs.get(k)?.1)).map(|x| x.to);
        let after = runs.get(k + 1).and_then(|n| stretches.get(n.0)).map(|x| x.from);
        let from = before.map_or(0.0, |s| (s + a.from) / 2.0);
        let to = after.map_or(len, |s| (s + b.to) / 2.0);
        out.push(Zone { from, to, by });
    }
    out
}

/// Type `t` with its rails joined as `by` says.
pub(super) fn joined(t: &RailingType, by: &RailingJunction) -> RailingType {
    let mut t = t.clone();
    if let Some(x) = by.transition {
        t.transition = x;
    }
    if let Some(x) = by.fitting {
        t.rails.iter_mut().for_each(|r| r.fitting = x);
    }
    t
}

/// Whether type `t` or a landing of railing `rl` joined by hand has its rails raised over landings.
pub(super) fn raises(rl: &Railing, t: &RailingType) -> bool {
    t.transition == Transition::Raised || rl.junctions.iter().any(|j| j.transition == Some(Transition::Raised))
}

/// `rl` and `t` with what is raised over landings kept at each landing's own height, straight up at the flight: how a rail under
/// the raised ones goes.
pub(super) fn beneath(rl: &Railing, t: &RailingType) -> (Railing, RailingType) {
    let own = |x: Transition| if x == Transition::Raised { Transition::Gooseneck } else { x };
    let mut rl = rl.clone();
    rl.junctions.iter_mut().for_each(|j| j.transition = Some(own(j.transition.unwrap_or(t.transition))));
    let extension = if t.transition == Transition::Raised { 0.0 } else { t.extension };
    (rl, RailingType { transition: own(t.transition), extension, ..t.clone() })
}

/// How far along `line` each of its points is.
fn along(line: &[(P2, f64)]) -> Vec<f64> {
    let mut s = 0.0;
    let steps = std::iter::once(0.0).chain(line.windows(2).map(|w| match w {
        &[a, b] => a.0.dist(b.0),
        _ => 0.0,
    }));
    steps
        .map(|d| {
            s += d;
            s
        })
        .collect()
}

/// The point `s` along `line`, whose points are `at` along it.
fn point(line: &[(P2, f64)], at: &[f64], s: f64) -> Option<(P2, f64)> {
    let k = at.partition_point(|a| *a <= s).clamp(1, line.len().checked_sub(1)?.max(1));
    let (&(a, za), &(b, zb)) = (line.get(k - 1)?, line.get(k)?);
    let (sa, sb) = (*at.get(k - 1)?, *at.get(k)?);
    let t = if sb - sa > 1e-9 { ((s - sa) / (sb - sa)).clamp(0.0, 1.0) } else { 0.0 };
    Some((a + (b - a) * t, za + (zb - za) * t))
}

/// `line` with what is between `from` and `to` along it as `other` has it, a line over the same plan: changed over where the two
/// are as high, the nearest place to each end where they are.
pub(super) fn spliced(line: &[(P2, f64)], other: &[(P2, f64)], from: f64, to: f64) -> Vec<(P2, f64)> {
    let (la, oa) = (along(line), along(other));
    let len = la.last().copied().unwrap_or(0.0);
    let apart = |s: f64| match (point(line, &la, s), point(other, &oa, s)) {
        (Some(a), Some(b)) => (a.1 - b.1).abs(),
        _ => f64::MAX,
    };
    // From half way along the flight outwards, to a quarter of the zone each way.
    let reach = (to - from) / 4.0;
    let meet = |s: f64| {
        let tries = (0..=40).flat_map(|k| [s - reach * f64::from(k) / 40.0, s + reach * f64::from(k) / 40.0]);
        let mut best = (apart(s), s);
        for s in tries.filter(|s| *s > 0.0 && *s < len) {
            if best.0 < 0.5 {
                break;
            }
            let d = apart(s);
            if d < best.0 - 1e-6 {
                best = (d, s);
            }
        }
        best.1
    };
    let (start, end) = (from <= 1e-6, to >= len - 1e-6);
    let (from, to) = (if start { 0.0 } else { meet(from) }, if end { len } else { meet(to) });
    let mut out: Vec<(P2, f64)> = Vec::with_capacity(line.len() + other.len());
    if !start {
        out.extend(line.iter().zip(&la).filter(|(_, s)| **s < from - 0.01).map(|(p, _)| *p));
        out.extend(point(other, &oa, from));
    }
    out.extend(other.iter().zip(&oa).filter(|(_, s)| (start || **s > from + 0.01) && (end || **s < to - 0.01)).map(|(p, _)| *p));
    if !end {
        out.extend(point(other, &oa, to));
        out.extend(line.iter().zip(&la).filter(|(_, s)| **s > to + 0.01).map(|(p, _)| *p));
    }
    out
}

/// How the rails go at each place along a railing: as its type says, or as the landing there is joined by hand.
pub(super) struct Ways<'a> {
    zones: Vec<Zone<'a>>,
    transition: Transition,
}

impl<'a> Ways<'a> {
    pub(super) fn new(t: &RailingType, by: &'a [RailingJunction], stretches: &[Stretch], len: f64) -> Ways<'a> {
        Ways { zones: zones(by, stretches, len), transition: t.transition }
    }

    fn at(&self, s: f64) -> Option<&RailingJunction> {
        self.zones.iter().find(|z| s >= z.from && s <= z.to).map(|z| z.by)
    }

    /// How far along the railing's `line` is nearest to `p`, where that matters: 0 where every place goes as the type says.
    pub(super) fn station(&self, line: &super::Line, p: P2) -> f64 {
        if self.zones.is_empty() { 0.0 } else { line.nearest(p) }
    }

    /// Whether `is` so anywhere: by the type, or at a landing joined by hand.
    pub(super) fn any(&self, is: impl Fn(f64) -> bool) -> bool {
        // Past every zone, as the type says.
        is(f64::MAX) || self.zones.iter().any(|z| is((z.from + z.to) / 2.0))
    }

    /// How the rails cross the landing `s` is by.
    pub(super) fn transition(&self, s: f64) -> Transition {
        self.at(s).and_then(|j| j.transition).unwrap_or(self.transition)
    }

    /// The fittings the landing `s` is by has by hand.
    pub(super) fn fitting(&self, s: f64) -> Option<Fitting> {
        self.at(s).and_then(|j| j.fitting)
    }
}
