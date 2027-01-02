//! Sections and elevations: the core's picture of what the view sees past its line, its cut,
//! levels, grids, notes and spot elevations drawn over it, panned and zoomed like a plan (its
//! points run along its line and up). A click picks what it shows: a cut, a level, a grid, or what
//! lies beyond; a drag, a selection box; with Text or Spot Elevation, a click places one. Its crop
//! region's grips drag its edges.

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model, Tag};
use bimcraft_core::render::{self, Rgb, View};
use bimcraft_core::view3d::Image;
use egui::{Color32, ColorImage, Context, Rect, Sense, TextureHandle, TextureOptions, Ui, pos2};
use serde_json::json;

use crate::canvas::{PICK, Place, click_modifiers, color, paint};
use crate::orbit::{by_camera, rgb};
use crate::pictures::Loaded;
use crate::project_tab;
use crate::section_worker::{Frame, PickWork, Renderer, Request, section_pixels};
use crate::style::canvas_pal;
use crate::view_worker::Latest;
use crate::{BimApp, Sheet, Status, Tool};

mod tools;

/// Geometry and visibility identity, independent of interaction paint.
type Shot = (Arc<Model>, Id, View, View);

/// The drawing over a picture, with the picture's generation, the model, the view and its framing it was made for.
type Drawn = (u64, Arc<Model>, Id, View, Arc<render::Drawing>);

/// The section or elevation on screen, between frames: its picture, and its texture.
#[derive(Default)]
pub struct Cut {
    /// How many times model cuts and datums were built; repainting regions does not increment this.
    #[cfg(test)]
    pub(crate) drawings: usize,
    /// Which picture this is: one more each time one is drawn.
    generation: u64,
    /// The drawing over the picture and its generation, model, view and framing.
    /// Region ink is repainted on interaction from retained model cuts and the tinted picture.
    pub(crate) drawn: Option<Drawn>,
    /// What every section of a model asks of all of it, kept with the model (a snapshot) it was made of.
    #[cfg(test)]
    work: Option<(Arc<Model>, render::SectionWork)>,
    picking: PickWork,
    /// The last point of an element's surface asked for ([`Cut::surface`]): of what, and the answer.
    surfaced: Option<(Surfaced, Option<Seen>)>,
    /// Paint's clicks waiting for the picture to be drawn with the paint before them: in which view, with which tool, and where.
    late: Vec<(Id, Tool, P2)>,
    /// How many times a picture was drawn (by the core, for the drawing over it or for the texture): a tick of the test that a
    /// pan or a zoom draws it once.
    #[cfg(test)]
    pub(crate) pictures: usize,
    /// How many times the picture went into the texture, its paper in the canvas's colour.
    #[cfg(test)]
    pub(crate) uploads: usize,
    image: Option<Arc<Image>>,
    texture: Option<SectionTextures>,
    shown: Option<Shot>,
    grid_background: bool,
    pub(crate) tints: Vec<(Id, Rgb)>,
    ground: Color32,
    #[cfg(test)]
    overlay: Option<render::SectionOverlay>,
    /// The pictures placed at the section's back, and the textures of those in the drawing over it.
    behind: Behind,
    textures: Loaded,
    mode: Mode,
    worker: Option<Latest<Request, Frame>>,
    /// The drawing over the picture as triangles kept on the card, as a plan's are.
    pub(crate) retained: crate::retained::Retained,
    requested: Option<Request>,
    fitted: Option<(Arc<Model>, Id, View)>,
    levels: std::collections::BTreeMap<Id, (f64, f64)>,
    /// Where this frame put the picture and the drawing over it, while one is shown: what Move's preview moves.
    placed: Option<(Place, Rect)>,
    /// The silhouette of what Move or Copy shows moving, as a texture: of picture `generation`, for these elements, in this ink
    /// (none where the picture shows none of them).
    ghost: Option<(u64, Vec<Id>, Color32, Option<SectionTextures>)>,
    /// The elements this frame showed moving, from the picture; none while Move shows nothing.
    #[cfg(test)]
    ghost_now: Option<Vec<Id>>,
}

/// A section's pictures at the back, drawn: of which model and section, in which framing, and what of them is there.
type BehindDrawn = (std::sync::Weak<Model>, Id, View, Option<Arc<render::Drawing>>);

/// The pictures at a section's back, drawn under its own picture: kept while the model and the framing are the same.
#[derive(Default)]
struct Behind {
    /// Whether the section has any.
    any: Option<(std::sync::Weak<Model>, Id, bool)>,
    drawn: Option<BehindDrawn>,
    pictures: Loaded,
}

impl Behind {
    fn any(&mut self, model: &Arc<Model>, id: Id) -> bool {
        let weak = Arc::downgrade(model);
        match &self.any {
            Some((m, of, any)) if m.ptr_eq(&weak) && *of == id => *any,
            _ => {
                let any = render::section_has_behind(model, id);
                self.any = Some((weak, id, any));
                any
            }
        }
    }

    fn drawing(&mut self, model: &Arc<Model>, id: Id, view: View) -> Option<Arc<render::Drawing>> {
        let weak = Arc::downgrade(model);
        if !self.any(model, id) {
            self.drawn = None;
            return None;
        }
        if !matches!(&self.drawn, Some((m, of, v, _)) if m.ptr_eq(&weak) && *of == id && *v == view) {
            self.drawn = Some((weak, id, view, render::section_behind(model, id, view).map(Arc::new)));
        }
        self.drawn.as_ref().and_then(|(.., d)| d.clone())
    }

    /// The picture under `at`, a pixel of the view it was drawn for.
    fn pick(&self, id: Id, at: (f32, f32), tol: f32) -> Option<Id> {
        self.drawn.as_ref().filter(|(_, of, ..)| *of == id).and_then(|(.., d)| d.as_ref()?.pick(at, tol))
    }
}

/// Tile the composited pixels too, including Move/Copy silhouettes. Neighbouring
/// rectangles share their boundary in normalized image coordinates.
#[derive(Default)]
struct SectionTextures(Vec<(Rect, TextureHandle)>);

impl SectionTextures {
    fn upload(&mut self, ctx: &Context, name: &str, image: &Image, pixel: impl Fn(usize) -> Color32) {
        let max = ctx.input(|i| i.max_texture_side).clamp(1, bimcraft_core::view3d::MAX_SIDE as usize);
        let (w, h) = (image.width as usize, image.height as usize);
        let uv = |x: usize, y: usize| pos2(x as f32 / w as f32, y as f32 / h as f32);
        let mut index = 0;
        for y in (0..h).step_by(max) {
            for x in (0..w).step_by(max) {
                let (right, bottom) = ((x + max).min(w), (y + max).min(h));
                let bounds = Rect::from_min_max(uv(x, y), uv(right, bottom));
                let mut colors = Vec::with_capacity((right - x) * (bottom - y));
                for row in y..bottom {
                    colors.extend((row * w + x..row * w + right).map(&pixel));
                }
                let data = ColorImage::new([right - x, bottom - y], colors);
                if let Some((region, texture)) = self.0.get_mut(index) {
                    *region = bounds;
                    texture.set(data, TextureOptions::NEAREST);
                } else {
                    self.0.push((bounds, ctx.load_texture(name, data, TextureOptions::NEAREST)));
                }
                index += 1;
            }
        }
        self.0.truncate(index);
    }

    fn paint(&self, painter: &egui::Painter, rect: Rect) {
        let at = |p: egui::Pos2| rect.min + rect.size() * p.to_vec2();
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for (bounds, texture) in &self.0 {
            let dest = Rect::from_min_max(at(bounds.min), at(bounds.max));
            painter.image(texture.id(), dest, uv, Color32::WHITE);
        }
    }
}

// UI harnesses use deterministic inline execution; worker tests exercise real threads.
struct Mode(bool);
impl Default for Mode {
    fn default() -> Self {
        Self(!cfg!(test))
    }
}

impl Cut {
    /// Another view's, with nothing drawn yet: made where this one's is, on a worker or in the frame.
    pub(crate) fn fresh(&self) -> Cut {
        Cut { mode: Mode(self.mode.0), ..Cut::default() }
    }

    /// The elements this frame showed moving (Move or Copy, once its base point is picked), from the picture or the drawing
    /// over it.
    #[cfg(test)]
    pub(crate) fn ghost_shown(&self) -> Option<Vec<Id>> {
        self.ghost_now.clone()
    }

    /// Where a click would leave `ids`, `by` on screen from where they are: the picture's pixels of them (their silhouette,
    /// `Image::silhouette`), and what the drawing over it draws of them (their cut), moved.
    pub(crate) fn paint_ghost(&mut self, ctx: &Context, p: &egui::Painter, ids: &[Id], by: egui::Vec2) {
        let Some((place, rect)) = self.placed else { return };
        let (generation, ink) = (self.generation, canvas_pal().accent);
        if !self.ghost.as_ref().is_some_and(|(g, of, was, _)| *g == generation && of == ids && *was == ink) {
            let texture = self.image.as_ref().and_then(|image| {
                let marks = image.silhouette(ids)?;
                let (inside, edge) = (ink.gamma_multiply(0.22), ink.gamma_multiply(0.9));
                let mut textures = SectionTextures::default();
                textures.upload(ctx, "section-ghost", image, |i| match marks[i] {
                    0 => Color32::TRANSPARENT,
                    1 => inside,
                    _ => edge,
                });
                Some(textures)
            });
            self.ghost = Some((generation, ids.to_vec(), ink, texture));
        }
        if let Some((.., Some(t))) = &self.ghost {
            t.paint(p, rect.translate(by));
        }
        let drawn = self.drawn.as_ref().filter(|(g, ..)| *g == generation).map(|(.., d)| Arc::clone(d));
        if let Some(d) = &drawn {
            crate::canvas::ghost(p, place, d, ids, &|q| q + by);
        }
        #[cfg(test)]
        {
            let pictured = self.ghost.as_ref().is_some_and(|(.., t)| t.is_some());
            let cut = drawn.is_some_and(|d| d.owners.iter().flatten().any(|o| ids.contains(o)));
            self.ghost_now = (pictured || cut).then(|| ids.to_vec());
        }
    }

