//! Dragging the selection over a plan, pure and tested with no window: how far a drag moves it and the `move` it ends in. After the egui
//! window's `dragged` in `canvas.rs` (the reference, which stays as it is): a lone door or window slides to the middle of its stretch of
//! wall when it comes within [`SNAP`] points of it, a dimension's line moves only square to itself, and an elevation taken alone is taken
//! by its mark. `App` (`app/dragmove.rs`) holds the drag.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model, Opening};
use serde_json::{Value, json};

/// How near the middle of its stretch of wall a dragged door or window comes before it slides to it, points.
pub const SNAP: f64 = 10.0;

/// A drag's travel to the nearest 10 mm, as everything drawn by hand is.
fn round(p: P2) -> P2 {
    P2((p.0 / 10.0).round() * 10.0, (p.1 / 10.0).round() * 10.0)
}

/// How far dragging `selection` from `from` to `to` (model points, mm) moves it, with the plan at `scale` points a mm. Nothing moves for a
/// point that is no number.
pub fn by(m: &Model, selection: &[Id], from: P2, to: P2, scale: f64) -> P2 {
    let zero = P2(0.0, 0.0);
    if ![from.0, from.1, to.0, to.1, scale].iter().all(|v| v.is_finite()) || scale <= 0.0 {
        return zero;
    }
    let by = round(to - from);
    let &[id] = selection else { return by };
    // A dimension's line moves only square to itself, as far as the drag goes that way: along it, it stays put.
    if let Some(Element::Dimension(d)) = m.elements.get(id) {
        let (n, _) = m.crossings(d);
        let off = n.perp();
        return if off.length() > 1e-9 { off * by.dot(off) } else { zero };
    }
    let Some(Element::Door(o) | Element::Window(o)) = m.elements.get(id) else { return by };
    let Some(w) = m.wall(o.host).filter(|w| w.arc == 0.0) else { return by };
    let u = (w.end - w.start).unit();
    let moved = Opening { offset: o.offset + by.dot(u), ..o.clone() };
    m.centred(&moved, SNAP / scale).map_or(by, |middle| by + u * (middle - moved.offset))
}

/// The `move` command's parameters for `selection` moved `by`: none when it moves nowhere or there is nothing selected. An elevation
/// taken alone goes by its mark, apart from the line it looks at.
pub fn params(m: &Model, selection: &[Id], by: P2) -> Option<Value> {
    if selection.is_empty() || !(by.0.is_finite() && by.1.is_finite()) || by.length() <= 0.0 {
        return None;
    }
    Some(match selection {
        &[id] if matches!(m.elements.get(id), Some(Element::Elevation(_))) => json!({"ids": [id], "by": [by.0, by.1], "end": "mark"}),
        _ => json!({"ids": selection, "by": [by.0, by.1]}),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;

    fn house() -> Session {
        crate::app::App::sample().session
    }

    /// The first door or window on a straight wall, with the wall's direction.
    fn opening_of(m: &Model) -> (Id, Opening, P2) {
        m.elements
            .iter()
            .find_map(|(id, e)| match e {
                Element::Door(o) | Element::Window(o) => {
                    let w = m.wall(o.host).filter(|w| w.arc == 0.0)?;
                    Some((*id, o.clone(), (w.end - w.start).unit()))
                }
                _ => None,
            })
            .expect("the sample has a door or window on a straight wall")
    }

    #[test]
    fn a_drag_moves_what_is_selected_by_the_travel_to_the_nearest_10_mm() {
        let s = house();
        let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).expect("a wall");
        let by = by(&s.model, &[wall], P2(0.0, 0.0), P2(1234.0, -987.0), 0.1);
        assert_eq!((by.0, by.1), (1230.0, -990.0));
        let two = super::by(&s.model, &[wall, wall + 1], P2(0.0, 0.0), P2(1234.0, -987.0), 0.1);
        assert_eq!((two.0, two.1), (1230.0, -990.0), "two selected: no snap, whatever they are");
    }

    #[test]
    fn a_lone_door_or_window_dragged_near_the_middle_of_its_stretch_slides_to_it_and_far_from_it_does_not() {
        let s = house();
        let (id, o, u) = opening_of(&s.model);
        let middle = s.model.centred(&o, 1.0e9).expect("a middle");
        let shift = middle - o.offset;
        // Two mm past the middle, at half a point a mm (20 mm of reach): it lands on it, whatever the rounding made of the travel.
        let by = by(&s.model, &[id], P2(0.0, 0.0), u * (shift + 2.0), 0.5);
        assert!((by.dot(u) - shift).abs() < 1e-6, "slid to the middle: {} against {shift}", by.dot(u));
        // Far from the middle, it goes where the hand took it.
        let far = super::by(&s.model, &[id], P2(0.0, 0.0), u * (shift + 3000.0), 0.5);
        assert!((far.dot(u) - (shift + 3000.0)).abs() < 8.0, "not slid: {}", far.dot(u));
    }

    #[test]
    fn a_point_that_is_no_number_or_a_scale_that_is_none_moves_nothing() {
        let s = house();
        let (id, ..) = opening_of(&s.model);
        for (from, to, scale) in [
            (P2(f64::NAN, 0.0), P2(1.0, 1.0), 1.0),
            (P2(0.0, 0.0), P2(f64::INFINITY, 1.0), 1.0),
            (P2(0.0, 0.0), P2(100.0, 100.0), 0.0),
            (P2(0.0, 0.0), P2(100.0, 100.0), f64::NAN),
        ] {
            let by = by(&s.model, &[id], from, to, scale);
            assert_eq!((by.0, by.1), (0.0, 0.0), "{from:?} {to:?} {scale}");
        }
        assert!(params(&s.model, &[id], P2(f64::NAN, 0.0)).is_none() && params(&s.model, &[id], P2(0.0, 0.0)).is_none());
        assert!(params(&s.model, &[], P2(10.0, 0.0)).is_none());
    }

    #[test]
    fn the_command_names_what_is_selected_and_an_elevation_alone_goes_by_its_mark() {
        let s = house();
        let (id, ..) = opening_of(&s.model);
        assert_eq!(params(&s.model, &[id], P2(10.0, -20.0)), Some(json!({"ids": [id], "by": [10.0, -20.0]})));
        let elevation = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Elevation(_))).map(|(id, _)| *id).expect("an elevation");
        assert_eq!(
            params(&s.model, &[elevation], P2(10.0, 0.0)),
            Some(json!({"ids": [elevation], "by": [10.0, 0.0], "end": "mark"})),
            "an elevation alone is taken by its mark"
        );
    }
}
