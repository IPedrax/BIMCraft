//! The one contour a new floor, roof or Framing System is drawn with: the same lines, the same closing check and the same
//! Finish and Cancel for all three. The component keeps only what is its own: a roof's slope, overhang and gable, and a
//! Framing System's outline or the element it redraws.

use std::sync::Arc;

use bimcraft_i18n::msg;

use bimcraft_core::geom::{P2, Region};
use bimcraft_core::model::Id;
use bimcraft_core::sketch::{self as solver, Problem, SketchLine};
use bimcraft_core::units::Units;
use bimcraft_core::walls::Plane;
use serde_json::json;

use crate::lang::tf;
use crate::properties::number;
use crate::sketch::{Of, friendly, sent};
use crate::{BimApp, Status, Tool};

/// What Finish makes of a contour drawn from nothing, or of a Framing System's contour redrawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ContourTarget {
    /// A floor on the level, made structural or not as the Structure tab last asked.
    Floor { level: Id },
    /// A roof on the level above the plan it is drawn in (the plan's own level on a work plane in 3D).
    Roof { level: Id },
    /// A Framing System: one made from this contour (`None`), or an existing one redrawn (`Some(id)`).
    FramingSystem { id: Option<Id> },
}

impl ContourTarget {
    /// What the contextual tab calls the contour being drawn.
    pub fn title(self) -> &'static str {
        match self {
            ContourTarget::Floor { .. } => msg!("Create Floor Boundary"),
            ContourTarget::Roof { .. } => "Create Roof Footprint",
            ContourTarget::FramingSystem { .. } => "Create Framing System Contour",
        }
    }

    /// Whether Pick Walls starts on the core face, as it does for a floor.
    pub fn pick_core(self) -> bool {
        matches!(self, ContourTarget::Floor { .. })
    }

    /// The level the contour belongs to, when it has one: a Framing System's contour may be anywhere.
    pub fn level(self) -> Option<Id> {
        match self {
            ContourTarget::Floor { level, .. } | ContourTarget::Roof { level } => Some(level),
            ContourTarget::FramingSystem { .. } => None,
        }
    }
}

/// The target a contour sketch is for. The lines themselves live in [`Sketch`](crate::sketch::Sketch), as every sketch's do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourDraft {
    pub target: ContourTarget,
}

impl ContourDraft {
    pub fn new(target: ContourTarget) -> ContourDraft {
        ContourDraft { target }
    }
}

/// What the lines solve to: one outline with its holes, or the several nested regions a floor's islands make.
enum Contour {
    One(Region),
    Many(Vec<(Vec<P2>, Vec<Vec<P2>>)>),
}

impl BimApp {
    /// Begin a contour from nothing (or, for a Framing System, on the one it redraws): Boundary Line at once.
    pub(crate) fn begin_contour(&mut self, target: ContourTarget) {
        self.start_sketch(Of::Contour(ContourDraft::new(target)), Vec::new());
    }

    /// Finish Edit Mode on a contour: one common check of the lines, then only the command and parameters its target keeps.
    pub(crate) fn finish_contour(&mut self) {
        let Some((target, lines, surface)) = self.sketch.as_ref().and_then(|sk| match sk.of {
            Of::Contour(draft) => Some((draft.target, sk.lines.clone(), sk.surface)),
            _ => None,
        }) else {
            return;
        };
        let units = self.session.model.units;
        let checked = match contour_check(target, &lines, units) {
            Ok(checked) => checked,
            Err((text, wrong)) => {
                if let Some(sk) = &mut self.sketch {
                    sk.wrong = wrong;
                }
                self.status = Status { text, error: true };
                return;
            }
        };
        let lines = json!(lines.iter().map(sent).collect::<Vec<_>>());
        match (target, checked) {
            (ContourTarget::Floor { level }, Contour::Many(regions)) => {
                self.finish_nested_floor(level, surface, regions);
            }
            (ContourTarget::Floor { level }, Contour::One(_)) => {
                let given = surface.is_some();
                let Some((level, offset)) = self.host_of(level, surface) else { return };
                let mut p = self.typed("floor", json!({"level": level, "structural": self.floor_structural, "sketch": lines}));
                if given {
                    p["offset"] = json!(offset);
                }
                if let Some(made) = self.run("floor", p) {
                    self.contour_made(made["id"].as_u64(), None);
                }
            }
            (ContourTarget::Roof { level }, Contour::One(_)) => {
                let Some(slope) = number(&self.roof_slope) else {
                    self.bad_roof_options();
                    return;
                };
                let Some(overhang) = self.session.model.units.parse(&self.roof_overhang) else {
                    self.bad_roof_options();
                    return;
                };
                let given = surface.is_some();
                let on = if given {
                    level
                } else {
                    let g = self.session.model.level_above(level).unwrap_or(self.session.model.guid(level));
                    let Some(on) = self.session.model.elements.id(g) else { return };
                    on
                };
                let Some((on, offset)) = self.host_of(on, surface) else { return };
                let gable = self.roof_gable;
                let mut p = self.typed("roof", json!({"level": on, "slope": slope, "overhang": overhang, "gable": gable, "sketch": lines}));
                if given {
                    p["offset"] = json!(offset);
                }
                if let Some(made) = self.run("roof", p) {
                    self.contour_made(made["id"].as_u64(), None);
                }
            }
            (ContourTarget::FramingSystem { id: Some(id) }, Contour::One(_)) => {
                if self.run("edit_boundary", json!({"id": id, "sketch": lines})).is_some() {
                    self.contour_made(Some(id), None);
                }
            }
            (ContourTarget::FramingSystem { id: None }, Contour::One(region)) => {
                let Some(sys_type) = self.ensure_system_type() else { return };
                let name = crate::framing_ui::free_system_name(&self.session.model);
                let p = json!({"kind": "manual", "name": name, "type": sys_type, "outline": region.outer});
                if let Some(made) = self.run("framing_system", p) {
                    let said = crate::framing_ui::generated_status(&made);
                    self.contour_made(made["id"].as_u64(), Some(said));
                }
            }
            // A roof or a Framing System never solves to several regions: `contour_check` keeps them to one.
            (_, Contour::Many(_)) => {}
        }
    }

