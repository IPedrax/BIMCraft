//! F5: sketch mode in the family document, as Revit's Create Extrusion and Create Revolve. Create > Extrusion or Revolve (or
//! Void Forms') sketches on the view's work plane, in a plan or an elevation that sees the plane flat, or in {3D}; Edit
//! Extrusion and Edit Revolve sketch a selected form's lines again. The lines are the project's sketch's (`crate::sketch::Sketch`:
//! its lines, picks, grips, local undo and paint), in the host plane's own axes, drawn with the Draw panel's shapes
//! (`bimcraft_core::draw`); a revolve's Axis Line is one more line, marked. Finish Edit Mode checks them as the core does
//! (`family::sketch::finish_check`), refusing with what to fix and leaving the draft as it was, and on success puts the form
//! in the draft, one step of its history; Cancel Edit Mode leaves the draft as it was. A line kept from the form keeps its id,
//! its GUID and, unmoved, its formulas.
use super::*;
use bimcraft_core::curves::Curve;
use bimcraft_core::draw::{self as shapes, Options, Shape};
use bimcraft_core::family::forms::{self as forms, FormKind, Swept};
use bimcraft_core::family::sketch::{self as fs, FormLine};
use bimcraft_core::family::views::{Staged, Which};
use bimcraft_core::family::{DimKind, DimRef, DimView, Extent, FamilyDimension, Frame, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::sketch::SketchLine;
use egui::Pos2;

use crate::icons::Icon;
use crate::ribbon;
use crate::sketch::{Drag, Of, Sketch};

/// What marks a sketch line as a revolve's Axis Line while it is drawn: never kept, the form's axis line is marked its own way.
pub(crate) const AXIS: &str = "\u{0}axis";

/// The green the family's views draw reference planes and lines in (the core's `render::REFERENCE_PLANE`).
pub(crate) const REFERENCE: Color32 = Color32::from_rgb(70, 140, 90);

/// Revit's green, a revolve's Axis Line.
const AXIS_COLOUR: Color32 = Color32::from_rgb(20, 150, 60);

/// The parts of a form not being sketched (F6: a Blend's base while its top is, a sweep's path while its profile is): grey.
pub(super) const GHOST: Color32 = Color32::from_rgb(140, 140, 150);

/// How near a line, in points, a click picks it.
const REACH: f32 = 8.0;

/// The shapes a form's Draw panel offers, in its order, two rows of seven with Pick Lines last: line to
/// ellipse, then the arcs and the splines.
pub(crate) const GALLERY: [Shape; 13] = [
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
    Shape::Fillet,
    Shape::Spline,
    Shape::FitSpline,
];

/// Which of a form's sketches is on screen (F6): its sketch (an extrusion's or a revolve's profile, a Blend's base, a sweep's
/// path), a Blend's top, a sweep's profile, a Swept Blend's second profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Main = 0,
    Top = 1,
    Profile = 2,
    End = 3,
}

/// A form being sketched: the lines, which form (none, a new one), what it is, the plane it is drawn on and the view it was
/// begun in, its numbers as typed, and the Draw panel's tool and what it has been clicked so far.
pub(crate) struct FormSketch {
    pub(crate) sketch: Sketch,
    /// The form redrawn; none, a new one.
    pub(crate) index: Option<usize>,
    pub(crate) revolve: bool,
    /// What it is (F6): an extrusion, a revolve, a Blend, a Sweep or a Swept Blend.
    pub(crate) kind: FormKind,
    /// Which of its sketches is on screen, in `sketch`; the others' lines wait in `parts`, by [`Part`].
    pub(crate) part: Part,
    pub(crate) parts: [Vec<SketchLine>; 4],
    /// Edit Vertices' Twist, a Blend's or a Swept Blend's.
    pub(crate) twist: i32,
    pub(crate) void: bool,
    pub(crate) host: PlaneRef,
    /// Extrusion Start and End, or a revolve's Start and End Angle, as typed (a number or a formula).
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) material: String,
    /// The Draw panel's shape; none, Modify: a click picks a line, a picked line's end drags.
    pub(crate) tool: Option<Shape>,
    /// Axis Line rather than Boundary Line: what is drawn is the revolve's axis.
    pub(crate) axis_tool: bool,
    /// The points clicked of the shape being drawn, and the last line's end and the way it ran there (Chain, Tangent End Arc).
    pub(crate) points: Vec<P2>,
    /// The numbers typed for the next one.
    pub(crate) typing: super::typed::Typed,
    last: Option<(P2, P2)>,
    /// Fillet Arc's first line.
    fillet: Option<usize>,
    /// The Options Bar: a polygon's sides, a fixed radius (on, typed), and Offset.
    pub(crate) sides: String,
    pub(crate) radius_on: bool,
    pub(crate) radius: String,
    pub(crate) offset: String,
    /// The project's units, which the radius and the offset are typed in: the window's, given each frame.
    units: bimcraft_core::units::Units,
    /// Where the cursor is on the plane, for the preview, snapped.
    pub(crate) hover: Option<P2>,
    /// What the cursor snapped to, for its marker.
    found: Option<bimcraft_core::snap::Found>,
    /// Chain: a line or an arc drawn starts the next where it ends (the Options Bar's, for the session).
    pub(crate) chain: bool,
    /// What the sketch snaps to (`Family::sketch_targets`), and the draft it was found for.
    targets: Option<(u64, fs::Targets)>,
    /// The form's GUID: its own when edited, a new one for a new form, so its lines can be locked before it is made (F7b).
    pub(crate) guid: Guid,
    /// The form's lines as the type previewed showed them when Edit began, each part's (by [`Part`]): a line that comes back
    /// there keeps its formulas.
    shown: [Vec<FormLine>; 4],
    /// Align (F7b): the reference picked first, its line on the plane, and which of the sketch's lines it is, if one.
    pub(crate) align_from: Option<(DimRef, (P2, P2), Option<usize>)>,
    /// Align's padlock, offered until the next click: the lock it adds.
    pub(crate) offer: Option<FamilyDimension>,
    /// Locks added while sketching, and those the form had that were taken off (or dimensions deleted): written at
    /// Finish, dropped by Cancel.
    pub(crate) locks: Vec<FamilyDimension>,
    pub(crate) unlocked: Vec<Guid>,
    /// Dimensions made while sketching, the draft's own as their labels, locks and EQ were changed while sketching,
    /// and the parameters Create Parameter… made for their labels: written at Finish, dropped by Cancel.
    pub(crate) dims: Vec<FamilyDimension>,
    pub(crate) changed: Vec<FamilyDimension>,
    pub(super) params: Vec<ParamText>,
    /// The dimension selected while sketching (its padlocks, its EQ and the Options Bar's Label and Value).
    pub(crate) selected_dim: Option<Guid>,
    /// Lines the sketch's dimensions moved (`drive_sketch`): each line's GUID, where it was drawn before, and where they put
    /// it. One still where they put it is the line as drawn to Finish (its formulas kept, as outside sketch mode a label
    /// leaves the lines as drawn and the solve flexes them); one moved since is the line where it is.
    pub(crate) driven: Vec<(Guid, Curve, Curve)>,
    /// The sketch's own history (Ctrl+Z): the lines of every part with its dimensions, locks, parameters and the lines they
    /// moved, as the last frame saw them, and the steps before.
    seen: Option<Snap>,
    history: Vec<Snap>,
    /// Pick Lines' Lock, on the Options Bar (F10a): a line picked from a reference is locked to it, as Align's padlock locks.
    pub(crate) lock: bool,
    /// Trim/Extend to Corner (TR), on: the first line picked, where it was clicked (the part kept).
    pub(crate) trim: Option<Option<(usize, P2)>>,
    /// A Modify tool on the lines (`modify.rs`): Move, Copy, Rotate, Mirror, Scale, Offset, Trim/Extend Single or
    /// Multiple Elements, Split Element, with what has been clicked on the plane.
    pub(crate) edit: Option<super::modify::Tool>,
    /// Rotate's Angle typed on the Options Bar and Enter pressed, for the next frame of the view to turn the lines by.
    pub(crate) typed: Option<f64>,
    /// The lines and those picked as the Modify tool last left them: changed otherwise (Ctrl+Z, Delete, a pick), what it
    /// clicked is let go, so a boundary or a start that moved or went isn't used.
    pub(crate) edit_seen: Option<(Vec<SketchLine>, std::collections::BTreeSet<usize>)>,
    /// Paste following the pointer: the lines copied, their middle where the pointer is.
    pub(crate) pasting: Option<bimcraft_core::family::clipboard::SketchClip>,
    /// A Sweep's or a Swept Blend's mode inside its mode: Sketch Path or Edit Profile, open; none, the sweep's own
    /// (Modify | Sweep), which draws nothing.
    pub(crate) nested: Option<Nested>,
    /// A fill symbol's rings sketched rather than a form (Annotate > Filled Region, on Ref. Level in a plan): the symbol
    /// they are of, none a new one.
    pub(crate) region: Option<Option<usize>>,
    /// The family's symbolic lines sketched rather than a form (`linework.rs`), on Ref. Level in a plan.
    pub(crate) linework: Option<super::linework::Linework>,
    /// A new annotation region's filled region type (Masking Region's `Masking`; blank, the default), a new component
    /// region's pattern (blank, solid): what Properties picks while it is sketched.
    pub(crate) region_type: String,
    /// The profile families a Sweep takes its profile, and a Swept Blend its two, from (`sweep_profile.rs`), by end; none, the
    /// profile drawn (<By Sketch>), whose lines wait while one is picked.
    pub(crate) profiles: [Option<super::sweep_profile::Picked>; 2],
    /// Those profiles' outlines, as last worked out.
    pub(super) outlines: [Option<super::sweep_profile::Outline>; 2],
    /// Which end Load Profile was asked for.
    pub(super) loading: usize,
    /// The edges a sweep's path follows in place of its lines (`path_edges.rs`).
    pub(crate) follow: super::path_edges::Follow,
    /// The project's profiles copied into the family for it before Finish (Edit Profile): out again unless it uses them.
    pub(super) taken: Vec<String>,
}

/// A Sweep's or a Swept Blend's Sketch Path or Edit Profile, open: the part it draws, its lines as it began (what its
/// own Cancel puts back), and how many steps the sketch's history held then (its Undo goes no further back).
#[derive(Clone)]
pub(crate) struct Nested {
    pub(crate) part: Part,
    before: Snap,
    floor: usize,
}

/// A step of a sketch's own history: what a change while sketching may change, together.
#[derive(Clone, PartialEq)]
struct Snap {
    lines: [Vec<SketchLine>; 4],
    locks: Vec<FamilyDimension>,
    unlocked: Vec<Guid>,
    dims: Vec<FamilyDimension>,
    changed: Vec<FamilyDimension>,
    params: Vec<ParamText>,
    driven: Vec<(Guid, Curve, Curve)>,
    profiles: [Option<super::sweep_profile::Picked>; 2],
    legs: Vec<bimcraft_core::family::route::PathLeg>,
    on_face: Option<bimcraft_core::family::faces::FormFace>,
}

/// The most steps a sketch's history keeps.
const STEPS: usize = 100;

/// What Pick Lines picks: the line, and the reference it lies on, if the view found one, as a lock waiting for the sketch's
/// line (its `refs` the reference alone): what Lock adds.
pub(crate) type Picked = (Curve, Option<FamilyDimension>);

/// What Pick Lines picks in a plan or an elevation: the line in the view's millimetres, and the lock waiting, as [`Picked`].
pub(crate) type PickedInView = ((P2, P2), Option<FamilyDimension>);

/// A padlock shown while a form is sketched (F7b): Align's offer (open), a lock added while sketching, one the form had.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Padlock {
    Offer,
    Added(usize),
    Had(Guid),
}

impl FormSketch {
    /// The lines of part `p`, on screen or waiting.
    pub(crate) fn part_lines(&self, p: Part) -> &[SketchLine] {
        if p == self.part { &self.sketch.lines } else { &self.parts[p as usize] }
    }

    /// Part `p` put on screen, the one there put by (its lines, its own Ctrl+Z gone with it); the tool back to Line.
    pub(crate) fn set_part(&mut self, p: Part) {
        if p == self.part {
            return;
        }
        let now = std::mem::take(&mut self.sketch.lines);
        self.parts[self.part as usize] = now;
        let lines = std::mem::take(&mut self.parts[p as usize]);
        self.sketch = Sketch::of_form(self.sketch.of, lines);
        self.part = p;
        self.points.clear();
        self.last = None;
        self.fillet = None;
        self.align_from = None;
        self.offer = None;
        self.targets = None;
        self.set_tool(Some(Shape::Line), false);
    }

    /// Which end's profile part `p` is: a Sweep's or a Swept Blend's first 0, a Swept Blend's second 1.
    pub(crate) fn end_of(&self, p: Part) -> Option<usize> {
        match p {
            Part::Profile => Some(0),
            Part::End => Some(1),
            Part::Main | Part::Top => None,
        }
    }

    /// Why its path can't be swept along, if it can't: its lines', or the edges' it follows, as last worked out.
    pub(crate) fn path_problem(&self) -> Option<String> {
        let edges = self.follow.follows() || (self.follow.picking && self.part_lines(Part::Main).is_empty());
        let (problem, closed) = match edges {
            true => (self.follow.problem(), self.follow.route().is_some_and(|r| r.closed)),
            false => match self.path() {
                Ok(p) => (None, p.closed),
                Err(e) => (Some(e), false),
            },
        };
        let two_ends = closed && self.kind == FormKind::SweptBlend;
        problem.or_else(|| {
            two_ends
                .then(|| t("it closes, and a swept blend needs two ends, one for each profile: leave a line or an edge out.").to_string())
        })
    }

    /// Whether this is a Sweep's or a Swept Blend's own mode, with no Sketch Path or Edit Profile open: it draws
    /// nothing.
    pub(crate) fn parent(&self) -> bool {
        self.kind.swept() && self.nested.is_none()
    }

    /// What the sketch's history holds of it now.
    fn snap(&self) -> Snap {
        let mut lines = self.parts.clone();
        lines[self.part as usize] = self.sketch.lines.clone();
        Snap {
            lines,
            locks: self.locks.clone(),
            unlocked: self.unlocked.clone(),
            dims: self.dims.clone(),
            changed: self.changed.clone(),
            params: self.params.clone(),
            driven: self.driven.clone(),
            profiles: self.profiles.clone(),
            legs: self.follow.legs.clone(),
            on_face: self.follow.on_face.clone(),
        }
    }

    /// Notes the sketch if it is not as the last frame saw it: the change is a step Ctrl+Z takes back.
    pub(crate) fn track(&mut self) {
        let now = self.snap();
        match self.seen.take() {
            Some(was) if was != now => {
                self.history.push(was);
                if self.history.len() > STEPS {
                    self.history.remove(0);
                    // A nested mode's floor counts from the history's start, which moved on a step.
                    if let Some(n) = self.nested.as_mut() {
                        n.floor = n.floor.saturating_sub(1);
                    }
                }
            }
            _ => {}
        }
        self.seen = Some(now);
    }

    /// Ctrl+Z: the sketch as it was before its last change, its lines (every part's) and its dimensions, locks and
    /// parameters together; false when there's none to take back.
    pub(crate) fn undo(&mut self) -> bool {
        self.track();
        // Inside Sketch Path or Edit Profile, never back past where it began.
        if self.nested.as_ref().is_some_and(|n| self.history.len() <= n.floor) {
            return false;
        }
        let Some(was) = self.history.pop() else { return false };
        self.restore(was);
        true
    }

    /// The sketch put back as `was` holds it: its lines (every part's), dimensions, locks and parameters together.
    fn restore(&mut self, was: Snap) {
        let Snap { mut lines, locks, unlocked, dims, changed, params, driven, profiles, legs, on_face } = was.clone();
        self.sketch.lines = std::mem::take(&mut lines[self.part as usize]);
        self.parts = lines;
        (self.locks, self.unlocked, self.dims, self.changed, self.params, self.driven) = (locks, unlocked, dims, changed, params, driven);
        self.profiles = profiles;
        (self.follow.legs, self.follow.on_face) = (legs, on_face);
        self.seen = Some(was);
        self.sketch.changed();
        self.offer = None;
        self.align_from = None;
        self.selected_dim = None;
    }

