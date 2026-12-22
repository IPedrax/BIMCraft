//! Drawing pipes, ducts, cable trays and conduits in every view: a plan, a section or an elevation, and the 3D view on its
//! active work plane. A click lands only on the centre line of what is there (`bimcraft_core::routing::draw`), a run started
//! on another starts at its height, and where the offset has changed since the start the next click makes a riser first; over
//! the same point, the riser alone. The core works the points out; this keeps where the run under way began, asks for them
//! and runs the carrier's command.
//!
//! The area: `docs/areas/routing.md` ("Drawing in every view").

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model, TOL};
use bimcraft_core::render::View;
use bimcraft_core::routing::draw::{self, Caught, Near, Upright};
use bimcraft_core::routing::offered::{self, Offered};
use bimcraft_core::routing::{Carrier, Size, tools};
use bimcraft_core::runs_of;
use bimcraft_core::view3d::{Camera, P3};
use bimcraft_core::workplane::Frame;
use egui::{Align2, Painter, Pos2, Rect, Stroke, Ui, vec2};
use serde_json::{Value, json};

use crate::canvas::{PICK, SNAP, tag};
use crate::lang::{t, tf};
use crate::structure::command;
use crate::style::canvas_pal;
use crate::{BimApp, Status, Tool};

/// Where the run under way began.
#[derive(Clone, Debug)]
pub(crate) struct RunFrom {
    pub(crate) category: &'static str,
    /// The tool's start as its view has it (a plan's or the 3D view's x and y, a section's along and up): whose start it is.
    mark: P2,
    /// Its centre in the model.
    pub(crate) at: P3,
    /// The Options Bar's offset when it was picked, as typed: changed since, the run goes to the new one.
    typed: String,
    /// Whether it started on another run or a connector.
    caught: bool,
    /// That one's size, which Inherit Size takes.
    size: Option<Size>,
    /// Whether the run and those chained on it stay at its height, or its depth under the ground, whatever the boxes say, until
    /// one is typed: drawn out of a connector.
    stay: bool,
    /// Whether it is where the run before it ended.
    chained: bool,
}

/// What the Options Bar says of the next run, with where it starts.
#[derive(Clone, Debug)]
pub(crate) struct Draft {
    pub(crate) category: &'static str,
    /// Its command's type and size.
    params: Value,
    /// The height of its centre over the plane it is drawn on.
    offset: f64,
    /// Per cent it falls.
    slope: f64,
    pub(crate) from: Option<RunFrom>,
    /// Whether it stays at its start's height, the Offset box being as it was there.
    held: bool,
    /// How deep under the ground it lies, an irrigation pipe's with Follow Ground on: over ground, its heights are the ground's.
    follow: Option<f64>,
}

impl Draft {
    /// The command's parameters for a run that follows the ground from over `a` to over `b`, and where it ends. None with Follow
    /// Ground off, no ground under its start, or `b` straight over `a`: it is then drawn through its points in space.
    fn following(&self, m: &Model, level: Id, a: P2, b: P2) -> Option<(Value, P3)> {
        let depth = self.follow.filter(|_| a.dist(b) > TOL)?;
        let host = bimcraft_core::irrigation::follow::host_at(m, a)?;
        // Started on another pipe or a connector, it goes on at that one's depth, so the two meet, and a chain from there; ended on
        // one that a pipe must meet where it is, at that one's, where its start leaves it free.
        let under = |p: P3| bimcraft_core::irrigation::follow::depth_of(m, host, p);
        let start = self.from.as_ref().filter(|f| f.caught || f.stay).map(|f| f.at);
        let bound = start.filter(|p| offered::exact(m, *p) || self.from.as_ref().is_some_and(|f| f.chained)).and_then(under);
        let end = || self.met(m, level, b, start.map_or(0.0, |p| p[2])).and_then(under);
        let depth = bound.or_else(end).or_else(|| start.and_then(under)).unwrap_or(depth);
        let mut p = self.params.clone();
        p["points"] = json!([[a.0, a.1], [b.0, b.1]]);
        p["level"] = json!(level);
        p["follow"] = json!({"host": m.guid(host).to_string(), "depth": depth});
        let end = runs_of(m, &p, self.category).ok().and_then(|made| Some(m.run_geom(made.last()?)?.b)).unwrap_or([b.0, b.1, 0.0]);
        Some((p, end))
    }

