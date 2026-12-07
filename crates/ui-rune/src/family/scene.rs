//! Slice 3, the {3D} view (egui's `editor/lit3d.rs`, `temp_hide.rs` and the {3D} parts of `views.rs`): the document's own `Orbit` asked for a
//! picture of the family staged in a scratch project (`stage.rs`, on a thread of its own: each part of the family a component, so the
//! picture's tints colour each and a click picks each), what the document looks at its views with (`Display`: the Detail Level, Preview
//! Visibility and what Temporary Hide/Isolate hides for now, `hide.rs`) and what is laid over the picture (`marks.rs`: the reference plane
//! or line selected, the insertion point).
//!
//! The picture is the processor's, as the project's 3D view is in Rune: no card, ViewCube, triad or 3D mouse. The selection is the
//! document's (`Selection`, the same set the plans take): a click in {3D} takes a form or a nested instance, and the tint of the part
//! selected or under the pointer comes from the project's own request (`Orbit::ask`: its selection and hover colours).

use std::sync::Arc;

use bimcraft_core::family::Family;
use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::Part;
use bimcraft_core::graphics::Detail;
use bimcraft_core::ids::Id;
use bimcraft_core::model::{Material, Model};
use bimcraft_core::view3d::Camera;

use super::select::Selection;
use crate::orbit::Orbit;
use crate::worker::Latest;

mod hide;
mod marks;
mod stage;

pub use hide::{Asked, Kind, Temp, without};
pub use marks::{MARGIN, Mark, datums, origin};
pub use stage::{Request, Staged3, ghosted, ghosts, worth};

/// What a form drawn ghosted is made of: grey and see-through. The scratch project's own, never the family's.
pub const GHOST: &str = "Preview Visibility ghost";

/// The ghost's material, which every scratch project of the document's views holds.
pub fn ghost_material() -> Material {
    Material { color: [150, 150, 150], transparency: 65, ..Default::default() }
}

/// How the document looks at its views (the document's own: neither saved nor a step of its history nor an unsaved change): the Detail
/// Level each draws its forms and symbols at, Preview Visibility (the family as placed, the forms its type hides left out rather than
/// ghosted) and what Temporary Hide/Isolate hides for now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub detail: Detail,
    pub preview: bool,
    pub temp: Temp,
}

/// {3D} as a part of the family stands in it, and the part that stands for each element.
pub fn part_of(p: Picked) -> Option<Part> {
    match p {
        Picked::Form(i) => Some(Part::Form(i)),
        Picked::Nested(i) => Some(Part::Nested(i)),
        _ => None,
    }
}

/// What a click on `part` selects, as a click in a plan selects it.
pub fn picked_of(part: Part) -> Picked {
    match part {
        Part::Form(i) => Picked::Form(i),
        Part::Nested(i) => Picked::Nested(i),
    }
}

/// The void selected, when the one thing selected is a void form: the only part {3D} draws that is never seen otherwise.
pub fn void_of(selection: &Selection, f: &Family) -> Option<usize> {
    match selection.only() {
        Some(Picked::Form(i)) if f.forms.get(i).is_some_and(|x| x.void) => Some(i),
        _ => None,
    }
}

/// What a document keeps for its views' looks and its {3D}.
pub struct Scene {
    /// {3D} is the view shown (else one of the plans and elevations).
    pub on: bool,
    pub display: Display,
    /// The camera, the picture the thread made, and what a click finds in it.
    pub orbit: Orbit,
    /// The last family staged, which the picture was asked of.
    pub staged: Option<Staged3>,
    /// The part under the pointer, which a click would select.
    pub hover: Option<Part>,
    /// Why {3D} could not be staged.
    pub error: Option<String>,
    /// The press now held has turned the camera: whatever it ends in is no click.
    pub dragged: bool,
    worker: Option<Latest<Request, Result<Staged3, String>>>,
    asked: Option<Request>,
}