    /// Whether it draws a symbol of the family's plan rather than a form: on Ref. Level, with no depth, lock or dimension.
    pub(crate) fn symbolic(&self) -> bool {
        self.region.is_some() || self.linework.is_some()
    }

    /// The path (a sweep's sketch) as drawn, chained, its numbers as they are.
    pub(crate) fn path(&self) -> Result<forms::Path, String> {
        let lines = fs::lines_of(self.part_lines(Part::Main));
        forms::path(&lines, &mut |e| match e {
            Expr::Number(x) => Ok(*x),
            Expr::Formula(f) => Err(f.clone()),
        })
    }

    /// What the contextual tab is called: Revit's words for the form and the part on screen.
    pub(crate) fn title(&self) -> &'static str {
        match self.region {
            Some(None) => return msg!("Create Filled Region Boundary"),
            Some(Some(_)) => return "Edit Boundary",
            None => {}
        }
        if self.linework.is_some() {
            return msg!("Modify | Symbolic Lines");
        }
        // A profile's outline, edited as its twin's one form: Revit's tab for drawing a profile's lines.
        if self.guid == bimcraft_core::family::PROFILE_SKETCH {
            return msg!("Modify | Place Lines");
        }
        match (self.kind, self.part, self.void) {
            (FormKind::Extrusion | FormKind::Revolve, _, _) => self.sketch.title(),
            (FormKind::Sweep, ..) if self.parent() => msg!("Modify | Sweep"),
            (FormKind::SweptBlend, ..) if self.parent() => msg!("Modify | Swept Blend"),
            (FormKind::Blend, Part::Top, false) => msg!("Modify | Create Blend Top Boundary"),
            (FormKind::Blend, Part::Top, true) => msg!("Modify | Create Void Blend Top Boundary"),
            (FormKind::Blend, _, false) => msg!("Modify | Create Blend Base Boundary"),
            (FormKind::Blend, _, true) => msg!("Modify | Create Void Blend Base Boundary"),
            (FormKind::Sweep, Part::Main, _) if self.follow.picking => msg!("Modify | Sweep > Pick Edges"),
            (FormKind::SweptBlend, Part::Main, _) if self.follow.picking => msg!("Modify | Swept Blend > Pick Edges"),
            (FormKind::Sweep, Part::Main, _) => msg!("Modify | Sweep > Sketch Path"),
            (FormKind::Sweep, _, _) => msg!("Modify | Sweep > Edit Profile"),
            (FormKind::SweptBlend, Part::Main, _) => msg!("Modify | Swept Blend > Sketch Path"),
            (FormKind::SweptBlend, Part::End, _) => msg!("Modify | Swept Blend > Edit Profile 2"),
            (FormKind::SweptBlend, _, _) => msg!("Modify | Swept Blend > Edit Profile 1"),
            // Never sketched: written in the code window.
            (FormKind::Code, ..) => msg!("Modify | Model by Code"),
        }
    }

    /// What the cursor snaps to now, if anything.
    #[cfg(test)]
    pub(crate) fn snapped(&self) -> Option<bimcraft_core::snap::Found> {
        self.found.filter(|f| f.kind != bimcraft_core::snap::Kind::Free)
    }

    /// The lines of the profile: all but the axis.
    fn boundary(&self) -> Vec<SketchLine> {
        self.sketch.lines.iter().filter(|l| !is_axis(l)).cloned().collect()
    }

    /// The Axis Line's ends.
    fn axis(&self) -> Option<[P2; 2]> {
        self.sketch.lines.iter().find(|l| is_axis(l)).map(|l| [l.start(), l.end()])
    }

    /// Line `l` as drawn: where it was before the sketch's dimensions moved it, while it is still where they put it,
    /// unless `kept` says it is to be taken where it is.
    pub(crate) fn undriven(&self, l: &SketchLine, kept: &[Guid]) -> SketchLine {
        let driven = self.driven.iter().find(|(g, _, to)| *g == l.guid && !l.guid.is_nil() && super::sketch_dims::same(&l.curve, to));
        match driven.filter(|_| !kept.contains(&l.guid)) {
            Some((_, before, _)) => SketchLine { curve: before.clone(), ..l.clone() },
            None => l.clone(),
        }
    }

    /// The Options Bar's settings, as the Draw panel's shapes take them.
    /// The radius and the offset in the project's `units` from here on, what they were in the others' written over.
    fn follow(&mut self, units: bimcraft_core::units::Units) {
        if units == self.units {
            return;
        }
        for text in [&mut self.radius, &mut self.offset] {
            if let Some(mm) = self.units.parse(text) {
                *text = units.field(mm);
            }
        }
        self.units = units;
    }

    pub(crate) fn options(&self) -> Options {
        let number = |s: &str| self.units.parse(s);
        Options {
            sides: self.sides.trim().parse::<usize>().unwrap_or(6).clamp(3, shapes::MAX_SIDES),
            radius: self.radius_on.then(|| number(&self.radius)).flatten().filter(|r| *r > 0.0),
            offset: number(&self.offset).unwrap_or(0.0),
        }
    }

    /// What the shape being drawn would make with the cursor at `cursor`.
    fn preview(&self, cursor: P2) -> Vec<Curve> {
        match self.tool {
            Some(Shape::Fillet | Shape::PickLines) | None => Vec::new(),
            Some(shape) if self.points.is_empty() && shape.clicks(&self.options()) > 1 => Vec::new(),
            Some(shape) => shapes::preview(shape, &self.points, cursor, &self.options(), self.last.map(|l| l.1)),
        }
    }

    /// Curves drawn: the Axis Line (its first straight line) or lines of the profile, a polyline cut into its pieces. The
    /// next chained line starts at the last one's end.
    fn add(&mut self, curves: Vec<Curve>) {
        if self.axis_tool {
            if let Some(c) = curves.into_iter().find(|c| c.kind() == "line") {
                // The axis drawn again is the same line (its id and GUID), so what measures to it still does.
                let was = self.sketch.lines.iter().find(|l| is_axis(l)).map(|l| (l.id, l.guid)).filter(|(_, g)| !g.is_nil());
                let (id, guid) = was.unwrap_or((0, Guid::new()));
                self.sketch.lines.retain(|l| !is_axis(l));
                self.sketch.lines.push(SketchLine { style: Some(AXIS.into()), id, guid, ..SketchLine::from(c) });
                self.sketch.changed();
            }
            return;
        }
        for c in curves {
            for piece in bimcraft_core::curves::explode(&c) {
                let end = piece.end();
                let way = piece.tangent(piece.domain().1);
                // A GUID of its own as it is drawn, so a dimension can name it while sketching.
                self.sketch.add(SketchLine { guid: Guid::new(), ..SketchLine::from(piece) });
                self.last = Some((end, way));
            }
        }
    }

    /// A click at `p` on the plane: the next point of the shape (made once it has its points), or with Modify a line picked;
    /// `pick` is what Pick Lines finds there. What went wrong, if anything.
    pub(super) fn click(&mut self, p: P2, reach: f64, shift: bool, pick: &dyn Fn() -> Result<Picked, String>) -> Option<String> {
        // Trim/Extend to Corner: two lines, each on the part to keep.
        if let Some(first) = self.trim {
            let Some(i) = self.sketch.line_at(p, reach) else {
                return Some(t("Pick a line of the sketch, on the part to keep.").to_string());
            };
            match first {
                None => self.trim = Some(Some((i, p))),
                Some((a, keep)) if a != i => {
                    self.trim = Some(None);
                    let (Some(la), Some(lb)) = (self.sketch.lines.get(a), self.sketch.lines.get(i)) else { return None };
                    match shapes::corner(&la.curve, keep, &lb.curve, p) {
                        Some((ca, cb)) => {
                            self.sketch.lines[a].curve = ca;
                            self.sketch.lines[i].curve = cb;
                            self.sketch.changed();
                        }
                        None => return Some(t("These lines don't meet: pick two that would, on the parts to keep.").to_string()),
                    }
                }
                Some(_) => {}
            }
            return None;
        }
        match self.tool {
            None => {
                match self.sketch.line_at(p, reach) {
                    Some(i) if shift => {
                        if !self.sketch.picked.remove(&i) {
                            self.sketch.picked.insert(i);
                        }
                    }
                    Some(i) => self.sketch.picked = [i].into(),
                    None => self.sketch.picked.clear(),
                }
                None
            }
            Some(Shape::PickLines) => match pick() {
                Ok((c, lock)) => {
                    let by = self.options().offset;
                    let n = self.sketch.lines.len();
                    self.add(vec![shapes::pick(&c, p, by).unwrap_or(c)]);
                    // Lock (F10a): the line picked locked to the reference it lies on, as Align's padlock locks it.
                    if self.lock
                        && by == 0.0
                        && let Some(mut d) = lock
                        && self.sketch.lines.len() == n + 1
                    {
                        let l = &mut self.sketch.lines[n];
                        if l.guid.is_nil() {
                            l.guid = Guid::new();
                        }
                        d.refs.push(DimRef::Sketch(self.guid, l.guid));
                        self.locks.push(d);
                    }
                    None
                }
                Err(e) => Some(e),
            },
            Some(Shape::Fillet) => {
                let i = self.sketch.line_at(p, reach)?;
                match self.fillet.take() {
                    None => {
                        self.fillet = Some(i);
                        None
                    }
                    Some(first) if first != i => {
                        let radius = self.options().radius.unwrap_or(100.0);
                        let (Some(a), Some(b)) = (self.sketch.lines.get(first), self.sketch.lines.get(i)) else { return None };
                        match shapes::fillet_lines(&a.curve, &b.curve, radius) {
                            Some((la, arc, lb)) => {
                                let (ka, kb) = (a.clone(), b.clone());
                                self.sketch.lines[first] = SketchLine { curve: la, ..ka };
                                self.sketch.lines[i] = SketchLine { curve: lb, ..kb };
                                self.sketch.add(SketchLine { guid: Guid::new(), ..SketchLine::from(arc) });
                                None
                            }
                            None => Some(t("These lines can't be rounded: pick two straight lines that meet.").to_string()),
                        }
                    }
                    Some(_) => None,
                }
            }
            // A spline takes points until Enter, a double click or Finish Edit Mode; back on its first point, it closes.
            Some(shape) if shape.open_ended() => {
                let again = |q: Option<&P2>| q.is_some_and(|q| q.dist(p) <= bimcraft_core::model::TOL);
                if again(self.points.last()) {
                    return None;
                }
                let closes = self.points.len() >= 3 && again(self.points.first());
                self.points.push(p);
                if closes {
                    self.finish_curve();
                }
                None
            }
            Some(shape) => {
                self.points.push(p);
                let o = self.options();
                if let Some(made) = shapes::make(shape, &self.points, &o, self.last.map(|l| l.1)) {
                    self.add(made);
                    self.points.clear();
                    // Chained: the next starts where this one ended.
                    if self.chain && shape.chains() && !self.axis_tool && o.offset == 0.0 {
                        self.points.extend(self.last.map(|l| l.0));
                    }
                } else if self.points.len() >= shape.clicks(&o).max(1) {
                    self.points.clear();
                }
                None
            }
        }
    }

    /// Whether a spline being drawn has points enough to be made: what Enter and a double click do.
    pub(crate) fn curve_ready(&self) -> bool {
        self.tool.is_some_and(Shape::open_ended) && self.points.len() >= 2
    }

    /// The spline of the points clicked made a line of the sketch. False when none is ready.
    pub(crate) fn finish_curve(&mut self) -> bool {
        let Some(shape) = self.tool.filter(|_| self.curve_ready()) else { return false };
        let points = std::mem::take(&mut self.points);
        self.add(shapes::make(shape, &points, &self.options(), None).unwrap_or_default());
        true
    }

    /// Escape: the shape's points let go, then the tool (Modify).
    pub(crate) fn escape(&mut self) {
        self.offer = None;
        if self.align_from.take().is_some() {
            return;
        }
        if let Some(first) = self.trim {
            self.trim = first.map(|_| None);
            return;
        }
        if let Some(tool) = self.edit {
            self.edit = tool.back();
            return;
        }
        if !self.points.is_empty() || self.fillet.is_some() {
            self.points.clear();
            self.fillet = None;
        } else {
            self.tool = None;
        }
    }

    /// Delete: the lines picked taken away.
    pub(crate) fn delete_picked(&mut self) {
        let picked = std::mem::take(&mut self.sketch.picked);
        let mut i = 0;
        self.sketch.lines.retain(|_| {
            i += 1;
            !picked.contains(&(i - 1))
        });
        self.sketch.changed();
    }

    /// The shape picked in the Draw panel, or Axis Line's.
    pub(crate) fn set_tool(&mut self, tool: Option<Shape>, axis: bool) {
        self.tool = tool;
        self.axis_tool = axis;
        self.points.clear();
        self.fillet = None;
        self.trim = None;
        self.edit = None;
        self.pasting = None;
    }

    /// Trim/Extend to Corner (TR) on: the next two lines picked meet at a corner.
    pub(crate) fn trim_tool(&mut self) {
        self.set_tool(None, false);
        self.trim = Some(None);
    }

    /// The lines over the view: the profile's in sketch magenta (picked, wrong as the project's are), the Axis Line green and
    /// dashed, the shape being drawn to the cursor; `at` puts a point of the plane on screen.
    fn paint(&self, p: &egui::Painter, at: &dyn Fn(P2) -> Option<Pos2>, hovered: Option<usize>) {
        let shown = |q: P2| at(q).unwrap_or(Pos2::new(f32::NAN, f32::NAN));
        let cursor = match self.sketch.drag {
            Some(Drag::Grip(_)) => self.hover,
            _ => None,
        };
        let lit: Vec<usize> = self.fillet.into_iter().chain(self.trim.flatten().map(|(i, _)| i)).collect();
        // A line picked says its length where its name would be.
        let named = hovered.filter(|i| !self.sketch.picked.contains(i));
        self.sketch.paint(p, shown, named, cursor, &lit, &[]);
        for l in self.sketch.lines.iter().filter(|l| is_axis(l)) {
            let pts: Vec<Pos2> = l.points().into_iter().filter_map(at).collect();
            if let [a, b] = pts.as_slice() {
                p.extend(egui::Shape::dashed_line(&[*a, *b], Stroke::new(2.5, AXIS_COLOUR), 10.0, 5.0));
            }
        }
        if let Some(c) = self.hover {
            for curve in self.preview(c) {
                let pts: Vec<Pos2> = curve.points().into_iter().filter_map(at).collect();
                let colour = if self.axis_tool { AXIS_COLOUR } else { crate::style::canvas_pal().accent };
                p.add(egui::Shape::line(pts, Stroke::new(1.5, colour)));
            }
        }
    }
}

/// What Pick Lines says of a line picked that runs square to the work plane.
fn square_to_plane() -> String {
    t("That runs square to the work plane: it has no line on it to pick.").to_string()
}

/// Where Chain is kept for the session: on, unless the Options Bar turned it off.
const CHAIN: &str = "family-sketch-chain";

/// Chain, as the Options Bar last left it this session.
pub(crate) fn chain(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(UiId::unique(CHAIN))).unwrap_or(true)
}

/// Where Pick Lines' Lock is kept for the session: off, unless the Options Bar turned it on (as Revit's starts).
const LOCK: &str = "family-sketch-lock";

/// Pick Lines' Lock, as the Options Bar last left it this session.
pub(crate) fn lock(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(UiId::unique(LOCK))).unwrap_or(false)
}

/// Whether a line drawn is the Axis Line.
fn is_axis(l: &SketchLine) -> bool {
    l.style.as_deref() == Some(AXIS)
}

