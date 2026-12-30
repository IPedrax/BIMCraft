//! F4: the family document's floor and ceiling plans and its four elevations, as Revit's family editor has them, beside
//! {3D}. Each is the project's own drawing of a scratch model the family stands in (`family::views`: its planes made project
//! reference planes there, mapped back by GUID), drawn on the interface's thread (a one-family model is small) and kept until
//! what it shows changes. In a family that isn't adaptive a click selects a form (its Properties, as T11) or a plane, a
//! selected plane of the family's own moves by a drag, and Reference Plane (RP) draws one by two clicks: upright in plan,
//! facing across an elevation. Work Plane Set and Show work over the planes. An adaptive family's plans and elevations show
//! its test placement and nothing more: its tools are in {3D}. What each view keeps (how close, where, its work plane) is the
//! session's, never the family's. Each view shows the family as the type previewed flexes it, and its dimensions, Aligned
//! Dimension and Align are F7's (`dimensions.rs`).
use super::dimensions::{self as dims, Clicked};
use super::select_box::Picked;
use super::*;
use bimcraft_core::family::annotation::PaperMark;
use bimcraft_core::family::views::{self as fv, Side, Staged, Which};
use bimcraft_core::family::{DimRef, FamilyDimension};
use bimcraft_core::geom::P2;
use bimcraft_core::graphics::Override;
use bimcraft_core::ids::{Guid, Id};
use bimcraft_core::model::Element;
use bimcraft_core::render::{Drawing, Rgb, View};

/// A paste's strokes on screen: all of them, and those of what has a size of its own, whose middle the pointer holds.
pub(crate) type PasteGhost = (Vec<[egui::Pos2; 2]>, Vec<[egui::Pos2; 2]>);

/// What a point in a family's view snaps to: planes' traces, and the edges of reference lines, symbols and forms.
/// The piece of `pieces` nearest `q`, within `reach` and of some length.
pub(super) fn nearest_piece(pieces: &[(usize, (P2, P2))], q: P2, reach: f64) -> Option<(usize, (P2, P2))> {
    pieces
        .iter()
        .filter(|(_, (a, b))| a.dist(*b) > 1e-9)
        .map(|&(i, (a, b))| (bimcraft_core::geom::dist_to_segment(q, a, b), i, (a, b)))
        .filter(|(d, ..)| *d <= reach)
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, i, seg)| (i, seg))
}

/// The pieces of a line or an arc that Offset, Trim/Extend and Split can pick.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pieces {
    Curves,
    Lines,
}

/// What a grip in hand has snapped to, and the guides it follows.
type GripSnap = (bimcraft_core::snap::Found, Vec<bimcraft_core::alignment::AlignmentResult>);

/// What a point picked in a family's view snaps to (`snap_targets`): the planes' traces, straight edges, the symbols' curves
/// (an arc by its centre and quadrants as well as its ends) and the points texts and labels stand on.
#[derive(Default)]
pub(super) struct SnapTargets {
    traces: Vec<(P2, P2)>,
    segments: Vec<(P2, P2)>,
    curves: Vec<bimcraft_core::curves::Curve>,
    anchors: Vec<P2>,
}

impl SnapTargets {
    /// Its straight lines: the traces, the edges and the symbols' straight pieces (what Pick Lines copies and a tangent arc
    /// leaves along).
    pub(super) fn straight(&self) -> Vec<(P2, P2)> {
        let mut out: Vec<(P2, P2)> = self.traces.iter().chain(&self.segments).copied().collect();
        for c in &self.curves {
            if let bimcraft_core::curves::Curve::Poly { points, arcs, closed } = c
                && arcs.iter().all(|a| *a == 0.0)
            {
                out.extend(points.windows(2).map(|w| (w[0], w[1])));
                if *closed && let (Some(a), Some(b)) = (points.last(), points.first()) {
                    out.push((*a, *b));
                }
            }
        }
        out
    }

    /// Where `q` lands among them, as the project's snaps find it (`from`, the points picked so far; `square`, Shift).
    pub(super) fn find(
        &self,
        q: P2,
        reach: bimcraft_core::snap::Reach,
        from: &[P2],
        square: bool,
        snaps: &bimcraft_core::snap::Snaps,
    ) -> bimcraft_core::snap::Found {
        bimcraft_core::snap::among_points(&self.traces, &self.segments, &self.curves, &self.anchors, q, reach, from, square, snaps)
    }
}

/// A key for what `parts` (each written as JSON, or as Rust writes it) were: what a cache is kept by.
pub(super) fn key_of(json: &[&dyn erased::Json], debug: &[&dyn std::fmt::Debug]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for j in json {
        j.json().hash(&mut h);
    }
    for d in debug {
        format!("{d:?}").hash(&mut h);
    }
    h.finish()
}

pub(super) mod erased {
    /// What can be written as JSON, behind a reference of one type.
    pub(crate) trait Json {
        fn json(&self) -> String;
    }

    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> String {
            serde_json::to_string(self).unwrap_or_default()
        }
    }
}

/// A symbol the plan is drawing: lines and arcs by the Draw panel's shapes (`line_tool.rs`), or a label, text or dot where
/// one is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SymbolKind {
    Lines,
    Label,
    Text,
    Dot,
    /// Array's clicks (`groups.rs`): the selection's copies drawn as they would stand.
    Array,
    /// A title block's revision table, sized for a project in these units.
    Revisions(bimcraft_core::units::Units),
    /// A flip arrow, turning an instance over that way.
    Flip(FlipWay),
}

/// What is drawing: the shape's points clicked so far, and where the last shape made ended and the way it ran there (a
/// tangent arc leaves along it).
#[derive(Clone, Debug)]
pub(crate) struct SymbolDraw {
    pub(crate) kind: SymbolKind,
    pub(crate) points: Vec<P2>,
    pub(crate) last: Option<(P2, P2)>,
    /// What the view draws lines on, when it is an elevation: none, Ref. Level, the plan's.
    pub(super) on: Option<super::line_tool::OnPlane>,
    /// Whether it makes model lines (Model Line).
    pub(super) model: bool,
}

impl SymbolDraw {
    pub(crate) fn new(kind: SymbolKind) -> SymbolDraw {
        SymbolDraw { kind, points: Vec::new(), last: None, on: None, model: false }
    }
}

/// A grip a symbol's plan draws and a drag takes: a point of a line, an arc's start, middle or end, or a corner or a side
/// of a text's box. A region has none: Edit Boundary sketches it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SymbolNode {
    Line(usize),
    ArcGrip(usize),
    /// A text's box: a corner (0 to 3) or a side (4 to 7), as `text_box::grips` numbers them.
    Box(usize),
    /// An ellipse's or a spline's handle, by its place among them (`Curve::handles`).
    Curve(usize),
    /// A revision table's far edge, which sets its height.
    Height,
}

/// A symbol coordinate moved by `d`: a number by adding it, a formula by adding it to the formula, so the expression stays
/// readable and any parameters in it keep working.
fn shifted(e: &bimcraft_core::family::Expr, d: f64) -> bimcraft_core::family::Expr {
    use bimcraft_core::family::Expr;
    match e {
        Expr::Number(x) => Expr::Number(x + d),
        Expr::Formula(f) => Expr::Formula(format!("({f}) + {d}")),
    }
}

fn shifted_text(s: &str, d: f64) -> String {
    super::expr_text(&shifted(&super::text_expr(s), d))
}

/// An arc's centre, radius and end angles, when every one of them is a plain number the grips can be worked from.
fn arc_numbers(y: &super::SymbolText) -> Option<(P2, f64, f64, f64)> {
    let x = y.centre[0].trim().parse::<f64>().ok()?;
    let z = y.centre[1].trim().parse::<f64>().ok()?;
    let r = y.radius.trim().parse::<f64>().ok()?;
    let from = y.from.trim().parse::<f64>().ok()?;
    let to = y.to.trim().parse::<f64>().ok()?;
    (r > 0.0 && from != to).then_some((P2(x, z), r, from, to))
}

/// A point `deg` degrees round an arc's centre.
fn on_arc(c: P2, r: f64, deg: f64) -> P2 {
    let (s, co) = deg.to_radians().sin_cos();
    P2(c.0 + r * co, c.1 + r * s)
}

/// An arc's three grips: its start, its middle and its end.
fn arc_grips(y: &super::SymbolText) -> Option<[P2; 3]> {
    let (c, r, from, to) = arc_numbers(y)?;
    Some([on_arc(c, r, from), on_arc(c, r, (from + to) * 0.5), on_arc(c, r, to)])
}

/// The arc through `a`, `b` and `c`: its centre, radius, and the angles it runs from and to, so that it passes `b`.
pub(super) fn fit_arc(a: P2, b: P2, c: P2) -> Option<(P2, f64, f64, f64)> {
    let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
    if d.abs() < 1e-9 {
        return None;
    }
    let (a2, b2, c2) = (a.0 * a.0 + a.1 * a.1, b.0 * b.0 + b.1 * b.1, c.0 * c.0 + c.1 * c.1);
    let centre =
        P2((a2 * (b.1 - c.1) + b2 * (c.1 - a.1) + c2 * (a.1 - b.1)) / d, (a2 * (c.0 - b.0) + b2 * (a.0 - c.0) + c2 * (b.0 - a.0)) / d);
    let r = centre.dist(a);
    if !r.is_finite() || r <= 1e-9 {
        return None;
    }
    let angle = |p: P2| (p.1 - centre.1).atan2(p.0 - centre.0).to_degrees();
    let (fa, fb, fc) = (angle(a), angle(b), angle(c));
    let to_c = (fc - fa).rem_euclid(360.0);
    let to_b = (fb - fa).rem_euclid(360.0);
    // Counter-clockwise when the middle point lies between the ends that way; clockwise when it lies the other.
    let to = if to_b <= to_c { fa + to_c } else { fa - (360.0 - to_c) };
    Some((centre, r, fa, to))
}

/// A symbol moved by `d`, or one grip of it moved alone: the same as a drag, for Copy.
fn shift_symbol(y: &mut super::SymbolText, node: Option<SymbolNode>, d: P2) {
    use super::Part;
    match y.part {
        Part::Line => {
            if let Ok(mut pts) = super::text_profile(&y.line) {
                match node {
                    Some(SymbolNode::Line(n)) if n < pts.len() => {
                        pts[n][0] = shifted(&pts[n][0], d.0);
                        pts[n][1] = shifted(&pts[n][1], d.1);
                    }
                    Some(_) => {}
                    None => {
                        for p in &mut pts {
                            p[0] = shifted(&p[0], d.0);
                            p[1] = shifted(&p[1], d.1);
                        }
                    }
                }
                y.line =
                    pts.iter().map(|[a, b]| format!("{}, {}", super::expr_text(a), super::expr_text(b))).collect::<Vec<_>>().join("\n");
            }
        }
        Part::Arc => {
            let Some((centre, r, from, to)) = arc_numbers(y) else { return };
            let moved = match node {
                Some(SymbolNode::ArcGrip(which)) => {
                    let Some([a, m, b]) = arc_grips(y) else { return };
                    // A grip moves and the arc is drawn through the other two, so an end swings and the middle bends it.
                    match which {
                        0 => fit_arc(a + d, m, b),
                        2 => fit_arc(a, m, b + d),
                        _ => fit_arc(a, m + d, b),
                    }
                }
                None => Some((centre + d, r, from, to)),
                _ => None,
            };
            if let Some((centre, r, from, to)) = moved {
                y.centre = [format!("{}", centre.0), format!("{}", centre.1)];
                y.radius = format!("{r}");
                y.from = format!("{from}");
                y.to = format!("{to}");
            }
        }
        // A handle of it goes where the pointer is (`drag_curve`).
        Part::Curve => {
            if node.is_none()
                && let Ok(Some(mut c)) = y.curve_now()
            {
                c.points_mut().into_iter().for_each(|p| *p = [shifted(&p[0], d.0), shifted(&p[1], d.1)]);
                y.set_curve(c);
            }
        }
        // A region moves whole, each line of its sketch by `d`, its formulas kept.
        Part::Fill => {
            if node.is_none() {
                for l in &mut y.fill {
                    l.map_points(|p| [shifted(&p[0], d.0), shifted(&p[1], d.1)], false);
                }
            }
        }
        Part::Text if let Some(SymbolNode::Box(k)) = node => super::text_box::resize(y, k, d),
        _ => {
            y.centre[0] = shifted_text(&y.centre[0], d.0);
            y.centre[1] = shifted_text(&y.centre[1], d.1);
        }
    }
}

/// The fit of what is visible and the family's extents before applying the view's graphics.
#[derive(Clone, Copy)]
struct RoomFit {
    key: u64,
    bounds: ([f64; 3], [f64; 3]),
    view: View,
}
/// Align onto a side of a text's box: the text, the side (4 to 7), and the line it goes onto, if the reference is one.
type Stretch = (usize, usize, Option<(P2, P2)>);

/// What the family document's views keep for the session.
#[derive(Default)]
pub(crate) struct Views {
    /// The view shown; none, {3D}.
    pub(crate) shown: Option<Which>,
    /// What Finish Edit Mode has to say though it went through, for the status bar.
    pub(crate) note: Option<String>,
    /// Tile Windows is a layout of this document's open views for this session.
    pub(crate) tiled: bool,
    /// Inactive 2D panes have their own picture and fit; neither replaces the active view's cache.
    tiles_2d: BTreeMap<Which, Tile2d>,
    /// The inactive {3D} pane's processor picture, rebuilt only when its model or size changes.
    pub(super) tile_3d: Option<Tile3d>,
    /// How close each view is, times as fitted, and how far it is moved (mm).
    pub(super) frames: BTreeMap<Which, (f64, (f64, f64))>,
    /// Each view's work plane ({3D}'s under none), once Set; else its own (`default_work_plane`).
    work_planes: BTreeMap<Option<Which>, PlaneRef>,
    /// Work Plane > Show: the work plane tinted.
    pub(crate) show_work_plane: bool,
    /// The Work Plane dialog's Pick a plane or Pick a line (T12): the next click picks.
    pub(crate) picking: Option<super::work_plane::Picking>,
    /// The Work Plane dialog, open.
    pub(crate) dialog: Option<super::work_plane::Dialog>,
    /// Go To View, asked for a plane the view shown doesn't show flat.
    pub(crate) go_to: Option<super::work_plane::GoTo>,
    /// Family Element Visibility Settings, open (F8).
    pub(crate) visibility: Option<super::visibility::Dialog>,
    /// The document's Detail Level, which every one of its views draws at (F8): the session's, Fine when a family opens.
    pub(crate) detail: bimcraft_core::graphics::Detail,
    /// Each view's graphics for the session: Visibility/Graphics, visual style, Graphic Display Options, View Range.
    pub(crate) kept: super::view_graphics::Kept,
    /// The Reference Plane tool, on, with its first click once made.
    pub(crate) drawing: Option<Option<P2>>,
    /// The Measure tool, on: its first click and the ruler last laid.
    pub(crate) measuring: Option<super::measure::Measuring>,
    /// The geometry tool in hand and the first form picked.
    pub(crate) cutting: Option<super::cutting::Cutting>,
    /// What `drawing` draws: a reference line on the view's work plane (FE-11), else a reference plane.
    pub(crate) drawing_line: bool,
    /// Paint (PT) in hand, or Remove Paint (true).
    pub(crate) painting: Option<bool>,
    /// The material Paint lays, as the Options Bar picked it: the library's first while it names none of it.
    pub(crate) paint_material: String,
    /// The plane being dragged: where the pointer was, in the view's millimetres, and the view as the drag began, which the
    /// pointer is read through while it goes on (the view refitting round the plane would otherwise change its scale under
    /// the hand).
    pub(super) drag: Option<(P2, View)>,
    /// Whether the hand is still within a click's few points (`select_box::still`) of where the button went down: a move of
    /// the selection and a plane's drag wait until it leaves them, so a shaky click moves nothing.
    still: bool,
    /// Where a plane's drag began, snapped: Shift keeps its axis from here, while `drag` follows the last frame.
    drag_origin: Option<P2>,
    /// Lines, a text, a label or a dot being drawn in the plan.
    pub(crate) symbol: Option<SymbolDraw>,
    /// The line tool's shape, style and Options Bar, kept for the session.
    pub(crate) lines: super::line_tool::LineTool,
    /// A symbol being dragged: its place in the list, the grip taken (none, the whole symbol), and where the pointer was.
    pub(crate) symbol_drag: Option<(usize, Option<SymbolNode>, P2)>,
    /// Trim/Extend to Corner in the plan (`symbol_edit.rs`): in hand, and the first line picked (its symbol and where).
    pub(crate) corner: Option<Option<(usize, P2)>>,
    /// Trim/Extend's boundary in the plan, once picked (its tool's `boundary` is then set).
    pub(crate) trim_line: Option<(P2, P2)>,
    /// The points a rest has marked in the plan, and the rest under way (`rest_marks.rs`).
    pub(crate) rest: super::rest_marks::RestMarks,
    /// What a grip being dragged has snapped to, marked under it.
    grip_snap: Option<GripSnap>,
    /// A selected extrusion's Start or End (true) being dragged by its handle (F5): where the pointer was, in the view's
    /// millimetres, the normal it moves along, and the view as it was when the drag began, which the pointer is read through
    /// while it goes on (a drag that changes what the view frames would otherwise change its scale under the hand).
    pub(super) end_drag: Option<EndDrag>,
    /// A profile edge being dragged by its handle, in a plan, an elevation or {3D}.
    pub(super) edge_drag: Option<super::shape_handles::EdgeDrag>,
    /// What a drag or a paste did that is worth saying, not an error, in a plan, an elevation or {3D}: the parameter a handle
    /// drags at its value now, a side lined up, a part a move leaves where it is, the constraints a paste dropped.
    pub(crate) said: Option<String>,
    /// A handle being dragged in {3D} (`handles3d.rs`): how the pointer is read along it, and an end's number before.
    pub(super) drag3d: Option<super::handles3d::Drag3d>,
    /// A parameter being dragged by a handle tied to it (`handle_params.rs`), in any view.
    pub(super) param_drag: Option<super::handle_params::ParamDrag>,
    /// What the side or end being dragged by its handle can line up with, and what it is lined up with now.
    pub(super) handle_snap: Option<super::shape_handles::HandleSnap>,
    /// How each handle of the selected form drags, worked out once for the draft as it is.
    pub(super) drives: std::cell::RefCell<super::handle_params::Drives>,
    /// The handle the pointer is over, lit, where it was last drawn: a greyed one never is.
    pub(crate) lit_handle: Option<egui::Pos2>,
    /// Where the selected form's handles were last shown in {3D}.
    pub(crate) handles3d_shown: Vec<(egui::Pos2, super::handles3d::Handle3d)>,
    /// The selection being dragged to move it (`drag_move.rs`).
    pub(super) moving: Option<super::drag_move::MoveDrag>,
    /// What the selection box being dragged would change in the selection, were it let go now.
    #[cfg(test)]
    pub(crate) boxed: Vec<super::select_box::Picked>,
    /// A Modify tool in hand (`modify.rs`): Move, Copy, Rotate, Mirror, Scale or Offset, with what has been clicked.
    pub(crate) modify: Option<super::modify::Modifying>,
    /// Where a Modify tool in hand in {3D} would put the forms it takes: their boxes, for the picture to draw with
    /// its depth in the next frame.
    pub(crate) ghost_3d: Vec<bimcraft_core::view3d::PlaneMark>,
    /// What a Modify tool in hand in {3D} takes, as its work plane has it (`modify::taken_3d`), and what it was worked out
    /// for: worked out again only when the draft, the selection or the plane change, not as the pointer moves.
    pub(crate) taken_3d: Option<(u64, super::modify::Taken3d)>,
    /// A paste following the pointer: the copies' strokes in the view and those that hold it, and what they were drawn for
    /// (the draft, the clipboard, the view): drawn again only when one of those changes, not as the pointer moves.
    pub(crate) paste_ghost: Option<(u64, PasteGhost)>,
    /// How many times a cache above was worked out: what a test reads to see it kept as the pointer moves.
    #[cfg(test)]
    pub(crate) cache_builds: u32,
    /// What {3D} picks references among and the draft flexed as it shows it, and what they were made for.
    pub(crate) refs_3d: Option<(u64, super::modify::Refs3d, super::modify::Flexed3d)>,
    /// The Modify tools' Options Bar, kept for the session.
    pub(crate) modify_options: super::modify::Options,
    /// Whether the pointer was last over something selected that a drag would move, with no tool in hand: what the status
    /// bar says.
    pub(crate) over_selected: bool,
    /// Whether Ctrl was held over the view last frame: over something selected, a drag copies it.
    pub(crate) ctrl: bool,
    /// Where the selected form's profile handles were last shown on screen.
    pub(crate) shapes_shown: Vec<(egui::Pos2, super::shape_handles::ShapeHandle)>,
    /// Where the selected form's Start and End handles were last shown on screen, and whether each can be dragged.
    pub(crate) ends_shown: Vec<(egui::Pos2, bool)>,
    /// Each view's fitted frame, and the size it was fitted for: kept while the family changes, so a drag leaves the frame
    /// where it was, and each view keeps its own while another is shown. Zoom to Fit lets the shown view's go (`refit`).
    fitted: std::collections::HashMap<Which, ([u32; 2], View)>,
    /// Where each view last drawn has the family's origin across it: an elevation measures from the edge of the room the
    /// family takes up, which moves as the family grows.
    across: std::collections::HashMap<Which, f64>,
    /// Each view fitted to the room the family takes up and to the marks round it, and what it was fitted for (the room, the
    /// size, the view's graphics): worked out again only when one of those changes, as the fit draws the view a few times.
    room_fit: std::collections::HashMap<Which, RoomFit>,
    /// The picture shown, and what it was drawn of.
    pub(super) cache: Option<Arc<Cached>>,
    /// Aligned Dimension (DI): on, with the references picked so far; Radial or Diameter Dimension too (`dim_kind`), its
    /// circle picked once it is.
    pub(crate) dimensioning: Option<Vec<DimRef>>,
    /// Edit Witness Lines: on, on this dimension.
    pub(crate) witnessing: Option<Guid>,
    /// What the dimension tool on measures: aligned, or a circle's radius or diameter (F7b).
    pub(crate) dim_kind: bimcraft_core::family::DimKind,
    /// Align (AL): on, with the reference picked first once it is.
    pub(crate) aligning: Option<Option<DimRef>>,
    /// The padlock Align leaves until the next click: the two references, where it shows (the view's mm), in which view.
    pub(crate) align_lock: Option<(DimRef, DimRef, P2, Which)>,
    /// Align's padlock in {3D}: the two references aligned, where the second was picked (the family's axes) and the
    /// view whose lock it makes, until the next click.
    pub(crate) align_lock_3d: Option<(DimRef, DimRef, [f64; 3], bimcraft_core::family::constraints::DimView)>,
    /// Where Align's second pick in {3D} was, for a padlock offered after Remove Constraints.
    pub(crate) align_point_3d: Option<[f64; 3]>,
    /// Where each Align padlock was last shown on screen, by its dimension's place (the one Align offers, past the last).
    pub(crate) locks_shown: Vec<(usize, egui::Pos2)>,
    /// Where Align's offered padlock was last shown on screen.
    pub(crate) offer_shown: Option<egui::Pos2>,
    /// An Align "Constraints are not satisfied" asked about, which Remove Constraints does again.
    pub(crate) align_pending: Option<(DimRef, DimRef, P2, Which)>,
    /// "Constraints are not satisfied", asked until Remove Constraints or Cancel.
    pub(crate) unsatisfied: Option<super::dimensions::Unsatisfied>,
    /// Create Parameter…, for a dimension's label.
    pub(crate) creating: Option<super::dimensions::Creating>,
    /// What a tool of the views couldn't do, for the status bar.
    pub(crate) status: Option<String>,
    /// Where on screen the view was last shown.
    pub(crate) pane: Option<Rect>,
    /// Where the view shown, a plan, an elevation or {3D}, was last drawn, as `view_2d` and `family_3d` were given it: what a test
    /// reads to see it clear of the tabs.
    #[cfg(test)]
    pub(crate) drawn: Option<Rect>,
    /// Where the pointer was last over {3D} and the camera {3D} was seen through, and the form or nested instance under it
    /// there (T11's hover).
    pub(crate) hover3d: Option<(egui::Pos2, bimcraft_core::view3d::Camera, Option<bimcraft_core::family::views::Part>)>,
    /// Pivot, on: the line or plane the next click pins.
    pub(crate) pivoting: Option<Guid>,
    /// A grip being dragged, and where the pointer was (the view's mm).
    pub(super) grip: Option<(super::pivot::Grip, P2)>,
    /// Where the selected element's grips were last shown on screen.
    pub(crate) grips_shown: Vec<(super::pivot::Grip, egui::Pos2)>,
    /// What is typed in a pivot's rows of Properties: its element, its angle, its minimum and its maximum.
    pub(crate) pivot_text: Option<(Guid, String, String, String)>,
    /// The planes under the pointer, where several lie on one another (a Sill plane on Ref. Level, F10c), and which of them
    /// a click takes: Tab steps through them, as Revit's Tab does.
    pub(crate) under: Vec<Guid>,
    pub(crate) cycle: usize,
    /// Selectable elements under the pointer in the active view.
    pub(crate) stack: Vec<Picked>,
    pub(crate) stack_at: usize,
    stack_key: Option<StackKey>,
    /// Tab's candidates for connected reference lines and plane traces.
    pub(crate) chain_candidates: Vec<crate::chain::Candidate<Picked>>,
    pub(crate) chain_index: usize,
    pub(crate) chain_active: bool,
    pub(crate) chain_view: Option<Which>,
    /// Paste following the pointer (`clipboard.rs`).
    pub(crate) pasting: Option<super::clipboard::Pasting>,
    /// Paste Aligned to Selected Views' dialog, open.
    pub(crate) paste_views: Option<super::clipboard::PasteViews>,
}

