//! A selected image's grips in a plan, on a sheet or in a section: a square at each corner, which resizes it about the corner across
//! from it, keeping its aspect; a bar on each edge, which crops it; and a round one over its top, which turns it. The image as the drag
//! leaves it is outlined meanwhile, and on release one `modify` makes it so. In a section, where nothing else is dragged, a drag from
//! an image moves it.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model, PlacedImage};
use bimcraft_core::render::View;
use egui::{Painter, PointerButton, Pos2, Rect, Response, Stroke, StrokeKind, Ui, vec2};
use serde_json::{Value, json};

use crate::style::{canvas_pal, pal};
use crate::{BimApp, Tool};

/// How strong the tint over a selected or hovered image is: light, so what it draws reads through.
const TINT: f32 = 0.14;
/// How near a grip a press takes it, and how far over the image's top the one that turns it stands, points.
const NEAR: f32 = 8.0;
const OVER: f32 = 24.0;
/// How large an image stands on screen, points, for its edges to have grips too.
const ROOMY: f32 = 48.0;
/// The angles a turn stops at, and how near one it does, degrees.
const STOP: f64 = 15.0;
const STOPS: f64 = 3.0;

/// What a drag holds of an image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Grip {
    /// A corner, in the turn of [`PlacedImage::corners`]: its size.
    Corner(usize),
    /// An edge, its left, top, right or bottom: its crop.
    Edge(usize),
    /// Its angle.
    Turn,
    /// The point of its view it was taken at: its place.
    Move(P2),
}

/// An image's corners in plan, in turn: lower left, lower right, upper right, upper left.
pub(crate) fn corners(lo: P2, hi: P2) -> [P2; 4] {
    [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)]
}

/// The width and the middle of an image resized by its corner `k` dragged to `to`, the corner across from it staying put:
/// as wide as the drag reaches across, or as tall, whichever is more, at its aspect (width over height, `aspect`).
pub(crate) fn resized(lo: P2, hi: P2, k: usize, to: P2, aspect: f64) -> Option<(f64, P2)> {
    let c = corners(lo, hi);
    let fixed = c[(k + 2) % 4];
    let (dx, dy) = ((to.0 - fixed.0).abs(), (to.1 - fixed.1).abs());
    let width = dx.max(dy * aspect);
    if !(width.is_finite() && width > 1.0 && aspect > 0.0) {
        return None;
    }
    let height = width / aspect;
    // Toward the dragged corner from the one that stays.
    let (sx, sy) = ((c[k].0 - fixed.0).signum(), (c[k].1 - fixed.1).signum());
    Some((width, P2(fixed.0 + sx * width / 2.0, fixed.1 + sy * height / 2.0)))
}

/// Whether view `key`, a plan, a section or a sheet, shows `im`. The selection is every view's, so one selected may be another's.
fn shown_in(m: &Model, im: &PlacedImage, key: Id) -> bool {
    match im.view {
        Some(view) => m.elements.id(view) == Some(key),
        None => im.level.is_some_and(|level| m.plan_level(key).is_some_and(|l| m.elements.id(level) == Some(l))),
    }
}

/// `im` as a drag of its `grip` to `to`, a point of its view, leaves it.
fn dragged(m: &Model, im: &PlacedImage, grip: Grip, to: P2) -> Option<PlacedImage> {
    let h = im.height(m).filter(|h| *h > 0.0)?;
    match grip {
        Grip::Move(from) => Some(PlacedImage { at: im.at + (to - from), ..im.clone() }),
        Grip::Edge(side) => im.cropped(m, Some(im.crop_to(side, im.unplace(h, to))?)),
        Grip::Turn => {
            let d = to - im.at;
            if d.0.hypot(d.1) <= f64::EPSILON {
                return None;
            }
            // Its top looks to the pointer: to a degree, and square, half square and the rest without a care.
            let angle = d.1.atan2(d.0).to_degrees() - 90.0;
            let stop = (angle / STOP).round() * STOP;
            let angle = if (angle - stop).abs() <= STOPS { stop } else { angle.round() };
            Some(PlacedImage { angle: if angle <= -180.0 { angle + 360.0 } else { angle }, ..im.clone() })
        }
        Grip::Corner(k) => {
            // As it lies before it is turned.
            let half = P2(im.width / 2.0, h / 2.0);
            let (lo, hi) = (im.at - half, im.at + half);
            let (s, t) = im.unplace(h, to);
            let (width, mid) = resized(lo, hi, k, P2(lo.0 + s * im.width, hi.1 - t * h), im.width / h)?;
            Some(PlacedImage { width, at: im.place(h, ((mid.0 - lo.0) / im.width, (hi.1 - mid.1) / h)), ..im.clone() })
        }
    }
}

