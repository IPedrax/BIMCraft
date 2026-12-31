//! Line (an annotation family's Annotate > Detail) and Symbolic Line (any other family's): the project's Detail Line tool in
//! the family's plan, and Symbolic Line in its elevations too, on the view's work plane (`OnPlane`), where Model Line makes the
//! family's model lines, which its 3D view draws as well. The Draw panel's shapes
//! (`bimcraft_core::draw`: lines, a rectangle, polygons, a circle, arcs, ellipses and splines, and Pick Lines) are clicked as a
//! detail line's are, each shape made the moment it has its points, in the Line Style the ribbon has; the Options Bar's Chain
//! starts the next where the last ended, Sides, Radius and Offset size it. What a shape makes is the family's symbols: a
//! straight run a line, an arc or a circle an arc, an ellipse or a spline a curve (`symbols_of`). A spline takes points until
//! Enter, a double-click or its first point again. Enter, a double-click or Escape ends a chain; Escape again puts the tool
//! down.
use super::select_box::Picked;
use super::views::{SymbolDraw, SymbolKind};
use super::*;
use bimcraft_core::curves::Curve;
use bimcraft_core::draw::{self as shapes, Options, Shape};
use bimcraft_core::family::linework::SymbolCurve;
use bimcraft_core::family::views::Which;
use bimcraft_core::geom::P2;

use crate::ribbon;

/// The shapes the tool draws, in the Draw panel's order: a form sketch's, but Fillet Arc (it would cut symbols
/// back), and Pick Lines.
pub(crate) const SHAPES: [Shape; 13] = [
    Shape::Line,
    Shape::Rectangle,
    Shape::Inscribed,
    Shape::Circumscribed,
    Shape::Circle,
    Shape::Ellipse,
    Shape::PartialEllipse,
    Shape::Arc,
    Shape::CentreArc,
    Shape::TangentArc,
    Shape::Spline,
    Shape::FitSpline,
    Shape::PickLines,
];

/// What Model Line draws: straight lines alone, as a family's model lines are.
const STRAIGHT: [Shape; 5] = [Shape::Line, Shape::Rectangle, Shape::Inscribed, Shape::Circumscribed, Shape::PickLines];

/// The tool's settings for the session: the shape, the line style (blank, the default), Chain, and the Options Bar's
/// Sides, Radius and Offset as typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LineTool {
    pub(crate) shape: Shape,
    pub(crate) style: String,
    pub(crate) chain: bool,
    pub(crate) sides: String,
    pub(crate) radius_on: bool,
    pub(crate) radius: String,
    pub(crate) offset: String,
    /// In a truss family: what it draws is laid in every panel (`truss.rs`).
    pub(crate) repeats: bool,
}

impl Default for LineTool {
    fn default() -> LineTool {
        LineTool {
            shape: Shape::Line,
            style: String::new(),
            chain: true,
            sides: "6".into(),
            radius_on: false,
            radius: "50".into(),
            offset: "0".into(),
            repeats: false,
        }
    }
}

impl LineTool {
    /// The Options Bar's numbers as the shapes read them; what doesn't read is left out.
    pub(crate) fn options(&self) -> Options {
        let number = |s: &str| s.trim().parse::<f64>().ok().filter(|x| x.is_finite() && x.abs() <= 1e7);
        Options {
            sides: self.sides.trim().parse::<usize>().unwrap_or(6).clamp(3, shapes::MAX_SIDES),
            radius: self.radius_on.then(|| number(&self.radius)).flatten().filter(|r| *r > 0.0),
            offset: number(&self.offset).unwrap_or(0.0),
        }
    }
}

/// The plane an elevation draws lines on, seen flat: where a point of the view is in the plane's own axes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OnPlane {
    pub(super) host: PlaneRef,
    frame: bimcraft_core::family::Frame,
    /// The view's origin in the plane, and its x and its y as ways of the plane.
    origin: P2,
    x: P2,
    y: P2,
    /// Whether what is drawn are model lines rather than symbols.
    model: bool,
}

impl OnPlane {
    fn point(&self, q: P2) -> P2 {
        self.origin + self.x * q.0 + self.y * q.1
    }

