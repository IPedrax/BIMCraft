//! Slice 4: Revit's tabs of the family window as a table (egui's `family_ribbon` and `family_panels` in `editor/document.rs`): Create, Insert,
//! Annotate, View, Manage and Modify, and the contextual tab that appears with what is selected (`Modify | Extrusion`, `Modify |
//! Multi-Select`) and, once it has appeared, is the one shown until the selection goes. A tab is its panels, a panel its buttons, a button
//! one `Act`: data, so a test reads it with no window. The one chrome of the window: every tool and dialog of slices 3 to 9 is a button
//! here, lit by naming its id in `WIRED` and giving `App::family_tool` an arm, and keyed as the older row's button was (`Button::key`), so
//! a test finds it where it always did. A button Revit has and BIMCraft has not is drawn greyed.

use bimcraft_core::family::DimKind;
use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::select as picked;
use bimcraft_core::graphics::Detail;

use super::FamilyDoc;
use super::adaptive::Draw;
use super::dialogs::{Kind, Manage};
use super::dims::Tool as DimTool;
use super::props::form::edit_label;
use super::tools::{Hand, modify};

mod modelling;

/// The tabs, in the order the strip draws them; the contextual one last, when there is one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Create,
    Insert,
    Annotate,
    View,
    Manage,
    Modify,
    /// The contextual tab: named for what is selected.
    Context,
}

impl Tab {
    pub const PLAIN: [Tab; 6] = [Tab::Create, Tab::Insert, Tab::Annotate, Tab::View, Tab::Manage, Tab::Modify];

    /// Its name, in English (the contextual tab's is `context`'s).
    pub fn label(self) -> &'static str {
        match self {
            Tab::Create => "Create",
            Tab::Insert => "Insert",
            Tab::Annotate => "Annotate",
            Tab::View => "View",
            Tab::Manage => "Manage",
            Tab::Modify => "Modify",
            Tab::Context => "Modify",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tab::Create => "create",
            Tab::Insert => "insert",
            Tab::Annotate => "annotate",
            Tab::View => "view",
            Tab::Manage => "manage",
            Tab::Modify => "modify",
            Tab::Context => "context",
        }
    }
}

/// What a document keeps of its ribbon: the tab shown, the one the contextual tab came from, the contextual tab's name last seen, and
/// whether the Properties palette is shown.
#[derive(Clone, Debug)]
pub struct Ribbon {
    pub tab: Tab,
    pub back: Tab,
    pub seen: Option<&'static str>,
    pub properties: bool,
    /// The list dropped down from one button (`Button::list`), by its id.
    pub list: Option<&'static str>,
}

impl Default for Ribbon {
    fn default() -> Ribbon {
        Ribbon { tab: Tab::Create, back: Tab::Create, seen: None, properties: true, list: None }
    }
}

impl Ribbon {
    /// The contextual tab comes up when it appears or changes, and goes back to the tab it came from when it goes, as egui's does.
    pub fn follow(&mut self, now: Option<&'static str>) {
        if now.is_some() && now != self.seen && self.tab != Tab::Context {
            self.back = self.tab;
            self.tab = Tab::Context;
            self.list = None;
        }
        if now.is_none() && self.tab == Tab::Context {
            self.tab = self.back;
            self.list = None;
        }
        self.seen = now;
    }

    /// A tab clicked.
    pub fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.list = None;
    }

    /// The tab the window draws: the contextual one only while there is one.
    pub fn shown(&self, context: Option<&'static str>) -> Tab {
        if self.tab == Tab::Context && context.is_none() { self.back } else { self.tab }
    }
}