/// The way view `which` looks.
pub(crate) fn looking(which: Which) -> [f64; 3] {
    match which {
        Which::Plan => [0.0, 0.0, -1.0],
        Which::Ceiling => [0.0, 0.0, 1.0],
        Which::Elevation(side) => {
            let l = side.looking();
            [l.0, l.1, 0.0]
        }
    }
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether view `which` sees plane `f` flat: its normal along the way the view looks (`Which::faces`, which Go To View's
/// list is made by too).
pub(crate) fn flat(which: Which, f: &Frame) -> bool {
    which.faces(f.z)
}

/// Whether view `which` sees plane `f` edge-on: its normal square to the way the view looks.
pub(crate) fn edge_on(which: Which, f: &Frame) -> bool {
    dot3(looking(which), f.z).abs() < 1e-6
}

/// The point of plane `f`, in its own axes, that point `q` of view `which` shows: the view's point taken along the way it
/// looks onto the plane. None where the view sees the plane edge-on.
pub(crate) fn on_plane(st: &Staged, which: Which, f: &Frame, q: P2) -> Option<P2> {
    let p = st.from_view(which, q);
    let d = looking(which);
    let facing = dot3(d, f.z);
    if facing.abs() < 1e-9 {
        return None;
    }
    let t = dot3(std::array::from_fn(|i| f.origin[i] - p[i]), f.z) / facing;
    let p: [f64; 3] = std::array::from_fn(|i| p[i] + d[i] * t - f.origin[i]);
    Some(P2(dot3(p, f.x), dot3(p, f.y)))
}

/// Where point `h` of plane `f` (its own axes) shows in view `which`, in the view's millimetres.
pub(crate) fn in_view(st: &Staged, which: Which, f: &Frame, h: P2) -> P2 {
    st.to_view(which, f.point(h, 0.0))
}

/// A typed number or formula's worth for `values`, for the core's evaluation: unread, said.
pub(super) fn reader(values: &BTreeMap<String, Val>) -> impl FnMut(&Expr) -> Result<f64, String> + '_ {
    move |e: &Expr| crate::adaptive_editor::worth(e, values).ok_or_else(|| tf("{} can't be worked out", &[&expr_text(e)]))
}

fn sketch_align_edge(lines: &[SketchLine], p: P2, reach: f64, skip: Option<usize>) -> Option<(usize, (P2, P2))> {
    lines
        .iter()
        .enumerate()
        .filter(|(i, l)| Some(*i) != skip && !is_axis(l))
        .filter_map(|(i, l)| match &l.curve {
            Curve::Poly { points, arcs, closed: false } if points.len() == 2 && arcs.iter().all(|a| *a == 0.0) => {
                let d = bimcraft_core::geom::dist_to_segment(p, points[0], points[1]);
                (d <= reach).then_some((d, i, (points[0], points[1])))
            }
            _ => None,
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i, line)| (i, line))
}

impl FamilyEditor {
    /// Whether a form is being sketched.
    pub(crate) fn sketching(&self) -> bool {
        self.sketch.is_some()
    }

    /// What the contextual tab is called while a form is sketched.
    pub(crate) fn sketch_title(&self) -> Option<&'static str> {
        self.sketch.as_ref().map(|s| s.title())
    }

    /// The frame of the plane being sketched on: the host's; a Blend's top's, at its Second End; a sweep's profile plane,
    /// square to its path where it is shown (F6).
    pub(crate) fn sketch_frame(&self) -> Option<Frame> {
        let s = self.sketch.as_ref()?;
        self.part_frame(s, s.part)
    }

    /// The frame part `p` of sketch `s` is drawn on; none where it has no plane yet (a profile of a path that doesn't chain).
    pub(crate) fn part_frame(&self, s: &FormSketch, p: Part) -> Option<Frame> {
        let host = self.plane_set().frame(&s.host).ok()?;
        match p {
            Part::Main => Some(host),
            Part::Top => {
                let to = crate::adaptive_editor::worth(&text_expr(&s.to), &self.values())?;
                Some(Frame { origin: std::array::from_fn(|k| host.origin[k] + host.z[k] * to), ..host })
            }
            // Its path following edges, its own planes there.
            Part::Profile | Part::End if s.follow.follows() => s.follow.frame(s.kind, p == Part::End),
            Part::Profile | Part::End => {
                let path = s.path().ok()?;
                let n = path.points.len();
                let (at, way) = match (s.kind, p) {
                    (FormKind::SweptBlend, Part::End) => (path.points[n - 1], path.end_way),
                    (FormKind::SweptBlend, _) => (path.points[0], (path.points[1] - path.points[0]).unit()),
                    _ => (path.at, path.way),
                };
                Some(forms::profile_frame(&host, at, way))
            }
        }
    }

    /// The planes a sweep's profiles are drawn on: a Sweep's, a Swept Blend's two; none while the path doesn't chain.
    pub(crate) fn profile_planes(&self) -> Vec<Frame> {
        let Some(s) = self.sketch.as_ref().filter(|s| s.kind.swept()) else { return Vec::new() };
        let parts: &[Part] = if s.kind == FormKind::Sweep { &[Part::Profile] } else { &[Part::Profile, Part::End] };
        parts.iter().filter_map(|p| self.part_frame(s, *p)).collect()
    }

    /// Sketch Path, Edit Profile, Profile 1 or Profile 2: part `p` of the sweep opened in a mode of its own, in the view
    /// shown where it sees the part's plane flat ({3D} sees any), else Go To View is asked, listing the views that do. A
    /// profile is refused while the path doesn't chain, saying why.
    pub(crate) fn enter_part(&mut self, p: Part, pick: bool) -> Result<(), String> {
        self.refresh_path();
        let Some(s) = self.sketch.as_ref() else { return Ok(()) };
        if matches!(p, Part::Profile | Part::End)
            && let Some(e) = s.path_problem()
        {
            return Err(tf("Sketch the path first: {}", &[&e]));
        }
        let host = s.host;
        let frame = self.part_frame(s, p);
        if let (Some(which), Some(f)) = (self.views.shown, frame)
            && !flat(which, &f)
        {
            let mut views: Vec<Option<Which>> = bimcraft_core::family::views::flat_views(f.z).into_iter().map(Some).collect();
            if views.is_empty() {
                views.push(None);
            }
            let then = super::work_plane::Then::Part(p, pick);
            self.views.go_to = Some(super::work_plane::GoTo { plane: host, views, chosen: 0, then });
            return Ok(());
        }
        self.open_part(p, pick);
        Ok(())
    }

    /// Part `p` of the sweep put on screen in its own mode, in the view shown: drawing with Line, or Pick Lines (`pick`).
    pub(super) fn open_part(&mut self, p: Part, pick: bool) {
        let Some(s) = self.sketch.as_mut() else { return };
        s.track();
        s.set_part(p);
        s.set_tool(Some(if pick { Shape::PickLines } else { Shape::Line }), false);
        s.selected_dim = None;
        s.nested = Some(Nested { part: p, before: s.snap(), floor: s.history.len() });
        if p == Part::Main {
            // Drawn afresh in place of the edges it followed, which Cancel puts back.
            s.follow.let_go();
        }
        self.views.dimensioning = None;
        self.views.witnessing = None;
        self.views.aligning = None;
    }

    /// Finish Edit Mode in Sketch Path or Edit Profile: the path checked to chain (a Swept Blend's, with two
    /// ends), a profile to close into loops; then back to the sweep's own mode. Refused, saying why, the lines at fault red.
    fn finish_nested(&mut self, units: bimcraft_core::units::Units) -> Result<(), String> {
        let Some(s) = self.sketch.as_mut() else { return Ok(()) };
        check_part(s, s.part, units)?;
        s.nested = None;
        s.follow.picking = false;
        s.set_tool(None, false);
        s.sketch.picked.clear();
        Ok(())
    }

    /// Cancel Edit Mode: in Sketch Path or Edit Profile, its lines as it began and back to the sweep's own mode;
    /// else the whole sketch dropped.
    pub(crate) fn cancel_edit_mode(&mut self) {
        if let Some(s) = self.sketch.as_mut()
            && let Some(n) = s.nested.take()
        {
            // All it changed, its dimensions, locks and parameters too, as it began.
            s.restore(n.before);
            s.follow.picking = false;
            s.history.truncate(n.floor);
            s.set_tool(None, false);
            s.sketch.picked.clear();
            self.views.aligning = None;
            self.views.dimensioning = None;
            self.views.witnessing = None;
            return;
        }
        self.cancel_form_sketch();
    }

    /// The lines of the parts not on screen, each as polylines on its own plane: drawn grey under the one being sketched.
    pub(crate) fn other_parts(&self) -> Vec<(Frame, Vec<Vec<P2>>)> {
        let Some(s) = self.sketch.as_ref() else { return Vec::new() };
        let mut out = Vec::new();
        for p in [Part::Main, Part::Top, Part::Profile, Part::End] {
            // A profile drawn waits unseen while a profile family is picked in its place.
            if p == s.part || s.parts[p as usize].is_empty() || s.end_of(p).is_some_and(|e| s.profiles[e].is_some()) {
                continue;
            }
            if let Some(f) = self.part_frame(s, p) {
                out.push((f, s.parts[p as usize].iter().map(|l| l.curve.points()).collect()));
            }
        }
        out
    }

    /// Create > Extrusion, Blend, Revolve, Sweep or Swept Blend (`kind`), solid or void: sketch mode on the view's work
    /// plane, unless a plan or an elevation shows it edge-on or askew; then Go To View is asked (the Work Plane dialog's,
    /// `editor/work_plane.rs`), offering the views that show it flat and {3D}, and the sketch begins in the one opened.
    pub(crate) fn create_form(&mut self, kind: FormKind, void: bool) {
        self.last_tool = None;
        if self.adaptive.is_some() {
            return;
        }
        // Model by Code is written, not sketched: it needs no work plane.
        if kind == FormKind::Code {
            self.new_code(void);
            return;
        }
        let host = self.views.work_plane();
        if self.plane_set().frame(&host).is_err() {
            return;
        }
        self.on_work_plane(host, super::work_plane::Then::Create { kind, void });
    }

    /// Edit Extrusion, Edit Revolve, Edit Blend, Edit Sweep or Edit Swept Blend on form `i`: its lines worked out for the
    /// type previewed, each keeping its id and GUID, sketched again where it is, in the view shown if it sees the form's plane
    /// flat, else in {3D}.
    pub(crate) fn edit_form_sketch(&mut self, i: usize) -> Result<(), String> {
        let f = self.forms.get(i).ok_or_else(|| t("the form is gone").to_string())?.form()?;
        if !f.mesh.is_empty() {
            return Err(t("A mesh from a file has no sketch to edit.").to_string());
        }
        // Its code is what it is made of: Edit opens the code window.
        if !f.code.is_empty() {
            self.open_code(i);
            return Ok(());
        }
        let values = self.values();
        // As the type previewed flexes it (F7b): where its locks and labels put its lines.
        let flexed = self.family()?.flexed(&values).ok().and_then(|x| x.forms.get(i).cloned()).unwrap_or_else(|| f.clone());
        let none = Swept::default();
        let sweep = flexed.sweep.as_ref().unwrap_or(&none);
        let shown = [flexed.sketch.clone(), flexed.top.clone(), sweep.profile.clone(), sweep.end.clone()];
        let mut num = reader(&values);
        let mut parts: [Vec<SketchLine>; 4] = Default::default();
        for (k, group) in shown.iter().enumerate() {
            for l in group {
                let mut drawn = l.curve(&mut num)?;
                if l.axis {
                    drawn.style = Some(AXIS.into());
                }
                parts[k].push(drawn);
            }
        }
        let frame = self.plane_set().frame(&f.host)?;
        if let Some(which) = self.views.shown
            && !flat(which, &frame)
        {
            self.views.show(None);
        }
        let ft = &self.forms[i];
        let (from, to, material) = (ft.from.clone(), ft.to.clone(), ft.material.clone());
        let main = std::mem::take(&mut parts[0]);
        self.start_form_sketch(Some(i), f.kind(), f.void, f.host, main);
        if let Some(s) = self.sketch.as_mut() {
            (s.from, s.to, s.material) = (from, to, material);
            s.shown = shown;
            s.twist = f.twist;
            if let Some(w) = f.sweep.as_ref() {
                s.profiles =
                    [&w.family, &w.end_family].map(|u| u.clone().map(|used| super::sweep_profile::Picked { used, from_project: None }));
                (s.follow.legs, s.follow.on_face) = (w.path.clone(), w.on_face.clone());
            }
            // Its sketch is on screen; its top and profiles wait.
            for (slot, lines) in s.parts.iter_mut().zip(parts).skip(1) {
                *slot = lines;
            }
        }
        Ok(())
    }

    /// Sketch mode on: `lines` to begin with (its sketch: a profile, a Blend's base, a sweep's path), drawing with Line (a
    /// revolve with no axis yet, with Axis Line); one there already opens in Modify, its lines to be picked.
    pub(super) fn start_form_sketch(&mut self, index: Option<usize>, kind: FormKind, void: bool, host: PlaneRef, lines: Vec<SketchLine>) {
        let edit = index.is_some();
        let revolve = kind == FormKind::Revolve;
        // A Modify tool of the views put down: the sketch has its own.
        self.views.modify = None;
        self.views.pasting = None;
        self.views.measuring = None;
        let (from, to) = match kind {
            FormKind::Revolve => ("0", "360"),
            FormKind::Sweep | FormKind::SweptBlend | FormKind::Code => ("0", "0"),
            // A round length in the project's own units.
            FormKind::Blend if crate::length::units().imperial() => ("0", "914.4"),
            FormKind::Blend => ("0", "1000"),
            FormKind::Extrusion if crate::length::units().imperial() => ("0", "304.8"),
            FormKind::Extrusion => ("0", "250"),
        };
        let had = index.and_then(|i| self.forms.get(i)).and_then(|ft| ft.form().ok()).map(|f| f.guid).filter(|g| !g.is_nil());
        // A new form's GUID made now: a new one, not the nil one `Default` is.
        let guid = match had {
            Some(g) => g,
            None => Guid::new(),
        };
        self.sketch = Some(Box::new(FormSketch {
            sketch: Sketch::of_form(Of::Form { revolve, void, edit }, lines),
            index,
            revolve,
            kind,
            part: Part::Main,
            parts: Default::default(),
            twist: 0,
            void,
            host,
            from: from.into(),
            to: to.into(),
            material: String::new(),
            // A sweep's own mode draws nothing: Sketch Path opens the path's.
            tool: (!kind.swept() && !edit).then_some(Shape::Line),
            axis_tool: false,
            points: Vec::new(),
            typing: Default::default(),
            last: None,
            fillet: None,
            sides: "6".into(),
            radius_on: false,
            radius: "100".into(),
            offset: "0".into(),
            units: Default::default(),
            hover: None,
            found: None,
            chain: true,
            targets: None,
            guid,
            shown: Default::default(),
            align_from: None,
            offer: None,
            locks: Vec::new(),
            unlocked: Vec::new(),
            dims: Vec::new(),
            changed: Vec::new(),
            params: Vec::new(),
            selected_dim: None,
            driven: Vec::new(),
            seen: None,
            history: Vec::new(),
            lock: false,
            trim: None,
            edit: None,
            typed: None,
            edit_seen: None,
            pasting: None,
            nested: None,
            region: None,
            linework: None,
            region_type: String::new(),
            profiles: Default::default(),
            outlines: Default::default(),
            loading: 0,
            follow: Default::default(),
            taken: Vec::new(),
        }));
        self.let_everything_go();
        self.views.drawing = None;
        self.views.picking = None;
    }

    /// Part `p` of the form being sketched put on screen (Edit Top, Edit Base, Sketch Path, Edit Profile): refused for a
    /// profile while the path doesn't chain, saying why. A view that doesn't see its plane flat gives way to one that does,
    /// else to {3D}.
    pub(crate) fn show_part(&mut self, p: Part) -> Result<(), String> {
        self.refresh_path();
        let Some(s) = self.sketch.as_ref() else { return Ok(()) };
        if matches!(p, Part::Profile | Part::End)
            && let Some(e) = s.path_problem()
        {
            return Err(tf("Sketch the path first: {}", &[&e]));
        }
        if let Some(s) = self.sketch.as_mut() {
            s.set_part(p);
            s.selected_dim = None;
        }
        self.views.dimensioning = None;
        self.views.witnessing = None;
        if let Some(frame) = self.sketch_frame()
            && self.views.shown.is_some_and(|w| !flat(w, &frame))
        {
            let to = Which::ALL.into_iter().find(|w| flat(*w, &frame));
            self.views.show(to);
        }
        Ok(())
    }

    /// Cancel Edit Mode: the lines dropped, and the dimensions, locks and parameters made, changed or taken off while
    /// sketching; the draft as it was.
    pub(crate) fn cancel_form_sketch(&mut self) {
        if self.sketch.as_ref().is_some_and(|s| s.linework.is_some()) {
            self.cancel_linework();
        }
        // The form it was of, selected again; or the region symbol.
        let taken = self.sketch.as_mut().map(|s| std::mem::take(&mut s.taken)).unwrap_or_default();
        match self.sketch.take().map(|s| (s.index, s.region)) {
            Some((_, Some(Some(i)))) => self.select_symbol(i),
            Some((Some(i), None)) => self.select_only_form(i),
            _ => {}
        }
        self.drop_taken(&taken);
        self.views.aligning = None;
        self.views.dimensioning = None;
        self.views.witnessing = None;
    }

    /// Finish Edit Mode: the lines checked as the core checks a sketch, and the form they make built with the family; then
    /// put in the draft (a new one last, an edited one where it was, keeping its id and GUID) and selected. Refused, saying
    /// what to fix (the lines it is about shown in red, the part they are in put on screen), the draft left as it was.
    pub(crate) fn finish_form_sketch(&mut self, units: bimcraft_core::units::Units) -> Result<(), String> {
        // A spline still being drawn is finished with it.
        if let Some(s) = self.sketch.as_mut() {
            s.finish_curve();
        }
        self.refresh_path();
        let Some(s) = self.sketch.as_mut() else { return Ok(()) };
        // Every line a GUID of its own (F7b), so a lock or a dimension can name it: one drawn new gets a new one.
        for l in s.sketch.lines.iter_mut().chain(s.parts.iter_mut().flatten()).filter(|l| l.guid.is_nil()) {
            l.guid = Guid::new();
        }
        if s.nested.is_some() {
            return self.finish_nested(units);
        }
        if s.linework.is_some() {
            return self.finish_linework();
        }
        if let Some(symbol) = s.region {
            return self.finish_region(symbol, units);
        }
        if s.kind != FormKind::Extrusion && s.kind != FormKind::Revolve {
            return self.finish_f6(units);
        }
        let boundary = s.boundary();
        let axis = s.axis();
        if let Err(why) = fs::finish_check(&boundary, axis, s.revolve) {
            let text = match why {
                fs::Finish::Problems(problems) => {
                    // The lines it is about, by their places among all the sketch's lines.
                    let all: Vec<usize> = (0..s.sketch.lines.len()).filter(|i| !is_axis(&s.sketch.lines[*i])).collect();
                    s.sketch.wrong = problems.iter().flat_map(|p| p.lines()).filter_map(|i| all.get(i).copied()).collect();
                    crate::sketch::friendly(&problems, &boundary, units)
                }
                fs::Finish::NoAxis => t("A revolve needs an axis line: draw one with Axis Line.").to_string(),
                fs::Finish::CrossesAxis => t("The profile crosses the axis line: draw it to one side of the axis.").to_string(),
            };
            return Err(text);
        }
        let (index, form, before) = self.sketched_form()?;
        self.commit_form(index, form, &before)
    }

    /// A new Filled Region or Masking Region, or an existing region's Edit Boundary: sketch mode on Ref. Level, in the plan (shown,
    /// unless a plan is), drawing with Line; the symbol's loops, as the type previewed works them out, to begin with. Finish
    /// makes the loops the region's.
    pub(crate) fn region_sketch(&mut self, index: Option<usize>, fill_type: &str) -> Result<(), String> {
        self.last_tool = None;
        if self.adaptive.is_some() {
            return Ok(());
        }
        let mut lines = Vec::new();
        if let Some(i) = index {
            let fill = self
                .symbols
                .get(i)
                .filter(|y| y.part == super::Part::Fill)
                .ok_or_else(|| t("That symbol is no longer there.").to_string())?;
            // Its lines as the type previewed reads them, each keeping its id and GUID, arcs and circles as drawn.
            let values = self.values();
            let mut n = reader(&values);
            for l in &fill.fill {
                lines.push(l.curve(&mut n)?);
            }
        }
        if !matches!(self.views.shown, Some(Which::Plan | Which::Ceiling)) {
            self.views.show(Some(Which::Plan));
        }
        self.start_form_sketch(None, FormKind::Extrusion, false, PlaneRef::Plane(bimcraft_core::family::REF_LEVEL), lines);
        if let Some(s) = self.sketch.as_mut() {
            s.region = Some(index);
            s.region_type = if let Some(y) = index.and_then(|i| self.symbols.get(i)) {
                y.fill_type.clone()
            } else if fill_type.is_empty() && !self.category.is_paper() {
                bimcraft_core::fills::SOLID_BLACK.to_string()
            } else {
                fill_type.to_string()
            };
        }
        Ok(())
    }

    /// Finish Edit Mode for a region symbol: the lines checked as a drafting filled region's sketch is (closed loops that
    /// don't cross, holes and islands as they nest, by the project's `sketch::solve`), then kept as its sketch, each line with
    /// its id and GUID, an arc and a circle as drawn; a line that came back to where the type showed it keeps its formulas.
    /// A new region symbol last, selected, or the one edited keeping all else it has (its pattern, colour, Visible and the rest).
    fn finish_region(&mut self, index: Option<usize>, units: bimcraft_core::units::Units) -> Result<(), String> {
        let Some(s) = self.sketch.as_mut() else { return Ok(()) };
        let lines = s.boundary();
        if let Err(problems) = bimcraft_core::sketch::solve(&lines) {
            s.sketch.wrong = problems.iter().flat_map(|p| p.lines()).collect();
            return Err(crate::sketch::friendly(&problems, &lines, units));
        }
        if lines.len() > fs::MAX_SKETCH {
            return Err(tf("A filled region takes up to {} lines: draw fewer.", &[&fs::MAX_SKETCH.to_string()]));
        }
        let drawn = fs::lines_of(&lines);
        let old = index.and_then(|i| self.symbols.get(i)).filter(|y| y.part == super::Part::Fill).map(|y| y.fill.clone());
        let values = self.values();
        let kept = match &old {
            Some(old) => fs::kept(old, old, drawn, &mut reader(&values)),
            None => drawn,
        };
        let Some(s) = self.sketch.as_mut() else { return Ok(()) };
        let fill_type = std::mem::take(&mut s.region_type);
        self.sketch = None;
        match index.filter(|i| *i < self.symbols.len()) {
            Some(i) => {
                let y = &mut self.symbols[i];
                (y.part, y.fill) = (super::Part::Fill, kept);
                if y.fill_type != fill_type {
                    y.fill_type = fill_type;
                    y.pattern.clear();
                }
                self.select_symbol(i);
            }
            None => {
                self.symbols.push(SymbolText { fill: kept, fill_type, ..SymbolText::blank(super::Part::Fill) });
                self.select_symbol(self.symbols.len() - 1);
            }
        }
        Ok(())
    }

    /// Finish Edit Mode for a Blend, a Sweep or a Swept Blend (F6): each part checked (a Blend's base and top, a sweep's path
    /// as one chain and its profiles closed), then the form made of them all.
    fn finish_f6(&mut self, units: bimcraft_core::units::Units) -> Result<(), String> {
        // A Sweep of a profile family (`sweep.family`) has no profile lines of its own to check: the family is its profile.
        let Some(s) = self.sketch.as_mut() else { return Ok(()) };
        let kind = s.kind;
        let parts: Vec<Part> = match kind {
            FormKind::Blend => vec![Part::Main, Part::Top],
            FormKind::Sweep => vec![Part::Main, Part::Profile],
            _ => vec![Part::Main, Part::Profile, Part::End],
        };
        let parts: Vec<Part> = parts.into_iter().filter(|p| s.end_of(*p).is_none_or(|e| s.profiles[e].is_none())).collect();
        for &p in &parts {
            if let Err(e) = check_part(s, p, units) {
                // A sweep's part at fault opened in its own mode, in a view that sees it flat (Go To View where the view shown
                // doesn't): never left on a plane the view sees edge-on. A Blend's put on screen.
                if kind.swept() {
                    let _ = self.enter_part(p, false);
                } else {
                    s.set_part(p);
                }
                return Err(e);
            }
        }
        let (index, form, before) = self.sketched_form()?;
        self.commit_form(index, form, &before)
    }

    /// The form the sketch makes as it is now, unchecked (what Finish puts in the draft once the lines pass its checks): its
    /// place (none, a new one), the form, and the form it was (a default one for a new form). A line kept from the form
    /// keeps its id, its GUID and, where it came back to where it was shown, its formulas.
    pub(crate) fn sketched_form(&self) -> Result<(Option<usize>, Form, Form), String> {
        // A line the dimensions moved is written as it was drawn (its formulas kept) where the constraints, solved with it so,
        // put it where it is; one they no longer do (a label taken off, a value typed) is written where it is.
        let mut kept: Vec<Guid> = Vec::new();
        let Some(s) = self.sketch.as_ref() else { return self.sketched_form_with(&kept) };
        for _ in 0..4 {
            let (index, form, before) = self.sketched_form_with(&kept)?;
            let mut stale: Vec<Guid> = Vec::new();
            if s.driven.iter().any(|(g, ..)| !kept.contains(g)) {
                let f = self.family_with_form(index, form.clone())?;
                let values = self.sketch_values(&f);
                let flexed = f.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| f.clone());
                let mut num = reader(&values);
                let now = flexed.forms.iter().find(|x| x.guid == form.guid);
                for (g, _, to) in s.driven.iter().filter(|(g, ..)| !kept.contains(g)) {
                    let here = now.and_then(|x| x.plane_lines().find(|l| l.guid == *g)).and_then(|l| l.curve(&mut num).ok());
                    let current = s
                        .sketch
                        .lines
                        .iter()
                        .chain(s.parts.iter().flatten())
                        .any(|l| l.guid == *g && super::sketch_dims::same(&l.curve, to));
                    if current && !here.is_some_and(|h| super::sketch_dims::same(&h.curve, to)) {
                        stale.push(*g);
                    }
                }
            }
            if stale.is_empty() {
                return Ok((index, form, before));
            }
            kept.extend(stale);
        }
        let all: Vec<Guid> = s.driven.iter().map(|(g, ..)| *g).collect();
        self.sketched_form_with(&all)
    }

    /// [`FamilyEditor::sketched_form`], the lines `kept` taken where they are, the others the dimensions moved as drawn.
    pub(super) fn sketched_form_with(&self, kept: &[Guid]) -> Result<(Option<usize>, Form, Form), String> {
        let values = self.values();
        let s = self.sketch.as_ref().ok_or_else(|| t("Nothing is being sketched.").to_string())?;
        let before = match s.index.and_then(|i| self.forms.get(i)) {
            Some(ft) => ft.form()?,
            None => Form::default(),
        };
        let mut num = reader(&values);
        let material = s.material.trim().to_string();
        let mut form = if matches!(s.kind, FormKind::Extrusion | FormKind::Revolve) {
            let boundary: Vec<SketchLine> = s.boundary().iter().map(|l| s.undriven(l, kept)).collect();
            let mut lines = fs::lines_of(&boundary);
            let axis = s.sketch.lines.iter().find(|l| is_axis(l)).map(|l| s.undriven(l, kept)).map(|l| [l.start(), l.end()]);
            if s.revolve
                && let Some([a, b]) = axis
            {
                let n = |x: f64| Expr::Number(x);
                // The sketch's axis line's GUID, which its dimensions name; the form's where it has none.
                let was = before.axis_line();
                let axis_guid = s.sketch.lines.iter().find(|l| is_axis(l)).map(|l| l.guid).filter(|g| !g.is_nil());
                let guid = axis_guid.or(was.map(|l| l.guid)).unwrap_or_default();
                lines.push(FormLine {
                    id: was.filter(|l| l.guid == guid).map_or(0, |l| l.id),
                    guid,
                    axis: true,
                    ..FormLine::line([n(a.0), n(a.1)], [n(b.0), n(b.1)])
                });
            }
            let lines = fs::kept(&before.sketch, &s.shown[0], lines, &mut num);
            let mut form = Form { host: s.host, from: text_expr(&s.from), to: text_expr(&s.to), void: s.void, material, ..before.clone() };
            form.sketch = lines;
            form
        } else {
            let kind = s.kind;
            let drawn: Vec<Vec<FormLine>> = [Part::Main, Part::Top, Part::Profile, Part::End]
                .iter()
                .map(|p| fs::lines_of(&s.part_lines(*p).iter().map(|l| s.undriven(l, kept)).collect::<Vec<_>>()))
                .collect();
            let none = Swept::default();
            let was = before.sweep.as_ref().unwrap_or(&none);
            let mut keep = |old: &[FormLine], k: usize| fs::kept(old, &s.shown[k], drawn[k].clone(), &mut num);
            // A path that follows edges has no lines of its own.
            let sketch = if kind.swept() && s.follow.follows() { Vec::new() } else { keep(&before.sketch, 0) };
            let top = if kind == FormKind::Blend { keep(&before.top, 1) } else { Vec::new() };
            // A profile family's sweep has no lines of its own: those drawn before it was picked go.
            let blends = kind == FormKind::SweptBlend;
            let [family, end_family] = [0, 1].map(|e| s.profiles[e].as_ref().filter(|_| e == 0 || blends).map(|p| p.used.clone()));
            // Other Face puts a swept blend's two in each other's place.
            let both: Vec<FormLine> = was.profile.iter().chain(&was.end).cloned().collect();
            let shown: Vec<FormLine> = s.shown[2].iter().chain(&s.shown[3]).cloned().collect();
            let mut keep = |k: usize| fs::kept(&both, &shown, drawn[k].clone(), &mut num);
            let sweep = kind.swept().then(|| Swept {
                profile: if family.is_some() { Vec::new() } else { keep(2) },
                end: if blends && end_family.is_none() { keep(3) } else { Vec::new() },
                family,
                end_family,
                path: s.follow.legs.clone(),
                on_face: s.follow.on_face.clone(),
            });
            let (from, to) =
                if kind == FormKind::Blend { (text_expr(&s.from), text_expr(&s.to)) } else { (Expr::Number(0.0), Expr::Number(0.0)) };
            Form {
                host: s.host,
                from,
                to,
                void: s.void,
                material,
                sketch,
                top,
                sweep,
                twist: if matches!(kind, FormKind::Blend | FormKind::SweptBlend) { s.twist } else { 0 },
                ..before.clone()
            }
        };
        if form.guid.is_nil() {
            form.guid = s.guid;
        }
        Ok((s.index, form, before))
    }

    /// Form `form` (made by Finish from `before`, the one at `index`, or a new one) put in the draft with the dimensions made,
    /// changed and taken off while sketching (Align's locks among them) and the parameters made for their labels: built
    /// with each type first, a fault of it or a constraint a type can't hold refusing it, the draft as it was.
    fn commit_form(&mut self, index: Option<usize>, form: Form, before: &Form) -> Result<(), String> {
        let Some(s) = self.sketch.as_ref() else { return Ok(()) };
        let made_params = s.params.clone();
        // Its dimensions: those added while sketching, less those taken off, and none to a line that is gone.
        let mut gone = Family { dimensions: self.sketch_dimensions(), forms: vec![form.clone()], ..Family::default() };
        gone.forget_lines_gone(std::slice::from_ref(before));
        let dims = gone.dimensions;
        let made = FormText { tag: index.and_then(|i| self.forms.get(i)).map_or(0, |f| f.tag), ..FormText::of(&form) };
        let made = if made.tag == 0 { FormText::of(&form) } else { made };
        // Built with the family, as the draft would be: refused, the draft untouched.
        let mut forms = self.forms.clone();
        let at = match index {
            Some(i) if i < forms.len() => {
                forms[i] = made;
                i
            }
            _ => {
                forms.push(made);
                forms.len() - 1
            }
        };
        let kept = std::mem::replace(&mut self.forms, forms);
        let kept_dims = std::mem::replace(&mut self.dimensions, dims);
        let kept_params = self.params.len();
        self.params.extend(made_params);
        // The project's profile picked for it, copied in with it.
        let (kept_nested, picked) = (self.nested.clone(), self.sketch.as_ref().map(|s| s.profiles.clone()));
        let taken = self.take_picked();
        // Each type built with it: what is wrong with this form refuses it (another form's fault is the draft's, as before);
        // so do constraints a type can't hold with it.
        let built = taken.and_then(|()| self.family()).and_then(|f| {
            let mine = format!("form {}:", at + 1);
            for name in f.types.keys() {
                let values = f.values(name, &BTreeMap::new())?;
                if let Err(e) = f.solve(&values) {
                    return Err(format!("{name}: {e}"));
                }
                if let Err(e) = f.pieces(&values)
                    && e.contains(&mine)
                {
                    return Err(e);
                }
            }
            Ok(())
        });
        if let Err(e) = built {
            self.forms = kept;
            self.dimensions = kept_dims;
            self.params.truncate(kept_params);
            self.nested = kept_nested;
            if let Some((s, picked)) = self.sketch.as_mut().zip(picked) {
                s.profiles = picked;
            }
            return Err(e);
        }
        self.views.aligning = None;
        self.views.dimensioning = None;
        self.views.witnessing = None;
        let taken = self.sketch.take().map(|s| s.taken).unwrap_or_default();
        self.drop_taken(&taken);
        self.select_only_form(at);
        Ok(())
    }

    /// Ctrl+Z while sketching: the sketch's own last change taken back.
    pub(crate) fn undo_sketch(&mut self) {
        if let Some(s) = self.sketch.as_mut() {
            s.points.clear();
            s.undo();
        }
        self.prune_selected_dim();
    }

    /// A form's sketch in a plan or an elevation: the lines over the picture, and the clicks and drags that draw them.
    /// `pick_view` is what a click there picks of the view's planes and forms' edges (in the view's millimetres).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sketch_in_view(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        st: &Staged,
        which: Which,
        view: &bimcraft_core::render::View,
        pane: Rect,
        pick_view: &dyn Fn(Pos2) -> Option<PickedInView>,
    ) -> Option<String> {
        let frame = self.sketch_frame()?;
        let screen = |q: P2| {
            let (x, y) = view.px(in_view(st, which, &frame, q));
            Some(pane.min + vec2(x, y))
        };
        // Pick Edges: the edge under the pointer lit, a click takes it, and nothing is drawn.
        let eye = looking(which);
        let shown = |p: [f64; 3]| {
            let (x, y) = view.px(st.to_view(which, p));
            Some((pane.min + vec2(x, y), -dot3(eye, p)))
        };
        if self.path_edges_in_view(response, painter, &shown) {
            return None;
        }
        let seen_flat = flat(which, &frame);
        let at = |p: Pos2| on_plane(st, which, &frame, view.mm((p.x - pane.min.x, p.y - pane.min.y))).filter(|_| seen_flat);
        let reach = f64::from(REACH) / view.scale.max(1e-9);
        for (f, polys) in self.other_parts() {
            for poly in polys {
                let pts: Vec<Pos2> = poly
                    .iter()
                    .map(|q| {
                        let (x, y) = view.px(in_view(st, which, &f, *q));
                        pane.min + vec2(x, y)
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, Stroke::new(1.5, GHOST)));
            }
        }
        let picked = self.picked_outlines();
        for (e, f) in self.profile_planes().into_iter().enumerate() {
            let at = |q: P2| {
                let (x, y) = view.px(in_view(st, which, &f, q));
                Some(pane.min + vec2(x, y))
            };
            match &picked[e.min(1)] {
                Some(shape) => paint_picked(painter, &at, shape),
                None => mark_profile_plane(painter, &at, view.scale),
            }
        }
        let pick = |p: Pos2| -> Result<Picked, String> {
            let missed = || t("Pick a reference plane, a reference line or a form's edge in the view.").to_string();
            let ((a, b), lock) = pick_view(p).ok_or_else(missed)?;
            let (a, b) = (on_plane(st, which, &frame, a).ok_or_else(missed)?, on_plane(st, which, &frame, b).ok_or_else(missed)?);
            if a.dist(b) > 1.0 { Ok((Curve::line(a, b), lock)) } else { Err(square_to_plane()) }
        };
        self.sketch_input(ui, response, painter, &screen, &at, reach, &pick, seen_flat)
    }

    /// A form's sketch in {3D}: the lines on its plane, drawn over the picture taken through `cam` (stretched over `pane`), and
    /// the clicks that draw them on the plane where the pointer shows it.
    pub(crate) fn sketch_in_3d(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        cam: &bimcraft_core::view3d::Camera,
        size: [u32; 2],
        pane: Rect,
    ) -> Option<String> {
        let frame = self.sketch_frame()?;
        let (sx, sy) = (pane.width() / size[0].max(1) as f32, pane.height() / size[1].max(1) as f32);
        let screen = |q: P2| {
            let (x, y, _) = cam.project(frame.point(q, 0.0));
            (x.is_finite() && y.is_finite()).then(|| pane.min + vec2(x as f32 * sx, y as f32 * sy))
        };
        let at = |p: Pos2| {
            let px = (f64::from((p.x - pane.min.x) / sx), f64::from((p.y - pane.min.y) / sy));
            let q = cam.on(px, frame.origin, frame.z)?;
            let d: [f64; 3] = std::array::from_fn(|i| q[i] - frame.origin[i]);
            Some(P2(dot3(d, frame.x), dot3(d, frame.y)))
        };
        // How far a few points reach on the plane, about where the pointer is.
        let reach = response
            .hover_pos()
            .and_then(|p| Some(at(p)?.dist(at(p + vec2(REACH, 0.0))?)))
            .filter(|r| r.is_finite() && *r > 0.0)
            .unwrap_or(10.0);
        // Pick Lines: the edge of another form, a reference line or the line a reference plane was drawn as, where it shows
        // nearest the click, seen square on to the plane.
        let values = self.values();
        // Pick Edges: the edge under the pointer lit, a click takes it, and nothing is drawn.
        let near = |p: [f64; 3]| {
            let (x, y, z) = cam.project(p);
            (x.is_finite() && y.is_finite()).then(|| (pane.min + vec2(x as f32 * sx, y as f32 * sy), z))
        };
        if self.path_edges_in_view(response, painter, &near) {
            return None;
        }
        // Asked for by a click alone.
        let edges = match response.clicked() {
            true => self.family().map(|f| f.edges_3d(&values, self.sketch.as_ref().and_then(|s| s.index))).unwrap_or_default(),
            false => Vec::new(),
        };
        let shown = |p: [f64; 3]| {
            let (x, y, _) = cam.project(p);
            (x.is_finite() && y.is_finite())
                .then(|| P2(f64::from(pane.min.x) + x * f64::from(sx), f64::from(pane.min.y) + y * f64::from(sy)))
        };
        for (f, polys) in self.other_parts() {
            for poly in polys {
                let pts: Vec<Pos2> =
                    poly.iter().filter_map(|q| shown(f.point(*q, 0.0))).map(|q| Pos2::new(q.0 as f32, q.1 as f32)).collect();
                painter.add(egui::Shape::line(pts, Stroke::new(1.5, GHOST)));
            }
        }
        // A sweep's profile planes marked, about a few points across, as the view is scaled where they are.
        let picked = self.picked_outlines();
        for (e, f) in self.profile_planes().into_iter().enumerate() {
            let at = |q: P2| shown(f.point(q, 0.0)).map(|p| Pos2::new(p.0 as f32, p.1 as f32));
            let scale = at(P2(0.0, 0.0)).zip(at(P2(100.0, 0.0))).map_or(0.1, |(a, b)| f64::from(a.distance(b)) / 100.0);
            match &picked[e.min(1)] {
                Some(shape) => paint_picked(painter, &at, shape),
                None => mark_profile_plane(painter, &at, scale),
            }
        }
        // The reference lines and planes, drawn over the picture while sketching, so they can be seen and picked.
        let family = self.family().ok();
        for (a, b, plane) in family.iter().flat_map(|f| {
            f.lines.iter().map(|l| (l.start, l.end, false)).chain(f.planes.iter().filter(|p| !p.datum()).map(|p| (p.start, p.end, true)))
        }) {
            if let (Some(p), Some(q)) = (shown(a), shown(b)) {
                let ends = [Pos2::new(p.0 as f32, p.1 as f32), Pos2::new(q.0 as f32, q.1 as f32)];
                let stroke = Stroke::new(1.5, REFERENCE);
                if plane {
                    painter.extend(egui::Shape::dashed_line(&ends, stroke, 8.0, 4.0));
                } else {
                    painter.line_segment(ends, stroke);
                }
            }
        }
        let pick = |p: Pos2| -> Result<Picked, String> {
            let at = P2(f64::from(p.x), f64::from(p.y));
            let near = edges
                .iter()
                .filter_map(|e| Some((bimcraft_core::geom::dist_to_segment(at, shown(e.0)?, shown(e.1)?), *e)))
                .filter(|(d, _)| *d <= f64::from(REACH))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let (_, edge) = near.ok_or_else(|| t("Pick a reference plane, a reference line or a form's edge in the view.").to_string())?;
            let (a, b) = fs::on_plane(&frame, edge).map_err(|_| square_to_plane())?;
            Ok((Curve::line(a, b), None))
        };
        let on = response.hover_pos().is_some_and(|p| at(p).is_some());
        self.sketch_input(ui, response, painter, &screen, &at, reach, &pick, on || response.hover_pos().is_none())
    }

    /// What a view does with a form's sketch, however it puts the plane on screen (`screen`) and finds the plane's point under
    /// the pointer (`at`): the lines painted, a click a point of the shape (or a pick, or Modify's), a picked line's end
    /// dragged. `usable`: the view sees the plane, so it can be drawn on.
    #[allow(clippy::too_many_arguments)]
    fn sketch_input(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        screen: &dyn Fn(P2) -> Option<Pos2>,
        at: &dyn Fn(Pos2) -> Option<P2>,
        reach: f64,
        pick: &dyn Fn(Pos2) -> Result<Picked, String>,
        usable: bool,
    ) -> Option<String> {
        // What it snaps to, found again when the draft changes.
        let key = {
            let mut h = DefaultHasher::new();
            self.family().ok().map(|f| serde_json::to_string(&f).unwrap_or_default()).hash(&mut h);
            (self.picked, self.sketch.as_ref().map(|s| (format!("{:?}", s.host), s.index))).hash(&mut h);
            h.finish()
        };
        if self.sketch.as_ref().is_some_and(|s| s.targets.as_ref().is_none_or(|t| t.0 != key)) {
            let values = self.values();
            let (host, index) = self.sketch.as_ref().map(|s| (s.host, s.index)).unwrap_or_default();
            let targets = self.family().map(|f| f.sketch_targets(&values, &host, index)).unwrap_or_default();
            if let Some(s) = self.sketch.as_mut() {
                s.targets = Some((key, targets));
            }
        }
        let aligning = self.views.aligning.is_some();
        let snaps = self.active_snaps();
        let step = self.snap_to_coordinates.then_some(self.snap_step);
        let shift = ui.input(|i| i.modifiers.shift);
        let options = self.views.modify_options.clone();
        let mut moved: Vec<Guid> = Vec::new();
        let mut split: Option<(Guid, Guid)> = None;
        let s = self.sketch.as_mut()?;
        // A sweep's own mode draws nothing: its lines shown, no click taken.
        if s.parent() {
            (s.hover, s.found) = (None, None);
            s.paint(painter, screen, None);
            return None;
        }
        // Only a line or a chained arc's endpoint follows Ortho. Shape construction points (a rectangle's opposite
        // corner, a radius, an arc's third point) must remain free.
        let square = shift && s.tool.is_some_and(|shape| shape.chains()) && s.points.len() == 1;
        s.chain = chain(ui.ctx());
        s.lock = lock(ui.ctx());
        // The pointer snapped, as a project's view snaps it, while a shape is drawn or a line's end dragged.
        let snapping = matches!(s.tool, Some(shape) if !matches!(shape, Shape::Fillet | Shape::PickLines))
            || s.sketch.drag.is_some()
            || super::modify::snaps_points(s.edit)
            || s.pasting.is_some();
        let snap = |s: &FormSketch, raw: P2| -> bimcraft_core::snap::Found {
            // Its own lines, and the plan's symbols where it lies on a level.
            let mut own: Vec<Curve> = s.sketch.lines.iter().map(|l| l.curve.clone()).collect();
            let (traces, segments, anchors) =
                s.targets.as_ref().map(|(_, t)| (t.traces.as_slice(), t.segments.as_slice(), t.anchors.as_slice())).unwrap_or_default();
            own.extend(s.targets.iter().flat_map(|(_, t)| t.curves.iter().cloned()));
            let reach = bimcraft_core::snap::Reach { point: reach, line: reach };
            let found = bimcraft_core::snap::among_points(traces, segments, &own, anchors, raw, reach, &s.points, square, &snaps);
            super::views::family_found(found, raw, step)
        };
        let found = response.hover_pos().and_then(at).filter(|_| snapping).map(|raw| snap(s, raw));
        let hover = found.map(|f| f.at).or_else(|| response.hover_pos().and_then(at));
        // What is typed for the shape being drawn decides the point; the pointer, the rest of it.
        let hover = hover.map(|p| if s.types_numbers() { s.typed_point(p, options.units) } else { p });
        s.hover = hover;
        s.found = found.filter(|f| hover == Some(f.at));
        let hovered = hover.filter(|_| s.tool.is_none()).and_then(|p| s.sketch.line_at(p, reach));
        // A Modify tool's clicks let go where the lines or the picks changed since it last saw them.
        if s.edit.is_some() && s.edit_seen.as_ref().is_some_and(|(lines, picked)| *lines != s.sketch.lines || *picked != s.sketch.picked) {
            s.edit = s.edit.map(|t| t.fresh());
        }
        let mut problem = None;
        // Paste following the pointer: where the click puts the lines' middle.
        let mut paste_at: Option<P2> = None;
        // A picked line's end, dragged with Modify: the lines joined there follow it.
        if !aligning
            && s.tool.is_none()
            && s.edit.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin()).and_then(at)
            && let Some(g) = s.sketch.grip_at(p, reach)
        {
            s.sketch.drag = Some(Drag::Grip(g));
        }
        // A drag from nothing with Modify: a selection box, as the project's sketch has (`Sketch::in_screen_box`), solid left
        // to right for the lines wholly inside, dashed right to left for those it touches; Shift or Ctrl adds to the pick.
        else if !aligning
            && s.tool.is_none()
            && s.edit.is_none()
            && s.pasting.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            s.sketch.drag = Some(Drag::Box((o.x, o.y)));
        }
        let now = ui.input(|i| i.pointer.latest_pos());
        if let (Some(Drag::Box(from)), Some(now)) = (s.sketch.drag, now) {
            let from = Pos2::new(from.0, from.1);
            if response.drag_stopped() {
                let mods = crate::canvas::click_modifiers(ui);
                let add = mods.shift || mods.ctrl || mods.command;
                if !add {
                    s.sketch.picked.clear();
                }
                if super::select_box::still(from, now) {
                    // Let go where it began: the click it was.
                    s.sketch.picked.extend(at(from).and_then(|p| s.sketch.line_at(p, reach)));
                } else {
                    let found = s.sketch.in_screen_box(screen, from, now);
                    s.sketch.picked.extend(found);
                }
            } else if !super::select_box::still(from, now) {
                let o = response.rect.min;
                painter.extend(crate::canvas::box_shapes(response.rect, (from.x - o.x, from.y - o.y), (now.x - o.x, now.y - o.y)));
            }
        }
        if response.drag_stopped() {
            if let (Some(Drag::Grip(from)), Some(to)) = (s.sketch.drag, hover) {
                s.sketch.move_end(from, to);
                self.snap_once = None;
            }
            s.sketch.drag = None;
        } else if !response.dragged() && matches!(s.sketch.drag, Some(Drag::Box(_))) {
            // A box whose drag the view lost (the pointer left it, a key took it) is no box.
            s.sketch.drag = None;
        }
        if !aligning
            && response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let point = at(pos).map(|raw| if snapping { snap(s, raw).at } else { raw });
            if snapping && point.is_some() {
                self.snap_once = None;
            }
            match point {
                Some(p) if s.pasting.is_some() => paste_at = Some(p),
                Some(p) if s.edit.is_some() => {
                    // A Modify tool: on the lines picked, or the line clicked.
                    let tool = s.edit?;
                    let raw = at(pos).unwrap_or(p);
                    let target = if super::modify::snaps_points(Some(tool)) { p } else { raw };
                    let done = super::modify::sketch_click(s, tool, target, reach, &options, &snaps, &|| pick(pos), shift);
                    problem = done.said;
                    moved = done.moved;
                    split = done.split;
                }
                Some(p) => {
                    let shift = ui.input(|i| i.modifiers.shift);
                    let p = if s.types_numbers() { s.typed_point(p, options.units) } else { p };
                    problem = s.click(p, reach, shift, &|| pick(pos));
                    if response.double_clicked() {
                        s.finish_curve();
                    }
                    s.numbers_spent();
                }
                None if !usable => {
                    problem = Some(t("The view sees the work plane edge-on: sketch in a view that sees it flat, or in {3D}.").to_string())
                }
                None => {}
            }
        }
        // Rotate's Angle typed on the Options Bar.
        if let Some(a) = s.typed.take() {
            let done = super::modify::sketch_typed(s, a, options.rotate_copy);
            problem = problem.or(done.said);
            moved.extend(done.moved);
        }
        s.edit_seen = s.edit.map(|_| (s.sketch.lines.clone(), s.sketch.picked.clone()));
        s.sketch.track();
        s.track();
        s.paint(painter, screen, hovered);
        super::modify::paint_sketch_tool(s, painter, screen, &options, shift, &snaps);
        // The numbers of the shape being drawn beside the pointer; the length of the line picked, at its middle.
        let picked = s.picked_length().and_then(|(i, mm)| {
            let l = s.sketch.lines.get(i)?;
            Some(((l.start() + l.end()) * 0.5, options.units.with_unit(mm)))
        });
        let said = s.hover.and_then(|h| Some((h, s.reading(h, options.units)?))).or(picked);
        if let Some((at, text)) = said
            && let Some(at) = screen(at)
        {
            crate::canvas::tag(painter, at + egui::vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, text);
        }
        // Which way the picked line's Length moves it.
        for (at, out) in s.length_arrows() {
            if let (Some(tail), Some(ahead)) = (screen(at), screen(at + out)) {
                let way = (ahead - tail).normalized();
                let ink = Stroke::new(2.0, crate::style::canvas_pal().accent);
                painter.arrow(tail + way * 8.0, way * 18.0, ink);
            }
        }
        // The lines a paste would put where the pointer is.
        if let (Some(clip), Some(h)) = (s.pasting.as_ref(), s.hover)
            && let Some(c) = clip.centre()
        {
            let ghost = Stroke::new(1.5, crate::style::canvas_pal().accent.gamma_multiply(0.8));
            for l in &clip.lines {
                let pts: Vec<Pos2> = l.curve.points().into_iter().filter_map(|q| screen(q + (h - c))).collect();
                painter.add(egui::Shape::line(pts, ghost));
            }
        }
        if let Some(f) = s.found
            && let Some(at) = screen(f.at)
        {
            let from = f.guide.and_then(|g| screen(g.from));
            crate::canvas::snap_mark(
                painter,
                at,
                from,
                f.kind,
                crate::canvas::Lock::Free,
                crate::canvas::GuideLook::of(painter, false),
                t(f.kind.name()).to_string(),
            );
        }
        if let Some(p) = paste_at {
            self.views.said = self.sketch_paste_click(p);
        }
        // A line split: what measured to its end measures to the new half's.
        if let Some((old, new)) = split {
            self.rebind_split(old, new);
        }
        // Locks to what didn't move with the lines let go, saying so.
        if !moved.is_empty()
            && let Some(said) = self.release_sketch_locks(&moved)
        {
            problem = problem.or(Some(said));
        }
        problem
    }

    /// The same candidate and draft change feed Align's preview and click.
    fn aligned_sketch(
        s: &FormSketch,
        p: P2,
        reach: f64,
        reference: (P2, P2),
        fixed: Option<usize>,
    ) -> Option<(usize, Result<Vec<SketchLine>, String>)> {
        let (i, line) = sketch_align_edge(&s.sketch.lines, p, reach, fixed)?;
        Some((i, bimcraft_core::align::sketch_lines(&s.sketch.lines, i, reference, line, fixed)))
    }

    pub(super) fn sketch_align_preview(
        &self,
        st: &Staged,
        which: Which,
        q: P2,
        reach: f64,
        screen: &dyn Fn(P2) -> Option<Pos2>,
        painter: &egui::Painter,
    ) {
        let Some(s) = &self.sketch else { return };
        let Some((_, reference, fixed)) = s.align_from else { return };
        let Some(p) = self.sketch_frame().and_then(|frame| on_plane(st, which, &frame, q)) else { return };
        if let Some((_, Ok(lines))) = Self::aligned_sketch(s, p, reach, reference, fixed) {
            let stroke = Stroke::new(1.5, crate::style::canvas_pal().accent);
            for (line, _) in lines.iter().zip(&s.sketch.lines).filter(|(line, was)| line != was) {
                let pts = line.curve.points().into_iter().filter_map(screen).collect();
                painter.add(egui::Shape::line(pts, stroke));
            }
        }
    }

    /// Align while a form is sketched (F7b), a click at `q` (the view's mm) in view `which`: first the reference (a line of
    /// the sketch, else `outside`, what the view shows there: a plane's trace, a reference line, another form's line, in
    /// the view's mm), then a line of the sketch, moved onto it with the lines joined to it, and its padlock offered.
    pub(crate) fn sketch_align(
        &mut self,
        st: &Staged,
        which: Which,
        q: P2,
        reach: f64,
        outside: Option<(DimRef, (P2, P2))>,
    ) -> Option<String> {
        let frame = self.sketch_frame()?;
        let p = on_plane(st, which, &frame, q)?;
        let s = self.sketch.as_mut()?;
        s.offer = None;
        match s.align_from {
            None => {
                let picked = match (sketch_align_edge(&s.sketch.lines, p, reach, None), outside) {
                    (Some((i, edge)), _) => {
                        let l = &mut s.sketch.lines[i];
                        if l.guid.is_nil() {
                            l.guid = Guid::new();
                        }
                        Some((DimRef::Sketch(s.guid, l.guid), edge, Some(i)))
                    }
                    (None, Some((r, (a, b)))) => match (on_plane(st, which, &frame, a), on_plane(st, which, &frame, b)) {
                        (Some(a), Some(b)) if a.dist(b) > 1e-6 => Some((r, (a, b), None)),
                        _ => None,
                    },
                    (None, None) => None,
                };
                match picked {
                    Some(r) => {
                        s.align_from = Some(r);
                        None
                    }
                    None => Some(t("Pick a reference plane, a reference line or a line, then a line of the sketch.").to_string()),
                }
            }
            Some((reference, line, fixed)) => {
                let Some((target, moved)) = Self::aligned_sketch(s, p, reach, line, fixed) else {
                    return Some(t("Pick a straight line of the sketch: it moves onto the reference.").to_string());
                };
                match moved {
                    Ok(lines) => {
                        s.sketch.lines = lines;
                        s.sketch.changed();
                        let l = &mut s.sketch.lines[target];
                        if l.guid.is_nil() {
                            l.guid = Guid::new();
                        }
                        s.offer = s.region.is_none().then(|| FamilyDimension {
                            id: 0,
                            guid: Guid::new(),
                            pinned: false,
                            view: DimView::of(which),
                            refs: vec![reference, DimRef::Sketch(s.guid, l.guid)],
                            at: st.from_view(which, q),
                            label: None,
                            locked: vec![bimcraft_core::model::Lock { segment: 0, length: 0.0 }],
                            equal: false,
                            alignment: true,
                            kind: DimKind::Aligned,
                        });
                        s.align_from = None;
                        None
                    }
                    Err(e) => Some(e),
                }
            }
        }
    }

    /// The padlocks shown while a form is sketched, each where it is on screen (`screen` puts a point of the plane there):
    /// Align's offer, the locks added while sketching and those the form had, each beside the line it locks on its outer
    /// side, clear of the sketch's lines, of `lines` (what the view draws) and of each other (`dimensions::padlock_spot`).
    pub(crate) fn sketch_padlocks(&self, screen: &dyn Fn(P2) -> Option<Pos2>, lines: &[[Pos2; 2]]) -> Vec<(Pos2, Padlock)> {
        let Some(s) = self.sketch.as_ref() else { return Vec::new() };
        // The sketch's lines on screen: what a padlock keeps off, and whose loops are the inside it keeps out of.
        let mut own: Vec<[Pos2; 2]> = Vec::new();
        for l in s.sketch.lines.iter().filter(|l| !is_axis(l)) {
            let pts: Vec<Pos2> = l.curve.points().into_iter().filter_map(screen).collect();
            own.extend(pts.windows(2).map(|w| [w[0], w[1]]));
            if matches!(l.curve, Curve::Circle { .. })
                && let (Some(a), Some(b)) = (pts.last(), pts.first())
            {
                own.push([*a, *b]);
            }
        }
        let inside = |p: Pos2| {
            own.iter().filter(|[a, b]| (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)).count() % 2 == 1
        };
        let mut avoid = own.clone();
        avoid.extend_from_slice(lines);
        let mut wanted: Vec<(&FamilyDimension, Padlock)> = Vec::new();
        if let Some(d) = &s.offer {
            wanted.push((d, Padlock::Offer));
        }
        wanted.extend(s.locks.iter().enumerate().map(|(k, d)| (d, Padlock::Added(k))));
        wanted.extend(self.dimensions.iter().filter(|d| d.alignment && !s.unlocked.contains(&d.guid)).map(|d| (d, Padlock::Had(d.guid))));
        let mut out: Vec<(Pos2, Padlock)> = Vec::new();
        for (d, what) in wanted {
            let Some(DimRef::Sketch(_, g)) = d.refs.iter().find(|r| matches!(r, DimRef::Sketch(f, _) if *f == s.guid)) else { continue };
            let Some(l) = s.sketch.lines.iter().find(|l| l.guid == *g) else { continue };
            let (Some(a), Some(b)) = (screen(l.start()), screen(l.end())) else { continue };
            let taken: Vec<Pos2> = out.iter().map(|(p, _)| *p).collect();
            out.push((super::dimensions::padlock_spot(a + (b - a) * 0.5, b - a, &inside, &avoid, &taken), what));
        }
        out
    }

    /// A padlock clicked while sketching: Align's offer locks, a lock unlocks.
    pub(crate) fn sketch_padlock(&mut self, what: Padlock) {
        let Some(s) = self.sketch.as_mut() else { return };
        match what {
            Padlock::Offer => s.locks.extend(s.offer.take()),
            Padlock::Added(k) => {
                if k < s.locks.len() {
                    s.locks.remove(k);
                }
            }
            Padlock::Had(g) => s.unlocked.push(g),
        }
    }

    /// The handles of a selected extrusion's Start and End in view `which`, where the view sees its plane edge-on: where each
    /// shows (the view's millimetres), whether it is End, why it can't be dragged if it can't (a parameter it is tied to can't be
    /// set), the normal it moves along, and the parameters a drag goes through. A lock or EQ holding it: none. None
    /// while a tool is in hand.
    pub(crate) fn end_handles(&self, st: &Staged, which: Which) -> Vec<EndHandle> {
        if !self.handles_shown() {
            return Vec::new();
        }
        let Some(i) = self.selected_form() else { return Vec::new() };
        if self.temp_hidden_form(i) {
            return Vec::new();
        }
        let Some(ft) = self.forms.get(i) else { return Vec::new() };
        let Ok(f) = ft.form() else { return Vec::new() };
        if !matches!(f.kind(), FormKind::Extrusion | FormKind::Blend) || !f.mesh.is_empty() {
            return Vec::new();
        }
        let Ok(frame) = self.plane_set().frame(&f.host) else { return Vec::new() };
        if !edge_on(which, &frame) {
            return Vec::new();
        }
        let values = self.values();
        let Ok(loops) = f.loops(&mut reader(&values)) else { return Vec::new() };
        let Some(first) = loops.first() else { return Vec::new() };
        let c = bimcraft_core::geom::centroid(&first.outer);
        let Ok(family) = self.family() else { return Vec::new() };
        let key = self.drive_key(&family);
        let mut out = Vec::new();
        for (text, end) in [(&ft.from, false), (&ft.to, true)] {
            if let Some(d) = crate::adaptive_editor::worth(&text_expr(text), &values) {
                // Tied to a parameter, its drag goes through it; a lock or EQ holding it, no handle.
                let (blocked, param) = match self.drive(key, &family, i, super::handle_params::Target::End(end)) {
                    super::handle_params::Drive::Free => (None, None),
                    super::handle_params::Drive::Param(names) => (None, Some(names)),
                    super::handle_params::Drive::Refused(why) => (Some(why), None),
                    super::handle_params::Drive::Hidden => continue,
                };
                out.push((st.to_view(which, frame.point(c, d)), end, blocked, frame.z, param));
            }
        }
        out
    }

    /// Why form `form`'s end `extent` (typed `text`) can't be dragged, if it can't: a dimension's label, lock or EQ holds it, or
    /// it is a parameter's or a formula's.
    pub(super) fn end_blocked(&self, family: Option<&Family>, form: Guid, text: &str, extent: Extent) -> Option<String> {
        if let Some(held) = family.filter(|_| !form.is_nil()).and_then(|f| f.end_held(form, extent)) {
            return Some(super::shape_handles::held_said(&held, true));
        }
        let free = text.trim().parse::<f64>().is_ok_and(f64::is_finite);
        (!free).then(|| t("This end is tied to a parameter or worked out by a formula: change it in Family Types.").to_string())
    }

    /// A selected extrusion's Start or End (`end`) dragged `d` mm along its plane's normal. Refused while it is tied to a
    /// parameter or worked out by a formula, or a dimension's label, lock or EQ holds it.
    pub(crate) fn drag_end(&mut self, end: bool, d: f64) -> Result<(), String> {
        let i = self.selected_form().ok_or_else(String::new)?;
        let guid = self.forms[i].original.guid;
        let extent = if end { Extent::End } else { Extent::Start };
        let family = self.family().ok();
        let ft = &self.forms[i];
        let text = if end { &ft.to } else { &ft.from };
        if let Some(why) = self.end_blocked(family.as_ref(), guid, text, extent) {
            return Err(why);
        }
        let ft = &mut self.forms[i];
        let text = if end { &mut ft.to } else { &mut ft.from };
        let Some(x) = text.trim().parse::<f64>().ok().filter(|x| x.is_finite()) else {
            return Err(t("This end is tied to a parameter or worked out by a formula: change it in Family Types.").to_string());
        };
        *text = number_text(x + d);
        Ok(())
    }
}