    /// `points`, the view's while it was seen as `was`, where the view has them now.
    pub(super) fn keep<'a>(&self, was: &OnPlane, points: impl Iterator<Item = &'a mut P2>) {
        if self.host != was.host || self.origin.dist(was.origin) < 1e-9 {
            return;
        }
        for q in points {
            let p = was.point(*q) - self.origin;
            // The view looks at the plane square on: its x and y are square to each other there, and as long.
            *q = P2(p.dot(self.x), p.dot(self.y));
        }
    }

    /// Whether the view sees the plane from behind, right and left changed over.
    fn mirrored(&self) -> bool {
        self.x.cross(self.y) < 0.0
    }

    /// `symbol`, drawn in the view, on the plane.
    fn placed(&self, mut symbol: SymbolText) -> SymbolText {
        let number = |s: &str| s.trim().parse::<f64>().unwrap_or(0.0);
        let point = |a: &str, b: &str| {
            let p = self.point(P2(number(a), number(b)));
            [n(p.0), n(p.1)]
        };
        symbol.host = self.host;
        symbol.line =
            symbol.line.lines().filter_map(|l| l.split_once(',')).map(|(a, b)| point(a, b).join(", ")).collect::<Vec<_>>().join("\n");
        if symbol.part == Part::Arc {
            symbol.centre = point(&symbol.centre[0], &symbol.centre[1]);
            let (from, to) = (number(&symbol.from), number(&symbol.to));
            let (s, c) = from.to_radians().sin_cos();
            let way = self.x * c + self.y * s;
            let start = way.1.atan2(way.0).to_degrees();
            // Seen from behind it runs the other way round: from its end to its start.
            let (from, to) = if self.mirrored() { (start - (to - from), start) } else { (start, start + (to - from)) };
            (symbol.from, symbol.to) = (n(from), n(to));
        }
        // An ellipse or a spline just drawn, its numbers plain.
        let drawn =
            symbol.curve.as_ref().and_then(|c| c.curve(&mut |e| if let Expr::Number(x) = e { Ok(*x) } else { Err(String::new()) }).ok());
        if let Some(c) = drawn.and_then(|c| SymbolCurve::of(&c.map(|q| self.point(q)))) {
            symbol.set_curve(c);
        }
        symbol
    }
}

/// A number as a symbol's point holds it: to a thousandth of a millimetre, never `-0`.
fn n(x: f64) -> String {
    number_text((x * 1000.0).round() / 1000.0 + 0.0)
}

/// The symbols a curve the Draw panel made is, each like `look` (its line style, subcategory, colour and the rest) with an
/// identity of its own: each straight run of a polyline a line, each of its arcs an arc, a circle an arc all the way round,
/// an ellipse or a spline a curve.
pub(super) fn symbols_of(c: &Curve, look: &SymbolText) -> Vec<SymbolText> {
    let like = |part: Part| SymbolText { ident: (0, bimcraft_core::ids::Guid::new()), part, curve: None, ..look.clone() };
    let line = |pts: &[P2]| SymbolText {
        line: pts.iter().map(|p| format!("{}, {}", n(p.0), n(p.1))).collect::<Vec<_>>().join("\n"),
        ..like(Part::Line)
    };
    let arc = |centre: P2, radius: f64, from: f64, to: f64| SymbolText {
        centre: [n(centre.0), n(centre.1)],
        radius: n(radius),
        from: n(from),
        to: n(to),
        ..like(Part::Arc)
    };
    match c {
        Curve::Poly { arcs, .. } => {
            let mut out = Vec::new();
            let mut run: Vec<P2> = Vec::new();
            for (i, s) in c.segments().iter().enumerate() {
                let sweep = arcs.get(i).copied().unwrap_or(0.0);
                match (s.centre(), s.radius()) {
                    (Some(centre), Some(r)) if sweep != 0.0 => {
                        if run.len() >= 2 {
                            out.push(line(&run));
                        }
                        run.clear();
                        let from = (s.start.1 - centre.1).atan2(s.start.0 - centre.0).to_degrees();
                        out.push(arc(centre, r, from, from + sweep));
                    }
                    _ => {
                        if run.last().is_none_or(|p| p.dist(s.start) > 1e-9) {
                            run.clear();
                            run.push(s.start);
                        }
                        run.push(s.end);
                    }
                }
            }
            if run.len() >= 2 {
                out.push(line(&run));
            }
            out
        }
        Curve::Circle { centre, radius } => vec![arc(*centre, *radius, 0.0, 360.0)],
        Curve::Ellipse { .. } | Curve::Spline { .. } | Curve::Fit { .. } => SymbolCurve::of(c)
            .map(|c| {
                let mut y = like(Part::Curve);
                y.set_curve(c);
                y
            })
            .into_iter()
            .collect(),
    }
}

