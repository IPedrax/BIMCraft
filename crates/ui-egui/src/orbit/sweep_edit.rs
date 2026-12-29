//! A wall sweep picked and changed in the 3D view, a section or an elevation, and changed in a plan once it is picked, as Revit's Modify | Wall Sweeps: a click on a sweep selects it (its wall
//! selected, the sweep marked); the tab's Wall Sweep panel holds Add/Remove Walls (a click on another wall runs the same sweep
//! along it at the same height, a click on a wall that has it takes it off) and Modify Returns (Return Options: Straight Cut
//! or Return, and the Angle; the free end nearest the cursor is marked, the pointer a cutter drawn here, and a click returns
//! that end or cuts it straight, one `wall_sweep_returns`). Place Wall Sweep's Placement panel: Horizontal, Vertical and
//! Restart Wall Sweep, the height of the first sweep placed held for the walls after it until Restart.

use super::*;
use bimcraft_core::view3d::Sight;
use bimcraft_core::walls::sweep_ends::{self, EndKind, EndPath, SweepEnd};
use bimcraft_core::walls::sweeps::{self, SweepFace, WallSweep};
use serde_json::Value;

/// How near a pick must be to a sweep, mm, to be on it.
const ON_SWEEP: f64 = 5.0;
/// How far from the cursor's point an end may be and still be the one Modify Returns marks, mm.
const END_REACH: f64 = 1500.0;

/// What the cursor is over, for the sweep tools: the element and the point on its surface; the end Modify
/// Returns would change; whether the cutter was drawn for the pointer this frame.
#[derive(Default)]
pub(crate) struct Hover {
    pub(super) under: Option<(Id, P3)>,
    /// Add/Remove Walls' sweep would run on the side of that wall the section or the elevation doesn't see.
    away: bool,
    end: Option<SweepEnd>,
    cutter: bool,
    /// The end grip being dragged, and the offset it would leave; the grip under the pointer.
    pub(super) grip: Option<Grip>,
    pub(super) held: Option<f64>,
    pub(super) hot_grip: Option<Grip>,
    /// The sweep under the pointer in Modify, lit in place of its wall, as Revit preselects it; Tab goes on to the wall. Or a
    /// roof's fascia, likewise (`fascias.rs`): the wall or the roof, and which of its sweeps or fascias.
    pub(super) hot: Option<(Id, usize)>,
    /// The sweep (or fascia) under the pointer that Tab went on from, to its wall (or roof), until the pointer leaves it.
    pub(super) passed: Option<(Id, usize)>,
}

/// The sweep of wall `hovered` under the pointer, where the pointer is on that wall now (`h.under`): what Modify lights and a
/// click takes.
pub(super) fn hovered_sweep(m: &Model, hovered: Option<Id>, h: &Hover) -> Option<(Id, usize)> {
    let (id, q) = h.under?;
    if hovered != Some(id) {
        return None;
    }
    sweep_ends::which(m, id, q, ON_SWEEP).map(|i| (id, i))
}

/// A grip on a selected sweep's end at its wall's start or end: dragged along the wall, it moves that end in or out
/// (`wall_sweep_extent`), its return with it.
#[derive(Clone, Debug)]
pub(crate) struct Grip {
    wall: Id,
    sweep: usize,
    /// `start_offset` or `end_offset`.
    key: &'static str,
    /// Where the end stands now, and the way out of the wall's face there.
    pub(super) at: P3,
    across: P2,
    /// Its offset from the wall's end now, mm.
    offset: f64,
    /// The finish face where the end can move, and the other end's offset from the other end.
    path: EndPath,
    other: f64,
}

/// How close, mm, a dragged end may come to the other before the two would be one point (1/16"), which is refused.
const NEAREST: f64 = 1.6;

impl Grip {
    /// Where the end would be with the pointer at `q` (on the plane of the sweep's origin), as an offset from its own wall
    /// end: moved along the wall, out lengthening it, never past either of the wall's ends; whole millimetres. Past the other
    /// end it may go, as in Revit: the sweep then runs between the two.
    pub(super) fn offset_to(&self, q: P3) -> f64 {
        let to = self.path.offset(P2(q[0], q[1])).round();
        if to.is_finite() { to.min(self.path.length()) } else { self.offset }
    }

    /// Where the end would be with the pointer at pixel `at` of a section or an elevation, as an offset from its own wall end:
    /// where the pointer's line of sight meets the wall's face in plan.
    fn offset_seen(&self, sight: &Sight, at: (f64, f64)) -> Option<f64> {
        let (a, b) = (sight.point_at(at, 0.0), sight.point_at(at, -1000.0));
        self.path.on_line(P2(a[0], a[1]), P2(b[0] - a[0], b[1] - a[1]), self.offset).map(f64::round)
    }

    /// Whether the end shows in the view of `sight`, and can be dragged there: a section or an elevation sees it, on a face that
    /// looks at it.
    fn shows(&self, sight: &Sight) -> bool {
        !sight.is_cut() || sight.faces(self.across) && sight.line([self.at, self.at]).is_some()
    }

