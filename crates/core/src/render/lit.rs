//! What shows of the lines drawn along a line of the model, for a front end to light the line a tool points at where it is and
//! as thick as it looks, rather than draw another over it. A wall's outline is drawn first and its layers' fills over the
//! inner half of it, so the half outside them is all of it there is to light.

use super::*;
use crate::ids::Guid;
use crate::model::Reference;

/// How far off the model's line a drawn one may lie and still be drawn along it, px.
const ON: f32 = 0.5;
/// The shortest stretch worth lighting, px.
const LEAST: f32 = 0.25;

/// A stretch of a drawn line that shows, in the drawing's pixels: from one end to the other, how wide, and its dashes.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretch {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub width: f32,
    pub dash: Option<Vec<f32>>,
}

impl Drawing {
    /// What shows of the lines this drawing has along `r`, each as wide as `wide` says a line of its width is drawn: empty for a
    /// point, and where nothing is drawn (a wall's centre line). Lines of what `r` is of, or for a wall's or an opening's, of
    /// any wall, as where two meet either may own the line; nothing of `hide`, which isn't drawn. `view` is the section or the
    /// elevation drawn; none, a plan.
    pub fn lit(&self, m: &Model, view: Option<Guid>, r: &Reference, hide: Option<Id>, wide: &dyn Fn(f32) -> f32) -> Vec<Stretch> {
        if r.point.is_some() {
            return Vec::new();
        }
        let view = view.filter(|v| crate::drawing_plane::section_plane(m, *v).is_some());
        let line = match view {
            Some(v) => crate::drawing_plane::reference(m, Some(v), r),
            None => m.reference_line(r),
        };
        let Ok((mut a, mut b)) = line else { return Vec::new() };
        // A section measures to a level and a grid as endless lines, and draws each as far as it goes.
        if view.is_some() && matches!(m.elements.get(r.id), Some(Element::Level(_) | Element::Grid(_))) {
            let u = (b - a).unit() * ((f64::from(self.view.width) + f64::from(self.view.height)) / self.view.scale);
            (a, b) = (a - u, b + u);
        }
        let of = m.elements.id(r.id);
        let walls = matches!(m.elements.get(r.id), Some(Element::Wall(_) | Element::Door(_) | Element::Window(_)));
        // Another wall's outline may be this one's line; its hatching never is, though a course of it runs on from here.
        let own = |owner: Option<Id>, part: Part| match owner {
            Some(o) if r.link.is_some() => crate::link::is_linked(o),
            Some(o) => Some(o) == of || walls && part != Part::Pattern && m.wall(o).is_some(),
            None => false,
        };
        self.along(self.view.px(a), self.view.px(b), &own, hide, wide)
    }

