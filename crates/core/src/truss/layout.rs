//! How a truss's joints and bars go under its outline: its chords by the outline, its webs by its type's family
//! ([`crate::family::truss`]), whatever the truss is made of. The bars run along the working lines of the pieces they stand for, so
//! this step asks each section how far that is from its outer edge ([`super::Section::working`]) and reads nothing else of it.
//!
//! A web drawn once goes where its family says, along the truss. One that repeats is laid in every panel: the truss is cut into
//! panels at each break of its top and evenly between two, none longer than its type's `panel`. A panel's 0 is at its lower end, and
//! under a level stretch at its end toward the truss's middle, so the two sides of a truss mirror each other. Two webs in one place
//! are one, and none goes into a heel with no post, where the chords meet, or stands on the post at an end.
//!
//! A family's `Peak` is where the truss's top is highest, the middle of the level part where that is level; where that is no peak, a
//! note says so. Under a valley there are no webs, the chords alone.
//!
//! A bar's key is what it is and which: a top chord's counts from the start; a web's is its family's web by GUID, with, for one that
//! repeats, its panel from the end it is nearer to, inward (`s0` from the start, `e0` from the far end). So a web keeps its key when a
//! longer span has more panels, and when the family draws another.

use super::{Outline, TrussType};
use crate::family::Family;
use crate::family::truss::{Drawn, Given};
use crate::framing::Role;
use crate::geom::P2;

/// The most panels a chord is cut in between two breaks of the outline: a short `panel` under a long roof stops here.
const MAX_PANELS: f64 = 64.0;
/// The most webs one truss has.
const MAX_WEBS: usize = 2000;

/// A bar between two joints, in the truss's plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub key: String,
    pub role: Role,
    pub from: P2,
    pub to: P2,
}

/// The bars of a truss.
pub struct Laid {
    pub bars: Vec<Bar>,
    /// What isn't as its family draws it, and why.
    pub notes: Vec<String>,
}

