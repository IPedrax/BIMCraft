//! The level selected alone, with no tool in hand, in a section or an elevation: a grip at each end of its line, as egui's `level_grips`.
//! A drag from one moves that end along the line, and the level's extent with it (`Model::level_extent_along`, the edge of the extent that
//! end lies on); the release runs one `modify` with the extent, and Escape lets the grip go with the level as it was. Where the ends are
//! is what the section's thread worked out (`section::Frame::levels`, the core's `SectionOverlay::levels`). A child of `app`.

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::render::View;
use serde_json::json;

use super::{App, CLICK};
use crate::views::ViewKind;

/// How near a grip, points, a press takes it.
const GRIP: f32 = 8.0;
/// The shortest a level's line is left, mm: the grips never cross.
const LEAST: f64 = 100.0;

/// The level selected alone: where its grips stand (along the view's line, at the level's height) and which end is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelGrips {
    pub level: Id,
    pub z: f64,
    /// The near end and the far one, as dragged while a grip is held.
    pub ends: (f64, f64),
    /// The far end with `true`, the near one with `false`, none when no grip is held.
    pub held: Option<bool>,
}

impl App {
    /// The grips of the level selected alone in the section shown, when the view has worked out where its line is.
    pub fn section_level_grips(&self) -> Option<LevelGrips> {
        let ViewKind::Section(_) = self.view else { return None };
        if self.tool.is_some() {
            return None;
        }
        let &[level] = self.selection.as_slice() else { return None };
        let z = self.session.model.level(level)?.elevation;
        let (a, b) = *self.cut.frame.as_ref()?.levels.get(&level)?;
        let held = self.cut.level_hold.filter(|(l, _)| *l == level).map(|(_, far)| far);
        let ends = match (held, self.cut.level_now) {
            (Some(true), Some(to)) => (a, to.max(a + LEAST)),
            (Some(false), Some(to)) => (to.min(b - LEAST), b),
            _ => (a, b),
        };
        Some(LevelGrips { level, z, ends, held })
    }

    fn section_level_view(&self) -> View {
        self.cut.camera.view(self.cut.size.0, self.cut.size.1)
    }

    /// The end a press at `at` (a point of the canvas) takes: `true` the far one, `false` the near one.
    pub fn section_level_grip_at(&self, at: (f32, f32)) -> Option<bool> {
        let g = self.section_level_grips()?;
        if !(at.0.is_finite() && at.1.is_finite()) {
            return None;
        }
        let view = self.section_level_view();
        [(false, g.ends.0), (true, g.ends.1)]
            .into_iter()
            .find(|(_, along)| {
                let (x, y) = view.px(P2(*along, g.z));
                x.is_finite() && y.is_finite() && (x - at.0).hypot(y - at.1) <= GRIP
            })
            .map(|(far, _)| far)
    }

    /// A press at `at` takes the grip under it, if there is one. Whether it did: the press is then the grip's, not a pick's or a box's.
    pub fn section_level_press(&mut self, at: (f32, f32)) -> bool {
        let (Some(far), Some(g)) = (self.section_level_grip_at(at), self.section_level_grips()) else { return false };
        (self.cut.level_hold, self.cut.level_now) = (Some((g.level, far)), None);
        true
    }

    /// The pointer is at `to` with a grip held: its end follows along the line, to 10 mm. Whether a grip is held.
    pub fn section_level_drag(&mut self, to: (f32, f32)) -> bool {
        if self.cut.level_hold.is_none() {
            return false;
        }
        if to.0.is_finite() && to.1.is_finite() {
            let along = self.section_level_view().mm(to).0;
            if along.is_finite() {
                self.cut.level_now = Some((along / 10.0).round() * 10.0);
            }
        }
        true
    }

    /// The grip is let go at `to`, the press having begun at `from`: the level's extent is set through the engine, as far as the end was
    /// taken. A press that hardly moved sets nothing. Whether a grip was held.
    pub fn section_level_release(&mut self, from: (f32, f32), to: (f32, f32)) -> bool {
        self.section_level_drag(to);
        let Some((level, far)) = self.cut.level_hold.take() else { return false };
        let now = self.cut.level_now.take();
        if let (Some(along), ViewKind::Section(view)) = (now, self.view)
            && (to.0 - from.0).hypot(to.1 - from.1) > CLICK
            && let Some([lo, hi]) = self.session.model.level_extent_along(level, view, far, along)
        {
            self.run("modify", &json!({"id": level, "extent": [[lo.0, lo.1], [hi.0, hi.1]]}));
        }
        true
    }

    /// Escape, or a press that is cancelled: the grip is let go and the level stays as it was. Whether one was held.
    pub fn section_level_cancel(&mut self) -> bool {
        self.cut.level_now = None;
        self.cut.level_hold.take().is_some()
    }
}

#[cfg(test)]
#[path = "section_levels_tests.rs"]
mod tests;
