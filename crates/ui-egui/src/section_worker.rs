//! Section jobs retain geometry on the worker and publish picture/picking/overlay together.
use crate::view_worker::Cancel;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::render::{self, Rgb, View};
use bimcraft_core::view3d::{Image, MAX_SIDE};
use std::sync::{Arc, Mutex};

/// MAX_SIDE limits each tile, not the viewport. Keep the same total pixel
/// budget as large sheets, including on extreme zoom/DPI configurations.
pub(super) fn section_pixels(view: View, ppp: f64) -> View {
    let side = |v: u32| (f64::from(v) * ppp).round().max(1.0) as u32;
    let (width, height) = (side(view.width), side(view.height));
    if u64::from(width) * u64::from(height) <= render::MAX_PARTED {
        return View { scale: view.scale * ppp, width, height, ..view };
    }
    let area = f64::from(view.width.max(1)) * f64::from(view.height.max(1));
    let density = (render::MAX_PARTED as f64 / area).sqrt().min(render::MAX_PARTED as f64 / f64::from(view.width.max(view.height)));
    let fit = |v: u32| (f64::from(v) * density).floor().max(1.0) as u32;
    View { scale: view.scale * density, width: fit(view.width), height: fit(view.height), ..view }
}

#[derive(Clone)]
pub(super) struct Request {
    pub model: Arc<Model>,
    pub id: Id,
    pub view: Option<View>,
    pub size: [u32; 2],
    pub fit_height: u32,
    pub ppp: f64,
    pub tints: Vec<(Id, Rgb)>,
    /// The window's graphics card, where the picture is drawn on it: none, on the processor.
    pub card: Option<Device>,
}

/// A graphics card to draw on, which a worker thread may hold.
#[derive(Clone)]
pub(super) struct Device {
    pub device: eframe::egui_wgpu::wgpu::Device,
    pub queue: eframe::egui_wgpu::wgpu::Queue,
    pub loss: crate::gpu::DeviceLoss,
}

/// How many pixels a point a picture `width` by `height` points is drawn at on a screen of `ppp`: the screen's own, or as many
/// as keep its longer side within the largest picture. One for both ways and for the scale: cut short on one side alone, the
/// picture would be stretched over the view, off the lines drawn over it.
pub(crate) fn density(ppp: f64, width: f64, height: f64) -> f64 {
    ppp.min(f64::from(MAX_SIDE) / width.max(height).max(1.0))
}

impl Request {
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.model, &other.model)
            && self.id == other.id
            && self.view == other.view
            && self.size == other.size
            && self.fit_height == other.fit_height
            && self.ppp == other.ppp
            && self.tints == other.tints
            && self.card.is_some() == other.card.is_some()
    }
}

pub(super) struct Frame {
    pub request: Request,
    pub view: View,
    pub pixels: View,
    pub image: Option<Arc<Image>>,
    pub drawing: render::Drawing,
    pub picking: PickWork,
    pub rebuilt: bool,
    pub levels: std::collections::BTreeMap<Id, (f64, f64)>,
}

/// The displayed section may query the worker's prepared geometry. Release the shared
/// reference before editing it in place for a new model state.
#[derive(Clone, Default)]
pub(super) struct PickWork(Arc<Mutex<Option<Arc<render::SectionWork>>>>);

impl PickWork {
    pub fn get(&self) -> Option<Arc<render::SectionWork>> {
        self.0.lock().ok()?.clone()
    }

    fn set(&self, work: Option<Arc<render::SectionWork>>) {
        if let Ok(mut shared) = self.0.lock() {
            *shared = work;
        }
    }
}

type Base = (Id, View, View, render::SectionOverlay, Option<Arc<Image>>);

#[derive(Default)]
pub(super) struct Renderer {
    model: Option<Arc<Model>>,
    work: Option<Arc<render::SectionWork>>,
    picking: PickWork,
    base: Option<Base>,
    /// What the last picture was made of, for the same picture after an edit to be made from it.
    kept: Option<render::SectionKept>,
    /// The card the pictures are drawn on, of its own (the 3D view's is the window's), made the first time; and whether it
    /// failed, after which the processor draws them.
    gpu: Option<crate::gpu::Gpu>,
    card_failed: bool,
    /// What the card draws a section's pan and zoom from, made beside the view after the processor's first picture of a state.
    card: Option<Making>,
}

