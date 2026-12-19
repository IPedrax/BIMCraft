//! A text's and a label's box in an annotation family's plan: as wide as where its text wraps and as tall as given (else as
//! its lettering), standing on its point as its Align and Vertical Align say (`family::annotation::text_box`). Selected, its
//! four corners and four sides are grips: a corner drags two sides, a side one, the other sides staying, its point taken
//! along to where the box now stands it. Align stretches one side onto a line parallel to it. A box first resized takes
//! its lettering's size for what it wasn't given, so nothing moves under the hand.
use bimcraft_core::family::annotation::{PaperMark, text_box, text_box_point};
use bimcraft_core::geom::P2;
use bimcraft_core::model::Model;

use super::{FamilyEditor, Part, SymbolText, mm_text};
use crate::lang::t;

/// The smallest a box is resized to, either way, in the family's millimetres.
const SMALLEST: f64 = 0.5;

/// A number a field holds, when it is one.
fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

/// Its Rotation as a number: blank, level.
fn turn(y: &SymbolText) -> Option<f64> {
    if y.angle.trim().is_empty() { Some(0.0) } else { number(&y.angle) }
}

/// Whether its grips can resize it: a text whose point and Rotation are numbers, and its box's width and height numbers or
/// blank (its lettering's), not formulas a drag would overwrite.
pub(super) fn resizable(y: &SymbolText) -> bool {
    let blank_or_number = |s: &str| s.trim().is_empty() || number(s).is_some();
    y.part == Part::Text
        && number(&y.centre[0]).is_some()
        && number(&y.centre[1]).is_some()
        && turn(y).is_some()
        && blank_or_number(&y.wrap)
        && blank_or_number(&y.box_height)
}

/// Its point, its box's width and height, and its Rotation, when each is a number.
fn numbers(y: &SymbolText) -> Option<(P2, f64, f64, f64)> {
    Some((P2(number(&y.centre[0])?, number(&y.centre[1])?), number(&y.wrap)?, number(&y.box_height)?, turn(y)?))
}

/// A box's eight grips: its corners as `text_box` gives them (bottom left, bottom right, top right, top left), then the
/// middles of its sides (bottom, right, top, left).
pub(crate) fn grips(c: [P2; 4]) -> [P2; 8] {
    let mid = |a: P2, b: P2| P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    [c[0], c[1], c[2], c[3], mid(c[0], c[1]), mid(c[1], c[2]), mid(c[2], c[3]), mid(c[3], c[0])]
}

/// Side `k` (4 to 7, as [`grips`] numbers them) of a box of corners `c`: its two ends.
fn side(c: [P2; 4], k: usize) -> (P2, P2) {
    (c[(k - 4) % 4], c[(k - 3) % 4])
}

/// Text `y`'s box with its grip `k` moved by `d` (the family's millimetres): a corner moves the two sides it joins, a side
/// itself, along the box's own ways however it is turned; the others stay. Its point goes where its Align and Vertical
/// Align stand it on the box now. Nothing, for a box whose size isn't given as numbers.
pub(super) fn resize(y: &mut SymbolText, k: usize, d: P2) {
    let Some((at, w, h, angle)) = numbers(y) else { return };
    let c = text_box(P2(0.0, 0.0), y.align, y.valign, w, h, 0.0);
    let (mut x0, mut y0, mut x1, mut y1) = (c[0].0, c[0].1, c[2].0, c[2].1);
    let (sin, cos) = angle.to_radians().sin_cos();
    // The motion along the box's own ways.
    let (dx, dy) = (d.0 * cos + d.1 * sin, -d.0 * sin + d.1 * cos);
    let (left, right, bottom, top) = match k {
        0 => (true, false, true, false),
        1 => (false, true, true, false),
        2 => (false, true, false, true),
        3 => (true, false, false, true),
        4 => (false, false, true, false),
        5 => (false, true, false, false),
        6 => (false, false, false, true),
        7 => (true, false, false, false),
        _ => return,
    };
    if left {
        x0 = (x0 + dx).min(x1 - SMALLEST);
    }
    if right {
        x1 = (x1 + dx).max(x0 + SMALLEST);
    }
    if bottom {
        y0 = (y0 + dy).min(y1 - SMALLEST);
    }
    if top {
        y1 = (y1 + dy).max(y0 + SMALLEST);
    }
    let p = text_box_point(y.align, y.valign, [x0, y0], [x1, y1]);
    let moved = P2(at.0 + p.0 * cos - p.1 * sin, at.1 + p.0 * sin + p.1 * cos);
    y.centre = [mm_text(moved.0), mm_text(moved.1)];
    y.wrap = mm_text(x1 - x0);
    y.box_height = mm_text(y1 - y0);
}

impl FamilyEditor {
    /// Text `i`'s box as the plan shows it, `m` the view's model: its corners, as `text_box` gives them. Its own mark, not an
    /// array's copy of it.
    pub(crate) fn text_box_of(&self, m: &Model, i: usize) -> Option<[P2; 4]> {
        let f = self.shown_family().ok()?;
        let marks = bimcraft_core::family::annotation::marks_indexed(&f, &self.values()).ok()?;
        let (_, mark) = marks.into_iter().rfind(|(j, _)| *j == i)?;
        matches!(mark, PaperMark::Label { .. }).then(|| bimcraft_core::render::annotation_label_box(m, &f, &mark)).flatten()
    }

