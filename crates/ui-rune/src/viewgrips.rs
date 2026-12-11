//! The grips of the section or elevation selected alone in a plan, pure and tested with no window: an end of its line while the view is
//! cropped, the middle of its far clip, and, for an elevation, its line taken anywhere along it off its mark. A drag moves that part and the
//! release runs one `move` with the part as its `end`. After the egui window's `view_gripped` and `view_grip_drag` in `canvas.rs` (the
//! reference, which stays as it is); the geometry is the core's (`elevation::grips`, `dragged`). `App` (`app/viewgrips.rs`) holds the drag
//! and `paint/viewgrips.rs` draws the view's extent.

use bimcraft_core::elevation::{self, Part};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model, Section};
use serde_json::{Value, json};

/// How near a grip a press must be to take it, points: its circle is nine across.
const REACH: f64 = 9.0;
/// How near an elevation's line a press must be to take the line, and how far from its mark, points.
const ON_LINE: f64 = 5.0;
const OFF_MARK: f64 = 18.0;

/// A part being dragged: the view, which part, where the press began and where the pointer is now (model points).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub id: Id,
    pub part: Part,
    pub from: P2,
    pub to: P2,
}

/// The section or elevation whose parts are grips: one selected alone, with no tool in hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Gripped {
    pub id: Id,
    pub view: Section,
    /// Whether it is an elevation, which has a mark and a line to take.
    pub elevation: bool,
}

pub fn gripped(m: &Model, selection: &[Id], tool: bool) -> Option<Gripped> {
    let (&[id], false) = (selection, tool) else { return None };
    match m.elements.get(id)? {
        Element::Section(v) => Some(Gripped { id, view: v.clone(), elevation: false }),
        Element::Elevation(v) => Some(Gripped { id, view: v.clone(), elevation: true }),
        _ => None,
    }
}

/// The part a press at `p` (model mm) takes with the plan at `scale` points a mm: the nearest grip within its reach, else an elevation's
/// line along it and away from its mark.
pub fn part_at(g: &Gripped, p: P2, scale: f64) -> Option<Part> {
    if !(p.0.is_finite() && p.1.is_finite() && scale.is_finite() && scale > 0.0) {
        return None;
    }
    let points = |q: P2| q.dist(p) * scale;
    let grip =
        elevation::grips(&g.view).into_iter().filter(|(_, q)| points(*q) <= REACH).min_by(|a, b| points(a.1).total_cmp(&points(b.1)));
    if let Some((part, _)) = grip {
        return Some(part);
    }
    if !g.elevation {
        return None;
    }
    let (a, b) = (g.view.start, g.view.end);
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.dot(ab).max(1e-6)).clamp(0.0, 1.0);
    ((a + ab * t).dist(p) * scale <= ON_LINE && points(elevation::mark(&g.view)) > OFF_MARK).then_some(Part::Line)
}

/// The view as it stands now, or with the part held dragged to where it would come to.
pub fn shown(g: &Gripped, held: Option<Held>) -> Section {
    held.filter(|h| h.id == g.id)
        .and_then(|h| elevation::dragged(&g.view, g.elevation, h.part, h.to - h.from).ok())
        .unwrap_or_else(|| g.view.clone())
}

/// The `move` the release runs: none when the part went nowhere.
pub fn params(h: Held) -> Option<Value> {
    let by = h.to - h.from;
    (by.0.is_finite() && by.1.is_finite() && by.length() > 1e-6).then(|| json!({"ids": [h.id], "by": [by.0, by.1], "end": h.part.name()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn elevation_of(m: &Model) -> (Id, Section) {
        m.elements
            .iter()
            .find_map(|(id, e)| match e {
                Element::Elevation(v) => Some((*id, v.clone())),
                _ => None,
            })
            .expect("the sample has an elevation")
    }

    fn model() -> std::sync::Arc<Model> {
        std::sync::Arc::clone(&crate::app::App::sample().session.model)
    }

    #[test]
    fn a_section_or_elevation_selected_alone_with_no_tool_in_hand_is_gripped_and_nothing_else_is() {
        let m = model();
        let (id, _) = elevation_of(&m);
        assert!(gripped(&m, &[id], false).is_some_and(|g| g.elevation && g.id == id));
        assert!(gripped(&m, &[id], true).is_none(), "a tool in hand takes the clicks");
        assert!(gripped(&m, &[id, id + 1], false).is_none() && gripped(&m, &[], false).is_none());
        let wall = m.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(i, _)| *i).expect("a wall");
        assert!(gripped(&m, &[wall], false).is_none());
    }

    #[test]
    fn an_elevations_line_is_taken_along_it_off_its_mark_and_its_mark_and_the_far_away_take_nothing() {
        let m = model();
        let (id, v) = elevation_of(&m);
        let g = gripped(&m, &[id], false).expect("gripped");
        let (a, b) = (v.start, v.end);
        let near_start = a + (b - a) * 0.1;
        assert_eq!(part_at(&g, near_start, 0.1), Some(Part::Line), "taken off its mark");
        assert_eq!(part_at(&g, elevation::mark(&v), 0.1), None, "the mark is not the line's");
        assert_eq!(part_at(&g, near_start + v.looking() * 1.0e6, 0.1), None);
        assert_eq!(part_at(&g, P2(f64::NAN, 0.0), 0.1), None);
        assert_eq!(part_at(&g, near_start, 0.0), None);
    }

    #[test]
    fn the_far_clip_has_a_grip_and_dragging_it_shows_the_view_with_a_longer_depth_and_runs_move_with_that_part() {
        let m = model();
        let (id, mut v) = elevation_of(&m);
        v.depth = Some(3000.0);
        let g = Gripped { id, view: v.clone(), elevation: true };
        let (far, middle) = elevation::grips(&v).into_iter().find(|(p, _)| *p == Part::Far).expect("a far grip");
        assert_eq!(part_at(&g, middle, 0.1), Some(far));
        let by = v.looking() * 500.0;
        let held = Held { id, part: Part::Far, from: middle, to: middle + by };
        let now = shown(&g, Some(held));
        assert!((now.depth.unwrap_or(0.0) - 3500.0).abs() < 1e-6, "{:?}", now.depth);
        assert_eq!(shown(&g, None), v, "nothing held: the view as it is");
        let other = Held { id: id + 1, ..held };
        assert_eq!(shown(&g, Some(other)), v, "a grip of another view shows nothing here");
        let p = params(held).expect("a move");
        assert_eq!((p["end"].as_str(), p["ids"][0].as_u64()), (Some("far"), Some(id)));
        assert!(params(Held { to: middle, ..held }).is_none(), "a part that went nowhere runs nothing");
        assert!(params(Held { to: P2(f64::NAN, 0.0), ..held }).is_none());
    }
}
