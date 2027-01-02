//! The plan canvas: a level's floor plan as `render::draw` lays it out (its reflected ceiling plan as
//! `render::draw_ceiling` does), panned and zoomed. Over it:
//! selection (click, Ctrl adds, Shift takes away, Tab for what's underneath, boxes), dragging,
//! the tools' points, temporary dimensions, and previews of what a click would do.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Weak};

use bimcraft_core::alignment::{AlignmentAxis, AlignmentResult};
use bimcraft_core::dims::Prefer;
use bimcraft_core::family_parts;
use bimcraft_core::geom::{self, P2, micron};
use bimcraft_core::model::{
    Clearance, Component, DEFAULT_HEIGHT, DimKind, Dimension, Element, Extrusion, Face, Floor, Id, Landing, Line, MAX_COORD, Mass, Model,
    Ramp, Reference, Roof, Section, Spot, Stair, TOL, Tag, ViewCamera, Wall,
};
use bimcraft_core::project_geometry::{self, Candidate};
use bimcraft_core::render::{self, Drawing, Prim, Rgb, View};
use bimcraft_core::snap::{self, Found, Kind, Reach, Snaps};
use bimcraft_core::view3d::shape_snap_plan;
use bimcraft_core::walls::{self, Axis};
use bimcraft_core::{floor_outline_faces, opening_of};
use egui::{
    Align, Align2, Color32, ColorImage, Event, FontId, Key, Layout, Mesh, Modifiers, Painter, PointerButton, Pos2, Rect, Response, Role,
    Sense, Shape, Stroke, StrokeKind, TextEdit, TextureHandle, TextureId, TextureOptions, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::draw;
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::pictures::{self, Pictures};
use crate::properties::number;
use crate::style::{GuideInk, GuideStyle, canvas_pal, guide_ink, lit_pal, pal};
use crate::{BimApp, JoinMode, Sheet, Status, Tool, icon_button, top_params};

/// How near the cursor an element is picked, in px.
pub(crate) const PICK: f32 = 6.0;
/// How near the cursor a click snaps to a wall's end or a point of the chain, in px.
pub(crate) const SNAP: f64 = 10.0;
/// Zoom limits, px per mm: from 1000 km to 2 cm across 1000 px.
const SCALE: (f64, f64) = (1e-6, 50.0);
/// How long a press may last and still be a click, wherever the hand went meanwhile, in seconds: a
/// click is over in a tenth of a second or so, and a drag that means to move something takes longer.
// ponytail: one number for every hand; make it a setting if it needs tuning.
const QUICK: f64 = 0.2;
/// How far a box may be dragged, px each way, and still be the click where it began, however long the press: a slow click
/// or a shaky one, which egui calls a drag once it is held past its click's time. Sketch mode's box and a family's (FE-20).
pub(crate) const STILL: f32 = 6.0;

/// Which point of the element being placed a click or an offset typed from the local origin puts where it is, as the
/// right-click menu chooses: its start, its centre (its insertion point) or its end along its own axis. A door's or a
/// window's axis is its wall's, from the wall's start; a wall takes it as its location line (exterior finish face,
/// centre line, interior finish face).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Anchor {
    Start,
    #[default]
    Centre,
    End,
}

impl Anchor {
    pub(crate) const ALL: [Anchor; 3] = [Anchor::Start, Anchor::Centre, Anchor::End];
}

pub(crate) enum FromSnap {
    /// Snap From from the menu: the next click picks the local origin.
    Reference,
    /// The local origin, as Vertex BD's, with its table (`panel`), open from the start, whose coordinates place the next point;
    /// a click places where it is, as always, or along the axes the table locks.
    Origin { base: P2, panel: Option<Box<OriginTable>> },
}

/// The local origin's table, as Vertex BD's coordinate dialog: X, Y and Z (only those in the view's plane take a value),
/// a length and an angle, and a tick on each axis that keeps the point on the ticked ones alone.
#[derive(Clone, Debug, Default)]
pub(crate) struct OriginTable {
    /// X, Y, Z, length, angle, as typed.
    pub fields: [String; 5],
    pub lock: [bool; 3],
    /// The field the next frame gives the keys to, the caret at its end.
    pub focus: Option<usize>,
    /// Its X axis turned along a wall's (Align to Wall), Y square to it to the left: none for the project's east.
    pub turned: Option<P2>,
    /// Placing a door or a window: the straight wall the pointer was last on, which way along it from the origin
    /// (1 toward its end, -1 toward its start), and how far to its left; a length typed with no angle is measured along it.
    pub wall: Option<(bimcraft_core::model::Guid, f64, f64)>,
}

impl OriginTable {
    /// The table as the origin is set: empty, the keys in X.
    pub(crate) fn open() -> OriginTable {
        OriginTable { focus: Some(0), ..OriginTable::default() }
    }

    /// Whether any axis is ticked: then only the ticked ones move.
    pub(crate) fn locked(&self) -> bool {
        self.lock.iter().any(|l| *l)
    }

    fn polar(&self) -> bool {
        !self.locked() && self.fields[3..].iter().any(|text| !text.trim().is_empty())
    }

    fn angle_only(&self) -> bool {
        self.polar() && self.fields[3].trim().is_empty()
    }

    fn bearing(&self) -> Option<P2> {
        let angle = match self.fields[4].trim().trim_end_matches('°').trim() {
            "" => 0.0,
            a => a.parse::<f64>().ok().filter(|a| a.is_finite())?,
        };
        let (sin, cos) = angle.to_radians().sin_cos();
        Some(P2(cos, sin))
    }

    /// Whether `axis` (0 X, 1 Y) takes a value: in the plan, unless another one is ticked.
    pub(crate) fn free(&self, axis: usize) -> bool {
        axis < 2 && !self.polar() && (!self.locked() || self.lock[axis])
    }

    /// The offset typed, from the origin: a length (with its angle, degrees counter-clockwise from east) while no axis is
    /// ticked, else X and Y, each blank one 0. None when nothing is typed, or what is typed reads as no length.
    pub(crate) fn offset(&self, units: bimcraft_core::units::Units) -> Option<Result<P2, ()>> {
        let typed = |i: usize| !self.fields[i].trim().is_empty();
        let polar = self.polar();
        if !(polar || (0..2).any(|i| self.free(i) && typed(i))) {
            return None;
        }
        let length = |s: &str| if s.trim().is_empty() { Some(0.0) } else { units.parse(s) };
        let by = if polar {
            // The angle is from the table's own X: the wall's, when turned.
            units.parse(&self.fields[3]).zip(self.bearing()).map(|(d, u)| u * d)
        } else {
            let axis = |i: usize| if self.free(i) { length(&self.fields[i]) } else { Some(0.0) };
            axis(0).zip(axis(1)).map(|(x, y)| P2(x, y))
        };
        let by = by.map(|b| self.world(b));
        Some(by.map(micron).filter(|b| b.0.is_finite() && b.1.is_finite() && b.0.abs() <= MAX_COORD && b.1.abs() <= MAX_COORD).ok_or(()))
    }

    /// The table's X axis in the plan: the wall's it is turned along, else east.
    pub(crate) fn x_axis(&self) -> P2 {
        self.turned.unwrap_or(P2(1.0, 0.0))
    }

    /// `local`, along the table's X and Y, in the plan's.
    fn world(&self, local: P2) -> P2 {
        let u = self.x_axis();
        u * local.0 + u.perp() * local.1
    }

    /// Where the pointer at `cursor` places from `base` along the ticked axes alone, the table's own.
    pub(crate) fn along(&self, base: P2, cursor: P2) -> P2 {
        let (d, u) = (cursor - base, self.x_axis());
        let local = P2(d.dot(u), d.dot(u.perp()));
        micron(base + self.world(P2(if self.free(0) { local.0 } else { 0.0 }, if self.free(1) { local.1 } else { 0.0 })))
    }
}

/// The directions of the straight walls at `p` on `level`, each from its start to its end, once for walls along the same
/// line: what Align to Wall turns a local origin's table along.
fn wall_axes_at(m: &Model, level: Id, p: P2) -> Vec<(Id, P2)> {
    let thickest = m.types.wall.values().map(|t| t.thickness).filter(|t| t.is_finite()).fold(0.0, f64::max);
    let mut out: Vec<(Id, P2)> = Vec::new();
    for id in m.lookup().walls_near([p.0, p.1, p.0, p.1], thickest + 1.0) {
        let Some(Element::Wall(w)) = m.elements.get(id) else { continue };
        if w.arc != 0.0 || !m.straight_at(w, level) || w.start.dist(w.end) <= TOL {
            continue;
        }
        if geom::dist_to_segment(p, w.start, w.end) <= m.thickness(w) / 2.0 + 1.0 {
            let u = (w.end - w.start).unit();
            if !out.iter().any(|(_, v)| v.cross(u).abs() < 1e-9) {
                out.push((id, u));
            }
        }
    }
    out
}
/// A level's view: px per mm and the model point at the canvas centre.
#[derive(Clone, Copy, Debug)]
struct Camera {
    scale: f64,
    cx: f64,
    cy: f64,
}

mod dimension_drag;
mod dimension_number;
mod witness;

use dimension_drag::{Grip, same_line, witness_grip_at};

/// A drag of one selected camera's mark: a node grip or the line between eye and target. `base` is the snapped press
/// point of a line drag; `to` is the last valid camera the drag would leave.
#[derive(Clone, Copy, Debug)]
struct CameraDrag {
    id: Id,
    part: render::CameraPart,
    from: ViewCamera,
    base: P2,
    to: ViewCamera,
}

/// A drag with the primary button.
#[derive(Clone, Copy, Debug)]
enum Drag {
    /// Moving the selection, from where the press snapped.
    Move { base: P2 },
    /// Retargeting a selected dimension's witness.
    Witness { id: Id, key: Id, reference: Reference },
    /// Setting how far a selected dimension's witness line starts from what it measures.
    WitnessGap { id: Id, key: Id, reference: Reference },
    /// A selection box, from the pixel first pressed.
    Box((f32, f32)),
    /// Dragging a camera's eye grip, target grip or connecting line in plan.
    Camera(CameraDrag),
}

/// A dimension's number being dragged in plan: the dimension, which segment, the model point the drag began at, and its
/// offset from its natural place when the drag began and now (model mm in the view's plane).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DimensionTextDrag {
    pub(crate) id: Id,
    pub(crate) segment: usize,
    from: P2,
    base: P2,
    now: P2,
    /// What holds it there.
    snap: render::TextSnap,
}

/// Edit Dimension References: the dimension being edited, its references as they are being picked, and where its line goes.
#[derive(Clone, Debug)]
pub(crate) struct DimensionRefsEdit {
    pub(crate) id: Id,
    pub(crate) refs: Vec<Reference>,
    pub(crate) at: P2,
}

/// How a dimension's number is drawn: its size, and the ink of the numbers a click turns into a field.
#[derive(Clone, Copy)]
pub(crate) struct NumberInk {
    pub size: f32,
    pub color: Color32,
}

/// Geometry does not change when the pointer, selection, tool or theme changes.
/// Keep one drawing per canvas, bounded to its latest model and framing.
#[derive(Default)]
pub(crate) struct PlanCache {
    shown: Option<PlanShot>,
    /// The pictures (a scan's) of the drawing shown, on the graphics card.
    pub(crate) pictures: pictures::Loaded,
    /// Its triangles on the graphics card.
    pub(crate) retained: crate::retained::Retained,
    /// Who makes the next drawing while a view moves.
    work: PlanWork,
    /// What each room lit so far covers, of the model it was found in.
    outlines: Option<(Weak<Model>, HashMap<Id, RoomOutline>)>,
    /// What the drawing shown was drawn of, for the next of the same view after an edit to draw again only what it changed.
    kept: Kept,
    /// The drawing shown left out points of scans' indexes not read yet (`render::from_cache`), and the drawing asked of the
    /// worker to draw it whole, reading them: asked once for each.
    partial: bool,
    completing: Option<(Weak<Model>, Id, View, bool)>,
}

/// What a drawing was drawn of.
#[derive(Default)]
struct Kept(Option<render::PlanKept>);

/// What a room covers in plan, and whether it is bounded.
type RoomOutline = (Vec<P2>, bool);

/// A plan's drawing and triangles asked of a worker: what a view that moved shows next.
struct PlanJob {
    model: Arc<Model>,
    level: Id,
    view: View,
    ceiling: bool,
    /// The card's pipeline, to make the drawing's triangles for; none in the window drawn on the processor.
    pipeline: Option<Arc<crate::retained::Pipeline>>,
    look: crate::retained::Look,
    selected: Vec<Id>,
    hovered: Option<Id>,
}

struct PlanDone {
    model: Weak<Model>,
    level: Id,
    view: View,
    ceiling: bool,
    attached: usize,
    drawing: Arc<Drawing>,
    kept: render::PlanKept,
    made: Option<crate::retained::Made>,
}

fn plan_job(job: PlanJob, cancel: &crate::view_worker::Cancel) -> Option<PlanDone> {
    let PlanJob { model, level, view, ceiling, pipeline, look, selected, hovered } = job;
    let attached = attached(&model);
    // A view moved is drawn whole; what it is drawn of is kept for an edit to draw again from.
    let (drawing, kept) = render::draw_near_kept(&model, level, view, ceiling, None);
    let drawing = Arc::new(drawing);
    if cancel.cancelled() {
        return None;
    }
    let made = match &pipeline {
        Some(pipeline) => crate::retained::make(pipeline, Arc::clone(&drawing), look, &selected, hovered, &|| cancel.cancelled()),
        None => None,
    };
    if cancel.cancelled() {
        return None;
    }
    Some(PlanDone { model: Arc::downgrade(&model), level, view, ceiling, attached, drawing, kept, made })
}

/// How many of the model's scans have their index open: a drawing made before one was opened is made again.
fn attached(model: &Model) -> usize {
    model.clouds.values().filter(|c| c.indexed().is_some()).count()
}

#[derive(Default)]
struct PlanWork(Option<crate::view_worker::Latest<PlanJob, PlanDone>>);

/// A drawing shown: of which model, level, view, plan or ceiling, with how many scans' indexes open.
type PlanShot = (Weak<Model>, Id, View, bool, usize, Arc<Drawing>);

impl PlanCache {
    /// The drawing of a view at `view`: the one shown, or made now of the points of scans' indexes read already, the rest asked
    /// of a worker ([`PlanCache::complete`]).
    pub(crate) fn drawing(&mut self, model: &Arc<Model>, level: Id, view: View, ceiling: bool) -> Arc<Drawing> {
        let open = attached(model);
        if let Some((m, id, v, up, n, drawing)) = &self.shown
            && m.ptr_eq(&Arc::downgrade(model))
            && *id == level
            && *v == view
            && *up == ceiling
            && *n == open
        {
            return Arc::clone(drawing);
        }
        // Drawn again from the drawing shown where it is of the same view: what an edit changed, and what is near it. Not from one
        // that left points of scans' indexes out, or was made with other indexes open: its scans would be kept as they were.
        let from = !self.partial && self.shown.as_ref().is_some_and(|(.., n, _)| *n == open);
        let before = self.kept.0.take().filter(|_| from);
        let ((drawing, kept), missing) = render::from_cache(|| render::draw_near_kept(model, level, view, ceiling, before));
        let drawing = Arc::new(drawing);
        self.kept = Kept(Some(kept));
        self.partial = missing > 0;
        self.shown = Some((Arc::downgrade(model), level, view, ceiling, open, Arc::clone(&drawing)));
        drawing
    }

    /// Where the drawing shown of a view at `view` left out points of scans' indexes not read yet, the same drawing asked of the
    /// worker, which reads them, and shown once it comes: the cache is then warm, and the next drawings are whole at once.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn complete(
        &mut self,
        ctx: &egui::Context,
        model: &Arc<Model>,
        level: Id,
        view: View,
        ceiling: bool,
        pipeline: Option<&Arc<crate::retained::Pipeline>>,
        look: crate::retained::Look,
    ) -> Option<Arc<Drawing>> {
        if !self.partial {
            return None;
        }
        let weak = Arc::downgrade(model);
        if let Some(done) = self.work.0.as_ref().and_then(crate::view_worker::Latest::take)
            && done.model.ptr_eq(&weak)
            && (done.level, done.view, done.ceiling) == (level, view, ceiling)
        {
            self.shown = Some((done.model, level, view, ceiling, done.attached, Arc::clone(&done.drawing)));
            self.kept = Kept(Some(done.kept));
            self.completing = None;
            match done.made {
                Some(made) => self.retained.adopt(made),
                None => self.retained = Default::default(),
            }
            self.partial = false;
            ctx.request_repaint();
            return Some(done.drawing);
        }
        // Only a view that stands still: one that moves asks for its drawings anyway.
        let still = self.shown.as_ref().is_some_and(|(m, id, v, up, ..)| m.ptr_eq(&weak) && *id == level && *v == view && *up == ceiling);
        if !still {
            return None;
        }
        let asked = self.completing.as_ref().is_some_and(|(m, id, v, up)| m.ptr_eq(&weak) && *id == level && *v == view && *up == ceiling);
        let wake = ctx.clone();
        let worker = self.work.0.get_or_insert_with(|| crate::view_worker::Latest::new(plan_job, move || wake.request_repaint()));
        if !asked {
            let (selected, hovered) = self.retained.tints();
            worker.request(PlanJob {
                model: Arc::clone(model),
                level,
                view,
                ceiling,
                pipeline: pipeline.cloned(),
                look,
                selected,
                hovered,
            });
            self.completing = Some((weak, level, view, ceiling));
        }
        // A worker that fails leaves the drawing as it is, its points read on the next one.
        let _ = worker.start();
        let _ = worker.take_error();
        if worker.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        None
    }

    /// The drawing to show of a view at `view` on a card: the last whole one, while a worker makes the one for `view`, so that moving never
    /// waits for a plan. Only what the view moved over waits: another level, or an edit, is made here, and shows at once. Without a
    /// `pipeline` (the window drawn on the processor) the worker makes the drawing alone.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn moving(
        &mut self,
        ctx: &egui::Context,
        model: &Arc<Model>,
        level: Id,
        view: View,
        ceiling: bool,
        pipeline: Option<&Arc<crate::retained::Pipeline>>,
        look: crate::retained::Look,
    ) -> Arc<Drawing> {
        // Whether it was idle first: then what it finished is all there is, and nothing can come after asking.
        let idle = !self.work.0.as_ref().is_some_and(crate::view_worker::Latest::busy);
        if let Some(done) = self.work.0.as_ref().and_then(crate::view_worker::Latest::take)
            && done.model.ptr_eq(&Arc::downgrade(model))
            && (done.level, done.ceiling) == (level, ceiling)
        {
            self.shown = Some((done.model, level, done.view, ceiling, done.attached, done.drawing));
            self.kept = Kept(Some(done.kept));
            match done.made {
                Some(made) => self.retained.adopt(made),
                None => self.retained = Default::default(),
            }
            self.partial = false;
        }
        let open = attached(model);
        let Some(drawing) = self
            .shown
            .as_ref()
            .filter(|(m, id, _, up, n, _)| m.ptr_eq(&Arc::downgrade(model)) && *id == level && *up == ceiling && *n == open)
            .map(|(.., drawing)| Arc::clone(drawing))
        else {
            return self.drawing(model, level, view, ceiling);
        };
        if drawing.view == view {
            return drawing;
        }
        // One at a time, each for where the view is when it starts: a view that never stops still gets drawings.
        let wake = ctx.clone();
        let worker = self.work.0.get_or_insert_with(|| crate::view_worker::Latest::new(plan_job, move || wake.request_repaint()));
        if worker.take_error().is_some() {
            return self.drawing(model, level, view, ceiling);
        }
        if idle {
            let (selected, hovered) = self.retained.tints();
            worker.request(PlanJob {
                model: Arc::clone(model),
                level,
                view,
                ceiling,
                pipeline: pipeline.map(Arc::clone),
                look,
                selected,
                hovered,
            });
        }
        if worker.start().is_err() {
            return self.drawing(model, level, view, ceiling);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        drawing
    }

    /// Whether a worker is making the next drawing.
    pub(crate) fn busy(&self) -> bool {
        self.work.0.as_ref().is_some_and(crate::view_worker::Latest::busy)
    }

    /// The drawing shown now.
    #[cfg(test)]
    pub(crate) fn shown_drawing(&self) -> Option<Arc<Drawing>> {
        self.shown.as_ref().map(|(.., drawing)| Arc::clone(drawing))
    }

    /// What the rooms among `ids` cover, each found once for a model, however many frames it stays lit. Those not known yet are found
    /// together, as finding a level's loops is what costs, and it is the same for all its rooms.
    pub(crate) fn room_outlines(&mut self, model: &Arc<Model>, ids: &[Id]) -> &HashMap<Id, RoomOutline> {
        if !self.outlines.as_ref().is_some_and(|(m, _)| m.ptr_eq(&Arc::downgrade(model))) {
            self.outlines = Some((Arc::downgrade(model), HashMap::new()));
        }
        let known = &mut self.outlines.get_or_insert_with(Default::default).1;
        // The level's lines are found only for a room whose outline isn't kept: with a wall selected or hovered, a tower's
        // storey found them at every frame, 46 ms.
        let mut rooms = None;
        for id in ids {
            if !known.contains_key(id)
                && let Some(Element::Room(r)) = model.elements.get(*id)
            {
                let rooms = rooms.get_or_insert_with(|| bimcraft_core::rooms::Rooms::new(model));
                known.insert(*id, rooms.outline(r));
            }
        }
        known
    }

    /// Leaving the plans: nothing more is made, and what was is let go.
    pub(crate) fn suspend(&mut self) {
        self.work = PlanWork::default();
        self.kept = Kept(None);
        self.completing = None;
    }

    /// The pictures drawing `d` holds, in order, loaded once for as long as it is the one shown.
    pub(crate) fn pictures(&mut self, ctx: &egui::Context, d: &Arc<Drawing>, sent: &mut Pictures) -> Vec<TextureId> {
        self.pictures.of(ctx, d, sent)
    }
}

/// Textures for the pictures `d` holds, in the order `paint` consumes them (one per `Prim::Image`), each of the drawing's pixels
/// `k` of the screen's large. A placed picture and a schedule's photo are the project's own, `sent` once for all the views; one
/// with pixels of its own alone is loaded under the name and with the options given.
pub(crate) fn load_pictures(
    ctx: &egui::Context,
    d: &Drawing,
    (name, options): (&str, TextureOptions),
    k: f64,
    sent: &mut Pictures,
) -> Vec<TextureHandle> {
    d.prims
        .iter()
        .filter_map(|p| match p {
            // One printed without colour isn't as the views show it.
            Prim::Image { full: Some(full), .. } if full.grey => {
                pictures::side(p, k).map(|(picture, side)| ctx.load_texture(name, pictures::grey(picture, side), options))
            }
            Prim::Image { full: Some(_), .. } => pictures::side(p, k).map(|(picture, side)| sent.texture(ctx, picture, side)),
            Prim::Image { width, height, rgba, .. } => {
                let pixels = ColorImage::from_rgba_unmultiplied([*width as usize, *height as usize], rgba);
                Some(ctx.load_texture(name, pixels, options))
            }
            _ => None,
        })
        .collect()
}

/// The drawing shown, and where it lies on a canvas at a view that may have moved on from it: what's under a pixel of the canvas is
/// what the drawing shows there.
pub(crate) struct Shown {
    drawing: Arc<Drawing>,
    /// Where the drawing's own pixels go.
    pub(crate) place: Place,
    /// Its top left, from the canvas's.
    offset: Vec2,
}

impl Shown {
    pub(crate) fn new(drawing: Arc<Drawing>, view: View, origin: Pos2) -> Shown {
        let (k, offset) = if drawing.view == view {
            (1.0, Vec2::ZERO)
        } else {
            let (x, y) = view.px(drawing.view.mm((0.0, 0.0)));
            ((view.scale / drawing.view.scale) as f32, vec2(x, y))
        };
        Shown { drawing, place: Place { k, ..Place::at(origin + offset) }, offset }
    }

    /// The drawing itself, for what keeps something made of it.
    pub(crate) fn drawing(&self) -> &Arc<Drawing> {
        &self.drawing
    }

    fn own(&self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x - self.offset.x) / self.place.k, (y - self.offset.y) / self.place.k)
    }

    pub(crate) fn pick(&self, at: (f32, f32), tol: f32) -> Option<Id> {
        self.drawing.pick_all_kept(self.own(at), tol / self.place.k).first().copied()
    }

    pub(crate) fn pick_all(&self, at: (f32, f32), tol: f32) -> Vec<Id> {
        self.drawing.pick_all_kept(self.own(at), tol / self.place.k)
    }

    /// [`Shown::pick_all`] with each element's distance from the pointer, in the drawing's pixels.
    fn pick_all_ranked(&self, at: (f32, f32), tol: f32) -> Vec<(Id, f64)> {
        self.drawing.pick_all_ranked_kept(self.own(at), tol / self.place.k)
    }

    /// [`Shown::pick_all`] with what links build too: what a dimension may measure to.
    pub(crate) fn pick_all_measured(&self, at: (f32, f32), tol: f32) -> Vec<Id> {
        self.drawing.pick_all_measured_kept(self.own(at), tol / self.place.k)
    }

    fn in_box(&self, a: (f32, f32), b: (f32, f32), crossing: bool) -> Vec<Id> {
        self.drawing.in_box(self.own(a), self.own(b), crossing)
    }
}

impl std::ops::Deref for Shown {
    type Target = Drawing;
    fn deref(&self) -> &Drawing {
        &self.drawing
    }
}

/// Revision annotations sit over the model geometry, including fills that ordinarily pick first.
pub(crate) fn revision_clouds_first(model: &Model, ids: &mut [Id]) {
    ids.sort_by_key(|id| model.project_cloud(*id).is_none());
}

/// What an alignment service was built from: the level, the model's counters and address, and so the model it is for.
struct AlignmentCache {
    level: Id,
    next_id: Id,
    len: usize,
    at: usize,
    service: bimcraft_core::alignment::AlignmentGuideService,
}

struct CutCandidates {
    model: Weak<Model>,
    target: Id,
    uncut: bool,
    candidates: Arc<Vec<Candidate>>,
}

pub struct Canvas {
    pub(crate) drawing: PlanCache,
    cams: BTreeMap<Id, Camera>,
    /// How far each view is turned on screen, degrees counter-clockwise: a plan oriented to true north
    /// (`render::view_angle`); none, not turned.
    turns: BTreeMap<Id, f64>,
    /// Where the plan was last shown, in points.
    pub(crate) rect: Rect,
    /// How much of its height the cards floating over the view (its tabs at the top, its view control bar at the foot) take
    /// between them, points: a view is fitted into the rest.
    pub(crate) room: f32,
    /// The view edited on its sheet, and where it stands there: its camera is the paper's (`onsheet.rs`).
    pub(crate) framed: Option<crate::onsheet::Framed>,
    /// Whether this frame's double click was on the sheet, outside the view edited on it.
    pub(crate) left: bool,
    /// The level shown last.
    level: Option<Id>,
    /// The model point under the cursor.
    pub cursor: Option<P2>,
    /// Whether the pointer was over a view that takes Tab itself (the plan, a section or the 3D view) last frame.
    pub(crate) over_view: bool,
    /// The pointer this frame, in points on the screen, and the typed angle last seen with the base it was typed from
    /// and the pointer it was typed at: a typed angle is the direction until the pointer moves off that spot, and mirrors
    /// into its other quadrants after.
    pointer: Cell<Option<Pos2>>,
    typed_angle: RefCell<Option<(String, P2, Pos2)>>,
    /// The model point a middle-button drag holds under the cursor.
    grab: Option<P2>,
    drag: Option<Drag>,
    /// What the selection box being dragged would change, were it let go now: lit in the hover colour while it is dragged.
    pub(crate) boxed: Vec<Id>,
    /// The same of a sketch's lines, by their places in it, in a plan or the 3D view.
    #[cfg(test)]
    pub(crate) boxed_lines: RefCell<Vec<usize>>,
    box_found: Option<BoxFound>,
    /// Dragging a dimension's witness line: how many times Tab has stepped on from what the pointer alone finds.
    witness_tab: (Option<Reference>, usize),
    /// Tab was pressed in a section or an elevation with the Dimension tool, for the next of the lines under the pointer.
    pub(crate) reference_tab: bool,
    /// The dimension's witness line a click on its grip has just stepped on, and where: until the pointer leaves there, the
    /// next click steps it again, though its grip has moved from under the pointer.
    witness_click: Option<(Id, Reference, (f32, f32))>,
    /// What Tab shows for the grip of a placed dimension's witness line under the pointer, for a click to take: the
    /// dimension, what the line measures to and what it would.
    pub(crate) witness_step: Option<(Id, Reference, Reference)>,
    /// The dimension's witness line whose grip the right-click menu was opened on.
    witness_menu: Option<(Id, Reference)>,
    /// What's under the cursor, as `Drawing::pick_all` orders it, and how far Tab has gone.
    pub(crate) under: Vec<Id>,
    cycle: usize,
    /// The plan of the first Cut or Join pick, with its plan direction.
    geometry_first_in: Option<(Id, bool)>,
    cut_candidates: Option<CutCandidates>,
    /// Tab's candidates for the lines under the cursor, and the one it has come to (`chain_active`): a chain of tangent
    /// lines or a single line. Kept apart from `cycle`, which indexes `under` for the other Tab branches.
    pub(crate) chain_candidates: Vec<crate::chain::Candidate<Id>>,
    pub(crate) chain_index: usize,
    pub(crate) chain_active: bool,
    chain_view: Option<Id>,
    /// A crop region's grip being dragged: the view, and which edge (see [`grips`]); from [`ANNOTATION_EDGES`] up, its
    /// annotation crop's.
    crop_drag: Option<(Id, usize)>,
    /// A callout's boundary grip being dragged: the callout, and which edge.
    callout_drag: Option<(Id, usize)>,
    /// The callout whose mark is being dragged.
    callout_mark_drag: Option<Id>,
    /// A line-based detail item's end being dragged in a section or an elevation: the item, and whether it's its start.
    pub(crate) section_grip: Option<(Id, bool)>,
    /// A selected wall's end being dragged: the wall, and whether it's its start.
    grip: Option<(Id, bool)>,
    /// A dimension's number being dragged to a place of its own.
    pub(crate) dimension_text_drag: Option<DimensionTextDrag>,
    /// The selected wall's temporary dimensions: the references picked for them, and the grip being dragged.
    pub(crate) witnesses: witness::Witnesses,
    /// What that number snaps to, found as its drag began.
    pub(crate) dimension_text_snaps: Option<render::TextSnaps>,
    /// A part of the selected section or elevation being dragged in plan: the view, the part (its line, an end, its far
    /// clip) and the model point it was taken at.
    view_grip: Option<(Id, bimcraft_core::elevation::Part, P2)>,
    /// A selected stair's grip being dragged: the stair, and which.
    pub(crate) stair_grip: Option<(Id, bimcraft_core::stairs::Grip)>,
    /// A part of the selected stair picked on its own (a flight, a landing): the stair, and which part
    /// (`stairs::stair_parts`).
    pub(crate) stair_part: Option<(Id, usize)>,
    /// The flight or landing of the ramp selected picked on its own, by Tab or a click on it (`ramps::pieces`).
    pub(crate) ramp_part: Option<(Id, usize)>,
    /// A selected level's end being dragged in a section or an elevation: the level, and whether
    /// it's its far end.
    level_grip: Option<(Id, bool)>,
    /// A level's jog held by one of its points (`levelheads.rs`).
    pub(crate) level_jog: Option<crate::levelheads::Held>,
    /// A selected framing system's box grip being dragged: the system, and which grip (4 corners, then 4 sides).
    framing_grip: Option<(Id, usize)>,
    /// Where the primary button last went down on a view, and when.
    press: Option<(Pos2, f64)>,
    /// The primary button's release this frame: where it went down, and whether it came up within
    /// [`QUICK`] of that, so it was a click whatever the hand did between.
    lifted: Option<(Pos2, bool)>,
    /// A press on a connector's mark, till the button comes up: the run begun there is drawn by the drag (`connectors.rs`).
    pub(crate) pull: crate::connectors::Pull,
    /// The view's navigation bar as it was drawn last: a press there is its buttons'.
    pub(crate) bar: Rect,
    /// The frame (its input's time) in which a floating view was made the active one by a press or the wheel over it
    /// ([`BimApp::wake_floating`]): that press and that wheel are the view's, though its widget is a frame too new to have
    /// been hit by them.
    woke: Option<f64>,
    /// The selection a drag from an element replaced, for a drag that turns out a click.
    prior: Option<Vec<Id>>,
    /// Where in the plan each selected element was clicked, by element: a
    /// floor or ceiling the rooms have cut demarcates the room of the cell
    /// clicked, not every room of the slab. A pick with no one point of its
    /// own — a selection box, a schedule row — leaves none, and the whole
    /// division is demarcated as before.
    picked_at: BTreeMap<Id, P2>,
    /// What the last point a tool previewed snapped to this frame, if one did.
    pub(crate) found: Cell<Option<Found>>,
    /// Where the last inference badge was drawn this frame, for the live reading to keep off it.
    badge: Cell<Option<Rect>>,
    /// The marked snap references of each view (Archicad's), and the ring filling on the one under the pointer.
    pub(crate) pins: RefCell<crate::guide_refs::Pins>,
    /// The ring filling on the target under the pointer (pub(crate) for the screenshots and tests to stage a frame).
    pub(crate) dwell: Cell<Option<crate::guide_refs::Dwell>>,
    /// Where the ring is drawn this frame, and how much of it: the plan is painted over the preview, so the ring
    /// waits for the pass after it.
    dwell_view: Cell<Option<(Pos2, f32)>>,
    /// Where a mark was just made, and the element it is of: until the pointer leaves that element (or moves off a place
    /// that is not one), the ring must not take the mark back.
    dwell_quiet: Cell<Option<(Option<Id>, Pos2)>>,
    /// The wall face `Tab` chose under the pointer: the snap and the ring take that line while the pointer stays on that
    /// wall, even at its ends, where an end would otherwise win.
    pub(crate) wall_face: Option<(Id, Face)>,
    /// The elements the plan's picking found under the pointer this frame: what `Q` may mark.
    pub(crate) under_cursor: Vec<Id>,
    /// The wall face or centre line the chain started on: its direction and its collinear extension are passive guides.
    pub(crate) start_edge: Option<bimcraft_core::alignment::GuideSource>,
    /// The frame's time, for the dwell.
    pub(crate) now: Cell<f64>,
    /// The guide the last frame held, so leaving it takes 12 px, not 8.
    last_align: Cell<Option<AlignmentAxis>>,
    /// The tool and view the pins belong to: a change clears them.
    pin_tool: Option<std::mem::Discriminant<Tool>>,
    pin_view: Option<Id>,
    /// The cached alignment service (see [`AlignmentCache`]). A command gives the
    /// session a model of its own to change while the history keeps the one before, so a moved element, an undo and a redo
    /// change the address though they change neither count. shortcut: an address freed and taken again by a model of the same
    /// counts would hold stale guides until the next command; a revision counter on the model would close that.
    alignment_cache: RefCell<Option<AlignmentCache>>,
}

impl Default for Canvas {
    fn default() -> Canvas {
        Canvas {
            drawing: PlanCache::default(),
            cams: BTreeMap::new(),
            turns: BTreeMap::new(),
            rect: Rect::ZERO,
            room: 0.0,
            framed: None,
            left: false,
            level: None,
            cursor: None,
            over_view: false,
            pointer: Cell::new(None),
            typed_angle: RefCell::new(None),
            grab: None,
            drag: None,
            boxed: Vec::new(),
            #[cfg(test)]
            boxed_lines: RefCell::new(Vec::new()),
            box_found: None,
            witness_tab: (None, 0),
            reference_tab: false,
            witness_click: None,
            witness_step: None,
            witness_menu: None,
            under: Vec::new(),
            cycle: 0,
            geometry_first_in: None,
            cut_candidates: None,
            chain_candidates: Vec::new(),
            chain_index: 0,
            chain_active: false,
            chain_view: None,
            crop_drag: None,
            callout_drag: None,
            section_grip: None,
            callout_mark_drag: None,
            grip: None,
            dimension_text_drag: None,
            witnesses: witness::Witnesses::default(),
            dimension_text_snaps: None,
            view_grip: None,
            stair_grip: None,
            stair_part: None,
            ramp_part: None,
            level_grip: None,
            level_jog: None,
            framing_grip: None,
            press: None,
            lifted: None,
            pull: crate::connectors::Pull::default(),
            bar: Rect::NOTHING,
            woke: None,
            prior: None,
            picked_at: BTreeMap::new(),
            found: Cell::new(None),
            badge: Cell::new(None),
            pins: RefCell::new(crate::guide_refs::Pins::default()),
            dwell: Cell::new(None),
            dwell_view: Cell::new(None),
            dwell_quiet: Cell::new(None),
            wall_face: None,
            under_cursor: Vec::new(),
            start_edge: None,
            now: Cell::new(0.0),
            last_align: Cell::new(None),
            pin_tool: None,
            pin_view: None,
            alignment_cache: RefCell::new(None),
        }
    }
}

impl Canvas {
    /// The marks, the face `Tab` chose and the held guide belong to the command being drawn: clearing them together
    /// keeps a stale hysteresis or dwell from surviving a finish, an undo or an Escape.
    pub(crate) fn guides_reset(&mut self) {
        self.pins.borrow_mut().clear();
        self.start_edge = None;
        self.wall_face = None;
        self.last_align.set(None);
        self.dwell.set(None);
    }

    /// The lines Tab is lighting: the candidate's chain, or none when Tab has not chosen one.
    pub(crate) fn chain_members(&self) -> Vec<Id> {
        if !self.chain_active {
            return Vec::new();
        }
        self.chain_candidates.get(self.chain_index).map(|c| c.members()).unwrap_or_default()
    }

    /// The one element under the pointer when Tab has no chain: what an ordinary click or Enter takes.
    pub(crate) fn hover_candidate(&self) -> Option<Id> {
        self.under.get(self.cycle % self.under.len().max(1)).copied()
    }

    /// The line Tab's candidate hangs from: what the plan lights as hovered, the chain's other lines being lit too.
    pub(crate) fn chain_seed(&self) -> Option<Id> {
        if !self.chain_active {
            return None;
        }
        self.chain_candidates.get(self.chain_index).map(|c| c.seed())
    }

    /// Whether the chain Tab lit was cut at [`bimcraft_core::chain::CHAIN_MAX`].
    pub(crate) fn chain_truncated(&self) -> bool {
        self.chain_active && self.chain_candidates.get(self.chain_index).is_some_and(|c| c.truncated())
    }

    /// Let the chain go, saying whether one was lit: Escape and a click do this without touching the selection.
    pub(crate) fn chain_clear(&mut self) -> bool {
        let was = self.chain_active || !self.chain_candidates.is_empty();
        self.chain_candidates.clear();
        self.chain_index = 0;
        self.chain_active = false;
        self.chain_view = None;
        was
    }

    /// The first Tab lights the first candidate; each after it steps on, Shift back.
    pub(crate) fn chain_start(&mut self, candidates: Vec<crate::chain::Candidate<Id>>, view: Id, shift: bool) {
        self.chain_view = Some(view);
        self.chain_candidates = candidates;
        self.chain_index = if shift { self.chain_candidates.len().saturating_sub(1) } else { 0 };
        self.chain_active = !self.chain_candidates.is_empty();
    }

    /// Whether stepping the active chain would return to the start of its list.
    pub(crate) fn chain_wraps(&self, reverse: bool) -> bool {
        self.chain_active && if reverse { self.chain_index == 0 } else { self.chain_index + 1 == self.chain_candidates.len() }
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

    /// A pointer that left the chain, or the view, lets it go; one that moved along the same chain keeps it.
    fn chain_track(&mut self, under: &[Id], view: Id) {
        if !self.chain_active {
            return;
        }
        let members = self.chain_members();
        let kept = self.chain_view == Some(view) && under.iter().any(|id| members.contains(id));
        if !kept {
            self.chain_clear();
        }
    }

    /// The typed angle's place is forgotten: the same number typed again later is the direction until its own pointer is
    /// swept, not one from the last session's.
    pub(crate) fn forget_typed_angle(&self) {
        self.typed_angle.borrow_mut().take();
    }

    /// View `level` (a plan's key, a section or an elevation) as it was last shown: its zoom, its middle and its size.
    pub(crate) fn view(&self, level: Id) -> Option<View> {
        // A view edited on its sheet is seen as its paper is.
        if let Some(f) = self.framed.filter(|f| f.inner == level) {
            return Some(f.seen(self.view(f.paper)?));
        }
        let c = self.cams.get(&level)?;
        Some(View {
            angle: self.turns.get(&level).copied().unwrap_or(0.0),
            scale: c.scale,
            cx: c.cx,
            cy: c.cy,
            width: self.rect.width().max(1.0) as u32,
            height: self.rect.height().max(1.0) as u32,
        })
    }

    /// What of `rect` a view's own drawing takes: all of it, or, of a view edited on its sheet, what its frame takes.
    pub(crate) fn clip(&self, rect: Rect) -> Rect {
        let Some(on) = self.framed.and_then(|f| Some(f.on_screen(self.view(f.paper)?, rect))) else { return rect };
        let clip = on.intersect(rect);
        if clip.is_positive() { clip } else { Rect::from_min_size(rect.min, Vec2::ZERO) }
    }

    /// Shows view `level` with its middle at `cx`, `cy` and `scale` pixels a millimetre: following someone in Co-Work.
    pub(crate) fn set_view(&mut self, level: Id, cx: f64, cy: f64, scale: f64) {
        self.cams.insert(level, Camera { scale, cx, cy });
    }

    /// Where model point `p` shows on screen.
    pub fn screen(&self, p: P2) -> Pos2 {
        match self.level.and_then(|l| self.view(l)) {
            Some(v) => self.rect.min + Vec2::from(v.px(p)),
            None => self.rect.center(),
        }
    }

    /// Whether the cursor was over the plan last frame.
    pub fn hovering(&self) -> bool {
        self.cursor.is_some() || self.over_view
    }

    /// Cancels an unfinished camera drag without running a command, and drops the press so its release is no click.
    pub(crate) fn cancel_camera_drag(&mut self) -> bool {
        if matches!(self.drag, Some(Drag::Camera(_))) {
            self.drag = None;
            self.press = None;
            self.prior = None;
            true
        } else {
            false
        }
    }

    /// Whether a camera drag is in hand this frame.
    #[cfg(test)]
    pub(crate) fn dragging_camera(&self) -> bool {
        matches!(self.drag, Some(Drag::Camera(_)))
    }

    /// The camera a camera drag previews now, if one is dragged.
    #[cfg(test)]
    pub(crate) fn camera_drag_preview(&self) -> Option<ViewCamera> {
        match self.drag {
            Some(Drag::Camera(drag)) => Some(drag.to),
            _ => None,
        }
    }

    /// Whether a drag is moving something or drawing a box.
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The model point the selection was taken by, while it is being dragged to move it.
    pub(crate) fn moving_from(&self) -> Option<P2> {
        match self.drag {
            Some(Drag::Move { base, .. }) => Some(base),
            _ => None,
        }
    }

    /// Where the primary button went down, if it came up this frame within [`QUICK`] of that: a
    /// click, whatever the hand did between, and no drag it began is to be finished.
    pub(crate) fn quick_press(&self) -> Option<Pos2> {
        self.lifted.filter(|(_, quick)| *quick).map(|(at, _)| at)
    }

    /// A copy for a view drawn as it is, not the active one: its cameras, and nothing a hand is doing (a press, a
    /// release, a drag, a grip), which is the active view's. Its drawing is its pane's (`panes.rs`).
    pub(crate) fn at_rest(&self) -> Canvas {
        Canvas {
            cams: self.cams.clone(),
            turns: self.turns.clone(),
            rect: self.rect,
            room: self.room,
            level: self.level,
            under: self.under.clone(),
            picked_at: self.picked_at.clone(),
            ..Canvas::default()
        }
    }

    /// Keeps where the views drawn through `other`, a copy [`Canvas::at_rest`], were fitted: a view shown for the first time beside the
    /// active one is fitted once, not at every frame, which would ask a section's worker for its picture again each time.
    pub(crate) fn keep_fitted(&mut self, other: Canvas) {
        for (id, cam) in other.cams {
            // The active view's own is fitted to its own size.
            if Some(id) != self.level {
                self.cams.entry(id).or_insert(cam);
            }
        }
    }

    /// Whether the primary button is down and has been longer than a click takes: a box dragged with it is a box, and lights
    /// what it takes. Asks for the frame when that comes true, should the hand rest meanwhile.
    pub(crate) fn holds(&self, ui: &Ui) -> bool {
        let (down, now) = ui.input(|i| (i.pointer.primary_down(), i.time));
        let left = self.press.map_or(0.0, |(_, at)| at + QUICK - now);
        if down && left > 0.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        down && left <= 0.0
    }

    /// What a selection box between `corners` takes of what is `shown` (its drawing, and its model or
    /// picture): `find` asks, only when one of these is not the last frame's.
    fn box_finds(&mut self, corners: [(f32, f32); 2], shown: BoxShown, find: impl FnOnce() -> Vec<Id>) -> Vec<Id> {
        match &self.box_found {
            Some((c, s, found)) if *c == corners && *s == shown => found.clone(),
            _ => {
                let found = find();
                self.box_found = Some((corners, shown, found.clone()));
                found
            }
        }
    }

    /// Whether the primary button came up quickly this frame ([`Canvas::quick_press`]).
    pub(crate) fn quick(&self) -> bool {
        self.quick_press().is_some()
    }

    /// Note this frame's primary press or release over a view's `response`: where it went down and
    /// when, and on a release, whether it came up within [`QUICK`].
    pub(crate) fn track(&mut self, ui: &Ui, response: &Response) {
        self.over_view = response.hovered();
        // A press on the navigation bar's buttons is theirs. egui gives the view under them the drag, and so the press.
        let bar = std::mem::replace(&mut self.bar, Rect::NOTHING);
        let (pressed, released, now) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_released(), i.time));
        if pressed && response.is_pointer_button_down_on() {
            self.press = ui.input(|i| i.pointer.press_origin()).map(|at| (at, now));
        } else if pressed && self.woken(ui) {
            // A press and its release in one frame leave egui no origin: where the pointer pressed is.
            self.press = ui.input(|i| i.pointer.press_origin().or_else(|| i.pointer.interact_pos())).map(|at| (at, now));
        }
        self.press = self.press.filter(|(at, _)| !bar.contains(*at));
        if !released && !ui.input(|i| i.pointer.primary_down()) {
            self.pull = crate::connectors::Pull::default();
        }
        self.lifted = if released { self.press.take().map(|(at, began)| (at, now - began <= QUICK)) } else { None };
    }

    /// A floating view was made the active one this frame by the hand over it: what it did there is the view's.
    pub(crate) fn wake(&mut self, ui: &Ui) {
        self.woke = Some(ui.input(|i| i.time));
    }

    /// Whether this frame is the one a floating view was made the active one in, by a press or the wheel over it.
    pub(crate) fn woken(&self, ui: &Ui) -> bool {
        self.woke.is_some_and(|t| t == ui.input(|i| i.time))
    }

    /// Show the rectangle `lo` to `hi` (mm) of view `level`, with room round it, zoomed no closer than a 2 m square fills it.
    pub fn show(&mut self, level: Id, lo: P2, hi: P2) {
        let (w, h) = if self.rect.width() > 1.0 { (f64::from(self.rect.width()), f64::from(self.rect.height())) } else { (800.0, 600.0) };
        let (dx, dy) = ((hi.0 - lo.0).max(2000.0), (hi.1 - lo.1).max(2000.0));
        let scale = (0.7 * (w / dx).min(h / dy)).clamp(SCALE.0, SCALE.1);
        let (cx, cy) = ((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0);
        if scale.is_finite() && cx.is_finite() && cy.is_finite() {
            if self.framed.is_some_and(|f| f.inner == level) {
                self.hold(level, P2(cx, cy), self.rect.size() / 2.0, scale);
                return;
            }
            self.cams.insert(level, Camera { scale, cx: cx.clamp(-MAX_COORD, MAX_COORD), cy: cy.clamp(-MAX_COORD, MAX_COORD) });
        }
    }

    /// [`Canvas::show`], with `lo` to `hi` in the part `free` of the canvas, the rest of it under a window.
    pub(crate) fn show_in(&mut self, level: Id, lo: P2, hi: P2, free: Rect) {
        if free.width() < 1.0 || free.height() < 1.0 {
            return self.show(level, lo, hi);
        }
        let whole = std::mem::replace(&mut self.rect, free);
        self.show(level, lo, hi);
        self.rect = whole;
        if let Some(cam) = self.cams.get_mut(&level) {
            let off = whole.center() - free.center();
            cam.cx = (cam.cx + f64::from(off.x) / cam.scale).clamp(-MAX_COORD, MAX_COORD);
            cam.cy = (cam.cy - f64::from(off.y) / cam.scale).clamp(-MAX_COORD, MAX_COORD);
        }
    }

    #[cfg(test)]
    pub(crate) fn current_view(&self, id: Id) -> Option<View> {
        self.view(id)
    }

    /// Worker-computed initial framing, installed only if navigation has not supplied one.
    pub(crate) fn has_view(&self, id: Id) -> bool {
        self.cams.contains_key(&id) || self.framed.is_some_and(|f| f.inner == id)
    }

    pub(crate) fn fitted(&mut self, id: Id, view: View) {
        self.cams.entry(id).or_insert(Camera { scale: view.scale, cx: view.cx, cy: view.cy });
    }

    /// Show all of `level` again, the next time it's drawn: of a view edited on its sheet, the sheet.
    pub fn fit(&mut self, level: Id) {
        self.cams.remove(&self.framed.filter(|f| f.inner == level).map_or(level, |f| f.paper));
    }

    /// View `id` (a plan's level, a section or an elevation) in `rect`, fitted by `fit` the first
    /// time it shows: the wheel zooms about the cursor and the middle button pans, as two fingers on a
    /// trackpad do (`scrolling.rs`). The view, and the cursor's pixel in it while it's over it.
    pub(crate) fn navigate(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        id: Id,
        fit: impl FnOnce(u32, u32) -> View,
    ) -> Option<(View, Option<(f32, f32)>)> {
        self.track(ui, response);
        self.rect = rect;
        self.level = Some(id);
        let framed = self.framed.filter(|f| f.inner == id);
        self.cams.entry(framed.map_or(id, |f| f.paper)).or_insert_with(|| {
            // Clear of the cards floating over its top and foot, which take as much of each.
            let (w, h) = (rect.width().max(1.0) as u32, (rect.height() - self.room).max(1.0) as u32);
            let v = framed.map_or_else(|| fit(w, h), |f| f.fit(w, h));
            Camera { scale: v.scale, cx: v.cx, cy: v.cy }
        });
        let woken = self.woken(ui);
        let (slid, wheel) = crate::scrolling::read(ui);
        let (hover, pinch, middle) = ui.input(|i| {
            (
                i.pointer.hover_pos().filter(|at| response.hovered() || (woken && rect.contains(*at))),
                i.zoom_delta(),
                (i.pointer.button_pressed(PointerButton::Middle), i.pointer.button_down(PointerButton::Middle)),
            )
        });
        if let (Some(at), Some(v)) = (hover, self.view(id)) {
            crate::scrolling::over(ui.ctx());
            let at = at - rect.min;
            // A wheel notch (about 50 points) zooms by a fifth.
            let factor = (f64::from(wheel) * 0.004).exp() * f64::from(pinch);
            if (factor.is_finite() && factor != 1.0) || slid != Vec2::ZERO {
                let factor = if factor.is_finite() { factor.clamp(0.2, 5.0) } else { 1.0 };
                self.hold(id, v.mm(at.into()), at + slid, v.scale * factor);
            }
            if middle.0 {
                self.grab = Some(v.mm(at.into()));
            }
        }
        match (self.grab, ui.input(|i| i.pointer.hover_pos()), self.view(id)) {
            (Some(g), Some(at), Some(v)) if middle.1 => self.hold(id, g, at - rect.min, v.scale),
            _ => self.grab = None,
        }
        self.left = framed.is_some()
            && response.double_clicked()
            && response.interact_pointer_pos().is_some_and(|at| !self.clip(rect).contains(at));
        Some((self.view(id)?, hover.map(|p| (p.x - rect.min.x, p.y - rect.min.y))))
    }

    /// View `id` moved `dx` mm along, to keep what's on screen in place when its coordinates move
    /// under it (a section's start moving along its line).
    pub(crate) fn slide(&mut self, id: Id, dx: f64) {
        if let Some(c) = self.cams.get_mut(&id) {
            c.cx += dx;
        }
    }

    /// Model point `p` in the middle of view `id`, at the zoom it has: where the minimap is clicked or dragged to.
    pub(crate) fn centre(&mut self, id: Id, p: P2) {
        if let Some(v) = self.view(id) {
            self.hold(id, p, self.rect.size() / 2.0, v.scale);
        }
    }

    /// Zoom by `factor` about the middle of the view.
    pub(crate) fn zoom(&mut self, level: Id, factor: f64) {
        if let Some(v) = self.view(level) {
            let mid = self.rect.size() / 2.0;
            self.hold(level, v.mm(mid.into()), mid, v.scale * factor);
        }
    }

    /// How far view `id` is turned on screen, degrees counter-clockwise: what its plan's orientation says, each frame.
    pub(crate) fn turn(&mut self, id: Id, angle: f64) {
        if angle == 0.0 {
            self.turns.remove(&id);
        } else if angle.is_finite() {
            self.turns.insert(id, angle);
        }
    }

    /// Keep model point `p` at pixel `at` (canvas coordinates) with `scale` px per mm.
    fn hold(&mut self, level: Id, p: P2, at: Vec2, scale: f64) {
        if let Some(f) = self.framed.filter(|f| f.inner == level) {
            let (p, scale) = f.on_paper(p, scale);
            self.hold(f.paper, p, at, scale);
            return;
        }
        let scale = scale.clamp(SCALE.0, SCALE.1);
        // `at` from the middle, mm, turned back: the middle is `p` less that. By `View`'s whole pixels, or a fraction adds up.
        let Some((w, h)) = self.view(level).map(|v| (f64::from(v.width), f64::from(v.height))) else { return };
        let (mut dx, mut dy) = ((f64::from(at.x) - w / 2.0) / scale, -(f64::from(at.y) - h / 2.0) / scale);
        if let Some(&angle) = self.turns.get(&level) {
            let (sin, cos) = angle.to_radians().sin_cos();
            (dx, dy) = (dx * cos + dy * sin, -dx * sin + dy * cos);
        }
        let cx = (p.0 - dx).clamp(-MAX_COORD, MAX_COORD);
        let cy = (p.1 - dy).clamp(-MAX_COORD, MAX_COORD);
        if cx.is_finite() && cy.is_finite() {
            self.cams.insert(level, Camera { scale, cx, cy });
        }
    }
}

/// A drawing's colour on screen: as drawn, or in the dark theme with its lightness turned over,
/// so ink reads light on a dark ground and the grid stays blue. Its paper is the user's canvas colour when there is one.
pub(crate) fn color(c: Rgb) -> Color32 {
    if let Some(ground) = crate::style::canvas_ground().filter(|_| c == render::PAPER) {
        return ground;
    }
    color_on(c, crate::style::canvas_dark())
}

/// A sheet's paper on screen: white as it prints, or the dark canvas's ground under Dark Sheets ([`crate::style::sheets_dark`]).
/// What is drawn as a sheet (a graphic or a column schedule, a rebar detail), and a view drawn on one, stands on it.
pub(crate) fn sheet_paper() -> Color32 {
    if crate::style::sheets_dark() { color(render::PAPER) } else { Color32::WHITE }
}

/// `c` on a light canvas or a dark one, whatever the window's is.
pub(crate) fn color_on(c: Rgb, dark: bool) -> Color32 {
    if !dark {
        return Color32::from_rgb(c.0, c.1, c.2);
    }
    let (r, g, b) = (i32::from(c.0), i32::from(c.1), i32::from(c.2));
    let shift = 255 - r.max(g).max(b) - r.min(g).min(b);
    let over = |v: i32| (26 + (v + shift).clamp(0, 255) * 206 / 255) as u8;
    Color32::from_rgb(over(r), over(g), over(b))
}

/// Whether a ring turns one way all round.
fn convex(r: &[(f32, f32)]) -> bool {
    let n = r.len();
    let turns: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b, c) = (r[i], r[(i + 1) % n], r[(i + 2) % n]);
            (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0)
        })
        .filter(|t| t.abs() > 1e-3)
        .collect();
    turns.iter().all(|t| *t > 0.0) || turns.iter().all(|t| *t < 0.0)
}

pub(crate) fn pos(origin: Pos2, (x, y): (f32, f32)) -> Pos2 {
    origin + vec2(x, y)
}

/// Where a drawing's pixels go on screen: its (0, 0) at `origin`, `k` screen px a drawing px (a
/// sheet is drawn at paper density, and scaled as its view zooms). On `paper`, its colours stay
/// as drawn in either theme, unless the paper is `dark` (Dark Sheets: [`crate::style::sheets_dark`]), which takes the
/// canvas's colours as a plan does.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub origin: Pos2,
    pub k: f32,
    pub paper: bool,
    /// The paper is drawn dark, on screen: only a view the user looks at says so, never a preview of what is printed.
    pub dark: bool,
    /// What of the drawing is left out: a note being written, which its editor draws.
    pub hide: Option<Id>,
}

impl Place {
    pub(crate) fn at(origin: Pos2) -> Place {
        Place { origin, k: 1.0, paper: false, dark: false, hide: None }
    }
    /// Whether this is white paper, its colours as drawn.
    pub(crate) fn white(self) -> bool {
        self.paper && !self.dark
    }
    pub(crate) fn pos(self, (x, y): (f32, f32)) -> Pos2 {
        self.origin + vec2(x, y) * self.k
    }
}

/// How many screen pixels wide a line `width` px wide in a drawing shown `k` times its size draws: as wide as its pen
/// on the paper the view stands for, at least a pixel, so a hairline (0) is one at any zoom; with Thin Lines, one.
pub(crate) fn on_screen(width: f32, k: f32, thin: bool) -> f32 {
    if thin { 1.0 } else { (width * k).max(1.0) }
}

/// The member of framed host `hovered` at plan point `q`, within a few pixels at `scale`: its host, the host's framing and its
/// key. What the Framing Tag tool lights and tags.
fn framing_member_at(
    m: &Model,
    hovered: Option<Id>,
    q: P2,
    scale: f64,
) -> Option<(Id, std::sync::Arc<bimcraft_core::framing::Framing>, String)> {
    let id = hovered?;
    let f = bimcraft_core::framing::tags::framing(m, id)?;
    let key = bimcraft_core::framing::tags::member_at(&f, q, 8.0 / scale)?;
    Some((id, f, key))
}

/// The display list, with the selected and hovered elements in the accent colours, but for what `at` leaves out; with
/// `thin`, every line one pixel wide. Its pictures are `pictures`, in order.
pub(crate) fn paint(p: &Painter, at: Place, d: &Drawing, selected: &[Id], hovered: Option<Id>, thin: bool, pictures: &[TextureId]) {
    paint_to(
        &mut |shape| {
            p.add(shape);
        },
        p.clip_rect(),
        at,
        d,
        selected,
        hovered,
        thin,
        pictures,
    );
}

/// Whether `prim` draws nothing inside `clip`, however it is drawn: all of it, past its widest line, to one side.
fn outside(prim: &Prim, at: Place, thin: bool, clip: Rect) -> bool {
    let (mut lo, mut hi) = (Pos2::new(f32::INFINITY, f32::INFINITY), Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY));
    let mut grow = |q: &(f32, f32)| {
        let q = at.pos(*q);
        (lo, hi) = (lo.min(q), hi.max(q));
    };
    // A mitred corner reaches past its line by some widths, and the edge is feathered: more than either could ever take.
    let margin = match prim {
        Prim::Fill { rings, .. } => {
            rings.iter().flatten().for_each(&mut grow);
            4.0
        }
        Prim::Line { pts, width, .. } => {
            pts.iter().for_each(&mut grow);
            on_screen(*width, at.k, thin) * 8.0 + 4.0
        }
        // A picture's place has more to it; it is few, and drawn.
        Prim::Text { fallback, .. } => return fallback.iter().all(|p| outside(p, at, thin, clip)),
        Prim::Image { .. } => return false,
    };
    // Comparisons a number that isn't finite fails say nothing is outside.
    hi.x + margin < clip.min.x || lo.x - margin > clip.max.x || hi.y + margin < clip.min.y || lo.y - margin > clip.max.y
}

/// [`paint`], its shapes handed to `out`, those that can't reach `clip` left out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_to(
    out: &mut dyn FnMut(Shape),
    clip: Rect,
    at: Place,
    d: &Drawing,
    selected: &[Id],
    hovered: Option<Id>,
    thin: bool,
    pictures: &[TextureId],
) {
    let mut pictures = pictures.iter();
    // Looked up for each primitive: not searched through.
    let set: HashSet<Id> = selected.iter().copied().collect();
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        paint_prim(out, clip, at, (prim, *owner, *part), &set, hovered, thin, &mut pictures);
    }
}

/// One primitive of a drawing, as [`paint`] draws it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_prim(
    out: &mut dyn FnMut(Shape),
    clip: Rect,
    at: Place,
    (prim, owner, part): (&Prim, Option<Id>, render::Part),
    selected: &HashSet<Id>,
    hovered: Option<Id>,
    thin: bool,
    pictures: &mut std::slice::Iter<TextureId>,
) {
    if let Prim::Text { fallback, .. } = prim {
        for p in fallback {
            paint_prim(out, clip, at, (p, owner, part), selected, hovered, thin, pictures);
        }
        return;
    }
    let white = at.white();
    let color = |c: Rgb| if white { Color32::from_rgb(c.0, c.1, c.2) } else { color(c) };
    if owner.is_some() && owner == at.hide {
        return;
    }
    if outside(prim, at, thin, clip) {
        return;
    }
    let accent = match owner {
        // A picture keeps its colours, a tint over it lighting it (`image_frames`): lit line by line, a page would read as ink.
        _ if part == render::Part::Picture => None,
        Some(id) if selected.contains(&id) => Some((lit_pal(white).accent, lit_pal(white).select_fill)),
        Some(id) if Some(id) == hovered => Some((lit_pal(white).hover, lit_pal(white).hover_fill)),
        _ => None,
    };
    match prim {
        Prim::Text { .. } => {}
        // What a placed image or PDF fills (its letters, mostly): by the non-zero rule, every edge feathered, so a stroke thinner
        // than a pixel (a serif letter's bars at a plan's zoom) shades the pixels it crosses rather than missing them all.
        Prim::Fill { rings, color: c } if part == render::Part::Picture => {
            let fill = color(*c);
            let mut mesh = Mesh::default();
            for tri in letter(rings).iter() {
                let first = mesh.vertices.len() as u32;
                for q in tri {
                    mesh.colored_vertex(at.pos(*q), fill);
                }
                mesh.add_triangle(first, first + 1, first + 2);
            }
            feather(&mut mesh, rings, at, fill);
            out(Shape::mesh(mesh));
        }
        // Notes and compound pattern glyphs use the non-zero fill rule, preserving counters and overlapping contours.
        // Single-contour fills (including dots) keep their ordinary polygon rendering below.
        Prim::Fill { rings, color: c } if part == render::Part::Text || (part == render::Part::LinePattern && rings.len() > 1) => {
            let fill = accent.map_or(color(*c), |a| a.0);
            let mut mesh = Mesh::default();
            for tri in letter(rings).iter() {
                let first = mesh.vertices.len() as u32;
                for q in tri {
                    mesh.colored_vertex(at.pos(*q), fill);
                }
                mesh.add_triangle(first, first + 1, first + 2);
            }
            out(Shape::mesh(mesh));
            for r in rings {
                out(Shape::closed_line(r.iter().map(|q| at.pos(*q)).collect(), Stroke::new(0.5, fill)));
            }
        }
        // Ordinary fills are convex rings or independent polygons, triangulated without seams.
        Prim::Fill { rings, color: c } => {
            let c = color(*c);
            let fill = accent.map_or(Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), part.alpha()), |a| a.1);
            match rings.as_slice() {
                [r] if convex(r) => {
                    out(Shape::convex_polygon(r.iter().map(|q| at.pos(*q)).collect(), fill, Stroke::NONE));
                }
                _ => {
                    let mut mesh = Mesh::default();
                    for r in rings {
                        let ring: Vec<P2> = r.iter().map(|q| P2(f64::from(q.0), f64::from(q.1))).collect();
                        let first = mesh.vertices.len() as u32;
                        for q in r {
                            mesh.colored_vertex(at.pos(*q), fill);
                        }
                        for [a, b, c] in geom::triangulate(&ring) {
                            mesh.add_triangle(first + a as u32, first + b as u32, first + c as u32);
                        }
                    }
                    out(Shape::mesh(mesh));
                }
            }
        }
        Prim::Image { at: corner, width, height, ink, angle, full, .. } => {
            // What it shows of its texture: all of it, or the part of the project's picture that lies on it.
            let shows = match full {
                Some(full) => (full.ring(), full.part),
                None => (vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], [0.0, 0.0, 1.0, 1.0]),
            };
            if let (Some(texture), (ring, [l, t, r, b])) = (pictures.next(), shows)
                && !ring.is_empty()
            {
                // On a dark canvas a plan's picture (a scan's) is dimmed, so the ink lightened over it still reads; a sheet's
                // paper stays white (a dark one's pictures are made for it where they are loaded: `paper::textures`), and so does
                // a scan the view fills with a colour of its own, which is ink itself.
                let plain = if !at.paper && !*ink && crate::style::canvas_dark() { Color32::from_gray(120) } else { Color32::WHITE };
                let tint = accent.map_or(plain, |a| a.1);
                let (w, h) = (*width as f32, *height as f32);
                let (sin, cos) = if angle.is_finite() { angle.sin_cos() } else { (0.0, 1.0) };
                let middle = (corner.0 + w / 2.0, corner.1 + h / 2.0);
                let turn = |(x, y): (f32, f32)| {
                    let (dx, dy) = (x - middle.0, y - middle.1);
                    (middle.0 + dx * cos - dy * sin, middle.1 + dx * sin + dy * cos)
                };
                let mut mesh = Mesh { texture_id: *texture, ..Default::default() };
                for &(x, y) in &ring {
                    let uv = pos2((l + (r - l) * x) as f32, (t + (b - t) * y) as f32);
                    let (x, y) = turn((corner.0 + w * x as f32, corner.1 + h * y as f32));
                    mesh.vertices.push(egui::epaint::Vertex { pos: at.pos((x, y)), uv, color: tint });
                }
                for i in 2..ring.len() as u32 {
                    mesh.add_triangle(0, i - 1, i);
                }
                out(Shape::mesh(mesh));
            }
        }
        Prim::Line { pts, width, color: c, dash, closed } => {
            let stroke = Stroke::new(on_screen(*width, at.k, thin), accent.map_or(color(*c), |a| a.0));
            let mut pts: Vec<Pos2> = pts.iter().map(|q| at.pos(*q)).collect();
            match dash {
                Some(dash) => {
                    // A dashed ring: its closing side too.
                    if *closed {
                        pts.extend(pts.first().copied());
                    }
                    // Its on and off lengths, as big as its width is drawn.
                    let k = at.k.max(f32::EPSILON);
                    let on: Vec<f32> = dash.iter().step_by(2).map(|x| x * k).collect();
                    let off: Vec<f32> = dash.iter().skip(1).step_by(2).map(|x| x * k).collect();
                    Shape::dashed_line_with_offset(&pts, stroke, &on, &off, 0.0).into_iter().for_each(&mut *out);
                }
                None if *closed => {
                    out(Shape::closed_line(pts, stroke));
                }
                // A pattern's lines one by one: egui lays a level or upright one on whole pixels, so each is as dark as the next.
                None if part == render::Part::Pattern && pts.len() == 2 => {
                    out(Shape::line_segment([pts[0], pts[1]], stroke));
                }
                None => {
                    out(Shape::line(pts, stroke));
                }
            }
        }
    }
}

/// The lines `d`, placed `at`, has along `r` drawn again in `ink`, where they are and as thick as they show: the line itself
/// turned that colour, never too thin to see it. Whether there was one: nothing is drawn along a wall's centre line, or for a
/// point. `view` is the section or the elevation drawn; none, a plan.
#[allow(clippy::too_many_arguments)]
pub(crate) fn light(
    p: &Painter,
    m: &Model,
    view: Option<bimcraft_core::ids::Guid>,
    at: Place,
    d: &Drawing,
    r: &Reference,
    thin: bool,
    ink: Color32,
) -> bool {
    let k = at.k.max(f32::EPSILON);
    let lit = d.lit(m, view, r, at.hide, &|width| on_screen(width, k, thin) / k);
    for l in &lit {
        let (pts, stroke) = ([at.pos(l.from), at.pos(l.to)], Stroke::new((l.width * k).max(2.0), ink));
        match &l.dash {
            Some(dash) => {
                let on: Vec<f32> = dash.iter().step_by(2).map(|x| x * k).collect();
                let off: Vec<f32> = dash.iter().skip(1).step_by(2).map(|x| x * k).collect();
                p.extend(Shape::dashed_line_with_offset(&pts, stroke, &on, &off, 0.0));
            }
            // A path, which egui leaves where it is: a segment is moved onto whole pixels.
            None => _ = p.add(Shape::line(pts.to_vec(), stroke)),
        }
    }
    !lit.is_empty()
}

/// How far an edge's feather reaches each side of it, points: a pixel across in all, as egui feathers what it fills itself.
const FEATHER: f32 = 0.5;

/// Each edge of `rings` (wound for the non-zero rule, its holes the other way), as `at` places them, given a strip from
/// [`FEATHER`] inside it in `fill` to as far outside it clear: what a mesh, which egui doesn't feather, needs to shade an edge as
/// much as it covers a pixel. The fill is on the same side of every edge, the side its largest ring winds round.
fn feather(mesh: &mut Mesh, rings: &[Vec<(f32, f32)>], at: Place, fill: Color32) {
    let area = |r: &[(f32, f32)]| (0..r.len()).map(|i| r[i].0 * r[(i + 1) % r.len()].1 - r[(i + 1) % r.len()].0 * r[i].1).sum::<f32>();
    let Some(s) = rings.iter().map(|r| area(r)).max_by(|a, b| a.abs().total_cmp(&b.abs())).map(f32::signum) else { return };
    for r in rings.iter().filter(|r| r.len() >= 2) {
        for i in 0..r.len() {
            let (a, b) = (at.pos(r[i]), at.pos(r[(i + 1) % r.len()]));
            let d = b - a;
            let len = d.length();
            if len.is_nan() || len <= 1e-4 {
                continue;
            }
            // Away from the fill: the fill is to the left of an edge of a ring that winds positively.
            let away = vec2(d.y, -d.x) / len * s * FEATHER;
            let first = mesh.vertices.len() as u32;
            mesh.colored_vertex(a - away, fill);
            mesh.colored_vertex(b - away, fill);
            mesh.colored_vertex(b + away, Color32::TRANSPARENT);
            mesh.colored_vertex(a + away, Color32::TRANSPARENT);
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first, first + 2, first + 3);
        }
    }
}

type Triangles = std::sync::Arc<Vec<[(f32, f32); 3]>>;

/// The triangles that fill a letter's rings, kept for the frames that draw it again (hover, selection, the caret).
fn letter(rings: &[Vec<(f32, f32)>]) -> Triangles {
    use std::hash::{Hash, Hasher};
    thread_local! {
        static KEPT: std::cell::RefCell<std::collections::HashMap<u64, Triangles>> = Default::default();
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for r in rings {
        r.len().hash(&mut h);
        for q in r {
            (q.0.to_bits(), q.1.to_bits()).hash(&mut h);
        }
    }
    let key = h.finish();
    if let Some(t) = KEPT.with(|k| k.borrow().get(&key).cloned()) {
        return t;
    }
    let t: Triangles = std::sync::Arc::new(bimcraft_core::text::triangles(rings));
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if k.len() > 50_000 {
            k.clear();
        }
        k.insert(key, t.clone());
    });
    t
}

/// Edit Group's plan: everything washed with the paper's colour, so it reads greyed, and the primitives of `keep` drawn again
/// over the wash as they are (`selected` and `hovered` lit as ever).
#[allow(clippy::too_many_arguments)]
fn grey_outside(p: &Painter, rect: Rect, at: Place, d: &Drawing, keep: &HashSet<Id>, selected: &[Id], hovered: Option<Id>, thin: bool) {
    p.rect_filled(rect, 0.0, color(render::PAPER).gamma_multiply(GREYED));
    let set: HashSet<Id> = selected.iter().copied().collect();
    let clip = p.clip_rect();
    let mut out = |shape| {
        p.add(shape);
    };
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        // A picture (a scan's) isn't drawn again: none is a group's.
        if owner.is_some_and(|o| keep.contains(&o)) && !matches!(prim, Prim::Image { .. }) {
            paint_prim(&mut out, clip, at, (prim, *owner, *part), &set, hovered, thin, &mut [].iter());
        }
    }
}

/// The primitives of `ids` drawn again in the hover colour: a hovered group's members, which the drawing doesn't own as the group.
pub(crate) fn paint_hovered(p: &Painter, at: Place, d: &Drawing, ids: &HashSet<Id>, thin: bool) {
    if ids.is_empty() {
        return;
    }
    let clip = p.clip_rect();
    let none = HashSet::new();
    let mut out = |shape| {
        p.add(shape);
    };
    for ((prim, owner), part) in d.prims.iter().zip(&d.owners).zip(&d.parts) {
        if owner.is_some_and(|o| ids.contains(&o)) && !matches!(prim, Prim::Image { .. }) {
            paint_prim(&mut out, clip, at, (prim, *owner, *part), &none, *owner, thin, &mut [].iter());
        }
    }
}

/// How much of the paper's colour Edit Group washes the rest of a plan with: enough to read as greyed, not gone.
const GREYED: f32 = 0.72;

/// A dashed frame round the members of each group among `lit` (the first `hovered` of them hovered, the rest selected), and a
/// cross at its origin.
fn group_frames(p: &Painter, m: &Model, d: &Shown, lit: &[Id], hovered: usize) {
    for (i, id) in lit.iter().enumerate() {
        let Some(inst) = m.elements.get(*id).and_then(bimcraft_core::groups::instance) else { continue };
        let members: HashSet<Id> = bimcraft_core::groups::members(m, *id).into_iter().collect();
        let mut lo = Pos2::new(f32::INFINITY, f32::INFINITY);
        let mut hi = Pos2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut take = |q: &(f32, f32)| {
            let q = d.place.pos(*q);
            (lo, hi) = (lo.min(q), hi.max(q));
        };
        for (i, prim) in d.paint_prims() {
            let owner = d.owners.get(i).copied().flatten();
            if !owner.is_some_and(|o| members.contains(&o)) {
                continue;
            }
            match prim {
                Prim::Fill { rings, .. } => rings.iter().flatten().for_each(&mut take),
                Prim::Line { pts, .. } => pts.iter().for_each(&mut take),
                _ => {}
            }
        }
        let colour = if i < hovered { canvas_pal().hover } else { canvas_pal().accent };
        let stroke = Stroke::new(1.0, colour);
        if lo.x.is_finite() && hi.x.is_finite() {
            let r = Rect::from_min_max(lo, hi).expand(6.0);
            let ring = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            p.extend(Shape::dashed_line(&ring, stroke, 6.0, 4.0));
        }
        let o = d.place.pos(d.view.px(inst.placement.at));
        p.line_segment([o - vec2(6.0, 0.0), o + vec2(6.0, 0.0)], Stroke::new(1.5, colour));
        p.line_segment([o - vec2(0.0, 6.0), o + vec2(0.0, 6.0)], Stroke::new(1.5, colour));
    }
}

/// Light the layer of element `id` that drawing `d` fills under `cursor`: the smallest of its fills there.
pub(crate) fn light_layer(p: &Painter, d: &Drawing, place: Place, id: Id, cursor: Pos2) {
    let area = |ring: &[Pos2]| {
        let next = ring.iter().cycle().skip(1);
        ring.iter().zip(next).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f32>().abs()
    };
    let holds = |ring: &[Pos2]| {
        let ring: Vec<P2> = ring.iter().map(|q| P2(f64::from(q.x), f64::from(q.y))).collect();
        bimcraft_core::geom::contains(&ring, P2(f64::from(cursor.x), f64::from(cursor.y)))
    };
    let under = (d.paint_prims())
        .filter(|(i, _)| d.owners.get(*i).copied().flatten() == Some(id))
        .filter_map(|(_, prim)| match prim {
            Prim::Fill { rings, .. } => rings.first().map(|ring| ring.iter().map(|q| place.pos(*q)).collect::<Vec<Pos2>>()),
            _ => None,
        })
        .filter(|ring| holds(ring))
        .min_by(|a, b| area(a).total_cmp(&area(b)));
    if let Some(ring) = under {
        p.add(Shape::closed_line(ring, Stroke::new(4.0, canvas_pal().hover)));
    }
}

/// The camera view selected alone, with Modify, standing visibly on the plan of `key`: its id and camera.
fn camera_gripped_view(
    m: &Model,
    selection: &[Id],
    tool: &Tool,
    outline_pending: bool,
    sketching: bool,
    ceiling: bool,
    key: Id,
) -> Option<(Id, ViewCamera)> {
    if outline_pending || sketching || ceiling || *tool != Tool::Modify {
        return None;
    }
    let [id] = selection else { return None };
    let Some(Element::View3D(v)) = m.elements.get(*id) else { return None };
    let cam = v.camera?;
    let plan = m.plan_level(key).unwrap_or(key);
    if m.camera_level(cam.eye[2]) != Some(plan) || !bimcraft_core::graphics::Look::of(m, key).shows(*id) {
        return None;
    }
    Some((*id, cam))
}

/// Whether a camera candidate is one the model's camera check accepts: finite coordinates in range, eye and target apart.
fn camera_valid(c: &ViewCamera) -> bool {
    let ok = |p: [f64; 3]| p.iter().all(|v| v.is_finite() && v.abs() <= MAX_COORD);
    if !ok(c.eye) || !ok(c.target) {
        return false;
    }
    let d2: f64 = (0..3).map(|k| (c.eye[k] - c.target[k]).powi(2)).sum();
    d2.sqrt() > TOL
}

/// A camera's symbol as `render::camera_mark` draws it, for the window's drag preview: body, lens, dashed line to the
/// target and its name behind the eye.
#[allow(clippy::too_many_arguments)]
fn draw_camera_mark(p: &Painter, origin: Pos2, v: &View, name: &str, cam: &ViewCamera, ink: Color32, fill: Color32, line: Color32) {
    let at = |q: P2| pos(origin, v.px(q));
    let a = at(P2(cam.eye[0], cam.eye[1]));
    let b = at(P2(cam.target[0], cam.target[1]));
    if !a.x.is_finite() || !a.y.is_finite() || !b.x.is_finite() || !b.y.is_finite() {
        return;
    }
    p.extend(Shape::dashed_line(&[a, b], Stroke::new(1.5, line), 8.0, 4.0));
    let len = (b - a).length();
    let u = if len > 1e-3 { (b - a) / len } else { vec2(1.0, 0.0) };
    let n = vec2(-u.y, u.x);
    let c = a - u * 7.0;
    let body = vec![c - u * 8.0 + n * 9.0, c + u * 8.0 + n * 9.0, c + u * 8.0 - n * 9.0, c - u * 8.0 - n * 9.0];
    p.add(Shape::convex_polygon(body, fill, Stroke::new(1.0, ink)));
    let lens = c + u * 11.0;
    p.circle_filled(lens, 3.5, ink);
    let font = FontId::proportional(10.0);
    let w = p.layout_no_wrap(name.to_owned(), font.clone(), ink).size().x;
    let name_at = a - u * (14.0 + w / 2.0);
    p.text(name_at, Align2::CENTER_CENTER, name, font, ink);
}

/// A camera's eye grip (a square) and target grip (a circle), each centred exactly on its point, filled with the paper
/// colour and outlined in the accent; a hovered or held grip is filled with the accent or hover ink.
#[allow(clippy::too_many_arguments)]
fn draw_camera_grips(
    p: &Painter,
    eye: Pos2,
    target: Pos2,
    fill: Color32,
    accent: Color32,
    hover_ink: Color32,
    hover: Option<render::CameraPart>,
    held: Option<render::CameraPart>,
) {
    if eye.x.is_finite() && eye.y.is_finite() {
        let live = hover == Some(render::CameraPart::Eye) || held == Some(render::CameraPart::Eye);
        let r = Rect::from_center_size(eye, vec2(9.0, 9.0));
        p.rect_filled(r, 1.0, if live { hover_ink } else { fill });
        p.rect_stroke(r, 1.0, Stroke::new(1.5, accent), StrokeKind::Middle);
    }
    if target.x.is_finite() && target.y.is_finite() {
        let live = hover == Some(render::CameraPart::Target) || held == Some(render::CameraPart::Target);
        p.circle(target, 4.5, if live { hover_ink } else { fill }, Stroke::new(1.5, accent));
    }
}

/// The selected elements' outlines taken by `f` (on screen): where a move, a turn or a mirror
/// puts them.
pub(crate) fn ghost(p: &Painter, place: Place, d: &Drawing, selected: &[Id], f: &dyn Fn(Pos2) -> Pos2) {
    ghosts(p, place, d, selected, &[Box::new(f)]);
}

/// Most items an array's preview draws.
pub(crate) const ARRAY_GHOSTS: usize = 200;

/// `d` as the project's halftone lightens it: a preview, seen to be one.
pub(crate) fn half_toned(m: &Model, mut d: Drawing) -> Drawing {
    let toward = f32::from(m.halftone.clamp(1, 100)) / 100.0;
    let fade = |c: &mut Rgb| *c = Rgb(lighter(c.0, toward), lighter(c.1, toward), lighter(c.2, toward));
    for prim in &mut d.prims {
        match prim {
            Prim::Fill { color, .. } | Prim::Line { color, .. } => fade(color),
            Prim::Text { .. } | Prim::Image { .. } => {}
        }
    }
    d
}

/// One channel of a colour, `toward` of the way to the paper's white.
fn lighter(c: u8, toward: f32) -> u8 {
    let c = f32::from(c);
    (c + (255.0 - c) * toward).round() as u8
}

/// The selected elements' outlines taken by each of `fs` (on screen), the drawing read once: an array's items.
pub(crate) fn ghosts(p: &Painter, place: Place, d: &Drawing, selected: &[Id], fs: &[Box<dyn Fn(Pos2) -> Pos2 + '_>]) {
    let stroke = Stroke::new(1.0, pal().accent);
    let selected: HashSet<Id> = selected.iter().copied().collect();
    for (i, prim) in d.paint_prims() {
        let owner = d.owners.get(i).copied().flatten();
        if !owner.is_some_and(|id| selected.contains(&id)) {
            continue;
        }
        for f in fs {
            let at = |q: &(f32, f32)| f(place.pos(*q));
            match prim {
                Prim::Fill { rings, .. } => {
                    for r in rings {
                        p.add(Shape::closed_line(r.iter().map(at).collect(), stroke));
                    }
                }
                Prim::Line { pts, closed: true, .. } => {
                    p.add(Shape::closed_line(pts.iter().map(at).collect(), stroke));
                }
                Prim::Line { pts, .. } => {
                    p.add(Shape::line(pts.iter().map(at).collect(), stroke));
                }
                Prim::Image { .. } | Prim::Text { .. } => {}
            }
        }
    }
}

/// Most tags a drag shows each with its leader as the drop leaves it.
const TAG_GHOSTS: usize = 50;

/// Most elements a paste's preview draws one by one; past them, its box.
const PASTE_GHOSTS: usize = 400;

/// What Paste from Clipboard would put down with its middle at `at`, in the plan of frame `to`: each element drawn as the
/// clipboard's project draws it, moved there; or, for a large clipboard, the box round it.
fn paste_ghost(p: &Painter, origin: Pos2, v: &View, ps: &crate::clipboard::Pasting, to: &bimcraft_core::clipboard::Frame, at: P2) {
    let c = &ps.clip;
    let Some([lo, hi]) = c.extent_in(to) else { return };
    let delta = at - (lo + hi) * 0.5;
    let screen = |d: P2| {
        let (x, y) = v.along(d);
        vec2(x as f32, y as f32)
    };
    if c.source.ids.len() > PASTE_GHOSTS {
        let (a, b) = (pos(origin, v.px(lo + delta)), pos(origin, v.px(hi + delta)));
        p.rect_stroke(Rect::from_two_pos(a, b), 0.0, Stroke::new(1.0, pal().accent), egui::StrokeKind::Middle);
        return;
    }
    // Only what was copied: what the clipboard holds besides (the levels, a door's wall) isn't pasted.
    let pasted: Vec<Id> = c.source.ids.iter().copied().filter(|id| c.shift_of(*id, to).is_some()).collect();
    for (d, shift) in ps.drawings(*v, to).iter() {
        let by = screen(delta + *shift);
        ghost(p, Place::at(origin), d, &pasted, &|pt| pt + by);
    }
}

/// What part `r` of a family is called: its element's family and type, then the part; none for an element's own line.
fn family_part_name(m: &Model, r: &Reference) -> Option<String> {
    let (of, part, kind) = family_parts::label(m, r)?;
    let kind = match kind {
        family_parts::Kind::Plane if !part.is_empty() => return Some(format!("{of} : {}", t(&part))),
        family_parts::Kind::Plane => t("Reference plane"),
        family_parts::Kind::Side => t("side"),
        family_parts::Kind::End => t("end"),
        family_parts::Kind::Cut => t("cut edge"),
    };
    Some(if part.is_empty() { format!("{of} : {kind}") } else { format!("{of} : {}, {kind}", t(&part)) })
}

/// A short reading drawn where a tool previews, on a soft background so it stays legible over
/// what's drawn: `text` anchored at `at` as `align` says.
pub(crate) fn tag(p: &Painter, at: Pos2, align: Align2, text: impl Into<String>) {
    let galley = p.layout_no_wrap(text.into(), FontId::proportional(12.0), pal().accent);
    let rect = inside(align.anchor_size(at, galley.size()), p.clip_rect());
    p.rect_filled(rect.expand2(vec2(3.0, 1.0)), 2.0, pal().surface.gamma_multiply(0.85));
    p.galley(rect.min, galley, pal().accent);
}

/// `rect` moved inside `clip`, never cut by the view's edge: a snap's name over a point at the top is read a line lower,
/// not as half a name.
pub(crate) fn inside(rect: Rect, clip: Rect) -> Rect {
    let clip = clip.shrink(2.0);
    let dx = (clip.left() - rect.left()).max(0.0) - (rect.right() - clip.right()).max(0.0);
    let dy = (clip.top() - rect.top()).max(0.0) - (rect.bottom() - clip.bottom()).max(0.0);
    rect.translate(vec2(dx, dy))
}

/// The reading's field in hand: `text` in the accent's selection fill with white lettering, as the pill's boxed field is,
/// so the same token looks the same wherever it is read.
fn selection_box(p: &Painter, at: Pos2, align: Align2, text: &str) {
    let galley = p.layout_no_wrap(text.to_owned(), FontId::proportional(12.0), Color32::WHITE);
    let rect = align.anchor_size(at, galley.size());
    p.rect_filled(rect.expand2(vec2(4.0, 1.5)), 3.0, canvas_pal().accent);
    p.galley(rect.min, galley, Color32::WHITE);
}

/// What the guides at a point say: the one inference, or the two that cross there, so a point both
/// of them lock says which two.
pub(crate) fn alignment_tag(alignments: &[bimcraft_core::alignment::AlignmentResult]) -> String {
    match alignments {
        [] => String::new(),
        [one] => t(one.axis.name()).to_string(),
        [a, b, ..] => tf("Intersection: {}, {}", &[t(a.axis.name()), t(b.axis.name())]),
    }
}

/// A badge: `text` in a compact pill beside the glyph at `at`, in the guide ink, kept inside the
/// painter's edge and off the guide lines through the glyph (`lines`, their screen angles).
pub(crate) fn badge(p: &Painter, at: Pos2, text: impl Into<String>, ink: GuideInk, lines: &[f32]) -> Rect {
    let galley = p.layout_no_wrap(text.into(), FontId::proportional(11.5), ink.badge_text);
    let size = galley.size() + vec2(12.0, 6.0);
    let rect = badge_rect(at, size, p.clip_rect(), lines);
    let radius = rect.height() / 2.0;
    p.rect_filled(rect, radius, ink.badge);
    p.rect_stroke(rect, radius, Stroke::new(1.0, ink.badge_edge), StrokeKind::Inside);
    p.galley(rect.min + vec2(6.0, 3.0), galley, ink.badge_text);
    rect
}

/// Where a badge of `size` goes beside the glyph at `at`, inside `clip`: of the four corners round the glyph, the one
/// whose middle lies farthest from the guide lines through it (`lines`, screen angles), so a ray never runs under it.
/// Right and below when nothing runs through the glyph, and never past the view's edge.
pub(crate) fn badge_rect(at: Pos2, size: Vec2, clip: Rect, lines: &[f32]) -> Rect {
    let (gap, edge) = (12.0, 6.0);
    let corners = [vec2(gap, gap), vec2(-gap - size.x, gap), vec2(gap, -gap - size.y), vec2(-gap - size.x, -gap - size.y)];
    // How far a corner's middle is from the nearest guide line: a line runs both ways, so the angle is taken modulo a
    // half turn, and its nearer side is the distance.
    let clearance = |offset: Vec2| {
        let c = offset + size * 0.5;
        let a = c.y.atan2(c.x);
        lines.iter().fold(f32::INFINITY, |nearest, &line| {
            let d = (a - line).rem_euclid(std::f32::consts::PI);
            nearest.min(d.min(std::f32::consts::PI - d))
        })
    };
    let mut offset = vec2(gap, gap);
    let mut best = f32::NEG_INFINITY;
    for c in corners {
        let d = clearance(c);
        // Only a corner appreciably clearer than the ones before it takes the badge: a crossing at a right angle leaves
        // every corner as far, and the default (right and below) is the one to keep.
        if d > best + 0.02 {
            (offset, best) = (c, d);
        }
    }
    let x = (at.x + offset.x).clamp(clip.left() + edge, (clip.right() - edge - size.x).max(clip.left() + edge));
    let y = (at.y + offset.y).clamp(clip.top() + edge, (clip.bottom() - edge - size.y).max(clip.top() + edge));
    Rect::from_min_size(pos2(x, y), size)
}

/// What holds the point being placed: nothing, one guide (the direction it runs on the screen), or two
/// guides crossing. The cursor's own glyph says which.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Lock {
    #[default]
    Free,
    One(Vec2),
    Cross,
}

/// The glyph a refined cursor takes when guides hold the point: a crosshair with nothing on it, a dot with a tick
/// square across one guide, or a bullseye where two cross.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LockGlyph {
    Crosshair,
    Slide(Vec2),
    Bullseye,
}

/// The pointer a guide is found from, and whether `Shift` is holding a step: the two things the snap's own rounded point
/// cannot say. One value so `alignments_for` stays within clippy's argument count.
#[derive(Clone, Copy)]
struct GuideAt {
    at: P2,
    square: bool,
}

/// What the guides hold `kind` with, if they hold it: `None` leaves the point its own marker (an angle step's dot, a
/// wall's square). The lock wins over an angle step, so a point both a step and two guides hold says which guides.
pub(crate) fn lock_glyph(kind: Kind, lock: Lock, refined: bool) -> Option<LockGlyph> {
    if !refined || !matches!(kind, Kind::Free | Kind::Angle) {
        return None;
    }
    match lock {
        Lock::Cross => Some(LockGlyph::Bullseye),
        Lock::One(d) => Some(LockGlyph::Slide(d)),
        Lock::Free if kind == Kind::Free => Some(LockGlyph::Crosshair),
        Lock::Free => None,
    }
}

/// The guide ink and its screen sizes, built once a frame: the hairline, the tail past the cursor, and which look.
/// The drawing helpers take this instead of a `refined` flag and re-deriving the ink.
#[derive(Clone, Copy)]
pub(crate) struct GuideLook {
    pub(crate) ink: GuideInk,
    pub(crate) hair: f32,
    pub(crate) tail: f32,
    pub(crate) refined: bool,
}

impl GuideLook {
    pub(crate) fn of(p: &Painter, refined: bool) -> Self {
        Self { ink: guide_ink(), hair: 1.0 / p.pixels_per_point(), tail: 100.0, refined }
    }

    #[cfg(test)]
    pub(crate) fn plain(hair: f32, tail: f32, refined: bool) -> Self {
        Self { ink: guide_ink(), hair, tail, refined }
    }
}

/// The shapes the guides at a point draw: each guide's ray to the view's edge, the stronger segment from
/// its source to the point it locks, and its source's mark. `to` and `along` put a model point and a
/// model direction on the screen; `look` picks the thin ink over the dashed magenta of old.
pub(crate) fn alignment_shapes(
    alignments: &[AlignmentResult],
    to: impl Fn(P2) -> Pos2,
    along: impl Fn(P2) -> Vec2,
    look: GuideLook,
) -> Vec<Shape> {
    let ink = look.ink;
    let mut out = Vec::new();
    // A hairline is one physical pixel; on an axis it is put on the pixel grid, where it is crisp, not two pale
    // halves straddling an edge.
    let ppp = 1.0 / look.hair.max(f32::EPSILON);
    let on_grid = |v: f32| ((v * ppp).floor() + 0.5) / ppp;
    for res in alignments {
        let mut at = to(res.snapped_point);
        let mut source = to(res.reference_point);
        let d = along(res.axis.direction());
        let d = if d.length() > f32::EPSILON { d / d.length() } else { vec2(1.0, 0.0) };
        // The ray and the relation share the line, so both are put on the same grid.
        if d.x.abs() < 1e-3 {
            (at.x, source.x) = (on_grid(at.x), on_grid(at.x));
        } else if d.y.abs() < 1e-3 {
            (at.y, source.y) = (on_grid(at.y), on_grid(at.y));
        }
        if look.refined {
            // The relation itself, from the marked edge's nearest end (or the reference point) to the point it locks — but
            // only the last screen-wide stretch of it in the strong ink. A 40 m grid's source is 200 px away at 1:100, and
            // its whole length would run across the plan as if the guide were the element.
            let reach = (at - source).length();
            let near = if reach > look.tail { at + (source - at) / reach * look.tail } else { source };
            if reach > look.tail {
                // The rest of the relation fades in toward the strong end, so a long one has no hard cut where the strong
                // ink begins: a marked corner 200 px away still reads as one line from its halo to the point.
                for k in 0..3 {
                    let f0 = k as f32 / 3.0;
                    let f1 = (k + 1) as f32 / 3.0;
                    let a = source + (near - source) * f0;
                    let b = source + (near - source) * f1;
                    out.push(Shape::line_segment([a, b], Stroke::new(look.hair, ink.core.gamma_multiply(0.22 + 0.2 * k as f32))));
                }
            }
            out.push(Shape::line_segment([near, at], Stroke::new(look.hair, ink.core)));
            // A short tail past the cursor, fading: the plan stays clear of rays that run to the view's edge.
            for (i, alpha) in [0.5f32, 0.28, 0.12].into_iter().enumerate() {
                let (a, b) = (at + d * (look.tail * i as f32 / 3.0), at + d * (look.tail * (i + 1) as f32 / 3.0));
                out.push(Shape::line_segment([a, b], Stroke::new(look.hair, ink.ray.gamma_multiply(alpha))));
            }
            if !matches!(res.axis, AlignmentAxis::Inferred { .. }) {
                out.push(Shape::circle_filled(source, 2.5, ink.anchor));
                out.push(Shape::circle_stroke(source, 4.5, Stroke::new(look.hair, ink.anchor.gamma_multiply(0.45))));
            }
        } else {
            // Classic keeps its dashed look, still only beside the cursor.
            out.extend(Shape::dashed_line(&[at - d * 24.0, at + d * look.tail], Stroke::new(1.0, CLASSIC_GUIDE), 6.0, 4.0));
            // The point it comes from, marked: a borrowed direction's is the point being drawn from,
            // which already has the tool's own marker.
            if !matches!(res.axis, AlignmentAxis::Inferred { .. }) {
                out.push(Shape::rect_stroke(
                    Rect::from_center_size(source, vec2(7.0, 7.0)),
                    0.0,
                    Stroke::new(1.5, CLASSIC_ANCHOR),
                    StrokeKind::Middle,
                ));
            }
        }
    }
    out
}

/// Revit's magenta for an alignment guide, and the blue of the square that marks its source: the classic look.
pub(crate) const CLASSIC_GUIDE: Color32 = Color32::from_rgb(255, 0, 255);
pub(crate) const CLASSIC_ANCHOR: Color32 = Color32::from_rgb(0, 160, 255);

/// Where the sides of a view's annotation crop start among the edges a crop region's drag may hold.
const ANNOTATION_EDGES: usize = 4;

impl BimApp {
    /// The view's name in the bottom left corner of the canvas `rect`, over the view control bar where that floats over the corner.
    pub(crate) fn corner_name(&self, ctx: &egui::Context, p: &Painter, rect: Rect, name: &str) {
        let galley = p.layout_no_wrap(name.to_string(), FontId::proportional(12.0), pal().text);
        let at = rect.left_bottom() + vec2(12.0, -(self.bar_cover(ctx) + 8.0));
        let box_ = Align2::LEFT_BOTTOM.anchor_size(at, galley.size());
        p.rect_filled(box_.expand2(vec2(5.0, 2.0)), 3.0, pal().surface.gamma_multiply(0.85));
        p.galley(box_.min, galley, pal().text);
    }
}

/// A dimension line between the screen points `a` and `b`, held `off` px out to the side `n` of them, with a tick at each
/// end as a temporary dimension has; where its number goes.
pub(crate) fn dimension_line(p: &Painter, a: Pos2, b: Pos2, n: Vec2, off: f32) -> Pos2 {
    let (along, stroke) = (b - a, Stroke::new(1.0, pal().accent));
    let u = along / along.length().max(f32::EPSILON);
    p.line_segment([a + n * off, b + n * off], stroke);
    for e in [a, b] {
        p.line_segment([e + n * (off - 10.0).max(2.0), e + n * (off + 4.0)], stroke);
        p.line_segment([e + n * off - (u + n) * 3.0, e + n * off + (u + n) * 3.0], stroke);
    }
    a + along / 2.0 + n * (off + 11.0)
}

/// A padlock at `at` in `ink`: locked, its body filled and its shackle shut; open, its body hollow and its shackle swung up and
/// out about the foot it keeps on the body, so it can't be read as locked.
pub(crate) fn padlock(p: &Painter, at: Pos2, locked: bool, ink: Color32) {
    padlock_on(p, at, locked, ink, canvas_pal().surface);
}

/// [`padlock`] on `ground`, which fills an open one's body.
pub(crate) fn padlock_on(p: &Painter, at: Pos2, locked: bool, ink: Color32, ground: Color32) {
    padlock_sized(p, at, locked, ink, ground, 1.0);
}

/// [`padlock_on`] at `s` times its size, 10 px wide at 1.
fn padlock_sized(p: &Painter, at: Pos2, locked: bool, ink: Color32, ground: Color32, s: f32) {
    let body = Rect::from_center_size(at + vec2(0.0, 3.0 * s), vec2(10.0 * s, 8.0 * s));
    p.rect_filled(body, 1.5 * s, if locked { ink } else { ground });
    p.rect_stroke(body, 1.5 * s, Stroke::new(1.5, ink), StrokeKind::Middle);
    let top = body.top();
    let mut shackle: Vec<Pos2> = (0..=8)
        .map(|k| {
            let t = std::f32::consts::PI * k as f32 / 8.0;
            pos2(body.center().x - 3.0 * s * t.cos(), top - 4.0 * s * t.sin())
        })
        .collect();
    if !locked {
        // An open shackle, swung up and out about the foot it keeps on the body: clearly not shut.
        let pivot = pos2(body.center().x - 3.0 * s, top);
        let turn = -0.7_f32;
        for pt in &mut shackle {
            let d = *pt - pivot;
            *pt = pivot + vec2(d.x * turn.cos() - d.y * turn.sin(), d.x * turn.sin() + d.y * turn.cos());
        }
    }
    p.add(Shape::line(shackle, Stroke::new(1.5, ink)));
}

/// A button of the local origin's table that picks which point of what is placed lands where it goes: a bar for the
/// element, and a mark at its start, its middle or its end; lit while it is the one in force.
fn anchor_button(ui: &mut Ui, anchor: Anchor, on: bool) -> Response {
    let label = match anchor {
        Anchor::Start => bimcraft_i18n::msg!("Place by Start"),
        Anchor::Centre => bimcraft_i18n::msg!("Place by Centre"),
        Anchor::End => bimcraft_i18n::msg!("Place by End"),
    };
    let r = ui.add(egui::Button::new("").min_size(vec2(30.0, 22.0)).selected(on)).on_hover_text(t(label));
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, t(label)));
    let ink = if on { pal().accent } else { pal().text };
    let rect = r.rect.shrink2(vec2(6.0, 7.0));
    ui.painter().rect_stroke(rect, 1.0, Stroke::new(1.2, ink), StrokeKind::Middle);
    let x = match anchor {
        Anchor::Start => rect.left(),
        Anchor::Centre => rect.center().x,
        Anchor::End => rect.right(),
    };
    ui.painter().line_segment([pos2(x, r.rect.top() + 3.0), pos2(x, r.rect.bottom() - 3.0)], Stroke::new(2.0, pal().accent));
    ui.painter().circle_filled(pos2(x, rect.center().y), 2.5, pal().accent);
    r
}

/// The dimension of an opening placed from a local origin: from `base` to `at`, the opening's point the menu chose, along
/// the opening's wall, held out beside it on the side away from the middle of the view, with its number; a dashed line from
/// its end to `at` when the origin is off the wall's line.
/// `field`, when typing goes to it, boxes the number as a field: what is typed, else the distance it would overwrite.
fn origin_dimension(p: &Painter, m: &Model, v: &View, o: &bimcraft_core::model::Opening, base: P2, at: P2, field: Option<&str>) {
    let Some(w) = m.wall(o.host).filter(|w| w.arc == 0.0) else { return };
    let u = (w.end - w.start).unit();
    let along = (at - base).dot(u);
    let end = base + u * along;
    let origin = p.clip_rect().min;
    let screen = |q: P2| pos(origin, v.px(q));
    let (a, b) = (screen(base), screen(end));
    if a.distance(b) < 2.0 {
        return;
    }
    let chord = b - a;
    let n = vec2(chord.y, -chord.x).normalized();
    let mid = a + chord / 2.0;
    let n = if (mid + n - p.clip_rect().center()).length() < (mid - n - p.clip_rect().center()).length() { -n } else { n };
    let off = (m.thickness(w) / 2.0 * v.scale) as f32 + 18.0;
    let text_at = dimension_line(p, a, b, n, off);
    if b.distance(screen(at)) > 1.0 {
        p.extend(Shape::dashed_line(&[b, screen(at)], Stroke::new(1.0, pal().accent), 4.0, 3.0));
    }
    match field {
        Some(typed) if !typed.trim().is_empty() => selection_box(p, text_at, Align2::CENTER_CENTER, typed.trim()),
        Some(_) => selection_box(p, text_at, Align2::CENTER_CENTER, &m.length(along.abs())),
        None => tag(p, text_at, Align2::CENTER_CENTER, m.length(along.abs())),
    }
}

fn placed_origin_dimension(p: &Painter, m: &Model, v: &View, e: &Element, base: P2, at: P2) {
    let outline = match e {
        Element::Column(_) => m.column_outline(e),
        Element::Component(c) => m.component_pieces(c).into_iter().flat_map(|piece| piece.outline).collect(),
        _ => return,
    };
    let origin = p.clip_rect().min;
    let screen = |q: P2| pos(origin, v.px(q));
    let (a, b) = (screen(base), screen(at));
    let chord = b - a;
    if chord.length() < 2.0 {
        return;
    }
    let n = chord.rot90().normalized();
    let mid = a + chord / 2.0;
    let n = if (mid + n - p.clip_rect().center()).length() < (mid - n - p.clip_rect().center()).length() { -n } else { n };
    let reach = outline.iter().map(|q| q.dist(at)).fold(0.0, f64::max);
    let text_at = dimension_line(p, a, b, n, (reach * v.scale) as f32 + 18.0);
    tag(p, text_at, Align2::CENTER_CENTER, m.length(base.dist(at)));
}

/// An opening's temporary dimensions, drawn on `p` beside its host wall: from the face of the wall meeting its wall
/// before it (or the wall's start) to the middle of the opening, and from there to the next face (or the wall's end)
/// (`Model::opening_span`), each as where its number goes, its text, and its length in mm. None on a curved wall, and for
/// a span too short to draw.
pub(crate) fn opening_dimensions(p: &Painter, m: &Model, v: &View, o: &bimcraft_core::model::Opening) -> Vec<(Pos2, String, f64)> {
    let (Some(w), Some((start, end))) = (m.wall(o.host).filter(|w| w.arc == 0.0), m.opening_span(o)) else { return Vec::new() };
    let axis = Axis::of(w);
    let (origin, c) = (p.clip_rect().min, axis.at(o.offset, 0.0));
    let (from, to) = (axis.at(start, 0.0), axis.at(end, 0.0));
    let screen = |q: P2| pos(origin, v.px(q));
    let (a, b) = (screen(w.start), screen(w.end));
    let chord = b - a;
    if chord.length() < 1.0 {
        return Vec::new();
    }
    // On the side away from the middle of the view, where the door swings or the window faces out.
    let n = vec2(chord.y, -chord.x).normalized();
    let mid = a + chord / 2.0;
    let n = if (mid + n - p.clip_rect().center()).length() < (mid - n - p.clip_rect().center()).length() { -n } else { n };
    let off = (m.thickness(w) / 2.0 * v.scale) as f32 + 18.0;
    [(from, c), (c, to)]
        .into_iter()
        .filter(|(s, e)| screen(*s).distance(screen(*e)) >= 24.0)
        .map(|(s, e)| (dimension_line(p, screen(s), screen(e), n, off), m.length(s.dist(e)), s.dist(e)))
        .collect()
}

/// A column's or component's temporary dimensions, drawn on `p` beside it: how far it stands from the nearest wall centre
/// line or grid east, north, west and south (`Model::clearances`), each as which of the four, where its number goes, its
/// text and the clearance. None for any other element, and for a way with no line or a span too short to draw.
pub(crate) fn standing_dimensions(p: &Painter, m: &Model, v: &View, e: &Element) -> Vec<(usize, Pos2, String, Clearance)> {
    let (level, at, reach) = match e {
        Element::Column(c) | Element::StructuralColumn(c) | Element::Footing(c) => (c.level, c.at, m.column_outline(e)),
        Element::Component(c) => (c.level, c.at, m.component_pieces(c).into_iter().flat_map(|piece| piece.outline).collect()),
        _ => return Vec::new(),
    };
    let origin = p.clip_rect().min;
    let screen = |q: P2| pos(origin, v.px(q));
    // Clear of the element, out to its farthest corner.
    let off = (reach.iter().map(|q| q.dist(at)).fold(0.0, f64::max) * v.scale) as f32 + 18.0;
    m.clearances(level, at)
        .into_iter()
        .enumerate()
        .filter_map(|(n, c)| Some((n, c?)))
        .filter(|(_, c)| screen(at).distance(screen(at + c.toward * c.distance)) >= 24.0)
        .map(|(n, c)| {
            // East and west dimensions lie north of it, north and south ones east of it.
            let side = if n % 2 == 0 { vec2(0.0, -1.0) } else { vec2(1.0, 0.0) };
            (n, dimension_line(p, screen(at), screen(at + c.toward * c.distance), side, off), m.length(c.distance), c)
        })
        .collect()
}

/// A ruler from `a` to `b`: its line, and its graduations at round lengths at least 10 px apart,
/// every fifth longer. `look` draws the live drawing's fine one, quieter than the line it measures.
fn ruler_shapes(sc: &Scene, a: P2, b: P2, look: GuideLook) -> Vec<Shape> {
    let (pa, pb) = (sc.screen(a), sc.screen(b));
    let (spine, tick, long, short) = if look.refined {
        (Stroke::new(look.hair, look.ink.ruler), Stroke::new(look.hair, look.ink.tick), 6.0, 3.0)
    } else {
        (Stroke::new(2.0, canvas_pal().accent), Stroke::new(1.0, canvas_pal().accent), 7.0, 3.5)
    };
    let mut shapes = vec![Shape::line_segment([pa, pb], spine)];
    let len = pa.distance(pb);
    if len < 30.0 {
        return shapes;
    }
    let (u, step) = ((pb - pa) / len, (snap::graduation(sc.v.scale) * sc.v.scale) as f32);
    let n = vec2(u.y, -u.x);
    for k in 1..=((len / step) as usize).min(500) {
        let (at, half) = (pa + u * (step * k as f32), if k % 5 == 0 { long } else { short });
        shapes.push(Shape::line_segment([at - n * half, at + n * half], tick));
    }
    shapes
}

/// The angle at `c` on the screen between the screen rays `a` and `b`, as a small arc: dotted and muted in the refined
/// look, so it does not fight the walls. Screen vectors, because the arc is a screen size: a fixed model radius is a speck
/// at 1:100 and a page across at 1:10.
fn corner_arc(c: Pos2, a: Vec2, b: Vec2, look: GuideLook) -> Vec<Shape> {
    if a.length() < 30.0 || b.length() < 30.0 {
        return Vec::new();
    }
    let (a0, a1) = (a.y.atan2(a.x), b.y.atan2(b.x));
    // The way round that's the smaller angle.
    let mut sweep = a1 - a0;
    while sweep > std::f32::consts::PI {
        sweep -= std::f32::consts::TAU;
    }
    while sweep < -std::f32::consts::PI {
        sweep += std::f32::consts::TAU;
    }
    let radius = if look.refined { 26.0 } else { 22.0 };
    let pts: Vec<Pos2> = (0..=24).map(|i| a0 + sweep * i as f32 / 24.0).map(|t| c + vec2(t.cos(), t.sin()) * radius).collect();
    if look.refined {
        Shape::dashed_line(&pts, Stroke::new(look.hair, look.ink.arc), 2.5, 2.5)
    } else {
        vec![Shape::line(pts, Stroke::new(1.0, canvas_pal().accent))]
    }
}

/// What a preview draws on: the canvas, the model and its drawing, the level and the view.
struct Scene<'a> {
    p: &'a Painter,
    m: &'a Model,
    d: &'a Drawing,
    /// Where the drawing's own pixels go.
    place: Place,
    /// The level whose model the plan shows, and the plan's own key (the level's, or a plan view's): what annotation is in.
    level: Id,
    key: Id,
    v: &'a View,
}

impl Scene<'_> {
    fn screen(&self, pt: P2) -> Pos2 {
        pos(self.p.clip_rect().min, self.v.px(pt))
    }
}

/// Of the lines Align, Mirror and dimensions use on an element (a grid's, a wall's centre line,
/// faces and ends, a door's or a window's centre and jambs), the one nearest `p`.
pub(crate) fn nearest_line(m: &Model, id: Id, p: P2) -> Option<(P2, P2)> {
    m.reference_at(id, p, |_| true).and_then(|(r, _)| m.reference_line(&r).ok())
}

/// The same candidate for hover and a click: a model edge/axis, or, on the second pick,
/// a model pattern line when it is closer than the element's boundary; on the first, an edge of a roof's slope too (its ridge).
fn alignment_line(m: &Model, key: Id, id: Id, at: P2, reach: f64, pattern: bool) -> Option<(Line, bool)> {
    let edge = bimcraft_core::align::nearest(m, id, at).filter(|(_, d)| *d <= reach);
    let fill = pattern.then(|| render::pattern_line_at(m, key, id, at, reach)).flatten();
    match (edge, fill) {
        (Some((_, distance)), Some(fill)) if geom::dist_to_segment(at, fill.0, fill.1) + 1e-6 < distance => Some((fill, true)),
        (Some((edge, _)), _) => Some((edge, false)),
        (None, Some(fill)) => Some((fill, true)),
        (None, None) if !pattern => bimcraft_core::fills::slope::edge_at(m, None, id, at, reach).map(|edge| (edge, false)),
        _ => None,
    }
}

/// While sketching, references can come from either scene; only the active sketch is editable.
/// Give a coincident draft line priority over the element whose boundary is being edited.
fn alignment_pick(
    m: &Model,
    key: Id,
    sketch: Option<&crate::sketch::Sketch>,
    reference: Option<Line>,
    hovered: Option<Id>,
    at: P2,
    reach: f64,
) -> Option<(draw::Picked, Line, bool)> {
    let draft = sketch.and_then(|sk| sk.alignment_at(at, reach));
    let model = hovered
        .filter(|_| sketch.is_none() || reference.is_none())
        .and_then(|id| alignment_line(m, key, id, at, reach, reference.is_some()).map(|(line, pattern)| (id, line, pattern)));
    match (draft, model) {
        (Some((_, _, d)), Some((id, other, pattern))) if geom::dist_to_segment(at, other.0, other.1) + 1e-6 < d => {
            Some((draw::Picked::Element(id), other, pattern))
        }
        (Some((i, line, _)), _) => Some((draw::Picked::Sketch(i), line, false)),
        (None, Some((id, line, pattern))) => Some((draw::Picked::Element(id), line, pattern)),
        _ => None,
    }
}

/// Degrees from the ray `centre`→`from` to the ray `centre`→`to`, counter-clockwise, in
/// (-180, 180]; each ray onto the nearest multiple of `inc` degrees when it's within a few
/// degrees of one.
pub(crate) fn angle_between(centre: P2, from: P2, to: P2, inc: f64) -> f64 {
    let (a, b) = (snap_angle(from - centre, inc), snap_angle(to - centre, inc));
    let d = (b.1.atan2(b.0) - a.1.atan2(a.0)).to_degrees();
    if d > 180.0 {
        d - 360.0
    } else if d <= -180.0 {
        d + 360.0
    } else {
        d
    }
}

/// A turn of `degrees` counter-clockwise in the model, about `c`, as the screen sees it (its y
/// runs down, so the turn runs the other way).
pub(crate) fn turned(c: Pos2, degrees: f64) -> impl Fn(Pos2) -> Pos2 {
    let (s, k) = (-degrees.to_radians()).sin_cos();
    let (s, k) = (s as f32, k as f32);
    move |q| {
        let d = q - c;
        c + vec2(d.x * k - d.y * s, d.x * s + d.y * k)
    }
}

/// The mirror across the screen line through `a` and `b`.
fn mirrored(a: Pos2, b: Pos2) -> impl Fn(Pos2) -> Pos2 {
    let u = (b - a).normalized();
    move |q| {
        let d = q - a;
        a + u * (2.0 * d.dot(u)) - d
    }
}

/// What the equality control of dimension `d` reads and where it stands: over the middle of its chain at `middle`, or beside it
/// where it would cover a grip of a witness line of the `selected` dimension, which could not be taken again.
fn eq_chip(p: &Painter, m: &Model, d: &Dimension, middle: P2, v: &View, rect: Rect, selected: bool) -> (String, Rect) {
    let text = m.dimension_type(d).equality_text;
    let size = p.layout_no_wrap(text.clone(), FontId::proportional(12.0), pal().accent_ink).size() + vec2(10.0, 4.0);
    let middle = pos(rect.min, v.px(middle));
    let grips: Vec<Pos2> = match selected {
        true => dimension_drag::witness_grips(m, d).map(|(at, ..)| pos(rect.min, v.px(at))).collect(),
        false => Vec::new(),
    };
    let aside = size.x / 2.0 + PICK + 8.0;
    let spots = [(0.0, -30.0), (aside, -30.0), (-aside, -30.0), (0.0, -54.0), (0.0, 30.0)].map(|(x, y)| middle + vec2(x, y));
    let clear = |at: &Pos2| !grips.iter().any(|g| Rect::from_center_size(*at, size).expand(PICK).contains(*g));
    let at = spots.into_iter().find(clear).unwrap_or(spots[0]);
    (text, Rect::from_center_size(at, size))
}

/// The dimension and segment whose number lies under canvas-local point `local` in view `view`, among the dimensions
/// annotated in plan `key`: what a drag from a number starts.
fn dimension_text_under(m: &Model, key: Id, ceiling: bool, view: &View, rect: Rect, local: (f32, f32)) -> Option<(Id, usize)> {
    let at = pos2(rect.min.x + local.0, rect.min.y + local.1);
    let screen = |q: P2| pos(rect.min, view.px(q));
    for id in m.lookup().dimensions() {
        let Some(e @ Element::Dimension(d)) = m.elements.get(id) else { continue };
        if d.alignment || !m.annotation_in(e, key, ceiling) {
            continue;
        }
        for (i, p) in render::dimension_text_places(m, d).into_iter().enumerate() {
            let c = screen(p.at);
            let half = vec2((p.size[0] * view.scale * 0.5) as f32, (p.size[1] * view.scale * 0.5) as f32).max(vec2(7.0, 7.0));
            if Rect::from_center_size(c, half * 2.0).expand2(vec2(2.0, 2.0)).contains(at) {
                return Some((id, i));
            }
        }
    }
    None
}

/// The point where the ray from `center` toward `toward` leaves the rectangle `size` round `center`.
fn box_edge(center: Pos2, size: Vec2, toward: Pos2) -> Option<Pos2> {
    let dir = toward - center;
    if dir.length() <= 1e-3 {
        return None;
    }
    let half = size / 2.0;
    let tx = if dir.x.abs() > 1e-6 { half.x / dir.x.abs() } else { f32::INFINITY };
    let ty = if dir.y.abs() > 1e-6 { half.y / dir.y.abs() } else { f32::INFINITY };
    let t = tx.min(ty).min(1.0);
    Some(center + dir * t)
}

/// `p` to the nearest 10 mm.
fn round(p: P2) -> P2 {
    P2((p.0 / 10.0).round() * 10.0, (p.1 / 10.0).round() * 10.0)
}

fn point(p: P2) -> Value {
    json!([p.0, p.1])
}

/// `d`'s direction, turned onto the nearest multiple of `inc` degrees when it's within 3° of one
/// (less where they lie closer), as Revit's angle snaps do; `inc` outside 1 to 180 for none.
fn snap_angle(d: P2, inc: f64) -> P2 {
    let a = d.1.atan2(d.0);
    if !(1.0..=180.0).contains(&inc) {
        return P2(a.cos(), a.sin());
    }
    let step = inc.to_radians();
    let near = (a / step).round() * step;
    let a = if (a - near).abs() <= 3f64.to_radians().min(0.4 * step) { near } else { a };
    P2(a.cos(), a.sin())
}

/// `a` degrees turned into [0, 360).
fn norm_turn(a: f64) -> f64 {
    let a = a.rem_euclid(360.0);
    if a >= 360.0 { 0.0 } else { a }
}

/// An angle as a ruler reads it: to the hundredth of a degree.
fn degrees(a: f64) -> String {
    format!("{}°", (a * 100.0).round() / 100.0 + 0.0)
}

/// An angle as typed, in degrees: `30`, `30°`, `-45`. None when it does not read as one.
pub(crate) fn parse_angle(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches('°').trim();
    text.parse::<f64>().ok().filter(|a| a.is_finite())
}

/// A direction in degrees from east, the reference the reading's numbers and its arc use.
fn bearing(deg: f64) -> P2 {
    let r = deg.rem_euclid(360.0).to_radians();
    P2(r.cos(), r.sin())
}

/// A typed angle's four symmetric directions — 60 is also -60, 120 and -120 — and the one nearest the pointer: the
/// angle mirrors across the reference axis (east) and its perpendicular. A tie keeps the typed one, offered first, so a
/// pointer with no clear quadrant never turns the line; an explicit minus is the typed direction until it is swept.
fn mirrored_angle(angle: f64, toward: P2) -> P2 {
    let mut best = bearing(angle);
    let mut best_dot = best.dot(toward);
    for a in [-angle, 180.0 - angle, angle - 180.0] {
        let u = bearing(a);
        let dot = u.dot(toward);
        // A near tie is a tie: the number stays the direction until the pointer is clearly in another quadrant.
        if dot > best_dot + 1e-6 {
            (best, best_dot) = (u, dot);
        }
    }
    best
}

/// The point a tool picked first, while it has one.
fn start_of(tool: &Tool) -> &[P2] {
    match tool {
        Tool::Grid(start)
        | Tool::ReferencePlane(start)
        | Tool::RoomSeparator(start)
        | Tool::Move(start)
        | Tool::Copy(start)
        | Tool::Section(start)
        | Tool::DetailView(start)
        | Tool::RevisionRegion(start)
        | Tool::ScopeBox(start)
        | Tool::Measure(start)
        | Tool::LabelContours(_, start)
        | Tool::Grade(_, start)
        | Tool::Run(_, start)
        | Tool::Truss(start) => start.as_slice(),
        Tool::TrussRun(ends) => ends,
        Tool::InterpolatePoint(_, picked) => picked.as_slice(),
        Tool::Member(pl) => pl.start.as_slice(),
        _ => &[],
    }
}

/// Every point a drawing tool has picked, for the snaps its next one takes from them: a chain's own points, or the one
/// point a tool began at. `Q` reads the same list the click's own snap does, whatever tool is drawing.
/// How near a framing system's grip a press must be, px.
const FRAMING_GRIP: f32 = 8.0;

/// A framing system box's grips in plan: its four corners, then its left, right, bottom and top side midpoints.
fn framing_grip_points(lo: [f64; 3], hi: [f64; 3]) -> [P2; 8] {
    let (x0, y0, x1, y1) = (lo[0], lo[1], hi[0], hi[1]);
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    [P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1), P2(x0, my), P2(x1, my), P2(mx, y0), P2(mx, y1)]
}

/// The box a drag from grip `k` to `p` leaves: a corner moves both its sides, a side midpoint one; its z stays.
fn framing_dragged_box(lo: [f64; 3], hi: [f64; 3], k: usize, p: P2) -> ([f64; 3], [f64; 3]) {
    let (mut x0, mut y0, mut x1, mut y1) = (lo[0], lo[1], hi[0], hi[1]);
    let (x, y) = (p.0, p.1);
    match k {
        0 => {
            x0 = x.min(x1 - 100.0);
            y0 = y.min(y1 - 100.0);
        }
        1 => {
            x1 = x.max(x0 + 100.0);
            y0 = y.min(y1 - 100.0);
        }
        2 => {
            x1 = x.max(x0 + 100.0);
            y1 = y.max(y0 + 100.0);
        }
        3 => {
            x0 = x.min(x1 - 100.0);
            y1 = y.max(y0 + 100.0);
        }
        4 => x0 = x.min(x1 - 100.0),
        5 => x1 = x.max(x0 + 100.0),
        6 => y0 = y.min(y1 - 100.0),
        _ => y1 = y.max(y0 + 100.0),
    }
    ([x0, y0, lo[2]], [x1, y1, hi[2]])
}

fn picked(tool: &Tool) -> Vec<P2> {
    match tool {
        Tool::Wall(p) | Tool::Railing(p) | Tool::Mass(p) | Tool::DetailLine(p) | Tool::SketchLine(p) | Tool::Stair(p) | Tool::Ramp(p) => {
            p.clone()
        }
        Tool::ExtrusionRoof(p) => p.clone(),
        Tool::Grid(p)
        | Tool::ReferencePlane(p)
        | Tool::RoomSeparator(p)
        | Tool::Move(p)
        | Tool::Copy(p)
        | Tool::Section(p)
        | Tool::SlopeArrow(p)
        | Tool::AddSplitLine(p)
        | Tool::Measure(p)
        | Tool::LabelContours(_, p)
        | Tool::Grade(_, p)
        | Tool::Run(_, p)
        | Tool::Truss(p) => p.iter().copied().collect(),
        Tool::TrussRun([_, end]) => vec![*end],
        Tool::InterpolatePoint(_, picked) => picked.last().copied().into_iter().collect(),
        Tool::Member(pl) => pl.start.iter().copied().collect(),
        Tool::Mirror { start, .. }
        | Tool::PatternCorner(start)
        | Tool::Shaft(start)
        | Tool::DetailView(start)
        | Tool::RevisionRegion(start)
        | Tool::ScopeBox(start)
        | Tool::RepeatingDetail(start) => start.iter().copied().collect(),
        _ => Vec::new(),
    }
}

/// A selection box from pixel `from` to `q` of a view in `rect`: Revit draws a crossing box (right
/// to left) dashed, a window box solid.
pub(crate) fn box_shapes(rect: Rect, from: (f32, f32), q: (f32, f32)) -> Vec<Shape> {
    let r = Rect::from_two_pos(pos(rect.min, from), pos(rect.min, q));
    let fill = Shape::rect_filled(r, 0.0, pal().accent.gamma_multiply(0.08));
    if q.0 < from.0 {
        let ring = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        let mut out = vec![fill];
        out.extend(Shape::dashed_line(&ring, Stroke::new(1.0, pal().accent), 6.0, 4.0));
        out
    } else {
        vec![fill, Shape::rect_stroke(r, 0.0, Stroke::new(1.0, pal().accent), StrokeKind::Middle)]
    }
}

/// What letting a selection box go does with what it takes (`BimApp::pick_up`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoxTakes {
    /// It is selected, or with Ctrl added to the selection, or with Shift taken from it.
    Selects,
    /// Edit Group's Add and Remove: it joins the group or leaves it, whatever is selected.
    Joins,
    /// A railing's Edit Hosts: the first stair, ramp or floor of it is the railing's host, or no more.
    Host,
}

/// What a selection box that takes `found` lights while it is dragged: what letting it go would change; a group by its
/// members, having no lines or faces of its own.
pub(crate) fn box_lights(m: &Model, selection: &[Id], found: &[Id], takes: BoxTakes, mods: Modifiers) -> Vec<Id> {
    let selected: HashSet<Id> = selection.iter().copied().collect();
    // The drawing before an edit may hold what the edit removed.
    let there = found.iter().copied().filter(|id| m.elements.contains_key(*id));
    let changed: Vec<Id> = match takes {
        BoxTakes::Selects => there.filter(|id| selected.contains(id) == mods.shift).collect(),
        BoxTakes::Joins => there.collect(),
        BoxTakes::Host => crate::railingtype::host_among(m, found).into_iter().collect(),
    };
    bimcraft_core::groups::with_members(m, &changed)
}

/// What a selection box asked at the last frame, and what it was answered: asked again only when something of it changed.
type BoxFound = ([(f32, f32); 2], BoxShown, Vec<Id>);

/// What a selection box looks in: the drawing, its model or picture, and the view it is shown through, which a zoom or a pan
/// changes under a pointer that rests.
pub(crate) type BoxShown = ([usize; 2], View);

/// The reference of element `id` a dimension after `refs` measures to at `p`: an end or a corner within `near` mm; else, over
/// a wall, its line `prefer` names, however near the pointer another of its lines is (Tab reaches the others); else the
/// nearest line within `near`.
fn dimension_pick(m: &Model, refs: &[Reference], id: Id, p: P2, near: f64, prefer: Prefer) -> Option<Reference> {
    if let Some((r, _)) = m.endpoint_at(id, p).filter(|(_, d)| *d <= near) {
        return Some(r);
    }
    let first = refs.iter().find(|r| r.point.is_none());
    let line = first.and_then(|r| m.reference_line(r).ok());
    bimcraft_core::dims::preferred(m, id, p, prefer, |l| line.is_none_or(|(a, b)| geom::parallel(a, b, l.0, l.1)))
        .or_else(|| reference_for(m, DimKind::Aligned, first, id, p, near))
}

/// The parts of element `id`'s family at `p` that Tab steps on to after the element's own lines, for a dimension with `refs`
/// ([`family_parts::picks`]).
fn dimension_parts(m: &Model, refs: &[Reference], id: Id, p: P2, near: f64) -> impl Iterator<Item = Reference> {
    let first = refs.iter().find(|r| r.point.is_none()).and_then(|r| m.reference_line(r).ok());
    family_parts::picks(m, None, id, p, near, first).into_iter().map(|(r, _)| r)
}

/// What Tab goes on to from `held` among `found`, whose first `own` a click takes without it, in a plan and in a section alike.
/// The first of its own is lit already, so one Tab goes past it; with none to come back to, the last leads out again.
pub(crate) fn tab_on(found: &[Reference], held: Option<Reference>, own: usize) -> Option<Reference> {
    let next = held.and_then(|r| found.iter().position(|x| *x == r)).map_or(own.min(1), |i| i + 1);
    if own > 0 { found.get(next % found.len()).copied() } else { found.get(next).copied() }
}

/// Whether Tab reaches every line across element `id`, however far from the pointer: a wall's, a door's, a window's.
fn across_whole(m: &Model, id: Id) -> bool {
    matches!(m.elements.get(id), Some(Element::Wall(_) | Element::Door(_) | Element::Window(_)))
}

/// What a click at `p` over element `id` (none, over nothing to measure) takes for a dimension with `refs`: what
/// [`dimension_pick`] says, unless one of the lines the dimension has already is under the pointer, within half `near`, and
/// no farther than that pick: then that one, which the click takes out.
fn dimension_choice(m: &Model, refs: &[Reference], id: Option<Id>, p: P2, near: f64, prefer: Prefer) -> Option<Reference> {
    let pick = id.and_then(|id| dimension_pick(m, refs, id, p, near, prefer));
    if pick.is_some_and(|r| r.point.is_some()) {
        return pick;
    }
    let away = |r: &Reference| m.reference_line(r).ok().map(|(a, b)| geom::dist_to_segment(p, a, b));
    let held = refs
        .iter()
        .filter(|r| r.point.is_none())
        .filter_map(|r| Some((*r, away(r).filter(|d| *d <= near / 2.0)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match (held, pick.as_ref().and_then(away)) {
        // Two of a wall's lines may lie in one place (its core's face and its finish face, with no finish).
        (Some((r, d)), other) if other.is_none_or(|o| d <= o + 1e-6) => Some(r),
        _ => pick,
    }
}

/// The element at pixel `q` a dimension after `refs` can measure to, whatever else is drawn there; a link's too.
fn dimension_target(m: &Model, d: &Shown, view: &View, q: (f32, f32), refs: &[Reference], prefer: Prefer) -> Option<Id> {
    let near = 2.0 * f64::from(PICK) / view.scale;
    d.pick_all_measured(q, PICK).into_iter().find(|id| dimension_pick(m, refs, *id, view.mm(q), near, prefer).is_some())
}

/// The references of element `id` a dimension with `refs` may take, or let go, at `p`: what Tab steps through as the pointer
/// is over an element, the one a click takes ([`dimension_choice`]) first. Then its corners and ends within `near` mm and its
/// lines parallel to the first line picked, nearest first: within `near` of the pointer, or of a wall, a door or a window, every line across it,
/// its core's faces and its layers' lines among them. Lines in one place are one: the click's, else the one picked already.
fn dimension_references(m: &Model, refs: &[Reference], id: Id, p: P2, near: f64, prefer: Prefer) -> Vec<Reference> {
    let first = refs.iter().find(|r| r.point.is_none()).and_then(|r| m.reference_line(r).ok());
    let wall = across_whole(m, id);
    let mut out: Vec<(f64, Reference)> = Vec::new();
    for (r, q) in m.reference_points(id) {
        let d = q.dist(p);
        if d <= near {
            out.push((d, r));
        }
    }
    let choice = dimension_choice(m, refs, Some(id), p, near, prefer);
    // The lines that stand for any other in the same place.
    let own = m.guid(id);
    let first_of: Vec<(Reference, Line)> = choice
        .iter()
        .chain(refs)
        .filter(|r| r.id == own && r.point.is_none())
        .filter_map(|r| Some((*r, m.reference_line(r).ok()?)))
        .collect();
    for (r, l) in m.reference_lines(id) {
        if first_of.iter().find(|(_, at)| same_line(*at, l)).is_some_and(|(of, _)| *of != r) {
            continue;
        }
        if let Some((a, b)) = first
            && !geom::parallel(a, b, l.0, l.1)
        {
            continue;
        }
        let d = geom::dist_to_segment(p, l.0, l.1);
        // A wall's own ends are far off; a door's and a window's are its sides.
        let along = wall && (m.wall(id).is_none() || !matches!(r.face, Face::Start | Face::End));
        if d <= near || along {
            out.push((d, r));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut found: Vec<Reference> = out.into_iter().map(|(_, r)| r).collect();
    if let Some(pick) = choice {
        found.retain(|r| *r != pick);
        found.insert(0, pick);
    }
    found
}

/// Of element `id`'s lines that a dimension of `kind` can take after `first` (for an aligned one,
/// parallel to it; for an angular one, across it), the nearest `p`, if it's within `near` mm: a
/// wall's far end isn't picked by a click on its middle.
fn reference_for(m: &Model, kind: DimKind, first: Option<&Reference>, id: Id, p: P2, near: f64) -> Option<Reference> {
    let first = first.and_then(|r| m.reference_line(r).ok());
    let keep = |l: Line| first.is_none_or(|(a, b)| geom::parallel(a, b, l.0, l.1) == (kind == DimKind::Aligned));
    m.reference_at(id, p, keep).filter(|(_, d)| *d <= near).map(|(r, _)| r)
}

/// Motion later in the same frame must not change the drop point.
pub(crate) fn primary_release(ui: &Ui) -> Option<Pos2> {
    ui.input(|i| {
        i.events.iter().rev().find_map(|e| match e {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } => Some(*pos),
            _ => None,
        })
    })
}

/// The modifier keys held at the last primary-button release (else now): Ctrl adds to the
/// selection, Shift takes away.
pub(crate) fn click_modifiers(ui: &Ui) -> Modifiers {
    ui.input(|i| {
        i.events
            .iter()
            .rev()
            .find_map(|e| match e {
                Event::PointerButton { button: PointerButton::Primary, pressed: false, modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or(i.modifiers)
    })
}

fn outline_anchor(outline: &[P2], at: P2, angle: f64, anchor: Anchor) -> Option<P2> {
    if anchor == Anchor::Centre {
        return Some(at);
    }
    let u = bimcraft_core::model::heading(angle);
    let (lo, hi) = outline.iter().map(|q| (*q - at).dot(u)).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), s| (a.min(s), b.max(s)));
    let along = if anchor == Anchor::Start { lo } else { hi };
    along.is_finite().then_some(at + u * along)
}

impl BimApp {
    /// Whether the tool in hand places an element whose start, centre or end the right-click menu may choose.
    pub(crate) fn anchors(&self) -> bool {
        matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_))
            && self.sketch.is_none()
            && match self.tool {
                Tool::Door | Tool::Window | Tool::Column => true,
                Tool::Wall(_) => self.shape() == draw::Shape::Line,
                Tool::Fixture("hanger") => false,
                Tool::Component | Tool::Fixture(_) => self.adaptive_count().is_none() && self.placing_annotation().is_none(),
                _ => false,
            }
    }

    /// The point the menu has chosen: a wall's from its location line, none when that is another than the three.
    pub(crate) fn anchor_now(&self) -> Option<Anchor> {
        use bimcraft_core::model::Location;
        match self.tool {
            Tool::Wall(_) => match self.wall_location {
                Location::ExteriorFinish => Some(Anchor::Start),
                Location::Centre => Some(Anchor::Centre),
                Location::InteriorFinish => Some(Anchor::End),
                _ => None,
            },
            _ => Some(self.place_anchor),
        }
    }

    pub(crate) fn set_anchor(&mut self, anchor: Anchor) {
        use bimcraft_core::model::Location;
        match self.tool {
            Tool::Wall(_) => {
                self.wall_location = match anchor {
                    Anchor::Start => Location::ExteriorFinish,
                    Anchor::Centre => Location::Centre,
                    Anchor::End => Location::InteriorFinish,
                }
            }
            _ => self.place_anchor = anchor,
        }
    }

    /// The column or component a click at `at` would place, as the command makes it.
    fn placed_sketch(&self, m: &Model, level: Id, at: P2) -> Option<Element> {
        match self.tool {
            Tool::Column => self.column_sketch(m, level, at),
            Tool::Component | Tool::Fixture(_) => {
                let (family, type_name) = self.placing()?;
                let params = self.box_params(&family);
                Some(Element::Component(Component {
                    tilt: None,
                    adaptive: None,
                    family,
                    type_name,
                    level: m.guid(level),
                    at,
                    angle: self.component_angle,
                    offset: 0.0,
                    mirrored: false,
                    params,
                    host: None,
                    panel: None,
                    void_cuts: Vec::new(),
                    in_box: None,
                    hangs: None,
                    top_level: None,
                    top_offset: 0.0,
                    face_paint: Vec::new(),
                    fitting: None,
                }))
            }
            _ => None,
        }
    }

    /// Where a column or a component goes for the point the menu chose to stand at `pt`: its start or end is the extent
    /// of its outline along its own axis, its centre its insertion point.
    pub(crate) fn anchored(&self, m: &Model, level: Id, pt: P2) -> P2 {
        if self.place_anchor == Anchor::Centre {
            return pt;
        }
        let Some(e) = self.placed_sketch(m, level, pt) else { return pt };
        let (outline, angle): (Vec<P2>, f64) = match &e {
            Element::Column(c) => (m.column_outline(&e), c.angle),
            Element::Component(c) => (m.component_pieces(c).into_iter().flat_map(|piece| piece.outline).collect(), c.angle),
            _ => return pt,
        };
        outline_anchor(&outline, pt, angle, self.place_anchor).map_or(pt, |anchor| micron(pt - (anchor - pt)))
    }

    /// The tool's next point placed at `pt`, as a click there would place it: a typed point from the local origin.
    fn place_typed_point(&mut self, level: Id, pt: P2) {
        let m = Arc::clone(&self.session.model);
        match self.tool {
            Tool::Measure(_) => self.measure_plan_point(pt),
            Tool::Door | Tool::Window => {
                let door = matches!(self.tool, Tool::Door);
                let p = self.opening_params_at(&m, None, level, pt, door);
                if self.run(if door { "door" } else { "window" }, p).is_some() {
                    self.forget_flips();
                }
            }
            Tool::Column => {
                let at = self.anchored(&m, level, pt);
                self.place_column(level, at, 0.0);
            }
            // A hanger goes on what is clicked: a point typed says nothing of it.
            Tool::Fixture("hanger") => self.hang(None, pt),
            Tool::Component | Tool::Fixture(_) => {
                if let Some((family, ty)) = self.placing() {
                    let at = self.anchored(&m, level, pt);
                    self.place_component(
                        json!({"family": family, "type": ty, "at": point(at), "level": level, "angle": self.component_angle}),
                        m.elevation(level),
                    );
                }
            }
            _ => self.place(level, pt),
        }
    }

    pub(crate) fn can_snap_from(&self) -> bool {
        matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_))
            && self.sketch.is_none()
            && (matches!(self.tool, Tool::Measure(_))
                || (matches!(self.tool, Tool::DetailLine(_)) && self.shape() == draw::Shape::Line)
                || self.anchors())
    }

    pub(crate) fn start_snap_from(&mut self) {
        if self.can_snap_from() {
            self.clear_typed();
            self.from_snap = Some(FromSnap::Reference);
        }
    }

    /// `O`: the snapped point under the pointer becomes the local origin; nothing is placed. Whether it was set.
    pub(crate) fn set_local_origin(&mut self) -> bool {
        if !self.can_snap_from() {
            return false;
        }
        let Some(key) = self.plan_key() else { return false };
        let Some(v) = self.canvas.view(key) else { return false };
        let Some(cursor) = self.canvas.cursor else { return false };
        let m = Arc::clone(&self.session.model);
        let level = m.plan_level(key).unwrap_or(key);
        let base = self.snap_point(&m, level, &v, v.px(cursor), &[], false);
        self.clear_typed();
        self.snap_once = None;
        let panel = self.new_origin_table();
        self.from_snap = Some(FromSnap::Origin { base, panel: Some(panel) });
        true
    }

    /// A local origin's table as it opens: the keys in X, or, placing a door or a window, in Length, the distance along its
    /// wall that the dimension shows and typing overwrites.
    fn new_origin_table(&self) -> Box<OriginTable> {
        let mut table = Box::new(OriginTable::open());
        if matches!(self.tool, Tool::Door | Tool::Window) {
            table.focus = Some(3);
        }
        table
    }

    /// Whether typing in the table overwrites a door's or a window's dimension along its wall: nothing ticked, no angle,
    /// and a length typed or no X or Y.
    fn along_wall_field(&self) -> Option<&str> {
        let Some(FromSnap::Origin { panel: Some(table), .. }) = &self.from_snap else { return None };
        let blank = |i: usize| table.fields[i].trim().is_empty();
        (matches!(self.tool, Tool::Door | Tool::Window)
            && table.wall.is_some()
            && !table.locked()
            && blank(4)
            && (!blank(3) || (blank(0) && blank(1))))
        .then_some(table.fields[3].as_str())
    }

    /// A door's or a window's point the length typed puts from `base`, along the wall the pointer was last on, the way
    /// the pointer lies from the origin. None unless a length alone is typed; an error when it reads as no length.
    fn origin_along_wall(&self, base: P2, table: &OriginTable) -> Option<Result<P2, ()>> {
        if !matches!(self.tool, Tool::Door | Tool::Window) || !table.polar() || !table.fields[4].trim().is_empty() {
            return None;
        }
        let (id, sign, lateral) = table.wall?;
        let m = &self.session.model;
        let w = m.wall(id).filter(|w| w.arc == 0.0 && w.start.dist(w.end) > TOL)?;
        let u = (w.end - w.start).unit();
        let at = m.units.parse(&table.fields[3]).filter(|d| d.is_finite() && *d >= 0.0 && *d <= MAX_COORD).map(|d| {
            let along = (base - w.start).dot(u) + sign * d;
            micron(w.start + u * along + u.perp() * lateral)
        });
        Some(at.filter(|p| p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD).ok_or(()))
    }

    /// The straight wall a door or a window at pixel `q` would go in: which way along it the pointer lies from the
    /// local origin, and how far to the wall's left.
    fn origin_wall_under(&self, m: &Model, level: Id, v: &View, q: (f32, f32)) -> Option<(bimcraft_core::model::Guid, f64, f64)> {
        let Some(FromSnap::Origin { base, .. }) = &self.from_snap else { return None };
        let door = match self.tool {
            Tool::Door => true,
            Tool::Window => false,
            _ => return None,
        };
        let params = self.opening_params(m, v, level, q, door);
        let Ok(Element::Door(o) | Element::Window(o)) = opening_of(m, &params, door) else { return None };
        let w = m.wall(o.host).filter(|w| w.arc == 0.0 && w.start.dist(w.end) > TOL)?;
        let (u, c) = ((w.end - w.start).unit(), v.mm(q));
        let sign = if (c - *base).dot(u) < 0.0 { -1.0 } else { 1.0 };
        Some((o.host, sign, (c - w.start).dot(u.perp())))
    }

    /// Whether the local origin's table is open: it has the keys.
    pub(crate) fn origin_typing(&self) -> bool {
        matches!(&self.from_snap, Some(FromSnap::Origin { panel: Some(_), .. }))
    }

    /// Where the next point goes: the local origin's table's target when it says one, else `snapped`, the pointer's.
    fn origin_point_or(&self, cursor: P2, snapped: P2) -> P2 {
        self.origin_target(Some(cursor)).and_then(Result::ok).unwrap_or(snapped)
    }

    /// The point of opening `e` the menu chose, on its wall's line: its jamb toward the wall's start, its middle, or the
    /// other jamb. None on a curved wall.
    pub(crate) fn anchor_point(&self, m: &Model, e: &Element) -> Option<P2> {
        match e {
            Element::Door(o) | Element::Window(o) => {
                let w = m.wall(o.host).filter(|w| w.arc == 0.0)?;
                let half = m.opening_dims(e).ok()?.width / 2.0;
                let u = (w.end - w.start).unit();
                let c = Axis::of(w).at(o.offset, 0.0);
                Some(match self.place_anchor {
                    Anchor::Start => c - u * half,
                    Anchor::Centre => c,
                    Anchor::End => c + u * half,
                })
            }
            Element::Column(c) => outline_anchor(&m.column_outline(e), c.at, c.angle, self.place_anchor),
            Element::Component(c) => {
                let outline: Vec<P2> = m.component_pieces(c).into_iter().flat_map(|piece| piece.outline).collect();
                outline_anchor(&outline, c.at, c.angle, self.place_anchor)
            }
            _ => None,
        }
    }

    /// Where the next point goes from the local origin: the typed offset, else the pointer along a typed bearing or
    /// ticked axes. None with nothing typed or ticked; an error when there is no valid target.
    pub(crate) fn origin_target(&self, cursor: Option<P2>) -> Option<Result<P2, ()>> {
        let Some(FromSnap::Origin { base, panel: Some(table) }) = &self.from_snap else { return None };
        if let Some(at) = self.origin_along_wall(*base, table) {
            return Some(at);
        }
        let offset = if table.angle_only() {
            Some(
                cursor
                    .zip(table.bearing())
                    .and_then(|(c, u)| {
                        let u = table.world(u);
                        let length = (c - *base).dot(u);
                        (length > TOL).then(|| micron(u * length))
                    })
                    .ok_or(()),
            )
        } else {
            table.offset(self.session.model.units)
        };
        match offset {
            Some(by) => {
                Some(by.map(|by| *base + by).and_then(|p| (p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD).then_some(p).ok_or(())))
            }
            None => table.locked().then_some(()).and(cursor).map(|c| Ok(table.along(*base, c))),
        }
    }

    /// The tool's next point at the local origin's target, and the origin let go; an error said when the table reads as
    /// no point.
    pub(crate) fn place_from_origin(&mut self) {
        let cursor = match &self.from_snap {
            Some(FromSnap::Origin { panel: Some(table), .. }) if table.angle_only() => None,
            _ => self.canvas.cursor,
        };
        let at = self.origin_target(cursor);
        let (Some(Ok(pt)), Some(level)) = (at, self.plan_level()) else {
            if at.is_some() {
                self.status =
                    Status { text: t("Type a length in each field, or a length and an angle.").into(), error: true, folders: Vec::new() };
            }
            return;
        };
        self.from_snap = None;
        self.clear_typed();
        self.status = Status::default();
        self.place_typed_point(level, pt);
    }

    /// The local origin's table, a panel of its own: first at `corner` (the drawing area's top right), then wherever it is
    /// dragged by its title, kept clear of the preview: X, Y and Z (Z, out of the plan's plane, greyed), a length and an
    /// angle, and a tick on each axis. Enter places the point, Escape lets the origin go.
    pub(crate) fn origin_table(&mut self, ctx: &egui::Context, corner: Pos2) {
        let Some(FromSnap::Origin { base, panel: Some(table) }) = &mut self.from_snap else { return };
        let base = *base;
        let mut table = std::mem::take(table);
        // The walls at the origin, which Align to Wall offers by direction.
        let axes = self.plan_level().map(|level| wall_axes_at(&self.session.model, level, base)).unwrap_or_default();
        let units = self.session.model.units;
        let hint = units.name();
        let labels = [
            bimcraft_i18n::msg!("X"),
            bimcraft_i18n::msg!("Y"),
            bimcraft_i18n::msg!("Z"),
            bimcraft_i18n::msg!("Length"),
            bimcraft_i18n::msg!("Angle"),
        ];
        let mut close = false;
        // Whether one of the table's fields had the keys this frame.
        let mut typing = false;
        // The point of what is placed that lands there, as the right-click menu's Place by Start, Centre or End.
        let anchors = self.anchors();
        let now = self.anchor_now();
        let mut picked = None;
        egui::Area::new(egui::Id::unique("origin-table"))
            .order(egui::Order::Foreground)
            .movable(true)
            .pivot(Align2::RIGHT_TOP)
            .default_pos(corner)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    // Its title, by which (as by any bare part of it) a drag moves the table.
                    ui.add(egui::Label::new(egui::RichText::new(t(bimcraft_i18n::msg!("Local Origin"))).strong()).selectable(false))
                        .on_hover_cursor(egui::CursorIcon::Grab);
                    ui.horizontal(|ui| {
                        if anchors {
                            for a in Anchor::ALL {
                                if anchor_button(ui, a, now == Some(a)).clicked() {
                                    picked = Some(a);
                                }
                            }
                        }
                        let label = t(bimcraft_i18n::msg!("Align to Wall"));
                        if let [(_, axis)] = axes.as_slice() {
                            let align = egui::Button::new(label).selected(table.turned.is_some());
                            if ui.add(align).on_hover_text(t("Turn X along the wall at the origin; again for east")).clicked() {
                                table.turned = table.turned.is_none().then_some(*axis);
                                ctx.request_repaint();
                            }
                        } else if !axes.is_empty() {
                            ui.menu_button(label, |ui| {
                                for &(id, axis) in &axes {
                                    let name = format!("{} {id} ({})", t("Wall"), degrees(axis.1.atan2(axis.0).to_degrees()));
                                    if ui.selectable_label(table.turned == Some(axis), name).clicked() {
                                        table.turned = Some(axis);
                                        ui.close();
                                    }
                                }
                                if ui.selectable_label(table.turned.is_none(), t("East")).clicked() {
                                    table.turned = None;
                                    ui.close();
                                }
                            });
                        }
                    });
                    ui.separator();
                    egui::Grid::new("origin-table-grid").num_columns(2).spacing(vec2(6.0, 4.0)).show(ui, |ui| {
                        for (i, label) in labels.iter().enumerate() {
                            let (enabled, name) = match i {
                                0..=2 => {
                                    // Only an axis in the view's plane is ticked or typed: Z is not, in a plan.
                                    let on = i < 2;
                                    let tick = ui.add_enabled(on && !table.polar(), egui::Checkbox::new(&mut table.lock[i], t(label)));
                                    let tick = tick.on_hover_text(t("Tick to move along this axis alone"));
                                    (on && table.free(i), tick.id)
                                }
                                _ => (!table.locked(), ui.label(t(label)).id),
                            };
                            let edit = TextEdit::singleline(&mut table.fields[i]).desired_width(80.0).char_limit(32);
                            let edit = if i == 4 { edit.hint_text("°") } else { edit.hint_text(hint) };
                            let r = ui.add_enabled(enabled, edit).labelled_by(name);
                            typing |= r.has_focus();
                            if r.changed() {
                                ctx.request_repaint();
                            }
                            if table.focus == Some(i) && enabled {
                                r.request_focus();
                                let end = egui::text::CCursor::new(table.fields[i].chars().count());
                                if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), r.id) {
                                    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                                    state.store(ui.ctx(), r.id);
                                }
                                table.focus = None;
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        let (enter, escape) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        // Placing a door or a window, a number typed with no field in hand (a button or the menu took the keys) is the
        // dimension's: it goes to Length, which keeps the keys after it.
        if !typing && matches!(self.tool, Tool::Door | Tool::Window) && !table.locked() {
            let typed: String = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Text(text) => Some(text.as_str()),
                        _ => None,
                    })
                    .collect()
            });
            if typed.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+')) {
                let field = &mut table.fields[3];
                *field = std::mem::take(field).chars().chain(typed.chars()).take(32).collect();
                table.focus = Some(3);
                ctx.request_repaint();
            }
        }
        if escape {
            close = true;
        }
        if let Some(FromSnap::Origin { panel: Some(slot), .. }) = &mut self.from_snap {
            *slot = table;
        }
        if let Some(a) = picked {
            self.set_anchor(a);
        }
        if close {
            self.from_snap = None;
            self.clear_typed();
        } else if enter {
            self.place_from_origin();
        }
    }
    fn measure_plan_point(&mut self, p: P2) {
        match self.tool {
            Tool::Measure(None) => {
                self.measured = None;
                self.tool = Tool::Measure(Some(p));
            }
            Tool::Measure(Some(a)) if a.dist(p) > TOL => {
                self.measured = Some((a, p));
                self.tool = Tool::Measure(None);
            }
            _ => {}
        }
    }

    /// Where `response` was clicked this frame: a press and release a few points apart, as egui has
    /// it. A press that travels further before the button comes up is no click to egui (a drag if
    /// the frames let it be, which Modify moves or boxes with); it is a click where it began for
    /// every other tool, since fast drawing clicks on the move and no tool has a use for a drag,
    /// and for Modify when the button came up quickly ([`QUICK`]).
    pub(crate) fn clicked_at(&self, response: &Response) -> Option<Pos2> {
        // A view drawn as it is takes no clicks: the first makes it the active view.
        if self.passive {
            return None;
        }
        // Drawn out of a connector: let go where the run goes, not where it was pressed.
        if self.canvas.pull.on() {
            return self.canvas.pull.let_go(&self.tool, &response.ctx);
        }
        if response.clicked() {
            return response.interact_pointer_pos();
        }
        self.canvas.lifted.filter(|(_, quick)| *quick || self.tool != Tool::Modify || self.sketch.is_some()).map(|(at, _)| at)
    }

    /// A drag has begun on `id`: it is selected, and the selection it replaces is kept for
    /// [`BimApp::finish_drag`].
    pub(crate) fn grab(&mut self, id: Id) {
        self.canvas.prior = None;
        if !self.selection.contains(&id) {
            self.canvas.prior = Some(std::mem::replace(&mut self.selection, vec![id]));
            self.raise_context();
        }
    }

    /// A drag has stopped: whether it is to be finished (moved, boxed). It isn't if the hand was
    /// clicking on the move, and then the selection the drag's start replaced comes back, for the
    /// click to pick from.
    pub(crate) fn finish_drag(&mut self) -> bool {
        let prior = self.canvas.prior.take();
        let quick = self.canvas.quick();
        if let (true, Some(prior)) = (quick, prior) {
            self.selection = prior;
        }
        !quick
    }

    /// Where a point picked at pixel `at` lands, with the points `from` already picked: on what
    /// the plan has there, a guide at an angle from the last of them, a wall's own line — the face `Tab` chose, else the
    /// nearest of its exterior face, its centre line and its interior face — or the nearest 10 mm, as Manage > Snaps
    /// says. `square` keeps the step from the last horizontal or vertical.
    pub(crate) fn snap(&self, m: &Model, level: Id, v: &View, at: (f32, f32), from: &[P2], square: bool) -> Found {
        let reach = Reach { point: SNAP / v.scale, line: f64::from(PICK) / v.scale };
        // Drafting a stair, the stairs there offer only their location lines' corners; Tab's wall face holds while the pointer is on it.
        let snaps = Snaps {
            stair_corners: matches!(self.tool, Tool::Stair(_)),
            preferred_face: self.canvas.wall_face,
            run_centres: crate::route_draw::routes(&self.tool),
            ..self.snaps_now()
        };
        // A camera's mark is a symbol, not a set of snap points: anywhere on it lands on its eye, where the plan draws it.
        if snaps.endpoint
            && let Some((id, eye)) = render::camera_at(m, self.plan_key().unwrap_or(level), v, at)
        {
            return Found { at: eye, kind: Kind::Endpoint, guide: None, source: Some(id), face: None };
        }
        // On the start of the pipe, duct, tray or conduit under way: there again, for a riser to the offset typed since.
        if snaps.run_centres
            && let &[.., start] = from
            && start.dist(v.mm(at)) <= reach.point
        {
            return Found { at: start, kind: Kind::Endpoint, guide: None, source: None, face: None };
        }
        // On a connector's mark: on the connector.
        if let Tool::Run(category, _) = self.tool
            && let Some(carrier) = bimcraft_core::routing::Carrier::of(category)
            && let Some(c) = crate::connectors::marked(&self.routing, &self.tool, self.canvas.rect.min + vec2(at.0, at.1), carrier)
        {
            return Found { at: P2(c.at[0], c.at[1]), kind: c.kind, guide: None, source: Some(c.id), face: None };
        }
        let view = self.plan_key().unwrap_or(level);
        let found = match &self.sketch {
            Some(sk) => {
                let editing = match sk.of {
                    crate::sketch::Of::Edit(id) => Some(id),
                    _ => None,
                };
                snap::in_sketch(m, snap::Sketch { view, lines: &sk.lines, editing }, v.mm(at), reach, from, square, &snaps)
            }
            None => snap::snap_with(m, view, v.mm(at), reach, from, square, &snaps, self.underlay.segments(view)),
        };
        if matches!(found.kind, Kind::Free | Kind::Angle)
            && !square
            && self.snap_once.is_none()
            && self.grid_snapping
            // A wall of a Fixed Grid has its pattern's lengths: a background grid would fight them.
            && self.drawing_fixed_curtain().is_none()
            && let Some(at) = self.background_grid().nearest(v.mm(at))
        {
            // The lattice is a place for a free point, not a crossing of two model lines: a guide may still take it.
            return Found { at, kind: Kind::Free, guide: None, source: None, face: None };
        }
        found
    }

    /// [`snap`](Self::snap), but what `avoid` names lends nothing: the end of a drag snaps to the rest of the plan, never to
    /// the element it is moving, which still stands where it began.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn snap_without(&self, m: &Model, level: Id, v: &View, at: (f32, f32), from: &[P2], square: bool, avoid: &[Id]) -> Found {
        let reach = Reach { point: SNAP / v.scale, line: f64::from(PICK) / v.scale };
        let snaps = Snaps {
            stair_corners: matches!(self.tool, Tool::Stair(_)),
            preferred_face: self.canvas.wall_face,
            run_centres: crate::route_draw::routes(&self.tool),
            ..self.snaps_now()
        };
        if snaps.endpoint
            && let Some((id, eye)) = render::camera_at(m, self.plan_key().unwrap_or(level), v, at)
            && !avoid.contains(&id)
        {
            return Found { at: eye, kind: Kind::Endpoint, guide: None, source: Some(id), face: None };
        }
        let view = self.plan_key().unwrap_or(level);
        let avoid: std::collections::BTreeSet<Id> = avoid.iter().copied().collect();
        let found = match &self.sketch {
            Some(sk) => {
                let editing = match sk.of {
                    crate::sketch::Of::Edit(id) => Some(id),
                    _ => None,
                };
                snap::in_sketch(m, snap::Sketch { view, lines: &sk.lines, editing }, v.mm(at), reach, from, square, &snaps)
            }
            None => snap::snap_without(m, view, v.mm(at), reach, from, square, &snaps, self.underlay.segments(view), &avoid),
        };
        if matches!(found.kind, Kind::Free | Kind::Angle)
            && !square
            && self.snap_once.is_none()
            && self.grid_snapping
            && self.drawing_fixed_curtain().is_none()
            && let Some(at) = self.background_grid().nearest(v.mm(at))
        {
            return Found { at, kind: Kind::Free, guide: None, source: None, face: None };
        }
        found
    }

    /// Where a point picked at pixel `at` lands with temporary alignment guides, but what `avoid` names lending nothing.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn snap_point_without(&self, m: &Model, level: Id, v: &View, at: (f32, f32), from: &[P2], square: bool, avoid: &[Id]) -> P2 {
        let f = self.snap_without(m, level, v, at, from, square, avoid);
        let alignments = self.alignments_for(m, level, v, &f, from, GuideAt { at: v.mm(at), square });
        Self::on_guide(f, &alignments)
    }

    /// Finds alignment guides (smart snapping) for the point at `cursor`: in the drawing's own context (the chain, the
    /// wall it started on, the grids near the cursor and the marked references) unless `Guides from the whole model`
    /// is on. `from` are the points placed so far: its last is the point being drawn from, its pairs the segments.
    pub(crate) fn alignments(
        &self,
        m: &Model,
        level: Id,
        v: &View,
        cursor: P2,
        from: &[P2],
    ) -> Vec<bimcraft_core::alignment::AlignmentResult> {
        use bimcraft_core::alignment::{AlignmentConfig, AlignmentGuideService};
        let snaps = self.snaps_now();
        if !snaps.alignment_guides {
            return Vec::new();
        }
        let tol = f64::from(snaps.alignment_tolerance) / v.scale;
        let config = AlignmentConfig {
            enabled: true,
            endpoints: snaps.endpoint,
            midpoints: snaps.midpoint,
            faces: true,
            intersections: snaps.intersection,
        };
        let start = from.last().copied();
        let key = self.plan_key().unwrap_or(level);
        // How far out a guide still holds the point it had last frame: 12 px to leave, 8 to enter.
        let wider = |service: &AlignmentGuideService, held: Option<AlignmentAxis>| {
            let Some(held) = held else { return Vec::new() };
            service.find_alignments(cursor, start, tol * 1.5).into_iter().filter(|a| a.axis == held).collect()
        };
        if !snaps.guides_from_whole_model {
            let drawing = crate::guide_refs::Drawing { key, cursor, from, start_edge: self.canvas.start_edge };
            let ctx = crate::guide_refs::context(m, v, drawing, &self.canvas.pins.borrow(), snaps.guides_from_grids);
            let service = AlignmentGuideService::from_context(&ctx, config);
            let mut found = service.find_alignments(cursor, start, tol);
            if found.is_empty() {
                found = wider(&service, self.canvas.last_align.get());
            }
            self.canvas.last_align.set(found.first().map(|a| a.axis));
            return found;
        }
        let mut cache = self.canvas.alignment_cache.borrow_mut();
        let at = std::ptr::from_ref(m) as usize;
        let reuse = cache.as_ref().is_some_and(|c| {
            c.level == level && c.next_id == m.next_id && c.len == m.elements.len() && c.at == at && c.service.config() == &config
        });
        if !reuse {
            let s = AlignmentGuideService::from_model(m, level, config);
            *cache = Some(AlignmentCache { level, next_id: m.next_id, len: m.elements.len(), at, service: s });
        }
        let Some(service) = cache.as_ref().map(|c| &c.service) else { return Vec::new() };
        let mut found = service.find_alignments(cursor, start, tol);
        if found.is_empty() {
            found = wider(service, self.canvas.last_align.get());
        }
        self.canvas.last_align.set(found.first().map(|a| a.axis));
        found
    }

    /// Whether guides and the live drawing's aids are drawn in the refined look (Manage > Snaps).
    pub(crate) fn refined_guides(&self) -> bool {
        self.guide_style == GuideStyle::Refined
    }

    /// Renders visual alignment guide lines, reference markers, and alignment tags: what holds the point, for the cursor's own
    /// glyph to say. `from` is the point being drawn from, whose segment the badge keeps off as it keeps off the rays.
    fn show_alignments(&self, sc: &Scene, alignments: &[AlignmentResult], from: Option<P2>) -> Lock {
        self.canvas.badge.set(None);
        // A temporary guide fades out 100 px past the cursor; the plan is never crossed edge to edge by a snap ray.
        let look = GuideLook::of(sc.p, self.refined_guides());
        let along = |d: P2| {
            let (x, y) = sc.v.along(d);
            vec2(x as f32, y as f32)
        };
        sc.p.extend(alignment_shapes(alignments, |p| sc.screen(p), along, look));
        let lock = match alignments {
            [] => Lock::Free,
            [one] => Lock::One(along(one.axis.direction()).normalized()),
            _ => Lock::Cross,
        };
        if let Some(first) = alignments.first() {
            let at = sc.screen(first.snapped_point);
            let text = alignment_tag(alignments);
            if look.refined {
                // What runs through the glyph: the rays, and the segment being drawn, so the pill sits in a clear corner.
                let mut lines: Vec<f32> = alignments.iter().map(|r| along(r.axis.direction()).angle()).collect();
                if let Some(a) = from {
                    lines.push((at - sc.screen(a)).angle());
                }
                self.canvas.badge.set(Some(badge(sc.p, at, text, look.ink, &lines)));
            } else {
                tag(sc.p, at + vec2(12.0, 14.0), Align2::LEFT_TOP, text);
            }
        }
        lock
    }

    /// The alignment guides a pick that landed at `f` takes: a free point any, a point on an angle guide one that keeps it on
    /// that guide (a wall drawn east whose end lines up with another wall's end). A crossing of two guides may take a point
    /// off a wall's face or a line; one guide alone may not, the face under the pointer being the more exact reference then.
    /// `pointer` is where the pointer is, not where the snap rounded it: a point on the 10 mm grid must not decide whether
    /// a guide is near. While `pointer.square` holds a step (Shift), the angle's own point is the one to measure from.
    fn alignments_for(&self, m: &Model, level: Id, v: &View, f: &Found, from: &[P2], pointer: GuideAt) -> Vec<AlignmentResult> {
        if !self.snaps_now().alignment_guides {
            return Vec::new();
        }
        let crossing_only = matches!(f.kind, Kind::Nearest);
        if !matches!(f.kind, Kind::Free | Kind::Angle) && !crossing_only {
            return Vec::new();
        }
        let on_guide = |p: P2| {
            f.guide.is_none_or(|g| {
                let (u, d) = (P2(g.angle.to_radians().cos(), g.angle.to_radians().sin()), p - g.from);
                (u.0 * d.1 - u.1 * d.0).abs() <= 0.5
            })
        };
        // A rounded free point is up to 7 mm from the pointer, which is more than a guide's reach when zoomed in; and a
        // single guide's own point must be the pointer's, not the 10 mm one. Shift's line and an angle step are already
        // the point that was asked for.
        let at = if pointer.square || matches!(f.kind, Kind::Angle) { f.at } else { pointer.at };
        let found: Vec<AlignmentResult> =
            self.alignments(m, level, v, at, from).into_iter().filter(|a| on_guide(a.snapped_point)).collect();
        let found = if crossing_only && found.len() < 2 { Vec::new() } else { found };
        // The held guide is one that was drawn, not one the filter took away: the next frame's 12-px leave reads this.
        self.canvas.last_align.set(found.first().map(|a| a.axis));
        found
    }

    /// Where a point picked at pixel `at` lands, including temporary alignment guides.
    pub(crate) fn snap_point(&self, m: &Model, level: Id, v: &View, at: (f32, f32), from: &[P2], square: bool) -> P2 {
        let (f, alignments) = self.landed(m, level, v, at, from, square);
        Self::on_guide(f, &alignments)
    }

    /// The snap at `q`, and the guides it follows: the one landing the preview and the commit both read, so a guide
    /// cannot be drawn and then ignored.
    fn landed(&self, m: &Model, level: Id, v: &View, q: (f32, f32), from: &[P2], square: bool) -> (Found, Vec<AlignmentResult>) {
        let f = self.snap(m, level, v, q, from, square);
        let alignments = self.alignments_for(m, level, v, &f, from, GuideAt { at: v.mm(q), square });
        (f, alignments)
    }

    /// A point on the first guide `f` follows, else the snap's own.
    fn on_guide(f: Found, alignments: &[AlignmentResult]) -> P2 {
        alignments.first().map_or(f.at, |a| a.snapped_point)
    }

    /// What a pick at pixel `q` would land on, shown: its marker and what it is, and the guide it
    /// follows. The point.
    /// Where Add Point or Add Split Line lands at `q` on the selected floor or roof: a point or corner of its shape within
    /// reach, else the nearest point on an edge within reach (`shape_snap_plan`), else where the ordinary snaps put it.
    pub(crate) fn shape_landing(&self, m: &Model, level: Id, v: &View, q: (f32, f32), from: &[P2], square: bool) -> (P2, Option<(P2, P2)>) {
        let shaped = self.floor_selected().and_then(|(_, f)| shape_snap_plan(m, &f, v.mm(q), f64::from(PICK) / v.scale));
        shaped.map_or_else(|| (self.snap(m, level, v, q, from, square).at, None), |(p, edge, _)| (p, edge))
    }

    /// [`shape_landing`](Self::shape_landing) as a tool's preview shows it: the edge it snaps to lit, and its marker.
    fn shape_found(&self, sc: &Scene, q: (f32, f32), from: &[P2], square: bool) -> P2 {
        let shaped = self.floor_selected().and_then(|(_, f)| shape_snap_plan(sc.m, &f, sc.v.mm(q), f64::from(PICK) / sc.v.scale));
        let Some((p, edge, kind)) = shaped else { return self.found(sc, q, from, square) };
        if let Some((a, b)) = edge {
            sc.p.line_segment([sc.screen(a), sc.screen(b)], Stroke::new(3.0, pal().accent));
        }
        crate::shape::snap_marker(sc.p, sc.screen(p), kind);
        p
    }

    fn found(&self, sc: &Scene, q: (f32, f32), from: &[P2], square: bool) -> P2 {
        let (mut f, alignments) = self.landed(sc.m, sc.level, sc.v, q, from, square);
        let target = self.mark_target(sc, q, &f);
        f.at = Self::on_guide(f, &alignments);
        let lock = self.show_alignments(sc, &alignments, from.last().copied());
        self.show_target_line(sc, &f);
        // With the reading's numbers in hand the point is not the pointer's: a dot where the click lands, and no marker or
        // snap guide left behind at the pointer.
        let points = self.points().cloned().unwrap_or_default();
        let tip = self.typed_end(&points, f.at);
        if (tip - f.at).length() > 0.01 {
            sc.p.circle_filled(sc.screen(tip), 3.0, canvas_pal().accent);
        } else {
            self.show_snap(sc, &f, lock);
        }
        match target {
            Some(target) => {
                self.dwell_tick(sc, q, target);
                self.show_dwell(sc, q, target);
            }
            None => {
                // Off every reference: no ring, and the next rest starts its own fill.
                self.canvas.dwell.set(None);
                self.canvas.dwell_view.set(None);
            }
        }
        self.canvas.found.set(Some(f));
        f.at
    }

    /// A snap's guide, dashed through the point it runs from and on past the snapped one; its
    /// marker, by what it snapped to; and its name.
    fn show_snap(&self, sc: &Scene, f: &Found, lock: Lock) {
        let name = snap_name(sc.m, f);
        snap_mark(
            sc.p,
            sc.screen(f.at),
            f.guide.map(|g| sc.screen(g.from)),
            f.kind,
            lock,
            GuideLook::of(sc.p, self.refined_guides()),
            name,
        );
    }

    /// The wall line a pick would take, along the wall's own stretch, in the canvas's hover ink: before a click or a rest,
    /// the exact face or centre line is seen, not guessed from a diamond a pixel off it. A line already marked is left to
    /// its pin, which says the same thing.
    fn show_target_line(&self, sc: &Scene, f: &Found) {
        let (Some(id), Some(face)) = (f.source, f.face) else { return };
        let Ok((a, b)) = sc.m.reference_line(&Reference::line(sc.m.guid(id), face)) else { return };
        let key = self.plan_key().unwrap_or(sc.level);
        let marked = crate::guide_refs::PinTarget::Edge { a, b, id: Some(id), face, near: None };
        if self.canvas.pins.borrow().is_marked(key, marked) {
            return;
        }
        sc.p.line_segment([sc.screen(a), sc.screen(b)], Stroke::new(1.5, canvas_pal().hover));
    }

    /// The reference under the pointer this frame: a snapped point, else the nearest wall face or centre line, detail
    /// line or grid within 8 px.
    /// What the pointer may mark: the snap's element or the plan's picking, and the reference nearest the pointer.
    /// The ring and `Q` both read this, so a section plugs its own space in here rather than copying either.
    fn pin_target(&self, m: &Model, level: Id, key: Id, v: &View, at: (f32, f32), f: &Found) -> Option<crate::guide_refs::PinTarget> {
        let mut under = self.canvas.under_cursor.clone();
        // The snap knows the wall even on a frame the retained plan's picking comes back empty.
        if let Some(id) = f.source
            && !under.contains(&id)
        {
            under.push(id);
        }
        crate::guide_refs::target_at(m, level, key, v, at, f, &under)
    }

    fn mark_target(&self, sc: &Scene, q: (f32, f32), f: &Found) -> Option<crate::guide_refs::PinTarget> {
        let key = self.plan_key().unwrap_or(sc.level);
        self.pin_target(sc.m, sc.level, key, sc.v, q, f)
    }

    /// Fills the ring on the reference under the pointer, and marks it when the ring closes. It is the target's key and
    /// the pointer's stillness that keep the ring alive, not the snapped point: a `Nearest` point slides along its face.
    fn dwell_tick(&self, sc: &Scene, q: (f32, f32), target: crate::guide_refs::PinTarget) {
        if !self.snaps_now().mark_on_hover {
            self.canvas.dwell.set(None);
            return;
        }
        let now = self.canvas.now.get();
        let here = pos(sc.p.clip_rect().min, q);
        let key = target.key();
        // A mark made on this element a moment ago is not taken back while the hand stays on it: sweeping across one wall,
        // whose three lines are a few pixels apart on a fitted plan, can mark it once and no more.
        if let Some((marked, at)) = self.canvas.dwell_quiet.get() {
            let same = match (marked, target.id()) {
                (Some(q), Some(t)) => q == t,
                _ => here.distance(at) <= crate::guide_refs::STILL,
            };
            if same {
                self.canvas.dwell.set(None);
                return;
            }
            self.canvas.dwell_quiet.set(None);
        }
        let held = self
            .canvas
            .dwell
            .get()
            .filter(|d| d.key == key && vec2(here.x - d.from.0, here.y - d.from.1).length() <= crate::guide_refs::STILL);
        let mut dwell = held.unwrap_or(crate::guide_refs::Dwell { key, from: (here.x, here.y), start: now, marked: false });
        if dwell.progress(now) >= 1.0 && !dwell.marked {
            dwell.marked = true;
            let view = self.plan_key().unwrap_or(sc.level);
            let lines = target.lines(sc.m, sc.level, sc.m.guid(view));
            self.canvas.pins.borrow_mut().toggle(view, target, lines);
            self.canvas.dwell_quiet.set(Some((target.id(), here)));
        }
        self.canvas.dwell.set(Some(dwell));
    }

    /// The ring filling on `target`: a faint circle, then its arc, at the point or under the pointer on the edge. The
    /// plan is painted over this pass, so the ring itself is drawn after it (`dwell_view`).
    fn show_dwell(&self, sc: &Scene, q: (f32, f32), target: crate::guide_refs::PinTarget) {
        let Some(dwell) = self.canvas.dwell.get() else {
            self.canvas.dwell_view.set(None);
            return;
        };
        let now = self.canvas.now.get();
        if !dwell.filling(now) {
            self.canvas.dwell_view.set(None);
            return;
        }
        let center = match target {
            crate::guide_refs::PinTarget::Point { at, .. } => sc.screen(at),
            crate::guide_refs::PinTarget::Edge { .. } => pos(sc.p.clip_rect().min, q),
        };
        self.canvas.dwell_view.set(Some((center, dwell.progress(now))));
    }

    /// The marked references themselves: a point's halo, an edge's finite face, so a reference is seen before its ray.
    fn show_pins(&self, sc: &Scene) {
        let pins = self.canvas.pins.borrow();
        let hair = 1.0 / sc.p.pixels_per_point();
        sc.p.extend(pin_shapes(pins.at(sc.key), |q| sc.screen(q), hair));
    }

    /// The plan `key` names, filling `ui`: a level's own, or a plan view of one. What is built is on the plan's level; what is
    /// dimensioned, tagged and noted is in the plan itself.
    pub(crate) fn canvas(&mut self, ui: &mut Ui, key: Id) {
        // Clicks and drags; never the keyboard, which the shortcuts need.
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::CLICK | Sense::DRAG);
        let model = self.view_model();
        let level = model.plan_level(key).unwrap_or(key);
        let up = matches!(self.sheet, Sheet::Ceiling(_));
        let held = |id: Id| model.elements.contains_key(id) && self.canvas.geometry_first_in == Some((key, up));
        match self.tool {
            Tool::CutGeometry { uncut, target: Some(target) } if !held(target) => self.tool = Tool::CutGeometry { uncut, target: None },
            Tool::JoinGeometry { mode, first: Some(first) } if !held(first) => self.tool = Tool::JoinGeometry { mode, first: None },
            _ => {}
        }
        // Cutters can be absent from the drawing. Keep their outlines until the model or the target changes.
        let cut_candidates = match self.tool {
            Tool::CutGeometry { uncut, target: Some(target) } => {
                let base = &self.session.model;
                let cache = &mut self.canvas.cut_candidates;
                if cache.as_ref().is_none_or(|c| c.target != target || c.uncut != uncut || c.model.as_ptr() != Arc::as_ptr(base)) {
                    *cache = Some(CutCandidates {
                        model: Arc::downgrade(base),
                        target,
                        uncut,
                        candidates: Arc::new(project_geometry::cutters(base, target, uncut)),
                    });
                }
                cache.as_ref().map(|c| Arc::clone(&c.candidates))
            }
            _ => {
                self.canvas.cut_candidates = None;
                None
            }
        };
        let cut_candidates = cut_candidates.as_deref().map_or(&[][..], Vec::as_slice);
        // Only where the view stands: drawing the whole plan to read its view cost a tower's storey a drawing more.
        let fit = |w, h| render::plan_fit(&model, key, w, h, up);
        // Oriented to true north, the plan turns on screen.
        self.canvas.turn(key, render::view_angle(&model, key));
        let Some((view, local)) = self.canvas.navigate(ui, &response, rect, key, fit) else { return };
        // The marked references belong to this view and to the tool that was drawing when they were made.
        self.canvas.now.set(ui.input(|i| i.time));
        let tool = std::mem::discriminant(&self.tool);
        if self.canvas.pin_tool != Some(tool) || self.canvas.pin_view != Some(key) {
            self.canvas.guides_reset();
            // A new tool or view may mark again under a pointer that did not move; a finish keeps the guard.
            self.canvas.dwell_quiet.set(None);
            self.canvas.pin_tool = Some(tool);
            self.canvas.pin_view = Some(key);
        }
        // Where the pointer is, for the others in a Co-Work session.
        self.cowork_seen.pointer = local.map(|q| (key, view.mm(q)));
        // Clicks carry their modifiers even when no key event came with them, as a test's or a synthesized event's do.
        let mods = click_modifiers(ui);
        let shape = self.shape();
        let pipeline = self.card.canvas();
        // The window drawn on the processor moves the last drawing too, while a worker makes the next: making one each frame cost
        // a pan most of its frame.
        let processor = self.drawn_on_processor.is_some();
        let look = crate::retained::Look::now(ui.ctx(), &ui.painter_at(self.canvas.clip(rect)), rect.min, self.writing(), self.thin);
        let c = &mut self.canvas;
        c.cursor = local.map(|q| view.mm(q));
        // Screen points, not the view's own: a panel opening moves the view, and a pointer that has not moved with it
        // must not read as swept.
        c.pointer.set(local.map(|q| rect.min + vec2(q.0, q.1)));
        let d = match &pipeline {
            Some(pipeline) => c.drawing.moving(ui.ctx(), &model, key, view, up, Some(pipeline), look),
            None if processor => c.drawing.moving(ui.ctx(), &model, key, view, up, None, look),
            None => c.drawing.drawing(&model, key, view, up),
        };
        // What a drawing left out of scans' indexes, read on the worker and shown when it comes.
        let d = c.drawing.complete(ui.ctx(), &model, key, view, up, pipeline.as_ref(), look).unwrap_or(d);
        let d = Shown::new(d, view, rect.min);
        // What the pointer is over, for a snap reference to mark: the plan's picking, whichever tool is drawing.
        let picked = local.map(|q| d.pick_all(q, PICK)).unwrap_or_default();
        c.under_cursor = picked.clone();

        // What's under the cursor; Tab steps through it. (Without the app's input hook, as in
        // tests, egui moved the keyboard to a widget on that Tab: give it back.)
        let sketching = self.sketch.is_some();
        let join_under = |q: (f32, f32), mode: JoinMode, first: Option<Id>| -> Vec<Id> {
            let category = |id: Id| model.elements.get(id).map(Element::category);
            let first_category = first.and_then(category);
            let mut found: Vec<Id> = d
                .pick_all(q, PICK)
                .into_iter()
                .filter(|id| {
                    Some(*id) != first && !bimcraft_core::link::is_linked(*id) && model.elements.get(*id).is_some_and(Element::joinable)
                })
                .collect();
            // Reach an eligible wall behind a curtain wall and a floor under a previously picked wall.
            found.sort_by_key(|id| {
                (mode != JoinMode::Unjoin && !model.joins_geometry(*id), first_category.is_some() && category(*id) == first_category)
            });
            found
        };
        let cut_targets = |q, uncut: bool| {
            let mut found: Vec<Id> = d
                .pick_all(q, PICK)
                .into_iter()
                .filter(|id| {
                    // A toposolid of its own is cut too: by what digs into it.
                    let ground = matches!(model.elements.get(*id), Some(Element::Toposolid(t)) if t.host.is_none());
                    !bimcraft_core::link::is_linked(*id) && (ground || model.elements.get(*id).and_then(Element::void_cuts).is_some())
                })
                .collect();
            found.sort_by_key(|id| !uncut && model.curtain_refusal(*id).is_some());
            found
        };
        // A member of a group is picked as its group first; Tab steps on to the member (Revit's groups).
        // In Edit Group only the group's own pick (and with Add, only what may join it).
        let scope = self.session.group_scope();
        let pick_mode = self.group_pick.filter(|_| scope.is_some());
        let picks = |ids: &[Id], boxed: bool| crate::groups::picks(&model, ids, scope.as_ref(), pick_mode, boxed);
        let under = match (&self.tool, local) {
            (Tool::Modify, Some(q)) if !sketching => {
                let ranked = d.pick_all_ranked(q, PICK);
                let picked = picks(&ranked.iter().map(|(id, _)| *id).collect::<Vec<_>>(), false);
                // Shared nested instances (T6b) keep the drawing's order among themselves: the shallower first, then the nearest.
                let nested: Vec<Id> =
                    ranked.iter().map(|(id, _)| *id).filter(|id| matches!(model.elements.get(*id), Some(Element::Nested(_)))).collect();
                let ranked: BTreeMap<Id, f64> = ranked.into_iter().collect();
                let mut under = crate::chain::order_under(&model, key, view.mm(q), picked, &ranked);
                let slots: Vec<usize> = (0..under.len()).filter(|i| nested.contains(&under[*i])).collect();
                let kept: Vec<Id> = nested.into_iter().filter(|id| under.contains(id)).collect();
                for (slot, id) in slots.into_iter().zip(kept) {
                    under[slot] = id;
                }
                // Select Elements by Face: with nothing else under the pointer, the ground it is over, anywhere inside its
                // outline. Last, so a line of anything on the ground is picked before the ground.
                if self.select_by_face
                    && !matches!(self.sheet, Sheet::Ceiling(_))
                    && let Some((ground, _)) = model.face_in_plan(key, view.mm(q), false)
                    && matches!(model.elements.get(ground), Some(Element::Toposolid(_)))
                    && !under.contains(&ground)
                    && picks(&[ground], false).contains(&ground)
                {
                    under.push(ground);
                }
                // A room with a tag has no label of its own to click: Tab steps from the tag to it.
                let rooms: Vec<(Id, Id)> =
                    under.iter().filter_map(|tag| Some((*tag, crate::tagtypes::tagged_room(&model, *tag)?))).collect();
                for (tag, room) in rooms {
                    if !under.contains(&room)
                        && picks(&[room], false).contains(&room)
                        && let Some(at) = under.iter().position(|id| *id == tag)
                    {
                        under.insert(at + 1, room);
                    }
                }
                // On an area plan what it is for comes first: a line lying on a wall's face before the area round it, and
                // both before the wall, which Tab still reaches.
                if matches!(self.sheet, Sheet::Plan(_)) && bimcraft_core::areas::set_shown(&model, model.guid(key)).is_some() {
                    under.sort_by_key(|id| match model.elements.get(*id) {
                        Some(Element::AreaLine(_)) => 0,
                        Some(Element::Area(_)) => 1,
                        _ => 2,
                    });
                }
                revision_clouds_first(&model, &mut under);
                under
            }
            (Tool::CutGeometry { uncut, target: None }, Some(q)) => cut_targets(q, *uncut),
            (Tool::JoinGeometry { mode, first }, Some(q)) => join_under(q, *mode, *first),
            _ => Vec::new(),
        };
        // A dimension under the cursor: Tab steps through its segments before its element.
        let dim_under = under.iter().copied().find(|id| {
            matches!(model.elements.get(*id), Some(Element::Dimension(d))
                if matches!(d.kind, DimKind::Aligned | DimKind::Linear) && !d.alignment)
        });
        if under != c.under {
            (c.under, c.cycle) = (under.clone(), 0);
        }
        // Tab's chain stays while the pointer moves along it, and goes when it leaves or the view changes.
        c.chain_track(&under, key);
        // Without the app's input hook, as in a test, this frame's events still hold the Tab, so round it up here too.
        let (tab, face) = ui.input(|i| {
            let mut found = (false, false);
            if local.is_none() {
                return found;
            }
            for e in &i.events {
                if let Event::Key { key: Key::Tab, pressed: true, modifiers, .. } = e {
                    if modifiers.shift {
                        found.1 = true;
                    } else {
                        found.0 = true;
                    }
                }
            }
            found
        });
        if tab || face {
            ui.ctx().memory_mut(|m| {
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
        }
        // The tools whose chain Shift+Tab steps a wall's three lines for; for any other, Shift+Tab is Tab.
        let chain = matches!(
            self.tool,
            Tool::Wall(_)
                | Tool::DetailLine(_)
                | Tool::SketchLine(_)
                | Tool::Railing(_)
                | Tool::Mass(_)
                | Tool::Move(_)
                | Tool::Copy(_)
                | Tool::Column
                | Tool::Run(..)
        );
        let face = std::mem::take(&mut self.face_cycle) || face;
        // Shift+Tab is the backwards step, whichever way the key reached the canvas.
        let shift_tab = face;
        let tabbed = std::mem::take(&mut self.tab_cycle) || tab || (face && !chain);
        // On a temporary dimension's grip, Tab is the grip's.
        let tabbed = !self.witness_tab(ui, tabbed) && tabbed;
        // And so on a placed dimension's.
        let tabbed = !self.placed_witness_tab(&model, &view, key, local, tabbed) && tabbed;
        let c = &mut self.canvas;
        // Drawing a stair outside the rules, Tab takes the nearest stair that fits: its riser, tread and width. That Tab is the
        // stair's, not a wall face's.
        let mut stair_tabbed = false;
        // A witness line being dragged, Tab steps through what it may measure to under the pointer.
        let witnessing = matches!(c.drag, Some(Drag::Witness { .. }));
        if tabbed && witnessing {
            c.witness_tab.1 += 1;
        }
        let tabbed = tabbed && !witnessing;
        if tabbed
            && matches!(self.tool, Tool::Stair(_))
            && let Some((riser, tread, width)) = self.stair_offer.take()
        {
            let units = self.session.model.units;
            (self.stair_riser, self.stair_tread, self.stair_width) = (units.length(riser), units.length(tread), units.length(width));
            stair_tabbed = true;
        }
        // Area lines' Pick Walls: Tab takes the run of walls joined end to end, and again the one wall.
        if tabbed && self.tool == Tool::AreaWalls {
            self.areas.chain = !self.areas.chain;
        }
        // A dimension being picked or edited: Tab steps through the references of the element under the cursor, so the one a
        // click takes is seen first: its corners and ends, and its faces and centre lines.
        let reference_refs: Option<Vec<Reference>> = match (&self.dimension_refs_edit, &self.tool) {
            (Some(edit), _) => Some(edit.refs.clone()),
            (None, Tool::Dimension(_, refs)) => Some(refs.clone()),
            _ => None,
        };
        let mut reference_context: Option<(Id, Vec<Reference>)> = None;
        // How many of them are the element's own lines, which a click takes without Tab; the others are its family's parts.
        let mut reference_own = 0;
        self.dimension_reference_preview = None;
        if let (Some(q), Some(refs)) = (local, reference_refs) {
            let near = 2.0 * f64::from(PICK) / view.scale;
            reference_context = dimension_target(&model, &d, &view, q, &refs, self.dim_prefer)
                .map(|id| (id, dimension_references(&model, &refs, id, view.mm(q), near, self.dim_prefer)))
                .filter(|(_, c)| !c.is_empty());
            reference_own = reference_context.as_ref().map_or(0, |(_, c)| c.len());
            let click = reference_context.as_ref().and_then(|(_, c)| c.first().copied());
            // Past its own lines, or where none is near, Tab steps into its family.
            let inside = self.dimension_reference_hover.map(|(id, _)| id);
            if tabbed || inside.is_some() {
                let p = view.mm(q);
                let parts = |id: Id| dimension_parts(&model, &refs, id, p, near).collect::<Vec<_>>();
                let opening = |id: Id| matches!(model.elements.get(id), Some(Element::Door(_) | Element::Window(_)));
                if let Some((id, c)) = reference_context.as_mut().filter(|(id, _)| model.wall(*id).is_none()) {
                    let more: Vec<Reference> = parts(*id).into_iter().filter(|r| !c.contains(r)).collect();
                    c.extend(more);
                } else {
                    // Between a door's or a window's sides a click takes its wall, or nothing; Tab, what is under the pointer in it,
                    // then its own lines, then the wall's others.
                    let wall = reference_context.is_some();
                    let under = inside.into_iter().chain(d.pick_all_measured(q, PICK)).filter(|id| !wall || opening(*id));
                    if let Some((id, mut c)) = under.map(|id| (id, parts(id))).find(|(_, c)| !c.is_empty()) {
                        if opening(id) {
                            c.extend(dimension_references(&model, &refs, id, p, near, self.dim_prefer));
                        }
                        c.extend(reference_context.take().into_iter().flat_map(|(_, own)| own.into_iter().skip(1)));
                        reference_own = 0;
                        reference_context = Some((id, c));
                    }
                }
            }
            self.dimension_reference_preview = click.or_else(|| dimension_choice(&model, &refs, None, view.mm(q), near, self.dim_prefer));
        }
        if self
            .dimension_reference_hover
            .as_ref()
            .is_some_and(|(id, r)| !reference_context.as_ref().is_some_and(|(held, cands)| held == id && cands.contains(r)))
        {
            self.dimension_reference_hover = None;
        }
        let mut reference_tabbed = false;
        if tabbed && let Some((id, candidates)) = &reference_context {
            let held = self.dimension_reference_hover.filter(|(held, _)| held == id).map(|(_, r)| r);
            self.dimension_reference_hover = tab_on(candidates, held, reference_own).map(|r| (*id, r));
            reference_tabbed = true;
        }
        if self.dimension_segment_hover.is_some_and(|(id, _)| Some(id) != dim_under) {
            self.dimension_segment_hover = None;
        }
        let mut segment_tabbed = false;
        if !reference_tabbed
            && tabbed
            && let Some(id) = dim_under
            && let Some(Element::Dimension(d)) = model.elements.get(id)
        {
            let (_, st) = model.stations(d);
            let count = st.len().saturating_sub(1);
            if count > 0 {
                let at = local.map(|q| model.dimension_segment_at(d, view.mm(q))).unwrap_or(0).min(count - 1);
                let next = match self.dimension_segment_hover {
                    Some((held, i)) if held == id => (i + 1) % count,
                    _ => at,
                };
                self.dimension_segment_hover = Some((id, next));
                segment_tabbed = true;
            }
        }
        // Pick Walls: Tab lights the chain of walls joined end to end with the wall under the pointer, as Revit's "Chain of
        // walls or lines"; Tab again goes back to the wall alone, and the chain goes when the pointer leaves it.
        let mut pick_tabbed = false;
        if sketching
            && self.tool == Tool::SketchPick
            && !reference_tabbed
            && !segment_tabbed
            && let Some(sk) = self.sketch.as_mut()
        {
            let wall = c.under_cursor.iter().copied().find(|id| model.wall(*id).is_some());
            let lit = |sk: &crate::sketch::Sketch| wall.is_some_and(|id| sk.pick_chain.iter().any(|(w, _)| *w == id));
            if !sk.pick_chain.is_empty() && !lit(sk) {
                sk.pick_chain.clear();
                self.status = Status::default();
            }
            if tabbed && let Some(id) = wall {
                if sk.pick_chain.is_empty() {
                    let chain = bimcraft_core::chain::wall_chain(&model, id);
                    if chain.len() > 1 {
                        self.status = Status {
                            text: tf("Chain of walls or lines: {} walls. Click to pick them all.", &[&chain.len().to_string()]),
                            error: false,
                            folders: Vec::new(),
                        };
                        sk.pick_chain = chain;
                    }
                } else {
                    sk.pick_chain.clear();
                    self.status = Status::default();
                }
                pick_tabbed = true;
            }
        }
        // In a sketch, Tab lights the tangent chain of the lines under the pointer, then each line on its own.
        let mut sketch_tabbed = false;
        if sketching
            && self.tool == Tool::Modify
            && tabbed
            && !reference_tabbed
            && !segment_tabbed
            && !self.outline_pending
            && let Some(sk) = self.sketch.as_mut()
        {
            sk.chain_tab(local.map(|q| view.mm(q)), f64::from(PICK) / view.scale, shift_tab);
            let n = sk.chain_length();
            if n > 1 {
                (self.chain_note, self.status) = crate::chain_said(crate::chain::status(n, sk.chain_truncated()));
            } else if !self.status.error {
                self.status = Status::default();
            }
            sketch_tabbed = sk.chain_active;
        }
        // A ramp selected alone: Tab steps through its flights and landings, each picked on its own for Properties.
        if tabbed
            && !reference_tabbed
            && !segment_tabbed
            && self.tool == Tool::Modify
            && let [id] = self.selection.as_slice()
            && let Some(Element::Ramp(r)) = model.elements.get(*id)
        {
            let n = bimcraft_core::ramps::pieces(&model, r).len();
            if n > 1 {
                let next = match c.ramp_part {
                    Some((held, i)) if held == *id => (i + 1) % n,
                    _ => 0,
                };
                c.ramp_part = Some((*id, next));
                segment_tabbed = true;
            }
        }
        // On a curtain wall that's selected and under the cursor, Tab goes through its parts there; else through what's under it.
        let free = self.tool == Tool::Modify;
        let on_cursor = c.under.get(c.cycle % c.under.len().max(1)).copied();
        let parts = local.filter(|_| tabbed && !reference_tabbed && !segment_tabbed && !sketch_tabbed).and_then(|q| {
            let id = crate::curtain::tab_wall(&model, &self.selection, &c.under, on_cursor, free)?;
            crate::curtain::parts_under(&model, &self.curtain_laid.of(&model, id), key, id, view.mm(q), view.scale)
        });
        // On a framed wall, Tab goes through its members the cut plane crosses there, nearest first.
        let members = local.filter(|_| parts.is_none() && tabbed && !reference_tabbed && !segment_tabbed && !sketch_tabbed).and_then(|q| {
            let id = crate::framing_members::tab_wall(&model, &self.selection, on_cursor, free)?;
            let reach = f64::from(PICK) / view.scale;
            let list = crate::framing_members::in_plan(&model, id, view.mm(q), model.plan_range(key).cut, reach);
            (!list.is_empty()).then_some((id, list))
        });
        // On the railing that's selected and under the cursor, Tab goes through its rails, posts, balusters and panels there.
        let railing_parts = local.filter(|_| tabbed && !reference_tabbed && !segment_tabbed && !sketch_tabbed).and_then(|q| {
            let id = crate::railingtype::railing_alone(&model, &self.selection).filter(|id| c.under.contains(id))?;
            let Some(Element::Railing(rl)) = model.elements.get(id) else { return None };
            let list = bimcraft_core::railings::parts_near(&model, rl, view.mm(q), f64::from(PICK) / view.scale);
            (!list.is_empty()).then_some((id, list))
        });
        // On the toposolid that's selected alone (or alone under the cursor, with nothing selected), Tab goes through its
        // contour label lines there, then on to what else is under the cursor.
        let label_lines = local.filter(|_| tabbed && !reference_tabbed && !segment_tabbed && !sketch_tabbed).and_then(|q| {
            let id = crate::site::labelled_toposolid(&model, &self.selection, &c.under, on_cursor, free)?;
            let Some(Element::Toposolid(t)) = model.elements.get(id) else { return None };
            let list = bimcraft_core::site::contours::labels_near(t, view.mm(q), f64::from(PICK) / view.scale);
            (!list.is_empty()).then_some((id, list))
        });
        let label_next = label_lines.as_ref().and_then(|(id, list)| crate::site::next_label(self.site.label_picked, *id, list));
        if let (Some((id, _)), Some(next)) = (&label_lines, label_next) {
            self.site.label_picked = Some(next);
            self.selection = vec![*id];
        } else if let Some((id, list)) = railing_parts {
            self.railing_tab(id, &list);
        } else if let Some((id, list)) = parts {
            self.curtain_part = crate::curtain::next_part(self.curtain_part, id, &list);
            self.curtain_more.clear();
            if self.curtain_part.is_some() {
                self.selection = vec![id];
            }
        } else if let Some((id, list)) = members {
            self.framing_member = crate::framing_members::next_member(self.framing_member.as_ref(), id, &list);
            if self.framing_member.is_some() {
                self.selection = vec![id];
            }
        } else if tabbed
            && !reference_tabbed
            && !segment_tabbed
            && free
            && !sketching
            && !self.canvas.chain_active
            && let Some(q) = local
            && self.pattern_tab(&model, view.mm(q), |id| {
                render::pattern_line_at(&model, key, id, view.mm(q), f64::from(PICK) / view.scale).is_some()
            })
        {
            // The pattern of the element selected, picked by the line of it there.
        } else if tabbed && !reference_tabbed && !segment_tabbed && !pick_tabbed && !self.canvas.under.is_empty() {
            let c = &mut self.canvas;
            // In Modify, Tab lights a line's tangent chain first, then the line, then the next line's, and so on: the
            // category of each line keeps its chain to itself (a detail line never joins a wall). Elements under a line
            // (a door, a window, a group) stay candidates too, so Tab reaches both the chain and what lies beneath it.
            if self.tool == Tool::Modify && !self.outline_pending && !sketching && self.roof_edge_edit.is_none() {
                let drawn: std::collections::BTreeSet<Id> = d.owners.iter().flatten().copied().collect();
                if !c.chain_active {
                    let list = crate::chain::plan_candidates(&model, key, &under, &drawn, 64);
                    c.chain_start(list, key, shift_tab);
                } else {
                    c.chain_advance(shift_tab);
                }
                if let Some(candidate) = c.chain_candidates.get(c.chain_index) {
                    if candidate.is_chain() {
                        let n = candidate.members().len();
                        (self.chain_note, self.status) = crate::chain_said(crate::chain::status(n, candidate.truncated()));
                    } else {
                        (self.chain_note, self.status) = crate::chain_said(crate::chain::element_status(&model, candidate.seed()));
                    }
                }
            } else {
                c.cycle = (c.cycle + 1) % c.under.len();
            }
        }
        // Tab steps the reading's fields; before the first point there are none, so it steps the wall's three references
        // under the pointer — its exterior face, its centre line and its interior face. Shift+Tab steps those three
        // anytime, mid-chain and while a number is typed too, so a wall face is never lost to the fields' key.
        let typing = !self.typed_length.trim().is_empty() || !self.drawing.other.trim().is_empty();
        let faces = face || (tabbed && self.base().is_none());
        let mut wall_tabbed = false;
        if faces
            && !stair_tabbed
            && !reference_tabbed
            && !segment_tabbed
            && (!typing || face)
            && !ui.ctx().egui_wants_keyboard_input()
            && chain
            && self.typed_fields() == 0
            && let Some(id) =
                self.canvas.under_cursor.iter().copied().find(|id| model.wall(*id).is_some_and(|w| model.straight_at(w, level)))
        {
            // The face the cycle starts from: the one it holds, else the wall's line nearest the pointer. Shift is also
            // the square modifier, so the pick shown while the key is down is squared off the wall; the nearest line is
            // asked again without it, or the first press would start from the middle instead of moving.
            let nearest = local.and_then(|q| {
                let f = self.snap(&model, level, &view, q, &[], false);
                (f.source == Some(id)).then(|| f.face.unwrap_or(Face::Centre))
            });
            let now = match self.canvas.wall_face {
                Some((held, face)) if held == id => face,
                _ => nearest.unwrap_or(Face::Centre),
            };
            let next = match now {
                Face::Left => Face::Centre,
                Face::Centre => Face::Right,
                _ => Face::Left,
            };
            self.canvas.wall_face = Some((id, next));
            wall_tabbed = true;
        }
        // While a rectangle is drawn, Tab moves between its width and its height; a line's or a wall's, its length and its angle.
        // From Idle the first Tab arms the length (nothing is typed yet, so there is nothing to move away from); after
        // that it swaps, and the field it moves onto is selected, so the first digit replaces rather than appends.
        if tabbed && !wall_tabbed && !stair_tabbed && !sketch_tabbed && (self.typed_fields() == 2 || self.line_angle_field()) {
            if self.drawing.armed {
                std::mem::swap(&mut self.typed_length, &mut self.drawing.other);
                self.drawing.field = 1 - self.drawing.field.min(1);
            }
            self.drawing.armed = true;
            self.drawing.selected = true;
        }
        if tabbed && self.tool == Tool::Keynote && self.keynote_of_place().is_none() {
            self.keynote_whole = !self.keynote_whole;
        }
        let material = self.material_tag_in_hand(key);
        // The element whose lines Tab is stepping through, which may not be the one a click without Tab takes.
        let inside_family = self.dimension_reference_hover.map(|(id, _)| id);
        let keynote = (self.tool == Tool::Keynote && self.keynote_of_place().is_none()).then_some(self.keynote_whole);
        // Join Roofs: the roof selected, which runs into the one clicked.
        let joining = if self.tool == Tool::JoinRoofs { self.selected_roof() } else { None };
        // Over a selected dimension's grip, the grip is what a press takes: it lights, and nothing under it.
        let grip = local.and_then(|q| self.placed_witness_at(&model, &view, key, q)).map(|(.., of, which)| (of, which));
        // So over a temporary dimension's, and while a witness line is dragged: the line it goes to is lit then.
        let revision_region = self.revision_region_gripped(&model, key, &d);
        let on_revision_grip = |at| revision_region.is_some_and(|region| region.hits_grip(&view, rect, at));
        let on_grip = grip.is_some()
            || revision_region.is_some() && self.revision_cloud_grip.is_some()
            || self.tool == Tool::Modify
                && local.is_some_and(|q| self.canvas.witnesses.on_grip(pos(rect.min, q)) || on_revision_grip(pos(rect.min, q)));
        let rehosting = self.rehosting_component();
        let c = &mut self.canvas;
        // How near the cursor a dimension's reference line must be, mm.
        let near = 2.0 * f64::from(PICK) / view.scale;
        // What the tool in hand would take at pixel `q`: under the cursor for the highlight, under
        // the press for a click, which the hand may have left by the time the button came up.
        // (Modify, here, is what is drawn nearest; Tab cycles through what is under the cursor.)
        let tool = self.tool.clone();
        let dormer_sides = self.dormer_cut.picks.has_roofs();
        // Walls' Outline open: with Ctrl the wall under the pointer is what a click picks for it; without it the
        // sketch's lines are picked as Modify picks them.
        let outline_walls = self.outline_pending && (mods.ctrl || mods.command);
        let dim_prefer = self.dim_prefer;
        let refs_edited = self.dimension_refs_edit.as_ref().map(|e| e.refs.clone());
        let under_at = |q: (f32, f32)| {
            if outline_walls {
                return d.pick_all(q, PICK).into_iter().find(|id| model.wall(*id).is_some());
            }
            if let Some(refs) = &refs_edited {
                return inside_family.or_else(|| dimension_target(&model, &d, &view, q, refs, dim_prefer));
            }
            match &tool {
                Tool::Modify if sketching => None,
                Tool::Modify => {
                    let mut found = picks(&d.pick_all(q, PICK), false);
                    revision_clouds_first(&model, &mut found);
                    found.first().copied()
                }
                Tool::SketchPick => d.pick(q, PICK).filter(|id| model.wall(*id).is_some()),
                // An area line may lie on the wall already: the wall under it all the same.
                Tool::AreaWalls => d.pick_all(q, PICK).into_iter().find(|id| model.wall(*id).is_some()),
                // A line to draw along, or to round.
                Tool::DetailLine(_)
                | Tool::Wall(_)
                | Tool::SketchLine(_)
                | Tool::ReferencePlane(_)
                | Tool::Grid(_)
                | Tool::RoomSeparator(_)
                    if shape == draw::Shape::PickLines =>
                {
                    d.pick_all(q, PICK).into_iter().find(|id| draw::element_curve(&model, *id).is_some())
                }
                Tool::Wall(_) if shape == draw::Shape::Fillet => {
                    d.pick_all(q, PICK).into_iter().find(|id| model.wall(*id).is_some_and(|w| w.arc == 0.0))
                }
                Tool::DetailLine(_) if shape == draw::Shape::Fillet => {
                    d.pick_all(q, PICK).into_iter().find(|id| draw::drafted(&model, *id))
                }
                Tool::Split => d.pick_all(q, PICK).into_iter().find(|id| model.wall(*id).is_some() || draw::drafted(&model, *id)),
                Tool::CutGeometry { uncut, target: None } => cut_targets(q, *uncut).first().copied(),
                Tool::CutGeometry { target: Some(_), .. } => {
                    project_geometry::pick(cut_candidates, view.mm(q), f64::from(PICK) / view.scale)
                }
                Tool::JoinGeometry { mode, first } => join_under(q, *mode, *first).first().copied(),
                Tool::Trim(_) | Tool::Offset => {
                    d.pick_all(q, PICK).into_iter().find(|id| model.wall(*id).is_some() || draw::drafted(&model, *id))
                }
                Tool::Vertex { .. } => d.pick_all(q, PICK).into_iter().find(|id| draw::drafted(&model, *id)),
                Tool::TrimTo { boundary: None, .. } => {
                    d.pick_all(q, PICK).into_iter().find(|id| draw::element_curve(&model, *id).is_some())
                }
                // Not the boundary itself, which what is trimmed may run over.
                Tool::TrimTo { boundary: Some(first), .. } => {
                    d.pick_all(q, PICK).into_iter().find(|id| id != first && (model.wall(*id).is_some() || draw::drafted(&model, *id)))
                }
                // A component's new host: a wall, else an upright reference plane; with neither, the face under the point.
                Tool::PickNewHost => {
                    let under = d.pick_all(q, PICK);
                    let plane = |id: &Id| matches!(model.elements.get(id), Some(Element::RefPlane(p)) if p.upright());
                    let wall = under.iter().copied().find(|id| model.wall(*id).is_some());
                    wall.or_else(|| under.into_iter().find(|id| rehosting && plane(id)))
                }
                Tool::Door | Tool::Window => d.pick(q, PICK).filter(|id| model.wall(*id).is_some()),
                Tool::Demolish | Tool::Linework => d.pick(q, PICK),
                // Search all candidates: a non-alignable annotation must not hide a model edge.
                Tool::Align(Some(_)) if sketching => None,
                Tool::Align(reference) => d.pick_all(q, PICK).into_iter().find(|id| {
                    (reference.is_none() || !bimcraft_core::link::is_linked(*id))
                        && alignment_line(&model, key, *id, view.mm(q), near, reference.is_some()).is_some()
                }),
                Tool::Mirror { draw: false, .. } => d.pick(q, PICK).filter(|id| !model.reference_lines(*id).is_empty()),
                // A path to follow: a wall, a grid, a reference plane, a line or a run.
                Tool::Array(crate::array::Step::Path) => {
                    d.pick_all(q, PICK).into_iter().find(|id| bimcraft_core::array::line_of(&model, *id).is_some())
                }
                // Something to measure to: with a line parallel to the first one picked, or for an angle,
                // one across it.
                // A link's walls too, as Revit measures into a link: the command keeps the link and the wall's GUID there.
                Tool::Dimension(_, refs) => inside_family.or_else(|| dimension_target(&model, &d, &view, q, refs, dim_prefer)),
                Tool::Angular(refs) if refs.len() < 2 => d
                    .pick_all(q, PICK)
                    .into_iter()
                    .find(|id| reference_for(&model, DimKind::Angular, refs.first(), *id, view.mm(q), near).is_some()),
                Tool::Round(kind, picked) if picked.is_empty() => {
                    d.pick_all(q, PICK).into_iter().find(|id| bimcraft_core::dims::round_at(&model, *id, view.mm(q), *kind).is_some())
                }
                // An arc length's points, on its arc.
                Tool::Round(DimKind::ArcLength, picked) => picked.first().and_then(|arc| {
                    d.pick_all(q, PICK).into_iter().find(|id| bimcraft_core::dims::arc_point(&model, arc, *id, view.mm(q), near).is_some())
                }),
                // What an elevation would look at: a straight wall, a line, a slab's edge, the project's or a link's.
                Tool::Elevation => {
                    d.pick_all(q, PICK).into_iter().find(|id| bimcraft_core::elevation::reference(&model, *id, view.mm(q)).is_some())
                }
                // What a spot elevation would read.
                Tool::Spot => model.spot_host(level, view.mm(q)),
                // The floor or roof a spot slope would read.
                Tool::SpotSlope => model
                    .spot_host(level, view.mm(q))
                    .filter(|id| matches!(model.elements.get(*id), Some(Element::Floor(_) | Element::Roof(_)))),
                // With nothing under the pointer, the room whose floor it is.
                Tool::Tag => match d.pick(q, PICK) {
                    // One tag to a room: with the pointer where the last click left it, no second is offered.
                    Some(id) => Some(id).filter(|id| model.anchor(*id).is_some() && !model.room_has_tag(*id, key, level)),
                    None => model.room_to_tag(key, level, view.mm(q)),
                },
                // What has a material there to name, whatever is drawn over it.
                Tool::MaterialTag => d
                    .pick_all(q, PICK)
                    .into_iter()
                    .filter(|id| !matches!(model.elements.get(id), Some(Element::Tag(_))))
                    .find(|id| crate::tagtypes::material_tag_at(&model, &material, *id, key, view.mm(q)).is_ok()),
                // What has a number, or something to keep one.
                Tool::Keynote => keynote.and_then(|whole| {
                    let on = |id: &Id| crate::keynote_tool::keynote_at(&model, &material, *id, key, view.mm(q), whole).is_some();
                    let under = d.pick_all(q, PICK);
                    let found = under.iter().copied().find(on);
                    found.or_else(|| under.into_iter().find(|id| crate::keynote_tool::is_detail(&model, *id)))
                }),
                // A framed host, the one the callout started on once it has.
                Tool::FramingCallout(Some((host, _))) => Some(*host),
                Tool::FramingCallout(None) | Tool::FramingTag => {
                    let run = matches!(tool, Tool::FramingCallout(_));
                    let framed = |id: &Id| {
                        run && bimcraft_core::truss::callout::is_run(&model, *id)
                            || bimcraft_core::framing::tags::framing(&model, *id).is_some()
                    };
                    d.pick_all(q, PICK).into_iter().find(framed)
                }
                // A linked model's element (its link gives the coordinates) or a CAD drawing.
                Tool::Acquire => d
                    .pick_all(q, PICK)
                    .into_iter()
                    .find(|id| bimcraft_core::link::is_linked(*id) || matches!(model.elements.get(id), Some(Element::CadImport(_)))),
                // What a spot coordinate's elevation would read.
                Tool::SpotCoordinate(None) => model.spot_host(level, view.mm(q)),
                Tool::Attach => {
                    d.pick_all(q, PICK).into_iter().find(|id| matches!(model.elements.get(id), Some(Element::Roof(_) | Element::Floor(_))))
                }
                // A roof the selected one can run into, by its edge or anywhere over it.
                Tool::JoinRoofs => joining.and_then(|roof| {
                    d.pick_all(q, PICK)
                        .into_iter()
                        .find(|id| model.roof_join_refusal(roof, *id).is_none())
                        .or_else(|| model.roof_to_join_at(level, view.mm(q), roof))
                }),
                // Connect Into: a run of a carrier to join into.
                Tool::ConnectInto(_) => d
                    .pick_all(q, PICK)
                    .into_iter()
                    .find(|id| model.elements.get(*id).and_then(bimcraft_core::routing::preference::routed).is_some()),
                // What can dig the ground: anything else under the cursor is passed over.
                Tool::Excavate(ground, _) => {
                    let host = model.guid(*ground);
                    d.pick_all(q, PICK).into_iter().find(|id| bimcraft_core::site::excavate::refusal(&model, *ground, host, *id).is_none())
                }
                // What a hanger would hold: a run or a unit, under whatever is drawn over it; a run anywhere across it.
                Tool::Fixture("hanger") => {
                    d.pick_all(q, PICK).into_iter().find(|id| model.hanger_refusal(model.guid(*id)).is_none()).or_else(|| {
                        model.run_to_hang_at(view.mm(q), &|id| !bimcraft_core::link::is_linked(id) && d.owners.contains(&Some(id)))
                    })
                }
                Tool::Dormer => model.roof_at(level, view.mm(q)),
                Tool::RoofEdge { .. } if !sketching => model.roof_edge(level, view.mm(q), f64::from(PICK) / view.scale).map(|(id, _)| id),
                Tool::DormerCut => d.pick_all(q, PICK).into_iter().find(|id| dormer_sides && model.wall(*id).is_some()),
                Tool::Railing(path) if path.is_empty() => {
                    d.pick_all(q, PICK).into_iter().find(|id| matches!(model.elements.get(id), Some(Element::Stair(_) | Element::Ramp(_))))
                }
                _ => None,
            }
        };
        let hovered = match (&tool, local) {
            (Tool::Modify, Some(_)) if !self.outline_pending => c.chain_seed().or_else(|| c.under.get(c.cycle).copied()),
            (Tool::JoinGeometry { .. } | Tool::CutGeometry { target: None, .. }, Some(_)) => c.under.get(c.cycle).copied(),
            (_, Some(q)) => under_at(q),
            _ => None,
        }
        // A witness line's grip being dragged marks what it goes to itself.
        .filter(|_| self.roof_edge_edit.is_none() && !c.witnesses.held());
        // A selected camera's grips and line are over the plan: hovered, they keep the camera under the pointer.
        let camera_hover = match (self.tool == Tool::Modify && !self.outline_pending, local) {
            (true, Some(q)) => camera_gripped_view(
                &model,
                &self.selection,
                &self.tool,
                self.outline_pending,
                self.sketch.is_some(),
                matches!(self.sheet, Sheet::Ceiling(_)),
                key,
            )
            .and_then(|(id, _)| render::camera_part_at(&model, key, &view, q).filter(|(hit, _)| *hit == id).map(|(hit, _)| hit)),
            _ => None,
        };
        let hovered = camera_hover.or(hovered).filter(|_| !on_grip && !witnessing);
        // Pick Walls' chain lights as Tab's chain does.
        let chain_members = match self.sketch.as_ref().filter(|sk| tool == Tool::SketchPick && !sk.pick_chain.is_empty()) {
            Some(sk) => sk.pick_chain.iter().map(|(id, _)| *id).collect(),
            None => c.chain_members(),
        };
        if !self.passive {
            let picking = matches!(tool, Tool::SweepWalls { .. });
            let wall = local.filter(|_| picking).and_then(|q| d.pick_all(q, PICK).into_iter().find(|id| model.wall(*id).is_some()));
            self.camera_hover_plan(&model, &view, local, wall);
        }
        self.dormer_hover_plan(level, local.map(|q| view.mm(q)), hovered, 1.0 / view.scale);

        // While a note is written here, the pointer is its editor's.
        let writing = self.writing_in(key);
        // The connectors of what is selected alone, or of what the pointer is over while a pipe is drawn; a press on one draws from it.
        self.press_connector(ui, &response, &|q| P2(q[0], q[1]));
        let on_plan = |q: bimcraft_core::view3d::P3| Some(pos(rect.min, view.px(P2(q[0], q[1]))));
        let over = if crate::route_draw::routes(&tool) {
            let part = |q| d.pick_all(q, PICK).into_iter().find(|id| matches!(model.elements.get(*id), Some(Element::Component(_))));
            let look = |q| bimcraft_core::snap::symbol_side(&model, key, view.mm(q)).map(|u| u.id);
            local.and_then(|q| look(q).or_else(|| part(q)))
        } else {
            hovered
        };
        let connectors =
            self.connector_marks(ui, &model, over.filter(|_| !writing), Some(bimcraft_core::graphics::scale_of(&model, key)), &on_plan);
        let mut crop = self.crop_grips(ui, &response, rect, &view, key);
        // A ceiling plan isn't cropped, nor is its annotation.
        if !matches!(self.sheet, Sheet::Ceiling(_)) {
            crop.extend(self.annotation_grips(ui, &response, rect, &view, key));
        }
        let callout = self.callout_grips(ui, &response, rect, &view, key);
        let dragged = self.sketch_drag(ui, &response, rect, &view, level);
        self.canvas.found.set(None);
        self.grip_drag(ui, &response, rect, &view, level);
        self.stair_grip_drag(ui, &response, rect, &view, level);
        self.line_grip_drag(ui, &response, rect, &view, level);
        self.adaptive_grip_drag(ui, &response, rect, &view, level);
        self.view_grip_drag(ui, &response, rect, &view);
        self.spot_grip_drag(ui, &response, rect, &view, level);
        self.tag_leader_drag(ui, &response, rect, &view, (level, key));
        self.image_grip_drag(ui, &response, rect, &view, key, None);
        self.note_grip_press(ui, &response);
        self.scope_box_grip_drag(ui, &response, rect, &view, level);
        let resizing_revision = self.revision_region_grip_drag(&response, &model, level, &view, rect, revision_region);
        self.array_grip_drag(ui, &response, rect, &view);
        self.camera_grip_drag(ui, &response, rect, &view, level, key);
        let dragged = self.framing_grip_drag(ui, &response, rect, &view) || dragged;
        let dragged = self.shape_grip_drag(ui, &response, rect, &view, level) || dragged;
        let ceiling = matches!(self.sheet, Sheet::Ceiling(_));
        let dragged = self.dimension_text_drag(ui, &response, rect, &view, key, ceiling, &model) || dragged;
        let dragged = self.witness_drag(ui, &response, rect, &view, &d) || dragged;
        let dragged = resizing_revision || dragged;
        // A drag from an element moves the selection; from empty floor, it draws a selection box. Walls' Outline's open
        // panel takes every drag as a box over the walls it picks.
        // Underlay Settings' Move or Rotate is picking here: the view's own clicks and drags wait.
        let picking = self.underlay_edit.is_some();
        if response.drag_started_by(PointerButton::Primary)
            && self.tool == Tool::Modify
            && self.canvas.drag.is_none()
            && self.canvas.framing_grip.is_none()
            && self.canvas.dimension_text_drag.is_none()
            && !self.over_dimension_control
            && self.roof_edge_edit.is_none()
            && (!sketching || outline_walls)
            && !writing
            && !picking
            && self.canvas.crop_drag.is_none()
            && self.canvas.callout_drag.is_none()
            && self.canvas.callout_mark_drag.is_none()
            && self.canvas.grip.is_none()
            && !self.canvas.witnesses.held()
            && self.canvas.view_grip.is_none()
            && self.canvas.stair_grip.is_none()
            && self.drawing.grip.is_none()
            && self.adaptive_grip.is_none()
            && self.spot_grip.is_none()
            && self.tag_grip.is_none()
            && self.image_grip.is_none()
            && self.note_grip.is_none()
            && self.scope_box_grip.is_none()
            && !resizing_revision
            && self.array_grip.is_none()
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let o = (o.x - rect.min.x, o.y - rect.min.y);
            self.canvas.prior = None;
            if outline_walls || self.ac.marquee {
                self.canvas.drag = Some(Drag::Box(o));
            } else if let Some((id, _, reference, grip)) = self.placed_witness_at(&model, &view, key, o) {
                self.canvas.witness_tab = (None, 0);
                self.canvas.drag = Some(match grip {
                    Grip::Target => Drag::Witness { id, key, reference },
                    Grip::Gap => Drag::WitnessGap { id, key, reference },
                });
            } else {
                // A camera's mark is never moved as a whole by a drag from its body, name or line: grips move one point
                // or the line (handled before this), and a press on any other camera mark starts no move or box.
                let on_camera_mark = render::camera_at(&model, key, &view, o).is_some()
                    || d.pick(o, PICK).is_some_and(|id| matches!(model.elements.get(id), Some(Element::View3D(v)) if v.camera.is_some()))
                    || render::camera_part_at(&model, key, &view, o)
                        .is_some_and(|(id, part)| part == render::CameraPart::Line || self.selection.as_slice() == [id]);
                if !on_camera_mark {
                    self.canvas.drag = Some(match d.pick(o, PICK) {
                        Some(id) => {
                            self.grab(id);
                            let base = self.snap_point(&model, level, &view, o, &[], false);
                            Drag::Move { base }
                        }
                        None => Drag::Box(o),
                    });
                }
            }
        }
        // A box egui drags no more, its view left with the button down, is no box when the view comes back.
        if matches!(self.canvas.drag, Some(Drag::Box(_))) && !response.dragged() && !response.drag_stopped() {
            self.canvas.drag = None;
        }
        let at = ui.input(|i| i.pointer.latest_pos()).map(|p| (p.x - rect.min.x, p.y - rect.min.y));
        // What the box would take, were it let go here: found as it is on release (below).
        self.canvas.boxed = match (self.canvas.drag, at) {
            (Some(Drag::Box(from)), Some(q)) if from != q && self.boxing(ui) => {
                let walls = self.outline_pending && (mods.ctrl || mods.command);
                let shown = ([Arc::as_ptr(&d.drawing) as usize, Arc::as_ptr(&model) as usize], view);
                let found = if walls {
                    self.outline_walls_in_box(&model, &view, rect, from, q)
                } else {
                    self.canvas.box_finds([from, q], shown, || picks(&d.in_box(from, q, q.0 < from.0), true))
                };
                box_lights(&model, &self.selection, &found, self.box_takes(), click_modifiers(ui))
            }
            _ => {
                self.canvas.box_found = None;
                Vec::new()
            }
        };
        // True on the frame a Walls' Outline box is let go: the lifted press must not be taken for a click as well.
        let mut outline_boxed = false;
        if response.drag_stopped()
            && let (Some(drag), Some(q)) = (self.canvas.drag.take(), at)
        {
            if self.outline_pending && (mods.ctrl || mods.command) {
                if let Drag::Box(from) = drag {
                    // A press and release that never moved is a click, not a box: the click below picks the wall.
                    if from != q {
                        outline_boxed = true;
                        let found = self.outline_walls_in_box(&model, &view, rect, from, q);
                        let mods = click_modifiers(ui);
                        if mods.shift {
                            for id in found {
                                self.outline_walls.remove(&id);
                            }
                        } else if mods.command {
                            self.outline_walls.extend(found);
                        } else {
                            self.outline_walls = found.into_iter().collect();
                        }
                        self.sync_outline_selection();
                    }
                }
            } else if self.finish_drag() {
                match drag {
                    Drag::Witness { id, key: started, reference } => {
                        if started == key
                            && rect.contains(pos(rect.min, q))
                            && let Some((selected, dim)) = self.witness_dimension(&model, key)
                            && id == selected
                            && let Some(next) = self.witness_target(&model, &d, &view, dim, reference, q).and_then(|t| t.next)
                        {
                            self.run("dimension", json!({"id": id, "refs": next.refs}));
                        }
                    }
                    Drag::WitnessGap { id, key: started, reference } => {
                        if started == key
                            && let Some((selected, dim)) = self.witness_dimension(&model, key)
                            && id == selected
                            && let Some((gap, _)) = dimension_drag::with_gap(&model, &view, dim, reference, q)
                        {
                            let at = dim.refs.iter().position(|r| *r == reference);
                            self.run("dimension", json!({"id": id, "gaps": [{"ref": at, "gap": gap}]}));
                        }
                    }
                    Drag::Move { base, .. } => {
                        let by = self.dragged(&model, level, &view, base, q, &self.selection, mods.shift || self.constrain);
                        if by.length() > 0.0 && !self.shift_pattern(by) && !self.move_point(by) && !self.move_area_label(by) {
                            // An elevation taken alone is taken by its mark, which goes apart from its line.
                            match *self.selection.as_slice() {
                                [id] if matches!(model.elements.get(id), Some(Element::Elevation(_))) => {
                                    self.run("move", json!({"ids": [id], "by": point(by), "end": "mark"}))
                                }
                                // Let go where its type puts it, it is its type's to place again.
                                [id] if self.tag_home(&model, by).is_some() => self.run("modify", json!({"id": id, "offset": Value::Null})),
                                _ => self.run("move", json!({"ids": self.selection, "by": point(by)})),
                            };
                        }
                    }
                    Drag::Box(from) => {
                        let found = picks(&d.in_box(from, q, q.0 < from.0), true);
                        self.pick_up(found, click_modifiers(ui))
                    }
                    // A camera drag commits in `camera_grip_drag`, before this block.
                    Drag::Camera(_) => {}
                }
            }
        }
        let from_reference = !self.passive && matches!(self.from_snap, Some(FromSnap::Reference)) && self.can_snap_from();
        // A click on a selected dimension's grip is the grip's, a double click two of them.
        let clicked = self.clicked_at(&response).filter(|_| !dragged && !writing && !picking && !from_reference);
        if let Some(at) = clicked.filter(|_| !self.over_dimension_control && !click_modifiers(ui).any())
            && self.witness_grip_click(&model, &view, key, (at.x - rect.min.x, at.y - rect.min.y))
        {
            return;
        }
        let double_clicked = !from_reference && response.double_clicked();
        // A double click on a section's or an elevation's mark opens its view, as in Revit; on a note, writes in it.
        // A reference section's mark opens the section it refers to.
        if double_clicked && let Some(id) = hovered.and_then(|id| model.section_opened(id)) {
            self.open_sheet(Sheet::Section(id));
            return;
        }
        // A double click on a detail's callout opens the detail; a reference callout opens the drafting view it refers to.
        if double_clicked && let Some(id) = hovered.filter(|id| matches!(model.elements.get(*id), Some(Element::DetailView(_)))) {
            let sheet = match model.elements.get(id) {
                Some(Element::DetailView(v)) if v.target.is_some() => {
                    v.target.and_then(|t| model.elements.id(t)).map_or(Sheet::Section(id), Sheet::Drafting)
                }
                _ if model.plan_level(id).is_some() => Sheet::Plan(id),
                _ => Sheet::Section(id),
            };
            self.open_sheet(sheet);
            return;
        }
        // A double click on a camera's mark opens its 3D view.
        if double_clicked && let Some(id) = hovered.filter(|id| matches!(model.elements.get(*id), Some(Element::View3D(_)))) {
            self.open_3d(Some(id));
            return;
        }
        // On a keynote, its number.
        if double_clicked
            && self.tool == Tool::Modify
            && let Some(id) = hovered.filter(|id| matches!(model.elements.get(*id), Some(Element::Tag(t)) if model.tags_keynote(t)))
        {
            self.change_keynote(id);
            return;
        }
        if double_clicked
            && !writing
            && let Some(id) = hovered.filter(|id| crate::notes::is_note(&model, *id))
        {
            self.edit_note(id);
            return;
        }
        // On a dimension, its text: the number under the cursor's, as Revit's Dimension Text. The widget over a selected
        // dimension's number may take the click, so the pointer's own double click counts too.
        if (double_clicked || ui.input(|i| i.pointer.button_double_clicked(PointerButton::Primary)))
            && !writing
            && let (Some(q), Some(Element::Dimension(dim))) = (local, hovered.and_then(|id| model.elements.get(id)))
            && let Some(id) = hovered
        {
            let ceiling = matches!(self.sheet, Sheet::Ceiling(_));
            let number = dimension_text_under(&model, key, ceiling, &view, rect, q).filter(|(d, _)| *d == id).map(|(_, s)| s);
            let segment = number.unwrap_or_else(|| model.dimension_segment_at(dim, view.mm(q)));
            self.dimension_text_dialog = Some(crate::dimtypes::DimensionTextDialog::new(&model, id, segment));
            return;
        }
        // A double click on a boundary line Pick Walls placed flips it to the other side of its wall.
        if double_clicked
            && !writing
            && matches!(self.tool, Tool::Modify)
            && let Some(q) = local
            && let Some(i) = self
                .sketch
                .as_ref()
                .and_then(|sk| sk.line_at(view.mm(q), f64::from(PICK) / view.scale))
                .filter(|i| self.sketch.as_ref().is_some_and(|sk| sk.picks.contains_key(i)))
        {
            self.flip_pick(i);
            return;
        }
        // A click on a selected fitting's + or − is the grip's.
        if let Some(at) = self.clicked_at(&response).filter(|_| !dragged && !writing && !picking)
            && self.fitting_grip_click(at, rect, &|q| view.px(q))
        {
            return;
        }
        // A click on a shape point's height label is the label's.
        let on_label = |at: &Pos2| self.shape_label_rects.iter().any(|r| r.contains(*at));
        if let Some(at) =
            self.clicked_at(&response).filter(|at| !dragged && !writing && !picking && !on_label(at) && !on_revision_grip(*at))
        {
            let q = (at.x - rect.min.x, at.y - rect.min.y);
            // What lay under the press, which the hand may have left by the time the button came up. Walls' Outline's
            // Ctrl click always looks again: its hover was taken without Ctrl, when a wall was not what it sought.
            let found = if Some(q) == local && !outline_walls { hovered } else { under_at(q) };
            if from_reference {
                let base = self.snap_point(&model, level, &view, q, &[], false);
                let panel = self.new_origin_table();
                self.from_snap = Some(FromSnap::Origin { base, panel: Some(panel) });
                self.snap_once = None;
            } else if self.roof_edge_edit.is_some() {
                let hit = self.roof_edge_edit.as_ref().and_then(|edit| edit.hit(at, |q| pos(rect.min, view.px(P2(q[0], q[1])))));
                self.roof_edge_pick(hit, click_modifiers(ui));
            } else if self.outline_pending && (mods.ctrl || mods.command) {
                if !outline_boxed {
                    match found.filter(|id| model.wall(*id).is_some()) {
                        Some(id) => {
                            if !self.outline_walls.remove(&id) {
                                self.outline_walls.insert(id);
                            }
                        }
                        None => self.outline_walls.clear(),
                    }
                    self.sync_outline_selection();
                }
                self.snap_once = None;
            } else {
                // Without Ctrl a click works on the contour's lines, as Modify does: the walls picked for it are let go.
                if self.outline_pending {
                    self.outline_walls.clear();
                    self.selection.clear();
                }
                // A dimension's control keeps a click over it (its number, EQ, padlock or text button), but a mark that
                // opens a view or a note, or is written in, is the click's: a double click there must not be held back.
                let opens = found.is_some_and(|id| {
                    model.section_opened(id).is_some()
                        || matches!(model.elements.get(id), Some(Element::View3D(_)))
                        || crate::notes::is_note(&model, id)
                });
                if self.over_dimension_control && !opens {
                    self.snap_once = None;
                } else {
                    // Tab has picked a segment of the dimension under the cursor: a click selects that segment.
                    if let Some((dim, segment)) = self.dimension_segment_hover
                        && (found == Some(dim) || d.pick_all(q, PICK).contains(&dim))
                    {
                        self.selection = vec![dim];
                        self.dimension_segment = Some((dim, segment));
                        self.dimension_segment_hover = None;
                    } else {
                        self.dimension_segment = None;
                        self.dimension_segment_hover = None;
                        // With the local origin's table open, a click places what it says: the point typed, or the
                        // pointer along the ticked axes.
                        match self.origin_target(Some(view.mm(q))) {
                            Some(Ok(pt)) => {
                                self.from_snap = None;
                                self.clear_typed();
                                self.place_typed_point(level, pt);
                            }
                            Some(Err(())) => self.place_from_origin(),
                            None => {
                                self.click(&model, (level, key), &view, q, found, click_modifiers(ui));
                                self.from_snap = None;
                            }
                        }
                    }
                    // A snap override typed was for that point.
                    self.snap_once = None;
                }
            }
        }
        // A double click on an element, picked by its clicks, edits it.
        if double_clicked
            && !dragged
            && !writing
            && !picking
            && !self.passive
            && !click_modifiers(ui).any()
            && let Some(id) = hovered
            && self.selection == self.group_picks(&model, &[id], true)
        {
            self.open_double_clicked();
        }
        // A double click ends a spline or a polyline at the point clicked, as Enter does.
        if double_clicked && !dragged && !writing && self.finishable() {
            self.finish_open_shape();
        }
        // And a ramp drawn along a line.
        if double_clicked && !dragged && !writing && matches!(&self.tool, Tool::Ramp(pts) if pts.len() >= 2) {
            self.finish_ramp_path(level);
        }
        // And a stair drawn along a line: the stair of what is drawn so far.
        if double_clicked
            && !dragged
            && !writing
            && matches!(self.stair_shape, crate::StairShape::Straight | crate::StairShape::Arc)
            && matches!(&self.tool, Tool::Stair(pts) if pts.len() >= 2)
        {
            self.finish_stair_path(level);
        }

        // The plan itself goes through `ground`, which keeps one edited on its sheet to its frame; what a hand does there, over
        // all of it, through `p`.
        let (ground, p) = (self.view_ground(ui, rect, true), ui.painter_at(rect));
        self.paint_background_grid(&ground, rect, view);
        // The underlay, made once the plan is: behind it here, or over it below.
        let hold = self.canvas.drawing.busy();
        // A ceiling plan has none: the floor plan's is the level's.
        let under = if up { None } else { self.underlay_now(ui.ctx(), &model, key, view, hold) };
        self.paint_underlay(ui.ctx(), &ground, rect, view, under.as_ref(), false);
        // The floor or roof being shaped is drawn as it is, not in the selection's colour: edit mode's marks are what's lit.
        let shaped = self.shaping();
        // A group selected lights its members; a curtain wall selected stays as it is drawn, for the part Tab picks to be seen.
        let alone = self.parts_lit_alone();
        // A selected floor or ceiling whose picked room was reconfigured in
        // this view's phase demarcates that room's cells, not the element's
        // original geometry: painting the element whole lit the strip
        // inside the neighbouring room with the bedroom's new floor. A
        // room merely defined, never reconfigured, keeps the original
        // geometry as the selection, as a slab no room cuts does.
        let slab_cells: Vec<(Id, bimcraft_core::room_outline::SlabSelection)> = {
            let view_phase =
                self.graphics_shown().phase.filter(|phase| model.phases.contains(phase)).or_else(|| model.phases.last().cloned());
            match view_phase {
                Some(view_phase) => self
                    .selection
                    .iter()
                    .filter_map(|id| {
                        bimcraft_core::room_outline::slab_selection(&model, *id, &view_phase, self.canvas.picked_at.get(id).copied())
                            .map(|set| (*id, set))
                    })
                    .collect(),
                None => Vec::new(),
            }
        };
        let mut marked: Vec<Id> = crate::curtain::tinted_selection(&model, &bimcraft_core::groups::with_members(&model, &self.selection))
            .into_iter()
            // The sweep, the reveal, the fascia or the gutter picked is what's selected, not its wall or its roof.
            // A reconfigured room's slab is its cells, demarcated below, not its original outline.
            .filter(|id| Some(*id) != shaped && !alone.contains(&Some(*id)) && !slab_cells.iter().any(|(slab, _)| slab == id))
            .collect();
        // A railing's hosts, while they are edited.
        marked.extend(self.railing_hosts_lit());
        // Walls picked for Walls' Outline are lit as the selection is.
        if self.outline_pending {
            marked.extend(self.outline_walls.iter().copied());
        }
        if let Tool::Trim(Some((first, _)))
        | Tool::TrimTo { boundary: Some(first), .. }
        | Tool::CutGeometry { target: Some(first), .. }
        | Tool::JoinGeometry { first: Some(first), .. } = self.tool
        {
            marked.push(first);
        }
        // What a box with Shift would take away is lit as what one would add.
        let boxed: HashSet<Id> = self.canvas.boxed.iter().copied().collect();
        marked.retain(|id| !boxed.contains(id));
        let boxing = self.boxing(ui);
        let pictures = self.canvas.drawing.pictures(ui.ctx(), &d.drawing, &mut self.pictures);
        // Fillet Arc's lines picked so far, in the selection's colour.
        marked.extend(self.drawing.fillet.iter().filter_map(|(l, _)| match l {
            draw::Picked::Element(id) => Some(*id),
            draw::Picked::Sketch(_) => None,
        }));
        let sketch_trim = self.sketch.is_some() && matches!(self.tool, Tool::Trim(_) | Tool::TrimTo { .. });
        // Picking a dimension's references, the line a click takes is lit, not the element round it.
        let dimensioning = matches!(self.tool, Tool::Dimension(..)) || self.dimension_refs_edit.is_some();
        // Material Tag lights the layer alone, and so does Keynote where it numbers one.
        let layer = local.is_some_and(|q| self.lights_a_layer(hovered, key, view.mm(q)));
        // A box lights what it takes, not what lies under the pointer.
        let painted_hover = if matches!(self.tool, Tool::Align(_) | Tool::FramingTag) || layer || sketch_trim || dimensioning || boxing {
            None
        } else {
            crate::curtain::tinted_hover(&model, &self.selection, hovered)
        };
        // A dimension being changed is drawn as it will be instead, over the plan: its old numbers would lie under the new.
        let changing = match self.canvas.drag {
            Some(Drag::Witness { id, key: started, .. }) if started == key => Some(id),
            _ => self.dimension_refs_edit.as_ref().map(|edit| edit.id),
        };
        let place = Place { hide: self.writing().or(changing), ..d.place };
        // A sketch is drawn with egui's shapes after the plan: the retained drawing's GPU callback can paint over them,
        // which hid a boundary line lying in a wall (its centre line). Sketches take the immediate painter instead, so
        // every sketch line is over the model.
        let kept = self.sketch.is_none()
            && pipeline.as_ref().is_some_and(|pipeline| {
                self.canvas.drawing.retained.paint(
                    ui.ctx(),
                    pipeline,
                    &ground,
                    place,
                    rect.min,
                    &d.drawing,
                    &marked,
                    painted_hover,
                    self.thin,
                    &pictures,
                )
            });
        if !kept {
            paint(&ground, place, &d, &marked, painted_hover, self.thin, &pictures);
        }
        // Edit Group: the rest of the plan greyed under a wash of the paper, the group's own (and what Add points at) over it.
        if let Some(scope) = &scope {
            let keep: HashSet<Id> = scope.members.iter().copied().chain(painted_hover).collect();
            grey_outside(&ground, rect, place, &d, &keep, &marked, painted_hover, self.thin);
        }
        // A group under the pointer (a click takes it, Tab steps into it) has no lines of its own: its members light instead.
        if let Some(g) = painted_hover.filter(|g| model.elements.get(*g).and_then(bimcraft_core::groups::instance).is_some()) {
            let members: HashSet<Id> = bimcraft_core::groups::members(&model, g).into_iter().filter(|id| !marked.contains(id)).collect();
            paint_hovered(&p, place, &d, &members, self.thin);
        }
        if let Some(of) = self.pattern_lines() {
            crate::pattern_pick::paint(&p, place, &d, &of, Stroke::new(2.0, canvas_pal().hover), &|q| q);
        }
        // What the selection box takes, and the rest of Tab's chain, in the hover colour under the line it hangs from; what is selected keeps the accent.
        let chain: HashSet<Id> =
            chain_members.into_iter().filter(|id| !marked.contains(id) && Some(*id) != painted_hover).chain(boxed).collect();
        if !chain.is_empty() {
            paint_hovered(&p, place, &d, &chain, self.thin);
        }
        // What a tag's leader dragged onto it would have the tag name.
        if let Some(id) = (self.tag_grip.is_some())
            .then(|| ui.input(|i| i.pointer.latest_pos()))
            .flatten()
            .and_then(|q| self.led_to_name(rect, &view, (level, key), (q.x, q.y)))
        {
            paint_hovered(&p, place, &d, &HashSet::from([id]), self.thin);
        }
        // A selected area line lies on a wall's face, where its stroke in the selection's colour alone is lost: a glow
        // round it, on screen only.
        for id in &self.selection {
            if let Some(Element::AreaLine(l)) = model.elements.get(*id) {
                let line: Vec<Pos2> = l.curve.points().iter().map(|q| pos(rect.min, view.px(*q))).collect();
                p.add(Shape::line(line, Stroke::new(7.0, canvas_pal().accent.gamma_multiply(0.35))));
            }
        }
        // The column or beam side whose finish is being set in its dialog: that face lit and
        // named on the plan, so which face is which is seen while layers are applied.
        if let Some((id, side, phase)) = &self.member_face_lit
            && let Some(e) = model.elements.get(*id)
            && let Some(face) = model.member_side_face(e, Some(phase), *side)
        {
            let ring: Vec<Pos2> = face.plan.iter().map(|q| pos(rect.min, view.px(*q))).collect();
            let mid = ring.iter().fold(egui::Vec2::ZERO, |a, q| a + q.to_vec2()) / ring.len() as f32;
            let mid = egui::pos2(mid.x, mid.y);
            let label_at = if face.outward.length() > 0.0 {
                let anchor = face.plan.iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / face.plan.len() as f64);
                let out = pos(rect.min, view.px(anchor + face.outward * 100.0)) - mid;
                mid + out.normalized() * 34.0
            } else {
                mid
            };
            crate::properties::mark_member_face(&p, ring, *side, label_at);
        }
        // A selected room, and the room whose finishes are being configured: its
        // area demarcated at the finished faces of the view's phase, filled and
        // outlined in the selection colour, so which area is being configured is
        // seen — a room's own colour or label alone does not say where it ends.
        {
            let mut lit_rooms: Vec<Id> =
                self.selection.iter().copied().filter(|id| matches!(model.elements.get(*id), Some(Element::Room(_)))).collect();
            if let Some(dialog) = &self.room_finishes_dialog
                && let Some(id) = dialog.id
                && !lit_rooms.contains(&id)
            {
                lit_rooms.push(id);
            }
            let view_phase =
                self.graphics_shown().phase.filter(|phase| model.phases.contains(phase)).or_else(|| model.phases.last().cloned());
            if let Some(view_phase) = view_phase {
                for id in lit_rooms {
                    // The room being configured is demarcated in the phase the
                    // screen is reading its boundary in, which may not be the
                    // view's: the area seen must be the area whose area and
                    // perimeter the Rooms column reports. A merely selected room is
                    // demarcated in the view's phase, as it stands there.
                    let phase = match &self.room_finishes_dialog {
                        Some(dialog) if dialog.id == Some(id) && model.phases.contains(&dialog.phase) => dialog.phase.clone(),
                        _ => view_phase.clone(),
                    };
                    let Some(region) = bimcraft_core::room_outline::room_boundary(&model, id, &phase) else { continue };
                    let fill = canvas_pal().accent.gamma_multiply(0.18);
                    // Filled less its holes (a column standing in it), outlined whole.
                    let piece = bimcraft_core::model::OutlineRegion {
                        boundary: region.outer.clone(),
                        openings: region.holes.clone(),
                        ..Default::default()
                    };
                    let mut mesh = Mesh::default();
                    for ring in bimcraft_core::room_outline::region_pieces(&piece) {
                        let first = mesh.vertices.len() as u32;
                        for q in &ring {
                            mesh.colored_vertex(pos(rect.min, view.px(*q)), fill);
                        }
                        for [a, b, c] in geom::triangulate(&ring) {
                            mesh.add_triangle(first + a as u32, first + b as u32, first + c as u32);
                        }
                    }
                    p.add(Shape::mesh(mesh));
                    for ring in std::iter::once(&region.outer).chain(&region.holes) {
                        let pts: Vec<Pos2> = ring.iter().map(|q| pos(rect.min, view.px(*q))).collect();
                        p.add(Shape::closed_line(pts, Stroke::new(2.5, canvas_pal().accent)));
                    }
                }
            }
        }
        // A selected floor or ceiling whose picked room was reconfigured in
        // this phase: that room's cells demarcated, every part together,
        // and the element's original geometry not painted over them — the
        // strip inside the neighbouring room is not part of the new floor.
        // Where the room was never reconfigured there is nothing here and
        // the original geometry stands selected above, as it always has.
        {
            let view_phase =
                self.graphics_shown().phase.filter(|phase| model.phases.contains(phase)).or_else(|| model.phases.last().cloned());
            if let Some(view_phase) = view_phase {
                for (_, set) in &slab_cells {
                    let cells: Vec<&bimcraft_core::model::OutlineRegion> = set.iter().flat_map(|(_, regions)| regions.iter()).collect();
                    // Where two cells of one room meet — the strip a
                    // demolished wall left between them — no line stands
                    // in the marking either, as in the drawing: outlining
                    // each cell whole redrew the demolished wall's faces
                    // over a ceiling selected whole.
                    let context: Vec<(&Element, &bimcraft_core::model::OutlineRegion)> = set
                        .iter()
                        .filter_map(|(piece, regions)| model.elements.get(*piece).map(|e| regions.iter().map(move |region| (e, region))))
                        .flatten()
                        .collect();
                    let internal = bimcraft_core::room_outline::internal_region_edges(&model, Some(&view_phase), &context);
                    let accent = crate::curtain::picked_part_color();
                    // Every cell of the set is demarcated, not only the
                    // ones with a composition of their own: a room's floor
                    // in two elements, the own composition living on one
                    // part, is one surface, and lighting the own part
                    // alone left the other standing as the slab's
                    // original outline. A cell of its own stands stronger;
                    // the rest still read as the virtual floors they are.
                    for region in cells {
                        let strength = if region.layers.is_some() { 1.0 } else { 0.55 };
                        let mut mesh = Mesh::default();
                        for ring in bimcraft_core::room_outline::region_pieces(region) {
                            let first = mesh.vertices.len() as u32;
                            for q in &ring {
                                mesh.colored_vertex(pos(rect.min, view.px(*q)), accent.gamma_multiply(0.25 * strength));
                            }
                            for [a, b, c] in geom::triangulate(&ring) {
                                mesh.add_triangle(first + a as u32, first + b as u32, first + c as u32);
                            }
                        }
                        p.add(Shape::mesh(mesh));
                        // The cell's openings outlined too, as a selected
                        // room's holes are: the bathroom cut out of the
                        // bedroom's cell is part of its perimeter. The
                        // perimeter itself stands outside the internal
                        // edges, where no frontier is.
                        let perimeter = bimcraft_core::room_outline::lines_outside_internal_edges(&region.boundary, &internal);
                        for line in perimeter.iter().chain(&region.openings) {
                            let pts: Vec<Pos2> = line.iter().map(|q| pos(rect.min, view.px(*q))).collect();
                            p.add(Shape::line(pts.clone(), Stroke::new(8.0, accent.gamma_multiply(0.35 * strength))));
                            p.add(Shape::line(pts, Stroke::new(3.5, accent.gamma_multiply(strength))));
                        }
                    }
                }
            }
        }
        // The surface picked in Room Merge & Cut's Surface column, lit in the
        // view: a floor or ceiling region filled stronger, a wall stretch's
        // face a thick line along it, a member side marked as its own dialog
        // marks it. A floor or ceiling lights from the division as calculated
        // in the phase, not only from a snapshot already written: before Apply
        // there may be no snapshot naming the room, and lighting only that left
        // the floor dark while the designer chose between slabs overlapping
        // the room in plan — only the part just written lit afterwards, as a
        // tear in the floor. Until the boundary closes no surface is picked,
        // and the room's boundary alone is demarcated above.
        if let Some(dialog) = &self.room_finishes_dialog
            && let (Some(room), Some(key)) = (dialog.id, &dialog.surface)
            && let Some(element) = model.elements.get(key.element)
        {
            use bimcraft_core::room_outline::RoomSurfaceKind;
            // The mark a beam or column side gets in its own dialog — glow,
            // strong line, tag standing off the element naming it by id —
            // for every surface: a translucent fill over the room's own
            // demarcation was not seen, and the floor's perimeter could not
            // be checked against the room's.
            let accent = crate::curtain::picked_part_color();
            match key.kind {
                RoomSurfaceKind::Floor | RoomSurfaceKind::Ceiling => {
                    // Every part of the room's floor, in however many
                    // elements: the finishing is unified over the whole
                    // room, so the mark shows the whole of it, not the
                    // part picked standing as a tear across it.
                    let parts: Vec<Id> = bimcraft_core::room_outline::room_surfaces(&model, room, &dialog.phase)
                        .iter()
                        .filter(|surface| surface.kind == key.kind)
                        .map(|surface| surface.element)
                        .collect();
                    let parts = if parts.is_empty() { vec![key.element] } else { parts };
                    let mut anchor: Option<egui::Pos2> = None;
                    let lit: Vec<(Id, Vec<bimcraft_core::model::OutlineRegion>)> = parts
                        .iter()
                        .map(|part| (*part, bimcraft_core::room_outline::surface_regions(&model, *part, room, &dialog.phase)))
                        .collect();
                    let context: Vec<(&Element, &bimcraft_core::model::OutlineRegion)> = lit
                        .iter()
                        .filter_map(|(piece, regions)| model.elements.get(*piece).map(|e| regions.iter().map(move |region| (e, region))))
                        .flatten()
                        .collect();
                    let internal = bimcraft_core::room_outline::internal_region_edges(&model, Some(&dialog.phase), &context);
                    for (_, regions) in &lit {
                        for region in regions {
                            let mut mesh = Mesh::default();
                            for ring in bimcraft_core::room_outline::region_pieces(region) {
                                let first = mesh.vertices.len() as u32;
                                for q in &ring {
                                    mesh.colored_vertex(pos(rect.min, view.px(*q)), accent.gamma_multiply(0.35));
                                }
                                for [a, b, c] in geom::triangulate(&ring) {
                                    mesh.add_triangle(first + a as u32, first + b as u32, first + c as u32);
                                }
                            }
                            p.add(Shape::mesh(mesh));
                            let perimeter = bimcraft_core::room_outline::lines_outside_internal_edges(&region.boundary, &internal);
                            for line in perimeter.iter().chain(&region.openings) {
                                let pts: Vec<egui::Pos2> = line.iter().map(|q| pos(rect.min, view.px(*q))).collect();
                                p.add(Shape::line(pts.clone(), Stroke::new(8.0, accent.gamma_multiply(0.35))));
                                p.add(Shape::line(pts, Stroke::new(3.5, accent)));
                            }
                            if anchor.is_none() && !region.boundary.is_empty() {
                                let c = geom::centroid(&region.boundary);
                                anchor = Some(pos(rect.min, view.px(c)));
                            }
                        }
                    }
                    if let Some(anchor) = anchor {
                        let name = if matches!(key.kind, RoomSurfaceKind::Floor) { t("Floor") } else { t("Ceiling") };
                        let ids: Vec<String> = parts.iter().map(|part| format!("#{part}")).collect();
                        crate::properties::mark_surface_tag(&p, anchor, vec2(1.0, -1.0), &format!("{name} {}", ids.join(" + ")));
                    }
                }
                RoomSurfaceKind::Wall(face) => {
                    if let (Element::Wall(w), Some([from, to])) = (element, key.span) {
                        let dir = (w.end - w.start).unit();
                        let half = model.wall_thickness_at(w, Some(&dialog.phase)) / 2.0;
                        let side = match face {
                            bimcraft_core::model::WallFace::Exterior => dir.perp(),
                            bimcraft_core::model::WallFace::Interior => dir.perp() * -1.0,
                        };
                        let a = pos(rect.min, view.px(w.start + dir * from + side * half));
                        let b = pos(rect.min, view.px(w.start + dir * to + side * half));
                        p.add(Shape::line_segment([a, b], Stroke::new(9.0, accent.gamma_multiply(0.35))));
                        p.add(Shape::line_segment([a, b], Stroke::new(4.0, accent)));
                        let mid = a + (b - a) / 2.0;
                        let away = pos(rect.min, view.px(w.start + side * 100.0)) - pos(rect.min, view.px(w.start));
                        let face_name = t(if face == bimcraft_core::model::WallFace::Exterior { "exterior" } else { "interior" });
                        crate::properties::mark_surface_tag(
                            &p,
                            mid,
                            away,
                            &format!("{} #{} — {} {}", t("Wall"), key.element, face_name, t("face")),
                        );
                    }
                }
                RoomSurfaceKind::Member(side) => {
                    if let Some(face) = model.member_side_face(element, Some(&dialog.phase), side) {
                        let ring: Vec<egui::Pos2> = face.plan.iter().map(|q| pos(rect.min, view.px(*q))).collect();
                        if ring.len() >= 2 {
                            if ring.len() == 2 {
                                p.add(Shape::line(ring.clone(), Stroke::new(9.0, accent.gamma_multiply(0.35))));
                                p.line_segment([ring[0], ring[1]], Stroke::new(4.0, accent));
                            } else {
                                crate::curtain::mark_part(&p, ring.clone(), true);
                            }
                            let mid = ring.iter().fold(egui::Vec2::ZERO, |a, q| a + q.to_vec2()) / ring.len() as f32;
                            let mid = egui::pos2(mid.x, mid.y);
                            let anchor = face.plan.iter().fold(P2(0.0, 0.0), |a, q| a + *q) * (1.0 / face.plan.len() as f64);
                            let away = if face.outward.length() > 0.0 {
                                pos(rect.min, view.px(anchor + face.outward * 100.0)) - mid
                            } else {
                                vec2(1.0, -1.0)
                            };
                            crate::properties::mark_surface_tag(
                                &p,
                                mid,
                                away,
                                &format!(
                                    "{} #{} — {} {}",
                                    t(element.category()),
                                    key.element,
                                    crate::properties::member_side_label(side),
                                    t("side")
                                ),
                            );
                        }
                    }
                }
            }
        }
        // The guides' marks and the dwell ring are aids over the plan, not part of it: the retained plan is painted
        // after the preview pass, so they are drawn again here, on top.
        let marks = Scene { p: &p, m: &model, d: &d, place: d.place, level, key, v: &view };
        self.show_pins(&marks);
        if let Some((center, progress)) = self.canvas.dwell_view.get() {
            dwell_ring(&p, center, progress);
        }
        self.paint_underlay(ui.ctx(), &ground, rect, view, under.as_ref(), true);
        self.underlay_pick(ui, &response, &p, rect, &view, key, Some(level));
        let kind = if up { "ceiling" } else { "plan" };
        crate::cowork::paint_plan(&p, &self.cowork, &self.cowork_seen, &model, (kind, key), rect, &view, (&d.drawing, d.place));
        // A curtain wall selected shows by its outline, and the part Tab has picked, and the one it would go to, on it.
        if self.curtain_part.is_none() {
            for w in self.selection.iter().filter_map(|id| model.wall(*id).filter(|_| crate::curtain::is_curtain(&model, *id))) {
                let ring = bimcraft_core::curtain::outline_on_plan(&model, w).iter().map(|q| pos(rect.min, view.px(*q))).collect();
                crate::curtain::mark_wall(&p, ring);
            }
        }
        let under_cursor = crate::curtain::wall_to_tab(&model, &self.selection, &self.tool)
            .zip(self.canvas.cursor)
            .and_then(|(id, q)| crate::curtain::parts_under(&model, &self.curtain_laid.of(&model, id), key, id, q, view.scale));
        self.curtain_part_aim(under_cursor);
        let plan_mark = |p: &egui::Painter, id: Id, at, picked: bool| {
            let l = self.curtain_laid.of(&model, id);
            if let Some(ring) = model.wall(id).and_then(|w| bimcraft_core::curtain::plan_ring(&l, &model, w, at)) {
                crate::curtain::mark_part(p, ring.iter().map(|q| pos(rect.min, view.px(*q))).collect(), picked);
            }
        };
        if let Some((id, at)) = self.curtain_aim {
            plan_mark(&p, id, at, false);
        }
        if let Some((id, _)) = self.curtain_part {
            for at in self.curtain_parts_picked() {
                plan_mark(&p, id, at, true);
            }
        }
        // The framing member Tab would go to under the cursor, and the one it has picked.
        let cut = model.plan_range(key).cut;
        self.framing_aim = crate::framing_members::tab_wall(&model, &self.selection, hovered, self.tool == Tool::Modify)
            .zip(self.canvas.cursor)
            .and_then(|(id, q)| {
                let list = crate::framing_members::in_plan(&model, id, q, cut, f64::from(PICK) / view.scale);
                crate::framing_members::next_member(self.framing_member.as_ref(), id, &list)
            });
        for (member, picked) in [(self.framing_aim.clone(), false), (self.framing_member.clone(), true)] {
            if let Some((id, k)) = member
                && let Some(ring) = crate::framing_members::plan_ring(&model, id, &k, cut)
            {
                crate::framing_members::mark_ring(&p, ring.iter().map(|q| pos(rect.min, view.px(*q))).collect(), picked);
            }
        }
        // The part of a railing Tab has picked.
        crate::railingtype::mark_part(&p, &model, self.railing_part.as_ref(), &self.selection, |q| {
            Some(pos(rect.min, view.px(P2(q[0], q[1]))))
        });
        // The sweep or the fascia picked, and what its tools would do.
        self.paint_by_camera_plan(ui, &p, &view, rect.min);
        // The contour label line Tab has picked.
        crate::site::mark_label(&p, &model, self.site.label_picked, &self.selection, |q| pos(rect.min, view.px(q)));
        // The Curtain Grid tool: where the cursor would place a line.
        if let Tool::CurtainGrid { wall, way } = self.tool {
            let aim = self.canvas.cursor.zip(model.wall(wall)).and_then(|(q, w)| {
                let (along, off) = bimcraft_core::walls::Axis::of(w).project(q);
                let (ext, int) = bimcraft_core::walls::faces(&model, w);
                let reach = f64::from(PICK) / view.scale;
                let near = off >= int - reach && off <= ext + reach && way == bimcraft_core::curtain::GridWay::Vertical;
                near.then_some((along, 0.0))
            });
            self.curtain_hover = crate::curtain::grid_aim(&model, &self.tool, aim);
            if let Some((id, at, _)) = self.curtain_grid_hover()
                && let Some(w) = model.wall(id)
            {
                let ends = bimcraft_core::curtain::line_on_plan(&model, w, at).map(|q| pos(rect.min, view.px(q)));
                p.line_segment(ends, Stroke::new(2.0, pal().accent));
            }
        }
        // The working aid: which view this is. On the screen only; no drawing is made of it. (Where the project's 0, 0 is, is
        // the Internal Origin's mark, Site's in Visibility/Graphics.)
        if self.show_view_name {
            let name = model.view_name(key).unwrap_or_default();
            let name = if up { format!("{name} ({})", t("Ceiling Plan")) } else { name.to_string() };
            self.corner_name(ui.ctx(), &p, rect, &name);
        }
        if writing {
            self.note_canvas(ui, &response, &p, d.place, &d);
        }
        if let Some(edit) = &self.roof_edge_edit {
            edit.paint(&p, |q| pos(rect.min, view.px(P2(q[0], q[1]))), local.map(|q| pos(rect.min, q)));
        }
        // A Tab chain stays while the pointer moves along it, and goes when it leaves it or a tool takes over.
        if let Some(sk) = self.sketch.as_mut() {
            if matches!(self.tool, Tool::Modify) {
                sk.chain_track(local.map(|q| view.mm(q)), f64::from(PICK) / view.scale);
            } else {
                sk.chain_clear();
            }
        }
        if let Some(sk) = &self.sketch {
            let over = local
                .filter(|_| {
                    matches!(
                        self.tool,
                        Tool::Modify | Tool::Trim(_) | Tool::TrimTo { .. } | Tool::Mirror { draw: false, .. } | Tool::RoofEdge { .. }
                    ) && sk.drag.is_none()
                })
                .and_then(|q| sk.line_at(view.mm(q), f64::from(PICK) / view.scale));
            // A grip dragged is measured from the far end of its line, as a line drawn is from its last point.
            let anchor = match sk.drag {
                Some(crate::sketch::Drag::Grip(g)) => sk.grip_anchor(g),
                _ => Vec::new(),
            };
            let from: &[P2] = match &self.tool {
                Tool::SketchLine(chain) if self.shape() == draw::Shape::Line || chain.len() < 2 => chain,
                _ => &anchor,
            };
            let shift = ui.input(|i| i.modifiers.shift);
            // The snapped cursor is for a grip being dragged and for what a sketch tool shows; Modify's idle frames need none.
            let wanted = sk.drag.is_some() || matches!(self.tool, Tool::SketchLine(_) | Tool::SketchPick | Tool::SketchPickRoof);
            let cursor = local.filter(|_| wanted).map(|q| self.snap(&model, level, &view, q, from, shift).at);
            // The walls picked for Walls' Outline, under the sketch's lines: the contour must stay over a wall's face.
            if self.outline_pending {
                for id in &self.outline_walls {
                    let ring: Vec<Pos2> = walls::outline(&model, *id).into_iter().map(|q| pos(rect.min, view.px(q))).collect();
                    if ring.len() >= 2 {
                        p.add(Shape::closed_line(ring, Stroke::new(2.5, canvas_pal().accent)));
                    }
                }
            }
            let mut chain = sk.chain_members();
            // With Ctrl, Walls' Outline boxes walls, not lines.
            let lines = self.canvas.holds(ui) && !outline_walls && !self.passive;
            let boxed = local.filter(|_| lines).map(|q| sk.boxed(&view, q)).unwrap_or_default();
            chain.extend(&boxed);
            #[cfg(test)]
            self.canvas.boxed_lines.replace(boxed);
            sk.paint(&p, |q| pos(rect.min, view.px(q)), over, cursor, &self.sketch_lit(), &chain);
            if self.sketch_slopes() {
                sk.paint_slopes(&p, |q| pos(rect.min, view.px(q)));
            }
            // A soffit's padlocks, as Revit's sketch shows them on the lines it could lock, and what those lines lie along,
            // dashed in the pre-selection colour.
            for [a, b] in self.soffit_references() {
                let (a, b) = (pos(rect.min, view.px(a)), pos(rect.min, view.px(b)));
                p.extend(Shape::dashed_line(&[a, b], Stroke::new(1.5, canvas_pal().hover), 8.0, 5.0));
            }
            // Each on a disc of the paper so lines under it don't run through it, 16 px: shut filled in the pre-selection
            // colour, open outlined in the muted ink, in the accent under the pointer, which says what a click does.
            for k in self.soffit_padlocks() {
                let r = ui.interact(
                    Rect::from_center_size(k.at, vec2(22.0, 22.0)),
                    ui.scope_id().with(("soffit padlock", k.line)),
                    Sense::hover(),
                );
                p.circle_filled(k.at, 10.0, canvas_pal().surface);
                let ink = match (r.hovered(), k.shut) {
                    (true, _) => canvas_pal().accent,
                    (false, true) => canvas_pal().hover,
                    (false, false) => canvas_pal().muted,
                };
                padlock_sized(&p, k.at, k.shut, ink, canvas_pal().surface, 1.6);
                let what = if k.roof { t("the roof edge") } else { t("the wall face") };
                r.on_hover_text(if k.shut { tf("Locked to {}: click to unlock", &[what]) } else { tf("Click to lock to {}", &[what]) });
            }
            if let (Some(q), Some(c)) = (local, cursor) {
                self.sketch_preview(&p, &view, rect.min, q, c, hovered);
            }
        }
        self.paint_dormer_cut(&p, &|q| pos(rect.min, view.px(P2(q[0], q[1]))));
        if self.tool == Tool::AlignMaterial {
            // Straight down from the cut, then from over it all; up from the cut in a ceiling plan.
            let (up, range) = (matches!(self.sheet, Sheet::Ceiling(_)), model.plan_range(key));
            let rays = |at: Pos2| {
                let q = view.mm((at.x - rect.min.x, at.y - rect.min.y));
                let from = |z: f64, way: f64| ([q.0, q.1, z], [0.0, 0.0, way]);
                if up { vec![from(range.cut, 1.0)] } else { vec![from(range.cut, -1.0), from(range.cut.max(range.top) + 1e6, -1.0)] }
            };
            let screen = |q: bimcraft_core::view3d::P3| pos(rect.min, view.px(P2(q[0], q[1])));
            let eyes = crate::align_material::Eyes { rays: &rays, screen: &screen, seen: &|_| crate::align_material::Seen::Any };
            self.align_material_in(ui, &response, &p, &eyes);
        }
        p.extend(crop);
        p.extend(callout);
        let lit: Vec<Id> = hovered.iter().chain(&self.selection).copied().collect();
        let outlines = self.canvas.drawing.room_outlines(&model, &lit);
        let hover_lit = usize::from(hovered.is_some());
        for (i, id) in lit.iter().enumerate() {
            // An unbounded room: the square it sits as, dashed.
            if let Some((outline, bounded)) = outlines.get(id) {
                let accent = if i < hover_lit { canvas_pal().hover } else { canvas_pal().accent };
                let mut ring: Vec<Pos2> = outline.iter().map(|q| pos(rect.min, view.px(*q))).collect();
                if *bounded {
                    p.add(Shape::closed_line(ring, Stroke::new(2.0, accent)));
                } else {
                    ring.extend(ring.first().copied());
                    p.extend(Shape::dashed_line(&ring, Stroke::new(2.0, accent), 6.0, 4.0));
                }
            }
        }
        // A shared nested instance (T6b), selected or under the cursor: its outlines, which its host's lines draw.
        for (i, id) in lit.iter().enumerate() {
            for n in d.nested.iter().filter(|n| n.id == *id) {
                let accent = if i < hover_lit { canvas_pal().hover } else { canvas_pal().accent };
                for ring in &n.rings {
                    p.add(Shape::closed_line(ring.iter().map(|q| d.place.pos(*q)).collect(), Stroke::new(2.0, accent)));
                }
                for line in &n.lines {
                    p.add(Shape::line(line.iter().map(|q| d.place.pos(*q)).collect(), Stroke::new(2.0, accent)));
                }
            }
        }
        // A group hovered or selected: a dashed frame round its members and a cross at its origin, as Revit draws one.
        group_frames(&p, &model, &d, &lit, hover_lit);
        self.paint_guard_edge(&p, |q| pos(rect.min, view.px(q)));
        p.extend(self.framing_grip_shapes(&model, &view, rect));
        // The dimension as the drag of a witness line leaves it, whose grips go with it.
        let mut dim_dragged = None;
        match (self.canvas.drag, local) {
            (Some(Drag::Move { base, .. }), Some(q)) => {
                let square = ui.input(|i| i.modifiers.shift) || self.constrain;
                let by = self.dragged(&model, level, &view, base, q, &self.selection, square);
                let (a, b) = (view.px(base), view.px(base + by));
                // An elevation dragged alone: its mark as it will stand, turned round past the line it looks at.
                if let Some(home) = self.tag_home(&model, by) {
                    tag_home_mark(&p, rect.min + vec2(view.px(home).0, view.px(home).1));
                }
                let turned = match self.selection.as_slice() {
                    &[id] => match model.elements.get(id) {
                        Some(Element::Elevation(e)) => bimcraft_core::elevation::dragged(e, true, bimcraft_core::elevation::Part::Mark, by)
                            .ok()
                            .map(Element::Elevation),
                        _ => self.moving_note(&model, by),
                    },
                    _ => None,
                };
                match turned {
                    Some(e) => {
                        let id = model.next_id;
                        ghost(&p, Place::at(p.clip_rect().min), &render::sketch(&model, view, id, &e), &[id], &|pt| pt);
                    }
                    None => match self.tags_moved(&model, by) {
                        // A leader's end and bend stay while the words go, so each tag is drawn as the drop leaves it.
                        Some(tags) => {
                            for t in tags {
                                let id = model.next_id;
                                ghost(&p, Place::at(p.clip_rect().min), &render::sketch(&model, view, id, &t), &[id], &|pt| pt);
                            }
                        }
                        None => {
                            let by = vec2(b.0 - a.0, b.1 - a.1);
                            if !self.paint_shifted(&p, d.place, &d, by) {
                                ghost(&p, d.place, &d, &self.selection, &|q| q + by);
                            }
                        }
                    },
                }
            }
            (Some(Drag::Witness { id, key: started, reference }), Some(q)) if started == key => {
                let mut next = None;
                if let Some((selected, dim)) = self.witness_dimension(&model, key)
                    && id == selected
                    && let Some(target) = self.witness_target(&model, &d, &view, dim, reference, q)
                {
                    next = target.next;
                    self.family_part_tag(ui, &p, &model, &target.reference);
                    let (a, b) = target.line;
                    let [a, b] = [a, b].map(|q| pos(rect.min, view.px(q)));
                    if light(&p, &model, None, place, &d, &target.reference, self.thin, canvas_pal().hover) {
                        // Its own line, lit.
                    } else if a == b {
                        p.circle_stroke(a, 5.0, Stroke::new(2.0, pal().accent));
                    } else {
                        p.line_segment([a, b], Stroke::new(2.0, pal().accent));
                    }
                    if target.reference.point.is_none() {
                        let at = pos(rect.min, q) + vec2(14.0, -14.0);
                        tag(&p, at, Align2::LEFT_BOTTOM, witness::reference_name(&model, &target.reference));
                    }
                }
                // As it will be, or as it is where letting go changes nothing.
                if let Some(Element::Dimension(now)) = model.elements.get(id) {
                    let shown = render::sketch(&model, view, id, &Element::Dimension(next.clone().unwrap_or_else(|| now.clone())));
                    paint(&p, Place::at(rect.min), &shown, &[id], None, self.thin, &[]);
                }
                dim_dragged = next;
            }
            (Some(Drag::WitnessGap { id, key: started, reference }), Some(q)) if started == key => {
                if let Some((selected, dim)) = self.witness_dimension(&model, key)
                    && id == selected
                    && let Some((_, next)) = dimension_drag::with_gap(&model, &view, dim, reference, q)
                {
                    let end =
                        render::witness_lines(&model, &next).into_iter().find(|w| w.of == reference).and_then(|w| w.end.zip(Some(w.tick)));
                    if let Some((end, tick)) = end {
                        let [end, tick] = [end, tick].map(|q| pos(rect.min, view.px(q)));
                        p.line_segment([end, tick], Stroke::new(2.0, pal().accent));
                        p.circle_stroke(end, 5.0, Stroke::new(2.0, pal().accent));
                    }
                }
            }
            (Some(Drag::Box(from)), Some(q)) => p.extend(box_shapes(rect, from, q)),
            _ => {}
        }
        // Placing a door or a window, the wall under the pointer is the one a typed length runs along, kept while the
        // pointer is on the table.
        if let Some(q) = local
            && let Some(wall) = self.origin_wall_under(&model, level, &view, q)
            && let Some(FromSnap::Origin { panel: Some(table), .. }) = &mut self.from_snap
        {
            table.wall = Some(wall);
        }
        // With the local origin's table saying where, the preview stands there even while the pointer is on the table, off
        // the drawing.
        let typed_at = match &self.from_snap {
            Some(FromSnap::Origin { panel: Some(_), .. }) => match self.origin_target(local.map(|q| view.mm(q))) {
                Some(Ok(target)) if local.is_none() => Some(view.px(target)),
                _ => None,
            },
            _ => None,
        };
        if let Some(q) = local.or(typed_at) {
            let scene = Scene { p: &p, m: &model, d: &d, place: d.place, level, key, v: &view };
            if from_reference {
                self.found(&scene, q, &[], false);
            } else {
                self.preview(&scene, q, hovered, mods.shift);
            }
        } else {
            // The pointer is off the plan: no dwell ring, and no half-filled rest left for when it returns.
            self.canvas.dwell.set(None);
            self.canvas.dwell_view.set(None);
        }
        // The local origin: a cross in a ring, where the next point would land from it, and its table once typing begins.
        if let Some(FromSnap::Origin { base, panel }) = &self.from_snap {
            let (base, open) = (*base, panel.is_some());
            let x_axis = panel.as_ref().map_or(P2(1.0, 0.0), |t| t.x_axis());
            let scene = Scene { p: &p, m: &model, d: &d, place: d.place, level, key, v: &view };
            let (o, ink) = (scene.screen(base), canvas_pal().accent);
            p.circle_stroke(o, 6.0, Stroke::new(1.5, ink));
            // Its cross along the table's axes, turned with a wall's; X the longer, with a tick at its end.
            let ux = (scene.screen(base + x_axis * (14.0 / view.scale)) - o).normalized();
            let uy = vec2(ux.y, -ux.x);
            p.line_segment([o - ux * 10.0, o + ux * 16.0], Stroke::new(1.0, ink));
            p.line_segment([o + ux * 16.0, o + ux * 12.0 + uy * 3.0], Stroke::new(1.0, ink));
            p.line_segment([o - uy * 10.0, o + uy * 10.0], Stroke::new(1.0, ink));
            if let Some(Ok(target)) = self.origin_target(local.map(|q| view.mm(q))) {
                let q = scene.screen(target);
                p.extend(Shape::dashed_line(&[o, q], Stroke::new(1.0, ink), 4.0, 3.0));
                p.circle_filled(q, 3.5, ink);
            }

            if open {
                self.origin_table(ui.ctx(), rect.right_top() + vec2(-12.0, 48.0));
            }
        } // The Measure tool's ruler, as laid.
        if let (Tool::Measure(_), Some((a, b))) = (&self.tool, self.measured) {
            let scene = Scene { p: &p, m: &model, d: &d, place: d.place, level, key, v: &view };
            p.extend(ruler_shapes(&scene, a, b, GuideLook::of(&p, false)));
            let r = snap::ruler(a, b);
            let units = model.units;
            let text = format!(
                "{}  {}  dx {}  dy {}",
                units.with_unit(r.length),
                degrees(r.angle),
                units.with_unit(r.dx.abs()),
                units.with_unit(r.dy.abs())
            );
            let (pa, pb) = (scene.screen(a), scene.screen(b));
            let n = (pb - pa).normalized().rot90();
            tag(&p, pa + (pb - pa) / 2.0 + n * 20.0, Align2::CENTER_CENTER, text);
            for q in [pa, pb] {
                p.rect_stroke(Rect::from_center_size(q, vec2(8.0, 8.0)), 0.0, Stroke::new(2.0, pal().accent), StrokeKind::Middle);
            }
        }
        // Show candidate outlines and placement points, including components made entirely of voids.
        if matches!(self.tool, Tool::CutGeometry { target: Some(_), .. }) {
            let scene = Scene { p: &p, m: &model, d: &d, place: d.place, level, key, v: &view };
            for cand in cut_candidates {
                let stroke = Stroke::new(if hovered == Some(cand.id) { 2.5 } else { 1.25 }, pal().accent);
                for [a, b] in &cand.edges {
                    p.line_segment([scene.screen(*a), scene.screen(*b)], stroke);
                }
                let q = scene.screen(cand.anchor);
                p.line_segment([q - vec2(5.0, 5.0), q + vec2(5.0, 5.0)], stroke);
                p.line_segment([q + vec2(-5.0, 5.0), q + vec2(5.0, -5.0)], stroke);
            }
        }
        self.grip_overlay(ui, &model, &view, rect, level, &d, d.place);
        self.camera_grip_overlay(ui, &model, &view, rect, level, key, &d, d.place);
        self.adaptive_overlay(ui, rect, &view);
        self.view_extent_overlay(ui, &model, &view, rect);
        self.stair_grip_overlay(ui, &model, &view, rect, level);
        // The ramp's flight or landing picked on its own: its outline, thick.
        if let Some((id, i)) = self.canvas.ramp_part
            && self.selection.as_slice() == [id]
            && let Some(Element::Ramp(r)) = model.elements.get(id)
            && let Some(piece) = bimcraft_core::ramps::pieces(&model, r).get(i)
        {
            let ring: Vec<Pos2> = piece.ring.iter().map(|q| pos(rect.min, view.px(*q))).collect();
            ui.painter_at(rect).add(Shape::closed_line(ring, Stroke::new(3.0, pal().accent)));
        }
        // Where the cursor snaps is worked out only while a grip is held to it.
        let cursor = self
            .drawing
            .grip
            .and_then(|_| ui.input(|i| i.pointer.latest_pos()))
            .map(|q| self.snap(&model, level, &view, (q.x - rect.min.x, q.y - rect.min.y), &[], false).at);
        self.line_grip_overlay(&ui.painter_at(rect), rect, &view, cursor);
        let under =
            ui.input(|i| i.pointer.hover_pos()).filter(|q| rect.contains(*q)).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        self.area_marks(&ui.painter_at(rect), |pt| pos(rect.min, view.px(pt)), under);
        self.area_plan_note(ui, rect);
        let spot_cursor = self
            .spot_grip
            .and_then(|_| ui.input(|i| i.pointer.latest_pos()))
            .map(|q| self.snap(&model, level, &view, (q.x - rect.min.x, q.y - rect.min.y), &[], false).at);
        self.spot_grip_overlay(&ui.painter_at(rect), rect, &view, spot_cursor);
        let pointer = self.tag_grip.and_then(|_| ui.input(|i| i.pointer.latest_pos())).map(|q| (q.x, q.y));
        self.tag_leader_overlay(&ui.painter_at(rect), rect, &view, (level, key), pointer);
        self.image_frames(&ui.painter_at(rect), rect, &view, key, hovered);
        self.image_grip_overlay(ui, &ui.painter_at(rect), rect, &view, key);
        self.note_grips(ui, &response, &ui.painter_at(rect), d.place, &d, key);
        self.routing_overlay(&ui.painter_at(rect), rect, level, &|q| view.px(q));
        crate::connectors::paint(&ui.painter_at(rect), &connectors, ui.input(|i| i.pointer.latest_pos()));
        self.layout_overlay(&ui.painter_at(rect), rect, &|q| view.px(q));
        self.scope_box_grip_overlay(ui, &ui.painter_at(rect), rect, &view, level);
        if let Some(region) = revision_region {
            self.revision_region_grip_overlay(&ui.painter_at(rect), &model, level, &view, rect, region);
        }
        self.shape_overlay(ui, &model, &view, rect, level);
        self.ceiling_slope_overlay(ui, &model, &view, rect);
        // The active view's alone: another drawing the number being typed would take the keyboard from its field.
        if !self.passive {
            self.temporary_dimension(ui, &model, &view, rect, (&*d, place), key);
            self.sketch_edge_dimension(ui, &model, &view, rect);
        }
        if self.canvas.drag.is_none() {
            self.placed_witness_named(&ui.painter_at(rect), &model, &view, key, local, (&*d, place));
        }
        if let Some((_, dim)) = self.witness_dimension(&model, key) {
            // On the dimension line, filled: what it measures to; at the witness line's end, open: its gap.
            for (at, of, which) in dimension_drag::witness_grips(&model, dim_dragged.as_ref().unwrap_or(dim)) {
                let at = pos(rect.min, view.px(at));
                if self.canvas.drag.is_none() && grip.is_some_and(|(r, g)| r == of && g == which) {
                    p.circle_filled(at, 9.0, canvas_pal().hover.gamma_multiply(0.45));
                }
                match which {
                    Grip::Target => _ = p.circle_filled(at, 5.0, canvas_pal().accent),
                    Grip::Gap => _ = p.circle(at, 4.5, canvas_pal().surface, Stroke::new(2.0, canvas_pal().accent)),
                }
            }
        }
        self.dimension_overlays(ui, &model, (&*d, place), &view, rect, key);
        self.dimension_number_grips(ui, &model, &view, rect, key);
        self.locks(ui, &model, &view, rect, key);
        self.pattern_locks(ui, &model, rect, &|q| pos(rect.min, view.px(q)), &d);
        self.flip_arrow_overlay(ui, &model, &view, rect, &d);
        self.grid_head_boxes(ui, &model, &view, rect, key);
        // A right click on Tab's chain takes it before the menu opens, as a click does; on a camera's mark it picks that
        // camera for its menu.
        if response.secondary_clicked() {
            self.canvas.witness_menu = local.and_then(|q| {
                let (id, dim) = self.witness_dimension(&model, key)?;
                match witness_grip_at(&model, &view, dim, q)? {
                    (of, Grip::Target) => Some((id, of)),
                    _ => None,
                }
            });
            let chain = self.canvas.chain_members();
            if !chain.is_empty() {
                self.pick_up(chain, Modifiers::NONE);
                self.canvas.chain_clear();
            }
            let reach = f64::from(PICK) / view.scale;
            self.right_click_railing(&model, |rl| {
                local.map(|q| view.mm(q)).filter(|q| !bimcraft_core::railings::parts_near(&model, rl, *q, reach).is_empty())
            });
            self.truss_here = local.and_then(|q| self.truss_under(&model, view.mm(q)));
            if self.tool == Tool::Modify
                && let Some(q) = local
            {
                let on_camera = |id: Id| matches!(model.elements.get(id), Some(Element::View3D(v)) if v.camera.is_some());
                let hit = render::camera_at(&model, key, &view, q)
                    .map(|(id, _)| id)
                    .or_else(|| d.pick(q, PICK).filter(|id| on_camera(*id)))
                    .or_else(|| {
                        render::camera_part_at(&model, key, &view, q)
                            .filter(|(id, part)| *part == render::CameraPart::Line || self.selection.as_slice() == [*id])
                            .map(|(id, _)| id)
                    });
                if let Some(id) = hit {
                    self.selection = vec![id];
                    self.raise_context();
                }
            }
        }
        self.context_menu(&response);
        self.nav_bar(ui, rect, key);
        // A ring that is filling needs the next frame, even when the pointer is still.
        if self.canvas.dwell.get().is_some_and(|d| !d.marked) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    /// A selection box in a section or an elevation, where nothing moves by dragging (in a plan, a
    /// drag from an element moves it): any drag with Modify but a crop region's grip's; on release,
    /// what `inside` finds between its corners (from the left, what's wholly inside; from the right,
    /// what it crosses too) is picked up. `shown` is what `inside` looks in. What to paint while it's dragged.
    pub(crate) fn drag_box(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        shown: BoxShown,
        inside: impl Fn((f32, f32), (f32, f32), bool) -> Vec<Id>,
    ) -> Vec<Shape> {
        let local = |p: Pos2| (p.x - rect.min.x, p.y - rect.min.y);
        if self.drag_begins(response)
            && let Some(o) = ui.input(|i| i.pointer.press_origin()).map(local)
        {
            self.canvas.prior = None;
            self.canvas.drag = Some(Drag::Box(o));
        }
        // A box egui drags no more, its view left with the button down, is no box when the view comes back.
        if matches!(self.canvas.drag, Some(Drag::Box(_))) && !response.dragged() && !response.drag_stopped() {
            self.canvas.drag = None;
        }
        let at = ui.input(|i| i.pointer.latest_pos()).map(local);
        if response.drag_stopped()
            && let (Some(Drag::Box(from)), Some(q)) = (self.canvas.drag.take(), at)
            && self.finish_drag()
        {
            self.pick_up(inside(from, q, q.0 < from.0), click_modifiers(ui));
        }
        // What it would take, were it let go here, for the view's next picture to light.
        let boxed = match (self.canvas.drag, at) {
            (Some(Drag::Box(from)), Some(q)) if from != q && self.boxing(ui) => {
                let found = self.canvas.box_finds([from, q], shown, || inside(from, q, q.0 < from.0));
                box_lights(&self.session.model, &self.selection, &found, self.box_takes(), click_modifiers(ui))
            }
            _ => {
                self.canvas.box_found = None;
                Vec::new()
            }
        };
        if boxed != self.canvas.boxed {
            self.canvas.boxed = boxed;
            ui.ctx().request_repaint();
        }
        match (self.canvas.drag, at) {
            (Some(Drag::Box(from)), Some(q)) => box_shapes(rect, from, q),
            _ => Vec::new(),
        }
    }

    /// Whether a drag of the section, elevation or sheet on screen begins now, and nothing of the view's own has it.
    fn drag_begins(&self, response: &Response) -> bool {
        response.drag_started_by(PointerButton::Primary)
            && self.tool == Tool::Modify
            && self.canvas.crop_drag.is_none()
            && self.canvas.callout_drag.is_none()
            && self.canvas.callout_mark_drag.is_none()
            && self.canvas.level_grip.is_none()
            && self.canvas.section_grip.is_none()
            && self.note_grip.is_none()
    }

    /// A drag in a section or an elevation, of the view `v`, that began `over` the wall or the roof whose pattern is picked: it shifts the
    /// pattern, to the nearest 10 mm, straight across or up with `Shift`. Whether one is on, for no selection box to be drawn, and how far
    /// it has gone, in the view's terms.
    pub(crate) fn pattern_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, v: &View, over: bool) -> Option<P2> {
        let local = |p: Pos2| (p.x - rect.min.x, p.y - rect.min.y);
        if self.drag_begins(response)
            && over
            && let Some(o) = ui.input(|i| i.pointer.press_origin()).map(local)
        {
            self.canvas.prior = None;
            self.canvas.drag = Some(Drag::Move { base: v.mm(o) });
        }
        let base = self.canvas.moving_from()?;
        let to = ui.input(|i| i.pointer.latest_pos()).map_or(base, |p| v.mm(local(p)));
        let mut by = P2(((to.0 - base.0) / 10.0).round() * 10.0, ((to.1 - base.1) / 10.0).round() * 10.0);
        if ui.input(|i| i.modifiers.shift) || self.constrain {
            by = if by.0.abs() >= by.1.abs() { P2(by.0, 0.0) } else { P2(0.0, by.1) };
        }
        if response.drag_stopped() {
            self.canvas.drag = None;
            if self.finish_drag() && by.length() > 0.0 {
                self.shift_pattern(by);
            }
        }
        Some(by)
    }

    /// The navigation bar of view `id`, at its top right as in Revit: fit, zoom in, zoom out.
    pub(crate) fn nav_bar(&mut self, ui: &mut Ui, rect: Rect, id: Id) {
        // The Archicad workspace puts navigation on the view control bar, where one exists.
        if crate::style::archicad() && self.graphic_view().is_some() {
            return;
        }
        let bar = Rect::from_min_size(self.nav_corner(rect), vec2(32.0, 80.0));
        self.canvas.bar = bar;
        ui.painter_at(rect).rect(bar, 6.0, pal().surface, Stroke::new(1.0, pal().border), StrokeKind::Inside);
        ui.scope_builder(UiBuilder::new().max_rect(bar.shrink(3.0)).layout(Layout::top_down(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if icon_button(ui, Icon::Fit, "Zoom to Fit").clicked() {
                self.canvas.fit(id);
            }
            if icon_button(ui, Icon::ZoomIn, "Zoom In").clicked() {
                self.canvas.zoom(id, 1.25);
            }
            if icon_button(ui, Icon::ZoomOut, "Zoom Out").clicked() {
                self.canvas.zoom(id, 0.8);
            }
        });
    }

    /// View `id`'s crop region over it, in `rect` through `view`: its outline, and with Modify, a
    /// grip at the middle of each edge. A drag from a grip moves that edge; on release, `crop`.
    /// What to paint over the view once it's drawn.
    pub(crate) fn crop_grips(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, id: Id) -> Vec<Shape> {
        // A Callout's boundary is its region, edited by `callout_grips` from either of its views.
        if matches!(self.session.model.elements.get(id), Some(Element::DetailView(_))) {
            return Vec::new();
        }
        let Some(region) = render::crop_region(&self.session.model, id) else { return Vec::new() };
        let at = |p: P2| pos(rect.min, view.px(p));
        // Crop Region Visible off: neither the region nor its grips.
        let m = &self.session.model;
        let (visible, boxed) = match m.elements.get(id) {
            Some(Element::Level(l)) => (l.crop_visible, l.view_scope_box.is_some()),
            Some(Element::PlanView(v)) => (v.crop_visible, v.scope_box.is_some()),
            Some(Element::Section(v) | Element::Elevation(v)) => (v.crop_visible, v.scope_box.is_some()),
            _ => (true, false),
        };
        if !visible {
            return Vec::new();
        }
        // On a scope box, the crop is the box's: its region shows (a plan's turned with the box), with no grips to move it.
        if boxed {
            let ring = match render::Crop::of(m, id).filter(|_| m.section(id).is_none()) {
                Some(c) => c.corners().map(at).to_vec(),
                None => {
                    let [lo, hi] = region;
                    [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(at).to_vec()
                }
            };
            return vec![Shape::closed_line(ring, Stroke::new(1.0, canvas_pal().muted))];
        }
        let modify = self.tool == Tool::Modify;
        if modify
            && response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && let Some(k) = geom::edge_grips(region).iter().position(|g| at(*g).distance(o) <= 8.0)
        {
            self.canvas.crop_drag = Some((id, k));
        }
        let held = self.canvas.crop_drag.filter(|(v, k)| *v == id && *k < ANNOTATION_EDGES).map(|(_, k)| k);
        let now = ui.input(|i| i.pointer.latest_pos()).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        let shown = match (held, now) {
            (Some(k), Some(p)) => geom::move_edge(region, k, round(p)),
            _ => region,
        };
        if response.drag_stopped()
            && let Some(k) = held
        {
            self.canvas.crop_drag = None;
            let moved = !self.canvas.quick()
                && shown != region
                && self.run("crop", json!({"view": id, "region": [point(shown[0]), point(shown[1])]})).is_some();
            // A section's start went along its line: what's on screen stays where it was.
            if moved && k == 0 && self.session.model.section(id).is_some() {
                self.canvas.slide(id, -shown[0].0);
            }
        }
        let [lo, hi] = shown;
        let ring = [lo, P2(hi.0, lo.1), hi, P2(lo.0, hi.1)].map(at).to_vec();
        let mut shapes = vec![Shape::closed_line(ring, Stroke::new(1.0, if held.is_some() { pal().accent } else { canvas_pal().muted }))];
        if modify {
            for g in geom::edge_grips(shown) {
                let r = Rect::from_center_size(at(g), vec2(9.0, 9.0));
                shapes.push(Shape::rect_filled(r, 1.0, pal().surface));
                shapes.push(Shape::rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle));
            }
        }
        shapes
    }

    /// Whether a drag holds the crop region or a Callout's boundary or mark.
    pub(crate) fn framing_dragged(&self) -> bool {
        self.canvas.crop_drag.is_some() || self.canvas.callout_drag.is_some() || self.canvas.callout_mark_drag.is_some()
    }

    /// View `id`'s annotation crop over it, while it is on and its crop region shows: a dashed outline, and with Modify, a grip on
    /// each side, which a drag sets that side's margin with. What to paint over the view.
    pub(crate) fn annotation_grips(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, id: Id) -> Vec<Shape> {
        use bimcraft_core::annotation_crop;
        let m = Arc::clone(&self.session.model);
        let visible = match m.elements.get(id) {
            Some(Element::Level(l)) => l.crop_visible,
            Some(Element::PlanView(v)) => v.crop_visible,
            Some(Element::Section(v) | Element::Elevation(v)) => v.crop_visible,
            _ => true,
        };
        let Some((own, was)) = annotation_crop::of(&m, id).filter(|a| a.on && visible).zip(annotation_crop::region(&m, id)) else {
            self.canvas.crop_drag = self.canvas.crop_drag.filter(|(_, k)| *k < ANNOTATION_EDGES);
            return Vec::new();
        };
        // A callout of a section is seen from its region's start; its annotation is placed along its parent's line.
        let offset = match m.elements.get(id) {
            Some(Element::DetailView(v)) if m.plan_level(id).is_none() => P2(v.region[0].0, 0.0),
            _ => P2(0.0, 0.0),
        };
        let at = |p: P2| pos(rect.min, view.px(p - offset));
        let modify = self.tool == Tool::Modify;
        if modify
            && self.canvas.crop_drag.is_none()
            && self.canvas.callout_drag.is_none()
            && self.canvas.callout_mark_drag.is_none()
            && response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && let Some(k) = annotation_crop::grips(&was).iter().position(|g| at(*g).distance(o) <= 8.0)
        {
            self.canvas.crop_drag = Some((id, ANNOTATION_EDGES + k));
        }
        let held = self.canvas.crop_drag.filter(|(v, _)| *v == id).and_then(|(_, k)| k.checked_sub(ANNOTATION_EDGES));
        let now = ui.input(|i| i.pointer.latest_pos()).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)) + offset);
        let next = held.zip(now).and_then(|(k, p)| annotation_crop::dragged(&m, id, k, p)).unwrap_or(own);
        // The handles are no crop region's: they say what they are, and a drag what it sets.
        let over = |q: Pos2| annotation_crop::grips(&was).iter().any(|g| at(*g).distance(q) <= 8.0);
        if modify && self.canvas.crop_drag.is_none() && response.hover_pos().is_some_and(over) {
            response.clone().on_hover_text_at_pointer(t("Annotation crop: notes, tags and dimensions out to here show. Drag to change."));
        }
        if held.is_some() && response.drag_stopped() {
            self.canvas.crop_drag = None;
            if !self.canvas.quick() && next != own {
                self.run(
                    "annotation_crop",
                    json!({"view": id, "left": next.left, "bottom": next.bottom, "right": next.right, "top": next.top}),
                );
            }
        }
        let shown = annotation_crop::region_with(&m, id, next).unwrap_or(was);
        let mut ring = shown.corners().map(at).to_vec();
        ring.extend(ring.first().copied());
        let stroke = Stroke::new(1.0, if held.is_some() { pal().accent } else { canvas_pal().muted });
        let mut shapes = Shape::dashed_line(&ring, stroke, 6.0, 4.0);
        if modify {
            for g in annotation_crop::grips(&shown) {
                shapes.push(
                    egui::epaint::CircleShape { center: at(g), radius: 4.5, fill: pal().surface, stroke: Stroke::new(1.5, pal().accent) }
                        .into(),
                );
            }
        }
        if let Some(k) = held.filter(|_| self.canvas.crop_drag.is_some()) {
            let text = crate::properties::paper_text(m.units, next.margins()[k]);
            let galley = ui.painter().layout_no_wrap(text, FontId::proportional(12.0), pal().accent);
            let by = Align2::LEFT_BOTTOM.anchor_size(at(annotation_crop::grips(&shown)[k]) + vec2(10.0, -8.0), galley.size());
            let by = inside(by, rect);
            shapes.push(Shape::rect_filled(by.expand2(vec2(3.0, 1.0)), 2.0, pal().surface.gamma_multiply(0.85)));
            shapes.push(Shape::galley(by.min, galley, pal().accent));
        }
        shapes
    }

    /// The boundary, its grips and the mark of the Callout selected alone with Modify: on the view it is placed on (`current`
    /// is its parent) or on the Callout's own view. A drag from a grip edits its region; a drag from its mark moves the mark.
    /// Both run `modify`, so the boundary and the view stay one region.
    pub(crate) fn callout_grips(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, current: Id) -> Vec<Shape> {
        let m = Arc::clone(&self.session.model);
        let Some((id, region, mark, on_parent, offset)) = (match self.selection.as_slice() {
            &[id] if self.tool == Tool::Modify => m.elements.get(id).and_then(|e| match e {
                Element::DetailView(v) if m.same(v.parent, current) => Some((id, v.region, v.mark, true, P2(0.0, 0.0))),
                Element::DetailView(v) if id == current => {
                    // A Callout's own view measures its section along the region, from 0: its parent's coordinates add that.
                    let offset = if m.plan_level(id).is_some() { P2(0.0, 0.0) } else { P2(v.region[0].0, 0.0) };
                    Some((id, v.region, v.mark, false, offset))
                }
                _ => None,
            }),
            _ => None,
        })
        .or_else(|| {
            // The Callout on screen shows its own boundary and grips while Modify is on, even before it is picked.
            match m.elements.get(current) {
                Some(Element::DetailView(v)) if self.tool == Tool::Modify => {
                    let offset = if m.plan_level(current).is_some() { P2(0.0, 0.0) } else { P2(v.region[0].0, 0.0) };
                    Some((current, v.region, v.mark, false, offset))
                }
                _ => None,
            }
        }) else {
            self.canvas.callout_drag = None;
            self.canvas.callout_mark_drag = None;
            return Vec::new();
        };
        let at = |p: P2| pos(rect.min, view.px(p - offset));
        let to_parent = |q: (f32, f32)| view.mm(q) + offset;
        let k = render::annotation(&m, current, *view);
        let r = (4.0 * bimcraft_core::sheet::DENSITY as f32) * k;
        let mark_at = |mark: Option<P2>, region: [P2; 2]| -> Pos2 {
            match mark {
                Some(p) => at(p),
                None => {
                    let corner = at(region[1]);
                    pos2(corner.x + 0.9 * r, corner.y - 0.9 * r)
                }
            }
        };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let marker = mark_at(mark, region);
            if on_parent && marker.distance(o) <= r + 4.0 {
                self.canvas.callout_mark_drag = Some(id);
            } else if let Some(k) = geom::edge_grips(region).iter().position(|g| at(*g).distance(o) <= 8.0) {
                self.canvas.callout_drag = Some((id, k));
            }
        }
        let held_edge = self.canvas.callout_drag.filter(|(v, _)| *v == id).map(|(_, k)| k);
        let held_mark = self.canvas.callout_mark_drag.filter(|v| *v == id).is_some();
        let now = ui.input(|i| i.pointer.latest_pos()).map(|q| to_parent((q.x - rect.min.x, q.y - rect.min.y)));
        let shown = match (held_edge, now) {
            (Some(k), Some(p)) => geom::move_edge(region, k, round(p)),
            _ => region,
        };
        if response.drag_stopped() {
            if held_edge.is_some() {
                self.canvas.callout_drag = None;
                if !self.canvas.quick() && shown != region {
                    self.run("modify", json!({"id": id, "region": [point(shown[0]), point(shown[1])]}));
                }
            }
            if held_mark {
                self.canvas.callout_mark_drag = None;
                if let Some(p) = now {
                    self.run("modify", json!({"id": id, "mark": point(round(p))}));
                }
            }
        }
        let ring = [shown[0], P2(shown[1].0, shown[0].1), shown[1], P2(shown[0].0, shown[1].1)].map(at).to_vec();
        let mut shapes = vec![Shape::closed_line(
            ring,
            Stroke::new(1.0, if held_edge.is_some() || held_mark { pal().accent } else { canvas_pal().muted }),
        )];
        if self.tool == Tool::Modify {
            for g in geom::edge_grips(shown) {
                let r = Rect::from_center_size(at(g), vec2(9.0, 9.0));
                shapes.push(Shape::rect_filled(r, 1.0, pal().surface));
                shapes.push(Shape::rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle));
            }
        }
        // The mark being dragged follows the pointer, its leader stopping on the boundary.
        if held_mark && let Some(p) = now {
            let old = mark_at(mark, shown);
            shapes.push(Shape::circle_filled(old, r + 3.0, pal().surface));
            let target = render::detail_boundary_point(shown, p);
            let cursor = at(p);
            let target = at(target);
            let (dx, dy) = (target.x - cursor.x, target.y - cursor.y);
            let len = dx.hypot(dy).max(1e-6);
            shapes.push(Shape::line_segment(
                [pos2(cursor.x + dx / len * r, cursor.y + dy / len * r), target],
                Stroke::new(1.0, canvas_pal().text),
            ));
            shapes.push(Shape::circle_filled(cursor, r, pal().surface));
            shapes.push(Shape::circle_stroke(cursor, r, Stroke::new(1.0, canvas_pal().text)));
        }
        shapes
    }

    /// The level selected alone, with Modify, in section or elevation `id` in `rect` through `view`:
    /// a grip at each end of its line. A drag from one moves that end along the line, and its extent
    /// with it (`Model::level_extent_along`); on release, `modify`. What to paint over the view.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn level_grips(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        view: &View,
        id: Id,
        ends: Option<(f64, f64)>,
    ) -> Vec<Shape> {
        let m = std::sync::Arc::clone(&self.session.model);
        let level = match self.selection.as_slice() {
            &[l] if self.tool == Tool::Modify => m.level(l).map(|lv| (l, lv.elevation)),
            _ => None,
        };
        let Some(((level, z), (a, b))) = level.and_then(|(l, z)| Some(((l, z), ends?))) else {
            self.canvas.level_grip = None;
            return Vec::new();
        };
        let at = |along: f64| pos(rect.min, view.px(P2(along, z)));
        // A jogged end's grip is where its head stands.
        let lifts = self.level_lifts(id, level, (a, b), view);
        let grip = |far: bool, along: f64| at(along) + vec2(0.0, if far { lifts.1 } else { lifts.0 });
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && let Some(far) = [(false, a), (true, b)].into_iter().find(|(far, e)| grip(*far, *e).distance(o) <= 8.0).map(|(far, _)| far)
        {
            self.canvas.level_grip = Some((level, far));
        }
        let held = self.canvas.level_grip.filter(|(l, _)| *l == level).map(|(_, far)| far);
        let now = ui.input(|i| i.pointer.latest_pos()).map(|q| round(view.mm((q.x - rect.min.x, q.y - rect.min.y))).0);
        let ends = match (held, now) {
            (Some(true), Some(to)) => (a, to.max(a + 100.0)),
            (Some(false), Some(to)) => (to.min(b - 100.0), b),
            _ => (a, b),
        };
        if response.drag_stopped()
            && let (Some(far), Some(to)) = (held, now)
        {
            self.canvas.level_grip = None;
            if !self.canvas.quick()
                && let Some([lo, hi]) = m.level_extent_along(level, id, far, to)
            {
                self.run("modify", json!({"id": level, "extent": [point(lo), point(hi)]}));
            }
        }
        let mut shapes = Vec::new();
        if held.is_some() {
            shapes.push(Shape::line_segment([at(ends.0), at(ends.1)], Stroke::new(1.5, pal().accent)));
        }
        for (far, e) in [(false, ends.0), (true, ends.1)] {
            let r = Rect::from_center_size(grip(far, e), vec2(9.0, 9.0));
            shapes.push(Shape::rect_filled(r, 1.0, pal().surface));
            shapes.push(Shape::rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle));
        }
        shapes
    }

    /// The framing system selected alone, with Modify: eight grips on its box in plan, four corners (nodes) and four side
    /// midpoints (edges). Dragging one writes the box to `envelope` through `framing_system`; the model's contour, its 3D
    /// wire box and the grips follow it.
    pub(crate) fn framing_grip_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View) -> bool {
        let m = Arc::clone(&self.session.model);
        let system = match self.selection.as_slice() {
            &[id] if self.tool == Tool::Modify => match m.elements.get(id) {
                Some(Element::FramingSystem(sys)) => Some((id, sys)),
                _ => None,
            },
            _ => None,
        };
        let Some((id, sys)) = system else {
            self.canvas.framing_grip = None;
            return false;
        };
        let Some((lo, hi)) = m.framing_system_box(sys) else {
            self.canvas.framing_grip = None;
            return false;
        };
        let grips = framing_grip_points(lo, hi);
        let screen = |q: P2| pos(rect.min, view.px(q));
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
            && let Some(k) = grips.iter().position(|q| screen(*q).distance(o) <= FRAMING_GRIP)
        {
            self.canvas.framing_grip = Some((id, k));
        }
        let held = self.canvas.framing_grip.filter(|(held, _)| *held == id).map(|(_, k)| k);
        if response.drag_stopped()
            && let (Some(k), Some(q)) = (held, ui.input(|i| i.pointer.latest_pos()))
        {
            let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
            let (lo, hi) = framing_dragged_box(lo, hi, k, p);
            self.canvas.framing_grip = None;
            self.run("framing_system", json!({"id": id, "envelope": [lo, hi]}));
            return true;
        }
        held.is_some()
    }

    /// The grips [`BimApp::framing_grip_drag`] holds, and the box a drag would leave: what to paint over the plan.
    pub(crate) fn framing_grip_shapes(&self, m: &Model, view: &View, rect: Rect) -> Vec<Shape> {
        let [id] = self.selection.as_slice() else { return Vec::new() };
        if self.tool != Tool::Modify {
            return Vec::new();
        }
        let id = *id;
        let Some(Element::FramingSystem(sys)) = m.elements.get(id) else { return Vec::new() };
        let Some((lo, hi)) = m.framing_system_box(sys) else { return Vec::new() };
        let held = self.canvas.framing_grip.filter(|(held, _)| *held == id);
        let (lo, hi) = match (held, self.canvas.cursor) {
            (Some((_, k)), Some(p)) => framing_dragged_box(lo, hi, k, p),
            _ => (lo, hi),
        };
        let at = |q: P2| pos(rect.min, view.px(q));
        let mut shapes = Vec::new();
        let corners = framing_grip_points(lo, hi);
        if held.is_some() {
            let ring: Vec<Pos2> = [corners[0], corners[1], corners[2], corners[3]].into_iter().map(at).collect();
            shapes.push(Shape::closed_line(ring, Stroke::new(1.5, pal().accent)));
        }
        for q in corners {
            let r = Rect::from_center_size(at(q), vec2(9.0, 9.0));
            shapes.push(Shape::rect_filled(r, 1.0, pal().surface));
            shapes.push(Shape::rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle));
        }
        shapes
    }

    /// Add `found` to the selection with Ctrl, take it away with Shift, else select just it.
    /// The walls whose outlines a box from `a` to `b` takes, in screen points: wholly inside it from the left, touching it
    /// too from the right, as Modify's box does.
    fn outline_walls_in_box(&self, m: &Model, view: &View, rect: Rect, a: (f32, f32), b: (f32, f32)) -> Vec<Id> {
        let at = |q: P2| {
            let (x, y) = view.px(q);
            pos2(rect.min.x + x, rect.min.y + y)
        };
        let r = Rect::from_two_pos(pos2(rect.min.x + a.0, rect.min.y + a.1), pos2(rect.min.x + b.0, rect.min.y + b.1));
        let crossing = b.0 < a.0;
        m.elements
            .iter()
            .filter(|(_, e)| matches!(e, Element::Wall(_)))
            .filter(|(id, _)| {
                let shown: Vec<Pos2> = walls::outline(m, **id).into_iter().map(at).collect();
                if shown.is_empty() {
                    return false;
                }
                if crossing {
                    shown.iter().any(|q| r.contains(*q)) || shown.windows(2).any(|w| r.intersects(Rect::from_two_pos(w[0], w[1])))
                } else {
                    shown.iter().all(|q| r.contains(*q))
                }
            })
            .map(|(&id, _)| id)
            .collect()
    }

    /// Whether a selection box is being dragged in a plan, a section or an elevation, the button still down.
    pub(crate) fn boxing(&self, ui: &Ui) -> bool {
        matches!(self.canvas.drag, Some(Drag::Box(_))) && self.canvas.holds(ui)
    }

    /// What letting a selection box go does with what it takes.
    pub(crate) fn box_takes(&self) -> BoxTakes {
        if self.railing_hosts.is_some_and(|e| e.pick.is_some()) {
            BoxTakes::Host
        } else if self.group_pick().is_some() {
            BoxTakes::Joins
        } else {
            BoxTakes::Selects
        }
    }

    pub(crate) fn pick_up(&mut self, found: Vec<Id>, mods: Modifiers) {
        // A wall sweep is picked only in the 3D view, after this (`orbit/sweep_edit.rs`).
        self.sweep_sel = None;
        self.reveal.sel = None;
        self.fascia_sel = None;
        self.gutter_sel = None;
        self.section_box_sel = None;
        // Edit Hosts' Add or Remove: the stair, ramp or floor picked joins the railing's hosts or leaves them.
        if self.railing_host_pick_up(&found) {
            return;
        }
        // Edit Group's Add or Remove: what is picked joins the group or leaves it, and isn't selected.
        if self.group_pick_up(&found) {
            return;
        }
        if mods.shift {
            self.selection.retain(|id| !found.contains(id));
            self.canvas.picked_at.retain(|id, _| self.selection.contains(id));
        } else if mods.command {
            for id in found {
                if !self.selection.contains(&id) {
                    self.selection.push(id);
                }
            }
            self.canvas.picked_at.retain(|id, _| self.selection.contains(id));
        } else {
            self.selection = found;
            // A fresh selection has no clicked point yet: the click that
            // made it records its own after this, and a box or a schedule
            // row, which has no one point, leaves the demarcation whole.
            self.canvas.picked_at.clear();
        }
        // Rows picked in a schedule leave the ribbon as it is: its tab came up with it.
        if !self.selection.is_empty() && !self.table_on_screen() {
            self.raise_context();
        }
    }

    /// The parameters a click puts down for `cat`, with the type (and a door's or window's family) picked for the tool.
    pub(crate) fn typed(&self, cat: &str, mut p: Value) -> Value {
        if matches!(cat, "door" | "window" | "column") {
            // Of a family, by default the project's usual door or window of one (a column's only when it's picked); else one of the project's own types.
            let (family, ty) = self.opening_pick(cat);
            if let Some(f) = family {
                p["family"] = json!(f);
            }
            if let Some(t) = ty {
                p["type"] = json!(t);
            }
        } else if let Some(t) = self.types.get(cat) {
            p["type"] = json!(t);
        }
        p
    }

    /// The opening both the ghost and the next click place. Measure facing from the physical centre
    /// of the resolved host, even for an arc or a wall drawn on a face rather than its centre line.
    fn opening_params(&self, m: &Model, v: &View, level: Id, at: (f32, f32), door: bool) -> Value {
        // Placed by a jamb, the click lands on what the snaps find (a wall's end, a crossing); by its middle, where it is.
        let cursor = if self.place_anchor == Anchor::Centre { v.mm(at) } else { self.snap_point(m, level, v, at, &[], false) };
        self.opening_params_at(m, Some(SNAP / v.scale), level, cursor, door)
    }

    /// A door's or a window's params for the point the menu chose (its jamb toward the wall's start, its middle, the other
    /// jamb) at `cursor`. Its middle comes to the middle of its stretch of wall within `near` mm, a click's; a typed point
    /// has none.
    fn opening_params_at(&self, m: &Model, near: Option<f64>, level: Id, cursor: P2, door: bool) -> Value {
        let cat = if door { "door" } else { "window" };
        let mut params = self.typed(cat, json!({"at": point(round(cursor)), "level": level}));
        let anchored = |e: &Element| {
            let (Element::Door(o) | Element::Window(o)) = e else { return None };
            let w = m.wall(o.host).filter(|w| w.arc == 0.0)?;
            let half = m.opening_dims(e).ok()?.width / 2.0;
            let u = (w.end - w.start).unit();
            match self.place_anchor {
                Anchor::Start => Some(cursor + u * half),
                Anchor::End => Some(cursor - u * half),
                Anchor::Centre => None,
            }
        };
        if let Some(at) = opening_of(m, &params, door).ok().as_ref().and_then(anchored) {
            params["at"] = point(micron(at));
        }
        if let Ok(Element::Door(o) | Element::Window(o)) = opening_of(m, &params, door) {
            if let Some(middle) = near.filter(|_| self.place_anchor == Anchor::Centre).and_then(|near| m.centred(&o, near)) {
                params["offset"] = json!(middle);
            }
            if let Some(w) = m.wall(o.host) {
                let side = Axis::of(w).project(cursor).1 < walls::centre(m, w);
                let family = o.family.as_deref();
                let flips = if door { m.door_flips(family, &o.type_name) } else { m.window_flips(family) };
                self.place_flipped(&mut params, door, side, flips);
            }
        }
        params
    }

    /// How far dragging the selection from `base` to the pointer at `at` moves it: the pointer snaps as the Move tool's
    /// second point does, against the rest of the plan but never what moves (`avoid`); a lone door or window then slides to
    /// the middle of its stretch of wall when it comes within `SNAP` px of it.
    #[allow(clippy::too_many_arguments)]
    fn dragged(&self, m: &Model, level: Id, v: &View, base: P2, at: (f32, f32), avoid: &[Id], square: bool) -> P2 {
        let to = self.snap_point_without(m, level, v, at, &[base], square, avoid);
        let by = to - base;
        let &[id] = self.selection.as_slice() else { return by };
        // A dimension's line moves only square to itself, as far as the drag goes that way: along it, it stays put.
        if let Some(Element::Dimension(d)) = m.elements.get(id) {
            let (n, _) = m.crossings(d);
            let off = n.perp();
            return if off.length() > 1e-9 { off * by.dot(off) } else { P2(0.0, 0.0) };
        }
        if let Some(Element::Tag(t)) = m.elements.get(id) {
            return m.tag_home(t, by).unwrap_or(by);
        }
        let Some(Element::Door(o) | Element::Window(o)) = m.elements.get(id) else { return by };
        let Some(w) = m.wall(o.host).filter(|w| w.arc == 0.0) else { return by };
        let u = (w.end - w.start).unit();
        let moved = bimcraft_core::model::Opening { offset: o.offset + by.dot(u), ..o.clone() };
        m.centred(&moved, SNAP / v.scale).map_or(by, |middle| by + u * (middle - moved.offset))
    }

    /// The selected tags as dragging them `by` leaves them, when nothing else is selected; none past [`TAG_GHOSTS`], which are
    /// shown moved whole.
    pub(crate) fn tags_moved(&self, m: &Model, by: P2) -> Option<Vec<Element>> {
        if self.selection.is_empty() || self.selection.len() > TAG_GHOSTS {
            return None;
        }
        let moved = |id: &Id| match m.elements.get(*id) {
            Some(Element::Tag(t)) => Some(Element::Tag(m.tag_moved(t, by))),
            _ => None,
        };
        self.selection.iter().map(moved).collect()
    }

    /// Where the type of the tag selected alone puts it, when dragging it `by` takes it there.
    fn tag_home(&self, m: &Model, by: P2) -> Option<P2> {
        let &[id] = self.selection.as_slice() else { return None };
        let Some(Element::Tag(t)) = m.elements.get(id) else { return None };
        let home = m.tag_home(t, by).filter(|home| home.dist(by) < 1e-6)?;
        Some(m.tag_head(t)?.1 + home)
    }

    pub(crate) fn click(&mut self, m: &Model, (level, key): (Id, Id), v: &View, at: (f32, f32), hovered: Option<Id>, mods: Modifiers) {
        // Edit Dimension References: picks take references out or put them in, a click away fixes the line.
        if self.dimension_refs_edit.is_some() {
            self.dimension_refs_click(m, key, v, at, hovered);
            return;
        }
        if self.click_elsewhere(self.sheet) {
            return;
        }
        if let Tool::CurtainGrid { .. } = self.tool {
            self.curtain_grid_click();
            return;
        }
        // A soffit sketch's padlock clicked: opened or shut, nothing drawn.
        if matches!(self.tool, Tool::Modify | Tool::SketchLine(_) | Tool::SketchPick | Tool::SketchPickRoof)
            && self.sketch.is_some()
            && self.padlock_click(self.canvas.screen(v.mm(at)))
        {
            return;
        }
        // Walls' Outline's panel is open: its clicks pick walls before this (`canvas.rs`), so nothing reaches the tool.
        // A drafting view is its own 2D sheet: what is dimensioned there names the view, not a level.
        let drafting = matches!(m.elements.get(key), Some(Element::DraftingView(_)));
        match &self.tool {
            // Not a plan's (`tool_views.rs`); what a drafting view takes of them it took already.
            Tool::Table
            | Tool::Legend
            | Tool::NoteBlock
            | Tool::GraphicLegend
            | Tool::WallSweep
            | Tool::WallReveal
            | Tool::Fascia
            | Tool::Gutter
            | Tool::Downspout => {}
            Tool::SweepReturns { .. } | Tool::SweepWalls { .. } | Tool::FasciaSegments { .. } => self.camera_click(None),
            &Tool::RoofEdge { slopes } if self.sketch.is_some() => {
                let hit = self.sketch.as_ref().and_then(|sk| sk.line_at(v.mm(at), f64::from(PICK) / v.scale));
                self.slope_sketch_line(hit, slopes);
            }
            &Tool::Vertex { delete } if self.sketch.is_some() => self.vertex_click(None, v.mm(at), f64::from(PICK) / v.scale, delete),
            Tool::Split | Tool::Trim(_) | Tool::TrimTo { .. } | Tool::Offset if self.sketch.is_some() => {
                let p = self.snap(m, level, v, at, &[], false).at;
                self.sketch_modify(p, v.mm(at), f64::from(PICK) / v.scale);
            }
            Tool::Modify | Tool::SketchLine(_) | Tool::SketchPick | Tool::SketchPickRoof if self.sketch.is_some() => {
                let from = match &self.tool {
                    Tool::SketchLine(chain) if self.shape() == draw::Shape::Line => chain.clone(),
                    Tool::SketchLine(chain) if chain.len() < 2 => chain.clone(),
                    _ => Vec::new(),
                };
                let p = self.snap(m, level, v, at, &from, mods.shift).at;
                self.sketch_click(m, p, v.mm(at), f64::from(PICK) / v.scale, hovered, mods);
            }
            // A sketch tool with the sketch gone: nothing to draw into.
            Tool::SketchLine(_) | Tool::SketchPick | Tool::SketchPickRoof => self.tool = Tool::Modify,
            Tool::CurtainGrid { .. } | Tool::CurtainSegment { .. } => {}
            // A click on the stair already selected, one drawn along a line, picks the flight or landing under it.
            Tool::Modify
                if !mods.shift
                    && !mods.command
                    && hovered.is_some()
                    && self.selection.as_slice() == hovered.as_slice()
                    && let Some(Element::Stair(st)) = hovered.and_then(|id| m.elements.get(id))
                    && !st.path.is_empty()
                    && let Some(i) = bimcraft_core::stairs::part_at(st, v.mm(at)) =>
            {
                self.canvas.stair_part = hovered.map(|id| (id, i));
            }
            // A click on the ramp already selected picks the flight or landing under it.
            Tool::Modify
                if !mods.shift
                    && !mods.command
                    && hovered.is_some()
                    && self.selection.as_slice() == hovered.as_slice()
                    && let Some(Element::Ramp(r)) = hovered.and_then(|id| m.elements.get(id))
                    && let Some(i) = bimcraft_core::ramps::pieces(m, r).iter().position(|p| geom::contains(&p.ring, v.mm(at))) =>
            {
                self.canvas.ramp_part = hovered.map(|id| (id, i));
            }
            Tool::Modify => {
                self.canvas.stair_part = None;
                self.canvas.ramp_part = None;
                // A chain Tab lit is taken whole; a plain click still takes the one line under the pointer.
                let chain = self.canvas.chain_members();
                let picked = if chain.is_empty() { hovered.into_iter().collect() } else { chain };
                self.pick_up(picked.clone(), mods);
                // Where each picked element was clicked: a slab the rooms
                // have cut demarcates the room of the cell clicked. A
                // Shift click took its element away and records nothing.
                if !mods.shift {
                    for id in picked {
                        if self.selection.contains(&id) {
                            self.canvas.picked_at.insert(id, v.mm(at));
                        }
                    }
                }
                self.canvas.chain_clear();
            }
            Tool::PickNewHost => self.rehost_click(hovered, v.mm(at), SNAP / v.scale),
            Tool::Door | Tool::Window
                if hovered.is_some_and(|id| m.wall(id).is_some_and(|w| bimcraft_core::curtain::pattern(m, w).is_some())) =>
            {
                let door = matches!(self.tool, Tool::Door);
                let host = hovered.unwrap_or_default();
                let up = if door { 1.0 } else { 900.0 };
                if !self.place_opening_in_panel(host, v.mm(at), up, door) {
                    self.status = Status {
                        text: t("Click a panel of the curtain wall to put the opening in.").into(),
                        error: true,
                        folders: Vec::new(),
                    };
                }
            }
            Tool::Door | Tool::Window => {
                let door = matches!(self.tool, Tool::Door);
                let cat = if door { "door" } else { "window" };
                let p = self.opening_params(m, v, level, at, door);
                // The placement takes the pending hand and face; the next one starts as placed.
                if self.run(cat, p).is_some() {
                    self.forget_flips();
                }
            }
            Tool::Room => {
                self.place_room(json!(point(round(v.mm(at)))), level);
            }
            Tool::Area => self.place_area(round(v.mm(at))),
            Tool::AreaWalls => {
                if let Some(wall) = hovered {
                    self.area_wall_click(wall);
                }
            }
            Tool::Level => {}
            Tool::Elevation => match hovered {
                Some(id) => {
                    self.run("elevation", json!({"on": id, "at": point(round(v.mm(at)))}));
                }
                None => {
                    self.status = Status {
                        text: t("Click a straight wall, a line or a slab's edge for the elevation to look at.").into(),
                        error: false,
                        folders: Vec::new(),
                    }
                }
            },
            Tool::Wall(_) if self.shape() == draw::Shape::Fillet => {
                let picked = hovered.filter(|id| m.wall(*id).is_some());
                self.fillet_pick(picked.map(draw::Picked::Element), v.mm(at));
            }
            Tool::Wall(_) if self.shape() == draw::Shape::PickLines => {
                if let Some(c) = hovered.and_then(|id| self.picked_curve(id, v.mm(at))) {
                    self.make_walls(level, &[c]);
                }
            }
            // A reference plane, a grid or a separation line along the line picked, beside it by the Offset on the side clicked.
            Tool::ReferencePlane(_) | Tool::Grid(_) | Tool::RoomSeparator(_) if self.shape() == draw::Shape::PickLines => {
                match hovered.and_then(|id| self.picked_curve(id, v.mm(at))).as_ref().and_then(Self::straight_ends) {
                    Some((a, b)) => match self.tool {
                        Tool::Grid(_) => {
                            let mut params = json!({"start": point(a), "end": point(b)});
                            if let Some(type_name) = self.grid_type_for() {
                                params["type"] = json!(type_name);
                            }
                            self.run("grid", params);
                        }
                        Tool::RoomSeparator(_) => {
                            self.run("room_separator", json!({"points": [point(a), point(b)], "level": level}));
                        }
                        _ => {
                            self.run("reference_plane", json!({"start": point(a), "end": point(b), "level": level}));
                        }
                    },
                    None => {
                        let text = t("Pick Lines: click a straight line, a wall or a grid to run along.");
                        self.status = Status { text: text.into(), error: false, folders: Vec::new() };
                    }
                }
            }
            Tool::Wall(_) if self.shape() == draw::Shape::PickFaces => {
                match bimcraft_core::massing::face_at(m, v.mm(at), 2.0 * f64::from(PICK) / v.scale) {
                    Some((mass, face)) => {
                        let mut p = json!({"mass": mass, "faces": [face]});
                        if let Some(t) = self.types.get("wall") {
                            p["type"] = json!(t);
                        }
                        self.run("wall_by_face", p);
                    }
                    None => self.status = Status { text: t("Pick Faces: click a face of a mass").into(), error: true, folders: Vec::new() },
                }
            }
            Tool::Wall(_)
            | Tool::Grid(_)
            | Tool::ReferencePlane(_)
            | Tool::RoomSeparator(_)
            | Tool::Move(_)
            | Tool::Copy(_)
            | Tool::Section(_)
            | Tool::Camera(_)
            | Tool::Run(..)
            | Tool::Truss(_)
            | Tool::TrussRun(_)
            | Tool::Member(_) => {
                let chain: Vec<P2> = match &self.tool {
                    Tool::Wall(chain) => chain.clone(),
                    Tool::Grid(start)
                    | Tool::ReferencePlane(start)
                    | Tool::RoomSeparator(start)
                    | Tool::Move(start)
                    | Tool::Copy(start)
                    | Tool::Section(start)
                    | Tool::Camera(start)
                    | Tool::Run(_, start)
                    | Tool::Truss(start) => start.iter().copied().collect(),
                    Tool::TrussRun([_, end]) => vec![*end],
                    Tool::Member(pl) => pl.start.iter().copied().collect(),
                    _ => Vec::new(),
                };
                // A shape's points past its second follow no guide from the points before.
                let chain = match (&self.tool, self.shape()) {
                    (Tool::Wall(_), draw::Shape::Line) => chain,
                    (Tool::Wall(_), _) if chain.len() >= 2 => Vec::new(),
                    (Tool::Wall(_), _) => chain.last().copied().into_iter().collect(),
                    _ => chain,
                };
                let square = mods.shift || (self.constrain && matches!(self.tool, Tool::Move(_) | Tool::Copy(_)));
                let pt = self.snap_point(m, level, v, at, &chain, square);
                // A click places what the preview shows: the reading's numbers lock the point as `Enter` does.
                let points = self.points().cloned().unwrap_or_default();
                let pt = self.typed_end(&points, pt);
                self.place(level, pt);
                if self.drawing.armed {
                    self.clear_typed();
                }
            }
            // The point that stays, or the two whose length is typed: snapped as any point, Shift squaring the second.
            &Tool::Scale(step) => {
                let from: Vec<P2> = match step {
                    crate::scale::Step::Second(a) => vec![a],
                    _ => Vec::new(),
                };
                let pt = self.snap_point(m, level, v, at, &from, mods.shift && !from.is_empty());
                self.scale_point(pt);
            }
            &Tool::Rotate { centre, start, place } => {
                self.tool = match (place, start) {
                    (true, _) => Tool::Rotate { centre: self.snap_point(m, level, v, at, &[], false), start: None, place: false },
                    // The angle's rays snap as any point does, with the angle guides running from the centre.
                    (false, None) => Tool::Rotate { centre, start: Some(self.snap_point(m, level, v, at, &[centre], false)), place: false },
                    (false, Some(from)) => {
                        let to = self.snap_point(m, level, v, at, &[centre], false);
                        return self.turn(centre, angle_between(centre, from, to, 0.0));
                    }
                };
            }
            Tool::ExportRegion(_) => self.export_region_at(v.mm(at)),
            Tool::SpecifyPoint => {
                // Snapped as any point, through the preview's one landing; its height by what it snapped to.
                let (f, found) = self.landed(m, level, v, at, &[], false);
                let source = f.source;
                let p = Self::on_guide(f, &found);
                let z = bimcraft_core::coordinates::picked_z(m, level, p, source);
                self.specify_at([p.0, p.1, z]);
            }
            &Tool::RotateNorth { centre, start, place } => {
                self.tool = match (place, start) {
                    (true, _) => Tool::RotateNorth { centre: self.snap_point(m, level, v, at, &[], false), start: None, place: false },
                    (false, None) => {
                        Tool::RotateNorth { centre, start: Some(self.snap_point(m, level, v, at, &[centre], false)), place: false }
                    }
                    (false, Some(from)) => {
                        let to = self.snap_point(m, level, v, at, &[centre], false);
                        let angle = angle_between(centre, from, to, 0.0);
                        return self.rotate_project_north(Some(angle), Some(centre));
                    }
                };
            }
            // A label line across a toposolid's contours: its start, then its end, which makes it.
            &Tool::LabelContours(id, first) => {
                let p = self.snap_point(m, level, v, at, first.as_slice(), mods.shift);
                match first {
                    None => self.tool = Tool::LabelContours(id, Some(p)),
                    Some(a) if a.dist(p) > TOL => {
                        self.tool = Tool::LabelContours(id, None);
                        self.run("label_contours", json!({"id": id, "from": [a.0, a.1], "to": [p.0, p.1]}));
                    }
                    Some(_) => {}
                }
            }
            // The surface tools: a reading kept, a point interpolated, a grade between two clicks, a legend placed.
            Tool::GroundHeight => self.ground_height_click(v.mm(at)),
            Tool::InterpolatePoint(id, picked) => {
                let (id, picked) = (*id, picked.clone());
                let p = self.snap_point(m, level, v, at, &picked, mods.shift);
                self.interpolate_click(id, picked, p);
            }
            &Tool::Grade(id, first) => {
                let p = self.snap_point(m, level, v, at, first.as_slice(), mods.shift);
                match first {
                    None => self.tool = Tool::Grade(id, Some(p)),
                    Some(a) if a.dist(p) > TOL => self.grade_click(id, a, p),
                    Some(_) => {}
                }
            }
            Tool::AnalysisLegend => self.analysis_legend_click(key, v.mm(at)),
            Tool::IrrigationLegend => self.irrigation_legend_click(key, v.mm(at)),
            // A ruler: its start, then its end, which stays on show until Esc or another start.
            &Tool::Measure(first) => {
                let p = self.snap_point(m, level, v, at, first.as_slice(), mods.shift);
                self.measure_plan_point(p);
            }
            // Array's points snap as any point, Shift squaring them to the first; a path is the line under the cursor.
            &Tool::Array(step) => {
                let from: Vec<P2> = BimApp::array_from(step).into_iter().collect();
                let pt = self.snap_point(m, level, v, at, &from, mods.shift && !from.is_empty());
                self.array_point(pt, hovered);
            }
            // While sketching, a straight sketch line is an axis too.
            Tool::Mirror { draw: false, .. } if self.sketch.is_some() => {
                let hit = self.sketch.as_ref().and_then(|sk| sk.line_at(v.mm(at), f64::from(PICK) / v.scale));
                let axis = self.sketch_axis(m, hit, hovered, v.mm(at));
                self.sketch_mirror_pick(axis);
            }
            Tool::Mirror { draw: false, .. } => {
                if let Some(axis) = hovered.and_then(|id| nearest_line(m, id, v.mm(at))) {
                    self.reflect(axis);
                }
            }
            &Tool::Mirror { draw: true, start } => {
                let p = self.snap_point(m, level, v, at, start.as_slice(), mods.shift);
                match start {
                    None => self.tool = Tool::Mirror { draw: true, start: Some(p) },
                    Some(a) => self.reflect((a, p)),
                }
            }
            &Tool::Align(reference) => match (
                reference,
                alignment_pick(m, key, self.sketch.as_ref(), reference, hovered, v.mm(at), 2.0 * f64::from(PICK) / v.scale),
            ) {
                (None, Some((picked, line, _))) => {
                    self.drawing.align_reference = Some(picked);
                    self.drawing.align_lock = None;
                    self.drawing.pattern_offer = None;
                    self.tool = Tool::Align(Some(line));
                }
                (Some(r), Some((draw::Picked::Sketch(i), line, _))) => self.align_sketch(r, i, line),
                (Some(r), Some((draw::Picked::Element(id), line, true))) => {
                    let to = match self.drawing.align_reference {
                        Some(draw::Picked::Element(to)) => Some(to),
                        _ => None,
                    };
                    self.align_pattern(m, r, to, id, line);
                }
                (Some(r), Some((draw::Picked::Element(id), line, false))) => self.align(r, id, line),
                _ => {}
            },
            Tool::Trim(_) | Tool::TrimTo { .. } => self.trim_click(hovered, v.mm(at)),
            &Tool::CutGeometry { uncut, target } => match (target, hovered) {
                // A curtain wall, or a wall in a curtain panel's place, is refused as the command would refuse it.
                (None, Some(target)) if !uncut && m.curtain_refusal(target).is_some() => {
                    self.status = Status { text: curtain_refusal(m, target), error: true, folders: Vec::new() };
                }
                (None, Some(target)) => {
                    self.canvas.geometry_first_in = Some((key, matches!(self.sheet, Sheet::Ceiling(_))));
                    self.tool = Tool::CutGeometry { uncut, target: Some(target) };
                }
                (Some(target), Some(cutter)) => {
                    let params = json!({"target": m.guid(target), "cutter": m.guid(cutter)});
                    let family = match m.elements.get(cutter) {
                        Some(Element::Component(x)) => x.family.clone(),
                        _ => String::new(),
                    };
                    if self.run(if uncut { "uncut_geometry" } else { "cut_geometry" }, params).is_none() && m.wall(target).is_some() {
                        self.status.text = cut_refusal(&self.status.text, &family);
                    }
                    self.tool = Tool::CutGeometry { uncut, target: None };
                }
                _ => {}
            },
            &Tool::JoinGeometry { mode, first } => match (first, hovered) {
                (_, Some(a)) if mode != JoinMode::Unjoin && m.curtain_refusal(a).is_some() => {
                    self.status = Status { text: curtain_refusal(m, a), error: true, folders: Vec::new() };
                }
                (None, Some(a)) => {
                    self.canvas.geometry_first_in = Some((key, matches!(self.sheet, Sheet::Ceiling(_))));
                    self.tool = Tool::JoinGeometry { mode, first: Some(a) };
                }
                (Some(a), Some(b)) => {
                    match self.run(mode.command(), json!({"first": m.guid(a), "second": m.guid(b)})) {
                        // Report the result in the plan, where the joined solids have no visible change.
                        Some(reply) => {
                            let now = |key: &str, or: Id| named(m, reply[key].as_u64().unwrap_or(or));
                            let text = match mode {
                                JoinMode::Join => tf("Joined: {} cuts {}.", &[&named(m, a), &named(m, b)]),
                                JoinMode::Switch => tf("Switched: {} now cuts {}.", &[&now("first", a), &now("second", b)]),
                                JoinMode::Unjoin => tf("Unjoined: {} and {}.", &[&named(m, a), &named(m, b)]),
                            };
                            self.status = Status { text, error: false, folders: Vec::new() };
                        }
                        None => self.status.text = join_refusal(&self.status.text, m),
                    }
                    self.tool = Tool::JoinGeometry { mode, first: None };
                }
                _ => {}
            },
            Tool::Split => {
                if let Some(id) = hovered {
                    let at = self.snap_point(m, level, v, at, &[], false);
                    self.run("split", json!({"id": id, "at": point(at)}));
                }
            }
            Tool::Offset => {
                if let Some(id) = hovered.filter(|id| draw::drafted(m, *id)) {
                    match m.units.parse(&self.offset).filter(|d| *d > 0.0) {
                        Some(d) => {
                            self.run("offset", json!({"id": id, "distance": d, "toward": point(v.mm(at)), "copy": self.offset_copy}));
                        }
                        None => {
                            self.status =
                                Status { text: tf("offset: `{}` is not a distance", &[&self.offset]), error: true, folders: Vec::new() }
                        }
                    }
                } else if let Some(id) = hovered
                    && let Some(by) = self.offset_by(m, id, v.mm(at))
                {
                    self.run(if self.offset_copy { "copy" } else { "move" }, json!({"ids": [id], "by": point(by)}));
                }
            }
            &Tool::Vertex { delete } => {
                let p = self.snap(m, level, v, at, &[], false).at;
                self.vertex_click(hovered, if delete { v.mm(at) } else { p }, f64::from(PICK) / v.scale, delete);
            }
            Tool::Demolish => {
                if let Some(id) = hovered {
                    self.demolish(id);
                }
            }
            Tool::Linework => {
                if let Some(id) = hovered {
                    let mut p = json!({"view": key, "id": id, "at": point(v.mm(at))});
                    match self.linework_style.as_str() {
                        crate::linestyles::INVISIBLE => p["invisible"] = json!(true),
                        crate::linestyles::BY_CATEGORY => p["remove"] = json!(true),
                        style => p["style"] = json!(style),
                    }
                    self.run("linework", p);
                }
            }
            // Paint works in the 3D view, which it opens from a plan; the plan's tool goes back to Modify.
            // `align_material.rs` takes its own clicks.
            Tool::Paint | Tool::Unpaint | Tool::AlignMaterial => {}
            // An endpoint or a reference under the cursor joins the dimension; a click away from them places it, laid as
            // its mode says.
            Tool::Dimension(mode, refs) => {
                let (mode, mut refs) = (*mode, refs.clone());
                let picked = self
                    .dimension_reference_hover
                    .filter(|(id, _)| Some(*id) == hovered)
                    .map(|(_, r)| r)
                    .or_else(|| dimension_choice(m, &refs, hovered, v.mm(at), 2.0 * f64::from(PICK) / v.scale, self.dim_prefer));
                self.dimension_reference_hover = None;
                match picked {
                    Some(r) => {
                        // A reference picked again is taken out, as Revit's dimension tool does.
                        if let Some(i) = refs.iter().position(|x| *x == r) {
                            refs.remove(i);
                        } else {
                            refs.push(r);
                        }
                        self.tool = Tool::Dimension(mode, refs);
                    }
                    None if refs.len() >= 2 => {
                        let at = round(v.mm(at));
                        let (kind, orient) = mode.kind(m, &refs, at);
                        let mut p = json!({"kind": kind, "refs": refs, "at": point(at), "level": key});
                        if drafting {
                            p["view"] = json!(key);
                        }
                        if let Some(o) = orient {
                            p["orient"] = json!(o);
                        }
                        if let Some(t) = self.dimension_type_for(kind) {
                            p["type"] = json!(t);
                        }
                        if self.run("dimension", p).is_some() {
                            self.tool = Tool::Dimension(mode, Vec::new());
                        }
                    }
                    None => {}
                }
            }
            // Two lines that meet, then where the arc goes.
            Tool::Angular(refs) => {
                let mut refs = refs.clone();
                match hovered.and_then(|id| reference_for(m, DimKind::Angular, refs.first(), id, v.mm(at), 2.0 * f64::from(PICK) / v.scale))
                {
                    Some(r) if refs.len() < 2 && !refs.contains(&r) => {
                        refs.push(r);
                        self.tool = Tool::Angular(refs);
                    }
                    _ if refs.len() == 2 => {
                        let mut p = json!({"kind": "angular", "refs": refs, "at": point(round(v.mm(at))), "level": key});
                        if drafting {
                            p["view"] = json!(key);
                        }
                        if self.run("dimension", p).is_some() {
                            self.tool = Tool::Angular(Vec::new());
                        }
                    }
                    _ => {}
                }
            }
            // What is round, then (an arc length's) two points on its arc if it measures part of it, then where it goes.
            Tool::Round(kind, picked) => {
                let (kind, mut picked) = (*kind, picked.clone());
                let near = 2.0 * f64::from(PICK) / v.scale;
                let on_arc = match (kind, picked.first()) {
                    (DimKind::ArcLength, Some(arc)) => hovered.and_then(|id| bimcraft_core::dims::arc_point(m, arc, id, v.mm(at), near)),
                    _ => None,
                };
                match (picked.len(), on_arc) {
                    (0, _) => {
                        if let Some(r) = hovered.and_then(|id| bimcraft_core::dims::round_at(m, id, v.mm(at), kind)) {
                            self.tool = Tool::Round(kind, vec![r]);
                        }
                    }
                    (1 | 2, Some(r)) if !picked.contains(&r) => {
                        picked.push(r);
                        self.tool = Tool::Round(kind, picked);
                    }
                    (2, _) => {}
                    _ => {
                        let mut p = json!({"kind": kind, "refs": picked, "at": point(round(v.mm(at))), "level": key});
                        if drafting {
                            p["view"] = json!(key);
                        }
                        if let Some(t) = self.dimension_type_for(kind) {
                            p["type"] = json!(t);
                        }
                        if self.run("dimension", p).is_some() {
                            self.tool = Tool::Round(kind, Vec::new());
                        }
                    }
                }
            }
            Tool::Text => self.write_note(key, round(v.mm(at))),
            Tool::DetailGroup => {
                let p = self.snap_point(m, level, v, at, &[], false);
                self.place_group(key, p)
            }
            Tool::ModelGroup => {
                let p = self.snap_point(m, level, v, at, &[], false);
                self.place_model_group(level, p)
            }
            Tool::Paste => {
                let p = self.snap_point(m, level, v, at, &[], false);
                self.paste_at(key, p)
            }
            Tool::PickLevel => {
                self.status =
                    Status { text: t("click a level line in a section or an elevation").into(), error: true, folders: Vec::new() };
            }
            &Tool::RepeatingDetail(start) => {
                let p = self.snap_point(m, level, v, at, start.as_slice(), mods.shift);
                match start {
                    None => self.tool = Tool::RepeatingDetail(Some(p)),
                    Some(a) => {
                        if self.repeat(key, a, p) {
                            self.tool = Tool::RepeatingDetail(None);
                        }
                    }
                }
            }
            Tool::Spot => {
                self.run("spot", json!({"at": point(round(v.mm(at))), "view": key}));
            }
            Tool::NorthArrow => {
                self.run("north_arrow", json!({"at": point(round(v.mm(at))), "view": key}));
            }
            Tool::SpotSlope => {
                self.run("spot_slope", json!({"at": point(round(v.mm(at))), "view": key}));
            }
            Tool::SpotCoordinate(first) => {
                let first = *first;
                let from: Vec<P2> = first.into_iter().collect();
                let p = self.snap_point(m, level, v, at, &from, mods.shift);
                self.spot_coordinate_click(key, first, p);
            }
            Tool::Acquire => {
                if let Some(id) = hovered {
                    self.acquire_from(id);
                }
            }
            &Tool::FramingCallout(start) => {
                let p = round(v.mm(at));
                match start {
                    None => {
                        if let Some(id) = hovered {
                            self.tool = Tool::FramingCallout(Some((id, p)));
                        }
                    }
                    Some((host, a)) => {
                        // The same spot again (within a few pixels): across the field, as the command lays it.
                        let span = if a.dist(p) * v.scale < 6.0 { json!(true) } else { json!([point(a), point(p)]) };
                        self.run("tag", json!({"ids": [host], "level": key, "span": span}));
                        self.tool = Tool::FramingCallout(None);
                    }
                }
            }
            Tool::FramingTag => {
                if let Some((id, _, key_of)) = framing_member_at(m, hovered, v.mm(at), v.scale) {
                    self.run("tag", json!({"ids": [id], "level": key, "member": key_of, "leader": self.tag_leader}));
                } else {
                    let text = t("No framing member here: click on a joist, rafter, stud or beam.").into();
                    self.status = Status { text, error: false, folders: Vec::new() };
                }
            }
            Tool::Tag => {
                if let Some(id) = hovered {
                    let mut p = self.tag_asked(id);
                    p["level"] = json!(key);
                    self.run("tag", p);
                } else if bimcraft_core::rooms::Rooms::new(m)
                    .room_at(m.guid(level), v.mm(at))
                    .is_some_and(|r| m.room_has_tag(r, key, level))
                {
                    self.status = Status { text: t("This room has its tag in this view.").into(), error: false, folders: Vec::new() };
                }
            }
            Tool::MaterialTag => {
                if let Some(id) = hovered {
                    self.place_material_tag(id, key, v.mm(at));
                }
            }
            Tool::Keynote => self.keynote_click(hovered, key, v.mm(at)),
            &Tool::ConnectInto(from) => self.connect_into_click(from, hovered),
            // The selected walls, onto the roof or floor picked; then Modify, the walls still selected.
            Tool::Attach => {
                if let Some(id) = hovered {
                    self.attach_to(id);
                }
            }
            // The selected roof, into the one clicked; one it can't run into says why.
            Tool::JoinRoofs => {
                let there = hovered.or_else(|| m.roof_at(level, v.mm(at)));
                self.join_roof_to(there);
            }
            Tool::Excavate(..) => {
                if let Some(id) = hovered {
                    self.excavate_pick(id);
                }
            }
            // Curb's edges: a curb stood along the edge clicked, or taken off it.
            &Tool::CurbEdges(remove) => self.curb_edge_click(Some(v.mm(at)), 2.0 * f64::from(PICK) / v.scale, remove),
            Tool::Fixture("hanger") => self.hang(hovered, v.mm(at)),
            Tool::Component | Tool::Fixture(_) => {
                if self.adaptive_count().is_some() {
                    self.adaptive_click(m, level, v, at);
                } else if let Some((family, ty)) = self.placing_annotation() {
                    let at = self.snap_point(m, level, v, at, &[], false);
                    if let Some(made) = self.run(
                        "annotation",
                        json!({"family": family, "type": ty, "view": key, "at": point(at), "angle": self.component_angle}),
                    ) {
                        // It is placed: show it selected, as a component placed is, and leave the tool.
                        if let Some(id) = made["id"].as_u64() {
                            self.selection = vec![id];
                        }
                        self.set_tool(Tool::Modify);
                    }
                } else if self.placing_line_based().is_some() && self.detail_start.is_none() {
                    // A line-based detail item's first click is its start; the next, its end, places it.
                    self.detail_start = Some(self.snap_point(m, level, v, at, &[], false));
                } else if let Some((family, ty)) = self.placing_detail_item() {
                    // A detail item, at the model's size in this view (Revit's Detail Component).
                    let from: Vec<P2> = self.detail_start.into_iter().collect();
                    let at = self.snap_point(m, level, v, at, &from, false);
                    let p = match self.detail_start.take() {
                        Some(start) => json!({"family": family, "type": ty, "view": key, "at": point(start), "end": point(at)}),
                        None => json!({"family": family, "type": ty, "view": key, "at": point(at), "angle": self.component_angle}),
                    };
                    if let Some(made) = self.run("detail_component", p) {
                        if let Some(id) = made["id"].as_u64() {
                            self.selection = vec![id];
                        }
                        self.set_tool(Tool::Modify);
                    }
                } else if let Some((family, ty)) = self.placing() {
                    let at = self.snap_point(m, level, v, at, &[], false);
                    let at = self.anchored(m, level, at);
                    let z = m.elevation(level);
                    self.place_component(
                        json!({"family": family, "type": ty, "at": point(at), "level": level, "angle": self.component_angle}),
                        z,
                    );
                }
            }
            &Tool::Stand(category) => {
                let at = self.snap_point(m, level, v, at, &[], false);
                self.place_stand(level, at, category);
            }
            Tool::Column => {
                let at = self.snap_point(m, level, v, at, &[], false);
                let at = self.anchored(m, level, at);
                self.place_column(level, at, 0.0);
            }
            // Its start, where its first run ends, and which way the next turns: done when it climbs all
            // the way.
            Tool::Stair(pts) | Tool::Ramp(pts) => {
                let ramp = matches!(self.tool, Tool::Ramp(_));
                let mut pts = pts.clone();
                let p = self.snap_point(m, level, v, at, &pts, mods.shift);
                if pts.last().is_some_and(|l| l.dist(p) <= TOL) {
                    return;
                }
                // What the stretch to this click is: a flight at the slope said now, or a landing, straight or an arc.
                if ramp {
                    self.ramp_kinds.truncate(pts.len().saturating_sub(1));
                    if !pts.is_empty() {
                        let k = self.slope_unit.read(&self.ramp_slope).unwrap_or(8.33);
                        self.ramp_kinds.push((self.ramp_landing, self.ramp_shape == crate::RampShape::Arc, k));
                    }
                }
                if !ramp {
                    self.stair_kinds.truncate(pts.len().saturating_sub(1));
                    if !pts.is_empty() {
                        let wide = m.units.parse(&self.stair_width);
                        self.stair_kinds.push((self.stair_landing, self.stair_shape == crate::StairShape::Arc, wide));
                    }
                }
                pts.push(p);
                // Drawn by hand, each click is an end of a riser: Enter makes the stair.
                if !ramp && self.stair_shape == crate::StairShape::Risers {
                    self.tool = Tool::Stair(pts);
                    return;
                }
                let next = match (pts.len(), self.flight(m, level, &pts, ramp)) {
                    (1, _) | (_, Ok((_, false))) => pts,
                    (_, Ok((e, true))) => {
                        let mut params = serde_json::to_value(&e).unwrap_or_default();
                        params["railings"] = json!(self.railings);
                        self.run(e.category(), params);
                        if ramp {
                            self.ramp_kinds.clear();
                        }
                        Vec::new()
                    }
                    (_, Err(e)) => {
                        self.status = Status { text: e, error: true, folders: Vec::new() };
                        pts.truncate(1);
                        pts
                    }
                };
                self.tool = if ramp { Tool::Ramp(next) } else { Tool::Stair(next) };
            }
            // A stair or a ramp picked: one down each side; else the path's next point.
            Tool::Railing(path) => match (path.is_empty(), hovered) {
                (true, Some(host)) => {
                    let stair = matches!(self.session.model.elements.get(host), Some(Element::Stair(_)));
                    let middle = self.railing_middle.clone().filter(|_| stair);
                    let p = self.typed("railing", json!({"host": host, "wall_type": self.railing_wall, "middle_type": middle}));
                    self.run("railing", p);
                }
                _ => {
                    let p = self.snap_point(m, level, v, at, path, mods.shift);
                    if let Tool::Railing(path) = &mut self.tool
                        && path.last().is_none_or(|l| l.dist(p) > TOL)
                    {
                        path.push(p);
                    }
                }
            },
            // The footprint's next corner; back on the first, it's done.
            Tool::Mass(path) => {
                let p = self.snap_point(m, level, v, at, path, mods.shift);
                if path.len() >= 3 && path.first().is_some_and(|f| f.dist(p) <= TOL) {
                    self.finish_mass(level);
                } else if let Tool::Mass(path) = &mut self.tool
                    && path.last().is_none_or(|l| l.dist(p) > TOL)
                {
                    path.push(p);
                }
            }
            Tool::DetailLine(path) => {
                let guide: Vec<P2> = match self.shape() {
                    draw::Shape::Line | draw::Shape::Polyline => path.clone(),
                    _ if path.len() >= 2 => Vec::new(),
                    _ => path.last().copied().into_iter().collect(),
                };
                // The guide its preview draws is the line the click goes on, as a wall's does.
                let p = self.snap_point(m, level, v, at, &guide, mods.shift);
                match self.shape() {
                    draw::Shape::Fillet => {
                        let picked = hovered.filter(|id| draw::drafted(m, *id));
                        self.fillet_pick(picked.map(draw::Picked::Element), v.mm(at));
                    }
                    draw::Shape::PickLines => {
                        if let Some(wall) = hovered.filter(|id| self.drawing.area && m.wall(*id).is_some()) {
                            // From a wall, an area line keeps to the wall's side, as Pick Walls' does.
                            self.area_wall_click(wall);
                        } else if let Some(c) = hovered.and_then(|id| self.picked_curve(id, v.mm(at))) {
                            self.make_detail_lines(key, &[c]);
                        }
                    }
                    _ => {
                        // A click places what the preview shows: the reading's numbers lock the point as `Enter` does.
                        let points = self.points().cloned().unwrap_or_default();
                        let p = self.typed_end(&points, p);
                        self.place_detail_line(key, p);
                        if self.drawing.armed {
                            self.clear_typed();
                        }
                    }
                }
            }
            // The Roof tool opens a contour from nothing, as the Floor's does: nothing is made until Finish Edit Mode.
            Tool::Roof => self.begin_contour(crate::contour::ContourTarget::Roof { level }),
            // Its line's start and end, then how far across it's swept; once made, selected.
            Tool::ExtrusionRoof(pts) => {
                let mut pts = pts.clone();
                let p = self.snap_point(m, level, v, at, &pts, mods.shift);
                if pts.last().is_some_and(|l| l.dist(p) <= TOL) {
                    return;
                }
                pts.push(p);
                if pts.len() < 3 {
                    self.tool = Tool::ExtrusionRoof(pts);
                    return;
                }
                match self.extrusion_roof(m, level, &pts) {
                    Ok(r) => {
                        let p = self.typed("roof", json!({"level": r.level, "extrusion": r.extrusion}));
                        if let Some(made) = self.run("roof", p) {
                            self.selection = made["id"].as_u64().into_iter().collect();
                            self.tool = Tool::Modify;
                        }
                    }
                    Err(e) => {
                        self.status = Status { text: e, error: true, folders: Vec::new() };
                        self.tool = Tool::ExtrusionRoof(Vec::new());
                    }
                }
            }
            // On the roof's slope under the cursor, as the Options Bar says.
            Tool::DormerCut => {
                let on = hovered.is_some() || m.roof_at(level, v.mm(at)).is_some();
                self.dormer_cut_click(on);
            }
            Tool::Dormer => {
                match (
                    hovered,
                    m.units.parse(&self.dormer_width),
                    m.units.parse(&self.dormer_height),
                    crate::properties::roof_pitch(&self.roof_slope),
                ) {
                    (None, ..) => {}
                    (Some(host), Some(width), Some(height), Some(slope)) => {
                        let at = point(round(v.mm(at)));
                        let mut p = self.typed("wall", json!({"host": host, "at": at, "width": width, "height": height, "slope": slope}));
                        // The window type picked last, else the smallest: a dormer's front is short.
                        if self.dormer_window {
                            let smallest =
                                m.types.window.iter().min_by(|a, b| (a.1.width * a.1.height).total_cmp(&(b.1.width * b.1.height)));
                            p["window"] = json!(self.types.get("window").cloned().or_else(|| smallest.map(|(n, _)| n.clone())));
                        }
                        self.run("dormer", p);
                    }
                    _ => {
                        let what = [self.dormer_width.as_str(), &self.dormer_height, &self.roof_slope];
                        self.status = Status {
                            text: tf("dormer: the width `{}`, the height `{}` and the slope `{}` must be numbers", &what),
                            error: true,
                            folders: Vec::new(),
                        };
                    }
                }
            }
            // The roof edge picked raises a slope, or none.
            &Tool::RoofEdge { slopes } => {
                if let Some((id, i)) = m.roof_edge(level, v.mm(at), f64::from(PICK) / v.scale) {
                    self.slope_roof_edge(m, id, i, slopes);
                }
            }
            // A ceiling's edge slopes, or its slope is picked.
            &Tool::CeilingSlopes(picked) => self.ceiling_slope_click(picked, v.mm(at), f64::from(PICK) / v.scale),
            // The floor, ceiling and shaft tools open a contour from nothing; nothing is made until Finish Edit Mode.
            Tool::Floor => self.begin_contour(crate::contour::ContourTarget::Floor { level }),
            Tool::Ceiling => self.begin_contour(crate::contour::ContourTarget::Ceiling { level }),
            Tool::Soffit => self.begin_contour(crate::contour::ContourTarget::Soffit { level }),
            Tool::Shaft(_) => self.begin_contour(crate::contour::ContourTarget::Shaft { level }),
            // A custom fill pattern's tile: two opposite corners, the pattern made of the lines picked on the second.
            &Tool::PatternCorner(first) => {
                let p = self.snap_point(m, level, v, at, first.as_slice(), false);
                match first {
                    None => self.tool = Tool::PatternCorner(Some(p)),
                    Some(a) => self.pattern_corners(a, p),
                }
            }
            &Tool::RevisionRegion(first) => {
                let b = self.snap_point(m, level, v, at, first.as_slice(), false);
                match first {
                    None => self.tool = Tool::RevisionRegion(Some(b)),
                    Some(a) if (b.0 - a.0).abs() > 1e-6 && (b.1 - a.1).abs() > 1e-6 => {
                        let z = m.elevation(level);
                        let top = m.level_above(level).map_or(z + 3000.0, |l| m.elevation(l));
                        let region = [[a.0.min(b.0), a.1.min(b.1), z], [a.0.max(b.0), a.1.max(b.1), top]];
                        if let Some(made) = self.run("revision_cloud", json!({"region":region})) {
                            self.tool = Tool::Modify;
                            self.selection = made["id"].as_u64().into_iter().collect();
                        }
                    }
                    Some(_) => {}
                }
            }
            // A scope box: two opposite corners; then it is selected, to put what follows it on it in Properties.
            &Tool::ScopeBox(first) => {
                let p = self.snap_point(m, level, v, at, first.as_slice(), false);
                // Upright on screen: in a turned plan (on a turned box, or to true north) the corners are taken in its turned terms,
                // and the box turned back as far.
                let (sin, cos) = v.angle.to_radians().sin_cos();
                let turn = |q: P2, s: f64| P2(q.0 * cos - q.1 * s, q.0 * s + q.1 * cos);
                let (into, out) = (|q: P2| turn(q, sin), |q: P2| turn(q, -sin));
                match first.map(|a| (a, into(a), into(p))) {
                    None => self.tool = Tool::ScopeBox(Some(p)),
                    Some((_, a, b)) if (a.0 - b.0).abs() > TOL && (a.1 - b.1).abs() > TOL => {
                        let (lo, hi) = (P2(a.0.min(b.0), a.1.min(b.1)), P2(a.0.max(b.0), a.1.max(b.1)));
                        let (mid, half) = (out((lo + hi) * 0.5), (hi - lo) * 0.5);
                        let rotation = if v.angle == 0.0 { 0.0 } else { -v.angle };
                        let params = json!({"min": point(mid - half), "max": point(mid + half), "rotation": rotation});
                        if let Some(made) = self.run("scope_box", params) {
                            self.tool = Tool::Modify;
                            self.selection = made["id"].as_u64().into_iter().collect();
                        }
                    }
                    Some(_) => {}
                }
            }
            // A callout's fragment: two opposite corners, on a plan, a section or an elevation.
            &Tool::DetailView(first) => {
                let p = self.snap_point(m, level, v, at, first.as_slice(), false);
                match first {
                    None => self.tool = Tool::DetailView(Some(p)),
                    Some(a) if a.dist(p) > TOL => {
                        if self.make_callout(key, a, p) {
                            self.tool = Tool::DetailView(None);
                        }
                    }
                    Some(_) => {}
                }
            }
            // The selected floor's slope arrow, from its tail to its head; then Modify, the floor
            // still selected.
            // A soffit's sketch: the arrow goes into the sketch, which Finish sends; Boundary Line again after it.
            &Tool::SlopeArrow(tail) if self.sketching_soffit() => {
                let p = self.snap_point(m, level, v, at, tail.as_slice(), mods.shift);
                match tail {
                    None => self.tool = Tool::SlopeArrow(Some(p)),
                    Some(a) if a.dist(p) > TOL => {
                        if number(&self.floor_slope).is_none_or(|s| !s.is_finite()) {
                            self.status = Status {
                                text: tf("slope arrow: `{}` is not a slope", &[&self.floor_slope]),
                                error: true,
                                folders: Vec::new(),
                            };
                        } else if let Some(sk) = &mut self.sketch {
                            sk.arrow = Some([a, p]);
                            self.status = Status::default();
                            self.tool = Tool::SketchLine(Vec::new());
                        }
                    }
                    Some(_) => {}
                }
            }
            &Tool::SlopeArrow(tail) => {
                let p = self.snap_point(m, level, v, at, tail.as_slice(), mods.shift);
                match (tail, self.selected_floor(), number(&self.floor_slope)) {
                    (None, ..) => self.tool = Tool::SlopeArrow(Some(p)),
                    (Some(a), Some(floor), Some(slope)) if a.dist(p) > TOL => {
                        if self.run("modify", json!({"id": floor, "arrow": [point(a), point(p)], "slope": slope})).is_some() {
                            self.tool = Tool::Modify;
                        }
                    }
                    (Some(_), _, None) => {
                        self.status =
                            Status { text: tf("slope arrow: `{}` is not a slope", &[&self.floor_slope]), error: true, folders: Vec::new() };
                    }
                    _ => {}
                }
            }
            // A point on the selected floor's top: at the Options Bar's elevation, or the top's height there; the tool stays
            // for the next one.
            Tool::AddPoint => {
                let (p, _) = self.shape_landing(m, level, v, at, &[], mods.shift);
                self.shape_add_point(p);
            }
            // Add or Remove Point: a click on a point of the shape takes it off; anywhere else adds one at the Options
            // Bar's elevation, as Add Point does.
            Tool::AddRemovePoint => {
                let q = v.mm(at);
                let reach = 2.0 * f64::from(PICK) / v.scale;
                let hit = self.floor_selected().and_then(|(_, f)| {
                    f.shape.points.iter().map(|x| x.at).filter(|x| x.dist(q) <= reach).min_by(|a, b| a.dist(q).total_cmp(&b.dist(q)))
                });
                if let Some(point) = hit {
                    self.shape_remove_point(point);
                } else {
                    let (p, _) = self.shape_landing(m, level, v, at, &[], mods.shift);
                    self.shape_add_point_here(p);
                }
            }
            // By Points: each click adds a point at plan position and the Options Bar's elevation; a click on an existing
            // point's spot moves its height.
            Tool::ToposolidPoints { .. } => {
                let from: Vec<P2> = match &self.tool {
                    Tool::ToposolidPoints { points, .. } => points.iter().map(|[x, y, _]| P2(*x, *y)).collect(),
                    _ => Vec::new(),
                };
                let p = self.snap_point(m, level, v, at, &from, mods.shift);
                self.toposolid_point_click(level, p);
            }
            // A point of the selected floor's shape or a corner picked, or else an edge (a split line's, the outline's or an
            // opening's): selected, or with Shift or Ctrl added to the selection; the Options Bar's Elevation then reads it.
            Tool::ModifySubElements => {
                let (q, reach) = (v.mm(at), 2.0 * f64::from(PICK) / v.scale);
                self.shape_select(|f| bimcraft_core::view3d::shape_pick_plan(m, f, q, reach), mods.shift || mods.command);
            }
            // A split line across the selected floor's top, from one click to the next; then ready for another.
            &Tool::AddSplitLine(start) => {
                let (p, _) = self.shape_landing(m, level, v, at, start.as_slice(), mods.shift);
                self.shape_split(p);
            }
        }
    }

    /// The roof by extrusion the points clicked make, on the level above: its profile along the line
    /// from the first to the second, rising from it at the Options Bar's slope to a ridge over its
    /// middle (or a shed's, to its end), swept across to the third.
    pub(crate) fn extrusion_roof(&self, m: &Model, level: Id, pts: &[P2]) -> Result<Roof, String> {
        let (Some(&a), Some(&b), Some(&c)) = (pts.first(), pts.get(1), pts.get(2)) else { return Err(t("click its line's end").into()) };
        let slope = crate::properties::roof_pitch(&self.roof_slope)
            .filter(|s| *s > 0.0)
            .ok_or_else(|| tf("roof: `{}` is not a slope", &[&self.roof_slope]))?;
        let (len, tan) = (a.dist(b), slope.to_radians().tan());
        let profile = if self.roof_shed {
            vec![P2(0.0, 0.0), P2(len, len * tan)]
        } else {
            vec![P2(0.0, 0.0), P2(len / 2.0, len / 2.0 * tan), P2(len, 0.0)]
        };
        let across = (c - a).dot((b - a).unit().perp());
        let type_name = self.types.get("roof").cloned().or_else(|| m.default_type("roof").map(String::from)).unwrap_or_default();
        Ok(Roof {
            type_name,
            level: m.level_above(level).unwrap_or(m.guid(level)),
            extrusion: Some(Extrusion { line: [a, b], profile, from: across.min(0.0), to: across.max(0.0) }),
            ..Roof::default()
        })
    }

    /// The stair or the ramp the points clicked make (its start, where its first run ends, and a
    /// point the next run goes toward from the landing), as the Options Bar sets it; and whether it's
    /// done: its first run climbs all the way, or its next one has turned.
    pub(crate) fn flight(&self, m: &Model, level: Id, pts: &[P2], ramp: bool) -> Result<(Element, bool), String> {
        let (start, end) = match pts {
            [a, b, ..] => (*a, *b),
            _ => return Err(t("click where its run ends").into()),
        };
        let (u, run) = ((end - start).unit(), start.dist(end));
        let angle = (u.1.atan2(u.0).to_degrees() * 1e9).round() / 1e9;
        // Ahead of the landing, beside it, or back behind it, to its left or right.
        let turn = pts.get(2).map_or(0.0, |&p| {
            let d = p - end;
            let a = d.dot(u.perp()).atan2(d.dot(u)).to_degrees();
            if a.abs() < 45.0 {
                0.0
            } else if a.abs() < 135.0 {
                90f64.copysign(a)
            } else {
                180f64.copysign(a)
            }
        });
        let _ = (run, turn, |landings: &[Landing]| landings.is_empty());
        if ramp {
            self.ramp_flight(m, level, pts)
        } else {
            let width = m
                .units
                .parse(&self.stair_width)
                .ok_or_else(|| tf("The width \"{}\" isn't a length. Type a number, such as 1200.", &[&self.stair_width]))?;
            // The rules of the type the stair will be of: its own where it has them, else the building code's.
            let kind = self.types.get("stair").cloned().or_else(|| m.default_type("stair").map(String::from)).unwrap_or_default();
            let held = bimcraft_core::codes::limits_of(m, &kind);
            let rules = &held.rules;
            let top = top_params(m, level, self.stair_top, &self.stair_height).map_err(|e| tf("stair: {}", &[&e]))?;
            let (top_level, height) = (top["top_level"].as_u64().map(|t| m.guid(t)), top["height"].as_f64().unwrap_or(DEFAULT_HEIGHT));
            let mut st = Stair {
                type_name: kind.clone(),
                params: Default::default(),
                level: m.guid(level),
                top_level,
                height,
                base_offset: 0.0,
                top_offset: 0.0,
                extend_below: 0.0,
                lock_going: self.stair_lock_going,
                swap_stringers: false,
                unsketched: None,
                start,
                angle,
                width,
                riser: m.units.parse(&self.stair_riser).filter(|r| *r >= 50.0 && *r <= 500.0).unwrap_or(rules.riser),
                tread: m.units.parse(&self.stair_tread).filter(|g| *g >= 50.0 && *g <= 2000.0).unwrap_or(rules.going),
                landings: Vec::new(),
                line: self.stair_line,
                offset: m.units.parse(&self.stair_offset).unwrap_or(0.0),
                spiral: None,
                sketch: Vec::new(),
                path: Vec::new(),
                multistorey: false,
                edges: Vec::new(),
            };
            // Multistorey where it climbs past a level on the way.
            st.multistorey = self.stair_multistorey && m.storeys(&Stair { multistorey: true, ..st.clone() }).len() > 1;
            // Drawn by hand: each two points a riser, its left end and its right, going up.
            if self.stair_shape == crate::StairShape::Risers {
                st.sketch = (pts.as_chunks::<2>().0.iter())
                    .filter(|[a, b]| a.dist(*b) >= 1.0)
                    .map(|[a, b]| bimcraft_core::model::SketchStep { riser: [*a, *b], outline: Vec::new() })
                    .collect();
                let [a, b, ..] = st.sketch.as_slice() else {
                    return Err(t("Click both ends of each riser. A stair needs two risers at least.").into());
                };
                let way = b.mid() - a.mid();
                (st.start, st.angle) = (a.mid(), (way.1.atan2(way.0).to_degrees() * 1e9).round() / 1e9);
                (st.line, st.offset) = (Default::default(), 0.0);
                return Ok((Element::Stair(st), false));
            }
            // A spiral: the first click is its centre, the second the middle of its first riser; it winds counter-clockwise
            // from there, or clockwise as the Options Bar says, with treads of the code's depth on its middle line.
            if self.stair_shape == crate::StairShape::Spiral {
                let (out, radius) = ((end - start).unit(), start.dist(end));
                let way = if self.stair_clockwise { out.perp() * -1.0 } else { out.perp() };
                st.start = end;
                st.angle = (way.1.atan2(way.0).to_degrees() * 1e9).round() / 1e9;
                (st.line, st.offset) = (Default::default(), 0.0);
                if radius < width / 2.0 {
                    return Err(tf("stair: its centre is {} from its middle line at least, half its width", &[&m.with_unit(width / 2.0)]));
                }
                st.spiral = Some(bimcraft_core::model::Spiral { radius: if self.stair_clockwise { -radius } else { radius }, sweep: 0.0 });
                return Ok((Element::Stair(st), true));
            }
            // Along the line clicked: each stretch a flight or a landing, straight or an arc that leaves the one before it
            // smoothly. Winders, where the Options Bar asks, round a corner where a flight meets the flight before it.
            let mut way: Option<P2> = None;
            for (i, ends) in pts.windows(2).enumerate() {
                let &[a, b] = ends else { continue };
                if a.dist(b) < 1.0 {
                    continue;
                }
                let (landing, curved, wide) =
                    self.stair_kinds.get(i).copied().unwrap_or((self.stair_landing, self.stair_shape == crate::StairShape::Arc, None));
                // Each stretch as wide as the Width box said when it was clicked: one wider or narrower than the first
                // has a width of its own.
                let wide = wide.unwrap_or(width);
                if i == 0 {
                    st.width = wide;
                }
                let own = ((wide - st.width).abs() > 1e-6).then_some(wide);
                let chord = (b - a).unit();
                // An arc turns through twice the angle from the way it leaves to its chord.
                let arc = match way {
                    Some(from) if curved => {
                        let turn = 2.0 * (from.0 * chord.1 - from.1 * chord.0).atan2(from.dot(chord)).to_degrees();
                        if (1.0..=340.0).contains(&turn.abs()) { (turn * 1000.0).round() / 1000.0 } else { 0.0 }
                    }
                    _ => 0.0,
                };
                let after_flight = st.path.last().is_some_and(|s| !s.landing);
                let winders = if !landing && after_flight && arc == 0.0 { self.stair_winders.min(30) } else { 0 };
                st.path.push(bimcraft_core::model::PathSeg { to: b, landing, arc, winders, width: own });
                // The way it goes on from there: along the chord, or round the arc.
                let (s, c) = arc.to_radians().sin_cos();
                way = Some(match way {
                    Some(from) if arc != 0.0 => P2(from.0 * c - from.1 * s, from.0 * s + from.1 * c),
                    _ => chord,
                });
            }
            let Some(first) = st.path.first() else { return Err(t("click where its first stretch ends").into()) };
            let along = first.to - st.start;
            st.angle = (along.1.atan2(along.0).to_degrees() * 1e9).round() / 1e9;
            // Done when its flights, as drawn, hold all its risers.
            let done = st.path.last().is_some_and(|s| !s.landing) && bimcraft_core::stairs::path_full(m, &st);
            // Short of that, it is what is drawn and no more: each flight the risers its length holds, the stair's top
            // under its top level by the risers not drawn. What was clicked stays put whatever is drawn next, and a
            // double click finishes it there.
            if !done && !st.multistorey {
                let (n, each, _) = m.flight(&st);
                let k = bimcraft_core::stairs::drawn_risers(m, &st);
                if (2..n).contains(&k) {
                    let short = f64::from(n - k) * each;
                    if st.top_level.is_some() {
                        st.top_offset = short;
                    } else {
                        st.height -= short;
                    }
                    // Its risers as high as they were: the count it climbs in is the count drawn.
                    if m.flight(&st).0 != k {
                        st.riser = each;
                    }
                    // Drawn from the top, what is drawn hangs from the top level: its foot raised, not its top lowered.
                    if self.stair_from_top {
                        st.top_offset = 0.0;
                        st.base_offset = -short;
                    }
                }
            }
            // Drawn from the top, it climbs the other way along what was drawn.
            if self.stair_from_top
                && let Some(up) = bimcraft_core::stairs::flipped(m, &st)
            {
                st = up;
            }
            Ok((Element::Stair(st), done))
        }
    }

    /// The ramp the Ramp tool's clicks `pts` make: along the line clicked, each stretch a flight at the slope the Options
    /// Bar said when it was clicked (the last one's, as it says now) or a landing, straight or an arc leaving the one before
    /// smoothly; a flight that would climb past the top cut short there, which finishes it. Circular: about the first click,
    /// from the second, round until it reaches its top.
    pub(crate) fn ramp_flight(&self, m: &Model, level: Id, pts: &[P2]) -> Result<(Element, bool), String> {
        use bimcraft_core::model::RampSeg;
        use bimcraft_core::ramps;
        let slope = self
            .slope_unit
            .read(&self.ramp_slope)
            .filter(|k| (1.0..=50.0).contains(k))
            .ok_or_else(|| tf("ramp: `{}` is not a slope from 1 to 50%", &[&self.ramp_slope]))?;
        let width = m.units.parse(&self.ramp_width).ok_or_else(|| tf("ramp: `{}` is not a width", &[&self.ramp_width]))?;
        let top = top_params(m, level, self.ramp_top, &self.ramp_height).map_err(|e| tf("ramp: {}", &[&e]))?;
        let (top_level, height) = (top["top_level"].as_u64().map(|t| m.guid(t)), top["height"].as_f64().unwrap_or(0.0));
        let (bottom, top) = m.span(level, 0.0, top_level, height);
        let rise = top - bottom;
        let Some(&start) = pts.first() else { return Err(t("click where the ramp starts").into()) };
        let mut r = Ramp {
            params: Default::default(),
            level: m.guid(level),
            top_level,
            height,
            start,
            angle: 0.0,
            width,
            slope,
            landings: Vec::new(),
            path: Vec::new(),
            sketch: Vec::new(),
            flipped: false,
            type_name: self.types.get("ramp").cloned().or_else(|| m.default_type("ramp").map(String::from)).unwrap_or_default(),
            line: self.ramp_line,
        };
        if self.ramp_shape == crate::RampShape::Circular {
            // The first click its centre, the second the middle of its foot: round as far as its rise takes it.
            let [centre, foot, ..] = *pts else { return Err(t("click the middle of its foot").into()) };
            let radius = centre.dist(foot);
            if radius < width / 2.0 + 1.0 {
                return Err(tf("ramp: its centre is {} from its middle line at least, half its width", &[&m.with_unit(width / 2.0)]));
            }
            let sweep = (rise / (slope / 100.0) / radius).to_degrees();
            let n = (sweep / 170.0).ceil().max(1.0);
            let each = if self.ramp_clockwise { -sweep / n } else { sweep / n };
            let v = foot - centre;
            r.start = foot;
            r.line = Default::default();
            for k in 1..=(n as u32) {
                let (s, c) = (each * f64::from(k)).to_radians().sin_cos();
                r.path.push(RampSeg { to: centre + P2(v.0 * c - v.1 * s, v.0 * s + v.1 * c), landing: false, arc: each, slope: None });
            }
            let way = if self.ramp_clockwise { v.perp() * -1.0 } else { v.perp() };
            r.angle = (way.1.atan2(way.0).to_degrees() * 1e9).round() / 1e9;
            return Ok((Element::Ramp(r), true));
        }
        if pts.len() < 2 {
            return Err(t("click where its first stretch ends").into());
        }
        // Each stretch as the ribbon and the Options Bar said when it was clicked; the one to the cursor as they say now.
        let mut way: Option<P2> = None;
        let mut climbed = 0.0;
        let mut done = false;
        for (i, ends) in pts.windows(2).enumerate() {
            let &[a, b] = ends else { continue };
            if a.dist(b) < 1.0 {
                continue;
            }
            let (landing, curved, k) =
                self.ramp_kinds.get(i).copied().unwrap_or((self.ramp_landing, self.ramp_shape == crate::RampShape::Arc, slope));
            let chord = (b - a).unit();
            let arc = match way {
                Some(from) if curved => {
                    let turn = 2.0 * (from.0 * chord.1 - from.1 * chord.0).atan2(from.dot(chord)).to_degrees();
                    if (1.0..=340.0).contains(&turn.abs()) { (turn * 1000.0).round() / 1000.0 } else { 0.0 }
                }
                _ => 0.0,
            };
            let mut seg = RampSeg { to: b, landing, arc, slope: ((k - slope).abs() > 1e-9).then_some(k) };
            if !landing {
                let length = ramps::seg_length(a, &seg);
                let up = length * k / 100.0;
                // Past the top: cut short where it gets there.
                if climbed + up >= rise - 1.0 {
                    seg = ramps::cut_short(a, &seg, (rise - climbed) / (k / 100.0));
                    done = true;
                }
                climbed += ramps::seg_length(a, &seg) * k / 100.0;
            }
            r.path.push(seg);
            let (s, c) = arc.to_radians().sin_cos();
            way = Some(match way {
                Some(from) if arc != 0.0 => P2(from.0 * c - from.1 * s, from.0 * s + from.1 * c),
                _ => chord,
            });
            if done {
                break;
            }
        }
        // Its last flight to the top exactly: corners a landing takes make a flight a little shorter than its stretch.
        if done
            && let Some(last) = r.path.len().checked_sub(1)
            && let Some(seg) = r.path.get(last).copied()
        {
            let from = if last == 0 { start } else { r.path.get(last - 1).map_or(start, |s| s.to) };
            let k = seg.slope.unwrap_or(slope) / 100.0;
            let short = rise - ramps::path_rise(&r);
            let length = ramps::seg_length(from, &seg) + short / k;
            if let Some(s) = r.path.get_mut(last) {
                *s = ramps::cut_short(from, &seg, length);
            }
        }
        // The way it climbs from its foot: along its first stretch.
        if let Some(first) = r.path.first() {
            let along = first.to - start;
            r.angle = (along.1.atan2(along.0).to_degrees() * 1e9).round() / 1e9;
        }
        // Short of its top, it is what is drawn: as high as its flights climb.
        if !done {
            r.top_level = None;
            r.height = (climbed * 1000.0).round() / 1000.0;
        }
        Ok((Element::Ramp(r), done))
    }

    /// A double click or Enter while the Ramp tool draws along a line: the ramp of what is drawn, as high as it climbs.
    pub(crate) fn finish_ramp_path(&mut self, level: Id) {
        let Tool::Ramp(pts) = &mut self.tool else { return };
        if pts.len() < 2 {
            return;
        }
        let pts = std::mem::take(pts);
        let m = std::sync::Arc::clone(&self.session.model);
        match self.ramp_flight(&m, level, &pts) {
            Ok((e, _)) => {
                let mut params = serde_json::to_value(&e).unwrap_or_default();
                params["railings"] = json!(self.railings);
                self.run("ramp", params);
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
        self.ramp_kinds.clear();
    }

    /// A double click or Enter while the Stair tool draws along a line: the stair of what is drawn, its last flight taking
    /// the risers left.
    pub(crate) fn finish_stair_path(&mut self, level: Id) {
        let Tool::Stair(pts) = &mut self.tool else { return };
        if pts.len() < 2 {
            return;
        }
        let pts = std::mem::take(pts);
        let m = std::sync::Arc::clone(&self.session.model);
        match self.flight(&m, level, &pts, false) {
            Ok((e, _)) => {
                let mut params = serde_json::to_value(&e).unwrap_or_default();
                params["railings"] = json!(self.railings);
                self.run("stair", params);
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
        self.stair_kinds.clear();
    }

    /// The Stair tool's Enter while it draws by hand: the stair of the risers clicked.
    pub(crate) fn finish_stair_sketch(&mut self, level: Id) {
        let Tool::Stair(pts) = &mut self.tool else { return };
        let pts = std::mem::take(pts);
        let m = std::sync::Arc::clone(&self.session.model);
        match self.flight(&m, level, &pts, false) {
            Ok((e, _)) => {
                let mut params = serde_json::to_value(&e).unwrap_or_default();
                params["railings"] = json!(false);
                self.run("stair", params);
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// The Railing tool's Enter: a railing along the path clicked, on the plan's level.
    pub(crate) fn finish_railing(&mut self, level: Id) {
        let Tool::Railing(path) = &mut self.tool else { return };
        let path = std::mem::take(path);
        if path.len() >= 2 {
            let mut p = json!({"path": path.iter().map(|q| point(*q)).collect::<Vec<_>>(), "level": level});
            if let Some(t) = self.types.get("railing") {
                p["type"] = json!(t);
            }
            self.run("railing", p);
        }
        self.canvas.guides_reset();
    }

    /// The Detail Line tool's next point. A line a click, as walls are: each click after the first makes a line from the
    /// one before, and with Chain goes on from there until back on the first point. With Polyline, the points gather into
    /// one line, closed when back on the first, else finished with Enter.
    pub(crate) fn place_detail_line(&mut self, view: Id, p: P2) {
        if !matches!(self.shape(), draw::Shape::Line | draw::Shape::Polyline) {
            if let Some(made) = self.shape_click(p) {
                self.make_detail_lines(view, &made);
            }
            return;
        }
        let polyline = self.one_line();
        let Tool::DetailLine(path) = &mut self.tool else { return };
        let (Some(first), Some(last)) = (path.first().copied(), path.last().copied()) else {
            path.push(p);
            return;
        };
        // The last point clicked again ends the chain, or makes the polyline, as Enter does.
        if last.dist(p) <= TOL {
            if path.len() >= 2 {
                self.finish_detail_line(view);
            } else {
                path.clear();
                self.canvas.guides_reset();
            }
            return;
        }
        if polyline {
            if path.len() >= 2 && first.dist(p) <= TOL {
                self.finish_detail_line_closed(view, true);
            } else {
                path.push(p);
            }
            return;
        }
        if self.options_refused() {
            return;
        }
        // Beside the points clicked, by the Options Bar's Offset.
        let line = draw::offset_line(last, p, self.draw_options().offset);
        let mut params = json!({"start": point(line[0]), "end": point(line[1])});
        let command = self.line_in(view, &mut params);
        if self.run(command, params).is_some() {
            let Tool::DetailLine(path) = &mut self.tool else { return };
            if !self.line_chain || first.dist(p) <= TOL {
                path.clear();
            } else {
                path.push(p);
            }
        }
    }

    /// Backspace in a wall or detail line chain: take the last point back, and the segment built to it, so the chain goes
    /// on from the point before. A detail line made only when its chain ends has no segment to undo.
    pub(crate) fn undo_chain_point(&mut self) -> bool {
        if !self.typed_length.is_empty() || !self.drawing.other.is_empty() {
            return false;
        }
        // Only a Line builds a segment a click: an arc, a spline or a polyline keeps its points until the shape is made.
        let (points, built) = match &self.tool {
            Tool::Wall(chain) => (chain.len(), self.shape() == draw::Shape::Line && chain.len() >= 2),
            Tool::DetailLine(path) => (path.len(), self.shape() == draw::Shape::Line && !self.one_line() && path.len() >= 2),
            _ => return false,
        };
        if points == 0 {
            return false;
        }
        // A chain is normally the last thing that changed the model: a click that built no segment pushes no point. Undo
        // first, so a failed undo leaves the chain as it was.
        if built {
            let start_edge = self.canvas.start_edge;
            if self.run("undo", json!({})).is_none() {
                return true;
            }
            // The undo clears the drawing's marks, as they may name what it took away; the wall the chain started on is not
            // one of them, so its line stays the chain's guide.
            self.canvas.start_edge = start_edge;
        }
        let left = match &mut self.tool {
            Tool::Wall(chain) => {
                chain.pop();
                chain.len()
            }
            Tool::DetailLine(path) => {
                path.pop();
                path.len()
            }
            _ => return false,
        };
        if left == 0 {
            self.canvas.start_edge = None;
            self.canvas.wall_face = None;
        }
        true
    }

    /// The Detail Line tool's Enter: with Polyline, a detail line through the points clicked, in the plan of `view`;
    /// else the chain ends, its lines made as it went.
    pub(crate) fn finish_detail_line(&mut self, view: Id) {
        if self.one_line() {
            self.finish_detail_line_closed(view, false);
        } else if self.shape().open_ended() {
            if let Some(made) = self.finish_shape() {
                self.make_detail_lines(view, &made);
            }
        } else if let Tool::DetailLine(path) = &mut self.tool {
            path.clear();
        }
        self.canvas.guides_reset();
    }

    /// A detail line through the points clicked, round to the first again where `closed`, in the Options Bar's line
    /// style; fewer than two points make none.
    fn finish_detail_line_closed(&mut self, view: Id, closed: bool) {
        let Tool::DetailLine(path) = &mut self.tool else { return };
        let path = std::mem::take(path);
        if path.len() < 2 {
            return;
        }
        let mut p = json!({"points": path.iter().map(|q| point(*q)).collect::<Vec<_>>(), "closed": closed});
        let command = self.line_in(view, &mut p);
        self.run(command, p);
    }

    /// The Mass tool's Enter, or its first corner clicked again: a mass over the footprint clicked, on the plan's level,
    /// up to the Options Bar's top. Fewer than three corners make none.
    pub(crate) fn finish_mass(&mut self, level: Id) {
        let Tool::Mass(path) = &mut self.tool else { return };
        let path = std::mem::take(path);
        if path.len() < 3 {
            return;
        }
        match top_params(&self.session.model, level, self.mass_top, &self.mass_height) {
            Ok(mut q) => {
                q["boundary"] = json!(path.iter().map(|p| point(*p)).collect::<Vec<_>>());
                q["level"] = json!(level);
                self.run("mass", q);
            }
            Err(e) => self.status = Status { text: tf("mass: {}", &[&e]), error: true, folders: Vec::new() },
        }
        self.canvas.guides_reset();
    }

    /// The Text tool's click: a note saying what the Options Bar says, its top left at `at` in
    /// view `view` (a plan's level, a section, an elevation or a sheet).
    pub(crate) fn write_note(&mut self, view: Id, at: P2) {
        if let Some(action) = self.note_action {
            self.place_note_action(action, view, at);
            return;
        }
        // With Leader, the first click is the point the leader reaches, the next where the note goes.
        let leader = match self.note_arrow.take() {
            Some((v, arrow)) if self.note_leader && v == view => Some(arrow),
            _ if self.note_leader => {
                self.note_arrow = Some((view, at));
                self.status =
                    Status { text: t("Click where the note goes: its top left corner.").into(), error: false, folders: Vec::new() };
                return;
            }
            _ => None,
        };
        // Typed in the Options Bar, it goes straight there; else it is written on the canvas.
        if self.note_text.trim().is_empty() {
            self.start_note(view, at);
            if let Some(e) = &mut self.note_edit {
                e.note.leader = leader;
            }
            return;
        }
        // `\n` typed in the bar breaks the line.
        let text = self.note_text.replace("\\n", "\n");
        let mut p = json!({"text": text, "at": point(at), "view": view});
        if let Some(arrow) = leader {
            p["leader"] = point(arrow);
            p["leader_kind"] = json!(self.note_leader_kind.name());
        }
        self.run("text", p);
    }

    /// Rotate the selection about `centre` by `angle` degrees, counter-clockwise; with Copy, a
    /// turned copy.
    pub(crate) fn turn(&mut self, centre: P2, angle: f64) {
        if self.sketch.is_some() {
            return self.sketch_turn(centre, angle);
        }
        if self.turn_pattern(centre, angle) {
            return;
        }
        let p = json!({"ids": self.selection, "about": point(centre), "angle": angle, "copy": self.rotate_copy});
        let made = self.run("rotate", p);
        self.edited(made, self.rotate_copy);
    }

    /// Turn the selection about `centre` and stay in Rotate, as Space stepping a viewport on its sheet does.
    pub(crate) fn turn_keep(&mut self, centre: P2, angle: f64) {
        let p = json!({"ids": self.selection, "about": point(centre), "angle": angle});
        let _ = self.run("rotate", p);
    }

    /// Mirror the selection across the line through `a` and `b`; with Copy (Revit's default), a
    /// mirrored copy.
    pub(crate) fn reflect(&mut self, (a, b): (P2, P2)) {
        if self.sketch.is_some() {
            return self.sketch_reflect((a, b));
        }
        if a.dist(b) > TOL {
            let made = self.run("mirror", json!({"ids": self.selection, "axis": [point(a), point(b)], "copy": self.mirror_copy}));
            self.edited(made, self.mirror_copy);
        }
    }

    /// After Rotate or Mirror: back to Modify, with the copies selected when there are copies.
    fn edited(&mut self, made: Option<Value>, copied: bool) {
        let Some(made) = made else { return };
        if copied {
            self.selection = made["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        }
        self.tool = Tool::Modify;
    }

    /// Align's second pick: turn and move the element so its picked line lies on the reference.
    /// Its padlock is offered then, on the line where it went.
    fn align(&mut self, reference: (P2, P2), id: Id, line: (P2, P2)) {
        let to = match self.drawing.align_reference {
            Some(draw::Picked::Element(r)) => Some(r),
            _ => None,
        };
        let plain = json!({"id": id, "reference": [point(reference.0), point(reference.1)], "line": [point(line.0), point(line.1)]});
        // With the Options Bar's Lock ticked, locked as it is aligned, where both have a line to lock.
        let locking = to.filter(|_| self.align_locks).map(|to| {
            let mut p = plain.clone();
            (p["lock"], p["to"]) = (json!(true), json!(to));
            p
        });
        let locked = locking.and_then(|p| self.run("align", p));
        let offered = locked.is_none();
        if let Some(made) = locked.or_else(|| self.run("align", plain)) {
            if offered {
                self.say_unlockable();
            }
            self.tool = Tool::Align(None);
            self.drawing.align_reference = None;
            let at = |k: usize| made["line"][k].as_array().and_then(|q| Some(P2(q.first()?.as_f64()?, q.get(1)?.as_f64()?)));
            self.drawing.align_lock = at(0).zip(at(1)).filter(|_| offered).map(|line| draw::AlignLock { id, to, reference, line });
        }
    }

    /// Where Offset takes wall `id` for the cursor at `p`: across it, toward `p`, by the Options
    /// Bar's distance.
    fn offset_by(&mut self, m: &Model, id: Id, p: P2) -> Option<P2> {
        let w = m.wall(id)?;
        if w.arc != 0.0 {
            self.status = Status { text: t("offset: it offsets straight walls").into(), error: true, folders: Vec::new() };
            return None;
        }
        let Some(d) = m.units.parse(&self.offset).filter(|d| *d > 0.0) else {
            self.status = Status { text: tf("offset: `{}` is not a distance", &[&self.offset]), error: true, folders: Vec::new() };
            return None;
        };
        let n = (w.end - w.start).unit().perp();
        Some(micron(n * if (p - w.start).dot(n) >= 0.0 { d } else { -d }))
    }

    /// The tool's next point: of a wall chain, a grid's ends, a move's or a copy's base point and
    /// destination.
    pub(crate) fn place(&mut self, level: Id, p: P2) {
        // A shape other than a line: its points, then the walls along what they make.
        if matches!(self.tool, Tool::Wall(_)) && self.shape() != draw::Shape::Line {
            if matches!(self.shape(), draw::Shape::PickLines | draw::Shape::PickFaces) {
                return;
            }
            if let Some(made) = self.shape_click(p) {
                self.make_walls(level, &made);
            }
            return;
        }
        if crate::route_draw::routes(&self.tool) {
            return self.place_routed(level, p);
        }
        if matches!(self.tool, Tool::Run(..)) {
            return self.place_run(level, p);
        }
        if matches!(self.tool, Tool::Member(_)) {
            return self.place_member(p);
        }
        if matches!(self.tool, Tool::Truss(_) | Tool::TrussRun(_)) {
            return self.place_truss(level, p);
        }
        // In the plan on screen, a plan view's own rather than its level's.
        if matches!(self.tool, Tool::DetailLine(_)) {
            return self.place_detail_line(self.plan_key().unwrap_or(level), p);
        }
        match &mut self.tool {
            // A line: each click after the first builds the wall from the one before it.
            Tool::Wall(chain) => match (chain.first().copied(), chain.last().copied()) {
                (Some(first), Some(last)) if last.dist(p) > TOL => {
                    if self.options_refused() {
                        return;
                    }
                    // A Fixed Grid ends the wall at its pattern's nearest length, and the chain goes on from there.
                    let fixed = self.drawing_fixed_curtain().cloned();
                    let p = self.fixed_end(fixed.as_ref(), last, p);
                    if self.build_walls(level, &draw::offset_line(last, p, self.draw_options().offset), false, 0.0) {
                        let Tool::Wall(chain) = &mut self.tool else { return };
                        // Back on its start, the chain closes; without Chain, every wall stands alone.
                        if !self.chain || first.dist(p) <= TOL {
                            chain.clear();
                            self.canvas.guides_reset();
                        } else {
                            chain.push(p);
                        }
                    }
                }
                // The last point clicked again ends the chain, as Escape does: what was built stays.
                (Some(_), _) => self.finish_wall(),
                (None, _) => {
                    chain.push(p);
                    // A chain whose first point the snap put on a wall — one of its faces or its centre line — draws with
                    // that line's direction and extension for as long as it runs.
                    if self.canvas.start_edge.is_none() {
                        self.canvas.start_edge = crate::guide_refs::wall_edge_at(&self.session.model, level, p, TOL);
                    }
                }
            },
            // Each click past the first a line from the one before, the chain going on from there.
            Tool::RoomSeparator(start) => match start.take() {
                // The last point clicked again ends the chain: the next click is a new line's start.
                Some(a) if a.dist(p) <= TOL => {}
                Some(a) => {
                    self.run("room_separator", json!({"points": [point(a), point(p)], "level": level}));
                    if let Tool::RoomSeparator(start) = &mut self.tool {
                        *start = Some(p);
                    }
                }
                None => *start = Some(p),
            },
            Tool::Grid(start) => match start.take() {
                None => *start = Some(p),
                Some(a) if a.dist(p) > TOL => {
                    let mut params = json!({"start": point(a), "end": point(p)});
                    if let Some(type_name) = self.grid_type_for() {
                        params["type"] = json!(type_name);
                    }
                    self.run("grid", params);
                }
                Some(a) => *start = Some(a),
            },
            // An upright plane through the two points, on the plan's level.
            Tool::ReferencePlane(start) => match start.take() {
                None => *start = Some(p),
                Some(a) if a.dist(p) > TOL => {
                    self.run("reference_plane", json!({"start": point(a), "end": point(p), "level": level}));
                }
                Some(a) => *start = Some(a),
            },
            Tool::Section(start) => match start.take() {
                None => *start = Some(p),
                Some(a) if a.dist(p) > TOL => self.make_section(a, p),
                Some(a) => *start = Some(a),
            },
            Tool::Camera(start) => match start.take() {
                None => *start = Some(p),
                Some(a) if a.dist(p) > TOL => {
                    // The eye stands at the first point, the camera looks at the second: the Options Bar's heights over the
                    // plan's level, and its lens.
                    let z0 = self.session.model.elevation(level);
                    let eye = z0 + self.units.parse(&self.camera_eye_height).unwrap_or(1600.0);
                    let target = z0 + self.units.parse(&self.camera_target_height).unwrap_or(1200.0);
                    let lens = self.camera_lens.trim().parse::<f64>().unwrap_or(35.0);
                    let params = json!({"eye": [a.0, a.1, eye], "target": [p.0, p.1, target], "lens": lens});
                    if let Some(made) = self.run("camera", params) {
                        self.open_3d(made["id"].as_u64());
                    }
                }
                Some(a) => *start = Some(a),
            },
            Tool::Move(base) | Tool::Copy(base) => match base.take() {
                None => *base = Some(p),
                Some(from) => self.shift_selection(from, p),
            },
            _ => {}
        }
    }

    /// The Move and Copy tools' second point: the selection moved or copied by `to - from`. A copy
    /// is selected afterwards; with Multiple, the tool goes on copying from the same base point.
    pub(crate) fn shift_selection(&mut self, from: P2, to: P2) {
        if self.sketch.is_some() {
            return self.sketch_shift(from, to);
        }
        if self.curtain_grid_moving().is_some() {
            self.move_grid_on_plan(from, to);
            return;
        }
        let copy = matches!(self.tool, Tool::Copy(_));
        let again = if copy { Tool::Copy(Some(from)) } else { Tool::Move(Some(from)) };
        if from.dist(to) <= TOL {
            self.tool = again;
            return;
        }
        if !copy && self.picked_pattern().is_some() {
            self.tool = again;
            self.shift_pattern(to - from);
            return;
        }
        if !copy && (self.move_point(to - from) || self.move_area_label(to - from)) {
            self.tool = Tool::Modify;
            return;
        }
        let params = json!({"ids": self.selection, "by": point(to - from)});
        match self.run(if copy { "copy" } else { "move" }, params) {
            None => self.tool = again,
            Some(_) if copy && self.multiple => self.tool = again,
            Some(made) => {
                if copy {
                    self.selection = made["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
                }
                self.tool = Tool::Modify;
            }
        }
    }

    /// The typed length, from the tool's base point toward the cursor: along the guide the cursor
    /// snapped to, else onto the nearest snap angle when close. Enter while a length is typed.
    pub(crate) fn place_typed(&mut self, level: Id) {
        if self.filleting() {
            self.fillet_typed();
            return;
        }
        let Some(cursor) = self.canvas.cursor else { return };
        let at = self.canvas.found.get().map_or(cursor, |f| f.at);
        if self.place_numbers(level, at) {
            return;
        }
        let Some(_) = self.base() else { return };
        // What is typed must read as a length and an angle before it places; the preview shows what it can. Either way the
        // numbers were for this point, so Enter takes them.
        let (len, ang) = (self.typed_texts().0.to_string(), self.typed_texts().1.to_string());
        let points = self.points().cloned().unwrap_or_default();
        let end = self.typed_end(&points, at);
        self.clear_typed();
        if !len.is_empty() && self.session.model.units.parse(&len).is_none_or(|l| !(l.is_finite() && l > 0.0 && l <= MAX_COORD)) {
            self.status = Status { text: tf("`{}` is not a length", &[&len]), error: true, folders: Vec::new() };
            return;
        }
        if !ang.is_empty() && parse_angle(&ang).is_none() {
            self.status = Status { text: tf("`{}` is not an angle", &[&ang]), error: true, folders: Vec::new() };
            return;
        }
        self.put(level, micron(end));
    }

    /// What is typed for the length and for the angle, whichever field `Tab` is on.
    pub(crate) fn typed_texts(&self) -> (&str, &str) {
        if self.drawing.field == 1 {
            (self.drawing.other.trim(), self.typed_length.trim())
        } else {
            (self.typed_length.trim(), self.drawing.other.trim())
        }
    }

    /// The next point the reading's numbers put it at: a shape's own numbers through `draw::typed`, a line's or a wall's
    /// through the typed length along the typed angle (else the pointer's). `cursor` is the pointer's snapped point, so
    /// the direction is the snap's and the numbers only ever narrow it. What the preview draws, what `Enter` places and
    /// what a click places is this one answer. A typed angle not seen before is recorded here with the pointer it was typed
    /// at, for [`BimApp::angle_swept`].
    pub(crate) fn typed_end(&self, points: &[P2], cursor: P2) -> P2 {
        let (len, ang) = self.typed_texts();
        // Nothing typed is the pointer's own point, exactly: the lock changes nothing until a number is in hand.
        if len.is_empty() && ang.is_empty() {
            return cursor;
        }
        let shape = self.shape();
        let names = bimcraft_core::draw::numbers(shape, points.len());
        if !names.is_empty() {
            let values: Vec<Option<f64>> = names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let text = if i == self.drawing.field.min(1) { &self.typed_length } else { &self.drawing.other };
                    self.number_value(name, text)
                })
                .collect();
            return bimcraft_core::draw::typed(shape, points, cursor, &values).unwrap_or(cursor);
        }
        let Some(base) = self.base() else { return cursor };
        let toward = match parse_angle(ang) {
            // The four directions the number names are offered, mirrored across the axes (60 is also -60, 120 and -120),
            // and the pointer's nearest wins — but only once the pointer has left the spot the number was typed at, so
            // `120` Enter is 120 and not the mirror nearest where the mouse happened to stop.
            Some(a) if self.angle_swept(ang, base) => mirrored_angle(a, cursor - base),
            Some(a) => bearing(a),
            None if ang.is_empty() => {
                let d = cursor - base;
                if d.length() <= TOL {
                    return cursor;
                }
                d.unit()
            }
            None => return cursor,
        };
        let len = match (len.is_empty(), self.session.model.units.parse(len)) {
            // The pointer's reach along the ray. Before it is swept the pointer may be behind the typed ray, and the reach
            // is still a length along it; after, the mirror is the ray nearest the pointer, so the reach is positive.
            (true, _) => (cursor - base).dot(toward).abs(),
            (false, Some(l)) => l,
            (false, None) => return cursor,
        };
        if len.is_finite() && (0.0..=MAX_COORD).contains(&len) { base + toward * len } else { cursor }
    }

    /// Whether the pointer has moved off the spot a typed angle was typed at: until it has, the number is the direction;
    /// after, the angle mirrors into the quadrant the pointer is in. A number, or a chain, seen for the first time is
    /// recorded here, so the same angle typed again later starts as typed too.
    fn angle_swept(&self, ang: &str, base: P2) -> bool {
        let now = self.canvas.pointer.get();
        let mut seen = self.canvas.typed_angle.borrow_mut();
        match seen.as_ref() {
            Some((text, at, pointer)) if text == ang && *at == base => now.is_some_and(|p| p.distance(*pointer) > 4.0),
            _ => {
                if let Some(p) = now {
                    *seen = Some((ang.to_string(), base, p));
                }
                false
            }
        }
    }

    /// A shape's number as typed: an angle in degrees, else a length in the project's units.
    fn number_value(&self, name: &str, text: &str) -> Option<f64> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let value = if name == "Angle" { parse_angle(text) } else { self.session.model.units.parse(text) };
        value.filter(|v| v.is_finite() && *v > 0.0 && *v <= MAX_COORD)
    }

    /// End the wall chain, its walls built as it went: the tool's Enter. An arc not finished yet
    /// is dropped.
    pub(crate) fn finish_wall(&mut self) {
        if let Tool::Wall(chain) = &mut self.tool {
            chain.clear();
        }
        self.canvas.guides_reset();
    }

    /// Walls along `points`, each turning `arc` degrees, as the Options Bar says: their type,
    /// their top, the line they stand on. Whether they were made.
    fn build_walls(&mut self, level: Id, points: &[P2], closed: bool, arc: f64) -> bool {
        match self.wall_params(level, points, closed, arc) {
            Some(p) => self.run("wall", p).is_some(),
            None => false,
        }
    }

    /// The Wall tool's params for walls through `points`: the type and the Options Bar's location line and height.
    pub(crate) fn wall_params(&mut self, level: Id, points: &[P2], closed: bool, arc: f64) -> Option<Value> {
        let mut p = json!({
            "points": points.iter().map(|q| point(*q)).collect::<Vec<_>>(), "level": level, "closed": closed,
            "arc": arc, "location": self.wall_location.name(),
        });
        if let Some(t) = self.types.get("wall") {
            p["type"] = json!(t);
            // A curtain wall stands on its exterior or interior face: the command puts it on one unless one is asked for.
            let curtain = self.session.model.types.wall.get(t).is_some_and(|w| w.curtain.is_some());
            if curtain
                && !matches!(
                    self.wall_location,
                    bimcraft_core::model::Location::ExteriorFinish | bimcraft_core::model::Location::InteriorFinish
                )
            {
                p.as_object_mut().map(|o| o.remove("location"));
            }
        }
        // Drawn in the 3D view, on the face their base stands on.
        if let Some(offset) = self.orbit.wall_base {
            p["base_offset"] = json!(offset);
        }
        // The Options Bar's Height: up to a level, or unconnected at a height.
        match top_params(&self.session.model, level, self.wall_top, &self.wall_height) {
            Ok(Value::Object(top)) => p.as_object_mut().into_iter().for_each(|p| p.extend(top.clone())),
            Ok(_) => {}
            Err(e) => {
                self.status = Status { text: tf("wall: {}", &[&e]), error: true, folders: Vec::new() };
                return None;
            }
        }
        Some(p)
    }

    /// The camera view selected alone, with Modify, standing visibly on the plan of `key`: its id and camera.
    fn camera_gripped(&self, key: Id) -> Option<(Id, ViewCamera)> {
        camera_gripped_view(
            &self.session.model,
            &self.selection,
            &self.tool,
            self.outline_pending,
            self.sketch.is_some(),
            matches!(self.sheet, Sheet::Ceiling(_)),
            key,
        )
    }

    /// The snapped candidate of camera drag `drag` at canvas pixel `q`, with its snap and alignment guides; none when
    /// the candidate would fail the model's camera check.
    fn camera_drag_at(
        &self,
        m: &Model,
        level: Id,
        v: &View,
        drag: &CameraDrag,
        q: (f32, f32),
        shift: bool,
    ) -> (Found, Vec<AlignmentResult>, Option<ViewCamera>) {
        let fixed = match drag.part {
            render::CameraPart::Eye => P2(drag.from.target[0], drag.from.target[1]),
            render::CameraPart::Target => P2(drag.from.eye[0], drag.from.eye[1]),
            render::CameraPart::Line => drag.base,
        };
        let (mut found, alignments, pinned) = match drag.part {
            render::CameraPart::Eye | render::CameraPart::Target => {
                if shift {
                    // Shift squares off the other point; it must not be a snap target itself (the camera avoids itself).
                    let (p, along_x) = bimcraft_core::snap::orthogonal_step(fixed, v.mm(q));
                    (self.snap_without(m, level, v, v.px(p), &[], false, &[drag.id]), Vec::new(), Some(along_x))
                } else {
                    let found = self.snap_without(m, level, v, q, &[], false, &[drag.id]);
                    let alignments = self.alignments_for(m, level, v, &found, &[fixed], GuideAt { at: v.mm(q), square: false });
                    (found, alignments, None)
                }
            }
            render::CameraPart::Line => {
                let from = [drag.base];
                let found = self.snap_without(m, level, v, q, &from, shift, &[drag.id]);
                let alignments = self.alignments_for(m, level, v, &found, &from, GuideAt { at: v.mm(q), square: shift });
                (found, alignments, None)
            }
        };
        let mut at = Self::on_guide(found, &alignments);
        if let Some(along_x) = pinned {
            if along_x {
                at.1 = fixed.1;
            } else {
                at.0 = fixed.0;
            }
        }
        found.at = at;
        let mut next = drag.from;
        match drag.part {
            render::CameraPart::Eye => next.eye = [at.0, at.1, drag.from.eye[2]],
            render::CameraPart::Target => next.target = [at.0, at.1, drag.from.target[2]],
            render::CameraPart::Line => {
                let by = at - drag.base;
                next.eye[0] = drag.from.eye[0] + by.0;
                next.eye[1] = drag.from.eye[1] + by.1;
                next.target[0] = drag.from.target[0] + by.0;
                next.target[1] = drag.from.target[1] + by.1;
            }
        }
        (found, alignments, camera_valid(&next).then_some(next))
    }

    /// Runs the one `move` a finished camera drag asks for: `end: eye` or `end: target` for a node, no `end` for the line.
    fn commit_camera_drag(&mut self, drag: &CameraDrag) {
        let (dx, dy, end) = match drag.part {
            render::CameraPart::Eye => (drag.to.eye[0] - drag.from.eye[0], drag.to.eye[1] - drag.from.eye[1], Some("eye")),
            render::CameraPart::Target => {
                (drag.to.target[0] - drag.from.target[0], drag.to.target[1] - drag.from.target[1], Some("target"))
            }
            render::CameraPart::Line => (drag.to.eye[0] - drag.from.eye[0], drag.to.eye[1] - drag.from.eye[1], None),
        };
        if (dx * dx + dy * dy).sqrt() <= 1e-6 {
            return;
        }
        let mut params = json!({"ids": [drag.id], "by": [dx, dy]});
        if let Some(end) = end {
            params["end"] = json!(end);
        }
        self.run("move", params);
    }

    /// Whether the paint of plan `key` shows the selected camera's grips and line highlight.
    #[cfg(test)]
    pub(crate) fn camera_grips_shown(&self, key: Id) -> bool {
        self.camera_gripped(key).is_some()
    }

    /// A drag from the selected camera's eye grip, target grip or connecting line: a node drag moves only that point
    /// in plan, snapped against the rest of the plan (and never against its own camera); a line drag moves both points
    /// by the same snapped vector. On release an `eye`/`target` `move` or a whole-camera `move` runs.
    #[allow(clippy::too_many_arguments)]
    fn camera_grip_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, level: Id, key: Id) {
        if let Some(Drag::Camera(drag)) = self.canvas.drag
            && (self.tool != Tool::Modify || !matches!(self.camera_gripped(key), Some((id, _)) if id == drag.id))
        {
            self.canvas.drag = None;
            self.canvas.press = None;
            self.canvas.prior = None;
            return;
        }
        if matches!(self.canvas.drag, Some(Drag::Camera(_))) && !response.drag_stopped() && !ui.input(|i| i.pointer.primary_down()) {
            // The hand let go in another view, or the view changed under the drag: cancel without a command.
            self.canvas.drag = None;
            self.canvas.prior = None;
            return;
        }
        if response.drag_started_by(PointerButton::Primary)
            && self.tool == Tool::Modify
            && self.canvas.drag.is_none()
            && self.canvas.framing_grip.is_none()
            && self.roof_edge_edit.is_none()
            && !self.writing_in(key)
            && self.underlay_edit.is_none()
            && self.canvas.crop_drag.is_none()
            && self.canvas.callout_drag.is_none()
            && self.canvas.callout_mark_drag.is_none()
            && self.canvas.grip.is_none()
            && self.canvas.view_grip.is_none()
            && self.canvas.stair_grip.is_none()
            && self.drawing.grip.is_none()
            && self.adaptive_grip.is_none()
            && self.spot_grip.is_none()
            && self.image_grip.is_none()
            && self.note_grip.is_none()
            && self.scope_box_grip.is_none()
            && self.array_grip.is_none()
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let o = (o.x - rect.min.x, o.y - rect.min.y);
            if let Some((id, from)) = self.camera_gripped(key)
                && let Some((hit, part)) = render::camera_part_at(&self.session.model, key, view, o)
                && hit == id
            {
                let base = match part {
                    render::CameraPart::Line => {
                        let m = std::sync::Arc::clone(&self.session.model);
                        self.snap_point_without(&m, level, view, o, &[], false, &[id])
                    }
                    _ => P2(0.0, 0.0),
                };
                self.canvas.prior = None;
                self.canvas.drag = Some(Drag::Camera(CameraDrag { id, part, from, base, to: from }));
            }
        }
        let Some(Drag::Camera(mut drag)) = self.canvas.drag else { return };
        let m = std::sync::Arc::clone(&self.session.model);
        let mods = ui.input(|i| i.modifiers);
        if let Some(pos) = ui.input(|i| i.pointer.latest_pos()).filter(|pos| rect.contains(*pos)) {
            let q = (pos.x - rect.min.x, pos.y - rect.min.y);
            let (_, _, next) = self.camera_drag_at(&m, level, view, &drag, q, mods.shift);
            if let Some(next) = next {
                drag.to = next;
            }
        }
        if response.drag_stopped() {
            self.canvas.drag = None;
            self.snap_once = None;
            if !self.canvas.quick() {
                self.commit_camera_drag(&drag);
            }
        } else {
            self.canvas.drag = Some(Drag::Camera(drag));
        }
    }

    /// The selected camera's two grips and line highlight, its hover or drag accent, the marker as it would stand while
    /// dragged, and the snap and alignment guides of a dragged point or line. An overlay of the window only, never part
    /// of the plan's drawing, export or sheets.
    #[allow(clippy::too_many_arguments)]
    fn camera_grip_overlay(&self, ui: &Ui, m: &Model, v: &View, rect: Rect, level: Id, key: Id, d: &Drawing, place: Place) {
        let Some((id, from)) = self.camera_gripped(key) else { return };
        let Some(Element::View3D(view3d)) = m.elements.get(id) else { return };
        let p = ui.painter_at(rect);
        let at = |q: P2| pos(rect.min, v.px(q));
        let held = match self.canvas.drag {
            Some(Drag::Camera(drag)) if drag.id == id => Some(drag),
            _ => None,
        };
        let pointer = ui.input(|i| i.pointer.latest_pos()).filter(|pos| rect.contains(*pos));
        let hover = match (held, pointer) {
            (None, Some(pos)) => render::camera_part_at(m, key, v, (pos.x - rect.min.x, pos.y - rect.min.y))
                .filter(|(hit, _)| *hit == id)
                .map(|(_, part)| part),
            _ => None,
        };
        if pointer.is_some() {
            if held.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else if hover.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
        }
        let accent = canvas_pal().accent;
        let hover_ink = canvas_pal().hover;
        let fill = color(render::PAPER);
        let camera = held.map_or(from, |drag| drag.to);
        // The line the camera looks along, highlighted while selected and stronger while hovered or dragged.
        let a = at(P2(camera.eye[0], camera.eye[1]));
        let b = at(P2(camera.target[0], camera.target[1]));
        if a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite() {
            let hot = matches!(hover, Some(render::CameraPart::Line)) || held.is_some_and(|drag| drag.part == render::CameraPart::Line);
            let ink = if hot { hover_ink } else { accent };
            p.extend(Shape::dashed_line(&[a, b], Stroke::new(if hot { 2.5 } else { 1.5 }, ink), 8.0, 4.0));
        }
        if let Some(drag) = held {
            // The marker as it would stand after release, at the last valid candidate.
            let preview = drag.to;
            draw_camera_mark(&p, rect.min, v, &view3d.name, &preview, accent, fill, accent);
            if let Some(pos) = pointer {
                let q = (pos.x - rect.min.x, pos.y - rect.min.y);
                let mods = ui.input(|i| i.modifiers);
                let (found, alignments, _) = self.camera_drag_at(m, level, v, &drag, q, mods.shift);
                let sc = Scene { p: &p, m, d, place, level, key, v };
                let reference = match drag.part {
                    render::CameraPart::Eye => Some(P2(drag.from.target[0], drag.from.target[1])),
                    render::CameraPart::Target => Some(P2(drag.from.eye[0], drag.from.eye[1])),
                    render::CameraPart::Line => Some(drag.base),
                };
                self.show_alignments(&sc, &alignments, reference);
                self.show_snap(&sc, &found, Lock::Free);
                self.canvas.found.set(Some(found));
            }
        }
        let e = at(P2(camera.eye[0], camera.eye[1]));
        let t = at(P2(camera.target[0], camera.target[1]));
        draw_camera_grips(&p, e, t, fill, accent, hover_ink, hover, held.map(|drag| drag.part));
    }

    /// The section or elevation selected alone, with Modify: the one whose extent a plan shows, with its grips. With it,
    /// whether it is an elevation.
    fn view_gripped(&self) -> Option<(Id, Section, bool)> {
        match (self.selection.as_slice(), &self.tool) {
            (&[id], Tool::Modify) => match self.session.model.elements.get(id)? {
                Element::Section(v) => Some((id, v.clone(), false)),
                Element::Elevation(v) => Some((id, v.clone(), true)),
                _ => None,
            },
            _ => None,
        }
    }

    /// A drag from a grip of the selected section or elevation moves that part: an end of its line along it (while the
    /// view is cropped), its far clip to and from it; from an elevation's line, the line the way it looks, its mark staying.
    /// On release, `move` with the part as its `end`.
    fn view_grip_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View) {
        use bimcraft_core::elevation::{self, Part};
        let Some((id, v, is_elevation)) = self.view_gripped() else {
            self.canvas.view_grip = None;
            return;
        };
        let at = |p: P2| pos(rect.min, view.px(p));
        if response.drag_started_by(PointerButton::Primary)
            && self.canvas.crop_drag.is_none()
            && self.canvas.callout_drag.is_none()
            && self.canvas.callout_mark_drag.is_none()
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let near = |p: P2| at(p).distance(o);
            let from = view.mm((o.x - rect.min.x, o.y - rect.min.y));
            let grip = elevation::grips(&v).into_iter().filter(|(_, p)| near(*p) <= 9.0).min_by(|a, b| near(a.1).total_cmp(&near(b.1)));
            // An elevation's line is taken anywhere along it, off its mark.
            let on_line = || {
                let (a, b) = (at(v.start), at(v.end));
                let (ab, ao) = (b - a, o - a);
                let t = (ao.dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
                is_elevation && (a + ab * t).distance(o) <= 5.0 && near(elevation::mark(&v)) > 18.0
            };
            if let Some((part, _)) = grip {
                self.canvas.view_grip = Some((id, part, from));
            } else if on_line() {
                self.canvas.view_grip = Some((id, Part::Line, from));
            }
        }
        let Some((held, part, from)) = self.canvas.view_grip else { return };
        if held != id {
            self.canvas.view_grip = None;
            return;
        }
        if response.drag_stopped() {
            self.canvas.view_grip = None;
            if !self.canvas.quick()
                && let Some(q) = ui.input(|i| i.pointer.latest_pos())
            {
                let by = view.mm((q.x - rect.min.x, q.y - rect.min.y)) - from;
                if by.length() > 1e-6 {
                    self.run("move", json!({"ids": [id], "by": point(by), "end": part.name()}));
                }
            }
        }
    }

    /// The selected section's or elevation's extent in plan, as Revit shows it: the line the view starts at; with a far
    /// clip, the line it sees as far as and the sides between them; a round grip at each end of the line while the view
    /// is cropped, and a pair of arrows on the far clip. A part being dragged shows where it would come to.
    fn view_extent_overlay(&self, ui: &Ui, m: &Model, view: &View, rect: Rect) {
        use bimcraft_core::elevation;
        let Some((id, v, is_elevation)) = self.view_gripped() else { return };
        if m.section_opened(id).is_none() {
            return;
        }
        let v = match (self.canvas.view_grip, ui.input(|i| i.pointer.latest_pos())) {
            (Some((held, part, from)), Some(q)) if held == id => {
                let by = view.mm((q.x - rect.min.x, q.y - rect.min.y)) - from;
                elevation::dragged(&v, is_elevation, part, by).unwrap_or(v)
            }
            _ => v,
        };
        let p = ui.painter_at(rect);
        let at = |q: P2| pos(rect.min, view.px(q));
        let blue = canvas_pal().accent;
        let (a, b) = (at(v.start), at(v.end));
        // The line it starts at: long dashes with a dot between, as a cut line is drawn.
        p.extend(Shape::dashed_line_with_offset(&[a, b], Stroke::new(1.5, blue), &[12.0, 2.0], &[4.0, 4.0], 0.0));
        if let Some((fa, fb)) = elevation::far(&v) {
            let faint = Stroke::new(1.0, blue.gamma_multiply(0.7));
            p.extend(Shape::dashed_line(&[a, at(fa), at(fb), b], faint, 5.0, 4.0));
        }
        // The near clip, when it is past the line: the band the view sees starts there.
        if let Some((na, nb)) = elevation::near(&v) {
            let fainter = Stroke::new(1.0, blue.gamma_multiply(0.45));
            p.extend(Shape::dashed_line(&[a, at(na), at(nb), b], fainter, 3.0, 4.0));
        }
        for (part, g) in elevation::grips(&v) {
            let c = at(g);
            if part == elevation::Part::Far {
                // Two arrows, to and from the view's line.
                let l = v.looking();
                let (n, t) = (vec2(l.0 as f32, -l.1 as f32), vec2(-l.1 as f32, -l.0 as f32));
                for k in [1.0, -1.0] {
                    let tip = c + n * (9.0 * k);
                    let base = c + n * (1.5 * k);
                    p.add(Shape::convex_polygon(vec![tip, base + t * 4.5, base - t * 4.5], blue, Stroke::new(1.0, pal().surface)));
                }
            } else {
                p.circle(c, 4.5, blue.gamma_multiply(0.75), Stroke::new(1.0, blue));
            }
        }
    }

    /// The wall, run or grid selected alone, with Modify: the one whose ends are grips.
    fn gripped(&self) -> Option<Id> {
        // Walls' Outline picks walls; it does not move their ends.
        if self.outline_pending {
            return None;
        }
        // A sweep or a reveal picked is what's selected, not its wall, whose ends would look like its own.
        if self.sweep_sel.or(self.reveal.sel).is_some() {
            return None;
        }
        let m = &self.session.model;
        match (self.selection.as_slice(), &self.tool) {
            (&[id], Tool::Modify)
                if m.wall(id).is_some()
                    // A curb along a host's edges, or bent, has no two ends to pull.
                    || m.run_of(id).is_some_and(|r| r.curb.is_none())
                    || matches!(m.elements.get(id), Some(Element::Grid(_)))
                    || Self::line_based(m, id).is_some() =>
            {
                Some(id)
            }
            _ => None,
        }
    }

    /// A line-based detail item's two points, `(start, end)`, if `id` is one.
    fn line_based(m: &Model, id: Id) -> Option<(P2, P2)> {
        match m.elements.get(id)? {
            Element::Annotation(a) => Some((a.at, a.end?)),
            _ => None,
        }
    }

    /// The ends of the element whose ends are grips, `(start, end)`: a wall's, a run's, a grid's line or a line-based detail
    /// item's.
    fn grip_ends(m: &Model, id: Id) -> Option<(P2, P2)> {
        match m.elements.get(id)? {
            Element::Wall(w) => Some((w.start, w.end)),
            Element::Grid(g) => Some((g.start, g.end)),
            Element::Annotation(a) => Some((a.at, a.end?)),
            e => Some((e.run()?.start, e.run()?.end)),
        }
    }

    /// Where the gripped end (else `start`, the line's other end) goes for a drag to pixel `q`:
    /// what that snaps to from the fixed end; with Ctrl, along that line at the line's own length,
    /// so it turns about the fixed end.
    fn grip_target(&self, m: &Model, level: Id, v: &View, (ends, start): ((P2, P2), bool), q: (f32, f32), mods: Modifiers) -> (Found, P2) {
        let (mine, fixed) = if start { (ends.0, ends.1) } else { (ends.1, ends.0) };
        let found = self.snap(m, level, v, q, &[fixed], mods.shift);
        let at = if mods.command && fixed.dist(found.at) > TOL {
            micron(fixed + (found.at - fixed).unit() * mine.dist(fixed))
        } else {
            found.at
        };
        // A wall of a Fixed Grid stays in its pattern's lengths.
        let wall = self.gripped().and_then(|id| m.wall(id));
        let pattern = wall.and_then(|w| m.types.wall.get(&w.type_name)).and_then(|t| t.curtain.as_ref()).map(|l| &l.columns);
        let at = self.fixed_end(pattern.filter(|d| d.fit == bimcraft_core::curtain::Fit::Fixed), fixed, at);
        (found, at)
    }

    /// A drag from an end of the selected wall, run or grid moves that end: its angle and length follow
    /// the cursor, with the snaps and angle guides from the other end (Ctrl keeps the length); on
    /// release, `move`, and the walls joined there follow.
    fn grip_drag(&mut self, ui: &Ui, response: &Response, rect: Rect, view: &View, level: Id) {
        let Some(id) = self.gripped() else {
            self.canvas.grip = None;
            return;
        };
        let m = std::sync::Arc::clone(&self.session.model);
        let Some(ends) = Self::grip_ends(&m, id) else { return };
        let at = |p: P2| pos(rect.min, view.px(p));
        if response.drag_started_by(PointerButton::Primary)
            && self.canvas.crop_drag.is_none()
            && self.canvas.callout_drag.is_none()
            && self.canvas.callout_mark_drag.is_none()
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let near = |p: P2| at(p).distance(o);
            let nearest = [(true, ends.0), (false, ends.1)]
                .into_iter()
                .filter(|(_, p)| near(*p) <= 8.0)
                .min_by(|a, b| near(a.1).total_cmp(&near(b.1)));
            if let Some((start, _)) = nearest {
                self.canvas.grip = Some((id, start));
            }
        }
        let Some((held, start)) = self.canvas.grip else { return };
        if held != id {
            self.canvas.grip = None;
            return;
        }
        // A single quick move may still be a click. A second movement with the
        // grip held makes this a drag, even if the frames are very close together.
        if response.dragged_by(PointerButton::Primary)
            && !response.drag_started_by(PointerButton::Primary)
            && ui.input(|i| i.pointer.primary_down() && i.pointer.delta().length_sq() > 0.)
        {
            self.canvas.press = None;
        }
        if response.drag_stopped() {
            self.canvas.grip = None;
            if !self.canvas.quick()
                && let Some(q) = primary_release(ui).or_else(|| ui.input(|i| i.pointer.latest_pos()))
            {
                let mods = ui.input(|i| i.modifiers);
                let (_, to) = self.grip_target(&m, level, view, (ends, start), (q.x - rect.min.x, q.y - rect.min.y), mods);
                self.snap_once = None;
                let by = to - if start { ends.0 } else { ends.1 };
                if by.length() > 1e-6 && Self::line_based(&m, id).is_some() {
                    // A line-based detail item's end goes where it is dropped; the other stays, and it stretches.
                    let mut p = json!({"id": id});
                    p[if start { "at" } else { "end" }] = json!(point(to));
                    self.run("modify", p);
                } else if by.length() > 1e-6 {
                    self.run("move", json!({"ids": [id], "by": point(by), "end": if start { "start" } else { "end" }}));
                }
            }
        }
    }

    /// The selected wall's, run's or grid's grips at its ends and, beside each for a wall, its angle to
    /// click and type: the wall turns about that end. Dragging one, the element as it would stand,
    /// with its ruler.
    #[allow(clippy::too_many_arguments)]
    fn grip_overlay(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, level: Id, d: &Drawing, place: Place) {
        let Some(id) = self.gripped() else {
            self.angle_edit = None;
            return;
        };
        let Some(ends) = Self::grip_ends(m, id) else { return };
        let wall = m.wall(id).cloned();
        let is_grid = matches!(m.elements.get(id), Some(Element::Grid(_))) || Self::line_based(m, id).is_some();
        let p = ui.painter_at(rect);
        let at = |q: P2| pos(rect.min, v.px(q));
        let held = self.canvas.grip.filter(|(g, _)| *g == id).map(|(_, start)| start);
        let mut ends_drawn = [ends.0, ends.1];
        if let (Some(start), Some(q)) = (held, ui.input(|i| i.pointer.latest_pos())) {
            let (mods, q) = (ui.input(|i| i.modifiers), (q.x - rect.min.x, q.y - rect.min.y));
            let (found, to) = self.grip_target(m, level, v, (ends, start), q, mods);
            let sc = Scene { p: &p, m, d, place, level, key: level, v };
            // The element as it would stand: its outline, and the ruler from the end that stays.
            let moved_ends = if start { (to, ends.1) } else { (ends.0, to) };
            let ring: Vec<P2> = match &wall {
                // A wall's faces, where its location line puts them.
                Some(w) => {
                    let moved = Wall { start: moved_ends.0, end: moved_ends.1, ..w.clone() };
                    let (ext, int) = walls::faces(m, &moved);
                    let axis = Axis::of(&moved);
                    let (left, right) = (axis.points(0.0, axis.length(), ext), axis.points(0.0, axis.length(), int));
                    left.into_iter().chain(right.into_iter().rev()).collect()
                }
                // A grid is its line.
                None if is_grid => vec![moved_ends.0, moved_ends.1],
                // A run's footprint across its axis, in the state it would take.
                None => m
                    .elements
                    .get(id)
                    .and_then(|e| {
                        let mut e = e.clone();
                        let r = e.run_mut()?;
                        (r.start, r.end) = moved_ends;
                        Some(m.run_footprint(&e))
                    })
                    .unwrap_or_default(),
            };
            let ring: Vec<Pos2> = ring.into_iter().map(&at).collect();
            let stroke = Stroke::new(1.0, pal().accent);
            p.add(if is_grid { Shape::line(ring, stroke) } else { Shape::closed_line(ring, stroke) });
            let fixed = if start { ends.1 } else { ends.0 };
            p.extend(ruler_shapes(&sc, fixed, to, GuideLook::of(&p, self.refined_guides())));
            self.show_snap(&sc, &found, Lock::Free);
            self.canvas.found.set(Some(found));
            let r = snap::ruler(fixed, to);
            let reading = format!("{}  {}", m.with_unit(r.length), degrees(if start { norm_turn(r.angle + 180.0) } else { r.angle }));
            tag(&p, at(to) + vec2(12.0, -12.0), Align2::LEFT_BOTTOM, reading);
            ends_drawn[usize::from(!start)] = to;
        }
        for (k, e) in ends_drawn.into_iter().enumerate() {
            let r = Rect::from_center_size(at(e), vec2(9.0, 9.0));
            let live = held.is_some_and(|s| s == (k == 0));
            p.rect_filled(r, 1.0, if live { pal().accent } else { pal().surface });
            p.rect_stroke(r, 1.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle);
        }
        // Angles to type are a wall's: a run turns with its other commands.
        if held.is_none()
            && let Some(w) = wall
        {
            self.wall_angles(ui, &p, id, &w, v, rect);
        }
    }

    /// A selected wall's angle beside each end, to click and type: the wall turns about that end,
    /// to the angle typed (degrees from east, counter-clockwise).
    fn wall_angles(&mut self, ui: &mut Ui, p: &Painter, id: Id, w: &Wall, v: &View, rect: Rect) {
        let (a, b) = (pos(rect.min, v.px(w.start)), pos(rect.min, v.px(w.end)));
        if a.distance(b) < 80.0 {
            return;
        }
        let u = (b - a).normalized();
        let angle = snap::ruler(w.start, w.end).angle;
        let text = degrees(angle);
        let font = FontId::proportional(12.0);
        let (mut done, mut clicked) = (None, None);
        for start in [true, false] {
            let anchor = if start { a - u * 32.0 } else { b + u * 32.0 };
            let size = p.layout_no_wrap(text.clone(), font.clone(), pal().accent).size() + vec2(10.0, 4.0);
            let at = Rect::from_center_size(anchor, size);
            let field = ui.scope_id().with(("wall angle", id, start));
            match &mut self.angle_edit {
                Some((wall, which, typed)) if *wall == id && *which == start => {
                    let edit = ui.put(at.expand2(vec2(18.0, 2.0)), TextEdit::singleline(typed).id(field).align(Align2::CENTER_CENTER));
                    if edit.lost_focus() {
                        done = Some((start, ui.input(|i| !i.key_pressed(Key::Escape)).then(|| typed.clone())));
                    } else if !edit.has_focus() {
                        edit.request_focus();
                    }
                }
                _ => {
                    let r = ui.interact(at, field, Sense::click());
                    let which = t(if start { "start" } else { "end" });
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Turn the wall about its {}: {}", &[which, &text])));
                    p.rect_filled(at, 2.0, pal().surface);
                    p.text(at.center(), Align2::CENTER_CENTER, &text, font.clone(), if r.hovered() { pal().hover } else { pal().accent });
                    if r.clicked() {
                        clicked = Some(start);
                    }
                }
            }
        }
        if let Some(start) = clicked {
            self.angle_edit = Some((id, start, text));
        }
        if let Some((start, typed)) = done {
            self.angle_edit = None;
            let Some(typed) = typed else { return };
            match number(typed.trim().trim_end_matches('°')) {
                Some(deg) => {
                    let mut by = (deg - angle).rem_euclid(360.0);
                    if by > 180.0 {
                        by -= 360.0;
                    }
                    // The label reads to the hundredth: what it said, typed back, turns nothing.
                    if by.abs() > 1e-9 && (deg - (angle * 100.0).round() / 100.0).abs() > 1e-9 {
                        let about = if start { w.start } else { w.end };
                        self.run("rotate", json!({"ids": [id], "about": point(about), "angle": by}));
                    }
                }
                None => self.status = Status { text: tf("`{}` is not an angle", &[typed.trim()]), error: true, folders: Vec::new() },
            }
        }
    }

    /// A temporary dimension's number at `at`, which a click turns into a field to type a new one: what was typed once
    /// the field is left (None inside it for Esc). `key` is the element and which of its dimensions.
    pub(crate) fn dimension_number(&mut self, ui: &mut Ui, at: Rect, key: (Id, usize), text: &str) -> Option<Option<String>> {
        let look = NumberInk { size: 12.0, color: pal().accent };
        self.number_field(ui, at, key, text, bimcraft_i18n::msg!("Temporary dimension {}"), look)
    }

    /// A dimension's number at `at`, as [`dimension_number`](Self::dimension_number) shows one, named `name` (with the number
    /// in it) for the screen reader. A field opens empty: what was typed once it is left (None for Esc, an empty one, or a
    /// click elsewhere), and a null for a number left empty.
    pub(crate) fn number_field(
        &mut self,
        ui: &mut Ui,
        at: Rect,
        key: (Id, usize),
        text: &str,
        name: &str,
        look: NumberInk,
    ) -> Option<Option<String>> {
        let font = FontId::proportional(look.size);
        let field = ui.scope_id().with(("temporary dimension", key));
        let (mut done, mut start, mut escaped) = (None, false, false);
        match &mut self.dim_edit {
            Some((id, n, typed)) if (*id, *n) == key => {
                self.over_dimension_control = true;
                let edit = ui.put(at.expand2(vec2(18.0, 2.0)), TextEdit::singleline(typed).id(field).align(Align2::CENTER_CENTER));
                if edit.lost_focus() {
                    escaped = ui.input(|i| i.key_pressed(Key::Escape));
                    let typed = typed.trim().to_string();
                    done = Some((!escaped && !typed.is_empty()).then_some(typed));
                } else if !edit.has_focus() {
                    edit.request_focus();
                }
            }
            _ => {
                let r = ui.interact(at, field.with("number"), Sense::click());
                if r.hovered() {
                    self.over_dimension_control = true;
                }
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf(name, &[text])));
                ui.painter().rect_filled(at, 2.0, pal().surface);
                let ink = if r.hovered() { pal().hover } else { look.color };
                ui.painter().text(at.center(), Align2::CENTER_CENTER, text, font, ink);
                start = r.clicked();
            }
        }
        if start {
            self.dim_edit = Some((key.0, key.1, String::new()));
        }
        if escaped {
            self.dim_edit_escaped = true;
        }
        if done.is_some() {
            self.dim_edit = None;
        }
        done
    }

    /// Drags a dimension's number to a place of its own: from the canvas on any number under the press (selecting its
    /// dimension), or from the selected dimension's number widget (`dimension_label_control`). Returns true while a
    /// number is held or moved, so the press is not taken for a click or a move of the dimension.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dimension_text_drag(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        view: &View,
        key: Id,
        ceiling: bool,
        m: &Model,
    ) -> bool {
        if self.tool != Tool::Modify {
            self.canvas.dimension_text_drag = None;
            return false;
        }
        let pointer = ui.input(|i| i.pointer.latest_pos());
        if let Some(mut drag) = self.canvas.dimension_text_drag {
            if !matches!(m.elements.get(drag.id), Some(Element::Dimension(_))) {
                self.canvas.dimension_text_drag = None;
                return false;
            }
            if let Some(p) = pointer {
                drag = self.dimension_number_at(view, drag, (p.x - rect.min.x, p.y - rect.min.y));
            }
            self.canvas.dimension_text_drag = Some(drag);
            let released = ui.input(|i| i.pointer.primary_released()) || !ui.input(|i| i.pointer.primary_down());
            if released {
                self.canvas.dimension_text_drag = None;
                self.canvas.dimension_text_snaps = None;
                if (drag.now - drag.base).length() > 1e-6 {
                    // Dropped where the dimension lays it itself, it is the dimension's to lay again.
                    let offset = if drag.snap.normal { Value::Null } else { json!([drag.now.0, drag.now.1]) };
                    let _ = self.run("dimension_text", json!({"id": drag.id, "segment": drag.segment, "offset": offset}));
                }
            }
            return true;
        }
        if response.drag_started_by(PointerButton::Primary)
            && self.canvas.drag.is_none()
            && self.canvas.grip.is_none()
            && self.drawing.grip.is_none()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let local = (origin.x - rect.min.x, origin.y - rect.min.y);
            if let Some((id, segment)) = dimension_text_under(m, key, ceiling, view, rect, local) {
                let Some(Element::Dimension(d)) = m.elements.get(id) else { return false };
                let places = render::dimension_text_places(m, d);
                let Some(place) = places.get(segment) else { return false };
                self.selection = vec![id];
                self.dimension_segment = None;
                self.dimension_segment_hover = None;
                self.hold_dimension_number(m, key, id, segment, view.mm(local), place);
                return true;
            }
        }
        false
    }

    /// While a dimension's number is dragged, draws it at the pointer, with its leader when far enough, and covers the number and
    /// the leader the drawing has.
    pub(crate) fn dimension_text_preview(&self, p: &Painter, rect: Rect, view: &View, m: &Model) {
        let Some(drag) = self.canvas.dimension_text_drag else { return };
        let Some(Element::Dimension(d)) = m.elements.get(drag.id) else { return };
        let places = render::dimension_text_places(m, d);
        let Some(place) = places.get(drag.segment).copied() else { return };
        let labels = m.dimension_labels(d);
        let label = labels.get(drag.segment).cloned().unwrap_or_default();
        let number = dimension_number::Dragged::of(p, view, &place, &label);
        let (size, old) = (number.size, number.old);
        let center_model = place.at + (drag.now - drag.base);
        let at = Rect::from_center_size(pos(rect.min, view.px(center_model)), size);
        let old = Rect::from_center_size(pos(rect.min, view.px(place.at)), old);
        p.rect_filled(old, 0.0, color(render::PAPER));
        self.dimension_number_guides(p, rect, view, &drag, center_model);
        let anchor = pos(rect.min, view.px(place.anchor));
        if place.leader
            && let Some(edge) = box_edge(old.center(), old.size(), anchor)
        {
            // Not across the numbers beside it, which stand over the leader in the drawing too.
            let beside: Vec<Rect> = places
                .iter()
                .zip(&labels)
                .enumerate()
                .filter(|(i, _)| *i != drag.segment)
                .map(|(_, (q, l))| Rect::from_center_size(pos(rect.min, view.px(q.at)), dimension_number::Dragged::of(p, view, q, l).size))
                .collect();
            dimension_number::cover_line(p, anchor, edge, &beside);
        }
        if (center_model - place.anchor).length() > render::dimension_leader_distance(m, d)
            && let Some(edge) = box_edge(at.center(), size, anchor)
        {
            p.line_segment([anchor, edge], Stroke::new(1.0, pal().accent));
        }
        p.rect_filled(at, 2.0, color(render::PAPER));
        number.paint(p, at.center());
    }

    /// A selected dimension's number `label` of `segment` at `place`: a click edits its length when `editable` (continuous
    /// aligned and linear), and a drag moves the number to a place of its own, drawing a preview with a leader when it is
    /// far enough from its segment. While it is dragged it follows the pointer; the command is run on release.
    #[allow(clippy::too_many_arguments)]
    fn dimension_label_control(
        &mut self,
        ui: &mut Ui,
        p: &egui::Painter,
        m: &Model,
        rect: Rect,
        v: &View,
        key: Id,
        id: Id,
        segment: usize,
        label: &str,
        place: &render::DimensionLabel,
        editable: bool,
    ) -> Option<Option<String>> {
        let look = NumberInk { size: 12.0, color: pal().accent };
        let font = FontId::proportional(look.size);
        let size = p.layout_no_wrap(label.to_string(), font.clone(), look.color).size() + vec2(10.0, 4.0);
        let dragging = self.canvas.dimension_text_drag.filter(|dr| dr.id == id && dr.segment == segment);
        let delta = dragging.map_or(P2(0.0, 0.0), |dr| dr.now - dr.base);
        let center_model = place.at + delta;
        let at = Rect::from_center_size(pos(rect.min, v.px(center_model)), size);
        if matches!(&self.dim_edit, Some((eid, ei, _)) if (*eid, *ei) == (id, segment)) {
            return self.number_field(ui, at, (id, segment), label, bimcraft_i18n::msg!("Dimension {}"), look);
        }
        if dragging.is_some() {
            self.dimension_text_preview(p, rect, v, m);
            self.over_dimension_control = true;
            return None;
        }
        // A stair's count isn't typed and takes up to three lines: it is left as the drawing has it, and dragged by its middle.
        let counted = !editable && matches!(m.elements.get(id), Some(Element::Dimension(d)) if d.steps);
        let at = if counted { Rect::from_center_size(at.center(), Vec2::splat(at.height() * 2.0)) } else { at };
        let r = ui.interact(at, ui.scope_id().with(("dimension label", id, segment)), Sense::click_and_drag());
        if r.hovered() || r.dragged() {
            self.over_dimension_control = true;
        }
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf(bimcraft_i18n::msg!("Dimension {}"), &[label])));
        if !counted {
            p.rect_filled(at, 2.0, pal().surface);
            let ink = if r.hovered() || r.dragged() { pal().hover } else { look.color };
            p.text(at.center(), Align2::CENTER_CENTER, label, font, ink);
        }
        if r.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(at.center());
            self.hold_dimension_number(m, key, id, segment, v.mm((origin.x - rect.min.x, origin.y - rect.min.y)), place);
        } else if r.double_clicked() {
            // A double click just off the number, on its line, may be this control's: the number's Dimension Text, as the
            // canvas opens it (a double click on the number itself has its first click open the field).
            self.dimension_text_dialog = Some(crate::dimtypes::DimensionTextDialog::new(m, id, segment));
        } else if editable && r.clicked() {
            self.dim_edit = Some((id, segment, String::new()));
        }
        None
    }

    /// A selected aligned or linear dimension's constraints, as Revit shows them: a padlock under each segment, which a
    /// click locks at its length or unlocks, and past its end, over a string of two segments or more, EQ, which a click
    /// makes equal or not (crossed out while it isn't). Every dimension's numbers are drawn where they stand and can be
    /// dragged to a place of their own, with a leader from the segment's centre when far enough; a continuous aligned or
    /// linear number is also a field whose typed length moves what the segment ends at (`dimension_value`), with a small
    /// Aa button under it opening the number's Dimension Text.
    #[allow(clippy::too_many_arguments)]
    fn dimension_constraints(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, key: Id, id: Id, d: &Dimension) {
        let p = ui.painter_at(rect);
        let screen = |q: P2| pos(rect.min, v.px(q));
        let aligned_linear = matches!(d.kind, DimKind::Aligned | DimKind::Linear);
        let (n, cross) = m.crossings(d);
        if aligned_linear && cross.len() >= 2 {
            let on = |s: f64| screen(d.at + n * s);
            // On screen: off the line to the side its numbers aren't.
            let side = (screen(d.at - n.perp()) - screen(d.at)).normalized();
            for (i, pair) in cross.windows(2).enumerate() {
                let [(s0, _), (s1, _)] = pair else { continue };
                let at = on((s0 + s1) / 2.0) + side * 14.0;
                let locked = d.locked.iter().any(|l| l.segment == i);
                let r = ui.interact(
                    Rect::from_center_size(at, vec2(16.0, 18.0)),
                    ui.scope_id().with(("dimension lock", id, i)),
                    Sense::click(),
                );
                if r.hovered() {
                    self.over_dimension_control = true;
                }
                let name = tf("Lock segment {}", &[&(i + 1).to_string()]);
                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, locked, name.clone()));
                let ink = if r.hovered() {
                    pal().hover
                } else if locked {
                    pal().accent
                } else {
                    pal().muted
                };
                padlock(&p, at, locked, ink);
                let r = r.on_hover_text(if locked {
                    tf(
                        "Segment {} is locked at its length: what it measures to moves together. Click to unlock it",
                        &[&(i + 1).to_string()],
                    )
                } else {
                    tf("Lock segment {} at its length, so what it measures to moves together", &[&(i + 1).to_string()])
                });
                if r.clicked() {
                    let mut segments: Vec<usize> = d.locked.iter().map(|l| l.segment).filter(|&s| s != i).collect();
                    if !locked {
                        segments.push(i);
                    }
                    self.run("dimension_constraint", json!({"id": id, "locked": segments}));
                }
            }
        }
        let continuous = aligned_linear && m.dimension_type(d).string == bimcraft_core::dims::DimString::Continuous;
        let places = render::dimension_text_places(m, d);
        let labels = m.dimension_labels(d);
        let look = NumberInk { size: 12.0, color: pal().accent };
        for (i, (label, place)) in labels.iter().zip(&places).enumerate() {
            let dragging = self.canvas.dimension_text_drag.is_some_and(|dr| dr.id == id && dr.segment == i);
            if continuous && !dragging {
                let size = p.layout_no_wrap(label.clone(), FontId::proportional(look.size), look.color).size() + vec2(10.0, 4.0);
                let at = Rect::from_center_size(screen(place.at), size);
                // A larger button over the number, which opens the same Dimension Text the double click does.
                // Over a stair's count, clear of the line the drawing puts above its middle one.
                let clear = if d.steps && !m.dimension_takes_value(d, i) {
                    screen(P2(0.0, place.size[1] * 2.0)).distance(screen(P2(0.0, 0.0)))
                } else {
                    at.height() / 2.0
                };
                let icon = Rect::from_center_size(at.center() - vec2(0.0, clear + 12.0), vec2(24.0, 20.0));
                let r = ui.interact(icon, ui.scope_id().with(("dimension text", id, i)), Sense::click());
                if r.hovered() {
                    self.over_dimension_control = true;
                }
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, t("Dimension text")));
                let ink = if r.hovered() { pal().hover } else { pal().accent_ink };
                p.rect_filled(icon, 3.0, pal().surface);
                p.rect_stroke(icon, 3.0, Stroke::new(1.0, ink), StrokeKind::Inside);
                p.text(icon.center(), Align2::CENTER_CENTER, "Aa", FontId::proportional(12.0), ink);
                if r.clicked() {
                    self.dimension_text_dialog = Some(crate::dimtypes::DimensionTextDialog::new(m, id, i));
                }
            }
            let editable = continuous && m.dimension_takes_value(d, i);
            let Some(Some(typed)) = self.dimension_label_control(ui, &p, m, rect, v, key, id, i, label, place, editable) else {
                continue;
            };
            match m.units.parse(&typed) {
                Some(value) => {
                    self.run("dimension_value", json!({"id": id, "segment": i, "value": value}));
                }
                None => self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() },
            }
        }
    }

    /// A selected element's dimensions, whose numbers are picked to type a value into: shown smaller and in the accent's
    /// ink (Revit's own), a click opening an empty field. What is typed moves the selected element, the far reference
    /// staying where it is; an equal dimension takes its value at the end opposite the element.
    fn dimension_highlights(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, key: Id) {
        if self.tool != Tool::Modify
            || self.canvas.drag.is_some()
            || self.canvas.grip.is_some()
            || self.drawing.grip.is_some()
            || self.canvas.dimension_text_drag.is_some()
        {
            return;
        }
        let &[sel] = self.selection.as_slice() else { return };
        if matches!(m.elements.get(sel), Some(Element::Dimension(_))) {
            return;
        }
        let Some(sel_guid) = m.elements.guid(sel) else { return };
        let screen = |q: P2| pos(rect.min, v.px(q));
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let p = ui.painter_at(rect);
        // The dimensions that point at it, through the lookup: walking every element each frame cost a tower a second a frame.
        let lookup = m.lookup();
        let dims: Vec<(Id, Dimension)> = lookup
            .referrers(&sel_guid)
            .filter_map(|id| Some((id, m.elements.get(id)?)))
            .filter_map(|(id, e)| match e {
                Element::Dimension(d)
                    if matches!(d.kind, DimKind::Aligned | DimKind::Linear)
                        && !d.alignment
                        && m.annotation_in(e, key, matches!(self.sheet, Sheet::Ceiling(_)))
                        && d.refs.iter().any(|r| r.id == sel_guid) =>
                {
                    Some((id, d.clone()))
                }
                _ => None,
            })
            .collect();
        for (id, d) in dims {
            let labels = m.dimension_labels(&d);
            let places = render::dimension_text_places(m, &d);
            for (i, (label, place)) in labels.into_iter().zip(places).enumerate() {
                if !m.dimension_takes_value(&d, i) {
                    continue;
                }
                let size = p.layout_no_wrap(label.clone(), FontId::proportional(11.0), pal().accent_ink).size() + vec2(10.0, 4.0);
                let at = Rect::from_center_size(screen(place.at), size);
                let editing = matches!(&self.dim_edit, Some((eid, ei, _)) if (*eid, *ei) == (id, i));
                if pointer.is_some_and(|q| at.expand2(vec2(18.0, 2.0)).contains(q)) || editing {
                    self.over_dimension_control = true;
                }
                let look = NumberInk { size: 11.0, color: pal().accent_ink };
                let Some(Some(typed)) = self.number_field(ui, at, (id, i), &label, bimcraft_i18n::msg!("Dimension {}"), look) else {
                    continue;
                };
                let Some(value) = m.units.parse(&typed) else {
                    self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() };
                    continue;
                };
                // The far reference stays: the clicked segment's other station, or an equal dimension's opposite end.
                let (_, st) = m.stations(&d);
                let hold = if d.equal {
                    let k = st.len().saturating_sub(1);
                    let near = st.iter().position(|(_, _, r)| r.id == sel_guid).unwrap_or(0);
                    st.get(if near * 2 <= k { k } else { 0 }).map(|(_, _, r)| *r)
                } else {
                    match (st.get(i), st.get(i + 1)) {
                        (Some((_, _, a)), Some((_, _, b))) if a.id == sel_guid => Some(*b),
                        (Some((_, _, a)), Some((_, _, b))) if b.id == sel_guid => Some(*a),
                        _ => None,
                    }
                };
                let mut params = json!({"id": id, "segment": i, "value": value});
                if let Some(hold) = hold {
                    params["hold"] = json!(hold);
                }
                self.run("dimension_value", params);
            }
        }
    }

    /// The dimension that follows the pointer as one is placed: what `refs` and `candidate`, the reference a click would add or
    /// take out, make of `new`, which has its view and its line through the pointer. From the first pick on: with nothing
    /// under the pointer to measure to, that one's string runs to the pointer itself. None where nothing would be measured.
    pub(crate) fn dimension_following(
        &self,
        m: &Model,
        mode: crate::DimMode,
        refs: &[Reference],
        candidate: Option<Reference>,
        new: Dimension,
    ) -> Option<Dimension> {
        let mut next = refs.to_vec();
        match candidate {
            // Over one it has, just picked or on the way to the next wall, the string stays: only the click takes it out.
            Some(r) if next.contains(&r) => {}
            Some(r) => next.push(r),
            None => {}
        }
        let loose = (next.len() == 1 && candidate.is_none()).then_some(new.at);
        if next.len() < 2 && loose.is_none() {
            return None;
        }
        let (kind, orient) = match loose {
            // From a point to the pointer, straight.
            Some(_) if mode == crate::DimMode::Auto => (DimKind::Aligned, None),
            _ => mode.kind_in(m, new.view, &next, new.at),
        };
        Some(Dimension { kind, orient, refs: next, loose, type_name: self.dimension_type_for(kind).unwrap_or_default(), ..new })
    }

    /// A selected element's dimensions, each number picked as [`dimension_highlights`](Self::dimension_highlights) says.
    fn dimension_overlays(&mut self, ui: &mut Ui, m: &Model, shown: (&Drawing, Place), v: &View, rect: Rect, key: Id) {
        if let Some(edit) = &self.dimension_refs_edit {
            // The dimension as it is so far, in place of the one it was.
            if let Some(e @ Element::Dimension(d)) = m.elements.get(edit.id)
                && m.annotation_in(e, key, matches!(self.sheet, Sheet::Ceiling(_)))
            {
                let mut now = d.clone();
                now.measure(edit.refs.clone());
                let shown = render::sketch(m, *v, edit.id, &Element::Dimension(now));
                paint(&ui.painter_at(rect), Place::at(rect.min), &shown, &[edit.id], None, self.thin, &[]);
            }
            // What the dimension measures to so far, lit as long as it is edited: a click on one takes it out.
            let p = ui.painter_at(rect);
            let ink = canvas_pal().accent;
            for (r, (a, b)) in edit.refs.iter().filter_map(|r| Some((r, m.reference_geometry(r).ok()?))) {
                if light(&p, m, None, shown.1, shown.0, r, self.thin, ink) {
                    continue;
                }
                let [a, b] = [a, b].map(|q| pos(rect.min, v.px(q)));
                if a.distance(b) > 1e-3 {
                    p.line_segment([a, b], Stroke::new(3.0, ink));
                } else {
                    p.circle_stroke(a, 5.0, Stroke::new(3.0, ink));
                }
            }
            self.dimension_reference_highlight(ui, m, shown, v, rect);
            return;
        }
        self.dimension_reference_highlight(ui, m, shown, v, rect);
        self.dimension_segment_highlight(ui, m, v, rect);
        self.dimension_eq_hint(ui, m, v, rect, key);
        self.dimension_highlights(ui, m, v, rect, key);
    }

    /// The equality control over the middle of a dimension's chain: over an equal chain while the pointer is near it, and
    /// always while the dimension is selected. A click makes the chain equal or not, as Revit's EQ; one that isn't equal
    /// wears it struck through. Screen only: never drawn in a plan, a PNG or on paper.
    fn dimension_eq_hint(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, key: Id) {
        let cursor = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
        let q = cursor.map(|p| v.mm((p.x - rect.min.x, p.y - rect.min.y)));
        let near = 25.0 / v.scale;
        let mut toggle: Option<(Id, bool)> = None;
        let p = ui.painter_at(rect);
        // Only the dimensions of this view that may show the control: the one selected, and equal ones. Each dimension's stations
        // are its references' geometry, walls' outlines among them, so finding them for every dimension of a tower every frame
        // took most of a second.
        let lookup = m.lookup();
        for id in lookup.dimensions() {
            let Some(e @ Element::Dimension(d)) = m.elements.get(id) else { continue };
            if d.alignment || !matches!(d.kind, DimKind::Aligned | DimKind::Linear) {
                continue;
            }
            let selected = matches!(self.selection.as_slice(), [one] if *one == id) && self.tool == Tool::Modify;
            if !(selected || d.equal && cursor.is_some()) || !m.annotation_in(e, key, matches!(self.sheet, Sheet::Ceiling(_))) {
                continue;
            }
            let (n, st) = m.stations(d);
            if st.len() < 3 {
                continue;
            }
            let (first, last) = (st[0].0, st[st.len() - 1].0);
            let hovered = q.is_some_and(|q| {
                let s = (q - d.at).dot(n);
                s >= first - near && s <= last + near && (q - (d.at + n * s)).length() <= near
            });
            if !selected && !(hovered && d.equal) {
                continue;
            }
            let (text, chip) = eq_chip(&p, m, d, d.at + n * ((first + last) / 2.0), v, rect, selected);
            let r = ui.interact(chip, ui.scope_id().with(("dimension eq", id)), Sense::click());
            if r.hovered() {
                self.over_dimension_control = true;
            }
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, d.equal, t("Equal")));
            let ink = if r.hovered() {
                pal().hover
            } else if d.equal {
                pal().accent
            } else {
                pal().muted
            };
            p.rect_filled(chip, 3.0, pal().surface);
            p.rect_stroke(chip, 3.0, Stroke::new(1.0, ink), StrokeKind::Inside);
            p.text(chip.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), ink);
            if !d.equal {
                p.line_segment([chip.left_bottom() + vec2(4.0, -3.0), chip.right_top() + vec2(-4.0, 3.0)], Stroke::new(1.2, ink));
            }
            if r.clicked() {
                toggle = Some((id, !d.equal));
            }
        }
        if let Some((id, equal)) = toggle {
            self.run("dimension_constraint", json!({"id": id, "equal": equal}));
        }
    }

    /// The reference Tab picked on the element under the cursor, drawn over the plan: a line brightened, or a corner ringed.
    fn dimension_reference_highlight(&self, ui: &Ui, m: &Model, (d, place): (&Drawing, Place), v: &View, rect: Rect) {
        // The one Tab reached, else the one a click would take: the drawn line itself in the hover colour, what is picked
        // already being in the accent.
        let Some(r) = self.dimension_reference_hover.map(|(_, r)| r).or(self.dimension_reference_preview) else { return };
        let ink = canvas_pal().hover;
        let Ok((a, b)) = m.reference_geometry(&r) else { return };
        let p = ui.painter_at(rect);
        self.family_part_tag(ui, &p, m, &r);
        if light(&p, m, None, place, d, &r, self.thin, ink) {
            return;
        }
        if a.dist(b) > 1e-9 {
            p.line_segment([pos(rect.min, v.px(a)), pos(rect.min, v.px(b))], Stroke::new(3.5, ink));
        } else {
            p.circle_stroke(pos(rect.min, v.px(a)), 6.0, Stroke::new(2.0, ink));
        }
    }

    /// While Tab has stepped into a family, what `r` is a part of, by the pointer: "Double Hung 3050 : Sash".
    pub(crate) fn family_part_tag(&self, ui: &Ui, p: &Painter, m: &Model, r: &Reference) {
        let Some(at) = ui.input(|i| i.pointer.hover_pos()) else { return };
        if let Some(said) = family_part_name(m, r) {
            tag(p, at + vec2(16.0, 18.0), Align2::LEFT_TOP, said);
        }
    }

    /// The segment Tab picked, or a click selected, drawn over the dimension line: brighter while it is the picked one.
    fn dimension_segment_highlight(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect) {
        let Some((id, segment)) = self.dimension_segment.or(self.dimension_segment_hover) else { return };
        let Some(Element::Dimension(d)) = m.elements.get(id) else {
            self.dimension_segment = None;
            self.dimension_segment_hover = None;
            return;
        };
        let (n, st) = m.stations(d);
        let (Some(a), Some(b)) = (st.get(segment), st.get(segment + 1)) else { return };
        let on = |s: f64| pos(rect.min, v.px(d.at + n * s));
        let p = ui.painter_at(rect);
        let (ink, width) = if self.dimension_segment == Some((id, segment)) { (pal().accent, 5.0) } else { (pal().hover, 3.0) };
        p.line_segment([on(a.0), on(b.0)], Stroke::new(width, ink));
        p.circle_filled(on((a.0 + b.0) / 2.0), 5.0, ink);
    }

    /// Starts Edit Dimension References on the selected dimension, if it is one.
    pub(crate) fn start_dimension_refs_edit(&mut self) {
        let &[id] = self.selection.as_slice() else { return };
        let Some(Element::Dimension(d)) = self.session.model.elements.get(id) else { return };
        if d.alignment {
            return;
        }
        self.tool = Tool::Modify;
        self.dimension_reference_hover = None;
        self.dimension_refs_edit = Some(DimensionRefsEdit { id, refs: d.refs.clone(), at: d.at });
    }

    /// Leaves Edit Dimension References with the dimension as it was.
    pub(crate) fn cancel_dimension_refs(&mut self) {
        self.dimension_refs_edit = None;
        self.dimension_reference_hover = None;
    }

    /// Confirms Edit Dimension References: one command, one undo step; nothing while fewer than two references are left.
    pub(crate) fn commit_dimension_refs(&mut self) {
        let Some(edit) = self.dimension_refs_edit.take() else { return };
        self.dimension_reference_hover = None;
        if edit.refs.len() < 2 {
            self.status = Status {
                text: bimcraft_i18n::msg!("A dimension has two references at least.").to_string(),
                error: true,
                folders: Vec::new(),
            };
            return;
        }
        // The line may have been dragged while its references were picked: commit where the dimension is now.
        let (at, same) = match self.session.model.elements.get(edit.id) {
            Some(Element::Dimension(d)) => (d.at, d.refs == edit.refs),
            _ => (edit.at, false),
        };
        // Nothing picked differently: leaving the mode is enough, and makes no undo step.
        if same {
            return;
        }
        if self.run("dimension", json!({"id": edit.id, "refs": edit.refs, "at": point(at)})).is_none() {
            self.dimension_refs_edit = Some(edit);
        }
    }

    /// A click while editing a dimension's references: one picked again goes, another is added; a click in the open confirms
    /// and leaves the mode. The line moves only by dragging.
    fn dimension_refs_click(&mut self, m: &Model, _key: Id, v: &View, at: (f32, f32), hovered: Option<Id>) {
        let Some(mut edit) = self.dimension_refs_edit.take() else { return };
        let q = v.mm(at);
        // The reference Tab picked, else what the hover lights: a face, an axis or a corner.
        let picked = self
            .dimension_reference_hover
            .filter(|(id, _)| Some(*id) == hovered)
            .map(|(_, r)| r)
            .or_else(|| dimension_choice(m, &edit.refs, hovered, q, 2.0 * f64::from(PICK) / v.scale, self.dim_prefer));
        self.dimension_reference_hover = None;
        if let Some(r) = picked {
            if let Some(i) = edit.refs.iter().position(|x| *x == r) {
                edit.refs.remove(i);
            } else {
                edit.refs.push(r);
            }
            self.dimension_refs_edit = Some(edit);
            return;
        }
        // A click in the open confirms the edit and leaves the mode; the line itself is moved by dragging, not here.
        self.dimension_refs_edit = Some(edit);
        self.commit_dimension_refs();
    }

    /// The locks of the dimensions in plan `key`, shown whether they're selected or not, as Revit shows them: a shut padlock
    /// under each locked segment, and where Align left a lock, a padlock a click on which unlocks it (deletes the lock). The
    /// dimension selected alone shows its own, which a click toggles (`dimension_constraints`); and while Align's last two
    /// lines are lined up, an open padlock a click on which locks them (`align` with `lock`).
    fn locks(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, key: Id) {
        let screen = |q: P2| pos(rect.min, v.px(q));
        let p = ui.painter_at(rect);
        let alone = match (self.selection.as_slice(), &self.tool) {
            (&[id], Tool::Modify) => Some(id),
            _ => None,
        };
        let mut unlock = None;
        let mut unlocked: Vec<(Id, usize)> = Vec::new();
        // The dimensions through the lookup, which keeps them: a tower's every element walked each frame cost a frame.
        let lookup = m.lookup();
        for id in lookup.dimensions() {
            let Some(e @ Element::Dimension(d)) = m.elements.get(id) else { continue };
            if d.locked.is_empty() || Some(id) == alone || !m.annotation_in(e, key, matches!(self.sheet, Sheet::Ceiling(_))) {
                continue;
            }
            if d.alignment {
                let at = screen(d.at) + vec2(12.0, -12.0);
                let r =
                    ui.interact(Rect::from_center_size(at, vec2(16.0, 18.0)), ui.scope_id().with(("alignment lock", id)), Sense::click());
                if r.hovered() {
                    self.over_dimension_control = true;
                }
                r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, true, t("Unlock alignment")));
                padlock(&p, at, true, if r.hovered() { pal().hover } else { pal().accent });
                if r.clicked() {
                    unlock = Some(id);
                }
                continue;
            }
            let (n, cross) = m.crossings(d);
            let on = |s: f64| screen(d.at + n * s);
            let side = (screen(d.at - n.perp()) - screen(d.at)).normalized();
            for (i, pair) in cross.windows(2).enumerate() {
                let [(s0, _), (s1, _)] = pair else { continue };
                if d.locked.iter().any(|l| l.segment == i) {
                    let at = on((s0 + s1) / 2.0) + side * 14.0;
                    let r = ui.interact(
                        Rect::from_center_size(at, vec2(18.0, 20.0)),
                        ui.scope_id().with(("shown lock", id, i)),
                        Sense::click(),
                    );
                    if r.hovered() {
                        self.over_dimension_control = true;
                    }
                    let name = tf("Locked segment {}", &[&(i + 1).to_string()]);
                    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, true, name.clone()));
                    padlock(&p, at, true, if r.hovered() { pal().hover } else { pal().muted });
                    if r.clicked() {
                        unlocked.push((id, i));
                    }
                }
            }
        }
        for (id, i) in unlocked {
            let Some(Element::Dimension(d)) = self.session.model.elements.get(id) else { continue };
            let segments: Vec<usize> = d.locked.iter().map(|l| l.segment).filter(|&s| s != i).collect();
            self.run("dimension_constraint", json!({"id": id, "locked": segments}));
        }
        if let Some(id) = unlock {
            self.run("delete", json!({"ids": [id]}));
        }
        // Align's offer, while its tool is on.
        let Some(lock) = self.drawing.align_lock.filter(|_| matches!(self.tool, Tool::Align(_))) else { return };
        let at = screen((lock.line.0 + lock.line.1) * 0.5) + vec2(12.0, -12.0);
        let r = ui.interact(Rect::from_center_size(at, vec2(16.0, 18.0)), ui.scope_id().with("align lock"), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, false, t("Lock alignment")));
        padlock(&p, at, false, if r.hovered() { pal().hover } else { pal().accent });
        if r.clicked() {
            let (a, b) = (lock.reference, lock.line);
            let mut params = json!({"id": lock.id, "reference": [point(a.0), point(a.1)], "line": [point(b.0), point(b.1)], "lock": true});
            if let Some(to) = lock.to {
                params["to"] = json!(to);
            }
            if self.run("align", params).is_some() {
                self.drawing.align_lock = None;
            }
        }
    }

    /// The selected wall's length as a temporary dimension beside it, as Revit shows one; a door's or a window's two,
    /// to the ends of its wall. A click on a number types a new length: a wall's end moves (the walls joined there
    /// follow), an opening slides along its wall.
    fn temporary_dimension(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, shown: (&Drawing, Place), key: Id) {
        self.over_dimension_control = false;
        // Editing a dimension's references, a click on its line is for what it measures to: its number and its padlocks wait.
        if self.dimension_refs_edit.is_some() {
            return;
        }
        self.witnesses_track();
        let &[id] = self.selection.as_slice() else {
            // A sketched roof edge's numbers keep what is being typed, with no element selected.
            if self.sketch.is_none() {
                self.dim_edit = None;
            }
            return;
        };
        if self.tool != Tool::Modify || self.canvas.drag.is_some() || self.canvas.grip.is_some() || self.drawing.grip.is_some() {
            return;
        }
        // A sweep or a reveal picked shows none of its wall's.
        if self.sweep_sel.or(self.reveal.sel).is_some() {
            self.dim_edit = None;
            return;
        }
        match m.elements.get(id) {
            Some(Element::Door(o) | Element::Window(o)) => return self.opening_dimension(ui, m, v, rect, id, o),
            Some(e @ (Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) | Element::Component(_))) => {
                return self.standing_dimension(ui, m, v, rect, id, e);
            }
            Some(Element::Dimension(d)) => return self.dimension_constraints(ui, m, v, rect, key, id, d),
            Some(Element::ModelGroup(_) | Element::DetailGroup(_)) => {
                if let Some(array) = bimcraft_core::array::of_group(m, id) {
                    return self.array_controls(ui, m, v, rect, array);
                }
            }
            _ => {}
        }
        let Some(w) = m.wall(id) else { return };
        if w.arc == 0.0 {
            self.wall_witnesses(ui, m, v, rect, id, shown);
            return;
        }
        let (a, b) = (pos(rect.min, v.px(w.start)), pos(rect.min, v.px(w.end)));
        let along = b - a;
        if along.length() < 24.0 {
            return;
        }
        let u = along / along.length();
        // On the side away from the middle of the view: outside, for an outside wall.
        let n = vec2(u.y, -u.x);
        let n = if (a + along / 2.0 + n - rect.center()).length() < (a + along / 2.0 - n - rect.center()).length() { -n } else { n };
        let off = (m.thickness(w) / 2.0 * v.scale) as f32 + 18.0;
        let stroke = Stroke::new(1.0, pal().accent);
        let p = ui.painter_at(rect);
        let axis = Axis::of(w);
        let length = axis.length();
        // Along a curved wall, an arc round its outside; its number at the arc's middle.
        let middle = if axis.centre().is_some() {
            // Turning left, its left is in toward the centre: outside, to its right.
            let side = w.arc.signum();
            let along_arc = |px: f32| axis.points(0.0, length, -side * f64::from(px) / v.scale).into_iter().map(|q| pos(rect.min, v.px(q)));
            p.add(Shape::line(along_arc(off).collect(), stroke));
            for s in [0.0, length] {
                let (i, o) = (axis.at(s, -side * f64::from(off - 10.0) / v.scale), axis.at(s, -side * f64::from(off + 4.0) / v.scale));
                p.line_segment([pos(rect.min, v.px(i)), pos(rect.min, v.px(o))], stroke);
            }
            pos(rect.min, v.px(axis.at(length / 2.0, -side * f64::from(off + 11.0) / v.scale)))
        } else {
            dimension_line(&p, a, b, n, off)
        };
        let text = m.length(length);
        let size = p.layout_no_wrap(text.clone(), FontId::proportional(12.0), pal().accent).size() + vec2(10.0, 4.0);
        let number = Rect::from_center_size(middle, size);
        if let Some(typed) = self.dimension_number(ui, number, (id, 0), &text) {
            match typed.map(|t| (m.units.parse(&t), t)) {
                Some((Some(len), _)) if len > 0.0 => {
                    self.run("wall_length", json!({"id": id, "value": len}));
                }
                Some((_, typed)) => {
                    self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() }
                }
                None => {}
            }
        }
    }

    /// The listening dimensions of a shape being drawn, with the cursor at `next`: a rectangle's width and height by
    /// their sides, a radius, an angle or a reach by the cursor, each as typed once something is; else the length
    /// from the last point, as a line's. The number Tab is on is boxed.
    fn shape_dimensions(&self, sc: &Scene, chain: &[P2], next: P2) {
        let names = bimcraft_core::draw::numbers(self.shape(), chain.len());
        let field = self.drawing.field.min(names.len().saturating_sub(1));
        for (i, (at, text)) in self.shape_texts(sc.m, chain, next).into_iter().enumerate() {
            let q = sc.screen(at) + vec2(12.0, -12.0);
            if !names.is_empty() && self.drawing.armed && i == field {
                selection_box(sc.p, q, Align2::LEFT_BOTTOM, &text);
            } else {
                tag(sc.p, q, Align2::LEFT_BOTTOM, text);
            }
        }
    }

    /// The line or wall being drawn: its length and its angle from east — the angle a typed number places — the field
    /// that takes the digits boxed, and which numbers are typed.
    pub(crate) fn line_reading(&self, m: &Model, chain: &[P2], next: P2) -> Option<Reading> {
        let &last = chain.last()?;
        let (len, ang) = self.typed_texts();
        let focus = self.drawing.armed.then_some(self.drawing.field.min(1));
        // The field in hand shows its digits alone, as a text field does; a number that is locked and now out of hand keeps
        // its unit, so a dimmed 1500 cannot be read as the wrong kind of number.
        let len = if len.is_empty() {
            m.with_unit(last.dist(next))
        } else if focus == Some(0) {
            len.to_string()
        } else {
            m.units.parse(len).map_or_else(|| len.to_string(), |v| m.with_unit(v))
        };
        // Degrees from east, the convention the field and its reference arc use, so the number in the pill is the number
        // to type. It showed the corner the chain turns at, which a typed angle could not reproduce.
        let ang = if ang.is_empty() {
            degrees(snap::ruler(last, next).angle)
        } else if focus == Some(1) {
            ang.to_string()
        } else {
            format!("{}°", ang)
        };
        Some(Reading {
            len,
            ang,
            focus,
            caret: self.drawing.armed
                && !self.drawing.selected
                && (!self.typed_length.trim().is_empty() || !self.drawing.other.trim().is_empty()),
            len_locked: !self.typed_texts().0.is_empty(),
            ang_locked: !self.typed_texts().1.is_empty(),
        })
    }

    /// What [`BimApp::shape_dimensions`] says, and where (a model point each).
    pub(crate) fn shape_texts(&self, m: &Model, chain: &[P2], next: P2) -> Vec<(P2, String)> {
        let shape = self.shape();
        let names = bimcraft_core::draw::numbers(shape, chain.len());
        // The radius by the cursor, or as typed.
        if shape == draw::Shape::Fillet {
            return match self.fillet_radius_at(next).filter(|_| self.filleting()) {
                _ if !self.typed_length.is_empty() && self.filleting() => vec![(next, format!("R {} (Enter)", self.typed_length.trim()))],
                Some(r) => vec![(next, format!("R {}", m.with_unit(r)))],
                None => Vec::new(),
            };
        }
        if names.is_empty() {
            // The length and the angle, both shown while a segment is drawn: the field that takes the digits is the one
            // in brackets, and `line_reading` is what the pill draws, so the two cannot say different things.
            let Some(reading) = self.line_reading(m, chain, next) else { return Vec::new() };
            return vec![(next, reading.text())];
        }
        let now = bimcraft_core::draw::reading(shape, chain, next);
        let field = self.drawing.field.min(names.len() - 1);
        let places: Vec<P2> = match (shape, chain) {
            (draw::Shape::Rectangle, &[a]) => vec![(a + P2(next.0, a.1)) * 0.5, (P2(next.0, a.1) + next) * 0.5],
            _ => vec![next],
        };
        let mut out = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let typed = if i == field { &self.typed_length } else { &self.drawing.other };
            let shown = match now.get(i) {
                _ if !typed.is_empty() => typed.trim().to_string(),
                Some(v) if *name == "Angle" => degrees(*v),
                Some(v) if *name == "Radius" => format!("R {}", m.with_unit(*v)),
                Some(v) => m.with_unit(*v),
                None => continue,
            };
            out.push((places.get(i).copied().unwrap_or(next), shown));
        }
        out
    }

    /// A selected door's or window's two temporary dimensions: how far its middle stands from the faces of the walls
    /// meeting its wall either side of it, or its wall's ends. Typing one moves it along the wall; the other follows.
    fn opening_dimension(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, id: Id, o: &bimcraft_core::model::Opening) {
        let Some((start, end)) = m.opening_span(o) else { return };
        let p = ui.painter_at(rect);
        for (n, (middle, text, _)) in opening_dimensions(&p, m, v, o).into_iter().enumerate() {
            let size = p.layout_no_wrap(text.clone(), FontId::proportional(12.0), pal().accent).size() + vec2(10.0, 4.0);
            let Some(typed) = self.dimension_number(ui, Rect::from_center_size(middle, size), (id, n), &text) else { continue };
            match typed.map(|t| (m.units.parse(&t), t)) {
                Some((Some(len), _)) if (0.0..=end - start).contains(&len) => {
                    let offset = if n == 0 { start + len } else { end - len };
                    if (offset - o.offset).abs() > 1e-6 {
                        self.run("modify", json!({"id": id, "offset": offset}));
                    }
                }
                Some((Some(_), _)) => {
                    self.status = Status { text: t("the opening has to stay on its wall").into(), error: true, folders: Vec::new() }
                }
                Some((None, typed)) => {
                    self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() }
                }
                None => {}
            }
        }
    }

    /// A selected column's or component's temporary dimensions: how far it stands from the nearest wall or grid on each
    /// side along x and y. Typing one moves it, the others follow.
    fn standing_dimension(&mut self, ui: &mut Ui, m: &Model, v: &View, rect: Rect, id: Id, e: &Element) {
        let p = ui.painter_at(rect);
        for (n, middle, text, c) in standing_dimensions(&p, m, v, e) {
            let size = p.layout_no_wrap(text.clone(), FontId::proportional(12.0), pal().accent).size() + vec2(10.0, 4.0);
            let Some(typed) = self.dimension_number(ui, Rect::from_center_size(middle, size), (id, n), &text) else { continue };
            match typed.map(|t| (m.units.parse(&t), t)) {
                Some((Some(len), _)) if len >= 0.0 => {
                    let by = c.toward * (c.distance - len);
                    if by.length() > 1e-6 {
                        self.run("move", json!({"ids": [id], "by": point(by)}));
                    }
                }
                Some((_, typed)) => {
                    self.status = Status { text: tf("`{}` is not a length", &[typed.trim()]), error: true, folders: Vec::new() }
                }
                None => {}
            }
        }
    }

    /// What the tool would do at pixel `q`: a chain's next segment, the room a click would bound,
    /// where a move, turn or mirror puts the selection, the line Align or Offset would use.
    /// The preview of what a click would make, in a view that isn't a plan (a drafting view): its own key, in its own
    /// coordinates. `preview` itself, with a scene of that view.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn preview_in(
        &self,
        p: &Painter,
        m: &Model,
        d: &Shown,
        v: &View,
        level: Id,
        key: Id,
        q: (f32, f32),
        hovered: Option<Id>,
        shift: bool,
    ) {
        let sc = Scene { p, m, d, place: d.place, level, key, v };
        self.preview(&sc, q, hovered, shift);
    }

    /// A drag in a view that isn't a plan (a drafting view): from an element it moves the selection, from empty paper it boxes
    /// what it covers, as a plan's drag does; the ghost and the box are drawn as the plan draws them. True when the drag was
    /// taken this frame (so a click need not be read as well).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn flat_drag(
        &mut self,
        p: &Painter,
        m: &Model,
        d: &Shown,
        v: &View,
        level: Id,
        rect: Rect,
        response: &Response,
        ui: &Ui,
        local: Option<(f32, f32)>,
    ) -> bool {
        let mut taken = false;
        // A release the view never saw (outside it, or the window) leaves no drag behind to swallow the next clicks.
        if !ui.input(|i| i.pointer.primary_down()) && !response.drag_stopped() {
            self.canvas.drag = None;
        }
        if response.drag_started_by(PointerButton::Primary)
            && self.note_grip.is_none()
            && self.tool == Tool::Modify
            && self.image_grip.is_none()
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            let o = (o.x - rect.min.x, o.y - rect.min.y);
            self.canvas.prior = None;
            self.canvas.drag = Some(match d.pick(o, PICK) {
                Some(id) => {
                    self.grab(id);
                    Drag::Move { base: self.snap_point(m, level, v, o, &[], false) }
                }
                None => Drag::Box(o),
            });
            taken = true;
        }
        // What the drag would do, drawn as the plan draws it.
        if let (Some(Drag::Move { base }), Some(q)) = (self.canvas.drag, local) {
            let square = ui.input(|i| i.modifiers.shift) || self.constrain;
            let by = self.dragged(m, level, v, base, q, &self.selection, square);
            let (a, b) = (v.px(base), v.px(base + by));
            if let Some(note) = self.moving_note(m, by) {
                ghost(p, Place::at(rect.min), &render::sketch(m, *v, m.next_id, &note), &[m.next_id], &|q| q);
            } else {
                ghost(p, d.place, d, &self.selection, &|q| q + vec2(b.0 - a.0, b.1 - a.1));
            }
            taken = true;
        } else if let (Some(Drag::Box(from)), Some(q)) = (self.canvas.drag, local) {
            p.extend(box_shapes(rect, from, q));
            taken = true;
        }
        // The pointer as the plan reads it when a drag ends: where it was let go, in or out of the view.
        let at = ui.input(|i| i.pointer.latest_pos()).map(|p| (p.x - rect.min.x, p.y - rect.min.y));
        if response.drag_stopped()
            && let (Some(drag), Some(q)) = (self.canvas.drag.take(), at)
            && self.finish_drag()
        {
            match drag {
                Drag::Move { base } => {
                    let square = ui.input(|i| i.modifiers.shift) || self.constrain;
                    let by = self.dragged(m, level, v, base, q, &self.selection, square);
                    if by.length() > 0.0 && !self.move_point(by) {
                        self.run("move", json!({"ids": self.selection, "by": point(by)}));
                    }
                }
                Drag::Box(from) => {
                    let found = crate::groups::picks(m, &d.in_box(from, q, q.0 < from.0), None, None, true);
                    self.pick_up(found, click_modifiers(ui));
                }
                // A camera's mark and a dimension's witness grips to model elements are a plan's, never a drafting view's.
                Drag::Camera(_) | Drag::Witness { .. } | Drag::WitnessGap { .. } => {}
            }
            taken = true;
        }
        taken
    }

    fn preview(&self, sc: &Scene, q: (f32, f32), hovered: Option<Id>, shift: bool) {
        let (p, m, v, level, key) = (sc.p, sc.m, sc.v, sc.level, sc.key);
        let origin = p.clip_rect().min;
        let cursor = pos(origin, q);
        let refined = self.refined_guides();
        let stroke = Stroke::new(2.0, canvas_pal().accent);
        let thin = Stroke::new(1.0, canvas_pal().accent);
        let label = |at: Pos2, text: String| tag(p, at + vec2(12.0, -12.0), Align2::LEFT_BOTTOM, text);
        let dashed = |a: Pos2, b: Pos2| p.extend(Shape::dashed_line(&[a, b], thin, 8.0, 4.0));
        // An element a click would add, drawn as the plan would draw it.
        // What a dimension or a tag made here says it is in: the plan view, when the plan on screen is one.
        let in_view = || m.plan_view(key).map(|_| m.guid(key));
        let sketched = |e: &Element| ghost(p, Place::at(origin), &render::sketch(m, *v, m.next_id, e), &[m.next_id], &|pt| pt);
        let ghost_of = |ids: &[Id], f: &dyn Fn(Pos2) -> Pos2| ghost(p, sc.place, sc.d, ids, f);
        // A group selected is shown by its members, which own its lines.
        let moving = self.moving();
        let picked = self.pattern_lines();
        // While sketching, the lines picked are what moves.
        let ghost = |f: &dyn Fn(Pos2) -> Pos2| match &self.sketch {
            Some(sk) => sk.paint_ghost(p, |q| f(sc.screen(q))),
            None => match &picked {
                Some(of) => crate::pattern_pick::paint_within(p, sc.place, sc.d, of, thin, f),
                None => ghost_of(&moving, f),
            },
        };
        let chain = match &self.tool {
            Tool::PickNewHost if self.rehosting_component() => {
                match self.rehost_in_plan(hovered, v.mm(q)).and_then(|params| self.rehost_ghost(&params)) {
                    Ok(ghost) => sketched(&Element::Component(ghost.component)),
                    Err(error) => label(cursor, error),
                }
                return;
            }
            Tool::PickNewHost => {
                match self.rehost_params(hovered, v.mm(q), SNAP / v.scale).and_then(|params| self.rehost_preview(&params)) {
                    Ok(scratch) => {
                        if let Some(&id) = self.selection.first()
                            && let Some(e) = scratch.elements.get(id)
                        {
                            sketched(e);
                            if let Element::Door(o) | Element::Window(o) = e {
                                for (at, text, _) in opening_dimensions(p, &scratch, v, o) {
                                    tag(p, at, Align2::CENTER_CENTER, text);
                                }
                            }
                        }
                    }
                    Err(error) => label(cursor, error),
                }
                return;
            }
            Tool::Wall(chain) | Tool::Railing(chain) | Tool::Mass(chain) | Tool::DetailLine(chain) | Tool::SketchLine(chain) => {
                chain.as_slice()
            }
            Tool::SketchPick | Tool::SketchPickRoof => &[],
            // What a click would paste, its middle at the cursor.
            Tool::Paste => {
                if let (Some(ps), Some(frame)) = (&self.pasting, bimcraft_core::clipboard::Frame::of(m, key)) {
                    paste_ghost(p, origin, v, ps, &frame, self.found(sc, q, &[], false));
                }
                return;
            }
            // The group a click would place.
            Tool::DetailGroup => {
                for e in self.group_at(m, key, self.found(sc, q, &[], false)) {
                    sketched(&e);
                }
                return;
            }
            Tool::ModelGroup => {
                for e in self.model_group_at(m, level, self.found(sc, q, &[], false)) {
                    sketched(&e);
                }
                return;
            }
            &Tool::RepeatingDetail(Some(a)) => {
                if let Some(e) = self.repeat_to(m, key, a, self.found(sc, q, &[a], shift)) {
                    sketched(&e);
                }
                return;
            }
            Tool::RepeatingDetail(None) => &[],
            Tool::ExtrusionRoof(pts) if pts.len() < 2 => pts.as_slice(),
            // The roof a click would make, swept across to the cursor.
            Tool::ExtrusionRoof(pts) => {
                let mut with = pts.clone();
                with.push(self.found(sc, q, pts, false));
                if let Ok(r) = self.extrusion_roof(m, level, &with) {
                    sketched(&Element::Roof(r));
                }
                return;
            }
            // The edge a click would slope, or leave without a slope.
            Tool::RoofEdge { .. } => {
                if let Some((id, i)) = m.roof_edge(level, v.mm(q), f64::from(PICK) / v.scale)
                    && let Some(Element::Roof(r)) = m.elements.get(id)
                    && let Some((a, b)) = r.edges().nth(i)
                {
                    p.line_segment([sc.screen(a), sc.screen(b)], Stroke::new(4.0, pal().accent));
                }
                return;
            }
            Tool::Stair(pts) | Tool::Ramp(pts) if pts.is_empty() => &[],
            // The stair or the ramp a click would make, and how far up its first run goes.
            Tool::Stair(pts) | Tool::Ramp(pts) => {
                let ramp = matches!(self.tool, Tool::Ramp(_));
                let mut with = pts.clone();
                with.push(self.found(sc, q, pts, shift));
                if let Ok((e, _)) = self.flight(m, level, &with, ramp) {
                    sketched(&e);
                    let first = match &e {
                        // Along a line: the risers drawn, of those it needs to reach its top level.
                        // Along a line: the risers drawn, of those it needs to reach its top (its top level, or the
                        // height asked), and how high the last of them climbs.
                        Element::Stair(st) if !st.path.is_empty() => {
                            let height = top_params(m, level, self.stair_top, &self.stair_height)
                                .ok()
                                .and_then(|p| p["height"].as_f64())
                                .unwrap_or(st.height);
                            let whole = Stair { top_offset: 0.0, height, ..st.clone() };
                            let (full, each, _) = m.flight(&whole);
                            let drawn = bimcraft_core::stairs::drawn_risers(m, &whole).clamp(1, full.max(1));
                            Some(tf("Step {} of {} - {}", &[&drawn.to_string(), &full.to_string(), &m.with_unit(f64::from(drawn) * each)]))
                        }
                        Element::Stair(st) => {
                            st.landings.first().map(|l| tf("{} of {} risers", &[&l.at.to_string(), &m.flight(st).0.to_string()]))
                        }
                        Element::Ramp(r) => {
                            let target = top_params(m, level, self.ramp_top, &self.ramp_height)
                                .ok()
                                .map(|p| {
                                    let tl = p["top_level"].as_u64().map(|t| m.guid(t));
                                    let (b, t) = m.span(m.guid(level), 0.0, tl, p["height"].as_f64().unwrap_or(0.0));
                                    t - b
                                })
                                .unwrap_or(0.0);
                            let up = bimcraft_core::ramps::path_rise(r);
                            Some(tf("{} of {} up, at {}", &[&m.with_unit(up), &m.with_unit(target), &self.ramp_slope]))
                        }
                        _ => None,
                    };
                    let along = matches!(&e, Element::Stair(st) if !st.path.is_empty()) || matches!(&e, Element::Ramp(_));
                    if let Some(text) = first.filter(|_| with.len() == 2 || along) {
                        label(cursor, text);
                    }
                    // What the project's building code would say of the stair as it would be made: under the cursor.
                    if let Element::Stair(st) = &e {
                        let outside = bimcraft_core::codes::stair_findings(m, st);
                        let named: Vec<&str> = outside.iter().take(3).map(|f| crate::codes::rule_label(f.rule)).collect();
                        let overlap = bimcraft_core::stairs::crowded(m, st).map(|by| crate::codes::overlap_label(m, by));
                        let (said, color) = match outside.len() {
                            0 if overlap.is_some() => (String::new(), crate::codes::OUTSIDE),
                            0 => (t("Inside the rules").to_string(), pal().muted),
                            1 => (format!("{}: {}", t("Outside 1 rule"), named.join(", ")), crate::codes::OUTSIDE),
                            n => (format!("{}: {}", tf("Outside {} rules", &[&n.to_string()]), named.join(", ")), crate::codes::OUTSIDE),
                        };
                        let said = [Some(said).filter(|s| !s.is_empty()), overlap].into_iter().flatten().collect::<Vec<_>>().join("; ");
                        crate::codes::say_at(p, cursor + vec2(18.0, 22.0), Align2::LEFT_TOP, said, color);
                        // The nearest stair that fits, offered: Tab takes its riser, tread and width.
                        if !outside.is_empty() && st.sketch.is_empty() {
                            let locks = bimcraft_core::codes::Locks { landings: true, ..Default::default() };
                            if let Some(best) =
                                bimcraft_core::codes::solve(m, st, locks).into_iter().next().filter(|b| b.findings.is_empty())
                            {
                                let tip = tf(
                                    "Tab: {} risers of {}, treads {}",
                                    &[&best.risers.to_string(), &m.with_unit(best.riser), &m.with_unit(best.tread)],
                                );
                                p.text(cursor + vec2(18.0, 38.0), Align2::LEFT_TOP, tip, FontId::proportional(11.5), pal().accent);
                                self.stair_offer.set(Some((best.riser, best.tread, best.width)));
                            }
                        } else {
                            self.stair_offer.set(None);
                        }
                    }
                }
                return;
            }
            Tool::Grid(_)
            | Tool::ReferencePlane(_)
            | Tool::RoomSeparator(_)
            | Tool::Run(_, None)
            | Tool::Move(_)
            | Tool::Copy(_)
            | Tool::Section(None)
            | Tool::DetailView(None)
            | Tool::RevisionRegion(None)
            | Tool::ScopeBox(None)
            | Tool::Shaft(None)
            | Tool::PatternCorner(None)
            | Tool::SlopeArrow(None)
            | Tool::Measure(_)
            | Tool::Grade(..)
            | Tool::LabelContours(..) => start_of(&self.tool),
            // Interpolate Point: the points picked, each with the ground's height there; the line through the two; and
            // beside the cursor the height a click would give the new point, read where the click lies along that line.
            Tool::InterpolatePoint(_, picked) => {
                let ground = bimcraft_core::site::ground::Ground::read(m, None);
                let to = self.found(sc, q, picked, shift);
                for (i, a) in picked.iter().enumerate() {
                    p.circle_filled(sc.screen(*a), 4.0, canvas_pal().accent);
                    if let Some(z) = ground.height(*a) {
                        label(sc.screen(*a), format!("{}: {}", i + 1, m.length(z)));
                    }
                }
                match picked.as_slice() {
                    [a] => dashed(sc.screen(*a), sc.screen(to)),
                    [a, b] => {
                        p.line_segment([sc.screen(*a), sc.screen(*b)], stroke);
                        let along = *b - *a;
                        if let (Some(za), Some(zb), true) = (ground.height(*a), ground.height(*b), along.dot(along) > 1e-9) {
                            let part = (to - *a).dot(along) / along.dot(along);
                            dashed(sc.screen(*a + along * part), sc.screen(to));
                            p.circle_stroke(sc.screen(to), 4.0, stroke);
                            label(cursor, tf("New point: {}", &[&m.length(za + (zb - za) * part)]));
                        }
                    }
                    _ => {}
                }
                return;
            }
            // A member with no start shows none; with one, the member itself, below.
            Tool::Member(pl) if pl.start.is_none() => start_of(&self.tool),
            // Curb's edges: the edges a click would take, lit.
            Tool::CurbEdges(remove) => {
                let found = self.curb_edges_at(sc.v.mm(q), 2.0 * f64::from(PICK) / sc.v.scale, *remove);
                for (a, b) in found.into_iter().flat_map(|x| x.lines) {
                    p.line_segment([sc.screen(a), sc.screen(b)], egui::Stroke::new(4.0, canvas_pal().accent));
                }
                return;
            }
            // Ground Height: what the ground reads under the cursor, beside it.
            Tool::GroundHeight => {
                if let Some(text) = self.ground_reading(sc.v.mm(q)) {
                    label(cursor, text);
                }
                return;
            }
            // The point a click would add, and how high above the level it would be; Add or Remove Point rings one it
            // would take off instead.
            Tool::AddPoint | Tool::AddRemovePoint => {
                if self.tool == Tool::AddRemovePoint {
                    let q = sc.v.mm(q);
                    let reach = 2.0 * f64::from(PICK) / sc.v.scale;
                    let hit = self.floor_selected().and_then(|(_, f)| {
                        f.shape.points.iter().map(|x| x.at).filter(|x| x.dist(q) <= reach).min_by(|a, b| a.dist(q).total_cmp(&b.dist(q)))
                    });
                    if let Some(at) = hit {
                        p.circle_stroke(sc.screen(at), 6.0, stroke);
                        return;
                    }
                }
                let to = self.shape_found(sc, q, &[], shift);
                p.circle_stroke(sc.screen(to), 4.0, stroke);
                if let Some(z) = self.landing_height(to) {
                    label(cursor, m.length(z));
                }
                return;
            }
            // The split line a click would make, and how high its end would be.
            &Tool::AddSplitLine(Some(start)) => {
                let to = self.shape_found(sc, q, &[start], shift);
                p.line_segment([sc.screen(start), sc.screen(to)], stroke);
                if let Some(z) = self.landing_height(to) {
                    label(cursor, m.length(z));
                }
                return;
            }
            // Where a split line would start, and how high.
            Tool::AddSplitLine(None) => {
                let to = self.shape_found(sc, q, &[], shift);
                p.circle_stroke(sc.screen(to), 4.0, stroke);
                if let Some(z) = self.landing_height(to) {
                    label(cursor, m.length(z));
                }
                return;
            }
            // The section a click would end, and the elevation a click would place.
            &Tool::Section(Some(start)) => {
                let end = self.found(sc, q, &[start], shift);
                sketched(&Element::Section(Section {
                    name: m.free_view_name("Section", true),
                    type_name: None,
                    number: None,
                    level_heads: Default::default(),
                    start,
                    end,
                    near: None,
                    depth: None,
                    crop: None,
                    crop_visible: true,
                    annotation_crop: None,
                    reference: None,
                    mark: None,
                    graphics: Default::default(),
                    underlay: None,
                    scope_box: None,
                    label_offset: [0.0, 0.0],
                    target: None,
                }));
                return;
            }
            Tool::Elevation => {
                let at = round(v.mm(q));
                if let Some(line) = hovered.and_then(|id| bimcraft_core::elevation::reference(m, id, at))
                    && let Some((start, end)) = bimcraft_core::elevation::new_line(line, bimcraft_core::elevation::place(line, at))
                {
                    let name = m.free_view_name(m.language.word("Elevation"), true);
                    let reference = Some([line.0, line.1]);
                    // The edge it would look at, and the mark where it would stand.
                    p.line_segment([sc.screen(line.0), sc.screen(line.1)], stroke);
                    sketched(&Element::Elevation(Section {
                        name,
                        type_name: None,
                        number: None,
                        level_heads: Default::default(),
                        start,
                        end,
                        near: None,
                        depth: None,
                        crop: None,
                        crop_visible: true,
                        annotation_crop: None,
                        reference,
                        mark: None,
                        graphics: Default::default(),
                        underlay: None,
                        scope_box: None,
                        label_offset: [0.0, 0.0],
                        target: None,
                    }));
                }
                return;
            }
            Tool::Room => {
                // The room a click would get in this view's phase, resolved
                // as the view shows it: in an Existing plan the partition
                // and rooms of New Construction do not divide the space
                // yet, and reading the last phase's lines marked one of
                // those rooms instead of the whole area standing there.
                let phase = self.graphics_shown().phase.filter(|phase| m.phases.contains(phase));
                if let Some(g) = geom::region_at(&m.room_lines_at_phase(level, m.room_area, phase.as_deref()), v.mm(q), TOL) {
                    p.add(Shape::closed_line(g.outer.iter().map(|pt| sc.screen(*pt)).collect(), stroke));
                    let (area, unit) = m.area(g.area());
                    label(cursor, format!("{area:.2} {unit}"));
                }
                return;
            }
            Tool::Area | Tool::AreaWalls => {
                if let Some(text) = self.area_preview(p, |pt| sc.screen(pt), v.mm(q), hovered) {
                    label(cursor, text);
                }
                return;
            }
            &Tool::Scale(step) => {
                use crate::scale::Step;
                let cross = |c: Pos2| {
                    p.circle_stroke(c, 5.0, stroke);
                    p.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], thin);
                    p.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], thin);
                };
                // What it scales, as it would stand, about the point on screen `c`.
                let taken = self.scaled_selection();
                let grown = |c: Pos2, k: f64| ghost_of(&taken, &|pt: Pos2| c + (pt - c) * k as f32);
                match step {
                    Step::Choose => {}
                    Step::Base(k) => {
                        let c = sc.screen(self.found(sc, q, &[], false));
                        cross(c);
                        grown(c, k);
                        label(cursor, format!("{}%", (k * 1e4).round() / 100.0));
                    }
                    Step::First => cross(sc.screen(self.found(sc, q, &[], false))),
                    Step::Second(a) => {
                        let b = self.found(sc, q, &[a], shift);
                        cross(sc.screen(a));
                        p.line_segment([sc.screen(a), sc.screen(b)], stroke);
                        label(cursor, m.length(a.dist(b)));
                    }
                    Step::Length(a, b) => {
                        cross(sc.screen(a));
                        p.line_segment([sc.screen(a), sc.screen(b)], stroke);
                        if let Some((about, k)) = self.scale_typed() {
                            grown(sc.screen(about), k);
                        }
                    }
                }
                return;
            }
            &Tool::Array(step) => {
                use crate::array::Step;
                let cross = |c: Pos2| {
                    p.circle_stroke(c, 5.0, stroke);
                    p.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], thin);
                    p.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], thin);
                };
                let from: Vec<P2> = BimApp::array_from(step).into_iter().collect();
                let at = match step {
                    Step::Path => v.mm(q),
                    _ => self.found(sc, q, &from, shift && !from.is_empty()),
                };
                // A length typed puts the point that far toward the cursor, as a wall's does.
                let at = self.array_aimed(at);
                for a in &from {
                    cross(sc.screen(*a));
                }
                match step {
                    Step::Second(a) => {
                        p.line_segment([sc.screen(a), sc.screen(at)], stroke);
                    }
                    Step::Third(a, b) => {
                        p.line_segment([sc.screen(a), sc.screen(b)], thin);
                        p.line_segment([sc.screen(a), sc.screen(at)], stroke);
                    }
                    Step::Along(_) | Step::Path => {
                        let id = if let Step::Along(id) = step { Some(id) } else { hovered };
                        if let Some(c) = id.and_then(|id| self.array_path(id)) {
                            let pts: Vec<Pos2> = c.samples().iter().map(|(_, q)| sc.screen(*q)).collect();
                            p.add(Shape::line(pts, Stroke::new(2.0, pal().accent)));
                            cross(sc.screen(c.start()));
                        }
                    }
                    _ => {}
                }
                if let Some(pv) = self.array_preview(at, hovered) {
                    let layout = &pv.layout;
                    let ids = bimcraft_core::groups::with_members(m, &self.selection);
                    let motions: Vec<bimcraft_core::array::Rigid> =
                        (1..layout.items().min(ARRAY_GHOSTS)).map(|i| bimcraft_core::array::shown_motion(m, layout, i)).collect();
                    let clip = p.clip_rect().min;
                    let fs: Vec<Box<dyn Fn(Pos2) -> Pos2 + '_>> = motions
                        .iter()
                        .map(|r| {
                            Box::new(move |pt: Pos2| {
                                let mm = v.mm(((pt - clip).x, (pt - clip).y));
                                pos(clip, v.px(r.map(mm)))
                            }) as Box<dyn Fn(Pos2) -> Pos2 + '_>
                        })
                        .collect();
                    ghosts(p, sc.place, sc.d, &ids, &fs);
                    label(cursor, self.array_words(&pv));
                }
                return;
            }
            &Tool::Rotate { centre, start, place } => {
                // Placing the centre, the cross sits where a click would put it, with its snap's marker.
                let at = if place { self.found(sc, q, &[], false) } else { centre };
                let c = sc.screen(at);
                p.circle_stroke(c, 5.0, stroke);
                p.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], thin);
                p.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], thin);
                if place {
                    return;
                }
                // The ray a click would take, snapped, with its marker; or the angle typed.
                let to = self.found(sc, q, &[centre], false);
                let typed = self.typed_angle();
                match (start, typed) {
                    (_, Some(angle)) => {
                        ghost(&turned(c, angle));
                        label(cursor, format!("{}° (Enter)", self.typed_length.trim()));
                    }
                    (Some(from), None) => {
                        let angle = angle_between(centre, from, to, 0.0);
                        p.line_segment([c, sc.screen(from)], thin);
                        p.line_segment([c, sc.screen(to)], stroke);
                        ghost(&turned(c, angle));
                        label(cursor, format!("{}°", (angle * 100.0).round() / 100.0));
                    }
                    (None, None) => {}
                }
                return;
            }
            &Tool::ExportRegion(first) => {
                crate::export::region_band(p, first.map(|a| sc.screen(a)), cursor);
                return;
            }
            Tool::SpecifyPoint => {
                let at = self.found(sc, q, &[], false);
                if let Some(d) = &self.coordinates_dialog {
                    label(sc.screen(at), d.pick_label());
                }
                return;
            }
            &Tool::RotateNorth { centre, start, place } => {
                let at = if place { self.found(sc, q, &[], false) } else { centre };
                let c = sc.screen(at);
                p.circle_stroke(c, 5.0, stroke);
                p.line_segment([c - vec2(8.0, 0.0), c + vec2(8.0, 0.0)], thin);
                p.line_segment([c - vec2(0.0, 8.0), c + vec2(0.0, 8.0)], thin);
                // Project north (up the plan) and true north (the active location's angle), as long arrows from the centre.
                let true_north = m.site().rotation;
                let north = |deg: f64, ink: Color32, label: &str, p: &Painter| {
                    let (sn, cs) = (deg.to_radians() as f32).sin_cos();
                    let dir = vec2(sn, -cs);
                    let tip = c + dir * 96.0;
                    p.line_segment([c, tip], Stroke::new(1.5, ink));
                    let side = vec2(-dir.y, dir.x);
                    p.add(Shape::convex_polygon(
                        vec![tip + dir * 3.0, tip - dir * 8.0 + side * 4.0, tip - dir * 8.0 - side * 4.0],
                        ink,
                        Stroke::NONE,
                    ));
                    tag(p, tip + dir * 14.0, Align2::CENTER_CENTER, label);
                };
                // The point a click would take, snapped, with its marker, whatever the click is for.
                let to = (!place).then(|| self.found(sc, q, &[centre], false));
                let turning = match (place, self.typed_angle()) {
                    (true, _) => None,
                    (false, Some(a)) => Some(a),
                    (false, None) => start.zip(to).map(|(from, to)| angle_between(centre, from, to, 0.0)),
                };
                match turning {
                    Some(angle) => {
                        // As it will be: the model turned, true north turned back; project north stays up.
                        north(0.0, pal().muted, t("Project North"), p);
                        north(true_north - angle, pal().accent, t("True North"), p);
                        if let Some(from) = start {
                            p.line_segment([c, sc.screen(from)], thin);
                            p.line_segment([c, cursor], stroke);
                        }
                        let everything: Vec<Id> = sc.d.owners.iter().flatten().copied().collect::<HashSet<_>>().into_iter().collect();
                        ghost_of(&everything, &turned(c, angle));
                        let typed = if self.typed_length.is_empty() { String::new() } else { " (Enter)".into() };
                        label(cursor, format!("{}°{typed}", (angle * 100.0).round() / 100.0));
                    }
                    None => {
                        north(0.0, pal().muted, t("Project North"), p);
                        north(true_north, pal().accent, t("True North"), p);
                    }
                }
                return;
            }
            &Tool::Mirror { draw, start } => {
                let axis = match (draw, start) {
                    (false, _) if self.sketch.is_some() => {
                        let hit = self.sketch.as_ref().and_then(|sk| sk.line_at(v.mm(q), f64::from(PICK) / v.scale));
                        self.sketch_axis(m, hit, hovered, v.mm(q)).map(|(a, b)| (sc.screen(a), sc.screen(b)))
                    }
                    (false, _) => hovered.and_then(|id| nearest_line(m, id, v.mm(q))).map(|(a, b)| (sc.screen(a), sc.screen(b))),
                    (true, Some(a)) => Some((sc.screen(a), sc.screen(self.found(sc, q, &[a], shift)))),
                    (true, None) => None,
                };
                if let Some((a, b)) = axis.filter(|(a, b)| a.distance(*b) > 1.0) {
                    dashed(a, b);
                    ghost(&mirrored(a, b));
                }
                return;
            }
            // The callout a second click would make, and what it would read.
            &Tool::FramingCallout(Some((host, a))) => {
                let b = round(v.mm(q));
                let said = || {
                    bimcraft_core::truss::callout::text(m, host, [a, b]).or_else(|| {
                        let f = bimcraft_core::framing::tags::framing(m, host)?;
                        Some(bimcraft_core::framing::tags::callout_text(m, &f, [a, b]))
                    })
                };
                if a.dist(b) * v.scale >= 6.0
                    && let Some(said) = said()
                {
                    p.line_segment([sc.screen(a), sc.screen(b)], stroke);
                    label(cursor, said);
                }
                return;
            }
            // The member a click would tag, and what its tag would read.
            Tool::FramingTag => {
                if let Some((_, f, key)) = framing_member_at(m, hovered, v.mm(q), v.scale)
                    && let Some(member) = bimcraft_core::framing::tags::member(&f, &key)
                {
                    let ring = f.ring(member).into_iter().map(|c| sc.screen(c)).collect();
                    p.add(Shape::closed_line(ring, Stroke::new(3.0, canvas_pal().hover)));
                    label(cursor, bimcraft_core::framing::tags::member_text(m, &f, member));
                }
                return;
            }
            Tool::Align(reference) => {
                if let Some((a, b)) = reference {
                    // The reference, drawn on past its ends.
                    let (a, b) = (sc.screen(*a), sc.screen(*b));
                    let u = (b - a).normalized() * 2000.0;
                    dashed(a - u, b + u);
                }
                if let Some((_, line, _)) =
                    alignment_pick(m, key, self.sketch.as_ref(), *reference, hovered, v.mm(q), 2.0 * f64::from(PICK) / v.scale)
                {
                    p.line_segment([sc.screen(line.0), sc.screen(line.1)], Stroke::new(4.0, canvas_pal().hover));
                }
                return;
            }
            Tool::Split => {
                if hovered.is_some() {
                    let at = sc.screen(self.found(sc, q, &[], false));
                    p.line_segment([at - vec2(0.0, 9.0), at + vec2(0.0, 9.0)], stroke);
                    p.line_segment([at - vec2(9.0, 0.0), at + vec2(9.0, 0.0)], stroke);
                }
                return;
            }
            // The copy a click would make, on the cursor's side: of a wall, a detail line or a sketch line.
            Tool::Offset => {
                let d = m.units.parse(&self.offset).filter(|d| *d > 0.0);
                let at = v.mm(q);
                let line = match &self.sketch {
                    Some(sk) => sk.line_at(at, f64::from(PICK) / v.scale).and_then(|i| sk.lines.get(i)).map(|l| l.curve.clone()),
                    None => hovered.filter(|id| draw::drafted(m, *id)).and_then(|id| draw::element_curve(m, id)),
                };
                if let (Some(c), Some(d)) = (line, d) {
                    if let Some(copy) = bimcraft_core::draw::pick(&c, at, d) {
                        let pts: Vec<Pos2> = copy.points().into_iter().map(|pt| sc.screen(pt)).collect();
                        p.extend(Shape::dashed_line(&pts, stroke, 8.0, 4.0));
                    }
                } else if let (Some(w), Some(d)) = (hovered.and_then(|id| m.wall(id)).filter(|w| w.arc == 0.0), d) {
                    let n = (w.end - w.start).unit().perp();
                    let by = n * if (at - w.start).dot(n) >= 0.0 { d } else { -d };
                    p.extend(Shape::dashed_line(&[sc.screen(w.start + by), sc.screen(w.end + by)], stroke, 8.0, 4.0));
                }
                return;
            }
            // The references and endpoints picked, the one under the cursor, else the dimension a click places.
            Tool::Dimension(mode, refs) => {
                let candidate = self
                    .dimension_reference_hover
                    .filter(|(id, _)| Some(*id) == hovered)
                    .map(|(_, r)| r)
                    .or_else(|| dimension_choice(m, refs, hovered, v.mm(q), 2.0 * f64::from(PICK) / v.scale, self.dim_prefer));
                // Each picked one's own line in the accent, dashes where none is drawn. The one under the pointer is lit over the
                // plan (`dimension_reference_highlight`), and here in a view that has none of that (a drafting view).
                let lit = self.dimension_reference_preview.is_some();
                let under = candidate.iter().filter(|r| r.point.is_some() || !lit).map(|r| (r, canvas_pal().hover));
                for (r, ink) in refs.iter().map(|r| (r, canvas_pal().accent)).chain(under) {
                    if light(p, m, None, sc.place, sc.d, r, self.thin, ink) {
                        continue;
                    }
                    match (r.point, m.reference_geometry(r)) {
                        (Some(_), Ok((a, _))) => {
                            let c = sc.screen(a);
                            p.rect_stroke(Rect::from_center_size(c, vec2(9.0, 9.0)), 0.0, stroke, StrokeKind::Middle);
                        }
                        (None, Ok((a, b))) => dashed(sc.screen(a), sc.screen(b)),
                        _ => {}
                    }
                }
                let new = Dimension { level: m.guid(level), view: in_view(), at: round(v.mm(q)), ..Dimension::default() };
                if let Some(dim) = self.dimension_following(m, *mode, refs, candidate, new) {
                    let drawn = half_toned(m, render::sketch(m, *v, m.next_id, &Element::Dimension(dim)));
                    paint(p, Place::at(origin), &drawn, &[], None, self.thin, &[]);
                }
                return;
            }
            Tool::MaterialTag => {
                if let Some(id) = hovered
                    && let Ok(tag) = self.material_tag(id, key, v.mm(q))
                {
                    light_layer(p, sc.d, sc.place, id, cursor);
                    sketched(&Element::Tag(self.tag_placed(tag)));
                }
                return;
            }
            Tool::Keynote => {
                if let Some(tag) = self.keynote_previewed(hovered, key, v.mm(q)) {
                    if let Some(id) = hovered.filter(|_| tag.part.is_some()) {
                        light_layer(p, sc.d, sc.place, id, cursor);
                    }
                    sketched(&Element::Tag(self.tag_placed(tag)));
                }
                return;
            }
            Tool::Tag => {
                if let Some(id) = hovered {
                    let type_name = self.tag_type_for(id);
                    let label = Some(self.tag_label.trim().to_string()).filter(|l| !l.is_empty() && type_name.is_none());
                    sketched(&Element::Tag(self.tag_placed(Tag {
                        host: m.guid(id),
                        view: m.tag_view_in(id, m.guid(key)),
                        ceiling: matches!(self.sheet, Sheet::Ceiling(_)),
                        offset: type_name.is_none().then(|| m.tag_offset(id)),
                        orientation: m.new_tag_orientation(type_name.as_ref(), self.tag_orientation),
                        type_name,
                        leader: self.tag_leader.then_some(true),
                        leader_bend: None,
                        leader_end: None,
                        leader_side: None,
                        prefix: String::new(),
                        suffix: String::new(),
                        above: String::new(),
                        below: String::new(),
                        found: false,
                        by_view: false,
                        note: None,
                        part: None,
                        label,
                        member: None,
                        span: None,
                        attach: bimcraft_core::model::Attach::Middle,
                    })));
                }
                return;
            }
            // The lines picked, the one under the cursor, else the arc a click places.
            Tool::Angular(refs) => {
                let candidate =
                    hovered.and_then(|id| reference_for(m, DimKind::Angular, refs.first(), id, v.mm(q), 2.0 * f64::from(PICK) / v.scale));
                for r in refs.iter().chain(candidate.as_ref().filter(|_| refs.len() < 2)) {
                    if let Ok((a, b)) = m.reference_line(r) {
                        dashed(sc.screen(a), sc.screen(b));
                    }
                }
                if refs.len() == 2 {
                    sketched(&Element::Dimension(Dimension {
                        level: m.guid(level),
                        view: in_view(),
                        kind: DimKind::Angular,
                        orient: None,
                        refs: refs.clone(),
                        at: round(v.mm(q)),
                        type_name: bimcraft_core::dims::default_type(&m.dimension_types, DimKind::Angular).cloned().unwrap_or_default(),
                        ..Dimension::default()
                    }));
                }
                return;
            }
            Tool::Round(kind, picked) if picked.len() == 1 || picked.len() == 3 => {
                sketched(&Element::Dimension(Dimension {
                    level: m.guid(level),
                    view: in_view(),
                    kind: *kind,
                    refs: picked.clone(),
                    at: round(v.mm(q)),
                    type_name: self.dimension_type_for(*kind).unwrap_or_default(),
                    ..Dimension::default()
                }));
                return;
            }
            Tool::Text if self.note_action.is_some() => {
                if let Some(crate::notes::Placement::AddLeader(id)) = self.note_action
                    && let Some(n) = crate::notes::with_leader(m, id, key, round(v.mm(q)))
                {
                    sketched(&Element::Text(n));
                }
                return;
            }
            Tool::Text if !self.note_text.trim().is_empty() => {
                let text = self.note_text.replace("\\n", "\n");
                let mut n = crate::notes::NoteEdit::new(m, key, round(v.mm(q)), self.note_type()).note;
                n.text = text;
                n.leader = self.note_arrow.filter(|(view, _)| *view == key).map(|(_, arrow)| arrow);
                n.leader_kind = self.note_leader_kind;
                sketched(&Element::Text(n));
                return;
            }
            Tool::Spot => {
                let at = round(v.mm(q));
                sketched(&Element::Spot(Spot {
                    host: m.spot_host(level, at).map(|h| m.guid(h)),
                    slope: false,
                    ..Spot::new(m.guid(key), at)
                }));
                return;
            }
            Tool::SpotSlope => {
                let at = round(v.mm(q));
                sketched(&Element::Spot(Spot {
                    host: m.spot_host(level, at).map(|h| m.guid(h)),
                    slope: true,
                    ..Spot::new(m.guid(key), at)
                }));
                return;
            }
            Tool::NorthArrow => {
                sketched(&Element::NorthArrow(bimcraft_core::model::NorthArrow { view: m.guid(key), at: round(v.mm(q)) }));
                return;
            }
            // The spot coordinate as it would be: on the cursor, then from its point to the cursor.
            Tool::SpotCoordinate(first) => {
                let from: Vec<P2> = first.iter().copied().collect();
                // The same landing the click takes, with the marker: the guide's exact point, not the snap's rounded one.
                let p = self.found(sc, q, &from, false);
                let (at, end) = match *first {
                    None => (p, None),
                    Some(a) => (a, Some(p)),
                };
                sketched(&Element::Spot(Spot {
                    host: m.spot_host(level, at).map(|h| m.guid(h)),
                    coordinate: true,
                    type_name: self.spot_type(),
                    end,
                    ..Spot::new(m.guid(key), at)
                }));
                return;
            }
            // The door or window a click would put in the wall, as the command makes it, and how far it stands from
            // the wall's ends.
            Tool::Door | Tool::Window => {
                let door = matches!(self.tool, Tool::Door);
                // The point O would take for the local origin, as the wall tool shows it: a wall's end, two walls'
                // crossing, a face.
                self.found(sc, q, &[], false);
                // With a local origin's table saying where, the opening stands there, redrawn as the numbers change.
                let params = match self.origin_target(Some(v.mm(q))).and_then(Result::ok) {
                    Some(pt) => self.opening_params_at(m, None, level, pt, door),
                    None => self.opening_params(m, v, level, q, door),
                };
                if let Ok(e) = opening_of(m, &params, door) {
                    sketched(&e);
                    if let Element::Door(o) | Element::Window(o) = &e {
                        // From a local origin, the dimension runs from it to the point the menu chose; else from the
                        // wall's ends to the middle.
                        let from_origin = match &self.from_snap {
                            Some(FromSnap::Origin { base, .. }) => self.anchor_point(m, &e).map(|at| (*base, at)),
                            _ => None,
                        };
                        match from_origin {
                            Some((base, at)) => origin_dimension(p, m, v, o, base, at, self.along_wall_field()),
                            None => {
                                for (at, text, _) in opening_dimensions(p, m, v, o) {
                                    tag(p, at, Align2::CENTER_CENTER, text);
                                }
                            }
                        }
                    }
                }
                return;
            }
            // A line-based detail item from its start to the cursor, stretched, and how long it would be.
            Tool::Component if self.placing_line_based().is_some() => {
                if let (Some(start), Some((family, type_name))) = (self.detail_start, self.placing_line_based()) {
                    let end = self.found(sc, q, &[start], shift);
                    if start.dist(end) >= bimcraft_core::model::MIN_DETAIL_LENGTH {
                        let a = bimcraft_core::model::Annotation {
                            view: m.guid(level),
                            family,
                            type_name,
                            at: start,
                            angle: 0.0,
                            mirrored: false,
                            params: Default::default(),
                            order: 0,
                            end: Some(end),
                        };
                        sketched(&Element::Annotation(a));
                    }
                    dashed(sc.screen(start), sc.screen(end));
                    label(cursor, m.length(start.dist(end)));
                }
                return;
            }
            // A hanger goes on what is under the cursor, which the hover lights.
            Tool::Fixture("hanger") => return,
            Tool::Component | Tool::Fixture(_) => {
                // An adaptive instance shows only the points clicked for it (`adaptive_overlay`), until its last places it.
                if self.adaptive_count().is_none()
                    && let Some(at) = self.placing().map(|_| self.found(sc, q, &[], false))
                    && let Some(mut e) = self.placed_sketch(m, level, self.anchored(m, level, self.origin_point_or(v.mm(q), at)))
                {
                    // A zone valve over a valve box, or its symbol, in the place it would take there.
                    if let Element::Component(c) = &mut e {
                        let typed = (!self.site.irrigation.as_pipe).then_some(c.type_name.as_str());
                        if let Some((ty, at, angle)) =
                            bimcraft_core::irrigation::commands::slot_at(m, &c.family, typed, c.at, self.box_symbol(c.at))
                        {
                            (c.type_name, c.at, c.angle) = (ty, at, angle);
                        }
                    }
                    sketched(&e);
                    if let Some(FromSnap::Origin { base, .. }) = &self.from_snap
                        && let Some(at) = self.anchor_point(m, &e)
                    {
                        placed_origin_dimension(p, m, v, &e, *base, at);
                    }
                    for (_, at, text, _) in standing_dimensions(p, m, v, &e) {
                        tag(p, at, Align2::CENTER_CENTER, text);
                    }
                }
                return;
            }
            // The beam or wall footing a click would make, and how long it is.
            &Tool::Run(category, Some(start)) => {
                let end = self.found(sc, q, &[start], shift);
                // A pipe, a duct, a tray or a conduit, with its riser and the fittings, as the click would place them.
                if crate::route_draw::routes(&self.tool) {
                    for e in self.plan_preview(m, category, level, start, end) {
                        sketched(&e);
                    }
                    label(cursor, m.length(start.dist(end)));
                    return;
                }
                for e in self.run_sketch(m, category, level, start, end) {
                    sketched(&e);
                }
                label(cursor, m.length(start.dist(end)));
                return;
            }
            // The truss a second click would make, on its walls, and its span.
            &Tool::Truss(Some(start)) => {
                let end = self.found(sc, q, &[start], shift);
                match self.truss_sketch(m, level, start, end) {
                    Some(e) => {
                        sketched(&e);
                        label(cursor, if let Element::Truss(t) = &e { self.truss_run_label(m, t) } else { m.length(start.dist(end)) });
                    }
                    None => dashed(sc.screen(start), sc.screen(end)),
                }
                return;
            }
            // The row of them a third click would make, how many and how far.
            &Tool::TrussRun([start, end]) => {
                let to = self.found(sc, q, &[end], shift);
                match self.truss_run_sketch(m, level, [start, end], Some(to)) {
                    Some(e) => {
                        sketched(&e);
                        if let Element::Truss(t) = &e {
                            label(cursor, self.truss_run_label(m, t));
                        }
                    }
                    None => dashed(sc.screen(start), sc.screen(end)),
                }
                return;
            }
            // The framing member a second click would make, from its start to the cursor.
            Tool::Member(pl) => {
                if let Some(start) = pl.start {
                    let end = self.found(sc, q, &[start], shift);
                    dashed(sc.screen(start), sc.screen(end));
                    label(cursor, m.length(start.dist(end)));
                }
                return;
            }
            // The structural column or footing a click would put down, and how far it stands from the walls.
            &Tool::Stand(category) => {
                let at = self.found(sc, q, &[], false);
                if let Some(e) = self.stand_sketch(m, category, level, at) {
                    sketched(&e);
                    for (_, at, text, _) in standing_dimensions(p, m, v, &e) {
                        tag(p, at, Align2::CENTER_CENTER, text);
                    }
                }
                return;
            }
            Tool::Column => {
                let at = self.found(sc, q, &[], false);
                let Some(e) = self.column_sketch(m, level, self.anchored(m, level, self.origin_point_or(v.mm(q), at))) else { return };
                sketched(&e);
                if let Some(FromSnap::Origin { base, .. }) = &self.from_snap
                    && let Some(at) = self.anchor_point(m, &e)
                {
                    placed_origin_dimension(p, m, v, &e, *base, at);
                }
                for (_, at, text, _) in standing_dimensions(p, m, v, &e) {
                    tag(p, at, Align2::CENTER_CENTER, text);
                }
                return;
            }
            // The floor a click would make, under the walls, along the faces Pick Walls' options choose.
            Tool::Floor => {
                let face =
                    if self.pick_core { bimcraft_core::walls::Face::InteriorCore } else { bimcraft_core::walls::Face::InteriorFinish };
                let offset = match self.pick_offset.trim() {
                    "" => Some(0.0),
                    text => m.units.parse(text),
                };
                if let Some(offset) = offset
                    && let Ok((ring, courtyards)) = floor_outline_faces(m, level, face, offset)
                {
                    for r in std::iter::once(&ring).chain(&courtyards) {
                        p.add(Shape::closed_line(r.iter().map(|pt| sc.screen(*pt)).collect(), stroke));
                    }
                }
                return;
            }
            // The tile a click would close: the rectangle to the cursor.
            &Tool::PatternCorner(Some(a)) => {
                let b = self.found(sc, q, &[a], false);
                let c = [a, P2(b.0, a.1), b, P2(a.0, b.1)].map(|pt| sc.screen(pt));
                p.add(Shape::closed_line(c.to_vec(), stroke));
                return;
            }
            // The fragment a callout would take, or a scope box: the rectangle to the cursor.
            &Tool::DetailView(Some(a)) => {
                let b = self.found(sc, q, &[a], false);
                let c = [a, P2(b.0, a.1), b, P2(a.0, b.1)].map(|pt| sc.screen(pt));
                p.add(Shape::closed_line(c.to_vec(), stroke));
                return;
            }
            &Tool::RevisionRegion(Some(a)) => {
                let b = self.found(sc, q, &[a], false);
                let ring = [a, P2(b.0, a.1), b, P2(a.0, b.1)].map(|q| sc.screen(q));
                p.add(Shape::closed_line(ring.to_vec(), stroke));
                return;
            }
            // A scope box stands upright on screen, however the plan is turned.
            &Tool::ScopeBox(Some(a)) => {
                let (a, b) = (sc.screen(a), sc.screen(self.found(sc, q, &[a], false)));
                p.add(Shape::closed_line(vec![a, egui::pos2(b.x, a.y), b, egui::pos2(a.x, b.y)], stroke));
                return;
            }
            // The slope arrow a click would make, and its slope.
            &Tool::SlopeArrow(Some(tail)) => {
                let (a, b) = (sc.screen(tail), sc.screen(self.found(sc, q, &[tail], shift)));
                p.line_segment([a, b], stroke);
                if a.distance(b) > 1.0 {
                    let (u, n) = ((b - a).normalized() * 10.0, (b - a).normalized().rot90() * 4.0);
                    p.add(Shape::convex_polygon(vec![b, b - u + n, b - u - n], pal().accent, Stroke::NONE));
                }
                label(cursor, format!("{}°", self.floor_slope.trim()));
                return;
            }
            _ => return,
        };
        let square = shift || (self.constrain && matches!(self.tool, Tool::Move(_) | Tool::Copy(_)));
        // A shape other than a line: guided from its last point only, and its third point from none.
        let shape = self.shape();
        let shaped = self.target().is_some() && !matches!(shape, draw::Shape::Line | draw::Shape::Polyline);
        let guide = match (shaped, chain) {
            (false, _) => chain,
            (true, [.., last]) if chain.len() < 2 || shape.open_ended() => std::slice::from_ref(last),
            (true, _) => &[],
        };
        // The pointer's snapped point first, so the direction is the snap's; then the reading's numbers lock it: a typed
        // length keeps the angle the pointer sweeps, a typed angle keeps the ray the pointer slides along.
        let pointer = self.found(sc, q, guide, square);
        let local_next = if matches!(self.tool, Tool::Wall(_) | Tool::DetailLine(_)) { self.origin_target(Some(v.mm(q))) } else { None };
        let next = match local_next {
            Some(Ok(at)) => at,
            Some(Err(())) => return,
            None => self.typed_end(chain, pointer),
        };
        if shaped {
            for c in self.shape_preview(next) {
                p.add(Shape::line(c.points().into_iter().map(|pt| sc.screen(pt)).collect(), stroke));
            }
            if let (Some(&last), true) =
                (chain.last(), matches!(shape, draw::Shape::Circle | draw::Shape::Inscribed | draw::Shape::Circumscribed))
            {
                p.extend(ruler_shapes(sc, last, next, GuideLook::of(sc.p, refined)));
            }
            self.shape_dimensions(sc, chain, next);
            return;
        }
        if let Tool::Move(Some(base)) | Tool::Copy(Some(base)) = &self.tool {
            if matches!(self.tool, Tool::Move(_))
                && let Some(note) = self.moving_note(m, next - *base)
            {
                sketched(&note);
            } else {
                let delta = sc.screen(next) - sc.screen(*base);
                ghost(&|pt| pt + delta);
            }
        }
        // A line's walls are built as it goes: only the next one is to come.
        // Walls, detail lines and sketch lines a click are made as they go: only the next one is still a preview, and
        // with the Options Bar's Offset it lies on the side the next click would put it.
        let one_by_one = matches!(self.tool, Tool::Wall(_) | Tool::DetailLine(_) | Tool::SketchLine(_))
            && shape == draw::Shape::Line
            && !self.one_line();
        let built = if one_by_one { chain.len().saturating_sub(1) } else { 0 };
        let mut world: Vec<P2> = chain.iter().skip(built).copied().collect();
        world.push(next);
        if one_by_one && world.len() == 2 {
            let [a, b] = draw::offset_line(world[0], world[1], self.draw_options().offset);
            world = vec![a, b];
        }
        if matches!(self.tool, Tool::Wall(_))
            && local_next.is_some()
            && let Some(&start) = chain.last()
            && start.dist(next) > TOL
            && let Some(ty) =
                self.types.get("wall").map(String::as_str).or_else(|| m.default_type("wall")).and_then(|name| m.types.wall.get(name))
        {
            let end = self.fixed_end(self.drawing_fixed_curtain(), start, next);
            let [a, b] = draw::offset_line(start, end, self.draw_options().offset);
            let location = if ty.curtain.is_some() && self.wall_location != bimcraft_core::model::Location::InteriorFinish {
                bimcraft_core::model::Location::ExteriorFinish
            } else {
                self.wall_location
            };
            let exterior = bimcraft_core::walls::depth(ty.thickness, &ty.layers, location);
            let normal = (b - a).unit().perp();
            let (outer, inner) = (normal * exterior, normal * (exterior - ty.thickness));
            p.add(Shape::closed_line([a + outer, b + outer, b + inner, a + inner].map(|pt| sc.screen(pt)).to_vec(), stroke));
        } else {
            p.add(Shape::line(world.iter().map(|pt| sc.screen(*pt)).collect(), stroke));
        }
        // The mass a click would close: its outline as the plan draws it, and its area.
        if let (Tool::Mass(_), true) = (&self.tool, chain.len() >= 2) {
            let ring: Vec<P2> = chain.iter().copied().chain([next]).collect();
            sketched(&Element::Mass(Mass {
                name: String::new(),
                level: m.guid(level),
                boundary: ring.clone(),
                top: None,
                top_level: None,
                height: 1.0,
                base_offset: 0.0,
                params: Default::default(),
            }));
            let (area, unit) = m.area(geom::area(&ring).abs());
            let middle = ring.iter().fold(P2(0.0, 0.0), |a, q| a + *q * (1.0 / ring.len() as f64));
            label(sc.screen(middle), format!("{area:.2} {unit}"));
        }
        // The ruler along the new line, and an arc at the corner it turns from the line before.
        if let Some(&last) = chain.last() {
            p.extend(ruler_shapes(sc, last, next, GuideLook::of(sc.p, refined)));
            if let [.., prev, l] = chain
                && !(self.drawing.armed && self.drawing.field == 1)
            {
                let (c, to_prev, to_next) = (sc.screen(*l), sc.screen(*prev) - sc.screen(*l), sc.screen(next) - sc.screen(*l));
                p.extend(corner_arc(c, to_prev, to_next, GuideLook::of(sc.p, refined)));
            }
        }
        // With the angle in hand, the baseline it is read from (east) and the arc it turns through: degrees from east, as
        // the reading and the command say, so the two are never at odds. The arc is `corner_arc`'s 26 px, a screen size.
        if self.drawing.armed
            && self.drawing.field == 1
            && let Some(&base) = chain.last()
        {
            let c = sc.screen(base);
            let look = GuideLook::of(sc.p, refined);
            // East on the screen: a plan turned to true north turns the baseline with it, as the reading's number does.
            let (ex, ey) = sc.v.along(P2(1.0, 0.0));
            let e = vec2(ex as f32, ey as f32);
            let east = if e.length() > f32::EPSILON { e / e.length() } else { vec2(1.0, 0.0) };
            // A short, muted stub just past the arc's radius: the reference the angle is read from, not a guide.
            p.extend(Shape::dashed_line(&[c, c + east * 40.0], Stroke::new(look.hair, look.ink.arc), 4.0, 3.0));
            p.extend(corner_arc(c, east * 40.0, sc.screen(next) - c, look));
        }
        // One reading in every state: `line_reading` is its numbers and the field that takes the digits, so Idle, armed,
        // typing and locked are the same pill in the same place.
        if let Some(reading) = self.line_reading(m, chain, next) {
            if refined {
                // Beside the segment's middle, on the outside of the corner it turns at, and clear of the line by the pill's
                // own width so a wide pill never crosses back over a steep segment; the badge it must keep off is known.
                let last = chain.last().copied().unwrap_or(next);
                let (pl, pn) = (sc.screen(last), sc.screen(next));
                let prev = match chain {
                    [.., prev, _] => Some(sc.screen(*prev)),
                    _ => None,
                };
                reading_pill(sc.p, pl, pn, prev, &reading, guide_ink(), self.canvas.badge.get());
            } else {
                label(sc.screen(next), reading.text());
            }
        }
    }
}

/// The line reading's two numbers and the state of the field that takes the digits: which one is boxed (`None` in
/// Idle), whether a caret sits in it, and which of the two is locked to a typed value rather than following the
/// pointer. One value for the pill, the classic label and the tests, so they cannot read differently.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub len: String,
    pub ang: String,
    pub focus: Option<usize>,
    pub caret: bool,
    pub len_locked: bool,
    pub ang_locked: bool,
}

impl Reading {
    /// The reading as text, the boxed field in brackets and a caret where one is typed: the classic look's label.
    pub(crate) fn text(&self) -> String {
        let (len, ang) = match self.focus {
            Some(0) => (format!("[{}]{}", self.len, if self.caret { "|" } else { "" }), self.ang.clone()),
            Some(_) => (self.len.clone(), format!("[{}]{}", self.ang, if self.caret { "|" } else { "" })),
            None => (self.len.clone(), self.ang.clone()),
        };
        format!("{len}  {ang}")
    }
}

/// A live reading in a pill of its own: the length and angle on the guide ink's paper, on the outside of the segment it
/// measures and kept inside the painter's edge, so neither the line, the corner's arc nor the badge behind it cuts the number.
fn reading_pill(p: &Painter, from: Pos2, to: Pos2, prev: Option<Pos2>, reading: &Reading, ink: GuideInk, avoid: Option<Rect>) -> Rect {
    let font = FontId::proportional(11.5);
    // Laid out without a colour, so each token takes the tone it is drawn in: the field in hand is white on the accent.
    let len = p.layout_no_wrap(reading.len.clone(), font.clone(), Color32::PLACEHOLDER);
    let ang = p.layout_no_wrap(reading.ang.clone(), font.clone(), Color32::PLACEHOLDER);
    // The selection fill keeps 4 px round its text and room for the caret; the pill keeps 4 px round the fill, so neither
    // crowds the other's edge.
    let box_pad = vec2(4.0, 2.0);
    let pad = vec2(4.0, 3.0);
    let gap = 8.0;
    let caret = if reading.caret { 3.0 } else { 0.0 };
    let height = len.size().y.max(ang.size().y);
    let boxed = |w: f32| w + box_pad.x * 2.0 + caret;
    let inner = match reading.focus {
        Some(0) => boxed(len.size().x) + gap + ang.size().x,
        Some(_) => len.size().x + gap + boxed(ang.size().x),
        None => len.size().x + gap + ang.size().x,
    };
    let size = vec2(inner + pad.x * 2.0, height + box_pad.y * 2.0 + pad.y * 2.0);
    let at = reading_spot(from, to, prev, size, avoid);
    let clip = p.clip_rect();
    let c = pos2(
        at.x.clamp(clip.left() + 4.0 + size.x / 2.0, (clip.right() - 4.0 - size.x / 2.0).max(clip.left() + 4.0 + size.x / 2.0)),
        at.y.clamp(clip.top() + 4.0 + size.y / 2.0, (clip.bottom() - 4.0 - size.y / 2.0).max(clip.top() + 4.0 + size.y / 2.0)),
    );
    let rect = Rect::from_center_size(c, size);
    let radius = rect.height() / 2.0;
    p.rect_filled(rect, radius, ink.badge);
    p.rect_stroke(rect, radius, Stroke::new(1.0, ink.badge_edge), StrokeKind::Inside);
    let y = rect.center().y - height / 2.0;
    let mut x = rect.min.x + pad.x;
    // The field Tab is on: the accent's selection fill, white lettering and a caret when a number is being typed. The
    // other keeps the pill's own ink, quieter while it is locked to a typed value and no longer follows the pointer.
    for (i, galley) in [(0usize, len), (1usize, ang)] {
        if reading.focus == Some(i) {
            let box_rect = Rect::from_min_size(pos2(x, y - box_pad.y), vec2(boxed(galley.size().x), height + box_pad.y * 2.0));
            p.rect_filled(box_rect, 4.0, canvas_pal().accent);
            let text_at = pos2(x + box_pad.x, y);
            p.galley(text_at, galley.clone(), Color32::WHITE);
            if reading.caret {
                let cx = text_at.x + galley.size().x + 1.5;
                p.line_segment([pos2(cx, y + 1.0), pos2(cx, y + height - 1.0)], Stroke::new(1.2, Color32::WHITE));
            }
            x = box_rect.max.x + gap;
        } else {
            let locked = if i == 0 { reading.len_locked } else { reading.ang_locked };
            let tone = if locked { ink.badge_text.gamma_multiply(0.55) } else { ink.badge_text };
            p.galley(pos2(x, y), galley.clone(), tone);
            x += galley.size().x + gap;
        }
    }
    rect
}

/// Where a reading pill of `size` goes for the segment `from` → `to`, turning at `prev`: past the segment's middle on the
/// outside of the turn, far enough along the normal that the pill's own box projected on the normal clears the line (a
/// fixed offset lets a wide pill cross back over a steep segment), and farther out again where the badge at `avoid` or the
/// corner's arc would reach it.
pub(crate) fn reading_spot(from: Pos2, to: Pos2, prev: Option<Pos2>, size: Vec2, avoid: Option<Rect>) -> Pos2 {
    let d = to - from;
    let len = d.length();
    let dir = if len > f32::EPSILON { d / len } else { vec2(1.0, 0.0) };
    let mut n = vec2(dir.y, -dir.x);
    if let Some(prev) = prev
        && n.dot(prev - from) < 0.0
    {
        n = -n;
    }
    let half = 0.5 * (n.x.abs() * size.x + n.y.abs() * size.y);
    let middle = from + dir * (len * 0.5);
    let mut off = (6.0 + half).max((45.0f32.powi(2) - (len * 0.5).powi(2)).max(0.0).sqrt());
    if let Some(avoid) = avoid {
        // The badge sits by the cursor, at the segment's other end: step along the normal until the two boxes part.
        let beyond = (avoid.center() - middle).dot(n) + 0.5 * (n.x.abs() * avoid.width() + n.y.abs() * avoid.height()) + half + 6.0;
        off = off.max(beyond);
    }
    middle + n * off
}

impl BimApp {
    /// `Q`: marks the point or edge under the pointer as a snap reference for this command, or unmarks it. It works
    /// before the first point, so a wall can start where two marked references cross.
    pub(crate) fn pin_under_cursor(&mut self) {
        let Some(key) = self.plan_key() else { return };
        let Some(v) = self.canvas.view(key) else { return };
        let Some(cursor) = self.canvas.cursor else { return };
        let m = Arc::clone(&self.session.model);
        let level = m.plan_level(key).unwrap_or(key);
        let chain = picked(&self.tool);
        let at = v.px(cursor);
        let f = self.snap(&m, level, &v, at, &chain, false);
        let Some(target) = self.pin_target(&m, level, key, &v, at, &f) else { return };
        let lines = target.lines(&m, level, m.guid(key));
        let marked = self.canvas.pins.borrow_mut().toggle(key, target, lines);
        // The hover that pressed Q has had its mark: the ring must not fill and take it back while the hand rests, nor
        // while it crosses the other faces of the same wall.
        let here = pos2(self.canvas.rect.min.x + at.0, self.canvas.rect.min.y + at.1);
        self.canvas.dwell.set(None);
        self.canvas.dwell_quiet.set(Some((target.id(), here)));
        let text = match marked {
            crate::guide_refs::Marked::New => t("Snap reference marked"),
            crate::guide_refs::Marked::Cleared => t("Snap reference cleared"),
            crate::guide_refs::Marked::Moved => t("Snap reference moved"),
        };
        self.status = Status { text: text.to_string(), error: false, folders: Vec::new() };
    }

    /// Under Modify Sub Elements, a drag from one of the selected floor's shape points moves it in plan, snapped, at its
    /// height, the split lines ending there going with it; on release, one `edit_shape`. Whether it took the release, which is
    /// then no click.
    pub(crate) fn shape_grip_drag(
        &mut self,
        ui: &Ui,
        response: &Response,
        rect: Rect,
        view: &bimcraft_core::render::View,
        level: Id,
    ) -> bool {
        let floor = self.selected_shapeable().filter(|_| self.tool == Tool::ModifySubElements);
        let Some(f) = floor.and_then(|id| self.session.model.shapeable(id).ok()) else {
            if self.shape_grip.take().is_some() {
                self.shape_preview = None;
            }
            return false;
        };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            self.shape_grip =
                f.shape.point_near(view.mm((o.x - rect.min.x, o.y - rect.min.y)), f64::from(crate::section_box::GRIP) / view.scale);
        }
        let Some(from) = self.shape_grip else { return false };
        if !response.drag_stopped() {
            // While it's dragged, the floor as it would be with the point where the cursor snaps.
            if let Some(q) = ui.input(|i| i.pointer.latest_pos()) {
                let m = std::sync::Arc::clone(&self.session.model);
                let to = self.snap(&m, level, view, (q.x - rect.min.x, q.y - rect.min.y), &[], false).at;
                self.shape_preview = Some(Floor { shape: f.shape.moved(from, to), ..f });
            }
            return false;
        }
        (self.shape_grip, self.shape_preview) = (None, None);
        let Some(q) = ui.input(|i| i.pointer.latest_pos()) else { return true };
        let m = std::sync::Arc::clone(&self.session.model);
        let to = self.snap(&m, level, view, (q.x - rect.min.x, q.y - rect.min.y), &[], false).at;
        self.snap_once = None;
        if to.dist(from) <= TOL {
            return true;
        }
        if let Some(id) = floor {
            self.change_shape(id, &[serde_json::json!({"from": [from.0, from.1], "at": [to.0, to.1]})]);
        }
        true
    }

    /// While a floor is shaped, each of its points' heights beside it, as the Options Bar's Elevation reads them (relative,
    /// or with Absolute above the level); under Modify Sub Elements, a grip on each, the one held at the cursor.
    pub(crate) fn shape_overlay(
        &mut self,
        ui: &mut Ui,
        m: &std::sync::Arc<Model>,
        view: &bimcraft_core::render::View,
        rect: Rect,
        level: Id,
    ) {
        self.shape_label_rects.clear();
        // Toposolid By Points: the points clicked as crosses with their heights, and the outline they would make.
        if let Tool::ToposolidPoints { points, .. } = &self.tool {
            let points = points.clone();
            self.shape_label_edit = None;
            self.shape_picked.clear();
            self.toposolid_points_overlay(ui, m, view, rect, level, &points);
            return;
        }
        let Some((id, f)) = self.shaping().and_then(|id| Some((id, m.shapeable(id).ok()?))) else {
            self.shape_label_edit = None;
            self.shape_picked.clear();
            return;
        };
        let f = &f;
        let p = ui.painter_at(rect);
        let at = |q: P2| {
            let (x, y) = view.px(q);
            rect.min + vec2(x, y)
        };
        let cursor = self
            .shape_grip
            .and_then(|_| ui.input(|i| i.pointer.latest_pos()))
            .map(|q| self.snap(m, level, view, (q.x - rect.min.x, q.y - rect.min.y), &[], false).at);
        // Its points, edges, split lines and creases as edit mode colours them; the grip under the cursor lit, the selection
        // thick.
        let kept = self.shape_cache.marks(m, id, f);
        let marks = &kept.marks;
        let hover = ui.input(|i| i.pointer.hover_pos()).filter(|h| rect.contains(*h));
        // Under Modify Sub Elements, what a click there would pick, a point or an edge; under the others, the point.
        let lit = hover.filter(|_| self.shape_grip.is_none()).and_then(|h| {
            if self.tool == Tool::ModifySubElements {
                let q = view.mm((h.x - rect.min.x, h.y - rect.min.y));
                crate::shape::Sub::of(&kept.picks.in_plan(q, 2.0 * f64::from(PICK) / view.scale))
            } else {
                let near = marks.points.iter().map(|(q, ..)| (*q, at(*q).distance(h))).filter(|(_, d)| *d <= 8.0);
                near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(q, _)| crate::shape::Sub::Point(q))
            }
        });
        // Modify Sub Elements' selection, shown only while it's on.
        let picked = if self.tool == Tool::ModifySubElements { self.shape_picked.clone() } else { Vec::new() };
        crate::shape::draw_marks(&p, marks, |a| at(P2(a[0], a[1])), &picked, lit);
        // The creases the drag would leave where they'd be others, dashed over the ones there are, and the contours.
        if let Some(held) = self.shape_preview.clone() {
            let kept = self.shape_cache.change(m, id, &kept, f, &held);
            for [a, b] in &kept.change.creases {
                p.extend(egui::Shape::dashed_line(&[at(P2(a[0], a[1])), at(P2(b[0], b[1]))], Stroke::new(1.5, pal().accent), 6.0, 4.0));
            }
            for [a, b] in &kept.change.contours {
                p.line_segment([at(P2(a[0], a[1])), at(P2(b[0], b[1]))], Stroke::new(2.0, pal().accent));
            }
        }
        // Each point's height beside it, and the selection's (an edge's at its middle): a click on one types it. A point held
        // follows the cursor.
        // Only those in sight, and none but the selection's and the one held when they are too many to read.
        let mut labels: Vec<(P2, Vec<P2>)> =
            f.shape.points.iter().filter(|x| rect.expand(40.0).contains(at(x.at))).map(|x| (x.at, vec![x.at])).collect();
        if labels.len() > crate::shape::LABELS {
            labels.retain(|(q, _)| self.shape_grip.is_some_and(|g| g.dist(*q) <= TOL));
        }
        for s in picked {
            if !labels.iter().any(|(q, _)| q.dist(s.at()) <= TOL) {
                labels.push((s.at(), s.ends()));
            }
        }
        let top = m.shape_tops(f);
        for (q, ends) in labels {
            let text = crate::shape::heights_text(m, f, &top, &ends, self.shape_base, 0.0);
            let held = self.shape_grip.is_some_and(|g| g.dist(q) <= TOL);
            if held {
                let c = at(cursor.unwrap_or(q));
                p.circle_filled(c, 5.5, pal().accent);
                tag(&p, c + vec2(8.0, -8.0), Align2::LEFT_BOTTOM, text);
            } else {
                let r = self.shape_label(ui, at(q) + vec2(8.0, -8.0), q, &ends, &text);
                self.shape_label_rects.push(r);
            }
        }
    }
}

/// The shapes a view's marked references draw: a dot and a ring on a marked point, the line itself for a marked edge. A pin
/// is never a square and never a filled block: the classic guide's blue square is the only square a guide shows.
/// The ring a rest fills at `center` on screen, `progress` of the way round (0 to 1): a faint circle, the part filled
/// over it from the top, clockwise.
pub(crate) fn dwell_ring(p: &egui::Painter, center: Pos2, progress: f32) {
    let ink = guide_ink();
    let r = crate::guide_refs::RING;
    p.circle_stroke(center, r, Stroke::new(1.0, ink.anchor.gamma_multiply(0.28)));
    if progress > 0.0 {
        let start = -std::f32::consts::FRAC_PI_2;
        let n = 28;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = start + std::f32::consts::TAU * progress * i as f32 / n as f32;
                center + vec2(a.cos(), a.sin()) * r
            })
            .collect();
        p.add(Shape::line(pts, Stroke::new(2.0, ink.core)));
    }
}

pub(crate) fn pin_shapes(pins: &[crate::guide_refs::Pin], to: impl Fn(P2) -> Pos2, hair: f32) -> Vec<Shape> {
    let ink = guide_ink();
    let mut out = Vec::new();
    for pin in pins {
        match pin.target {
            crate::guide_refs::PinTarget::Point { at, .. } => {
                let c = to(at);
                out.push(Shape::circle_stroke(c, 6.5, Stroke::new(hair, ink.anchor.gamma_multiply(0.5))));
                out.push(Shape::circle_filled(c, 2.5, ink.core));
            }
            crate::guide_refs::PinTarget::Edge { a, b, .. } => {
                out.push(Shape::line_segment([to(a), to(b)], Stroke::new(1.5, ink.core.gamma_multiply(0.85))));
            }
        }
    }
    out
}

/// What a snap is called, for its tag and the status box: a wall's own line says which of its three it is — its exterior
/// face, its centre line or its interior face — and every other snap says what kind it is, with the element it came from:
/// "Exterior Face of Wall 100231", "Endpoint of Detail Line 100012", "Nearest".
pub(crate) fn snap_name(m: &Model, f: &Found) -> String {
    let Some((id, e)) = f.source.and_then(|id| Some((id, m.elements.get(id)?))) else {
        return t(f.kind.name()).to_string();
    };
    let of = crate::lang::element_category(m, id, false);
    // A wall says which of its three lines it snapped to, as its dimensions do; anything else says what kind of snap it is.
    // TRANSLATORS: what a point snapped to, then the category and id of its element: "Exterior Face of Wall 100231".
    let what = match (f.face, e.category()) {
        (Some(Face::Left), "wall") => t("Exterior Face"),
        (Some(Face::Right), "wall") => t("Interior Face"),
        (Some(_), "wall") => t("Centreline"),
        _ => t(f.kind.name()),
    };
    tf("{} of {} {}", &[what, &of, &id.to_string()])
}

/// A snap's marker at `at` on screen, by what it snapped to (`kind`), its guide dashed from `from` (the point it runs from,
/// on screen) on past it, and `name` beside it: the plan's and a family's sketch's alike. `lock` says what holds a free
/// point, which changes its marker; `look` is the frame's ink, refined or classic as Manage > Snaps chose.
pub(crate) fn snap_mark(p: &Painter, at: Pos2, from: Option<Pos2>, kind: Kind, lock: Lock, look: GuideLook, name: String) {
    let (ink, hair) = (look.ink, look.hair);
    let stroke = Stroke::new(if look.refined { 1.5 } else { 2.0 }, canvas_pal().accent);
    if let Some(a) = from
        && a.distance(at) > 1.0
    {
        // Back to the point it runs from, but no further than a screen's width: past that it can't be seen, and a point far
        // off would make a dash for every 10 px.
        let u = (at - a).normalized();
        let back = a.distance(at).min(4000.0) + 24.0;
        let (stroke, dash, gap) = if look.refined {
            (Stroke::new(hair, canvas_pal().accent.gamma_multiply(0.6)), 4.0, 4.0)
        } else {
            (Stroke::new(1.0, canvas_pal().accent), 6.0, 4.0)
        };
        p.extend(Shape::dashed_line(&[at - u * back, at + u * 28.0], stroke, dash, gap));
    }
    // The guides' glyph comes first: a point both an angle step and two guides hold says which guides, not the step.
    if let Some(glyph) = lock_glyph(kind, lock, look.refined) {
        match glyph {
            LockGlyph::Bullseye => {
                p.circle_stroke(at, 7.0, Stroke::new(hair, ink.core));
                p.circle_stroke(at, 3.9, Stroke::new(hair, ink.anchor.gamma_multiply(0.5)));
                p.circle_filled(at, 1.5, ink.core);
            }
            LockGlyph::Slide(d) => {
                p.circle_filled(at, 2.5, ink.core);
                // Square on the guide: the way the point can still slide.
                let n = vec2(-d.y, d.x) * 3.5;
                p.line_segment([at - n, at + n], Stroke::new(hair, ink.core));
            }
            LockGlyph::Crosshair => {
                p.line_segment([at - vec2(5.0, 0.0), at + vec2(5.0, 0.0)], Stroke::new(hair, ink.cursor));
                p.line_segment([at - vec2(0.0, 5.0), at + vec2(0.0, 5.0)], Stroke::new(hair, ink.cursor));
                p.circle_filled(at, 1.2, ink.cursor);
            }
        }
        return;
    }
    match kind {
        Kind::Endpoint => {
            p.rect_stroke(Rect::from_center_size(at, vec2(11.0, 11.0)), 0.0, stroke, StrokeKind::Middle);
        }
        Kind::Midpoint => {
            p.add(Shape::closed_line(vec![at + vec2(0.0, -6.0), at + vec2(6.0, 5.0), at + vec2(-6.0, 5.0)], stroke));
        }
        Kind::Intersection => {
            p.line_segment([at + vec2(-6.0, -6.0), at + vec2(6.0, 6.0)], stroke);
            p.line_segment([at + vec2(-6.0, 6.0), at + vec2(6.0, -6.0)], stroke);
        }
        Kind::Centre => {
            p.circle_stroke(at, 6.0, stroke);
        }
        // A right angle's foot: a line, and one standing square on it.
        Kind::Perpendicular => {
            p.line_segment([at + vec2(-7.0, 5.0), at + vec2(7.0, 5.0)], stroke);
            p.line_segment([at + vec2(0.0, 5.0), at + vec2(0.0, -6.0)], stroke);
        }
        Kind::Nearest => {
            p.add(Shape::closed_line(vec![at + vec2(0.0, -6.0), at + vec2(6.0, 0.0), at + vec2(0.0, 6.0), at + vec2(-6.0, 0.0)], stroke));
        }
        // A connector: a ring with a cross in it, where a run drawn from it continues it.
        Kind::Connector => {
            p.circle_stroke(at, 6.0, stroke);
            p.line_segment([at + vec2(-4.0, 0.0), at + vec2(4.0, 0.0)], stroke);
            p.line_segment([at + vec2(0.0, -4.0), at + vec2(0.0, 4.0)], stroke);
        }
        // A scan's point: a cross, upright, round a dot.
        Kind::Point => {
            p.line_segment([at + vec2(-7.0, 0.0), at + vec2(7.0, 0.0)], stroke);
            p.line_segment([at + vec2(0.0, -7.0), at + vec2(0.0, 7.0)], stroke);
            p.circle_filled(at, 2.5, canvas_pal().accent);
        }
        // A quarter of a round, its corner on the point.
        Kind::Quadrant => {
            let arc: Vec<Pos2> = (0..=8)
                .map(|k| f32::from(k as u8) * std::f32::consts::FRAC_PI_2 / 8.0)
                .map(|a| at + vec2(-9.0 + 12.0 * a.cos(), 6.0 - 12.0 * a.sin()))
                .collect();
            p.add(Shape::line(arc, stroke));
            p.line_segment([at + vec2(-9.0, 6.0), at + vec2(3.0, 6.0)], stroke);
            p.line_segment([at + vec2(-9.0, 6.0), at + vec2(-9.0, -6.0)], stroke);
        }
        // A round, and the line touching it on top.
        Kind::Tangent => {
            p.circle_stroke(at + vec2(0.0, 5.0), 5.0, stroke);
            p.line_segment([at + vec2(-8.0, 0.0), at + vec2(8.0, 0.0)], stroke);
        }
        Kind::Anchor => {
            p.circle_stroke(at, 6.0, stroke);
            p.circle_filled(at, 2.0, canvas_pal().accent);
        }
        Kind::Angle => {
            p.circle_filled(at, 3.0, canvas_pal().accent);
        }
        Kind::Free => {
            p.rect_stroke(Rect::from_center_size(at, vec2(8.0, 8.0)), 0.0, stroke, StrokeKind::Middle);
        }
    }
    if !matches!(kind, Kind::Free | Kind::Angle) {
        tag(p, at + vec2(12.0, 14.0), Align2::LEFT_TOP, name);
    }
}

/// The mark a tag dragged back to where its type puts it shows there: let go, it is its type's to place again.
fn tag_home_mark(p: &egui::Painter, at: egui::Pos2) {
    let stroke = egui::Stroke::new(1.5, pal().accent);
    p.circle_stroke(at, 7.0, stroke);
    p.line_segment([at - vec2(11.0, 0.0), at + vec2(11.0, 0.0)], stroke);
    p.line_segment([at - vec2(0.0, 11.0), at + vec2(0.0, 11.0)], stroke);
}

#[cfg(test)]
mod text_carrier_tests {
    use super::*;

    #[test]
    fn text_carrier_canvas_shapes_match_fallback() {
        let mut s = bimcraft_core::engine::Session::new();
        let id = s.execute("text", &json!({"text":"AV note", "at":[0,0]})).unwrap()["id"].as_u64().unwrap();
        let d = render::plan(&s.model, 100000, 400, 300);
        let text = d.prims.iter().find(|p| matches!(p, Prim::Text { .. })).unwrap();
        let Prim::Text { fallback, .. } = text else { panic!("no text") };
        let clip = Rect::from_min_max(pos2(180.0, 130.0), pos2(230.0, 180.0));
        for (selected, hovered) in [(HashSet::new(), None), (HashSet::from([id]), None), (HashSet::new(), Some(id))] {
            let shapes = |prims: &[Prim]| {
                let mut out = Vec::new();
                for p in prims {
                    paint_prim(
                        &mut |s| out.push(s),
                        clip,
                        Place::at(Pos2::ZERO),
                        (p, Some(id), render::Part::Text),
                        &selected,
                        hovered,
                        false,
                        &mut [].iter(),
                    );
                }
                out
            };
            let actual = shapes(std::slice::from_ref(text));
            assert!(!actual.is_empty());
            assert_eq!(actual, shapes(fallback));
        }
    }
}

#[cfg(test)]
mod scan_plan_tests {
    use super::*;

    /// A plan drawn again after an edit keeps its scans as they were drawn: not from a drawing that left their index's points out.
    #[test]
    fn a_plan_edited_before_its_scans_points_are_read_still_asks_for_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = bimcraft_core::engine::Session::new();
        crate::stream::testing::indexed_scan(&mut s, dir.path(), [0.0, 0.0]);
        let level = s.model.levels()[0].0;
        // The scan's middle on screen, near enough to want the nodes below the few points the project holds.
        let view = View { scale: 0.2, cx: 0.0, cy: 0.0, width: 600, height: 400, angle: 0.0 };
        let mut cache = PlanCache::default();
        cache.drawing(&s.model, level, view, false);
        assert!(cache.partial, "the index's nodes are not read yet");
        s.execute("wall", &json!({"points": [[0, 2000], [3000, 2000]]})).unwrap();
        cache.drawing(&s.model, level, view, false);
        assert!(cache.partial, "still not read");
    }
}

/// Element `id` as the window names it: what it is, then its id ("Wall 100002").
pub(crate) fn named(m: &Model, id: Id) -> String {
    match m.elements.get(id) {
        Some(e) => format!("{} {id}", crate::lang::category(bimcraft_core::graphics::named_category(m, e), false)),
        None => id.to_string(),
    }
}

/// What the status bar says when Join Geometry or Cut Geometry is given curtain wall `id`, or a wall in a curtain panel's
/// place ([`Model::curtain_refusal`]).
fn curtain_refusal(m: &Model, id: Id) -> String {
    match m.wall(id).is_some_and(|w| w.panel_of.is_some()) {
        true => tf("{} stands in a curtain wall's panel: it can't be joined or cut.", &[&named(m, id)]),
        false => tf("{} is a curtain wall: its panels and mullions can't be joined or cut.", &[&named(m, id)]),
    }
}

/// What Join Geometry's, Switch Join Order's or Unjoin Geometry's refusal `error` (the core's, written for agents) says to
/// someone at the window, about the model `m`; any other error as it is.
fn join_refusal(error: &str, m: &Model) -> String {
    if error.contains("don't meet") {
        t("These two don't meet. Move one so they overlap or share a face, then join them.").to_string()
    } else if error.contains("already joined") {
        t("These two are joined already. Switch Join Order changes which cuts which.").to_string()
    } else if error.contains("aren't joined") {
        t("These two aren't joined.").to_string()
    } else if let Some((chain, _)) = error.split_once("would close a loop of joins (").and_then(|(_, rest)| rest.split_once(')')) {
        // The loop as the core names it, each cutting the next round to the first, with what each is before its id.
        let loop_: Vec<String> = chain.split(" cuts ").map(|s| s.parse::<Id>().map_or_else(|_| s.to_string(), |id| named(m, id))).collect();
        tf(
            "That would close a loop of joins, each cutting the next: {}. Join these two the other way round, or unjoin one of the loop first.",
            &[&loop_.join(" → ")],
        )
    } else if error.contains("joined elements already") {
        tf(
            "The one to cut is joined to {} that cut it already, the most there may be. Unjoin one of them first.",
            &[&bimcraft_core::model::MAX_JOINS.to_string()],
        )
    } else {
        error.to_string()
    }
}

/// What Cut Geometry's or Uncut Geometry's refusal `error` (the core's, written for agents) says to someone at the window: what
/// to do there, of family `family`; any other error as it is.
fn cut_refusal(error: &str, family: &str) -> String {
    if error.contains("isn't set to Cut with Voids When Loaded") {
        tf("{} isn't set to Cut with Voids When Loaded. Turn it on in the family's Family Category and Parameters, then cut.", &[family])
    } else if error.contains("has no void to cut with") {
        tf("{} has no void that cuts a host. Give it one in the Family Editor (a void that cuts the host, or both), then cut.", &[family])
    } else if error.contains("don't pass into") {
        t("The component's voids don't reach the wall. Move it so they pass into the wall, then cut.").to_string()
    } else if error.contains("already cuts it as its host") {
        t("The component stands on a face of this wall and cuts it already.").to_string()
    } else if error.contains("already cuts") {
        t("The component cuts this wall already.").to_string()
    } else if error.contains("nothing to uncut") {
        t("The component doesn't cut this wall: there is nothing to uncut.").to_string()
    } else {
        error.to_string()
    }
}
