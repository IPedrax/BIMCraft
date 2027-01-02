//! Sketch mode: Revit's Edit Boundary, and the Boundary Line of a new floor, ceiling, roof or shaft. The outline is drawn as
//! loose lines and arcs, held here until Finish Edit Mode hands them to the core, which solves them
//! (`bimcraft_core::sketch`) or names what's wrong; the lines it names are drawn in the error colour until the sketch
//! changes. A line the element kept from its last sketch keeps its id and GUID; a new one gets them at Finish.

use bimcraft_i18n::msg;

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_core::chain::{ChainEnds, ChainLine};
use bimcraft_core::geom::{self, P2};
use bimcraft_core::model::{Element, Id, Line, Model, TOL, Wall};
use bimcraft_core::render::View;
use bimcraft_core::sketch::{self as solver, Problem, SketchLine};
use bimcraft_core::soffit::{self, Lock};
use bimcraft_core::units::Units;
use bimcraft_core::walls::{self, Axis, Face};
use egui::{Align2, Color32, Modifiers, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, StrokeKind, TextEdit, Ui, vec2};
use serde_json::json;

use crate::canvas::{box_shapes, tag};
use crate::contour::{ContourDraft, ContourTarget};
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Sheet, Status, Tool, big_button, draw, inked_button, panel, ribbon, small_button};

mod roof;
pub(crate) mod transform;

/// What Finish Edit Mode makes of the lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Of {
    /// A new floor, ceiling, roof, shaft, Framing System or revision cloud, drawn through the one contour path
    /// (`contour.rs`).
    Contour(ContourDraft),
    /// A new property line on the level: the site's boundary, one ring.
    PropertyLine(Id),
    /// A new toposolid on the level (Site > Toposolid): its boundary, one ring.
    Toposolid(Id),
    /// A new sub-division of the toposolid (Site > Sub-Divide): its outline, one ring, inside the toposolid.
    Subdivide(Id),
    /// The line the toposolid is split along (Modify | Toposolids > Split): lines joined end to end across its boundary,
    /// or closing a loop inside it.
    SplitToposolid(Id),
    /// A new floor lying on the toposolid's top (Site > Floor from Toposolid): its outline.
    FloorOnGround(Id),
    /// A new hardscape on the toposolid by its centreline (Site > Hardscape > By Centerline): lines joined end to end.
    HardscapeCentreline(Id),
    /// A new hardscape on the toposolid as an area (Site > Hardscape > By Area): its outline.
    HardscapeArea(Id),
    /// A planting area's boundary, on a level: planted with the plant Place Plant has picked.
    PlantingArea(Id),
    /// A hedge's line, on a level (Site > Hedge): lines joined end to end, planted in rows.
    Hedge(Id),
    /// Edit Line: the hedge's line, redrawn.
    HedgeLine(Id),
    /// A new hardscape drawn free on the level (Site > Hardscape > By Sketch): its outline, as a floor's.
    Hardscape(Id),
    /// A new filled region in the view (a plan's key), or a masking region: any number of outlines.
    Region { view: Id, masking: bool },
    /// The element's outline and holes, redrawn.
    Edit(Id),
    /// A wall's shape in elevation (Edit Profile), sketched on its face in a section, an elevation or the 3D view: its points
    /// `[along, up]` from its start at its base.
    Profile(Id),
    /// An existing extrusion roof's open profile, in its upright reference plane.
    RoofProfile(Id),
    /// A new creeper's outline, on this level's plan, or on any plane in the 3D view (`Sketch::frame`), snapping to the level's.
    Creeper(Id),
    /// A railing's path, redrawn in plan: lines joined end to end into one open line.
    RailingPath(Id),
    /// A new ramp on the level, sketched: its sides, and its run lines.
    Ramp(Id),
    /// A sketched ramp's sketch, redrawn.
    RampEdit(Id),
    /// A family's form (F5, the family document's own sketch: `editor/sketch.rs`): an extrusion, or a revolve, solid or void;
    /// `edit`, one it has already, redrawn.
    Form { revolve: bool, void: bool, edit: bool },
}

/// A drag with Modify while sketching: a grip at a line's end, or a selection box from a pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drag {
    Grip(P2),
    Box((f32, f32)),
}

/// A line Pick Walls placed: the wall it was taken from, the face of that wall and how far out from it the line lies.
/// It lives only in the sketch, never in the project: after Finish the boundary is coordinates like any other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    pub wall: Id,
    pub face: Face,
    pub offset: f64,
}

/// Where Walls' Outline puts a floor's contour across each wall: on the wall's centre line, or on its interior or its
/// exterior face, which the wall's finish or its core makes (the Options Bar's component).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutlineSide {
    /// The line half way through the wall: its centre line.
    Axis,
    /// The side the floor is on.
    #[default]
    Interior,
    /// The other side of the wall.
    Exterior,
}

impl OutlineSide {
    /// Every side, as the Walls panel lists them.
    pub const ALL: [OutlineSide; 3] = [OutlineSide::Axis, OutlineSide::Interior, OutlineSide::Exterior];

    /// What the side is called in the Walls panel.
    pub fn label(self) -> &'static str {
        match self {
            OutlineSide::Axis => msg!("Wall Centre Line"),
            OutlineSide::Interior => msg!("Interior Face"),
            OutlineSide::Exterior => msg!("Exterior Face"),
        }
    }

    /// The face of a wall this side asks for, its component being the finish or the core.
    pub fn face(self, core: bool) -> Face {
        match self {
            OutlineSide::Axis => Face::Centre,
            OutlineSide::Interior => Face::InteriorFinish.with_core(core),
            OutlineSide::Exterior => Face::ExteriorFinish.with_core(core),
        }
    }
}

/// A step Ctrl+Z takes back: the lines as they were, and the walls their lines were picked from, by their place in them.
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    lines: Vec<SketchLine>,
    picks: BTreeMap<usize, Pick>,
    /// The lines Walls' Outline put in as they were: they go back with the rest on Ctrl+Z.
    outlines: Vec<Vec<SketchLine>>,
}

/// A sketch being drawn: its lines, those picked (Modify, for Delete and the grips), those the last Finish found wrong, and
/// the drag under way.
#[derive(Clone, Debug, PartialEq)]
pub struct Sketch {
    pub of: Of,
    pub lines: Vec<SketchLine>,
    pub picked: BTreeSet<usize>,
    pub wrong: Vec<usize>,
    pub drag: Option<Drag>,
    /// The lines Pick Walls placed, by their place in `lines`, and the wall's face each was taken from.
    pub picks: BTreeMap<usize, Pick>,
    /// The outlines Walls' Outline put in, each as its lines were: a new DRAW adds another, and one wholly like one
    /// already there is refused.
    outlines: Vec<Vec<SketchLine>>,
    /// A new region's type and its boundary's line style (none, invisible), as the Options Bar sets them.
    pub region: (String, Option<String>),
    /// A region's sketch: each line drawn takes the Options Bar's line style.
    pub styled: bool,
    /// A ramp's sketch drawing its run lines (its start, its end, a landing's ends), not its sides.
    pub run: bool,
    /// A soffit's slope arrow, tail then head, as Slope Arrow drew it (or its soffit had, for Edit Boundary).
    pub arrow: Option<[P2; 2]>,
    /// A soffit's lines locked, by GUID: shut padlocks. Pick Roof Edges' and Pick Walls' lines come in locked (with the Options
    /// Bar's Lock on), a drawn line open, and a click on its padlock opens or shuts it, as in Revit.
    pub locked: BTreeSet<bimcraft_core::ids::Guid>,
    /// The roof edge or wall face each of a soffit's lines was picked on, by the line's GUID: the host its lock names, so that a
    /// roof or a wall only in line with it, elsewhere, isn't taken for it.
    pub hosts: BTreeMap<bimcraft_core::ids::Guid, Lock>,
    /// The plan it began in: the sketch belongs to it, and Finish Edit Mode makes its element there.
    pub plan: Sheet,
    /// The work plane a new one begun in the 3D view lies on (`workplane.rs`): what it makes stands on the level below it.
    pub surface: Option<bimcraft_core::walls::Plane>,
    /// The plane a new creeper begun in the 3D view lies on, at any angle; its lines are in the plane's own coordinates.
    pub frame: Option<bimcraft_core::workplane::Frame>,
    /// The lines as they were before each change, oldest first, and as the last frame saw them: Ctrl+Z takes back one change
    /// (a line drawn, a trim, a fillet, a grip moved), not one line. The picks go with them, so a line taken back keeps its
    /// wall while it is still at that face.
    history: Vec<Snapshot>,
    seen: Vec<SketchLine>,
    /// The picks as the last frame saw them, with `seen`: they go into the step a change makes.
    seen_picks: BTreeMap<usize, Pick>,
    /// Walls' Outline's lines as the last frame saw them, with `seen`.
    seen_outlines: Vec<Vec<SketchLine>>,
    /// Tab's candidates for the sketch lines under the pointer, and the one it has come to (a tangent chain or one line).
    pub(crate) chain_candidates: Vec<crate::chain::Candidate<usize>>,
    pub(crate) chain_index: usize,
    pub(crate) chain_active: bool,
    /// Pick Walls' Tab: the chain of walls lit under the pointer, in order, each with whether the chain runs along it from
    /// its start to its end. A click takes every wall in it.
    pub(crate) pick_chain: Vec<(Id, bool)>,
}

/// How many changes of a sketch Ctrl+Z can take back.
const UNDO: usize = 100;

/// Sketch lines in the plan: Revit's magenta.
const SKETCH: Color32 = Color32::from_rgb(0xC0, 0x26, 0xD3);

/// A ramp's run lines in the plan: grey, as Revit's riser lines are black.
const RUN_LINE: Color32 = Color32::from_rgb(0x70, 0x70, 0x70);

/// How near a grip a press takes it, px.
const GRIP: f32 = 8.0;

impl Sketch {
    /// A contour just opened from nothing: no line of it, and nothing picked for one.
    pub(crate) fn untouched(&self) -> bool {
        matches!(self.of, Of::Contour(_)) && self.lines.is_empty() && self.arrow.is_none() && self.drag.is_none()
    }

