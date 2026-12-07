//! Sketch mode in the family window (slice 8): the bars while a form is sketched (Mode with Finish and Cancel Edit Mode and the parts of the
//! form, Draw with the core's shapes, Modify, Dimension, the Options Bar), and the canvas, which is the document's own canvas (a plan, an
//! elevation or {3D}) with its pointer taken over: the sketch's lines, the shape being drawn, the snap's marker and what is picked, laid
//! over the picture. Create's buttons (Extrusion, Blend, Revolve, Sweep, Swept Blend and their void forms) and Edit are the ribbon's. A
//! handler only calls a method of `App` (`app/family/sketch.rs`).

use bimcraft_core::draw::Shape as Draw;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::{DimKind, Frame};
use bimcraft_core::geom::P2;
use bimcraft_core::model::TOL;
use rune::tok::{Theme, type_};
use rune::{Color, El, LineCap, Phase, PointerButton, Shape, Tx, canvas as shapes, el, row, text};
use rune_kit::{Checkbox, Kit, TextInput};

use super::window::{HEIGHT, button};
use super::{canvas, scene};
use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::sketch::{Drag, FormSketch, GALLERY, Part, REACH, SketchField, is_axis, plane};
use crate::lang::{t, tf};
use crate::paint::{Palette, rgb8};

/// Sketch lines, Revit's magenta; the lines Finish found wrong; a revolve's Axis Line; the parts not being sketched.
fn sketch_ink() -> Color {
    rgb8(0xC0, 0x26, 0xD3)
}

fn wrong_ink() -> Color {
    rgb8(220, 50, 50)
}

fn axis_ink() -> Color {
    rgb8(20, 150, 60)
}

fn ghost_ink() -> Color {
    rgb8(140, 140, 150)
}

/// How wide a typed box of the Options Bar is, points.
const FIELD: f32 = 72.0;

fn bar(key: &str, th: &Theme) -> El {
    row().key(key.to_string()).w_full().h(HEIGHT).px(10.0).gap(8.0).center_y().fill(th.card)
}

fn label(key: String, words: &str, th: &Theme) -> El {
    text(t(words).to_string()).key(key).font(type_::LABEL).color(th.text_secondary)
}

/// A line of text that is said as it is (already in the interface's language).
fn note(key: &'static str, words: String, th: &Theme) -> El {
    text(words).key(key).font(type_::LABEL).color(th.text_secondary)
}

/// What the status asks for while a form is sketched (egui's `prompt`), in English.
pub(crate) fn prompt(s: &FormSketch) -> &'static str {
    if s.dimensioning.is_some() {
        return "Click a line to measure: a circle makes a radius or a diameter, two parallel lines the dimension between them.";
    }
    match s.tool {
        Some(Draw::PickLines) if s.kind.swept() && s.part == Part::Main => {
            "Click a reference plane, a reference line or a form's edge: a line of the path along it."
        }
        Some(_) if s.kind.swept() && s.part == Part::Main => "Draw the path: lines and arcs end to end, open or closed; then Edit Profile.",
        None => "Click a line to pick it, Shift to add; drag a picked line's end; Delete takes the lines picked away.",
        Some(_) if s.axis_tool => "Click two points: the axis the profile turns about.",
        Some(Draw::PickLines) => "Click a reference plane, a reference line or a form's edge: a line along it.",
        Some(Draw::Fillet) => "Click two lines that meet: they are rounded by an arc of the Options Bar's radius.",
        // The project's sketch only: a family has no walls to pick.
        Some(Draw::PickFaces) => bimcraft_i18n::msg!("Click a wall: a boundary line on its face on the pointer's side."),
        Some(_) => "Click the points of the shape; Finish Edit Mode when the lines close into loops.",
    }
}