    /// Where an irrigation pipe ended at `b` of `level`'s plan must be to meet the connector or the pipe's end there, the one
    /// nearest height `z`; none where there is none, or what is there only stands over its pipe.
    fn met(&self, m: &Model, level: Id, b: P2, z: f64) -> Option<P3> {
        let at = [b.0, b.1, draw::height_at(m, level, b, Carrier::Pipe, z)?];
        (self.category == bimcraft_core::irrigation::PIPE && offered::exact(m, at)).then_some(at)
    }

    /// The command's parameters for the runs through `points`, and where they end: along the ground, or as they are.
    fn through(&self, m: &Model, level: Id, points: &[P3]) -> Option<(Value, P3)> {
        let (a, b) = (points.first()?, points.last()?);
        self.following(m, level, P2(a[0], a[1]), P2(b[0], b[1])).or_else(|| Some((self.along(level, points), *b)))
    }

    /// The command's parameters for the runs through `points`.
    fn along(&self, level: Id, points: &[P3]) -> Value {
        let mut p = self.params.clone();
        p["points"] = json!(points);
        p["justify"] = json!("centre");
        p["level"] = json!(level);
        p
    }
}

/// The carrier a run tool of `category` draws; none for a beam, a footing, a wire.
fn carrier_of(tool: &Tool) -> Option<(&'static str, Carrier, Option<P2>)> {
    match *tool {
        Tool::Run(category, start) => Some((category, Carrier::of(category)?, start)),
        _ => None,
    }
}

/// Whether `tool` draws a pipe, a duct, a cable tray or a conduit.
pub(crate) fn routes(tool: &Tool) -> bool {
    carrier_of(tool).is_some()
}

/// The runs `params` would make, drawn by their edges where `screen` puts a point of the model, and how long the last is.
fn sketch(p: &Painter, m: &Model, category: &str, params: &Value, screen: &dyn Fn(P3) -> Option<Pos2>, cursor: Pos2) {
    let accent = Stroke::new(1.0, canvas_pal().accent);
    let made = runs_of(m, params, category).unwrap_or_default();
    for e in &made {
        for [a, b] in draw::wire(m, e) {
            if let (Some(a), Some(b)) = (screen(a), screen(b)) {
                p.line_segment([a, b], accent);
            }
        }
        if let Some(g) = m.run_geom(e)
            && let (Some(a), Some(b)) = (screen(g.a), screen(g.b))
        {
            p.extend(egui::Shape::dashed_line(&[a, b], accent, 8.0, 4.0));
        }
    }
    if let Some(g) = made.last().and_then(|e| m.run_geom(e)) {
        let long = (0..3).map(|k| (g.b[k] - g.a[k]).powi(2)).sum::<f64>().sqrt();
        tag(p, cursor + vec2(12.0, -12.0), Align2::LEFT_BOTTOM, m.with_unit(long));
    }
}

/// The mark of where a click lands: a diamond, and what it landed on.
fn mark(p: &Painter, m: &Model, at: Pos2, caught: Option<Caught>) {
    let diamond = [vec2(0.0, -6.0), vec2(6.0, 0.0), vec2(0.0, 6.0), vec2(-6.0, 0.0)].map(|d| at + d).to_vec();
    p.add(egui::Shape::closed_line(diamond, Stroke::new(2.0, canvas_pal().accent)));
    if let Some((c, e)) = caught.and_then(|c| Some((c, m.elements.get(c.id)?))) {
        let name = tf("{} of {} {}", &[t(c.kind.name()), &crate::lang::category(e.category(), false), &c.id.to_string()]);
        tag(p, at + vec2(12.0, 14.0), Align2::LEFT_TOP, name);
    }
}

/// The run tool in the 3D view: what it draws, and the plane it draws on. Read before the view's own state is borrowed.
pub(crate) struct InSpace {
    draft: Draft,
    pub(crate) carrier: Carrier,
    /// The active work plane moved by the offset, its normal the way the offset goes.
    frame: Frame,
    angle: f64,
}

/// Where a click in the 3D view lands.
#[derive(Clone, Copy)]
pub(crate) struct Landed {
    pub(crate) at: P3,
    caught: Option<Caught>,
}

