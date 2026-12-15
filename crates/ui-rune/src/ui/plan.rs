//! The plan canvas. The drawing's shapes are one element kept while the drawing is the same (`memo`, keyed by the drawing's
//! revision and the canvas's size), so a pointer that only moves over it re-runs nothing but the small layer that lights what is
//! under it. The canvas itself is the element that hears the pointer, the wheel and the drag; the layers are inert, so the
//! events reach it through them. The primary button picks (a click) or drags out a box; the middle button pans. The layers sit in one
//! `world` element that the camera moves through Rune's live offset and scale, so a wheel notch or a pan costs no drawing by the core:
//! the plan on screen is the last drawing, moved, until the camera is still (`App::settle_if_still`, from `ui::poll`).

use std::collections::HashSet;
use std::time::Duration;

use rune::tok::type_;
use rune::{El, Phase, PointerButton, Shape, Tx, canvas, el, memo, text};

use super::{draw_bar, options_bar, tempdim};
use crate::app::{App, CameraMode, PlanMode};
use crate::paint::{self, Palette};
use crate::select::How;
use bimcraft_core::geom::P2;

/// Asks for a frame when the plan, moved through the live offset and scale, is due to be drawn exactly (nothing in `Exact`).
fn settle_soon(s: &App, tx: &mut Tx) {
    if let Some(due) = s.settle_in() {
        tx.wake_after(Duration::from_secs_f64(due));
    }
}