impl FamilyEditor {
    /// Line, or Symbolic Line: the tool on in the view shown, the shape and style it last had. A component family's elevation
    /// draws on its work plane, or, where it sees that edge on, on the centre plane it looks at; {3D}, a ceiling plan and a
    /// paper family's elevations show the plan first.
    pub(crate) fn start_line_tool(&mut self) {
        self.line_view();
        self.start_symbol_draw(SymbolKind::Lines);
    }

    /// Model Line: the same tool, making the family's model lines on the view's work plane, straight ones alone.
    pub(crate) fn start_model_line_tool(&mut self) {
        self.line_view();
        if !STRAIGHT.contains(&self.views.lines.shape) {
            self.views.lines.shape = Shape::Line;
        }
        self.start_symbol_draw(SymbolKind::Lines);
        if let Some(d) = self.views.symbol.as_mut() {
            d.model = true;
        }
    }

    /// A view the line tools draw in.
    fn line_view(&mut self) {
        self.last_tool = None;
        match self.views.shown {
            Some(which @ Which::Elevation(_)) if !self.category.is_paper() && !self.is_flat() => {
                if !self.plane_set().frame(&self.views.work_plane()).is_ok_and(|f| which.faces(f.z)) {
                    self.views.set_work_plane(super::views::default_work_plane(Some(which)));
                }
            }
            Some(Which::Plan) => {}
            _ => self.views.show(Some(Which::Plan)),
        }
    }

    /// The plane view `which`, staged as `st`, draws lines on: its work plane, where it sees it flat. None for a plan's symbolic
    /// lines, which are on Ref. Level.
    pub(super) fn lines_on(&self, st: &bimcraft_core::family::views::Staged, which: Which) -> Option<OnPlane> {
        let model = self.drawing_model_lines();
        if !matches!(which, Which::Elevation(_)) && !model {
            return None;
        }
        let work = self.views.work_plane();
        let flat = |host: PlaneRef| self.plane_set().frame(&host).ok().filter(|f| which.faces(f.z)).map(|f| (host, f));
        let (host, frame) = flat(work).or_else(|| flat(super::views::default_work_plane(Some(which))))?;
        let at = |q: P2| {
            let p = st.from_view(which, q);
            let along = |a: [f64; 3]| (0..3).map(|i| (p[i] - frame.origin[i]) * a[i]).sum::<f64>();
            P2(along(frame.x), along(frame.y))
        };
        let origin = at(P2(0.0, 0.0));
        Some(OnPlane { host, frame, origin, x: at(P2(1.0, 0.0)) - origin, y: at(P2(0.0, 1.0)) - origin, model })
    }

    /// Whether the line tool is on.
    pub(crate) fn drawing_lines(&self) -> bool {
        self.views.symbol.as_ref().is_some_and(|d| d.kind == SymbolKind::Lines)
    }