    /// The level and offset a contour begun on a work plane stands at: the matrix's host, or `level` itself when it is a plan.
    fn host_of(&self, level: Id, surface: Option<Plane>) -> Option<(Id, f64)> {
        match surface {
            Some(surface) => bimcraft_core::workplane::host(&self.session.model, surface, P2(0.0, 0.0)),
            None => Some((level, 0.0)),
        }
    }

    /// The contour is made: leave the sketch, select what it made (if anything), and say what `said` says.
    fn contour_made(&mut self, id: Option<Id>, said: Option<Status>) {
        self.sketch = None;
        self.tool = Tool::Modify;
        self.forget_picks();
        self.selection = id.into_iter().collect();
        if let Some(said) = said {
            self.status = said;
        }
    }

    fn bad_roof_options(&mut self) {
        self.status = Status {
            text: tf("roof: the slope `{}` and the overhang `{}` must be numbers", &[&self.roof_slope, &self.roof_overhang]),
            error: true,
        };
    }

    /// Finish Edit Mode on a floor contour of nested loops: each region `solve` found becomes its own floor, the outer one
    /// with its holes and an island inside a hole as another floor.
    fn finish_nested_floor(&mut self, level: Id, surface: Option<Plane>, regions: Vec<(Vec<P2>, Vec<Vec<P2>>)>) {
        let m = Arc::clone(&self.session.model);
        let given = surface.is_some();
        let structural = self.floor_structural;
        let (level, offset) = match surface {
            Some(surface) => match bimcraft_core::workplane::host(&m, surface, P2(0.0, 0.0)) {
                Some(host) => host,
                None => return,
            },
            None => (level, 0.0),
        };
        let mut params = Vec::with_capacity(regions.len());
        for (outer, holes) in regions {
            let mut p = json!({"level": level, "boundary": outer, "openings": holes, "structural": structural});
            if given {
                p["offset"] = json!(offset);
            }
            params.push(self.typed("floor", p));
        }
        let made = self.run_all("floor", "floor", params);
        if !made.is_empty() {
            self.sketch = None;
            self.tool = Tool::Modify;
            self.forget_picks();
            self.selection = made.iter().filter_map(|made| made["id"].as_u64()).collect();
        }
    }
}

/// The one check every contour gets: a floor may have holes and islands, a roof holes (its courtyards) and a Framing System
/// one simple polygon. The problems come back as the status line and the lines to show in red.
fn contour_check(target: ContourTarget, lines: &[SketchLine], units: Units) -> Result<Contour, (String, Vec<usize>)> {
    let failed = |problems: Vec<Problem>| {
        let wrong = problems.iter().flat_map(Problem::lines).collect();
        (friendly(&problems, lines, units), wrong)
    };
    match target {
        ContourTarget::Floor { .. } => {
            let mut profile = solver::solve(lines).map_err(failed)?;
            if profile.regions.len() > 1 {
                let regions = profile.regions.into_iter().map(|r| (r.outer, r.holes)).collect();
                return Ok(Contour::Many(regions));
            }
            match profile.regions.pop() {
                Some(region) => Ok(Contour::One(region)),
                None => Err(("The sketch has no outline.".to_string(), (0..lines.len()).collect())),
            }
        }
        ContourTarget::Roof { .. } => solver::solve_one(lines).map(Contour::One).map_err(failed),
        ContourTarget::FramingSystem { .. } => {
            let region = solver::solve_one(lines).map_err(failed)?;
            if region.holes.is_empty() {
                Ok(Contour::One(region))
            } else {
                Err(("A framing system's contour is one simple polygon, with no holes.".to_string(), (0..lines.len()).collect()))
            }
        }
    }
}
