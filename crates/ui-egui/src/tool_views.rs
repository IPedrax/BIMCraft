//! Where each tool works: in plans and ceiling plans, sections and elevations, the 3D view, drafting views, sheets. One table
//! ([`views`]), which the status bar's prompt, a click in a view the tool doesn't work in, and what opening another view leaves
//! in hand all read, so they never disagree. It names every tool, with no catch-all: a new one doesn't build until it says
//! where it works.

use bimcraft_i18n::msg;

use crate::lang::t;
use crate::orbit::reveals::REVEAL_ELSEWHERE;
use crate::{BimApp, Sheet, Status, Tool};

/// Said of a click that a tool the table has working in the view did nothing with.
pub(crate) const NOTHING_HERE: &str = msg!("A click does nothing here with this tool.");

/// Kinds of view, together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Views(u8);

/// Plans and ceiling plans.
pub(crate) const PLANS: Views = Views(1);
/// Sections and elevations.
pub(crate) const LEVEL: Views = Views(2);
pub(crate) const SPACE: Views = Views(4);
pub(crate) const DRAFTING: Views = Views(8);
pub(crate) const SHEETS: Views = Views(16);

impl Views {
    const fn and(self, other: Views) -> Views {
        Views(self.0 | other.0)
    }

    pub(crate) const fn has(self, one: Views) -> bool {
        self.0 & one.0 == one.0
    }

    /// The kind of view `sheet` is. None for a schedule and for a family's views, which have tools of their own.
    pub(crate) fn of(sheet: Sheet) -> Option<Views> {
        match sheet {
            Sheet::Plan(_) | Sheet::Ceiling(_) => Some(PLANS),
            Sheet::Section(_) => Some(LEVEL),
            Sheet::View3D => Some(SPACE),
            Sheet::Drafting(_) => Some(DRAFTING),
            Sheet::Paper(_) => Some(SHEETS),
            Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..) => None,
        }
    }

    /// What the status bar says of a tool that works only in these, in a view of another kind.
    fn elsewhere(self) -> &'static str {
        match (self.has(PLANS), self.has(LEVEL), self.has(SPACE)) {
            (true, false, false) if self.has(DRAFTING) => {
                msg!("This tool works in plans and drafting views: open one from the Project Browser.")
            }
            (true, false, false) => msg!("This tool works in plan views: open one from the Project Browser."),
            (true, true, false) => msg!("This tool works in plans, sections and elevations: open one from the Project Browser."),
            (true, false, true) => msg!("This tool works in plan and 3D views: open one from the Project Browser."),
            (true, true, true) => msg!("This tool works in plans, sections, elevations and 3D views: open one from the Project Browser."),
            (false, true, false) => msg!("This tool works in sections and elevations: open one from the Project Browser."),
            (false, true, true) => msg!("This tool works in sections, elevations and 3D views: open one from the Project Browser."),
            (false, false, true) => msg!("This tool works in 3D views: open one from the Project Browser."),
            (false, false, false) => msg!("This tool works on sheets and in drafting views: open one from the Project Browser."),
        }
    }
}

