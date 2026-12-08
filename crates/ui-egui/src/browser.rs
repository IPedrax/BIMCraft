//! The Project Browser: its tabs, which keep to one kind of thing, the search over them, and the tree, as Revit's.
//!
//! The tree is built as `Node`s, then drawn through the search: each word typed (`*` any run of characters, `?` any one,
//! case aside) must match an entry's name or the name of a group it is in, so `ceiling 2` finds Level 2's ceiling plan,
//! and what matched is marked.

use bimcraft_i18n::msg;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, CollapsingHeader, Layout, Rect, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui, WidgetInfo, WidgetType, vec2};

use bimcraft_core::model::{Element, Id};
use bimcraft_core::schedule;

use crate::icons::{self, Icon};
use crate::lang::{t, tf};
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
}

/// Whether `node` or any of its descendants is labelled `label`: the path a family reveal opens.
fn holds(node: &Node, label: &str) -> bool {
    node.label == label || node.kids.iter().any(|k| holds(k, label))
}

impl Node {
    fn group(label: &str, open: bool, kids: Vec<Node>) -> Node {
        Node { label: label.to_string(), act: Act::Group, on: false, open, kids, menu: Vec::new(), drag: None, sel: None, delete: None }
    }

    fn leaf(label: &str, act: Act, on: bool) -> Node {
        let sel = BrowserSel::of(&act);
        let delete = sel.as_ref().and_then(BrowserSel::delete);
        Node { label: label.to_string(), act, on, open: false, kids: Vec::new(), menu: Vec::new(), drag: None, sel, delete }
    }

