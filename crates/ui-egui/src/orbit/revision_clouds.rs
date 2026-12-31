//! Element-linked revision clouds in the project 3D viewport.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Weak};
use std::time::Duration;

use bimcraft_core::geom::P2;
use bimcraft_core::graphics::{Look, scale_of};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Id, Model};
use bimcraft_core::render::{Drawing, Rgb, View, element_cloud_overlay};
use bimcraft_core::view3d::{Camera, Caps, P3, Scene, scan_detail};

use super::{Orbit, Picker};
use crate::canvas::{self, Place};
use crate::gpu::{Card, owner_bounds};
use crate::view_worker::{Cancel, Latest};

type Bounds = BTreeMap<Id, (P2, P2)>;

const SETTLE: f64 = 0.1;

#[derive(Default)]
pub(super) struct Clouds {
    model: Weak<Model>,
    view: Guid,
    ids: HashSet<Id>,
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
        self.ids = model.element_clouds_in(view).map(|(id, _, _)| id).filter(|id| look.shows(*id)).collect();
        self.picture = None;
        self.overlay = None;
    }

    pub(super) fn ids(&self) -> &HashSet<Id> {
        &self.ids
    }

    pub(super) fn busy(&self) -> bool {
        matches!(&self.overlay, Some(Overlay::Card(_) | Overlay::Worker(_)))
    }

    /// Camera movement shows the renderer's existing tints. Let the picture rest long enough to finish the gesture.
    pub(super) fn moving(&mut self, ctx: &egui::Context, cam: Camera, moving: bool) -> bool {
        if self.ids.is_empty() {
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
    /// Read the exact ownership picture once per settled camera and geometry. Reuse the bounds when only the tints change.
    pub(super) fn paint_revision_clouds(
        &mut self,
        p: &egui::Painter,
        card: &mut Card,
        model: &Arc<Model>,
        cam: Camera,
        cut: Option<(P3, P3)>,
        thin: bool,
    ) {
        if self.revision_clouds.ids.is_empty() {
            return;
        }
        let Some(shown) = self.shown.as_ref().filter(|s| Arc::ptr_eq(&s.0, model) && s.1 == cam && s.7.is_full()) else { return };
        let picture = Picture {
            cam,
            cut,
            caps: shown.6.as_ref().map(|c| Arc::as_ptr(c) as usize),
            scene: self.scene_generation,
            nodes: self.painted_nodes,
            card: self.on_card,
            ppp: self.ppp,
        };
        if self.revision_clouds.picture != Some(picture) {
            self.revision_clouds.picture = Some(picture);
            self.revision_clouds.overlay = None;
        }
        let key = self.revision_clouds.view;
        let drawing = |bounds| {
            // Screen annotation uses a fixed paper size in points through the orbit and zoom.
            let scale = 4.0 * f64::from(picture.ppp) / scale_of(model, key);
            let view = View { width: cam.width, height: cam.height, scale, cx: 0.0, cy: 0.0, angle: 0.0 };
            Overlay::Ready(Box::new(element_cloud_overlay(model, key, view, &bounds)))
        };
        let ctx = p.ctx();
        let pending = self.revision_clouds.overlay.take();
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
            let at = Place { k: self.ppp.recip(), ..Place::at(self.rect.min) };
            canvas::paint(p, at, d, &[], None, thin, &[]);
        } else if self.revision_clouds.busy() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