impl InSpace {
    /// Where pixel `at` of `cam` lands (`ppp` pixels a point): over the start itself, on its place in the plane; on what of the
    /// carrier `shown` shows there; else on the plane, at the angles and steps a plan draws in.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn land(
        &self,
        m: &Model,
        cam: &Camera,
        at: (f64, f64),
        ppp: f64,
        square: bool,
        shown: &dyn Fn(Id) -> bool,
        marked: Option<Caught>,
    ) -> Option<Landed> {
        let project = |p: P3| {
            let (x, y, z) = cam.project(p);
            (x.is_finite() && y.is_finite() && z.is_finite()).then_some((x, y))
        };
        let foot = self.draft.from.as_ref().map(|f| self.frame.nearest(f.at));
        let on = |p: P3| project(p).is_some_and(|(x, y)| (x - at.0).hypot(y - at.1) <= SNAP * ppp);
        if let (Some(from), Some(foot)) = (&self.draft.from, foot)
            && (on(from.at) || on(foot))
        {
            return Some(Landed { at: foot, caught: None });
        }
        // The start is where it is; an end stays on the plane.
        let place = |c: Caught| Landed { at: if foot.is_some() { self.frame.nearest(c.at) } else { c.at }, caught: Some(c) };
        if let Some(c) = marked {
            return Some(place(c));
        }
        let reach = Near { point: SNAP * ppp, line: f64::from(PICK) * ppp };
        let of = |id: Id| shown(id) && draw::of_carrier(m, id, self.carrier);
        if let Some(c) = draw::centre_near(m, &of, &project, at, reach) {
            return Some(place(c));
        }
        let q = draw::on_frame(cam, at, &self.frame)?;
        let from = foot.map(|f| self.frame.coordinates(f));
        let q = draw::stepped(self.frame.coordinates(q), from, square, self.angle, reach.line / cam.scale.max(1e-9));
        Some(Landed { at: self.frame.point(q), caught: None })
    }

    /// The command's parameters for the runs a click landing at `to` makes, and where they end; none for the start.
    fn next(&self, m: &Model, to: P3) -> Option<(Value, P3)> {
        let from = self.draft.from.as_ref()?;
        let points = draw::path(from.at, to, self.frame.normal, self.draft.slope)?;
        self.draft.through(m, draw::level_of(m, &points)?, &points)
    }

    /// The runs a click landing at `l` would make, drawn before it.
    pub(crate) fn show(&self, p: &Painter, m: &Model, l: Landed, screen: &dyn Fn(P3) -> Pos2) {
        let screen = |q: P3| Some(screen(q)).filter(|q| q.is_finite());
        let Some(cursor) = screen(l.at) else { return };
        if let Some((params, _)) = self.next(m, l.at) {
            sketch(p, m, self.draft.category, &params, &screen, cursor);
        }
        mark(p, m, cursor, l.caught);
    }
}

impl BimApp {
    /// What the Options Bar says of the next run of `category`, started at `from`; an error where a box can't be read.
    fn draft(&self, m: &Model, category: &'static str, from: Option<RunFrom>) -> Result<Draft, String> {
        let mut params = self.typed(category, json!({}));
        let name = params["type"].as_str().map(String::from).or_else(|| m.default_type(category).map(String::from)).unwrap_or_default();
        let taken = from.as_ref().filter(|_| self.routing.inherit_size).and_then(|f| f.size);
        let own = self.routing.size.get(category).copied();
        let size = taken.or(own).filter(|s| tools::sizes(m, category, &name).contains(s));
        if let Some(size) = size {
            params["size"] = json!(size);
        }
        let z = m.units.parse(&self.beam_offset).ok_or_else(|| tf("{}: `{}` is not a height", &[command(category), &self.beam_offset]))?;
        let offset = draw::centre(m, category, &name, size, self.run_justify, z);
        let slope = if category == "pipe" { self.routing.slope_typed()?.unwrap_or(0.0) } else { 0.0 };
        let held =
            from.as_ref().is_some_and(|f| f.typed == self.heights(category) && (!f.caught || f.stay || self.routing.inherit_elevation));
        // A depth typed since is what is asked for.
        let from = from.map(|f| RunFrom { stay: f.stay && f.typed == self.heights(category), ..f });
        let follow = if category == bimcraft_core::irrigation::PIPE { self.irrigation_depth(m)? } else { None };
        Ok(Draft { category, params, offset, slope, from, held, follow })
    }

    /// What the Options Bar says of how high a run of `category` lies, as typed: its offset, and an irrigation pipe's depth.
    fn heights(&self, category: &str) -> String {
        if category == bimcraft_core::irrigation::PIPE {
            format!("{} {}", self.beam_offset, self.site.irrigation.depth)
        } else {
            self.beam_offset.clone()
        }
    }

