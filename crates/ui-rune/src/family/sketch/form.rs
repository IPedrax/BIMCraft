//! A form being sketched (egui's `FormSketch`, `editor/sketch.rs`): which form (a new one, or one drawn again), what it is, the plane it is
//! drawn on, the lines of each of its sketches (an extrusion's or a revolve's profile, a Blend's base and top, a sweep's path and its
//! profiles), the Draw panel's tool and the points clicked so far, the typed Start and End, and the sketch's own history. It holds no
//! window and no model: the clicks are plane points (millimetres in the plane's own axes) that the app works out from the view.

use std::sync::Arc;

use bimcraft_core::curves::{self, Curve};
use bimcraft_core::draw::{self as shapes, Options, Shape};
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::sketch::{FormLine, Targets};
use bimcraft_core::family::{DimKind, Expr, FamilyDimension, PlaneRef};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Model;
use bimcraft_core::sketch::SketchLine;
use bimcraft_core::snap::{Found, Kind, Reach, Snaps, among};
use rune::TextEdit;

use super::lines::{Drag, Lines};
use crate::lang::t;

/// What marks a sketch line as a revolve's Axis Line while it is drawn: never kept, the form's axis line is marked its own way.
pub const AXIS: &str = "\u{0}axis";

/// How near a line, in points, a click picks it.
pub const REACH: f32 = 8.0;

/// The most steps a sketch's history keeps.
const STEPS: usize = 100;

/// The longest a typed number or formula is read.
const MAX_TEXT: usize = 200;

/// The shapes a form's Draw panel offers, in its order: lines and arcs, as Revit's Create Extrusion has them (no spline or ellipse);
/// Pick Lines is offered besides.
pub const GALLERY: [Shape; 9] = [
    Shape::Line,
    Shape::Rectangle,
    Shape::Inscribed,
    Shape::Circumscribed,
    Shape::Circle,
    Shape::Arc,
    Shape::CentreArc,
    Shape::TangentArc,
    Shape::Fillet,
];

/// Which of a form's sketches is on screen: its sketch (an extrusion's or a revolve's profile, a Blend's base, a sweep's path), a
/// Blend's top, a sweep's profile, a Swept Blend's second profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Main = 0,
    Top = 1,
    Profile = 2,
    End = 3,
}

impl Part {
    pub const ALL: [Part; 4] = [Part::Main, Part::Top, Part::Profile, Part::End];
}

/// Whether a line is the revolve's Axis Line.
pub fn is_axis(l: &SketchLine) -> bool {
    l.style.as_deref() == Some(AXIS)
}

/// A number as it is typed: whole when it is whole.
pub fn number_text(x: f64) -> String {
    let r = (x * 1e6).round() / 1e6;
    if r == r.trunc() && r.abs() < 1e15 { format!("{}", r as i64) } else { format!("{r}") }
}

/// A number or a formula, as typed.
pub fn expr_text(e: &Expr) -> String {
    match e {
        Expr::Number(x) => number_text(*x),
        Expr::Formula(f) => f.clone(),
    }
}

/// What was typed, as a number if it is one, else a formula; nothing is zero. Text past [`MAX_TEXT`] characters is cut.
pub fn text_expr(s: &str) -> Expr {
    let s: String = s.trim().chars().take(MAX_TEXT).collect();
    if s.is_empty() {
        return Expr::Number(0.0);
    }
    s.parse::<f64>().ok().filter(|x| x.is_finite()).map_or_else(|| Expr::Formula(s.clone()), Expr::Number)
}

/// The boxes of the sketch's bars, one each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SketchField {
    Depth,
    Sides,
    Radius,
    Offset,
}

/// The boxes the sketch's bars type into: the Depth, a polygon's sides, a fixed radius and Offset.
pub struct Fields {
    pub depth: TextEdit,
    pub sides: TextEdit,
    pub radius: TextEdit,
    pub offset: TextEdit,
}

/// The Dimension tool in hand while sketching: what it measures, and the first line picked of an Aligned one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimensioning {
    pub kind: DimKind,
    pub first: Option<Guid>,
}

