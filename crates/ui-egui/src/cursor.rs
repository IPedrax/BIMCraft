//! The pointer over a view while a tool is in hand: every tool says here how the pointer looks, in one list, so a new
//! tool cannot be added without saying it ([the desktop](../../../docs/areas/desktop.md#the-pointer-of-a-tool)).
//!
//! A tool's pointer is two things. Its shape is the system's own, so it moves with the hand and never a frame behind:
//! the arrow for a tool that picks what is drawn already, a crosshair for one that takes points, the text bar for one
//! that is typed into. Its symbol is the tool's own small icon, drawn beside the pointer on the view with a rim of the
//! view's ground round it, so the hand reads which tool it holds without looking at the ribbon.

use crate::icons::{self, Icon};
use crate::{BimApp, Sheet, Tool, draw, mep, style};
use egui::{CursorIcon, Id, LayerId, Order, Pos2, Rect, Ui, vec2};

/// The pointer's shape, one of the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pointer {
    /// The arrow: Modify, and every tool that picks an element, an edge or a face drawn already.
    Arrow,
    /// A crosshair: a tool that takes points, whether it draws through them or stands something at one.
    Cross,
    /// The text bar: a tool whose click opens something to type in.
    Text,
}

impl Pointer {
    /// The system's cursor of that shape.
    pub(crate) fn system(self) -> CursorIcon {
        match self {
            Pointer::Arrow => CursorIcon::Default,
            Pointer::Cross => CursorIcon::Crosshair,
            Pointer::Text => CursorIcon::Text,
        }
    }
}

/// How the pointer looks over a view while a tool is in hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub(crate) pointer: Pointer,
    /// The tool's small icon beside the pointer; none leaves the pointer bare.
    pub(crate) symbol: Option<Icon>,
}

impl Cursor {
    /// Modify's: the arrow, bare.
    pub(crate) const PLAIN: Cursor = Cursor { pointer: Pointer::Arrow, symbol: None };

    /// A tool that picks something drawn already: the arrow and the tool's symbol.
    pub(crate) const fn picks(symbol: Icon) -> Cursor {
        Cursor { pointer: Pointer::Arrow, symbol: Some(symbol) }
    }

    /// A tool that takes points: a crosshair and the tool's symbol.
    pub(crate) const fn points(symbol: Icon) -> Cursor {
        Cursor { pointer: Pointer::Cross, symbol: Some(symbol) }
    }

