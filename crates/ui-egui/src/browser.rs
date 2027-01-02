//! The Project Browser: its tabs, which keep to one kind of thing, the search over them, and the tree, as Revit's.
//!
//! The tree is built as `Node`s, then drawn through the search: each word typed (`*` any run of characters, `?` any one,
//! case aside) must match an entry's name or the name of a group it is in, so `ceiling 2` finds Level 2's ceiling plan,
//! and what matched is marked.

use std::collections::BTreeMap;

use bimcraft_i18n::msg;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    Align, Button, CollapsingHeader, Context, Key, Layout, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, WidgetInfo, vec2,
};

use bimcraft_core::browser::{self as org, Tree as OrgTree};
use bimcraft_core::family::Category;
use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Element, Id, MAX_TEXT, Model};
use bimcraft_core::schedule;

use crate::icons::{self, Icon};
use crate::lang::{t, tc, tf};
use crate::style::pal;
use crate::{BimApp, SCHEDULES, Sheet, Tool, icon_button};

/// How long a search may be, in characters.
pub const MAX_FIND: usize = 64;

/// What the Project Browser keeps to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    All,
    Views,
    Schedules,
    Sheets,
    Families,
    /// Not yet: drafting legends are still to come.
    Legends,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::All, Tab::Views, Tab::Schedules, Tab::Sheets, Tab::Families, Tab::Legends];

    pub fn name(self) -> &'static str {
        match self {
            Tab::All => msg!("All"),
            Tab::Views => msg!("Views"),
            Tab::Schedules => "Schedules",
            Tab::Sheets => msg!("Sheets"),
            Tab::Families => "Families",
            Tab::Legends => msg!("Legends"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tab::All => Icon::ThinLines,
            Tab::Views => Icon::Plan,
            Tab::Schedules => Icon::Schedule,
            Tab::Sheets => Icon::Sheet,
            Tab::Families => Icon::Component,
            Tab::Legends => Icon::Legend,
        }
    }

    fn ready(self) -> bool {
        true
    }
}

/// The categories of the system's families the browser lists, besides the runs': what Edit Type edits and the Type Selector picks;
/// and framing types, which a click opens in Type Properties (Frame is no tool to pick a type for).
const SYSTEM_FAMILIES: [&str; 14] = [
    "wall",
    "floor",
    "roof",
    "ceiling",
    "door",
    "window",
    "column",
    "railing",
    "stair",
    "structuralcolumn",
    "footing",
    "grid",
    "framing",
    "framingsystem",
];

/// What a row of the tree renames, as F2 and its menu's Rename do: a target that survives the tree being built again each
/// frame, not a node that is made again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ren {
    /// A level's floor plan row: the name is the level's.
    Level(Id),
    /// A level's ceiling plan row: the name is the level's, but it is its own row, with its own editor.
    CeilingLevel(Id),
    /// A plan view, a section, an elevation, a callout, a 3D view, a schedule, a panel schedule or a reinforcement detail.
    View(Id),
    /// A plan view listed under Ceiling Plans (the same view is listed under Floor Plans too): its own row and editor.
    CeilingView(Id),
    /// The default `{3D}`, before anything has made it an element.
    Default3D,
    Sheet(Id),
    /// One of the schedules every project has, by its category (`schedule::VIEWS`), while it is not the project's own.
    BuiltinSchedule(&'static str),
    Family(String),
    Type {
        category: Option<&'static str>,
        family: Option<String>,
        name: String,
    },
    /// A folder of the browser organized by hand, by its GUID.
    Folder(Guid),
}

impl Ren {
    /// A key that stays the same while the tree is made again: the rename editor's id, and what makes a row the one selected.
    pub(crate) fn key(&self) -> String {
        match self {
            Ren::Level(id) => format!("level:{id}"),
            Ren::CeilingLevel(id) => format!("ceiling:{id}"),
            Ren::View(id) => format!("view:{id}"),
            Ren::CeilingView(id) => format!("ceiling-view:{id}"),
            Ren::Default3D => "3d:default".into(),
            Ren::Sheet(id) => format!("sheet:{id}"),
            Ren::BuiltinSchedule(cat) => format!("schedule:{cat}"),
            Ren::Family(name) => format!("family:{name}"),
            Ren::Type { category, family, name } => match (category, family) {
                (Some(cat), _) => format!("type:{cat}:{name}"),
                (None, Some(family)) => format!("type:{family}:{name}"),
                (None, None) => format!("type:{name}"),
            },
            Ren::Folder(g) => format!("folder:{g}"),
        }
    }
}

/// A name being edited in its row: what it renames, the text typed, the name it had, why the command refused it, and whether
/// the field still needs the focus (opened, or kept open after an error).
#[derive(Clone, Debug)]
pub(crate) struct BrowserEdit {
    pub target: Ren,
    pub text: String,
    pub was: String,
    pub error: Option<String>,
    /// The field asks for the focus next frame.
    pub focus: bool,
    /// The field opened: the whole name is selected, to type over.
    pub select_all: bool,
    /// The field's id where it was drawn: one place, even when the palette is drawn twice in a frame.
    id: Option<egui::Id>,
}

/// A view or sheet picked in the browser: Ctrl adds or takes one, Shift a run of them, as in any list of the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    View(Sheet),
    /// A 3D view: the default `{3D}` when none.
    View3D(Option<Id>),
}

impl Pick {
    /// The element it is, as a print set holds it: none for what isn't one yet.
    pub(crate) fn element(self) -> Option<Id> {
        crate::printsets::element_of(&match self {
            Pick::View(s) => crate::find::Found::View(s),
            Pick::View3D(id) => crate::find::Found::View3D(id),
        })
    }

    /// The view element `view` as its Project Browser row picks it, whichever group lists it.
    pub(crate) fn of_view(m: &Model, view: Id) -> Option<Pick> {
        Some(match m.elements.get(view)? {
            Element::View3D(_) => Pick::View3D(Some(view)),
            Element::PlanView(v) => Pick::View(if v.ceiling { Sheet::Ceiling(view) } else { Sheet::Plan(view) }),
            Element::Level(_) => Pick::View(Sheet::Plan(view)),
            Element::Section(_) | Element::Elevation(_) => Pick::View(Sheet::Section(view)),
            Element::DetailView(_) => Pick::View(if m.plan_level(view).is_some() { Sheet::Plan(view) } else { Sheet::Section(view) }),
            Element::DraftingView(_) => Pick::View(Sheet::Drafting(view)),
            Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::ColumnSchedule(_) => {
                Pick::View(Sheet::Table(view))
            }
            _ => return None,
        })
    }
}

/// A row picked in the Project Browser, as any list picks one: a view or sheet, a link, or a type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BrowserSel {
    /// A view or sheet, as a print set holds it.
    View(Pick),
    /// An element that is no view or sheet: a link.
    Element(Id),
    /// A type of a system family or of the project's: Delete Type.
    Type { category: String, name: String },
    /// A type of a component family: Delete Type.
    FamilyType { family: String, name: String },
}

impl BrowserSel {
    /// The row a click picks, if it is one that can be picked.
    fn of(act: &Act) -> Option<BrowserSel> {
        match act {
            Act::Open(sheet) => Some(BrowserSel::View(Pick::View(*sheet))),
            Act::Open3D(id) => Some(BrowserSel::View(Pick::View3D(*id))),
            Act::Select(id) => Some(BrowserSel::Element(*id)),
            Act::Pick(category, name) | Act::EditType(category, name) => {
                Some(BrowserSel::Type { category: (*category).to_string(), name: name.clone() })
            }
            Act::Place(family, ty) => Some(BrowserSel::FamilyType { family: family.clone(), name: ty.clone() }),
            _ => None,
        }
    }

    /// What Delete takes away, if anything: a built-in row, such as `{3D}` or a standard schedule, has none.
    fn delete(&self) -> Option<BrowserDelete> {
        match self {
            BrowserSel::View(Pick::View(Sheet::Plan(id)))
            | BrowserSel::View(Pick::View(Sheet::Ceiling(id)))
            | BrowserSel::View(Pick::View(Sheet::Section(id)))
            | BrowserSel::View(Pick::View(Sheet::Drafting(id)))
            | BrowserSel::View(Pick::View(Sheet::Paper(id)))
            | BrowserSel::View(Pick::View(Sheet::Table(id))) => Some(BrowserDelete::Element(*id)),
            BrowserSel::View(Pick::View3D(Some(id))) => Some(BrowserDelete::Element(*id)),
            BrowserSel::View(Pick::View(Sheet::View3D | Sheet::Schedule(_) | Sheet::Family(..))) | BrowserSel::View(Pick::View3D(None)) => {
                None
            }
            BrowserSel::Element(id) => Some(BrowserDelete::Element(*id)),
            BrowserSel::Type { category, name } => Some(BrowserDelete::Type { category: category.clone(), name: name.clone() }),
            BrowserSel::FamilyType { family, name } => Some(BrowserDelete::FamilyType { family: family.clone(), name: name.clone() }),
        }
    }

    /// The right-click menu's name for taking it away.
    fn delete_label(&self) -> &'static str {
        match self {
            BrowserSel::Type { .. } | BrowserSel::FamilyType { .. } => msg!("Delete Type"),
            _ => msg!("Delete"),
        }
    }
}

/// What deleting a picked row takes away.
#[derive(Clone, Debug, PartialEq, Eq)]
enum BrowserDelete {
    Element(Id),
    Type { category: String, name: String },
    FamilyType { family: String, name: String },
}

