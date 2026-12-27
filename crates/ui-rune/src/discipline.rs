//! The discipline dialogs (Reinforce, Quantities, Electrical Settings, a stair type's page, a curtain wall's pattern): egui has each as a
//! window of its own; here each is a [`Discipline`], the dialog described as data, and one widget (`ui/discipline.rs`) draws every one. A
//! dialog says what is on it (sections of rows of cells: words, boxes to type in, lists to choose from, buttons), keeps what is typed, and
//! does what a button asks through a [`Host`], which is the `Session` (a refusal comes back as words, said inside the dialog). So a dialog
//! is tested with no window: press, read the commands it made, read what it says.
//!
//! The pure parts of these dialogs (which fields a kind of host has, how a field is read) are in each dialog's module. Commands that
//! already do the job through the generic form (`forms.rs`) stay there: a dialog here is only for what the egui window once had a dialog
//! of its own for.

use bimcraft_core::ids::Id;
use bimcraft_core::model::Model;
use rune::TextEdit;
use serde_json::Value;

pub mod codecheck;
pub mod curtain;
pub mod electrical;
pub mod frame_rule;
pub mod framing_members;
pub mod framing_report;
pub mod framing_system;
pub mod ids_of_selection;
pub mod linkset;
pub mod mapdraw;
pub mod mapsystem;
pub mod patternlines;
pub mod pluginpanel;
pub mod plugins;
pub mod purge;
pub mod pyaddins;
pub mod quantities;
pub mod ramptype;
pub mod rebardetail;
pub mod reinforce;
pub mod report;
pub mod ruletree;
pub mod script;
pub mod select_by_id;
pub mod snapset;
pub mod stairtype;
pub mod standards;
pub mod subset;
pub mod underlayset;
pub mod viewrange;

/// A cell of a row.
#[derive(Clone)]
pub enum Cell {
    /// Words: a label, a number read from a reply, a note. `strong` for a heading.
    Text { text: String, strong: bool, width: f32 },
    /// A box typed in: the place of its text in the dialog's edits, its name for a screen reader and what it shows while empty.
    Field { edit: usize, name: String, hint: String, width: f32 },
    /// A box of several lines, `rows` tall.
    Area { edit: usize, name: String, hint: String, width: f32, rows: usize },
    /// A list to choose from: the place of its choices in `Discipline::choice`.
    Pick { pick: usize, width: f32 },
    /// A button: what it asks of `Discipline::press` (an action and which row it is of), its words and whether it can be pressed now.
    Button { action: &'static str, arg: usize, label: String, on: bool },
    /// A button that asks the system's Open dialog for a file first (the kinds of file it offers, by extension) and tells
    /// `Discipline::picked` which file: its action, which row it is of, its words and whether it can be pressed now.
    Open { action: &'static str, arg: usize, label: String, on: bool, kinds: &'static [&'static str] },
    /// A drawn cell (a dial, a map, a pattern): the dialog says what is on it (`Discipline::drawing`) and, when `live`, takes the pointer on it
    /// (`Discipline::gesture`). Its place among the dialog's drawn cells is `id`, and `label` says what it shows to a screen reader.
    Canvas { id: usize, width: f32, height: f32, label: String, live: bool },
    /// A check box: pressing it asks `Discipline::press` for `action` (which turns it, `arg` saying which), its words and whether it can be
    /// changed now.
    Check { action: &'static str, arg: usize, label: String, on: bool, enabled: bool },
}

impl Cell {
    pub fn text(text: impl Into<String>, width: f32) -> Cell {
        Cell::Text { text: text.into(), strong: false, width }
    }

    pub fn head(text: impl Into<String>, width: f32) -> Cell {
        Cell::Text { text: text.into(), strong: true, width }
    }

    pub fn field(edit: usize, name: impl Into<String>, hint: impl Into<String>, width: f32) -> Cell {
        Cell::Field { edit, name: name.into(), hint: hint.into(), width }
    }

    pub fn button(action: &'static str, arg: usize, label: impl Into<String>, on: bool) -> Cell {
        Cell::Button { action, arg, label: label.into(), on }
    }

    pub fn canvas(id: usize, width: f32, height: f32, label: impl Into<String>, live: bool) -> Cell {
        Cell::Canvas { id, width, height, label: label.into(), live }
    }

    pub fn open(action: &'static str, arg: usize, label: impl Into<String>, on: bool, kinds: &'static [&'static str]) -> Cell {
        Cell::Open { action, arg, label: label.into(), on, kinds }
    }
}

/// What the pointer did on a drawn cell, in the cell's own points from its top left. A drag's `dx` and `dy` are the travel since the press.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Down {
        x: f32,
        y: f32,
    },
    Move {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    Up {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        cancelled: bool,
    },
    /// A wheel notch: `dy` is positive to zoom in.
    Wheel {
        x: f32,
        y: f32,
        dy: f32,
    },
}

/// A titled group of rows, each a row of cells side by side.
pub struct Section {
    pub title: String,
    pub rows: Vec<Vec<Cell>>,
}

impl Section {
    pub fn new(title: impl Into<String>, rows: Vec<Vec<Cell>>) -> Section {
        Section { title: title.into(), rows }
    }
}

/// What a list offers: its name for a screen reader, the choices and the one in force.
pub struct Choice {
    pub name: String,
    pub options: Vec<String>,
    pub current: Option<usize>,
}

/// A button of the dialog's foot: the action it asks, its words, and whether it is the one that goes ahead.
pub struct Foot {
    pub action: &'static str,
    pub label: String,
    pub primary: bool,
    pub on: bool,
    /// A file the button asks the system's dialog for before it does anything (the name it suggests); `Discipline::saved` is told where.
    pub file: Option<String>,
    /// The kinds of file that dialog offers: a name and the extensions of each.
    pub filters: &'static [(&'static str, &'static [&'static str])],
}

impl Foot {
    pub fn new(action: &'static str, label: impl Into<String>, primary: bool) -> Foot {
        Foot { action, label: label.into(), primary, on: true, file: None, filters: &[] }
    }
}

/// What a press does to the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Keep,
    Close,
}