    /// The selected text's box grips, when its grips can resize it: which text, and where its eight grips are.
    pub(crate) fn selected_box_grips(&self, m: &Model) -> Option<(usize, [P2; 8])> {
        let i = self.selected_symbol()?;
        self.symbols.get(i).filter(|y| resizable(y))?;
        Some((i, grips(self.text_box_of(m, i)?)))
    }

    /// Text `i`'s box given its size as numbers where it was its lettering's, so a grip or Align resizes it from where it
    /// stands; a width a little over its lettering's, which wraps nothing.
    pub(crate) fn settle_box(&mut self, m: &Model, i: usize) {
        let Some(y) = self.symbols.get(i).filter(|y| resizable(y)) else { return };
        if !y.wrap.trim().is_empty() && !y.box_height.trim().is_empty() {
            return;
        }
        let Some(c) = self.text_box_of(m, i) else { return };
        let (w, h) = (c[0].dist(c[1]), c[1].dist(c[2]));
        let Some(y) = self.symbols.get_mut(i) else { return };
        if y.wrap.trim().is_empty() {
            y.wrap = mm_text((w * 100.0).ceil() / 100.0 + 0.01);
        }
        if y.box_height.trim().is_empty() {
            y.box_height = mm_text((h * 100.0).ceil() / 100.0);
        }
    }

    /// The side of a text's box nearest `q`, within `reach`, that Align can stretch: which text, and which side (4 to 7).
    pub(crate) fn box_side_at(&self, m: &Model, q: P2, reach: f64) -> Option<(usize, usize)> {
        let mut best: Option<(f64, usize, usize)> = None;
        for i in (0..self.symbols.len()).filter(|i| self.symbols.get(*i).is_some_and(resizable)) {
            let Some(c) = self.text_box_of(m, i) else { continue };
            for k in 4..8 {
                let (a, b) = side(c, k);
                let d = bimcraft_core::geom::dist_to_segment(q, a, b);
                if d <= reach && best.is_none_or(|(e, ..)| d < e) {
                    best = Some((d, i, k));
                }
            }
        }
        best.map(|(_, i, k)| (i, k))
    }

    /// Align: side `k` of text `i`'s box moved onto the line through `a` and `b`, the other sides staying; refused for a
    /// line that isn't parallel to it.
    pub(crate) fn stretch_box(&mut self, m: &Model, i: usize, k: usize, (a, b): (P2, P2)) -> Result<(), String> {
        self.settle_box(m, i);
        let c = self.text_box_of(m, i).ok_or_else(|| t("Align can't find that text's box.").to_string())?;
        let (s0, s1) = side(c, k);
        let (along, line) = (s1 - s0, b - a);
        let (la, ll) = (along.dot(along).sqrt(), line.dot(line).sqrt());
        if la <= 1e-9 || ll <= 1e-9 || (along.0 * line.1 - along.1 * line.0).abs() / (la * ll) > 1e-6 {
            return Err(t("Align stretches a side of a text's box onto a line parallel to it.").to_string());
        }
        // Square to the side, as far as the line is from it.
        let n = P2(-along.1 / la, along.0 / la);
        let by = (a - s0).dot(n);
        if let Some(y) = self.symbols.get_mut(i) {
            resize(y, k, P2(n.0 * by, n.1 * by));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed() -> SymbolText {
        let mut y = SymbolText::blank(Part::Text);
        (y.centre, y.wrap, y.box_height, y.valign) =
            (["10".into(), "20".into()], "40".into(), "10".into(), bimcraft_core::family::VAlign::Top);
        y
    }

    #[test]
    fn a_corner_moves_two_sides_and_a_side_one_the_point_going_with_the_box() {
        let mut y = boxed();
        resize(&mut y, 5, P2(15.0, 99.0));
        assert_eq!((y.centre.clone(), y.wrap.clone(), y.box_height.clone()), (["10".into(), "20".into()], "55".into(), "10".into()));
        resize(&mut y, 3, P2(-5.0, 4.0));
        assert_eq!((y.centre.clone(), y.wrap.clone(), y.box_height.clone()), (["5".into(), "24".into()], "60".into(), "14".into()));
        // Never turned inside out.
        resize(&mut y, 7, P2(500.0, 0.0));
        assert_eq!(y.wrap, "0.5");
    }

    #[test]
    fn a_turned_box_is_resized_along_its_own_ways() {
        let mut y = boxed();
        y.angle = "90".into();
        // Its right side faces up when turned a quarter: a drag up widens it.
        resize(&mut y, 5, P2(0.0, 10.0));
        assert_eq!((y.wrap.as_str(), y.box_height.as_str()), ("50", "10"));
        assert_eq!(y.centre, ["10".to_string(), "20".to_string()]);
    }
}