fn layer(key: &'static str, shape: Shape) -> El {
    canvas(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// [`layer`] whose box hangs `at` points outside the canvas on every side, for the live plan's base with its margin.
fn layer_at(key: &'static str, shape: Shape, at: (f32, f32)) -> El {
    canvas(shape).key(key).inert().pin(Some(at.0), Some(at.1), Some(at.0), Some(at.1))
}

/// What the pointer is on, as a name beside the glyph of the snap: pinned a little right of and below it, as egui's canvas tags it.
fn tag(s: &App, pal: &Palette) -> Option<El> {
    let l = s.landing.as_ref()?;
    let name = l.tag()?;
    let (x, y) = s.camera.view(s.size.0, s.size.1).px(l.at);
    if !(x.is_finite() && y.is_finite()) {
        return None;
    }
    Some(text(name).key("plan-snap-tag").font(type_::LABEL).color(pal.accent).inert().pin(Some(x + 12.0), Some(y + 14.0), None, None))
}

pub fn plan(s: &App) -> El {
    let pal = Palette::dark();
    let size = s.size;
    let live = s.cam == CameraMode::Live;
    let margin = (size.0 * paint::BASE_MARGIN, size.1 * paint::BASE_MARGIN);
    let base = match s.mode {
        PlanMode::Shapes => memo("plan-base", (s.revision, size.0.to_bits(), size.1.to_bits(), live), || {
            let d = s.drawing.as_ref();
            if live {
                layer_at("plan-base", d.map(|d| paint::base_margin(d, size, true).shape).unwrap_or_default(), (-margin.0, -margin.1))
            } else {
                layer("plan-base", d.map(|d| paint::base(d, size, true).shape).unwrap_or_default())
            }
        }),
        // The image is replaced by `App::redraw` and shows without the view running again.
        PlanMode::Pixels => el().key("plan-base").inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).pixels(&s.pixels),
    };
    let selected: HashSet<_> = s.selection.iter().copied().collect();
    let hovered: HashSet<_> = s.hovered.filter(|h| !selected.contains(h)).into_iter().collect();
    let lit = |key: &'static str, owners: &HashSet<u64>, color, fill| match &s.drawing {
        Some(d) => layer(key, paint::lit(d, size, owners, color, fill).shape),
        None => layer(key, Shape::new()),
    };
    let band = match &s.rubber {
        Some(r) => layer("plan-rubber", paint::rubber(r, &pal).shape),
        None => layer("plan-rubber", Shape::new()),
    };
    // What a pick shows follows the camera as it is now, so it sits outside the world the live camera moves. It is there only with a tool
    // in hand: with none, the plan's elements are as they were before, which the measurements in docs/areas/rune-ui.md were made on.
    let snap = s
        .tool
        .is_some()
        .then(|| layer("plan-snap", paint::over(&s.picked, s.landing.as_ref(), &s.camera.view(size.0, size.1), &pal).shape));
    // What the next click would make with a shape in hand: there only while there is a shape to show.
    let shape = s.shape_preview();
    let ghost = (!shape.is_empty()).then(|| layer("plan-ghost", paint::ghost(&shape, &s.camera.view(size.0, size.1), &pal).shape));
    // What a door, a window or a column would be where the pointer is, as the plan draws it.
    let stands =
        s.stands().map(|(d, id)| layer("plan-stands", paint::lit(&d, size, &HashSet::from([id]), pal.accent, pal.accent_fill).shape));
    // The selection dragged, where it would stand: its own lines moved by what the drag comes to.
    let moved = s.drag_move_by().and_then(|by| {
        let d = s.drawing.as_ref()?;
        let view = s.camera.view(size.0, size.1);
        let (a, b) = (view.px(P2(0.0, 0.0)), view.px(by));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        (dx.is_finite() && dy.is_finite()).then(|| {
            layer("plan-moved", paint::lit(d, size, &selected, pal.accent, pal.accent_fill).shape).pin(
                Some(dx),
                Some(dy),
                Some(-dx),
                Some(-dy),
            )
        })
    });
    // The extent of the section or elevation selected alone, with its grips.
    let extent = s
        .view_extent_shown()
        .map(|(v, held)| layer("plan-view-extent", paint::view_extent(&v, held, &s.camera.view(size.0, size.1), &pal).shape));
    // The grips of the element selected alone, and the reading of the end being dragged: there only while there is something to show.
    let grips = s.grips_shown().map(|g| {
        let live = g.held.map(|h| usize::from(!h.start));
        layer("plan-grips", paint::handles(g.ends, live, &s.camera.view(size.0, size.1), &pal).shape)
    });
    let grip_tag = s.grip_reading().and_then(|(at, words)| {
        let (x, y) = s.camera.view(size.0, size.1).px(at);
        (x.is_finite() && y.is_finite()).then(|| {
            text(words).key("plan-grip-tag").font(type_::LABEL).color(pal.accent).inert().pin(Some(x + 12.0), Some(y - 24.0), None, None)
        })
    });
    // The eight grips of a framing system selected alone.
    let framing_grips = s
        .framing_grips_shown()
        .map(|(points, live)| layer("plan-framing-grips", paint::grips_at(&points, live, &s.camera.view(size.0, size.1), &pal).shape));
    let mut layers =
        vec![base, lit("plan-selected", &selected, pal.accent, pal.accent_fill), lit("plan-hovered", &hovered, pal.hover, pal.hover_fill)];
    // What the others of a Co-Work session have selected or just changed, in their colours.
    if let Some(d) = &s.drawing {
        layers.extend(super::cowork::lit(s, d, size));
    }
    // An underlay is another view drawn under the plan's lines, or over them (`App::underlaid`).
    if let Some((drawing, front)) = &s.underlaid {
        let under = memo("plan-underlay", (s.revision, size.0.to_bits(), size.1.to_bits()), || {
            layer("plan-underlay", paint::base(drawing, size, true).shape)
        });
        layers.insert(usize::from(*front), under);
    }
    // In `Live` the layers sit in one element the camera moves; in `Exact` they are the canvas's own children, as they were before the
    // live camera: with the wrapper bound at rest, a wheel notch over the house cost about twice as much on Linux's CPU renderer
    // (docs/areas/rune-ui.md, run 45532642548 against e282db8d6).
    let world = match s.cam {
        CameraMode::Live => vec![
            el().key("plan-world")
                .inert()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .live_offset(&s.live_offset)
                .live_scale(&s.live_scale)
                .children(layers),
        ],
        CameraMode::Exact => layers,
    };
    el().key("plan")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(pal.paper)
        .clip_soft(0.0)
        .on_layout(|s: &mut App, r| s.resize(r[2], r[3]))
        .on_pointer_move_local(|s: &mut App, e, tx| {
            s.square = tx.mods().shift;
            s.hover(e.x, e.y);
        })
        .on_secondary_press(|s: &mut App, p, _| s.open_menu(p.x, p.y))
        .on_hover_change(|s: &mut App, over, _| {
            if !over {
                s.leave();
            }
        })
        .on_wheel(|s: &mut App, e, tx| {
            s.tick(tx.clock());
            let factor = (e.dy * 0.002).exp();
            if s.cam == CameraMode::Live {
                s.zoom_smooth(e.x, e.y, factor);
                tx.wake_after(Duration::from_millis(16));
            } else {
                s.zoom(e.x, e.y, factor);
            }
            settle_soon(s, tx);
            true
        })
        .pointer_buttons([PointerButton::Middle])
        .on_drag(|s: &mut App, d, tx| {
            let (from, to) = ((d.start_x, d.start_y), (d.x, d.y));
            s.tick(tx.clock());
            match (tx.button(), d.phase) {
                (PointerButton::Middle, Phase::Move) => {
                    s.drag(d.dx, d.dy);
                    settle_soon(s, tx);
                }
                (PointerButton::Middle, Phase::Up) => s.settle_view(),
                // A press on an end of the element selected alone is the drag of that end, not a click or a box.
                (PointerButton::Primary, Phase::Down) => {
                    if !s.grip_down(d.x, d.y) {
                        s.grab();
                    }
                    // A press on an element with nothing in hand is the selection's drag once it goes past a click.
                    s.drag_move_press((d.x, d.y));
                }
                (_, Phase::Down) => s.grab(),
                (_, Phase::Move) if s.gripping() => s.grip_move(d.x, d.y, tx.mods().cmd),
                (_, Phase::Up) if s.gripping() => s.grip_up(d.cancelled()),
                (_, Phase::Move) => {
                    s.sweep(from, to);
                    settle_soon(s, tx);
                }
                (_, Phase::Up) if d.cancelled() => s.cancel_press(),
                (_, Phase::Up) => {
                    let m = tx.mods();
                    s.release(from, to, How::of(m.shift, m.cmd));
                }
            }
        })
        .children(world)
        .child(band)
        // The others' pointers, with their names, at the camera as it is now.
        .children(super::cowork::pointers(s, |p| s.camera.view(size.0, size.1).px(p)))
        .children(snap)
        .children(ghost)
        .children(moved)
        .children(extent)
        .children(stands)
        .children(tag(s, &pal))
        .children(grips)
        .children(framing_grips)
        .children(grip_tag)
        .children(tempdim::dimensions(s, &pal))
        .children(draw_bar::bar(s))
        .children(options_bar::bar(s))
}
