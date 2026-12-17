//! What the Coordinates dialogs draw, as Rune shapes made from numbers (so they are tested with no window): the dial of project north and
//! true north, and the offline world map (Natural Earth's coastlines and borders on a plain latitude and longitude grid, every location a
//! pin, the latitude and longitude typed a cross). egui draws the same two in `coordinates.rs`.

use bimcraft_core::world;
use rune::{Color, LineCap, Shape};

use crate::paint::{rgb8, rgba8};

/// The least and the most a map is zoomed, as multiples of the zoom that fits the world in its width.
pub const ZOOM_OUT: f32 = 1.0;
pub const ZOOM_IN: f32 = 400.0;

/// The colours of a drawing, in a dark or a light window.
struct Ink {
    sea: Color,
    grid: Color,
    land: Color,
    border: Color,
    muted: Color,
    accent: Color,
    typed: Color,
}

fn ink(dark: bool) -> Ink {
    if dark {
        Ink {
            sea: rgb8(30, 38, 48),
            grid: rgba8(255, 255, 255, 45),
            land: rgb8(150, 160, 170),
            border: rgba8(255, 255, 255, 70),
            muted: rgb8(150, 160, 170),
            accent: rgb8(255, 170, 40),
            typed: rgb8(255, 90, 90),
        }
    } else {
        Ink {
            sea: rgb8(238, 244, 250),
            grid: rgba8(0, 0, 0, 40),
            land: rgb8(90, 100, 110),
            border: rgba8(0, 0, 0, 70),
            muted: rgb8(110, 120, 130),
            accent: rgb8(215, 120, 0),
            typed: rgb8(200, 40, 40),
        }
    }
}

/// A circle of `radius` about `c`, as the points of a polygon.
fn ring(c: (f32, f32), radius: f32) -> Vec<[f32; 2]> {
    (0..32)
        .map(|k| {
            let a = k as f32 * std::f32::consts::TAU / 32.0;
            [c.0 + radius * a.cos(), c.1 + radius * a.sin()]
        })
        .collect()
}

/// The dial: project north straight up, true north an arrow turned `angle` degrees clockwise from it (east positive), in a square of
/// `size` points. An angle that is no number is zero.
pub fn dial(angle: f64, size: f32, dark: bool) -> Shape {
    let look = ink(dark);
    let c = (size / 2.0, size / 2.0);
    let radius = size / 2.0 - 12.0;
    let mut shape = Shape::new().fill(ring(c, radius), look.sea).stroke_with(ring(c, radius), true, 1.0, LineCap::Butt, look.grid);
    // A tick each thirty degrees, the four quarters longer.
    for k in 0..12 {
        let a = (k as f32 * 30.0).to_radians();
        let (s, co) = a.sin_cos();
        let inner = if k % 3 == 0 { radius - 5.0 } else { radius - 3.0 };
        shape = shape.line([c.0 + s * inner, c.1 - co * inner], [c.0 + s * radius, c.1 - co * radius], 1.0, LineCap::Butt, look.muted);
    }
    // Project north: up the sheet, a notch past the ring, with a small head.
    shape = shape.line([c.0, c.1], [c.0, c.1 - (radius + 6.0)], 1.0, LineCap::Butt, look.muted);
    shape = shape.fill(vec![[c.0, c.1 - (radius + 7.0)], [c.0 + 3.0, c.1 - (radius + 2.0)], [c.0 - 3.0, c.1 - (radius + 2.0)]], look.muted);
    // True north: an arrow in the accent.
    let degrees = if angle.is_finite() { angle } else { 0.0 };
    let (s, co) = (degrees.to_radians() as f32).sin_cos();
    let dir = (s, -co);
    let side = (-dir.1, dir.0);
    let tip = (c.0 + dir.0 * radius, c.1 + dir.1 * radius);
    shape = shape.line([c.0 - dir.0 * radius * 0.35, c.1 - dir.1 * radius * 0.35], [tip.0, tip.1], 2.0, LineCap::Butt, look.accent);
    let back = (tip.0 - dir.0 * 7.0, tip.1 - dir.1 * 7.0);
    shape.fill(
        vec![
            [tip.0 + dir.0 * 2.0, tip.1 + dir.1 * 2.0],
            [back.0 + side.0 * 4.0, back.1 + side.1 * 4.0],
            [back.0 - side.0 * 4.0, back.1 - side.1 * 4.0],
        ],
        look.accent,
    )
}