    /// What the status bar asks for next while the tool is on: a shape's next point as the project asks for it.
    pub(super) fn line_prompt(&self) -> Option<&'static str> {
        let draw = self.views.symbol.as_ref().filter(|_| self.drawing_lines())?;
        let tool = &self.views.lines;
        match tool.shape {
            Shape::PickLines => Some(msg!("Pick Lines: click a reference plane, a reference line or a line drawn, to draw along it.")),
            Shape::Line if draw.points.is_empty() => Some(msg!("Click where the line starts.")),
            Shape::Line if tool.chain => Some(msg!("Click where the line ends; the next starts there. Esc ends the chain.")),
            Shape::Line => Some(msg!("Click where the line ends. Esc cancels.")),
            shape => crate::draw::points_prompt(shape, draw.points.len(), tool.options().radius.is_some()),
        }
    }

    /// Whether what the line tool draws are model lines.
    pub(crate) fn drawing_model_lines(&self) -> bool {
        self.views.symbol.as_ref().is_some_and(|d| d.model)
    }

    /// The model line selected, while it alone is.
    pub(crate) fn selected_model_line(&self) -> Option<bimcraft_core::ids::Guid> {
        match self.only_selected() {
            Some(Picked::ModelLine(g)) => Some(g),
            _ => None,
        }
    }

    /// The shapes `curves` made model lines on `on`, a line each straight piece, the last of them selected.
    fn place_model_lines(&mut self, curves: &[Curve], on: &OnPlane) {
        let mut last = None;
        for s in curves.iter().flat_map(|c| c.segments()) {
            let [start, end] = [s.start, s.end].map(|q| on.frame.point(on.point(q), 0.0));
            if s.start.dist(s.end) < 0.01 {
                continue;
            }
            let guid = bimcraft_core::ids::Guid::new();
            self.model_lines.push(bimcraft_core::family::ModelLine { guid, start, end, host: on.host, ..Default::default() });
            last = Some(guid);
        }
        if let Some(g) = last {
            self.select_only(Picked::ModelLine(g));
        }
    }

    /// Model line `g` taken away, with the dimensions that measure to it.
    pub(super) fn delete_model_line(&mut self, g: bimcraft_core::ids::Guid) -> Result<(), String> {
        let mut f = self.family()?;
        f.model_lines.retain(|l| l.guid != g);
        f.forget_geometry_reference(g);
        (self.model_lines, self.dimensions) = (f.model_lines, f.dimensions);
        self.selection.forget(Picked::ModelLine(g));
        Ok(())
    }

    /// Model line `i`'s rows in Properties: its work plane and its length, and the subcategory it is drawn in.
    pub(super) fn model_line_properties(&mut self, ui: &mut Ui, i: usize, units: bimcraft_core::units::Units) {
        let subs: Vec<&'static str> = bimcraft_core::graphics::subcategories(self.category.graphics_category()).map(|s| s.name).collect();
        let planes = self.plane_set().listed();
        let Some(l) = self.model_lines.get_mut(i) else { return };
        document::group(ui, msg!("Constraints"), |ui| {
            let name = ui.label(t("Work Plane"));
            let on = planes.iter().find(|(p, _)| *p == l.host).map_or("Reference Plane", |(_, label)| label.as_str());
            ui.label(t(on)).labelled_by(name.id);
            ui.end_row();
        });
        document::group(ui, msg!("Dimensions"), |ui| {
            let name = ui.label(t("Length"));
            let long = (0..3).map(|k| (l.end[k] - l.start[k]).powi(2)).sum::<f64>().sqrt();
            ui.label(units.length(long)).labelled_by(name.id);
            ui.end_row();
        });
        if subs.is_empty() && l.subcategory.is_none() {
            return;
        }
        document::group(ui, msg!("Identity Data"), |ui| {
            let name = ui.label(t("Subcategory"));
            let shown = l.subcategory.as_deref().map_or_else(|| t("None"), t).to_string();
            let c = ComboBox::from_id_salt(("fe-model-line-sub", i)).selected_text(shown).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut l.subcategory, None, t("None"));
                for sub in &subs {
                    ui.selectable_value(&mut l.subcategory, Some(sub.to_string()), t(sub));
                }
            });
            c.response.labelled_by(name.id);
            ui.end_row();
        });
    }

    /// The shapes `curves` made in the tool's style, on the plane `on` an elevation draws on: the family's symbols,
    /// the last of them selected.
    pub(super) fn place_curves(&mut self, curves: &[Curve], on: Option<&OnPlane>) {
        if let Some(on) = on.filter(|on| on.model) {
            return self.place_model_lines(curves, on);
        }
        let mut look = SymbolText { style: self.views.lines.style.clone(), ..SymbolText::blank(Part::Line) };
        if self.is_truss() {
            // A web is its two ends: a truss draws it as its section, in no line style.
            look.style = String::new();
            look.subcategory = if self.views.lines.repeats { bimcraft_core::family::truss::sketch::REPEATS.into() } else { String::new() };
        }
        let made: Vec<SymbolText> = curves
            .iter()
            .flat_map(|c| symbols_of(c, &look))
            .map(|y| match on {
                Some(on) => on.placed(y),
                None => y,
            })
            .collect();
        if made.is_empty() {
            return;
        }
        self.symbols.extend(made);
        self.select_symbol(self.symbols.len() - 1);
    }

    /// A click at `p` (snapped) while the tool draws `draw`: the shape's next point, the shape made once it has them all;
    /// Pick Lines' line nearest `p` among `lines`, within `reach`. What to say when nothing could be made.
    pub(super) fn line_click(&mut self, draw: &mut SymbolDraw, p: P2, lines: &[(P2, P2)], reach: f64) -> Option<String> {
        let tool = self.views.lines.clone();
        let o = tool.options();
        if tool.shape == Shape::PickLines {
            let near = lines
                .iter()
                .map(|(a, b)| (bimcraft_core::geom::dist_to_segment(p, *a, *b), *a, *b))
                .filter(|(d, a, b)| *d <= reach && a.dist(*b) > 1e-6)
                .min_by(|x, y| x.0.total_cmp(&y.0));
            let Some((_, a, b)) = near else {
                return Some(t("Pick Lines: click a reference plane, a reference line or a line drawn, to draw along it.").to_string());
            };
            let c = Curve::line(a, b);
            match shapes::pick(&c, p, o.offset) {
                Some(c) => self.place_curves(&[c], draw.on.as_ref()),
                None => return Some(t("That line can't be offset so far.").to_string()),
            }
            return None;
        }
        // A spline takes points until Enter, a double-click or a click on its first point, which closes it.
        if tool.shape.open_ended() {
            let first = draw.points.first().copied().filter(|q| draw.points.len() >= 3 && q.dist(p) <= reach);
            if draw.points.last().is_none_or(|q| q.dist(p) > 1e-6) {
                draw.points.push(first.unwrap_or(p));
            }
            if first.is_some() {
                self.finish_line(draw);
            }
            return None;
        }
        draw.points.push(p);
        let tangent = self.tangent_at(draw, lines);
        match shapes::make(tool.shape, &draw.points, &o, tangent) {
            Some(made) => {
                self.place_curves(&made, draw.on.as_ref());
                let last = made.last().map(|c| (c.end(), c.tangent(c.domain().1)));
                draw.points.clear();
                draw.last = last;
                // Chained: the next starts where this one ended.
                if tool.chain && tool.shape.chains() && o.offset == 0.0 {
                    draw.points.extend(last.map(|l| l.0));
                }
                None
            }
            None if tool.shape == Shape::TangentArc && tangent.is_none() && draw.points.len() == 2 => {
                draw.points.clear();
                Some(t("Tangent End Arc: click the end of a line or an arc first.").to_string())
            }
            None if draw.points.len() >= tool.shape.clicks(&o).max(1) => {
                draw.points.clear();
                Some(t("Those points make nothing: click them apart.").to_string())
            }
            None => None,
        }
    }

    /// Enter or a double-click while the tool draws `draw`: a spline made of the points clicked, a chain let go.
    pub(super) fn finish_line(&mut self, draw: &mut SymbolDraw) {
        let tool = &self.views.lines;
        let made = tool.shape.open_ended().then(|| shapes::make(tool.shape, &draw.points, &tool.options(), None)).flatten();
        if let Some(made) = made {
            draw.last = made.last().map(|c| (c.end(), c.tangent(c.domain().1)));
            self.place_curves(&made, draw.on.as_ref());
        }
        draw.points.clear();
    }

    /// The way the line before ran where a tangent arc starts: the last one the tool made, else a line of the family's
    /// ending (or starting) there.
    pub(super) fn tangent_at(&self, draw: &SymbolDraw, lines: &[(P2, P2)]) -> Option<P2> {
        let start = *draw.points.first()?;
        if let Some((end, dir)) = draw.last
            && end.dist(start) <= 1e-6
        {
            return Some(dir);
        }
        lines.iter().find_map(|(a, b)| {
            if b.dist(start) <= 1e-6 && a.dist(*b) > 1e-6 {
                Some((*b - *a).unit())
            } else if a.dist(start) <= 1e-6 && a.dist(*b) > 1e-6 {
                Some((*a - *b).unit())
            } else {
                None
            }
        })
    }

    /// What the shape would make with the cursor at `cursor`: the curves to draw.
    pub(super) fn line_preview(&self, draw: &SymbolDraw, cursor: P2, lines: &[(P2, P2)]) -> Vec<Curve> {
        let tool = &self.views.lines;
        let o = tool.options();
        match tool.shape {
            Shape::PickLines | Shape::Fillet => Vec::new(),
            shape if draw.points.is_empty() && shape.clicks(&o) > 1 => Vec::new(),
            shape => {
                let mut with = draw.clone();
                with.points.push(cursor);
                let tangent = self.tangent_at(&with, lines).filter(|_| !draw.points.is_empty());
                shapes::preview(shape, &draw.points, cursor, &o, tangent)
            }
        }
    }
}

