//! How a truss's joints and bars go under its outline: a rule for each layout, whatever the truss is made of. The bars run
//! along the working lines of the pieces they stand for, so this step asks each section how far that is from its outer edge
//! ([`super::Section::working`]) and reads nothing else of it.
//!
//! What each layout does under each outline: a Howe and a Pratt go under any that has no valley, one slope, two or more; a
//! king post and a Fink need one peak with a slope down each side, and under another are laid as a Howe. Under a valley there
//! are no webs, the chords alone. Each says so in a note.
//!
//! A bar's key is what it is and its number: a top chord's counts from the start; a web's from the end it is nearer to, inward
//! (`web/s0` from the start, `web/e0` from the far end), so the ones by the bearings keep theirs when a longer span has more.

use serde::{Deserialize, Serialize};

use super::{Outline, TrussType};
use crate::framing::Role;
use crate::geom::P2;

/// The most panels a chord is cut in between two breaks of the outline: a short `panel` under a long roof stops here.
const MAX_PANELS: f64 = 64.0;

/// The rule a truss's webs go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// A post under the peak and no other web.
    KingPost,
    /// Four webs in a W: each slope's middle, the bottom chord's thirds and the peak.
    Fink,
    /// A vertical at each joint, and the diagonals that push.
    Howe,
    /// A vertical at each joint, and the diagonals that pull.
    Pratt,
}

impl Layout {
    pub const ALL: [Layout; 4] = [Layout::KingPost, Layout::Fink, Layout::Howe, Layout::Pratt];

    /// Its name, as a file and a command write it.
    pub fn name(self) -> &'static str {
        match self {
            Layout::KingPost => "king_post",
            Layout::Fink => "fink",
            Layout::Howe => "howe",
            Layout::Pratt => "pratt",
        }
    }

    /// The layout `name` spells.
    pub fn parse(name: &str) -> Option<Layout> {
        let name = name.trim().to_lowercase().replace([' ', '-'], "_");
        Layout::ALL.into_iter().find(|l| l.name() == name)
    }
}

/// A bar between two joints, in the truss's plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub key: String,
    pub role: Role,
    pub from: P2,
    pub to: P2,
}

/// The bars of a truss, and the layout they are of.
pub struct Laid {
    pub layout: Layout,
    pub bars: Vec<Bar>,
    /// Why that isn't the type's.
    pub note: Option<String>,
}

/// `ty`'s bars under outline `o`: the chords, a piece for each straight stretch of the top one; a post at each end that
/// stands higher than its chords; and the webs. A layout that needs a peak and has none is laid as a Howe.
pub fn lay(ty: &TrussType, o: &Outline) -> Laid {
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
        let note = "its roof has a valley or a fold over it, which no layout goes under: only its chords are laid".to_string();
        return Laid { layout: ty.layout, bars, note: Some(note) };
    }
    let one_peak = match breaks.as_slice() {
        [p] if o.top_at(*p) > o.top_at(0.0) && o.top_at(*p) > o.top_at(span) => Some(*p),
        _ => None,
    };
    let (layout, note) = match (ty.layout, one_peak) {
        (Layout::Howe | Layout::Pratt, _) | (_, Some(_)) => (ty.layout, None),
        (l, None) => (
            Layout::Howe,
            Some(format!(
                "a {} needs one peak with a slope each side, which its roof doesn't have here, so it is laid as a howe",
                l.name()
            )),
        ),
    };
    let mut webs: Vec<(P2, P2)> = Vec::new();
    match (layout, one_peak) {
        (Layout::KingPost, Some(p)) => webs.push((bottom(p), top(p))),
        (Layout::Fink, Some(p)) => {
            let (b0, b1) = (p * 2.0 / 3.0, p + (span - p) / 3.0);
            let (t0, t1) = (p / 2.0, (p + span) / 2.0);
            webs.extend([(bottom(b0), top(t0)), (bottom(b0), top(p)), (bottom(b1), top(p)), (bottom(b1), top(t1))]);
        }
        _ => {
            // The joints: each break of the top chord, and as many between two as keep a panel no longer than asked.
            let mut at = vec![posts[0].unwrap_or(0.0)];
            let last = posts[1].unwrap_or(span);
            for to in breaks.iter().copied().chain([last]) {
                let from = at.last().copied().unwrap_or_default();
                let n = ((to - from) / ty.panel - 1e-6).ceil().clamp(1.0, MAX_PANELS);
                let step = (to - from) / n;
                at.extend((1..=n as usize).map(|k| if k as f64 == n { to } else { from + step * k as f64 }));
            }
            let n = at.len();
            let meets = |i: usize| (i > 0 || posts[0].is_some()) && (i + 1 < n || posts[1].is_some());
            for (i, w) in at.windows(2).enumerate() {
                let &[a, b] = w else { continue };
                if i > 0 {
                    webs.push((bottom(a), top(a)));
                }
                // Toward the higher side a pitched truss's diagonals that push run down, and a level one's run up toward
                // its middle; the ones that pull run the other way in each.
                let rise = o.top_at(b) - o.top_at(a);
                let level = rise.abs() <= 1.0;
                let onward = if level { (a + b) / 2.0 <= span / 2.0 } else { rise > 0.0 };
                let (outer, inner) = if onward { ((i, a), (i + 1, b)) } else { ((i + 1, b), (i, a)) };
                let from_outer_top = (layout == Layout::Howe) != level;
                let (foot, head) = if from_outer_top { (inner, outer) } else { (outer, inner) };
                // None into a heel with no post: the chords meet there.
                if meets(foot.0) && meets(head.0) {
                    webs.push((bottom(foot.1), top(head.1)));
                }
            }
        }
    }
    // Counted from each end inward, a web at the very middle with those from the start.
    let middle = |w: &(P2, P2)| (w.0.0 + w.1.0) / 2.0;
    webs.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    let first = webs.iter().filter(|w| middle(w) <= span / 2.0 + 1.0).count();
    let n = webs.len();
    bars.extend(webs.into_iter().enumerate().map(|(i, (from, to))| {
        let key = if i < first { format!("s{i}") } else { format!("e{}", n - 1 - i) };
        bar(Role::Web, key, from, to)
    }));
    Laid { layout, bars, note }
}