/// The tools a button may name that `App::family_tool` runs, lit: a tool that has no arm there (Work Plane > Show of a family that is not
/// adaptive, Edit Family on a nested instance) stays greyed.
pub const WIRED: &[&str] = &[
    // Create: forms, solid and void, Component, the datums, the dimensions, the connectors.
    "extrusion",
    "blend",
    "revolve",
    "sweep",
    "swept-blend",
    "void-extrusion",
    "void-blend",
    "void-revolve",
    "void-sweep",
    "void-swept-blend",
    "component",
    "ref-plane",
    "ref-line",
    "dimension",
    "angular",
    "radial",
    "diameter",
    "connector-pipe",
    "connector-power",
    "connector-switch",
    "connector-data",
    "connector-earthing",
    // Insert and Annotate.
    "load-family",
    "symbol-line",
    "symbol-arc",
    "symbol-text",
    "symbol-dot",
    // View: Preview Visibility, Detail Level and Temporary Hide/Isolate.
    "preview",
    "detail-coarse",
    "detail-medium",
    "detail-fine",
    "hide-element",
    "hide-category",
    "isolate-element",
    "isolate-category",
    "temp-reset",
    // Manage.
    "make-adaptive",
    "four-point",
    // Modify: the Clipboard, the tools and Measure.
    "clip-copy",
    "clip-cut",
    "clip-paste",
    "clip-same",
    "clip-view",
    "align",
    "move",
    "copy",
    "rotate",
    "mirror-pick",
    "mirror-draw",
    "scale",
    "offset",
    "measure",
    // The contextual tab: Edit on a form, Pivot.
    "edit-form",
    "pivot",
    "remove-pivot",
    // An adaptive family's modelling view.
    "adaptive-modify",
    "adaptive-point",
    "adaptive-line",
    "adaptive-set",
    "adaptive-show",
    "adaptive-solid",
    "adaptive-void",
    "adaptive-points",
    "adaptive-move",
    "adaptive-copy",
    "adaptive-rotate",
    "adaptive-delete",
    "adaptive-replay",
    "adaptive-capture",
    "adaptive-apply",
    "adaptive-place",
    "adaptive-reset",
];

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Modify, the select tool: what is selected is let go.
    Select,
    /// Properties: the palette shown or hidden.
    Properties,
    /// A dialog of the document (slice 5).
    Dialog(Kind),
    /// A project dialog Manage opens over the document.
    Manage(Manage),
    /// Save Family: to its file, or asking where.
    Save,
    Favorites,
    /// Load into Project, and close the document with `close`.
    Load {
        close: bool,
    },
    Delete,
    /// A tool, by its id: lit once `WIRED` has it.
    Tool(&'static str),
    /// Revit's own, which BIMCraft has not: greyed.
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub id: &'static str,
    /// What its element is keyed by: the key the older row's button had where there was one, so a test finds it where it always did.
    pub key: String,
    /// In English.
    pub label: &'static str,
    pub act: Act,
    /// A member of a list the ribbon drops down from one button (egui's Void Forms, Connector, Symbolic Line and Paste's Aligned options):
    /// the list's id and its words, in English. The table keeps every member as a button of its own, so each has its key and its tool;
    /// the window draws the run of members of a list as one button and a menu (`slots`).
    pub list: Option<List>,
}

/// A list's id and its words, in English.
pub type List = (&'static str, &'static str);

const VOID_FORMS: List = ("void-forms", "Void Forms");
const CONNECTOR: List = ("connectors", "Connector");
const SYMBOLIC: List = ("symbolic", "Symbolic Line");
const PASTE_ALIGNED: List = ("paste-aligned", "Paste Aligned");

/// `buttons`, each a member of `list`.
fn all_in(list: List, buttons: Vec<Button>) -> Vec<Button> {
    buttons
        .into_iter()
        .map(|mut b| {
            b.list = Some(list);
            b
        })
        .collect()
}

impl Button {
    /// The key of what the ribbon draws for this button: its own, or the button of its list.
    pub fn drawn_key(&self) -> String {
        self.list.map_or_else(|| self.key.clone(), |(id, _)| list_key(id))
    }
}

/// The key of the button that drops list `id` down.
pub fn list_key(id: &str) -> String {
    format!("family-ribbon-list-{id}")
}

