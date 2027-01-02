//! Sheets in the desktop app: the core's drawing of a sheet (its title block, its views at their
//! scales, its schedules and notes) made at paper density once per change, and scaled as the view
//! zooms, so lettering and line weights keep to the paper. Click a view to select it, drag it (or
//! a note) to move it, double-click it to edit it here (`onsheet.rs`) or open it; click a label of the title block selected to type
//! over it (`title_block_labels.rs`); the Text tool writes on the paper. Properties
//! shows the sheet's parameters when nothing is selected.

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::graphics::{Look, VisualStyle};
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::render::{Drawing, PAPER, Part, Prim, Rgb, View};
use bimcraft_core::schedule;
use bimcraft_core::sheet::{self, DENSITY, Frame, split};
use bimcraft_i18n::msg;
use egui::{Color32, PointerButton, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureId, TextureOptions, Ui, vec2};
use serde_json::json;

use crate::browser::{BrowserDrag, DragPlace};
use crate::canvas::{PICK, Place, SNAP, click_modifiers, paint};
use crate::lang::{t, tf};
use crate::pictures;
use crate::retained::{self, Retained, Shown};
use crate::style::pal;
use crate::view_worker::{Cancel, Latest};
use crate::{BimApp, SCHEDULES, Sheet, Status, Tool};

/// A viewport's title being dragged by hand: the viewport, its type, its type's offset when picked up, and the paper point
/// picked up at.
#[derive(Clone)]
struct TitleDrag {
    viewport: Id,
    start_offset: P2,
    from: P2,
}

/// The sheet on screen, between frames: its drawing and the pictures in it, and a view being
/// dragged (from which paper point).
#[derive(Default)]
pub struct Papers {
    pub(crate) drawn: Option<(Arc<Model>, Id, Arc<Drawing>)>,
    /// Its views found too busy to show as lines.
    pub(crate) busy: sheet::Busy,
    pictures: Vec<TextureHandle>,
    /// How many pixels a side each of the project's pictures among them was asked at; none until the drawing's are sent.
    sides: Option<Vec<u32>>,
    /// The ground the pictures were made for: none for white paper, the dark paper's under Dark Sheets.
    ground: Option<Color32>,
    /// The viewports whose schedules go on past every sheet, what each leaves over, and whether another can carry it on.
    lost: Vec<(Id, split::Left, bool)>,
    /// What the viewport shown in Properties leaves of its schedule, worked out once a change.
    left: Option<(Arc<Model>, Id, Option<split::Left>)>,
    /// The drawing as the card draws it, and the zoom it is shown at, since when.
    layers: Vec<Layer>,
    zoom: Option<(f32, f64)>,
    /// Who makes the layers for the zoom and the tints they are shown at.
    work: Option<Latest<SheetJob, Vec<retained::Made>>>,
    /// The grips of the placed schedule selected.
    pub(crate) table: crate::schedpaper::Placed,
    /// The labels of the title block selected, and the one being typed over.
    pub(crate) labels: crate::title_block_labels::Labels,
    drag: Option<P2>,
    title_drag: Option<TitleDrag>,
    /// The rebar detail on screen between frames: drawn once a change, as a sheet is.
    pub(crate) detail: Option<(Arc<Model>, Id, Arc<Drawing>)>,
}

/// What of a sheet the card draws at once, in the drawing's order: its primitives up to a picture, kept on the card, or the
/// picture (which of the sheet's), a texture egui draws.
enum Layer {
    Kept(Arc<Drawing>, Box<Retained>),
    Picture(Arc<Drawing>, usize),
}

/// A sheet's layers' triangles asked of a worker.
struct SheetJob {
    pipeline: Arc<retained::Pipeline>,
    layers: Vec<Arc<Drawing>>,
    look: retained::Look,
    selected: Vec<Id>,
    hovered: Option<Id>,
}

fn sheet_job(job: SheetJob, cancel: &Cancel) -> Option<Vec<retained::Made>> {
    let SheetJob { pipeline, layers, look, selected, hovered } = job;
    layers.into_iter().map(|d| retained::make(&pipeline, d, look, &selected, hovered, &|| cancel.cancelled())).collect()
}

/// More pictures than this and the sheet is drawn by egui whole: each cuts it in two.
const MOST_PICTURES: usize = 64;

/// How long after its last step a zoom has stopped, seconds: the sheet is then made for where it stopped.
const ZOOM_STOPS: f64 = 0.12;

/// `d` cut into layers at its pictures, what `before` kept handed on in order: an edit changes little of a sheet. Empty, too many.
fn layers(d: &Arc<Drawing>, before: Vec<Layer>) -> Vec<Layer> {
    let mut before = before.into_iter().filter_map(|l| match l {
        Layer::Kept(_, kept) => Some(kept),
        Layer::Picture(..) => None,
    });
    let pictures: Vec<usize> = (0..d.prims.len()).filter(|i| matches!(d.prims.get(*i), Some(Prim::Image { .. }))).collect();
    if pictures.is_empty() {
        return vec![Layer::Kept(Arc::clone(d), before.next().unwrap_or_default())];
    }
    if pictures.len() > MOST_PICTURES {
        return Vec::new();
    }
    let part = |range: std::ops::Range<usize>| {
        let mut part = Drawing::new(d.view);
        part.prims = d.prims.get(range.clone()).unwrap_or_default().to_vec();
        part.owners = d.owners.get(range.clone()).unwrap_or_default().to_vec();
        part.parts = d.parts.get(range).unwrap_or_default().to_vec();
        Arc::new(part)
    };
    let mut out = Vec::new();
    let mut from = 0;
    for (n, i) in pictures.into_iter().enumerate() {
        if from < i {
            out.push(Layer::Kept(part(from..i), before.next().unwrap_or_default()));
        }
        out.push(Layer::Picture(part(i..i + 1), n));
        from = i + 1;
    }
    if from < d.prims.len() {
        out.push(Layer::Kept(part(from..d.prims.len()), before.next().unwrap_or_default()));
    }
    out
}

impl Papers {
    /// What viewport `id` leaves of its schedule for one that carries it on.
    pub(crate) fn left(&mut self, model: &Arc<Model>, id: Id) -> Option<split::Left> {
        if let Some((_, _, left)) = self.left.as_ref().filter(|(m, at, _)| Arc::ptr_eq(m, model) && *at == id) {
            return *left;
        }
        let left = split::left(model, id);
        self.left = Some((Arc::clone(model), id, left));
        left
    }