impl Default for Scene {
    fn default() -> Scene {
        Scene::new()
    }
}

impl Scene {
    pub fn new() -> Scene {
        Scene {
            on: false,
            display: Display::default(),
            orbit: Orbit::new(),
            staged: None,
            hover: None,
            error: None,
            dragged: false,
            worker: None,
            asked: None,
        }
    }

    /// Whether staging or the picture is not answered yet.
    pub fn busy(&self) -> bool {
        self.orbit.busy() || self.worker.as_ref().is_some_and(Latest::busy)
    }

    /// Asks the thread to stage the family `name` of `model` (the draft's) as type `type_name`, `void` the void selected, unless that is
    /// what it was asked last.
    pub fn ask(&mut self, model: &Arc<Model>, name: &str, type_name: &str, void: Option<usize>) {
        let request = Request {
            model: Arc::clone(model),
            name: name.to_string(),
            type_name: type_name.to_string(),
            display: self.display.clone(),
            void,
        };
        if self.asked.as_ref().is_some_and(|a| a.same(&request)) {
            return;
        }
        if self.worker.is_none() {
            match Latest::new(stage::make) {
                Ok(worker) => self.worker = Some(worker),
                Err(why) => {
                    self.error = Some(why);
                    return;
                }
            }
        }
        if let Some(worker) = &mut self.worker {
            match worker.request(request.clone()) {
                Ok(()) => self.asked = Some(request),
                Err(why) => {
                    self.error = Some(why);
                    self.worker = None;
                }
            }
        }
    }

    /// Takes in what the threads have made, the staged family and the picture: true when what is on screen changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(answer) = self.worker.as_mut().and_then(Latest::take) {
            match answer {
                Ok(Ok(staged)) => {
                    // The elements are the new staging's: the part under the pointer is tinted by its element there.
                    self.orbit.hovered = self.hover.and_then(|p| staged.id_of(p));
                    (self.staged, self.error) = (Some(staged), None);
                }
                Ok(Err(why)) | Err(why) => self.error = Some(why),
            }
            changed = true;
        }
        self.orbit.poll() || changed
    }

    /// The elements of the parts `selection` holds, as the staged family has them.
    pub fn lit(&self, selection: &Selection) -> Vec<Id> {
        let Some(staged) = &self.staged else { return Vec::new() };
        selection.items().iter().filter_map(|p| part_of(*p)).filter_map(|p| staged.id_of(p)).collect()
    }

    /// Asks the document's `Orbit` for the picture of what is staged: the parts selected tinted, and the one under the pointer.
    pub fn paint(&mut self, selection: &Selection) {
        let lit = self.lit(selection);
        let Some(staged) = &self.staged else { return };
        let model = Arc::clone(&staged.model);
        let size = self.orbit.size;
        self.orbit.show(None, size);
        self.orbit.ask(&model, &lit);
    }

    /// The part the picture shows at `x`, `y`.
    pub fn pick(&self, x: f32, y: f32) -> Option<Part> {
        let id = self.orbit.pick(x, y)?;
        self.staged.as_ref()?.part.get(&id).copied()
    }

    /// The pointer is at `at` over the canvas (none: it left): the part under it is tinted. True when that changed.
    pub fn hover_at(&mut self, at: Option<(f32, f32)>) -> bool {
        self.orbit.cursor = at;
        let part = at.and_then(|(x, y)| self.pick(x, y));
        let changed = part != self.hover;
        self.hover = part;
        self.orbit.hovered = part.and_then(|p| self.staged.as_ref().and_then(|s| s.id_of(p)));
        changed
    }

    /// The camera the picture on screen was taken through, which what is laid over it is projected through.
    pub fn camera(&self) -> Option<Camera> {
        self.orbit.frame.as_ref().map(|f| f.camera)
    }

    /// The marks laid over the picture: the datums selected.
    pub fn marks(&self, selection: &Selection) -> Vec<Mark> {
        self.staged.as_ref().map(|s| datums(s, selection)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
