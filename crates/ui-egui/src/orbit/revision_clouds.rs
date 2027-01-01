//! Element-linked revision clouds in the project 3D viewport.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Duration;

use bimcraft_core::geom::P2;
use bimcraft_core::graphics::{Look, scale_of};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::render::{Drawing, Rgb, View, clip_revision_region, element_cloud_overlay};
use bimcraft_core::revisions::Show;
use bimcraft_core::view3d::{Camera, Caps, P3, Scene, box_edges, scan_detail};
use egui::{Pos2, Stroke};

use super::{Orbit, Picker, on_screen};
use crate::canvas::{self, PICK, Place};
use crate::gpu::{Card, owner_bounds};
use crate::style::canvas_pal;
use crate::view_worker::{Cancel, Latest};

type Bounds = BTreeMap<Id, (P2, P2)>;

const SETTLE: f64 = 0.1;

#[derive(Default)]
pub(super) struct Clouds {
    model: Weak<Model>,
    view: Guid,
    ids: HashSet<Id>,
    moving_ids: HashSet<Id>,
    regions: BTreeMap<Id, ([P3; 2], Show)>,
    still: Option<(Camera, f64)>,
    picture: Option<Picture>,
    overlay: Option<Overlay>,
}

impl Clouds {
    pub(super) fn watch(&mut self, model: &Arc<Model>, view: Guid, look: &Look) {
        if self.model.as_ptr() == Arc::as_ptr(model) && self.view == view {
            return;
        }
        self.model = Arc::downgrade(model);
        self.view = view;
        self.ids.clear();
        self.moving_ids.clear();
        self.regions.clear();
        for (id, cloud, _, show) in model.project_clouds_in(view).filter(|(id, _, _, _)| look.shows(*id)) {
            if let Some(region) = cloud.region {
                self.regions.insert(id, (region, show));
            } else {
                for id in cloud.hosts.iter().filter_map(|g| model.elements.id(*g)).filter(|id| look.shows(*id)) {
                    self.ids.insert(id);
                    if show == Show::CloudAndTag {
                        self.moving_ids.insert(id);
                    }
                }
            }
        }
        self.picture = None;
        self.overlay = None;
    }

    pub(super) fn moving_ids(&self) -> &HashSet<Id> {
        &self.moving_ids
    }

    pub(super) fn busy(&self) -> bool {
        matches!(&self.overlay, Some(Overlay::Card(_) | Overlay::Worker(_)))
    }