/// What a click on an entry does.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    /// A group: it folds.
    Group,
    Open(Sheet),
    /// A 3D view: open it in the 3D tab, none for the default `{3D}`.
    Open3D(Option<Id>),
    /// A family's type: the Component tool places it.
    Place(String, String),
    /// A view's right-click menu: a duplicate of it, in a mode of the command's.
    Duplicate(Id, &'static str),
    /// A 3D view's: a duplicate of it, none for the default `{3D}` before anything has made it.
    Duplicate3D(Option<Id>, &'static str),
    /// Advanced Duplicate…: what the duplicate takes along is asked first. None for the default `{3D}`.
    AskDuplicate(Option<Id>),
    /// A view's overrides of its elements kept to paste, and pasted on the views picked.
    CopyOverrides(Id),
    PasteOverrides,
    /// A duplicate of the schedule on this page.
    DuplicateSchedule(Sheet),
    /// A right-click menu's Delete: what the browser's selection holds goes, as Delete takes it.
    DeleteSel,
    /// A right-click menu's command, with its parameters: Delete Type.
    Do(&'static str, serde_json::Value),
    /// A system family's type: the Type Selector's now, for what is placed next.
    Pick(&'static str, String),
    /// A link: it is the selection, for Properties.
    Select(Id),
    /// A framing system: select it and open its Framing System dialog.
    EditFraming(Id),
    /// A framing system or member: select it and open Place Members, prefilled.
    PlaceFraming(Id),
    /// A Ctrl-click (toggles it) or a Shift-click (picks the run to it from the last picked; with Ctrl, adds the run).
    Choose(BrowserSel, bool, bool),
    /// Create Print Set…, of these.
    NewSet(Vec<Pick>),
    /// Make Starting View: the view the project opens on, framed as it was last shown.
    StartingView(Pick),
    /// Open the Publisher from the browser's right-click menu.
    Publisher,
    /// Expand All, or Collapse All.
    Fold(bool),
    /// A type's Type Properties: a curtain panel's, a mullion's or a framing type's.
    EditType(&'static str, String),
    /// A system family's New Type…: Type Properties over a fresh name, made on OK.
    NewType(&'static str),
    /// A type's Select All Instances submenu, followed by its chosen scope.
    Instances(serde_json::Value),
    SelectInstances(serde_json::Value, crate::context::InstanceScope),
    /// Show as Underlay: the view under the one on screen.
    Underlay(Id),
    /// Find Index…: the file of a scan's index, picked in the system's dialog.
    FindIndex(String),
    /// Delete Index…: asked first.
    DeleteIndex(String),
    /// Rebuild Index: built on a thread of its own, in a box with its progress.
    RebuildIndex(String),
    /// Rename the row: F2, or the menu's Rename.
    Rename(Ren),
    /// Rows and folders dropped on a folder, or on the top of their tree (none): `browser_move`.
    Move {
        rows: Vec<serde_json::Value>,
        folders: Vec<Guid>,
        to: Option<Guid>,
        tree: OrgTree,
    },
    /// New Folder, at the top of a tree or in a folder: made, then its name edited.
    NewFolder(OrgTree, Option<Guid>),
    /// The Browser Organization dialog.
    Organization,
    /// A family of the project: its document opens in the Family Editor.
    EditFamily(String),
    /// A family of the project: its definition written to a family file the user picks.
    SaveFamilyAs(String),
}

/// What a row of the Project Browser dragged onto a sheet places there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DragPlace {
    /// One of the seven schedules every project has, by its category.
    Builtin(&'static str),
    /// A schedule of the project's, by id.
    Schedule(Id),
    /// A plan, a section, an elevation, a callout or a 3D view.
    View(Id),
    /// The default `{3D}`, before it is an element.
    Default3D,
}

impl DragPlace {
    /// A schedule: placed at its own size, its corners snapped to the title block's.
    pub(crate) fn is_schedule(&self) -> bool {
        matches!(self, DragPlace::Builtin(_) | DragPlace::Schedule(_))
    }
}

/// What a drag out of the Project Browser carries: what it would place on a sheet, the rows (as `browser_move` names them) and
/// folders it would move into another folder, and the tree they are of.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BrowserDrag {
    pub label: String,
    pub place: Option<DragPlace>,
    pub rows: Vec<serde_json::Value>,
    pub folders: Vec<Guid>,
    pub tree: Option<OrgTree>,
}

/// An entry of the tree, or a group of them.
#[derive(Clone, Debug)]
struct Node {
    label: String,
    act: Act,
    /// Picked: the view on screen, the type the Component tool places.
    on: bool,
    /// A group starts open.
    open: bool,
    kids: Vec<Node>,
    /// Its right-click menu: each item's label and what it does.
    menu: Vec<(&'static str, Act)>,
    /// Its right-click menu's leading items, drawn before Rename: Edit Family and Save Family As… of a family, a group.
    lead: Vec<(&'static str, Act)>,
    /// What dragging it to a sheet would place.
    drag: Option<DragPlace>,
    /// Its icon, and whether what it stands for is on a sheet, in the accent then, else muted.
    icon: Option<(Icon, bool)>,
    /// The folder it is, organized by hand.
    folder: Option<Guid>,
    /// The tree it is the top of, a folder of or a row of: where what is dropped on it goes, and what a drag of it moves.
    tree: Option<OrgTree>,
    /// What `browser_move` names it by.
    moves: Option<serde_json::Value>,
    /// A sheet: a `+` unfolds the views placed on it, its kids.
    sheet: bool,
    /// The row a click picks; a group or a header has none.
    sel: Option<BrowserSel>,
    /// What Delete takes away; none for a group, a header or a built-in row.
    delete: Option<BrowserDelete>,
    /// What F2 renames on it: none for a group, a category or a link.
    rename: Option<Ren>,
}

/// A pickable row the browser drew in its last frame, in display order: what the arrow keys move over and Enter opens.
#[derive(Clone, Debug)]
pub(crate) struct VisibleRow {
    pub(crate) sel: BrowserSel,
    act: Act,
    rename: Option<Ren>,
}

/// Whether `node` or any of its descendants is labelled `label`: the path a family reveal opens.
fn holds(node: &Node, label: &str) -> bool {
    node.label == label || node.kids.iter().any(|k| holds(k, label))
}

impl Node {
    fn group(label: &str, open: bool, kids: Vec<Node>) -> Node {
        Node {
            label: label.to_string(),
            act: Act::Group,
            on: false,
            open,
            kids,
            menu: Vec::new(),
            lead: Vec::new(),
            drag: None,
            icon: None,
            folder: None,
            tree: None,
            moves: None,
            sheet: false,
            sel: None,
            delete: None,
            rename: None,
        }
    }

    fn leaf(label: &str, act: Act, on: bool) -> Node {
        let sel = BrowserSel::of(&act);
        let delete = sel.as_ref().and_then(BrowserSel::delete);
        Node {
            label: label.to_string(),
            act,
            on,
            open: false,
            kids: Vec::new(),
            menu: Vec::new(),
            lead: Vec::new(),
            drag: None,
            icon: None,
            folder: None,
            tree: None,
            moves: None,
            sheet: false,
            sel,
            delete,
            rename: None,
        }
    }

    fn with_menu(mut self, menu: Vec<(&'static str, Act)>) -> Node {
        self.menu = menu;
        self
    }

    /// The leading right-click items, drawn before Rename.
    fn with_lead(mut self, lead: Vec<(&'static str, Act)>) -> Node {
        self.lead = lead;
        self
    }

    /// The row renames `ren`: F2 or its menu's Rename.
    fn renamed(mut self, ren: Ren) -> Node {
        self.rename = Some(ren);
        self
    }

    fn with_drag(mut self, drag: Option<DragPlace>) -> Node {
        self.drag = drag;
        self
    }

    /// The row stands for element `id`, whatever a click on it opens: picking and Delete take that element (a text table's row
    /// opens the view it is on, which Delete must not take).
    fn standing_for(mut self, id: Id) -> Node {
        let sel = BrowserSel::Element(id);
        self.delete = sel.delete();
        self.sel = Some(sel);
        self
    }

    /// A built-in row, such as `{3D}` or a standard schedule: it can be picked, but not deleted.
    fn not_deletable(mut self) -> Node {
        self.delete = None;
        self
    }

    /// What picking it picks: a view or sheet.
    fn pick(&self) -> Option<Pick> {
        match self.act {
            Act::Open(s) => Some(Pick::View(s)),
            Act::Open3D(id) => Some(Pick::View3D(id)),
            _ => None,
        }
    }

    /// The views and sheets in it and under it, in order, as far as they show for `words`.
    fn picks(&self, words: &[String], out: &mut Vec<Pick>) {
        if !self.shows(words) {
            return;
        }
        let left: Vec<String> = words.iter().filter(|w| spans(&self.label, w).is_none()).cloned().collect();
        out.extend(self.pick());
        for k in &self.kids {
            k.picks(&left, out);
        }
    }

    /// Every row a click picks, in order, as far as it shows for `words`: what a Shift-click takes a run of.
    fn sels(&self, words: &[String], out: &mut Vec<BrowserSel>) {
        if !self.shows(words) {
            return;
        }
        let left: Vec<String> = words.iter().filter(|w| spans(&self.label, w).is_none()).cloned().collect();
        out.extend(self.sel.clone());
        for k in &self.kids {
            k.sels(&left, out);
        }
    }

    /// Whether it shows for the words still to match (those its groups didn't): it matches all of them, or, a group,
    /// something in it does.
    fn shows(&self, words: &[String]) -> bool {
        let left: Vec<String> = words.iter().filter(|w| spans(&self.label, w).is_none()).cloned().collect();
        left.is_empty() || self.kids.iter().any(|k| k.shows(&left))
    }
}

/// Where `word` matches in `text`, case aside: `*` any run of characters, `?` any one. The spans, in bytes, each as
/// short as it can be; none when it doesn't match, and an empty list when it matches nothing but itself (`*`).
pub fn spans(text: &str, word: &str) -> Option<Vec<(usize, usize)>> {
    let fold = |c: char| if matches!(c, 'ı' | 'İ') { 'i' } else { c.to_lowercase().next().unwrap_or(c) };
    let at: Vec<(usize, char)> = text.char_indices().map(|(i, c)| (i, fold(c))).collect();
    let pattern: Vec<char> = word.chars().map(fold).collect();
    let n = at.len();
    let byte = |i: usize| at.get(i).map_or(text.len(), |(b, _)| *b);
    // The shortest match from `start`, if any: where it ends.
    let end_from = |start: usize| {
        let mut can = vec![false; n + 1];
        can[start] = true;
        for &c in &pattern {
            let mut next = vec![false; n + 1];
            match c {
                '*' => {
                    if let Some(first) = can.iter().position(|b| *b) {
                        next[first..].iter_mut().for_each(|b| *b = true);
                    }
                }
                _ => {
                    for i in 0..n {
                        if can[i] && (c == '?' || at[i].1 == c) {
                            next[i + 1] = true;
                        }
                    }
                }
            }
            can = next;
        }
        can.iter().position(|b| *b)
    };
    let mut out = Vec::new();
    let mut matched = false;
    let mut start = 0;
    while start <= n {
        match end_from(start) {
            Some(end) if end > start => {
                out.push((byte(start), byte(end)));
                matched = true;
                start = end;
            }
            Some(_) => {
                matched = true;
                start += 1;
            }
            None => start += 1,
        }
    }
    matched.then_some(out)
}

/// The words of a search.
pub fn words(find: &str) -> Vec<String> {
    find.split_whitespace().map(str::to_string).collect()
}

impl BimApp {
    /// The Project Browser's palette: the minimap of the view, its tabs and its search over the tree, which scrolls under them.
    /// A family just loaded: the Project Browser shows Families, opened down to it, scrolled to it and highlighted.
    pub(crate) fn reveal_family(&mut self, name: &str) {
        self.browser_tab = Tab::Families;
        self.browser_reveal = Some(name.to_string());
        self.browser_scroll = true;
        // The path to it opens; its types stay as they were.
        self.browser_fold = None;
    }

    pub(crate) fn browser_f2_renames(&self) -> bool {
        self.shortcuts
            .action_for_chord(&crate::shortcuts::KeyChord::new(Key::F2, false, false, false, false))
            .is_none_or(|a| a.as_ref() != "ui.view.last_plan")
    }

    fn browser_rename_button(&self) -> Button<'static> {
        let button = Button::new(t("Rename"));
        if self.browser_f2_renames() { button.shortcut_text("F2") } else { button }
    }

    pub(crate) fn browser_palette(&mut self, ui: &mut Ui) {
        self.browser_rect = ui.max_rect();
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 4 }).show(ui, |ui| {
            self.minimap(ui);
            self.browser_tabs(ui);
            ui.add_space(4.0);
            self.browser_search(ui);
        });
        ui.separator();
        // A long, unwrapped row must scroll within the tree. Otherwise it widens the whole dock past
        // its limit and the view covers the left edge of every palette on the right (#1393).
        let scroll = egui::ScrollArea::both().auto_shrink([false, false]).min_scrolled_height(0.0);
        scroll.id_salt("browser").show(ui, |ui| egui::Frame::new().inner_margin(8.0).show(ui, |ui| self.browser(ui)));
    }

    /// One tab a kind, its icon, and the one in force named too, so they fit a narrow palette.
    fn browser_tabs(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for tab in Tab::ALL {
                let on = self.browser_tab == tab;
                let name = t(tab.name());
                // Named apart from the ribbon's Schedules and the tree's Families, for screen readers and tests.
                let what = tf("List {}", &[name]);
                let font = TextStyle::Small.resolve(ui.style()).clone();
                let text = (on && !crate::style::archicad()).then(|| ui.painter().layout_no_wrap(name.to_string(), font, pal().text));
                let width = 26.0 + text.as_ref().map_or(0.0, |g| g.size().x + 6.0);
                let sense = if tab.ready() { Sense::click() } else { Sense::hover() };
                let (rect, r) = ui.allocate_exact_size(vec2(width, 24.0), sense);
                r.widget_info(|| WidgetInfo::selected(Role::Button, tab.ready(), on, &what));
                let p = ui.painter();
                let fill = if on {
                    pal().select_fill
                } else if r.hovered() && tab.ready() {
                    pal().hover_fill
                } else {
                    egui::Color32::TRANSPARENT
                };
                p.rect(rect, 4.0, fill, if on { Stroke::new(1.0, pal().accent) } else { Stroke::NONE }, StrokeKind::Inside);
                if r.has_focus() {
                    p.rect_stroke(rect, 4.0, crate::style::focus_ring(), StrokeKind::Inside);
                }
                let ink = match (on, tab.ready()) {
                    (true, _) => pal().accent_ink,
                    (false, true) => pal().icon,
                    (false, false) => pal().muted.gamma_multiply(0.6),
                };
                let icon = Rect::from_center_size(rect.left_center() + vec2(13.0, 0.0), vec2(16.0, 16.0));
                icons::paint(p, tab.icon(), icon, ink);
                if let Some(g) = text {
                    p.galley(rect.left_center() + vec2(24.0, -g.size().y / 2.0), g, pal().accent_ink);
                }
                let r = if tab.ready() { r.on_hover_text(&what) } else { r.on_hover_text(t("Coming in a later version")) };
                if r.clicked() {
                    self.browser_tab = tab;
                }
            }
        });
    }

    /// The search: as it's typed, the tree keeps to what matches.
    fn browser_search(&mut self, ui: &mut Ui) {
        // Its own where it's drawn: in the frame a palette docks or floats it is drawn in two places.
        let id = ui.make_persistent_id("browser-find");
        // The hint goes once the field is clicked into, not only once something is typed.
        let focused = ui.memory(|m| m.has_focus(id));
        let frame = egui::Frame::new()
            .fill(pal().surface)
            .stroke(Stroke::new(1.0, if focused { pal().accent } else { pal().border }))
            .corner_radius(4.0)
            .inner_margin(egui::Margin { left: 4, right: 2, top: 1, bottom: 1 });
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::hover());
                icons::paint(ui.painter(), Icon::Search, Rect::from_center_size(r.center(), vec2(15.0, 15.0)), pal().muted);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if !self.browser_find.is_empty() && icon_button(ui, Icon::Close, "Clear the Search").clicked() {
                        self.browser_find.clear();
                    }
                    let hint = if focused {
                        String::new()
                    } else if crate::style::archicad() {
                        t("Search Project Map…").to_string()
                    } else {
                        t("Search…").to_string()
                    };
                    let edit = TextEdit::singleline(&mut self.browser_find)
                        .id(id)
                        .hint_text(hint)
                        .frame(egui::Frame::NONE)
                        .char_limit(MAX_FIND)
                        .desired_width(ui.available_width());
                    ui.add(edit).widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Search the Project Browser")));
                });
            });
        });
    }

    /// The tree: what the tab keeps to, as far as it matches the search.
    fn browser(&mut self, ui: &mut Ui) {
        let tree = self.browser_tree();
        self.browser_rows.clear();
        let words = words(&self.browser_find);
        // A target that undo, a delete or closing the project took away is no longer picked or edited.
        if self.browser_ren.as_ref().is_some_and(|r| !self.ren_exists(r)) {
            self.browser_ren = None;
        }
        if let Some(edit) = &self.browser_edit
            && !self.ren_exists(&edit.target)
        {
            let id = edit.id.unwrap_or_else(|| egui::Id::unique(("browser-rename", edit.target.key())));
            self.browser_edit = None;
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        let shown: Vec<&Node> = tree.iter().filter(|n| n.shows(&words)).collect();
        // The palette's empty space, under the rows: a click there lets the picking go. A hit test, not a widget: an
        // invisible clickable area would be a nameless focus stop for screen readers and the title bar's keyboard order.
        let tree_rect = ui.max_rect();
        let clicked_empty =
            |ui: &Ui| ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| tree_rect.contains(p)));
        if shown.is_empty() {
            let note = if words.is_empty() { t("Nothing here yet.") } else { t("Nothing matches the search.") };
            ui.label(egui::RichText::new(note).color(pal().muted));
            if clicked_empty(ui) {
                self.browser_sel.clear();
                self.browser_picked.clear();
                self.browser_anchor = None;
                self.browser_ren = None;
            }
            self.browser_scroll = false;
            return;
        }
        let mut act = None;
        // The row clicked, and what it renames: the outer option says a row (or the empty tree) was clicked, the inner one
        // what it renames, none where it renames nothing and so F2 has nothing.
        let mut click: Option<Option<Ren>> = None;
        // What `browser_move` names each row a click picks by: a drag of a picked row takes the others along.
        let mut moves = Vec::new();
        fn collect(n: &Node, out: &mut Vec<(BrowserSel, serde_json::Value, Option<OrgTree>)>) {
            if let (Some(s), Some(v)) = (&n.sel, &n.moves) {
                out.push((s.clone(), v.clone(), n.tree));
            }
            n.kids.iter().filter(|_| !n.sheet).for_each(|k| collect(k, out));
        }
        shown.iter().for_each(|n| collect(n, &mut moves));
        for node in &shown {
            self.browser_node(ui, node, &words, "", &mut act, &mut click, &moves);
        }
        // A plain click on the palette's empty space lets the rows go; a click on a group only folds it.
        let empty = act.is_none() && click.is_none() && !egui::Popup::is_any_open(ui.ctx()) && clicked_empty(ui);
        if empty {
            click = Some(None);
        }
        let clicked_row = click.is_some();
        if let Some(ren) = click {
            // A click on another row finishes the name being edited first, as the field losing the focus does, then the row
            // does what it is clicked for.
            if let Some(edit) = &self.browser_edit
                && ren.as_ref() != Some(&edit.target)
            {
                let id = edit.id.unwrap_or_else(|| egui::Id::unique(("browser-rename", edit.target.key())));
                self.finish_browser_rename(false);
                if self.browser_edit.is_none() {
                    ui.memory_mut(|m| m.surrender_focus(id));
                }
            }
            self.browser_ren = ren;
        }
        // Scrolled once; a click anywhere hands the browser back to the user and the highlight goes.
        self.browser_scroll = false;
        if act.is_some() || clicked_row {
            self.browser_reveal = None;
        }
        self.browser_fold = None;
        if let Some(act) = act {
            self.run_browser_act(act, ui.ctx());
        }
        if empty {
            self.browser_sel.clear();
            self.browser_picked.clear();
            self.browser_anchor = None;
        }
    }

    /// An entry, or a group and what in it shows: the words its groups matched are spent, the rest must match below.
    #[allow(clippy::too_many_arguments)]
    fn browser_node(
        &mut self,
        ui: &mut Ui,
        node: &Node,
        words: &[String],
        path: &str,
        act: &mut Option<Act>,
        click: &mut Option<Option<Ren>>,
        moves: &[(BrowserSel, serde_json::Value, Option<OrgTree>)],
    ) {
        let left: Vec<String> = words.iter().filter(|w| spans(&node.label, w).is_none()).cloned().collect();
        let editing = self.browser_edit.as_ref().is_some_and(|e| Some(&e.target) == node.rename.as_ref());
        // A click in the field is the row's own, not one on empty space, which would close it.
        if editing && self.browser_name_editor(ui) {
            *click = Some(node.rename.clone());
        }
        let path = format!("{path}/{}", node.label);
        if node.act != Act::Group {
            if editing {
                return;
            }
            if !node.sheet {
                self.browser_row(ui, node, words, act, click, moves);
                return;
            }
            // A sheet: a `+` unfolds the views placed on it, and its row is a row as any other.
            let id = ui.make_persistent_id(("browser-sheet", &path));
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
            let shows: Vec<&Node> = node.kids.iter().filter(|k| k.shows(&left)).collect();
            if !words.is_empty() && !left.is_empty() && !shows.is_empty() {
                state.set_open(true);
            } else if let Some(open) = self.browser_fold {
                state.set_open(open);
            }
            let header = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // As wide as the toggle a sheet with views on it has, so every sheet's name starts in one place.
                let gutter = vec2(ui.spacing().indent, ui.spacing().icon_width);
                if node.kids.is_empty() {
                    ui.allocate_exact_size(gutter, Sense::hover());
                } else {
                    let what = tf("Views on {}", &[&node.label]);
                    let toggle = state.show_toggle_button(ui, paint_plus);
                    toggle.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &what));
                }
                self.browser_row(ui, node, words, act, click, moves);
            });
            state.show_body_indented(&header.response, ui, |ui| {
                for kid in &shows {
                    self.browser_row(ui, kid, &left, act, click, moves);
                }
            });
            return;
        }
        if editing {
            // The family's or folder's name is edited in its row; what it holds stays under it, open as it was.
            let left_open = !words.is_empty() || self.browser_fold.unwrap_or(node.open);
            if left_open {
                ui.indent(("browser-edit", &path), |ui| {
                    for kid in node.kids.iter().filter(|k| k.shows(&left)) {
                        self.browser_node(ui, kid, &left, &path, act, click, moves);
                    }
                });
            }
            return;
        }
        let reveal = self.browser_reveal.as_deref() == Some(node.label.as_str());
        // A family reveal opens the groups above it, not the family's own types.
        let on_path = self.browser_reveal.as_deref().is_some_and(|label| node.label != label && holds(node, label));
        let text = marked(ui, &node.label, words, false);
        let header_response = if let Some(folder) = node.folder {
            // A folder: its open or closed folder in front, a row that picks it for F2, drags it and takes what is dropped.
            let id = ui.make_persistent_id(("browser", &path));
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, node.open);
            if on_path || !words.is_empty() {
                state.set_open(true);
            } else if let Some(open) = self.browser_fold {
                state.set_open(open);
            }
            let header = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let toggle = state.show_toggle_button(ui, paint_folder);
                let what = tf("Open or close {}", &[&node.label]);
                toggle.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &what));
                let on = self.browser_ren.as_ref() == node.rename.as_ref();
                let width = ui.available_width();
                let r = tree_row(ui, on, None, text, Sense::click_and_drag(), width);
                if r.double_clicked() {
                    state.toggle(ui);
                }
                if r.drag_started() {
                    let drag =
                        BrowserDrag { label: node.label.clone(), place: None, rows: Vec::new(), folders: vec![folder], tree: node.tree };
                    r.dnd_set_drag_payload(drag);
                }
                drag_ghost(ui, &r, &node.label);
                r
            });
            let r = header.inner;
            state.show_body_indented(&header.response, ui, |ui| {
                for kid in node.kids.iter().filter(|k| k.shows(&left)) {
                    self.browser_node(ui, kid, &left, &path, act, click, moves);
                }
            });
            r
        } else {
            let mut header = CollapsingHeader::new(text).id_salt(("browser", &path)).default_open(node.open);
            if on_path || !words.is_empty() {
                header = header.open(Some(true));
            } else if let Some(open) = self.browser_fold {
                header = header.open(Some(open));
            }
            let shown = header.show(ui, |ui| {
                for kid in node.kids.iter().filter(|k| k.shows(&left)) {
                    self.browser_node(ui, kid, &left, &path, act, click, moves);
                }
            });
            shown.header_response
        };
        if reveal {
            if self.browser_scroll {
                reveal_row(ui, header_response.rect);
            }
            ui.painter().rect_filled(header_response.rect, 4.0, pal().accent.gamma_multiply(0.12));
            ui.painter().rect_stroke(header_response.rect, 4.0, Stroke::new(1.5, pal().accent), egui::StrokeKind::Inside);
        }
        if header_response.clicked() {
            *click = Some(node.rename.clone());
            self.browser_focus = true;
        }
        if node.rename.is_some() && self.browser_ren == node.rename {
            paint_selected(ui, header_response.rect);
        }
        // Organized by hand, a folder and the top of a tree take the rows and folders of their tree dropped on them.
        let by_hand = self.session.model.browser.mode == org::Mode::Folders;
        if by_hand && let Some(tree) = node.tree {
            self.drop_target(ui, &header_response, tree, node.folder, act);
        }
        let mut picks = Vec::new();
        node.picks(words, &mut picks);
        let folder_menu: Vec<(&'static str, Act)> = match (by_hand, node.tree, node.folder) {
            (true, Some(tree), folder) => {
                let mut items = vec![(msg!("New Folder"), Act::NewFolder(tree, folder))];
                if let Some(g) = folder {
                    items.push((msg!("Rename"), Act::Rename(Ren::Folder(g))));
                    items.push((msg!("Delete Folder"), Act::Do("browser_folder", serde_json::json!({"folder": g, "delete": true}))));
                }
                items
            }
            _ => Vec::new(),
        };
        header_response.context_menu(|ui| {
            if !node.lead.is_empty() {
                browser_menu(ui, &node.lead, act);
                ui.separator();
            }
            // A group that names something (a family, say) is renamed from here, F2 beside it; a folder's Rename is its own.
            if node.folder.is_none()
                && let Some(ren) = &node.rename
            {
                if ui.add(self.browser_rename_button()).clicked() {
                    *act = Some(Act::Rename(ren.clone()));
                    ui.close();
                }
                ui.separator();
            }
            browser_menu(ui, &folder_menu, act);
            // The group's own items: Linked Models' Reload All, say.
            browser_menu(ui, &node.menu, act);
            if !folder_menu.is_empty() || !node.menu.is_empty() {
                ui.separator();
            }
            common_menu(ui, act, picks);
        });
    }

    /// A row that is no group: a view, a sheet, a schedule, a type, a link. A click picks it, a double click opens it (a view)
    /// or does what it is for; it drags to a sheet or, organized by hand, into a folder.
    fn browser_row(
        &mut self,
        ui: &mut Ui,
        node: &Node,
        words: &[String],
        act: &mut Option<Act>,
        click: &mut Option<Option<Ren>>,
        moves: &[(BrowserSel, serde_json::Value, Option<OrgTree>)],
    ) {
        if self.browser_edit.as_ref().is_some_and(|e| Some(&e.target) == node.rename.as_ref()) {
            if self.browser_name_editor(ui) {
                *click = Some(node.rename.clone());
            }
            return;
        }
        let sel = node.sel.clone();
        if node.act != Act::Group
            && let Some(sel) = &sel
        {
            self.browser_rows.push(VisibleRow { sel: sel.clone(), act: node.act.clone(), rename: node.rename.clone() });
        }
        // Its place among them: a view on an unfolded sheet has a second row of its own there.
        let place = self.browser_rows.len().saturating_sub(1);
        // The arrow keys' row is scrolled to; a family or folder just revealed is, instead of it.
        let scroll_to = self.browser_scroll
            && self.browser_reveal.is_none()
            && self.browser_cursor == place
            && sel.as_ref().is_some_and(|s| self.browser_sel.contains(s));
        // A view opens on a double click: its row is filled by the pick alone, while the view on screen is underlined,
        // so a picked view and the open one never look alike.
        let view_row = node.pick().is_some();
        let on = match &sel {
            Some(s) if view_row => self.browser_sel.contains(s) || (self.browser_sel.is_empty() && node.on),
            Some(s) => self.browser_sel.contains(s) || (self.browser_sel.len() <= 1 && node.on),
            None => node.on,
        };
        let text = marked(ui, &node.label, words, view_row && node.on && !on);
        let by_hand = self.session.model.browser.mode == org::Mode::Folders;
        let movable = by_hand && node.moves.is_some();
        let draggable = node.drag.is_some() || movable;
        let sense = if draggable { Sense::click_and_drag() } else { Sense::click() };
        let icon = node.icon.map(|(icon, placed)| (icon, if placed { pal().accent_ink } else { pal().muted }));
        let width = ui.available_width();
        let r = tree_row(ui, on, icon, text, sense, width);
        if draggable && r.drag_started() {
            // A picked row takes the other picked rows of its tree along into a folder; a sheet takes it alone.
            let picked = sel.as_ref().is_some_and(|s| self.browser_sel.contains(s)) && self.browser_sel.len() > 1;
            let rows: Vec<serde_json::Value> = match (&node.moves, picked) {
                (Some(_), true) => moves
                    .iter()
                    .filter(|(s, _, tree)| self.browser_sel.contains(s) && *tree == node.tree)
                    .map(|(_, v, _)| v.clone())
                    .collect(),
                (Some(v), false) => vec![v.clone()],
                (None, _) => Vec::new(),
            };
            let place = if picked && rows.len() > 1 { None } else { node.drag.clone() };
            r.dnd_set_drag_payload(BrowserDrag { label: node.label.clone(), place, rows, folders: Vec::new(), tree: node.tree });
        }
        if draggable {
            drag_ghost(ui, &r, &node.label);
        }
        if scroll_to {
            reveal_row(ui, r.rect);
        }
        // A drag's release can still report a click on the row. Remember that a drag is in progress and ignore the click; the
        // flag is cleared on the next frame after release.
        let (row_clicked, row_double) = if draggable {
            let dragging_key = egui::Id::unique("browser-dragging");
            let release_key = egui::Id::unique("browser-drag-release");
            let pressed = ui.input(|i| i.pointer.any_pressed());
            let released = ui.input(|i| i.pointer.any_released());
            if pressed {
                ui.data_mut(|d| {
                    d.insert_temp(dragging_key, false);
                    d.insert_temp(release_key, false);
                });
            }
            if r.drag_started() || r.dragged() {
                ui.data_mut(|d| d.insert_temp(dragging_key, true));
            }
            let dragging = ui.data(|d| d.get_temp::<bool>(dragging_key).unwrap_or(false));
            let clicked = r.clicked() && !dragging;
            let double = r.double_clicked() && !dragging;
            if released {
                ui.data_mut(|d| d.insert_temp(release_key, true));
            } else if ui.data(|d| d.get_temp::<bool>(release_key).unwrap_or(false)) {
                ui.data_mut(|d| {
                    d.insert_temp(dragging_key, false);
                    d.insert_temp(release_key, false);
                });
            }
            (clicked, double)
        } else {
            (r.clicked(), r.double_clicked())
        };
        // A double click opens a view; a single click only picks it. The second click of a double click may report both,
        // so the double is asked first.
        if row_double || row_clicked || r.secondary_clicked() {
            self.browser_cursor = place;
        }
        if row_double {
            *click = Some(node.rename.clone());
            self.browser_focus = true;
            if let Some(s) = sel.clone() {
                self.browser_sel = vec![s.clone()];
                self.browser_anchor = Some(s);
                self.sync_browser_picked();
            }
            *act = Some(node.act.clone());
        } else if row_clicked {
            *click = Some(node.rename.clone());
            // The row's own click is the focus, whatever the palette's rect measured last frame.
            self.browser_focus = true;
            let mods = ui.input(|i| i.modifiers);
            if let Some(s) = sel.clone().filter(|_| mods.command || mods.shift) {
                if matches!(s, BrowserSel::View(_)) {
                    self.selection.clear();
                }
                *act = Some(Act::Choose(s, mods.shift, mods.command));
            } else {
                if let Some(s) = sel.clone() {
                    self.browser_sel = vec![s.clone()];
                    self.browser_anchor = Some(s);
                    if view_row {
                        self.selection.clear();
                    }
                    self.sync_browser_picked();
                }
                // A view or a sheet is picked by a click and opened by a double click.
                if !view_row {
                    *act = Some(node.act.clone());
                }
            }
        }
        if node.rename.is_some() && self.browser_ren == node.rename {
            paint_selected(ui, r.rect);
        }
        // A right click outside the picked rows picks the one clicked, as a list does; one on them keeps them all.
        if r.secondary_clicked()
            && let Some(s) = sel.as_ref()
        {
            self.browser_focus = true;
            if !self.browser_sel.contains(s) {
                self.browser_sel = vec![s.clone()];
                self.browser_anchor = Some(s.clone());
                self.sync_browser_picked();
            }
        }
        // Of the picked when it is one of them, else of itself.
        let pick = sel.as_ref().and_then(|s| match s {
            BrowserSel::View(p) => Some(*p),
            _ => None,
        });
        let picks = match pick {
            Some(p) if self.browser_picked.len() > 1 && self.browser_picked.contains(&p) => self.browser_picked.clone(),
            Some(p) => vec![p],
            None => Vec::new(),
        };
        let delete = node.delete.as_ref().map(|_| sel.as_ref().map_or(msg!("Delete"), BrowserSel::delete_label));
        let rename = node.rename.clone();
        r.context_menu(|ui| {
            // Rename, Delete (when the row can be deleted), its own items, then what every row of the browser has.
            if let Some(ren) = &rename {
                let mut response = ui.add(self.browser_rename_button());
                if matches!(ren, Ren::Sheet(_)) {
                    response = response.on_hover_text(t("A sheet's number changes in Properties."));
                }
                if response.clicked() {
                    *act = Some(Act::Rename(ren.clone()));
                    ui.close();
                }
                ui.separator();
            }
            // A view of the project's (not a family document's) can be the one it opens on.
            if let Some(pick) = node.pick().filter(|p| !matches!(p, Pick::View(Sheet::Family(..)))) {
                if ui.button(t("Make Starting View")).clicked() {
                    *act = Some(Act::StartingView(pick));
                    ui.close();
                }
                ui.separator();
            }
            let mut any = false;
            if let Some(label) = delete {
                if ui.button(t(label)).clicked() {
                    *act = Some(Act::DeleteSel);
                    ui.close();
                }
                any = true;
            }
            if !node.menu.is_empty() {
                browser_menu(ui, &node.menu, act);
                any = true;
            }
            if any {
                ui.separator();
            }
            common_menu(ui, act, picks);
        });
    }

    /// `r`, a folder or the top of `tree`, as where rows and folders of the tree are dropped: lit while one is over it, moved
    /// into it when let go.
    fn drop_target(&mut self, ui: &Ui, r: &egui::Response, tree: OrgTree, folder: Option<Guid>, act: &mut Option<Act>) {
        let fits = |d: &BrowserDrag| {
            d.tree == Some(tree) && (!d.rows.is_empty() || !d.folders.is_empty()) && !d.folders.contains(&folder.unwrap_or_default())
        };
        if let Some(d) = r.dnd_hover_payload::<BrowserDrag>()
            && fits(&d)
        {
            ui.painter().rect_stroke(r.rect, 4.0, Stroke::new(1.5, pal().accent), StrokeKind::Inside);
        }
        if let Some(d) = r.dnd_release_payload::<BrowserDrag>()
            && fits(&d)
        {
            *act = Some(Act::Move { rows: d.rows.clone(), folders: d.folders.clone(), to: folder, tree });
        }
    }

    /// Does what a row's action does, from a click, a double click or Enter on the picked row.
    fn run_browser_act(&mut self, act: Act, ctx: &Context) {
        match act {
            Act::EditFamily(name) => self.edit_family(&name),
            Act::SaveFamilyAs(name) => self.save_family_as(ctx, &name),
            Act::Rename(ren) => self.begin_browser_rename(Some(ren)),
            Act::Open(sheet) => self.open_sheet(sheet),
            Act::Open3D(id) => self.open_3d(id),
            Act::Choose(sel, shift, ctrl) => {
                let words = words(&self.browser_find);
                let mut order = Vec::new();
                for node in &self.browser_tree() {
                    node.sels(&words, &mut order);
                }
                let at = |s: &BrowserSel| order.iter().position(|o| o == s);
                match (shift, self.browser_anchor.as_ref().and_then(at), at(&sel)) {
                    (true, Some(a), Some(b)) => {
                        let run = order[a.min(b)..=a.max(b)].to_vec();
                        if ctrl {
                            for s in run {
                                if !self.browser_sel.contains(&s) {
                                    self.browser_sel.push(s);
                                }
                            }
                        } else {
                            self.browser_sel = run;
                        }
                    }
                    _ => {
                        // Ctrl adds the view the window shows first, as the one picked before it.
                        if matches!(sel, BrowserSel::View(_))
                            && self.browser_sel.is_empty()
                            && let Some(open) =
                                order.iter().find(|s| matches!(s, BrowserSel::View(Pick::View(sh)) if *sh == self.tab_sheet()))
                        {
                            self.browser_sel.push(open.clone());
                        }
                        if let Some(i) = self.browser_sel.iter().position(|s| *s == sel) {
                            self.browser_sel.remove(i);
                        } else {
                            self.browser_sel.push(sel.clone());
                        }
                        self.browser_anchor = Some(sel);
                    }
                }
                self.sync_browser_picked();
            }
            Act::NewSet(picks) => {
                let mut views: Vec<Id> = Vec::new();
                for id in picks.into_iter().filter_map(Pick::element) {
                    if !views.contains(&id) {
                        views.push(id);
                    }
                }
                if views.is_empty() {
                    self.status = crate::Status { text: t("None of these can be printed yet.").into(), error: true, folders: Vec::new() };
                } else {
                    self.name_set = Some(crate::printsets::NameSet { name: self.free_set_name(), views, error: None });
                }
            }
            Act::Fold(open) => self.browser_fold = Some(open),
            Act::StartingView(pick) => self.make_starting_view(pick),
            Act::Publisher => self.open_publisher(),
            Act::Place(family, ty) => {
                let tool = self.pick_to_place(family, ty);
                self.set_tool(tool);
            }
            Act::Duplicate(view, mode) => self.duplicate_view_of(view, mode),
            Act::Duplicate3D(view, mode) => self.duplicate_3d(view, mode),
            Act::AskDuplicate(view) => self.ask_duplicate(view),
            Act::CopyOverrides(view) => self.copy_view_overrides(Some(view)),
            Act::PasteOverrides => {
                let m = &self.session.model;
                let views = self.browser_picked.iter().filter_map(|p| match p.element() {
                    Some(id) => bimcraft_core::graphics::graphics_of(m, id).map(|_| serde_json::json!(id)),
                    None => matches!(p, Pick::View3D(None)).then(|| serde_json::json!("{3D}")),
                });
                let to = views.collect();
                self.paste_view_overrides(to);
            }
            Act::DuplicateSchedule(schedule) => self.duplicate_schedule(schedule),
            Act::Underlay(source) => self.show_as_underlay(source),
            Act::DeleteSel => self.browser_delete(),
            Act::Do(command, params) => {
                self.run(command, params);
            }
            Act::Pick(category, name) => {
                self.types.insert(category, name);
            }
            Act::Select(id) => self.selection = vec![id],
            Act::EditFraming(id) => {
                self.selection = vec![id];
                self.open_framing_system();
            }
            Act::PlaceFraming(id) => {
                self.selection = vec![id];
                self.open_framing_members();
            }
            Act::EditType(category, name) => {
                self.type_dialog =
                    Some(crate::properties::TypeDialog::new(&self.session.model, category, name, Vec::new(), self.show_units));
            }
            Act::NewType(category) => self.new_type(category),
            Act::SelectInstances(params, scope) => self.select_instances(params, scope),
            Act::Move { rows, folders, to, tree } => {
                let mut params = serde_json::json!({"tree": tree.key(), "to": to});
                if !rows.is_empty() {
                    params["views"] = serde_json::json!(rows);
                }
                if !folders.is_empty() {
                    params["folders"] = serde_json::json!(folders);
                }
                self.run("browser_move", params);
            }
            Act::NewFolder(tree, within) => self.new_browser_folder(tree, within),
            Act::Organization => self.open_browser_org(),
            Act::FindIndex(cloud) => self.find_cloud_index(ctx, cloud),
            Act::DeleteIndex(cloud) => self.index_delete = Some(cloud),
            Act::RebuildIndex(cloud) => self.rebuild_cloud_index(cloud),
            _ => {}
        }
    }

    /// The visible pickable row that is the browser's active selection: the anchor when it shows, else the last picked. A view
    /// on an unfolded sheet has two rows, there and among the views: the one the click or the keys were last on, or nearest to it.
    fn active_browser_row(&self) -> Option<usize> {
        let here = |sel: &BrowserSel| {
            let rows = self.browser_rows.iter().enumerate().filter(|(_, row)| &row.sel == sel);
            rows.map(|(i, _)| i).min_by_key(|i| i.abs_diff(self.browser_cursor))
        };
        self.browser_anchor
            .as_ref()
            .filter(|sel| self.browser_sel.contains(sel))
            .and_then(here)
            .or_else(|| self.browser_sel.last().and_then(here))
    }

    /// Picks the visible row at `at` alone, as a plain click does, and scrolls it into view.
    fn select_browser_row(&mut self, at: usize) -> bool {
        let Some(row) = self.browser_rows.get(at).cloned() else { return false };
        let view_row = matches!(row.sel, BrowserSel::View(_));
        self.browser_cursor = at;
        self.browser_sel = vec![row.sel.clone()];
        self.browser_anchor = Some(row.sel);
        self.browser_ren = row.rename;
        if view_row {
            self.selection.clear();
        }
        self.sync_browser_picked();
        self.browser_focus = true;
        self.browser_reveal = None;
        self.browser_scroll = true;
        true
    }

    /// Moves the browser's cursor by `delta` visible rows: ArrowDown/ArrowUp. A view is not opened.
    pub(crate) fn browser_step(&mut self, delta: isize) -> bool {
        let Some(last) = self.browser_rows.len().checked_sub(1) else { return false };
        let next = match self.active_browser_row() {
            Some(i) => (i as isize + delta).clamp(0, last as isize) as usize,
            None if delta < 0 => last,
            None => 0,
        };
        self.select_browser_row(next);
        true
    }

    /// Moves the browser's cursor to the first or last visible row: Home/End.
    pub(crate) fn browser_edge(&mut self, last: bool) -> bool {
        let Some(end) = self.browser_rows.len().checked_sub(1) else { return false };
        self.select_browser_row(if last { end } else { 0 });
        true
    }

    /// Whether the browser has a visible picked row for Enter to open: none while a folder or a family is the row last clicked,
    /// which F2 renames, whatever was picked before it.
    pub(crate) fn browser_has_selection(&self) -> bool {
        !matches!(self.browser_ren, Some(Ren::Folder(_) | Ren::Family(_))) && self.active_browser_row().is_some()
    }

    /// Opens the picked browser row as a double click does, through its own action. False when no visible row is picked.
    pub(crate) fn browser_open_selected(&mut self, ctx: &Context) -> bool {
        let Some(at) = self.active_browser_row() else { return false };
        let row = self.browser_rows[at].clone();
        self.browser_ren = row.rename;
        self.browser_reveal = None;
        self.browser_fold = None;
        self.run_browser_act(row.act, ctx);
        true
    }

    /// Delete what the browser's picked rows hold: their elements in one `delete`, their types through `delete_type`, all as
    /// one undo step. A built-in row has nothing to delete and stays picked; an error leaves the model and the picking as they
    /// were.
    pub(crate) fn browser_delete(&mut self) {
        let mut targets: Vec<BrowserDelete> = Vec::new();
        for sel in &self.browser_sel {
            if let Some(target) = sel.delete().map(|t| self.of_level(t))
                && !targets.contains(&target)
            {
                targets.push(target);
            }
        }
        if targets.is_empty() {
            return;
        }
        let mut ids: Vec<Id> = Vec::new();
        for target in &targets {
            if let BrowserDelete::Element(id) = target
                && !ids.contains(id)
            {
                ids.push(*id);
            }
        }
        let mut commands: Vec<(&str, serde_json::Value)> = Vec::new();
        if !ids.is_empty() {
            commands.push(("delete", serde_json::json!({"ids": ids})));
        }
        for target in &targets {
            match target {
                BrowserDelete::Type { category, name } => {
                    commands.push(("delete_type", serde_json::json!({"category": category, "type": name})));
                }
                BrowserDelete::FamilyType { family, name } => {
                    commands.push(("delete_type", serde_json::json!({"family": family, "type": name})));
                }
                BrowserDelete::Element(_) => {}
            }
        }
        let count = targets.len();
        match self.exec_batch("Delete", &commands) {
            Ok(_) => {
                // The rows deleted go; a built-in row picked alongside them stays.
                self.browser_sel.retain(|s| s.delete().is_none());
                self.sync_browser_picked();
                if self.browser_sel.is_empty() {
                    self.browser_anchor = None;
                }
                let model = &self.session.model;
                let selection = &mut self.selection;
                selection.retain(|id| model.elements.get(*id).is_some());
                self.leave_deleted_view();
                self.status = crate::Status { text: tf("Deleted {} items", &[&count.to_string()]), error: false, folders: Vec::new() };
            }
            Err(e) => self.status = crate::Status { text: e, error: true, folders: Vec::new() },
        }
    }

    /// A level's own plan, a view of its own once renamed, still stands for its level: Delete on its row takes what it
    /// took before the rename.
    fn of_level(&self, target: BrowserDelete) -> BrowserDelete {
        let m = &self.session.model;
        match target {
            BrowserDelete::Element(id) => {
                BrowserDelete::Element(m.plan_view(id).filter(|v| v.primary).and_then(|v| m.elements.id(v.level)).unwrap_or(id))
            }
            other => other,
        }
    }

    /// The views and sheets among the picked rows, in order: what Properties shows for several and a print set holds.
    fn sync_browser_picked(&mut self) {
        self.browser_picked = self
            .browser_sel
            .iter()
            .filter_map(|s| match s {
                BrowserSel::View(p) => Some(*p),
                _ => None,
            })
            .collect();
    }

    /// Whether the single view picked in the Project Browser is the one the window shows now, so Properties shows its full
    /// palette (Graphics, View Scale, Focal Length and the rest) as it does for the active view alone.
    pub(crate) fn browser_pick_shows_active(&self) -> bool {
        let [pick] = self.browser_picked.as_slice() else { return false };
        match *pick {
            Pick::View(Sheet::View3D) => self.tab_sheet() == Sheet::View3D,
            Pick::View(sheet) => self.tab_sheet() == sheet,
            Pick::View3D(id) => {
                self.sheet == Sheet::View3D
                    && match (id, self.active_3d()) {
                        (None, None) => true,
                        (Some(a), Some(b)) => a == b,
                        _ => false,
                    }
            }
        }
    }

    /// Picks the view `view` in the Project Browser as its row's click does: the selection lets go, and Properties shows the
    /// view's own parameters.
    pub(crate) fn show_view_properties(&mut self, view: Id) {
        let Some(pick) = Pick::of_view(&self.session.model, view) else { return };
        self.selection.clear();
        let picked = BrowserSel::View(pick);
        self.browser_sel = vec![picked.clone()];
        self.browser_anchor = Some(picked);
        self.sync_browser_picked();
    }

    /// A deletion that took the view on screen opens the first plan, or the 3D view when the project has no level left.
    fn leave_deleted_view(&mut self) {
        let m = &self.session.model;
        let gone = match self.tab_sheet() {
            Sheet::Plan(id) | Sheet::Ceiling(id) => m.level(id).is_none() && m.elements.get(id).is_none(),
            Sheet::Section(id) | Sheet::Drafting(id) | Sheet::Table(id) => m.elements.get(id).is_none(),
            Sheet::Paper(id) => m.sheet(id).is_none(),
            Sheet::View3D | Sheet::Schedule(_) | Sheet::Family(..) => false,
        };
        if gone {
            if let Some((id, _)) = self.session.model.levels().first() {
                let id = *id;
                self.open_sheet(Sheet::Plan(id));
            } else {
                self.open_sheet(Sheet::View3D);
            }
        }
    }

    /// The name being edited, in the row it belongs to: Enter saves, Esc cancels, and losing the focus saves what it can and
    /// cancels what it can't, so the user is never locked in the field. Whether the field was clicked.
    fn browser_name_editor(&mut self, ui: &mut Ui) -> bool {
        let Some(mut edit) = self.browser_edit.take() else { return false };
        let id = ui.make_persistent_id(("browser-rename", edit.target.key()));
        edit.id = Some(id);
        // Esc closes the editor: the name stays as it was.
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            ui.memory_mut(|m| m.surrender_focus(id));
            self.status = crate::Status::default();
            return false;
        }
        let (focus, select_all) = (edit.focus, edit.select_all);
        edit.focus = false;
        edit.select_all = false;
        let mut text = edit.text.clone();
        let r = ui.add(TextEdit::singleline(&mut text).id(id).desired_width(ui.available_width()).char_limit(MAX_TEXT));
        let accessible = t("New name").to_string();
        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, accessible.clone()));
        if focus {
            r.request_focus();
            if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
                let end = CCursor::new(text.chars().count());
                let range = if select_all { CCursorRange::two(CCursor::new(0), end) } else { CCursorRange::one(end) };
                state.cursor.set_char_range(Some(range));
                state.store(ui.ctx(), id);
            }
        }
        edit.text = text;
        if let Some(error) = &edit.error {
            r.clone().on_hover_text(error);
            paint_refused(ui, r.rect);
            ui.label(egui::RichText::new(error).color(pal().error).small());
        }
        let entered = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let lost = r.lost_focus();
        if entered || lost {
            let keep = entered;
            self.browser_edit = Some(edit);
            self.finish_browser_rename(keep);
            if self.browser_edit.is_none() {
                ui.memory_mut(|m| m.surrender_focus(id));
            }
        } else {
            self.browser_edit = Some(edit);
        }
        r.clicked()
    }

    /// Whether a row can still be renamed: its element, family or type is still the project's.
    pub(crate) fn ren_exists(&self, ren: &Ren) -> bool {
        let m = &self.session.model;
        match ren {
            Ren::Level(id) | Ren::CeilingLevel(id) => matches!(m.elements.get(*id), Some(Element::Level(_))),
            Ren::View(id) | Ren::CeilingView(id) => matches!(
                m.elements.get(*id),
                Some(
                    Element::PlanView(_)
                        | Element::Section(_)
                        | Element::Elevation(_)
                        | Element::DetailView(_)
                        | Element::DraftingView(_)
                        | Element::View3D(_)
                        | Element::Schedule(_)
                        | Element::PanelSchedule(_)
                        | Element::RebarDetail(_)
                        | Element::ColumnSchedule(_)
                )
            ),
            Ren::Default3D => true,
            Ren::Sheet(id) => m.sheet(*id).is_some(),
            Ren::BuiltinSchedule(cat) => schedule::builtin(None, Some(cat)).is_some(),
            Ren::Family(name) => m.families.contains_key(name),
            Ren::Type { category, family, name } => match (category, family) {
                (Some(cat), _) => m.type_names(cat).contains(&name.as_str()),
                (None, Some(family)) => m.families.get(family).is_some_and(|f| f.types.contains_key(name)),
                (None, None) => false,
            },
            Ren::Folder(g) => m.browser.find(*g).is_some(),
        }
    }

    /// What a row is called now: a sheet by its name alone, the default `{3D}`, a built-in schedule as it shows.
    fn ren_name(&self, ren: &Ren) -> String {
        let m = &self.session.model;
        match ren {
            Ren::Level(id) | Ren::View(id) | Ren::CeilingView(id) => m.view_name(*id).unwrap_or_default().to_string(),
            Ren::CeilingLevel(id) => m.ceiling_view_name(*id).unwrap_or_default().to_string(),
            Ren::Sheet(id) => m.sheet(*id).map_or_else(String::new, |s| s.name.clone()),
            Ren::Default3D => "{3D}".to_string(),
            Ren::BuiltinSchedule(cat) => schedule::standard(m, cat).1.name,
            Ren::Family(name) => name.clone(),
            Ren::Type { name, .. } => name.clone(),
            Ren::Folder(g) => {
                m.browser.find(*g).and_then(|(tree, at)| m.browser.at(tree, &at)).map_or_else(String::new, |f| f.name.clone())
            }
        }
    }

    /// The command's parameters for renaming `ren` to `to`.
    fn ren_params(&self, ren: &Ren, to: &str) -> serde_json::Value {
        match ren {
            Ren::Level(id) => serde_json::json!({"level": id, "plan": "floor", "rename": to}),
            Ren::CeilingLevel(id) => serde_json::json!({"level": id, "plan": "ceiling", "rename": to}),
            Ren::View(id) | Ren::CeilingView(id) | Ren::Sheet(id) => serde_json::json!({"id": id, "rename": to}),
            Ren::Default3D => serde_json::json!({"view": "{3D}", "rename": to}),
            Ren::BuiltinSchedule(cat) => serde_json::json!({"schedule": cat, "rename": to}),
            Ren::Family(name) => serde_json::json!({"family": name, "rename": to}),
            Ren::Type { category: Some(cat), name, .. } => serde_json::json!({"category": cat, "type": name, "rename": to}),
            Ren::Type { family: Some(family), name, .. } => serde_json::json!({"family": family, "type": name, "rename": to}),
            Ren::Type { .. } => serde_json::Value::Null,
            Ren::Folder(g) => serde_json::json!({"folder": g, "rename": to}),
        }
    }

    /// Opens the name editor on `target`, or on the row picked when it is none. A second F2 on the same row selects the name.
    pub(crate) fn begin_browser_rename(&mut self, target: Option<Ren>) {
        let Some(ren) = target.or_else(|| self.browser_ren.clone()) else {
            self.status =
                crate::Status { text: t("Select an item in the Project Browser to rename.").into(), error: false, folders: Vec::new() };
            return;
        };
        if !self.ren_exists(&ren) {
            self.browser_ren = None;
            self.browser_edit = None;
            self.status = crate::Status { text: t("This item can't be renamed.").into(), error: true, folders: Vec::new() };
            return;
        }
        self.browser_ren = Some(ren.clone());
        if let Some(edit) = &mut self.browser_edit
            && edit.target == ren
        {
            edit.focus = true;
            edit.select_all = true;
            return;
        }
        let was = self.ren_name(&ren);
        self.browser_edit = Some(BrowserEdit { target: ren, text: was.clone(), was, error: None, focus: true, select_all: true, id: None });
        self.status = crate::Status::default();
    }

    /// Saves the name being edited: one command, one Undo step. With `keep` the editor stays open on what the command
    /// refused, so Enter never loses what was typed.
    pub(crate) fn finish_browser_rename(&mut self, keep: bool) {
        let Some(edit) = self.browser_edit.clone() else { return };
        // The target went while the field was open (Undo, a delete): the editor closes and no command runs.
        if !self.ren_exists(&edit.target) {
            self.browser_edit = None;
            self.browser_ren = None;
            return;
        }
        let text = edit.text.trim().to_string();
        if text.chars().count() > MAX_TEXT {
            let error = tf("A name is at most {} characters.", &[&MAX_TEXT.to_string()]);
            self.rename_refused(edit, error, keep);
            return;
        }
        if text.is_empty() {
            self.rename_refused(edit, t("A name can't be empty.").to_string(), keep);
            return;
        }
        if text == edit.was {
            self.browser_edit = None;
            self.status = crate::Status::default();
            return;
        }
        let params = self.ren_params(&edit.target, &text);
        let command = if matches!(edit.target, Ren::Folder(_)) { "browser_folder" } else { "rename" };
        match self.exec(command, &params) {
            Ok(reply) => {
                self.browser_edit = None;
                self.status = crate::Status::default();
                self.renamed(edit, &text, &reply);
            }
            Err(error) => self.rename_refused(edit, error, keep),
        }
    }

    /// The editor stays open on what was refused, or closes and says why in the status line.
    fn rename_refused(&mut self, mut edit: BrowserEdit, error: String, keep: bool) {
        if keep {
            edit.error = Some(error);
            edit.focus = true;
            edit.select_all = false;
            self.browser_edit = Some(edit);
            self.status = crate::Status::default();
        } else {
            self.browser_edit = None;
            self.status = crate::Status { text: error, error: true, folders: Vec::new() };
        }
    }

    /// What follows a successful rename: the row stays picked at its new name, and Component and the Type Selector follow the
    /// family or the type, so they don't go on placing a name that is gone.
    fn renamed(&mut self, edit: BrowserEdit, to: &str, reply: &serde_json::Value) {
        let id = reply.get("id").and_then(serde_json::Value::as_u64);
        if matches!(&edit.target, Ren::Default3D)
            && let Some(id) = id
        {
            self.open_3d(Some(id));
        }
        // A level's own plan made a view: its tabs, and the views picked for printing, follow the new view.
        if let Some(id) = id {
            let level = match edit.target {
                Ren::Level(level) => Some((level, false)),
                Ren::CeilingLevel(level) => Some((level, true)),
                _ => None,
            };
            if let Some((level, ceiling)) = level {
                let old = if ceiling { Sheet::Ceiling(level) } else { Sheet::Plan(level) };
                let new = if ceiling { Sheet::Ceiling(id) } else { Sheet::Plan(id) };
                for sheet in &mut self.views {
                    if *sheet == old {
                        *sheet = new;
                    }
                }
                for float in &mut self.floating {
                    if float.sheet == old {
                        float.sheet = new;
                    }
                }
                if let Some(temp) = self.temporary.remove(&old) {
                    self.temporary.insert(new, temp);
                }
                if self.sheet == old {
                    self.sheet = new;
                }
                if self.front == old {
                    self.front = new;
                }
            }
        }
        let target = match &edit.target {
            Ren::Level(one) => id.map_or(Ren::Level(*one), Ren::View),
            Ren::CeilingLevel(one) => id.map_or(Ren::CeilingLevel(*one), Ren::CeilingView),
            Ren::View(one) => Ren::View(*one),
            Ren::CeilingView(one) => Ren::CeilingView(*one),
            Ren::Sheet(one) => Ren::Sheet(*one),
            Ren::Default3D => id.map_or(Ren::Default3D, Ren::View),
            Ren::BuiltinSchedule(cat) => Ren::BuiltinSchedule(cat),
            Ren::Family(_) => Ren::Family(to.to_string()),
            Ren::Type { category, family, .. } => Ren::Type { category: *category, family: family.clone(), name: to.to_string() },
            Ren::Folder(g) => Ren::Folder(*g),
        };
        // The list's picks follow the new view or name, so Delete and a print set never act on one that is gone.
        let moved = |sel: &mut BrowserSel| match (sel, &edit.target) {
            (BrowserSel::View(Pick::View(Sheet::Plan(k))), Ren::Level(level))
            | (BrowserSel::View(Pick::View(Sheet::Ceiling(k))), Ren::CeilingLevel(level))
                if *k == *level =>
            {
                *k = id.unwrap_or(*k);
            }
            (BrowserSel::View(Pick::View3D(k @ None)), Ren::Default3D) => *k = id,
            (BrowserSel::Type { category, name }, Ren::Type { category: Some(c), .. }) if *category == **c && *name == edit.was => {
                *name = to.to_string();
            }
            (BrowserSel::FamilyType { family, name }, Ren::Type { family: Some(f), .. }) if *family == *f && *name == edit.was => {
                *name = to.to_string();
            }
            (BrowserSel::FamilyType { family, .. }, Ren::Family(_)) if *family == edit.was => *family = to.to_string(),
            _ => {}
        };
        self.browser_sel.iter_mut().chain(self.browser_anchor.iter_mut()).for_each(moved);
        self.sync_browser_picked();
        if let Ren::Family(_) = &edit.target
            && let Some((family, _)) = &mut self.component
            && *family == edit.was
        {
            *family = to.to_string();
        }
        if let Ren::Type { category, family, .. } = &edit.target {
            if let Some(cat) = category
                && self.types.get(cat).is_some_and(|t| *t == edit.was)
            {
                self.types.insert(cat, to.to_string());
            }
            if let Some(family) = family
                && self.component.as_ref().is_some_and(|(f, t)| f == family && *t == edit.was)
            {
                self.component = Some((family.clone(), to.to_string()));
            }
        }
        self.browser_ren = Some(target);
    }

    /// A name for a new print set that no set has: Print Set 1, 2…
    fn free_set_name(&self) -> String {
        let sets = &self.session.model.print_sets;
        (1..).map(|n| tf("Print Set {}", &[&n.to_string()])).find(|n| !sets.contains_key(n)).unwrap_or_default()
    }

    /// What the browser lists under the tab in force.
    fn browser_tree(&self) -> Vec<Node> {
        let tab = self.browser_tab;
        let wants = |t: Tab| tab == Tab::All || tab == t;
        let mut out = Vec::new();
        if wants(Tab::Views) {
            let browser = &self.session.model.browser;
            if crate::style::archicad() && tab == Tab::All && browser.mode.is_parameters() && browser.views.scheme.is_none() {
                // Use the project map only for the default grouping. A custom scheme or manual folder owns its name and order.
                for mut group in org::organize(&self.session.model, OrgTree::Views) {
                    let mut ceilings = false;
                    if let org::Node::Group(g) = &mut group {
                        match g.label.as_str() {
                            "Floor Plans" => {
                                g.label = msg!("Stories").to_string();
                                g.kids.reverse();
                            }
                            "Ceiling Plans" => ceilings = true,
                            _ => {}
                        }
                    }
                    let mut node = self.org_branch(OrgTree::Views, group);
                    if ceilings {
                        node.open = false;
                    }
                    out.push(node);
                }
            } else {
                out.push(self.views_node());
            }
        }
        if wants(Tab::Schedules) {
            out.push(self.schedules_node());
        }
        let m = &self.session.model;
        if wants(Tab::Sheets) && (tab == Tab::Sheets || !m.sheets().is_empty() || !m.browser.sheets.folders.is_empty()) {
            out.push(self.org_node(OrgTree::Sheets, t("Sheets (all)")));
        }
        if wants(Tab::Families) {
            out.push(self.families_node(tab == Tab::Families));
        }
        if wants(Tab::Legends) {
            out.push(self.legends_node());
        }
        if tab == Tab::All
            && let Some(links) = self.links_node()
        {
            out.push(links);
        }
        if tab == Tab::All
            && let Some(framing) = self.framing_node()
        {
            out.push(framing);
        }
        if tab == Tab::All
            && let Some(scans) = self.scans_node()
        {
            out.push(scans);
        }
        // Keeping to one kind, its group is all there is: what's in it, without it.
        if tab == Tab::All && crate::style::archicad() {
            return vec![Node::group(&self.session.model.name, true, out)];
        }
        if tab != Tab::All && out.len() == 1 {
            return out.pop().map(|n| n.kids).unwrap_or_default();
        }
        out
    }

    /// Every view the browser opens (plans, 3D views, sections, schedules, sheets), in its order, as Find lists them.
    pub(crate) fn openable(&self) -> Vec<(String, crate::find::Found)> {
        use crate::find::Found;
        fn walk(app: &BimApp, nodes: &[Node], out: &mut Vec<(String, Found)>) {
            for n in nodes {
                match &n.act {
                    Act::Open(sheet) => out.push((app.view_title(*sheet), Found::View(*sheet))),
                    Act::Open3D(id) => out.push((format!("{}: {}", t("3D View"), n.label), Found::View3D(*id))),
                    _ => {}
                }
                // What a sheet holds is listed as itself, not again under the sheet.
                if !n.sheet {
                    walk(app, &n.kids, out);
                }
            }
        }
        let nodes: Vec<Node> = [self.views_node(), self.schedules_node(), self.org_node(OrgTree::Sheets, "")].into_iter().collect();
        let mut out = Vec::new();
        walk(self, &nodes, &mut out);
        out
    }

    fn view_leaf(&self, name: &str, sheet: Sheet) -> Node {
        // A schedule may be dragged to a sheet; a panel schedule or a reinforcement detail is not one.
        let m = &self.session.model;
        let drag = match sheet {
            Sheet::Schedule(cat) => Some(DragPlace::Builtin(cat)),
            Sheet::Table(id) if matches!(m.elements.get(id), Some(Element::Schedule(_))) => Some(DragPlace::Schedule(id)),
            Sheet::Plan(id) | Sheet::Section(id) | Sheet::Drafting(id) => Some(DragPlace::View(id)),
            // A ceiling plan is placed once it is a view of its own; a level's is its floor plan's.
            Sheet::Ceiling(id) if m.plan_view(id).is_some_and(|v| v.ceiling) => Some(DragPlace::View(id)),
            _ => None,
        };
        Node::leaf(name, Act::Open(sheet), self.tab_sheet() == sheet).with_drag(drag)
    }

    /// Legends: the tables, legends and note blocks on sheets and views, each opening the view that holds it.
    fn legends_node(&self) -> Node {
        let m = &self.session.model;
        let mut items: Vec<(Id, String, Sheet)> = m
            .rare("table")
            .into_iter()
            .filter_map(|id| {
                let Some(Element::Table(tb)) = m.elements.get(id) else { return None };
                let host = m.elements.id(tb.view)?;
                let sheet = match m.elements.get(host) {
                    Some(Element::Sheet(_)) => Sheet::Paper(host),
                    Some(Element::Level(_) | Element::PlanView(_)) if m.plan_level(host).is_some() => Sheet::Plan(host),
                    Some(Element::Section(_) | Element::Elevation(_)) => Sheet::Section(host),
                    Some(Element::DraftingView(_)) => Sheet::Drafting(host),
                    _ => return None,
                };
                Some((id, sheet_table_label(tb), sheet))
            })
            .collect();
        items.sort_by(|a, b| a.1.cmp(&b.1));
        let leaves = items.into_iter().map(|(id, name, sheet)| Node::leaf(&name, Act::Open(sheet), false).standing_for(id)).collect();
        Node::group(t("Legends"), true, leaves)
    }

    /// Views (all): plans, ceiling plans, the 3D view, elevations, sections and callouts, as the browser is organized.
    fn views_node(&self) -> Node {
        self.org_node(OrgTree::Views, t("Views (all)"))
    }

    /// Schedules/Quantities (all): the ones every project has, the project's own, panel schedules, reinforcement details and graphical column
    /// schedules.
    fn schedules_node(&self) -> Node {
        self.org_node(OrgTree::Schedules, t("Schedules/Quantities (all)"))
    }

    /// One of the organized trees under its title: grouped by the scheme in force for it, or in its folders.
    fn org_node(&self, tree: OrgTree, title: &str) -> Node {
        let kids = org::organize(&self.session.model, tree).into_iter().map(|n| self.org_branch(tree, n)).collect();
        let mut node = Node::group(title, true, kids);
        node.tree = Some(tree);
        node
    }

    /// A group of the core's, a folder, or a row.
    fn org_branch(&self, tree: OrgTree, n: org::Node) -> Node {
        match n {
            org::Node::Group(g) => {
                let label = org::filled(if g.translate { t(&g.label) } else { &g.label }, g.of.as_deref());
                let kids = g.kids.into_iter().map(|k| self.org_branch(tree, k)).collect();
                let mut node = Node::group(&label, true, kids);
                if let Some(f) = g.folder {
                    node.folder = Some(f);
                    node.tree = Some(tree);
                    node.rename = Some(Ren::Folder(f));
                    node.open = false;
                }
                node
            }
            org::Node::Row(r) => {
                let mut node = self.row_leaf(&r);
                node.tree = Some(tree);
                node
            }
        }
    }

    /// A row of the core's: a view, a sheet or a schedule, with its icon (in the accent once it is on a sheet), its menu, what
    /// F2 renames and what a drag places or moves.
    fn row_leaf(&self, r: &org::Row) -> Node {
        use org::{Item, Opens, RowKind};
        let m = &self.session.model;
        let plan_leaf = |id: Id, sheet: Sheet, ren: Ren| {
            let mut menu = vec![
                (msg!("Duplicate"), Act::Duplicate(id, "duplicate")),
                (msg!("Duplicate with Detailing"), Act::Duplicate(id, "detailing")),
                (msg!("Duplicate as Dependent"), Act::Duplicate(id, "dependent")),
                (msg!("Advanced Duplicate…"), Act::AskDuplicate(Some(id))),
            ];
            if self.underlay_target().is_some_and(|on| on != id) {
                menu.push((msg!("Show as Underlay"), Act::Underlay(id)));
            }
            self.view_leaf(&r.name, sheet).with_menu(menu).renamed(ren)
        };
        let is_level = |id: Id| matches!(m.elements.get(id), Some(Element::Level(_)));
        let mut node = match (r.kind, r.opens) {
            (_, Opens::Plan(id)) if matches!(r.kind, RowKind::FloorPlan | RowKind::AreaPlan) => {
                plan_leaf(id, Sheet::Plan(id), if is_level(id) { Ren::Level(id) } else { Ren::View(id) })
            }
            (_, Opens::Ceiling(id)) => {
                plan_leaf(id, Sheet::Ceiling(id), if is_level(id) { Ren::CeilingLevel(id) } else { Ren::CeilingView(id) })
            }
            (_, Opens::View3D(view)) => {
                // The 3D tab is the one on screen: `active_3d` alone names the view it would show, even from a plan.
                let open = self.sheet == Sheet::View3D && self.active_3d() == view;
                let leaf = Node::leaf(&r.name, Act::Open3D(view), open);
                let drag = Some(view.map_or(DragPlace::Default3D, DragPlace::View));
                match (view, &r.item) {
                    (Some(id), Item::Builtin(_)) => leaf.renamed(Ren::View(id)).not_deletable(),
                    (None, _) => leaf.renamed(Ren::Default3D).not_deletable(),
                    (Some(id), _) => leaf.renamed(Ren::View(id)),
                }
                .with_menu(vec![
                    (msg!("Duplicate"), Act::Duplicate3D(view, "duplicate")),
                    (msg!("Duplicate with Detailing"), Act::Duplicate3D(view, "detailing")),
                    (msg!("Advanced Duplicate…"), Act::AskDuplicate(view)),
                ])
                .with_drag(drag)
            }
            (RowKind::Elevation | RowKind::Section, Opens::Section(id)) => {
                let mut menu = vec![
                    (msg!("Duplicate"), Act::Duplicate(id, "duplicate")),
                    (msg!("Duplicate with Detailing"), Act::Duplicate(id, "detailing")),
                    (msg!("Advanced Duplicate…"), Act::AskDuplicate(Some(id))),
                ];
                if self.underlay_target().is_some_and(|on| on != id) {
                    menu.push((msg!("Show as Underlay"), Act::Underlay(id)));
                }
                self.view_leaf(&r.name, Sheet::Section(id)).renamed(Ren::View(id)).with_menu(menu)
            }
            // A drafting view, or a reference callout, which opens the drafting view it refers to.
            (kind, Opens::Drafting(id)) => {
                let own = r.element.unwrap_or(id);
                let leaf = self.view_leaf(&r.name, Sheet::Drafting(id)).renamed(Ren::View(own));
                match kind {
                    RowKind::Drafting => leaf.with_menu(vec![
                        (msg!("Duplicate"), Act::Duplicate(id, "duplicate")),
                        (msg!("Advanced Duplicate…"), Act::AskDuplicate(Some(id))),
                    ]),
                    _ => leaf,
                }
            }
            (_, Opens::Plan(id)) => self.view_leaf(&r.name, Sheet::Plan(id)).renamed(Ren::View(id)),
            (_, Opens::Section(id)) => self.view_leaf(&r.name, Sheet::Section(id)).renamed(Ren::View(id)),
            (_, Opens::Builtin(cat)) => {
                let name = match r.element {
                    Some(_) => r.name.clone(),
                    None => t(SCHEDULES.iter().find(|(c, _)| *c == cat).map_or(r.name.as_str(), |(_, n)| n)).to_string(),
                };
                let menu = vec![(msg!("Duplicate"), Act::DuplicateSchedule(Sheet::Schedule(cat)))];
                self.view_leaf(&name, Sheet::Schedule(cat)).renamed(Ren::BuiltinSchedule(cat)).not_deletable().with_menu(menu)
            }
            (_, Opens::Table(id)) => {
                let node = self.view_leaf(&r.name, Sheet::Table(id)).renamed(Ren::View(id));
                // A panel schedule, a column schedule or a reinforcement detail isn't duplicated yet.
                match m.elements.get(id) {
                    Some(Element::Schedule(_)) => node.with_menu(vec![(msg!("Duplicate"), Act::DuplicateSchedule(Sheet::Table(id)))]),
                    _ => node,
                }
            }
            (_, Opens::Sheet(id)) => {
                let mut node = self.view_leaf(&r.name, Sheet::Paper(id)).renamed(Ren::Sheet(id));
                node.sheet = true;
                let views = org::placed(m, id).into_iter().filter_map(|v| self.placed_leaf(v));
                node.kids = views.chain(org::drawn_on(m, id).into_iter().filter_map(|e| self.drawn_leaf(e))).collect();
                node
            }
        };
        // A view with graphics of its own: the overrides it has of elements, for other views, and theirs for it.
        let (view, default_3d) = (node.pick().and_then(Pick::element), matches!(r.opens, Opens::View3D(None)));
        if default_3d || view.is_some_and(|v| bimcraft_core::graphics::graphics_of(m, v).is_some()) {
            if let Some(v) = view.filter(|v| self.view_has_overrides(*v)) {
                node.menu.push((crate::overrides::COPY_VIEW, Act::CopyOverrides(v)));
            }
            if self.view_overrides_from().is_some_and(|from| Some(from) != view || self.browser_picked.len() > 1) {
                node.menu.push((crate::overrides::PASTE_VIEW, Act::PasteOverrides));
            }
        }
        let icon = match r.kind {
            RowKind::FloorPlan => Some(Icon::Plan),
            RowKind::AreaPlan => Some(Icon::AreaPlan),
            RowKind::CeilingPlan => Some(Icon::Ceiling),
            RowKind::View3D => Some(Icon::View3D),
            RowKind::Elevation => Some(Icon::Elevation),
            RowKind::Section => Some(Icon::Section),
            RowKind::Callout => Some(Icon::DetailView),
            RowKind::Drafting => Some(Icon::DraftingView),
            RowKind::Schedule | RowKind::PanelSchedule => Some(Icon::Schedule),
            RowKind::RebarDetail => Some(Icon::Rebar),
            RowKind::ColumnSchedule | RowKind::GraphicSchedule => Some(Icon::Schedule),
            RowKind::Sheet => None,
        };
        node.icon = icon.map(|i| (i, org::on_sheet(m, r)));
        node.moves = Some(match &r.item {
            Item::Builtin(b) => serde_json::json!(b),
            Item::Ceiling(_) => serde_json::json!({"ceiling": r.element}),
            Item::View(g) => r.element.map_or_else(|| serde_json::json!(g), |id| serde_json::json!(id)),
        });
        node
    }

    /// A view or a schedule placed on a sheet, listed under it: a double click opens the view itself.
    fn placed_leaf(&self, id: Id) -> Option<Node> {
        let m = &self.session.model;
        let name = m.view_name(id)?.to_string();
        let (act, icon) = match m.elements.get(id)? {
            Element::Level(_) => (Act::Open(Sheet::Plan(id)), Icon::Plan),
            Element::PlanView(v) if v.ceiling => (Act::Open(Sheet::Ceiling(id)), Icon::Ceiling),
            Element::PlanView(v) if v.area_set.is_some() => (Act::Open(Sheet::Plan(id)), Icon::AreaPlan),
            Element::PlanView(_) => (Act::Open(Sheet::Plan(id)), Icon::Plan),
            Element::Section(_) => (Act::Open(Sheet::Section(id)), Icon::Section),
            Element::Elevation(_) => (Act::Open(Sheet::Section(id)), Icon::Elevation),
            Element::DetailView(_) if m.plan_level(id).is_some() => (Act::Open(Sheet::Plan(id)), Icon::DetailView),
            Element::DetailView(_) => (Act::Open(Sheet::Section(id)), Icon::DetailView),
            Element::DraftingView(_) => (Act::Open(Sheet::Drafting(id)), Icon::DraftingView),
            Element::View3D(_) => (Act::Open3D(Some(id)), Icon::View3D),
            Element::Schedule(sc) => {
                let builtin = SCHEDULES.iter().map(|(c, _)| *c).find(|c| schedule::standard_id(m, c) == Some(id) && *c == sc.of);
                (Act::Open(builtin.map_or(Sheet::Table(id), Sheet::Schedule)), Icon::Schedule)
            }
            Element::PanelSchedule(_) => (Act::Open(Sheet::Table(id)), Icon::Schedule),
            Element::RebarDetail(_) => (Act::Open(Sheet::Table(id)), Icon::Rebar),
            Element::ColumnSchedule(_) => (Act::Open(Sheet::Table(id)), Icon::Schedule),
            _ => return None,
        };
        let on = match act {
            Act::Open(sheet) => self.tab_sheet() == sheet,
            _ => false,
        };
        let mut node = Node::leaf(&name, act, on).not_deletable();
        node.icon = Some((icon, true));
        Some(node)
    }

    /// Something 2D drawn on a sheet, listed under it after its views: a click selects it, for Properties.
    fn drawn_leaf(&self, id: Id) -> Option<Node> {
        let label = sheet_element_label(&self.session.model, self.session.model.elements.get(id)?)?;
        Some(Node::leaf(&label, Act::Select(id), self.selection == [id]))
    }

    /// The framing systems a plugin made (`framing_system`), each with its members, then the members in no system. A click
    /// selects one for Properties; a system has no geometry of its own to click in a view.
    fn framing_node(&self) -> Option<Node> {
        let m = &self.session.model;
        let member = |id: Id| match m.elements.get(id) {
            Some(Element::FramingMember(mb)) => Some(format!("{} ({})", mb.key, mb.role.name())),
            _ => None,
        };
        let member_menu = |id: Id| vec![(msg!("Edit"), Act::PlaceFraming(id))];
        let system_menu = |id: Id| {
            let mut items = vec![(msg!("Edit"), Act::EditFraming(id))];
            if let Some(Element::FramingSystem(sys)) = m.elements.get(id)
                && !sys.type_name.is_empty()
            {
                items.push((msg!("Edit Type"), Act::EditType("framingsystem", sys.type_name.clone())));
            }
            // One that lays beams lays its own.
            let lays = |sys| bimcraft_core::framing::beams::settings(m, sys).is_some();
            if !matches!(m.elements.get(id), Some(Element::FramingSystem(sys)) if lays(sys)) {
                items.push((msg!("Place Members"), Act::PlaceFraming(id)));
            }
            items
        };
        let mut systems: Vec<(&str, Id, Node)> = m
            .rare("framingsystem")
            .into_iter()
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::FramingSystem(sys)) => {
                    let kids: Vec<Node> = sys
                        .members
                        .iter()
                        .filter_map(|g| m.elements.id(*g))
                        .filter_map(|mid| {
                            if let Some(Element::Beam(r)) = m.elements.get(mid) {
                                let label = format!("{} ({})", r.type_name, m.shown(mid));
                                return Some(Node::leaf(&label, Act::Select(mid), self.selection == [mid]));
                            }
                            Some(Node::leaf(&member(mid)?, Act::Select(mid), self.selection == [mid]).with_menu(member_menu(mid)))
                        })
                        .collect();
                    let label = if sys.name.trim().is_empty() { t("Framing System").to_string() } else { sys.name.clone() };
                    let mut node = Node::leaf(&label, Act::Select(id), self.selection == [id]).with_menu(system_menu(id));
                    node.open = true;
                    node.kids = kids;
                    Some((sys.name.as_str(), id, node))
                }
                _ => None,
            })
            .collect();
        systems.sort_by(|a, b| a.0.cmp(b.0).then(a.1.cmp(&b.1)));
        let mut kids: Vec<Node> = systems.into_iter().map(|(_, _, node)| node).collect();
        // A member in no system: one made by hand, or left out of a system's list.
        let free: Vec<Node> = m
            .rare("structuralframing")
            .into_iter()
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::FramingMember(mb)) if mb.system.is_none() => Some(
                    Node::leaf(&format!("{} ({})", mb.key, mb.role.name()), Act::Select(id), self.selection == [id])
                        .with_menu(member_menu(id)),
                ),
                _ => None,
            })
            .collect();
        if !free.is_empty() {
            kids.push(Node::group(t("Free Framing Members"), true, free));
        }
        (!kids.is_empty()).then(|| Node::group(t("Framing Systems"), true, kids))
    }

    /// The linked models, each with a menu to read it again or take it out; none where the project links nothing.
    fn links_node(&self) -> Option<Node> {
        let m = &self.session.model;
        let kids: Vec<Node> = m
            .rare("link")
            .into_iter()
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::Link(l)) => {
                    let label = if m.loaded.contains_key(&l.path) { l.name.clone() } else { tf("{} (not loaded)", &[&l.name]) };
                    let menu = vec![(msg!("Reload"), Act::Do("reload", serde_json::json!({"id": id})))];
                    Some(Node::leaf(&label, Act::Select(id), self.selection == [id]).with_menu(menu))
                }
                _ => None,
            })
            .collect();
        (!kids.is_empty()).then(|| {
            Node::group(t("Linked Models"), true, kids).with_menu(vec![(msg!("Reload All"), Act::Do("reload", serde_json::json!({})))])
        })
    }

    /// The project's point clouds, each a scan it holds: picking one selects where it's placed. A scan whose index can't be
    /// read says so, with a menu to find its file or read it again; none where the project holds no scans.
    fn scans_node(&self) -> Option<Node> {
        let m = &self.session.model;
        if m.clouds.is_empty() {
            return None;
        }
        // The first element placing each scan.
        let placed: Vec<(Id, String)> = m
            .rare("pointcloud")
            .into_iter()
            .filter_map(|id| match m.elements.get(id) {
                Some(Element::PointCloud(pc)) => Some((id, pc.cloud.clone())),
                _ => None,
            })
            .collect();
        // A Co-Work guest's copy never opens the host's files: its scans draw the top the project holds.
        let guest = self.guest();
        let kids: Vec<Node> = m
            .clouds
            .iter()
            .filter_map(|(name, scan)| {
                let label = match (scan.index().is_some(), scan.indexed()) {
                    (true, None) if guest => tf("{} (index on host)", &[name]),
                    (true, None) => tf("{} (index missing)", &[name]),
                    (true, Some(ix)) => format!("{name} ({})", bimcraft_core::memory::bytes(ix.source().size())),
                    (false, _) => name.clone(),
                };
                let id = placed.iter().find(|(_, c)| c == name).map(|(id, _)| *id)?;
                let leaf = Node::leaf(&label, Act::Select(id), self.selection == [id]);
                Some(if scan.index().is_some() && !guest {
                    leaf.with_menu(vec![
                        (msg!("Find Index…"), Act::FindIndex(name.clone())),
                        (msg!("Reload Index"), Act::Do("point_cloud_index", serde_json::json!({"cloud": name}))),
                        (msg!("Rebuild Index"), Act::RebuildIndex(name.clone())),
                        (msg!("Delete Index…"), Act::DeleteIndex(name.clone())),
                    ])
                } else {
                    leaf
                })
            })
            .collect();
        (!kids.is_empty()).then(|| Node::group(t("Point Clouds"), true, kids))
    }

    /// Families, each its types: one picked, the Component tool places it. Folded but on its own tab.
    /// Families: each category of the system's (walls, floors, doors, grids…) with its types, then the project's component families.
    /// Project Browser's New Type…: Type Properties over a name the project doesn't use yet, made on OK.
    fn new_type(&mut self, category: &'static str) {
        let m = &self.session.model;
        let base = crate::lang::category(category, false);
        let taken: Vec<&str> = m.type_names(category);
        let name = (1..=9999)
            .map(|n| format!("{base} {n}"))
            .find(|candidate| !taken.contains(&candidate.as_str()))
            .unwrap_or_else(|| format!("{base} 1"));
        self.type_dialog = Some(crate::properties::TypeDialog::new(m, category, name, Vec::new(), self.show_units));
    }

    /// A right click on a type has Delete Type, and on a family Delete Family; the project refuses while something uses them.
    fn families_node(&self, open: bool) -> Node {
        let m = &self.session.model;
        let delete = |params: serde_json::Value| vec![(msg!("Delete Family"), Act::Do("delete_type", params))];
        let type_menu = |params: serde_json::Value| vec![(msg!("Select All Instances"), Act::Instances(params))];
        let family_node = |name: &str, f: &bimcraft_core::family::Family| {
            let types = f
                .types
                .keys()
                .map(|ty| {
                    let on = self.tool == Tool::Component && self.component.as_ref() == Some(&(name.to_string(), ty.clone()));
                    Node::leaf(ty, Act::Place(name.to_string(), ty.clone()), on)
                        .with_menu(type_menu(serde_json::json!({"family": name, "type": ty})))
                        .renamed(Ren::Type { category: None, family: Some(name.to_string()), name: ty.clone() })
                })
                .collect();
            Node::group(name, false, types)
                .with_lead(vec![
                    (msg!("Edit Family"), Act::EditFamily(name.to_string())),
                    (msg!("Save Family As…"), Act::SaveFamilyAs(name.to_string())),
                ])
                .with_menu(delete(serde_json::json!({"family": name})))
                .renamed(Ren::Family(name.to_string()))
        };
        // Every family of the project belongs to the group of its category; a category with system types holds those too.
        let mut families_by_category: BTreeMap<&'static str, (String, Vec<Node>)> = BTreeMap::new();
        for (name, f) in m.families.iter() {
            // A Generic Annotation drawn at the model's size is a detail item, listed apart as Revit's are.
            let (key, label) = if f.is_detail_item() { ("detailitem", t("Detail Items").to_string()) } else { family_category(f.category) };
            families_by_category.entry(key).or_insert_with(|| (label, Vec::new())).1.push(family_node(name, f));
        }
        for (_, nodes) in families_by_category.values_mut() {
            nodes.sort_by_cached_key(|n| crate::lang::sort_key(&n.label));
        }
        let system = SYSTEM_FAMILIES.iter().chain(&bimcraft_core::model::RUN_CATEGORIES).filter_map(|category| {
            let names = m.type_names(category);
            let mut leaves: Vec<Node> =
                names
                    .iter()
                    .map(|ty| {
                        let on = self.types.get(category).is_some_and(|t| t == ty);
                        let act = if *category == "framing" || *category == "framingsystem" {
                            Act::EditType(category, ty.to_string())
                        } else {
                            Act::Pick(category, ty.to_string())
                        };
                        Node::leaf(ty, act, on)
                            .with_menu(type_menu(serde_json::json!({"category": category, "type": ty})))
                            .renamed(Ren::Type { category: Some(*category), family: None, name: ty.to_string() })
                    })
                    .collect();
            // A Framing Rule is made from its Framing System type's New, so this family only lists the rules there are; a
            // Framing System type is still made here, and its family shows even with none yet.
            let new_here = *category == "framingsystem";
            if new_here {
                leaves.push(Node::leaf(t("New Type"), Act::NewType(category), false));
            }
            if let Some((_, mut families)) = families_by_category.remove(category) {
                leaves.append(&mut families);
            }
            (!leaves.is_empty()).then(|| Node::group(&crate::lang::category(category, true), false, leaves))
        });
        // Panels and mullions are system families with a family's level of their own: `Generic Panel` holds `Glazed`.
        let curtain = [("curtainpanel", t("Generic Panel")), ("mullion", t("Rectangular Mullion")), ("cornermullion", t("Corner Mullion"))]
            .into_iter()
            .filter_map(|(category, family)| {
                let names = m.type_names(category);
                let leaves: Vec<Node> = names
                    .iter()
                    .map(|ty| {
                        let on = self.types.get(category).is_some_and(|t| t == ty);
                        Node::leaf(ty, Act::Pick(category, ty.to_string()), on)
                            .with_menu(vec![
                                (msg!("Edit Type"), Act::EditType(category, ty.to_string())),
                                ("New Type", Act::NewType(category)),
                            ])
                            .renamed(Ren::Type { category: Some(category), family: None, name: ty.to_string() })
                    })
                    .collect();
                (!names.is_empty())
                    .then(|| Node::group(&crate::lang::category(category, true), false, vec![Node::group(family, false, leaves)]))
            });
        let mut categories: Vec<Node> = system.collect();
        categories.extend(curtain);
        for (key, (label, nodes)) in families_by_category {
            categories.push(Node::group(&label, matches!(key, "annotation" | "detailitem" | "titleblock"), nodes));
        }
        // Alphabetical by the name shown, case aside (the families' map order would put capitals first).
        categories.sort_by_cached_key(|n| crate::lang::sort_key(&n.label));
        Node::group(t("Families"), open, categories)
    }
}