#[derive(PartialEq)]
pub(super) enum StackKey {
    Drawing {
        which: Which,
        at: egui::Pos2,
        pane: Rect,
        scene_key: u64,
        by_face: bool,
        pins: bool,
    },
    ThreeD {
        at: egui::Pos2,
        pane: Rect,
        cam: bimcraft_core::view3d::Camera,
        scene_key: u64,
        /// Refining the displayed scene can change a surface under a stationary pointer.
        mesh: usize,
        picture: Option<bimcraft_core::model::Id>,
        pins: bool,
    },
}

impl Views {
    pub(super) fn stack_matches(&self, key: &StackKey) -> bool {
        self.stack_key.as_ref() == Some(key)
    }

    pub(crate) fn clear_stack(&mut self) {
        self.stack.clear();
        self.stack_at = 0;
        self.stack_key = None;
    }

    pub(super) fn set_stack(&mut self, key: StackKey, hits: Vec<Picked>) {
        let same_view = match (&self.stack_key, &key) {
            (Some(StackKey::Drawing { which: a, .. }), StackKey::Drawing { which: b, .. }) => a == b,
            (Some(StackKey::ThreeD { .. }), StackKey::ThreeD { .. }) => true,
            _ => false,
        };
        if !same_view || hits != self.stack {
            self.stack_at = 0;
        }
        self.stack = hits;
        self.stack_key = Some(key);
    }

    pub(super) fn step_stack(&mut self, reverse: bool) {
        if self.stack.len() > 1 {
            let len = self.stack.len();
            self.stack_at = (self.stack_at + if reverse { len - 1 } else { 1 }) % len;
        }
    }

    /// The frame relative to which this view's zoom and pan were recorded.
    pub(super) fn fit_for(&self, which: Which) -> Option<View> {
        self.fitted.get(&which).map(|(_, view)| *view)
    }

    /// Only an explicit Zoom to Fit needs this comparison. The cached room may still include a temporarily hidden
    /// host or describe the family before a drag. Use the same visible geometry as the new fit.
    pub(super) fn at_fit(&mut self, which: Which) -> Option<bool> {
        let c = self.cache.as_mut().and_then(Arc::get_mut).filter(|c| c.which == which)?;
        Some(c.view == c.staged.fitted(which, c.view.width, c.view.height))
    }

    /// Restore the world frame in the pane that is showing it now.
    pub(super) fn restore_fit(&mut self, which: Which, mut saved: View) {
        if let Some((_, current)) = self.fitted.get_mut(&which) {
            (saved.width, saved.height) = (current.width, current.height);
            if *current != saved {
                *current = saved;
                self.cache = None;
            }
        }
    }

    /// Keep pictures only for views whose tabs are still open in this document.
    pub(crate) fn retain_tiles(&mut self, open: &[Option<Which>]) {
        self.tiles_2d.retain(|which, _| open.contains(&Some(*which)));
        if !open.contains(&None) {
            self.tile_3d = None;
        }
    }
}

/// A selected extrusion's Start or End (`end`) being dragged by its handle: where the pointer was (the view's
/// millimetres), the normal it moves along, the view as the drag began (the pointer is read through it), what the end was
/// typed before and the form's tag (what Escape puts back), and the view it is dragged in with the last pass it was drawn in.
#[derive(Clone)]
pub(crate) struct EndDrag {
    pub(super) end: bool,
    last: P2,
    n: [f64; 3],
    view: View,
    pub(super) before: String,
    pub(super) tag: u64,
    which: Which,
    seen: u64,
}

/// Whether symbol `mark` of family `f` is under `q`: a line's strokes, a dot's circle, a region inside it or on its boundary (its
/// lines change by Edit Boundary), and a text by its box and by its lettering where that runs past it.
pub(super) fn symbol_covers(m: &bimcraft_core::model::Model, f: &Family, mark: &PaperMark, q: P2, reach: f64) -> bool {
    use bimcraft_core::geom::{contains, dist_to_segment};
    match mark {
        PaperMark::Line { pts, .. } => pts.windows(2).any(|w| dist_to_segment(q, w[0], w[1]) <= reach),
        PaperMark::Fill { shape, .. } => {
            shape.regions.iter().any(|r| contains(&r.outer, q) && !r.holes.iter().any(|h| contains(h, q)))
                || shape.lines.iter().any(|l| l.curve.dist(q) <= reach)
        }
        PaperMark::Dot { centre, radius } => centre.dist(q) <= radius + reach,
        PaperMark::Label { .. } => {
            [bimcraft_core::render::annotation_label_box(m, f, mark), bimcraft_core::render::annotation_label_corners(m, f, mark)]
                .into_iter()
                .flatten()
                .any(|c| contains(&c, q) || (0..4).any(|k| dist_to_segment(q, c[k], c[(k + 1) % 4]) <= reach))
        }
    }
}

