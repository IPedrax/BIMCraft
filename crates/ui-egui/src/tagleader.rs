//! The leader of the tag selected alone: a grip at each end and one in its middle, to end it elsewhere, bend it or have it leave
//! another side of the words. What it draws is the core's ([`render::tag_leader`]).

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Tag};
use bimcraft_core::render::{self, View};
use egui::{Painter, PointerButton, Rect, Response, Stroke, StrokeKind, Ui, vec2};
use serde_json::{Value, json};

use crate::canvas::SNAP;
use crate::style::canvas_pal;
use crate::{BimApp, Status, Tool};

/// How near a grip a press takes it, points.
const REACH: f32 = 8.0;

/// What a grip of a leader moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    End,
    Bend,
    Words,
}

/// Its grips on leader `line`, from its end to its words: the bend's in the middle while it is straight.
fn grips(line: &[P2]) -> Option<[(Part, P2); 3]> {
    let (&end, &words) = (line.first()?, line.last()?);
    let bend = if line.len() > 2 { *line.get(1)? } else { (end + words) * 0.5 };
    Some([(Part::End, end), (Part::Bend, bend), (Part::Words, words)])
}

/// How far `p` is from the stretch `a` to `b`.
pub(crate) fn off_line(p: P2, a: P2, b: P2) -> f64 {
    let d = b - a;
    let along = if d.length() > 1e-9 { ((p - a).dot(d) / d.dot(d)).clamp(0.0, 1.0) } else { 0.0 };
    p.dist(a + d * along)
}

impl BimApp {
    /// The tag selected alone, with Modify, its leader's line in the plan `key` shown as `view`; none when it draws none.
    fn led_tag(&self, view: &View, key: Id) -> Option<(Id, &Tag, Vec<P2>)> {
        let m = &self.session.model;
        match (self.selection.as_slice(), &self.tool) {
            (&[id], Tool::Modify) => match m.elements.get(id) {
                Some(Element::Tag(t)) => Some((id, t, render::tag_leader(m, *view, t, key)?)),
                _ => None,
            },
            _ => None,
        }
    }

    /// What `part` of tag `t`'s leader, `line`, dropped on `to` asks of `modify`: near where it was at first, that again.
    fn led_to(&self, t: &Tag, line: &[P2], part: Part, to: P2, view: &View) -> Option<Value> {
        let m = &self.session.model;
        let (anchor, head) = m.tag_head(t)?;
        let near = SNAP / view.scale;
        let by = |p: P2| json!([p.0 - anchor.0, p.1 - anchor.1]);
        let (&end, &words) = (line.first()?, line.last()?);
        Some(match part {
            Part::End if to.dist(anchor) <= near => json!({"leader_end": null}),
            // On another of the kind, it names that one.
            Part::End => m.tag_host_at(t, to).map_or_else(|| json!({"leader_end": by(to)}), |other| json!({"host": other})),
            Part::Bend if off_line(to, end, words) <= near => json!({"leader_bend": null}),
            Part::Bend => json!({"leader_bend": by(to)}),
            Part::Words => json!({"leader_side": render::tag_side(m, *view, t, to - head)}),
        })
    }

