//! What the views' thread makes: the family placed in a scratch project of its own (a component, or a door or a window in a wall: egui's
//! `FamilyEditor::scratch`), staged for its views (`family::views::stage`), and one view of it drawn. The scratch model, the staging and
//! the drawing (what a click is picked in) go back together, since they belong to one draft.

use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::engine::Session;
use bimcraft_core::family::views::{self as fv, Lines, Staged, Which};
use bimcraft_core::family::{Category, Family, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::model::Model;
use bimcraft_core::render::View;
use serde_json::{Value, json};

use crate::family::select::Scene;
use crate::worker::Cancelled;

/// What to make: view `which` of the family `name` of `model` (the draft's), the type `type_name` previewed, `size` pixels, `zoom` times as
/// close as fitted and moved `pan` mm; `kept`, the frame it was fitted to before (none: fitted to the room the family takes up now).
#[derive(Clone)]
pub struct Request {
    pub model: Arc<Model>,
    pub name: String,
    pub type_name: String,
    pub which: Which,
    pub size: [u32; 2],
    pub zoom: f64,
    pub pan: P2,
    pub kept: Option<View>,
}

/// One view made: the family as the type previewed flexes it, its values, the staged scratch model, the drawing and the frames.
pub struct Made {
    pub which: Which,
    pub size: [u32; 2],
    pub family: Family,
    pub values: BTreeMap<String, Val>,
    pub staged: Staged,
    pub lines: Lines,
    /// The frame it was fitted to: the one zoom and pan start from.
    pub fitted: View,
}

impl Made {
    /// What a click, a hover or a box is picked in.
    pub fn scene(&self) -> Scene<'_> {
        Scene {
            family: &self.family,
            values: &self.values,
            staged: &self.staged,
            drawing: &self.lines.drawing,
            which: self.which,
            view: self.lines.view,
            detail: bimcraft_core::graphics::Detail::default(),
            hidden: &[],
            by_face: true,
        }
    }
}

/// `place`, the `component` command's parameters putting family `f`'s axes' zero at its `at` and `offset` (none: its Default Elevation)
/// in the scratch project, moved so the family's insertion point, its origin, is where its origin is drawn (O1): so its forms stand
/// where its planes are.
fn at_origin(f: &Family, place: &mut Value) {
    let [x, y, z] = f.origin();
    if [x, y, z] == [0.0; 3] {
        return;
    }
    let at = |k: usize| place["at"][k].as_f64().unwrap_or(0.0);
    let offset = place["offset"].as_f64().unwrap_or(if f.work_plane_based { 0.0 } else { f.default_elevation });
    (place["at"], place["offset"]) = (json!([at(0) + x, at(1) + y]), json!(offset + z));
}

/// What the family looks like standing in a project of its own: its type, in a wall if it is a door's or a window's. The materials and
/// pictures are the draft's, which has the project's.
fn scratch(base: &Model, name: &str, type_name: &str, family: &Family) -> Result<Model, String> {
    let mut s = Session::new();
    {
        let m = s.model_mut();
        m.materials = base.materials.clone();
        m.images = base.images.clone();
        m.families.insert(name.to_string(), family.clone());
    }
    // Its forms stand where its planes are drawn: its insertion point at its origin (O1).
    let [x, y, z] = family.origin();
    if family.category.hosted() {
        // Its origin in the middle of the wall, which fixes it across, and on the wall's base, a sill of 0 up it.
        s.execute("wall", &json!({"points": [[-2500, y], [2500, y]], "base_offset": z}))?;
        // A window's sill on Ref. Level: its forms are drawn in axes whose z is up from the sill, as its planes are.
        let kind = if family.category == Category::Door { "door" } else { "window" };
        let mut p = json!({"at": [x, y], "family": name, "type": type_name});
        if kind == "window" {
            p["sill"] = json!(0);
        }
        s.execute(kind, &p)?;
    } else {
        let mut p = json!({"family": name, "type": type_name, "at": [0, 0], "params": {}});
        at_origin(family, &mut p);
        s.execute("component", &p)?;
    }
    Ok(Arc::unwrap_or_clone(s.model))
}

/// Whether frame `kept` takes in the room `room` frames (the middle three quarters of its picture, as `Staged::fitted` leaves a margin
/// round it): what lets a view keep its frame while the family changes.
pub fn holds(kept: &View, room: &View) -> bool {
    let half = |v: &View, k: f64| (k * f64::from(v.width) / (2.0 * v.scale), k * f64::from(v.height) / (2.0 * v.scale));
    let (rw, rh) = half(room, 0.75);
    let (kw, kh) = half(kept, 1.0);
    kept.scale > 0.0
        && room.scale > 0.0
        && room.cx - rw >= kept.cx - kw - 1e-6
        && room.cx + rw <= kept.cx + kw + 1e-6
        && room.cy - rh >= kept.cy - kh - 1e-6
        && room.cy + rh <= kept.cy + kh + 1e-6
}

/// One job: `None` when a newer request cancelled it, else the view or why it could not be made.
pub fn make(request: Request, cancelled: Cancelled<'_>) -> Option<Result<Made, String>> {
    if cancelled() {
        return None;
    }
    let made: Result<Made, String> = (|| {
        let family = request.model.families.get(request.name.as_str()).ok_or_else(|| format!("there is no family {}", request.name))?;
        let values = family.values(&request.type_name, &BTreeMap::new())?;
        // Its planes where the type's dimensions put them.
        let flexed = family.flexed(&values).map(std::borrow::Cow::into_owned).unwrap_or_else(|_| family.clone());
        let model = scratch(&request.model, &request.name, &request.type_name, &flexed)?;
        let mut staged = fv::stage(model, &flexed, &values, &|_| true);
        let [w, h] = request.size;
        // A view is fitted to the room the family takes up when it is first shown at a size and when Zoom to Fit asks, and keeps that
        // frame while the family changes, until the family grows past it.
        let room = staged.fitted(request.which, w, h);
        let fitted = match request.kept {
            Some(kept) if holds(&kept, &room) => kept,
            _ => room,
        };
        let lines = staged.draw_lines_at(request.which, fitted, request.zoom, request.pan)?;
        Ok(Made { which: request.which, size: request.size, family: flexed, values, staged, lines, fitted })
    })();
    if cancelled() { None } else { Some(made) }
}

#[cfg(test)]
mod tests;