    /// Both offsets the sweep would have with this end dragged to `to`, by their keys: this end's and the other's. Dragged
    /// past the other end, the two swap sides and the sweep runs between them. None where the two would be one point.
    pub(super) fn offsets(&self, to: f64) -> Option<[(&'static str, f64); 2]> {
        let other_key = if self.key == "start_offset" { "end_offset" } else { "start_offset" };
        // The other end, as an offset from this end's wall end.
        let length = self.path.length();
        let far = length - self.other;
        if (to - far).abs() < NEAREST {
            return None;
        }
        Some(if to < far {
            [(self.key, to), (other_key, self.other)]
        } else {
            [(self.key, far.round()), (other_key, (length - to).max(0.0).round())]
        })
    }

    /// Where the end would stand at offset `to`.
    fn at_offset(&self, to: f64) -> P3 {
        let p = self.path.at(to);
        [p.0, p.1, self.at[2]]
    }

    /// What `wall_sweep_extent` is given to leave the end at offset `to`: none where it would meet the other end.
    pub(super) fn command(&self, to: f64) -> Option<Value> {
        let [(k0, v0), (k1, v1)] = self.offsets(to)?;
        Some(json!({"wall": self.wall, "sweep": self.sweep, k0: v0, k1: v1}))
    }
}

/// The grips of sweep `sel` (its wall and index): its ends at the wall's start and end. None for no sweep, or a vertical one.
pub(super) fn grips(m: &Model, sel: Option<(Id, usize)>) -> Vec<Grip> {
    let Some((wall, sweep)) = sel else { return Vec::new() };
    let Some(s) = m.wall(wall).and_then(|w| w.sweeps.get(sweep)) else { return Vec::new() };
    sweep_ends::ends(m, wall)
        .into_iter()
        .filter(|e| e.sweep == sweep)
        .filter_map(|e| {
            let (key, offset, other) = match e.kind {
                EndKind::Start => ("start_offset", s.start_offset, s.end_offset),
                EndKind::End => ("end_offset", s.end_offset, s.start_offset),
                EndKind::Jamb => return None,
            };
            let path = sweep_ends::end_path(m, wall, sweep, e.kind)?;
            Some(Grip { wall, sweep, key, at: e.at, across: e.across, offset, path, other })
        })
        .collect()
}

/// The grip of `grips` at `at` on screen.
fn grip_at(grips: &[Grip], at: Pos2, screen: &dyn Fn(P3) -> Pos2) -> Option<Grip> {
    grips.iter().find(|g| screen(g.at).distance(at) <= crate::section_box::GRIP + 2.0).cloned()
}

impl Hover {
    /// The end grips' drag, in whatever view `response` is of: a press on one of `grips` takes it where nothing else has the press
    /// (`free`), `to` says the offset the pointer would leave it at, and the grip under the pointer lights. What
    /// `wall_sweep_extent` is given once the drag ends.
    pub(super) fn drag(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        grips: &[Grip],
        free: bool,
        screen: &dyn Fn(P3) -> Pos2,
        to: &dyn Fn(&Grip, Pos2) -> Option<f64>,
    ) -> Option<Value> {
        let (origin, latest) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
        if self.grip.is_none()
            && free
            && response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = origin
        {
            self.grip = grip_at(grips, origin, screen);
        }
        if grips.is_empty() {
            self.grip = None;
        }
        self.held = self.grip.as_ref().zip(latest).and_then(|(g, now)| to(g, now));
        let done = if response.drag_stopped() { self.grip.take().zip(self.held.take()).and_then(|(g, to)| g.command(to)) } else { None };
        let hover = response.hover_pos().filter(|_| self.grip.is_none() && free);
        self.hot_grip = hover.and_then(|at| grip_at(grips, at, screen));
        done
    }
}

impl Orbit {
    /// Esc while a sweep's end is dragged: the end stays where it was. Whether one was.
    pub(crate) fn drop_sweep_grip(&mut self) -> bool {
        self.sweep_edit.held = None;
        self.sweep_edit.grip.take().is_some()
    }
}

/// Return Options: Return (else Straight Cut) and the angle, in degrees, a return turns by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ReturnOptions {
    pub(crate) returned: bool,
    pub(crate) angle: f64,
}

impl Default for ReturnOptions {
    fn default() -> Self {
        ReturnOptions { returned: true, angle: 90.0 }
    }
}

/// Which key of `wall_sweep_returns` an end is.
fn end_key(kind: EndKind) -> &'static str {
    match kind {
        EndKind::Start => "start",
        EndKind::End => "end",
        EndKind::Jamb => "openings",
    }
}

impl BimApp {
    /// The sweep selected: its wall and its index in the wall's sweeps.
    #[cfg(test)]
    pub(crate) fn sweep_selected(&self) -> Option<(Id, usize)> {
        self.sweep_sel
    }

    /// The wall Add/Remove Walls lights, and whether a click takes the sweep off it.
    #[cfg(test)]
    pub(crate) fn sweep_walls_lit(&self) -> Option<(Id, bool)> {
        self.sweep_walls_aim().map(|(wall, _, off)| (wall, off))
    }

    /// Whether an end grip is lit, and the offset the end being dragged is held at.
    #[cfg(test)]
    pub(crate) fn sweep_grip_state(&self) -> (bool, Option<f64>) {
        (self.orbit.sweep_edit.hot_grip.is_some(), self.orbit.sweep_edit.held)
    }

    #[cfg(test)]
    pub(crate) fn select_sweep(&mut self, wall: Id, sweep: usize) {
        self.selection = vec![wall];
        self.sweep_sel = Some((wall, sweep));
    }

    /// The sweep a tool of Modify | Wall Sweeps works on, or the one selected.
    pub(super) fn sweep_in_hand(&self) -> Option<(Id, usize)> {
        match self.tool {
            Tool::SweepReturns { wall, sweep } | Tool::SweepWalls { wall, sweep } => Some((wall, sweep)),
            _ => self.sweep_sel,
        }
    }

    /// Return Options as they stand: Return (else Straight Cut), and the angle.
    #[cfg(test)]
    pub(crate) fn return_options(&self) -> (bool, f64) {
        (self.sweep_return.returned, self.sweep_return.angle)
    }

    /// The sweep lit under the pointer.
    #[cfg(test)]
    pub(crate) fn sweep_hot(&self) -> Option<(Id, usize)> {
        self.orbit.sweep_edit.hot
    }

    #[cfg(test)]
    pub(crate) fn orbit_sweep_under(&self) -> Option<(Id, P3)> {
        self.orbit.sweep_edit.under
    }

