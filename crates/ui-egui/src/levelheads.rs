//! The controls at the ends of a selected level's line in a section, an elevation or a callout of one: a tick box past each
//! head that shows it or hides it in that view, a button on the line that jogs it, and the jog's two points, which drag.
//! What the view keeps is the core's (`level_heads.rs`), each change one `level_head`. The right-click menu and Properties
//! offer the same.

use bimcraft_core::level_heads::{self, End, Jog, LevelEnds, MAX_ALONG, MAX_UP, Sides};
use bimcraft_core::model::{Id, Model};
use bimcraft_core::render::{self, LevelMark, View};
use bimcraft_i18n::msg;
use egui::accesskit::Role;
use egui::{Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::style::canvas_pal;
use crate::{BimApp, Sheet, Tool};

/// The side of a control's square, points.
pub(crate) const BOX: f32 = 16.0;
/// A jog dragged back within this of its line, mm on paper, is taken away.
const FLAT: f64 = 1.0;

/// The point of a jog in hand: the one it leaves the line at, or the one it comes to its head's height at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Point {
    Bend,
    Knee,
}

/// A jog's point being dragged, and the jog as it stands meanwhile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Held {
    level: Id,
    end: End,
    point: Point,
    jog: Jog,
}

/// What the right-click menu sets a level's heads to, in the view on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heads {
    At(Sides),
    AsType,
}

impl Heads {
    pub(crate) const ALL: [Heads; 4] = [Heads::At(Sides::Left), Heads::At(Sides::Right), Heads::At(Sides::Both), Heads::AsType];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Heads::At(side) => crate::leveltypes::side_name(side),
            Heads::AsType => t(msg!("As Type")),
        }
    }

    fn param(self) -> Value {
        match self {
            Heads::At(side) => json!(side),
            Heads::AsType => json!("type"),
        }
    }
}

/// `jog` with `point` at `at`, the head of its line's end being at `end` out along `out` and the line at `line` down the
/// screen, `mm` points to a millimetre of paper.
fn dragged(jog: Jog, point: Point, at: Pos2, end: (f32, f32), out: f32, mm: f32) -> Jog {
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let mm = f64::from(mm.max(1e-3));
    let inward = tenth(f64::from((end.0 - at.x) * out) / mm).clamp(0.0, MAX_ALONG);
    match point {
        Point::Bend => Jog { bend: inward.max(jog.knee), ..jog },
        Point::Knee => {
            let up = tenth(f64::from(end.1 - at.y) / mm).clamp(-MAX_UP, MAX_UP);
            Jog { knee: inward.min(jog.bend), up: if up.abs() < FLAT { 0.0 } else { up }, ..jog }
        }
    }
}

impl BimApp {
    /// The levels selected in the view on screen, when it is one that draws level heads; and the view.
    pub(crate) fn level_heads_in_hand(&self) -> Option<(Id, Vec<Id>)> {
        let Sheet::Section(view) = self.sheet else { return None };
        let m = &self.session.model;
        m.section_geometry(view)?;
        let levels: Vec<Id> = self.selection.iter().copied().filter(|id| m.level(*id).is_some()).collect();
        (!levels.is_empty()).then_some((view, levels))
    }

    /// What a selected level's ends stand off its line by in view `id`, points down the screen: its jogs.
    pub(crate) fn level_lifts(&self, id: Id, level: Id, ends: (f64, f64), view: &View) -> (f32, f32) {
        let m = &self.session.model;
        let own = level_heads::ends_of(m, id, level);
        let Some(line) = m.level(level).map(|l| view.px(bimcraft_core::geom::P2(0.0, l.elevation)).1) else { return (0.0, 0.0) };
        render::level_marks(m, id, level, ends, &own, view).map_or((0.0, 0.0), |[a, b]| (a.step.head.1 - line, b.step.head.1 - line))
    }

    /// The controls of the levels selected with Modify in section or elevation `id` in `rect` through `view`, `ends` being
    /// where each one's line starts and stops along the view's. What to paint over the view.
    pub(crate) fn level_head_controls(&mut self, ui: &Ui, rect: Rect, view: &View, id: Id, ends: &[(Id, (f64, f64))]) -> Vec<Shape> {
        if self.canvas.level_jog.is_some_and(|h| !self.selection.contains(&h.level)) {
            self.canvas.level_jog = None;
        }
        if self.tool != Tool::Modify || self.passive || self.sketch.is_some() {
            self.canvas.level_jog = None;
            return Vec::new();
        }
        let m = std::sync::Arc::clone(&self.session.model);
        let (mut shapes, mut taken) = (Vec::new(), Vec::new());
        for &(level, span) in ends {
            let Some(l) = m.level(level) else { continue };
            let mut own = level_heads::ends_of(&m, id, level);
            if let Some(h) = self.canvas.level_jog.filter(|h| h.level == level) {
                own.end_mut(h.end).jog = Some(h.jog);
            }
            let Some(marks) = render::level_marks(&m, id, level, span, &own, view) else { continue };
            let line = view.px(bimcraft_core::geom::P2(span.0, l.elevation)).1;
            let mut over = false;
            for mark in marks {
                over |= self.head_box(ui, rect, id, (level, &l.name), &mark, &mut taken, &mut shapes);
                over |= self.jog_points(ui, rect, id, (level, &l.name), &own, (&mark, line), &mut taken, &mut shapes);
            }
            // Which level a control is of, where several are close: its line, lit under them all.
            if over {
                let line = render::level_line(marks.map(|mark| mark.step)).into_iter().map(|q| rect.min + vec2(q.0, q.1)).collect();
                shapes.insert(0, Shape::line(line, Stroke::new(3.0, canvas_pal().hover)));
            }
        }
        shapes
    }

