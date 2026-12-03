//! Slice 4: Revit's tabs of the family window as a table (egui's `family_ribbon` and `family_panels` in `editor/document.rs`): Create, Insert,
//! Annotate, View, Manage and Modify, and the contextual tab that appears with what is selected (`Modify | Extrusion`, `Modify |
//! Multi-Select`) and, once it has appeared, is the one shown until the selection goes. A tab is its panels, a panel its buttons, a button
//! one `Act`: data, so a test reads it with no window and a later slice lights its tool by naming it in `WIRED` and giving `App::family_tool`
//! an arm. A button that is a tool of a later slice, or that Revit has and BIMCraft has not, is drawn greyed.

use bimcraft_core::family::forms::FormKind;
use bimcraft_core::family::select as picked;

use super::FamilyDoc;
use super::dialogs::{Kind, Manage};
use super::props::form::edit_label;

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
}

impl Default for Ribbon {
    fn default() -> Ribbon {
        Ribbon { tab: Tab::Create, back: Tab::Create, seen: None, properties: true }
    }
}

impl Ribbon {
    /// The contextual tab comes up when it appears or changes, and goes back to the tab it came from when it goes, as egui's does.
    pub fn follow(&mut self, now: Option<&'static str>) {
        if now.is_some() && now != self.seen && self.tab != Tab::Context {
            self.back = self.tab;
            self.tab = Tab::Context;
        }
        if now.is_none() && self.tab == Tab::Context {
            self.tab = self.back;
        }
        self.seen = now;
    }

    /// A tab clicked.
    pub fn show(&mut self, tab: Tab) {
        self.tab = tab;
    }

    /// The tab the window draws: the contextual one only while there is one.
    pub fn shown(&self, context: Option<&'static str>) -> Tab {
        if self.tab == Tab::Context && context.is_none() { self.back } else { self.tab }
    }
}

/// The tools of the later slices a button may name, lit: a slice that builds its tool adds its id here and an arm to `App::family_tool`.
pub const WIRED: &[&str] = &[];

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
    /// A tool of a later slice, by its id: lit once `WIRED` has it.
    Tool(&'static str),
    /// Revit's own, which BIMCraft has not: greyed.
    Never,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub id: &'static str,
    /// In English.
    pub label: &'static str,
    pub act: Act,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    /// In English.
    pub name: &'static str,
    pub buttons: Vec<Button>,
}

fn b(id: &'static str, label: &'static str, act: Act) -> Button {
    Button { id, label, act }
}

fn p(name: &'static str, buttons: Vec<Button>) -> Panel {
    Panel { name, buttons }
}

/// Whether a button is lit: a tool of a later slice only once it is wired, Delete with something to delete, and the rest always.
pub fn enabled(act: &Act, doc: &FamilyDoc) -> bool {
    match act {
        Act::Delete => !doc.selection.is_empty(),
        Act::Tool(id) => WIRED.contains(id),
        Act::Never => false,
        _ => true,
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
    };
    match doc.selection.items() {
        [] => None,
        [one] => Some(match picked::kind(family, *one)? {
            picked::Kind::Form(k) => title(k, false),
            picked::Kind::Void(k) => title(k, true),
            picked::Kind::Mesh => "Modify | Form",
            picked::Kind::ReferencePlane => "Modify | Reference Planes",
            picked::Kind::ReferenceLine => "Modify | Reference Lines",
            picked::Kind::Dimension => "Modify | Dimensions",
            picked::Kind::Symbol => "Modify | Symbols",
            picked::Kind::Connector => "Modify | Connectors",
            picked::Kind::Nested => "Modify | Nested Instance",
        }),
        _ => Some("Modify | Multi-Select"),
    }
}

/// Revit's Select and Properties panels, which Create, Modify and the contextual tab begin with; Filter joins Select while several are
/// selected.
fn select_panels(doc: &FamilyDoc) -> Vec<Panel> {
    let mut select = vec![b("modify", "Modify", Act::Select)];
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
                b("extrusion", "Extrusion", Act::Tool("extrusion")),
                b("blend", "Blend", Act::Tool("blend")),
                b("revolve", "Revolve", Act::Tool("revolve")),
                b("sweep", "Sweep", Act::Tool("sweep")),
                b("swept-blend", "Swept Blend", Act::Tool("swept-blend")),
                b("void-forms", "Void Forms", Act::Tool("void-forms")),
            ],
        ),
        p("Model", vec![b("component", "Component", Act::Tool("component")), b("model-text", "Model Text", Act::Never)]),
        p(
            "Datum",
            vec![
                b("ref-plane", "Reference Plane", Act::Tool("ref-plane")),
                b("ref-line", "Reference Line", Act::Tool("ref-line")),
                b("level", "Level", Act::Never),
            ],
        ),
        p(
            "Dimension",
            vec![
                b("dimension", "Aligned Dimension", Act::Tool("dimension")),
                b("angular", "Angular", Act::Tool("angular")),
                b("radial", "Radial", Act::Tool("radial")),
                b("diameter", "Diameter", Act::Tool("diameter")),
            ],
        ),
        p(
            "Work Plane",
            vec![b("work-plane-set", "Set", Act::Dialog(Kind::WorkPlane)), b("work-plane-show", "Show", Act::Tool("work-plane-show"))],
        ),
        p(
            "Connectors",
            vec![
                b("connector-pipe", "Pipe Connector", Act::Tool("connector-pipe")),
                b("connector-power", "Power Connector", Act::Tool("connector-power")),
                b("connector-switch", "Switch Connector", Act::Tool("connector-switch")),
                b("connector-data", "Data Connector", Act::Tool("connector-data")),
                b("connector-earthing", "Earthing Connector", Act::Tool("connector-earthing")),
            ],
        ),
    ]
}