    /// What the contextual tab calls it.
    pub fn title(&self) -> &'static str {
        match self.of {
            Of::Contour(draft) => draft.target.title(),
            Of::PropertyLine(_) => msg!("Create Property Line Sketch"),
            Of::Toposolid(_) => msg!("Create Toposolid Boundary"),
            Of::Subdivide(_) => msg!("Create Sub-Division Boundary"),
            Of::SplitToposolid(_) => msg!("Split Toposolid"),
            Of::FloorOnGround(_) => msg!("Create Floor from Toposolid"),
            Of::HardscapeCentreline(_) => msg!("Create Hardscape Centerline"),
            Of::HardscapeArea(_) | Of::Hardscape(_) => msg!("Create Hardscape Boundary"),
            Of::PlantingArea(_) => msg!("Create Planting Area Boundary"),
            Of::Creeper(_) => msg!("Create Creeper Boundary"),
            Of::Hedge(_) => msg!("Create Hedge Line"),
            Of::HedgeLine(_) => msg!("Edit Hedge Line"),
            Of::Ramp(_) => msg!("Create Ramp Sketch"),
            Of::RampEdit(_) => msg!("Edit Ramp Sketch"),
            Of::Region { masking: false, .. } => msg!("Create Filled Region Boundary"),
            Of::Region { masking: true, .. } => msg!("Create Masking Region Boundary"),
            Of::Edit(_) => "Edit Boundary",
            Of::Profile(_) => msg!("Modify | Walls > Edit Profile"),
            Of::RoofProfile(_) => msg!("Edit Profile"),
            Of::RailingPath(_) => msg!("Edit Railing Path"),
            Of::Form { revolve: false, void: false, edit: false } => msg!("Modify | Create Extrusion"),
            Of::Form { revolve: true, void: false, edit: false } => msg!("Modify | Create Revolve"),
            Of::Form { revolve: false, void: true, edit: false } => msg!("Modify | Create Void Extrusion"),
            Of::Form { revolve: true, void: true, edit: false } => msg!("Modify | Create Void Revolve"),
            Of::Form { revolve: false, edit: true, .. } => msg!("Modify | Edit Extrusion"),
            Of::Form { revolve: true, edit: true, .. } => msg!("Modify | Edit Revolve"),
        }
    }

    /// A sketch of a family's form, `of` saying which: `lines` to begin with, drawn in the family document's view (`plan`, the
    /// project's, is no part of it).
    pub(crate) fn of_form(of: Of, lines: Vec<SketchLine>) -> Sketch {
        Sketch {
            of,
            seen: lines.clone(),
            lines,
            picked: BTreeSet::new(),
            wrong: Vec::new(),
            drag: None,
            picks: BTreeMap::new(),
            outlines: Vec::new(),
            region: (String::new(), None),
            styled: false,
            run: false,
            arrow: None,
            locked: BTreeSet::new(),
            hosts: BTreeMap::new(),
            plan: Sheet::View3D,
            surface: None,
            frame: None,
            history: Vec::new(),
            seen_picks: BTreeMap::new(),
            seen_outlines: Vec::new(),
            chain_candidates: Vec::new(),
            chain_index: 0,
            chain_active: false,
            pick_chain: Vec::new(),
        }
    }

    /// The line nearest `p`, within `reach` mm of it.
    pub fn line_at(&self, p: P2, reach: f64) -> Option<usize> {
        self.lines
            .iter()
            .enumerate()
            .map(|(i, l)| (i, l.dist(p)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Every line within `reach` mm of `p`, nearest first, by their place in the sketch: what Tab may take.
    pub fn lines_at(&self, p: P2, reach: f64) -> Vec<usize> {
        let mut near: Vec<(usize, f64)> = self.lines.iter().enumerate().map(|(i, l)| (i, l.dist(p))).filter(|(_, d)| *d <= reach).collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        near.into_iter().map(|(i, _)| i).collect()
    }

    /// The sketch as the chain builder sees it: each line by its place, its ends and tangents.
    fn chain_lines(&self) -> Vec<ChainLine<usize>> {
        self.lines.iter().enumerate().filter_map(|(i, l)| Some(ChainLine { key: i, ends: ChainEnds::of_curve(&l.curve)? })).collect()
    }

    /// The lines Tab is lighting, or none.
    pub(crate) fn chain_members(&self) -> Vec<usize> {
        if !self.chain_active {
            return Vec::new();
        }
        self.chain_candidates.get(self.chain_index).map(|c| c.members()).unwrap_or_default()
    }

    /// The lines the selection box being dragged to pixel `q` would pick, were it let go there, that aren't picked yet: in a
    /// plan Shift adds as Ctrl does (`BimApp::sketch_drag`).
    pub(crate) fn boxed(&self, view: &View, q: (f32, f32)) -> Vec<usize> {
        match self.drag {
            Some(Drag::Box(from)) if (from.0 - q.0).abs().max((from.1 - q.1).abs()) >= crate::canvas::STILL => {
                self.in_box(view, from, q).into_iter().filter(|i| !self.picked.contains(i)).collect()
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn chain_length(&self) -> usize {
        self.chain_members().len()
    }

    pub(crate) fn chain_truncated(&self) -> bool {
        self.chain_active && self.chain_candidates.get(self.chain_index).is_some_and(|c| c.truncated())
    }

    pub(crate) fn chain_clear(&mut self) -> bool {
        let was = self.chain_active || !self.chain_candidates.is_empty();
        self.chain_candidates.clear();
        self.chain_index = 0;
        self.chain_active = false;
        was
    }

    /// A pointer that left the chain lets it go; one that moved along the same chain keeps it.
    pub(crate) fn chain_track(&mut self, p: Option<P2>, reach: f64) {
        if !self.chain_active {
            return;
        }
        let under = p.map(|q| self.lines_at(q, reach)).unwrap_or_default();
        let members = self.chain_members();
        if !under.iter().any(|i| members.contains(i)) {
            self.chain_clear();
        }
    }

    /// Tab: the first press lights the first candidate of the lines under the pointer, each after it steps on, Shift back.
    pub(crate) fn chain_tab(&mut self, p: Option<P2>, reach: f64, shift: bool) {
        let under = p.map(|q| self.lines_at(q, reach)).unwrap_or_default();
        if !self.chain_active {
            let lines = self.chain_lines();
            let list = crate::chain::candidates(&under, 64, |_| lines.clone());
            self.chain_index = if shift { list.len().saturating_sub(1) } else { 0 };
            self.chain_candidates = list;
            self.chain_active = !self.chain_candidates.is_empty();
        } else {
            let n = self.chain_candidates.len();
            if n == 0 {
                self.chain_clear();
            } else {
                self.chain_index = if shift { (self.chain_index + n - 1) % n } else { (self.chain_index + 1) % n };
            }
        }
    }

    /// A click on a line Tab lit takes the whole chain: Ctrl adds it, Shift takes it away, else it is the selection.
    pub(crate) fn chain_click(&mut self, hit: Option<usize>, mods: Modifiers) -> bool {
        if !self.chain_active {
            return false;
        }
        let Some(hit) = hit else { return false };
        let members = self.chain_members();
        if !members.contains(&hit) {
            return false;
        }
        if mods.shift {
            for i in members {
                self.picked.remove(&i);
            }
        } else if mods.ctrl || mods.command {
            self.picked.extend(members);
        } else {
            self.picked = members.into_iter().collect();
        }
        self.chain_clear();
        true
    }

    /// Enter while Tab has a chain: the whole chain becomes the selection.
    pub(crate) fn chain_enter(&mut self) -> bool {
        if !self.chain_active {
            return false;
        }
        let members = self.chain_members();
        self.picked = members.into_iter().collect();
        self.chain_clear();
        true
    }

    /// The nearest actual straight segment, including one of a polyline: Align's candidate.
    pub(crate) fn alignment_at(&self, p: P2, reach: f64) -> Option<(usize, Line, f64)> {
        self.lines
            .iter()
            .enumerate()
            .flat_map(|(i, l)| {
                bimcraft_core::align::curve_lines(&l.curve).into_iter().map(move |line| (i, line, geom::dist_to_segment(p, line.0, line.1)))
            })
            .filter(|(_, _, d)| *d <= reach)
            .min_by(|a, b| a.2.total_cmp(&b.2))
    }

    /// The end of a picked line within `reach` mm of `p`: a grip.
    pub fn grip_at(&self, p: P2, reach: f64) -> Option<P2> {
        self.picked
            .iter()
            .filter_map(|&i| self.lines.get(i))
            .flat_map(|l| l.curve.handles())
            .filter(|q| q.dist(p) <= reach)
            .min_by(|a, b| a.dist(p).total_cmp(&b.dist(p)))
    }

    /// What a grip at `grip` being dragged is measured from, for Shift's square step and the guides: the far end of a
    /// line ending there.
    pub fn grip_anchor(&self, grip: P2) -> Vec<P2> {
        self.lines
            .iter()
            .find_map(|l| {
                let (a, b) = (l.start(), l.end());
                if a.dist(grip) <= TOL {
                    Some(b)
                } else if b.dist(grip) <= TOL {
                    Some(a)
                } else {
                    None
                }
            })
            .into_iter()
            .collect()
    }

    /// The handle at `from` dragged to `to`: the lines joined there, and those at the ends of an arch it moves, stay joined.
    pub fn move_end(&mut self, from: P2, to: P2) {
        let curves = dragged(&self.lines, from, to);
        for (l, c) in self.lines.iter_mut().zip(curves) {
            l.curve = c;
        }
        self.wrong.clear();
    }

    /// The lines a box between pixels `a` and `b` of `view` picks: from the left, those wholly inside; from the right, those
    /// it touches too.
    pub fn in_box(&self, view: &View, a: (f32, f32), b: (f32, f32)) -> Vec<usize> {
        let px = |p: P2| {
            let (x, y) = view.px(p);
            Some(Pos2::new(x, y))
        };
        self.in_screen_box(&px, Pos2::new(a.0, a.1), Pos2::new(b.0, b.1))
    }

    /// The lines a box between screen points `a` and `b` picks, each line drawn on screen by `screen` (a plan's pixels, or a
    /// family's plan, elevation or 3D view): from the left, those wholly inside; from the right, those it touches too. A
    /// line the view can't draw is never picked. What a project's sketch and the Family Editor's both box with.
    pub fn in_screen_box(&self, screen: &dyn Fn(P2) -> Option<Pos2>, a: Pos2, b: Pos2) -> Vec<usize> {
        let r = Rect::from_two_pos(a, b);
        let crossing = b.x < a.x;
        let q = |p: Pos2| P2(f64::from(p.x), f64::from(p.y));
        let corners = [q(r.left_top()), q(r.right_top()), q(r.right_bottom()), q(r.left_bottom())];
        let touches = |pts: &[P2]| {
            pts.iter().any(|p| r.contains(Pos2::new(p.0 as f32, p.1 as f32)))
                || pts.windows(2).any(|w| {
                    geom::ring_edges(&corners)
                        .any(|(c, d)| geom::line_intersection(w[0], w[1], c, d).is_some_and(|x| on(x, w[0], w[1]) && on(x, c, d)))
                })
        };
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                let Some(pts) = l.points().into_iter().map(|p| screen(p).map(q)).collect::<Option<Vec<P2>>>() else { return false };
                if crossing { touches(&pts) } else { pts.iter().all(|p| r.contains(Pos2::new(p.0 as f32, p.1 as f32))) }
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// A line added, unless it's too short to be one: its place in the sketch.
    pub(crate) fn add(&mut self, mut l: SketchLine) -> Option<usize> {
        if self.styled {
            l.invisible = self.region.1.is_none();
            l.style = self.region.1.clone();
        }
        if matches!(self.of, Of::Ramp(_) | Of::RampEdit(_)) {
            l.style = self.run.then(|| bimcraft_core::model::RAMP_RUN.to_string());
        }
        // Each line its own GUID, which its padlock is known by.
        if l.guid.is_nil() {
            l.guid = bimcraft_core::ids::Guid::new();
        }
        if l.curve.check("").is_ok() {
            self.lines.push(l);
            self.changed();
            return Some(self.lines.len() - 1);
        }
        None
    }

    pub(crate) fn changed(&mut self) {
        self.picked.clear();
        self.wrong.clear();
    }

    /// The line `i` was picked from a wall, if it still is.
    pub fn pick(&self, i: usize) -> Option<Pick> {
        self.picks.get(&i).copied()
    }

    /// Every picked line put back on its wall's face, as the Options Bar's face and offset now say; the walls whose
    /// line could not be placed (a wall gone) and whose picks are dropped, each once.
    pub(crate) fn refit_picks(&mut self, m: &Model) -> Vec<Id> {
        let mut gone: Vec<Id> = Vec::new();
        let lines: Vec<SketchLine> =
            self.lines.iter().enumerate().map(|(i, l)| SketchLine { picked: self.picked_of(m, i), ..l.clone() }).collect();
        for (i, l) in bimcraft_core::pick_walls::fit(m, &lines).into_iter().enumerate() {
            if l.picked.is_none()
                && let Some(p) = self.picks.remove(&i)
                && !gone.contains(&p.wall)
            {
                gone.push(p.wall);
            }
            if let Some(line) = self.lines.get_mut(i) {
                line.curve = l.curve;
            }
        }
        gone
    }

    /// Line `i`'s pick as the core holds one: its wall by GUID.
    fn picked_of(&self, m: &Model, i: usize) -> Option<bimcraft_core::pick_walls::Picked> {
        let p = self.picks.get(&i)?;
        Some(bimcraft_core::pick_walls::Picked { wall: m.elements.guid(p.wall)?, face: p.face, offset: p.offset })
    }

    /// The lines as Finish sends them, a floor's or a roof's lines placed by Pick Walls with the wall face each follows.
    pub(crate) fn sent_lines(&self, m: &Model) -> serde_json::Value {
        let follows = match self.of {
            Of::Contour(draft) => matches!(draft.target, ContourTarget::Floor { .. } | ContourTarget::Roof { .. }),
            Of::Edit(id) => matches!(m.elements.get(id), Some(Element::Floor(_) | Element::Roof(_))),
            _ => false,
        };
        let lines: Vec<serde_json::Value> = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let mut v = sent(l);
                if follows && let Some(p) = self.picked_of(m, i) {
                    v["picked"] = json!(p);
                }
                v
            })
            .collect();
        json!(lines)
    }

    /// Picks dropped from lines whose geometry was changed by something other than their pick (a grip, a trim, a fillet,
    /// an offset, a split, a vertex, a box moving them): a line drawn on by hand is an ordinary line, as in Revit.
    pub(crate) fn forget_moved_picks(&mut self, m: &Model) {
        let lines = &self.lines;
        self.picks.retain(|&i, p| {
            let Some(wall) = m.elements.guid(p.wall) else { return false };
            let picked = bimcraft_core::pick_walls::Picked { wall, face: p.face, offset: p.offset };
            lines.get(i).is_some_and(|l| bimcraft_core::pick_walls::lies_on_face(m, &picked, &l.curve))
        });
        // The frame's step is made; the picks now are what the next change starts from.
        self.seen_picks = self.picks.clone();
    }

    /// The picked line `i` flipped to the other side of its wall, its offset kept; false when its wall can't place it.
    pub(crate) fn flip_pick(&mut self, m: &Model, i: usize) -> bool {
        let Some(p) = self.picks.get(&i).copied() else { return false };
        let face = p.face.flipped();
        let Some(curve) = walls::face_line(m, p.wall, face, p.offset) else { return false };
        if let Some(line) = self.lines.get_mut(i) {
            line.curve = curve;
        }
        if let Some(p) = self.picks.get_mut(&i) {
            p.face = face;
        }
        self.join_picked_corners(m);
        true
    }

    /// Picked lines of the same Offset are run on to their neighbours' lines at the corners they share, as the Draw
    /// Line chain does: a picked contour closes instead of leaving gaps or crossing at its ends.
    pub(crate) fn join_picked_corners(&mut self, m: &Model) {
        let only: Vec<usize> = self.picks.keys().copied().collect();
        let mut lines: Vec<SketchLine> =
            self.lines.iter().enumerate().map(|(i, l)| SketchLine { picked: self.picked_of(m, i), ..l.clone() }).collect();
        bimcraft_core::pick_walls::join_corners(m, &mut lines, &only);
        for (line, joined) in self.lines.iter_mut().zip(lines) {
            line.curve = joined.curve;
        }
    }

    /// A soffit's strip closed without trims: a wall's line picked across two of a roof's edges that other lines already join
    /// at one end each (the eave between them) runs on to both, and each of those is cut there, its joined part kept. Lines
    /// that make no such loop are left as picked: a ring of roof edges round a ring of walls has no loose end to cut.
    pub(crate) fn close_on_roof(&mut self) {
        let straight = |l: &SketchLine| (l.curve.kind() == "line").then(|| (l.curve.start(), l.curve.end()));
        let ends: Vec<Option<(P2, P2)>> = self.lines.iter().map(straight).collect();
        // The one line with an end at `p` besides `not`: none when nothing or more than one line is there.
        let at = |p: P2, not: usize| {
            let mut found = self
                .lines
                .iter()
                .enumerate()
                .filter(|(i, l)| *i != not && (l.curve.start().dist(p) <= TOL || l.curve.end().dist(p) <= TOL))
                .map(|(i, _)| i);
            found.next().filter(|_| found.next().is_none())
        };
        let on_roof = |i: usize| self.lines.get(i).and_then(|l| self.hosts.get(&l.guid)).is_some_and(|k| k.edge.is_some());
        // Each roof line loose at one end: its place, the end joined and the loose one.
        let loose: Vec<(usize, P2, P2)> = (0..ends.len())
            .filter(|i| on_roof(*i))
            .filter_map(|i| {
                let (a, b) = ends.get(i).copied().flatten()?;
                match (at(a, i), at(b, i)) {
                    (Some(_), None) => Some((i, a, b)),
                    (None, Some(_)) => Some((i, b, a)),
                    _ => None,
                }
            })
            .collect();
        // Whether the lines run on from the joined end `p` of line `i` to the joined end `q` of line `j`.
        let joined = |i: usize, p: P2, j: usize, q: P2| {
            let (mut from, mut p) = (i, p);
            for _ in 0..ends.len() {
                let Some(next) = at(p, from) else { return false };
                if next == j {
                    return p.dist(q) <= TOL;
                }
                let Some(l) = self.lines.get(next) else { return false };
                p = if l.curve.start().dist(p) <= TOL { l.curve.end() } else { l.curve.start() };
                from = next;
            }
            false
        };
        let mut found = None;
        for w in self.picks.keys().copied() {
            let Some((a, b)) = ends.get(w).copied().flatten() else { continue };
            if at(a, w).is_some() || at(b, w).is_some() {
                continue;
            }
            // Where the wall's line, run on, crosses each loose roof line, and how far along the wall's line that is.
            let along = |x: P2| (x - a).dot((b - a).unit());
            let half = a.dist(b) / 2.0;
            let mut crossed: Vec<(f64, P2, usize, P2)> = loose
                .iter()
                .filter_map(|&(i, kept, end)| {
                    let x = geom::line_intersection(a, b, kept, end)?;
                    let inside = geom::dist_to_segment(x, kept, end) <= TOL && x.dist(kept) > TOL;
                    inside.then(|| (along(x) - half, x, i, kept))
                })
                .collect();
            crossed.sort_by(|x, y| x.0.total_cmp(&y.0));
            // The nearest on either side of its middle.
            let before = crossed.iter().rev().find(|c| c.0 < 0.0);
            let after = crossed.iter().find(|c| c.0 > 0.0);
            if let (Some(&(_, x, i, p)), Some(&(_, y, j, q))) = (before, after)
                && joined(i, p, j, q)
            {
                found = Some([(w, a, x, y), (i, p, p, x), (j, q, q, y)]);
                break;
            }
        }
        // Each line keeps its direction.
        for (i, first, from, to) in found.into_iter().flatten() {
            if let Some(l) = self.lines.get_mut(i) {
                let ahead = l.curve.start().dist(first) <= TOL;
                l.curve = if ahead { bimcraft_core::curves::Curve::line(from, to) } else { bimcraft_core::curves::Curve::line(to, from) };
            }
        }
    }

    /// The lines at `drop` taken out, the picks after them moved to their new places.
    fn remove_lines(&mut self, drop: &BTreeSet<usize>) {
        if drop.is_empty() {
            return;
        }
        let mut kept = BTreeMap::new();
        let mut to = 0;
        for from in 0..self.lines.len() {
            if drop.contains(&from) {
                continue;
            }
            if let Some(p) = self.picks.get(&from) {
                kept.insert(to, *p);
            }
            to += 1;
        }
        let mut i = 0;
        self.lines.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
        self.picks = kept;
    }

    /// Walls' Outline's lines put in the sketch as another outline, unless one already there has exactly the same lines:
    /// DRAW adds an outline, it does not lay a second copy of one over itself. False for the copy.
    pub(crate) fn put_outline(&mut self, lines: Vec<SketchLine>) -> bool {
        self.outlines.retain(|c| c.iter().all(|l| self.lines.contains(l)));
        if self.outlines.iter().any(|c| c.len() == lines.len() && lines.iter().all(|l| c.contains(l))) {
            return false;
        }
        self.outlines.push(lines.clone());
        self.lines.extend(lines);
        self.changed();
        true
    }

    /// Notes the lines if they are not as the last frame saw them: the change is a step Ctrl+Z takes back. True for a change.
    pub(crate) fn track(&mut self) -> bool {
        if self.lines == self.seen {
            return false;
        }
        let lines = std::mem::replace(&mut self.seen, self.lines.clone());
        let picks = std::mem::replace(&mut self.seen_picks, self.picks.clone());
        let outlines = std::mem::replace(&mut self.seen_outlines, self.outlines.clone());
        self.history.push(Snapshot { lines, picks, outlines });
        if self.history.len() > UNDO {
            self.history.remove(0);
        }
        true
    }

    /// The lines as they were before the last change, which is taken back; false when there's none to take back.
    pub(crate) fn undo(&mut self) -> bool {
        self.track();
        let Some(before) = self.history.pop() else { return false };
        self.lines.clone_from(&before.lines);
        self.seen.clone_from(&before.lines);
        self.picks = before.picks;
        self.seen_picks = self.picks.clone();
        self.outlines = before.outlines;
        self.seen_outlines = self.outlines.clone();
        self.changed();
        true
    }

    /// The lines, each in its colour: picked (or `lit`, a tool's picks) or under the cursor as a selection is, wrong in the error colour; a picked
    /// line's grips at its ends; the line under the cursor named by its id. While a grip is dragged to `cursor`, the lines
    /// joined there follow it.
    pub fn paint(&self, p: &Painter, at: impl Fn(P2) -> Pos2, hovered: Option<usize>, cursor: Option<P2>, lit: &[usize], chain: &[usize]) {
        let held = match (self.drag, cursor) {
            (Some(Drag::Grip(from)), Some(to)) => Some(dragged(&self.lines, from, to)),
            _ => None,
        };
        let curve = |i: usize, l: &SketchLine| held.as_ref().and_then(|h| h.get(i)).unwrap_or(&l.curve).clone();
        for (i, l) in self.lines.iter().enumerate() {
            let (width, colour) = match () {
                () if self.picked.contains(&i) || lit.contains(&i) => (3.0, canvas_pal().accent),
                () if chain.contains(&i) || hovered == Some(i) => (3.0, canvas_pal().hover),
                () if self.wrong.contains(&i) => (3.0, canvas_pal().error),
                () if l.style.as_deref() == Some(bimcraft_core::model::RAMP_RUN) => (2.0, RUN_LINE),
                () => (2.0, SKETCH),
            };
            let shown = SketchLine { curve: curve(i, l), ..l.clone() };
            p.add(Shape::line(shown.points().into_iter().map(&at).collect(), Stroke::new(width, colour)));
        }
        // A soffit's slope arrow, in the sketch's colour, its head filled.
        if let Some([tail, head]) = self.arrow {
            let (a, b) = (at(tail), at(head));
            p.line_segment([a, b], Stroke::new(2.0, SKETCH));
            if a.distance(b) > 1.0 {
                let (u, n) = ((b - a).normalized() * 12.0, (b - a).normalized().rot90() * 5.0);
                p.add(Shape::convex_polygon(vec![b, b - u + n, b - u - n], SKETCH, Stroke::NONE));
            }
        }
        for (i, l) in self.picked.iter().filter_map(|&i| Some((i, self.lines.get(i)?))) {
            for q in curve(i, l).handles() {
                let r = Rect::from_center_size(at(q), vec2(8.0, 8.0));
                p.rect_filled(r, 0.0, canvas_pal().surface);
                p.rect_stroke(r, 0.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle);
            }
        }
        if let Some(l) = hovered.and_then(|i| self.lines.get(i).map(|l| (i, l))).map(|(i, l)| (name(l, i), l)) {
            tag(p, at(l.1.middle()) + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, l.0);
        }
    }
}

/// The curves of `lines` with the handle at `from` dragged to `to`.
fn dragged(lines: &[SketchLine], from: P2, to: P2) -> Vec<bimcraft_core::curves::Curve> {
    let curves: Vec<_> = lines.iter().map(|l| l.curve.clone()).collect();
    bimcraft_core::draw::drag(&curves, from, to)
}

/// A soffit sketch line's padlock, as Revit shows it: the line, where on the screen it stands, whether it is shut, and whether
/// what the line lies along is a roof's edge (else a wall's face).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Padlock {
    pub line: usize,
    pub at: Pos2,
    pub shut: bool,
    pub roof: bool,
}

/// How near a click to a padlock's middle opens or shuts it, pixels: a 22 px target.
pub(crate) const PADLOCK_REACH: f32 = 11.0;

/// Whether `x`, on the line through `a` and `b`, lies between them.
fn on(x: P2, a: P2, b: P2) -> bool {
    geom::dist_to_segment(x, a, b) <= 1e-6 * a.dist(b).max(1.0)
}

/// The lines of a soffit's sketch whose padlocks are shut, by their place: the ones the soffit locks. Pick Walls' and Pick
/// Roof Edges' come in shut, a drawn line's open, as in Revit.
/// Each names the roof edge or wall face it was picked on while it still lies along it, so the soffit locks to that one.
pub(crate) fn soffit_picked(sk: &Sketch, m: &Model) -> Vec<serde_json::Value> {
    soffit_lines(sk, true)
        .into_iter()
        .map(|i| {
            let line = sk.lines.get(i);
            let host = line.and_then(|l| sk.hosts.get(&l.guid)).filter(|k| line.is_some_and(|l| soffit::lies_along_host(m, l, k)));
            match host {
                Some(Lock { host, edge: Some(edge), .. }) => json!({"line": i, "roof": host, "edge": edge}),
                Some(Lock { host, face: Some(face), .. }) => json!({"line": i, "wall": host, "face": face}),
                _ => json!(i),
            }
        })
        .collect()
}

/// The host soffit sketch line `i` was picked on, as its lock would name it.
fn soffit_hint(sk: &Sketch, i: usize) -> Option<Lock> {
    let l = sk.lines.get(i)?;
    sk.hosts.get(&l.guid).map(|k| Lock { line: i, ..k.clone() })
}

/// The lines of a soffit's sketch locked (`shut`) or not, by their place.
fn soffit_lines(sk: &Sketch, shut: bool) -> Vec<usize> {
    sk.lines.iter().enumerate().filter(|(_, l)| sk.locked.contains(&l.guid) == shut).map(|(i, _)| i).collect()
}

/// The face of wall `id` a Pick Walls click at `at` takes: the side the cursor is on (its left is the exterior one), or,
/// on the location line, the side of an earlier pick of the same wall, and the interior side when there is none. `core`
/// takes the core face rather than the finish.
pub(crate) fn picked_face(m: &Model, id: Id, w: &Wall, at: P2, picks: &BTreeMap<usize, Pick>, core: bool, flip: bool) -> Face {
    let earlier = picks.iter().rev().find(|(_, p)| p.wall == id);
    let exterior = earlier.is_none_or(|(_, p)| !matches!(p.face, Face::InteriorFinish | Face::InteriorCore));
    walls::picked_face(m, w, at, exterior, core, flip)
}

/// What a picked line's face is called, for the status bar and a tooltip: `Core — interior, Offset 0`.
fn face_said(face: Face, offset: f64, units: Units) -> String {
    let side = match face {
        Face::InteriorFinish | Face::InteriorCore => t("interior"),
        _ => t("exterior"),
    };
    let kind = if face.is_core() { t("Core") } else { t("Finish") };
    tf("{} — {}, Offset {}", &[kind, side, &units.length(offset)])
}

/// What a line is called to whoever draws it: by its id once it has one, else new.
fn name(l: &SketchLine, i: usize) -> String {
    if l.id != 0 { tf("Line {}", &[&l.id.to_string()]) } else { tf("New line {}", &[&(i + 1).to_string()]) }
}

/// What's wrong with the lines, said for whoever drew them: what to fix, kind by kind, the first places it is, in the
/// project's units, and the lines by name.
pub fn friendly(problems: &[Problem], lines: &[SketchLine], units: Units) -> String {
    let named = |ls: &[usize]| {
        let names: Vec<String> = ls.iter().filter_map(|&i| lines.get(i).map(|l| name(l, i))).collect();
        names.join(", ")
    };
    let place = |p: &Problem| match p.at() {
        Some(q) => tf("{} at x {}, y {}", &[&named(&p.lines()), &units.with_unit(q.0), &units.with_unit(q.1)]),
        None => named(&p.lines()),
    };
    let mut out: Vec<String> = Vec::new();
    let mut kinds: Vec<u8> = problems.iter().map(Problem::rank).collect();
    kinds.dedup();
    for rank in kinds {
        let these: Vec<&Problem> = problems.iter().filter(|p| p.rank() == rank).collect();
        let Some(first) = these.first() else { continue };
        let n = these.len().to_string();
        let headline = match first {
            Problem::Empty => t("There are no lines yet: draw the outline.").to_string(),
            Problem::TooMany { .. } => t("The sketch has too many lines.").to_string(),
            Problem::OutOfRange { .. } => t("A line has a point too far out to draw.").to_string(),
            Problem::TooShort { .. } => t("A line is too short: its ends are 1 mm apart or less.").to_string(),
            Problem::Malformed { .. } => t("A line isn't one that can be drawn: two of its points lie on each other.").to_string(),
            Problem::Cross { .. } => tf("Lines intersect ({}): a loop can't cross itself or another loop.", &[&n]),
            Problem::Overlap { .. } => tf("Lines overlap ({}): one lies along another, or a line is drawn twice.", &[&n]),
            Problem::Branch { .. } => tf("Three or more lines meet at a point ({}): a loop passes each point once.", &[&n]),
            Problem::Open { .. } => tf("The loop is open: {} line ends don't meet another line.", &[&n]),
            Problem::NoArea { .. } => t("A loop encloses no area.").to_string(),
            Problem::Separate { count } => {
                tf("Draw one outline, with any openings inside it: these lines make {} separate outlines.", &[&count.to_string()])
            }
        };
        out.push(headline);
        let places: Vec<String> = these.iter().take(3).map(|p| place(p)).filter(|s| !s.is_empty()).collect();
        if !places.is_empty() {
            let more = these.len().saturating_sub(places.len());
            let mut line = places.join("; ");
            if more > 0 {
                line = tf("{}; and {} more", &[&line, &more.to_string()]);
            }
            out.push(format!("  {line}"));
        }
    }
    if problems.iter().any(|p| !p.lines().is_empty()) {
        out.push(t("The lines are shown in red.").to_string());
    }
    out.join("\n")
}

impl BimApp {
    /// Sketch mode on: the lines given (none for a new outline), drawing them with Line.
    pub(crate) fn start_sketch(&mut self, of: Of, mut lines: Vec<SketchLine>) {
        // A filled region in Solid Black and Thin Lines; a masking one in Masking, its lines unseen (or the first of each).
        let m = &self.session.model;
        // The lines a floor's or a roof's Pick Walls placed are picked again, on their walls' faces, as the Options Bar edits them.
        let mut picks: BTreeMap<usize, Pick> = BTreeMap::new();
        for (i, l) in lines.iter_mut().enumerate() {
            if let Some(p) = l.picked.take()
                && let Some(wall) = m.elements.id(p.wall)
            {
                picks.insert(i, Pick { wall, face: p.face, offset: p.offset });
            }
        }
        let first = |want: &str, names: Vec<&String>| {
            let w = m.language.word(want);
            names.iter().find(|n| n.as_str() == w).or(names.first()).map(|n| n.to_string()).unwrap_or_default()
        };
        let region = match of {
            Of::Region { masking: true, .. } => {
                let masks: Vec<&String> = m.region_types.iter().filter(|(_, t)| t.masking).map(|(n, _)| n).collect();
                let masks = if masks.is_empty() { m.region_types.keys().collect() } else { masks };
                (first(bimcraft_core::fills::MASKING, masks), None)
            }
            Of::Edit(id) if matches!(m.elements.get(id), Some(Element::FilledRegion(_))) => {
                let Some(Element::FilledRegion(r)) = m.elements.get(id) else { return };
                (r.type_name.clone(), r.line_style.clone())
            }
            _ => (
                self.types
                    .get("region")
                    .filter(|n| m.region_types.contains_key(*n))
                    .cloned()
                    .unwrap_or_else(|| first(bimcraft_core::fills::SOLID_BLACK, m.region_types.keys().collect())),
                bimcraft_core::lines::default_style(&m.line_styles, m.language).cloned(),
            ),
        };
        let styled = match of {
            Of::Region { .. } => true,
            Of::Edit(id) => matches!(m.elements.get(id), Some(Element::FilledRegion(_))),
            _ => false,
        };
        let seen = lines.clone();
        let plan = self.sheet;
        // Edit Boundary of a soffit starts with its slope arrow, and its locked lines' padlocks shut.
        let (arrow, hosts): (_, BTreeMap<_, _>) = match of {
            Of::Edit(id) => match m.elements.get(id) {
                Some(Element::Soffit(so)) => (
                    so.arrow,
                    so.locks
                        .iter()
                        .filter_map(|k| so.sketch.get(k.line).map(|l| (l.guid, k.clone())))
                        .filter(|(g, _)| !g.is_nil())
                        .collect(),
                ),
                _ => (None, BTreeMap::new()),
            },
            _ => (None, BTreeMap::new()),
        };
        let locked = hosts.keys().copied().collect();
        // Pick Walls starts on the core for a floor, as Revit's does, and on the finish for a roof; an edit of a floor
        // keeps the floor's. A new sketch starts again with no offset.
        self.pick_core = match of {
            Of::Contour(draft) => draft.target.pick_core(),
            Of::Edit(id) => matches!(m.elements.get(id), Some(Element::Floor(_))),
            _ => false,
        };
        self.pick_offset.clear();
        self.pick_flip = false;
        // Walls' Outline starts as a floor's Pick Walls does: on the interior face, its core, with no offset.
        self.outline_side = OutlineSide::Interior;
        self.outline_core = self.pick_core;
        self.outline_offset.clear();
        self.outline_flip = false;
        self.sketch_line_chain = None;
        self.outline_pending = false;
        self.outline_walls.clear();
        self.sketch = Some(Sketch {
            of,
            lines,
            picked: BTreeSet::new(),
            wrong: Vec::new(),
            drag: None,
            picks: picks.clone(),
            outlines: Vec::new(),
            region,
            styled,
            run: false,
            arrow,
            locked,
            hosts,
            plan,
            surface: None,
            frame: None,
            history: Vec::new(),
            seen,
            seen_picks: picks,
            seen_outlines: Vec::new(),
            chain_candidates: Vec::new(),
            chain_index: 0,
            chain_active: false,
            pick_chain: Vec::new(),
        });
        self.forget_picks();
        self.selection.clear();
        self.status = Status::default();
        self.tool = Tool::SketchLine(Vec::new());
        self.raise_context();
    }

    /// Revit's Edit Boundary on the floor, ceiling, roof or shaft selected: its outline and holes as lines to edit, those it
    /// kept from its last sketch with their ids.
    pub(crate) fn edit_boundary(&mut self) {
        let &[id] = self.selection.as_slice() else { return };
        if let Some(r) = self.run("edit_boundary", json!({"id": id}))
            && let Ok(lines) = serde_json::from_value::<Vec<SketchLine>>(r["sketch"].clone())
        {
            self.face_creeper(id);
            self.start_sketch(Of::Edit(id), lines);
            // A roof's opens in Modify, its edges ready to be picked: a line is drawn once a shape is taken.
            if self.sketching_roof() {
                self.tool = Tool::Modify;
            }
        }
    }

    pub(crate) fn roof_profile_selected(&self) -> Option<Id> {
        let &[id] = self.selection.as_slice() else { return None };
        bimcraft_core::workplane::roof_profile(&self.session.model, id).map(|_| id)
    }

    pub(crate) fn editing_roof_profile(&self) -> bool {
        self.sketch.as_ref().is_some_and(|sk| matches!(sk.of, Of::RoofProfile(_)))
    }

    /// Edit the existing open profile on its own upright plane, using the shared sketch tools and `modify` on Finish.
    pub(crate) fn edit_roof_profile(&mut self) {
        let Some(id) = self.roof_profile_selected() else { return };
        let Some(Element::Roof(r)) = self.session.model.elements.get(id) else { return };
        let Some(x) = &r.extrusion else { return };
        let lines = x.profile.windows(2).map(|p| SketchLine::new(p[0], p[1])).collect();
        let Some(frame) = bimcraft_core::workplane::roof_profile(&self.session.model, id) else { return };
        let min = x.profile.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, b| P2(a.0.min(b.0), a.1.min(b.1)));
        let max = x.profile.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, b| P2(a.0.max(b.0), a.1.max(b.1)));
        self.open_sheet(Sheet::View3D);
        // Face the profile so even a roof whose plane was edge-on can be edited immediately. Navigation remains free.
        let (width, height) = if self.view_rect.is_positive() {
            ((self.view_rect.width() * self.orbit.ppp).max(1.0) as u32, (self.view_rect.height() * self.orbit.ppp).max(1.0) as u32)
        } else {
            self.orbit.camera.map_or((800, 500), |c| (c.width, c.height))
        };
        self.orbit.camera = Some(bimcraft_core::view3d::Camera {
            oblique: None,
            azimuth: frame.normal[1].atan2(frame.normal[0]).to_degrees(),
            elevation: 0.0,
            scale: (f64::from(width) / (max.0 - min.0).max(1000.0)).min(f64::from(height) / (max.1 - min.1).max(1000.0)) * 0.7,
            target: frame.point((min + max) * 0.5),
            width,
            height,
            lens: None,
        });
        self.start_sketch(Of::RoofProfile(id), lines);
        self.drawing.sketch = draw::Shape::Line;
        self.tool = Tool::Modify;
    }

    /// Edit Path: the selected railing's line redrawn in plan, each stretch of it a line, its arcs as drawn.
    pub(crate) fn edit_railing_path(&mut self, id: Id) {
        let Some(Element::Railing(rl)) = self.session.model.elements.get(id) else { return };
        // The line as it was drawn, a flight one line and a curve one arc: not the points its heights are found at.
        let lines = bimcraft_core::stairs::railing_curves(&self.session.model, rl).into_iter().map(SketchLine::from).collect();
        self.start_sketch(Of::RailingPath(id), lines);
        self.drawing.sketch = draw::Shape::Line;
    }

    /// Edit Line: the selected hedge's line redrawn, each stretch of it a line.
    pub(crate) fn edit_hedge_line(&mut self, id: Id) {
        let Some(Element::Hedge(h)) = self.session.model.elements.get(id) else { return };
        let lines = h.line.windows(2).filter_map(|w| Some(SketchLine::new(*w.first()?, *w.get(1)?))).collect();
        self.start_sketch(Of::HedgeLine(id), lines);
        self.drawing.sketch = draw::Shape::Line;
    }

    /// The one element selected, when it has an outline Edit Boundary redraws: a floor, a ceiling, a shaft, a filled region,
    /// a flat roof or a framing system.
    pub(crate) fn boundary_selected(&self) -> bool {
        match self.selection.as_slice() {
            [id] => match self.session.model.elements.get(*id) {
                Some(
                    Element::Floor(_)
                    | Element::Ceiling(_)
                    | Element::Shaft(_)
                    | Element::FilledRegion(_)
                    | Element::FramingSystem(_)
                    | Element::Soffit(_)
                    | Element::Toposolid(_)
                    | Element::Creeper(_),
                ) => true,
                Some(Element::Roof(r)) => r.extrusion.is_none(),
                _ => false,
            },
            _ => false,
        }
    }

    /// Finish Edit Mode: the lines solved and made into what the sketch is for, selected; or what's wrong said, the lines it
    /// names marked, still sketching.
    pub(crate) fn finish_sketch(&mut self) {
        self.leave_walls_outline();
        // A floor, a roof or a Framing System drawn from nothing: one path, one check and only the target's own command.
        if matches!(self.sketch.as_ref().map(|sk| sk.of), Some(Of::Contour(_))) {
            self.finish_contour();
            return;
        }
        // Edit Boundary whose lines now make several regions: the element stays, each island becomes another one.
        if self.finish_edit_regions() {
            return;
        }
        let Some(sk) = &mut self.sketch else { return };
        // A toposolid's split line: the lines joined end to end, a loop when they come back to their start.
        if let Of::SplitToposolid(id) = sk.of {
            let mut path = match solver::open_path(&sk.lines) {
                Ok(path) => path,
                Err(_) => {
                    sk.wrong = (0..sk.lines.len()).collect();
                    let text =
                        t("Draw the split line as lines joined end to end: across the toposolid, or a closed loop inside it").to_string();
                    self.status = Status { text, error: true, folders: Vec::new() };
                    return;
                }
            };
            let closed = path.len() > 3 && path.first().zip(path.last()).is_some_and(|(a, b)| a.dist(*b) <= bimcraft_core::model::TOL);
            if closed {
                path.pop();
            }
            if let Some(made) = self.run("split_toposolid", json!({"id": id, "sketch": path, "closed": closed})) {
                self.sketch = None;
                self.tool = Tool::Modify;
                self.forget_picks();
                self.selection =
                    made["ids"].as_array().into_iter().flatten().filter_map(|v| serde_json::from_value::<Id>(v.clone()).ok()).collect();
            }
            return;
        }
        // A hardscape's centreline: the lines joined end to end, made paving at the Options Bar's width.
        if let Of::HardscapeCentreline(ground) = sk.of {
            let line = match solver::open_path(&sk.lines) {
                Ok(line) => line,
                Err(_) => {
                    sk.wrong = (0..sk.lines.len()).collect();
                    let text = t("Draw the path's centreline as lines joined end to end").to_string();
                    self.status = Status { text, error: true, folders: Vec::new() };
                    return;
                }
            };
            let Some(p) = self.hardscape_line_params(ground, line) else { return };
            if let Some(made) = self.run("hardscape", p) {
                self.sketch = None;
                self.tool = Tool::Modify;
                self.forget_picks();
                self.selection = made["id"].as_u64().into_iter().collect();
            }
            return;
        }
        // A hedge's line, the same way: its plants in rows along it, a new one's or the one's whose line is edited.
        if let Of::Hedge(_) | Of::HedgeLine(_) = sk.of {
            let of = sk.of;
            let Ok(line) = solver::open_path(&sk.lines) else {
                sk.wrong = (0..sk.lines.len()).collect();
                let text = t("Draw the hedge's line as lines joined end to end").to_string();
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            };
            let p = match of {
                Of::Hedge(level) => self.hedge_params(level, line),
                Of::HedgeLine(id) => Some(json!({"id": id, "line": line})),
                _ => None,
            };
            let Some(p) = p else { return };
            if let Some(made) = self.run("hedge", p) {
                self.sketch = None;
                self.tool = Tool::Modify;
                self.forget_picks();
                self.selection = made["id"].as_u64().into_iter().collect();
            }
            return;
        }
        if let Of::RailingPath(id) = sk.of {
            let path = match solver::open_path(&sk.lines) {
                Ok(path) => path,
                Err(text) => {
                    sk.wrong = (0..sk.lines.len()).collect();
                    self.status = Status { text, error: true, folders: Vec::new() };
                    return;
                }
            };
            if self.run("modify", json!({"id": id, "path": path})).is_some() {
                self.sketch = None;
                self.tool = Tool::Modify;
                self.forget_picks();
                self.selection = vec![id];
            }
            return;
        }
        // A ramp's sketch: its sides and its run lines, which the core lays as flights and landings or says what's wrong.
        if let Of::Ramp(_) | Of::RampEdit(_) = sk.of {
            let lines = json!(sk.lines.iter().map(sent).collect::<Vec<_>>());
            let (cmd, p) = match sk.of {
                Of::Ramp(level) => {
                    let m = &self.session.model;
                    let mut p = self.typed("ramp", json!({"level": level, "sketch": lines, "railings": self.railings}));
                    if let Ok(top) = crate::top_params(m, level, self.ramp_top, &self.ramp_height) {
                        p["top_level"] = top["top_level"].clone();
                        p["height"] = top["height"].clone();
                        if p["top_level"].is_null() {
                            p.as_object_mut().map(|o| o.remove("top_level"));
                        }
                        if p["height"].is_null() {
                            p.as_object_mut().map(|o| o.remove("height"));
                        }
                    }
                    if let Some(w) = m.units.parse(&self.ramp_width) {
                        p["width"] = json!(w);
                    }
                    ("ramp", p)
                }
                Of::RampEdit(id) => ("modify", json!({"id": id, "sketch": lines})),
                _ => return,
            };
            if let Some(made) = self.run(cmd, p) {
                let id = match sk_of(&self.sketch) {
                    Some(Of::RampEdit(id)) => Some(id),
                    _ => made["id"].as_u64(),
                };
                self.sketch = None;
                self.tool = Tool::Modify;
                self.forget_picks();
                self.selection = id.into_iter().collect();
            }
            return;
        }
        if let Of::RoofProfile(id) = sk.of {
            let profile = match solver::extrusion_profile(&sk.lines) {
                Ok(profile) => profile,
                Err(text) => {
                    sk.wrong = (0..sk.lines.len()).collect();
                    self.status = Status { text, error: true, folders: Vec::new() };
                    return;
                }
            };
            if self.run("modify", json!({"id": id, "extrusion": {"profile": profile}})).is_some() {
                self.sketch = None;
                self.tool = Tool::Modify;
                self.forget_picks();
                self.selection = vec![id];
            }
            return;
        }
        // A region is any number of outlines; the rest, one.
        let many = match sk.of {
            Of::Region { .. } => true,
            Of::Edit(id) => matches!(self.session.model.elements.get(id), Some(Element::FilledRegion(_))),
            _ => false,
        };
        let solved = if many { solver::solve(&sk.lines).map(|_| ()) } else { solver::solve_one(&sk.lines).map(|_| ()) };
        if let Err(problems) = solved {
            sk.wrong = problems.iter().flat_map(Problem::lines).collect();
            self.status = Status { text: friendly(&problems, &sk.lines, self.session.model.units), error: true, folders: Vec::new() };
            return;
        }
        let m = &self.session.model;
        let lines = sk.sent_lines(m);
        let (id, p) = match sk.of {
            Of::PropertyLine(level) => ("property_line", json!({"level": level, "sketch": lines})),
            // The type Properties shows for a new toposolid, its level's plan's.
            Of::Toposolid(level) => {
                let mut p = json!({"level": level, "sketch": lines});
                if let Some(ty) = self.types.get("toposolid") {
                    p["type"] = json!(ty);
                }
                ("toposolid", p)
            }
            Of::Subdivide(host) => ("subdivide", self.subdivide_params(host, lines)),
            Of::FloorOnGround(ground) => ("floor_from_toposolid", self.floor_on_ground_params(ground, lines)),
            Of::HardscapeArea(ground) => match self.hardscape_area_params(Some(ground), None, lines) {
                Some(p) => ("hardscape", p),
                None => return,
            },
            Of::Hardscape(level) => match self.hardscape_area_params(None, Some(level), lines) {
                Some(p) => ("hardscape", p),
                None => return,
            },
            Of::PlantingArea(level) => match self.planting_area_params(level, lines) {
                Some(p) => ("planting_area", p),
                None => return,
            },
            Of::Creeper(level) => ("creeper", self.creeper_params(level, lines)),
            Of::Region { view, .. } => {
                ("filled_region", json!({"view": view, "sketch": lines, "type": sk.region.0, "line_style": sk.region.1}))
            }
            // A soffit's lines picked on roofs and walls are locked, as Revit's picked lines are.
            Of::Edit(id) if matches!(m.elements.get(id), Some(Element::Soffit(_))) => {
                ("edit_boundary", json!({"id": id, "sketch": lines, "picked": soffit_picked(sk, m), "unlocked": soffit_lines(sk, false)}))
            }
            Of::Edit(id) => ("edit_boundary", json!({"id": id, "sketch": lines})),
            // Its outline and holes as the wall's profile; the wall's own rectangle, none.
            Of::Profile(id) => {
                let Ok(region) = solver::solve_one(&sk.lines) else { return };
                let loops: Vec<Vec<P2>> = std::iter::once(region.outer).chain(region.holes).collect();
                let plain = m.wall(id).is_some_and(|w| {
                    let length = w.start.dist(w.end);
                    let height = m.top_z(w) - m.base_z(w);
                    w.profile.is_empty() && loops.len() == 1 && same_ring(&loops[0], &crate::profile::rectangle(length, height))
                });
                ("modify", json!({"id": id, "profile": if plain { json!([]) } else { json!(loops) }}))
            }
            // A contour is finished by `finish_contour` above; a family's form is the family document's (`editor/sketch.rs`).
            Of::Contour(_)
            | Of::Form { .. }
            | Of::RoofProfile(_)
            | Of::RailingPath(_)
            | Of::Ramp(_)
            | Of::RampEdit(_)
            | Of::HardscapeCentreline(_)
            | Of::Hedge(_)
            | Of::HedgeLine(_)
            | Of::SplitToposolid(_) => return,
        };
        // Edit Profile's wall stays selected.
        let profiled = match self.sketch.as_ref().map(|sk| sk.of) {
            Some(Of::Profile(wall)) => Some(wall),
            _ => None,
        };
        // A soffit's slope arrow drawn anew: its arrow and slope after its boundary.
        let arrowed = match self.sketch.as_ref().map(|sk| sk.of) {
            Some(Of::Edit(soffit)) => match self.session.model.elements.get(soffit) {
                Some(Element::Soffit(so)) => {
                    self.soffit_arrow().filter(|(a, _)| so.arrow != Some([P2(a[0][0], a[0][1]), P2(a[1][0], a[1][1])])).map(|a| (soffit, a))
                }
                _ => None,
            },
            _ => None,
        };
        // Solved, it may still be refused for what it makes (a shaft with a hole): the command says why.
        if let Some(made) = self.run(id, p) {
            if let Some((soffit, (arrow, slope))) = arrowed {
                self.run("modify", json!({"id": soffit, "arrow": arrow, "slope": slope}));
            }
            self.sketch = None;
            self.tool = Tool::Modify;
            // The lines picked for a fillet were the sketch's: their places mean nothing in the next one.
            self.forget_picks();
            self.selection = profiled.or_else(|| made["id"].as_u64()).into_iter().collect();
        }
    }

    /// Cancel Edit Mode: the lines dropped, the model as it was. A contour from nothing made nothing, so nothing is deleted.
    pub(crate) fn cancel_sketch(&mut self) {
        self.leave_walls_outline();
        let revision =
            matches!(self.sketch.as_ref().map(|sk| sk.of), Some(Of::Contour(ContourDraft { target: ContourTarget::RevisionCloud { .. } })));
        let edited = match self.sketch.take() {
            Some(Sketch { of: Of::Edit(id) | Of::RoofProfile(id) | Of::RailingPath(id) | Of::HedgeLine(id), .. }) => Some(id),
            Some(Sketch { of: Of::Contour(ContourDraft { target: ContourTarget::FramingSystem { id: Some(id) } }), .. }) => Some(id),
            _ => None,
        };
        self.tool = Tool::Modify;
        if revision {
            self.drawing.cloud = None;
            self.drawing.insulation = None;
        }
        self.status = Status::default();
        self.forget_picks();
        self.selection = edited.into_iter().collect();
    }

    /// Once a frame while sketching: the changes made to the lines are steps for Ctrl+Z, and the places of lines picked for
    /// a fillet or a trim (by their number in the sketch) mean nothing once the lines have changed; and the sketch stays in
    /// the plan it began in, which it takes the window back to.
    pub(crate) fn track_sketch(&mut self) {
        let Some(sk) = &mut self.sketch else { return };
        // Multiple Trim keeps an unchanged boundary while successive targets change. Other edits
        // can remove or renumber that line, so never carry an unverified index into the next frame.
        let keep_trim = matches!(self.tool, Tool::TrimTo { many: true, .. })
            && self.drawing.trim.is_some_and(|(i, _)| sk.lines.get(i).is_some() && sk.lines.get(i) == sk.seen.get(i));
        if sk.track() {
            let m = std::sync::Arc::clone(&self.session.model);
            sk.forget_moved_picks(&m);
            self.drawing.fillet.retain(|(l, _)| matches!(l, draw::Picked::Element(_)));
            if !keep_trim {
                self.drawing.trim = None;
            }
            self.drawing.align_reference = None;
            if matches!(self.tool, Tool::Align(Some(_))) {
                self.tool = Tool::Align(None);
            }
        }
        if let Some(plan) = self.sketch_plan()
            && self.sheet != plan
        {
            self.open_sheet(plan);
            self.status =
                Status { text: t("Finish or cancel the sketch before leaving its plan.").into(), error: true, folders: Vec::new() };
        }
    }

    /// The view the sketch began in, while it is there to go back to: a plan (one whose level was deleted is nowhere, and holds
    /// neither the window nor its tool), or the 3D view while what it edits has a plane there (`sketch3d.rs`).
    pub(crate) fn sketch_plan(&self) -> Option<Sheet> {
        let plan = self.sketch.as_ref()?.plan;
        let there = match plan {
            Sheet::Plan(key) | Sheet::Ceiling(key) => self.session.model.plan_level(key).is_some(),
            Sheet::View3D => self.sketch_surface().is_some(),
            _ => false,
        };
        there.then_some(plan)
    }

    /// Trim/Extend's and Fillet Arc's picks so far, lit as the lines picked are.
    pub(crate) fn sketch_lit(&self) -> Vec<usize> {
        self.drawing
            .trim
            .map(|(i, _)| i)
            .into_iter()
            .chain(self.drawing.fillet.iter().filter_map(|(l, _)| match l {
                draw::Picked::Sketch(i) => Some(*i),
                draw::Picked::Element(_) => None,
            }))
            .collect()
    }

    /// Ctrl+Z while sketching: the last change to the lines taken back (a line drawn, a trim, a fillet, a grip moved).
    pub(crate) fn unsketch(&mut self) {
        if let Some(sk) = &mut self.sketch
            && sk.undo()
        {
            self.drawing.fillet.retain(|(l, _)| matches!(l, draw::Picked::Element(_)));
            self.drawing.trim = None;
            self.drawing.align_reference = None;
            if matches!(self.tool, Tool::Align(Some(_))) {
                self.tool = Tool::Align(None);
            }
            // What was wrong was said of the lines as they were.
            if self.status.error {
                self.status = Status::default();
            }
        }
        if let Tool::SketchLine(chain) = &mut self.tool {
            chain.clear();
        }
    }

    /// Delete while sketching: the lines picked taken out.
    pub(crate) fn delete_sketch_lines(&mut self) {
        if let Some(sk) = &mut self.sketch {
            let picked = std::mem::take(&mut sk.picked);
            sk.remove_lines(&picked);
            sk.changed();
        }
    }

    /// Align changes only the draft until Finish; its joined ends and local undo move with it.
    pub(crate) fn align_sketch(&mut self, reference: Line, target: usize, line: Line) {
        let fixed = match self.drawing.align_reference {
            Some(draw::Picked::Sketch(i)) => Some(i),
            _ => None,
        };
        let Some(sk) = &mut self.sketch else { return };
        match bimcraft_core::align::sketch_lines(&sk.lines, target, reference, line, fixed) {
            Ok(lines) => {
                sk.lines = lines;
                sk.changed();
                self.drawing.align_reference = None;
                self.tool = Tool::Align(None);
                self.status = Status::default();
            }
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
    }

    /// A click while sketching, at `p` (snapped) or picking near `raw`, `reach` mm round it: Line's next point (back on
    /// the first, the loop is closed and the next line starts anew), Rectangle's corner, Arc's ends then the point it
    /// passes through, Pick Walls' wall (`wall`), or with Modify a line picked.
    pub(crate) fn sketch_click(&mut self, m: &Model, p: P2, raw: P2, reach: f64, wall: Option<Id>, mods: Modifiers) {
        if self.editing_roof_profile()
            && (matches!(self.tool, Tool::SketchPick)
                || (matches!(self.tool, Tool::SketchLine(_)) && !matches!(self.shape(), draw::Shape::Line | draw::Shape::Polyline)))
        {
            self.status = Status {
                text: t("An extrusion roof profile supports straight lines and polylines").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        // The Draw panel's other shapes: Fillet Arc picks two of the sketch's lines, Pick Lines a line of the model's;
        // the rest gather their points.
        if matches!(self.tool, Tool::SketchLine(_)) {
            match self.shape() {
                draw::Shape::Line => {}
                draw::Shape::Fillet => {
                    let hit = self.sketch.as_ref().and_then(|sk| sk.line_at(raw, reach));
                    self.fillet_pick(hit.map(draw::Picked::Sketch), raw);
                    return;
                }
                draw::Shape::PickLines => {
                    if self.options_refused() {
                        return;
                    }
                    if let Some(c) = wall.and_then(|id| self.picked_curve_at(id, raw)) {
                        self.add_sketch_lines(vec![c]);
                    }
                    return;
                }
                _ => {
                    if let Some(made) = self.shape_click(p) {
                        self.add_sketch_lines(made);
                    }
                    return;
                }
            }
        }
        // Pick Walls' face and offset, read before the sketch is borrowed mutably; the Draw panel's Offset moves a line
        // as it is drawn.
        let (pick_core, pick_offset) = (self.pick_core, self.pick_offset.clone());
        let flat = self.pick_on_ribbon() == Some(true) && !self.pick_slope;
        let pick_flip = self.pick_flip;
        let offset = self.draw_options().offset;
        let Some(sk) = &mut self.sketch else { return };
        match &mut self.tool {
            Tool::Modify => {
                let hit = sk.line_at(raw, reach);
                if sk.chain_click(hit, mods) {
                    return;
                }
                sk.chain_clear();
                if !(mods.shift || mods.command || mods.ctrl) {
                    sk.picked.clear();
                }
                if let Some(i) = hit
                    && !sk.picked.remove(&i)
                {
                    sk.picked.insert(i);
                }
            }
            Tool::SketchLine(chain) => match chain.last().copied() {
                Some(last) if last.dist(p) > TOL => {
                    let closes = chain.first().is_some_and(|f| f.dist(p) <= TOL);
                    // Back on the start after one line only, the second would lie along the first: no loop is two lines.
                    if closes && chain.len() < 3 {
                        self.status = Status {
                            text: t("A loop needs three lines: click a point that isn't the start.").into(),
                            error: true,
                            folders: Vec::new(),
                        };
                        return;
                    }
                    let [mut a, mut b] = draw::offset_line(last, p, offset);
                    // Offset lines of a chain do not meet at the raw corners: each is run on to its neighbour's line,
                    // so the offset contour closes with square corners, as the lines clicked do.
                    if offset != 0.0
                        && let Some((first, previous)) = self
                            .sketch_line_chain
                            .filter(|(first, previous)| sk.lines.get(*first).is_some() && sk.lines.get(*previous).is_some())
                    {
                        if let Some(prev) = sk.lines.get_mut(previous)
                            && let Some(x) = geom::line_intersection(prev.curve.start(), prev.curve.end(), a, b)
                        {
                            prev.curve = bimcraft_core::curves::Curve::line(prev.curve.start(), x);
                            a = x;
                        }
                        if closes
                            && let Some(first) = sk.lines.get_mut(first)
                            && let Some(x) = geom::line_intersection(first.curve.start(), first.curve.end(), a, b)
                        {
                            first.curve = bimcraft_core::curves::Curve::line(x, first.curve.end());
                            b = x;
                        }
                    }
                    if let Some(i) = sk.add(SketchLine::new(a, b)) {
                        self.sketch_line_chain = Some((self.sketch_line_chain.map_or(i, |(first, _)| first), i));
                    }
                    if closes {
                        chain.clear();
                        self.sketch_line_chain = None;
                    } else {
                        chain.push(p);
                    }
                }
                Some(_) => {}
                None => chain.push(p),
            },
            // Pick Roof Edges: a line along the roof's edge under the cursor, which the soffit locks to.
            Tool::SketchPickRoof => {
                let Some((roof, edge, [a, b])) = bimcraft_core::soffit::roof_edge_near(m, raw, reach) else {
                    self.status = Status { text: t("Pick Roof Edges: click on a roof's edge.").into(), error: true, folders: Vec::new() };
                    return;
                };
                let taken = sk.lines.iter().any(|l| {
                    let (s, e) = (l.curve.start(), l.curve.end());
                    (s.dist(a) <= TOL && e.dist(b) <= TOL) || (s.dist(b) <= TOL && e.dist(a) <= TOL)
                });
                if taken {
                    self.status = Status { text: t("That roof edge has its line already.").into(), error: true, folders: Vec::new() };
                } else {
                    // Locked as it comes in, unless the Options Bar's Lock is off.
                    if let Some(i) = sk.add(SketchLine::new(a, b))
                        && let Some(l) = sk.lines.get(i)
                    {
                        if let Some(host) = m.elements.guid(roof) {
                            sk.hosts.insert(l.guid, Lock { line: i, host, edge: Some(edge), face: None });
                        }
                        if self.pick_lock {
                            sk.locked.insert(l.guid);
                        }
                    }
                    sk.close_on_roof();
                    self.status = Status::default();
                    self.soffit_to_eave();
                }
            }
            // A line on the wall's face under the cursor: its core or its finish, out by the Options Bar's offset.
            Tool::SketchPick => {
                let Some(clicked) = wall else { return };
                let Some(cw) = m.wall(clicked) else { return };
                let offset = match pick_offset.trim() {
                    "" => Some(0.0),
                    text => m.units.parse(text),
                };
                let Some(offset) = offset else {
                    self.status = Status { text: tf("Offset: a number in {}", &[m.units.name()]), error: true, folders: Vec::new() };
                    return;
                };
                // A click on a chain Tab lit takes every wall in it, each on the side of the chain the click was on.
                let chain = std::mem::take(&mut sk.pick_chain);
                let targets: Vec<(Id, P2)> = match chain.iter().find(|(id, _)| *id == clicked) {
                    Some(&(_, clicked_forward)) => {
                        let side = Axis::of(cw).project(raw).1 - walls::centre(m, cw);
                        let left = if side < -TOL { -1.0 } else { 1.0 };
                        let along = if clicked_forward { left } else { -left };
                        chain
                            .iter()
                            .filter_map(|&(id, forward)| {
                                if id == clicked {
                                    return Some((id, raw));
                                }
                                let w = m.wall(id)?;
                                let axis = Axis::of(w);
                                let own = if forward { along } else { -along };
                                Some((id, axis.at(axis.length() / 2.0, walls::centre(m, w) + own * 10.0)))
                            })
                            .collect()
                    }
                    None => vec![(clicked, raw)],
                };
                for (id, raw) in targets {
                    let Some(w) = m.wall(id) else { continue };
                    let mut face = picked_face(m, id, w, raw, &sk.picks, pick_core, pick_flip);
                    let no_core = face.is_core() && walls::core_faces(m, w).is_none();
                    if no_core {
                        face = face.with_core(false);
                    }
                    if let Some(curve) = walls::face_line(m, id, face, offset) {
                        let mut line = SketchLine::from(curve);
                        // A roof footprint's line picked with Define Slope off is a gable's edge.
                        if flat {
                            line.defines_slope = Some(false);
                        }
                        if let Some(i) = sk.add(line) {
                            sk.picks.insert(i, Pick { wall: id, face, offset });
                            // A soffit's picked line is locked as it comes in, unless the Options Bar's Lock is off, to the
                            // face it was picked on (when it lies on it, with no offset).
                            if let Some(l) = sk.lines.get(i) {
                                if offset == 0.0
                                    && let Some(host) = m.elements.guid(id)
                                {
                                    sk.hosts.insert(l.guid, Lock { line: i, host, edge: None, face: Some(face.named().to_string()) });
                                }
                                if self.pick_lock {
                                    sk.locked.insert(l.guid);
                                }
                            }
                            sk.join_picked_corners(m);
                        }
                        self.status = if no_core {
                            Status {
                                text: msg!("This wall has no core: its faces are its finish faces.").into(),
                                error: false,
                                folders: Vec::new(),
                            }
                        } else {
                            Status::default()
                        };
                    }
                }
                // Once the whole chain is in, joined to one another.
                sk.close_on_roof();
            }
            _ => {}
        }
    }

    /// Sketch mode's drags with Modify: from a picked line's end, its grip, moving every line end there to where it's let
    /// go (snapped); from anywhere else a box, picking the lines in it (from the left, wholly inside; from the right,
    /// touching too), or a line where it began if it hardly moved. True when one ended this frame: that's no click.
    pub(crate) fn sketch_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, level: Id) -> bool {
        // A box egui drags no more, its view left with the button down, is no box when the view comes back. A plan drawn beside
        // the active one has the same sketch and no drag of its own: the box isn't its to drop.
        if !self.passive
            && !response.dragged()
            && !response.drag_stopped()
            && let Some(sk) = &mut self.sketch
            && matches!(sk.drag, Some(Drag::Box(_)))
        {
            sk.drag = None;
        }
        // Walls' Outline with Ctrl draws a box over walls (`canvas.rs`); without it the sketch's lines are boxed as usual.
        // The click's own modifiers count too, as they do there.
        let ctrl = crate::canvas::click_modifiers(ui);
        if (self.outline_pending && (ctrl.ctrl || ctrl.command)) || self.tool != Tool::Modify || self.sketch.is_none() {
            return false;
        }
        let local = |p: Pos2| (p.x - rect.min.x, p.y - rect.min.y);
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && let Some(sk) = &mut self.sketch
        {
            // Choosing contour lines lets the walls picked for Walls' Outline go.
            if self.outline_pending {
                self.outline_walls.clear();
                self.selection.clear();
            }
            let q = local(o);
            sk.drag = Some(match sk.grip_at(view.mm(q), f64::from(GRIP) / view.scale) {
                Some(g) => Drag::Grip(g),
                None => Drag::Box(q),
            });
        }
        if !response.drag_stopped() {
            return false;
        }
        let Some(drag) = self.sketch.as_mut().and_then(|sk| sk.drag.take()) else { return false };
        let Some(at) = ui.input(|i| i.pointer.latest_pos()).map(local) else { return true };
        let m = std::sync::Arc::clone(&self.session.model);
        let mods = ui.input(|i| i.modifiers);
        // A grip lands as the cursor showed it: from the far end of its line, square with Shift, on the guides.
        let anchor = match (drag, &self.sketch) {
            (Drag::Grip(g), Some(sk)) => sk.grip_anchor(g),
            _ => Vec::new(),
        };
        let to = self.snap(&m, level, view, at, &anchor, mods.shift).at;
        let Some(sk) = &mut self.sketch else { return true };
        match drag {
            Drag::Grip(from) => sk.move_end(from, to),
            Drag::Box(from) if (from.0 - at.0).abs().max((from.1 - at.1).abs()) < crate::canvas::STILL => {
                let reach = f64::from(crate::canvas::PICK) / view.scale;
                let hit = sk.line_at(view.mm(from), reach);
                if !(mods.shift || mods.command || mods.ctrl) {
                    sk.picked.clear();
                }
                sk.picked.extend(hit);
            }
            Drag::Box(from) => {
                if !(mods.shift || mods.command || mods.ctrl) {
                    sk.picked.clear();
                }
                let found = sk.in_box(view, from, at);
                sk.picked.extend(found);
            }
        }
        true
    }

    /// What a sketch tool or drag shows under the cursor at `q`: Rectangle's rectangle, Arc's arc, a selection box, and
    /// Pick Walls' line on the face of the wall under it (`wall`).
    pub(crate) fn sketch_preview(&self, p: &Painter, view: &View, origin: Pos2, q: (f32, f32), cursor: P2, wall: Option<Id>) {
        // With Ctrl the box over walls is the plan's (`canvas.rs`); without it the sketch's own previews stand.
        let ctrl = p.ctx().input(|i| i.modifiers.ctrl || i.modifiers.command);
        if self.outline_pending && ctrl {
            return;
        }
        let stroke = Stroke::new(2.0, pal().accent);
        let at = |pt: P2| {
            let (x, y) = view.px(pt);
            origin + vec2(x, y)
        };
        match (&self.tool, self.sketch.as_ref().and_then(|sk| sk.drag)) {
            // Pick Roof Edges: the roof's edge under the pointer lit along its length, a strip in the pre-selection colour
            // with a halo, as Revit lights what a click picks; no halftone line stands for it.
            (Tool::SketchPickRoof, _) => {
                if let Some([a, b]) = self.roof_edge_lit(view, q) {
                    let ink = canvas_pal().hover;
                    p.line_segment([at(a), at(b)], Stroke::new(12.0, ink.gamma_multiply(0.3)));
                    p.line_segment([at(a), at(b)], Stroke::new(6.0, ink));
                }
            }
            (Tool::SketchPick, _) => {
                let m = &self.session.model;
                let Some(id) = wall else { return };
                let Some(w) = m.wall(id) else { return };
                let Some(offset) = (match self.pick_offset.trim() {
                    "" => Some(0.0),
                    text => m.units.parse(text),
                }) else {
                    return;
                };
                let picks = self.sketch.as_ref().map(|sk| &sk.picks);
                let raw = view.mm(q);
                let mut face = picked_face(m, id, w, raw, picks.unwrap_or(&BTreeMap::new()), self.pick_core, self.pick_flip);
                if face.is_core() && walls::core_faces(m, w).is_none() {
                    face = face.with_core(false);
                }
                if let Some(line) = walls::face_line(m, id, face, offset) {
                    p.add(Shape::line(line.points().into_iter().map(at).collect(), stroke));
                    tag(p, at(line.middle()) + vec2(10.0, -10.0), Align2::LEFT_BOTTOM, face_said(face, offset, m.units));
                }
            }
            // A line with the Options Bar's Offset is previewed by the plan's own `preview` (canvas.rs).
            // Pick Lines: the picked line beside the one under the pointer, by the Options Bar's Offset.
            (Tool::SketchLine(_), _) if self.shape() == draw::Shape::PickLines => {
                let Some(id) = wall else { return };
                if let Some(c) = self.picked_curve_at(id, view.mm(q)) {
                    p.add(Shape::line(c.points().into_iter().map(at).collect(), stroke));
                }
            }
            (Tool::SketchLine(_), _) => {
                for c in self.shape_preview(cursor) {
                    p.add(Shape::line(c.points().into_iter().map(at).collect(), stroke));
                }
            }
            (Tool::Modify, Some(Drag::Box(from))) => p.extend(box_shapes(p.clip_rect(), from, q)),
            _ => {}
        }
    }

    /// Whether the sketch open is a soffit's boundary: a new soffit's, or Edit Boundary of one.
    pub(crate) fn sketching_soffit(&self) -> bool {
        match self.sketch.as_ref().map(|sk| sk.of) {
            Some(Of::Contour(draft)) => matches!(draft.target, ContourTarget::Soffit { .. }),
            Some(Of::Edit(id)) => matches!(self.session.model.elements.get(id), Some(Element::Soffit(_))),
            _ => false,
        }
    }

    /// A soffit's sketch padlocks, as Revit's: on the line just picked and the lines selected, each straight one lying along a
    /// roof's edge or a wall's face (one it could lock to), where on the screen its padlock stands, beside the line's middle,
    /// and whether it is shut.
    pub(crate) fn soffit_padlocks(&self) -> Vec<Padlock> {
        let Some(sk) = self.sketch.as_ref().filter(|_| self.sketching_soffit()) else { return Vec::new() };
        let m = &self.session.model;
        let shown = self.soffit_lines_shown();
        // The sketch's middle on the screen: a padlock stands on the side of its line away from it, off the loop, clear of the
        // building's lines and the context toolbar inside.
        let ends: Vec<Pos2> = sk.lines.iter().flat_map(|l| [self.screen(l.curve.start()), self.screen(l.curve.end())]).collect();
        let middle = ends.iter().fold(vec2(0.0, 0.0), |acc, q| acc + q.to_vec2()) / ends.len().max(1) as f32;
        sk.lines
            .iter()
            .enumerate()
            .filter(|(i, _)| shown.contains(i))
            .filter_map(|(i, l)| {
                if l.curve.kind() != "line" {
                    return None;
                }
                let hint: Vec<Lock> = soffit_hint(sk, i).into_iter().collect();
                let lock = soffit::locks_of(m, &sk.lines, &[i], &hint).into_iter().next()?;
                let (a, b) = (self.screen(l.curve.start()), self.screen(l.curve.end()));
                let along = b - a;
                if along.length() < 24.0 {
                    return None;
                }
                let mid = a + along * 0.5;
                let mut n = along.normalized().rot90();
                if n.dot(mid.to_vec2() - middle) < 0.0 {
                    n = -n;
                }
                Some(Padlock { line: i, at: mid + n * 14.0, shut: sk.locked.contains(&l.guid), roof: lock.edge.is_some() })
            })
            .collect()
    }

    /// The lines of a soffit's sketch that show their padlock and reference: those selected, and the last one while Pick Walls or
    /// Pick Roof Edges is in hand, as Revit shows the padlock of the line just picked.
    fn soffit_lines_shown(&self) -> BTreeSet<usize> {
        let Some(sk) = &self.sketch else { return BTreeSet::new() };
        let mut shown = sk.picked.clone();
        if matches!(self.tool, Tool::SketchPick | Tool::SketchPickRoof) && !sk.lines.is_empty() {
            shown.insert(sk.lines.len() - 1);
        }
        shown
    }

    /// What the soffit sketch's lines shown (`soffit_lines_shown`) lie along, a roof's edge or a wall's face, which the plan draws
    /// dashed, as Revit shows what a selected line is locked or aligned to.
    pub(crate) fn soffit_references(&self) -> Vec<[P2; 2]> {
        let Some(sk) = self.sketch.as_ref().filter(|_| self.sketching_soffit()) else { return Vec::new() };
        let m = &self.session.model;
        self.soffit_lines_shown()
            .into_iter()
            .filter_map(|i| sk.lines.get(i).and_then(|l| soffit::reference_of(m, l, soffit_hint(sk, i).as_ref())))
            .collect()
    }

    /// A click at `at` on one of a soffit sketch's padlocks opens or shuts it: whether it was on one.
    pub(crate) fn padlock_click(&mut self, at: Pos2) -> bool {
        let Some(i) = self.soffit_padlocks().into_iter().find(|k| k.at.distance(at) <= PADLOCK_REACH).map(|k| k.line) else {
            return false;
        };
        let Some(sk) = &mut self.sketch else { return false };
        let Some(l) = sk.lines.get_mut(i) else { return false };
        // A line with no GUID yet (made by a trim, say) takes one, so that its padlock is its own.
        if l.guid.is_nil() {
            l.guid = bimcraft_core::ids::Guid::new();
        }
        let g = l.guid;
        if !sk.locked.remove(&g) {
            sk.locked.insert(g);
        }
        true
    }

    /// The roof edge Pick Roof Edges lights with the pointer at pixel `q` of plan `view`, and a click there picks.
    pub(crate) fn roof_edge_lit(&self, view: &View, q: (f32, f32)) -> Option<[P2; 2]> {
        let reach = f64::from(crate::canvas::PICK) / view.scale;
        bimcraft_core::soffit::roof_edge_near(&self.session.model, view.mm(q), reach).map(|(.., line)| line)
    }

    /// The contextual tab's Draw panel while sketching: every shape, and Pick Walls.
    pub(crate) fn sketch_draw(&mut self, ui: &mut Ui) {
        self.draw_panel(ui, draw::Target::Sketch);
    }

    /// A ramp's sketch: whether the lines drawn next are its sides (Boundary) or its run lines (Run).
    pub(crate) fn ramp_sketch_panel(&mut self, ui: &mut Ui) {
        let Some(sk) = &mut self.sketch else { return };
        if !matches!(sk.of, Of::Ramp(_) | Of::RampEdit(_)) {
            return;
        }
        panel(ui, msg!("Ramp Lines"), |ui| {
            let tip = msg!("Boundary: the lines drawn next are the ramp's two sides, each from its start line to its end line");
            if big_button(ui, Icon::Line, "Boundary", !sk.run, tip).clicked() {
                sk.run = false;
            }
            let tip = msg!(
                "Run: the lines drawn next go across the ramp: the first is its start, the second its end, and each two more the ends of a landing"
            );
            if big_button(ui, Icon::Ramp, "Run", sk.run, tip).clicked() {
                sk.run = true;
            }
        });
    }

    /// Editing tools must remain available in the sketch's contextual ribbon.
    pub(crate) fn sketch_modify_panel(&mut self, ui: &mut Ui) {
        // Two rows, as tall as a big button, so the ribbon stands as it does on the other tabs: Move, Copy, Rotate and the Mirrors take the lines picked
        // (`sketch/transform.rs`) and are greyed until some are.
        let tools = [
            (Icon::Align, msg!("Align"), msg!("Align (AL): pick a reference line, then what to line up with it"), Tool::Align(None)),
            (Icon::Offset, msg!("Offset"), msg!("Offset (OF): pick a wall or a line; a copy goes to the cursor's side"), Tool::Offset),
            (
                Icon::MirrorPick,
                "Mirror Pick Axis",
                msg!("Mirror, Pick Axis (MM): pick a sketch line, a wall or a grid to mirror the picked lines across"),
                Tool::Mirror { draw: false, start: None },
            ),
            (
                Icon::MirrorDraw,
                "Mirror Draw Axis",
                msg!("Mirror, Draw Axis (DM): click the axis's two ends"),
                Tool::Mirror { draw: true, start: None },
            ),
            (Icon::Move, "Move", msg!("Move (MV): click a base point, then where it goes"), Tool::Move(None)),
            (Icon::Copy, "Copy", msg!("Copy (CO): click a base point, then where the copy goes"), Tool::Copy(None)),
            (
                Icon::Rotate,
                "Rotate",
                msg!("Rotate (RO): click the angle's start, then its end"),
                Tool::Rotate { centre: P2(0.0, 0.0), start: None, place: false },
            ),
            (
                Icon::Trim,
                msg!("Trim/Extend to Corner"),
                msg!("Trim/Extend to Corner (TR): pick two walls or two lines, on the parts to keep"),
                Tool::Trim(None),
            ),
            (Icon::Split, msg!("Split Element"), msg!("Split Element (SL): click a wall or a line where to split it"), Tool::Split),
            (
                Icon::TrimSingle,
                msg!("Trim/Extend Single Element"),
                msg!("Trim/Extend Single Element: pick the line to trim or extend to, then the line to change, on the part to keep"),
                Tool::TrimTo { boundary: None, many: false },
            ),
            (
                Icon::TrimMultiple,
                msg!("Trim/Extend Multiple Elements"),
                msg!("Trim/Extend Multiple Elements: pick the line to trim or extend to, then each line to change, on the part to keep"),
                Tool::TrimTo { boundary: None, many: true },
            ),
        ];
        let profile = self.editing_roof_profile();
        let tools: Vec<_> = tools.into_iter().filter(|(_, _, _, tool)| !profile || !matches!(tool, Tool::Align(_))).collect();
        let picked = self.sketch.as_ref().is_some_and(|sk| !sk.picked.is_empty());
        let columns = if profile && ribbon::listing() { 1 } else { tools.len().div_ceil(2) };
        panel(ui, "Modify", |ui| {
            // Its name on the line the others' stand on.
            ribbon::full_height(ui);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for row in tools.chunks(columns) {
                    crate::clipboard::row(ui, |ui| {
                        for (icon, label, tip, tool) in row {
                            let active = match (&self.tool, tool) {
                                (Tool::TrimTo { many: a, .. }, Tool::TrimTo { many: b, .. }) => a == b,
                                (Tool::Mirror { draw: a, .. }, Tool::Mirror { draw: b, .. }) => a == b,
                                (a, b) => std::mem::discriminant(a) == std::mem::discriminant(b),
                            };
                            let enabled = picked || !transform::transforms(tool);
                            if ui.add_enabled_ui(enabled, |ui| small_button(ui, *icon, label, active, tip)).inner.clicked() {
                                self.set_tool(tool.clone());
                            }
                        }
                    });
                }
            });
        });
    }

    /// The Mode panel at the ribbon's right end, as Revit's: Finish and Cancel while sketching, Edit Boundary when one floor,
    /// ceiling, roof or shaft is selected, Edit Family when a family's instance is (Load Family too while placing one).
    pub(crate) fn mode_panel(&mut self, ui: &mut Ui) {
        let sketching = self.sketch.is_some();
        let points = matches!(self.tool, Tool::ToposolidPoints { .. });
        // A fascia or a gutter picked is what's selected: none of its roof's tools.
        let fascia = self.fascia_in_hand().is_some() || self.gutter_sel.is_some();
        let boundary = self.boundary_selected() && self.tool == Tool::Modify && !fascia;
        let profile = self.roof_profile_selected().is_some() && self.tool == Tool::Modify && !fascia;
        // Placing a component: Load Family and Edit Family (Modify | Place Component); a family's instance selected, Edit
        // Family (Modify | <Category>).
        let placing = !sketching && matches!(self.tool, Tool::Component | Tool::Fixture(_));
        let family = if !sketching && (placing || self.tool == Tool::Modify) { self.family_in_hand() } else { None };
        // A shared nested instance selected whose family the project hasn't loaded on its own: Edit Family greyed, saying why.
        let unloaded = !sketching && self.tool == Tool::Modify && family.is_none() && self.nested_family_unloaded();
        // Edit Slopes on a ceiling: the way out of it.
        let sloping = !sketching && matches!(self.tool, Tool::CeilingSlopes(_));
        let cutting = self.tool == Tool::DormerCut;
        let aligning = self.tool == Tool::AlignMaterial;
        if !sketching && !points && !sloping && !cutting && !aligning && !boundary && !profile && !placing && family.is_none() && !unloaded
        {
            return;
        }
        // A sketch's Mode is the tab's first panel on the ribbon, as Revit's: Cancel's X over Finish's check.
        if sketching && !ribbon::listing() {
            let finish = if self.editing_roof_profile() {
                msg!("Finish Edit Mode: apply the open profile to the extrusion roof")
            } else {
                msg!("Finish Edit Mode: the lines, closed into loops, become the outline and its holes")
            };
            panel(ui, "Mode", |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let tip = msg!("Cancel Edit Mode: drop the lines, keep it as it was");
                    let cancel = mode_button(ui, Icon::Close, "Cancel Edit Mode", tip, pal().error);
                    // Drawn here, not folded away: the Options Bar needs no pair of its own.
                    if cancel.rect.is_positive() {
                        self.mode_shown = ui.ctx().cumulative_pass_nr();
                    }
                    if cancel.clicked() {
                        self.cancel_sketch();
                    }
                    if self.sketch.is_some() && mode_button(ui, Icon::Check, "Finish Edit Mode", finish, pal().context).clicked() {
                        self.finish_sketch();
                    }
                });
            });
            return;
        }
        // Pushed to the right end by the room the rest leaves: its width as it was last drawn.
        ribbon::push_right(ui, self.mode_width);
        if (sketching || points || sloping || cutting || aligning) && !ribbon::listing() {
            self.mode_shown = ui.ctx().cumulative_pass_nr();
        }
        let drawn = ui.scope(|ui| {
            // Kept whole while the tab makes room, as Revit's: Finish and Cancel never hand over to a list.
            ribbon::kept(ui, "Mode", |ui| {
                if points {
                    let tip = msg!("Finish Edit Mode: make the toposolid of the points clicked, at their heights");
                    if inked_button(ui, Icon::Check, "Finish Edit Mode", false, tip, Some(pal().context)).clicked() {
                        self.finish_toposolid_points();
                    }
                    let tip = "Cancel Edit Mode: drop the points, make nothing";
                    if inked_button(ui, Icon::Close, "Cancel Edit Mode", false, tip, Some(pal().error)).clicked() {
                        self.cancel_toposolid_points();
                    }
                } else if cutting {
                    let tip = msg!("Finish Edit Mode: cut the main roof along the sides picked. Enter does the same");
                    if inked_button(ui, Icon::Check, "Finish Edit Mode", false, tip, Some(pal().context)).clicked() {
                        self.dormer_cut_finish();
                    }
                    let tip = msg!("Cancel Edit Mode: drop the picks, leave the roof as it was");
                    if inked_button(ui, Icon::Close, "Cancel Edit Mode", false, tip, Some(pal().error)).clicked() {
                        self.dormer_cut_cancel();
                    }
                } else if aligning {
                    if inked_button(ui, Icon::Check, "Finish Edit Mode", false, crate::align_material::FINISH, Some(pal().context))
                        .clicked()
                    {
                        self.finish_align_material();
                    }
                    if inked_button(ui, Icon::Close, "Cancel Edit Mode", false, crate::align_material::CANCEL, Some(pal().error)).clicked()
                    {
                        self.cancel_align_material();
                    }
                } else if sketching {
                    let tip = if self.editing_roof_profile() {
                        msg!("Finish Edit Mode: apply the open profile to the extrusion roof")
                    } else {
                        msg!("Finish Edit Mode: the lines, closed into loops, become the outline and its holes")
                    };
                    if crate::finish_button(ui, "Finish Edit Mode", tip).clicked() {
                        self.finish_sketch();
                    }
                    let tip = "Cancel Edit Mode: drop the lines, keep it as it was";
                    if crate::cancel_button(ui, "Cancel Edit Mode", tip).clicked() {
                        self.cancel_sketch();
                    }
                } else if sloping {
                    if crate::finish_button(ui, msg!("Finish"), crate::ceilingslopes::FINISH).clicked() {
                        self.finish_ceiling_slopes();
                    }
                } else if profile {
                    let tip = msg!("Edit Profile: change the extrusion roof's open profile on its upright plane");
                    if big_button(ui, Icon::Line, msg!("Edit Profile"), false, tip).clicked() {
                        self.edit_roof_profile();
                    }
                } else if boundary {
                    // A floor or a ceiling that follows a room has the room's outline.
                    let followed = self.follows_a_room(&self.selection);
                    let tip = "Edit Boundary: sketch its outline and holes again";
                    let why = msg!("Its outline is its room's: disconnect it in Properties to sketch it");
                    let r = ui.add_enabled_ui(!followed, |ui| big_button(ui, Icon::Line, "Edit Boundary", false, tip)).inner;
                    if r.on_disabled_hover_text(t(why)).clicked() {
                        self.edit_boundary();
                    }
                }
                if placing {
                    let tip = msg!("Load Family: a family saved as a .bimf file (or an earlier .json), BIMCraft's own");
                    if big_button(ui, Icon::LoadFamily, "Load Family", false, tip).clicked() {
                        let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
                        // A family the project has otherwise asks first: Family Already Exists.
                        self.ask_file(ui.ctx(), dialog, false, |app, path| app.load_family_file(&path));
                    }
                    let tip = msg!("Asset Manager: a family of BIMCraft's, or of a library file of yours, brought in to place");
                    if big_button(ui, Icon::StarterLibrary, "Asset Manager", false, tip).clicked() {
                        let category = self
                            .component
                            .as_ref()
                            .and_then(|(f, _)| self.session.model.families.get(f))
                            .and_then(|f| serde_json::to_value(f.category).ok())
                            .and_then(|c| c.as_str().map(str::to_string));
                        self.open_library(ui.ctx(), category.as_deref().or(Some("furniture")), crate::asset_manager::Back::Component);
                    }
                }
                if unloaded {
                    let tip = msg!(
                        "Edit Family: this shared nested family isn't loaded in the project on its own; edit it from its host's family"
                    );
                    ui.add_enabled_ui(false, |ui| big_button(ui, Icon::FamilyEditor, "Edit Family", false, tip));
                }
                if placing || family.is_some() {
                    let tip = msg!("Edit Family: the family of what is selected, or of the component being placed");
                    let r = ui.add_enabled_ui(family.is_some(), |ui| big_button(ui, Icon::FamilyEditor, "Edit Family", false, tip));
                    if r.inner.clicked()
                        && let Some(f) = family.as_deref()
                    {
                        self.edit_family(f);
                    }
                }
            });
        });
        let width = drawn.response.rect.width() + ui.spacing().item_spacing.x;
        if (width - self.mode_width).abs() > 0.5 {
            self.mode_width = width;
            ui.ctx().request_repaint();
        }
    }

    /// The walls picked for Walls' Outline are the selection too, so they are lit as a selection is; nothing else is
    /// selected while its panel is open.
    pub(crate) fn sync_outline_selection(&mut self) {
        self.selection = self.outline_walls.iter().copied().collect();
    }

    /// Out of Walls' Outline: its panel closes, and the walls picked for it are let go.
    pub(crate) fn leave_walls_outline(&mut self) {
        if std::mem::take(&mut self.outline_pending) {
            self.outline_walls.clear();
            if self.selection.iter().all(|id| self.session.model.wall(*id).is_some()) {
                self.selection.clear();
            }
        }
    }

    /// A new floor's sketch: Walls' Outline, the outline the walls of its level enclose (and the courtyards in it) put in the
    /// sketch as lines, to edit before Finish: what the Floor tool's one click made before it sketched. The button only
    /// asks for it: its line, component and offset are chosen on the Options Bar, and DRAW puts the outline in the sketch.
    pub(crate) fn walls_outline_panel(&mut self, ui: &mut Ui) {
        let Some(draft) = self.sketch.as_ref().map(|sk| sk.of).and_then(|of| match of {
            Of::Contour(draft) => Some(draft),
            _ => None,
        }) else {
            return;
        };
        if !matches!(draft.target, ContourTarget::Floor { .. }) {
            return;
        }
        panel(ui, msg!("Walls"), |ui| {
            let tip = msg!("Walls' Outline: choose the line and the walls on the Options Bar, then press DRAW");
            if big_button(ui, Icon::Wall, msg!("Walls' Outline"), self.outline_pending, tip).clicked() {
                // The arrow does the picking: a wall clicked, or a box drawn round several. The floor's own options
                // (Structural, and the rest) stay as they were.
                self.tool = Tool::Modify;
                self.clear_typed();
                self.outline_pending = true;
                self.status = Status::default();
            }
        });
    }

    /// Walls' Outline's Options Bar: the line the outline follows, the wall component that line is on, its offset, the
    /// walls picked in the view, and DRAW, which puts the outline in the sketch.
    pub(crate) fn walls_outline_options(&mut self, ui: &mut Ui, level: Id) {
        let l = ui.label(t("Location Line:"));
        let mut side = self.outline_side;
        let c = egui::ComboBox::from_id_salt("walls-outline-side").selected_text(t(side.label())).width(140.0).show_ui(ui, |ui| {
            for s in OutlineSide::ALL {
                ui.selectable_value(&mut side, s, t(s.label()));
            }
        });
        c.response.labelled_by(l.id);
        self.outline_side = side;
        let l = ui.label(t("Wall Component:"));
        let mut core = self.outline_core;
        let c = ui
            .add_enabled_ui(side != OutlineSide::Axis, |ui| {
                egui::ComboBox::from_id_salt("walls-outline-core")
                    .selected_text(if core { t("Core") } else { t("Finish") })
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut core, false, t("Finish"));
                        ui.selectable_value(&mut core, true, t("Core"));
                    })
            })
            .inner;
        c.response.labelled_by(l.id);
        self.outline_core = core;
        let units = self.session.model.units.name().to_string();
        let l = ui.label(t("Outline Offset:"));
        let field =
            TextEdit::singleline(&mut self.outline_offset).desired_width(70.0).hint_text(&units).id(egui::Id::unique("outline-offset"));
        ui.add(field).labelled_by(l.id);
        let n = self.outline_walls.len();
        let walls = if n == 0 { t("Walls: all").to_string() } else { tf("Walls: {}", &[&n.to_string()]) };
        let hint = t("Click walls in the view to pick them: DRAW follows just those, or every wall when none is picked");
        ui.label(walls).on_hover_text(hint);
        ui.separator();
        let draw = ui.button(t("DRAW")).on_hover_text(t("DRAW: redraw the outline, along the walls picked or every wall"));
        draw.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("DRAW")));
        if draw.clicked() {
            self.walls_outline(level);
        }
    }

    /// A roof contour's Options Bar: the slope and gable Finish will give it. Changed while drawing, they are read at
    /// Finish, so the last values are the roof's. No overhang: the sketch's lines are the roof's edges, and Pick Walls'
    /// Overhang is what sets a line out from its wall.
    fn roof_sketch_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Slope:"));
        ui.add(
            TextEdit::singleline(&mut self.roof_slope)
                .desired_width(48.0)
                .hint_text(crate::roof_edges::pitch_hint(self.session.model.units)),
        )
        .labelled_by(l.id);
        ui.checkbox(&mut self.roof_gable, t("Gable"));
    }

    /// The picked lines put back on their walls' faces, after the Options Bar's face or offset changed; a wall that can no
    /// longer place its line is said once, and the line stays as it was drawn.
    pub(crate) fn refit_picks(&mut self) {
        let m = std::sync::Arc::clone(&self.session.model);
        let gone = self.sketch.as_mut().map(|sk| sk.refit_picks(&m)).unwrap_or_default();
        if !gone.is_empty() {
            self.status =
                Status { text: msg!("Wall of a boundary line is gone: the line stays as drawn.").into(), error: true, folders: Vec::new() };
        }
    }

    /// A picked boundary line flipped to the other side of its wall, its offset kept.
    pub(crate) fn flip_pick(&mut self, i: usize) {
        let m = std::sync::Arc::clone(&self.session.model);
        let flipped = self.sketch.as_mut().is_some_and(|sk| sk.flip_pick(&m, i));
        if flipped {
            self.status = Status::default();
        } else {
            self.status =
                Status { text: msg!("Wall of a boundary line is gone: the line stays as drawn.").into(), error: true, folders: Vec::new() };
        }
    }

    /// The outline level `level`'s walls enclose, along the line the Walls panel chooses (their centre line or a face,
    /// out by its outline offset), and its courtyards, added to the sketch as lines; or why there's none. True when the
    /// lines are in the sketch.
    pub(crate) fn walls_outline(&mut self, level: Id) -> bool {
        let face = self.outline_side.face(self.outline_core);
        let Some(offset) = (match self.outline_offset.trim() {
            "" => Some(0.0),
            text => self.session.model.units.parse(text),
        }) else {
            self.status =
                Status { text: tf("Outline Offset: a number in {}", &[self.session.model.units.name()]), error: true, folders: Vec::new() };
            return false;
        };
        let only = (!self.outline_walls.is_empty()).then(|| self.outline_walls.clone());
        let mut made = bimcraft_core::floor_outline_faces_of(&self.session.model, level, face, offset, only.as_ref(), self.outline_flip);
        // A core face needs every wall to have a core. Walls without a structural layer follow their finish face, as
        // individual Pick Walls lines do; Wall Centre Line stays for the user who asks for it.
        let mut fell_back = false;
        if made.is_err() && face.is_core() {
            made = bimcraft_core::floor_outline_faces_of(
                &self.session.model,
                level,
                face.with_core(false),
                offset,
                only.as_ref(),
                self.outline_flip,
            );
            fell_back = made.is_ok();
        }
        let (outline, courtyards) = match made {
            Ok(outline) => outline,
            Err(why) => {
                self.status = Status { text: why, error: true, folders: Vec::new() };
                return false;
            }
        };
        if fell_back {
            self.status =
                Status { text: msg!("A wall has no core: the outline follows its finish face.").into(), error: false, folders: Vec::new() };
        }
        let mut lines = Vec::new();
        for ring in std::iter::once(&outline).chain(&courtyards) {
            for (a, b) in geom::ring_edges(ring) {
                lines.push(SketchLine::new(a, b));
            }
        }
        let Some(sk) = &mut self.sketch else { return false };
        if !sk.put_outline(lines) {
            self.status = Status {
                text: msg!("This outline is already in the sketch: the same outline is not drawn twice.").into(),
                error: false,
                folders: Vec::new(),
            };
            return false;
        }
        self.status = Status::default();
        true
    }

    /// The Floor, Ceiling, Roof and Shaft tools' Draw panel: their outline sketched instead of found from the walls.
    pub(crate) fn sketch_starters(&mut self, ui: &mut Ui) {
        let Some(level) = self.plan_level() else { return };
        let (target, label, tip) = match self.tool {
            Tool::Floor => (
                ContourTarget::Floor { level },
                msg!("Boundary Line"),
                msg!("Boundary Line: sketch the floor's outline, and any openings in it"),
            ),
            Tool::Ceiling => (
                ContourTarget::Ceiling { level },
                msg!("Sketch Ceiling"),
                msg!("Sketch Ceiling: sketch the ceiling's outline, and any openings in it"),
            ),
            Tool::Roof => (
                ContourTarget::Roof { level },
                "Boundary Line",
                msg!("Boundary Line: sketch the roof's footprint, on the level above, and any courtyards in it"),
            ),
            Tool::Shaft(_) => (ContourTarget::Shaft { level }, "Boundary Line", msg!("Boundary Line: sketch the shaft opening's outline")),
            _ => return,
        };
        panel(ui, "Draw", |ui| {
            if big_button(ui, Icon::Line, label, false, tip).clicked() {
                self.begin_contour(target);
            }
        });
    }

    /// Finish and Cancel at the Options Bar's start while a sketch (or a toposolid's points), Edit Group, a railing's Edit
    /// Hosts, a ceiling's Edit Slopes (which has only Finish), or Edit Dimension References is open. In the Tools palette's layout always, since the palette's own pair moves with the list over it; in the
    /// ribbon's only while the ribbon doesn't show its own panel for it (another tab is open, or it is folded away).
    pub(crate) fn mode_chips(&mut self, ui: &mut Ui) {
        let points = matches!(self.tool, Tool::ToposolidPoints { .. });
        let group = self.editing_group().is_some();
        let hosts = self.railing_hosts.is_some();
        let refs = self.dimension_refs_edit.is_some();
        // A view edited on its sheet, in either layout: the ribbon has no pair of its own for it. What is edited in the view
        // is finished first, by its own.
        if self.can_finish_view() {
            let tip = msg!("Back to the sheet. A double click outside does the same");
            let name = if matches!(self.sheet, Sheet::Table(_)) { msg!("Finish Editing Schedule") } else { msg!("Finish Editing View") };
            if mode_chip(ui, Icon::Check, name, name, pal().context, tip).clicked() {
                self.leave_view();
            }
            ui.add_space(4.0);
        }
        let sloping = matches!(self.tool, Tool::CeilingSlopes(_));
        let cutting = self.tool == Tool::DormerCut;
        let aligning = self.tool == Tool::AlignMaterial;
        if self.sketch.is_none() && !points && !group && !hosts && !refs && !sloping && !cutting && !aligning {
            return;
        }
        // The ribbon's own pair is enough while it shows: a second pair under it would be noise.
        if self.profile == crate::style::Profile::Rev && self.mode_shown == ui.ctx().cumulative_pass_nr() {
            return;
        }
        let (finish, cancel) = (pal().context, pal().error);
        if self.sketch.is_some() || points {
            let tip = msg!("Finish Edit Mode: make what was sketched");
            if mode_chip(ui, Icon::Check, msg!("Finish"), msg!("Finish Sketch"), finish, tip).clicked() {
                if points { self.finish_toposolid_points() } else { self.finish_sketch() }
            }
            let tip = msg!("Cancel Edit Mode: drop what was sketched, keep the model as it was");
            if mode_chip(ui, Icon::Close, msg!("Cancel"), msg!("Cancel Sketch"), cancel, tip).clicked() {
                if points { self.cancel_toposolid_points() } else { self.cancel_sketch() }
            }
        } else if cutting {
            let tip = msg!("Finish Edit Mode: cut the main roof along the sides picked. Enter does the same");
            if mode_chip(ui, Icon::Check, msg!("Finish"), msg!("Finish Dormer Cut"), finish, tip).clicked() {
                self.dormer_cut_finish();
            }
            let tip = msg!("Cancel Edit Mode: drop the picks, leave the roof as it was");
            if mode_chip(ui, Icon::Close, msg!("Cancel"), msg!("Cancel Dormer Cut"), cancel, tip).clicked() {
                self.dormer_cut_cancel();
            }
        } else if aligning {
            let (tip, name) = (crate::align_material::FINISH, msg!("Finish Align Material"));
            if mode_chip(ui, Icon::Check, msg!("Finish"), name, finish, tip).clicked() {
                self.finish_align_material();
            }
            let (tip, name) = (crate::align_material::CANCEL, msg!("Cancel Align Material"));
            if mode_chip(ui, Icon::Close, msg!("Cancel"), name, cancel, tip).clicked() {
                self.cancel_align_material();
            }
        } else if group {
            let tip = msg!("Finish Edit Group: the group's type becomes what it now is");
            if mode_chip(ui, Icon::Check, msg!("Finish"), msg!("Finish Group"), finish, tip).clicked()
                && self.run("finish_group", json!({})).is_some()
            {
                self.selection.clear();
                self.group_pick = None;
            }
            let tip = msg!("Cancel Edit Group: the group and everything else as it was when the edit began");
            if mode_chip(ui, Icon::Close, msg!("Cancel"), msg!("Cancel Group"), cancel, tip).clicked()
                && self.run("cancel_group", json!({})).is_some()
            {
                self.selection.clear();
                self.group_pick = None;
            }
        } else if let Some(edit) = self.railing_hosts {
            let tip = msg!("Finish: stop editing the railing's hosts");
            if mode_chip(ui, Icon::Check, msg!("Finish"), msg!("Finish Hosts"), finish, tip).clicked() {
                self.railing_hosts = None;
                self.selection = vec![edit.railing];
            }
        } else if refs {
            let tip = msg!("Finish: the dimension measures to what is lit");
            if mode_chip(ui, Icon::Check, msg!("Finish"), msg!("Finish References"), finish, tip).clicked() {
                self.commit_dimension_refs();
            }
            let tip = msg!("Cancel: the dimension as it was");
            if mode_chip(ui, Icon::Close, msg!("Cancel"), msg!("Cancel References"), cancel, tip).clicked() {
                self.cancel_dimension_refs();
            }
        } else if sloping
            && mode_chip(ui, Icon::Check, msg!("Finish"), msg!("Finish Slopes"), finish, crate::ceilingslopes::FINISH).clicked()
        {
            self.finish_ceiling_slopes();
        }
        ui.add_space(4.0);
    }

    /// The Options Bar while sketching: a region's line style, and the face Pick Walls takes and its offset, which the
    /// lines picked from walls follow at once.
    pub(crate) fn sketch_options(&mut self, ui: &mut Ui) {
        if self.sketch.is_none() {
            return;
        }
        // Floor from Toposolid: how far over the ground the floor lies. Hardscape: its width and its offset.
        self.surface_options(ui);
        self.hardscape_options(ui);
        self.planting_options(ui);
        // Walls' Outline's own Options Bar, with its DRAW: nothing else is drawn while it is open.
        if self.outline_pending {
            let floor = match self.sketch.as_ref().map(|sk| sk.of) {
                Some(Of::Contour(draft)) => match draft.target {
                    ContourTarget::Floor { level, .. } => Some(level),
                    _ => None,
                },
                _ => None,
            };
            if let Some(level) = floor {
                self.walls_outline_options(ui, level);
            } else {
                self.outline_pending = false;
            }
            return;
        }
        // A soffit's Slope Arrow: its slope, as a floor's slope arrow has.
        if matches!(self.tool, Tool::SlopeArrow(_)) && self.sketching_soffit() {
            let l = ui.label(t("Slope:"));
            ui.add(TextEdit::singleline(&mut self.floor_slope).desired_width(48.0).hint_text("°")).labelled_by(l.id);
            // Degrees, not a rise or a length.
            ui.label("°");
            return;
        }
        // A ceiling's or a shaft's own parameters, and a roof's, are on the Options Bar while the contour is drawn; Finish
        // reads them again.
        let target = self.sketch.as_ref().and_then(|sk| match sk.of {
            Of::Contour(draft) => Some(draft.target),
            _ => None,
        });
        match target {
            Some(ContourTarget::Roof { .. }) => self.roof_sketch_options(ui),
            Some(ContourTarget::Soffit { .. }) => {
                self.show_soffit_height();
                let l = ui.label(t("Height Offset From Level:"));
                let hint = self.session.model.units.name();
                let field = ui.add(TextEdit::singleline(&mut self.soffit_offset).desired_width(84.0).hint_text(hint)).labelled_by(l.id);
                if field.changed() {
                    (self.soffit_typed, self.soffit_eave) = (true, None);
                }
            }
            Some(ContourTarget::Ceiling { .. }) => {
                let l = ui.label(t("Height Offset:"));
                let hint = self.session.model.units.name();
                ui.add(TextEdit::singleline(&mut self.ceiling_height).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
            }
            Some(ContourTarget::Shaft { .. }) => {
                if let Some(level) = self.plan_level() {
                    crate::height_options(ui, &self.session.model, level, &mut self.shaft_top, &mut self.shaft_height, "shaft-top");
                }
            }
            Some(ContourTarget::RevisionCloud { .. }) => self.insulation_options(ui),
            _ => {}
        }
        if self.sketch.as_ref().is_some_and(|sk| sk.styled) {
            let m = &self.session.model;
            let Some(sk) = self.sketch.as_mut() else { return };
            // The region's type is the Type Selector's, in the Properties palette: one place to set it.
            ui.label(t("Line Style:"));
            let invisible = t("<Invisible lines>").to_string();
            let shown = sk.region.1.clone().unwrap_or_else(|| invisible.clone());
            let was = sk.region.1.clone();
            let c = egui::ComboBox::from_id_salt("region-lines").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut sk.region.1, None, &invisible);
                for (n, style) in &m.line_styles {
                    if crate::linestyles::style_row(ui, m, Some(style), sk.region.1.as_ref() == Some(n), n) {
                        sk.region.1 = Some(n.clone());
                    }
                }
            });
            c.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("Line Style")));
            // A style picked restyles the lines picked.
            if sk.region.1 != was {
                let (style, picked) = (sk.region.1.clone(), sk.picked.clone());
                for i in picked {
                    if let Some(line) = sk.lines.get_mut(i) {
                        line.invisible = style.is_none();
                        line.style = style.clone();
                    }
                }
            }
        }
        // A soffit's Pick Walls and Pick Roof Edges: Lock, whether the lines picked come in locked, as Revit's Options Bar has.
        if self.sketching_soffit() && matches!(self.tool, Tool::SketchPick | Tool::SketchPickRoof) {
            ui.checkbox(&mut self.pick_lock, t("Lock"));
        }
        // The lines picked that Pick Walls placed: the options apply to them at once.
        let picked: Vec<usize> =
            self.sketch.as_ref().map(|sk| sk.picked.iter().filter(|i| sk.picks.contains_key(i)).copied().collect()).unwrap_or_default();
        // A shape's Offset is its own; these are the wall's, for Pick Walls and the lines it placed. A soffit's and a roof
        // footprint's stand on the ribbon, as Revit's Set Offset and Create Roof panels (`pick_walls_panels`).
        if (!matches!(self.tool, Tool::SketchPick) && picked.is_empty()) || self.pick_on_ribbon().is_some() {
            return;
        }
        let units = self.session.model.units.name().to_string();
        let (mut core, mut offset) = (self.pick_core, self.pick_offset.clone());
        let checkbox = ui.checkbox(&mut core, t("Extend into wall (to core)"));
        // A roof footprint's is its overhang, as the ribbon's Create Roof panel names it.
        let roof = self.sketching_roof();
        let l = ui.label(t(if roof { "Overhang:" } else { "Offset:" }));
        let edit = TextEdit::singleline(&mut offset).desired_width(70.0).hint_text(&units).id(egui::Id::unique("pick-offset"));
        let field = ui.add(edit).labelled_by(l.id);
        self.pick_core = core;
        let core_changed = checkbox.changed();
        let offset_changed = field.changed();
        if offset_changed {
            self.pick_offset = offset;
        }
        self.pick_options_changed(picked, core_changed, offset_changed);
    }

    /// Whether the sketch is a roof's footprint, new or an existing roof's being edited: its Pick Walls distance is an
    /// overhang.
    pub(crate) fn sketching_roof(&self) -> bool {
        match self.sketch.as_ref().map(|sk| sk.of) {
            Some(Of::Contour(draft)) => matches!(draft.target, ContourTarget::Roof { .. }),
            Some(Of::Edit(id)) => matches!(self.session.model.elements.get(id), Some(Element::Roof(r)) if r.extrusion.is_none()),
            _ => false,
        }
    }

    /// Whether Pick Walls' face and offset stand on the ribbon and not on the Options Bar: a soffit's or a floor's sketch
    /// (false) or a roof footprint's (true) in the look that has a ribbon, as Revit's Set Offset and Create Roof panels.
    pub(crate) fn pick_on_ribbon(&self) -> Option<bool> {
        if self.profile != crate::style::Profile::Rev {
            return None;
        }
        let roof = self.sketching_roof();
        // A floor's boundary has Set Offset too, as Revit's Modify | Create Floor Boundary.
        let floor = match self.sketch.as_ref().map(|sk| sk.of) {
            Some(Of::Contour(draft)) => matches!(draft.target, ContourTarget::Floor { .. }),
            Some(Of::Edit(id)) => matches!(self.session.model.elements.get(id), Some(Element::Floor(_))),
            _ => false,
        };
        if self.sketching_soffit() || floor { Some(false) } else { roof.then_some(true) }
    }

    /// What Pick Walls adds to a sketch's tab, as Revit's: a soffit's or a floor's Set Offset (Extend Into Wall, Offset); a roof footprint's
    /// Slope (Define Slope) and Create Roof (Extend Into Wall, Overhang). The offset or overhang is measured from the wall's
    /// finish face, or from its core's when the line is extended into the wall. Pick Roof Edges adds nothing.
    pub(crate) fn pick_walls_panels(&mut self, ui: &mut Ui) {
        let Some(roof) = self.pick_on_ribbon() else { return };
        let picked: Vec<usize> =
            self.sketch.as_ref().map(|sk| sk.picked.iter().filter(|i| sk.picks.contains_key(i)).copied().collect()).unwrap_or_default();
        if !matches!(self.tool, Tool::SketchPick) && picked.is_empty() {
            return;
        }
        if roof {
            panel(ui, msg!("Slope"), |ui| {
                let tip = msg!("Define Slope: the lines picked next slope the roof up from their walls; off, their edge is a gable's");
                if big_button(ui, Icon::DefineSlope, msg!("Define Slope"), self.pick_slope, tip).clicked() {
                    self.pick_slope = !self.pick_slope;
                    let slopes = self.pick_slope;
                    if let Some(sk) = &mut self.sketch {
                        for i in &picked {
                            if let Some(line) = sk.lines.get_mut(*i) {
                                line.defines_slope = Some(slopes);
                            }
                        }
                    }
                }
            });
        }
        let units = self.session.model.units.name().to_string();
        let (mut core_changed, mut offset_changed) = (false, false);
        panel(ui, if roof { msg!("Create Roof") } else { msg!("Set Offset") }, |ui| {
            let tip = msg!("Extend Into Wall: the line runs on the wall's core face, not its finish face, and the offset is from there");
            if big_button(ui, Icon::ExtendIntoWall, msg!("Extend Into Wall"), self.pick_core, tip).clicked() {
                self.pick_core = !self.pick_core;
                core_changed = true;
            }
            ui.vertical(|ui| {
                ui.add_space(6.0);
                let l = ui.label(t(if roof { msg!("Overhang:") } else { msg!("Offset:") }));
                let mut offset = self.pick_offset.clone();
                let edit = TextEdit::singleline(&mut offset).desired_width(70.0).hint_text(&units).id(egui::Id::unique("pick-offset"));
                if ui.add(edit).labelled_by(l.id).changed() {
                    self.pick_offset = offset;
                    offset_changed = true;
                }
            });
        });
        self.pick_options_changed(picked, core_changed, offset_changed);
    }

    /// Pick Walls' face or offset changed: the lines picked that it placed take them at once.
    fn pick_options_changed(&mut self, picked: Vec<usize>, core_changed: bool, offset_changed: bool) {
        let core = self.pick_core;
        if !(core_changed || offset_changed) {
            return;
        }
        let Some(offset) = (match self.pick_offset.trim() {
            "" => Some(0.0),
            text => self.session.model.units.parse(text),
        }) else {
            self.status =
                Status { text: tf("Offset: a number in {}", &[self.session.model.units.name()]), error: true, folders: Vec::new() };
            return;
        };
        if let Some(sk) = &mut self.sketch {
            for i in picked {
                if let Some(p) = sk.picks.get_mut(&i) {
                    if core_changed {
                        p.face = p.face.with_core(core);
                    }
                    if offset_changed {
                        p.offset = offset;
                    }
                }
            }
        }
        self.status = Status::default();
        self.refit_picks();
    }

    /// Annotate's Region panel: Filled Region, Masking Region, sketched in the plan on screen.
    pub(crate) fn region_panel(&mut self, ui: &mut Ui) {
        panel(ui, msg!("Region"), |ui| {
            for (icon, label, tip, masking) in [
                (
                    Icon::FilledRegion,
                    msg!("Filled Region"),
                    msg!("Filled Region (FR): sketch an area filled with a pattern, in this view"),
                    false,
                ),
                (
                    Icon::MaskingRegion,
                    msg!("Masking Region"),
                    msg!("Masking Region: sketch an area that hides what's under it, in this view"),
                    true,
                ),
            ] {
                let on = matches!(self.sketch.as_ref().map(|s| s.of), Some(Of::Region { masking: m, .. }) if m == masking);
                if big_button(ui, icon, label, on, tip).clicked()
                    && let Some(view) = self.annotation_view()
                {
                    self.start_sketch(Of::Region { view, masking }, Vec::new());
                }
            }
        });
    }

    /// What the status bar says while sketching, or None when not.
    pub(crate) fn sketch_prompt(&self) -> Option<&'static str> {
        self.sketch.as_ref()?;
        Some(match &self.tool {
            Tool::Align(None) => msg!("Pick a highlighted model edge or sketch line as the alignment reference."),
            Tool::Align(Some(_)) => msg!("Pick the highlighted sketch line to move and turn onto the reference; joined ends follow."),
            Tool::Trim(_) if self.drawing.trim.is_none() => msg!("Pick the first sketch line, on the part to keep."),
            Tool::Trim(_) => msg!("Pick the second sketch line, on the part to keep."),
            Tool::TrimTo { .. } if self.drawing.trim.is_none() => msg!("Pick a sketch line as the trim/extend boundary."),
            Tool::TrimTo { .. } => msg!("Pick a sketch line to trim or extend, on the part to keep. Esc clears the boundary."),
            Tool::SketchLine(_) if self.shape() != draw::Shape::Line => return self.shape_prompt(),
            Tool::SketchLine(chain) if chain.is_empty() => "Click where the line starts.",
            Tool::SketchLine(_) if self.editing_roof_profile() => {
                msg!("Click the next profile point. Keep the profile open; Esc stops drawing.")
            }
            Tool::SketchLine(_) => msg!("Click the line's end; the next starts there. The first point again closes the loop; Esc stops."),
            Tool::SketchPick if self.pick_core => {
                msg!("Pick Walls: a boundary line on the wall's core face under the pointer.")
            }
            Tool::SketchPick => msg!("Pick Walls: a boundary line on the wall's finish face under the pointer."),
            // A soffit's own tools say their steps with the other tools' (`BimApp::prompt`).
            Tool::SketchPickRoof | Tool::SlopeArrow(_) => return None,
            Tool::RoofEdge { slopes: true } => msg!("Click a line of the roof's footprint: it raises a slope again."),
            Tool::RoofEdge { slopes: false } => msg!("Click a line of the roof's footprint: it raises no slope."),
            // Move, Copy, Rotate and Mirror on the lines picked, as on a selection.
            Tool::Move(None) | Tool::Copy(None) => msg!("Click a base point to measure from."),
            Tool::Move(Some(_)) => msg!("Click where the base point goes, or type a distance and press Enter. Esc cancels."),
            Tool::Copy(Some(_)) => msg!("Click where the copy's base point goes, or type a distance and press Enter. Esc cancels."),
            Tool::Rotate { place: true, .. } => msg!("Click the centre of rotation."),
            Tool::Rotate { start: None, .. } => msg!("Click the start of the angle, or type an angle and press Enter."),
            Tool::Rotate { start: Some(_), .. } => msg!("Click the end of the angle. Esc cancels."),
            Tool::Mirror { draw: false, .. } => msg!("Pick a straight sketch line, a wall or a grid to mirror the picked lines across."),
            Tool::Mirror { draw: true, start: None } => msg!("Click the start of the mirror axis."),
            Tool::Mirror { draw: true, start: Some(_) } => msg!("Click the end of the mirror axis."),
            Tool::Modify if self.editing_roof_profile() => msg!(
                "Pick a profile line; drag its end grips or edit Along and Height in Properties. Finish applies the open profile; Cancel discards it."
            ),
            Tool::Modify if self.sketch_surface().is_some() => {
                msg!(
                    "Pick sketch lines (a box picks several); drag a picked line's end over its plane to move it; Shift and the middle button orbit; Delete removes them. Finish Edit Mode when every loop is closed."
                )
            }
            _ => {
                msg!(
                    "Pick sketch lines (a box picks several); drag a picked line's end to move it; Delete removes them. Finish Edit Mode when every loop is closed."
                )
            }
        })
    }
}