/// What a panel draws: a button, or the one button that drops a list of them down.
pub enum Slot<'a> {
    One(&'a Button),
    List { id: &'static str, title: &'static str, items: Vec<&'a Button> },
}

/// The panel as it is drawn: each run of members of one list is one slot.
pub fn slots(panel: &Panel) -> Vec<Slot<'_>> {
    let mut out: Vec<Slot> = Vec::new();
    for b in &panel.buttons {
        if let (Some((id, _)), Some(Slot::List { id: last, items, .. })) = (b.list, out.last_mut())
            && *last == id
        {
            items.push(b);
            continue;
        }
        out.push(match b.list {
            Some((id, title)) => Slot::List { id, title, items: vec![b] },
            None => Slot::One(b),
        });
    }
    out
}

/// The typed shortcut a button has in the family window (`App::family_type` takes it): the hint its tooltip and its menu row show, as
/// egui's do. Only a code that does the button's work here: the project's others do nothing in this window.
pub fn shortcut(b: &Button) -> Option<&'static str> {
    Some(match b.act {
        Act::Select => "MD",
        Act::Properties => "PP",
        Act::Tool(id) => match id {
            "ref-plane" => "RP",
            "component" => "CM",
            "measure" => "ME",
            "align" => "AL",
            "dimension" => "DI",
            "move" => "MV",
            "copy" => "CO",
            "rotate" => "RO",
            "mirror-pick" => "MM",
            "mirror-draw" => "DM",
            "scale" => "RE",
            "offset" => "OF",
            "hide-element" => "HH",
            "hide-category" => "HC",
            "isolate-element" => "HI",
            "isolate-category" => "IC",
            "temp-reset" => "HR",
            _ => return None,
        },
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    /// In English.
    pub name: &'static str,
    pub buttons: Vec<Button>,
}

/// A button whose key is its dialog's (`family-dialog-types`, `family-manage-materials`) or, for the rest, `family-ribbon-<id>`.
fn b(id: &'static str, label: &'static str, act: Act) -> Button {
    let key = match act {
        Act::Dialog(kind) => format!("family-dialog-{kind:?}").to_lowercase(),
        Act::Manage(which) => format!("family-manage-{which:?}").to_lowercase(),
        _ => format!("family-ribbon-{id}"),
    };
    Button { id, key, label, act, list: None }
}

/// The button of tool `id`, keyed `key`.
fn tool(key: &str, id: &'static str, label: &'static str) -> Button {
    Button { id, key: key.to_string(), label, act: Act::Tool(id), list: None }
}

/// The button of tool `id`, keyed `<prefix>-<id>` (the older rows keyed `family-tool-move`, `family-clip-copy`, `family-detail-fine`).
fn keyed(prefix: &str, id: &'static str, label: &'static str) -> Button {
    tool(&format!("{prefix}-{id}"), id, label)
}

fn p(name: &'static str, buttons: Vec<Button>) -> Panel {
    Panel { name, buttons }
}

/// Whether a button is lit: a tool only once it is wired (the modelling view's Move, Copy, Rotate and Delete with something selected
/// there), Delete with something to delete, and the rest always.
pub fn enabled(act: &Act, doc: &FamilyDoc) -> bool {
    match act {
        Act::Delete => !doc.selection.is_empty(),
        Act::Tool("adaptive-move" | "adaptive-copy" | "adaptive-rotate" | "adaptive-delete") => !doc.adaptive.modeller.selection.is_empty(),
        Act::Tool(id) => WIRED.contains(id),
        Act::Never => false,
        _ => true,
    }
}

/// Whether a tool's button is shown as in use: the Detail Level in force, Preview Visibility on, the tool in hand.
pub fn lit(act: &Act, doc: &FamilyDoc) -> bool {
    let Act::Tool(id) = act else { return false };
    let (display, hand, m) = (&doc.scene.display, &doc.tools.hand, &doc.adaptive.modeller);
    let dimension = |tool: DimTool| doc.dims.tool == Some(tool);
    match *id {
        "detail-coarse" => display.detail == Detail::Coarse,
        "detail-medium" => display.detail == Detail::Medium,
        "detail-fine" => display.detail == Detail::Fine,
        "preview" => display.preview,
        "ref-plane" => matches!(hand, Some(Hand::Datum { line: false, .. })),
        "ref-line" => matches!(hand, Some(Hand::Datum { line: true, .. })),
        "component" => matches!(hand, Some(Hand::Component { .. })),
        "measure" => matches!(hand, Some(Hand::Measure(_))),
        "clip-paste" => doc.tool_pasting(),
        "dimension" => dimension(DimTool::Dimension(DimKind::Aligned)),
        "angular" => dimension(DimTool::Dimension(DimKind::Angular)),
        "radial" => dimension(DimTool::Dimension(DimKind::Radial)),
        "diameter" => dimension(DimTool::Dimension(DimKind::Diameter)),
        "align" => dimension(DimTool::Align),
        "pivot" => matches!(doc.dims.tool, Some(DimTool::Pivot(_))),
        "adaptive-modify" => m.tool == Draw::Modify,
        "adaptive-point" => m.tool == Draw::Point,
        "adaptive-line" => matches!(m.tool, Draw::Line(_)),
        "adaptive-move" => matches!(m.tool, Draw::Move { copy: false, .. }),
        "adaptive-copy" => matches!(m.tool, Draw::Move { copy: true, .. }),
        "adaptive-rotate" => matches!(m.tool, Draw::Rotate { .. }),
        "adaptive-set" => m.picking_plane,
        "adaptive-show" => m.show_work_plane,
        "adaptive-replay" => doc.adaptive.replay.is_some(),
        _ => modify::ALL.iter().any(|t| t.key() == *id && matches!(hand, Some(Hand::Modify(h)) if h.same(t))),
    }
}

/// The name of the contextual tab for what the document has in hand, as Revit names it: what is selected alone (a form by its kind, solid
/// or void), or several. The tab of a tool in hand is the slice's that makes the tool.
pub fn context(doc: &FamilyDoc) -> Option<&'static str> {
    let family = doc.family()?;
    let title = |k: FormKind, void: bool| match (k, void) {
        (FormKind::Extrusion, false) => "Modify | Extrusion",
        (FormKind::Blend, false) => "Modify | Blend",
        (FormKind::Revolve, false) => "Modify | Revolve",
        (FormKind::Sweep, false) => "Modify | Sweep",
        (FormKind::SweptBlend, false) => "Modify | Swept Blend",
        (FormKind::Extrusion, true) => "Modify | Void Extrusion",
        (FormKind::Blend, true) => "Modify | Void Blend",
        (FormKind::Revolve, true) => "Modify | Void Revolve",
        (FormKind::Sweep, true) => "Modify | Void Sweep",
        (FormKind::SweptBlend, true) => "Modify | Void Swept Blend",
        (FormKind::Code, false) => "Modify | Model by Code",
        (FormKind::Code, true) => "Modify | Void Model by Code",
    };
    match doc.selection.items() {
        [] => None,
        [one] => Some(match picked::kind(family, *one)? {
            picked::Kind::Form(k) => title(k, false),
            picked::Kind::Void(k) => title(k, true),
            picked::Kind::Mesh => "Modify | Form",
            picked::Kind::ReferencePlane => "Modify | Reference Planes",
            picked::Kind::ReferenceLine => "Modify | Reference Lines",
            picked::Kind::ModelLine => "Modify | Model Lines",
            picked::Kind::Dimension => "Modify | Dimensions",
            picked::Kind::Symbol => "Modify | Symbols",
            picked::Kind::Connector => "Modify | Connectors",
            picked::Kind::Nested => "Modify | Nested Instance",
        }),
        _ => Some("Modify | Multi-Select"),
    }
}