    /// The end Modify Returns would change, under the cutter.
    #[cfg(test)]
    pub(crate) fn sweep_end_hot(&self) -> Option<&SweepEnd> {
        self.orbit.sweep_edit.end.as_ref()
    }

    /// Whether the cutter stood for the pointer in the last frame.
    #[cfg(test)]
    pub(crate) fn cutter_shown(&self) -> bool {
        self.orbit.sweep_edit.cutter
    }

    /// The sweep tools' look at what is under the pointer: the surface there, and for Modify Returns the selected sweep's end
    /// nearest it.
    pub(super) fn sweep_edit_hover(&mut self, aim: &by_camera::Aim) {
        let base = aim.model;
        let tools = matches!(self.tool, Tool::Modify | Tool::SweepReturns { .. } | Tool::SweepWalls { .. });
        let under = aim.on.filter(|_| tools).map(|on| (on.id, on.at));
        // Off everything the last point stays, as Wall: Sweep keeps its aim, so a click just off the sweep still takes it.
        // Not for Add/Remove Walls: off every wall there is none to add it to or take it off.
        if under.is_some() || !tools || matches!(self.tool, Tool::SweepWalls { .. }) {
            self.orbit.sweep_edit.under = under;
        }
        self.orbit.sweep_edit.end = match (self.tool.clone(), self.orbit.sweep_edit.under) {
            (Tool::SweepReturns { wall, sweep }, Some((_, q))) => nearest_end(base, wall, sweep, q),
            _ => None,
        };
        self.orbit.sweep_edit.away = match (self.sweep_in_hand(), self.orbit.sweep_edit.under) {
            (Some((wall, sweep)), Some((other, q))) if matches!(self.tool, Tool::SweepWalls { .. }) => {
                let face = base.wall(wall).and_then(|w| w.sweeps.get(sweep)).map(|s| s.face);
                face.is_some_and(|face| faces_away(base, other, face, q, &aim.sight))
            }
            _ => false,
        };
        if self.tool != Tool::WallSweep {
            self.sweep_lock = None;
        }
    }

    /// Where a click of Add/Remove Walls would run the sweep in hand: the wall under the pointer, the sweep along it, and whether
    /// it has it already, so that the click takes it off. None where the view doesn't see that side of the wall.
    fn sweep_walls_aim(&self) -> Option<(Id, WallSweep, bool)> {
        let Tool::SweepWalls { wall, sweep } = self.tool else { return None };
        let m = &self.session.model;
        let s = m.wall(wall)?.sweeps.get(sweep)?;
        let (other, _) = self.orbit.sweep_edit.under.filter(|_| !self.orbit.sweep_edit.away)?;
        let (height, has) = on_wall(m, (wall, s), other)?;
        Some(match has.and_then(|i| m.wall(other)?.sweeps.get(i)) {
            Some(own) => (other, own.clone(), true),
            None => (other, WallSweep { height, start_offset: 0.0, end_offset: 0.0, ..s.clone() }, false),
        })
    }

    /// The grips of the sweep picked that Modify shows in the view of `sight`.
    pub(super) fn sweep_grips(&self, m: &Model, sight: &Sight) -> Vec<Grip> {
        let mut grips = grips(m, self.sweep_sel.filter(|_| self.tool == Tool::Modify));
        grips.retain(|g| g.shows(sight));
        grips
    }

    /// The end grips of the sweep picked, in the section or elevation of `sight`, whose pixels start at `origin`: a drag along the
    /// wall moves that end, as in the 3D view. Whether one has the press, which is then no other drag's.
    pub(crate) fn sweep_grip_drag_section(&mut self, ui: &Ui, response: &egui::Response, sight: &Sight, origin: Pos2, free: bool) -> bool {
        if self.passive {
            return false;
        }
        let model = self.view_model();
        let grips = self.sweep_grips(&model, sight);
        let screen = |q: P3| {
            let (x, y, _) = sight.project(q);
            origin + vec2(x as f32, y as f32)
        };
        let to = |g: &Grip, at: Pos2| g.offset_seen(sight, (f64::from(at.x - origin.x), f64::from(at.y - origin.y)));
        let edit = &mut self.orbit.sweep_edit;
        let had = edit.grip.is_some();
        let extent = edit.drag(ui, response, &grips, free, &screen, &to);
        let has = had || edit.grip.is_some();
        if let Some(params) = extent {
            self.run("wall_sweep_extent", params);
        }
        has
    }

    /// What the tools of a sweep and of a fascia picked are lit with in a plan, which may not draw either: the sweep along its
    /// wall's face or the fascia along its roof's edges, and where a click of Add/Remove Walls would run the sweep, or in the
    /// error colour the wall it would be taken off.
    pub(crate) fn paint_parts_in_plan(&self, p: &egui::Painter, screen: &dyn Fn(P3) -> Pos2) {
        let m = &self.session.model;
        let strip = |line: &[P3], ink: Color32, halo: bool| {
            let line: Vec<Pos2> = line.iter().map(|q| screen(*q)).filter(|q| q.is_finite()).collect();
            if halo {
                p.add(egui::Shape::line(line.clone(), Stroke::new(14.0, ink.gamma_multiply(0.3))));
            }
            p.add(egui::Shape::line(line, Stroke::new(if halo { 8.0 } else { 6.0 }, ink)));
        };
        let along = |wall: Id, s: &WallSweep, ink: Color32, halo: bool| {
            for line in sweep_ends::plan_lines(m, wall, s) {
                strip(&line.iter().map(|q| [q.0, q.1, 0.0]).collect::<Vec<_>>(), ink, halo);
            }
        };
        if let Some((wall, s)) = self.sweep_in_hand().and_then(|(wall, i)| Some((wall, m.wall(wall)?.sweeps.get(i)?))) {
            along(wall, s, pal().accent, false);
            if let Some((other, there, off)) = self.sweep_walls_aim().filter(|_| !self.passive) {
                let colors = crate::style::canvas_pal();
                along(other, &there, if off { colors.error } else { colors.hover }, true);
            }
        }
        for line in self.fascia_lines_picked() {
            strip(&line, pal().accent, false);
        }
    }