/// Where the tool in hand works.
pub(crate) fn views(app: &BimApp) -> Views {
    const ALL: Views = PLANS.and(LEVEL).and(SPACE).and(DRAFTING).and(SHEETS);
    /// What picks by the view's camera (`orbit/by_camera.rs`).
    const BY_CAMERA: Views = LEVEL.and(SPACE);
    const MODEL: Views = PLANS.and(LEVEL).and(SPACE);
    /// What draws on the view's own plane.
    const FLAT: Views = PLANS.and(LEVEL).and(DRAFTING);
    match &app.tool {
        // Level's elevation is typed in the Options Bar, whatever the view.
        Tool::Modify | Tool::Level | Tool::Paste => ALL,
        Tool::WallSweep | Tool::WallReveal | Tool::Fascia | Tool::Gutter | Tool::Downspout => BY_CAMERA,
        // Of a sweep or a fascia picked already, which a plan lights whether or not it draws it.
        Tool::SweepReturns { .. } | Tool::SweepWalls { .. } | Tool::FasciaSegments { .. } => MODEL,
        Tool::CurtainGrid { way: bimcraft_core::curtain::GridWay::Horizontal, .. } | Tool::CurtainSegment { .. } => BY_CAMERA,
        Tool::CurtainGrid { .. } => MODEL,
        // Pipes, ducts, cable trays and conduits are drawn in every view of the model.
        Tool::Run(..) if crate::route_draw::routes(&app.tool) => MODEL,
        Tool::AlignMaterial | Tool::Door | Tool::Window | Tool::Attach | Tool::JoinRoofs => MODEL,
        // A hanger goes on what is clicked under everything drawn over it.
        Tool::Fixture("hanger") => PLANS,
        Tool::Wall(_)
        | Tool::Column
        | Tool::Run(..)
        | Tool::Stand(_)
        | Tool::Fixture(_)
        | Tool::DormerCut
        | Tool::Connection(_)
        | Tool::SpecifyPoint
        | Tool::ModifySubElements
        | Tool::AddPoint
        | Tool::AddRemovePoint
        | Tool::AddSplitLine(_)
        | Tool::ToposolidPoints { .. }
        | Tool::LabelContours(..)
        | Tool::GroundHeight
        | Tool::InterpolatePoint(..)
        | Tool::Grade(..)
        | Tool::Excavate(..)
        | Tool::CurbEdges(_) => PLANS.and(SPACE),
        // Annotation symbols go on what is flat, detail items on what shows the building at its size.
        Tool::Component if app.placing_annotation().is_some() => FLAT.and(SHEETS),
        Tool::Component if app.placing_detail_item().is_some() => FLAT,
        // On a face, wherever one shows: anything else stands on what is under it, which a section doesn't say.
        Tool::Component if app.placing_on_a_face() => MODEL,
        Tool::Component => PLANS.and(SPACE),
        Tool::Move(_) | Tool::Copy(_) | Tool::Trim(_) | Tool::TrimTo { .. } | Tool::Dimension(..) => FLAT.and(SPACE),
        Tool::Array(_) | Tool::Demolish => MODEL,
        // In a section or an elevation Rotate turns a pattern picked, on a sheet its views and notes.
        Tool::Rotate { .. } => {
            let there = PLANS.and(SPACE).and(DRAFTING).and(SHEETS);
            if app.picked_pattern().is_some() { there.and(LEVEL) } else { there }
        }
        Tool::Mirror { .. } | Tool::Measure(_) => PLANS.and(SPACE).and(DRAFTING),
        Tool::Paint | Tool::Unpaint => BY_CAMERA,
        Tool::PickLevel => LEVEL,
        Tool::Text => FLAT.and(SHEETS),
        Tool::DetailLine(_) => FLAT,
        Tool::ExportRegion(_) => PLANS.and(LEVEL).and(SHEETS),
        Tool::Align(_) | Tool::Scale(_) | Tool::Spot | Tool::Tag | Tool::MaterialTag | Tool::Keynote | Tool::DetailView(_) => {
            PLANS.and(LEVEL)
        }
        Tool::Angular(_) | Tool::Round(..) | Tool::Split | Tool::Offset | Tool::Linework | Tool::DetailGroup | Tool::RepeatingDetail(_) => {
            PLANS.and(DRAFTING)
        }
        Tool::Table | Tool::Legend | Tool::NoteBlock => DRAFTING.and(SHEETS),
        Tool::GraphicLegend => DRAFTING,
        Tool::PickNewHost if app.rehosting_component() => PLANS.and(SPACE),
        // A sketch is held in the view it was begun in ([`BimApp::sketch_plan`]).
        Tool::SketchLine(_) | Tool::SketchPick | Tool::SketchPickRoof | Tool::Vertex { .. } => PLANS.and(SPACE).and(DRAFTING),
        Tool::PatternCorner(_)
        | Tool::PickNewHost
        | Tool::Soffit
        | Tool::Room
        | Tool::RoomSeparator(_)
        | Tool::Area
        | Tool::AreaWalls
        | Tool::Grid(_)
        | Tool::RevisionRegion(_)
        | Tool::ScopeBox(_)
        | Tool::ReferencePlane(_)
        | Tool::RotateNorth { .. }
        | Tool::Acquire
        | Tool::CutGeometry { .. }
        | Tool::JoinGeometry { .. }
        | Tool::ModelGroup
        | Tool::SpotSlope
        | Tool::SpotCoordinate(_)
        | Tool::NorthArrow
        | Tool::AnalysisLegend
        | Tool::IrrigationLegend
        | Tool::FramingCallout(_)
        | Tool::FramingTag
        | Tool::Section(_)
        | Tool::Elevation
        | Tool::Camera(_)
        | Tool::ConnectInto(_)
        | Tool::Member(_)
        | Tool::Truss(_)
        | Tool::TrussRun(_)
        | Tool::Stair(_)
        | Tool::Ramp(_)
        | Tool::Railing(_)
        | Tool::Roof
        | Tool::ExtrusionRoof(_)
        | Tool::Dormer
        | Tool::RoofEdge { .. }
        | Tool::Floor
        | Tool::Ceiling
        | Tool::Shaft(_)
        | Tool::Mass(_)
        | Tool::CeilingSlopes(_)
        | Tool::SlopeArrow(_) => PLANS,
    }
}