    /// Whether its worker is making a picture or a drawing over it, or has one not yet shown.
    pub(crate) fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(Latest::busy)
    }

    pub(crate) fn suspend(&mut self) {
        self.worker = None;
        self.retained = Default::default();
        self.requested = None;
        self.fitted = None;
        self.picking = PickWork::default();
    }

    fn request(&mut self, ctx: &Context, request: Request) -> Result<(), String> {
        if self.worker.is_none() {
            let mut renderer = Renderer::default();
            let ctx = ctx.clone();
            self.worker = Some(Latest::new(move |r, token| renderer.render(r, token), move || ctx.request_repaint()));
        }
        if let Some(worker) = &self.worker {
            if !self.requested.as_ref().is_some_and(|r| r.same(&request)) {
                worker.request(request.clone());
                self.requested = Some(request);
            }
            worker.start()?;
            if let Some(error) = worker.take_error() {
                return Err(error);
            }
            if worker.busy() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
        }
        Ok(())
    }

    fn poll(&mut self, ctx: &Context, model: &Arc<Model>, id: Id, ground: Color32, grid_background: bool) {
        let Some(frame) = self.worker.as_ref().and_then(Latest::take) else { return };
        // The mailbox rejects superseded generations, and all display/pick data is installed together.
        let Frame { mut request, view, pixels, image, drawing, picking, rebuilt, levels } = frame;
        if !Arc::ptr_eq(&request.model, model) || request.id != id {
            return;
        }
        if request.view.is_none() {
            self.fitted = Some((Arc::clone(&request.model), request.id, view));
        }
        request.view = Some(view);
        self.generation = self.generation.saturating_add(1);
        self.drawn = Some((self.generation, Arc::clone(&request.model), request.id, view, Arc::new(drawing)));
        self.shown = Some((Arc::clone(&request.model), request.id, view, pixels));
        self.tints = request.tints.clone();
        self.image = image;
        self.picking = picking;
        self.levels = levels;
        self.requested = Some(request);
        #[cfg(test)]
        {
            if rebuilt {
                self.pictures += 1;
                self.drawings += 1;
            }
        }
        #[cfg(not(test))]
        let _ = rebuilt;
        self.upload(ctx, ground, grid_background);
    }

    /// The picture of section `id` through `pixels` with `tints` on the elements they name, into the texture, of `model`; and
    /// the drawing over it through `view`, kept with it.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        ctx: &Context,
        model: &Arc<Model>,
        id: Id,
        (view, pixels): (View, View),
        tints: Vec<(Id, Rgb)>,
        ground: Color32,
        grid_background: bool,
    ) {
        #[cfg(test)]
        {
            self.pictures += 1;
            self.drawings += 1;
        }
        self.generation += 1;
        // The picture, and the drawing over it, which keeps its regions' ink from it: the whole model's work once for both.
        if !self.work.as_ref().is_some_and(|(m, w)| Arc::ptr_eq(m, model) && w.serves(model, id)) {
            self.work = Some((Arc::clone(model), render::SectionWork::new_for_view(model, id)));
        }
        if let Some((_, work)) = &self.work {
            self.overlay = Some(render::SectionOverlay::new(model, work, id, view));
            self.levels = self.overlay.as_ref().map(|o| o.levels().clone()).unwrap_or_default();
            self.image =
                render::tiled_section(pixels, |tile| render::section_picture_of_cancellable(model, work, id, view, tile, &[], &|| false))
                    .map(Arc::new);
        }
        self.shown = Some((Arc::clone(model), id, view, pixels));
        self.repaint(ctx, model, id, view, tints, ground, grid_background);
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn repaint(
        &mut self,
        ctx: &Context,
        model: &Arc<Model>,
        id: Id,
        view: View,
        tints: Vec<(Id, Rgb)>,
        ground: Color32,
        grid_background: bool,
    ) {
        if let Some(image) = &mut self.image {
            Arc::make_mut(image).retint_section(&tints);
        }
        if let Some(overlay) = &self.overlay {
            self.drawn = Some((self.generation, Arc::clone(model), id, view, Arc::new(overlay.draw(model, self.image.as_deref()))));
        }
        self.tints = tints;
        self.upload(ctx, ground, grid_background);
    }

    fn upload(&mut self, ctx: &Context, ground: Color32, grid_background: bool) {
        if let Some(image) = &self.image {
            // A hidden-line picture, so dark as the drawing over it is.
            let (rgba, _) = image.rgba.as_chunks::<4>();
            self.texture.get_or_insert_default().upload(ctx, "section", image, |i| {
                let [r, g, b, _] = rgba[i];
                if grid_background && Rgb(r, g, b) == render::PAPER && image.empty_at(i) {
                    Color32::TRANSPARENT
                } else {
                    color(Rgb(r, g, b))
                }
            });
        } else {
            self.texture = None;
        }
        self.grid_background = grid_background;
        self.ground = ground;
        #[cfg(test)]
        {
            self.uploads += 1;
        }
    }
}

impl BimApp {
    /// Where level `level`'s line starts and stops along the section on screen.
    #[cfg(test)]
    pub(crate) fn cut_levels(&self, level: Id) -> Option<(f64, f64)> {
        self.cut.levels.get(&level).copied()
    }

