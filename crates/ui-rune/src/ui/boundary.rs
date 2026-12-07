//! Sketch mode's elements over the plan (the removed contextual ribbon tab's): Finish and Cancel Edit Mode, the Draw panel's shapes
//! with Pick Lines and Pick Walls, Walls' Outline, the tool's Options Bar, the core's words on what is wrong, and the sketch laid over
//! the plan. Edit Boundary's button is here too, for one floor, ceiling, roof or shaft selected. A handler only calls a method of
//! `App` (`app/boundary.rs`).

use bimcraft_core::draw::Shape;
use bimcraft_core::geom::P2;
use bimcraft_i18n::msg;
use rune::tok::{self, Theme, type_};
use rune::{El, Tx, col, row, text};
use rune_kit::{Checkbox, Kit, TextInput};

use super::family::{bar_button, sketch_prompt, sketch_shape};
use super::options_bar;
use crate::app::App;
use crate::boundary::{Boundary, Of};
use crate::family::sketch::{GALLERY, REACH, SketchField};
use crate::lang::t;
use crate::paint::{Palette, rgb8};

/// How wide a typed box of the bars is, points.
const FIELD: f32 = 72.0;

fn button(key: &str, name: &str, lit: bool, th: &Theme, press: impl Fn(&mut App) + 'static) -> El {
    bar_button(key.to_string(), t(name).to_string(), lit, th, move |s: &mut App, _: &mut Tx| press(s))
}

fn panel(key: &'static str, th: &Theme) -> El {
    col().key(key).gap(4.0).padding(4.0).radius(8.0).fill(th.card).pin(Some(8.0), Some(8.0), None, None)
}

fn line() -> El {
    row().gap(4.0).center_y()
}

fn field(b: &Boundary, which: SketchField, name: &str, th: &Theme, kit: &Kit) -> El {
    let edit = match which {
        SketchField::Depth => &b.draft.fields.depth,
        SketchField::Sides => &b.draft.fields.sides,
        SketchField::Radius => &b.draft.fields.radius,
        SketchField::Offset => &b.draft.fields.offset,
    };
    let input = TextInput::new(edit).label(t(name).to_string()).width(Some(FIELD)).on_edit(move |s: &mut App| s.boundary_field(which));
    line().child(text(t(name).to_string()).font(type_::LABEL).color(th.text_secondary)).child(input.build(kit))
}

/// The Draw panel: the shapes a sketch takes, the two picks and Walls' Outline, in rows of six.
fn shapes(b: &Boundary, th: &Theme) -> Vec<El> {
    let mut buttons: Vec<El> = GALLERY
        .into_iter()
        .chain([Shape::PickLines, Shape::PickFaces])
        .map(|shape| {
            let name = if shape == Shape::PickFaces { msg!("Pick Walls") } else { shape.label() };
            let key = format!("boundary-shape-{shape:?}").to_lowercase();
            button(&key, name, b.draft.tool == Some(shape), th, move |s| s.boundary_tool(Some(shape)))
        })
        .collect();
    if matches!(b.of, Of::New("floor" | "floor_structural" | "roof")) {
        buttons.push(button("boundary-walls-outline", msg!("Walls' Outline"), false, th, App::boundary_walls_outline));
    }
    let mut rows = Vec::new();
    let mut rest = buttons.into_iter().peekable();
    while rest.peek().is_some() {
        rows.push(line().children(rest.by_ref().take(6).collect::<Vec<_>>()));
    }
    rows
}

/// What the tool in hand of the sketch lets a person set: Chain, a polygon's sides, a fixed radius, Offset, Pick Walls' core.
fn settings(b: &Boundary, th: &Theme, kit: &Kit) -> El {
    let mut out = line().key("boundary-settings");
    let tool = b.draft.tool;
    if tool.is_some_and(Shape::chains) {
        let on = b.draft.chain;
        out = out.child(Checkbox::new(on).label(t("Chain").to_string()).on_toggle(move |s: &mut App| s.boundary_chain(!on)).build(kit));
    }
    if matches!(tool, Some(Shape::Inscribed | Shape::Circumscribed)) {
        out = out.child(field(b, SketchField::Sides, "Sides", th, kit));
    }
    if matches!(tool, Some(Shape::Inscribed | Shape::Circumscribed | Shape::Circle | Shape::Fillet)) {
        let on = b.draft.radius_on;
        out = out
            .child(Checkbox::new(on).label(t("Radius").to_string()).on_toggle(move |s: &mut App| s.boundary_radius(!on)).build(kit))
            .child(field(b, SketchField::Radius, "Radius", th, kit));
    }
    if tool == Some(Shape::PickFaces) {
        let on = b.core;
        let name = t("Extend into wall (to core)").to_string();
        out = out.child(Checkbox::new(on).label(name).on_toggle(move |s: &mut App| s.boundary_core(!on)).build(kit));
    }
    if tool.is_some_and(Shape::takes_offset) {
        out = out.child(field(b, SketchField::Offset, "Offset", th, kit));
    }
    out
}

/// The bars over the plan: sketch mode's while a sketch is open, else Edit Boundary where it can be pressed.
pub fn bars(s: &App) -> Option<El> {
    let th = tok::theme(s.dark());
    let Some(b) = &s.boundary else {
        return s.can_edit_boundary().then(|| {
            panel("boundary-start", &th).child(button("boundary-edit", msg!("Edit Boundary"), false, &th, |s| {
                s.edit_boundary();
            }))
        });
    };
    let kit = Kit::neutral(s.dark());
    let mode = line()
        .child(text(t(b.title()).to_string()).key("boundary-title").font(type_::LABEL).color(th.text))
        .child(button("boundary-finish", msg!("Finish Edit Mode"), false, &th, |s| {
            s.finish_boundary();
        }))
        .child(button("boundary-cancel", msg!("Cancel Edit Mode"), false, &th, App::cancel_boundary));
    let modify = line().child(button("boundary-modify", msg!("Modify"), b.draft.tool.is_none(), &th, |s| s.boundary_tool(None))).child(
        button("boundary-delete", msg!("Delete"), false, &th, |s| {
            s.delete_selection();
        }),
    );
    let prompt = text(t(sketch_prompt(&b.draft)).to_string()).key("boundary-prompt").font(type_::LABEL).color(th.text_secondary);
    // The core's words, line by line: what is wrong, where, and that the lines are shown in red.
    let said = s.message.as_ref().map(|m| {
        col().key("boundary-error").gap(2.0).children(m.lines().map(|l| text(l.to_string()).font(type_::LABEL).color(rgb8(220, 50, 50))))
    });
    Some(
        panel("boundary-bar", &th)
            .child(mode)
            .children(shapes(b, &th))
            .child(modify)
            .child(settings(b, &th, &kit))
            .children(options_bar::column(s))
            .child(prompt)
            .children(said),
    )
}

/// The sketch laid over the plan: its lines (picked, hovered, wrong), a picked line's grips, the shape being drawn and its points.
pub fn lines(s: &App, pal: &Palette) -> Option<El> {
    let b = s.boundary.as_ref()?;
    let view = s.camera.view(s.size.0, s.size.1);
    let at = |p: P2| {
        let (x, y) = view.px(p);
        (x.is_finite() && y.is_finite()).then_some([x, y])
    };
    let shape = sketch_shape(rune::Shape::new(), &b.draft, pal, &at, f64::from(REACH) / view.scale.max(1e-9));
    Some(rune::canvas(shape).key("plan-sketch").inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
}

#[cfg(test)]
mod tests;
