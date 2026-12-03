//! The modelling view of an adaptive family's document, drawn (slice 9; egui's `adaptive_view.rs`, `draw`): a 3D view as Revit's of a
//! family, over a grey ground lighter towards the bottom, with Ref. Level a dash-dot outline, the reference planes dashed green, the forms
//! light grey shaded by how squarely they face a light, with their edges where their faces fold, the lines, and the points (a placement
//! point filled and numbered in blue, a shape handle a filled square, a reference point a ring) with their three planes and axes when
//! Show Reference Planes says so; the selection in the accent, what the pointer is over in the hover colour, the gizmo of the point
//! selected, the box being dragged. Everything is laid over the canvas as Rune shapes through the camera the modeller holds (nothing is
//! a picture), so no thread is needed: the evaluation is the document's (`FamilyDoc::refresh_adaptive`). The three rows of buttons over it
//! are the tools, the work plane and the Test Placement (egui's ribbon panels and Options Bar; slice 4's tabs will take their place).
//!
//! Not here from egui: the ViewCube (a face clicked looks from that side), Temporary Hide/Isolate of an adaptive family's elements, and
//! the project's Properties of a point (slice 4).

use bimcraft_core::adaptive::{Evaluated, Plane, Show, WorkPlane, gizmo_end};
use bimcraft_core::family::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, PlaneRef, REF_LEVEL};
use bimcraft_core::render::{PAPER, Rgb};
use bimcraft_core::view3d::{Camera, P3};
use rune::tok::{Theme, type_};
use rune::{Color, El, LineCap, Phase, PointerButton, Shape, Tx, canvas as shapes, col, el, row, text};
use rune_kit::{Kit, TextInput};

use super::window::{HEIGHT, button};
use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::adaptive::{ARROW, Draw, PLANE_REACH, Seen, extent, movable, room, selected, shown_at, work_planes};
use crate::lang::t;
use crate::paint::{self, Palette, rgb8};

/// The colours of the selection and the hover, as bytes, which a shaded form is tinted from.
const ACCENT: (u8, u8, u8) = (255, 170, 40);
const HOVER: (u8, u8, u8) = (120, 200, 255);
/// How long, points, an arrow's head is.
const HEAD: f32 = 7.0;

fn ink() -> Color {
    rgb8(30, 30, 30)
}

fn blue() -> Color {
    rgb8(86, 170, 226)
}

