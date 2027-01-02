//! Editing a view on its sheet: a double click on a placed view goes into it there. The view is the active one
//! ([`BimApp::sheet`]) for every tool, as in its own tab, and [`Through`] says which viewport it is seen through. Its zoom and
//! place are worked out from the paper's ([`Framed`], `Canvas::view`), never kept, so its own tab's are as they were. The rest of
//! the sheet is drawn behind it in halftone, out of the last drawing made of the sheet, and drawn again on a worker once edits
//! pause. What asks which tab is on screen, not what the tools work in, asks [`BimApp::tab_sheet`].

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::graphics;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::{Drawing, View};
use bimcraft_core::sheet::{self, DENSITY};
use bimcraft_i18n::msg;
use egui::{Painter, Rect, Stroke, StrokeKind, TextureHandle, Ui, vec2};

use crate::canvas::{Place, paint};
use crate::lang::t;
use crate::style::{self, pal};
use crate::{BimApp, Sheet, Status, Tool};

/// How strongly the sheet round the view is drawn: weaker than halftone, which the view may have in it.
const FADED: f32 = 0.35;
/// How long the project rests after an edit before the sheet round the view is drawn again, seconds.
const PAUSE: f64 = 0.4;

/// The sheet a view is edited on, and the viewport it is seen through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Through {
    pub(crate) sheet: Id,
    pub(crate) viewport: Id,
}

/// Where the view edited on a sheet stands on the paper: what its camera is worked out from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Framed {
    /// The view, and the sheet, by the ids their cameras are kept by.
    pub(crate) inner: Id,
    pub(crate) paper: Id,
    /// The view's frame, whose middle stands at `at` on the paper, mm.
    frame: View,
    at: P2,
    /// What the viewport takes of the paper, mm: its lower left and upper right.
    pub(crate) lo: P2,
    pub(crate) hi: P2,
    /// What the sheet and all on it take, for Zoom to Fit.
    whole: [P2; 2],
}

impl Framed {
    fn of(m: &Model, through: Through, inner: Id) -> Option<Framed> {
        let Some(Element::Viewport(vp)) = m.elements.get(through.viewport) else { return None };
        let (frame, _) = sheet::frame(m, through.viewport)?;
        let corners = sheet::corners(m, through.viewport)?;
        let (lo, hi) = spread(corners[0], corners[0], &corners);
        (frame.scale.is_finite() && frame.scale > 0.0).then_some(())?;
        Some(Framed { inner, paper: through.sheet, frame, at: vp.at, lo, hi, whole: whole(m, through.sheet)? })
    }

    /// Millimetres of paper to one of the view.
    fn ratio(&self) -> f64 {
        self.frame.scale / DENSITY
    }

    /// The view as it is seen while the paper is seen as `paper` says.
    pub(crate) fn seen(&self, paper: View) -> View {
        let k = self.ratio();
        let (x, y) = ((paper.cx - self.at.0) / k, (paper.cy - self.at.1) / k);
        let (sin, cos) = self.frame.angle.to_radians().sin_cos();
        View {
            angle: self.frame.angle,
            scale: paper.scale * k,
            cx: self.frame.cx + x * cos + y * sin,
            cy: self.frame.cy - x * sin + y * cos,
            ..paper
        }
    }

    /// Where the view's point `p` stands on the paper, mm, and `scale` px to the view's mm as px to the paper's.
    pub(crate) fn on_paper(&self, p: P2, scale: f64) -> (P2, f64) {
        let k = self.ratio();
        let (x, y) = (p.0 - self.frame.cx, p.1 - self.frame.cy);
        let (sin, cos) = self.frame.angle.to_radians().sin_cos();
        (P2(self.at.0 + (x * cos - y * sin) * k, self.at.1 + (x * sin + y * cos) * k), scale / k)
    }

    /// The sheet and all on it, fitted in `w` by `h` pixels.
    pub(crate) fn fit(&self, w: u32, h: u32) -> View {
        fit(self.whole, w, h)
    }

    /// What the viewport takes of the screen while the paper is seen as `paper` says, its corner at `rect`'s.
    pub(crate) fn on_screen(&self, paper: View, rect: Rect) -> Rect {
        Rect::from_two_pos(rect.min + egui::Vec2::from(paper.px(self.lo)), rect.min + egui::Vec2::from(paper.px(self.hi)))
    }
}

/// What sheet `id`'s paper and all that stands past its edge take, mm: its lower left and upper right.
pub(crate) fn whole(m: &Model, id: Id) -> Option<[P2; 2]> {
    let size = m.sheet_paper(id)?;
    let frames = m.on_sheet(id).into_iter().filter_map(|v| sheet::corners(m, v)).flatten();
    let far: Vec<P2> = frames.filter(|p| p.is_finite()).collect();
    let (lo, hi) = spread(P2(0.0, 0.0), size, &far);
    Some([lo, hi])
}