impl BimApp {
    /// The line tool's contextual tab, as the project's "Modify | Place Detail Lines": Line Style (the family's own and the
    /// project's) and Draw.
    pub(crate) fn line_tool_panels(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        let choices = StyleChoices::of(&ed.styles, &self.session.model);
        let (model, truss) = (ed.drawing_model_lines(), ed.is_truss());
        if truss {
            super::truss::webs_panel(ui, ed);
        }
        let tool = &mut ed.views.lines;
        // A model line is drawn as its subcategory is.
        let styled = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            if !model && !truss {
                ribbon::panel(ui, msg!("Line Style"), add);
            }
        };
        styled(ui, &mut |ui: &mut Ui| {
            let none = t(msg!("<Default>")).to_string();
            let shown = if tool.style.trim().is_empty() { none.clone() } else { tool.style.clone() };
            let c = egui::ComboBox::from_id_salt("family-line-tool-style").selected_text(shown).width(150.0).truncate().show_ui(ui, |ui| {
                ui.selectable_value(&mut tool.style, String::new(), &none);
                for name in &choices.line_styles {
                    ui.selectable_value(&mut tool.style, name.clone(), name);
                }
            });
            c.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("Line Style")));
        });
        let mut picked = None;
        ribbon::panel(ui, msg!("Draw"), |ui| {
            picked = crate::draw::shape_rows(ui, if model || truss { &STRAIGHT } else { &SHAPES }, |s| tool.shape == s, |_| {});
        });
        if let Some(s) = picked {
            ed.views.lines.shape = s;
            // A new shape starts afresh.
            if let Some(d) = ed.views.symbol.as_mut() {
                d.points.clear();
            }
        }
    }
}

/// The line tool's Options Bar: Chain, then the shape's Sides, Radius and Offset.
pub(crate) fn options_bar(ui: &mut Ui, tool: &mut LineTool) {
    if tool.shape.chains() {
        ui.checkbox(&mut tool.chain, t("Chain"));
        ui.separator();
    }
    if matches!(tool.shape, Shape::Inscribed | Shape::Circumscribed) {
        let l = ui.label(t("Sides"));
        ui.add(TextEdit::singleline(&mut tool.sides).desired_width(40.0)).labelled_by(l.id);
    }
    if matches!(tool.shape, Shape::Inscribed | Shape::Circumscribed | Shape::Circle) {
        ui.checkbox(&mut tool.radius_on, t("Radius"));
        let r = ui.add_enabled(tool.radius_on, TextEdit::singleline(&mut tool.radius).desired_width(70.0));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t("Radius")));
    }
    if tool.shape.takes_offset() {
        let l = ui.label(t("Offset"));
        ui.add(TextEdit::singleline(&mut tool.offset).desired_width(70.0)).labelled_by(l.id);
    }
}