    fn along(
        &self,
        a: (f32, f32),
        b: (f32, f32),
        own: &dyn Fn(Option<Id>, Part) -> bool,
        hide: Option<Id>,
        wide: &dyn Fn(f32) -> f32,
    ) -> Vec<Stretch> {
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if !len.is_finite() || len <= LEAST {
            return Vec::new();
        }
        let u = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        // A point as how far along the line it is, and how far off it.
        let local = |q: (f32, f32)| {
            let (x, y) = (q.0 - a.0, q.1 - a.1);
            (x * u.0 + y * u.1, y * u.0 - x * u.1)
        };
        let at = |(s, off): (f32, f32)| (a.0 + u.0 * s - u.1 * off, a.1 + u.1 * s + u.0 * off);
        let shown = |i: usize| hide.is_none() || self.owners.get(i).copied().flatten() != hide;
        let grid = self.grid.get_or_init(|| pick::Grid::of(self));
        let near: Vec<usize> = if grid.of_len(self.prims.len()) { grid.within(a, b, ON) } else { (0..self.prims.len()).collect() };
        let mut out: Vec<Stretch> = Vec::new();
        for (k, &i) in near.iter().enumerate() {
            let Some(Prim::Line { pts, width, dash, closed, .. }) = self.prims.get(i) else { continue };
            let part = self.parts.get(i).copied().unwrap_or_default();
            if !own(self.owners.get(i).copied().flatten(), part) || !shown(i) || part == Part::Text {
                continue;
            }
            let width = wide(*width);
            let n = pts.len();
            for j in 0..if *closed { n } else { n.saturating_sub(1) } {
                let (Some(p), Some(q)) = (pts.get(j), pts.get((j + 1) % n)) else { continue };
                let (p_at, q_at) = (local(*p), local(*q));
                if !(p_at.1.abs() <= ON && q_at.1.abs() <= ON) {
                    continue;
                }
                // Where a line turns a corner it is mitred, half its width past the point.
                let past = |corner: bool| if corner { width / 2.0 } else { 0.0 };
                let (start, end) = ((p_at.0, past(*closed || j > 0)), (q_at.0, past(*closed || j + 2 < n)));
                let (lo, hi) = if start.0 <= end.0 { (start, end) } else { (end, start) };
                if hi.0.min(len) - lo.0.max(0.0) <= LEAST {
                    continue;
                }
                // A dashed one whole, so its dashes stay where they are.
                if dash.is_some() && n == 2 {
                    out.push(Stretch { from: *p, to: *q, width, dash: dash.clone() });
                    continue;
                }
                // To its own ends, or where the line of the model ends on a longer one, to there.
                let lo = if lo.0 < -width { 0.0 } else { lo.0 - lo.1 };
                let hi = if hi.0 > len + width { len } else { hi.0 + hi.1 };
                // What the fills drawn after it cover, down the middle of each half of it.
                let covers = near.iter().skip(k + 1).filter(|&&c| shown(c)).filter_map(|&c| match (self.prims.get(c), self.parts.get(c)) {
                    (Some(Prim::Fill { .. }), Some(Part::Text | Part::Picture | Part::LinePattern | Part::SeenThrough(_))) => None,
                    (Some(Prim::Fill { rings, .. }), _) => Some(rings),
                    _ => None,
                });
                let covers: Vec<Vec<(f32, f32)>> = covers.flatten().map(|ring| ring.iter().map(|q| local(*q)).collect()).collect();
                let bare = [-width / 4.0, width / 4.0].map(|off| uncovered(&covers, off, lo, hi));
                for (from, to, left, right) in halves(&bare) {
                    let (off, wide) = match (left, right) {
                        (true, true) => (0.0, width),
                        (true, false) => (-width / 4.0, width / 2.0),
                        _ => (width / 4.0, width / 2.0),
                    };
                    if to - from > LEAST {
                        out.push(Stretch { from: at((from, off)), to: at((to, off)), width: wide, dash: None });
                    }
                }
            }
        }
        out
    }
}

/// What of `lo..hi` on the line `off` from the axis no ring of `covers` is over, in order.
fn uncovered(covers: &[Vec<(f32, f32)>], off: f32, lo: f32, hi: f32) -> Vec<(f32, f32)> {
    let mut over: Vec<(f32, f32)> = Vec::new();
    for ring in covers {
        let mut cuts: Vec<f32> = (0..ring.len())
            .filter_map(|i| Some((ring.get(i)?, ring.get((i + 1) % ring.len())?)))
            .filter(|(p, q)| (p.1 > off) != (q.1 > off))
            .map(|(p, q)| p.0 + (q.0 - p.0) * (off - p.1) / (q.1 - p.1))
            .collect();
        cuts.sort_by(f32::total_cmp);
        over.extend(cuts.as_chunks::<2>().0.iter().map(|[s, e]| (*s, *e)));
    }
    over.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (mut out, mut from) = (Vec::new(), lo);
    for (s, e) in over {
        if s > from && from < hi {
            out.push((from, s.min(hi)));
        }
        from = from.max(e);
    }
    if from < hi {
        out.push((from, hi));
    }
    out
}

