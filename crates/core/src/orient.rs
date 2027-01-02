//! Orient to View, as on the menu of Revit's ViewCube: a 3D view turned to look as another view does, and its section box
//! set round what that view shows. A floor plan is looked at from above, cut at its cut plane down to the bottom of its view
//! range; a ceiling plan from below, from its cut plane up to the top of its range; a section or an elevation square to its
//! line, from its line (and its near clip) to its far clip, as high as its crop; another 3D view from where it looks, its box
//! left as it is. Our section box is square to the axes, so a section or an elevation at an angle is looked along without
//! one. What isn't limited (a plan's crop, a range without a top, a section seeing everything) is the model's extent.
//!
//! `targets` lists what a 3D view can be oriented to, by kind, as the menu groups them; `orient` works out the turn and the
//! box, and the `orient_to_view` command sets the box and says the turn, which the desktop's 3D view takes.

use crate::geom::P2;
use crate::ids::Key;
use bimcraft_i18n::ui_msg;

use crate::model::{Element, Id, Model};
use crate::view3d::STEEPEST;

/// How far a section box stands clear of the model where the view limits nothing, mm (as `section_box` fits one).
pub const ROOM: f64 = 300.0;
/// The least a section box spans on each axis, mm (as `section_box` asks).
const LEAST: f64 = 10.0;

/// The kinds of view a 3D view can be oriented to, as the menu groups them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    FloorPlan,
    CeilingPlan,
    Elevation,
    Section,
    View3D,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::FloorPlan, Kind::CeilingPlan, Kind::Elevation, Kind::Section, Kind::View3D];

    /// The menu's name for the group, in English.
    pub fn name(self) -> &'static str {
        match self {
            Kind::FloorPlan => ui_msg!("Floor Plans"),
            Kind::CeilingPlan => ui_msg!("Ceiling Plans"),
            Kind::Elevation => ui_msg!("Elevations"),
            Kind::Section => ui_msg!("Sections"),
            Kind::View3D => ui_msg!("3D Views"),
        }
    }
}

/// What Orient to View gives: the camera's azimuth (degrees counter-clockwise from east, of where it looks from) and
/// elevation (degrees up), and the section box, its min and max corners, where the view limits what it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orient {
    pub azimuth: f64,
    pub elevation: f64,
    pub section_box: Option<([f64; 3], [f64; 3])>,
}

/// The kind of view `id` is, for Orient to View (a level's own plan, or with `ceiling` its reflected ceiling plan): none
/// for what can't be oriented to (a sheet, a schedule, a drafting view).
pub fn kind(m: &Model, id: impl Key, ceiling: bool) -> Option<Kind> {
    match m.elements.get(id)? {
        Element::Level(_) if ceiling => Some(Kind::CeilingPlan),
        Element::Level(_) => Some(Kind::FloorPlan),
        Element::PlanView(v) if v.ceiling || ceiling => Some(Kind::CeilingPlan),
        Element::PlanView(_) => Some(Kind::FloorPlan),
        Element::Elevation(_) => Some(Kind::Elevation),
        // A reference section is a mark, no view.
        Element::Section(v) => v.target.is_none().then_some(Kind::Section),
        Element::View3D(_) => Some(Kind::View3D),
        _ => None,
    }
}

/// The views a 3D view can be oriented to, each with its kind and name, by kind and then by name; `except` (the 3D view
/// itself) left out. A level is there twice, as its floor plan and as its reflected ceiling plan (`Kind::CeilingPlan`);
/// a level's own plan made an element by a rename is its level's.
pub fn targets(m: &Model, except: Option<Id>) -> Vec<(Kind, Id, String)> {
    let name = |id: Id| m.view_name(id).unwrap_or_default().to_string();
    let levels = m.levels().into_iter().flat_map(|(id, _)| [(Kind::FloorPlan, id), (Kind::CeilingPlan, id)]);
    let rare = ["planview", "elevation", "section", "view3d"]
        .into_iter()
        .flat_map(|c| m.rare(c))
        .filter(|id| !matches!(m.elements.get(*id), Some(Element::PlanView(v)) if v.primary))
        .filter_map(|id| Some((kind(m, id, false)?, id)));
    let mut all: Vec<(Kind, Id, String)> =
        levels.chain(rare).filter(|(_, id)| Some(*id) != except).map(|(k, id)| (k, id, name(id))).collect();
    all.sort_by(|a, b| (a.0, &a.2, a.1).cmp(&(b.0, &b.2, b.1)));
    all
}

