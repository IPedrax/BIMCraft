//! The pointers that are pictures of our own: the crosshair with its dot, and the craft knife. Each is drawn here, in code,
//! into a small bitmap the system takes as a real cursor (`egui::CustomCursorImage`), so it moves with the hand as the
//! arrow does and looks the same on every system. Black with a white rim, so it reads on a light or a dark view alike.

use egui::CustomCursorImage;
use std::collections::HashMap;
use std::sync::Arc;

/// Which picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Picture {
    /// A crosshair, open at the middle, with a dot at the point that clicks.
    Cross,
    /// A craft knife leaning up and to the right, the tip of its blade at the point that clicks.
    Knife,
}

/// The side of a picture, in points.
pub(crate) const SIDE: f32 = 25.0;

impl Picture {
    /// The point that clicks, in points from the picture's top left corner: the middle of a pixel at any scale.
    pub(crate) fn hotspot(self) -> [f32; 2] {
        match self {
            Picture::Cross => [12.5, 12.5],
            Picture::Knife => [3.5, 20.5],
        }
    }
}

type P = [f32; 2];
type Rgb = [u8; 3];

const BLACK: Rgb = [0, 0, 0];
const WHITE: Rgb = [255, 255, 255];
const HANDLE: Rgb = [43, 47, 55];
const COLLAR: Rgb = [154, 160, 170];

/// One thing drawn, over those before it.
enum Layer {
    /// A box, from its least corner to its greatest.
    Box(P, P, Rgb),
    Disc(P, f32, Rgb),
    /// A closed outline filled, and as far past its edges as `grow`.
    Fill(Vec<P>, f32, Rgb),
    /// A closed outline's edges alone, `half` to each side.
    Edge(Vec<P>, f32, Rgb),
}

fn to_segment(p: P, a: P, b: P) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    ((p[0] - a[0] - t * dx).powi(2) + (p[1] - a[1] - t * dy).powi(2)).sqrt()
}

fn sides(points: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
    points.iter().copied().zip(points.iter().copied().cycle().skip(1))
}

fn to_edges(p: P, points: &[P]) -> f32 {
    sides(points).map(|(a, b)| to_segment(p, a, b)).fold(f32::INFINITY, f32::min)
}