    /// Section or elevation `id`, filling `ui`.
    pub(crate) fn section_view(&mut self, ui: &mut Ui, id: Id) {
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::CLICK | Sense::DRAG);
        let model = self.view_model();
        let upright = bimcraft_core::routing::draw::Upright::of(&model, id);
        if let Some(u) = &upright {
            self.press_connector(ui, &response, &|q| u.seen(q));
        }
        let ground = color(render::PAPER);
        // Under a background grid or an underlay drawn behind, the picture's paper is clear.
        let grid_background =
            self.background_grid().shown() || crate::underlay::Layer::behind(&model, id) || self.cut.behind.any(&model, id);
        if self.cut.mode.0 {
            self.cut.poll(ui.ctx(), &model, id, ground, grid_background);
            if !self.canvas.has_view(id) {
                if let Some((m, v, fit)) = self.cut.fitted.take().filter(|(m, v, _)| Arc::ptr_eq(m, &model) && *v == id) {
                    let _ = (m, v);
                    self.canvas.fitted(id, fit);
                } else {
                    let request = Request {
                        model: Arc::clone(&model),
                        id,
                        view: None,
                        size: [rect.width().max(1.0) as u32, rect.height().max(1.0) as u32],
                        fit_height: (rect.height() - self.canvas.room).max(1.0) as u32,
                        ppp: f64::from(ui.ctx().pixels_per_point()),
                        tints: self.lit_selection().iter().map(|id| (*id, rgb(canvas_pal().accent))).collect(),
                        card: self.card.section_device(),
                    };
                    if let Err(error) = self.cut.request(ui.ctx(), request) {
                        self.status = Status { text: error, error: true, folders: Vec::new() };
                    }
                    ui.painter_at(rect).rect_filled(rect, 0.0, color(render::PAPER));
                    self.nav_bar(ui, rect, id);
                    return;
                }
            }
        }
        let fit = |w, h| render::section_fit(&model, id, w, h);
        let Some((view, local)) = self.canvas.navigate(ui, &response, rect, id, fit) else { return };
        // Where the pointer is on the section's drawing, for the others in a Co-Work session.
        self.cowork_seen.pointer = local.map(|q| (id, view.mm(q)));
        let mut crop = self.crop_grips(ui, &response, rect, &view, id);
        crop.extend(self.annotation_grips(ui, &response, rect, &view, id));
        let callout = self.callout_grips(ui, &response, rect, &view, id);
        let level_ends = self
            .cut
            .shown
            .as_ref()
            .filter(|(m, shown, ..)| Arc::ptr_eq(m, &model) && *shown == id)
            .and_then(|_| self.selection.first().filter(|_| self.selection.len() == 1))
            .and_then(|level| self.cut.levels.get(level))
            .copied();
        let mut datum = self.level_grips(ui, &response, rect, &view, id, level_ends);
        // Every selected level's heads and jogs, where the picture on screen has its line.
        let shown = self.cut.shown.as_ref().is_some_and(|(m, shown, ..)| Arc::ptr_eq(m, &model) && *shown == id);
        let ends: Vec<(Id, (f64, f64))> =
            self.selection.iter().filter(|_| shown).filter_map(|l| Some((*l, *self.cut.levels.get(l)?))).collect();
        if !self.writing_in(id) {
            datum.extend(self.level_head_controls(ui, rect, &view, id, &ends));
        }
        // The picture at the screen's pixels, framed as the drawing is in points.
        let ppp = f64::from(ui.ctx().pixels_per_point());
        let pixels = section_pixels(view, ppp);
        let ground = color(render::PAPER);
        // Framing/model changes rebuild visibility; interaction changes only paint.
        // Under a background grid or an underlay drawn behind, the picture's paper is clear.
        let grid_background =
            self.background_grid().shown() || crate::underlay::Layer::behind(&model, id) || self.cut.behind.any(&model, id);
        // A new canvas colour, or the background grid shown or hidden, paints the same picture's paper again.
        if self.cut.ground != ground || self.cut.grid_background != grid_background {
            self.cut.upload(ui.ctx(), ground, grid_background);
        }
        let current =
            matches!(&self.cut.shown, Some((m, v, logical, f)) if Arc::ptr_eq(m, &model) && *v == id && *logical == view && *f == pixels);
        #[cfg(test)]
        if !self.cut.mode.0 && !current {
            let tints = self.cut.tints.clone();
            self.cut.draw(ui.ctx(), &model, id, (view, pixels), tints, ground, grid_background);
        }
        let kept =
            self.cut.drawn.as_ref().filter(|(g, m, v, f, _)| {
                *g == self.cut.generation && *v == id && (self.cut.mode.0 || (Arc::ptr_eq(m, &model) && *f == view))
            });
        let d = match kept {
            Some((.., d)) => Arc::clone(d),
            None => Arc::new(render::Drawing::new(view)),
        };
        let displayed = self.cut.shown.as_ref().filter(|(_, v, ..)| *v == id);
        let displaying = displayed.is_some();
        let (source, source_ppp) = displayed
            .map(|(_, _, v, p)| (*v, [f64::from(p.width) / f64::from(v.width.max(1)), f64::from(p.height) / f64::from(v.height.max(1))]))
            .unwrap_or((view, [ppp; 2]));
        let k = (view.scale / source.scale) as f32;
        let offset = view.px(source.mm((0.0, 0.0)));
        let place = Place { origin: rect.min + egui::vec2(offset.0, offset.1), k, hide: self.writing(), ..Place::at(rect.min) };
        let unproject = |(x, y): (f32, f32)| ((x - offset.0) / k, (y - offset.1) / k);
        // The pictures at its back, framed as the picture over them is.
        let behind = self.cut.behind.drawing(&model, id, source);
        // Under the cursor: what's drawn over the picture, else what the picture shows, else what is behind it.
        let pick = |cut: &Cut, d: &render::Drawing, (x, y): (f32, f32)| {
            let (x, y) = unproject((x, y));
            d.pick((x, y), PICK / k)
                .or_else(|| {
                    let image = cut.image.as_ref().filter(|_| displaying)?;
                    image.pick_within(f64::from(x) * source_ppp[0], f64::from(y) * source_ppp[1], f64::from(PICK / k) * source_ppp[0])
                })
                .or_else(|| cut.behind.pick(id, (x, y), PICK / k))
        };
        // The element the picture itself shows there.
        let image_at = |cut: &Cut, q: (f32, f32)| {
            let (x, y) = unproject(q);
            let image = cut.image.as_ref().filter(|_| displaying)?;
            image.pick(f64::from(x) * source_ppp[0], f64::from(y) * source_ppp[1]).filter(|id| model.elements.contains_key(*id))
        };
        // The nearest of the lines there, else of what the picture shows, that a tool takes.
        let pick_what = |cut: &Cut, d: &render::Drawing, q: (f32, f32), takes: &dyn Fn(Id) -> bool| {
            let line = d.pick_all(unproject(q), PICK / k).into_iter().find(|id| takes(*id));
            line.or_else(|| pick(cut, d, q).filter(|id| takes(*id))).or_else(|| image_at(cut, q).filter(|id| takes(*id)))
        };
        // Modify and Demolish pick what is under the cursor, and the section tools take their references from it.
        let picks = matches!(
            self.tool,
            Tool::Modify
                | Tool::Demolish
                | Tool::Dimension(..)
                | Tool::Align(_)
                | Tool::Move(_)
                | Tool::Copy(_)
                | Tool::Array(_)
                | Tool::Level
                | Tool::DetailLine(_)
                | Tool::Trim(_)
                | Tool::TrimTo { .. }
                | Tool::Text
                | Tool::Spot
                | Tool::Tag
                | Tool::MaterialTag
                | Tool::Keynote
        );
        // The level line under the cursor, though a wall or a floor lies nearer: what Aligned to Picked Level takes.
        let pick_level =
            |d: &render::Drawing, q: (f32, f32)| d.pick_all(unproject(q), PICK / k).into_iter().find(|l| model.level(*l).is_some());
        // Under the cursor, lit: what a click would take (Aligned to Picked Level takes only a level line).
        let hovered = local.and_then(|q| match self.tool {
            _ if picks => pick(&self.cut, &d, q),
            Tool::PickLevel => pick_level(&d, q),
            // The surface seen there, whatever line passes over it: a line has no face.
            Tool::Paint | Tool::Unpaint => image_at(&self.cut, q),
            Tool::Attach => pick_what(&self.cut, &d, q, &|id| crate::orbit::attach_target(&model, id)),
            Tool::JoinRoofs => {
                let roof = self.selected_roof()?;
                pick_what(&self.cut, &d, q, &|id| model.roof_join_refusal(roof, id).is_none())
            }
            _ => None,
        });
        // What else is within a pick's reach of it, of the cut and of the picture: a dimension takes a line from either side of it.
        let beside: Vec<Id> = match (local, &self.tool) {
            (Some(q), Tool::Dimension(..)) => {
                let (x, y) = unproject(q);
                let image = self.cut.image.as_ref().filter(|_| displaying);
                let reach = PICK / k;
                let round = [(-reach, 0.0), (reach, 0.0), (0.0, -reach), (0.0, reach)];
                let at = |(dx, dy): (f32, f32)| image?.pick(f64::from(x + dx) * source_ppp[0], f64::from(y + dy) * source_ppp[1]);
                d.pick_all_kept((x, y), reach).into_iter().chain(round.into_iter().filter_map(at)).filter(|h| Some(*h) != hovered).collect()
            }
            _ => Vec::new(),
        };
        let modifying = self.tool == Tool::Modify && !self.passive;
        let shown_view = displayed.filter(|(shown, ..)| Arc::ptr_eq(shown, &model)).map(|(_, _, view, pixels)| (*view, *pixels));
        let shown_pixels = shown_view.map(|(_, pixels)| pixels);
        if modifying {
            let frame = project_tab::Frame::Section(id, view, source, shown_pixels.unwrap_or(pixels));
            self.project_tab.track(&model, frame, local.map(|(x, y)| (f64::from(x), f64::from(y))), hovered);
        } else if !self.passive {
            self.project_tab.clear();
        }
        // The detail lines and the walls/runs under the cursor: Tab lights their tangent chain, as it does in a plan.
        let (detail_under, other_under): (Vec<Id>, Vec<Id>) = local
            .map(|q| {
                let (x, y) = unproject(q);
                let under = d.pick_all((x, y), PICK / k);
                (
                    under
                        .iter()
                        .copied()
                        .filter(|i| matches!(model.elements.get(*i), Some(Element::DetailLine(l)) if model.same(l.view, id)))
                        .collect(),
                    under
                        .into_iter()
                        .filter(|i| {
                            matches!(
                                model.elements.get(*i),
                                Some(
                                    Element::Wall(_)
                                        | Element::Beam(_)
                                        | Element::Pipe(_)
                                        | Element::Duct(_)
                                        | Element::Conduit(_)
                                        | Element::CableTray(_)
                                        | Element::RoomSeparator(_)
                                )
                            )
                        })
                        .collect(),
                )
            })
            .unwrap_or_default();
        if self.tool != Tool::Modify {
            self.canvas.chain_clear();
        } else if self.canvas.chain_active {
            let members = self.canvas.chain_members();
            if !detail_under.iter().chain(&other_under).any(|i| members.contains(i)) {
                self.canvas.chain_clear();
            }
        }
        // On the selected curtain wall under the cursor, Tab goes through its parts there, on the plane the view looks at.
        // The app's input hook takes Tab out of the events and leaves a flag, Shift+Tab's apart, as for the plan.
        let (hooked, back) =
            if self.passive { (false, false) } else { (std::mem::take(&mut self.tab_cycle), std::mem::take(&mut self.face_cycle)) };
        let pressed = ui.input(|i| i.key_pressed(egui::Key::Tab));
        let tab = (hooked || back || pressed) && !self.passive && local.is_some();
        if tab {
            ui.ctx().memory_mut(|m| {
                if let Some(f) = m.focused() {
                    m.surrender_focus(f);
                }
            });
        }
        if tab && self.tool == Tool::Keynote && self.keynote_of_place().is_none() {
            self.keynote_whole = !self.keynote_whole;
        }
        // Placing a dimension, Tab steps through the lines under the pointer (`vertical_tools`).
        self.canvas.reference_tab = tab && matches!(self.tool, Tool::Dimension(..));
        // The pattern of the wall selected, picked anywhere on the side that shows it.
        let tab = tab
            && !(modifying
                && local.is_some_and(|q| {
                    let line = d.pattern_line(unproject(q), PICK / k);
                    let shows = |id| d.owners.iter().zip(&d.parts).any(|(of, part)| *of == Some(id) && *part == render::Part::Pattern);
                    self.pattern_tab(&model, view.mm(q), |id| line.is_some_and(|(of, _)| of == id) || hovered == Some(id) && shows(id))
                }));
        let tab = tab && !(modifying && (self.reveal.tab() || self.orbit.tab_parts()));
        let nested = |host| render::section_nested(&model, id, source, host);
        let candidates = |front| {
            let (Some(at), Some((view, pixels))) = (local.map(unproject), shown_view) else { return (vec![front], Vec::new()) };
            let overlay = d.pick_all(at, PICK / k);
            let pixel = (f64::from(at.0) * source_ppp[0], f64::from(at.1) * source_ppp[1]);
            let work = self.cut.picking.get();
            let prepared = work.as_deref();
            #[cfg(test)]
            let prepared = prepared.or_else(|| self.cut.work.as_ref().filter(|(m, _)| Arc::ptr_eq(m, &model)).map(|(_, work)| work));
            let geometry = prepared.map_or_else(Vec::new, |work| render::section_pick_all_of(&model, work, id, view, pixels, pixel));
            project_tab::candidates(front, overlay, geometry, |host| render::nested_at(&nested(host), at, PICK / k))
        };
        // Tab in Modify lights the walls/runs and detail lines under the pointer, chains first; a selected curtain wall there
        // keeps Tab for its parts, as in a plan.
        let on_parts =
            hovered.is_some_and(|w| crate::curtain::tab_wall(&model, &self.selection, &[w], Some(w), self.tool == Tool::Modify) == Some(w));
        let mut chain_tabbed = false;
        if tab && !on_parts && modifying && !self.project_tab.advancing_owners() && (!detail_under.is_empty() || !other_under.is_empty()) {
            let shift = back || ui.input(|i| i.modifiers.shift);
            if self.canvas.chain_wraps(shift) && shown_pixels.is_some() && self.project_tab.has_alternates(candidates) {
                self.canvas.chain_clear();
            } else if self.canvas.chain_active {
                self.canvas.chain_advance(shift);
            } else {
                let drawn: std::collections::BTreeSet<Id> = d.owners.iter().flatten().copied().collect();
                let lines = crate::chain::lines3d(&model, &drawn);
                let mut list = crate::chain::candidates3d(&other_under, 64, |_| lines.clone());
                list.extend(crate::chain::plan_candidates(&model, id, &detail_under, &drawn, 64));
                list.truncate(64);
                if list.iter().any(crate::chain::Candidate::is_chain)
                    || shown_pixels.is_none()
                    || !self.project_tab.has_alternates(candidates)
                {
                    self.canvas.chain_start(list, id, shift);
                }
            }
            let n = self.canvas.chain_members().len();
            if n > 1 {
                (self.chain_note, self.status) = crate::chain_said(crate::chain::status(n, self.canvas.chain_truncated()));
            } else if !self.status.error {
                self.status = Status::default();
            }
            chain_tabbed = self.canvas.chain_active;
        }
        let mut part_taken = false;
        let mut finished_parts = false;
        if tab
            && !chain_tabbed
            && !self.project_tab.advancing_owners()
            && let (Some(q), Some(wall)) = (local, hovered)
            && crate::curtain::tab_wall(&model, &self.selection, &[wall], Some(wall), self.tool == Tool::Modify) == Some(wall)
            && let Some((cam, _)) = render::section_camera(&model, id, view)
            && let at = (f64::from(q.0), f64::from(q.1))
            && let laid = self.curtain_laid.of(&model, wall)
            && let Some(list) =
                crate::curtain::parts_on_ray(&model, &laid, id, wall, cam.point_at(at, 0.0), cam.point_at(at, 1000.0), 1.0 / view.scale)
        {
            self.curtain_part = crate::curtain::next_part(self.curtain_part, wall, &list);
            part_taken = self.curtain_part.is_some();
            finished_parts = !list.is_empty() && !part_taken;
            self.curtain_more.clear();
            if self.curtain_part.is_some() {
                self.selection = vec![wall];
            }
        }
        if tab && modifying && !chain_tabbed && !part_taken && shown_pixels.is_some() {
            if finished_parts {
                self.project_tab.finish_parts(candidates);
            } else {
                let reverse = back || ui.input(|i| i.modifiers.shift);
                self.project_tab.advance(reverse, candidates);
            }
            ui.ctx().request_repaint();
        }
        let hovered = self.canvas.chain_seed().or_else(|| if modifying { self.project_tab.current() } else { hovered });
        if !self.passive {
            let shot = shown_view.map(|shot| (shot, source_ppp));
            let under = local.and_then(|q| pick(&self.cut, &d, q));
            self.camera_hover_section(&model, id, view, local, (hovered.or(under), shot, local.map(unproject)));
        }
        let layer = !self.passive && local.is_some_and(|q| self.lights_a_layer(hovered, id, view.mm(q)));
        // A selected group lights its members, and a curtain wall selected stays as it is drawn, for the part Tab picks to be
        // seen on it; a group under the pointer lights its members, as a click would take it; in Edit Group the rest is greyed.
        let mut lit = crate::curtain::tinted_selection(&model, &self.lit_selection());
        // A wall's sweep or reveal, a roof's fascia or gutter picked, or under the pointer in Modify, is lit alone, in its wall's
        // or its roof's place (`orbit/by_camera.rs`).
        let mut lit_alone = self.parts_lit_alone().to_vec();
        lit.retain(|id| !lit_alone.contains(&Some(*id)));
        if modifying {
            let ray = local.zip(render::section_camera(&model, id, view)).map(|(q, (cam, _))| {
                let at = (f64::from(q.0), f64::from(q.1));
                (cam.point_at(at, 0.0), cam.point_at(at, -1000.0))
            });
            let hosts = self.orbit.light_parts(&model, hovered.filter(|_| !self.canvas.holds(ui)), true, false);
            let hovered = hovered.filter(|_| hosts[0].is_none());
            lit_alone.extend(hosts);
            lit_alone.push(self.reveal_light_ray(&model, hovered, ray, f64::from(PICK) / view.scale));
        } else if !self.passive {
            self.orbit.light_parts(&model, None, false, false);
        }
        let scope = self.session.group_scope();
        let mut hover_lit = match self.tool {
            Tool::Modify => crate::groups::hover_lit(&model, hovered, scope.as_ref(), self.group_pick()),
            // It lights the layer alone.
            _ if layer => Vec::new(),
            // Align and Dimension light the one line a click would take.
            Tool::Align(_) | Tool::Dimension(..) => Vec::new(),
            _ => hovered.into_iter().collect(),
        };
        for id in self.canvas.chain_members() {
            if !hover_lit.contains(&id) {
                hover_lit.push(id);
            }
        }
        hover_lit.retain(|id| !lit_alone.contains(&Some(*id)));
        // While a selection box is dragged, what it would take is lit, not what lies under the pointer.
        let boxing = self.boxing(ui);
        let boxed: std::collections::HashSet<Id> = self.canvas.boxed.iter().copied().filter(|_| boxing).collect();
        let lit: Vec<Id> = lit.into_iter().filter(|id| !boxed.contains(id)).collect();
        if boxing {
            hover_lit.clone_from(&self.canvas.boxed);
        }
        let lit_hover =
            crate::curtain::tinted_hover(&model, &self.selection, hovered.filter(|id| !boxing && !lit_alone.contains(&Some(*id))))
                .filter(|_| !layer && !matches!(self.tool, Tool::Dimension(..)));
        let mut tints: Vec<(Id, Rgb)> = lit
            .iter()
            .map(|id| (*id, rgb(canvas_pal().accent)))
            .chain(
                hover_lit
                    .iter()
                    .filter(|h| boxing || !lit.contains(h) && !(self.selection.contains(h) && crate::curtain::is_curtain(&model, **h)))
                    .map(|h| (*h, rgb(canvas_pal().hover))),
            )
            .collect();
        let lit_now: Vec<Id> = tints.iter().map(|(id, _)| *id).collect();
        tints.extend(crate::groups::greyed(&model, scope.as_ref(), &lit_now).into_iter().map(|id| (id, crate::groups::grey())));
        if self.cut.mode.0 {
            let request = Request {
                model: Arc::clone(&model),
                id,
                view: Some(view),
                size: [view.width, view.height],
                fit_height: (rect.height() - self.canvas.room).max(1.0) as u32,
                ppp,
                tints,
                card: self.card.section_device(),
            };
            if let Err(error) = self.cut.request(ui.ctx(), request) {
                self.status = Status { text: error, error: true, folders: Vec::new() };
            }
            if self.cut.ground != ground || self.cut.grid_background != grid_background {
                self.cut.upload(ui.ctx(), ground, grid_background);
            }
        } else {
            #[cfg(test)]
            if self.cut.tints != tints || self.cut.ground != ground || self.cut.grid_background != grid_background {
                self.cut.repaint(ui.ctx(), &model, id, view, tints, ground, grid_background);
            }
        }
        #[cfg(not(test))]
        let _ = (current, pixels);
        let d = self
            .cut
            .drawn
            .as_ref()
            .filter(|(_, _, shown, ..)| *shown == id)
            .map(|(.., drawing)| Arc::clone(drawing))
            .unwrap_or_else(|| Arc::clone(&d));
        // On a sheet the section goes through `ground`, kept to its frame; the sheet's own picture of it shows until one is made.
        let (ground, p) = (self.view_ground(ui, rect, displaying), ui.painter_at(rect));
        self.paint_background_grid(&ground, rect, view);
        // The underlay, made once the section is: behind it here, or over it below.
        let hold = self.cut.worker.as_ref().is_some_and(Latest::busy);
        let under = self.underlay_now(ui.ctx(), &model, id, view, hold);
        self.paint_underlay(ui.ctx(), &ground, rect, view, under.as_ref(), false);
        if let Some(b) = &behind {
            let textures = self.cut.behind.pictures.of(ui.ctx(), b, &mut self.pictures);
            paint(&ground, place, b, &lit, lit_hover, self.thin, &textures);
        }
        let image_rect = Rect::from_min_size(place.origin, egui::vec2(source.width as f32, source.height as f32) * k);
        if let Some(t) = self.cut.texture.as_ref().filter(|_| displaying) {
            t.paint(&ground, image_rect);
        }
        self.cut.placed = displaying.then_some((place, image_rect));
        #[cfg(test)]
        {
            self.cut.ghost_now = None;
        }
        // On the card, from triangles kept while the drawing is the same, as a plan is drawn; else egui's shapes.
        let pipeline = self.card.canvas();
        let textures = self.cut.textures.of(ui.ctx(), &d, &mut self.pictures);
        let kept = pipeline.as_ref().is_some_and(|pipeline| {
            self.cut.retained.paint(ui.ctx(), pipeline, &ground, place, rect.min, &d, &lit, lit_hover, self.thin, &textures)
        });
        if !kept {
            paint(&ground, place, &d, &lit, lit_hover, self.thin, &textures);
        }
        let own = crate::pictures::own_place(&model, id, view);
        self.image_frames(&p, rect, &own, id, hovered);
        if boxing {
            crate::canvas::paint_hovered(&ground, place, &d, &boxed, self.thin);
        }
        self.dimension_text_preview(&p, rect, &view, &model);
        // The working aid a plan has: which view this is. On the screen only; the drawing has no name here.
        if self.show_view_name {
            self.corner_name(ui.ctx(), &p, rect, model.view_name(id).unwrap_or_default());
        }
        if modifying && let Some((x, y)) = local {
            self.project_tab
                .draw(&p, rect.min + egui::vec2(x, y), |q| place.pos(((q.0 / source_ppp[0]) as f32, (q.1 / source_ppp[1]) as f32)));
        }
        crate::nested_tab::outline_seen(&p, &model, hovered, &self.selection, nested, |q| place.pos(q));
        self.paint_underlay(ui.ctx(), &ground, rect, view, under.as_ref(), true);
        // Underlay Settings' Move or Rotate is picking here: the view's own clicks wait.
        let picking = self.underlay_pick(ui, &response, &p, rect, &view, id, None);
        crate::cowork::paint_plan(&p, &self.cowork, &self.cowork_seen, &model, ("section", id), rect, &view, (&d, place));
        if let Some((cam, clip)) = render::section_camera(&model, id, view) {
            let screen = |c: [f64; 3]| {
                let (x, y, _) = cam.project(c);
                rect.min + egui::vec2(x as f32, y as f32)
            };
            // What the tools that pick by the camera would do at the pointer, and their parts picked or under it.
            self.paint_by_camera(&p, &screen, !self.passive);
            if !self.passive {
                self.paint_sweep_edit(ui, &p, &screen, Some(&(cam, clip).into()));
            }
            // A curtain wall selected shows by its outline, and the part Tab has picked, and the one it would go to, on it.
            if self.curtain_part.is_none() {
                for w in self.selection.iter().filter_map(|i| model.wall(*i).filter(|_| crate::curtain::is_curtain(&model, *i))) {
                    let ring = bimcraft_core::curtain::outline_on_face(&model, w).iter().map(|c| screen(*c)).collect();
                    crate::curtain::mark_wall(&p, ring);
                }
            }
            let aim = crate::curtain::wall_to_tab(&model, &self.selection, &self.tool)
                .filter(|_| !modifying || !self.project_tab.advancing_owners())
                .zip(local)
                .and_then(|(wall, q)| {
                    let at = (f64::from(q.0), f64::from(q.1));
                    let laid = self.curtain_laid.of(&model, wall);
                    let list = crate::curtain::parts_on_ray(
                        &model,
                        &laid,
                        id,
                        wall,
                        cam.point_at(at, 0.0),
                        cam.point_at(at, 1000.0),
                        1.0 / view.scale,
                    )?;
                    Some((wall, list))
                });
            self.curtain_part_aim(aim);
            let face_mark = |p: &egui::Painter, wall: Id, part, picked: bool| {
                let l = self.curtain_laid.of(&model, wall);
                for ring in model.wall(wall).map_or_else(Vec::new, |w| bimcraft_core::curtain::face_rings(&l, &model, w, part)) {
                    crate::curtain::mark_part(p, ring.iter().map(|c| screen(*c)).collect(), picked);
                }
            };
            if let Some((wall, part)) = self.curtain_aim {
                face_mark(&p, wall, part, false);
            }
            if let Some((part_of, _)) = self.curtain_part {
                for part in self.curtain_parts_picked() {
                    face_mark(&p, part_of, part, true);
                }
            }
            // The column or beam side whose finish is being set in its dialog: that face lit
            // and named in the section, as on the plan.
            if let Some((member, side, phase)) = &self.member_face_lit
                && let Some(e) = model.elements.get(*member)
                && let Some(face) = model.member_side_face(e, Some(phase), *side)
            {
                let ring: Vec<egui::Pos2> = face.quad.iter().map(|q| screen(*q)).collect();
                let mid = ring.iter().fold(egui::Vec2::ZERO, |a, q| a + q.to_vec2()) / ring.len() as f32;
                crate::properties::mark_member_face(&p, ring, *side, egui::pos2(mid.x, mid.y));
            }
            // Add/Remove Segments: the stretch of line a click would take off or put back.
            if let Tool::CurtainSegment { wall } = self.tool {
                let aim = local.zip(model.wall(wall)).and_then(|(q, w)| {
                    let at = (f64::from(q.0), f64::from(q.1));
                    bimcraft_core::curtain::on_plane(&model, w, cam.point_at(at, 0.0), cam.point_at(at, 1000.0))
                });
                self.curtain_segment_aim(aim);
                if let Some((wall, at)) = self.curtain_segment_hover
                    && let Some([a, b]) = model.wall(wall).and_then(|w| bimcraft_core::curtain::segment_on_face(&model, w, at))
                {
                    p.line_segment([screen(a), screen(b)], egui::Stroke::new(3.0, canvas_pal().accent));
                }
            }
            // The Curtain Grid tool: where the cursor would place a line.
            if let Tool::CurtainGrid { wall, .. } = self.tool {
                let aim = local.zip(model.wall(wall)).and_then(|(q, w)| {
                    let at = (f64::from(q.0), f64::from(q.1));
                    bimcraft_core::curtain::on_plane(&model, w, cam.point_at(at, 0.0), cam.point_at(at, 1000.0))
                });
                self.curtain_grid_aim(aim);
                if let Some((wall, at, way)) = self.curtain_grid_hover()
                    && let Some(w) = model.wall(wall)
                {
                    let [a, b] = bimcraft_core::curtain::line_on_face(&model, w, way, at);
                    p.line_segment([screen(a), screen(b)], egui::Stroke::new(2.0, canvas_pal().accent));
                }
            }
        }
        // While a note is written here, the pointer is its editor's.
        if self.writing_in(id) {
            p.extend(crop);
            p.extend(datum);
            self.note_canvas(ui, &response, &p, place, &d);
            self.nav_bar(ui, rect, id);
            return;
        }
        p.extend(crop);
        p.extend(callout);
        self.note_grip_press(ui, &response);
        self.note_grips(ui, &response, &p, place, &d, id);
        // A placed picture's grips, and a drag from it moves it.
        if !picking {
            let from = response
                .drag_started_by(egui::PointerButton::Primary)
                .then(|| ui.input(|i| i.pointer.press_origin()))
                .flatten()
                .filter(|_| !self.framing_dragged() && self.note_grip.is_none())
                .and_then(|o| pick(&self.cut, &d, (o.x - rect.min.x, o.y - rect.min.y)));
            self.image_grip_drag(ui, &response, rect, &own, id, from);
            self.image_grip_overlay(ui, &p, rect, &own, id);
        }
        let item = self.detail_item_grips(ui, &p, &response, rect, view, id);
        p.extend(item);
        // A drag on what has its pattern picked shifts the pattern.
        let pressed = ui.input(|i| i.pointer.press_origin()).map(|o| (o.x - rect.min.x, o.y - rect.min.y));
        let over =
            pressed.zip(self.picked_pattern()).filter(|_| response.drag_started() && self.image_grip.is_none()).is_some_and(|(q, of)| {
                pick(&self.cut, &d, q) == Some(of) || d.pattern_line(unproject(q), PICK / k).is_some_and(|(id, _)| id == of)
            });
        let shifted = self.pattern_drag(ui, &response, rect, &view, over);
        if let Some(by) = shifted {
            let ((ax, ay), (bx, by)) = (view.px(P2(0.0, 0.0)), view.px(by));
            self.paint_shifted(&p, place, &d, egui::vec2(bx - ax, by - ay));
        }
        // Any other draws a selection box: it takes what the drawing over the picture has in it, and
        // what the picture shows.
        let held = self.cut.image.take();
        let image = held.as_ref().filter(|_| displaying);
        let inside = |a: (f32, f32), b: (f32, f32), crossing: bool| {
            let (a, b) = (unproject(a), unproject(b));
            let scaled = |q: (f32, f32)| (f64::from(q.0) * source_ppp[0], f64::from(q.1) * source_ppp[1]);
            let mut found = d.in_box(a, b, crossing);
            found.extend(behind.as_ref().map(|d| d.in_box(a, b, crossing)).unwrap_or_default());
            found.extend(image.map(|i| i.in_box(scaled(a), scaled(b), crossing)).unwrap_or_default());
            found.sort_unstable();
            found.dedup();
            found
        };
        let shown = ([Arc::as_ptr(&d) as usize, image.map_or(0, |i| Arc::as_ptr(i) as usize)], view);
        // Edit Profile sketched here: its lines on the wall's face, a drag from a picked line's end holding its grip, not a box.
        let profile = self
            .sketch_face_in(Sheet::Section(id))
            .zip(render::section_camera(&model, id, view))
            .map(|(surface, (cam, _))| crate::sketch3d::Plane { cam, rect, ppp: 1.0, surface });
        let gripped = self.sketch3d_grab(ui, &response, profile);
        let held_picture = self.image_grip.is_some();
        // The end grips of a sweep picked, before a box is drawn from there.
        let free = !gripped && !held_picture && !picking && shifted.is_none();
        let held_sweep = render::section_camera(&model, id, view)
            .is_some_and(|(cam, clip)| self.sweep_grip_drag_section(ui, &response, &(cam, clip).into(), rect.min, free));
        let dragged_text = !gripped
            && !held_picture
            && !held_sweep
            && shifted.is_none()
            && self.dimension_text_drag(ui, &response, rect, &view, id, false, &model);
        let boxed = if gripped || held_picture || held_sweep || dragged_text || shifted.is_some() {
            Vec::new()
        } else {
            self.drag_box(ui, &response, rect, shown, inside)
        };
        self.cut.image = held;
        p.extend(boxed);
        p.extend(datum);
        if let Some(u) = &upright {
            let screen = |q| {
                let (x, y) = view.px(u.seen(q));
                Some(rect.min + egui::vec2(x, y))
            };
            let marks = self.connector_marks(ui, &model, hovered, None, &screen);
            crate::connectors::paint(&p, &marks, ui.input(|i| i.pointer.latest_pos()));
        }
        let clicked = self.clicked_at(&response).filter(|_| !picking).map(|at| (at.x - rect.min.x, at.y - rect.min.y));
        if let Some(plane) = profile {
            self.sketch3d(ui, &response, &p, plane, clicked.map(|q| rect.min + egui::vec2(q.0, q.1)), None, tab);
            self.context_menu(&response);
            self.nav_bar(ui, rect, id);
            return;
        }
        // Along the line and up, to the nearest 10 mm.
        let grid = self.background_grid();
        let snapping = self.grid_snapping;
        let snaps = self.snaps_now();
        let at = |q: (f32, f32)| {
            let p = view.mm(q);
            // What the view shows there first: a stair's nosing, a detail line's end, a note's anchor, a level, the corner of
            // the wall or the window under the cursor.
            let reach = bimcraft_core::snap::Reach { point: crate::canvas::SNAP / view.scale, line: f64::from(PICK) / view.scale };
            let found = bimcraft_core::drawing_plane::snap(&model, id, hovered, p, reach, &[], false, &snaps);
            if !matches!(found.kind, bimcraft_core::snap::Kind::Free) {
                return found.at;
            }
            if snapping && let Some(at) = grid.nearest(p) {
                return at;
            }
            P2((p.0 / 10.0).round() * 10.0, (p.1 / 10.0).round() * 10.0)
        };
        // The eyedropper's or the syringe's click is its own, whatever tool is in hand.
        let transfer = self.transfer_keys(click_modifiers(ui));
        if let (Some(transfer), Some(q)) = (transfer, clicked) {
            let found = pick(&self.cut, &d, q);
            self.transfer_click(transfer, found);
        }
        let clicked = clicked.filter(|_| transfer.is_none());
        let twice = transfer.is_none() && response.double_clicked();
        // A double click on a detail's callout opens the detail; a reference callout opens the drafting view it refers to.
        if twice && let Some(id) = hovered.filter(|id| matches!(model.elements.get(*id), Some(Element::DetailView(_)))) {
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
        // On a keynote, its number.
        if twice
            && self.tool == Tool::Modify
            && let Some(on) = hovered.filter(|h| matches!(model.elements.get(*h), Some(Element::Tag(t)) if model.tags_keynote(t)))
        {
            self.change_keynote(on);
            return;
        }
        // A double click on a note writes in it.
        if twice && let Some(note) = hovered.filter(|h| crate::notes::is_note(&model, *h)) {
            self.edit_note(note);
            return;
        }
        if let Tool::ExportRegion(first) = self.tool {
            let cursor = ui.input(|i| i.pointer.latest_pos()).filter(|c| rect.contains(*c));
            if let Some(cursor) = cursor {
                let screen = |a: P2| rect.min + egui::vec2(view.px(a).0, view.px(a).1);
                crate::export::region_band(&ui.painter_at(rect), first.map(screen), cursor);
            }
            if let Some(q) = clicked {
                self.export_region_at(view.mm(q));
            }
            return;
        }
        // What a click would paste: the box round it, its middle at the cursor.
        if self.tool == Tool::Paste
            && let Some(frame) = bimcraft_core::clipboard::Frame::of(&model, id)
            && let Some([lo, hi]) = self.paste_extent(&frame)
            && let Some(cursor) = ui.input(|i| i.pointer.latest_pos()).filter(|c| rect.contains(*c))
        {
            let mid = (lo + hi) * 0.5;
            let c = at((cursor.x - rect.min.x, cursor.y - rect.min.y));
            let screen = |a: P2| rect.min + egui::vec2(view.px(a + c - mid).0, view.px(a + c - mid).1);
            let r = egui::Rect::from_two_pos(screen(lo), screen(hi));
            ui.painter_at(rect).rect_stroke(r, 0.0, egui::Stroke::new(1.0, crate::style::pal().accent), egui::StrokeKind::Middle);
        }
        // The tag a click would place on what is under the cursor, its head at the cursor, as a plan shows it.
        if self.tool == Tool::Tag
            && !self.passive
            && let Some(q) = local
            && let Some(on) = hovered.filter(|h| !matches!(model.elements.get(*h), Some(Element::Tag(_))))
            && let Some(offset) = tag_head(&model, id, on, at(q))
            && let Some(host) = model.elements.guid(on)
        {
            let type_name = self.tag_type_for(on);
            let label = Some(self.tag_label.trim().to_string()).filter(|l| !l.is_empty() && type_name.is_none());
            let tag = Tag {
                host,
                view: model.elements.guid(id),
                ceiling: false,
                offset: Some(offset),
                orientation: model.new_tag_orientation(type_name.as_ref(), self.tag_orientation),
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
            };
            if let Some(sketched) = render::section_tag_sketch(&model, id, view, &tag) {
                let owner = [model.next_id];
                crate::canvas::ghost(&ui.painter_at(rect), crate::canvas::Place::at(rect.min), &sketched, &owner, &|pt| pt);
            }
        }
        // The material tag a click would place, and the layer it names, lit.
        if self.tool == Tool::MaterialTag
            && !self.passive
            && let Some(q) = local
            && let Some(on) = hovered
            && let Ok(tag) = self.material_tag(on, id, view.mm(q))
            && let Some(sketched) = render::section_tag_sketch(&model, id, view, &self.tag_placed(tag))
        {
            let (p, place) = (ui.painter_at(rect), crate::canvas::Place::at(rect.min));
            crate::canvas::light_layer(&p, &d, place, on, place.pos(q));
            crate::canvas::ghost(&p, place, &sketched, &[model.next_id], &|pt| pt);
        }
        // A layer is the one under the pointer itself; a place may snap.
        let of_place = self.keynote_of_place().is_some();
        let keynote_point = |q: (f32, f32)| if of_place { at(q) } else { view.mm(q) };
        // The keynote a click would place, and the layer it numbers, lit.
        if self.tool == Tool::Keynote
            && !self.passive
            && let Some(q) = local
            && let Some(tag) = self.keynote_previewed(hovered, id, keynote_point(q))
        {
            let (p, place) = (ui.painter_at(rect), crate::canvas::Place::at(rect.min));
            if let Some(on) = hovered.filter(|_| tag.part.is_some()) {
                crate::canvas::light_layer(&p, &d, place, on, place.pos(q));
            }
            if let Some(sketched) = render::section_tag_sketch(&model, id, view, &self.tag_placed(tag)) {
                crate::canvas::ghost(&p, place, &sketched, &[model.next_id], &|pt| pt);
            }
        }
        // Only edit through the model generation being displayed. A stale picture must never
        // lend a reference to geometry from a newer snapshot.
        let fresh = self.cut.shown.as_ref().is_some_and(|(m, v, ..)| *v == id && Arc::ptr_eq(m, &model));
        if let Some(picked) = self.pattern_lines() {
            crate::pattern_pick::paint(&p, place, &d, &picked, egui::Stroke::new(2.0, canvas_pal().hover), &|q| q);
        }
        self.over_dimension_control = false;
        self.pattern_locks(ui, &model, rect, &|q| rect.min + egui::vec2(view.px(q).0, view.px(q).1), &d);
        self.dimension_number_grips(ui, &model, &view, rect, id);
        // A click on a padlock takes nothing behind it.
        let clicked = clicked.filter(|_| !self.over_dimension_control);
        let turning = matches!(self.tool, Tool::Rotate { .. }) && self.picked_pattern().is_some();
        if turning || matches!(self.tool, Tool::Align(_)) {
            let (cursor, pick) = (local.map(|q| view.mm(q)), clicked.is_some() && fresh);
            if turning {
                self.section_turn(&p, rect, view, place, &d, cursor, pick);
            } else {
                let line = local.filter(|_| fresh).and_then(|q| d.pattern_line(unproject(q), PICK / k));
                self.section_align(&p, rect, view, id, cursor, pick, hovered, line);
            }
            self.context_menu(&response);
            self.nav_bar(ui, rect, id);
            return;
        }
        if self.vertical_tools(ui, &p, rect, view, id, local, clicked.filter(|_| fresh), hovered, &beside, (&d, place)) {
            if let (&Tool::Move(Some(a)), Some(b)) = (&self.tool, self.canvas.cursor) {
                let ((ax, ay), (bx, by)) = (view.px(a), view.px(b));
                if self.paint_shifted(&p, place, &d, egui::vec2(bx - ax, by - ay)) {
                    // Over the lines, to be read.
                    let at = rect.min + egui::vec2(bx + 12.0, by - 12.0);
                    crate::canvas::tag(&p, at, egui::Align2::LEFT_BOTTOM, model.length(a.dist(b)));
                }
            }
            self.context_menu(&response);
            self.nav_bar(ui, rect, id);
            return;
        }
        if self.tool == Tool::AlignMaterial {
            if let Some((cam, _)) = render::section_camera(&model, id, view) {
                let px = |at: egui::Pos2| (at.x - rect.min.x, at.y - rect.min.y);
                // From the cut on into the view.
                let rays = |at: egui::Pos2| {
                    let at = (f64::from(px(at).0), f64::from(px(at).1));
                    let (from, on) = (cam.point_at(at, 0.0), cam.point_at(at, -1.0));
                    vec![(from, std::array::from_fn(|k| on[k] - from[k]))]
                };
                let screen = |q: bimcraft_core::view3d::P3| {
                    let (x, y, _) = cam.project(q);
                    rect.min + egui::vec2(x as f32, y as f32)
                };
                let under = local.and_then(|q| image_at(&self.cut, q));
                let eyes =
                    crate::align_material::Eyes { rays: &rays, screen: &screen, seen: &|_| crate::align_material::Seen::Only(under) };
                self.align_material_in(ui, &response, &p, &eyes);
            }
            self.context_menu(&response);
            self.nav_bar(ui, rect, id);
            return;
        }
        // Paint is click after click, and each draws the picture again: a click that comes sooner waits for it.
        if !self.passive {
            let late = &mut self.cut.late;
            late.retain(|(at, tool, _)| *at == id && *tool == self.tool);
            if let Some(q) = clicked.filter(|_| late.len() < MAX_LATE && matches!(self.tool, Tool::Paint | Tool::Unpaint)) {
                late.push((id, self.tool.clone(), view.mm(q)));
            }
            if let Some(shot) = shown_view.filter(|_| !self.cut.late.is_empty() && self.cut.can_pick(&model)) {
                let (.., at) = self.cut.late.remove(0);
                let q = view.px(at);
                let seen = image_at(&self.cut, q).and_then(|on| {
                    let (x, y) = unproject(q);
                    let pixel = (f64::from(x) * source_ppp[0], f64::from(y) * source_ppp[1]);
                    let cut = self.cut.cuts_at(&model, id, shot, pixel);
                    self.cut.surface(&model, id, shot, on, pixel).map(|(s, face)| (s, face.filter(|_| !cut)))
                });
                match seen {
                    Some((s, face)) => self.paint_seen(&model, s, face),
                    None => self.paint_face(id, None, false),
                }
            }
        }
        match (clicked, &self.tool) {
            (Some(_), tool) if by_camera::picks_by_camera(tool) => self.camera_click(Some(id)),
            (Some(_), Tool::Attach) => match hovered {
                Some(id) => self.attach_to(id),
                None => self.status = Status { text: crate::lang::t(self.prompt()).into(), error: true, folders: Vec::new() },
            },
            // The selected roof, into the one clicked; one it can't run into says why.
            (Some(q), Tool::JoinRoofs) => {
                let there = hovered.or_else(|| image_at(&self.cut, q));
                self.join_roof_to(there);
            }
            // Above, once the picture shows what the click before it painted.
            (Some(_), Tool::Paint | Tool::Unpaint) => {}
            (Some(_), Tool::Component) if self.placing_on_a_face() => self.place_on_face_aimed(),
            (Some(q), _) if self.curtain_face_tool() => {
                let wall = match self.tool {
                    Tool::CurtainGrid { wall, .. } | Tool::CurtainSegment { wall } => Some(wall),
                    _ => self.curtain_grid_moving().map(|(w, _)| w),
                };
                let on = wall.and_then(|w| model.wall(w)).zip(render::section_camera(&model, id, view)).and_then(|(w, (cam, _))| {
                    let at = (f64::from(q.0), f64::from(q.1));
                    bimcraft_core::curtain::on_plane(&model, w, cam.point_at(at, 0.0), cam.point_at(at, 1000.0))
                });
                self.curtain_face_click(on);
            }
            (Some(q), Tool::Modify) => {
                // A member of a group is picked as its group, as in a plan; a chain Tab lit is taken whole.
                let chain = self.canvas.chain_members();
                let found: Vec<Id> = if chain.is_empty() {
                    let found =
                        if modifying && local == Some(q) && self.project_tab.advancing_owners() { hovered } else { pick(&self.cut, &d, q) };
                    let found: Vec<Id> = found.into_iter().collect();
                    self.group_picks(&self.session.model, &found, true)
                } else {
                    self.group_picks(&self.session.model, &chain, true)
                };
                self.pick_up(found.clone(), click_modifiers(ui));
                self.part_pick_up(&model, &found);
                self.canvas.chain_clear();
                // The second of two clicks on it edits it.
                if response.double_clicked() && !click_modifiers(ui).any() {
                    self.open_double_clicked();
                }
            }
            (Some(q), Tool::Demolish) => {
                if let Some(id) = pick(&self.cut, &d, q) {
                    self.demolish(id);
                }
            }
            (Some(q), Tool::Text) => self.write_note(id, at(q)),
            (Some(q), Tool::Paste) => self.paste_at(id, at(q)),
            (Some(q), Tool::PickLevel) => match pick_level(&d, q) {
                Some(l) => self.paste_on_level(l),
                None => self.status = Status { text: crate::lang::t("click a level line").into(), error: true, folders: Vec::new() },
            },
            (Some(q), Tool::Spot) => {
                self.run("spot", json!({"at": [at(q).0, at(q).1], "view": id}));
            }
            // The element clicked, tagged in this view (issue 894), as the Tag tool's Options Bar says.
            (Some(q), Tool::Tag) => {
                if let Some(host) = pick(&self.cut, &d, q).filter(|h| !matches!(model.elements.get(*h), Some(Element::Tag(_)))) {
                    let mut p = self.tag_asked(host);
                    p["view"] = json!(id);
                    if let Some(offset) = tag_head(&model, id, host, at(q)) {
                        p["offset"] = json!(offset);
                    }
                    self.run("tag", p);
                }
            }
            (Some(q), Tool::MaterialTag) => {
                if let Some(host) = hovered {
                    self.place_material_tag(host, id, view.mm(q));
                }
            }
            (Some(q), Tool::Keynote) => self.keynote_click(hovered, id, keynote_point(q)),
            (Some(_), _) => self.click_unplaced(Sheet::Section(id)),
            (None, _) => {}
        }
        // A right click on Tab's chain takes it before the menu opens, as a click does.
        if response.secondary_clicked() {
            let chain = self.canvas.chain_members();
            if !chain.is_empty() {
                self.pick_up(chain, click_modifiers(ui));
                self.canvas.chain_clear();
            }
        }
        self.context_menu(&response);
        self.nav_bar(ui, rect, id);
    }
}

