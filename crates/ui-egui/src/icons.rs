//! BIMCraft's icon catalog. The desktop paints the large SVG above 19 points, shaded in the accent
//! and greys with its hue (`colours`), and the separately drawn compact SVG at smaller sizes, in the
//! caller's ink. The original 24-point outlines are also available to clients of the geometry API
//! and the JSON catalog exporter.

mod colours;
mod svg;

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::f32::consts::TAU;

/// Stroke of the original 24-point outline catalog.
pub const STROKE_WIDTH: f32 = 1.5;
/// An icon this wide or narrower is drawn compact (the DTG's 20 px control size is compact too).
pub const COMPACT_SIDE: f32 = 20.0;

macro_rules! icon_names {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { $($name),* }
        impl Icon {
            pub const ALL: &'static [Self] = &[$(Self::$name),*];
            /// Editable artwork used by the desktop and the SVG catalog exporter.
            pub const fn svg(self, compact: bool) -> &'static str {
                match (self, compact) {
                    $((Self::$name, true) => include_str!(concat!("../assets/icons/16/", stringify!($name), ".svg")),
                      (Self::$name, false) => include_str!(concat!("../assets/icons/32/", stringify!($name), ".svg")),)*
                }
            }
            pub const fn name(self) -> &'static str {
                match self { $(Self::$name => stringify!($name)),* }
            }
        }
    };
}

icon_names! {
    Modify,
    Wall,
    CurtainWall,
    WallSweep,
    WallReveal,
    Fascia,
    Gutter,
    Soffit,
    Downspout,
    SweepHorizontal,
    SweepVertical,
    SweepRestart,
    RevealVertical,
    RevealRestart,
    SweepAddRemove,
    SweepReturns,
    CutVertical,
    CutHorizontal,
    CutPerpendicular,
    Door,
    Window,
    Room,
    RoomSeparator,
    AreaPlan,
    AreaLine,
    Area,
    ExteriorWalls,
    Level,
    Grid,
    BackgroundGrid,
    Undo,
    Redo,
    Open,
    Save,
    Fit,
    ZoomIn,
    ZoomOut,
    ZoomRegion,
    ZoomPrevious,
    ThinLines,
    Schedule,
    CloseInactive,
    Tile,
    DockAll,
    Interface,
    Properties,
    TypeProperties,
    Delete,
    Edit,
    Filter,
    Close,
    Plan,
    Move,
    Copy,
    Paste,
    Cut,
    CopyClipboard,
    Rotate,
    Scale,
    Array,
    ArrayRadial,
    ArrayMatrix,
    ArrayPath,
    ArrayElevate,
    MirrorPick,
    MirrorDraw,
    Align,
    Offset,
    Trim,
    Split,
    CutGeometry,
    UncutGeometry,
    BringToFront,
    SendToBack,
    JoinGeometry,
    SwitchJoinOrder,
    UnjoinGeometry,
    JoinRoofs,
    UnjoinRoofs,
    Dimension,
    Tag,
    MaterialTag,
    Keynote,
    Keynotes,
    TagAll,
    ArrangeTags,
    CheckTags,
    Spelling,
    View3D,
    Section,
    DetailView,
    DraftingView,
    ScopeBox,
    Elevation,
    Camera,
    Sheet,
    PlaceView,
    Column,
    Beam,
    Rebar,
    CutPlan,
    Frame,
    Unframe,
    FramingSystem,
    PlaceMember,
    Truss,
    Footing,
    WallFooting,
    Pipe,
    PipeSettings,
    Duct,
    Hanger,
    Fixture,
    Fitting,
    Accessory,
    Conduit,
    CableTray,
    Wire,
    Equipment,
    Device,
    Luminaire,
    AirTerminal,
    DownConductor,
    Electrode,
    InspectionBox,
    GroundConductor,
    DataOutlet,
    VoiceOutlet,
    Rack,
    PatchPanel,
    Cabling,
    Stair,
    Roof,
    Theme,
    Text,
    Spot,
    Coordinates,
    ProjectNorth,
    SpotSlope,
    SpotCoordinate,
    NorthArrow,
    ConvertLines,
    Angular,
    Radial,
    Linear,
    Diameter,
    ArcLength,
    Crop,
    AnnotationCrop,
    Units,
    Line,
    ReferenceLine,
    Arc,
    Flip,
    FlipArrow,
    Attach,
    Detach,
    EditProfile,
    ResetProfile,
    Ai,
    Floor,
    WorkPlane,
    RefPlane,
    Ceiling,
    Shaft,
    Mass,
    FromMap,
    Shell,
    Toposolid,
    ToposolidPoints,
    Subdivide,
    SlopeArrow,
    ExtendIntoWall,
    DefineSlope,
    PickWalls,
    PickRoofEdges,
    ModifySubElements,
    AddPoint,
    AddRemovePoint,
    AddSplitLine,
    ResetShape,
    Ramp,
    Railing,
    ExtrusionRoof,
    RoofByFace,
    Dormer,
    DormerCut,
    GableEdge,
    Materials,
    Component,
    LoadFamily,
    InsertFamily,
    Link,
    PointCloud,
    ImportCad,
    ImportIfc,
    ImportMesh,
    Pdf,
    Image,
    LinkCad,
    Parameters,
    KeyTables,
    ProjectInfo,
    Classify,
    Measure,
    Snaps,
    Visibility,
    Template,
    Phasing,
    Options,
    SelectById,
    IdsOfSelection,
    Demolish,
    Paint,
    Unpaint,
    Favorite,
    StarterLibrary,
    FamilyEditor,
    TempHide,
    Reveal,
    Fly,
    Settings,
    Dock,
    Minimize,
    FullScreen,
    ExitFullScreen,
    Expand,
    Search,
    Legend,
    GraphicLegend,
    Home,
    NewFile,
    Code,
    Plugins,
    Check,
    Keyboard,
    Back,
    LineWeights,
    ObjectStyles,
    Rectangle,
    FilledRegion,
    MaskingRegion,
    FillPatterns,
    AnnotationSettings,
    LinePatterns,
    Halftone,
    Circle,
    Inscribed,
    Circumscribed,
    CentreArc,
    TangentArc,
    Landing,
    TreadLock,
    StairFromTop,
    StairCheck,
    StairNumber,
    StairDimension,
    StairSketch,
    StairLevels,
    Fillet,
    Spline,
    FitSpline,
    Ellipse,
    PartialEllipse,
    Polyline,
    PickLines,
    OtherFace,
    Eyedropper,
    Syringe,
    JoinPolyline,
    ExplodePolyline,
    CurtainGridVertical,
    CurtainGridHorizontal,
    CurtainSegment,
    TrimSingle,
    TrimMultiple,
    Insulation,
    RevisionCloud,
    Linework,
    DetailGroup,
    CreateGroup,
    ModelGroup,
    EditGroup,
    Ungroup,
    ExcludeMember,
    RestoreExcluded,
    AddToGroup,
    RemoveFromGroup,
    RepeatingDetail,
    PickFaces,
    AddVertex,
    DeleteVertex,
    ConvertSpline,
    PointElement,
    MakeAdaptive,
    CreateForm,
    Extrusion,
    Blend,
    Revolve,
    Sweep,
    SweptBlend,
    ModelByCode,
    VoidForms,
    ModelText,
    Connector,
    ShowWorkPlane,
    FamilyTypes,
    LoadIntoProject,
    LoadIntoProjectClose,
    DragOnSelection,
    Cowork,
    Script,
    Player,
    Reload,
    Stop,
    Pin,
    Unpin,
    DecreaseIndent,
    IncreaseIndent,
    TerrainAnalysis,
    Scatter,
    PlantingArea,
    Hedge,
    Creeper,
    Season,
    GroundFromCloud,
    SiteCheck,
    TerrainData,
    PlantsIn3d,
    Sprinkler,
    NumberElements,
    StepWalls,
    LabelContours,
    FlatContours,
    Excavate,
    Hardscape,
    Curb,
    RemoveExcavation,
    GradedRegion,
    Toposurface,
    Tree,
    SchedFields,
    SchedCalculated,
    SchedFilter,
    SchedSorting,
    SchedFormatting,
    SchedFormatUnits,
    SchedAppearance,
    SchedInsertColumn,
    SchedRemoveColumn,
    SchedRename,
    SchedMoveLeft,
    SchedMoveRight,
    SchedWidth,
    SchedHide,
    SchedUnhideAll,
    SchedShowHidden,
    SchedFreeze,
    SchedTotal,
    SchedSortAscending,
    SchedSortDescending,
    SchedKeepValue,
    SchedLeaveOutValue,
    SchedClearFilters,
    SchedItemize,
    SchedRooms,
    SchedDeleteRow,
    SchedGroupHeadings,
    SchedUngroupHeadings,
    SchedOnSheet,
    SchedAlignLeft,
    SchedAlignCenter,
    SchedAlignRight,
    SchedTextType,
    SchedBorders,
    SchedConditional,
    SchedResetColumn,
    SchedHighlight,
    SchedSelectedOnly,
    SchedSpreadsheet,
    SchedCheck,
    SchedCompare,
    SchedEditGraphic,
    SchedHeadingsSide,
    SchedRowStyle,
    SchedColumnStyle,
    SchedCellStyle,
    SchedClearStyles,
    SchedRowNumbers,
}

/// One contour of the original outline catalog in 24-point grid coordinates.
#[derive(Clone, Debug)]
pub struct Outline {
    pub points: Vec<Pos2>,
    pub closed: bool,
}

