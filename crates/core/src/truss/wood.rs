//! A wood truss's pieces: each bar as it is cut, one lumber thickness wide, all in the truss's plane. The top chords run
//! through, meeting in a mitre (plumb at a peak of two like slopes) and cut plumb at their tails; the bottom chord is cut to
//! their underside at the heels; a post or a web is cut to fit between the chords and against the webs it meets.

use super::{Bar, Outline, Piece, TrussType};
use crate::framing::Role;
use crate::geom::{self, P2};

/// The pieces of the bars of a truss under outline `o`.
pub fn pieces(ty: &TrussType, o: &Outline, bars: &[Bar]) -> Vec<Piece> {
    let floor = o.bearing + ty.bottom_chord.depth;
    let mut out = Vec::with_capacity(bars.len());
    for bar in bars {
        let ring = match bar.role {
            Role::TopChord => {
                let i: usize = bar.key.rsplit('/').next().and_then(|n| n.parse().ok()).unwrap_or_default();
                match (o.top.get(i..i + 2), o.under().get(i..i + 2)) {
                    (Some([a, b]), Some([c, d])) => vec![*c, *d, *b, *a],
                    _ => Vec::new(),
                }
            }
            Role::BottomChord => between(o, [0.0, o.span], o.bearing, Some(floor)),
            Role::EndPost => {
                let half = ty.web.depth / 2.0;
                between(o, [bar.from.0 - half, bar.from.0 + half], floor, None)
            }
            _ => web(ty, o, floor, bar, bars),
        };
        let ring = cleaned(ring);
        let along = (bar.to - bar.from).unit();
        let reach = ring.iter().map(|q| q.dot(along)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let length = reach.1 - reach.0;
        if ring.len() >= 3 && geom::area(&ring) > 1.0 && length > ty.section(bar.role).width {
            out.push(Piece { key: bar.key.clone(), role: bar.role, axis: [bar.from, bar.to], ring, length });
        }
    }
    out
}

/// `ring` counter-clockwise, no corner twice.
fn cleaned(mut ring: Vec<P2>) -> Vec<P2> {
    ring.dedup_by(|a, b| a.dist(*b) < 1e-3);
    if ring.len() > 1 && ring.first().zip(ring.last()).is_some_and(|(a, b)| a.dist(*b) < 1e-3) {
        ring.pop();
    }
    if geom::area(&ring) < 0.0 {
        ring.reverse();
    }
    ring
}

/// What lies from `s[0]` to `s[1]` over `floor` and under the top chords, and under `ceiling`, where there is one.
fn between(o: &Outline, [from, to]: [f64; 2], floor: f64, ceiling: Option<f64>) -> Vec<P2> {
    let lid = |s: f64| ceiling.map_or(o.under_at(s), |c| c.min(o.under_at(s)));
    let mut at: Vec<f64> = vec![from, to];
    at.extend(o.under().iter().map(|q| q.0));
    // Where the chords' underside passes the floor and the ceiling.
    for w in o.under().windows(2) {
        let &[a, b] = w else { continue };
        for z in [Some(floor), ceiling].into_iter().flatten() {
            if (a.1 - z) * (b.1 - z) < 0.0 {
                at.push(a.0 + (b.0 - a.0) * (z - a.1) / (b.1 - a.1));
            }
        }
    }
    at.retain(|s| (from..=to).contains(s) && lid(*s) >= floor - 1e-6);
    at.sort_by(f64::total_cmp);
    let (Some(a), Some(b)) = (at.first(), at.last()) else { return Vec::new() };
    let mut ring = vec![P2(*a, floor), P2(*b, floor)];
    ring.extend(at.iter().rev().map(|s| P2(*s, lid(*s).max(floor))));
    ring
}

/// A web: as deep as its section about its bar, cut where the chords are, and halfway to each web or post it meets at a joint.
fn web(ty: &TrussType, o: &Outline, floor: f64, bar: &Bar, bars: &[Bar]) -> Vec<P2> {
    let u = (bar.to - bar.from).unit();
    let n = u.perp() * (ty.web.depth / 2.0);
    let past = u * (ty.web.depth + ty.top_chord.depth + ty.bottom_chord.depth) * 4.0;
    let (a, b) = (bar.from - past, bar.to + past);
    let mut ring = vec![a - n, b - n, b + n, a + n];
    ring = geom::clip(&ring, |q| q.1 - floor);
    // The stretches of top chord at its head: under both at a peak, and in a fold under the one on its own side.
    let head = bar.to.0;
    let near: Vec<[P2; 2]> = o
        .under()
        .windows(2)
        .filter_map(|w| if let [a, b] = w { Some([*a, *b]) } else { None })
        .filter(|[a, b]| a.0 <= head + 1.0 && head - 1.0 <= b.0)
        .collect();
    let slope = |[a, b]: &[P2; 2]| (b.1 - a.1) / (b.0 - a.0).max(1e-9);
    let own = match near.as_slice() {
        [l, r] if slope(l) < slope(r) => vec![if u.0 > 0.0 { *l } else { *r }],
        all => all.to_vec(),
    };
    for [a, b] in own {
        ring = geom::clip(&ring, |q| (b - a).cross(a - q));
    }
    // The posts at the ends run through: a web stops at their inner faces.
    let middle = (bar.from.0 + bar.to.0) / 2.0;
    for post in bars.iter().filter(|x| x.role == Role::EndPost) {
        let side = if middle > post.from.0 { 1.0 } else { -1.0 };
        ring = geom::clip(&ring, |q| (q.0 - post.from.0) * side - ty.web.depth / 2.0);
    }
    let meets = bars.iter().filter(|x| x.key != bar.key && x.role == Role::Web);
    for x in meets {
        for (joint, mine) in [(bar.from, u), (bar.to, u * -1.0)] {
            for (end, theirs) in [(x.from, x.to - x.from), (x.to, x.from - x.to)] {
                if end.dist(joint) < 1.0 {
                    let halfway = mine - theirs.unit();
                    ring = geom::clip(&ring, |q| (q - joint).dot(halfway));
                }
            }
        }
    }
    ring
}
