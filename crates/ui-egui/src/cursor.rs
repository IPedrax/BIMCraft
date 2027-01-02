//! The pointer over a view while a tool is in hand: every tool says here how the pointer looks, in one list, so a new
//! tool cannot be added without saying it ([the desktop](../../../docs/areas/desktop.md#the-pointer-of-a-tool)).
//!
//! - A tool with a symbol of its own keeps the system's arrow, and its small icon is drawn beside the pointer on the view,
//!   with a rim of the view's ground round it: the hand reads which tool it holds without looking at the ribbon.
//! - A tool a symbol would only repeat (a section's line draws a section's mark) or that has none shows the crosshair
//!   with a dot at its middle, alone: the sign that a tool is ready.
//! - A tool that cuts shows the craft knife, alone, the tip of its blade the point that clicks.
//!
//! The crosshair and the knife are pictures of our own (`cursor/image.rs`) handed to the system as real cursors, so they
//! move with the hand as the arrow does and look the same on every system; where a window cannot take a picture, the
//! system's own crosshair stands in.

pub(crate) mod image;

use crate::icons::{self, Icon};
use crate::{BimApp, Sheet, Tool, mep, style};
use egui::{CursorIcon, Id, LayerId, Order, Rect, Ui, vec2};
pub(crate) use image::Picture;

/// How the pointer looks over a view while a tool is in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cursor {
    /// Modify's: the system's arrow, bare.
    Plain,
    /// The system's arrow and the tool's small icon beside it.
    Symbol(Icon),
    /// The crosshair with its dot, alone.
    Cross,
    /// The craft knife, alone.
    Knife,
}

impl Cursor {
    /// The picture that is the whole pointer, when one is.
    pub(crate) fn picture(self) -> Option<Picture> {
        match self {
            Cursor::Cross => Some(Picture::Cross),
            Cursor::Knife => Some(Picture::Knife),
            Cursor::Plain | Cursor::Symbol(_) => None,
        }
    }
}

/// What the pointer showed over the view this frame, for the tests and whoever asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) cursor: Cursor,
    /// Where the symbol was drawn, when it was.
    pub(crate) symbol: Option<Rect>,
}

/// The symbol's side on screen, in points: the icons' compact drawing.
pub(crate) const SYMBOL: f32 = 16.0;
/// From the pointer's tip to the symbol's top left corner: clear of the arrow's tail.
pub(crate) const OFFSET: egui::Vec2 = vec2(13.0, 15.0);

/// The run tools' symbols, by the category the tool draws.
fn run(category: &str) -> Icon {
    match category {
        "pipe" | "irrigationpipe" => Icon::Pipe,
        "duct" => Icon::Duct,
        "conduit" => Icon::Conduit,
        "cabletray" => Icon::CableTray,
        "wire" => Icon::Wire,
        "cable" => Icon::Cabling,
        "downconductor" => Icon::DownConductor,
        "groundconductor" => Icon::GroundConductor,
        "curb" => Icon::Curb,
        "stripfooting" => Icon::WallFooting,
        _ => Icon::Beam,
    }
}

