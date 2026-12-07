//! The document's plans and elevations (slice 2, egui's `editor/views.rs`, `zoom.rs`): the Ref. Level floor and ceiling plans and the four
//! elevations of `bimcraft_core::family::views`, each the project's own drawing of a scratch model the family is placed in. Making one is
//! a job for a thread (`render.rs`: the scratch model, its staging, the drawing and an elevation's hidden-line picture, on
//! `worker::Latest`), so the answer (`Made`) comes in a frame or two later, and the last picture stays on screen until it does.
//!
//! What this holds is the part of the document's state a view needs and no window does: which view is shown, each view's zoom and pan
//! (a multiple of the frame that fits the family, and millimetres of the view), the 20 frames Previous Pan/Zoom walks back through, the
//! frame each view was fitted to (kept while the family changes, so an edit never moves the view under the hand), what the pointer is
//! over, and the box being dragged.

use std::collections::BTreeMap;
use std::sync::Arc;

use bimcraft_core::family::select::Picked;
use bimcraft_core::family::views::Which;
use bimcraft_core::geom::P2;
use bimcraft_core::model::Model;
use bimcraft_core::render::View;
use rune::Pixels;

use super::scene::Display;
use super::select::Pt;
use crate::select::Rubber;
use crate::worker::Latest;

mod render;
pub use render::{Made, Request};
// The {3D} view's staging places the family in a scratch project the same way.
pub(super) use render::{at_origin, scratch};

/// The frames Previous Pan/Zoom keeps.
pub const HISTORY: usize = 20;
/// The farthest and the closest a view zooms, as multiples of the frame that fits the family (the core's own limits).
const ZOOM: (f64, f64) = (0.05, 50.0);

/// The name a view goes by on its button, in English.
pub fn label(which: Which) -> &'static str {
    match which {
        Which::Plan => "Floor Plan",
        Which::Ceiling => "Ceiling Plan",
        Which::Elevation(side) => side.name(),
    }
}

/// What the thread was last asked for: the same ask again is not made again.
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    which: Which,
    size: [u32; 2],
    zoom: u64,
    pan: [u64; 2],
    type_name: String,
    display: Display,
    kept: Option<[u64; 3]>,
}

pub struct Views {
    /// The view shown.
    pub shown: Which,
    /// Each view's zoom (times the frame that fits) and pan (mm of the view from its middle); a view not here is fitted.
    frames: BTreeMap<Which, (f64, P2)>,
    /// The frames before each zoom command (not the wheel, not a pan), the newest last.
    history: Vec<(Which, f64, P2)>,
    /// The frame each view was fitted to, at the size it was fitted at.
    fitted: BTreeMap<Which, ([u32; 2], View)>,
    /// The canvas's size, points.
    pub size: (f32, f32),
    /// The last view made, whichever it was of.
    pub made: Option<Made>,
    /// Counts the views taken in: what the canvas's kept shapes are keyed by.
    pub revision: u64,
    /// An elevation's picture, as Rune shows an image.
    pub pixels: Pixels,
    /// What the pointer is over.
    pub hover: Option<Picked>,
    /// The box being dragged out over the view.
    pub rubber: Option<Rubber>,
    /// Why the last view could not be made.
    pub error: Option<String>,
    /// The type previewed; none: the first (slice 5's Family Types picks).
    pub type_name: Option<String>,
    /// How far the press now dragging has been followed, points: a drag says its travel since the press.
    followed: (f32, f32),
    worker: Option<Latest<Request, Result<Made, String>>>,
    asked: Option<Asked>,
    /// The model it was asked about, which an address could not stand for once that model was freed.
    asked_model: Option<Arc<Model>>,
}

impl Default for Views {
    fn default() -> Views {
        Views::new()
    }
}

impl Views {
    pub fn new() -> Views {
        Views {
            shown: Which::Plan,
            frames: BTreeMap::new(),
            history: Vec::new(),
            fitted: BTreeMap::new(),
            size: (900.0, 640.0),
            made: None,
            revision: 0,
            pixels: Pixels::new(),
            hover: None,
            rubber: None,
            error: None,
            type_name: None,
            followed: (0.0, 0.0),
            worker: None,
            asked: None,
            asked_model: None,
        }
    }

    /// Shows view `which`: what the pointer was over and the box are let go.
    pub fn show(&mut self, which: Which) {
        if self.shown != which {
            self.shown = which;
            (self.hover, self.rubber) = (None, None);
        }
    }

    /// The zoom and pan of the view shown.
    pub fn frame(&self) -> (f64, P2) {
        self.frames.get(&self.shown).copied().unwrap_or((1.0, P2(0.0, 0.0)))
    }

    /// The made view, when it is of the view shown.
    pub fn current(&self) -> Option<&Made> {
        self.made.as_ref().filter(|m| m.which == self.shown)
    }

    /// The canvas has laid out at `w` x `h` points: false for a size that is no size or the one it has.
    pub fn resize(&mut self, w: f32, h: f32) -> bool {
        if !(w.is_finite() && h.is_finite()) || w < 2.0 || h < 2.0 || ((w - self.size.0).abs() < 0.5 && (h - self.size.1).abs() < 0.5) {
            return false;
        }
        self.size = (w, h);
        true
    }

    /// The view as the thread will draw it for the zoom and pan held now, whatever was made last: what a zoom and a pan are reckoned from, so
    /// a wheel turned again before the answer comes follows the one before.
    fn view_now(&self) -> Option<View> {
        let fitted = self.current()?.fitted;
        let (zoom, pan) = self.frame();
        Some(View { scale: fitted.scale * zoom, cx: fitted.cx + pan.0, cy: fitted.cy + pan.1, ..fitted })
    }

