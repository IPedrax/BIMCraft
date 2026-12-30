//! The view a project opens on, as Revit's Starting View: which view, and where it was framed when it was made the starting
//! view (the model point in its middle and its zoom, or the 3D view's camera). The `starting_view` command sets it; the
//! desktop's Project Browser makes one from a view's right-click menu and opens on it when the project opens.
//!
//! It holds its view by GUID, as everything that points at an element does. A view deleted leaves it dangling, which is no
//! error: [`StartingView::resolve`] finds nothing, and the project opens as one with no starting view does.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::commands::bad;
use crate::engine::Session;
use crate::ids::{Guid, Id};
use crate::model::{Element, MAX_COORD, Model};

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
    pub fn check(&self) -> Result<(), String> {
        if let Opens::Schedule { category } = &self.view
            && !crate::schedule::VIEWS.iter().any(|(c, _)| c == category)
        {
            let names: Vec<&str> = crate::schedule::VIEWS.iter().map(|(c, _)| *c).collect();
            return Err(format!("category `{category}` is not one of {}", names.join(", ")));
        }
        let drawn = matches!(
            &self.view,
            Opens::Plan { .. } | Opens::Ceiling { .. } | Opens::Section { .. } | Opens::Sheet { .. } | Opens::Table { .. }
        );
        let is_3d = matches!(&self.view, Opens::View3D { .. });
        if self.at.is_some() && !drawn {
            return Err(if is_3d {
                "a 3D view keeps a camera, not a framing (`at`)".to_string()
            } else {
                "a schedule has no framing (`at`)".to_string()
            });
        }
        if self.camera.is_some() && !is_3d {
            return Err("only a 3D view keeps a camera (`camera`); a drawn view keeps a framing (`at`)".to_string());
        }
        if let Some(at) = &self.at {
            if !at.x.is_finite() || !at.y.is_finite() {
                return Err("a framing's `x` and `y` must be finite numbers".to_string());
            }
            if at.x.abs() > MAX_COORD || at.y.abs() > MAX_COORD {
                return Err(format!("a framing's `x` and `y` must be within ±{MAX_COORD} mm"));
            }
            if !at.scale.is_finite() || !(SCALE.0..=SCALE.1).contains(&at.scale) {
                return Err(format!("a framing's `scale` must be between {} and {} pixels per mm", SCALE.0, SCALE.1));
            }
        }
        if let Some(cam) = &self.camera {
            if !cam.azimuth.is_finite() || !cam.elevation.is_finite() || !cam.scale.is_finite() || !cam.target.iter().all(|v| v.is_finite())
            {
                return Err("a camera's numbers must be finite".to_string());
            }
            if !(-90.0..=90.0).contains(&cam.elevation) {
                return Err("a camera's `elevation` must be between -90 and 90 degrees".to_string());
            }
            if !(SCALE.0..=SCALE.1).contains(&cam.scale) {
                return Err(format!("a camera's `scale` must be between {} and {} pixels per mm", SCALE.0, SCALE.1));
            }
            if cam.target.iter().any(|v| v.abs() > MAX_COORD) {
                return Err(format!("a camera's `target` coordinates must be within ±{MAX_COORD} mm"));
            }
        }
        Ok(())
    }

    /// The view it opens in `m`, by id: none when its view is gone or is no longer of its kind (a plan's element is no
    /// level or plan view, a sheet's no sheet, a 3D view's no 3D view).
    pub fn resolve(&self, m: &Model) -> Option<Open> {
        match &self.view {
            Opens::Plan { view } => {
                let id = m.elements.id(*view)?;
                m.plan_level(id).is_some().then_some(Open::Plan(id))
            }
            Opens::Ceiling { view } => {
                let id = m.elements.id(*view)?;
                m.plan_level(id).is_some().then_some(Open::Ceiling(id))
            }
            Opens::Section { view } => {
                let id = m.elements.id(*view)?;
                let drawn = matches!(
                    m.elements.get(id),
                    Some(Element::Section(_) | Element::Elevation(_) | Element::DetailView(_) | Element::DraftingView(_))
                );
                (drawn && !m.is_reference_section(id)).then_some(Open::Section(id))
            }
            Opens::Sheet { view } => {
                let id = m.elements.id(*view)?;
                m.sheet(id).is_some().then_some(Open::Sheet(id))
            }
            Opens::Table { view } => {
                let id = m.elements.id(*view)?;
                matches!(
                    m.elements.get(id),
                    Some(Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::ColumnSchedule(_))
                )
                .then_some(Open::Table(id))
            }
            Opens::Schedule { category } => {
                crate::schedule::VIEWS.iter().find(|(c, _)| *c == category.as_str()).map(|(c, _)| Open::Schedule(c))
            }
            Opens::View3D { view } => match view {
                None => Some(Open::View3D(None)),
                Some(g) => {
                    let id = m.elements.id(*g)?;
                    matches!(m.elements.get(id), Some(Element::View3D(_))).then_some(Open::View3D(Some(id)))
                }
            },
        }
    }
}