/// Revit's Select and Properties panels, which Create, Modify and the contextual tab begin with; Filter joins Select while several are
/// selected. While the modelling view is shown, Modify is its tool.
fn select_panels(doc: &FamilyDoc) -> Vec<Panel> {
    let modify = if doc.modelling() { keyed("family", "adaptive-modify", "Modify") } else { b("modify", "Modify", Act::Select) };
    let mut select = vec![modify];
    if doc.selection.len() > 1 {
        select.push(b("filter", "Filter", Act::Dialog(Kind::Filter)));
    }
    vec![
        p("Select", select),
        p(
            "Properties",
            vec![
                b("properties", "Properties", Act::Properties),
                b("category", "Family Category and Parameters", Act::Dialog(Kind::Category)),
                b("types", "Family Types", Act::Dialog(Kind::Types)),
            ],
        ),
    ]
}

/// Where the family goes back into the project, which every tab ends with.
fn family_editor() -> Panel {
    p(
        "Family Editor",
        vec![
            b("load", "Load into Project", Act::Load { close: false }),
            b("load-close", "Load into Project and Close", Act::Load { close: true }),
        ],
    )
}

fn create() -> Vec<Panel> {
    vec![
        p(
            "Forms",
            vec![
                keyed("family-create", "extrusion", "Extrusion"),
                keyed("family-create", "blend", "Blend"),
                keyed("family-create", "revolve", "Revolve"),
                keyed("family-create", "sweep", "Sweep"),
                keyed("family-create", "swept-blend", "Swept Blend"),
            ],
        ),
        p(
            "Void Forms",
            all_in(
                VOID_FORMS,
                vec![
                    keyed("family-create", "void-extrusion", "Void Extrusion"),
                    keyed("family-create", "void-blend", "Void Blend"),
                    keyed("family-create", "void-revolve", "Void Revolve"),
                    keyed("family-create", "void-sweep", "Void Sweep"),
                    keyed("family-create", "void-swept-blend", "Void Swept Blend"),
                ],
            ),
        ),
        p("Model", vec![keyed("family-tool", "component", "Component"), b("model-text", "Model Text", Act::Never)]),
        p(
            "Datum",
            vec![
                tool("family-tool-plane", "ref-plane", "Reference Plane"),
                tool("family-tool-ref-line", "ref-line", "Reference Line"),
                b("level", "Level", Act::Never),
            ],
        ),
        p(
            "Dimension",
            vec![
                keyed("family-tool", "dimension", "Aligned Dimension"),
                keyed("family-tool", "angular", "Angular"),
                keyed("family-tool", "radial", "Radial"),
                keyed("family-tool", "diameter", "Diameter"),
            ],
        ),
        // Show lays the work plane over a plan or an elevation, which no view of the family does yet.
        p(
            "Work Plane",
            vec![b("work-plane-set", "Set", Act::Dialog(Kind::WorkPlane)), b("work-plane-show", "Show", Act::Tool("work-plane-show"))],
        ),
        p(
            "Connectors",
            all_in(
                CONNECTOR,
                vec![
                    keyed("family-tool", "connector-pipe", "Pipe Connector"),
                    keyed("family-tool", "connector-power", "Power Connector"),
                    keyed("family-tool", "connector-switch", "Switch Connector"),
                    keyed("family-tool", "connector-data", "Data Connector"),
                    keyed("family-tool", "connector-earthing", "Earthing Connector"),
                ],
            ),
        ),
    ]
}

