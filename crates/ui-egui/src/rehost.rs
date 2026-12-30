//! Pick New Host: a snapshot-bound pick, previewed as its click makes it. A door or a window goes to another wall in a plan,
//! through the command on a scratch session; a component of a work plane-based family goes to another face, reference plane or
//! level, in a plan or the 3D view, through `rehost::placed`, which the command runs too.

use std::{cell::RefCell, sync::Arc};

use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Component, Element, Guid, Id, Model};
use bimcraft_core::rehost;
use bimcraft_core::view3d::{P3, Surface};
use bimcraft_core::walls::Axis;
use bimcraft_i18n::msg;
use serde_json::{Value, json};

use crate::lang::t;
use crate::{BimApp, Sheet, Status, Tool};

/// Said where the 3D view's pick, or a pick with nothing to say of its own, found no face.
pub(crate) const PICK_A_FACE: &str = msg!("Pick a face of a wall, a floor, a ceiling or a roof to place it on.");

/// What is being moved to a new host.
enum Moved {
    /// A door or a window.
    Opening,
    /// A component, with it and its shared nested instances, which the 3D view's pick looks through.
    Component { own: Vec<Id>, aim: Box<RefCell<Option<Aimed>>> },
}

pub(crate) struct Pending {
    id: Guid,
    moved: Moved,
    model: Arc<Model>,
    view: Sheet,
    /// The 3D view shown, where that is the view.
    active: Option<Id>,
    preview: RefCell<Option<Preview>>,
}

/// The component a click would leave, worked out for `params`, and the box it would fill.
struct Aimed {
    params: Value,
    result: Result<Ghost, String>,
}

#[derive(Clone)]
pub(crate) struct Ghost {
    pub(crate) component: Component,
    pub(crate) corners: Option<[P3; 8]>,
    /// Its insertion point in the model.
    pub(crate) at: P3,
}

impl Pending {
    /// Of a component's pick, what it is looking through in the 3D view; none of an opening's.
    pub(crate) fn own(&self) -> Option<&[Id]> {
        match &self.moved {
            Moved::Component { own, .. } => Some(own),
            Moved::Opening => None,
        }
    }

    /// What a click on `under` in the 3D view would ask of `pick_new_host`.
    pub(crate) fn in_space(&self, under: Option<Surface>) -> Result<Value, String> {
        let id = self.model.elements.id(self.id);
        id.zip(under).and_then(|(id, s)| rehost::in_space(&self.model, id, s)).ok_or_else(|| t(PICK_A_FACE).into())
    }

    /// The component as `params` would leave it, or why they are refused: kept while the pointer asks for the same.
    pub(crate) fn ghost(&self, params: &Value) -> Result<Ghost, String> {
        let Moved::Component { aim, .. } = &self.moved else { return Err(t("Start Pick New Host again.").into()) };
        if let Some(held) = aim.borrow().as_ref().filter(|a| a.params == *params) {
            return held.result.clone();
        }
        let m = &self.model;
        let result = rehost::placed(m, params).map(|(_, component)| Ghost {
            corners: rehost::corners(m, &component),
            at: m.component_placement(&component).insertion,
            component,
        });
        *aim.borrow_mut() = Some(Aimed { params: params.clone(), result: result.clone() });
        result
    }
}

struct Preview {
    params: Value,
    result: Result<Arc<Model>, String>,
}

impl BimApp {
    /// Whether what is selected is one element Pick New Host is for: a door or a window, or a component of a work plane-based
    /// family.
    pub(crate) fn rehost_selected(&self) -> bool {
        self.rehost_component_selected()
            || matches!(self.selection.as_slice(), [id] if matches!(self.session.model.elements.get(*id), Some(Element::Door(_) | Element::Window(_))))
    }

    /// Whether that is a component.
    pub(crate) fn rehost_component_selected(&self) -> bool {
        matches!(self.work_plane_components().as_slice(), [_])
    }