/// A section's [`render::SectionCard`] for a state of the model: being made on a thread of its own, or made.
struct Making {
    model: Arc<Model>,
    id: Id,
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<Option<render::SectionCard>>>,
    made: Option<Arc<render::SectionCard>>,
}

impl Making {
    /// Starts making section `id`'s card of `model` from `work`; none where no thread can be had.
    fn start(model: &Arc<Model>, work: &Arc<render::SectionWork>, id: Id) -> Option<Making> {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (m, w, s) = (Arc::clone(model), Arc::clone(work), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("bimcraft-section-card".into())
            .spawn(move || render::section_card_cancellable(&m, &w, id, &|| s.load(std::sync::atomic::Ordering::Relaxed)))
            .ok()?;
        Some(Making { model: Arc::clone(model), id, stop, thread: Some(thread), made: None })
    }

    fn is_of(&self, model: &Arc<Model>, id: Id) -> bool {
        Arc::ptr_eq(&self.model, model) && self.id == id
    }

    /// The card, waiting for it to be made; none while it is and `cancelled`, or where it couldn't be. Some(None): not made.
    fn wait(&mut self, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Option<Arc<render::SectionCard>>> {
        if let Some(thread) = &self.thread {
            while !thread.is_finished() {
                if cancelled() {
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            self.made = self.thread.take().and_then(|t| t.join().ok().flatten()).map(Arc::new);
        }
        Some(self.made.clone())
    }

    /// Stops making it and waits until its thread lets go of the work.
    fn stop(mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if let Some(making) = &self.card {
            making.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Section `id`'s picture through `pixels` drawn on `device`'s card (`gpu`, made on it the first time) from `card`, and read
/// back: the processor's picture, which picks, selects and is tinted as it does. None where the card can't, which the
/// processor then draws; Some(None) when cancelled.
fn on_card(
    (gpu, device): (&mut Option<crate::gpu::Gpu>, &Device),
    card: &render::SectionCard,
    m: &Model,
    (id, pixels): (Id, View),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Option<Image>> {
    if gpu.is_none() {
        *gpu = Some(crate::gpu::Gpu::from_device(device.device.clone(), device.queue.clone(), device.loss.clone()).ok()?);
    }
    let drawer = gpu.as_mut()?;
    let (cam, cut) = card.through(m, id, pixels)?;
    // A big mesh is drawn in parts, each call more of it, until the picture is the exact one.
    for _ in 0..100_000 {
        if cancelled() {
            return Some(None);
        }
        if drawer.draw_capped(&card.mesh, &cam, &[], render::PAPER, Some(cut), None).ok()? {
            let back = drawer.read_back().ok()?;
            return Some(Some(Image::from_card(back.width, back.height, back.rgba, &back.ids, &card.mesh, &card.faces)));
        }
    }
    None
}

impl Renderer {
    pub fn render(&mut self, request: Request, token: &Cancel) -> Option<Frame> {
        self.render_while(request, &|| token.cancelled())
    }

    /// One job, asking `cancelled` between its chunks. Stopped, it publishes nothing; what the renderer keeps of it is
    /// whole (each component's extrema, the snapshot's work), so the next request of the snapshot goes on from there.
    fn render_while(&mut self, request: Request, cancelled: &(dyn Fn() -> bool + Sync)) -> Option<Frame> {
        if cancelled() {
            return None;
        }
        let m = &request.model;
        if !self.model.as_ref().is_some_and(|old| Arc::ptr_eq(old, m)) {
            self.base = None;
            // The card of the snapshot before is of no use, and its thread lets go of the work, to bring it up to date.
            if let Some(making) = self.card.take() {
                making.stop();
            }
            self.picking.set(None);
            // The snapshot before's work brought up to date, where what changed tells what it reaches.
            let again = match (&self.model, self.work.as_mut().and_then(Arc::get_mut)) {
                (Some(before), Some(work)) => work.update_in_place(before, m, cancelled)?,
                _ => false,
            };
            if !again {
                // Old geometry let go before the new snapshot's whole work is made.
                self.work = None;
                self.model = None;
                self.work = Some(Arc::new(render::SectionWork::new_deferred_for_view_cancellable(m, request.id, cancelled)?));
            }
            self.model = Some(Arc::clone(m));
        }
        // Another view's phase, or one the edit changed, leaves out other elements: other geometry.
        if !self.work.as_ref().is_some_and(|w| w.serves(m, request.id)) {
            self.base = None;
            if let Some(making) = self.card.take() {
                making.stop();
            }
            self.picking.set(None);
            self.work = None;
            self.model = None;
            self.work = Some(Arc::new(render::SectionWork::new_deferred_for_view_cancellable(m, request.id, cancelled)?));
            self.model = Some(Arc::clone(m));
        }
        let work_arc = Arc::clone(self.work.as_ref()?);
        let work = &*work_arc;
        let view = match request.view {
            Some(view) => view,
            None => {
                let fit = render::section_fit_cancellable(m, work, request.id, request.size[0], request.fit_height, cancelled)?;
                View { width: request.size[0], height: request.size[1], ..fit }
            }
        };
        if cancelled() {
            return None;
        }
        let pixels = section_pixels(view, request.ppp);
        let rebuilt = !self.base.as_ref().is_some_and(|(id, old, p, ..)| *id == request.id && *old == view && *p == pixels);
        if rebuilt {
            self.base = None;
            // The drawing over the picture beside the picture, which uses the render threads.
            let device = request.card.as_ref().filter(|_| !self.card_failed);
            // A card holds the default mesh. The overlay and raster use the finer mesh together when curves need it.
            let default = device.is_some() && !render::section_needs_fine_cancellable(m, work, request.id, view, cancelled)?;
            let card = match (device.filter(|_| default), &mut self.card) {
                (Some(_), Some(making)) if making.is_of(m, request.id) => making.wait(cancelled)?,
                _ => None,
            };
            let mut kept = self.kept.take();
            let (gpu, card_failed) = (&mut self.gpu, &mut self.card_failed);
            let (overlay, picture) = std::thread::scope(|scope| {
                let overlay = scope.spawn(|| render::SectionOverlay::new_cancellable(m, work, request.id, view, cancelled));
                // On the card where it holds this state, else (or where it fails) on the processor, from the picture before.
                let drawn = match (device, &card) {
                    (Some(device), Some(card)) => {
                        match render::tiled_section(pixels, |tile| on_card((gpu, device), card, m, (request.id, tile), cancelled).flatten())
                        {
                            Some(image) => Some(Some((image, kept.take()))),
                            None if cancelled() => Some(None),
                            None => {
                                (*card_failed, *gpu) = (true, None);
                                None
                            }
                        }
                    }
                    _ => None,
                };
                let picture = match drawn {
                    Some(picture) => picture,
                    None if pixels.width.max(pixels.height) > MAX_SIDE => {
                        // A kept scene is tied to one camera. Share SectionWork across
                        // tiles instead, and never publish a partially rendered frame.
                        render::tiled_section(pixels, |tile| {
                            render::section_picture_of_cancellable(m, work, request.id, view, tile, &[], cancelled)
                        })
                        .map(|image| (image, None))
                    }
                    None => render::section_picture_kept_of_cancellable(m, work, (request.id, view, pixels), &[], kept, cancelled)
                        .map(|(image, kept)| (image, Some(kept))),
                };
                (overlay.join().ok().flatten(), picture)
            });
            let overlay = overlay?;
            let picture = picture.map(|(image, kept)| {
                if let Some(kept) = kept {
                    self.kept = Some(kept);
                }
                Arc::new(image)
            });
            if cancelled() {
                return None;
            }
            // The card's scene of this state and section made beside the view, for the next pan or zoom to be drawn from.
            if device.is_some() && !self.card_failed && !self.card.as_ref().is_some_and(|c| c.is_of(m, request.id)) {
                if let Some(old) = self.card.take() {
                    old.stop();
                }
                self.card = Making::start(m, &work_arc, request.id);
            }
            self.base = Some((request.id, view, pixels, overlay, picture));
        }
        let (_, _, _, overlay, picture) = self.base.as_mut()?;
        if let Some(image) = picture {
            Arc::make_mut(image).retint_section(&request.tints);
        }
        let drawing = overlay.draw_cancellable(m, picture.as_deref(), cancelled)?;
        self.picking.set(Some(work_arc));
        Some(Frame {
            request,
            view,
            pixels,
            image: picture.clone(),
            drawing,
            picking: self.picking.clone(),
            rebuilt,
            levels: overlay.levels().clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use serde_json::json;

    #[test]
    fn section_picture_matches_overlay_on_wide_and_tall_displays() {
        for (width, height, ppp) in [(5120, 2160, 1.0), (3101, 1237, 1.5), (1440, 3413, 1.5), (1920, 1080, 1.5)] {
            let view = View { width, height, scale: 0.25, cx: 1300.0, cy: -40.0, angle: 0.0 };
            let pixels = section_pixels(view, ppp);
            assert_eq!((pixels.cx, pixels.cy), (view.cx, view.cy));
            assert_eq!(pixels.width.max(pixels.height), (f64::from(width.max(height)) * ppp).round() as u32);
            assert_eq!(pixels.scale, view.scale * ppp);
            for (logical, physical) in [(width, pixels.width), (height, pixels.height)] {
                let projected = f64::from(logical) * pixels.scale / view.scale;
                assert!((projected - f64::from(physical)).abs() <= 0.5);
            }
        }
    }

    #[test]
    fn tiled_section_matches_a_single_camera_across_the_join() {
        let mut renderer = Renderer::default();
        let mut req = request();
        let view = View { width: 4608, height: 480, scale: 0.1, cx: 5000.0 - 17760.0, cy: 1500.0, angle: 0.0 };
        req.view = Some(view);
        let frame = renderer.render(req.clone(), &Cancel::default()).unwrap();
        let image = frame.image.unwrap();
        assert_eq!((image.width, image.height), (4608, 480));
        // The reference straddles the 4080 render seam and 4096 texture boundary.
        let crop = View { width: 320, cx: 5000.0, ..view };
        let reference = render::section_picture(&req.model, req.id, crop, &[]).unwrap();
        let mut owner = None;
        for y in 0..crop.height {
            let (a, b) = ((y * view.width + 3920) as usize * 4, (y * crop.width) as usize * 4);
            let len = crop.width as usize * 4;
            assert!(image.rgba[a..a + len] == reference.rgba[b..b + len], "row {y}");
            for x in 0..crop.width {
                let (x, y) = (f64::from(x), f64::from(y));
                let pick = image.pick(x + 3920.0, y);
                assert_eq!(pick, reference.pick(x, y));
                assert_eq!(image.face(x + 3920.0, y), reference.face(x, y));
                owner = owner.or(pick);
            }
        }
        req.tints = vec![(owner.expect("wall at seam"), Rgb(37, 99, 235))];
        let repainted = renderer.render(req.clone(), &Cancel::default()).unwrap();
        assert!(!repainted.rebuilt);
        let tinted = repainted.image.unwrap();
        assert!(tinted.rgba != image.rgba);
        let expected = render::section_picture(&req.model, req.id, view, &req.tints).unwrap();
        assert!(tinted.rgba == expected.rgba);
    }

    #[test]
    fn tiled_section_cancels_without_publishing_a_partial_image() {
        let req = request();
        let view = View { width: 300, height: 4300, scale: 0.1, cx: 5000.0, cy: 1500.0, angle: 0.0 };
        let mut calls = 0;
        let frame = render::tiled_section(view, |tile| {
            calls += 1;
            assert!(tile.width.max(tile.height) <= MAX_SIDE);
            if calls == 2 {
                return None;
            }
            render::section_picture(&req.model, req.id, tile, &[])
        });
        assert_eq!(calls, 2);
        assert!(frame.is_none());
    }

    #[test]
    fn tiled_pan_on_card_agrees_with_cpu() {
        let Some(device) = crate::gpu::headless_device() else {
            eprintln!("no graphics adapter here: skipping tiled GPU comparison");
            return;
        };
        let mut renderer = Renderer::default();
        let first = Request { card: Some(device), ..request() };
        renderer.render(first.clone(), &Cancel::default()).unwrap();
        let view = View { width: 4608, height: 480, scale: 0.1, cx: -12760.0, cy: 1500.0, angle: 0.0 };
        let next = Request { view: Some(view), ..first };
        let frame = renderer.render(next, &Cancel::default()).unwrap();
        assert!(renderer.card.as_ref().is_some_and(|c| c.made.is_some()) && !renderer.card_failed);
        let image = frame.image.unwrap();
        let reference = render::section_picture(&frame.request.model, frame.request.id, view, &[]).unwrap();
        assert_eq!((image.width, image.height), (view.width, view.height));
        let mut different = 0;
        for y in 0..480 {
            for x in 4000..4160 {
                let i = (y * 4608 + x) * 4;
                if (0..3).any(|ch| image.rgba[i + ch].abs_diff(reference.rgba[i + ch]) > 6) {
                    different += 1;
                }
            }
        }
        assert!(different * 200 <= 160 * 480, "{different} pixels differ across the seam");
    }

    fn request() -> Request {
        let mut s = Session::new();
        s.script(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#).unwrap();
        let id = s.execute("section", &json!({"start": [-1000,3000], "end": [9000,3000]})).unwrap()["id"].as_u64().unwrap();
        Request { model: s.model, id, view: None, size: [400, 300], fit_height: 280, ppp: 1.0, tints: Vec::new(), card: None }
    }

    /// A desk inside the walls and one past them: only the far one's exact points decide the frame.
    fn request_with_desks() -> Request {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
component {"family":"Desk","type":"1400 x 700","at":[4000,3000],"offset":300}
component {"family":"Desk","type":"1400 x 700","at":[30000,3000],"angle":37,"offset":300}"#,
        )
        .unwrap();
        let id = s.execute("section", &json!({"start": [-1000,-1000], "end": [9000,-1000]})).unwrap()["id"].as_u64().unwrap();
        Request { model: s.model, id, view: None, size: [400, 300], fit_height: 280, ppp: 1.0, tints: Vec::new(), card: None }
    }

    #[test]
    fn a_view_wider_than_the_largest_picture_keeps_its_picture_under_its_lines() {
        // 5112 x 1934 pixels at two a point, as wide a drawing area as an ultrawide screen gives.
        for (width, height) in [(2556, 967), (967, 2556), (1000, 700)] {
            let mut r = request();
            (r.size, r.fit_height, r.ppp) = ([width, height], height - 20, 2.0);
            let frame = Renderer::default().render_while(r, &|| false).unwrap();
            let (view, pixels) = (frame.view, frame.pixels);
            // The screen's own two pixels a point, past the largest single picture: a section is drawn in tiles.
            assert_eq!((pixels.width, pixels.height), (view.width * 2, view.height * 2));
            // Any point of the section is as far across the picture as it is across the view the picture fills.
            for at in [P2(0.0, 0.0), P2(1000.0, 3000.0), P2(9000.0, 500.0)] {
                let (on, off) = (view.px(at), pixels.px(at));
                let across = |v: f32, of: u32, by: u32| f64::from(v) / f64::from(of) * f64::from(by);
                let (x, y) = (across(off.0, pixels.width, view.width), across(off.1, pixels.height, view.height));
                assert!((x - f64::from(on.0)).abs() < 0.5 && (y - f64::from(on.1)).abs() < 0.5, "{at:?}: {on:?}, not {x}, {y}");
            }
        }
    }

    fn assert_fresh(frame: &Frame) {
        let request = &frame.request;
        let (m, id) = (&request.model, request.id);
        let fit = render::section_fit(m, id, request.size[0], request.fit_height);
        assert_eq!(frame.view, View { width: request.size[0], height: request.size[1], ..fit });
        let fresh = render::section_picture(m, id, frame.pixels, &[]).unwrap();
        let image = frame.image.as_ref().unwrap();
        assert_eq!(image.rgba, fresh.rgba);
        for y in 0..fresh.height {
            for x in 0..fresh.width {
                let (x, y) = (f64::from(x), f64::from(y));
                assert_eq!((image.pick(x, y), image.face(x, y)), (fresh.pick(x, y), fresh.face(x, y)));
            }
        }
        // The window's drawing: the section over its picture, but for its name, which the window letters itself.
        let overlay = render::SectionOverlay::new(m, &render::SectionWork::new(m), id, frame.view);
        assert_eq!(render::png(&frame.drawing).unwrap(), render::png(&overlay.draw(m, Some(&fresh))).unwrap());
        assert_eq!(&frame.levels, overlay.levels());
    }

    /// With a card, the first picture of a state is the processor's, and the card's scene is made beside it; a pan and a zoom
    /// are then drawn on the card, the processor's picture there but for a pixel in 200; after an edit the processor draws
    /// again, and the card's scene of the new state is made.
    #[test]
    fn a_pan_after_the_first_picture_is_drawn_on_the_card_as_the_processor_draws_it() {
        let Some(device) = crate::gpu::headless_device() else {
            eprintln!("no graphics adapter here: the card's pan is not compared");
            return;
        };
        let mut renderer = Renderer::default();
        let first = Request { card: Some(device), ..request_with_desks() };
        let frame = renderer.render(first.clone(), &Cancel::default()).unwrap();
        assert_fresh(&frame);
        assert!(renderer.card.as_ref().is_some_and(|c| c.is_of(&first.model, first.id)), "the card's scene is being made");
        let near = |frame: &Frame| {
            let fresh = render::section_picture(&frame.request.model, frame.request.id, frame.pixels, &[]).unwrap();
            let image = frame.image.as_ref().unwrap();
            let far =
                image.rgba.chunks(4).zip(fresh.rgba.chunks(4)).filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 6));
            let n = (image.width * image.height) as usize;
            assert!(far.count() * 200 <= n, "the card's picture is the processor's");
        };
        let view = View { scale: frame.view.scale * 2.0, cx: frame.view.cx + 1200.0, ..frame.view };
        let panned = renderer.render(Request { view: Some(view), ..first.clone() }, &Cancel::default()).unwrap();
        assert!(renderer.card.as_ref().is_some_and(|c| c.made.is_some()), "the pan is drawn from the card's scene");
        assert!(renderer.kept.is_some(), "the processor's picture is kept for an edit");
        near(&panned);
        // An edit: the processor's picture, and the new state's card being made.
        let mut s = bimcraft_core::engine::Session::new();
        s.model = Arc::clone(&first.model);
        s.execute("wall", &json!({"points": [[2000, 1000], [6000, 1000]]})).unwrap();
        let edited = Request { model: Arc::clone(&s.model), view: Some(view), ..first.clone() };
        let after = renderer.render(edited.clone(), &Cancel::default()).unwrap();
        assert_eq!(after.image.as_ref().unwrap().rgba, render::section_picture(&s.model, first.id, after.pixels, &[]).unwrap().rgba);
        assert!(renderer.card.as_ref().is_some_and(|c| c.is_of(&edited.model, first.id)));
        let zoomed =
            renderer.render(Request { view: Some(View { scale: view.scale * 1.5, ..view }), ..edited }, &Cancel::default()).unwrap();
        near(&zoomed);
    }

    #[test]
    fn the_worker_prepares_component_extrema_lazily_and_publishes_what_the_full_oracle_does() {
        let mut renderer = Renderer::default();
        let frame = renderer.render(request_with_desks(), &Cancel::default()).unwrap();
        assert_fresh(&frame);
        let stats = renderer.work.as_ref().unwrap().preparation_stats();
        assert_eq!((stats.deferred_components, stats.resolved_components), (2, 1), "the desk inside the walls stays deferred");
    }

    #[test]
    fn a_job_cancelled_part_way_publishes_nothing_and_the_next_finds_the_exact_frame() {
        let request = request_with_desks();
        let mut after = 0;
        loop {
            assert!(after < 100_000, "a frame must finish between its checkpoints");
            let calls = std::sync::atomic::AtomicUsize::new(0);
            let mut renderer = Renderer::default();
            let cancelled = || calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= after;
            let Some(frame) = renderer.render_while(request.clone(), &cancelled) else {
                // The renderer keeps only finished work: the same snapshot's next request is whole.
                assert_fresh(&renderer.render(request.clone(), &Cancel::default()).unwrap());
                // Sweeping every checkpoint would redraw the oracle thousands of times; these reach each stage.
                after = after * 2 + 1;
                continue;
            };
            assert_fresh(&frame);
            break;
        }
    }

    /// Two views of two phases one after the other, and the door taken down while one is on screen: each frame has the
    /// openings of its own phase.
    #[test]
    fn a_view_of_another_phase_and_an_edit_of_one_draw_their_own_openings() {
        let mut s = bimcraft_core::engine::Session::new();
        s.script(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#).unwrap();
        s.phase = Some("New Construction".into());
        let door = s.execute("door", &json!({"at": [2000, 0]})).unwrap()["id"].as_u64().unwrap();
        s.phase = None;
        let views = ["Existing", "New Construction"].map(|phase| {
            let v = s.execute("section", &json!({"start": [-500, -1500], "end": [8500, -1500]})).unwrap()["id"].as_u64().unwrap();
            s.execute("graphics", &json!({"view": v, "phase": phase})).unwrap();
            v
        });
        let ask = |s: &bimcraft_core::engine::Session, id| Request {
            model: Arc::clone(&s.model),
            id,
            view: None,
            size: [400, 300],
            fit_height: 280,
            ppp: 1.0,
            tints: Vec::new(),
            card: None,
        };
        let mut renderer = Renderer::default();
        let frames = views.map(|v| renderer.render(ask(&s, v), &Cancel::default()).unwrap());
        frames.iter().for_each(assert_fresh);
        assert_ne!(frames[0].image.as_ref().unwrap().rgba, frames[1].image.as_ref().unwrap().rgba);
        s.execute("modify", &json!({"id": door, "params": {"Phase Created": "Existing", "Phase Demolished": "New Construction"}})).unwrap();
        for v in [views[1], views[0]] {
            assert_fresh(&renderer.render(ask(&s, v), &Cancel::default()).unwrap());
        }
    }

    #[test]
    fn the_real_worker_replaces_a_lazy_job_and_publishes_only_the_latest_snapshot() {
        let (mut renderer, first) = (Renderer::default(), request_with_desks());
        let latest = crate::view_worker::Latest::new(move |request, token: &Cancel| renderer.render(request, token), || {});
        latest.request(first);
        latest.start().unwrap();
        let last = request_with_desks();
        latest.request(last.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        let frame = loop {
            latest.start().unwrap();
            if !latest.busy()
                && let Some(frame) = latest.take()
            {
                break frame;
            }
            assert!(std::time::Instant::now() < deadline, "the worker did not publish: {:?}", latest.take_error());
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        assert!(Arc::ptr_eq(&frame.request.model, &last.model), "a replaced job must not publish");
        assert_fresh(&frame);
    }

    #[test]
    fn a_worker_frame_matches_fresh_output_and_tints_keep_its_geometry() {
        let mut renderer = Renderer::default();
        let request = request();
        let frame = renderer.render(request.clone(), &Cancel::default()).unwrap();
        assert!(frame.rebuilt);
        let fresh = render::section_picture(&request.model, request.id, frame.pixels, &[]).unwrap();
        assert_eq!(frame.image.as_ref().unwrap().rgba, fresh.rgba);
        assert_eq!(
            render::png(&frame.drawing).unwrap(),
            render::png(
                &render::SectionOverlay::new(&request.model, &render::SectionWork::new(&request.model), request.id, frame.view)
                    .draw(&request.model, Some(&fresh))
            )
            .unwrap()
        );
        let mut tinted = request;
        tinted.view = Some(frame.view);
        tinted.tints = vec![(100004, Rgb(37, 99, 235))];
        let next = renderer.render(tinted.clone(), &Cancel::default()).unwrap();
        assert!(!next.rebuilt);
        // The previously published frame remains immutable while the worker repaints.
        assert_eq!(frame.image.as_ref().unwrap().rgba, fresh.rgba);
        let fresh = render::section_picture(&tinted.model, tinted.id, next.pixels, &tinted.tints).unwrap();
        assert_eq!(next.image.as_ref().unwrap().rgba, fresh.rgba);
        for y in 0..fresh.height {
            for x in 0..fresh.width {
                let (x, y) = (f64::from(x), f64::from(y));
                assert_eq!(next.image.as_ref().unwrap().pick(x, y), fresh.pick(x, y));
            }
        }
    }
}