/// What of a section is under the pointer: the element, the picture on screen (how it is framed, and its pixels to one of the
/// drawing's), and the pointer in that drawing.
type Under = (Option<Id>, Option<((View, View), [f64; 2])>, Option<(f32, f32)>);

impl BimApp {
    /// The hover of the tools that pick by the camera (`orbit/by_camera.rs`) in section or elevation `id`, seen through `view`,
    /// the pointer at `local`.
    fn camera_hover_section(&mut self, model: &Arc<Model>, id: Id, view: View, local: Option<(f32, f32)>, (under, shot, drawn): Under) {
        let Some((cam, clip)) = render::section_camera(model, id, view) else { return };
        let look = by_camera::picks_by_camera(&self.tool).then(|| bimcraft_core::graphics::Look::of(model, id));
        let shown = |id: Id| look.as_ref().is_none_or(|l| l.shows(id));
        let at = local.map(|q| (f64::from(q.0), f64::from(q.1)));
        let on = match self.tool {
            // The face the pointer's ray meets first, which a sweep or a groove goes on, not the sweep in front of it. Only of a
            // wall the view shows: the one under the pointer, where the picture names one; else any it doesn't hide.
            Tool::WallSweep | Tool::WallReveal => at.and_then(|at| {
                let faces = |w: Id| match under {
                    Some(u) if model.wall(u).is_some() => u == w,
                    _ => shown(w),
                };
                // Depth grows toward the eye: into the view is less of it.
                by_camera::On::wall_on_ray(model, cam.point_at(at, 0.0), cam.point_at(at, -1000.0), &faces)
            }),
            _ if by_camera::wants_surface(&self.tool) || self.placing_on_a_face() => {
                under.filter(|u| self.has_parts(model, *u)).and_then(|owner| {
                    let ((view, pixels), ppp) = shot?;
                    let (x, y) = drawn?;
                    let (on, face) = self.cut.surface(model, id, (view, pixels), owner, (f64::from(x) * ppp[0], f64::from(y) * ppp[1]))?;
                    let on = by_camera::On::of(model, on);
                    // A cut looks no way: nothing goes on a face there.
                    Some(by_camera::On { normal: on.normal.filter(|_| face.is_some()), ..on })
                })
            }
            _ => None,
        };
        self.camera_hover(&by_camera::Aim { model, view: Some(id), sight: (cam, clip).into(), at, on, shown: &shown });
    }

