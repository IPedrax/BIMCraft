//! Revit's Draw panel for detail lines, sketches and walls: which shape the next clicks draw (`bimcraft_core::draw`),
//! the Options Bar's Sides, Radius and Offset, what a click makes, and the preview under the cursor. Also Join into
//! Polyline and Explode Polyline on detail lines and sketch lines.

use bimcraft_i18n::msg;

use bimcraft_core::curves::{self, Curve, Fields};
use bimcraft_core::draw::{self, Options};
pub(crate) use bimcraft_core::draw::{Shape, element_curve};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Element, Id, Model, TOL};
use bimcraft_core::sketch::SketchLine;
use bimcraft_core::walls;
use egui::{Painter, PointerButton, Pos2, Rect, Response, Shape as Paint, Stroke, StrokeKind, TextEdit, Ui, vec2};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::sketch::picked_face;
use crate::style::{canvas_pal, pal};
use crate::{BimApp, Status, Tool, panel, small_button};

/// What Trim/Extend says of a line with no end.
pub(crate) const CLOSED: &str =
    msg!("A closed line, such as a whole ellipse or a circle, has no end to trim or extend: split it first, or trim to it.");

/// What a Draw panel draws for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Detail lines, in the view.
    Detail,
    /// Sketch lines, in sketch mode.
    Sketch,
    /// Walls, by their location lines.
    Wall,
}

/// Whether `id` is a line drawn by hand, which Trim, Split, Offset, Fillet Arc and its grips edit: a detail line or an area line.
pub(crate) fn drafted(m: &Model, id: Id) -> bool {
    matches!(m.elements.get(id), Some(Element::DetailLine(_) | Element::AreaLine(_)))
}

/// A line picked for Fillet Arc: a detail line, or a sketch line by its place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picked {
    Element(Id),
    Sketch(usize),
}

/// A number typed in the Options Bar for a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    Sides,
    Radius,
    Offset,
    Width,
    ArcLength,
}

/// A single-line field `width` wide, its text in the error colour while `bad`.
fn field(text: &mut String, width: f32, bad: bool) -> TextEdit<'_> {
    let edit = TextEdit::singleline(text).desired_width(width);
    if bad { edit.text_color(pal().error) } else { edit }
}

/// What Align lined up: element `id`'s line, now along `reference`, the line of element `to` where one was picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlignLock {
    pub id: Id,
    pub to: Option<Id>,
    pub reference: (P2, P2),
    pub line: (P2, P2),
}

/// The shapes' state: which each target draws, the Options Bar's settings as typed, the line before (for a tangent arc),
/// and the lines picked for a fillet.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// The first row the ribbon's Draw gallery shows, as its arrows scrolled it.
    pub gallery_top: usize,
    pub detail: Shape,
    pub sketch: Shape,
    pub wall: Shape,
    /// What the Reference Plane tool does with a click: Line, its two ends, or Pick Lines, along the line under it.
    pub datum: Shape,
    pub sides: String,
    pub radius_on: bool,
    pub radius: String,
    pub offset: String,
    /// The Options Bar's Offset on the other side, as Space flips it while a shape is drawn.
    pub offset_flip: bool,
    /// Where the last line drawn ended, and the way it ran there.
    pub last: Option<(P2, P2)>,
    /// Fillet Arc's first line, then its second, each where it was picked.
    pub fillet: Vec<(Picked, P2)>,
    /// The selected detail line's handle being dragged: the line, and where the handle was.
    pub grip: Option<(Id, P2)>,
    /// Revit's Insulation: the Detail Line tool draws batt insulation this wide, as typed, instead of lines.
    pub insulation: Option<String>,
    /// Revit's Revision Cloud: the Detail Line tool draws clouds of arcs this long, as typed (blank, as long on paper as the
    /// project says), of this revision (none, the last not issued).
    pub cloud: Option<(String, Option<Guid>)>,
    /// The Detail Line tool draws area lines, on the area plan on screen (`areas.rs`).
    pub area: bool,
    /// The Callout tool's scale, `1 : detail_scale`, and the name and number its view takes.
    pub detail_scale: String,
    pub detail_name: String,
    pub detail_number: String,
    /// The Callout tool's reference: on, its mark opens `detail_target`, a drafting view, and makes no view of its own.
    pub detail_reference: bool,
    pub detail_target: String,
    /// The Section tool's reference: on, the line drawn is a mark that opens section `section_target`, and no view of its own.
    pub section_reference: bool,
    pub section_target: Option<Id>,
    /// While sketching, Trim/Extend's first line (or boundary) picked, and where.
    pub trim: Option<(usize, P2)>,
    /// Align's reference owner: a model element or a line of the active sketch.
    pub align_reference: Option<Picked>,
    /// What Align last lined up, while its padlock is offered: a click on it locks the two lines together.
    pub align_lock: Option<AlignLock>,
    /// In a section or an elevation, what Align's reference is a line of, for a lock to follow: none of a pattern's own line.
    pub pattern_to: Option<bimcraft_core::model::Reference>,
    /// The pattern whose own line is that reference.
    pub pattern_from: Option<(Id, bimcraft_core::fills::lock::Place)>,
    /// The pattern Align laid last, and what it can be locked to: that line.
    pub pattern_offer: Option<(Id, bimcraft_core::model::Reference, (P2, P2))>,
    /// The Options Bar's Show Centre: new detail arcs and circles take a centre mark.
    pub centre_mark: bool,
    /// Which of a shape's numbers is being typed (a rectangle's width, 0, or height, 1), and what's typed in the other.
    pub field: usize,
    pub other: String,
    /// The reading has a field in hand: `Tab` armed it, or a digit was typed into it. The pill boxes it.
    pub armed: bool,
    /// What the armed field holds is selected, as a text field's is: the next digit replaces it rather than appending.
    pub selected: bool,
}

impl Default for Drawing {
    fn default() -> Drawing {
        Drawing {
            gallery_top: 0,
            detail: Shape::Line,
            sketch: Shape::Line,
            wall: Shape::Line,
            datum: Shape::Line,
            sides: "6".into(),
            radius_on: false,
            radius: "1000".into(),
            offset: "0".into(),
            offset_flip: false,
            last: None,
            fillet: Vec::new(),
            grip: None,
            trim: None,
            align_reference: None,
            align_lock: None,
            pattern_to: None,
            pattern_from: None,
            pattern_offer: None,
            insulation: None,
            cloud: None,
            area: false,
            detail_scale: "5".into(),
            detail_name: String::new(),
            detail_number: String::new(),
            detail_reference: false,
            detail_target: String::new(),
            section_reference: false,
            section_target: None,
            centre_mark: false,
            field: 0,
            other: String::new(),
            armed: false,
            selected: false,
        }
    }
}

/// The line from `a` to `b`, `by` mm to its left (to its right when negative): Line with the Options Bar's Offset.
pub fn offset_line(a: P2, b: P2, by: f64) -> [P2; 2] {
    let n = (b - a).unit().perp() * by;
    [a + n, b + n]
}

/// A Draw panel's shapes, a small button each, in two rows as Revit's are (the first row the longer): what every sketch's
/// Draw panel lays out, a project's and the Family Editor's alike, so it is two rows high wherever it is. `on` says which is
/// pressed; `extra` adds buttons at the end of the second row (Pick Walls). The shape clicked, if one was.
pub(crate) fn shape_rows(
    ui: &mut egui::Ui,
    shapes: &[Shape],
    on: impl Fn(Shape) -> bool,
    extra: impl FnOnce(&mut egui::Ui),
) -> Option<Shape> {
    let mut picked = None;
    let mut extra = Some(extra);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let half = shapes.len().div_ceil(2).max(1);
        let rows: Vec<&[Shape]> = shapes.chunks(half).chain(std::iter::repeat_n(&[][..], 2)).take(2).collect();
        for (k, row) in rows.into_iter().enumerate() {
            // In BIMCraft's Tools palette each button is a row of the column, so a row side by side is one under another.
            crate::clipboard::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for &s in row {
                    if small_button(ui, icon(s), s.label(), on(s), tip(s)).clicked() {
                        picked = Some(s);
                    }
                }
                if k == 1
                    && let Some(extra) = extra.take()
                {
                    extra(ui);
                }
            });
        }
    });
    picked
}