    /// The tick box past an end's head, or a box's width past the grip at its bare end; clear of those `taken`. Whether the
    /// pointer is over it.
    #[allow(clippy::too_many_arguments)]
    fn head_box(
        &mut self,
        ui: &Ui,
        rect: Rect,
        id: Id,
        (level, name): (Id, &str),
        mark: &LevelMark,
        taken: &mut Vec<Pos2>,
        shapes: &mut Vec<Shape>,
    ) -> bool {
        let out = mark.end.out() as f32;
        let past = if mark.on { mark.past + BOX } else { BOX * 2.0 };
        let at = rect.min + vec2(mark.step.head.0 + out * past, mark.step.head.1);
        // Never off the view, where a zoom puts the end near its edge; an end scrolled off takes its box with it.
        let end = rect.min.x + mark.step.head.0;
        if !rect.expand(BOX).contains(pos2(end, at.y)) {
            return false;
        }
        let room = rect.shrink(BOX * 0.75);
        let at = clear(pos2(at.x.clamp(room.left(), room.right().max(room.left())), at.y), out, taken, room);
        let r = control(ui, rect, at, (level, mark.end, "level head"));
        let label = match mark.end {
            End::Left => tf("Head at the left of {}", &[name]),
            End::Right => tf("Head at the right of {}", &[name]),
        };
        r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, mark.on, label.clone()));
        let over = r.hovered();
        shapes.extend(tick_box(at, mark.on, over));
        let r = r.on_hover_text(t(msg!(
            "Shows or hides the level's head at this end, in this view only. Set as the level's type has it, it follows the type again."
        )));
        if r.clicked() {
            self.run("level_head", json!({"view": id, "levels": [level], "end": mark.end.name(), "on": !mark.on}));
        }
        over
    }

    /// The button that jogs an end with a head, clear of those `taken`, or its jog's two points. Whether the pointer is over one.
    #[allow(clippy::too_many_arguments)]
    fn jog_points(
        &mut self,
        ui: &Ui,
        rect: Rect,
        id: Id,
        (level, name): (Id, &str),
        own: &LevelEnds,
        (mark, line): (&LevelMark, f32),
        taken: &mut Vec<Pos2>,
        shapes: &mut Vec<Shape>,
    ) -> bool {
        if !mark.on {
            return false;
        }
        let out = mark.end.out() as f32;
        let screen = |q: (f32, f32)| rect.min + vec2(q.0, q.1);
        let head = screen(mark.step.head);
        let (Some(jog), Some(drawn)) = (own.end(mark.end).jog, mark.step.jog) else {
            // On the line, clear of the grip at its end.
            let at = clear(head - vec2(out * 28.0, 0.0), -out, taken, rect);
            let r = control(ui, rect, at, (level, mark.end, "level jog"));
            let label = match mark.end {
                End::Left => tf("Jog the left end of {}", &[name]),
                End::Right => tf("Jog the right end of {}", &[name]),
            };
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label.clone()));
            let over = r.hovered();
            let ink = if over { canvas_pal().hover } else { canvas_pal().accent };
            let square = Rect::from_center_size(at, vec2(BOX, 14.0));
            shapes.push(Shape::rect_filled(square, 2.0, canvas_pal().surface));
            shapes.push(Shape::rect_stroke(square, 2.0, Stroke::new(1.0, ink), StrokeKind::Middle));
            let step = [vec2(-5.0, 3.0), vec2(-1.5, 3.0), vec2(1.5, -3.0), vec2(5.0, -3.0)].map(|d| at + vec2(d.x * out, d.y));
            shapes.push(Shape::line(step.to_vec(), Stroke::new(1.5, ink)));
            let r = r.on_hover_text(t(msg!(
                "Adds a jog: a step in the line that moves the head clear of the next one. The level stays at its height."
            )));
            if r.clicked() {
                self.run("level_head", json!({"view": id, "levels": [level], "end": mark.end.name(), "jog": true}));
            }
            return over;
        };
        let [bend, knee] = drawn.map(screen);
        if self.canvas.level_jog.is_some_and(|h| h.level == level && h.end == mark.end) {
            shapes.push(Shape::line(vec![bend, knee, head], Stroke::new(1.5, canvas_pal().accent)));
        }
        let mut over = false;
        for (point, at) in [(Point::Bend, bend), (Point::Knee, knee)] {
            taken.push(at);
            let r = control(ui, rect, at, (level, mark.end, point));
            let label = match point {
                Point::Bend => tf("Where the jog of {} leaves its line", &[name]),
                Point::Knee => tf("Where the jog of {} meets its head", &[name]),
            };
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label.clone()));
            over |= r.hovered();
            let held = self.canvas.level_jog.filter(|h| (h.level, h.end, h.point) == (level, mark.end, point));
            let ink = if r.hovered() || held.is_some() { canvas_pal().hover } else { canvas_pal().accent };
            shapes.push(Shape::circle_filled(at, 4.5, canvas_pal().surface));
            shapes.push(Shape::circle_stroke(at, 4.5, Stroke::new(1.5, ink)));
            let end = (head.x, rect.min.y + line);
            let now = ui.input(|i| i.pointer.latest_pos());
            if r.drag_started_by(egui::PointerButton::Primary) {
                self.canvas.level_jog = Some(Held { level, end: mark.end, point, jog });
            }
            if let Some(mut h) = held {
                if let Some(q) = now {
                    let to = dragged(h.jog, point, q, end, out, mark.mm);
                    // The line drawn this frame is the jog before it moved.
                    if to != h.jog {
                        h.jog = to;
                        ui.request_repaint();
                    }
                }
                self.canvas.level_jog = Some(h);
                if r.drag_stopped() {
                    self.canvas.level_jog = None;
                    let was = level_heads::ends_of(&self.session.model, id, level).end(mark.end).jog;
                    let to = if h.jog.up == 0.0 { json!(false) } else { json!(h.jog) };
                    if was != Some(h.jog) {
                        self.run("level_head", json!({"view": id, "levels": [level], "end": mark.end.name(), "jog": to}));
                    }
                }
            }
            r.on_hover_text(match point {
                Point::Bend => t(msg!("Drag along the line to move where the jog starts.")),
                Point::Knee => t(msg!("Drag to move the jog and its head. Back level with the line, the jog is taken away.")),
            });
        }
        over
    }

    /// Show Level Head, in the right-click menu: the selected levels' heads in the view on screen, as one command.
    pub(crate) fn set_level_heads(&mut self, heads: Heads) {
        if let Some((view, levels)) = self.level_heads_in_hand() {
            self.run("level_head", json!({"view": view, "levels": levels, "heads": heads.param()}));
        }
    }

    /// Add Jog and Remove Jog. Of several levels, Add Jog takes those whose heads print on another's.
    pub(crate) fn set_level_jogs(&mut self, on: bool) {
        if let Some((view, levels)) = self.level_heads_in_hand() {
            self.run("level_head", json!({"view": view, "levels": levels, "jog": on}));
        }
    }

    /// Whether some selected level's end in the view on screen has a jog, and whether some head there has none.
    pub(crate) fn level_jogs(&self) -> (bool, bool) {
        let Some((view, levels)) = self.level_heads_in_hand() else { return (false, false) };
        let m = &self.session.model;
        let ends: Vec<bool> = levels
            .iter()
            .filter_map(|&id| Some((level_heads::ends_of(m, view, id), m.level_type(m.level(id)?))))
            .flat_map(|(own, ty)| {
                End::ALL.into_iter().filter(|e| own.shows(&ty, *e)).map(|e| own.jog(&ty, e).is_some()).collect::<Vec<_>>()
            })
            .collect();
        (ends.contains(&true), ends.contains(&false))
    }

    /// The selected levels' heads in the view on screen, in Properties: a tick box for each end.
    pub(crate) fn level_head_rows(&mut self, ui: &mut Ui, m: &Model, ids: &[Id]) {
        let Some((view, levels)) = self.level_heads_in_hand().filter(|(_, levels)| ids.iter().all(|id| levels.contains(id))) else {
            return;
        };
        let group = msg!("Heads in This View");
        let open = !self.collapsed.contains(group);
        if crate::properties::group_header(ui, t(group), open) && !self.collapsed.remove(group) {
            self.collapsed.insert(group);
        }
        if !open {
            return;
        }
        let mut change = None;
        crate::properties::grid(ui, "level-heads", |ui| {
            for end in End::ALL {
                let shown: Vec<bool> = levels.iter().map(|&id| level_heads::shows(m, view, id, end)).collect();
                let mut on = shown.iter().all(|on| *on);
                let mixed = !on && shown.contains(&true);
                let label = ui.label(match end {
                    End::Left => t(msg!("Left Head")),
                    End::Right => t(msg!("Right Head")),
                });
                if ui.add(egui::Checkbox::new(&mut on, "").indeterminate(mixed)).labelled_by(label.id).changed() {
                    change = Some((end, on));
                }
                ui.end_row();
            }
        });
        if let Some((end, on)) = change {
            self.run("level_head", json!({"view": view, "levels": levels, "end": end.name(), "on": on}));
        }
    }
}