/// Orient to View: how a 3D view turns to look as view `to` does (with `ceiling`, a level's reflected ceiling plan), and
/// the section box round what it shows; none where `to` is no view it can be oriented to. `drawn` is what the views draw,
/// `m` with its links ([`crate::engine::Session::seen`]): what a view doesn't limit reaches as far as it does, while the
/// view's own limits are read of `m`, where a link's levels don't change a view range.
pub fn orient(m: &Model, drawn: &Model, to: impl Key, ceiling: bool) -> Option<Orient> {
    match kind(m, to, ceiling)? {
        Kind::FloorPlan => Some(plan(m, drawn, to, false)),
        Kind::CeilingPlan => Some(plan(m, drawn, to, true)),
        Kind::Elevation | Kind::Section => section(m, drawn, to),
        Kind::View3D => match m.elements.get(to)? {
            Element::View3D(v) => {
                let (azimuth, elevation) = match v.camera {
                    Some(c) => looking_from(std::array::from_fn(|i| c.eye[i] - c.target[i]))?,
                    None => (v.azimuth, v.elevation),
                };
                Some(Orient { azimuth, elevation: elevation.clamp(-STEEPEST, STEEPEST), section_box: None })
            }
            _ => None,
        },
    }
}

/// The camera's azimuth and elevation that look along `-back` (from the eye toward the target, `back` the other way): none
/// for a direction of no length.
fn looking_from(back: [f64; 3]) -> Option<(f64, f64)> {
    let flat = back[0].hypot(back[1]);
    if !(flat.is_finite() && back[2].is_finite()) || flat.hypot(back[2]) < 1e-9 {
        return None;
    }
    let azimuth = if flat > 1e-9 { back[1].atan2(back[0]).to_degrees() } else { -90.0 };
    Some((azimuth, back[2].atan2(flat).to_degrees()))
}

/// The model's extent, `ROOM` clear of it: none for an empty model.
fn extent(m: &Model) -> Option<([f64; 3], [f64; 3])> {
    m.model_box().map(|(lo, hi)| (lo.map(|v| v - ROOM), hi.map(|v| v + ROOM)))
}

/// `lo` and `hi` as a section box: each finite, in order, and at least `LEAST` apart; none where they aren't finite.
fn boxed(lo: [f64; 3], hi: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    if !lo.iter().chain(&hi).all(|v| v.is_finite()) {
        return None;
    }
    let mut out = (lo, hi);
    for k in 0..3 {
        let (a, b) = (lo[k].min(hi[k]), lo[k].max(hi[k]));
        let grow = ((LEAST - (b - a)) / 2.0).max(0.0);
        (out.0[k], out.1[k]) = (a - grow, b + grow);
    }
    Some(out)
}

/// A plan, looked at from above (or a ceiling plan from below, straight along z, facing north, as the ViewCube's
/// Top and Bottom are): its crop, else the model's extent, from the bottom of its view range to its cut plane (a ceiling
/// plan's from its cut plane to the top).
fn plan(m: &Model, drawn: &Model, key: impl Key, ceiling: bool) -> Orient {
    let elevation = if ceiling { -STEEPEST } else { STEEPEST };
    let all = extent(drawn);
    let range = m.plan_range(key);
    let (bottom, top) = if ceiling { (range.cut, range.top) } else { (range.bottom.max(range.depth), range.cut) };
    let section_box = all.and_then(|(lo, hi)| {
        let ([x0, y0], [x1, y1]) = match m.crop_of(key) {
            Some([a, b]) => ([a.0, a.1], [b.0, b.1]),
            None => ([lo[0], lo[1]], [hi[0], hi[1]]),
        };
        let height = |v: f64, or: f64| if v.is_finite() { v } else { or };
        boxed([x0, y0, height(bottom, lo[2])], [x1, y1, height(top, hi[2])])
    });
    Orient { azimuth: -90.0, elevation, section_box }
}