fn green() -> Color {
    rgb8(20, 140, 40)
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Where model point `p` shows through `cam`, as a shape's point; none for a point that is no number.
fn at(cam: &Camera, p: P3) -> Option<[f32; 2]> {
    shown_at(cam, p).map(|(x, y)| [x, y])
}

fn ring(c: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
    (0..16)
        .map(|k| {
            let a = std::f32::consts::TAU * (k as f32) / 16.0;
            [c[0] + radius * a.cos(), c[1] + radius * a.sin()]
        })
        .collect()
}

fn layer(key: &'static str, shape: Shape) -> El {
    shapes(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// A word laid over the canvas at `x`, `y`, points from its top left.
fn label(key: String, words: String, x: f32, y: f32, color: Color) -> Option<El> {
    (x.is_finite() && y.is_finite()).then(|| text(words).key(key).font(type_::LABEL).color(color).inert().pin(Some(x), Some(y), None, None))
}

/// A run of `points` drawn dashed: `pattern` its lengths on, off, on, off, again and again.
fn dashed(mut shape: Shape, points: &[[f32; 2]], closed: bool, pattern: &[f32], width: f32, color: Color) -> Shape {
    let pts: Vec<(f32, f32)> = points.iter().map(|p| (p[0], p[1])).collect();
    for run in paint::dashes(&pts, closed, pattern) {
        shape = shape.stroke_with(run.iter().map(|&(x, y)| [x, y]).collect::<Vec<_>>(), false, width, LineCap::Butt, color);
    }
    shape
}

/// An arrow from `from` to `to`, with a head.
fn arrow(shape: Shape, from: [f32; 2], to: [f32; 2], width: f32, color: Color) -> Shape {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dy);
    let shape = shape.stroke_with(vec![from, to], false, width, LineCap::Butt, color);
    let long = len > 1e-3;
    if !long {
        return shape;
    }
    let (ux, uy) = (dx / len, dy / len);
    let head = HEAD.min(len);
    let base = [to[0] - ux * head, to[1] - uy * head];
    let (px, py) = (-uy * head * 0.45, ux * head * 0.45);
    shape.fill(vec![to, [base[0] + px, base[1] + py], [base[0] - px, base[1] - py]], color)
}

/// The ground, as Revit's 3D view of a family has it: grey, lighter towards the bottom.
fn ground(w: f32, h: f32) -> Shape {
    const BANDS: u32 = 24;
    let mut shape = Shape::new();
    for i in 0..BANDS {
        let (t0, t1) = (i as f32 / BANDS as f32, (i + 1) as f32 / BANDS as f32);
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * (t0 + t1) / 2.0).round().clamp(0.0, 255.0) as u8;
        shape = shape.rect([0.0, h * t0, w, h * (t1 - t0) + 0.5], rgb8(mix(150, 206), mix(152, 207), mix(155, 209)));
    }
    shape
}

/// The work plane Point Element and Line draw on, when Work Plane > Show shows it: a blue tint over it and a grid on it, a line each metre
/// over what the family takes up there.
fn work_plane(cam: &Camera, seen: &Seen, show: bool, plane: &WorkPlane) -> Shape {
    if !show {
        return Shape::new();
    }
    let r = &seen.eval;
    let (lo, hi) = extent(r).unwrap_or(([-1000.; 3], [1000.; 3]));
    let Some(frame) = plane.frame(r, seen.basis.planes()) else { return Shape::new() };
    let corners: Vec<P3> =
        (0..8).map(|k| frame.inverse_point([[lo, hi][k & 1][0], [lo, hi][(k >> 1) & 1][1], [lo, hi][k >> 2][2]])).collect();
    let span = |i: usize| {
        (corners.iter().map(|c| c[i]).fold(f64::INFINITY, f64::min), corners.iter().map(|c| c[i]).fold(f64::NEG_INFINITY, f64::max))
    };
    let ((u0, u1), (v0, v1)) = (span(0), span(1));
    let step = 1000.0_f64;
    let (x0, x1) = ((u0 / step).floor() - 1., (u1 / step).ceil() + 1.);
    let (y0, y1) = ((v0 / step).floor() - 1., (v1 / step).ceil() + 1.);
    // A plane that reaches too far, or no number, draws no grid.
    let reaches = (x1 - x0) < 200. && (y1 - y0) < 200.;
    if !reaches {
        return Shape::new();
    }
    let on = |u: f64, v: f64| at(cam, frame.point([u * step, v * step, 0.]));
    let quad: Vec<[f32; 2]> = [on(x0, y0), on(x1, y0), on(x1, y1), on(x0, y1)].into_iter().flatten().collect();
    let mut shape = Shape::new();
    if quad.len() == 4 {
        shape = shape.fill(quad.clone(), paint::rgba8(86, 170, 226, 31)).stroke_with(quad, true, 1.0, LineCap::Butt, blue());
    }
    let grid = paint::rgba8(86, 170, 226, 115);
    let mut x = x0;
    while x <= x1 {
        if let (Some(a), Some(b)) = (on(x, y0), on(x, y1)) {
            shape = shape.stroke_with(vec![a, b], false, 1.0, LineCap::Butt, grid);
        }
        x += 1.;
    }
    let mut y = y0;
    while y <= y1 {
        if let (Some(a), Some(b)) = (on(x0, y), on(x1, y)) {
            shape = shape.stroke_with(vec![a, b], false, 1.0, LineCap::Butt, grid);
        }
        y += 1.;
    }
    shape
}

/// The datums, as Revit's template has them and draws them: Ref. Level a dash-dot outline in the ink, the two Center reference planes
/// dashed green, and the family's own named reference planes the same; each 300 mm beyond what the family takes up, named at a corner. The
/// work plane drawn on is drawn heavier, the plane Set is over in the hover's colour.
fn datums(cam: &Camera, seen: &Seen, work: &WorkPlane, lit: Option<&WorkPlane>, pal: &Palette) -> (Shape, Vec<El>) {
    let (a, b) = room(&seen.eval);
    let (mut shape, mut names) = (Shape::new(), Vec::new());
    let quads: [(PlaneRef, &str, [P3; 4]); 3] = [
        (PlaneRef::Plane(REF_LEVEL), "Ref. Level", [[a[0], a[1], 0.], [b[0], a[1], 0.], [b[0], b[1], 0.], [a[0], b[1], 0.]]),
        (
            PlaneRef::Plane(CENTER_FRONT_BACK),
            "Center (Front/Back)",
            [[a[0], 0., a[2]], [b[0], 0., a[2]], [b[0], 0., b[2]], [a[0], 0., b[2]]],
        ),
        (
            PlaneRef::Plane(CENTER_LEFT_RIGHT),
            "Center (Left/Right)",
            [[0., a[1], a[2]], [0., b[1], a[2]], [0., b[1], b[2]], [0., a[1], b[2]]],
        ),
    ];
    let mut draw = |i: usize, which: PlaneRef, name: &str, quad: [P3; 4], level: bool| {
        let plane = WorkPlane::Plane(which);
        let (active, picked) = (*work == plane, lit == Some(&plane));
        let own = if level { Color { a: 0.85, ..ink() } } else { green() };
        let color = if picked { pal.hover } else { own };
        let width = if picked {
            2.5
        } else if active {
            1.6
        } else {
            1.0
        };
        let outline: Vec<[f32; 2]> = quad.iter().filter_map(|q| at(cam, *q)).collect();
        if outline.len() < 4 {
            return;
        }
        let pattern: &[f32] = if level { &[14.0, 4.0, 2.0, 4.0] } else { &[7.0, 5.0] };
        shape = dashed(std::mem::take(&mut shape), &outline, true, pattern, width, color);
        names.extend(label(format!("family-adaptive-datum-{i}"), t(name).to_string(), outline[3][0] + 4.0, outline[3][1] + 2.0, color));
    };
    for (i, (which, name, quad)) in quads.into_iter().enumerate() {
        draw(i, which, name, quad, i == 0);
    }
    // The family's own named reference planes, which Placement Plane lists and Set picks, over as much of each as the room's box spans in it.
    for (n, (own, name)) in
        seen.basis.planes().listed().into_iter().skip(3).filter(|(own, _)| matches!(own, PlaneRef::Plane(_))).enumerate()
    {
        let Ok(f) = seen.basis.planes().frame(&own) else { continue };
        let f = bimcraft_core::adaptive::Frame::from(f);
        let corners: Vec<P3> = (0..8).map(|k| f.inverse_point([[a, b][k & 1][0], [a, b][(k >> 1) & 1][1], [a, b][k >> 2][2]])).collect();
        let span = |i: usize| {
            (corners.iter().map(|c| c[i]).fold(f64::INFINITY, f64::min), corners.iter().map(|c| c[i]).fold(f64::NEG_INFINITY, f64::max))
        };
        let ((u0, u1), (v0, v1)) = (span(0), span(1));
        let quad = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].map(|[u, v]| f.point([u, v, 0.]));
        let shown = name.split_once(" : ").map_or(name.as_str(), |(_, n)| n).to_string();
        draw(3 + n, own, &shown, quad, false);
    }
    (shape, names)
}