    /// Zoom by `factor` about the canvas point `at`: the point of the view under it stays under it. False when nothing is shown to zoom
    /// or `factor` is no factor.
    pub fn zoom_about(&mut self, at: Pt, factor: f64) -> bool {
        let Some(view) = self.view_now() else { return false };
        if !(factor.is_finite() && factor > 0.0 && at.0.is_finite() && at.1.is_finite()) {
            return false;
        }
        let (zoom, pan) = self.frame();
        let next = (zoom * factor).clamp(ZOOM.0, ZOOM.1);
        let moved = View { scale: view.scale * next / zoom, ..view };
        let (before, after) = (view.mm(at), moved.mm(at));
        self.frames.insert(self.shown, (next, P2(pan.0 + before.0 - after.0, pan.1 + before.1 - after.1)));
        true
    }

    /// A press on the view starts a drag: none of it has been followed yet.
    pub fn grab(&mut self) {
        self.followed = (0.0, 0.0);
    }

    /// The pointer has travelled `dx`, `dy` points since the press (what a drag says): the view follows the part not followed yet.
    pub fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        let Some(view) = self.view_now() else { return false };
        if !(dx.is_finite() && dy.is_finite()) {
            return false;
        }
        let (step_x, step_y) = (dx - self.followed.0, dy - self.followed.1);
        self.followed = (dx, dy);
        let (zoom, pan) = self.frame();
        let (a, b) = (view.mm((0.0, 0.0)), view.mm((step_x, step_y)));
        self.frames.insert(self.shown, (zoom, P2(pan.0 + a.0 - b.0, pan.1 + a.1 - b.1)));
        true
    }

    /// The frame before a zoom command, kept for Previous Pan/Zoom.
    fn remember(&mut self) {
        let (zoom, pan) = self.frame();
        self.history.push((self.shown, zoom, pan));
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
    }

    /// Zoom to Fit: the view shown fitted afresh to the room the family takes up now.
    pub fn fit(&mut self) {
        self.remember();
        self.frames.remove(&self.shown);
        self.fitted.remove(&self.shown);
    }

    /// Previous Pan/Zoom: back to the frame before the last zoom command (its view shown again). False with none to go back to.
    pub fn previous(&mut self) -> bool {
        let Some((which, zoom, pan)) = self.history.pop() else { return false };
        self.show(which);
        self.frames.insert(which, (zoom, pan));
        true
    }

    /// Whether a request is out that is not answered.
    pub fn busy(&self) -> bool {
        self.worker.as_ref().is_some_and(Latest::busy)
    }

    /// Asks the thread for the view shown of `model` (the draft's), looked at as `display` says, if it is not what it was last asked for.
    pub fn ask(&mut self, model: &Arc<Model>, name: &str, type_name: &str, display: &Display) {
        let side = |v: f32| if v.is_finite() { v.clamp(1.0, 4096.0) as u32 } else { 1 };
        let size = [side(self.size.0), side(self.size.1)];
        let (zoom, pan) = self.frame();
        let kept = self.fitted.get(&self.shown).filter(|(at, _)| *at == size).map(|(_, v)| *v);
        let asked = Asked {
            which: self.shown,
            size,
            zoom: zoom.to_bits(),
            pan: [pan.0.to_bits(), pan.1.to_bits()],
            type_name: type_name.to_string(),
            display: display.clone(),
            kept: kept.map(|v| [v.scale.to_bits(), v.cx.to_bits(), v.cy.to_bits()]),
        };
        if self.asked.as_ref() == Some(&asked) && self.asked_model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model)) {
            return;
        }
        if self.worker.is_none() {
            match Latest::new(render::make) {
                Ok(worker) => self.worker = Some(worker),
                Err(why) => {
                    self.error = Some(why);
                    return;
                }
            }
        }
        let request = Request {
            model: Arc::clone(model),
            name: name.to_string(),
            type_name: type_name.to_string(),
            display: display.clone(),
            which: self.shown,
            size,
            zoom,
            pan,
            kept,
        };
        if let Some(worker) = &mut self.worker {
            match worker.request(request) {
                Ok(()) => (self.asked, self.asked_model) = (Some(asked), Some(Arc::clone(model))),
                Err(why) => {
                    self.error = Some(why);
                    self.worker = None;
                }
            }
        }
    }

    /// Takes in the view the thread has made, if there is one for the newest request: true when what is on screen changed.
    pub fn poll(&mut self) -> bool {
        let Some(answer) = self.worker.as_mut().and_then(Latest::take) else { return false };
        let made = match answer {
            Ok(Ok(made)) => made,
            Ok(Err(why)) | Err(why) => {
                self.error = Some(why);
                return true;
            }
        };
        self.fitted.insert(made.which, (made.size, made.fitted));
        // What it answers, as asked for the frame it fitted: the next ask with the view as it is is the same ask.
        if let Some(asked) = self.asked.as_mut() {
            asked.kept = Some([made.fitted.scale.to_bits(), made.fitted.cx.to_bits(), made.fitted.cy.to_bits()]);
        }
        if let Some(image) = &made.lines.picture
            && (image.width as usize).checked_mul(image.height as usize).and_then(|n| n.checked_mul(4)) == Some(image.rgba.len())
        {
            self.pixels.set(image.width, image.height, image.rgba.clone());
        }
        (self.error, self.made) = (None, Some(made));
        self.revision += 1;
        true
    }
}

#[cfg(test)]
mod tests;