/// Where the map looks: the longitude and latitude at the middle of a canvas of `size` points, and how many points a degree is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub at: (f32, f32),
    pub zoom: f32,
    pub size: (f32, f32),
}

impl View {
    /// The zoom that shows the whole world across the width.
    pub fn fit(size: (f32, f32)) -> f32 {
        size.0 / 360.0
    }

    /// Where a longitude and a latitude fall on the canvas.
    pub fn to_px(&self, (lon, lat): (f32, f32)) -> (f32, f32) {
        (self.size.0 / 2.0 + (lon - self.at.0) * self.zoom, self.size.1 / 2.0 - (lat - self.at.1) * self.zoom)
    }

    /// The longitude and latitude a point of the canvas stands on.
    pub fn from_px(&self, x: f32, y: f32) -> (f32, f32) {
        (self.at.0 + (x - self.size.0 / 2.0) / self.zoom, self.at.1 - (y - self.size.1 / 2.0) / self.zoom)
    }

    /// Zoomed by `factor` about the point `(x, y)` of the canvas, which stays where it is: within what the map may be zoomed.
    pub fn zoomed(&self, x: f32, y: f32, factor: f32) -> View {
        if !(x.is_finite() && y.is_finite() && factor.is_finite() && factor > 0.0) {
            return *self;
        }
        let fit = View::fit(self.size);
        let zoom = (self.zoom * factor).clamp(fit * ZOOM_OUT, fit * ZOOM_IN);
        let under = self.from_px(x, y);
        let at = (under.0 - (x - self.size.0 / 2.0) / zoom, under.1 + (y - self.size.1 / 2.0) / zoom);
        View { at: (at.0.clamp(-180.0, 180.0), at.1.clamp(-90.0, 90.0)), zoom, size: self.size }
    }

    /// Moved so that what lay at `from` (the longitude and latitude the middle was at when the press began) is shifted by the pointer's
    /// travel `dx`, `dy`, points.
    pub fn panned(&self, from: (f32, f32), dx: f32, dy: f32) -> View {
        if !(dx.is_finite() && dy.is_finite()) {
            return *self;
        }
        let at = (from.0 - dx / self.zoom, from.1 + dy / self.zoom);
        View { at: (at.0.clamp(-180.0, 180.0), at.1.clamp(-90.0, 90.0)), ..*self }
    }
}

/// A place on the map: a location, the active one in the accent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub at: (f32, f32),
    pub active: bool,
}

/// Whether the box of `pts` reaches a canvas of `size`; a line with a point that is no number never does.
fn reaches(pts: &[(f32, f32)], size: (f32, f32)) -> bool {
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for &(x, y) in pts {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        (lo, hi) = ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)));
    }
    !pts.is_empty() && hi.0 >= 0.0 && hi.1 >= 0.0 && lo.0 <= size.0 && lo.1 <= size.1
}

fn points(pts: &[(f32, f32)]) -> Vec<[f32; 2]> {
    pts.iter().map(|&(x, y)| [x, y]).collect()
}