/// A typed box of the Options Bar, with its name.
fn field(sk: &FormSketch, which: SketchField, name: &str, th: &Theme, kit: &Kit) -> El {
    let edit = match which {
        SketchField::Depth => &sk.fields.depth,
        SketchField::Sides => &sk.fields.sides,
        SketchField::Radius => &sk.fields.radius,
        SketchField::Offset => &sk.fields.offset,
    };
    let mut input =
        TextInput::new(edit).label(t(name).to_string()).width(Some(FIELD)).on_edit(move |s: &mut App| s.family_sketch_edit(which));
    if which == SketchField::Depth {
        input = input.on_submit(|s: &mut App, _: &mut Tx| s.family_sketch_depth());
    }
    row()
        .key(format!("family-sketch-field-{which:?}").to_lowercase())
        .gap(4.0)
        .center_y()
        .child(label(format!("family-sketch-field-{which:?}-label").to_lowercase(), name, th))
        .child(input.build(kit))
}

/// The bars while a form is sketched.
fn sketching(sk: &FormSketch, th: &Theme, kit: &Kit) -> Vec<El> {
    let mut mode = bar("family-sketch-mode", th)
        .child(text(t(sk.title()).to_string()).key("family-sketch-title").font(type_::LABEL).color(th.text))
        .child(button("family-sketch-finish".into(), t("Finish Edit Mode").to_string(), false, th, |s: &mut App, _: &mut Tx| {
            s.family_finish_sketch();
        }))
        .child(button("family-sketch-cancel".into(), t("Cancel Edit Mode").to_string(), false, th, |s: &mut App, _: &mut Tx| {
            s.family_cancel_sketch();
        }));
    // The form's parts: a Blend's base and top, a sweep's path and profiles.
    let part = |key: &str, name: &str, p: Part, on: bool| {
        button(format!("family-sketch-part-{key}"), t(name).to_string(), on, th, move |s: &mut App, _: &mut Tx| {
            s.family_sketch_part(p);
        })
    };
    match sk.kind {
        FormKind::Blend => {
            let (name, to) = if sk.part == Part::Top { ("Edit Base", Part::Main) } else { ("Edit Top", Part::Top) };
            mode = mode.child(part("blend", name, to, false));
        }
        FormKind::Sweep | FormKind::SweptBlend => {
            mode = mode.child(part("path", "Sketch Path", Part::Main, sk.part == Part::Main)).child(button(
                "family-sketch-pick-path".into(),
                t("Pick Path").to_string(),
                false,
                th,
                |s: &mut App, _: &mut Tx| s.family_sketch_pick_path(),
            ));
            if sk.kind == FormKind::Sweep {
                mode = mode.child(part("profile", "Edit Profile", Part::Profile, sk.part == Part::Profile));
            } else {
                mode = mode.child(part("profile", "Profile 1", Part::Profile, sk.part == Part::Profile)).child(part(
                    "end",
                    "Profile 2",
                    Part::End,
                    sk.part == Part::End,
                ));
            }
        }
        _ => {}
    }
    if matches!(sk.kind, FormKind::Blend | FormKind::SweptBlend) {
        mode = mode
            .child(button("family-sketch-twist-left".into(), t("Twist Left").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_sketch_twist(1);
            }))
            .child(button("family-sketch-twist-right".into(), t("Twist Right").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                s.family_sketch_twist(-1);
            }))
            .child(note("family-sketch-twist", tf("Twist: {}", &[&sk.twist.to_string()]), th));
    }
    // Draw: Boundary Line or Axis Line over the shapes the form's sketch takes, Pick Lines among them.
    let mut draw = bar("family-sketch-draw", th);
    draw = draw.child(button("family-sketch-boundary".into(), t("Boundary Line").to_string(), !sk.axis_tool && sk.tool.is_some(), th, {
        let tool = sk.tool.or(Some(Draw::Line));
        move |s: &mut App, _: &mut Tx| s.family_sketch_tool(tool, false)
    }));
    if sk.kind == FormKind::Revolve && sk.part == Part::Main {
        draw = draw.child(button("family-sketch-axis".into(), t("Axis Line").to_string(), sk.axis_tool, th, |s: &mut App, _: &mut Tx| {
            s.family_sketch_tool(Some(Draw::Line), true);
        }));
    }
    let mut shapes_here: Vec<Draw> = if sk.axis_tool { vec![Draw::Line] } else { GALLERY.to_vec() };
    shapes_here.push(Draw::PickLines);
    for shape in shapes_here {
        let on = sk.tool == Some(shape) && sk.dimensioning.is_none();
        let axis = sk.axis_tool;
        draw = draw.child(button(
            format!("family-sketch-shape-{shape:?}").to_lowercase(),
            t(shape.label()).to_string(),
            on,
            th,
            move |s: &mut App, _: &mut Tx| s.family_sketch_tool(Some(shape), axis),
        ));
    }
    // Modify and the Dimension tools.
    let mut modify = bar("family-sketch-modify", th);
    modify = modify.child(button(
        "family-sketch-modify-tool".into(),
        t("Modify").to_string(),
        sk.tool.is_none() && sk.dimensioning.is_none(),
        th,
        |s: &mut App, _: &mut Tx| s.family_sketch_tool(None, false),
    ));
    modify = modify.child(button("family-sketch-delete".into(), t("Delete").to_string(), false, th, |s: &mut App, _: &mut Tx| {
        s.family_sketch_delete();
    }));
    for (key, name, kind) in [
        ("aligned", "Aligned Dimension", DimKind::Aligned),
        ("radial", "Radial Dimension", DimKind::Radial),
        ("diameter", "Diameter Dimension", DimKind::Diameter),
    ] {
        let on = sk.dimensioning.is_some_and(|d| d.kind == kind);
        modify =
            modify.child(button(format!("family-sketch-dimension-{key}"), t(name).to_string(), on, th, move |s: &mut App, _: &mut Tx| {
                s.family_sketch_dimension(kind);
            }));
    }
    if !sk.dims.is_empty() {
        modify = modify.child(note("family-sketch-dimensions", tf("Dimensions: {}", &[&sk.dims.len().to_string()]), th));
    }
    // The Options Bar: Depth, Chain, a polygon's sides, a fixed radius, Offset; and what is asked next.
    let mut options = bar("family-sketch-options", th);
    if matches!(sk.kind, FormKind::Extrusion | FormKind::Blend) {
        options = options.child(field(sk, SketchField::Depth, "Depth", th, kit));
    }
    if sk.tool.is_some_and(Draw::chains) && !sk.axis_tool && sk.dimensioning.is_none() {
        let on = sk.chain;
        options = options.child(
            Checkbox::new(on)
                .label(t("Chain").to_string())
                .on_toggle(move |s: &mut App| {
                    s.family_sketch_chain(!on);
                })
                .build(kit),
        );
    }
    if matches!(sk.tool, Some(Draw::Inscribed | Draw::Circumscribed)) && sk.dimensioning.is_none() {
        options = options.child(field(sk, SketchField::Sides, "Sides", th, kit));
    }
    if matches!(sk.tool, Some(Draw::Inscribed | Draw::Circumscribed | Draw::Circle | Draw::Fillet)) && sk.dimensioning.is_none() {
        let on = sk.radius_on;
        options = options
            .child(
                Checkbox::new(on)
                    .label(t("Radius").to_string())
                    .on_toggle(move |s: &mut App| {
                        s.family_sketch_radius(!on);
                    })
                    .build(kit),
            )
            .child(field(sk, SketchField::Radius, "Radius", th, kit));
    }
    if sk.tool.is_some_and(|d| d.offsets() || d == Draw::PickLines) && !sk.axis_tool && sk.dimensioning.is_none() {
        options = options.child(field(sk, SketchField::Offset, "Offset", th, kit));
    }
    options = options
        .child(el().grow(1.0))
        .child(text(t(prompt(sk)).to_string()).key("family-sketch-prompt").font(type_::LABEL).color(th.text_secondary).truncate());
    vec![mode, draw, modify, options]
}