/// What of `im` its drag changed to `now`, for `modify`.
fn changes(id: Id, grip: Grip, now: &PlacedImage) -> Value {
    match grip {
        Grip::Move(_) => json!({"id": id, "at": now.at}),
        Grip::Turn => json!({"id": id, "angle": now.angle}),
        Grip::Corner(_) => json!({"id": id, "width": now.width, "at": now.at}),
        Grip::Edge(_) => json!({"id": id, "crop": now.crop}),
    }
}

/// Where the grips of an image whose corners are at `c` on screen stand: its corners, its edges' middles where it is large enough
/// for them, and over its top.
fn grips(c: [Pos2; 4]) -> Vec<(Grip, Pos2)> {
    let [ll, lr, ur, ul] = c;
    let mut out: Vec<(Grip, Pos2)> = c.iter().enumerate().map(|(k, q)| (Grip::Corner(k), *q)).collect();
    for (side, a, b) in [(0, ll, ul), (1, ul, ur), (2, ur, lr), (3, lr, ll)] {
        if a.distance(b) >= ROOMY {
            out.push((Grip::Edge(side), a + (b - a) * 0.5));
        }
    }
    let up = ul - ll;
    let up = if up.length() > 0.0 { up.normalized() } else { vec2(0.0, -1.0) };
    out.push((Grip::Turn, ul + (ur - ul) * 0.5 + up * OVER));
    out
}

