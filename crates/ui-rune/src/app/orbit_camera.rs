//! A camera view remembers where the hand, the wheel and a flight left it: once the camera has been still for a moment its eye, target and
//! lens are written back with the `camera` command, so leaving the view and returning comes back to the same place (and Properties shows
//! them), as egui's `orbit.rs` does. Nothing is written while a press is moving the camera or a flight is on, so a flight is one step to
//! undo; the default `{3D}` and a parallel view have no camera to keep. A child of `app` so it reaches the private handlers.

use bimcraft_core::model::Element;
use serde_json::json;

use super::App;
use crate::views::ViewKind;

/// How long the camera must have stood still before it is written back, seconds.
const STILL: f64 = 0.5;
/// How near the eye and target the model holds the camera's, mm: nearer than that is the same place.
const NEAR: f64 = 0.01;

impl App {
    /// Each frame: the camera of the camera view shown, once it has stood still for [`STILL`] where the model has it elsewhere, is written
    /// back. Whether it was, and in how many seconds the camera will have been still long enough if it is not moved before then.
    pub fn orbit_camera_settle(&mut self) -> (bool, Option<f64>) {
        let ViewKind::View3D(Some(id)) = self.view else { return (false, None) };
        // The default `{3D}` is the view anyone navigates: it keeps no camera of its own.
        if self.session.model.default_3d() == Some(id) {
            return (false, None);
        }
        let (Some(cam), Some(lens)) = (self.orbit.camera, self.orbit.lens) else { return (false, None) };
        let Some(eye) = cam.eye() else { return (false, None) };
        let moving = self.orbit.fly.is_some() || self.orbit.grabbed() || self.orbit.box_held.is_some() || self.orbit.handle_held.is_some();
        if moving || self.orbit.seen.is_none_or(|(seen, _)| seen != cam) {
            self.orbit.seen = Some((cam, self.now));
            return (false, (!moving).then_some(STILL));
        }
        let since = self.orbit.seen.map_or(self.now, |(_, at)| at);
        if self.now - since < STILL {
            return (false, Some(STILL - (self.now - since)));
        }
        let stored = match self.session.model.elements.get(id) {
            Some(Element::View3D(v)) => v.camera,
            _ => None,
        };
        let near = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < NEAR);
        if stored.is_some_and(|c| near(c.eye, eye) && near(c.target, cam.target)) {
            return (false, None);
        }
        // A camera the core refused is not offered again until the camera has moved.
        if self.orbit.tried == Some(cam) {
            return (false, None);
        }
        self.orbit.tried = Some(cam);
        let wrote = self.run("camera", &json!({"view": id, "eye": eye, "target": cam.target, "lens": lens}));
        // What the model holds now is what the picture shows: the same camera is not written again.
        self.orbit.seen = Some((cam, self.now));
        (wrote, None)
    }
}

#[cfg(test)]
#[path = "orbit_camera_tests.rs"]
mod tests;
