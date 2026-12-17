//! The grips of a level's line in a section or an elevation, as egui draws them: a square at each end, and while one is held, the line as it
//! would stand. A child of `paint` so it reaches the helpers that make strokes.

use rune::{LineCap, Shape};

use super::{Painted, Palette, points};

/// How far a square reaches from its middle, points.
const HALF: f32 = 4.5;

/// A square at each of `ends` (points of the canvas), and the line between them while `held`. An end that is no number paints none.
pub fn level_grips(ends: [(f32, f32); 2], held: bool, pal: &Palette) -> Painted {
    let mut shape = Shape::new();
    let mut pieces = 0;
    if held && ends.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
        shape = shape.stroke_with(points(&ends), false, 1.5, LineCap::Butt, pal.accent);
        pieces += 1;
    }
    for (x, y) in ends {
        if !(x.is_finite() && y.is_finite()) {
            continue;
        }
        let square = [(x - HALF, y - HALF), (x + HALF, y - HALF), (x + HALF, y + HALF), (x - HALF, y + HALF)];
        shape = shape.fill(points(&square), pal.paper).stroke_with(points(&square), true, 1.5, LineCap::Butt, pal.accent);
        pieces += 2;
    }
    Painted { shape, pieces, skipped: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_is_two_pieces_the_held_line_one_more_and_an_end_that_is_no_number_none() {
        let pal = Palette::dark();
        assert_eq!(level_grips([(10.0, 10.0), (200.0, 10.0)], false, &pal).pieces, 4);
        assert_eq!(level_grips([(10.0, 10.0), (200.0, 10.0)], true, &pal).pieces, 5);
        assert_eq!(level_grips([(f32::NAN, 10.0), (200.0, 10.0)], true, &pal).pieces, 2, "no line to a point that is none");
    }
}