    fn with_menu(mut self, menu: Vec<(&'static str, Act)>) -> Node {
        self.menu = menu;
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
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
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
                r.widget_info(|| WidgetInfo::selected(WidgetType::Button, tab.ready(), on, &what));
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
                    ui.add(edit).widget_info(|| WidgetInfo::labeled(WidgetType::TextEdit, true, t("Search the Project Browser")));
                });
            });
        });
    }

    /// The tree: what the tab keeps to, as far as it matches the search.
    fn browser(&mut self, ui: &mut Ui) {
        let tree = self.browser_tree();
        let words = words(&self.browser_find);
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
            }
            return;
        }
        let mut act = None;
        let mut clicked_row = false;
        for node in &shown {
            self.browser_node(ui, node, &words, "", &mut act, &mut clicked_row);
        }
        // Scrolled once; a click anywhere hands the browser back to the user and the highlight goes.
        self.browser_scroll = false;
        if act.is_some() {
            self.browser_reveal = None;
        }
        self.browser_fold = None;
        let acted = act.is_some();
        match act {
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
                    self.status = crate::Status { text: t("None of these can be printed yet.").into(), error: true };
                } else {
                    self.name_set = Some(crate::printsets::NameSet { name: self.free_set_name(), views, error: None });
                }
            }
            Some(Act::Fold(open)) => self.browser_fold = Some(open),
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
        // A plain click on the palette's empty space lets the rows go; a click on a group only folds it.
        if !acted && !clicked_row && clicked_empty(ui) {
            self.browser_sel.clear();
            self.browser_picked.clear();
            self.browser_anchor = None;
        }
    }

    /// An entry, or a group and what in it shows: the words its groups matched are spent, the rest must match below.
    fn browser_node(&mut self, ui: &mut Ui, node: &Node, words: &[String], path: &str, act: &mut Option<Act>, clicked: &mut bool) {
        let left: Vec<String> = words.iter().filter(|w| spans(&node.label, w).is_none()).cloned().collect();
        let text = marked(ui, &node.label, words);
        // Its right-click menu: Delete (when the row can be deleted), its own items, a print set of what is picked (or of
        // what it holds), and folding.
        let menu = |ui: &mut Ui, act: &mut Option<Act>, picks: Vec<Pick>, delete_label: Option<&'static str>| {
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
        if node.act != Act::Group {
            let sel = node.sel.clone();
            let on = match &sel {
                Some(s) => self.browser_sel.contains(s) || (self.browser_sel.len() <= 1 && node.on),
                None => node.on,
            };
            let r = if let Some(drag) = node.drag.clone() {
                // The row senses the drag from the start: one widget with one id and one
                // accessibility node, so a press and release still opens the schedule.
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
            };
            // A drag's release can still report a click on the row. Remember that a drag is in
            // progress and ignore the click; the flag is cleared on the next frame after release.
            let row_clicked = if node.drag.is_some() {
                let dragging_key = egui::Id::new("schedule-dragging");
                let release_key = egui::Id::new("schedule-drag-release");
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
                if released {
                    ui.data_mut(|d| d.insert_temp(release_key, true));
                } else if ui.data(|d| d.get_temp::<bool>(release_key).unwrap_or(false)) {
                    ui.data_mut(|d| {
                        d.insert_temp(dragging_key, false);
                        d.insert_temp(release_key, false);
                    });
                }
                clicked
            } else {
                r.clicked()
            };
            if row_clicked {
                *clicked = true;
                // The row's own click is the focus, whatever the palette's rect measured last frame.
                self.browser_focus = true;
                let mods = ui.input(|i| i.modifiers);
                *act = Some(match sel.clone() {
                    Some(s) if mods.command || mods.shift => Act::Choose(s, mods.shift, mods.command),
                    _ => {
                        if let Some(s) = sel.clone() {
                            self.browser_sel = vec![s.clone()];
                            self.browser_anchor = Some(s);
                            self.sync_browser_picked();
                        }
                        node.act.clone()
                    }
                });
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
            return;
        }
        let path = format!("{path}/{}", node.label);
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
                self.browser_node(ui, kid, &left, &path, act, clicked);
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
            *clicked = true;
            self.browser_focus = true;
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
            if let Some(target) = sel.delete()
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
                self.status = crate::Status { text: tf("Deleted {} items", &[&count.to_string()]), error: false };
            }
            Err(e) => self.status = crate::Status { text: e, error: true },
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
            let sheets = self.sheets().into_iter().map(|(id, name)| self.view_leaf(&name, Sheet::Paper(id))).collect();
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
            .elements
            .iter()
            .filter_map(|(id, e)| {
                let Element::Table(tb) = e else { return None };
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
                Some((*id, title, sheet))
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
        // Each level's own plan, then its plan views: both are elements Delete may take away.
        let keyed: Vec<(Id, String)> = levels
            .iter()
            .flat_map(|(id, name)| {
                let views = m.plan_views(*id).into_iter().map(|(v, pv)| (v, pv.name.clone()));
                std::iter::once((*id, name.clone())).chain(views)
            })
            .collect();
        let plan_leaf = |id: Id, name: &str, sheet: Sheet| {
            let mut menu = vec![
                (msg!("Duplicate"), Act::Duplicate(id, "duplicate")),
                (msg!("Duplicate with Detailing"), Act::Duplicate(id, "detailing")),
                (msg!("Duplicate as Dependent"), Act::Duplicate(id, "dependent")),
            ];
            if self.underlay_target().is_some_and(|on| on != id) {
                menu.push((msg!("Show as Underlay"), Act::Underlay(id)));
            }
            self.view_leaf(name, sheet).with_menu(menu)
        };
        let plans = keyed.iter().map(|(id, name)| plan_leaf(*id, name, Sheet::Plan(*id))).collect();
        let ceilings = keyed.iter().map(|(id, name)| plan_leaf(*id, name, Sheet::Ceiling(*id))).collect();
        let mut kids = vec![
            Node::group(t("Floor Plans"), true, plans),
            Node::group(t("Ceiling Plans"), true, ceilings),
            Node::group(t("3D Views"), true, {
                // Every 3D view: the default `{3D}` (made when first changed; shown even before it exists), then each
                // camera view. Opening one stands the 3D tab where its camera looks from.
                let active = self.active_3d();
                let mut three: Vec<Node> = vec![
                    match m.default_3d() {
                        Some(id) => Node::leaf("{3D}", Act::Open3D(Some(id)), active == Some(id)),
                        None => Node::leaf("{3D}", Act::Open3D(None), active.is_none()),
                    }
                    .not_deletable(),
                ];
                // A rare kind, kept by the lookup: the browser is built every frame.
                three.extend(m.lookup().rare("view3d").filter_map(|id| Some((id, m.elements.get(id)?))).filter_map(|(id, e)| match e {
                    Element::View3D(v) if v.name != "{3D}" => Some(Node::leaf(&v.name, Act::Open3D(Some(id)), active == Some(id))),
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
                    let node = self.view_leaf(name, Sheet::Section(id));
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
                            self.view_leaf(&name, sheet)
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
                self.view_leaf(&name, Sheet::Schedule(cat)).not_deletable()
            })
            .collect();
        // The project's own have a right-click Delete; the seven every project has stay.
        kids.extend(self.schedules().into_iter().map(|(id, name)| self.view_leaf(name, Sheet::Table(id))));
        // The panel schedules of the distribution boards.
        let panels = self.panel_schedules();
        if !panels.is_empty() {
            let leaves = panels.into_iter().map(|(id, name)| self.view_leaf(name, Sheet::Table(id))).collect();
            kids.push(Node::group(t("Panel Schedules"), true, leaves));
        }
        // The detail drawings of reinforced members.
        let details = self.rebar_details();
        if !details.is_empty() {
            let leaves = details.into_iter().map(|(id, name)| self.view_leaf(name, Sheet::Table(id))).collect();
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
            .elements
            .iter()
            .filter_map(|(id, e)| match e {
                Element::FramingMember(mb) if mb.system.is_none() => Some(
                    Node::leaf(&format!("{} ({})", mb.key, mb.role.name()), Act::Select(*id), self.selection == [*id])
                        .with_menu(member_menu(*id)),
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
            let mut leaves: Vec<Node> = names
                .iter()
                .map(|ty| {
                    let on = self.types.get(category).is_some_and(|t| t == ty);
                    let act = if *category == "framing" || *category == "framingsystem" {
                        Act::EditType(category, ty.to_string())
                    } else {
                        Act::Pick(category, ty.to_string())
                    };
                    Node::leaf(ty, act, on).with_menu(type_menu(serde_json::json!({"category": category, "type": ty})))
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
                let leaves = names
                    .iter()
                    .map(|ty| {
                        let on = self.types.get(category).is_some_and(|t| t == ty);
                        Node::leaf(ty, Act::Pick(category, ty.to_string()), on)
                            .with_menu(vec![(msg!("Edit Type"), Act::EditType(category, ty.to_string()))])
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
                })
                .collect();
            Node::group(name, false, types).with_menu(delete(serde_json::json!({"family": name})))
        };
        let mut annotations: Vec<Node> =
            m.families.iter().filter(|(_, f)| f.is_annotation()).map(|(name, f)| family_node(name, f)).collect();
        let mut components: Vec<Node> =
            m.families.iter().filter(|(_, f)| !f.is_annotation()).map(|(name, f)| family_node(name, f)).collect();
        // Alphabetical by the name shown, case aside (the families' map order would put capitals first).
        let mut categories: Vec<Node> = system.chain(curtain).collect();
        categories.sort_by_key(|n| n.label.to_lowercase());
        annotations.sort_by_key(|n| n.label.to_lowercase());
        components.sort_by_key(|n| n.label.to_lowercase());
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

/// A name with what the search's words matched in it marked.
fn marked(ui: &Ui, label: &str, words: &[String]) -> egui::WidgetText {
    let mut hits: Vec<(usize, usize)> = words.iter().filter_map(|w| spans(label, w)).flatten().collect();
    if hits.is_empty() {
        return label.into();
    }
    hits.sort();
    let font = TextStyle::Body.resolve(ui.style());
    let plain = TextFormat { font_id: font.clone(), color: ui.visuals().text_color(), ..Default::default() };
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