/// The pointer of `tool`. Every tool is named: a new one says here whether it carries a symbol (its button's, so the hand
/// holds what it pressed), shows the bare crosshair, or cuts.
pub(crate) fn of(tool: &Tool) -> Cursor {
    use Cursor::{Cross, Knife, Plain, Symbol as S};
    match tool {
        Tool::Modify => Plain,
        // What cuts: the knife.
        Tool::Split | Tool::SweepReturns { .. } => Knife,
        // What a symbol would only repeat, since what the tool draws is the symbol (a view's mark, a datum, a line), and
        // what has none of its own: the crosshair alone.
        Tool::Section(_)
        | Tool::DetailView(_)
        | Tool::Elevation
        | Tool::Camera(_)
        | Tool::Level
        | Tool::Grid(_)
        | Tool::RevisionRegion(_)
        | Tool::ScopeBox(_)
        | Tool::ReferencePlane(_)
        | Tool::Measure(_)
        | Tool::DetailLine(_)
        | Tool::SketchLine(_)
        | Tool::RoomSeparator(_)
        | Tool::Spot
        | Tool::SpotSlope
        | Tool::SpotCoordinate(_)
        | Tool::Shaft(_)
        | Tool::Mass(_)
        | Tool::ToposolidPoints { .. }
        | Tool::Table
        | Tool::Legend
        | Tool::GraphicLegend
        | Tool::NoteBlock
        | Tool::AnalysisLegend
        | Tool::IrrigationLegend
        | Tool::NorthArrow
        | Tool::SpecifyPoint
        | Tool::ExportRegion(_)
        | Tool::PatternCorner(_)
        | Tool::LabelContours(..)
        | Tool::GroundHeight
        | Tool::InterpolatePoint(..)
        | Tool::Grade(..)
        | Tool::SlopeArrow(_)
        | Tool::AddPoint
        | Tool::AddSplitLine(_) => Cross,
        // Building.
        Tool::Wall(_) => S(Icon::Wall),
        Tool::Door => S(Icon::Door),
        Tool::Window => S(Icon::Window),
        Tool::Column => S(Icon::Column),
        Tool::Stand("footing") => S(Icon::Footing),
        Tool::Stand(_) => S(Icon::Column),
        Tool::Run(category, _) => S(run(category)),
        Tool::Member(_) => S(Icon::Beam),
        Tool::Truss(_) | Tool::TrussRun(_) => S(Icon::Truss),
        Tool::Component => S(Icon::Component),
        Tool::Fixture(key) => S(mep::fixture(key).map_or(Icon::Component, |f| f.icon)),
        Tool::Stair(_) => S(Icon::Stair),
        Tool::Ramp(_) => S(Icon::Ramp),
        Tool::Railing(_) => S(Icon::Railing),
        Tool::Roof => S(Icon::Roof),
        Tool::ExtrusionRoof(_) => S(Icon::ExtrusionRoof),
        Tool::Soffit => S(Icon::Soffit),
        Tool::Floor => S(Icon::Floor),
        Tool::Ceiling => S(Icon::Ceiling),
        Tool::Room => S(Icon::Room),
        Tool::Area => S(Icon::Area),
        Tool::Dormer => S(Icon::Dormer),
        Tool::DormerCut => S(Icon::DormerCut),
        Tool::AlignMaterial => S(Icon::Align),
        Tool::DetailGroup => S(Icon::DetailGroup),
        Tool::ModelGroup => S(Icon::ModelGroup),
        Tool::RepeatingDetail(_) => S(Icon::RepeatingDetail),
        Tool::WallSweep => S(Icon::WallSweep),
        Tool::WallReveal => S(Icon::WallReveal),
        Tool::Fascia => S(Icon::Fascia),
        Tool::Gutter => S(Icon::Gutter),
        Tool::Downspout => S(Icon::Downspout),
        Tool::SweepWalls { .. } | Tool::FasciaSegments { .. } => S(Icon::SweepAddRemove),
        Tool::AreaWalls | Tool::SketchPick => S(Icon::PickWalls),
        Tool::SketchPickRoof => S(Icon::PickRoofEdges),
        Tool::CurtainGrid { way: bimcraft_core::curtain::GridWay::Horizontal, .. } => S(Icon::CurtainGridHorizontal),
        Tool::CurtainGrid { .. } => S(Icon::CurtainGridVertical),
        Tool::CurtainSegment { .. } => S(Icon::CurtainSegment),
        Tool::Excavate(..) => S(Icon::Excavate),
        Tool::CurbEdges(_) => S(Icon::Curb),
        Tool::ConnectInto(_) => S(Icon::Connector),
        Tool::RoofEdge { slopes: true } | Tool::CeilingSlopes(_) => S(Icon::DefineSlope),
        Tool::RoofEdge { slopes: false } => S(Icon::GableEdge),
        Tool::JoinRoofs => S(Icon::JoinRoofs),
        Tool::Attach => S(Icon::Attach),
        Tool::ModifySubElements => S(Icon::ModifySubElements),
        Tool::AddRemovePoint => S(Icon::AddRemovePoint),
        // Modify's tools.
        Tool::Move(_) => S(Icon::Move),
        Tool::Copy(_) => S(Icon::Copy),
        Tool::Paste => S(Icon::Paste),
        Tool::PickLevel => S(Icon::Paste),
        Tool::Rotate { .. } => S(Icon::Rotate),
        Tool::RotateNorth { .. } => S(Icon::ProjectNorth),
        Tool::Acquire => S(Icon::Coordinates),
        Tool::Scale(_) => S(Icon::Scale),
        Tool::Array(_) => S(Icon::Array),
        Tool::Mirror { draw: true, .. } => S(Icon::MirrorDraw),
        Tool::Mirror { draw: false, .. } => S(Icon::MirrorPick),
        Tool::PickNewHost => S(Icon::Wall),
        Tool::Align(_) => S(Icon::Align),
        Tool::Trim(_) => S(Icon::Trim),
        Tool::TrimTo { many: false, .. } => S(Icon::TrimSingle),
        Tool::TrimTo { many: true, .. } => S(Icon::TrimMultiple),
        Tool::Vertex { delete: false } => S(Icon::AddVertex),
        Tool::Vertex { delete: true } => S(Icon::DeleteVertex),
        Tool::CutGeometry { uncut: false, .. } => S(Icon::CutGeometry),
        Tool::CutGeometry { uncut: true, .. } => S(Icon::UncutGeometry),
        Tool::JoinGeometry { mode, .. } => S(match mode {
            crate::JoinMode::Join => Icon::JoinGeometry,
            crate::JoinMode::Switch => Icon::SwitchJoinOrder,
            crate::JoinMode::Unjoin => Icon::UnjoinGeometry,
        }),
        Tool::Offset => S(Icon::Offset),
        Tool::Demolish => S(Icon::Demolish),
        Tool::Linework => S(Icon::Linework),
        Tool::Paint => S(Icon::Paint),
        Tool::Unpaint => S(Icon::Unpaint),
        // What is written on a view.
        Tool::Dimension(..) => S(Icon::Dimension),
        Tool::Angular(_) => S(Icon::Angular),
        Tool::Round(kind, _) => S(match kind {
            bimcraft_core::model::DimKind::Diameter => Icon::Diameter,
            bimcraft_core::model::DimKind::ArcLength => Icon::ArcLength,
            _ => Icon::Radial,
        }),
        Tool::Text => S(Icon::Text),
        Tool::Tag | Tool::FramingTag | Tool::FramingCallout(_) => S(Icon::Tag),
        Tool::MaterialTag => S(Icon::MaterialTag),
        Tool::Keynote => S(Icon::Keynote),
    }
}