    /// Whether the surface under the pointer on `id` matters: it has a sweep, a fascia or a gutter to pick, or is a wall a tool
    /// that works on walls takes, or anything a component could stand on the face of.
    fn has_parts(&self, m: &Model, id: Id) -> bool {
        if self.placing_on_a_face() {
            return true;
        }
        match m.elements.get(id) {
            Some(Element::Wall(w)) => self.tool != Tool::Modify || !w.sweeps.is_empty(),
            Some(Element::Roof(r)) => !r.fascias.is_empty() || !r.gutters.is_empty(),
            _ => false,
        }
    }
}

/// The most clicks of Paint that wait for a picture.
const MAX_LATE: usize = 32;

/// A surface a section shows, and which face of its element it is, as paint names it: empty where it has no name for it, none
/// on a cut.
type Seen = (bimcraft_core::view3d::Surface, Option<&'static str>);

/// What [`Cut::surface`] was asked: of which model, in which section and picture, which element, at which pixel.
struct Surfaced {
    model: std::sync::Weak<Model>,
    asked: (Id, (View, View), Id, (f64, f64)),
}

impl Cut {
    /// Whether model `model`'s work is ready to be picked from.
    fn can_pick(&self, model: &Arc<Model>) -> bool {
        #[cfg(test)]
        if self.work.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, model)) {
            return true;
        }
        #[cfg(not(test))]
        let _ = model;
        self.picking.get().is_some()
    }

    /// Whether the section cuts something under `pixel` of the picture shown. Asked at a click: it goes through all that is there.
    fn cuts_at(&self, model: &Arc<Model>, id: Id, shot: (View, View), pixel: (f64, f64)) -> bool {
        let work = self.picking.get();
        let work = work.as_deref();
        #[cfg(test)]
        let work = work.or_else(|| self.work.as_ref().filter(|(m, _)| Arc::ptr_eq(m, model)).map(|(_, work)| work));
        work.is_some_and(|work| render::section_cuts_at(model, work, id, shot, pixel))
    }

    /// The surface of element `owner` under `pixel` of the picture shown, once its model's work is ready to be picked from. Kept
    /// while the pointer rests: a frame drawn again asks the same.
    fn surface(&mut self, model: &Arc<Model>, id: Id, shot: (View, View), owner: Id, pixel: (f64, f64)) -> Option<Seen> {
        let asked = (id, shot, owner, pixel);
        if let Some((of, found)) = &self.surfaced
            && of.asked == asked
            && of.model.as_ptr() == Arc::as_ptr(model)
        {
            return *found;
        }
        let work = self.picking.get();
        let work = work.as_deref();
        #[cfg(test)]
        let work = work.or_else(|| self.work.as_ref().filter(|(m, _)| Arc::ptr_eq(m, model)).map(|(_, work)| work));
        let found = render::section_surface(model, work?, id, shot, owner, pixel);
        self.surfaced = Some((Surfaced { model: Arc::downgrade(model), asked }, found));
        found
    }
}