/// A Start or End handle: where it shows (the view's mm), whether it is End, why it can't be dragged, the normal it moves
/// along, and the parameters its drag goes through where its number is theirs.
pub(crate) type EndHandle = (P2, bool, Option<String>, [f64; 3], Option<Vec<String>>);

/// What the status bar asks for while a form is sketched.
pub(crate) fn prompt(s: &FormSketch, o: &super::modify::Options) -> &'static str {
    if let Some(tool) = s.edit.as_ref() {
        return super::modify::prompt(tool, o, true);
    }
    // The profile stands off the faces further along, and need not.
    if (s.parent() || s.follow.picking) && s.follow.cured() {
        return msg!("The profile stands turned off the faces further along: Other Face lays it flat all the way.");
    }
    // A sweep's own mode: what comes next.
    if s.parent() {
        return match s.kind {
            FormKind::SweptBlend => {
                msg!(
                    "Sketch Path, Pick Path or Pick Edges for the path, Edit Profile 1 and Edit Profile 2 for its ends; Finish Edit Mode makes the swept blend."
                )
            }
            FormKind::Sweep if s.profiles[0].is_some() => msg!(
                "Sketch Path, Pick Path or Pick Edges for the path, then Finish Edit Mode. A plan sees the picked profile on edge: {3D} or an elevation shows it."
            ),
            _ => msg!("Sketch Path, Pick Path or Pick Edges for the path, Edit Profile for the profile; Finish Edit Mode makes the sweep."),
        };
    }
    if s.follow.picking {
        return msg!(
            "Click a form's edge or a reference line to follow it, again to let it go; Tab takes the whole edge of a face. They join end to end; then Finish Edit Mode."
        );
    }
    // A Blend: its base closed, Edit Top is next; on its top, the plane at its Second End, then Finish.
    if s.kind == FormKind::Blend && s.trim.is_none() && s.tool.is_some_and(|t| t != Shape::PickLines) {
        let closed = |p: Part| {
            let lines = s.part_lines(p);
            !lines.is_empty() && fs::finish_check(lines, None, false).is_ok()
        };
        match s.part {
            Part::Top if closed(Part::Top) => {
                return msg!("The top is closed: Finish Edit Mode makes the blend, or Edit Base to change its base.");
            }
            Part::Top => return msg!("Draw the top, on the plane at the blend's Second End; then Finish Edit Mode."),
            Part::Main if closed(Part::Main) && !closed(Part::Top) => {
                return msg!("The base is closed: Edit Top to sketch the top, at the blend's Second End.");
            }
            _ => {}
        }
    }
    match s.trim {
        Some(None) => return msg!("Pick the first line, on the part to keep."),
        Some(Some(_)) => return msg!("Pick the second line, on the part to keep."),
        None => {}
    }
    match s.tool {
        Some(shape) if shape.open_ended() => {
            msg!("Click the spline's points; Enter or a double click ends it, and its first point again closes it.")
        }
        Some(shape @ (Shape::Ellipse | Shape::PartialEllipse)) if !s.points.is_empty() => {
            crate::draw::points_prompt(shape, s.points.len(), false).unwrap_or_default()
        }
        Some(Shape::PickLines) if s.kind.swept() && s.part == Part::Main => {
            msg!("Click a reference plane, a reference line or a form's edge: a line of the path along it.")
        }
        Some(_) if s.kind.swept() && s.part == Part::Main => {
            msg!("Draw the path: lines, arcs and curves end to end, open or closed; then Finish Edit Mode.")
        }
        None => msg!("Click a line to pick it, Shift to add; drag a picked line's end; Delete takes the lines picked away."),
        Some(_) if s.axis_tool => msg!("Click two points: the axis the profile turns about."),
        Some(Shape::PickLines) if s.lock => {
            msg!("Click a reference plane, a reference line or a form's edge: a line along it, locked to it.")
        }
        Some(Shape::PickLines) => msg!("Click a reference plane, a reference line or a form's edge: a line along it."),
        Some(Shape::Fillet) => msg!("Click two lines that meet: they are rounded by an arc of the Options Bar's radius."),
        Some(_) if s.linework.is_some() => msg!("Click the points of the shape; Finish Edit Mode keeps what is drawn."),
        Some(_) => msg!("Click the points of the shape; Finish Edit Mode when the lines close into loops."),
    }
}

