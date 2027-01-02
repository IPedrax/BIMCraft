//! The actual projected edges of elements below the cut, dashed where another element's cut covers them.
//! Floors and roofs instead split the original lines at their boundaries in `under_roofs`.

use super::*;

/// How near the edge of what covers it a line is along that edge, px: the cut's own line is there.
const ALONG: f64 = 0.5;

/// A line the plan drew below its cut plane, with all it was drawn with.
pub(super) struct Below {
    pts: Vec<P2>,
    owner: Id,
    drawer: Option<Id>,
    sub: Option<&'static str>,
    pen: Pen,
    color: Rgb,
    dash: Option<Vec<f32>>,
    cap: crate::lines::LineCap,
}

/// Collect model edges only, of what was drawn since `from`. Beam axes, ground contours and floor hatch lines are not hidden edges.
pub(super) fn below(d: &Drawing, from: usize) -> Vec<Below> {
    let mut out: Vec<Below> = Vec::new();
    for (i, prim) in d.prims.iter().enumerate().skip(from) {
        let (Prim::Line { pts, color, dash, closed, .. }, Some(&Some(owner)), Some(Part::Projection), Some(&Some(pen))) =
            (prim, d.owners.get(i), d.parts.get(i), d.pens.get(i))
        else {
            continue;
        };
        let sub = d.subs.get(i).copied().flatten();
        if !matches!(d.stages[i], stage::COMPONENT | stage::SEEN | stage::SLANT | stage::CURTAIN_SEEN) {
            continue;
        }
        let mut pts: Vec<P2> = pts.iter().copied().map(pt).collect();
        if *closed {
            pts.extend(pts.first().copied());
        }
        out.push(Below {
            pts,
            owner,
            drawer: d.drawers.get(i).copied().flatten(),
            sub,
            pen,
            color: *color,
            dash: dash.clone(),
            cap: d.caps.get(i).copied().unwrap_or(crate::lines::LineCap::Round),
        });
    }
    out
}

/// The lines of `below` drawn dashed in `d` where the cut `outlines` (each an element's, mm) cover them: another element's, and
/// one the view fills. A cut covers nothing in the gaps the plan sees down `through`, but for the lines `in_gaps`: a foundation's
/// under a doorway, hidden by its floor.
pub(super) fn draw(
    d: &mut Drawing,
    m: &Model,
    look: &Look,
    [below, in_gaps]: [Vec<Below>; 2],
    outlines: &[(Id, Vec<P2>)],
    through: &std::collections::BTreeMap<Id, Vec<&[P2]>>,
) {
    use rayon::prelude::*;
    let mut below: Vec<(Below, bool)> = below.into_iter().map(|l| (l, false)).chain(in_gaps.into_iter().map(|l| (l, true))).collect();
    below.sort_by_key(|(l, _)| l.drawer);
    if below.is_empty() {
        return;
    }
    // What each covers, px: convex pieces, with their boxes, and whether it is all in such a gap.
    let view = d.view;
    let covers: Vec<(Id, Vec<P2>, [f64; 4], bool)> = outlines
        .par_iter()
        .filter(|(id, _)| !look.no_fill(*id, true))
        .flat_map_iter(|(id, o)| {
            let id = *id;
            let holes = m.elements.get(id).map(|e| m.column_holes(e)).unwrap_or_default();
            let solid = holes.iter().fold(vec![o.clone()], |pieces, hole| walls::minus(&pieces, hole));
            let whole: Vec<Vec<P2>> = solid.iter().flat_map(|r| walls::convex_pieces(r)).collect();
            let (mut left, mut open) = (whole, Vec::new());
            for gap in through.get(&id).into_iter().flatten() {
                let mut rest = Vec::new();
                for piece in left {
                    if boxes_meet(&piece, gap) {
                        let (within, beside) = walls::split(piece, gap);
                        open.extend(within);
                        rest.extend(beside);
                    } else {
                        rest.push(piece);
                    }
                }
                left = rest;
            }
            left.into_iter().map(|r| (r, false)).chain(open.into_iter().map(|r| (r, true))).map(move |(r, open)| {
                let r: Vec<P2> = r.iter().map(|p| pt(view.px(*p))).collect();
                let b = geom::ring_box(&r, 0.0);
                (id, r, b, open)
            })
        })
        .collect();
    let runs: Vec<Vec<Vec<P2>>> = below
        .par_iter()
        .map(|(l, in_gap)| {
            let a = geom::ring_box(&l.pts, ALONG);
            let over: Vec<&[P2]> = covers
                .iter()
                .filter(|(id, _, b, open)| {
                    *id != l.owner && (*in_gap || !open) && a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
                })
                .map(|(_, r, ..)| r.as_slice())
                .collect();
            if over.is_empty() { Vec::new() } else { geom::line_under_convex(&l.pts, &over, ALONG) }
        })
        .collect();
    let dashes = d.dash(&DASHED);
    let (part, cap) = (d.part, d.cap);
    d.part(Part::Projection);
    for ((l, _), runs) in below.into_iter().zip(runs) {
        d.drawing(l.drawer);
        d.owner = Some(l.owner);
        d.sub(l.sub);
        d.cap = l.cap;
        for run in runs {
            let pts = run.iter().map(|p| (p.0 as f32, p.1 as f32)).collect();
            d.stroke(pts, l.pen, l.color, l.dash.clone().or_else(|| dashes.clone()), false);
        }
    }
    d.owner = None;
    d.sub(None);
    d.part(part);
    d.cap = cap;
}