    /// Where the run under way of `category` whose tool starts at `start` began, where it was picked in the window.
    fn began(&self, category: &str, start: Option<P2>) -> Option<RunFrom> {
        self.routing.from.clone().filter(|f| f.category == category && Some(f.mark) == start)
    }

    /// The same in a plan of `level`, worked out where the start was set otherwise.
    fn began_in_plan(&self, m: &Model, category: &'static str, level: Id, start: P2) -> Result<RunFrom, String> {
        match self.began(category, Some(start)) {
            Some(f) => Ok(f),
            None => self.begins_in_plan(m, category, level, start),
        }
    }

    /// Where a run of `category` started at `p` of `level`'s plan begins: at the height of what of its carrier is there, else at
    /// the Options Bar's.
    fn begins_in_plan(&self, m: &Model, category: &'static str, level: Id, p: P2) -> Result<RunFrom, String> {
        let base = m.elevation(m.guid(level));
        let z = base + self.draft(m, category, None)?.offset;
        let carrier = Carrier::of(category);
        let there = carrier.and_then(|c| draw::height_at(m, level, p, c, z));
        let size = carrier.and_then(|c| tools::inherited(m, level, p, c)).and_then(|(_, size)| size);
        Ok(RunFrom {
            category,
            mark: p,
            at: [p.0, p.1, there.unwrap_or(z)],
            typed: self.heights(category),
            caught: there.is_some(),
            size,
            // From a connector at or under its level, an irrigation pipe goes on where that is.
            stay: category == bimcraft_core::irrigation::PIPE
                && there.is_some_and(|z| z <= base + TOL && self.on_connector(m, [p.0, p.1, z])),
            chained: false,
        })
    }

    /// The command's parameters for the runs a click at `b` of `level`'s plan makes from `a`, and where they end: one level
    /// run where nothing has changed, at the Options Bar's justification; else through points in space. None where they come
    /// to nothing.
    pub(crate) fn plan_next(&self, m: &Model, category: &'static str, level: Id, a: P2, b: P2) -> Result<Option<(Value, P3)>, String> {
        let d = self.draft(m, category, Some(self.began_in_plan(m, category, level, a)?))?;
        if let Some(along) = d.following(m, level, a, b) {
            return Ok(Some(along));
        }
        let Some(from) = &d.from else { return Ok(None) };
        let said = m.elevation(m.guid(level)) + d.offset;
        // On a level with no ground: to the height of the connector it ends on, from there where its start is free.
        if let Some(end) = d.met(m, level, b, from.at[2]).filter(|e| (e[2] - said).abs() > TOL && a.dist(b) > TOL) {
            let start = if from.caught || from.chained { from.at } else { [a.0, a.1, end[2]] };
            return Ok(draw::path(start, end, draw::UP, 0.0).map(|points| (d.along(level, &points), end)));
        }
        let z = if d.held { from.at[2] } else { said };
        if (from.at[2] - z).abs() <= TOL && (z - said).abs() <= TOL {
            if a.dist(b) <= TOL {
                return Ok(None);
            }
            let params = self.run_params(m, category, level, a, b)?;
            return Ok(Some((params, [b.0, b.1, z - d.slope / 100.0 * a.dist(b)])));
        }
        let Some(points) = draw::path(from.at, [b.0, b.1, z], draw::UP, d.slope) else { return Ok(None) };
        Ok(points.last().map(|end| (d.along(level, &points), *end)))
    }

    /// A click of a carrier's tool at `p` of `level`'s plan: its start, then its end, which makes the runs to it.
    pub(crate) fn place_routed(&mut self, level: Id, p: P2) {
        let Some((category, _, start)) = carrier_of(&self.tool) else { return };
        let m = Arc::clone(&self.session.model);
        let done = match start {
            None => self.begins_in_plan(&m, category, level, p).map(|from| self.begin_run(from)),
            Some(a) => self.plan_next(&m, category, level, a, p).map(|next| {
                if let Some((params, end)) = next {
                    self.make_runs(category, params, p, end, Some(level));
                }
            }),
        };
        if let Err(text) = done {
            self.status = Status { text, error: true, folders: Vec::new() };
        }
    }

    /// Whether a component's connector is at `at`.
    fn on_connector(&self, m: &Model, at: P3) -> bool {
        m.ports().near(at).iter().any(|p| matches!(p.end, bimcraft_core::routing::ports::End::Connector(_)))
    }

