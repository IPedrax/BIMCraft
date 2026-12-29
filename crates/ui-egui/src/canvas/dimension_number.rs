//! The grip on a selected dimension's numbers, and what a number snaps to while it is dragged by it or by itself.

use super::*;

/// How far a number's grip stands off the end of the number, and half its size, px.
const GRIP_OFF: f32 = 8.0;
const GRIP_HALF: f32 = 4.0;

/// How far the pointer goes before a number leaves its place, px: a press alone never moves it.
const STARTS: f64 = 2.0;

/// Covers the line from `a` to `b` in the paper's colour, but not where it crosses `keep`.
pub(super) fn cover_line(p: &Painter, a: Pos2, b: Pos2, keep: &[Rect]) {
    let steps = ((b - a).length() / 2.0).ceil().clamp(1.0, 2000.0);
    let at = |k: f32| a + (b - a) * (k / steps);
    let mut k = 0.0;
    while k < steps {
        let (from, to) = (at(k), at(k + 1.0));
        if !keep.iter().any(|r| r.contains(from) || r.contains(to)) {
            p.line_segment([from, to], Stroke::new(3.0, color(render::PAPER)));
        }
        k += 1.0;
    }
}

impl DimensionTextDrag {
    /// How many guides hold it.
    #[cfg(test)]
    pub(crate) fn guides(&self) -> usize {
        self.snap.guides.iter().flatten().count()
    }
}

/// A number being dragged, as the drawing letters it: across the page or up it, and as large, but never under the size of the
/// field it is at rest. `size` is the room it takes on the screen, `old` the room the drawn one takes, covered meanwhile.
pub(super) struct Dragged {
    pub(super) size: Vec2,
    pub(super) old: Vec2,
    galley: std::sync::Arc<egui::Galley>,
    angle: f32,
}

impl Dragged {
    pub(super) fn of(p: &Painter, view: &View, place: &render::DimensionLabel, label: &str) -> Self {
        let lay = |size: f32| p.layout_no_wrap(label.to_string(), FontId::proportional(size), pal().accent);
        let [wide, high] = place.size.map(|v| (v * view.scale) as f32);
        // By its width, and by its height where what goes over or under it is wider.
        let size = (12.0 * wide / lay(12.0).size().x.max(1.0)).min(high * 1.5).clamp(12.0, 200.0);
        let galley = lay(size);
        let (a, b) = (view.px(place.at), view.px(place.at + place.along * place.size[0].max(1.0)));
        let dir = vec2(b.0 - a.0, b.1 - a.1).normalized();
        let turned = |v: Vec2| vec2(v.x * dir.x.abs() + v.y * dir.y.abs(), v.x * dir.y.abs() + v.y * dir.x.abs());
        Self {
            size: turned(galley.size() + vec2(6.0, 0.0)),
            // Its ground and highlight with it, up to the dimension line and no further.
            old: turned(vec2(wide, high) + Vec2::splat(high * 0.72)),
            galley,
            angle: dir.y.atan2(dir.x),
        }
    }

    pub(super) fn paint(self, p: &Painter, at: Pos2) {
        let corner = at - self.galley.size() / 2.0;
        p.add(egui::epaint::TextShape::new(corner, self.galley, pal().accent).with_angle_and_anchor(self.angle, Align2::CENTER_CENTER));
    }
}

impl BimApp {
    /// The number being dragged with the pointer at pixel `q`, held by what it snaps to ([`render::TextSnaps`]) unless the
    /// alignment guides are off.
    pub(super) fn dimension_number_at(&self, view: &View, mut drag: DimensionTextDrag, q: (f32, f32)) -> DimensionTextDrag {
        let moved = view.mm(q) - drag.from;
        drag.now = drag.base + moved;
        drag.snap = render::TextSnap::default();
        let snaps = self.snaps_now();
        if moved.length() * view.scale <= STARTS {
            drag.now = drag.base;
        } else if snaps.alignment_guides
            && let Some(to) = &self.canvas.dimension_text_snaps
        {
            drag.snap = to.at(drag.now, f64::from(snaps.alignment_tolerance) / view.scale);
            drag.now = drag.snap.offset;
        }
        drag
    }

    /// The guides holding the number being dragged, whose centre is at `at`: thin lines from what it lines up with.
    pub(super) fn dimension_number_guides(&self, p: &Painter, rect: Rect, view: &View, drag: &DimensionTextDrag, at: P2) {
        let screen = |q: P2| pos(rect.min, view.px(q));
        let guides: Vec<AlignmentResult> = drag
            .snap
            .guides
            .into_iter()
            .flatten()
            .map(|(from, along)| {
                // Away from its source, so its tail runs on past the number.
                let along = if (at - from).dot(along) < 0.0 { along * -1.0 } else { along };
                AlignmentResult {
                    snapped_point: at,
                    guide_line: bimcraft_core::alignment::GuideLine { from, to: at },
                    reference_point: from,
                    axis: AlignmentAxis::Collinear { along },
                    kind: bimcraft_core::alignment::ReferenceType::Midpoint,
                    wall_id: None,
                }
            })
            .collect();
        let look = GuideLook::of(p, self.refined_guides());
        p.extend(alignment_shapes(&guides, screen, |d| screen(at + d) - screen(at), look));
    }