/// The tick box at the end of a datum's line, centred at `at`: ticked where it has its head, `over` while the pointer is on it.
/// An empty box is grey, as every tick box of the app: blue and hollow is a grip. Under the pointer, the tick to come.
pub(crate) fn tick_box(at: Pos2, on: bool, over: bool) -> Vec<Shape> {
    let ink = match (on, over) {
        (_, true) => canvas_pal().hover,
        (true, false) => canvas_pal().accent,
        (false, false) => canvas_pal().muted,
    };
    let square = Rect::from_center_size(at, vec2(12.0, 12.0));
    let mut shapes = vec![
        Shape::rect_filled(square, 2.0, if on { ink } else { canvas_pal().surface }),
        Shape::rect_stroke(square, 2.0, Stroke::new(if on { 1.5 } else { 1.0 }, ink), StrokeKind::Middle),
    ];
    if on || over {
        let tick = [vec2(-3.5, 0.0), vec2(-1.0, 2.8), vec2(3.5, -3.0)].map(|d| at + d);
        let ink = if on { canvas_pal().surface } else { ink.gamma_multiply(0.6) };
        shapes.push(Shape::line(tick.to_vec(), Stroke::new(1.8, ink)));
    }
    shapes
}

/// `at`, or the first place clear of the controls `taken`, a step at a time along `out` and, at the edge of `room`, back the
/// other way: every control at its own line's height, none on another. It is taken from here on.
fn clear(at: Pos2, out: f32, taken: &mut Vec<Pos2>, room: Rect) -> Pos2 {
    let step = BOX + 2.0;
    let free = |q: &Pos2| !taken.iter().any(|t| (t.x - q.x).abs() < BOX && (t.y - q.y).abs() < BOX);
    let along = |way: f32| (0..=taken.len()).map(move |i| at + vec2(way * step * i as f32, 0.0));
    let found = along(out).take_while(|q| room.contains(*q)).chain(along(-out)).find(free).unwrap_or(at);
    taken.push(found);
    found
}