/// A form's colour: how squarely it faces a light over the viewer's left shoulder, from `base`; a void see-through.
fn shade(base: (u8, u8, u8), lit: f64, void: bool) -> Color {
    let channel = |c: u8| (f64::from(c) * lit).round().clamp(0.0, 255.0) as u8;
    let alpha = if void { 140 } else { 255 };
    paint::rgba8(channel(base.0), channel(base.1), channel(base.2), alpha)
}

/// The forms, far triangles first, each shaded by how squarely it faces the light, and their edges where their faces fold.
fn forms(cam: &Camera, seen: &Seen, selection: &[String], hovered: Option<&str>) -> (Shape, Shape) {
    let r = &seen.eval;
    let light = {
        let (az, el) = ((cam.azimuth + 40.).to_radians(), (cam.elevation + 25.).to_radians());
        [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
    };
    let on = |id: &str| selection.iter().any(|s| s == id);
    let mut tris: Vec<(f64, [[f32; 2]; 3], Color)> = Vec::new();
    let mut edges = Shape::new();
    for id in &r.order {
        let Some(Evaluated::Form { mesh, appearance }) = r.values.get(id) else { continue };
        let base = if on(id) {
            ACCENT
        } else if hovered == Some(id.as_str()) {
            HOVER
        } else if appearance.void {
            (230, 150, 90)
        } else {
            (232, 232, 230)
        };
        for t in mesh.triangles() {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let len = dot(n, n).sqrt().max(1e-12);
            let lit = 0.55 + 0.45 * (dot(n, light) / len).abs();
            let [Some(a), Some(b), Some(c)] = [at(cam, t[0]), at(cam, t[1]), at(cam, t[2])] else { continue };
            let depth = t.iter().map(|q| cam.project(*q).2).sum::<f64>() / 3.0;
            tris.push((depth, [a, b, c], shade(base, lit, appearance.void)));
        }
        let edge = if on(id) {
            paint::rgb8(ACCENT.0, ACCENT.1, ACCENT.2)
        } else if hovered == Some(id.as_str()) {
            paint::rgb8(HOVER.0, HOVER.1, HOVER.2)
        } else {
            Color { a: 0.8, ..ink() }
        };
        for (p, q) in mesh.folds(20.) {
            if let (Some(p), Some(q)) = (at(cam, p), at(cam, q)) {
                edges = edges.stroke_with(vec![p, q], false, 1.0, LineCap::Butt, edge);
            }
        }
    }
    tris.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut points, mut colors) = (Vec::with_capacity(tris.len() * 3), Vec::with_capacity(tris.len()));
    for (_, p, c) in &tris {
        points.extend_from_slice(p);
        colors.push(*c);
    }
    (Shape::new().triangles(points, colors), edges)
}