/// How far `head`, a point of view `id`, is from where a tag of `host` points in it, mm: a tag's head goes where the click is.
fn tag_head(m: &Model, id: Id, host: Id, head: P2) -> Option<P2> {
    let at = m.tag_point_in(id, host).or_else(|| m.tag_point(host))?;
    let anchor = bimcraft_core::drawing_plane::DrawingPlane::of(m, id)?.project(at);
    Some(P2((head.0 - anchor.0).round(), (head.1 - anchor.1).round()))
}

#[cfg(test)]
mod worker_tests {
    use super::*;
    use crate::Sheet;
    use bimcraft_core::engine::Session;
    use std::time::{Duration, Instant};

    fn harness() -> (egui_kittest::Harness<'static, BimApp>, Id) {
        let mut session = Session::new();
        session.script(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#).unwrap();
        let id = session.execute("section", &json!({"start": [-1000,3000], "end": [9000,3000]})).unwrap()["id"].as_u64().unwrap();
        let mut app = BimApp::new(session);
        app.cut.mode.0 = true;
        app.open_sheet(Sheet::Section(id));
        let harness = egui_kittest::Harness::builder()
            .with_accessibility_check(false)
            .allow_missing_glyphs()
            .with_size([1280.0, 800.0])
            .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
        (harness, id)
    }

    fn settle(harness: &mut egui_kittest::Harness<BimApp>, id: Id) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // Idle before the step, whose poll then takes what the worker finished: idle after it, a frame may wait unpolled.
            let idle = harness.state().cut.worker.as_ref().is_some_and(|w| !w.busy());
            harness.step();
            let cut = &harness.state().cut;
            if idle && cut.shown.as_ref().is_some_and(|(_, shown, ..)| *shown == id) {
                break;
            }
            assert!(Instant::now() < deadline, "worker did not publish a frame: {}", harness.state().status.text);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn the_real_worker_fits_and_renders_a_section_without_blocking_ui_frames() {
        let (mut harness, id) = harness();
        settle(&mut harness, id);
        let shown = harness.state().cut.shown.as_ref().unwrap();
        assert!(harness.state().canvas.has_view(id));
        assert_eq!(harness.state().cut.drawn.as_ref().unwrap().3, shown.2);
        assert_eq!(harness.state().cut.image.as_ref().unwrap().width, shown.3.width);
        harness.state_mut().open_sheet(Sheet::Plan(100000));
        assert!(harness.state().cut.worker.is_none(), "closing a section must cancel its worker");
    }

    /// Three sections side by side, two of them never opened, so fitted where they stand: each worker's picture comes and
    /// stays. Sharing one worker, each cancelled the others' at every frame, and none ever came.
    #[test]
    fn sections_side_by_side_each_get_their_picture_and_then_nothing_is_made() {
        let (mut harness, id) = harness();
        let mut beside = Vec::new();
        for y in [1500, 4500] {
            let made = harness.state_mut().session.execute("section", &json!({"start": [-1000, y], "end": [9000, y]})).unwrap();
            beside.push(Sheet::Section(made["id"].as_u64().unwrap()));
        }
        let app = harness.state_mut();
        app.views.extend(beside.iter().copied());
        app.tile_views();
        let generations = |app: &BimApp| -> Vec<u64> {
            let made = |s: &Sheet| app.panes.get(s).filter(|p| p.cut.texture.is_some()).map_or(0, |p| p.cut.generation);
            beside.iter().map(made).chain([app.cut.generation]).collect()
        };
        let still = |harness: &mut egui_kittest::Harness<BimApp>| {
            let deadline = Instant::now() + Duration::from_secs(20);
            let (mut quiet, mut last) = (0, Vec::new());
            while quiet < 20 {
                harness.step();
                let now = generations(harness.state());
                quiet = if harness.state().settled() && !now.contains(&0) && now == last { quiet + 1 } else { 0 };
                last = now;
                assert!(Instant::now() < deadline, "the sections never stand still: {last:?}");
                std::thread::sleep(Duration::from_millis(1));
            }
            last
        };
        let drawn = still(&mut harness);
        for sheet in &beside {
            let Sheet::Section(section) = sheet else { panic!("a section") };
            assert!(harness.state().canvas.has_view(*section), "fitted once, and kept");
        }
        // The active one zoomed: its picture alone is made again.
        harness.state_mut().canvas.zoom(id, 1.5);
        let zoomed = still(&mut harness);
        assert_eq!(zoomed[..2], drawn[..2]);
        assert!(zoomed[2] > drawn[2]);
    }

    #[test]
    fn a_click_of_paint_before_the_picture_shows_the_last_one_waits_for_it() {
        let (mut harness, id) = harness();
        settle(&mut harness, id);
        harness.state_mut().set_tool(Tool::Paint);
        settle(&mut harness, id);
        let model = Arc::clone(&harness.state().session.model);
        let walls: Vec<Id> = model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect();
        let click = |harness: &mut egui_kittest::Harness<BimApp>, p: P2| {
            let at = harness.state().screen(p);
            harness.hover_at(at);
            harness.step();
            for pressed in [true, false] {
                let button = egui::PointerButton::Primary;
                harness.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: egui::Modifiers::NONE });
                harness.step();
            }
        };
        // The north wall seen beyond the line, twice at once: its paint, and the same paint again, neither refused.
        let undo = harness.state().session.history().len();
        for x in [3000.0, 6000.0, 4000.0] {
            click(&mut harness, P2(x, 1500.0));
            assert!(!harness.state().status.error, "{}", harness.state().status.text);
        }
        for _ in 0..4 {
            settle(&mut harness, id);
        }
        assert!(harness.state().cut.late.is_empty());
        let painted = harness.state().session.model.elements.get(walls[2]).and_then(|e| e.params()?.get("Paint").cloned());
        assert!(painted.is_some() && harness.state().session.history().len() > undo, "{painted:?}");
        assert!(harness.state().status.text.starts_with("Painted with"), "{}", harness.state().status.text);
        // On the cut of a wall there is no face to paint.
        let undo = harness.state().session.history().len();
        // The west wall's is where the north wall's mitred end lies just beyond it, too.
        click(&mut harness, P2(1000.0, 1500.0));
        settle(&mut harness, id);
        assert!(
            harness.state().status.error && harness.state().status.text.contains("a cut has no face"),
            "{}",
            harness.state().status.text
        );
        assert_eq!(harness.state().session.history().len(), undo);
    }

    #[test]
    fn navigation_reprojects_the_displayed_picture_and_picks_that_same_generation() {
        let (mut harness, id) = harness();
        settle(&mut harness, id);
        let old = Arc::clone(harness.state().cut.image.as_ref().unwrap());
        let source = harness.state().cut.shown.as_ref().unwrap().2;
        let (x, y) = (old.width / 2, old.height / 2);
        let picked = old.pick(f64::from(x), f64::from(y)).unwrap();
        let point = source.mm((x as f32 * source.width as f32 / old.width as f32, y as f32 * source.height as f32 / old.height as f32));
        let (entered, enter) = std::sync::mpsc::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let mut renderer = Renderer::default();
        let mut first = true;
        let ctx = harness.ctx.clone();
        harness.state_mut().cut.worker = Some(Latest::new(
            move |request, token| {
                if first {
                    first = false;
                    entered.send(()).ok()?;
                    wait.recv().ok()?;
                }
                renderer.render(request, token)
            },
            move || ctx.request_repaint(),
        ));
        harness.state_mut().cut.requested = None;
        harness.state_mut().canvas.show(id, point - P2(6000.0, 4000.0), point + P2(6000.0, 4000.0));
        harness.step();
        enter.recv_timeout(Duration::from_secs(5)).unwrap();
        let at = harness.state().screen(point);
        harness.hover_at(at);
        harness.step();
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        assert!(harness.state().selection.contains(&picked), "picking must follow the reprojected old picture");
        assert!(Arc::ptr_eq(&old, harness.state().cut.image.as_ref().unwrap()), "the worker is still held");
        release.send(()).unwrap();
        settle(&mut harness, id);
        assert_ne!(harness.state().cut.shown.as_ref().unwrap().2, source);
        harness.state_mut().cut.suspend();
    }
}
