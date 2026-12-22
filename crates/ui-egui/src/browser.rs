//! The Project Browser: its tabs, which keep to one kind of thing, the search over them, and the tree, as Revit's.
//!
//! The tree is built as `Node`s, then drawn through the search: each word typed (`*` any run of characters, `?` any one,
//! case aside) must match an entry's name or the name of a group it is in, so `ceiling 2` finds Level 2's ceiling plan,
//! and what matched is marked.

use bimcraft_i18n::msg;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{
    Align, Button, CollapsingHeader, Key, Layout, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, WidgetInfo, vec2,
};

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
            Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) => Pick::View(Sheet::Table(view)),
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
}

/// A schedule dragged out of the Project Browser onto a sheet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DragSchedule {
    /// One of the seven every project has, by its category.
    Builtin(&'static str),
    /// A schedule of the project's, by id.
    Schedule(Id),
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
    /// What dragging it to a sheet would place: schedules alone.
    drag: Option<DragSchedule>,
    /// The row a click picks; a group or a header has none.
    sel: Option<BrowserSel>,
    /// What Delete takes away; none for a group, a header or a built-in row.
    delete: Option<BrowserDelete>,
    /// What F2 renames on it: none for a group, a category or a link.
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
            drag: None,
            sel: None,
            delete: None,
            rename: None,
        }
    }

    fn leaf(label: &str, act: Act, on: bool) -> Node {
        let sel = BrowserSel::of(&act);
        let delete = sel.as_ref().and_then(BrowserSel::delete);
        Node { label: label.to_string(), act, on, open: false, kids: Vec::new(), menu: Vec::new(), drag: None, sel, delete, rename: None }
    }

    fn with_menu(mut self, menu: Vec<(&'static str, Act)>) -> Node {
        self.menu = menu;
        self
    }

    /// The row renames `ren`: F2 or its menu's Rename.
    fn renamed(mut self, ren: Ren) -> Node {
        self.rename = Some(ren);
        self
    }

    fn with_drag(mut self, drag: Option<DragSchedule>) -> Node {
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
        if matches!(self.act, Act::Open(Sheet::Paper(_))) && !self.open && left.is_empty() {
            return;
        }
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
        if matches!(self.act, Act::Open(Sheet::Paper(_))) && !self.open && left.is_empty() {
            return;
        }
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

    pub(crate) fn browser_palette(&mut self, ui: &mut Ui) {
        self.browser_rect = ui.max_rect();
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 6, bottom: 4 }).show(ui, |ui| {
            self.minimap(ui);
            self.browser_tabs(ui);
            ui.add_space(4.0);
            self.browser_search(ui);
        });
        ui.separator();
        let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]).min_scrolled_height(0.0);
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
                let text = on.then(|| ui.painter().layout_no_wrap(name.to_string(), font, pal().text));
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
                    let hint = if focused { String::new() } else { t("Search…").to_string() };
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
        let existing: std::collections::BTreeSet<Id> = self.session.model.sheets().into_iter().collect();
        self.browser_sheets_open.retain(|id| existing.contains(id));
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
            return;
        }
        let mut act = None;
        // The row clicked, and what it renames: the outer option says a row (or the empty tree) was clicked, the inner one
        // what it renames, none where it renames nothing and so F2 has nothing.
        let mut click: Option<Option<Ren>> = None;
        for node in &shown {
            self.browser_node(ui, node, &words, "", &mut act, &mut click);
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
        match act {
            Some(Act::Rename(ren)) => self.begin_browser_rename(Some(ren)),
            Some(Act::Open(sheet)) => self.open_sheet(sheet),
            Some(Act::Open3D(id)) => self.open_3d(id),
            Some(Act::Choose(sel, shift, ctrl)) => {
                let mut order = Vec::new();
                for node in &shown {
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
                            && let Some(open) = order.iter().find(|s| matches!(s, BrowserSel::View(Pick::View(sh)) if *sh == self.sheet))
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
            Some(Act::NewSet(picks)) => {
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
            Some(Act::Fold(open)) => {
                self.browser_fold = Some(open);
                self.browser_sheets_open =
                    if open { self.sheets().into_iter().map(|(id, _)| id).collect() } else { std::collections::BTreeSet::new() };
            }
            Some(Act::StartingView(pick)) => self.make_starting_view(pick),
            Some(Act::Publisher) => self.open_publisher(),
            Some(Act::Place(family, ty)) => {
                self.component = Some((family, ty));
                self.set_tool(Tool::Component);
            }
            Some(Act::Duplicate(view, mode)) => self.duplicate_view_of(view, mode),
            Some(Act::Underlay(source)) => self.show_as_underlay(source),
            Some(Act::DeleteSel) => self.browser_delete(),
            Some(Act::Do(command, params)) => {
                self.run(command, params);
            }
            Some(Act::Pick(category, name)) => {
                self.types.insert(category, name);
            }
            Some(Act::Select(id)) => self.selection = vec![id],
            Some(Act::EditFraming(id)) => {
                self.selection = vec![id];
                self.open_framing_system();
            }
            Some(Act::PlaceFraming(id)) => {
                self.selection = vec![id];
                self.open_framing_members();
            }
            Some(Act::EditType(category, name)) => {
                self.type_dialog =
                    Some(crate::properties::TypeDialog::new(&self.session.model, category, name, Vec::new(), self.show_units));
            }
            Some(Act::NewType(category)) => self.new_type(category),
            Some(Act::SelectInstances(params, scope)) => self.select_instances(params, scope),
            Some(Act::FindIndex(cloud)) => self.find_cloud_index(ui.ctx(), cloud),
            Some(Act::DeleteIndex(cloud)) => self.index_delete = Some(cloud),
            Some(Act::RebuildIndex(cloud)) => self.rebuild_cloud_index(cloud),
            _ => {}
        }
        if empty {
            self.browser_sel.clear();
            self.browser_picked.clear();
            self.browser_anchor = None;
        }
    }

    /// An entry, or a group and what in it shows: the words its groups matched are spent, the rest must match below.
    fn browser_node(
        &mut self,
        ui: &mut Ui,
        node: &Node,
        words: &[String],
        path: &str,
        act: &mut Option<Act>,
        click: &mut Option<Option<Ren>>,
    ) {
        let left: Vec<String> = words.iter().filter(|w| spans(&node.label, w).is_none()).cloned().collect();
        let sel = node.sel.clone();
        // A view opens on a double click: its row is filled by the pick alone, while the view on screen is underlined,
        // so a picked view and the open one never look alike.
        let view_row = node.pick().is_some();
        let on = match &sel {
            Some(s) if view_row => self.browser_sel.contains(s) || (self.browser_sel.is_empty() && node.on),
            Some(s) => self.browser_sel.contains(s) || (self.browser_sel.len() <= 1 && node.on),
            None => node.on,
        };
        let text = marked(ui, &node.label, words, view_row && node.on && !on);
        // Its right-click menu: Rename, Delete (when the row can be deleted), its own items, a print set of what is picked (or
        // of what it holds), and folding.
        let menu = |ui: &mut Ui, act: &mut Option<Act>, picks: Vec<Pick>, delete_label: Option<&'static str>| {
            if let Some(ren) = &node.rename {
                let mut response = ui.add(Button::new(t("Rename")).shortcut_text("F2"));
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
            if let Some(label) = delete_label {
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
            ui.separator();
            if ui.button(t("Expand All")).clicked() {
                *act = Some(Act::Fold(true));
                ui.close();
            }
            if ui.button(t("Collapse All")).clicked() {
                *act = Some(Act::Fold(false));
                ui.close();
            }
        };
        let editing = self.browser_edit.as_ref().is_some_and(|e| Some(&e.target) == node.rename.as_ref());
        // A click in the field is the row's own, not one on empty space, which would close it.
        if editing && self.browser_name_editor(ui) {
            *click = Some(node.rename.clone());
        }
        if node.act != Act::Group {
            if editing {
                return;
            }
            let sheet = match node.act {
                Act::Open(Sheet::Paper(id)) => Some(id),
                _ => None,
            };
            let open = sheet
                .is_some_and(|id| self.browser_sheets_open.contains(&id) || (!self.browser_find.trim().is_empty() && !left.is_empty()));
            let mut toggle = false;
            let r = if sheet.is_some() {
                let mut widget = None;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let size = vec2(ui.spacing().indent, ui.spacing().interact_size.y);
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    if resp.clicked() {
                        toggle = true;
                    }
                    resp.widget_info(|| WidgetInfo::labeled(Role::DisclosureTriangle, true, if open { "\u{25be}" } else { "\u{25b8}" }));
                    ui.ctx().accesskit_node_builder(resp.id, |node| node.set_expanded(open));
                    if ui.is_rect_visible(rect) {
                        let (mut icon_rect, _) = ui.spacing().icon_rectangles(rect);
                        icon_rect.set_center(egui::pos2(rect.left() + ui.spacing().indent / 2.0, rect.center().y));
                        let icon = resp.clone().with_new_rect(icon_rect);
                        egui::collapsing_header::paint_default_icon(ui, if open { 1.0 } else { 0.0 }, &icon);
                    }
                    widget = Some(leaf_widget(ui, node, on, text));
                });
                let Some(r) = widget else { return };
                r
            } else {
                leaf_widget(ui, node, on, text)
            };
            if sheet.is_some() {
                ui.ctx().accesskit_node_builder(r.id, |node| node.set_expanded(open));
            }
            // A drag's release can still report a click on the row. Remember that a drag is in
            // progress and ignore the click; the flag is cleared on the next frame after release.
            let (row_clicked, row_double) = if node.drag.is_some() {
                let dragging_key = egui::Id::unique("schedule-dragging");
                let release_key = egui::Id::unique("schedule-drag-release");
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
            r.context_menu(|ui| menu(ui, act, picks, delete));
            if let Some(id) = sheet {
                if toggle {
                    if !self.browser_sheets_open.remove(&id) {
                        self.browser_sheets_open.insert(id);
                    }
                    ui.ctx().request_repaint();
                    return;
                }
                if open {
                    let child_path = format!("{path}/{}", node.label);
                    ui.indent(("browser-sheet", id), |ui| {
                        for kid in node.kids.iter().filter(|k| k.shows(&left)) {
                            self.browser_node(ui, kid, &left, &child_path, act, click);
                        }
                    });
                }
            }
            return;
        }
        let path = format!("{path}/{}", node.label);
        if editing {
            // The family's name is edited in its row; what it holds stays under it, open as it was.
            let left_open = !words.is_empty() || self.browser_fold.unwrap_or(node.open);
            if left_open {
                ui.indent(("browser-edit", &path), |ui| {
                    for kid in node.kids.iter().filter(|k| k.shows(&left)) {
                        self.browser_node(ui, kid, &left, &path, act, click);
                    }
                });
            }
            return;
        }
        let reveal = self.browser_reveal.as_deref() == Some(node.label.as_str());
        // A family reveal opens the groups above it, not the family's own types.
        let on_path = self.browser_reveal.as_deref().is_some_and(|label| node.label != label && holds(node, label));
        let mut header = CollapsingHeader::new(text).id_salt(("browser", &path)).default_open(node.open);
        if on_path || !words.is_empty() {
            header = header.open(Some(true));
        } else if let Some(open) = self.browser_fold {
            header = header.open(Some(open));
        }
        let shown = header.show(ui, |ui| {
            for kid in node.kids.iter().filter(|k| k.shows(&left)) {
                self.browser_node(ui, kid, &left, &path, act, click);
            }
        });
        if reveal {
            if self.browser_scroll {
                shown.header_response.scroll_to_me(Some(egui::Align::Center));
            }
            ui.painter().rect_filled(shown.header_response.rect, 4.0, pal().accent.gamma_multiply(0.12));
            ui.painter().rect_stroke(shown.header_response.rect, 4.0, Stroke::new(1.5, pal().accent), egui::StrokeKind::Inside);
        }
        if shown.header_response.clicked() {
            *click = Some(node.rename.clone());
            self.browser_focus = true;
        }
        if node.rename.is_some() && self.browser_ren == node.rename {
            paint_selected(ui, shown.header_response.rect);
        }
        let mut picks = Vec::new();
        node.picks(words, &mut picks);
        shown.header_response.context_menu(|ui| menu(ui, act, picks, None));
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
            Pick::View(Sheet::View3D) => self.sheet == Sheet::View3D,
            Pick::View(sheet) => self.sheet == sheet,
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
        let gone = match self.sheet {
            Sheet::Plan(id) | Sheet::Ceiling(id) => m.level(id).is_none() && m.elements.get(id).is_none(),
            Sheet::Section(id) | Sheet::Table(id) => m.elements.get(id).is_none(),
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
                        | Element::View3D(_)
                        | Element::Schedule(_)
                        | Element::PanelSchedule(_)
                        | Element::RebarDetail(_)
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
        match self.exec("rename", &params) {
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
            out.push(self.views_node());
        }
        if wants(Tab::Schedules) {
            out.push(self.schedules_node());
        }
        if wants(Tab::Sheets) && (tab == Tab::Sheets || !self.sheets().is_empty()) {
            let sheets = self
                .sheets()
                .into_iter()
                .map(|(id, name)| {
                    let mut node = self.view_leaf(&name, Sheet::Paper(id)).renamed(Ren::Sheet(id));
                    node.kids = self.sheet_kids(id);
                    node.open = self.browser_sheets_open.contains(&id);
                    node
                })
                .collect();
            out.push(Node::group(t("Sheets (all)"), true, sheets));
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
                walk(app, &n.kids, out);
            }
        }
        let sheets = self.sheets().into_iter().map(|(id, name)| self.view_leaf(&name, Sheet::Paper(id)));
        let nodes: Vec<Node> = [self.views_node(), self.schedules_node()].into_iter().chain(sheets).collect();
        let mut out = Vec::new();
        walk(self, &nodes, &mut out);
        out
    }

    fn view_leaf(&self, name: &str, sheet: Sheet) -> Node {
        // A schedule may be dragged to a sheet; a panel schedule or a reinforcement detail is not one.
        let drag = match sheet {
            Sheet::Schedule(cat) => Some(DragSchedule::Builtin(cat)),
            Sheet::Table(id) if matches!(self.session.model.elements.get(id), Some(Element::Schedule(_))) => {
                Some(DragSchedule::Schedule(id))
            }
            _ => None,
        };
        Node::leaf(name, Act::Open(sheet), self.sheet == sheet).with_drag(drag)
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
                    _ => return None,
                };
                let kind = match tb.kind {
                    bimcraft_core::table::TableKind::Table => t("TextTable"),
                    bimcraft_core::table::TableKind::Legend => t("Legend"),
                    bimcraft_core::table::TableKind::Notes => t("Note Block"),
                };
                let title = if tb.title.trim().is_empty() { kind.to_string() } else { format!("{kind}: {}", tb.title) };
                Some((id, title, sheet))
            })
            .collect();
        items.sort_by(|a, b| a.1.cmp(&b.1));
        let leaves = items.into_iter().map(|(id, name, sheet)| Node::leaf(&name, Act::Open(sheet), false).standing_for(id)).collect();
        Node::group(t("Legends"), true, leaves)
    }

    /// Views (all): plans, ceiling plans, the 3D view, elevations and sections.
    fn views_node(&self) -> Node {
        let m = &self.session.model;
        let levels: Vec<(Id, String)> = m.levels().iter().map(|(id, l)| (*id, l.name.clone())).collect();
        // Sections and elevations, by name.
        let views = |category: &str| {
            let mut v: Vec<(Id, String)> = m.rare(category).into_iter().filter_map(|id| Some((id, m.section(id)?.name.clone()))).collect();
            v.sort_by(|a, b| a.1.cmp(&b.1));
            v
        };
        let plan_leaf = |id: Id, name: &str, sheet: Sheet, ren: Ren| {
            let mut menu = vec![
                (msg!("Duplicate"), Act::Duplicate(id, "duplicate")),
                (msg!("Duplicate with Detailing"), Act::Duplicate(id, "detailing")),
                (msg!("Duplicate as Dependent"), Act::Duplicate(id, "dependent")),
            ];
            if self.underlay_target().is_some_and(|on| on != id) {
                menu.push((msg!("Show as Underlay"), Act::Underlay(id)));
            }
            self.view_leaf(name, sheet).with_menu(menu).renamed(ren)
        };
        // Each level's own plan, which is its own primary `PlanView` once renamed, then its plan views.
        let own_or_duplicates = |ceiling: bool| {
            levels.iter().flat_map(move |(level, level_name)| {
                let primary = m.primary_plan(*level, ceiling);
                let own_id = primary.unwrap_or(*level);
                let own_name = if ceiling && primary.is_none() {
                    m.ceiling_view_name(*level).unwrap_or(level_name).to_string()
                } else {
                    m.view_name(own_id).unwrap_or(level_name).to_string()
                };
                let (sheet, ren) = match (primary, ceiling) {
                    (Some(v), false) => (Sheet::Plan(v), Ren::View(v)),
                    (Some(v), true) => (Sheet::Ceiling(v), Ren::CeilingView(v)),
                    (None, false) => (Sheet::Plan(own_id), Ren::Level(own_id)),
                    (None, true) => (Sheet::Ceiling(own_id), Ren::CeilingLevel(own_id)),
                };
                let own = plan_leaf(own_id, &own_name, sheet, ren);
                let copies = m.plan_views(*level).into_iter().map(move |(v, pv)| {
                    let (sheet, ren) = if ceiling { (Sheet::Ceiling(v), Ren::CeilingView(v)) } else { (Sheet::Plan(v), Ren::View(v)) };
                    plan_leaf(v, &pv.name, sheet, ren)
                });
                std::iter::once(own).chain(copies)
            })
        };
        let plans: Vec<Node> = own_or_duplicates(false).collect();
        let ceilings: Vec<Node> = own_or_duplicates(true).collect();
        let mut kids = vec![
            Node::group(t("Floor Plans"), true, plans),
            Node::group(t("Ceiling Plans"), true, ceilings),
            Node::group(t("3D Views"), true, {
                // Every 3D view: the default `{3D}` (made when first changed; shown even before it exists), then each
                // camera view. Opening one stands the 3D tab where its camera looks from.
                // The 3D tab is the one on screen: `active_3d` alone names the view it would show, even from a plan.
                let open = self.sheet == Sheet::View3D;
                let active = self.active_3d();
                let mut three: Vec<Node> = vec![
                    match m.default_3d() {
                        Some(id) => Node::leaf("{3D}", Act::Open3D(Some(id)), open && active == Some(id)).renamed(Ren::View(id)),
                        None => Node::leaf("{3D}", Act::Open3D(None), open && active.is_none()).renamed(Ren::Default3D),
                    }
                    .not_deletable(),
                ];
                // A rare kind, kept by the lookup: the browser is built every frame.
                three.extend(m.lookup().rare("view3d").filter_map(|id| Some((id, m.elements.get(id)?))).filter_map(|(id, e)| match e {
                    Element::View3D(v) if v.name != "{3D}" => {
                        Some(Node::leaf(&v.name, Act::Open3D(Some(id)), open && active == Some(id)).renamed(Ren::View(id)))
                    }
                    _ => None,
                }));
                three
            }),
        ];
        for (group, category) in [(msg!("Elevations (Building Elevation)"), "elevation"), (msg!("Sections (Building Section)"), "section")]
        {
            let views = views(category);
            if !views.is_empty() {
                let leaf = |id: Id, name: &str| {
                    let node = self.view_leaf(name, Sheet::Section(id)).renamed(Ren::View(id));
                    let mut menu = Vec::new();
                    if category == "section" || category == "elevation" {
                        menu.push((msg!("Duplicate"), Act::Duplicate(id, "duplicate")));
                    }
                    if self.underlay_target().is_some_and(|on| on != id) {
                        menu.push((msg!("Show as Underlay"), Act::Underlay(id)));
                    }
                    node.with_menu(menu)
                };
                kids.push(Node::group(t(group), true, views.iter().map(|(id, name)| leaf(*id, name)).collect()));
            }
        }
        // Detail views, each under the view they are a fragment of, as Revit's callouts are.
        let mut by_parent: std::collections::BTreeMap<Id, Vec<(Id, String)>> = std::collections::BTreeMap::new();
        for id in m.rare("detail") {
            let Some(Element::DetailView(v)) = m.elements.get(id) else { continue };
            if let Some(parent) = m.elements.id(v.parent) {
                by_parent.entry(parent).or_default().push((id, v.name.clone()));
            }
        }
        if !by_parent.is_empty() {
            let mut parents: Vec<(String, Vec<Node>)> = by_parent
                .into_iter()
                .map(|(parent, mut details)| {
                    details.sort_by(|a, b| a.1.cmp(&b.1));
                    let leaves = details
                        .into_iter()
                        .map(|(id, name)| {
                            let sheet = if m.plan_level(id).is_some() { Sheet::Plan(id) } else { Sheet::Section(id) };
                            self.view_leaf(&name, sheet).renamed(Ren::View(id))
                        })
                        .collect();
                    (m.view_name(parent).unwrap_or_default().to_string(), leaves)
                })
                .collect();
            parents.sort_by(|a, b| a.0.cmp(&b.0));
            kids.push(Node::group(
                t("Callouts"),
                true,
                parents.into_iter().map(|(parent, leaves)| Node::group(&parent, true, leaves)).collect(),
            ));
        }
        Node::group(t("Views (all)"), true, kids)
    }

    /// Schedules/Quantities (all): the seven every project has, then the project's own.
    fn schedules_node(&self) -> Node {
        let m = &self.session.model;
        let mut kids: Vec<Node> = SCHEDULES
            .iter()
            .map(|(cat, name)| {
                let name = match schedule::standard(m, cat) {
                    (Some(_), sc) => sc.name,
                    (None, _) => t(name).to_string(),
                };
                self.view_leaf(&name, Sheet::Schedule(cat)).renamed(Ren::BuiltinSchedule(cat)).not_deletable()
            })
            .collect();
        // The project's own have a right-click Delete; the seven every project has stay.
        kids.extend(self.schedules().into_iter().map(|(id, name)| self.view_leaf(name, Sheet::Table(id)).renamed(Ren::View(id))));
        // The panel schedules of the distribution boards.
        let panels = self.panel_schedules();
        if !panels.is_empty() {
            let leaves = panels.into_iter().map(|(id, name)| self.view_leaf(name, Sheet::Table(id)).renamed(Ren::View(id))).collect();
            kids.push(Node::group(t("Panel Schedules"), true, leaves));
        }
        // The detail drawings of reinforced members.
        let details = self.rebar_details();
        if !details.is_empty() {
            let leaves = details.into_iter().map(|(id, name)| self.view_leaf(name, Sheet::Table(id)).renamed(Ren::View(id))).collect();
            kids.push(Node::group(t("Reinforcement Details"), true, leaves));
        }
        Node::group(t("Schedules/Quantities (all)"), true, kids)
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
            items.push((msg!("Place Members"), Act::PlaceFraming(id)));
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

    /// The sheets, by number, as "A101 - Name".
    fn sheets(&self) -> Vec<(Id, String)> {
        let m = &self.session.model;
        let mut sheets: Vec<(Id, String)> =
            m.rare("sheet").into_iter().filter_map(|id| m.sheet(id).map(|s| (id, format!("{} - {}", s.number, s.name)))).collect();
        sheets.sort_by(|a, b| a.1.cmp(&b.1));
        sheets
    }

    /// What sits on sheet `sheet`, as browser rows: its viewports (in the order they are placed, by id), then schedules and
    /// tables, then the other 2D elements.
    fn sheet_kids(&self, sheet: Id) -> Vec<Node> {
        let m = &self.session.model;
        if m.sheet(sheet).is_none() {
            return Vec::new();
        }
        let guid = m.guid(sheet);
        let mut on = m.on_sheet(sheet);
        on.sort_unstable();
        let mut viewports: Vec<Id> = Vec::new();
        let mut scheduled: Vec<Id> = Vec::new();
        let mut drawing: Vec<Id> = Vec::new();
        for id in on {
            match m.elements.get(id) {
                Some(Element::Viewport(vp)) if vp.sheet == guid => {
                    if let Some(view) = m.elements.id(vp.view) {
                        viewports.push(view);
                    }
                }
                Some(Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::Table(_)) => scheduled.push(id),
                Some(
                    Element::Text(_)
                    | Element::Annotation(_)
                    | Element::FilledRegion(_)
                    | Element::DetailLine(_)
                    | Element::RepeatingDetail(_),
                ) => drawing.push(id),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for view in viewports {
            if let Some(node) = self.sheet_view_node(view) {
                out.push(node);
            }
        }
        for id in scheduled {
            match m.elements.get(id) {
                Some(Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_)) => {
                    if let Some(node) = self.sheet_view_node(id) {
                        out.push(node);
                    }
                }
                Some(Element::Table(tb)) => {
                    let label = sheet_table_label(tb);
                    out.push(Node::leaf(&label, Act::Select(id), self.selection.contains(&id)));
                }
                _ => {}
            }
        }
        for id in drawing {
            if let Some(e) = m.elements.get(id)
                && let Some(label) = sheet_element_label(e)
            {
                out.push(Node::leaf(&label, Act::Select(id), self.selection.contains(&id)));
            }
        }
        out
    }

    /// The browser row of a view placed on a sheet: the view's own row, opening the view its group opens.
    fn sheet_view_node(&self, view: Id) -> Option<Node> {
        let m = &self.session.model;
        let (sheet, ren, builtin) = match m.elements.get(view)? {
            Element::Level(_) => {
                let own = m.primary_plan(view, false);
                let sheet = Sheet::Plan(own.unwrap_or(view));
                let ren = own.map_or(Ren::Level(view), Ren::View);
                (sheet, ren, false)
            }
            Element::PlanView(v) if v.ceiling => (Sheet::Ceiling(view), Ren::CeilingView(view), false),
            Element::PlanView(_) => (Sheet::Plan(view), Ren::View(view), false),
            Element::Section(_) | Element::Elevation(_) => (Sheet::Section(view), Ren::View(view), false),
            Element::DetailView(_) => {
                let sheet = if m.plan_level(view).is_some() { Sheet::Plan(view) } else { Sheet::Section(view) };
                (sheet, Ren::View(view), false)
            }
            Element::View3D(_) => {
                let active = self.sheet == Sheet::View3D && self.active_3d() == Some(view);
                let label = m.view_name(view).unwrap_or("{3D}").to_string();
                let mut node = Node::leaf(&label, Act::Open3D(Some(view)), active).renamed(Ren::View(view));
                if m.default_3d() == Some(view) {
                    node = node.not_deletable();
                }
                return Some(node);
            }
            Element::Schedule(_) => {
                let mut cat = None;
                for (c, _) in schedule::VIEWS {
                    if schedule::standard_id(m, c) == Some(view) {
                        cat = Some(c);
                        break;
                    }
                }
                if let Some(cat) = cat {
                    (Sheet::Schedule(cat), Ren::BuiltinSchedule(cat), true)
                } else {
                    (Sheet::Table(view), Ren::View(view), false)
                }
            }
            Element::PanelSchedule(_) | Element::RebarDetail(_) => (Sheet::Table(view), Ren::View(view), false),
            _ => return None,
        };
        let name = self.view_name(sheet);
        let mut node = self.view_leaf(&name, sheet).renamed(ren);
        if builtin {
            node = node.not_deletable();
        }
        Some(node)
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
            (!names.is_empty() || new_here).then(|| Node::group(&crate::lang::category(category, true), false, leaves))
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
            Node::group(name, false, types).with_menu(delete(serde_json::json!({"family": name}))).renamed(Ren::Family(name.to_string()))
        };
        let mut annotations: Vec<Node> =
            m.families.iter().filter(|(_, f)| f.is_annotation()).map(|(name, f)| family_node(name, f)).collect();
        let mut components: Vec<Node> =
            m.families.iter().filter(|(_, f)| !f.is_annotation()).map(|(name, f)| family_node(name, f)).collect();
        // Alphabetical by the name shown, case aside (the families' map order would put capitals first).
        let mut categories: Vec<Node> = system.chain(curtain).collect();
        categories.sort_by_cached_key(|n| crate::lang::sort_key(&n.label));
        annotations.sort_by_cached_key(|n| crate::lang::sort_key(&n.label));
        components.sort_by_cached_key(|n| crate::lang::sort_key(&n.label));
        let annotations = (!annotations.is_empty()).then(|| Node::group(t("Generic Annotation"), true, annotations));
        Node::group(t("Families"), open, categories.into_iter().chain(annotations).chain(components).collect())
    }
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

/// A name with what the search's words matched in it marked; underlined for the view on screen.
/// A row widget of a leaf: a selectable label, or a schedule's draggable one.
fn leaf_widget(ui: &mut Ui, node: &Node, on: bool, text: egui::WidgetText) -> egui::Response {
    if let Some(drag) = node.drag.clone() {
        // The row senses the drag from the start: one widget with one id and one
        // accessibility node, so a press and release still picks the schedule.
        let r = ui.add(egui::Button::selectable(on, text).sense(Sense::click_and_drag())).on_hover_cursor(egui::CursorIcon::Grab);
        r.dnd_set_drag_payload(drag);
        if ui.ctx().is_being_dragged(r.id)
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            let galley = ui.painter().layout_no_wrap(node.label.clone(), TextStyle::Body.resolve(ui.style()), pal().text);
            let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, r.id.with("ghost")));
            let pad = vec2(6.0, 3.0);
            let frame = Rect::from_min_size(pointer + vec2(12.0, 12.0), galley.size() + pad * 2.0);
            p.rect_filled(frame, 3.0, pal().surface);
            p.rect_stroke(frame, 3.0, Stroke::new(1.0, pal().accent), StrokeKind::Middle);
            p.galley(frame.min + pad, galley, pal().text);
        }
        r
    } else {
        ui.selectable_label(on, text)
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
    };
    let title = tb.title.trim();
    if title.is_empty() { kind.to_string() } else { tf("{}: {}", &[kind, title]) }
}

