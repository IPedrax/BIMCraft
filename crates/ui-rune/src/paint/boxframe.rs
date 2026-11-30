//! The 3D view's section box over its picture: its twelve edges, and a square on each face's middle (the grips), the one held in the
//! accent and the one under the pointer in the hover colour. After egui's `section_box::draw`, which draws an arrow on a face that is not
//! square to the screen; here the squares only. What is behind the eye is cut off (`Camera::in_front`), a corner that is no number is left out.

use bimcraft_core::handles::Handle;
use bimcraft_core::view3d::{Camera, P3, box_edges, box_grips};
use rune::{LineCap, Shape};

use super::{Painted, Palette, points};

/// Half a grip's side, points.
const HALF: f32 = 4.5;
const WIDTH: f32 = 1.0;

/// Section box `b` as `cam` shows it; `held` is the face dragged and `hot` the one under the pointer.
pub fn section_box(b: (P3, P3), cam: &Camera, held: Option<usize>, hot: Option<usize>, pal: &Palette) -> Painted {
    let px = |p: P3| {
        let (x, y, _) = cam.project(p);
        (x.is_finite() && y.is_finite()).then_some((x as f32, y as f32))
    };
    let edge = if held.is_some() { pal.accent } else { pal.guide };
    let (mut shape, mut pieces) = (Shape::new(), 0);
    for [a, z] in box_edges(b).into_iter().filter_map(|[a, z]| cam.in_front(a, z)) {
        if let (Some(a), Some(z)) = (px(a), px(z)) {
            shape = shape.stroke_with(points(&[a, z]), false, WIDTH, LineCap::Butt, edge);
            pieces += 1;
        }
    }
    for (k, g) in box_grips(b).into_iter().enumerate() {
        let Some((x, y)) = px(g) else { continue };
        let square = [(x - HALF, y - HALF), (x + HALF, y - HALF), (x + HALF, y + HALF), (x - HALF, y + HALF)];
        let outline = if held == Some(k) {
            pal.accent
        } else if hot == Some(k) {
            pal.hover
        } else {
            pal.guide
        };
        shape = shape.fill(points(&square), if held == Some(k) { pal.accent } else { pal.paper });
        shape = shape.stroke_with(points(&square), true, 1.5, LineCap::Butt, outline);
        pieces += 2;
    }
    Painted { shape, pieces, skipped: 0 }
}

/// The handles of the element selected alone (`handles::of`) as `cam` shows them, a square each: the held one in the accent, the one under
/// the pointer in the hover colour, and while one is dragged the element as it would stand (`handles::preview`) in the accent.
pub fn handle_squares(
    at: &[(Handle, P3)],
    preview: &[Vec<P3>],
    cam: &Camera,
    held: Option<Handle>,
    hot: Option<Handle>,
    pal: &Palette,
) -> Painted {
    let px = |p: &P3| {
        let (x, y, _) = cam.project(*p);
        (x.is_finite() && y.is_finite()).then_some((x as f32, y as f32))
    };
    let (mut shape, mut pieces) = (Shape::new(), 0);
    for ring in preview {
        let ring: Vec<(f32, f32)> = ring.iter().filter_map(px).collect();
        if ring.len() == 4 || ring.len() > 4 {
            shape = shape.stroke_with(points(&ring), true, 1.5, LineCap::Butt, pal.accent);
            pieces += 1;
        }
    }
    for (handle, p) in at {
        let Some((x, y)) = px(p) else { continue };
        let square = [(x - HALF, y - HALF), (x + HALF, y - HALF), (x + HALF, y + HALF), (x - HALF, y + HALF)];
        let outline = if held == Some(*handle) {
            pal.accent
        } else if hot == Some(*handle) {
            pal.hover
        } else {
            pal.anchor
        };
        shape = shape.fill(points(&square), if held == Some(*handle) { pal.accent } else { pal.paper });
        shape = shape.stroke_with(points(&square), true, 1.5, LineCap::Butt, outline);
        pieces += 2;
    }
    Painted { shape, pieces, skipped: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera() -> Camera {
        Camera { azimuth: 35.0, elevation: 30.0, scale: 0.05, target: [0.0; 3], width: 800, height: 600, lens: None }
    }

    #[test]
    fn twelve_edges_and_a_square_on_each_of_six_faces() {
        let pal = Palette::dark();
        let painted = section_box(([-2000.0, -2000.0, 0.0], [2000.0, 2000.0, 3000.0]), &camera(), None, None, &pal);
        assert_eq!(painted.pieces, 12 + 6 * 2);
    }

    #[test]
    fn a_square_for_each_handle_and_the_element_as_it_would_stand_while_one_is_held() {
        let pal = Palette::dark();
        let at = [(Handle::Start, [0.0, 0.0, 0.0]), (Handle::End, [3000.0, 0.0, 0.0]), (Handle::Top, [1500.0, 0.0, 2800.0])];
        let ring = vec![[0.0, 0.0, 0.0], [3000.0, 0.0, 0.0], [3000.0, 0.0, 2800.0], [0.0, 0.0, 2800.0]];
        assert_eq!(handle_squares(&at, &[], &camera(), None, None, &pal).pieces, 6);
        assert_eq!(handle_squares(&at, &[ring], &camera(), Some(Handle::End), None, &pal).pieces, 7);
        let off = [(Handle::Start, [f64::NAN, 0.0, 0.0])];
        assert_eq!(handle_squares(&off, &[], &camera(), None, None, &pal).pieces, 0, "a handle that is no number has no square");
    }

    #[test]
    fn a_corner_that_is_no_number_draws_nothing_of_the_edges_it_ends() {
        let pal = Palette::dark();
        let painted = section_box(([f64::NAN, -2000.0, 0.0], [2000.0, 2000.0, 3000.0]), &camera(), None, None, &pal);
        assert!(painted.pieces < 12 + 6 * 2, "{}", painted.pieces);
    }
}