impl BimApp {
    /// Whether the tool in hand works in `sheet`.
    pub(crate) fn tool_works_in(&self, sheet: Sheet) -> bool {
        Views::of(sheet).is_some_and(|kind| views(self).has(kind))
    }

    /// Where the tool in hand works, said where `sheet` isn't one of them: what its prompt there and a click there say.
    pub(crate) fn tool_elsewhere(&self, sheet: Sheet) -> Option<&'static str> {
        let kind = Views::of(sheet)?;
        let there = views(self);
        if there.has(kind) {
            return None;
        }
        Some(match self.tool {
            Tool::WallSweep => msg!("Wall: Sweep places in a 3D view, a section or an elevation: open one and click a wall."),
            Tool::WallReveal => REVEAL_ELSEWHERE,
            Tool::Fascia => msg!("Roof: Fascia places in a 3D view, a section or an elevation: open one and click a roof's eave."),
            Tool::Gutter => msg!("Roof: Gutter places in a 3D view, a section or an elevation: open one and click a roof's eave."),
            Tool::Downspout => msg!("Roof: Downspout places in a 3D view, a section or an elevation: open one and click a gutter."),
            Tool::Component if kind == LEVEL && self.placing_on_work_plane() => {
                msg!("Choose Place on Face in the Options Bar to place it on a face here, or open a plan or a 3D view.")
            }
            Tool::Soffit => crate::SOFFIT_IN_PLAN,
            Tool::GraphicLegend => crate::LEGEND_IN_DRAFTING,
            _ => there.elsewhere(),
        })
    }

    /// A click in `sheet`, a view the tool in hand doesn't work in: says where it does. Whether it was one.
    pub(crate) fn click_elsewhere(&mut self, sheet: Sheet) -> bool {
        let said = self.tool_elsewhere(sheet);
        if let Some(text) = said {
            self.status = Status { text: t(text).into(), error: true, folders: Vec::new() };
        }
        said.is_some()
    }

    /// A click in `sheet` that nothing of the view's took: of a tool that doesn't work there, says where it does.
    pub(crate) fn click_unplaced(&mut self, sheet: Sheet) {
        if !self.click_elsewhere(sheet) {
            self.status = Status { text: t(NOTHING_HERE).into(), error: true, folders: Vec::new() };
        }
    }
}
