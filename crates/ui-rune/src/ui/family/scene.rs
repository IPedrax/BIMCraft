//! The document's {3D} canvas (slice 3), as the project's 3D view's is made (`ui/view3d.rs`): the software picture the document's `Orbit`
//! had made of the staged family, moved through Rune's live offset and scale while the camera pans or zooms and the next is made, and over
//! it, through the camera the picture was taken with, the reference plane or line selected and the insertion point. The wheel zooms about
//! the pointer, the middle button pans, Shift with it orbits; the primary button orbits too (nothing in {3D} is boxed), and a click
//! selects the part under it. The parts selected and under the pointer are tinted in the picture itself.

use bimcraft_core::render::{PAPER, Rgb};
use bimcraft_core::view3d::{Camera, P3};
use rune::tok::{Theme, type_};
use rune::{Color, El, LineCap, Phase, PointerButton, Shape, canvas as shapes, el, text};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::scene::{Mark, origin};
use crate::family::select::How;
use crate::lang::t;
use crate::paint::{self, Palette, rgb8};

/// The insertion point's ring and cross, in points, as the plans and elevations draw them; its tripod's axes.
const RING: f32 = 5.0;
const CROSS: f32 = 11.0;
const TRIPOD: f32 = 26.0;

fn ink() -> Color {
    rgb8(200, 30, 90)
}

fn ring(c: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
    (0..16)
        .map(|k| {
            let a = std::f32::consts::TAU * (k as f32) / 16.0;
            [c[0] + radius * a.cos(), c[1] + radius * a.sin()]
        })
        .collect()
}

/// The insertion point at `c` in a plan or an elevation: a ring with a cross through it.
pub(super) fn origin_ring(c: [f32; 2]) -> Shape {
    let mut shape = Shape::new().stroke_with(ring(c, RING), true, 1.6, LineCap::Butt, ink());
    for d in [[CROSS, 0.0], [0.0, CROSS]] {
        shape = shape.stroke_with(vec![[c[0] - d[0], c[1] - d[1]], [c[0] + d[0], c[1] + d[1]]], false, 1.6, LineCap::Butt, ink());
    }
    shape
}

/// The point of the model `p` as `cam` shows it, in points; none for a point that is no number.
fn at(cam: &Camera, p: P3) -> Option<[f32; 2]> {
    let (x, y, _) = cam.project(p);
    (x.is_finite() && y.is_finite()).then_some([x as f32, y as f32])
}

/// The insertion point `p` in {3D}, as a point in space: three short axes along the family's x, y and z (red, green, blue), so the view's
/// turn shows in them.
fn tripod(mut shape: Shape, cam: &Camera, p: P3) -> Shape {
    let Some(c) = at(cam, p) else { return shape };
    let step = |k: usize, mm: f64| at(cam, std::array::from_fn(|i| p[i] + if i == k { mm } else { 0.0 }));
    // Millimetres to points about the point: the longest axis of a metre, on screen.
    let metre = (0..3).filter_map(|k| step(k, 1000.0)).map(|q| (q[0] - c[0]).hypot(q[1] - c[1])).fold(0.0f32, f32::max);
    if metre > 1e-3 {
        let mm = f64::from(TRIPOD / metre) * 1000.0;
        for (k, color) in [rgb8(220, 60, 60), rgb8(60, 170, 60), rgb8(60, 100, 230)].into_iter().enumerate() {
            if let Some(q) = step(k, mm) {
                shape = shape.stroke_with(vec![c, q], false, 2.0, LineCap::Butt, color);
            }
        }
    }
    shape.stroke_with(ring(c, 2.5), true, 2.0, LineCap::Butt, ink())
}