/// The Options Bar while a form is sketched: Depth (an extrusion's End less its Start: typed, Start stays and End moves),
/// a polygon's sides, a fixed Radius and Offset, as the project's Draw panel has them.
pub(crate) fn options_bar(ui: &mut Ui, ed: &mut FamilyEditor, units: bimcraft_core::units::Units) {
    let values = ed.values();
    let flat_view = ed.views.shown.is_some();
    let Some(s) = ed.sketch.as_mut() else { return };
    s.follow(units);
    // A Modify tool on the lines: its options alone.
    if let Some(tool) = s.edit.as_mut() {
        if let Some(a) = super::modify::options_bar(ui, &mut ed.views.modify_options, tool, units) {
            s.typed = Some(a);
        }
        return;
    }
    if s.kind.swept() && (s.parent() || s.follow.picking) {
        s.follow.options(ui);
        return;
    }
    // A profile's outline and symbolic lines have no depth: they are lines.
    let bare = s.symbolic() || s.region.is_some() || s.guid == bimcraft_core::family::PROFILE_SKETCH;
    if matches!(s.kind, FormKind::Extrusion | FormKind::Blend) && !bare {
        let l = ui.label(t("Depth"));
        let (from, to) =
            (crate::adaptive_editor::worth(&text_expr(&s.from), &values), crate::adaptive_editor::worth(&text_expr(&s.to), &values));
        let shown = from.zip(to).map(|(a, b)| units.length(b - a)).unwrap_or_else(|| "?".into());
        let free = s.to.trim().parse::<f64>().is_ok_and(f64::is_finite);
        let key = UiId::unique("family-sketch-depth");
        let mut text = ui.data(|d| d.get_temp::<String>(key)).unwrap_or(shown);
        let r = ui.add_enabled(free, TextEdit::singleline(&mut text).desired_width(90.0)).labelled_by(l.id);
        if r.changed()
            && let (Some(start), Some(d)) = (from, units.parse(&text).filter(|d| d.is_finite() && d.abs() <= 1e7))
        {
            s.to = number_text(start + d);
        }
        if r.has_focus() {
            ui.data_mut(|d| d.insert_temp(key, text));
        } else {
            ui.data_mut(|d| d.remove::<String>(key));
        }
        ui.separator();
    }
    // Chain: a line or an arc starts where the last ended; off, each starts afresh. Kept for the session.
    if s.tool.is_some_and(Shape::chains) && !s.axis_tool {
        let mut on = chain(ui.ctx());
        if ui.checkbox(&mut on, t("Chain")).changed() {
            ui.ctx().data_mut(|d| d.insert_temp(UiId::unique(CHAIN), on));
            s.chain = on;
        }
        ui.separator();
    }
    if matches!(s.tool, Some(Shape::Inscribed | Shape::Circumscribed)) {
        let l = ui.label(t("Sides"));
        ui.add(TextEdit::singleline(&mut s.sides).desired_width(40.0)).labelled_by(l.id);
    }
    if matches!(s.tool, Some(Shape::Inscribed | Shape::Circumscribed | Shape::Circle | Shape::Fillet)) {
        ui.checkbox(&mut s.radius_on, t("Radius"));
        let r = ui.add_enabled(s.radius_on, TextEdit::singleline(&mut s.radius).desired_width(70.0));
        crate::length::tidy(r, &mut s.radius, units);
    }
    if s.tool.is_some_and(|t| t.offsets() || t == Shape::PickLines) && !s.axis_tool {
        let l = ui.label(t("Offset"));
        let r = ui.add(TextEdit::singleline(&mut s.offset).desired_width(70.0)).labelled_by(l.id);
        crate::length::tidy(r, &mut s.offset, units);
    }
    // Lock (F10a): a line picked from a reference plane, a reference line or a form's line locked to it, as Align's padlock
    // locks it; with no Offset, and in a plan or an elevation, where Align works too. Kept for the session.
    if s.tool == Some(Shape::PickLines) && !s.axis_tool {
        let usable = s.options().offset == 0.0 && flat_view;
        let mut on = lock(ui.ctx());
        let tip = if usable {
            msg!("Lock: each line picked is locked to what it was picked from, as Align's padlock locks it")
        } else {
            msg!("Lock locks a line picked with no Offset, in a plan or an elevation")
        };
        if ui.add_enabled(usable, egui::Checkbox::new(&mut on, t("Lock"))).on_hover_text(t(tip)).on_disabled_hover_text(t(tip)).changed() {
            ui.ctx().data_mut(|d| d.insert_temp(UiId::unique(LOCK), on));
            s.lock = on;
        }
    }
}