/// The lines, the selection thicker and in the accent, what the pointer is over in the hover colour.
fn lines(cam: &Camera, seen: &Seen, selection: &[String], hovered: Option<&str>, pal: &Palette) -> Shape {
    let mut shape = Shape::new();
    for id in &seen.eval.order {
        let Some(Evaluated::Curve { curve }) = seen.eval.values.get(id) else { continue };
        let mut points: Vec<[f32; 2]> = curve.samples().into_iter().filter_map(|p| at(cam, p)).collect();
        if curve.closed
            && let Some(first) = points.first().copied()
        {
            points.push(first);
        }
        let on = selection.iter().any(|s| s == id);
        let color = if on {
            pal.accent
        } else if hovered == Some(id.as_str()) {
            pal.hover
        } else {
            ink()
        };
        shape = shape.stroke_with(points, false, if on { 2.5 } else { 1.5 }, LineCap::Round, color);
    }
    shape
}

/// What the tool in hand has under way: the line being drawn to the pointer, Move and Copy from where they begin, Rotate's centre and rays.
fn preview(cam: &Camera, doc: &FamilyDoc, seen: &Seen, pal: &Palette) -> Shape {
    let m = &doc.adaptive.modeller;
    let aim = m.aim(&seen.eval, seen.basis.planes()).map(|(x, y)| [x, y]);
    let mut shape = Shape::new();
    match (&m.tool, aim) {
        (Draw::Move { from: Some(from), .. }, Some(to)) => {
            if let Some(from) = at(cam, *from) {
                shape = shape.stroke_with(vec![from, to], false, 1.5, LineCap::Butt, pal.accent).stroke_with(
                    ring(from, 4.0),
                    true,
                    1.5,
                    LineCap::Butt,
                    pal.accent,
                );
            }
        }
        (Draw::Rotate { centre, start }, to) => {
            if let Some(c) = at(cam, *centre) {
                shape = shape.stroke_with(ring(c, 5.0), true, 1.5, LineCap::Butt, pal.accent).fill(ring(c, 2.0), pal.accent);
                if let Some(s) = start.and_then(|s| at(cam, s)) {
                    shape = shape.stroke_with(vec![c, s], false, 1.5, LineCap::Butt, pal.accent);
                    if let Some(to) = to {
                        shape = dashed(shape, &[c, to], false, &[6.0, 4.0], 1.0, pal.accent);
                    }
                }
            }
        }
        (Draw::Line(chain), Some(to)) => {
            if let Some(last) = chain.last().and_then(|id| seen.eval.origin(id)).and_then(|p| at(cam, p)) {
                shape = shape.stroke_with(vec![last, to], false, 1.0, LineCap::Butt, pal.accent);
            }
        }
        _ => {}
    }
    shape
}