fn insert() -> Vec<Panel> {
    vec![
        p(
            "Family",
            vec![
                tool("family-tool-load", "load-family", "Load Family"),
                b("save-family", "Save Family", Act::Save),
                b("favorites", "Add to Favorites", Act::Favorites),
            ],
        ),
        p("Import", vec![b("import-cad", "Import CAD", Act::Never), b("image", "Image", Act::Never)]),
    ]
}

fn annotate() -> Vec<Panel> {
    vec![p(
        "Detail",
        all_in(
            SYMBOLIC,
            vec![
                keyed("family-tool", "symbol-line", "Symbolic Line"),
                keyed("family-tool", "symbol-arc", "Symbolic Arc"),
                keyed("family-tool", "symbol-text", "Text"),
                keyed("family-tool", "symbol-dot", "Dot"),
            ],
        ),
    )]
}

/// The View tab: what egui keeps in the view control bar at the foot of each view (Detail Level, Preview Visibility, Temporary Hide/Isolate)
/// is a panel here.
fn view() -> Vec<Panel> {
    vec![
        p(
            "Graphics",
            vec![
                b("graphics", "Visibility/Graphics", Act::Never),
                b("thin-lines", "Thin Lines", Act::Never),
                keyed("family", "preview", "Preview Visibility"),
            ],
        ),
        p(
            "Detail Level",
            vec![
                keyed("family", "detail-coarse", "Coarse"),
                keyed("family", "detail-medium", "Medium"),
                keyed("family", "detail-fine", "Fine"),
            ],
        ),
        p(
            "Temporary Hide/Isolate",
            vec![
                keyed("family", "hide-element", "Hide Element"),
                keyed("family", "hide-category", "Hide Category"),
                keyed("family", "isolate-element", "Isolate Element"),
                keyed("family", "isolate-category", "Isolate Category"),
                keyed("family", "temp-reset", "Reset Temporary Hide/Isolate"),
            ],
        ),
        p("Windows", vec![b("close-inactive", "Close Inactive Views", Act::Never)]),
    ]
}