fn sk_of(sk: &Option<Sketch>) -> Option<Of> {
    sk.as_ref().map(|s| s.of)
}

/// A line as Finish sends it: its curve's fields, and its id when it kept one, so it keeps it.
/// Whether two rings go round the same points, from wherever and whichever way.
fn same_ring(a: &[P2], b: &[P2]) -> bool {
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| p.dist(*q) < 1e-6))
}

pub(crate) fn sent(l: &SketchLine) -> serde_json::Value {
    let mut v = serde_json::to_value(bimcraft_core::curves::Fields::of(&l.curve)).unwrap_or_default();
    if l.id != 0 {
        v["id"] = json!(l.id);
    }
    if let Some(st) = &l.style {
        v["style"] = json!(st);
    }
    if l.invisible {
        v["invisible"] = json!(true);
    }
    if let Some(slope) = l.slope {
        v["slope"] = json!(slope);
    }
    if let Some(defines) = l.defines_slope {
        v["defines_slope"] = json!(defines);
    }
    v
}

impl BimApp {
    /// A small palette over a plan at the middle of the sketch line picked alone, in Modify: what can be done to it, each button
    /// starting its tool as the panels' do (Add Vertex, which no panel offers while sketching, Split, Offset, Trim/Extend).
    pub(crate) fn edge_palette(&mut self, ctx: &egui::Context) {
        if !matches!(self.tool, Tool::Modify) {
            return;
        }
        let Some(sk) = &self.sketch else { return };
        // Only over a plan: Edit Profile and a sketch on the 3D view's work plane have the same tools on the ribbon, and their
        // lines aren't in a plan's axes.
        if matches!(sk.of, crate::sketch::Of::Profile(_)) || self.sketch_face_in(sk.plan).is_some() {
            return;
        }
        let picked: Vec<usize> = sk.picked.iter().copied().collect();
        let [i] = picked[..] else { return };
        let Some(line) = sk.lines.get(i) else { return };
        let at = self.screen(line.middle()) + egui::vec2(12.0, -44.0);
        if !self.view_rect.contains(at) {
            return;
        }
        let mut pick = None;
        let can_flip = sk.picks.contains_key(&i);
        let mut flip = false;
        egui::Area::new(egui::Id::unique("edge-palette")).order(egui::Order::Middle).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(crate::style::pal().surface).show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (icon, label, tool) in [
                        (crate::icons::Icon::AddVertex, bimcraft_i18n::msg!("Add Vertex"), Tool::Vertex { delete: false }),
                        (crate::icons::Icon::Split, bimcraft_i18n::msg!("Split Element"), Tool::Split),
                        (crate::icons::Icon::Offset, bimcraft_i18n::msg!("Offset"), Tool::Offset),
                        (crate::icons::Icon::Trim, bimcraft_i18n::msg!("Trim/Extend to Corner"), Tool::Trim(None)),
                    ] {
                        if crate::icon_button(ui, icon, label).clicked() {
                            pick = Some(tool);
                        }
                    }
                    if can_flip && crate::icon_button(ui, crate::icons::Icon::Flip, bimcraft_i18n::msg!("Flip")).clicked() {
                        flip = true;
                    }
                });
            });
        });
        if flip {
            self.flip_pick(i);
        }
        if let Some(tool) = pick {
            self.set_tool(tool);
        }
    }
}