/// A step of the sketch's own history: what a change while sketching may change, together.
#[derive(Clone, PartialEq)]
struct Snap {
    lines: [Vec<SketchLine>; 4],
    dims: Vec<FamilyDimension>,
}

pub struct FormSketch {
    /// The lines of the sketch on screen (`part`).
    pub lines: Lines,
    /// The form redrawn; none, a new one.
    pub index: Option<usize>,
    pub kind: FormKind,
    pub void: bool,
    /// Which of its sketches is on screen, in `lines`; the others' lines wait in `parts`, by [`Part`] (the one on screen's slot is empty).
    pub part: Part,
    pub parts: [Vec<SketchLine>; 4],
    /// Edit Vertices' Twist, a Blend's or a Swept Blend's.
    pub twist: i32,
    pub host: PlaneRef,
    /// Extrusion Start and End, or a revolve's Start and End Angle, as typed (a number or a formula).
    pub from: String,
    pub to: String,
    pub material: String,
    /// The Draw panel's shape; none, Modify: a click picks a line, a picked line's end drags.
    pub tool: Option<Shape>,
    /// Axis Line rather than Boundary Line: what is drawn is the revolve's axis.
    pub axis_tool: bool,
    /// The points clicked of the shape being drawn, and the last line's end and the way it ran there (Chain, Tangent End Arc).
    pub points: Vec<P2>,
    pub last: Option<(P2, P2)>,
    /// Fillet Arc's first line.
    pub fillet: Option<usize>,
    /// The Options Bar: a fixed radius on or off (its number and the polygon's sides and the Offset are in `fields`).
    pub radius_on: bool,
    /// Chain: a line or an arc drawn starts the next where it ends.
    pub chain: bool,
    pub fields: Fields,
    /// Where the cursor is on the plane, snapped, and what it snapped to.
    pub hover: Option<P2>,
    pub found: Option<Found>,
    /// What the sketch snaps to (`Family::sketch_targets`), and the draft's model and the type previewed it was found for (the model
    /// is kept, so its address is not another's, and an edit copies it rather than changing it under the key).
    pub targets: Option<(Arc<Model>, String, Targets)>,
    /// The form's GUID: its own when edited, a new one for a new form, so its lines can be named by a dimension before it is made.
    pub guid: Guid,
    /// The form's lines as the type previewed showed them when Edit began, each part's (by [`Part`]): a line that comes back there
    /// keeps its formulas.
    pub shown: [Vec<FormLine>; 4],
    /// Dimensions made while sketching: written at Finish with the form, dropped by Cancel.
    pub dims: Vec<FamilyDimension>,
    pub dimensioning: Option<Dimensioning>,
    seen: Option<Snap>,
    history: Vec<Snap>,
}

impl FormSketch {
    /// Sketch mode on: `lines` to begin with (its sketch: a profile, a Blend's base, a sweep's path), drawing with Line.
    pub fn new(
        index: Option<usize>,
        kind: FormKind,
        void: bool,
        host: PlaneRef,
        lines: Vec<SketchLine>,
        guid: Guid,
        chain: bool,
    ) -> FormSketch {
        let (from, to) = match kind {
            FormKind::Revolve => ("0", "360"),
            FormKind::Sweep | FormKind::SweptBlend | FormKind::Code => ("0", "0"),
            FormKind::Blend => ("0", "1000"),
            FormKind::Extrusion => ("0", "250"),
        };
        FormSketch {
            lines: Lines::new(lines),
            index,
            kind,
            void,
            part: Part::Main,
            parts: Default::default(),
            twist: 0,
            host,
            from: from.into(),
            to: to.into(),
            material: String::new(),
            tool: Some(Shape::Line),
            axis_tool: false,
            points: Vec::new(),
            last: None,
            fillet: None,
            radius_on: false,
            chain,
            fields: Fields {
                depth: TextEdit::new(""),
                sides: TextEdit::new("6"),
                radius: TextEdit::new("100"),
                offset: TextEdit::new("0"),
            },
            hover: None,
            found: None,
            targets: None,
            guid,
            shown: Default::default(),
            dims: Vec::new(),
            dimensioning: None,
            seen: None,
            history: Vec::new(),
        }
    }