/// The red a sweep's path is marked in where its profile's plane crosses it.
const MARK: Color32 = Color32::from_rgb(220, 40, 40);

/// A sweep's profile plane marked where it crosses the path, `at` putting its points on screen and `scale` the
/// points a millimetre there makes: a dot, and the plane's two axes a few points either way of it, so a view that sees it
/// edge-on shows where it stands and one that sees it flat a cross.
pub(super) fn mark_profile_plane(painter: &egui::Painter, at: &dyn Fn(P2) -> Option<Pos2>, scale: f64) {
    let reach = 40.0 / scale.max(1e-9);
    let stroke = Stroke::new(1.5, MARK);
    for (a, b) in [(P2(-reach, 0.0), P2(reach, 0.0)), (P2(0.0, -reach), P2(0.0, reach))] {
        if let (Some(p), Some(q)) = (at(a), at(b)) {
            painter.line_segment([p, q], stroke);
        }
    }
    if let Some(c) = at(P2(0.0, 0.0)) {
        painter.circle_filled(c, 4.0, MARK);
    }
}

/// The profile family picked for a sweep drawn on its plane, in the colour of what a click would make, so which way it faces
/// is seen before Finish; in place of the plane's own mark, whose axes would lie over a small one.
pub(super) fn paint_picked(painter: &egui::Painter, at: &dyn Fn(P2) -> Option<Pos2>, (loops, origin): &(Vec<Vec<P2>>, P2)) {
    // Where the path crosses the plane a dot, the profile's origin ringed.
    if let Some(c) = at(P2(0.0, 0.0)) {
        painter.circle_filled(c, 3.0, MARK);
    }
    if let Some(c) = at(*origin) {
        painter.circle_stroke(c, 7.0, Stroke::new(1.5, crate::style::canvas_pal().accent));
    }
    for ring in loops {
        let pts: Vec<Pos2> = ring.iter().filter_map(|q| at(*q)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.5, crate::style::canvas_pal().accent)));
    }
}

