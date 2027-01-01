//! A roof's edges, sloping or not: the No Slope and Defines Slope tools on a roof's footprint and in its sketch, the sketch's
//! slope marks, and the temporary dimensions of the one edge picked in it. An edge without a slope is one of the roof's `gables`,
//! which a sketch line says with `defines_slope`: what it looks like (a gable's end, a shed's level high edge) is what the
//! slopes that meet it make of it.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model, TOL};
use bimcraft_core::render::View;
use bimcraft_core::sketch as solver;
use bimcraft_i18n::msg;
use egui::{FontId, Painter, Pos2, Rect, Shape, Stroke, Ui, vec2};
use serde_json::json;

use super::{Of, Sketch, friendly};
use crate::canvas::dimension_line;
use crate::contour::ContourTarget;
use crate::icons::Icon;
use crate::lang::tf;
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Status, Tool, big_button, panel};

/// The shortest an edge or a distance is on screen for its number to stand by it, px.
const ROOM: f32 = 24.0;

impl Sketch {
    /// The way into the footprint from line `i`'s middle, square to the line: whichever side of it a ray crosses the other
    /// lines an odd number of times. None while its loop isn't closed enough to say.
    fn into(&self, i: usize) -> Option<(P2, P2)> {
        let line = self.lines.get(i)?;
        let mid = line.curve.middle();
        let points = line.curve.points();
        let far = |w: &[P2]| bimcraft_core::geom::dist_to_segment(mid, w[0], w[1]);
        let piece = points.windows(2).min_by(|a, b| far(a).total_cmp(&far(b)))?;
        let along = (piece[1] - piece[0]).unit();
        let left = along.perp();
        let odd = |way: P2| {
            let crossed = self
                .lines
                .iter()
                .flat_map(|l| l.curve.points().windows(2).map(|w| (w[0] - mid, w[1] - mid)).collect::<Vec<_>>())
                .filter(|(a, b)| {
                    let (va, vb) = (a.dot(along), b.dot(along));
                    (va > 0.0) != (vb > 0.0) && a.dot(way) + (b.dot(way) - a.dot(way)) * va / (va - vb) > TOL
                })
                .count();
            crossed % 2 == 1
        };
        match (odd(left), odd(left * -1.0)) {
            (true, false) => Some((mid, left)),
            (false, true) => Some((mid, left * -1.0)),
            _ => None,
        }
    }

    /// A small triangle at the middle of each line that raises a slope, its base along the line and its apex into the roof, as
    /// Revit marks one. The sketch's alone, a size on screen: no plan, sheet or file has it.
    pub(crate) fn paint_slopes(&self, p: &Painter, at: impl Fn(P2) -> Pos2) {
        // Each line is weighed against every other, every frame: past this many the marks would only hide the lines.
        if self.lines.len() > 500 {
            return;
        }
        for (i, line) in self.lines.iter().enumerate() {
            if line.defines_slope == Some(false) {
                continue;
            }
            let Some((mid, into)) = self.into(i) else { continue };
            // A millimetre's step says the ways on screen; the view may be turned or tilted.
            let (foot, tip) = (at(mid), at(mid + into * 100.0));
            let (side, up) = ((at(mid + into.perp() * 100.0) - foot).normalized(), (tip - foot).normalized());
            if !(foot.is_finite() && side.is_finite() && up.is_finite()) {
                continue;
            }
            let ring = vec![foot - side * 6.0, foot + side * 6.0, foot + up * 13.0];
            p.add(Shape::closed_line(ring, Stroke::new(1.5, canvas_pal().accent)));
        }
    }

    /// The nearest parallel line on each side of straight line `i`: the way to it, square to the line, and how far.
    fn parallels(&self, i: usize) -> [Option<(P2, f64)>; 2] {
        let mut best = [None, None];
        let Some(line) = self.lines.get(i) else { return best };
        let (a, b) = (line.curve.start(), line.curve.end());
        let along = (b - a).unit();
        for (_, other) in self.lines.iter().enumerate().filter(|(j, o)| *j != i && o.curve.kind() == "line") {
            let (c, d) = (other.curve.start(), other.curve.end());
            let off = (c - a).dot(along.perp());
            if (d - c).unit().cross(along).abs() > 1e-6 || off.abs() <= TOL {
                continue;
            }
            let nearest = &mut best[usize::from(off < 0.0)];
            if nearest.is_none_or(|(_, was)| off.abs() < was) {
                *nearest = Some((along.perp() * off.signum(), off.abs()));
            }
        }
        best
    }
}

impl BimApp {
    /// Whether the sketch marks the lines that raise a slope: a roof's footprint, unless its roof is flat or the Options Bar's
    /// Gable still chooses which of its edges do.
    pub(crate) fn sketch_slopes(&self) -> bool {
        let Some(sk) = &self.sketch else { return false };
        match sk.of {
            Of::Contour(draft) if matches!(draft.target, ContourTarget::Roof { .. }) => {
                crate::properties::roof_pitch(&self.roof_slope) != Some(0.0)
                    && !(self.roof_gable && sk.lines.iter().all(|l| l.defines_slope.is_none()))
            }
            Of::Edit(id) => {
                matches!(self.session.model.elements.get(id), Some(Element::Roof(r)) if r.extrusion.is_none() && r.slope != 0.0)
            }
            _ => false,
        }
    }