/// What the status bar asks for next with `shape` in hand and `n` points of it clicked, its `radius` typed or not: every tool
/// that draws the Draw panel's shapes says the same. None for a line and a fillet, which each tool says its own of.
pub(crate) fn points_prompt(shape: Shape, n: usize, radius: bool) -> Option<&'static str> {
    Some(match (shape, n) {
        (Shape::Line | Shape::Fillet, _) => return None,
        (Shape::Rectangle, 0) => msg!("Click a corner of the rectangle."),
        (Shape::Rectangle, _) => msg!("Click the opposite corner. Esc cancels."),
        (Shape::Inscribed | Shape::Circumscribed | Shape::Circle, 0) => msg!("Click the centre."),
        (Shape::Inscribed, _) => msg!("Click where a corner goes. Esc cancels."),
        (Shape::Circumscribed, _) => msg!("Click where the middle of a side goes. Esc cancels."),
        (Shape::Circle, _) if !radius => msg!("Click a point on the circle. Esc cancels."),
        (Shape::Circle, _) => "Click the centre.",
        (Shape::Arc, 0) => msg!("Click where the arc starts."),
        (Shape::Arc, 1) => msg!("Click where the arc ends."),
        (Shape::Arc, _) => msg!("Click a point the arc passes through. Esc cancels."),
        (Shape::CentreArc, 0) => msg!("Click the arc's centre."),
        (Shape::CentreArc, 1) => "Click where the arc starts.",
        (Shape::CentreArc, _) => msg!("Click where the arc ends, the shorter way round. Esc cancels."),
        (Shape::TangentArc, 0) => msg!("Click the end of a line: the arc leaves it the way the line ran."),
        (Shape::TangentArc, _) => msg!("Click where the arc ends. Esc cancels."),
        (Shape::Spline, 0) => msg!("Click the spline's first control point."),
        (Shape::Spline, _) => msg!("Click its next control point; Enter finishes it. Esc cancels."),
        (Shape::FitSpline, 0) => msg!("Click the first point the spline passes through."),
        (Shape::FitSpline, _) => msg!("Click the next point it passes through; Enter finishes it. Esc cancels."),
        (Shape::Ellipse, 0) => msg!("Click the ellipse's centre."),
        (Shape::Ellipse, 1) => msg!("Click the end of its first axis."),
        (Shape::Ellipse, _) => msg!("Click how far its other axis reaches. Esc cancels."),
        (Shape::PartialEllipse, 0) => msg!("Click one end of its axis."),
        (Shape::PartialEllipse, 1) => msg!("Click the other end."),
        (Shape::PartialEllipse, _) => msg!("Click how far it bulges, on the side it goes. Esc cancels."),
        (Shape::Polyline, 0) => msg!("Click where the polyline starts."),
        (Shape::Polyline, _) => msg!("Click its next point; Enter finishes it, the first point again closes it. Esc cancels."),
        (Shape::PickLines, _) => msg!("Click a line, a wall or a grid to draw along it."),
        (Shape::PickFaces, _) => msg!("Click a face of a mass: a wall stands on it."),
    })
}

/// The icon a shape's button shows.
pub fn icon(s: Shape) -> Icon {
    match s {
        Shape::Line => Icon::Line,
        Shape::Rectangle => Icon::Rectangle,
        Shape::Inscribed => Icon::Inscribed,
        Shape::Circumscribed => Icon::Circumscribed,
        Shape::Circle => Icon::Circle,
        Shape::Arc => Icon::Arc,
        Shape::CentreArc => Icon::CentreArc,
        Shape::TangentArc => Icon::TangentArc,
        Shape::Fillet => Icon::Fillet,
        Shape::Spline => Icon::Spline,
        Shape::FitSpline => Icon::FitSpline,
        Shape::Ellipse => Icon::Ellipse,
        Shape::PartialEllipse => Icon::PartialEllipse,
        Shape::Polyline => Icon::Polyline,
        Shape::PickLines => Icon::PickLines,
        Shape::PickFaces => Icon::PickFaces,
    }
}

/// What a shape's button says it does.
pub fn tip(s: Shape) -> &'static str {
    match s {
        Shape::Line => msg!("Line: a line between each two points clicked"),
        Shape::Rectangle => msg!("Rectangle: four lines between two opposite corners"),
        Shape::Inscribed => msg!("Inscribed Polygon: click its centre, then a corner; Sides on the Options Bar"),
        Shape::Circumscribed => msg!("Circumscribed Polygon: click its centre, then the middle of a side; Sides on the Options Bar"),
        Shape::Circle => msg!("Circle: click its centre, then a point on it (or only its centre, with Radius)"),
        Shape::Arc => msg!("Start-End-Radius Arc: click its start, its end, then a point it passes through"),
        Shape::CentreArc => msg!("Center-ends Arc: click its centre, its start, then where it ends"),
        Shape::TangentArc => msg!("Tangent End Arc: click the end of a line, then where the arc ends; it leaves the way the line ran"),
        Shape::Fillet => msg!("Fillet Arc: pick two lines, then click to size the arc (or set its Radius); the lines are cut back to it"),
        Shape::Spline => msg!("Spline: click its control points; Enter finishes it"),
        Shape::FitSpline => msg!("Spline Through Points: click the points it passes through; Enter finishes it"),
        Shape::Ellipse => msg!("Ellipse: click its centre, the end of one axis, then how far the other reaches"),
        Shape::PartialEllipse => msg!("Partial Ellipse: click the ends of its axis, then how far it bulges"),
        Shape::Polyline => msg!("Polyline: one line through every point clicked; Enter finishes it, the first point again closes it"),
        Shape::PickLines => msg!("Pick Lines: click a line, a wall or a grid to draw along it (beside it, with Offset)"),
        Shape::PickFaces => msg!("Pick Faces: click a face of a mass for a wall on it, as tall as the mass"),
    }
}

impl BimApp {
    /// What the tool in hand draws for.
    pub(crate) fn target(&self) -> Option<Target> {
        match self.tool {
            Tool::DetailLine(_) => Some(Target::Detail),
            Tool::SketchLine(_) if self.sketch.is_some() => Some(Target::Sketch),
            Tool::Wall(_) => Some(Target::Wall),
            _ => None,
        }
    }

    /// The shape the tool in hand draws: Line for one that draws none.
    pub(crate) fn shape(&self) -> Shape {
        match self.target() {
            Some(Target::Detail) => self.drawing.detail,
            Some(Target::Sketch) => self.drawing.sketch,
            Some(Target::Wall) => self.drawing.wall,
            // A reference plane is no chain of points: its tool keeps its two clicks, and picks a line when asked.
            None if self.datum_tool() => self.drawing.datum,
            None => Shape::Line,
        }
    }