/// The planes the view draws under pixel `(x, y)` of `drawing` (within reach), each once, nearest first.
pub(super) fn planes_under(drawing: &Drawing, staged: &Staged, at: (f32, f32)) -> Vec<Guid> {
    let mut out: Vec<Guid> = Vec::new();
    for g in drawing.pick_all(at, 6.0).into_iter().filter_map(|id| staged.plane_of(id)) {
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

/// The family's reference lines as the chain builder sees them: their real 3D ends, so a chain joins only lines that
/// actually meet in 3D, whatever the view shows.
fn ref_line_chains(lines: &[RefLine]) -> Vec<bimcraft_core::chain::ChainLine<Picked, [f64; 3]>> {
    use bimcraft_core::chain::{ChainEnds, ChainLine};
    lines.iter().filter_map(|l| Some(ChainLine { key: Picked::Line(l.guid), ends: ChainEnds::of_segment(l.start, l.end)? })).collect()
}

/// The family's reference planes as traces in `which`: a plane the view looks at edge-on has none and joins nothing.
fn ref_plane_chains(planes: &[RefPlane], st: &Staged, which: Which) -> Vec<bimcraft_core::chain::ChainLine<Picked>> {
    use bimcraft_core::chain::{ChainEnds, ChainLine};
    planes
        .iter()
        .filter_map(|p| {
            let (a, b) = plane_trace(st, which, &p.frame())?;
            Some(ChainLine { key: Picked::Plane(p.guid), ends: ChainEnds::of_line(a, b)? })
        })
        .collect()
}

/// A view drawn: what it was drawn of, its scratch model, its frame and drawing (to pick in) and its picture.
pub(super) struct Cached {
    key: u64,
    pub(super) which: Which,
    pub(super) staged: Staged,
    pub(super) view: View,
    drawing: Drawing,
    pick_geometry: std::sync::OnceLock<fv::PickGeometry>,
    /// Form pieces for Cut and Join, built only when either tool queries this view.
    cutting_pieces: std::sync::OnceLock<Vec<(usize, bimcraft_core::family::Piece)>>,
    /// An elevation's hidden-line picture, which its drawing is painted over; and the picture itself, kept for a test.
    texture: Option<TextureHandle>,
    #[cfg(test)]
    picture: Option<bimcraft_core::view3d::Image>,
}

impl Cached {
    /// The view in `pane`: the paper, an elevation's picture, and the drawing over it.
    fn paint(&self, painter: &egui::Painter, pane: Rect, thin: bool) {
        painter.rect_filled(pane, 0.0, crate::canvas::color(bimcraft_core::render::PAPER));
        if let Some(t) = &self.texture {
            let at = Rect::from_min_size(pane.min, vec2(self.view.width as f32, self.view.height as f32));
            painter.image(t.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        crate::canvas::paint(painter, crate::canvas::Place::at(pane.min), &self.drawing, &[], None, thin, &[]);
    }
}

#[derive(Default)]
struct Tile2d {
    cache: Option<Arc<Cached>>,
}

pub(super) struct Tile3d {
    pub(super) key: (u64, [u32; 2]),
    pub(super) texture: TextureHandle,
}

#[cfg(test)]
impl FamilyEditor {
    pub(crate) fn view_model(&self) -> Option<&Model> {
        Some(&self.views.cache.as_ref()?.staged.model)
    }

    /// The view shown's pixels, as its drawing paints over its picture: what a test reads where the painted vectors are.
    pub(crate) fn view_pixels(&self) -> Option<ColorImage> {
        let c = self.views.cache.as_ref()?;
        let rgba = bimcraft_core::render::rgba(&c.drawing, c.picture.as_ref()).ok()?;
        let pixels = rgba.as_chunks::<4>().0.iter().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect();
        Some(ColorImage::new([c.view.width as usize, c.view.height as usize], pixels))
    }
}

impl FamilyEditor {
    /// The name its view `which` goes by: a truss family's one view, its plan, shows the truss from its side.
    pub(crate) fn view_title(&self, which: Option<Which>) -> String {
        view_title(which.map(|w| if self.is_truss() { Which::Elevation(bimcraft_core::family::views::Side::Front) } else { w }))
    }
}

/// The name a family's view goes by, as Revit's browser and title name it.
pub(crate) fn view_title(which: Option<Which>) -> String {
    match which {
        None => tf("3D View: {}", &[document::VIEW]),
        Some(Which::Plan) => tf("Floor Plan: {}", &[t("Ref. Level")]),
        Some(Which::Ceiling) => tf("Ceiling Plan: {}", &[t("Ref. Level")]),
        Some(Which::Elevation(side)) => tf("Elevation: {}", &[t(side.name())]),
    }
}

/// What the view's tab says after the family's name.
pub(crate) fn view_tab(which: Option<Which>) -> String {
    match which {
        None => document::VIEW.to_string(),
        Some(_) => view_title(which),
    }
}

/// The plane a view draws on until another is Set, as Revit's: Ref. Level in plan and in {3D} (none), the Center plane an
/// elevation faces.
pub(super) fn default_work_plane(which: Option<Which>) -> PlaneRef {
    match which {
        None | Some(Which::Plan | Which::Ceiling) => PlaneRef::Plane(REF_LEVEL),
        Some(Which::Elevation(Side::Front | Side::Back)) => PlaneRef::Plane(CENTER_FRONT_BACK),
        Some(Which::Elevation(Side::Left | Side::Right)) => PlaneRef::Plane(CENTER_LEFT_RIGHT),
    }
}

/// How far beyond what the family takes up {3D} draws its work plane, mm: as far as the plans and elevations frame past it.
pub(crate) const WORK_PLANE_MARGIN: f64 = 300.0;

/// The selection's colour in the family's views.
pub(crate) const PICKED: Color32 = Color32::from_rgb(40, 120, 230);
/// How far a dimension's tick reaches from its point, in points: what a padlock keeps clear of.
const TICK: f32 = 7.0;

/// How near a shape handle, in points, a press takes it.
const HANDLE: f32 = 10.0;

/// The plane a click would take where several lie on one another (F10c): lit, lighter than one selected.
const PRESELECT: Color32 = Color32::from_rgb(110, 170, 240);
/// Work Plane > Show's tint, the project's 3D view's.
pub(crate) const TINT: Color32 = crate::workplane::TINT;

impl Views {
    /// The things Tab is lighting: a chain of reference lines or planes, or none.
    pub(crate) fn chain_members(&self) -> Vec<Picked> {
        if !self.chain_active {
            return Vec::new();
        }
        self.chain_candidates.get(self.chain_index).map(|c| c.members()).unwrap_or_default()
    }

    pub(crate) fn chain_clear(&mut self) -> bool {
        let was = self.chain_active || !self.chain_candidates.is_empty();
        self.chain_candidates.clear();
        self.chain_index = 0;
        self.chain_active = false;
        self.chain_view = None;
        was
    }

    pub(crate) fn chain_start3d(&mut self, list: Vec<crate::chain::Candidate<Picked>>, shift: bool) {
        self.chain_index = if shift { list.len().saturating_sub(1) } else { 0 };
        self.chain_candidates = list;
        self.chain_active = !self.chain_candidates.is_empty();
        self.chain_view = None;
    }

    pub(crate) fn chain_advance(&mut self, shift: bool) {
        let n = self.chain_candidates.len();
        if n == 0 {
            self.chain_clear();
            return;
        }
        self.chain_index = if shift { (self.chain_index + n - 1) % n } else { (self.chain_index + 1) % n };
        self.chain_active = true;
    }

    /// The work plane of the view shown.
    pub(crate) fn work_plane(&self) -> PlaneRef {
        self.work_planes.get(&self.shown).copied().unwrap_or_else(|| default_work_plane(self.shown))
    }

    /// The work plane of the view shown made `plane`.
    pub(crate) fn set_work_plane(&mut self, plane: PlaneRef) {
        self.work_planes.insert(self.shown, plane);
    }

    /// Another view shown: the tool and the drag in hand go, the selection stays.
    pub(crate) fn show(&mut self, which: Option<Which>) {
        if self.shown != which {
            self.shown = which;
            self.chain_clear();
            self.clear_stack();
            self.drawing = None;
            self.picking = None;
            self.drag = None;
            self.dimensioning = None;
            self.witnessing = None;
            self.dim_kind = Default::default();
            self.aligning = None;
            self.align_lock = None;
            self.align_lock_3d = None;
            self.align_point_3d = None;
        }
    }
}

#[cfg(test)]
impl FamilyEditor {
    /// The padlocks shown while a form is sketched, where they are on screen in the view shown (F7b).
    pub(crate) fn sketch_padlocks_shown(&self) -> Vec<(egui::Pos2, super::sketch::Padlock)> {
        let (Some(c), Some(pane), Some(frame)) = (self.views.cache.as_ref(), self.views.pane, self.sketch_frame()) else {
            return Vec::new();
        };
        let on_screen = |q: P2| {
            let (x, y) = c.view.px(super::sketch::in_view(&c.staged, c.which, &frame, q));
            Some(pane.min + vec2(x, y))
        };
        self.sketch_padlocks(&on_screen, &drawn_lines(&c.drawing, pane.min))
    }

    /// The view's drawing's lines on screen.
    pub(crate) fn view_lines_shown(&self) -> Vec<[egui::Pos2; 2]> {
        match (self.views.cache.as_ref(), self.views.pane) {
            (Some(c), Some(pane)) => drawn_lines(&c.drawing, pane.min),
            _ => Vec::new(),
        }
    }

    /// The sketch's lines and the view's drawing on screen, while a form is sketched: what its padlocks keep off.
    pub(crate) fn sketch_lines_shown(&self) -> Vec<[egui::Pos2; 2]> {
        let (Some(c), Some(pane), Some(frame), Some(s)) =
            (self.views.cache.as_ref(), self.views.pane, self.sketch_frame(), self.sketch.as_ref())
        else {
            return Vec::new();
        };
        let on_screen = |q: P2| {
            let (x, y) = c.view.px(super::sketch::in_view(&c.staged, c.which, &frame, q));
            pane.min + vec2(x, y)
        };
        let mut out = drawn_lines(&c.drawing, pane.min);
        for l in &s.sketch.lines {
            let pts: Vec<egui::Pos2> = l.curve.points().into_iter().map(on_screen).collect();
            out.extend(pts.windows(2).map(|w| [w[0], w[1]]));
        }
        out
    }
}

#[cfg(test)]
impl Views {
    /// Where point `p` of the family is in the picture shown, in its pixels.
    pub(crate) fn pixel_of(&self, p: [f64; 3]) -> Option<(f32, f32)> {
        let c = self.cache.as_ref()?;
        Some(c.view.px(c.staged.to_view(c.which, p)))
    }

    /// Where point `p` of the family is on screen, in the view shown.
    pub(crate) fn screen_of(&self, p: [f64; 3]) -> Option<egui::Pos2> {
        let (x, y) = self.pixel_of(p)?;
        Some(self.pane?.min + vec2(x, y))
    }

    /// Every point the drawing of the plan or elevation shown paints, its lettering's included, on screen: each elevation mark's
    /// (with its name) apart, then the rest.
    pub(crate) fn ink_on_screen(&self) -> (Vec<Vec<egui::Pos2>>, Vec<egui::Pos2>) {
        let (Some(c), Some(pane)) = (self.cache.as_ref(), self.pane) else { return Default::default() };
        let mut marks: std::collections::BTreeMap<bimcraft_core::ids::Id, Vec<egui::Pos2>> = Default::default();
        let mut rest = Vec::new();
        for (p, o) in c.drawing.prims.iter().zip(&c.drawing.owners) {
            if matches!(p, bimcraft_core::render::Prim::Image { .. }) {
                continue;
            }
            let pts = p.points().into_iter().map(|(x, y)| pane.min + vec2(x, y));
            match o.filter(|id| matches!(c.staged.model.elements.get(*id), Some(Element::Elevation(_)))) {
                Some(id) => marks.entry(id).or_default().extend(pts),
                None => rest.extend(pts),
            }
        }
        (marks.into_values().collect(), rest)
    }
}

#[cfg(test)]
impl FamilyEditor {
    /// Type `name` previewed, as Family Types picks it.
    pub(crate) fn preview_type(&mut self, name: &str) {
        if let Some(i) = self.types.iter().position(|(n, _)| n == name) {
            self.picked = i;
        }
    }
}

impl FamilyEditor {
    /// Whether the family's view shown is a plan or an elevation of a family that isn't adaptive: where planes are drawn.
    pub(crate) fn editing_2d(&self) -> bool {
        self.views.shown.is_some() && self.adaptive.is_none()
    }

    /// The plane selected, while it alone is and the family has it.
    pub(crate) fn selected_plane(&self) -> Option<Guid> {
        match self.only_selected() {
            Some(Picked::Plane(g)) => Some(g),
            _ => None,
        }
    }

    /// Reference Plane (RP): the tool, in a plan or an elevation of a family that isn't adaptive; the selection goes.
    pub(crate) fn reference_plane_tool(&mut self) {
        self.datum_tool(false);
    }

    /// Reference Line (FE-11): the tool, where Reference Plane's is; its line lies on the view's work plane.
    pub(crate) fn reference_line_tool(&mut self) {
        self.datum_tool(true);
    }

    /// Reference Plane's tool, or Reference Line's (`line`), on; the selection goes.
    fn datum_tool(&mut self, line: bool) {
        if self.editing_2d() {
            self.drop_tools();
            self.last_tool = Some(if line { "Reference Line" } else { "Reference Plane" });
            self.views.drawing = Some(None);
            self.views.drawing_line = line;
        }
    }

    /// Plane `g` of the family's own taken away; refused, saying why, while a form or a line is drawn on it or for a datum.
    pub(crate) fn delete_plane(&mut self, g: Guid) -> Result<(), String> {
        let mut f = self.family()?;
        if self.planes.iter().any(|p| p.guid == g && p.datum()) {
            return Err(t("a datum stays: it can't be deleted").to_string());
        }
        if f.category == Category::Column && f.top_level().is_some_and(|p| p.guid == g) {
            return Err(t("a column's top level stays: its shaft goes up to it").to_string());
        }
        if let Some(e) = self.deletion_refusal(&[Picked::Plane(g)]) {
            return Err(e);
        }
        let on = f.hosted_on(g);
        if !on.is_empty() {
            return Err(tf("the plane can't go while {} is drawn on it", &[&on.join(", ")]));
        }
        self.planes.retain(|p| p.guid != g);
        f.forget_reference(g);
        self.dimensions = f.dimensions;
        self.selection.forget(Picked::Plane(g));
        Ok(())
    }

    /// Whether plane `g` is hidden for now (Temporary Hide/Isolate).
    fn plane_hidden(&self, g: Guid) -> bool {
        self.temp_hidden_plane(g)
    }

    /// The scratch model view `which` is drawn of, staged: the family as Preview Visibility and Temporary Hide/Isolate show it;
    /// while Preview Visibility is off, the solid forms the type hides a second component of their own, halftone, so they
    /// can still be seen and picked (not for a door or a window, whose wall holds one opening).
    fn staged(&self, base: &Model, which: Which) -> Result<Staged, String> {
        let f = self.family()?;
        let values = self.values();
        // The form being sketched again is left out: its sketch stands for it.
        let editing = self.sketch.as_ref().and_then(|s| s.index);
        // What the view's Visibility Settings leave out, at the document's Detail Level, drawn halftone too. A plan's cut plane
        // is its View Range's.
        let cut = match which {
            Which::Plan => self.views.kept.range_of(which).cut,
            // The ceiling plan and the elevations cut at the project's default cut height, not the scratch level's range: a
            // family view keeps a View Range for its floor plan alone, and the scratch level's is that default.
            Which::Ceiling | Which::Elevation(_) => bimcraft_core::model::CUT_HEIGHT,
        };
        let by_view = fv::hidden_in(&f, &values, Some(which), self.views.detail, cut);
        // The forms drawn apart for an override or Reveal Hidden Elements, and the forms drawn in halftone.
        let apart = self.apart_forms(Some(which), &f, &values, &by_view);
        let mut shown = f.clone();
        // The symbolic lines being sketched again, likewise.
        for i in self.sketched_symbols() {
            if let Some(y) = shown.symbols.get_mut(i) {
                y.visible = Some(Expr::Number(0.0));
            }
        }
        let mut ghost = vec![false; shown.forms.len()];
        for (i, form) in shown.forms.iter_mut().enumerate().filter(|(_, form)| !form.void) {
            if self.temp_only_form(i) || self.kept_hides_form(Some(which), i) || editing == Some(i) {
                form.visible = Some(Expr::Number(0.0));
                continue;
            }
            let in_type = form.visible.as_ref().is_some_and(|v| crate::adaptive_editor::worth(v, &values) == Some(0.0));
            ghost[i] = !self.document.preview_visibility && (in_type || by_view[i]);
            if ghost[i] {
                form.visible = None;
                form.visibility = None;
            }
        }
        let mut extra: Vec<(String, Family, Override)> = Vec::new();
        if let Some(g) = apart_family(&shown, &values, 1, |i| ghost[i])? {
            extra.push((format!("{} {GHOST}", self.name.trim()), super::placeable(g), Override { halftone: true, ..Default::default() }));
        }
        // What is drawn where no item of its array stands, but for a form being sketched again.
        if !self.document.preview_visibility
            && let Some(g) = super::lit3d::drawn_apart(&shown, &values, extra.len() as u64 + 1)?
        {
            let halftone = Override { halftone: true, ..Default::default() };
            extra.push((format!("{} (drawn)", self.name.trim()), super::placeable(g), halftone));
        }
        for (i, o) in &apart {
            if let Some(g) = apart_family(&shown, &values, extra.len() as u64 + 1, |k| k == *i)? {
                extra.push((format!("{} (form {})", self.name.trim(), i + 1), super::placeable(g), o.clone()));
            }
        }
        for (i, form) in shown.forms.iter_mut().enumerate() {
            form.cutting_only = ghost[i] || apart.iter().any(|(k, _)| *k == i);
        }
        let mut model = self.scratch(base, &shown)?;
        // Each placed beside the family, with its override; a door's or a window's where its family's axes are in the wall: its
        // opening's frame.
        let mut overrides: Vec<(Guid, Override)> = Vec::new();
        let mut copies: Vec<Id> = Vec::new();
        if !extra.is_empty() {
            let mut s = Session::new();
            s.model = Arc::new(model);
            let type_name = self.types.get(self.picked).map(|(n, _)| n.clone()).unwrap_or_default();
            let frame = s.model.elements.values().find_map(|e| match e {
                Element::Door(o) | Element::Window(o) => s.model.opening_frame(o),
                _ => None,
            });
            for (name, mut g, o) in extra {
                super::stand_alone(&mut g);
                let mut place = json!({"family": name, "type": type_name, "at": [0, 0], "params": self.preview_params});
                if let Some((p, _, z)) = frame {
                    (place["at"], place["offset"]) = (json!([p.0, p.1]), json!(z));
                }
                super::at_origin(&f, &mut place);
                s.model_mut().families.insert(name.clone(), g);
                let made = s.execute("component", &place)?;
                if let Some(id) = made["id"].as_u64() {
                    copies.push(id);
                    if let Some(guid) = s.model.elements.guid(id) {
                        overrides.push((guid, o));
                    }
                }
            }
            model = Arc::unwrap_or_clone(s.model);
        }
        let host_hidden = self.temp_hidden_host();
        // Its planes where the type's dimensions put them.
        let flexed = f.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| f.clone());
        let mut st = fv::stage(model, &flexed, &values, &|g| {
            // A truss family has no centre: its sample truss says where it is.
            let datum = self.is_truss() && flexed.planes.iter().all(|p| p.guid != g || p.datum());
            !self.plane_hidden(g) && !datum
        });
        for id in copies {
            st.identify_copy(id);
        }
        // What the floor plan sees, once its View Range is set.
        if which == Which::Plan {
            st.seen = self.views.kept.seen(which);
        }
        // Each view drawn of the scratch project: the plan (and the ceiling plan) of its level, and its four elevations.
        // The level's own: its floor plan's, or its ceiling plan's while that is shown.
        let level = if which == Which::Ceiling { Which::Ceiling } else { Which::Plan };
        let mut ids = vec![(st.level, level)];
        ids.extend(Side::ALL.iter().filter_map(|s| Some((st.elevation(*s)?, Which::Elevation(*s)))));
        for (id, of) in ids {
            let graphics = match st.model.elements.get_mut(id) {
                Some(Element::Level(l)) => {
                    // The floor plan's View Range; a ceiling plan cuts where a project's does.
                    if of == Which::Plan {
                        l.view_range = self.views.kept.range_of(of);
                    }
                    &mut l.graphics
                }
                Some(Element::Elevation(s)) => &mut s.graphics,
                _ => continue,
            };
            graphics.detail = self.views.detail;
            for (g, o) in &overrides {
                graphics.elements.insert(*g, o.clone());
            }
            if host_hidden {
                graphics.categories.insert("wall".into(), Override { hidden: true, ..Default::default() });
            }
            // The view's own Visibility/Graphics, under what the document sets for now.
            super::view_graphics::lay_over(graphics, &self.views.kept.drawn_graphics(Some(of)));
        }
        Ok(st)
    }

    /// The view shown fitted afresh the next time it is drawn (Zoom to Fit): to the room the family takes up now.
    pub(super) fn refit(&mut self) {
        match self.views.shown {
            Some(which) => {
                self.views.fitted.remove(&which);
                self.views.room_fit.remove(&which);
            }
            None => self.views.fitted.clear(),
        }
        self.views.cache = None;
    }

    /// The view shown, drawn again when what it shows or how it's looked at changes.
    fn refresh_view(&mut self, ctx: &Context, base: &Model, which: Which, size: [u32; 2], revision: Option<u64>) {
        let (zoom, pan) = self.views.frames.get(&which).copied().unwrap_or((1.0, (0.0, 0.0)));
        let key = {
            let mut h = DefaultHasher::new();
            (
                self.picked,
                self.name.trim(),
                which,
                size,
                self.document.preview_visibility,
                self.temporary(),
                self.views.detail,
                crate::style::canvas_dark(),
            )
                .hash(&mut h);
            match revision {
                Some(generation) => generation.hash(&mut h),
                None => self.family().ok().map(|f| serde_json::to_string(&f).unwrap_or_default()).hash(&mut h),
            }
            // The view's own graphics and range.
            self.views.kept.key(Some(which)).hash(&mut h);
            (base.materials.len(), base.images.len()).hash(&mut h);
            // The form being sketched again, which the view leaves out.
            self.sketch.as_ref().and_then(|s| s.index).hash(&mut h);
            self.sketched_symbols().hash(&mut h);
            (zoom.to_bits(), pan.0.to_bits(), pan.1.to_bits()).hash(&mut h);
            h.finish()
        };
        if self.views.cache.as_ref().is_some_and(|c| c.key == key) {
            return;
        }
        let kept = self.views.fitted.get(&which).filter(|(at, _)| *at == size).map(|(_, v)| *v);
        let dragging = self.views.moving.is_some()
            || self.views.edge_drag.is_some()
            || self.views.end_drag.is_some()
            || self.views.param_drag.is_some()
            || self.views.drag.is_some()
            || self.views.grip.is_some();
        // Lines drawn by clicks hold an elevation still as a drag does, however far past the family they go.
        let drawing = matches!(which, Which::Elevation(_)) && self.drawing_lines();
        let across = self.views.across.get(&which).copied();
        let holding = dragging || drawing;
        let graphics = self.views.kept.key(Some(which));
        let room_fit = self.views.room_fit.get(&which).copied();
        let drawn = self.staged(base, which).and_then(|mut st| {
            let now = st.to_view(which, [0.0; 3]).0;
            let kept = kept.map(|v| match across {
                Some(was) if drawing => View { cx: v.cx + now - was, ..v },
                _ => v,
            });
            // A view is fitted to the room the family takes up when it is first shown at this size and when Zoom to Fit asks
            // (`refit`), and keeps that frame while the family changes: a drag that takes a form past the room would
            // otherwise zoom the view out under the hand, frame after frame. Once nothing is dragged, a family grown past the
            // frame (a form sketched far off in a family that began empty, a file reloaded) is fitted again.
            // The room's fit (a plan's elevation marks wholly in) draws the view a few times: it is worked out again only when
            // the room, the view, its size or its graphics change, and not while a drag keeps the frame anyway.
            let fit_key = {
                let mut h = DefaultHasher::new();
                (st.room.0.map(f64::to_bits), st.room.1.map(f64::to_bits), which, size, &graphics).hash(&mut h);
                h.finish()
            };
            let room = match (kept, room_fit) {
                (Some(v), _) if holding => RoomFit { key: fit_key, bounds: st.room, view: v },
                (_, Some(fit)) if fit.key == fit_key => fit,
                _ => RoomFit { key: fit_key, bounds: st.room, view: st.fitted(which, size[0], size[1]) },
            };
            // Hiding or revealing the host changes the fit of the visible elements, but the family hasn't grown.
            // Keep the frame until an explicit fit, a resize or an edit that takes the family past its bounds.
            let fitted = match kept {
                Some(v) if holding || room_fit.is_some_and(|last| last.bounds == st.room) || holds(&v, &room.view) => v,
                _ => room.view,
            };
            let shown = st.draw_lines_at(which, fitted, zoom, P2(pan.0, pan.1))?;
            Ok((st, shown, fitted, room))
        });
        match drawn {
            Ok((staged, mut shown, fitted, room)) => {
                self.views.fitted.insert(which, (size, fitted));
                self.views.across.insert(which, staged.to_view(which, [0.0; 3]).0);
                // A drag's or a drawn line's frame is the kept one, no fit of the room: what was fitted before stays.
                if !(holding && kept.is_some()) {
                    self.views.room_fit.insert(which, room);
                }
                // A plane the view hides, revealed: its trace in magenta, as a form is (the drawing draws every plane in
                // the one colour, whatever its graphics).
                for (prim, owner) in shown.drawing.prims.iter_mut().zip(&shown.drawing.owners) {
                    if let bimcraft_core::render::Prim::Line { color, .. } = prim
                        && let Some(g) = owner.and_then(|o| staged.plane_of(o))
                        && let Some(c) = self.views.kept.revealed_plane(Some(which), g)
                    {
                        *color = c;
                    }
                }
                // The drawing is painted as vectors, as a project's plan is; an elevation's hidden-line picture goes under it, as a
                // section's does, dark on a dark canvas as the drawing over it is.
                let texture = shown.picture.as_ref().map(|image| {
                    let pixels = image.rgba.as_chunks::<4>().0.iter().map(|p| crate::canvas::color(Rgb(p[0], p[1], p[2]))).collect();
                    let picture = ColorImage::new([image.width as usize, image.height as usize], pixels);
                    ctx.load_texture("family-view", picture, TextureOptions::NEAREST)
                });
                self.views.cache = Some(Arc::new(Cached {
                    key,
                    which,
                    staged,
                    view: shown.view,
                    drawing: shown.drawing,
                    pick_geometry: Default::default(),
                    cutting_pieces: Default::default(),
                    texture,
                    #[cfg(test)]
                    picture: shown.picture,
                }));
                self.problem = self.family().ok().and_then(|f| super::missing_materials(base, &f));
            }
            Err(e) => {
                // Keep the last picture on screen: a mistyped label says what is wrong under the tab instead of leaving a blank
                // view, and the next good edit draws again.
                self.problem = Some(e);
            }
        }
    }

    /// A symbolic line, a fill or a label being drawn in the plan: its clicks, its preview, and the symbol it makes when it
    /// closes. Click the line's points and press Enter or double-click; click a fill's ring, its first point again or Enter;
    /// click where a label goes.
    #[allow(clippy::too_many_arguments)]
    fn symbol_in_view(
        &mut self,
        ui: &mut Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        view: View,
        pane: Rect,
        which: Which,
        staged: &Staged,
    ) -> Option<String> {
        // Snaps and points stay the view's; what is made of them goes on the plane.
        let on = self.lines_on(staged, which);
        // An elevation takes lines on a plane it looks at, and an array of 3D parts.
        let solid = self.views.symbol.as_ref().is_some_and(|d| d.kind == SymbolKind::Array) && self.picked_solid();
        if which != Which::Plan && !solid && (on.is_none() || !self.drawing_lines()) {
            self.views.symbol = None;
            return Some(t("annotation symbols are drawn in the plan").to_string());
        }
        let mut draw = self.views.symbol.take()?;
        // The points clicked stay where they are in the family, though the view now measures from elsewhere.
        if let (Some(was), Some(on)) = (&draw.on, &on) {
            on.keep(was, draw.points.iter_mut().chain(draw.last.iter_mut().map(|(end, _)| end)));
        }
        draw.on = on;
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            pane.min + vec2(x, y)
        };
        let at_view = |p: egui::Pos2| view.mm((p.x - pane.min.x, p.y - pane.min.y));
        // The same snaps as the project: the family's symbols, forms, reference planes and lines (`snap_targets`).
        let family = self.family().ok();
        let values = self.values();
        let targets = family.as_ref().map(|f| snap_targets(f, &values, staged, which, &[], false)).unwrap_or_default();
        let reach =
            bimcraft_core::snap::Reach { point: crate::canvas::SNAP / view.scale, line: f64::from(crate::canvas::PICK) / view.scale };
        let square = ui.input(|i| i.modifiers.shift);
        let snaps = self.active_snaps();
        let snap_to_coordinates = self.snap_to_coordinates && self.snap_once.is_none();
        let snap_step = if self.snap_step.is_finite() && self.snap_step > 0.0 { self.snap_step } else { 1.0 };
        // The marked points' guides and the points picked so far, as the project's (`rest_marks.rs`).
        let rest = self.views.rest.clone();
        let tolerance = f64::from(snaps.alignment_tolerance) / view.scale.max(1e-9);
        let snap_guided = |q: P2, from: &[P2]| {
            let found = family_found(targets.find(q, reach, from, square, &snaps), q, snap_to_coordinates.then_some(snap_step));
            rest.guided(found, q, from, tolerance, &snaps)
        };
        let snap_at = |q: P2, from: &[P2]| snap_guided(q, from).0;
        // A flip arrow keeps to the line it turns the family about when it is near it: there, it stays where it is clicked.
        let origin = family.as_ref().map_or([0.0; 3], Family::origin);
        let place_at = |q: P2| match draw.kind {
            SymbolKind::Flip(FlipWay::Hand) if (q.0 - origin[0]).abs() <= reach.point => P2(origin[0], snap_at(q, &[]).at.1),
            SymbolKind::Flip(FlipWay::Facing) if (q.1 - origin[1]).abs() <= reach.point => P2(snap_at(q, &[]).at.0, origin[1]),
            _ => snap_at(q, &draw.points).at,
        };
        let hover = response.hover_pos().filter(|p| pane.contains(*p)).map(at_view).map(place_at);
        let mut ring = None;
        if let Some(h) = response.hover_pos().filter(|p| pane.contains(*p)) {
            let (found, guides) = snap_guided(at_view(h), &draw.points);
            let lock = super::rest_marks::paint_guides(painter, &guides, &screen, &view);
            crate::canvas::snap_mark(
                painter,
                screen(found.at),
                found.guide.map(|g| screen(g.from)),
                found.kind,
                lock,
                crate::canvas::GuideLook::of(painter, false),
                found.kind.name().to_string(),
            );
            ring = self.views.rest.tick(Some(&found), h, ui.input(|i| i.time), snaps.mark_on_hover);
        }
        self.views.rest.paint(painter, &screen, ring);
        if ring.is_some() {
            ui.ctx().request_repaint();
        }
        // What Pick Lines picks and a tangent arc leaves along: the planes' traces and the lines drawn.
        let lines: Vec<(P2, P2)> = targets.straight();
        // The preview: what the shape would make with the pointer as its next point, or the line Pick Lines would copy.
        if draw.kind == SymbolKind::Lines
            && let Some(h) = hover
        {
            if self.views.lines.shape == bimcraft_core::draw::Shape::PickLines {
                let raw = response.hover_pos().map(at_view).unwrap_or(h);
                let near = lines
                    .iter()
                    .map(|(a, b)| (bimcraft_core::geom::dist_to_segment(raw, *a, *b), *a, *b))
                    .filter(|(d, _, _)| *d <= reach.line)
                    .min_by(|x, y| x.0.total_cmp(&y.0));
                if let Some((_, a, b)) = near {
                    painter.line_segment([screen(a), screen(b)], Stroke::new(2.5, PICKED));
                }
            }
            for c in self.line_preview(&draw, h, &lines) {
                painter.add(egui::Shape::line(c.points().iter().map(|p| screen(*p)).collect(), Stroke::new(1.5, PICKED)));
            }
        }
        // Array: the selection's copies where the click would put them.
        if draw.kind == SymbolKind::Array
            && let Some(h) = hover
        {
            let motions = self.array_preview(&draw.points, h);
            let picked = self.picked_symbols();
            let marks: Vec<PaperMark> = self.symbol_marks().into_iter().filter(|(i, _)| picked.contains(i)).map(|(_, m)| m).collect();
            let stroke = Stroke::new(1.0, PICKED);
            // 3D parts by the edges the view sees them with.
            let edges = family.as_ref().map(|f| self.picked_edges(f, &values, staged, which)).unwrap_or_default();
            for r in motions.iter().take(crate::canvas::ARRAY_GHOSTS) {
                painter.extend(edges.iter().map(|(a, b)| egui::Shape::line_segment([screen(r.map(*a)), screen(r.map(*b))], stroke)));
            }
            for r in motions.iter().take(crate::canvas::ARRAY_GHOSTS) {
                for m in &marks {
                    match m.moved(r) {
                        PaperMark::Line { pts, .. } => {
                            painter.add(egui::Shape::line(pts.iter().map(|p| screen(*p)).collect(), stroke));
                        }
                        PaperMark::Fill { shape, .. } => {
                            for l in &shape.lines {
                                painter.add(egui::Shape::line(l.points().iter().map(|p| screen(*p)).collect(), stroke));
                            }
                        }
                        PaperMark::Dot { centre, radius } => {
                            painter.circle_stroke(screen(centre), (radius * view.scale) as f32, stroke);
                        }
                        PaperMark::Label { at, .. } => {
                            painter.circle_stroke(screen(at), 3.0, stroke);
                        }
                    }
                }
            }
            // Between the ends, the part itself stands at none of them.
            let first = usize::from(self.arraying.method != crate::array::Method::Between);
            if let Some(n) = (!motions.is_empty()).then(|| motions.len() + first) {
                painter.text(
                    screen(h) + vec2(12.0, 12.0),
                    egui::Align2::LEFT_TOP,
                    tf(msg!("{} items"), &[&n.to_string()]),
                    egui::FontId::proportional(12.0),
                    PICKED,
                );
            }
        }
        for p in &draw.points {
            painter.circle_filled(screen(*p), 3.0, PICKED);
        }
        if matches!(draw.kind, SymbolKind::Label | SymbolKind::Text | SymbolKind::Revisions(_))
            && let Some(p) = hover
        {
            let at = screen(p);
            painter.line_segment([at + vec2(-6.0, 0.0), at + vec2(6.0, 0.0)], Stroke::new(1.0, PICKED));
            painter.line_segment([at + vec2(0.0, -6.0), at + vec2(0.0, 6.0)], Stroke::new(1.0, PICKED));
        }
        if let SymbolKind::Flip(way) = draw.kind {
            // The line it turns the family about, and the arrow where a click would place it.
            let mirror = match way {
                FlipWay::Hand => [pos2(screen(P2(origin[0], 0.0)).x, pane.min.y), pos2(screen(P2(origin[0], 0.0)).x, pane.max.y)],
                FlipWay::Facing => [pos2(pane.min.x, screen(P2(0.0, origin[1])).y), pos2(pane.max.x, screen(P2(0.0, origin[1])).y)],
            };
            painter.add(egui::Shape::dashed_line(&mirror, Stroke::new(1.0, PICKED), 8.0, 5.0));
            if let Some(p) = hover {
                let along = way.along();
                crate::flips::double_arrow(painter, screen(p), vec2(along.0 as f32, -along.1 as f32), PICKED);
            }
        }
        if draw.kind == SymbolKind::Dot
            && let Some(p) = hover
        {
            painter.circle_stroke(screen(p), view.scale as f32, Stroke::new(1.0, PICKED));
        }
        // A click that only puts the pointer in the view — just after a ribbon button — may arrive as a release without egui's
        // `clicked`; take it too, so the first point after switching tools lands. Not one on a dialog or a list over the view.
        let released = ui.input(|i| i.pointer.primary_released())
            && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| pane.contains(p))
            && response.contains_pointer();
        let clicked = response.clicked() || released;
        let pointer = response.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos()));
        if response.double_clicked() {
            // A double-click ends a chain, its first click having made the line; it makes a spline.
            self.snap_once = None;
            if draw.kind == SymbolKind::Lines {
                self.finish_line(&mut draw);
            }
        } else if clicked && let Some(p) = pointer.filter(|p| pane.contains(*p)).map(at_view).map(place_at) {
            self.snap_once = None;
            match draw.kind {
                SymbolKind::Flip(way) => {
                    self.place_flip(way, p);
                    return None;
                }
                SymbolKind::Label => {
                    self.place_label(p);
                    return None;
                }
                SymbolKind::Text => {
                    self.place_text(p);
                    return None;
                }
                SymbolKind::Dot => {
                    self.place_dot(p);
                    return None;
                }
                SymbolKind::Revisions(units) => {
                    self.place_revision_table(p, units);
                    return None;
                }
                SymbolKind::Lines => {
                    // Pick Lines takes the line under the pointer itself, not where it snaps.
                    let at =
                        if self.views.lines.shape == bimcraft_core::draw::Shape::PickLines { pointer.map(at_view).unwrap_or(p) } else { p };
                    self.views.status = self.line_click(&mut draw, at, &lines, reach.line);
                }
                SymbolKind::Array => {
                    let (made, said) = self.array_click(&mut draw.points, p, Some((staged, which)));
                    self.views.status = said;
                    if made {
                        // Made: the tool is put down, the selection kept.
                        return None;
                    }
                }
            }
        }
        // Enter ends a chain, and makes a spline; Escape lets one go, and with none going puts the tool down.
        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            if draw.kind == SymbolKind::Lines {
                self.finish_line(&mut draw);
            } else {
                draw.points.clear();
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if matches!(draw.kind, SymbolKind::Lines | SymbolKind::Array) && !draw.points.is_empty() {
                draw.points.clear();
            } else {
                self.views.symbol = None;
                return None;
            }
        }
        self.views.symbol = Some(draw);
        None
    }

    /// The symbols as the plan draws them, each with its place in the family's list.
    /// A title block's paper, its edge never printed, and its drawing area dashed inside it: on the canvas whatever tool is
    /// on, never moved, and snapped to as the family's own lines are ([`FamilyEditor::paper_segments`]).
    fn paint_paper(&self, painter: &egui::Painter, view: View, pane: Rect) {
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            pane.min + vec2(x, y)
        };
        self.paint_sample(painter, screen);
        for (corners, dashed) in self.paper_outlines() {
            let pts: Vec<egui::Pos2> = rectangle(corners).into_iter().map(screen).collect();
            if dashed {
                painter.add(egui::Shape::dashed_line(&pts, Stroke::new(1.0, crate::style::canvas_pal().accent), 6.0, 4.0));
            } else {
                painter.add(egui::Shape::line(pts, Stroke::new(1.5, pal().muted)));
            }
        }
    }

    /// The family's dimensions while a symbol is drawn or a text written, as they stand, none picked: what is drawn by them
    /// stays in sight (a title block's Sheet Width and Sheet Height among them).
    #[allow(clippy::too_many_arguments)]
    fn paint_dimensions_under_a_tool(
        &self,
        painter: &egui::Painter,
        view: View,
        pane: Rect,
        which: Which,
        st: &Staged,
        units: bimcraft_core::units::Units,
    ) {
        let Ok(drawn) = self.shown_family() else { return };
        let values = self.values();
        let flexed = drawn.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| drawn.clone());
        let on_screen = dims::screen_of(view, pane.min);
        for m in dims::marks_of(&drawn, &flexed, &values, st, which, None) {
            dims::paint(painter, &m, &on_screen, false, units, None);
        }
    }

    /// A title block's paper for the type shown, and its drawing area (`true`: dashed): what its canvas outlines and never
    /// prints. Nothing for any other family, or one that doesn't build.
    fn paper_outlines(&self) -> Vec<([P2; 2], bool)> {
        if self.category != bimcraft_core::family::Category::TitleBlock {
            return Vec::new();
        }
        self.family().map(|f| f.outlines(&self.values())).unwrap_or_default()
    }

    /// The draft as its canvas draws it: a label's part that says nothing shows its Sample Value, or its parameter's name, as
    /// the scratch project's drawing does (`FamilyEditor::scratch`), so what picks and lights a label is what is lettered.
    pub(super) fn shown_family(&self) -> Result<Family, String> {
        let mut f = self.family()?;
        (f.samples, f.show_drawn) = (true, !self.document.preview_visibility);
        Ok(f)
    }

    fn symbol_marks(&self) -> Vec<(usize, PaperMark)> {
        let Some(f) = self.shown_family().ok() else { return Vec::new() };
        let values = self.values();
        bimcraft_core::family::annotation::marks_indexed(&f, &values).unwrap_or_default()
    }

    /// The point grip `node` of symbol `i` runs to: a line's point before it (its other end, for its first); none for an
    /// arc's grip.
    fn grip_neighbour(&self, i: usize, node: SymbolNode) -> Option<P2> {
        // The symbol itself, listed after its array's copies.
        let mark = self.symbol_marks().into_iter().rfind(|(k, _)| *k == i).map(|(_, m)| m)?;
        match (node, mark) {
            (SymbolNode::Line(k), PaperMark::Line { pts, .. }) => {
                let j = if k == 0 { 1 } else { k - 1 };
                pts.get(j).copied()
            }
            _ => None,
        }
    }

    /// The straight line nearest `q` in view `which`, within `reach`, that Trim/Extend can take as its boundary: a
    /// symbol's, a reference line, a plane's trace, a form's edge.
    pub(super) fn boundary_at(&self, which: Which, q: P2, reach: f64) -> Option<(P2, P2)> {
        let st = self.views.staged_for(which)?;
        let f = self.family().ok()?;
        let lines = snap_targets(&f, &self.values(), st, which, &[], false).straight();
        lines
            .into_iter()
            .filter(|(a, b)| a.dist(*b) > 1e-9)
            .map(|(a, b)| (bimcraft_core::geom::dist_to_segment(q, a, b), a, b))
            .filter(|(d, ..)| *d <= reach)
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(_, a, b)| (a, b))
    }

    /// The piece of a symbol nearest `q`, within `reach`, of the kinds `which` takes: which symbol, and the piece's ends.
    pub(super) fn symbol_piece_at(&self, q: P2, reach: f64, which: Pieces) -> Option<(usize, (P2, P2))> {
        nearest_piece(&self.symbol_pieces(which), q, reach)
    }

    /// The symbols' pieces of the kinds `which` takes, each with its symbol.
    pub(super) fn symbol_pieces(&self, which: Pieces) -> Vec<(usize, (P2, P2))> {
        let mut out = Vec::new();
        for (i, mark) in self.symbol_marks() {
            let part = self.symbols.get(i).map(|y| y.part);
            match mark {
                PaperMark::Line { pts, .. }
                    if part == Some(super::Part::Line)
                        || (which == Pieces::Curves && matches!(part, Some(super::Part::Arc | super::Part::Curve))) =>
                {
                    out.extend(pts.windows(2).map(|w| (i, (w[0], w[1]))));
                }
                _ => {}
            }
        }
        out
    }

    /// The members that move with the edge under Align, unless they also own the fixed edge.
    fn align_members(&self, reference: DimRef, target: Guid) -> Vec<usize> {
        let Some(i) = self.symbols.iter().position(|y| y.ident.1 == target) else { return Vec::new() };
        let members: Vec<usize> = self
            .whole_groups(&[Picked::Symbol(i)])
            .into_iter()
            .filter_map(|p| if let Picked::Symbol(i) = p { Some(i) } else { None })
            .collect();
        if members.iter().any(|&i| reference.names(self.symbols[i].ident.1)) {
            return Vec::new();
        }
        members
    }

    /// Align a symbol and the rest of its group with the same rigid motion as the project tool.
    fn align_symbol(
        &mut self,
        reference: DimRef,
        target: Guid,
        item: usize,
        placement: &bimcraft_core::align::Placement,
    ) -> Result<(), String> {
        let members = self.align_members(reference, target);
        if members.is_empty() {
            return Err(t("Pick a second line.").to_string());
        }
        let (f, values) = (self.family()?, self.values());
        let item = f.symbol_array_motion(target, item, &values)?;
        let map = |q| bimcraft_core::array::turned(placement.point(item.map(q)), item.about, -item.turn) - item.by;
        let measured = f.dimensions.iter().any(|d| d.refs.iter().any(|r| members.iter().any(|&i| r.names(self.symbols[i].ident.1))));
        let before = measured.then(|| self.symbols.clone());
        for i in members {
            if placement.angle.abs() < 1e-9 {
                shift_symbol(&mut self.symbols[i], None, map(P2(0.0, 0.0)));
            } else if let Some(y) = f.symbols.get(i) {
                let turned = bimcraft_core::family::groups::transformed(y, &map, placement.angle, 1.0, &values);
                self.symbols[i] = super::SymbolText::of(&turned);
            }
        }
        if let Some(before) = before
            && let Err(e) = self.family().and_then(|f| f.check(&|_| true))
        {
            self.symbols = before;
            return Err(tf("Align can't put it there: {}", &[&e]));
        }
        Ok(())
    }

    /// The symbol under `q`, and the grip of it when the pointer is on one: what a click selects and a drag takes.
    /// A text is picked by what its lettering takes (`render::annotation_label_corners`), in its text type as `m`, the view's
    /// model, finds it.
    fn symbol_at(&self, m: &bimcraft_core::model::Model, q: P2, reach: f64) -> Option<(usize, Option<SymbolNode>)> {
        // The selected text's box grips first: a corner or a side resizes it.
        if let Some((i, grips)) = self.selected_box_grips(m)
            && let Some(k) = grips.iter().position(|p| p.dist(q) <= reach)
        {
            return Some((i, Some(SymbolNode::Box(k))));
        }
        let f = self.shown_family().ok()?;
        // The grip of a selected revision table's height, before the rule it stands on.
        if let Some(i) = self.selected_symbol()
            && self.table_grip(i).is_some_and(|(p, _)| p.dist(q) <= reach)
        {
            return Some((i, Some(SymbolNode::Height)));
        }
        let values = self.values();
        let marks = bimcraft_core::family::annotation::marks_indexed(&f, &values).unwrap_or_default();
        for (i, mark) in marks {
            if let PaperMark::Line { pts, .. } = &mark {
                // A grip first, so an end can be moved without moving the whole symbol.
                if let Some(arc) = self.symbols.get(i).filter(|y| y.part == super::Part::Arc) {
                    if let Some(node) = arc_grips(arc).and_then(|g| g.iter().position(|p| p.dist(q) <= reach)) {
                        return Some((i, Some(SymbolNode::ArcGrip(node))));
                    }
                } else if let Some(grips) = self.curve_grips(i, &values) {
                    if let Some(node) = grips.iter().position(|p| p.dist(q) <= reach) {
                        return Some((i, Some(SymbolNode::Curve(node))));
                    }
                } else if let Some(node) = pts.iter().position(|p| p.dist(q) <= reach) {
                    return Some((i, Some(SymbolNode::Line(node))));
                }
            }
            if symbol_covers(m, &f, &mark, q, reach) {
                return Some((i, None));
            }
        }
        None
    }

    /// The plan's next tool takes its clicks: any other drawing, dimension or Modify tool lets go.
    fn begin_plan_tool(&mut self) {
        self.views.corner = None;
        self.views.symbol = None;
        self.views.drawing = None;
        self.views.dimensioning = None;
        self.views.aligning = None;
        self.views.witnessing = None;
        self.views.modify = None;
        self.views.measuring = None;
        self.views.cutting = None;
        self.views.painting = None;
        self.views.picking = None;
        self.views.pivoting = None;
        self.views.pasting = None;
    }

    /// Trim/Extend to Corner (TR) in the plan, on the symbols' lines: any other tool put down.
    pub(crate) fn corner_start(&mut self) {
        self.begin_plan_tool();
        self.views.corner = Some(None);
    }

    pub(crate) fn start_symbol_draw(&mut self, kind: SymbolKind) {
        self.begin_plan_tool();
        self.views.symbol = Some(SymbolDraw::new(kind));
    }

    fn drag_symbol(&mut self, i: usize, node: Option<SymbolNode>, d: P2) {
        if let (Some(SymbolNode::Curve(k)), Some((_, _, to))) = (node, self.views.symbol_drag) {
            return self.drag_curve(i, k, to);
        }
        if node == Some(SymbolNode::Height) {
            return self.drag_table(i, d);
        }
        let Some(y) = self.symbols.get_mut(i) else { return };
        shift_symbol(y, node, d);
    }

    /// A symbol over the picture: selected, its grips drawn.
    fn paint_symbol(&self, m: &bimcraft_core::model::Model, painter: &egui::Painter, view: View, pane: Rect, mark: &PaperMark) {
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            pane.min + vec2(x, y)
        };
        let grip = |p: P2| {
            painter.circle_filled(screen(p), 4.0, PICKED);
            painter.circle_stroke(screen(p), 4.0, Stroke::new(1.0, Color32::WHITE));
        };
        let selected = self.selected_symbol().and_then(|i| self.symbols.get(i));
        if let Some((p, _)) = self.selected_symbol().and_then(|i| self.table_grip(i)) {
            grip(p);
        }
        // The selection's own highlight is `select_box`'s, for every element; here are the grips a drag takes.
        match mark {
            PaperMark::Line { pts, .. } => match selected.map(|y| y.part) {
                // A line's every point is a grip; an arc's start, middle and end are.
                Some(super::Part::Arc) => {
                    if let Some(grips) = selected.and_then(arc_grips) {
                        grips.into_iter().for_each(grip);
                    }
                }
                Some(super::Part::Line) => pts.iter().copied().for_each(grip),
                Some(super::Part::Curve) => {
                    self.selected_symbol().and_then(|i| self.curve_grips(i, &self.values())).into_iter().flatten().for_each(grip);
                }
                _ => {}
            },
            // A region has no grips: Edit Boundary sketches it again, as a drafting filled region's.
            PaperMark::Fill { .. } => {}
            PaperMark::Label { .. } => {
                // Its box, dashed, and the grips that resize it.
                let Some(i) = self.selected_symbol() else { return };
                if let Some(c) = self.text_box_of(m, i) {
                    let ring: Vec<egui::Pos2> = [c[0], c[1], c[2], c[3], c[0]].into_iter().map(screen).collect();
                    painter.extend(egui::Shape::dashed_line(&ring, Stroke::new(1.0, PICKED), 5.0, 3.0));
                }
                if let Some((_, grips)) = self.selected_box_grips(m) {
                    grips.into_iter().for_each(grip);
                }
            }
            PaperMark::Dot { .. } => {}
        }
    }

    /// A label at `at`, in the text type new texts take, Edit Label open on it to pick what it shows.
    fn place_label(&mut self, at: P2) {
        use super::Part;
        let mut t = super::SymbolText::blank(Part::Text);
        t.centre = [format!("{}", at.0), format!("{}", at.1)];
        t.radius = "2.5".into();
        t.value.clear();
        self.symbols.push(t);
        let i = self.symbols.len() - 1;
        self.in_current_text_type(i);
        // What it shows is picked in Edit Label, as Revit's Label tool asks; Cancel takes it away.
        self.open_edit_label(i, true);
    }

    /// Plain text at `at`, selected: its Properties say what it reads.
    fn place_text(&mut self, at: P2) {
        use super::Part;
        let mut t = super::SymbolText::blank(Part::Text);
        t.centre = [format!("{}", at.0), format!("{}", at.1)];
        t.radius = "2.5".into();
        t.value = "Text".into();
        self.symbols.push(t);
        let i = self.symbols.len() - 1;
        self.in_current_text_type(i);
        self.select_symbol(i);
        // In one of the family's text types it is written where it stands, as a note is; else it says Text, which Properties
        // changes.
        if self.writable(i) {
            if let Some(y) = self.symbols.get_mut(i) {
                y.value.clear();
            }
            self.start_writing(i, true);
        }
    }

    /// A filled dot at `at`, 1 mm across in the family's units, selected; its Properties change the radius.
    fn place_dot(&mut self, at: P2) {
        use super::Part;
        let mut t = super::SymbolText::blank(Part::Dot);
        t.centre = [format!("{}", at.0), format!("{}", at.1)];
        t.radius = "1".into();
        self.symbols.push(t);
        let i = self.symbols.len() - 1;
        self.select_symbol(i);
    }

    /// The flip arrow for `way` at `at`, selected. The family has arrows from here on, whatever it said before.
    pub(crate) fn place_flip(&mut self, way: FlipWay, at: P2) {
        use super::Part;
        if self.flip_arrow(way).is_some() {
            return;
        }
        // A door's or a window's family with none turns both ways, and goes by its arrows from its first: the other way's comes
        // with it where it usually is, to keep, move or delete, so none is lost unsaid.
        if !self.has_flip_arrows() && self.category.hosted() && self.options.flip_arrows {
            let other = if way == FlipWay::Hand { FlipWay::Facing } else { FlipWay::Hand };
            let door = self.category == bimcraft_core::family::Category::Door;
            let origin = self.family().map_or([0.0; 3], |f| f.origin());
            let flip = Some(FlipArrow::usual(other, door, origin));
            self.symbols.push(super::SymbolText::of(&Symbol { flip, ..Default::default() }));
        }
        let mut t = super::SymbolText::blank(Part::Flip(way));
        t.centre = [format!("{}", at.0), format!("{}", at.1)];
        self.symbols.push(t);
        self.options.flip_arrows = true;
        self.select_symbol(self.symbols.len() - 1);
    }

    /// Draw an inactive view as a picture. Its rendering cache and fit belong to this tile, and
    /// no input handler or view selection is called. The active view keeps its own cached frame.
    pub(crate) fn tile_view_2d(&mut self, ui: &Ui, base: &Model, which: Which, pane: Rect, thin: bool, freeze: bool) {
        let size = [pane.width().clamp(64.0, 2400.0) as u32, pane.height().clamp(64.0, 1600.0) as u32];
        let mut tile = self.views.tiles_2d.remove(&which).unwrap_or_default();
        std::mem::swap(&mut self.views.cache, &mut tile.cache);
        if !(freeze && self.views.cache.is_some()) {
            self.refresh_view(ui.ctx(), base, which, size, Some(self.document.revision));
        }
        let painter = ui.painter_at(pane);
        painter.rect_filled(pane, 0.0, crate::canvas::color(bimcraft_core::render::PAPER));
        if let Some(c) = self.views.cache.as_ref().filter(|c| c.which == which) {
            c.paint(&painter, pane, thin);
        }
        std::mem::swap(&mut self.views.cache, &mut tile.cache);
        self.views.tiles_2d.insert(which, tile);
    }

    /// The plan or elevation shown, filling `pane`: its picture, what is selected over it, the work plane tinted while Show is
    /// on, the plane being drawn; and the clicks and drags in it.
    pub(crate) fn view_2d(
        &mut self,
        ui: &mut Ui,
        base: &Model,
        which: Which,
        pane: Rect,
        thin: bool,
        accepts_input: bool,
    ) -> Option<String> {
        let size = [pane.width().clamp(64.0, 2400.0) as u32, pane.height().clamp(64.0, 1600.0) as u32];
        // A handle's drag begun in another view, or in this one before something else was shown, is given up.
        let pass = ui.ctx().cumulative_pass_nr();
        let stale = |w: Which, seen: u64| w != which || seen + 1 < pass;
        if self.views.edge_drag.as_ref().is_some_and(|d| d.which.is_none_or(|w| stale(w, d.seen)))
            || self.views.drag3d.is_some()
            || self.views.end_drag.as_ref().is_some_and(|d| stale(d.which, d.seen))
            || self.views.moving.as_ref().is_some_and(|d| stale(d.which, d.seen))
        {
            self.cancel_drags();
        }
        if let Some(d) = self.views.edge_drag.as_mut() {
            d.seen = pass;
        }
        if let Some(d) = self.views.end_drag.as_mut() {
            d.seen = pass;
        }
        if let Some(d) = self.views.moving.as_mut() {
            d.seen = pass;
        }
        // A Modify tool's points are the view's they were clicked in: in another, it starts again.
        self.views.modify_options.units = base.units;
        if let Some(m) = self.views.modify.as_mut()
            && m.which != Some(which)
        {
            (m.which, m.tool) = (Some(which), m.tool.fresh());
        }
        // Nor do they hold once the selection changed otherwise (a click, Delete): the tool starts again on what is selected.
        if let Some(m) = self.views.modify.as_mut()
            && m.selection.as_slice() != self.selection.items()
        {
            (m.selection, m.tool) = (self.selection.items().to_vec(), m.tool.fresh());
        }
        self.refresh_view(ui.ctx(), base, which, size, None);
        let response = super::document::canvas_response(ui, pane, UiId::unique("family-view-2d"), accepts_input);
        self.views.pane = Some(pane);
        #[cfg(test)]
        {
            self.views.drawn = Some(pane);
        }
        // Another tool than Text finishes a text being written.
        if self.views.symbol.as_ref().is_some_and(|d| d.kind != SymbolKind::Text)
            || self.views.drawing.is_some()
            || self.views.dimensioning.is_some()
        {
            self.finish_writing();
        }
        // A text being written takes the plan's clicks until it is finished (`writing.rs`): the family drawn under it, the
        // text lettered as it is typed.
        if self.writing.is_some() {
            let cache = self.views.cache.take().filter(|c| c.which == which)?;
            let view = cache.view;
            let painter = ui.painter_at(pane);
            cache.paint(&painter, pane, thin);
            self.views.clear_stack();
            self.paint_paper(&painter, view, pane);
            self.paint_dimensions_under_a_tool(&painter, view, pane, which, &cache.staged, base.units);
            self.write_on_canvas(ui, &response, &painter, view, pane, &cache.staged.model);
            self.views.cache = Some(cache);
            self.zoom_and_pan(ui, &response, which, view);
            return None;
        }
        // A symbolic line, a fill or a label takes the plan's clicks until it is done; the family is drawn under it.
        if self.views.symbol.is_some() {
            let cache = self.views.cache.take().filter(|c| c.which == which)?;
            let view = cache.view;
            let painter = ui.painter_at(pane);
            cache.paint(&painter, pane, thin);
            self.views.clear_stack();
            self.paint_paper(&painter, view, pane);
            self.paint_dimensions_under_a_tool(&painter, view, pane, which, &cache.staged, base.units);
            let problem = self.symbol_in_view(ui, &response, &painter, view, pane, which, &cache.staged);
            self.views.cache = Some(cache);
            self.zoom_and_pan(ui, &response, which, view);
            return problem;
        }
        let free_selection = accepts_input && self.free_selection();
        let primary_down = ui.input(|i| i.pointer.primary_down());
        if !free_selection || (!primary_down && response.hover_pos().is_none()) {
            self.views.clear_stack();
        }
        let Some(c) = self.views.cache.as_ref().filter(|c| c.which == which).cloned() else {
            self.views.clear_stack();
            return None;
        };
        let view = c.view;
        let painter = ui.painter_at(pane);
        c.paint(&painter, pane, thin);
        let screen = |q: P2| {
            let (x, y) = view.px(q);
            pane.min + vec2(x, y)
        };
        let at_view = |p: egui::Pos2| view.mm((p.x - pane.min.x, p.y - pane.min.y));
        let editable = self.adaptive.is_none();
        self.paint_paper(&painter, view, pane);
        // Annotation symbols have paper marks and their own grips; a component family keeps the selection #598 gives it.
        // A truss family's webs are dragged by their ends as an annotation's lines are.
        let annotation = self.category.is_paper() || self.is_truss();
        // A filled region's boundary is invisible in the project; here a dashed hint shows where its contour is. It is the
        // editor's alone, not a symbol line: it never reaches the family's drawing or a sheet.
        if editable {
            for (_, mark) in self.symbol_marks() {
                if let PaperMark::Fill { shape, .. } = mark {
                    for l in &shape.lines {
                        let pts: Vec<egui::Pos2> = l.points().iter().map(|p| screen(*p)).collect();
                        painter.add(egui::Shape::dashed_line(&pts, Stroke::new(1.0, pal().muted), 5.0, 3.0));
                    }
                }
            }
        }
        // Its flip arrows as a project shows them, over the picture, which leaves them out where the plan's cut passes over or
        // under the family; each by its disc, which a click selects and a drag moves, over the plane it stands on.
        let mut arrows: Vec<(usize, egui::Pos2)> = Vec::new();
        if editable
            && which == Which::Plan
            && self.symbols.iter().any(|y| matches!(y.part, super::Part::Flip(_)))
            && let Ok(f) = self.shown_family()
        {
            let values = self.values();
            for arrow in f.placed_arrows(&values) {
                let Some(i) = self.flip_arrow(arrow.way) else { continue };
                let (at, along) = (screen(arrow.at), vec2(arrow.along.0 as f32, -arrow.along.1 as f32));
                let picked = self.selection.contains(Picked::Symbol(i));
                crate::flips::arrow_disc(&painter, at, along, if picked { PICKED } else { pal().border }, pal().accent);
                arrows.push((i, at));
            }
        }
        // The last drawn is on top.
        let arrow_on = |p: egui::Pos2| arrows.iter().rev().find(|(_, at)| at.distance(p) <= crate::flips::DISC).map(|(i, _)| *i);
        // The planes under the pointer, and Tab stepping through them where several lie on one another (F10c); the
        // reference lines there first, their tangent chain lighting all of it, then the planes' traces.
        let under =
            response.hover_pos().map(|p| planes_under(&c.drawing, &c.staged, (p.x - pane.min.x, p.y - pane.min.y))).unwrap_or_default();
        if under != self.views.under {
            (self.views.under, self.views.cycle) = (under.clone(), 0);
        }
        let reach = 6.0 / view.scale.max(1e-9);
        let here = response.hover_pos().map(at_view);
        let line_under: Vec<Picked> = here
            .map(|q| c.staged.lines_at(which, q, reach))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| self.lines.get(i).map(|l| Picked::Line(l.guid)))
            .collect();
        let plane_under: Vec<Picked> = under.iter().map(|g| Picked::Plane(*g)).collect();
        let under_all: Vec<Picked> = line_under.iter().chain(&plane_under).copied().collect();
        // A chain stays while the pointer moves along it, and goes when it leaves, another view shows or a tool takes over.
        let chain_ok = free_selection
            && editable
            && self.views.modify.is_none()
            && self.views.drawing.is_none()
            && self.views.picking.is_none()
            && self.views.dimensioning.is_none()
            && self.views.measuring.is_none()
            && self.views.aligning.is_none()
            && self.views.pivoting.is_none()
            && self.sketch.is_none();
        if self.views.chain_active {
            let members: Vec<Picked> = self.views.chain_candidates.get(self.views.chain_index).map(|c| c.members()).unwrap_or_default();
            if !chain_ok || self.views.chain_view != Some(which) || !under_all.iter().any(|p| members.contains(p)) {
                self.views.chain_candidates.clear();
                self.views.chain_index = 0;
                self.views.chain_active = false;
                self.views.chain_view = None;
            }
        }
        // Tab can give a text field focus in this pass while the pointer is over the drawing.
        let editing_text = ui.ctx().text_edit_focused() && ui.ctx().memory(|m| m.focused().is_some_and(|id| m.had_focus_last_frame(id)));
        let tab = if accepts_input && response.hovered() && !editing_text {
            ui.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } => Some(modifiers.shift),
                    _ => None,
                })
            })
        } else {
            None
        };
        if let Some(shift) = tab {
            ui.ctx().memory_mut(|m| {
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
            if !chain_ok {
                // A tool in hand keeps Tab; only planes on one another still step under it, as they always have.
                if self.views.under.len() > 1 {
                    self.views.cycle = (self.views.cycle + 1) % self.views.under.len();
                }
            } else if self.views.chain_active {
                let n = self.views.chain_candidates.len();
                if n == 0 {
                    self.views.chain_active = false;
                } else {
                    self.views.chain_index = if shift { (self.views.chain_index + n - 1) % n } else { (self.views.chain_index + 1) % n };
                }
            } else if !line_under.is_empty() {
                let line_lines = ref_line_chains(&self.lines);
                let mut list = crate::chain::candidates3d(&line_under, 64, |_| line_lines.clone());
                // Planes under the same pointer come after the lines: their chains and their singles.
                let plane_lines = ref_plane_chains(&self.planes, &c.staged, which);
                list.extend(crate::chain::candidates(&plane_under, 64, |_| plane_lines.clone()));
                list.truncate(64);
                if list.iter().any(|candidate| candidate.is_chain()) {
                    self.views.chain_index = if shift { list.len().saturating_sub(1) } else { 0 };
                    self.views.chain_candidates = list;
                    self.views.chain_active = true;
                    self.views.chain_view = Some(which);
                }
            }
            if let Some(candidate) = self.views.chain_candidates.get(self.views.chain_index)
                && candidate.is_chain()
            {
                let n = candidate.members().len();
                self.views.said = Some(crate::chain::status(n, candidate.truncated()));
            }
        }
        let (under, cycle) = (self.views.under.clone(), self.views.cycle);
        // The plane a click at `p` takes: the one Tab has come to, where the pointer is over several; else the nearest.
        let plane_at = |drawing: &Drawing, staged: &Staged, p: egui::Pos2| -> Option<Guid> {
            let here = planes_under(drawing, staged, (p.x - pane.min.x, p.y - pane.min.y));
            if here.len() > 1 && here == under { here.get(cycle % here.len()).copied() } else { here.first().copied() }
        };
        // What Tab lit: every line of the chain, or (when nothing does) the plane under several others.
        if editable && self.views.chain_active {
            let members: Vec<Picked> = self.views.chain_candidates.get(self.views.chain_index).map(|c| c.members()).unwrap_or_default();
            for p in members {
                match p {
                    Picked::Plane(g) => {
                        for s in plane_strokes(&c.drawing, &c.staged, g, pane.min) {
                            painter.line_segment(s, Stroke::new(2.0, PRESELECT));
                        }
                    }
                    Picked::Line(g) => {
                        if let Some(l) = self.lines.iter().find(|l| l.guid == g) {
                            painter.line_segment(
                                [screen(c.staged.to_view(which, l.start)), screen(c.staged.to_view(which, l.end))],
                                Stroke::new(2.0, PRESELECT),
                            );
                        }
                    }
                    _ => {}
                }
            }
        } else if editable && !free_selection && under.len() > 1 {
            for s in plane_strokes(&c.drawing, &c.staged, under[cycle % under.len()], pane.min) {
                painter.line_segment(s, Stroke::new(2.0, PRESELECT));
            }
        }
        // A form being sketched (F5): the view draws and picks for the sketch alone.
        if editable && self.sketch.is_some() {
            let cache = self.views.cache.take()?;
            let family = self.family().ok();
            let values = self.values();
            let editing = self.sketch.as_ref().and_then(|s| s.index);
            let planes = self.planes.clone();
            let reach = 6.0 / view.scale.max(1e-9);
            // The Work Plane dialog's Pick a plane or Pick a line, from sketch mode's Set (T12): the click is its.
            if self.views.picking.is_some() {
                let mut problem = None;
                if response.clicked()
                    && let Some(p) = response.interact_pointer_pos()
                {
                    let plane = plane_at(&cache.drawing, &cache.staged, p);
                    let line = cache.staged.line_at(which, at_view(p), reach);
                    problem = self.picked(&Arc::new(base.clone()), plane, line);
                }
                self.views.cache = Some(cache);
                self.zoom_and_pan(ui, &response, which, view);
                return problem;
            }
            // Pick Lines: a reference plane's or a reference line's trace, else the nearest edge of another form's outline. With
            // Lock on (F10a), what Align would take there (a plane, a reference line, another form's line), as its lock waits.
            let locking = self.sketch.as_ref().is_some_and(|s| s.lock && s.options().offset == 0.0);
            let own = self.sketch.as_ref().map(|s| s.guid).unwrap_or_default();
            let gone = self.forms_out_of_view();
            let pick = |p: egui::Pos2| -> Option<super::sketch::PickedInView> {
                let picked = plane_at(&cache.drawing, &cache.staged, p);
                let lock = |r: DimRef| FamilyDimension {
                    id: 0,
                    guid: Guid::new(),
                    pinned: false,
                    view: bimcraft_core::family::DimView::of(which),
                    refs: vec![r],
                    at: cache.staged.from_view(which, at_view(p)),
                    label: None,
                    locked: vec![bimcraft_core::model::Lock { segment: 0, length: 0.0 }],
                    equal: false,
                    alignment: true,
                    kind: Default::default(),
                };
                // The planes as the type previewed puts them, as the view draws them.
                let flexed = family.as_ref().map(|f| f.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| f.clone()));
                let trace = |g: Guid| {
                    let plane = flexed
                        .as_ref()
                        .and_then(|f| f.planes.iter().find(|q| q.guid == g))
                        .or_else(|| planes.iter().find(|q| q.guid == g))?;
                    plane_trace(&cache.staged, which, &plane.frame())
                };
                if locking && let Some(flexed) = flexed.as_ref() {
                    let screen_of = dims::screen_of(view, pane.min);
                    if let Some(r) = dims::reference_at(flexed, &values, &cache.staged, which, picked, p, &screen_of)
                        .filter(|r| !r.names(own) && !gone.iter().any(|g| r.names(*g)))
                        && let Some((a, b)) = dims::drawn_as(flexed, &values, &cache.staged, which, &r).filter(|(a, b)| a != b)
                    {
                        // A plane's whole trace, as Pick Lines takes it unlocked; else the line the reference is drawn as.
                        let line = match r {
                            DimRef::Plane(g) => trace(g),
                            _ => None,
                        };
                        return Some((line.unwrap_or((a, b)), Some(lock(r))));
                    }
                }
                if let Some(t) = picked.and_then(trace) {
                    return Some((t, None));
                }
                let q = at_view(p);
                let f = family.as_ref()?;
                let mut best: Option<(f64, (P2, P2))> = None;
                // An edge the view draws the form with: an L's inner edges, never its hull's chord across the corner.
                for i in (0..f.forms.len()).filter(|i| Some(*i) != editing) {
                    for (a, b) in fv::outline_edges(f, &values, &cache.staged, which, i) {
                        let d = bimcraft_core::geom::dist_to_segment(q, a, b);
                        if d <= reach && a.dist(b) > 1e-6 && best.is_none_or(|(e, _)| d < e) {
                            best = Some((d, (a, b)));
                        }
                    }
                }
                best.map(|(_, s)| (s, None))
            };
            // Align on the sketch's lines (F7b), and the padlocks of its locks: clicked before the sketch takes the click.
            let frame = self.sketch_frame();
            let on_screen = |q: P2| -> Option<egui::Pos2> {
                let f = frame.as_ref()?;
                let (x, y) = view.px(super::sketch::in_view(&cache.staged, which, f, q));
                Some(pane.min + vec2(x, y))
            };
            let mut lines = drawn_lines(&cache.drawing, pane.min);
            // The sketch's dimensions: those made while sketching and the draft's that measure the form, and the one
            // being placed. Align's padlocks keep off them too.
            self.prune_selected_dim();
            let mm_screen = dims::screen_of(view, pane.min);
            let plane_here = |p: egui::Pos2| plane_at(&cache.drawing, &cache.staged, p);
            let sketch_dims = self.sketch_dims(&cache.staged, which, &mm_screen, response.hover_pos(), &at_view, &plane_here);
            if let Some(sd) = sketch_dims.as_ref() {
                lines.extend(sd.lines(&mm_screen));
            }
            let locks = self.sketch_padlocks(&on_screen, &lines);
            let free = self.sketch.as_ref().is_some_and(|s| s.tool.is_none());
            // A shape of the Draw panel picked puts Align and the dimension tools down, and lets a dimension go.
            if !free {
                self.views.aligning = None;
                self.views.dimensioning = None;
                self.views.witnessing = None;
                if let Some(s) = self.sketch.as_mut() {
                    s.selected_dim = None;
                }
            }
            let aligning = self.views.aligning.is_some();
            let mut aligned = None;
            let mut dims_took = false;
            if response.clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                let near = locks.iter().find(|(at, _)| dims::lock_rect(*at).contains(p)).map(|(_, w)| *w);
                match near {
                    Some(what) if (aligning || free) && self.views.dimensioning.is_none() => self.sketch_padlock(what),
                    _ if !aligning && let Some(sd) = sketch_dims.as_ref() => {
                        let (took, e) = self.sketch_dims_click(sd, &cache.staged, which, p, at_view(p), &mm_screen, &plane_here);
                        dims_took = took;
                        if e.is_some() {
                            aligned = Some(e);
                        }
                    }
                    _ if aligning => {
                        // What the view shows there besides the sketch: a plane, a reference line, another form's line.
                        let own = self.sketch.as_ref().map(|s| s.guid).unwrap_or_default();
                        let flexed =
                            family.as_ref().map(|f| f.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| f.clone()));
                        let screen_of = dims::screen_of(view, pane.min);
                        let plane = plane_at(&cache.drawing, &cache.staged, p);
                        let outside = flexed.as_ref().and_then(|f| {
                            let r = dims::reference_at(f, &values, &cache.staged, which, plane, p, &screen_of)
                                .filter(|r| !r.names(own) && !gone.iter().any(|g| r.names(*g)))?;
                            let (a, b) = dims::drawn_as(f, &values, &cache.staged, which, &r)?;
                            (a != b).then_some((r, (a, b)))
                        });
                        aligned = Some(self.sketch_align(&cache.staged, which, at_view(p), reach, outside));
                    }
                    _ => {}
                }
            }
            let problem = self.sketch_in_view(ui, &response, &painter, &cache.staged, which, &view, pane, &pick);
            // A click the dimensions took picks no line of the sketch.
            if (dims_took || self.views.dimensioning.is_some())
                && let Some(s) = self.sketch.as_mut()
            {
                s.sketch.picked.clear();
            }
            if let Some(sd) = sketch_dims.as_ref() {
                self.paint_sketch_dims(&painter, sd, &cache.staged, which, &mm_screen, base.units);
            }
            if aligning && let Some(h) = response.hover_pos() {
                self.sketch_align_preview(&cache.staged, which, at_view(h), reach, &on_screen, &painter);
            }
            // The reference Align picked, and the padlocks, over the lines.
            if let Some((_, (a, b), _)) = self.sketch.as_ref().and_then(|s| s.align_from.as_ref())
                && let (Some(a), Some(b)) = (on_screen(*a), on_screen(*b))
            {
                painter.line_segment([a, b], Stroke::new(2.5, PICKED));
            }
            for (at, what) in self.sketch_padlocks(&on_screen, &lines) {
                let open = what == super::sketch::Padlock::Offer;
                dims::padlock(&painter, at, !open, pal().accent);
            }
            self.views.cache = Some(cache);
            if let Some(Some(e)) = aligned {
                return Some(e);
            }
            self.zoom_and_pan(ui, &response, which, view);
            return problem;
        }
        let values = self.values();
        let drawn = self.shown_family().ok();
        // The family as the type previewed flexes it: where its dimensions put its planes and what is drawn on them.
        let family: Option<Family> =
            drawn.as_ref().map(|f| f.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| f.clone()));
        let pins = self.selecting.pins;
        let is_pinned = |p: Picked| family.as_ref().is_some_and(|f| bimcraft_core::family::select::pinned(f, p));
        let pickable = |p| pins || !is_pinned(p);
        let on_screen = dims::screen_of(view, pane.min);
        let pick_plane = |p: egui::Pos2| -> Option<Guid> { plane_at(&c.drawing, &c.staged, p) };
        let kind = self.views.dim_kind;
        let radial = kind.is_round();
        let angular = kind == bimcraft_core::family::DimKind::Angular;
        let circles = radial && self.views.dimensioning.is_some();
        let crossing = angular && self.views.dimensioning.is_some();
        // Radial and Diameter Dimension pick a circle or an arc by its edge, Angular Dimension lines, the others references.
        let tool_kind = if circles || crossing { kind } else { bimcraft_core::family::DimKind::Aligned };
        let gone = self.forms_out_of_view();
        let reference_at = |p: egui::Pos2| -> Option<DimRef> {
            let f = family.as_ref()?;
            // What the view leaves out is picked by no tool.
            dims::pick_reference(f, &values, &c.staged, which, tool_kind, pick_plane(p), p, &on_screen)
                .filter(|r| !gone.iter().any(|g| r.names(*g)))
        };
        // Its dimensions, the one being placed with them, over the picture: the selected one, and those that can't hold, picked.
        let align_placement = |a: DimRef, b: DimRef| {
            let f = family.as_ref()?;
            let drawn = |r| dims::drawn_as(f, &values, &c.staged, which, &r);
            let (fixed, target) = (drawn(a)?, drawn(b)?);
            bimcraft_core::align::Placement::new(fixed, target).ok().map(|motion| (target, motion))
        };
        if let (Some(first), Some(h)) = (self.views.aligning, response.hover_pos())
            && let Some(r) = reference_at(h).filter(|r| Some(*r) != first)
            && let Some(f) = family.as_ref()
        {
            if let Some((a, motion)) = first.and_then(|fixed| align_placement(fixed, r)) {
                let stroke = Stroke::new(1.5, PICKED);
                match (first, r) {
                    (Some(fixed), DimRef::Symbol(g, ..)) if f.group_of(g).is_none_or(|group| self.array_of(group.guid).is_none()) => {
                        let members = self.align_members(fixed, g);
                        let scene = self.symbol_marks();
                        for (_, mark) in scene.into_iter().filter(|(i, _)| members.contains(i)) {
                            let paint = |pts: &[P2], closed| {
                                let mut pts: Vec<_> = pts.iter().map(|&p| screen(motion.point(p))).collect();
                                if closed && let Some(p) = pts.first().copied() {
                                    pts.push(p);
                                }
                                painter.add(egui::Shape::line(pts, stroke));
                            };
                            match mark {
                                PaperMark::Line { pts, .. } => {
                                    paint(&pts, false);
                                }
                                PaperMark::Fill { shape, .. } => {
                                    for l in &shape.lines {
                                        paint(&l.points(), false);
                                    }
                                }
                                PaperMark::Dot { centre, radius } => {
                                    painter.circle_stroke(screen(motion.point(centre)), (radius * view.scale) as f32, stroke);
                                }
                                PaperMark::Label { .. } => {
                                    if let Some(pts) = bimcraft_core::render::annotation_label_corners(base, f, &mark) {
                                        paint(&pts, true);
                                    }
                                }
                            }
                        }
                    }
                    _ => {
                        painter.line_segment([screen(motion.point(a.0)), screen(motion.point(a.1))], stroke);
                    }
                }
            }
            dims::paint_picked(&painter, f, &values, &c.staged, which, &r, &on_screen);
        }
        let placing = match (&self.views.dimensioning, response.hover_pos(), family.as_ref()) {
            (Some(refs), Some(h), Some(f)) => dims::placing(f, &values, &c.staged, which, kind, refs, reference_at(h), at_view(h)),
            _ => None,
        };
        let marks = match (drawn.as_ref(), family.as_ref()) {
            (Some(d), Some(f)) if editable => dims::marks_of(d, f, &values, &c.staged, which, placing),
            _ => Vec::new(),
        };
        // Pivots (F7d): their marks, and the selected element's grips.
        let pivots = match family.as_ref() {
            Some(f) if editable => bimcraft_core::family::constraints::pivot_marks(f, &values, &c.staged, which),
            _ => Vec::new(),
        };
        let grips = match family.as_ref() {
            Some(f) if editable && self.only_selected().is_none_or(pickable) => self.grips(&pivots, f, &c.staged, which, &on_screen),
            _ => Vec::new(),
        };
        let selected_dim = self.selected_dimension();
        let unsatisfied: Vec<Guid> = self.views.unsatisfied.as_ref().map(|u| u.dims.clone()).unwrap_or_default();
        // Where Align's padlocks go: beside their lines, clear of every line drawn and of each other (`padlock_spot`), the
        // one Align offers too (the last).
        let mut lines = drawn_lines(&c.drawing, pane.min);
        for m in marks.iter().filter(|m| !m.alignment) {
            if m.kind == bimcraft_core::family::DimKind::Angular {
                // Where its lines cross out to its arc, along each.
                if let Some(v) = m.points.first() {
                    lines.extend(m.points.iter().skip(1).map(|p| [on_screen(*v), on_screen(*p)]));
                }
            } else if let (Some(a), Some(b)) = (m.points.first(), m.points.last()) {
                lines.push([on_screen(*a), on_screen(*b)]);
                // Its ticks: a small cross at each point, so a padlock keeps off them too.
                for p in &m.points {
                    let c = on_screen(*p);
                    lines.push([c - egui::vec2(TICK, 0.0), c + egui::vec2(TICK, 0.0)]);
                    lines.push([c - egui::vec2(0.0, TICK), c + egui::vec2(0.0, TICK)]);
                }
            }
        }
        let offer = self.views.align_lock.filter(|(.., w)| *w == which).and_then(|(reference, target, at, _)| {
            let (d, f) = (drawn.as_ref()?, family.as_ref()?);
            let lock = FamilyDimension {
                refs: vec![reference, target],
                alignment: true,
                ..dims::new_dimension(f, &values, &c.staged, which, &[], at, Default::default())
            };
            dims::marks_of(d, f, &values, &c.staged, which, Some(lock)).pop()
        });
        let mut pending: Vec<(&dims::DimMark, Vec<DimRef>)> = marks
            .iter()
            .filter(|m| m.alignment)
            .map(|m| (m, self.dimensions.get(m.index).map(|d| d.refs.clone()).unwrap_or_default()))
            .collect();
        if let (Some(o), Some((a, b, ..))) = (offer.as_ref(), self.views.align_lock) {
            pending.push((o, vec![a, b]));
        }
        let mut locks: Vec<(usize, egui::Pos2)> = Vec::new();
        for (m, refs) in pending {
            let (Some(base), Some(f)) = (m.points.first(), family.as_ref()) else { continue };
            let base_at = on_screen(*base);
            let dir = on_screen(*base + m.across) - base_at;
            // A form one of its references belongs to: its outline is the inside the padlock keeps out of. Planes and lines
            // alone: every solid form's, so a plane's padlock isn't left inside a form it runs through.
            let ring = |i: usize| -> Vec<egui::Pos2> { fv::outline(f, &values, &c.staged, which, i).into_iter().map(&on_screen).collect() };
            let own = refs.iter().find_map(|r| match r {
                DimRef::Form(g, _) | DimRef::Sketch(g, _) | DimRef::Point(g, ..) => f.forms.iter().position(|x| x.guid == *g),
                _ => None,
            });
            let rings: Vec<Vec<egui::Pos2>> = match own {
                Some(i) => vec![ring(i)],
                None => (0..f.forms.len()).filter(|i| !f.forms[*i].void).map(ring).collect(),
            };
            let taken: Vec<egui::Pos2> = locks.iter().map(|(_, p)| *p).collect();
            let inside = |p: egui::Pos2| rings.iter().any(|r| r.len() > 2 && dims::within(r, p));
            let at = dims::padlock_spot(base_at, dir, &inside, &lines, &taken);
            locks.push((m.index, at));
        }
        let offered = offer.as_ref().and_then(|o| locks.iter().find(|(i, _)| *i == o.index).map(|(_, p)| *p));
        self.views.locks_shown = locks.clone();
        self.views.offer_shown = offered;
        for m in &marks {
            let g = self.dimensions.get(m.index).map(|d| d.guid);
            let picked = g.is_some_and(|g| self.selection.contains(Picked::Dimension(g)) || unsatisfied.contains(&g));
            let lock = locks.iter().find(|(i, _)| *i == m.index).map(|(_, p)| *p);
            dims::paint(&painter, m, &on_screen, picked, base.units, lock);
        }
        // The references Aligned Dimension and Align have picked.
        let picked_refs: Vec<DimRef> = match (&self.views.dimensioning, &self.views.aligning) {
            (Some(refs), _) => refs.clone(),
            (_, Some(Some(r))) => vec![*r],
            _ => Vec::new(),
        };
        if let Some(f) = family.as_ref() {
            for r in &picked_refs {
                // A plane by the strokes its trace is drawn with, short of its name.
                let strokes = match r {
                    DimRef::Plane(g) => plane_strokes(&c.drawing, &c.staged, *g, pane.min),
                    _ => Vec::new(),
                };
                if !strokes.is_empty() {
                    for s in strokes {
                        painter.line_segment(s, Stroke::new(2.5, PICKED));
                    }
                    continue;
                }
                match dims::drawn_as(f, &values, &c.staged, which, r) {
                    // A point (a circle's centre): a ring round it.
                    Some((a, b)) if a == b => {
                        painter.circle_stroke(screen(a), 5.0, Stroke::new(2.0, PICKED));
                    }
                    Some((a, b)) => {
                        painter.line_segment([screen(a), screen(b)], Stroke::new(2.5, PICKED));
                    }
                    None => {}
                }
                // A circle or an arc picked by Radial or Diameter Dimension: the circle or the arc itself.
                if radial
                    && let Some(round) =
                        bimcraft_core::family::constraints::sketch_circles(f, &values, &c.staged, which).into_iter().find(|x| x.r == *r)
                {
                    let (centre, radius) = (round.centre, round.radius);
                    match round.arc {
                        None => {
                            let rim = screen(P2(centre.0 + radius, centre.1));
                            painter.circle_stroke(screen(centre), (rim - screen(centre)).length(), Stroke::new(2.5, PICKED));
                        }
                        Some([a, m, b]) => {
                            let angle = |q: P2| (q.1 - centre.1).atan2(q.0 - centre.0);
                            let tau = std::f64::consts::TAU;
                            let (to_m, to_b) = ((angle(m) - angle(a)).rem_euclid(tau), (angle(b) - angle(a)).rem_euclid(tau));
                            let sweep = if to_m <= to_b { to_b } else { to_b - tau };
                            let pts: Vec<egui::Pos2> = (0..=48)
                                .map(|k| {
                                    let t = angle(a) + sweep * f64::from(k) / 48.0;
                                    screen(P2(centre.0 + radius * t.cos(), centre.1 + radius * t.sin()))
                                })
                                .collect();
                            painter.add(egui::Shape::line(pts, Stroke::new(2.5, PICKED)));
                        }
                    }
                }
            }
        }
        // Align's padlock, open, until the next click.
        let align_lock = offered;
        if let Some(at) = align_lock {
            dims::padlock(&painter, at, false, pal().accent);
        }
        // The connectors (#269), at their places in the family's axes as the view sees them; the one under the pointer lit, as a
        // click would pick it.
        let connector_marks = if editable { self.connector_marks() } else { Vec::new() };
        let project = |q: [f64; 3]| Some(screen(c.staged.to_view(which, q)));
        // The insertion point, where the planes that define the origin cross (O1).
        if let Some(at) = self.origin_mark().filter(|_| !self.is_truss()) {
            super::origin_mark::paint(&painter, &project, at);
        }
        // What is selected, over the picture: each of it as one selected alone is drawn (FE-1, `select_box.rs`); the
        // reference line selected, its pivots' marks and its grips (F7d).
        // The forms the view leaves out: Temporary Hide/Isolate's, and while Preview Visibility shows the family as placed,
        // those its Visibility Settings hide here (F8), which it otherwise draws halftone (`staged`).
        let by_view = match drawn.as_ref() {
            Some(f) if self.document.preview_visibility => fv::hidden_in(f, &values, Some(which), self.views.detail, c.staged.cut()),
            _ => Vec::new(),
        };
        let hidden: Vec<bool> = (0..self.forms.len())
            .map(|i| {
                self.temp_hidden_form(i)
                    || by_view.get(i).copied().unwrap_or(false)
                    || (self.document.preview_visibility
                        && family
                            .as_ref()
                            .and_then(|f| f.forms.get(i))
                            .and_then(|form| form.visible.as_ref())
                            .is_some_and(|visible| crate::adaptive_editor::worth(visible, &values) == Some(0.0)))
            })
            .collect();
        let outline_lines = self.picked_outline_lines();
        let scene = family.as_ref().map(|f| super::select_box::Scene {
            outline_lines: &outline_lines,
            family: f,
            values: &values,
            staged: &c.staged,
            drawing: &c.drawing,
            which,
            view,
            min: pane.min,
            dims: &marks,
            dimensions: &self.dimensions,
            connectors: &connector_marks,
            detail: self.views.detail,
            hidden: &hidden,
            cutting_pieces: &c.cutting_pieces,
            by_face: self.selecting.by_face,
            drag_faces: self.selecting.drag_faces,
        });
        let by_face = self.selecting.by_face;
        let key_at = |at| StackKey::Drawing { which, at, pane, scene_key: c.key, by_face, pins };
        let preview_visibility = self.document.preview_visibility;
        let geometry = || {
            c.pick_geometry.get_or_init(|| {
                let Some(f) = family.as_ref() else { return fv::PickGeometry::default() };
                let ghosted = (!preview_visibility).then(|| super::ghosted(f, &values, &by_view)).flatten();
                fv::PickGeometry::new(
                    ghosted.as_ref().unwrap_or(f),
                    &values,
                    &c.staged,
                    which,
                    |part| !matches!(part, fv::Part::Form(i) if hidden.get(i).copied().unwrap_or(false)),
                )
            })
        };
        let candidates_at = |p| {
            let mut hits = scene.as_ref().map(|s| s.stack(p, geometry())).unwrap_or_default();
            // Select Pinned Elements off (FE-17): what is pinned is passed over.
            hits.retain(|hit| pickable(*hit));
            hits
        };
        if free_selection
            && !primary_down
            && !self.boxing()
            && let Some(at) = response.hover_pos()
        {
            let key = key_at(at);
            if !self.views.stack_matches(&key) {
                self.views.set_stack(key, candidates_at(at));
            }
            if let Some(shift) = tab
                && !self.views.chain_active
            {
                self.views.step_stack(shift);
            }
        }
        let candidate = if free_selection && !self.views.chain_active { self.lit() } else { None };
        let stepped = candidate.is_some() && self.views.stack_at != 0;
        let click_candidate = |p| {
            if self.views.stack_matches(&key_at(p)) {
                return (candidate, stepped);
            }
            let hits = candidates_at(p);
            if hits == self.views.stack { (candidate, stepped) } else { (hits.first().copied(), false) }
        };
        let interaction_at = (response.clicked() || response.double_clicked()).then(|| response.interact_pointer_pos()).flatten();
        let press_at = response.drag_started_by(PointerButton::Primary).then(|| ui.input(|i| i.pointer.press_origin())).flatten();
        let box_at = self.selection.box_click(ui, &response);
        let interaction_hit = interaction_at.and_then(|p| click_candidate(p).0);
        let (press_candidate, press_stepped) = press_at.map(click_candidate).unwrap_or_default();
        let box_candidate = box_at.and_then(|p| click_candidate(p).0);
        if editable && let Some(scene) = scene.as_ref() {
            scene.paint_selected(&painter, self.selection.items(), geometry());
            if !primary_down
                && !self.boxing()
                && let Some(p) = candidate.filter(|p| !self.selection.contains(*p))
            {
                scene.paint_lit(&painter, p, geometry());
            }
        }
        // A group selected: its frame, and its array's controls (`groups.rs`).
        if which == Which::Plan {
            self.paint_group_controls(&painter, &on_screen);
        }
        if let Some(f) = drawn.as_ref() {
            self.paint_solid_controls(&painter, &on_screen, f, &values, &c.staged, which);
        }
        // A grip in hand: what it has snapped to, as the project marks it.
        if let Some((found, guides)) = self.views.grip_snap.as_ref().filter(|_| self.views.symbol_drag.is_some()) {
            let lock = super::rest_marks::paint_guides(&painter, guides, &on_screen, &view);
            crate::canvas::snap_mark(
                &painter,
                on_screen(found.at),
                found.guide.map(|g| on_screen(g.from)),
                found.kind,
                lock,
                crate::canvas::GuideLook::of(&painter, false),
                found.kind.name().to_string(),
            );
        }
        self.connector_hover = match candidate {
            Some(Picked::Connector(i)) if !primary_down => Some(i),
            _ if !free_selection => response.hover_pos().and_then(|p| super::connector_marks::pick(&connector_marks, &project, p)),
            _ => None,
        };
        let lit = (PICKED, crate::style::canvas_pal().hover);
        let chosen_connectors: Vec<_> =
            self.selection.items().iter().filter_map(|p| if let Picked::Connector(i) = p { Some(*i) } else { None }).collect();
        super::connector_marks::paint(&painter, &connector_marks, &project, &chosen_connectors, self.connector_hover, lit);
        // An annotation symbol selected: its grips, which the plan's clicks drag.
        if editable
            && annotation
            && let Some(i) = self.selected_symbol()
            && let Some((_, mark)) = self.symbol_marks().into_iter().find(|(j, _)| *j == i)
        {
            self.paint_symbol(&c.staged.model, &painter, view, pane, &mark);
        }
        // A Modify tool: what of the selection the view shows and takes, the view's way into the family, the axis Mirror
        // - Pick Axis would take under the pointer, and what Offset takes where a click is.
        let space = super::modify::Space::of(&c.staged, which);
        let shown_selection: Vec<Picked> = match scene.as_ref() {
            Some(s) if self.views.modify.is_some() => self
                .selection
                .items()
                .iter()
                .copied()
                .filter(|p| {
                    !matches!(p, Picked::Form(i) if hidden.get(*i).copied().unwrap_or(false)) && !s.outline(*p, geometry()).is_empty()
                })
                .collect(),
            _ => Vec::new(),
        };
        let reach = 6.0 / view.scale.max(1e-9);
        let axis_at = |p: egui::Pos2| -> Option<(P2, P2)> {
            let f = family.as_ref()?;
            if let Some(g) = pick_plane(p) {
                let plane = f
                    .planes
                    .iter()
                    .find(|q| q.guid == g)
                    .cloned()
                    .or_else(|| bimcraft_core::family::datums().into_iter().find(|d| d.guid == g))?;
                return plane_trace(&c.staged, which, &plane.frame());
            }
            let q = at_view(p);
            if let Some(i) = c.staged.line_at(which, q, reach)
                && let Some(l) = f.lines.get(i)
            {
                let (a, b) = (c.staged.to_view(which, l.start), c.staged.to_view(which, l.end));
                return (a.dist(b) > 1e-6).then_some((a, b));
            }
            let mut best: Option<(f64, (P2, P2))> = None;
            // An edge the view draws a form with, as Pick Lines takes: never its hull's chord.
            for i in (0..f.forms.len()).filter(|i| !hidden.get(*i).copied().unwrap_or(false)) {
                for (a, b) in fv::outline_edges(f, &values, &c.staged, which, i) {
                    let d = bimcraft_core::geom::dist_to_segment(q, a, b);
                    if d <= reach && a.dist(b) > 1e-6 && best.is_none_or(|(e, _)| d < e) {
                        best = Some((d, (a, b)));
                    }
                }
            }
            best.map(|(_, s)| s)
        };
        // Offset's symbols: their lines and arcs, piece by piece.
        let offset_pieces = match self.views.modify.as_ref().map(|m| m.tool) {
            Some(super::modify::Tool::Offset) if which == Which::Plan => self.symbol_pieces(Pieces::Curves),
            _ => Vec::new(),
        };
        let offset_at = |p: egui::Pos2| -> super::modify::OffsetHit {
            let f = family.as_ref()?;
            let q = at_view(p);
            if let Some(i) = c.staged.line_at(which, q, reach)
                && let Some(l) = f.lines.get(i)
            {
                return Some(Ok((Picked::Line(l.guid), (c.staged.to_view(which, l.start), c.staged.to_view(which, l.end)))));
            }
            // A symbol's line or arc, over a plane under it (an annotation's lines lie on the datums).
            if let Some((i, piece)) = nearest_piece(&offset_pieces, q, reach) {
                return Some(Ok((Picked::Symbol(i), piece)));
            }
            if let Some(g) = pick_plane(p) {
                let Some(plane) = f.planes.iter().find(|q| q.guid == g && !q.datum()) else {
                    return Some(Err(t("A datum stays where it is: offset a reference plane of the family's own.").to_string()));
                };
                return plane_trace(&c.staged, which, &plane.frame()).map(|t| Ok((Picked::Plane(g), t)));
            }
            fv::form_at(f, &values, &c.staged, which, q)
                .map(|_| Err(t("Offset takes reference planes and reference lines: edit a form's sketch to offset its lines.").to_string()))
        };
        // Drawing snaps to visible reference geometry. Modify and Measure also use the family's other snap targets.
        let targets: SnapTargets = match family.as_ref() {
            Some(f) if self.views.drawing.is_some() => reference_snap_targets(f, &c.staged, which, |picked| match picked {
                Picked::Plane(g) => !self.plane_hidden(g),
                _ => true,
            }),
            Some(f) if self.views.modify.is_some() || self.views.measuring.is_some() => {
                snap_targets(f, &values, &c.staged, which, &[], false)
            }
            _ => SnapTargets::default(),
        };
        let snaps = self.active_snaps();
        let step = self.snap_to_coordinates.then_some(self.snap_step);
        // Perpendicular needs the previous point. Ordinary family snaps keep their existing point-independent behavior.
        let previous = if self.snap_once.is_some() && snaps.perpendicular {
            use super::modify::Tool;
            match self.views.modify.as_ref().map(|m| m.tool) {
                Some(Tool::Move { from, .. }) | Some(Tool::Mirror { draw: true, start: from }) => from,
                Some(Tool::Rotate { centre, start, placing: false }) => start.or(centre),
                Some(Tool::Scale { origin, first }) => first.or(origin),
                _ => self.views.drawing.flatten().or_else(|| self.views.measuring.as_ref().and_then(|m| m.first)),
            }
        } else {
            None
        };
        let snap_reach =
            bimcraft_core::snap::Reach { point: crate::canvas::SNAP / view.scale, line: f64::from(crate::canvas::PICK) / view.scale };
        // A family's free point is the pointer's (or the Snaps dialog's step), not the project's 10 mm; on the guides of
        // the points marked by a rest and those the tool has picked (`rest_marks.rs`).
        let picked = self.views.modify.as_ref().map(|m| m.tool.picked()).unwrap_or_default();
        let rest = self.views.rest.clone();
        let tolerance = f64::from(snaps.alignment_tolerance) / view.scale.max(1e-9);
        let found_at_q = |q: P2| {
            let found = family_found(targets.find(q, snap_reach, previous.as_slice(), false, &snaps), q, step);
            rest.guided(found, q, &picked, tolerance, &snaps)
        };
        let found_at = |p: egui::Pos2| found_at_q(at_view(p));
        let snapped_at = |q: P2| found_at_q(q).0.at;
        let snapped = |p: egui::Pos2| snapped_at(at_view(p));
        let shift = ui.input(|i| i.modifiers.shift);
        let draw_point = |first: Option<P2>, p| {
            let q = at_view(p);
            let Some(from) = first.filter(|_| shift) else { return snapped_at(q) };
            if snaps.intersection || snaps.nearest {
                return bimcraft_core::snap::on_traces_square(from, q, targets.straight().into_iter(), snap_reach.line, &snaps);
            }
            // An explicit point snap can still land on the square axis.
            let (at, along_x) = bimcraft_core::snap::orthogonal_step(from, q);
            let hit = snapped_at(at);
            if along_x && (hit.1 - at.1).abs() < 1e-6 {
                P2(hit.0, at.1)
            } else if !along_x && (hit.0 - at.0).abs() < 1e-6 {
                P2(at.0, hit.1)
            } else {
                at
            }
        };
        // Where a Modify tool's or Measure's point would land, marked as the project's snaps mark it: what it snaps to, named,
        // the guides it follows, and the ring a rest fills.
        if (self.views.modify.is_some() || self.views.measuring.is_some())
            && let Some(h) = response.hover_pos().filter(|p| pane.contains(*p))
        {
            let (found, guides) = found_at(h);
            let lock = super::rest_marks::paint_guides(&painter, &guides, &screen, &view);
            if found.kind != bimcraft_core::snap::Kind::Free || !guides.is_empty() {
                crate::canvas::snap_mark(
                    &painter,
                    screen(found.at),
                    found.guide.map(|g| screen(g.from)),
                    found.kind,
                    lock,
                    crate::canvas::GuideLook::of(&painter, false),
                    found.kind.name().to_string(),
                );
            }
            let ring = self.views.rest.tick(Some(&found), h, ui.input(|i| i.time), snaps.mark_on_hover);
            self.views.rest.paint(&painter, &screen, ring);
            if ring.is_some() {
                ui.ctx().request_repaint();
            }
        }
        if self.views.modify.is_some() {
            let pieces: Vec<[egui::Pos2; 2]> =
                scene.as_ref().map(|s| shown_selection.iter().flat_map(|p| s.outline(*p, geometry())).collect()).unwrap_or_default();
            let centred: Vec<[egui::Pos2; 2]> = scene
                .as_ref()
                .map(|s| {
                    shown_selection.iter().filter(|p| !matches!(p, Picked::Dimension(_))).flat_map(|p| s.outline(*p, geometry())).collect()
                })
                .unwrap_or_default();
            let hover = response.hover_pos();
            let axis = hover.and_then(axis_at);
            let shift = ui.input(|i| i.modifiers.shift);
            super::modify::paint_modify(
                (&mut self.views.modify, &self.views.modify_options),
                &snaps,
                &painter,
                hover.map(snapped),
                (&pieces, &centred),
                &screen,
                &at_view,
                axis,
                shift,
            );
            // Offset: where the plane or the line under the pointer would go.
            if let (Some(h), Some(super::modify::Tool::Offset)) = (hover, self.views.modify.as_ref().map(|m| m.tool))
                && let Some(Ok((hit, line))) = offset_at(h)
            {
                let stroke = Stroke::new(1.5, crate::style::canvas_pal().accent);
                let o = &self.views.modify_options;
                match hit {
                    // A symbol: the line or arc it would make, as it would be drawn.
                    Picked::Symbol(i) => {
                        if let Some(d) = o.units.parse(&o.offset).filter(|d| d.is_finite() && *d > 0.0)
                            && let Ok(y) = self.offset_symbol(i, line, at_view(h), d)
                        {
                            let pts: Vec<egui::Pos2> = super::symbol_edit::outline(&y, &values).into_iter().map(&screen).collect();
                            painter.extend(egui::Shape::dashed_line(&pts, stroke, 8.0, 4.0));
                        }
                    }
                    _ => {
                        if let Some((a, b)) = super::modify::offset_line(line, at_view(h), o) {
                            painter.extend(egui::Shape::dashed_line(&[screen(a), screen(b)], stroke, 8.0, 4.0));
                        }
                    }
                }
            }
        }
        // Paste following the pointer: the copies where they were copied, as the view draws them, their middle held by
        // the pointer; that middle is what a click puts where it is.
        if self.views.pasting.is_some() && editable {
            // Worked out once for the draft, the clipboard and the view; the pointer only moves it.
            let key = self.views.pasting.as_ref().map(|p| {
                let view_now = (which, view.scale, view.cx, view.cy, view.width, view.height, view.angle, pane.min, self.views.detail);
                key_of(&[&family, &p.clip], &[&values, &view_now, &hidden])
            });
            let kept = self.views.paste_ghost.take().filter(|(k, _)| Some(*k) == key);
            let (ghost, held) = match kept {
                Some((_, g)) => {
                    let out = g.clone();
                    self.views.paste_ghost = Some((key.unwrap_or_default(), g));
                    out
                }
                None => {
                    let mut ghost: Vec<[egui::Pos2; 2]> = Vec::new();
                    let mut held: Vec<[egui::Pos2; 2]> = Vec::new();
                    let preview = self.paste_preview();
                    if let Some((trial, items)) = preview.as_ref() {
                        let flexed = trial.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| trial.clone());
                        let s = super::select_box::Scene {
                            outline_lines: &[],
                            family: &flexed,
                            values: &values,
                            staged: &c.staged,
                            drawing: &c.drawing,
                            which,
                            view,
                            min: pane.min,
                            dims: &marks,
                            dimensions: &self.dimensions,
                            connectors: &connector_marks,
                            detail: self.views.detail,
                            hidden: &hidden,
                            cutting_pieces: &c.cutting_pieces,
                            by_face: false,
                            drag_faces: false,
                        };
                        // Use the trial family's edges for forms and nested instances awaiting placement.
                        for &item in items {
                            let part = match item {
                                Picked::Form(i) => Some(fv::Part::Form(i)),
                                Picked::Nested(i) => Some(fv::Part::Nested(i)),
                                _ => None,
                            };
                            let edges = match part {
                                Some(part) => fv::draft_outline_edges(&flexed, &values, &c.staged, which, part)
                                    .into_iter()
                                    .map(|(a, b)| [screen(a), screen(b)])
                                    .collect(),
                                None => s.pieces(item),
                            };
                            // Held by the middle of what has a size of its own: a plane's trace runs across the view.
                            if !matches!(item, Picked::Plane(_)) {
                                held.extend_from_slice(&edges);
                            }
                            ghost.extend(edges);
                        }
                    }
                    #[cfg(test)]
                    {
                        self.views.cache_builds += 1;
                    }
                    self.views.paste_ghost = key.map(|k| (k, (ghost.clone(), held.clone())));
                    (ghost, held)
                }
            };
            let by = if held.is_empty() { &ghost } else { &held };
            let anchor = (!by.is_empty()).then(|| {
                let r = egui::Rect::from_points(&by.iter().flatten().copied().collect::<Vec<_>>());
                at_view(r.center())
            });
            if let Some(p) = self.views.pasting.as_mut() {
                p.anchor = anchor.map(|a| (which, a));
            }
            if let (Some(a), Some(h)) = (anchor, response.hover_pos()) {
                let d = at_view(h) - a;
                let stroke = Stroke::new(1.5, crate::style::canvas_pal().accent.gamma_multiply(0.8));
                for [p, q] in &ghost {
                    painter.line_segment([screen(at_view(*p) + d), screen(at_view(*q) + d)], stroke);
                }
            }
        }
        let chosen = self.selected_line().or_else(|| self.selected_plane());
        let turning = match self.views.grip {
            Some((super::pivot::Grip::Rotate(g), _)) => Some(g),
            _ => None,
        };
        super::pivot::paint(&painter, &pivots, &on_screen, chosen, turning);
        let ends: Vec<(super::pivot::Grip, egui::Pos2)> =
            grips.iter().filter(|(g, _)| matches!(g, super::pivot::Grip::End(..))).copied().collect();
        super::pivot::paint_ends(&painter, &ends);
        self.views.grips_shown = grips.clone();
        // Pivot, on: the point the click would pin it to, ringed.
        if self.views.pivoting.is_some()
            && let (Some(h), Some(f)) = (response.hover_pos(), family.as_ref())
        {
            let targets = bimcraft_core::family::constraints::pivot_targets(f, &values, &c.staged, which);
            let (_, p) = super::pivot::target(&c.staged, which, &targets, at_view(h), &on_screen);
            painter.circle_stroke(screen(c.staged.to_view(which, p)), 7.0, Stroke::new(2.0, PICKED));
        }
        // Work Plane > Show: the plane tinted, all over where the view looks straight at it, along its trace where across it.
        if editable
            && self.views.show_work_plane
            && let Ok(f) = self.plane_set().frame(&self.views.work_plane())
        {
            match plane_trace(&c.staged, which, &f) {
                Some((a, b)) => {
                    painter.line_segment([screen(a), screen(b)], Stroke::new(10.0, TINT));
                }
                None => {
                    painter.rect_filled(pane, 0.0, TINT);
                }
            }
        }
        // The next point of a reference plane or line and the preview from its first point.
        if let (Some(first), Some(hover)) = (self.views.drawing, response.hover_pos()) {
            let at = screen(draw_point(first, hover));
            if let Some(first) = first {
                painter.line_segment([screen(first), at], Stroke::new(1.5, PICKED));
            }
            if at.distance(hover) > 1e-3 {
                let r = 5.0;
                painter.line_segment([at - vec2(r, r), at + vec2(r, r)], Stroke::new(1.5, PICKED));
                painter.line_segment([at - vec2(r, -r), at + vec2(r, -r)], Stroke::new(1.5, PICKED));
            }
        }
        // Measure's ruler: from its first click to the pointer, and the one laid in this view, read beside it.
        if let Some(m) = self.views.measuring.as_ref() {
            if let (Some(first), Some(hover)) = (m.first, response.hover_pos()) {
                painter.line_segment([screen(first), hover], Stroke::new(1.5, PICKED));
            }
            if let Some((a, b, _)) = m.laid.filter(|l| l.2 == which) {
                let (pa, pb) = (screen(a), screen(b));
                painter.line_segment([pa, pb], Stroke::new(2.0, PICKED));
                for q in [pa, pb] {
                    let mark = egui::Rect::from_center_size(q, egui::vec2(8.0, 8.0));
                    painter.rect_stroke(mark, 0.0, Stroke::new(2.0, PICKED), egui::StrokeKind::Middle);
                }
                // Beside the ruler, on its upper side, clear of it whatever its slope.
                let n = (pb - pa).normalized().rot90();
                let n = if n.y > 0.0 { -n } else { n };
                let text = super::measure::read(&bimcraft_core::snap::ruler(a, b), base.units);
                // On a backing of the canvas's colour, so it reads over what the view draws.
                let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), PICKED);
                let size = galley.size();
                let clear = n.x.abs() * size.x / 2.0 + n.y.abs() * size.y / 2.0 + 8.0;
                let at = egui::Rect::from_center_size(pa + (pb - pa) / 2.0 + n * clear, size);
                painter.rect_filled(at.expand(3.0), 3.0, crate::style::pal().surface);
                painter.galley(at.min, galley, PICKED);
            }
        }
        // A selected extrusion's Start and End, where the view sees its plane edge-on: shape handles to drag (F5); one tied to
        // a parameter, a formula or a dimension, greyed. Its profile's edges' handles too, drawn alike.
        let form_handles = editable && self.selected_form().is_none_or(|i| pickable(Picked::Form(i)));
        let handles = if form_handles { self.end_handles(&c.staged, which) } else { Vec::new() };
        let mut shapes = match (drawn.as_ref(), family.as_ref()) {
            (Some(d), Some(f)) if form_handles => self.shape_handles(d, f, &c.staged, which),
            _ => Vec::new(),
        };
        // A profile's outline lines picked one by one: the arrows of those lines alone.
        let picked_lines = self.picked_outline_lines();
        if self.category == bimcraft_core::family::Category::Profile
            && !picked_lines.is_empty()
            && let Some(sketch) = drawn.as_ref().and_then(|d| d.forms.first()).map(|f| &f.sketch)
        {
            shapes.retain(|h| sketch.get(h.side.line).is_some_and(|l| picked_lines.contains(&l.guid)));
        }
        // The handle under the pointer that a drag takes, lit; a greyed one never is.
        let hover = response.hover_pos();
        let lit = hover.and_then(|p| {
            let free = handles.iter().filter(|h| h.2.is_none()).map(|h| screen(h.0));
            let free = free.chain(shapes.iter().filter(|h| h.blocked.is_none()).map(|h| screen(h.at)));
            free.filter(|at| at.distance(p) <= HANDLE).min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
        });
        let lit = lit.filter(|_| self.views.moving.is_none() && self.views.grip.is_none());
        self.views.lit_handle = lit;
        let arrow = |at: P2, way: [f64; 3], free: bool| {
            let centre = screen(at);
            let towards = c.staged.to_view(which, way) - c.staged.to_view(which, [0.0; 3]);
            let way = egui::vec2(towards.0 as f32, -towards.1 as f32).normalized();
            super::handles3d::paint_arrow(&painter, centre, way, free, lit == Some(centre));
        };
        // The side or end held, lined up with something: a dashed line through it, along what it lines up with.
        if self.lined_up() {
            let (side, end) = (self.views.edge_drag.as_ref().map(|d| d.side()), self.views.end_drag.as_ref().map(|d| d.end));
            let held = shapes.iter().find(|h| Some(h.side) == side).map(|h| (h.at, h.way));
            let held = held.or_else(|| handles.iter().find(|h| Some(h.1) == end).map(|h| (h.0, h.3)));
            if let Some((at, way)) = held {
                let centre = screen(at);
                let towards = c.staged.to_view(which, way) - c.staged.to_view(which, [0.0; 3]);
                let along = egui::vec2(towards.0 as f32, -towards.1 as f32).normalized().rot90() * pane.size().length();
                let stroke = Stroke::new(1.0, crate::style::canvas_pal().hover);
                painter.extend(egui::Shape::dashed_line(&[centre - along, centre + along], stroke, 6.0, 4.0));
            }
        }
        for (at, end, blocked, n, _) in &handles {
            let k = if *end { 1.0 } else { -1.0 };
            arrow(*at, [n[0] * k, n[1] * k, n[2] * k], blocked.is_none());
        }
        for h in &shapes {
            arrow(h.at, h.way, h.blocked.is_none());
        }
        self.views.ends_shown = handles.iter().map(|h| (screen(h.0), h.2.is_none())).collect();
        self.views.shapes_shown = shapes.iter().map(|h| (screen(h.at), h.clone())).collect();
        let on_handle = |p: egui::Pos2| {
            handles.iter().any(|h| screen(h.0).distance(p) <= HANDLE) || shapes.iter().any(|h| screen(h.at).distance(p) <= HANDLE)
        };
        let mut problem = None;
        let mut end_moved: Option<(bool, f64)> = None;
        let mut edge_moved: Option<[f64; 3]> = None;
        let mut begin_param: Option<(usize, super::handle_params::Target, Vec<String>)> = None;
        let mut begin_snap: Option<(super::handle_params::Target, [f64; 3], bool)> = None;
        if response.drag_started_by(PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            if let Some((_, end, blocked, n, param)) = handles.iter().find(|h| screen(h.0).distance(p) <= HANDLE) {
                match blocked {
                    None => {
                        // Through a parameter: its drag begun below, once the view is drawn.
                        if let (Some(names), Some(i)) = (param, self.selected_form()) {
                            begin_param = Some((i, super::handle_params::Target::End(*end), names.clone()));
                        }
                        if let Some(ft) = self.selected_form().and_then(|i| self.forms.get(i)) {
                            let before = if *end { ft.to.clone() } else { ft.from.clone() };
                            let (last, n, tag, end) = (at_view(p), *n, ft.tag, *end);
                            self.views.end_drag = Some(EndDrag { end, last, n, view, before, tag, which, seen: pass });
                            begin_snap = Some((super::handle_params::Target::End(end), n, param.is_none()));
                        }
                    }
                    Some(why) => problem = Some(why.clone()),
                }
            } else if let Some(h) = shapes
                .iter()
                .filter(|h| screen(h.at).distance(p) <= HANDLE)
                .min_by(|a, b| screen(a.at).distance(p).total_cmp(&screen(b.at).distance(p)))
                && let Some(f) = family.as_ref()
            {
                match self.edge_drag(h, (Some((at_view(p), view)), Some(which), pass), f) {
                    Ok(d) => {
                        self.views.edge_drag = Some(d);
                        begin_snap = Some((super::handle_params::Target::Edge(h.side, h.out), h.way, h.param.is_none()));
                        if let (Some(names), Some(i)) = (&h.param, self.selected_form()) {
                            begin_param = Some((i, super::handle_params::Target::Edge(h.side, h.out), names.clone()));
                        }
                    }
                    Err(e) => problem = Some(e),
                }
            }
        }
        let held_at = |v: View, p: egui::Pos2| v.mm((p.x - pane.min.x, p.y - pane.min.y));
        if let Some(EndDrag { end, last: from, n, view: then, .. }) = self.views.end_drag.clone()
            && let Some(to) = response.interact_pointer_pos().map(|p| held_at(then, p))
            && (response.dragged_by(PointerButton::Primary) || response.drag_stopped_by(PointerButton::Primary))
        {
            let d = c.staged.vector(which, P2(to.0 - from.0, to.1 - from.1));
            end_moved = Some((end, d[0] * n[0] + d[1] * n[1] + d[2] * n[2]));
            if let Some(e) = self.views.end_drag.as_mut() {
                e.last = to;
            }
        }
        if let Some((from, then)) = self.views.edge_drag.as_ref().and_then(|d| d.on)
            && let Some(to) = response.interact_pointer_pos().map(|p| held_at(then, p))
            && (response.dragged_by(PointerButton::Primary) || response.drag_stopped_by(PointerButton::Primary))
        {
            edge_moved = Some(c.staged.vector(which, P2(to.0 - from.0, to.1 - from.1)));
        }
        // What a click selects (FE-1): an element, or (inner none) nothing.
        let mut select: Option<Option<Picked>> = None;
        // A profile's outline clicked: the one line of it under the click, which Modify | Lines takes alone.
        let mut outline_line: Option<Guid> = None;
        let profile = self.category == bimcraft_core::family::Category::Profile;
        let mut symbol_move: Option<(usize, Option<SymbolNode>, P2)> = None;
        // A text's box first taken by a grip: given its lettering's size where it has none.
        let mut settle: Option<usize> = None;
        let mut pin: Option<(Guid, (bimcraft_core::family::PivotPoint, bimcraft_core::family::PivotAt))> = None;
        let mut grip_moved: Option<super::pivot::GripMove> = None;
        // A grip pressed (F7d): the rotate grip, or a line's end; the drag is the grip's.
        if editable
            && response.drag_started_by(PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
            && let Some((grip, _)) = grips.iter().find(|(_, at)| at.distance(p) <= super::pivot::REACH)
        {
            self.views.grip = Some((*grip, at_view(p)));
        }
        if let Some((grip, last)) = self.views.grip
            && response.dragged_by(PointerButton::Primary)
            && let Some(now) = response.interact_pointer_pos().map(at_view)
            && now != last
        {
            grip_moved = Some(match grip {
                super::pivot::Grip::Rotate(g) => super::pivot::GripMove::Rotate(g, c.staged.from_view(which, now)),
                super::pivot::Grip::End(g, spot) => {
                    super::pivot::GripMove::End(g, spot, c.staged.vector(which, P2(now.0 - last.0, now.1 - last.1)))
                }
            });
            self.views.grip = Some((grip, now));
        }
        let mut place_at: Option<(PlaneRef, (f64, f64), f64)> = None;
        let mut moved: Option<(Guid, [f64; 3])> = None;
        let mut new_plane = None;
        let mut new_line = None;
        let mut picked_work_plane = None;
        let mut new_dim = None;
        let mut witness_at: Option<(Guid, Option<DimRef>)> = None;
        let mut align = None;
        // Trim/Extend to Corner's two picks, once it has both.
        let mut corner: Option<((usize, P2), (usize, P2))> = None;
        let mut align_symbol = None;
        // Align onto a side of a text's box: the text, the side, and the line it goes onto.
        let mut stretch: Option<Stretch> = None;
        let mut on_dims: Option<(Clicked, Vec<f64>)> = None;
        let mut modify_at: Option<super::modify::Click> = None;
        let mut measure_at: Option<P2> = None;
        let mut cut_at = None;
        let mut paste_at: Option<P2> = None;
        let mut clicked_any = false;
        // A double click on a form sketches it again, as Edit Extrusion or Edit Revolve does (F5).
        let edit = interaction_at.filter(|_| response.double_clicked()).and_then(|at| {
            if free_selection {
                match interaction_hit {
                    Some(Picked::Form(i)) => Some(i),
                    _ => None,
                }
            } else if accepts_input && self.boxing() {
                scene.as_ref()?.form_hit(at_view(at)).filter(|&i| pickable(Picked::Form(i)))
            } else {
                None
            }
        });
        // A double click on a text in one of the family's text types writes it where it is, as a note is (`writing.rs`).
        let write = (editable
            && annotation
            && response.double_clicked()
            && self.views.measuring.is_none()
            && self.views.pasting.is_none()
            && self.views.modify.is_none())
        .then(|| response.interact_pointer_pos())
        .flatten()
        .and_then(|p| self.symbol_at(&c.staged.model, at_view(p), 6.0 / view.scale.max(1e-9)))
        .map(|(i, _)| i)
        .filter(|&i| pickable(Picked::Symbol(i)) && (self.writable(i) || self.is_label(i)));
        // A box let go where it began (a slow or a shaky click, which egui calls a drag) is the click there (FE-20).
        let box_click = box_at;
        // An adaptive family's views only show it: its tools are in {3D}.
        if editable
            && (response.clicked() || box_click.is_some())
            && let Some(p) = box_click.or_else(|| response.interact_pointer_pos())
        {
            let q = at_view(p);
            clicked_any = true;
            if self.views.pasting.is_some() {
                // Paste following the pointer: the copies put where the click is, once the view is drawn.
                paste_at = Some(q);
            } else if self.views.picking.is_some() {
                // Pick a line: the reference line within the reach a plane's trace has.
                let line = c.staged.line_at(which, q, 6.0 / view.scale.max(1e-9));
                picked_work_plane = Some((pick_plane(p), line));
            } else if let Some(g) = self.views.pivoting {
                // Pivot: the point the element is pinned to.
                self.views.pivoting = None;
                pin = family
                    .as_ref()
                    .and_then(|f| super::pivot::picked(f, &values, &c.staged, which, g, q, &on_screen, view.scale))
                    .map(|x| (g, x));
            } else if self.views.modify.is_some() {
                // A Modify tool: the point, the axis or the line clicked, done once the view is drawn.
                // Offset reads the side clicked, so its point isn't snapped onto what it offsets.
                // Offset, Trim/Extend and Split pick what is under the click, not a point snapped to.
                let offsetting = self.views.modify.as_ref().is_some_and(|m| {
                    matches!(m.tool, super::modify::Tool::Offset | super::modify::Tool::TrimTo { .. } | super::modify::Tool::Split)
                });
                modify_at = Some((if offsetting { q } else { snapped(p) }, axis_at(p), offset_at(p)));
            } else if self.views.measuring.is_some() {
                // Measure: a ruler by two clicks, snapped as a Modify tool's points are; Shift keeps it square.
                let first = self.views.measuring.as_ref().and_then(|m| m.first);
                let at = match first {
                    Some(a) if ui.input(|i| i.modifiers.shift) => bimcraft_core::snap::orthogonal_step(a, snapped(p)).0,
                    _ => snapped(p),
                };
                measure_at = Some(at);
            } else if self.views.cutting.is_some() {
                cut_at = Some(scene.as_ref().and_then(|s| s.form_pick(q)));
            } else if let Some(first) = self.views.drawing {
                let q = draw_point(first, p);
                self.snap_once = None;
                match first {
                    None => self.views.drawing = Some(Some(q)),
                    Some(a) if a.dist(q) < 1.0 => {
                        self.views.status = Some(t(msg!("Click a second point away from the first")).to_string());
                    }
                    Some(a) => {
                        if self.views.drawing_line {
                            // Reference Line (FE-11): on the view's work plane, where the view looks onto it.
                            let host = self.views.work_plane();
                            let edge_on =
                                || t("The view sees its work plane edge on: set a work plane it sees flat (Work Plane > Set).").to_string();
                            match self
                                .plane_set()
                                .frame(&host)
                                .map_err(|e| e.to_string())
                                .and_then(|f| fv::new_line(&c.staged, which, &f, a, q).map_err(|_| edge_on()))
                            {
                                Ok(line) => new_line = line.map(|(start, end)| (start, end, host)),
                                Err(e) => self.views.status = Some(e),
                            }
                        } else {
                            new_plane = fv::new_plane(&c.staged, which, a, q);
                        }
                        self.views.drawing = Some(None);
                    }
                }
            } else if self.placing.is_some() {
                // Component (T6a): an instance on the view's work plane, where the click is on it.
                let host = self.views.work_plane();
                if let Some(f) = family.as_ref()
                    && let Some((at, offset)) = bimcraft_core::family::nested::on_plane(f, &host, c.staged.from_view(which, q))
                {
                    place_at = Some((host, (at.0, at.1), offset));
                }
            } else if align_lock.is_some_and(|at| dims::lock_rect(at).contains(p)) {
                // Align's padlock, waiting: it locks what was aligned, whatever tool is on.
                on_dims = Some((Clicked::AlignLock, Vec::new()));
            } else if let Some(g) = self.views.witnessing {
                // Edit Witness Lines: the reference clicked added or taken off; a click on nothing ends it.
                witness_at = Some((g, reference_at(p)));
            } else if let Some(refs) = self.views.dimensioning.as_mut() {
                // A dimension tool: references picked one after another, then a click where it goes (`dims::dimension_click`).
                let under = reference_at(p);
                match family.as_ref().map(|f| dims::dimension_click(f, &values, &c.staged, which, kind, refs, under, q)) {
                    Some(Ok(made)) => new_dim = made,
                    Some(Err(e)) => problem = Some(e),
                    None => problem = Some(t("Pick two references or more, then click where the dimension goes.").to_string()),
                }
            } else if let Some(first) = self.views.corner {
                // Trim/Extend to Corner: a line, then another, each on the part to keep.
                match (first, self.symbol_piece_at(q, 6.0 / view.scale.max(1e-9), Pieces::Lines)) {
                    (_, None) => problem = Some(t("Pick a symbol's line, on the part to keep.").to_string()),
                    (None, Some((i, _))) => self.views.corner = Some(Some((i, q))),
                    (Some(a), Some((j, _))) => {
                        corner = Some((a, (j, q)));
                        self.views.corner = Some(None);
                    }
                }
            } else if let Some(first) = self.views.aligning
                && let Some(a) = first
                && let Some((i, k)) = self.box_side_at(&c.staged.model, q, 6.0 / view.scale.max(1e-9))
            {
                // Align onto a side of a text's box: that side stretches onto the reference, the others staying.
                stretch = Some((i, k, family.as_ref().and_then(|f| dims::drawn_as(f, &values, &c.staged, which, &a))));
                self.views.aligning = Some(None);
            } else if let Some(first) = self.views.aligning {
                // Align: the reference to align to, then what moves onto it.
                match (reference_at(p), first) {
                    (Some(r), None) => self.views.aligning = Some(Some(r)),
                    (Some(r @ DimRef::Symbol(g, _, _, item)), Some(a)) if a != r => {
                        if let Some((_, motion)) = align_placement(a, r) {
                            align_symbol = Some((a, g, item, motion));
                            self.views.aligning = Some(None);
                        }
                    }
                    (Some(r), Some(a)) if r != a => {
                        align = Some((a, r, q));
                        self.views.aligning = Some(None);
                    }
                    (Some(_), Some(_)) => {
                        problem = Some(t("That is the reference: pick what moves onto it.").to_string());
                    }
                    (None, _) => {
                        // Over a form but on none of its faces: say what of a form Align takes.
                        let form = family.as_ref().and_then(|f| fv::form_at(f, &values, &c.staged, which, q).and_then(|i| f.forms.get(i)));
                        problem = Some(match form {
                            Some(f) if !f.mesh.is_empty() => {
                                t("A form made of a mesh has no faces Align can take: pick a reference plane, an extrusion's end or a line of a form.")
                            }
                            Some(f) if !f.code.is_empty() => {
                                t("A Model by Code form stands where its code puts it: Align neither takes nor moves it.")
                            }
                            Some(_) => t("Align takes a form's straight edge, a side the view sees edge on, its end, or a point of an ellipse or a spline: click on its outline."),
                            None => t("Pick a reference plane, an extrusion's end or a line of a form."),
                        }
                        .to_string());
                    }
                }
            } else if on_handle(p) || (stepped && grips.iter().any(|(_, at)| at.distance(p) <= super::pivot::REACH)) {
                // Leave a shape handle or grip ready to drag its selected element.
            } else if let Some(hit) = dims::clicked(&marks, &self.dimensions, selected_dim, align_lock, &locks, p, &on_screen)
                .filter(|hit| !matches!(hit, Clicked::Select(_)) || !free_selection)
            {
                let lengths = match &hit {
                    Clicked::Lock(g, _) => marks
                        .iter()
                        .find(|m| self.dimensions.get(m.index).is_some_and(|d| d.guid == *g))
                        .map(|m| m.lengths.clone())
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                on_dims = Some((hit, lengths));
            } else if (annotation || profile)
                && !stepped
                && let Some((i, _)) = self.symbol_at(&c.staged.model, q, 6.0 / view.scale.max(1e-9))
            {
                select = Some(Some(Picked::Symbol(i)));
            } else if let Some(i) = arrow_on(p) {
                select = Some(Some(Picked::Symbol(i)));
            } else if free_selection && !self.views.chain_active {
                let hit = if box_click.is_some() { box_candidate } else { interaction_hit };
                // A profile's outline is taken by the line of it under the pointer.
                if profile && hit == Some(Picked::Form(0)) {
                    outline_line = family.as_ref().and_then(|f| f.profile_line_at(&values, q, 6.0 / view.scale.max(1e-9)));
                }
                select = Some(hit);
            } else if let Some(i) = super::connector_marks::pick(&connector_marks, &project, p) {
                select = Some(Some(Picked::Connector(i)));
            } else if let Some(i) = scene.as_ref().and_then(|s| s.nested_face(q)) {
                // A nested instance by its face, while Select Elements by Face is on (FE-20).
                select = Some(Some(Picked::Nested(i)));
            } else {
                // A reference line where the view draws it (F7d): over the planes' traces and the forms, as it is drawn.
                let line = c
                    .staged
                    .line_at(which, q, 6.0 / view.scale.max(1e-9))
                    .and_then(|i| family.as_ref().and_then(|f| f.lines.get(i)).map(|l| l.guid));
                // Then a form by its face, or a nested instance or a form by an edge of its outline: after the plane and the
                // line, so an edge lying on a plane leaves the plane to be clicked (FE-20). A profile's outline line comes
                // before a plane under it: a profile drawn from its origin has half its edges on the centre planes, which
                // their traces elsewhere still pick.
                let body = scene.as_ref().and_then(|s| s.drawn_line(p).or_else(|| s.body_hit(q)));
                if profile && line.is_none() && body == Some(Picked::Form(0)) {
                    outline_line = family.as_ref().and_then(|f| f.profile_line_at(&values, q, 6.0 / view.scale.max(1e-9)));
                }
                let plane = if line.is_some() || outline_line.is_some() { None } else { pick_plane(p) };
                select = Some(match (plane, line, body) {
                    (Some(g), _, _) => Some(Picked::Plane(g)),
                    (None, Some(g), _) => Some(Picked::Line(g)),
                    (None, None, body) => body,
                });
            }
        }
        // What is selected as the frame began: a drag from the face of one of it is its own, and draws no box (`Scene::under`).
        let chosen: Vec<Picked> = self.selection.items().to_vec();
        // What a press at `p` is on that a drag moves: a dimension's line, else what a click there selects (and the box
        // doesn't begin on, `Scene::under`), or a selected symbol's strokes; never a handle, a grip or a padlock.
        let tools_free = accepts_input
            && editable
            && self.views.corner.is_none()
            && self.views.measuring.is_none()
            && self.views.cutting.is_none()
            && self.views.drawing.is_none()
            && self.views.picking.is_none()
            && self.views.pivoting.is_none()
            && self.views.dimensioning.is_none()
            && self.views.aligning.is_none()
            && self.placing.is_none()
            && self.views.end_drag.is_none()
            && self.views.edge_drag.is_none()
            && self.views.grip.is_none()
            && self.views.moving.is_none()
            && self.views.modify.is_none()
            && self.views.pasting.is_none();
        // Where the annotation symbols' grips show: a press on one drags that corner, not the selection.
        let symbol_grips: Vec<egui::Pos2> = if annotation {
            self.symbol_marks()
                .into_iter()
                .filter(|(i, _)| pickable(Picked::Symbol(*i)))
                .flat_map(|(i, mark)| {
                    let part = self.symbols.get(i).map(|y| y.part);
                    let pts: Vec<P2> = match mark {
                        PaperMark::Line { .. } if part == Some(super::Part::Arc) => {
                            self.symbols.get(i).and_then(arc_grips).map(|g| g.to_vec()).unwrap_or_default()
                        }
                        PaperMark::Line { .. } if part == Some(super::Part::Curve) => {
                            self.curve_grips(i, &self.values()).unwrap_or_default()
                        }
                        PaperMark::Line { pts, .. } => pts,
                        PaperMark::Fill { shape, .. } => shape.lines.iter().flat_map(|l| [l.start(), l.end()]).collect(),
                        _ => Vec::new(),
                    };
                    pts.into_iter().map(&on_screen).collect::<Vec<_>>()
                })
                .chain(self.selected_box_grips(&c.staged.model).into_iter().flat_map(|(_, g)| g).map(&on_screen))
                .collect()
        } else {
            Vec::new()
        };
        let press_hit = |p: egui::Pos2| -> Option<Picked> {
            if !tools_free
                || on_handle(p)
                || grips.iter().any(|(_, at)| at.distance(p) <= super::pivot::REACH)
                || symbol_grips.iter().any(|g| g.distance(p) <= 6.0)
            {
                return None;
            }
            match dims::clicked(&marks, &self.dimensions, selected_dim, align_lock, &locks, p, &on_screen) {
                Some(Clicked::Select(g)) if !free_selection => return pickable(Picked::Dimension(g)).then_some(Picked::Dimension(g)),
                Some(Clicked::Select(_)) => {}
                Some(_) => return None,
                None => {}
            }
            if let Some(hit) = arrow_on(p).map(Picked::Symbol) {
                return pickable(hit).then_some(hit);
            }
            let s = scene.as_ref()?;
            let hit = if free_selection && !self.views.chain_active {
                let (first, tabbed) = if Some(p) == press_at { (press_candidate, press_stepped) } else { (candidate, stepped) };
                // A symbol selected, or on a datum, is what a drag takes before what lies under it, but for what Tab stepped to.
                let symbol = if tabbed { None } else { s.symbol_first(p, pick_plane(p), &chosen) };
                symbol.or(first).or_else(|| s.hit(p, pick_plane(p), &chosen).filter(|hit| chosen.contains(hit)))?
            } else {
                s.hit(p, pick_plane(p), &chosen)?
            };
            // Select Pinned Elements off (FE-17): what is pinned is passed over, a box beginning on it instead.
            if !pickable(hit) {
                return None;
            }
            let takes_face = if Some(p) == press_at { press_stepped } else { stepped };
            (takes_face || matches!(hit, Picked::Symbol(_) | Picked::Dimension(_)) || s.under(p, &chosen)).then_some(hit)
        };
        let on_pinned = |s: &super::select_box::Scene, p: egui::Pos2| !pins && s.hit(p, pick_plane(p), &chosen).is_some_and(is_pinned);
        self.views.over_selected =
            !self.selection.is_empty() && response.hover_pos().and_then(press_hit).is_some_and(|h| self.selection.contains(h));
        // Ctrl held: a drag of the selection copies it, and the status bar says so.
        let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
        self.views.ctrl = ctrl;
        let pressed =
            response.drag_started_by(PointerButton::Primary).then(|| ui.input(|i| i.pointer.press_origin())).flatten().and_then(press_hit);
        // What of the selection (and the element pressed) the view shows: a move takes that alone, leaving a
        // plan's symbol or dimension where it is when dragged in an elevation.
        let in_view: Vec<Picked> = match (pressed, scene.as_ref()) {
            (Some(hit), Some(s)) => self
                .selection
                .items()
                .iter()
                .copied()
                .chain([hit])
                .filter(|p| {
                    !matches!(p, Picked::Form(i) if hidden.get(*i).copied().unwrap_or(false)) && !s.outline(*p, geometry()).is_empty()
                })
                .collect(),
            _ => Vec::new(),
        };
        // A drag from nothing a click would select, nor a handle, a grip or a padlock, with no tool in hand: a selection box,
        // a window left to right, a crossing right to left; Ctrl adds what it takes, Shift takes it away (FE-1).
        let free = accepts_input
            && editable
            && pressed.is_none()
            && self.views.corner.is_none()
            && self.views.measuring.is_none()
            && self.views.cutting.is_none()
            && self.views.drawing.is_none()
            && self.views.picking.is_none()
            && self.views.pivoting.is_none()
            && self.views.dimensioning.is_none()
            && self.views.aligning.is_none()
            && self.placing.is_none()
            && self.views.end_drag.is_none()
            && self.views.edge_drag.is_none()
            && self.views.grip.is_none()
            && self.views.moving.is_none()
            && self.views.modify.is_none()
            && self.views.pasting.is_none();
        let start =
            response.drag_started_by(PointerButton::Primary).then(|| ui.input(|i| i.pointer.press_origin())).flatten().filter(|p| {
                free && scene.as_ref().is_some_and(|s| !s.under(*p, &chosen) || on_pinned(s, *p))
                    && !on_handle(*p)
                    && grips.iter().all(|(_, at)| at.distance(*p) > super::pivot::REACH)
                    && (!annotation
                        || self
                            .symbol_at(&c.staged.model, at_view(*p), reach)
                            .is_none_or(|(i, n)| n.is_none() || !pickable(Picked::Symbol(i))))
                    && dims::clicked(&marks, &self.dimensions, selected_dim, align_lock, &locks, *p, &on_screen)
                        .is_none_or(|hit| matches!(hit, Clicked::Select(g) if !pickable(Picked::Dimension(g))))
            });
        let boxed = super::select_box::track(&mut self.selection, ui, &response, &painter, pane, start);
        if let (Some((from, to)), Some(scene)) = (boxed, scene.as_ref()) {
            let taken: Vec<Picked> = self.whole_groups(&scene.in_box(from, to)).into_iter().filter(|p| pins || !is_pinned(*p)).collect();
            // A box takes a profile's outline whole.
            self.outline_picks = None;
            self.selection.apply(&taken, super::select_box::How::of(crate::canvas::click_modifiers(ui)));
        }
        // While the box is dragged, what letting it go here would take is lit.
        let lit = match (self.selection.dragged(ui), scene.as_ref()) {
            (Some((from, to)), Some(scene)) => {
                let taken: Vec<Picked> = scene.in_box(from, to).into_iter().filter(|p| pins || !is_pinned(*p)).collect();
                let how = super::select_box::How::of(crate::canvas::click_modifiers(ui));
                let lit = self.selection.changed_by(&taken, how);
                let stroke = Stroke::new(2.5, crate::style::canvas_pal().hover);
                painter.extend(lit.iter().flat_map(|p| scene.pieces(*p)).map(|s| egui::Shape::line_segment(s, stroke)));
                lit
            }
            _ => Vec::new(),
        };
        #[cfg(test)]
        {
            self.views.boxed = lit;
        }
        #[cfg(not(test))]
        drop(lit);
        // The view's ways in the family's axes, for the move below (the view's drawing isn't read past here).
        let (across, up) = (c.staged.vector(which, P2(1.0, 0.0)), c.staged.vector(which, P2(0.0, 1.0)));
        // A press on an element and a drag: one not selected is selected first, alone or with Ctrl added; then the
        // selection moves, but a lone plane of the family's own, which the plane's own drag below moves through its constraints.
        if let Some(hit) = pressed
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            if !self.selection.contains(hit) {
                let whole = self.whole_groups(&[hit]);
                match super::select_box::How::of(crate::canvas::click_modifiers(ui)) {
                    super::select_box::How::Add => self.selection.apply(&whole, super::select_box::How::Add),
                    super::select_box::How::Remove => {}
                    super::select_box::How::Replace => self.selection.apply(&whole, super::select_box::How::Replace),
                }
            }
            let lone_plane =
                self.selected_plane().is_some_and(|g| self.planes.iter().any(|q| q.guid == g && !q.datum() && q.pivot.is_none()));
            // With Ctrl, a lone plane is copied too: a copy goes as the selection's move does.
            if self.selection.contains(hit) && (!lone_plane || ctrl) {
                let lone = self.selected_plane().filter(|_| lone_plane);
                let base = self.snap_in_view(&c.staged, which, &view, at_view(p), &[], false, &[]);
                self.snap_once = None;
                self.views.moving = Some(self.move_drag((base, view, which, pass), &in_view, ctrl, lone));
                if self.unplaced_connector_selected() {
                    self.views.said = Some(
                        t("A connector with no place of its own stays where it is: give it one in Properties to move it.").to_string(),
                    );
                }
            }
        }
        // An annotation symbol's grip pressed: that corner, arc end or line point drags alone; the whole symbol is the
        // selection's drag above.
        if editable
            && annotation
            && self.views.symbol_drag.is_none()
            && self.views.moving.is_none()
            && self.views.modify.is_none()
            && self.views.measuring.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            let q = at_view(p);
            if let Some((i, Some(node))) = self.symbol_at(&c.staged.model, q, 6.0 / view.scale.max(1e-9)) {
                if is_pinned(Picked::Symbol(i)) {
                    if pins {
                        problem = self.pinned_refusal(&[Picked::Symbol(i)]);
                    }
                } else {
                    self.selection.apply(&[Picked::Symbol(i)], super::select_box::How::Replace);
                    // From the grip itself, which the press is within a few pixels of: its own end is what it snaps to there.
                    let grip = self.snap_in_view(&c.staged, which, &view, q, &[], false, &[]);
                    // A box as big as its lettering is given that size first (below, once the view is let go), so the drag
                    // resizes it from where it stands.
                    if matches!(node, SymbolNode::Box(_)) {
                        settle = Some(i);
                    }
                    self.loosen_web(i);
                    self.views.symbol_drag = Some((i, Some(node), grip));
                }
            }
        }
        if let Some((i, node, last)) = self.views.symbol_drag
            && response.dragged_by(PointerButton::Primary)
            && let Some(raw) = response.interact_pointer_pos().map(at_view)
        {
            // The grip snaps as a project's does, to everything but the symbol it is on, and shows where; Shift keeps the
            // line level or upright from the point it runs to (a line's other end, a region's corner before it).
            let shift = ui.input(|i| i.modifiers.shift);
            let anchor: Vec<P2> = node.and_then(|n| self.grip_neighbour(i, n)).into_iter().collect();
            let now = self.snap_in_view(&c.staged, which, &view, raw, &anchor, shift && !anchor.is_empty(), &[Picked::Symbol(i)]);
            self.views.grip_snap = if shift && !anchor.is_empty() {
                None
            } else {
                self.found_in_view(&c.staged, which, &view, raw, &anchor, &[Picked::Symbol(i)])
            };
            let d = P2(now.0 - last.0, now.1 - last.1);
            if d.0 != 0.0 || d.1 != 0.0 {
                symbol_move = Some((i, node, d));
                self.views.symbol_drag = Some((i, node, now));
            }
        }
        // Within a click's few points of the press, a drag moves nothing yet; once past them, it does to the end.
        if response.drag_started_by(PointerButton::Primary) {
            self.views.still = true;
        }
        if let (Some(o), Some(p)) = (ui.input(|i| i.pointer.press_origin()), response.interact_pointer_pos())
            && !super::select_box::still(o, p)
        {
            self.views.still = false;
        }
        let shaking = self.views.still;
        let finishing_snap = self.snap_once.is_some() && response.drag_stopped_by(PointerButton::Primary);
        let mut move_by: Option<[f64; 3]> = None;
        if let Some(drag) = self.views.moving.as_ref()
            && let Some(raw) = response.interact_pointer_pos().map(|p| held_at(drag.view, p))
            && (response.dragged_by(PointerButton::Primary) || finishing_snap)
            && !shaking
        {
            let shift = ui.input(|i| i.modifiers.shift);
            // A move snaps to the rest of the draft; a copy may snap to the originals, which stay where they are.
            let avoid: &[Picked] = if ctrl { &[] } else { &drag.items };
            let to = self.snap_in_view(&c.staged, which, &drag.view, raw, &[drag.base], shift, avoid);
            let P2(dx, dy) = super::drag_move::delta(drag.base, to, shift);
            move_by = Some(std::array::from_fn(|k| across[k] * dx + up[k] * dy));
            if finishing_snap {
                self.snap_once = None;
            }
        }
        // A plane of the family's own, selected, dragged square to itself.
        if editable
            && self.views.moving.is_none()
            && self.views.symbol_drag.is_none()
            && self.views.drawing.is_none()
            && self.views.picking.is_none()
            && self.views.end_drag.is_none()
            && self.views.edge_drag.is_none()
            && self.views.grip.is_none()
            && (response.dragged_by(PointerButton::Primary) || finishing_snap)
        {
            // From where the button went down: the drag begins only once the hand has moved on.
            if response.drag_started()
                && let Some(p) = ui.input(|i| i.pointer.press_origin())
            {
                // A plane its pivot holds turns by its grip, never slides.
                let own = self
                    .selected_plane()
                    .filter(|g| pickable(Picked::Plane(*g)) && self.planes.iter().any(|q| q.guid == *g && !q.datum() && q.pivot.is_none()));
                let target = if free_selection { pressed } else { pick_plane(p).map(Picked::Plane) };
                match own.filter(|g| target == Some(Picked::Plane(*g))) {
                    Some(_) => {
                        let base = self.snap_in_view(&c.staged, which, &view, at_view(p), &[], false, &[]);
                        self.views.drag = Some((base, view));
                        self.views.drag_origin = Some(base);
                        self.snap_once = None;
                    }
                    None => {
                        self.views.drag = None;
                        self.views.drag_origin = None;
                    }
                }
            }
            if let (Some((base, then)), Some(g)) = (self.views.drag, self.selected_plane())
                && let Some(raw) = response.interact_pointer_pos().map(|p| held_at(then, p))
                && !shaking
            {
                let shift = ui.input(|i| i.modifiers.shift);
                let avoid = [Picked::Plane(g)];
                let origin = self.views.drag_origin.unwrap_or(base);
                let to = self.snap_in_view(&c.staged, which, &then, raw, &[origin], shift, &avoid);
                moved = Some((g, c.staged.vector(which, P2(to.0 - base.0, to.1 - base.1))));
                self.views.drag = Some((to, then));
                if finishing_snap {
                    self.snap_once = None;
                }
            }
        }
        if response.drag_stopped() {
            self.views.drag = None;
            self.views.drag_origin = None;
            self.views.end_drag = None;
            self.views.grip = None;
            self.views.symbol_drag = None;
            self.views.grip_snap = None;
        }
        let param_let_go = response.drag_stopped() || !ui.input(|i| i.pointer.primary_down());
        self.zoom_and_pan(ui, &response, which, view);
        // A handle's drag through a parameter begun; none can move it: the drag given up, saying why.
        if let Some((i, target, names)) = begin_param
            && let Err(e) = self.start_param_drag(i, target, &names, true)
        {
            self.views.edge_drag = None;
            self.views.end_drag = None;
            (end_moved, edge_moved) = (None, None);
            problem = Some(e);
        }
        // What the side or end held can line up with, within a few points as the view is scaled.
        if let Some((target, way, free)) = begin_snap
            && (self.views.edge_drag.is_some() || self.views.end_drag.is_some())
        {
            self.begin_snap(target, way, f64::from(super::shape_handles::SNAP) / view.scale.max(1e-9), free);
        }
        // An End's drag comes a step at a time: the step that puts it where the whole drag, lined up, has it.
        let end_moved = end_moved.map(|(end, d)| (end, self.snap_step(d)));
        if let Some((end, d)) = end_moved
            && d != 0.0
            && let Err(e) = if self.dragging_param() { self.param_by(if end { d } else { -d }) } else { self.drag_end(end, d) }
        {
            self.snap_refused();
            problem = Some(e);
        }
        if let Some(moved) = edge_moved
            && let Err(e) = self.drag_edge_to(moved)
        {
            problem = Some(e);
        }
        if let Some(d) = move_by
            && let Err(e) = self.drag_move_to(d, ctrl)
        {
            problem = Some(e);
        }
        // Lined up with something a padlock can lock it to: said, while it is held there.
        let lock = self.snap_lock();
        if lock.is_some() {
            self.views.said = Some(t("Aligned: let go, then click the padlock to lock it there.").to_string());
        }
        // The edge or the selection let go: they stay as the drag left them, a step of the history once the button is up.
        if response.drag_stopped() || !ui.input(|i| i.pointer.primary_down()) {
            // Let go lined up with something: Align's padlock, open, where the hand left it; the next click locks the two
            // or lets it go.
            if let Some((on, own)) = lock.filter(|_| self.views.handle_snap.take().is_some())
                && problem.is_none()
                && let Some(p) = response.interact_pointer_pos().or(hover)
            {
                self.views.align_lock = Some((on, own, at_view(p), which));
            }
            // Ctrl as the button comes up decides between a copy and a move.
            let m = crate::canvas::click_modifiers(ui);
            if self.moving()
                && let Err(e) = self.settle_drag(m.ctrl || m.command)
            {
                problem = Some(e);
            }
            self.views.edge_drag = None;
            self.views.moving = None;
        }
        // A parameter dragged by a handle: written as the drag left it.
        if param_let_go && self.views.end_drag.is_none() {
            self.let_param_go();
        }
        if let Some(i) = edit
            && let Err(e) = self.edit_form_sketch(i)
        {
            problem = Some(e);
        }
        // A label's double click opens Edit Label, as Revit's does; a text's writes it.
        if let Some(i) = write {
            if self.is_label(i) {
                self.open_edit_label(i, false);
            } else {
                self.start_writing(i, false);
            }
        }
        if let Some((plane, line)) = picked_work_plane {
            let base = Arc::new(base.clone());
            problem = self.picked(&base, plane, line);
        }
        // The next click lets Align's padlock go, unless it locks it.
        if clicked_any && !matches!(on_dims, Some((Clicked::AlignLock, _))) && align.is_none() {
            self.views.align_lock = None;
        }
        if let Some(d) = new_dim {
            self.dimensions.push(d);
        }
        match witness_at {
            Some((_, None)) => self.views.witnessing = None,
            Some((g, Some(r))) => match self.witness(g, r) {
                Ok(note) => self.views.said = note,
                Err(e) => problem = Some(e),
            },
            None => {}
        }
        if let Some((a, b, q)) = align {
            self.align_through(a, b, q, which);
        }
        if let Some((a, b)) = corner
            && let Err(e) = self.corner_symbols(a, b)
        {
            problem = Some(e);
        }
        if let Some((i, k, line)) = stretch {
            let done = match line {
                Some(line) => self.stretch_box(base, i, k, line),
                None => Err(t("Align stretches a side of a text's box onto a straight line.").to_string()),
            };
            if let Err(e) = done {
                problem = Some(e);
            }
        }
        if let Some((reference, target, item, motion)) = align_symbol
            && let Err(e) = self.align_symbol(reference, target, item, &motion)
        {
            self.views.aligning = Some(Some(reference));
            problem = Some(e);
        }
        if let Some((hit, lengths)) = on_dims {
            let done = match hit {
                Clicked::Select(g) => {
                    let p = Picked::Dimension(g);
                    self.click_select(pickable(p).then_some(p), crate::canvas::click_modifiers(ui));
                    Ok(())
                }
                Clicked::Lock(g, i) => self.toggle_lock(g, i, lengths.get(i).copied().unwrap_or(0.0)),
                Clicked::Equal(g) => self.toggle_equal(g),
                Clicked::Unlock(g) => match self.deletion_refusal(&[Picked::Dimension(g)]) {
                    Some(e) => Err(e),
                    None => {
                        self.delete_dimension(g);
                        Ok(())
                    }
                },
                Clicked::AlignLock => {
                    self.lock_alignment();
                    Ok(())
                }
            };
            if let Err(e) = done {
                problem = Some(e);
            }
        }
        if let Some((host, at, offset)) = place_at {
            self.place_nested(host, at, offset);
        }
        if let Some(m) = grip_moved
            && let Some(e) = self.drag_grip(m)
        {
            problem = Some(e);
        }
        if let Some((g, (to, at))) = pin
            && let Err(e) = self.set_pivot(g, to, at)
        {
            problem = Some(e);
        }
        // Select Pinned Elements off (FE-17): a click on what is pinned is one on nothing.
        let select = select.map(|hit| hit.filter(|p| pins || !is_pinned(*p)));
        if let Some(hit) = select {
            let mods = crate::canvas::click_modifiers(ui);
            let mut chain = self.views.chain_members();
            chain.retain(|p| pins || !is_pinned(*p));
            if !chain.is_empty() && hit.is_some_and(|h| chain.contains(&h)) {
                self.selection.apply(&chain, super::select_box::How::of(mods));
                self.views.chain_clear();
            } else if let Some(g) = outline_line.filter(|_| hit == Some(Picked::Form(0)))
                && self.click_outline_line(g, super::select_box::How::of(mods))
            {
                self.views.chain_clear();
            } else {
                self.views.chain_clear();
                self.click_select(hit, mods);
            }
        }
        // A paste's click.
        if let Some(q) = paste_at {
            match self.paste_click(q, which, space) {
                Ok(said) if !said.is_empty() => self.views.said = Some(said),
                Ok(_) => {}
                Err(e) => problem = Some(e),
            }
        }
        if measure_at.is_some() {
            self.snap_once = None;
        }
        // Measure's click: the second lays the ruler, which the status bar reads.
        if let Some(at) = measure_at
            && let Some(text) = self.measure_click(at, which, base.units)
        {
            self.views.said = Some(text);
        }
        if let Some(form) = cut_at
            && let Some(done) = self.cutting_click(form)
        {
            match done {
                Ok(said) if !said.is_empty() => self.views.said = Some(said),
                Ok(_) => {}
                Err(e) => problem = Some(e),
            }
        }
        // A Modify tool's click, and Rotate's Angle typed.
        if let Some((q, axis, offset)) = modify_at
            && let Some(e) =
                self.modify_click(q, (which, view, pass), space, &shown_selection, axis, offset, ui.input(|i| i.modifiers.shift))
        {
            problem = Some(e);
        }
        if self.views.modify.as_ref().is_some_and(|m| m.typed.is_some())
            && let Some(e) = self.modify_typed(space, &shown_selection)
        {
            problem = Some(e);
        }
        // What the tool selected itself (the copies) is what it goes on with.
        let now: Vec<Picked> = self.selection.items().to_vec();
        if let Some(m) = self.views.modify.as_mut() {
            m.selection = now;
        }
        // A plane pinned keeps its place (FE-17): the drag is refused, saying so.
        let pinned_plane = moved.and_then(|(g, d)| self.pinned_plane_drag(family.as_ref()?, g, d));
        let moved = if pinned_plane.is_some() {
            problem = pinned_plane;
            None
        } else {
            moved
        };
        // A plane its dimensions hold is dragged through them: a label it changes takes the new length, what is locked to it
        // follows, and what can't hold says so.
        // Refused where it leaves the family failing its checks it passed: put back, saying why.
        let kept = moved.map(|_| (self.draft(), self.sound()));
        let held = family.as_ref().is_some_and(|f| {
            f.constrained() && f.dimensions.iter().any(|d| d.refs.contains(&DimRef::Plane(moved.map_or(Guid::default(), |m| m.0))))
        });
        if let Some((g, d)) = moved
            && held
            && let Some(p) = family.as_ref().and_then(|f| f.planes.iter().find(|p| p.guid == g))
        {
            let n = p.frame().z;
            let at = p.start[0] * n[0] + p.start[1] * n[1] + p.start[2] * n[2] + d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
            self.drag_through(g, at);
        } else if let Some((g, d)) = moved
            && let Some(p) = self.planes.iter_mut().find(|p| p.guid == g)
        {
            let n = p.frame().z;
            let along = d[0] * n[0] + d[1] * n[1] + d[2] * n[2];
            for (i, k) in n.iter().enumerate() {
                p.start[i] += k * along;
                p.end[i] += k * along;
            }
            // The reference lines drawn on it go with it.
            super::drag_move::carry_lines(&mut self.lines, &mut self.model_lines, g, std::array::from_fn(|i| n[i] * along));
        }
        if let Some((draft, true)) = kept
            && let Err(e) = self.family().and_then(|f| super::checked(&f))
        {
            self.put_back(draft);
            problem = Some(e);
        }
        if let Some((start, end, up)) = new_plane {
            let guid = Guid::new();
            self.planes.push(RefPlane {
                id: 0,
                guid,
                pinned: false,
                name: String::new(),
                start,
                end,
                up,
                reference: Default::default(),
                defines_origin: false,
                subcategory: None,
                level: false,
                pivot: None,
                turned: None,
            });
            self.select_only(Picked::Plane(guid));
        }
        if let Some((start, end, host)) = new_line {
            let guid = Guid::new();
            self.lines.push(RefLine { guid, start, end, host, ..Default::default() });
            self.select_only(Picked::Line(guid));
        }
        if let Some(i) = settle {
            self.settle_box(base, i);
        }
        if let Some((i, node, d)) = symbol_move {
            self.drag_symbol(i, node, d);
        }
        problem.or_else(|| self.views.status.take())
    }
}