/// What is laid over the picture, through the camera it was taken with.
fn overlay(doc: &FamilyDoc, pal: &Palette) -> Shape {
    let (Some(cam), Some(staged)) = (doc.scene.camera(), doc.scene.staged.as_ref()) else { return Shape::new() };
    let mut shape = Shape::new();
    for mark in doc.scene.marks(&doc.selection) {
        match mark {
            Mark::Patch(corners) => {
                let corners: Vec<[f32; 2]> = corners.iter().filter_map(|c| at(&cam, *c)).collect();
                if corners.len() == 4 {
                    shape = shape.fill(corners.clone(), pal.accent_fill).stroke_with(corners, true, 2.0, LineCap::Butt, pal.accent);
                }
            }
            Mark::Strip(a, b) => {
                if let (Some(a), Some(b)) = (at(&cam, a), at(&cam, b)) {
                    shape = shape.stroke_with(vec![a, b], false, 3.0, LineCap::Butt, pal.accent);
                }
            }
        }
    }
    // The selected form's handles (slice 7), over the marks and under the tripod.
    let shape = super::handles::scene_shape(doc, &cam, shape);
    match origin(&staged.family) {
        Some(p) => tripod(shape, &cam, p),
        None => shape,
    }
}

fn layer(key: &'static str, shape: Shape) -> El {
    shapes(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

pub fn canvas(doc: &FamilyDoc, _th: &Theme) -> El {
    let pal = Palette::dark();
    let o = &doc.scene.orbit;
    let picture = el().key("family3d-picture").inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels(&o.pixels);
    // The picture and what is laid over it move together while the camera pans or zooms.
    let world = el()
        .key("family3d-world")
        .inert()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .live_offset(&o.live_offset)
        .live_scale(&o.live_scale)
        .child(picture)
        .child(layer("family3d-marks", overlay(doc, &pal)));
    let note = match (&doc.scene.error, &o.error, &o.frame) {
        (Some(why), _, _) | (None, Some(why), _) => Some(why.clone()),
        (None, None, None) => Some(t("Making the view...").to_string()),
        _ => None,
    };
    el().key("family3d")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(paint::ink(PAPER, false))
        .clip_soft(0.0)
        .on_layout(|s: &mut App, r| s.family_scene_resize(r[2], r[3]))
        .on_pointer_move_local(|s: &mut App, e, _| s.family_scene_hover(e.x, e.y))
        .on_hover_change(|s: &mut App, over, _| {
            if !over {
                s.family_scene_leave();
            }
        })
        .on_wheel(|s: &mut App, e, _| {
            s.family_scene_zoom(e.x, e.y, f64::from((e.dy * 0.002).exp()));
            true
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(|s: &mut App, d, tx| {
            let (from, to) = ((d.start_x, d.start_y), (d.x, d.y));
            // A handle pressed in {3D} is held, and the camera leaves it (slice 7).
            let held = !matches!(tx.button(), PointerButton::Middle)
                && s.family_scene_gesture(super::handles::gesture(d.phase, d.cancelled()), from, to);
            if held {
                return;
            }
            match (tx.button(), d.phase) {
                (PointerButton::Middle, Phase::Down) => s.family_scene_grab(from, tx.mods().shift),
                (PointerButton::Middle, Phase::Move) => s.family_scene_drag(d.dx, d.dy, false),
                (PointerButton::Middle, Phase::Up) => s.family_scene_release(),
                // The primary button orbits about the point under it, and a press that hardly moved is a click.
                (_, Phase::Down) => s.family_scene_grab(from, true),
                (_, Phase::Move) => s.family_scene_drag(d.dx, d.dy, true),
                (_, Phase::Up) if d.cancelled() => s.family_scene_release(),
                (_, Phase::Up) => {
                    s.family_scene_release();
                    let m = tx.mods();
                    s.family_scene_click(from, to, How::of(m.shift, m.cmd));
                }
            }
        })
        .child(world)
        .children(note.map(|n| {
            text(n).key("family3d-note").font(type_::BODY).color(paint::ink(Rgb(70, 70, 70), false)).inert().pin(
                Some(12.0),
                Some(12.0),
                None,
                None,
            )
        }))
}

#[cfg(test)]
mod tests;