/// The points: a placement point filled and numbered, a shape handle a filled square, a reference point a ring, a hosted one a small
/// ring; each with its own planes and axes when Show Reference Planes says so, and the snap a click would take drawn as a square.
fn points(cam: &Camera, doc: &FamilyDoc, seen: &Seen, pal: &Palette) -> (Shape, Vec<El>) {
    use bimcraft_core::adaptive::PointType;
    let (m, d, r) = (&doc.adaptive.modeller, &seen.basis.d, &seen.eval);
    let hovered = m.hovered.as_ref().map(|h| h.id());
    let drawing = matches!(m.tool, Draw::Point | Draw::Line(_));
    let (mut shape, mut numbers) = (Shape::new(), Vec::new());
    let one_gizmo = matches!(m.selection.as_slice(), [id] if movable(d, id));
    for id in &r.order {
        let Some(Evaluated::Point { frame }) = r.values.get(id) else { continue };
        let o = frame.origin;
        let Some(s) = at(cam, o) else { continue };
        let on = m.selection.iter().any(|x| x == id);
        let color = if on {
            pal.accent
        } else if hovered == Some(id.as_str()) {
            pal.hover
        } else {
            ink()
        };
        let look = d.nodes.iter().find(|n| &n.id == id).map(|n| n.look());
        let shown = |show: Show| show == Show::Always || (show == Show::WhenSelected && on);
        // Its three planes, light blue, each the outline of a square centred on it, and its three axes, short arrows: where Show Reference
        // Planes says. Selected, the planes take the selection's colour and the axes are the gizmo's long ones (or as long, in that colour).
        let gizmo = on && m.selection.len() == 1 && one_gizmo;
        if look.is_some_and(|l| shown(l.planes)) {
            let px = 1.0 / cam.scale.max(1e-9);
            let tone = if on { color } else { blue() };
            let h = PLANE_REACH * px;
            for (plane, (u, v)) in [(Plane::Xy, (frame.x, frame.y)), (Plane::Xz, (frame.x, frame.z)), (Plane::Yz, (frame.y, frame.z))] {
                let corner = |a: f64, b: f64| at(cam, std::array::from_fn(|i| o[i] + (u[i] * a + v[i] * b) * h));
                let square: Vec<[f32; 2]> =
                    [corner(-1., -1.), corner(1., -1.), corner(1., 1.), corner(-1., 1.)].into_iter().flatten().collect();
                if square.len() < 4 {
                    continue;
                }
                // The plane Set is over: lit, and tinted.
                if m.lit == Some(WorkPlane::Point { point: id.clone(), plane }) {
                    shape = shape.fill(square.clone(), pal.hover_fill).stroke_with(square, true, 2.5, LineCap::Butt, pal.hover);
                } else {
                    shape = shape.stroke_with(square, true, 1.0, LineCap::Butt, Color { a: 0.7, ..tone });
                }
            }
            if !gizmo {
                let length = if on { ARROW } else { 24.0 } * px;
                for axis in [frame.x, frame.y, frame.z] {
                    if let Some(end) = at(cam, std::array::from_fn(|i| o[i] + axis[i] * length)) {
                        shape = arrow(shape, s, end, 1.3, tone);
                    }
                }
            }
        }
        // The snap a click would take, drawing: a square round the point under the pointer.
        if drawing && hovered == Some(id.as_str()) {
            shape = shape.stroke_with(
                vec![[s[0] - 7.0, s[1] - 7.0], [s[0] + 7.0, s[1] - 7.0], [s[0] + 7.0, s[1] + 7.0], [s[0] - 7.0, s[1] + 7.0]],
                true,
                1.5,
                LineCap::Butt,
                pal.hover,
            );
        }
        match (d.number(id), d.point_type(id)) {
            (Some(n), _) => {
                shape = shape.fill(ring(s, 5.0), color);
                if look.is_some_and(|l| shown(l.number)) {
                    let number = if on { color } else { rgb8(30, 90, 200) };
                    numbers.extend(label(format!("family-adaptive-number-{id}"), n.to_string(), s[0] + 7.0, s[1] - 20.0, number));
                }
            }
            (None, Some(PointType::ShapeHandle)) => {
                shape = shape.rect([s[0] - 4.0, s[1] - 4.0, 8.0, 8.0], color);
            }
            _ => {
                let hosted = d.nodes.iter().any(|n| {
                    &n.id == id
                        && matches!(&n.operation, bimcraft_core::adaptive::Operation::Point { host, .. } if !matches!(host, bimcraft_core::adaptive::Host::World { .. }))
                });
                shape = shape.fill(ring(s, if hosted { 2.5 } else { 3.5 }), color);
            }
        }
    }
    (shape, numbers)
}