/// A family's category as the group Project Browser lists it under: the key `lang::category` names element categories by,
/// and its label (existing interface messages; annotation and profile use their own).
pub(crate) fn family_category(c: Category) -> (&'static str, String) {
    let key = match c {
        Category::Furniture => "furniture",
        Category::Casework => "casework",
        Category::Plumbing => "plumbing",
        Category::Drain => "drain",
        Category::PipeFitting => "pipefitting",
        Category::PipeAccessory => "pipeaccessory",
        Category::DuctFitting => "ductfitting",
        Category::DuctAccessory => "ductaccessory",
        Category::Hanger => "hanger",
        Category::CableTrayFitting => "cabletrayfitting",
        Category::ConduitFitting => "conduitfitting",
        Category::IrrigationSprinkler => "irrigationsprinkler",
        Category::IrrigationValve => "irrigationvalve",
        Category::Equipment => "equipment",
        Category::Outlet => "outlet",
        Category::Switch => "switch",
        Category::AirTerminal => "airterminal",
        Category::Earthing => "earthing",
        Category::InspectionBox => "inspectionbox",
        Category::Lighting => "lighting",
        Category::Generic => "generic",
        Category::DataOutlet => "dataoutlet",
        Category::VoiceOutlet => "voiceoutlet",
        Category::PatchPanel => "patchpanel",
        Category::Rack => "rack",
        Category::Planting => "planting",
        Category::Site => "site",
        Category::Column => "column",
        Category::StructuralColumn => "structuralcolumn",
        Category::Beam => "beam",
        Category::Mechanical => "mechanical",
        Category::Specialty => "specialty",
        Category::AudioVisual => "audiovisual",
        Category::FireProtection => "fireprotection",
        Category::FireAlarm => "firealarm",
        Category::Entourage => "entourage",
        Category::Door => "door",
        Category::Window => "window",
        Category::Annotation => "annotation",
        Category::TitleBlock => "titleblock",
        Category::Profile => "profile",
        Category::Truss => "truss",
        Category::Baluster => "baluster",
    };
    let label = match c {
        Category::Annotation => t("Generic Annotation").to_string(),
        Category::Profile => t("Profiles").to_string(),
        Category::Baluster => t("Balusters and Newels").to_string(),
        _ => crate::lang::category(key, true),
    };
    (key, label)
}