/// The world map as `view` looks at it: the sea, a graticule every thirty degrees, the land's rings and the borders that reach the canvas,
/// the pins, and a cross where the latitude and longitude typed are.
pub fn world_map(view: &View, pins: &[Pin], typed: Option<(f32, f32)>, dark: bool) -> Shape {
    let look = ink(dark);
    let (w, h) = view.size;
    let mut shape = Shape::new().fill(vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]], look.sea);
    for k in -6..=6 {
        let deg = k as f32 * 30.0;
        let x = view.to_px((deg, 0.0)).0;
        if (0.0..=w).contains(&x) {
            shape = shape.line([x, 0.0], [x, h], if k == 0 { 1.0 } else { 0.5 }, LineCap::Butt, look.grid);
        }
        if deg.abs() <= 90.0 {
            let y = view.to_px((0.0, deg)).1;
            if (0.0..=h).contains(&y) {
                shape = shape.line([0.0, y], [w, y], if k == 0 { 1.0 } else { 0.5 }, LineCap::Butt, look.grid);
            }
        }
    }
    for line in world::lines() {
        let pts: Vec<(f32, f32)> = line.points.iter().map(|q| view.to_px(*q)).collect();
        if !reaches(&pts, view.size) {
            continue;
        }
        shape = if line.land {
            shape.stroke_with(points(&pts), true, 1.1, LineCap::Butt, look.land)
        } else {
            shape.stroke_with(points(&pts), false, 0.6, LineCap::Butt, look.border)
        };
    }
    for pin in pins {
        let c = view.to_px(pin.at);
        if c.0.is_finite() && c.1.is_finite() && (0.0..=w).contains(&c.0) && (0.0..=h).contains(&c.1) {
            shape = shape.fill(ring(c, 5.5), if pin.active { look.accent } else { look.muted });
        }
    }
    if let Some(at) = typed {
        let c = view.to_px(at);
        if c.0.is_finite() && c.1.is_finite() && (0.0..=w).contains(&c.0) && (0.0..=h).contains(&c.1) {
            shape = shape.line([c.0 - 6.0, c.1], [c.0 + 6.0, c.1], 1.5, LineCap::Butt, look.typed);
            shape = shape.line([c.0, c.1 - 6.0], [c.0, c.1 + 6.0], 1.5, LineCap::Butt, look.typed);
        }
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f32, f32) = (560.0, 300.0);

    fn whole() -> View {
        View { at: (0.0, 0.0), zoom: View::fit(SIZE), size: SIZE }
    }

    #[test]
    fn a_point_of_the_map_goes_to_the_canvas_and_back() {
        let v = View { at: (13.4, 52.5), zoom: 40.0, size: SIZE };
        let px = v.to_px((13.4, 52.5));
        assert_eq!(px, (280.0, 150.0), "what the map is looking at is its middle");
        let back = v.from_px(px.0 + 40.0, px.1 - 40.0);
        assert!(
            (back.0 - 14.4).abs() < 1e-4 && (back.1 - 53.5).abs() < 1e-4,
            "{back:?}: a degree east and north is a zoom to the right and up"
        );
    }

    #[test]
    fn a_wheel_zooms_about_the_cursor_within_what_the_map_may_be_zoomed_and_a_drag_moves_it() {
        let v = whole();
        let under = v.from_px(400.0, 80.0);
        let z = v.zoomed(400.0, 80.0, 4.0);
        let after = z.from_px(400.0, 80.0);
        assert!(
            (after.0 - under.0).abs() < 1e-3 && (after.1 - under.1).abs() < 1e-3,
            "{under:?} then {after:?}: the place under the cursor stays under it"
        );
        assert!((z.zoom - v.zoom * 4.0).abs() < 1e-4);
        assert_eq!(v.zoomed(1.0, 1.0, 0.0001).zoom, v.zoom, "never out past the whole world");
        assert!(v.zoomed(1.0, 1.0, 1e12).zoom <= v.zoom * ZOOM_IN + 1e-3, "nor in past the street");
        assert_eq!(v.zoomed(f32::NAN, 1.0, 2.0), v, "a point that is no number changes nothing");
        assert_eq!(v.zoomed(1.0, 1.0, f32::INFINITY), v);

        let moved = z.panned(z.at, 56.0, -30.0);
        assert!(
            moved.at.0 < z.at.0 && moved.at.1 < z.at.1 + 100.0 && (moved.at.0 - (z.at.0 - 56.0 / z.zoom)).abs() < 1e-4,
            "dragged right shows what is west"
        );
        let far = z.panned(z.at, 1e9, -1e9);
        assert!((-180.0..=180.0).contains(&far.at.0) && (-90.0..=90.0).contains(&far.at.1), "the map stays on the globe");
        assert_eq!(z.panned(z.at, f32::NAN, 0.0), z);
    }

    #[test]
    fn the_map_the_dial_and_their_marks_are_drawn_and_what_is_off_the_canvas_or_no_number_is_left_out() {
        for dark in [false, true] {
            let sea = world_map(&View { at: (0.0, 0.0), zoom: 1e-9, size: SIZE }, &[], None, dark);
            let world = world_map(&whole(), &[], None, dark);
            assert!(world != Shape::new() && world != sea, "the coastlines are drawn when they are on the canvas");
            let pin = |at| world_map(&whole(), &[Pin { at, active: true }], None, dark);
            assert!(pin((10.0, 10.0)) != world, "a pin on the map is drawn");
            assert_eq!(pin((f32::NAN, 0.0)), world, "one that is no place is not");
            let cross = world_map(&whole(), &[], Some((10.0, 10.0)), dark);
            assert!(cross != world, "the typed latitude and longitude are a cross");
            assert_eq!(world_map(&whole(), &[], Some((f32::NAN, 1.0)), dark), world);
            assert!(dial(30.0, 76.0, dark) != dial(-30.0, 76.0, dark), "true north points where the angle says");
            assert_eq!(dial(f64::NAN, 76.0, dark), dial(0.0, 76.0, dark), "an angle that is no number is zero");
        }
    }
}