    /// A Modify click picked `picked`: the sweep under the cursor is selected with its wall, else none is.
    pub(super) fn sweep_pick_up(&mut self, base: &Model, picked: &[Id]) {
        // Tab went on past the sweep to its wall: the wall is what's picked.
        if self.orbit.sweep_edit.passed.is_some() {
            self.sweep_sel = None;
            return;
        }
        self.sweep_sel = match (picked, self.orbit.sweep_edit.under) {
            ([id], Some((under, q))) if *id == under && self.selection == [*id] => {
                sweep_ends::which(base, *id, q, ON_SWEEP).map(|i| (*id, i))
            }
            _ => None,
        };
    }

    /// A click of Modify Returns: the end under the cutter returned, or cut straight, as Return Options say.
    pub(super) fn sweep_return_click(&mut self) {
        let Tool::SweepReturns { wall, sweep } = self.tool else { return };
        let Some(end) = self.orbit.sweep_edit.end.clone() else {
            self.status = Status { text: t("Click near an end of the selected sweep.").into(), error: true, folders: Vec::new() };
            return;
        };
        if !end.free {
            let text = t("This end mitres with the same sweep on the next wall; only a free end returns or cuts straight.");
            self.status = Status { text: text.into(), error: true, folders: Vec::new() };
            return;
        }
        let ReturnOptions { returned, angle } = self.sweep_return;
        let mut p = json!({"wall": wall, "sweep": sweep, end_key(end.kind): returned});
        // A return at the angle shown, 90 too: an end returned at another before turns square again.
        if returned {
            p["angle"] = json!(angle);
        }
        self.run("wall_sweep_returns", p);
    }