    /// A run of `category` begun at connector `o`, whose place the view has at `mark`: at its height, in its size. An irrigation
    /// pipe out of one over its level (a pump's) goes down to its own.
    pub(crate) fn begin_from(&mut self, category: &'static str, o: &Offered, mark: P2) {
        let m = Arc::clone(&self.session.model);
        let name = self.types.get(category).cloned().or_else(|| m.default_type(category).map(String::from)).unwrap_or_default();
        if let Some(size) = o.size.filter(|s| tools::sizes(&m, category, &name).contains(s)) {
            self.routing.size.insert(category, size);
        }
        let ground = match m.elements.get(o.id) {
            Some(Element::Component(c)) => m.elevation(c.level),
            _ => 0.0,
        };
        let stay = category != bimcraft_core::irrigation::PIPE || o.at[2] <= ground + TOL || offered::exact(&m, o.at);
        let typed = self.heights(category);
        self.begin_run(RunFrom { category, mark, at: o.at, typed, caught: true, size: o.size, stay, chained: false });
    }

    fn begin_run(&mut self, from: RunFrom) {
        self.tool = Tool::Run(from.category, Some(from.mark));
        self.routing.from = Some(from);
    }

    /// Runs the carrier's command, tags what it made in `plan` with Tag on Placement, and with Chain goes on from `end`, which
    /// the view has at `mark`.
    fn make_runs(&mut self, category: &'static str, params: Value, mark: P2, end: P3, plan: Option<Id>) {
        let size = params.get("size").and_then(|s| Size::parse(s).ok());
        let Some(made) = self.run(command(category), params) else { return };
        if let Some(level) = plan.filter(|_| self.routing.tag) {
            self.run("tag", json!({"ids": made["ids"], "level": level}));
        }
        if self.chain {
            let typed = self.heights(category);
            let stay = self.routing.from.as_ref().is_some_and(|f| f.stay && f.typed == typed);
            self.begin_run(RunFrom { category, mark, at: end, typed, caught: false, size, stay, chained: true });
        } else {
            self.tool = Tool::Run(category, None);
            self.routing.from = None;
        }
    }

    // ---------- Sections and elevations ----------

    /// The command's parameters for the run from the start to `q` of section or elevation `view`, and where it ends: straight
    /// there, as deep in the view as it started, falling at the slope where it is drawn level.
    fn section_next(&self, m: &Model, category: &'static str, view: &Upright, start: P2, q: P2) -> Result<Option<(Value, P3)>, String> {
        let d = self.draft(m, category, self.began(category, Some(start)))?;
        let Some(from) = &d.from else { return Ok(None) };
        let mut to = view.point(q, view.depth(from.at)).map(|x| (x * 1e3).round() / 1e3 + 0.0);
        if (to[2] - from.at[2]).abs() <= TOL {
            to[2] = from.at[2] - d.slope / 100.0 * start.dist(q);
        }
        let points = [from.at, to];
        if (0..3).all(|k| (to[k] - from.at[k]).abs() <= TOL) {
            return Ok(None);
        }
        Ok(draw::level_of(m, &points).and_then(|level| d.through(m, level, &points)))
    }

    /// A click of a carrier's tool at `q` of section or elevation `id`, on `caught` where it landed on something.
    pub(crate) fn place_routed_in_section(&mut self, id: Id, q: P2, caught: Option<Caught>) {
        let Some((category, carrier, start)) = carrier_of(&self.tool) else { return };
        let m = Arc::clone(&self.session.model);
        let Some(view) = Upright::of(&m, id) else { return };
        let done = match start {
            None => {
                let at = caught.map_or_else(|| view.point(q, 0.0), |c| c.at);
                let size = caught.and_then(|c| draw::size_at(&m, c.id, c.at, carrier));
                self.begin_run(RunFrom {
                    category,
                    mark: q,
                    at,
                    typed: self.heights(category),
                    caught: caught.is_some(),
                    size,
                    stay: false,
                    chained: false,
                });
                Ok(())
            }
            Some(a) => self.section_next(&m, category, &view, a, q).map(|next| {
                if let Some((params, end)) = next {
                    self.make_runs(category, params, view.seen(end), end, None);
                }
            }),
        };
        if let Err(text) = done {
            self.status = Status { text, error: true, folders: Vec::new() };
        }
    }