/// What a discipline dialog needs of the window: the project, what is selected, and the engine. A refusal is the core's words.
pub trait Host {
    fn model(&self) -> &Model;
    fn selection(&self) -> &[Id];
    /// Says something in the status bar.
    fn say(&mut self, text: String);
    /// One command.
    fn execute(&mut self, name: &str, params: &Value) -> Result<Value, String>;
    /// Several commands as one undo step, all or nothing; what each made.
    fn batch(&mut self, label: &str, commands: &[(&'static str, Value)]) -> Result<Vec<Value>, String>;
    /// The snaps in force on the plan (no command holds them: they are the window's).
    fn snaps_in_force(&self) -> bimcraft_core::snap::Snaps {
        bimcraft_core::snap::Snaps::default()
    }
    /// Puts `snaps` in force: the next point picked lands by them.
    fn put_snaps(&mut self, _snaps: bimcraft_core::snap::Snaps) {}
    /// Whether a free point goes to the nearest crossing of the plan's enabled background grid, and putting that in force.
    fn grid_snapping_in_force(&self) -> bool {
        false
    }
    fn put_grid_snapping(&mut self, _on: bool) {}
    /// Opens the generic form of `command` in place of the dialog: the dialog asks to be closed in the same breath.
    fn open_form(&mut self, _command: &'static str) {}
    /// The plan on screen, when it is one that can have an underlay (Underlay Settings is of that plan).
    fn plan_shown(&self) -> Option<Id> {
        None
    }
    /// Makes `ids` the selection (Filter's OK, a finding's Select).
    fn keep_selected(&mut self, _ids: Vec<Id>) {}
    /// Shows `level`'s plan and frames `extent` (`[[x, y], [x, y]]`, mm) with some room round it.
    fn show_plan_extent(&mut self, _level: Id, _extent: [[f64; 2]; 2]) {}
    /// The plugins of the folder, as they were last read.
    fn plugins(&self) -> &bimcraft_plugin::Plugins;
    /// Switches a plugin on or off; its commands are put in the session's registry again.
    fn plugins_set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String>;
    /// Grants or takes back a permission of a plugin: the grant is what lets a call reach the disk.
    fn plugins_permit(&mut self, id: &str, permission: &str, granted: bool) -> Result<(), String>;
    /// Reads the folder again, keeping the plugins' state and the log.
    fn plugins_refresh(&mut self);
    /// Puts text on the system clipboard.
    fn copy_text(&mut self, text: String);
    /// What a PyAddin's process said since the last frame, its requests answered as an agent's are (checked, and never one that replaces the
    /// project); the window is drawn again when it changed something.
    fn poll_run(&mut self, run: &mut bimcraft_pyaddins::Run) -> Vec<bimcraft_pyaddins::Event>;
    /// Where the undo history stands, for `squash`.
    fn undo_mark(&mut self) -> bimcraft_core::engine::Mark;
    /// The undo steps made since `mark` as one, named `label`.
    fn squash(&mut self, mark: &bimcraft_core::engine::Mark, label: &'static str);
    /// What is selected, as a script asked.
    fn select_ids(&mut self, ids: Vec<Id>);
    /// A script tried: the core's dry run, which changes nothing and says what it would make, change and take away.
    fn script_try(&mut self, text: &str) -> Result<Value, String>;
    /// A script run, all or nothing and one undo step; what each line made.
    fn script_run(&mut self, text: &str) -> Result<Vec<Value>, String>;
    /// Shows the view an element is (a sheet, a section, a schedule, a reinforcement detail, a 3D view), as the browser's row does.
    fn show_made(&mut self, _id: Id) {}
    /// What a dialog kept of what was typed the last time, by a key of its own (Reinforce's boxes, for the kind of host): none the first time.
    fn kept_texts(&self, _key: &str) -> Option<Vec<String>> {
        None
    }
    /// A dialog keeps what was typed for the next time it opens on the same key.
    fn keep_texts(&mut self, _key: &str, _texts: Vec<String>) {}
    /// The PyAddins folder was read again: the ribbon's buttons made of its scripts are read again too.
    fn pyaddin_buttons_changed(&mut self) {}
    /// A framing system's contour is to be drawn (Framing System's Edit Boundary): the window puts the tool in hand.
    fn framing_boundary(&mut self, _id: Id) {}
    /// Place Members: the window puts the two-click tool in hand for a system or a host.
    fn framing_place(&mut self, _system: Option<Id>, _host: Option<Id>) {}
    /// The members table for the system or host selected.
    fn framing_members(&mut self, _system: Option<Id>, _host: Option<Id>) {}
    /// Remember the framing rule Frame used.
    fn framing_chose_rule(&mut self, _rule: &str) {}
}

/// One place on a [`Picture`]: a rectangle to scale (points, from the picture's top left) that a click picks.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// x, y, width and height.
    pub rect: [f32; 4],
    pub fill: [u8; 3],
    /// A bar through the middle of the rectangle, this many points thick, which is all that is drawn of it; 0 fills the rectangle.
    pub bar: f32,
    pub picked: bool,
    /// What a screen reader calls it.
    pub name: String,
    /// What a click asks of `Discipline::press`: `pick` (alone), or `pick_add` (with Shift), with this.
    pub arg: usize,
}

/// A drawing to scale that a dialog shows above its rows: patches that take clicks, and words round them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub width: f32,
    pub height: f32,
    pub patches: Vec<Patch>,
    /// Words at a place of the picture (the point is the text's top left).
    pub labels: Vec<(f32, f32, String)>,
    /// Said at the top of the picture.
    pub hint: String,
}

/// A dialog described as data.
pub trait Discipline {
    fn title(&self) -> String;
    /// A line under the title.
    fn about(&self) -> String {
        String::new()
    }
    fn width(&self) -> f32 {
        720.0
    }
    /// The pages, when the dialog has them, and the one shown. A page is chosen by `press("tab", page)`.
    fn tabs(&self) -> Vec<String> {
        Vec::new()
    }
    fn tab(&self) -> usize {
        0
    }
    /// The dialog has just been opened: what it shows at once is asked of the project here.
    fn opened(&mut self, _host: &mut dyn Host) {}
    /// The drawing a dialog shows above the rows, when the dialog has one.
    fn picture(&self) -> Option<Picture> {
        None
    }
    /// The key of the dialog's root. A dialog of which there can be several, such as a report, gives each its own so
    /// the new one opens with fresh scroll positions instead of the last one's.
    fn dialog_key(&self) -> String {
        "discipline".into()
    }
    /// Whether the dialog's body scrolls sideways as well as down, for content wider than the dialog (a report).
    fn scrolls_both(&self) -> bool {
        false
    }
    fn sections(&self) -> Vec<Section>;
    fn edit(&self, i: usize) -> Option<&TextEdit>;
    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit>;
    fn choice(&self, _pick: usize) -> Option<Choice> {
        None
    }
    /// Every frame: a dialog that has something running takes what it said. True when something changed.
    fn tick(&mut self, _host: &mut dyn Host) -> bool {
        false
    }
    /// Whether something is running, so the window keeps asking for frames.
    fn busy(&self) -> bool {
        false
    }
    /// Choice `option` of list `pick` was taken.
    fn choose(&mut self, _pick: usize, _option: usize, _host: &mut dyn Host) {}
    /// The system's dialog answered a button that asked for a file (`Foot::file`): where to write.
    fn saved(&mut self, _action: &str, _path: std::path::PathBuf, _host: &mut dyn Host) -> Outcome {
        Outcome::Keep
    }
    /// The system's Open dialog answered a `Cell::Open`: the file chosen.
    fn picked(&mut self, _action: &str, _arg: usize, _path: std::path::PathBuf, _host: &mut dyn Host) -> Outcome {
        Outcome::Keep
    }
    /// What the drawn cell `id` shows, in the colours of a dark or a light window.
    fn drawing(&self, _id: usize, _dark: bool) -> Option<rune::Shape> {
        None
    }
    /// A number that changes whenever what the drawn cell `id` shows does: the picture is made again only then.
    fn stamp(&self, _id: usize) -> u64 {
        0
    }
    /// A pointer's gesture on the drawn cell `id`.
    fn gesture(&mut self, _id: usize, _gesture: Gesture, _host: &mut dyn Host) {}
    /// A button was pressed (a cell's or the foot's). What it asks of the project goes through `host`.
    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome;
    /// Enter (or the platform's submit chord) in a text area asked to go ahead; the default does nothing.
    fn submit(&mut self, _host: &mut dyn Host) -> Outcome {
        Outcome::Keep
    }
    fn foot(&self) -> Vec<Foot>;
    /// What a command said besides what it did: the check's notes, a summary.
    fn notes(&self) -> Vec<String> {
        Vec::new()
    }
    /// What stopped the last press: the dialog's own complaint or the core's refusal.
    fn error(&self) -> Option<&str> {
        None
    }
}

/// The dialogs there are, and how Find and the menus name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Reinforce,
    Materials,
    SteelList,
    CutPlan,
    Electrical,
    StairType,
    CurtainPattern,
    /// Manage > Snaps.
    Snaps,
    /// Filter on the selection.
    SelectionFilter,
    /// Manage > Inquiry > Select by ID.
    ById,
    /// Manage > Inquiry > IDs of Selection.
    Ids,
    /// Manage > Technical Standards.
    TechnicalStandards,
    /// Manage > Building Codes: the check and each discipline's code.
    BuildingCodes,
    /// Manage > Manage Links.
    ManageLinks,
    /// Manage > Project Location > Map System.
    MapSystem,
    /// Manage > Fill Patterns > Edit Lines.
    PatternLines,
    RampType,
    RunScript,
    PyAddins,
    Plugins,
    RebarDetail,
    /// Underlay Settings (UD): the plan on screen's underlay.
    UnderlaySettings,
    /// Manage > Purge Unused (PU).
    PurgeUnused,
    /// Structure > Framing > Framing System.
    FramingSystem,
    /// Structure > Framing > Place Members.
    FramingMembers,
    /// Frame's choice among several framing rules.
    FrameRule,
}

impl Kind {
    pub const ALL: [Kind; 26] = [
        Kind::Reinforce,
        Kind::Materials,
        Kind::SteelList,
        Kind::CutPlan,
        Kind::Electrical,
        Kind::StairType,
        Kind::CurtainPattern,
        Kind::Snaps,
        Kind::SelectionFilter,
        Kind::ById,
        Kind::Ids,
        Kind::TechnicalStandards,
        Kind::BuildingCodes,
        Kind::ManageLinks,
        Kind::MapSystem,
        Kind::PatternLines,
        Kind::RampType,
        Kind::RunScript,
        Kind::PyAddins,
        Kind::Plugins,
        Kind::RebarDetail,
        Kind::UnderlaySettings,
        Kind::PurgeUnused,
        Kind::FramingSystem,
        Kind::FramingMembers,
        Kind::FrameRule,
    ];

    /// Its name in Find, and Revit's shortcut where egui has one.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Reinforce => "Reinforce",
            // The Quantities window's Materials page: not "Materials", which Manage > Materials is.
            Kind::Materials => "Quantities",
            Kind::SteelList => "Steel List",
            Kind::CutPlan => "Cut Plan",
            Kind::Electrical => "Electrical Settings",
            Kind::StairType => "Stair Type",
            Kind::CurtainPattern => "Edit Pattern",
            Kind::Snaps => "Snaps",
            Kind::SelectionFilter => "Filter",
            Kind::ById => "Select by ID",
            Kind::Ids => "IDs of Selection",
            Kind::TechnicalStandards => "Technical Standards",
            Kind::BuildingCodes => "Building Codes",
            Kind::ManageLinks => "Manage Links",
            Kind::MapSystem => "Map System",
            Kind::PatternLines => "Fill Pattern Lines",
            Kind::RampType => "Ramp Type",
            Kind::RunScript => "Run Script",
            Kind::PyAddins => "PyAddins",
            Kind::Plugins => "Plugins",
            Kind::RebarDetail => "Reinforcement Detail",
            Kind::UnderlaySettings => "Underlay Settings",
            Kind::PurgeUnused => "Purge Unused",
            Kind::FramingSystem => "Framing System",
            Kind::FramingMembers => "Framing Members",
            Kind::FrameRule => "Frame",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Kind::Reinforce => "RF",
            Kind::Materials => "QT",
            Kind::SteelList => "BL",
            Kind::CutPlan => "CU",
            Kind::PyAddins => "PY",
            Kind::RebarDetail => "DD",
            Kind::BuildingCodes => "BC, CK",
            Kind::RunScript => "RS",
            Kind::UnderlaySettings => "UD",
            Kind::PurgeUnused => "PU",
            Kind::FramingSystem
            | Kind::FramingMembers
            | Kind::FrameRule
            | Kind::Electrical
            | Kind::StairType
            | Kind::CurtainPattern
            | Kind::Snaps
            | Kind::SelectionFilter
            | Kind::ById
            | Kind::Ids
            | Kind::TechnicalStandards
            | Kind::ManageLinks
            | Kind::MapSystem
            | Kind::PatternLines
            | Kind::RampType
            | Kind::Plugins => "",
        }
    }