/// The box from `lo` to `hi`, spread to hold `pts`.
fn spread(lo: P2, hi: P2, pts: &[P2]) -> (P2, P2) {
    pts.iter().fold((lo, hi), |(lo, hi), p| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1))))
}

/// `lo` to `hi` of a paper in `w` by `h` pixels, 24 points clear of the edges.
pub(crate) fn fit([lo, hi]: [P2; 2], w: u32, h: u32) -> View {
    let room = |px: u32, mm: f64| (f64::from(px) - 48.0).max(1.0) / mm;
    let scale = room(w, hi.0 - lo.0).min(room(h, hi.1 - lo.1));
    View { angle: 0.0, scale, cx: (lo.0 + hi.0) / 2.0, cy: (lo.1 + hi.1) / 2.0, width: w, height: h }
}

/// A sheet asked of the worker, and what it made.
type SheetJob = (Arc<Model>, Id, sheet::Busy);
type SheetDone = (Arc<Model>, Id, Arc<Drawing>, sheet::Busy);

/// The schedule typed in on its sheet, laid out and drawn once a change.
pub(crate) struct Placed {
    pub(crate) of: (Arc<Model>, Id),
    pub(crate) cells: sheet::split::Cells,
    pub(crate) pictures: Vec<TextureHandle>,
}

/// The sheet round the view being edited, between frames.
#[derive(Default)]
pub(crate) struct Surround {
    /// Where the view stands, of the project it was worked out for.
    framed: Option<(Arc<Model>, Through, Framed)>,
    /// The project last seen, since when, and whether the worker was asked for the sheet of it.
    seen: Option<(Arc<Model>, f64, bool)>,
    work: Option<crate::view_worker::Latest<SheetJob, SheetDone>>,
    pub(crate) placed: Option<Placed>,
}

impl BimApp {
    /// The view the tab on screen is of: the sheet, while one of its views is edited on it.
    pub(crate) fn tab_sheet(&self) -> Sheet {
        self.through.map_or(self.sheet, |t| Sheet::Paper(t.sheet))
    }

    /// What the tab of `sheet` is called while a view is edited on it, its sheet's number and the view: `A101 · Level 1`.
    pub(crate) fn tab_name_through(&self, sheet: Sheet) -> Option<String> {
        let through = self.through.filter(|t| Sheet::Paper(t.sheet) == sheet)?;
        let number = &self.session.model.sheet(through.sheet)?.number;
        Some(format!("{number} · {}", self.view_name(self.sheet)))
    }