    /// No Slope and Defines Slope: each a tool whose clicks set the edge under them; with lines of the sketch picked, they set
    /// those at once.
    pub(crate) fn roof_edge_buttons(&mut self, ui: &mut Ui) {
        let picked: Vec<usize> = self.sketch.as_ref().map(|sk| sk.picked.iter().copied().collect()).unwrap_or_default();
        for (slopes, icon, name, tip) in [
            (
                false,
                Icon::GableEdge,
                msg!("No Slope"),
                msg!("No Slope: click an edge of a roof's footprint to raise no slope from it, a gable's end or a shed's high edge"),
            ),
            (
                true,
                Icon::DefineSlope,
                msg!("Defines Slope"),
                msg!("Defines Slope: click an edge of a roof's footprint to have it raise a slope again"),
            ),
        ] {
            if big_button(ui, icon, name, self.tool == Tool::RoofEdge { slopes }, tip).clicked() {
                if picked.is_empty() {
                    self.set_tool(Tool::RoofEdge { slopes });
                }
                for i in &picked {
                    self.slope_sketch_line(Some(*i), slopes);
                }
            }
        }
    }

    /// A roof sketch's Roof Edges panel.
    pub(crate) fn sketch_roof_edges_panel(&mut self, ui: &mut Ui) {
        if self.sketching_roof() {
            panel(ui, msg!("Roof Edges"), |ui| self.roof_edge_buttons(ui));
        }
    }

    /// Edge `i` of roof `id` raises a slope, or none, one step of undo; its own pitch is kept either way.
    pub(crate) fn slope_roof_edge(&mut self, m: &Model, id: Id, i: usize, slopes: bool) {
        let Some(Element::Roof(r)) = m.elements.get(id) else { return };
        match m.roof_uprights(r) {
            Ok(up) if up.get(i) == Some(&slopes) => {
                let gables: Vec<usize> =
                    up.iter().enumerate().filter(|(k, u)| if *k == i { !slopes } else { **u }).map(|(k, _)| k).collect();
                self.run("modify", json!({"id": id, "gables": gables, "gable": false}));
            }
            Ok(_) => {}
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// Line `i` of a roof's sketch raises a slope, or none, until Finish says so to the roof.
    pub(crate) fn slope_sketch_line(&mut self, i: Option<usize>, slopes: bool) {
        if !self.sketching_roof() {
            return;
        }
        if let Some(line) = i.and_then(|i| self.sketch.as_mut()?.lines.get_mut(i)) {
            line.defines_slope = Some(slopes);
            self.status = Status::default();
        }
    }

    /// The one straight line picked in a roof's sketch: its length and how far the nearest parallel line on each side is, as
    /// temporary dimensions. A number typed moves its far end along it, or the whole of it square to itself, and what is joined
    /// to it follows; each is one step of the sketch's undo.
    pub(crate) fn sketch_edge_dimension(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect) {
        if self.tool != Tool::Modify || !self.sketching_roof() {
            return;
        }
        let Some(sk) = self.sketch.as_ref().filter(|sk| sk.drag.is_none() && sk.picked.len() == 1) else { return };
        let Some(&i) = sk.picked.first() else { return };
        let Some(line) = sk.lines.get(i).filter(|l| l.curve.kind() == "line") else { return };
        let (from, to, mid) = (line.curve.start(), line.curve.end(), line.curve.middle());
        let parallels = sk.parallels(i);
        let screen = |q: P2| {
            let (x, y) = v.px(q);
            Pos2::new(rect.min.x + x, rect.min.y + y)
        };
        let (a, b) = (screen(from), screen(to));
        if a.distance(b) < ROOM {
            return;
        }
        let along = (b - a).normalized();
        let square = vec2(along.y, -along.x);
        // Clear of its grips and of the numbers either side: along the line to its middle, square to it a little past there.
        let mut spans = vec![(a, b, square, from.dist(to), None)];
        for (way, far) in parallels.into_iter().flatten() {
            let foot = mid + (to - from) * 0.15;
            let (c, d) = (screen(foot), screen(foot + way * far));
            if c.distance(d) >= ROOM {
                spans.push((c, d, along, far, Some(way)));
            }
        }
        let p = ui.painter_at(rect);
        for (k, (c, d, n, long, way)) in spans.into_iter().enumerate() {
            let text = m.length(long);
            let number = dimension_line(&p, c, d, n, 24.0);
            let size = p.layout_no_wrap(text.clone(), FontId::proportional(12.0), pal().accent).size() + vec2(10.0, 4.0);
            let Some(Some(typed)) = self.dimension_number(ui, Rect::from_center_size(number, size), (i as Id, k), &text) else { continue };
            let Some(asked) = m.units.parse(&typed).filter(|l| l.is_finite() && *l > 0.0) else {
                self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() };
                continue;
            };
            let moves = match way {
                None => vec![(to, from + (to - from).unit() * asked)],
                Some(way) => [from, to].map(|q| (q, q + way * (long - asked))).to_vec(),
            };
            self.move_sketch_edge(i, &moves);
        }
    }

    /// Line `i`'s ends moved as `moves` says, those joined there with them, unless the sketch comes out worse than it was: the
    /// lines then go back, and the status says what was wrong, as Finish would.
    fn move_sketch_edge(&mut self, i: usize, moves: &[(P2, P2)]) {
        let units = self.session.model.units;
        let Some(sk) = &mut self.sketch else { return };
        let before = sk.lines.clone();
        let wrong = |lines: &[solver::SketchLine]| solver::solve(lines).err().unwrap_or_default();
        let had = wrong(&before).len();
        for (from, to) in moves {
            sk.move_end(*from, *to);
        }
        let now = wrong(&sk.lines);
        if now.len() > had {
            self.status = Status { text: friendly(&now, &sk.lines, units), error: true, folders: Vec::new() };
            sk.lines = before;
        } else {
            self.status = Status::default();
        }
        sk.picked = [i].into();
    }
}