/// A section or an elevation, looked along square to its line: its box from the line (past it by its near clip) to its
/// far clip, along the line as far as it runs, and as high as its crop; the model's extent where it sees everything. None
/// for one whose line has no length.
fn section(m: &Model, drawn: &Model, key: impl Key) -> Option<Orient> {
    let s = m.section_geometry(key)?;
    let along = s.end - s.start;
    if along.length() < 1e-9 {
        return None;
    }
    let (u, look) = (along.unit(), s.looking());
    let (azimuth, elevation) = looking_from([-look.0, -look.1, 0.0])?;
    // Square to the axes, or no box: ours can't turn.
    let square = u.0.abs() < 1e-6 || u.1.abs() < 1e-6;
    let section_box = extent(drawn).filter(|_| square).and_then(|(lo, hi)| {
        let near = s.near.unwrap_or(0.0);
        // As far as the model reaches along the look, where the view has no far clip.
        let corners = [P2(lo[0], lo[1]), P2(hi[0], lo[1]), P2(hi[0], hi[1]), P2(lo[0], hi[1])];
        let reach = corners.iter().map(|c| (*c - s.start).dot(look)).fold(f64::NEG_INFINITY, f64::max);
        let far = s.depth.unwrap_or(reach);
        if far <= near {
            return None;
        }
        let ends = [s.start + look * near, s.end + look * near, s.start + look * far, s.end + look * far];
        let (x0, x1) = ends.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.0), b.max(p.0)));
        let (y0, y1) = ends.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let [z0, z1] = s.crop.unwrap_or([lo[2], hi[2]]);
        boxed([x0, y0, z0], [x1, y1, z1])
    });
    Some(Orient { azimuth, elevation, section_box })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use serde_json::json;

    fn sample() -> Session {
        let mut s = Session::new();
        s.execute("wall", &json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true})).unwrap();
        s
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn a_section_is_looked_along_and_boxed_from_its_line_to_its_far_clip() {
        let mut s = sample();
        // A line west to east looks north (to its left), so the camera stands south of it: azimuth -90.
        let id = s.execute("section", &json!({"start": [-1000, 3000], "end": [9000, 3000], "depth": 2000})).unwrap()["id"].clone();
        let r = s.execute("orient_to_view", &json!({"to": id})).unwrap();
        assert!(near(r["azimuth"].as_f64().unwrap(), -90.0) && near(r["elevation"].as_f64().unwrap(), 0.0), "{r}");
        let (min, max) = (&r["section_box"]["min"], &r["section_box"]["max"]);
        assert_eq!((min[0].as_f64(), max[0].as_f64()), (Some(-1000.0), Some(9000.0)), "{r}");
        assert_eq!((min[1].as_f64(), max[1].as_f64()), (Some(3000.0), Some(5000.0)), "{r}");
        // The 3D view is cut to it.
        let m = &s.model;
        let b = m.default_3d().and_then(|v| m.section_box(v)).expect("the box is on");
        assert_eq!((b.0[1], b.1[1]), (3000.0, 5000.0));
    }

    #[test]
    fn a_plan_is_looked_at_from_above_and_a_ceiling_plan_from_below() {
        let mut s = sample();
        let r = s.execute("orient_to_view", &json!({"to": "Level 1"})).unwrap();
        assert!(near(r["azimuth"].as_f64().unwrap(), -90.0) && near(r["elevation"].as_f64().unwrap(), 90.0), "{r}");
        // From the bottom of the view range to the cut plane.
        let m = &s.model;
        let range = m.plan_range(m.view_named("Level 1").unwrap());
        assert_eq!(r["section_box"]["max"][2].as_f64(), Some(range.cut), "{r}");
        let r = s.execute("orient_to_view", &json!({"to": "Level 1", "ceiling": true, "box": false})).unwrap();
        assert!(near(r["elevation"].as_f64().unwrap(), -90.0) && r["section_box"].is_null(), "{r}");
    }

    #[test]
    fn a_section_at_an_angle_is_looked_along_without_a_box_and_a_3d_view_keeps_its_own() {
        let mut s = sample();
        let id = s.execute("section", &json!({"start": [0, 0], "end": [4000, 4000]})).unwrap()["id"].clone();
        let r = s.execute("orient_to_view", &json!({"to": id})).unwrap();
        // Looking north-west (left of north-east), so standing south-east of it.
        assert!(near(r["azimuth"].as_f64().unwrap(), -45.0) && r["section_box"].is_null(), "{r}");
        let cam = s.execute("camera", &json!({"eye": [-5000, -4000, 1600], "target": [4000, 3000, 1600]})).unwrap()["id"].clone();
        let r = s.execute("orient_to_view", &json!({"to": cam})).unwrap();
        let back = (-9000.0f64, -7000.0f64);
        assert!(near(r["azimuth"].as_f64().unwrap(), back.1.atan2(back.0).to_degrees()) && near(r["elevation"].as_f64().unwrap(), 0.0));
        assert!(r["section_box"].is_null(), "{r}");
    }

    #[test]
    fn what_cant_be_oriented_to_is_refused_and_the_targets_list_every_kind() {
        let mut s = sample();
        let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
        s.execute("section", &json!({"start": [0, 3000], "end": [8000, 3000]})).unwrap();
        s.execute("elevation", &json!({"facing": "south"})).unwrap();
        for bad in [
            json!({}),
            json!({"to": "nope"}),
            json!({"to": wall}),
            json!({"view": "Level 1", "to": "Level 1"}),
            json!({"to": "Level 1", "box": "x"}),
        ] {
            assert!(s.execute("orient_to_view", &bad).is_err(), "{bad}");
        }
        let kinds: Vec<Kind> = targets(&s.model, None).into_iter().map(|t| t.0).collect();
        for k in [Kind::FloorPlan, Kind::Elevation, Kind::Section] {
            assert!(kinds.contains(&k), "{k:?} in {kinds:?}");
        }
        assert!(kinds.windows(2).all(|w| w[0] <= w[1]), "grouped by kind: {kinds:?}");
    }
}