    /// The view viewport `id` shows, when it can be edited on its sheet; else why not, in a few words for the status bar where
    /// it is worth saying.
    fn editable_on_sheet(&self, id: Id) -> Result<Sheet, Option<&'static str>> {
        let m = &self.session.model;
        let Some(Element::Viewport(vp)) = m.elements.get(id) else { return Err(None) };
        let view = m.elements.id(vp.view).ok_or(None)?;
        let inner = match m.elements.get(view) {
            Some(Element::Level(_) | Element::PlanView(_) | Element::DetailView(_)) if m.plan_level(view).is_some() => Sheet::Plan(view),
            Some(Element::Section(_) | Element::Elevation(_) | Element::DetailView(_)) => Sheet::Section(view),
            Some(Element::DraftingView(_)) => Sheet::Drafting(view),
            // Its cells; its fields, sorting and filters are its own tab's.
            Some(Element::Schedule(sc)) if !sc.is_graphic() => Sheet::Table(view),
            _ => return Err(None),
        };
        if vp.angle != 0.0 {
            return Err(Some(msg!("This view is turned on its sheet, so it opened in a tab of its own.")));
        }
        Ok(inner)
    }

    /// Whether viewport `id` can be edited on its sheet.
    pub(crate) fn edits_on_sheet(&self, id: Id) -> bool {
        self.editable_on_sheet(id).is_ok()
    }

    /// Goes into viewport `id` of the sheet on screen, to edit its view there. Whether it did; where it can't, the status bar
    /// says why.
    pub(crate) fn enter_view(&mut self, id: Id) -> bool {
        let Sheet::Paper(sheet) = self.sheet else { return false };
        let inner = match self.editable_on_sheet(id) {
            Ok(inner) => inner,
            Err(why) => {
                if let Some(why) = why {
                    self.status = Status { text: t(why).into(), error: false, folders: Vec::new() };
                }
                return false;
            }
        };
        let through = Through { sheet, viewport: id };
        self.change_view_on_sheet(inner, Some(through));
        self.status = Status::default();
        true
    }

    /// Whether the view edited on its sheet may be finished now: a sketch, a toposolid's points, a dormer's cut, a group or a railing's hosts
    /// open in it are finished or cancelled first, in the view, where they are seen.
    pub(crate) fn can_finish_view(&self) -> bool {
        self.through.is_some()
            && self.sketch.is_none()
            && !matches!(self.tool, Tool::ToposolidPoints { .. } | Tool::CeilingSlopes(_) | Tool::DormerCut | Tool::AlignMaterial)
            && self.editing_group().is_none()
            && self.railing_hosts.is_none()
            && self.dimension_refs_edit.is_none()
    }

    /// Finish Editing View: back to the sheet the view was edited on.
    pub(crate) fn leave_view(&mut self) {
        let Some(through) = self.through else { return };
        self.change_view_on_sheet(Sheet::Paper(through.sheet), None);
        self.status = Status::default();
    }

    /// The tools start afresh in the view gone into, or on the sheet come back to.
    fn change_view_on_sheet(&mut self, view: Sheet, through: Option<Through>) {
        self.project_tab.clear();
        self.canvas.cancel_camera_drag();
        self.from_snap = None;
        self.snap_once = None;
        self.measured = None;
        // Coming out, what was picked stays picked, as it does from tab to tab.
        if through.is_some() {
            self.selection.clear();
        }
        self.paper.let_go();
        self.canvas.drawing.suspend();
        self.underlay.suspend();
        self.underlay_edit = None;
        if self.sketch.is_none() {
            self.set_tool(Tool::Modify);
        }
        self.clear_typed();
        self.browser_sel.clear();
        self.browser_picked.clear();
        self.browser_anchor = None;
        self.canvas.framed = None;
        self.surround = Surround::default();
        // What was picked in a schedule here, by rows that may be others by now.
        self.schedule_views.remove(&self.tab_sheet());
        self.through = through;
        self.sheet = view;
    }

    /// Whether the viewport the view is edited through is still there, on its sheet and of the view.
    pub(crate) fn through_holds(&self) -> bool {
        let Some(through) = self.through else { return true };
        let m = &self.session.model;
        let on = matches!(m.elements.get(through.viewport), Some(Element::Viewport(vp)) if m.same(vp.sheet, through.sheet));
        on && m.sheet(through.sheet).is_some() && self.editable_on_sheet(through.viewport) == Ok(self.sheet)
    }

    /// Where the view edited on the sheet stands now, given to the canvas before it is drawn: an edit may have moved it.
    pub(crate) fn frame_through(&mut self) {
        let Some(through) = self.through.filter(|_| !self.passive) else {
            self.canvas.framed = None;
            return;
        };
        let (Sheet::Plan(inner) | Sheet::Ceiling(inner) | Sheet::Section(inner) | Sheet::Drafting(inner) | Sheet::Table(inner)) =
            self.sheet
        else {
            return;
        };
        let model = &self.session.model;
        let kept = self.surround.framed.as_ref().filter(|(m, t, f)| Arc::ptr_eq(m, model) && *t == through && f.inner == inner);
        let framed = match kept {
            Some((.., framed)) => Some(*framed),
            None => Framed::of(model, through, inner),
        };
        self.canvas.framed = framed;
        self.surround.framed = framed.map(|f| (Arc::clone(model), through, f));
    }

    /// The viewport a view is edited through and the scale it is placed at: the one scale the window shows and changes there.
    pub(crate) fn placed_scale(&self) -> Option<(Id, f64)> {
        let through = self.through?;
        match self.session.model.elements.get(through.viewport) {
            Some(Element::Viewport(vp)) => Some((through.viewport, vp.scale)),
            _ => None,
        }
    }

    /// The scale the view on screen is drawn at, when that isn't its own: a viewport placed at a scale of its own letters and
    /// weighs its lines at that one.
    pub(crate) fn scale_through(&self) -> Option<f64> {
        let through = self.through.filter(|_| !self.passive)?;
        let m = &self.session.model;
        let Some(Element::Viewport(vp)) = m.elements.get(through.viewport) else { return None };
        (vp.scale != graphics::scale_of(m, vp.view)).then_some(vp.scale)
    }

    /// The ground of a view about to be drawn in `rect`: its paper, or, for one edited on its sheet, the sheet round it, faded,
    /// and the view's own paper on it; until the view has a drawing of its own (`ready`), the sheet's of it. The painter the
    /// view's drawing goes through, which keeps it to its frame.
    pub(crate) fn view_ground(&mut self, ui: &Ui, rect: Rect, ready: bool) -> Painter {
        let p = ui.painter_at(rect);
        let paper = crate::canvas::color(bimcraft_core::render::PAPER);
        let (Some(framed), Some(view)) = (self.canvas.framed, self.canvas.framed.and_then(|f| self.canvas.view(f.paper))) else {
            p.rect_filled(rect, 0.0, paper);
            return p;
        };
        let model = Arc::clone(&self.session.model);
        self.refresh_surround(ui, &model, framed.paper);
        p.rect_filled(rect, 0.0, pal().desk);
        let own = ui.painter_at(self.canvas.clip(rect));
        let frame = framed.on_screen(view, rect);
        // Zoomed right into the view, its opaque ground covers even the last edge of the sheet.
        if !(ready && frame.contains_rect(p.clip_rect()))
            && let Some(size) = model.sheet_paper(framed.paper)
        {
            let corner = |q: P2| rect.min + egui::Vec2::from(view.px(q));
            let on = Rect::from_two_pos(corner(P2(0.0, 0.0)), corner(size));
            p.rect(on, 0.0, crate::canvas::sheet_paper(), Stroke::new(1.0, pal().border), StrokeKind::Outside);
            if self.paper.drawn.as_ref().is_some_and(|(_, id, _)| *id == framed.paper) {
                let place = Place {
                    origin: corner(P2(0.0, size.1)),
                    k: (view.scale / DENSITY) as f32,
                    paper: true,
                    dark: style::sheets_dark(),
                    hide: None,
                };
                let k = view.scale / DENSITY * f64::from(ui.ctx().pixels_per_point());
                let pictures = self.paper.textures(ui.ctx(), k, &mut self.pictures);
                let mut faded = p.clone();
                faded.multiply_opacity(FADED);
                self.paint_paper(ui, &faded, place, &[], None, &pictures);
                if !ready && let Some((_, _, d)) = &self.paper.drawn {
                    paint(&own, place, d, &[], None, self.thin, &pictures);
                }
            }
        }
        if ready {
            own.rect_filled(frame, 0.0, paper);
        }
        p.rect_stroke(frame, 0.0, Stroke::new(3.0, pal().accent), StrokeKind::Outside);
        // Its name on a tab over the corner: what tells a view gone into from one only selected.
        let ink = style::ink_on(pal().accent);
        let name = p.layout_no_wrap(self.view_name(self.sheet), egui::FontId::proportional(12.5), ink);
        let tab = Rect::from_min_size(frame.min - vec2(3.0, name.size().y + 7.0), name.size() + vec2(16.0, 6.0));
        p.rect_filled(tab, 0.0, pal().accent);
        p.galley(tab.min + vec2(8.0, 3.0), name, ink);
        own
    }

    /// The sheet's drawing brought up to the project as it is: the worker's when it has come, and one asked for once edits
    /// have paused.
    fn refresh_surround(&mut self, ui: &Ui, model: &Arc<Model>, id: Id) {
        let done = self.surround.work.as_ref().and_then(crate::view_worker::Latest::take);
        if let Some((made_of, _, d, busy)) = done.filter(|(_, of, ..)| *of == id) {
            self.show_paper(made_of, id, d, busy);
        }
        if self.paper.current(model, id) {
            return;
        }
        let now = ui.input(|i| i.time);
        let (since, asked) = match &self.surround.seen {
            Some((m, since, asked)) if Arc::ptr_eq(m, model) => (*since, *asked),
            _ => {
                self.surround.seen = Some((Arc::clone(model), now, false));
                (now, false)
            }
        };
        if asked {
            return;
        }
        let left = since + PAUSE - now;
        if left > 0.0 || self.canvas.dragging() {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.05)));
            return;
        }
        let wake = ui.ctx().clone();
        let busy = self.paper.busy_on(id);
        let work = self.surround.work.get_or_insert_with(|| {
            let draw = |(model, id, mut busy): SheetJob, cancel: &crate::view_worker::Cancel| {
                let d = sheet::draw_on_screen(&model, id, &mut busy).filter(|_| !cancel.cancelled())?;
                Some((model, id, Arc::new(d), busy))
            };
            crate::view_worker::Latest::new(draw, move || wake.request_repaint())
        });
        work.request((Arc::clone(model), id, busy));
        // A worker that can't start leaves the sheet faded as it was: it is drawn afresh on leaving.
        let _ = work.start();
        let _ = work.take_error();
        self.surround.seen = Some((Arc::clone(model), since, true));
    }

    /// Whether a double click outside the view edited on its sheet finishes: not while a tool, a sketch or a note has the hand.
    pub(crate) fn double_click_leaves(&self) -> bool {
        self.can_finish_view() && !self.passive && self.tool == Tool::Modify && self.writing().is_none() && !self.schedule_writes()
    }
}