/// One menu renderer for leaf entries and groups.
fn browser_menu(ui: &mut Ui, entries: &[(&'static str, Act)], act: &mut Option<Act>) {
    for (label, item) in entries {
        if let Act::Instances(params) = item {
            if let Some(scope) = crate::context::instances_menu(ui, true, false) {
                *act = Some(Act::SelectInstances(params.clone(), scope));
            }
        } else if ui.button(t(label)).clicked() {
            *act = Some(item.clone());
            ui.close();
        }
    }
}

/// The accent bar that marks the row picked for renaming: 2 px down its left side, the row's own fill kept.
fn paint_selected(ui: &Ui, rect: Rect) {
    let (top, bottom) = (rect.left_top() + vec2(-3.0, 1.0), rect.left_bottom() + vec2(-1.0, -1.0));
    ui.painter().rect_filled(Rect::from_min_max(top, bottom), 0.0, pal().accent);
}

/// A field whose name the command refused: a red edge round it, where the row shows why.
fn paint_refused(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(rect.expand(1.0), 2.0, Stroke::new(1.0, pal().error), StrokeKind::Outside);
}

/// What every row's and group's menu ends with: a print set of what is picked (or of what a group holds), the Publisher, the
/// Browser Organization, and folding.
fn common_menu(ui: &mut Ui, act: &mut Option<Act>, picks: Vec<Pick>) {
    if !picks.is_empty() {
        let label = if picks.len() > 1 {
            tf("Create Print Set of {}…", &[&picks.len().to_string()])
        } else {
            t("Create Print Set…").to_string()
        };
        if ui.button(label).clicked() {
            *act = Some(Act::NewSet(picks));
            ui.close();
        }
        ui.separator();
    }
    if ui.button(t("Publisher…")).clicked() {
        *act = Some(Act::Publisher);
        ui.close();
    }
    if ui.button(t("Browser Organization…")).clicked() {
        *act = Some(Act::Organization);
        ui.close();
    }
    ui.separator();
    if ui.button(t("Expand All")).clicked() {
        *act = Some(Act::Fold(true));
        ui.close();
    }
    if ui.button(t("Collapse All")).clicked() {
        *act = Some(Act::Fold(false));
        ui.close();
    }
}

/// Center the row vertically, keeping its icon and the beginning of a long name in sight.
fn reveal_row(ui: &Ui, row: Rect) {
    ui.scroll_to_rect(row.with_max_x(row.left()), Some(Align::Center));
}

/// A row of the tree as wide as `width`: its icon in its ink, then its name, filled when picked or hovered. Its name stands in
/// the same place whatever its state, so nothing moves under the pointer (egui's selectable label pads an unhovered row one
/// stroke less than a hovered one).
fn tree_row(
    ui: &mut Ui,
    on: bool,
    icon: Option<(Icon, egui::Color32)>,
    text: egui::WidgetText,
    sense: Sense,
    width: f32,
) -> egui::Response {
    let pad = ui.spacing().button_padding.x;
    let room = if icon.is_some() { ICON + 4.0 } else { 0.0 };
    let galley = text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, TextStyle::Body);
    // As tall as egui's selectable label was, `interact_size` high, so the tree keeps its density.
    let height = ui.spacing().interact_size.y.max(galley.size().y);
    let size = vec2((pad * 2.0 + room + galley.size().x).max(width), height);
    let (rect, r) = ui.allocate_exact_size(size, sense);
    let label = galley.text().to_string();
    r.widget_info(|| WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, &label));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hovered = r.hovered() || r.highlighted();
        let fill = if on {
            ui.visuals().selection.bg_fill
        } else if hovered {
            pal().hover_fill
        } else {
            egui::Color32::TRANSPARENT
        };
        let stroke = if on { ui.visuals().selection.stroke } else { Stroke::NONE };
        p.rect(rect, 4.0, fill, stroke, StrokeKind::Inside);
        if r.has_focus() {
            p.rect_stroke(rect, 4.0, crate::style::focus_ring(), StrokeKind::Inside);
        }
        let mut x = rect.left() + pad;
        if let Some((icon, ink)) = icon {
            icons::paint(p, icon, Rect::from_center_size(egui::pos2(x + ICON / 2.0, rect.center().y), vec2(ICON, ICON)), ink);
            x += room;
        }
        let ink = if on { ui.visuals().selection.stroke.color } else { ui.visuals().text_color() };
        p.galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    r
}