    /// A click of Add/Remove Walls: the sweep in hand run along the wall clicked at its height, or taken off a wall that has it.
    pub(super) fn sweep_walls_click(&mut self) {
        let Tool::SweepWalls { wall, sweep } = self.tool else { return };
        let m = &self.session.model;
        let Some(s) = m.wall(wall).and_then(|w| w.sweeps.get(sweep)).cloned() else {
            self.set_tool(Tool::Modify);
            return;
        };
        let Some((other, _)) = self.orbit.sweep_edit.under.filter(|(id, _)| m.wall(*id).is_some()) else {
            self.status = Status {
                text: t("Click a wall to add the sweep to it, or one that has it to take it off.").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        };
        if self.orbit.sweep_edit.away {
            let text =
                t("The sweep runs on the other side of this wall: click the wall in a view of that side, in a plan or in a 3D view.");
            self.status = Status { text: text.into(), error: true, folders: Vec::new() };
            return;
        }
        let Some((height, has)) = on_wall(m, (wall, &s), other) else { return };
        match has {
            Some(i) => {
                self.run("wall_sweep_remove", json!({"wall": other, "sweep": i}));
                // Taken off the wall it was picked on, there's no sweep left in hand.
                if other == wall {
                    self.sweep_sel = None;
                    self.set_tool(Tool::Modify);
                }
            }
            None => {
                let mut p = json!({
                    "walls": [other], "profile": s.profile, "type": s.type_name,
                    "face": if s.face == SweepFace::Exterior { "exterior" } else { "interior" },
                    "height": height, "offset": s.offset, "flip": s.flip,
                });
                if !s.material.is_empty() {
                    p["material"] = json!(s.material);
                }
                self.run("wall_sweep", p);
            }
        }
    }

    /// Wall: Sweep's click, the sweep's height held for the walls after it until Restart Wall Sweep.
    pub(crate) fn place_sweep_held(&mut self) {
        // A vertical sweep stands up the wall: there is no height to hold.
        let z =
            self.orbit.sweep.as_ref().filter(|aim| aim.params["vertical"] != true).and_then(|aim| aim_z(&self.session.model, &aim.params));
        let before = self.session.history().len();
        self.place_sweep_3d();
        if self.session.history().len() > before {
            self.sweep_lock = z.or(self.sweep_lock);
        }
    }

    /// Wall: Sweep's aim moved to the held height, while one is held.
    pub(crate) fn hold_sweep_height(&mut self, base: &Model) {
        let Some(z) = self.sweep_lock else { return };
        let Some(aim) = self.orbit.sweep.as_mut() else { return };
        let Some(id) = aim.params["walls"][0].as_u64().map(|v| v as Id) else { return };
        let Some(w) = base.wall(id) else { return };
        let height = (z - base.base_z(w)).round();
        if aim.params["vertical"] == true || aim.params["height"].as_f64() == Some(height) {
            return;
        }
        aim.params["height"] = json!(height);
        let face = if aim.params["face"] == "interior" { SweepFace::Interior } else { SweepFace::Exterior };
        let sweep = WallSweep {
            id: 0,
            guid: Default::default(),
            profile: aim.params["profile"].as_str().unwrap_or_default().to_string(),
            type_name: aim.params["type"].as_str().unwrap_or_default().to_string(),
            face,
            height,
            offset: 0.0,
            flip: false,
            material: String::new(),
            returns: Default::default(),
            vertical: false,
            along: 0.0,
            start_offset: 0.0,
            end_offset: 0.0,
            comments: String::new(),
            mark: String::new(),
        };
        aim.tris = sweeps::preview(base, id, &sweep);
        aim.there = sweeps::lies_on(base, id, &sweep).is_some();
    }

    /// The selected sweep marked, the end Modify Returns would change lit, and the cutter for the pointer at `hover`.
    /// With the end grips that show to `sight`, which a drag moves; none in a plan, where they aren't.
    pub(crate) fn paint_sweep_edit(
        &mut self,
        ui: &Ui,
        p: &egui::Painter,
        screen: &dyn Fn(P3) -> Pos2,
        hover: Option<Pos2>,
        sight: Option<&Sight>,
    ) {
        self.orbit.sweep_edit.cutter = false;
        // The sweep under the pointer, lit in the hover's colour over its wall, which isn't lit.
        if let Some((wall, i)) = self.orbit.sweep_edit.hot.filter(|h| Some(*h) != self.sweep_in_hand()) {
            let m = &self.session.model;
            if let Some(s) = m.wall(wall).and_then(|w| w.sweeps.get(i)) {
                let c = crate::style::canvas_pal().hover;
                let tint = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 150);
                paint_tris(p, &sweeps::preview(m, wall, s), screen, tint);
            }
        }
        let Some((wall, i)) = self.sweep_in_hand() else { return };
        let m = &self.session.model;
        let Some(s) = m.wall(wall).and_then(|w| w.sweeps.get(i)) else { return };
        let accent = pal().accent;
        let tint = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 150);
        // While an end grip is dragged, the sweep as the drag would leave it.
        let mut shown = s.clone();
        if let (Some(g), Some(to)) = (&self.orbit.sweep_edit.grip, self.orbit.sweep_edit.held)
            && let Some(both) = g.offsets(to)
        {
            for (k, v) in both {
                match k {
                    "start_offset" => shown.start_offset = v,
                    _ => shown.end_offset = v,
                }
            }
        }
        paint_tris(p, &sweeps::preview(m, wall, &shown), screen, tint);
        // Where a click of Add/Remove Walls would run it, or in the error colour what it would take off; a plan has its own.
        if let Some((other, there, off)) = self.sweep_walls_aim().filter(|_| sight.is_some() && !self.passive) {
            let colors = crate::style::canvas_pal();
            let ink = if off { colors.error } else { colors.hover };
            let tint = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 190);
            paint_tris(p, &sweeps::preview(m, other, &there), screen, tint);
        }
        // The end grips, and while one is dragged the end where it would stand, with its offset from the wall's end.
        let o = &self.orbit.sweep_edit;
        for g in sight.map_or_else(Vec::new, |sight| self.sweep_grips(m, sight)) {
            let held = o.grip.as_ref().filter(|h| h.key == g.key).zip(o.held);
            let at = screen(held.map_or(g.at, |(h, to)| h.at_offset(to)));
            if !at.is_finite() {
                continue;
            }
            let hot = o.hot_grip.as_ref().is_some_and(|h| h.key == g.key) || held.is_some();
            let r = egui::Rect::from_center_size(at, vec2(9.0, 9.0));
            p.rect(r, 1.0, if hot { accent } else { Color32::WHITE }, Stroke::new(1.5, accent), egui::StrokeKind::Middle);
            if let Some((_, to)) = held {
                let from = screen(g.at);
                if from.is_finite() {
                    p.line_segment([from, at], Stroke::new(1.0, accent));
                }
                crate::canvas::tag(p, at + vec2(12.0, -10.0), egui::Align2::LEFT_BOTTOM, m.with_unit(to));
            }
        }
        if o.hot_grip.is_some() || o.grip.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if !matches!(self.tool, Tool::SweepReturns { .. }) {
            return;
        }
        if let Some(end) = &self.orbit.sweep_edit.end {
            let ring: Vec<Pos2> = end.outline.iter().map(|q| screen(*q)).filter(|q| q.is_finite()).collect();
            let lit = if end.free { Color32::from_rgb(40, 110, 230) } else { pal().muted };
            let fill = Color32::from_rgba_unmultiplied(lit.r(), lit.g(), lit.b(), 90);
            let seen = egui::Rect::from_points(&ring);
            // From above or from the front the outline is a line, and a small profile's a dot: ringed, to be seen.
            if ring.len() >= 3 && seen.width().min(seen.height()) < 6.0 {
                p.circle(seen.center(), 7.0, fill, Stroke::new(2.0, lit));
            }
            if ring.len() >= 3 {
                p.add(egui::Shape::convex_polygon(ring.clone(), fill, Stroke::new(2.0, lit)));
            }
        }
        if let Some(at) = hover.filter(|at| p.clip_rect().contains(*at)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            cutter(p, at);
            self.orbit.sweep_edit.cutter = true;
        }
    }
}

/// Whether sweeps `a` and `b` are the same sweep (profile, type, face, offset, flip), as Add/Remove Walls finds it on a wall.
fn same_sweep(a: &WallSweep, b: &WallSweep) -> bool {
    a.profile == b.profile && a.type_name == b.type_name && a.face == b.face && a.flip == b.flip && (a.offset - b.offset).abs() <= TOL
}

/// Sweep `s` of wall `wall` on wall `other`: its height there, level with where it is, and which of that wall's sweeps it is
/// already.
fn on_wall(m: &Model, (wall, s): (Id, &WallSweep), other: Id) -> Option<(f64, Option<usize>)> {
    let ow = m.wall(other)?;
    let height = m.base_z(m.wall(wall)?) + s.height - m.base_z(ow);
    Some((height, ow.sweeps.iter().position(|o| same_sweep(o, s) && (o.height - height).abs() <= TOL)))
}

/// Whether a section or an elevation, by its `sight`, looks at the other side of wall `wall` at `q` than its face `face`.
fn faces_away(m: &Model, wall: Id, face: SweepFace, q: P3, sight: &Sight) -> bool {
    let Some(w) = m.wall(wall).filter(|_| sight.is_cut()) else { return false };
    let axis = bimcraft_core::walls::Axis::of(w);
    let left = axis.tangent(axis.project(P2(q[0], q[1])).0).perp();
    // The exterior is on the wall's left.
    sight.faces(if face == SweepFace::Exterior { left * -1.0 } else { left })
}