fn insert() -> Vec<Panel> {
    vec![
        p(
            "Family",
            vec![
                b("load-family", "Load Family", Act::Tool("load-family")),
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
        vec![
            b("symbol-line", "Symbolic Line", Act::Tool("symbol-line")),
            b("symbol-arc", "Symbolic Arc", Act::Tool("symbol-arc")),
            b("symbol-text", "Text", Act::Tool("symbol-text")),
            b("symbol-dot", "Dot", Act::Tool("symbol-dot")),
        ],
    )]
}

fn view() -> Vec<Panel> {
    vec![
        p("Graphics", vec![b("graphics", "Visibility/Graphics", Act::Never), b("thin-lines", "Thin Lines", Act::Never)]),
        p("Windows", vec![b("close-inactive", "Close Inactive Views", Act::Never)]),
    ]
}

fn manage() -> Vec<Panel> {
    vec![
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
        p(
            "Adaptive Component",
            vec![
                b("make-adaptive", "Make Family Adaptive", Act::Tool("make-adaptive")),
                b("four-point", "Four-Point Panel", Act::Tool("four-point")),
            ],
        ),
    ]
}

/// What Modify and the contextual tab share: the clipboard, the tools that change what is selected, and Measure.
fn modify() -> Vec<Panel> {
    vec![
        p(
            "Clipboard",
            vec![
                b("clip-copy", "Copy", Act::Tool("clip-copy")),
                b("clip-cut", "Cut", Act::Tool("clip-cut")),
                b("clip-paste", "Paste", Act::Tool("clip-paste")),
            ],
        ),
        p(
            "Modify",
            vec![
                b("align", "Align", Act::Tool("align")),
                b("move", "Move", Act::Tool("move")),
                b("copy", "Copy", Act::Tool("copy")),
                b("rotate", "Rotate", Act::Tool("rotate")),
                b("mirror", "Mirror", Act::Tool("mirror")),
                b("offset", "Offset", Act::Tool("offset")),
                b("scale", "Scale", Act::Tool("scale")),
                b("delete", "Delete", Act::Delete),
            ],
        ),
        p("Measure", vec![b("measure", "Measure", Act::Tool("measure"))]),
    ]
}

/// The contextual tab's own panels, for what is selected alone: a form's Work Plane, Mode and Visibility, a nested instance's Mode and
/// Visibility.
fn context_panels(doc: &FamilyDoc) -> Vec<Panel> {
    let mut out = Vec::new();
    let family = doc.family();
    match doc.selection.only() {
        Some(super::select::Picked::Form(i)) => {
            out.push(p("Work Plane", vec![b("edit-work-plane", "Edit Work Plane", Act::Dialog(Kind::WorkPlane))]));
            let edit = family.and_then(|f| f.forms.get(i)).filter(|f| f.mesh.is_empty()).map(|f| edit_label(f.kind()));
            out.push(p("Mode", edit.map(|label| b("edit-form", label, Act::Tool("edit-form"))).into_iter().collect()));
            out.push(p("Visibility", vec![b("visibility", "Visibility Settings", Act::Dialog(Kind::Visibility))]));
        }
        Some(super::select::Picked::Nested(_)) => {
            out.push(p("Mode", vec![b("edit-nested", "Edit Family", Act::Tool("edit-nested"))]));
            out.push(p("Visibility", vec![b("visibility", "Visibility Settings", Act::Dialog(Kind::Visibility))]));
        }
        _ => {}
    }
    out
}

/// The panels of `tab` for `doc`: Create, Modify and the contextual tab begin with Select and Properties, and every tab ends with Family
/// Editor, kept in sight as egui keeps it.
pub fn panels(tab: Tab, doc: &FamilyDoc) -> Vec<Panel> {
    let mut out = Vec::new();
    if matches!(tab, Tab::Create | Tab::Modify | Tab::Context) {
        out.extend(select_panels(doc));
    }
    match tab {
        Tab::Create => out.extend(create()),
        Tab::Insert => out.extend(insert()),
        Tab::Annotate => out.extend(annotate()),
        Tab::View => out.extend(view()),
        Tab::Manage => out.extend(manage()),
        Tab::Modify => out.extend(modify()),
        Tab::Context => {
            out.extend(modify());
            out.extend(context_panels(doc));
        }
    }
    out.push(family_editor());
    out
}

#[cfg(test)]
mod tests;