/// The stretches where either half of a line is bare, each with whether its left and its right are.
fn halves(bare: &[Vec<(f32, f32)>; 2]) -> Vec<(f32, f32, bool, bool)> {
    let mut ends: Vec<f32> = bare.iter().flatten().flat_map(|(a, b)| [*a, *b]).collect();
    ends.sort_by(f32::total_cmp);
    ends.dedup_by(|a, b| (*a - *b).abs() <= LEAST);
    let mut out: Vec<(f32, f32, bool, bool)> = Vec::new();
    for w in ends.windows(2) {
        let &[from, to] = w else { continue };
        let mid = (from + to) / 2.0;
        let [left, right] = [0, 1].map(|i| bare.get(i).is_some_and(|b: &Vec<(f32, f32)>| b.iter().any(|(a, b)| *a <= mid && mid <= *b)));
        if !left && !right {
            continue;
        }
        match out.last_mut() {
            Some(last) if last.1 == from && (last.2, last.3) == (left, right) => last.1 = to,
            _ => out.push((from, to, left, right)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::model::Face;
    use serde_json::json;

    /// A 5 m wall of layers running east with a window in its middle, drawn 0.15 px to the mm: closer, a wall's
    /// outline is wider than what a window clears of it.
    fn drawn() -> (Session, Reference, Drawing) {
        let mut s = Session::new();
        let w = s.execute("wall", &json!({"points": [[0, 0], [5000, 0]], "type": "Exterior - 300mm"})).unwrap();
        let id = w["ids"][0].as_u64().unwrap();
        s.execute("window", &json!({"host": id, "at": [2500, 0]})).unwrap();
        let level = s.model.levels()[0].0;
        let view = View { scale: 0.15, cx: 2500.0, cy: 0.0, width: 900, height: 300, angle: 0.0 };
        let r = Reference::line(s.model.guid(id), Face::Left);
        let d = draw(&s.model, level, view);
        (s, r, d)
    }

    #[test]
    fn a_wall_s_face_lights_the_half_of_its_outline_its_layers_leave_and_stops_at_a_window() {
        let (s, r, d) = drawn();
        let lit = d.lit(&s.model, None, &r, None, &|w| w);
        let face = d.view.px(s.model.reference_line(&r).unwrap().0).1;
        let outline = d.pens.iter().zip(&d.prims).zip(&d.parts).find_map(|((_, p), part)| match p {
            Prim::Line { width, .. } if *part == Part::Cut => Some(*width),
            _ => None,
        });
        let outline = outline.unwrap();
        // But for the two mitres, past the layers' fills.
        let long: Vec<&Stretch> = lit.iter().filter(|l| l.to.0 - l.from.0 > outline).collect();
        assert_eq!(long.len(), 2, "either side of the window: {lit:?}");
        for l in long {
            assert!((l.width - outline / 2.0).abs() < 0.01, "{l:?} of {outline}");
            // North of the face, which is up: outside the wall.
            assert!((l.from.1 - (face - outline / 4.0)).abs() < 0.1 && l.from.1 == l.to.1, "{l:?} on {face}");
        }
    }

    #[test]
    fn a_line_between_layers_lights_whole_and_a_centre_line_nothing_draws_doesn_t() {
        let (s, r, d) = drawn();
        let core = d.lit(&s.model, None, &Reference { face: Face::CoreRight, ..r }, None, &|w| w);
        assert!(!core.is_empty() && core.iter().all(|l| l.width > 0.0), "{core:?}");
        let y = d.view.px(s.model.reference_line(&Reference { face: Face::CoreRight, ..r }).unwrap().0).1;
        assert!(core.iter().any(|l| (l.from.1 - y).abs() < 0.1), "whole, so on the line itself: {core:?} on {y}");
        assert_eq!(d.lit(&s.model, None, &Reference { face: Face::CoreCentre, ..r }, None, &|w| w), []);
        let owner = s.model.elements.id(r.id);
        assert_eq!(d.lit(&s.model, None, &r, owner, &|w| w), [], "not what isn't drawn");
    }
}
