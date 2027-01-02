//! Resize a selected free revision region in the plan with handles on its footprint.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Id, MAX_COORD, Model};
use bimcraft_core::render::{Crop, Part, View};
use egui::{Painter, PointerButton, Pos2, Rect, Response, Stroke, StrokeKind, Vec2, vec2};
use serde_json::json;

use crate::canvas::{Shown, pos};
use crate::style::canvas_pal;
use crate::{BimApp, Sheet, Tool};

type Bounds = [[f64; 3]; 2];

const REACH: f32 = 8.0;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Min,
    Max,
}

/// Which X and Y faces move. An edge moves one, a corner moves both.
#[derive(Clone, Copy, PartialEq)]
struct Grip(Option<Side>, Option<Side>);

impl Grip {
    const CORNERS: [Self; 4] = {
        let lo = Some(Side::Min);
        let hi = Some(Side::Max);
        [Self(lo, lo), Self(hi, lo), Self(hi, hi), Self(lo, hi)]
    };
    const EDGES: [Self; 4] = {
        let lo = Some(Side::Min);
        let hi = Some(Side::Max);
        [Self(None, lo), Self(hi, None), Self(None, hi), Self(lo, None)]
    };

    fn at(self, [lo, hi]: Bounds) -> P2 {
        let coord = |axis: usize, side| match side {
            Some(Side::Min) => lo[axis],
            Some(Side::Max) => hi[axis],
            None => lo[axis].midpoint(hi[axis]),
        };
        P2(coord(0, self.0), coord(1, self.1))
    }

    fn corner(self) -> bool {
        self.0.is_some() && self.1.is_some()
    }

