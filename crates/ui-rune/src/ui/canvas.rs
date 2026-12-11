//! The middle of the window: the canvas of the view on screen, one for each kind of view. A plan has the plan canvas; a section or an
//! elevation, a sheet and the 3D view have a picture made on a thread of their own; a schedule is a grid.

use bimcraft_core::render::Rgb;
use rune::tok::Theme;
use rune::{El, el};

use super::{plan, schedule, section, sheet, view3d};
use crate::app::App;
use crate::paint;
use crate::views::ViewKind;

/// What Revit draws round a view that hides, isolates or reveals for now.
const TEMPORARY: Rgb = Rgb(0, 190, 220);

pub fn canvas(s: &App, th: &Theme) -> El {
    let view = match s.view {
        ViewKind::Nothing | ViewKind::Plan(_) | ViewKind::Ceiling(_) => plan::plan(s),
        ViewKind::Section(_) => section::view(s),
        ViewKind::Sheet(_) => sheet::view(s),
        ViewKind::View3D(_) => view3d::view(s),
        ViewKind::Schedule(_) | ViewKind::Table(_) => schedule::view(s, th),
    };
    if s.tempview_active() { view.child(temporary_frame()) } else { view }
}

/// The cyan frame inside the edge of the view, over the picture and under the pointer's reach.
fn temporary_frame() -> El {
    el().key("tempview-frame").inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).outline(3.0, -3.0, paint::ink(TEMPORARY, false))
}

#[cfg(test)]
mod tests;