/// How big a row's icon is.
const ICON: f32 = 15.0;

/// What follows the pointer while a row is dragged: its name in a small frame.
fn drag_ghost(ui: &Ui, r: &egui::Response, label: &str) {
    if !ui.ctx().is_being_dragged(r.id) {
        return;
    }
    // The hand shows only while something is carried, not over a row that could be.
    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    let Some(pointer) = ui.ctx().pointer_interact_pos() else { return };
    let galley = ui.painter().layout_no_wrap(label.to_string(), TextStyle::Body.resolve(ui.style()), pal().text);
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, r.id.with("ghost")));
    let pad = vec2(6.0, 3.0);
    let frame = Rect::from_min_size(pointer + vec2(12.0, 12.0), galley.size() + pad * 2.0);
    p.rect_filled(frame, 3.0, pal().surface);
    p.rect_stroke(frame, 3.0, Stroke::new(1.0, pal().accent), StrokeKind::Middle);
    p.galley(frame.min + pad, galley, pal().text);
}

/// A sheet's toggle: `+` while what is placed on it is folded away, `−` while it shows.
fn paint_plus(ui: &mut Ui, openness: f32, r: &egui::Response) {
    let ink = if r.hovered() { pal().text } else { pal().muted };
    let rect = Rect::from_center_size(r.rect.center(), vec2(9.0, 9.0));
    let p = ui.painter();
    p.rect_stroke(rect, 1.5, Stroke::new(1.0, ink), StrokeKind::Inside);
    let c = rect.center();
    p.line_segment([c - vec2(2.5, 0.0), c + vec2(2.5, 0.0)], Stroke::new(1.0, ink));
    if openness < 0.5 {
        p.line_segment([c - vec2(0.0, 2.5), c + vec2(0.0, 2.5)], Stroke::new(1.0, ink));
    }
}