fn describe(c: &str, s: &Session) -> Result<Value, String> {
    let Some(v) = &s.model.starting_view else {
        return Ok(serde_json::json!({ "starting_view": null }));
    };
    let Some(open) = v.resolve(&s.model) else {
        return Ok(serde_json::json!({ "starting_view": null }));
    };
    let mut d = serde_json::Map::new();
    let (kind, id, category) = match open {
        Open::Plan(id) => ("plan", Some(id), None),
        Open::Ceiling(id) => ("ceiling", Some(id), None),
        Open::Section(id) => ("section", Some(id), None),
        Open::Sheet(id) => ("sheet", Some(id), None),
        Open::Table(id) => ("table", Some(id), None),
        Open::Schedule(cat) => ("schedule", None, Some(cat)),
        Open::View3D(id) => ("3d", id, None),
    };
    d.insert("kind".to_string(), Value::String(kind.to_string()));
    if let Some(id) = id {
        d.insert("view".to_string(), Value::from(id));
    }
    if let Some(cat) = category {
        d.insert("category".to_string(), Value::String(cat.to_string()));
    }
    if let Some(at) = &v.at {
        d.insert("at".to_string(), serde_json::to_value(at).map_err(|e| bad(c, format!("cannot write framing: {e}")))?);
    }
    if let Some(cam) = &v.camera {
        d.insert("camera".to_string(), serde_json::to_value(cam).map_err(|e| bad(c, format!("cannot write camera: {e}")))?);
    }
    Ok(serde_json::json!({ "starting_view": Value::Object(d) }))
}

/// The `starting_view` command (its params in `commands.rs`).
pub(crate) fn run(s: &mut Session, p: &Value) -> Result<Value, String> {
    use crate::commands::{element_id, flag, only};
    let c = "starting_view";
    if !p.is_object() {
        return describe(c, s);
    }
    only(c, p, &["kind", "view", "category", "at", "camera", "clear"])?;
    if flag(c, p, "clear")? {
        if p.as_object().is_some_and(|o| o.len() > 1) {
            return Err(bad(c, "`clear` takes nothing else"));
        }
        s.model_mut().starting_view = None;
        return describe(c, s);
    }
    if p.as_object().is_some_and(|o| o.is_empty()) {
        return describe(c, s);
    }
    let kind = p
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| bad(c, "`kind` is required: plan, ceiling, section, sheet, table, schedule or 3d"))?;
    let at: Option<Framing> = match p.get("at") {
        None | Some(Value::Null) => None,
        Some(v) => Some(serde_json::from_value::<Framing>(v.clone()).map_err(|e| bad(c, format!("`at`: {e}")))?),
    };
    let camera: Option<Orbit> = match p.get("camera") {
        None | Some(Value::Null) => None,
        Some(v) => Some(serde_json::from_value::<Orbit>(v.clone()).map_err(|e| bad(c, format!("`camera`: {e}")))?),
    };
    let view = match kind {
        "plan" | "ceiling" | "section" | "sheet" | "table" => {
            let vv =
                p.get("view").filter(|v| !v.is_null()).ok_or_else(|| bad(c, format!("`view` is required for a {kind} starting view")))?;
            let id = element_id(c, &s.model, vv)?;
            let ok = match kind {
                "plan" | "ceiling" => s.model.plan_level(id).is_some(),
                "section" => {
                    matches!(
                        s.model.elements.get(id),
                        Some(Element::Section(_) | Element::Elevation(_) | Element::DetailView(_) | Element::DraftingView(_))
                    ) && !s.model.is_reference_section(id)
                }
                "sheet" => s.model.sheet(id).is_some(),
                "table" => {
                    matches!(
                        s.model.elements.get(id),
                        Some(Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::ColumnSchedule(_))
                    )
                }
                _ => false,
            };
            if !ok {
                return Err(bad(c, format!("element {id} is not a {kind} view")));
            }
            let guid = s.model.elements.guid(id).ok_or_else(|| bad(c, format!("element {id} has no GUID")))?;
            match kind {
                "plan" => Opens::Plan { view: guid },
                "ceiling" => Opens::Ceiling { view: guid },
                "section" => Opens::Section { view: guid },
                "sheet" => Opens::Sheet { view: guid },
                _ => Opens::Table { view: guid },
            }
        }
        "3d" => {
            let view = match p.get("view") {
                None | Some(Value::Null) => None,
                Some(vv) => {
                    let id = element_id(c, &s.model, vv)?;
                    if !matches!(s.model.elements.get(id), Some(Element::View3D(_))) {
                        return Err(bad(c, format!("element {id} is not a 3D view")));
                    }
                    Some(s.model.elements.guid(id).ok_or_else(|| bad(c, format!("element {id} has no GUID")))?)
                }
            };
            Opens::View3D { view }
        }
        "schedule" => {
            if p.get("view").is_some_and(|v| !v.is_null()) {
                return Err(bad(c, "a schedule starting view takes `category`, not `view`"));
            }
            let category = p
                .get("category")
                .and_then(Value::as_str)
                .ok_or_else(|| bad(c, "`category` is required, one of schedule::VIEWS (room, door, …)"))?;
            if !crate::schedule::VIEWS.iter().any(|(cat, _)| *cat == category) {
                let names: Vec<&str> = crate::schedule::VIEWS.iter().map(|(cat, _)| *cat).collect();
                return Err(bad(c, format!("`category` must be one of {}, not `{category}`", names.join(", "))));
            }
            Opens::Schedule { category: category.to_string() }
        }
        other => {
            return Err(bad(c, format!("`kind` must be plan, ceiling, section, sheet, table, schedule or 3d, not `{other}`")));
        }
    };
    let v = StartingView { view, at, camera };
    v.check().map_err(|e| bad(c, e))?;
    s.model_mut().starting_view = Some(v);
    describe(c, s)
}