/// Part `p` of sketch `s` checked as Finish checks it: a sweep's path to chain (a Swept Blend's, with two ends),
/// anything else to close into loops. Refused, saying why, the lines at fault red where the part is on screen.
fn check_part(s: &mut FormSketch, p: Part, units: bimcraft_core::units::Units) -> Result<(), String> {
    let kind = s.kind;
    let lines: Vec<SketchLine> = s.part_lines(p).to_vec();
    if p == Part::Main && kind.swept() {
        return match s.path_problem() {
            Some(e) => Err(tf("The path can't be swept along: {}", &[&e])),
            None => Ok(()),
        };
    }
    if let Err(fs::Finish::Problems(problems)) = fs::finish_check(&lines, None, false) {
        if p == s.part {
            s.sketch.wrong = problems.iter().flat_map(|q| q.lines()).collect();
        }
        let which = match p {
            Part::Main => t("The base"),
            Part::Top => t("The top"),
            Part::Profile if kind == FormKind::SweptBlend => t("Profile 1"),
            Part::Profile => t("The profile"),
            Part::End => t("Profile 2"),
        };
        return Err(format!("{which}: {}", crate::sketch::friendly(&problems, &lines, units)));
    }
    Ok(())
}

impl BimApp {
    /// The contextual tab while a form is sketched, as Revit's "Modify | Create Extrusion": Mode (Finish and Cancel Edit
    /// Mode), Draw (Boundary Line and, for a revolve, Axis Line over the gallery and Pick Lines), Modify (Delete), Work Plane
    /// (Show). A sketch's Copy, Cut and Paste are Ctrl+C, Ctrl+X, Ctrl+V and Find's: a Clipboard panel would fold
    /// Dimension and Work Plane at 1600 pixels.
    pub(crate) fn form_sketch_panels(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        let units = self.session.model.units;
        let mut finish = false;
        let mut cancel = false;
        let picking = ed.sketch.as_ref().is_some_and(|s| s.follow.picking);
        let (parent, nested) = ed.sketch.as_ref().map_or((false, None), |s| (s.parent(), s.nested.as_ref().map(|n| n.part)));
        ribbon::panel(ui, msg!("Mode"), |ui| {
            let (tip, cancel_tip) = match nested {
                Some(Part::Main) if picking => (
                    msg!("Finish Edit Mode: the edges picked, end to end, become the path"),
                    msg!("Cancel Edit Mode: the path as it was, back to the sweep"),
                ),
                Some(Part::Main) => (
                    msg!("Finish Edit Mode: the path, lines, arcs and curves end to end, back to the sweep"),
                    msg!("Cancel Edit Mode: the path as it was, back to the sweep"),
                ),
                Some(_) => (
                    msg!("Finish Edit Mode: the profile, closed into loops, back to the sweep"),
                    msg!("Cancel Edit Mode: the profile as it was, back to the sweep"),
                ),
                None if ed.sketch.as_ref().is_some_and(|s| s.linework.is_some()) => (
                    msg!("Finish Edit Mode: the lines and curves become symbolic lines the family's plans draw"),
                    msg!("Cancel Edit Mode: drop the lines, keep it as it was"),
                ),
                None if ed.sketch.as_ref().is_some_and(|s| s.guid == bimcraft_core::family::PROFILE_SKETCH) => (
                    msg!("Finish Edit Mode: the lines, closed into loops, become the profile's outline"),
                    msg!("Cancel Edit Mode: drop the lines, keep the outline as it was"),
                ),
                None if ed.sketch.as_ref().is_some_and(|s| s.region.is_some()) => (
                    msg!("Finish Edit Mode: the lines, closed into loops, become the outline and its holes"),
                    msg!("Cancel Edit Mode: drop the lines, keep it as it was"),
                ),
                None => (
                    msg!("Finish Edit Mode: the lines, closed into loops, become the form"),
                    msg!("Cancel Edit Mode: drop the lines, keep it as it was"),
                ),
            };
            finish |= crate::finish_button(ui, "Finish Edit Mode", tip).clicked();
            cancel |= crate::cancel_button(ui, "Cancel Edit Mode", cancel_tip).clicked();
        });
        // F6: a Blend's Edit Top and Edit Base, a sweep's path and profiles, and Edit Vertices' twist.
        let mut part = None;
        let mut twist = 0;
        if let Some(s) = ed.sketch.as_ref() {
            let (kind, on, picked, turned) = (s.kind, s.part, [s.profiles[0].is_some(), s.profiles[1].is_some()], s.twist);
            match kind {
                FormKind::Blend => ribbon::panel(ui, msg!("Blend"), |ui| {
                    let (label, tip, to) = if on == Part::Top {
                        (msg!("Edit Base"), msg!("Edit Base: sketch the blend's base, at its First End"), Part::Main)
                    } else {
                        (msg!("Edit Top"), msg!("Edit Top: sketch the blend's top, at its Second End"), Part::Top)
                    };
                    if crate::big_button(ui, Icon::Line, label, false, tip).clicked() {
                        part = Some(to);
                    }
                }),
                // Sketch Path or Edit Profile open: its own Draw, Modify and Dimension, not the sweep's.
                FormKind::Sweep | FormKind::SweptBlend if !parent => {}
                FormKind::Sweep | FormKind::SweptBlend => {
                    ribbon::panel(ui, if kind == FormKind::Sweep { msg!("Sweep") } else { msg!("Swept Blend") }, |ui| {
                        let tip = msg!("Sketch Path: draw the path on the work plane, lines, arcs and curves end to end");
                        if crate::big_button(ui, Icon::Line, msg!("Sketch Path"), false, tip).clicked() {
                            part = Some(Part::Main);
                        }
                        let tip = msg!("Pick Path: pick reference planes, reference lines or forms' edges: lines of the path along them");
                        if crate::big_button(ui, Icon::PickFaces, msg!("Pick Path"), false, tip).clicked() {
                            part = Some(Part::Main);
                            twist = i32::MIN;
                        }
                        let tip = msg!(
                            "Pick Edges: pick edges of the family's forms, or reference lines, for the path to follow over any planes as they change"
                        );
                        if crate::big_button(ui, Icon::PickLines, msg!("Pick Edges"), ed.follows_edges(), tip).clicked() {
                            ed.pick_edges();
                            self.status = Status::default();
                        }
                        // A Sweep's profile, or a Swept Blend's two side by side, each drawn or a profile family's.
                        let over = msg!("Edit Profile: open the profile picked over this family; its Load into Family loads it back here");
                        let profiles: &[(Part, &str, &str)] = if kind == FormKind::Sweep {
                            &[(
                                Part::Profile,
                                msg!("Edit Profile"),
                                msg!("Edit Profile: sketch the profile on its plane, square to the path at its first line's middle"),
                            )]
                        } else {
                            &[
                                (
                                    Part::Profile,
                                    msg!("Edit Profile 1"),
                                    msg!("Edit Profile 1: sketch the profile at the path's start, square to it"),
                                ),
                                (
                                    Part::End,
                                    msg!("Edit Profile 2"),
                                    msg!("Edit Profile 2: sketch the profile at the path's end, square to it"),
                                ),
                            ]
                        };
                        for (end, (p, label, tip)) in profiles.iter().enumerate() {
                            crate::stacked(ui, |ui| {
                                if crate::stacked_button(ui, Icon::Line, label, false, if picked[end] { over } else { tip }).clicked() {
                                    part = Some(*p);
                                }
                                self.select_profile(ui, ed, end, kind == FormKind::SweptBlend);
                            });
                        }
                    })
                }
                _ => {}
            }
            if kind == FormKind::Blend || (kind == FormKind::SweptBlend && parent) {
                ribbon::panel(ui, msg!("Edit Vertices"), |ui| {
                    crate::stacked(ui, |ui| {
                        let tip = msg!("Twist Left: pair the top's vertices with the base's one place on, counter-clockwise");
                        if crate::stacked_button(ui, Icon::Rotate, msg!("Twist Left"), false, tip).clicked() {
                            twist = 1;
                        }
                        let tip = msg!("Twist Right: pair the top's vertices with the base's one place back, clockwise");
                        if crate::stacked_button(ui, Icon::Rotate, msg!("Twist Right"), false, tip).clicked() {
                            twist = -1;
                        }
                        ui.label(tf("Twist: {}", &[&turned.to_string()]));
                    });
                });
            }
        }
        if let Some(p) = part {
            // A sweep's part opens a mode of its own; a Blend's base and top are put on screen.
            let swept = ed.sketch.as_ref().is_some_and(|s| s.kind.swept());
            let edits = ed.sketch.as_ref().and_then(|s| s.end_of(p).filter(|e| s.profiles[*e].is_some()));
            match if let Some(end) = edits {
                ed.edit_picked(end)
            } else if swept {
                ed.enter_part(p, twist == i32::MIN)
            } else {
                ed.show_part(p)
            } {
                Ok(()) => self.status = Status::default(),
                Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
            }
        }
        if let Some(s) = ed.sketch.as_mut() {
            // Pick Path's Pick Lines is the path's mode's own (`enter_part`).
            if twist != 0 && twist != i32::MIN {
                s.twist = (s.twist + twist).clamp(-forms::MAX_TWIST, forms::MAX_TWIST);
            }
        }
        if picking || parent {
            self.path_edges_panel(ui, ed);
        }
        // The sweep's own mode, and Pick Edges: nothing to draw, so no Draw, Modify, Dimension or Work Plane panel.
        if parent || picking {
            self.sketch_mode_done(ed, finish, cancel, units);
            return;
        }
        let Some(s) = ed.sketch.as_mut() else { return };
        ribbon::panel(ui, msg!("Draw"), |ui| {
            crate::stacked(ui, |ui| {
                let (label, tip) = if s.linework.is_some() {
                    (msg!("Symbolic Line"), msg!("Symbolic Line: lines and curves the family's plans draw, not part of its forms"))
                } else {
                    (msg!("Boundary Line"), msg!("Boundary Line: the lines of the profile"))
                };
                if crate::stacked_button(ui, Icon::Line, label, !s.axis_tool, tip).clicked() {
                    let tool = s.tool.or(Some(Shape::Line));
                    s.set_tool(tool, false);
                }
                if s.revolve && s.part == Part::Main {
                    let tip = msg!("Axis Line: the line the profile turns about, drawn by two clicks or picked");
                    if crate::stacked_button(ui, Icon::Line, msg!("Axis Line"), s.axis_tool, tip).clicked() {
                        s.set_tool(Some(Shape::Line), true);
                    }
                }
            });
            // Two rows, as the project's sketch mode lays them out (`draw::shape_rows`).
            let mut shapes: Vec<Shape> = if s.axis_tool { vec![Shape::Line] } else { GALLERY.to_vec() };
            shapes.push(Shape::PickLines);
            if let Some(shape) = crate::draw::shape_rows(ui, &shapes, |x| s.tool == Some(x), |_| {}) {
                let axis = s.axis_tool;
                s.set_tool(Some(shape), axis);
            }
        });
        let aligning = ed.views.aligning.is_some();
        let (mut align, mut trim, mut modify) = (false, false, false);
        let mut delete_dim = None;
        // Modify's tools on the lines picked, and the sketch's Trim/Extend and Split.
        let mut tool = None;
        let mut tools = super::modify::VIEW_TOOLS.to_vec();
        tools.extend(super::modify::SKETCH_TOOLS);
        let states = super::modify::states(ed, &tools);
        let Some(s) = ed.sketch.as_mut() else { return };
        // A region symbol's loops and symbolic lines lie on Ref. Level and keep no locks or dimensions: no Align, Dimension or Work Plane.
        let region = s.symbolic();
        // Two rows, as the project's Clipboard panel has (`clipboard::row`): the sketch's own tools over the Modify tools, so
        // the panel leaves the Dimension and Work Plane panels room.
        let (view_tools, sketch_tools) = states.split_at(super::modify::VIEW_TOOLS.len());
        ribbon::panel(ui, msg!("Modify"), |ui| {
            ui.vertical(|ui| {
                crate::clipboard::row(ui, |ui| {
                    let tip = msg!("Modify (MD): pick lines of the sketch, and drag their ends");
                    let trimming = s.trim.is_some();
                    let dimensioning = ed.views.dimensioning.is_some();
                    let free = s.tool.is_none() && s.edit.is_none() && !aligning && !trimming && !dimensioning;
                    if crate::small_button(ui, Icon::Modify, "Modify", free, tip).clicked() {
                        s.set_tool(None, false);
                        modify = true;
                    }
                    // Trim/Extend to Corner: two lines trimmed or extended to where they meet, each keeping the part clicked.
                    let tip = msg!("Trim/Extend to Corner (TR): pick two lines, on the parts to keep");
                    if crate::small_button(ui, Icon::Trim, "Trim/Extend to Corner", trimming, tip).clicked() {
                        trim = true;
                    }
                    tool = super::modify::buttons(ui, sketch_tools);
                    // Align: a line of the sketch onto a plane, a reference line or another line; its padlock locks them.
                    let tip = msg!("Align (AL): pick a reference, then a line of the sketch that moves onto it; its padlock locks them");
                    align = !region && crate::small_button(ui, Icon::Align, "Align", aligning, tip).clicked();
                    let tip = msg!("Delete (DE): the lines picked");
                    let can = !s.sketch.picked.is_empty() || s.selected_dim.is_some();
                    if ui.add_enabled_ui(can, |ui| crate::small_button(ui, Icon::Delete, "Delete", false, tip)).inner.clicked() {
                        match s.selected_dim {
                            Some(g) => delete_dim = Some(g),
                            None => s.delete_picked(),
                        }
                    }
                });
                crate::clipboard::row(ui, |ui| {
                    if let Some(t) = super::modify::buttons(ui, view_tools) {
                        tool = Some(t);
                    }
                });
            });
        });
        // The Dimension tools, in a plan or an elevation that sees the sketch's plane flat.
        if !region {
            super::document::dimension_panel(ui, ed);
        }
        ribbon::panel(ui, msg!("Work Plane"), |ui| {
            let tip =
                msg!("Set: the plane the sketch is drawn on, by name or picked in the view (the Work Plane dialog); its lines go with it");
            let on = ed.views.dialog.is_some() || ed.views.picking.is_some();
            // A profile's outline stays on Ref. Level, the plane a sweep reads it on.
            let profile = ed.sketch.as_ref().is_some_and(|s| s.guid == bimcraft_core::family::PROFILE_SKETCH);
            if !region && !profile && crate::big_button(ui, Icon::WorkPlane, msg!("Set"), on, tip).clicked() {
                ed.open_work_plane_dialog(super::work_plane::Target::Sketch);
            }
            crate::stacked(ui, |ui| {
                let tip = msg!("Show: the view's work plane, tinted");
                if crate::stacked_button(ui, Icon::ShowWorkPlane, msg!("Show"), ed.views.show_work_plane, tip).clicked() {
                    ed.views.show_work_plane = !ed.views.show_work_plane;
                }
            });
        });
        if align {
            ed.align_tool();
        }
        if modify {
            ed.views.aligning = None;
            ed.views.dimensioning = None;
            ed.views.witnessing = None;
        }
        if let Some(g) = delete_dim {
            ed.delete_dimension(g);
        }
        if trim {
            ed.views.aligning = None;
            ed.views.dimensioning = None;
            ed.views.witnessing = None;
            if let Some(s) = ed.sketch.as_mut() {
                s.trim_tool();
            }
        }
        if let Some(t) = tool {
            match ed.modify_tool_on(t) {
                Ok(()) => self.status = Status::default(),
                Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
            }
        }
        self.sketch_mode_done(ed, finish, cancel, units);
    }