/// The gizmo of the one point selected, if it can move: an arrow along each axis, red x, green y, blue z.
fn gizmo(cam: &Camera, doc: &FamilyDoc, seen: &Seen) -> Shape {
    let m = &doc.adaptive.modeller;
    let mut shape = Shape::new();
    if let [id] = m.selection.as_slice()
        && movable(&seen.basis.d, id)
        && let Some(o) = seen.eval.origin(id)
        && let Some(base) = at(cam, o)
    {
        for (k, color) in [(0, rgb8(220, 60, 50)), (1, rgb8(60, 170, 70)), (2, rgb8(60, 110, 230))] {
            if let Some(end) = at(cam, gizmo_end(o, k, ARROW / cam.scale.max(1e-9))) {
                shape = arrow(shape, base, end, 2.0, color);
            }
        }
    }
    shape
}

/// Every layer of the view, back to front, with the words laid over them.
fn layers(doc: &FamilyDoc, seen: &Seen, pal: &Palette) -> Vec<El> {
    let m = &doc.adaptive.modeller;
    let cam = m.cam(&seen.eval);
    let hovered = m.hovered.as_ref().map(|h| h.id());
    let (names, (face, edges)) = (datums(&cam, seen, &m.work_plane, m.lit.as_ref(), pal), forms(&cam, seen, &m.selection, hovered));
    let (dots, numbers) = points(&cam, doc, seen, pal);
    let band = match &m.rubber {
        Some(r) => paint::rubber(r, pal).shape,
        None => Shape::new(),
    };
    let mut out = vec![
        layer("family-adaptive-ground", ground(m.size.0, m.size.1)),
        layer("family-adaptive-plane", work_plane(&cam, seen, m.show_work_plane, &m.work_plane)),
        layer("family-adaptive-datums", names.0),
        layer("family-adaptive-forms", face),
        layer("family-adaptive-edges", edges),
        layer("family-adaptive-lines", lines(&cam, seen, &m.selection, hovered, pal)),
        layer("family-adaptive-preview", preview(&cam, doc, seen, pal)),
        layer("family-adaptive-points", dots),
        layer("family-adaptive-gizmo", gizmo(&cam, doc, seen)),
        layer("family-adaptive-rubber", band),
    ];
    out.extend(names.1);
    out.extend(numbers);
    out
}