    /// The Depth box shows the depth the sketch has now.
    pub fn sync_depth(&mut self) {
        self.fields.depth = TextEdit::new(self.depth_text());
    }

    /// The lines of part `p`, on screen or waiting.
    pub fn part_lines(&self, p: Part) -> &[SketchLine] {
        if p == self.part { &self.lines.lines } else { &self.parts[p as usize] }
    }

    /// Part `p` put on screen, the one there put by (its lines, its own Ctrl+Z gone with it); the tool back to Line.
    pub fn set_part(&mut self, p: Part) {
        if p == self.part {
            return;
        }
        let now = std::mem::take(&mut self.lines.lines);
        self.parts[self.part as usize] = now;
        let lines = std::mem::take(&mut self.parts[p as usize]);
        self.lines = Lines::new(lines);
        self.part = p;
        self.last = None;
        self.targets = None;
        self.set_tool(Some(Shape::Line), false);
    }

    /// What the sketch's history holds of it now.
    fn snap(&self) -> Snap {
        let mut lines = self.parts.clone();
        lines[self.part as usize] = self.lines.lines.clone();
        Snap { lines, dims: self.dims.clone() }
    }

    /// Notes the sketch if it is not as the last look saw it: the change is a step Ctrl+Z takes back.
    pub fn track(&mut self) {
        let now = self.snap();
        match self.seen.take() {
            Some(was) if was != now => {
                self.history.push(was);
                if self.history.len() > STEPS {
                    self.history.remove(0);
                }
            }
            _ => {}
        }
        self.seen = Some(now);
    }

    /// Ctrl+Z: the sketch as it was before its last change, its lines (every part's) and its dimensions together; false when there is
    /// none to take back.
    pub fn undo(&mut self) -> bool {
        self.track();
        let Some(was) = self.history.pop() else { return false };
        let Snap { mut lines, dims } = was.clone();
        self.lines.lines = std::mem::take(&mut lines[self.part as usize]);
        self.parts = lines;
        self.dims = dims;
        self.seen = Some(was);
        self.lines.changed();
        self.points.clear();
        self.dimensioning = self.dimensioning.map(|d| Dimensioning { first: None, ..d });
        true
    }