/// The reference planes and straight reference lines that a point can snap to.
fn reference_snap_targets(f: &Family, st: &Staged, which: Which, include: impl Fn(Picked) -> bool) -> SnapTargets {
    let mut traces = Vec::new();
    let mut segments = Vec::new();
    let planes =
        f.planes.iter().cloned().chain(bimcraft_core::family::datums().into_iter().filter(|d| !f.planes.iter().any(|p| p.guid == d.guid)));
    for p in planes {
        if !include(Picked::Plane(p.guid)) {
            continue;
        }
        if let Some(t) = plane_trace(st, which, &p.frame()) {
            traces.push(t);
        }
    }
    for l in &f.lines {
        if !include(Picked::Line(l.guid)) {
            continue;
        }
        segments.push((st.to_view(which, l.start), st.to_view(which, l.end)));
    }
    SnapTargets { traces, segments, ..SnapTargets::default() }
}

/// The planes' traces and the reference lines, symbols' lines and forms' edges a Modify tool's or a drag's points snap to,
/// dropping what `avoid` names: what a drag moves must not attract its own point.
fn snap_targets(
    f: &bimcraft_core::family::Family,
    values: &std::collections::BTreeMap<String, bimcraft_core::family::Val>,
    st: &Staged,
    which: Which,
    avoid: &[Picked],
    copying: bool,
) -> SnapTargets {
    let SnapTargets { traces, mut segments, .. } = reference_snap_targets(f, st, which, |picked| !avoid.contains(&picked));
    // The symbols a plan draws: each line, arc, dot, region and text, but those moving.
    let (mut curves, mut anchors) = (Vec::new(), Vec::new());
    if let Which::Elevation(_) = which {
        // What an elevation draws of them: those on the upright planes it looks at, but for one that is moving.
        let lines = st.facing_lines.iter().filter(|(i, l)| !avoid.contains(&Picked::Symbol(*i)) && l.faces(which.back()));
        segments.extend(lines.map(|(_, l)| {
            let [a, b] = l.ends.map(|p| st.to_view(which, p));
            (a, b)
        }));
    }
    if which == Which::Plan
        && let Ok(shapes) = f.snap_shapes(values)
    {
        for (i, shape) in shapes {
            if i.is_some_and(|i| avoid.contains(&Picked::Symbol(i))) {
                continue;
            }
            match shape {
                bimcraft_core::family::SnapShape::Curve(c) => curves.push(c),
                bimcraft_core::family::SnapShape::Anchor(p) => anchors.push(p),
            }
        }
    }
    let drawn = f.model_lines.iter().filter(|l| !avoid.contains(&Picked::ModelLine(l.guid)) && st.sees_model_line(which, l));
    segments.extend(drawn.map(|l| (st.to_view(which, l.start), st.to_view(which, l.end))));
    for i in 0..f.forms.len() {
        if avoid.contains(&Picked::Form(i)) {
            continue;
        }
        // The copy preview inserts new forms between the originals. Its displayed indices
        // no longer refer to the family as it was when the drag began.
        if copying {
            segments.extend(fv::draft_outline_edges(f, values, st, which, fv::Part::Form(i)));
        } else {
            segments.extend(fv::outline_edges(f, values, st, which, i));
        }
    }
    segments.extend(super::truss::sample_segments(f, values));
    // A title block's paper and drawing area: their edges and corners.
    segments.extend(f.outlines(values).into_iter().flat_map(|(c, _)| rectangle(c).windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()));
    SnapTargets { traces, segments, curves, anchors }
}