/// A folder's toggle: a closed folder while folded, an open one while what is in it shows.
fn paint_folder(ui: &mut Ui, openness: f32, r: &egui::Response) {
    let ink = if r.hovered() { pal().text } else { pal().icon };
    let rect = Rect::from_center_size(r.rect.center(), vec2(14.0, 11.0));
    let stroke = Stroke::new(1.2, ink);
    let (l, t, rt, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let p = ui.painter();
    // The back of the folder and its tab.
    let back = vec![
        egui::pos2(l, b),
        egui::pos2(l, t),
        egui::pos2(l + 4.5, t),
        egui::pos2(l + 6.0, t + 1.8),
        egui::pos2(rt, t + 1.8),
        egui::pos2(rt, if openness < 0.5 { b } else { t + 4.0 }),
    ];
    p.add(egui::Shape::line(back, stroke));
    if openness < 0.5 {
        p.line_segment([egui::pos2(l, b), egui::pos2(rt, b)], stroke);
    } else {
        // Open: its front leans out, below the back.
        let front = vec![egui::pos2(l, b), egui::pos2(l + 2.5, t + 4.0), egui::pos2(rt + 1.5, t + 4.0), egui::pos2(rt - 1.0, b)];
        p.add(egui::Shape::closed_line(front, stroke));
    }
}

/// A short piece of a text note for its browser row: its first line, cut short.
fn note_snippet(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    if line.chars().count() <= 40 {
        line.to_string()
    } else {
        let mut out: String = line.chars().take(39).collect();
        out.push('\u{2026}');
        out
    }
}

/// A table, legend or note block's short label: its kind, and its title when it has one.
fn sheet_table_label(tb: &bimcraft_core::table::Table) -> String {
    let kind = match tb.kind {
        bimcraft_core::table::TableKind::Table => t("TextTable"),
        bimcraft_core::table::TableKind::Legend => t("Legend"),
        bimcraft_core::table::TableKind::Notes => t("Note Block"),
        bimcraft_core::table::TableKind::GraphicSchedule => t("Graphic Schedule"),
    };
    let title = tb.title.trim();
    if title.is_empty() { kind.to_string() } else { tf("{}: {}", &[kind, title]) }
}

/// A 2D element's short label: its type and its type's name (or a note's first words) where it has one.
fn sheet_element_label(m: &Model, e: &Element) -> Option<String> {
    let titled = |kind: &str, name: &str| {
        if name.trim().is_empty() { kind.to_string() } else { tf("{}: {}", &[kind, name.trim()]) }
    };
    Some(match e {
        // One that carries another's text on: the words of that one, and which note of theirs it is.
        Element::Text(n) if n.continues.is_some() => {
            let words = note_snippet(&bimcraft_core::text::flow::story(m, n).text);
            titled(tc("category", "Text Note"), &format!("{words} ({})", n.part + 1))
        }
        Element::Text(n) => titled(tc("category", "Text Note"), &note_snippet(&n.text)),
        Element::Annotation(a) => {
            let name = if a.type_name.trim().is_empty() { a.family.as_str() } else { a.type_name.as_str() };
            titled(t("Annotation"), name)
        }
        Element::Table(tb) => sheet_table_label(tb),
        Element::FilledRegion(r) => titled(t("Filled Region"), &r.type_name),
        Element::DetailLine(l) => titled(t("Detail Line"), &l.style),
        Element::RepeatingDetail(r) => titled(t("Repeating Detail"), &r.type_name),
        _ => return None,
    })
}

/// A name with what the search's words matched in it marked; underlined for the view on screen.
fn marked(ui: &Ui, label: &str, words: &[String], underline: bool) -> egui::WidgetText {
    let mut hits: Vec<(usize, usize)> = words.iter().filter_map(|w| spans(label, w)).flatten().collect();
    if hits.is_empty() {
        let text = egui::RichText::new(label);
        return if underline { text.underline().into() } else { text.into() };
    }
    hits.sort();
    let font = TextStyle::Body.resolve(ui.style());
    let line = if underline { Stroke::new(1.0, pal().accent) } else { Stroke::NONE };
    let plain = TextFormat { font_id: font.clone(), color: ui.visuals().text_color(), underline: line, ..Default::default() };
    let lit = TextFormat { background: pal().accent.gamma_multiply(0.3), ..plain.clone() };
    let mut job = LayoutJob::default();
    let mut at = 0;
    for (from, to) in hits {
        let from = from.max(at);
        if to <= from {
            continue;
        }
        job.append(&label[at..from], 0.0, plain.clone());
        job.append(&label[from..to], 0.0, lit.clone());
        at = to;
    }
    job.append(&label[at..], 0.0, plain);
    job.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_system_family_is_listed_by_a_name_not_its_key() {
        for c in SYSTEM_FAMILIES.iter().chain(&bimcraft_core::model::RUN_CATEGORIES) {
            assert_ne!(crate::lang::category(c, true), *c);
        }
    }

    #[test]
    fn a_word_matches_anywhere_case_aside_and_marks_each_place() {
        assert_eq!(spans("Level 1", "lev"), Some(vec![(0, 3)]));
        assert_eq!(spans("Level 1", "EL"), Some(vec![(3, 5)]));
        assert_eq!(spans("Levels", "e"), Some(vec![(1, 2), (3, 4)]), "every place");
        assert_eq!(spans("Level 1", "x"), None);
    }

    #[test]
    fn a_star_is_any_run_and_a_question_mark_any_one() {
        assert_eq!(spans("Level 12", "l*1"), Some(vec![(0, 7)]), "as short as it can");
        assert_eq!(spans("Level 12", "level ?2"), Some(vec![(0, 8)]));
        assert_eq!(spans("Level 2", "level ?2"), None, "? is one character, not none");
        assert_eq!(spans("Door", "*"), Some(vec![]), "matches, with nothing to mark");
        assert_eq!(spans("A101 - Plans", "a1?1"), Some(vec![(0, 4)]));
    }

    #[test]
    fn spans_are_in_bytes_whatever_the_letters() {
        let text = "Nível 1";
        let hit = spans(text, "vel").unwrap_or_default();
        assert_eq!(hit.iter().map(|(a, b)| &text[*a..*b]).collect::<Vec<_>>(), ["vel"]);
        assert_eq!(spans("ÉLÉVATION", "élé"), Some(vec![(0, 5)]));
    }

    #[test]
    fn a_group_shows_for_words_it_or_what_is_in_it_matches() {
        let tree = Node::group(
            "Ceiling Plans",
            true,
            vec![Node::leaf("Level 1", Act::Open(Sheet::View3D), false), Node::leaf("Level 2", Act::Open(Sheet::View3D), false)],
        );
        assert!(tree.shows(&words("ceiling 2")), "the group the one word, an entry the other");
        assert!(tree.shows(&words("ceil*")));
        assert!(!tree.shows(&words("floor 2")));
        assert!(tree.kids[1].shows(&words("2")) && !tree.kids[0].shows(&words("2")));
    }

    /// The name's place in a row, as painted with the pointer at `hover`.
    fn name_at(ctx: &egui::Context, hover: Option<egui::Pos2>) -> Option<egui::Pos2> {
        let mut found = None;
        for _ in 0..2 {
            let mut input =
                egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(300.0, 200.0))), ..Default::default() };
            input.events.push(egui::Event::PointerMoved(hover.unwrap_or(egui::pos2(290.0, 190.0))));
            let mut out = ctx.run_ui(input, |ui| {
                tree_row(ui, false, Some((Icon::Plan, pal().muted)), "Level 1".into(), Sense::click(), 200.0);
            });
            out.textures_delta.clear();
            found = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(text) => Some(text.pos),
                _ => None,
            });
        }
        found
    }

    /// The name stays where it is as the pointer comes over its row: egui's selectable label moved it a stroke's width.
    #[test]
    fn a_rows_name_stays_put_when_the_pointer_comes_over_it() {
        let ctx = egui::Context::default();
        let away = name_at(&ctx, None).expect("the name is painted");
        let over = name_at(&ctx, Some(egui::pos2(40.0, 15.0))).expect("the name is painted");
        assert_eq!(away, over);
    }

    /// A view's icon is in the accent once it is on a sheet, and only then.
    #[test]
    fn a_views_icon_says_whether_it_is_on_a_sheet() {
        use bimcraft_core::engine::Session;
        let mut s = Session::new();
        s.script("sheet {\"name\": \"Plans\"}\nplace {\"sheet\": \"A101\", \"view\": \"Level 1\"}").unwrap();
        let app = BimApp::new(s);
        let views = app.views_node();
        let plans = views.kids.iter().find(|n| n.label == "Floor Plans").expect("the floor plans");
        let icons: Vec<(String, Option<(Icon, bool)>)> = plans.kids.iter().map(|n| (n.label.clone(), n.icon)).collect();
        assert_eq!(icons, [("Level 1".into(), Some((Icon::Plan, true))), ("Level 2".into(), Some((Icon::Plan, false)))]);
        let ceilings = views.kids.iter().find(|n| n.label == "Ceiling Plans").expect("the ceiling plans");
        assert_eq!(ceilings.kids[0].icon, Some((Icon::Ceiling, false)), "Level 1's ceiling plan isn't on the sheet");
    }

    #[test]
    fn schedules_and_views_are_drag_sources_and_panel_schedules_are_not() {
        use bimcraft_core::engine::Session;
        let mut s = Session::new();
        s.script("schedule {\"name\": \"My Schedule\", \"category\": \"multicategory\"}").unwrap();
        let app = BimApp::new(s);
        let nodes = app.schedules_node().kids;
        let room = nodes.iter().find(|n| n.label == "Room Schedule").expect("a built-in schedule");
        assert_eq!(room.drag, Some(DragPlace::Builtin("room")));
        let own = nodes.iter().find(|n| n.label == "My Schedule").expect("the project's schedule");
        let id = schedule::named(&app.session.model, "My Schedule").expect("its id");
        assert_eq!(own.drag, Some(DragPlace::Schedule(id)));
        // A level's plan goes on a sheet as itself; a table entry that is another kind of view, a level here, doesn't.
        let level = app.session.model.levels().first().map_or(100000, |(id, _)| *id);
        assert_eq!(app.view_leaf("Level 1", Sheet::Plan(level)).drag, Some(DragPlace::View(level)));
        assert_eq!(app.view_leaf("Level 1", Sheet::Ceiling(level)).drag, None, "a level's ceiling plan isn't a view yet");
        assert_eq!(app.view_leaf("Level 1", Sheet::Table(level)).drag, None);
    }
}
