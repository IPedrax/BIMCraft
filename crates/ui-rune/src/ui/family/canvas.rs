//! The document's canvas (slice 2): the plan or elevation shown, as the project's section canvas shows its own: an elevation's
//! hidden-line picture under the drawing as Rune shapes, what is selected and what the pointer is over drawn over it as strokes, and the
//! box being dragged. The primary button picks or drags out a box, the middle one pans, the wheel zooms about the pointer. The kept
//! shapes are one element while the view is the same (`memo`), so a pointer that only moves over the canvas builds the small layers.

use bimcraft_core::family::select::Picked;
use bimcraft_core::render::{PAPER, Rgb};
use rune::tok::{Theme, type_};
use rune::{Color, El, LineCap, Phase, PointerButton, Shape, canvas as shapes, el, memo, text};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::select::How;
use crate::lang::t;
use crate::paint::{self, Palette};

fn layer(key: &'static str, shape: Shape) -> El {
    shapes(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// What `items` are drawn with, as strokes of `width` in `color`.
fn strokes(doc: &FamilyDoc, items: &[Picked], width: f32, color: Color) -> Shape {
    let mut shape = Shape::new();
    if let Some(made) = doc.views.current() {
        let scene = made.scene();
        for p in items {
            for [a, b] in scene.pieces(*p) {
                shape = shape.stroke_with(vec![[a.0, a.1], [b.0, b.1]], false, width, LineCap::Round, color);
            }
        }
    }
    shape
}

/// The family's insertion point where the view shows it (O1): a ring with a cross through it.
fn origin(doc: &FamilyDoc) -> Shape {
    let Some(m) = doc.views.current() else { return Shape::new() };
    let Some(at) = crate::family::scene::origin(&m.family) else { return Shape::new() };
    let (x, y) = m.lines.view.px(m.staged.to_view(m.which, at));
    if x.is_finite() && y.is_finite() { super::scene::origin_ring([x, y]) } else { Shape::new() }
}

pub fn canvas(doc: &FamilyDoc, _th: &Theme) -> El {
    let views = &doc.views;
    let pal = Palette::dark();
    let made = views.current();
    // The drawing is made for the size the view had, which the shapes are cut to.
    let size = made.map_or(views.size, |m| (m.lines.view.width as f32, m.lines.view.height as f32));
    let base = memo("family-base", (doc.id.0, views.revision, size.0.to_bits(), size.1.to_bits(), made.is_some()), || {
        layer("family-base", made.map(|m| paint::base(&m.lines.drawing, size, false).shape).unwrap_or_default())
    });
    let picture = made
        .filter(|m| m.lines.picture.is_some())
        .map(|_| el().key("family-picture").inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels(&views.pixels));
    let hovered: Vec<Picked> = views.hover.filter(|h| !doc.selection.contains(*h)).into_iter().collect();
    let world = el()
        .key("family-world")
        .inert()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .children(picture)
        .child(base)
        .child(layer("family-selected", strokes(doc, doc.selection.items(), 2.5, pal.accent)))
        .child(layer("family-hovered", strokes(doc, &hovered, 2.0, pal.hover)))
        .child(layer("family-origin", origin(doc)));
    let band = match &views.rubber {
        Some(r) => layer("family-rubber", paint::rubber(r, &pal).shape),
        None => layer("family-rubber", Shape::new()),
    };
    // What the view is waiting for, or why it could not be made.
    let note = match (&views.error, made) {
        (Some(why), _) => Some(why.clone()),
        (None, None) => Some(t("Making the view...").to_string()),
        _ => None,
    };
    el().key("family-canvas")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(paint::ink(PAPER, false))
        .clip_soft(0.0)
        .on_layout(|s: &mut App, r| s.family_resize(r[2], r[3]))
        .on_pointer_move_local(|s: &mut App, e, tx| {
            // What a tool in hand draws to, and Shift for what it keeps square (slice 6).
            s.family_tool_hold(tx.mods().shift);
            s.family_tool_hover(e.x, e.y);
            s.family_hover(e.x, e.y)
        })
        .on_hover_change(|s: &mut App, over, _| {
            if !over {
                s.family_leave();
                s.family_tool_leave();
            }
        })
        .on_wheel(|s: &mut App, e, _| {
            s.family_zoom(e.x, e.y, f64::from((e.dy * 0.002).exp()));
            true
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(|s: &mut App, d, tx| {
            let (from, to) = ((d.start_x, d.start_y), (d.x, d.y));
            // A handle, a grip, a padlock or a dimension tool takes the press before the view picks or drags a box (slice 7).
            let m = tx.mods();
            let mine = !matches!(tx.button(), PointerButton::Middle)
                && s.family_gesture(super::handles::gesture(d.phase, d.cancelled()), from, to, How::of(m.shift, m.cmd));
            if mine {
                return;
            }
            match (tx.button(), d.phase) {
                (PointerButton::Middle, Phase::Move) => s.family_pan(d.dx, d.dy),
                (PointerButton::Middle, Phase::Up) => {}
                // Only the primary button presses a tool: a pan (the middle button) must not select, nor leave a press for Escape to eat.
                // Shift is read here too, because the tool otherwise only sees it on a move.
                (PointerButton::Primary, Phase::Down) => {
                    s.family_grab();
                    let m = tx.mods();
                    s.family_tool_hold(m.shift);
                    s.family_tool_press(from, How::of(m.shift, m.cmd));
                }
                (_, Phase::Down) => s.family_grab(),
                // A tool in hand, or a drag from an element that moves the selection, takes the pointer: no box is dragged out (slice 6).
                (_, Phase::Move) => {
                    s.family_tool_hold(tx.mods().shift);
                    if !s.family_tool_sweep(from, to) {
                        s.family_sweep(from, to);
                    }
                }
                (_, Phase::Up) if d.cancelled() => {
                    s.family_tool_cancel();
                    s.family_cancel();
                }
                (_, Phase::Up) => {
                    let m = tx.mods();
                    let how = How::of(m.shift, m.cmd);
                    if !s.family_tool_release(from, to, how) {
                        s.family_release(from, to, how);
                    }
                }
            }
        })
        .child(world)
        .child(band)
        .children(note.map(|n| {
            text(n).key("family-note").font(type_::BODY).color(paint::ink(Rgb(70, 70, 70), false)).inert().pin(
                Some(12.0),
                Some(12.0),
                None,
                None,
            )
        }))
}