/// The Manage tab; an adaptive family has made itself so already, which leaves the Adaptive Component panel out.
fn manage(doc: &FamilyDoc) -> Vec<Panel> {
    let mut out = vec![
        p(
            "Settings",
            vec![
                b("object-styles", "Object Styles", Act::Manage(Manage::ObjectStyles)),
                b("materials", "Materials", Act::Manage(Manage::Materials)),
                b("project-units", "Project Units", Act::Manage(Manage::ProjectUnits)),
                b("purge", "Purge Unused", Act::Dialog(Kind::Purge)),
            ],
        ),
        p("Inquiry", vec![b("by-id", "Select by ID", Act::Dialog(Kind::ById)), b("ids", "IDs of Selection", Act::Dialog(Kind::Ids))]),
    ];
    if !doc.is_adaptive() {
        out.push(p(
            "Adaptive Component",
            vec![
                tool("family-adaptive-make", "make-adaptive", "Make Family Adaptive"),
                tool("family-adaptive-panel", "four-point", "Four-Point Panel"),
            ],
        ));
    }
    out
}

/// What Modify and the contextual tab share: the clipboard, the tools that change what is selected, and Measure; the modelling view's
/// are its own, and the plan and elevations of an adaptive family keep these.
fn modify_panels(doc: &FamilyDoc) -> Vec<Panel> {
    if doc.modelling() {
        return modelling::modify();
    }
    vec![
        // egui's Paste has a list with the last two.
        p(
            "Clipboard",
            [
                vec![keyed("family", "clip-copy", "Copy"), keyed("family", "clip-cut", "Cut"), keyed("family", "clip-paste", "Paste")],
                all_in(
                    PASTE_ALIGNED,
                    vec![keyed("family", "clip-same", "Aligned to Same Place"), keyed("family", "clip-view", "Aligned to Current View")],
                ),
            ]
            .concat(),
        ),
        p(
            "Modify",
            vec![
                keyed("family-tool", "align", "Align"),
                keyed("family-tool", "move", "Move"),
                keyed("family-tool", "copy", "Copy"),
                keyed("family-tool", "rotate", "Rotate"),
                keyed("family-tool", "mirror-pick", "Mirror - Pick Axis"),
                keyed("family-tool", "mirror-draw", "Mirror - Draw Axis"),
                keyed("family-tool", "offset", "Offset"),
                keyed("family-tool", "scale", "Scale"),
                b("delete", "Delete", Act::Delete),
            ],
        ),
        p("Measure", vec![keyed("family-tool", "measure", "Measure")]),
    ]
}