    /// Finish or Cancel Edit Mode clicked: of Sketch Path or Edit Profile where one is open, else of the form.
    fn sketch_mode_done(&mut self, ed: &mut FamilyEditor, finish: bool, cancel: bool, units: bimcraft_core::units::Units) {
        if finish {
            // Lines drawn for a profile a family then took the place of go with Finish: said, once.
            let replaced = ed.sketch.as_ref().filter(|s| s.parent()).and_then(|s| {
                let by = |(e, p): (usize, Part)| s.profiles[e].as_ref().filter(|_| !s.part_lines(p).is_empty());
                [(0, Part::Profile), (1, Part::End)].into_iter().find_map(by)
            });
            let replaced = replaced.map(|p| p.used.family.clone());
            match ed.finish_form_sketch(units) {
                Ok(()) => {
                    self.status = Status { text: ed.views.note.take().unwrap_or_default(), ..Status::default() };
                    if let Some(by) = replaced {
                        self.status.text = tf("The sketched profile was replaced by {}: Undo brings it back.", &[&by]);
                    }
                }
                Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
            }
        }
        if cancel {
            ed.cancel_edit_mode();
            self.status = Status::default();
        }
    }

    /// Revit's Mode panel on a selected form's contextual tab: Edit Extrusion or Edit Revolve, its sketch drawn again.
    pub(crate) fn form_mode_panel(&mut self, ui: &mut Ui, ed: &mut FamilyEditor, i: usize) {
        let Some(f) = ed.forms.get(i) else { return };
        let (mesh, kind) = (f.mesh(), f.form().map(|x| x.kind()).unwrap_or(FormKind::Extrusion));
        let mut edit = false;
        ribbon::panel(ui, msg!("Mode"), |ui| {
            let (label, tip) = match kind {
                FormKind::Revolve => (msg!("Edit Revolve"), msg!("Edit Revolve: sketch its profile and its axis again")),
                FormKind::Blend => (msg!("Edit Blend"), msg!("Edit Blend: sketch its base and its top again")),
                FormKind::Sweep => (msg!("Edit Sweep"), msg!("Edit Sweep: sketch its path and its profile again")),
                FormKind::SweptBlend => (msg!("Edit Swept Blend"), msg!("Edit Swept Blend: sketch its path and its profiles again")),
                FormKind::Extrusion => (msg!("Edit Extrusion"), msg!("Edit Extrusion: sketch its profile again")),
                FormKind::Code => (msg!("Edit Code"), msg!("Edit Code: open its code, change it and save it")),
            };
            let icon = if kind == FormKind::Code { Icon::ModelByCode } else { Icon::Line };
            edit = ui.add_enabled_ui(!mesh, |ui| crate::big_button(ui, icon, label, false, tip)).inner.clicked();
        });
        if edit && let Err(e) = ed.edit_form_sketch(i) {
            self.status = Status { text: e, error: true, folders: Vec::new() };
        }
    }

    /// Properties while a form is sketched: what it will be, Revit's Constraints (Extrusion Start and End, or a revolve's
    /// Start and End Angle, each a number or a formula), its Material and Solid/Void.
    pub(crate) fn form_sketch_properties(&mut self, ui: &mut Ui, ed: &mut FamilyEditor) {
        let mut materials = vec![String::new()];
        materials.extend(ed.params.iter().filter(|p| p.kind == Holds::Material).map(|p| p.name.clone()));
        materials.extend(self.session.model.materials.keys().cloned());
        if ed.sketch.as_ref().is_some_and(|s| s.linework.is_some()) {
            ui.label(RichText::new(t("Symbolic Lines")).strong());
            return;
        }
        if ed.sketch.as_ref().is_some_and(|s| s.region.is_some()) {
            self.region_type_head(ui, ed, super::own_styles::RegionSubject::Sketch);
            return;
        }
        let formulas = super::Formulas::of(ed, self.session.model.units);
        let Some(s) = ed.sketch.as_mut() else { return };
        // A profile's outline: lines, which have no ends, material or void of their own.
        if s.guid == bimcraft_core::family::PROFILE_SKETCH {
            ui.label(RichText::new(t("Profile Lines")).strong());
            ui.add_space(4.0);
            let note = t("The lines, closed into loops, become the profile's outline: what a sweep builds.");
            ui.add(egui::Label::new(RichText::new(note).color(crate::style::pal().muted)).wrap());
            return;
        }
        let what = match (s.kind, s.void) {
            (FormKind::Extrusion, false) => t("Extrusion"),
            (FormKind::Revolve, false) => t("Revolve"),
            (FormKind::Blend, false) => t("Blend"),
            (FormKind::Sweep, false) => t("Sweep"),
            (FormKind::SweptBlend, false) => t("Swept Blend"),
            (FormKind::Extrusion, true) => t("Void Extrusion"),
            (FormKind::Revolve, true) => t("Void Revolve"),
            (FormKind::Blend, true) => t("Void Blend"),
            (FormKind::Sweep, true) => t("Void Sweep"),
            (FormKind::SweptBlend, true) => t("Void Swept Blend"),
            (FormKind::Code, false) => t("Model by Code"),
            (FormKind::Code, true) => t("Void Model by Code"),
        };
        ui.label(RichText::new(what).strong());
        ui.add_space(6.0);
        if !s.kind.swept() {
            document::group(ui, msg!("Constraints"), |ui| {
                let (end, start) = match s.kind {
                    FormKind::Revolve => (msg!("End Angle"), msg!("Start Angle")),
                    FormKind::Blend => (msg!("Second End"), msg!("First End")),
                    _ => (msg!("Extrusion End"), msg!("Extrusion Start")),
                };
                for (label, text) in [(end, &mut s.to), (start, &mut s.from)] {
                    super::extrusion::end_row(ui, (s.kind != FormKind::Revolve).then_some(s.units), &formulas, label, text);
                }
            });
        }
        self.picked_properties(ui, ed);
        let Some(s) = ed.sketch.as_mut() else { return };
        document::group(ui, msg!("Materials and Finishes"), |ui| {
            let l = ui.label(t("Material"));
            let shown = if s.material.is_empty() { t("(none)").to_string() } else { s.material.clone() };
            let c = ComboBox::from_id_salt("sketch-material").selected_text(shown).width(120.0).truncate().show_ui(ui, |ui| {
                for m in &materials {
                    if ui.selectable_label(*m == s.material, if m.is_empty() { t("(none)") } else { m }).clicked() {
                        s.material.clone_from(m);
                    }
                }
            });
            c.response.labelled_by(l.id);
            ui.end_row();
        });
        document::group(ui, msg!("Identity Data"), |ui| {
            ui.label(t("Solid/Void"));
            ui.checkbox(&mut s.void, t("Void"));
            ui.end_row();
        });
    }
}
