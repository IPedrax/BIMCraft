#![recursion_limit = "256"]

//! BIMCraft's desktop front end, in egui: a thin shell over the core's [`Session`]. Panels read
//! the session's model and change it only through [`Session::execute`], so the desktop, the CLI,
//! scripts and agents share one set of commands, rules and undo history. The layout is Revit's:
//! the Quick Access Toolbar over the ribbon's tabs, a contextual Modify tab for the tool or the
//! selection, the Options Bar, Properties over the Project Browser on the left, views in tabs
//! (plans, the 3D view, schedules), and the tool's prompt in the status bar.

use crate::popup::Modal;

use bimcraft_i18n::msg;

mod adaptive_editor;
mod adaptive_place;
mod adaptive_view;
mod agent_show;
mod align_material;
mod archicad;
mod areas;
mod assistant;
mod background;
mod background_grid;
pub mod bench;
mod browser;
mod browser_org;
mod cad;
mod camera;
mod canvas;
mod ceilingslopes;
mod cells;
mod central;
mod chain;
mod classification;
mod clipboard;
mod clouds;
mod codes;
mod colour;
mod connectors;
mod context;
mod contour;
pub mod control;
mod coordinates;
pub mod cowork;
mod cursor;
mod curtain;
mod dialog;
mod dimension_merge;
mod dimensions_lost;
mod dimtypes;
mod display;
mod dock;
mod dormercut;
mod double_click;
mod draw;
mod duplicate;
mod editor;
mod electrical;
mod export;
mod favorite_parameters;
mod favorites;
mod fillpatterns;
mod filter;
mod find;
mod find_replace;
mod finishes;
mod flips;
mod fly;
mod footer;
mod framing_diagram;
mod framing_members;
mod framing_system_type;
mod framing_ui;
mod gpu;
mod halftone;
pub mod keys;
mod overrides;
mod pictures;
mod plant_pick;
mod plants;
mod plugin_form;
mod plugin_panels;
mod printsets;
mod profile;
mod profile_pick;
mod publisher;
mod railingtype;
mod rehost;
mod stairdisplay;
mod stairgrips;
mod stairtype;
mod viewporttype;
mod viewrange;
pub use gpu::{features_for, limits_for, points_drawn_by};
mod array;
mod asset_manager;
mod columnsched;
mod coordination;
mod drafting;
mod family_browser;
mod family_files;
mod generate_layout;
mod graphics;
mod graphicsched;
mod gridheads;
mod gridtypes;
mod groups;
mod guardcheck;
mod guide_refs;
mod headingui;
pub mod icons;
mod image_grips;
mod inquiry;
mod key_tables;
mod keynote_list;
mod keynote_tool;
mod keynotes;
pub mod lang;
mod layer_section;
mod length;
mod levelheads;
mod leveltypes;
mod linestyles;
mod lineweights;
mod links;
mod manage_links;
mod markdown;
mod materials;
mod membershape;
mod membertype;
mod mep;
mod mesh;
mod minimap;
mod mode_sign;
mod motion;
mod nested_tab;
mod notes;
mod objectstyles;
mod onsheet;
mod opening;
mod orbit;
pub mod own_window;
pub mod pacing;
mod panelsched;
mod panes;
mod paper;
mod parameters;
mod pattern_pick;
mod phasing;
mod platform;
mod plugins;
mod popup;
mod presets;
mod project_tab;
pub mod project_templates;
mod project_units;
mod projectinfo;
mod projects;
mod properties;
mod purge;
mod pyaddins;
mod rebar_detail;
pub mod recent;
mod reinforce;
mod renames;
mod retained;
mod revision_cloud_grips;
mod revisions;
pub mod revit;
mod ribbon;
mod roof_edges;
mod route_draw;
mod routing;
mod row_grips;
mod scale;
mod schedfields;
mod schedgrid;
mod schedpaper;
mod schedscope;
mod schedstyle;
mod schedwindow;
mod scope_box;
mod script;
mod scrolling;
mod section;
mod section_box;
mod section_reference;
mod section_worker;
mod sectiontypes;
mod select_title_block;
mod selection_history;
pub mod settings;
mod shape;
pub mod shortcuts;
mod site;
mod sketch;
mod sketch3d;
pub mod software;
pub mod spacemouse;
mod spelling;
mod spots;
mod standards;
mod start;
mod starting_view;
mod status;
mod steel;
mod stream;
mod structure;
mod style;
mod swap;
mod tabcolors;
mod table_edit;
mod tagcheck;
mod tagdrawn;
mod tagleader;
mod tagtypes;
mod takeoff;
mod templates;
#[cfg(test)]
mod tests;
mod textformat;
mod texttypes;
mod title_block_labels;
mod titlebar;
mod tool_tab;
mod tool_views;
mod triad;
mod truss_ui;
mod typeprops;
mod underlay;
mod updates;
mod view_house;
mod view_worker;
mod welcome;
pub mod window;
mod workplane;
mod zoom;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use bimcraft_core::dims::Placing as DimMode;
use bimcraft_core::engine::{self, Session};
use bimcraft_core::files;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{
    CEILING_HEIGHT, DimKind, Element, Id, Justify, LeaderKind, Location, MemberSide, Model, Reference, RoomArea, STAIR_WIDTH,
};
use bimcraft_core::snap::{Kind as Snap, Snaps};
use bimcraft_core::units::Units;
use bimcraft_core::{element_json, render, schedule, stairs};
use egui::containers::menu::{MenuButton, SubMenuButton};
use egui::{
    Align, Align2, Area, CentralPanel, Color32, ComboBox, Context, CornerRadius, Event, FontId, Frame, Id as UiId, Key, KeyboardShortcut,
    Layout, Margin, Modifiers, Order, Panel, Popup, Pos2, Rect, Response, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, ViewportCommand, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use bimcraft_core::language::Language;
mod autosave;
use icons::Icon;
use lang::{Lang, t, tf};
use ribbon::panel;
use style::pal;

/// A view: what the middle of the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sheet {
    /// A level's floor plan.
    Plan(Id),
    /// A level's reflected ceiling plan.
    Ceiling(Id),
    /// The default 3D view, `{3D}`.
    View3D,
    /// A section's or an elevation's view.
    Section(Id),
    /// A drafting view: a drawing of the project's own.
    Drafting(Id),
    /// A sheet: paper with a title block, and views placed on it.
    Paper(Id),
    /// One of the schedules every project has, by its category (`schedule::VIEWS`): the project's
    /// own once it's changed.
    Schedule(&'static str),
    /// Another schedule of the project's, by id.
    Table(Id),
    /// A view of an open family document: its {3D} (none), or a plan or an elevation (`editor/tabs.rs`).
    Family(editor::tabs::DocId, Option<bimcraft_core::family::views::Which>),
}

/// Which of Modify > Geometry > Join's three the Join tool does with the pair picked (T23).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinMode {
    /// Join Geometry: the first picked cuts the second.
    Join,
    /// Switch Join Order: the one that was cut cuts the other.
    Switch,
    /// Unjoin Geometry: neither cuts the other.
    Unjoin,
}

impl JoinMode {
    /// The command that does it.
    pub(crate) fn command(self) -> &'static str {
        match self {
            JoinMode::Join => "join_geometry",
            JoinMode::Switch => "switch_join_order",
            JoinMode::Unjoin => "unjoin_geometry",
        }
    }
}

/// How many tools Recent Commands lists, as Revit's five.
const RECENT_TOOLS: usize = 5;

/// What clicks on the plan do.
#[derive(Clone, Debug, PartialEq)]
pub enum Tool {
    /// Select the element under the cursor.
    Modify,
    /// Rehost the selected ordinary opening by picking another straight wall in a plan.
    PickNewHost,
    /// The points of the wall chain clicked so far.
    Wall(Vec<P2>),
    Door,
    Window,
    /// Wall: Sweep: the sweep a click adds to the wall under the cursor, at its height, shown halftone before (`orbit/sweeps.rs`).
    WallSweep,
    /// Wall: Reveal: the groove a click cuts in the wall under the cursor, at its height (`orbit/reveals.rs`).
    WallReveal,
    /// Roof: Fascia: a click on a line of a roof's level eave or gable edge (its underside or its top, as Revit's), lit before,
    /// runs the profile along it; a click on one that has it takes it off (`orbit/fascias.rs`).
    Fascia,
    /// Roof: Gutter: a click on a horizontal edge of a roof's eave or of a fascia hangs the profile along it, the edge lit
    /// as a strip before; a click on one that has it takes it off (`orbit/gutters.rs`).
    Gutter,
    /// Roof: Soffit: in a plan or a ceiling plan, the soffit's boundary sketched at once (Create Soffit Boundary), with Pick
    /// Roof Edges and Pick Walls, whose lines lock to the roof's edge and the wall's face (`contour.rs`).
    Soffit,
    /// Roof: Downspout: a click on a roof's gutter runs a pipe from it down to the ground (`orbit/downspouts.rs`).
    Downspout,
    /// Modify Returns on wall `wall`'s sweep `sweep`: a click returns the end under the cutter, or cuts it straight (`orbit/sweep_edit.rs`).
    SweepReturns {
        wall: Id,
        sweep: usize,
    },
    /// Add/Remove Walls for wall `wall`'s sweep `sweep`: a click runs it along another wall, or takes it off one (`orbit/sweep_edit.rs`).
    SweepWalls {
        wall: Id,
        sweep: usize,
    },
    /// Add/Remove Segments for roof `roof`'s fascia `fascia`: a click on an eave of the roof adds it to the fascia, or takes it
    /// off (`orbit/fascias.rs`).
    FasciaSegments {
        roof: Id,
        fascia: usize,
    },
    Room,
    /// Room separation lines, one a click from the point before: the last point clicked, while the chain goes on.
    RoomSeparator(Option<P2>),
    /// Area: a click names the loop of area lines round it, on an area plan (`areas.rs`).
    Area,
    /// Area Line's Pick Walls: a click lays an area line along a side of the wall under it (`areas.rs`).
    AreaWalls,
    /// The Options Bar asks for the new level's elevation.
    Level,
    /// The grid's start, once clicked.
    Grid(Option<P2>),
    /// A scope box's first corner, once clicked: two opposite corners draw it in a plan.
    ScopeBox(Option<P2>),
    /// A model-axis-aligned 3D revision region, drawn by two plan corners.
    RevisionRegion(Option<P2>),
    /// A reference plane's start, once clicked: two clicks draw an upright plane through them.
    ReferencePlane(Option<P2>),
    /// Move the selection: its base point, once clicked.
    Move(Option<P2>),
    /// Place grid lines on a curtain wall: hover to see where, click to place, Esc to stop.
    CurtainGrid {
        wall: Id,
        way: bimcraft_core::curtain::GridWay,
    },
    /// Take stretches of a curtain wall's grid lines off, or put them back: hover to see which, click, Esc to stop.
    CurtainSegment {
        wall: Id,
    },
    /// Copy the selection: its base point, once clicked.
    Copy(Option<P2>),
    /// Paste from Clipboard: what's pasted follows the cursor until a click puts it down (`clipboard.rs`).
    Paste,
    /// Aligned to Picked Level: a click on a level line in a section or an elevation pastes onto it.
    PickLevel,
    /// Rotate the selection about `centre`: the start of the angle, once clicked; with `place`, the
    /// next click moves the centre.
    Rotate {
        centre: P2,
        start: Option<P2>,
        place: bool,
    },
    /// Rotate Project North: the whole model about `centre` (the Project Base Point at first), as Rotate turns a
    /// selection, and every location's angle back by as much, so nothing moves in the world.
    RotateNorth {
        centre: P2,
        start: Option<P2>,
        place: bool,
    },
    /// Specify Coordinates at a Point: the point the shared coordinates typed in the Location window are at, picked in the
    /// view (snapped) while the window steps aside.
    SpecifyPoint,
    /// The rectangle an export is cut to, drawn in the view while the Export dialog steps aside: its first corner, once
    /// clicked, in the view's own coordinates.
    ExportRegion(Option<P2>),
    /// Acquire Coordinates: the link or CAD drawing clicked gives the project its shared coordinates.
    Acquire,
    /// Scale the selection's annotation, CAD drawings, images and PDFs: how (`scale.rs`), then the point that stays or two
    /// points and the length between them.
    Scale(scale::Step),
    /// Array the selection: how (`array.rs`), then the clicks its layout takes.
    Array(array::Step),
    /// Mirror the selection across a line picked, or with `draw`, a line drawn from `start`.
    Mirror {
        draw: bool,
        start: Option<P2>,
    },
    /// Line an element up with a reference line, once picked.
    Align(Option<(P2, P2)>),
    /// Trim or extend two walls to a corner: the first wall, and where it was picked.
    Trim(Option<(Id, P2)>),
    /// Trim/Extend Single or Multiple Elements: the boundary, once picked; then each line clicked goes to it (with `many`,
    /// until Esc; else one, and the boundary is picked again).
    TrimTo {
        boundary: Option<Id>,
        many: bool,
    },
    /// Add Vertex, or with `delete` Delete Vertex: on each line clicked, where it was clicked.
    Vertex {
        delete: bool,
    },
    /// Split the wall picked.
    Split,
    /// Pick the element to cut or uncut, then the component whose voids cut it.
    CutGeometry {
        uncut: bool,
        target: Option<Id>,
    },
    /// Pick two elements to join, switch join order, or unjoin.
    JoinGeometry {
        mode: JoinMode,
        first: Option<Id>,
    },
    /// Copy (or move) the wall picked to the cursor's side, by the Options Bar's distance.
    Offset,
    /// Take the element picked down in the phase of the view on screen, or, if it comes down in it already, back up.
    Demolish,
    /// Draw the edge clicked in the Options Bar's line style, in this view only, as Revit's Linework does.
    Linework,
    /// Place Detail Group: the Options Bar's group type where clicked.
    DetailGroup,
    /// Place Model Group: the Options Bar's model group type where clicked, on the view's level.
    ModelGroup,
    /// Repeating Detail: the Options Bar's group along a line, its start once clicked.
    RepeatingDetail(Option<P2>),
    /// Lay the material in the Options Bar over the face clicked in the 3D view, as Revit's Paint does.
    Paint,
    /// Take the paint off the face clicked in the 3D view.
    Unpaint,
    /// An aligned or linear dimension, laid as its mode says: the references and points picked so far. A click away from
    /// any places it.
    Dimension(DimMode, Vec<Reference>),
    /// An angular dimension: the lines picked so far, two that meet; then a click where its arc goes.
    Angular(Vec<Reference>),
    /// A radial, diameter or arc length dimension: what round was picked (an arc length's, then two points on its arc, if
    /// it measures part of it), then a click toward where it goes.
    Round(DimKind, Vec<Reference>),
    /// A text note where clicked, saying what the Options Bar says.
    Text,
    /// A table where clicked on a sheet, its cells then edited in its dialog.
    Table,
    /// A legend of a category's types where clicked on a sheet.
    Legend,
    /// A Graphic Legend of door or window types where clicked in a drafting view.
    GraphicLegend,
    /// A numbered note block where clicked on a sheet.
    NoteBlock,
    /// A spot elevation where clicked.
    Spot,
    /// A spot slope where clicked: how steeply the floor's or roof's top falls there.
    SpotSlope,
    /// A spot coordinate: the point it reads, once clicked; the next click ends its leader.
    SpotCoordinate(Option<P2>),
    NorthArrow,
    /// A ruler laid between two points: the first, once clicked.
    Measure(Option<P2>),
    /// Site > Label Contours: a line across the toposolid's contours, its start once clicked; each crossing gets its
    /// elevation.
    LabelContours(Id, Option<P2>),
    /// Site > Surface Tools > Ground Height: the ground's height, slope and aspect read under the cursor.
    GroundHeight,
    /// Site > Surface Tools > Interpolate Point: on the toposolid, the two points of known height clicked so far; the
    /// third click places a point on the line through them.
    InterpolatePoint(Id, Vec<P2>),
    /// Site > Surface Tools > Grade Between Points: on the toposolid, the grade's start once clicked.
    Grade(Id, Option<P2>),
    /// Site > Excavate: on the toposolid, the elements picked so far to dig it; Finish Picking opens the Excavate box.
    Excavate(Id, Vec<Id>),
    /// Site > Curb > Add to Edges, or Remove from Edges when true: each click on an edge of a hardscape, a floor or a
    /// toposolid stands a curb along it, or takes its curb away.
    CurbEdges(bool),
    /// Site > Analysis Legend: the click that places a legend of the view's analysis colours.
    AnalysisLegend,
    /// The legend of a view's irrigation colours, placed at a click.
    IrrigationLegend,
    /// Tag the door or window clicked.
    Tag,
    /// Tag the material of the layer clicked, or of the face an elevation sees.
    MaterialTag,
    /// Number what is under the pointer, or a place, with one of the project's keynotes.
    Keynote,
    /// A framing callout (Revit's beam system span tag) across a framed floor's, roof's or wall's members: the host
    /// and the line's first point, once clicked. A second click on the same spot lays it across the field.
    FramingCallout(Option<(Id, P2)>),
    /// Tag the framing member clicked, of a framed floor, roof or wall (Revit's structural framing tag).
    FramingTag,
    /// A section: its start, once clicked.
    Section(Option<P2>),
    /// A detail view's fragment: its first corner, once clicked, on a plan, a section or an elevation.
    DetailView(Option<P2>),
    /// An elevation, looking at the side of the building clicked beside.
    Elevation,
    /// A camera: the point its eye stands at, once clicked; then its target. The eye and target heights
    /// are the Options Bar's over the plan's level (Revit's Camera tool).
    Camera(Option<P2>),
    /// A column where clicked.
    Column,
    /// A run (a beam, a pipe, a conduit…, by category, as `beam` and `pipe` name them): its first point, once clicked.
    Run(&'static str, Option<P2>),
    /// Connect Into: the component whose connector is joined into the run clicked next.
    ConnectInto(Id),
    /// A framing member placed by two clicks in a plan (`framing_ui`): its section, where it belongs, and the start once
    /// clicked.
    Member(crate::framing_ui::MemberPlacement),
    /// A roof truss from bearing to bearing, by two clicks in a plan (`truss_ui`): its start, once clicked.
    Truss(Option<P2>),
    /// A row of them: the ends of the first, before the click that says how far the last is.
    TrussRun([P2; 2]),
    /// A structural column or an isolated footing (`structuralcolumn`, `footing`) where clicked.
    Stand(&'static str),
    /// A family's type where clicked: the one picked, turned by Space.
    Component,
    /// A fixture or a device of one tab's kinds (`mep::FIXTURES`, by key) where clicked: the family picked among the
    /// families of those kinds, turned by Space.
    Fixture(&'static str),
    /// A stair: the points clicked, its start and where its first run ends; the next click, which
    /// way its next run turns from the landing.
    Stair(Vec<P2>),
    /// A ramp, clicked as a stair is.
    Ramp(Vec<P2>),
    /// A railing's path, as clicked so far; with none, a click on a stair or a ramp puts one down
    /// each side.
    Railing(Vec<P2>),
    /// A roof by footprint: Boundary Line at once, its outline drawn from nothing, on the level above the plan's.
    Roof,
    /// A roof by extrusion, on the level above: its line's start and end, as clicked; the next
    /// click, how far across it's swept.
    ExtrusionRoof(Vec<P2>),
    /// A dormer where a roof's slope is clicked.
    Dormer,
    /// The edge clicked of a roof's footprint (in a roof's sketch, the line clicked) raises a slope, or raises none: a gable's end
    /// where two slopes meet it, a shed's high edge where one runs along it.
    RoofEdge {
        slopes: bool,
    },
    /// Edit Slopes: the selected ceiling's boundary edge clicked slopes; the edge picked, whose slope the Options Bar shows.
    CeilingSlopes(Option<usize>),
    /// Dormer Cut: the main roof, the dormer's roof, then each side of the hole (`dormercut.rs`).
    DormerCut,
    /// Align Material: a face of the selection, then where its picture and pattern start on it (`align_material.rs`).
    AlignMaterial,
    /// Join Roofs: the selected roof runs into the roof clicked, ending where it meets that one's top.
    JoinRoofs,
    /// Attach the selected walls' tops (or, as the Options Bar says, their bases) to the roof or
    /// floor picked.
    Attach,
    /// A floor under the walls of the plan's level.
    Floor,
    /// A ceiling in the room clicked, out to its walls' faces.
    Ceiling,
    /// A shaft opening: its first corner, once clicked.
    Shaft(Option<P2>),
    /// A mass: the corners of its footprint, as clicked so far.
    Mass(Vec<P2>),
    /// A detail line in the Options Bar's line style: its points, as clicked so far.
    DetailLine(Vec<P2>),
    /// The selected floor's slope arrow: its tail, once clicked.
    SlopeArrow(Option<P2>),
    /// Shape Editing's Modify Sub Elements: a point of the selected floor's shape, a corner, or both ends of an edge picked,
    /// to the Options Bar's elevation.
    ModifySubElements,
    /// Shape Editing's Add Point: a point on the selected floor's top at the Options Bar's elevation.
    AddPoint,
    /// Shape Editing's Add or Remove Point: a click on the top adds a point at the Site elevation, or on a point of the
    /// shape takes it away.
    AddRemovePoint,
    /// Shape Editing's Add Split Line: a crease across the selected floor's top; its first end, once clicked.
    AddSplitLine(Option<P2>),
    /// Site > Toposolid > By Points: the points clicked, each `[x, y, z]` in project coordinates, and whether Escape just
    /// took the last one back (so the next Escape cancels).
    ToposolidPoints {
        points: Vec<[f64; 3]>,
        undo: bool,
    },
    /// Sketch mode's Draw panel: the points clicked so far of the shape it draws (Line: since the last loop closed).
    SketchLine(Vec<P2>),
    /// Sketch mode's Pick Walls: a line along each wall clicked.
    SketchPick,
    /// Sketch mode's Pick Roof Edges (a soffit's): a line along each roof edge clicked, the edge under the pointer lit.
    SketchPickRoof,
    /// Fill Patterns' New Pattern > Custom: the tile's corners, the first once clicked (the lines are picked already).
    PatternCorner(Option<P2>),
}

/// Why the last command failed, shown in a box over the view.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub text: String,
    pub error: bool,
    /// Folder paths named in `text`: each occurrence is a link that opens the folder in the system file manager.
    pub folders: Vec<PathBuf>,
}

/// What Tab says of the chain it lit: the note and the app's record of it (`BimApp::chain_note`), by which the note goes
/// when the chain does. The two are fields set together, so a view that holds a part of the app borrowed can say it.
pub(crate) fn chain_said(text: String) -> (Option<String>, Status) {
    (Some(text.clone()), Status { text, error: false, folders: Vec::new() })
}

impl Status {
    /// Adds `folder` when its displayed path occurs in the message (one link per folder; text is unchanged).
    pub(crate) fn with_folder(mut self, folder: impl Into<PathBuf>) -> Self {
        let folder = folder.into();
        let shown = folder.display().to_string();
        if !shown.is_empty() && self.text.contains(&shown) && !self.folders.iter().any(|f| f == &folder) {
            self.folders.push(folder);
        }
        self
    }
}

/// A snap override typed as a shortcut, for the next point picked: Revit's SE, SM, SI, SC, SP and
/// SN (that snap alone), and SO (none).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Once {
    Only(Snap),
    Off,
}

impl Once {
    fn snaps(self) -> Snaps {
        match self {
            Self::Only(kind) => Snaps::only(kind),
            Self::Off => Snaps::off(),
        }
    }
}

/// The ribbon's tabs. `Context` is the contextual Modify tab of the tool or the selection.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tab {
    Architecture,
    Structure,
    Plumbing,
    Hvac,
    Electrical,
    Lightning,
    Data,
    Insert,
    Annotate,
    Massing,
    Site,
    Irrigation,
    Collaborate,
    View,
    Manage,
    /// The user's Python scripts: the Player, and the buttons made of them.
    PyAddins,
    Modify,
    Context,
    /// A tab a plugin declared, by its place in [`BimApp::plugin_tabs`].
    Plugin(usize),
}

/// A key for the tab, for the frame data egui keeps between frames: a plain sort in reading order.
fn tab_key(tab: Tab) -> u64 {
    match tab {
        Tab::Architecture => 0,
        Tab::Structure => 1,
        Tab::Plumbing => 2,
        Tab::Electrical => 3,
        Tab::Lightning => 4,
        Tab::Data => 5,
        Tab::Insert => 6,
        Tab::Annotate => 7,
        Tab::Massing => 8,
        Tab::View => 9,
        Tab::Manage => 10,
        Tab::Modify => 11,
        Tab::Context => 12,
        Tab::Collaborate => 13,
        Tab::PyAddins => 14,
        Tab::Site => 15,
        Tab::Hvac => 16,
        Tab::Irrigation => 17,
        Tab::Plugin(i) => 100 + i as u64,
    }
}

/// A step that would drop unsaved changes, waiting on the user.
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    Recover(bimcraft_core::autosave::Backup),
    LeaveCentral,
    /// An empty project.
    New,
    /// A new project from the template at the path (`project_templates.rs`).
    Template(PathBuf),
    Open,
    /// The sample house, as a project nobody has saved ([`bimcraft_core::sample::SAMPLE`]).
    Sample,
    /// A file the system asked to open ([`OsEvent::Open`]).
    OpenPath(PathBuf),
    Close,
    /// Close one project tab (its unsaved changes already asked about, or to ask about): its uid.
    CloseProject(u64),
    /// Close, so the installer can replace the program, and start it again updated.
    Update,
}

/// What the system asks of the app from outside its window. macOS sends a file Finder, the Dock or
/// Open With opens, and Quit from the Dock, as Apple events rather than as arguments; the front end
/// hands them over through [`BimApp::os_events`].
#[derive(Clone, Debug, PartialEq)]
pub enum OsEvent {
    Open(PathBuf),
    Quit,
}

/// The schedules: the category `schedule` takes, and the view's name.
pub(crate) const SCHEDULES: [(&str, &str); 8] = schedule::VIEWS;

/// Ribbon buttons that pick tools: icon, label, tooltip, tool.
type Tools<'a> = &'a [(Icon, &'a str, &'a str, Tool)];

/// The Modify panel's small buttons: icon, label, tooltip, the tool (none for Delete), enabled.
type Buttons<'a> = &'a [(Icon, &'a str, &'a str, Option<Tool>, bool)];

/// The desktop's own two-letter shortcuts, which [`BimApp::shortcut`] takes before the commands'
/// aliases, and what Keyboard Shortcuts (KS) calls them.
const SHORTCUTS: [(&str, &str); 71] = [
    ("3D", "3D View"),
    ("MD", "Modify"),
    ("SB", "Floor: Structural"),
    ("RF", "Reinforce"),
    ("MM", msg!("Mirror Pick Axis")),
    ("DM", msg!("Mirror Draw Axis")),
    ("AL", msg!("Align")),
    ("OF", "Offset"),
    ("DW", "Demolish"),
    ("ZF", "Zoom to Fit"),
    ("ZE", "Zoom to Fit"),
    ("ZA", "Zoom to Fit"),
    ("TL", "Thin Lines"),
    ("CS", msg!("Create Similar")),
    ("PP", "Properties"),
    ("VP", "Properties"),
    ("NP", "Project Browser"),
    ("SA", "Select All Instances"),
    ("FF", msg!("Filter Selection")),
    ("AG", msg!("Alignment Guides")),
    ("OG", msg!("Orthogonal Guides")),
    ("SE", msg!("Snap to Endpoints")),
    ("SM", msg!("Snap to Midpoints")),
    ("SI", msg!("Snap to Intersections")),
    ("SC", msg!("Snap to Centres")),
    ("SP", msg!("Snap to Perpendiculars")),
    ("SQ", msg!("Snap to Quadrants")),
    ("ST", msg!("Snap to Tangents")),
    ("SN", msg!("Snap to Nearest")),
    ("SO", msg!("Snaps Off")),
    ("SS", msg!("Turn Snap Override Off")),
    ("VV", "Visibility/Graphics"),
    ("VG", "Visibility/Graphics"),
    ("EH", "Hide Element"),
    ("VH", "Hide Category"),
    ("HH", msg!("Temporary Hide Element")),
    ("HC", msg!("Temporary Hide Category")),
    ("HI", msg!("Temporary Isolate Element")),
    ("IC", msg!("Temporary Isolate Category")),
    ("HR", msg!("Reset Temporary Hide/Isolate")),
    ("RH", "Reveal Hidden Elements"),
    ("EU", msg!("Unhide Elements")),
    ("UE", "Unhide Elements"),
    ("VU", "Unhide Category"),
    ("EO", msg!("Override Graphics by Element")),
    ("FT", "Filters"),
    ("VT", "View Templates"),
    ("PH", "Phasing"),
    ("DO", "Design Options"),
    ("WF", "Wireframe"),
    ("HL", "Hidden Line"),
    ("SD", "Shaded"),
    ("KS", "Keyboard Shortcuts"),
    // Revit has none for Manage > Location; BIMCraft's window of it.
    ("LO", msg!("Location")),
    ("AI", msg!("Assistant")),
    ("CW", msg!("Co-Work")),
    ("BX", "Section Box"),
    ("GD", "Graphic Display Options"),
    // Revit's fly has none; the 3D view's fly mode.
    ("FY", msg!("Fly Mode")),
    // Revit has no building codes, and none of these for its stairs; letters it doesn't use.
    ("BC", "Building Codes"),
    // Revit has no plant database; PD is free in both.
    ("PD", msg!("Plant Database")),
    ("CK", "Code Check"),
    ("TS", "Convert to Sketch"),
    ("SY", "Separate Storeys"),
    // Revit has no PyAddins: letters free in both, Reload as Load Scripts and Stop as eXit Script.
    ("PY", "Player"),
    ("RS", "Run Script"),
    ("LS", "Reload"),
    ("NS", "New Script"),
    ("XS", "Stop"),
    // Revit has no Classification Manager; CI is free there and here.
    ("CI", "Classification Manager"),
    // Revit has no Underlay Settings of this kind (its Underlay is a plan's range of levels); UD is free there and here.
    ("UD", "Underlay Settings"),
];

/// How far an arrow key nudges the selection on screen, in pixels, before [`nudge_step`] rounds it to a length.
const NUDGE_PX: f64 = 10.0;

/// The instance parameter that places a plan symbol's circuit label (IEC 60617's symbol set): 0 right, 1 above, 2 left, 3 below.
const LABEL_POSITION: &str = "Label Position";

/// The commands that make annotation in a plan, which `BimApp::run` puts in the ceiling plan when it is the view on screen.
const CEILING_ANNOTATION: [&str; 10] = [
    "dimension",
    "tag",
    "text",
    "spot",
    "spot_slope",
    "spot_coordinate",
    "detail_line",
    "filled_region",
    "detail_group",
    "repeating_detail",
];

/// The length an arrow key nudges by in a view of `scale` pixels a millimetre: [`NUDGE_PX`] pixels' worth, rounded down to 1, 2
/// or 5 times a power of ten, so a step reads as a round number at any zoom; a millimetre at the least.
pub(crate) fn nudge_step(scale: f64) -> f64 {
    let raw = NUDGE_PX / scale;
    if !raw.is_finite() || raw <= 1.0 {
        return 1.0;
    }
    let power = 10f64.powf(raw.log10().floor());
    let lead = raw / power;
    power
        * if lead >= 5.0 {
            5.0
        } else if lead >= 2.0 {
            2.0
        } else {
            1.0
        }
}

/// Removes the key events a shortcut took, so no other handler runs the same command. Matching is
/// on the event's logical key, its physical key and its exact modifiers.
pub(crate) fn consume_key_events(ctx: &Context, handled: &[(Key, Option<Key>, Modifiers)]) {
    if handled.is_empty() {
        return;
    }
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            !matches!(
                e,
                Event::Key { key, physical_key, pressed: true, repeat: false, modifiers, .. }
                    if handled.iter().any(|(k, p, m)| k == key && p == physical_key && m == modifiers)
            )
        })
    });
}

/// How long a letter typed without a modifier waits for the next one of its sequence (W for Wall): past it the letter is
/// forgotten, so a stray key never completes a pair much later.
pub(crate) const SEQUENCE_WAIT: f64 = 2.0;

/// The letters and digits typed this frame without Ctrl, Alt or Cmd, taken out of the frame's events, upper case: a
/// sequence is two or three of them, typed as Revit's are (`WA` for Wall), with or without Shift. They are read by their
/// physical key, so a Russian layout types the same sequences; the family document's own keys come this way. A key held
/// with Ctrl is no part of a sequence: it is the combination Keyboard Shortcuts gave it, or nothing at all.
pub(crate) fn sequence_letters(ctx: &Context) -> Vec<char> {
    ctx.input_mut(|i| {
        let events = std::mem::take(&mut i.events);
        let mut out = Vec::new();
        let mut kept = Vec::with_capacity(events.len());
        for event in events {
            match &event {
                Event::Key { key, physical_key, pressed: true, repeat: false, modifiers, .. }
                    if !modifiers.ctrl && !modifiers.alt && !modifiers.mac_cmd && !modifiers.command =>
                {
                    let name = physical_key.unwrap_or(*key).name();
                    let mut chars = name.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) if c.is_ascii_alphanumeric() => out.push(c.to_ascii_uppercase()),
                        _ => kept.push(event),
                    }
                }
                _ => kept.push(event),
            }
        }
        i.events = kept;
        out
    })
}

/// Every two-letter shortcut and what it does, as the registry's starting sequences. Tests use it
/// to check that every listed pair resolves.
#[cfg(test)]
fn shortcuts() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    for a in crate::shortcuts::registry().actions() {
        for k in &a.defaults {
            if !(k.len() == 2 && k.chars().all(|c| c.is_ascii_alphanumeric())) {
                continue;
            }
            // CL is Revit's for two different actions: the dialog lists both, and the context picks one.
            if *k != "CL" && out.iter().any(|(seen, _)| seen == k) {
                continue;
            }
            out.push((k, a.label));
        }
    }
    out
}

/// Space in the offset field `id`, which holds `text`, turning the offset to its other side in `flip`; false when it doesn't:
/// another key, another field, or a space that belongs to the length being typed (`1' 6"`, `6 1/2`), which the field
/// then gets. A second space after such a one flips, and the first is taken out of the text again.
fn space_flips(ctx: &Context, id: &str, text: &mut String, units: Units, flip: &mut bool) -> bool {
    let id = egui::Id::unique(id);
    if !ctx.memory(|m| m.has_focus(id)) {
        return false;
    }
    let whole = TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.as_sorted_char_range())
        .is_some_and(|r| !r.is_empty() && r.end.0 - r.start.0 >= text.chars().count());
    if !whole && space_typed(text, units) || !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
        return false;
    }
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(t) if t.trim().is_empty())));
    text.truncate(text.trim_end().len());
    *flip = !*flip;
    true
}

/// Whether a space typed after `text` is part of a length in feet and inches: after a foot mark in any project, and after a
/// whole number in an imperial one; not after an inch mark, a decimal or another space.
fn space_typed(text: &str, units: Units) -> bool {
    let done = text.trim().is_empty() || text.ends_with(char::is_whitespace) || text.ends_with('"');
    !done && (text.contains('\'') || units.imperial() && !text.contains('.'))
}

/// What an IFC import brought in, and the first few things it left out (the core's reasons, in
/// English).
fn import_note(file: &str, reply: &Value) -> String {
    let counts: Vec<String> = reply["elements"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(cat, n)| match n.as_u64().unwrap_or(0) {
            1 => format!("1 {}", lang::category(cat, false).to_lowercase()),
            n => format!("{n} {}", lang::category(cat, true).to_lowercase()),
        })
        .collect();
    let mut text = tf("Imported {}: {}.", &[file, &counts.join(", ")]);
    let skipped: Vec<&str> = reply["skipped"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !skipped.is_empty() {
        let more = match skipped.len().saturating_sub(3) {
            0 => String::new(),
            n => tf("; and {} more", &[&n.to_string()]),
        };
        text += &tf(" Left out: {}{}.", &[&skipped.iter().take(3).copied().collect::<Vec<_>>().join("; "), &more]);
    }
    if let Some([x, y]) = reply["moved"].as_array().map(Vec::as_slice) {
        text += &tf(" Moved {}, {} mm to bring it near the origin.", &[&x.to_string(), &y.to_string()]);
    }
    text
}

/// Elements' JSON (`element_json`) by id, and the model it was found in.
type KeptJson = (Weak<Model>, HashMap<Id, Arc<Value>>);

/// The window's state. A test's harness holds it whole, and a thread's stack is 2 MB: a member of kilobytes goes in a `Box`.
pub struct BimApp {
    pub session: Session,
    /// A scenario being run on the window (`bimcraft --bench`): it drives the window and times its frames.
    pub bench: Option<bench::Bench>,
    /// The window's own pacing of its frames where the system's vsync doesn't (Windows), on a software adapter, or to the user's
    /// limit (`pacing.rs`). None in the tests, which have no window.
    pub frames: Option<pacing::Pacer>,
    /// The user's limit on the frame rate (Settings > Performance), which the pacer follows.
    pub frame_limit: pacing::Limit,
    /// The software adapter the window draws on, where it has no graphics card (`pacing::software`): its name.
    pub software_adapter: Option<String>,
    /// What the user asked the window to be drawn on (Settings > Performance > Drawing), for the next start.
    pub draw_on: software::Drawing,
    /// Why this window is drawn on the processor (`software`), where it is.
    pub drawn_on_processor: Option<String>,
    /// The system's requests since the last frame, read once a frame. None where it sends none.
    pub os_events: Option<Box<dyn FnMut() -> Vec<OsEvent>>>,
    /// The window draws its own title bar (`titlebar.rs`): the desktop's `main` says so where the system lets it (Windows and
    /// Linux), unless `system_title_bar`, the user's ask for the system's (Settings > User Interface, kept in `settings.json`).
    pub own_title_bar: bool,
    pub system_title_bar: bool,
    /// Manage > Classification Manager, while it's open.
    classification: Option<classification::ClassificationManager>,
    /// The active view, which takes the tools: a tab of `views`, or one of `floating`.
    pub sheet: Sheet,
    /// The sheet that view is edited on, when it was gone into there rather than opened in a tab of its own (`onsheet.rs`).
    through: Option<onsheet::Through>,
    surround: onsheet::Surround,
    pub tool: Tool,
    /// The selected elements, in the order they were picked.
    pub selection: Vec<Id>,
    pub status: Status,
    /// What Tab said of the chain it lit, while `status` still says it: a note that goes when the chain does.
    chain_note: Option<String>,
    /// How long the message in `status` has been shown: one that isn't told to stay leaves by itself.
    note_clock: status::NoteClock,
    /// The interface's language: English unless told otherwise (the app asks the environment).
    pub lang: Lang,
    /// Where a font with Chinese glyphs comes from, when the window is put in Chinese.
    font_finder: lang::FontFinder,
    /// The views docked as tabs, and the one of them the views' area shows: the active view, unless that floats.
    views: Vec<Sheet>,
    front: Sheet,
    /// Views floating in windows of their own.
    floating: Vec<dock::FloatView>,
    /// Keys typed in a window of the app's own (a floating view) that nothing there took: the main window's next frame takes
    /// them as its own (`raw_input_hook`).
    forwarded: Vec<Event>,
    /// How the views' area is laid out: the tabbed view, columns and rows, or a tile of equal cells.
    arrange: dock::Arrange,
    /// The whole area the views take this frame, between the palettes and under their tab bar.
    views_rect: Rect,
    /// The views' area as this frame lays it out: the windows off the tab bar, and the pane the tabs show.
    placements: Vec<(Sheet, Rect)>,
    tab_pane: Rect,
    /// A view other than the active one is being drawn: it takes no clicks.
    passive: bool,
    /// A pick made on a schedule row, applied after every view has drawn, so one frame shows one selection.
    pending_pick: Option<(Vec<Id>, Modifiers)>,
    /// How each schedule on screen is scrolled, zoomed and picked (`schedgrid.rs`).
    schedule_views: HashMap<Sheet, schedgrid::View>,
    /// The project's pictures on the graphics card, one texture each for every view, sheet and cell that shows it.
    pub(crate) pictures: pictures::Pictures,
    /// What reads the system clipboard's picture.
    pub(crate) clipboard_picture: fn() -> Option<Arc<egui::ColorImage>>,
    /// Each schedule row drawn this frame: its rectangle on screen and the elements it lists, so a click in a passive
    /// view can both make it active and pick the row.
    schedule_rows: Vec<(Sheet, Rect, Vec<Id>)>,
    /// Where the palettes are, and what is being dragged.
    docking: dock::Docking,
    ac: archicad::Workspace,
    dragging: Option<dock::Drag>,
    /// What a drag may land on, as drawn this frame: each stack's title (the palette it shows, and whether it floats),
    /// the views' tab bar and its tabs, and the docked view's drawing, along whose edges palettes dock; and the pointer, last
    /// seen.
    drop_headers: Vec<(dock::Palette, Rect, bool)>,
    tab_bar: Rect,
    /// How far down the view the tabs reach where they float over it (else the view's top): what floats over the view
    /// (the Options Bar) and what docks along it start below.
    tabs_foot: f32,
    /// The top of a family view's view-control bar, as it was last drawn.
    family_bar_top: f32,
    /// How far up from the family view's foot its view-control bar reaches, as it was last drawn: one row of it at first,
    /// more where it wraps. The view is drawn above it.
    family_bar_cover: f32,
    tab_rects: Vec<(Sheet, Rect)>,
    work: Rect,
    pointer: Pos2,
    /// Where a floating window's title was taken from, from its corner.
    grab: egui::Vec2,
    /// The ribbon folded to its tabs (a tab's name double-clicked), and its tools shown under them for now (one clicked
    /// while folded); where its tabs end.
    ribbon_min: bool,
    ribbon_peek: bool,
    /// How far the ribbon's tab row is scrolled right when its tabs do not fit, in points: ephemeral window state, never saved.
    ribbon_scroll: f32,
    /// What High Contrast Point Clouds fills a view's scans with: the user's (Settings > Graphics), crimson at first.
    scan_contrast: [u8; 3],
    /// What the caches of scans' indexes may take, MB (none: a share of what's free), and how many of their points the 3D view
    /// draws (none: as many as the card or the processor draws well). Settings > Graphics.
    pub(crate) scan_memory_mb: Option<u32>,
    pub(crate) scan_points: Option<u32>,
    background_grid_dialog: Option<background_grid::GridDialog>,
    /// Stair Display, on a plan or a view template, while it's open.
    stair_dialog: Option<stairdisplay::StairDialog>,
    /// Tag as You Draw, on a plan or a view template, while it's open.
    tag_drawn_dialog: Option<tagdrawn::TagDrawnDialog>,
    /// The underlay of the view on screen, made and kept on the card (`underlay.rs`).
    pub(crate) underlay: underlay::Layer,
    /// Underlay Settings, open for this view.
    pub(crate) underlay_dialog: Option<Id>,
    /// Underlay Settings' Move or Rotate, picking in the view.
    pub(crate) underlay_edit: Option<underlay::Edit>,
    /// A colour being picked in Underlay Settings, set once the hand lets go.
    pub(crate) underlay_color: Option<[u8; 3]>,
    /// What Underlay Settings' last change was refused for.
    pub(crate) underlay_error: Option<String>,
    /// Global grid snapping preference, independent of view graphics and templates.
    grid_snapping: bool,
    /// How guides and the live drawing's aids are drawn (Manage > Snaps): the refined look, or the classic one to compare it with.
    guide_style: style::GuideStyle,
    /// Whether Save and Save As write the project zipped (File > Settings > Files, the File menu): off, plain JSON.
    pub(crate) compressed_save: bool,
    /// The parameters Properties lists first for each category, the user's; whether they are being ticked; and the pass over
    /// Properties being drawn: which rows, of which category, and whether the favorites have their heading yet.
    pub(crate) favorite_parameters: favorite_parameters::Favorites,
    pub(crate) picking_favorites: bool,
    pub(crate) rows_drawn: favorite_parameters::Rows,
    pub(crate) rows_category: String,
    pub(crate) favorites_headed: bool,
    /// Whether the 3D view's section box shows what it cuts filled (Settings > Performance): off, its faces are left hollow,
    /// which spares cutting the model each time the box moves.
    pub(crate) cut_fills_3d: bool,
    /// The view house's colours (House Colors, kept in Settings), and whether House Colors is open.
    pub(crate) house_colours: crate::view_house::Colours,
    pub(crate) house_colours_open: bool,
    /// Which gizmo the project's 3D views and the families' show in their corner, the view house or the triad.
    pub(crate) gizmos: crate::view_house::Gizmos,
    /// Colorized tabs: the switch and up-to-ten colours assigned in open order to the projects' and families' tabs, and whether
    /// their dialog is open (the View tab's button). The user's, kept in the settings file.
    pub(crate) tab_colors: tabcolors::TabColors,
    pub(crate) tab_colors_open: bool,
    /// Select Elements by Face, in a family document's plans and elevations (`editor/selection.rs`): on, a
    /// face selects what it is of; off, only an edge does. The user's, kept in the settings file.
    pub(crate) select_by_face: bool,
    /// Drag Elements on Selection, beside it: on, a drag from the face of a form or a nested instance that isn't
    /// selected is that element's and selects it, where a face selects; off (at first), that face is a selection box's to
    /// begin in. The user's, kept in the settings file.
    pub(crate) drag_on_selection: bool,
    /// Where a selected wall's temporary dimensions open: on the faces or centre lines their grips were last put on, in any
    /// project. The user's, kept in the settings file.
    pub(crate) wall_witnesses: bimcraft_core::placing::Habit,
    /// The key held with the primary button to orbit a 3D view (Settings > Graphics), for a hand with no middle button.
    pub(crate) orbit_modifier: crate::orbit::OrbitModifier,
    /// What two fingers on a trackpad do over a view (Settings > Mouse and Trackpad).
    pub(crate) two_fingers: scrolling::TwoFingers,
    /// What a double click on an element edits (Settings > Mouse and Trackpad).
    pub(crate) double_click: double_click::Edits,
    /// Let clicks and selection boxes include pinned elements in a family.
    pub(crate) select_pinned: bool,
    /// The origin marker on a plan, and the view's name in its corner (File > Settings): working aids, drawn on the screen and
    /// never in a drawing that is printed or exported.
    show_origin: bool,
    show_view_name: bool,
    /// The tool in hand drawn as a small symbol beside the pointer over a view (File > Settings; `cursor.rs`), and what the
    /// pointer showed this frame.
    tool_symbol: bool,
    show_animated_splash: bool,
    splash_started: Option<welcome::Splash>,
    pointer_shown: Option<cursor::Shown>,
    /// The crosshair's and the knife's pictures, drawn once for each screen scale.
    pointer_pictures: cursor::image::Pictures,
    /// Show units in values (File > Settings > Units): a dimensional value reads `12.34 m²` rather than `12.34`. The user's,
    /// kept in the settings file and never in the project.
    pub(crate) show_units: bool,
    ribbon_bottom: Pos2,
    /// The Compact layout (File > Settings): the bars and palettes flush to the edges, not floating cards.
    compact: bool,
    /// Whether this desktop shows a see-through window (`own_window::paints_round`, set by `main`): a dialog's window is then
    /// one in the Floating layout, its ground painted round.
    pub round_windows: bool,
    /// Which interface the window wears (File > Settings): BIMCraft's own, or Rev.
    profile: style::Profile,
    /// A preset's colours when dark, and the user's accent (Settings > User Interface > Theme).
    scheme: style::Scheme,
    accent: Option<[u8; 3]>,
    /// The user's own panel, canvas and text colours over any scheme (the same page).
    panel_colour: Option<[u8; 3]>,
    canvas_colour: Option<[u8; 3]>,
    text_colour: Option<[u8; 3]>,
    /// The category the Properties palette's filter narrows a selection of several to, and the selection it was picked for: a new
    /// selection drops it (`BimApp::palette_ids`).
    palette_filter: Option<(&'static str, Vec<Id>)>,
    /// What `element_json` says of the elements the palette has shown, of the model it was found in (`BimApp::elements_json`):
    /// the palette reads it every frame, and a component's room costs its level's room boundaries.
    palette_json: RefCell<Option<KeptJson>>,
    /// File > Settings, while open, at its page; the settings file, when the app was given one, and what it holds; the
    /// theme it asks for, put in force on the next frame.
    settings_page: Option<settings::Page>,
    /// Find (Ctrl+K), while it's open: what is typed in it.
    find: Option<String>,
    /// The discipline the window is laid out for, the tools and panels the user took out, whether Edit Tools is on, and the kept presets
    /// (`presets.rs`); with what Settings' preset name field holds and why the last save was refused.
    discipline: presets::Discipline,
    /// The tabs taken out of the window, by name: the discipline's others, and the user's own (Edit Tools).
    tabs_hidden: BTreeSet<String>,
    tools_hidden: BTreeSet<String>,
    /// The ribbon panels the user took out (`tab:<tab>/<panel>`): their tools stay in Find and in Edit Tools.
    panels_hidden: BTreeSet<String>,
    /// The panel keys the window has drawn, which the preset editor lists under their tabs.
    panel_keys: BTreeSet<String>,
    editing_tools: bool,
    presets: Vec<presets::Preset>,
    /// The preset last applied, which the title bar's chip names and marks: none until one is used.
    active_preset: Option<String>,
    /// The preset being edited, if its dialog is open: its draft is not the window until the preset is used.
    preset_editor: Option<presets::PresetEditor>,
    preset_name: String,
    preset_note: Option<String>,
    /// The welcome a newcomer steps through, while it is open.
    pub(crate) welcome: Option<welcome::Welcome>,
    settings_path: Option<PathBuf>,
    settings_kept: Option<settings::Settings>,
    /// The window's size, kept and brought within its screen (`window.rs`).
    window: window::Tracker,
    theme_wanted: Option<egui::ThemePreference>,
    /// Keep drawing backgrounds light even when the interface is dark.
    light_canvas: bool,
    /// Sheets drawn dark where the canvas is dark: on screen only (`style::sheets_dark`).
    dark_sheets: bool,
    /// Edit Railing's cut across shown in Detail, its plain stretch left out: kept in the settings.
    railing_section_detail: bool,
    tab: Tab,
    /// Where the ribbon goes back to when the contextual tab goes.
    back: Tab,
    /// The type each placing tool uses, by category; the core's default when missing.
    types: BTreeMap<&'static str, String>,
    /// The family a door or window type picked belongs to (none: one of the project's own); by category.
    opening_families: BTreeMap<&'static str, String>,
    /// The Wall tool's top: `None` as the core does it (up to the next level up), `Some(None)`
    /// unconnected at `wall_height`, `Some(Some(level))` up to that level.
    wall_top: Option<Option<Id>>,
    wall_height: String,
    /// The Column tool's top, as `wall_top` and `wall_height` are the Wall tool's.
    column_top: Option<Option<Id>>,
    column_height: String,
    /// The Floor tool makes structural floors; the Beam tool's justification and height over the level; the footing tools'
    /// thickness and the height of their tops.
    floor_structural: bool,
    /// Pick Walls' Options Bar: whether a boundary line goes on a wall's core face (else its finish) and how far out
    /// from the face it lies, in the project's units. They last while the sketch is open.
    pub(crate) pick_core: bool,
    /// Which of a wall's lines a dimension takes when the wall is picked anywhere over it: the Dimension tools' Prefer.
    pub(crate) dim_prefer: bimcraft_core::dims::Prefer,
    pub(crate) pick_offset: String,
    /// Pick Walls' line on the other side of its wall, as Space flips it: its face mirrored across the wall.
    pub(crate) pick_flip: bool,
    /// A soffit's Pick Walls and Pick Roof Edges: the Options Bar's Lock, whether a picked line comes in locked (Revit's default).
    pub(crate) pick_lock: bool,
    /// Define Slope, of a roof footprint's Pick Walls: whether the lines picked next slope the roof.
    pub(crate) pick_slope: bool,
    /// Walls' Outline: the line of the walls the contour follows (their centre line, their interior or their exterior
    /// face), which component of a wall that face is (its finish or its core) and how far out from it the line lies.
    pub(crate) outline_side: crate::sketch::OutlineSide,
    pub(crate) outline_core: bool,
    pub(crate) outline_offset: String,
    /// A centre-line outline offset to the outside of the loop, as Space turns it; by default it goes inside.
    pub(crate) outline_flip: bool,
    /// Walls' Outline asked for and its Options Bar open: the contour is made when DRAW is pressed there.
    pub(crate) outline_pending: bool,
    /// The walls picked for Walls' Outline: DRAW follows these alone, and with none it follows every wall of the level.
    pub(crate) outline_walls: BTreeSet<Id>,
    /// The sketch Line chain's first and last line indices while Offset draws it: corners are trimmed to meet.
    pub(crate) sketch_line_chain: Option<(usize, usize)>,
    run_justify: Justify,
    beam_offset: String,
    /// How many trusses side by side the Truss tool's next one is, as typed.
    pub(crate) truss_plies: String,
    /// How the Truss tool lays them, and how far apart, as typed (empty, the usual).
    pub(crate) truss_lay: truss_ui::Lay,
    pub(crate) truss_spacing: String,
    /// The truss of a run the pointer was over when the right-click menu opened on a plan, by its run and its number.
    pub(crate) truss_here: Option<(Id, u32)>,
    /// The Options Bar's justification and offset of the run tools not on screen, by category, and whose are.
    run_kept: BTreeMap<&'static str, (Justify, String)>,
    run_loaded: &'static str,
    footing_thickness: String,
    footing_top: String,
    /// The Stair tool's width; the Roof tool's slope, overhang and gable ends; the Roof by
    /// Extrusion tool's profile, a shed's rather than a gable's; the Dormer tool's width and height,
    /// and whether its front has a window.
    stair_width: String,
    /// The Stair tool's winders: how many treads a turn is made of, none for a landing.
    stair_winders: u32,
    /// How the Stair tool draws: along a line, straight or in arcs; a spiral about a centre; or riser by riser.
    stair_shape: StairShape,
    /// Whether the segment the Stair tool draws next is a landing, not a flight of steps.
    stair_landing: bool,
    /// What each segment drawn so far is: a landing, an arc, and how wide it was asked to be.
    stair_kinds: Vec<(bool, bool, Option<f64>)>,
    /// The Stair tool's top (none: the level above), its height when unconnected, and whether it stands on every level on
    /// the way.
    stair_top: Option<Option<Id>>,
    stair_height: String,
    stair_multistorey: bool,
    /// Whether the Stair tool keeps one tread depth the whole stair through (on as it starts), or lets each flight's
    /// treads stretch to end where it is drawn.
    pub(crate) stair_lock_going: bool,
    /// Whether the Stair tool draws a stair from its top down: the first click is where it arrives.
    pub(crate) stair_from_top: bool,
    /// The Stair tool's riser height and tread depth as typed: empty, the type's rules or the building code's.
    pub(crate) stair_riser: String,
    pub(crate) stair_tread: String,
    /// The nearest stair inside the rules to the one being drawn, while it is outside them: its riser, tread and width,
    /// which Tab takes.
    pub(crate) stair_offer: std::cell::Cell<Option<(f64, f64, f64)>>,
    /// Which way the Stair tool's spiral winds.
    stair_clockwise: bool,
    /// The Stair tool's location line, the line of the stair the clicks are on, and how far the stair stands from it.
    stair_line: bimcraft_core::model::StairLine,
    stair_offset: String,
    roof_slope: String,
    /// The scale being typed in the view control bar's Scale menu.
    scale_text: String,
    roof_overhang: String,
    roof_gable: bool,
    roof_shed: bool,
    dormer_width: String,
    dormer_height: String,
    dormer_window: bool,
    /// Dormer Cut's picks and Options Bar (`dormercut.rs`).
    dormer_cut: dormercut::DormerCutting,
    aligning: align_material::AligningMaterial,
    /// Stairs and ramps made with a railing down each side; the Ramp tool's top, width and slope.
    railings: bool,
    /// The Railing tool's types down a side along a wall and up the middle of a wide stair, where they aren't the one picked.
    railing_wall: Option<String>,
    railing_middle: Option<String>,
    ramp_top: Option<Option<Id>>,
    ramp_height: String,
    ramp_width: String,
    ramp_slope: String,
    /// How the Ramp tool draws: along straight stretches or arcs, or round a centre; whether the next stretch is a landing;
    /// what each stretch clicked was (a landing, an arc, its slope); and which way a circular one winds.
    ramp_shape: RampShape,
    ramp_landing: bool,
    ramp_kinds: Vec<(bool, bool, f64)>,
    ramp_clockwise: bool,
    /// The line the Ramp tool draws along (its left edge, its middle or its right edge), and the unit its slope is typed in.
    pub(crate) ramp_line: bimcraft_core::model::StairLine,
    pub(crate) slope_unit: SlopeUnit,
    /// How the Ceiling tool's ceilings are; the Slope Arrow's slope; the Shaft tool's top.
    ceiling_height: String,
    /// A soffit's Height Offset From Level, as typed in its Options Bar while its boundary is sketched.
    soffit_offset: String,
    /// Whether that height was typed in this sketch, which then keeps it; else the first eave picked sets it, its
    /// type's thickness under the eave, whose underside over the level is kept here whole, as the Options Bar rounds.
    soffit_typed: bool,
    soffit_eave: Option<f64>,
    floor_slope: String,
    /// Edit Slopes' Options Bar.
    ceiling_slopes: ceilingslopes::Fields,
    /// Add Point's elevation: above the floor's top as it would be without its shape, or with `shape_absolute`, above its
    /// level; empty, the top's height where it's clicked.
    shape_z: String,
    /// What the Options Bar's elevations count from.
    pub(crate) shape_base: crate::shape::Base,
    /// Add Point's mode, as Revit's: along the surface as it is, `shape_offset` over it; else Absolute, at `shape_z` above
    /// the floor's level.
    pub(crate) shape_along: bool,
    pub(crate) shape_offset: String,
    /// The selected floor's shape point a drag under Modify Sub Elements holds, where it was.
    shape_grip: Option<P2>,
    /// The selected floor as a grip's drag would leave it, plan or 3D, while it's dragged: its creases drawn over it.
    pub(crate) shape_preview: Option<bimcraft_core::model::Floor>,
    /// What edit mode has worked out of the shape it shows.
    pub(crate) shape_cache: shape::ShapeCache,
    /// What Modify Sub Elements has selected of the shaped floor's shape.
    pub(crate) shape_picked: Vec<crate::shape::Sub>,
    /// A shape point's height label clicked into a field: the point, and what's typed.
    pub(crate) shape_label_edit: Option<(P2, String)>,
    /// Where the plan drew the shape's height labels, last frame: a click there is the label's, not the tool's.
    pub(crate) shape_label_rects: Vec<egui::Rect>,
    shaft_top: Option<Option<Id>>,
    shaft_height: String,
    /// The Mass tool's top, as the Shaft tool's.
    mass_top: Option<Option<Id>>,
    mass_height: String,
    /// The Camera tool's eye and target heights over the plan's level, and its lens, as typed.
    camera_eye_height: String,
    camera_target_height: String,
    camera_lens: String,
    /// Each click ends a wall and starts the next; off, two clicks make one wall.
    chain: bool,
    /// The line the Wall tool's walls stand on.
    wall_location: Location,
    /// Attach Top/Base attaches bases.
    attach_base: bool,
    /// Thin Lines: every line one pixel wide.
    thin: bool,
    /// Move and Copy keep to horizontal and vertical.
    constrain: bool,
    /// Copy places copy after copy from the same base point.
    multiple: bool,
    /// The Options Bar's Rotate angle, Copy for Rotate and for Mirror, and Offset distance and Copy.
    angle: String,
    rotate_copy: bool,
    mirror_copy: bool,
    offset: String,
    offset_copy: bool,
    /// Tags placed with a leader.
    tag_leader: bool,
    /// How the Tag tool's tags lie: Horizontal, Vertical or Model (Revit's Orientation).
    tag_orientation: Option<bimcraft_core::model::TagOrientation>,
    /// The field the Tag tool's tags show; blank for the category's usual one.
    tag_label: String,
    /// What the Text tool writes.
    note_text: String,
    /// Notes written with a leader: the Text tool's first click is the point it reaches, kept here with its view.
    pub(crate) note_leader: bool,
    /// How that leader runs: straight, in two segments or curved.
    pub(crate) note_leader_kind: LeaderKind,
    pub(crate) note_arrow: Option<(Id, P2)>,
    /// The note being written on the canvas.
    note_edit: Option<notes::NoteEdit>,
    /// The grip of the selected note's frame or leader being dragged.
    pub(crate) note_grip: Option<notes::Handle>,
    /// Where the selected note's grips were last painted.
    pub(crate) note_grips_at: Vec<(notes::Handle, Pos2)>,
    /// How a note being written reads the system clipboard: its text, or its HTML ([`notes::system_clipboard`]).
    pub(crate) note_clipboard: fn(bool) -> Option<String>,
    /// The notes laid out last, as they were and in their types (`BimApp::note_laid`).
    pub(crate) note_layouts: Vec<(bimcraft_core::model::Note, bimcraft_core::text::TextType, Arc<bimcraft_core::text::Layout>)>,
    /// The project with a run's note as it is being written (`BimApp::note_written`): the project and the note it was made of.
    note_model: Option<(Arc<Model>, bimcraft_core::model::Note, Arc<Model>)>,
    /// The next Text click continues an existing note or adds a leader to it.
    pub(crate) note_action: Option<notes::Placement>,
    /// A table, legend or note block open in its editor.
    table_edit: Option<table_edit::TableEditor>,
    /// The element Override Instance Layers was chosen on, until its dialog opens (`instance_layers_window`).
    instance_layers_asked: Option<Id>,
    /// Instance Ceiling Layers, while it's open.
    ceiling_composition_dialog: Option<properties::CeilingCompositionDialog>,
    /// Instance Floor Composition, while it's open.
    floor_composition_dialog: Option<properties::FloorCompositionDialog>,
    /// Instance Wall Composition, while it's open.
    wall_composition_dialog: Option<properties::WallCompositionDialog>,
    /// Instance Beam or Column Composition, while it's open.
    member_composition_dialog: Option<properties::MemberCompositionDialog>,
    /// Text Type Properties, while it's open.
    text_type_dialog: Option<notes::TextTypeDialog>,
    /// Viewport Type Properties, while it's open.
    viewport_type_dialog: Option<viewporttype::ViewportTypeDialog>,
    /// Manage > Annotation Settings > Text Types, while it's open.
    text_types_dialog: Option<texttypes::TextTypesDialog>,
    dimension_type_dialog: Option<dimtypes::DimensionTypeDialog>,
    /// Spot Coordinate Type Properties, while it's open.
    spot_type_dialog: Option<spots::SpotTypeDialog>,
    /// Spot Elevation Type Properties, while it's open.
    spot_elevation_type_dialog: Option<leveltypes::SpotElevationTypeDialog>,
    /// Level Type Properties, while it's open.
    level_type_dialog: Option<leveltypes::LevelTypeDialog>,
    /// Tag Type Properties, while it is open.
    tag_type_dialog: Option<tagtypes::TagTypeDialog>,
    /// Tag All, while it asks what to tag.
    tag_all_dialog: Option<tagtypes::TagAllDialog>,
    /// Keynote, while it asks for a number.
    keynote_dialog: Option<keynote_tool::KeynoteDialog>,
    /// The number the Keynote tool gives places; none, that of what is under the pointer.
    keynote_note: Option<String>,
    /// The Keynote tool numbers the whole element, not the layer under the pointer.
    keynote_whole: bool,
    /// The clear spot of the tag the Tag tool shows, kept while the tag and the model are the same.
    tag_spot: RefCell<Option<tagtypes::KeptSpot>>,
    /// Section Type Properties, while it's open.
    section_type_dialog: Option<sectiontypes::SectionTypeDialog>,
    /// Elevation Type Properties, while it's open.
    elevation_type_dialog: Option<sectiontypes::ElevationTypeDialog>,
    /// The spot coordinate whose leader's end is being dragged.
    spot_grip: Option<Id>,
    /// The selected tag's leader's grip being dragged.
    tag_grip: Option<(Id, tagleader::Part)>,
    /// The selected image's corner being dragged: the image, and which corner.
    pub(crate) image_grip: Option<(Id, image_grips::Grip)>,
    /// The selected scope box's grip being dragged (`scope_box.rs`).
    pub(crate) scope_box_grip: Option<(Id, crate::scope_box::Grip)>,
    /// The selected revision region's footprint grip being dragged in a plan.
    revision_cloud_grip: Option<revision_cloud_grips::Drag>,
    /// The array whose spacing grip is being dragged (`array.rs`).
    pub(crate) array_grip: Option<Id>,
    /// Insert > PDF's page picker, while a PDF of several pages waits for its page.
    pub(crate) pdf_page_box: Option<mesh::PdfPageBox>,
    curtain_editor: Option<curtain::CurtainEditor>,
    /// Edit Railing: a railing type's rails, posts, balusters and panel.
    railing_editor: Option<Box<railingtype::RailingEditor>>,
    /// Edit Hosts: the railing whose hosts are being picked, and whether a click adds one or takes one out.
    railing_hosts: Option<railingtype::HostEdit>,
    /// The one part of the selected railing Tab has gone to: what Properties and Delete then act on.
    railing_part: Option<(Id, bimcraft_core::model::PartAt)>,
    /// The landings the railing in Properties crosses (`railingtype.rs`).
    railing_landings: Option<railingtype::Landings>,
    /// The selected railing a right click was on and where in plan, a post offered there.
    railing_post_at: Option<(Id, P2)>,
    /// Go To View, while Edit Profile begun in a plan asks for a view that looks at the wall.
    go_to_view: Option<profile::GoToView>,
    /// The one part of the selected curtain wall Tab has gone to: what Properties and Delete then act on.
    curtain_part: Option<(Id, bimcraft_core::curtain::Address)>,
    /// The element whose pattern Tab has picked, while it stays selected alone ([`pattern_pick`]).
    pattern_picked: Option<Id>,
    /// Of a roof, the slope whose pattern that is, by the footprint's edge it rises from.
    pattern_slope: Option<u32>,
    /// Align's Lock: what it lines up is locked there.
    align_locks: bool,
    /// A curtain panel's Type set to Openings: the cell whose Opening list is open.
    curtain_opening_pick: Option<(Id, bimcraft_core::curtain::Address)>,
    /// A curtain panel's Type set to Wall: the cell whose wall type list is open.
    curtain_wall_pick: Option<(Id, bimcraft_core::curtain::Address)>,
    /// With a mullion's whole grid picked, the other places on it.
    curtain_more: Vec<bimcraft_core::curtain::Address>,
    /// Where the Curtain Grid tool would place a line: the wall, how far, and the way.
    curtain_hover: Option<(Id, f64, bimcraft_core::curtain::GridWay)>,
    /// The part of the selected curtain wall a Tab would go to next, under the cursor.
    curtain_aim: Option<(Id, bimcraft_core::curtain::Address)>,
    /// The one framing member of the selected framed wall Tab has gone to, by its key: what Properties and Delete then act on.
    framing_member: Option<(Id, String)>,
    /// The framing member a Tab would go to next, under the cursor.
    framing_aim: Option<(Id, String)>,
    /// The column or beam side whose finish is being set in its composition dialog, and the
    /// phase it is set from: that face is lit and named in the view while the dialog stands,
    /// so which face is which is seen, not remembered.
    member_face_lit: Option<(Id, MemberSide, String)>,
    /// The stretch of a grid line Add/Remove Segments would take off or put back.
    curtain_segment_hover: Option<(Id, bimcraft_core::curtain::Address)>,
    /// The layout of the curtain wall a frame works with, kept while the model is the same.
    curtain_laid: curtain::Laid,
    /// The model the malformed curtain walls were last looked for in, those it had, and those being asked about.
    curtain_seen: Option<Arc<Model>>,
    curtain_known: std::collections::BTreeSet<Id>,
    curtain_asking: std::collections::BTreeSet<Id>,
    grid_type_dialog: Option<gridtypes::GridTypeDialog>,
    dimension_text_dialog: Option<dimtypes::DimensionTextDialog>,
    /// The line style the Detail Line tool draws in; blank for the project's Thin Lines.
    line_style: String,
    /// The Linework tool's line style: a style's name, or `<Invisible lines>` or `<By Category>` (in English).
    linework_style: String,
    /// The detail group type Place Detail Group places.
    group_type: String,
    /// The model group type Place Model Group places, and whether what it places is flexible.
    model_group_type: String,
    group_flexible: bool,
    /// Create Group's question for a selection that can't make one group: what each kind would take of it.
    group_split: Option<bimcraft_core::groups::Split>,
    /// Edit Group's Add or Remove, picking.
    group_pick: Option<groups::GroupPick>,
    /// A command refused because it would change a group from inside, while the window asks what to do with it.
    group_conflict: Option<groups::Conflict>,
    /// The Repeating Detail tool's spacing, as typed.
    repeat_spacing: String,
    /// The Detail Line tool's Chain: each click ends a line and starts the next; off, two clicks make one line.
    line_chain: bool,
    /// The shape each Draw panel draws, and the Options Bar's Sides, Radius and Offset.
    pub(crate) drawing: draw::Drawing,
    /// The project units the Options Bar's lengths were last written in.
    units: Units,
    /// A length typed while picking points: the listening dimension.
    pub(crate) typed_length: String,
    /// What each view hides or reveals for now (not the project's), and the model it is drawn from.
    temporary: HashMap<Sheet, footer::Temp>,
    shadow: Option<footer::Shadow>,
    /// Linked 3D View, while it's on: where the 3D view was before it floated beside the plan.
    linked_3d: Option<section_box::Was>,
    /// Link Model was asked for: its file dialog opens on the next frame, so a shortcut typed alone never waits on one.
    link_dialog: bool,
    /// Insert > Point Cloud was pressed: its file dialog opens this frame.
    cloud_dialog: bool,
    /// Bringing scan files in: the box, while it's open.
    pub(crate) cloud_box: Option<clouds::CloudBox>,
    /// Scan files being read on a thread of their own, for Insert > Point Cloud to place.
    pub(crate) cloud_reading: Option<clouds::CloudReading>,
    /// The scan whose index Delete Index… asks to delete, while it asks.
    pub(crate) index_delete: Option<String>,
    /// After Save As, the scans whose index the first project keeps, while the box asks whether to move or copy them.
    pub(crate) index_offer: Option<clouds::IndexOffer>,
    /// The indexes that box asked to move or copy and that wait their turn: `point_cloud_index`'s params for each.
    pub(crate) index_queue: Vec<Value>,
    /// Insert > Import CAD (false) or Link CAD (true) was pressed: its file dialog opens this frame.
    cad_dialog: Option<bool>,
    /// Bringing a CAD drawing in: the box, while it's open.
    cad_box: Option<cad::CadBox>,
    /// Link Model's box (its positioning), while it's open.
    pub(crate) link_box: Option<links::LinkBox>,
    /// A selected element's temporary dimension being typed: the element, which of its dimensions (a wall has one, a
    /// door or window two: from its wall's start, from its end), the length so far.
    dim_edit: Option<(Id, usize, String)>,
    /// The pointer is over a dimension's number, padlock, EQ or text button: the canvas leaves the click to it.
    over_dimension_control: bool,
    /// A number field was left by Esc: the key's own Esc handling must not clear the selection then.
    dim_edit_escaped: bool,
    /// Edit Dimension References, while it's on: the dimension, its references being picked, and where its line goes.
    dimension_refs_edit: Option<canvas::DimensionRefsEdit>,
    /// The dimensions the last command took a line from, or deleted with it (`dimensions_lost`), till shown or dismissed.
    dimensions_lost: Vec<dimensions_lost::Lost>,
    /// The dimension segment picked out of a chain, by Tab and a click: the dimension and which segment.
    dimension_segment: Option<(Id, usize)>,
    /// The segment Tab is stepping over now, highlighted until a click picks it.
    dimension_segment_hover: Option<(Id, usize)>,
    /// The reference of an element Tab is stepping over while a dimension is picked or its references are edited.
    dimension_reference_hover: Option<(Id, Reference)>,
    /// The reference a click would take now, before any Tab: lit so it is seen before it is picked, as Revit lights it.
    dimension_reference_preview: Option<Reference>,
    /// A selected wall's angle being typed: the wall, whether it turns about its start (else its
    /// end), the angle so far.
    angle_edit: Option<(Id, bool, String)>,
    /// The snaps in force (Manage > Snaps), and whether their dialog is open.
    snaps: Snaps,
    wall_end_drag: bimcraft_core::handles::wall_drag::Options,
    show_snaps: bool,
    /// An override of them for the next point picked, typed as a shortcut.
    snap_once: Option<Once>,
    /// The local origin the next point is placed from, or Snap From waiting for its click.
    from_snap: Option<canvas::FromSnap>,
    /// Which point of the element being placed lands where it is placed, as the right-click menu chose.
    place_anchor: canvas::Anchor,
    /// The Measure tool's last ruler: where it starts and ends.
    measured: Option<(P2, P2)>,
    /// Tab pressed over the plan, taken from egui's focus keys: step the numbers a shape is typed by, or before its first
    /// point cycle what's under the cursor.
    tab_cycle: bool,
    /// Shift+Tab pressed over the plan: cycle the lines of the wall under the pointer, mid-chain or before the first point.
    face_cycle: bool,
    /// Preselection in the active project model view.
    project_tab: project_tab::Cycle,
    /// What a window handed over that `pace` kept back for the frames after the one it came in.
    held: Vec<Event>,
    /// The previous frame's egui time, for stretching egui's click limit to the frame cadence on slow frames.
    last_frame_time: Option<f64>,
    /// Whether this frame's raw input carries pointer or keyboard events, so the pacer skips its software budget wait.
    frame_input: bool,
    /// The Keyboard Shortcuts dialog is open (KS); the Manage tab drops its Project Units menu open
    /// the next time it shows (UN).
    show_shortcuts: bool,
    /// The action bindings: several per action, chords and Revit-style sequences.
    pub shortcuts: shortcuts::Shortcuts,
    pub shortcuts_dialog: shortcuts::ShortcutsDialog,
    /// The user's named snapshots of the bindings, kept in `settings.json`; built-in presets are generated.
    pub shortcut_presets: Vec<shortcuts::ShortcutPreset>,
    /// The preset the current set came from: `builtin:<code>` or a user's name.
    pub active_shortcut_preset: Option<String>,
    /// Where the Options Bar was drawn last frame, for a view's navigation bar to keep clear of it (nothing when it isn't there).
    options_rect: Rect,
    canvas: Box<canvas::Canvas>,
    orbit: Box<orbit::Orbit>,
    /// Which 3D view the 3D tab shows: a view's id, or none for the default `{3D}` (made when it is first changed). Set by
    /// opening a camera view (`open_3d`), as Revit's 3D views each have their own tab.
    active_3d: Option<Id>,
    /// The graphics card the 3D view may be drawn on (Settings > Performance).
    card: gpu::Card,
    cut: section::Cut,
    /// What the views on screen beside the active one keep, each its own (`panes.rs`).
    pub(crate) panes: HashMap<Sheet, panes::Pane>,
    /// The drafting view on screen, as last drawn.
    pub(crate) drafted: drafting::Drawn,
    minimap: minimap::Minimap,
    paper: paper::Papers,
    autosave: autosave::State,
    /// The palette field being typed in: element, field, text so far.
    edit: Option<(Id, String, String)>,
    property_picture: editor::parameter_image::Picker,
    property_notes: HashMap<egui::Id, (u64, String)>,
    /// The Level tool's elevation and name, as typed in the Options Bar.
    new_level: (String, String),
    /// The letters typed without a modifier, for the two- and three-key sequences (`WA` for Wall): one waits for the next
    /// ([`SEQUENCE_WAIT`]).
    typed: String,
    /// When the one letter in `typed` was typed, by the window's clock.
    typed_at: f64,
    pending: Option<Pending>,
    roof_slope_dialog: Option<properties::RoofSlopeDialog>,
    roof_edge_edit: Option<roof_edges::RoofEdgeEdit>,
    /// Whether the user chose not to save the project's changes: the next project open discards them instead of auto-saving.
    discard_open: bool,
    /// What Delete was asked to take while it asks whether rooms' floors and ceilings go with them.
    deleting_rooms: Option<Vec<Id>>,
    type_dialog: Option<properties::TypeDialog>,
    materials_dialog: Option<Box<materials::MaterialsDialog>>,
    /// Manage > Key Tables, open.
    key_tables_dialog: Option<key_tables::KeyTablesDialog>,
    /// Manage > Keynotes, while it's open.
    keynotes_dialog: Option<keynotes::KeynotesDialog>,
    family_dialog: Option<properties::FamilyDialog>,
    /// The Favorites window, while it's open; where the favorites file is, when the app was told (else the usual place).
    favorites_dialog: Option<favorites::FavoritesDialog>,
    /// The projects kept as libraries, the one shown last (none for BIMCraft's own), and what the Asset Manager showed last.
    pub(crate) library_files: Vec<std::path::PathBuf>,
    pub(crate) library_shown: Option<std::path::PathBuf>,
    pub(crate) asset_source: Option<asset_manager::Source>,
    /// The family documents open, each a tab or more beside the project's (`editor/tabs.rs`), and the next one's id.
    families: Vec<editor::tabs::FamilyDoc>,
    next_doc: u32,
    /// The projects open behind the active one, each its own session, tabs, undo and autosave (`projects.rs`); when the
    /// active project and every family were opened (their order gives the colorized tabs' colours).
    projects: Vec<projects::OpenProject>,
    project_seq: u64,
    /// Whether the active project is the window's own blank one (the startup's, or the one made when the last project
    /// closed), which the next project opened or started replaces ([`BimApp::active_gives_way`]).
    own_blank: bool,
    next_open_seq: u64,
    /// The window's one row of view tabs, of every open project and family document in order; each remembers its owner.
    tabs: Vec<projects::OpenTab>,
    /// Whether tabs of the same project are kept next to each other (right-click a tab's checkbox), and the owner of a tab
    /// being dragged along the row.
    pub(crate) tab_groups: bool,
    tab_drag_owner: Option<projects::TabOwner>,
    /// A family document's Load into Project waiting for the project picked when several are open.
    pending_family_load: Option<projects::FamilyLoadPick>,
    /// Projects the user said Don't Save to while quitting, so closing the window moves on to the next.
    quit_discarded: std::collections::BTreeSet<u64>,
    /// A family document being closed, asked about first while it has unsaved changes.
    doc_closing: Option<editor::tabs::Closing>,
    /// File > New, Open, Close or quitting, its family documents closed: the project's question next.
    after_documents: Option<Pending>,
    /// File > New > Family's dialog, open: the category picked, and whether as a line-based detail item.
    pub(crate) new_family_dialog: Option<editor::Template>,
    /// The template New Family starts a profile from, while Profiles is picked (`editor::PROFILE_TEMPLATES`).
    pub(crate) new_profile_template: &'static str,
    /// The family document was opened from the start page with no project behind it: closed, the start page comes back.
    pub(crate) family_from_home: bool,
    /// A family being loaded into the project, waiting on "Family Already Exists" (`editor::exists`).
    family_loading: Option<editor::exists::Loading>,
    /// What the last family load decided: how the project's family was overwritten, and its shared nested families.
    pub(crate) family_decided: Option<editor::exists::Decided>,
    favorites_path: Option<std::path::PathBuf>,
    /// The files File > Open Recent lists, and where they are kept (see [`BimApp::keep_recent_in`]; none until the app is told).
    recent: recent::Recent,
    recent_path: Option<std::path::PathBuf>,
    /// The templates New lists, and where they are kept (see [`BimApp::keep_templates_in`]; none until the app is told).
    templates: project_templates::Templates,
    templates_path: Option<std::path::PathBuf>,
    /// The New Project popup is up (`project_templates.rs`).
    new_project_popup: bool,
    /// Empty Project asks for the keyboard focus on the popup's first frame.
    new_project_focus: bool,
    /// The template picked in Settings > Templates.
    template_picked: Option<usize>,
    /// The start page: up when the window opens on no project, and from the quick access bar's Home.
    home: start::Home,
    parameter_manager: Option<parameters::ParameterManager>,
    schedule_dialog: Option<properties::ScheduleDialog>,
    /// Visibility/Graphics, Filters and View Templates, while they're open.
    vg_dialog: Option<graphics::VgDialog>,
    filters_dialog: Option<graphics::FiltersDialog>,
    templates_dialog: Option<templates::TemplatesDialog>,
    /// Phasing and Design Options, while they're open, and the design option (`set: option`) new
    /// elements are made in: none is the main model.
    phasing_dialog: Option<phasing::PhasingDialog>,
    /// Graphic Display Options (GD), while open.
    display_dialog: Option<display::DisplayDialog>,
    background_dialog: Option<background::BackgroundDialog>,
    /// View Range (a plan's Properties, Edit…), while open.
    view_range_dialog: Option<viewrange::RangeDialog>,
    /// Manage > Annotation Settings > Halftone/Underlay, while open.
    halftone_dialog: Option<halftone::HalftoneDialog>,
    /// Routing: the run tools' Options Bar, the preview, Show Disconnects and Routing Preferences (`routing.rs`).
    pub(crate) routing: routing::RoutingUi,
    project_info_dialog: Option<projectinfo::ProjectInfoDialog>,
    project_units: Option<project_units::ProjectUnitsDialog>,
    /// Structure > Reinforce, while open, and what was typed in it for each kind of host.
    reinforce_dialog: Option<reinforce::ReinforceDialog>,
    /// Structure > Framing's framing_system, framing_members, framing and timber_framing dialogs, while open.
    framing_dialog: Option<framing_ui::FramingDialog>,
    steel_dialog: Option<steel::SteelDialog>,
    schedule_text: Option<schedgrid::exchange::TextFile>,
    schedule_review: Option<schedgrid::exchange::Review>,
    schedule_dialogs: schedgrid::checks::Dialogs,
    /// When a schedule's contextual tab came up, and whether the user left it.
    schedule_tab: schedgrid::ribbon::TabState,
    /// The unplaced room the Room tool's next click places; none, a new one.
    room_to_place: Option<Id>,
    detail_dialog: Option<rebar_detail::DetailDialog>,
    reinforce_kept: BTreeMap<reinforce::Form, BTreeMap<&'static str, String>>,
    /// The slot picked in the panel schedule on screen.
    panel_slot: Option<u32>,
    /// Manage > Line Weights, while open.
    line_weights_dialog: Option<lineweights::LineWeightsDialog>,
    /// Manage > Object Styles, while open.
    object_styles_dialog: Option<objectstyles::ObjectStylesDialog>,
    /// Manage > Line Styles, while open.
    line_styles_dialog: Option<linestyles::LineStylesDialog>,
    /// Select Title Block (New Sheet, and the Title Block tool on a sheet), while open.
    select_title_block: Option<select_title_block::SelectTitleBlock>,
    /// What the area tools have in hand (`areas.rs`).
    areas: areas::AreaTools,
    fill_patterns_dialog: Option<fillpatterns::FillPatternsDialog>,
    /// Sketch mode: the lines of an outline being drawn, until Finish or Cancel.
    pub sketch: Option<sketch::Sketch>,
    /// The project the window is on (its `uid`, which a project keeps for life): one put in the session's place meanwhile is
    /// another, and everything held of the first (a sketch, a dialog's draft, the views open) is of nothing.
    project: u64,
    /// How wide the ribbon's Mode panel was last drawn, to stand it at the ribbon's right end.
    mode_width: f32,
    /// Manage > Technical Standards, while open.
    standards_dialog: Option<standards::StandardsDialog>,
    /// Manage > Building Codes, while open.
    codes_dialog: Option<codes::CodesDialog>,
    /// Manage > Plant Database.
    pub(crate) plants_dialog: Option<plants::PlantsDialog>,
    /// The Plant Database shows a picture of the plant picked, fetched from the internet: off until ticked, kept while the app runs.
    pub(crate) plant_pictures: bool,
    /// The stair whose findings against the building code are shown in a window.
    code_findings: Option<Id>,
    /// The plugins of the user's folder, the tabs they put on the ribbon, and the Plugins window while it is open.
    pub(crate) plugins: bimcraft_plugin::Plugins,
    pub(crate) plugin_tabs: Vec<bimcraft_plugin::RibbonTab>,
    pub(crate) plugins_dialog: bool,
    /// The site tools' boxes (the Massing tab's Site and Context panels) and the fetch running for one.
    site: Box<site::Site>,
    /// A report a plugin's function asked the window to show, while it is open.
    pub(crate) plugin_report: Option<plugins::PluginReport>,
    /// The confirmation before installing a plugin's newer version, while it is open.
    pub(crate) plugin_update_prompt: Option<bimcraft_plugin::update::ConsentPrompt>,
    /// A plugin's function whose path the user is choosing in the system's dialog: its command, and the parameters with
    /// the path left to set. Running a function is one click on the ribbon, and a function that needs a file asks for
    /// it there.
    pub(crate) plugin_pick: Option<(String, serde_json::Map<String, serde_json::Value>)>,
    /// The values and the answer of each plugin's panel, by the palette's name (`plugin:<plugin id>:<panel id>`): kept while
    /// the window is open, and never written to the project or the settings file.
    pub(crate) plugin_panel_states: std::collections::BTreeMap<String, crate::plugin_panels::PluginPanelState>,
    /// The form a plugin function's `params` make, by the command's id: its values stay while the window is open.
    pub(crate) plugin_forms: std::collections::BTreeMap<String, plugin_form::PluginForm>,
    /// The command whose form is open in a dialog.
    pub(crate) plugin_form_open: Option<String>,
    /// The folder being read on a thread of its own, so the first frame isn't kept waiting by it.
    plugins_job: Option<std::sync::mpsc::Receiver<bimcraft_plugin::Plugins>>,
    /// Manage > Coordinates, while it is open.
    coordinates_dialog: Option<coordinates::CoordinatesDialog>,
    /// How the Survey Point goes when it's dragged, moved or typed in Properties: clipped (the point alone, the world staying)
    /// or unclipped (the shared coordinates with it), as Revit's clip says.
    pub(crate) survey_moves: bimcraft_core::coordinates::Move,
    options_dialog: Option<phasing::OptionsDialog>,
    purge_dialog: Option<purge::PurgeDialog>,
    tag_check: Option<tagcheck::TagCheck>,
    guard_check: Option<guardcheck::GuardCheck>,
    pub(crate) manage_links: Option<manage_links::ManageLinks>,
    coordination: Option<coordination::Coordination>,
    pub(crate) asset_manager: Option<asset_manager::AssetManager>,
    /// Insert > Insert Family's window, kept when closed; and the type the family being loaded is to be placed as, its tool
    /// started once it is in the project (none, loaded only).
    pub(crate) family_browser: Option<Box<family_browser::FamilyBrowser>>,
    pub(crate) place_loaded: Option<String>,
    /// Family files picked or dropped, being loaded into the project one after another.
    pub(crate) family_files: Option<Box<family_files::FamilyFiles>>,
    /// Annotate > Spelling, while open.
    pub(crate) spelling: Option<spelling::Spelling>,
    /// Annotate > Find/Replace, while open.
    pub(crate) find_replace: Option<find_replace::FindReplace>,
    /// Manage > Settings > Select by ID, while open.
    select_by_id: Option<inquiry::SelectById>,
    /// A change of type that would make walls on a line inside them curtain walls, waiting on which face to put the line on.
    pub(crate) curtain_location: Option<serde_json::Value>,
    /// Manage > Run Script, while open.
    run_script: Option<script::RunScript>,
    /// The Work Plane dialog's draft, while it's open or picking its points in the 3D view.
    work_plane: Option<workplane::Draft>,
    /// The Work Plane dialog's Show (T12): the 3D view's work plane drawn as a grid whether or not it is being set.
    pub(crate) show_work_plane: bool,
    ids_of_selection: Option<inquiry::IdsOfSelection>,
    /// The selections there were, whether their window is open, and how many are kept, the user's (`selection_history.rs`).
    pub(crate) selections: selection_history::History,
    pub(crate) selection_history: bool,
    pub(crate) selections_kept: usize,
    selection_filter: Option<filter::SelectionFilter>,
    /// What was last put on the clipboard.
    pub copied: Option<String>,
    /// What Copy to Clipboard last kept, for a paste the system clipboard has nothing of BIMCraft's for.
    pub(crate) clip_text: Option<Arc<str>>,
    /// The clipboard Paste from Clipboard or Aligned to Picked Level places, while its tool is on.
    pub(crate) pasting: Option<clipboard::Pasting>,
    /// What the right-click menu (or a family tab's Find) asked of the clipboard, for the next frame.
    pub(crate) clip_request: Option<clipboard::Request>,
    /// Where on the window the right-click menu was opened last, and where a paste asked in one goes.
    pub(crate) menu_at: Option<egui::Pos2>,
    pub(crate) paste_point: Option<egui::Pos2>,
    /// Picture files dropped on the window, until the pointer says where.
    pub(crate) dropped: Option<pictures::Drop>,
    /// The picture Copy to Clipboard last put on the system clipboard, if that was one.
    pub(crate) copied_picture: Option<pictures::Copied>,
    /// What Copy to Clipboard last kept on a family tab (`editor/clipboard.rs`): the window's, so it outlives views and tabs.
    pub(crate) family_clip: Option<editor::clipboard::Held>,
    /// A paste the ribbon asked the system clipboard's text for, when, and on which tab (a family document's, or none: the
    /// project's).
    pub(crate) paste_asked: Option<(clipboard::PasteMode, f64, Option<editor::tabs::DocId>)>,
    /// Aligned to Selected Levels' or Selected Views' list, while it's open.
    pub(crate) paste_choose: Option<clipboard::Choose>,
    /// Advanced Duplicate's box while it is open, and what was last ticked in it, for the next one.
    pub(crate) duplicate_dialog: Option<duplicate::DuplicateDialog>,
    pub(crate) duplicate_include: bimcraft_core::duplicate::Include,
    /// An element's graphic overrides copied, which Paste Graphic Overrides gives to others.
    pub(crate) overrides_held: Option<bimcraft_core::graphics::Override>,
    /// The view whose overrides of elements Paste View's Graphic Overrides gives to others.
    pub(crate) view_overrides_held: Option<bimcraft_core::ids::Guid>,
    /// Paste's options: whether clicks go on pasting, and whether what's pasted takes the overrides it was copied with.
    pub(crate) paste_multiple: bool,
    pub(crate) paste_overrides: bool,
    /// Ctrl+V's question in a 3D view, while it's asked: the clipboard it would paste.
    pub(crate) paste_where: Option<clipboard::Pasting>,
    /// Scale's popups: how it scales, the percentage and the length typed.
    pub(crate) scaling: scale::Options,
    /// The Array dialog's choices, kept from one Array to the next.
    pub(crate) arraying: array::Options,
    active_option: Option<String>,
    /// The Renovation palette's status of the work new elements are drawn in (existing, demolished, new); none follows
    /// the view, as the tools always have. The window's, not the project's: `made_in` gives it to each command.
    pub(crate) drawn_as: Option<bimcraft_core::phasing::Status>,
    new_schedule: Option<properties::NewSchedule>,
    /// New Schedule, to open again as it was once the Project Parameters it opened close.
    new_schedule_after: Option<properties::NewSchedule>,
    /// What the ready-made schedules made had to leave out, each over its table until it is dismissed.
    schedule_notes: Vec<properties::ScheduleNote>,
    /// The door or window category and type the Graphic Legend tool places, by `opening_types` label.
    graphic_legend_category: String,
    graphic_legend_type: Option<String>,
    /// The Material Takeoff dialog, while it's open.
    new_takeoff: Option<takeoff::NewTakeoff>,
    /// The material the Paint tool lays; the first of the library's while it isn't one it has.
    paint_material: String,
    /// The family and type the Component tool places, as picked, and how far it's turned, degrees.
    component: Option<(String, String)>,
    component_angle: f64,
    /// Hand for this run of the Door or the Window tool, as Space turns it. Facing follows the pointer.
    opening_flip_hand: bool,
    rehost: Option<rehost::Pending>,
    /// Face for this run of the Window tool, over the one the pointer's side picks.
    window_flip_facing: bool,
    /// The profile family and type Wall: Sweep places, as picked in its Options Bar.
    sweep_pick: Option<bimcraft_core::family::profile::Choice>,
    /// The pass in which the ribbon last drew the Mode panel's Finish and Cancel: the Options Bar gives its own pair when it
    /// didn't (another tab is open, or the ribbon is folded away).
    pub(crate) mode_shown: u64,
    /// The fascia Roof: Fascia's clicks go on with (its roof and GUID) until Restart Fascia; none, the next click starts one.
    fascia_current: Option<(Id, bimcraft_core::ids::Guid)>,
    /// Which way Roof: Fascia goes along a gable's edge: its Options Bar's.
    fascia_gable: bimcraft_core::fascia::GableRun,
    /// The gutter Roof: Gutter's clicks go on with (its roof and GUID) until Restart Gutter; none, the next click starts one.
    gutter_current: Option<(Id, bimcraft_core::ids::Guid)>,
    /// Whether Wall: Sweep places Vertical (up the wall where the cursor is) rather than Horizontal.
    sweep_vertical: bool,
    /// The wall sweep selected: its wall (the selection) and its index in the wall's sweeps (`orbit/sweep_edit.rs`).
    sweep_sel: Option<(Id, usize)>,
    /// The 3D view whose section box is selected in it. The box is no element, so it is never one of `selection`, which is empty
    /// while it is: ask [`BimApp::section_box_selected`], which knows whether it still stands.
    section_box_sel: Option<Id>,
    /// The fascia picked in the 3D view, as Revit's Modify | Fascias: its roof and its index in the roof's fascias.
    fascia_sel: Option<(Id, usize)>,
    /// The gutter picked in the 3D view, as a fascia is: its roof and its index in the roof's gutters.
    gutter_sel: Option<(Id, usize)>,
    /// Modify Returns' Return Options, and the Angle as typed.
    sweep_return: orbit::ReturnOptions,
    sweep_angle_text: String,
    /// Wall: Sweep's height in the model, held from the last sweep placed until Restart Wall Sweep.
    sweep_lock: Option<f64>,
    /// The tools started last, newest first, each once (at most five): what the right-click menu's Repeat and Recent
    /// Commands, and Enter in Modify, start again.
    pub(crate) recent_tools: Vec<Tool>,
    /// Wall: Reveal, and the reveal picked (`orbit/reveals.rs`).
    pub(crate) reveal: orbit::RevealUi,
    /// An adaptive component's points clicked so far, in the project, before the last one places it.
    pub(crate) adaptive_clicks: Vec<[f64; 3]>,
    /// A line-based detail item's start, once clicked in the view, before the click at its end places it.
    pub(crate) detail_start: Option<P2>,
    /// An adaptive instance's grip being dragged in a plan: the instance, and its point's number.
    pub(crate) adaptive_grip: Option<(Id, u32)>,
    /// The Component tool's Placement Plane for a work plane-based family: a reference plane of the project, by GUID; none,
    /// the view's level.
    placement_plane: Option<bimcraft_core::ids::Guid>,
    /// The Component tool's Place on Face for a work plane-based family: a click places it on the face under it (in plan a
    /// floor's or a roof's top, in a ceiling plan a ceiling's underside, in the 3D view any face that hosts).
    pub(crate) place_on_face: bool,
    /// Place on Toposolid: a component placed in a plan over the level's ground stands on it, hosted; off, on the level.
    pub(crate) place_on_ground: bool,
    /// The Component tool's Rotate after placement: each component placed is selected and Rotate starts about its point.
    rotate_after: bool,
    /// The Properties palette's folded groups.
    pub(crate) collapsed: BTreeSet<&'static str>,
    /// The names of Properties' groups a project's parameters make, kept for `collapsed`.
    collapse_keys: Vec<&'static str>,
    /// The groups the element's own fields headed in Properties this frame, which a component's instance parameters of the
    /// parameter group of the name join rather than heading again.
    headed: Vec<&'static str>,
    /// Where views show, last frame.
    view_rect: Rect,
    /// Where the last view drawn showed, whether it was the active view or not.
    pane: Rect,
    /// What the Project Browser keeps to, and its search.
    browser_tab: browser::Tab,
    browser_find: String,
    /// The family just loaded, highlighted in the browser, and whether it still has to be scrolled to.
    browser_reveal: Option<String>,
    browser_scroll: bool,
    /// Unsaved changes were dealt with: the window may close.
    closing: bool,
    title: String,
    styled: bool,
    /// The updater, which the desktop app attaches: a window starts without one, and so never phones home.
    pub updates: Option<bimcraft_update::Updater>,
    /// The Assistant palette's: the user's provider, model and key, and the chat, which the desktop app gives a network (`assistant::State::attach`): a window starts without one.
    pub assistant: assistant::State,
    /// The 3D mouse's reader, which the desktop app attaches: a window starts without one, so a test never opens a device.
    pub space_mouse: Option<spacemouse::SpaceMouse>,
    /// The reader of Revit files, which the desktop app attaches (`bimcraft-rvt` is Apache-2.0 only, so this crate never depends on
    /// it): a window starts without one, so it offers no `.rvt` and a test never reads a real one.
    pub revit: Option<revit::Importer>,
    /// The control port, when the window was started with one or Settings opened it: agents work on this project through it.
    control: Option<control::Control>,
    /// File > Settings > Agents: whether the window opens the port, on which, and whether agents may edit or only read.
    agents: control::Agents,
    /// Co-Work: the session the window is in, what Settings keeps of it, and its dialog while open.
    cowork: Option<cowork::Live>,
    /// A private working copy on a shared folder. Only this writer may change it.
    central: Option<Box<central::Project>>,
    pub(crate) cowork_prefs: cowork::Prefs,
    cowork_dialog: Option<cowork::Dialog>,
    /// What the window keeps of the others in the session and of where it is itself.
    cowork_seen: cowork::Seen,
    /// The session's shared AI chat, as this window takes part in it.
    cowork_ai: cowork::Ai,
    /// A host with guests in that was asked to close: asking whether to end the session (false), or told to (true).
    cowork_quit: Option<bool>,
    /// The user's Python scripts: the folder, the Player's forms, the run going on.
    pub(crate) pyaddins: pyaddins::PyAddins,
    /// The Revit file being read, on a thread of its own.
    revit_job: Option<revit::Job>,
    /// A big project being read on a thread of its own (`opening.rs`).
    opening: Option<opening::Opening>,
    /// Whether the machine has started to swap, and the banner that says so (`swap.rs`).
    swapping: swap::Swapping,
    /// Files to open at the next frame: the command line's, and what the system asked for while a Revit file was being read.
    opens: Vec<PathBuf>,
    /// The file dialog that is open, if one is: it is on a thread of its own, and answers in a later frame.
    dialog: Option<dialog::Dialog>,
    /// The asks made while this frame was drawn, begun at its end where the window to parent them to is known.
    dialog_requests: Vec<dialog::Request>,
    /// Whether the window is being drawn: an ask then waits for the frame's end to be parented; outside one it begins at once.
    in_frame: bool,
    /// What the last Revit import left out and brought in, for as long as its project is the one open.
    revit_report: Option<revit::Report>,
    /// File > Export…, while it is open.
    export_dialog: Option<export::Dialog>,
    /// Print Sets, while it is open.
    print_sets: Option<printsets::Dialog>,
    /// The Revisions window, while open.
    revisions: Option<revisions::Dialog>,
    /// Revisions on Sheet, while open.
    sheet_revisions: Option<revisions::on_sheet::Dialog>,
    /// The Publisher, while it is open.
    publisher: Option<publisher::Dialog>,
    /// The name asked for a print set of the views picked in the Project Browser.
    name_set: Option<printsets::NameSet>,
    /// The views and sheets picked in the Project Browser (Ctrl and Shift pick more than one), and the one a Shift-click runs from.
    browser_picked: Vec<browser::Pick>,
    /// Every row picked in the Project Browser, in the order picked: views, links, types and families too.
    browser_sel: Vec<browser::BrowserSel>,
    browser_anchor: Option<browser::BrowserSel>,
    /// Whether the last click was in the Project Browser, which takes Delete for the rows it picks, and F2.
    browser_focus: bool,
    /// The pickable rows the browser drew last, in display order, for the arrow keys and Enter.
    browser_rows: Vec<browser::VisibleRow>,
    /// The place in `browser_rows` of the row a click or the arrow keys were last on.
    browser_cursor: usize,
    /// Where the Project Browser's palette was drawn, last frame, to tell its clicks from the window's.
    browser_rect: Rect,
    /// The row F2 renames (the last one clicked), and the name being edited on it.
    browser_ren: Option<browser::Ren>,
    browser_edit: Option<browser::BrowserEdit>,
    /// Expand All or Collapse All, for the next frame's groups.
    browser_fold: Option<bool>,
    /// The Browser Organization dialog, while it is open.
    browser_org: Option<browser_org::OrgDialog>,
    /// The export being written, on a thread of its own.
    export_job: Option<export::worker::Running>,
    /// The format the last export was to, and each format's settings, for the next export while the window is open.
    export_format: Option<String>,
    export_last: std::collections::BTreeMap<String, bimcraft_core::export::Options>,
    /// What prints: the system's spooler, or in a test one that only remembers.
    spooler: std::sync::Arc<dyn export::print::Spooler>,
}

/// The Options Bar's Height: up to a level above the plan's `level` (by default the next one up),
/// or Unconnected, with a field for the height. `top` and `height` are the tool's own.
fn height_options(ui: &mut Ui, m: &Model, level: Id, top: &mut Option<Option<Id>>, height: &mut String, salt: &str) {
    let z = m.elevation(level);
    let above: Vec<(Id, &str)> = m.levels().into_iter().filter(|(_, l)| l.elevation > z).map(|(id, l)| (id, l.name.as_str())).collect();
    let now = top.unwrap_or_else(|| above.first().map(|(id, _)| *id));
    let current = now.and_then(|id| m.level(id)).map_or(t("Unconnected"), |l| l.name.as_str());
    let label = ui.label(t("Height:"));
    let combo = ComboBox::from_id_salt(salt).selected_text(current).width(130.0).show_ui(ui, |ui| {
        for (id, name) in &above {
            if ui.selectable_label(now == Some(*id), *name).clicked() {
                *top = Some(Some(*id));
            }
        }
        if ui.selectable_label(now.is_none(), t("Unconnected")).clicked() {
            *top = Some(None);
        }
    });
    combo.response.labelled_by(label.id);
    if now.is_none() {
        ui.add(TextEdit::singleline(height).desired_width(64.0).hint_text(m.units.name())).labelled_by(label.id);
    }
}

/// How a slope is typed and shown: percent (rise over run), degrees, or a grade (1 : the run for a rise of one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlopeUnit {
    Percent,
    Degrees,
    Grade,
}

impl SlopeUnit {
    pub(crate) const ALL: [SlopeUnit; 3] = [SlopeUnit::Percent, SlopeUnit::Degrees, SlopeUnit::Grade];

    pub(crate) fn label(self) -> &'static str {
        match self {
            SlopeUnit::Percent => msg!("Percent (%)"),
            SlopeUnit::Degrees => msg!("Degrees (°)"),
            SlopeUnit::Grade => msg!("Grade (1:x)"),
        }
    }

    /// A slope of `percent`, as this unit writes it.
    pub(crate) fn show(self, percent: f64) -> String {
        let trim = |x: f64, places: usize| {
            let s = format!("{x:.places$}");
            if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
        };
        match self {
            SlopeUnit::Percent => trim(percent, 2),
            SlopeUnit::Degrees => trim(bimcraft_core::ramps::degrees(percent), 2),
            SlopeUnit::Grade => format!("1:{}", trim(bimcraft_core::ramps::grade(percent), 2)),
        }
    }

    /// What is typed in this unit, as percent: a grade as `1:12`, `1/12` or `12`.
    pub(crate) fn read(self, typed: &str) -> Option<f64> {
        let s = typed.trim().trim_end_matches(['%', '°']).trim();
        let p = match self {
            SlopeUnit::Percent => crate::properties::number(s)?,
            SlopeUnit::Degrees => crate::properties::number(s).filter(|d| *d > 0.0 && *d < 89.0)?.to_radians().tan() * 100.0,
            SlopeUnit::Grade => {
                let run = match s.split_once([':', '/']) {
                    Some((rise, run)) => crate::properties::number(run)? / crate::properties::number(rise).filter(|r| *r > 0.0)?,
                    None => crate::properties::number(s)?,
                };
                if run > 0.0 { 100.0 / run } else { return None }
            }
        };
        (p.is_finite() && p > 0.0).then_some(p)
    }
}

/// How the Ramp tool draws a ramp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RampShape {
    /// Along a line, the stretch to the next click straight.
    Straight,
    /// Along a line, the stretch to the next click an arc leaving the one before smoothly.
    Arc,
    /// Round a centre, as far as it needs to reach its top.
    Circular,
}

/// How the Stair tool draws a stair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StairShape {
    /// Along a line, the stretch to the next click straight.
    Straight,
    /// Along a line, the stretch to the next click an arc leaving the one before smoothly.
    Arc,
    /// About a centre.
    Spiral,
    /// Riser by riser.
    Risers,
}

/// The params for the top an Options Bar set from the plan of `level`: up to a level, or
/// unconnected at a height.
fn top_params(m: &Model, level: Id, top: Option<Option<Id>>, height: &str) -> Result<Value, String> {
    match top.unwrap_or_else(|| m.level_above(level).and_then(|g| m.elements.id(g))) {
        Some(t) => Ok(json!({"top_level": t})),
        None => m.units.parse(height).map(|h| json!({"height": h})).ok_or_else(|| tf("`{}` is not a height", &[height])),
    }
}

/// A label too wide for one line of a ribbon button, broken nearest its middle: at a space, or after a slash, which stays on the
/// first line (Visibility/ over Graphics). One with neither stays whole.
fn two_lines(label: &str) -> Vec<String> {
    let at = label.char_indices().filter(|(_, c)| matches!(c, ' ' | '/')).min_by_key(|(i, _)| i.abs_diff(label.len() / 2));
    match at {
        Some((at, c)) if at + 1 < label.len() => {
            let first = if c == '/' { &label[..=at] } else { &label[..at] };
            vec![first.to_string(), label[at + 1..].to_string()]
        }
        _ => vec![label.to_string()],
    }
}

/// The caret of a ribbon button that drops a list down, by its name at the button's lower right.
fn drop_caret(ui: &Ui, r: &Response) {
    let caret = pos2(r.rect.right() - 7.0, r.rect.bottom() - 9.0);
    let ink = if r.hovered() { pal().accent } else { pal().muted };
    let points = vec![caret + vec2(-3.5, -2.0), caret + vec2(3.5, -2.0), caret + vec2(0.0, 2.0)];
    ui.painter().add(egui::Shape::convex_polygon(points, ink, Stroke::NONE));
}

/// A ribbon button: an icon over its label, tinted while its tool is on; as wide as its label, which breaks over two lines
/// when one would make it wider than `WIDE`.
fn big_button(ui: &mut Ui, icon: Icon, label: &str, active: bool, tip: &str) -> Response {
    let tip = crate::shortcuts::tip_with_shortcuts(label, tip);
    ribbon_button(ui, icon, label, active, &tip, "", None)
}

/// A big ribbon button, or its row in a list, whose icon and name are in `own` rather than the theme's ink: Finish Edit Mode's
/// green and Cancel Edit Mode's red.
fn inked_button(ui: &mut Ui, icon: Icon, label: &str, active: bool, tip: &str, own: Option<Color32>) -> Response {
    let tip = crate::shortcuts::tip_with_shortcuts(label, tip);
    ribbon_button(ui, icon, label, active, &tip, "", own)
}

/// Finish in an edit mode (a sketch's, a group's, a railing's hosts'), in the project and the Family Editor alike: a big button
/// with its check mark and name in green.
pub(crate) fn finish_button(ui: &mut Ui, label: &str, tip: &str) -> Response {
    inked_button(ui, Icon::Check, label, false, tip, Some(crate::style::pal().context))
}

/// Cancel in an edit mode, beside [`finish_button`]: its cross and name in red.
pub(crate) fn cancel_button(ui: &mut Ui, label: &str, tip: &str) -> Response {
    inked_button(ui, Icon::Close, label, false, tip, Some(crate::style::pal().error))
}

/// A ribbon button whose label is a plugin's data: it isn't translated, as its manifest wrote it, and it has no icon
/// (icons come later, from a limited set of glyphs in the manifest).
fn plugin_button(ui: &mut Ui, label: &str, tip: &str) -> Response {
    const WIDE: f32 = 78.0;
    if ribbon::left_out(label) {
        return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
    }
    if ribbon::listing() {
        return plugin_row(ui, label, tip);
    }
    if let Some(r) = ribbon::handed_over(ui) {
        return r;
    }
    let (label, tip) = (label.to_string(), t(tip));
    let font = FontId::proportional(12.0);
    let wide = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), pal().text).size().x;
    let one = wide(&label);
    let lines = if one + 12.0 > WIDE { two_lines(&label) } else { vec![label.clone()] };
    let width = lines.iter().map(|l| wide(l)).fold(0.0, f32::max) + 12.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width.max(54.0), 60.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, false, &label));
    let (fill, stroke, ink) = match r.hovered() && enabled {
        true => (pal().hover_fill, Stroke::new(1.0, pal().hover), pal().text),
        false => (Color32::TRANSPARENT, Stroke::NONE, if enabled { pal().text } else { pal().muted.gamma_multiply(0.6) }),
    };
    let stroke = if r.has_focus() { style::focus_ring() } else { stroke };
    ui.painter().rect(rect, 6.0, fill, stroke, StrokeKind::Inside);
    let top = rect.center_top() + vec2(0.0, 30.0 - 6.5 * (lines.len().saturating_sub(1)) as f32);
    for (i, line) in lines.iter().enumerate() {
        ui.painter().text(top + vec2(0.0, 13.0 * i as f32), Align2::CENTER_CENTER, line, font.clone(), ink);
    }
    tooltip(r, tip)
}

/// A plugin's button in its panel's list: its row is text alone, as its ribbon button has no icon.
fn plugin_row(ui: &mut Ui, label: &str, tip: &str) -> Response {
    let width = if ribbon::in_palette() { ui.available_width() } else { ui.available_width().max(200.0) };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, false, label));
    let (fill, ink) = match r.hovered() && enabled {
        true => (pal().hover_fill, pal().text),
        false => (Color32::TRANSPARENT, if enabled { pal().text } else { pal().muted.gamma_multiply(0.6) }),
    };
    let stroke = if r.has_focus() { style::focus_ring() } else { Stroke::NONE };
    let p = ui.painter();
    p.rect(rect, 4.0, fill, stroke, StrokeKind::Inside);
    p.text(rect.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(12.5), ink);
    tooltip(r, t(tip))
}

fn ribbon_button(ui: &mut Ui, icon: Icon, label: &str, active: bool, tip: &str, context: &str, own: Option<Color32>) -> Response {
    const WIDE: f32 = 78.0;
    if ribbon::left_out(label) {
        return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
    }
    let name = label;
    if ribbon::listing() {
        return list_row_in(ui, icon, label, active, tip, context, own);
    }
    if let Some(r) = ribbon::handed_over(ui) {
        return r;
    }
    let (label, tip) = (if context.is_empty() { t(label) } else { lang::tc(context, label) }.to_string(), t(tip));
    let font = FontId::proportional(12.0);
    let wide = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), pal().text).size().x;
    let one = wide(&label);
    let lines = if one + 12.0 > WIDE { two_lines(&label) } else { vec![label.clone()] };
    let width = lines.iter().map(|l| wide(l)).fold(0.0, f32::max) + 12.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width.max(54.0), 60.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, active, &label));
    let (fill, stroke, mut ink) = match (active, r.hovered() && enabled) {
        (true, _) => (pal().select_fill, Stroke::new(1.0, pal().accent), pal().accent_ink),
        (false, true) => (pal().hover_fill, Stroke::new(1.0, pal().hover), pal().icon),
        (false, false) => (Color32::TRANSPARENT, Stroke::NONE, if enabled { pal().icon } else { pal().icon.gamma_multiply(0.35) }),
    };
    if let Some(own) = own.filter(|_| enabled) {
        ink = own;
    }
    // Keyboard focus shows as a ring, whatever else the button shows.
    let stroke = if r.has_focus() { style::focus_ring() } else { stroke };
    let p = ui.painter();
    p.rect(rect, 6.0, fill, stroke, StrokeKind::Inside);
    // An icon with an ink of its own (Finish, Cancel) says something by it, so it keeps it.
    let paint = if own.is_some() { icons::paint_inked } else { icons::paint };
    paint(p, icon, Rect::from_center_size(rect.center_top() + vec2(0.0, 18.0), vec2(32.0, 32.0)), ink);
    let text = match (active, enabled) {
        (true, _) => pal().accent_ink,
        (false, true) => pal().text,
        (false, false) => pal().muted.gamma_multiply(0.6),
    };
    let text = own.filter(|_| enabled).unwrap_or(text);
    for (i, line) in lines.iter().enumerate() {
        p.text(rect.center_top() + vec2(0.0, 40.0 + 13.0 * i as f32), Align2::CENTER_CENTER, line, font.clone(), text);
    }
    if ribbon::editing_tools() {
        return edit_tool(ui, r, rect, name);
    }
    tooltip(r, tip)
}

/// A tool's tooltip, laid out as Revit's: its name in bold, then what it does on a line of its own. `tip` is "Name: what it
/// does", as every tool's is written; one without a name is shown as it is.
pub(crate) fn tooltip(r: Response, tip: &str) -> Response {
    let Some((name, does)) = tip.split_once(": ").filter(|(name, _)| name.chars().count() <= 48 && !name.contains('.')) else {
        return r.on_hover_text(tip);
    };
    let mut does = does.to_string();
    if let Some(first) = does.chars().next() {
        does.replace_range(..first.len_utf8(), &first.to_uppercase().to_string());
    }
    let name = name.to_string();
    r.on_hover_ui(move |ui| {
        ui.set_max_width(320.0);
        ui.label(RichText::new(&name).strong());
        ui.label(&does);
    })
}

/// A big ribbon button that drops its `tools` down (icon, name, tip, whether it is on), lit and showing the icon of the one that is
/// on; the name of the one clicked. In a panel's list and the Tools palette, where they are rows already, and in Edit Tools,
/// where each is a box to tick, the tools stand by themselves; those taken out of the window are left out of the list too.
fn drop_down(ui: &mut Ui, icon: Icon, label: &str, tip: &str, tools: &[(Icon, &'static str, &str, bool)]) -> Option<&'static str> {
    let mut picked = None;
    if ribbon::listing() || ribbon::editing_tools() {
        for (icon, name, tip, on) in tools {
            if big_button(ui, *icon, name, *on, tip).clicked() && !ribbon::editing_tools() {
                picked = Some(*name);
            }
        }
        return picked;
    }
    let shown: Vec<_> = tools.iter().filter(|(_, name, ..)| !ribbon::left_out(name)).collect();
    if shown.is_empty() {
        return None;
    }
    let on = shown.iter().find(|(.., on)| *on);
    let r = big_button(ui, on.map_or(icon, |(icon, ..)| *icon), label, on.is_some(), tip);
    if r.rect.is_positive() {
        drop_caret(ui, &r);
    }
    ribbon::choices(ui, &r, false, |ui| {
        ui.set_width(200.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (icon, name, tip, on) in shown {
            if list_row(ui, *icon, name, *on, tip).clicked() {
                picked = Some(*name);
            }
        }
    });
    picked
}

/// A small ribbon button: an icon alone, as in Revit's Modify panel; its name in its tooltip.
pub(crate) fn small_button(ui: &mut Ui, icon: Icon, label: &str, active: bool, tip: &str) -> Response {
    if ribbon::left_out(label) {
        return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
    }
    let name = label;
    if ribbon::listing() {
        return list_row(ui, icon, label, active, tip);
    }
    if let Some(r) = ribbon::handed_over(ui) {
        return r;
    }
    let (label, tip) = (t(label), t(tip));
    let tip = crate::shortcuts::tip_with_shortcuts(name, tip);
    // A gallery's cell is smaller, so three rows stand where two buttons do (`ribbon::gallery`).
    let (size, side, round) = if ribbon::in_gallery() { (ribbon::GALLERY_CELL, 16.0, 4.0) } else { (vec2(30.0, 25.0), 19.0, 6.0) };
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, active, label));
    let (fill, stroke, ink) = match (active, r.hovered() && enabled) {
        (true, _) => (pal().select_fill, Stroke::new(1.0, pal().accent), pal().accent_ink),
        (false, true) => (pal().hover_fill, Stroke::new(1.0, pal().hover), pal().icon),
        (false, false) => (Color32::TRANSPARENT, Stroke::NONE, if enabled { pal().icon } else { pal().icon.gamma_multiply(0.35) }),
    };
    let stroke = if r.has_focus() { style::focus_ring() } else { stroke };
    ui.painter().rect(rect, round, fill, stroke, StrokeKind::Inside);
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), vec2(side, side)), ink);
    if ribbon::editing_tools() {
        return edit_tool(ui, r, rect, name);
    }
    tooltip(r, &tip)
}

/// A ribbon button in its panel's list: a row of its icon and its name.
fn list_row(ui: &mut Ui, icon: Icon, label: &str, active: bool, tip: &str) -> Response {
    list_row_in(ui, icon, label, active, tip, "", None)
}

/// A row of a ribbon button's drop-down (Wall's, Roof's), as Revit's split buttons list their kinds: the tool's large icon,
/// as the ribbon draws it, beside its name.
fn menu_row(ui: &mut Ui, icon: Icon, label: &str, tip: &str) -> Response {
    let (label, tip) = (t(label).to_string(), t(tip));
    let width = ui.available_width().max(200.0);
    let (rect, r) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, false, &label));
    let p = ui.painter();
    if r.hovered() && enabled {
        p.rect_filled(rect, 6.0, pal().hover_fill);
    }
    if r.has_focus() {
        p.rect_stroke(rect, 6.0, style::focus_ring(), StrokeKind::Inside);
    }
    icons::paint(p, icon, Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), vec2(30.0, 30.0)), pal().icon);
    p.text(rect.left_center() + vec2(46.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), pal().text);
    r.on_hover_text(tip)
}

/// [`list_row`], its icon and name in `own` where it has an ink of its own ([`inked_button`]).
fn list_row_in(ui: &mut Ui, icon: Icon, label: &str, active: bool, tip: &str, context: &str, own: Option<Color32>) -> Response {
    if ribbon::left_out(label) {
        return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
    }
    let name = label;
    let (label, tip) = (if context.is_empty() { t(label) } else { lang::tc(context, label) }.to_string(), t(tip));
    // A panel's list is at least a menu wide; the Tools palette's rows are as wide as its column.
    let width = if ribbon::in_palette() { ui.available_width() } else { ui.available_width().max(200.0) };
    let ac = style::archicad();
    let (rect, r) = ui.allocate_exact_size(vec2(width, if ac { 32.0 } else { 30.0 }), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, active, &label));
    let fill = match (active, r.hovered() && enabled) {
        (true, _) => pal().select_fill,
        (false, true) => pal().hover_fill,
        (false, false) => Color32::TRANSPARENT,
    };
    let p = ui.painter();
    p.rect_filled(rect, if ac { 1.0 } else { 6.0 }, fill);
    if r.has_focus() {
        p.rect_stroke(rect, 6.0, style::focus_ring(), StrokeKind::Inside);
    } else if ac && active {
        p.rect_stroke(rect, 1., Stroke::new(1., pal().hover), StrokeKind::Inside);
    }
    let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.4) };
    let ink = own.unwrap_or(if active { pal().accent_ink } else { pal().icon });
    let paint = if own.is_some() { icons::paint_inked } else { icons::paint };
    paint(
        p,
        icon,
        Rect::from_center_size(rect.left_center() + vec2(18.0, 0.0), if ac { vec2(22., 22.) } else { vec2(16.0, 16.0) }),
        dim(ink),
    );
    let text = own.unwrap_or(if active { pal().accent_ink } else { pal().text });
    p.text(rect.left_center() + vec2(38.0, 0.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), dim(text));
    if ribbon::editing_tools() {
        return edit_tool(ui, r, rect, name);
    }
    tooltip(r, tip)
}

/// In Edit Tools a tool's button or row is a box to tick, what the ribbon or the Tools palette shows: a click ticks or clears it and
/// takes no tool. `name` is its English name, which the settings file keeps.
fn edit_tool(ui: &Ui, r: Response, rect: Rect, name: &str) -> Response {
    let shown = !ribbon::tool_hidden(name);
    let label = t(name);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, shown, label));
    let p = ui.painter();
    if !shown {
        p.rect_filled(rect, 6.0, pal().panel.gamma_multiply(0.7));
    }
    tick(p, Rect::from_min_size(pos2(rect.right() - 15.0, rect.top() + 3.0), vec2(12.0, 12.0)), shown);
    if r.clicked() {
        ribbon::toggle(name);
    }
    ui.interact(rect, r.id.with("edit-tool"), Sense::hover()).on_hover_text(label)
}

/// Edit Tools' box, drawn: filled and ticked for what the window shows, empty for what was taken out.
fn tick(p: &egui::Painter, at: Rect, shown: bool) {
    p.rect(at, 2.0, if shown { pal().accent } else { pal().surface }, Stroke::new(1.0, pal().accent_ink), StrokeKind::Inside);
    if shown {
        let ends = vec![at.left_center() + vec2(2.5, 0.0), at.center_bottom() - vec2(1.0, 3.0), at.right_top() + vec2(-2.5, 3.0)];
        p.line(ends, Stroke::new(1.5, Color32::WHITE));
    }
}

/// Buttons stacked three high in a panel, as Revit's Settings panel stacks them; in the panel's list they are rows like any other.
pub(crate) fn stacked(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        if !ribbon::listing() {
            ui.spacing_mut().item_spacing.y = 2.0;
        }
        add(ui);
    });
}

/// A button stacked three high in a panel (see [`stacked`]): its icon and its name in a row.
pub(crate) fn stacked_button(ui: &mut Ui, icon: Icon, label: &str, active: bool, tip: &str) -> Response {
    if ribbon::left_out(label) {
        return ui.allocate_response(egui::Vec2::ZERO, Sense::hover());
    }
    let name = label;
    if ribbon::listing() {
        return list_row(ui, icon, label, active, tip);
    }
    if let Some(r) = ribbon::handed_over(ui) {
        return r;
    }
    let (label, tip) = (t(label), t(tip));
    let font = FontId::proportional(12.0);
    let width = ui.painter().layout_no_wrap(label.to_string(), font.clone(), pal().text).size().x + 28.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, 16.0), Sense::click());
    let enabled = ui.is_enabled();
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, active, label));
    let fill = match (active, r.hovered() && enabled) {
        (true, _) => pal().select_fill,
        (false, true) => pal().hover_fill,
        (false, false) => Color32::TRANSPARENT,
    };
    let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.4) };
    let (ink, text) = if active { (pal().accent_ink, pal().accent_ink) } else { (pal().icon, pal().text) };
    ui.painter().rect_filled(rect, 3.0, fill);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 3.0, style::focus_ring(), StrokeKind::Inside);
    }
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.left_center() + vec2(10.0, 0.0), vec2(14.0, 14.0)), dim(ink));
    ui.painter().text(rect.left_center() + vec2(22.0, 0.0), Align2::LEFT_CENTER, label, font, dim(text));
    if ribbon::editing_tools() {
        return edit_tool(ui, r, rect, name);
    }
    tooltip(r, tip)
}

/// A small icon button, named for screen readers and tests.
fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let label = t(label);
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let (ink, hover) = style::icon_inks();
    if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, hover);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, style::focus_ring(), StrokeKind::Inside);
    }
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), vec2(18.0, 18.0)), ink);
    r.on_hover_text(label)
}

/// The app bar's AI button: lit while it is `on`, a checkbox to a screen reader, what a click turns on or off.
fn toggle_button(ui: &mut Ui, icon: Icon, label: &str, on: bool, tip: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, label));
    let (ink, hover) = style::icon_inks();
    if on {
        ui.painter().rect_filled(rect, 6.0, pal().accent);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 6.0, hover);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, style::focus_ring(), StrokeKind::Inside);
    }
    icons::paint(ui.painter(), icon, Rect::from_center_size(rect.center(), vec2(18.0, 18.0)), if on { Color32::WHITE } else { ink });
    tooltip(r, tip)
}

/// An undo step as Undo's list names it: what it made (Create Walls) or took away (Delete Door), or else its command.
fn step_name(st: &engine::Step) -> String {
    named(&st.label, &st.made, &st.removed)
}

/// A step named by its label and what it made and took away: Create Walls, Delete Door, or its command.
fn named<C: AsRef<str>>(label: &str, made: &[(C, usize)], removed: &[(C, usize)]) -> String {
    let one = |list: &[(C, usize)]| match list {
        [(c, n)] => Some(lang::category(c.as_ref(), *n > 1)),
        _ => None,
    };
    if let Some(asked) = assistant::step_label(label) {
        return asked;
    }
    let named = match (made, removed) {
        (made, []) if !made.is_empty() => one(made).map(|c| tf("Create {}", &[&c])),
        ([], removed) if !removed.is_empty() => one(removed).map(|c| tf("Delete {}", &[&c])),
        _ => None,
    };
    named.unwrap_or_else(|| t(label).to_string())
}

/// A tab, of the ribbon or of a view. Contextual tabs are green, as Revit's are.
fn tab_button(ui: &mut Ui, label: &str, active: bool, contextual: bool) -> Response {
    tab_button_with(ui, label, active, contextual, Sense::click(), (0.0, 0.0))
}

/// A tab that senses what `sense` says (a view's drags too), `room` px wider on its right for what's drawn in it (a view's ×).
/// `room`: points kept clear left of the label (an icon's) and right of it (a close button's).
fn tab_button_with(ui: &mut Ui, label: &str, active: bool, contextual: bool, sense: Sense, (lead, room): (f32, f32)) -> Response {
    tab_button_tinted(ui, label, active, contextual, sense, (lead, room), None, 24.0)
}

/// How much wider than their labels the ribbon's tabs are, at most and at least, and what lies between two.
const TAB_PAD: (f32, f32) = (16.0, 5.0);
const TAB_GAP: f32 = 2.0;
/// The contextual tab room is always kept for, so that the tabs stay where they are when one comes and goes: a long one's name.
const TAB_KEPT: &str = "Modify | Place Irrigation Pipe";

/// The padding with which tabs of `labels` fit in `room` side by side: they stand closer in a narrow window before any of
/// them scrolls out of sight, so the built-in tabs and a contextual one fit one 1280 points wide.
fn ribbon_tab_pad<'a>(ui: &Ui, labels: impl Iterator<Item = &'a str>, room: f32) -> f32 {
    let (n, wide) = labels.fold((0.0, 0.0), |(n, wide), label| (n + 1.0, wide + TAB_GAP + ribbon_tab_width(ui, label, 0.0)));
    ((room - wide) / f32::max(n, 1.0)).floor().clamp(TAB_PAD.1, TAB_PAD.0)
}

/// A ribbon tab: a pill a little tighter than a view's, `pad` wider than its label.
fn ribbon_tab_button(ui: &mut Ui, label: &str, active: bool, contextual: bool, pad: f32) -> Response {
    // As wide as with the open tab's heavier face, so that opening one moves none of the others.
    let wide = |font| ui.painter().layout_no_wrap(t(label).to_string(), font, pal().text).size().x;
    let heavier = if active { 0.0 } else { (wide(style::semibold(13.0)) - wide(FontId::proportional(13.0))).max(0.0) };
    tab_button_tinted(ui, label, active, contextual, Sense::click(), (0.0, 0.0), None, pad + heavier)
}

/// A tab's pill, `pad` points wider than its label, in `tint` when it has one.
#[allow(clippy::too_many_arguments)]
fn tab_button_tinted(
    ui: &mut Ui,
    label: &str,
    active: bool,
    contextual: bool,
    sense: Sense,
    (lead, room): (f32, f32),
    tint: Option<[u8; 3]>,
    pad: f32,
) -> Response {
    let label = t(label);
    let font = if active { style::semibold(13.0) } else { FontId::proportional(13.0) };
    let size = ui.painter().layout_no_wrap(label.to_string(), font.clone(), pal().text).size();
    let (rect, r) = ui.allocate_exact_size(vec2(size.x + pad + lead + room, 24.0), sense);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
    // A pill: the open tab in the accent's soft tint, a contextual one solid green when open and tinted green when not.
    let (fill, stroke, ink) = if let Some((fill, stroke, ink)) = tabcolors::tint_choice(tint, active, r.hovered()) {
        (fill, stroke, ink)
    } else {
        match (contextual, active, r.hovered()) {
            (true, true, _) => (pal().context, Stroke::NONE, pal().on_context),
            (true, false, _) => (pal().context_fill, Stroke::new(1.0, pal().context.gamma_multiply(0.5)), pal().context),
            (false, true, _) => (pal().select_fill, Stroke::NONE, pal().accent_ink),
            (false, false, true) => (pal().hover_fill, Stroke::NONE, pal().text),
            (false, false, false) => (Color32::TRANSPARENT, Stroke::NONE, pal().text),
        }
    };
    let p = ui.painter();
    let radius = CornerRadius::same(6);
    p.rect(rect, radius, fill, stroke, StrokeKind::Inside);
    if r.has_focus() {
        p.rect_stroke(rect, radius, style::focus_ring(), StrokeKind::Inside);
    }
    p.text(rect.center() + vec2((lead - room) / 2.0, 0.0), Align2::CENTER_CENTER, label, font, ink);
    r
}

/// One tab as the row draws it: its owner and sheet, shown name, width, tint and close label.
struct TabVis {
    tab: projects::OpenTab,
    name: String,
    width: f32,
    active: bool,
    family: Option<String>,
    close_label: String,
    has_close: bool,
    tint: Option<[u8; 3]>,
}

/// What the user did to the tab row this frame, applied by `view_tabs` after the row is drawn.
#[derive(Default)]
struct TabEvents {
    clicked: Option<projects::OpenTab>,
    closed: Option<projects::OpenTab>,
    float: Option<projects::OpenTab>,
    drag: Option<projects::OpenTab>,
    group_toggle: Option<bool>,
    hidden: Option<projects::OpenTab>,
}

/// Draws one view tab: its tinted pill, family icon, close button and right-click menu (with the Group Tabs checkbox).
fn draw_view_tab(ui: &mut Ui, v: &TabVis, grouped_now: bool, events: &mut TabEvents) -> Rect {
    let family = v.family.is_some();
    let sense = if family { Sense::click() } else { Sense::click_and_drag() };
    let lead = if family { 18.0 } else { 0.0 };
    let room = if v.has_close { 18.0 } else { 0.0 };
    let r = if style::archicad() && !family {
        archicad::tab(ui, v.tab.sheet, t(&v.name), v.active, sense, v.has_close, v.tint)
    } else {
        tab_button_tinted(ui, &v.name, v.active, false, sense, (lead, room), v.tint, 24.0)
    };
    let r = if let Some(doc) = &v.family {
        let icon = Rect::from_center_size(pos2(r.rect.left() + 14.0, r.rect.center().y), vec2(14.0, 14.0));
        icons::paint(ui.painter(), Icon::FamilyEditor, icon, if v.active { pal().accent_ink } else { pal().icon });
        r.on_hover_text(tf("Family document: {}", &[doc]))
    } else {
        r
    };
    self_close(ui, v, &r, events);
    if r.clicked() {
        events.clicked = Some(v.tab);
    }
    if r.drag_started() {
        events.drag = Some(v.tab);
    }
    r.context_menu(|ui| {
        let mut grouped = grouped_now;
        if ui.checkbox(&mut grouped, t("Group Tabs")).changed() {
            events.group_toggle = Some(grouped);
        }
        ui.separator();
        if ui.add_enabled(v.has_close && v.family.is_none(), egui::Button::new(t("Float"))).clicked() {
            events.float = Some(v.tab);
        }
        if ui.add_enabled(v.has_close, egui::Button::new(t("Close"))).clicked() {
            events.closed = Some(v.tab);
        }
    });
    r.rect
}

/// The × at a tab's right end, when more than one tab is open.
fn self_close(ui: &mut Ui, v: &TabVis, r: &Response, events: &mut TabEvents) {
    if !v.has_close {
        return;
    }
    let x = Rect::from_center_size(pos2(r.rect.right() - 16.0, r.rect.center().y), vec2(16.0, 16.0));
    let c = ui.interact(x, ui.scope_id().with(("close view", v.tab.owner, v.tab.sheet)), Sense::click());
    c.widget_info(|| WidgetInfo::labeled(Role::Button, true, v.close_label.as_str()));
    if c.hovered() {
        ui.painter().rect_filled(x, 3.0, pal().hover_fill);
    }
    let ink = if c.hovered() || v.active { pal().text } else { pal().muted };
    let d = 3.5;
    for (a, b) in [(vec2(-d, -d), vec2(d, d)), (vec2(-d, d), vec2(d, -d))] {
        ui.painter().line_segment([x.center() + a, x.center() + b], Stroke::new(1.2, ink));
    }
    if c.clicked() {
        events.closed = Some(v.tab);
    }
}

/// One tab in the ribbon's row, as the row measures and draws it.
struct RibbonTabItem {
    tab: Tab,
    /// What the tab's pill reads: a built-in tab's English key (translated by `ribbon_tab_button`), a plugin's manifest name
    /// or the contextual tab's live title.
    label: String,
    /// What the More tabs menu lists: built-ins translated as their pills, a plugin's manifest name as it is.
    menu_label: String,
    /// The room its box takes before the pill in Edit Tools, part of `width`; none otherwise.
    boxed: f32,
    width: f32,
    contextual: bool,
}

/// What `ribbon_tab_box` puts before a tab in Edit Tools: the box and the row's gap after it.
const RIBBON_TAB_BOX: f32 = 16.0;

/// The width of a ribbon tab's pill, matching `ribbon_tab_button`: its label's width in the open tab's face plus `pad`.
fn ribbon_tab_width(ui: &Ui, label: &str, pad: f32) -> f32 {
    let wide = |font| ui.painter().layout_no_wrap(t(label).to_string(), font, pal().text).size().x;
    wide(style::semibold(13.0)).max(wide(FontId::proportional(13.0))) + pad
}

/// The labels of the ribbon tab row's scroll chevrons.
const SCROLL_TABS_LEFT: &str = msg!("Scroll tabs left");
const SCROLL_TABS_RIGHT: &str = msg!("Scroll tabs right");

/// A chevron button at the ribbon tab row's edge, named for screen readers and tests; dimmed and inert at its end.
fn ribbon_scroll_button(ui: &mut Ui, left: bool, label: &str, enabled: bool) -> Response {
    let label = t(label);
    let (rect, r) = ui.allocate_exact_size(vec2(22.0, 24.0), if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let (ink, hover) = style::icon_inks();
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, 6.0, hover);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 6.0, style::focus_ring(), StrokeKind::Inside);
    }
    let ink = if enabled { ink } else { ink.gamma_multiply(0.4) };
    let c = rect.center();
    let pts = if left {
        [pos2(c.x + 2.5, c.y - 5.0), pos2(c.x - 2.5, c.y), pos2(c.x + 2.5, c.y + 5.0)]
    } else {
        [pos2(c.x - 2.5, c.y - 5.0), pos2(c.x + 2.5, c.y), pos2(c.x - 2.5, c.y + 5.0)]
    };
    let stroke = Stroke::new(1.6, ink);
    ui.painter().line_segment([pts[0], pts[1]], stroke);
    ui.painter().line_segment([pts[1], pts[2]], stroke);
    r.on_hover_text(label)
}

/// The ribbon's `•••` button and its menu of the tabs scrolled out of the row's view, in row order; a click chooses one. Its
/// visible text is `•••`, while its accessible name and tooltip are `More tabs`: not `•••`, so it is never mistaken for the view
/// tab row's own `•••`, and not hidden, which is what Edit Tools' boxes make a tab (`tab_taken_out`).
fn ribbon_more_tabs_menu(ui: &mut Ui, tabs: &[(Tab, String)]) -> Option<Tab> {
    let label = t("More tabs");
    let shown = "•••";
    let font = FontId::proportional(13.0);
    let width = ui.painter().layout_no_wrap(shown.to_string(), font.clone(), pal().text).size().x + 24.0;
    let (rect, r) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let (fill, ink) = if r.hovered() { (pal().hover_fill, pal().text) } else { (Color32::TRANSPARENT, pal().text) };
    let p = ui.painter();
    let radius = CornerRadius::same(6);
    p.rect(rect, radius, fill, Stroke::NONE, StrokeKind::Inside);
    if r.has_focus() {
        p.rect_stroke(rect, radius, style::focus_ring(), StrokeKind::Inside);
    }
    p.text(rect.center(), Align2::CENTER_CENTER, shown, font, ink);
    let r = r.on_hover_text(label);
    let mut picked = None;
    egui::Popup::menu(&r).show(|ui| {
        for (tab, name) in tabs {
            if ui.button(name.as_str()).clicked() {
                picked = Some(*tab);
                ui.close();
            }
        }
    });
    picked
}

/// The fake `•••` tab at the row's end: its menu lists the hidden tabs by name; a click brings one forward.
fn draw_fake_tab(ui: &mut Ui, hidden: &[(projects::OpenTab, String)], events: &mut TabEvents) {
    let r = tab_button_tinted(ui, "•••", false, false, Sense::click(), (0.0, 0.0), None, 24.0);
    let r = r.on_hover_text(t("Hidden tabs"));
    egui::Popup::menu(&r).show(|ui| {
        for (tab, name) in hidden {
            if ui.button(name.as_str()).clicked() {
                events.hidden = Some(*tab);
                ui.close();
            }
        }
    });
}

/// How tall a card floating over a view is (its tabs, its view control bar), points.
const FLOATING_CARD: f32 = 30.0;
/// How far up from a family view's foot its view-control bar reaches on one row: its card (35) and the gap under it (7).
const FAMILY_BAR: f32 = 42.0;
/// How tall the Options Bar's card is on one row: its row of fields (24), its margins (3 and 3) and its border (1 and 1). A
/// family view keeps that row, and the gap above it, clear of its drawing.
const OPTIONS_CARD: f32 = 32.0;

/// The ribbon's tabs, in order, with the icon the Tools palette's rail gives each (the contextual tab comes after them).
const TABS: [(Tab, &str, Icon); 17] = [
    (Tab::Architecture, msg!("Architecture"), Icon::Wall),
    (Tab::Structure, msg!("Structure"), Icon::Beam),
    (Tab::Plumbing, msg!("Plumbing"), Icon::Pipe),
    (Tab::Hvac, msg!("HVAC"), Icon::Duct),
    (Tab::Electrical, msg!("Electrical"), Icon::Luminaire),
    (Tab::Lightning, msg!("Lightning Protection"), Icon::DownConductor),
    (Tab::Data, msg!("Data"), Icon::DataOutlet),
    (Tab::Insert, msg!("Insert"), Icon::ImportCad),
    (Tab::Annotate, msg!("Annotate"), Icon::Dimension),
    (Tab::Massing, msg!("Massing"), Icon::Mass),
    (Tab::Site, msg!("Site"), Icon::Toposolid),
    (Tab::Irrigation, msg!("Irrigation"), Icon::Pipe),
    (Tab::Collaborate, msg!("Collaborate"), Icon::Cowork),
    (Tab::View, msg!("View"), Icon::View3D),
    (Tab::Manage, msg!("Manage"), Icon::Settings),
    (Tab::PyAddins, "PyAddins", Icon::Script),
    (Tab::Modify, "Modify", Icon::Modify),
];

/// The panels each built-in tab draws, for the preset editor: a panel's key is `tab:<tab>/<panel>` (`ТЗ-019`). `ribbon::panel`
/// keeps what it draws, and these make the list complete before a tab is opened. A panel a tool, a script or a plugin adds still
/// comes from the drawing; `Tab::Modify` lists the panels it always draws, the tool in hand adding the rest.
const PANELS: [(Tab, &[&str]); 17] = [
    (Tab::Architecture, &["Select", "Build", "Circulation", "Room & Area", "Opening", "Datum"]),
    (Tab::Structure, &["Select", "Structure", "Reinforcement", "Quantities", "Framing", "Foundation"]),
    (Tab::Plumbing, &["Select", "Plumbing & Piping"]),
    (Tab::Hvac, &["Select", "Ducts", "Supports"]),
    (Tab::Electrical, &["Select", "Electrical", "Symbols", "Conduit & Wire"]),
    (Tab::Lightning, &["Select", "Capture & Descent", "Earthing"]),
    (Tab::Data, &["Select", "Outlets & Equipment", "Cabling"]),
    (Tab::Insert, &["Link", "Import"]),
    (Tab::Annotate, &["Select", "Dimension", "Detail", "Region", "Text", "Measure", "Tag", "Symbols"]),
    (Tab::Massing, &["Conceptual Mass", "Model by Face"]),
    (Tab::Site, &["Model Site", "Modify Site", "Surface", "Landscape", "Context"]),
    (Tab::Irrigation, &["Select", "Pipes", "Sprinklers", "Zones"]),
    (Tab::Collaborate, &["Work Together"]),
    (Tab::View, &["Graphics", "Create", "Sheet Composition", "Windows"]),
    (Tab::Manage, &["Settings", "Inquiry", "Phasing", "Design Options", "Macros"]),
    (Tab::PyAddins, &["Scripts", "Run"]),
    (Tab::Modify, &["Select", "Properties", "Clipboard"]),
];

/// Adds one panel to its tab's group, keeping the order tabs and the panels in them are met, and every key once: what
/// `BimApp::panel_groups` builds the panels menu and the preset editor from.
fn add_panel(groups: &mut Vec<(String, Vec<String>)>, seen: &mut BTreeSet<String>, tab: &str, panel: &str) {
    let key = format!("tab:{tab}/{panel}");
    if !seen.insert(key) {
        return;
    }
    match groups.iter_mut().find(|(name, _)| name == tab) {
        Some((_, panels)) => panels.push(panel.to_string()),
        None => groups.push((tab.to_string(), vec![panel.to_string()])),
    }
}

/// A tab on the Tools palette's rail: its icon, lit while it is open; its name for screen readers and in its tooltip.
fn rail_button(ui: &mut Ui, icon: Icon, label: &str, open: bool) -> Response {
    let label = t(label);
    let (rect, r) = ui.allocate_exact_size(vec2(32.0, 30.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, open, label));
    let (fill, ink) = match (open, r.hovered()) {
        (true, _) => (pal().select_fill, pal().accent_ink),
        (false, true) => (pal().hover_fill, pal().icon),
        (false, false) => (Color32::TRANSPARENT, pal().icon),
    };
    let p = ui.painter();
    p.rect_filled(rect, 6.0, fill);
    if r.has_focus() {
        p.rect_stroke(rect, 6.0, style::focus_ring(), StrokeKind::Inside);
    }
    icons::paint(p, icon, Rect::from_center_size(rect.center(), vec2(19.0, 19.0)), ink);
    r.on_hover_text(label)
}

/// The ribbon's name for the Wall tool drawing a curtain wall type.
const CURTAIN_TOOL: &str = msg!("Curtain Wall");
/// Wall: Sweep, which Revit keeps under the Wall button: in the Build panel's list and the palette, where the ribbon has no
/// width to spare for it.
const SWEEP_TOOL: &str = msg!("Wall: Sweep");
const REVEAL_TOOL: &str = msg!("Wall: Reveal");
const REVEAL_TIP: &str =
    msg!("Wall: Reveal: in a 3D view, a section or an elevation, click a wall to cut a groove along it with a profile");
const BY_FACE_TOOL: &str = msg!("Roof by Face");
const BY_FACE_TIP: &str = msg!("Roof by Face (RB): a roof on the selected masses' top faces");
const FASCIA_TOOL: &str = msg!("Roof: Fascia");
const FASCIA_TIP: &str =
    msg!("Roof: Fascia: in a 3D view, click a roof's eaves and gable edges to run a profile along them under the deck; corners mitre");
const GUTTER_TOOL: &str = msg!("Roof: Gutter");
const GUTTER_TIP: &str =
    msg!("Roof: Gutter: in a 3D view, click a roof's eave edge or a fascia's edge to hang a profile on it; corners mitre");
const SOFFIT_TOOL: &str = msg!("Roof: Soffit");
/// Said in the box over the view, as other refusals are, not only in the status bar, when the tool starts where it can't sketch.
const SOFFIT_IN_PLAN: &str = msg!("Roof: Soffit sketches in a floor plan or a ceiling plan: open one from the Project Browser.");
const SOFFIT_TIP: &str =
    msg!("Roof: Soffit: sketch the soffit under the eaves in a plan, picking the roof's edges and the walls' faces; its lines follow them");
/// Where the Type Elevation tool works: its grey button's tip, and what a click anywhere else says.
const LEGEND_IN_DRAFTING: &str = msg!(
    "Type Elevation draws the front of one door or window type in a drafting view. Make a drafting view with View > Create > Drafting View, or open one from the Project Browser."
);
const DOWNSPOUT_TOOL: &str = msg!("Roof: Downspout");
const DOWNSPOUT_TIP: &str =
    msg!("Roof: Downspout: in a 3D view, click a gutter to run a pipe from it back to the wall and down to the ground");
const FOOTPRINT_TOOL: &str = msg!("Roof by Footprint");
const EXTRUSION_TOOL: &str = msg!("Roof by Extrusion");

/// What Join Roofs and Unjoin Roofs ask for with none or several roofs selected.
const ONE_ROOF: &str = msg!("Select one roof: the one that runs into another");
/// Why the current host, or a host farther along the chain, cannot run back into this roof.
const ROOF_JOIN_CYCLE: &str = msg!("That roof already runs into the selected roof, directly or through other roofs. Choose another roof.");

/// What Annotation Crop does, on its button and its row in Properties.
pub(crate) const ANNOTATION_CROP_TIP: &str = msg!(
    "Annotation Crop: show only the notes, tags and dimensions in the crop region and the margins round it; off, the crop cuts the model alone"
);

/// Said when annotation was placed where the view hides it.
pub(crate) const ANNOTATION_HIDDEN: &str =
    msg!("This view's annotation crop hides what you placed: drag its round handles out, or turn Annotation Crop off.");

/// What an annotation crop's margin is, on its rows in Properties.
pub(crate) const ANNOTATION_MARGIN_TIP: &str =
    msg!("Annotation margin: how far past this side of the crop region notes still show, measured on paper, whatever the view's scale");

impl BimApp {
    pub fn new(session: Session) -> BimApp {
        let first = Sheet::Plan(session.model.levels().first().map_or(0, |(id, _)| *id));
        let units = session.model.units;
        let mut app = BimApp {
            project: session.model.uid,
            autosave: autosave::State::default(),
            session,
            os_events: None,
            own_title_bar: false,
            system_title_bar: false,
            classification: None,
            sheet: first,
            tool: Tool::Modify,
            selection: Vec::new(),
            status: Status::default(),
            chain_note: None,
            note_clock: status::NoteClock::default(),
            views: vec![first],
            front: first,
            floating: Vec::new(),
            forwarded: Vec::new(),
            arrange: dock::Arrange::Tabs,
            views_rect: Rect::NOTHING,
            placements: Vec::new(),
            tab_pane: Rect::NOTHING,
            passive: false,
            through: None,
            surround: onsheet::Surround::default(),
            pending_pick: None,
            schedule_views: HashMap::new(),
            pictures: Default::default(),
            clipboard_picture: pictures::reader(),
            schedule_rows: Vec::new(),
            docking: dock::Docking::default(),
            ac: archicad::Workspace::default(),
            dragging: None,
            drop_headers: Vec::new(),
            tab_bar: Rect::NOTHING,
            tabs_foot: f32::NEG_INFINITY,
            family_bar_top: f32::INFINITY,
            family_bar_cover: FAMILY_BAR,
            tab_rects: Vec::new(),
            work: Rect::ZERO,
            pointer: Pos2::ZERO,
            grab: egui::Vec2::ZERO,
            ribbon_min: false,
            ribbon_scroll: 0.0,
            compact: false,
            round_windows: false,
            profile: style::Profile::default(),
            scheme: style::Scheme::default(),
            accent: None,
            panel_colour: None,
            canvas_colour: None,
            text_colour: None,
            palette_filter: None,
            palette_json: RefCell::new(None),
            ribbon_peek: false,
            scan_contrast: footer::HIGH_CONTRAST,
            scan_memory_mb: None,
            scan_points: None,
            background_grid_dialog: None,
            stair_dialog: None,
            tag_drawn_dialog: None,
            underlay: Default::default(),
            underlay_dialog: None,
            underlay_edit: None,
            underlay_color: None,
            underlay_error: None,
            grid_snapping: false,
            guide_style: style::GuideStyle::default(),
            compressed_save: false,
            favorite_parameters: Default::default(),
            picking_favorites: false,
            rows_drawn: Default::default(),
            rows_category: String::new(),
            favorites_headed: false,
            cut_fills_3d: true,
            house_colours: Default::default(),
            house_colours_open: false,
            tab_colors: Default::default(),
            tab_colors_open: false,
            gizmos: Default::default(),
            select_by_face: true,
            drag_on_selection: false,
            wall_witnesses: bimcraft_core::placing::Habit::default(),
            orbit_modifier: crate::orbit::OrbitModifier::default(),
            two_fingers: scrolling::TwoFingers::default(),
            double_click: double_click::Edits::default(),
            select_pinned: true,
            show_origin: true,
            show_view_name: true,
            tool_symbol: true,
            show_animated_splash: false,
            splash_started: None,
            pointer_shown: None,
            pointer_pictures: cursor::image::Pictures::default(),
            show_units: true,
            ribbon_bottom: Pos2::ZERO,
            settings_page: None,
            find: None,
            discipline: presets::Discipline::default(),
            tabs_hidden: BTreeSet::new(),
            tools_hidden: BTreeSet::new(),
            panels_hidden: BTreeSet::new(),
            panel_keys: BTreeSet::new(),
            editing_tools: false,
            presets: Vec::new(),
            active_preset: None,
            preset_editor: None,
            preset_name: String::new(),
            preset_note: None,
            welcome: None,
            settings_path: None,
            settings_kept: None,
            window: window::Tracker::default(),
            theme_wanted: None,
            light_canvas: false,
            dark_sheets: false,
            railing_section_detail: false,
            tab: Tab::Architecture,
            back: Tab::Architecture,
            types: BTreeMap::new(),
            opening_families: BTreeMap::new(),
            wall_top: None,
            wall_height: units.length(3000.0),
            column_top: None,
            column_height: units.length(3000.0),
            floor_structural: false,
            pick_core: true,
            dim_prefer: bimcraft_core::dims::Prefer::default(),
            pick_offset: String::new(),
            pick_flip: false,
            pick_lock: true,
            pick_slope: true,
            outline_side: crate::sketch::OutlineSide::Interior,
            outline_core: true,
            outline_offset: String::new(),
            outline_flip: false,
            outline_pending: false,
            outline_walls: BTreeSet::new(),
            sketch_line_chain: None,
            run_justify: Justify::Top,
            beam_offset: units.length(0.0),
            truss_plies: "1".into(),
            truss_lay: truss_ui::Lay::default(),
            truss_spacing: String::new(),
            truss_here: None,
            run_kept: BTreeMap::new(),
            run_loaded: "beam",
            footing_thickness: units.length(400.0),
            footing_top: units.length(0.0),
            stair_width: units.length(STAIR_WIDTH),
            stair_winders: 0,
            stair_shape: StairShape::Straight,
            stair_landing: false,
            stair_kinds: Vec::new(),
            stair_clockwise: false,
            stair_top: None,
            stair_height: units.length(bimcraft_core::model::DEFAULT_HEIGHT),
            stair_multistorey: false,
            stair_lock_going: true,
            stair_from_top: false,
            stair_riser: String::new(),
            stair_tread: String::new(),
            stair_offer: std::cell::Cell::new(None),
            stair_line: Default::default(),
            stair_offset: units.length(0.0),
            roof_slope: "30".into(),
            scale_text: String::new(),
            roof_overhang: units.length(500.0),
            roof_gable: false,
            roof_shed: false,
            dormer_width: units.length(1600.0),
            dormer_height: units.length(1200.0),
            dormer_window: true,
            dormer_cut: Default::default(),
            aligning: Default::default(),
            railings: true,
            railing_wall: None,
            railing_middle: None,
            ramp_top: Some(None),
            ramp_height: units.length(600.0),
            ramp_width: units.length(bimcraft_core::codes::library_rules::<bimcraft_core::codes::checks::RampRules>().width),
            ramp_slope: "8.33".into(),
            ramp_shape: RampShape::Straight,
            ramp_landing: false,
            ramp_kinds: Vec::new(),
            ramp_clockwise: false,
            ramp_line: Default::default(),
            slope_unit: SlopeUnit::Percent,
            ceiling_height: units.length(CEILING_HEIGHT),
            soffit_offset: units.length(0.0),
            soffit_typed: false,
            soffit_eave: None,
            floor_slope: "5".into(),
            ceiling_slopes: ceilingslopes::Fields::of(Default::default()),
            shape_z: String::new(),
            shape_base: crate::shape::Base::default(),
            shape_along: true,
            shape_offset: "0".into(),
            shape_grip: None,
            shape_preview: None,
            shape_cache: shape::ShapeCache::default(),
            shape_label_edit: None,
            shape_picked: Vec::new(),
            shape_label_rects: Vec::new(),
            shaft_top: None,
            shaft_height: units.length(3000.0),
            mass_top: None,
            mass_height: units.length(3000.0),
            camera_eye_height: units.length(1600.0),
            camera_target_height: units.length(1200.0),
            camera_lens: "35".into(),
            chain: true,
            wall_location: Location::Centre,
            attach_base: false,
            thin: false,
            constrain: false,
            multiple: false,
            angle: String::new(),
            rotate_copy: false,
            mirror_copy: true,
            offset: units.length(1000.0),
            offset_copy: true,
            tag_leader: false,
            tag_orientation: None,
            tag_label: String::new(),
            note_text: String::new(),
            note_leader: false,
            note_leader_kind: LeaderKind::Straight,
            note_arrow: None,
            note_edit: None,
            note_grip: None,
            note_grips_at: Vec::new(),
            note_clipboard: if cfg!(test) { |_| None } else { notes::system_clipboard },
            note_layouts: Vec::new(),
            note_model: None,
            note_action: None,
            table_edit: None,
            instance_layers_asked: None,
            ceiling_composition_dialog: None,
            floor_composition_dialog: None,
            wall_composition_dialog: None,
            member_composition_dialog: None,
            text_type_dialog: None,
            viewport_type_dialog: None,
            text_types_dialog: None,
            dimension_type_dialog: None,
            spot_type_dialog: None,
            spot_elevation_type_dialog: None,
            level_type_dialog: None,
            tag_type_dialog: None,
            tag_all_dialog: None,
            keynote_dialog: None,
            keynote_note: None,
            keynote_whole: false,
            tag_spot: RefCell::new(None),
            section_type_dialog: None,
            elevation_type_dialog: None,
            spot_grip: None,
            tag_grip: None,
            image_grip: None,
            scope_box_grip: None,
            revision_cloud_grip: None,
            array_grip: None,
            pdf_page_box: None,
            curtain_editor: None,
            railing_editor: None,
            railing_hosts: None,
            go_to_view: None,
            curtain_part: None,
            pattern_picked: None,
            pattern_slope: None,
            align_locks: false,
            curtain_opening_pick: None,
            curtain_wall_pick: None,
            railing_part: None,
            railing_landings: None,
            railing_post_at: None,
            curtain_more: Vec::new(),
            curtain_hover: None,
            curtain_aim: None,
            framing_member: None,
            framing_aim: None,
            member_face_lit: None,
            curtain_segment_hover: None,
            curtain_laid: Default::default(),
            curtain_seen: None,
            curtain_known: Default::default(),
            curtain_asking: Default::default(),
            grid_type_dialog: None,
            dimension_text_dialog: None,
            line_style: String::new(),
            linework_style: String::new(),
            group_type: String::new(),
            model_group_type: String::new(),
            group_flexible: false,
            group_split: None,
            group_pick: None,
            group_conflict: None,
            repeat_spacing: "200".into(),
            line_chain: true,
            drawing: draw::Drawing::default(),
            units,
            lang: Lang::English,
            font_finder: lang::cjk_fonts,
            typed_length: String::new(),
            dim_edit: None,
            over_dimension_control: false,
            dim_edit_escaped: false,
            dimension_refs_edit: None,
            dimensions_lost: Vec::new(),
            dimension_segment: None,
            dimension_segment_hover: None,
            dimension_reference_hover: None,
            dimension_reference_preview: None,
            temporary: HashMap::new(),
            shadow: None,
            linked_3d: None,
            link_dialog: false,
            cloud_dialog: false,
            cloud_box: None,
            cloud_reading: None,
            index_delete: None,
            index_offer: None,
            index_queue: Vec::new(),
            cad_dialog: None,
            cad_box: None,
            link_box: None,
            tab_cycle: false,
            face_cycle: false,
            project_tab: Default::default(),
            held: Vec::new(),
            last_frame_time: None,
            frame_input: false,
            show_shortcuts: false,
            shortcuts: shortcuts::Shortcuts::default(),
            shortcuts_dialog: shortcuts::ShortcutsDialog::default(),
            shortcut_presets: Vec::new(),
            active_shortcut_preset: None,
            angle_edit: None,
            snaps: Snaps::default(),
            wall_end_drag: Default::default(),
            show_snaps: false,
            snap_once: None,
            from_snap: None,
            place_anchor: canvas::Anchor::Centre,
            measured: None,
            options_rect: Rect::NOTHING,
            canvas: Box::default(),
            bench: None,
            frames: None,
            frame_limit: pacing::Limit::Auto,
            software_adapter: None,
            draw_on: software::Drawing::Auto,
            drawn_on_processor: None,
            orbit: Box::default(),
            active_3d: None,
            card: gpu::Card::default(),
            cut: section::Cut::default(),
            panes: HashMap::new(),
            drafted: Default::default(),
            minimap: minimap::Minimap::default(),
            paper: paper::Papers::default(),
            edit: None,
            property_picture: Default::default(),
            property_notes: HashMap::new(),
            new_level: (String::new(), String::new()),
            typed: String::new(),
            typed_at: 0.0,
            pending: None,
            roof_slope_dialog: None,
            roof_edge_edit: None,
            discard_open: false,
            deleting_rooms: None,
            type_dialog: None,
            materials_dialog: None,
            key_tables_dialog: None,
            keynotes_dialog: None,
            family_dialog: None,
            favorites_dialog: None,
            library_files: Vec::new(),
            library_shown: None,
            asset_source: None,
            families: Vec::new(),
            next_doc: 1,
            projects: Vec::new(),
            project_seq: 0,
            own_blank: true,
            next_open_seq: 1,
            tabs: vec![projects::OpenTab { owner: projects::TabOwner::Project(0), sheet: first }],
            tab_groups: false,
            tab_drag_owner: None,
            pending_family_load: None,
            quit_discarded: std::collections::BTreeSet::new(),
            doc_closing: None,
            after_documents: None,
            new_family_dialog: None,
            new_profile_template: editor::PROFILE_TEMPLATES[0],
            family_from_home: false,
            family_loading: None,
            family_decided: None,
            favorites_path: None,
            recent: recent::Recent::default(),
            recent_path: None,
            templates: project_templates::Templates::default(),
            templates_path: None,
            new_project_popup: false,
            new_project_focus: false,
            template_picked: None,
            home: start::Home::default(),
            paint_material: String::new(),
            parameter_manager: None,
            schedule_dialog: None,
            vg_dialog: None,
            filters_dialog: None,
            templates_dialog: None,
            phasing_dialog: None,
            display_dialog: None,
            background_dialog: None,
            view_range_dialog: None,
            halftone_dialog: None,
            routing: Default::default(),
            project_info_dialog: None,
            project_units: None,
            reinforce_dialog: None,
            framing_dialog: None,
            steel_dialog: None,
            schedule_text: None,
            schedule_review: None,
            schedule_dialogs: Default::default(),
            schedule_tab: Default::default(),
            room_to_place: None,
            detail_dialog: None,
            reinforce_kept: BTreeMap::new(),
            panel_slot: None,
            line_weights_dialog: None,
            object_styles_dialog: None,
            line_styles_dialog: None,
            select_title_block: None,
            areas: areas::AreaTools::default(),
            fill_patterns_dialog: None,
            sketch: None,
            mode_width: 0.0,
            standards_dialog: None,
            codes_dialog: None,
            plants_dialog: None,
            plant_pictures: false,
            code_findings: None,
            plugins: bimcraft_plugin::Plugins::empty(),
            plugin_tabs: Vec::new(),
            plugins_dialog: false,
            site: Box::default(),
            plugin_report: None,
            plugin_update_prompt: None,
            plugin_pick: None,
            plugin_panel_states: std::collections::BTreeMap::new(),
            plugin_forms: std::collections::BTreeMap::new(),
            plugin_form_open: None,
            plugins_job: None,
            coordinates_dialog: None,
            survey_moves: bimcraft_core::coordinates::Move::Point,
            options_dialog: None,
            purge_dialog: None,
            tag_check: None,
            guard_check: None,
            manage_links: None,
            coordination: None,
            asset_manager: None,
            family_browser: None,
            place_loaded: None,
            family_files: None,
            find_replace: None,
            spelling: None,
            select_by_id: None,
            curtain_location: None,
            run_script: None,
            work_plane: None,
            show_work_plane: false,
            ids_of_selection: None,
            selections: Default::default(),
            selection_history: false,
            selections_kept: selection_history::KEPT,
            selection_filter: None,
            copied: None,
            clip_text: None,
            pasting: None,
            paste_asked: None,
            clip_request: None,
            menu_at: None,
            paste_point: None,
            dropped: None,
            copied_picture: None,
            family_clip: None,
            paste_choose: None,
            duplicate_dialog: None,
            duplicate_include: bimcraft_core::duplicate::Include::ALL,
            overrides_held: None,
            view_overrides_held: None,
            paste_multiple: false,
            paste_overrides: false,
            paste_where: None,
            scaling: scale::Options { percent: "100".into(), ..Default::default() },
            arraying: array::Options::default(),
            active_option: None,
            drawn_as: None,
            new_schedule: None,
            new_schedule_after: None,
            schedule_notes: Vec::new(),
            graphic_legend_category: "door".into(),
            graphic_legend_type: None,
            new_takeoff: None,
            component: None,
            component_angle: 0.0,
            opening_flip_hand: false,
            rehost: None,
            window_flip_facing: false,
            sweep_pick: None,
            mode_shown: 0,
            fascia_current: None,
            fascia_gable: Default::default(),
            gutter_current: None,
            sweep_vertical: false,
            sweep_sel: None,
            section_box_sel: None,
            fascia_sel: None,
            gutter_sel: None,
            sweep_return: Default::default(),
            sweep_angle_text: "90.00°".into(),
            sweep_lock: None,
            recent_tools: Vec::new(),
            reveal: Default::default(),
            adaptive_clicks: Vec::new(),
            detail_start: None,
            adaptive_grip: None,
            placement_plane: None,
            place_on_face: false,
            place_on_ground: true,
            rotate_after: false,
            collapsed: BTreeSet::new(),
            collapse_keys: Vec::new(),
            headed: Vec::new(),
            view_rect: Rect::ZERO,
            pane: Rect::ZERO,
            browser_tab: browser::Tab::All,
            browser_find: String::new(),
            closing: false,
            title: String::new(),
            styled: false,
            updates: None,
            assistant: assistant::State::default(),
            space_mouse: None,
            revit: None,
            control: None,
            agents: control::Agents::default(),
            cowork: None,
            central: None,
            cowork_prefs: cowork::Prefs::default(),
            cowork_dialog: None,
            cowork_seen: cowork::Seen::default(),
            cowork_ai: cowork::Ai::default(),
            cowork_quit: None,
            pyaddins: pyaddins::PyAddins::default(),
            revit_job: None,
            opening: None,
            swapping: swap::Swapping::default(),
            export_dialog: None,
            print_sets: None,
            revisions: None,
            sheet_revisions: None,
            publisher: None,
            name_set: None,
            browser_picked: Vec::new(),
            browser_sel: Vec::new(),
            browser_anchor: None,
            browser_focus: false,
            browser_rows: Vec::new(),
            browser_cursor: 0,
            browser_rect: Rect::ZERO,
            browser_ren: None,
            browser_edit: None,
            browser_fold: None,
            browser_org: None,
            browser_reveal: None,
            browser_scroll: false,
            export_job: None,
            export_format: None,
            export_last: Default::default(),
            spooler: std::sync::Arc::new(export::print::System),
            opens: Vec::new(),
            dialog: None,
            dialog_requests: Vec::new(),
            in_frame: false,
            revit_report: None,
        };
        shortcuts::publish(&app.shortcuts);
        // A new window has no plugin palettes until its plugins are read: the registry is the thread's, and a test may
        // have left one there.
        crate::dock::set_plugin_palettes(&[]);
        // A project opens on its starting view, framed as it was made one (`starting_view.rs`).
        app.apply_starting_view();
        app
    }

    /// Whether the model changed since it was last opened or saved: the session's own answer, so the window and MCP agree.
    pub fn dirty(&self) -> bool {
        self.session.dirty()
    }

    /// Where model point `p` shows on screen, on the plan drawn last.
    pub fn screen(&self, p: P2) -> Pos2 {
        self.canvas.screen(p)
    }

    /// What comes from outside the window, done once a pass: agents' requests, the Co-Work session's, the assistant's replies.
    /// `logic` calls it, which runs while the window is minimised too, so a host keeps answering its guests; `show` calls it as
    /// well, for the tests that drive `show` alone (in the window it finds nothing left by then).
    pub(crate) fn pump(&mut self, ctx: &Context) {
        // What agents asked of the project comes before the tidying, which puts right what a command left stale.
        self.answer_agents(ctx);
        self.poll_pyaddins(ctx);
        self.pump_cowork(ctx);
        // A project put in the session's place under the window (the control port turns an agent's New and Open away, but a
        // script or an embedder may do them, and joining a Co-Work session puts the host's there) starts it over, as File > New
        // does: its sketch and dialogs were of the old one, and it gets a recovery copy of its own. (The old one's stays until
        // that is written: nobody was asked about its changes.)
        if self.session.model.uid != self.project {
            self.reopened();
            self.autosave_document();
        }
        // After that check: a reply that came as the project was replaced is not for the new one (`State::project_replaced`).
        self.poll_assistant(ctx);
        self.keep_rehost();
    }

    /// Run a command; when it fails, say why.
    fn run(&mut self, id: &str, params: Value) -> Option<Value> {
        if self.roof_edge_edit.is_some() && matches!(id, "undo" | "redo") {
            self.status = Status {
                text: t("Apply or cancel the pending roof pitch edits before using Undo or Redo.").into(),
                error: false,
                folders: Vec::new(),
            };
            return None;
        }
        match self.exec(id, &params) {
            Ok(v) => {
                let here = match self.sheet {
                    Sheet::Plan(id) | Sheet::Ceiling(id) => Some(id),
                    _ => None,
                };
                let left = areas::left_behind(&self.session.model, &v);
                let said = left.or_else(|| self.retagged(&v)).or_else(|| tagdrawn::told(&self.session.model, &v, here));
                // Downspouts the command left other than as asked, or as they were: into their wall, or straight down; and the
                // patterns it unlocked.
                let notes = v["downspouts"].as_array().into_iter().flatten();
                let notes = notes.filter_map(|d| Some(tf("Downspout {}: {}", &[&d["id"].as_u64()?.to_string(), d["note"].as_str()?])));
                let text = said
                    .into_iter()
                    .chain(notes.take(4))
                    .chain(truss_ui::notes(&v).take(4))
                    .chain(pattern_pick::unlocked(&self.session.model, &v))
                    .chain(self.annotation_hidden(id, &params, &v).then(|| t(ANNOTATION_HIDDEN).to_string()))
                    .collect::<Vec<_>>()
                    .join("\n");
                self.status = Status { text, error: false, folders: Vec::new() };
                Some(v)
            }
            // A group conflict is asked about in its own dialog (`group_conflict_window`), not said again in the corner.
            Err(e) if self.group_conflict.is_some() && bimcraft_core::groups::is_conflict(&e) => None,
            Err(e) => {
                self.status = Status { text: e, error: true, folders: Vec::new() };
                None
            }
        }
    }

    /// What a command's reply says of the tags that lost what they named and name something else now.
    fn retagged(&self, reply: &Value) -> Option<String> {
        match reply["retagged"].as_array()?.as_slice() {
            [] => None,
            [one] => self.names_now(one["element"].as_u64()? as Id),
            many => Some(tf("{} tags now name what is there instead.", &[&many.len().to_string()])),
        }
    }

    /// The status line for a tag that names element `id` now.
    pub(crate) fn names_now(&self, id: Id) -> Option<String> {
        let e = self.session.model.elements.get(id)?;
        Some(tf("The tag now names {}.", &[&format!("{} {id}", classification::category_label(e.category()))]))
    }

    /// Whether command `id`, run with `params` to `result`, put annotation where the open view's annotation crop hides it.
    fn annotation_hidden(&self, id: &str, params: &Value, result: &Value) -> bool {
        const PLACES: [&str; 9] =
            ["text", "annotation", "tag", "dimension", "spot", "spot_slope", "spot_coordinate", "north_arrow", "move"];
        let (true, Sheet::Plan(view) | Sheet::Section(view)) = (PLACES.contains(&id), self.sheet) else { return false };
        let made = if id == "move" { params } else { result };
        let many = made["ids"].as_array().into_iter().flatten().take(64);
        many.chain(made.get("id")).filter_map(Value::as_u64).any(|e| bimcraft_core::annotation_crop::hides(&self.session.model, view, e))
    }

    /// Run a command on the project, in the view's phase and option: the one way the interface changes it, so that a Co-Work
    /// guest's commands can go to the host (COWORK-PLAN.md). A test reads the sources for any other.
    /// The dialog open that changes the whole project, by its name, which a Co-Work session's others see while it has the
    /// project for a moment.
    pub(crate) fn project_wide_dialog(&self) -> Option<&'static str> {
        [
            (self.object_styles_dialog.is_some(), "Object Styles"),
            (self.line_weights_dialog.is_some(), "Line Weights"),
            (self.line_styles_dialog.is_some(), "Line Styles"),
            (self.fill_patterns_dialog.is_some(), "Fill Patterns"),
            (self.text_types_dialog.is_some(), "Text Types"),
            (self.materials_dialog.is_some(), "Materials"),
            (self.parameter_manager.is_some(), "Project Parameters"),
            (self.key_tables_dialog.is_some(), "Key Tables"),
            (self.phasing_dialog.is_some(), "Phasing"),
            (self.options_dialog.is_some(), "Design Options"),
            (self.project_info_dialog.is_some(), "Project Information"),
            (self.purge_dialog.is_some(), "Purge Unused"),
            (self.standards_dialog.is_some(), "Technical Standards"),
            (self.codes_dialog.is_some(), "Building Codes"),
            (self.plants_dialog.is_some(), "Plant Database"),
        ]
        .into_iter()
        .find_map(|(open, name)| open.then_some(name))
    }

    pub(crate) fn exec(&mut self, id: &str, params: &Value) -> Result<Value, String> {
        self.made_in();
        let params = &self.in_ceiling(id, params);
        let result = match (&mut self.cowork, &mut self.central) {
            (Some(cowork::Live::Guest(joined)), _) => joined.exec(&mut self.session, id, params),
            (None, Some(project)) => project.exec(&mut self.session, id, params),
            _ => self.session.execute(id, params),
        };
        if let (Err(e), true) = (&result, matches!(id, "undo" | "redo")) {
            self.light_refused(e);
        }
        // A mark names what stood when it was made: undo or redo can take that away or move it.
        if matches!(id, "undo" | "redo") && result.is_ok() {
            self.canvas.guides_reset();
        }
        // A change that would break a group from inside: the window asks what to do (Ungroup, Create New Type, Cancel).
        if let Err(e) = &result {
            self.conflict_refused(id, params, e);
        }
        // The core renames and drops the option with its set.
        self.active_option = self.session.option.clone();
        self.renovation_ran(id, params, &result);
        if let Ok(v) = &result {
            self.note_dimensions_lost(id, v);
        }
        result
    }

    /// Command `id`'s `params` as the view on screen makes them: one that makes annotation, run in a ceiling plan, makes it in
    /// the ceiling plan rather than its floor plan (`ceiling`), unless it changes an element (`id`).
    fn in_ceiling<'a>(&self, id: &str, params: &'a Value) -> std::borrow::Cow<'a, Value> {
        if !matches!(self.sheet, Sheet::Ceiling(_)) || !CEILING_ANNOTATION.contains(&id) || params.get("id").is_some() {
            return std::borrow::Cow::Borrowed(params);
        }
        let mut p = params.clone();
        if let Some(o) = p.as_object_mut() {
            o.insert("ceiling".into(), Value::Bool(true));
        }
        std::borrow::Cow::Owned(p)
    }

    /// Several commands as one undo step named `label`, all or nothing: what each gave, or the error.
    pub(crate) fn exec_batch(&mut self, label: &str, commands: &[(&str, Value)]) -> Result<Vec<Value>, String> {
        self.made_in();
        let commands: Vec<(&str, Value)> = commands.iter().map(|(c, p)| (*c, self.in_ceiling(c, p).into_owned())).collect();
        let commands = commands.as_slice();
        let result = match (&mut self.cowork, &mut self.central) {
            (Some(cowork::Live::Guest(joined)), _) => joined.batch(&mut self.session, label, commands),
            (None, Some(project)) => project.batch(&mut self.session, label, commands),
            _ => self.session.transaction(label, |s| commands.iter().map(|(c, p)| s.execute(c, p)).collect()),
        };
        self.active_option = self.session.option.clone();
        result
    }

    /// What OK or Apply of a type's properties does, one undo step: `edit`, the type changed, and `assign`, the elements the
    /// dialog was opened for given it. All or nothing, so on an error the dialog still has everything to do.
    pub(crate) fn exec_type(&mut self, edit: Option<(&str, Value)>, assign: Option<(&str, Value)>) -> Result<(), String> {
        match (edit, assign) {
            (Some(edit), Some(assign)) => {
                let result = self.exec_batch("Type Properties", &[edit, assign.clone()]);
                // A change that would break a group: the window asks what to do, as for a command alone.
                if let Err(e) = &result {
                    self.conflict_refused(assign.0, &assign.1, e);
                }
                result.map(|_| ())
            }
            (Some((id, params)), None) | (None, Some((id, params))) => self.exec(id, &params).map(|_| ()),
            (None, None) => Ok(()),
        }
    }

    /// A script as one undo step, `Script`: on a guest's window the host runs it.
    pub(crate) fn exec_script(&mut self, text: &str) -> Result<Vec<Value>, String> {
        self.made_in();
        let result = match (&mut self.cowork, &mut self.central) {
            (Some(cowork::Live::Guest(joined)), _) => joined.script(&mut self.session, text),
            (None, Some(project)) => project.script(&mut self.session, text),
            _ => self.session.script_atomic(text),
        };
        self.active_option = self.session.option.clone();
        result
    }

    /// What a placing tool is called on its contextual tab (`Place Wall`), in English; none for the tools that edit or
    /// pick. Repeat and Recent Commands name tools by it.
    pub(crate) fn place_title(&self, tool: &Tool) -> Option<&'static str> {
        match tool {
            Tool::Modify
            | Tool::Move(_)
            | Tool::Copy(_)
            | Tool::Rotate { .. }
            | Tool::RotateNorth { .. }
            | Tool::Scale(_)
            | Tool::Array(_)
            | Tool::Mirror { .. }
            | Tool::Align(_)
            | Tool::Trim(_)
            | Tool::TrimTo { .. }
            | Tool::Vertex { .. }
            | Tool::Split
            | Tool::CutGeometry { .. }
            | Tool::JoinGeometry { .. }
            | Tool::Offset
            | Tool::Demolish
            | Tool::Linework
            | Tool::Attach
            | Tool::RoofEdge { .. }
            | Tool::CeilingSlopes(_)
            | Tool::JoinRoofs
            | Tool::SlopeArrow(_)
            | Tool::ModifySubElements
            | Tool::AddPoint
            | Tool::AddRemovePoint
            | Tool::AddSplitLine(_)
            | Tool::SketchLine(_)
            | Tool::SketchPick
            | Tool::SketchPickRoof
            | Tool::Soffit
            | Tool::PatternCorner(_)
            | Tool::SpecifyPoint
            | Tool::ExportRegion(_)
            | Tool::Paste
            | Tool::PickLevel
            | Tool::Acquire => None,
            Tool::CurtainGrid { .. } => Some(msg!("Place Curtain Grid")),
            Tool::CurtainSegment { .. } => Some(msg!("Add/Remove Segments")),
            Tool::Wall(_) => Some(msg!("Place Wall")),
            Tool::Paint => Some("Paint"),
            Tool::Unpaint => Some("Remove Paint"),
            Tool::PickNewHost => Some(msg!("Pick New Host")),
            Tool::Door => Some(msg!("Place Door")),
            Tool::Window => Some(msg!("Place Window")),
            Tool::WallSweep => Some(msg!("Place Wall Sweep")),
            Tool::WallReveal => Some(msg!("Place Wall Reveal")),
            Tool::Fascia => Some(msg!("Place Fascia")),
            Tool::Downspout => Some(msg!("Place Downspout")),
            Tool::Gutter => Some(msg!("Place Gutter")),
            Tool::SweepReturns { .. } | Tool::SweepWalls { .. } => Some(msg!("Wall Sweeps")),
            Tool::FasciaSegments { .. } => Some(msg!("Fascias")),
            Tool::Room => Some(msg!("Place Room")),
            Tool::RoomSeparator(_) => Some(msg!("Place Room Separation")),
            Tool::Area => Some(msg!("Place Area")),
            Tool::AreaWalls => Some(msg!("Place Area Lines")),
            Tool::DetailLine(_) if self.drawing.area => Some(msg!("Place Area Lines")),
            Tool::Level => Some(msg!("Place Level")),
            Tool::Grid(_) => Some(msg!("Place Grid")),
            Tool::ReferencePlane(_) => Some(msg!("Place Reference Plane")),
            Tool::Dimension(..) | Tool::Angular(_) | Tool::Round(..) => Some(msg!("Place Dimensions")),
            Tool::Text => Some(msg!("Place Text")),
            Tool::Table => Some(msg!("Place TextTable")),
            Tool::Legend => Some(msg!("Place Legend")),
            Tool::GraphicLegend => Some(msg!("Place Type Elevation")),
            Tool::NoteBlock => Some(msg!("Place Note Block")),
            Tool::DetailGroup => Some(msg!("Place Detail Group")),
            Tool::ModelGroup => Some(msg!("Place Model Group")),
            Tool::RepeatingDetail(_) => Some(msg!("Place Repeating Detail")),
            Tool::DetailLine(_) if self.drawing.insulation.is_some() => Some(msg!("Place Insulation")),
            Tool::DetailLine(_) if self.drawing.cloud.is_some() => Some(msg!("Place Revision Cloud")),
            Tool::DetailLine(_) => Some(msg!("Place Detail Lines")),
            Tool::Spot => Some("Spot Elevation"),
            Tool::SpotSlope => Some(msg!("Spot Slope")),
            Tool::SpotCoordinate(_) => Some("Spot Coordinate"),
            Tool::NorthArrow => Some(msg!("North Arrow")),
            Tool::Measure(_) => Some("Measure"),
            Tool::LabelContours(..) => Some(msg!("Label Contours")),
            Tool::GroundHeight => Some(msg!("Ground Height")),
            Tool::InterpolatePoint(..) => Some(msg!("Interpolate Point")),
            Tool::Grade(..) => Some(msg!("Grade Between Points")),
            Tool::Excavate(..) => Some(msg!("Excavate")),
            Tool::CurbEdges(false) => Some(msg!("Add Curb to Edges")),
            Tool::CurbEdges(true) => Some(msg!("Remove Curb from Edges")),
            Tool::AnalysisLegend => Some(msg!("Analysis Legend")),
            Tool::IrrigationLegend => Some(msg!("Colors Legend")),
            Tool::Tag => Some("Tag"),
            Tool::MaterialTag => Some(msg!("Material Tag")),
            Tool::Keynote => Some(msg!("Keynote")),
            Tool::FramingCallout(_) => Some(msg!("Framing Callout")),
            Tool::FramingTag => Some(msg!("Framing Tag")),
            Tool::Section(_) => Some("Section"),
            Tool::DetailView(_) => Some(msg!("Callout")),
            Tool::ScopeBox(_) => Some(msg!("Scope Box")),
            Tool::RevisionRegion(_) => Some(msg!("3D Revision Cloud")),
            Tool::Elevation => Some("Elevation"),
            Tool::Camera(_) => Some("Camera"),
            Tool::Column => Some(msg!("Place Column")),
            Tool::Run(..) | Tool::Stand(_) | Tool::Member(_) | Tool::Truss(_) | Tool::TrussRun(_) => structure::title(tool),
            Tool::Component if self.placing_detail_item().is_some() => Some(msg!("Place Detail Component")),
            Tool::ConnectInto(_) => Some(msg!("Connect Into")),
            Tool::Component => Some(msg!("Place Component")),
            Tool::Fixture(key) => mep::fixture(key).map(|f| f.title),
            Tool::Stair(_) => Some(msg!("Create Stair")),
            Tool::Ramp(_) => Some(msg!("Create Ramp")),
            Tool::Railing(_) => Some(msg!("Create Railing Path")),
            Tool::Roof => Some(msg!("Create Roof Footprint")),
            Tool::ExtrusionRoof(_) => Some(msg!("Create Extrusion Roof")),
            Tool::Dormer => Some("Dormer"),
            Tool::DormerCut => Some(dormercut::CUT_TOOL),
            Tool::AlignMaterial => Some(align_material::TOOL),
            Tool::Floor => Some(msg!("Create Floor")),
            Tool::Ceiling => Some(msg!("Place Ceiling")),
            Tool::Shaft(_) => Some(msg!("Create Shaft Opening")),
            Tool::Mass(_) => Some(msg!("Create Mass")),
            Tool::ToposolidPoints { .. } => Some(msg!("Create Toposolid by Points")),
        }
    }

    /// The contextual tab's name while a tool is on or something is selected.
    fn context(&self) -> Option<String> {
        if let Some(sk) = &self.sketch {
            return Some(format!("{} | {}", t("Modify"), t(sk.title())));
        }
        let place = self.place_title(&self.tool);
        if let Some(what) = place {
            return Some(format!("{} | {}", t("Modify"), t(what)));
        }
        // Over a schedule it is the schedule's, whatever its rows pick.
        if self.schedule_context() {
            return Some(t(schedgrid::ribbon::TAB).to_string());
        }
        if self.sweep_sel.is_some() && self.tool == Tool::Modify {
            return Some(format!("{} | {}", t("Modify"), t("Wall Sweeps")));
        }
        if self.reveal.sel.is_some() && self.tool == Tool::Modify {
            return Some(format!("{} | {}", t("Modify"), t("Wall Reveals")));
        }
        if self.fascia_sel.is_some() && self.tool == Tool::Modify {
            return Some(format!("{} | {}", t("Modify"), t("Fascias")));
        }
        if self.gutter_sel.is_some() && self.tool == Tool::Modify {
            return Some(format!("{} | {}", t("Modify"), t("Gutters")));
        }
        let m = &self.session.model;
        // A component goes by its family's category, as Revit's Modify | Furniture.
        let categories: BTreeSet<String> = self
            .selection
            .iter()
            .filter_map(|id| m.elements.get(id).map(|e| (*id, e)))
            .map(|(id, e)| {
                match e {
                    Element::Component(c) => m.families.get(&c.family).map(|f| editor::category_label(f.category)),
                    // A detail item, as Revit's Modify | Detail Items.
                    Element::Annotation(a) => {
                        m.families.get(&a.family).filter(|f| f.is_detail_item()).map(|_| crate::lang::t("Detail Items").to_string())
                    }
                    _ => None,
                }
                .unwrap_or_else(|| lang::element_category(m, id, true))
            })
            .collect();
        match categories.len() {
            0 => self
                .section_box_selected()
                .map(|_| format!("{} | {}", t("Modify"), lang::category(bimcraft_core::graphics::SECTION_BOX, true))),
            1 => categories.first().map(|c| format!("{} | {}", t("Modify"), c)),
            _ => Some(format!("{} | {}", t("Modify"), t("Multi-Select"))),
        }
    }

    /// Whether `tool` has a green tab: one with choices of its own to show there, or a mode that has to be finished. A tool that
    /// would only show the Modify tab's ordinary panels leaves the ribbon on the tab it was started from, where the next tool is
    /// one click away; the Options Bar still names it.
    pub(crate) fn tool_tab(tool: &Tool) -> bool {
        !matches!(
            tool,
            Tool::Downspout
                | Tool::Room
                | Tool::Area
                | Tool::ScopeBox(_)
                | Tool::RevisionRegion(_)
                | Tool::DetailGroup
                | Tool::ModelGroup
                | Tool::RepeatingDetail(_)
                | Tool::Text
                | Tool::Table
                | Tool::Legend
                | Tool::GraphicLegend
                | Tool::NoteBlock
                | Tool::Spot
                | Tool::SpotSlope
                | Tool::SpotCoordinate(_)
                | Tool::NorthArrow
                | Tool::Measure(_)
                | Tool::LabelContours(..)
                | Tool::GroundHeight
                | Tool::InterpolatePoint(..)
                | Tool::Grade(..)
                | Tool::Excavate(..)
                | Tool::CurbEdges(_)
                | Tool::AnalysisLegend
                | Tool::IrrigationLegend
                | Tool::Tag
                | Tool::MaterialTag
                | Tool::Keynote
                | Tool::FramingCallout(_)
                | Tool::FramingTag
                | Tool::Section(_)
                | Tool::DetailView(_)
                | Tool::Elevation
                | Tool::Camera(_)
                | Tool::Dormer
                | Tool::Paint
                | Tool::Unpaint
                | Tool::ConnectInto(_)
                | Tool::PickNewHost
                | Tool::Level
        )
    }

    /// The few panels of its own a placing tool adds to its green tab, where the Modify tab's panels leave room.
    fn tool_panels(&mut self, ui: &mut Ui) {
        if self.datum_tool() {
            self.datum_panel(ui);
        } else if self.placing_tool() {
            self.placing_panels(ui);
        } else if matches!(self.tool, Tool::Dimension(..) | Tool::Angular(_) | Tool::Round(..)) {
            self.dimension_panel(ui);
        }
    }

    /// The green tab's name, when there is one to show: [`Self::context`], but for a tool with nothing of its own.
    pub(crate) fn context_tab(&self) -> Option<String> {
        if self.sketch.is_none() && self.place_title(&self.tool).is_some() && !Self::tool_tab(&self.tool) {
            return None;
        }
        self.context()
    }

    /// Bring the contextual tab up, as Revit does for a tool or a selection.
    fn raise_context(&mut self) {
        if self.tab != Tab::Context {
            self.back = self.tab;
            self.tab = Tab::Context;
        }
    }

    fn view_name(&self, sheet: Sheet) -> String {
        match sheet {
            Sheet::Plan(key) => self.session.model.view_name(key).map_or_else(|| "Floor Plan".into(), String::from),
            Sheet::Ceiling(key) => {
                let m = &self.session.model;
                let name = if m.level(key).is_some() { m.ceiling_view_name(key) } else { m.view_name(key) };
                name.map_or_else(|| "Ceiling Plan".into(), String::from)
            }
            Sheet::View3D => {
                self.active_3d().and_then(|id| self.session.model.view_name(id).map(String::from)).unwrap_or_else(|| "{3D}".into())
            }
            Sheet::Section(id) => self.session.model.view_name(id).map_or_else(|| "Section".into(), String::from),
            Sheet::Drafting(id) => self.session.model.view_name(id).map_or_else(|| "Drafting View".into(), String::from),
            Sheet::Paper(id) => self.session.model.sheet(id).map_or_else(|| "Sheet".into(), |s| format!("{} - {}", s.number, s.name)),
            Sheet::Schedule(cat) => match schedule::standard(&self.session.model, cat) {
                (Some(_), sc) => sc.name,
                (None, _) => t(SCHEDULES.iter().find(|(c, _)| *c == cat).map_or(cat, |(_, name)| name)).to_string(),
            },
            Sheet::Table(id) => match self.session.model.elements.get(id) {
                Some(Element::Schedule(sc)) => sc.name.clone(),
                Some(Element::PanelSchedule(ps)) => ps.name.clone(),
                Some(Element::RebarDetail(rd)) => rd.name.clone(),
                Some(Element::ColumnSchedule(cs)) => cs.name.clone(),
                _ => "Schedule".into(),
            },
            Sheet::Family(..) => self.family_tab_name(sheet),
        }
    }

    /// The view as the title bar names it: `Floor Plan: Level 1`.
    fn view_title(&self, sheet: Sheet) -> String {
        let kind = match sheet {
            Sheet::Plan(id) if matches!(self.session.model.elements.get(id), Some(Element::DetailView(_))) => msg!("Callout"),
            Sheet::Plan(id) if self.session.model.plan_view(id).is_some_and(|v| v.area_set.is_some()) => msg!("Area Plan"),
            Sheet::Plan(_) => "Floor Plan",
            Sheet::Ceiling(_) => "Ceiling Plan",
            Sheet::View3D => "3D View",
            Sheet::Section(id) if matches!(self.session.model.elements.get(id), Some(Element::Elevation(_))) => "Elevation",
            Sheet::Section(id) if matches!(self.session.model.elements.get(id), Some(Element::DetailView(_))) => msg!("Callout"),
            Sheet::Section(_) => "Section",
            Sheet::Drafting(_) => msg!("Drafting View"),
            Sheet::Paper(_) => "Sheet",
            Sheet::Table(id) if matches!(self.session.model.elements.get(id), Some(Element::PanelSchedule(_))) => "Panel Schedule",
            Sheet::Table(id) if matches!(self.session.model.elements.get(id), Some(Element::RebarDetail(_))) => "Reinforcement Detail",
            Sheet::Table(id) if matches!(self.session.model.elements.get(id), Some(Element::ColumnSchedule(_))) => {
                "Graphical Column Schedule"
            }
            Sheet::Schedule(_) | Sheet::Table(_) => "Schedule",
            Sheet::Family(id, view) => {
                return self.family_of(id).map(|ed| format!("{} - {}", ed.title(), ed.view_title(view))).unwrap_or_default();
            }
        };
        format!("{}: {}", t(kind), self.view_name(sheet))
    }

    /// The project file's name without its extension, as the title bars show it: `House`. A project never saved has none.
    pub(crate) fn project_file_stem(&self) -> Option<String> {
        let name = self.session.path.as_deref()?.file_stem()?;
        Some(name.to_string_lossy().into_owned())
    }

    /// The whole window, as the system's title bar and the task switcher say it.
    pub(crate) fn window_title(&self, view: &str) -> String {
        let file = self.project_file_stem().map(|f| format!("{f} · ")).unwrap_or_default();
        let star = if self.dirty() { "*" } else { "" };
        format!("{file}{}{star} · {view} · {}BIMCraft", self.session.model.name, self.cowork_title())
    }

    /// What the window's own title bar says: the file, the project and the view, or the project and the view when the file's name
    /// would take the room of either.
    pub(crate) fn bar_title(&self, view: &str, room: f32, ctx: &Context) -> String {
        let with_file = match self.central.as_ref().map(|project| project.title()).or_else(|| self.project_file_stem()) {
            Some(file) => format!("{file} · {} · {view}", self.session.model.name),
            None => return format!("{} · {view}", self.session.model.name),
        };
        let width = ctx.fonts_mut(|f| f.layout_no_wrap(with_file.clone(), FontId::proportional(12.5), Color32::WHITE)).size().x;
        if width <= room { with_file } else { format!("{} · {view}", self.session.model.name) }
    }

    /// Draw the window without a parent frame for dialogs, as the test harness does.
    pub fn show(&mut self, ui: &mut Ui) {
        self.show_with_parent(ui, None);
    }

    /// The fonts, the look and the fonts with the hanzi and the Hangul, set before the window's first frame.
    ///
    /// Set inside a frame, the fonts make egui build a new atlas at the next pass: a pass egui discards (a grid being
    /// laid out anew, say) restarts in the same frame. The dialog's viewport, run in the discarded pass, has already sent
    /// its atlas out — and it is painted over the new one, so every glyph is drawn from the old atlas for good.
    pub fn prepare(&mut self, ctx: &Context) {
        if self.styled {
            return;
        }
        style::apply(ctx);
        lang::use_cjk_font(ctx, self.font_finder);
        self.styled = true;
    }

    /// The whole window, parented to the frame it is drawn in: a file dialog is opened over it.
    fn show_with_parent(&mut self, ui: &mut Ui, frame: Option<&eframe::Frame>) {
        let ctx = ui.ctx().clone();
        // A tool's pointer that is a picture stays the window's until taken back: each frame starts without one, and the
        // active view puts its tool's back (`cursor.rs`). Here, since the start page and a family's views draw no such view.
        ctx.set_cursor_image(None);
        self.pointer_shown = None;
        self.card.watch_window(&ctx);
        self.in_frame = true;
        // On a slow frame (a software renderer's pass can take about a second) a click's press and release may land in frames
        // further apart than egui's 0.8 s click limit: stretch that limit to the frame cadence with room for a slow frame.
        if ctx.current_pass_index() == 0 {
            let now = ctx.input(|i| i.time);
            if now.is_finite() && self.last_frame_time != Some(now) {
                let gap = match self.last_frame_time {
                    Some(last) if now > last && (now - last).is_finite() => {
                        std::time::Duration::from_secs_f64((now - last).clamp(0.0, 60.0))
                    }
                    _ => std::time::Duration::ZERO,
                };
                self.last_frame_time = Some(now);
                let cost = self.frames.as_ref().and_then(pacing::Pacer::cost);
                let duration = pacing::click_duration(gap, cost);
                ctx.options_mut(|o| o.input_options.max_click_duration = duration);
            }
        }
        let frame_nr = ctx.cumulative_frame_nr();
        self.property_picture.advance(frame_nr);
        self.property_notes.retain(|_, (seen, _)| frame_nr.saturating_sub(*seen) <= 1);
        // What `pace` held is for the next frame, which a window with nothing new to say won't run.
        if !self.held.is_empty() {
            ctx.request_repaint();
        }
        if !self.styled {
            style::apply(&ctx);
            self.styled = true;
        }
        if let Some(theme) = self.theme_wanted.take() {
            ctx.set_theme(theme);
        }
        own_window::round(&ctx, self.round_windows);
        let look = style::Look {
            light_canvas: self.light_canvas,
            dark_sheets: self.dark_sheets,
            compact: self.compact,
            profile: self.profile,
            scheme: self.scheme,
            accent: self.accent,
            panel_colour: self.panel_colour,
            canvas_colour: self.canvas_colour,
            text_colour: self.text_colour,
        };
        // The fonts with the hanzi and the Hangul go behind the window's own whatever language it speaks: content — a floor's
        // name from a Korean file — is not the interface's. Chinese needs its glyphs, which the system may not have: then the
        // window stays in English and says why. Added before the look is put on, so the fonts are set once, together.
        let hanzi = lang::use_cjk_font(&ctx, self.font_finder);
        style::follow(&ctx, look);
        ribbon::tool_rules(self.tools_hidden.clone(), self.editing_tools);
        self.leave_hidden_tab();
        ribbon::panel_rules(self.panels_hidden.clone(), self.panel_groups());
        if self.lang.is_chinese() && !hanzi {
            self.lang = Lang::English;
            self.status = updates::failed(t(lang::NO_CHINESE_FONT).to_string());
        }
        lang::set(self.lang);
        self.pump(&ctx);
        self.tidy();
        // The schedule rows of the last frame; this frame's drawings fill them again.
        self.schedule_rows.clear();
        self.poll_updates(&ctx);
        self.poll_revit(&ctx);
        self.poll_opening(&ctx);
        self.poll_cloud_reading(&ctx);
        self.poll_swap(&ctx);
        self.poll_export(&ctx);
        self.poll_plugins(&ctx);
        self.poll_site(&ctx);
        self.poll_autosave(&ctx);
        self.fly_frame(&ctx);
        // Technical Standards closes on Escape before any field or list can take the key: the panel never saves on it.
        if self.standards_dialog.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.standards_dialog = None;
        }
        self.keys(&ctx);
        self.family_keys(&ctx);
        self.os_requests(&ctx);
        length::follow(self.session.model.units);
        self.dialog_answered(&ctx);
        self.poll_family_files(&ctx);
        self.watch_window(&ctx);
        let view = self.view_title(self.tab_sheet());
        let title = match self.family_title() {
            Some(family) => format!("{family} · BIMCraft"),
            None => self.window_title(&view),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        let documents = self.families.iter().any(|d| d.ed.as_ref().is_some_and(editor::FamilyEditor::unsaved));
        // A host whose guests are in is asked first: closing ends the session for them.
        let others_in = matches!(&self.cowork, Some(cowork::Live::Host(h)) if !h.people().is_empty());
        let held = others_in && self.cowork_quit != Some(true);
        if ctx.input(|i| i.viewport().close_requested()) && !self.closing && held {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.cowork_quit = Some(false);
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.closing
            && !held
            && (self.installing() || self.any_project_dirty() || self.any_central() || documents)
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            // An update being put in place holds the window: it closes it when it's in. The family documents and every open
            // project with unsaved changes are asked about first.
            if !self.installing() {
                self.guard(Pending::Close, &ctx);
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !held
            && !self.closing
            && !self.any_project_dirty()
            && !self.any_central()
            && !self.installing()
            && !documents
        {
            self.retire_autosave();
        }
        if self.home.shown {
            if self.own_bar() {
                self.start_title_bar(ui);
            }
            self.start_page(ui);
            self.drag_and_drop(&ctx);
            self.warning(&ctx);
            self.dialogs(&ctx);
            self.find_window(&ctx);
            self.keep_settings(&ctx);
            if self.own_bar() {
                titlebar::frame(ui);
            }
            self.start_dialogs(&ctx, frame);
            self.in_frame = false;
            return;
        }
        // The view's ground under the cards: what shows in the gaps round them is the view going on beneath.
        ui.painter().rect_filled(ui.max_rect(), 0.0, self.backdrop());
        let ac = style::archicad() && !self.family_doc();
        if ac && !self.ac.entered {
            if matches!(self.views.as_slice(), [Sheet::Plan(_)]) && !self.floats(Sheet::View3D) {
                self.views.push(Sheet::View3D);
            }
            self.ac.entered = true;
        }
        let app_bar = Frame::new().fill(pal().app_bar).inner_margin(Margin::symmetric(8, 5));
        Panel::top("quick-access").frame(app_bar).show_separator_line(false).show(ui, |ui| {
            // Where the window draws its own title bar, this is it: its ground moves the window, its corner closes it.
            let bar = ui.max_rect().expand2(vec2(8.0, 5.0));
            let own = self.own_bar();
            if own {
                titlebar::drag_area(ui, bar);
            }
            if ac {
                self.ac_title(ui, &view);
            } else {
                style::on_app_bar(|| self.quick_access(ui, &view));
            }
            if own {
                titlebar::caption_buttons(ui, bar);
            }
        });
        // The ribbon is Rev's: BIMCraft's tools are a palette (`Palette::Tools`), which Rev never shows. A family document (an
        // adaptive family open) has a ribbon, palettes and a view of its own, as Revit's family editor, in either profile.
        let family = self.family_doc();
        if ac {
            self.ac_bars(ui);
        } else if style::rev() || family {
            let mut card = style::card([true, true, true, false]);
            // A mode that has to be finished mutes the ribbon green, under its green tab.
            card.fill = self.mode_ground(card.fill);
            Panel::top("ribbon")
                .frame(card)
                .show_separator_line(false)
                .show(ui, |ui| if family { self.family_ribbon(ui) } else { self.ribbon(ui) });
        }
        if self.has_update_banner() {
            Panel::top("update").frame(Frame::NONE).show_separator_line(false).show(ui, |ui| self.update_banner(ui));
        }
        if self.has_swap_banner() {
            Panel::top("swap").frame(Frame::NONE).show_separator_line(false).show(ui, |ui| self.swap_banner(ui));
        }
        let status = style::card([true, true, false, true]).inner_margin(Margin::symmetric(10, 2));
        Panel::bottom("status").frame(status).show_separator_line(false).show(ui, |ui| self.status_bar(ui));
        self.docks(ui);
        CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            if family {
                self.family_central(ui);
                return;
            }
            let g = style::gap().max(4);
            let front = self.front;
            // A schedule's table keeps its rows clear of the tabs.
            let table = matches!(self.tab_sheet(), Sheet::Schedule(_) | Sheet::Table(_));
            let arranged = self.arrange != dock::Arrange::Tabs;
            if arranged {
                // Every part is a window of its own with a header: the snapped columns and rows beside, and the tabbed pane in
                // the middle whose header is the tabs. They are all drawn below, over the views' area.
                self.tabs_foot = f32::NEG_INFINITY;
                self.views_rect = ui.available_rect_before_wrap();
                self.arrange_views();
            } else if style::compact() || table {
                let floating = !style::compact();
                Panel::top("view-tabs")
                    .frame(if ac {
                        Frame::new().fill(pal().control)
                    } else {
                        Frame::new().inner_margin(Margin { left: g, right: g, top: g, bottom: 4 })
                    })
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        self.view_tabs(ui, floating);
                    });
                self.tabs_foot = f32::NEG_INFINITY;
                // The views' area is what the tab bar leaves; columns and cells are counted inside it.
                self.views_rect = ui.available_rect_before_wrap();
                self.arrange_views();
                self.view_pane(ui, front);
            } else {
                // A drawn view fills the pane, and its tabs float over its top left corner on a card of their own: drawn after
                // it, so they are over it for the hand too.
                let pane = ui.available_rect_before_wrap();
                self.views_rect = pane;
                ui.scope_builder(UiBuilder::new().max_rect(pane), |ui| self.view_pane(ui, front));
                // A child that takes no room of the pane's: over the view, not after it. Each group of tabs is its own card.
                let mut over = ui.new_child(UiBuilder::new().id_salt("view-tabs").max_rect(pane));
                self.tabs_foot = self.view_tabs(&mut over, true).bottom();
                self.arrange_views();
            }
            // The palettes dock round the active view: its cell, column or row, or the pane its tab shows.
            self.work = if arranged { self.active_rect() } else { self.pane.with_min_y(self.pane.top().max(self.tabs_foot)) };
            if arranged {
                // The Options Bar and the navigation bar follow the active cell, not the pane behind it.
                self.view_rect = self.work;
            }
        });
        if ac {
            self.options_rect = Rect::NOTHING;
        } else {
            self.options_bar(&ctx);
        }
        self.edge_palette(&ctx);
        if self.ribbon_min && self.ribbon_peek {
            self.ribbon_peek(&ctx);
        }
        self.view_windows(&ctx);
        // A row picked in any view is applied once, after every view has drawn: no view keeps the old selection.
        self.apply_pending_pick(&ctx);
        self.palette_windows(&ctx);
        self.drag_and_drop(&ctx);
        self.family_drop_hint(&ctx);
        self.warning(&ctx);
        self.dialogs(&ctx);
        self.find_window(&ctx);
        // What Edit Tools ticked or cleared, on the ribbon or in the Tools palette.
        for name in ribbon::take_toggled() {
            if !self.tools_hidden.remove(&name) {
                self.tools_hidden.insert(name);
            }
        }
        for key in ribbon::take_toggled_panels() {
            if !self.panels_hidden.remove(&key) {
                self.panels_hidden.insert(key);
            }
        }
        // The panels drawn since the last frame: what the preset editor lists.
        self.panel_keys.extend(ribbon::take_seen_panels());
        self.keep_settings(&ctx);
        self.track_sketch();
        if self.own_bar() {
            titlebar::frame(ui);
        }
        self.start_dialogs(&ctx, frame);
        self.in_frame = false;
    }

    /// The start page's title bar, where the window draws its own: the app bar's colour, the app's name, and the caption buttons.
    fn start_title_bar(&mut self, ui: &mut Ui) {
        Panel::top("start-title-bar").frame(Frame::new().fill(pal().app_bar)).exact_size(34.0).show_separator_line(false).show(ui, |ui| {
            let bar = ui.max_rect();
            titlebar::drag_area(ui, bar);
            ui.painter().text(
                bar.left_center() + vec2(14.0, 0.0),
                Align2::LEFT_CENTER,
                "BIMCraft",
                FontId::proportional(12.5),
                pal().app_bar_muted,
            );
            titlebar::caption_buttons(ui, bar);
        });
    }

    /// What the active view is drawn on: paper for a drawing, the desk round a sheet, a schedule's ground.
    fn backdrop(&self) -> Color32 {
        match self.tab_sheet() {
            Sheet::Paper(_) => pal().desk,
            Sheet::Schedule(_) | Sheet::Table(_) => pal().surface,
            _ => canvas::color(render::PAPER),
        }
    }

    /// Hands the user's orbit key (Settings > Graphics) to every 3D view about to be drawn: a hand with no middle button turns
    /// the view with it and the primary button.
    fn give_orbit_modifier(&mut self) {
        let modifier = self.orbit_modifier;
        self.orbit.modifier = modifier;
        if let Some(ed) = self.active_family_mut() {
            ed.orbit.modifier = modifier;
            ed.modeller.nav.modifier = modifier;
        }
    }

    /// A view and its view control bar, as the active view draws it: the bar floating over its foot, or (Compact) under it.
    fn view_body(&mut self, ui: &mut Ui) {
        self.give_orbit_modifier();
        // A view that tracks no pointer (a schedule) has none over it.
        if !self.passive {
            self.canvas.over_view = false;
        }
        scrolling::give(ui.ctx(), self.two_fingers);
        let floating = !style::compact();
        if !floating {
            self.view_control_bar(ui);
        }
        // What the floating tabs and view control bar take of the view's height: a tab and a bar each, and a gap round each;
        // in Split and Tile the tabs stand above the views' area, so only the bar floats.
        let cards = if self.arrange == dock::Arrange::Tabs { 2.0 } else { 1.0 };
        self.canvas.room = if floating { cards * (FLOATING_CARD + f32::from(style::gap())) } else { 0.0 };
        self.view_rect = ui.available_rect_before_wrap();
        self.pane = self.view_rect;
        // The plan sets the cursor each frame it shows.
        self.canvas.cursor = None;
        self.frame_through();
        // On a sheet a view is drawn in the paper's own colours, whatever the canvas's are: white, but under Dark Sheets.
        let ground = self.canvas.framed.filter(|_| !style::sheets_dark()).map(|_| (style::canvas_dark(), style::canvas_ground()));
        if ground.is_some() {
            style::set_canvas(false, None);
        }
        let leaves = self.double_click_leaves();
        match self.sheet {
            Sheet::Plan(key) | Sheet::Ceiling(key) if self.session.model.plan_level(key).is_some() => self.canvas(ui, key),
            Sheet::Plan(_) | Sheet::Ceiling(_) => {
                ui.centered_and_justified(|ui| ui.label(t("This project has no levels. Add one with the Level tool.")));
            }
            Sheet::View3D => self.view3d(ui),
            Sheet::Section(id) => self.section_view(ui, id),
            Sheet::Drafting(id) => self.drafting_view(ui, id),
            Sheet::Paper(id) => self.paper_view(ui, id),
            Sheet::Table(id) if self.canvas.framed.is_some() => self.schedule_on_sheet(ui, id),
            Sheet::Schedule(_) | Sheet::Table(_) => self.schedule(ui),
            // A family document's views are its own (`family_central`).
            Sheet::Family(..) => {}
        }
        self.show_tool_cursor(ui);
        if let Some((dark, ground)) = ground {
            style::set_canvas(dark, ground);
        }
        if leaves && std::mem::take(&mut self.canvas.left) {
            self.leave_view();
            ui.ctx().request_repaint();
        }
        // A view or a schedule let go over the views while no sheet is open has nowhere to go.
        if ui.input(|i| i.pointer.any_released())
            && ui.ui_contains_pointer()
            && egui::DragAndDrop::payload::<crate::browser::BrowserDrag>(ui.ctx()).is_some_and(|d| d.place.is_some())
            && !self.views.iter().any(|s| matches!(s, Sheet::Paper(_)))
        {
            self.status = Status { text: t("open a sheet to drop a view or a schedule on it").into(), error: true, folders: Vec::new() };
        }
        if floating {
            self.view_control_bar(ui);
        }
        self.temp_frame(ui);
        self.edit_group_frame(ui);
        self.mode_frame(ui);
    }

    /// Properties (PP): shown, or hidden.
    fn toggle_properties(&mut self) {
        let p = dock::Palette::Properties;
        self.show_palette(p, !self.docking.shown(p));
    }

    /// Toggle temporary alignment guides (smart snapping) on or off.
    pub(crate) fn toggle_alignment_guides(&mut self) {
        self.snaps.alignment_guides = !self.snaps.alignment_guides;
        let text = if self.snaps.alignment_guides { t("Alignment guides on") } else { t("Alignment guides off") };
        self.status = Status { text: text.to_string(), error: false, folders: Vec::new() };
    }

    /// Follow what the last command removed: the selection, views of levels that are gone, and
    /// the contextual tab once its tool or selection is.
    fn tidy(&mut self) {
        // A view edited on its sheet is finished when an edit, an undo or someone else took it, its viewport or the sheet away.
        if !self.through_holds() {
            self.leave_view();
        }
        // The Options Bar's lengths, rewritten in the project's units when they change.
        let (from, to) = (self.units, self.session.model.units);
        if from != to {
            let fields = [
                &mut self.wall_height,
                &mut self.column_height,
                &mut self.stair_width,
                &mut self.stair_offset,
                &mut self.stair_height,
                &mut self.roof_overhang,
                &mut self.offset,
                &mut self.ceiling_height,
                &mut self.ramp_height,
                &mut self.ramp_width,
                &mut self.shaft_height,
                &mut self.mass_height,
            ];
            for field in fields {
                if let Some(mm) = from.parse(field) {
                    *field = to.field(mm);
                }
            }
            self.units = to;
        }
        let m = &self.session.model;
        // What's selected is the model's elements, and Site's points (by their library ids).
        self.selection.retain(|id| m.elements.contains_key(id) || bimcraft_core::coordinates::Point::of(m, *id).is_some());
        let selected = self.selection.as_slice();
        self.curtain_part = self.curtain_part.filter(|(id, at)| selected == [*id] && self.curtain_laid.of(m, *id).has(*at));
        self.railing_part = self.railing_part.take().filter(|(id, at)| {
            selected == [*id]
                && matches!(m.elements.get(*id), Some(Element::Railing(rl)) if bimcraft_core::railings::parts(m, rl).iter().any(|p| p.at == *at))
        });
        if self.curtain_part.is_none() {
            self.curtain_more.clear();
        }
        // The section box picked is let go by an element selected or a tool taken, and doesn't come back when they go.
        self.section_box_sel = self.section_box_sel.filter(|_| selected.is_empty() && self.tool == Tool::Modify);
        // A sweep picked stays while its wall is alone selected and the sweep is still there.
        self.sweep_sel = self.sweep_sel.filter(|(id, i)| selected == [*id] && m.wall(*id).is_some_and(|w| *i < w.sweeps.len()));
        self.reveal.sel = self.reveal.sel.filter(|(id, i)| selected == [*id] && m.wall(*id).is_some_and(|w| *i < w.reveals.len()));
        if self.tool != Tool::WallReveal {
            self.reveal.finish();
        }
        // A fascia picked stays while its roof is alone selected and the fascia is still there.
        let has_fascia = |id: Id, i: usize| matches!(m.elements.get(id), Some(Element::Roof(r)) if i < r.fascias.len());
        self.fascia_sel = self.fascia_sel.filter(|(id, i)| selected == [*id] && has_fascia(*id, *i));
        let has_gutter = |id: Id, i: usize| matches!(m.elements.get(id), Some(Element::Roof(r)) if i < r.gutters.len());
        self.gutter_sel = self.gutter_sel.filter(|(id, i)| selected == [*id] && has_gutter(*id, *i));
        if let Tool::FasciaSegments { roof, fascia } = self.tool
            && !has_fascia(roof, fascia)
        {
            self.fascia_sel = None;
            self.tool = Tool::Modify;
        }
        if let Tool::SweepReturns { wall, sweep } | Tool::SweepWalls { wall, sweep } = self.tool
            && !m.wall(wall).is_some_and(|w| sweep < w.sweeps.len())
        {
            self.tool = Tool::Modify;
        }
        // A contour label line picked stays while its toposolid is alone selected and still has that line.
        self.site.label_picked = self
            .site
            .label_picked
            .filter(|(id, i)| selected == [*id] && matches!(m.elements.get(*id), Some(Element::Toposolid(t)) if *i < t.labels.len()));
        // A pattern picked stays while its element is alone selected.
        self.pattern_picked = self.pattern_picked.filter(|id| selected == [*id]);
        // A framing member picked stays while its wall is alone selected and the member is still there.
        self.framing_member =
            self.framing_member.take().filter(|(id, key)| selected == [*id] && framing_members::member(m, *id, key).is_some());
        if matches!(self.tool, Tool::CurtainGrid { wall, .. } | Tool::CurtainSegment { wall } if !m.wall(wall).is_some_and(|w| bimcraft_core::curtain::pattern(m, w).is_some()))
        {
            self.tool = Tool::Modify;
        }
        self.active_option = self.active_option.take().filter(|o| bimcraft_core::phasing::option_exists(m, o));
        let docs: Vec<editor::tabs::DocId> = self.families.iter().map(|d| d.id).collect();
        let exists = |s: &Sheet| match s {
            Sheet::Family(id, _) => docs.contains(id),
            Sheet::Plan(key) | Sheet::Ceiling(key) => m.plan_level(*key).is_some(),
            Sheet::Section(id) => m.section_geometry(*id).is_some(),
            Sheet::Drafting(id) => matches!(m.elements.get(*id), Some(Element::DraftingView(_))),
            Sheet::Paper(id) => m.sheet(*id).is_some(),
            Sheet::View3D | Sheet::Schedule(_) => true,
            Sheet::Table(id) => {
                matches!(
                    m.elements.get(id),
                    Some(Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::ColumnSchedule(_))
                )
            }
        };
        self.views.retain(exists);
        self.floating.retain(|f| exists(&f.sheet));
        if !exists(&self.sheet) {
            let floated = self.floating.last().map(|f| f.sheet);
            self.sheet = self.views.last().copied().or(floated).unwrap_or(Sheet::Plan(m.levels().first().map_or(0, |(id, _)| *id)));
        }
        let tab = self.tab_sheet();
        let floats = self.floating.iter().any(|f| f.sheet == tab);
        // The tab bar is never empty: the last view floating comes back to it.
        if floats && self.views.is_empty() {
            self.floating.retain(|f| f.sheet != tab);
        } else if !floats && !self.views.contains(&tab) {
            self.views.push(tab);
        }
        if !self.floating.iter().any(|f| f.sheet == tab) {
            self.front = tab;
        }
        if !self.views.contains(&self.front) {
            self.front = self.views.last().copied().unwrap_or(tab);
        }
        // A split without a window on an edge, or fewer than two views, is the tabbed view again.
        self.settle_arrange();
        self.follow_schedule_tab();
        if self.tab == Tab::Context && self.context_tab().is_none() {
            self.tab = self.back;
        }
    }

    /// Whether a dialog, Find or a menu has the keys: the window's shortcuts wait.
    pub(crate) fn keys_taken(&self, ctx: &Context) -> bool {
        self.origin_typing()
            || self.type_dialog.is_some()
            || self.text_type_dialog.is_some()
            || self.viewport_type_dialog.is_some()
            || self.text_types_dialog.is_some()
            || self.dimension_type_dialog.is_some()
            || self.spot_type_dialog.is_some()
            || self.spot_elevation_type_dialog.is_some()
            || self.level_type_dialog.is_some()
            || self.tag_type_dialog.is_some()
            || self.tag_all_dialog.is_some()
            || self.keynote_dialog.is_some()
            || self.section_type_dialog.is_some()
            || self.elevation_type_dialog.is_some()
            || self.curtain_editor.is_some()
            || self.railing_editor.is_some()
            || self.go_to_view.is_some()
            || !self.curtain_asking.is_empty()
            || self.grid_type_dialog.is_some()
            || self.dimension_text_dialog.is_some()
            || self.materials_dialog.is_some()
            || self.key_tables_dialog.is_some()
            || self.keynotes_dialog.is_some()
            || self.family_dialog.is_some()
            || self.new_family_dialog.is_some()
            || self.favorites_dialog.is_some()
            || self.parameter_manager.is_some()
            || self.classification.is_some()
            || self.schedule_dialog.is_some()
            || self.vg_dialog.is_some()
            || self.filters_dialog.is_some()
            || self.templates_dialog.is_some()
            || self.phasing_dialog.is_some()
            || self.display_dialog.is_some()
            || self.background_dialog.is_some()
            || self.view_range_dialog.is_some()
            || self.sheet_revisions.is_some()
            || self.halftone_dialog.is_some()
            || self.routing.prefs.is_some()
            || self.project_info_dialog.is_some()
            || self.project_units.is_some()
            || self.reinforce_dialog.is_some()
            || self.steel_dialog.is_some()
            || self.schedule_text.is_some()
            || self.schedule_review.is_some()
            || self.schedule_dialogs.open()
            || self.detail_dialog.is_some()
            || self.line_weights_dialog.is_some()
            || self.coordinates_dialog.as_ref().is_some_and(|d| !d.picking())
            || self.object_styles_dialog.is_some()
            || self.line_styles_dialog.is_some()
            || self.fill_patterns_dialog.as_ref().is_some_and(|d| d.picking.is_none())
            || self.options_dialog.is_some()
            || self.purge_dialog.is_some()
            || self.manage_links.is_some()
            || self.coordination.as_ref().is_some_and(|d| d.visible)
            || self.asset_manager.is_some()
            || self.family_browser_open()
            || self.family_loading.is_some()
            || self.pdf_page_box.is_some()
            || self.select_by_id.is_some()
            || self.run_script.is_some()
            || self.table_edit.is_some()
            || self.work_plane.as_ref().is_some_and(|d| d.picking.is_none())
            || self.ids_of_selection.is_some()
            || self.selection_history
            || self.selection_filter.is_some()
            || self.areas.asking()
            || self.settings_page.is_some()
            // New Project's popup takes the keys while it's up: Enter is its default button (Empty Project), and Esc
            // closes it rather than the tool behind it.
            || self.new_project_popup
            || self.plugins_dialog
            || self.plugin_form_open.is_some()
            // The report's and the update prompt's dialogs take Escape themselves: a slow frame or a field doesn't lose it.
            || self.plugin_report.is_some()
            || self.plugin_update_prompt.is_some()
            || self.find.is_some()
            || self.new_schedule.is_some()
            || self.show_shortcuts
            || self.show_snaps
            || self.pending.is_some()
            || self.roof_slope_dialog.is_some()
            || self.autosave.show_recovery
            || self.installing()
            || self.importing()
            || self.fetching()
            || self.report_open()
            || self.export_dialog.as_ref().is_some_and(|d| !d.picking)
            // An open menu takes the keys: Esc closes it, not the tool.
            || egui::Popup::is_any_open(ctx)
            // And so does any dialog on top, named above or not (the Site tab's boxes, Browser Organization, the welcome): Esc is
            // the dialog's, and Enter starts no tool behind it.
            || ctx.memory(|m| m.top_modal_layer()).is_some()
    }

    fn keys(&mut self, ctx: &Context) {
        // A family's text being written on its canvas takes the keys as a note does (`editor/writing.rs`).
        if self.text_type_dialog.is_none()
            && self.text_types_dialog.is_none()
            && !ctx.egui_wants_keyboard_input()
            && self.active_family().is_some_and(|ed| ed.writing.is_some() && !ed.modal())
        {
            let model = std::sync::Arc::clone(&self.session.model);
            if let Some(ed) = self.active_family_mut() {
                ed.write_keys(ctx, &model);
            }
            return;
        }
        // A note being written takes the keys, but for a field's that has them; another tool finishes it.
        if self.note_edit.is_some() {
            if !matches!(self.tool, Tool::Text | Tool::Modify) {
                self.finish_note();
            } else if !ctx.egui_wants_keyboard_input() && self.text_type_dialog.is_none() && self.text_types_dialog.is_none() {
                self.note_keys(ctx);
                return;
            }
        }
        // The Project Browser takes Delete while it is the one last clicked, and its rows are picked; a dialog or a field
        // takes the key first. A palette hidden or behind another tab keeps no focus.
        let browser_visible = !self.family_doc()
            && self.docking.stack_of(crate::dock::Palette::Browser).and_then(|s| s.shown()) == Some(crate::dock::Palette::Browser);
        if !browser_visible || ctx.memory(|m| m.top_modal_layer()).is_some() {
            self.browser_focus = false;
        }
        if ctx.input(|i| i.pointer.any_click()) {
            let inside = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| self.browser_rect.contains(p));
            self.browser_focus = inside && browser_visible;
        }
        // A dialog takes the keys while it's open, and a family document's tab has its own (`family_keys`).
        if self.keys_taken(ctx) || self.active_family().is_some() {
            return;
        }
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        // Delete reaches the Project Browser before the shortcut cycle: Del is also a shortcut (`cmd.delete`), and a focused
        // widget (a browser row is one) would otherwise keep it from the picked rows. A text field keeps the key first.
        if self.browser_focus
            && !ctx.text_edit_focused()
            && (pressed(Modifiers::NONE, Key::Delete) || pressed(Modifiers::NONE, Key::Backspace))
        {
            self.typed.clear();
            self.browser_delete();
            return;
        }
        // A second F2 while the name is being edited selects the whole name, as File Explorer does, rather than opening a
        // second editor; the field, which has the keyboard, would otherwise take the key for nothing.
        if self.browser_edit.is_some() && pressed(Modifiers::NONE, Key::F2) {
            if let Some(edit) = &mut self.browser_edit {
                edit.focus = true;
                edit.select_all = true;
            }
            return;
        }
        // Esc gives up the name being edited. egui has taken the field's focus by now, and left to the field, losing the focus
        // would save it.
        if self.browser_edit.is_some() && pressed(Modifiers::NONE, Key::Escape) {
            self.browser_edit = None;
            self.status = Status::default();
            return;
        }
        // So it does the label of a title block being typed over on its sheet.
        if self.paper.labels.typing() && pressed(Modifiers::NONE, Key::Escape) {
            self.paper.labels.cancel();
            return;
        }
        // So it does the heading or the cell being written in a schedule.
        if self.schedule_writes() && pressed(Modifiers::NONE, Key::Escape) {
            self.schedule_escape();
            return;
        }
        // Space in Walls' Outline's Offset field turns a centre-line offset from the inside to the outside, instead of
        // typing a space.
        let units = self.session.model.units;
        if self.outline_pending
            && self.outline_side == crate::sketch::OutlineSide::Axis
            && space_flips(ctx, "outline-offset", &mut self.outline_offset, units, &mut self.outline_flip)
        {
            return;
        }
        // Space in Pick Walls' Offset field flips the line to the other face of its wall.
        if matches!(self.tool, Tool::SketchPick) && space_flips(ctx, "pick-offset", &mut self.pick_offset, units, &mut self.pick_flip) {
            return;
        }
        // Space in the Offset field flips the side the offset is drawn on, instead of typing a space: the preview and
        // the line the last click makes follow it.
        if self.target().is_some()
            && self.shape().takes_offset()
            && space_flips(ctx, "draw-offset", &mut self.drawing.offset, units, &mut self.drawing.offset_flip)
        {
            return;
        }
        if ctx.input(|i| i.pointer.any_click()) {
            self.typed.clear();
        }
        let events: Vec<Event> = ctx.input(|i| i.events.clone());
        // A text field keeps its letters, but Save, Save As, Open, New, Find and Settings may be
        // pressed there: they do not take text away.
        // F2 renames the row picked in the Project Browser, before the shortcuts: F2 may be bound to a tool, and the
        // browser's Rename is the function key Revit's is. With no row picked it falls through to its shortcut (Floor
        // Plan by default), so the browser does not swallow a key it has nothing to rename.
        let picked = self.browser_ren.as_ref().is_some_and(|ren| self.ren_exists(ren));
        if self.browser_focus && picked && !ctx.text_edit_focused() && self.browser_f2_renames() && pressed(Modifiers::NONE, Key::F2) {
            self.begin_browser_rename(None);
            return;
        }
        if ctx.egui_wants_keyboard_input() {
            self.typed.clear();
            self.global_shortcuts(ctx, &events);
            return;
        }
        // The Project Browser's rows keep the arrows, Home, End and Enter while it has the focus. A field, a rename, an
        // open dialog (handled above) or a manual tool keeps its keys; Enter opens only when the tool is Modify.
        if self.browser_focus && !ctx.text_edit_focused() && self.browser_edit.is_none() {
            let rows = !self.browser_rows.is_empty();
            if rows {
                let mut down = 0;
                while pressed(Modifiers::NONE, Key::ArrowDown) {
                    down += 1;
                }
                if down > 0 {
                    for _ in 0..down {
                        self.browser_step(1);
                    }
                    return;
                }
                let mut up = 0;
                while pressed(Modifiers::NONE, Key::ArrowUp) {
                    up += 1;
                }
                if up > 0 {
                    for _ in 0..up {
                        self.browser_step(-1);
                    }
                    return;
                }
                if pressed(Modifiers::NONE, Key::Home) {
                    while pressed(Modifiers::NONE, Key::Home) {}
                    self.browser_edge(false);
                    return;
                }
                if pressed(Modifiers::NONE, Key::End) {
                    while pressed(Modifiers::NONE, Key::End) {}
                    self.browser_edge(true);
                    return;
                }
            }
            let can_open = self.tool == Tool::Modify
                && self.sketch.is_none()
                && self.dimension_refs_edit.is_none()
                && !self.picking_pattern_lines()
                && self.roof_edge_edit.is_none()
                && self.browser_has_selection();
            if can_open && pressed(Modifiers::NONE, Key::Enter) {
                self.browser_open_selected(ctx);
                return;
            }
        }
        // Chords first: an exact match, on the physical key, so Ctrl+D and Ctrl+Shift+D are two
        // different bindings and a Russian layout still gives Ctrl+D. Ctrl is never part of a sequence:
        // a combination runs only when Keyboard Shortcuts assigned it.
        let mut handled: Vec<(Key, Option<Key>, Modifiers)> = Vec::new();
        for event in &events {
            let Event::Key { key, physical_key, pressed: true, repeat: false, modifiers, .. } = event else { continue };
            let physical = physical_key.unwrap_or(*key);
            // While sketching, Ctrl+Z takes back a line; the model's Undo waits for Finish.
            if self.sketch.is_some() && modifiers.command && !modifiers.shift && !modifiers.alt && physical == Key::Z {
                handled.push((*key, *physical_key, *modifiers));
                self.typed.clear();
                self.unsketch();
                continue;
            }
            let chord = shortcuts::KeyChord::from_event(physical, *modifiers);
            if let Some(action) = self.shortcuts.action_for_chord(&chord).cloned() {
                handled.push((*key, *physical_key, *modifiers));
                self.typed.clear();
                // Mid-chain, undo is the chain's: a typed number goes first, as in a field; then the point and the segment
                // built to it, never a step of the model behind it. A chain has no redo.
                if action.as_ref() == "cmd.undo" && self.chain_active() {
                    if self.typed_length.is_empty() && self.drawing.other.is_empty() {
                        self.undo_chain_point();
                    } else {
                        self.clear_typed();
                    }
                    continue;
                }
                if action.as_ref() == "cmd.redo" && self.chain_active() {
                    continue;
                }
                // A whole-selected field in hand takes Delete first: the number goes, not the selection
                // behind it. The field is cleared here, as the contextual keys would, and the event is
                // consumed so no second handler deletes an element.
                if action.as_ref() == "cmd.delete" && self.drawing.selected && modifiers.is_none() && physical == Key::Delete {
                    self.typed_length.clear();
                    self.drawing.selected = false;
                    handled.push((*key, *physical_key, *modifiers));
                    continue;
                }
                self.run_shortcut(ctx, &action);
            }
        }
        consume_key_events(ctx, &handled);

        // Ctrl+A with a reading field in hand selects that field for overwrite, as a text field does: it is taken before
        // the two-letter shortcuts, so it neither waits for a second letter nor reaches the canvas's Select All.
        if self.drawing.armed && self.line_angle_field() && pressed(Modifiers::COMMAND, Key::A) {
            self.drawing.selected = true;
            self.typed.clear();
        }
        // Ctrl+C, Ctrl+X and Ctrl+V: the selection to the clipboard, and back.
        if self.sketch.is_none() {
            self.clipboard_events(ctx);
        }
        if self.orbit.placement_drag_active() && (pressed(Modifiers::SHIFT, Key::Escape) || pressed(Modifiers::NONE, Key::Escape)) {
            self.orbit.cancel_placement_drag();
            self.status = Status::default();
            return;
        }
        // Contextual keys of a tool: Esc, Enter, Tab, Backspace, Space and the arrows are reserved.
        if pressed(Modifiers::NONE, Key::Escape) {
            self.typed.clear();
            self.schedule_escape();
            // A custom fill pattern picked is brought back, as Underlay Settings' Move or Rotate is stopped.
            // A tag's leader's grip or a sweep's end is let go. A pattern picked is let go of first, its element staying selected.
            let picked = matches!(self.tool, Tool::Modify) && self.picked_pattern().is_some();
            if picked {
                (self.pattern_picked, self.status) = (None, Status::default());
            } else if !self.orbit.drop_sweep_grip()
                && !self.cancel_tag_grip()
                && !self.cancel_pattern_pick()
                && !self.cancel_underlay_edit()
            {
                // Check Guards, Find/Replace and Spelling stand beside the drawing: a tool in hand is put down before they close.
                if matches!(self.tool, Tool::Modify) && self.guard_check.is_some() {
                    self.guard_check = None;
                } else if matches!(self.tool, Tool::Modify) && (self.find_replace.is_some() || self.spelling.is_some()) {
                    (self.find_replace, self.spelling) = (None, None);
                } else {
                    self.escape();
                }
            }
        }
        // Enter ends the 3D view's measured chain where it is.
        if self.sheet == Sheet::View3D
            && matches!(self.tool, Tool::Measure(_))
            && self.orbit.chain.len() >= 2
            && self.orbit.chain_done.is_none()
            && pressed(Modifiers::NONE, Key::Enter)
        {
            self.orbit.chain_done = Some(false);
        }
        // Enter confirms Edit Dimension References; else it places a typed length, else builds the wall chain.
        let mut enter = pressed(Modifiers::NONE, Key::Enter);
        // Picking the local origin takes no Enter.
        if matches!(self.from_snap, Some(canvas::FromSnap::Reference)) {
            enter = false;
        }
        // Excavate's picking ends with Enter, as with Finish Picking.
        if enter && self.tool == Tool::DormerCut {
            self.dormer_cut_finish();
            enter = false;
        }
        // Place Multiple ends with Enter, as with Esc, what was pasted last staying selected.
        if enter && self.tool == Tool::Paste && self.paste_multiple {
            self.set_tool(Tool::Modify);
            self.status = Status::default();
            enter = false;
        }
        if enter && self.tool == Tool::AlignMaterial {
            self.finish_align_material();
            enter = false;
        }
        if enter && matches!(self.tool, Tool::Excavate(..)) {
            self.excavate_picked();
            enter = false;
        }
        // Scale's length is typed in its own popup, which takes its Enter.
        if matches!(self.tool, Tool::Scale(_) | Tool::Array(crate::array::Step::Choose)) {
            enter = false;
        }
        // Enter takes the chain Tab lit, as a click on it would, before a tool's own chain. Modes that own Enter for
        // themselves come first: a pattern's lines are finished and a dimension's references confirmed, not selected.
        let enter_owned = self.dimension_refs_edit.is_some() || self.picking_pattern_lines() || self.roof_edge_edit.is_some();
        if enter && !enter_owned && matches!(self.tool, Tool::Modify) {
            let chain = self.canvas.chain_members();
            if !chain.is_empty() {
                self.pick_up(chain, Modifiers::NONE);
                self.canvas.chain_clear();
                enter = false;
            } else if matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_))
                && let Some(id) = self.canvas.hover_candidate()
            {
                // The highlighted candidate, not the first thing pick_all names: Enter takes what Tab lit.
                self.pick_up(vec![id], Modifiers::NONE);
                enter = false;
            }
        }
        if enter
            && matches!(self.tool, Tool::Modify)
            && let Some(sk) = self.sketch.as_mut()
            && sk.chain_enter()
        {
            enter = false;
        }
        // Enter in a family document takes the chain Tab lit there.
        if enter && let Some(ed) = self.active_family_mut() {
            let chain = ed.views.chain_members();
            if !chain.is_empty() {
                ed.selection.apply(&chain, crate::editor::select_box::How::Replace);
                ed.views.chain_clear();
                enter = false;
            }
        }
        // Array takes a length typed in any view: the next point that far toward the cursor.
        let typing = !self.typed_length.trim().is_empty() || !self.drawing.other.trim().is_empty();
        if enter && typing && self.array_enter() {
            enter = false;
        }
        if enter && let Sheet::Section(view) = self.sheet {
            match (&self.tool, self.typed_angle()) {
                (&Tool::Rotate { centre, .. }, Some(angle)) if self.picked_pattern().is_some() => {
                    self.typed_length.clear();
                    self.turn(centre, angle);
                }
                _ => self.vertical_enter(view),
            }
            enter = false;
        }
        if enter && self.dimension_refs_edit.is_some() {
            self.commit_dimension_refs();
            enter = false;
        }
        // Enter in Modify with nothing to take or finish starts the last tool again, as Revit's Repeat.
        if enter
            && self.tool == Tool::Modify
            && self.sketch.is_none()
            && self.selection.is_empty()
            && self.typed_length.is_empty()
            && self.drawing.other.is_empty()
            && !self.recent_tools.is_empty()
        {
            self.repeat_tool(0);
            enter = false;
        }
        // A drafting view is its own 2D sheet: its drawing's keys work there as a plan's do, the view standing in for the level.
        let flat = match self.sheet {
            Sheet::Drafting(id) => Some(id),
            _ => None,
        };
        if enter && let Some(level) = self.plan_level().or(flat) {
            match (&self.tool, self.typed_length.is_empty() && self.drawing.other.is_empty()) {
                (&Tool::Rotate { centre, .. }, false) if let Some(angle) = self.typed_angle() => {
                    self.typed_length.clear();
                    self.turn(centre, angle);
                }
                (&Tool::RotateNorth { centre, .. }, false) if let Some(angle) = self.typed_angle() => {
                    self.typed_length.clear();
                    self.rotate_project_north(Some(angle), Some(centre));
                }
                _ if self.picking_pattern_lines() => self.finish_pattern_lines(),
                (Tool::Railing(_), true) => self.finish_railing(level),
                (Tool::Ramp(_), true) => self.finish_ramp_path(level),
                (Tool::Stair(_), true) if self.stair_shape == StairShape::Risers => self.finish_stair_sketch(level),
                (Tool::Stair(_), true) if self.stair_shape != StairShape::Spiral => self.finish_stair_path(level),
                (Tool::Mass(_), true) => self.finish_mass(level),
                (Tool::ToposolidPoints { .. }, true) => self.finish_toposolid_points(),
                (Tool::DetailLine(_), true) => self.finish_detail_line(self.plan_key().or(flat).unwrap_or(level)),
                (Tool::DetailLine(_), false) => self.place_typed(level),
                (Tool::SketchLine(_), true) if self.shape().open_ended() => self.finish_open_shape(),
                (_, true) if flat.is_none() => self.finish_wall(),
                (_, false) if flat.is_none() => self.place_typed(level),
                _ => {}
            }
            // A snap override typed was for that point.
            self.snap_once = None;
        }
        // Backspace, read once, goes to the first of these that wants it; with none, it deletes the selection as Delete
        // does, since a Mac's keyboard has no Delete key (its "delete" is Backspace).
        let mut backspace = pressed(Modifiers::NONE, Key::Backspace);
        if backspace && self.drawing.selected {
            // A whole-selected field is cleared by Backspace, not clipped a digit at a time: the number goes and the field
            // catches up with the pointer again.
            self.typed_length.clear();
            self.drawing.selected = false;
            backspace = false;
        } else if backspace && !self.typed_length.is_empty() {
            self.typed_length.pop();
            backspace = false;
        }
        // Backspace in a wall or detail line chain takes its last point back, and the segment built to it, so the model and
        // the chain stay one drawing.
        if backspace && self.typed_length.is_empty() && self.drawing.other.is_empty() && self.chain_active() {
            self.undo_chain_point();
            backspace = false;
        }
        // Backspace in Dormer Cut takes its last pick back.
        if backspace && self.tool == Tool::DormerCut {
            self.dormer_cut_back();
            backspace = false;
        }
        // Backspace while a dimension is being picked takes its last reference out.
        if backspace
            && self.typed_length.is_empty()
            && self.dim_edit.is_none()
            && self.dimension_refs_edit.is_none()
            && let Tool::Dimension(_, refs) = &mut self.tool
        {
            refs.pop();
            backspace = false;
        }
        // A dimension being picked or edited keeps Backspace, as it always has, whatever it did.
        if matches!(self.tool, Tool::Dimension(..)) || self.dim_edit.is_some() || self.dimension_refs_edit.is_some() {
            backspace = false;
        }
        if pressed(Modifiers::NONE, Key::Delete) || backspace {
            // While a field is whole-selected, Delete empties that field rather than deleting the selection.
            if self.drawing.selected {
                self.typed_length.clear();
                self.drawing.selected = false;
            } else if self.browser_focus {
                // With the browser focused, Del takes its picked rows and never the view's selection behind them: on an
                // empty picking it does nothing.
                self.browser_delete();
            } else {
                self.delete();
            }
        }
        // The arrow keys nudge the selection, as Revit's do.
        self.nudge_keys(ctx);
        // consume_key also matches Alt/Shift and key repeats. Only an unmodified downstroke turns a wall,
        // a door or a window, so holding Shift or Space cannot fill the Undo history.
        let plain_space =
            |e: &Event| matches!(e, Event::Key { key: Key::Space, pressed: true, repeat: false, modifiers: Modifiers::NONE, .. });
        // Space on a component or a column taken up again, dragged or alone in the selection: a quarter turn, as Revit's.
        if ctx.input(|i| i.events.iter().any(plain_space)) && self.area_set().is_none() && self.space_turn() {
            pressed(Modifiers::NONE, Key::Space);
        }
        if matches!(self.tool, Tool::Door | Tool::Window | Tool::Modify)
            && ctx.input(|i| i.events.iter().any(plain_space))
            && self.opening_space()
        {
            pressed(Modifiers::NONE, Key::Space);
        }
        // Space on selected tags, or in the Tag tool, switches Horizontal and Vertical, as Revit's does.
        if matches!(self.tool, Tool::Tag | Tool::MaterialTag | Tool::Keynote | Tool::Modify)
            && ctx.input(|i| i.events.iter().any(plain_space))
            && self.tag_space()
        {
            pressed(Modifiers::NONE, Key::Space);
        }
        // Space in Modify that neither turned nor flipped the selection steps its symbols' labels round; Ctrl+Space always does.
        if self.tool == Tool::Modify && ctx.input(|i| i.events.iter().any(plain_space)) && self.flippable().is_empty() && self.label_cycle()
        {
            pressed(Modifiers::NONE, Key::Space);
        }
        let ctrl_space = |e: &Event| {
            matches!(e, Event::Key { key: Key::Space, pressed: true, repeat: false, modifiers, .. }
                if modifiers.command && !modifiers.alt && !modifiers.shift)
        };
        if self.tool == Tool::Modify && ctx.input(|i| i.events.iter().any(ctrl_space)) && self.label_cycle() {
            pressed(Modifiers::COMMAND, Key::Space);
        }
        // Space while rotating: on a sheet a quarter turn of the viewport, and the tool stays; elsewhere the next click
        // places the centre, as Revit's Space does.
        let on_sheet = matches!(self.sheet, Sheet::Paper(_));
        let mut turn = None;
        if let Tool::Rotate { place, start, centre } = &mut self.tool {
            if on_sheet {
                if pressed(Modifiers::NONE, Key::Space) {
                    turn = Some((*centre, 90.0));
                } else if pressed(Modifiers::SHIFT, Key::Space) {
                    turn = Some((*centre, -90.0));
                }
            } else if pressed(Modifiers::NONE, Key::Space) {
                *place = true;
                *start = None;
            }
        } else if let Tool::RotateNorth { place, start, .. } = &mut self.tool
            && pressed(Modifiers::NONE, Key::Space)
        {
            *place = true;
            *start = None;
        }
        if let Some((centre, angle)) = turn {
            self.turn_keep(centre, angle);
            // The quarter turn moves the frame: the next click starts its ray afresh.
            if let Tool::Rotate { start, .. } = &mut self.tool {
                *start = None;
            }
        }
        // Space while Walls' Outline follows a centre line: its offset goes from the loop's inside to its outside.
        if self.outline_pending && self.outline_side == crate::sketch::OutlineSide::Axis && pressed(Modifiers::NONE, Key::Space) {
            self.outline_flip = !self.outline_flip;
        }
        // Space while Pick Walls is on: its line goes to the other face of the wall.
        if matches!(self.tool, Tool::SketchPick) && pressed(Modifiers::NONE, Key::Space) {
            self.pick_flip = !self.pick_flip;
        }
        // Space in Dormer Cut takes a wall on its other side.
        if self.tool == Tool::DormerCut && pressed(Modifiers::NONE, Key::Space) {
            self.dormer_cut.flip = !self.dormer_cut.flip;
        }
        // And on area lines' Pick Walls.
        if self.tool == Tool::AreaWalls && pressed(Modifiers::NONE, Key::Space) {
            self.areas.flip = !self.areas.flip;
        }
        // Space while a Draw tool is on: its Offset goes to the other side, in the preview and in what the click makes.
        if self.target().is_some() && self.shape().takes_offset() && pressed(Modifiers::NONE, Key::Space) {
            self.drawing.offset_flip = !self.drawing.offset_flip;
        }
        // Space steps the Dimension tool's lay: Auto, Aligned, Horizontal, Vertical.
        if let Tool::Dimension(mode, _) = &mut self.tool
            && pressed(Modifiers::NONE, Key::Space)
        {
            *mode = mode.next();
        }
        if matches!(self.tool, Tool::Component | Tool::Fixture(_)) && pressed(Modifiers::NONE, Key::Space) {
            self.component_angle = (self.component_angle + 90.0) % 360.0;
        }
        // F8 is the one function key for the guides. F11 is free: the system may use it for full screen.
        if pressed(Modifiers::NONE, Key::F8) {
            self.toggle_alignment_guides();
        }
        // Q marks the point or edge under the pointer as a temporary snap reference, before the first point too.
        // Q also starts the Quantities sequence (QT): it joins the sequence buffer, so the pin and the
        // shortcut can share the key.
        if pressed(Modifiers::NONE, Key::Q) && matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_)) {
            self.pin_under_cursor();
            self.sequence_letter(ctx, 'Q');
            ctx.request_repaint();
        }
        // O sets the local origin at the snapped point under the pointer, as Vertex BD's Q does: the next point is typed
        // from it. O also starts sequences (OF), so it joins the sequence buffer too; one already begun (SO), in an earlier
        // frame or earlier in this one, takes it alone.
        let o_first = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Key { key, physical_key, pressed: true, modifiers, .. }
                    if !modifiers.ctrl && !modifiers.alt && !modifiers.command =>
                {
                    Some(physical_key.unwrap_or(*key))
                }
                _ => None,
            }) == Some(Key::O)
        });
        if o_first
            && self.typed.is_empty()
            && self.can_snap_from()
            && self.typed_length.trim().is_empty()
            && !self.origin_typing()
            && pressed(Modifiers::NONE, Key::O)
        {
            self.set_local_origin();
            self.sequence_letter(ctx, 'O');
            ctx.request_repaint();
        }
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect()
        });
        // A local origin's table (X, Y, Z, length, angle) takes the keys while it is open.
        let from_origin = matches!(self.from_snap, Some(canvas::FromSnap::Origin { .. }));
        // A digit starts a length while a tool is picking its next point, and everything typed
        // after it (feet, inches, fractions, a unit) is the length's until Enter. Letters typed
        // without Ctrl are no shortcut.
        for ch in typed.chars().filter(|_| !from_origin) {
            let listening = self.from_snap.is_none() && (self.base().is_some() || self.filleting() || self.rotating());
            // A bearing west of east is negative, so the angle field takes its sign; Rotate always has.
            let negative_angle = self.drawing.field == 1 && self.line_angle_field();
            let sign = ch == '-' && (self.rotating() || negative_angle) && self.typed_length.is_empty();
            if listening && (ch.is_ascii_digit() || ch == '.' || sign || !self.typed_length.is_empty()) {
                // The field `Tab` armed holds what is selected, so the first digit replaces it instead of appending.
                if self.drawing.selected {
                    self.typed_length.clear();
                    self.drawing.selected = false;
                }
                self.drawing.armed = true;
                self.typed_length.push(ch);
            }
        }

        // A sequence is typed on the keyboard's row without Ctrl (W and A for Wall), as Revit's are; a tool taking a
        // typed length keeps the digits and the letters after them, so a length never becomes a sequence.
        let listening = self.base().is_some() || self.filleting() || self.rotating() || from_origin;
        self.sequences(ctx, listening);
        self.sequence_waited(ctx);
    }

    /// The sequence keys typed this frame: one that starts a two- or three-key binding waits for the next, and one that
    /// starts none is dropped. Only Ctrl-free keys come here, so a combination runs solely as Keyboard Shortcuts
    /// assigned it; `listening` is true while a tool takes a typed length, when a digit is the length's and no sequence's.
    fn sequences(&mut self, ctx: &Context, listening: bool) {
        let taking = !self.typed_length.is_empty() || self.origin_typing();
        let letters = ctx.input_mut(|i| {
            let events = std::mem::take(&mut i.events);
            let mut out = Vec::new();
            let mut kept = Vec::with_capacity(events.len());
            for event in events {
                let letter = match &event {
                    Event::Key { key, physical_key, pressed: true, repeat: false, modifiers, .. }
                        if !modifiers.ctrl && !modifiers.alt && !modifiers.mac_cmd && !modifiers.command =>
                    {
                        let physical = physical_key.unwrap_or(*key);
                        crate::shortcuts::is_sequence_key(physical).then_some(physical)
                    }
                    _ => None,
                };
                let Some(physical) = letter else {
                    kept.push(event);
                    continue;
                };
                // A digit is a typed length while a tool takes one, and a letter after one is the length's too.
                let digit = physical.name().chars().next().is_some_and(|c| c.is_ascii_digit());
                if taking || (listening && digit) {
                    kept.push(event);
                    continue;
                }
                out.push(physical);
            }
            i.events = kept;
            out
        });
        for physical in letters {
            let Some(letter) = physical.name().chars().next() else { continue };
            self.sequence_letter(ctx, letter);
        }
    }

    /// A sequence key typed: with the one before it, a shortcut; if the two are no binding, the first is dropped and the
    /// second waits in its place. A plain letter that no sequence names does nothing at all.
    fn sequence_letter(&mut self, ctx: &Context, letter: char) {
        self.typed.push(letter);
        self.typed_at = ctx.input(|i| i.time);
        loop {
            // A letter that begins no binding is no part of a sequence, and is dropped at once.
            let first_started = self.typed.chars().next().and_then(crate::shortcuts::key_of_char);
            if first_started.is_some_and(|k| !self.shortcuts.sequence_starts_with(k)) {
                self.typed.remove(0);
                continue;
            }
            if self.typed.len() < 2 {
                return;
            }
            if let Some(action) = self.shortcuts.action_for_text(&self.typed) {
                self.typed.clear();
                self.run_shortcut(ctx, &action);
                return;
            }
            // A pair that starts a three-key binding waits for its third letter.
            if self.typed.len() == 2 && self.shortcuts.text_starts_three(&self.typed) {
                return;
            }
            // The first letter began no binding: it is dropped, and the one after it waits in its place.
            self.typed.remove(0);
        }
    }

    /// A letter left waiting for its second is forgotten after [`SEQUENCE_WAIT`], so a stray key never completes a pair
    /// much later.
    fn sequence_waited(&mut self, ctx: &Context) {
        if self.typed.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let left = SEQUENCE_WAIT - (now - self.typed_at);
        if left > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
            return;
        }
        self.typed.clear();
    }

    /// Runs the action a shortcut names, saying so in the status bar when it has nothing to do here.
    fn run_shortcut(&mut self, ctx: &Context, action: &shortcuts::ActionId) {
        if !self.execute_action(ctx, action) {
            self.status = Status { text: t("That shortcut has nothing to do here").to_string(), error: true, folders: Vec::new() };
        }
    }

    /// The arrow keys move what Modify has selected a step across the view, as Revit's nudge does: right, left, up or down on
    /// screen in a plan however it is turned, along its line or up in a section or an elevation. A step is [`NUDGE_PX`] pixels
    /// at the view's zoom ([`nudge_step`]), and Shift makes it ten. Each press is one Move, so Undo takes them back one by one,
    /// and Move's rules hold: doors and windows slide along their walls, joined walls stretch, pinned elements stay.
    fn nudge_keys(&mut self, ctx: &Context) {
        if !matches!(self.tool, Tool::Modify) || self.selection.is_empty() || self.sketch.is_some() {
            return;
        }
        let key = match self.sheet {
            Sheet::Plan(k) | Sheet::Ceiling(k) | Sheet::Section(k) | Sheet::Drafting(k) => k,
            _ => return,
        };
        let Some(view) = self.canvas.view(key) else { return };
        // Steps right and up on screen. Shift's first: a plain arrow's pattern matches one pressed with Shift too.
        let mut steps = P2(0.0, 0.0);
        for (k, dir) in [
            (Key::ArrowRight, P2(1.0, 0.0)),
            (Key::ArrowLeft, P2(-1.0, 0.0)),
            (Key::ArrowUp, P2(0.0, 1.0)),
            (Key::ArrowDown, P2(0.0, -1.0)),
        ] {
            for (m, n) in [(Modifiers::SHIFT, 10.0), (Modifiers::NONE, 1.0)] {
                let count = ctx.input_mut(|i| i.count_and_consume_key(m, k));
                steps = steps + dir * (n * count as f64);
            }
        }
        if steps.length() == 0.0 {
            return;
        }
        // Screen right and up as the model's directions: a plan oriented to true north is turned on screen.
        let o = view.mm((0.0, 0.0));
        let (right, up) = ((view.mm((1.0, 0.0)) - o).unit(), (view.mm((0.0, -1.0)) - o).unit());
        let by = (right * steps.0 + up * steps.1) * nudge_step(view.scale);
        if !by.is_finite() {
            return;
        }
        let by = [(by.0 * 1e3).round() / 1e3 + 0.0, (by.1 * 1e3).round() / 1e3 + 0.0];
        if self.shift_pattern(P2(by[0], by[1])) {
            return;
        }
        let ids = self.selection.clone();
        match self.sheet {
            Sheet::Section(view) => self.run("move", json!({"view": view, "ids": ids, "by": by})),
            _ => self.run("move", json!({"ids": ids, "by": by})),
        };
    }

    /// The shortcuts a text field leaves alone: Save, Save As, Open, New, Find, Settings, Export PDF and Properties; and Undo
    /// and Redo where a schedule's grid has the keyboard, which keeps Ctrl+F for its own Find.
    fn global_shortcuts(&mut self, ctx: &Context, events: &[Event]) {
        const ALLOWED: &[&str] = &[
            "cmd.save",
            "ui.file.save_as",
            "cmd.open",
            "cmd.new",
            "ui.find",
            "ui.settings",
            "ui.settings.shortcuts",
            "ui.file.export_pdf",
            "ui.palette.properties",
        ];
        let grid = self.schedule_has_keys(ctx);
        let mut handled: Vec<(Key, Option<Key>, Modifiers)> = Vec::new();
        for event in events {
            let Event::Key { key, physical_key, pressed: true, repeat: false, modifiers, .. } = event else { continue };
            let physical = physical_key.unwrap_or(*key);
            let chord = shortcuts::KeyChord::from_event(physical, *modifiers);
            let Some(action) = self.shortcuts.action_for_chord(&chord).cloned() else { continue };
            let allowed = match action.as_ref() {
                "cmd.undo" | "cmd.redo" => grid && self.sketch.is_none() && !self.chain_active(),
                "ui.find" if grid && physical == Key::F => false,
                id => ALLOWED.contains(&id),
            };
            if !allowed {
                continue;
            }
            handled.push((*key, *physical_key, *modifiers));
            self.typed.clear();
            self.execute_action(ctx, &action);
        }
        consume_key_events(ctx, &handled);
    }

    /// Revit's two-key shortcuts, kept for the family document and for tests. The window's own
    /// input path reads physical keys in [`BimApp::keys`].
    #[cfg(test)]
    fn shortcut(&mut self) -> bool {
        let Some(action) = self.shortcuts.action_for_text(&self.typed) else { return false };
        let ctx = Context::default();
        self.execute_action(&ctx, &action)
    }

    /// The snaps in force for the next point picked: Manage > Snaps, unless a shortcut (SE, SM, SI,
    /// SC, SP, SN, SO) has overridden them for it.
    pub(crate) fn snaps_now(&self) -> Snaps {
        self.snap_once.map_or(self.snaps, Once::snaps)
    }

    /// What the status bar says of a snap override waiting for the next point.
    fn snap_note(&self) -> Option<String> {
        if matches!(self.from_snap, Some(canvas::FromSnap::Reference)) {
            return Some(t("Snap From: pick a reference point.").to_string());
        }
        match self.snap_once? {
            Once::Only(kind) => Some(tf("Snap: {} (next point)", &[t(kind.name())])),
            Once::Off => Some(t("Snaps off (next point)").to_string()),
        }
    }

    /// Create Similar (CS): the tool that makes what's selected, one element, with its type picked.
    fn create_similar(&mut self) {
        let m = Arc::clone(&self.session.model);
        let picked = match self.selection.as_slice() {
            &[id] => m.elements.get(id).map(|e| (id, e)),
            _ => None,
        };
        let tool = match picked.map(|(_, e)| e) {
            Some(Element::Wall(_)) => Tool::Wall(Vec::new()),
            Some(Element::Door(_)) => Tool::Door,
            Some(Element::Window(_)) => Tool::Window,
            Some(Element::Floor(_)) => Tool::Floor,
            Some(Element::Ceiling(_)) => Tool::Ceiling,
            Some(Element::Soffit(_)) => Tool::Soffit,
            Some(Element::Shaft(_)) => Tool::Shaft(None),
            Some(Element::Mass(_)) => Tool::Mass(Vec::new()),
            Some(Element::Roof(r)) if r.extrusion.is_some() => Tool::ExtrusionRoof(Vec::new()),
            Some(Element::Roof(_)) => Tool::Roof,
            Some(Element::Column(_)) => Tool::Column,
            Some(Element::StructuralColumn(_)) => Tool::Stand("structuralcolumn"),
            Some(Element::Footing(_)) => Tool::Stand("footing"),
            Some(e) if e.run().is_some() => Tool::Run(e.category(), None),
            Some(Element::Component(c)) => self.pick_to_place(c.family.clone(), c.type_name.clone()),
            Some(Element::Stair(_)) => Tool::Stair(Vec::new()),
            Some(Element::Ramp(_)) => Tool::Ramp(Vec::new()),
            Some(Element::Railing(_)) => Tool::Railing(Vec::new()),
            Some(Element::Room(_)) => Tool::Room,
            Some(Element::RoomSeparator(_)) => Tool::RoomSeparator(None),
            Some(Element::AreaLine(_)) => return self.area_line_tool(),
            Some(Element::Area(a)) => {
                (self.areas.name, _) = (a.name.clone(), self.types.insert("area", a.type_name.clone()));
                return self.area_tool();
            }
            Some(Element::Level(_)) => Tool::Level,
            Some(Element::Grid(_)) => Tool::Grid(None),
            Some(Element::RefPlane(_)) => Tool::ReferencePlane(None),
            Some(Element::Dimension(d)) => match d.kind {
                DimKind::Aligned => Tool::Dimension(DimMode::Aligned, Vec::new()),
                DimKind::Linear if d.orient == Some(bimcraft_core::model::Orient::Vertical) => {
                    Tool::Dimension(DimMode::Vertical, Vec::new())
                }
                DimKind::Linear => Tool::Dimension(DimMode::Horizontal, Vec::new()),
                DimKind::Angular => Tool::Angular(Vec::new()),
                k @ (DimKind::Radial | DimKind::Diameter | DimKind::ArcLength) => Tool::Round(k, Vec::new()),
            },
            Some(Element::Text(_)) => Tool::Text,
            Some(Element::DetailLine(l)) => {
                self.line_style.clone_from(&l.style);
                Tool::DetailLine(Vec::new())
            }
            Some(Element::Spot(sp)) if sp.slope => Tool::SpotSlope,
            Some(Element::Spot(sp)) if sp.coordinate => Tool::SpotCoordinate(None),
            Some(Element::Spot(_)) => Tool::Spot,
            Some(Element::NorthArrow(_)) => Tool::NorthArrow,
            Some(Element::Tag(tag)) if self.session.model.tags_material(tag) => Tool::MaterialTag,
            Some(Element::Tag(tag)) if self.session.model.tags_keynote(tag) => Tool::Keynote,
            Some(Element::Tag(_)) => Tool::Tag,
            Some(Element::Section(_)) => Tool::Section(None),
            Some(Element::Elevation(_)) => Tool::Elevation,
            // Nothing, several, or a sheet's viewport: nothing to place one like.
            _ => {
                self.status = Status { text: t("select one element to create one like it first").into(), error: true, folders: Vec::new() };
                return;
            }
        };
        if let Some((id, e)) = picked
            && let Some(name) = element_json(&m, id)["type"].as_str()
        {
            if matches!(e, Element::Column(_)) {
                self.opening_families.remove("column");
            }
            self.types.insert(e.category(), name.to_string());
        }
        self.set_tool(tool);
        // A structural floor's likeness is structural.
        self.floor_structural = matches!(picked.map(|(_, e)| e), Some(Element::Floor(f)) if f.structural);
    }

    /// SA retains the visible-in-view scope; the menus also offer the entire project.
    fn select_all_instances(&mut self) {
        if !self
            .selection
            .iter()
            .filter_map(|id| self.session.model.elements.get(*id))
            .any(|e| bimcraft_core::selection::instance_type(e).is_some())
        {
            self.status = Status { text: t("select an element that has a type first").into(), error: true, folders: Vec::new() };
            return;
        }
        self.select_instances(json!({"ids": self.selection}), context::InstanceScope::View);
    }

    /// Both menus query the same core matching logic. View candidates come from the
    /// active view, including temporary visibility; the project scope omits that limit.
    fn select_instances(&mut self, mut params: Value, scope: context::InstanceScope) {
        if scope == context::InstanceScope::View {
            // The linked view model may draw linked ids; project selection contains only local instances.
            params["within"] =
                json!(self.shown().into_iter().filter(|id| self.session.model.elements.contains_key(id)).collect::<Vec<_>>());
        }
        if let Some(reply) = self.run("select_instances", params) {
            let found = reply["ids"].as_array().map(|ids| ids.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
            self.pick_up(found, Modifiers::NONE);
        }
    }

    /// Match Properties (MA): with one element selected, its type is the one the next element drawn
    /// of its category takes; with several, the `match_properties` command gives the first one's type
    /// to the others of its category.
    pub(crate) fn match_properties(&mut self) {
        let Some(&first) = self.selection.first() else {
            self.status = Status { text: t("Select an element first to match its properties").into(), error: true, folders: Vec::new() };
            return;
        };
        let src = element_json(&self.session.model, first);
        let Some(typ) = src["type"].as_str().filter(|t| !t.is_empty()) else {
            self.status = Status { text: t("The selected element has no type to match").into(), error: true, folders: Vec::new() };
            return;
        };
        if self.selection.len() == 1 {
            if let Some(el) = self.session.model.elements.get(first) {
                if matches!(el, Element::Column(_)) {
                    self.opening_families.remove("column");
                }
                self.types.insert(el.category(), typ.to_string());
            }
            if let Some(f) = src["family"].as_str() {
                self.pick_to_place(f.to_string(), typ.to_string());
            }
            self.status = Status {
                text: tf("Match Properties: source type '{}' selected. Select target elements and press MA again.", &[typ]),
                error: false,
                folders: Vec::new(),
            };
        } else if let Some(r) = self.run("match_properties", json!({"from": first, "ids": &self.selection[1..]})) {
            let n = r["modified"].as_array().map_or(0, Vec::len);
            self.status = Status {
                text: tf("Matched properties: applied type '{}' to {} element(s)", &[typ, &n.to_string()]),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// What the open view shows: what a plan draws, in its view range and crop region; what a
    /// section or an elevation cuts and what its picture shows past its line; in 3D, the whole
    /// model but for what is hidden. Nothing on a sheet or in a schedule has a type to select.
    fn shown(&mut self) -> BTreeSet<Id> {
        let m = self.view_model();
        let owners = |d: render::Drawing| d.owners.into_iter().flatten().collect::<BTreeSet<Id>>();
        // Fitted at any size: what a view shows doesn't depend on it.
        let (w, h) = (1600, 1000);
        match self.sheet {
            Sheet::Plan(level) => owners(render::plan(&m, level, w, h)),
            Sheet::Ceiling(level) => owners(render::ceiling_plan(&m, level, w, h)),
            Sheet::Section(id) => {
                let view = render::section_fit(&m, id, w, h);
                // ponytail: the picture leaves out what's hidden behind something nearer; test the
                // solids against the view's extent if SA should find those too.
                let seen = render::section_picture(&m, id, view, &[]).map(|i| i.shows()).unwrap_or_default();
                owners(render::section(&m, id, view)).into_iter().chain(seen).collect()
            }
            Sheet::Drafting(id) => owners(render::drafting(&m, id, render::drafting_fit(&m, id, w, h))),
            // The whole model, but for what the 3D view open hides.
            Sheet::View3D => {
                let look = bimcraft_core::graphics::Look::of_3d_view(&m, self.active_3d());
                m.elements.keys().copied().filter(|id| look.shows(*id)).collect()
            }
            Sheet::Paper(_) | Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..) => BTreeSet::new(),
        }
    }

    /// The material the Paint tool lays: the one picked while the library has it, else the library's first.
    pub(crate) fn painting(&self) -> Option<String> {
        let m = &self.session.model;
        Some(self.paint_material.clone()).filter(|n| m.materials.contains_key(n)).or_else(|| m.materials.keys().next().cloned())
    }

    /// Wall: Reveal's note that this view isn't one it places in goes once another view or tool is taken up.
    fn forget_reveal_elsewhere(&mut self) {
        if self.status.text == t(orbit::reveals::REVEAL_ELSEWHERE) {
            self.status = Status::default();
        }
    }

    pub(crate) fn set_tool(&mut self, mut tool: Tool) {
        self.ac.marquee = false;
        self.project_tab.clear();
        if self.status.text == t(SOFFIT_IN_PLAN) {
            self.status = Status::default();
        }
        self.forget_reveal_elsewhere();
        self.canvas.cancel_camera_drag();
        if tool == Tool::NorthArrow && self.plan_key().is_none() {
            self.status = Status { text: t("Open a plan to place a north arrow").into(), error: true, folders: Vec::new() };
            return;
        }
        if tool != Tool::Modify {
            self.cancel_roof_edge_edit();
        }
        self.rehost = None;
        self.adaptive_clicks.clear();
        self.detail_start = None;
        if !matches!(tool, Tool::Paste | Tool::PickLevel) {
            self.pasting = None;
        }
        self.note_arrow = None;
        self.note_action = None;
        // Another tool takes the Options Bar: Walls' Outline's own closes, putting no outline in the sketch. The Modify
        // arrow is the one Walls' Outline itself uses, so choosing it leaves the mode on.
        self.sketch_line_chain = None;
        if tool != Tool::Modify {
            self.leave_walls_outline();
        }
        // Trim/Extend to Corner with two lines or walls selected (or picked, sketching) joins them at once, keeping the
        // parts toward their middles; with any other selection it asks for the picks.
        if tool == Tool::Trim(None) && self.corner_selected() {
            return;
        }
        // Paint works in the 3D view, in sections and in elevations: from another, open the 3D view, as the tool asks.
        if matches!(tool, Tool::Paint | Tool::Unpaint) && !matches!(self.sheet, Sheet::View3D | Sheet::Section(_)) {
            self.open_sheet(Sheet::View3D);
        }
        // Scale asks first whether there's anything here it takes, and then how.
        if let Tool::Scale(_) = tool {
            if let Some(why) = self.scale_refused() {
                self.status = Status { text: why, error: true, folders: Vec::new() };
                return;
            }
            tool = Tool::Scale(scale::Step::Choose);
            (self.scaling.error, self.scaling.focused) = (None, false);
        }
        // Array asks how first, as Archicad's Multiply does.
        if let Tool::Array(_) = tool {
            if let Some(why) = self.array_refused() {
                self.status = Status { text: why, error: true, folders: Vec::new() };
                return;
            }
            tool = Tool::Array(array::Step::Choose);
            self.arraying.error = None;
        }
        // Move, Copy, Rotate, Scale and Mirror take the selection; Align, Trim, Split and Offset pick walls, Demolish anything.
        let edits = matches!(
            tool,
            Tool::PickNewHost | Tool::Move(_) | Tool::Copy(_) | Tool::Rotate { .. } | Tool::Scale(_) | Tool::Array(_) | Tool::Mirror { .. }
        );
        let picks = matches!(
            tool,
            Tool::Align(_)
                | Tool::Trim(_)
                | Tool::TrimTo { .. }
                | Tool::Vertex { .. }
                | Tool::Split
                | Tool::CutGeometry { .. }
                | Tool::JoinGeometry { .. }
                | Tool::Offset
                | Tool::Demolish
                | Tool::Linework
        );
        // While sketching, Move, Copy, Rotate and Mirror take the lines picked (`sketch/transform.rs`).
        if self.sketch.is_some() && crate::sketch::transform::transforms(&tool) {
            if self.sketch.as_ref().is_some_and(|sk| sk.picked.is_empty()) {
                self.status = Status { text: t("Pick lines of the sketch first.").into(), error: true, folders: Vec::new() };
                return;
            }
        } else if edits && self.selection.is_empty() {
            self.status = Status { text: t("select what to move, copy, rotate or mirror first").into(), error: true, folders: Vec::new() };
            return;
        }
        // On a sheet, Rotate turns its viewports and notes, not the model behind it.
        if matches!(tool, Tool::Rotate { .. })
            && let Sheet::Paper(sheet) = self.sheet
        {
            // A viewport is never copied: a Copy left on from a plan has nothing to do here.
            self.rotate_copy = false;
            let m = &self.session.model;
            let ok = self.selection.iter().all(|id| match m.elements.get(*id) {
                Some(Element::Viewport(v)) => m.same(v.sheet, sheet),
                Some(Element::Text(n)) => m.same(n.view, sheet),
                _ => false,
            });
            if !ok {
                self.status =
                    Status { text: t("select what to move, copy, rotate or mirror first").into(), error: true, folders: Vec::new() };
                return;
            }
        }
        if tool == Tool::JoinRoofs
            && let Some(text) = self.join_refused()
        {
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        if tool == Tool::Attach && self.selected_attachable().is_empty() {
            self.status = Status { text: t("select the walls or columns to attach first").into(), error: true, folders: Vec::new() };
            return;
        }
        if matches!(tool, Tool::SlopeArrow(_)) && self.selected_floor().is_none() {
            self.status = Status { text: t("select the floor to slope first").into(), error: true, folders: Vec::new() };
            return;
        }
        if matches!(tool, Tool::ModifySubElements | Tool::AddPoint | Tool::AddRemovePoint | Tool::AddSplitLine(_))
            && self.selected_shapeable().is_none()
        {
            self.status = Status { text: t("select the floor or flat roof to shape first").into(), error: true, folders: Vec::new() };
            return;
        }
        // Modify Sub Elements starts with nothing of the shape picked, its Elevation blank until something is.
        if tool == Tool::ModifySubElements && self.tool != Tool::ModifySubElements {
            self.shape_picked.clear();
            self.shape_z.clear();
        }
        if let Tool::Rotate { centre, .. } = &mut tool
            && let Some(middle) = self.middle()
        {
            *centre = middle;
        }
        // A pattern picked in a section or an elevation turns about the middle of its wall's side there, and a slope's about its own.
        if let Tool::Rotate { centre, .. } = &mut tool
            && (matches!(self.sheet, Sheet::Section(_)) || self.pattern_slope.is_some())
            && let Some(middle) = self.pattern_middle()
        {
            *centre = middle;
        }
        if let Tool::RotateNorth { centre, .. } = &mut tool {
            let b = self.session.model.coordinates.base;
            *centre = P2(b[0], b[1]);
        }
        if tool == Tool::Level {
            let top = self.session.model.levels().last().map_or(0.0, |(_, l)| l.elevation);
            self.new_level = (self.session.model.field(top + 3000.0), String::new());
        }
        let shaping = matches!(
            tool,
            Tool::CeilingSlopes(_)
                | Tool::SlopeArrow(_)
                | Tool::ModifySubElements
                | Tool::AddPoint
                | Tool::AddRemovePoint
                | Tool::AddSplitLine(_)
        );
        let placing_grid = matches!(
            tool,
            Tool::CurtainGrid { .. }
                | Tool::CurtainSegment { .. }
                | Tool::SweepReturns { .. }
                | Tool::SweepWalls { .. }
                | Tool::FasciaSegments { .. }
        );
        let digging = matches!(tool, Tool::Excavate(..));
        let keeps = matches!(tool, Tool::Modify | Tool::Attach | Tool::RoofEdge { .. } | Tool::JoinRoofs);
        if !keeps && !shaping && !edits && !placing_grid && !digging {
            // Walls selected stay for Wall: Reveal, whose click on one of them cuts them all.
            let m = &self.session.model;
            self.selection.retain(|id| tool == Tool::WallReveal && m.wall(*id).is_some());
        }
        if tool != Tool::Modify && !picks && (self.sketch.is_some() || Self::tool_tab(&tool)) {
            self.raise_context();
        }
        self.typed.clear();
        self.clear_typed();
        // Insulation and Revision Cloud are the Detail Line tool's; the lines Fillet Arc and Trim/Extend have picked were
        // picked for them, and are not for the tool that comes next. A tool picked anew (Detail Line itself included)
        // leaves its cloud/insulation behind; its own button sets them again after this.
        (self.drawing.insulation, self.drawing.cloud, self.drawing.area) = (None, None, false);
        self.forget_picks();
        self.reveal.finish();
        // The Floor tool makes structural floors only when the Structure tab asks (`structural_floor`).
        self.floor_structural = false;
        if let Tool::Run(category, _) = &tool {
            self.keep_run_options(category);
        }
        if !matches!(tool, Tool::Measure(_)) {
            self.measured = None;
            (self.orbit.chain, self.orbit.chain_done) = (Vec::new(), None);
        }
        self.snap_once = None;
        if self.tool == Tool::AlignMaterial {
            self.align_material_done();
        }
        if tool == Tool::DormerCut {
            self.dormer_cut_begin();
        }
        self.from_snap = None;
        // Another tool places from its centre again; the same one keeps what the menu chose.
        if std::mem::discriminant(&tool) != std::mem::discriminant(&self.tool) {
            self.place_anchor = canvas::Anchor::Centre;
        }
        self.forget_flips();
        self.remember_tool(&tool);
        self.tool = tool;
        // With no fascia type there is nothing to place yet: said now, not after a click.
        if self.fascia_wants_type() {
            self.say_fascia_wants_type();
        }
        // Floor, Ceiling, Roof and Shaft sketch their outline at once, as Revit's do (Walls' Outline puts the walls' in a
        // floor's sketch); Properties does not take the place of the contour.
        if matches!(self.tool, Tool::Floor | Tool::Ceiling | Tool::Roof | Tool::Shaft(_) | Tool::Soffit)
            && self.sketch.is_none()
            && matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_))
            && let Some(level) = self.plan_level()
        {
            let target = match &self.tool {
                Tool::Floor => crate::contour::ContourTarget::Floor { level },
                Tool::Ceiling => crate::contour::ContourTarget::Ceiling { level },
                Tool::Roof => crate::contour::ContourTarget::Roof { level },
                Tool::Soffit => crate::contour::ContourTarget::Soffit { level },
                _ => crate::contour::ContourTarget::Shaft { level },
            };
            self.begin_contour(target);
            return;
        }
        if self.tool == Tool::Soffit && self.sketch.is_none() {
            // Nothing is under way: Properties stays the view's.
            self.tool = Tool::Modify;
            self.status = Status { text: t(SOFFIT_IN_PLAN).into(), error: true, folders: Vec::new() };
        }
        if self.tool == Tool::WallReveal && !matches!(self.sheet, Sheet::View3D | Sheet::Section(_)) {
            self.status = Status { text: t(orbit::reveals::REVEAL_ELSEWHERE).into(), error: false, folders: Vec::new() };
        }
        // In the 3D view the tools that sketch an outline sketch it on the work plane at once.
        if self.sheet == Sheet::View3D
            && self.sketch.is_none()
            && matches!(self.tool, Tool::Floor | Tool::Ceiling | Tool::Roof | Tool::Shaft(_))
        {
            self.sketch_on_work_plane();
        }
    }

    /// The walls among the selection.
    fn selected_walls(&self) -> Vec<Id> {
        self.selection.iter().copied().filter(|id| self.session.model.wall(*id).is_some()).collect()
    }

    /// A click of Trim/Extend to Corner or Trim/Extend Single or Multiple Elements on `hovered`, at plan point `at` (the side kept),
    /// in a plan or the 3D view alike.
    pub(crate) fn trim_click(&mut self, hovered: Option<Id>, at: P2) {
        match (self.tool.clone(), hovered) {
            (Tool::Trim(None), Some(a)) => self.tool = Tool::Trim(Some((a, at))),
            (Tool::Trim(Some((a, keep))), Some(b)) if b != a => {
                self.run("corner", json!({"ids": [a, b], "keep": [[keep.0, keep.1], [at.0, at.1]]}));
                self.tool = Tool::Trim(None);
            }
            (Tool::TrimTo { boundary: None, many }, Some(b)) => self.tool = Tool::TrimTo { boundary: Some(b), many },
            (Tool::TrimTo { boundary: Some(b), many }, Some(id)) if id != b => {
                self.run("trim_extend", json!({"boundary": b, "ids": [id], "keep": [[at.0, at.1]]}));
                if !many {
                    self.tool = Tool::TrimTo { boundary: None, many };
                }
            }
            _ => {}
        }
    }

    /// What's selected that Attach Top/Base takes: the walls and columns.
    pub(crate) fn selected_attachable(&self) -> Vec<Id> {
        let m = &self.session.model;
        let can = |id: &Id| matches!(m.elements.get(*id), Some(Element::Wall(_) | Element::Column(_) | Element::StructuralColumn(_)));
        self.selection.iter().copied().filter(can).collect()
    }

    /// Attach Top/Base's pick, in every view of the model: the selected walls and columns onto roof or floor `id`, then Modify, them
    /// still selected. A toposolid takes walls' bases alone: the ground they stand on.
    pub(crate) fn attach_to(&mut self, id: Id) {
        let field = if self.attach_base { "attach_base" } else { "attach_top" };
        let m = &self.session.model;
        let ground = matches!(m.elements.get(id), Some(Element::Toposolid(_)));
        let takes = |x: &Id| !ground || matches!(m.elements.get(*x), Some(Element::Wall(_)));
        let ids: Vec<Id> = self.selected_attachable().into_iter().filter(takes).collect();
        if ground && (!self.attach_base || ids.is_empty()) {
            let text = t("A toposolid takes walls' bases: choose Base, with walls selected.").to_string();
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        let mut p = json!({"ids": ids});
        p[field] = json!(id);
        if self.run("modify", p).is_some() {
            self.tool = Tool::Modify;
        }
    }

    /// Join Roofs' pick, in every view of the model: the selected roof runs into roof `host`, then Modify, it still selected. What
    /// can't be joined says what to pick instead, and the tool stays on.
    pub(crate) fn join_roof_to(&mut self, host: Option<Id>) {
        use bimcraft_core::model::RoofJoinRefusal as Why;
        let Some(roof) = self.selected_roof() else { return };
        let why = match host {
            Some(host) => self.session.model.roof_join_refusal(roof, host),
            None => Some(Why::NotARoof),
        };
        if let Some(why) = why {
            let text = match why {
                Why::NotARoof => t("There is no roof there to run into. Click the main roof."),
                Why::Itself => t("That is the selected roof itself. Click the roof it runs into."),
                Why::Cycle => t(ROOF_JOIN_CYCLE),
                Why::TooLong => t("A chain can have at most 32 roof joins. Choose another roof."),
                Why::Apart => t("The selected roof isn't over that one anywhere. Move it, or edit its footprint, so they overlap in plan."),
            };
            self.status = Status { text: text.to_string(), error: true, folders: Vec::new() };
            return;
        }
        let Some(host) = host else { return };
        if self.run("modify", json!({"id": roof, "join": host})).is_some() {
            self.tool = Tool::Modify;
            let text = tf("Joined to {}.", &[&canvas::named(&self.session.model, host)]);
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// Unjoin Roofs: the selected roof is whole again.
    pub(crate) fn unjoin_roof(&mut self) {
        if let Some(text) = self.unjoin_refused() {
            self.status = Status { text, error: true, folders: Vec::new() };
            return;
        }
        let Some(roof) = self.selected_roof() else { return };
        if self.run("modify", json!({"id": roof, "join": null})).is_some() {
            self.tool = Tool::Modify;
            self.status = Status { text: t("Unjoined: the roof is whole again.").into(), error: false, folders: Vec::new() };
        }
    }

    /// Why Join Roofs can't start with what is selected, for its greyed button's tip and the status line.
    pub(crate) fn join_refused(&self) -> Option<String> {
        // A roof that already has another running into it may itself run into a third.
        self.selected_roof().is_none().then(|| t(ONE_ROOF).to_string())
    }

    /// Why Unjoin Roofs has nothing to do with what is selected. A roof others run into is joined too, to the eye: it names them.
    pub(crate) fn unjoin_refused(&self) -> Option<String> {
        let Some(roof) = self.selected_roof() else { return Some(t(ONE_ROOF).to_string()) };
        let m = &self.session.model;
        if matches!(m.elements.get(roof), Some(Element::Roof(r)) if r.join.is_some()) {
            return None;
        }
        Some(match m.roofs_joined_to(roof).as_slice() {
            [] => t("This roof isn't joined to another").to_string(),
            [one] => tf("{} runs into this one: select that roof to unjoin it", &[&canvas::named(m, *one)]),
            all => tf("{} roofs run into this one: select one of them to unjoin it", &[&all.len().to_string()]),
        })
    }

    /// The roof selected, when one roof is all that is.
    pub(crate) fn selected_roof(&self) -> Option<Id> {
        match self.selection.as_slice() {
            &[id] if matches!(self.session.model.elements.get(id), Some(Element::Roof(_))) => Some(id),
            _ => None,
        }
    }

    /// Shape Editing's own tools for floor, flat roof or toposolid `id`: small, two by two as the Modify panel's are, so the panels
    /// after them keep their room.
    fn shape_tools(&mut self, ui: &mut egui::Ui, id: Id) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                let tip =
                    msg!("Modify Sub Elements: select a point, a corner or an edge of the top, then type its height on the Options Bar or its label");
                let active = self.tool == Tool::ModifySubElements;
                if small_button(ui, Icon::ModifySubElements, "Modify Sub Elements", active, tip).clicked() {
                    self.set_tool(Tool::ModifySubElements);
                }
                let tip = msg!("Add Point: click on the top to raise or lower it there to the Options Bar's elevation");
                if small_button(ui, Icon::AddPoint, "Add Point", self.tool == Tool::AddPoint, tip).clicked() {
                    self.set_tool(Tool::AddPoint);
                }
                let tip = msg!(
                    "Add or Remove Point: click the top to add a point at the Options Bar's elevation, or click a point of its shape to remove it"
                );
                if small_button(ui, Icon::AddRemovePoint, "Add or Remove Point", self.tool == Tool::AddRemovePoint, tip).clicked() {
                    self.set_tool(Tool::AddRemovePoint);
                }
            });
            ui.horizontal(|ui| {
                // Convert Lines, as Revit's: on while Modify Sub Elements has folding lines selected.
                let tip = msg!("Convert Lines: make the selected folding lines split lines, so the top keeps folding along them");
                let can = self.tool == Tool::ModifySubElements && !self.shape_picked_folds().is_empty();
                if ui.add_enabled_ui(can, |ui| small_button(ui, Icon::ConvertLines, msg!("Convert Lines"), false, tip)).inner.clicked() {
                    self.shape_convert_lines();
                }
                let tip = msg!("Add Split Line: click two points; the top folds along the line between them");
                let active = matches!(self.tool, Tool::AddSplitLine(_));
                if small_button(ui, Icon::AddSplitLine, "Add Split Line", active, tip).clicked() {
                    self.set_tool(Tool::AddSplitLine(None));
                }
                let tip = msg!("Reset Shape: take the points and split lines off, the top flat again");
                if small_button(ui, Icon::ResetShape, "Reset Shape", false, tip).clicked() {
                    self.run("reset_shape", serde_json::json!({"id": id}));
                    self.tool = Tool::Modify;
                }
            });
        });
    }

    /// Shape Editing's Elevation Base on the Options Bar, as Revit's: what its elevations count from.
    fn elevation_base(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Elevation Base:"));
        let now = self.shape_base;
        egui::ComboBox::from_id_salt("shape-elevation-base")
            .selected_text(t(now.name()))
            .show_ui(ui, |ui| {
                for b in crate::shape::Base::ALL {
                    ui.selectable_value(&mut self.shape_base, b, t(b.name()));
                }
            })
            .response
            .labelled_by(l.id);
        if self.shape_base != now {
            self.shape_refresh();
        }
    }

    /// What Shape Editing works on, when it's all that's selected: a floor, a flat roof by footprint, or a toposolid (not a
    /// sub-division).
    pub(crate) fn selected_shapeable(&self) -> Option<Id> {
        match self.selection.as_slice() {
            &[id] if self.session.model.shapeable(id).is_ok() => Some(id),
            _ => None,
        }
    }

    /// The floor selected, when one floor is all that is.
    pub(crate) fn selected_floor(&self) -> Option<Id> {
        match self.selection.as_slice() {
            &[id] if matches!(self.session.model.elements.get(id), Some(Element::Floor(_))) => Some(id),
            _ => None,
        }
    }

    /// While placing a door Space changes only its pending hand; while placing a window it changes the pending face, then the
    /// hand with it. With doors and windows selected, it steps each through all its family can turn.
    fn opening_space(&mut self) -> bool {
        match self.tool {
            Tool::Door | Tool::Window if self.tool_works_in(self.sheet) => return self.place_space(self.tool == Tool::Door),
            Tool::Modify if self.sketch.is_none() => {
                let ids = self.flippable();
                if ids.is_empty() {
                    return false;
                }
                self.run("flip", json!({"ids": ids, "cycle": "auto"}));
            }
            _ => return false,
        }
        true
    }

    /// Space on tags: the Tag tool's next tags, or the selection when it is only tags, go from Vertical to Horizontal, and from
    /// Horizontal or Model to Vertical. False when Space is not the tags'.
    fn tag_space(&mut self) -> bool {
        use bimcraft_core::model::TagOrientation::{Horizontal, Vertical};
        let next = |o| if o == Vertical { Horizontal } else { Vertical };
        match self.tool {
            Tool::Tag | Tool::MaterialTag | Tool::Keynote => self.tag_orientation = Some(next(self.tag_orientation.unwrap_or_default())),
            Tool::Modify if self.sketch.is_none() => {
                let m = &self.session.model;
                let tags: Vec<_> = self
                    .selection
                    .iter()
                    .filter_map(|id| match m.elements.get(*id) {
                        Some(Element::Tag(t)) => Some((*id, t.orientation)),
                        _ => None,
                    })
                    .collect();
                let Some(&(_, first)) = tags.first() else { return false };
                if tags.len() != self.selection.len() {
                    return false;
                }
                let ids: Vec<Id> = tags.iter().map(|(id, _)| *id).collect();
                self.run("modify", json!({"ids": ids, "orientation": next(first)}));
            }
            _ => return false,
        }
        true
    }

    /// Whether every selected element is an opening that Space can turn, so the status can say what Space does.
    fn selection_flips(&self) -> bool {
        let m = &self.session.model;
        !self.selection.is_empty()
            && self.selection.iter().all(|id| m.elements.get(*id).and_then(|e| m.opening_flips(e)).is_some_and(|flips| flips.any()))
    }

    /// Whether the selection is one component with flip arrows.
    fn component_arrows(&self) -> bool {
        let m = &self.session.model;
        let [id] = self.selection.as_slice() else { return false };
        matches!(m.elements.get(*id), Some(Element::Component(c)) if m.component_flips(c).any())
    }

    /// Whether the selection is only doors and windows whose families turn nothing over, so Space has nothing to do.
    fn selection_flips_nothing(&self) -> bool {
        let m = &self.session.model;
        !self.selection.is_empty()
            && self.selection.iter().all(|id| m.elements.get(*id).and_then(|e| m.opening_flips(e)).is_some_and(|flips| !flips.any()))
    }

    /// Whether curbs alone are selected.
    fn selection_is_curbs(&self) -> bool {
        let m = &self.session.model;
        !self.selection.is_empty() && self.selection.iter().all(|id| matches!(m.elements.get(*id), Some(Element::Curb(_))))
    }

    /// The selected elements Space and Flip turn over: walls, stairs, curbs, and doors and windows whose type flips.
    fn flippable(&self) -> Vec<Id> {
        let m = &self.session.model;
        // An area plan measures the building and never changes it: Space there turns area lines only.
        let building = self.area_set().is_none();
        self.selection
            .iter()
            .copied()
            .filter(|id| matches!(m.elements.get(*id), Some(Element::AreaLine(_))) || building)
            .filter(|id| {
                m.wall(*id).is_some()
                    || matches!(m.elements.get(*id), Some(Element::Stair(_) | Element::Ramp(_) | Element::Curb(_)))
                    || matches!(m.elements.get(*id), Some(Element::AreaLine(l)) if l.picked.is_some())
                    || m.elements.get(*id).and_then(|e| m.opening_flips(e)).is_some_and(|flips| flips.any())
            })
            .collect()
    }

    /// The selected components whose family has an instance `Label Position` (IEC 60617's plan symbols: 0 right, 1 above, 2
    /// left, 3 below), each with the position after the one it has: its own value, else the family's, else right. A value
    /// out of the four counts round from where it falls.
    fn label_steps(&self) -> Vec<(Id, i64)> {
        let m = &self.session.model;
        let position = |v: &Value| v.as_i64().or_else(|| v.as_f64().filter(|f| f.is_finite()).map(|f| f.floor() as i64));
        self.selection
            .iter()
            .filter_map(|id| {
                let Some(Element::Component(c)) = m.elements.get(*id) else { return None };
                let param = m.families.get(&c.family)?.parameters.iter().find(|p| p.instance && p.name == LABEL_POSITION)?;
                let now = c.params.get(LABEL_POSITION).and_then(position).or_else(|| position(&param.value)).unwrap_or(0);
                Some((*id, (now.rem_euclid(4) + 1) % 4))
            })
            .collect()
    }

    /// Steps the selected symbols' labels round, right, above, left, below, in one Undo step: Ctrl+Space in Modify, or Space
    /// where it has nothing else to do. Whether there was a label to step.
    fn label_cycle(&mut self) -> bool {
        if self.tool != Tool::Modify || self.sketch.is_some() || self.selection.is_empty() {
            return false;
        }
        let steps = self.label_steps();
        if steps.is_empty() {
            return false;
        }
        let commands: Vec<(&str, Value)> =
            steps.iter().map(|(id, next)| ("modify", json!({"id": id, "params": {LABEL_POSITION: next}}))).collect();
        match self.exec_batch(LABEL_POSITION, &commands) {
            Ok(_) => self.status = Status::default(),
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
        true
    }

    /// Space in Modify on a selection with nothing to flip: a quarter turn counter-clockwise, as Revit's Space gives a component
    /// taken up again. While the selection is dragged it turns as it goes, about the one element's own point (a component's or
    /// a column's), else about the point it was taken by, and the drag goes on with it turned. Not dragged, one component or
    /// column selected turns about its own point. Whether it turned: else Space is left to the flips.
    fn space_turn(&mut self) -> bool {
        if self.tool != Tool::Modify
            || self.selection.is_empty()
            || self.sketch.is_some()
            || !matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_))
            || !self.flippable().is_empty()
        {
            return false;
        }
        let m = &self.session.model;
        let own = match self.selection.as_slice() {
            &[id] => match m.elements.get(id) {
                Some(Element::Component(c)) if c.adaptive.is_none() => Some(c.at),
                Some(Element::Column(c)) => Some(c.at),
                _ => None,
            },
            _ => None,
        };
        let Some(about) = own.or_else(|| self.canvas.moving_from()) else { return false };
        let ids = self.selection.clone();
        self.run("rotate", json!({"ids": ids, "about": [about.0, about.1], "angle": 90.0})).is_some()
    }

    /// The selected walls, stairs and openings turned over, in one Undo step: Revit's flip arrows, or Space. Stairs selected climb
    /// the other way.
    fn flip(&mut self) {
        let ids = self.flippable();
        if !ids.is_empty() {
            self.run("flip", json!({"ids": ids, "cycle": "auto"}));
        }
    }

    /// The stairs in the selection.
    fn selected_stairs(&self) -> Vec<Id> {
        let m = &self.session.model;
        self.selection.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::Stair(_)))).collect()
    }

    /// Code Check (CK) of stair `id`: the rules it breaks in a window, or that it meets them all.
    fn code_check(&mut self, id: Id) {
        let m = &self.session.model;
        let outside = matches!(m.elements.get(id), Some(Element::Stair(st)) if !bimcraft_core::codes::stair_findings(m, st).is_empty());
        if outside {
            self.code_findings = Some(id);
        } else {
            self.status = Status {
                text: t("This stair meets every rule of the project's building code.").to_string(),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// Number Stairs: every stair of the project given its number, and how many got one said in the status line.
    pub(crate) fn number_stairs(&mut self) {
        let Some(reply) = self.run("stair_numbers", json!({})) else { return };
        let n = reply["numbered"].as_array().map_or(0, Vec::len);
        let text = match n {
            0 if self.session.model.elements.values().any(|e| matches!(e, Element::Stair(_))) => {
                t("Every stair has a number already, and keeps it.").to_string()
            }
            0 => t("The project has no stairs to number.").to_string(),
            1 => t("Numbered 1 stair. Its number is its Mark, which tags and schedules read.").to_string(),
            n => tf("Numbered {} stairs. A stair's number is its Mark, which tags and schedules read.", &[&n.to_string()]),
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// The one stair selected, where the view shown is one its dimensions can stand in: a plan, a section or an elevation.
    pub(crate) fn stair_to_dimension(&self) -> Option<Id> {
        let [id] = self.selected_stairs()[..] else { return None };
        matches!(self.sheet, Sheet::Plan(_) | Sheet::Section(_)).then_some(id)
    }

    /// Dimension Stair: stair `id`'s dimensions placed in the view shown, and how many said in the status line.
    pub(crate) fn dimension_stair(&mut self, id: Id) {
        let (Sheet::Plan(view) | Sheet::Section(view)) = self.sheet else { return };
        let view = self.session.model.guid(view);
        let Some(reply) = self.run("stair_dimensions", json!({"id": id, "view": view})) else { return };
        let text = match reply["placed"].as_array().map_or(0, Vec::len) {
            0 => t("This view has this stair's dimensions already.").to_string(),
            1 => t("Placed 1 dimension. It follows the stair.").to_string(),
            n => tf("Placed {} dimensions. They follow the stair.", &[&n.to_string()]),
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// The middle of what's selected: where Rotate turns it about until told otherwise.
    fn middle(&self) -> Option<P2> {
        // While sketching, the lines picked.
        if let Some(sk) = &self.sketch {
            return sk.picked_middle();
        }
        let m = &self.session.model;
        let mut pts = Vec::new();
        for id in &self.selection {
            match m.elements.get(id) {
                Some(Element::Wall(w)) => pts.extend([w.start, w.end]),
                Some(Element::Grid(g)) => pts.extend([g.start, g.end]),
                Some(Element::Floor(f)) => pts.extend(&f.boundary),
                Some(Element::Ceiling(c)) => pts.extend(&c.boundary),
                Some(Element::Room(r)) => pts.push(r.point),
                Some(Element::Door(_) | Element::Window(_)) => pts.extend(m.anchor(*id)),
                Some(Element::Dimension(d)) => pts.push(d.at),
                Some(Element::Section(v) | Element::Elevation(v)) => pts.extend([v.start, v.end]),
                Some(Element::Tag(t)) => pts.extend(m.tag_head(t).map(|(_, head)| head)),
                Some(Element::Column(c)) => pts.push(c.at),
                Some(Element::Component(c)) => pts.push(c.at),
                Some(e @ (Element::Stair(_) | Element::Ramp(_))) => {
                    pts.extend(stairs::layout(m, e).into_iter().flat_map(|l| l.walk.into_iter().map(|(p, _)| p)));
                }
                Some(Element::Railing(rl)) => pts.extend(stairs::railing(m, rl).into_iter().map(|(p, _)| p)),
                Some(Element::Roof(r)) => pts.extend(&r.boundary),
                // A camera stands on the plan at its eye: turning it turns it about that point unless Place Centre says otherwise.
                Some(Element::View3D(v)) => pts.extend(v.camera.map(|c| P2(c.eye[0], c.eye[1]))),
                // On a sheet, a viewport and a note turn about their own places, in paper mm.
                Some(Element::Viewport(v)) if matches!(self.sheet, Sheet::Paper(s) if m.same(v.sheet, s)) => pts.push(v.at),
                Some(Element::Text(n)) if matches!(self.sheet, Sheet::Paper(s) if m.same(n.view, s)) => pts.push(n.at),
                _ => {}
            }
        }
        let first = *pts.first()?;
        let (lo, hi) = pts.iter().fold((first, first), |(lo, hi), p| (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1))));
        Some(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0))
    }

    /// The point the tool measures its next one from, while it has one.
    /// Rotate or Rotate Project North waiting for its angle (not its centre): digits typed over the view are the angle.
    pub(crate) fn rotating(&self) -> bool {
        matches!(self.tool, Tool::Rotate { place: false, .. } | Tool::RotateNorth { place: false, .. })
    }

    /// The angle typed over the view while rotating, degrees counter-clockwise, if it reads as one.
    pub(crate) fn typed_angle(&self) -> Option<f64> {
        let t = self.typed_length.trim().trim_end_matches('°');
        self.rotating().then(|| t.parse::<f64>().ok()).flatten().filter(|a| a.is_finite() && a.abs() <= 360.0)
    }

    /// Where the status bar's dx, dy are measured from: the local origin, else the point the tool picked last.
    fn local_origin(&self) -> Option<P2> {
        match &self.from_snap {
            Some(canvas::FromSnap::Origin { base, .. }) => Some(*base),
            _ => self.base().or(match self.tool {
                Tool::Measure(start) => start,
                _ => None,
            }),
        }
    }

    fn base(&self) -> Option<P2> {
        match &self.tool {
            Tool::Wall(chain) => chain.last().copied(),
            Tool::Run(_, start) | Tool::Truss(start) => *start,
            Tool::TrussRun([_, end]) => Some(*end),
            Tool::Member(pl) => pl.start,
            Tool::Grid(start)
            | Tool::ReferencePlane(start)
            | Tool::RoomSeparator(start)
            | Tool::Move(start)
            | Tool::Copy(start)
            | Tool::Section(start)
            | Tool::SlopeArrow(start)
            | Tool::AddSplitLine(start) => *start,
            Tool::Scale(scale::Step::Second(a)) => Some(*a),
            Tool::Array(step) => BimApp::array_from(*step),
            Tool::Stair(pts) | Tool::Ramp(pts) | Tool::Railing(pts) | Tool::Mass(pts) | Tool::DetailLine(pts) | Tool::SketchLine(pts) => {
                pts.last().copied()
            }
            _ => None,
        }
    }

    /// A wall or detail line chain with a point already placed.
    fn chain_active(&self) -> bool {
        matches!(self.tool, Tool::Wall(_) | Tool::DetailLine(_)) && self.base().is_some()
    }

    /// The level of the plan on screen, a floor plan or a ceiling plan (of a plan view, its level's).
    pub(crate) fn plan_level(&self) -> Option<Id> {
        self.plan_key().and_then(|key| self.session.model.plan_level(key))
    }

    /// The view on screen that annotation drawn now goes in: a plan's key, or a section, an elevation or a detail of one.
    pub(crate) fn annotation_view(&self) -> Option<Id> {
        match self.sheet {
            Sheet::Plan(key) | Sheet::Ceiling(key) | Sheet::Section(key) | Sheet::Drafting(key) => Some(key),
            _ => None,
        }
    }

    /// Whether the view on screen is a drafting view: drawing of the project's own, with no model in it.
    pub(crate) fn in_drafting(&self) -> bool {
        matches!(self.sheet, Sheet::Drafting(_))
    }

    /// The key of the plan on screen: its level's, or a plan view's.
    pub(crate) fn plan_key(&self) -> Option<Id> {
        match self.sheet {
            Sheet::Plan(key) | Sheet::Ceiling(key) => Some(key),
            _ => None,
        }
    }

    /// Escape: dismiss the error, drop the chain being drawn, else leave the tool, else clear the
    /// selection.
    fn escape(&mut self) {
        // An unfinished camera drag is cancelled without a command, and its release commits nothing.
        if self.canvas.cancel_camera_drag() {
            self.status = Status::default();
            return;
        }
        if self.canvas.cancel_dimension_drag() || self.orbit.dim_witness.take().is_some() {
            return;
        }
        if self.from_snap.take().is_some() {
            self.snap_once = None;
            self.clear_typed();
            return;
        }
        if self.cancel_roof_edge_edit() {
            return;
        }
        if self.dormer_cut_escape() || self.align_material_escape() {
            return;
        }
        // Place Fascia, Place Gutter and Place Wall Sweep: the first Esc ends the run being placed and keeps the tool (the
        // next click starts another, as after Restart), the second goes back to Modify, as Revit's two Esc presses do.
        let run = match self.tool {
            Tool::Fascia => self.fascia_current.take().is_some(),
            Tool::Gutter => self.gutter_current.take().is_some(),
            Tool::WallSweep => self.sweep_lock.take().is_some(),
            _ => false,
        };
        if run {
            self.status = Status::default();
            return;
        }
        // Pick Walls' Tab chain goes before the tool does.
        if self.tool == Tool::SketchPick
            && let Some(sk) = self.sketch.as_mut()
            && !sk.pick_chain.is_empty()
        {
            sk.pick_chain.clear();
            self.status = Status::default();
            return;
        }
        // Add/Remove Segments ends with its fascia still selected.
        if let Tool::FasciaSegments { roof, fascia } = self.tool {
            self.set_tool(Tool::Modify);
            self.selection = vec![roof];
            self.fascia_sel = Some((roof, fascia));
            self.status = Status::default();
            return;
        }
        // Modify Returns and Add/Remove Walls end with their sweep still selected.
        if let Tool::SweepReturns { wall, sweep } | Tool::SweepWalls { wall, sweep } = self.tool {
            self.set_tool(Tool::Modify);
            self.selection = vec![wall];
            self.sweep_sel = Some((wall, sweep));
            self.status = Status::default();
            return;
        }
        if self.tool == Tool::PickNewHost {
            self.set_tool(Tool::Modify);
            self.status = Status::default();
            return;
        }
        // A number being typed, or a field armed with Tab, goes first, and the field back to Length: the point it is for
        // is still wanted, and a stale locked length must not linger. The next Esc drops the chain.
        if !self.typed_length.trim().is_empty() || !self.drawing.other.trim().is_empty() || self.drawing.armed {
            self.clear_typed();
            return;
        }
        // Esc lets Tab's chain go without touching the selection.
        if self.sketch.as_mut().is_some_and(|sk| sk.chain_clear()) || self.canvas.chain_clear() || self.project_tab.clear() {
            self.status = Status::default();
            return;
        }
        // Esc drops the drawing's marked references with the points they were marked for.
        self.canvas.guides_reset();
        // Walls' Outline's Options Bar clears its walls first: the mode itself stays on.
        if self.outline_pending {
            self.outline_walls.clear();
            self.selection.clear();
            self.status = Status::default();
            return;
        }
        // A note's leader point clicked goes first, the Text tool staying on.
        if self.note_arrow.take().is_some() {
            self.status = Status::default();
            return;
        }
        // Tab's chain in a family document goes first, without touching what is selected.
        if self.active_family_mut().is_some_and(|ed| ed.views.chain_clear()) {
            return;
        }
        // A form selected in a family document goes first.
        if let Some(ed) = self.active_family_mut()
            && ed.let_form_go()
        {
            return;
        }
        // A temporary dimension's grip being dragged goes back, the wall staying selected.
        if self.canvas.witnesses.cancel() || self.canvas.witness_step.take().is_some() {
            return;
        }
        // Edit Dimension References goes next: the dimension stays as it was.
        if self.dimension_refs_edit.take().is_some() {
            return;
        }
        // Edit Group's Add or Remove picking stops, the edit going on.
        if self.group_pick.take().is_some() {
            return;
        }
        // A dimension segment picked goes, leaving its dimension as it was.
        if self.dimension_segment.take().is_some() || self.dimension_segment_hover.take().is_some() {
            return;
        }
        self.dimension_reference_hover = None;
        // A number field left by Esc keeps the selection it was typed for.
        if std::mem::take(&mut self.dim_edit_escaped) || self.dim_edit.take().is_some() {
            return;
        }
        // Pick in View goes back to its dialog, and so does Specify Coordinates' pick.
        if self.stop_work_plane_pick() || self.stop_specify_pick() {
            return;
        }
        self.typed.clear();
        self.ribbon_peek = false;
        self.sketch_line_chain = None;
        // A snap override waiting for its point goes first, leaving what's being drawn.
        if self.snap_once.take().is_some() {
            return;
        }
        // An adaptive instance's points clicked go next, leaving the tool.
        if !self.adaptive_clicks.is_empty() {
            self.adaptive_clicks.clear();
            self.status = Status::default();
            return;
        }
        self.clear_typed();
        self.status = Status::default();
        // While sketching, Move's, Copy's and Rotate's points step back one at a time, the tool staying on.
        let sketching = self.sketch.is_some();
        self.tool = match std::mem::replace(&mut self.tool, Tool::Modify) {
            Tool::Move(Some(_)) if sketching => Tool::Move(None),
            Tool::Copy(Some(_)) if sketching => Tool::Copy(None),
            Tool::Rotate { centre, start: Some(_), .. } | Tool::Rotate { centre, place: true, .. } if sketching => {
                Tool::Rotate { centre, start: None, place: false }
            }
            Tool::Wall(chain) if !chain.is_empty() => Tool::Wall(Vec::new()),
            Tool::Grid(Some(_)) => Tool::Grid(None),
            Tool::ReferencePlane(Some(_)) => Tool::ReferencePlane(None),
            Tool::RoomSeparator(Some(_)) => Tool::RoomSeparator(None),
            Tool::Run(c, Some(_)) => Tool::Run(c, None),
            Tool::Truss(Some(_)) | Tool::TrussRun(_) => Tool::Truss(None),
            Tool::Member(mut pl) if pl.start.is_some() => {
                pl.start = None;
                Tool::Member(pl)
            }
            Tool::Mirror { draw, start: Some(_) } => Tool::Mirror { draw, start: None },
            Tool::Align(Some(_)) => {
                self.drawing.align_reference = None;
                Tool::Align(None)
            }
            Tool::Trim(Some(_)) => Tool::Trim(None),
            Tool::CutGeometry { uncut, target: Some(_) } => Tool::CutGeometry { uncut, target: None },
            Tool::JoinGeometry { mode, first: Some(_) } => Tool::JoinGeometry { mode, first: None },
            Tool::TrimTo { boundary: Some(_), many } => Tool::TrimTo { boundary: None, many },
            Tool::Dimension(mode, refs) if !refs.is_empty() => Tool::Dimension(mode, Vec::new()),
            Tool::Angular(refs) if !refs.is_empty() => Tool::Angular(Vec::new()),
            Tool::Round(k, picked) if !picked.is_empty() => Tool::Round(k, Vec::new()),
            Tool::Section(Some(_)) => Tool::Section(None),
            Tool::DetailView(Some(_)) => Tool::DetailView(None),
            Tool::ScopeBox(Some(_)) => Tool::ScopeBox(None),
            Tool::RevisionRegion(Some(_)) => Tool::RevisionRegion(None),
            Tool::Measure(Some(_)) => Tool::Measure(None),
            Tool::FramingCallout(Some(_)) => Tool::FramingCallout(None),
            Tool::LabelContours(id, Some(_)) => Tool::LabelContours(id, None),
            Tool::Grade(id, Some(_)) => Tool::Grade(id, None),
            Tool::InterpolatePoint(id, picked) if !picked.is_empty() => Tool::InterpolatePoint(id, picked[..picked.len() - 1].to_vec()),
            // The ruler begun or laid goes first, then the tool, in a plan and in the 3D view alike.
            Tool::Measure(None) if !std::mem::take(&mut self.orbit.chain).is_empty() => {
                self.orbit.chain_done = None;
                Tool::Measure(None)
            }
            Tool::Measure(None) if self.measured.take().is_some() => Tool::Measure(None),
            Tool::Stair(pts) if !pts.is_empty() => Tool::Stair(Vec::new()),
            Tool::Ramp(pts) if !pts.is_empty() => {
                self.ramp_kinds.clear();
                Tool::Ramp(Vec::new())
            }
            Tool::Railing(pts) if !pts.is_empty() => Tool::Railing(Vec::new()),
            Tool::Mass(pts) if !pts.is_empty() => Tool::Mass(Vec::new()),
            // By Points: Esc takes back the last point; the next Esc (with `undo` set) cancels the tool.
            Tool::ToposolidPoints { points, undo: false } if !points.is_empty() => {
                Tool::ToposolidPoints { points: points[..points.len() - 1].to_vec(), undo: true }
            }
            Tool::DetailLine(pts) if !pts.is_empty() => Tool::DetailLine(Vec::new()),
            Tool::Shaft(Some(_)) => Tool::Shaft(None),
            Tool::SlopeArrow(Some(_)) => Tool::SlopeArrow(None),
            Tool::CeilingSlopes(Some(_)) => Tool::CeilingSlopes(None),
            Tool::AddSplitLine(Some(_)) => Tool::AddSplitLine(None),
            Tool::ExtrusionRoof(pts) if !pts.is_empty() => Tool::ExtrusionRoof(Vec::new()),
            Tool::SketchLine(pts) if !pts.is_empty() => Tool::SketchLine(Vec::new()),
            // Fillet Arc's lines picked so far go first, then the tool.
            Tool::DetailLine(pts) if !self.drawing.fillet.is_empty() => {
                self.drawing.fillet.clear();
                Tool::DetailLine(pts)
            }
            Tool::SketchLine(pts) if !self.drawing.fillet.is_empty() => {
                self.drawing.fillet.clear();
                Tool::SketchLine(pts)
            }
            // While sketching, Trim/Extend's first pick likewise.
            tool @ (Tool::Trim(_) | Tool::TrimTo { .. }) if self.drawing.trim.is_some() => {
                self.drawing.trim = None;
                tool
            }
            Tool::Modify => {
                match &mut self.sketch {
                    Some(sk) => sk.picked.clear(),
                    None => {
                        self.selection.clear();
                        self.section_box_sel = None;
                    }
                }
                Tool::Modify
            }
            _ => Tool::Modify,
        };
    }

    /// A placing tool started goes first in Recent Commands, once, as it starts afresh. A tool that edits one element
    /// (Modify Returns, Add/Remove Segments, a curtain wall's grid, Pick New Host, and Excavate and the others that start
    /// on one toposolid) is left out: that element may no longer be selected, or there, when the tool is repeated.
    fn remember_tool(&mut self, tool: &Tool) {
        let on_one = matches!(
            tool,
            Tool::SweepReturns { .. }
                | Tool::SweepWalls { .. }
                | Tool::FasciaSegments { .. }
                | Tool::CurtainGrid { .. }
                | Tool::CurtainSegment { .. }
                | Tool::PickNewHost
                | Tool::AlignMaterial
                | Tool::Excavate(..)
                | Tool::Grade(..)
                | Tool::LabelContours(..)
                | Tool::InterpolatePoint(..)
        );
        if on_one || self.sketch.is_some() || self.place_title(tool).is_none() || self.tool == *tool {
            return;
        }
        let same = |t: &Tool| std::mem::discriminant(t) == std::mem::discriminant(tool) && self.place_title(t) == self.place_title(tool);
        let kept: Vec<Tool> = self.recent_tools.iter().filter(|t| !same(t)).cloned().collect();
        self.recent_tools = std::iter::once(tool.clone()).chain(kept).take(RECENT_TOOLS).collect();
    }

    /// Repeat: the `i`th of the tools started last, started again.
    pub(crate) fn repeat_tool(&mut self, i: usize) {
        if let Some(tool) = self.recent_tools.get(i).cloned() {
            self.set_tool(tool);
        }
    }

    /// A click on white space while placing fascias, gutters or wall sweeps: placing is finished, as Revit's, and the tool
    /// goes back to Modify with nothing changed and nothing said.
    pub(crate) fn finish_placing(&mut self) {
        self.set_tool(Tool::Modify);
        self.status = Status::default();
    }

    fn delete(&mut self) {
        // A dimension segment picked out of a chain goes, not the whole dimension.
        if let Some((id, segment)) = self.dimension_segment.take() {
            self.dimension_segment_hover = None;
            if self.run("dimension_segment", json!({"id": id, "segment": segment})).is_some() {
                self.selection = if self.session.model.elements.get(id).is_some() { vec![id] } else { Vec::new() };
            }
            return;
        }
        // With one part of a curtain wall picked, that part, and never the wall.
        if let Some((id, at)) = self.curtain_part {
            self.delete_curtain_part(id, at);
            return;
        }
        // With a wall sweep picked (Modify | Wall Sweeps), that sweep, and never the wall.
        if let Some((wall, sweep)) = self.sweep_sel.take() {
            // Its wall is selected with it: let go, so that a second Delete doesn't take it.
            if self.run("wall_sweep_remove", json!({"wall": wall, "sweep": sweep})).is_some() {
                self.selection.clear();
            }
            return;
        }
        // With a wall reveal picked, that reveal, and never the wall.
        if let Some((wall, reveal)) = self.reveal.sel.take() {
            // Nothing stays selected, so that Delete again doesn't take the wall.
            if self.run("wall_reveal_remove", json!({"wall": wall, "reveal": reveal})).is_some() {
                self.selection.clear();
            }
            return;
        }
        // With a fascia picked (Modify | Fascias), that fascia, and never the roof.
        if let Some((roof, fascia)) = self.fascia_sel.take() {
            if self.run("fascia_remove", json!({"roof": roof, "fascia": fascia})).is_some() {
                self.selection.clear();
            }
            return;
        }
        // With a gutter picked, that gutter, and never the roof.
        if let Some((roof, gutter)) = self.gutter_sel.take() {
            self.delete_gutter(roof, gutter);
            return;
        }
        // With one framing member picked, it's left out, and never the wall.
        if self.framing_member.is_some() {
            self.exclude_framing_member();
            return;
        }
        // With one part of a railing picked, that part left out of its pattern, and never the railing.
        if self.delete_railing_part() {
            return;
        }
        // With one contour label line picked, that line, and never the toposolid.
        if let Some((id, i)) = self.site.label_picked.take() {
            self.run("label_contours", json!({"id": id, "remove": i}));
            return;
        }
        // With a pattern picked, the pattern put back, and never its element.
        if self.reset_picked_pattern() {
            return;
        }
        // Under Modify Sub Elements, what of the shape is selected.
        if self.shape_delete() {
            return;
        }
        if self.sketch.is_some() {
            self.delete_sketch_lines();
            return;
        }
        self.delete_elements(self.selection.clone());
    }

    /// Zoom the view on screen by `factor` about its middle.
    fn zoom_view(&mut self, factor: f64) {
        match self.sheet {
            Sheet::Plan(id) | Sheet::Ceiling(id) | Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Paper(id) => {
                self.canvas.zoom(id, factor)
            }
            Sheet::View3D => {
                if let Some(c) = self.orbit.camera {
                    self.orbit.camera = Some(c.zoom(factor, (f64::from(c.width) / 2.0, f64::from(c.height) / 2.0)));
                }
            }
            Sheet::Family(_, None) => {
                if let Some(o) = self.active_family_mut().map(|ed| &mut ed.orbit)
                    && let Some(c) = o.camera
                {
                    o.camera = Some(c.zoom(factor, (f64::from(c.width) / 2.0, f64::from(c.height) / 2.0)));
                }
            }
            // One typed in on its sheet zooms with it.
            Sheet::Table(id) if self.through.is_some() => self.canvas.zoom(id, factor),
            Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..) => {}
        }
    }

    fn fit(&mut self) {
        match self.sheet {
            Sheet::Plan(id) | Sheet::Ceiling(id) | Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Paper(id) => self.canvas.fit(id),
            Sheet::View3D => self.fit3d(),
            // A family's view, whichever is shown (`editor/zoom.rs`).
            Sheet::Family(..) => {
                if let Some(ed) = self.active_family_mut() {
                    ed.zoom_to_fit();
                }
            }
            Sheet::Table(id) if self.through.is_some() => self.canvas.fit(id),
            Sheet::Schedule(_) | Sheet::Table(_) => self.schedule_view().zoom = 1.0,
        }
    }

    /// The 3D view the 3D tab shows: one opened on it (a camera view, or `{3D}` itself), else the default `{3D}` — none
    /// while the project has neither.
    pub(crate) fn active_3d(&self) -> Option<Id> {
        let m = &self.session.model;
        self.active_3d.filter(|id| matches!(m.elements.get(id), Some(Element::View3D(_)))).or_else(|| m.default_3d())
    }

    /// Whether nothing is being made for what the window shows: no plan or 3D scene on a worker, nothing waited for.
    pub(crate) fn settled(&self) -> bool {
        !self.canvas.drawing.busy()
            && self.orbit.waiting.is_none()
            && !self.orbit.busy()
            && !self.opening_busy()
            && self.cloud_reading.is_none()
            && !(matches!(self.sheet, Sheet::Section(_)) && self.cut.busy())
            && !self.panes.values().any(panes::Pane::busy)
            // The 3D view's picture is of the model as it is now, with what its links build: its scene made, on the card and drawn.
            && (self.sheet != Sheet::View3D || self.orbit.shows(&self.session.model) || self.orbit.shows(&self.session.seen()))
    }

    /// The first plan in a tab, as the Project Browser opens it.
    pub(crate) fn open_first_plan(&mut self) {
        if let Some((id, _)) = self.session.model.levels().first() {
            self.open_sheet(Sheet::Plan(*id));
        }
    }

    /// The plan of the level named `name` in a tab: whether there is one.
    pub(crate) fn open_level_plan(&mut self, name: &str) -> bool {
        let found = self.session.model.levels().into_iter().find(|(_, l)| l.name == name).map(|(id, _)| id);
        found.inspect(|id| self.open_sheet(Sheet::Plan(*id))).is_some()
    }

    /// The first section (or elevation) in id order in a tab: whether there is one.
    pub(crate) fn open_first_section(&mut self, elevation: bool) -> bool {
        let m = &self.session.model;
        let found = m.rare(if elevation { "elevation" } else { "section" }).into_iter().find(|id| m.section(*id).is_some());
        found.inspect(|id| self.open_sheet(Sheet::Section(*id))).is_some()
    }

    /// Open a 3D view in the 3D tab: the default `{3D}` (none), or a camera view by id. Its camera stands the view where
    /// it looks from the next time it is drawn.
    pub(crate) fn open_3d(&mut self, id: Option<Id>) {
        self.active_3d = id;
        self.orbit.camera = None;
        self.orbit.built = None;
        self.open_sheet(Sheet::View3D);
    }

    /// Open a view in a tab, or bring its tab forward.
    pub(crate) fn open_sheet(&mut self, sheet: Sheet) {
        // A view edited on its sheet is finished first, and a title block's label typed over.
        self.leave_view();
        self.finish_label();
        self.ac_remember(self.sheet);
        self.ac_remember(sheet);
        if matches!(sheet, Sheet::View3D | Sheet::Section(_)) {
            self.forget_reveal_elsewhere();
        }
        if sheet != self.sheet {
            self.project_tab.clear();
            self.canvas.cancel_camera_drag();
            self.from_snap = None;
        }
        if sheet != self.sheet && self.tool == Tool::PickNewHost {
            self.set_tool(Tool::Modify);
        }
        if self.sheet != sheet && (matches!(self.sheet, Sheet::Family(..)) || matches!(sheet, Sheet::Family(..))) {
            if let Some(ed) = self.active_family_mut() {
                ed.views.clear_stack();
            }
            self.snap_once = None;
            self.typed.clear();
        }
        let changed_vertical_plane = self.sheet != sheet && (matches!(self.sheet, Sheet::Section(_)) || matches!(sheet, Sheet::Section(_)));
        // A family document's view: its tab after the document's others (after the project's and the documents' before it),
        // and the document showing it. The project's tool, selection and views are left as they are.
        if let Sheet::Family(id, view) = sheet {
            if !self.views.contains(&sheet) {
                let at = self.views.iter().position(|s| matches!(s, Sheet::Family(d, _) if *d > id)).unwrap_or(self.views.len());
                self.views.insert(at, sheet);
            }
            self.insert_open_tab(projects::TabOwner::Family(id), sheet);
            (self.sheet, self.front) = (sheet, sheet);
            if let Some(ed) = self.family_of_mut(id) {
                ed.views.shown = view;
                // What changed while another tab was in front goes from its selection.
                ed.prune_selection();
            }
            return;
        }
        self.hand_pane_over(sheet);
        if !matches!(sheet, Sheet::Section(_)) {
            self.cut.suspend();
        }
        if !matches!(sheet, Sheet::View3D) {
            self.orbit.suspend();
            if let Some(gpu) = &mut self.card.gpu {
                gpu.suspend_upload();
            }
        }
        self.canvas.drawing.suspend();
        if self.sheet != sheet {
            self.underlay.suspend();
            // Move or Rotate was picking in the view left.
            self.underlay_edit = None;
        }
        if !self.views.contains(&sheet) && !self.floats(sheet) {
            self.views.push(sheet);
            self.insert_open_tab(projects::TabOwner::Project(self.project_seq), sheet);
        }
        self.sheet = sheet;
        // A view picked in the browser for Properties stays picked only while it is the view opened; opening another through
        // the ribbon, the title bar or a tab lets the stale pick go so Properties follows the view on screen.
        if !self.browser_picked.is_empty() && !(self.browser_picked.len() == 1 && self.browser_pick_shows_active()) {
            self.browser_sel.clear();
            self.browser_picked.clear();
            self.browser_anchor = None;
        }
        if !self.floats(sheet) {
            self.front = sheet;
        }
        // The selection is the model's, not the view's: it stays, whatever view comes up.
        self.clear_typed();
        if changed_vertical_plane
            && matches!(self.tool, Tool::Dimension(..) | Tool::Move(_) | Tool::DetailLine(_) | Tool::Trim(_) | Tool::TrimTo { .. })
        {
            self.tool = Tool::Modify;
            self.dimension_reference_hover = None;
        }
        self.snap_once = None;
        // A ruler belongs to the view it was laid in.
        self.measured = None;
        // A tool that works in the view opened stays in hand; another ends, and says where it works.
        // (A sketch is held in its plan: it takes the window back, with its tool, [`BimApp::track_sketch`].)
        if self.tool != Tool::Level && self.sketch_plan().is_none() {
            if let Some(text) = self.tool_elsewhere(sheet) {
                self.status = Status { text: t(text).into(), error: false, folders: Vec::new() };
            }
            if !self.tool_works_in(sheet) {
                self.tool = Tool::Modify;
            }
        }
        match &mut self.tool {
            Tool::Wall(chain) => chain.clear(),
            Tool::Grid(start) | Tool::ReferencePlane(start) | Tool::RoomSeparator(start) | Tool::Run(_, start) | Tool::Truss(start) => {
                *start = None
            }
            Tool::TrussRun(_) => self.tool = Tool::Truss(None),
            Tool::Member(pl) => pl.start = None,
            Tool::Dimension(_, refs) | Tool::Angular(refs) => refs.clear(),
            Tool::Round(_, picked) => picked.clear(),
            Tool::Section(start) | Tool::Shaft(start) | Tool::Measure(start) | Tool::Camera(start) | Tool::LabelContours(_, start) => {
                *start = None
            }
            Tool::Grade(_, start) => *start = None,
            // What it aimed at was the other view's; the run's height goes on.
            Tool::WallReveal => self.reveal.aim = None,
            Tool::InterpolatePoint(_, picked) => picked.clear(),
            Tool::Stair(pts)
            | Tool::Ramp(pts)
            | Tool::Railing(pts)
            | Tool::ExtrusionRoof(pts)
            | Tool::Mass(pts)
            | Tool::DetailLine(pts) => pts.clear(),
            Tool::Move(_)
            | Tool::Copy(_)
            | Tool::Scale(_)
            | Tool::Array(_)
            | Tool::SlopeArrow(_)
            | Tool::ModifySubElements
            | Tool::AddPoint
            | Tool::AddRemovePoint
            | Tool::AddSplitLine(_)
            | Tool::RoofEdge { .. }
            | Tool::CeilingSlopes(_)
            | Tool::JoinRoofs
            | Tool::ToposolidPoints { .. } => self.tool = Tool::Modify,
            _ => {}
        }
    }

    /// The views sheet `sheet` may still take, as Place View lists them: the plans, sections, elevations and 3D views on no
    /// sheet yet, and the schedules not on this one; each as `place` takes it, by id, or by name while it isn't an element yet.
    fn unplaced_views(&self, sheet: Id) -> Vec<(Value, String)> {
        let m = &self.session.model;
        let placed: BTreeSet<&str> = m
            .elements
            .values()
            .filter_map(|e| match e {
                Element::Viewport(v) => {
                    let many = matches!(m.elements.get(v.view), Some(Element::Schedule(_) | Element::PanelSchedule(_)));
                    if many && !m.same(v.sheet, sheet) { None } else { m.view_name(v.view) }
                }
                _ => None,
            })
            .collect();
        let plans = m.levels().into_iter().flat_map(|(id, l)| {
            let name = m.view_name(id).unwrap_or(&l.name);
            let own = std::iter::once((json!(id), tf("Floor Plan: {}", &[name]), name));
            own.chain(m.plan_views(id).into_iter().map(|(v, pv)| (json!(v), tf("Floor Plan: {}", &[&pv.name]), pv.name.as_str())))
        });
        let cuts = m.elements.iter().filter_map(|(id, e)| match e {
            // A reference section is a mark, and no view to place.
            Element::Section(v) if v.target.is_none() => Some((json!(id), tf("Section: {}", &[&v.name]), v.name.as_str())),
            Element::Elevation(v) => Some((json!(id), tf("Elevation: {}", &[&v.name]), v.name.as_str())),
            _ => None,
        });
        // The schedules every project has, by their English names, then the project's others.
        let builtin = SCHEDULES.iter().map(|(cat, name)| match schedule::standard(m, cat) {
            (Some(id), sc) => (json!(id), tf("Schedule: {}", &[&sc.name]), m.view_name(id).unwrap_or(name)),
            (None, _) => (json!(name), tf("Schedule: {}", &[t(name)]), *name),
        });
        let made = self.schedules().into_iter().map(|(id, name)| (json!(id), tf("Schedule: {}", &[name]), name));
        let graphics = self.graphic_schedules().into_iter().map(|(id, name)| (json!(id), tf("Graphic Schedule: {}", &[name]), name));
        // Drafting views: drawings of the project's own.
        let drafts = m.rare("drafting").into_iter().filter_map(|id| match m.elements.get(id) {
            Some(Element::DraftingView(v)) => Some((json!(id), tf("Drafting View: {}", &[&v.name]), v.name.as_str())),
            _ => None,
        });
        let boards = self.panel_schedules().into_iter().map(|(id, name)| (json!(id), tf("Panel Schedule: {}", &[name]), name));
        let views_3d = m.elements.iter().filter_map(|(id, e)| match e {
            Element::View3D(v) if v.name != "{3D}" => Some((json!(id), tf("3D View: {}", &[&v.name]), v.name.as_str())),
            _ => None,
        });
        let others = std::iter::once((json!("{3D}"), t("3D View: {3D}").to_string(), "{3D}"))
            .chain(views_3d)
            .chain(builtin)
            .chain(made)
            .chain(graphics)
            .chain(boards);
        plans
            .chain(cuts)
            .chain(drafts)
            .chain(others)
            .filter(|(_, _, name)| !placed.contains(name))
            .map(|(v, label, _)| (v, label))
            .collect()
    }

    /// The project's schedules other than those every project has: their ids and names, by name.
    pub(crate) fn schedules(&self) -> Vec<(Id, &str)> {
        let m = &self.session.model;
        let mut out: Vec<(Id, &str)> = m
            .rare("schedule")
            .into_iter()
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::Schedule(sc))
                    if sc.graphic.is_none() && !sc.standard && schedule::builtin(Some(&sc.name), None).is_none() =>
                {
                    Some((id, sc.name.as_str()))
                }
                _ => None,
            })
            .collect();
        out.sort_by_key(|(_, name)| name.to_lowercase());
        out
    }

    /// Close a view's tab; the last one stays open.
    fn close_view(&mut self, sheet: Sheet) {
        if matches!(sheet, Sheet::Family(..)) {
            self.close_family_tab(sheet);
            return;
        }
        if self.floats(sheet) {
            self.floating.retain(|f| f.sheet != sheet);
            if self.tab_sheet() == sheet {
                self.open_sheet(self.front);
            }
            self.settle_arrange();
            return;
        }
        // The project keeps a tab of its own.
        if self.views.iter().filter(|v| !matches!(v, Sheet::Family(..))).count() < 2 {
            return;
        }
        self.views.retain(|v| *v != sheet);
        self.remove_tab(projects::TabOwner::Project(self.project_seq), sheet);
        if self.tab_sheet() == sheet
            && let Some(&last) = self.views.last()
        {
            self.open_sheet(last);
        }
        self.settle_arrange();
    }

    // ---------- files ----------

    /// Save the project (`.bimc`, or any other name) or export by extension: `.ifc`, the 3D scene as `.glb`, or the
    /// view on screen as `.png` (a plan or the 3D view) or `.svg` (a plan). Whether it worked; the
    /// warning box says why not.
    pub fn save_to(&mut self, path: &Path) -> bool {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let file = path.to_string_lossy();
        if self.central.is_some() && !matches!(ext.as_str(), "png" | "svg" | "ifc" | "glb" | "pdf") {
            self.central_file_warning();
            return false;
        }
        if matches!(ext.as_str(), "png" | "svg") {
            let mut p = json!({"path": file, "width": 1600, "height": 1000});
            match (self.sheet, self.orbit.camera) {
                (Sheet::Plan(id) | Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Paper(id), _) => p["view"] = json!(id),
                (Sheet::Ceiling(id), _) => (p["view"], p["ceiling"]) = (json!(id), json!(true)),
                (Sheet::View3D, camera) => {
                    p["view"] = json!("{3D}");
                    if let Some(c) = camera {
                        (p["azimuth"], p["elevation"]) = (json!(c.azimuth), json!(c.elevation));
                    }
                }
                (Sheet::Schedule(_) | Sheet::Table(_) | Sheet::Family(..), _) => {}
            }
            return self.run("render", p).is_some();
        }
        // A project as the user keeps them (Settings > Files): zipped, or plain JSON; an export takes no such choice.
        let mut p = json!({"path": file});
        if files::is_project(path) {
            p["compress"] = json!(self.compressed_save);
        }
        let reply = self.run("save", p);
        let saved = reply.is_some();
        if !saved && self.status.error {
            self.status_stays();
        }
        // Someone synced keynotes into this file while it was open here: said, as they are in the project now.
        if let Some(r) = reply.filter(|r| !r["keynotes_taken_in"].is_null()) {
            let n = r["keynotes_taken_in"].to_string();
            let kept = r["keynotes_kept"].as_array().map_or(0, Vec::len);
            let mut text = tf("Saved, with {} keynotes others synced into the file meanwhile.", &[&n]);
            if kept > 0 {
                text = format!("{text} {}", tf("{} they changed too are as you have them.", &[&kept.to_string()]));
            }
            self.status = Status { text, error: false, folders: Vec::new() };
        }
        // A template saved is listed for New, and the project's own file is still the one it saves to.
        if saved && ext == files::TEMPLATE {
            self.note_template(path);
            let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            self.status = Status { text: tf("Saved the template {}; New lists it.", &[&name]), error: false, folders: Vec::new() };
            return true;
        }
        // Exports (IFC, glTF, the sheets' PDF) leave the project unsaved.
        if saved && !matches!(ext.as_str(), "ifc" | "glb" | "pdf") {
            self.note_recent(path);
            self.autosave_saved();
        }
        saved
    }

    /// Saves to the project's file, or asks where first. `then` is done once it is saved.
    fn save(&mut self, ctx: &Context, then: Option<Pending>) {
        if self.central.is_some() {
            if self.save_central()
                && let Some(next) = then
            {
                self.proceed(next, ctx);
            }
            return;
        }
        match self.session.path.clone() {
            Some(p) => {
                if self.save_to(&p)
                    && let Some(then) = then
                {
                    self.proceed(then, ctx);
                }
            }
            None => self.save_as(ctx, then),
        }
    }

    fn save_as(&mut self, ctx: &Context, then: Option<Pending>) {
        if self.central.is_some() {
            self.central_file_warning();
            return;
        }
        let later = ctx.clone();
        let before = self.session.path.clone();
        self.ask_path(ctx, msg!("BIMCraft project"), &files::SAVED, move |app, p| {
            let saved = app.save_to(&p);
            // A scan's index the project it was saved from keeps: the box asks whether to move or copy it.
            if saved && then.is_none() {
                app.saved_as(before);
            }
            // A template saved leaves the project unsaved, so what waited on the save waits on.
            if saved
                && !app.dirty()
                && let Some(then) = then
            {
                app.proceed(then, &later);
            }
        });
    }

    /// Asks, in the system's file dialog, where to save, and calls `then` with the path in a later frame: the first of `exts` is
    /// what it offers and what a path with none of them gets.
    pub(crate) fn ask_path(&mut self, ctx: &Context, what: &str, exts: &[&str], then: impl FnOnce(&mut BimApp, PathBuf) + 'static) {
        let name = files::file_name(&self.session.model.name, exts.first().copied().unwrap_or_default());
        let exts: Vec<String> = exts.iter().map(|e| e.to_string()).collect();
        let dialog = rfd::AsyncFileDialog::new().add_filter(t(what), &exts).set_file_name(name);
        self.ask_file(ctx, dialog, true, move |app, p| then(app, files::named(p, &exts)));
    }

    /// Open a project, or import an IFC file and say what came in and what was left out.
    pub(crate) fn open_path(&mut self, path: &Path) -> bool {
        if revit::is_revit(path) {
            return self.open_revit(path);
        }
        // A family opens in its own document, the project left as it is.
        if files::is_family(path) {
            self.open_family_file(path);
            if self.home.shown {
                self.family_from_start_page();
            }
            return self.active_family().is_some();
        }
        self.open_project_file(path, false)
    }

    /// Open a project or an IFC file, or with `template` start a new project from one: its content with no file. Opening
    /// another leaves the current project and the family documents open; the new one becomes the active tab.
    pub(crate) fn open_project_file(&mut self, path: &Path, template: bool) -> bool {
        // A big file is read on a thread of its own, the window drawing meanwhile, with a box and Cancel (`opening.rs`). A Co-Work
        // guest's commands go to the host, so it opens as it always did.
        // A project file that is open already comes forward, with whatever changes it has: two projects on one file would
        // save over each other.
        if !template && let Some(uid) = self.project_of_path(path) {
            self.note_recent(path);
            return self.switch_project_uid(uid);
        }
        if opening::big(path) && !matches!(self.cowork, Some(cowork::Live::Guest(_))) {
            return self.open_in_background(path, template);
        }
        let mut p = json!({"path": path.to_string_lossy(), "discard_current": true});
        if template {
            p["as_template"] = json!(true);
        }
        let mut s = self.fresh_session();
        match s.execute("open", &p) {
            Ok(reply) => {
                self.install_new_project(s);
                self.opened_new_tab(path, &reply);
                true
            }
            Err(e) => {
                self.status = Status { text: e, error: true, folders: Vec::new() };
                self.open_failed(path);
                false
            }
        }
    }

    /// What a failed open leaves: the file forgotten from the recent ones if it's gone, and its recovery copy looked at.
    pub(crate) fn open_failed(&mut self, path: &Path) {
        self.forget_recent_if_gone(path);
        // Even a damaged original can have a healthy recovery copy.
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ifc")) {
            self.inspect_recovery(path.to_path_buf());
        }
    }

    /// The window on a project just opened from `path`, `reply` being what `open` said (in place, for a project replaced
    /// under the window by an agent or a script).
    pub(crate) fn opened(&mut self, path: &Path, reply: &Value) {
        self.retire_autosave();
        self.reopened();
        self.autosave_document();
        self.opened_status(path, reply);
    }

    /// The window on a project just opened as a new tab: its status, recent file and recovery copy, without closing the
    /// project that was in front.
    pub(crate) fn opened_new_tab(&mut self, path: &Path, reply: &Value) {
        self.opened_status(path, reply);
    }

    /// The notes, recent list and warnings of a project just opened from `path`, `reply` being what `open` said.
    fn opened_status(&mut self, path: &Path, reply: &Value) {
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // A template is let go once read: it is listed among the templates, not the recent projects, and the project is new.
        if reply["template"] == json!(true) {
            self.note_template(path);
            self.status = Status {
                text: tf("A new project from the template {}: Save asks where to put it.", &[&name]),
                error: false,
                folders: Vec::new(),
            };
        } else {
            self.note_recent(path);
        }
        // What the open had to mend: a line pattern a file names but doesn't hold (issue 566), or a formula saying a name
        // its family lacks.
        let warnings: Vec<&str> = reply["warnings"].as_array().map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect());
        if !warnings.is_empty() {
            let text = tf("{} opened with warnings:\n{}", &[&name, &warnings.join("\n")]);
            self.status = Status { text, error: false, folders: Vec::new() };
        } else if reply["format"].is_string() {
            self.status = Status { text: import_note(&name, reply), error: false, folders: Vec::new() };
        } else if let Some(left_out) = reply["left_out"].as_array() {
            let count = reply["left_out_count"].as_u64().map_or(left_out.len(), |n| n as usize);
            // A newer BIMCraft's fields: what this one doesn't know, it can't keep.
            let text =
                tf("{} opened without {} fields this version doesn't know; saving it leaves them out.", &[&name, &count.to_string()]);
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// The sample house, the model `bimcraft --sample` builds, as a project with no file: Save asks where to put it. Built
    /// all or nothing in a session of its own, with nothing to undo, and opened as a new project tab.
    fn open_sample(&mut self) {
        let mut s = self.fresh_session();
        match s.script_atomic(bimcraft_core::sample::SAMPLE) {
            Ok(_) => {
                let model = (*s.model).clone();
                s.reset(model, None);
                self.install_new_project(s);
            }
            Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// Start over on the model the session holds now (after New and Open), keeping how the
    /// window is set up.
    fn reopened(&mut self) {
        let session = std::mem::take(&mut self.session);
        let fresh = self.carried(session);
        *self = fresh;
    }

    /// A fresh window state around `session`, carrying over everything that belongs to the window rather than to one project:
    /// its settings, palettes, plugins, family documents, the other open projects, the updater, the assistant and the rest.
    pub(crate) fn carried(&mut self, session: Session) -> BimApp {
        let mut fresh = BimApp::new(session);
        fresh.status = std::mem::take(&mut self.status);
        fresh.os_events = self.os_events.take();
        (fresh.own_title_bar, fresh.system_title_bar) = (self.own_title_bar, self.system_title_bar);
        (fresh.thin, fresh.lang, fresh.snaps, fresh.ribbon_min) = (self.thin, self.lang, self.snaps, self.ribbon_min);
        (fresh.compact, fresh.profile, fresh.discipline) = (self.compact, self.profile, self.discipline);
        fresh.tabs_hidden = std::mem::take(&mut self.tabs_hidden);
        (fresh.tools_hidden, fresh.presets) = (std::mem::take(&mut self.tools_hidden), std::mem::take(&mut self.presets));
        fresh.active_preset = self.active_preset.take();
        (fresh.panels_hidden, fresh.panel_keys) = (std::mem::take(&mut self.panels_hidden), std::mem::take(&mut self.panel_keys));
        fresh.font_finder = self.font_finder;
        fresh.scan_contrast = self.scan_contrast;
        (fresh.scan_memory_mb, fresh.scan_points) = (self.scan_memory_mb, self.scan_points);
        fresh.grid_snapping = self.grid_snapping;
        fresh.guide_style = self.guide_style;
        fresh.compressed_save = self.compressed_save;
        fresh.favorite_parameters = self.favorite_parameters.clone();
        fresh.selections_kept = self.selections_kept;
        fresh.cut_fills_3d = self.cut_fills_3d;
        (fresh.tab_colors, fresh.tab_colors_open) = (std::mem::take(&mut self.tab_colors), self.tab_colors_open);
        (fresh.select_by_face, fresh.drag_on_selection) = (self.select_by_face, self.drag_on_selection);
        fresh.select_pinned = self.select_pinned;
        fresh.dim_prefer = self.dim_prefer;
        fresh.wall_witnesses = self.wall_witnesses;
        (fresh.show_origin, fresh.show_view_name) = (self.show_origin, self.show_view_name);
        fresh.tool_symbol = self.tool_symbol;
        fresh.show_animated_splash = self.show_animated_splash;
        fresh.splash_started = self.splash_started.take();
        fresh.show_units = self.show_units;
        fresh.orbit_modifier = self.orbit_modifier;
        fresh.two_fingers = self.two_fingers;
        fresh.double_click = self.double_click;
        // A project come from outside while the welcome is open takes the start page's place, not the welcome's.
        fresh.welcome = self.welcome.take().map(welcome::Welcome::over_a_project);
        fresh.shortcuts = std::mem::take(&mut self.shortcuts);
        fresh.shortcut_presets = std::mem::take(&mut self.shortcut_presets);
        fresh.active_shortcut_preset = self.active_shortcut_preset.take();
        fresh.ac.other_dock = self.ac.other_dock.take();
        crate::shortcuts::publish(&fresh.shortcuts);
        (fresh.light_canvas, fresh.scheme, fresh.accent) = (self.light_canvas, self.scheme, self.accent);
        fresh.dark_sheets = self.dark_sheets;
        fresh.railing_section_detail = self.railing_section_detail;
        (fresh.panel_colour, fresh.canvas_colour, fresh.text_colour) = (self.panel_colour, self.canvas_colour, self.text_colour);
        fresh.styled = self.styled;
        fresh.theme_wanted = self.theme_wanted.take();
        fresh.docking = std::mem::take(&mut self.docking);
        (fresh.settings_path, fresh.settings_kept) = (self.settings_path.take(), self.settings_kept.take());
        fresh.window = std::mem::take(&mut self.window);
        (fresh.updates, fresh.revit) = (self.updates.take(), self.revit.take());
        // The assistant's network and the user's choices are the window's, not the project's: its conversation ends with the project.
        fresh.assistant = std::mem::take(&mut self.assistant);
        fresh.assistant.project_replaced();
        // The 3D mouse's reader runs for the window, not the project: without it the cap would move nothing once a project is open.
        fresh.space_mouse = self.space_mouse.take();
        fresh.control = self.control.take();
        fresh.agents = std::mem::take(&mut self.agents);
        fresh.cowork_prefs = std::mem::take(&mut self.cowork_prefs);
        fresh.cowork = fresh.cowork_kept(self.cowork.take());
        fresh.cowork_ai = std::mem::take(&mut self.cowork_ai);
        fresh.opens = std::mem::take(&mut self.opens);
        (fresh.bench, fresh.opening) = (self.bench.take(), self.opening.take());
        fresh.swapping = std::mem::take(&mut self.swapping);
        (fresh.recent, fresh.recent_path) = (std::mem::take(&mut self.recent), self.recent_path.take());
        (fresh.templates, fresh.templates_path) = (std::mem::take(&mut self.templates), self.templates_path.take());
        fresh.autosave = std::mem::take(&mut self.autosave);
        fresh.card = std::mem::take(&mut self.card);
        fresh.pyaddins = self.pyaddins.carried();
        fresh.home = self.home.put_away();
        // A new or opened project keeps the plugins and their tabs: they are the user's folder, not the project's, and the
        // session's external commands were already registered. Re-registering puts them back if the project replaced them.
        (fresh.plugins, fresh.plugin_tabs) = (std::mem::take(&mut self.plugins), std::mem::take(&mut self.plugin_tabs));
        fresh.plugins_job = self.plugins_job.take();
        fresh.plugins_dialog = self.plugins_dialog;
        fresh.plugin_update_prompt = self.plugin_update_prompt.take();
        fresh.plugin_panel_states = std::mem::take(&mut self.plugin_panel_states);
        fresh.plugin_forms = std::mem::take(&mut self.plugin_forms);
        fresh.plugin_form_open = self.plugin_form_open.take();
        fresh.plugins.register(&mut fresh.session);
        fresh.plugin_tabs = fresh.plugins.tabs();
        // A new window starts with no plugin palettes, but this one keeps them: they are the user's folder, as the tabs are.
        crate::dock::set_plugin_palettes(&fresh.plugins.panels());
        // The other open projects and the family documents are the window's, not one project's: they stay through a switch.
        fresh.projects = std::mem::take(&mut self.projects);
        fresh.project_seq = self.project_seq;
        fresh.own_blank = false;
        fresh.tabs = std::mem::take(&mut self.tabs);
        fresh.tab_groups = self.tab_groups;
        fresh.tab_drag_owner = self.tab_drag_owner;
        fresh.next_open_seq = self.next_open_seq;
        fresh.pending_family_load = self.pending_family_load.take();
        fresh.quit_discarded = std::mem::take(&mut self.quit_discarded);
        fresh.families = std::mem::take(&mut self.families);
        fresh.next_doc = self.next_doc;
        fresh.doc_closing = self.doc_closing.take();
        fresh.after_documents = self.after_documents.take();
        fresh.new_family_dialog = self.new_family_dialog.take();
        fresh.new_profile_template = self.new_profile_template;
        fresh.family_from_home = self.family_from_home;
        fresh.family_loading = self.family_loading.take();
        fresh.family_decided = self.family_decided.take();
        fresh.favorites_path = self.favorites_path.take();
        (fresh.library_files, fresh.library_shown) = (std::mem::take(&mut self.library_files), self.library_shown.take());
        fresh.family_clip = self.family_clip.take();
        fresh.paste_asked = self.paste_asked.take();
        fresh
    }

    /// What the system asked for, as File > Open and closing the window do it: a file opened in turn
    /// (the last one wins), and Quit, each asking first about unsaved changes.
    fn os_requests(&mut self, ctx: &Context) {
        // An update being put in place holds the window, so what the system asks waits in its inbox until that has gone through
        // (the window closes) or failed.
        if self.installing() {
            return;
        }
        let events = self.os_events.as_mut().map(|poll| poll()).unwrap_or_default();
        for event in events {
            match event {
                OsEvent::Open(path) => self.opens.push(path),
                OsEvent::Quit => self.guard(Pending::Close, ctx),
            }
        }
        // A file dropped on the window opens as one the system asked for.
        let mut dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        // Over the Assistant palette, a file is for the message.
        self.drop_on_assistant(ctx, &mut dropped);
        // A picture goes in the view it is dropped on.
        self.take_dropped_pictures(ctx, &mut dropped);
        // On a project, a family is loaded into it.
        self.drop_on_project(&mut dropped);
        self.opens.extend(dropped);
        // A Revit file being read holds the files that come meanwhile, which are opened in turn once it is over: the last one wins.
        if !self.importing()
            && let Some(path) = self.opens.pop()
        {
            self.opens.clear();
            // A family replaces nothing, so there is nothing to ask about first.
            if files::is_family(&path) {
                self.open_path(&path);
            } else {
                self.guard(Pending::OpenPath(path), ctx);
            }
        }
    }

    /// Do `p` now, or first ask about unsaved changes. Opening or starting another project (a Revit file too) leaves the
    /// ones open and the family documents as they are, so only quitting and updating ask first.
    fn guard(&mut self, p: Pending, ctx: &Context) {
        match &p {
            Pending::LeaveCentral if self.dirty() => self.pending = Some(p),
            Pending::Recover(_) if self.central.is_some() => self.central_file_warning(),
            Pending::Close => {
                // The family documents first, each asked about while it has unsaved changes; then every open project.
                if !self.families.is_empty() {
                    self.pending_after_documents(Pending::Close);
                    return;
                }
                self.proceed(Pending::Close, ctx);
            }
            Pending::Update => {
                if !self.families.is_empty() {
                    self.pending_after_documents(Pending::Update);
                    return;
                }
                if self.dirty() && !self.quit_discarded.contains(&self.project_seq) {
                    self.pending = Some(Pending::Update);
                    return;
                }
                if let Some(uid) = self.projects.iter().find(|p| p.session.dirty() && !self.quit_discarded.contains(&p.uid)).map(|p| p.uid)
                {
                    self.switch_project_uid(uid);
                    self.pending = Some(Pending::Update);
                    return;
                }
                self.proceed(Pending::Update, ctx);
            }
            _ => self.proceed(p, ctx),
        }
    }

    /// Quitting: asks about each open project with unsaved changes in turn, then closes the window.
    fn close_window_step(&mut self, ctx: &Context) {
        if self.closing {
            return;
        }
        if self.dirty() && !self.quit_discarded.contains(&self.project_seq) {
            self.pending = Some(Pending::Close);
            return;
        }
        if let Some(uid) = self.projects.iter().find(|p| p.session.dirty() && !self.quit_discarded.contains(&p.uid)).map(|p| p.uid) {
            self.switch_project_uid(uid);
            self.pending = Some(Pending::Close);
            return;
        }
        if !self.leave_all_central() {
            return;
        }
        self.retire_every_autosave();
        self.closing = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn proceed(&mut self, p: Pending, ctx: &Context) {
        match p {
            Pending::LeaveCentral => {
                self.leave_central();
            }
            Pending::Recover(backup) => self.recover_backup(backup),
            Pending::New => {
                // In the interface's language: its levels named in it; opened as a new tab beside any project already open.
                let mut s = self.fresh_session();
                match s.execute("new", &json!({"language": self.lang.project().code()})) {
                    Ok(_) => {
                        self.install_new_project(s);
                    }
                    Err(e) => self.status = Status { text: e, error: true, folders: Vec::new() },
                }
            }
            Pending::Template(path) => {
                self.open_template(&path);
            }
            Pending::Sample => self.open_sample(),
            Pending::OpenPath(path) => {
                self.open_path(&path);
            }
            Pending::Open => {
                let revit = self.revit.is_some();
                let name = t(if revit { msg!("BIMCraft project, IFC or Revit") } else { "BIMCraft project or IFC" });
                let dialog = rfd::AsyncFileDialog::new().add_filter(name, &revit::open_extensions(revit));
                self.ask_file(ctx, dialog, false, |app, path| {
                    app.open_path(&path);
                });
            }
            Pending::Close => {
                self.close_window_step(ctx);
            }
            Pending::CloseProject(uid) => {
                self.close_project_uid(uid, ctx);
            }
            Pending::Update => {
                if let Some(uid) = self.projects.iter().find(|p| p.session.dirty() && !self.quit_discarded.contains(&p.uid)).map(|p| p.uid)
                {
                    self.switch_project_uid(uid);
                    self.pending = Some(Pending::Update);
                    return;
                }
                if self.leave_all_central() {
                    self.retire_every_autosave();
                    self.install_update();
                }
            }
        }
    }

    // ---------- the top: Quick Access Toolbar, ribbon, Options Bar ----------

    fn quick_access(&mut self, ui: &mut Ui, view: &str) {
        let ctx = ui.ctx().clone();
        let row = ui
            .horizontal(|ui| {
                if icon_button(ui, Icon::Home, "Home").clicked() {
                    self.toggle_home();
                }
                let file = egui::Button::new(RichText::new(t("File")).color(pal().app_bar_text)).frame(false).min_size(vec2(44.0, 24.0));
                MenuButton::from_button(file).ui(ui, |ui| self.file_menu(ui, &ctx));
                if icon_button(ui, Icon::Open, "Open").clicked() {
                    self.guard(Pending::Open, &ctx);
                }
                // On a family tab, the family document's Save, as Revit saves the active document: never the project.
                if icon_button(ui, Icon::Save, "Save").clicked() {
                    if self.active_family().is_some() {
                        self.family_save(false);
                    } else {
                        self.save(&ctx, None);
                    }
                }
                ui.separator();
                ui.spacing_mut().item_spacing.x = 0.0;
                // A family document's Undo and Redo are its own: the project's steps are not offered while it is open.
                let family = self.family_doc();
                // While sketching, Undo takes back the sketch's last change, as Ctrl+Z does; the model's waits for Finish.
                if icon_button(ui, Icon::Undo, "Undo").clicked() {
                    if family {
                        self.family_undo();
                    } else if self.sketch.is_some() {
                        self.unsketch();
                    } else {
                        self.run("undo", json!({}));
                    }
                }
                if !family {
                    self.steps_list(ui, false);
                }
                ui.add_space(4.0);
                if icon_button(ui, Icon::Redo, "Redo").clicked() {
                    if family {
                        self.family_redo();
                    } else {
                        self.run("redo", json!({}));
                    }
                }
                if !family {
                    self.steps_list(ui, true);
                }
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.separator();
                if icon_button(ui, Icon::View3D, "Default 3D View").clicked() {
                    self.open_3d(None);
                }
                ui.separator();
                if icon_button(ui, Icon::Settings, "Settings").clicked() {
                    self.settings_page = Some(settings::Page::Interface);
                }
                // Close beside the gear, and the Find field narrower for it: the title's room stays as it was.
                ui.add_space(-6.0);
                self.agents_toggle(ui);
                // Find and the presets, in both profiles: BIMCraft's Find a field's width, Rev's an icon among the others.
                ui.separator();
                let find = if style::rev() { icon_button(ui, Icon::Search, "Find") } else { find::button(ui) };
                if find.clicked() {
                    self.find = Some(String::new());
                }
                self.preset_chip(ui);
            })
            .response
            .rect;
        // The project and the view, centred where Revit's title bar has them: in the window's middle when they fit between the
        // buttons on the left and, where the window draws its own title bar, the caption buttons on the right; else as near it
        // as that room allows, and cut short where even it is too little.
        let gap = 12.0;
        // Which palettes show, in both profiles, at the bar's right end where an editor keeps its layout's buttons: a closed
        // palette comes back from here, the Tools palette too, which has no shortcut. The title's middle stays the window's.
        let end = ui.max_rect().right() + if self.own_bar() { 8.0 - 3.0 * titlebar::BUTTON_WIDTH } else { 0.0 } - 4.0;
        let at = Rect::from_min_size(pos2(end - 26.0, row.center().y - 12.0), vec2(26.0, 24.0));
        let palettes = ui.put(at, |ui: &mut Ui| icon_button(ui, Icon::Interface, msg!("Palettes")));
        egui::Popup::menu(&palettes).show(|ui| self.palette_switches(ui));
        let right = at.left() - gap;
        let left = row.right() + gap;
        let mut title = egui::text::LayoutJob::simple_singleline(
            self.family_title().unwrap_or_else(|| self.bar_title(view, (right - left).max(0.0), ui.ctx())),
            FontId::proportional(12.5),
            pal().app_bar_muted,
        );
        title.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(0.0));
        let galley = ui.painter().layout_job(title);
        let width = galley.size().x;
        let x = ui.max_rect().center().x.clamp(left + width / 2.0, (right - width / 2.0).max(left + width / 2.0));
        ui.painter().galley(pos2(x - width / 2.0, row.center().y - galley.size().y / 2.0), galley, pal().app_bar_muted);
    }

    /// The arrow beside Undo (or with `redo`, Redo): a list of the steps, the next first, as Revit's. Hovering one marks it
    /// and every step before it, and a click undoes (or redoes) them all.
    fn steps_list(&mut self, ui: &mut Ui, redo: bool) {
        let what = if redo { "Redo" } else { "Undo" };
        // In a Co-Work session, what this person's undo takes back: their own steps (a guest has them from the host).
        let names: Vec<String> = match &self.cowork {
            Some(cowork::Live::Guest(j)) => j.history(redo).iter().map(|s| named(&s.label, &s.made, &s.removed)).collect(),
            Some(cowork::Live::Host(h)) => self.session.own_steps(h.name(), redo).into_iter().map(step_name).collect(),
            None => match &self.central {
                Some(project) => project.history(redo),
                None => self.session.steps(redo).into_iter().map(step_name).collect(),
            },
        };
        let (rect, arrow) = ui.allocate_exact_size(vec2(12.0, 22.0), Sense::click());
        let label = t(if redo { msg!("Redo History") } else { msg!("Undo History") });
        arrow.widget_info(|| WidgetInfo::labeled(Role::Button, !names.is_empty(), label));
        let (icon, hover) = style::icon_inks();
        if arrow.hovered() && !names.is_empty() {
            ui.painter().rect_filled(rect, 3.0, hover);
        }
        let ink = if names.is_empty() { icon.gamma_multiply(0.4) } else { icon };
        let c = rect.center();
        ui.painter().add(egui::Shape::convex_polygon(
            vec![c + vec2(-3.0, -1.5), c + vec2(3.0, -1.5), c + vec2(0.0, 2.0)],
            ink,
            Stroke::NONE,
        ));
        if names.is_empty() {
            return;
        }
        let arrow = arrow.on_hover_text(label);
        let mut chosen = None;
        egui::Popup::menu(&arrow).width(240.0).show(|ui| {
            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let rows: Vec<Response> = names
                    .iter()
                    .map(|name| {
                        let (_, row) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                        row.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
                        row
                    })
                    .collect();
                let reach = rows.iter().position(Response::hovered);
                for (i, (row, name)) in rows.iter().zip(&names).enumerate() {
                    if reach.is_some_and(|h| i <= h) {
                        ui.painter().rect_filled(row.rect, 0.0, pal().select_fill);
                    }
                    ui.painter().text(
                        row.rect.left_center() + vec2(8.0, 0.0),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(13.0),
                        pal().text,
                    );
                    if row.clicked() {
                        chosen = Some(i + 1);
                    }
                }
                ui.separator();
                let n = reach.map_or(1, |h| h + 1);
                let foot = tf(if redo { msg!("Redo {} steps") } else { msg!("Undo {} steps") }, &[&n.to_string()]);
                let foot = if n == 1 { tf(if redo { msg!("Redo {}") } else { msg!("Undo {}") }, &[&names[0]]) } else { foot };
                ui.label(RichText::new(foot).color(pal().muted));
            });
        });
        if let Some(count) = chosen {
            self.run(&what.to_lowercase(), json!({"count": count}));
        }
    }

    fn ribbon(&mut self, ui: &mut Ui) {
        Frame::new().inner_margin(Margin::symmetric(6, 5)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let spacing = ui.spacing().item_spacing.x;
                let avail = ui.available_width();
                let row_top = ui.cursor().min;
                // The tab that has just been picked (or a contextual tab that has just come) is brought into view: the row
                // scrolls in a window too narrow for it, and its last tabs are out of sight.
                let seen = UiId::unique("ribbon-tab-seen");
                let context = self.context_tab();
                let now = (tab_key(self.tab), context.clone());
                let changed = ui.ctx().data(|d| d.get_temp::<(u64, Option<String>)>(seen)).as_ref() != Some(&now);
                // A contextual tab that has just come shows, even while another tab stays picked.
                let came = changed && ui.ctx().data(|d| d.get_temp::<(u64, Option<String>)>(seen)).is_none_or(|(_, c)| c != context);
                ui.ctx().data_mut(|d| d.insert_temp(seen, now));
                let plugin_tabs: Vec<String> = self.plugin_tabs.iter().map(|p| self.plugin_tab_name(p)).collect();
                // In Edit Tools each tab but the contextual one has its box before it.
                let boxed = if self.editing_tools { RIBBON_TAB_BOX } else { 0.0 };
                // Every tab of the row, measured as the pills draw them (built-ins, then plugins, then the contextual one). One
                // taken out by its box in Edit Tools is no tab of the row, so nothing below scrolls to it or lists it.
                // Room the right-hand controls take: the fold button, Done while Edit Tools is on, and the overflow
                // controls when the tabs do not fit.
                let fold_w = 26.0;
                let done_w = if self.editing_tools {
                    // As `popup::primary` letters it.
                    let text_w = ui.painter().layout_no_wrap(t("Done").to_string(), style::semibold(14.0), pal().text).size().x;
                    text_w + ui.spacing().button_padding.x * 2.0
                } else {
                    0.0
                };
                let mut right_children_w = fold_w;
                if self.editing_tools {
                    right_children_w += spacing + done_w;
                }
                let base_tabs_room = (avail - spacing - right_children_w).max(0.0);
                // Closer together before any scrolls out of sight, with room kept for a contextual one.
                let pad = {
                    let own = TABS.iter().filter(|(tab, ..)| self.tab_shown(*tab)).map(|(_, l, _)| *l);
                    let plugins = plugin_tabs.iter().enumerate().filter(|(i, _)| self.tab_shown(Tab::Plugin(*i))).map(|(_, l)| l.as_str());
                    let labels: Vec<&str> = own.chain(plugins).chain([TAB_KEPT]).collect();
                    let boxes = boxed * (labels.len() - 1) as f32;
                    ribbon_tab_pad(ui, labels.into_iter(), base_tabs_room - boxes)
                };
                let mut items: Vec<RibbonTabItem> = Vec::with_capacity(TABS.len() + plugin_tabs.len() + 1);
                for (tab, label, _) in TABS {
                    if !self.tab_shown(tab) {
                        continue;
                    }
                    items.push(RibbonTabItem {
                        tab,
                        label: label.to_string(),
                        menu_label: t(label).to_string(),
                        boxed,
                        width: boxed + ribbon_tab_width(ui, label, pad),
                        contextual: false,
                    });
                }
                for (i, label) in plugin_tabs.into_iter().enumerate() {
                    let tab = Tab::Plugin(i);
                    if !self.tab_shown(tab) {
                        continue;
                    }
                    items.push(RibbonTabItem {
                        tab,
                        label: label.clone(),
                        // A plugin's own tab name is its manifest's data, never translated in the list of tabs out of view.
                        menu_label: label.clone(),
                        boxed,
                        width: boxed + ribbon_tab_width(ui, &label, pad),
                        contextual: false,
                    });
                }
                if let Some(name) = context {
                    items.push(RibbonTabItem {
                        tab: Tab::Context,
                        menu_label: name.clone(),
                        boxed: 0.0,
                        width: ribbon_tab_width(ui, &name, pad),
                        label: name,
                        contextual: true,
                    });
                }
                let mut starts = Vec::with_capacity(items.len());
                let mut content_width = 0.0;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        content_width += TAB_GAP;
                    }
                    starts.push(content_width);
                    content_width += item.width;
                }
                let overflow = content_width > base_tabs_room + 0.5;
                let arrow_w = 22.0;
                let menu_w = ui.painter().layout_no_wrap("•••".to_string(), FontId::proportional(13.0), pal().text).size().x + 24.0;
                if overflow {
                    right_children_w += spacing + menu_w + spacing + arrow_w;
                }
                let left_w = if overflow { arrow_w + spacing } else { 0.0 };
                let tabs_room = (avail - left_w - spacing - right_children_w).max(0.0);
                let max_offset = (content_width - tabs_room).max(0.0);
                let mut offset = if overflow { self.ribbon_scroll.clamp(0.0, max_offset) } else { 0.0 };
                let scroll_left = row_top.x + left_w;
                let scroll_rect = Rect::from_min_size(pos2(scroll_left, row_top.y), vec2(tabs_room, 24.0));
                // A layout change (window resized, a plugin's tab added, a language or theme changed) keeps the active
                // tab in view; when the tabs fit again the offset is reset to zero above.
                let layout_key = (tabs_room, content_width, items.len());
                let layout_seen = UiId::unique("ribbon-tabs-layout");
                let relaid = ui.ctx().data(|d| d.get_temp::<(f32, f32, usize)>(layout_seen)) != Some(layout_key);
                ui.ctx().data_mut(|d| d.insert_temp(layout_seen, layout_key));
                // The wheel over an overflowing row scrolls it sideways: vertical wheel down to the right, Shift+wheel and a
                // horizontal trackpad as they come, consumed so the view under the ribbon does not also move.
                let wheel_rect = if overflow {
                    Rect::from_min_max(
                        pos2(row_top.x, row_top.y),
                        pos2(scroll_left + tabs_room + spacing + menu_w + spacing + arrow_w, row_top.y + 24.0),
                    )
                } else {
                    scroll_rect
                };
                if overflow && ui.is_enabled() && ui.ctx().pointer_hover_pos().is_some_and(|p| wheel_rect.contains(p)) {
                    let delta = ui.input(|i| i.smooth_scroll_delta);
                    let before = offset;
                    if delta != egui::Vec2::ZERO {
                        offset = (offset - (delta.x + delta.y)).clamp(0.0, max_offset);
                    }
                    ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
                    if (offset - before).abs() > 0.01 {
                        ui.ctx().request_repaint();
                    }
                }
                if overflow {
                    let left_active = offset > 0.5;
                    if ribbon_scroll_button(ui, true, SCROLL_TABS_LEFT, left_active).clicked() {
                        // One tab to the left, whole if it fits the row, else most of the row's width.
                        if let Some(i) = (0..items.len()).rev().find(|&i| starts[i] < offset - 0.5) {
                            let target = if items[i].width > tabs_room { (offset - tabs_room * 0.8).max(0.0) } else { starts[i] };
                            offset = target.clamp(0.0, max_offset);
                            ui.ctx().request_repaint();
                        }
                    }
                }
                let mut focused = None;
                let mut rects: Vec<Rect> = Vec::with_capacity(items.len());
                let tab_before = self.tab;
                let out = ScrollArea::horizontal()
                    .id_salt("ribbon-tabs")
                    .max_width(tabs_room)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .scroll_source(egui::scroll_area::ScrollSource::NONE)
                    .horizontal_scroll_offset(offset)
                    .animated(false)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = TAB_GAP;
                            for (i, item) in items.iter().enumerate() {
                                if item.boxed > 0.0 {
                                    self.ribbon_tab_box(ui, item.tab, &item.menu_label);
                                }
                                let r = ribbon_tab_button(ui, &item.label, self.tab == item.tab, item.contextual, pad);
                                if r.has_focus() {
                                    focused = Some(i);
                                }
                                // Its box is part of it: scrolled into view and listed with it.
                                rects.push(r.rect.with_min_x(r.rect.left() - item.boxed));
                                self.ribbon_tab(&r, item.tab);
                            }
                        });
                    });
                // The real viewport and content measure what ScrollArea actually draws (its pixel rounding can differ from our
                // natural widths), so every offset target is clamped to the real maximum and kept in bounds to avoid overscroll.
                let inner = out.inner_rect;
                let scroll_max = (out.content_size.x - inner.width()).max(0.0);
                let shown_offset = out.state.clamped_offset().x.min(scroll_max);
                let actual_ends: Vec<f32> = rects.iter().map(|r| shown_offset + (r.right() - inner.left())).collect();
                let ensure_tab = |moved: &mut f32, i: usize| {
                    if !overflow || i >= rects.len() {
                        return;
                    }
                    let rect = rects[i];
                    let shift = shown_offset - *moved;
                    let left = rect.left() + shift;
                    let right = rect.right() + shift;
                    if left < inner.left() - 0.5 {
                        *moved += left - inner.left();
                    } else if right > inner.right() + 0.5 {
                        *moved += right - inner.right();
                    }
                    *moved = moved.clamp(0.0, scroll_max);
                };
                let mut next_offset = shown_offset;
                let mut targets: Vec<usize> = Vec::new();
                if (changed || relaid)
                    && let Some(i) = items.iter().position(|it| it.tab == self.tab)
                {
                    targets.push(i);
                }
                if came
                    && let Some(i) = items.iter().position(|it| it.tab == Tab::Context)
                    && !targets.contains(&i)
                {
                    targets.push(i);
                }
                // A tab picked in this row (a click or Enter/Space on a focused pill) is brought into view next frame too.
                if self.tab != tab_before {
                    if let Some(i) = items.iter().position(|it| it.tab == self.tab)
                        && !targets.contains(&i)
                    {
                        targets.push(i);
                    }
                    ui.ctx().request_repaint();
                }
                // A tab reached by Tab/Shift+Tab is brought into view as it takes the keyboard focus.
                if let Some(i) = focused
                    && !targets.contains(&i)
                {
                    targets.push(i);
                }
                let mut moved = shown_offset;
                for i in targets {
                    ensure_tab(&mut moved, i);
                }
                if (moved - shown_offset).abs() > 0.01 {
                    next_offset = moved;
                    ui.ctx().request_repaint();
                }
                let out_of_view: Vec<(Tab, String)> = if overflow {
                    items
                        .iter()
                        .enumerate()
                        // In Edit Tools the row has the tabs taken out too, for their boxes: the arrows reach those.
                        .filter(|(_, it)| !self.tab_taken_out(it.tab))
                        .filter(|(i, _)| {
                            let r = rects[*i];
                            r.left() < inner.left() - 0.5 || r.right() > inner.right() + 0.5
                        })
                        .map(|(_, it)| (it.tab, it.menu_label.clone()))
                        .collect()
                } else {
                    Vec::new()
                };
                let right_active = overflow && shown_offset < scroll_max - 0.5;
                let mut right_clicked = false;
                let mut menu_pick = None;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (icon, label) = if self.ribbon_min {
                        (Icon::Expand, msg!("Expand the Ribbon"))
                    } else {
                        (Icon::Minimize, msg!("Minimize the Ribbon"))
                    };
                    if icon_button(ui, icon, label).clicked() {
                        self.fold_ribbon(!self.ribbon_min);
                    }
                    // Edit Tools on: the ribbon's buttons are boxes to tick until this, which keeps the layout in the selected preset.
                    if self.editing_tools
                        && ui
                            .add(crate::popup::primary(t("Done")))
                            .on_hover_text(t("Done keeps the tools, panels and layout in the selected preset"))
                            .clicked()
                    {
                        self.edit_tools(false);
                    }
                    if overflow {
                        if let Some(tab) = ribbon_more_tabs_menu(ui, &out_of_view) {
                            menu_pick = Some(tab);
                        }
                        if ribbon_scroll_button(ui, false, SCROLL_TABS_RIGHT, right_active).clicked() {
                            right_clicked = true;
                        }
                    }
                });
                if right_clicked {
                    // One tab to the right, whole if it fits the row, else most of the row's width.
                    if let Some(i) = (0..items.len()).find(|&i| actual_ends[i] > shown_offset + inner.width() + 0.5) {
                        let target = if rects[i].width() > inner.width() {
                            (shown_offset + inner.width() * 0.8).min(scroll_max)
                        } else {
                            (actual_ends[i] - inner.width()).max(0.0)
                        };
                        next_offset = target.clamp(0.0, scroll_max);
                        ui.ctx().request_repaint();
                    }
                }
                if let Some(tab) = menu_pick {
                    let same = self.tab == tab;
                    self.ribbon_peek = self.ribbon_min && !(self.ribbon_peek && same);
                    self.tab = tab;
                    if let Some(i) = items.iter().position(|it| it.tab == tab) {
                        let mut moved = shown_offset;
                        ensure_tab(&mut moved, i);
                        next_offset = moved;
                    }
                    // The click in the More tabs menu is on a popup under the ribbon, not on the view: let the folded
                    // ribbon's peek stay open for this release rather than close on the same click that chose the tab.
                    if self.ribbon_min {
                        ui.ctx().data_mut(|d| d.insert_temp(UiId::unique("ribbon-more-menu"), true));
                    }
                    ui.ctx().request_repaint();
                }
                self.ribbon_scroll = if overflow { next_offset.clamp(0.0, scroll_max) } else { 0.0 };
            });
        });
        let base = ui.min_rect();
        if !self.ribbon_min {
            ui.painter().hline(base.x_range(), base.bottom(), Stroke::new(1.0, pal().border));
        }
        self.ribbon_bottom = ui.min_rect().left_bottom();
        if !self.ribbon_min {
            self.ribbon_panels(ui);
        }
    }

    /// A tab of the Tools palette's rail, when it is shown: its box in Edit Tools, and its button.
    fn rail_tab(&mut self, ui: &mut Ui, tab: Tab, icon: Icon, label: &str, open: bool) {
        if !self.tab_shown(tab) {
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            self.tab_box(ui, tab, label, 30.0);
            if rail_button(ui, icon, label, open).clicked() {
                self.tab = tab;
            }
        });
    }

    /// `tab_box` on the ribbon's row, nearer its own tab than the one before.
    fn ribbon_tab_box(&mut self, ui: &mut Ui, tab: Tab, label: &str) {
        if self.editing_tools {
            ui.add_space(4.0);
            self.tab_box(ui, tab, label, 24.0);
            ui.add_space(-4.0);
        }
    }

    /// In Edit Tools, the box beside a tab's name, as tall as the tab: ticked while the window shows the tab.
    fn tab_box(&mut self, ui: &mut Ui, tab: Tab, label: &str, height: f32) {
        if !self.editing_tools {
            return;
        }
        let shown = !self.tab_taken_out(tab);
        let (rect, r) = ui.allocate_exact_size(vec2(14.0, height), Sense::click());
        let name = tf("Show the {} tab", &[label]);
        r.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, shown, &name));
        tick(ui.painter(), Rect::from_center_size(rect.center(), vec2(12.0, 12.0)), shown);
        if r.has_focus() {
            ui.painter().rect_stroke(rect, 2.0, style::focus_ring(), StrokeKind::Inside);
        }
        if r.on_hover_text(name).clicked() {
            self.toggle_tab(tab);
        }
    }

    /// A ribbon tab's clicks: one picks it (and, while the ribbon is folded, shows its tools under the tabs, or hides
    /// them again), two fold the ribbon to its tabs or open it again, as Revit's do.
    fn ribbon_tab(&mut self, r: &Response, tab: Tab) {
        if r.double_clicked() {
            self.fold_ribbon(!self.ribbon_min);
        } else if r.clicked() {
            self.ribbon_peek = self.ribbon_min && !(self.ribbon_peek && self.tab == tab);
            self.tab = tab;
        }
    }

    fn fold_ribbon(&mut self, folded: bool) {
        self.ribbon_min = folded;
        self.ribbon_peek = false;
    }

    /// The folded ribbon's tools, under its tabs over everything else, until one is picked or a click lands elsewhere.
    fn ribbon_peek(&mut self, ctx: &Context) {
        let tool = self.tool.clone();
        let frame = Frame::popup(&ctx.global_style()).fill(pal().surface).inner_margin(0.0);
        let shown = Area::new(UiId::unique("ribbon-peek"))
            .order(Order::Foreground)
            .fixed_pos(self.ribbon_bottom)
            .show(ctx, |ui| frame.show(ui, |ui| self.ribbon_panels(ui)).response.rect);
        let rect = shown.inner;
        let from_more_menu = ctx.data_mut(|d| d.remove_temp::<bool>(UiId::unique("ribbon-more-menu"))).unwrap_or(false);
        let (released, at) = ctx.input(|i| (i.pointer.primary_released(), i.pointer.interact_pos()));
        let inside = at.is_some_and(|p| rect.contains(p));
        let on_tabs = at.is_some_and(|p| p.y < rect.top());
        // A tool picked, a button done (one that opens a menu keeps it open), or a click elsewhere.
        if self.tool != tool || (released && !from_more_menu && !Popup::is_any_open(ctx) && (inside || !on_tabs)) {
            self.ribbon_peek = false;
        }
    }

    /// The panels of `tab`: on the ribbon side by side, in the Tools palette as rows.
    fn tab_content(&mut self, ui: &mut Ui, tab: Tab) {
        // The panels' keys: `tab:<tab>/<panel>`, a plugin's `tab:plugin:<name>/<panel>`, a contextual tab's `tab:Modify/…`.
        let name = self.panels_name(tab);
        ribbon::set_tab(&name);
        ribbon::begin_tab();
        // A drafting view shows no model: the tabs that build one have nothing to draw in, and are greyed as North Arrow is
        // where it can't stand.
        let drafting = self.in_drafting();
        let model_tab = matches!(
            tab,
            Tab::Architecture | Tab::Structure | Tab::Plumbing | Tab::Electrical | Tab::Lightning | Tab::Data | Tab::Insert | Tab::Massing
        );
        ui.add_enabled_ui(!(drafting && model_tab), |ui| match tab {
            Tab::Architecture => self.architecture_tab(ui),
            Tab::Structure => self.structure_tab(ui),
            Tab::Plumbing => self.plumbing_tab(ui),
            Tab::Hvac => self.hvac_tab(ui),
            Tab::Electrical => self.electrical_tab(ui),
            Tab::Lightning => self.lightning_tab(ui),
            Tab::Data => self.data_tab(ui),
            Tab::Insert => self.insert_tab(ui),
            Tab::Annotate => self.annotate_tab(ui),
            Tab::Massing => self.massing_tab(ui),
            Tab::Site => self.site_tab(ui),
            Tab::Irrigation => self.irrigation_tab(ui),
            Tab::View => self.view_tab(ui),
            Tab::Collaborate => self.collaborate_tab(ui),
            Tab::Manage => self.manage_tab(ui),
            Tab::PyAddins => self.pyaddins_tab(ui),
            Tab::Modify | Tab::Context => self.modify_tab(ui),
            Tab::Plugin(i) => self.plugin_tab(ui, i),
        });
        if ribbon::drawn_panels() == 0 && ribbon::hidden_panels() > 0 {
            self.empty_tab_notice(ui, &name);
        }
    }

    /// The name `tab`'s panels' keys carry now: its own ([`Self::tab_name`]), or a schedule's tab's, whose panels are others.
    fn panels_name(&self, tab: Tab) -> String {
        if matches!(tab, Tab::Modify | Tab::Context) && self.schedule_context() {
            return schedgrid::ribbon::KEY.to_string();
        }
        self.tab_name(tab)
    }

    /// The name a tab's panels' keys carry: its English name, `plugin:<name>` for a plugin's tab, `Modify` for the contextual
    /// tab, which the same panels draw.
    fn tab_name(&self, tab: Tab) -> String {
        match tab {
            // The manifest's name, never translated: a key must read the same in every language.
            Tab::Plugin(i) => {
                let name = self.plugin_tabs.get(i).and_then(|t| t.name.clone()).unwrap_or_else(|| "Plugins".to_string());
                format!("plugin:{name}")
            }
            Tab::Modify | Tab::Context => "Modify".to_string(),
            tab => TABS.iter().find(|(t, ..)| *t == tab).map_or("", |(_, label, _)| *label).to_string(),
        }
    }

    /// Every tab the window can show and its panels, in the order they are drawn: the built-in tabs of `PANELS`, then the plugins'
    /// tabs in the order they loaded, then any tab or panel the window has drawn that those don't name (a family document's, a tool's
    /// own). The panels menu and the preset editor both read this one list (ТЗ-019.2 R10).
    pub(crate) fn panel_groups(&self) -> Vec<(String, Vec<String>)> {
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for (tab, panels) in PANELS {
            let name = self.tab_name(tab);
            for panel in panels {
                add_panel(&mut groups, &mut seen, &name, panel);
            }
        }
        for panel in schedgrid::ribbon::panel_titles() {
            add_panel(&mut groups, &mut seen, schedgrid::ribbon::KEY, panel);
        }
        for tab in &self.plugin_tabs {
            // The manifest's name, never translated: a key reads the same in every language.
            let name = format!("plugin:{}", tab.name.clone().unwrap_or_else(|| "Plugins".to_string()));
            for panel in &tab.panels {
                add_panel(&mut groups, &mut seen, &name, &panel.name);
            }
        }
        for key in &self.panel_keys {
            let Some((tab, panel)) = key.strip_prefix("tab:").and_then(|k| k.split_once('/')) else { continue };
            add_panel(&mut groups, &mut seen, tab, panel);
        }
        groups
    }

    /// The panel keys in one flat set, as the preset editor lists them: [`Self::panel_groups`] read across, never `PANELS` again.
    pub(crate) fn known_panel_keys(&self) -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        for (tab, panels) in self.panel_groups() {
            for panel in panels {
                keys.insert(format!("tab:{tab}/{panel}"));
            }
        }
        keys
    }

    /// BIMCraft's Tools palette, in place of the ribbon: a rail of the ribbon's tabs down its left, and beside it, as rows under their
    /// panels' names, the Select panel, the tool in hand's or the selection's (the contextual tab's, named for it) and the open tab's.
    pub(crate) fn tool_column(&mut self, ui: &mut Ui) {
        let open = if self.tab == Tab::Context { self.back } else { self.tab };
        // The Select panel belongs to the open tab: its key, and the tab's panels' keys, follow it.
        ribbon::set_tab(&self.panels_name(open));
        // The rail and the rows side by side, each in a rect of its own: what is wider than the rows' is cut, never widens the column.
        let all = ui.available_rect_before_wrap();
        // In Edit Tools each tab has its box beside it.
        let wide = if self.editing_tools { 56.0 } else { 36.0 };
        let rail = all.with_max_x(all.left() + wide).shrink2(vec2(2.0, 4.0));
        let rows = all.with_min_x(all.left() + wide + 4.0);
        ui.painter().vline(rows.left() - 2.0, all.y_range().shrink(6.0), Stroke::new(1.0, pal().border));
        ui.scope_builder(UiBuilder::new().max_rect(rail), |ui| {
            // A palette too short for every tab scrolls them, as the rows beside them scroll theirs.
            ScrollArea::vertical().id_salt("tool-rail").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (tab, label, icon) in TABS {
                    self.rail_tab(ui, tab, icon, t(label), tab == open);
                }
                // The plugins' tabs come after BIMCraft's, scrolling with them.
                let plugin_tabs: Vec<String> = self.plugin_tabs.iter().map(|p| self.plugin_tab_name(p)).collect();
                for (i, label) in plugin_tabs.iter().enumerate() {
                    self.rail_tab(ui, Tab::Plugin(i), Icon::Code, label, Tab::Plugin(i) == open);
                }
            });
        });
        ui.scope_builder(UiBuilder::new().max_rect(rows), |ui| {
            // Edit Profile can be reached near the bottom of this column. Its draft opens with the editing tools visible.
            let scroll = if self.editing_roof_profile() { "roof-profile-tools" } else { "tool-column" };
            ScrollArea::both().id_salt(scroll).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(rows.width() - 12.0);
                let edit = if self.editing_tools { msg!("Done") } else { msg!("Edit Tools") };
                let tip = msg!(
                    "Tick the tools and panels this window shows; Done keeps them, and the palette layout, in the selected preset; Find still has the others"
                );
                if ui.button(t(edit)).on_hover_text(t(tip)).clicked() {
                    self.edit_tools(!self.editing_tools);
                }
                ribbon::rows(ui, |ui| self.select_panel(ui));
                ribbon::skip_select(true);
                let context = self.context_tab();
                if let Some(name) = &context {
                    ui.add_space(8.0);
                    ui.label(RichText::new(name).color(pal().context).strong());
                    ribbon::set_tab(&self.panels_name(Tab::Context));
                    ribbon::rows(ui, |ui| self.modify_tab(ui));
                }
                // The Modify tab is what the contextual rows already are.
                if open != Tab::Modify || context.is_none() {
                    ui.add_space(8.0);
                    // Painted: the rail's button already names it for screen readers.
                    let (label, plugin) = match open {
                        Tab::Plugin(i) => (self.plugin_tabs.get(i).map(|t| self.plugin_tab_name(t)).unwrap_or_default(), true),
                        tab => (TABS.iter().find(|(t, ..)| *t == tab).map_or("", |(_, label, _)| *label).to_string(), false),
                    };
                    let label = if plugin { label } else { t(&label).to_string() };
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, style::semibold(13.0), pal().text);
                    ribbon::rows(ui, |ui| self.tab_content(ui, open));
                }
                ribbon::skip_select(false);
            });
        });
    }

    /// The ribbon tab's panels of tools.
    fn ribbon_panels(&mut self, ui: &mut Ui) {
        Frame::new().inner_margin(Margin::symmetric(6, 4)).show(ui, |ui| {
            // A tab wider than the window folds its last panels; one still too wide scrolls sideways, each tab where it was
            // left.
            let key = UiId::unique(("ribbon-widths", tab_key(self.tab)));
            let room = ui.available_width();
            egui::ScrollArea::horizontal().id_salt(tab_key(self.tab)).auto_shrink([false, true]).show(ui, |ui| {
                ribbon::tab(ui, key, room, |ui| {
                    ui.horizontal(|ui| self.tab_content(ui, self.tab));
                });
            });
        });
    }

    /// The application menu, under the File tab.
    fn file_menu(&mut self, ui: &mut Ui, ctx: &Context) {
        let item = |ui: &mut Ui, label: &str, keys: Option<KeyboardShortcut>| {
            let b = egui::Button::new(t(label));
            ui.add(match keys {
                Some(k) => b.shortcut_text(ctx.format_shortcut(&k)),
                None => b,
            })
            .clicked()
        };
        let cmd = |k: Key| Some(KeyboardShortcut::new(Modifiers::COMMAND, k));
        // As Revit's: New and Open, each of a project or a family.
        SubMenuButton::new(t("New")).ui(ui, |ui| {
            if item(ui, msg!("Project"), cmd(Key::N)) {
                self.new_project();
            }
            if item(ui, msg!("Family…"), None) {
                self.new_family_dialog = Some(editor::Template::Of(bimcraft_core::family::Category::Generic));
            }
        });
        SubMenuButton::new(t("Open")).ui(ui, |ui| {
            if item(ui, msg!("Project…"), cmd(Key::O)) {
                self.guard(Pending::Open, ctx);
            }
            if item(ui, msg!("Family…"), None) {
                self.open_family(ctx);
            }
        });
        if item(ui, msg!("Close Project"), None) {
            let uid = self.project_seq;
            self.request_close_project(uid, ctx);
        }
        self.recent_menu(ui, ctx);
        // On a family tab, Save and Save As are the family document's, and say so: the project is never saved from there.
        let save_as = Some(KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::S));
        if self.active_family().is_some() {
            if item(ui, msg!("Save Family"), cmd(Key::S)) {
                self.family_save(false);
            }
            if item(ui, msg!("Save Family As…"), save_as) {
                self.family_save(true);
            }
        } else {
            if item(ui, "Save", cmd(Key::S)) {
                self.save(ctx, None);
            }
            // As Revit's: Save As a project, or as a template New starts projects from.
            SubMenuButton::new(t("Save As")).ui(ui, |ui| {
                if item(ui, msg!("Project…"), save_as) {
                    self.save_as(ctx, None);
                }
                if item(ui, msg!("Template…"), None) {
                    self.save_as_template(ctx);
                }
            });
            // As in Settings > Files: kept for every save after.
            ui.checkbox(&mut self.compressed_save, t("Compressed save"))
                .on_hover_text(t("⚠ A compressed project is much smaller, but saving and opening it take longer."));
        }
        if !self.autosave.candidates.is_empty() && item(ui, msg!("Recover Autosave…"), None) {
            self.autosave.show_recovery = true;
        }
        SubMenuButton::new(t("Export")).ui(ui, |ui| {
            let shortcut = ctx.format_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::P));
            if ui.add(egui::Button::new(t("Export…")).shortcut_text(shortcut)).clicked() {
                self.open_export(None);
            }
            if ui.button(t("Publisher…")).clicked() {
                self.open_publisher();
            }
            if ui.button(t("Print Set…")).clicked() {
                self.open_print_sets(None);
            }
            if ui
                .button(t("LandXML…"))
                .on_hover_text(t("The project's toposurfaces and toposolids, or those selected, as LandXML surfaces"))
                .clicked()
            {
                self.export_landxml(ctx);
            }
        });
        self.report_menu(ui);
        self.update_menu(ui);
        ui.separator();
        if item(ui, msg!("Settings…"), Some(KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma))) {
            self.settings_page = Some(settings::Page::Interface);
        }
        ui.separator();
        if item(ui, msg!("Exit"), None) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Ribbon buttons that pick tools, under the panel's name.
    /// The Select panel each tab starts with: Modify, and Revit's Filter while something is selected, to keep some of it by
    /// category or by the values of a parameter they all have.
    fn select_panel(&mut self, ui: &mut Ui) {
        // The Tools palette draws it once, over the tabs it shows.
        if ribbon::skipping_select() {
            return;
        }
        panel(ui, msg!("Select"), |ui| {
            if big_button(ui, Icon::Modify, "Modify", structure::same_tool(&self.tool, &Tool::Modify), msg!("Modify (MD): select elements"))
                .clicked()
            {
                self.set_tool(Tool::Modify);
            }
            if !self.selection.is_empty() {
                let tip = msg!("Filter: keep some of the selection, by category or by the values of a parameter they all have");
                if big_button(ui, Icon::Filter, "Filter", self.selection_filter.is_some(), tip).clicked() {
                    self.open_filter();
                }
            }
        });
        // Edit Group's Add, Remove, Finish and Cancel, beside Select on every tab while a group is edited.
        self.edit_group_panel(ui);
    }

    fn tools(&mut self, ui: &mut Ui, name: &str, tools: Tools) {
        panel(ui, name, |ui| {
            for (icon, label, tip, tool) in tools {
                self.model_tool(ui, *icon, label, tip, tool);
            }
        });
    }

    /// A tool's button on its panel, on the Tools palette or in the Archicad toolbox.
    fn model_tool(&mut self, ui: &mut Ui, icon: Icon, label: &str, tip: &str, tool: &Tool) {
        // In the panel's list and the palette only: the ribbon has no width to spare for it, and the Wall tool's Type
        // Selector offers the same types.
        let listed = [
            CURTAIN_TOOL,
            SWEEP_TOOL,
            REVEAL_TOOL,
            FASCIA_TOOL,
            GUTTER_TOOL,
            SOFFIT_TOOL,
            DOWNSPOUT_TOOL,
            EXTRUSION_TOOL,
            dormercut::CUT_TOOL,
        ]
        .contains(&label);
        if listed && !ribbon::listing() {
            return;
        }
        // Wall and Curtain Wall are one tool, told apart by the type it draws.
        let curtain_type =
            self.types.get("wall").is_some_and(|n| self.session.model.types.wall.get(n).is_some_and(|t| t.curtain.is_some()));
        let wall = matches!(tool, Tool::Wall(_));
        let active = structure::same_tool(&self.tool, tool) && (!wall || curtain_type == (label == CURTAIN_TOOL));
        // It draws in a drafting view alone: anywhere else its button is grey, and says where it works. Editing the ribbon
        // still picks it.
        if matches!(tool, Tool::GraphicLegend) && !self.in_drafting() && !ribbon::editing_tools() {
            let r = ui.add_enabled_ui(false, |ui| big_button(ui, icon, label, active, tip)).inner;
            r.on_disabled_hover_text(t(LEGEND_IN_DRAFTING));
            return;
        }
        let r = big_button(ui, icon, label, active, tip);
        // On the ribbon, Wall drops down its kinds from its name, as Revit's Wall button does: Wall, Curtain Wall and
        // Wall: Sweep and Wall: Reveal; its icon draws a wall.
        if wall && label == "Wall" && !ribbon::listing() && self.wall_drop_down(ui, &r) {
            return;
        }
        // Roof drops down its kinds the same way, as Revit's Roof button does: by Footprint, by Extrusion, and what runs along its eaves.
        if label == "Roof" && !ribbon::listing() && self.roof_drop_down(ui, &r) {
            return;
        }
        // Dormer's are the one-click dormer and Dormer Cut.
        if label == "Dormer" && !ribbon::listing() && self.dormer_drop_down(ui, &r) {
            return;
        }
        if r.clicked() {
            if wall && curtain_type != (label == CURTAIN_TOOL) {
                let m = &self.session.model;
                let name = if label == CURTAIN_TOOL {
                    m.types.wall.iter().find(|(_, t)| t.curtain.is_some()).map(|(n, _)| n.clone())
                } else {
                    m.default_type("wall").map(String::from)
                };
                if let Some(name) = name {
                    self.types.insert("wall", name);
                }
            }
            self.set_tool(tool.clone());
        }
        // Roof by Face has no drop-down to stand in where the tools are rows: it follows Roof by Extrusion there.
        if label == EXTRUSION_TOOL && ribbon::listing() && small_button(ui, Icon::RoofByFace, BY_FACE_TOOL, false, BY_FACE_TIP).clicked() {
            self.by_mass("roof_by_face");
        }
    }

    /// Wall's drop-down on the ribbon: a caret by its name, which a click on the name opens. Its rows are Wall, Curtain Wall,
    /// Wall: Sweep and Wall: Reveal, each the tool. True when the click was the drop-down's, not the tool's.
    fn wall_drop_down(&mut self, ui: &mut Ui, r: &Response) -> bool {
        drop_caret(ui, r);
        // The name's half of the button, the lower, is the drop-down's; the icon's starts the tool.
        let on_name = r.clicked() && r.interact_pointer_pos().is_some_and(|p| p.y > r.rect.center().y + r.rect.height() * 0.1);
        if on_name {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(r));
        }
        let mut picked: Option<&'static str> = None;
        egui::Popup::menu(r).open_memory(None).show(|ui| {
            ui.set_min_width(170.0);
            // As narrow as its rows: a menu otherwise stretches to the window's width.
            ui.set_max_width(220.0);
            for (icon, label, tip) in [
                (Icon::Wall, "Wall", msg!("Wall (WA): each click builds a wall; Enter or Esc ends the chain")),
                (Icon::CurtainWall, CURTAIN_TOOL, msg!("Curtain Wall: a wall divided by its type's pattern into panels and mullions")),
                (
                    Icon::WallSweep,
                    SWEEP_TOOL,
                    msg!("Wall: Sweep: in a 3D view, a section or an elevation, click a wall to run a profile along it at the cursor's height"),
                ),
                (Icon::WallReveal, REVEAL_TOOL, REVEAL_TIP),
            ] {
                if menu_row(ui, icon, label, tip).clicked() {
                    picked = Some(label);
                }
            }
        });
        match picked {
            Some(SWEEP_TOOL) => self.set_tool(Tool::WallSweep),
            Some(REVEAL_TOOL) => self.set_tool(Tool::WallReveal),
            Some(label) => {
                let m = &self.session.model;
                let curtain = label == CURTAIN_TOOL;
                let name = if curtain {
                    m.types.wall.iter().find(|(_, t)| t.curtain.is_some()).map(|(n, _)| n.clone())
                } else {
                    m.default_type("wall").map(String::from)
                };
                if let Some(name) = name {
                    self.types.insert("wall", name);
                }
                self.set_tool(Tool::Wall(Vec::new()));
            }
            None => {}
        }
        on_name
    }

    /// Roof's drop-down on the ribbon, as Wall's and as Revit's: a caret by its name, which a click on the name opens. Its rows
    /// are Roof by Footprint, Roof by Extrusion and Roof by Face, a rule, then Roof: Fascia (Roof: Soffit before it and Roof:
    /// Gutter after it, where they're built), each the tool. True when the click was the drop-down's, not the tool's.
    fn roof_drop_down(&mut self, ui: &mut Ui, r: &Response) -> bool {
        drop_caret(ui, r);
        let on_name = r.clicked() && r.interact_pointer_pos().is_some_and(|p| p.y > r.rect.center().y + r.rect.height() * 0.1);
        if on_name {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(r));
        }
        let mut picked: Option<&'static str> = None;
        egui::Popup::menu(r).open_memory(None).show(|ui| {
            ui.set_min_width(170.0);
            ui.set_max_width(220.0);
            for (icon, label, tip) in [
                (Icon::Roof, FOOTPRINT_TOOL, msg!("Roof by Footprint: click inside the walls to roof them, on the level above")),
                (
                    Icon::ExtrusionRoof,
                    EXTRUSION_TOOL,
                    msg!(
                        "Roof by Extrusion: click a line's start and end, then how far across it's swept; its profile rises from the line"
                    ),
                ),
                (Icon::RoofByFace, BY_FACE_TOOL, BY_FACE_TIP),
            ] {
                if menu_row(ui, icon, label, tip).clicked() {
                    picked = Some(label);
                }
            }
            // As Revit's: the roofs' kinds, a rule, then what hangs on a roof's eaves (Soffit, Fascia, Gutter).
            ui.separator();
            for (icon, label, tip) in [
                (Icon::Soffit, SOFFIT_TOOL, SOFFIT_TIP),
                (Icon::Fascia, FASCIA_TOOL, FASCIA_TIP),
                (Icon::Gutter, GUTTER_TOOL, GUTTER_TIP),
                (Icon::Downspout, DOWNSPOUT_TOOL, DOWNSPOUT_TIP),
            ] {
                if menu_row(ui, icon, label, tip).clicked() {
                    picked = Some(label);
                }
            }
        });
        match picked {
            Some(FOOTPRINT_TOOL) => self.set_tool(Tool::Roof),
            Some(EXTRUSION_TOOL) => self.set_tool(Tool::ExtrusionRoof(Vec::new())),
            Some(BY_FACE_TOOL) => self.by_mass("roof_by_face"),
            Some(FASCIA_TOOL) => self.set_tool(Tool::Fascia),
            Some(GUTTER_TOOL) => self.set_tool(Tool::Gutter),
            Some(SOFFIT_TOOL) => self.set_tool(Tool::Soffit),
            Some(DOWNSPOUT_TOOL) => self.set_tool(Tool::Downspout),
            _ => {}
        }
        on_name
    }

    fn massing_tab(&mut self, ui: &mut Ui) {
        let tip = msg!("Mass (MS): click the corners of the footprint; Enter, or the first corner again, finishes; Esc cancels");
        let shown = !self.graphics_now().resolved(&self.session.model).categories.get("mass").is_some_and(|o| o.hidden);
        panel(ui, msg!("Conceptual Mass"), |ui| {
            if big_button(ui, Icon::Mass, "Mass", structure::same_tool(&self.tool, &Tool::Mass(Vec::new())), tip).clicked() {
                self.set_tool(Tool::Mass(Vec::new()));
            }
            let tip = msg!("Show Mass (MH): hides the masses in this view, or shows them again");
            if big_button(ui, Icon::Visibility, "Show Mass", shown, tip).clicked() {
                self.show_mass();
            }
        });
        let selected = !self.selected_masses().is_empty();
        panel(ui, msg!("Model by Face"), |ui| {
            ui.add_enabled_ui(selected, |ui| {
                for (icon, label, tip, command) in [
                    (Icon::Floor, "Mass Floors", msg!("Mass Floors (MF): a floor at each level the selected masses cross"), "mass_floors"),
                    (
                        Icon::Wall,
                        "Wall by Face",
                        msg!("Wall by Face (WB): a wall on each edge of the selected masses' footprints"),
                        "wall_by_face",
                    ),
                    (Icon::Floor, "Floor by Face", msg!("Floor by Face (FB): a floor on the selected masses' top faces"), "floor_by_face"),
                    (Icon::RoofByFace, BY_FACE_TOOL, BY_FACE_TIP, "roof_by_face"),
                    (
                        Icon::Align,
                        "Update to Face",
                        msg!("Update to Face (UF): the walls, floors and roofs made by face from the selected masses follow them again"),
                        "update_by_face",
                    ),
                ] {
                    if big_button(ui, icon, label, false, tip).clicked() {
                        self.by_mass(command);
                    }
                }
            });
        });
    }

    /// Show Mass (MH): the masses in the view on screen, hidden if they show and shown if they're hidden.
    fn show_mass(&mut self) {
        match self.graphic_view() {
            Some(view) => {
                self.run("show_mass", json!({"view": view}));
            }
            None => {
                self.status = Status { text: t("This view has no graphics to override.").to_string(), error: true, folders: Vec::new() }
            }
        }
    }

    /// The masses selected.
    fn selected_masses(&self) -> Vec<Id> {
        self.selection.iter().copied().filter(|id| matches!(self.session.model.elements.get(id), Some(Element::Mass(_)))).collect()
    }

    /// A Model by Face button or shortcut: `command` for each mass selected.
    fn by_mass(&mut self, command: &str) {
        let masses = self.selected_masses();
        if masses.is_empty() {
            self.status = Status { text: t("Select a mass first.").into(), error: true, folders: Vec::new() };
        }
        for id in masses {
            self.run(command, json!({"mass": id}));
        }
    }

    fn architecture_tab(&mut self, ui: &mut Ui) {
        self.select_panel(ui);
        self.tools(
            ui,
            msg!("Build"),
            &[
                (Icon::Wall, "Wall", msg!("Wall (WA): each click builds a wall; Enter or Esc ends the chain"), Tool::Wall(Vec::new())),
                (
                    Icon::Wall,
                    CURTAIN_TOOL,
                    msg!("Curtain Wall: a wall divided by its type's pattern into panels and mullions"),
                    Tool::Wall(Vec::new()),
                ),
                (
                    Icon::WallSweep,
                    SWEEP_TOOL,
                    msg!("Wall: Sweep: in a 3D view, a section or an elevation, click a wall to run a profile along it at the cursor's height"),
                    Tool::WallSweep,
                ),
                (Icon::WallReveal, REVEAL_TOOL, REVEAL_TIP, Tool::WallReveal),
                (Icon::Door, "Door", msg!("Door (DR): click a wall"), Tool::Door),
                (Icon::Window, "Window", msg!("Window (WN): click a wall"), Tool::Window),
                (Icon::Column, "Column", msg!("Column (CL): click where it stands"), Tool::Column),
                (Icon::Component, "Component", msg!("Component (CM): a family's type, where you click; Space turns it"), Tool::Component),
                (Icon::Roof, "Roof", msg!("Roof by Footprint: click inside the walls to roof them, on the level above"), Tool::Roof),
                (
                    Icon::ExtrusionRoof,
                    msg!("Roof by Extrusion"),
                    msg!(
                        "Roof by Extrusion: click a line's start and end, then how far across it's swept; its profile rises from the line"
                    ),
                    Tool::ExtrusionRoof(Vec::new()),
                ),
                (Icon::Soffit, SOFFIT_TOOL, SOFFIT_TIP, Tool::Soffit),
                (Icon::Fascia, FASCIA_TOOL, FASCIA_TIP, Tool::Fascia),
                (Icon::Gutter, GUTTER_TOOL, GUTTER_TIP, Tool::Gutter),
                (Icon::Downspout, DOWNSPOUT_TOOL, DOWNSPOUT_TIP, Tool::Downspout),
                (Icon::Floor, "Floor", msg!("Floor: click inside the walls to floor them"), Tool::Floor),
                (Icon::Ceiling, "Ceiling", msg!("Ceiling: click inside a room for a ceiling out to its walls"), Tool::Ceiling),
            ],
        );
        let circulation: Tools = &[
            (
                Icon::Stair,
                "Stair",
                msg!("Stair: click where the stair starts, then where each flight or landing ends"),
                Tool::Stair(Vec::new()),
            ),
            (Icon::Ramp, "Ramp", msg!("Ramp: click where it starts, then where its run ends; a landing turns it"), Tool::Ramp(Vec::new())),
            (
                Icon::Railing,
                "Railing",
                msg!("Railing: click a stair or a ramp for one down each side, or click a path and press Enter"),
                Tool::Railing(Vec::new()),
            ),
        ];
        panel(ui, msg!("Circulation"), |ui| {
            for (icon, label, tip, tool) in circulation {
                self.model_tool(ui, *icon, label, tip, tool);
            }
            // In the panel's list and the palette only, as the tools the ribbon has no width for: it is pressed once in a while.
            let tip = msg!(
                "Number Stairs: give every stair of the project its number (Stair 1, Stair 2, …), from the lowest level up. A stair that has a number keeps it."
            );
            if ribbon::listing() && big_button(ui, Icon::StairNumber, msg!("Number Stairs"), false, tip).clicked() {
                self.number_stairs();
            }
        });
        // The area tools came after the tab was laid out: a window too narrow for them hands them over to the panel's list
        // before any other panel gives a tool up, so Room, Room Separator and the panels after them stay where they were.
        // On an area plan its own two tools are the next step, so they come first and are the ones kept.
        let on_area_plan = self.area_set().is_some();
        ribbon::yielding_past(ui, msg!("Room & Area"), 2, |ui| {
            if on_area_plan {
                self.area_tool_buttons(ui);
                self.area_plan_button(ui);
            }
            let tip = msg!("Room (RM): click inside walls");
            if big_button(ui, Icon::Room, "Room", self.tool == Tool::Room, tip).clicked() {
                self.set_tool(Tool::Room);
            }
            let tip = msg!("Room Separator: lines that bound rooms as walls do, to split an open space; click from point to point");
            if big_button(ui, Icon::RoomSeparator, msg!("Room Separator"), matches!(self.tool, Tool::RoomSeparator(_)), tip).clicked() {
                self.set_tool(Tool::RoomSeparator(None));
            }
            if !on_area_plan {
                self.area_plan_button(ui);
                self.area_tool_buttons(ui);
            }
        });
        self.tools(
            ui,
            msg!("Opening"),
            &[
                (
                    Icon::Shaft,
                    msg!("Shaft"),
                    msg!("Shaft Opening: click two opposite corners; it cuts the floors, ceilings and roofs it passes through"),
                    Tool::Shaft(None),
                ),
                (Icon::Dormer, "Dormer", dormercut::DORMER_TIP, Tool::Dormer),
                (Icon::DormerCut, dormercut::CUT_TOOL, dormercut::CUT_TIP, Tool::DormerCut),
            ],
        );
        // Datum, and the Work Plane's Set and Ref Plane beside its levels and grids, as Revit's Work Plane panel has them.
        let datum: Tools = &[
            (Icon::Level, "Level", msg!("Level (LL): a new level at an elevation"), Tool::Level),
            (Icon::Grid, "Grid", msg!("Grid (GR): click its two ends"), Tool::Grid(None)),
        ];
        panel(ui, msg!("Datum"), |ui| {
            for (icon, label, tip, tool) in datum {
                let active = structure::same_tool(&self.tool, tool);
                if big_button(ui, *icon, label, active, tip).clicked() {
                    self.set_tool(tool.clone());
                }
            }
            self.work_plane_set(ui);
            let plane = Tool::ReferencePlane(None);
            let tip = msg!("Reference Plane (RP): click its two ends; work plane-based components are placed on it and move with it");
            if big_button(ui, Icon::RefPlane, msg!("Ref Plane"), structure::same_tool(&self.tool, &plane), tip).clicked() {
                self.set_tool(plane);
            }
        });
    }

    /// Annotate > Dimension, as Revit's: Aligned and Linear big, the others small beside them, in two rows.
    fn dimension_panel(&mut self, ui: &mut Ui) {
        let big: [(Icon, &str, &str, Tool); 2] = [
            (
                Icon::Dimension,
                msg!("Aligned"),
                msg!(
                    "Aligned Dimension (DI): pick parallel wall faces, wall ends, doors, windows or grids, or endpoints, then click \
                     where the dimension line goes"
                ),
                Tool::Dimension(DimMode::Aligned, Vec::new()),
            ),
            (
                Icon::Linear,
                msg!("Linear"),
                msg!(
                    "Linear Dimension: pick endpoints (wall ends and corners, line ends, grid ends), then click where it goes: \
                     horizontal or vertical as the cursor lies"
                ),
                Tool::Dimension(DimMode::Auto, Vec::new()),
            ),
        ];
        let small: [(Icon, &str, &str, Tool); 7] = [
            (
                Icon::Angular,
                msg!("Angular"),
                msg!("Angular Dimension: pick two lines that meet, then click where the arc goes"),
                Tool::Angular(Vec::new()),
            ),
            (
                Icon::Radial,
                msg!("Radial"),
                msg!("Radial Dimension: pick a round column, a curved wall, a circle or an arc, then click where the radius goes"),
                Tool::Round(DimKind::Radial, Vec::new()),
            ),
            (
                Icon::Diameter,
                msg!("Diameter"),
                msg!("Diameter Dimension: pick a round column, a curved wall, a circle or an arc, then click where it goes"),
                Tool::Round(DimKind::Diameter, Vec::new()),
            ),
            (
                Icon::ArcLength,
                msg!("Arc Length"),
                msg!("Arc Length Dimension: pick a curved wall or an arc, then click where the dimension's arc goes"),
                Tool::Round(DimKind::ArcLength, Vec::new()),
            ),
            (
                Icon::Spot,
                "Spot Elevation",
                msg!("Spot Elevation (EL): click a floor, a roof or a stair; in a section, a point"),
                Tool::Spot,
            ),
            (
                Icon::SpotSlope,
                msg!("Spot Slope"),
                msg!("Spot Slope: click a floor or a roof in a plan; an arrow points downhill with how steeply its top falls"),
                Tool::SpotSlope,
            ),
            (
                Icon::SpotCoordinate,
                "Spot Coordinate",
                msg!(
                    "Spot Coordinate (PC): click a point in a plan, then where its leader ends; it reads north, east and the elevation as its type says"
                ),
                Tool::SpotCoordinate(None),
            ),
        ];
        panel(ui, "Dimension", |ui| {
            for (icon, label, tip, tool) in &big {
                if big_button(ui, *icon, label, structure::same_tool(&self.tool, tool), tip).clicked() {
                    self.set_tool(tool.clone());
                }
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for row in small.chunks(4) {
                    clipboard::row(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 1.0;
                        for (icon, label, tip, tool) in row {
                            // A spot reads the model's floor, roof or point: it stands in a plan.
                            let plan_only = matches!(tool, Tool::Spot | Tool::SpotSlope | Tool::SpotCoordinate(_));
                            let enabled = !plan_only || self.plan_key().is_some();
                            let hit = ui
                                .add_enabled_ui(enabled, |ui| small_button(ui, *icon, label, structure::same_tool(&self.tool, tool), tip))
                                .inner
                                .clicked();
                            if hit {
                                self.set_tool(tool.clone());
                            }
                        }
                    });
                }
            });
        });
    }

    fn annotate_tab(&mut self, ui: &mut Ui) {
        self.select_panel(ui);
        self.dimension_panel(ui);
        self.detail_panel(ui);
        self.region_panel(ui);
        let tools: Tools = &[
            (Icon::Text, "Text", msg!("Text (TX): type the note in the Options Bar, then click where it goes"), Tool::Text),
            (Icon::Schedule, "TextTable", msg!("TextTable: click a sheet, then edit its Markdown table"), Tool::Table),
            (Icon::Legend, "Legend", msg!("Legend: click a sheet to list a category's types with a sample beside each"), Tool::Legend),
            (
                Icon::GraphicLegend,
                "Type Elevation",
                msg!(
                    "Type Elevation: click in a drafting view to draw the front of the door or window type in the Options Bar, for a sheet of door or window types"
                ),
                Tool::GraphicLegend,
            ),
            (Icon::Text, "Note Block", msg!("Note Block: click a sheet to write a numbered list of notes"), Tool::NoteBlock),
        ];
        panel(ui, "Text", |ui| {
            for (icon, label, tip, tool) in tools {
                self.model_tool(ui, *icon, label, tip, tool);
            }
            stacked(ui, |ui| {
                let tip = msg!("Find/Replace: find words in the project's notes, dimensions, tables, rooms and sheets, and replace them");
                if stacked_button(ui, Icon::Search, msg!("Find/Replace"), self.find_replace.is_some(), tip).clicked() {
                    self.open_find_replace();
                }
                let tip = msg!("Spelling: check the words typed in the project against the dictionary, and change them");
                if stacked_button(ui, Icon::Spelling, msg!("Spelling"), self.spelling.is_some(), tip).clicked() {
                    self.open_spelling();
                }
            });
        });
        self.tools(
            ui,
            "Measure",
            &[(
                Icon::Measure,
                "Measure",
                msg!("Measure (ME): click two points; their length and angle read beside the ruler between them. In the 3D view, any two points of the model, whatever the work plane"),
                Tool::Measure(None),
            )],
        );
        // A tag reads a model element, which a drafting view doesn't show.
        ui.add_enabled_ui(!self.in_drafting(), |ui| {
            panel(ui, "Tag", |ui| self.tag_tools(ui));
        });
        // Revit's Symbol panel is the tab's last, so it gives way before Tag when the ribbon is narrow.
        panel(ui, "Symbols", |ui| {
            let here = matches!(self.sheet, Sheet::Plan(_) | Sheet::Ceiling(_) | Sheet::Section(_) | Sheet::Drafting(_) | Sheet::Paper(_));
            let tip = msg!("Annotation Symbol: an annotation family's type, the one in the Type Selector, where you click; Space turns it");
            let placing = self.tool == Tool::Component && self.placing_annotation().is_some();
            let button = |ui: &mut Ui| big_button(ui, Icon::Component, "Annotation Symbol", placing, tip).clicked();
            if ui.add_enabled_ui(here, button).inner {
                self.annotation_symbol_tool();
            }
            let tip = msg!("North Arrow: click in a plan to place an arrow pointing to true north");
            let button = |ui: &mut Ui| big_button(ui, Icon::NorthArrow, msg!("North Arrow"), self.tool == Tool::NorthArrow, tip).clicked();
            if ui.add_enabled_ui(self.plan_key().is_some(), button).inner {
                self.set_tool(Tool::NorthArrow);
            }
        });
    }

    /// The Tag panel: what tags most, each a button; the tags of one kind of thing under More Tags; and what tidies the tags a
    /// view has under Tag Layout. Where the tools are rows (the panel's list, the Tools palette) or boxes to tick (Edit Tools)
    /// there is no need of a drop-down: each stands by itself.
    fn tag_tools(&mut self, ui: &mut Ui) {
        let tip = msg!("Tag by Category (TG): click an element to tag it with its type, a door's or window's mark, or the field in Label");
        if big_button(ui, Icon::Tag, "Tag by Category", self.tool == Tool::Tag, tip).clicked() {
            self.set_tool(Tool::Tag);
        }
        if big_button(ui, Icon::TagAll, "Tag All", false, "Tag what has no tag in this view: doors, windows and the kinds you tick")
            .clicked()
        {
            self.tag_all();
        }
        let tip = msg!(
            "Keynote: click a layer or an element to number it from the project's keynotes, or pick a note in the Options Bar and click the place it is about"
        );
        if big_button(ui, Icon::Keynote, "Keynote", self.tool == Tool::Keynote, tip).clicked() {
            self.set_tool(Tool::Keynote);
        }
        self.number_button(ui);
        let more = [
            (
                Icon::MaterialTag,
                "Material Tag",
                msg!("Material Tag: click a layer of a cut wall, floor, ceiling or roof, or a face in an elevation, to name its material"),
                self.tool == Tool::MaterialTag,
            ),
            (
                Icon::Tag,
                "Framing Tag",
                msg!("Framing Tag: click a member of a framed floor, roof or wall to tag it with its size"),
                self.tool == Tool::FramingTag,
            ),
            (
                Icon::Tag,
                "Framing Callout",
                msg!(
                    "Framing Callout: click a framed floor, roof or wall, then the line's end; it reads the members it crosses, as 2x10 JOISTS @ 16\" O.C. Click the same spot twice to lay it across the field"
                ),
                matches!(self.tool, Tool::FramingCallout(_)),
            ),
        ];
        let tip = msg!("More Tags: tag a layer's material or a framing member, or call out the members a line crosses");
        match drop_down(ui, Icon::MaterialTag, msg!("More Tags"), tip, &more) {
            Some("Material Tag") => self.set_tool(Tool::MaterialTag),
            Some("Framing Tag") => self.set_tool(Tool::FramingTag),
            Some("Framing Callout") => self.set_tool(Tool::FramingCallout(None)),
            _ => {}
        }
        let layout = [
            (
                Icon::ArrangeTags,
                "Arrange Tags",
                msg!(
                    "Move the tags that lie on something to the nearest clear spot: those selected, or all in this view but the ones you placed yourself"
                ),
                false,
            ),
            (
                Icon::CheckTags,
                "Check Tags",
                msg!("List the tags that overlap, say nothing or are cut off in this view, or from another view, on every sheet"),
                self.tag_check.is_some(),
            ),
        ];
        let tip = msg!("Tag Layout: move tags clear of what they cover, or list the ones that overlap, say nothing or are cut off");
        match drop_down(ui, Icon::ArrangeTags, msg!("Tag Layout"), tip, &layout) {
            Some("Arrange Tags") => self.arrange_tags(),
            Some("Check Tags") => self.open_tag_check(),
            _ => {}
        }
    }

    /// Drafting View: a drawing of the project's own, opened.
    pub(crate) fn new_drafting_view(&mut self) {
        if let Some(made) = self.run("drafting_view", json!({}))
            && let Some(id) = made["id"].as_u64()
        {
            let name = made["name"].as_str().unwrap_or_default().to_string();
            self.open_sheet(Sheet::Drafting(id));
            self.status = Status {
                text: tf("Drafting View `{}` made: draw in it, and place it on a sheet", &[&name]),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// A Callout of the fragment from `a` to `b` on `parent`: its view, and the boundary and mark on the parent.
    pub(crate) fn make_callout(&mut self, parent: Id, a: P2, b: P2) -> bool {
        let (lo, hi) = (P2(a.0.min(b.0), a.1.min(b.1)), P2(a.0.max(b.0), a.1.max(b.1)));
        // A reference callout: a mark that opens a drafting view, with no fragment drawn for it.
        if self.drawing.detail_reference {
            let target = self.drawing.detail_target.trim().to_string();
            if target.is_empty() {
                self.status = Status { text: t("Pick the drafting view the callout refers to").into(), error: true, folders: Vec::new() };
                return false;
            }
            let mut p = json!({"parent": parent, "region": [[lo.0, lo.1], [hi.0, hi.1]], "drafting": target});
            if !self.drawing.detail_number.trim().is_empty() {
                p["number"] = json!(self.drawing.detail_number.trim());
            }
            return match self.run("detail_view", p) {
                Some(made) => {
                    let name = made["target_name"].as_str().unwrap_or_default().to_string();
                    self.status = Status {
                        text: tf("Callout made: its mark opens `{}`; open it by double-clicking the mark", &[&name]),
                        error: false,
                        folders: Vec::new(),
                    };
                    true
                }
                None => false,
            };
        }
        let Some(scale) = self.drawing.detail_scale.trim().parse::<f64>().ok().filter(|n| (1.0..=50.0).contains(n)) else {
            self.status = Status {
                text: tf("callout: `{}` is not a scale from 1 to 50", &[self.drawing.detail_scale.trim()]),
                error: true,
                folders: Vec::new(),
            };
            return false;
        };
        let mut p = json!({"parent": parent, "region": [[lo.0, lo.1], [hi.0, hi.1]], "scale": scale});
        if !self.drawing.detail_name.trim().is_empty() {
            p["name"] = json!(self.drawing.detail_name.trim());
        }
        if !self.drawing.detail_number.trim().is_empty() {
            p["number"] = json!(self.drawing.detail_number.trim());
        }
        match self.run("detail_view", p) {
            Some(made) => {
                let name = made["name"].as_str().unwrap_or_default().to_string();
                self.status = Status {
                    text: tf("Callout `{}` made: open it from the Project Browser, or double-click its mark", &[&name]),
                    error: false,
                    folders: Vec::new(),
                };
                true
            }
            None => false,
        }
    }

    /// Duplicate View (DP): a new plan view of the plan on screen (`mode` as the command says), opened as the kind of plan it
    /// was made from.
    pub(crate) fn duplicate_plan(&mut self, mode: &'static str) {
        if matches!(self.sheet, Sheet::Schedule(_) | Sheet::Table(_)) {
            return self.duplicate_schedule(self.sheet);
        }
        match self.plan_key() {
            Some(key) => self.duplicate_view_of(key, mode),
            None if self.sheet == Sheet::View3D => self.duplicate_3d(self.active_3d(), mode),
            None => self.status = Status { text: t("Duplicate View: open a plan first").into(), error: true, folders: Vec::new() },
        }
    }

    /// A duplicate of a 3D view (none for the default `{3D}` before anything has made it), opened in the 3D tab. The view on
    /// screen is copied as it is looked at now, so the copy keeps the angle and zoom the hand left it at, which the
    /// default view itself never stores.
    pub(crate) fn duplicate_3d(&mut self, view: Option<Id>, mode: &'static str) {
        self.duplicate_taking(view, json!({"mode": mode}));
    }

    /// A duplicate of `view` (none for the default `{3D}`), with what else `p` asks of the command, opened.
    pub(crate) fn duplicate_taking(&mut self, view: Option<Id>, mut p: Value) {
        if let Some(key) = view
            && !matches!(self.session.model.elements.get(key), Some(Element::View3D(_)))
        {
            p["view"] = json!(key);
            return self.duplicate_opened(p);
        }
        p["view"] = view.map_or(json!("{3D}"), |id| json!(id));
        if self.sheet == Sheet::View3D
            && self.active_3d() == view
            && let Some(cam) = self.orbit.camera
        {
            if let Some(eye) = cam.eye() {
                p["seen"] = json!({"eye": eye, "target": cam.target});
            } else if cam.scale.is_finite() && cam.scale > 0.0 {
                let height = f64::from(cam.height.max(1)) / cam.scale;
                p["seen"] = json!({"azimuth": cam.azimuth, "elevation": cam.elevation, "target": cam.target, "height": height});
            }
        }
        if let Some(id) = self.run("duplicate_view", p).and_then(|r| r["id"].as_u64()) {
            self.open_3d(Some(id));
        }
    }

    /// A duplicate of the schedule on page `of`, opened: the same fields, filters, sorting and look.
    pub(crate) fn duplicate_schedule(&mut self, of: Sheet) {
        let view = match of {
            Sheet::Table(id) => json!(id),
            Sheet::Schedule(cat) => match schedule::standard(&self.session.model, cat) {
                (Some(id), _) => json!(id),
                // One every project has, unchanged so far, goes by its name.
                (None, _) => json!(SCHEDULES.iter().find(|(c, _)| *c == cat).map(|(_, name)| *name)),
            },
            _ => return,
        };
        if let Some(id) = self.run("duplicate_view", json!({"view": view})).and_then(|r| r["id"].as_u64()) {
            self.open_sheet(Sheet::Table(id));
        }
    }

    /// A duplicate of view `key`: sections open as sections, elevations keep their type, plans the kind of plan (floor or
    /// ceiling) on screen.
    pub(crate) fn duplicate_view_of(&mut self, key: Id, mode: &'static str) {
        self.duplicate_taking(Some(key), json!({"mode": mode}));
    }

    /// `duplicate_view` with `p`, of a view that isn't a 3D one, and the copy opened.
    fn duplicate_opened(&mut self, p: Value) {
        if let Some(id) = self.run("duplicate_view", p).and_then(|r| r["id"].as_u64()) {
            self.open_sheet(if matches!(self.session.model.elements.get(id), Some(Element::DraftingView(_))) {
                Sheet::Drafting(id)
            } else if matches!(self.session.model.elements.get(id), Some(Element::Section(_) | Element::Elevation(_))) {
                Sheet::Section(id)
            } else if matches!(self.sheet, Sheet::Ceiling(_)) {
                Sheet::Ceiling(id)
            } else {
                Sheet::Plan(id)
            });
        }
    }

    fn view_tab(&mut self, ui: &mut Ui) {
        panel(ui, "Graphics", |ui| {
            let tip = msg!("Visibility/Graphics (VV): what this view hides, and how it draws the rest, by category, filter and element");
            let on = self.graphic_view().is_some();
            if ui
                .add_enabled_ui(on, |ui| big_button(ui, Icon::Visibility, "Visibility/Graphics", self.vg_dialog.is_some(), tip))
                .inner
                .clicked()
            {
                self.open_graphics(0);
            }
            let tip = msg!("Filters (FT): rules that pick out elements for a view to hide or draw another way");
            if big_button(ui, Icon::Filter, "Filters", self.filters_dialog.is_some(), tip).clicked() {
                self.filters_dialog = Some(graphics::FiltersDialog::default());
            }
            let tip = msg!("View Templates (VT): a view's settings under a name, for other views to follow");
            if big_button(ui, Icon::Template, "View Templates", self.templates_dialog.is_some(), tip).clicked() {
                self.open_templates();
            }
            // One over the other, which leaves Annotation Crop its room.
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if small_button(ui, Icon::ThinLines, "Thin Lines", self.thin, "Thin Lines (TL): every line one pixel wide").clicked() {
                    self.thin = !self.thin;
                }
                let dark = style::dark();
                let tip = msg!("Choose a theme, including a dark interface with a light canvas");
                let r = small_button(ui, Icon::Theme, "Dark Mode", dark, tip);
                let at = r.rect.right_top() + vec2(-8.0, 9.0);
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![at + vec2(-3.0, -2.0), at + vec2(3.0, -2.0), at + vec2(0.0, 2.0)],
                    pal().icon,
                    Stroke::NONE,
                ));
                ribbon::choices(ui, &r, false, |ui| self.theme_choices(ui, true));
            });
            // A plan's or a section's crop region: on to what it shows, or off.
            let view = match self.sheet {
                Sheet::Plan(id) | Sheet::Section(id) => Some(id),
                _ => None,
            };
            let cropped = view.is_some_and(|id| match self.session.model.elements.get(id) {
                Some(Element::Level(_) | Element::PlanView(_)) => self.session.model.crop_of(id).is_some(),
                Some(Element::Section(v) | Element::Elevation(v)) => v.crop.is_some(),
                _ => false,
            });
            let tip = msg!("Crop View: show only the crop region; drag its edges by their grips");
            if ui.add_enabled_ui(view.is_some(), |ui| big_button(ui, Icon::Crop, "Crop View", cropped, tip)).inner.clicked()
                && let Some(id) = view
            {
                self.run("crop", if cropped { json!({"view": id, "region": null}) } else { json!({"view": id}) });
            }
            // Its annotation's own, a cropped view's (a callout always is).
            let noted = view
                .filter(|id| bimcraft_core::annotation_crop::region(&self.session.model, *id).is_some())
                .and_then(|id| Some((id, bimcraft_core::annotation_crop::of(&self.session.model, id)?)));
            let on = noted.is_some_and(|(_, a)| a.on);
            let button = |ui: &mut Ui| small_button(ui, Icon::AnnotationCrop, "Annotation Crop", on, ANNOTATION_CROP_TIP);
            // At the top of the row, beside Crop View, which it belongs to.
            let r = ui.vertical(|ui| ui.add_enabled_ui(noted.is_some(), button).inner).inner;
            if r.on_disabled_hover_text(t(
                "Annotation Crop: crop the view first (Crop View); it says which notes show round the crop region",
            ))
            .clicked()
                && let Some((id, _)) = noted
            {
                self.run("annotation_crop", json!({"view": id, "on": !on}));
            }
        });
        panel(ui, "Create", |ui| {
            if big_button(ui, Icon::View3D, "3D View", self.sheet == Sheet::View3D, "Open the default 3D view").clicked() {
                self.open_3d(None);
            }
            let in_3d = self.plan_key().is_none() && self.sheet == Sheet::View3D;
            let tip = if in_3d {
                msg!(
                    "Duplicate View (DP): a new 3D view as this one is looked at now, with its section box and graphics; with detailing, it starts with this view's dimensions"
                )
            } else {
                msg!(
                    "Duplicate View (DP): a new plan of this level with its own annotation; with detailing, it starts with this plan's; as a dependent, it follows this plan's range and graphics"
                )
            };
            // A schedule has no annotation to take along, and none that depend on it; a 3D view has no dependents.
            let table = matches!(self.sheet, Sheet::Schedule(_) | Sheet::Table(_));
            let on = table || in_3d || self.plan_key().is_some();
            let r = ui.add_enabled_ui(on, |ui| big_button(ui, Icon::Copy, "Duplicate View", false, tip)).inner;
            ribbon::choices(ui, &r, false, |ui| {
                let modes =
                    [("Duplicate", "duplicate"), ("Duplicate with Detailing", "detailing"), ("Duplicate as Dependent", "dependent")];
                for (label, mode) in modes.into_iter().take(if in_3d { 2 } else { 3 }) {
                    if ui.add_enabled(!table || mode == "duplicate", egui::Button::new(t(label))).clicked() {
                        self.duplicate_plan(mode);
                    }
                }
                if ui.add_enabled(!table, egui::Button::new(t(msg!("Advanced Duplicate…")))).clicked() {
                    self.ask_duplicate(self.plan_key().or_else(|| self.active_3d()));
                }
            });
            let tip = msg!(
                "Callout: click two opposite corners of a fragment on a plan, a section or an elevation; a larger view of it is made at the Options Bar's scale, and its callout and boundary stay on this view"
            );
            let can_callout = match self.sheet {
                Sheet::Plan(id) | Sheet::Section(id) => !matches!(self.session.model.elements.get(id), Some(Element::DetailView(_))),
                _ => false,
            };
            if ui
                .add_enabled_ui(can_callout, |ui| {
                    big_button(ui, Icon::DetailView, "Callout", matches!(self.tool, Tool::DetailView(_)), tip)
                })
                .inner
                .clicked()
            {
                self.set_tool(Tool::DetailView(None));
            }
            let tip = msg!(
                "Drafting View: a drawing of the project's own, in its own 2D coordinates, showing no model; draw in it, place it on a sheet, and replace it with a callout once the model has the detail"
            );
            if big_button(ui, Icon::DraftingView, "Drafting View", false, tip).clicked() {
                self.new_drafting_view();
            }
            let tip = msg!("Section (CR): click its start, then its end; it looks to the left of the line");
            if big_button(ui, Icon::Section, "Section", matches!(self.tool, Tool::Section(_)), tip).clicked() {
                self.set_tool(Tool::Section(None));
            }
            let tip = msg!("Elevation: click a wall, a line or a slab's edge to look at, the project's or a link's");
            if big_button(ui, Icon::Elevation, "Elevation", self.tool == Tool::Elevation, tip).clicked() {
                self.set_tool(Tool::Elevation);
            }
            let tip = msg!("Camera: click where its eye stands, then what it looks at: a 3D view in perspective from there");
            if big_button(ui, Icon::Camera, "Camera", matches!(self.tool, Tool::Camera(_)), tip).clicked() {
                self.set_tool(Tool::Camera(None));
            }
            let tip = msg!(
                "Scope Box: click two opposite corners in a plan; put grids, levels and views on it in Properties, and they follow it"
            );
            let in_plan = self.plan_key().is_some();
            if ui
                .add_enabled_ui(in_plan, |ui| big_button(ui, Icon::ScopeBox, "Scope Box", matches!(self.tool, Tool::ScopeBox(_)), tip))
                .inner
                .clicked()
            {
                self.set_tool(Tool::ScopeBox(None));
            }
            let r = big_button(ui, Icon::Schedule, "Schedules", false, "Make a schedule, or open one");
            ribbon::choices(ui, &r, false, |ui| {
                if ui.button(t("Schedule/Quantities…")).clicked() {
                    self.new_schedule = Some(properties::NewSchedule::new(&self.session.model));
                }
                if ui.button(t("Graphic Schedule")).clicked() {
                    self.new_graphic_schedule();
                }
                if ui.button(t("Material Takeoff…")).clicked() {
                    self.new_takeoff = Some(takeoff::NewTakeoff::new(&self.session.model));
                }
                if ui.button(t("Graphical Column Schedule")).clicked() {
                    self.make_column_schedule();
                }
                // Once made it is one of the schedules listed below, by the same name.
                if let Some((title, set)) = self.area_summary_to_make()
                    && ui.button(title).on_hover_text(t("A schedule of the areas with their totals")).clicked()
                {
                    self.make_area_summary(&set);
                }
                ui.separator();
                for (cat, name) in SCHEDULES {
                    if ui.button(t(name)).clicked() {
                        self.open_sheet(Sheet::Schedule(cat));
                    }
                }
                let made: Vec<(Id, String)> = self
                    .schedules()
                    .into_iter()
                    .chain(self.graphic_schedules())
                    .chain(self.panel_schedules())
                    .chain(self.column_schedules())
                    .map(|(id, n)| (id, n.to_string()))
                    .collect();
                for (id, name) in made {
                    if ui.button(name).clicked() {
                        self.open_sheet(Sheet::Table(id));
                    }
                }
            });
        });
        panel(ui, msg!("Sheet Composition"), |ui| {
            let open = self.select_title_block.as_ref().map(|d| d.sheet.is_some());
            if big_button(ui, Icon::Sheet, "Sheet", open == Some(false), "A new sheet, with the title block you pick").clicked() {
                self.open_select_title_block(None);
            }
            let sheet = match self.sheet {
                Sheet::Paper(id) => Some(id),
                _ => None,
            };
            let tip = msg!("Title Block (TB): put a title block family on this sheet, in place of the one it has, or none");
            let r = ui.add_enabled_ui(sheet.is_some(), |ui| big_button(ui, Icon::Sheet, "Title Block", open == Some(true), tip)).inner;
            if r.clicked() {
                self.title_block_tool();
            }
            let tip = msg!("Put a view on this sheet: one not on a sheet yet, or any schedule");
            let r = ui.add_enabled_ui(sheet.is_some(), |ui| big_button(ui, Icon::PlaceView, "Place View", false, tip)).inner;
            if let Some(sheet) = sheet {
                let views = self.unplaced_views(sheet);
                ribbon::choices(ui, &r, false, |ui| {
                    if views.is_empty() {
                        ui.label(t("Every view is on a sheet."));
                    }
                    for (view, label) in views {
                        if ui.button(&label).clicked() {
                            let mut p = json!({"sheet": sheet, "view": view});
                            // The 3D view as it's turned on screen.
                            if let (Some("{3D}"), Some(c)) = (p["view"].as_str(), self.orbit.camera) {
                                (p["azimuth"], p["elevation"]) = (json!(c.azimuth), json!(c.elevation));
                            }
                            self.place_view(sheet, &label, p);
                        }
                    }
                });
            }
            let tip = msg!("Revisions: the list of what was issued, each with its number, date and description, and its clouds");
            if big_button(ui, Icon::RevisionCloud, "Revisions", self.revisions.is_some(), tip).clicked() {
                self.open_revisions();
            }
        });
        panel(ui, "Windows", |ui| {
            if big_button(ui, Icon::CloseInactive, "Close Inactive", false, "Close every view but this one").clicked() {
                let active = self.tab_sheet();
                self.views.retain(|v| *v == active);
                self.floating.retain(|f| f.sheet == active);
                let active_owner = self.project_seq;
                let views = self.views.clone();
                self.tabs.retain(|t| match t.owner {
                    projects::TabOwner::Project(id) if id == active_owner => t.sheet == active,
                    projects::TabOwner::Family(_) => views.contains(&t.sheet),
                    _ => true,
                });
                self.arrange = dock::Arrange::Tabs;
            }
            let tiled = self.arrange == dock::Arrange::Tile;
            let tip = msg!("Tile Views: every open view in an equal cell, four of them in the four corners");
            let tile = ui.add_enabled_ui(self.project_views() >= 2, |ui| big_button(ui, Icon::Tile, "Tile Views", tiled, tip));
            if tile.inner.clicked() {
                self.tile_views();
            }
            let float_or_split = !self.floating.is_empty() || self.arrange != dock::Arrange::Tabs;
            let tip = msg!("Dock All Views: every floating view back onto the tab bar, in one view under the tabs");
            let dock = ui.add_enabled_ui(float_or_split, |ui| big_button(ui, Icon::DockAll, "Dock All Views", false, tip));
            if dock.inner.clicked() {
                self.dock_all_views();
            }
            let tip = msg!("Show or hide the palettes, and pick the interface's language");
            let r = big_button(ui, Icon::Interface, "User Interface", false, tip);
            ribbon::choices(ui, &r, false, |ui| {
                for p in dock::Palette::switchable() {
                    let mut on = self.docking.shown(p);
                    if ui.checkbox(&mut on, p.title()).changed() {
                        self.show_palette(p, on);
                    }
                }
                ui.separator();
                ui.label(RichText::new(t("Language")).color(pal().muted));
                for l in Lang::ALL {
                    if ui.selectable_label(self.lang == l, l.label()).clicked() {
                        self.set_lang(ui.ctx(), l);
                    }
                }
            });
            // Last, so a narrow window hands it to the panel's list before User Interface (File > Export has it too).
            if big_button(ui, Icon::Sheet, "Publisher", self.publisher.is_some(), "Open publishing sets and export their print sets")
                .clicked()
            {
                self.open_publisher();
            }
        });
    }

    /// Manage: the project's settings, as Revit's tab has them.
    /// Insert: what comes into the project from other files, as Revit's tab. Link: other projects, and laser scans.
    fn insert_tab(&mut self, ui: &mut Ui) {
        panel(ui, msg!("Family"), |ui| {
            let tip = msg!(
                "Insert Family: the library that comes with BIMCraft, doors, windows, furniture, columns, beams and more, looked through as pictures, and the family picked loaded and placed"
            );
            if big_button(ui, Icon::InsertFamily, "Insert Family", self.family_browser_open(), tip).clicked() {
                self.open_family_browser();
            }
        });
        panel(ui, msg!("Link"), |ui| {
            let tip = msg!(
                "Link Model (LK): another project, a BIMCraft file or an IFC, shown in this one as a reference that can't be edited: halftone in the plans, the sections and the 3D view, and snapped to"
            );
            if big_button(ui, Icon::Link, "Link Model", false, tip).clicked() {
                self.link_dialog = true;
            }
            let tip = msg!(
                "Point Cloud: laser scans (PTS, XYZ, PLY, LAS, LAZ or E57) brought into the project, one file or a survey's stations as one scan, drawn in the 3D view, plans and sections and snapped to"
            );
            if big_button(ui, Icon::PointCloud, "Point Cloud", self.cloud_box.is_some(), tip).clicked() {
                self.cloud_dialog = true;
            }
            let tip = msg!(
                "Link CAD: a DWG or DXF drawing shown in the plans of a level, read again from its file on Reload and when the project opens"
            );
            if big_button(ui, Icon::LinkCad, "Link CAD", self.cad_box.as_ref().is_some_and(|b| b.linked()), tip).clicked() {
                self.cad_dialog = Some(true);
            }
            let tip = msg!(
                "Manage Links: every linked model, IFC, CAD drawing, point cloud and 3D model, its path and status and how many instances place it; Reload, Reload From and Unload"
            );
            if big_button(ui, Icon::Link, "Manage Links", self.manage_links.is_some(), tip).clicked() {
                self.open_manage_links();
            }
        });
        panel(ui, msg!("Import"), |ui| {
            let tip = msg!(
                "Import CAD: a DWG or DXF drawing brought into the project, drawn under the model in the plans of a level, its layers, colours and linetypes kept, and snapped to"
            );
            if big_button(ui, Icon::ImportCad, "Import CAD", self.cad_box.as_ref().is_some_and(|b| !b.linked()), tip).clicked() {
                self.cad_dialog = Some(false);
            }
            let tip = msg!(
                "Import 3D Model: an OBJ or glTF file's objects brought into the project as Generic Model families, each placed where the file has it on this plan's level, with its materials' colours"
            );
            if big_button(ui, Icon::ImportMesh, "Import 3D Model", false, tip).clicked() {
                self.import_mesh_dialog(ui.ctx());
            }
            let tip = msg!(
                "Import IFC: an IFC file's elements brought into this project as its own, to be edited, on its levels where they have the same name; Link Model shows one without bringing it in"
            );
            if big_button(ui, Icon::ImportIfc, "Import IFC", self.opening_busy(), tip).clicked() {
                self.import_ifc_dialog(ui.ctx());
            }
            let tip = msg!(
                "Image: a PNG, JPEG or WebP picture placed under the model in the plans of this plan's level, moved and sized as an element"
            );
            let r = big_button(ui, Icon::Image, "Image", false, tip);
            ribbon::choices(ui, &r, false, |ui| {
                if ui.button(t("Import Image…")).clicked() {
                    self.image_dialog(ui.ctx(), false, false);
                }
                if ui.button(t("Link Image…")).clicked() {
                    self.image_dialog(ui.ctx(), true, false);
                }
            });
            let tip = msg!(
                "PDF: a PDF's first page placed under the model in the plans of this plan's level, at its paper's size at the plan's scale, so a drawing printed at that scale lies true"
            );
            let r = big_button(ui, Icon::Pdf, "PDF", false, tip);
            ribbon::choices(ui, &r, false, |ui| {
                if ui.button(t("Import PDF…")).clicked() {
                    self.image_dialog(ui.ctx(), false, true);
                }
                if ui.button(t("Link PDF…")).clicked() {
                    self.image_dialog(ui.ctx(), true, true);
                }
            });
        });
        panel(ui, msg!("Library"), |ui| self.asset_manager_button(ui));
    }

    /// Collaborate: Co-Work, others working on this project live.
    fn collaborate_tab(&mut self, ui: &mut Ui) {
        panel(ui, msg!("Work Together"), |ui| {
            let tip =
                msg!("Co-Work (CW): host this project for others on BIMCraft, or join someone's session, and see each other's edits live");
            if big_button(ui, Icon::Cowork, "Co-Work", self.cowork_dialog.is_some(), tip).clicked() {
                self.open_cowork();
            }
        });
    }

    fn manage_tab(&mut self, ui: &mut Ui) {
        panel(ui, "Settings", |ui| {
            let tip = msg!("Materials: the project's library, each material's colour in 3D and the patterns its cut and its surfaces show");
            if big_button(ui, Icon::Materials, "Materials", self.materials_dialog.is_some(), tip).clicked() {
                let d = materials::MaterialsDialog::new(&self.session.model, self.favorites_path.as_ref());
                self.materials_dialog = Some(Box::new(d.on(&self.session.model, &self.selection)));
            }
            let tip = msg!("Favorites: the materials and families you keep for every project; add one to this project with a click");
            if big_button(ui, Icon::Favorite, "Favorites", self.favorites_dialog.is_some(), tip).clicked() {
                self.open_favorites();
            }
            let tip = msg!("Project Information: the project's name, number, client, address, status and issue date, and its parameters");
            if big_button(ui, Icon::ProjectInfo, "Project Information", self.project_info_dialog.is_some(), tip).clicked() {
                self.open_project_info();
            }
            // The project's parameters, its tables and Purge Unused, stacked: three rows are as tall as a big button, a fourth
            // would make the ribbon taller.
            stacked(ui, |ui| {
                let tip = msg!(
                    "Project Parameters: project and shared parameters in one place, their categories, dictionaries, import and export"
                );
                if stacked_button(ui, Icon::Parameters, "Project Parameters", self.parameter_manager.is_some(), tip).clicked() {
                    self.parameter_manager = Some(parameters::ParameterManager::new(&self.session.model));
                }
                let tip = msg!("Key Tables: your own tables, each a list you fill in once and pick a row of from Properties");
                if stacked_button(ui, Icon::KeyTables, "Key Tables", self.key_tables_dialog.is_some(), tip).clicked() {
                    self.open_key_tables(None, None);
                }
                let tip = msg!(
                    "Purge Unused (PU): take out the types, families and the rest nothing in the project uses; each category keeps a type"
                );
                if stacked_button(ui, Icon::Delete, "Purge Unused", self.purge_dialog.is_some(), tip).clicked() {
                    self.open_purge();
                }
            });
            // What annotation draws with: pens, line styles and patterns, fill patterns, text types; one button that lists them.
            let open = self.line_weights_dialog.is_some()
                || self.line_styles_dialog.is_some()
                || self.fill_patterns_dialog.is_some()
                || self.text_types_dialog.is_some()
                || self.halftone_dialog.is_some();
            let tip = msg!("Annotation Settings: line weights, line styles, line patterns and fill patterns, text types and halftone");
            let r = big_button(ui, Icon::AnnotationSettings, "Annotation Settings", open, tip);
            ribbon::choices(ui, &r, false, |ui| {
                // As wide as its longest name, not the window.
                ui.set_width(200.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                let tip = msg!("Line Weights: what each pen draws on paper, the model's at each scale and the annotation's at any");
                if list_row(ui, Icon::LineWeights, "Line Weights", false, tip).clicked() {
                    self.line_weights_dialog = Some(lineweights::LineWeightsDialog::new(&self.session.model));
                }
                let tip = msg!("Line Styles: the pen, colour and line pattern detail lines draw in");
                if list_row(ui, Icon::ThinLines, "Line Styles", false, tip).clicked() {
                    self.line_styles_dialog = Some(linestyles::LineStylesDialog::new(&self.session.model));
                }
                let tip = msg!("Line Patterns: the dashes, dots, spaces and shapes lines are drawn with");
                if list_row(ui, Icon::LinePatterns, "Line Patterns", false, tip).clicked() {
                    self.line_styles_dialog = Some(linestyles::LineStylesDialog::patterns(&self.session.model));
                }
                let tip = msg!("Fill Patterns: the patterns filled regions and materials fill with, simple or made from lines drawn");
                if list_row(ui, Icon::FillPatterns, "Fill Patterns", false, tip).clicked() {
                    self.fill_patterns_dialog = Some(fillpatterns::FillPatternsDialog::new(&self.session.model));
                }
                let tip = msg!(
                    "Text Types: the project's fonts and text types — family, size, bold/italic/underline, width factor, colour and border; used by notes and annotation family labels"
                );
                if list_row(ui, Icon::Text, "Text Types", false, tip).clicked() {
                    self.text_types_dialog = Some(texttypes::TextTypesDialog::new(&self.session.model, None));
                }
                let tip = msg!(
                    "Halftone/Underlay: how far toward the paper halftone draws, and so a plan's underlay between its bottom and its view depth"
                );
                if list_row(ui, Icon::Halftone, "Halftone/Underlay", false, tip).clicked() {
                    self.open_halftone();
                }
            });
            let now_std = self.session.model.standard();
            let tip = tf("Technical Standards: configure drawing standards (NBR, ISO, ANSI, EU); now {}", &[t(now_std.short_name())]);
            if big_button(ui, Icon::Settings, "Technical Standards", self.standards_dialog.is_some(), &tip).clicked() {
                self.standards_dialog = Some(standards::StandardsDialog::new(&self.session.model));
            }
            let tip = tf(
                "Building Codes: the rules stairs and railings are held to (NBR, IBC, DIN, JIS), which the project may change; now {}",
                &[t(&self.session.model.building_code().name)],
            );
            if big_button(ui, Icon::Stair, "Building Codes", self.codes_dialog.is_some(), &tip).clicked() {
                self.codes_dialog = Some(codes::CodesDialog::new(&self.session.model));
            }
            let tip = msg!(
                "Plant Database: BIMCraft's plant library and the project's own plants; search by any name, give a plant to a planting type, import and export"
            );
            if big_button(ui, Icon::Tree, "Plant Database", self.plants_dialog.is_some(), tip).clicked() {
                self.open_plant_database();
            }
            // Object styles, snaps and units, stacked: before the settings below, which hand over to the list first in a narrow window.
            stacked(ui, |ui| {
                let tip = msg!("Object Styles: the pen each category draws in, seen and cut, in every view");
                if stacked_button(ui, Icon::ObjectStyles, "Object Styles", self.object_styles_dialog.is_some(), tip).clicked() {
                    self.object_styles_dialog = Some(objectstyles::ObjectStylesDialog::new(&self.session.model));
                }
                let tip = msg!(
                    "Snaps: what a picked point sticks to (ends, middles, crossings, centres, perpendiculars), and the angles it steps by; SE, SM, SI, SC, SP and SN take one alone for the next point, SO none"
                );
                if stacked_button(ui, Icon::Snaps, "Snaps", self.show_snaps, tip).clicked() {
                    self.show_snaps = true;
                }
                let tip = msg!(
                    "Project Units (UN): the units, rounding and places each kind of value is shown in: lengths, areas, volumes, angles, slopes, mass density, time and speed"
                );
                if stacked_button(ui, Icon::Units, msg!("Project Units"), self.project_units.is_some(), tip).clicked() {
                    self.open_project_units();
                }
            });
            let tip = msg!(
                "Electrical Settings: the voltages, distribution systems and wire types circuits and panels refer to; sections in mm²"
            );
            // The settings are the first sections of the Building Codes' Electrical tab.
            let open = self.codes_dialog.as_ref().is_some_and(codes::CodesDialog::on_electrical_settings);
            if big_button(ui, Icon::Wire, "Electrical Settings", open, tip).clicked() {
                self.codes_dialog = Some(codes::CodesDialog::electrical_settings(&self.session.model));
            }
            let tip = msg!("Keyboard Shortcuts (KS): customize, edit, and load shortcut keys");
            if big_button(ui, Icon::Keyboard, "Shortcuts", self.show_shortcuts, tip).clicked() {
                self.open_shortcuts();
            }
            // Where a room's area is measured, as Revit's Room Area Computation.
            let now = self.session.model.room_area;
            let tip = tf("Room Area Computation: where room areas are measured; now {}", &[&t(now.label()).to_lowercase()]);
            let r = big_button(ui, Icon::Settings, "Room Area Computation", false, &tip);
            ribbon::choices(ui, &r, false, |ui| {
                for a in RoomArea::ALL {
                    if ui.selectable_label(a == now, t(a.label())).clicked() {
                        self.run("room_area", json!({"at": a.name()}));
                    }
                }
            });
            // What the drawings say, and how new things are named.
            let now = self.session.model.language;
            let tip = tf("Project Language: what the drawings say and how new things are named; now {}", &[now.label()]);
            let r = big_button(ui, Icon::Text, "Project Language", false, &tip);
            ribbon::choices(ui, &r, false, |ui| {
                for l in Language::ALL {
                    if ui.selectable_label(l == now, l.label()).clicked() {
                        self.run("language", json!({"code": l.code()}));
                    }
                }
                let ui_only: Vec<Lang> = Lang::ALL.into_iter().filter(|l| l.project_catalog().is_none()).collect();
                if !ui_only.is_empty() {
                    ui.separator();
                    let note = t("Interface only — no project catalog yet; drawings stay in English");
                    for l in ui_only {
                        ui.add_enabled(false, egui::Button::selectable(false, l.label())).on_disabled_hover_text(note);
                    }
                }
            });
            // New and seldom wanted: the first of Settings' tools handed over when the window is narrow.
            let tip = msg!(
                "Classification Manager (CI): a classification system's tables and parameters, codes picked by hand for the selection, or proposed by the AI assistant"
            );
            if big_button(ui, Icon::Classify, "Classification Manager", self.classification.is_some(), tip).clicked() {
                self.open_classification();
            }
            let tip = msg!("Keynotes: use a linked file's keynotes or your own, edit them, and sync a link's back to its file");
            if big_button(ui, Icon::Keynotes, "Keynotes", self.keynotes_dialog.is_some(), tip).clicked() {
                self.open_keynotes_window();
            }
            // Inquiry's three dialogs stand at the end of Settings, small and stacked, so they are at hand at every
            // project scale (the Inquiry panel itself is hidden for Studio and Sketch, where its team tools are left out).
            stacked(ui, |ui| {
                let tip = msg!("Select by ID: select elements by their IDs, GUIDs or IFC GlobalIds, as many as you paste, and show them");
                if stacked_button(ui, Icon::SelectById, "Select by ID", self.select_by_id.is_some(), tip).clicked() {
                    self.open_select_by_id();
                }
                let tip = self.selection_ids_tip();
                let some = !self.selection.is_empty();
                if ui
                    .add_enabled_ui(some, |ui| {
                        stacked_button(ui, Icon::IdsOfSelection, "IDs of Selection", self.ids_of_selection.is_some(), &tip)
                    })
                    .inner
                    .clicked()
                {
                    self.open_ids_of_selection();
                }
                let tip = msg!("Selection History: what you selected before, how many elements and when. Click one to select it again");
                if stacked_button(ui, Icon::SelectionHistory, "Selection History", self.selection_history, tip).clicked() {
                    self.selection_history = true;
                }
            });
        });
        // Revit's Project Location: where the project stands (a model is linked from Insert > Link).
        panel(ui, msg!("Project Location"), |ui| {
            let tip = msg!(
                "Location (LO): where the project stands in the world: its locations, the Project Base Point and the Survey Point, the map system, managing them, and conversions"
            );
            if big_button(ui, Icon::Coordinates, "Location", self.coordinates_dialog.is_some(), tip).clicked() {
                self.open_location();
            }
        });
        panel(ui, msg!("Inquiry"), |ui| {
            let tip = msg!("Check for clashes or open viewpoints from a BCF file");
            let open = self.coordination.as_ref().is_some_and(|d| d.visible);
            if big_button(ui, Icon::Check, "Coordination", open, tip).clicked() {
                self.coordination.get_or_insert_with(coordination::Coordination::default).visible = true;
            }
            let tip = msg!(
                "Check Guards: list the edges people could fall from with nothing along them, the stairs and ramps short of a guard or a handrail, and the railings outside the building code"
            );
            if big_button(ui, Icon::Railing, "Check Guards", self.guard_check.is_some(), tip).clicked() {
                self.open_guard_check();
            }
        });
        panel(ui, "Phasing", |ui| {
            let tip = msg!("Phasing (PH): the project's phases in order, the phase filters that show them, and how a filter draws each");
            if big_button(ui, Icon::Phasing, "Phasing", self.phasing_dialog.is_some(), tip).clicked() {
                self.phasing_dialog = Some(phasing::PhasingDialog::default());
            }
        });
        panel(ui, "Design Options", |ui| {
            let tip = msg!("Design Options (DO): sets of options for a part of the design, and the one new elements are made in");
            if big_button(ui, Icon::Options, "Design Options", self.options_dialog.is_some(), tip).clicked() {
                self.options_dialog = Some(phasing::OptionsDialog::default());
            }
        });
        panel(ui, msg!("Macros"), |ui| {
            let tip =
                msg!("Run Script: commands, one a line as agents and the command line write them, tried first and run as one undo step");
            if big_button(ui, Icon::Code, "Run Script", self.run_script.is_some(), tip).clicked() {
                self.open_run_script();
            }
            let tip =
                msg!("Plugins: the WASM extensions in your plugin folder, what became of each, their log, and switching them on and off");
            if big_button(ui, Icon::Plugins, "Plugins", self.plugins_dialog, tip).clicked() {
                self.plugins_dialog = true;
            }
        });
    }

    /// Whether the selection is images and PDFs placed in plans, and nothing else.
    pub(crate) fn images_selected(&self) -> bool {
        let m = &self.session.model;
        !self.selection.is_empty() && self.selection.iter().all(|id| matches!(m.elements.get(*id), Some(Element::Image(_))))
    }

    /// Properties and Type Properties, of what is selected or on screen.
    fn properties_panel(&mut self, ui: &mut Ui) {
        panel(ui, "Properties", |ui| {
            let shown = self.docking.shown(dock::Palette::Properties);
            if big_button(ui, Icon::Properties, "Properties", shown, "Properties (PP): show or hide the palette").clicked() {
                self.toggle_properties();
            }
            // Over a table the palette's Edit Type says it of the row picked; here it would nearly always be grey.
            if self.table_on_screen() && self.tool == Tool::Modify {
                return;
            }
            let typed = self.can_edit_type();
            if ui
                .add_enabled_ui(typed, |ui| big_button(ui, Icon::TypeProperties, "Type Properties", false, "Edit the type"))
                .inner
                .clicked()
            {
                self.edit_type();
            }
        });
    }

    fn modify_tab(&mut self, ui: &mut Ui) {
        self.select_panel(ui);
        if self.sketch.is_some() {
            // As Revit's sketch tabs run: Mode, Draw, what the tool in hand adds, then the sketch's Modify tools. (In a
            // panel's list and the Tools palette, Mode is still last, as its rows were.)
            if !ribbon::listing() {
                self.mode_panel(ui);
            }
            self.sketch_draw(ui);
            self.ramp_sketch_panel(ui);
            self.walls_outline_panel(ui);
            self.pick_walls_panels(ui);
            self.sketch_roof_edges_panel(ui);
            self.sketch_modify_panel(ui);
            if ribbon::listing() {
                self.mode_panel(ui);
            }
            return;
        }
        // Over a table nothing is drawn, moved or trimmed: a schedule's tab has what is done to schedules.
        if self.tool == Tool::Modify && self.table_on_screen() {
            self.schedule_tab_panels(ui);
            return;
        }
        self.sketch_starters(ui);
        // Down the Tools palette, and in a list, the tool's own choices come first: at the end they would be out of sight.
        if ribbon::listing() {
            self.tool_panels(ui);
        }
        if self.rehost_selected() {
            panel(ui, msg!("Host"), |ui| {
                let opening = msg!(
                    "Pick New Host: move this opening to another straight wall on the same level and base, keeping its sill and interior/exterior orientation. In plans only; no grouped or curtain hosts."
                );
                let tip = if self.rehost_component_selected() { msg!("Pick New Host") } else { opening };
                if ui
                    .add_enabled_ui(self.rehost_available(), |ui| {
                        big_button(ui, Icon::Wall, "Pick New Host", self.tool == Tool::PickNewHost, tip)
                    })
                    .inner
                    .clicked()
                {
                    self.start_rehost();
                }
            });
        }
        self.properties_panel(ui);
        self.clipboard_panel(ui);
        // Create Group, and with a group or a member selected, Revit's Group panel.
        self.group_panels(ui);
        // A railing selected: Edit Hosts, and while it's on, Add, Remove and Finish.
        self.railing_panel(ui);
        self.hedge_panel(ui);
        // A dimension selected: its references are picked again from the Modify tab, as from its right-click menu.
        let dimension = matches!(self.selection.as_slice(), [id]
            if matches!(self.session.model.elements.get(*id), Some(Element::Dimension(d)) if !d.alignment));
        if dimension {
            panel(ui, msg!("Dimension"), |ui| {
                let active = self.dimension_refs_edit.is_some();
                let tip = msg!(
                    "Edit Dimension References: click a picked reference to take it out, another element to add it; click away places the line. Enter confirms, Esc cancels"
                );
                if big_button(ui, Icon::Dimension, "Edit Dimension References", active, tip).clicked() {
                    if active {
                        self.commit_dimension_refs();
                    } else {
                        self.start_dimension_refs_edit();
                    }
                }
            });
        }
        // Several selected: one string made of them, where their lines are parallel.
        if let Some(can) = self.dimensions_to_merge() {
            panel(ui, msg!("Dimension"), |ui| {
                let tip = msg!(
                    "Merge Dimension Strings: one string that measures to all the selected ones do, on the line nearest the elements; the gaps between them become dimensions"
                );
                let r = ui.add_enabled_ui(can.is_ok(), |ui| big_button(ui, Icon::Dimension, "Merge Dimension Strings", false, tip));
                let clicked = r.inner.clicked();
                if let Err(why) = &can {
                    r.response.on_disabled_hover_text(why.as_str());
                }
                if clicked {
                    self.merge_dimensions();
                }
            });
        }
        // Hide in View, and Override Graphics: what the selection does in the view on screen.
        // Kept whole while the ribbon makes room: what it offers depends on the selection (Unhide only for what's hidden).
        if (!self.selection.is_empty() || self.section_box_selected().is_some()) && self.graphic_view().is_some() {
            ribbon::kept(ui, "View", |ui| {
                let tip = msg!("Hide Element (EH): leave the selected elements out of this view");
                if big_button(ui, Icon::Visibility, "Hide Element", false, tip).clicked() {
                    self.hide_selection(false);
                }
                let tip = msg!("Hide Category (VH): leave every category the selection is of out of this view");
                if big_button(ui, Icon::Visibility, "Hide Category", false, tip).clicked() {
                    self.hide_selection(true);
                }
                let tip = msg!("Override Graphics by Element (EO): draw the selected elements their own way in this view");
                if big_button(ui, Icon::Visibility, "Override Graphics", false, tip).clicked() {
                    self.override_selection();
                }
                // What can be picked while hidden is what Reveal Hidden Elements draws: its selection can be brought back.
                let (elements, groups, categories) = self.hidden_selection();
                if !elements.is_empty() || !groups.is_empty() {
                    let tip = msg!("Unhide Element (EU): bring back the selected elements this view hides");
                    if big_button(ui, Icon::Visibility, "Unhide Element", false, tip).clicked() {
                        self.unhide_selection(false);
                    }
                }
                if !categories.is_empty() {
                    let tip = msg!("Unhide Category (VU): bring back every category the selection is of that this view hides");
                    if big_button(ui, Icon::Visibility, "Unhide Category", false, tip).clicked() {
                        self.unhide_selection(true);
                    }
                }
            });
        }
        // Revit's Modify panel: small buttons in rows. Those taking the selection need one.
        let some = !self.selection.is_empty();
        // Images and PDFs alone: what they take, moving, copying, turning, mirroring and deleting, and nothing that trims or paints.
        let images = some && self.images_selected();
        // The button lit while its tool is on (the two Mirrors told apart by how they take the axis, the two Trim/Extends by
        // how many they take).
        let on = |t: &Tool, other: &Tool| match (t, other) {
            (Tool::TrimTo { many: a, .. }, Tool::TrimTo { many: b, .. }) => a == b,
            (Tool::Mirror { draw: a, .. }, Tool::Mirror { draw: b, .. }) => a == b,
            _ => std::mem::discriminant(t) == std::mem::discriminant(other),
        };
        let rows: [Buttons; 2] = [
            &[
                (
                    Icon::Align,
                    "Align",
                    msg!("Align (AL): pick a reference line, then what to line up with it"),
                    Some(Tool::Align(None)),
                    true,
                ),
                (
                    Icon::Offset,
                    "Offset",
                    msg!("Offset (OF): pick a wall or a line; a copy goes to the cursor's side"),
                    Some(Tool::Offset),
                    true,
                ),
                (
                    Icon::MirrorPick,
                    "Mirror Pick Axis",
                    msg!("Mirror, Pick Axis (MM): pick a wall or grid to mirror across"),
                    Some(Tool::Mirror { draw: false, start: None }),
                    some,
                ),
                (
                    Icon::MirrorDraw,
                    "Mirror Draw Axis",
                    msg!("Mirror, Draw Axis (DM): click the axis's two ends"),
                    Some(Tool::Mirror { draw: true, start: None }),
                    some,
                ),
                (
                    Icon::Split,
                    msg!("Split Element"),
                    msg!("Split Element (SL): click a wall or a line where to split it"),
                    Some(Tool::Split),
                    true,
                ),
                (
                    Icon::Linework,
                    msg!("Linework"),
                    msg!("Linework (LW): click an edge to draw it in another line style, or hide it, in this view only"),
                    Some(Tool::Linework),
                    true,
                ),
                (
                    Icon::TrimSingle,
                    msg!("Trim/Extend Single Element"),
                    msg!("Trim/Extend Single Element: pick the line to trim or extend to, then the line to change, on the part to keep"),
                    Some(Tool::TrimTo { boundary: None, many: false }),
                    true,
                ),
            ],
            &[
                (Icon::Move, "Move", msg!("Move (MV): click a base point, then where it goes"), Some(Tool::Move(None)), some),
                (Icon::Copy, "Copy", msg!("Copy (CO): click a base point, then where the copy goes"), Some(Tool::Copy(None)), some),
                (
                    Icon::Rotate,
                    "Rotate",
                    msg!("Rotate (RO): click the angle's start, then its end"),
                    Some(Tool::Rotate { centre: P2(0.0, 0.0), start: None, place: false }),
                    some,
                ),
                (
                    Icon::Scale,
                    "Scale",
                    msg!("Scale (RE): annotation, CAD drawings, images and PDFs, by a percentage or by a length between two points"),
                    Some(Tool::Scale(scale::Step::Choose)),
                    some,
                ),
                (
                    Icon::Array,
                    "Array",
                    msg!("Array (AR): copies in a row, round a centre, in rows and columns, along a path or stacked up, kept as an array"),
                    Some(Tool::Array(array::Step::Choose)),
                    some,
                ),
                (
                    Icon::Trim,
                    "Trim/Extend to Corner",
                    msg!("Trim/Extend to Corner (TR): pick two walls or two lines, on the parts to keep"),
                    Some(Tool::Trim(None)),
                    true,
                ),
                (
                    Icon::TrimMultiple,
                    msg!("Trim/Extend Multiple Elements"),
                    msg!(
                        "Trim/Extend Multiple Elements: pick the line to trim or extend to, then each line to change, on the part to keep"
                    ),
                    Some(Tool::TrimTo { boundary: None, many: true }),
                    true,
                ),
                (Icon::Delete, "Delete", msg!("Delete (DE) the selection"), None, some),
            ],
        ];
        // The Wall tool's and the Detail Line tool's Draw panels: lines, rectangles, polygons, circles, arcs and the rest.
        match self.tool {
            Tool::Wall(_) => self.draw_panel(ui, draw::Target::Wall),
            // From Walls first: it is the main way to lay area lines, and the Tools palette lists it above Draw's long list.
            Tool::DetailLine(_) | Tool::AreaWalls if self.drawing.area || self.tool == Tool::AreaWalls => {
                self.area_walls_panel(ui);
                self.draw_panel(ui, draw::Target::Detail);
            }
            Tool::DetailLine(_) => self.draw_panel(ui, draw::Target::Detail),
            _ => {}
        }
        // Detail lines selected, or sketch lines picked: Join into Polyline and Explode Polyline.
        let picked = self.sketch.as_ref().map(|sk| sk.picked.len());
        if (self.lines_selected() && self.tool == Tool::Modify) || (picked.is_some() && self.tool == Tool::Modify) {
            panel(ui, msg!("Modify Lines"), |ui| {
                let two = picked.unwrap_or(self.selection.len()) >= 2;
                let tip = msg!("Join into Polyline (PJ): the lines selected, meeting end to end, become one polyline");
                if ui.add_enabled_ui(two, |ui| big_button(ui, Icon::JoinPolyline, "Join into Polyline", false, tip)).inner.clicked() {
                    self.join_polyline();
                }
                let tip = msg!("Explode Polyline (EX): a polyline taken apart into a line or an arc for each segment");
                if big_button(ui, Icon::ExplodePolyline, "Explode Polyline", false, tip).clicked() {
                    self.explode_polyline();
                }
                self.vertex_buttons(ui);
            });
        }
        // The Stair tool: how its line is drawn, and whether the next stretch of it is steps or a landing.
        if matches!(self.tool, Tool::Stair(_)) {
            panel(ui, msg!("Draw"), |ui| {
                let shapes = [
                    (StairShape::Straight, Icon::Line, "Straight", msg!("Straight: the next stretch of the stair runs in a straight line")),
                    (
                        StairShape::Arc,
                        Icon::TangentArc,
                        "Arc",
                        msg!("Arc: the next stretch curves, carrying on smoothly from the one before it"),
                    ),
                    (
                        StairShape::Spiral,
                        Icon::Circle,
                        "Spiral",
                        msg!("Spiral: click the centre first, then where the stair starts. It winds round the centre."),
                    ),
                    (
                        StairShape::Risers,
                        Icon::Stair,
                        "By Risers",
                        msg!("By Risers: draw each riser yourself with two clicks, left end first. Press Enter when you are done."),
                    ),
                ];
                for (shape, icon, label, tip) in shapes {
                    if big_button(ui, icon, label, self.stair_shape == shape, tip).clicked() && self.stair_shape != shape {
                        // A line goes on from straight to arc; a spiral or a stair by risers starts again.
                        let line = |s: StairShape| matches!(s, StairShape::Straight | StairShape::Arc);
                        if !(line(shape) && line(self.stair_shape)) {
                            self.tool = Tool::Stair(Vec::new());
                            self.stair_kinds.clear();
                        }
                        self.stair_shape = shape;
                    }
                }
            });
            if matches!(self.stair_shape, StairShape::Straight | StairShape::Arc) {
                panel(ui, msg!("Segment"), |ui| {
                    let tip = msg!("Steps: the next stretch you draw is a flight of steps");
                    if big_button(ui, Icon::Stair, "Steps", !self.stair_landing, tip).clicked() {
                        self.stair_landing = false;
                    }
                    let tip = msg!("Landing: the next stretch you draw is a landing, as long as you draw it");
                    if big_button(ui, Icon::Landing, "Landing", self.stair_landing, tip).clicked() {
                        self.stair_landing = true;
                    }
                    let tip = msg!(
                        "Lock Tread Depth: keep every tread the same depth. Turn it off to let each flight stretch or squeeze its treads, within the rules, so it ends exactly where you click."
                    );
                    if big_button(ui, Icon::TreadLock, "Lock Tread Depth", self.stair_lock_going, tip).clicked() {
                        self.stair_lock_going = !self.stair_lock_going;
                    }
                    let tip = msg!(
                        "Draw from Top: start where the stair arrives upstairs and draw it down. Useful when the top landing has to sit in an exact spot."
                    );
                    if big_button(ui, Icon::StairFromTop, "Draw from Top", self.stair_from_top, tip).clicked() {
                        self.stair_from_top = !self.stair_from_top;
                    }
                });
            }
        }
        // The Ramp tool: how its line is drawn, or a sketch; and whether the next stretch is a flight or a landing.
        if matches!(self.tool, Tool::Ramp(_)) {
            panel(ui, msg!("Draw"), |ui| {
                let shapes = [
                    (RampShape::Straight, Icon::Line, "Straight", msg!("Straight: the next stretch of the ramp runs in a straight line")),
                    (
                        RampShape::Arc,
                        Icon::TangentArc,
                        "Arc",
                        msg!("Arc: the next stretch curves, carrying on smoothly from the one before it"),
                    ),
                    (
                        RampShape::Circular,
                        Icon::Circle,
                        "Circular",
                        msg!("Circular: click the centre first, then the middle of the ramp's foot. It winds round the centre to its top."),
                    ),
                ];
                for (shape, icon, label, tip) in shapes {
                    if big_button(ui, icon, label, self.ramp_shape == shape, tip).clicked() && self.ramp_shape != shape {
                        let line = |s: RampShape| matches!(s, RampShape::Straight | RampShape::Arc);
                        if !(line(shape) && line(self.ramp_shape)) {
                            self.tool = Tool::Ramp(Vec::new());
                            self.ramp_kinds.clear();
                        }
                        self.ramp_shape = shape;
                    }
                }
                let tip = msg!(
                    "Sketch: draw the ramp's two sides as Boundary lines, then its start line, its end line and two lines round each landing as Run lines"
                );
                if big_button(ui, Icon::Line, "Sketch", false, tip).clicked()
                    && let Some(level) = self.plan_level()
                {
                    self.ramp_kinds.clear();
                    self.start_sketch(crate::sketch::Of::Ramp(level), Vec::new());
                }
            });
            if self.ramp_shape != RampShape::Circular {
                panel(ui, msg!("Segment"), |ui| {
                    let tip = msg!("Flight: the next stretch you draw slopes, at the Options Bar's slope");
                    if big_button(ui, Icon::Ramp, "Flight", !self.ramp_landing, tip).clicked() {
                        self.ramp_landing = false;
                    }
                    let tip = msg!("Landing: the next stretch you draw is a flat landing, as long as you draw it");
                    if big_button(ui, Icon::Landing, "Landing", self.ramp_landing, tip).clicked() {
                        self.ramp_landing = true;
                    }
                });
            }
        }
        // Ramps selected: Flip, and a sketched one's Edit Sketch.
        let ramps: Vec<Id> =
            (self.selection.iter().copied()).filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Ramp(_)))).collect();
        if !ramps.is_empty() && self.tool == Tool::Modify {
            panel(ui, msg!("Modify Ramp"), |ui| {
                let tip = msg!("Flip (Space): make the ramp climb the other way, so its top becomes its foot");
                if big_button(ui, Icon::Flip, "Flip", false, tip).clicked() {
                    self.flip();
                }
                if let [id] = ramps.as_slice()
                    && let Some(Element::Ramp(r)) = self.session.model.elements.get(*id)
                    && !r.sketch.is_empty()
                {
                    let lines = r.sketch.clone();
                    let tip = msg!("Edit Sketch: change the ramp's sides, its start and end lines and its landings' lines");
                    if big_button(ui, Icon::Line, "Edit Sketch", false, tip).clicked() {
                        let id = *id;
                        self.start_sketch(crate::sketch::Of::RampEdit(id), lines);
                    }
                }
            });
        }
        // Stairs selected: which way they climb, and what their building code says of them.
        let stairs = self.selected_stairs();
        if !stairs.is_empty() && self.tool == Tool::Modify {
            panel(ui, msg!("Modify Stair"), |ui| {
                let tip = msg!("Flip (Space): make the stair climb the other way, so its top becomes its foot");
                if big_button(ui, Icon::Flip, "Flip", false, tip).clicked() {
                    self.flip();
                }
                let tip = msg!("Convert to Sketch: turn every riser into a line you can drag by its ends, to match an odd shape");
                if let [id] = stairs.as_slice()
                    && matches!(self.session.model.elements.get(*id), Some(Element::Stair(st)) if st.sketch.is_empty())
                    && big_button(ui, Icon::StairSketch, "Convert to Sketch", false, tip).clicked()
                {
                    self.run("stair_sketch", json!({"id": id}));
                }
                let tip = msg!("Convert Back: make this sketched stair the stair it was before it was converted");
                if let [id] = stairs.as_slice()
                    && matches!(self.session.model.elements.get(*id), Some(Element::Stair(st)) if st.unsketched.is_some())
                    && big_button(ui, Icon::Stair, "Convert Back", false, tip).clicked()
                {
                    self.run("stair_sketch", json!({"id": id, "back": true}));
                }
                // Connect Levels: the stair climbs on to a level picked, standing again on each level on the way.
                if let [id] = stairs.as_slice()
                    && let Some(Element::Stair(st)) = self.session.model.elements.get(*id)
                {
                    let m = &self.session.model;
                    let base = m.elevation(st.level);
                    let above: Vec<(String, bimcraft_core::model::Guid)> = (m.levels().into_iter())
                        .filter(|(_, l)| l.elevation > base + 1e-6)
                        .filter_map(|(lid, l)| Some((l.name.clone(), m.elements.guid(lid)?)))
                        .collect();
                    let (multi, top) = (st.multistorey, st.top_level);
                    let tip = msg!("Connect Levels: carry the stair on up to a level you pick, repeating it on every level on the way");
                    let r = big_button(ui, Icon::StairLevels, "Connect Levels", multi, tip);
                    let mut pick: Option<Value> = None;
                    egui::Popup::menu(&r).show(|ui| {
                        ui.set_min_width(160.0);
                        for (name, guid) in &above {
                            if ui.selectable_label(multi && top == Some(*guid), name).clicked() {
                                pick = Some(json!({"ids": [id], "top_level": name, "multistorey": true}));
                            }
                        }
                        if multi {
                            ui.separator();
                            if ui.button(t("Disconnect Levels")).clicked() {
                                let next = above.first().map(|(n, _)| n.clone());
                                pick = Some(json!({"ids": [id], "multistorey": false, "top_level": next}));
                            }
                        }
                    });
                    if let Some(p) = pick {
                        self.run("modify", p);
                    }
                    let tip = msg!("Separate Storeys: make each storey its own stair, so you can change one without the others");
                    if multi && big_button(ui, Icon::StairLevels, "Separate Storeys", false, tip).clicked() {
                        self.run("stair_storeys", json!({"id": id}));
                    }
                }
                let tip = msg!(
                    "Dimension Stair: place this stair's dimensions in this view. A plan gets its treads and clear width; a section or an elevation its risers, whole rise and least headroom. They follow the stair."
                );
                if let Some(id) = self.stair_to_dimension()
                    && big_button(ui, Icon::StairDimension, msg!("Dimension Stair"), false, tip).clicked()
                {
                    self.dimension_stair(id);
                }
                let tip = msg!("Code Check: see which building code rules this stair breaks, and what to change");
                if let [id] = stairs.as_slice()
                    && big_button(ui, Icon::StairCheck, "Code Check", self.code_findings.is_some(), tip).clicked()
                {
                    self.code_check(*id);
                }
            });
        }
        self.curtain_grid_panel(ui);
        self.sweep_panels(ui);
        self.reveal_panels(ui);
        self.fascia_panels(ui);
        self.dormer_cut_panel(ui);
        self.gutter_panels(ui);
        self.generate_layout_panel(ui);
        self.routing_panel(ui);
        // Walls selected: Revit's Modify Wall panel.
        let walls = self.selected_walls();
        let attachable = self.selected_attachable();
        // A sweep picked is what's selected, as in Revit, not its wall: Modify | Wall Sweeps has no wall's panels.
        let sweep = self.sweep_sel.is_some() || self.reveal.sel.is_some() || self.fascia_sel.is_some() || self.gutter_sel.is_some();
        if !attachable.is_empty() && matches!(self.tool, Tool::Modify | Tool::Attach) && !sweep {
            let title = if walls.is_empty() { msg!("Modify Column") } else { msg!("Modify Wall") };
            // With one wall's Mode panel beside it, it makes room first, keeping Flip: a narrow ribbon lists Attach and Detach
            // before it takes the Modify panel's tools, as the Mode panel would otherwise make it.
            let mode = matches!(walls.as_slice(), [id] if profile::profile_editable(&self.session.model, *id));
            let body = |ui: &mut Ui| {
                if !walls.is_empty() {
                    let tip = msg!("Flip (Space): the walls' exterior sides go to the other side of their location lines");
                    if big_button(ui, Icon::Flip, "Flip", false, tip).clicked() {
                        self.flip();
                    }
                }
                let tip = msg!("Attach Top/Base: pick a roof or a floor for the tops, or bases, of the walls and columns to follow");
                if big_button(ui, Icon::Attach, "Attach Top/Base", self.tool == Tool::Attach, tip).clicked() {
                    self.set_tool(Tool::Attach);
                }
                let tip = msg!("Detach Top/Base: the tops and bases of the walls and columns their own again");
                if big_button(ui, Icon::Detach, "Detach Top/Base", false, tip).clicked() {
                    self.run("modify", json!({"ids": attachable, "attach_top": null, "attach_base": null}));
                }
            };
            if mode { ribbon::yielding(ui, title, body) } else { panel(ui, title, body) }
        }
        // One straight, upright wall: Revit's Mode panel of Modify | Walls, its shape in elevation sketched again.
        if let [id] = self.selected_walls().as_slice()
            && self.tool == Tool::Modify
            && !sweep
            && profile::profile_editable(&self.session.model, *id)
        {
            let id = *id;
            panel(ui, msg!("Mode"), |ui| {
                let tip =
                    msg!("Edit Profile: sketch the wall's outline, and any holes, on its face in an elevation, a section or the 3D view");
                let on = self.go_to_view.is_some() || matches!(self.sketch.as_ref().map(|sk| sk.of), Some(sketch::Of::Profile(_)));
                if big_button(ui, Icon::EditProfile, msg!("Edit Profile"), on, tip).clicked() {
                    self.edit_profile(id);
                }
                let shaped = self.session.model.wall(id).is_some_and(|w| !w.profile.is_empty());
                let tip = msg!("Reset Profile: the wall's rectangle back, from its base to its top");
                if shaped && big_button(ui, Icon::ResetProfile, msg!("Reset Profile"), false, tip).clicked() {
                    self.run("modify", json!({"id": id, "profile": []}));
                }
            });
        }
        // Work plane-based components selected: Revit's Work Plane panel, Edit Work Plane (T12).
        let hosted = self.work_plane_components();
        if !hosted.is_empty() && self.tool == Tool::Modify {
            panel(ui, msg!("Work Plane"), |ui| {
                let tip = msg!(
                    "Edit Work Plane: the components onto a level, a reference plane or a face picked (the Work Plane dialog), keeping their Offset from Host"
                );
                if big_button(ui, Icon::WorkPlane, msg!("Edit Work Plane"), self.work_plane.is_some(), tip).clicked() {
                    self.open_component_work_plane(hosted.clone());
                }
            });
        }
        // A roof selected: which of its edges stand upright; a flat one's shape too.
        let shaping = matches!(self.tool, Tool::ModifySubElements | Tool::AddPoint | Tool::AddRemovePoint | Tool::AddSplitLine(_));
        if let Some(roof) = self.selected_roof()
            && (matches!(self.tool, Tool::Modify | Tool::RoofEdge { .. } | Tool::JoinRoofs) || shaping)
            && self.fascia_sel.is_none()
            && self.gutter_sel.is_none()
        {
            // Kept whole where the ribbon is narrow, Modify Roof beside it folding under its name.
            ribbon::kept(ui, msg!("Shape Editing"), |ui| {
                self.roof_edge_buttons(ui);
                if self.selected_shapeable().is_some() {
                    self.shape_tools(ui, roof);
                }
            });
        }
        // A ceiling selected: how its edges slope.
        if self.selected_ceiling().is_some() && matches!(self.tool, Tool::Modify | Tool::CeilingSlopes(_)) {
            panel(ui, msg!("Shape Editing"), |ui| {
                let on = matches!(self.tool, Tool::CeilingSlopes(_));
                if big_button(ui, Icon::SlopeArrow, msg!("Edit Slopes"), on, ceilingslopes::EDIT_SLOPES).clicked() {
                    self.edit_ceiling_slopes();
                }
            });
        }
        // Roofs selected: one of them run into another.
        let roofs = !self.selection.is_empty()
            && self.selection.iter().all(|id| matches!(self.session.model.elements.get(*id), Some(Element::Roof(_))));
        if roofs && matches!(self.tool, Tool::Modify | Tool::JoinRoofs) && self.fascia_sel.is_none() {
            let (join, unjoin) = (self.join_refused(), self.unjoin_refused());
            panel(ui, msg!("Modify Roof"), |ui| {
                let tip = msg!("Join Roofs: click the roof this one runs into; it ends where it meets that roof's top");
                let on = self.tool == Tool::JoinRoofs;
                let r = ui.add_enabled_ui(join.is_none(), |ui| big_button(ui, Icon::JoinRoofs, msg!("Join Roofs"), on, tip)).inner;
                if r.on_disabled_hover_text(join.as_deref().unwrap_or_default()).clicked() {
                    self.set_tool(Tool::JoinRoofs);
                }
                let tip = msg!("Unjoin Roofs: the roof is whole again, no longer ending at the other's top");
                let r = ui.add_enabled_ui(unjoin.is_none(), |ui| big_button(ui, Icon::UnjoinRoofs, msg!("Unjoin Roofs"), false, tip)).inner;
                if r.on_disabled_hover_text(unjoin.as_deref().unwrap_or_default()).clicked() {
                    self.unjoin_roof();
                }
            });
        }
        // A floor selected: its slope arrow, or its shape's points and split lines.
        if let Some(floor) = self.selected_floor()
            && matches!(
                self.tool,
                Tool::Modify
                    | Tool::SlopeArrow(_)
                    | Tool::ModifySubElements
                    | Tool::AddPoint
                    | Tool::AddRemovePoint
                    | Tool::AddSplitLine(_)
            )
        {
            panel(ui, "Shape Editing", |ui| {
                let tip = msg!("Slope Arrow: click its tail, then its head; the floor rises toward the head at the Options Bar's slope");
                if big_button(ui, Icon::SlopeArrow, "Slope Arrow", matches!(self.tool, Tool::SlopeArrow(_)), tip).clicked() {
                    self.set_tool(Tool::SlopeArrow(None));
                }
                self.shape_tools(ui, floor);
            });
        }
        // A toposolid selected: its top's points and split lines, as Revit's Modify | Toposolid. A sub-division's top is its
        // toposolid's, so it has none of its own.
        if let Some(ground) =
            self.selected_shapeable().filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Toposolid(_))))
            && (self.tool == Tool::Modify || shaping)
        {
            panel(ui, "Shape Editing", |ui| self.shape_tools(ui, ground));
            // What reads and grades its top, and what colours and measures it: the Site tab's, at hand while it is selected.
            panel(ui, msg!("Surface"), |ui| {
                self.surface_tools_button(ui, Some(ground), true);
                let tip = msg!(
                    "Terrain Analysis: colour the ground in this view by height, slope, aspect or cut and fill, show where rain water runs, and read how steep and how high the ground is, with its cut and fill"
                );
                self.terrain_analysis_button(ui, tip, false);
                self.excavate_button(ui, false);
            });
            panel(ui, msg!("Split"), |ui| {
                let tip = msg!(
                    "Split: cut the toposolid along a line drawn across its boundary, or cut an island out with a closed loop inside it"
                );
                if big_button(ui, Icon::Split, msg!("Split Toposolid"), false, tip).clicked() {
                    self.start_site_sketch(sketch::Of::SplitToposolid(ground));
                }
            });
        }
        // A toposurface selected: it is not edited, and ground to edit is made from it.
        if let Some(surface) = self.selected_toposurface().filter(|_| self.tool == Tool::Modify) {
            panel(ui, msg!("Toposurface"), |ui| {
                let tip = msg!(
                    "Create Toposolid: ground to edit, of the current toposolid type, with the toposurface's outline and points; the toposurface stays as it came"
                );
                if big_button(ui, Icon::Toposolid, msg!("Create Toposolid"), false, tip).clicked() {
                    self.create_toposolid_from(surface);
                }
            });
        }
        panel(ui, "Modify", |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for row in rows {
                    ui.horizontal(|ui| {
                        let taken = |tool: &Option<Tool>| {
                            !images
                                || matches!(
                                    tool,
                                    None | Some(Tool::Move(_) | Tool::Copy(_) | Tool::Rotate { .. } | Tool::Scale(_) | Tool::Mirror { .. })
                                )
                        };
                        for (icon, label, tip, tool, enabled) in row.iter().filter(|b| taken(&b.3)) {
                            let active = tool.as_ref().is_some_and(|t| on(t, &self.tool) && *t != Tool::Modify);
                            if ui.add_enabled_ui(*enabled, |ui| small_button(ui, *icon, label, active, tip)).inner.clicked() {
                                match tool {
                                    Some(t) => self.set_tool(t.clone()),
                                    None => self.delete(),
                                }
                            }
                        }
                    });
                }
            });
        });
        if images {
            self.mode_panel(ui);
            return;
        }
        // Detail elements of one view: Revit's Arrange panel, their place in the view's draw order. Kept whole while the
        // ribbon makes room, as View is: it comes and goes with the selection.
        if self.tool == Tool::Modify && self.arrangeable() {
            ribbon::kept(ui, msg!("Arrange"), |ui| {
                let tip = msg!("Bring to Front: draw the selected detail elements over every other one in the view");
                let r = big_button(ui, Icon::BringToFront, msg!("Bring to Front"), false, tip);
                if r.clicked() {
                    self.arrange("front");
                }
                ribbon::choices(ui, &r, false, |ui| {
                    if ui.button(t(msg!("Bring to Front"))).clicked() {
                        self.arrange("front");
                    }
                    if ui.button(t(msg!("Bring Forward"))).clicked() {
                        self.arrange("forward");
                    }
                });
                let tip = msg!("Send to Back: draw the selected detail elements under every other one in the view, still over the model");
                let r = big_button(ui, Icon::SendToBack, msg!("Send to Back"), false, tip);
                if r.clicked() {
                    self.arrange("back");
                }
                ribbon::choices(ui, &r, false, |ui| {
                    if ui.button(t(msg!("Send to Back"))).clicked() {
                        self.arrange("back");
                    }
                    if ui.button(t(msg!("Send Backward"))).clicked() {
                        self.arrange("backward");
                    }
                });
            });
        }
        panel(ui, "Phasing", |ui| {
            let tip = msg!("Demolish (DW): click an element to take it down in the view's phase; click it again to take it back");
            let on = self.graphic_view().is_some();
            if ui.add_enabled_ui(on, |ui| big_button(ui, Icon::Demolish, "Demolish", self.tool == Tool::Demolish, tip)).inner.clicked() {
                self.set_tool(Tool::Demolish);
            }
            let tip = msg!("Renovation Palette: the status new elements are drawn in, the selection's, and what the view shows");
            let shown = self.docking.shown(dock::Palette::Renovation);
            if big_button(ui, Icon::Phasing, "Renovation Palette", shown, tip).clicked() {
                self.show_palette(dock::Palette::Renovation, !shown);
            }
        });
        panel(ui, msg!("Geometry"), |ui| {
            let tip = msg!(
                "Cut Geometry (GU): pick an element, then the component whose voids cut it. Uncut Geometry restores the cut material."
            );
            let on = matches!(self.tool, Tool::CutGeometry { .. });
            let icon = if matches!(self.tool, Tool::CutGeometry { uncut: true, .. }) { Icon::UncutGeometry } else { Icon::CutGeometry };
            let r = big_button(ui, icon, msg!("Cut"), on, tip);
            ribbon::choices(ui, &r, false, |ui| {
                for (uncut, label) in [(false, msg!("Cut Geometry")), (true, msg!("Uncut Geometry"))] {
                    if ui.button(t(label)).clicked() {
                        self.set_tool(Tool::CutGeometry { uncut, target: None });
                    }
                }
            });
            let tip = msg!(
                "Join Geometry (JO): pick a wall, a floor, a roof or a ceiling, then another it meets, which it cuts; Switch Join Order flips which cuts which, and Unjoin Geometry takes the join back"
            );
            let mode = match self.tool {
                Tool::JoinGeometry { mode, .. } => Some(mode),
                _ => None,
            };
            let icon = match mode {
                Some(JoinMode::Switch) => Icon::SwitchJoinOrder,
                Some(JoinMode::Unjoin) => Icon::UnjoinGeometry,
                _ => Icon::JoinGeometry,
            };
            // "Join" is Co-Work's word too, for joining a session: geometry's has its own translation.
            let r = ribbon_button(ui, icon, msg!("geometry", "Join"), mode.is_some(), tip, "geometry", None);
            ribbon::choices(ui, &r, false, |ui| {
                let items = [
                    (JoinMode::Join, msg!("Join Geometry")),
                    (JoinMode::Switch, msg!("Switch Join Order")),
                    (JoinMode::Unjoin, msg!("Unjoin Geometry")),
                ];
                for (mode, label) in items {
                    if ui.button(t(label)).clicked() {
                        self.set_tool(Tool::JoinGeometry { mode, first: None });
                    }
                }
            });
            let tip =
                msg!("Paint (PT): lay a material, and its texture, over the face you click in the 3D view, a section or an elevation");
            if big_button(ui, Icon::Paint, "Paint", self.tool == Tool::Paint, tip).clicked() {
                self.set_tool(Tool::Paint);
            }
            let tip = msg!("Remove Paint: take the paint off the face you click in the 3D view, a section or an elevation");
            if big_button(ui, Icon::Unpaint, "Remove Paint", self.tool == Tool::Unpaint, tip).clicked() {
                self.set_tool(Tool::Unpaint);
            }
        });
        // A tool's own few choices fill the room the Modify tab's panels leave, after them.
        if !ribbon::listing() {
            self.tool_panels(ui);
        }
        self.mode_panel(ui);
    }

    /// The Options Bar: the contextual tab's name, then the tool's options.
    /// The Options Bar, while there's something on it (a contextual tab's name, a tool's options): a card floating over the
    /// view's top left, so the view never moves when it comes and goes, and taking the clicks that land on it.
    fn options_bar(&mut self, ctx: &Context) {
        if self.family_doc() {
            if !self.family_has_options() {
                self.options_rect = Rect::NOTHING;
                return;
            }
            let g = f32::from(style::gap());
            let view = self.view_rect;
            // On its own row under the tabs, which the view is drawn below.
            let top = self.work.top().max(self.tabs_foot - g + 4.0);
            let frame = style::card([false; 4]).inner_margin(Margin::symmetric(10, 3));
            let shown = Area::new(UiId::unique("family-options-bar"))
                .order(Order::Middle)
                .fixed_pos(pos2(view.left() + g, top + g))
                .show(ctx, |ui| frame.show(ui, |ui| self.family_options(ui)).inner);
            self.options_rect = if shown.inner { shown.response.rect } else { Rect::NOTHING };
            return;
        }
        // Nothing to set: Modify, and a level being picked for a paste.
        // Edit Group, a railing's Edit Hosts and a view edited on its sheet have their Finish there, whatever the tool.
        let mode = self.editing_group().is_some() || self.railing_hosts.is_some() || self.through.is_some();
        if self.context().is_none()
            && self.pipes_to_slope().is_empty()
            && self.box_selected().is_none()
            && matches!(self.tool, Tool::Modify | Tool::PickLevel)
            && self.note_edit.is_none()
            && !mode
        {
            self.options_rect = Rect::NOTHING;
            return;
        }
        // Over a schedule it would hide the controls of the grid, whose rows pick what a contextual tab is of; the ribbon names it.
        if matches!(self.tab_sheet(), Sheet::Schedule(_) | Sheet::Table(_)) && self.tool == Tool::Modify {
            self.options_rect = Rect::NOTHING;
            return;
        }
        let g = f32::from(style::gap());
        let view = self.view_rect;
        let frame = style::card([false; 4]).inner_margin(Margin::symmetric(10, 3));
        // Below the tabs where they float over the view.
        let top = view.top().max(self.tabs_foot - g + 4.0);
        let shown = Area::new(UiId::unique("options-bar")).order(Order::Middle).fixed_pos(pos2(view.left() + g, top + g)).show(ctx, |ui| {
            // Kept short of the view's zoom buttons on the right, as far as its fields wrap (a drop-down doesn't).
            ui.set_max_width((view.width() - 2.0 * g - 60.0).max(200.0));
            // The card only round something: a tool with no name and no options shows none.
            let mut card = frame.begin(ui);
            self.options(&mut card.content_ui);
            let something = card.content_ui.min_rect().width() >= 1.0;
            if something {
                card.end(ui);
            }
            something
        });
        self.options_rect = if shown.inner { shown.response.rect } else { Rect::NOTHING };
    }

    /// Where a view's navigation bar starts: at its top right, or under the Options Bar when that reaches over it.
    pub(crate) fn nav_corner(&self, view: Rect) -> Pos2 {
        let at = view.right_top() + vec2(-46.0, 14.0);
        // In the 3D view the house (or the triad in its place) stands left of the bar: the two go under the Options Bar where
        // it reaches over the house, too.
        let house = (self.sheet == Sheet::View3D).then(|| crate::view_house::rect(view, at)).flatten();
        match house {
            Some(h) => pos2(at.x, self.under_options(view, pos2(h.left(), at.y)).y),
            None => self.under_options(view, at),
        }
    }

    /// `at`, near the top of `view`, or under the Options Bar where the bar would cover it there.
    pub(crate) fn under_options(&self, view: Rect, at: Pos2) -> Pos2 {
        let o = self.options_rect;
        if view.contains(o.left_top()) && o.right() > at.x - 6.0 && o.bottom() + 6.0 > at.y {
            return pos2(at.x, o.bottom() + 6.0);
        }
        at
    }

    fn options(&mut self, ui: &mut Ui) {
        let mut fields = |ui: &mut Ui| {
            ui.set_min_height(24.0);
            // Finish and Cancel first, so they stand in one place whatever is sketched.
            self.mode_chips(ui);
            let mode = self.dimension_refs_edit.is_some().then(|| t("Edit Dimension References").to_string());
            if let Some(name) = mode.or_else(|| self.context())
                && (!style::archicad() || ui.available_width() > 760.)
            {
                // Painted: the tab already names it for screen readers. A tool with no green tab is named here alone.
                let font = FontId::proportional(13.0);
                let size = ui.painter().layout_no_wrap(name.clone(), font.clone(), pal().text).size();
                let (r, named) = ui.allocate_exact_size(size, Sense::hover());
                if self.context_tab().is_none() {
                    named.widget_info(|| WidgetInfo::labeled(Role::Label, true, &name));
                }
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, font, pal().text);
                ui.separator();
            }
            if self.note_edit.is_some() {
                self.note_options(ui);
                return;
            }
            if self.sketch.is_some() {
                let pending = self.outline_pending;
                self.sketch_options(ui);
                // Walls' Outline's own Options Bar stands alone until its DRAW.
                if !pending {
                    match self.tool {
                        Tool::SketchLine(_) => self.shape_options(ui),
                        Tool::Offset => self.offset_options(ui),
                        Tool::Move(_) | Tool::Copy(_) | Tool::Rotate { .. } | Tool::Mirror { .. } => self.transform_options(ui),
                        _ => {}
                    }
                }
                return;
            }
            match self.tool {
                Tool::Paste => self.paste_options(ui),
                Tool::Wall(_) => self.wall_options(ui),
                Tool::ReferencePlane(_) | Tool::Grid(_) | Tool::RoomSeparator(_) if self.profile != crate::style::Profile::Rev => {
                    self.datum_offset(ui);
                }
                Tool::SweepReturns { .. } => self.sweep_return_options(ui),
                Tool::Linework => self.linework_options(ui),
                Tool::DetailGroup => self.group_options(ui),
                Tool::ModelGroup => self.model_group_options(ui),
                Tool::RepeatingDetail(_) => {
                    self.group_options(ui);
                    let l = ui.label(t("Spacing:"));
                    ui.add(egui::TextEdit::singleline(&mut self.repeat_spacing).desired_width(70.0)).labelled_by(l.id);
                }
                Tool::Paint => {
                    let label = ui.label(t("Material:"));
                    let names: Vec<String> = self.session.model.materials.keys().cloned().collect();
                    let now = self.painting().unwrap_or_default();
                    if let Some(n) = properties::combo(ui, (0, "paint-material"), label.id, &now, &names) {
                        self.paint_material = n;
                    }
                }
                Tool::GraphicLegend => self.graphic_legend_options(ui),
                Tool::Column => {
                    if let Some(level) = self.plan_level() {
                        height_options(ui, &self.session.model, level, &mut self.column_top, &mut self.column_height, "column-top");
                    }
                }
                Tool::Run("curb", _) | Tool::CurbEdges(_) => self.curb_options(ui),
                Tool::Run(category, _) => self.run_options(ui, category),
                // A dimension being edited, or selected alone in a plan: what its witness lines' grips take, dragged over a wall.
                Tool::Modify if self.dimension_refs_edit.is_some() || self.witness_grips_shown() => self.prefer_options(ui),
                Tool::Modify => {
                    self.slope_options(ui);
                    self.box_options(ui);
                    // A wall selected alone: what the grips of its temporary dimensions take, dragged over another.
                    if self.wall_grips_shown() {
                        self.prefer_options(ui);
                    }
                    self.note_selected_options(ui);
                }
                Tool::Member(_) => self.member_options(ui),
                Tool::Truss(_) | Tool::TrussRun(_) => self.truss_options(ui),
                Tool::Stand(category) => self.stand_options(ui, category),
                Tool::Shaft(_) => {
                    if let Some(level) = self.plan_level() {
                        height_options(ui, &self.session.model, level, &mut self.shaft_top, &mut self.shaft_height, "shaft-top");
                    }
                }
                Tool::Mass(_) => {
                    if let Some(level) = self.plan_level() {
                        height_options(ui, &self.session.model, level, &mut self.mass_top, &mut self.mass_height, "mass-top");
                    }
                }
                Tool::Ceiling => {
                    let l = ui.label(t("Height Offset:"));
                    let hint = self.session.model.units.name();
                    ui.add(TextEdit::singleline(&mut self.ceiling_height).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                }
                Tool::Camera(_) => {
                    let hint = self.session.model.units.name();
                    let l = ui.label(t("Eye Height:"));
                    ui.add(TextEdit::singleline(&mut self.camera_eye_height).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    let l = ui.label(t("Target Height:"));
                    ui.add(TextEdit::singleline(&mut self.camera_target_height).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    let l = ui.label(t("Lens:"));
                    ui.add(TextEdit::singleline(&mut self.camera_lens).desired_width(48.0).hint_text("mm")).labelled_by(l.id);
                }
                Tool::CeilingSlopes(picked) => self.ceiling_slope_options(ui, picked),
                Tool::SlopeArrow(_) => {
                    let l = ui.label(t("Slope:"));
                    ui.add(TextEdit::singleline(&mut self.floor_slope).desired_width(48.0).hint_text("°")).labelled_by(l.id);
                }
                // Add Point along the surface as it is, an offset over it; or Absolute, an elevation above the level.
                Tool::AddPoint => {
                    ui.radio_value(&mut self.shape_along, true, t("Along Surface"));
                    ui.radio_value(&mut self.shape_along, false, t("Absolute"));
                    let hint = self.session.model.units.name();
                    if self.shape_along {
                        let l = ui.label(t("Offset from Surface:"));
                        ui.add(TextEdit::singleline(&mut self.shape_offset).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    } else {
                        let l = ui.label(t("Elevation:"));
                        ui.add(TextEdit::singleline(&mut self.shape_z).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                        self.elevation_base(ui);
                    }
                }
                // Site > Toposolid > By Points: each click's elevation (relative to the level, or absolute) and how the
                // outline is worked out from the points.
                Tool::ToposolidPoints { .. } => {
                    let l = ui.label(t("Elevation:"));
                    let hint = self.session.model.units.name();
                    ui.add(TextEdit::singleline(&mut self.site.points_elevation).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    ui.checkbox(&mut self.site.points_absolute, t("Absolute Elevation"))
                        .on_hover_text(t("Count the elevation from the project's zero instead of the plan's level"));
                    ui.separator();
                    ui.radio_value(&mut self.site.points_concave, false, t("Hull"))
                        .on_hover_text(t("The outline round the points is their convex hull"));
                    ui.radio_value(&mut self.site.points_concave, true, t("Concave")).on_hover_text(t(
                        "The outline follows hollows in the points, its edges no longer than 3 times their usual spacing",
                    ));
                }
                // Grade Between Points: the slope it grades at, when one is typed.
                Tool::Grade(..) | Tool::InterpolatePoint(..) => self.surface_options(ui),
                Tool::Excavate(..) => self.excavate_options(ui),
                // Shape Editing's Add or Remove Point: the elevation a click adds a point at.
                Tool::AddRemovePoint => {
                    let l = ui.label(t("Elevation:"));
                    let hint = self.session.model.units.name();
                    ui.add(TextEdit::singleline(&mut self.site.points_elevation).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    ui.checkbox(&mut self.site.points_absolute, t("Absolute Elevation"))
                        .on_hover_text(t("Count the elevation from the project's zero instead of the element's level"));
                }
                Tool::ModifySubElements => {
                    let l = ui.label(t("Elevation:"));
                    let hint = self.session.model.units.name();
                    let field = ui.add(TextEdit::singleline(&mut self.shape_z).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    // Under Modify Sub Elements, Enter sets the selection to it.
                    if self.tool == Tool::ModifySubElements && field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.shape_apply();
                    }
                    self.elevation_base(ui);
                }
                Tool::Stair(_) => {
                    use bimcraft_core::model::StairLine;
                    if let Some(level) = self.plan_level() {
                        height_options(ui, &self.session.model, level, &mut self.stair_top, &mut self.stair_height, "stair-top");
                        // Up past the level above, it can stand on each level on the way.
                        let m = &self.session.model;
                        let top = self.stair_top.unwrap_or(None).map(|t| m.elevation(t));
                        let above = m.level_above(level).map(|g| m.elevation(g));
                        if let (Some(top), Some(above)) = (top, above)
                            && top > above + 1.0
                        {
                            ui.checkbox(&mut self.stair_multistorey, t("Multistorey")).on_hover_text(t(
                                "Repeat the stair on every level on the way up, each storey with as many risers as its height needs",
                            ));
                        }
                    }
                    let lines = [(StairLine::Left, "Run: Left"), (StairLine::Centre, "Run: Center"), (StairLine::Right, "Run: Right")];
                    let l = ui.label(t("Location Line:"));
                    let now = lines.iter().find(|(k, _)| *k == self.stair_line).map_or("", |(_, s)| s);
                    ComboBox::from_id_salt("stair-location-line")
                        .selected_text(t(now))
                        .show_ui(ui, |ui| {
                            for (k, s) in lines {
                                ui.selectable_value(&mut self.stair_line, k, t(s));
                            }
                        })
                        .response
                        .labelled_by(l.id)
                        .on_hover_text(t("The line of the stair your clicks follow. It stays put when you change the width."));
                    let l = ui.label(t("Offset:"));
                    let hint = self.session.model.units.name();
                    ui.add(TextEdit::singleline(&mut self.stair_offset).desired_width(56.0).hint_text(hint)).labelled_by(l.id);
                    let l = ui.label(t("Width:"));
                    let hint = self.session.model.units.name();
                    ui.add(TextEdit::singleline(&mut self.stair_width).desired_width(64.0).hint_text(hint))
                        .labelled_by(l.id)
                        .on_hover_text(t(
                            "How wide the stair is. Change it between clicks to give the next flight or landing its own width.",
                        ));
                    // The riser and the tread: as typed, to match a drawing exactly; empty, as the rules say.
                    let m = &self.session.model;
                    let kind = self.types.get("stair").cloned().or_else(|| m.default_type("stair").map(String::from)).unwrap_or_default();
                    let rules = bimcraft_core::codes::limits_of(m, &kind).rules;
                    let l = ui.label(t("Riser:"));
                    ui.add(TextEdit::singleline(&mut self.stair_riser).desired_width(56.0).hint_text(m.length(rules.riser)))
                        .labelled_by(l.id)
                        .on_hover_text(t("The most a riser may be: the stair takes as many risers as it needs to stay under it. Leave it empty to follow the rules."));
                    let l = ui.label(t("Tread:"));
                    ui.add(TextEdit::singleline(&mut self.stair_tread).desired_width(56.0).hint_text(m.length(rules.going)))
                        .labelled_by(l.id)
                        .on_hover_text(t("How deep each tread is. Leave it empty to follow the rules."));
                    let l = ui.label(t("Winders:"));
                    let tip = t("How many winder treads turn a corner where two flights meet without a landing. 0 puts a landing there.");
                    ui.add(egui::DragValue::new(&mut self.stair_winders).range(0..=30)).labelled_by(l.id).on_hover_text(tip);
                    if self.stair_winders > 0 && !self.session.model.stair_rules().winders {
                        let code = t(&self.session.model.building_code().name).to_string();
                        ui.label(RichText::new(tf("Against {}", &[&code])).color(codes::OUTSIDE)).on_hover_text(t(
                            "This building code does not allow winders. The stair is still built, and marked outside the rules.",
                        ));
                    }
                    if self.stair_shape == StairShape::Spiral {
                        ui.checkbox(&mut self.stair_clockwise, t("Clockwise"));
                    }
                    ui.checkbox(&mut self.railings, t("Railings"));
                }
                Tool::Railing(ref pts) if pts.is_empty() => {
                    let names: Vec<String> = self.session.model.types.railing.keys().cloned().collect();
                    let mut pick = |label: &'static str, salt: &str, none: &'static str, tip: &'static str, now: &mut Option<String>| {
                        now.take_if(|n| !names.contains(n));
                        let l = ui.label(t(label));
                        let shown = now.clone().unwrap_or_else(|| t(none).to_string());
                        let combo = egui::ComboBox::from_id_salt(salt).selected_text(shown).height(400.0).show_ui(ui, |ui| {
                            ui.selectable_value(now, None, t(none));
                            for n in &names {
                                ui.selectable_value(now, Some(n.clone()), n);
                            }
                        });
                        combo.response.labelled_by(l.id).on_hover_text(t(tip));
                    };
                    pick(
                        msg!("Along a Wall:"),
                        "railing-wall-type",
                        msg!("The same type"),
                        msg!("The railing type for a side of the stair that runs along a wall. The type picked goes down the open side."),
                        &mut self.railing_wall,
                    );
                    pick(
                        msg!("Up the Middle:"),
                        "railing-middle-type",
                        msg!("No railing"),
                        msg!(
                            "The railing type up the middle of each flight, where the stair is so wide that the building code asks for one."
                        ),
                        &mut self.railing_middle,
                    );
                }
                Tool::Ramp(_) => {
                    if let Some(level) = self.plan_level() {
                        height_options(ui, &self.session.model, level, &mut self.ramp_top, &mut self.ramp_height, "ramp-top");
                    }
                    let hint = self.session.model.units.name();
                    let l = ui.label(t("Width:"));
                    ui.add(TextEdit::singleline(&mut self.ramp_width).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    let l = ui.label(t("Slope:"));
                    ui.add(TextEdit::singleline(&mut self.ramp_slope).desired_width(56.0))
                        .labelled_by(l.id)
                        .on_hover_text(t("The slope of the flight being drawn: change it between clicks for each flight its own"));
                    let was = self.slope_unit;
                    egui::ComboBox::from_id_salt("ramp-slope-unit").selected_text(t(self.slope_unit.label())).show_ui(ui, |ui| {
                        for u in SlopeUnit::ALL {
                            ui.selectable_value(&mut self.slope_unit, u, t(u.label()));
                        }
                    });
                    // The slope typed, written again in the unit picked.
                    if self.slope_unit != was
                        && let Some(p) = was.read(&self.ramp_slope)
                    {
                        self.ramp_slope = self.slope_unit.show(p);
                    }
                    if self.ramp_shape != RampShape::Circular {
                        let l = ui.label(t("Location Line:"));
                        use bimcraft_core::model::StairLine;
                        let lines = [(StairLine::Left, "Run: Left"), (StairLine::Centre, "Run: Center"), (StairLine::Right, "Run: Right")];
                        let now = lines.iter().find(|(x, _)| *x == self.ramp_line).map_or("", |(_, n)| n);
                        egui::ComboBox::from_id_salt("ramp-line")
                            .selected_text(t(now))
                            .show_ui(ui, |ui| {
                                for (x, n) in lines {
                                    ui.selectable_value(&mut self.ramp_line, x, t(n));
                                }
                            })
                            .response
                            .labelled_by(l.id);
                    }
                    if self.ramp_shape == RampShape::Circular {
                        ui.checkbox(&mut self.ramp_clockwise, t("Clockwise"));
                    }
                    ui.checkbox(&mut self.railings, t("Railings"));
                }
                Tool::Roof => {
                    let l = ui.label(t("Slope:"));
                    ui.add(
                        TextEdit::singleline(&mut self.roof_slope)
                            .desired_width(48.0)
                            .hint_text(crate::roof_edges::pitch_hint(self.session.model.units)),
                    )
                    .labelled_by(l.id);
                    let l = ui.label(t("Overhang:"));
                    let hint = self.session.model.units.name();
                    ui.add(TextEdit::singleline(&mut self.roof_overhang).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    ui.checkbox(&mut self.roof_gable, t("Gable"));
                }
                Tool::ExtrusionRoof(_) => {
                    let l = ui.label(t("Slope:"));
                    ui.add(
                        TextEdit::singleline(&mut self.roof_slope)
                            .desired_width(48.0)
                            .hint_text(crate::roof_edges::pitch_hint(self.session.model.units)),
                    )
                    .labelled_by(l.id);
                    ui.checkbox(&mut self.roof_shed, t("Shed"));
                }
                Tool::Dormer => {
                    let hint = self.session.model.units.name();
                    let l = ui.label(t("Width:"));
                    ui.add(TextEdit::singleline(&mut self.dormer_width).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    let l = ui.label(t("Height:"));
                    ui.add(TextEdit::singleline(&mut self.dormer_height).desired_width(64.0).hint_text(hint)).labelled_by(l.id);
                    let l = ui.label(t("Slope:"));
                    ui.add(
                        TextEdit::singleline(&mut self.roof_slope)
                            .desired_width(48.0)
                            .hint_text(crate::roof_edges::pitch_hint(self.session.model.units)),
                    )
                    .labelled_by(l.id);
                    ui.checkbox(&mut self.dormer_window, t("Window"));
                }
                Tool::DormerCut => self.dormer_cut_options(ui),
                Tool::AlignMaterial => self.align_material_options(ui),
                Tool::Level => self.level_options(ui),
                Tool::Move(_) | Tool::Copy(_) | Tool::Rotate { .. } | Tool::Mirror { .. } => self.transform_options(ui),
                Tool::Align(_) => {
                    ui.checkbox(&mut self.align_locks, t("Lock to the line picked"))
                        .on_hover_text(t("What Align lines up is locked there, and follows when what it is lined up with moves or turns."));
                }
                Tool::RotateNorth { .. } => self.rotate_north_options(ui),
                Tool::SpecifyPoint => {
                    if ui.button(t("Back to Coordinates")).clicked() {
                        self.stop_specify_pick();
                    }
                }
                Tool::ExportRegion(_) => {
                    if ui.button(t("Back to Export")).clicked() {
                        self.set_tool(Tool::Modify);
                    }
                }
                Tool::Tag | Tool::MaterialTag | Tool::Keynote => {
                    use bimcraft_core::model::TagOrientation;
                    let names = [
                        (None, msg!("By Type")),
                        (Some(TagOrientation::Horizontal), msg!("Horizontal")),
                        (Some(TagOrientation::Vertical), msg!("Vertical")),
                        (Some(TagOrientation::Model), msg!("Model")),
                    ];
                    let shown = names.iter().find(|(o, _)| *o == self.tag_orientation).map_or("", |(_, n)| *n);
                    if self.tool == Tool::Keynote {
                        self.keynote_options(ui);
                        ui.separator();
                    }
                    let l = ui.label(t("Orientation:"));
                    egui::ComboBox::from_id_salt("tag-orientation")
                        .selected_text(t(shown))
                        .show_ui(ui, |ui| {
                            for (o, n) in names {
                                ui.selectable_value(&mut self.tag_orientation, o, t(n));
                            }
                        })
                        .response
                        .labelled_by(l.id);
                    // Each setting apart from the next, as the Dimension tool's Prefer and Place.
                    // A material's always has a leader, and says what its type does.
                    if self.tool == Tool::Tag {
                        ui.separator();
                        ui.checkbox(&mut self.tag_leader, t("Leader"));
                        ui.separator();
                        let l = ui.label(t("Label:"));
                        ui.add(
                            TextEdit::singleline(&mut self.tag_label).desired_width(160.0).hint_text(t("a field, such as Type or Height")),
                        )
                        .labelled_by(l.id);
                    }
                }
                Tool::Section(_) => self.section_options(ui),
                Tool::DetailView(_) => {
                    ui.checkbox(&mut self.drawing.detail_reference, t("Reference a drafting view"));
                    if self.drawing.detail_reference {
                        let views: Vec<String> = {
                            let m = &self.session.model;
                            m.rare("drafting")
                                .into_iter()
                                .filter_map(|id| match m.elements.get(id) {
                                    Some(Element::DraftingView(v)) => Some(v.name.clone()),
                                    _ => None,
                                })
                                .collect()
                        };
                        if views.is_empty() {
                            ui.label(t("No drafting views yet: make one with View > Create > Drafting View."));
                        } else {
                            if self.drawing.detail_target.is_empty() {
                                self.drawing.detail_target = views[0].clone();
                            }
                            let shown = self.drawing.detail_target.clone();
                            egui::ComboBox::from_id_salt("callout-drafting").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                                for name in &views {
                                    if ui.selectable_label(&self.drawing.detail_target == name, name).clicked() {
                                        self.drawing.detail_target = name.clone();
                                    }
                                }
                            });
                        }
                        // The callout's number is its own, even when its name is the drafting view's.
                        let l = ui.label(t("Number:"));
                        ui.add(egui::TextEdit::singleline(&mut self.drawing.detail_number).desired_width(70.0)).labelled_by(l.id);
                    } else {
                        let l = ui.label(t("Scale 1:"));
                        ui.add(egui::TextEdit::singleline(&mut self.drawing.detail_scale).desired_width(48.0)).labelled_by(l.id);
                        let l = ui.label(t("Name:"));
                        ui.add(egui::TextEdit::singleline(&mut self.drawing.detail_name).desired_width(180.0)).labelled_by(l.id);
                        let l = ui.label(t("Number:"));
                        ui.add(egui::TextEdit::singleline(&mut self.drawing.detail_number).desired_width(70.0)).labelled_by(l.id);
                    }
                }
                Tool::Room => self.room_options(ui),
                Tool::DetailLine(_) => self.line_style_options(ui),
                Tool::Area => self.area_options(ui),
                Tool::AreaWalls => self.area_walls_options(ui),
                // Between endpoints: as the cursor lies, aligned, horizontal or vertical (Space steps them).
                Tool::Dimension(mode, _) => {
                    self.prefer_options(ui);
                    ui.separator();
                    ui.label(t("Place:"));
                    for (m, label) in [
                        (DimMode::Auto, msg!("Auto")),
                        (DimMode::Aligned, msg!("Aligned")),
                        (DimMode::Horizontal, msg!("Horizontal")),
                        (DimMode::Vertical, msg!("Vertical")),
                    ] {
                        if ui.selectable_label(mode == m, t(label)).clicked()
                            && let Tool::Dimension(now, _) = &mut self.tool
                        {
                            *now = m;
                        }
                    }
                }
                // The text is there already.
                Tool::Text if self.note_action.is_some() => {
                    ui.label(t(self.note_action.map_or("", notes::Placement::label)));
                }
                Tool::Text => {
                    let l = ui.label(t("Text:"));
                    ui.add(TextEdit::singleline(&mut self.note_text).desired_width(240.0).hint_text(t("what the note says")))
                        .labelled_by(l.id);
                    if ui.checkbox(&mut self.note_leader, t("Leader")).changed() {
                        self.note_arrow = None;
                    }
                    if self.note_leader {
                        notes::leader_type(ui, &mut self.note_leader_kind);
                    }
                }
                Tool::Attach => {
                    ui.label(t("Attach Wall:"));
                    if ui.selectable_label(!self.attach_base, t("Top")).clicked() {
                        self.attach_base = false;
                    }
                    if ui.selectable_label(self.attach_base, t("Base")).clicked() {
                        self.attach_base = true;
                    }
                }
                Tool::WallSweep => self.sweep_options(ui),
                Tool::WallReveal => self.reveal_options(ui),
                Tool::Fascia => self.fascia_options(ui),
                Tool::Offset => self.offset_options(ui),
                Tool::Component => self.component_options(ui),
                _ => {}
            }
        };
        // The Info Box already scrolls horizontally. Other workspaces wrap before the zoom controls.
        if style::archicad() {
            fields(ui);
        } else {
            ui.horizontal_wrapped(fields);
        }
    }

    /// The reference planes of the project a work plane-based family may be placed on, by name (unnamed ones by id).
    fn placement_planes(&self) -> Vec<(bimcraft_core::ids::Guid, String)> {
        let m = &self.session.model;
        m.rare("refplane")
            .into_iter()
            .filter_map(|id| match m.elements.get(id) {
                Some(bimcraft_core::model::Element::RefPlane(p)) => {
                    let name = if p.name.is_empty() { id.to_string() } else { p.name.clone() };
                    Some((m.guid(id), format!("{} : {name}", t("Reference Plane"))))
                }
                _ => None,
            })
            .collect()
    }

    /// Whether the family the Component tool places is work plane-based.
    pub(crate) fn placing_on_work_plane(&self) -> bool {
        self.placing().is_some_and(|(f, _)| self.session.model.families.get(&f).is_some_and(|f| f.work_plane_based))
    }

    /// Whether the Component tool places its family on the face clicked: a work plane-based one, with Place on Face.
    pub(crate) fn placing_on_a_face(&self) -> bool {
        matches!(self.tool, Tool::Component) && self.place_on_face && self.placing_on_work_plane()
    }

    /// The Options Bar's Prefer: which of a wall's lines a click over it measures to, while a dimension is made and while its
    /// references are edited.
    fn prefer_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Prefer:"));
        let mut prefer = self.dim_prefer;
        ComboBox::from_id_salt("dimension-prefer")
            .selected_text(t(prefer.label()))
            .width(130.0)
            .show_ui(ui, |ui| {
                for p in bimcraft_core::dims::Prefer::ALL {
                    ui.selectable_value(&mut prefer, p, t(p.label()));
                }
            })
            .response
            .labelled_by(l.id)
            .on_hover_text(t("The line of a wall a click anywhere over it measures to. Tab steps to its other lines: its faces, \
                 its core's and its layers'. With a dimension or a wall selected, it is what a witness line's grip dragged over a wall takes."));
        self.dim_prefer = prefer;
    }

    /// The Graphic Legend tool's Options Bar: the door or window category and the type placed in a drafting view.
    fn graphic_legend_options(&mut self, ui: &mut Ui) {
        let categories = [("door", lang::category("door", false)), ("window", lang::category("window", false))];
        let now_cat = if self.graphic_legend_category == "window" { "window" } else { "door" };
        let names: Vec<String> = categories.iter().map(|(_, n)| n.clone()).collect();
        let now_name = categories.iter().find(|(k, _)| *k == now_cat).map_or_else(String::new, |(_, n)| n.clone());
        let l = ui.label(t("Category:"));
        if let Some(picked) = properties::combo_narrow(ui, (0, "graphic-legend-category"), l.id, &now_name, &names) {
            self.graphic_legend_category = categories.iter().find(|(_, n)| *n == picked).map_or("door", |(k, _)| *k).to_string();
            self.graphic_legend_type = None;
        }
        let labels: Vec<String> =
            bimcraft_core::table::opening_types(&self.session.model, &self.graphic_legend_category).into_iter().map(|e| e.label).collect();
        let default = bimcraft_core::table::default_graphic_legend_type(&self.session.model, &self.graphic_legend_category);
        let current = self.graphic_legend_type.clone().filter(|n| labels.contains(n)).or(default);
        if let Some(cur) = &current {
            self.graphic_legend_type = Some(cur.clone());
        }
        let l = ui.label(t("Type:"));
        if let Some(cur) = current {
            if let Some(picked) = properties::combo_narrow(ui, (0, "graphic-legend-type"), l.id, &cur, &labels) {
                self.graphic_legend_type = Some(picked);
            }
        } else {
            ui.label(t("No door or window types in the project."));
        }
    }

    /// The Component tool's Options Bar, for a work plane-based family: Place on Work Plane, its Placement Plane (the view's
    /// level or a reference plane of the project) and Rotate after placement.
    fn component_options(&mut self, ui: &mut Ui) {
        // A sprinkler stands on what is under it: what it throws is all there is to say.
        if self.placing_sprinkler() {
            self.sprinkler_options(ui);
            return;
        }
        if self.placing_valve() {
            self.valve_options(ui);
            return;
        }
        // A line-based detail item is turned by its two clicks: nothing to rotate after.
        if self.placing_line_based().is_some() {
            return;
        }
        // A plant that grows: how old it is drawn, or how tall it is planted.
        self.planting_options(ui);
        // Where the project has ground: whether what is placed over it stands on it, or on the level.
        let ground = self.session.model.rare("toposolid").into_iter().next().is_some();
        if ground {
            ui.checkbox(&mut self.place_on_ground, t("Place on Toposolid"))
                .on_hover_text(t("Over the level's toposolid, a component stands on its top and follows it; off, it stands on the level"));
        }
        if !self.placing_on_work_plane() {
            ui.checkbox(&mut self.rotate_after, t("Rotate after placement"));
            return;
        }
        if ui.selectable_label(!self.place_on_face, t("Place on Work Plane")).clicked() {
            self.place_on_face = false;
        }
        if ui.selectable_label(self.place_on_face, t("Place on Face")).clicked() {
            self.place_on_face = true;
        }
        if self.place_on_face {
            // Rotate doesn't turn it in a section or an elevation.
            if !matches!(self.sheet, Sheet::Section(_)) {
                ui.checkbox(&mut self.rotate_after, t("Rotate after placement"));
            }
            return;
        }
        let level = self.plan_level().and_then(|l| self.session.model.level(l).map(|l| l.name.clone())).unwrap_or_default();
        let on_level = format!("{} : {level}", t("Level"));
        let planes = self.placement_planes();
        let now = self.placement_plane.and_then(|g| planes.iter().find(|(p, _)| *p == g)).map_or(on_level.clone(), |(_, n)| n.clone());
        let names: Vec<String> = std::iter::once(on_level).chain(planes.iter().map(|(_, n)| n.clone())).collect();
        let l = ui.label(t("Placement Plane:"));
        if let Some(n) = properties::combo(ui, (0, "placement-plane"), l.id, &now, &names) {
            self.placement_plane = planes.iter().find(|(_, name)| *name == n).map(|(g, _)| *g);
        }
        ui.checkbox(&mut self.rotate_after, t("Rotate after placement"));
    }

    /// A component placed with `params` (and its Placement Plane, for a work plane-based family placed in plan at height
    /// `z`): with Rotate after placement, it is selected and Rotate starts about its point.
    pub(crate) fn place_component(&mut self, mut params: Value, z: f64) {
        // A sprinkler or an irrigation valve finds the ground, the floor or the pipe under it itself.
        if self.placing_sprinkler() || self.placing_valve() {
            self.place_made(params);
            return;
        }
        // On the ground: where the highest thing under the point is the level's toposolid, hosted on its top.
        if self.place_on_ground && matches!(self.sheet, Sheet::Plan(_)) && !(self.placing_on_work_plane() && self.place_on_face) {
            let m = &self.session.model;
            let at = params["at"].as_array().and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
            let found = self.plan_level().zip(at).and_then(|(l, q)| m.face_in_plan(l, q, false));
            // A plant with nothing of the plan's level under it stands on the ground there, whichever level that is on.
            let found = found.or_else(|| at.filter(|_| self.placing_planting()).and_then(|q| m.ground_in_plan(q)));
            if let Some((id, face)) = found.filter(|(id, _)| matches!(m.elements.get(*id), Some(Element::Toposolid(_)))) {
                self.place_hosted(params, id, face);
                return;
            }
        }
        if self.placing_on_work_plane() && self.place_on_face {
            // On the face under the point: a ceiling plan's ceiling, a plan's floor or roof.
            let at = params["at"].as_array().and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
            let ceiling = matches!(self.sheet, Sheet::Ceiling(_));
            let m = &self.session.model;
            let found = self.plan_level().zip(at).and_then(|(l, q)| m.face_in_plan(l, q, ceiling));
            let Some((id, face)) = found.or_else(|| at.filter(|_| !ceiling).and_then(|q| m.ground_in_plan(q))) else {
                let text = if ceiling {
                    t("There's no ceiling here to place it on.")
                } else {
                    t("There's no floor, roof or toposolid here to place it on.")
                };
                self.status = Status { text: text.into(), error: true, folders: Vec::new() };
                return;
            };
            self.place_hosted(params, id, face);
            return;
        }
        if self.placing_on_work_plane()
            && let Some(g) = self.placement_plane.filter(|g| self.placement_planes().iter().any(|(p, _)| p == g))
        {
            // On the plane: a plan point taken straight onto it; an upright plane's, along its normal from the view's height.
            let upright = matches!(self.session.model.elements.get(g), Some(bimcraft_core::model::Element::RefPlane(p)) if p.upright());
            if upright && let Some([x, y]) = params["at"].as_array().map(|a| [a[0].clone(), a[1].clone()]) {
                params["at"] = json!([x, y, z]);
            }
            params["host"] = json!({"plane": g});
            if let Some(o) = params.as_object_mut() {
                o.remove("offset");
            }
        }
        self.place_made(params);
    }

    /// Whether the Component tool places a family of the Planting category.
    fn placing_planting(&self) -> bool {
        let m = &self.session.model;
        self.placing().is_some_and(|(f, _)| m.families.get(&f).is_some_and(|f| f.category == bimcraft_core::family::Category::Planting))
    }

    /// A component placed with `params` on face `face` of element `id`, which its height and its level then come from.
    fn place_hosted(&mut self, mut params: Value, id: Id, face: bimcraft_core::model::FaceRole) {
        params["host"] = json!({"face": {"element": id, "face": face.name()}});
        if let Some(o) = params.as_object_mut() {
            o.remove("offset");
            o.remove("level");
        }
        self.place_made(params);
    }

    /// A component placed with `params` in the 3D view on `ground`, the toposolid clicked: standing on its top, and following
    /// it, unless Place on Toposolid is off. Whether it was placed so.
    pub(crate) fn place_on_the_ground(&mut self, params: &Value, ground: Option<Id>) -> bool {
        let Some(id) = ground.filter(|_| self.place_on_ground) else { return false };
        self.place_hosted(params.clone(), id, bimcraft_core::model::FaceRole::Top);
        true
    }

    /// Place on Face in the 3D view: the component on face `face` of element `id`, at point `at` there.
    pub(crate) fn place_component_on_face(&mut self, id: Id, face: bimcraft_core::model::FaceRole, at: [f64; 3]) {
        let Some((family, ty)) = self.placing() else { return };
        let params = json!({"family": family, "type": ty, "at": at.map(|v| (v * 1e3).round() / 1e3 + 0.0),
                            "angle": self.component_angle, "host": {"face": {"element": id, "face": face.name()}}});
        self.place_made(params);
    }

    /// `component` run with `params`; with Rotate after placement, what it made is selected and Rotate starts about it.
    fn place_made(&mut self, params: Value) {
        if self.placing_sprinkler() {
            if let Some(params) = self.sprinkler_params(params) {
                self.run("sprinkler", params);
            }
            return;
        }
        if self.placing_valve() {
            if let Some(params) = self.valve_params(params) {
                self.run("valve", params);
            }
            return;
        }
        let Some(params) = self.plant_params(params) else { return };
        let at = params["at"].as_array().and_then(|a| Some(P2(a.first()?.as_f64()?, a.get(1)?.as_f64()?)));
        let Some(made) = self.run("component", params) else { return };
        if self.rotate_after
            && !matches!(self.sheet, Sheet::Section(_))
            && let (Some(id), Some(at)) = (made["id"].as_u64(), at)
        {
            self.selection = vec![id];
            self.set_tool(Tool::Rotate { centre: at, start: None, place: false });
            if let Tool::Rotate { centre, .. } = &mut self.tool {
                *centre = at;
            }
        }
    }

    /// Offset's Options Bar: the distance, and Copy.
    fn offset_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Offset:"));
        let hint = self.session.model.units.name();
        ui.add(TextEdit::singleline(&mut self.offset).desired_width(70.0).hint_text(hint)).labelled_by(l.id);
        ui.checkbox(&mut self.offset_copy, t("Copy"));
    }

    fn wall_options(&mut self, ui: &mut Ui) {
        let Some(level) = self.plan_level() else { return };
        height_options(ui, &self.session.model, level, &mut self.wall_top, &mut self.wall_height, "wall-top");
        let l = ui.label(t("Location Line:"));
        let now = self.wall_location;
        let c = ComboBox::from_id_salt("wall-location").selected_text(t(now.label())).width(150.0).show_ui(ui, |ui| {
            for loc in Location::ALL {
                if ui.selectable_label(loc == now, t(loc.label())).clicked() {
                    self.wall_location = loc;
                }
            }
        });
        c.response.labelled_by(l.id);
        if self.shape().chains() {
            ui.checkbox(&mut self.chain, t("Chain"));
        }
        self.shape_options(ui);
    }

    /// Move's, Copy's, Rotate's and Mirror's Options Bar, on the selection or on a sketch's picked lines alike.
    fn transform_options(&mut self, ui: &mut Ui) {
        match self.tool {
            Tool::Move(_) => {
                ui.checkbox(&mut self.constrain, t("Constrain"));
            }
            Tool::Copy(_) => {
                ui.checkbox(&mut self.constrain, t("Constrain"));
                ui.checkbox(&mut self.multiple, t("Multiple"));
            }
            Tool::Rotate { .. } => self.rotate_options(ui),
            Tool::Mirror { .. } => {
                ui.checkbox(&mut self.mirror_copy, t("Copy"));
            }
            _ => {}
        }
    }

    /// Rotate's Options Bar: an angle to type (Enter turns by it), Place Centre, and Copy.
    fn rotate_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Angle:"));
        let r = ui.add(TextEdit::singleline(&mut self.angle).desired_width(60.0).hint_text("°")).labelled_by(l.id);
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            match (self.angle.trim().parse::<f64>(), &self.tool) {
                (Ok(a), &Tool::Rotate { centre, .. }) if a.is_finite() => self.turn(centre, a),
                _ => {
                    self.status =
                        Status { text: tf("rotate: `{}` is not an angle in degrees", &[&self.angle]), error: true, folders: Vec::new() }
                }
            }
        }
        if ui.button(t("Place Centre")).clicked()
            && let Tool::Rotate { place, .. } = &mut self.tool
        {
            *place = true;
        }
        // A viewport is never copied: on a sheet the box has nothing to do.
        let on_sheet = matches!(self.sheet, Sheet::Paper(_));
        ui.add_enabled_ui(!on_sheet, |ui| {
            ui.checkbox(&mut self.rotate_copy, t("Copy"));
        });
    }

    /// Rotate Project North's Options Bar: an angle to type (Enter turns by it), Align with True North (by the active
    /// location's angle), and Place Centre.
    fn rotate_north_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Angle:"));
        let r = ui.add(TextEdit::singleline(&mut self.angle).desired_width(60.0).hint_text("°")).labelled_by(l.id);
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            match (self.angle.trim().parse::<f64>(), &self.tool) {
                (Ok(a), &Tool::RotateNorth { centre, .. }) if a.is_finite() => self.rotate_project_north(Some(a), Some(centre)),
                _ => {
                    self.status =
                        Status { text: tf("rotate: `{}` is not an angle in degrees", &[&self.angle]), error: true, folders: Vec::new() }
                }
            }
        }
        let angle = self.session.model.site().rotation;
        let align = tf("Align with True North ({}°)", &[&format!("{angle:.3}")]);
        if ui.add_enabled(angle.abs() > 1e-9, egui::Button::new(align)).clicked()
            && let &Tool::RotateNorth { centre, .. } = &self.tool
        {
            self.rotate_project_north(None, Some(centre));
        }
        if ui.button(t("Place Centre")).clicked()
            && let Tool::RotateNorth { place, .. } = &mut self.tool
        {
            *place = true;
        }
    }

    fn level_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Elevation"));
        ui.add(TextEdit::singleline(&mut self.new_level.0).desired_width(80.0)).labelled_by(l.id);
        let l = ui.label(t("Name"));
        ui.add(TextEdit::singleline(&mut self.new_level.1).hint_text(t("the next free name")).desired_width(140.0)).labelled_by(l.id);
        if ui.add(crate::popup::primary(t("Create"))).clicked() {
            match self.session.model.units.parse(&self.new_level.0) {
                Some(elevation) => {
                    let mut p = json!({"elevation": elevation});
                    if !self.new_level.1.trim().is_empty() {
                        p["name"] = json!(self.new_level.1.trim());
                    }
                    if self.run("level", p).is_some() {
                        self.tool = Tool::Modify;
                    }
                }
                None => {
                    self.status =
                        Status { text: tf("level: `{}` is not an elevation", &[&self.new_level.0]), error: true, folders: Vec::new() }
                }
            }
        }
    }

    // ---------- the bottom: status bar, warnings ----------

    /// What the tool wants next, in the status bar as Revit puts it.
    fn prompt(&self) -> &'static str {
        if self.roof_edge_edit.is_some() {
            return msg!("Edit roof pitches: click an eave; Ctrl/Command-click toggles edges. Apply pitches commits; Escape cancels.");
        }
        if let Some(hint) = self.family_prompt() {
            return hint;
        }
        if let Some(hint) = self.sketch_prompt() {
            return hint;
        }
        if let Some(hint) = self.railing_hosts_prompt() {
            return hint;
        }
        if self.through.is_some() && self.tool == Tool::Modify && self.editing_group().is_none() {
            return match self.sheet {
                Sheet::Table(_) => msg!("Editing this schedule on its sheet: click a cell and type. Double click outside it to finish."),
                _ => msg!(
                    "Editing this view on its sheet: click to select, Tab for what's underneath, drag to box or to move. Double click outside it to finish."
                ),
            };
        }
        match self.group_pick() {
            Some(groups::GroupPick::Add) if self.tool == Tool::Modify => {
                return msg!("Add to Group: click a greyed element, or drag a box, to add it to the group. Esc or Add again stops.");
            }
            Some(groups::GroupPick::Remove) if self.tool == Tool::Modify => {
                return msg!("Remove from Group: click a member, or drag a box, to take it out of the group. Esc or Remove again stops.");
            }
            _ if self.editing_group().is_some() && self.tool == Tool::Modify => {
                return msg!(
                    "Edit Group: only the group's members can be picked and changed; the rest is greyed. Finish Edit Group keeps it."
                );
            }
            _ => {}
        }
        if self.picking_pattern_lines() {
            return msg!("Select fill pattern lines then press Enter");
        }
        if let Some(elsewhere) = self.tool_elsewhere(self.sheet) {
            return elsewhere;
        }
        match self.tool {
            Tool::PatternCorner(None) => return msg!("Click on Bottom Left Corner"),
            Tool::PatternCorner(Some(_)) => return msg!("Click on Top Right Corner"),
            _ => {}
        }
        if self.note_edit.is_some() {
            return msg!("Type the note. Enter or a click outside it finishes; Shift+Enter starts a line.");
        }
        if let (Tool::Text, Some(action)) = (&self.tool, self.note_action) {
            return action.hint();
        }
        match (self.sheet, &self.tool) {
            (Sheet::View3D, Tool::Modify) => {
                return msg!(
                    "Click to select, drag a box to select several. Shift and the middle button orbit, the middle button pans, the wheel zooms. Alt (Option on a Mac) and the left button stand in for the middle one."
                );
            }
            (Sheet::Paper(_), Tool::Modify) => {
                return msg!("Click a view on the sheet to select it, drag it to move it, double-click it to edit it here.");
            }
            (Sheet::Section(_), Tool::Modify) => {
                return msg!("Click to select what the view cuts or sees; the middle button pans, the wheel zooms.");
            }
            (Sheet::Section(_), Tool::Level) => {
                return msg!("Click where the new level goes, or type its elevation in the Options Bar, then Create.");
            }
            (Sheet::Paper(_), Tool::Level) => {
                return msg!("Type the new level's elevation in the Options Bar, then Create.");
            }
            (Sheet::Section(_) | Sheet::Paper(_), Tool::Text) => {
                return msg!("Type the note in the Options Bar, then click where it goes.");
            }
            (Sheet::Section(_) | Sheet::Paper(_), Tool::Component) if self.placing_annotation().is_some() => {
                return msg!("Click where the annotation symbol goes.");
            }
            (Sheet::Section(_), Tool::Component) if self.placing_line_based().is_some() => {
                return if self.detail_start.is_some() {
                    msg!("Click where the detail item ends: it stretches from its start to here.")
                } else {
                    msg!("Click where the detail item starts, then where it ends.")
                };
            }
            (Sheet::Section(_), Tool::Component) if self.placing_detail_item().is_some() => {
                return msg!("Click where the detail item goes: it is drawn at its size in the building.");
            }
            (Sheet::Section(_), Tool::Spot) => return msg!("Click a point to mark its height."),
            (Sheet::Section(_), Tool::Tag) => {
                return msg!("Click an element the view sees to tag it here, its tag where you click, with the field in Label.");
            }
            (Sheet::Section(_), Tool::Dimension(..)) => {
                return msg!(
                    "Pick levels, perpendicular grids, detail lines or the lines of what this view shows, then click to place the dimension. Tab steps on through a wall's lines and into the parts of a door, a window or a component."
                );
            }
            (Sheet::Section(_), Tool::Move(_)) if self.picked_pattern().is_some() => {}
            (Sheet::Section(_), Tool::Move(_)) => {
                return msg!(
                    "Pick a base and destination in this view. Move supports its annotations, straight-wall openings, unhosted components and model groups (along the view)."
                );
            }
            (Sheet::Section(_), Tool::Align(None)) => {
                return msg!("Pick an edge, a level, a grid, a roof's slope or a pattern's line to line a pattern up with.");
            }
            (Sheet::Section(_), Tool::Align(Some(_))) => {
                return msg!("Pick a line of a wall's or a roof's pattern: the whole pattern turns and moves onto the reference.");
            }
            // Shape Editing works on the floor's top in the 3D view too.
            (Sheet::View3D, Tool::ModifySubElements) => {
                return msg!(
                    "Click a point, a corner or an edge to select it (Shift adds), then type its height or drag its arrows; Delete removes it."
                );
            }
            (Sheet::View3D, Tool::Measure(_)) => {
                return msg!(
                    "Click points along what to measure: each length and the total read beside them. Click the first point again to close it and read its area; Enter ends the chain, Esc clears it."
                );
            }
            (_, Tool::Paste) if self.paste_multiple => {
                return msg!("Click where the pasted elements go, as many times as you need. Enter or Esc finishes.");
            }
            (Sheet::View3D, Tool::Paste) => return msg!("Click on the work plane where the pasted elements go. Esc cancels."),
            (Sheet::View3D | Sheet::Section(_), Tool::WallSweep) => {
                return msg!("Point to a wall: the sweep follows the cursor on the face it is on, halftone. Click to place it; Esc ends.");
            }
            (Sheet::View3D | Sheet::Section(_), Tool::WallReveal) => {
                return msg!(
                    "Point to a wall: the groove lights up where a click would cut it. Click off the walls or press Esc to finish."
                );
            }
            (Sheet::View3D | Sheet::Section(_), Tool::Fascia) => {
                return msg!(
                    "Point to a roof's eave or gable: the edge nearest the cursor lights (its underside or its top). Click to hang a fascia from it, click one that has it to take it off; Esc ends."
                );
            }
            (Sheet::View3D, Tool::DormerCut) => return self.dormer_cut_prompt(),
            (_, Tool::AlignMaterial) => return self.align_material_prompt(),
            (Sheet::View3D | Sheet::Section(_), Tool::Gutter) => {
                return msg!(
                    "Point to a roof's eave edge or a fascia's edge: it lights where the gutter will hang. Click to add it, click one that has it to take it off; Esc ends."
                );
            }
            (Sheet::View3D | Sheet::Section(_), Tool::Downspout) => {
                return msg!("Point to a gutter: the line its downspout will run down lights. Click to place it; Esc ends.");
            }
            (Sheet::View3D, Tool::Door | Tool::Window) => {
                return msg!("Point at a wall: the opening shows where a click puts it. Space flips it; Esc stops.");
            }
            (Sheet::Section(_), Tool::Door) => {
                return msg!(
                    "Point at a wall that faces the view: the door shows on the story under the cursor. Click to place it; Space flips it; Esc stops."
                );
            }
            (Sheet::Section(_), Tool::Window) => {
                return msg!(
                    "Point at a wall that faces the view: the window follows the cursor, and lines up with the heads and sills near it. Click to place it; Space flips it; Esc stops."
                );
            }
            (Sheet::Section(_), Tool::Component) if self.placing_on_a_face() => {
                return msg!("Click the face of a wall, a floor, a ceiling or a roof to place it there.");
            }
            (Sheet::View3D, Tool::Move(None) | Tool::Copy(None)) => {
                return msg!("Click the base point on the model. Turned to a side with the triad, points go up and down as well as along.");
            }
            (Sheet::View3D, Tool::Move(Some(_)) | Tool::Copy(Some(_))) => {
                return msg!("Click where the base point goes: the selection shows where it would stand.");
            }
            (Sheet::View3D, Tool::Rotate { start: None, .. }) => {
                return msg!("Click the start of the angle on the model, about the centre shown.");
            }
            (Sheet::View3D, Tool::Rotate { .. }) => return msg!("Click the end of the angle: the selection shows how it would turn."),
            (Sheet::View3D, Tool::Mirror { draw: false, .. }) => return msg!("Click a wall, a line or a grid to mirror about."),
            (Sheet::View3D, Tool::Mirror { start: None, .. }) => return msg!("Click the mirror axis's first point on the model."),
            (Sheet::View3D, Tool::Mirror { .. }) => return msg!("Click its second point: the selection shows how it would mirror."),
            (Sheet::View3D, Tool::Level) => {
                return msg!(
                    "Click where the new level goes: at the height of what is under the cursor, or, turned to a side with the triad, anywhere."
                );
            }
            _ => {}
        }
        if matches!(self.target(), Some(draw::Target::Detail | draw::Target::Wall))
            && let Some(prompt) = self.shape_prompt()
        {
            return prompt;
        }
        if self.dimension_refs_edit.is_some() {
            return msg!("Click a reference to add it, or one it has to take it out. Tab steps through them.");
        }
        match &self.tool {
            Tool::Table => msg!("Click a sheet to place a TextTable, then edit its Markdown table."),
            Tool::SweepReturns { .. } => {
                msg!("Click an end of the sweep: Return turns it back into the wall at the Angle, Straight Cut stops it square. Esc ends.")
            }
            Tool::SweepWalls { .. } => {
                msg!("Click a wall to run the sweep along it at the same height, or a wall that has it to take it off. Esc ends.")
            }
            Tool::FasciaSegments { .. } => {
                msg!("Click an eave of the roof to add it to the fascia, or one it runs on to take it off. Esc ends.")
            }
            Tool::Legend => msg!("Click a sheet to place a legend of a category's types."),
            Tool::GraphicLegend => {
                msg!("Click in a drafting view to place the front elevation of the door or window chosen in the Options Bar.")
            }
            Tool::NoteBlock => msg!("Click a sheet to place a numbered note block."),
            Tool::Modify if self.selection_flips() => {
                msg!("Click a flip arrow, or press Space, to turn it left/right or inside/outside.")
            }
            Tool::Modify if self.selection_is_curbs() => {
                msg!("Space mirrors the curb where it stands: its splay, batter or rounded corner goes to its other side.")
            }
            Tool::Modify if self.component_arrows() => {
                msg!("Click a flip arrow to turn it over about its insertion point; Space turns it a quarter round.")
            }
            Tool::Modify if self.selection_flips_nothing() => msg!("Its family has no flip arrows, so it turns over neither way."),
            Tool::Modify if self.canvas.under.first().is_some_and(|id| tagtypes::tagged_room(&self.session.model, *id).is_some()) => {
                msg!("Click to select the tag, Tab for the room it names.")
            }
            Tool::Modify => msg!("Click to select, Tab for what's underneath, Ctrl adds, Shift takes away; drag to box or to move."),
            Tool::Wall(chain) if chain.is_empty() => msg!("Click to enter the wall's start point; Q pins a guide there."),
            Tool::Wall(_) => msg!(
                "Click the next point; Enter or Esc ends the chain, Shift keeps it square. Tab steps length and angle, or the wall's lines; Backspace or Ctrl+Z takes back the last point and wall; Q pins a guide."
            ),
            Tool::ConnectInto(_) => msg!("Click the pipe, duct, cable tray or conduit to join the component into."),
            Tool::Attach if self.attach_base => msg!("Pick a roof or a floor: the bases of what's selected stand on it."),
            Tool::JoinRoofs => msg!("Click the roof this one runs into. Esc cancels."),
            Tool::Attach => msg!("Pick a roof or a floor: the tops of what's selected follow its underside."),
            Tool::PickNewHost if self.rehosting_component() => rehost::PICK_A_FACE,
            Tool::PickNewHost => msg!("Pick another straight wall on the same level and base. Click to place; Esc cancels."),
            Tool::Door if !self.picked_flips(true).hand => {
                msg!("Click a wall to place the door; the pointer's side of the wall sets which side it opens to.")
            }
            Tool::Door => {
                msg!(
                    "Click a wall to place the door. Space flips it left/right; the pointer's side of the wall sets which side it opens to."
                )
            }
            Tool::Window if self.picked_flips(false).hand => {
                msg!(
                    "Click a wall to place the window. Space flips its face, then left/right too; the pointer's side sets which face is out."
                )
            }
            Tool::Window => {
                msg!("Click a wall to place the window. Space flips its face; the pointer's side sets which face is out.")
            }
            Tool::WallSweep => {
                msg!("In a 3D view, point to a wall: the sweep follows the cursor's height on the face it is on. Click to place it.")
            }
            Tool::WallReveal => msg!("In a 3D view, a section or an elevation, click a wall to cut a groove along it."),
            Tool::Fascia => msg!("In a 3D view, click a roof's eaves and gable edges to run a fascia along them."),
            Tool::Downspout => msg!("In a 3D view, click a gutter to run a downspout from it."),
            Tool::Gutter => msg!("In a 3D view, click a fascia or a roof's level eave to hang a gutter along it."),
            Tool::Soffit => msg!("Click in the plan to sketch the soffit's boundary."),
            Tool::Room => msg!("Click inside walls to place a room; the outline shows the room you'd get."),
            Tool::ReferencePlane(_) | Tool::Grid(_) | Tool::RoomSeparator(_) if self.drawing.datum == draw::Shape::PickLines => {
                msg!("Click a straight line, a wall or a grid: the new line runs along it, beside it by the Offset.")
            }
            Tool::RoomSeparator(None) => msg!("Click the separation line's start."),
            Tool::Area if self.areas.name.trim().is_empty() => {
                msg!("Type the area's name on the Options Bar, then click inside a loop of area lines.")
            }
            Tool::Area => msg!("Click inside a loop of area lines to place the area. Esc ends."),
            Tool::AreaWalls => msg!(
                "Click a wall: the blue strip is where its area line goes. Space turns it to the other side, Tab takes the walls joined to it too; Esc ends."
            ),
            Tool::RoomSeparator(Some(_)) => msg!("Click the line's next point; each click places a line. Esc ends the chain."),
            Tool::Level => "Type the new level's elevation in the Options Bar, then Create.",
            Tool::Grid(None) => msg!("Click to enter the grid's start point."),
            Tool::Grid(Some(_)) => msg!("Click to enter the grid's end point."),
            Tool::ReferencePlane(None) => msg!("Click to enter the reference plane's start point."),
            Tool::ReferencePlane(Some(_)) => msg!("Click to enter the reference plane's end point."),
            Tool::CurtainGrid { way: bimcraft_core::curtain::GridWay::Vertical, .. } => {
                msg!("Click on the curtain wall to place a vertical grid. Esc ends.")
            }
            Tool::CurtainGrid { .. } => {
                msg!("Click on the curtain wall in a section, an elevation or the 3D view to place a horizontal grid. Esc ends.")
            }
            Tool::CurtainSegment { .. } => {
                msg!("Click a stretch of a grid line in a section, an elevation or the 3D view to take it off or put it back. Esc ends.")
            }
            Tool::Move(None) | Tool::Copy(None) => msg!("Click a base point to measure from."),
            Tool::Paste => msg!("Click where the pasted elements go. Esc cancels."),
            Tool::PickLevel => msg!("Click a level line in this section or elevation: the pasted elements go onto it. Esc cancels."),
            Tool::Move(Some(_)) => msg!("Click where the base point goes, or type a distance and press Enter. Esc cancels."),
            Tool::Copy(Some(_)) => msg!("Click where the copy's base point goes, or type a distance and press Enter. Esc cancels."),
            Tool::Rotate { place: true, .. } => msg!("Click the centre of rotation."),
            Tool::Rotate { start: None, .. } => msg!("Click the start of the angle, or type an angle and press Enter."),
            Tool::Rotate { start: Some(_), .. } => msg!("Click the end of the angle. Esc cancels."),
            Tool::RotateNorth { place: true, .. } => msg!("Click the centre the model turns about."),
            Tool::Acquire => msg!("Click a linked model or a CAD drawing: this project takes its shared coordinates. Esc cancels."),
            Tool::SpotCoordinate(None) => msg!("Click the point the spot coordinate reads; it snaps."),
            Tool::SpotCoordinate(Some(_)) => msg!("Click where its leader ends. Esc cancels."),
            Tool::NorthArrow => msg!("Click where the north arrow goes. Esc cancels."),
            Tool::ExportRegion(None) => msg!("Click a corner of the region to export. Esc goes back to Export."),
            Tool::ExportRegion(Some(_)) => msg!("Click the region's opposite corner. Esc goes back to Export."),
            Tool::SpecifyPoint => {
                msg!(
                    "Click the point the shared coordinates typed are at: it snaps, and a wall's corner is its bottom, a slab's its top. Esc goes back."
                )
            }
            Tool::RotateNorth { start: None, .. } => {
                msg!("Rotate Project North: click the start of the angle, or type an angle and press Enter. It turns the whole model.")
            }
            Tool::RotateNorth { start: Some(_), .. } => {
                msg!("Click the end of the angle: the model turns, and true north with it, so nothing moves in the world. Esc cancels.")
            }
            Tool::Array(step) => self.array_prompt(*step),
            Tool::Scale(scale::Step::Choose) => msg!("Scale: choose by a percentage or by a length between two points, then OK."),
            Tool::Scale(scale::Step::Base(_)) => msg!("Click the point that stays: the selection grows or shrinks about it. Esc cancels."),
            Tool::Scale(scale::Step::First) => msg!("Click the first point, the one that stays. Esc cancels."),
            Tool::Scale(scale::Step::Second(_)) => msg!("Click the second point: then type the length between them. Esc cancels."),
            Tool::Scale(scale::Step::Length(..)) => msg!("Type the new length between the two points and press Enter. Esc cancels."),
            Tool::Mirror { draw: false, .. } => msg!("Pick a wall or grid to mirror across."),
            Tool::Mirror { draw: true, start: None } => msg!("Click the start of the mirror axis."),
            Tool::Mirror { draw: true, start: Some(_) } => msg!("Click the end of the mirror axis."),
            Tool::Align(None) => msg!("Pick a reference edge or centre line; the line under the cursor is highlighted."),
            Tool::Align(Some(_)) => msg!("Pick the element's highlighted edge to move and turn onto the reference."),
            Tool::Trim(None) => msg!("Pick the first wall or line, on the part to keep."),
            Tool::Trim(Some(_)) => msg!("Pick the second wall or line, on the part to keep."),
            Tool::TrimTo { boundary: None, .. } => msg!("Pick the line to trim or extend to: a line, a wall or a grid."),
            Tool::TrimTo { many: false, .. } => msg!("Click the line to trim or extend to it, on the part to keep."),
            Tool::TrimTo { many: true, .. } => {
                msg!("Click each line to trim or extend to it, on the part to keep; Esc picks another boundary.")
            }
            Tool::Vertex { delete: false } => msg!("Click a polyline or a spline where a vertex goes."),
            Tool::Vertex { delete: true } => msg!("Click a polyline's corner or a spline's point to take it out."),
            Tool::Split => msg!("Click a wall or a line where to split it."),
            Tool::CutGeometry { uncut: false, target: None } => {
                msg!("Pick the element to cut: a wall, floor, roof, ceiling, component or toposolid.")
            }
            Tool::CutGeometry { uncut: true, target: None } => msg!("Pick the element to uncut."),
            Tool::CutGeometry { uncut: false, target: Some(id) }
                if matches!(self.session.model.elements.get(*id), Some(bimcraft_core::model::Element::Toposolid(_))) =>
            {
                msg!(
                    "Pick what cuts the ground: a floor, roof, wall, footing, column, component or another toposolid. The earth over it stays. Esc picks another element."
                )
            }
            Tool::CutGeometry { uncut: true, target: Some(id) }
                if matches!(self.session.model.elements.get(*id), Some(bimcraft_core::model::Element::Toposolid(_))) =>
            {
                msg!("Pick the element that no longer cuts the ground. Esc picks another element.")
            }
            Tool::CutGeometry { uncut: false, target: Some(id) }
                if self.session.model.wall(*id).is_none() && self.session.model.elements.get(*id).is_some_and(|e| e.joinable()) =>
            {
                msg!(
                    "Pick the component whose voids cut the element, or a toposolid to cut away what lies in the ground. Esc picks another element."
                )
            }
            Tool::CutGeometry { uncut: false, target: Some(id) } if self.session.model.wall(*id).is_none() => {
                msg!("Pick the component whose voids cut the element. Esc picks another element.")
            }
            Tool::CutGeometry { uncut: true, target: Some(id) } if self.session.model.wall(*id).is_none() => {
                msg!("Pick the component to remove its cut. Esc picks another element.")
            }
            Tool::CutGeometry { uncut: false, target: Some(_) } => {
                msg!(
                    "Pick the component whose voids cut the wall, or a toposolid to cut away what lies in the ground. Esc picks another wall."
                )
            }
            Tool::CutGeometry { uncut: true, target: Some(_) } => {
                msg!("Pick the component that no longer cuts the wall. Esc picks another wall.")
            }
            // A plan shows walls with floors and roofs, a ceiling plan walls with ceilings: the prompt names what can be picked.
            Tool::JoinGeometry { mode: JoinMode::Join, first: None } => match self.sheet {
                Sheet::Ceiling(_) => msg!("Pick the first to join: a wall or a ceiling. Tab steps through what is under the cursor."),
                _ => msg!("Pick the first to join: a wall, a floor or a roof. Tab steps through what is under the cursor."),
            },
            Tool::JoinGeometry { mode: JoinMode::Join, first: Some(_) } => {
                msg!("Pick the one it meets, which it cuts; Tab steps through what is there. Esc picks another first.")
            }
            Tool::JoinGeometry { mode: JoinMode::Switch, first: None } => msg!("Pick one of a joined pair, to switch which cuts which."),
            Tool::JoinGeometry { mode: JoinMode::Switch, first: Some(_) } => {
                msg!("Pick the one it is joined to: the one that was cut cuts the other. Esc picks another.")
            }
            Tool::JoinGeometry { mode: JoinMode::Unjoin, first: None } => msg!("Pick one of a joined pair, to unjoin them."),
            Tool::JoinGeometry { mode: JoinMode::Unjoin, first: Some(_) } => {
                msg!("Pick the one it is joined to: neither cuts the other from then on. Esc picks another.")
            }
            Tool::Offset => msg!("Point to a wall or a line: the offset goes to the cursor's side. Click to place it."),
            Tool::Demolish => msg!("Click an element to take it down in the view's phase; click it again to take it back."),
            Tool::Linework => msg!("Click an edge to draw it in the line style in the Options Bar; <By Category> puts it back."),
            Tool::DetailGroup | Tool::ModelGroup => msg!("Click where the group's origin goes."),
            Tool::RepeatingDetail(None) => msg!("Click where the repeating detail starts."),
            Tool::RepeatingDetail(Some(_)) => msg!("Click where it ends: the group repeats along the line every spacing."),
            Tool::Paint if matches!(self.sheet, Sheet::Section(_)) => {
                msg!("Click a face to paint it with the material in the Options Bar.")
            }
            Tool::Paint => msg!("Click a face to paint it with the material in the Options Bar; the 3D view orbits as ever."),
            Tool::Unpaint => msg!("Click a painted face to take its paint off."),
            Tool::Dimension(_, refs) if refs.is_empty() => {
                msg!(
                    "Pick a wall line, a door, a window, a grid or an endpoint to measure from. Tab steps on through a wall's lines and into the parts of a door, a window or a component."
                )
            }
            Tool::Dimension(_, refs) if refs.len() == 1 => msg!("Pick the next reference or endpoint."),
            Tool::Dimension(..) => msg!(
                "Pick more references, or click away from them where the dimension line goes; Tab steps over the faces, axes and \
                 corners of the element under the cursor. A picked reference clicked again is taken out, Backspace takes out the \
                 last, Esc starts over. Space steps Auto, Aligned, Horizontal, Vertical."
            ),
            Tool::Measure(None) => msg!("Click the ruler's start: points snap as they do drawing."),
            Tool::Measure(Some(_)) => msg!("Click its end: its length and angle read beside it. Esc cancels."),
            Tool::LabelContours(_, None) => msg!("Click where the label line starts, on one side of the contours to label."),
            Tool::LabelContours(_, Some(_)) => msg!("Click its end: each contour it crosses reads its elevation. Esc cancels."),
            Tool::GroundHeight => {
                msg!("Move over the ground: its height, slope and the way it falls read beside the cursor. Click to keep a reading.")
            }
            Tool::InterpolatePoint(_, picked) if picked.is_empty() => {
                msg!("Interpolate Point, step 1 of 3: click a point on the ground whose height is right.")
            }
            Tool::InterpolatePoint(_, picked) if picked.len() < 2 => {
                msg!("Interpolate Point, step 2 of 3: click a second point whose height is right. Esc takes the first back.")
            }
            Tool::InterpolatePoint(..) => msg!(
                "Interpolate Point, step 3 of 3: click where the new point goes; its height is read beside the cursor, from the straight line between your two points. Click again for more points. Esc picks two new points."
            ),
            Tool::Excavate(_, picked) if picked.is_empty() => msg!(
                "Excavate, step 1 of 2: click each element that digs into the ground: a floor, a roof, a component or another toposolid."
            ),
            Tool::Excavate(..) => msg!(
                "Excavate, step 1 of 2: click more elements, or one again to take it out. Press Enter or Finish Picking to choose how to dig. Esc cancels."
            ),
            Tool::CurbEdges(false) => {
                msg!(
                    "Add Curb to Edges: click an edge of a hardscape, a floor or a toposolid. Each click stands a curb along that edge, or along the whole of a curve. Esc ends."
                )
            }
            Tool::CurbEdges(true) => msg!("Remove Curb from Edges: click an edge to take the curb along it away. Esc ends."),
            Tool::Grade(_, None) => msg!("Click where the grade starts."),
            Tool::Grade(_, Some(_)) => msg!("Click where it ends: the ground between is made one straight grade. Esc cancels."),
            Tool::AnalysisLegend | Tool::IrrigationLegend => msg!("Click where the legend's top left goes."),
            Tool::MaterialTag => {
                msg!("Click a layer of a cut wall, floor, ceiling or roof, or a face in an elevation, to tag its material.")
            }
            Tool::Keynote if self.keynote_of_place().is_some() => msg!("Click the place the note is about."),
            Tool::Keynote => msg!("Click a layer or an element to number it. Tab switches between the layer and the whole element."),
            Tool::Tag => msg!("Click an element to tag it with its type, a door's or window's with its mark, or with the field in Label."),
            Tool::FramingCallout(None) => {
                msg!("Click a framed floor, roof or wall, or a run of trusses, where the callout starts. Esc cancels.")
            }
            Tool::FramingCallout(Some(_)) => {
                msg!("Click where the callout ends, or the same spot again to lay it across the field. Esc cancels.")
            }
            Tool::FramingTag => msg!("Click a framing member of a framed floor, roof or wall to tag it. Esc cancels."),
            Tool::Angular(refs) if refs.len() < 2 => msg!("Pick a wall, a grid or another line; then one that meets it."),
            Tool::Angular(_) => msg!("Click where the arc goes: the angle on that side. Esc cancels."),
            Tool::Round(DimKind::ArcLength, picked) if picked.is_empty() => msg!("Pick a curved wall or an arc."),
            Tool::Round(_, picked) if picked.is_empty() => msg!("Pick a round column, a curved wall, a circle or an arc."),
            Tool::Round(DimKind::ArcLength, picked) if picked.len() == 2 => msg!("Pick the second point on the arc. Esc cancels."),
            Tool::Round(DimKind::ArcLength, _) => {
                msg!("Click where the dimension's arc goes, or pick two points on the arc to measure between. Esc cancels.")
            }
            Tool::Round(DimKind::Diameter, _) => msg!("Click where the diameter goes. Esc cancels."),
            Tool::Round(..) => msg!("Click where the radius goes. Esc cancels."),
            Tool::Text => msg!("Type the note in the Options Bar, then click where it goes: its top left corner."),
            Tool::Spot => msg!("Click a floor, a roof, a stair or a wall: the spot elevation reads the height of its top there."),
            Tool::SpotSlope => msg!("Click a floor or a roof: the spot slope reads how steeply its top falls there, and which way."),
            Tool::Section(None) => msg!("Click the section's start: it looks to the left of the line you draw."),
            Tool::Section(Some(_)) => msg!("Click the section's end."),
            Tool::Elevation => msg!("Click a straight wall, a line or a slab's edge for the elevation to look at."),
            Tool::Camera(None) => msg!("Click where the camera's eye stands: it looks at the point you click next."),
            Tool::Camera(Some(_)) => msg!("Click what the camera looks at; its eye and target heights are the Options Bar's."),
            Tool::Column => msg!("Click to place a column, as high as the Options Bar says."),
            Tool::Run(..) | Tool::Stand(_) | Tool::Member(_) | Tool::Truss(_) | Tool::TrussRun(_) => {
                structure::hint(&self.tool).unwrap_or_default()
            }
            Tool::Component if self.placing_line_based().is_some() && self.detail_start.is_some() => {
                msg!("Click where the detail item ends: it stretches from its start to here.")
            }
            Tool::Component if self.placing_line_based().is_some() => msg!("Click where the detail item starts, then where it ends."),
            Tool::Fixture("hanger") => {
                msg!("Click a duct, a pipe, a conduit, a tray or a unit: the hanger's rod reaches the structure over that point.")
            }
            Tool::Component | Tool::Fixture(_) => msg!("Click where the component goes; Space turns it a quarter turn."),
            Tool::Stair(pts) if self.stair_shape == StairShape::Risers && pts.len() % 2 == 0 => {
                msg!("Click the left end of the next riser, going up. Enter makes the stair of the risers drawn; Esc cancels.")
            }
            Tool::Stair(_) if self.stair_shape == StairShape::Risers => msg!("Click the right end of this riser."),
            Tool::Stair(pts) if pts.is_empty() && self.stair_shape == StairShape::Spiral => {
                msg!("Click the centre the spiral stair winds about.")
            }
            Tool::Stair(_) if self.stair_shape == StairShape::Spiral => {
                msg!("Click where it starts: the middle of its first riser. Esc cancels.")
            }
            Tool::Stair(pts) if pts.is_empty() => {
                msg!("Click where the stair starts. It is drawn along the line you click, a flight or a landing at a time.")
            }
            Tool::Stair(_) if self.stair_landing => {
                msg!(
                    "Click where this landing ends. Steps, in the ribbon, goes on with a flight; a double click or Enter finishes the stair."
                )
            }
            Tool::Stair(_) => {
                msg!(
                    "Click where this flight ends: past the top, the stair is done. Landing, in the ribbon, draws a landing next; a double click or Enter finishes the stair as drawn, its top under its top level by what is not drawn."
                )
            }
            Tool::Ramp(pts) if pts.is_empty() && self.ramp_shape == RampShape::Circular => {
                msg!("Click the centre the ramp winds round.")
            }
            Tool::Ramp(_) if self.ramp_shape == RampShape::Circular => {
                msg!("Click the middle of its foot: it winds round the centre from there until it reaches its top.")
            }
            Tool::Ramp(pts) if pts.is_empty() => msg!("Click where the ramp starts: the middle of its foot."),
            Tool::Ramp(_) if self.ramp_landing => {
                msg!(
                    "Click where this landing ends. Flight, in the ribbon, goes on with a flight; a double click or Enter finishes the ramp."
                )
            }
            Tool::Ramp(_) => {
                msg!(
                    "Click where this flight ends, at the Options Bar's slope: past the top, the ramp is done. Landing, in the ribbon, draws a landing next; a double click or Enter finishes the ramp as drawn."
                )
            }
            Tool::Railing(pts) if pts.is_empty() => msg!("Click a stair or a ramp for a railing down each side, or the start of a path."),
            Tool::Railing(_) => msg!("Click the path's next point. Enter finishes, Esc cancels."),
            Tool::Roof => msg!("Click inside the walls to roof them, on the level above: the overhang runs past their faces."),
            Tool::ExtrusionRoof(pts) if pts.is_empty() => msg!("Click the start of the line the roof's profile runs along."),
            Tool::ExtrusionRoof(pts) if pts.len() == 1 => {
                msg!("Click the line's end: the profile rises from it at the Options Bar's slope.")
            }
            Tool::ExtrusionRoof(_) => msg!("Click how far across the roof is swept, to either side of the line. Esc cancels."),
            Tool::DormerCut => self.dormer_cut_prompt(),
            Tool::AlignMaterial => self.align_material_prompt(),
            Tool::Dormer => msg!("Click a roof's slope where the dormer's front wall goes, across the slope."),
            Tool::RoofEdge { slopes: true } => msg!("Click an edge of a roof's footprint: it raises a slope again."),
            Tool::RoofEdge { slopes: false } => {
                msg!("Click an edge of a roof's footprint: it raises no slope, a gable's end or a shed's high edge.")
            }
            Tool::Floor => msg!("Click inside the walls to floor them: the slab runs under their outline, its top at the level."),
            Tool::Ceiling => msg!("Click inside a room: a ceiling out to its walls' faces, as high as the Options Bar says."),
            Tool::RevisionRegion(None) => msg!("Click one corner of the 3D revision cloud."),
            Tool::RevisionRegion(Some(_)) => msg!("Click the opposite corner. Set the height and revision in Properties."),
            Tool::ScopeBox(None) => msg!("Click one corner of the scope box."),
            Tool::ScopeBox(Some(_)) => msg!("Click its opposite corner. Edit Boundary redraws it in any shape."),
            Tool::DetailView(None) => msg!("Click one corner of the fragment to call out."),
            Tool::DetailView(Some(_)) => msg!("Click the fragment's opposite corner; the callout is made at the Options Bar's scale."),
            Tool::Shaft(None) => msg!("Click a corner of the shaft opening."),
            Tool::Shaft(Some(_)) => {
                msg!("Click the opposite corner: the shaft cuts the floors, ceilings and roofs up to its top. Esc cancels.")
            }
            Tool::Mass(pts) if pts.is_empty() => msg!("Click the first corner of the mass's footprint."),
            Tool::Mass(pts) if pts.len() < 3 => msg!("Click the footprint's next corner. Esc cancels."),
            Tool::Mass(_) => msg!("Click the next corner; Enter, or the first corner again, finishes the mass. Esc cancels."),
            Tool::DetailLine(pts) if pts.is_empty() && self.drawing.area => {
                msg!("Click where the area line starts, or take lines from walls with Pick Walls or All Exterior Walls.")
            }
            Tool::DetailLine(pts) if pts.is_empty() => msg!("Click where the detail line starts; Q pins a guide there."),
            Tool::DetailLine(_) => msg!(
                "Click its next point; Enter finishes it, the first point again closes it; Tab steps length and angle; Backspace or Ctrl+Z takes back the last point and line; Q pins a guide. Esc cancels."
            ),
            Tool::CeilingSlopes(None) => {
                msg!(
                    "Click an edge of the ceiling: it rises from there at the Options Bar's slope. Click one that slopes to pick it. Esc or Finish leaves Edit Slopes."
                )
            }
            Tool::CeilingSlopes(Some(_)) => {
                msg!(
                    "Type this edge's slope on the Options Bar and press Enter, or click it again to stop it sloping. Esc twice or Finish leaves Edit Slopes."
                )
            }
            Tool::SlopeArrow(None) if self.sketching_soffit() => {
                msg!("Click the slope arrow's tail: where the soffit's underside stays at its height offset.")
            }
            Tool::SlopeArrow(Some(_)) if self.sketching_soffit() => {
                msg!("Click its head: the soffit rises toward it at the Options Bar's slope. Esc cancels.")
            }
            Tool::SlopeArrow(None) => msg!("Click the slope arrow's tail: where the floor's top stays at its height offset."),
            Tool::SlopeArrow(Some(_)) => msg!("Click its head: the floor rises toward it at the Options Bar's slope. Esc cancels."),
            Tool::ModifySubElements => {
                msg!(
                    "Click a point, a corner or an edge to select it (Shift adds), then type its height; drag a point to move it; Delete removes it."
                )
            }
            Tool::AddPoint => {
                msg!("Click on the top: a point there, the Options Bar's offset over the surface, or at its Absolute elevation.")
            }
            Tool::AddRemovePoint => {
                msg!("Click on the top to add a point at the Options Bar's elevation, or click a point of its shape to remove it.")
            }
            Tool::ToposolidPoints { points, .. } if points.is_empty() => {
                msg!("Click the first point of the toposolid at the Options Bar's elevation; a second click, then Esc, cancels.")
            }
            Tool::ToposolidPoints { .. } => {
                msg!("Click the next point. Finish Edit Mode makes the toposolid; Esc takes back the last point, then cancels.")
            }
            Tool::AddSplitLine(None) => msg!("Click where the split line starts: a point, a corner or an edge of the top."),
            Tool::AddSplitLine(Some(_)) => msg!("Click where it ends: the top folds along it. Esc cancels."),
            Tool::SketchLine(_) | Tool::SketchPick => msg!("Click where the line starts."),
            Tool::SketchPickRoof => msg!("Pick Roof Edges: point to a roof's edge, it lights along its length; click to put a line on it."),
            Tool::PatternCorner(_) => msg!("Click on Bottom Left Corner"),
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            // The indicators at the right first, then the prompt in what is left, cut short with an ellipsis rather than
            // run under them.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // How many elements are selected, by the selection filter: on a family's tab, of the
                // family document's own selection. A click on it filters the selection.
                let selected = self.active_family().map_or(self.selection.len(), |ed| ed.selected_count());
                ui.label(format!(":{selected}"));
                self.export_progress(ui);
                let (r, funnel) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::click());
                icons::paint(ui.painter(), Icon::Filter, r, pal().icon);
                funnel.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Filter Selection")));
                if funnel.on_hover_text(t("Filter Selection")).clicked() {
                    // The family document's Filter on its tab (FE-20), never the project's from there.
                    match self.active_family_mut() {
                        Some(ed) => ed.open_filter(),
                        None => self.open_filter(),
                    }
                }
                // Drag Elements on Selection and Select Elements by Face, left of it: a family
                // document's that isn't adaptive, greyed where they change nothing ({3D}, a sketch).
                if let Some(usable) = self.active_family().filter(|ed| ed.adaptive.is_none()).map(|ed| ed.picks_by_face()) {
                    let on = self.select_pinned;
                    if editor::selection::pinned_toggle(ui, on).clicked() {
                        self.select_pinned = !on;
                    }
                    let on = self.drag_on_selection;
                    if ui.add_enabled_ui(usable, |ui| editor::selection::drag_toggle(ui, on)).inner.clicked() {
                        self.drag_on_selection = !on;
                    }
                    let on = self.select_by_face;
                    if ui.add_enabled_ui(usable, |ui| editor::selection::face_toggle(ui, on)).inner.clicked() {
                        self.select_by_face = !on;
                    }
                }
                if let Some(p) = self.canvas.cursor {
                    let u = self.session.model.units;
                    // Where the cursor is in the world too, once the project's shared coordinates aren't its own.
                    if let Some(shared) = self.shared_readout(p) {
                        ui.monospace(RichText::new(shared).color(pal().accent_ink)).on_hover_text(t(
                            "The cursor in shared coordinates: the active location's east and north, in the map system's unit",
                        ));
                    }
                    ui.monospace(format!("x {}  y {}", u.with_unit(p.0), u.with_unit(p.1)));
                    // How far the cursor is from the local origin, else from the point picked last, as Vertex BD's dx, dy.
                    if let Some(o) = self.local_origin() {
                        let d = p - o;
                        ui.monospace(format!("dx {}  dy {}", u.with_unit(d.0), u.with_unit(d.1)));
                    }
                }
                if let Some(note) = self.snap_note() {
                    ui.label(RichText::new(note).color(pal().accent_ink));
                }
                // The active document's: an open family's draft, else the project.
                let unsaved = self.active_family().map_or_else(|| self.dirty(), |ed| ed.unsaved());
                if unsaved {
                    ui.label(RichText::new(t("Unsaved changes")).color(pal().muted));
                }
                self.option_selector(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let candidate = if let Some(ed) = self.active_family() {
                        ed.lit_name()
                    } else if self.tool == Tool::Modify
                        && matches!(self.sheet, Sheet::View3D | Sheet::Section(_))
                        && !self.canvas.chain_active
                    {
                        self.reveal_label().or_else(|| self.gutter_hot_label()).or_else(|| self.project_tab.label(&self.session.model))
                    } else {
                        None
                    };
                    let text = candidate.as_deref().unwrap_or_else(|| t(self.prompt()));
                    ui.add(egui::Label::new(RichText::new(text).color(pal().muted)).truncate());
                });
            });
        });
    }

    /// The message now in `status` stays until it is dismissed: a save that failed, which may cost work if it goes unread.
    pub(crate) fn status_stays(&mut self) {
        self.note_clock.stay(&self.status.text);
    }

    /// The message in the box at `rect` leaves by itself once it has been shown long enough to read with the user at
    /// work (`status::NoteClock`): the next thing done needn't wait on a box to be closed. It stays under the pointer,
    /// while the chain it names the keys of is lit, and when it was told to (`status_stays`).
    fn age_note(&mut self, ctx: &Context, rect: Rect) {
        let (now, dt, input, pointer) =
            ctx.input(|i| (i.time, f64::from(i.unstable_dt), !i.events.is_empty() || i.pointer.is_moving(), i.pointer.hover_pos()));
        let held = self.chain_note.is_some() || pointer.is_some_and(|p| rect.expand(4.0).contains(p));
        if self.note_clock.tick(&self.status.text, self.status.error, now, dt, input, held) {
            self.status = Status::default();
            ctx.request_repaint();
        } else if !held && self.note_clock.counting(now) {
            // Its time runs on between the pointer's moves.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    /// The chain's note goes once no chain is lit (the pointer left it, Escape, a click that took it): it names keys that
    /// do nothing any more. Any other message that came since stays, an error above all.
    fn drop_chain_note(&mut self) {
        let Some(said) = &self.chain_note else { return };
        if self.status.text != *said {
            self.chain_note = None;
        } else if !self.canvas.chain_active && !self.sketch.as_ref().is_some_and(|sk| sk.chain_active) {
            self.chain_note = None;
            self.status = Status::default();
        }
    }

    /// Why the last command failed, in a box over the views' bottom right corner until the next one works or its time is up
    /// (`age_note`). Its text can be
    /// copied, so a bug report can quote it (issue 566); folder paths in it are links that open the folder in the system's
    /// file manager. It is a layer of the views' own order, so it is raised to the top of it every frame: the windows a split
    /// lays out are layers of that order too, and one of them clicked or dragged after the note came up would otherwise hide
    /// it. Modal dialogs and menus stand above it in orders of their own.
    fn warning(&mut self, ctx: &Context) {
        self.drop_chain_note();
        if self.status.text.is_empty() {
            self.note_clock.tick("", false, 0.0, 0.0, false, false);
        }
        if self.status.text.is_empty() && self.dimensions_lost.is_empty() {
            return;
        }
        let (title, color) = if self.status.error { (t("Error"), pal().error) } else { (t("Note"), pal().accent_ink) };
        // The whole views' area in Split and Tile, not the one window drawn last, in its corner; the view under the tabs
        // otherwise, above the view-control bar where it floats over the view's foot (a family view is drawn above its own).
        let (view, cover) = if !self.home.shown && !self.family_doc() && self.arrange != dock::Arrange::Tabs {
            (self.views_rect, 0.0)
        } else {
            (self.view_rect, self.bar_cover(ctx))
        };
        let at = view.right_bottom() - vec2(16.0, 16.0 + cover);
        let copied = egui::Id::unique("warning copied");
        let mut was: Option<String> = ctx.data_mut(|d| d.get_temp::<String>(copied));
        let shown = Area::new(UiId::unique("warning")).order(Order::Middle).fixed_pos(at).pivot(Align2::RIGHT_BOTTOM).show(ctx, |ui| {
            Frame::popup(ui.style()).fill(pal().surface).stroke(Stroke::new(1.0, color)).show(ui, |ui| {
                ui.set_max_width(380.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(title).strong().color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::Close, "Dismiss").clicked() {
                            self.status = Status::default();
                            self.dimensions_lost.clear();
                        }
                        let said = was.as_deref() == Some(self.status.text.as_str());
                        if icon_button(ui, Icon::Copy, if said { "Copied" } else { "Copy" }).clicked() {
                            ctx.copy_text(self.status.text.clone());
                            was = Some(self.status.text.clone());
                            ctx.request_repaint();
                        }
                    });
                });
                self.dimensions_lost_note(ui);
                if self.status.text.is_empty() {
                    return;
                }
                let spans = crate::status::link_spans(&self.status.text, &self.status.folders);
                let font = egui::TextStyle::Body.resolve(ui.style());
                let plain = ui.visuals().text_color();
                let link = pal().accent_ink;
                let job = crate::status::layout_job(&self.status.text, &spans, font, plain, link, ui.available_width());
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let response = ui.add(egui::Label::new(galley.clone()).selectable(true));
                let over_link = ui
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|pos| crate::status::link_at(&galley, pos - response.rect.min, &spans).is_some());
                if over_link && response.contains_pointer() && !response.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if response.clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                    && let Some(folder) = crate::status::link_at(&galley, pos - response.rect.min, &spans)
                    && let Err(e) = crate::platform::open_folder(&folder)
                {
                    self.status = Status { text: tf("Could not open the folder: {}", &[&e]), error: true, folders: Vec::new() };
                }
            });
        });
        // A new message hasn't been copied: the button says Copy again.
        ctx.data_mut(|d| {
            if self.status.text.is_empty() {
                d.remove::<String>(copied);
            } else {
                d.insert_temp(copied, was.unwrap_or_default());
            }
        });
        ctx.move_to_top(egui::LayerId::new(Order::Middle, UiId::unique("warning")));
        self.age_note(ctx, shown.response.rect);
    }

    // ---------- the palettes: Properties, Project Browser (`dock.rs` docks them) ----------

    /// The family and type the Component tool places: the one picked, while its family has it, else
    /// the first there is. A fixture tool's are of its kinds only.
    pub(crate) fn placing(&self) -> Option<(String, String)> {
        let m = &self.session.model;
        let fits = |f: &bimcraft_core::family::Family| match self.tool {
            Tool::Fixture(key) => mep::kinds(key).contains(&f.category),
            // A profile is swept along a wall or a path, and a baluster stands in a railing: neither is placed on its own.
            // A column of a family is the Column tool's.
            _ => {
                !f.is_profile()
                    && !f.is_truss()
                    && !matches!(f.category, bimcraft_core::family::Category::Baluster | bimcraft_core::family::Category::Column)
            }
        };
        self.component
            .clone()
            .filter(|(f, t)| m.families.get(f).is_some_and(|f| fits(f) && f.types.contains_key(t)))
            .or_else(|| m.families.iter().filter(|(_, f)| fits(f)).find_map(|(n, f)| f.types.keys().next().map(|t| (n.clone(), t.clone()))))
    }

    /// Family `family`'s type `ty` made what its tool places, and that tool: Column for a column family, else Component.
    pub(crate) fn pick_to_place(&mut self, family: String, ty: String) -> Tool {
        let column = self.session.model.families.get(&family).is_some_and(|f| f.category == bimcraft_core::family::Category::Column);
        if column {
            self.opening_families.insert("column", family);
            self.types.insert("column", ty);
            Tool::Column
        } else {
            self.component = Some((family, ty));
            Tool::Component
        }
    }

    /// The annotation family and type the Symbol tool places, when what it picked is one.
    pub(crate) fn placing_annotation(&self) -> Option<(String, String)> {
        self.placing().filter(|(f, _)| self.session.model.families.get(f).is_some_and(|f| f.is_annotation() && !f.is_detail_item()))
    }

    /// The detail item family and type the Component tool places (Annotate > Detail Component), when what it picked is one.
    pub(crate) fn placing_detail_item(&self) -> Option<(String, String)> {
        self.placing().filter(|(f, _)| self.session.model.families.get(f).is_some_and(bimcraft_core::family::Family::is_detail_item))
    }

    /// The line-based detail item's type the Component tool places, if it places one: two clicks, its start and its end.
    pub(crate) fn placing_line_based(&self) -> Option<(String, String)> {
        self.placing_detail_item().filter(|(f, _)| self.session.model.families.get(f).is_some_and(|f| f.line_based))
    }

    // ---------- the middle: view tabs, schedules ----------

    /// The window's one row of view tabs: every open project's views and every family document's, in order, tinted by the
    /// colorized tabs; a drag along the row shuffles them (or moves the tab before index `i` when dropped there).
    /// Grouped, each project's tabs are next to each other: floating, each group in its own little card; compact, separated
    /// by a wider gap. What doesn't fit is behind one `•••` tab whose menu lists the hidden tabs' names.
    fn view_tabs(&mut self, ui: &mut Ui, floating: bool) -> Rect {
        self.reconcile_tabs();
        self.tab_rects.clear();
        let alone = self.family_from_home && !self.families.is_empty() && !self.dirty();
        let tabs: Vec<projects::OpenTab> =
            self.tabs.iter().copied().filter(|t| !alone || matches!(t.owner, projects::TabOwner::Family(_))).collect();
        if tabs.is_empty() {
            self.tab_bar = Rect::NOTHING;
            return Rect::NOTHING;
        }
        let many = self.tabs.len() > 1;
        let active_doc = self.active_doc();
        let mut vis: Vec<TabVis> = Vec::with_capacity(tabs.len());
        for tab in &tabs {
            let name = self.tab_caption(tab);
            let active = tab.sheet == self.front
                && match tab.owner {
                    projects::TabOwner::Project(id) => id == self.project_seq && !matches!(self.sheet, Sheet::Family(..)),
                    projects::TabOwner::Family(id) => active_doc == Some(id),
                };
            let family = match tab.owner {
                projects::TabOwner::Family(id) => Some(self.family_of(id).map(|ed| ed.title().to_string()).unwrap_or_default()),
                projects::TabOwner::Project(_) => None,
            };
            let last_family = matches!(tab.sheet, Sheet::Family(id, _) if self.doc_tabs(id).len() == 1);
            let owner_tabs = self.tabs.iter().filter(|t| t.owner == tab.owner).count();
            let only_project_tab = matches!(tab.owner, projects::TabOwner::Project(_)) && owner_tabs <= 1;
            let has_close = matches!(tab.owner, projects::TabOwner::Project(_)) || many;
            let close_label = if last_family {
                t("Close Family").to_string()
            } else if only_project_tab {
                t("Close Project").to_string()
            } else {
                tf("Close {}", &[&name])
            };
            let font = if active { style::semibold(13.0) } else { FontId::proportional(13.0) };
            let shown = t(&name).to_string();
            let text_w = ui.painter().layout_no_wrap(shown, font, pal().text).size().x;
            let lead = if family.is_some() { 18.0 } else { 0.0 };
            let room = if has_close { 18.0 } else { 0.0 };
            let width = if style::archicad() && family.is_none() { archicad::tab_width(ui, t(&name)) } else { text_w + 24.0 + lead + room };
            vis.push(TabVis { tab: *tab, name, width, active, family, close_label, has_close, tint: self.tab_tint(tab.owner) });
        }
        let grouped = self.tab_groups;
        let fake_label = "•••";
        let fake_w = ui.painter().layout_no_wrap(fake_label.to_string(), FontId::proportional(13.0), pal().text).size().x + 24.0;
        let card_pad = f32::from(crate::style::gap()) + 4.0;
        let card_gap = 0.0f32;
        let group_gap = 10.0f32;
        let cost = |n: usize, with_fake: bool| -> f32 {
            let mut used = 0.0;
            let mut prev: Option<projects::TabOwner> = None;
            let mut started = false;
            for v in vis.iter().take(n) {
                let owner = v.tab.owner;
                if grouped {
                    let new_group = prev != Some(owner);
                    if !started {
                        used += if floating { card_pad } else { 0.0 };
                        started = true;
                    } else if new_group {
                        used += if floating { card_gap + card_pad } else { group_gap };
                    } else {
                        used += 2.0;
                    }
                    prev = Some(owner);
                } else {
                    if !started {
                        used += if floating { card_pad } else { 0.0 };
                        started = true;
                    } else {
                        used += 2.0;
                    }
                }
                used += v.width;
            }
            if with_fake {
                if started {
                    if grouped {
                        used += if floating { card_gap + card_pad } else { group_gap };
                    } else {
                        used += 2.0;
                    }
                } else if floating {
                    used += card_pad;
                }
                used += fake_w;
            }
            used
        };
        let avail = ui.available_width().max(0.0) - 1.0;
        let all = vis.len();
        let visible_count = if cost(all, false) <= avail { all } else { (0..=all).rev().find(|&n| cost(n, true) <= avail).unwrap_or(0) };
        let show_fake = visible_count < all;
        let hidden: Vec<(projects::OpenTab, String)> = vis[visible_count..].iter().map(|v| (v.tab, t(&v.name).to_string())).collect();
        let mut events = TabEvents::default();
        let mut rects: Vec<(Sheet, Rect)> = Vec::new();
        let mut bar = Rect::NOTHING;
        let union = |bar: Rect, r: Rect| if bar == Rect::NOTHING { r } else { bar.union(r) };
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if floating && !grouped {
                let card = style::card([true, false, true, false]).inner_margin(Margin::same(2)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (i, v) in vis.iter().take(visible_count).enumerate() {
                            if i > 0 {
                                ui.add_space(2.0);
                            }
                            let r = draw_view_tab(ui, v, grouped, &mut events);
                            rects.push((v.tab.sheet, r));
                        }
                        if show_fake {
                            if visible_count > 0 {
                                ui.add_space(2.0);
                            }
                            draw_fake_tab(ui, &hidden, &mut events);
                        }
                    });
                });
                bar = union(bar, card.response.rect);
            } else if grouped {
                let mut i = 0;
                while i < visible_count {
                    let owner = vis[i].tab.owner;
                    let start = i;
                    while i < visible_count && vis[i].tab.owner == owner {
                        i += 1;
                    }
                    let end = i;
                    if floating {
                        if start > 0 {
                            ui.add_space(card_gap);
                        }
                        let card = style::card([true, false, true, false]).inner_margin(Margin::same(2)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                for (k, idx) in (start..end).enumerate() {
                                    if k > 0 {
                                        ui.add_space(2.0);
                                    }
                                    let r = draw_view_tab(ui, &vis[idx], grouped, &mut events);
                                    rects.push((vis[idx].tab.sheet, r));
                                }
                            });
                        });
                        bar = union(bar, card.response.rect);
                    } else {
                        if start > 0 {
                            ui.add_space(group_gap);
                        }
                        for (k, idx) in (start..end).enumerate() {
                            if k > 0 {
                                ui.add_space(2.0);
                            }
                            let r = draw_view_tab(ui, &vis[idx], grouped, &mut events);
                            rects.push((vis[idx].tab.sheet, r));
                            bar = union(bar, r);
                        }
                    }
                }
                if show_fake {
                    if floating {
                        if visible_count > 0 {
                            ui.add_space(card_gap);
                        }
                        let card = style::card([true, false, true, false]).inner_margin(Margin::same(2)).show(ui, |ui| {
                            draw_fake_tab(ui, &hidden, &mut events);
                        });
                        bar = union(bar, card.response.rect);
                    } else {
                        if visible_count > 0 {
                            ui.add_space(group_gap);
                        }
                        draw_fake_tab(ui, &hidden, &mut events);
                    }
                }
            } else {
                for (i, v) in vis.iter().take(visible_count).enumerate() {
                    if i > 0 {
                        ui.add_space(2.0);
                    }
                    let r = draw_view_tab(ui, v, grouped, &mut events);
                    rects.push((v.tab.sheet, r));
                    bar = union(bar, r);
                }
                if show_fake {
                    if visible_count > 0 {
                        ui.add_space(2.0);
                    }
                    draw_fake_tab(ui, &hidden, &mut events);
                }
            }
        });
        let _ = row;
        self.tab_rects = rects;
        self.tab_bar = bar.with_max_x(ui.max_rect().right());
        if let Some(g) = events.group_toggle {
            self.tab_groups = g;
            if g {
                self.regroup_tabs();
            }
        }
        if let Some(tab) = events.hidden {
            self.activate_tab(tab.owner, tab.sheet);
        }
        if let Some(tab) = events.clicked {
            self.activate_tab(tab.owner, tab.sheet);
        }
        if let Some(tab) = events.closed {
            let owner_tabs = self.tabs.iter().filter(|t| t.owner == tab.owner).count();
            if owner_tabs <= 1
                && let projects::TabOwner::Project(id) = tab.owner
            {
                let ctx = ui.ctx().clone();
                // Its last tab in the row, with another of its views in a floating window: that view needs the project, and
                // the row keeps a way back to it.
                let floats = if id == self.project_seq {
                    self.floating.iter().any(|f| !matches!(f.sheet, Sheet::Family(..)))
                } else {
                    self.projects.iter().find(|p| p.uid == id).is_some_and(|p| !p.floating.is_empty())
                };
                if !floats {
                    self.request_close_project(id, &ctx);
                }
            } else {
                self.close_tab(tab.owner, tab.sheet);
            }
        }
        if let Some(tab) = events.float {
            let at = self.view_rect.left_top() + vec2(60.0, 60.0);
            if self.bring_owner_forward(tab.owner, tab.sheet) {
                self.float_view(tab.sheet, at);
            }
        }
        if let Some(tab) = events.drag {
            self.tab_drag_owner = Some(tab.owner);
            self.dragging = Some(dock::Drag::View(tab.sheet));
        }
        bar
    }

    /// The schedule on screen: the project's, by id, and as it is (one every project has may be
    /// none of the project's yet).
    pub(crate) fn shown_schedule(&self) -> Option<(Option<Id>, bimcraft_core::model::Schedule)> {
        let m = &self.session.model;
        match self.sheet {
            Sheet::Schedule(cat) => Some(schedule::standard(m, cat)),
            Sheet::Table(id) => match m.elements.get(id) {
                Some(Element::Schedule(sc)) => Some((Some(id), sc.clone())),
                _ => None,
            },
            _ => None,
        }
    }

    /// Apply a pick made on a schedule row: after every view has drawn, so the frame shows one selection everywhere.
    fn apply_pending_pick(&mut self, ctx: &Context) {
        if let Some((ids, mods)) = self.pending_pick.take() {
            self.pick_up(ids, mods);
            ctx.request_repaint();
        }
    }

    fn dialogs(&mut self, ctx: &Context) {
        self.roof_slope_window(ctx);
        self.check_roof_edge_edit();
        self.site_windows(ctx);
        self.type_properties(ctx);
        self.instance_layers_window(ctx);
        self.curtain_location_window(ctx);
        self.delete_rooms_window(ctx);
        self.areas_joined_window(ctx);
        self.group_conflict_window(ctx);
        self.group_split_window(ctx);
        self.keep_to_group();
        self.family_type_properties(ctx);
        self.materials_window(ctx);
        self.key_tables_window(ctx);
        self.keynotes_window(ctx);
        if self.house_colours_open {
            self.house_colours_open = crate::view_house::colours_dialog(ctx, &mut self.house_colours);
        }
        self.favorites_window(ctx);
        self.family_editor_window(ctx);
        self.sync_family_tab();
        self.closing_window(ctx);
        if let Some(p) = self.after_documents.take() {
            self.guard(p, ctx);
        }
        self.new_family_window(ctx);
        self.family_load_dialog(ctx);
        self.family_load_pick_window(ctx);
        self.family_closed_from_home();
        self.snaps_window(ctx);
        self.parameters_window(ctx);
        self.classification_window(ctx);
        self.new_schedule_window(ctx);
        self.new_takeoff_window(ctx);
        self.schedule_window(ctx);
        self.graphics_window(ctx);
        self.filters_window(ctx);
        self.templates_window(ctx);
        self.phasing_window(ctx);
        self.display_window(ctx);
        self.background_window(ctx);
        self.view_range_window(ctx);
        self.halftone_window(ctx);
        self.routing_preferences_window(ctx);
        self.family_range_window(ctx);
        self.family_override_window(ctx);
        self.project_info_window(ctx);
        self.reinforce_window(ctx);
        self.framing_window(ctx);
        self.steel_window(ctx);
        self.schedule_exchange_windows(ctx);
        self.schedule_check_windows(ctx);
        self.rebar_detail_window(ctx);
        self.line_weights_window(ctx);
        self.object_styles_window(ctx);
        self.line_styles_window(ctx);
        self.select_title_block_window(ctx);
        self.fill_patterns_window(ctx);
        self.text_type_window(ctx);
        self.viewport_type_window(ctx);
        self.text_types_window(ctx);
        self.table_editor_window(ctx);
        self.dimension_type_window(ctx);
        self.spot_type_window(ctx);
        self.spot_elevation_type_window(ctx);
        self.level_type_window(ctx);
        self.tag_type_window(ctx);
        self.tag_all_window(ctx);
        self.keynote_window(ctx);
        self.tag_check_window(ctx);
        self.guard_check_window(ctx);
        self.section_type_window(ctx);
        self.elevation_type_window(ctx);
        self.curtain_editor_window(ctx);
        self.railing_editor_window(ctx);
        self.go_to_view_window(ctx);
        self.curtain_message(ctx);
        self.grid_type_window(ctx);
        self.dimension_text_window(ctx);
        self.standards_window(ctx);
        self.codes_window(ctx);
        self.plants_window(ctx);
        self.findings_window(ctx);
        self.coordinates_window(ctx);
        self.options_window(ctx);
        self.manage_links_window(ctx);
        self.coordination_window(ctx);
        self.asset_manager_window(ctx);
        self.family_browser_window(ctx);
        self.pdf_page_window(ctx);
        self.purge_window(ctx);
        self.cowork_window(ctx);
        self.lend_window(ctx);
        self.quit_window(ctx);
        self.knock_window(ctx);
        self.pyaddins_windows(ctx);
        if std::mem::take(&mut self.link_dialog) {
            self.link_model_dialog(ctx);
        }
        if std::mem::take(&mut self.cloud_dialog) {
            self.point_cloud_dialog(ctx);
        }
        self.point_cloud_window(ctx);
        if let Some(link) = self.cad_dialog.take() {
            self.import_cad_dialog(ctx, link);
        }
        self.import_cad_window(ctx);
        self.link_window(ctx);
        self.find_replace_window(ctx);
        self.spelling_window(ctx);
        self.select_by_id_window(ctx);
        self.run_script_window(ctx);
        self.work_plane_window(ctx);
        self.ids_of_selection_window(ctx);
        self.note_selection();
        self.selection_history_window(ctx);
        self.paste_window(ctx);
        self.duplicate_window(ctx);
        self.scale_window(ctx);
        self.array_window(ctx);
        self.selection_filter_window(ctx);
        self.shortcuts_window(ctx);
        // The preset editor is the dialog on top: Escape closes it alone, leaving the Settings window behind it open.
        if self.preset_editor.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.preset_editor = None;
        }
        self.settings_window(ctx);
        self.welcome_window(ctx);
        self.startup_splash(ctx);
        self.project_units_window(ctx);
        self.preset_editor_window(ctx);
        self.new_project_window(ctx);
        self.plugins_window(ctx);
        self.plugin_report_window(ctx);
        self.plugin_update_window(ctx);
        self.plugin_form_window(ctx);
        self.background_grid_window(ctx);
        self.stair_display_window(ctx);
        self.tag_drawn_window(ctx);
        self.underlay_window(ctx);
        self.area_plan_window(ctx);
        self.area_types_window(ctx);
        self.installing_box(ctx);
        self.importing_box(ctx);
        self.opening_box(ctx);
        self.cloud_reading_box(ctx);
        self.index_delete_box(ctx);
        self.index_offer_box(ctx);
        self.report_window(ctx);
        self.export_window(ctx);
        self.publisher_window(ctx);
        self.print_sets_window(ctx);
        self.revisions_window(ctx);
        self.sheet_revisions_window(ctx);
        self.name_set_window(ctx);
        self.browser_org_window(ctx);
        if self.pending.is_none() {
            self.recovery_window(ctx);
            crate::tabcolors::window(self, ctx);
        }
        let Some(pending) = self.pending.clone() else { return };
        #[derive(PartialEq)]
        enum Choice {
            Save,
            Discard,
            Cancel,
        }
        let mut choice = None;
        let name = self.session.model.name.clone();
        let r = Modal::new(UiId::unique("unsaved"), tf("Save changes to {}?", &[&name])).icon(crate::icons::Icon::Save).width(580.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    if self.central.is_some() {
                        ui.label(t("Save publishes your changes to the central model. Don't Save discards your unpublished edits."));
                    } else {
                        ui.label(t("If you don't, the changes since it was last saved are lost."));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (label, c) in [("Save", Choice::Save), (msg!("Don't Save"), Choice::Discard), ("Cancel", Choice::Cancel)] {
                            if ui.button(t(label)).clicked() {
                                choice = Some(c);
                            }
                        }
                    });
                });
            },
        );
        if choice.is_some() || r.should_close() {
            self.pending = None;
        }
        match choice {
            Some(Choice::Save) => self.save(ctx, Some(pending)),
            Some(Choice::Discard) => {
                self.discard_open = matches!(&pending, Pending::OpenPath(_) | Pending::Open);
                if matches!(pending, Pending::Close | Pending::Update) {
                    // A central discard must give the borrowed elements back. A failed release keeps the tab open.
                    if self.central.is_some() {
                        if !self.leave_central() {
                            return;
                        }
                    } else {
                        self.quit_discarded.insert(self.project_seq);
                    }
                }
                self.proceed(pending, ctx);
            }
            _ => {}
        }
    }
}

impl BimApp {
    /// Cut a window's `events` for one frame after the first complete click, and hold the rest, in order, for the frames
    /// after (true while any is held). egui takes where a click was, and what lay under it, from the pointer's last position
    /// in the frame, and counts two clicks in a frame as one: a hand that moves on between one frame and the next, as in
    /// fast drawing, would click somewhere else, or once. A press and its release within egui's click distance stay in one
    /// frame, so a slow frame doesn't time the click past egui's click limit; a move past that distance (a drag or a flick)
    /// still splits them at the press.
    pub(crate) fn pace(&mut self, events: &mut Vec<Event>) -> bool {
        let mut all = std::mem::take(&mut self.held);
        all.append(events);
        if let Some(cut) = pace_cut(&all) {
            self.held = all.split_off(cut + 1);
        }
        *events = all;
        !self.held.is_empty()
    }
}

/// Where a frame's `events` stop: after the first complete click (a press and its release, with no movement past egui's
/// click distance and no other button in between), else after the first pointer button event. The events after the cut wait
/// for the next frame, so the click's widget is read at the button and two clicks never share a frame.
fn pace_cut(events: &[Event]) -> Option<usize> {
    let max_dist = egui::InputOptions::default().max_click_dist;
    for (i, event) in events.iter().enumerate() {
        let Event::PointerButton { pos, button, pressed: true, .. } = event else {
            if matches!(event, Event::PointerButton { .. }) {
                return Some(i);
            }
            continue;
        };
        for (j, next) in events.iter().enumerate().skip(i + 1) {
            match next {
                Event::PointerMoved(at) if at.distance(*pos) > max_dist => return Some(i),
                Event::PointerButton { pos: up, button: up_button, pressed: false, .. } if up_button == button => {
                    return Some(if up.distance(*pos) > max_dist { i } else { j });
                }
                Event::PointerButton { .. } => return Some(i),
                _ => {}
            }
        }
        return Some(i);
    }
    None
}

/// Whether an event is pointer, keyboard or clipboard input: a frame with one skips the pacer's software budget wait.
fn is_input_event(event: &Event) -> bool {
    matches!(
        event,
        Event::PointerMoved(_)
            | Event::PointerButton { .. }
            | Event::PointerGone
            | Event::Key { .. }
            | Event::Text(_)
            | Event::MouseWheel { .. }
            | Event::Zoom(_)
            | Event::Rotate(_)
            | Event::Ime(_)
            | Event::Touch { .. }
            | Event::Copy
            | Event::Cut
            | Event::Paste(_)
            | Event::PasteImage(_)
            | Event::MiddleClickPaste { .. }
    )
}

impl BimApp {
    /// The window draws on `adapter`, a software adapter (`pacing::software`): its frames are paced by their cost, and the status
    /// bar says so once.
    pub fn software_rendering(&mut self, adapter: &str) {
        self.software_adapter = Some(adapter.to_string());
        if let Some(pacer) = self.frames.as_mut() {
            pacer.software = true;
        }
        if !self.status.error {
            self.status = Status {
                text: t("No graphics card found: drawing in software, frame rate limited").to_string(),
                error: false,
                folders: Vec::new(),
            };
        }
    }

    /// Where the window paces its own frames: the surface for its adapter, set once (`pacing::surface_for`), and the wait that keeps
    /// frames from coming closer than the monitor's refresh, the user's limit and, on a software adapter, the frames' work. Only a
    /// frame's first pass waits: a sizing pass egui asks for comes at once, and a frame with pointer or keyboard input skips the
    /// software budget wait so input isn't delayed.
    fn pace_frame(&mut self, ctx: &Context, host: &mut dyn Host) {
        let limit = self.frame_limit;
        if ctx.current_pass_index() > 0 {
            return;
        }
        let input = std::mem::take(&mut self.frame_input);
        let Some(pacer) = self.frames.as_mut() else { return };
        if !pacer.configured {
            let (software, monitor) = (pacer.software, pacer.monitor);
            host.configure_surface(&mut |backend, config| pacing::surface_for(backend, software, monitor, config));
            pacer.configured = true;
        }
        pacer.limit = limit;
        if !pacer.active() {
            return;
        }
        // The host counts the previous frame's total time, the pacer's wait included: leave the wait out, so the running
        // average is the frame's own work and the wait never feeds back into the next frame's budget.
        if let Some(cpu) = host.cpu_usage().filter(|cpu| cpu.is_finite()) {
            let waited = pacer.slept.0.as_secs_f32();
            pacer.took(std::time::Duration::from_secs_f32((cpu - waited).max(0.0)));
        }
        let now = std::time::Instant::now();
        let monitor = if pacer.monitor { pacer.every(now, || host.refresh_millihertz()) } else { std::time::Duration::ZERO };
        let every = pacer.every_for(monitor, input);
        let wait = pacer.wait(now, every);
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
    }
}

/// What draws the window and shows it, as the app's frames need it: eframe's on a graphics card (`eframe::Frame`), or the
/// processor's on a machine without one (`software`).
pub trait Host {
    /// The monitor's refresh rate, where it says.
    fn refresh_millihertz(&self) -> Option<u32>;
    /// What the frame before took the window, in seconds, the pacer's wait included.
    fn cpu_usage(&self) -> Option<f32>;
    /// Sets the wgpu surface once its adapter is known, by `choose` (backend and present configuration to configuration); a host
    /// without one does nothing.
    fn configure_surface(
        &mut self,
        choose: &mut dyn FnMut(eframe::wgpu::Backend, eframe::egui_wgpu::SurfaceConfig) -> eframe::egui_wgpu::SurfaceConfig,
    );
}

impl Host for eframe::Frame {
    fn refresh_millihertz(&self) -> Option<u32> {
        self.winit_window()?.current_monitor()?.refresh_rate_millihertz()
    }

    fn cpu_usage(&self) -> Option<f32> {
        self.info().cpu_usage
    }

    fn configure_surface(
        &mut self,
        choose: &mut dyn FnMut(eframe::wgpu::Backend, eframe::egui_wgpu::SurfaceConfig) -> eframe::egui_wgpu::SurfaceConfig,
    ) {
        if let Some(state) = self.wgpu_render_state() {
            let backend = state.adapter.get_info().backend;
            if let Some(current) = self.wgpu_surface_config() {
                let config = choose(backend, current);
                if config != current {
                    self.set_wgpu_surface_config(config);
                }
            }
        }
    }
}

impl BimApp {
    /// Runs before each pass, and while the window is hidden too: agents and a Co-Work session's guests are answered when the
    /// window is minimised.
    pub fn logic_on(&mut self, ctx: &Context, host: &mut dyn Host) {
        self.pace_frame(ctx, host);
        if let Some(mut bench) = self.bench.take() {
            // The host counts the frame before's wait as its processor time.
            let slept = self.frames.as_ref().map_or(0.0, |p| p.slept.0.as_secs_f32());
            bench.step(self, ctx, (host.cpu_usage().unwrap_or(0.0) - slept).max(0.0));
            self.bench = Some(bench);
        }
        self.pump(ctx);
    }

    /// Tab over the plan cycles through what's under the cursor, as in Revit (or moves between a shape's numbers),
    /// rather than moving the keyboard between widgets.
    pub fn input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        if let Some(bench) = self.bench.as_mut() {
            bench.input(raw);
        }
        self.frame_input = false;
        self.pace(&mut raw.events);
        raw.events.append(&mut self.forwarded);
        // Input isn't kept waiting for a slow software frame's rest.
        self.frame_input = raw.events.iter().any(is_input_event);
        // Flying, the pointer is hidden (and on X11, which can't lock it, still roams the window): a click would act on
        // whatever it happens to be over.
        if self.orbit.fly.is_some() {
            raw.events.retain(|e| !matches!(e, Event::PointerButton { .. }));
        }
        scrolling::take(ctx, &mut raw.events);
        // The family document's views take Tab themselves (F10c), the project's canvas being out of sight. Tab steps the
        // reading's fields; Shift+Tab steps the lines of the wall under the pointer, which a chain in hand would
        // otherwise never reach, `Tab` being the fields' from its first point on. Where no chain is drawn, it is Tab.
        // A note being written has Tab for its lists.
        if self.canvas.hovering() && self.active_family().is_none() && self.note_edit.is_none() && !ctx.egui_wants_keyboard_input() {
            for event in &raw.events {
                if let Event::Key { key: Key::Tab, pressed: true, modifiers, .. } = event {
                    if modifiers.shift {
                        self.face_cycle = true;
                    } else {
                        self.tab_cycle = true;
                    }
                }
            }
            raw.events.retain(|e| !matches!(e, Event::Key { key: Key::Tab, .. }));
        }
    }
}

/// eframe's window: the app's frames on a graphics card, through wgpu.
impl eframe::App for BimApp {
    /// Nothing behind what the window paints where its dialogs' windows are see-through: their round corners show the desktop.
    /// The main window paints all of itself.
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        // Else eframe's own choice.
        let _ = visuals;
        if self.round_windows { [0.0; 4] } else { egui::Color32::from_rgba_unmultiplied(12, 12, 12, 180).to_normalized_gamma_f32() }
    }

    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.logic_on(ctx, frame);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.show_with_parent(ui, Some(frame));
    }

    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) {
        self.input_hook(ctx, raw);
    }
}