/// The modelling view: the canvas the pointer works on. A press with the primary button is the tool's (a click, or a drag of a point, a
/// gizmo arrow or a box), the middle button pans, Shift with it turns the view, the wheel zooms about the pointer.
pub fn canvas(doc: &FamilyDoc, _th: &Theme) -> El {
    let pal = Palette::dark();
    let m = &doc.adaptive.modeller;
    let seen = doc.adaptive.seen.as_ref();
    let mut words: Vec<El> = Vec::new();
    // What the tool in hand asks for, and, with nothing drawn yet, where to begin.
    let note = |key: &'static str, words: String, y: f32| {
        text(words).key(key).font(type_::BODY).color(paint::ink(Rgb(70, 70, 70), false)).inert().pin(Some(12.0), Some(y), None, None)
    };
    words.push(note("family-adaptive-prompt", t(m.prompt()).to_string(), 12.0));
    if seen.is_some_and(|s| s.eval.order.is_empty()) {
        words.push(note("family-adaptive-empty", t("Choose Point and click on the work plane.").to_string(), 34.0));
    }
    let drawn = match seen {
        Some(seen) => layers(doc, seen, &pal),
        None => Vec::new(),
    };
    el().key("family-adaptive")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(paint::ink(PAPER, false))
        .clip_soft(0.0)
        .on_layout(|s: &mut App, r| s.family_adaptive_resize(r[2], r[3]))
        .on_pointer_move_local(|s: &mut App, e, tx| s.family_adaptive_hover(e.x, e.y, tx.mods().shift))
        .on_hover_change(|s: &mut App, over, _| {
            if !over {
                s.family_adaptive_leave();
            }
        })
        .on_wheel(|s: &mut App, e, _| {
            s.family_adaptive_zoom(e.x, e.y, f64::from((e.dy * 0.002).exp()));
            true
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(|s: &mut App, d, tx| {
            let (from, to) = ((d.start_x, d.start_y), (d.x, d.y));
            let m = tx.mods();
            match (tx.button(), d.phase) {
                (PointerButton::Middle, Phase::Down) => s.family_adaptive_grab(from, m.shift),
                (PointerButton::Middle, Phase::Move) => s.family_adaptive_camera(d.dx, d.dy),
                (PointerButton::Middle, Phase::Up) => s.family_adaptive_let_go(),
                (_, Phase::Down) => s.family_adaptive_press(from, m.shift),
                (_, Phase::Move) => s.family_adaptive_drag(from, to, m.shift),
                (_, Phase::Up) if d.cancelled() => s.family_adaptive_cancel(),
                (_, Phase::Up) => s.family_adaptive_release(from, to, m.shift, m.cmd),
            }
        })
        .children(drawn)
        .children(words)
}

fn row_of(key: &'static str, th: &Theme) -> El {
    row().key(key).w_full().h(HEIGHT).px(10.0).gap(8.0).center_y().fill(th.card)
}

/// The buttons of the modelling view, in rows under the document's own: for a family that is not adaptive the two that make it so (Manage, then
/// Adaptive Component); for one that is, its tools (Create's Point Element and Line, Modify's Move, Copy, Rotate and Delete, the
/// contextual Make Adaptive and Create Form), its work plane (Set, Show, and Placement Plane while a tool draws) and its Test Placement.
pub fn bar(doc: &FamilyDoc, th: &Theme, kit: &Kit) -> El {
    if !doc.is_adaptive() {
        return col().key("family-adaptive-bar").w_full().child(
            row_of("family-adaptive-make-row", th)
                .child(button(
                    "family-adaptive-make".into(),
                    t("Make Family Adaptive").to_string(),
                    false,
                    th,
                    |s: &mut App, _: &mut Tx| {
                        s.family_make_adaptive(false);
                    },
                ))
                .child(button("family-adaptive-panel".into(), t("Four-Point Panel").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                    s.family_make_adaptive(true);
                })),
        );
    }
    let m = &doc.adaptive.modeller;
    let seen = doc.adaptive.seen.as_ref();
    let (points, lines) = seen.map(|s| selected(&s.eval, &m.selection)).unwrap_or_default();
    let some = !m.selection.is_empty();
    let tool = |key: &'static str, name: &str, lit: bool, to: Draw| {
        button(key.into(), t(name).to_string(), lit, th, move |s: &mut App, _: &mut Tx| s.family_adaptive_tool(to.clone()))
    };
    let mut tools = row_of("family-adaptive-tools", th)
        .child(tool("family-adaptive-modify", "Modify", m.tool == Draw::Modify, Draw::Modify))
        .child(tool("family-adaptive-point", "Point Element", m.tool == Draw::Point, Draw::Point))
        .child(tool("family-adaptive-line", "Line", matches!(m.tool, Draw::Line(_)), Draw::Line(Vec::new())));
    if some {
        tools = tools
            .child(tool(
                "family-adaptive-move",
                "Move",
                matches!(m.tool, Draw::Move { copy: false, .. }),
                Draw::Move { from: None, copy: false },
            ))
            .child(tool(
                "family-adaptive-copy",
                "Copy",
                matches!(m.tool, Draw::Move { copy: true, .. }),
                Draw::Move { from: None, copy: true },
            ))
            .child(button(
                "family-adaptive-rotate".into(),
                t("Rotate").to_string(),
                matches!(m.tool, Draw::Rotate { .. }),
                th,
                |s: &mut App, _: &mut Tx| {
                    s.family_adaptive_rotate();
                },
            ))
            .child(button("family-adaptive-delete".into(), t("Delete").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_adaptive_delete();
            }));
    }
    if !points.is_empty() {
        tools =
            tools.child(button("family-adaptive-adaptive".into(), t("Make Adaptive").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_adaptive_make();
            }));
    }
    if !lines.is_empty() {
        tools = tools
            .child(button("family-adaptive-solid".into(), t("Solid Form").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_adaptive_form(false);
            }))
            .child(button("family-adaptive-void".into(), t("Void Form").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_adaptive_form(true);
            }))
            .child(
                TextInput::new(&doc.adaptive.depth_edit)
                    .label(t("Depth (mm)").to_string())
                    .placeholder(t("Depth (mm)").to_string())
                    .width(Some(72.0))
                    .on_edit(|s: &mut App| s.family_depth_edit())
                    .on_submit(|s: &mut App, _: &mut Tx| s.family_depth_commit())
                    .build(kit)
                    .key("family-adaptive-depth"),
            );
    }
    // The work plane: Set picks one in the view, Show draws it; Placement Plane (while a tool draws) steps through the family's planes.
    let planes = seen.map(|s| work_planes(&s.basis.d, s.basis.planes())).unwrap_or_default();
    let named = planes.iter().find(|(p, _)| *p == m.work_plane).map(|(_, n)| t(n).to_string()).unwrap_or_default();
    let mut plane = row_of("family-adaptive-plane-row", th);
    if m.tool != Draw::Modify {
        plane = plane.child(button(
            "family-adaptive-placement".into(),
            format!("{}: {}", t("Placement Plane"), named),
            false,
            th,
            |s: &mut App, _: &mut Tx| s.family_adaptive_next_plane(),
        ));
    }
    plane = plane
        .child(button("family-adaptive-set".into(), t("Set").to_string(), m.picking_plane, th, |s: &mut App, _: &mut Tx| {
            s.family_adaptive_pick_plane();
        }))
        .child(button("family-adaptive-show".into(), t("Show").to_string(), m.show_work_plane, th, |s: &mut App, _: &mut Tx| {
            s.family_adaptive_show_plane();
        }));
    // Test Placement: the family tried on a placement of its own.
    let mut test = row_of("family-adaptive-test-row", th);
    if doc.adaptive.source.is_some() {
        test = test.child(button(
            "family-adaptive-replay".into(),
            t("Replay Instance").to_string(),
            doc.adaptive.replay.is_some(),
            th,
            |s: &mut App, _: &mut Tx| {
                s.family_replay_instance();
            },
        ));
    }
    test =
        test.child(button("family-adaptive-capture".into(), t("Capture Placement").to_string(), false, th, |s: &mut App, _: &mut Tx| {
            s.family_capture_placement();
        }));
    if doc.adaptive.replay.is_some() {
        test =
            test.child(button("family-adaptive-apply".into(), t("Apply to Instance").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_apply_to_instance();
            }));
    }
    test = test
        .child(button("family-adaptive-place".into(), t("Place Instance").to_string(), false, th, |s: &mut App, _: &mut Tx| {
            s.family_place_instance();
        }))
        .child(button(
            "family-adaptive-reset".into(),
            t("Reset test placement to definition frames").to_string(),
            false,
            th,
            |s: &mut App, _: &mut Tx| {
                s.family_reset_placement();
            },
        ));
    col().key("family-adaptive-bar").w_full().child(tools).child(plane).child(test)
}

#[cfg(test)]
mod tests;