/// A 2D element's short label: its type and its type's name (or a note's first words) where it has one.
fn sheet_element_label(e: &Element) -> Option<String> {
    let titled = |kind: &str, name: &str| {
        if name.trim().is_empty() { kind.to_string() } else { tf("{}: {}", &[kind, name.trim()]) }
    };
    Some(match e {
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

    #[test]
    fn only_schedules_of_the_model_are_drag_sources() {
        use bimcraft_core::engine::Session;
        let mut s = Session::new();
        s.script("schedule {\"name\": \"My Schedule\", \"category\": \"multicategory\"}").unwrap();
        let app = BimApp::new(s);
        let nodes = app.schedules_node().kids;
        let room = nodes.iter().find(|n| n.label == "Room Schedule").expect("a built-in schedule");
        assert_eq!(room.drag, Some(DragSchedule::Builtin("room")));
        let own = nodes.iter().find(|n| n.label == "My Schedule").expect("the project's schedule");
        let id = schedule::named(&app.session.model, "My Schedule").expect("its id");
        assert_eq!(own.drag, Some(DragSchedule::Schedule(id)));
        // A table entry that is another kind of view, a level here, is not dragged onto a sheet.
        let level = app.session.model.levels().first().map_or(100000, |(id, _)| *id);
        assert_eq!(app.view_leaf("Level 1", Sheet::Plan(level)).drag, None);
        assert_eq!(app.view_leaf("Level 1", Sheet::Table(level)).drag, None);
    }
}
