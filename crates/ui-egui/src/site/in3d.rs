//! The Site tools in the 3D view ([the site](../../../../docs/areas/site.md#the-site-tools-in-the-3d-view)): a sketch begun
//! there lies on a level plane at the ground's height, and the tools that take points of the ground (Ground Height,
//! Interpolate Point, Grade Between Points, Label Contours, By Points, Curb's edges) take the point of the model under
//! the cursor, as a plan takes the point clicked.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, TOL};
use bimcraft_core::walls::Plane;
use serde_json::json;

use crate::lang::{t, tf};
use crate::sketch::Of;
use crate::{BimApp, Sheet, Status, Tool};

impl BimApp {
    /// The level a Site tool begun now works on: the plan's on screen, or in the 3D view the lowest.
    pub(crate) fn site_level(&self) -> Option<Id> {
        self.plan_level().or_else(|| {
            let m = &self.session.model;
            (self.sheet == Sheet::View3D).then(|| m.levels().first().map(|(id, _)| *id)).flatten()
        })
    }

    /// How high the level plane of a site sketch begun in the 3D view lies: a level's elevation, or half way up the top
    /// of the toposolid it is drawn on, so what is clicked lands near what the picture shows under the cursor.
    fn site_sketch_height(&self, of: Of) -> f64 {
        let m = &self.session.model;
        match of {
            Of::PropertyLine(level) | Of::Toposolid(level) | Of::Hardscape(level) | Of::PlantingArea(level) | Of::Hedge(level) => {
                m.elevation(level)
            }
            Of::Subdivide(id) | Of::SplitToposolid(id) | Of::FloorOnGround(id) | Of::HardscapeCentreline(id) | Of::HardscapeArea(id) => {
                let Some(Element::Toposolid(ground)) = m.elements.get(id) else { return 0.0 };
                let top = bimcraft_core::site::topo::top(m, ground);
                let (lo, hi) = top
                    .iter()
                    .flat_map(|(ring, plane)| ring.iter().map(move |q| plane.at(*q)))
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
                if lo.is_finite() && hi.is_finite() { (lo + hi) / 2.0 } else { m.elevation(ground.level) }
            }
            _ => 0.0,
        }
    }

    /// A site sketch begun in the view on screen: in a plan as any sketch, in the 3D view on a level plane.
    pub(crate) fn start_site_sketch(&mut self, of: Of) {
        let z = self.site_sketch_height(of);
        self.start_sketch(of, Vec::new());
        if self.sheet == Sheet::View3D
            && let Some(sk) = &mut self.sketch
        {
            sk.surface = Some(Plane::flat(z));
        }
    }

    /// Whether the tool on takes its clicks in the 3D view as points of the ground.
    pub(crate) fn site_tool_3d(&self) -> bool {
        matches!(
            self.tool,
            Tool::GroundHeight
                | Tool::InterpolatePoint(..)
                | Tool::Grade(..)
                | Tool::LabelContours(..)
                | Tool::CurbEdges(_)
                | Tool::ToposolidPoints { .. }
        )
    }

    /// By Points: a click at plan point `p` on `level` adds a point at the Options Bar's elevation, or sets the height
    /// of the point already there.
    pub(crate) fn toposolid_point_click(&mut self, level: Id, p: P2) {
        let z = match self.toposolid_point_elevation(&self.session.model, level) {
            Ok(z) => z,
            Err(e) => {
                self.status = Status { text: e, error: true, folders: Vec::new() };
                return;
            }
        };
        let mut too_many = false;
        if let Tool::ToposolidPoints { points, undo } = &mut self.tool {
            *undo = false;
            if let Some(q) = points.iter_mut().find(|[x, y, _]| P2(*x, *y).dist(p) <= TOL) {
                q[2] = z;
            } else if points.len() >= bimcraft_core::model::MAX_POINTS {
                too_many = true;
            } else {
                points.push([p.0, p.1, z]);
            }
        }
        self.status = if too_many {
            let text = tf("A toposolid holds at most {} points", &[&bimcraft_core::model::MAX_POINTS.to_string()]);
            Status { text, error: true, folders: Vec::new() }
        } else {
            Status::default()
        };
    }

    /// A Site tool's click in the 3D view: `q` the plan point of what the picture shows under the cursor (of the lowest
    /// level's plane where it shows nothing), `reach` how many mm a few pixels are there.
    pub(crate) fn site_click_3d(&mut self, q: Option<P2>, reach: f64) {
        let Some(q) = q else {
            self.status = Status { text: t("Click on the ground, or on the model.").into(), error: true, folders: Vec::new() };
            return;
        };
        // To the millimetre, as a plan's click lands: no noise from the line of sight.
        let q = P2(q.0.round() + 0.0, q.1.round() + 0.0);
        match self.tool.clone() {
            Tool::GroundHeight => self.ground_height_click(q),
            Tool::InterpolatePoint(id, picked) => self.interpolate_click(id, picked, q),
            Tool::Grade(id, None) => self.tool = Tool::Grade(id, Some(q)),
            Tool::Grade(id, Some(a)) if a.dist(q) > TOL => self.grade_click(id, a, q),
            Tool::LabelContours(id, None) => self.tool = Tool::LabelContours(id, Some(q)),
            Tool::LabelContours(id, Some(a)) if a.dist(q) > TOL => {
                self.tool = Tool::LabelContours(id, None);
                self.run("label_contours", json!({"id": id, "from": [a.0, a.1], "to": [q.0, q.1]}));
            }
            Tool::CurbEdges(remove) => self.curb_edge_click(Some(q), reach, remove),
            Tool::ToposolidPoints { .. } => {
                if let Some(level) = self.site_level() {
                    self.toposolid_point_click(level, q);
                }
            }
            _ => {}
        }
    }

    /// The points a Site tool holds, to mark in the 3D view: each where the ground is, or at its own height.
    pub(crate) fn site_marks_3d(&self) -> Vec<[f64; 3]> {
        let m = &self.session.model;
        let on_ground = |points: &[P2]| -> Vec<[f64; 3]> {
            if points.is_empty() {
                return Vec::new();
            }
            let ground = bimcraft_core::site::ground::Ground::read(m, None);
            points.iter().map(|q| [q.0, q.1, ground.height(*q).unwrap_or(0.0)]).collect()
        };
        match &self.tool {
            Tool::ToposolidPoints { points, .. } => points.clone(),
            Tool::InterpolatePoint(_, picked) => on_ground(picked),
            Tool::Grade(_, Some(a)) | Tool::LabelContours(_, Some(a)) => on_ground(&[*a]),
            _ => Vec::new(),
        }
    }
}