/// The model height a Wall: Sweep aim's params put the sweep at.
fn aim_z(m: &Model, params: &Value) -> Option<f64> {
    let id = params["walls"][0].as_u64()? as Id;
    let w = m.wall(id)?;
    Some(m.base_z(w) + params["height"].as_f64()?)
}

/// Sweep `sweep` of wall `wall`'s end nearest `q`, within reach.
fn nearest_end(m: &Model, wall: Id, sweep: usize, q: P3) -> Option<SweepEnd> {
    let d = |e: &SweepEnd| (0..3).map(|k| (e.at[k] - q[k]).powi(2)).sum::<f64>().sqrt();
    sweep_ends::ends(m, wall).into_iter().filter(|e| e.sweep == sweep && d(e) <= END_REACH).min_by(|a, b| d(a).total_cmp(&d(b)))
}

/// The cutter Modify Returns' pointer is: a utility knife leaning up and to the right from its blade's point at `at`, the
/// point where the click lands. Drawn here, from plain shapes.
pub(crate) fn cutter(p: &egui::Painter, at: Pos2) {
    let ink = Color32::from_rgb(30, 30, 30);
    let along = vec2(0.707, -0.707);
    let side = vec2(0.707, 0.707);
    // The blade: a wedge from the point back to the handle, its sharp edge below, with a notch line where it snaps off.
    let heel = at + along * 12.0;
    let blade = vec![at, heel - side * 4.5, heel + side * 3.0];
    p.add(egui::Shape::convex_polygon(blade, Color32::from_rgb(214, 218, 224), Stroke::new(1.2, ink)));
    p.line_segment([at + along * 6.0 - side * 2.2, at + along * 7.5 + side * 1.4], Stroke::new(1.0, Color32::from_rgb(120, 125, 130)));
    // The handle: a long box behind the blade, with a thumb slide on it.
    let handle = vec![heel - side * 5.0, heel + along * 18.0 - side * 5.0, heel + along * 18.0 + side * 5.0, heel + side * 5.0];
    p.add(egui::Shape::convex_polygon(handle, Color32::from_rgb(235, 180, 40), Stroke::new(1.2, ink)));
    p.line_segment([heel + along * 4.0 - side * 2.0, heel + along * 10.0 - side * 2.0], Stroke::new(2.0, ink));
    // A ring round the point, so it reads on dark pictures too.
    p.circle_stroke(at, 2.0, Stroke::new(1.2, Color32::WHITE));
}

impl BimApp {
    /// Modify | Wall Sweeps' panels while a sweep is in hand (Wall Sweep; Return Options under Modify Returns), and Place
    /// Wall Sweep's Placement panel while Wall: Sweep is on.
    pub(crate) fn sweep_panels(&mut self, ui: &mut Ui) {
        if self.tool == Tool::WallSweep {
            crate::ribbon::panel(ui, msg!("Placement"), |ui| {
                let tip = msg!("Horizontal: the sweep runs along the wall at the cursor's height");
                if crate::big_button(ui, Icon::SweepHorizontal, msg!("Horizontal"), !self.sweep_vertical, tip).clicked() {
                    self.sweep_vertical = false;
                }
                let tip = msg!("Vertical: the sweep runs up the wall from its base to its top where the cursor is");
                if crate::big_button(ui, Icon::SweepVertical, msg!("Vertical"), self.sweep_vertical, tip).clicked() {
                    self.sweep_vertical = true;
                    self.sweep_lock = None;
                }
                let tip = msg!(
                    "Restart Wall Sweep: the next click starts a new sweep at the cursor's height, rather than going on at the last one's"
                );
                if crate::big_button(ui, Icon::SweepRestart, msg!("Restart Wall Sweep"), false, tip).clicked() {
                    self.sweep_lock = None;
                }
            });
            return;
        }
        let Some((wall, sweep)) = self.sweep_in_hand() else { return };
        crate::ribbon::panel(ui, msg!("Wall Sweep"), |ui| {
            let tip =
                msg!("Add/Remove Walls: click a wall to run this sweep along it at the same height, or one that has it to take it off");
            let on = matches!(self.tool, Tool::SweepWalls { .. });
            if crate::big_button(ui, Icon::SweepAddRemove, msg!("Add/Remove Walls"), on, tip).clicked() {
                self.set_tool(Tool::SweepWalls { wall, sweep });
                self.sweep_sel = Some((wall, sweep));
            }
            let tip = msg!("Modify Returns: click an end of the sweep to turn it back into the wall, or to cut it straight");
            let on = matches!(self.tool, Tool::SweepReturns { .. });
            if crate::big_button(ui, Icon::SweepReturns, msg!("Modify Returns"), on, tip).clicked() {
                self.set_tool(Tool::SweepReturns { wall, sweep });
                self.sweep_sel = Some((wall, sweep));
            }
        });
    }

    /// Modify Returns' Return Options in the Options Bar, as Revit's: Straight Cut or Return, and the Angle a return turns by.
    /// In the bar rather than the ribbon, so a short window's tool palette never hides the Angle.
    pub(crate) fn sweep_return_options(&mut self, ui: &mut Ui) {
        if ui.radio(!self.sweep_return.returned, t("Straight Cut")).clicked() {
            self.sweep_return.returned = false;
        }
        if ui.radio(self.sweep_return.returned, t("Return")).clicked() {
            self.sweep_return.returned = true;
        }
        let l = ui.label(t("Angle:"));
        let r = ui.add_enabled(self.sweep_return.returned, egui::TextEdit::singleline(&mut self.sweep_angle_text).desired_width(64.0));
        let r = r.labelled_by(l.id);
        // Taken as it is typed, where it is an angle a return can have; set out again when the field is left.
        let typed = self.sweep_angle_text.trim().trim_end_matches('°').trim();
        let angle = typed.parse::<f64>().ok().filter(|a| a.is_finite() && *a > 0.0 && *a < 180.0);
        if r.changed()
            && let Some(a) = angle
        {
            self.sweep_return.angle = a;
        }
        if r.lost_focus() {
            if angle.is_none() {
                self.status =
                    Status { text: t("A return's angle is more than 0° and less than 180°.").into(), error: true, folders: Vec::new() };
            }
            self.sweep_angle_text = format!("{:.2}°", self.sweep_return.angle);
        }
    }
}

