//! The extent of the section or elevation selected alone, as a plan shows it (after the egui window's `view_extent_overlay`): the line the
//! view starts at, long dashes with a short one between; with a far clip, the line it sees as far as and the sides between; a round grip
//! at each end of the line while the view is cropped, and a pair of arrows on the far clip. A child of `paint` so it reaches the dashes.

use std::f32::consts::TAU;

use bimcraft_core::elevation::{self, Part};
use bimcraft_core::geom::P2;
use bimcraft_core::model::Section;
use bimcraft_core::render::View;
use rune::{LineCap, Shape};

use super::{Painted, Palette, dashes, points};

/// A grip's radius, points: nine across.
const RADIUS: f32 = 4.5;

/// `v` seen through `view`; `held` is the part being dragged, which is filled. A view whose line is no number paints nothing.
pub fn extent(v: &Section, held: Option<Part>, view: &View, pal: &Palette) -> Painted {
    let (mut shape, mut pieces) = (Shape::new(), 0);
    let at = |p: P2| view.px(p);
    let sound = |p: (f32, f32)| p.0.is_finite() && p.1.is_finite();
    let (a, b) = (at(v.start), at(v.end));
    if !(sound(a) && sound(b)) {
        return Painted { shape, pieces, skipped: 0 };
    }
    for run in dashes(&[a, b], false, &[12.0, 4.0, 2.0, 4.0]) {
        shape = shape.stroke_with(points(&run), false, 1.5, LineCap::Butt, pal.accent);
        pieces += 1;
    }
    if let Some((fa, fb)) = elevation::far(v) {
        let path = [a, at(fa), at(fb), b];
        if path.iter().all(|p| sound(*p)) {
            for run in dashes(&path, false, &[5.0, 4.0]) {
                shape = shape.stroke_with(points(&run), false, 1.0, LineCap::Butt, pal.accent);
                pieces += 1;
            }
        }
    }
    for (part, grip) in elevation::grips(v) {
        let c = at(grip);
        if !sound(c) {
            continue;
        }
        let fill = if held == Some(part) { pal.accent } else { pal.paper };
        if part == Part::Far {
            // Two arrows, to and from the view's line, along the way it looks as the canvas shows it.
            let d = view.along(v.looking());
            let len = d.0.hypot(d.1) as f32;
            if !(d.0.is_finite() && d.1.is_finite()) || len <= f32::EPSILON {
                continue;
            }
            let (dx, dy) = (d.0 as f32 / len, d.1 as f32 / len);
            let (n, t) = ((dx, dy), (-dy, dx));
            for k in [1.0f32, -1.0] {
                let tip = (c.0 + n.0 * 9.0 * k, c.1 + n.1 * 9.0 * k);
                let base = (c.0 + n.0 * 1.5 * k, c.1 + n.1 * 1.5 * k);
                let tri = [tip, (base.0 + t.0 * 4.5, base.1 + t.1 * 4.5), (base.0 - t.0 * 4.5, base.1 - t.1 * 4.5)];
                shape = shape.fill(points(&tri), fill).stroke_with(points(&tri), true, 1.0, LineCap::Butt, pal.accent);
                pieces += 2;
            }
        } else {
            let ring: Vec<(f32, f32)> =
                (0..12).map(|k| (c.0 + RADIUS * (k as f32 / 12.0 * TAU).cos(), c.1 + RADIUS * (k as f32 / 12.0 * TAU).sin())).collect();
            shape = shape.fill(points(&ring), fill).stroke_with(points(&ring), true, 1.5, LineCap::Butt, pal.accent);
            pieces += 2;
        }
    }
    Painted { shape, pieces, skipped: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::model::Element;

    fn elevation_of() -> Section {
        let app = crate::app::App::sample();
        app.session
            .model
            .elements
            .iter()
            .find_map(|(_, e)| match e {
                Element::Elevation(v) => Some(v.clone()),
                _ => None,
            })
            .expect("the sample has an elevation")
    }

    #[test]
    fn the_line_is_dashes_a_far_clip_adds_its_lines_and_arrows_and_a_view_that_is_no_number_paints_nothing() {
        let (mut v, pal) = (elevation_of(), Palette::dark());
        let view = View { scale: 0.05, cx: 0.0, cy: 0.0, width: 1200, height: 900, angle: 0.0 };
        let plain = extent(&v, None, &view, &pal);
        assert!(plain.pieces > 0, "the line the view starts at");
        v.depth = Some(3000.0);
        let with_far = extent(&v, Some(Part::Far), &view, &pal);
        assert!(with_far.pieces > plain.pieces + 3, "the far lines and the two arrows: {} against {}", with_far.pieces, plain.pieces);
        let lost = View { scale: f64::NAN, ..view };
        assert_eq!(extent(&v, None, &lost, &pal).pieces, 0);
    }
}