    /// Camera movement shows the renderer's existing tints. Let the picture rest long enough to finish the gesture.
    pub(super) fn moving(&mut self, ctx: &egui::Context, cam: Camera, moving: bool) -> bool {
        if self.ids.is_empty() && self.regions.is_empty() {
            self.still = None;
            return false;
        }
        let now = ctx.input(|i| i.time);
        if moving || self.still.is_some_and(|(last, _)| last != cam) {
            self.still = Some((cam, now));
        }
        let (_, since) = *self.still.get_or_insert((cam, now - SETTLE));
        let until = (SETTLE - (now - since)).max(0.0);
        if moving || until > 1e-6 {
            self.picture = None;
            self.overlay = None;
            ctx.request_repaint_after(Duration::from_secs_f64(until.max(0.016)));
            return true;
        }
        false
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Picture {
    cam: Camera,
    cut: Option<(P3, P3)>,
    caps: Option<usize>,
    scene: u64,
    nodes: Option<(bool, u64)>,
    card: bool,
    ppp: f32,
}

enum Overlay {
    Card(owner_bounds::Read),
    Worker(Latest<Job, Bounds>),
    Ready(Box<Drawing>),
}

struct Job {
    model: Arc<Model>,
    base: Option<Arc<Model>>,
    scene: Arc<Scene>,
    view: Option<Id>,
    ids: HashSet<Id>,
    cam: Camera,
    cut: Option<(P3, P3)>,
    caps: Option<Arc<Caps>>,
    detail_most: usize,
    tints: Vec<(Id, Rgb)>,
}

/// A wireframe or a line-only owner uses the processor's picture, whose line passes also record ownership.
fn raster(job: Job, cancel: &Cancel) -> Option<Bounds> {
    let cancelled = || cancel.cancelled();
    let updated = match job.base.as_ref() {
        Some(base) => Some(job.scene.update_for_view_cancellable(base, &job.model, job.view, &cancelled)?),
        None => None,
    };
    let scene = updated.as_ref().unwrap_or(&job.scene);
    let look = Look::of_3d_view(&job.model, job.view).with_section_box(job.cut);
    let detail = scan_detail(&job.model, &job.cam, &look, job.detail_most, false);
    let mut image = scene.render_detailed_cancellable(&job.cam, &job.tints, &look, &detail, &cancelled);
    if cancelled() {
        return None;
    }
    if let Some(caps) = job.caps.as_deref() {
        image.capped(&job.cam, caps, &job.tints, &look);
    }
    (!cancelled()).then(|| image.visible_bounds(&job.ids))
}

impl Orbit {
    fn revision_picture(&self, model: &Arc<Model>, (cam, cut): (Camera, Option<(P3, P3)>)) -> Option<Picture> {
        let shown = self.shown.as_ref().filter(|s| Arc::ptr_eq(&s.0, model) && s.1 == cam && s.7.is_full())?;
        Some(Picture {
            cam,
            cut,
            caps: shown.6.as_ref().map(|c| Arc::as_ptr(c) as usize),
            scene: self.scene_generation,
            nodes: self.painted_nodes,
            card: self.on_card,
            ppp: self.ppp,
        })
    }

    fn revision_place(&self) -> Place {
        Place { k: self.ppp.recip(), ..Place::at(self.rect.min) }
    }

    /// Hit the settled overlay in drawing pixels, or a displayed edge of a selected region.
    pub(super) fn revision_cloud_at(&self, model: &Arc<Model>, frame: (Camera, Option<(P3, P3)>), at: Pos2, selected: &[Id]) -> Option<Id> {
        if !self.rect.contains(at) {
            return None;
        }
        let picture = self.revision_picture(model, frame)?;
        let state = &self.revision_clouds;
        let cloud = match &state.overlay {
            Some(Overlay::Ready(d)) if state.picture == Some(picture) => pick_overlay(d, self.revision_place(), at),
            _ => None,
        };
        cloud.or_else(|| {
            self.revision_region_edges(frame, selected, false)
                .filter_map(|(id, [a, b])| {
                    let distance = crate::sketch3d::to_segment(at, a, b);
                    (distance <= PICK).then_some((id, distance))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id)
        })
    }

    fn revision_region_edges<'a>(
        &'a self,
        (cam, cut): (Camera, Option<(P3, P3)>),
        selected: &'a [Id],
        moving: bool,
    ) -> impl Iterator<Item = (Id, [Pos2; 2])> + 'a {
        self.revision_clouds.regions.iter().flat_map(move |(&id, &(region, show))| {
            let visible = show == Show::CloudAndTag && (moving || selected.contains(&id));
            let region = visible.then(|| clip_revision_region(region, cut)).flatten();
            region.into_iter().flat_map(move |[lo, hi]| {
                box_edges((lo, hi)).into_iter().filter_map(move |[a, b]| {
                    let screen = cam.in_front(a, b)?.map(|p| on_screen(&cam, self.rect, self.ppp, p));
                    screen.iter().all(|p| p.is_finite()).then_some((id, screen))
                })
            })
        })
    }

    pub(super) fn paint_revision_regions(
        &self,
        p: &egui::Painter,
        frame: (Camera, Option<(P3, P3)>),
        selected: &[Id],
        hovered: Option<Id>,
        moving: bool,
    ) {
        for (id, edge) in self.revision_region_edges(frame, selected, moving) {
            let color = if hovered == Some(id) { canvas_pal().hover } else { canvas::color(Rgb(189, 40, 49)) };
            p.line_segment(edge, Stroke::new(1.0, color));
        }
    }

    /// Read the exact ownership picture once per settled camera and geometry. Reuse the bounds when only the tints change.
    pub(super) fn paint_revision_clouds(
        &mut self,
        p: &egui::Painter,
        card: &mut Card,
        model: &Arc<Model>,
        frame: (Camera, Option<(P3, P3)>),
        (selected, hovered): (&[Id], Option<Id>),
        thin: bool,
    ) {
        if self.revision_clouds.ids.is_empty() && self.revision_clouds.regions.is_empty() {
            return;
        }
        let Some(picture) = self.revision_picture(model, frame) else { return };
        let Some(shown) = self.shown.as_ref() else { return };
        let (cam, cut) = frame;
        if self.revision_clouds.picture != Some(picture) {
            self.revision_clouds.picture = Some(picture);
            self.revision_clouds.overlay = None;
        }
        let key = self.revision_clouds.view;
        let drawing = |bounds| {
            // Screen annotation uses a fixed paper size in points through the orbit and zoom.
            let scale = 4.0 * f64::from(picture.ppp) / scale_of(model, key);
            let view = View { width: cam.width, height: cam.height, scale, cx: 0.0, cy: 0.0, angle: 0.0 };
            Overlay::Ready(Box::new(element_cloud_overlay(model, key, view, &bounds, &cam, cut)))
        };
        let ctx = p.ctx();
        let pending = self.revision_clouds.overlay.take();
        let was_ready = matches!(&pending, Some(Overlay::Ready(_)));
        let worker = || {
            let (_, scene) = self.scene.as_ref()?;
            let wake = ctx.clone();
            let worker = Latest::new(raster, move || wake.request_repaint());
            worker.request(Job {
                model: Arc::clone(model),
                base: self.base.as_ref().map(|(m, _)| Arc::clone(m)),
                scene: Arc::clone(scene),
                ids: self.revision_clouds.ids.clone(),
                view: self.view,
                cam,
                cut,
                caps: shown.6.clone(),
                detail_most: self.nodes_most(self.on_card),
                tints: shown.2.clone(),
            });
            let _ = worker.start();
            Some(Overlay::Worker(worker))
        };
        let ids = &self.revision_clouds.ids;
        let overlay = match pending {
            Some(Overlay::Ready(d)) => Some(Overlay::Ready(d)),
            Some(Overlay::Card(read)) => match card.gpu.as_ref().map(|gpu| read.poll(gpu)) {
                Some(Ok(Some(bounds))) => Some(drawing(bounds)),
                Some(Ok(None)) => Some(Overlay::Card(read)),
                _ => worker(),
            },
            Some(Overlay::Worker(pending)) => {
                if let Some(bounds) = pending.take() {
                    Some(drawing(bounds))
                } else if pending.take_error().is_some() || pending.start().is_err() {
                    Some(drawing(BTreeMap::new()))
                } else {
                    Some(Overlay::Worker(pending))
                }
            }
            None if ids.is_empty() => Some(drawing(BTreeMap::new())),
            None => match self.picker.as_ref() {
                Some(Picker::Image(i)) => Some(drawing(i.visible_bounds(ids))),
                Some(Picker::Mesh(m, ..)) if m.bounds_need_image(ids) => worker(),
                Some(Picker::Patched(p, ..)) if p.base.bounds_need_image(ids) || p.patch.bounds_need_image(ids) => worker(),
                _ => match card.gpu.as_mut().map(|gpu| gpu.visible_owner_bounds(ctx, ids)) {
                    Some(Ok(Some(read))) => Some(Overlay::Card(read)),
                    Some(Ok(None)) => Some(drawing(BTreeMap::new())),
                    _ => worker(),
                },
            },
        };
        self.revision_clouds.overlay = overlay;
        if let Some(Overlay::Ready(d)) = &self.revision_clouds.overlay {
            canvas::paint(p, self.revision_place(), d, selected, hovered, thin, &[]);
            if !was_ready && !d.prims.is_empty() {
                ctx.request_repaint();
            }
        } else if self.revision_clouds.busy() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

fn pick_overlay(d: &Drawing, place: Place, at: Pos2) -> Option<Id> {
    let at = (at - place.origin) / place.k;
    d.pick_all_kept((at.x, at.y), PICK / place.k).first().copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;
    use bimcraft_core::render::{PAPER, Part, Prim};
    use serde_json::json;

    fn wall_in_3d() -> (Session, Id, Id) {
        let mut session = Session::new();
        let host = session.execute("wall", &json!({"points":[[0,0],[6000,0]]})).unwrap()["ids"][0].as_u64().unwrap();
        session.execute("graphics", &json!({"view":"{3D}","hide":["level"]})).unwrap();
        let view = session.model.default_3d().unwrap();
        (session, host, view)
    }

    #[test]
    fn tag_only_cloud_hosts_are_available_for_the_settled_overlay_without_motion_tints() {
        let (mut session, host, view) = wall_in_3d();
        let revision = session.execute("revision", &json!({"description":"Wall"})).unwrap()["id"].as_u64().unwrap();
        session.execute("element_revision", &json!({"revision":revision,"id":host,"show":"tag"})).unwrap();
        let model = &session.model;
        let mut state = Clouds::default();
        state.watch(model, model.guid(view), &Look::of_3d_view(model, Some(view)));
        assert_eq!(state.ids, HashSet::from([host]));
        assert!(state.moving_ids().is_empty());
    }

    #[test]
    fn a_shared_host_is_tinted_while_any_visible_revision_shows_its_cloud() {
        let (mut session, host, view) = wall_in_3d();
        let outline = session.execute("revision", &json!({"description":"Geometry"})).unwrap()["id"].as_u64().unwrap();
        let tag = session.execute("revision", &json!({"description":"Finish","show":"tag"})).unwrap()["id"].as_u64().unwrap();
        for revision in [outline, tag] {
            session.execute("element_revision", &json!({"revision":revision,"id":host})).unwrap();
        }
        let mut state = Clouds::default();
        let key = session.model.guid(view);
        state.watch(&session.model, key, &Look::of_3d_view(&session.model, Some(view)));
        assert_eq!(state.ids, HashSet::from([host]));
        assert_eq!(state.moving_ids(), &HashSet::from([host]));

        session.execute("revision", &json!({"id":outline,"show":"tag"})).unwrap();
        state.watch(&session.model, key, &Look::of_3d_view(&session.model, Some(view)));
        assert_eq!(state.ids, HashSet::from([host]));
        assert!(state.moving_ids().is_empty());
    }

    #[test]
    fn overlay_picks_the_outline_and_tag_at_any_pixel_density() {
        let origin = egui::pos2(32.0, 40.0);
        for ppp in [1.0, 1.5, 2.0] {
            let mut d = Drawing::new(View { width: 400, height: 300, scale: 1.0, cx: 0.0, cy: 0.0, angle: 0.0 });
            let pixels = |pts: &[(f32, f32)]| pts.iter().map(|&(x, y)| (x * ppp, y * ppp)).collect();
            d.prims.push(Prim::Line {
                pts: pixels(&[(20.0, 20.0), (70.0, 20.0), (70.0, 70.0), (20.0, 70.0)]),
                width: ppp,
                color: Rgb(189, 40, 49),
                dash: None,
                closed: true,
            });
            d.prims.push(Prim::Fill { rings: vec![pixels(&[(110.0, 20.0), (130.0, 70.0), (90.0, 70.0)])], color: PAPER });
            d.owners = vec![Some(21), Some(41)];
            d.parts = vec![Part::Revision; 2];
            let place = Place { k: ppp.recip(), ..Place::at(origin) };
            let hit = |x, y| pick_overlay(&d, place, origin + egui::vec2(x, y));
            assert_eq!(hit(15.0, 45.0), Some(21));
            assert_eq!(hit(12.0, 45.0), None);
            assert_eq!(hit(40.0, 45.0), None, "no fill inside the cloud");
            assert_eq!(hit(109.0, 54.0), Some(41));
            assert_eq!(hit(94.0, 20.0), None, "outside the triangle but inside its bounds");
        }
    }

    #[test]
    fn orbit_uses_tints_until_the_camera_is_still_and_resets_the_delay_for_a_new_motion() {
        let ctx = egui::Context::default();
        let mut state = Clouds::default();
        let cam = Camera::parallel_at([0.0, -1000.0, 1000.0], [0.0; 3], 1.0, 500, 300);
        let turned = Camera::parallel_at([1000.0, -1000.0, 1000.0], [0.0; 3], 1.0, 500, 300);
        assert!(!state.moving(&ctx, cam, true), "no marked elements");
        state.ids.insert(1);
        assert!(!state.moving(&ctx, cam, false));
        assert!(state.moving(&ctx, cam, true));
        ctx.input_mut(|i| i.time += SETTLE * 0.6);
        assert!(state.moving(&ctx, turned, false));
        ctx.input_mut(|i| i.time += SETTLE * 0.6);
        assert!(state.moving(&ctx, turned, false));
        ctx.input_mut(|i| i.time += SETTLE * 0.5);
        assert!(!state.moving(&ctx, turned, false));
    }
}