    /// Whether the zoom, `k` this frame, has stopped; until it has, a frame is asked for when it will have.
    fn zoom_stopped(&mut self, ui: &Ui, k: f32) -> bool {
        let now = ui.input(|i| i.time);
        let since = match self.zoom {
            Some((last, since)) if last == k => since,
            Some(_) => now,
            None => f64::NEG_INFINITY,
        };
        self.zoom = Some((k, since));
        let left = ZOOM_STOPS - (now - since);
        if left > 0.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left.min(ZOOM_STOPS)));
        }
        left <= 0.0
    }

    /// Whether a worker is making layers.
    #[cfg(test)]
    pub(crate) fn at_work(&self) -> bool {
        self.work.as_ref().is_some_and(Latest::busy)
    }

    /// Draws the sheet's layers where `at` puts them, from what the card keeps of them, and asks a worker for what they lack: at
    /// another zoom once it has stopped, or gone too far to pass for it. The frame waits for none of it.
    #[allow(clippy::too_many_arguments)]
    fn paint_kept(
        &mut self,
        ui: &Ui,
        pipeline: &Arc<retained::Pipeline>,
        p: &egui::Painter,
        at: Place,
        selected: &[Id],
        hovered: Option<Id>,
        thin: bool,
        pictures: &[TextureId],
    ) {
        for made in self.work.as_ref().and_then(Latest::take).into_iter().flatten() {
            if let Some(kept) = self.layers.iter_mut().find_map(|l| match l {
                Layer::Kept(d, kept) if made.of(d) => Some(kept),
                _ => None,
            }) {
                kept.adopt(made);
            }
        }
        // Without its worker a layer is made in the frame, from nothing.
        if self.work.as_ref().is_some_and(|w| w.take_error().is_some()) {
            for layer in &mut self.layers {
                if let Layer::Kept(_, kept) = layer {
                    **kept = Retained::default();
                }
            }
        }
        let (mut stale, mut far) = (false, false);
        for layer in &mut self.layers {
            match layer {
                Layer::Kept(d, kept) => match kept.paint_sheet(ui.ctx(), pipeline, p, at, d, selected, hovered, thin) {
                    Shown::Not => paint(p, at, d, selected, hovered, thin, &[]),
                    Shown::Stale(k) => (stale, far) = (true, far || !retained::NEAR.contains(&k)),
                    Shown::Exact => {}
                },
                Layer::Picture(d, n) => paint(p, at, d, selected, hovered, thin, pictures.get(*n..).unwrap_or_default()),
            }
        }
        let still = self.zoom_stopped(ui, at.k);
        if !stale {
            return;
        }
        let wake = ui.ctx().clone();
        let work = self.work.get_or_insert_with(|| Latest::new(sheet_job, move || wake.request_repaint()));
        // One at a time, for where the sheet is when it starts.
        if !work.busy() && (still || far) {
            let layers = self.layers.iter().filter_map(|l| match l {
                Layer::Kept(d, _) => Some(Arc::clone(d)),
                Layer::Picture(..) => None,
            });
            work.request(SheetJob {
                pipeline: Arc::clone(pipeline),
                layers: layers.collect(),
                look: retained::Look::sheet(ui.ctx(), p, at, thin),
                selected: selected.to_vec(),
                hovered,
            });
        }
        // One that doesn't start is asked for again by the next frame.
        let _ = work.start();
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
    }
}

/// What viewport's `left` over says: that it draws nothing, where nothing is left for it; how many rows are on no sheet or, where every row is on one, that group headings or totals are.
pub(crate) fn left_over(left: split::Left) -> String {
    if left.idle {
        t(msg!("Nothing is left to continue here")).to_string()
    } else if left.rows > 0 {
        tf(msg!("Rows on no sheet: {}"), &[&left.rows.to_string()])
    } else {
        t(msg!("The last totals are on no sheet")).to_string()
    }
}

/// The project's sheets, to pick one to continue a schedule on.
pub(crate) fn sheets_menu(ui: &mut Ui, model: &Model) -> Option<Id> {
    let mut on = None;
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        for sheet in model.sheets() {
            let Some(s) = model.sheet(sheet) else { continue };
            if ui.button(format!("{} - {}", s.number, t(&s.name))).clicked() {
                on = Some(sheet);
                ui.close();
            }
        }
    });
    on
}

/// What to say of a schedule placed past the paper's edge, and of the sheet.
const PAST: &str =
    msg!("{} goes past the paper's edge on {}: move it, or stand it in blocks side by side with Split Schedule in Properties");
/// The ink of a warning on the paper, which reads on white and on the dark paper of Dark Sheets alike.
const LOST: Color32 = Color32::from_rgb(0xCC, 0x20, 0x20);

/// How wide the border round a hovered or selected frame draws, screen points, at any zoom; and the line round the part of
/// it the pointer is not on (a view's title, or the view when the pointer is on its title, which a drag moves alone).
const BORDER: f32 = 3.0;
const BORDER_THIN: f32 = 1.0;

/// A line `width` wide round the turned box `corners` (screen points, in order), all of it outside the box, so what is drawn
/// at the box's own edge still shows.
fn border(p: &egui::Painter, corners: [Pos2; 4], width: f32, colour: Color32) {
    let [a, b, c, d] = corners;
    let (along, down) = ((b - a).normalized() * (width / 2.0), (d - a).normalized() * (width / 2.0));
    let ring = vec![a - along - down, b + along - down, c + along + down, d - along + down];
    if ring.iter().all(|q| q.x.is_finite() && q.y.is_finite()) {
        p.add(Shape::closed_line(ring, Stroke::new(width, colour)));
    }
}

/// Whether all of `pane` lies inside the turned box `corners`: none of a border round the box would show in it.
fn covers(corners: [Pos2; 4], pane: Rect) -> bool {
    let inside = |q: Pos2| {
        let side = |i: usize| {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x)
        };
        let s = [side(0), side(1), side(2), side(3)];
        s.iter().all(|v| *v > 0.0) || s.iter().all(|v| *v < 0.0)
    };
    [pane.left_top(), pane.right_top(), pane.right_bottom(), pane.left_bottom()].into_iter().all(inside)
}

/// What a picture on a sheet is of, which says how dark paper shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pictured {
    /// A view drawn in lines (a section, an elevation, a detail of one, a 3D view in hidden line or wireframe).
    Lines,
    /// A shaded 3D view, or a scan's points behind a section's lines: their own colours on the paper.
    Shaded,
    /// A photo, a schedule's picture, anything of the user's.
    Photo,
}

/// The pixels of a picture of `what` for dark paper, or none where it is shown as it is.
pub(crate) fn for_dark(what: Pictured, rgba: &[u8]) -> Option<Vec<Color32>> {
    use crate::canvas::color;
    let (pixels, _) = rgba.as_chunks::<4>();
    match what {
        Pictured::Photo => None,
        // Paper and ink swap, as a section's picture does on a dark canvas.
        Pictured::Lines => Some(pixels.iter().map(|&[r, g, b, _]| color(Rgb(r, g, b))).collect()),
        // The model shaded as ever: only its ground is the paper's, as the 3D view's is.
        Pictured::Shaded => {
            let ground = color(PAPER);
            let shown = |&[r, g, b, _]: &[u8; 4]| if Rgb(r, g, b) == PAPER { ground } else { Color32::from_rgb(r, g, b) };
            Some(pixels.iter().map(shown).collect())
        }
    }
}