    /// The shape `target` draws from now, its points so far dropped: a chain going on from where it is.
    pub(crate) fn set_shape(&mut self, target: Target, shape: Shape) {
        if target == Target::Sketch && self.editing_roof_profile() && !matches!(shape, Shape::Line | Shape::Polyline) {
            self.status = Status {
                text: crate::lang::t("An extrusion roof profile supports straight lines and polylines").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        if target == Target::Sketch && self.editing_curtain_profile() && !crate::profile::straight(shape) {
            self.status = Status {
                text: crate::lang::t("A curtain wall's profile takes straight lines only: its grid is cut along them").into(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        // A Draw tool is a tool of its own: Walls' Outline's Options Bar closes and the shape takes over.
        self.leave_walls_outline();
        let slot = match target {
            Target::Detail => &mut self.drawing.detail,
            Target::Sketch => &mut self.drawing.sketch,
            Target::Wall => &mut self.drawing.wall,
        };
        let was = std::mem::replace(slot, shape);
        self.drawing.fillet.clear();
        // What was typed was for the shape that's gone: its fields and its length.
        self.clear_typed();
        self.from_snap = None;
        let keep = if was.chains() && shape.chains() { self.points().and_then(|p| p.last().copied()) } else { None };
        if let Some(points) = self.points_mut() {
            *points = keep.into_iter().collect();
        }
        // A shape picked while Pick Walls is on: area lines are drawn again.
        if self.tool == Tool::AreaWalls {
            self.tool = Tool::DetailLine(Vec::new());
        }
        if target == Target::Sketch && !matches!(self.tool, Tool::SketchLine(_)) {
            self.tool = Tool::SketchLine(keep.into_iter().collect());
        }
    }

    /// The points the tool in hand has had clicked.
    pub(crate) fn points(&self) -> Option<&Vec<P2>> {
        match &self.tool {
            Tool::DetailLine(p) | Tool::SketchLine(p) | Tool::Wall(p) => Some(p),
            _ => None,
        }
    }

    fn points_mut(&mut self) -> Option<&mut Vec<P2>> {
        match &mut self.tool {
            Tool::DetailLine(p) | Tool::SketchLine(p) | Tool::Wall(p) => Some(p),
            _ => None,
        }
    }

    /// The Options Bar's settings, read from what's typed.
    pub(crate) fn draw_options(&self) -> Options {
        let units = self.session.model.units;
        let sides = self.drawing.sides.trim().parse::<usize>().unwrap_or(6).clamp(3, draw::MAX_SIDES);
        let radius = self.drawing.radius_on.then(|| units.parse(&self.drawing.radius)).flatten().filter(|r| *r > TOL);
        let offset = units.parse(&self.drawing.offset).filter(|o| o.is_finite()).unwrap_or(0.0);
        let offset = if self.drawing.offset_flip { -offset } else { offset };
        Options { sides, radius, offset }
    }

    /// The first field of the Options Bar that the shape in hand takes and that holds something it can't read: [`draw_options`]
    /// reads such a field as its default for the preview, but a click that would make something from it is refused.
    fn unreadable(&self) -> Option<(Field, &str)> {
        let (shape, d, units) = (self.shape(), &self.drawing, self.session.model.units);
        let length = |text: &str| units.parse(text).is_none_or(|v| !v.is_finite() || v <= 0.0);
        let polygon = matches!(shape, Shape::Inscribed | Shape::Circumscribed);
        if polygon && d.sides.trim().parse::<usize>().is_err() {
            return Some((Field::Sides, &d.sides));
        }
        if d.radius_on && (polygon || matches!(shape, Shape::Circle | Shape::Fillet)) && length(&d.radius) {
            return Some((Field::Radius, &d.radius));
        }
        // A blank Offset is none; one that isn't a length (it may be negative, to the other side) is a mistake.
        let offsets = shape.takes_offset();
        if offsets && !d.offset.trim().is_empty() && units.parse(&d.offset).is_none_or(|o| !o.is_finite()) {
            return Some((Field::Offset, &d.offset));
        }
        if d.insulation.is_some() || d.cloud.is_some() {
            match (&d.insulation, &d.cloud) {
                (Some(w), _) if length(w) => return Some((Field::Width, w)),
                (_, Some((arc, _))) if !arc.trim().is_empty() && length(arc) => return Some((Field::ArcLength, arc)),
                _ => {}
            }
        }
        None
    }

    /// What's wrong with the Options Bar for the shape in hand: which field, and what's in it.
    pub(crate) fn options_error(&self) -> Option<String> {
        if self.drawing.cloud.is_some() && self.central.as_ref().is_some_and(|p| p.stale_revision(&self.session.model)) {
            return Some(t("Choose an open revision").to_string());
        }
        let (field, text) = self.unreadable()?;
        let (label, said) = match field {
            Field::Sides => ("Sides:", tf("`{}` is not a number of sides", &[text.trim()])),
            Field::Radius => ("Radius:", tf("`{}` is not a length", &[text.trim()])),
            Field::Offset => ("Offset:", tf("`{}` is not a length", &[text.trim()])),
            Field::Width => ("Width:", tf("`{}` is not a length", &[text.trim()])),
            Field::ArcLength => ("Arc Length:", tf("`{}` is not a length", &[text.trim()])),
        };
        Some(format!("{} {said}", t(label)))
    }

    /// Whether the Options Bar holds something unreadable for the shape in hand, said in the status bar: a click that would
    /// make something from it makes nothing.
    pub(crate) fn options_refused(&mut self) -> bool {
        match self.options_error() {
            Some(text) => {
                self.status = Status { text, error: true, folders: Vec::new() };
                true
            }
            None => false,
        }
    }

    /// The Draw panel for `target`: a button for each shape it draws, two rows of them, or a gallery for a sketch, as Revit's are.
    pub(crate) fn draw_panel(&mut self, ui: &mut Ui, target: Target) {
        let profile = target == Target::Sketch && self.editing_roof_profile();
        // A curtain wall's profile: straight lines only, as its grid is cut along them.
        let curtain = target == Target::Sketch && self.editing_curtain_profile();
        let shapes: Vec<Shape> = Shape::ALL
            .into_iter()
            .filter(|s| !profile || matches!(s, Shape::Line | Shape::Polyline))
            .filter(|s| !curtain || crate::profile::straight(*s))
            .filter(|s| match target {
                Target::Wall => s.for_walls(),
                Target::Detail | Target::Sketch => s.for_lines(),
            })
            .collect();
        let now = match target {
            Target::Detail => self.drawing.detail,
            Target::Sketch => self.drawing.sketch,
            Target::Wall => self.drawing.wall,
        };
        let picking_walls = matches!(self.tool, Tool::SketchPick);
        let picking_roofs = matches!(self.tool, Tool::SketchPickRoof);
        let soffit = target == Target::Sketch && self.sketching_soffit();
        // The shape in hand shows pressed while its tool draws: Wall and Detail Line show their panel only while they are in
        // hand, and a sketch's lines are drawn while Sketch Line is (Pick Walls and Modify draw none).
        let drawing = match target {
            Target::Sketch => matches!(self.tool, Tool::SketchLine(_)),
            Target::Wall => matches!(self.tool, Tool::Wall(_)),
            Target::Detail => matches!(self.tool, Tool::DetailLine(_)),
        };
        let arrowing = soffit && matches!(self.tool, Tool::SlopeArrow(_));
        let palette = crate::ribbon::in_palette();
        let gallery = target == Target::Sketch && !profile && !curtain && !crate::ribbon::listing();
        panel(ui, msg!("Draw"), |ui| {
            // A soffit's Draw panel starts with Revit's Boundary Line and Slope Arrow, one over the other.
            if soffit {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let tip = msg!("Boundary Line: sketch the soffit's outline, and any openings in it");
                    if crate::stacked_button(ui, Icon::Line, msg!("Boundary Line"), !arrowing, tip).clicked() {
                        self.leave_walls_outline();
                        self.tool = Tool::SketchLine(Vec::new());
                    }
                    let tip = msg!("Slope Arrow: click its tail, then its head; the soffit rises toward it at the Options Bar's slope");
                    if crate::stacked_button(ui, Icon::SlopeArrow, msg!("Slope Arrow"), arrowing, tip).clicked() {
                        self.leave_walls_outline();
                        self.tool = Tool::SlopeArrow(None);
                    }
                    // In BIMCraft's Tools palette the picks most soffits are drawn with come next, above the fold; the
                    // ribbon keeps them at the gallery's end, as Revit's.
                    if palette {
                        self.soffit_picks(ui, picking_walls, picking_roofs);
                    }
                });
                // The two modes set apart from the shapes, as Revit's Draw panel has them.
                if !palette {
                    ui.add_space(6.0);
                }
            }
            // On the ribbon a sketch's shapes are Revit's Draw gallery: five across, three rows in a well, the rest a scroll away.
            // Its rows are Revit's: lines and polygons; arcs and Spline; ellipses and the picks; then what Revit hasn't.
            if gallery {
                #[derive(Clone, Copy)]
                enum Cell {
                    Shape(Shape),
                    Walls,
                    Roofs,
                }
                let late = |s: &Shape| matches!(s, Shape::FitSpline | Shape::Polyline);
                let mut cells: Vec<Option<Cell>> = shapes.iter().copied().filter(|s| !late(s)).map(|s| Some(Cell::Shape(s))).collect();
                cells.push(Some(Cell::Walls));
                if soffit {
                    cells.push(Some(Cell::Roofs));
                }
                // What Revit's gallery hasn't starts a row of its own, a scroll away.
                cells.resize(cells.len().next_multiple_of(crate::ribbon::GALLERY.0), None);
                cells.extend(shapes.iter().copied().filter(late).map(|s| Some(Cell::Shape(s))));
                let mut top = self.drawing.gallery_top;
                let scroll = (msg!("Scroll the Draw gallery up"), msg!("Scroll the Draw gallery down"));
                crate::ribbon::gallery(ui, scroll, cells.len(), &mut top, |ui, k| match cells.get(k).copied().flatten() {
                    Some(Cell::Shape(s)) => {
                        let on = s == now && !picking_walls && !picking_roofs && !arrowing && drawing;
                        if small_button(ui, icon(s), s.label(), on, tip(s)).clicked() {
                            self.set_shape(target, s);
                        }
                    }
                    Some(Cell::Walls) => self.pick_walls_button(ui, picking_walls),
                    Some(Cell::Roofs) => self.pick_roof_edges_button(ui, picking_roofs),
                    None => {}
                });
                self.drawing.gallery_top = top;
                return;
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let half = shapes.len().div_ceil(2).max(1);
                for (k, row) in shapes.chunks(half).enumerate() {
                    // In BIMCraft's Tools palette each button is a row of the column, so a row side by side is one under another.
                    crate::clipboard::row(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        for &s in row {
                            let on = s == now && !picking_walls && !picking_roofs && !arrowing && drawing;
                            if small_button(ui, icon(s), s.label(), on, tip(s)).clicked() {
                                self.set_shape(target, s);
                            }
                        }
                        if soffit && k == 1 && !palette {
                            self.soffit_picks(ui, picking_walls, picking_roofs);
                        } else if target == Target::Sketch && k == 1 && !profile && !curtain && !soffit {
                            self.pick_walls_button(ui, picking_walls);
                        }
                    });
                }
            });
        });
    }

    /// Pick Walls: a tool of its own, so Walls' Outline's Options Bar closes.
    fn pick_walls_button(&mut self, ui: &mut Ui, on: bool) {
        let tip = msg!("Pick Walls: a boundary line along each wall clicked");
        if small_button(ui, Icon::PickWalls, "Pick Walls", on, tip).clicked() {
            self.leave_walls_outline();
            self.tool = Tool::SketchPick;
        }
    }

    /// A soffit's picks: Pick Walls, and Pick Roof Edges, as Revit's, whose lines lock to the roof's edges.
    fn soffit_picks(&mut self, ui: &mut Ui, walls: bool, roofs: bool) {
        self.pick_walls_button(ui, walls);
        self.pick_roof_edges_button(ui, roofs);
    }

    /// Pick Roof Edges, a soffit's: a boundary line along each roof edge clicked, locked to it.
    fn pick_roof_edges_button(&mut self, ui: &mut Ui, roofs: bool) {
        let tip = msg!("Pick Roof Edges: a boundary line along each roof edge clicked, locked to it");
        if small_button(ui, Icon::PickRoofEdges, "Pick Roof Edges", roofs, tip).clicked() {
            self.leave_walls_outline();
            self.tool = Tool::SketchPickRoof;
        }
    }

    /// Whether the tool in hand lays one straight line in plan, by two clicks or along a line picked: a reference plane, a grid,
    /// a room separation line. Each has [`Self::datum_panel`] on its green tab.
    pub(crate) fn datum_tool(&self) -> bool {
        matches!(self.tool, Tool::ReferencePlane(_) | Tool::Grid(_) | Tool::RoomSeparator(_))
    }

    /// The Draw panel of a reference plane, a grid or a room separation line, after the Modify tab's own panels: a line by
    /// its two ends, or along one picked, beside it by Offset. Each is straight, so no other shape is offered.
    pub(crate) fn datum_panel(&mut self, ui: &mut Ui) {
        // Kept whole while the tab makes room: it is what the tool came for, and the Modify tab's own panels fold first.
        crate::ribbon::kept(ui, msg!("Draw"), |ui| {
            for (s, tip) in [
                (Shape::Line, msg!("Line: click the line's two ends")),
                (Shape::PickLines, msg!("Pick Lines: click a straight line, a wall or a grid to run along it (beside it, with Offset)")),
            ] {
                if crate::big_button(ui, icon(s), s.label(), self.drawing.datum == s, tip).clicked() {
                    self.drawing.datum = s;
                    // A line half drawn is let go.
                    if let Tool::ReferencePlane(start) | Tool::Grid(start) | Tool::RoomSeparator(start) = &mut self.tool {
                        *start = None;
                    }
                    self.clear_typed();
                }
            }
            // On the ribbon the offset stands with what it belongs to; the Tools palette's rows leave it to the Options Bar.
            if !crate::ribbon::in_palette() {
                self.datum_offset(ui);
            }
        });
    }

    /// Pick Lines' Offset for [`Self::datum_tool`]'s line: how far beside the picked line it runs, on the side clicked.
    pub(crate) fn datum_offset(&mut self, ui: &mut Ui) {
        if self.drawing.datum != Shape::PickLines {
            return;
        }
        let bad = self.unreadable().is_some_and(|(f, _)| f == Field::Offset);
        let l = ui.label(t("Offset:"));
        let edit = field(&mut self.drawing.offset, 70.0, bad).id(egui::Id::unique("draw-offset"));
        ui.add(edit).labelled_by(l.id);
    }

    /// The two ends of a picked line a plane, a grid or a separation line can run along: a straight one's.
    pub(crate) fn straight_ends(c: &Curve) -> Option<(P2, P2)> {
        match c {
            Curve::Poly { points, arcs, closed: false } if points.len() == 2 && arcs.iter().all(|a| *a == 0.0) => {
                Some((points[0], points[1]))
            }
            _ => None,
        }
    }

    /// The Options Bar's Sides, Radius and Offset, for the shapes that take them.
    pub(crate) fn shape_options(&mut self, ui: &mut Ui) {
        let shape = self.shape();
        // What the shape can't read is in the error colour.
        let bad = self.unreadable().map(|(f, _)| f);
        if matches!(shape, Shape::Inscribed | Shape::Circumscribed) {
            let l = ui.label(t("Sides:"));
            ui.add(field(&mut self.drawing.sides, 40.0, bad == Some(Field::Sides))).labelled_by(l.id);
        }
        if matches!(shape, Shape::Inscribed | Shape::Circumscribed | Shape::Circle | Shape::Fillet) {
            ui.checkbox(&mut self.drawing.radius_on, t("Radius:"));
            let r = ui.add_enabled(self.drawing.radius_on, field(&mut self.drawing.radius, 70.0, bad == Some(Field::Radius)));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, t("Radius")));
        }
        // A detail arc or circle can mark its centre, as Revit's Center Mark Visible.
        let round = matches!(shape, Shape::Circle | Shape::Arc | Shape::CentreArc | Shape::TangentArc);
        if round && self.target() == Some(Target::Detail) && !self.drawing.area {
            ui.checkbox(&mut self.drawing.centre_mark, t("Show Centre"));
        }
        if shape.takes_offset() {
            let l = ui.label(t("Offset:"));
            let edit = field(&mut self.drawing.offset, 70.0, bad == Some(Field::Offset)).id(egui::Id::unique("draw-offset"));
            ui.add(edit).labelled_by(l.id);
        }
    }

    /// The way the line before ran where it ended at `p`, for a tangent arc: the last one drawn, else any detail line,
    /// sketch line or wall ending (or starting) there.
    pub(crate) fn tangent_at(&self, p: P2) -> Option<P2> {
        if let Some((end, dir)) = self.drawing.last
            && end.dist(p) <= TOL
        {
            return Some(dir);
        }
        let mut curves: Vec<Curve> = Vec::new();
        if let Some(sk) = &self.sketch {
            curves.extend(sk.lines.iter().map(|l| l.curve.clone()));
        }
        let m = &self.session.model;
        curves.extend(m.elements.iter().filter_map(|(id, e)| {
            matches!(e, Element::DetailLine(_) | Element::AreaLine(_) | Element::Wall(_)).then(|| draw::element_curve(m, *id)).flatten()
        }));
        curves.iter().find_map(|c| {
            let (t0, t1) = c.domain();
            if c.end().dist(p) <= TOL {
                Some(c.tangent(t1))
            } else if c.start().dist(p) <= TOL {
                Some(c.tangent(t0) * -1.0)
            } else {
                None
            }
        })
    }

    /// A click at `p` of a shape drawn point by point (all but Line, Fillet Arc and Pick Lines): what it makes once it
    /// has its points, which then start over, a chain going on from its end. Spline and Polyline gather points until
    /// [`BimApp::finish_shape`].
    pub(crate) fn shape_click(&mut self, p: P2) -> Option<Vec<Curve>> {
        if self.options_refused() {
            return None;
        }
        let (shape, o) = (self.shape(), self.draw_options());
        let tangent = self.points().and_then(|pts| pts.first().copied()).or(Some(p)).and_then(|start| self.tangent_at(start));
        if shape == Shape::TangentArc && self.points().is_some_and(Vec::is_empty) && self.tangent_at(p).is_none() {
            self.status =
                Status { text: t("Tangent End Arc starts at the end of a line: click one.").into(), error: true, folders: Vec::new() };
            return None;
        }
        let chain = match self.target() {
            Some(Target::Wall) => self.chain,
            Some(Target::Detail) => self.line_chain,
            _ => true,
        };
        let points = self.points_mut()?;
        if points.last().is_some_and(|q| q.dist(p) <= TOL) && !(shape == Shape::Polyline && points.len() >= 3) {
            return None;
        }
        points.push(p);
        if shape.open_ended() {
            // A polyline back on its first point closes and is made.
            let closes = shape == Shape::Polyline && points.len() > 3 && points.first().is_some_and(|f| f.dist(p) <= TOL);
            return if closes { self.finish_shape() } else { None };
        }
        if points.len() < shape.clicks(&o) {
            return None;
        }
        let made = draw::make(shape, points, &o, tangent);
        match &made {
            Some(curves) => {
                // Where it ended, as clicked when it ends on a point clicked.
                let end = curves.last().map(|c| {
                    let e = c.end();
                    (points.iter().copied().find(|q| q.dist(e) < 1e-6).unwrap_or(e), c.tangent(c.domain().1))
                });
                points.clear();
                if chain
                    && shape.chains()
                    && let Some((e, _)) = end
                {
                    points.push(e);
                }
                self.drawing.last = end;
            }
            // Points that make nothing (on each other, in a line): the last is taken back.
            None => {
                points.pop();
            }
        }
        made
    }

    /// Enter with Spline, Spline Through Points or Polyline: what the points clicked make, and the points dropped.
    pub(crate) fn finish_shape(&mut self) -> Option<Vec<Curve>> {
        let (shape, o) = (self.shape(), self.draw_options());
        if !shape.open_ended() || self.options_refused() {
            return None;
        }
        let points = std::mem::take(self.points_mut()?);
        let made = draw::make(shape, &points, &o, None);
        self.drawing.last = made.as_ref().and_then(|c| c.last()).map(|c| (c.end(), c.tangent(c.domain().1)));
        made
    }

    /// Whether a spline or a polyline has points enough to be made now: what Enter, a double click and the right-click
    /// menu's Finish Drawing do.
    pub(crate) fn finishable(&self) -> bool {
        (self.shape().open_ended() || self.one_line()) && self.points().is_some_and(|p| p.len() >= 2)
    }

    /// The spline or polyline of the points clicked, made: detail lines in the plan on screen, or sketch lines.
    pub(crate) fn finish_open_shape(&mut self) {
        match self.tool {
            Tool::DetailLine(_) => {
                if let Some(key) = self.plan_key() {
                    self.finish_detail_line(key);
                }
            }
            Tool::SketchLine(_) => {
                if let Some(made) = self.finish_shape() {
                    self.add_sketch_lines(made);
                }
            }
            _ => {}
        }
    }

    /// How many numbers can be typed for the shape in hand now (see [`draw::numbers`]): none when what's typed is a
    /// length toward the cursor.
    pub(crate) fn typed_fields(&self) -> usize {
        if self.target().is_none() {
            return 0;
        }
        draw::numbers(self.shape(), self.points().map_or(0, Vec::len)).len()
    }

    /// Whether a line or a wall is being drawn from a point, with no shape's numbers: its length is typed, and after Tab its angle
    /// (degrees counter-clockwise from east), in `drawing.other` while the other is typed.
    pub(crate) fn line_angle_field(&self) -> bool {
        self.base().is_some() && self.typed_fields() == 0 && !self.filleting()
    }

    /// The lines picked for Fillet Arc and the first of Trim/Extend's picks dropped: they were picked for the tool, or the
    /// sketch, that is over.
    pub(crate) fn forget_picks(&mut self) {
        self.drawing.fillet.clear();
        self.drawing.trim = None;
        self.drawing.align_reference = None;
        self.drawing.align_lock = None;
        self.drawing.pattern_to = None;
        self.drawing.pattern_from = None;
        self.drawing.pattern_offer = None;
    }

    /// What's typed dropped: a length, or a shape's numbers, and the reading back to Idle.
    pub(crate) fn clear_typed(&mut self) {
        self.typed_length.clear();
        self.drawing.other.clear();
        self.drawing.field = 0;
        self.drawing.armed = false;
        self.drawing.selected = false;
        self.canvas.forget_typed_angle();
    }

    /// Enter with a shape's numbers typed: its next point where they say, toward the cursor at `cursor`. False when
    /// the shape takes no numbers now (what's typed is a length).
    pub(crate) fn place_numbers(&mut self, level: Id, cursor: P2) -> bool {
        let (shape, n) = (self.shape(), self.points().map_or(0, Vec::len));
        let names = draw::numbers(shape, n);
        if self.target().is_none() || names.is_empty() {
            return false;
        }
        // The field Tab is on is one of this shape's, as the dimension's label (`shape_texts`) reads it.
        let field = self.drawing.field.min(names.len().saturating_sub(1));
        let (typed, other) = (std::mem::take(&mut self.typed_length), std::mem::take(&mut self.drawing.other));
        self.drawing.field = 0;
        self.drawing.armed = false;
        self.drawing.selected = false;
        let units = self.session.model.units;
        let mut values = vec![None; names.len()];
        for (i, text) in [(field, typed), (1 - field.min(1), other)] {
            let Some(name) = names.get(i) else { continue };
            if text.trim().is_empty() {
                continue;
            }
            let value = if *name == "Angle" { text.trim().trim_end_matches('°').parse::<f64>().ok() } else { units.parse(&text) };
            match value.filter(|v| v.is_finite() && *v > 0.0 && *v <= bimcraft_core::model::MAX_COORD) {
                Some(v) => values[i] = Some(v),
                None => {
                    let what = if *name == "Angle" { "`{}` is not an angle" } else { "`{}` is not a length" };
                    self.status = Status { text: tf(what, &[text.trim()]), error: true, folders: Vec::new() };
                    return true;
                }
            }
        }
        let points = self.points().cloned().unwrap_or_default();
        match draw::typed(shape, &points, cursor, &values) {
            Some(p) => self.put(level, p),
            None => {
                self.status = Status {
                    text: t("That can't be drawn: an arc's radius is at least half the distance between its ends, and a centre-ends arc turns less than 180°.").into(),
                    error: true,
                 folders: Vec::new(),}
            }
        }
        true
    }

    /// The tool's next point put at `p`, as a click there would (a sketch's line or shape, else [`BimApp::place`]).
    pub(crate) fn put(&mut self, level: Id, p: P2) {
        if matches!(self.tool, Tool::SketchLine(_)) {
            let m = std::sync::Arc::clone(&self.session.model);
            self.sketch_click(&m, p, p, 0.0, None, egui::Modifiers::NONE);
        } else {
            self.place(level, p);
        }
    }

    /// What the shape in hand shows with the cursor at `cursor`.
    pub(crate) fn shape_preview(&self, cursor: P2) -> Vec<Curve> {
        let (shape, o) = (self.shape(), self.draw_options());
        let Some(points) = self.points() else { return Vec::new() };
        // Fillet Arc, its two lines picked: the arc that passes nearest the cursor, and the lines cut back to it.
        if shape == Shape::Fillet {
            // The radius typed, when there is one, else the one the cursor makes.
            let radius = self.typed_radius().or_else(|| self.fillet_radius_at(cursor));
            let made = self.fillet_curves().zip(radius).and_then(|((a, b), r)| draw::fillet_lines(&a, &b, r));
            return made.map(|(a, arc, b)| vec![a, arc, b]).unwrap_or_default();
        }
        if matches!(shape, Shape::Line | Shape::PickLines) || (points.is_empty() && shape.clicks(&o) > 1) {
            return Vec::new();
        }
        let tangent = points.first().copied().and_then(|s| self.tangent_at(s));
        draw::preview(shape, points, cursor, &o, tangent)
    }

    /// What the status bar asks for next with the shape in hand, or None for Line (each tool says its own).
    pub(crate) fn shape_prompt(&self) -> Option<&'static str> {
        if self.shape() == Shape::Fillet {
            return Some(match self.drawing.fillet.len() {
                0 => msg!("Pick the first line to round."),
                1 => msg!("Pick the second line."),
                _ => msg!("Click to size the arc. Esc cancels."),
            });
        }
        points_prompt(self.shape(), self.points().map_or(0, Vec::len), self.draw_options().radius.is_some())
    }

    /// What a new detail line takes from the Options Bar: its line style, and with Insulation its width.
    pub(crate) fn line_extras(&self, p: &mut Value) {
        if !self.line_style.is_empty() {
            p["style"] = json!(self.line_style);
        }
        if let Some(w) = self.drawing.insulation.as_ref().and_then(|w| self.session.model.units.parse(w)) {
            p["insulation"] = json!(w);
        }
        let round = matches!(self.shape(), Shape::Circle | Shape::Arc | Shape::CentreArc | Shape::TangentArc);
        if self.drawing.centre_mark && round {
            p["centre_mark"] = json!(true);
        }
        // An arc length typed that isn't one is refused before this (`options_error`).
        if let Some((arc, revision)) = &self.drawing.cloud {
            p["cloud"] = self.session.model.units.parse(arc).map_or(json!(bimcraft_core::revisions::PAPER), |a| json!(a));
            let picked = match &self.central {
                Some(project) => project.active_revision,
                None => revision.filter(|g| self.session.model.revision(*g).is_some_and(|(_, r)| !r.issued)),
            };
            if let Some(g) = picked {
                p["revision"] = json!(g);
            }
        }
    }

    /// Puts the line of `p` in the view `view`, with what the Options Bar gives it, and says which command draws it: an area
    /// line has only its plan.
    pub(crate) fn line_in(&self, view: Id, p: &mut Value) -> &'static str {
        if self.drawing.area {
            p["level"] = json!(view);
            return "area_line";
        }
        p["view"] = json!(view);
        self.line_extras(p);
        "detail_line"
    }

    /// Whether the Detail Line tool's clicks make one line through every point: with Polyline, or a cloud's Line (a cloud
    /// is one line round, as Revit's is one sketch). Insulation and Revision Cloud are the Detail Line tool's, so no other
    /// tool's Line is one.
    pub(crate) fn one_line(&self) -> bool {
        self.target() == Some(Target::Detail)
            && (self.shape() == Shape::Polyline || (self.drawing.cloud.is_some() && self.shape() == Shape::Line))
    }

    /// Revision Cloud: the Detail Line tool drawing clouds, a rectangle until another shape is picked.
    pub(crate) fn revision_cloud_tool(&mut self) {
        self.set_tool(Tool::DetailLine(Vec::new()));
        (self.drawing.insulation, self.drawing.cloud) = (None, Some(Default::default()));
        self.drawing.detail = Shape::Rectangle;
        if let Some(view) = self.plan_key() {
            self.begin_contour(crate::contour::ContourTarget::RevisionCloud { view });
        }
    }

    /// Annotate's Detail panel: Detail Line, Insulation (detail lines drawn as batt insulation), Revision Cloud, and detail
    /// groups.
    pub(crate) fn detail_panel(&mut self, ui: &mut Ui) {
        let drawing = matches!(self.tool, Tool::DetailLine(_)) && !self.drawing.area;
        panel(ui, msg!("Detail"), |ui| {
            let tip = msg!(
                "Detail Line (DL): each click makes a line from the one before, in the Options Bar's line style; the Draw panel has the other shapes"
            );
            let plain = self.drawing.insulation.is_none() && self.drawing.cloud.is_none();
            if crate::big_button(ui, Icon::Line, "Detail Line", drawing && plain, tip).clicked() {
                self.set_tool(Tool::DetailLine(Vec::new()));
                (self.drawing.insulation, self.drawing.cloud) = (None, None);
            }
            let tip = msg!("Detail Component: a detail item's type, drawn at its size in the building, where you click; Space turns it");
            let placing = self.tool == Tool::Component && self.placing_detail_item().is_some();
            if crate::big_button(ui, Icon::Component, "Detail Component", placing, tip).clicked() {
                self.detail_component_tool();
            }
            let tip = msg!("Insulation: batt insulation drawn along each line, its width on the Options Bar");
            if crate::big_button(ui, Icon::Insulation, "Insulation", drawing && self.drawing.insulation.is_some(), tip).clicked() {
                self.set_tool(Tool::DetailLine(Vec::new()));
                (self.drawing.insulation, self.drawing.cloud) = (Some("100".into()), None);
            }
            let tip = msg!(
                "Revision Cloud: a cloud round what changed, of the revision on the Options Bar; a rectangle by default, any shape from the Draw panel"
            );
            if crate::big_button(ui, Icon::RevisionCloud, "Revision Cloud", drawing && self.drawing.cloud.is_some(), tip).clicked() {
                self.revision_cloud_tool();
            }
            let tip = msg!("Draw a revision cloud between two plan corners. It extends to the next level. Edit its bounds in Properties.");
            if ui
                .add_enabled_ui(self.plan_level().is_some(), |ui| {
                    crate::big_button(ui, Icon::RevisionCloud, msg!("3D Revision Cloud"), matches!(self.tool, Tool::RevisionRegion(_)), tip)
                })
                .inner
                .clicked()
            {
                self.set_tool(Tool::RevisionRegion(None));
            }
            // Groups, stacked three high as Revit's small buttons are.
            crate::stacked(ui, |ui| {
                let tip = msg!("Detail Group: click to place the group on the Options Bar");
                if crate::stacked_button(ui, Icon::DetailGroup, msg!("Detail Group"), self.tool == Tool::DetailGroup, tip).clicked() {
                    self.set_tool(Tool::DetailGroup);
                }
                let tip = msg!("Repeating Detail: click its start and end; the group on the Options Bar repeats along it every spacing");
                let on = matches!(self.tool, Tool::RepeatingDetail(_));
                if crate::stacked_button(ui, Icon::RepeatingDetail, msg!("Repeating Detail"), on, tip).clicked() {
                    self.set_tool(Tool::RepeatingDetail(None));
                }
                let tip = msg!("Create Group (GP): the selected detail lines, filled regions, notes and dimensions made one detail group");
                if crate::stacked_button(ui, Icon::CreateGroup, "Create Group", false, tip).clicked() {
                    self.create_group();
                }
            });
        });
    }

    /// Annotate > Detail Component: the Component tool on a detail item's type, the one picked before when it was one, else
    /// the first the project has; none loaded, the status bar says how to make one.
    pub(crate) fn detail_component_tool(&mut self) {
        let m = &self.session.model;
        let kept = self.placing_detail_item();
        let first = || {
            m.families.iter().filter(|(_, f)| f.is_detail_item()).find_map(|(n, f)| f.types.keys().next().map(|t| (n.clone(), t.clone())))
        };
        match kept.or_else(first) {
            Some(picked) => {
                self.component = Some(picked);
                self.set_tool(Tool::Component);
            }
            None => {
                self.status = Status {
                    text: t("No detail item family is loaded: make one with File > New > Family > Detail Items, or load one.").into(),
                    error: true,
                    folders: Vec::new(),
                };
            }
        }
    }

    /// Annotate > Annotation Symbol: the Component tool on an annotation family's type, the one picked before when it was one,
    /// else the first the project has; none loaded, the status bar says how to make one.
    pub(crate) fn annotation_symbol_tool(&mut self) {
        let m = &self.session.model;
        let kept = self.placing_annotation();
        let first = || {
            let mut symbols = m.families.iter().filter(|(_, f)| f.is_annotation() && !f.is_detail_item());
            symbols.find_map(|(n, f)| f.types.keys().next().map(|t| (n.clone(), t.clone())))
        };
        match kept.or_else(first) {
            Some(picked) => {
                self.component = Some(picked);
                self.set_tool(Tool::Component);
            }
            None => {
                self.status = Status {
                    text: t("No annotation family is loaded: make one with File > New > Family > Generic Annotation, or load one.").into(),
                    error: true,
                    folders: Vec::new(),
                };
            }
        }
    }

    /// The Options Bar's Width while drawing insulation.
    pub(crate) fn insulation_options(&mut self, ui: &mut Ui) {
        let bad = self.unreadable().map(|(f, _)| f);
        if let Some(w) = &mut self.drawing.insulation {
            let l = ui.label(t("Width:"));
            ui.add(field(w, 70.0, bad == Some(Field::Width))).labelled_by(l.id);
        }
        // In Central both cloud tools read the same choice, including after a refresh.
        let mut list = false;
        if self.drawing.cloud.is_some() && self.central.is_some() {
            self.revision_region_options(ui);
        }
        if let Some((arc, revision)) = &mut self.drawing.cloud {
            let model = &self.session.model;
            if self.central.is_none() {
                let l = ui.label(t("Revision:"));
                list = crate::revisions::open_combo(ui, l.id, model, revision);
            }
            let l = ui.label(t("Arc Length:"));
            let hint = crate::revisions::paper_arc(model);
            ui.add(field(arc, 110.0, bad == Some(Field::ArcLength)).hint_text(hint)).labelled_by(l.id);
        }
        if list {
            self.open_revisions();
        }
    }

    /// Detail lines along `curves`, in view `view` and the Options Bar's line style, as one step.
    pub(crate) fn make_detail_lines(&mut self, view: Id, curves: &[Curve]) -> Vec<Id> {
        if self.options_refused() {
            return Vec::new();
        }
        // A cloud's rectangle or polygon is one cloud round, its sides joined.
        let joined = match curves {
            [_, _, ..] if self.drawing.cloud.is_some() => curves::join(curves).map(|c| vec![c]),
            _ => None,
        };
        let params: Vec<Value> = joined
            .as_deref()
            .unwrap_or(curves)
            .iter()
            .map(|c| {
                let mut p = serde_json::to_value(Fields::of(c)).unwrap_or_default();
                self.line_in(view, &mut p);
                p
            })
            .collect();
        if self.drawing.area {
            let made = self.run_all("Area Line", "area_line", params);
            return made.iter().filter_map(|r| r["ids"].as_array()).flatten().filter_map(Value::as_u64).collect();
        }
        self.run_all("Detail Line", "detail_line", params).into_iter().filter_map(|r| r["id"].as_u64()).collect()
    }

    /// Walls along `curves` on `level` (lines, arcs and circles; the rest make none), as one step: a run of lines or of
    /// arcs turning alike end to end is one wall command, as the Wall tool's chain is.
    pub(crate) fn make_walls(&mut self, level: Id, curves: &[Curve]) -> bool {
        let segments = draw::wall_segments(curves);
        let mut runs: Vec<(Vec<P2>, f64)> = Vec::new();
        for (a, b, arc) in segments {
            match runs.last_mut() {
                Some((pts, turn)) if *turn == arc && pts.last().is_some_and(|q| q.dist(a) <= TOL) => pts.push(b),
                _ => runs.push((vec![a, b], arc)),
            }
        }
        let mut params = Vec::new();
        for (mut pts, arc) in runs {
            let closed = pts.len() > 2 && pts.first().zip(pts.last()).is_some_and(|(f, l)| f.dist(*l) <= TOL);
            if closed {
                pts.pop();
            }
            match self.wall_params(level, &pts, closed, arc) {
                Some(p) => params.push(p),
                None => return false,
            }
        }
        !self.run_all("Wall", "wall", params).is_empty()
    }

    /// Sketch lines along `curves`.
    pub(crate) fn add_sketch_lines(&mut self, curves: Vec<Curve>) {
        if let Some(sk) = &mut self.sketch {
            for c in curves {
                sk.add(SketchLine::from(c));
            }
        }
    }

    /// Several of one command as one undo step, named `label`: what each gave, or none and the error said.
    pub(crate) fn run_all(&mut self, label: &'static str, command: &str, params: Vec<Value>) -> Vec<Value> {
        match params.as_slice() {
            [] => return Vec::new(),
            [one] => return self.run(command, one.clone()).into_iter().collect(),
            _ => {}
        }
        let commands: Vec<(&str, Value)> = params.into_iter().map(|p| (command, p)).collect();
        let done = self.exec_batch(label, &commands);
        match done {
            Ok(v) => {
                self.status = Status::default();
                v
            }
            Err(e) => {
                self.status = Status { text: e, error: true, folders: Vec::new() };
                Vec::new()
            }
        }
    }

    /// Whether Fillet Arc has its two lines and waits for its radius: a click, or a number typed.
    pub(crate) fn filleting(&self) -> bool {
        self.shape() == Shape::Fillet && self.drawing.fillet.len() == 2
    }

    /// The radius typed for Fillet Arc, when what's typed is one.
    pub(crate) fn typed_radius(&self) -> Option<f64> {
        let radius = self.session.model.units.parse(&self.typed_length);
        radius.filter(|r| r.is_finite() && *r > 0.0 && *r <= bimcraft_core::model::MAX_COORD)
    }

    /// Enter with a radius typed for Fillet Arc: the fillet of that radius, or what's wrong with it (the lines stay picked).
    pub(crate) fn fillet_typed(&mut self) {
        let radius = self.typed_radius();
        // The digits are spent either way: what's typed next is a new radius.
        let typed = std::mem::take(&mut self.typed_length);
        self.drawing.other.clear();
        match radius {
            Some(r) => self.fillet_now(r),
            None => self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() },
        }
    }

    /// Fillet Arc's pick of `line` at `at`: the first line, the second (made at once with Radius), or with both picked
    /// the click that sizes the arc.
    pub(crate) fn fillet_pick(&mut self, line: Option<Picked>, at: P2) {
        let radius = self.draw_options().radius;
        match (self.drawing.fillet.as_slice(), line) {
            ([], Some(l)) => self.drawing.fillet.push((l, at)),
            (&[(a, _)], Some(l)) if l != a => {
                self.drawing.fillet.push((l, at));
                if let Some(r) = radius {
                    self.fillet_now(r);
                }
            }
            (&[_, _], _) => {
                if let Some(r) = self.fillet_radius_at(at) {
                    self.fillet_now(r);
                }
            }
            _ => {}
        }
    }

    /// The two lines picked for a fillet, as curves.
    fn fillet_curves(&self) -> Option<(Curve, Curve)> {
        let curve = |p: Picked| match p {
            Picked::Element(id) => draw::element_curve(&self.session.model, id),
            Picked::Sketch(i) => self.sketch.as_ref().and_then(|sk| sk.lines.get(i)).map(|l| l.curve.clone()),
        };
        match self.drawing.fillet.as_slice() {
            &[(a, _), (b, _)] => Some((curve(a)?, curve(b)?)),
            _ => None,
        }
    }

    /// The radius of the arc rounding the two lines picked that passes nearest `at`.
    pub(crate) fn fillet_radius_at(&self, at: P2) -> Option<f64> {
        let (a, b) = self.fillet_curves()?;
        let (pa, pb) = (a.vertices(), b.vertices());
        let (&[a0, a1], &[b0, b1]) = (pa.as_slice(), pb.as_slice()) else { return None };
        let corner = bimcraft_core::geom::line_intersection(a0, a1, b0, b1)?;
        let far = |p: P2, q: P2| if p.dist(corner) > q.dist(corner) { p } else { q };
        curves::fillet_radius(far(a0, a1), corner, far(b0, b1), at)
    }

    /// The fillet of the two lines picked, with an arc of radius `r`: the detail lines cut back and the arc added, or the
    /// sketch lines. Made, the picks and any number typed are done with; refused (the arc doesn't fit), the lines stay
    /// picked to be sized again, and the status says why.
    fn fillet_now(&mut self, r: f64) {
        let made = match *self.drawing.fillet.as_slice() {
            [(Picked::Element(a), _), (Picked::Element(b), _)] => self.run("fillet", json!({"ids": [a, b], "radius": r})).is_some(),
            [(Picked::Sketch(a), _), (Picked::Sketch(b), _)] => {
                let Some(sk) = &mut self.sketch else { return };
                let (Some(la), Some(lb)) = (sk.lines.get(a).cloned(), sk.lines.get(b).cloned()) else { return };
                match draw::fillet_lines(&la.curve, &lb.curve, r) {
                    Some((ca, arc, cb)) => {
                        if let Some(l) = sk.lines.get_mut(a) {
                            l.curve = ca;
                        }
                        if let Some(l) = sk.lines.get_mut(b) {
                            l.curve = cb;
                        }
                        sk.add(SketchLine::from(arc));
                        true
                    }
                    None => {
                        self.status = Status {
                            text: t("The arc doesn't fit: pick two straight lines that meet at an angle, long enough for it.").into(),
                            error: true,
                            folders: Vec::new(),
                        };
                        false
                    }
                }
            }
            _ => return,
        };
        if made {
            self.drawing.fillet.clear();
            self.clear_typed();
        }
    }

    /// Pick Lines' click on element `id` near `at`: its line, beside it by the Options Bar's offset on the side clicked.
    /// Pick Lines' line for element `id` near `at`, beside it by the Options Bar's offset on the side clicked: a wall's
    /// face under the cursor (not its location line), so the offset is measured from the wall's face.
    pub(crate) fn picked_curve_at(&self, id: Id, at: P2) -> Option<Curve> {
        let m = &self.session.model;
        let offset = self.draw_options().offset;
        if let Some(w) = m.wall(id) {
            let face = picked_face(m, id, w, at, &std::collections::BTreeMap::new(), false, false);
            return walls::face_line(m, id, face, offset);
        }
        let c = draw::element_curve(m, id)?;
        draw::pick(&c, at, offset)
    }

    pub(crate) fn picked_curve(&mut self, id: Id, at: P2) -> Option<Curve> {
        if self.options_refused() {
            return None;
        }
        self.picked_curve_at(id, at)
    }

    /// Join into Polyline (PJ): the detail lines selected, or while sketching the lines picked, joined end to end into one.
    pub(crate) fn join_polyline(&mut self) {
        if let Some(sk) = &mut self.sketch {
            let picked: Vec<usize> = sk.picked.iter().copied().collect();
            let curves: Vec<Curve> = picked.iter().filter_map(|&i| sk.lines.get(i)).map(|l| l.curve.clone()).collect();
            if let Some(joined) = curves::join(&curves) {
                let mut i = 0;
                sk.lines.retain(|_| {
                    i += 1;
                    !picked.contains(&(i - 1))
                });
                sk.lines.push(SketchLine::from(joined));
                sk.picked.clear();
                sk.picked.insert(sk.lines.len() - 1);
                sk.wrong.clear();
            }
            return;
        }
        if self.selection.len() >= 2 {
            let ids = self.selection.clone();
            if let Some(r) = self.run("join_polyline", json!({"ids": ids})) {
                self.selection = r["id"].as_u64().into_iter().collect();
            }
        }
    }

    /// Explode Polyline (EX): the polyline selected, or while sketching those picked, taken apart into lines and arcs.
    pub(crate) fn explode_polyline(&mut self) {
        if let Some(sk) = &mut self.sketch {
            let picked: Vec<usize> = sk.picked.iter().copied().collect();
            let mut lines = Vec::new();
            for (i, l) in sk.lines.iter().enumerate() {
                if picked.contains(&i) {
                    lines.extend(curves::explode(&l.curve).into_iter().map(SketchLine::from));
                } else {
                    lines.push(l.clone());
                }
            }
            sk.lines = lines;
            sk.picked.clear();
            sk.wrong.clear();
            return;
        }
        if let &[id] = self.selection.as_slice()
            && let Some(r) = self.run("explode", json!({"id": id}))
        {
            self.selection = r["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
        }
    }

    /// Modify's Split, Trim/Extend to Corner, Trim/Extend Single and Multiple Elements and Offset on the sketch's lines: a
    /// click at `p` (snapped), picking the line nearest `raw` within `reach`.
    pub(crate) fn sketch_modify(&mut self, p: P2, raw: P2, reach: f64) {
        let offset = self.session.model.units.parse(&self.offset).filter(|d| *d > 0.0);
        let copy = self.offset_copy;
        let tool = self.tool.clone();
        let Some(sk) = &mut self.sketch else { return };
        let Some(i) = sk.line_at(raw, reach) else { return };
        let Some(l) = sk.lines.get(i).cloned() else { return };
        let mut status = None;
        match tool {
            Tool::Split => match l.curve.split_at(p) {
                Some((a, b)) => {
                    if let Some(line) = sk.lines.get_mut(i) {
                        line.curve = a;
                    }
                    if let Some(b) = b {
                        sk.lines.push(SketchLine::from(b));
                    }
                    sk.changed();
                }
                None => status = Some(msg!("Split between the line's ends.")),
            },
            Tool::Trim(_) => match self.drawing.trim {
                Some((first, keep)) if first != i => match sk.lines.get(first).and_then(|f| draw::corner(&f.curve, keep, &l.curve, raw)) {
                    None if l.curve.is_closed() || sk.lines.get(first).is_some_and(|f| f.curve.is_closed()) => status = Some(CLOSED),
                    Some((a, b)) => {
                        if let Some(line) = sk.lines.get_mut(first) {
                            line.curve = a;
                        }
                        if let Some(line) = sk.lines.get_mut(i) {
                            line.curve = b;
                        }
                        sk.changed();
                        self.drawing.trim = None;
                        self.status = Status::default();
                    }
                    None => status = Some("The lines don't meet: they're parallel, or an arc's circle misses the other."),
                },
                _ => self.drawing.trim = Some((i, raw)),
            },
            Tool::TrimTo { many, .. } => match self.drawing.trim {
                None => self.drawing.trim = Some((i, raw)),
                Some((b, _)) if b != i => {
                    let edge = sk.lines.get(b).map(|e| e.curve.clone());
                    match edge.and_then(|e| draw::meet(&l.curve, &e, raw)).and_then(|x| draw::trim_to(&l.curve, raw, x)) {
                        Some(c) => {
                            if let Some(line) = sk.lines.get_mut(i) {
                                line.curve = c;
                            }
                            sk.changed();
                            self.status = Status::default();
                            if !many {
                                self.drawing.trim = None;
                            }
                        }
                        None if l.curve.is_closed() => status = Some(CLOSED),
                        None => status = Some("The lines don't meet: they're parallel, or an arc's circle misses the other."),
                    }
                }
                Some(_) => {}
            },
            Tool::Offset => match offset.and_then(|d| draw::pick(&l.curve, raw, d)) {
                Some(c) => {
                    if copy {
                        sk.lines.push(SketchLine::from(c));
                    } else if let Some(line) = sk.lines.get_mut(i) {
                        line.curve = c;
                    }
                    sk.changed();
                }
                None => status = Some(msg!("It can't be offset: give a distance, and pick a line, an arc, a polyline or a circle.")),
            },
            _ => {}
        }
        if let Some(text) = status {
            self.status = Status { text: t(text).into(), error: true, folders: Vec::new() };
        }
    }

    /// Trim/Extend to Corner on the two detail lines or walls selected, or the two sketch lines picked: true when it
    /// joined them (or tried, and said why not).
    pub(crate) fn corner_selected(&mut self) -> bool {
        if let Some(sk) = &mut self.sketch {
            let &[a, b] = sk.picked.iter().copied().collect::<Vec<_>>().as_slice() else { return false };
            let (Some(la), Some(lb)) = (sk.lines.get(a).cloned(), sk.lines.get(b).cloned()) else { return false };
            match draw::corner(&la.curve, la.curve.middle(), &lb.curve, lb.curve.middle()) {
                Some((ca, cb)) => {
                    if let Some(l) = sk.lines.get_mut(a) {
                        l.curve = ca;
                    }
                    if let Some(l) = sk.lines.get_mut(b) {
                        l.curve = cb;
                    }
                    sk.wrong.clear();
                    self.status = Status::default();
                }
                None => {
                    self.status = Status {
                        text: t("The lines don't meet: they're parallel, or an arc's circle misses the other.").into(),
                        error: true,
                        folders: Vec::new(),
                    }
                }
            }
            return true;
        }
        let m = &self.session.model;
        let lines = |id: &Id| drafted(m, *id);
        let both = self.selection.len() == 2 && (self.selection.iter().all(lines) || self.selection.iter().all(|id| m.wall(*id).is_some()));
        if !both {
            return false;
        }
        let ids = self.selection.clone();
        self.run("corner", json!({"ids": ids}));
        true
    }

    /// Modify | Lines' Add Vertex, Delete Vertex and Convert Spline (for one spline selected, or picked while sketching).
    pub(crate) fn vertex_buttons(&mut self, ui: &mut Ui) {
        for (icon, label, tip, delete) in [
            (
                Icon::AddVertex,
                msg!("Add Vertex"),
                msg!("Add Vertex: click a polyline or a spline where a vertex goes; a spline keeps its shape"),
                false,
            ),
            (
                Icon::DeleteVertex,
                msg!("Delete Vertex"),
                msg!("Delete Vertex: click a polyline's corner or a spline's point to take it out"),
                true,
            ),
        ] {
            let on = self.tool == Tool::Vertex { delete };
            if crate::big_button(ui, icon, label, on, tip).clicked() {
                self.set_tool(Tool::Vertex { delete });
            }
        }
        let spline = |c: Option<Curve>| matches!(c, Some(Curve::Spline { .. } | Curve::Fit { .. }));
        let one = match (&self.sketch, self.selection.as_slice()) {
            (Some(sk), _) => {
                sk.picked.len() == 1 && spline(sk.picked.iter().next().and_then(|i| sk.lines.get(*i)).map(|l| l.curve.clone()))
            }
            (None, &[id]) => spline(element_curve(&self.session.model, id)),
            _ => false,
        };
        let tip = msg!(
            "Convert Spline: a spline through points becomes the same curve by its control points, or one by its control points a spline through points"
        );
        if ui.add_enabled_ui(one, |ui| crate::big_button(ui, Icon::ConvertSpline, "Convert Spline", false, tip)).inner.clicked() {
            self.convert_spline();
        }
    }

    /// Convert Spline on the one spline selected, or picked while sketching.
    pub(crate) fn convert_spline(&mut self) {
        if let Some(sk) = &mut self.sketch {
            if let Some(&i) = sk.picked.iter().next()
                && let Some(l) = sk.lines.get_mut(i)
                && let Some(c) = l.curve.converted()
            {
                l.curve = c;
                sk.wrong.clear();
            }
            return;
        }
        if let &[id] = self.selection.as_slice() {
            self.run("convert_spline", json!({"id": id}));
        }
    }

    /// Add or Delete Vertex's click at `at` on detail line `id`, or while sketching on the sketch line nearest `at`.
    pub(crate) fn vertex_click(&mut self, id: Option<Id>, at: P2, reach: f64, delete: bool) {
        if let Some(sk) = &mut self.sketch {
            if let Some(i) = sk.line_at(at, reach)
                && let Some(l) = sk.lines.get_mut(i)
            {
                let c = if delete { l.curve.without_vertex(at) } else { l.curve.with_vertex(at) };
                match c {
                    Some(c) => {
                        l.curve = c;
                        sk.wrong.clear();
                    }
                    None => {
                        self.status = Status {
                            text: t("Only a polyline or a spline takes a vertex, and a line keeps its two ends.").into(),
                            error: true,
                            folders: Vec::new(),
                        }
                    }
                }
            }
            return;
        }
        if let Some(id) = id {
            self.run("vertex", json!({"id": id, "at": [at.0, at.1], "delete": delete}));
        }
    }

    /// The detail line or area line selected alone, with Modify: the one whose handles are grips.
    pub(crate) fn line_gripped(&self) -> Option<Id> {
        if self.outline_pending {
            return None;
        }
        match (self.selection.as_slice(), &self.tool) {
            (&[id], Tool::Modify) if drafted(&self.session.model, id) => Some(id),
            _ => None,
        }
    }

    /// A drag from a handle of the selected detail line (a corner, a control point, a point it passes through, a centre)
    /// moves it there, snapped; on release the line is redrawn so, as one step.
    pub(crate) fn line_grip_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &bimcraft_core::render::View, level: Id) {
        let Some(id) = self.line_gripped() else {
            self.drawing.grip = None;
            return;
        };
        let Some(c) = element_curve(&self.session.model, id) else { return };
        let at = |p: P2| {
            let (x, y) = view.px(p);
            rect.min + vec2(x, y)
        };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let near = |p: P2| at(p).distance(o);
            self.drawing.grip =
                c.handles().into_iter().filter(|p| near(*p) <= 8.0).min_by(|a, b| near(*a).total_cmp(&near(*b))).map(|p| (id, p));
        }
        let Some((held, from)) = self.drawing.grip else { return };
        if held != id {
            self.drawing.grip = None;
            return;
        }
        if response.drag_stopped() {
            self.drawing.grip = None;
            if let Some(q) = ui.input(|i| i.pointer.latest_pos()) {
                let m = std::sync::Arc::clone(&self.session.model);
                let to = self.snap(&m, level, view, (q.x - rect.min.x, q.y - rect.min.y), &[], false).at;
                self.snap_once = None;
                if to.dist(from) > 1e-6 {
                    self.redraw_line(id, &c.moved(from, to));
                }
            }
        }
    }

    /// Detail line `id` redrawn along `c`, whatever shape it was: its curve's fields set, the rest taken away.
    pub(crate) fn redraw_line(&mut self, id: Id, c: &Curve) {
        let mut p = json!({"id": id});
        for k in curves::FIELD_NAMES {
            p[*k] = if *k == "closed" { json!(false) } else { Value::Null };
        }
        if let Ok(Value::Object(f)) = serde_json::to_value(Fields::of(c)) {
            for (k, v) in f {
                p[k] = v;
            }
        }
        self.run("modify", p);
    }

    /// The selected detail line's grips, and while one is dragged to the cursor, the line as it would be.
    pub(crate) fn line_grip_overlay(&self, p: &Painter, rect: Rect, view: &bimcraft_core::render::View, cursor: Option<P2>) {
        let Some(id) = self.line_gripped() else { return };
        let Some(c) = element_curve(&self.session.model, id) else { return };
        let at = |q: P2| -> Pos2 {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        let (shown, live) = match (self.drawing.grip, cursor) {
            (Some((g, from)), Some(to)) if g == id => (c.moved(from, to), Some(to)),
            _ => (c.clone(), None),
        };
        if live.is_some() {
            p.add(Paint::line(shown.points().into_iter().map(at).collect(), Stroke::new(1.5, pal().accent)));
        }
        // A spline's control points, joined as its frame.
        if let Curve::Spline { control, .. } = &shown {
            p.add(Paint::dashed_line(&control.iter().map(|q| at(*q)).collect::<Vec<_>>(), Stroke::new(1.0, pal().accent), 6.0, 4.0));
        }
        for h in shown.handles() {
            let r = Rect::from_center_size(at(h), vec2(9.0, 9.0));
            let held = live.is_some_and(|l| l.dist(h) < 1e-9);
            p.rect_filled(r, 1.0, if held { pal().accent } else { canvas_pal().surface });
            p.rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle);
        }
    }

    /// The detail lines selected, when there are any and nothing else: what Join and Explode work on.
    pub(crate) fn lines_selected(&self) -> bool {
        !self.selection.is_empty()
            && self.selection.iter().all(|id| matches!(self.session.model.elements.get(*id), Some(Element::DetailLine(_))))
    }
}
