//! What a plan's cut hides of what lies below it: a column or a beam of the storey below under a wall of this one. Where the view
//! shows an element's hidden lines ([`Look::hidden_lines`]), the lines it draws of it below its cut plane are drawn again, dashed,
//! where what the plan cuts covers them. They are the element's own lines, so they follow it and pick it; what shows of it beside
//! the cut stays as it was drawn.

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

/// The lines `d` has of the elements whose hidden lines `look` shows, in the order of the elements they were drawn for.
pub(super) fn below(d: &Drawing, look: &Look) -> Vec<Below> {
    let mut out: Vec<Below> = Vec::new();
    // An element's primitives come one after another: the view is asked once for them.
    let mut last: Option<((Id, Option<&'static str>), bool)> = None;
    for (i, prim) in d.prims.iter().enumerate() {
        let (Prim::Line { pts, color, dash, closed, .. }, Some(&Some(owner)), Some(Part::Projection), Some(&Some(pen))) =
            (prim, d.owners.get(i), d.parts.get(i), d.pens.get(i))
        else {
            continue;
        };
        let sub = d.subs.get(i).copied().flatten();
        let shown = match last {
            Some((of, shown)) if of == (owner, sub) => shown,
            _ => {
                let shown = look.hidden_lines(owner, sub);
                last = Some(((owner, sub), shown));
                shown
            }
        };
        if !shown {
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
    out.sort_by_key(|l| l.drawer);
    out
}

/// The lines of `below` drawn dashed in `d` where the cut `outlines` (each an element's, mm) cover them: another element's, and
/// one the view fills.
pub(super) fn draw(d: &mut Drawing, m: &Model, look: &Look, below: Vec<Below>, outlines: &[(Id, Vec<P2>)]) {
    use rayon::prelude::*;
    if below.is_empty() {
        return;
    }
    // What each covers, px: convex pieces, with their boxes.
    let view = d.view;
    let covers: Vec<(Id, Vec<P2>, [f64; 4])> = outlines
        .par_iter()
        .filter(|(id, _)| !look.no_fill(*id, true))
        .flat_map_iter(|(id, o)| {
            let id = *id;
            let holes = m.elements.get(id).map(|e| m.column_holes(e)).unwrap_or_default();
            let solid = holes.iter().fold(vec![o.clone()], |pieces, hole| walls::minus(&pieces, hole));
            solid.into_iter().flat_map(|r| walls::convex_pieces(&r)).map(move |r| {
                let r: Vec<P2> = r.iter().map(|p| pt(view.px(*p))).collect();
                let b = geom::ring_box(&r, 0.0);
                (id, r, b)
            })
        })
        .collect();
    let runs: Vec<Vec<Vec<P2>>> = below
        .par_iter()
        .map(|l| {
            let a = geom::ring_box(&l.pts, ALONG);
            let over: Vec<&[P2]> = covers
                .iter()
                .filter(|(id, _, b)| *id != l.owner && a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3])
                .map(|(_, r, _)| r.as_slice())
                .collect();
            if over.is_empty() { Vec::new() } else { geom::line_under_convex(&l.pts, &over, ALONG) }
        })
        .collect();
    let dashes = d.dash(&DASHED);
    let (part, cap) = (d.part, d.cap);
    d.part(Part::Projection);
    for (l, runs) in below.into_iter().zip(runs) {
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