impl BimApp {
    /// The pointer of the tool in hand.
    pub(crate) fn tool_cursor(&self) -> Cursor {
        of(&self.tool)
    }

    /// The tool's pointer over the active view, called once the view has drawn. Whatever the view put under the pointer
    /// keeps its own cursor (a grip's hand, a region's crosshair) and no symbol, since there the click is its own and not
    /// the tool's.
    pub(crate) fn show_tool_cursor(&mut self, ui: &Ui) {
        // Another view of a split or tiled window draws with nothing of the hand: it leaves the active view's pointer be,
        // whichever of them draws last.
        if self.passive {
            return;
        }
        self.pointer_shown = None;
        // A picture stays the window's cursor until it is taken back.
        ui.ctx().set_cursor_image(None);
        if !self.canvas.over_view {
            return;
        }
        // The eyedropper's and the syringe's keys say whose the click is, whatever the tool.
        let transfer = self.transfer_keys(ui.input(|i| i.modifiers));
        let cursor = transfer.map_or_else(|| self.tool_cursor(), |t| Cursor::Symbol(t.icon()));
        if cursor == Cursor::Plain || ui.ctx().output(|o| o.cursor_icon) != CursorIcon::Default {
            return;
        }
        let Some(at) = ui.input(|i| i.pointer.hover_pos()) else { return };
        let mut place = None;
        match cursor {
            Cursor::Plain => {}
            Cursor::Cross | Cursor::Knife => {
                // The system's own crosshair where the window takes no picture (a floating view's, the window drawn on
                // the processor).
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                if let Some(picture) = cursor.picture() {
                    let scale = ui.ctx().native_pixels_per_point().unwrap_or_else(|| ui.ctx().pixels_per_point());
                    ui.ctx().set_cursor_image(Some(self.pointer_pictures.get(picture, scale)));
                }
            }
            Cursor::Symbol(icon) if self.tool_symbol || transfer.is_some() => {
                let rect = Rect::from_min_size(at + OFFSET, vec2(SYMBOL, SYMBOL));
                // On a sheet the ground is the desk round the paper or the paper, both light enough for the panels' ink.
                let (ink, ground) = match self.sheet {
                    Sheet::Paper(_) => (style::lit_pal(true).text, style::lit_pal(true).surface),
                    _ => (style::canvas_pal().text, self.backdrop()),
                };
                let layer = LayerId::new(Order::Tooltip, Id::unique("tool-symbol"));
                paint_symbol(&ui.ctx().layer_painter(layer).with_clip_rect(self.view_rect), icon, rect, ink, ground);
                place = Some(rect);
            }
            Cursor::Symbol(_) => {}
        }
        self.pointer_shown = Some(Shown { cursor, symbol: place });
    }

    /// What the pointer showed over the view this frame.
    #[cfg(test)]
    pub(crate) fn pointer_shown(&self) -> Option<Shown> {
        self.pointer_shown
    }
}

/// `icon` in `ink` with a rim of `ground` round its lines, so it reads over whatever the view draws under it.
pub(crate) fn paint_symbol(painter: &egui::Painter, icon: Icon, rect: Rect, ink: egui::Color32, ground: egui::Color32) {
    let px = 1.0 / painter.pixels_per_point().max(1.0);
    let rim = px.max(1.0);
    for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
        icons::paint(painter, icon, rect.translate(vec2(dx * rim, dy * rim)), ground);
    }
    icons::paint(painter, icon, rect, ink);
}

/// Where the symbol stands for a pointer at `at`.
#[cfg(test)]
pub(crate) fn symbol_rect(at: egui::Pos2) -> Rect {
    Rect::from_min_size(at + OFFSET, vec2(SYMBOL, SYMBOL))
}
