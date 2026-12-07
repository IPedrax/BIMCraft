//! The project's sketch mode, the part that needs no window (egui's `sketch.rs` and `contour.rs`): Boundary Line of a new floor,
//! ceiling, roof or shaft, and Edit Boundary on one there. The lines, the Draw panel's tool and the sketch's own history are the
//! family sketch's (`family::sketch`); this holds what they are for, what Pick Walls and Walls' Outline lay, and what Finish asks of
//! the core. The handlers are `app/boundary.rs`'s.

use std::collections::BTreeMap;

use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::{PlaneRef, REF_LEVEL};
use bimcraft_core::geom::{self, P2};
use bimcraft_core::ids::{Guid, Id};
use bimcraft_core::model::{Element, Model, TOL};
use bimcraft_core::sketch::{self as solver, Problem, SketchLine};
use bimcraft_core::units::Units;
use bimcraft_core::walls::{self, Axis, Face};
use bimcraft_i18n::msg;
use rune::TextEdit;
use serde_json::json;

use crate::family::sketch::{FormSketch, friendly};
use crate::options::Settings;
use crate::tooling::Command;
use crate::views::ViewKind;

/// What Finish Edit Mode makes of the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// A new element of this tool, which stays in hand with its Options Bar: `floor`, `floor_structural`, `ceiling`, `roof`, `shaft`.
    New(&'static str),
    /// Edit Boundary: the element's outline and holes, redrawn.
    Edit(Id),
}

pub struct Boundary {
    pub of: Of,
    /// The plan it began in, which it stays in.
    pub view: ViewKind,
    /// The lines, the tool, the Options Bar's boxes and the history. A project's sketch is no form: those fields lie unused.
    pub draft: FormSketch,
    /// Pick Walls takes the core's face rather than the finish.
    pub core: bool,
    /// The lines Pick Walls laid, by GUID, with their walls' thickness: they join each other at the corners.
    from_walls: BTreeMap<Guid, f64>,
}

impl Boundary {
    pub fn new(of: Of, view: ViewKind, lines: Vec<SketchLine>, core: bool, units: Units) -> Boundary {
        let mut draft = FormSketch::new(None, FormKind::Extrusion, false, PlaneRef::Plane(REF_LEVEL), lines, Guid::default(), true);
        draft.units = units;
        draft.fields.radius = TextEdit::new(units.length(100.0));
        draft.track();
        Boundary { of, view, draft, core, from_walls: BTreeMap::new() }
    }

    /// What the bar calls it, in English.
    pub fn title(&self) -> &'static str {
        match self.of {
            Of::New("ceiling") => msg!("Create Ceiling Boundary"),
            Of::New("roof") => msg!("Create Roof Footprint"),
            Of::New("shaft") => msg!("Create Shaft Opening Sketch"),
            Of::New(_) => msg!("Create Floor Boundary"),
            Of::Edit(_) => msg!("Edit Boundary"),
        }
    }

    /// Pick Walls: a line on the face of wall `id` on the side of `at`, its core's or its finish's (a wall with no core gives its
    /// finish), out by the Offset, joined at the corners to the other walls' lines. False when the wall gives no line.
    pub fn pick_wall(&mut self, m: &Model, id: Id, at: P2) -> bool {
        let Some(w) = m.wall(id) else { return false };
        let offset = self.draft.options().offset;
        let side = if Axis::of(w).project(at).1 > walls::centre(m, w) { Face::ExteriorFinish } else { Face::InteriorFinish };
        let Some(curve) = walls::face_line(m, id, side.with_core(self.core), offset) else { return false };
        let guid = Guid::new();
        if self.draft.lines.add(SketchLine { guid, ..SketchLine::from(curve) }).is_some() {
            let (outer, inner) = walls::faces(m, w);
            self.from_walls.insert(guid, (outer - inner).abs());
            join(&mut self.draft.lines.lines, &self.from_walls, guid, offset);
        }
        true
    }

    /// Walls' Outline's lines put in the sketch, unless they are in it already: false for the copy.
    pub fn put(&mut self, lines: Vec<SketchLine>) -> bool {
        let there = |a: &SketchLine| self.draft.lines.lines.iter().any(|b| b.curve == a.curve);
        if lines.iter().all(there) {
            return false;
        }
        for l in lines {
            self.draft.lines.add(SketchLine { guid: Guid::new(), ..l });
        }
        true
    }
}