impl FamilyEditor {
    /// Where a point of view `which` lands: on the family's planes, reference lines, symbols and forms, the same snaps the
    /// project has; `avoid` names what is moving and lends nothing, `from` are the points picked so far, `square` keeps a step
    /// from the last of them. A copy in hand snaps by the family as it began: the draft holds the copy, which would catch it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn snap_in_view(&self, st: &Staged, which: Which, view: &View, q: P2, from: &[P2], square: bool, avoid: &[Picked]) -> P2 {
        let copy = self.views.moving.as_ref().filter(|d| d.copy);
        let Ok(f) = copy.map_or_else(|| self.family(), |d| d.began.clone()) else { return q };
        let values = self.values();
        // Shift keeps the drag square from where it began; a snap off the axis would break that, so it is not asked for.
        if square && let Some(base) = from.last().copied() {
            return bimcraft_core::geom::micron(bimcraft_core::snap::orthogonal_step(base, q).0);
        }
        let targets = snap_targets(&f, &values, st, which, avoid, copy.is_some());
        let reach =
            bimcraft_core::snap::Reach { point: crate::canvas::SNAP / view.scale, line: f64::from(crate::canvas::PICK) / view.scale };
        // No passive angle step from the press: a drag follows the hand, and 15° steps made a vector of its own. A
        // perpendicular override takes the press as its origin.
        let snaps = self.active_snaps();
        let perpendicular = if self.snap_once.is_some() && snaps.perpendicular { from } else { &[] };
        let found = targets.find(q, reach, perpendicular, false, &snaps);
        // A family's free point is the pointer's (or the Snaps dialog's step), not the project's 10 mm, on a micron; on the
        // guides of the points a rest marked and of `from`.
        let found = family_found(found, q, self.snap_to_coordinates.then_some(self.snap_step));
        let tolerance = f64::from(snaps.alignment_tolerance) / view.scale.max(1e-9);
        self.views.rest.guided(found, q, from, tolerance, &snaps).0.at
    }

    /// What `q` snaps to in view `which` (as `snap_in_view`, `avoid` lending nothing), when it is something: for its mark.
    pub(super) fn found_in_view(&self, st: &Staged, which: Which, view: &View, q: P2, from: &[P2], avoid: &[Picked]) -> Option<GripSnap> {
        let f = self.family().ok()?;
        let reach =
            bimcraft_core::snap::Reach { point: crate::canvas::SNAP / view.scale, line: f64::from(crate::canvas::PICK) / view.scale };
        let snaps = self.active_snaps();
        let found = snap_targets(&f, &self.values(), st, which, avoid, false).find(q, reach, &[], false, &snaps);
        let found = family_found(found, q, self.snap_to_coordinates.then_some(self.snap_step));
        let tolerance = f64::from(snaps.alignment_tolerance) / view.scale.max(1e-9);
        let (found, guides) = self.views.rest.guided(found, q, from, tolerance, &snaps);
        (found.kind != bimcraft_core::snap::Kind::Free || !guides.is_empty()).then_some((found, guides))
    }

    /// How close view `which` is, by the wheel over it, about the point under the pointer as in the project's views, and where,
    /// moved by the middle button. `view` is how it is drawn now.
    pub(super) fn zoom_and_pan(&mut self, ui: &Ui, response: &egui::Response, which: Which, view: View) {
        let mut frame = self.views.frames.get(&which).copied().unwrap_or((1.0, (0.0, 0.0)));
        let before = frame;
        let mut slid = egui::Vec2::ZERO;
        if response.hovered() {
            crate::scrolling::over(ui.ctx());
            let scroll;
            (slid, scroll) = crate::scrolling::read(ui);
            let factor = f64::from(scroll * 0.003).exp() * f64::from(ui.input(|i| i.zoom_delta()));
            if factor.is_finite() && factor != 1.0 {
                frame.0 = (frame.0 * factor).clamp(0.05, 50.0);
                // The view's middle moves by what keeps the point under the pointer where it is. The drawing is the pane's size only
                // up to a cap, so its middle is asked of the view, not of the pane.
                if let (Some(p), Some(pane)) = (response.hover_pos(), self.views.pane) {
                    let q = view.mm((p.x - pane.min.x, p.y - pane.min.y));
                    let k = 1.0 - before.0 / frame.0;
                    frame.1 = (frame.1.0 + (q.0 - view.cx) * k, frame.1.1 + (q.1 - view.cy) * k);
                }
            }
        }
        let dragged = if response.dragged_by(PointerButton::Middle) { response.drag_delta() } else { egui::Vec2::ZERO };
        let d = dragged + slid;
        if d != egui::Vec2::ZERO {
            frame.1 = (frame.1.0 - f64::from(d.x) / view.scale, frame.1.1 + f64::from(d.y) / view.scale);
        }
        if frame != before {
            self.views.frames.insert(which, frame);
        }
    }

    /// The work plane {3D} shows, while Work Plane > Show is on in a family that isn't adaptive, or a Modify tool is in hand
    /// there, whose clicks land on it: its frame.
    pub(crate) fn shown_work_plane_3d(&self) -> Option<bimcraft_core::family::Frame> {
        let tooling = self.views.shown.is_none() && self.views.modify.is_some() && !self.sketching();
        if self.adaptive.is_some() || !(self.views.show_work_plane || tooling) {
            return None;
        }
        self.plane_set().frame(&self.views.work_plane()).ok()
    }
}