/// What the picture a viewport `owner` of `model` draws is of: a view's own drawing of itself, or a photo. `part` tells a section's
/// scan, whose edges are lines over it, from a picture of its lines.
pub(crate) fn pictured(model: &Model, owner: Option<Id>, part: Part, prim: &Prim) -> Pictured {
    // A picture with a fuller one behind it is a schedule's photo; one a view fills with its own colour is ink already.
    if !matches!(prim, Prim::Image { full: None, ink: false, .. }) {
        return Pictured::Photo;
    }
    let Some(Element::Viewport(vp)) = owner.and_then(|id| model.elements.get(id)) else { return Pictured::Photo };
    match model.elements.get(vp.view) {
        Some(Element::Section(_) | Element::Elevation(_) | Element::DetailView(_)) if part == Part::Picture => Pictured::Shaded,
        Some(Element::Section(_) | Element::Elevation(_) | Element::DetailView(_)) => Pictured::Lines,
        Some(Element::View3D(_)) if Look::of(model, vp.view).style() == VisualStyle::Shaded => Pictured::Shaded,
        Some(Element::View3D(_)) => Pictured::Lines,
        _ => Pictured::Photo,
    }
}

impl Papers {
    /// The drawing of the sheet on screen.
    #[cfg(test)]
    pub(crate) fn drawing(&self) -> Option<Arc<Drawing>> {
        self.drawn.as_ref().map(|(_, _, d)| Arc::clone(d))
    }

    /// Keeps `d`, sheet `id` of `model`, as the drawing on screen, and `busy`, its views too busy to show as lines.
    fn show(&mut self, model: Arc<Model>, id: Id, d: Arc<Drawing>, busy: sheet::Busy) {
        self.sides = None;
        self.busy = busy;
        let carried = |vp: Id| split::left(&model, vp).is_some_and(|l| l.next.is_none() && l.lines > 0);
        self.lost = split::lost(&model, id).into_iter().map(|(vp, left)| (vp, left, carried(vp))).collect();
        // Another sheet's layers are of another zoom: this one's first frame makes its own.
        let before = std::mem::take(&mut self.layers);
        let same = self.drawn.as_ref().is_some_and(|(_, last, _)| *last == id);
        self.layers = layers(&d, if same { before } else { Vec::new() });
        self.drawn = Some((model, id, d));
    }

    /// The pictures of the sheet on screen, each of its drawing's pixels `k` of the screen's large: sent once a drawing, and again
    /// where the view has zoomed in past what one was sent at. The project's own, a placed picture and a schedule's photo, are
    /// `sent`'s, the store's.
    pub(crate) fn textures(&mut self, ctx: &egui::Context, k: f64, sent: &mut pictures::Pictures) -> Vec<TextureId> {
        let Some((model, _, d)) = &self.drawn else { return Vec::new() };
        let sides: Vec<u32> = d.prims.iter().filter_map(|p| pictures::side(p, k)).map(|(_, side)| side).collect();
        // Dark paper is a look: a new ground sends the pictures again, and never draws the sheet again.
        let ground = crate::style::sheets_dark().then(|| crate::canvas::color(PAPER));
        if self.ground != ground || self.sides.as_ref().is_none_or(|last| sides.iter().zip(last).any(|(now, was)| now > was)) {
            self.pictures = crate::canvas::load_pictures(ctx, d, ("sheet picture", TextureOptions::LINEAR), k, sent);
            // On dark paper a view's own picture of itself is made for it; a photo stays the store's.
            if ground.is_some() {
                let images = d.prims.iter().zip(&d.owners).zip(&d.parts).filter(|((p, _), _)| matches!(p, Prim::Image { .. }));
                for (texture, ((p, owner), part)) in self.pictures.iter_mut().zip(images) {
                    if let Prim::Image { width, height, rgba, .. } = p
                        && let Some(pixels) = for_dark(pictured(model, *owner, *part, p), rgba)
                        && pixels.len() == *width as usize * *height as usize
                    {
                        let image = egui::ColorImage::new([*width as usize, *height as usize], pixels);
                        *texture = ctx.load_texture("sheet picture", image, TextureOptions::LINEAR);
                    }
                }
            }
            (self.sides, self.ground) = (Some(sides), ground);
        }
        self.pictures.iter().map(TextureHandle::id).collect()
    }

    /// Whether the drawing kept is sheet `id`'s, of `model` as it is.
    pub(crate) fn current(&self, model: &Arc<Model>, id: Id) -> bool {
        matches!(&self.drawn, Some((m, s, _)) if Arc::ptr_eq(m, model) && *s == id)
    }

    /// The views of sheet `id` found too busy to show as lines, for its next drawing: none when another was on screen.
    pub(crate) fn busy_on(&self, id: Id) -> sheet::Busy {
        self.drawn.as_ref().filter(|(_, s, _)| *s == id).map(|_| self.busy.clone()).unwrap_or_default()
    }

    /// Lets go of a view or a title being dragged.
    pub(crate) fn let_go(&mut self) {
        (self.drag, self.title_drag) = (None, None);
    }
}

impl BimApp {
    /// The sheet and the faded background of an in-place edit share the same layers, including pictures between them.
    pub(crate) fn paint_paper(
        &mut self,
        ui: &Ui,
        p: &egui::Painter,
        at: Place,
        selected: &[Id],
        hovered: Option<Id>,
        pictures: &[TextureId],
    ) {
        if !self.paper.layers.is_empty()
            && let Some(pipeline) = self.card.canvas()
        {
            self.paper.paint_kept(ui, &pipeline, p, at, selected, hovered, self.thin, pictures);
        } else if let Some((_, _, d)) = &self.paper.drawn {
            paint(p, at, d, selected, hovered, self.thin, pictures);
        }
    }

    /// Keeps `d`, sheet `id` of `model`, as the drawing on screen, and says once which of its views were too busy to show as lines.
    pub(crate) fn show_paper(&mut self, model: Arc<Model>, id: Id, d: Arc<Drawing>, mut busy: sheet::Busy) {
        let untold = busy.untold(&model);
        if !untold.is_empty() {
            let text = tf(msg!("Too many edges to show as lines on the sheet, so shown as a picture: {}"), &[&untold.join(", ")]);
            self.status = Status { text, error: false, folders: Vec::new() };
        }
        self.paper.show(model, id, d, busy);
    }

