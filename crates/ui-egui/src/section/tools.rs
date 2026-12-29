//! Vertical drawing tools share the core's plane and reference resolver. Model XY never receives
//! a section cursor position; all mutations use the same commands as CLI/MCP.
use super::*;
use crate::canvas::{Place, half_toned, paint};
use bimcraft_core::{
    draw::Shape,
    drawing_plane,
    model::{Dimension, Element},
};

impl BimApp {
    /// Where a point picked at `q` lands in section or elevation `id`: on what the view draws of its own, the levels and grids
    /// across it and the lines of `hovered`, the model element under the cursor (`drawing_plane::snap`), as Manage > Snaps
    /// says; else on the background grid while it snaps; else on the nearest step the core rounds a free point to (10 mm, finer
    /// zoomed in, none with Snaps Off: `snap::step`).
    pub(crate) fn section_snap(&self, m: &Model, id: Id, view: View, hovered: Option<Id>, q: P2, from: &[P2]) -> P2 {
        let reach = bimcraft_core::snap::Reach { point: crate::canvas::SNAP / view.scale, line: f64::from(PICK) / view.scale };
        let found = drawing_plane::snap(m, id, hovered, q, reach, from, false, &self.snaps_now());
        if !matches!(found.kind, bimcraft_core::snap::Kind::Free) {
            return found.at;
        }
        if self.grid_snapping
            && let Some(q) = self.background_grid().nearest(q)
        {
            return q;
        }
        found.at
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn vertical_tools(
        &mut self,
        ui: &Ui,
        p: &egui::Painter,
        rect: Rect,
        view: View,
        id: Id,
        local: Option<(f32, f32)>,
        clicked: Option<(f32, f32)>,
        hovered: Option<Id>,
        beside: &[Id],
        drawn: (&render::Drawing, Place),
    ) -> bool {
        if self.route_in_section(ui, p, rect, view, id, local, clicked.is_some(), hovered) {
            return true;
        }
        // Move with a curtain grid picked moves that grid, on the wall's face (`curtain_face_tool`).
        if !matches!(
            self.tool,
            Tool::Dimension(..)
                | Tool::Move(_)
                | Tool::Copy(_)
                | Tool::Level
                | Tool::Scale(_)
                | Tool::Array(_)
                | Tool::DetailLine(_)
                | Tool::DetailView(_)
                | Tool::Trim(_)
                | Tool::TrimTo { .. }
        ) && !(matches!(self.tool, Tool::Component) && self.placing_detail_item().is_some())
            || self.curtain_face_tool()
        {
            return false;
        }
        let model = Arc::clone(&self.session.model);
        let m = &model;
        let guid = m.guid(id);
        let near = 2.0 * f64::from(PICK) / view.scale;
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + egui::vec2(x, y)
        };
        let stroke = egui::Stroke::new(1.5, canvas_pal().accent);
        let raw = local.map(|q| view.mm(q));
        let from: Vec<P2> = self.base().or(self.detail_start).into_iter().collect();
        let mut cursor = raw.map(|q| self.section_snap(m, id, view, hovered, q, &from));
        if let (Some(base), Some(q)) = (self.base().or(self.detail_start), cursor)
            && (ui.input(|i| i.modifiers.shift) || self.constrain && matches!(self.tool, Tool::Move(_)))
        {
            let d = q - base;
            cursor = Some(base + if d.0.abs() > d.1.abs() { P2(d.0, 0.0) } else { P2(0.0, d.1) });
        }
        // A model group moves and copies along the view only, as the command does: it stands on its level.
        if let (Tool::Move(Some(base)) | Tool::Copy(Some(base)), Some(q)) = (&self.tool, cursor)
            && self.groups_selected().iter().any(|g| matches!(m.elements.get(*g), Some(Element::ModelGroup(_))))
        {
            cursor = Some(P2(q.0, base.1));
        }
        self.canvas.cursor = cursor;
        // The plan's cached snap/guide belongs to a different coordinate system.
        self.canvas.found.set(None);
        self.tab_cycle = false;
        match self.tool.clone() {
            Tool::Dimension(mode, mut refs) => {
                let mut under = raw.zip(hovered).map(|(q, h)| (h, drawing_plane::picks(m, guid, h, q, near, &refs, self.dim_prefer)));
                // Just off a door's side, or a wall's corner with another behind it, what is under the pointer has no line there: the
                // nearest line of what is drawn within reach, as it is with nothing behind.
                if let Some(q) = raw
                    && under.as_ref().is_none_or(|(_, c)| c.is_empty())
                {
                    let away = |r: &bimcraft_core::model::Reference| {
                        let (a, b) = drawing_plane::reference(m, Some(guid), r).ok()?;
                        Some(bimcraft_core::geom::dist_to_segment(q, a, b)).filter(|far| *far <= near)
                    };
                    let lines = beside.iter().map(|h| (*h, drawing_plane::picks(m, guid, *h, q, near, &refs, self.dim_prefer)));
                    let nearest = lines.filter_map(|(h, c)| Some((away(c.first()?)?, h, c))).min_by(|a, b| a.0.total_cmp(&b.0));
                    if let Some((_, h, c)) = nearest {
                        under = Some((h, c));
                    }
                }
                let own = under.as_ref().map_or(0, |(_, c)| c.len());
                // The one Tab reached, while the pointer stays where it can be picked. Past the element's own lines, or where none
                // is near, it steps into its family, as in a plan.
                let tabbed = std::mem::take(&mut self.canvas.reference_tab);
                if let (Some((h, c)), Some(q), true) = (&mut under, raw, tabbed || self.dimension_reference_hover.is_some()) {
                    let first = refs.iter().find(|r| r.point.is_none());
                    let first = first.and_then(|r| drawing_plane::reference(m, Some(guid), r).ok());
                    let parts = bimcraft_core::family_parts::picks(m, Some(guid), *h, q, near, first);
                    c.extend(parts.into_iter().map(|(r, _)| r));
                }
                let held = self.dimension_reference_hover.filter(|(h, r)| under.as_ref().is_some_and(|(u, c)| u == h && c.contains(r)));
                self.dimension_reference_hover = held;
                if tabbed && let Some((h, c)) = under.as_ref().filter(|(_, c)| !c.is_empty()) {
                    self.dimension_reference_hover = crate::canvas::tab_on(c, held.map(|(_, r)| r), own).map(|r| (*h, r));
                }
                let candidate = self
                    .dimension_reference_hover
                    .map(|(_, r)| r)
                    .or_else(|| under.and_then(|(_, c)| c.first().copied().filter(|_| own > 0)));
                if let Some((_, r)) = &self.dimension_reference_hover {
                    self.family_part_tag(ui, p, m, r);
                }
                for (i, r) in refs.iter().chain(candidate.iter()).enumerate() {
                    let stroke = if i < refs.len() { stroke } else { egui::Stroke::new(1.5, canvas_pal().hover) };
                    if crate::canvas::light(p, m, Some(guid), drawn.1, drawn.0, r, self.thin, stroke.color) {
                        continue;
                    }
                    if let Ok((a, b)) = drawing_plane::reference(m, Some(guid), r) {
                        if r.point.is_some() {
                            p.circle_stroke(screen(a), 5.0, stroke);
                        } else if !matches!(m.elements.get(r.id), Some(Element::Level(_) | Element::Grid(_))) {
                            // Nothing is drawn along it (a wall's middle): a thin line, as long as what it is of.
                            p.line_segment([screen(a), screen(b)], stroke);
                        } else {
                            let u = (b - a).unit();
                            let centre = raw.unwrap_or(a);
                            let on = a + u * (centre - a).dot(u);
                            p.line_segment([screen(on - u * near * 8.0), screen(on + u * near * 8.0)], stroke);
                        }
                    }
                }
                let new = cursor.map(|at| Dimension { level: guid, view: Some(guid), at, ..Dimension::default() });
                if let Some(dm) = new.and_then(|new| self.dimension_following(m, mode, &refs, candidate, new)) {
                    let drawing = half_toned(m, render::sketch(m, view, 0, &Element::Dimension(dm)));
                    paint(p, Place::at(rect.min), &drawing, &[], None, self.thin, &[]);
                }
                if clicked.is_some() {
                    if let Some(r) = candidate {
                        self.dimension_reference_hover = None;
                        if let Some(i) = refs.iter().position(|a| *a == r) {
                            refs.remove(i);
                        } else {
                            refs.push(r);
                        }
                        self.tool = Tool::Dimension(mode, refs);
                    } else if refs.len() >= 2
                        && let Some(at) = cursor
                    {
                        let (kind, orient) = mode.kind_in(m, Some(guid), &refs, at);
                        let mut params = json!({"view":id,"refs":refs,"at":[at.0,at.1],"kind":kind});
                        if let Some(o) = orient {
                            params["orient"] = json!(o);
                        }
                        if let Some(t) = self.dimension_type_for(kind) {
                            params["type"] = json!(t);
                        }
                        if self.run("dimension", params).is_some() {
                            self.tool = Tool::Dimension(mode, Vec::new());
                        }
                    } else {
                        self.status = Status {
                            text: crate::lang::t(
                                "Pick levels, perpendicular grids, this view's detail lines, or the faces, tops and bottoms of walls, floors, ceilings, columns, doors and windows.",
                            )
                            .into(),
                            error: true,
                         folders: Vec::new(),};
                    }
                }
            }
            // A level where the click is: its line across the view at the cursor's height until then.
            Tool::Level => {
                if let Some(at) = cursor {
                    let y = screen(at).y;
                    p.extend(egui::Shape::dashed_line(&[egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)], stroke, 10.0, 6.0));
                    let z = drawing_plane::DrawingPlane::of(m, id).map_or(at.1, |pl| pl.point(at)[2]);
                    p.text(
                        screen(at) + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        crate::lang::tf("Level at {}", &[&m.with_unit(z)]),
                        egui::FontId::proportional(13.0),
                        stroke.color,
                    );
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.vertical_point(id, at);
                }
            }
            Tool::Move(base) | Tool::Copy(base) => {
                if let (Some(a), Some(b)) = (base, cursor) {
                    // What moves, where the click would leave it: a group's members, as it has nothing of its own to show.
                    let moving = self.moving();
                    // A pattern picked moves alone, and `section` shows it, and then how far.
                    let laid = matches!(self.tool, Tool::Move(_)) && self.picked_pattern().is_some();
                    if !laid {
                        self.cut.paint_ghost(ui.ctx(), p, &moving, screen(b) - screen(a));
                    }
                    p.line_segment([screen(a), screen(b)], stroke);
                    if !laid {
                        crate::canvas::tag(p, screen(b) + egui::vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, m.length(a.dist(b)));
                    }
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.vertical_point(id, at);
                }
            }
            // Scale: the point that stays, or two points and the line between them, in the view's own terms.
            Tool::Scale(step) => {
                use crate::scale::Step;
                let cross = |c: egui::Pos2| {
                    p.circle_stroke(c, 5.0, stroke);
                    p.line_segment([c - egui::vec2(8.0, 0.0), c + egui::vec2(8.0, 0.0)], stroke);
                    p.line_segment([c - egui::vec2(0.0, 8.0), c + egui::vec2(0.0, 8.0)], stroke);
                };
                let to = |a: P2, b: P2| {
                    p.line_segment([screen(a), screen(b)], stroke);
                    p.text(
                        screen(b) + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        m.length(a.dist(b)),
                        egui::FontId::proportional(13.0),
                        stroke.color,
                    );
                };
                match (step, cursor) {
                    (Step::Base(_) | Step::First, Some(at)) => cross(screen(at)),
                    (Step::Second(a), Some(b)) => {
                        cross(screen(a));
                        to(a, b);
                    }
                    (Step::Length(a, b), _) => {
                        cross(screen(a));
                        to(a, b);
                    }
                    _ => {}
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.scale_point(at);
                }
            }
            // Array: its points on the drawing plane, the items' outlines where they'd go, a click its next step.
            Tool::Array(step) if step != crate::array::Step::Choose => {
                // A length typed puts the point that far toward the cursor, as a wall's does.
                let cursor = cursor.map(|at| self.array_aimed(at));
                if let Some(at) = cursor {
                    let from = crate::BimApp::array_from(step).into_iter().chain(match step {
                        crate::array::Step::Third(_, b) => Some(b),
                        _ => None,
                    });
                    for a in from {
                        p.line_segment([screen(a), screen(at)], egui::Stroke::new(1.0, stroke.color));
                    }
                    if let (Some(pv), Some(board)) = (self.array_preview(at, hovered), self.array_board()) {
                        let thin = egui::Stroke::new(1.0, stroke.color);
                        if board.detail {
                            // What the view draws: its own lines, moved in the view.
                            let (d, place) = drawn;
                            let ids = bimcraft_core::groups::with_members(m, &self.selection);
                            let n = pv.layout.items().min(crate::canvas::ARRAY_GHOSTS);
                            let motions: Vec<_> = (1..n).map(|i| bimcraft_core::array::shown_motion(m, &pv.layout, i)).collect();
                            let fs: Vec<Box<dyn Fn(egui::Pos2) -> egui::Pos2 + '_>> = motions
                                .iter()
                                .map(|r| {
                                    Box::new(move |q: egui::Pos2| {
                                        let moved = r.map(view.mm((q.x - rect.min.x, q.y - rect.min.y)));
                                        screen(moved)
                                    }) as Box<dyn Fn(egui::Pos2) -> egui::Pos2>
                                })
                                .collect();
                            crate::canvas::ghosts(p, place, d, &ids, &fs);
                        } else {
                            for [a, b] in self.array_edges(&pv) {
                                p.line_segment([screen(board.project(a)), screen(board.project(b))], thin);
                            }
                        }
                        crate::canvas::tag(p, screen(at) + egui::vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, self.array_words(&pv));
                    }
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    self.array_point(at, hovered);
                }
            }
            Tool::DetailLine(ref path) => {
                if self.shape() == Shape::Line
                    && let (Some(a), Some(b)) = (path.last(), cursor)
                {
                    p.line_segment([screen(*a), screen(b)], stroke);
                }
                if let Some(cursor) = cursor {
                    for curve in self.shape_preview(cursor) {
                        p.add(egui::Shape::line(curve.points().into_iter().map(screen).collect(), stroke));
                    }
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    if matches!(self.shape(), Shape::PickLines | Shape::Fillet) {
                        self.status = Status {
                            text: crate::lang::t("Use drawn detail shapes in this view; Pick Lines and Fillet are not supported yet.")
                                .into(),
                            error: true,
                            folders: Vec::new(),
                        };
                    } else {
                        self.place_detail_line(id, at);
                    }
                }
            }
            Tool::DetailView(first) => {
                if let (Some(a), Some(b)) = (first, cursor) {
                    let c = [a, P2(b.0, a.1), b, P2(a.0, b.1)].map(screen);
                    p.add(egui::Shape::closed_line(c.to_vec(), stroke));
                }
                if clicked.is_some()
                    && let Some(at) = cursor
                {
                    match first {
                        None => self.tool = Tool::DetailView(Some(at)),
                        Some(a) if a.dist(at) > 1e-6 && self.make_callout(id, a, at) => self.tool = Tool::DetailView(None),
                        Some(_) => {}
                    }
                }
            }
            Tool::Trim(_) | Tool::TrimTo { .. } => {
                if let Some(at) = clicked.map(|q| view.mm(q)) {
                    let own = hovered.filter(|h| matches!(m.elements.get(*h),Some(Element::DetailLine(l)) if m.same(l.view,id)));
                    if own.is_some() {
                        self.vertical_trim(own, at);
                    } else {
                        self.status = Status {
                            text: crate::lang::t("Trim in this view supports its detail lines; model edges are not supported yet.").into(),
                            error: true,
                            folders: Vec::new(),
                        };
                    }
                }
            }
            // A detail item, as in a plan: a line-based one from its start to the cursor, stretched, placed by a second click.
            Tool::Component => {
                if let (Some(start), Some(end), Some((family, type_name))) = (self.detail_start, cursor, self.placing_line_based()) {
                    if start.dist(end) >= bimcraft_core::model::MIN_DETAIL_LENGTH {
                        let a = bimcraft_core::model::Annotation {
                            view: guid,
                            family,
                            type_name,
                            at: start,
                            angle: 0.0,
                            mirrored: false,
                            params: Default::default(),
                            order: 0,
                            end: Some(end),
                        };
                        let drawing = render::sketch(m, view, 0, &Element::Annotation(a));
                        paint(p, Place::at(rect.min), &drawing, &[], None, self.thin, &[]);
                    }
                    p.extend(egui::Shape::dashed_line(&[screen(start), screen(end)], stroke, 10.0, 6.0));
                    p.text(
                        screen(end) + egui::vec2(12.0, -12.0),
                        egui::Align2::LEFT_BOTTOM,
                        m.length(start.dist(end)),
                        egui::FontId::proportional(13.0),
                        stroke.color,
                    );
                }
                if clicked.is_some()
                    && let (Some(at), Some((family, ty))) = (cursor, self.placing_detail_item())
                {
                    let line_based = self.placing_line_based().is_some();
                    let params = match self.detail_start {
                        None if line_based => {
                            self.detail_start = Some(at);
                            None
                        }
                        Some(start) => {
                            Some(json!({"family": family, "type": ty, "view": id, "at": [start.0, start.1], "end": [at.0, at.1]}))
                        }
                        None => Some(json!({"family": family, "type": ty, "view": id, "at": [at.0, at.1], "angle": self.component_angle})),
                    };
                    if let Some(params) = params {
                        self.detail_start = None;
                        if let Some(made) = self.run("detail_component", params) {
                            if let Some(made) = made["id"].as_u64() {
                                self.selection = vec![made];
                            }
                            self.set_tool(Tool::Modify);
                        }
                    }
                }
            }
            _ => {}
        }
        true
    }

    /// The line-based detail item selected alone, with Modify, in section or elevation `id`: a grip at each end. A drag from
    /// one moves that end, snapped as a click is, the item stretched meanwhile; on release, `modify` with its `at` or `end`.
    /// What to paint over the view.
    pub(super) fn detail_item_grips(
        &mut self,
        ui: &Ui,
        p: &egui::Painter,
        response: &egui::Response,
        rect: Rect,
        view: View,
        id: Id,
    ) -> Vec<egui::Shape> {
        let model = Arc::clone(&self.session.model);
        let m = &model;
        let item = match self.selection.as_slice() {
            &[item] if self.tool == Tool::Modify => match m.elements.get(item) {
                Some(Element::Annotation(a)) if m.same(a.view, id) => a.end.map(|end| (item, a.clone(), end)),
                _ => None,
            },
            _ => None,
        };
        let Some((item, a, end)) = item else {
            self.canvas.section_grip = None;
            return Vec::new();
        };
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + egui::vec2(x, y)
        };
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            if screen(end).distance(o) <= 8.0 {
                self.canvas.section_grip = Some((item, false));
            } else if screen(a.at).distance(o) <= 8.0 {
                self.canvas.section_grip = Some((item, true));
            }
        }
        let held = self.canvas.section_grip.filter(|(i, _)| *i == item).map(|(_, start)| start);
        let now = held.and_then(|start| {
            let q = ui.input(|i| i.pointer.latest_pos())?;
            let other = if start { end } else { a.at };
            Some(self.section_snap(m, id, view, None, view.mm((q.x - rect.min.x, q.y - rect.min.y)), &[other]))
        });
        let (from, to) = match (held, now) {
            (Some(true), Some(q)) => (q, end),
            (Some(false), Some(q)) => (a.at, q),
            _ => (a.at, end),
        };
        if response.drag_stopped()
            && let Some(start) = held
        {
            self.canvas.section_grip = None;
            if let Some(q) = now.filter(|q| q.dist(if start { a.at } else { end }) > 1e-6) {
                let mut params = json!({"id": item});
                params[if start { "at" } else { "end" }] = json!([q.0, q.1]);
                self.run("modify", params);
            }
        }
        let mut shapes = Vec::new();
        if held.is_some() && from.dist(to) >= bimcraft_core::model::MIN_DETAIL_LENGTH {
            let moved = bimcraft_core::model::Annotation { at: from, end: Some(to), ..a };
            let drawing = render::sketch(m, view, 0, &Element::Annotation(moved));
            paint(p, Place::at(rect.min), &drawing, &[], None, self.thin, &[]);
        }
        for g in [from, to] {
            let r = Rect::from_center_size(screen(g), egui::vec2(9.0, 9.0));
            shapes.push(egui::Shape::rect_filled(r, 1.0, crate::style::pal().surface));
            shapes.push(egui::Shape::rect_stroke(r, 1.0, egui::Stroke::new(1.5, crate::style::pal().accent), egui::StrokeKind::Middle));
        }
        shapes
    }

    fn vertical_trim(&mut self, hovered: Option<Id>, at: P2) {
        let before = self.tool.clone();
        self.status = Status::default();
        self.trim_click(hovered, at);
        if self.status.error {
            self.tool = before;
        }
    }

    pub(crate) fn vertical_point(&mut self, view: Id, at: P2) {
        match self.tool.clone() {
            // As far as typed, toward the cursor.
            Tool::Run(..) => self.place_routed_in_section(view, at, None),
            Tool::Move(None) => self.tool = Tool::Move(Some(at)),
            Tool::Move(Some(base)) if base.dist(at) > 1e-6 => {
                let by = at - base;
                if self.shift_pattern(by) {
                    return;
                }
                if self.run("move", json!({"view":view,"ids":self.selection,"by":[by.0,by.1]})).is_some() {
                    self.tool = Tool::Modify;
                }
            }
            Tool::Copy(None) => self.tool = Tool::Copy(Some(at)),
            // A copy as far along and up in the model as the view says: a level's only up or down.
            Tool::Copy(Some(base)) if base.dist(at) > 1e-6 => {
                let Some(plane) = drawing_plane::DrawingPlane::of(&self.session.model, view) else { return };
                let d = plane.vector(at - base).map(|v| v.round() + 0.0);
                let m = &self.session.model;
                let levels = self.selection.iter().all(|id| matches!(m.elements.get(*id), Some(Element::Level(_))));
                let by = if levels { [0.0, 0.0, d[2]] } else { d };
                if let Some(made) = self.run("copy", json!({"ids": self.selection, "by": by}))
                    && !self.multiple
                {
                    self.selection =
                        made["ids"].as_array().map(|a| a.iter().filter_map(serde_json::Value::as_u64).collect()).unwrap_or_default();
                    self.tool = Tool::Modify;
                }
            }
            Tool::Level => {
                let z = drawing_plane::DrawingPlane::of(&self.session.model, view).map_or(at.1, |pl| pl.point(at)[2]);
                self.run("level", json!({"elevation": z.round() + 0.0}));
            }
            Tool::DetailLine(_) => self.place_detail_line(view, at),
            _ => {}
        }
    }

    pub(crate) fn vertical_enter(&mut self, view: Id) {
        if self.typed_length.is_empty() {
            if matches!(self.tool, Tool::DetailLine(_)) {
                self.finish_detail_line(view);
            }
            return;
        }
        let (Some(base), Some(cursor)) = (self.base(), self.canvas.cursor) else { return };
        let Some(length) = self.units.parse(&self.typed_length).filter(|n| n.is_finite() && *n > 0.0) else {
            self.status = Status { text: crate::lang::t("Enter a positive length.").into(), error: true, folders: Vec::new() };
            return;
        };
        if base.dist(cursor) <= 1e-6 {
            return;
        }
        let at = base + (cursor - base).unit() * length;
        self.vertical_point(view, at);
        self.clear_typed();
    }
}