    /// A tool that is typed into where it is clicked: the text bar and the tool's symbol.
    pub(crate) const fn types(symbol: Icon) -> Cursor {
        Cursor { pointer: Pointer::Text, symbol: Some(symbol) }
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
/// From the pointer's tip to the symbol's top left corner: clear of the arrow's tail and of a crosshair's arms.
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

/// The pointer of `tool`. Every tool is named: a new one says here whether it picks, takes points or is typed into, and
/// which symbol it carries (its button's, so the hand holds what it pressed).
pub(crate) fn of(tool: &Tool) -> Cursor {
    use Cursor as C;
    match tool {
        Tool::Modify => C::PLAIN,
        // Building: points taken.
        Tool::Wall(_) => C::points(Icon::Wall),
        Tool::Door => C::points(Icon::Door),
        Tool::Window => C::points(Icon::Window),
        Tool::Column => C::points(Icon::Column),
        Tool::Stand("footing") => C::points(Icon::Footing),
        Tool::Stand(_) => C::points(Icon::Column),
        Tool::Run(category, _) => C::points(run(category)),
        Tool::Member(_) => C::points(Icon::Beam),
        Tool::Component => C::points(Icon::Component),
        Tool::Fixture(key) => C::points(mep::fixture(key).map_or(Icon::Component, |f| f.icon)),
        Tool::Stair(_) => C::points(Icon::Stair),
        Tool::Ramp(_) => C::points(Icon::Ramp),
        Tool::Railing(_) => C::points(Icon::Railing),
        Tool::Roof => C::points(Icon::Roof),
        Tool::ExtrusionRoof(_) => C::points(Icon::ExtrusionRoof),
        Tool::Soffit => C::points(Icon::Soffit),
        Tool::Floor => C::points(Icon::Floor),
        Tool::Shaft(_) => C::points(Icon::Shaft),
        Tool::Mass(_) => C::points(Icon::Mass),
        Tool::Room => C::points(Icon::Room),
        Tool::RoomSeparator(_) => C::points(Icon::RoomSeparator),
        Tool::Area => C::points(Icon::Area),
        Tool::Level => C::points(Icon::Level),
        Tool::Grid(_) => C::points(Icon::Grid),
        Tool::ScopeBox(_) => C::points(Icon::ScopeBox),
        Tool::ReferencePlane(_) => C::points(Icon::RefPlane),
        Tool::DetailGroup => C::points(Icon::DetailGroup),
        Tool::ModelGroup => C::points(Icon::ModelGroup),
        Tool::RepeatingDetail(_) => C::points(Icon::RepeatingDetail),
        Tool::ToposolidPoints { .. } => C::points(Icon::ToposolidPoints),
        // Drawing lines.
        Tool::DetailLine(_) | Tool::SketchLine(_) => C::points(Icon::Line),
        Tool::SlopeArrow(_) => C::points(Icon::SlopeArrow),
        Tool::AddPoint => C::points(Icon::AddPoint),
        Tool::AddSplitLine(_) => C::points(Icon::AddSplitLine),
        Tool::PatternCorner(_) => C::points(Icon::FillPatterns),
        // Views and what is written on them.
        Tool::Section(_) => C::points(Icon::Section),
        Tool::DetailView(_) => C::points(Icon::DetailView),
        Tool::Elevation => C::points(Icon::Elevation),
        Tool::Camera(_) => C::points(Icon::Camera),
        Tool::Measure(_) => C::points(Icon::Measure),
        Tool::Table => C::points(Icon::Schedule),
        Tool::Legend | Tool::AnalysisLegend | Tool::IrrigationLegend => C::points(Icon::Legend),
        Tool::GraphicLegend => C::points(Icon::GraphicLegend),
        Tool::NorthArrow => C::points(Icon::NorthArrow),
        Tool::Spot => C::points(Icon::Spot),
        Tool::SpotSlope => C::points(Icon::SpotSlope),
        Tool::SpotCoordinate(_) => C::points(Icon::SpotCoordinate),
        Tool::SpecifyPoint => C::points(Icon::Coordinates),
        Tool::ExportRegion(_) => C::points(Icon::Crop),
        Tool::LabelContours(..) => C::points(Icon::LabelContours),
        Tool::GroundHeight => C::points(Icon::TerrainData),
        Tool::InterpolatePoint(..) => C::points(Icon::AddPoint),
        Tool::Grade(..) => C::points(Icon::GradedRegion),
        Tool::Text | Tool::NoteBlock => C::types(Icon::Text),
        // Modify's tools that take points.
        Tool::Move(_) => C::points(Icon::Move),
        Tool::Copy(_) => C::points(Icon::Copy),
        Tool::Paste => C::points(Icon::Paste),
        Tool::Rotate { .. } => C::points(Icon::Rotate),
        Tool::RotateNorth { .. } => C::points(Icon::ProjectNorth),
        Tool::Scale(_) => C::points(Icon::Scale),
        Tool::Array(_) => C::points(Icon::Array),
        Tool::Mirror { draw: true, .. } => C::points(Icon::MirrorDraw),
        // Picking what is drawn already: the arrow.
        Tool::Mirror { draw: false, .. } => C::picks(Icon::MirrorPick),
        Tool::PickNewHost => C::picks(Icon::Wall),
        Tool::WallSweep => C::picks(Icon::WallSweep),
        Tool::WallReveal => C::picks(Icon::WallReveal),
        Tool::Fascia => C::picks(Icon::Fascia),
        Tool::Gutter => C::picks(Icon::Gutter),
        Tool::Downspout => C::picks(Icon::Downspout),
        Tool::SweepReturns { .. } => C::picks(Icon::SweepReturns),
        Tool::SweepWalls { .. } | Tool::FasciaSegments { .. } => C::picks(Icon::SweepAddRemove),
        Tool::AreaWalls | Tool::SketchPick => C::picks(Icon::PickWalls),
        Tool::SketchPickRoof => C::picks(Icon::PickRoofEdges),
        Tool::CurtainGrid { way: bimcraft_core::curtain::GridWay::Horizontal, .. } => C::picks(Icon::CurtainGridHorizontal),
        Tool::CurtainGrid { .. } => C::picks(Icon::CurtainGridVertical),
        Tool::CurtainSegment { .. } => C::picks(Icon::CurtainSegment),
        Tool::PickLevel => C::picks(Icon::Level),
        Tool::Acquire => C::picks(Icon::Coordinates),
        Tool::Align(_) => C::picks(Icon::Align),
        Tool::Trim(_) => C::picks(Icon::Trim),
        Tool::TrimTo { many: false, .. } => C::picks(Icon::TrimSingle),
        Tool::TrimTo { many: true, .. } => C::picks(Icon::TrimMultiple),
        Tool::Vertex { delete: false } => C::picks(Icon::AddVertex),
        Tool::Vertex { delete: true } => C::picks(Icon::DeleteVertex),
        // A craft knife, not the button's two pieces: beside the pointer the blade says where the cut falls.
        Tool::Split => C::picks(Icon::CraftKnife),
        Tool::CutGeometry { uncut: false, .. } => C::picks(Icon::CutGeometry),
        Tool::CutGeometry { uncut: true, .. } => C::picks(Icon::UncutGeometry),
        Tool::JoinGeometry { mode, .. } => C::picks(match mode {
            crate::JoinMode::Join => Icon::JoinGeometry,
            crate::JoinMode::Switch => Icon::SwitchJoinOrder,
            crate::JoinMode::Unjoin => Icon::UnjoinGeometry,
        }),
        Tool::Offset => C::picks(Icon::Offset),
        Tool::Demolish => C::picks(Icon::Demolish),
        Tool::Linework => C::picks(Icon::Linework),
        Tool::Paint => C::picks(Icon::Paint),
        Tool::Unpaint => C::picks(Icon::Unpaint),
        Tool::Dimension(..) => C::picks(Icon::Dimension),
        Tool::Angular(_) => C::picks(Icon::Angular),
        Tool::Round(kind, _) => C::picks(match kind {
            bimcraft_core::model::DimKind::Diameter => Icon::Diameter,
            bimcraft_core::model::DimKind::ArcLength => Icon::ArcLength,
            _ => Icon::Radial,
        }),
        Tool::Tag | Tool::FramingTag | Tool::FramingCallout(_) => C::picks(Icon::Tag),
        Tool::MaterialTag => C::picks(Icon::MaterialTag),
        Tool::Keynote => C::picks(Icon::Keynote),
        Tool::Excavate(..) => C::picks(Icon::Excavate),
        Tool::CurbEdges(_) => C::picks(Icon::Curb),
        Tool::ConnectInto(_) => C::picks(Icon::Connector),
        Tool::Dormer => C::picks(Icon::Dormer),
        Tool::RoofEdge { slopes: true } => C::picks(Icon::DefineSlope),
        Tool::RoofEdge { slopes: false } => C::picks(Icon::GableEdge),
        Tool::JoinRoofs => C::picks(Icon::JoinRoofs),
        Tool::Attach => C::picks(Icon::Attach),
        Tool::Ceiling => C::picks(Icon::Ceiling),
        Tool::ModifySubElements => C::picks(Icon::ModifySubElements),
        Tool::AddRemovePoint => C::picks(Icon::AddRemovePoint),
    }
}

impl BimApp {
    /// The pointer of the tool in hand: [`of`] it, a line tool carrying the shape the Draw panel has picked.
    pub(crate) fn tool_cursor(&self) -> Cursor {
        match self.tool {
            Tool::DetailLine(_) | Tool::SketchLine(_) => Cursor::points(draw::icon(self.shape())),
            _ => of(&self.tool),
        }
    }

    /// The tool's pointer over the active view, called once the view has drawn: the system's cursor takes the tool's shape
    /// and the tool's symbol is drawn beside it. Whatever the view put under the pointer keeps its own cursor (a grip's
    /// hand, a region's crosshair) and no symbol, since there the click is its own and not the tool's.
    pub(crate) fn show_tool_cursor(&mut self, ui: &Ui) {
        self.pointer_shown = None;
        if self.passive || !self.canvas.over_view {
            return;
        }
        let cursor = self.tool_cursor();
        if cursor == Cursor::PLAIN || ui.ctx().output(|o| o.cursor_icon) != CursorIcon::Default {
            return;
        }
        let Some(at) = ui.input(|i| i.pointer.hover_pos()) else { return };
        ui.ctx().set_cursor_icon(cursor.pointer.system());
        let place = cursor.symbol.filter(|_| self.tool_symbol).map(|icon| (icon, Rect::from_min_size(at + OFFSET, vec2(SYMBOL, SYMBOL))));
        if let Some((icon, rect)) = place {
            // On a sheet the ground is the desk round the paper or the paper, both light enough for the panels' ink.
            let (ink, ground) = match self.sheet {
                Sheet::Paper(_) => (style::lit_pal(true).text, style::lit_pal(true).surface),
                _ => (style::canvas_pal().text, self.backdrop()),
            };
            let painter = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("tool-symbol"))).with_clip_rect(self.view_rect);
            paint_symbol(&painter, icon, rect, ink, ground);
        }
        self.pointer_shown = Some(Shown { cursor, symbol: place.map(|(_, rect)| rect) });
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
pub(crate) fn symbol_rect(at: Pos2) -> Rect {
    Rect::from_min_size(at + OFFSET, vec2(SYMBOL, SYMBOL))
}