impl BimApp {
    /// The image selected alone, with Modify, where view `key` shows it: what has grips.
    pub(crate) fn image_gripped(&self, key: Id) -> Option<(Id, &PlacedImage)> {
        let m = &self.session.model;
        match (self.selection.as_slice(), &self.tool) {
            (&[id], Tool::Modify) => match m.elements.get(id) {
                Some(Element::Image(im)) if shown_in(m, im, key) => Some((id, im)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Where the grips of the selected image are on screen, in a view at `rect`.
    pub(crate) fn image_grip_spots(&self, rect: Rect, view: &View, key: Id) -> Vec<(Grip, Pos2)> {
        let corners = self.image_gripped(key).and_then(|(_, im)| im.corners(&self.session.model));
        corners.map_or_else(Vec::new, |c| grips(c.map(|q| on_screen(rect, view, q))))
    }

    /// A drag from a grip of the selected image: held while it goes, and on release the image as it left it. `body` is the
    /// element a drag that began this frame is on, where a drag from an image moves it.
    pub(crate) fn image_grip_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, key: Id, body: Option<Id>) {
        if response.drag_started_by(PointerButton::Primary)
            && self.tool == Tool::Modify
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let near = self.image_grip_spots(rect, view, key).into_iter().find(|(_, q)| q.distance(o) <= NEAR);
            let m = &self.session.model;
            let on = body.filter(|id| matches!(m.elements.get(*id), Some(Element::Image(im)) if shown_in(m, im, key)));
            if let (Some((grip, _)), Some((id, _))) = (near, self.image_gripped(key)) {
                self.image_grip = Some((id, grip));
            } else if let Some(id) = on {
                self.selection = vec![id];
                self.image_grip = Some((id, Grip::Move(view.mm((o.x - rect.min.x, o.y - rect.min.y)))));
            }
        }
        let Some((held, grip)) = self.image_grip else { return };
        let Some((id, im)) = self.image_gripped(key).filter(|(id, _)| *id == held) else {
            self.image_grip = None;
            return;
        };
        if response.drag_stopped() {
            let to = ui.input(|i| i.pointer.latest_pos()).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
            let now = to.and_then(|to| dragged(&self.session.model, im, grip, to)).filter(|now| now != im);
            self.image_grip = None;
            if let Some(now) = now {
                self.run("modify", changes(id, grip, &now));
            }
        }
    }

    /// Every selected or hovered image washed with a light tint, over its whole page, and a selected one outlined, so its edges
    /// show: its own colours are kept (the drawing doesn't light what a picture draws, `Part::Picture`), so it still reads.
    pub(crate) fn image_frames(&self, p: &Painter, rect: Rect, view: &View, key: Id, hovered: Option<Id>) {
        let m = &self.session.model;
        let lit = self.selection.iter().map(|id| (*id, true)).chain(hovered.filter(|h| !self.selection.contains(h)).map(|h| (h, false)));
        for (id, selected) in lit {
            let Some(Element::Image(im)) = m.elements.get(id) else { continue };
            let Some(corners) = im.corners(m).filter(|_| shown_in(m, im, key)) else { continue };
            let ring = corners.map(|q| on_screen(rect, view, q)).to_vec();
            let (colour, line) = if selected { (canvas_pal().accent, 1.5) } else { (canvas_pal().hover, 0.0) };
            let stroke = if selected { Stroke::new(line, colour) } else { Stroke::NONE };
            p.add(egui::Shape::convex_polygon(ring, colour.gamma_multiply(TINT), stroke));
        }
    }

    /// The selected image's grips, and while one is dragged, the outline it would take.
    pub(crate) fn image_grip_overlay(&self, ui: &Ui, p: &Painter, rect: Rect, view: &View, key: Id) {
        let Some((id, im)) = self.image_gripped(key) else { return };
        let m = &self.session.model;
        let live = self.image_grip.filter(|(held, _)| *held == id).map(|(_, grip)| grip);
        let to = ui.input(|i| i.pointer.latest_pos()).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        let now = live.zip(to).and_then(|(grip, to)| dragged(m, im, grip, to));
        let Some(corners) = now.as_ref().unwrap_or(im).corners(m) else { return };
        let c = corners.map(|q| on_screen(rect, view, q));
        let accent = Stroke::new(1.5, pal().accent);
        if now.is_some() {
            p.add(egui::Shape::closed_line(c.to_vec(), accent));
        }
        let along = (c[1] - c[0]).normalized();
        for (grip, q) in grips(c) {
            let fill = if live == Some(grip) { pal().accent } else { canvas_pal().surface };
            match grip {
                Grip::Corner(_) | Grip::Move(_) => {
                    let r = Rect::from_center_size(q, vec2(9.0, 9.0));
                    p.rect_filled(r, 1.0, fill);
                    p.rect_stroke(r, 1.0, accent, StrokeKind::Middle);
                }
                Grip::Edge(side) => {
                    let long = if side % 2 == 0 { along.rot90() } else { along };
                    let (a, b) = (long * 7.0, long.rot90() * 2.5);
                    p.add(egui::Shape::convex_polygon(vec![q - a - b, q + a - b, q + a + b, q - a + b], fill, accent));
                }
                Grip::Turn => {
                    p.line_segment([c[3] + (c[2] - c[3]) * 0.5, q], accent);
                    p.circle(q, 5.0, fill, accent);
                }
            }
        }
    }
}

/// Where `q`, a point of `view` shown at `rect`, is on screen.
fn on_screen(rect: Rect, view: &View, q: P2) -> Pos2 {
    let (x, y) = view.px(q);
    rect.min + vec2(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{Place, paint_prim};
    use bimcraft_core::render::{Part, Prim, Rgb};
    use egui::{Color32, Pos2, Shape, pos2};

    /// What the fill `rings` of a placed PDF paints, `selected` or not: each mesh vertex's colour, and whether its triangles
    /// cover `q`.
    fn painted(rings: Vec<Vec<(f32, f32)>>, selected: bool, q: Pos2) -> (Vec<Color32>, bool) {
        let prim = Prim::Fill { rings, color: Rgb(10, 10, 10) };
        let set: std::collections::HashSet<Id> = if selected { [7].into() } else { Default::default() };
        let mut shapes = Vec::new();
        let clip = Rect::from_min_max(pos2(-100.0, -100.0), pos2(100.0, 100.0));
        paint_prim(
            &mut |s| shapes.push(s),
            clip,
            Place::at(Pos2::ZERO),
            (&prim, Some(7), Part::Picture),
            &set,
            None,
            false,
            &mut [].iter(),
        );
        let (mut colours, mut covers) = (Vec::new(), false);
        for s in shapes {
            if let Shape::Mesh(m) = s {
                colours.extend(m.vertices.iter().map(|v| v.color));
                for t in m.indices.chunks(3) {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| m.vertices[i as usize].pos);
                    let side = |p: Pos2, q1: Pos2, q2: Pos2| (q2.x - q1.x) * (p.y - q1.y) - (q2.y - q1.y) * (p.x - q1.x);
                    let (d1, d2, d3) = (side(q, a, b), side(q, b, c), side(q, c, a));
                    covers |= (d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0) || (d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0);
                }
            }
        }
        (colours, covers)
    }

    fn ring(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
        vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
    }

    /// A square with a square opening, wound the other way.
    fn frame() -> Vec<Vec<(f32, f32)>> {
        let mut inner = ring(10.0, 10.0, 20.0, 20.0);
        inner.reverse();
        vec![ring(0.0, 0.0, 30.0, 30.0), inner]
    }

    #[test]
    fn a_selected_pdfs_shapes_keep_their_colours_and_an_opening_stays_open() {
        let (plain, _) = painted(frame(), false, pos2(5.0, 15.0));
        let (lit, covers_frame) = painted(frame(), true, pos2(5.0, 15.0));
        assert!(!plain.is_empty() && lit == plain, "selected, it is drawn in its own colours (a tint goes over it)");
        assert!(covers_frame, "the frame is filled");
        assert!(!painted(frame(), true, pos2(15.0, 15.0)).1, "its opening is not");
    }

    #[test]
    fn a_pdfs_stroke_thinner_than_a_pixel_still_shades_the_pixels_it_crosses() {
        // A serif letter's bar, 0.4 px tall inside the row of pixels centred at 10.5 but short of the centre: its own triangles
        // miss every pixel, its edges' feather shades that row's, and not the next.
        let bar = || vec![ring(0.0, 10.55, 20.0, 10.95)];
        let (colours, covers) = painted(bar(), false, pos2(5.0, 10.5));
        assert!(covers, "its row shades it");
        assert!(colours.iter().any(|c| c.a() == 0) && colours.iter().any(|c| c.a() == 255), "feathered from ink to clear");
        assert!(!painted(bar(), false, pos2(5.0, 11.5)).1, "and the next row doesn't");
    }

    #[test]
    fn a_corner_dragged_resizes_about_the_one_across_keeping_the_aspect() {
        let (lo, hi) = (P2(0.0, 0.0), P2(4000.0, 2000.0));
        // The upper right corner dragged out to (8000, 3000): twice as wide, the lower left staying.
        let (w, mid) = resized(lo, hi, 2, P2(8000.0, 3000.0), 2.0).unwrap();
        assert_eq!((w, mid), (8000.0, P2(4000.0, 2000.0)));
        // Dragged up past its aspect: as tall as the drag, as wide as that makes it.
        let (w, _) = resized(lo, hi, 2, P2(4100.0, 5000.0), 2.0).unwrap();
        assert_eq!(w, 10000.0);
        // The lower left corner dragged in: the upper right stays.
        let (w, mid) = resized(lo, hi, 0, P2(2000.0, 1000.0), 2.0).unwrap();
        assert_eq!((w, mid), (2000.0, P2(3000.0, 1500.0)));
        assert!(resized(lo, hi, 0, P2(4000.0, 2000.0), 2.0).is_none(), "nothing left of it");
    }
}