    /// The command whose generic form this dialog stands in for: Find leaves that command's row out, and its shortcut or chord opens the
    /// dialog.
    pub fn command(self) -> Option<&'static str> {
        match self {
            Kind::Reinforce => Some("reinforce"),
            Kind::Materials => Some("quantities"),
            Kind::SteelList => Some("steel_list"),
            Kind::CutPlan => Some("cut_plan"),
            Kind::ById => Some("select_by_id"),
            Kind::Ids => Some("ids_of"),
            Kind::RebarDetail => Some("rebar_detail"),
            Kind::BuildingCodes => Some("building_code"),
            Kind::PurgeUnused => Some("purge"),
            Kind::FramingSystem => Some("framing_system"),
            Kind::FramingMembers => Some("framing_members"),
            _ => None,
        }
    }

    /// The dialog a command stands in for (`command`'s other way).
    pub fn of_command(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.command() == Some(id))
    }

    /// The dialog a desktop shortcut's label names: the codes no command has the label of (PY, RS, CK and UD).
    pub fn of_desktop(label: &str) -> Option<Kind> {
        match label {
            "Underlay Settings" => Some(Kind::UnderlaySettings),
            "Player" => Some(Kind::PyAddins),
            "Run Script" => Some(Kind::RunScript),
            "Code Check" => Some(Kind::BuildingCodes),
            _ => None,
        }
    }

    /// The dialog opened on the project: what is selected says which host. Why not, in words.
    pub fn open(self, m: &Model, selection: &[Id]) -> Result<Box<dyn Discipline>, String> {
        match self {
            Kind::Reinforce => reinforce::Reinforce::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::Materials => Ok(Box::new(quantities::Quantities::open(quantities::Page::Materials, m, selection))),
            Kind::SteelList => Ok(Box::new(quantities::Quantities::open(quantities::Page::List, m, selection))),
            Kind::CutPlan => Ok(Box::new(quantities::Quantities::open(quantities::Page::Plan, m, selection))),
            Kind::Electrical => Ok(Box::new(electrical::Electrical::open(m))),
            Kind::StairType => stairtype::StairType::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::CurtainPattern => curtain::Pattern::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::Snaps => Ok(Box::new(snapset::SnapSet::open())),
            Kind::SelectionFilter => subset::Subset::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::ById => Ok(Box::new(select_by_id::SelectById::open())),
            Kind::Ids => ids_of_selection::Ids::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::TechnicalStandards => Ok(Box::new(standards::Standards::open(m))),
            Kind::BuildingCodes => Ok(Box::new(codecheck::CodeCheck::open())),
            Kind::ManageLinks => Ok(Box::new(linkset::LinkSet::open())),
            Kind::MapSystem => Ok(Box::new(mapsystem::MapSystem::open(m))),
            Kind::PatternLines => patternlines::PatternLines::open(m).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::RampType => ramptype::RampType::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::RunScript => Ok(Box::new(script::Script::open())),
            Kind::Plugins => Ok(Box::new(plugins::PluginsDialog::new())),
            Kind::RebarDetail => rebardetail::RebarDetail::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::UnderlaySettings => Ok(Box::new(underlayset::UnderlaySet::open())),
            Kind::PurgeUnused => Ok(Box::new(purge::Purge::open())),
            Kind::FramingSystem => framing_system::SystemDialog::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::FramingMembers => framing_members::MembersDialog::open(m, selection).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::FrameRule => frame_rule::FrameRule::open(m).map(|s| Box::new(s) as Box<dyn Discipline>),
            Kind::PyAddins => {
                // The user's folder, with the samples put in it once; a test leaves it alone.
                let store = if cfg!(test) { None } else { bimcraft_pyaddins::Store::default_store() };
                if let Some(store) = &store {
                    store.seed();
                }
                Ok(Box::new(pyaddins::PyAddins::open(store, m)))
            }
        }
    }
}

/// The text of a field of a discipline dialog, whole: a note longer than a box is still the note. What is typed is hostile like any text, so
/// each dialog reads it as a name or a number and the core's own limits (`MAX_TEXT`) are the ones that refuse.
pub fn typed(edit: &TextEdit) -> String {
    edit.text.clone()
}

/// The edits of a discipline dialog from the texts they start with.
pub fn edits<I: IntoIterator<Item = String>>(texts: I) -> Vec<TextEdit> {
    texts.into_iter().map(TextEdit::new).collect()
}

#[cfg(test)]
mod tests;