/// The bars of sketch mode, only while a form is sketched. Create's buttons and Edit are the ribbon's (`family/ribbon.rs`).
pub fn bars(s: &App, th: &Theme, kit: &Kit) -> Vec<El> {
    let sketch = s.families.active_doc().and_then(|doc| doc.sketch.form.as_ref());
    sketch.map_or_else(Vec::new, |sk| sketching(sk, th, kit))
}

fn layer(key: &'static str, shape: Shape) -> El {
    shapes(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

fn ring(c: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
    (0..16)
        .map(|k| {
            let a = std::f32::consts::TAU * (k as f32) / 16.0;
            [c[0] + radius * a.cos(), c[1] + radius * a.sin()]
        })
        .collect()
}

fn square(c: [f32; 2], half: f32) -> Vec<[f32; 2]> {
    vec![[c[0] - half, c[1] - half], [c[0] + half, c[1] - half], [c[0] + half, c[1] + half], [c[0] - half, c[1] + half]]
}

/// A sketch's own lines over a picture: picked, hovered, wrong or an axis; a picked line's grips; the shape being drawn to the pointer,
/// the points clicked and what the pointer snapped to. `at` puts a point of the sketch on the canvas, `reach` is how far a click reaches
/// there, mm. The project's sketch is drawn with it too (`ui/boundary.rs`).
pub(crate) fn drawn(mut shape: Shape, s: &FormSketch, pal: &Palette, at: &dyn Fn(P2) -> Option<[f32; 2]>, reach: f64) -> Shape {
    let line = |pts: &[P2]| -> Vec<[f32; 2]> { pts.iter().filter_map(|q| at(*q)).collect() };
    let modify = s.tool.is_none() && s.dimensioning.is_none();
    let hovered = s.hover.filter(|_| modify).and_then(|h| s.lines.line_at(h, reach));
    let lit = s.lit();
    for (i, l) in s.lines.lines.iter().enumerate() {
        let (width, color) = if s.lines.picked.contains(&i) || lit.contains(&i) {
            (3.0, pal.accent)
        } else if hovered == Some(i) {
            (3.0, pal.hover)
        } else if s.lines.wrong.contains(&i) {
            (3.0, wrong_ink())
        } else if is_axis(l) {
            (2.5, axis_ink())
        } else {
            (2.0, sketch_ink())
        };
        let points = match (s.lines.drag, s.hover) {
            (Some(Drag::Grip(from)), Some(to)) => l.curve.moved(from, to).points(),
            _ => l.points(),
        };
        shape = stroke(shape, line(&points), width, color);
    }
    // A picked line's grips, the one being dragged where the pointer is.
    let moved = |q: P2| match (s.lines.drag, s.hover) {
        (Some(Drag::Grip(from)), Some(to)) if q.dist(from) <= TOL => to,
        _ => q,
    };
    for l in s.lines.picked.iter().filter_map(|&i| s.lines.lines.get(i)) {
        for q in l.curve.handles() {
            if let Some(c) = at(moved(q)) {
                shape = shape.stroke_with(square(c, 4.0), true, 1.5, LineCap::Butt, pal.accent);
            }
        }
    }
    // The shape being drawn, to the pointer, and the points clicked so far.
    if let Some(h) = s.hover {
        let color = if s.axis_tool { axis_ink() } else { pal.accent };
        for c in s.preview(h) {
            shape = stroke(shape, line(&c.points()), 1.5, color);
        }
    }
    for p in &s.points {
        if let Some(c) = at(*p) {
            shape = shape.stroke_with(ring(c, 3.0), true, 1.5, LineCap::Butt, pal.accent);
        }
    }
    // What the pointer snapped to.
    if let Some(f) = s.snapped()
        && let Some(c) = at(f.at)
    {
        shape = shape.stroke_with(square(c, 5.0), true, 1.5, LineCap::Butt, pal.guide);
    }
    shape
}

fn stroke(shape: Shape, pts: Vec<[f32; 2]>, width: f32, color: Color) -> Shape {
    if pts.len() >= 2 { shape.stroke_with(pts, false, width, LineCap::Round, color) } else { shape }
}

/// What the sketch lays over the picture: `at` puts a point of a plane (the plane's frame, the point in its own axes) on the canvas, `reach`
/// is how far a click reaches in the plane's millimetres.
fn overlay(doc: &FamilyDoc, pal: &Palette, at: &dyn Fn(&Frame, P2) -> Option<[f32; 2]>, reach: f64) -> Shape {
    let (Some(s), Some(family)) = (doc.sketch.form.as_ref(), doc.family()) else { return Shape::new() };
    let values = doc.sketch_values();
    let Some(frame) = s.frame(family, &values) else { return Shape::new() };
    let mut shape = Shape::new();
    for (f, polys) in s.other_parts(family, &values) {
        for poly in polys {
            shape = stroke(shape, poly.iter().filter_map(|q| at(&f, *q)).collect(), 1.5, ghost_ink());
        }
    }
    drawn(shape, s, pal, &|p| at(&frame, p), reach)
}

/// The document's canvas while a form is sketched: the view shown with the sketch laid over it, and the pointer the sketch's.
pub fn view(doc: &FamilyDoc, th: &Theme) -> El {
    let pal = Palette::dark();
    if doc.scene.on {
        let cam = doc.scene.camera();
        let shape = match &cam {
            Some(cam) => {
                overlay(doc, &pal, &|f: &Frame, h: P2| plane::in_3d(cam, f, h).map(|(x, y)| [x, y]), f64::from(REACH) / cam.scale.max(1e-9))
            }
            None => Shape::new(),
        };
        return scene::canvas(doc, th)
            .on_pointer_move_local(|s: &mut App, e, tx| s.family_sketch_hover(e.x, e.y, tx.mods().shift))
            .on_hover_change(|s: &mut App, over, _| {
                if !over {
                    s.family_sketch_leave();
                }
            })
            .on_drag(|s: &mut App, d, tx| {
                let (from, to) = ((d.start_x, d.start_y), (d.x, d.y));
                match (tx.button(), d.phase) {
                    (PointerButton::Middle, Phase::Down) => s.family_scene_grab(from, tx.mods().shift),
                    (PointerButton::Middle, Phase::Move) => s.family_scene_drag(d.dx, d.dy, false),
                    (PointerButton::Middle, Phase::Up) => s.family_scene_release(),
                    // The primary button orbits, and a press that hardly moved is a click on the plane.
                    (_, Phase::Down) => s.family_scene_grab(from, true),
                    (_, Phase::Move) => s.family_scene_drag(d.dx, d.dy, true),
                    (_, Phase::Up) if d.cancelled() => s.family_scene_release(),
                    (_, Phase::Up) => {
                        s.family_scene_release();
                        s.family_sketch_click_3d(from, to, tx.mods().shift);
                    }
                }
            })
            .child(layer("family-sketch-lines", shape));
    }
    let shape = match doc.views.current() {
        Some(made) => overlay(
            doc,
            &pal,
            &|f: &Frame, h: P2| {
                let (x, y) = plane::in_made(made, f, h);
                (x.is_finite() && y.is_finite()).then_some([x, y])
            },
            plane::reach_made(made),
        ),
        None => Shape::new(),
    };
    canvas::canvas(doc, th)
        .on_pointer_move_local(|s: &mut App, e, tx| s.family_sketch_hover(e.x, e.y, tx.mods().shift))
        .on_hover_change(|s: &mut App, over, _| {
            if !over {
                s.family_sketch_leave();
            }
        })
        .on_drag(|s: &mut App, d, tx| {
            let (from, to) = ((d.start_x, d.start_y), (d.x, d.y));
            match (tx.button(), d.phase) {
                (PointerButton::Middle, Phase::Move) => s.family_pan(d.dx, d.dy),
                (PointerButton::Middle, Phase::Up) => {}
                (PointerButton::Middle, Phase::Down) => s.family_grab(),
                (_, Phase::Down) => s.family_sketch_grab(from.0, from.1),
                (_, Phase::Move) => s.family_sketch_sweep(from, to),
                (_, Phase::Up) if d.cancelled() => s.family_sketch_cancel_drag(),
                (_, Phase::Up) => s.family_sketch_release(from, to, tx.mods().shift),
            }
        })
        .child(layer("family-sketch-lines", shape))
}

#[cfg(test)]
mod tests;