    /// What the contextual tab is called: Revit's words for the form and the part on screen, in English.
    pub fn title(&self) -> &'static str {
        let edit = self.index.is_some();
        match (self.kind, self.part, self.void) {
            (FormKind::Extrusion, _, false) if edit => "Modify | Edit Extrusion",
            (FormKind::Revolve, _, false) if edit => "Modify | Edit Revolve",
            (FormKind::Extrusion, _, true) if edit => "Modify | Edit Extrusion",
            (FormKind::Revolve, _, true) if edit => "Modify | Edit Revolve",
            (FormKind::Extrusion, _, false) => "Modify | Create Extrusion",
            (FormKind::Revolve, _, false) => "Modify | Create Revolve",
            (FormKind::Extrusion, _, true) => "Modify | Create Void Extrusion",
            (FormKind::Revolve, _, true) => "Modify | Create Void Revolve",
            (FormKind::Blend, Part::Top, false) => "Modify | Create Blend Top Boundary",
            (FormKind::Blend, Part::Top, true) => "Modify | Create Void Blend Top Boundary",
            (FormKind::Blend, _, false) => "Modify | Create Blend Base Boundary",
            (FormKind::Blend, _, true) => "Modify | Create Void Blend Base Boundary",
            (FormKind::Sweep, Part::Main, _) => "Modify | Sweep > Sketch Path",
            (FormKind::Sweep, _, _) => "Modify | Sweep > Edit Profile",
            (FormKind::SweptBlend, Part::Main, _) => "Modify | Swept Blend > Sketch Path",
            (FormKind::SweptBlend, Part::End, _) => "Modify | Swept Blend > Edit Profile 2",
            (FormKind::SweptBlend, _, _) => "Modify | Swept Blend > Edit Profile 1",
            // Never sketched (`edit_sketch` refuses it); named as its contextual tab is.
            (FormKind::Code, _, false) => "Modify | Model by Code",
            (FormKind::Code, _, true) => "Modify | Void Model by Code",
        }
    }

    /// The Depth as the Options Bar shows it: an extrusion's End less its Start, when both are numbers.
    pub fn depth_text(&self) -> String {
        let number = |s: &str| s.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        match (number(&self.from), number(&self.to)) {
            (Some(a), Some(b)) => number_text(b - a),
            _ => String::new(),
        }
    }

    /// Depth `d` typed: End is Start and `d` further. Refused where Start or End is a formula (it is tied to a parameter) and for a
    /// depth that is no number or past a hundred metres.
    pub fn set_depth(&mut self, d: f64) -> Result<(), String> {
        let start = self.from.trim().parse::<f64>().ok().filter(|x| x.is_finite());
        let tied = !self.to.trim().parse::<f64>().is_ok_and(f64::is_finite);
        match start {
            Some(a) if !tied && d.is_finite() && d.abs() <= 1e5 => {
                self.to = number_text(a + d);
                Ok(())
            }
            _ if tied => Err(t("This end is tied to a parameter or worked out by a formula: change it in Family Types.").to_string()),
            _ => Err(t("A depth is a length in mm.").to_string()),
        }
    }

    /// The lines of the profile: all but the axis.
    pub fn boundary(&self) -> Vec<SketchLine> {
        self.lines.lines.iter().filter(|l| !is_axis(l)).cloned().collect()
    }

    /// The Axis Line's ends.
    pub fn axis(&self) -> Option<[P2; 2]> {
        self.lines.lines.iter().find(|l| is_axis(l)).map(|l| [l.start(), l.end()])
    }

    /// The Options Bar's settings, as the Draw panel's shapes take them.
    pub fn options(&self) -> Options {
        let number = |s: &str| s.trim().parse::<f64>().ok().filter(|x| x.is_finite() && x.abs() <= 1e7);
        Options {
            sides: self.fields.sides.text.trim().parse::<usize>().unwrap_or(6).clamp(3, shapes::MAX_SIDES),
            radius: self.radius_on.then(|| number(&self.fields.radius.text)).flatten().filter(|r| *r > 0.0),
            offset: number(&self.fields.offset.text).unwrap_or(0.0),
        }
    }

    /// What the shape being drawn would make with the cursor at `cursor`.
    pub fn preview(&self, cursor: P2) -> Vec<Curve> {
        match self.tool {
            Some(Shape::Fillet | Shape::PickLines) | None => Vec::new(),
            _ if self.dimensioning.is_some() => Vec::new(),
            Some(shape) if self.points.is_empty() && shape.clicks(&self.options()) > 1 => Vec::new(),
            Some(shape) => shapes::preview(shape, &self.points, cursor, &self.options(), self.last.map(|l| l.1)),
        }
    }

    /// Whether the pointer is snapped now: while a shape is drawn or a line's end dragged.
    pub fn snapping(&self) -> bool {
        self.dimensioning.is_none()
            && (matches!(self.tool, Some(shape) if !matches!(shape, Shape::Fillet | Shape::PickLines)) || self.lines.drag.is_some())
    }

    /// Where a pointer at `raw` (a plane point) lands: on what the sketch snaps to, and on its own lines. `reach` mm round it; `square`
    /// (Shift) keeps the step from the last point horizontal or vertical.
    pub fn land(&self, raw: P2, reach: f64, snaps: &Snaps, square: bool) -> Found {
        let own: Vec<Curve> = self.lines.lines.iter().map(|l| l.curve.clone()).collect();
        let (traces, segments) = self.targets.as_ref().map(|(_, _, t)| (t.traces.as_slice(), t.segments.as_slice())).unwrap_or_default();
        among(traces, segments, &own, raw, Reach { point: reach, line: reach }, &self.points, square, snaps)
    }

    /// What the cursor snapped to now, if anything.
    pub fn snapped(&self) -> Option<Found> {
        self.found.filter(|f| f.kind != Kind::Free)
    }

    /// Curves drawn: the Axis Line (its first straight line) or lines of the profile, a polyline cut into its pieces. The next chained
    /// line starts at the last one's end.
    fn add(&mut self, made: Vec<Curve>) {
        if self.axis_tool {
            if let Some(c) = made.into_iter().find(|c| c.kind() == "line") {
                // The axis drawn again is the same line (its id and GUID), so what measures to it still does.
                let was = self.lines.lines.iter().find(|l| is_axis(l)).map(|l| (l.id, l.guid)).filter(|(_, g)| !g.is_nil());
                let (id, guid) = was.unwrap_or((0, Guid::new()));
                self.lines.lines.retain(|l| !is_axis(l));
                self.lines.lines.push(SketchLine { style: Some(AXIS.into()), id, guid, ..SketchLine::from(c) });
                self.lines.changed();
            }
            return;
        }
        for c in made {
            for piece in curves::explode(&c) {
                let end = piece.end();
                let way = piece.tangent(piece.domain().1);
                // A GUID of its own as it is drawn, so a dimension can name it while sketching.
                self.lines.add(SketchLine { guid: Guid::new(), ..SketchLine::from(piece) });
                self.last = Some((end, way));
            }
        }
    }

    /// A click at `p` on the plane: the next point of the shape (made once it has its points), or with Modify a line picked; `pick` is
    /// what Pick Lines finds there. What went wrong, if anything.
    pub fn click(&mut self, p: P2, reach: f64, shift: bool, pick: &dyn Fn() -> Result<Curve, String>) -> Option<String> {
        if !p.is_finite() {
            return None;
        }
        match self.tool {
            None => {
                match self.lines.line_at(p, reach) {
                    Some(i) if shift => {
                        if !self.lines.picked.remove(&i) {
                            self.lines.picked.insert(i);
                        }
                    }
                    Some(i) => self.lines.picked = [i].into(),
                    None => self.lines.picked.clear(),
                }
                None
            }
            Some(Shape::PickLines) => match pick() {
                Ok(c) => {
                    let by = self.options().offset;
                    self.add(vec![shapes::pick(&c, p, by).unwrap_or(c)]);
                    None
                }
                Err(e) => Some(e),
            },
            Some(Shape::Fillet) => {
                let i = self.lines.line_at(p, reach)?;
                match self.fillet.take() {
                    None => {
                        self.fillet = Some(i);
                        None
                    }
                    Some(first) if first != i => {
                        let radius = self.options().radius.unwrap_or(100.0);
                        let (Some(a), Some(b)) = (self.lines.lines.get(first), self.lines.lines.get(i)) else { return None };
                        match shapes::fillet_lines(&a.curve, &b.curve, radius) {
                            Some((la, arc, lb)) => {
                                let (ka, kb) = (a.clone(), b.clone());
                                if let Some(x) = self.lines.lines.get_mut(first) {
                                    *x = SketchLine { curve: la, ..ka };
                                }
                                if let Some(x) = self.lines.lines.get_mut(i) {
                                    *x = SketchLine { curve: lb, ..kb };
                                }
                                self.lines.add(SketchLine { guid: Guid::new(), ..SketchLine::from(arc) });
                                None
                            }
                            None => Some(t("These lines can't be rounded: pick two straight lines that meet.").to_string()),
                        }
                    }
                    Some(_) => None,
                }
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

    /// Escape: the dimension's first line, or the shape's points, let go; then the tool (Modify).
    pub fn escape(&mut self) {
        if let Some(d) = self.dimensioning {
            self.dimensioning = if d.first.is_some() { Some(Dimensioning { first: None, ..d }) } else { None };
            return;
        }
        if !self.points.is_empty() || self.fillet.is_some() {
            self.points.clear();
            self.fillet = None;
        } else {
            self.tool = None;
        }
    }

    /// The shape picked in the Draw panel, or Axis Line's.
    pub fn set_tool(&mut self, tool: Option<Shape>, axis: bool) {
        self.tool = tool;
        self.axis_tool = axis;
        self.points.clear();
        self.fillet = None;
        self.dimensioning = None;
    }

    /// The lines lit while a tool waits for its second pick: Fillet Arc's first line.
    pub fn lit(&self) -> Vec<usize> {
        self.fillet.into_iter().collect()
    }

    /// A drag of a picked line's end has begun at `g`, or is over.
    pub fn grip(&mut self, g: Option<P2>) {
        self.lines.drag = g.map(Drag::Grip);
    }
}