/// `ty`'s bars under outline `o`, its webs as `family` draws them: the chords, a piece for each straight stretch of the top one; a
/// post at each end that stands higher than its chords; and the webs.
pub fn lay(ty: &TrussType, family: &Family, o: &Outline) -> Laid {
    let span = o.span;
    let breaks: Vec<f64> = o.top.iter().map(|q| q.0).filter(|s| *s > 1.0 && *s < span - 1.0).collect();
    let working = ty.top_chord.working() / ty.top_chord.depth;
    let top = |s: f64| P2(s, o.top_at(s) - o.drop_at(s) * working);
    let bottom = |s: f64| P2(s, o.bearing + ty.bottom_chord.working());
    let mut bars: Vec<Bar> = Vec::new();
    let bar = |role: Role, n: String, from: P2, to: P2| Bar { key: format!("{}/{n}", role.name()), role, from, to };
    for (i, w) in o.top.windows(2).enumerate() {
        if let [a, b] = w {
            let (sa, sb) = (a.0, b.0);
            // Each stretch on its own slope: at a break the two have a depth of their own.
            let drop = o.depth_on(sa, sb) * working;
            bars.push(bar(Role::TopChord, i.to_string(), P2(sa, a.1 - drop), P2(sb, b.1 - drop)));
        }
    }
    bars.push(bar(Role::BottomChord, "0".into(), bottom(0.0), bottom(span)));
    let half = ty.web.depth / 2.0;
    let posts = [("s", half), ("e", span - half)].map(|(end, s)| {
        let stands = o.under_at(s) - (o.bearing + ty.bottom_chord.depth) > ty.web.depth;
        if stands {
            bars.push(bar(Role::EndPost, end.into(), bottom(s), top(s)));
        }
        stands.then_some(s)
    });

    // A valley: the top goes down and then up again.
    let slopes: Vec<f64> = o.slopes();
    if slopes.windows(2).any(|w| w[1] > w[0] + 0.01) {
        let note = "its roof has a valley or a fold over it, which no webs go under: only its chords are laid".to_string();
        return Laid { bars, notes: vec![note] };
    }
    let (peak, odd) = highest(&o.top, span);
    let given = |panel: f64| Given { span, peak, height: o.top_at(peak) - o.bearing, panel };
    let mut notes: Vec<String> = Vec::new();
    let mut lay = |panel: f64, repeat: bool| -> Vec<Drawn> {
        let (webs, wrong) = match family.webs_drawn(&ty.family_type, given(panel), repeat) {
            Ok(x) => x,
            Err(why) => (Vec::new(), vec![why]),
        };
        for why in wrong {
            // Panels of other lengths say the same with other numbers: the first is enough.
            if notes.iter().all(|n| n.split(':').next() != why.split(':').next()) {
                notes.push(why);
            }
        }
        webs
    };
    let (first, last) = (posts[0].unwrap_or(0.0), posts[1].unwrap_or(span));
    // Each web's key, its foot and its head along the truss.
    let mut at: Vec<(String, f64, f64)> = Vec::new();
    if family.has_webs(false) {
        at.extend(lay(ty.panel, false).into_iter().map(|w| (format!("{}", w.web), w.bottom, w.top)));
    }
    if family.has_webs(true) {
        // The joints: each break of the top chord, and as many between two as keep a panel no longer than asked.
        let mut from = first;
        let stretches: Vec<(f64, f64, usize)> = breaks
            .iter()
            .copied()
            .chain([last])
            .map(|to| {
                let a = std::mem::replace(&mut from, to);
                (a, to, ((to - a) / ty.panel - 1e-6).ceil().clamp(1.0, MAX_PANELS) as usize)
            })
            .collect();
        let all: usize = stretches.iter().map(|(.., n)| n).sum();
        let mut panel = 0;
        for (from, to, n) in stretches {
            let step = (to - from) / n as f64;
            // All the panels between two breaks are alike.
            let webs = lay(step, true);
            for k in 0..n {
                let a = from + step * k as f64;
                let b = if k + 1 == n { to } else { from + step * (k + 1) as f64 };
                let rise = o.top_at(b) - o.top_at(a);
                // Its 0 at its lower end; a level one's toward the middle.
                let onward = if rise.abs() <= 1.0 { (a + b) / 2.0 > span / 2.0 } else { rise > 0.0 };
                let (zero, far) = if onward { (a, b) } else { (b, a) };
                // On an end of the panel, on it exactly: the next one's is the same place.
                let along = |x: f64| match () {
                    () if x <= 0.0 => zero,
                    () if x >= step => far,
                    () => zero + (far - zero) * (x / step),
                };
                let end = if panel < all - panel { format!("s{panel}") } else { format!("e{}", all - 1 - panel) };
                at.extend(webs.iter().map(|w| (format!("{}/{end}", w.web), along(w.bottom), along(w.top))));
                panel += 1;
            }
        }
    }
    if odd && family.has_webs(false) {
        notes.push(format!(
            "its roof has no peak over it, so the webs of `{}` go by where it is highest; a family with repeating webs, such as a Howe truss's, \
             suits a level top better",
            ty.family
        ));
    }
    let near = |a: f64, b: f64| (a - b).abs() <= 1.0;
    let mut webs: Vec<(String, f64, f64)> = Vec::new();
    for (key, foot, head) in at {
        let (foot, head) = (foot.clamp(first, last), head.clamp(first, last));
        // None into a heel with no post: the chords meet there. None along a post.
        let heel = |x: f64| near(x, first) && posts[0].is_none() || near(x, last) && posts[1].is_none();
        let on_post = near(foot, head) && (near(foot, first) || near(foot, last));
        let there = webs.iter().any(|(_, f, h)| near(*f, foot) && near(*h, head));
        if heel(foot) || heel(head) || on_post || there {
            continue;
        }
        if webs.len() == MAX_WEBS {
            notes.push(format!("it has more than {MAX_WEBS} webs: the rest are left out"));
            break;
        }
        webs.push((key, foot, head));
    }
    webs.sort_by(|a, b| (a.1 + a.2).total_cmp(&(b.1 + b.2)));
    bars.extend(webs.into_iter().map(|(key, foot, head)| bar(Role::Web, key, bottom(foot), top(head))));
    Laid { bars, notes }
}

/// How far along `top`, a truss's top with no valley in it, is highest, the middle of the level part where that is level, and whether that
/// is no peak: a level part, or an end.
fn highest(top: &[P2], span: f64) -> (f64, bool) {
    let most = top.iter().map(|q| q.1).fold(f64::MIN, f64::max);
    let at = || top.iter().filter(|q| q.1 >= most - 1.0).map(|q| q.0.clamp(0.0, span));
    let (a, b) = (at().fold(f64::MAX, f64::min), at().fold(f64::MIN, f64::max));
    if a > b {
        return (span / 2.0, true);
    }
    let peak = (a + b) / 2.0;
    (peak, b - a > 1.0 || peak < 1.0 || peak > span - 1.0)
}