    /// Sheet `id`, filling `ui`.
    pub(crate) fn paper_view(&mut self, ui: &mut Ui, id: Id) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::CLICK | Sense::DRAG);
        let model = Arc::clone(&self.session.model);
        let Some(size) = model.sheet_paper(id) else { return };
        // The whole paper and what stands past its edge.
        let fit = |w: u32, h: u32| crate::onsheet::fit(crate::onsheet::whole(&model, id).unwrap_or([P2(0.0, 0.0), size]), w, h);
        let Some((view, local)) = self.canvas.navigate(ui, &response, rect, id, fit) else { return };
        // A label typed over may change the project: the sheet is drawn as it is after.
        self.label_field(ui, id, &view, rect);
        let model = Arc::clone(&self.session.model);
        // Title block corners take a schedule's own corners, as object snap does in a plan.
        let snap = self.snaps_now().endpoint;
        // A view or a schedule dragged out of the Project Browser and let go over the paper: `place` makes the
        // viewport where the pointer is, as the command would; any other release here changes nothing.
        if let Some(drag) = response.dnd_release_payload::<BrowserDrag>() {
            if let Some(place) = drag.place.clone()
                && let Some(q) = ui.input(|i| i.pointer.latest_pos()).filter(|q| rect.contains(*q))
            {
                let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
                if (0.0..=size.0).contains(&p.0) && (0.0..=size.1).contains(&p.1) {
                    let (at, _) = place_target(&model, id, &place, p, view.scale, snap);
                    self.drop_on_sheet(id, place, at);
                }
            }
            // The model changed (or this was a release elsewhere): the next frame draws the sheet afresh.
            return;
        }
        // Where the pointer is on the paper, for the others in a Co-Work session.
        self.cowork_seen.pointer = local.map(|q| (id, view.mm(q)));
        let writing = self.writing();
        if self.tool != Tool::Modify {
            self.paper.title_drag = None;
        }
        self.image_grip_drag(ui, &response, rect, &view, id, None);
        let (grips, on_grip) = self.schedule_grips(ui, &response, &model, &view, rect);
        let gripped = self.image_grip.is_some() || on_grip;
        if !self.paper.current(&model, id) {
            let mut busy = self.paper.busy_on(id);
            let d = sheet::draw_on_screen(&model, id, &mut busy).unwrap_or_else(|| Drawing::new(view));
            self.show_paper(Arc::clone(&model), id, Arc::new(d), busy);
        }
        let papers = &mut self.paper;
        let Some((_, _, d)) = &papers.drawn else { return };
        let d = Arc::clone(d);
        // What stands on the sheet in a frame of its own, as the drawing lists it: hovering and dragging ask the model nothing.
        let frames = &d.frames;
        let k = view.scale / DENSITY * f64::from(ui.ctx().pixels_per_point());
        let pictures = papers.textures(ui.ctx(), k, &mut self.pictures);
        // The drawing's pixels on screen: the paper's top left corner, k screen px a drawing px.
        let at = Place {
            origin: rect.min + vec2(view.px(P2(0.0, size.1)).0, view.px(P2(0.0, size.1)).1),
            k: (view.scale / DENSITY) as f32,
            paper: true,
            dark: crate::style::sheets_dark(),
            hide: writing,
        };
        let drawn = |q: Pos2| ((q.x - at.origin.x) / at.k, (q.y - at.origin.y) / at.k);
        // Through the drawing's grid: the pointer is looked under at every frame.
        let pick = |q: Pos2| d.pick_all_kept(drawn(q), PICK / at.k).first().copied();
        let modify = self.tool == Tool::Modify;
        let hovered = local.map(|(x, y)| rect.min + vec2(x, y)).filter(|_| modify && self.paper.drag.is_none()).and_then(pick);
        self.note_grip_press(ui, &response);
        let papers = &mut self.paper;
        // The viewport whose title is under `q` on the paper, the last drawn on top, within 1 mm of the title's box.
        let title_at = |q: Pos2| -> Option<Id> {
            let paper = view.mm((q.x - rect.min.x, q.y - rect.min.y));
            let on = |f: &&Frame| {
                f.title.is_some_and(|[lo, hi]| {
                    paper.0 >= lo.0 - 1.0 && paper.0 <= hi.0 + 1.0 && paper.1 >= lo.1 - 1.0 && paper.1 <= hi.1 + 1.0
                })
            };
            frames.iter().rev().find(on).map(|f| f.id)
        };
        // A title dragged moves its own viewport's title offset, leaving other viewports of its type and the viewport
        // frame where they are; a view dragged moves the view.
        if response.drag_started_by(PointerButton::Primary)
            && modify
            && self.note_grip.is_none()
            && !gripped
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            if let Some(vid) = title_at(o)
                && let Some(Element::Viewport(v)) = model.elements.get(vid)
            {
                papers.drag = None;
                papers.title_drag =
                    Some(TitleDrag { viewport: vid, start_offset: v.title_offset, from: view.mm((o.x - rect.min.x, o.y - rect.min.y)) });
                self.grab(vid);
            } else if let Some(vp) = pick(o).filter(|v| {
                matches!(
                    model.elements.get(v),
                    Some(Element::Viewport(_) | Element::Text(_) | Element::Annotation(_) | Element::Table(_) | Element::Image(_))
                )
            }) {
                papers.title_drag = None;
                papers.drag = Some(view.mm((o.x - rect.min.x, o.y - rect.min.y)));
                self.grab(vp);
            }
        }
        let now = ui.input(|i| i.pointer.latest_pos()).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        let papers = &mut self.paper;
        if papers.title_drag.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            papers.title_drag = None;
        }
        let title_by = papers.title_drag.as_ref().zip(now).map(|(td, to)| {
            let d = to - td.from;
            P2(d.0.round(), d.1.round())
        });
        let drag_move = papers.drag.zip(now).map(|(from, to)| {
            let raw = P2((to.0 - from.0).round(), (to.1 - from.1).round());
            match self.selection.as_slice() {
                [one] => element_corners(&model, *one, id)
                    .map_or((raw, None), |corners| snap_drag(&model, id, *one, &corners, raw, view.scale, snap)),
                _ => (raw, None),
            }
        });
        let by = drag_move.map(|(by, _)| by);
        let snapped_corner = drag_move.and_then(|(_, corner)| corner);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, pal().desk);
        let sheet_rect = Rect::from_two_pos(at.origin, rect.min + vec2(view.px(P2(size.0, 0.0)).0, view.px(P2(size.0, 0.0)).1));
        p.rect(sheet_rect, 0.0, crate::canvas::sheet_paper(), Stroke::new(1.0, pal().border), StrokeKind::Outside);
        // A view, a schedule or a table keeps its own colours, a border round it when the pointer is on it or it is selected:
        // lit as a note or a tag is, its white ground and its solid arrows would take one tint and the arrows be lost.
        let framed = |id: &Id| frames.iter().any(|f| f.id == *id);
        let lit: Vec<Id> = self.selection.iter().copied().filter(|s| !framed(s)).collect();
        let lit_under = hovered.filter(|h| !framed(h));
        self.paint_paper(ui, &p, at, &lit, lit_under, &pictures);
        self.image_frames(&p, rect, &view, id, hovered);
        self.image_grip_overlay(ui, &p, rect, &view, id);
        // Rows on no sheet are said under their schedule, on screen and never on paper.
        let mut on: Option<(Id, Id)> = None;
        for (vp, left, more) in &self.paper.lost {
            let Some(corners) = frames.iter().find(|f| f.id == *vp).map(|f| f.corners) else { continue };
            let (x, y) = corners.iter().fold((f64::MAX, f64::MAX), |(x, y), q| (x.min(q.0), y.min(q.1)));
            let at = rect.min + vec2(view.px(P2(x, y)).0, view.px(P2(x, y)).1 + 4.0);
            let mut said = left_over(*left);
            if *more {
                said = format!("{said}. {}", t(msg!("Continue on Sheet places them.")));
            }
            let drawn = p.text(at, egui::Align2::LEFT_TOP, &said, egui::FontId::proportional(13.0), LOST);
            let line = ui.scope_id().with(("left over", *vp));
            if !*more {
                ui.interact(drawn, line, Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
                continue;
            }
            let r = ui.interact(drawn, line, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
            if r.hovered() {
                p.hline(drawn.x_range(), drawn.bottom(), Stroke::new(1.0, LOST));
            }
            egui::Popup::menu(&r).show(|ui| on = sheets_menu(ui, &model).map(|sheet| (*vp, sheet)).or(on));
        }
        if let Some((vp, sheet)) = on {
            self.continue_on(vp, sheet);
        }
        crate::cowork::paint_plan(&p, &self.cowork, &self.cowork_seen, &model, ("sheet", id), rect, &view, (&d, at));
        let on_title = local.map(|(x, y)| rect.min + vec2(x, y)).filter(|_| modify && self.paper.drag.is_none()).and_then(title_at);
        let screen = |q: P2| rect.min + vec2(view.px(q).0, view.px(q).1);
        for f in frames.iter() {
            let ink = crate::style::lit_pal(at.white());
            let colour = match (self.selection.contains(&f.id), hovered == Some(f.id) || on_title == Some(f.id)) {
                (true, _) => ink.accent,
                (false, true) => ink.hover,
                (false, false) => continue,
            };
            // On its title, which a drag moves alone, the title takes the border and the view the thin line.
            let (frame, title) = if on_title == Some(f.id) { (BORDER_THIN, BORDER) } else { (BORDER, BORDER_THIN) };
            let corners = f.corners.map(screen);
            if covers(corners, rect) {
                // Zoomed in until its edges are off screen: the border runs along the inside of the pane, so a selected view still says so.
                p.rect_stroke(rect, 0.0, Stroke::new(frame, colour), StrokeKind::Inside);
            } else {
                border(&p, corners, frame, colour);
            }
            if let Some([lo, hi]) = f.title {
                border(&p, [P2(lo.0, hi.1), hi, P2(hi.0, lo.1), lo].map(screen), title, colour);
            }
        }
        let title_block = self.labelled(&model, id);
        if title_block.is_some() && self.paper.drag.is_none() {
            let under = local.filter(|_| hovered.is_none() || hovered == title_block).map(|q| view.mm(q));
            self.label_frames(ui, &p, &model, id, &view, rect, under, crate::style::lit_pal(at.white()).accent);
        }
        // A view or a schedule being dragged: the frame it would take at the pointer, a schedule at its own size, snapped
        // by its corners to the sheet border's or the title block's when one is near.
        if let Some(drag) = egui::DragAndDrop::payload::<BrowserDrag>(ui.ctx())
            && let Some(place) = drag.place.as_ref()
            && let Some(q) = now.filter(|q| (0.0..=size.0).contains(&q.0) && (0.0..=size.1).contains(&q.1))
            && let Some(sz) = place_size(&model, id, place)
        {
            let (at, snapped) = place_target(&model, id, place, q, view.scale, snap);
            let frame =
                Rect::from_center_size(rect.min + vec2(view.px(at).0, view.px(at).1), vec2(sz.0 as f32, sz.1 as f32) * (view.scale as f32));
            p.rect_stroke(frame, 0.0, Stroke::new(1.0, pal().accent), StrokeKind::Middle);
            if let Some(corner) = snapped {
                let at = rect.min + vec2(view.px(corner).0, view.px(corner).1);
                p.rect_stroke(Rect::from_center_size(at, vec2(7.0, 7.0)), 0.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle);
            }
        }
        // Rotate on a sheet: its centre and two clicks, or the Options Bar's angle.
        if matches!(self.tool, Tool::Rotate { .. }) {
            self.paper.drag = None;
            self.paper_rotate(ui, &response, &p, &model, id, &view, rect, frames);
            self.nav_bar(ui, rect, id);
            return;
        }
        // While a note is written here, the pointer is its editor's.
        if self.writing_in(id) {
            self.paper.drag = None;
            self.note_canvas(ui, &response, &p, at, &d);
            self.nav_bar(ui, rect, id);
            return;
        }
        self.note_grips(ui, &response, &p, at, &d, id);
        p.extend(grips);
        // Where a dragged view or table would go: its frame, moved and snapped.
        if let Some(by) = by {
            for vp in &self.selection {
                let outline = match model.elements.get(*vp) {
                    Some(Element::Image(im)) => im.corners(&model),
                    _ => frames.iter().find(|f| f.id == *vp).map(|f| f.corners),
                };
                if let Some(corners) = outline {
                    let pts: Vec<Pos2> = corners
                        .iter()
                        .map(|q| {
                            let (x, y) = view.px(P2(q.0 + by.0, q.1 + by.1));
                            rect.min + vec2(x, y)
                        })
                        .collect();
                    p.add(Shape::closed_line(pts, Stroke::new(1.0, pal().accent)));
                }
            }
            if let Some(corner) = snapped_corner {
                let at = rect.min + vec2(view.px(corner).0, view.px(corner).1);
                p.rect_stroke(Rect::from_center_size(at, vec2(9.0, 9.0)), 0.0, Stroke::new(1.5, pal().accent), StrokeKind::Middle);
            }
        }
        // Where a dragged title would go: its box, moved.
        if let (Some(td), Some(by)) = (&self.paper.title_drag, title_by)
            && let Some([lo, hi]) = frames.iter().find(|f| f.id == td.viewport).and_then(|f| f.title)
        {
            let corners =
                [P2(lo.0 + by.0, lo.1 + by.1), P2(hi.0 + by.0, lo.1 + by.1), P2(hi.0 + by.0, hi.1 + by.1), P2(lo.0 + by.0, hi.1 + by.1)];
            let pts: Vec<Pos2> = corners
                .iter()
                .map(|q| {
                    let (x, y) = view.px(*q);
                    rect.min + vec2(x, y)
                })
                .collect();
            p.add(Shape::closed_line(pts, Stroke::new(1.0, pal().accent)));
        }
        if response.drag_stopped()
            && let Some(td) = self.paper.title_drag.take()
            && let Some(by) = title_by
            && (by.0 != 0.0 || by.1 != 0.0)
            && self.finish_drag()
        {
            let new_offset = [td.start_offset.0 + by.0, td.start_offset.1 + by.1];
            self.run("modify", json!({"ids": [td.viewport], "title_offset": new_offset}));
        }
        if response.drag_stopped()
            && let Some(by) = std::mem::take(&mut self.paper.drag).and(by)
            && self.finish_drag()
            && (by.0 != 0.0 || by.1 != 0.0)
        {
            self.run("move", serde_json::json!({"ids": self.selection, "by": [by.0, by.1]}));
        }
        // The eyedropper's or the syringe's click is its own, whatever tool is in hand.
        if let (Some(transfer), Some(q)) = (self.transfer_keys(click_modifiers(ui)), self.clicked_at(&response)) {
            let found = pick(q);
            self.transfer_click(transfer, found);
            self.nav_bar(ui, rect, id);
            return;
        }
        // A double click on a view goes into it, or opens it; a click selects.
        if response.double_clicked()
            && let Some(note) = hovered.filter(|h| crate::notes::is_note(&model, *h))
        {
            self.edit_note(note);
            return;
        }
        if response.double_clicked()
            && let Some(table) = hovered.filter(|h| matches!(model.elements.get(*h), Some(Element::Table(_))))
        {
            self.open_table_editor(table);
            return;
        }
        // A double click on a placed Graphic Schedule opens its editor, as a table's does.
        if response.double_clicked()
            && let Some(view) = hovered.and_then(|id| match model.elements.get(id) {
                Some(Element::Viewport(v)) => Some(v.view),
                _ => None,
            })
            && matches!(model.elements.get(view), Some(Element::Schedule(sc)) if sc.graphic.is_some())
            && let Some(schedule) = model.elements.id(view)
        {
            self.open_table_editor(schedule);
            return;
        }
        // A double click goes into a view to edit it here; with Ctrl it opens in a tab of its own.
        if response.double_clicked()
            && !click_modifiers(ui).command
            && let Some(viewport) = hovered
            && self.enter_view(viewport)
        {
            ui.ctx().request_repaint();
            return;
        }
        if response.double_clicked()
            && let Some(viewport) = hovered
            && self.open_placed(viewport)
        {
            return;
        }
        if let Tool::ExportRegion(first) = self.tool {
            if let Some(cursor) = ui.input(|i| i.pointer.latest_pos()).filter(|c| rect.contains(*c)) {
                let screen = |a: P2| rect.min + vec2(view.px(a).0, view.px(a).1);
                crate::export::region_band(&p, first.map(screen), cursor);
            }
            if let Some(q) = self.clicked_at(&response) {
                self.export_region_at(view.mm((q.x - rect.min.x, q.y - rect.min.y)));
            }
            return;
        }
        if let Some(q) = self.clicked_at(&response) {
            self.finish_label();
            match pick(q) {
                found if modify => {
                    let (mods, on) = (click_modifiers(ui), view.mm((q.x - rect.min.x, q.y - rect.min.y)));
                    // The title block selected already, a click on its label types over it.
                    let label = mods.is_none() && (found.is_none() || found == title_block);
                    if !(label && self.open_label(&Arc::clone(&self.session.model), id, &view, on)) {
                        self.pick_up(found.into_iter().collect(), mods);
                    }
                }
                _ if self.tool == Tool::Paste => {
                    let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
                    self.paste_at(id, P2((p.0 * 2.0).round() / 2.0, (p.1 * 2.0).round() / 2.0));
                }
                // Notes in paper mm, to the half millimetre.
                _ if self.tool == Tool::Text => {
                    let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
                    self.write_note(id, P2((p.0 * 2.0).round() / 2.0, (p.1 * 2.0).round() / 2.0));
                }
                // An annotation symbol on the paper: its millimetres are the paper's.
                _ if self.tool == Tool::Component && self.placing_annotation().is_some() => {
                    if let Some((family, ty)) = self.placing_annotation() {
                        let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
                        if let Some(made) = self.run(
                            "annotation",
                            serde_json::json!({"family": family, "type": ty, "sheet": id,
                                "at": [p.0, p.1], "angle": self.component_angle}),
                        ) {
                            if let Some(id) = made["id"].as_u64() {
                                self.selection = vec![id];
                            }
                            self.set_tool(Tool::Modify);
                        }
                    }
                }
                _ if self.tool == Tool::Table => {
                    let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
                    self.place_table(id, P2((p.0 * 2.0).round() / 2.0, (p.1 * 2.0).round() / 2.0), bimcraft_core::table::TableKind::Table);
                }
                _ if self.tool == Tool::Legend => {
                    let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
                    self.place_table(id, P2((p.0 * 2.0).round() / 2.0, (p.1 * 2.0).round() / 2.0), bimcraft_core::table::TableKind::Legend);
                }
                _ if self.tool == Tool::NoteBlock => {
                    let p = view.mm((q.x - rect.min.x, q.y - rect.min.y));
                    self.place_table(id, P2((p.0 * 2.0).round() / 2.0, (p.1 * 2.0).round() / 2.0), bimcraft_core::table::TableKind::Notes);
                }
                _ => self.click_unplaced(Sheet::Paper(id)),
            }
        }
        self.context_menu(&response);
        self.nav_bar(ui, rect, id);
    }

    /// The tab the view, the schedule or the table viewport `id` shows opens in.
    pub(crate) fn placed_view(&self, id: Id) -> Option<Sheet> {
        let model = &self.session.model;
        let Some(Element::Viewport(v)) = model.elements.get(id) else { return None };
        let view = model.elements.id(v.view)?;
        match model.elements.get(view)? {
            Element::Level(_) | Element::PlanView(_) => Some(Sheet::Plan(view)),
            Element::Section(_) | Element::Elevation(_) => Some(Sheet::Section(view)),
            Element::DetailView(_) if model.plan_level(view).is_some() => Some(Sheet::Plan(view)),
            Element::DetailView(_) => Some(Sheet::Section(view)),
            Element::DraftingView(_) => Some(Sheet::Drafting(view)),
            Element::View3D(_) => Some(Sheet::View3D),
            Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::ColumnSchedule(_) => Some(Sheet::Table(view)),
            Element::Schedule(sc) if sc.is_graphic() => Some(Sheet::Table(view)),
            Element::Schedule(sc) => match schedule::builtin(Some(&sc.name), None) {
                Some((cat, _)) => SCHEDULES.iter().find(|(c, _)| *c == cat).map(|(c, _)| Sheet::Schedule(c)),
                None => Some(Sheet::Table(view)),
            },
            _ => None,
        }
    }

    /// Opens what viewport `id` shows in a tab of its own, a 3D view in the 3D tab from its own camera. Whether there is any.
    pub(crate) fn open_placed(&mut self, id: Id) -> bool {
        match self.placed_view(id) {
            Some(Sheet::View3D) => {
                let view = match self.session.model.elements.get(id) {
                    Some(Element::Viewport(v)) => self.session.model.elements.id(v.view),
                    _ => None,
                };
                self.open_3d(view);
            }
            Some(open) => self.open_sheet(open),
            None => return false,
        }
        true
    }

    /// Continue on Sheet: what viewport `id` leaves of its schedule goes on on `sheet`, and the status bar says how that went.
    pub(crate) fn continue_on(&mut self, id: Id, sheet: Id) {
        let Some(reply) = self.run("place", json!({"sheet": sheet, "continues": id})) else { return };
        let number = self.session.model.sheet(sheet).map(|s| s.number.clone()).unwrap_or_default();
        let left = reply["rows_left"].as_u64().unwrap_or(0);
        let text = if reply["warning"].is_string() {
            tf(msg!("Continued on sheet {}, past the paper's edge: move it, or give it fewer or shorter blocks in Properties"), &[&number])
        } else if left > 0 {
            tf(msg!("Sheet {} is full, and rows are left over: {}. Continue it from there."), &[&number, &left.to_string()])
        } else {
            tf(msg!("Continued on sheet {}"), &[&number])
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// Place View: `place` with `params` puts the view, named `name` in the list, where sheet `sheet` has room for it. One it has no
    /// room for stands past the paper's edge: it is selected, to be moved, and the status bar says so.
    pub(crate) fn place_view(&mut self, sheet: Id, name: &str, params: serde_json::Value) {
        let Some(reply) = self.run("place", params) else { return };
        if reply["warning"].is_string() {
            if let Some(id) = reply["id"].as_u64() {
                self.selection = vec![id];
            }
            let table = self.placed_table(&reply);
            let sheet = self.session.model.sheet(sheet).map_or_else(String::new, |s| format!("{} - {}", s.number, s.name));
            if table {
                self.status = Status { text: tf(PAST, &[name, &sheet]), error: false, folders: Vec::new() };
                return;
            }
            let text = tf(
                "{} doesn't fit in what is free on {}, so it's past the paper's edge: move it, or give it a smaller scale",
                &[name, &sheet],
            );
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// Whether what `place` replied it made shows a schedule, which has no scale to make smaller.
    fn placed_table(&self, reply: &serde_json::Value) -> bool {
        let elements = &self.session.model.elements;
        let Some(Element::Viewport(v)) = reply["id"].as_u64().and_then(|id| elements.get(id)) else { return false };
        matches!(elements.get(v.view), Some(Element::Schedule(_)))
    }

    /// A view or a schedule let go on sheet `sheet` at paper point `at`: `place` makes the viewport there,
    /// as Run Script or MCP would, and it becomes the selection.
    fn drop_on_sheet(&mut self, sheet: Id, drag: DragPlace, at: P2) {
        let (view, name) = match drag {
            DragPlace::Builtin(cat) => {
                let name = schedule::standard(&self.session.model, cat).1.name;
                (json!(name), name)
            }
            DragPlace::Schedule(id) | DragPlace::View(id) => {
                let name = self.session.model.view_name(id).unwrap_or_default().to_string();
                (json!(id), name)
            }
            DragPlace::Default3D => (json!("{3D}"), "{3D}".to_string()),
        };
        if let Some(reply) = self.run("place", json!({"sheet": sheet, "view": view, "at": [at.0, at.1]})) {
            if let Some(id) = reply["id"].as_u64() {
                self.selection = vec![id];
            }
            let sheet = self.session.model.sheet(sheet).map_or_else(String::new, |s| format!("{} - {}", s.number, s.name));
            let text = match reply["warning"].as_str() {
                Some(_) if self.placed_table(&reply) => tf(PAST, &[&name, &sheet]),
                Some(warning) => tf("Placed {} on {}: {}", &[&name, &sheet, warning]),
                None => tf("Placed {} on {}", &[&name, &sheet]),
            };
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// Rotate on a sheet: the pointer's ray turns the selected viewports, or `Place Centre` moves the centre.
    #[allow(clippy::too_many_arguments)]
    fn paper_rotate(
        &mut self,
        ui: &mut Ui,
        response: &egui::Response,
        painter: &egui::Painter,
        model: &Model,
        sheet: Id,
        view: &View,
        rect: Rect,
        frames: &[Frame],
    ) {
        let (centre, start) = match self.tool {
            Tool::Rotate { centre, start, .. } => (centre, start),
            _ => return,
        };
        let pointer =
            ui.input(|i| i.pointer.latest_pos()).filter(|q| rect.contains(*q)).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        let screen = |p: P2| {
            let (x, y) = view.px(p);
            rect.min + vec2(x, y)
        };
        // A paper point's bearing from `c`, radians, counter-clockwise (paper y up).
        let bearing = |p: P2, c: P2| (p.1 - c.1).atan2(p.0 - c.0);
        let pending = match (start, pointer) {
            (Some(s), Some(q)) => (bearing(q, centre) - bearing(s, centre)).to_degrees(),
            _ => 0.0,
        };
        if let Some(q) = pointer {
            painter.line_segment([screen(centre), screen(q)], Stroke::new(1.0, pal().accent));
        }
        let (sin, cos) = pending.to_radians().sin_cos();
        for id in &self.selection {
            let Some(Element::Viewport(v)) = model.elements.get(*id) else { continue };
            if !model.same(v.sheet, sheet) {
                continue;
            }
            let Some(corners) = frames.iter().find(|f| f.id == *id).map(|f| f.corners) else { continue };
            // The frame turns about its own middle and, when the centre is elsewhere, that middle orbits it too.
            let (ax, ay) = (v.at.0 - centre.0, v.at.1 - centre.1);
            let at = P2(centre.0 + ax * cos - ay * sin, centre.1 + ax * sin + ay * cos);
            let pts: Vec<Pos2> = corners
                .iter()
                .map(|q| {
                    let (dx, dy) = (q.0 - v.at.0, q.1 - v.at.1);
                    screen(P2(at.0 + dx * cos - dy * sin, at.1 + dx * sin + dy * cos))
                })
                .collect();
            painter.add(Shape::closed_line(pts, Stroke::new(1.0, pal().accent)));
        }
        let Some(q) = self.clicked_at(response) else { return };
        let at = view.mm((q.x - rect.min.x, q.y - rect.min.y));
        let mut apply = None;
        if let Tool::Rotate { centre, start, place } = &mut self.tool {
            if *place {
                *centre = at;
                *place = false;
                *start = None;
            } else if let Some(from) = *start {
                apply = Some((*centre, (bearing(at, *centre) - bearing(from, *centre)).to_degrees()));
            } else {
                *start = Some(at);
            }
        }
        if let Some((centre, angle)) = apply {
            self.turn(centre, angle);
        }
    }
}

/// How much paper a view or a schedule being dragged would take on sheet `on`: a built-in schedule's own table's size even
/// before `place` makes it the project's, a schedule's at its size, a view's at the scale `place` would give it.
fn place_size(m: &Model, on: Id, drag: &DragPlace) -> Option<P2> {
    match drag {
        DragPlace::Builtin(cat) => match schedule::standard(m, cat) {
            (Some(id), _) => sheet::size_on(m, Some(on), id, 1.0),
            (None, sc) => Some(sheet::schedule_size(m, &sc, Some(on))),
        },
        DragPlace::Schedule(id) => sheet::size_on(m, Some(on), *id, 1.0),
        DragPlace::View(id) => sheet::size(m, *id, sheet::default_scale(m, on, *id, 0.0, &sheet::TitleStyle::default())),
        DragPlace::Default3D => None,
    }
}

/// A table annotation's four corners on its sheet, paper mm: top left, top right, bottom right, bottom left.
fn table_corners(m: &Model, t: &bimcraft_core::table::Table) -> Option<[P2; 4]> {
    let (w, h) = bimcraft_core::table::size(m, t);
    Some([P2(t.at.0, t.at.1), P2(t.at.0 + w, t.at.1), P2(t.at.0 + w, t.at.1 - h), P2(t.at.0, t.at.1 - h)])
}

/// The corners of element `id` on sheet `sheet` when it is a table or a schedule placed there: what a drag snaps.
fn element_corners(m: &Model, id: Id, sheet: Id) -> Option<[P2; 4]> {
    let guid = m.guid(sheet);
    match m.elements.get(id)? {
        Element::Table(t) if t.view == guid => table_corners(m, t),
        Element::Viewport(vp) if vp.sheet == guid && matches!(m.elements.get(vp.view), Some(Element::Schedule(_))) => sheet::corners(m, id),
        _ => None,
    }
}

/// The corners of every table and placed schedule on sheet `sheet` (paper mm), leaving out `except` (the one being
/// dragged), whose corners a dragged table or schedule snaps to.
fn placed_sheet_corners(m: &Model, sheet: Id, except: Option<Id>) -> Vec<P2> {
    let guid = m.guid(sheet);
    let mut out = Vec::new();
    for id in m.on_sheet(sheet) {
        if Some(id) == except {
            continue;
        }
        match m.elements.get(id) {
            Some(Element::Viewport(vp)) if vp.sheet == guid && matches!(m.elements.get(vp.view), Some(Element::Schedule(_))) => {
                if let Some(corners) = sheet::corners(m, id) {
                    out.extend(corners);
                }
            }
            Some(Element::Table(t)) if t.view == guid => {
                if let Some(corners) = table_corners(m, t) {
                    out.extend(corners);
                }
            }
            _ => {}
        }
    }
    out
}

/// A dragged table's or schedule's delta, snapped when one of its moved corners is within `SNAP` screen pixels of an end
/// or corner of the title block's lines or of another table's or schedule's corner; the snapped corner is returned too
/// to mark it.
fn snap_drag(m: &Model, sheet: Id, moved: Id, corners: &[P2; 4], raw: P2, scale: f64, snap: bool) -> (P2, Option<P2>) {
    if !snap {
        return (raw, None);
    }
    let mut refs = sheet::title_corners(m, sheet);
    refs.extend(placed_sheet_corners(m, sheet, Some(moved)));
    let reach = SNAP / scale.max(f64::EPSILON);
    let mut best: Option<(f64, P2, P2)> = None;
    for corner in corners {
        let placed = P2(corner.0 + raw.0, corner.1 + raw.1);
        for r in &refs {
            let (dx, dy) = (r.0 - placed.0, r.1 - placed.1);
            let d = (dx * dx + dy * dy).sqrt();
            let closer = match best {
                Some((best, _, _)) => d < best,
                None => true,
            };
            if d <= reach && closer {
                best = Some((d, P2(raw.0 + dx, raw.1 + dy), *r));
            }
        }
    }
    best.map_or((raw, None), |(_, delta, corner)| (delta, Some(corner)))
}

/// Where a dragged schedule's middle would be: at the pointer, or, within `SNAP` screen pixels, where
/// one of its corners meets an end or a corner of the title block's lines or another table's or schedule's corner, which
/// is returned too to mark the snap.
fn place_target(m: &Model, sheet: Id, drag: &DragPlace, raw: P2, scale: f64, snap: bool) -> (P2, Option<P2>) {
    let fallback = P2(raw.0.round(), raw.1.round());
    // A view goes where it is let go; a schedule's corners take the title block's.
    if !snap || !drag.is_schedule() {
        return (fallback, None);
    }
    let Some(size) = place_size(m, sheet, drag) else { return (fallback, None) };
    // The ends and corners of the title block's lines (its border, its title box), as Revit snaps to a title block's lines,
    // and the corners of the schedules and tables already placed on the sheet, so they line up.
    let mut corners = sheet::title_corners(m, sheet);
    corners.extend(placed_sheet_corners(m, sheet, None));
    let reach = SNAP / scale.max(f64::EPSILON);
    let half = P2(size.0 / 2.0, size.1 / 2.0);
    let mut best: Option<(f64, P2, P2)> = None;
    for corner in corners {
        for (sx, sy) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let middle = P2(corner.0 - sx * half.0, corner.1 - sy * half.1);
            let d = ((middle.0 - raw.0).powi(2) + (middle.1 - raw.1).powi(2)).sqrt();
            let closer = match best {
                Some((best, _, _)) => d < best,
                None => true,
            };
            if d <= reach && closer {
                best = Some((d, middle, corner));
            }
        }
    }
    best.map_or((fallback, None), |(_, middle, corner)| (middle, Some(corner)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_a_table_snaps_its_corner_to_another_table() {
        let mut s = bimcraft_core::engine::Session::new();
        let sheet = match s.execute("sheet", &json!({"name": "Snap"})) {
            Ok(r) => r["id"].as_u64().unwrap_or_default(),
            Err(e) => panic!("{e}"),
        };
        let first = match s.execute("table", &json!({"sheet": sheet, "at": [50, 150], "columns": ["A"], "rows": [["x"]]})) {
            Ok(r) => r["id"].as_u64().unwrap_or_default(),
            Err(e) => panic!("{e}"),
        };
        let target = element_corners(&s.model, first, sheet).expect("the table's corners")[1];
        let second =
            match s.execute("table", &json!({"sheet": sheet, "at": [target.0 + 2.0, target.1 - 1.0], "columns": ["A"], "rows": [["y"]]})) {
                Ok(r) => r["id"].as_u64().unwrap_or_default(),
                Err(e) => panic!("{e}"),
            };
        let corners = element_corners(&s.model, second, sheet).expect("the dragged table's corners");
        let (delta, snapped) = snap_drag(&s.model, sheet, second, &corners, P2(0.0, 0.0), 2.0, true);
        assert_eq!(snapped, Some(target), "its top left corner snaps to the first table's top right");
        assert!((corners[0].0 + delta.0 - target.0).abs() < 1e-6 && (corners[0].1 + delta.1 - target.1).abs() < 1e-6);
        // Without snapping its delta is unchanged.
        assert_eq!(snap_drag(&s.model, sheet, second, &corners, P2(0.0, 0.0), 2.0, false), (P2(0.0, 0.0), None));
    }
}
