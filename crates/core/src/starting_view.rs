//! The view a project opens on, as Revit's Starting View: which view, and where it was framed when it was made the starting
//! view (the model point in its middle and its zoom, or the 3D view's camera). The `starting_view` command sets it; the
//! desktop's Project Browser makes one from a view's right-click menu and opens on it when the project opens.
//!
//! It holds its view by GUID, as everything that points at an element does. A view deleted leaves it dangling, which is no
//! error: [`StartingView::resolve`] finds nothing, and the project opens as one with no starting view does.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::Session;
use crate::ids::{Guid, Id};
use crate::model::Model;

/// The range of a framing's or a camera's zoom, pixels per mm: as the desktop's views keep it.
pub const SCALE: (f64, f64) = (1.0e-6, 50.0);

/// The view a project opens on, and where it was framed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartingView {
    /// Which view.
    pub view: Opens,
    /// A drawn view's framing (a plan, a ceiling plan, a section or an elevation, a sheet, a drawn table): none for a 3D
    /// view or a schedule, and none when it was never shown, which fits it as it opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Framing>,
    /// A 3D view's camera: none for any other view, and none when it was never shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<Orbit>,
}

/// Which view a project opens on: as the desktop's tabs name views, each by its element's GUID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Opens {
    /// A level's floor plan, or a plan view of one: the level or the view.
    Plan { view: Guid },
    /// A level's reflected ceiling plan, or a ceiling plan view: the level or the view.
    Ceiling { view: Guid },
    /// A section, an elevation, a callout or a drafting view.
    Section { view: Guid },
    /// A sheet.
    Sheet { view: Guid },
    /// A schedule, a panel schedule or a member's detail of the project's.
    Table { view: Guid },
    /// One of the schedules every project has, by its category (`schedule::VIEWS`: `room`, `door`, …).
    Schedule { category: String },
    /// A 3D view: the default `{3D}` when none.
    #[serde(rename = "3d")]
    View3D {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<Guid>,
    },
}

/// A drawn view's framing: the point in the middle of the view (model mm; paper mm on a sheet) and its zoom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Framing {
    /// Within [`MAX_COORD`](crate::model::MAX_COORD) of the origin, as is `y`.
    pub x: f64,
    pub y: f64,
    /// Pixels per mm, within [`SCALE`].
    pub scale: f64,
}

/// A 3D view's camera, as `view3d::Camera` holds it less the picture's size, which is the window's.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Orbit {
    /// Degrees counter-clockwise from east of where it looks from.
    pub azimuth: f64,
    /// Degrees above the horizon it looks down from, within ±90.
    pub elevation: f64,
    /// Pixels per mm at the target, within [`SCALE`].
    pub scale: f64,
    /// The model point in the middle of the picture, mm, each within [`MAX_COORD`](crate::model::MAX_COORD) of the origin.
    pub target: [f64; 3],
}

/// What a starting view opens, by ids, as the model holds it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Plan(Id),
    Ceiling(Id),
    Section(Id),
    Sheet(Id),
    Table(Id),
    /// The category, as `schedule::VIEWS` spells it.
    Schedule(&'static str),
    View3D(Option<Id>),
}

impl StartingView {
    /// Whether it can be kept: its numbers finite and in range, a framing only on a drawn view and a camera only on a 3D
    /// view, a schedule's category one of `schedule::VIEWS`. Its view need not exist (see the module's note).
    #[allow(clippy::todo)]
    pub fn check(&self) -> Result<(), String> {
        todo!()
    }

    /// The view it opens in `m`, by id: none when its view is gone or is no longer of its kind (a plan's element is no
    /// level or plan view, a sheet's no sheet, a 3D view's no 3D view).
    #[allow(clippy::todo)]
    pub fn resolve(&self, m: &Model) -> Option<Open> {
        let _ = m;
        todo!()
    }
}

/// The `starting_view` command (its params in `commands.rs`).
#[allow(clippy::todo)]
pub(crate) fn run(s: &mut Session, p: &Value) -> Result<Value, String> {
    let _ = (s, p);
    todo!()
}