/// Work Plane > Show in the family's {3D}: plane `f` as a mark over its picture, as the project's 3D view lays out its work plane
/// (`workplane::patch`) over what the family takes up (`extents`) and [`WORK_PLANE_MARGIN`] round, tinted as the plans tint it,
/// with a grid through the family's origin about 5 to 20 lines across (`workplane::grid_step`) and its outline; depth tested,
/// so a form in front of it hides it.
pub(crate) fn work_plane_mark(f: &bimcraft_core::family::Frame, extents: ([f64; 3], [f64; 3])) -> Option<bimcraft_core::view3d::PlaneMark> {
    let plane = bimcraft_core::workplane::Frame { origin: f.origin, normal: f.z };
    let p = crate::workplane::patch(plane, extents, WORK_PLANE_MARGIN, [0.0; 3])?;
    let step = bimcraft_core::workplane::grid_step((p.hi.0 - p.lo.0).max(p.hi.1 - p.lo.1));
    Some(crate::workplane::plane_mark(p, step))
}

/// The solids `on` selects to draw as a separate component. Every active cutter keeps its original form and position.
/// A door or window's separate component uses a generic family with the wall thickness as a parameter.
fn apart_family(
    f: &Family,
    values: &BTreeMap<String, bimcraft_core::family::Val>,
    salt: u64,
    on: impl Fn(usize) -> bool,
) -> Result<Option<Family>, String> {
    if !f.forms.iter().enumerate().any(|(i, form)| !form.void && on(i)) {
        return Ok(None);
    }
    let mut g = f.clone();
    if g.category.hosted() {
        super::lit3d::generic(&mut g, values)?;
    }
    // The family draws the symbols and nested parts. Its direct cutters still shape these host forms.
    g.symbols.clear();
    if !g.keep_nested_cutters() {
        g.nested_instances.clear();
    }
    g.prune_groups();
    // Rekey before applying the scratch flags, which are excluded from serialization.
    super::lit3d::rekey(&mut g, salt);
    for (i, form) in g.forms.iter_mut().enumerate().filter(|(_, form)| !form.void) {
        form.cutting_only = !on(i);
        if !form.cutting_only {
            form.visibility = None;
        }
    }
    Ok(Some(g))
}