/// A control at `at` over the view in `rect`: it takes a press and a drag from it, so neither reaches the view under it.
fn control(ui: &Ui, rect: Rect, at: Pos2, key: (Id, End, impl std::hash::Hash + std::fmt::Debug)) -> Response {
    let hit = Rect::from_center_size(at, vec2(BOX, BOX)).intersect(rect);
    ui.interact(hit, ui.scope_id().with((key.0, key.1.name(), key.2)), Sense::click_and_drag())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_on_each_other_step_out_and_back_in_at_the_edge() {
        let room = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 100.0));
        let mut taken = Vec::new();
        let at: Vec<f32> = (0..5).map(|i| clear(pos2(60.0, 50.0 + i as f32 * 3.0), 1.0, &mut taken, room).x).collect();
        assert_eq!(at, [60.0, 78.0, 96.0, 42.0, 24.0]);
        assert_eq!(clear(pos2(60.0, 80.0), 1.0, &mut taken, room).x, 60.0, "clear of them all by its height");
    }

    #[test]
    fn a_jogs_points_stay_in_order_and_in_range_and_a_flat_one_is_none() {
        let jog = Jog { bend: 10.0, knee: 5.0, up: 5.0 };
        let at = |point, x, y| dragged(jog, point, pos2(x, y), (100.0, 50.0), 1.0, 2.0);
        assert_eq!(at(Point::Bend, 60.0, 0.0), Jog { bend: 20.0, ..jog });
        assert_eq!(at(Point::Bend, 98.0, 0.0), Jog { bend: 5.0, ..jog }, "no nearer the end than the knee");
        assert_eq!(at(Point::Knee, 96.0, 70.0), Jog { knee: 2.0, up: -10.0, ..jog });
        assert_eq!(at(Point::Knee, 0.0, 51.0), Jog { knee: 10.0, up: 0.0, ..jog }, "no farther in than the bend, and flat");
        assert_eq!(at(Point::Knee, 500.0, -9000.0), Jog { knee: 0.0, up: MAX_UP, ..jog });
        // At the left, in is to the right.
        assert_eq!(dragged(jog, Point::Bend, pos2(140.0, 0.0), (100.0, 50.0), -1.0, 2.0).bend, 20.0);
    }
}