    /// A drag from one of the selected tag's leader's grips moves it; let go, `modify` says so.
    pub(crate) fn tag_leader_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, (level, key): (Id, Id)) {
        let Some((id, tag, line)) = self.led_tag(view, key) else {
            self.tag_grip = None;
            return;
        };
        let Some(grips) = grips(&line) else { return };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let far = |p: P2| {
                let (x, y) = view.px(p);
                (rect.min + vec2(x, y)).distance(o)
            };
            // A press on the words themselves moves the tag, however small they are.
            let head = self.session.model.tag_head(tag).map(|(_, head)| head);
            let outside = head.zip(line.last()).is_some_and(|(head, words)| {
                let (a, b) = (view.px(head), view.px(*words));
                far(head) >= vec2(a.0 - b.0, a.1 - b.1).length() - 1.0
            });
            self.tag_grip = grips
                .into_iter()
                .map(|(part, p)| (part, far(p)))
                .filter(|&(part, d)| d <= REACH && (part != Part::Words || outside))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(part, _)| (id, part));
        }
        let Some((_, part)) = self.tag_grip.filter(|(of, _)| *of == id) else {
            self.tag_grip = None;
            return;
        };
        if response.drag_stopped() {
            self.tag_grip = None;
            if let Some(q) = ui.input(|i| i.pointer.latest_pos()) {
                let to = self.led_at(rect, view, level, part, (q.x, q.y));
                let ask = match self.session.model.elements.get(id) {
                    Some(Element::Tag(t)) => self.led_to(t, &line, part, to, view),
                    _ => None,
                };
                self.snap_once = None;
                if let Some(mut p) = ask {
                    p["id"] = json!(id);
                    let other = p["host"].as_u64().map(|other| other as Id);
                    if self.run("modify", p).is_some()
                        && let Some(text) = other.and_then(|other| self.names_now(other))
                    {
                        self.status = Status { text, error: false, folders: Vec::new() };
                    }
                }
            }
        }
    }

    /// What the tag whose leader's end is dragged to `q` on the screen would name there instead, to light.
    pub(crate) fn led_to_name(&self, rect: Rect, view: &View, (level, key): (Id, Id), q: (f32, f32)) -> Option<Id> {
        let (id, t, line) = self.led_tag(view, key)?;
        self.tag_grip.filter(|grip| *grip == (id, Part::End))?;
        let to = self.led_at(rect, view, level, Part::End, q);
        self.led_to(t, &line, Part::End, to, view)?["host"].as_u64().map(|other| other as Id)
    }

    /// Esc while a grip is held lets it go, its tag still selected. Whether one was.
    pub(crate) fn cancel_tag_grip(&mut self) -> bool {
        self.tag_grip.take().is_some()
    }

    /// Where a grip dragged to `q` on the screen is: an end snaps, a bend and a side go where they're put.
    fn led_at(&self, rect: Rect, view: &View, level: Id, part: Part, q: (f32, f32)) -> P2 {
        let at = (q.0 - rect.min.x, q.1 - rect.min.y);
        if part == Part::End { self.snap(&self.session.model, level, view, at, &[], false).at } else { view.mm(at) }
    }

    /// The selected tag's leader's grips, and while one is dragged, the leader as it would be.
    pub(crate) fn tag_leader_overlay(&self, p: &Painter, rect: Rect, view: &View, (level, key): (Id, Id), pointer: Option<(f32, f32)>) {
        // While the tag itself is dragged, the drag shows where its leader goes.
        if self.canvas.moving_from().is_some() {
            return;
        }
        let Some((id, t, line)) = self.led_tag(view, key) else { return };
        let at = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        let held = self.tag_grip.filter(|(of, _)| *of == id).map(|(_, part)| part);
        let mut shown = line.clone();
        if let (Some(part), Some(q)) = (held, pointer) {
            let to = self.led_at(rect, view, level, part, q);
            // As the change would leave it, worked out as the drawing does.
            let mut next = t.clone();
            if let (Some(ask), Some((anchor, _))) = (self.led_to(t, &line, part, to, view), self.session.model.tag_head(t)) {
                let by = Some(to - anchor);
                match part {
                    Part::End => next.leader_end = by.filter(|_| ask["leader_end"].is_array() || ask["host"].is_number()),
                    Part::Bend => next.leader_bend = by.filter(|_| !ask["leader_bend"].is_null()),
                    Part::Words => next.leader_side = serde_json::from_value(ask["leader_side"].clone()).ok(),
                }
            }
            shown = render::tag_leader(&self.session.model, *view, &next, key).unwrap_or(line);
            for pair in shown.windows(2) {
                if let &[a, b] = pair {
                    p.line_segment([at(a), at(b)], Stroke::new(1.5, canvas_pal().accent));
                }
            }
        }
        for (part, q) in grips(&shown).into_iter().flatten() {
            let r = Rect::from_center_size(at(q), vec2(9.0, 9.0));
            let round = if part == Part::Bend { 4.5 } else { 1.0 };
            p.rect_filled(r, round, if held == Some(part) { canvas_pal().accent } else { canvas_pal().surface });
            p.rect_stroke(r, round, Stroke::new(1.5, canvas_pal().accent), StrokeKind::Middle);
        }
    }

    /// The selected tags whose leader is bent, or ends off the point it names: `field` is `leader_bend` or `leader_end`.
    pub(crate) fn led_tags(&self, field: &str) -> Vec<Id> {
        let has = |t: &Tag| if field == "leader_bend" { t.leader_bend.is_some() } else { t.leader_end.is_some() };
        let m = &self.session.model;
        self.selection.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::Tag(t)) if has(t))).collect()
    }
}
