//! The starting view, as Revit's: the Project Browser's Make Starting View (`browser.rs`) runs `starting_view` with the view
//! right-clicked and where it was last shown, and a project opens on it (`BimApp::new`) framed as it was then. The model holds
//! it (`bimcraft_core::starting_view`); the window only reads its views' cameras and sets them.

use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::starting_view::Open;
use bimcraft_core::view3d::Camera;
use serde_json::{Value, json};

use crate::browser::Pick;
use crate::lang::t;
use crate::{BimApp, Sheet, Status};

/// Whether `id` (the default 3D view when none) is a camera view, whose own eye and target stand it: no orbit camera is
/// kept or sent for it.
fn is_camera_view(model: &Model, id: Option<Id>) -> bool {
    let view = id.or_else(|| model.default_3d());
    matches!(view.and_then(|view| model.elements.get(view)), Some(Element::View3D(v)) if v.camera.is_some())
}

/// The `starting_view` command's params for a drawn view of `kind` whose framing is kept for `id`, if it has been shown.
fn drawn_params(canvas: &crate::canvas::Canvas, kind: &str, id: Id) -> Value {
    let mut params = json!({"kind": kind, "view": id});
    if let Some(v) = canvas.view(id) {
        params["at"] = json!({"x": v.cx, "y": v.cy, "scale": v.scale});
    }
    params
}

/// Whether view `id` is a drafting view, which has a tab of its own.
fn model_drafts(m: &bimcraft_core::model::Model, id: bimcraft_core::model::Id) -> bool {
    matches!(m.elements.get(id), Some(bimcraft_core::model::Element::DraftingView(_)))
}

impl BimApp {
    /// Make Starting View on `pick`: `starting_view` with the view and, where it has been shown, its framing (a drawn view's
    /// middle and zoom, as the canvas keeps it) or camera (the 3D view's, while it is the 3D tab's view). A family document's
    /// view is none of the project's: nothing is run. Says so in the status line, or why it was refused.
    pub(crate) fn make_starting_view(&mut self, pick: Pick) {
        let pick = match pick {
            Pick::View(Sheet::Family(..)) => return,
            Pick::View(Sheet::View3D) => Pick::View3D(self.active_3d),
            pick => pick,
        };
        let params = match pick {
            Pick::View(Sheet::Plan(id)) => drawn_params(&self.canvas, "plan", id),
            Pick::View(Sheet::Ceiling(id)) => drawn_params(&self.canvas, "ceiling", id),
            Pick::View(Sheet::Section(id) | Sheet::Drafting(id)) => drawn_params(&self.canvas, "section", id),
            Pick::View(Sheet::Paper(id)) => drawn_params(&self.canvas, "sheet", id),
            Pick::View(Sheet::Table(id)) => drawn_params(&self.canvas, "table", id),
            Pick::View(Sheet::Schedule(cat)) => json!({"kind": "schedule", "category": cat}),
            Pick::View(Sheet::Family(..) | Sheet::View3D) => return,
            Pick::View3D(id) => {
                let mut params = json!({"kind": "3d"});
                if let Some(id) = id {
                    params["view"] = json!(id);
                }
                if self.active_3d == id
                    && !is_camera_view(&self.session.model, id)
                    && let Some(cam) = self.orbit.camera
                {
                    params["camera"] = json!({
                        "azimuth": cam.azimuth,
                        "elevation": cam.elevation,
                        "scale": cam.scale,
                        "target": cam.target,
                    });
                }
                params
            }
        };
        if self.run("starting_view", params).is_some() {
            self.status =
                Status { text: t("The project now opens on this view, framed as it is.").into(), error: false, folders: Vec::new() };
        }
    }

    /// The window on the project's starting view, if it has one that is still there: its view the one tab, active and in
    /// front, framed as it was made the starting view. A starting view whose view is gone leaves the window as it was.
    pub(crate) fn apply_starting_view(&mut self) {
        let (open, at, camera) = {
            let model = &self.session.model;
            let Some(start) = model.starting_view.as_ref() else {
                return;
            };
            let Some(open) = start.resolve(model) else {
                return;
            };
            (open, start.at, start.camera)
        };
        let (sheet, view_id) = match open {
            Open::Plan(id) => (Sheet::Plan(id), Some(id)),
            Open::Ceiling(id) => (Sheet::Ceiling(id), Some(id)),
            Open::Section(id) if model_drafts(&self.session.model, id) => (Sheet::Drafting(id), Some(id)),
            Open::Section(id) => (Sheet::Section(id), Some(id)),
            Open::Sheet(id) => (Sheet::Paper(id), Some(id)),
            Open::Table(id) => (Sheet::Table(id), Some(id)),
            Open::Schedule(category) => (Sheet::Schedule(category), None),
            Open::View3D(id) => {
                self.active_3d = id;
                (Sheet::View3D, None)
            }
        };
        self.views = vec![sheet];
        self.through = None;
        self.sheet = sheet;
        self.front = sheet;
        if let (Some(f), Some(id)) = (at, view_id) {
            self.canvas.set_view(id, f.x, f.y, f.scale);
        }
        if let (Some(o), Open::View3D(id)) = (camera, open)
            && !is_camera_view(&self.session.model, id)
        {
            self.orbit.camera = Some(Camera {
                azimuth: o.azimuth,
                elevation: o.elevation,
                scale: o.scale,
                target: o.target,
                width: 800,
                height: 600,
                lens: None,
                oblique: None,
            });
        }
    }
}
