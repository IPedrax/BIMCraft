//! Scale (RE): annotation, CAD drawings, images and PDFs made `k` times their size about a point that stays, as Revit's
//! Scale makes them; and a plan's model elements laid out `k` times as far apart, so a floor plan grows or shrinks whole.
//! What's drawn by lines or a sketch in plan (walls, grids, runs, floors, ceilings, roofs, …) is scaled in plan; what's
//! placed by a point (families, columns, doors and windows along their walls) goes where its point goes and keeps its
//! size; a stair or a ramp is moved whole. Heights never change. Text, tags, spot dimensions and groups keep their size.
//! The `scale_elements` command (`commands.rs`) takes what this scales and lists what it leaves out, and why.

use crate::commands::micron;
use crate::geom::P2;
use crate::model::Element;

/// How many times bigger or smaller a scale may make what it takes: a thousandth to a thousand.
pub const FACTORS: std::ops::RangeInclusive<f64> = 1e-3..=1e3;

/// Element `e` `k` times its size about `about`, in the terms it's drawn in (a plan's x and y; a section's, an elevation's
/// or a sheet's own); or why it keeps its size, in a few words an agent and a person read.
pub fn scaled(e: &Element, about: P2, k: f64) -> Result<Element, &'static str> {
    let f = |p: P2| micron(about + (p - about) * k);
    let mut e = e.clone();
    match &mut e {
        Element::DetailLine(l) => {
            l.curve = l.curve.scaled(about, k).map(micron);
            // Its insulation's width and its cloud's scallops are lengths in the view, as its points are.
            l.insulation = l.insulation.map(|w| w * k);
            if let Some(crate::revisions::CloudArc::View(s)) = &mut l.cloud {
                *s *= k;
            }
        }
        Element::FilledRegion(r) => {
            r.sketch.iter_mut().for_each(|line| line.curve = line.curve.scaled(about, k).map(micron));
            // Its pattern is its type's, the same size; it starts where its origin goes.
            r.pattern_origin = f(r.pattern_origin);
        }
        // Its outline about `about`; what is on it follows (`scope_box::keep`).
        Element::ScopeBox(b) => b.outline.iter_mut().for_each(|q| *q = micron(f(*q))),
        // Its path; the detail repeated along it is a group's, the same size and as far apart.
        Element::RepeatingDetail(r) => (r.start, r.end) = (f(r.start), f(r.end)),
        // Its line goes where its point goes; what it measures says what it reads.
        Element::Dimension(d) => d.at = f(d.at),
        // Each of its units `k` times as many mm, its origin where `at` goes.
        Element::CadImport(ci) => {
            ci.at = f(ci.at);
            ci.scale *= k;
        }
        // As wide `k` times, its middle where `at` goes; its height follows its paper's or its pixels' shape.
        Element::Image(im) => {
            im.at = f(im.at);
            im.width *= k;
        }
        Element::Text(_) => return Err("text keeps its size: its text type says how big it's lettered"),
        Element::Tag(_) => return Err("a tag keeps its size: its type draws it, where what it tags is"),
        Element::Spot(_) => return Err("a spot dimension keeps its size: its type draws its symbol"),
        Element::NorthArrow(_) => return Err("a north arrow keeps its size on paper"),
        Element::Dimension3D(_) => return Err("a 3D view's dimension isn't scaled: Scale works in plans, sections and elevations"),
        Element::DetailGroup(_) | Element::ModelGroup(_) => {
            return Err("a group keeps its type's size: scale what's in it in Edit Group");
        }
        Element::Component(_) => return Err("a family keeps its size: its type says how big it is"),
        Element::Link(_) => return Err("a linked model is the size its file says"),
        Element::PointCloud(_) => return Err("a point cloud is the size it was measured"),
        Element::Section(_) | Element::Elevation(_) => {
            return Err("a section's or an elevation's mark is scaled in plan: Scale it in a plan");
        }
        Element::Viewport(_) => return Err("a viewport keeps its size: its view's scale says how big it is"),
        Element::Level(_) => return Err("a level has no place in plan: its elevation stays"),
        Element::Rebar(_) => return Err("rebar is laid by its host's cover: lay it again in the scaled host"),
        _ => return Err("it has no size in plan to scale"),
    }
    Ok(e)
}

/// How Scale takes a model element in plan, about a point in plan; heights stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Each of its points goes `k` times as far from the point that stays: what's drawn by lines or a sketch is `k` times
    /// as big; what's placed by a point (a family, a column, a door along its wall) goes there and keeps its size.
    Scaled,
    /// Moved whole, as far as its start goes: a stair or a ramp keeps its risers, its treads and its run.
    Moved,
}

/// How Scale takes model element `e` in plan; None for annotation and for what keeps its place ([`scaled`] says).
pub fn in_plan(e: &Element) -> Option<Plan> {
    match e {
        Element::Wall(_)
        | Element::Grid(_)
        | Element::RefPlane(_)
        | Element::RoomSeparator(_)
        | Element::Area(_)
        | Element::AreaLine(_)
        | Element::PropertyLine(_)
        | Element::PlantingArea(_)
        | Element::Hedge(_)
        | Element::Creeper(_)
        | Element::Floor(_)
        | Element::Ceiling(_)
        | Element::Roof(_)
        | Element::Shaft(_)
        | Element::Toposolid(_)
        | Element::Soffit(_)
        | Element::Downspout(_)
        | Element::Truss(_)
        | Element::Mass(_)
        | Element::Room(_)
        | Element::Section(_)
        | Element::Elevation(_)
        | Element::Railing(_)
        | Element::Column(_)
        | Element::StructuralColumn(_)
        | Element::Footing(_)
        | Element::Component(_)
        | Element::Door(_)
        | Element::Window(_)
        | crate::model::run_arm!(_) => Some(Plan::Scaled),
        Element::Stair(_) | Element::Ramp(_) => Some(Plan::Moved),
        _ => None,
    }
}

/// Whether Scale takes `e` in the terms it's drawn in (a plan's, a section's or a sheet's): its annotation, CAD drawings,
/// images and PDFs. In a plan it takes [`in_plan`]'s model elements too.
pub fn scalable(e: &Element) -> bool {
    matches!(
        e,
        Element::DetailLine(_)
            | Element::FilledRegion(_)
            | Element::RepeatingDetail(_)
            | Element::Dimension(_)
            | Element::CadImport(_)
            | Element::Image(_)
    )
}