/// How many times [`paint_tris`] halves a triangle that runs out of the picture, and the most pieces it draws in all.
const HALVINGS: u8 = 14;
const MAX_PIECES: usize = 4 * sweeps::MAX_SWEEP_TRIANGLES;
/// The most pieces it looks at of one triangle.
const MAX_LOOKS: usize = 512;

/// A sweep's or a fascia's triangles laid over the picture in `tint`, as one mesh: only what is on screen or near it (a corner behind the
/// eye projects far off, or not at all), and no more than a wall's sweeps may make, so the overlay stays a small draw. A
/// triangle as long as its eave, seen close, runs far out of the picture: it is halved until the pieces in it are found.
pub(super) fn paint_tris(p: &egui::Painter, tris: &[[P3; 3]], screen: &dyn Fn(P3) -> Pos2, tint: Color32) {
    let near = p.clip_rect().expand(p.clip_rect().size().max_elem().max(1.0) * 4.0);
    let mut mesh = egui::Mesh::default();
    let mut left: Vec<([P3; 3], u8)> = Vec::new();
    for t in tris.iter().take(sweeps::MAX_SWEEP_TRIANGLES) {
        left.push((*t, 0));
        let mut looks = 0;
        while let Some((t, halved)) = left.pop().filter(|_| looks < MAX_LOOKS) {
            looks += 1;
            let q = t.map(screen);
            let finite = q.iter().all(|v| v.is_finite());
            if finite && q.iter().all(|v| near.contains(*v)) {
                if mesh.vertices.len() / 3 >= MAX_PIECES {
                    break;
                }
                let base = mesh.vertices.len() as u32;
                for v in q {
                    mesh.colored_vertex(v, tint);
                }
                mesh.add_triangle(base, base + 1, base + 2);
                continue;
            }
            // Wholly behind the eye, or to one side of the picture: nothing of it shows.
            let beside = q.iter().all(|v| !v.is_finite())
                || finite
                    && (q.iter().all(|v| v.x < near.left())
                        || q.iter().all(|v| v.x > near.right())
                        || q.iter().all(|v| v.y < near.top())
                        || q.iter().all(|v| v.y > near.bottom()));
            if halved < HALVINGS && !beside {
                left.extend(halves(t).map(|half| (half, halved + 1)));
            }
        }
        left.clear();
    }
    if !mesh.is_empty() {
        p.add(egui::Shape::mesh(mesh));
    }
}

/// Triangle `t` cut in two across the middle of its longest side.
fn halves(t: [P3; 3]) -> [[P3; 3]; 2] {
    let side = |a: P3, b: P3| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>();
    let [a, b, c] = t;
    let (ab, bc, ca) = (side(a, b), side(b, c), side(c, a));
    let (a, b, c) = if ab >= bc && ab >= ca {
        (a, b, c)
    } else if bc >= ca {
        (b, c, a)
    } else {
        (c, a, b)
    };
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0];
    [[a, mid, c], [mid, b, c]]
}