    /// The grips of the selected dimension's numbers, one at an end of each, which a drag moves the number by.
    pub(crate) fn dimension_number_grips(&mut self, ui: &mut Ui, m: &Model, view: &View, rect: Rect, key: Id) {
        let &[id] = self.selection.as_slice() else { return };
        let Some(e @ Element::Dimension(d)) = m.elements.get(id) else { return };
        if self.tool != Tool::Modify
            || self.passive
            || d.alignment
            || self.dimension_refs_edit.is_some()
            || self.canvas.dimension_text_drag.is_some()
            || !m.annotation_in(e, key, matches!(self.sheet, Sheet::Ceiling(_)))
            || bimcraft_core::groups::held(m, &[id], self.session.group_scope().as_ref()).is_some()
        {
            return;
        }
        let p = ui.painter_at(rect);
        let screen = |q: P2| pos(rect.min, view.px(q));
        let places = render::dimension_text_places(m, d);
        let labels = m.dimension_labels(d);
        // What a grip keeps clear of: where the witness lines meet the dimension line, the equality control and the other numbers.
        let (n, cross) = match d.kind {
            DimKind::Aligned | DimKind::Linear => m.crossings(d),
            _ => (P2(1.0, 0.0), Vec::new()),
        };
        let mut taken: Vec<Pos2> = cross.iter().map(|(s, _)| screen(d.at + n * *s)).collect();
        taken.extend(dimension_drag::witness_grips(m, d).map(|(at, ..)| screen(at)));
        if let ([(first, _), .., (last, _)], true) = (cross.as_slice(), cross.len() > 2) {
            taken.push(eq_chip(&p, m, d, d.at + n * ((first + last) / 2.0), view, rect, true).1.center());
        }
        for (i, (place, label)) in places.iter().zip(&labels).enumerate() {
            if matches!(&self.dim_edit, Some((eid, ei, _)) if (*eid, *ei) == (id, i)) {
                continue;
            }
            let at = screen(place.at);
            // Past the end of the number as it is drawn, and of its field, which reads across the screen at one size.
            let dir = (screen(place.at + place.along * place.size[0].max(1.0)) - at).normalized();
            let field = p.layout_no_wrap(label.clone(), FontId::proportional(12.0), pal().accent).size() + vec2(10.0, 4.0);
            let half = ((place.size[0] * view.scale) as f32).max(field.x * dir.x.abs() + field.y * dir.y.abs()) / 2.0;
            let ends = [at - dir * (half + GRIP_OFF), at + dir * (half + GRIP_OFF)];
            let clear = |q: Pos2| {
                let others = places.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, o)| screen(o.at));
                taken.iter().copied().chain(others).map(|t| t.distance(q)).fold(f32::INFINITY, f32::min)
            };
            let grip = if clear(ends[1]) > clear(ends[0]) + 1.0 { ends[1] } else { ends[0] };
            let r = ui.interact(
                Rect::from_center_size(grip, Vec2::splat(2.0 * GRIP_HALF + 5.0)),
                ui.scope_id().with(("dimension number grip", id, i)),
                Sense::click_and_drag(),
            );
            r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Move number {}", &[label])));
            if r.hovered() || r.dragged() {
                self.over_dimension_control = true;
            }
            let ink = if r.hovered() || r.dragged() { pal().hover } else { pal().accent };
            // Square, apart from the round grips a witness line has.
            let mark = Rect::from_center_size(grip, Vec2::splat(2.0 * GRIP_HALF - 1.0));
            p.rect(mark, 1.0, color(render::PAPER), Stroke::new(1.5, ink), StrokeKind::Middle);
            if r.drag_started_by(PointerButton::Primary) {
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(grip);
                self.hold_dimension_number(m, key, id, i, view.mm((from.x - rect.min.x, from.y - rect.min.y)), place);
            }
            r.on_hover_text(t(
                "Drag to move this number. It snaps to its dimension line, its middle, its own place and other moved numbers",
            ));
        }
    }

    /// Takes hold of number `segment` of dimension `id`, shown at `place` in the view `key`, at the model point `from`.
    pub(super) fn hold_dimension_number(&mut self, m: &Model, key: Id, id: Id, segment: usize, from: P2, place: &render::DimensionLabel) {
        let base = place.at - place.base;
        self.canvas.dimension_text_snaps = render::TextSnaps::of(m, id, segment, key, matches!(self.sheet, Sheet::Ceiling(_)));
        self.canvas.dimension_text_drag = Some(DimensionTextDrag { id, segment, from, base, now: base, snap: render::TextSnap::default() });
        self.over_dimension_control = true;
    }
}