/// The last picked line run on, or cut back, to meet each other straight wall line it nearly meets, so offset faces close.
fn join(lines: &mut [SketchLine], from_walls: &BTreeMap<Guid, f64>, new: Guid, offset: f64) {
    let Some(i) = lines.iter().position(|l| l.guid == new) else { return };
    let thick = |g: &Guid| from_walls.get(g).copied().unwrap_or(0.0);
    for j in 0..lines.len() {
        let (Some(a), Some(b)) = (lines.get(i).cloned(), lines.get(j).cloned()) else { continue };
        if i == j || !from_walls.contains_key(&b.guid) || a.curve.kind() != "line" || b.curve.kind() != "line" {
            continue;
        }
        let reach = thick(&a.guid).max(thick(&b.guid)) + 2.0 * offset.abs() + TOL;
        let ends = |l: &SketchLine| [l.start(), l.end()];
        let near = ends(&a)
            .into_iter()
            .flat_map(|p| ends(&b).map(|q| (p, q)))
            .filter(|(p, q)| p.dist(*q) <= reach)
            .min_by(|x, y| x.0.dist(x.1).total_cmp(&y.0.dist(y.1)));
        let Some((p, q)) = near else { continue };
        let Some(x) = geom::line_intersection(a.start(), a.end(), b.start(), b.end()) else { continue };
        if x.dist(p) > reach || x.dist(q) > reach {
            continue;
        }
        if let Some(l) = lines.get_mut(i) {
            l.curve = l.curve.moved(p, x);
        }
        if let Some(l) = lines.get_mut(j) {
            l.curve = l.curve.moved(q, x);
        }
    }
}

/// Walls' Outline: the outline the walls of `level` enclose, and the courtyards in it, as lines to edit before Finish. A floor's is
/// inside the walls, to their core where they have one; a roof's is on their outer finish.
pub fn walls_outline(m: &Model, level: Id, roof: bool, offset: f64) -> Result<Vec<SketchLine>, String> {
    let face = if roof { Face::ExteriorFinish } else { Face::InteriorCore };
    let made = bimcraft_core::floor_outline_faces(m, level, face, offset)
        .or_else(|why| if face.is_core() { bimcraft_core::floor_outline_faces(m, level, face.with_core(false), offset) } else { Err(why) });
    made.map(|(outline, courtyards)| solver::lines_of(&outline, &courtyards))
}

/// Whether Edit Boundary redraws this element: a floor, a ceiling, a shaft or a footprint roof.
pub fn editable(m: &Model, id: Id) -> bool {
    match m.elements.get(id) {
        Some(Element::Floor(_) | Element::Ceiling(_) | Element::Shaft(_)) => true,
        Some(Element::Roof(r)) => r.extrusion.is_none(),
        _ => false,
    }
}

/// Finish Edit Mode on the plan of `level`: the commands to run (as one step), or what is wrong and the lines it is about.
pub fn finish(m: &Model, level: Id, of: Of, lines: &[SketchLine], settings: &Settings) -> Result<Vec<Command>, (String, Vec<usize>)> {
    let wrong = |problems: Vec<Problem>| -> (String, Vec<usize>) {
        (friendly(&problems, lines, m.units), problems.iter().flat_map(Problem::lines).collect())
    };
    let tool = match of {
        Of::Edit(id) => {
            solver::solve_one(lines).map_err(wrong)?;
            return Ok(vec![("edit_boundary", json!({"id": id, "sketch": lines}))]);
        }
        Of::New(tool) => tool,
    };
    let regions = solver::solve(lines).map_err(wrong)?.regions;
    let (command, holes) = match tool {
        "roof" => ("roof", "courtyards"),
        "ceiling" => ("ceiling", "openings"),
        "shaft" => ("shaft", "openings"),
        _ => ("floor", "openings"),
    };
    // A roof stands on the level above the walls of the plan it is drawn in.
    let mut params = match command {
        "roof" => json!({"level": m.level_above(level).unwrap_or_else(|| m.guid(level))}),
        _ => json!({"level": level}),
    };
    if tool == "floor_structural" {
        params["structural"] = json!(true);
    }
    settings.feed(tool, m, level, &mut params, 0.0).map_err(|why| (why, Vec::new()))?;
    let one = regions.len() == 1;
    Ok(regions
        .into_iter()
        .map(|r| {
            let mut p = params.clone();
            // One outline keeps its lines, curves and all; an island in a hole is another element, each given by its rings.
            if one {
                p["sketch"] = json!(lines);
            } else {
                p["boundary"] = json!(r.outer);
                p[holes] = json!(r.holes);
            }
            (command, p)
        })
        .collect())
}