/// The contextual tab's own panels, for what is selected alone: a form's Work Plane, Mode and Visibility, a nested instance's Mode and
/// Visibility, a symbol's Visibility, a reference line's or plane's Rotation (Pivot).
fn context_panels(doc: &FamilyDoc) -> Vec<Panel> {
    let mut out = Vec::new();
    let family = doc.family();
    match doc.selection.only() {
        Some(super::select::Picked::Form(i)) => {
            // A form its code makes stands where the code puts it, with no work plane or sketch to edit here.
            let coded = family.and_then(|f| f.forms.get(i)).is_some_and(|f| !f.code.is_empty());
            if !coded {
                out.push(p("Work Plane", vec![b("edit-work-plane", "Edit Work Plane", Act::Dialog(Kind::WorkPlane))]));
            }
            let edit = family.and_then(|f| f.forms.get(i)).filter(|f| f.sketched()).map(|f| edit_label(f.kind()));
            out.push(p("Mode", edit.map(|label| keyed("family", "edit-form", label)).into_iter().collect()));
            out.push(p("Visibility", vec![b("visibility", "Visibility Settings", Act::Dialog(Kind::Visibility))]));
        }
        Some(super::select::Picked::Nested(_)) => {
            out.push(p("Mode", vec![b("edit-nested", "Edit Family", Act::Tool("edit-nested"))]));
            out.push(p("Visibility", vec![b("visibility", "Visibility Settings", Act::Dialog(Kind::Visibility))]));
        }
        Some(super::select::Picked::Symbol(_)) => {
            out.push(p("Visibility", vec![b("visibility", "Visibility Settings", Act::Dialog(Kind::Visibility))]));
        }
        _ => {}
    }
    if let Some(g) = doc.pivot_candidate() {
        let mut rotation = vec![keyed("family-tool", "pivot", "Pivot")];
        if doc.draft_pivot(g).is_some() {
            rotation.push(keyed("family", "remove-pivot", "Remove Pivot"));
        }
        out.push(p("Rotation", rotation));
    }
    out
}

/// The panels of `tab` for `doc`: Create, Modify and the contextual tab begin with Select and Properties, and every tab ends with Family
/// Editor, kept in sight as egui keeps it. While a form is sketched the sketch's own bars are its contextual tab, which replaces the tabs
/// as Revit's does, and the ribbon keeps Select and Properties alone.
pub fn panels(tab: Tab, doc: &FamilyDoc) -> Vec<Panel> {
    if doc.sketching() {
        return select_panels(doc);
    }
    let mut out = Vec::new();
    if matches!(tab, Tab::Create | Tab::Modify | Tab::Context) {
        out.extend(select_panels(doc));
    }
    match tab {
        Tab::Create if doc.modelling() => out.extend(modelling::create(doc)),
        Tab::Create => out.extend(create()),
        Tab::Insert => out.extend(insert()),
        Tab::Annotate => out.extend(annotate()),
        Tab::View => out.extend(view()),
        Tab::Manage => out.extend(manage(doc)),
        Tab::Modify => out.extend(modify_panels(doc)),
        Tab::Context => {
            out.extend(modify_panels(doc));
            out.extend(context_panels(doc));
        }
    }
    out.push(family_editor());
    out
}

/// The tab that holds the button keyed `key` for `doc`: the one shown if it has it, else the first that does. Tests use it to show a
/// button before they tap it.
#[cfg(test)]
pub fn tab_of(key: &str, doc: &FamilyDoc) -> Option<Tab> {
    let has = |tab: Tab| panels(tab, doc).iter().any(|p| p.buttons.iter().any(|b| b.key == key));
    let shown = doc.ribbon.shown(context(doc));
    std::iter::once(shown).chain(Tab::PLAIN).chain([Tab::Context]).find(|t| has(*t))
}

/// The list the button keyed `key` is a member of, for `doc`: tests open it before they tap the member.
#[cfg(test)]
pub fn list_of(key: &str, doc: &FamilyDoc) -> Option<&'static str> {
    Tab::PLAIN.into_iter().chain([Tab::Context]).find_map(|tab| {
        panels(tab, doc).iter().flat_map(|p| p.buttons.iter()).find(|b| b.key == key).and_then(|b| b.list.map(|(id, _)| id))
    })
}

#[cfg(test)]
mod tests;