/// A sketch's Finish or Cancel on the ribbon: its icon alone in its own colour, one over the other, its name in its tooltip.
fn mode_button(ui: &mut Ui, icon: Icon, label: &str, tip: &str, own: Color32) -> egui::Response {
    if let Some(r) = ribbon::handed_over(ui) {
        return r;
    }
    let tip = crate::shortcuts::tip_with_shortcuts(label, t(tip));
    let (rect, r) = ui.allocate_exact_size(egui::vec2(34.0, 29.0), egui::Sense::click());
    let (enabled, name) = (ui.is_enabled(), t(label));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    let (fill, stroke) =
        if r.hovered() { (pal().hover_fill, egui::Stroke::new(1.0, pal().hover)) } else { (Color32::TRANSPARENT, egui::Stroke::NONE) };
    let stroke = if r.has_focus() { crate::style::focus_ring() } else { stroke };
    ui.painter().rect(rect, 6.0, fill, stroke, egui::StrokeKind::Inside);
    crate::icons::paint_inked(ui.painter(), icon, egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0)), own);
    crate::tooltip(r, &tip)
}

/// One of the Options Bar's two mode buttons: an icon and a word in `ink`, framed in it, `named` for a screen reader.
fn mode_chip(ui: &mut Ui, icon: Icon, label: &str, named: &str, ink: egui::Color32, tip: &str) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(t(label).to_string(), font, ink);
    let size = egui::vec2(galley.size().x + 36.0, 22.0);
    let (r, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let named = t(named).to_string();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &named));
    if ui.is_rect_visible(r) {
        let fill = if response.is_pointer_button_down_on() {
            ink.gamma_multiply(0.30)
        } else if response.hovered() || response.has_focus() {
            ink.gamma_multiply(0.18)
        } else {
            ink.gamma_multiply(0.08)
        };
        let stroke = if response.has_focus() { crate::style::focus_ring() } else { egui::Stroke::new(1.0, ink) };
        ui.painter().rect(r, 6.0, fill, stroke, egui::StrokeKind::Inside);
        let cell = egui::Rect::from_center_size(egui::pos2(r.left() + 15.0, r.center().y), egui::vec2(14.0, 14.0));
        crate::icons::paint(ui.painter(), icon, cell, ink);
        ui.painter().galley(egui::pos2(r.left() + 27.0, r.center().y - galley.size().y / 2.0), galley, ink);
    }
    response.on_hover_text(t(tip)).on_hover_cursor(egui::CursorIcon::PointingHand)
}
