//! The family window's handles, drawn (slice 7): the shape handles of the form selected in a plan or an elevation (an arrow at each edge's
//! middle, blue where it can be dragged, grey where it can't), pivots (a ring with a cross, the swing's range, the rotate grip), a reference
//! line's end grips, the handle held following the pointer with what the drag would make said beside it, the Pivot tools' buttons, and the
//! arrows in {3D}. What each is and where is `family::handles`'s (`Shown`); this only draws it.

use bimcraft_core::geom::P2;
use bimcraft_core::view3d::Camera;
use rune::tok::type_;
use rune::{Color, El, LineCap, Phase, Shape, canvas as shapes, text};

use crate::family::FamilyDoc;
use crate::family::dims::geom::{V, polar, v};
use crate::family::handles::h3d::{self, ARROW};
use crate::family::handles::{Gesture, Grip, What};
use crate::paint::{Palette, dashes, rgb8};

fn muted() -> Color {
    rgb8(120, 120, 120)
}

fn rim() -> Color {
    rgb8(25, 25, 25)
}

fn poly(shape: Shape, pts: &[V], closed: bool, width: f32, color: Color) -> Shape {
    shape.stroke_with(pts.iter().map(|p| [p.x, p.y]).collect::<Vec<[f32; 2]>>(), closed, width, LineCap::Butt, color)
}

fn fill(shape: Shape, pts: &[V], color: Color) -> Shape {
    shape.fill(pts.iter().map(|p| [p.x, p.y]).collect::<Vec<[f32; 2]>>(), color)
}

fn ring(c: V, radius: f32) -> Vec<V> {
    (0..16).map(|k| polar(c, radius, std::f32::consts::TAU * k as f32 / 16.0)).collect()
}

/// A handle's arrow at `centre` pointing `way` (on screen, a unit): blue where it can be dragged, grey where it can't, larger when lit, over
/// a rim of the canvas's opposite so it reads over a shaded form as over paper.
pub fn arrow(shape: Shape, centre: V, way: V, free: bool, lit: bool, pal: &Palette) -> Shape {
    let k = if lit { 1.4 } else { 1.0 };
    let side = v(-way.y, way.x);
    let tip = |grow: f32| {
        let back = centre - way * grow;
        [centre + way * (ARROW * k + grow * 1.6), back + side * (7.0 * k + grow * 1.6), back - side * (7.0 * k + grow * 1.6)]
    };
    let colour = match (free, lit) {
        (true, true) => pal.hover,
        (true, false) => pal.window,
        (false, _) => muted(),
    };
    let shape = fill(shape, &tip(1.5), rim());
    fill(shape, &tip(0.0), colour)
}

fn layer(key: &'static str, shape: Shape) -> El {
    shapes(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// What the handle held says beside the pointer.
pub fn reading(doc: &FamilyDoc) -> Option<El> {
    let held = doc.handles.held.as_ref()?;
    let said = held.reading.clone()?;
    Some(text(said).key("family-handle-reading").font(type_::LABEL).color(rgb8(30, 30, 30)).inert().pin(
        Some(held.now.x + 16.0),
        Some(held.now.y - 22.0),
        None,
        None,
    ))
}

/// What the handles lay over the plan or elevation shown.
pub fn overlay(doc: &FamilyDoc) -> Vec<El> {
    let Some(made) = doc.views.current().filter(|_| !doc.scene.on) else { return Vec::new() };
    let pal = Palette::dark();
    let screen = |q: P2| {
        let (x, y) = made.lines.view.px(q);
        v(x, y)
    };
    let shown = &doc.handles.shown;
    let held = doc.handles.held.as_ref();
    let mut shape = Shape::new();
    for h in &shown.shape {
        let at = screen(h.at);
        // The way out on screen: the family's way, a metre on, seen through the view.
        let p = made.staged.from_view(made.which, h.at);
        let far = screen(made.staged.to_view(made.which, std::array::from_fn(|k| p[k] + h.way[k] * 1000.0)));
        let per_metre = far - at;
        let way = per_metre.normalized();
        if !way.is_finite() || way.length_sq() == 0.0 {
            continue;
        }
        let mine = held.is_some_and(|x| matches!(&x.what, What::Edge(e) if e.line == h.line));
        // A handle held follows the pointer along its way.
        let moved = held.filter(|_| mine).map_or(0.0, |x| x.d);
        let at = at + per_metre * (moved / 1000.0) as f32;
        shape = arrow(shape, at, way, h.blocked.is_none(), mine, &pal);
    }
    for m in &shown.pivots {
        let c = screen(m.centre);
        if m.range.len() > 1 {
            let pts: Vec<(f32, f32)> = m.range.iter().map(|p| screen(*p).tuple()).collect();
            for run in dashes(&pts, false, &[6.0, 4.0]) {
                let run: Vec<V> = run.iter().map(|(x, y)| v(*x, *y)).collect();
                shape = poly(shape, &run, false, 1.0, pal.accent);
            }
        }
        shape = poly(shape, &ring(c, 5.5), true, 1.2, pal.accent);
        shape = poly(shape, &[c - v(7.5, 0.0), c + v(7.5, 0.0)], false, 1.2, pal.accent);
        shape = poly(shape, &[c - v(0.0, 7.5), c + v(0.0, 7.5)], false, 1.2, pal.accent);
    }
    for (grip, at) in &shown.grips {
        let turning = held.is_some_and(|x| matches!(&x.what, What::Grip(g) if g == grip));
        let at = if turning { held.map_or(*at, |x| x.now) } else { *at };
        match grip {
            Grip::Rotate(_) => {
                shape = fill(shape, &ring(at, 6.0), pal.accent);
                shape = poly(shape, &ring(at, 6.0), true, 1.5, rgb8(255, 255, 255));
            }
            Grip::End(..) => {
                let square = [at + v(-4.0, -4.0), at + v(4.0, -4.0), at + v(4.0, 4.0), at + v(-4.0, 4.0)];
                shape = fill(shape, &square, pal.accent);
                shape = poly(shape, &square, true, 1.2, rgb8(255, 255, 255));
            }
        }
    }
    vec![layer("family-handles", shape)]
}

/// The primary button's phase as the app's handlers take it.
pub fn gesture(phase: Phase, cancelled: bool) -> Gesture {
    match phase {
        Phase::Down => Gesture::Down,
        Phase::Move => Gesture::Move,
        Phase::Up if cancelled => Gesture::Cancel,
        Phase::Up => Gesture::Up,
    }
}

/// The handles in {3D}, drawn over `shape` through `cam` (the camera the picture on screen was taken with): the arrows the view sees side-on,
/// the one held following the pointer along its arrow.
pub fn scene_shape(doc: &FamilyDoc, cam: &Camera, mut shape: Shape) -> Shape {
    let pal = Palette::dark();
    let project = |q: [f64; 3]| {
        let (x, y, _) = cam.project(q);
        (x.is_finite() && y.is_finite()).then(|| v(x as f32, y as f32))
    };
    let held = doc.handles.held.as_ref();
    for (at, per_mm, h) in h3d::on_screen(doc.handles.shown.three.clone(), &project, cam) {
        let way = per_mm.normalized();
        let mine = held.is_some_and(|x| match (&x.what, &h.grab) {
            (What::Edge(a), h3d::Grab::Edge(b)) => a.line == b.line,
            (What::End(a), h3d::Grab::End(b)) => a == b,
            _ => false,
        });
        let at = if mine { held.map_or(at, |x| x.from + x.per_mm * x.d as f32) } else { at };
        shape = arrow(shape, at, way, h.blocked.is_none(), mine, &pal);
    }
    shape
}