/// What the ghost family is called beside the family in a view's scratch model.
const GHOST: &str = "(hidden in type)";

#[cfg(test)]
#[path = "views_cutting_tests.rs"]
mod cutting_tests;

/// The lines of drawing `d` (shown from `min` on screen) as segments on screen: what a padlock keeps off.
pub(super) fn drawn_lines(d: &Drawing, min: egui::Pos2) -> Vec<[egui::Pos2; 2]> {
    let at = |p: &(f32, f32)| min + vec2(p.0, p.1);
    let mut out = Vec::new();
    for prim in &d.prims {
        if let bimcraft_core::render::Prim::Line { pts, closed, .. } = prim {
            out.extend(pts.windows(2).map(|w| [at(&w[0]), at(&w[1])]));
            if *closed && let (Some(a), Some(b)) = (pts.last(), pts.first()) {
                out.push([at(a), at(b)]);
            }
        }
    }
    out
}

/// The strokes the view's drawing draws plane `g`'s trace with, on screen: what highlights it, short of its name as the trace
/// is (none where the drawing hasn't it).
pub(super) fn plane_strokes(d: &Drawing, st: &Staged, g: Guid, min: egui::Pos2) -> Vec<[egui::Pos2; 2]> {
    let at = |p: &(f32, f32)| min + vec2(p.0, p.1);
    let mut out = Vec::new();
    for (prim, owner) in d.prims.iter().zip(&d.owners) {
        if owner.and_then(|o| st.plane_of(o)) == Some(g)
            && let bimcraft_core::render::Prim::Line { pts, .. } = prim
        {
            out.extend(pts.windows(2).map(|w| [at(&w[0]), at(&w[1])]));
        }
    }
    out
}