/// All contours of the selected drawing, in the 24 pt design space.
pub fn outlines(icon: Icon, compact: bool) -> Vec<Outline> {
    let mut g = Glyph::default();
    match icon {
        // The schedules' Modify tab.
        Icon::SchedFields => {
            // The fields a schedule shows: a list of them, each ticked.
            g.closed(&[(3.0, 3.5), (7.0, 3.5), (7.0, 7.5), (3.0, 7.5)]);
            g.line(&[(10.0, 5.5), (21.0, 5.5)]);
            g.closed(&[(3.0, 10.0), (7.0, 10.0), (7.0, 14.0), (3.0, 14.0)]);
            g.line(&[(10.0, 12.0), (21.0, 12.0)]);
            g.closed(&[(3.0, 16.5), (7.0, 16.5), (7.0, 20.5), (3.0, 20.5)]);
            g.line(&[(10.0, 18.5), (17.0, 18.5)]);
        }
        Icon::SchedCalculated => {
            // A calculated value: a cell with an equals sign, under its heading.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(8.0, 12.5), (16.0, 12.5)]);
            g.line(&[(8.0, 16.0), (16.0, 16.0)]);
            if !compact {
                g.line(&[(3.0, 8.5), (21.0, 8.5)]);
            }
        }
        Icon::SchedFilter => {
            // Which rows a schedule lists: its rows, and a funnel over them.
            g.line(&[(3.0, 4.0), (21.0, 4.0)]);
            g.line(&[(3.0, 8.5), (9.0, 8.5)]);
            g.line(&[(3.0, 13.0), (9.0, 13.0)]);
            g.closed(&[(11.0, 9.0), (21.4, 9.0), (17.5, 14.0), (17.5, 19.0), (14.9, 21.0), (14.9, 14.0)]);
            if !compact {
                g.line(&[(3.0, 17.5), (9.0, 17.5)]);
            }
        }
        Icon::SchedSorting => {
            // Sorting and grouping: rows stepped in under their groups.
            g.line(&[(3.0, 4.5), (16.0, 4.5)]);
            g.line(&[(8.0, 9.0), (21.0, 9.0)]);
            g.line(&[(3.0, 16.0), (16.0, 16.0)]);
            g.line(&[(8.0, 20.5), (21.0, 20.5)]);
            if !compact {
                g.line(&[(8.0, 13.0), (21.0, 13.0)]);
                g.line(&[(4.5, 7.0), (4.5, 11.0)]);
            }
        }
        Icon::SchedFormatting => {
            // Formatting: a table with one of its columns picked out.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(9.0, 4.0), (15.0, 4.0), (15.0, 20.0), (9.0, 20.0)]);
            g.line(&[(3.0, 9.0), (21.0, 9.0)]);
        }
        Icon::SchedFormatUnits => {
            // The format of a column's numbers: 0.0 over a ruler.
            g.closed(&[(3.0, 3.5), (8.5, 3.5), (8.5, 11.5), (3.0, 11.5)]);
            g.line(&[(11.5, 11.5), (12.5, 11.5)]);
            g.closed(&[(15.5, 3.5), (21.0, 3.5), (21.0, 11.5), (15.5, 11.5)]);
            g.closed(&[(2.5, 15.0), (21.4, 15.0), (21.4, 20.5), (2.5, 20.5)]);
            g.line(&[(7.0, 15.0), (7.0, 17.5)]);
            g.line(&[(12.0, 15.0), (12.0, 17.5)]);
            g.line(&[(17.0, 15.0), (17.0, 17.5)]);
        }
        Icon::SchedAppearance => {
            // Appearance: a table and a drop of colour.
            g.closed(&[(2.5, 3.0), (16.5, 3.0), (16.5, 14.0), (2.5, 14.0)]);
            g.line(&[(2.5, 7.0), (16.5, 7.0)]);
            g.closed(&[(18.0, 10.5), (21.3, 16.0), (21.0, 19.6), (18.0, 21.4), (15.0, 19.6), (14.7, 16.0)]);
        }
        Icon::SchedInsertColumn => {
            // A column put in: a column and a plus beside it.
            g.closed(&[(3.0, 3.0), (9.0, 3.0), (9.0, 21.0), (3.0, 21.0)]);
            g.line(&[(12.0, 12.0), (21.0, 12.0)]);
            g.line(&[(16.5, 7.5), (16.5, 16.5)]);
            if !compact {
                g.line(&[(3.0, 8.0), (9.0, 8.0)]);
            }
        }
        Icon::SchedRemoveColumn => {
            // A column taken out: a column and a cross beside it.
            g.closed(&[(3.0, 3.0), (9.0, 3.0), (9.0, 21.0), (3.0, 21.0)]);
            g.line(&[(12.9, 8.4), (20.1, 15.6)]);
            g.line(&[(20.1, 8.4), (12.9, 15.6)]);
            if !compact {
                g.line(&[(3.0, 8.0), (9.0, 8.0)]);
            }
        }
        Icon::SchedRename => {
            // A heading renamed: a heading with a text cursor in it.
            g.closed(&[(2.5, 6.5), (21.4, 6.5), (21.4, 14.5), (2.5, 14.5)]);
            g.line(&[(13.0, 3.0), (17.0, 3.0)]);
            g.line(&[(15.0, 3.0), (15.0, 18.0)]);
            g.line(&[(13.0, 18.0), (17.0, 18.0)]);
            g.line(&[(5.5, 10.5), (11.0, 10.5)]);
            if !compact {
                g.line(&[(4.0, 21.0), (20.0, 21.0)]);
            }
        }
        Icon::SchedMoveLeft => {
            // A column moved left.
            g.closed(&[(14.5, 3.0), (20.5, 3.0), (20.5, 21.0), (14.5, 21.0)]);
            g.line(&[(11.5, 12.0), (3.0, 12.0)]);
            g.line(&[(7.0, 8.0), (3.0, 12.0), (7.0, 16.0)]);
            if !compact {
                g.line(&[(14.5, 8.0), (20.5, 8.0)]);
            }
        }
        Icon::SchedMoveRight => {
            // A column moved right.
            g.closed(&[(3.5, 3.0), (9.5, 3.0), (9.5, 21.0), (3.5, 21.0)]);
            g.line(&[(12.5, 12.0), (21.0, 12.0)]);
            g.line(&[(17.0, 8.0), (21.0, 12.0), (17.0, 16.0)]);
            if !compact {
                g.line(&[(3.5, 8.0), (9.5, 8.0)]);
            }
        }
        Icon::SchedWidth => {
            // A column's width: its two edges and the measure between them.
            g.line(&[(3.5, 3.0), (3.5, 21.0)]);
            g.line(&[(20.5, 3.0), (20.5, 21.0)]);
            g.line(&[(6.5, 12.0), (17.5, 12.0)]);
            g.line(&[(9.5, 9.0), (6.5, 12.0), (9.5, 15.0)]);
            g.line(&[(14.5, 9.0), (17.5, 12.0), (14.5, 15.0)]);
        }
        Icon::SchedHide => {
            // A column hidden: struck through.
            g.closed(&[(8.0, 3.0), (16.0, 3.0), (16.0, 21.0), (8.0, 21.0)]);
            g.line(&[(3.0, 20.5), (21.0, 3.5)]);
            if !compact {
                g.line(&[(8.0, 8.0), (16.0, 8.0)]);
            }
        }
        Icon::SchedUnhideAll => {
            // Every hidden column back: an eye over the columns.
            g.closed(&[(2.5, 8.5), (6.5, 4.5), (12.0, 3.0), (17.5, 4.5), (21.4, 8.5), (17.5, 12.5), (12.0, 14.0), (6.5, 12.5)]);
            g.circle((12.0, 8.5), 2.6);
            g.line(&[(5.0, 17.0), (5.0, 21.0)]);
            g.line(&[(12.0, 17.0), (12.0, 21.0)]);
            g.line(&[(19.0, 17.0), (19.0, 21.0)]);
        }
        Icon::SchedShowHidden => {
            // Hidden columns shown dimmed: a column dashed between two.
            g.closed(&[(2.5, 4.0), (8.0, 4.0), (8.0, 20.0), (2.5, 20.0)]);
            g.closed(&[(16.0, 4.0), (21.4, 4.0), (21.4, 20.0), (16.0, 20.0)]);
            g.line(&[(12.0, 4.0), (12.0, 6.5)]);
            g.line(&[(12.0, 9.0), (12.0, 11.0)]);
            g.line(&[(12.0, 13.5), (12.0, 15.5)]);
            g.line(&[(12.0, 18.0), (12.0, 20.0)]);
        }
        Icon::SchedFreeze => {
            // Columns that stay: a filled column, and a snowflake.
            g.closed(&[(2.5, 3.0), (7.5, 3.0), (7.5, 21.0), (2.5, 21.0)]);
            g.line(&[(15.5, 5.0), (15.5, 19.0)]);
            g.line(&[(9.4, 8.5), (21.4, 15.5)]);
            g.line(&[(9.4, 15.5), (21.4, 8.5)]);
            if !compact {
                g.line(&[(13.5, 6.0), (15.5, 8.0), (17.5, 6.0)]);
                g.line(&[(13.5, 18.0), (15.5, 16.0), (17.5, 18.0)]);
            }
        }
        Icon::SchedTotal => {
            // A column added up: a sum sign.
            g.line(&[(18.5, 7.0), (18.5, 4.0), (5.5, 4.0), (12.5, 12.0), (5.5, 20.0), (18.5, 20.0), (18.5, 17.0)]);
        }
        Icon::SchedSortAscending => {
            // Sorted ascending: rows that grow, and an arrow down.
            g.line(&[(6.0, 3.5), (6.0, 20.0)]);
            g.line(&[(2.5, 16.5), (6.0, 20.3), (9.5, 16.5)]);
            g.line(&[(13.0, 5.0), (15.5, 5.0)]);
            g.line(&[(13.0, 10.0), (17.5, 10.0)]);
            g.line(&[(13.0, 15.0), (19.5, 15.0)]);
            g.line(&[(13.0, 20.0), (21.4, 20.0)]);
        }
        Icon::SchedSortDescending => {
            // Sorted descending: rows that shrink, and an arrow down.
            g.line(&[(6.0, 3.5), (6.0, 20.0)]);
            g.line(&[(2.5, 16.5), (6.0, 20.3), (9.5, 16.5)]);
            g.line(&[(13.0, 5.0), (21.4, 5.0)]);
            g.line(&[(13.0, 10.0), (19.5, 10.0)]);
            g.line(&[(13.0, 15.0), (17.5, 15.0)]);
            g.line(&[(13.0, 20.0), (15.5, 20.0)]);
        }
        Icon::SchedKeepValue => {
            // Only the rows that hold a value: a funnel and an equals sign.
            g.closed(&[(2.5, 4.0), (17.0, 4.0), (11.5, 10.5), (11.5, 16.0), (8.0, 18.0), (8.0, 10.5)]);
            g.line(&[(14.5, 15.5), (21.4, 15.5)]);
            g.line(&[(14.5, 19.5), (21.4, 19.5)]);
        }
        Icon::SchedLeaveOutValue => {
            // No rows that hold a value: a funnel and a not equals sign.
            g.closed(&[(2.5, 4.0), (17.0, 4.0), (11.5, 10.5), (11.5, 16.0), (8.0, 18.0), (8.0, 10.5)]);
            g.line(&[(14.5, 15.5), (21.4, 15.5)]);
            g.line(&[(14.5, 19.5), (21.4, 19.5)]);
            g.line(&[(16.0, 21.4), (20.0, 13.0)]);
        }
        Icon::SchedClearFilters => {
            // Filters taken off: a funnel and a cross.
            g.closed(&[(2.5, 4.0), (17.0, 4.0), (11.5, 10.5), (11.5, 16.0), (8.0, 18.0), (8.0, 10.5)]);
            g.line(&[(14.6, 13.6), (21.4, 20.4)]);
            g.line(&[(21.4, 13.6), (14.6, 20.4)]);
        }
        Icon::SchedItemize => {
            // A row for each element: one row opened into three.
            g.closed(&[(2.5, 9.0), (8.5, 9.0), (8.5, 15.0), (2.5, 15.0)]);
            g.line(&[(8.5, 12.0), (12.5, 12.0)]);
            g.line(&[(14.0, 5.5), (12.5, 5.5), (12.5, 18.5), (14.0, 18.5)]);
            g.closed(&[(15.0, 3.5), (21.4, 3.5), (21.4, 7.5), (15.0, 7.5)]);
            g.closed(&[(15.0, 10.0), (21.4, 10.0), (21.4, 14.0), (15.0, 14.0)]);
            g.closed(&[(15.0, 16.5), (21.4, 16.5), (21.4, 20.5), (15.0, 20.5)]);
        }
        Icon::SchedRooms => {
            // The rooms a schedule lists: a room's outline over the rows.
            g.closed(&[(3.0, 3.0), (21.0, 3.0), (21.0, 9.0), (13.0, 9.0), (13.0, 13.0), (3.0, 13.0)]);
            g.line(&[(3.0, 17.0), (21.0, 17.0)]);
            g.line(&[(3.0, 21.0), (21.0, 21.0)]);
        }
        Icon::SchedDeleteRow => {
            // A row and its elements deleted: a row and a cross.
            g.line(&[(3.0, 4.0), (21.0, 4.0)]);
            g.closed(&[(2.5, 8.5), (13.0, 8.5), (13.0, 14.5), (2.5, 14.5)]);
            g.line(&[(3.0, 19.0), (12.0, 19.0)]);
            g.line(&[(14.6, 9.1), (21.4, 15.9)]);
            g.line(&[(21.4, 9.1), (14.6, 15.9)]);
        }
        Icon::SchedGroupHeadings => {
            // Headings put under one: a heading over two.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 10.0), (3.0, 10.0)]);
            g.closed(&[(3.0, 14.0), (11.0, 14.0), (11.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(13.0, 14.0), (21.0, 14.0), (21.0, 20.0), (13.0, 20.0)]);
            if !compact {
                g.line(&[(7.0, 14.0), (7.0, 10.0)]);
                g.line(&[(17.0, 14.0), (17.0, 10.0)]);
            }
        }
        Icon::SchedUngroupHeadings => {
            // The heading over others taken off: it struck out over two.
            g.closed(&[(3.0, 14.0), (11.0, 14.0), (11.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(13.0, 14.0), (21.0, 14.0), (21.0, 20.0), (13.0, 20.0)]);
            g.line(&[(3.0, 6.5), (7.0, 6.5)]);
            g.line(&[(17.0, 6.5), (21.0, 6.5)]);
            g.line(&[(8.8, 3.3), (15.2, 9.7)]);
            g.line(&[(15.2, 3.3), (8.8, 9.7)]);
        }
        Icon::SchedOnSheet => {
            // As on the sheet: a page with a table on it.
            g.closed(&[(4.0, 2.5), (15.0, 2.5), (20.0, 7.5), (20.0, 21.4), (4.0, 21.4)]);
            g.line(&[(15.0, 2.5), (15.0, 7.5), (20.0, 7.5)]);
            g.closed(&[(7.0, 11.0), (17.0, 11.0), (17.0, 18.0), (7.0, 18.0)]);
            g.line(&[(7.0, 14.5), (17.0, 14.5)]);
            if !compact {
                g.line(&[(12.0, 11.0), (12.0, 18.0)]);
            }
        }
        Icon::SchedAlignLeft => {
            // A column's cells against its left.
            g.line(&[(2.5, 3.0), (2.5, 21.0)]);
            g.line(&[(21.4, 3.0), (21.4, 21.0)]);
            g.line(&[(5.5, 7.0), (18.5, 7.0)]);
            g.line(&[(5.5, 12.0), (13.5, 12.0)]);
            g.line(&[(5.5, 17.0), (17.5, 17.0)]);
        }
        Icon::SchedAlignCenter => {
            // A column's cells in its middle.
            g.line(&[(2.5, 3.0), (2.5, 21.0)]);
            g.line(&[(21.4, 3.0), (21.4, 21.0)]);
            g.line(&[(5.5, 7.0), (18.5, 7.0)]);
            g.line(&[(8.0, 12.0), (16.0, 12.0)]);
            g.line(&[(6.0, 17.0), (18.0, 17.0)]);
        }
        Icon::SchedAlignRight => {
            // A column's cells against its right.
            g.line(&[(2.5, 3.0), (2.5, 21.0)]);
            g.line(&[(21.4, 3.0), (21.4, 21.0)]);
            g.line(&[(5.5, 7.0), (18.5, 7.0)]);
            g.line(&[(10.5, 12.0), (18.5, 12.0)]);
            g.line(&[(6.5, 17.0), (18.5, 17.0)]);
        }
        Icon::SchedTextType => {
            // A column's text type: a letter in a column.
            g.line(&[(3.0, 3.0), (3.0, 21.0)]);
            g.line(&[(21.0, 3.0), (21.0, 21.0)]);
            g.line(&[(7.0, 18.0), (12.0, 5.0), (17.0, 18.0)]);
            g.line(&[(8.8, 13.5), (15.2, 13.5)]);
        }
        Icon::SchedBorders => {
            // A column's borders: a frame, with fainter lines in it.
            g.closed(&[(3.0, 3.0), (21.0, 3.0), (21.0, 21.0), (3.0, 21.0)]);
            g.line(&[(12.0, 7.0), (12.0, 9.5)]);
            g.line(&[(12.0, 14.5), (12.0, 17.0)]);
            g.line(&[(7.0, 12.0), (9.5, 12.0)]);
            g.line(&[(14.5, 12.0), (17.0, 12.0)]);
            if !compact {
                g.closed(&[(4.6, 4.6), (19.4, 4.6), (19.4, 19.4), (4.6, 19.4)]);
            }
        }
        Icon::SchedConditional => {
            // Cells that look otherwise by what they hold: a cell filled, and a greater than sign.
            g.closed(&[(3.0, 3.0), (13.0, 3.0), (13.0, 8.0), (3.0, 8.0)]);
            g.closed(&[(3.0, 9.5), (13.0, 9.5), (13.0, 14.5), (3.0, 14.5)]);
            g.closed(&[(3.0, 16.0), (13.0, 16.0), (13.0, 21.0), (3.0, 21.0)]);
            g.line(&[(16.0, 8.0), (21.0, 12.0), (16.0, 16.0)]);
        }
        Icon::SchedResetColumn => {
            // A column's own look put back: a column and an arrow round.
            g.closed(&[(2.5, 3.0), (8.5, 3.0), (8.5, 21.0), (2.5, 21.0)]);
            g.line(&[
                (12.17, 9.79),
                (12.79, 9.17),
                (13.5, 8.67),
                (14.29, 8.3),
                (15.13, 8.08),
                (16.0, 8.0),
                (16.87, 8.08),
                (17.71, 8.3),
                (18.5, 8.67),
                (19.21, 9.17),
                (19.83, 9.79),
                (20.33, 10.5),
                (20.7, 11.29),
                (20.92, 12.13),
                (21.0, 13.0),
                (20.92, 13.87),
                (20.7, 14.71),
                (20.33, 15.5),
                (19.83, 16.21),
                (19.21, 16.83),
                (18.5, 17.33),
                (17.71, 17.7),
                (16.87, 17.92),
                (16.0, 18.0),
                (15.13, 17.92),
                (14.29, 17.7),
                (13.5, 17.33),
                (12.79, 16.83),
                (12.17, 16.21),
                (11.67, 15.5),
            ]);
            g.line(&[(11.6, 5.6), (12.17, 9.79), (16.3, 9.2)]);
            if !compact {
                g.line(&[(2.5, 8.0), (8.5, 8.0)]);
            }
        }
        Icon::SchedHighlight => {
            // A row's element shown in the model: a row and an arrow to a box.
            g.closed(&[(2.5, 3.5), (11.5, 3.5), (11.5, 8.0), (2.5, 8.0)]);
            g.line(&[(7.0, 8.0), (7.0, 14.5), (11.0, 14.5)]);
            g.line(&[(8.8, 12.2), (11.1, 14.5), (8.8, 16.8)]);
            g.closed(&[(13.5, 12.5), (17.5, 10.5), (21.4, 12.5), (21.4, 18.0), (17.5, 20.5), (13.5, 18.0)]);
            g.line(&[(13.5, 12.5), (17.5, 14.5), (21.4, 12.5)]);
            if !compact {
                g.line(&[(17.5, 14.5), (17.5, 20.5)]);
            }
        }
        Icon::SchedSelectedOnly => {
            // Only the rows of what is selected: one row full, the others left out.
            g.closed(&[(2.5, 9.0), (21.4, 9.0), (21.4, 15.0), (2.5, 15.0)]);
            g.line(&[(3.0, 4.5), (6.0, 4.5)]);
            g.line(&[(10.5, 4.5), (13.5, 4.5)]);
            g.line(&[(18.0, 4.5), (21.0, 4.5)]);
            g.line(&[(3.0, 19.5), (6.0, 19.5)]);
            g.line(&[(10.5, 19.5), (13.5, 19.5)]);
            g.line(&[(18.0, 19.5), (21.0, 19.5)]);
        }
        Icon::SchedSpreadsheet => {
            // To a spreadsheet and back: a sheet of cells with two arrows.
            g.closed(&[(2.5, 3.0), (13.5, 3.0), (13.5, 21.0), (2.5, 21.0)]);
            g.line(&[(8.0, 3.0), (8.0, 21.0)]);
            g.line(&[(2.5, 9.0), (13.5, 9.0)]);
            g.line(&[(2.5, 15.0), (13.5, 15.0)]);
            g.line(&[(15.5, 8.5), (21.4, 8.5)]);
            g.line(&[(19.0, 6.0), (21.4, 8.5), (19.0, 11.0)]);
            g.line(&[(21.4, 16.0), (15.5, 16.0)]);
            g.line(&[(18.0, 13.5), (15.5, 16.0), (18.0, 18.5)]);
        }
        Icon::SchedCheck => {
            // Its cells held to checks: a table and a tick.
            g.closed(&[(2.5, 3.0), (17.5, 3.0), (17.5, 14.0), (2.5, 14.0)]);
            g.line(&[(2.5, 7.0), (17.5, 7.0)]);
            g.line(&[(11.5, 18.2), (14.8, 21.4), (21.4, 14.5)]);
            if !compact {
                g.line(&[(10.0, 7.0), (10.0, 14.0)]);
            }
        }
        Icon::SchedCompare => {
            // Two states of it compared: two tables, one over the other.
            g.closed(&[(2.5, 2.5), (15.0, 2.5), (15.0, 15.0), (2.5, 15.0)]);
            g.closed(&[(9.0, 9.0), (21.4, 9.0), (21.4, 21.4), (9.0, 21.4)]);
            g.line(&[(9.0, 13.5), (21.4, 13.5)]);
            if !compact {
                g.line(&[(2.5, 6.5), (15.0, 6.5)]);
            }
        }
        Icon::SchedRowNumbers => {
            // Rows numbered: a table with a narrow first column, and its numbers.
            g.closed(&[(3.0, 3.0), (21.0, 3.0), (21.0, 21.0), (3.0, 21.0)]);
            g.closed(&[(3.0, 3.0), (9.0, 3.0), (9.0, 21.0), (3.0, 21.0)]);
            g.line(&[(9.0, 9.0), (21.0, 9.0)]);
            g.line(&[(9.0, 15.0), (21.0, 15.0)]);
            g.line(&[(6.0, 5.0), (6.0, 7.0)]);
            g.line(&[(6.0, 11.0), (6.0, 13.0)]);
            g.line(&[(6.0, 17.0), (6.0, 19.0)]);
        }
        Icon::SchedRowStyle => {
            // A row's own style: a table with one of its rows picked out.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(3.0, 9.0), (21.0, 9.0), (21.0, 15.0), (3.0, 15.0)]);
            g.line(&[(6.0, 12.0), (18.0, 12.0)]);
            if !compact {
                g.line(&[(9.0, 4.0), (9.0, 9.0)]);
                g.line(&[(9.0, 15.0), (9.0, 20.0)]);
            }
        }
        Icon::SchedColumnStyle => {
            // A column's own style: a table with one of its columns picked out.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(9.0, 4.0), (15.0, 4.0), (15.0, 20.0), (9.0, 20.0)]);
            g.line(&[(12.0, 7.0), (12.0, 17.0)]);
            if !compact {
                g.line(&[(3.0, 9.0), (9.0, 9.0)]);
                g.line(&[(15.0, 9.0), (21.0, 9.0)]);
            }
        }
        Icon::SchedCellStyle => {
            // A cell's own style: a table with one of its cells picked out.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(9.0, 9.0), (15.0, 9.0), (15.0, 15.0), (9.0, 15.0)]);
            g.line(&[(3.0, 9.0), (9.0, 9.0)]);
            g.line(&[(15.0, 15.0), (21.0, 15.0)]);
            if !compact {
                g.line(&[(9.0, 4.0), (9.0, 9.0)]);
                g.line(&[(15.0, 15.0), (15.0, 20.0)]);
            }
        }
        Icon::SchedClearStyles => {
            // Styles taken away: a table and a cross at its corner.
            g.closed(&[(2.5, 3.0), (17.0, 3.0), (17.0, 14.5), (2.5, 14.5)]);
            g.closed(&[(2.5, 6.5), (17.0, 6.5), (17.0, 10.5), (2.5, 10.5)]);
            g.line(&[(14.8, 14.8), (21.2, 21.2)]);
            g.line(&[(21.2, 14.8), (14.8, 21.2)]);
        }
        Icon::SchedHeadingsSide => {
            // Headings down the side: a table with its first column picked out, and its elements beside it.
            g.closed(&[(3.0, 4.0), (10.0, 4.0), (10.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(10.0, 4.0), (21.0, 4.0), (21.0, 20.0), (10.0, 20.0)]);
            g.line(&[(3.0, 9.5), (21.0, 9.5)]);
            g.line(&[(3.0, 14.5), (21.0, 14.5)]);
            if !compact {
                g.line(&[(15.5, 4.0), (15.5, 20.0)]);
            }
        }
        Icon::SchedEditGraphic => {
            // A graphic schedule edited: a door's drawing in a table, and a pencil.
            g.closed(&[(13.0, 20.0), (3.0, 20.0), (3.0, 4.0), (21.0, 4.0), (21.0, 9.0)]);
            g.closed(&[(5.5, 8.0), (10.5, 8.0), (10.5, 16.5), (5.5, 16.5)]);
            g.line(&[(3.0, 4.0), (21.0, 4.0)]);
            g.closed(&[(13.5, 21.0), (14.2, 17.8), (19.8, 12.2), (21.4, 14.4), (16.6, 20.2)]);
        }
        // The end of the schedules'.
        Icon::Script => {
            // A page with a folded corner and code's angle brackets on it.
            g.closed(&[(5.0, 3.0), (15.0, 3.0), (19.0, 7.0), (19.0, 21.0), (5.0, 21.0)]);
            if !compact {
                g.line(&[(15.0, 3.0), (15.0, 7.0), (19.0, 7.0)]);
            }
            g.line(&[(10.0, 11.0), (8.0, 14.0), (10.0, 17.0)]);
            g.line(&[(14.0, 11.0), (16.0, 14.0), (14.0, 17.0)]);
        }
        Icon::Player => {
            // A panel with a play triangle: run what is in it.
            g.closed(&[(3.0, 4.5), (21.0, 4.5), (21.0, 19.5), (3.0, 19.5)]);
            g.closed(&[(10.0, 8.5), (16.0, 12.0), (10.0, 15.5)]);
        }
        Icon::Reload => {
            // A circle that comes back round on itself, its arrow at the open end.
            g.arc((12.0, 12.0), 7.5, 30.0, 330.0);
            g.line(&[(18.2, 3.9), (18.5, 8.25), (14.2, 8.0)]);
        }
        Icon::Stop => {
            g.closed(&[(6.0, 6.0), (18.0, 6.0), (18.0, 18.0), (6.0, 18.0)]);
        }
        Icon::Modify => {
            // A pointer with a clear tip, one diagonal axis and an attached tail.
            g.closed(&[(5.0, 3.0), (5.0, 20.0), (10.0, 15.0), (13.0, 21.0), (16.0, 19.5), (13.0, 13.5), (20.0, 13.5)]);
        }
        Icon::Wall => {
            if compact {
                g.closed(&[(3.0, 7.0), (21.0, 7.0), (21.0, 17.0), (3.0, 17.0)]);
                g.line(&[(7.0, 17.0), (11.0, 7.0)]);
                g.line(&[(13.0, 17.0), (17.0, 7.0)]);
            } else {
                g.closed(&[(3.0, 7.0), (21.0, 7.0), (21.0, 17.0), (3.0, 17.0)]);
                g.line(&[(5.0, 17.0), (9.0, 7.0)]);
                g.line(&[(10.0, 17.0), (14.0, 7.0)]);
                g.line(&[(15.0, 17.0), (19.0, 7.0)]);
            }
        }
        Icon::CurtainWall => {
            g.closed(&[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0)]);
            g.line(&[(9.0, 5.0), (9.0, 19.0)]);
            g.line(&[(15.0, 5.0), (15.0, 19.0)]);
            g.line(&[(3.0, 12.0), (21.0, 12.0)]);
        }
        Icon::Door => {
            // A plan-view opening between two short wall sections. The leaf
            // hinges at the left jamb; its swing stays clear of the wall depth.
            g.closed(&[(2.0, 16.0), (6.0, 16.0), (6.0, 20.0), (2.0, 20.0)]);
            g.closed(&[(18.0, 16.0), (22.0, 16.0), (22.0, 20.0), (18.0, 20.0)]);
            g.line(&[(6.0, 16.0), (6.0, 4.0)]);
            g.arc((6.0, 16.0), 12.0, -90.0, 0.0);
        }
        Icon::Window => {
            // Larger pane openings leave a slim frame and slim central mullions.
            // Compact sizes retain slightly more space between parallel strokes.
            g.closed(&[(2.0, 2.0), (22.0, 2.0), (22.0, 22.0), (2.0, 22.0)]);
            let panes = if compact { [(5.0, 10.5), (13.5, 19.0)] } else { [(4.5, 10.75), (13.25, 19.5)] };
            for (left, right) in panes {
                for (top, bottom) in panes {
                    g.closed(&[(left, top), (right, top), (right, bottom), (left, bottom)]);
                }
            }
        }
        Icon::Room => {
            // A bounded room with a centered two-line room label.
            g.closed(&[(4.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0)]);
            g.line(&[(8.0, 10.0), (16.0, 10.0)]);
            g.line(&[(10.0, 14.0), (14.0, 14.0)]);
        }
        Icon::RoomSeparator => {
            // Two rooms' corners, and the separation line between them, dashed.
            g.line(&[(4.0, 4.0), (20.0, 4.0)]);
            g.line(&[(4.0, 20.0), (20.0, 20.0)]);
            g.line(&[(4.0, 4.0), (4.0, 20.0)]);
            g.line(&[(20.0, 4.0), (20.0, 20.0)]);
            for (a, b) in [(4.5, 7.5), (10.5, 13.5), (16.5, 19.5)] {
                g.line(&[(12.0, a), (12.0, b)]);
            }
        }
        Icon::AreaPlan => {
            // A sheet with an area on it.
            g.closed(&[(3.0, 3.5), (21.0, 3.5), (21.0, 20.5), (3.0, 20.5)]);
            g.closed(&[(6.6, 7.0), (17.4, 7.0), (17.4, 12.0), (12.8, 12.0), (12.8, 17.0), (6.6, 17.0)]);
        }
        Icon::AreaLine => {
            // Two sides of a loop drawn, and the rest of it to come.
            g.line(&[(5.0, 19.0), (5.0, 5.5), (19.0, 5.5)]);
            for (a, b) in [((19.0, 9.0), (19.0, 12.0)), ((19.0, 16.0), (19.0, 19.0)), ((15.0, 19.0), (12.0, 19.0))] {
                g.line(&[a, b]);
            }
        }
        Icon::Area => {
            // A loop with a name and a number in it.
            g.closed(&[(3.5, 4.5), (14.5, 4.5), (14.5, 8.7), (20.5, 8.7), (20.5, 19.7), (3.5, 19.7)]);
            g.line(&[(7.0, 11.8), (13.0, 11.8)]);
            g.line(&[(7.0, 15.4), (16.5, 15.4)]);
        }
        Icon::ExteriorWalls => {
            // A building's walls, and the line round them.
            g.closed(&[(3.0, 3.4), (21.0, 3.4), (21.0, 20.6), (3.0, 20.6)]);
            g.closed(&[(5.8, 6.2), (18.2, 6.2), (18.2, 17.8), (5.8, 17.8)]);
            g.closed(&[(8.6, 9.0), (15.4, 9.0), (15.4, 15.0), (8.6, 15.0)]);
        }
        Icon::Level => {
            // The level head is clear of the datum until its tip, with a balanced line.
            g.line(&[(3.0, 16.0), (21.0, 16.0)]);
            g.closed(&[(12.0, 7.0), (20.0, 7.0), (16.0, 16.0)]);
        }
        Icon::BackgroundGrid => {
            for at in [4.0, 12.0, 20.0] {
                g.line(&[(at, 4.0), (at, 20.0)]);
                g.line(&[(4.0, at), (20.0, at)]);
            }
        }
        Icon::Grid => {
            // A centered grid bubble on its datum axis.
            g.line(&[(12.0, 12.0), (12.0, 21.0)]);
            g.circle((12.0, 7.0), 5.0);
        }
        Icon::Undo => {
            // A tangential return arrow; Redo is its exact reflection.
            g.line(&[(4.0, 9.0), (14.0, 9.0)]);
            g.line(&[(4.0, 9.0), (8.0, 5.0)]);
            g.line(&[(4.0, 9.0), (8.0, 13.0)]);
            g.line(&[(14.0, 19.0), (8.0, 19.0)]);
            g.arc((14.0, 14.0), 5.0, -90.0, 90.0);
        }
        Icon::Redo => {
            // Exact mirror of Undo.
            return outlines(Icon::Undo, compact)
                .into_iter()
                .map(|mut p| {
                    for point in &mut p.points {
                        point.x = 24.0 - point.x;
                    }
                    p
                })
                .collect();
        }
        Icon::Open => {
            // An open folder with a separate angled front flap.
            g.line(&[(3.0, 19.0), (3.0, 5.0), (9.0, 5.0), (12.0, 8.0), (21.0, 8.0)]);
            g.closed(&[(3.0, 19.0), (6.0, 10.0), (22.0, 10.0), (19.0, 19.0)]);
        }
        Icon::Save => {
            // Preserves the current save/download-to-tray metaphor.
            g.line(&[(12.0, 3.0), (12.0, 14.0)]);
            g.line(&[(8.0, 10.0), (12.0, 14.0), (16.0, 10.0)]);
            g.line(&[(4.0, 15.0), (4.0, 20.0), (20.0, 20.0), (20.0, 15.0)]);
        }
        Icon::Fit => {
            // Four equal right-angle fit corners.
            g.line(&[(3.0, 9.0), (3.0, 3.0), (9.0, 3.0)]);
            g.line(&[(15.0, 3.0), (21.0, 3.0), (21.0, 9.0)]);
            g.line(&[(21.0, 15.0), (21.0, 21.0), (15.0, 21.0)]);
            g.line(&[(9.0, 21.0), (3.0, 21.0), (3.0, 15.0)]);
        }
        Icon::ZoomIn => {
            g.line(&[(15.0, 15.0), (21.0, 21.0)]);
            g.line(&[(7.0, 10.0), (13.0, 10.0)]);
            g.line(&[(10.0, 7.0), (10.0, 13.0)]);
            g.circle((10.0, 10.0), 7.0);
        }
        Icon::ZoomOut => {
            g.line(&[(15.0, 15.0), (21.0, 21.0)]);
            g.line(&[(7.0, 10.0), (13.0, 10.0)]);
            g.circle((10.0, 10.0), 7.0);
        }
        Icon::ZoomRegion => {
            // A dashed window, and a small lens at its corner: Zoom In Region.
            for (a, b) in [
                ((3.0, 3.0), (6.0, 3.0)),
                ((9.0, 3.0), (12.0, 3.0)),
                ((15.0, 3.0), (17.0, 3.0)),
                ((17.0, 3.0), (17.0, 5.0)),
                ((17.0, 8.0), (17.0, 10.0)),
                ((3.0, 3.0), (3.0, 6.0)),
                ((3.0, 9.0), (3.0, 12.0)),
                ((3.0, 15.0), (3.0, 17.0)),
                ((3.0, 17.0), (5.0, 17.0)),
                ((8.0, 17.0), (10.0, 17.0)),
            ] {
                g.line(&[a, b]);
            }
            g.circle((15.5, 15.5), 3.5);
            g.line(&[(18.0, 18.0), (21.5, 21.5)]);
        }
        Icon::ZoomPrevious => {
            // An arrow curving back over the top, and a small lens under its tail: Previous Pan/Zoom.
            g.arc((11.0, 11.0), 6.5, 180.0, 360.0);
            g.line(&[(1.75, 8.0), (4.5, 11.75), (7.25, 8.0)]);
            g.circle((17.5, 17.0), 3.0);
            g.line(&[(19.6, 19.1), (22.0, 21.5)]);
        }
        Icon::ThinLines => {
            g.line(&[(3.0, 6.0), (21.0, 6.0)]);
            g.line(&[(3.0, 12.0), (21.0, 12.0)]);
            g.line(&[(3.0, 18.0), (21.0, 18.0)]);
        }
        Icon::Schedule => {
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(3.0, 9.0), (21.0, 9.0)]);
            g.line(&[(9.0, 4.0), (9.0, 20.0)]);
            if !compact {
                g.line(&[(3.0, 14.5), (21.0, 14.5)]);
            }
        }
        Icon::CloseInactive => {
            // Close the extra views: a front view with an X and a rear view corner.
            g.line(&[(3.0, 7.0), (3.0, 3.0), (15.0, 3.0)]);
            g.closed(&[(7.0, 7.0), (21.0, 7.0), (21.0, 21.0), (7.0, 21.0)]);
            g.line(&[(11.0, 11.0), (17.0, 17.0)]);
            g.line(&[(17.0, 11.0), (11.0, 17.0)]);
        }
        Icon::Tile => {
            // Four equal cells: the views tiled.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(12.0, 4.0), (12.0, 20.0)]);
            g.line(&[(3.0, 12.0), (21.0, 12.0)]);
        }
        Icon::DockAll => {
            // A tab bar over one view: every window docked again.
            g.closed(&[(3.0, 9.0), (21.0, 9.0), (21.0, 21.0), (3.0, 21.0)]);
            g.closed(&[(3.0, 3.0), (21.0, 3.0), (21.0, 7.0), (3.0, 7.0)]);
            g.line(&[(8.0, 3.0), (8.0, 7.0)]);
            g.line(&[(14.0, 3.0), (14.0, 7.0)]);
            if !compact {
                g.line(&[(7.0, 13.0), (17.0, 13.0)]);
            }
        }
        Icon::Interface => {
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(3.0, 9.0), (21.0, 9.0)]);
            g.line(&[(9.0, 9.0), (9.0, 20.0)]);
        }
        Icon::Properties => {
            g.closed(&[(5.0, 3.0), (19.0, 3.0), (19.0, 21.0), (5.0, 21.0)]);
            g.line(&[(8.0, 8.0), (16.0, 8.0)]);
            g.line(&[(8.0, 12.0), (16.0, 12.0)]);
            g.line(&[(8.0, 16.0), (13.0, 16.0)]);
        }
        Icon::TypeProperties => {
            // A centered T on the same properties sheet.
            g.closed(&[(5.0, 3.0), (19.0, 3.0), (19.0, 21.0), (5.0, 21.0)]);
            g.line(&[(8.0, 8.0), (16.0, 8.0)]);
            g.line(&[(12.0, 8.0), (12.0, 17.0)]);
        }
        Icon::Delete => {
            // A waste bin for deletion, now distinct from dismissing a panel.
            if compact {
                g.line(&[(4.0, 6.0), (20.0, 6.0)]);
                g.line(&[(9.0, 6.0), (9.0, 3.0), (15.0, 3.0), (15.0, 6.0)]);
                g.line(&[(6.0, 6.0), (7.0, 21.0), (17.0, 21.0), (18.0, 6.0)]);
                g.line(&[(12.0, 10.0), (12.0, 17.0)]);
            } else {
                g.line(&[(4.0, 6.0), (20.0, 6.0)]);
                g.line(&[(9.0, 6.0), (9.0, 3.0), (15.0, 3.0), (15.0, 6.0)]);
                g.line(&[(6.0, 6.0), (7.0, 21.0), (17.0, 21.0), (18.0, 6.0)]);
                g.line(&[(10.0, 10.0), (10.0, 17.0)]);
                g.line(&[(14.0, 10.0), (14.0, 17.0)]);
            }
        }
        Icon::Edit => {
            // A pencil, its point at the lower left.
            g.closed(&[(4.0, 20.0), (5.0, 15.0), (16.0, 4.0), (20.0, 8.0), (9.0, 19.0)]);
            g.line(&[(15.0, 5.0), (19.0, 9.0)]);
            g.line(&[(5.0, 15.0), (9.0, 19.0)]);
        }
        Icon::Filter => {
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (14.0, 12.0), (14.0, 19.0), (10.0, 21.0), (10.0, 12.0)]);
        }
        Icon::Close => {
            g.line(&[(5.0, 5.0), (19.0, 19.0)]);
            g.line(&[(19.0, 5.0), (5.0, 19.0)]);
        }
        Icon::Plan => {
            // A plan with connected internal partitions and a deliberate opening.
            g.closed(&[(4.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0)]);
            g.line(&[(4.0, 12.0), (12.0, 12.0), (12.0, 20.0)]);
            g.line(&[(15.0, 4.0), (15.0, 9.0)]);
        }
        Icon::Move => {
            g.line(&[(12.0, 3.0), (12.0, 21.0)]);
            g.line(&[(3.0, 12.0), (21.0, 12.0)]);
            g.line(&[(8.5, 6.5), (12.0, 3.0), (15.5, 6.5)]);
            g.line(&[(8.5, 17.5), (12.0, 21.0), (15.5, 17.5)]);
            g.line(&[(6.5, 8.5), (3.0, 12.0), (6.5, 15.5)]);
            g.line(&[(17.5, 8.5), (21.0, 12.0), (17.5, 15.5)]);
        }
        Icon::Copy => {
            // Equal overlapping rectangles with hidden rear edges removed.
            g.closed(&[(8.0, 3.0), (20.0, 3.0), (20.0, 15.0), (8.0, 15.0)]);
            g.line(&[(8.0, 9.0), (4.0, 9.0), (4.0, 21.0), (16.0, 21.0), (16.0, 15.0)]);
        }
        Icon::Paste => {
            // A clipboard: its board, its clip at the top, and a sheet laid on it.
            g.closed(&[(4.0, 5.0), (17.0, 5.0), (17.0, 22.0), (4.0, 22.0)]);
            g.closed(&[(8.0, 3.0), (13.0, 3.0), (13.0, 7.0), (8.0, 7.0)]);
            g.closed(&[(11.0, 11.0), (21.0, 11.0), (21.0, 21.0), (11.0, 21.0)]);
        }
        Icon::Cut => {
            // Scissors: two rings and the blades crossing above them.
            g.circle((7.0, 18.0), 3.0);
            g.circle((17.0, 18.0), 3.0);
            g.line(&[(9.0, 15.5), (17.0, 3.0)]);
            g.line(&[(15.0, 15.5), (7.0, 3.0)]);
        }
        Icon::CopyClipboard => {
            // A clipboard with two sheets on it: what's copied, kept.
            g.closed(&[(4.0, 5.0), (17.0, 5.0), (17.0, 22.0), (4.0, 22.0)]);
            g.closed(&[(8.0, 3.0), (13.0, 3.0), (13.0, 7.0), (8.0, 7.0)]);
            g.line(&[(7.0, 11.0), (14.0, 11.0)]);
            g.line(&[(7.0, 14.0), (14.0, 14.0)]);
            g.line(&[(7.0, 17.0), (12.0, 17.0)]);
        }
        Icon::Rotate => {
            // A circular arc with a tangential return arrow; no floating arrowhead.
            g.line(&[(1.5, 15.0), (4.0, 12.0), (6.5, 15.0)]);
            g.arc((12.0, 12.0), 8.0, -90.0, 180.0);
        }
        Icon::Scale => {
            // A small square grown into a big one from the corner they share, an arrow out along the diagonal.
            g.closed(&[(3.0, 21.0), (3.0, 14.0), (10.0, 14.0), (10.0, 21.0)]);
            g.line(&[(3.0, 11.0), (3.0, 3.0), (21.0, 3.0), (21.0, 21.0), (13.0, 21.0)]);
            g.line(&[(8.0, 16.0), (17.0, 7.0)]);
            g.line(&[(12.0, 7.0), (17.0, 7.0), (17.0, 12.0)]);
        }
        Icon::MirrorPick => {
            // Mirrored triangles around a dashed picked axis.
            g.closed(&[(3.0, 18.0), (8.0, 7.0), (8.0, 18.0)]);
            g.closed(&[(21.0, 18.0), (16.0, 7.0), (16.0, 18.0)]);
            g.line(&[(12.0, 3.0), (12.0, 6.0)]);
            g.line(&[(12.0, 10.0), (12.0, 14.0)]);
            g.line(&[(12.0, 18.0), (12.0, 21.0)]);
        }
        Icon::MirrorDraw => {
            // Same mirrored shapes, with a drawn axis and endpoint ticks.
            g.closed(&[(3.0, 18.0), (8.0, 7.0), (8.0, 18.0)]);
            g.closed(&[(21.0, 18.0), (16.0, 7.0), (16.0, 18.0)]);
            g.line(&[(12.0, 3.0), (12.0, 21.0)]);
            g.line(&[(10.0, 3.0), (14.0, 3.0)]);
            g.line(&[(10.0, 21.0), (14.0, 21.0)]);
        }
        Icon::Align => {
            g.line(&[(4.0, 3.0), (4.0, 21.0)]);
            g.line(&[(20.0, 3.0), (20.0, 21.0)]);
            g.line(&[(16.0, 12.0), (8.0, 12.0)]);
            g.line(&[(11.0, 9.0), (8.0, 12.0), (11.0, 15.0)]);
        }
        Icon::Offset => {
            // Parallel lines with a centered perpendicular offset arrow.
            g.line(&[(3.0, 14.0), (14.0, 3.0)]);
            g.line(&[(10.0, 21.0), (21.0, 10.0)]);
            g.line(&[(8.5, 8.5), (15.0, 15.0)]);
            g.line(&[(15.0, 11.0), (15.0, 15.0), (11.0, 15.0)]);
        }
        Icon::Trim => {
            // A clean right-angle join and a short leftover segment.
            g.line(&[(5.0, 21.0), (5.0, 5.0), (21.0, 5.0)]);
            g.line(&[(5.0, 5.0), (2.0, 2.0)]);
        }
        Icon::RevisionCloud => {
            // A cloud: scallops bulging out round a rectangle, each arc from one corner of the last.
            for x in [6.0, 10.0, 14.0, 18.0] {
                g.arc((x, 6.0), 2.0, 180.0, 360.0);
                g.arc((x, 18.0), 2.0, 0.0, 180.0);
            }
            for y in [8.0, 12.0, 16.0] {
                g.arc((20.0, y), 2.0, -90.0, 90.0);
                g.arc((4.0, y), 2.0, 90.0, 270.0);
            }
        }
        Icon::DetailGroup | Icon::CreateGroup => {
            // Lines and a note, held in a dashed frame; to create one, a plus at its corner.
            for (a, b) in [((3.0, 3.0), (21.0, 3.0)), ((21.0, 3.0), (21.0, 21.0)), ((21.0, 21.0), (3.0, 21.0)), ((3.0, 21.0), (3.0, 3.0))] {
                let (dx, dy) = ((b.0 - a.0) / 7.0, (b.1 - a.1) / 7.0);
                for k in [0.0, 2.0, 4.0, 6.0] {
                    g.line(&[(a.0 + dx * k, a.1 + dy * k), (a.0 + dx * (k + 1.0), a.1 + dy * (k + 1.0))]);
                }
            }
            g.line(&[(7.0, 16.0), (13.0, 8.0)]);
            g.line(&[(7.0, 8.0), (13.0, 8.0)]);
            if icon == Icon::CreateGroup {
                g.line(&[(17.0, 13.0), (17.0, 21.0)]);
                g.line(&[(13.0, 17.0), (21.0, 17.0)]);
            } else {
                g.line(&[(15.0, 16.0), (18.0, 16.0)]);
            }
        }
        Icon::ModelGroup | Icon::EditGroup | Icon::ExcludeMember | Icon::RestoreExcluded | Icon::AddToGroup | Icon::RemoveFromGroup => {
            // A dashed frame round what is grouped, and at its corner what the tool does to it.
            for (a, b) in [((3.0, 3.0), (21.0, 3.0)), ((21.0, 3.0), (21.0, 21.0)), ((21.0, 21.0), (3.0, 21.0)), ((3.0, 21.0), (3.0, 3.0))] {
                let (dx, dy) = ((b.0 - a.0) / 7.0, (b.1 - a.1) / 7.0);
                for k in [0.0, 2.0, 4.0, 6.0] {
                    g.line(&[(a.0 + dx * k, a.1 + dy * k), (a.0 + dx * (k + 1.0), a.1 + dy * (k + 1.0))]);
                }
            }
            // Two walls in plan, one beside the other: a model group's members.
            g.closed(&[(6.0, 7.0), (12.0, 7.0), (12.0, 10.0), (6.0, 10.0)]);
            g.closed(&[(6.0, 10.0), (9.0, 10.0), (9.0, 16.0), (6.0, 16.0)]);
            match icon {
                // A pencil over it.
                Icon::EditGroup => {
                    g.closed(&[(13.0, 20.0), (21.0, 12.0), (19.0, 10.0), (11.0, 18.0)]);
                    g.line(&[(11.0, 18.0), (11.0, 20.0), (13.0, 20.0)]);
                }
                // A member struck out.
                Icon::ExcludeMember => {
                    g.closed(&[(14.0, 13.0), (19.0, 13.0), (19.0, 18.0), (14.0, 18.0)]);
                    g.line(&[(13.0, 12.0), (20.0, 19.0)]);
                }
                // A turn back.
                Icon::RestoreExcluded => {
                    g.arc((16.5, 15.5), 3.5, -60.0, 210.0);
                    g.line(&[(12.0, 12.5), (13.5, 15.0), (16.0, 13.5)]);
                }
                Icon::AddToGroup => {
                    g.line(&[(16.5, 12.0), (16.5, 20.0)]);
                    g.line(&[(12.5, 16.0), (20.5, 16.0)]);
                }
                Icon::RemoveFromGroup => g.line(&[(12.5, 16.0), (20.5, 16.0)]),
                _ => {}
            }
        }
        Icon::Ungroup => {
            // The frame broken open: its two halves apart, their members going with them.
            g.line(&[(9.0, 3.0), (3.0, 3.0), (3.0, 21.0), (9.0, 21.0)]);
            g.line(&[(15.0, 3.0), (21.0, 3.0), (21.0, 21.0), (15.0, 21.0)]);
            g.closed(&[(6.0, 9.0), (10.0, 9.0), (10.0, 15.0), (6.0, 15.0)]);
            g.closed(&[(14.0, 9.0), (18.0, 9.0), (18.0, 15.0), (14.0, 15.0)]);
            g.line(&[(12.0, 6.0), (12.0, 18.0)]);
        }
        Icon::PickFaces => {
            // A mass in plan, one of its faces picked: a wall standing on it, its two faces along the edge.
            g.closed(&[(4.0, 8.0), (20.0, 8.0), (20.0, 20.0), (4.0, 20.0)]);
            g.closed(&[(4.0, 3.0), (20.0, 3.0), (20.0, 6.0), (4.0, 6.0)]);
            g.line(&[(12.0, 11.0), (12.0, 17.0)]);
            g.line(&[(9.0, 14.0), (15.0, 14.0)]);
        }
        Icon::DragOnSelection => {
            // An element, and Move's cross over its corner: what is pressed on is its own to drag.
            g.closed(&[(3.0, 3.0), (13.0, 3.0), (13.0, 13.0), (3.0, 13.0)]);
            g.line(&[(16.0, 10.0), (16.0, 22.0)]);
            g.line(&[(10.0, 16.0), (22.0, 16.0)]);
            g.line(&[(14.0, 12.0), (16.0, 10.0), (18.0, 12.0)]);
            g.line(&[(14.0, 20.0), (16.0, 22.0), (18.0, 20.0)]);
            g.line(&[(12.0, 14.0), (10.0, 16.0), (12.0, 18.0)]);
            g.line(&[(20.0, 14.0), (22.0, 16.0), (20.0, 18.0)]);
        }
        Icon::Pin | Icon::Unpin => {
            // A pushpin: its head, its collar and its point; Unpin's struck through.
            g.circle((12.0, 6.5), 3.5);
            g.closed(&[(8.0, 10.0), (16.0, 10.0), (17.5, 14.0), (6.5, 14.0)]);
            g.line(&[(12.0, 14.0), (12.0, 22.0)]);
            if icon == Icon::Unpin {
                g.line(&[(4.0, 21.0), (20.0, 3.0)]);
            }
        }
        Icon::DecreaseIndent | Icon::IncreaseIndent => {
            // Lines of text, two of them pushed by an arrow.
            for (x, y) in [(3.0, 4.5), (12.75, 9.5), (12.75, 14.5), (3.0, 19.5)] {
                g.line(&[(x, y), (21.0, y)]);
            }
            g.line(&[(3.0, 12.0), (9.0, 12.0)]);
            let (tip, back) = if icon == Icon::IncreaseIndent { (9.0, 6.0) } else { (3.0, 6.0) };
            g.line(&[(back, 9.0), (tip, 12.0), (back, 15.0)]);
        }
        Icon::Array => {
            // The same block three times in a row, an arrow along them.
            for x in [3.0, 10.0, 17.0] {
                g.closed(&[(x, 5.0), (x + 4.5, 5.0), (x + 4.5, 9.5), (x, 9.5)]);
            }
            g.line(&[(3.0, 18.0), (20.0, 18.0)]);
            g.line(&[(18.0, 16.0), (20.0, 18.0), (18.0, 20.0)]);
        }
        Icon::ArrayRadial => {
            // Blocks round a centre on an arc.
            g.arc((12.0, 13.0), 8.0, 220.0, 320.0);
            g.closed(&[(2.5, 8.3), (6.5, 8.3), (6.5, 12.3), (2.5, 12.3)]);
            g.closed(&[(17.5, 8.3), (21.5, 8.3), (21.5, 12.3), (17.5, 12.3)]);
            g.circle((12.0, 14.0), 1.2);
        }
        Icon::ArrayMatrix => {
            // Rows and columns of the same block.
            for (x, y) in [(3.0, 3.0), (14.0, 3.0), (3.0, 14.0), (14.0, 14.0)] {
                g.closed(&[(x, y), (x + 7.0, y), (x + 7.0, y + 7.0), (x, y + 7.0)]);
            }
        }
        Icon::ArrayPath => {
            // Blocks along a curve, each turned with it.
            for (x, y) in [(2.5, 16.5), (10.0, 8.5), (17.5, 2.5)] {
                g.closed(&[(x, y), (x + 4.0, y), (x + 4.0, y + 4.0), (x, y + 4.0)]);
            }
            g.line(&[(6.5, 16.5), (10.0, 12.5)]);
            g.line(&[(14.0, 8.5), (17.5, 6.0)]);
        }
        Icon::ArrayElevate => {
            // Slabs stacked straight up, an arrow beside them.
            for y in [3.5, 10.25, 17.0] {
                g.closed(&[(3.0, y), (14.0, y), (14.0, y + 3.5), (3.0, y + 3.5)]);
            }
            g.line(&[(19.5, 21.0), (19.5, 3.5)]);
            g.line(&[(17.0, 6.0), (19.5, 3.5), (22.0, 6.0)]);
        }
        Icon::RepeatingDetail => {
            // A brick course: the same block again and again along a line.
            g.line(&[(2.0, 19.0), (22.0, 19.0)]);
            for x in [3.0, 10.0, 17.0] {
                g.closed(&[(x, 9.0), (x + 4.5, 9.0), (x + 4.5, 16.0), (x, 16.0)]);
            }
        }
        Icon::Linework => {
            // A wall in plan, its top edge drawn heavy and its bottom one dashed: each edge in a style of the view's own.
            g.closed(&[(3.0, 6.0), (21.0, 6.0), (21.0, 9.0), (3.0, 9.0)]);
            g.line(&[(3.0, 9.0), (3.0, 18.0)]);
            g.line(&[(21.0, 9.0), (21.0, 18.0)]);
            for x in [3.0, 10.0, 17.0] {
                g.line(&[(x, 18.0), (x + 4.0, 18.0)]);
            }
        }
        Icon::Insulation => {
            // Batt insulation: loops across, between its two faces.
            g.line(&[(2.0, 4.0), (22.0, 4.0)]);
            g.line(&[(2.0, 20.0), (22.0, 20.0)]);
            let steps = if compact { 2 } else { 3 };
            let pitch = 16.0 / steps as f32;
            let loops: Vec<(f32, f32)> = (0..=steps * 24)
                .map(|k| {
                    let th = TAU * k as f32 / 24.0;
                    (4.0 + pitch * th / TAU - pitch * 0.6 * th.sin(), 12.0 + 6.0 * th.cos())
                })
                .map(|(x, y)| (x.clamp(2.0, 22.0), y))
                .collect();
            g.line(&loops);
        }
        Icon::AddVertex => {
            // A polyline, and a grip with a plus where a corner goes.
            g.line(&[(3.0, 19.0), (10.0, 9.0), (21.0, 15.0)]);
            g.closed(&[(8.0, 7.0), (12.0, 7.0), (12.0, 11.0), (8.0, 11.0)]);
            g.line(&[(17.0, 3.0), (17.0, 9.0)]);
            g.line(&[(14.0, 6.0), (20.0, 6.0)]);
        }
        Icon::DeleteVertex => {
            // A polyline straightened where a corner was, and a minus.
            g.line(&[(3.0, 19.0), (21.0, 15.0)]);
            g.closed(&[(8.0, 15.0), (12.0, 15.0), (12.0, 19.0), (8.0, 19.0)]);
            g.line(&[(14.0, 6.0), (20.0, 6.0)]);
            if !compact {
                g.line(&[(5.5, 15.0), (10.0, 9.0), (13.0, 10.5)]);
            }
        }
        Icon::ConvertSpline => {
            // A spline, and arrows turning one way and back: from points on it to points off it.
            g.cubic([(3.0, 15.0), (7.0, 6.0), (11.0, 22.0), (15.0, 13.0)]);
            g.circle((3.0, 15.0), 1.5);
            g.closed(&[(13.5, 11.5), (16.5, 11.5), (16.5, 14.5), (13.5, 14.5)]);
            g.arc((18.0, 7.0), 3.5, 180.0, 450.0);
            g.line(&[(14.5, 4.5), (14.5, 7.0), (17.0, 7.0)]);
        }
        Icon::TrimSingle => {
            // A boundary, and a line reaching to it.
            g.line(&[(19.5, 3.0), (19.5, 21.0)]);
            g.line(&[(3.0, 12.0), (16.5, 12.0)]);
            g.line(&[(13.5, 9.0), (16.5, 12.0), (13.5, 15.0)]);
        }
        Icon::TrimMultiple => {
            // A boundary, and two lines reaching to it.
            g.line(&[(19.5, 3.0), (19.5, 21.0)]);
            g.line(&[(3.0, 7.0), (16.5, 7.0)]);
            g.line(&[(3.0, 17.0), (16.5, 17.0)]);
            if !compact {
                g.line(&[(13.5, 4.0), (16.5, 7.0), (13.5, 10.0)]);
                g.line(&[(13.5, 14.0), (16.5, 17.0), (13.5, 20.0)]);
            }
        }
        Icon::CutGeometry => {
            // A block with a box-shaped notch taken out of its top, and the box that took it, sunk into the notch.
            g.closed(&[(3.0, 9.0), (9.0, 9.0), (9.0, 14.0), (15.0, 14.0), (15.0, 9.0), (21.0, 9.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(9.0, 9.0), (9.0, 4.0), (15.0, 4.0), (15.0, 9.0)]);
        }
        Icon::UncutGeometry => {
            // The block whole again, the box lifted clear of it.
            g.closed(&[(3.0, 11.0), (21.0, 11.0), (21.0, 21.0), (3.0, 21.0)]);
            g.closed(&[(9.0, 2.0), (15.0, 2.0), (15.0, 7.0), (9.0, 7.0)]);
        }
        Icon::BringToFront => {
            // Two overlapping sheets, the upper right one whole over the lower left one.
            g.closed(&[(10.0, 3.0), (21.0, 3.0), (21.0, 14.0), (10.0, 14.0)]);
            g.line(&[(10.0, 10.0), (3.0, 10.0), (3.0, 21.0), (14.0, 21.0), (14.0, 14.0)]);
        }
        Icon::SendToBack => {
            // The same two sheets, the upper right one gone behind the lower left one.
            g.closed(&[(3.0, 10.0), (14.0, 10.0), (14.0, 21.0), (3.0, 21.0)]);
            g.line(&[(10.0, 10.0), (10.0, 3.0), (21.0, 3.0), (21.0, 14.0), (14.0, 14.0)]);
        }
        Icon::JoinGeometry | Icon::SwitchJoinOrder | Icon::UnjoinGeometry => {
            // An upright block through a level one, drawn as one outline. Joined, the upright one runs whole through the
            // crossing and the level one stops at it; switched, the level one runs whole; unjoined, each is drawn whole.
            g.closed(&[
                (9.0, 3.0),
                (15.0, 3.0),
                (15.0, 10.0),
                (21.0, 10.0),
                (21.0, 16.0),
                (15.0, 16.0),
                (15.0, 21.0),
                (9.0, 21.0),
                (9.0, 16.0),
                (3.0, 16.0),
                (3.0, 10.0),
                (9.0, 10.0),
            ]);
            if icon != Icon::SwitchJoinOrder {
                g.line(&[(9.0, 10.0), (9.0, 16.0)]);
                g.line(&[(15.0, 10.0), (15.0, 16.0)]);
            }
            if icon != Icon::JoinGeometry {
                g.line(&[(9.0, 10.0), (15.0, 10.0)]);
                g.line(&[(9.0, 16.0), (15.0, 16.0)]);
            }
        }
        Icon::JoinRoofs => {
            // In plan, a lower gable running into the slope of a larger roof: one outline, its eaves turning into valleys that
            // meet at the end of its ridge.
            g.closed(&[(10.0, 3.0), (21.0, 3.0), (21.0, 21.0), (10.0, 21.0), (10.0, 16.0), (3.0, 16.0), (3.0, 8.0), (10.0, 8.0)]);
            g.line(&[(10.0, 8.0), (13.5, 12.0), (10.0, 16.0)]);
            g.line(&[(3.0, 12.0), (13.5, 12.0)]);
            g.line(&[(17.0, 3.0), (17.0, 21.0)]);
        }
        Icon::UnjoinRoofs => {
            // The same two roofs apart, each whole.
            g.closed(&[(12.0, 3.0), (21.0, 3.0), (21.0, 21.0), (12.0, 21.0)]);
            g.line(&[(17.0, 3.0), (17.0, 21.0)]);
            g.closed(&[(3.0, 8.0), (9.0, 8.0), (9.0, 16.0), (3.0, 16.0)]);
            g.line(&[(3.0, 12.0), (9.0, 12.0)]);
        }
        Icon::Split => {
            // Two separated segments with a narrow cut mark.
            g.closed(&[(3.0, 8.0), (9.0, 8.0), (9.0, 16.0), (3.0, 16.0)]);
            g.closed(&[(15.0, 8.0), (21.0, 8.0), (21.0, 16.0), (15.0, 16.0)]);
            g.line(&[(13.0, 3.0), (11.0, 21.0)]);
        }
        Icon::Dimension => {
            g.line(&[(4.0, 5.0), (4.0, 21.0)]);
            g.line(&[(20.0, 5.0), (20.0, 21.0)]);
            g.line(&[(2.0, 16.0), (22.0, 16.0)]);
            g.line(&[(2.0, 18.0), (6.0, 14.0)]);
            g.line(&[(18.0, 18.0), (22.0, 14.0)]);
            g.line(&[(9.0, 9.0), (15.0, 9.0)]);
        }
        Icon::Tag => {
            // A readable tag box with a connected leader.
            g.closed(&[(8.0, 4.0), (21.0, 4.0), (21.0, 13.0), (8.0, 13.0)]);
            g.line(&[(8.0, 13.0), (3.0, 20.0)]);
            g.line(&[(12.0, 8.5), (17.0, 8.5)]);
        }
        Icon::MaterialTag => {
            // A tag whose leader ends with a dot in a layered wall.
            g.closed(&[(9.0, 3.0), (21.0, 3.0), (21.0, 10.0), (9.0, 10.0)]);
            g.line(&[(9.0, 6.5), (6.0, 6.5), (6.0, 16.0)]);
            g.closed(&[(3.0, 13.0), (21.0, 13.0), (21.0, 21.0), (3.0, 21.0)]);
            if !compact {
                g.line(&[(3.0, 18.5), (21.0, 18.5)]);
                g.line(&[(12.0, 6.5), (18.0, 6.5)]);
            }
        }
        Icon::Keynote => {
            // A number in a hexagon, its line to a dot, and the note beside.
            g.closed(&[(5.0, 3.0), (12.0, 3.0), (15.0, 8.0), (12.0, 13.0), (5.0, 13.0), (2.0, 8.0)]);
            g.line(&[(7.0, 6.5), (9.0, 5.5), (9.0, 10.5)]);
            g.line(&[(8.5, 13.0), (8.5, 21.0)]);
            g.line(&[(7.0, 21.0), (10.0, 21.0)]);
            if !compact {
                g.line(&[(17.0, 6.0), (22.0, 6.0)]);
                g.line(&[(17.0, 10.0), (22.0, 10.0)]);
            }
        }
        Icon::Keynotes => {
            // The list of them: a hexagon and its note, over and over.
            for y in if compact { &[7.0, 17.0][..] } else { &[5.0, 12.0, 19.0][..] } {
                g.closed(&[(3.0, *y), (4.5, y - 2.6), (7.5, y - 2.6), (9.0, *y), (7.5, y + 2.6), (4.5, y + 2.6)]);
                g.line(&[(12.0, *y), (21.0, *y)]);
            }
        }
        Icon::TagAll => {
            // Two separated annotation tags, avoiding three unreadable overlapping boxes.
            g.closed(&[(3.0, 3.0), (15.0, 3.0), (15.0, 10.0), (3.0, 10.0)]);
            g.closed(&[(7.0, 14.0), (21.0, 14.0), (21.0, 21.0), (7.0, 21.0)]);
            g.line(&[(9.0, 10.0), (5.0, 14.0)]);
            g.line(&[(7.0, 21.0), (3.0, 21.0)]);
            if !compact {
                g.line(&[(6.0, 6.5), (11.0, 6.5)]);
                g.line(&[(11.0, 17.5), (17.0, 17.5)]);
            }
        }
        Icon::Spelling => {
            // A letter, checked.
            g.line(&[(3.0, 13.0), (7.0, 3.5), (11.0, 13.0)]);
            g.line(&[(4.5, 9.5), (9.5, 9.5)]);
            g.line(&[(12.0, 17.5), (15.0, 20.5), (21.0, 13.5)]);
            if !compact {
                g.line(&[(3.0, 18.0), (9.0, 18.0)]);
            }
        }
        Icon::CheckTags => {
            // A tag, looked over.
            g.closed(&[(3.0, 4.0), (19.0, 4.0), (19.0, 12.0), (3.0, 12.0)]);
            g.line(&[(9.0, 17.0), (13.0, 21.0), (21.0, 13.5)]);
            if !compact {
                g.line(&[(6.0, 8.0), (14.0, 8.0)]);
            }
        }
        Icon::ArrangeTags => {
            // A tag stepping clear of the lines under it.
            g.closed(&[(9.0, 3.0), (21.0, 3.0), (21.0, 10.0), (9.0, 10.0)]);
            g.line(&[(3.0, 21.0), (21.0, 21.0)]);
            g.line(&[(3.0, 17.0), (21.0, 17.0)]);
            g.line(&[(5.0, 14.0), (5.0, 5.0)]);
            g.line(&[(2.5, 7.5), (5.0, 5.0), (7.5, 7.5)]);
            if !compact {
                g.line(&[(12.0, 6.5), (18.0, 6.5)]);
            }
        }
        Icon::View3D => {
            // Match the supplied house reference: a broad roof plane, slight
            // eave overhangs, an uninterrupted gable face and a tall doorway.
            g.closed(&[(6.75, 7.5), (15.75, 3.0), (21.0, 9.75), (12.0, 14.25)]);
            g.line(&[(2.85, 10.5), (6.75, 7.5)]);
            g.line(&[(3.5, 10.0), (3.5, 16.75), (12.0, 21.0), (20.5, 16.75), (20.5, 10.0)]);
            g.line(&[(12.0, 14.25), (12.0, 21.0)]);
            if compact {
                // Preserve the doorway, widening it to keep a clear interior.
                g.line(&[(5.75, 17.875), (5.75, 12.625), (9.25, 14.375), (9.25, 19.625)]);
            } else {
                g.line(&[(6.25, 18.125), (6.25, 12.875), (8.75, 14.125), (8.75, 19.375)]);
            }
        }
        Icon::Section => {
            // A section head, broken cut line and perpendicular end tick.
            g.closed(&[(3.0, 8.0), (3.0, 16.0), (9.0, 16.0)]);
            g.line(&[(9.0, 16.0), (12.0, 16.0)]);
            g.line(&[(15.0, 16.0), (18.0, 16.0)]);
            g.line(&[(21.0, 12.0), (21.0, 20.0)]);
        }
        Icon::DetailView => {
            // A callout's fragment, and its numbered circle on a leader.
            g.closed(&[(3.0, 4.0), (15.0, 4.0), (15.0, 13.0), (3.0, 13.0)]);
            g.circle((18.0, 17.5), 3.5);
            g.line(&[(15.0, 13.0), (16.2, 15.3)]);
        }
        Icon::DraftingView => {
            // A corner section of a wall, hatched, with break lines at its ends: a drafting detail.
            g.closed(&[(4.0, 4.0), (20.0, 4.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (4.0, 20.0)]);
            g.line(&[(4.5, 12.0), (12.0, 4.5)]);
            g.line(&[(4.5, 16.0), (16.0, 4.5)]);
            g.line(&[(4.5, 20.0), (20.0, 4.5)]);
            g.line(&[(8.0, 20.0), (20.0, 8.0)]);
            // The break at the right end, and its extension line.
            g.line(&[(21.0, 3.2), (21.0, 10.8)]);
            g.line(&[(20.0, 5.4), (19.2, 6.4), (21.0, 7.0), (19.2, 7.6), (20.0, 8.6)]);
            // The break at the bottom end, and its extension line.
            g.line(&[(3.2, 21.0), (10.8, 21.0)]);
            g.line(&[(5.4, 20.0), (6.4, 19.2), (7.0, 21.0), (7.6, 19.2), (8.6, 20.0)]);
        }
        Icon::ScopeBox => {
            // A scope box: an outline of dashes, and a grip at one corner.
            for (a, b) in [
                ((3.0, 5.0), (8.0, 5.0)),
                ((11.0, 5.0), (16.0, 5.0)),
                ((19.0, 5.0), (19.0, 10.0)),
                ((19.0, 13.0), (19.0, 19.0)),
                ((16.0, 19.0), (11.0, 19.0)),
                ((8.0, 19.0), (3.0, 19.0)),
                ((3.0, 16.0), (3.0, 11.0)),
                ((3.0, 8.0), (3.0, 5.0)),
            ] {
                g.line(&[a, b]);
            }
            g.closed(&[(17.0, 3.0), (21.0, 3.0), (21.0, 7.0), (17.0, 7.0)]);
        }
        Icon::Elevation => {
            // An elevation direction marker, with the triangle above the circular head.
            g.closed(&[(7.0, 10.0), (12.0, 3.0), (17.0, 10.0)]);
            g.circle((12.0, 16.0), 5.0);
        }
        Icon::Camera => {
            // A camera body with its lens, and the viewfinder hump on top.
            g.closed(&[(3.0, 8.0), (7.5, 8.0), (9.5, 4.5), (14.5, 4.5), (16.5, 8.0), (21.0, 8.0), (21.0, 19.0), (3.0, 19.0)]);
            g.circle((12.0, 13.75), 3.6);
            g.circle((12.0, 13.75), 1.6);
        }
        Icon::Sheet => {
            // A drawing sheet and title block; shared edges are drawn once.
            g.closed(&[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0)]);
            g.line(&[(13.0, 14.0), (21.0, 14.0)]);
            g.line(&[(13.0, 14.0), (13.0, 19.0)]);
            if !compact {
                g.line(&[(17.0, 14.0), (17.0, 19.0)]);
            }
        }
        Icon::PlaceView => {
            // A sheet with a placed viewport and an unobstructed add mark.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(6.0, 7.0), (13.0, 7.0), (13.0, 14.0), (6.0, 14.0)]);
            g.line(&[(17.0, 11.0), (17.0, 17.0)]);
            g.line(&[(14.0, 14.0), (20.0, 14.0)]);
        }
        Icon::Column => {
            g.closed(&[
                (6.0, 4.0),
                (18.0, 4.0),
                (18.0, 7.0),
                (15.0, 7.0),
                (15.0, 17.0),
                (18.0, 17.0),
                (18.0, 20.0),
                (6.0, 20.0),
                (6.0, 17.0),
                (9.0, 17.0),
                (9.0, 7.0),
                (6.0, 7.0),
            ]);
            g.line(&[(9.0, 7.0), (15.0, 7.0)]);
            g.line(&[(9.0, 17.0), (15.0, 17.0)]);
        }
        Icon::Beam => {
            // A connected I-section with equal flange thickness and a centered web.
            g.closed(&[
                (4.0, 4.0),
                (20.0, 4.0),
                (20.0, 7.0),
                (14.0, 7.0),
                (14.0, 17.0),
                (20.0, 17.0),
                (20.0, 20.0),
                (4.0, 20.0),
                (4.0, 17.0),
                (10.0, 17.0),
                (10.0, 7.0),
                (4.0, 7.0),
            ]);
        }
        Icon::Rebar => {
            // A stirrup: a bar bent into a closed square, its two ends hooked in at one corner.
            g.closed(&[(6.0, 3.0), (18.0, 3.0), (21.0, 6.0), (21.0, 18.0), (18.0, 21.0), (6.0, 21.0), (3.0, 18.0), (3.0, 6.0)]);
            g.line(&[(18.0, 3.0), (10.0, 10.0)]);
            g.line(&[(21.0, 6.0), (14.0, 14.0)]);
        }
        Icon::CutPlan => {
            // A stock bar in its pieces, and the scissors.
            g.closed(&[(3.0, 3.0), (12.0, 3.0), (12.0, 6.0), (3.0, 6.0)]);
            g.closed(&[(15.0, 3.0), (21.0, 3.0), (21.0, 6.0), (15.0, 6.0)]);
            g.line(&[(9.0, 9.0), (14.0, 17.0)]);
            g.line(&[(15.0, 9.0), (10.0, 17.0)]);
            g.circle((8.5, 19.0), 2.2);
            g.circle((15.5, 19.0), 2.2);
        }
        Icon::FramingSystem => {
            // Joists between two rims.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 7.0), (3.0, 7.0)]);
            g.closed(&[(3.0, 17.0), (21.0, 17.0), (21.0, 20.0), (3.0, 20.0)]);
            for x in [4.0, 9.3, 14.7, 20.0] {
                g.line(&[(x, 7.0), (x, 17.0)]);
            }
        }
        Icon::PlaceMember => {
            // One member, and a plus.
            g.closed(&[(2.0, 11.0), (4.5, 9.5), (20.0, 17.0), (20.0, 20.0), (17.5, 21.5), (2.0, 14.0)]);
            g.line(&[(2.0, 11.0), (17.5, 18.5), (17.5, 21.5)]);
            g.line(&[(17.5, 18.5), (20.0, 17.0)]);
            g.line(&[(17.0, 3.0), (17.0, 10.0)]);
            g.line(&[(13.5, 6.5), (20.5, 6.5)]);
        }
        Icon::Truss => {
            // A gable truss: its chords, and webs making a W between them.
            g.closed(&[(2.0, 18.0), (12.0, 6.0), (22.0, 18.0)]);
            g.line(&[(7.0, 12.0), (9.0, 18.0), (12.0, 6.0), (15.0, 18.0), (17.0, 12.0)]);
        }
        Icon::Frame | Icon::Unframe => {
            // A framed wall: a double top plate and a bottom plate with studs standing between them; Remove Framing keeps the
            // first stud and a minus where the others stood.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 7.0), (3.0, 7.0)]);
            g.closed(&[(3.0, 17.0), (21.0, 17.0), (21.0, 20.0), (3.0, 20.0)]);
            if !compact {
                g.line(&[(3.0, 5.5), (21.0, 5.5)]);
            }
            let studs: &[f32] = if matches!(icon, Icon::Unframe) { &[5.0] } else { &[5.0, 12.0, 19.0] };
            for &x in studs {
                if compact {
                    g.line(&[(x, 7.0), (x, 17.0)]);
                } else {
                    g.line(&[(x - 1.0, 7.0), (x - 1.0, 17.0)]);
                    g.line(&[(x + 1.0, 7.0), (x + 1.0, 17.0)]);
                }
            }
            if matches!(icon, Icon::Unframe) {
                g.line(&[(10.0, 12.0), (19.0, 12.0)]);
            }
        }
        Icon::Footing => {
            // A centered column on an isolated pad, with a single joined silhouette.
            g.closed(&[(9.0, 4.0), (15.0, 4.0), (15.0, 12.0), (20.0, 12.0), (20.0, 19.0), (4.0, 19.0), (4.0, 12.0), (9.0, 12.0)]);
            g.line(&[(9.0, 12.0), (15.0, 12.0)]);
            if !compact {
                g.line(&[(4.0, 16.0), (20.0, 16.0)]);
            }
        }
        Icon::WallFooting => {
            // A broad wall over a continuous strip footing, distinct from the isolated pad.
            g.closed(&[(6.0, 4.0), (18.0, 4.0), (18.0, 12.0), (21.0, 12.0), (21.0, 19.0), (3.0, 19.0), (3.0, 12.0), (6.0, 12.0)]);
            g.line(&[(6.0, 12.0), (18.0, 12.0)]);
            if !compact {
                g.line(&[(9.0, 4.0), (9.0, 12.0)]);
                g.line(&[(15.0, 4.0), (15.0, 12.0)]);
            }
        }
        Icon::Pipe => {
            // Parallel barrel edges, a visible elliptical bore at the near end
            // and only the outside half of the far end. All joins are tangent.
            g.line(&[(4.0, 15.0), (15.0, 4.0)]);
            g.line(&[(9.0, 20.0), (20.0, 9.0)]);
            g.ellipse((6.5, 17.5), (2.5, 2.5), (-1.0, 1.0), true);
            if compact {
                g.line(&[(15.0, 4.0), (20.0, 9.0)]);
            } else {
                g.ellipse((17.5, 6.5), (2.5, 2.5), (-1.0, 1.0), false);
            }
        }
        Icon::PipeSettings => {
            // A pipe, and a cogwheel over its far end.
            g.line(&[(3.0, 9.0), (13.0, 3.0)]);
            g.line(&[(6.0, 14.0), (10.0, 11.5)]);
            g.ellipse((4.5, 11.5), (1.5, 2.5), (-1.0, 0.6), true);
            g.circle((16.0, 16.0), 3.6);
            g.circle((16.0, 16.0), 1.2);
            for i in 0..8 {
                let (sin, cos) = (TAU * i as f32 / 8.0).sin_cos();
                g.line(&[(16.0 + 3.6 * cos, 16.0 + 3.6 * sin), (16.0 + 5.4 * cos, 16.0 + 5.4 * sin)]);
            }
        }
        Icon::Hanger => {
            // A trapeze: the slab, two rods, and the duct on the bar.
            g.line(&[(3.0, 3.0), (21.0, 3.0)]);
            g.line(&[(5.0, 3.0), (5.0, 20.0)]);
            g.line(&[(19.0, 3.0), (19.0, 20.0)]);
            g.line(&[(3.0, 20.0), (21.0, 20.0)]);
            g.closed(&[(8.0, 11.0), (16.0, 11.0), (16.0, 20.0), (8.0, 20.0)]);
        }
        Icon::Duct => {
            // A length of rectangular duct seen from its open end: the mouth with the thickness of its sheet, hollow, and the
            // three long edges that show, back to the far end.
            g.closed(&[(3.0, 9.0), (13.0, 9.0), (13.0, 20.0), (3.0, 20.0)]);
            g.line(&[(3.0, 9.0), (11.0, 4.0), (21.0, 4.0), (21.0, 15.0), (13.0, 20.0)]);
            g.line(&[(13.0, 9.0), (21.0, 4.0)]);
            if !compact {
                g.closed(&[(5.5, 11.5), (10.5, 11.5), (10.5, 17.5), (5.5, 17.5)]);
            }
        }
        Icon::Fixture => {
            // A washbasin with a curved bowl, tap and connected pedestal.
            g.line(&[(4.0, 10.0), (20.0, 10.0)]);
            g.line(&[(12.0, 10.0), (12.0, 5.0), (16.0, 5.0), (16.0, 7.0)]);
            g.line(&[(10.0, 16.0), (10.0, 20.0), (14.0, 20.0), (14.0, 16.0)]);
            g.cubic([(4.0, 10.0), (4.0, 18.0), (20.0, 18.0), (20.0, 10.0)]);
        }
        Icon::Fitting => {
            // A flanged pipe elbow with a smooth bend and consistent bore.
            g.line(&[(3.0, 5.0), (12.0, 5.0)]);
            g.line(&[(3.0, 11.0), (12.0, 11.0)]);
            g.line(&[(15.0, 14.0), (15.0, 21.0)]);
            g.line(&[(21.0, 14.0), (21.0, 21.0)]);
            g.line(&[(3.0, 3.0), (3.0, 13.0)]);
            g.line(&[(13.0, 21.0), (22.0, 21.0)]);
            g.cubic([(12.0, 5.0), (16.9706, 5.0), (21.0, 9.0294), (21.0, 14.0)]);
            g.cubic([(12.0, 11.0), (13.6569, 11.0), (15.0, 12.3431), (15.0, 14.0)]);
        }
        Icon::Accessory => {
            // A gate valve: two opposed cones, stem and handwheel.
            g.closed(&[(3.0, 10.0), (3.0, 20.0), (12.0, 15.0)]);
            g.closed(&[(21.0, 10.0), (21.0, 20.0), (12.0, 15.0)]);
            g.line(&[(12.0, 15.0), (12.0, 5.0)]);
            g.line(&[(8.0, 5.0), (16.0, 5.0)]);
        }
        Icon::Conduit => {
            // A bent electrical tube with concentric inner and outer bends.
            g.line(&[(4.0, 16.0), (12.0, 16.0)]);
            g.line(&[(4.0, 21.0), (12.0, 21.0)]);
            g.line(&[(15.0, 4.0), (15.0, 13.0)]);
            g.line(&[(20.0, 4.0), (20.0, 13.0)]);
            g.line(&[(15.0, 4.0), (20.0, 4.0)]);
            g.line(&[(4.0, 16.0), (4.0, 21.0)]);
            g.cubic([(12.0, 16.0), (13.6569, 16.0), (15.0, 14.6569), (15.0, 13.0)]);
            g.cubic([(12.0, 21.0), (16.4183, 21.0), (20.0, 17.4183), (20.0, 13.0)]);
        }
        Icon::CableTray => {
            // A ladder tray with three equally spaced rungs, taller than the window symbol.
            g.line(&[(3.0, 6.0), (21.0, 6.0)]);
            g.line(&[(3.0, 18.0), (21.0, 18.0)]);
            g.line(&[(6.0, 6.0), (6.0, 18.0)]);
            g.line(&[(12.0, 6.0), (12.0, 18.0)]);
            g.line(&[(18.0, 6.0), (18.0, 18.0)]);
        }
        Icon::Wire => {
            // A smooth continuous wire, replacing the zigzag that read as a resistor.
            g.cubic([(3.0, 15.0), (6.0, 3.0), (9.0, 3.0), (12.0, 12.0)]);
            g.cubic([(12.0, 12.0), (15.0, 21.0), (18.0, 21.0), (21.0, 9.0)]);
        }
        Icon::Equipment => {
            // A distribution board with a display and rows of breakers.
            g.closed(&[(5.0, 3.0), (19.0, 3.0), (19.0, 21.0), (5.0, 21.0)]);
            g.closed(&[(8.0, 7.0), (16.0, 7.0), (16.0, 11.0), (8.0, 11.0)]);
            g.line(&[(8.0, 15.0), (16.0, 15.0)]);
            if !compact {
                g.line(&[(8.0, 18.0), (16.0, 18.0)]);
            }
        }
        Icon::Device => {
            // An electrical outlet plate, with two slots and a centered earth contact.
            g.closed(&[(5.0, 3.0), (19.0, 3.0), (19.0, 21.0), (5.0, 21.0)]);
            g.line(&[(9.0, 8.0), (9.0, 12.0)]);
            g.line(&[(15.0, 8.0), (15.0, 12.0)]);
            g.line(&[(12.0, 16.0), (12.0, 18.0)]);
        }
        Icon::Luminaire => {
            // A pendant with a centered suspension, equal shade slopes and three light rays.
            g.line(&[(12.0, 3.0), (12.0, 8.0)]);
            g.closed(&[(8.0, 8.0), (16.0, 8.0), (20.0, 15.0), (4.0, 15.0)]);
            g.line(&[(12.0, 18.0), (12.0, 21.0)]);
            g.line(&[(7.0, 18.0), (5.0, 21.0)]);
            g.line(&[(17.0, 18.0), (19.0, 21.0)]);
        }
        Icon::AirTerminal => {
            // The Lightning Protection tool: a lightning rod and base, not an HVAC diffuser.
            g.line(&[(12.0, 3.0), (12.0, 17.0)]);
            g.line(&[(10.0, 6.0), (12.0, 3.0), (14.0, 6.0)]);
            g.closed(&[(8.0, 17.0), (16.0, 17.0), (19.0, 21.0), (5.0, 21.0)]);
        }
        Icon::DownConductor => {
            // A vertical down conductor held by three evenly spaced clips.
            g.line(&[(12.0, 3.0), (12.0, 21.0)]);
            g.line(&[(8.0, 6.0), (16.0, 6.0)]);
            g.line(&[(8.0, 12.0), (16.0, 12.0)]);
            g.line(&[(8.0, 18.0), (16.0, 18.0)]);
        }
        Icon::Electrode => {
            // The standard earth symbol: lead plus three progressively shorter bars.
            g.line(&[(12.0, 3.0), (12.0, 11.0)]);
            g.line(&[(5.0, 11.0), (19.0, 11.0)]);
            g.line(&[(8.0, 15.0), (16.0, 15.0)]);
            g.line(&[(10.0, 19.0), (14.0, 19.0)]);
        }
        Icon::InspectionBox => {
            // A buried inspection chamber with rim and accessible inner cover.
            g.line(&[(5.0, 7.0), (5.0, 21.0), (19.0, 21.0), (19.0, 7.0)]);
            g.line(&[(3.0, 7.0), (21.0, 7.0)]);
            g.closed(&[(9.0, 11.0), (15.0, 11.0), (15.0, 17.0), (9.0, 17.0)]);
        }
        Icon::GroundConductor => {
            // An earthing grid of intersecting conductors.
            g.line(&[(3.0, 8.0), (21.0, 8.0)]);
            g.line(&[(3.0, 16.0), (21.0, 16.0)]);
            g.line(&[(8.0, 3.0), (8.0, 21.0)]);
            g.line(&[(16.0, 3.0), (16.0, 21.0)]);
        }
        Icon::DataOutlet => {
            // An RJ45 jack with its keyed opening; small contact marks disappear in compact mode.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(7.0, 8.0), (17.0, 8.0), (17.0, 13.0), (15.0, 13.0), (15.0, 16.0), (9.0, 16.0), (9.0, 13.0), (7.0, 13.0)]);
            if !compact {
                g.line(&[(10.0, 8.0), (10.0, 11.0)]);
                g.line(&[(14.0, 8.0), (14.0, 11.0)]);
            }
        }
        Icon::VoiceOutlet => {
            // A telephone handset on an outlet plate; distinct from data ports.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(7.0, 12.0), (7.0, 10.0), (10.0, 8.0), (14.0, 8.0), (17.0, 10.0), (17.0, 12.0)]);
            g.line(&[(7.0, 12.0), (10.0, 12.0), (10.0, 10.0)]);
            g.line(&[(14.0, 10.0), (14.0, 12.0), (17.0, 12.0)]);
        }
        Icon::Rack => {
            // Three rack units with aligned handles; handles omitted at small sizes.
            g.closed(&[(5.0, 3.0), (19.0, 3.0), (19.0, 21.0), (5.0, 21.0)]);
            g.line(&[(5.0, 9.0), (19.0, 9.0)]);
            g.line(&[(5.0, 15.0), (19.0, 15.0)]);
            if !compact {
                g.line(&[(8.0, 6.0), (10.0, 6.0)]);
                g.line(&[(8.0, 12.0), (10.0, 12.0)]);
                g.line(&[(8.0, 18.0), (10.0, 18.0)]);
            }
        }
        Icon::PatchPanel => {
            // A port strip with evenly spaced sockets; compact ports become clean marks.
            if compact {
                g.closed(&[(3.0, 6.0), (21.0, 6.0), (21.0, 18.0), (3.0, 18.0)]);
                g.line(&[(7.0, 10.0), (7.0, 14.0)]);
                g.line(&[(12.0, 10.0), (12.0, 14.0)]);
                g.line(&[(17.0, 10.0), (17.0, 14.0)]);
            } else {
                g.closed(&[(3.0, 6.0), (21.0, 6.0), (21.0, 18.0), (3.0, 18.0)]);
                g.closed(&[(6.0, 10.0), (9.0, 10.0), (9.0, 14.0), (6.0, 14.0)]);
                g.closed(&[(15.0, 10.0), (18.0, 10.0), (18.0, 14.0), (15.0, 14.0)]);
            }
            if !compact {
                g.line(&[(12.0, 10.0), (12.0, 14.0)]);
            }
        }
        Icon::Cabling => {
            // Three parallel cables, with identical bends and even spacing.
            g.line(&[(3.0, 3.0), (8.0, 3.0), (14.0, 9.0), (21.0, 9.0)]);
            g.line(&[(3.0, 9.0), (8.0, 9.0), (14.0, 15.0), (21.0, 15.0)]);
            g.line(&[(3.0, 15.0), (8.0, 15.0), (14.0, 21.0), (21.0, 21.0)]);
        }
        // Treads of one depth, locked: two steps with a padlock over them.
        Icon::TreadLock => {
            g.line(&[(3.0, 21.0), (3.0, 18.0), (8.0, 18.0), (8.0, 15.0), (13.0, 15.0), (13.0, 12.0)]);
            g.closed(&[(13.0, 9.0), (21.0, 9.0), (21.0, 16.0), (13.0, 16.0)]);
            g.arc((17.0, 9.0), 2.5, 180.0, 360.0);
            g.line(&[(17.0, 12.0), (17.0, 13.5)]);
        }
        Icon::StairFromTop => {
            // Steps, and an arrow coming down them from the top.
            g.line(&[(3.0, 21.0), (3.0, 17.0), (8.0, 17.0), (8.0, 13.0), (13.0, 13.0), (13.0, 9.0), (21.0, 9.0)]);
            g.line(&[(18.0, 3.0), (18.0, 7.0)]);
            g.line(&[(15.5, 4.5), (18.0, 7.0), (20.5, 4.5)]);
            g.line(&[(18.0, 7.0), (10.0, 15.0)]);
        }
        Icon::StairCheck => {
            // Steps, and a tick.
            g.line(&[(3.0, 21.0), (3.0, 17.0), (7.0, 17.0), (7.0, 13.0), (11.0, 13.0), (11.0, 9.0), (15.0, 9.0)]);
            g.line(&[(13.0, 17.0), (16.0, 20.0), (21.0, 13.0)]);
        }
        Icon::StairNumber => {
            // Steps, and a number in its ring.
            g.line(&[(3.0, 21.0), (3.0, 17.0), (7.0, 17.0), (7.0, 13.0), (11.0, 13.0), (11.0, 9.0), (15.0, 9.0)]);
            g.circle((17.0, 16.5), 4.5);
            g.line(&[(16.0, 15.2), (17.3, 14.2), (17.3, 19.0)]);
        }
        Icon::StairDimension => {
            // Steps, and a dimension line under them with its two ticks.
            g.line(&[(3.0, 16.0), (3.0, 12.0), (8.0, 12.0), (8.0, 8.0), (13.0, 8.0), (13.0, 4.0), (18.0, 4.0)]);
            g.line(&[(3.0, 20.0), (18.0, 20.0)]);
            g.line(&[(3.0, 18.0), (3.0, 22.0)]);
            g.line(&[(18.0, 18.0), (18.0, 22.0)]);
        }
        Icon::StairSketch => {
            // Risers as loose lines, each with its two ends.
            for x in [5.0, 10.0, 15.0, 20.0] {
                g.line(&[(x, 5.0), (x, 19.0)]);
                g.closed(&[(x - 1.0, 4.0), (x + 1.0, 4.0), (x + 1.0, 6.0), (x - 1.0, 6.0)]);
                g.closed(&[(x - 1.0, 18.0), (x + 1.0, 18.0), (x + 1.0, 20.0), (x - 1.0, 20.0)]);
            }
        }
        Icon::StairLevels => {
            // Two levels, a stair between them.
            g.line(&[(2.0, 21.0), (22.0, 21.0)]);
            g.line(&[(2.0, 5.0), (22.0, 5.0)]);
            g.line(&[(5.0, 21.0), (5.0, 17.0), (9.0, 17.0), (9.0, 13.0), (13.0, 13.0), (13.0, 9.0), (17.0, 9.0), (17.0, 5.0)]);
        }
        Icon::Landing => {
            g.closed(&[(3.0, 20.0), (3.0, 17.0), (6.0, 17.0), (6.0, 13.0), (17.0, 13.0), (17.0, 9.0), (21.0, 9.0), (21.0, 20.0)]);
            g.line(&[(8.0, 10.0), (15.0, 10.0)]);
        }
        Icon::Stair => {
            g.closed(&[
                (4.0, 20.0),
                (4.0, 16.0),
                (8.0, 16.0),
                (8.0, 12.0),
                (12.0, 12.0),
                (12.0, 8.0),
                (16.0, 8.0),
                (16.0, 4.0),
                (20.0, 4.0),
                (20.0, 20.0),
            ]);
        }
        Icon::Roof => {
            g.closed(&[(3.0, 12.0), (12.0, 4.0), (21.0, 12.0), (19.0, 14.0), (12.0, 7.777778), (5.0, 14.0)]);
            g.line(&[(6.0, 13.111111), (6.0, 20.0), (18.0, 20.0), (18.0, 13.111111)]);
        }
        Icon::Theme => {
            // An outlined half-disc with an interior semicircle; no solid fill.
            g.line(&[(12.0, 3.0), (12.0, 21.0)]);
            g.circle((12.0, 12.0), 9.0);
            g.arc((12.0, 12.0), 5.0, -90.0, 90.0);
        }
        Icon::Text => {
            g.line(&[(4.0, 20.0), (12.0, 4.0), (20.0, 20.0)]);
            g.line(&[(7.0, 14.0), (17.0, 14.0)]);
        }
        Icon::Coordinates => {
            // A survey mark: a ring on cross hairs, and the north it reads from at its top.
            g.circle((12.0, 13.0), 5.5);
            g.line(&[(12.0, 9.5), (12.0, 21.0)]);
            g.line(&[(3.0, 13.0), (21.0, 13.0)]);
            g.closed(&[(12.0, 2.0), (14.5, 6.0), (9.5, 6.0)]);
        }
        Icon::ProjectNorth => {
            // A north arrowhead inside a turn arrow open at the top, turning counter-clockwise, as Rotate Project North
            // turns the model.
            g.arc((12.0, 12.0), 9.5, -58.0, 238.0);
            g.line(&[(17.03, 3.94), (21.4, 3.37), (18.43, 8.12)]);
            g.closed(&[(12.0, 1.5), (15.5, 13.0), (12.0, 10.5), (8.5, 13.0)]);
        }
        Icon::Spot => {
            g.line(&[(3.0, 16.0), (21.0, 16.0)]);
            g.closed(&[(5.0, 8.0), (13.0, 8.0), (9.0, 16.0)]);
            g.line(&[(15.0, 7.0), (21.0, 7.0)]);
            g.line(&[(15.0, 11.0), (19.0, 11.0)]);
        }
        Icon::ConvertLines => {
            // As Add Split Line's: a slab's top, a crease across it, dashed where it's a folding line, solid where it's
            // become a split line, its end ringed.
            g.closed(&[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0)]);
            g.line(&[(5.0, 17.0), (7.0, 15.6)]);
            g.line(&[(9.0, 14.2), (11.0, 12.8)]);
            g.line(&[(13.0, 11.4), (19.0, 7.0)]);
            g.circle((19.0, 7.0), 1.6);
        }
        Icon::SpotCoordinate => {
            // A cross on the point, a leader up and right to a shoulder, and two lines of numbers over it.
            g.line(&[(2.0, 19.0), (8.0, 19.0)]);
            g.line(&[(5.0, 16.0), (5.0, 22.0)]);
            g.line(&[(5.0, 19.0), (11.0, 11.0), (22.0, 11.0)]);
            g.line(&[(12.0, 4.0), (21.0, 4.0)]);
            g.line(&[(12.0, 8.0), (19.0, 8.0)]);
        }
        Icon::NorthArrow => {
            g.line(&[(12.0, 21.0), (12.0, 11.0)]);
            g.line(&[(8.0, 15.0), (12.0, 11.0), (16.0, 15.0)]);
            g.line(&[(9.5, 8.0), (9.5, 3.0), (14.5, 8.0), (14.5, 3.0)]);
        }
        Icon::SpotSlope => {
            // A falling top, an arrow down it, and its fall written over.
            g.line(&[(3.0, 13.0), (21.0, 19.0)]);
            g.line(&[(6.0, 9.0), (18.0, 13.0)]);
            g.line(&[(14.0, 9.5), (18.0, 13.0), (13.5, 14.0)]);
            g.line(&[(4.0, 4.0), (9.0, 4.0)]);
        }
        Icon::Angular => {
            // Two rays and their shared-center angular dimension arc.
            g.line(&[(4.0, 20.0), (21.0, 20.0)]);
            g.line(&[(4.0, 20.0), (14.0, 3.0)]);
            g.arc((4.0, 20.0), 10.0, -59.534454, 0.0);
        }
        Icon::Radial => {
            // A radius arrow from the center toward the circle; no filled center dot.
            let diagonal = 9.0 * std::f32::consts::FRAC_1_SQRT_2;
            let tip = (12.0 + diagonal, 12.0 - diagonal);
            g.line(&[(12.0, 12.0), tip]);
            g.line(&[(tip.0 - 4.0, tip.1), tip, (tip.0, tip.1 + 4.0)]);
            g.circle((12.0, 12.0), 9.0);
        }
        Icon::Linear => {
            // Two points at different heights, measured across: witness lines up from them to a level dimension line.
            g.circle((5.0, 19.0), 1.5);
            g.circle((19.0, 12.0), 1.5);
            g.line(&[(5.0, 17.0), (5.0, 4.0)]);
            g.line(&[(19.0, 10.0), (19.0, 4.0)]);
            g.line(&[(3.0, 7.0), (21.0, 7.0)]);
            g.line(&[(3.0, 9.0), (7.0, 5.0)]);
            g.line(&[(17.0, 9.0), (21.0, 5.0)]);
        }
        Icon::Diameter => {
            // A line across a circle through its centre, an arrowhead at either edge.
            let d = 9.0 * std::f32::consts::FRAC_1_SQRT_2;
            let (a, b) = ((12.0 - d, 12.0 + d), (12.0 + d, 12.0 - d));
            g.circle((12.0, 12.0), 9.0);
            g.line(&[a, b]);
            g.line(&[(b.0 - 4.0, b.1), b, (b.0, b.1 + 4.0)]);
            g.line(&[(a.0 + 4.0, a.1), a, (a.0, a.1 - 4.0)]);
        }
        Icon::ArcLength => {
            // An arc, and a dimension's arc round the same centre past it, with radial witness lines and ticks at its ends.
            g.arc((12.0, 20.0), 6.0, -150.0, -30.0);
            g.arc((12.0, 20.0), 10.0, -150.0, -30.0);
            let at = |r: f32, deg: f32| (12.0 + r * deg.to_radians().cos(), 20.0 + r * deg.to_radians().sin());
            g.line(&[at(7.5, -150.0), at(11.5, -150.0)]);
            g.line(&[at(7.5, -30.0), at(11.5, -30.0)]);
        }
        Icon::Crop => {
            g.line(&[(7.0, 3.0), (7.0, 17.0), (21.0, 17.0)]);
            g.line(&[(3.0, 7.0), (17.0, 7.0), (17.0, 21.0)]);
        }
        Icon::AnnotationCrop => {
            // The crop's two corners, and a letter with room round it between them.
            g.line(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]);
            g.line(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]);
            g.line(&[(8.0, 17.0), (12.0, 7.0), (16.0, 17.0)]);
            g.line(&[(9.6, 13.0), (14.4, 13.0)]);
        }
        Icon::Units => {
            // A rectangular unit rule with alternating graduations.
            g.closed(&[(3.0, 6.0), (21.0, 6.0), (21.0, 18.0), (3.0, 18.0)]);
            g.line(&[(7.0, 6.0), (7.0, 12.0)]);
            g.line(&[(12.0, 6.0), (12.0, 10.0)]);
            g.line(&[(17.0, 6.0), (17.0, 12.0)]);
        }
        Icon::Line => {
            // A segment between outlined endpoint handles; handles do not overlap its body.
            g.line(&[(7.0, 17.0), (17.0, 7.0)]);
            g.closed(&[(3.0, 17.0), (7.0, 17.0), (7.0, 21.0), (3.0, 21.0)]);
            g.closed(&[(17.0, 3.0), (21.0, 3.0), (21.0, 7.0), (17.0, 7.0)]);
        }
        Icon::ReferenceLine => {
            // A segment between round endpoints, crossed at its middle by the plane it carries: the family's Reference
            // Line, told apart from Reference Plane's segment between square handles.
            g.line(&[(6.4, 17.6), (17.6, 6.4)]);
            g.circle((5.0, 19.0), 2.0);
            g.circle((19.0, 5.0), 2.0);
            g.line(&[(9.0, 9.0), (15.0, 15.0)]);
        }
        Icon::Arc => {
            // A smooth curve joining two endpoint handles, with the midpoint indication omitted when small.
            g.closed(&[(3.0, 15.0), (7.0, 15.0), (7.0, 19.0), (3.0, 19.0)]);
            g.closed(&[(17.0, 15.0), (21.0, 15.0), (21.0, 19.0), (17.0, 19.0)]);
            g.cubic([(5.0, 15.0), (5.0, 3.0), (19.0, 3.0), (19.0, 15.0)]);
            // The third click: a smaller grip at its apex, where the arc passes through.
            g.closed(&[(10.0, 4.0), (14.0, 4.0), (14.0, 8.0), (10.0, 8.0)]);
        }
        Icon::FlipArrow => {
            // Two arrowheads on one shaft, over the dashed line it turns about.
            g.line(&[(3.0, 12.0), (21.0, 12.0)]);
            g.line(&[(7.0, 8.0), (3.0, 12.0), (7.0, 16.0)]);
            g.line(&[(17.0, 8.0), (21.0, 12.0), (17.0, 16.0)]);
            g.line(&[(12.0, 3.0), (12.0, 6.0)]);
            g.line(&[(12.0, 18.0), (12.0, 21.0)]);
        }
        Icon::Flip => {
            // Opposed arrows on either side of the wall centerline.
            g.closed(&[(3.0, 10.0), (21.0, 10.0), (21.0, 14.0), (3.0, 14.0)]);
            g.line(&[(12.0, 3.0), (12.0, 7.0)]);
            g.line(&[(9.0, 6.0), (12.0, 3.0), (15.0, 6.0)]);
            g.line(&[(12.0, 17.0), (12.0, 21.0)]);
            g.line(&[(9.0, 18.0), (12.0, 21.0), (15.0, 18.0)]);
        }
        Icon::Attach => {
            // A wall and an upward arrow toward its host roof; the wall outline leaves the arrow clear.
            g.line(&[(3.0, 8.0), (12.0, 3.0), (21.0, 8.0)]);
            g.line(&[(7.0, 13.0), (7.0, 21.0), (17.0, 21.0), (17.0, 13.0)]);
            g.line(&[(12.0, 14.0), (12.0, 7.0)]);
            g.line(&[(9.5, 9.5), (12.0, 7.0), (14.5, 9.5)]);
        }
        Icon::Ai => {
            // The letters themselves, A then I, as the one sign everyone reads for this.
            g.line(&[(2.5, 20.0), (9.0, 4.0), (15.5, 20.0)]);
            g.line(&[(5.0, 14.5), (13.0, 14.5)]);
            g.line(&[(20.5, 4.0), (20.5, 20.0)]);
        }
        Icon::EditProfile => {
            // A wall in elevation with a gable top, a hole in it, and a pencil on its edge.
            g.closed(&[(3.0, 21.0), (3.0, 11.0), (10.0, 5.0), (17.0, 11.0), (17.0, 21.0)]);
            g.closed(&[(7.0, 14.0), (11.0, 14.0), (11.0, 18.0), (7.0, 18.0)]);
            g.line(&[(14.0, 9.0), (19.0, 4.0)]);
            g.line(&[(16.0, 11.0), (21.0, 6.0)]);
            g.line(&[(19.0, 4.0), (21.0, 6.0)]);
            g.line(&[(14.0, 9.0), (13.0, 12.0), (16.0, 11.0)]);
        }
        Icon::ResetProfile => {
            // The wall's rectangle again, and the arrow of an undo round its corner.
            g.closed(&[(3.0, 21.0), (3.0, 9.0), (17.0, 9.0), (17.0, 21.0)]);
            g.line(&[(11.0, 5.0), (16.0, 3.0), (21.0, 6.0), (21.0, 12.0)]);
            g.line(&[(11.0, 5.0), (14.0, 2.5)]);
            g.line(&[(11.0, 5.0), (14.5, 7.5)]);
        }
        Icon::Detach => {
            g.line(&[(3.0, 8.0), (12.0, 3.0), (21.0, 8.0)]);
            g.line(&[(7.0, 15.0), (7.0, 21.0), (17.0, 21.0), (17.0, 15.0)]);
            g.line(&[(12.0, 8.0), (12.0, 15.0)]);
            g.line(&[(9.5, 12.5), (12.0, 15.0), (14.5, 12.5)]);
        }
        Icon::Floor => {
            g.closed(&[(3.0, 11.0), (13.0, 6.0), (21.0, 10.0), (11.0, 15.0)]);
            g.line(&[(3.0, 11.0), (3.0, 14.0), (11.0, 18.0), (21.0, 13.0), (21.0, 10.0)]);
            g.line(&[(11.0, 15.0), (11.0, 18.0)]);
        }
        Icon::WorkPlane => {
            // A plane seen at an angle, ruled once each way, and the arrow square to it.
            g.closed(&[(2.0, 16.0), (8.0, 10.0), (22.0, 10.0), (16.0, 16.0)]);
            g.line(&[(5.0, 13.0), (19.0, 13.0)]);
            g.line(&[(12.0, 10.0), (9.0, 16.0)]);
            g.line(&[(12.0, 13.0), (12.0, 3.0)]);
            g.line(&[(9.5, 5.5), (12.0, 3.0), (14.5, 5.5)]);
        }
        Icon::RefPlane => {
            // A reference plane seen edge on, as a plan draws it: a dashed line, and a grip at its end.
            let dashes: &[(f32, f32)] = if compact { &[(0.0, 5.0), (7.5, 13.0)] } else { &[(0.0, 3.0), (5.0, 8.0), (10.0, 13.0)] };
            for &(a, b) in dashes {
                g.line(&[(3.0 + a, 21.0 - a), (3.0 + b, 21.0 - b)]);
            }
            g.closed(&[(17.5, 2.5), (21.5, 2.5), (21.5, 6.5), (17.5, 6.5)]);
        }
        Icon::Ceiling => {
            // A suspended tiled ceiling above a separate floor datum; not a floating pair of bars.
            if compact {
                g.closed(&[(3.0, 8.0), (21.0, 8.0), (21.0, 12.0), (3.0, 12.0)]);
                g.line(&[(7.0, 4.0), (7.0, 8.0)]);
                g.line(&[(17.0, 4.0), (17.0, 8.0)]);
                g.line(&[(12.0, 8.0), (12.0, 12.0)]);
                g.line(&[(3.0, 20.0), (21.0, 20.0)]);
            } else {
                g.closed(&[(3.0, 8.0), (21.0, 8.0), (21.0, 12.0), (3.0, 12.0)]);
                g.line(&[(7.0, 4.0), (7.0, 8.0)]);
                g.line(&[(17.0, 4.0), (17.0, 8.0)]);
                g.line(&[(9.0, 8.0), (9.0, 12.0)]);
                g.line(&[(15.0, 8.0), (15.0, 12.0)]);
                g.line(&[(3.0, 20.0), (21.0, 20.0)]);
            }
        }
        Icon::Shaft => {
            // A crossed opening in plan, centered on a square keyline.
            g.closed(&[(4.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0)]);
            g.line(&[(4.0, 4.0), (20.0, 20.0)]);
            g.line(&[(20.0, 4.0), (4.0, 20.0)]);
        }
        Icon::FromMap => {
            // Buildings, as a map of them: three blocks of different heights.
            g.closed(&[(3.0, 21.0), (3.0, 12.0), (9.0, 12.0), (9.0, 21.0)]);
            g.closed(&[(9.0, 21.0), (9.0, 5.0), (15.0, 5.0), (15.0, 21.0)]);
            g.closed(&[(15.0, 21.0), (15.0, 14.0), (21.0, 14.0), (21.0, 21.0)]);
        }
        Icon::Toposolid => {
            // A slab of ground seen from above, a hump in the middle of its top.
            g.closed(&[(2.5, 14.0), (12.0, 9.5), (21.5, 14.0), (12.0, 18.5)]);
            g.line(&[(2.5, 14.0), (2.5, 17.0), (12.0, 21.5), (21.5, 17.0), (21.5, 14.0)]);
            if !compact {
                g.line(&[(12.0, 18.5), (12.0, 21.5)]);
            }
            g.line(&[(6.5, 14.2), (8.6, 12.8), (10.2, 9.6), (12.0, 8.2), (13.8, 9.6), (15.4, 12.8), (17.5, 14.2)]);
        }
        Icon::TerrainAnalysis => {
            // The slab of ground under a magnifying glass.
            g.line(&[(8.6, 11.0), (2.5, 14.0), (12.0, 18.5), (21.5, 14.0), (16.2, 11.4)]);
            if !compact {
                g.line(&[(2.5, 14.0), (2.5, 17.0), (12.0, 21.5), (21.5, 17.0), (21.5, 14.0)]);
            }
            g.circle((11.5, 7.6), 4.4);
            g.line(&[(14.7, 10.8), (18.6, 14.7)]);
        }
        Icon::Sprinkler => {
            // A head popped up from the ground, throwing to both sides.
            g.line(&[(3.0, 20.0), (21.0, 20.0)]);
            g.closed(&[(10.4, 20.0), (10.4, 12.0), (13.6, 12.0), (13.6, 20.0)]);
            g.line(&[(10.0, 10.0), (6.5, 6.2), (3.0, 7.6)]);
            g.line(&[(14.0, 10.0), (17.5, 6.2), (21.0, 7.6)]);
            if !compact {
                g.line(&[(11.0, 9.0), (9.4, 3.6)]);
                g.line(&[(13.0, 9.0), (14.6, 3.6)]);
            }
        }
        Icon::PlantingArea => {
            // A bed's edge with its plants in it.
            g.closed(&[(4.0, 6.0), (13.0, 3.5), (21.0, 7.0), (21.5, 15.0), (14.0, 19.0), (4.5, 17.0)]);
            for (x, y, r) in [(9.0, 9.0, 2.2), (15.5, 10.5, 2.6), (10.5, 14.5, 2.0)] {
                g.circle((x, y), r);
            }
        }
        Icon::Creeper => {
            // A climbing plant: its stem up a wall, a leaf to each side in turn.
            g.closed(&[(4.0, 2.5), (20.0, 2.5), (20.0, 21.5), (4.0, 21.5)]);
            g.line(&[(12.0, 21.5), (10.5, 17.0), (13.0, 12.0), (11.0, 7.5), (12.0, 4.5)]);
            g.closed(&[(10.5, 17.0), (7.0, 17.5), (6.5, 14.0)]);
            g.closed(&[(13.0, 12.0), (16.5, 12.5), (17.0, 9.0)]);
        }
        Icon::Hedge => {
            // A clipped hedge: a long block with a rounded, leafy top, on its line of trunks.
            g.closed(&[
                (2.0, 16.5),
                (2.0, 9.0),
                (3.2, 7.2),
                (5.2, 7.8),
                (7.0, 6.4),
                (9.2, 7.6),
                (12.0, 6.2),
                (14.8, 7.6),
                (17.0, 6.4),
                (18.8, 7.8),
                (20.8, 7.2),
                (22.0, 9.0),
                (22.0, 16.5),
            ]);
            for x in [5.5, 12.0, 18.5] {
                g.line(&[(x, 16.5), (x, 20.0)]);
            }
            if !compact {
                for (x, y) in [(6.0, 11.5), (10.5, 13.0), (14.0, 10.8), (18.0, 12.6)] {
                    g.line(&[(x - 1.0, y + 0.8), (x, y), (x + 1.0, y + 0.8)]);
                }
            }
        }
        Icon::SiteCheck => {
            // A house within its plot's line, and the tick that says so.
            g.closed(&[(2.5, 4.0), (21.0, 4.0), (21.0, 20.5), (2.5, 20.5)]);
            g.closed(&[(6.0, 16.5), (6.0, 11.0), (9.5, 8.0), (13.0, 11.0), (13.0, 16.5)]);
            g.line(&[(14.5, 15.0), (16.4, 17.2), (19.6, 11.8)]);
        }
        Icon::GroundFromCloud => {
            // Scanned points falling on the ground they make: triangles under them.
            for (x, y) in [(3.5, 5.5), (9.0, 3.5), (14.4, 6.0), (20.0, 3.8)] {
                g.circle((x, y), 0.8);
            }
            g.closed(&[(2.0, 15.0), (8.0, 11.5), (14.0, 14.0), (22.0, 10.5), (22.0, 20.5), (2.0, 20.5)]);
            if !compact {
                g.line(&[(8.0, 11.5), (9.6, 20.5), (14.0, 14.0), (17.6, 20.5), (22.0, 10.5)]);
            }
        }
        Icon::TerrainData => {
            // The Earth with hills on it.
            g.circle((12.0, 12.0), 10.0);
            g.line(&[(3.4, 16.8), (9.0, 8.8), (12.6, 14.0), (15.0, 10.8), (20.6, 16.8)]);
            if !compact {
                g.line(&[(7.6, 10.8), (9.0, 12.0), (10.5, 10.7)]);
            }
        }
        Icon::Season => {
            // A flower in bloom over the ground: five petals round its middle, a stem and a leaf.
            g.circle((12.0, 8.0), 1.7);
            for k in 0..5 {
                let (sin, cos) = (k as f32 * std::f32::consts::TAU / 5.0 - std::f32::consts::FRAC_PI_2).sin_cos();
                g.circle((12.0 + 4.1 * cos, 8.0 + 4.1 * sin), 2.2);
            }
            g.line(&[(12.0, 14.4), (12.0, 21.5)]);
            g.line(&[(12.0, 19.5), (15.0, 16.6), (17.5, 16.6), (15.5, 19.0), (12.0, 19.5)]);
        }
        Icon::PlantsIn3d => {
            // A cut gem of a tree: a crown of flat facets on its trunk.
            g.closed(&[(12.0, 2.5), (19.0, 7.0), (18.0, 13.5), (12.0, 16.5), (6.0, 13.5), (5.0, 7.0)]);
            g.line(&[(12.0, 16.5), (12.0, 21.5)]);
            if !compact {
                g.line(&[(5.0, 7.0), (11.0, 9.5), (19.0, 7.0)]);
                g.line(&[(12.0, 2.5), (11.0, 9.5), (12.0, 16.5)]);
            }
        }
        Icon::Scatter => {
            // The Family Editor's point three times over, in a triangle on a plane: things scattered.
            g.closed(&[(2.0, 15.0), (12.5, 9.8), (22.0, 14.5), (11.5, 19.7)]);
            for (x, y) in [(12.2, 12.6), (7.0, 15.2), (16.6, 16.0)] {
                g.circle((x, y), 1.4);
                if !compact {
                    g.line(&[(x, y - 1.4), (x, y - 6.5)]);
                }
            }
        }
        Icon::NumberElements => {
            // Tag All's two tags, the one in front carrying a number.
            if !compact {
                g.line(&[(5.0, 12.5), (3.0, 10.5), (10.0, 3.5), (17.5, 3.5), (17.5, 5.5)]);
            }
            g.closed(&[(5.0, 12.5), (12.0, 5.5), (20.5, 5.5), (20.5, 13.5), (13.0, 21.0)]);
            g.arc((12.0, 10.6), 2.1, 180.0, 400.0);
            g.line(&[(13.6, 12.0), (10.0, 15.6), (14.4, 15.6)]);
        }
        Icon::StepWalls => {
            // The wall seen from its side, its top a step down halfway along.
            g.closed(&[(3.0, 19.0), (3.0, 6.0), (12.0, 6.0), (12.0, 11.0), (21.0, 11.0), (21.0, 19.0)]);
            g.line(&[(5.0, 19.0), (9.0, 6.0)]);
            if !compact {
                g.line(&[(10.0, 19.0), (12.0, 12.5)]);
            }
            g.line(&[(15.0, 19.0), (17.5, 11.0)]);
        }
        Icon::Hardscape => {
            // A paved path winding in an S, seen from above: its two edges, and two joints across it.
            g.line(&[(8.8, 3.0), (11.8, 5.2), (13.0, 7.5), (11.8, 9.8), (8.8, 12.0), (5.8, 14.2), (4.6, 16.5), (5.8, 18.8), (8.8, 21.0)]);
            g.line(&[
                (15.2, 3.0),
                (18.2, 5.2),
                (19.4, 7.5),
                (18.2, 9.8),
                (15.2, 12.0),
                (12.2, 14.2),
                (11.0, 16.5),
                (12.2, 18.8),
                (15.2, 21.0),
            ]);
            if !compact {
                g.line(&[(12.8, 7.5), (19.2, 7.5)]);
                g.line(&[(4.8, 16.5), (11.2, 16.5)]);
            }
        }
        Icon::Curb => {
            // A curb cut across: its section with a splayed top corner, the paving it edges on one side and the ground on
            // the other.
            g.closed(&[(8.5, 6.0), (13.0, 6.0), (15.5, 8.5), (15.5, 19.0), (8.5, 19.0)]);
            g.line(&[(15.5, 10.5), (22.0, 10.5)]);
            g.line(&[(2.0, 13.0), (8.5, 13.0)]);
            if !compact {
                g.line(&[(15.5, 12.5), (22.0, 12.5)]);
            }
        }
        Icon::Excavate => {
            // The slab of ground with a pit cut into its top.
            g.closed(&[(2.5, 12.8), (12.0, 8.2), (21.5, 12.8), (12.0, 17.5)]);
            g.line(&[(2.5, 12.8), (2.5, 15.8), (12.0, 20.4), (21.5, 15.8), (21.5, 12.8)]);
            if !compact {
                g.line(&[(12.0, 17.5), (12.0, 20.4)]);
            }
            g.closed(&[(7.6, 12.8), (12.0, 10.7), (16.4, 12.8), (12.0, 15.0)]);
        }
        Icon::RemoveExcavation => {
            // The slab whole again, the pit crossed out over it.
            g.closed(&[(2.5, 14.2), (12.0, 9.6), (21.5, 14.2), (12.0, 18.9)]);
            if !compact {
                g.line(&[(2.5, 14.2), (2.5, 17.2), (12.0, 21.8), (21.5, 17.2), (21.5, 14.2)]);
            }
            g.line(&[(9.0, 2.2), (15.0, 7.6)]);
            g.line(&[(15.0, 2.2), (9.0, 7.6)]);
        }
        Icon::GradedRegion => {
            // The ground as it stands, dashed, and the proposed ground graded under it.
            g.line(&[(3.0, 9.0), (7.0, 6.5), (12.0, 8.0), (17.0, 5.5), (21.0, 7.5)]);
            g.closed(&[(3.0, 13.0), (21.0, 11.0), (21.0, 19.5), (3.0, 19.5)]);
            if !compact {
                g.line(&[(12.0, 9.5), (12.0, 11.0)]);
                g.line(&[(10.8, 10.2), (12.0, 11.4), (13.2, 10.2)]);
            }
        }
        Icon::Toposurface => {
            // A sheet of triangles with no thickness.
            g.closed(&[(2.5, 12.5), (12.0, 7.0), (21.5, 11.0), (12.0, 17.5)]);
            g.line(&[(2.5, 12.5), (11.5, 10.6), (21.5, 11.0)]);
            g.line(&[(12.0, 7.0), (11.5, 10.6), (12.0, 17.5)]);
        }
        Icon::Tree => {
            // A round canopy on a trunk, standing on the ground.
            g.circle((12.0, 8.9), 6.2);
            g.line(&[(12.0, 15.1), (12.0, 20.6)]);
            g.line(&[(7.6, 20.6), (16.4, 20.6)]);
            if !compact {
                g.line(&[(12.0, 12.4), (12.0, 10.2)]);
                g.line(&[(10.1, 9.2), (12.0, 10.9)]);
                g.line(&[(13.7, 8.7), (12.0, 10.2)]);
            }
        }
        Icon::LabelContours => {
            // A contour line broken by its height: -100-.
            g.line(&[(2.0, 12.0), (4.5, 12.0)]);
            g.line(&[(19.5, 12.0), (22.0, 12.0)]);
            g.line(&[(6.2, 9.6), (7.8, 8.4), (7.8, 15.6)]);
            g.ellipse((11.6, 12.0), (1.7, 0.0), (0.0, 3.6), true);
            g.ellipse((16.4, 12.0), (1.7, 0.0), (0.0, 3.6), true);
        }
        Icon::FlatContours => {
            // Contours seen from above, and a line across them with a height given at its start.
            g.line(&[(3.0, 19.5), (6.5, 14.0), (13.5, 12.5), (21.0, 14.5)]);
            g.line(&[(3.0, 13.5), (7.0, 8.5), (14.0, 7.0), (21.0, 9.0)]);
            g.line(&[(13.0, 20.5), (13.0, 4.0)]);
            g.line(&[(10.6, 6.6), (13.0, 3.6), (15.4, 6.6)]);
        }
        Icon::ToposolidPoints => {
            // A block of ground seen from above, marked with survey points: small crosses, two ringed.
            g.closed(&[(3.5, 18.0), (7.0, 13.0), (11.0, 11.0), (15.0, 12.5), (19.0, 12.0), (20.5, 9.5), (20.5, 21.0), (3.5, 21.0)]);
            if !compact {
                g.line(&[(5.0, 16.5), (8.0, 14.5), (12.0, 14.5), (16.0, 15.5), (20.0, 13.5)]);
            }
            g.circle((9.0, 15.5), 1.5);
            g.circle((16.0, 16.5), 1.5);
            g.line(&[(7.5, 15.5), (10.5, 15.5)]);
            g.line(&[(9.0, 14.0), (9.0, 17.0)]);
            g.line(&[(14.5, 16.5), (17.5, 16.5)]);
            g.line(&[(16.0, 15.0), (16.0, 18.0)]);
        }
        Icon::Subdivide => {
            // A slab of ground seen from above, a contour across its top and a region of its own on it: a sub-division.
            g.closed(&[(1.5, 11.25), (12.75, 6.0), (22.5, 11.25), (11.25, 16.5)]);
            g.line(&[(1.5, 11.25), (1.5, 14.6), (11.25, 19.9), (22.5, 14.6), (22.5, 11.25)]);
            g.line(&[(11.25, 16.5), (11.25, 19.9)]);
            if !compact {
                g.line(&[(3.75, 11.1), (8.0, 11.5), (12.0, 14.6), (16.0, 13.8), (20.25, 11.5)]);
            }
            g.closed(&[(8.25, 9.75), (12.75, 8.25), (16.5, 10.5), (14.25, 13.1), (9.75, 12.75)]);
        }
        Icon::Shell => {
            // A house: walls, a floor across them and a hipped roof.
            g.closed(&[(4.0, 12.0), (4.0, 20.0), (20.0, 20.0), (20.0, 12.0)]);
            g.line(&[(2.0, 12.0), (12.0, 4.0), (22.0, 12.0)]);
            g.line(&[(4.0, 16.0), (20.0, 16.0)]);
        }
        Icon::Mass => {
            // A rectangular volume with parallel receding edges.
            g.closed(&[(4.0, 9.0), (15.0, 9.0), (15.0, 20.0), (4.0, 20.0)]);
            g.line(&[(4.0, 9.0), (9.0, 4.0), (20.0, 4.0), (20.0, 15.0), (15.0, 20.0)]);
            g.line(&[(15.0, 9.0), (20.0, 4.0)]);
        }
        Icon::SlopeArrow => {
            // A constant-depth inclined slab; the slope arrow is parallel to its face.
            g.closed(&[(3.0, 16.0), (21.0, 7.0), (21.0, 11.0), (3.0, 20.0)]);
            g.line(&[(5.0, 11.0), (15.0, 6.0)]);
            g.line(&[(11.5, 5.0), (15.0, 6.0), (13.7, 9.4)]);
        }
        Icon::ExtendIntoWall => {
            // A wall's core between a finish on each side, and an arrow run in through the near finish to the core's face.
            g.closed(&[(10.5, 4.0), (21.5, 4.0), (21.5, 20.0), (10.5, 20.0)]);
            g.line(&[(13.0, 4.0), (13.0, 20.0)]);
            g.line(&[(19.0, 4.0), (19.0, 20.0)]);
            g.line(&[(2.5, 12.0), (13.0, 12.0)]);
            g.line(&[(9.5, 8.5), (13.0, 12.0), (9.5, 15.5)]);
        }
        Icon::DefineSlope => {
            // A slope, and its angle.
            g.closed(&[(3.0, 19.0), (21.0, 19.0), (21.0, 8.0)]);
            g.line(&[(9.5, 19.0), (9.3, 17.2), (8.6, 15.6)]);
        }
        Icon::PickWalls => {
            // A wall, and the pointer that picks it.
            g.closed(&[(3.0, 3.5), (21.0, 3.5), (21.0, 8.5), (3.0, 8.5)]);
            if !compact {
                g.line(&[(7.0, 8.5), (9.5, 3.5)]);
                g.line(&[(17.0, 8.5), (19.5, 3.5)]);
            }
            g.closed(&[(9.0, 10.0), (9.0, 20.5), (11.8, 17.7), (13.6, 21.0), (15.4, 20.1), (13.7, 16.8), (17.5, 16.8)]);
        }
        Icon::PickRoofEdges => {
            // A roof's outline, one edge of it, and the pointer that picks it.
            g.closed(&[(4.0, 3.5), (16.0, 3.5), (16.0, 15.5), (4.0, 15.5)]);
            g.line(&[(5.2, 3.5), (5.2, 15.5)]);
            g.closed(&[(13.0, 11.0), (13.0, 21.5), (15.8, 18.7), (17.6, 22.0), (19.4, 21.1), (17.7, 17.8), (21.5, 17.8)]);
        }
        Icon::ModifySubElements => {
            // A slab's folded top, a pointer on its point.
            g.line(&[(3.0, 9.0), (12.0, 13.0), (21.0, 9.0)]);
            g.line(&[(3.0, 9.0), (3.0, 19.0), (21.0, 19.0), (21.0, 9.0)]);
            g.closed(&[(12.0, 13.0), (12.0, 4.0), (15.0, 7.0), (18.0, 6.0)]);
        }
        Icon::AddPoint => {
            // A slab's top folded down to a point, the point ringed.
            g.line(&[(3.0, 9.0), (12.0, 14.0), (21.0, 9.0)]);
            g.line(&[(3.0, 9.0), (3.0, 19.0), (21.0, 19.0), (21.0, 9.0)]);
            g.circle((12.0, 14.0), 2.0);
        }
        Icon::AddRemovePoint => {
            // A slab's top in perspective with a point either side: a plus over the left one, a minus over the right.
            g.closed(&[(3.0, 12.0), (12.0, 8.0), (21.0, 12.0), (12.0, 16.0)]);
            g.line(&[(3.0, 12.0), (3.0, 14.0), (12.0, 18.0), (21.0, 14.0), (21.0, 12.0)]);
            if !compact {
                g.line(&[(5.0, 16.0), (8.0, 14.5), (12.0, 16.5), (16.0, 15.0), (19.0, 16.0)]);
            }
            g.circle((8.0, 12.0), 1.3);
            g.circle((16.0, 12.0), 1.3);
            g.line(&[(4.5, 6.0), (8.5, 6.0)]);
            g.line(&[(6.5, 4.0), (6.5, 8.0)]);
            g.line(&[(15.5, 6.0), (19.5, 6.0)]);
        }
        Icon::AddSplitLine => {
            // A slab's top in plan, a crease across it from corner to corner, its ends ringed.
            g.closed(&[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0)]);
            g.line(&[(5.0, 17.0), (19.0, 7.0)]);
            g.circle((5.0, 17.0), 1.6);
            g.circle((19.0, 7.0), 1.6);
        }
        Icon::ResetShape => {
            // A flat slab, and over it an arrow turning back, its head on the arc's own line.
            g.closed(&[(3.0, 14.0), (21.0, 14.0), (21.0, 19.0), (3.0, 19.0)]);
            g.arc((12.0, 10.0), 5.0, 180.0, 345.0);
            g.line(&[(4.6, 7.6), (7.0, 10.0), (9.4, 7.6)]);
        }
        Icon::Ramp => {
            g.closed(&[(3.0, 19.0), (21.0, 19.0), (21.0, 10.0)]);
            g.line(&[(6.0, 12.0), (16.0, 7.0)]);
            g.line(&[(12.5, 6.0), (16.0, 7.0), (14.7, 10.4)]);
        }
        Icon::Railing => {
            // Three equally spaced balusters between a handrail and base rail.
            g.line(&[(3.0, 5.0), (21.0, 5.0)]);
            g.line(&[(5.0, 5.0), (5.0, 19.0)]);
            g.line(&[(12.0, 5.0), (12.0, 19.0)]);
            g.line(&[(19.0, 5.0), (19.0, 19.0)]);
            g.line(&[(3.0, 19.0), (21.0, 19.0)]);
        }
        Icon::ExtrusionRoof => {
            // An open gable profile swept along a shared receding axis; all matching roof slopes are parallel.
            g.line(&[(3.0, 15.0), (9.0, 8.0), (15.0, 15.0)]);
            g.line(&[(9.0, 8.0), (15.0, 4.0), (21.0, 11.0), (15.0, 15.0)]);
            g.line(&[(3.0, 15.0), (9.0, 11.0)]);
        }
        Icon::RoofByFace => {
            // A mass's block, and a roof's slab lifted off the top face it was made on.
            g.closed(&[(4.0, 14.0), (12.0, 17.5), (20.0, 14.0), (20.0, 20.0), (12.0, 22.0), (4.0, 20.0)]);
            g.line(&[(12.0, 17.5), (12.0, 22.0)]);
            g.closed(&[(3.0, 8.0), (12.0, 3.0), (21.0, 8.0), (12.0, 13.0)]);
            if !compact {
                g.line(&[(3.0, 8.0), (3.0, 10.0), (12.0, 15.0), (21.0, 10.0), (21.0, 8.0)]);
            }
        }
        Icon::Dormer => {
            // A glazed gabled projection. The front IS the window, with a roof
            // ridge and triangular cheek returning into the host roof plane.
            // The glazed front stays legible without a nested window rectangle.
            g.closed(&[(8.0, 3.0), (22.0, 3.0), (16.0, 21.0), (2.0, 21.0)]);
            g.line(&[(6.0, 11.0), (10.0, 7.0), (14.0, 11.0)]);
            g.closed(&[(6.0, 11.0), (14.0, 11.0), (14.0, 18.0), (6.0, 18.0)]);
            g.line(&[(10.0, 7.0), (14.0, 5.0), (18.0, 9.0), (14.0, 11.0)]);
            g.line(&[(18.0, 9.0), (14.0, 18.0)]);
            if !compact {
                g.line(&[(10.0, 11.0), (10.0, 18.0)]);
            }
        }
        Icon::DormerCut => {
            // A roof slope with the hole of a gabled dormer in it, cut to a point up the slope: the pick edges stand out from it.
            g.closed(&[(7.0, 3.0), (22.0, 3.0), (17.0, 21.0), (2.0, 21.0)]);
            g.closed(&[(12.5, 6.5), (16.5, 11.0), (15.0, 17.0), (7.0, 17.0), (8.5, 11.0)]);
            if !compact {
                g.line(&[(9.0, 15.0), (11.0, 17.0)]);
                g.line(&[(10.0, 11.5), (14.0, 15.5)]);
                g.line(&[(12.0, 8.5), (15.5, 12.0)]);
            }
        }
        Icon::GableEdge => {
            // Roof plan with a hipped end, ridge and a marked gable edge.
            g.closed(&[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0)]);
            g.line(&[(3.0, 5.0), (10.0, 12.0), (3.0, 19.0)]);
            g.line(&[(10.0, 12.0), (18.0, 12.0)]);
            if !compact {
                g.line(&[(18.0, 8.0), (18.0, 16.0)]);
            }
        }
        Icon::Materials => {
            // An outlined shaded sphere: curvature, no color or filled half-disc.
            g.circle((12.0, 12.0), 9.0);
            g.arc((13.0, 13.0), 5.0, 190.0, 265.0);
            g.cubic([(3.0, 12.0), (8.0, 18.0), (16.0, 18.0), (21.0, 12.0)]);
        }
        Icon::Component => {
            // A generic component is a simple closed box in axonometric view.
            g.closed(&[(12.0, 3.0), (21.0, 8.0), (21.0, 16.0), (12.0, 21.0), (3.0, 16.0), (3.0, 8.0)]);
            g.line(&[(3.0, 8.0), (12.0, 13.0), (21.0, 8.0)]);
            g.line(&[(12.0, 13.0), (12.0, 21.0)]);
        }
        Icon::InsertFamily => {
            // A chair from the front: the back behind the seat, and three of the legs.
            g.line(&[(5.0, 12.5), (5.0, 5.0), (12.0, 2.5), (12.0, 9.5)]);
            g.closed(&[(5.0, 12.5), (12.0, 9.5), (19.0, 12.5), (12.0, 15.5)]);
            g.line(&[(5.0, 12.5), (5.0, 18.5)]);
            g.line(&[(12.0, 15.5), (12.0, 21.5)]);
            g.line(&[(19.0, 12.5), (19.0, 18.5)]);
        }
        Icon::LoadFamily => {
            // Load into an open container: entry path and arrow stay legible.
            g.line(&[(4.0, 12.0), (8.0, 12.0)]);
            g.line(&[(16.0, 12.0), (20.0, 12.0), (20.0, 21.0), (4.0, 21.0), (4.0, 12.0)]);
            g.line(&[(12.0, 3.0), (12.0, 16.0)]);
            g.line(&[(8.0, 12.0), (12.0, 16.0), (16.0, 12.0)]);
        }
        Icon::Link => {
            // Two links of a chain, each through the other.
            g.closed(&[(5.0, 8.0), (13.0, 8.0), (15.0, 10.0), (15.0, 14.0), (13.0, 16.0), (5.0, 16.0), (3.0, 14.0), (3.0, 10.0)]);
            g.closed(&[(11.0, 8.0), (19.0, 8.0), (21.0, 10.0), (21.0, 14.0), (19.0, 16.0), (11.0, 16.0), (9.0, 14.0), (9.0, 10.0)]);
        }
        Icon::PointCloud => {
            // A scanned room's corner: the points of its two walls, either side of where they meet.
            g.line(&[(12.0, 3.0), (12.0, 21.0)]);
            for (x, y) in [(4.5, 8.0), (4.5, 13.5), (4.5, 19.0), (8.5, 6.5), (8.5, 12.0), (8.5, 17.5)] {
                g.circle((x, y), 1.2);
                g.circle((24.0 - x, y), 1.2);
            }
        }
        Icon::ImportCad => g.file("DWG", Some(false)),
        Icon::ImportIfc => g.file("IFC", Some(false)),
        Icon::ImportMesh => g.file("OBJ", Some(false)),
        Icon::Pdf => g.file("PDF", None),
        Icon::Image => {
            // A postcard: a landscape, a rolling hill under the sky.
            g.closed(&[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0)]);
            g.cubic([(3.0, 15.0), (6.5, 11.0), (10.5, 10.8), (14.2, 13.4)]);
            g.cubic([(14.2, 13.4), (16.6, 15.0), (18.8, 14.6), (21.0, 12.6)]);
        }
        Icon::LinkCad => g.file("DWG", Some(true)),
        Icon::Parameters => {
            // Three independent parameter sliders with a consistent two-point knob radius.
            g.line(&[(3.0, 6.0), (9.0, 6.0)]);
            g.line(&[(13.0, 6.0), (21.0, 6.0)]);
            g.line(&[(3.0, 12.0), (14.0, 12.0)]);
            g.line(&[(18.0, 12.0), (21.0, 12.0)]);
            g.line(&[(3.0, 18.0), (6.0, 18.0)]);
            g.line(&[(10.0, 18.0), (21.0, 18.0)]);
            g.circle((11.0, 6.0), 2.0);
            g.circle((16.0, 12.0), 2.0);
            g.circle((8.0, 18.0), 2.0);
        }
        Icon::KeyTables => {
            // A table under its headings, its first column the keys.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(3.0, 9.0), (21.0, 9.0)]);
            g.line(&[(9.0, 4.0), (9.0, 20.0)]);
            g.circle((6.0, 12.5), 1.0);
            g.circle((6.0, 16.5), 1.0);
            g.line(&[(12.0, 12.5), (18.0, 12.5)]);
            g.line(&[(12.0, 16.5), (18.0, 16.5)]);
        }
        Icon::ProjectInfo => {
            // A house's outline with an "i" inside: what the project is.
            g.closed(&[(4.0, 21.0), (4.0, 9.0), (12.0, 3.0), (20.0, 9.0), (20.0, 21.0)]);
            g.circle((12.0, 10.5), 1.0);
            g.line(&[(12.0, 14.0), (12.0, 18.5)]);
        }
        Icon::Classify => {
            // A tree of codes: a table's box at the root, its branches to two codes and their titles.
            g.closed(&[(3.0, 3.0), (9.0, 3.0), (9.0, 9.0), (3.0, 9.0)]);
            g.line(&[(12.0, 6.0), (21.0, 6.0)]);
            g.line(&[(6.0, 9.0), (6.0, 18.0), (10.0, 18.0)]);
            g.line(&[(6.0, 13.0), (10.0, 13.0)]);
            g.line(&[(13.0, 13.0), (21.0, 13.0)]);
            g.line(&[(13.0, 18.0), (19.0, 18.0)]);
        }
        Icon::Measure => {
            // A diagonal ruler with ticks perpendicular to its top edge, distinct from Units.
            g.closed(&[(3.0, 8.0), (17.0, 3.0), (21.5, 15.6), (7.5, 20.6)]);
            g.line(&[(6.5, 6.75), (8.0, 10.95)]);
            g.line(&[(11.0, 5.142857), (13.0, 10.742857)]);
            g.line(&[(15.5, 3.535714), (17.0, 7.735714)]);
        }
        Icon::Snaps => {
            // A point handle and separated crosshairs; no dense four-way overlap.
            g.closed(&[(9.0, 9.0), (15.0, 9.0), (15.0, 15.0), (9.0, 15.0)]);
            g.line(&[(12.0, 3.0), (12.0, 7.0)]);
            g.line(&[(12.0, 17.0), (12.0, 21.0)]);
            g.line(&[(3.0, 12.0), (7.0, 12.0)]);
            g.line(&[(17.0, 12.0), (21.0, 12.0)]);
        }
        Icon::Visibility => {
            // A smooth eye contour with a centered unfilled iris.
            g.circle((12.0, 12.0), 3.0);
            g.cubic([(3.0, 12.0), (7.0, 3.0), (17.0, 3.0), (21.0, 12.0)]);
            g.cubic([(21.0, 12.0), (17.0, 21.0), (7.0, 21.0), (3.0, 12.0)]);
        }
        Icon::Template => {
            g.closed(&[(5.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (5.0, 21.0)]);
            g.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            g.line(&[(8.0, 12.0), (16.0, 12.0)]);
            g.line(&[(8.0, 16.0), (14.0, 16.0)]);
        }
        Icon::Phasing => {
            // A stepped timeline with phase ticks, rather than an architectural stair silhouette.
            g.line(&[(3.0, 19.0), (8.0, 19.0), (8.0, 13.0), (14.0, 13.0), (14.0, 7.0), (21.0, 7.0)]);
            g.line(&[(3.0, 22.0), (21.0, 22.0)]);
            if !compact {
                g.line(&[(3.0, 16.0), (3.0, 19.0)]);
                g.line(&[(8.0, 10.0), (8.0, 13.0)]);
                g.line(&[(14.0, 4.0), (14.0, 7.0)]);
            }
        }
        Icon::Options => {
            // Two equal branches from one design into its alternative options.
            g.line(&[(3.0, 12.0), (8.0, 12.0), (15.0, 6.0), (17.0, 6.0)]);
            g.line(&[(8.0, 12.0), (15.0, 18.0), (17.0, 18.0)]);
            g.circle((19.0, 6.0), 2.0);
            g.circle((19.0, 18.0), 2.0);
        }
        Icon::SelectById => {
            // The enlarged lens leaves room for a complete number sign even at
            // toolbar size. Both crossbars are essential to its identity.
            g.line(&[(15.65, 15.65), (21.0, 21.0)]);
            g.line(&[(8.5, 6.5), (7.5, 13.5)]);
            g.line(&[(12.5, 6.5), (11.5, 13.5)]);
            g.line(&[(6.0, 8.5), (14.0, 8.5)]);
            g.line(&[(6.0, 11.5), (14.0, 11.5)]);
            g.circle((10.0, 10.0), 8.0);
        }
        Icon::IdsOfSelection => {
            // A selection label with a string hole and aligned identifier rows.
            g.closed(&[(10.0, 3.0), (21.0, 3.0), (21.0, 21.0), (10.0, 21.0), (3.0, 12.0)]);
            g.line(&[(13.0, 8.0), (18.0, 8.0)]);
            g.line(&[(13.0, 12.0), (18.0, 12.0)]);
            g.line(&[(13.0, 16.0), (16.0, 16.0)]);
            g.circle((8.0, 12.0), 1.5);
        }
        Icon::Demolish => {
            // A hammer with a handle perpendicular to its head and separate rubble marks.
            g.closed(&[(7.0, 7.0), (11.0, 3.0), (21.0, 13.0), (17.0, 17.0)]);
            g.line(&[(12.0, 12.0), (4.0, 20.0)]);
            g.line(&[(15.0, 21.0), (21.0, 21.0)]);
            if !compact {
                g.line(&[(19.0, 18.0), (22.0, 18.0)]);
            }
        }
        Icon::Paint | Icon::Unpaint => {
            // An upright metal paint can with an elliptical rim and bottom,
            // vertical sides and a semicircular wire handle attached to the rim.
            // A separate drop or minus mark carries the operation at the right.
            g.line(&[(3.0, 9.0), (3.0, 18.0)]);
            g.line(&[(15.0, 9.0), (15.0, 18.0)]);
            g.cubic([(3.0, 18.0), (3.0, 22.0), (15.0, 22.0), (15.0, 18.0)]);
            g.arc((9.0, 9.0), 6.0, -180.0, 0.0);
            if compact {
                // Keep the front lip; omit the close parallel back edge.
                g.cubic([(3.0, 9.0), (3.0, 11.666667), (15.0, 11.666667), (15.0, 9.0)]);
            } else {
                g.ellipse((9.0, 9.0), (6.0, 0.0), (0.0, 2.0), true);
            }
            if matches!(icon, Icon::Unpaint) {
                g.line(&[(18.0, 16.0), (22.0, 16.0)]);
            } else {
                // A true pointed drop, with mirrored sides and a rounded base.
                g.cubic([(20.0, 12.0), (19.5, 13.5), (18.0, 15.0), (18.0, 16.5)]);
                g.cubic([(18.0, 16.5), (18.0, 19.166667), (22.0, 19.166667), (22.0, 16.5)]);
                g.cubic([(22.0, 16.5), (22.0, 15.0), (20.5, 13.5), (20.0, 12.0)]);
            }
        }
        Icon::Favorite => {
            // A symmetric five-point star on the same optical keyline.
            g.closed(&[
                (12.0, 3.0),
                (14.8, 8.7),
                (21.0, 9.6),
                (16.5, 14.0),
                (17.6, 20.2),
                (12.0, 17.3),
                (6.4, 20.2),
                (7.5, 14.0),
                (3.0, 9.6),
                (9.2, 8.7),
            ]);
        }
        Icon::StarterLibrary => {
            // Two shelves: books on the upper one, the last leaning, and boxes on the lower.
            g.closed(&[(3.0, 3.0), (21.0, 3.0), (21.0, 21.0), (3.0, 21.0)]);
            g.line(&[(3.0, 12.0), (21.0, 12.0)]);
            g.line(&[(6.5, 12.0), (6.5, 6.0), (9.5, 6.0), (9.5, 12.0)]);
            g.line(&[(9.5, 7.5), (12.0, 7.5), (12.0, 12.0)]);
            g.line(&[(14.0, 6.5), (17.5, 12.0)]);
            g.line(&[(6.5, 21.0), (6.5, 16.0), (12.0, 16.0), (12.0, 21.0)]);
            g.line(&[(12.0, 18.0), (17.5, 18.0), (17.5, 21.0)]);
        }
        Icon::PointElement => {
            // A reference point: a dot on a work plane seen at an angle, its normal standing up.
            g.closed(&[(3.0, 15.0), (12.0, 10.5), (21.0, 15.0), (12.0, 19.5)]);
            g.circle((12.0, 15.0), 2.0);
            g.line(&[(12.0, 13.0), (12.0, 3.5)]);
        }
        Icon::MakeAdaptive => {
            // A point numbered 1, the number it takes when made adaptive.
            g.circle((8.0, 16.0), 3.5);
            g.line(&[(14.5, 6.5), (17.0, 4.0), (17.0, 13.0)]);
            g.line(&[(15.0, 13.0), (19.0, 13.0)]);
            g.line(&[(10.5, 13.5), (13.5, 10.5)]);
        }
        Icon::CreateForm => {
            // A closed profile on its plane, extruded up from it.
            g.closed(&[(3.0, 17.0), (12.0, 13.5), (21.0, 17.0), (12.0, 20.5)]);
            g.line(&[(3.0, 17.0), (3.0, 10.0)]);
            g.line(&[(21.0, 17.0), (21.0, 10.0)]);
            g.line(&[(12.0, 16.0), (12.0, 4.0)]);
            g.line(&[(9.0, 7.0), (12.0, 4.0), (15.0, 7.0)]);
        }
        Icon::Extrusion => {
            // A profile lifted off its plane into a solid: a block, and the arrow it rises by.
            g.closed(&[(12.0, 9.0), (19.0, 12.5), (12.0, 16.0), (5.0, 12.5)]);
            g.line(&[(5.0, 12.5), (5.0, 17.5), (12.0, 21.0), (19.0, 17.5), (19.0, 12.5)]);
            g.line(&[(12.0, 16.0), (12.0, 21.0)]);
            g.line(&[(12.0, 12.5), (12.0, 3.0)]);
            g.line(&[(9.5, 5.5), (12.0, 3.0), (14.5, 5.5)]);
        }
        Icon::Blend => {
            // A square base and a round top, one profile turning into the other between them.
            g.ellipse((12.0, 6.0), (4.5, 0.0), (0.0, 2.2), true);
            g.line(&[(7.5, 6.0), (3.0, 15.5), (12.0, 20.5), (21.0, 15.5), (16.5, 6.0)]);
            if !compact {
                g.line(&[(12.0, 20.5), (12.0, 8.2)]);
            }
        }
        Icon::Revolve => {
            // A profile turned about an axis: a ring, and the axis through its hole.
            g.ellipse((12.0, 13.5), (9.5, 0.0), (0.0, 6.0), true);
            g.cubic([(7.5, 12.6), (9.5, 15.4), (14.5, 15.4), (16.5, 12.6)]);
            if !compact {
                g.cubic([(8.7, 13.6), (10.5, 11.6), (13.5, 11.6), (15.3, 13.6)]);
            }
            g.line(&[(12.0, 2.5), (12.0, 10.5)]);
        }
        Icon::Sweep => {
            // A round profile swept along a path that bends twice: a tube of one width, open at its far end.
            g.cubic([(4.0, 13.5), (11.0, 13.5), (10.0, 4.0), (18.5, 4.0)]);
            g.cubic([(4.0, 20.0), (14.5, 20.0), (13.5, 10.5), (18.5, 10.5)]);
            g.ellipse((18.5, 7.25), (0.0, 3.25), (1.6, 0.0), true);
            g.ellipse((4.0, 16.75), (0.0, 3.25), (1.6, 0.0), false);
        }
        Icon::SweptBlend => {
            // A wide profile at one end of a bent path and a narrow one at the other, blended along it: a horn.
            g.ellipse((18.0, 8.5), (0.0, 5.5), (2.3, 0.0), true);
            g.cubic([(18.0, 3.0), (10.0, 3.0), (8.0, 12.0), (3.5, 15.5)]);
            g.cubic([(18.0, 14.0), (13.0, 14.0), (10.0, 18.5), (3.5, 18.5)]);
            g.ellipse((3.5, 17.0), (0.0, 1.5), (0.9, 0.0), false);
        }
        Icon::ModelByCode => {
            // A box with code on its face: a form whose shape a script makes, braces round a hash. Bigger on its face when
            // compact, for room between the hash's strokes.
            if compact {
                g.closed(&[(2.0, 7.0), (17.0, 7.0), (17.0, 22.0), (2.0, 22.0)]);
                g.line(&[(2.0, 7.0), (6.5, 2.5), (21.5, 2.5), (17.0, 7.0)]);
                g.line(&[(21.5, 2.5), (21.5, 17.5), (17.0, 22.0)]);
                g.cubic([(5.8, 10.9), (4.8, 10.9), (5.8, 14.5), (4.3, 14.5)]);
                g.cubic([(4.3, 14.5), (5.8, 14.5), (4.8, 18.1), (5.8, 18.1)]);
                g.cubic([(13.2, 10.9), (14.2, 10.9), (13.2, 14.5), (14.7, 14.5)]);
                g.cubic([(14.7, 14.5), (13.2, 14.5), (14.2, 18.1), (13.2, 18.1)]);
                g.line(&[(8.3, 11.65), (7.9, 17.35)]);
                g.line(&[(11.1, 11.65), (10.7, 17.35)]);
                g.line(&[(7.0, 13.1), (12.0, 13.1)]);
                g.line(&[(6.8, 15.9), (11.8, 15.9)]);
            } else {
                g.closed(&[(2.0, 8.5), (15.5, 8.5), (15.5, 22.0), (2.0, 22.0)]);
                g.line(&[(2.0, 8.5), (8.0, 2.5), (21.5, 2.5), (15.5, 8.5)]);
                g.line(&[(21.5, 2.5), (21.5, 16.0), (15.5, 22.0)]);
                g.cubic([(5.9, 11.75), (4.9, 11.75), (5.9, 15.25), (4.4, 15.25)]);
                g.cubic([(4.4, 15.25), (5.9, 15.25), (4.9, 18.75), (5.9, 18.75)]);
                g.cubic([(11.6, 11.75), (12.6, 11.75), (11.6, 15.25), (13.1, 15.25)]);
                g.cubic([(13.1, 15.25), (11.6, 15.25), (12.6, 18.75), (11.6, 18.75)]);
                g.line(&[(7.95, 12.5), (7.55, 18.0)]);
                g.line(&[(9.95, 12.5), (9.55, 18.0)]);
                g.line(&[(6.65, 14.25), (10.85, 14.25)]);
                g.line(&[(6.45, 16.25), (10.65, 16.25)]);
            }
        }
        Icon::VoidForms => {
            // A solid drawn in dots: a void, there only to take its volume out of the solids it meets. A dot at each corner,
            // two along each sloping edge and one along each upright one, which is shorter; one along each when compact.
            let (top, low, centre) = ((12.0, 3.0), (12.0, 21.0), (12.0, 13.0));
            let (left_top, left_low, right_top, right_low) = ((3.0, 8.0), (3.0, 16.0), (21.0, 8.0), (21.0, 16.0));
            let edges = [
                (top, right_top),
                (right_top, right_low),
                (right_low, low),
                (low, left_low),
                (left_low, left_top),
                (left_top, top),
                (centre, left_top),
                (centre, right_top),
                (centre, low),
            ];
            for corner in [top, right_top, right_low, low, left_low, left_top, centre] {
                g.dot(corner);
            }
            for (a, b) in edges {
                let upright = (a.0 - b.0).abs() < 0.5;
                g.dotted(a, b, if compact || upright { 1 } else { 2 });
            }
        }
        Icon::ModelText => {
            // A block letter with depth: its face, and the top and the sides that show behind it.
            g.closed(&[(3.0, 6.5), (15.0, 6.5), (15.0, 10.5), (11.0, 10.5), (11.0, 20.5), (7.0, 20.5), (7.0, 10.5), (3.0, 10.5)]);
            g.line(&[(3.0, 6.5), (7.5, 3.5), (19.5, 3.5), (15.0, 6.5)]);
            g.line(&[(19.5, 3.5), (19.5, 7.5), (15.0, 10.5)]);
            g.line(&[(11.0, 20.5), (15.5, 17.5), (15.5, 10.2)]);
        }
        Icon::Connector => {
            // A round port with its point at the middle, and the way out of it: where a family joins a system.
            g.circle((8.5, 12.0), 5.5);
            g.circle((8.5, 12.0), 1.8);
            g.line(&[(16.0, 12.0), (21.5, 12.0)]);
            g.line(&[(19.0, 9.5), (21.5, 12.0), (19.0, 14.5)]);
        }
        Icon::ShowWorkPlane => {
            // The work plane as Work Plane's icon has it, without its arrow: drawn, with the grid on it.
            g.closed(&[(2.0, 17.0), (8.0, 7.0), (22.0, 7.0), (16.0, 17.0)]);
            if compact {
                g.line(&[(5.0, 12.0), (19.0, 12.0)]);
                g.line(&[(15.0, 7.0), (9.0, 17.0)]);
            } else {
                g.line(&[(6.0, 10.33), (20.0, 10.33)]);
                g.line(&[(4.0, 13.67), (18.0, 13.67)]);
                g.line(&[(12.67, 7.0), (6.67, 17.0)]);
                g.line(&[(17.33, 7.0), (11.33, 17.0)]);
            }
        }
        Icon::FamilyTypes => {
            // A sheet of a family's types: a table of their values.
            g.closed(&[(4.0, 3.0), (20.0, 3.0), (20.0, 21.0), (4.0, 21.0)]);
            g.line(&[(4.0, 8.0), (20.0, 8.0)]);
            g.line(&[(4.0, 13.0), (20.0, 13.0)]);
            g.line(&[(4.0, 17.0), (20.0, 17.0)]);
            g.line(&[(10.0, 8.0), (10.0, 21.0)]);
        }
        Icon::LoadIntoProject => {
            // The family, a small volume, going down into the project below it.
            g.closed(&[(3.0, 13.0), (21.0, 13.0), (21.0, 21.0), (3.0, 21.0)]);
            g.closed(&[(8.0, 3.0), (16.0, 3.0), (16.0, 8.0), (8.0, 8.0)]);
            g.line(&[(12.0, 8.0), (12.0, 18.0)]);
            g.line(&[(9.0, 15.0), (12.0, 18.0), (15.0, 15.0)]);
        }
        Icon::LoadIntoProjectClose => {
            // The same, with the family's window closed after: a cross where its volume was.
            g.closed(&[(3.0, 13.0), (21.0, 13.0), (21.0, 21.0), (3.0, 21.0)]);
            g.line(&[(12.0, 4.0), (12.0, 18.0)]);
            g.line(&[(9.0, 15.0), (12.0, 18.0), (15.0, 15.0)]);
            g.line(&[(16.0, 3.0), (21.0, 8.0)]);
            g.line(&[(21.0, 3.0), (16.0, 8.0)]);
        }
        Icon::FamilyEditor => {
            // An editable component: a small volume plus a separate pencil, distinct from View3D.
            g.closed(&[(4.0, 8.0), (11.0, 4.0), (18.0, 8.0), (11.0, 12.0)]);
            g.line(&[(4.0, 8.0), (4.0, 16.0), (11.0, 20.0)]);
            g.line(&[(11.0, 12.0), (11.0, 20.0)]);
            g.line(&[(18.0, 8.0), (18.0, 11.0)]);
            g.closed(&[(15.0, 20.0), (20.0, 15.0), (22.0, 17.0), (17.0, 22.0), (15.0, 22.0)]);
        }
        Icon::TempHide => {
            // A consistent pair of temporary-visibility glasses; the bridge is clear.
            g.closed(&[(3.0, 11.0), (10.0, 11.0), (10.0, 16.0), (3.0, 16.0)]);
            g.closed(&[(14.0, 11.0), (21.0, 11.0), (21.0, 16.0), (14.0, 16.0)]);
            g.line(&[(10.0, 12.0), (14.0, 12.0)]);
            g.line(&[(3.0, 11.0), (5.0, 5.0)]);
            g.line(&[(21.0, 11.0), (19.0, 5.0)]);
        }
        Icon::Reveal => {
            // An outlined reveal bulb and screw base.
            g.line(&[(8.5, 15.5), (9.0, 17.0), (9.0, 20.0), (15.0, 20.0), (15.0, 17.0), (15.5, 15.5)]);
            g.line(&[(10.0, 22.0), (14.0, 22.0)]);
            g.cubic([(8.5, 15.5), (0.0, 9.0), (7.0, 3.0), (12.0, 3.0)]);
            g.cubic([(12.0, 3.0), (17.0, 3.0), (24.0, 9.0), (15.5, 15.5)]);
        }
        Icon::Fly => {
            // A wing: its leading edge swept up and back, its feathers stepping down to the root.
            g.cubic([(3.0, 16.0), (7.0, 9.0), (14.0, 5.0), (21.0, 4.0)]);
            g.line(&[(21.0, 4.0), (17.0, 10.5), (18.0, 12.0), (13.0, 14.0), (13.5, 16.0), (8.5, 17.5), (8.5, 19.5), (3.0, 16.0)]);
            g.line(&[(17.0, 10.5), (12.0, 11.0)]);
            g.line(&[(13.0, 14.0), (8.5, 14.5)]);
        }
        Icon::Settings => {
            // A single outlined gear with equal tooth rhythm and one unfilled hub.
            g.closed(&[
                (18.728832, 10.070539),
                (20.834645, 10.282719),
                (20.834645, 13.717281),
                (18.728832, 13.929461),
                (18.122338, 15.393667),
                (19.461338, 17.032736),
                (17.032736, 19.461338),
                (15.393667, 18.122338),
                (13.929461, 18.728832),
                (13.717281, 20.834645),
                (10.282719, 20.834645),
                (10.070539, 18.728832),
                (8.606333, 18.122338),
                (6.967264, 19.461338),
                (4.538662, 17.032736),
                (5.877662, 15.393667),
                (5.271168, 13.929461),
                (3.165355, 13.717281),
                (3.165355, 10.282719),
                (5.271168, 10.070539),
                (5.877662, 8.606333),
                (4.538662, 6.967264),
                (6.967264, 4.538662),
                (8.606333, 5.877662),
                (10.070539, 5.271168),
                (10.282719, 3.165355),
                (13.717281, 3.165355),
                (13.929461, 5.271168),
                (15.393667, 5.877662),
                (17.032736, 4.538662),
                (19.461338, 6.967264),
                (18.122338, 8.606333),
            ]);
            g.circle((12.0, 12.0), 3.5);
        }
        Icon::Dock => {
            // A docked sidebar in outline, without the previous filled panel.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(9.0, 4.0), (9.0, 20.0)]);
        }
        Icon::Minimize => {
            g.line(&[(4.0, 15.0), (12.0, 7.0), (20.0, 15.0)]);
        }
        Icon::FullScreen => {
            // Four corners pointing out.
            g.line(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]);
            g.line(&[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)]);
            g.line(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]);
            g.line(&[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)]);
        }
        Icon::ExitFullScreen => {
            // Four corners pointing in.
            g.line(&[(4.0, 9.0), (9.0, 9.0), (9.0, 4.0)]);
            g.line(&[(15.0, 4.0), (15.0, 9.0), (20.0, 9.0)]);
            g.line(&[(20.0, 15.0), (15.0, 15.0), (15.0, 20.0)]);
            g.line(&[(9.0, 20.0), (9.0, 15.0), (4.0, 15.0)]);
        }
        Icon::Expand => {
            g.line(&[(4.0, 9.0), (12.0, 17.0), (20.0, 9.0)]);
        }
        Icon::Search => {
            // A magnifier with a tangent handle and no internal marks.
            g.line(&[(15.0, 15.0), (21.0, 21.0)]);
            g.circle((10.0, 10.0), 7.0);
        }
        Icon::Legend => {
            // Two swatches and their aligned descriptions.
            g.closed(&[(3.0, 4.0), (8.0, 4.0), (8.0, 9.0), (3.0, 9.0)]);
            g.line(&[(12.0, 6.5), (21.0, 6.5)]);
            g.closed(&[(3.0, 15.0), (8.0, 15.0), (8.0, 20.0), (3.0, 20.0)]);
            g.line(&[(12.0, 17.5), (21.0, 17.5)]);
        }
        Icon::GraphicLegend => {
            // A legend card whose first column holds a door's elevation, with its lines of description beside it.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.line(&[(11.0, 4.0), (11.0, 20.0)]);
            g.closed(&[(5.2, 7.0), (9.0, 7.0), (9.0, 17.0), (5.2, 17.0)]);
            if !compact {
                g.circle((8.2, 12.2), 0.45);
            }
            g.line(&[(13.0, 8.2), (19.0, 8.2)]);
            g.line(&[(13.0, 12.0), (19.0, 12.0)]);
            g.line(&[(13.0, 15.8), (16.6, 15.8)]);
        }
        Icon::Cowork => {
            // Two people, one a step behind the other.
            g.circle((9.0, 7.0), 3.0);
            g.line(&[(3.0, 20.0), (3.0, 16.0), (5.0, 12.5), (13.0, 12.5), (15.0, 16.0), (15.0, 20.0)]);
            g.line(&[(14.5, 4.6), (16.0, 4.0), (18.5, 5.0), (19.0, 7.0), (18.0, 9.5), (16.5, 10.0)]);
            g.line(&[(17.0, 12.5), (19.0, 12.5), (21.0, 16.0), (21.0, 20.0)]);
        }
        Icon::Home => {
            // Home retains its door, keeping it distinct from the modeling Roof icon.
            g.line(&[(3.0, 11.0), (12.0, 3.0), (21.0, 11.0)]);
            g.line(&[(5.0, 9.222222), (5.0, 21.0), (19.0, 21.0), (19.0, 9.222222)]);
            g.line(&[(10.0, 21.0), (10.0, 15.0), (14.0, 15.0), (14.0, 21.0)]);
        }
        Icon::NewFile => {
            g.closed(&[(5.0, 3.0), (14.0, 3.0), (19.0, 8.0), (19.0, 21.0), (5.0, 21.0)]);
            g.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            g.line(&[(9.0, 15.0), (15.0, 15.0)]);
            g.line(&[(12.0, 12.0), (12.0, 18.0)]);
        }
        Icon::Code => {
            g.line(&[(8.0, 6.0), (3.0, 12.0), (8.0, 18.0)]);
            g.line(&[(16.0, 6.0), (21.0, 12.0), (16.0, 18.0)]);
            g.line(&[(14.0, 4.0), (10.0, 20.0)]);
        }
        Icon::Plugins => {
            // A jigsaw's piece: a knob on top and one at the right, a notch at the left.
            g.line(&[(4.0, 13.0), (4.0, 8.0), (9.0, 8.0)]);
            g.arc((11.0, 6.0), 2.8, 135.0, 405.0);
            g.line(&[(13.0, 8.0), (18.0, 8.0), (18.0, 13.0)]);
            g.arc((19.0, 15.0), 2.2, -117.0, 117.0);
            g.line(&[(18.0, 17.0), (18.0, 21.0), (4.0, 21.0), (4.0, 17.0)]);
            g.arc((5.0, 15.0), 2.2, -117.0, 117.0);
        }
        Icon::Check => {
            g.line(&[(7.0, 12.0), (10.5, 15.5), (17.0, 9.0)]);
            g.circle((12.0, 12.0), 9.0);
        }
        Icon::Keyboard => {
            g.closed(&[(3.0, 6.0), (21.0, 6.0), (21.0, 18.0), (3.0, 18.0)]);
            g.line(&[(5.0, 9.0), (7.0, 9.0)]);
            g.line(&[(9.0, 9.0), (11.0, 9.0)]);
            g.line(&[(13.0, 9.0), (15.0, 9.0)]);
            g.line(&[(17.0, 9.0), (19.0, 9.0)]);
            g.line(&[(5.0, 12.0), (7.0, 12.0)]);
            g.line(&[(9.0, 12.0), (11.0, 12.0)]);
            g.line(&[(13.0, 12.0), (15.0, 12.0)]);
            g.line(&[(17.0, 12.0), (19.0, 12.0)]);
            g.line(&[(7.0, 15.0), (17.0, 15.0)]);
        }
        Icon::Back => {
            // A plain arrow pointing left, its head the same angle as Undo's.
            g.line(&[(20.0, 12.0), (4.0, 12.0)]);
            g.line(&[(10.0, 6.0), (4.0, 12.0), (10.0, 18.0)]);
        }
        Icon::LineWeights => {
            // Three pens, each wider: a stroke, then bars as wide as a heavier pen draws.
            g.line(&[(3.0, 5.0), (21.0, 5.0)]);
            g.closed(&[(3.0, 10.0), (21.0, 10.0), (21.0, 12.5), (3.0, 12.5)]);
            g.closed(&[(3.0, 16.0), (21.0, 16.0), (21.0, 20.5), (3.0, 20.5)]);
        }
        Icon::ObjectStyles => {
            // A wall cut, hatched as a cut is, before a plain one seen beyond.
            g.closed(&[(3.0, 4.0), (10.0, 4.0), (10.0, 20.0), (3.0, 20.0)]);
            g.line(&[(3.0, 11.0), (10.0, 4.0)]);
            g.line(&[(3.0, 18.0), (10.0, 11.0)]);
            if !compact {
                g.line(&[(5.0, 20.0), (10.0, 15.0)]);
            }
            g.closed(&[(14.0, 8.0), (21.0, 8.0), (21.0, 20.0), (14.0, 20.0)]);
        }
        Icon::FilledRegion => {
            // An irregular sketched region, hatched inside its outline.
            g.closed(&[(3.0, 6.0), (15.0, 3.0), (21.0, 10.0), (17.0, 21.0), (5.0, 18.0)]);
            g.line(&[(4.2, 12.0), (10.5, 4.6)]);
            g.line(&[(4.8, 17.0), (16.2, 4.3)]);
            if !compact {
                g.line(&[(9.0, 19.0), (19.4, 7.9)]);
            }
            g.line(&[(14.0, 20.3), (20.0, 13.5)]);
        }
        Icon::MaskingRegion => {
            // A plain region over a hatch: what's under it hidden where it lies.
            g.line(&[(3.0, 9.0), (9.0, 3.0)]);
            g.line(&[(3.0, 15.0), (8.0, 10.0)]);
            g.line(&[(3.0, 21.0), (8.0, 16.0)]);
            g.line(&[(15.0, 3.0), (21.0, 3.0)]);
            g.closed(&[(8.0, 8.0), (21.0, 8.0), (21.0, 21.0), (8.0, 21.0)]);
        }
        Icon::FillPatterns => {
            // Three swatches: hatched, crosshatched, solid's outline.
            g.closed(&[(3.0, 3.0), (11.0, 3.0), (11.0, 11.0), (3.0, 11.0)]);
            g.line(&[(3.0, 7.0), (7.0, 3.0)]);
            g.line(&[(7.0, 11.0), (11.0, 7.0)]);
            g.closed(&[(13.0, 3.0), (21.0, 3.0), (21.0, 11.0), (13.0, 11.0)]);
            g.line(&[(17.0, 3.0), (17.0, 11.0)]);
            g.line(&[(13.0, 7.0), (21.0, 7.0)]);
            g.closed(&[(3.0, 13.0), (21.0, 13.0), (21.0, 21.0), (3.0, 21.0)]);
            if !compact {
                g.line(&[(3.0, 17.0), (21.0, 17.0)]);
            }
        }
        Icon::AnnotationSettings => {
            // A pencil leaning back from its tip, the line it has drawn along the bottom ending there.
            g.closed(&[(20.0, 20.0), (18.5, 15.5), (8.5, 5.5), (5.5, 8.5), (15.5, 18.5)]);
            g.line(&[(18.5, 15.5), (15.5, 18.5)]);
            if !compact {
                g.line(&[(11.0, 8.0), (8.0, 11.0)]);
            }
            g.line(&[(3.0, 20.0), (20.0, 20.0)]);
        }
        Icon::Halftone => {
            // A square cut by its diagonal: one half bare, the other lightly hatched, as halftone lightens what it draws.
            g.closed(&[(3.0, 3.0), (21.0, 3.0), (21.0, 21.0), (3.0, 21.0)]);
            g.line(&[(3.0, 21.0), (21.0, 3.0)]);
            g.line(&[(12.0, 21.0), (21.0, 12.0)]);
            if !compact {
                g.line(&[(7.5, 21.0), (21.0, 7.5)]);
                g.line(&[(16.5, 21.0), (21.0, 16.5)]);
            }
        }
        Icon::LinePatterns => {
            // Three lines, dashed, dash-dot and dotted.
            for (a, b) in [(3.0, 8.0), (11.0, 16.0), (19.0, 21.0)] {
                g.line(&[(a, 6.0), (b, 6.0)]);
            }
            g.line(&[(3.0, 12.0), (10.0, 12.0)]);
            g.line(&[(12.5, 12.0), (13.5, 12.0)]);
            g.line(&[(16.0, 12.0), (21.0, 12.0)]);
            for x in [3.5, 7.75, 12.0, 16.25, 20.5] {
                g.line(&[(x - 0.5, 18.0), (x + 0.5, 18.0)]);
            }
        }
        Icon::Circle => {
            // A circle by its centre, a grip there, and a point on it.
            g.circle((12.0, 12.0), 8.5);
            if !compact {
                g.closed(&[(10.5, 10.5), (13.5, 10.5), (13.5, 13.5), (10.5, 13.5)]);
            }
        }
        Icon::Inscribed => {
            // A hexagon about a grip at its centre, the radius out to a corner.
            g.closed(&hexagon(9.0));
            g.closed(&[(10.5, 10.5), (13.5, 10.5), (13.5, 13.5), (10.5, 13.5)]);
            g.line(&[(13.5, 12.0), (21.0, 12.0)]);
        }
        Icon::Circumscribed => {
            // A hexagon about a grip at its centre, the radius square onto the middle of a side.
            g.closed(&hexagon(8.0 / (TAU / 12.0).cos()));
            g.closed(&[(10.5, 10.5), (13.5, 10.5), (13.5, 13.5), (10.5, 13.5)]);
            g.line(&[(12.0, 13.5), (12.0, 20.0)]);
            if !compact {
                g.line(&[(12.0, 17.5), (14.5, 17.5), (14.5, 20.0)]);
            }
        }
        Icon::CentreArc => {
            // A quarter arc round a grip at its centre, with the radius to its middle.
            g.closed(&[(4.0, 16.0), (8.0, 16.0), (8.0, 20.0), (4.0, 20.0)]);
            g.arc((6.0, 18.0), 14.0, -90.0, 0.0);
            if !compact {
                g.line(&[(8.6, 15.4), (14.5, 9.5)]);
            }
        }
        Icon::TangentArc => {
            // A line, then an arc going on from its end the way it ran, to a grip.
            g.line(&[(3.0, 19.5), (10.0, 19.5)]);
            g.arc((10.0, 9.5), 10.0, 90.0, 0.0);
            g.closed(&[(18.0, 5.5), (22.0, 5.5), (22.0, 9.5), (18.0, 9.5)]);
            if !compact {
                g.line(&[(10.0, 17.0), (10.0, 22.0)]);
            }
        }
        Icon::Fillet => {
            // Two lines rounded where they'd meet.
            g.line(&[(4.5, 21.0), (4.5, 12.5)]);
            g.arc((12.5, 12.5), 8.0, 180.0, 270.0);
            g.line(&[(12.5, 4.5), (21.0, 4.5)]);
            if !compact {
                g.line(&[(12.5, 12.5), (8.0, 8.0)]);
            }
        }
        Icon::Spline => {
            // A curve led by its control points: grips off it, where it bends toward them.
            g.cubic([(4.0, 18.0), (7.0, 3.0), (17.0, 21.0), (20.0, 6.0)]);
            g.closed(&[(2.0, 18.0), (6.0, 18.0), (6.0, 22.0), (2.0, 22.0)]);
            g.closed(&[(18.0, 2.0), (22.0, 2.0), (22.0, 6.0), (18.0, 6.0)]);
            if !compact {
                g.closed(&[(8.0, 2.0), (11.0, 2.0), (11.0, 5.0), (8.0, 5.0)]);
                g.closed(&[(13.0, 19.0), (16.0, 19.0), (16.0, 22.0), (13.0, 22.0)]);
            }
        }
        Icon::FitSpline => {
            // A curve passing through its points, each a ring on it.
            g.cubic([(4.6, 15.6), (6.0, 7.0), (9.5, 7.5), (12.0, 12.0)]);
            g.cubic([(12.0, 12.0), (14.5, 16.5), (18.0, 17.0), (19.4, 8.4)]);
            g.circle((3.5, 18.0), 2.0);
            g.circle((20.5, 6.0), 2.0);
            // The points it passes through at the top and the bottom of its waves.
            g.circle((7.9, 8.9), 2.0);
            g.circle((16.1, 15.1), 2.0);
        }
        Icon::Ellipse => {
            // An ellipse about its centre.
            g.ellipse((12.0, 12.0), (9.5, 0.0), (0.0, 6.0), true);
            if !compact {
                g.line(&[(12.0, 10.0), (12.0, 14.0)]);
                g.line(&[(10.0, 12.0), (14.0, 12.0)]);
            }
        }
        Icon::PartialEllipse => {
            // Half an ellipse across its axis, between grips at its ends.
            g.ellipse((12.0, 16.0), (8.5, 0.0), (0.0, 8.5 * 0.8), false);
            g.closed(&[(1.5, 16.0), (5.5, 16.0), (5.5, 20.0), (1.5, 20.0)]);
            g.closed(&[(18.5, 16.0), (22.5, 16.0), (22.5, 20.0), (18.5, 20.0)]);
            // Its axis, between the grips: dashed, or one line where dashes would blur.
            if compact {
                g.line(&[(5.5, 18.0), (18.5, 18.0)]);
            } else {
                g.line(&[(8.0, 18.0), (10.5, 18.0)]);
                g.line(&[(13.5, 18.0), (16.0, 18.0)]);
            }
        }
        Icon::Polyline => {
            // One line through several points, a grip at either end.
            g.line(&[(4.0, 18.0), (9.0, 8.0), (15.0, 15.0), (20.0, 6.0)]);
            g.closed(&[(2.0, 18.0), (6.0, 18.0), (6.0, 22.0), (2.0, 22.0)]);
            g.closed(&[(18.0, 2.0), (22.0, 2.0), (22.0, 6.0), (18.0, 6.0)]);
        }
        Icon::PickLines => {
            // A line, and the pointer that picks it.
            g.line(&[(3.0, 7.0), (21.0, 7.0)]);
            g.closed(&[(9.0, 10.0), (9.0, 20.5), (11.8, 17.7), (13.6, 21.0), (15.4, 20.1), (13.7, 16.8), (17.5, 16.8)]);
        }
        Icon::OtherFace => {
            // Two faces meeting at an edge, the profile on the upper one, and the arrow that takes it over to the other.
            g.line(&[(3.0, 13.0), (13.0, 13.0), (13.0, 21.0)]);
            g.line(&[(5.0, 13.0), (5.0, 8.0), (10.0, 8.0), (10.0, 13.0)]);
            g.line(&[(13.0, 4.0), (18.0, 6.0), (20.0, 12.0)]);
            g.line(&[(17.0, 10.0), (20.0, 12.5), (21.5, 9.0)]);
        }
        Icon::Eyedropper => {
            // A dropper held aslant: its bulb at the top, its collar, its glass down to the tip, and a drop.
            g.closed(&[(15.5, 5.0), (18.0, 2.5), (21.5, 6.0), (19.0, 8.5)]);
            g.line(&[(12.5, 5.0), (19.0, 11.5)]);
            g.line(&[(14.0, 6.5), (5.5, 15.0), (4.0, 20.0), (9.0, 18.5), (17.5, 10.0)]);
        }
        Icon::Syringe => {
            // A syringe the same way: its plunger at the top, its barrel, and the needle.
            g.line(&[(17.0, 2.5), (21.5, 7.0)]);
            g.line(&[(19.2, 4.8), (16.0, 8.0)]);
            g.closed(&[(13.0, 5.0), (19.0, 11.0), (11.0, 19.0), (5.0, 13.0)]);
            g.line(&[(8.0, 16.0), (2.5, 21.5)]);
            if !compact {
                g.line(&[(10.5, 7.5), (12.5, 9.5)]);
                g.line(&[(8.0, 10.0), (10.0, 12.0)]);
            }
        }
        Icon::JoinPolyline => {
            // Two lines meeting at one grip: one line now.
            g.line(&[(3.0, 20.0), (10.0, 11.0)]);
            g.line(&[(14.0, 11.0), (21.0, 20.0)]);
            g.closed(&[(10.0, 7.0), (14.0, 7.0), (14.0, 11.0), (10.0, 11.0)]);
            if !compact {
                g.line(&[(5.0, 4.0), (8.0, 6.5)]);
                g.line(&[(19.0, 4.0), (16.0, 6.5)]);
            }
        }
        Icon::CurtainGridVertical => {
            // A panel of a curtain wall, a new line up through it.
            g.closed(&[(4.0, 3.0), (20.0, 3.0), (20.0, 21.0), (4.0, 21.0)]);
            g.line(&[(12.0, 3.0), (12.0, 21.0)]);
            if !compact {
                g.line(&[(8.0, 12.0), (10.5, 12.0)]);
                g.line(&[(13.5, 12.0), (16.0, 12.0)]);
            }
        }
        Icon::WallSweep => {
            // A wall's face with a moulding run across it, its profile standing out at the end.
            g.closed(&[(5.0, 4.0), (20.0, 4.0), (20.0, 20.0), (5.0, 20.0)]);
            g.closed(&[(5.0, 10.0), (20.0, 10.0), (20.0, 14.0), (5.0, 14.0)]);
            g.closed(&[(5.0, 10.0), (3.0, 10.0), (2.0, 11.0), (3.0, 12.0), (2.5, 13.0), (3.0, 14.0), (5.0, 14.0)]);
        }
        Icon::WallReveal => {
            // A wall's face with a groove cut across it, notched into its end.
            g.closed(&[(4.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0), (4.0, 14.0), (7.0, 14.0), (7.0, 10.0), (4.0, 10.0)]);
            g.line(&[(7.0, 10.0), (20.0, 10.0)]);
            g.line(&[(7.0, 14.0), (20.0, 14.0)]);
        }
        Icon::Fascia => {
            // A roof's eave in section: the deck sloping down to its edge, and a moulding hung under its end.
            g.closed(&[(2.0, 9.0), (17.0, 3.0), (17.0, 5.5), (2.0, 11.5)]);
            g.closed(&[
                (13.0, 5.6),
                (17.0, 5.6),
                (17.0, 9.0),
                (19.0, 9.0),
                (20.0, 10.5),
                (19.0, 12.0),
                (17.5, 13.0),
                (17.5, 15.0),
                (13.0, 15.0),
            ]);
            if !compact {
                g.line(&[(4.0, 15.0), (4.0, 21.0)]);
                g.line(&[(4.0, 15.0), (13.0, 15.0)]);
            }
        }
        Icon::Downspout => {
            // The gutter's trough, and its pipe back to the wall, down it and out at the foot.
            g.line(&[(13.0, 3.0), (13.0, 6.0), (21.0, 6.0), (21.0, 3.0)]);
            g.line(&[(17.0, 6.0), (17.0, 9.0), (9.0, 13.0), (9.0, 19.0), (13.0, 21.0)]);
            g.line(&[(5.0, 9.0), (5.0, 21.0)]);
        }
        Icon::Gutter => {
            // A roof's eave in section: the deck sloping down to its edge, a fascia board under its end, and the gutter's
            // trough hung off the board's face.
            g.closed(&[(6.0, 9.0), (20.0, 3.0), (20.0, 5.5), (6.0, 11.5)]);
            g.closed(&[(6.0, 11.5), (8.5, 11.5), (8.5, 17.0), (6.0, 17.0)]);
            g.line(&[(6.0, 12.5), (6.0, 18.0), (2.0, 18.0), (2.0, 13.5)]);
        }
        Icon::Soffit => {
            // A roof's eave in section: the deck sloping down to its edge, the fascia under its end, and the soffit run back
            // from the fascia to the wall.
            g.closed(&[(2.0, 7.0), (19.0, 2.0), (19.0, 4.5), (2.0, 9.5)]);
            g.closed(&[(17.0, 4.8), (20.0, 4.8), (20.0, 14.0), (17.0, 14.0)]);
            g.closed(&[(6.0, 11.0), (17.0, 11.0), (17.0, 13.0), (6.0, 13.0)]);
            g.line(&[(4.0, 9.0), (4.0, 22.0)]);
            g.line(&[(6.0, 9.0), (6.0, 22.0)]);
        }
        Icon::SweepHorizontal => {
            // A wall's face, a sweep run across it.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(3.0, 10.5), (21.0, 10.5), (21.0, 13.5), (3.0, 13.5)]);
        }
        Icon::SweepVertical => {
            // A wall's face, a sweep run up it.
            g.closed(&[(3.0, 4.0), (21.0, 4.0), (21.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(10.5, 4.0), (13.5, 4.0), (13.5, 20.0), (10.5, 20.0)]);
        }
        Icon::SweepRestart => {
            // A wall with its sweep, and an arrow coming round to start again.
            g.closed(&[(3.0, 3.0), (16.0, 3.0), (16.0, 15.0), (3.0, 15.0)]);
            g.closed(&[(3.0, 7.5), (16.0, 7.5), (16.0, 10.5), (3.0, 10.5)]);
            g.arc((18.0, 18.0), 3.8, -60.0, 240.0);
            g.line(&[(14.6, 14.9), (15.1, 18.4), (18.4, 17.4)]);
        }
        Icon::RevealVertical => {
            // A wall's face, a groove up it that notches its top.
            g.closed(&[(4.0, 4.0), (9.0, 4.0), (9.0, 8.0), (15.0, 8.0), (15.0, 4.0), (20.0, 4.0), (20.0, 20.0), (4.0, 20.0)]);
            g.line(&[(9.0, 8.0), (9.0, 20.0)]);
            g.line(&[(15.0, 8.0), (15.0, 20.0)]);
        }
        Icon::RevealRestart => {
            // A wall with its groove, and an arrow coming round to start again.
            g.closed(&[(3.0, 3.0), (16.0, 3.0), (16.0, 15.0), (3.0, 15.0), (3.0, 10.5), (5.5, 10.5), (5.5, 7.5), (3.0, 7.5)]);
            g.line(&[(5.5, 7.5), (16.0, 7.5)]);
            g.line(&[(5.5, 10.5), (16.0, 10.5)]);
            g.arc((18.0, 18.0), 3.8, -60.0, 240.0);
            g.line(&[(14.6, 14.9), (15.1, 18.4), (18.4, 17.4)]);
        }
        Icon::SweepAddRemove => {
            // A wall with its sweep, a minus and a plus: walls taken off it or added.
            g.closed(&[(3.0, 4.0), (15.0, 4.0), (15.0, 16.0), (3.0, 16.0)]);
            g.closed(&[(3.0, 8.5), (15.0, 8.5), (15.0, 11.5), (3.0, 11.5)]);
            g.line(&[(17.0, 5.0), (21.5, 5.0)]);
            g.line(&[(16.5, 18.5), (21.5, 18.5)]);
            g.line(&[(19.0, 16.0), (19.0, 21.0)]);
        }
        Icon::SweepReturns => {
            // In plan, a sweep along a wall turning round the wall's end, mitred at the corner.
            g.closed(&[(3.0, 14.0), (17.0, 14.0), (17.0, 20.0), (3.0, 20.0)]);
            g.closed(&[(3.0, 9.0), (21.0, 9.0), (21.0, 20.0), (17.0, 20.0), (17.0, 14.0), (3.0, 14.0)]);
            g.line(&[(17.0, 14.0), (21.0, 9.0)]);
        }
        Icon::CutVertical => {
            // A board running up a gable, the same in all three, its foot sawn plumb; the saw's line goes on past it.
            g.closed(&[(4.0, 13.55), (21.0, 2.5), (21.0, 8.5), (4.0, 19.55)]);
            g.line(&[(4.0, 11.0), (4.0, 22.1)]);
        }
        Icon::CutHorizontal => {
            // Its foot sawn level, and the level cornice it lands on.
            g.closed(&[(3.0, 14.2), (21.0, 2.5), (21.0, 8.5), (12.23, 14.2)]);
            g.line(&[(1.6, 14.2), (15.6, 14.2)]);
            if !compact {
                g.line(&[(3.0, 19.0), (21.0, 19.0)]);
            }
        }
        Icon::CutPerpendicular => {
            // Its foot sawn square to its length.
            g.closed(&[(2.6, 14.46), (21.0, 2.5), (21.0, 8.5), (5.34, 18.67)]);
            g.line(&[(1.6, 12.92), (6.9, 21.07)]);
        }
        Icon::CurtainGridHorizontal => {
            // A panel of a curtain wall, a new line across it.
            g.closed(&[(4.0, 3.0), (20.0, 3.0), (20.0, 21.0), (4.0, 21.0)]);
            g.line(&[(4.0, 12.0), (20.0, 12.0)]);
            if !compact {
                g.line(&[(12.0, 6.5), (12.0, 10.5)]);
                g.line(&[(12.0, 13.5), (12.0, 17.5)]);
            }
        }
        Icon::CurtainSegment => {
            // A panel of a curtain wall, a stretch gone from the line up through it.
            g.closed(&[(4.0, 3.0), (20.0, 3.0), (20.0, 21.0), (4.0, 21.0)]);
            g.line(&[(12.0, 3.0), (12.0, 8.0)]);
            g.line(&[(12.0, 16.0), (12.0, 21.0)]);
            if !compact {
                g.line(&[(9.5, 10.0), (14.5, 14.0)]);
                g.line(&[(14.5, 10.0), (9.5, 14.0)]);
            }
        }
        Icon::ExplodePolyline => {
            // A polyline come apart into its pieces.
            g.line(&[(3.0, 18.0), (7.5, 10.0)]);
            g.line(&[(10.0, 9.0), (14.0, 15.0)]);
            g.line(&[(16.5, 14.0), (21.0, 6.0)]);
            if !compact {
                g.line(&[(8.5, 13.5), (8.5, 16.0)]);
                g.line(&[(15.5, 9.5), (15.5, 7.0)]);
            }
        }
        Icon::Rectangle => {
            // A sketched rectangle by its two opposite corners, each a grip; its sides stop at the grips.
            g.closed(&[(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)]);
            g.closed(&[(17.0, 17.0), (21.0, 17.0), (21.0, 21.0), (17.0, 21.0)]);
            g.line(&[(7.0, 5.0), (19.0, 5.0), (19.0, 17.0)]);
            g.line(&[(17.0, 19.0), (5.0, 19.0), (5.0, 7.0)]);
        }
    }
    g.0
}