    fn resize(self, mut bounds: Bounds, to: P2) -> Option<Bounds> {
        if !to.0.is_finite() || !to.1.is_finite() {
            return None;
        }
        for (axis, (side, value)) in [self.0, self.1].into_iter().zip([to.0, to.1]).enumerate() {
            let [lo, hi] = bounds;
            let span = (hi[axis] - lo[axis]).min(1.0);
            match side {
                Some(Side::Min) => bounds[0][axis] = value.clamp(-MAX_COORD, hi[axis] - span),
                Some(Side::Max) => bounds[1][axis] = value.clamp(lo[axis] + span, MAX_COORD),
                None => {}
            }
        }
        Some(bounds)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PlanRegion {
    id: Id,
    key: Id,
    bounds: Bounds,
    crop: Option<Crop>,
}

impl PlanRegion {
    fn grips(self, view: &View, rect: Rect) -> impl Iterator<Item = (Grip, Pos2)> + '_ {
        Grip::CORNERS.into_iter().chain(Grip::EDGES).filter_map(move |grip| {
            let at = grip.at(self.bounds);
            let screen = pos(rect.min, view.px(at));
            (rect.contains(screen) && self.crop.is_none_or(|crop| crop.inside(at))).then_some((grip, screen))
        })
    }

    fn grip_at(self, view: &View, rect: Rect, at: Pos2) -> Option<(Grip, Pos2)> {
        self.grips(view, rect).filter(|(_, p)| p.distance(at) <= REACH).min_by(|(_, a), (_, b)| a.distance(at).total_cmp(&b.distance(at)))
    }

    pub(crate) fn hits_grip(self, view: &View, rect: Rect, at: Pos2) -> bool {
        self.grip_at(view, rect, at).is_some()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Drag {
    region: PlanRegion,
    grip: Grip,
    offset: Vec2,
}

impl Drag {
    fn resized(self, app: &BimApp, model: &Model, level: Id, view: &View, rect: Rect, at: Pos2) -> Option<Bounds> {
        let q = at + self.offset - rect.min;
        let to = app.snap_point_without(model, level, view, (q.x, q.y), &[], false, &[self.region.id]);
        self.grip.resize(self.region.bounds, to)
    }
}

impl BimApp {
    pub(crate) fn revision_region_gripped(&self, model: &Model, key: Id, drawing: &Shown) -> Option<PlanRegion> {
        let &[id] = self.selection.as_slice() else { return None };
        if self.passive || self.tool != Tool::Modify || self.sketch.is_some() || self.roof_edge_edit.is_some() || self.outline_pending {
            return None;
        }
        let cloud = model.project_cloud(id)?;
        let bounds = cloud.region?;
        if model.is_pinned(id)
            || model.revision(cloud.revision)?.1.issued
            || !drawing.owners.iter().zip(&drawing.parts).any(|(owner, part)| *owner == Some(id) && *part == Part::Revision)
        {
            return None;
        }
        let crop = match self.sheet {
            Sheet::Ceiling(_) => None,
            _ => Crop::of(model, key),
        };
        Some(PlanRegion { id, key, bounds, crop })
    }

    /// Returns true while a resize consumes a drag, including the frame that commits it.
    pub(crate) fn revision_region_grip_drag(
        &mut self,
        response: &Response,
        model: &Model,
        level: Id,
        view: &View,
        rect: Rect,
        region: Option<PlanRegion>,
    ) -> bool {
        if self.passive {
            return false;
        }
        let ctx = &response.ctx;
        let Some(region) = region else {
            self.revision_cloud_grip = None;
            return false;
        };
        if response.drag_started_by(PointerButton::Primary)
            && let Some(origin) = ctx.input(|i| i.pointer.press_origin())
            && let Some((grip, at)) = region.grip_at(view, rect, origin)
        {
            self.revision_cloud_grip = Some(Drag { region, grip, offset: at - origin });
        }
        let Some(drag) = self.revision_cloud_grip.take().filter(|drag| drag.region == region) else { return false };
        if response.drag_stopped_by(PointerButton::Primary) {
            if let Some(at) = ctx.input(|i| i.pointer.latest_pos().filter(|_| i.focused))
                && let Some(bounds) = drag.resized(self, model, level, view, rect, at)
                && bounds != region.bounds
            {
                self.run("revision_cloud", json!({"id": region.id, "region": bounds}));
            }
        } else if response.dragged_by(PointerButton::Primary) && ctx.input(|i| i.focused) {
            self.revision_cloud_grip = Some(drag);
        }
        true
    }

    pub(crate) fn revision_region_grip_overlay(
        &self,
        p: &Painter,
        model: &Model,
        level: Id,
        view: &View,
        rect: Rect,
        mut region: PlanRegion,
    ) {
        let live = self.revision_cloud_grip.filter(|drag| drag.region == region);
        let pointer = p.ctx().input(|i| i.pointer.hover_pos());
        if let Some(drag) = live
            && let Some(at) = p.ctx().input(|i| i.pointer.latest_pos())
            && let Some(bounds) = drag.resized(self, model, level, view, rect, at)
        {
            region.bounds = bounds;
        }
        let accent = canvas_pal().accent;
        let corners = Grip::CORNERS.map(|grip| grip.at(region.bounds));
        for (a, b) in bimcraft_core::geom::ring_edges(&corners) {
            if let Some((a, b)) = region.crop.map_or(Some((a, b)), |crop| crop.clip(a, b)) {
                p.line_segment([pos(rect.min, view.px(a)), pos(rect.min, view.px(b))], Stroke::new(1.0, accent));
            }
        }
        let hot = pointer.and_then(|at| region.grip_at(view, rect, at)).map(|(grip, _)| grip);
        for (grip, at) in region.grips(view, rect) {
            let color = if hot == Some(grip) { canvas_pal().hover } else { accent };
            let fill = if live.is_some_and(|drag| drag.grip == grip) { color } else { canvas_pal().surface };
            let stroke = Stroke::new(1.5, color);
            if grip.corner() {
                let square = Rect::from_center_size(at, vec2(9.0, 9.0));
                p.rect_filled(square, 1.0, fill);
                p.rect_stroke(square, 1.0, stroke, StrokeKind::Middle);
            } else {
                p.circle_filled(at, 4.5, fill);
                p.circle_stroke(at, 4.5, stroke);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::engine::Session;
    use bimcraft_core::render::{self, Prim};

    use crate::canvas::{PICK, PlanCache, revision_clouds_first};

    #[test]
    fn plan_grips_resize_only_the_faces_they_hold_and_preserve_height() {
        use Side::{Max, Min};
        let region = [[0.0, 0.0, 200.0], [4000.0, 3000.0, 3400.0]];
        let edge = Grip(Some(Max), None);
        assert_eq!(edge.resize(region, P2(5800.0, 5400.0)), Some([[0.0, 0.0, 200.0], [5800.0, 3000.0, 3400.0]]));
        let corner = Grip(Some(Min), Some(Max));
        assert_eq!(corner.resize(region, P2(-100.0, 8000.0)), Some([[-100.0, 0.0, 200.0], [4000.0, 8000.0, 3400.0]]));
        assert_eq!(corner.resize(region, P2(5000.0, -100.0)), Some([[3999.0, 0.0, 200.0], [4000.0, 1.0, 3400.0]]));
    }

    #[test]
    fn a_cached_plan_picks_a_linked_cloud_under_its_own_id() {
        let mut session = Session::new();
        let wall = session.execute("wall", &json!({"points":[[0,0],[6000,0]]})).unwrap()["ids"][0].as_u64().unwrap();
        let level = session.model.view_named("Level 1").unwrap();
        let view = render::plan_fit(&session.model, level, 600, 400, false);
        let mut cache = PlanCache::default();
        let _ = cache.drawing(&session.model, level, view, false);
        let revision = session.execute("revision", &json!({"description":"Wall"})).unwrap()["id"].as_u64().unwrap();
        let cloud = session.execute("revision_cloud", &json!({"revision":revision,"hosts":[wall]})).unwrap()["id"].as_u64().unwrap();
        assert_ne!(cloud, wall);
        let drawing = Shown::new(cache.drawing(&session.model, level, view, false), view, Pos2::ZERO);
        let at = drawing
            .prims
            .iter()
            .zip(&drawing.owners)
            .zip(&drawing.parts)
            .find_map(|((prim, owner), part)| match prim {
                Prim::Line { pts, .. } if *owner == Some(cloud) && *part == Part::Revision && pts.len() > 10 => pts.first().copied(),
                _ => None,
            })
            .expect("outline owned by the cloud");
        let mut candidates = drawing.pick_all(at, PICK);
        revision_clouds_first(&session.model, &mut candidates);
        assert_eq!(candidates.first(), Some(&cloud));
        assert!(!drawing.pick_all(view.px(P2(3000.0, 0.0)), PICK).contains(&cloud), "the host interior does not pick the cloud");
    }
}