/// Where a plane of frame `f` crosses view `which`: its trace across the view's room, ends in the view's millimetres. None
/// for a plane the view looks straight at (or askew), which has none.
pub(super) fn plane_trace(st: &Staged, which: Which, f: &bimcraft_core::family::Frame) -> Option<(P2, P2)> {
    let eye = match which {
        Which::Plan | Which::Ceiling => [0.0, 0.0, 1.0],
        Which::Elevation(side) => {
            let l = side.looking();
            [l.0, l.1, 0.0]
        }
    };
    let n = f.z;
    if (n[0] * eye[0] + n[1] * eye[1] + n[2] * eye[2]).abs() > 1e-6 {
        return None;
    }
    // Along it, square to the way the view looks.
    let d = [n[1] * eye[2] - n[2] * eye[1], n[2] * eye[0] - n[0] * eye[2], n[0] * eye[1] - n[1] * eye[0]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len < 1e-9 {
        return None;
    }
    let reach = (0..3).map(|i| (st.room.1[i] - st.room.0[i]).abs()).fold(0.0, f64::max);
    let at = |k: f64| std::array::from_fn(|i| f.origin[i] + d[i] / len * k * reach);
    Some((st.to_view(which, at(-1.0)), st.to_view(which, at(1.0))))
}

/// Whether frame `kept` takes in the room `room` frames (the middle three quarters of its picture, as `Staged::fitted`
/// leaves a margin round it): what lets a view keep its frame while the family changes.
fn holds(kept: &View, room: &View) -> bool {
    let half = |v: &View, k: f64| (k * f64::from(v.width) / (2.0 * v.scale), k * f64::from(v.height) / (2.0 * v.scale));
    let (rw, rh) = half(room, 0.75);
    let (kw, kh) = half(kept, 1.0);
    kept.scale > 0.0
        && room.scale > 0.0
        && room.cx - rw >= kept.cx - kw - 1e-6
        && room.cx + rw <= kept.cx + kw + 1e-6
        && room.cy - rh >= kept.cy - kh - 1e-6
        && room.cy + rh <= kept.cy + kh + 1e-6
}

/// The closed outline of the rectangle of least and greatest corners `c`: five points, the first again last.
fn rectangle(c: [P2; 2]) -> [P2; 5] {
    let [P2(x0, y0), P2(x1, y1)] = c;
    [P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1), P2(x0, y0)]
}

/// The snap engine's find made a family's. The engine rounds a free point to 10 mm, and a point on an angle guide to the
/// nearest 10 mm along it: a paper millimetre grid in a family, too coarse to draw with. Here a free point is where the
/// pointer is, and a point on a guide as far along it as the pointer; with Snap to coordinates on (`step`), each is
/// rounded to the family's own step instead. A Shift-squared free point keeps the line it is held to; each lands on a micron.
pub(crate) fn family_found(found: bimcraft_core::snap::Found, q: P2, step: Option<f64>) -> bimcraft_core::snap::Found {
    use bimcraft_core::snap::Kind;
    let step = step.filter(|s| s.is_finite() && *s > 0.0);
    let round = |x: f64| step.map_or(x, |s| (x / s).round() * s);
    let ten = |x: f64| (x / 10.0).round() * 10.0;
    match (found.kind, found.guide) {
        (Kind::Free, _) => {
            // An axis the engine left at its 10 mm rounding is the pointer's; one a square step pins keeps its pin.
            let axis = |at: f64, raw: f64| if (at - ten(raw)).abs() < 1e-9 { round(raw) } else { at };
            // On a micron, as every snap of a family lands: a pixel's floating noise (630.0000627) is no length.
            let at = bimcraft_core::geom::micron(P2(axis(found.at.0, q.0), axis(found.at.1, q.1)));
            bimcraft_core::snap::Found { at, ..found }
        }
        (Kind::Angle, Some(g)) => {
            let u = P2(g.angle.to_radians().cos(), g.angle.to_radians().sin());
            let along = round((q - g.from).dot(u));
            bimcraft_core::snap::Found { at: bimcraft_core::geom::micron(g.from + u * along), ..found }
        }
        _ => found,
    }
}

#[cfg(test)]
mod snap_tests {
    use super::family_found;
    use bimcraft_core::geom::P2;
    use bimcraft_core::snap::{Found, Guide, Kind};

    fn found(kind: Kind, at: P2, guide: Option<Guide>) -> Found {
        Found { at, kind, guide, source: None, face: None }
    }

    #[test]
    fn a_familys_free_point_and_a_point_on_a_guide_are_the_pointers_not_the_projects_10_mm() {
        let q = P2(23.4, 7.2);
        // Free: the engine's 10 mm rounding undone; with the family's step, rounded to it.
        assert_eq!(family_found(found(Kind::Free, P2(20.0, 10.0), None), q, None).at, q);
        assert_eq!(family_found(found(Kind::Free, P2(20.0, 10.0), None), q, Some(5.0)).at, P2(25.0, 5.0));
        // A square step's pin is kept.
        assert_eq!(family_found(found(Kind::Free, P2(20.0, 3.0), None), q, None).at, P2(23.4, 3.0));
        // On a guide east from the origin: as far along it as the pointer, not the nearest 10 mm.
        let g = Guide { from: P2(0.0, 0.0), angle: 0.0, corner: None };
        let at = family_found(found(Kind::Angle, P2(20.0, 0.0), Some(g)), P2(23.4, 0.3), None).at;
        assert!((at.0 - 23.4).abs() < 1e-6 && at.1.abs() < 1e-6, "{at:?}");
        // A snap to something is the engine's.
        assert_eq!(family_found(found(Kind::Endpoint, P2(20.0, 10.0), None), q, None).at, P2(20.0, 10.0));
    }
}