/// A hexagon about the middle, its corners `r` from it, two of them level with it.
fn hexagon(r: f32) -> [(f32, f32); 6] {
    std::array::from_fn(|k| {
        let a = TAU * k as f32 / 6.0;
        (12.0 + r * a.cos(), 12.0 + r * a.sin())
    })
}

#[derive(Default)]
struct Glyph(Vec<Outline>);

impl Glyph {
    /// A file of the format `name` says: its sheet, a corner folded, the format lettered across it, and below that an arrow into
    /// it (`Some(false)`, an import), a chain's link (`Some(true)`, a link) or nothing.
    fn file(&mut self, name: &str, linked: Option<bool>) {
        self.line(&[(5.0, 7.0), (5.0, 2.5), (14.0, 2.5), (18.0, 6.5), (18.0, 7.0)]);
        self.closed(&[(2.0, 8.0), (21.0, 8.0), (21.0, 16.0), (2.0, 16.0)]);
        for (i, letter) in name.chars().enumerate() {
            let x = 4.0 + 5.5 * i as f32;
            for stroke in letter_strokes(letter) {
                let points: Vec<_> = stroke.iter().map(|&(u, v)| (x + 3.8 * u, 10.0 + 4.0 * v)).collect();
                self.line(&points);
            }
        }
        match linked {
            Some(false) => {
                self.line(&[(5.0, 17.0), (5.0, 21.5), (10.0, 21.5)]);
                self.line(&[(22.0, 19.5), (13.0, 19.5)]);
                self.line(&[(15.0, 17.5), (13.0, 19.5), (15.0, 21.5)]);
            }
            Some(true) => {
                self.line(&[(5.0, 17.0), (5.0, 21.5), (9.0, 21.5)]);
                self.closed(&[(12.0, 18.0), (17.0, 18.0), (17.0, 21.5), (12.0, 21.5)]);
                self.line(&[(15.0, 19.75), (22.0, 19.75)]);
            }
            None => self.line(&[(5.0, 17.0), (5.0, 21.5), (18.0, 21.5), (18.0, 17.0)]),
        }
    }