impl BimApp {
    /// The selected sweep's Properties, laid out as Revit's for a Wall Sweep: its type selector (Wall Sweep over its profile
    /// family's "Family : Type"), Wall Sweeps (1) and Edit Type (the profile family's type), then Constraints (Offset From Wall,
    /// its wall's Level, Offset From Level, or Distance Along Wall of a vertical one), Dimensions (Length, read only), Identity
    /// Data (Comments, Mark), Phasing (its wall's, read only: a sweep stands and comes down with its wall) and Other (Face,
    /// Flip, Material). Each change one `wall_sweep_set`. False while no sweep is in hand, so the palette shows what it would.
    pub(crate) fn sweep_properties(&mut self, ui: &mut egui::Ui) -> bool {
        // While Modify Returns or Add/Remove Walls works on it, too.
        let Some((wall, n)) = self.sweep_in_hand() else { return false };
        let model = Arc::clone(&self.session.model);
        let Some(w) = model.wall(wall) else { return false };
        let Some(sw) = w.sweeps.get(n) else { return false };
        let units = model.units;
        let show_units = self.show_units;
        let length_text = |mm: f64| crate::properties::length_text(&model, mm, show_units);
        let mut change: Option<Value> = None;
        let current = bimcraft_core::family::profile::Choice::new(sw.profile.as_str(), sw.type_name.as_str());
        if let Some(c) = crate::profile_pick::Profiles::of(&model).card(ui, Icon::SweepHorizontal, t("Wall Sweep"), &current) {
            change = Some(json!({"profile": c.family, "type": c.type_name}));
        }
        ui.horizontal(|ui| {
            ui.label(tf("Wall Sweeps ({})", &["1"]));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // The type a sweep has is its profile family's: Edit Type edits that family's type.
                if ui.button(t("Edit Type")).clicked() {
                    self.family_dialog = Some(crate::properties::FamilyDialog::new(
                        &model,
                        sw.profile.clone(),
                        sw.type_name.clone(),
                        Vec::new(),
                        show_units,
                    ));
                }
            });
        });
        ui.add_space(4.0);
        let read_only = |ui: &mut egui::Ui, name: &str, value: String| {
            let label = ui.label(name);
            ui.add_enabled(false, egui::TextEdit::singleline(&mut value.clone()).desired_width(f32::INFINITY)).labelled_by(label.id);
            ui.end_row();
        };
        let mut length_row = |app: &mut BimApp, ui: &mut egui::Ui, key: &'static str, name: &str, value: f64| {
            let label = ui.label(name);
            if let Some(typed) = app.field(ui, wall, &format!("sweep-{n}-{key}"), length_text(value), label.id, "") {
                match units.parse(&typed) {
                    Some(v) => change = Some(json!({key: v})),
                    None => app.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() },
                }
            }
            ui.end_row();
        };
        crate::properties::group_header(ui, t("Constraints"), true);
        let level = model.level(w.level).map(|l| l.name.clone()).unwrap_or_default();
        crate::properties::grid(ui, ("sweep-constraints", wall, n), |ui| {
            length_row(self, ui, "offset", t("Offset From Wall"), sw.offset);
            read_only(ui, t("Level"), level);
            if sw.vertical {
                length_row(self, ui, "along", t("Distance Along Wall"), sw.along);
            } else {
                length_row(self, ui, "height", t("Offset From Level"), sw.height);
            }
        });
        crate::properties::group_header(ui, t("Dimensions"), true);
        // How long it runs: along its face less what its ends stop short; a vertical one, its wall's height.
        let length = if sw.vertical {
            model.top_z(w) - model.base_z(w)
        } else {
            sweeps::run_length(&model, wall, n).map_or(0.0, |l| (l - sw.start_offset - sw.end_offset).max(0.0))
        };
        crate::properties::grid(ui, ("sweep-dimensions", wall, n), |ui| read_only(ui, t("Length"), length_text(length)));
        crate::properties::group_header(ui, t("Identity Data"), true);
        crate::properties::grid(ui, ("sweep-identity", wall, n), |ui| {
            for (key, name, value) in [("comments", t("Comments"), &sw.comments), ("mark", t("Mark"), &sw.mark)] {
                let label = ui.label(name);
                if let Some(typed) = self.field(ui, wall, &format!("sweep-{n}-{key}"), value.clone(), label.id, "") {
                    change = Some(json!({key: typed}));
                }
                ui.end_row();
            }
        });
        crate::properties::group_header(ui, t("Phasing"), true);
        let wall_element = model.elements.get(wall);
        let phase = |key: &str, none: &str| {
            wall_element.and_then(|e| bimcraft_core::phasing::value(&model, e, key)).map_or_else(|| none.to_string(), String::from)
        };
        let first = model.phases.first().cloned().unwrap_or_default();
        let (created, demolished) = (phase(bimcraft_core::phasing::CREATED, &first), phase(bimcraft_core::phasing::DEMOLISHED, t("None")));
        crate::properties::grid(ui, ("sweep-phasing", wall, n), |ui| {
            read_only(ui, t("Phase Created"), created);
            read_only(ui, t("Phase Demolished"), demolished);
        });
        crate::properties::group_header(ui, t("Other"), true);
        crate::properties::grid(ui, ("sweep-other", wall, n), |ui| {
            let label = ui.label(t("Face"));
            let faces = [t("Exterior").to_string(), t("Interior").to_string()];
            let now = match sw.face {
                SweepFace::Exterior => &faces[0],
                SweepFace::Interior => &faces[1],
            };
            if let Some(picked) = crate::properties::combo(ui, (wall, "sweep-face"), label.id, now, &faces) {
                change = Some(json!({"face": if picked == faces[0] { "exterior" } else { "interior" }}));
            }
            ui.end_row();
            let label = ui.label(t("Flip"));
            let mut flip = sw.flip;
            if ui.checkbox(&mut flip, "").labelled_by(label.id).changed() {
                change = Some(json!({"flip": flip}));
            }
            ui.end_row();
            let label = ui.label(t("Material"));
            let by_wall = t("By Wall").to_string();
            let mut materials = vec![by_wall.clone()];
            materials.extend(model.materials.keys().cloned());
            let now = if sw.material.is_empty() { by_wall.clone() } else { sw.material.clone() };
            if let Some(picked) = crate::properties::combo(ui, (wall, "sweep-material"), label.id, &now, &materials) {
                change = Some(json!({"material": if picked == by_wall { String::new() } else { picked }}));
            }
            ui.end_row();
        });
        if let Some(Value::Object(mut p)) = change {
            p.insert("wall".into(), json!(wall));
            p.insert("sweep".into(), json!(n));
            self.run("wall_sweep_set", Value::Object(p));
            // The same sweep stays in hand: its index doesn't move.
            if self.tool == Tool::Modify {
                self.sweep_sel = Some((wall, n));
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_triangle_running_far_out_of_the_picture_is_painted_where_it_crosses_it() {
        // An eave seen close: 100 px high and a million long, with the picture somewhere along it.
        let tris = [[[-300_000.0, 0.0, 0.0], [700_000.0, 0.0, 0.0], [700_000.0, 100.0, 0.0]]];
        let ctx = egui::Context::default();
        let picture = egui::Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(picture), ..Default::default() }, |ui| {
            let p = ui.ctx().layer_painter(egui::LayerId::background());
            paint_tris(&p, &tris, &|q| Pos2::new(q[0] as f32, q[1] as f32 + 300.0), Color32::RED);
        });
        out.textures_delta.clear();
        let drawn = out.shapes.iter().fold(egui::Rect::NOTHING, |r, s| r.union(s.shape.visual_bounding_rect()));
        assert!(drawn.left() <= 0.0 && drawn.right() >= 800.0, "across the picture: {drawn:?}");
        assert!(drawn.width() < 20_000.0 && drawn.top() >= 299.0 && drawn.bottom() <= 401.0, "and not far past it: {drawn:?}");
    }
}
