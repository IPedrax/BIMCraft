//! What Co-Work draws over a view that is a shape and not text: the others' pointers (an arrow, as egui's) and, in a 3D view, where each
//! looks from (a dot at the eye and a dashed line to what they look at). Their names are text elements (`ui/cowork.rs`). A child of
//! `paint` so it reaches the helpers that make strokes.

use bimcraft_core::render::Rgb;
use rune::{LineCap, Shape};

use super::{Painted, dashes, ink, points};

fn white() -> rune::Color {
    ink(Rgb(255, 255, 255), false)
}

/// An arrow for each person's pointer, its tip at the point, in their colour with a white edge. A point that is no number paints none.
pub fn pointers(at: &[((f32, f32), Rgb)]) -> Painted {
    let mut shape = Shape::new();
    let mut pieces = 0;
    for &((x, y), c) in at {
        if !(x.is_finite() && y.is_finite()) {
            continue;
        }
        let arrow = [(x, y), (x, y + 16.0), (x + 4.5, y + 12.0), (x + 11.0, y + 11.0)];
        shape = shape.fill(points(&arrow), ink(c, false)).stroke_with(points(&arrow), true, 1.0, LineCap::Butt, white());
        pieces += 2;
    }
    Painted { shape, pieces, skipped: 0 }
}

/// Where one person in a 3D view looks from, what they look at (when it can be drawn) and their colour.
pub type Eye = ((f32, f32), Option<(f32, f32)>, Rgb);

/// For each person in a 3D view, a dot where their eye is and, when it can be drawn, a dashed line to what they look at.
pub fn eyes(each: &[Eye]) -> Painted {
    let mut shape = Shape::new();
    let mut pieces = 0;
    for &(eye, target, c) in each {
        if !(eye.0.is_finite() && eye.1.is_finite()) {
            continue;
        }
        let colour = ink(c, false);
        if let Some(target) = target.filter(|t| t.0.is_finite() && t.1.is_finite()) {
            for run in dashes(&[eye, target], false, &[6.0, 4.0]) {
                shape = shape.stroke_with(points(&run), false, 1.5, LineCap::Butt, colour);
                pieces += 1;
            }
        }
        let dot: Vec<(f32, f32)> = (0..16)
            .map(|i| {
                let a = i as f32 * std::f32::consts::TAU / 16.0;
                (eye.0 + 6.0 * a.cos(), eye.1 + 6.0 * a.sin())
            })
            .collect();
        shape = shape.fill(points(&dot), colour).stroke_with(points(&dot), true, 1.5, LineCap::Butt, white());
        pieces += 2;
    }
    Painted { shape, pieces, skipped: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_is_two_pieces_and_a_point_that_is_no_number_is_none() {
        assert_eq!(pointers(&[((10.0, 10.0), Rgb(1, 2, 3)), ((f32::NAN, 1.0), Rgb(1, 2, 3))]).pieces, 2);
        assert_eq!(pointers(&[]).pieces, 0);
    }

    #[test]
    fn an_eye_is_a_dot_and_a_dashed_line_to_what_it_looks_at_when_that_can_be_drawn() {
        let alone = eyes(&[((50.0, 50.0), None, Rgb(1, 2, 3))]).pieces;
        let looking = eyes(&[((50.0, 50.0), Some((150.0, 50.0)), Rgb(1, 2, 3))]).pieces;
        assert_eq!(alone, 2);
        assert!(looking > alone, "the dashes: {looking}");
        assert_eq!(eyes(&[((f32::INFINITY, 0.0), Some((1.0, 1.0)), Rgb(1, 2, 3))]).pieces, 0);
        assert_eq!(eyes(&[((50.0, 50.0), Some((f32::NAN, 1.0)), Rgb(1, 2, 3))]).pieces, alone, "a target that is no number is no line");
    }
}