fn inside(p: P, points: &[P]) -> bool {
    let crossings =
        sides(points).filter(|(a, b)| (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
    crossings.count() % 2 == 1
}

impl Layer {
    fn covers(&self, p: P) -> Option<Rgb> {
        let (hit, colour) = match self {
            Layer::Box(a, b, c) => (p[0] >= a[0] && p[0] <= b[0] && p[1] >= a[1] && p[1] <= b[1], c),
            Layer::Disc(at, r, c) => ((p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) <= r * r, c),
            Layer::Fill(points, grow, c) => (inside(p, points) || to_edges(p, points) <= *grow, c),
            Layer::Edge(points, half, c) => (to_edges(p, points) <= *half, c),
        };
        hit.then_some(*colour)
    }
}

/// The crosshair's layers, in points: four arms that stop short of the middle and a dot there, each black on a white rim.
fn cross() -> Vec<Layer> {
    let c = 12.5;
    // Each arm from `near` to `far` of the middle, half a point to each side of its line.
    let (near, far, half, rim) = (4.5, 10.5, 0.5, 1.0);
    let arms = |grow: f32, colour: Rgb| {
        [
            Layer::Box([c - half - grow, c - far - grow], [c + half + grow, c - near + grow], colour),
            Layer::Box([c - half - grow, c + near - grow], [c + half + grow, c + far + grow], colour),
            Layer::Box([c - far - grow, c - half - grow], [c - near + grow, c + half + grow], colour),
            Layer::Box([c + near - grow, c - half - grow], [c + far + grow, c + half + grow], colour),
        ]
    };
    let mut layers: Vec<Layer> = arms(rim, WHITE).into();
    layers.push(Layer::Disc([c, c], 2.5, WHITE));
    layers.extend(arms(0.0, BLACK));
    layers.push(Layer::Disc([c, c], 1.5, BLACK));
    layers
}

/// The knife's layers, in points: its blade's tip at the hot spot, the knife leaning up and to the right from it. Along
/// the knife `t` runs from the tip; `u` is across it.
fn knife() -> Vec<Layer> {
    let k = 1.45 * std::f32::consts::FRAC_1_SQRT_2;
    // The blade's point is its back's end, one across from the knife's middle line: that is what stands on the hot spot.
    let [hx, hy] = Picture::Knife.hotspot();
    let (ox, oy) = (hx + k, hy + k);
    let at = |t: f32, u: f32| [ox + k * (t + u), oy - k * (t - u)];
    let outline = |points: &[(f32, f32)]| points.iter().map(|(t, u)| at(*t, *u)).collect::<Vec<P>>();
    // The blade: its back straight, its edge slanting to the tip.
    let blade = outline(&[(0.0, -1.0), (6.4, -1.0), (6.4, 1.3)]);
    let collar = outline(&[(6.4, -1.8), (8.8, -1.8), (8.8, 1.8), (6.4, 1.8)]);
    let handle = outline(&[(8.8, -1.25), (16.0, -1.25), (16.0, 1.25), (8.8, 1.25)]);
    let mut layers = Vec::new();
    for part in [&blade, &collar, &handle] {
        layers.push(Layer::Fill(part.clone(), 1.5, WHITE));
    }
    for (part, colour) in [(handle, HANDLE), (collar, COLLAR), (blade, WHITE)] {
        layers.push(Layer::Fill(part.clone(), 0.0, colour));
        layers.push(Layer::Edge(part, 0.5, BLACK));
    }
    // The point itself, black, so the click is on ink and not in the rim under the blade.
    layers.push(Layer::Disc([hx, hy], 0.6, BLACK));
    layers
}

/// `picture` at `scale` pixels a point: straight RGBA, its side in pixels, and its hot spot's pixel.
pub(crate) fn draw(picture: Picture, scale: f32) -> (Vec<u8>, u16, [u16; 2]) {
    let scale = if scale.is_finite() { scale.clamp(1.0, 4.0) } else { 1.0 };
    let layers = match picture {
        Picture::Cross => cross(),
        Picture::Knife => knife(),
    };
    let side = (SIDE * scale).round() as u16;
    let n = usize::from(side);
    let mut rgba = vec![0u8; n * n * 4];
    // Four by four samples a pixel: each takes the colour of the last layer over it.
    const SAMPLES: usize = 4;
    for y in 0..n {
        for x in 0..n {
            let (mut sum, mut hits) = ([0u32; 3], 0u32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let p =
                        [(x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / scale, (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / scale];
                    if let Some(c) = layers.iter().rev().find_map(|l| l.covers(p)) {
                        hits += 1;
                        for (s, v) in sum.iter_mut().zip(c) {
                            *s += u32::from(v);
                        }
                    }
                }
            }
            // Where nothing is drawn the pixel stays clear.
            let i = (y * n + x) * 4;
            for (j, s) in sum.iter().enumerate() {
                rgba[i + j] = s.checked_div(hits).unwrap_or(0) as u8;
            }
            rgba[i + 3] = (hits * 255 / (SAMPLES * SAMPLES) as u32) as u8;
        }
    }
    let [hx, hy] = picture.hotspot();
    (rgba, side, [(hx * scale).floor() as u16, (hy * scale).floor() as u16])
}

/// How many pixels a point of a cursor's picture takes on a screen of `pixels_per_point`. Windows and X11 show a cursor's
/// pixels as they are, so the picture is drawn at the screen's own scale. macOS takes the picture's size in points
/// whatever the screen, so there it is drawn once, at 1.
pub(crate) fn scale(pixels_per_point: f32) -> f32 {
    if cfg!(target_os = "macos") || !pixels_per_point.is_finite() {
        1.0
    } else {
        // Quarter steps, so a screen's odd scale does not make a picture of its own.
        ((pixels_per_point * 4.0).round() / 4.0).clamp(1.0, 4.0)
    }
}

/// The pictures drawn so far, each kept so the system is handed the same one every frame (the window knows it by its
/// address and uploads it once).
#[derive(Default)]
pub(crate) struct Pictures(HashMap<(Picture, u32), CustomCursorImage>);

impl Pictures {
    pub(crate) fn get(&mut self, picture: Picture, pixels_per_point: f32) -> CustomCursorImage {
        let scale = scale(pixels_per_point);
        let key = (picture, (scale * 4.0).round() as u32);
        self.0
            .entry(key)
            .or_insert_with(|| {
                let (rgba, side, hotspot) = draw(picture, scale);
                CustomCursorImage { rgba: Arc::from(rgba), size: [side, side], hotspot }
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(rgba: &[u8], side: u16, x: u16, y: u16) -> u8 {
        rgba[(usize::from(y) * usize::from(side) + usize::from(x)) * 4 + 3]
    }

    fn rgb(rgba: &[u8], side: u16, x: u16, y: u16) -> [u8; 3] {
        let i = (usize::from(y) * usize::from(side) + usize::from(x)) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    }

    #[test]
    fn the_crosshair_has_a_black_dot_at_its_hot_spot_and_a_gap_before_its_arms() {
        for scale in [1.0, 1.5, 2.0] {
            let (rgba, side, [hx, hy]) = draw(Picture::Cross, scale);
            assert_eq!(rgba.len(), usize::from(side) * usize::from(side) * 4);
            assert_eq!((rgb(&rgba, side, hx, hy), alpha(&rgba, side, hx, hy)), ([0, 0, 0], 255), "the dot, at {scale}");
            // Between the dot's rim, two and a half points out, and the arm's, three and a half: clear.
            let gap = ((12.5 + 3.25) * scale) as u16;
            assert_eq!(alpha(&rgba, side, gap, hy), 0, "the gap, at {scale}");
            // Eight points out, on each arm: black.
            let arm = (8.0 * scale) as u16;
            for (x, y) in [(hx + arm, hy), (hx - arm, hy), (hx, hy + arm), (hx, hy - arm)] {
                assert_eq!((rgb(&rgba, side, x, y), alpha(&rgba, side, x, y)), ([0, 0, 0], 255), "an arm, at {scale}");
            }
            // Nothing touches the picture's edge.
            for i in 0..side {
                for (x, y) in [(i, 0), (i, side - 1), (0, i), (side - 1, i)] {
                    assert_eq!(alpha(&rgba, side, x, y), 0);
                }
            }
        }
    }

    #[test]
    fn the_knife_leans_up_and_right_from_its_tip_at_the_hot_spot() {
        for scale in [1.0, 2.0] {
            let (rgba, side, [hx, hy]) = draw(Picture::Knife, scale);
            // The click lands on the blade's point, its black edge, and not in the white rim under it.
            let [r, g, b] = rgb(&rgba, side, hx, hy);
            assert!(alpha(&rgba, side, hx, hy) == 255 && r < 128 && g < 128 && b < 128, "the tip, at {scale}: {r} {g} {b}");
            // Along the knife, up and to the right: the handle, dark. Across from it, nothing.
            let along = (13.0 * scale) as u16;
            // The knife's middle line runs a point below and right of its back, which starts at the tip.
            let mid = scale as u16;
            assert_eq!(rgb(&rgba, side, hx + along + mid, hy - along + mid), HANDLE, "the handle, at {scale}");
            assert_eq!(alpha(&rgba, side, hx + along, hy), 0, "below the handle, at {scale}");
            assert_eq!(alpha(&rgba, side, hx, hy - along), 0, "left of the handle, at {scale}");
            for i in 0..side {
                for (x, y) in [(i, 0), (i, side - 1), (0, i), (side - 1, i)] {
                    assert_eq!(alpha(&rgba, side, x, y), 0, "clear of the edge, at {scale}");
                }
            }
        }
    }

    #[test]
    fn a_picture_is_drawn_once_and_handed_over_as_the_same_one() {
        let mut pictures = Pictures::default();
        let (a, b) = (pictures.get(Picture::Cross, 1.0), pictures.get(Picture::Cross, 1.0));
        assert!(Arc::ptr_eq(&a.rgba, &b.rgba));
        assert!(!Arc::ptr_eq(&a.rgba, &pictures.get(Picture::Knife, 1.0).rgba));
    }
}