    pub(crate) fn rehost_available(&self) -> bool {
        let m = &self.session.model;
        let component = self.rehost_component_selected();
        let view = matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_)) || (component && self.sheet == Sheet::View3D);
        self.rehost_selected()
            && view
            && self.sketch.is_none()
            && self.session.editing_group().is_none()
            && self
                .selection
                .first()
                .is_some_and(|id| if component { rehost::component(m, *id).is_ok() } else { rehost::opening(m, *id).is_ok() })
    }

    /// Whether a component's new host is being picked.
    pub(crate) fn rehosting_component(&self) -> bool {
        self.tool == Tool::PickNewHost && self.rehost.as_ref().is_some_and(|p| p.own().is_some())
    }

    pub(crate) fn start_rehost(&mut self) {
        if !self.rehost_available() {
            let component = self.selection.first().filter(|_| self.rehost_component_selected());
            let text = match component.map(|id| rehost::component(&self.session.model, *id)) {
                Some(Err(why)) => why,
                _ => t("Pick New Host: select one unpinned, ungrouped door or window in an ordinary straight wall, in a plan.").into(),
            };
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        let Some(&id) = self.selection.first() else { return };
        let moved = if self.rehost_component_selected() {
            Moved::Component { own: rehost::own(&self.session.model, id), aim: Box::default() }
        } else {
            Moved::Opening
        };
        let id = self.session.model.guid(id);
        self.set_tool(Tool::PickNewHost);
        self.rehost = Some(Pending {
            id,
            moved,
            model: Arc::clone(&self.session.model),
            view: self.sheet,
            active: self.rehost_view(),
            preview: RefCell::new(None),
        });
    }

    /// The 3D view a pick is made in; none in a plan.
    fn rehost_view(&self) -> Option<Id> {
        self.active_3d().filter(|_| self.sheet == Sheet::View3D)
    }

    pub(crate) fn keep_rehost(&mut self) {
        let stale = self.rehost.as_ref().is_some_and(|p| {
            !Arc::ptr_eq(&p.model, &self.session.model)
                || p.view != self.sheet
                || p.active != self.rehost_view()
                || self.session.editing_group().is_some()
                || self.tool != Tool::PickNewHost
                || self.selection.as_slice() != p.model.elements.id(p.id).as_slice()
        });
        if stale {
            self.set_tool(Tool::Modify);
            self.status = Status {
                text: t("Pick New Host cancelled because the project or view changed.").into(),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// `camera` run with `params`, a 3D view's camera written back where the hand left it: a pick under way goes on, as turning
    /// the view moves nothing it is about.
    pub(crate) fn write_camera(&mut self, params: Value) -> bool {
        // Set aside while the command runs, whose end gives up a pick made on another model.
        let pending = self.rehost.take_if(|p| Arc::ptr_eq(&p.model, &self.session.model));
        let done = self.run("camera", params).is_some();
        if let Some(p) = pending {
            self.rehost = Some(Pending { model: Arc::clone(&self.session.model), ..p });
        }
        done
    }

    /// What a click at plan point `at`, over `over` (a wall or an upright reference plane), would ask of `pick_new_host` for the
    /// component being moved.
    pub(crate) fn rehost_in_plan(&self, over: Option<Id>, at: P2) -> Result<Value, String> {
        let pending = self.rehost.as_ref().ok_or_else(|| t("Start Pick New Host again.").to_string())?;
        if !Arc::ptr_eq(&pending.model, &self.session.model) || pending.view != self.sheet {
            return Err(t("Pick New Host cancelled because the project or view changed.").into());
        }
        let m = &self.session.model;
        let ceiling = matches!(self.sheet, Sheet::Ceiling(_));
        let id = m.elements.id(pending.id);
        id.zip(self.plan_level()).and_then(|(id, level)| rehost::in_plan(m, id, level, at, ceiling, over)).ok_or_else(|| {
            if ceiling { t("There's no ceiling here to place it on.") } else { t("There's no floor or roof here to place it on.") }.into()
        })
    }

    /// The component being moved as `params` would leave it, for a plan's preview.
    pub(crate) fn rehost_ghost(&self, params: &Value) -> Result<Ghost, String> {
        self.rehost.as_ref().ok_or_else(|| t("Start Pick New Host again.").to_string())?.ghost(params)
    }

    /// A click of the pick, with what it asks for or why it asks for nothing: done, Modify is back with the same selection.
    pub(crate) fn rehost_commit(&mut self, params: Result<Value, String>) {
        match params {
            Ok(params) => {
                if self.run("pick_new_host", params).is_some() {
                    self.set_tool(Tool::Modify);
                }
            }
            Err(text) => self.status = Status { text, error: true, folders: Vec::new() },
        }
    }

    pub(crate) fn rehost_params(&self, wall: Option<Id>, at: P2, reach: f64) -> Result<Value, String> {
        let pending = self.rehost.as_ref().ok_or_else(|| t("Start Pick New Host again.").to_string())?;
        if !Arc::ptr_eq(&pending.model, &self.session.model) || pending.view != self.sheet {
            return Err(t("Pick New Host cancelled because the project or view changed.").into());
        }
        let m = &self.session.model;
        let wall = wall.ok_or_else(|| t("Pick another ordinary straight wall.").to_string())?;
        let w = m.wall(wall).ok_or_else(|| t("Pick another ordinary straight wall.").to_string())?;
        let Some(Element::Door(o) | Element::Window(o)) = m.elements.get(pending.id) else {
            return Err(t("Start Pick New Host again.").into());
        };
        let mut placed = o.clone();
        placed.host = m.guid(wall);
        placed.offset = Axis::of(w).project(at).0;
        if let Some(centre) = m.centred(&placed, reach) {
            placed.offset = centre;
        }
        Ok(json!({"id": pending.id, "wall": placed.host, "offset": placed.offset}))
    }

    pub(crate) fn rehost_preview(&self, params: &Value) -> Result<Arc<Model>, String> {
        let pending = self.rehost.as_ref().ok_or_else(|| t("Start Pick New Host again.").to_string())?;
        if let Some(held) = pending.preview.borrow().as_ref().filter(|p| p.params == *params) {
            return held.result.clone();
        }
        let mut scratch = Session::new();
        // This snapshot is the live session's checked model. The scratch owns no live history or document.
        scratch.adopt((*pending.model).clone());
        scratch.phase = self.session.phase.clone();
        scratch.option = self.session.option.clone();
        let result = scratch.execute("pick_new_host", params).map(|_| scratch.model);
        *pending.preview.borrow_mut() = Some(Preview { params: params.clone(), result: result.clone() });
        result
    }

    pub(crate) fn rehost_click(&mut self, wall: Option<Id>, at: P2, reach: f64) {
        let params = if self.rehosting_component() { self.rehost_in_plan(wall, at) } else { self.rehost_params(wall, at, reach) };
        self.rehost_commit(params);
    }
}