    /// A carrier's tool in section or elevation `id`: what a click would make, drawn, and the click done. Whether that is the
    /// tool on.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn route_in_section(
        &mut self,
        ui: &Ui,
        p: &Painter,
        rect: Rect,
        view: View,
        id: Id,
        local: Option<(f32, f32)>,
        clicked: bool,
        hovered: Option<Id>,
    ) -> bool {
        let Some((category, carrier, start)) = carrier_of(&self.tool) else { return false };
        let m = Arc::clone(&self.session.model);
        let Some(upright) = Upright::of(&m, id) else { return false };
        let reach = Near { point: SNAP / view.scale, line: f64::from(PICK) / view.scale };
        let raw = local.map(|q| view.mm(q));
        let on_mark = local.and_then(|(x, y)| crate::connectors::marked(&self.routing, &self.tool, rect.min + vec2(x, y), carrier));
        let caught = on_mark.or_else(|| raw.and_then(|q| upright.centre_near(&m, carrier, q, reach)));
        // What it lends a point here is its centre, never its sides.
        let lends = hovered.filter(|h| !draw::of_carrier(&m, *h, carrier));
        let from: Vec<P2> = start.into_iter().collect();
        let mut cursor = caught.map(|c| upright.seen(c.at)).or_else(|| raw.map(|q| self.section_snap(&m, id, view, lends, q, &from)));
        if let (Some(a), Some(q)) = (start, cursor)
            && ui.input(|i| i.modifiers.shift)
        {
            let d = q - a;
            cursor = Some(a + if d.0.abs() > d.1.abs() { P2(d.0, 0.0) } else { P2(0.0, d.1) });
        }
        self.canvas.cursor = cursor;
        // The plan's cached snap belongs to other coordinates.
        self.canvas.found.set(None);
        self.tab_cycle = false;
        let Some(q) = cursor else { return true };
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        if let Some(a) = start
            && let Ok(Some((params, _))) = self.section_next(&m, category, &upright, a, q)
        {
            sketch(p, &m, category, &params, &|v| Some(screen(upright.seen(v))), screen(q));
        }
        mark(p, &m, screen(q), caught);
        if clicked {
            self.place_routed_in_section(id, q, caught);
        }
        true
    }

    // ---------- The 3D view ----------

    /// The carrier's tool on in 3D view `active`, on its active work plane; an error where the plane or the Options Bar can't
    /// be read. None where another tool is on.
    pub(crate) fn route_in_space(&self, m: &Model, active: Option<Id>) -> Option<Result<InSpace, String>> {
        let (category, carrier, start) = carrier_of(&self.tool)?;
        let read = || {
            let plane = m.work_plane(active).resolve(m)?;
            let draft = self.draft(m, category, self.began(category, start))?;
            let up = draw::upward(plane.normal);
            let plane = Frame { origin: plane.origin, normal: up };
            let over = match &draft.from {
                Some(from) if draft.held => (0..3).map(|k| (from.at[k] - plane.origin[k]) * up[k]).sum(),
                _ => draft.offset,
            };
            Ok(InSpace { draft, carrier, frame: plane.moved(over), angle: self.snaps_now().angle })
        };
        Some(read())
    }

    /// A click of a carrier's tool in the 3D view, where it landed; none, where the view sees the work plane edge-on.
    pub(crate) fn place_routed_in_space(&mut self, route: Result<InSpace, String>, landed: Option<Landed>) {
        let (route, l) = match (route, landed) {
            (Ok(r), Some(l)) => (r, l),
            (Err(text), _) => {
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            }
            (Ok(_), None) => {
                let title = crate::structure::title(&self.tool).map(t).unwrap_or_default();
                let text = tf("{}: the view sees its work plane edge-on: turn the view, or set another work plane (Set)", &[title]);
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            }
        };
        let m = Arc::clone(&self.session.model);
        let category = route.draft.category;
        if route.draft.from.is_none() {
            let size = l.caught.and_then(|c| draw::size_at(&m, c.id, c.at, route.carrier));
            let mark = P2(l.at[0], l.at[1]);
            let typed = self.heights(category);
            self.begin_run(RunFrom { category, mark, at: l.at, typed, caught: l.caught.is_some(), size, stay: false, chained: false });
        } else if let Some((params, end)) = route.next(&m, l.at) {
            self.make_runs(category, params, P2(end[0], end[1]), end, None);
        }
    }

    /// The runs and fittings a click at `b` of `level`'s plan would make from `a`.
    pub(crate) fn plan_preview(&self, m: &Model, category: &'static str, level: Id, a: P2, b: P2) -> Vec<Element> {
        let Ok(Some((params, _))) = self.plan_next(m, category, level, a, b) else { return Vec::new() };
        let mut all = runs_of(m, &params, category).unwrap_or_default();
        all.extend(self.fittings_of(category, &params));
        all
    }
}