    fn line(&mut self, points: &[(f32, f32)]) {
        self.0.push(Outline { points: points.iter().map(|&(x, y)| pos2(x, y)).collect(), closed: false });
    }

    fn closed(&mut self, points: &[(f32, f32)]) {
        self.0.push(Outline { points: points.iter().map(|&(x, y)| pos2(x, y)).collect(), closed: true });
    }

    /// A dot: a ring so small that the pen fills it.
    fn dot(&mut self, center: (f32, f32)) {
        let points = (0..8)
            .map(|i| {
                let angle = TAU * i as f32 / 8.0;
                pos2(center.0 + 0.2 * angle.cos(), center.1 + 0.2 * angle.sin())
            })
            .collect();
        self.0.push(Outline { points, closed: true });
    }

    /// `between` dots spaced evenly along the segment from `a` to `b`, none at its ends.
    fn dotted(&mut self, a: (f32, f32), b: (f32, f32), between: usize) {
        for i in 1..=between {
            let t = i as f32 / (between + 1) as f32;
            self.dot((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }

    // Curves share a 2.8 degree maximum angular step, so small arcs do not turn
    // into visible polygons when inspected enlarged or on a high-DPI display.
    fn arc(&mut self, center: (f32, f32), radius: f32, from: f32, to: f32) {
        let start = from.to_radians();
        let sweep = (to - from).to_radians();
        let steps = (sweep.abs() / TAU * 128.0).ceil().max(2.0) as usize;
        let points = (0..=steps)
            .map(|i| {
                let angle = start + sweep * i as f32 / steps as f32;
                pos2(center.0 + radius * angle.cos(), center.1 + radius * angle.sin())
            })
            .collect();
        self.0.push(Outline { points, closed: false });
    }

    fn circle(&mut self, center: (f32, f32), radius: f32) {
        let points = (0..128)
            .map(|i| {
                let angle = TAU * i as f32 / 128.0;
                pos2(center.0 + radius * angle.cos(), center.1 + radius * angle.sin())
            })
            .collect();
        self.0.push(Outline { points, closed: true });
    }

    fn ellipse(&mut self, center: (f32, f32), a: (f32, f32), b: (f32, f32), closed: bool) {
        let (start, sweep, count) = if closed { (0.0, TAU, 128) } else { (TAU * 0.5, TAU * 0.5, 65) };
        let steps = if closed { count } else { count - 1 };
        let points = (0..count)
            .map(|i| {
                let angle = start + sweep * i as f32 / steps as f32;
                pos2(center.0 + a.0 * angle.cos() + b.0 * angle.sin(), center.1 + a.1 * angle.cos() + b.1 * angle.sin())
            })
            .collect();
        self.0.push(Outline { points, closed });
    }

    fn cubic(&mut self, control: [(f32, f32); 4]) {
        let [a, b, c, d] = control.map(|(x, y)| pos2(x, y).to_vec2());
        let points = (0..=48)
            .map(|i| {
                let t = i as f32 / 48.0;
                let u = 1.0 - t;
                (a * u.powi(3) + b * 3.0 * u.powi(2) * t + c * 3.0 * u * t.powi(2) + d * t.powi(3)).to_pos2()
            })
            .collect();
        self.0.push(Outline { points, closed: false });
    }
}

/// The strokes of a letter of a file's format, on a cell one wide and one tall with y down.
fn letter_strokes(letter: char) -> &'static [&'static [(f32, f32)]] {
    match letter {
        'B' => &[&[(0.0, 0.0), (0.8, 0.0), (0.8, 0.45), (0.0, 0.45)], &[(0.8, 0.45), (1.0, 0.6), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]],
        'C' => &[&[(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]],
        'D' => &[&[(0.0, 0.0), (0.6, 0.0), (1.0, 0.35), (1.0, 0.65), (0.6, 1.0), (0.0, 1.0), (0.0, 0.0)]],
        'F' => &[&[(1.0, 0.0), (0.0, 0.0), (0.0, 1.0)], &[(0.0, 0.5), (0.8, 0.5)]],
        'G' => &[&[(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.55), (0.6, 0.55)]],
        'I' => &[&[(0.5, 0.0), (0.5, 1.0)]],
        'J' => &[&[(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.7)]],
        'O' => &[&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 0.0)]],
        'P' => &[&[(0.0, 1.0), (0.0, 0.0), (1.0, 0.0), (1.0, 0.55), (0.0, 0.55)]],
        'W' => &[&[(0.0, 0.0), (0.25, 1.0), (0.5, 0.3), (0.75, 1.0), (1.0, 0.0)]],
        _ => &[],
    }
}

/// Fit the original line-only geometry to a rectangle with a constant-width pen.
pub fn shapes(icon: Icon, rect: Rect, ink: Color32) -> Vec<Shape> {
    let side = rect.width().min(rect.height());
    if !side.is_finite() || side <= 0.0 || !rect.min.is_finite() || !rect.max.is_finite() {
        return Vec::new();
    }
    let scale = side / 24.0;
    let origin = rect.center() - vec2(side, side) * 0.5;
    let stroke = Stroke::new(STROKE_WIDTH, ink);
    outlines(icon, side <= COMPACT_SIDE)
        .into_iter()
        .map(|outline| {
            let points = outline.points.into_iter().map(|p| origin + p.to_vec2() * scale).collect();
            if outline.closed { Shape::closed_line(points, stroke) } else { Shape::line(points, stroke) }
        })
        .collect()
}

/// The widest an icon is drawn compact and in one ink by [`paint`].
const INKED_SIDE: f32 = 19.0;

/// Paint the optical size appropriate to the allocation, centered without distortion: the compact drawing in `ink`, or the
/// large one in the accent's colours and as faded as `ink` is.
pub fn paint(painter: &Painter, icon: Icon, rect: Rect, ink: Color32) {
    let large = rect.width().min(rect.height()) > INKED_SIDE;
    svg::paint(painter, icon, rect, ink, large.then(|| colours::Colours::of(&crate::style::pal())));
}

/// Paint the compact drawing in `ink` at any size, where the ink says something: a sketch's green Finish and red Cancel, an
/// icon on a disc of the accent.
pub fn paint_inked(painter: &Painter, icon: Icon, rect: Rect, ink: Color32) {
    svg::paint(painter, icon, rect, ink, None);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn every_size_has_finite_geometry_and_room_for_its_stroke() {
        for &icon in Icon::ALL {
            for compact in [false, true] {
                let paths = outlines(icon, compact);
                assert!(!paths.is_empty(), "{icon:?}, compact={compact}");
                for path in paths {
                    assert!(path.points.len() >= if path.closed { 3 } else { 2 }, "{icon:?}");
                    for p in path.points {
                        assert!(p.is_finite(), "{icon:?}");
                        assert!((1.5..=22.5).contains(&p.x) && (1.5..=22.5).contains(&p.y), "{icon:?}: {p:?}");
                    }
                }
            }
            for size in [15.0, 18.0, 19.0, 22.0, 24.0, 48.0] {
                for allocation in [vec2(size, size), vec2(size * 2.0, size), vec2(size, size * 2.0)] {
                    let rect = Rect::from_min_size(pos2(37.0, 53.0), allocation);
                    let paths = shapes(icon, rect, Color32::WHITE);
                    assert!(!paths.is_empty());
                    for shape in paths {
                        let Shape::Path(path) = shape else {
                            panic!("Only unfilled paths are allowed");
                        };
                        assert_eq!(path.stroke.width, STROKE_WIDTH, "{icon:?}");
                        assert_eq!(path.fill, Color32::TRANSPARENT, "{icon:?}");
                        let bounds = Rect::from_points(&path.points).expand(STROKE_WIDTH * 0.5);
                        assert!(rect.contains_rect(bounds), "{icon:?} at {size}: {bounds:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn small_sizes_reduce_detail_without_changing_the_symbols() {
        for icon in [
            Icon::Dormer,
            Icon::DataOutlet,
            Icon::Equipment,
            Icon::Rack,
            Icon::MaterialTag,
            Icon::Keynote,
            Icon::TagAll,
            Icon::ArrangeTags,
            Icon::CheckTags,
            Icon::Spelling,
            Icon::Blend,
            Icon::Revolve,
            Icon::VoidForms,
        ] {
            assert!(outlines(icon, true).len() < outlines(icon, false).len(), "{icon:?}");
        }
    }

    #[test]
    fn the_family_editors_forms_each_have_their_own_drawing() {
        // Create > Forms had one icon for all six, Create Form's: each is its own now (and Model by Code's), and none is Create Form's or the
        // box a component is.
        let forms = [
            Icon::Extrusion,
            Icon::Blend,
            Icon::Revolve,
            Icon::Sweep,
            Icon::SweptBlend,
            Icon::ModelByCode,
            Icon::VoidForms,
            Icon::CreateForm,
            Icon::Component,
        ];
        let drawn = |icon: Icon, compact: bool| -> Vec<(Vec<[i32; 2]>, bool)> {
            let grid = |p: &Pos2| [(p.x * 100.0).round() as i32, (p.y * 100.0).round() as i32];
            outlines(icon, compact).iter().map(|o| (o.points.iter().map(grid).collect(), o.closed)).collect()
        };
        for compact in [false, true] {
            for (i, a) in forms.iter().enumerate() {
                for b in forms.iter().skip(i + 1) {
                    assert_ne!(drawn(*a, compact), drawn(*b, compact), "{a:?} and {b:?}, compact={compact}");
                }
            }
        }
        // The others the Create tab borrowed: Model Text isn't Text, Connector isn't Pipe, Show isn't the eye.
        for (own, borrowed) in [(Icon::ModelText, Icon::Text), (Icon::Connector, Icon::Pipe), (Icon::ShowWorkPlane, Icon::Visibility)] {
            assert_ne!(drawn(own, false), drawn(borrowed, false), "{own:?}");
        }
    }

    #[test]
    fn void_forms_is_dots_at_its_corners_and_along_its_edges() {
        // Seven corners, two dots along each of six sloping edges and one along each of three upright ones.
        let dots = outlines(Icon::VoidForms, false);
        assert_eq!(dots.len(), 22);
        assert_eq!(outlines(Icon::VoidForms, true).len(), 16, "one along each edge when compact");
        // Each is a ring smaller than the pen, which fills it; and no two stand closer than two pens.
        let centres: Vec<Pos2> = dots.iter().map(|o| Rect::from_points(&o.points).center()).collect();
        for (i, o) in dots.iter().enumerate() {
            let size = Rect::from_points(&o.points).size();
            assert!(o.closed && size.x < STROKE_WIDTH && size.y < STROKE_WIDTH, "{size:?}");
            for other in centres.iter().skip(i + 1) {
                assert!(centres[i].distance(*other) > 2.0 * STROKE_WIDTH, "{:?} and {other:?}", centres[i]);
            }
        }
        let mut g = Glyph::default();
        g.dotted((0.0, 5.0), (9.0, 5.0), 2);
        let at: Vec<f32> = g.0.iter().map(|o| Rect::from_points(&o.points).center().x).collect();
        assert!((at[0] - 3.0).abs() < 1e-4 && (at[1] - 6.0).abs() < 1e-4, "{at:?}");
    }

    #[test]
    fn invalid_allocations_are_ignored() {
        for size in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(shapes(Icon::Wall, Rect::from_min_size(Pos2::ZERO, vec2(size, size)), Color32::WHITE).is_empty());
        }
    }
}
