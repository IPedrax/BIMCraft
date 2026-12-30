//! Which view the window shows, and what the Project Browser lists of the model. No toolkit here: what a kind of view is, whether
//! the model still has it, how it is drawn and framed (a plan's, for now), its name, and the browser's tree in the groups egui's
//! browser has (floor plans, ceiling plans, 3D views, elevations, sections, callouts, schedules, panel schedules, reinforcement
//! details, sheets, the families' types, the linked models), kept to a tab (All, Views, Schedules, Sheets, Families) and to what a search
//! with wildcards finds, and which views are picked together. The selection belongs to the model, so opening a view never touches it
//! (`App::open_view`).

use std::collections::BTreeSet;

mod find;
pub use find::{MAX_FIND, entry_shows, remaining, spans, words};

use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use bimcraft_core::render::{self, Drawing, View};
use bimcraft_core::schedule;
use bimcraft_i18n::msg;

use crate::lang::{t, tc, tf};
use crate::status::capital;
use crate::typeprops;

/// The view on screen. A plan's key is a level or a plan view (a callout of a plan too), as `render::draw` takes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViewKind {
    /// A project with no level has nothing to show.
    #[default]
    Nothing,
    Plan(Id),
    /// The reflected ceiling plan of a level or a plan view.
    Ceiling(Id),
    /// A section, an elevation, or a callout of one.
    Section(Id),
    /// A 3D view; none is the default `{3D}`, which a project makes when it is first changed.
    View3D(Option<Id>),
    Sheet(Id),
    /// One of the schedules every project has, by its category (`schedule::VIEWS`).
    Schedule(&'static str),
    /// Another schedule of the project's, a panel schedule or a reinforcement detail.
    Table(Id),
}

impl ViewKind {
    /// The element key a press on its browser row is found by.
    pub fn key(self) -> String {
        match self {
            ViewKind::Nothing => "view-none".into(),
            ViewKind::Plan(id) => format!("plan-{id}"),
            ViewKind::Ceiling(id) => format!("ceiling-{id}"),
            ViewKind::Section(id) => format!("section-{id}"),
            ViewKind::View3D(Some(id)) => format!("view3d-{id}"),
            ViewKind::View3D(None) => "view3d".into(),
            ViewKind::Sheet(id) => format!("sheet-{id}"),
            ViewKind::Schedule(cat) => format!("schedule-{cat}"),
            ViewKind::Table(id) => format!("table-{id}"),
        }
    }

    /// Whether the plan canvas draws it (the others have a canvas of their own).
    pub fn is_plan(self) -> bool {
        matches!(self, ViewKind::Plan(_) | ViewKind::Ceiling(_))
    }
}

impl From<Id> for ViewKind {
    fn from(id: Id) -> Self {
        ViewKind::Sheet(id)
    }
}

/// What the browser keeps to: its tabs, as egui's (Legends, which has nothing yet, is left out).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    All,
    Views,
    Schedules,
    Sheets,
    Families,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::All, Tab::Views, Tab::Schedules, Tab::Sheets, Tab::Families];

    /// The English name; the window says it through `t`.
    pub fn name(self) -> &'static str {
        match self {
            Tab::All => msg!("All"),
            Tab::Views => msg!("Views"),
            Tab::Schedules => "Schedules",
            Tab::Sheets => msg!("Sheets"),
            Tab::Families => "Families",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Tab::All => "tab-all",
            Tab::Views => "tab-views",
            Tab::Schedules => "tab-schedules",
            Tab::Sheets => "tab-sheets",
            Tab::Families => "tab-families",
        }
    }
}

/// What a press on a row does besides lighting it: a view opens; a type of a family opens Type Properties; a linked model is selected.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    Open,
    Type(String, String),
    Select(Id),
}

/// A row of the browser: a view, a type or a linked model, by the name the model gives it. A sheet's row holds its views,
/// schedules and 2D elements as children.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    pub label: String,
    /// The view it opens; `Nothing` for a row that is no view.
    pub kind: ViewKind,
    /// What a test or a screen reader finds it by.
    pub key: String,
    pub pick: Pick,
    /// The rows nested under this one, for a sheet.
    pub children: Vec<Entry>,
    /// Whether the nested rows are shown; false by default.
    pub expanded: bool,
}

impl Entry {
    fn new(label: String, kind: ViewKind) -> Entry {
        Entry { label, key: kind.key(), kind, pick: Pick::Open, children: Vec::new(), expanded: false }
    }

    /// The nested rows on screen for the `words` its group's name leaves to match: an expanded sheet's, or those of one a search
    /// opens, which its own name doesn't answer whole.
    pub fn nested(&self, words: &[String]) -> impl Iterator<Item = &Entry> {
        let left = find::remaining(&self.label, words);
        let open = self.expanded || !left.is_empty();
        self.children.iter().filter(move |c| open && find::entry_shows(c, &left))
    }

    /// Whether this row or one of its children shows for `words` still to match (nothing for an empty search).
    fn shows_tree(&self, words: &[String]) -> bool {
        words.is_empty() || find::entry_shows(self, words)
    }
}

/// A group of the browser. Its label is the English message; the window says it through `t`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Group {
    pub label: &'static str,
    /// The tab that lists it, besides All, which lists every group (`All` here: that tab alone).
    pub tab: Tab,
    pub entries: Vec<Entry>,
}

/// What a right click on the browser was over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    View(ViewKind),
    Type(String, String),
    Link(Id),
    Group(&'static str),
}

/// The Families group's label: it starts folded, being the longest.
pub const FAMILIES: &str = msg!("Families");
/// The browser's groups of the framing library and the systems in the model.
pub const FRAMING_RULES: &str = "Framing Rules";
pub const FRAMING_SYSTEM_TYPES: &str = "Framing System Types";
pub const FRAMING_SYSTEMS: &str = "Framing Systems";

/// What the browser holds: the tree, which groups are folded, which sheets are expanded, the tab, the views picked together, the
/// menu open, and the name of the view shown (the status bar's).
#[derive(Default)]
pub struct Views {
    pub groups: Vec<Group>,
    pub folded: BTreeSet<&'static str>,
    /// The sheets whose rows show their contents, by `ViewKind::Sheet(id)`; none by default.
    pub expanded: BTreeSet<ViewKind>,
    seeded: bool,
    pub tab: Tab,
    /// The views picked together with Ctrl or Shift, for Create Print Set, and where a Shift run starts.
    pub picked: Vec<ViewKind>,
    anchor: Option<ViewKind>,
    /// The row under the keyboard cursor, by its `Entry::key`, and whether focus is anywhere in the browser.
    pub cursor: Option<String>,
    pub focus: bool,
    /// A right click's place in the window, and what it was over.
    pub menu: Option<(f32, f32, Target)>,
    pub title: String,
    /// Counts the changes a row's look depends on, so the browser is built again only then.
    pub rev: u64,
}

impl Views {
    /// After the model may have changed: the tree and the title made again. The views picked and the sheets expanded that the
    /// model no longer has are let go.
    pub fn rebuild(&mut self, m: &Model, shown: ViewKind) {
        let (mut groups, title) = (tree(m), title(m, shown));
        if !self.seeded {
            // The families are the longest list and start folded.
            (self.seeded, self.folded) = (true, BTreeSet::from([FAMILIES]));
        }
        let before = (self.picked.len(), self.anchor, self.cursor.clone(), self.expanded.len());
        self.picked.retain(|k| exists(m, *k));
        self.anchor = self.anchor.filter(|k| exists(m, *k));
        self.expanded.retain(|k| exists(m, *k));
        self.sync_expanded(&mut groups);
        let has_row = |key: &str| groups.iter().flat_map(|g| &g.entries).any(|e| e.key == key || e.children.iter().any(|c| c.key == key));
        self.cursor = self.cursor.as_deref().filter(|&key| has_row(key)).map(str::to_string);
        if groups != self.groups
            || title != self.title
            || before != (self.picked.len(), self.anchor, self.cursor.clone(), self.expanded.len())
        {
            self.rev += 1;
        }
        (self.groups, self.title) = (groups, title);
    }

    /// Copies the expanded state of the sheets onto the rows just built.
    fn sync_expanded(&self, groups: &mut [Group]) {
        for g in groups {
            for e in &mut g.entries {
                if matches!(e.kind, ViewKind::Sheet(_)) {
                    e.expanded = self.expanded.contains(&e.kind);
                }
            }
        }
    }

    /// Folds a group, or opens it again.
    pub fn toggle(&mut self, label: &'static str) {
        if !self.folded.remove(label) {
            self.folded.insert(label);
        }
        self.rev += 1;
    }

    /// Expands a sheet's row, or folds it again, without opening anything. Takes the sheet's `ViewKind::Sheet(id)` or its id.
    pub fn toggle_sheet(&mut self, sheet: impl Into<ViewKind>) {
        let kind = sheet.into();
        if !matches!(kind, ViewKind::Sheet(_)) {
            return;
        }
        let open = !self.expanded.remove(&kind);
        if open {
            self.expanded.insert(kind);
        }
        for g in &mut self.groups {
            for e in &mut g.entries {
                if e.kind == kind {
                    e.expanded = open;
                }
            }
        }
        self.rev += 1;
    }

    /// Whether the sheet's row is expanded.
    pub fn sheet_expanded(&self, sheet: impl Into<ViewKind>) -> bool {
        self.expanded.contains(&sheet.into())
    }

    /// Expand All, or Collapse All.
    pub fn fold_all(&mut self, folded: bool) {
        self.folded = if folded { self.groups.iter().map(|g| g.label).collect() } else { BTreeSet::new() };
        self.expanded = if folded {
            BTreeSet::new()
        } else {
            self.groups.iter().flat_map(|g| &g.entries).filter(|e| matches!(e.kind, ViewKind::Sheet(_))).map(|e| e.kind).collect()
        };
        for g in &mut self.groups {
            for e in &mut g.entries {
                if matches!(e.kind, ViewKind::Sheet(_)) {
                    e.expanded = !folded;
                }
            }
        }
        self.rev += 1;
    }

    pub fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.rev += 1;
        }
    }

    /// The groups the tab keeps to, each with the rows that show for what is typed in the search (`find`, the words of it): a word
    /// must match a row's name or its group's (the words the group's name matches are spent), as egui's browser takes them. A sheet
    /// shows when its own name or any nested row matches. A group with no row left is not listed while something is typed. Folds
    /// are not applied: they are how the list is drawn.
    pub fn rows(&self, find: &str) -> Vec<(&Group, Vec<&Entry>)> {
        let words = words(find);
        self.groups
            .iter()
            .filter(|g| self.tab == Tab::All || g.tab == self.tab)
            .filter_map(|g| {
                let name = t(g.label);
                let left = find::remaining(name, &words);
                let shown: Vec<&Entry> = g.entries.iter().filter(|e| e.shows_tree(&left)).collect();
                (words.is_empty() || !shown.is_empty()).then_some((g, shown))
            })
            .collect()
    }

    /// The rows that are really on screen now, in display order: the tab and search apply, and a folded group's rows are
    /// left out unless a search opens every group it finds something in (as the window draws them). An open sheet's nested rows
    /// come right after it.
    pub fn visible_rows(&self, find: &str) -> Vec<Entry> {
        let rows = self.rows(find);
        let flat = self.tab != Tab::All && rows.len() == 1;
        let searching = !find.trim().is_empty();
        let mut out = Vec::new();
        for (g, entries) in rows {
            if !flat && !searching && self.folded.contains(g.label) {
                continue;
            }
            let left = find::remaining(t(g.label), &words(find));
            for e in entries {
                out.push(e.clone());
                out.extend(e.nested(&left).cloned());
            }
        }
        out
    }

    /// The views as the browser lists them now, in order: what a Shift run goes over. With a sheet expanded, or while a search
    /// shows a sheet's found row, its nested rows come right after it; a collapsed sheet's children are left out.
    pub fn order(&self, find: &str) -> Vec<ViewKind> {
        let words = words(find);
        let mut out = Vec::new();
        for (g, rows) in self.rows(find) {
            let group_left = find::remaining(t(g.label), &words);
            for e in rows {
                if e.pick == Pick::Open {
                    out.push(e.kind);
                }
                out.extend(e.nested(&group_left).filter(|c| c.pick == Pick::Open).map(|c| c.kind));
            }
        }
        out
    }

    /// Marks focus as being in the browser, so keys and the highlight follow it.
    pub fn set_focus(&mut self, focus: bool) {
        if self.focus != focus {
            self.focus = focus;
            self.rev += 1;
        }
    }

    /// Puts the keyboard cursor on `key` and focuses the browser.
    pub fn set_cursor(&mut self, key: impl Into<String>) {
        let key = key.into();
        if self.cursor.as_deref() != Some(key.as_str()) || !self.focus {
            self.cursor = Some(key);
            self.focus = true;
            self.rev += 1;
        }
    }

    /// Finds the entry a click on `pick`/`kind` names, and puts the cursor on it.
    pub fn cursor_for(&mut self, pick: &Pick, kind: ViewKind) {
        let named: Vec<&Entry> = self
            .groups
            .iter()
            .flat_map(|g| &g.entries)
            .flat_map(|e| std::iter::once(e).chain(&e.children))
            .filter(|e| e.kind == kind && e.pick == *pick)
            .collect();
        // A view on a sheet has two rows: the one clicked, which the cursor is on already, stays it.
        let on = named.iter().find(|e| self.cursor.as_deref() == Some(e.key.as_str())).or(named.first());
        if let Some(key) = on.map(|e| e.key.clone()) {
            self.set_cursor(key);
        }
    }

    /// Moves the cursor to `entry` as the keyboard selects it: a view is picked alone, a type or link clears the views
    /// picked together (a plain click's selection).
    pub fn cursor_pick(&mut self, entry: &Entry) {
        self.cursor = Some(entry.key.clone());
        self.focus = true;
        match entry.pick {
            Pick::Open => {
                self.picked = vec![entry.kind];
                self.anchor = Some(entry.kind);
            }
            _ => {
                self.picked.clear();
                self.anchor = None;
            }
        }
        self.rev += 1;
    }

    /// A press on `kind` with Ctrl or Shift held picks views together as a list of the system's does: Ctrl toggles one (the view on
    /// screen counts as picked first), Shift picks the run from the last one picked, Shift with Ctrl adds the run. `order` is
    /// [`Views::order`], `shown` the view on screen.
    pub fn pick(&mut self, kind: ViewKind, shift: bool, ctrl: bool, order: &[ViewKind], shown: ViewKind) {
        let at = |k: &ViewKind| order.iter().position(|o| o == k);
        match (shift, self.anchor.as_ref().and_then(at), at(&kind)) {
            (true, Some(a), Some(b)) => {
                let run = order.get(a.min(b)..=a.max(b)).map(<[ViewKind]>::to_vec).unwrap_or_default();
                if ctrl {
                    for k in run {
                        if !self.picked.contains(&k) {
                            self.picked.push(k);
                        }
                    }
                } else {
                    self.picked = run;
                }
            }
            _ => {
                if self.picked.is_empty() && order.contains(&shown) {
                    self.picked.push(shown);
                }
                match self.picked.iter().position(|p| *p == kind) {
                    Some(i) => {
                        self.picked.remove(i);
                    }
                    None => self.picked.push(kind),
                }
                self.anchor = Some(kind);
            }
        }
        self.rev += 1;
    }

    /// A plain press on `kind`: it alone is picked.
    pub fn pick_one(&mut self, kind: ViewKind) {
        (self.picked, self.anchor) = (vec![kind], Some(kind));
        self.rev += 1;
    }
}

/// Whether the model has this view.
pub fn exists(m: &Model, kind: ViewKind) -> bool {
    match kind {
        ViewKind::Nothing => false,
        ViewKind::Plan(id) | ViewKind::Ceiling(id) => m.plan_level(id).is_some(),
        ViewKind::Section(id) => m.section_geometry(id).is_some(),
        ViewKind::View3D(None) => true,
        ViewKind::View3D(Some(id)) => matches!(m.elements.get(id), Some(Element::View3D(_))),
        ViewKind::Sheet(id) => m.sheet(id).is_some(),
        ViewKind::Schedule(cat) => schedule::VIEWS.iter().any(|(c, _)| *c == cat),
        ViewKind::Table(id) => {
            matches!(m.elements.get(id), Some(Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_)))
        }
    }
}

/// The element a view is: what Delete takes out and a print set holds. None for a view that is none yet (the default `{3D}`
/// before a project has made it, a schedule every project has until it is its own) and for a ceiling plan, which is no element of its own.
pub fn element_id(m: &Model, kind: ViewKind) -> Option<Id> {
    match kind {
        ViewKind::Plan(id) | ViewKind::Section(id) | ViewKind::Sheet(id) | ViewKind::Table(id) | ViewKind::View3D(Some(id)) => {
            exists(m, kind).then_some(id)
        }
        ViewKind::View3D(None) => m.default_3d(),
        ViewKind::Schedule(cat) => schedule::standard(m, cat).0,
        ViewKind::Ceiling(_) | ViewKind::Nothing => None,
    }
}

/// `kind` while the model still has it, else the plan of `level`, else nothing.
pub fn keep(m: &Model, kind: ViewKind, level: Option<Id>) -> ViewKind {
    if exists(m, kind) { kind } else { level.map_or(ViewKind::Nothing, ViewKind::Plan) }
}

/// The level a plan view stands on: the plan's level, a plan view's, a callout's.
pub fn level_of(m: &Model, kind: ViewKind) -> Option<Id> {
    match kind {
        ViewKind::Plan(id) | ViewKind::Ceiling(id) => m.plan_level(id),
        _ => None,
    }
}

/// The view as `view` shows it, for the views the plan canvas draws.
pub fn draw(m: &Model, kind: ViewKind, view: View) -> Option<Drawing> {
    match kind {
        ViewKind::Plan(id) => Some(render::draw_near(m, id, view)),
        ViewKind::Ceiling(id) => Some(render::draw_ceiling_near(m, id, view)),
        _ => None,
    }
}

/// Where to stand the view to fit a canvas of `width` x `height` points, for the views the plan canvas draws.
pub fn fit(m: &Model, kind: ViewKind, width: u32, height: u32) -> Option<View> {
    match kind {
        ViewKind::Plan(id) => Some(render::plan_fit(m, id, width, height, false)),
        ViewKind::Ceiling(id) => Some(render::plan_fit(m, id, width, height, true)),
        _ => None,
    }
}

/// A schedule every project has, by the name the project gave it once it is its own, else the English one in the language.
fn standard_name(m: &Model, cat: &str, english: &str) -> String {
    match schedule::standard(m, cat) {
        (Some(_), sc) => sc.name,
        (None, _) => t(english).to_string(),
    }
}

/// The view's own name: a level's, a section's, a sheet's number and name.
pub fn name(m: &Model, kind: ViewKind) -> String {
    match kind {
        ViewKind::Nothing => String::new(),
        ViewKind::Ceiling(id) if m.level(id).is_some() => m.ceiling_view_name(id).unwrap_or_default().to_string(),
        ViewKind::Plan(id) | ViewKind::Ceiling(id) | ViewKind::Section(id) | ViewKind::Table(id) | ViewKind::View3D(Some(id)) => {
            m.view_name(id).unwrap_or_default().to_string()
        }
        ViewKind::View3D(None) => "{3D}".to_string(),
        ViewKind::Sheet(id) => m.sheet(id).map(|s| format!("{} - {}", s.number, s.name)).unwrap_or_default(),
        ViewKind::Schedule(cat) => {
            let english = schedule::VIEWS.iter().find(|(c, _)| *c == cat).map_or("", |(_, n)| *n);
            standard_name(m, cat, english)
        }
    }
}

/// What the status bar and a view's tab call it: a plan by its name, every other kind by its kind and name.
pub fn title(m: &Model, kind: ViewKind) -> String {
    let what = match kind {
        ViewKind::Nothing | ViewKind::Plan(_) => return name(m, kind),
        ViewKind::Ceiling(_) => msg!("Ceiling Plan"),
        ViewKind::Section(id) => match m.elements.get(id) {
            Some(Element::Elevation(_)) => msg!("Elevation"),
            Some(Element::DetailView(_)) => msg!("Callout"),
            _ => msg!("Section"),
        },
        ViewKind::View3D(_) => msg!("3D View"),
        ViewKind::Sheet(_) => msg!("Sheet"),
        ViewKind::Table(id) => match m.elements.get(id) {
            Some(Element::PanelSchedule(_)) => msg!("Panel Schedule"),
            Some(Element::RebarDetail(_)) => msg!("Reinforcement Detail"),
            _ => msg!("Schedule"),
        },
        ViewKind::Schedule(_) => msg!("Schedule"),
    };
    format!("{}: {}", t(what), name(m, kind))
}

/// Each level's plan, then the plan views made of it, as egui's browser lists them.
fn plans(m: &Model, ceiling: bool) -> Vec<Entry> {
    let of = |key: Id| if ceiling { ViewKind::Ceiling(key) } else { ViewKind::Plan(key) };
    let mut out = Vec::new();
    for (id, level) in m.levels() {
        // The level's own plan is a view of its own once renamed.
        let own = m.primary_plan(id, ceiling);
        let name = own.and_then(|v| m.view_name(v)).unwrap_or(&level.name);
        let mut entry = Entry::new(name.to_string(), of(own.unwrap_or(id)));
        // The row of a level's floor plan keeps the key it had when levels were all the browser listed.
        if !ceiling {
            entry.key = format!("level-{id}");
        }
        out.push(entry);
        out.extend(m.plan_views(id).into_iter().map(|(view, pv)| Entry::new(pv.name.clone(), of(view))));
    }
    out
}

/// The default `{3D}`, which is there before the project has made it, then every other 3D view.
fn views_3d(m: &Model) -> Vec<Entry> {
    let mut out = vec![Entry::new("{3D}".to_string(), ViewKind::View3D(m.default_3d()))];
    for id in m.rare("view3d") {
        if let Some(Element::View3D(v)) = m.elements.get(id)
            && v.name != "{3D}"
        {
            out.push(Entry::new(v.name.clone(), ViewKind::View3D(Some(id))));
        }
    }
    out
}

/// The sections or the elevations, by name.
fn sections(m: &Model, category: &str) -> Vec<Entry> {
    let mut v: Vec<(Id, String)> = m.rare(category).into_iter().filter_map(|id| Some((id, m.section(id)?.name.clone()))).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v.into_iter().map(|(id, name)| Entry::new(name, ViewKind::Section(id))).collect()
}

/// The callouts, each named after the view it is a fragment of.
fn callouts(m: &Model) -> Vec<Entry> {
    let mut out: Vec<Entry> = m
        .rare("detail")
        .into_iter()
        .filter_map(|id| {
            let Some(Element::DetailView(v)) = m.elements.get(id) else { return None };
            let parent = m.elements.id(v.parent)?;
            let kind = if m.plan_level(id).is_some() { ViewKind::Plan(id) } else { ViewKind::Section(id) };
            Some(Entry::new(format!("{}: {}", m.view_name(parent).unwrap_or_default(), v.name), kind))
        })
        .collect();
    out.sort_by(|a, b| a.label.cmp(&b.label));
    out
}

/// The project's schedules of one category of element (`schedule`, `panelschedule`, `rebardetail`), by name. The seven every
/// project has are listed apart, so a schedule of those names is not twice in the browser.
fn tables(m: &Model, category: &str) -> Vec<Entry> {
    let mut v: Vec<(Id, String)> = m
        .rare(category)
        .into_iter()
        .filter_map(|id| Some((id, m.view_name(id)?.to_string())))
        .filter(|(id, name)| {
            let standard = matches!(m.elements.get(*id), Some(Element::Schedule(sc)) if sc.standard);
            category != "schedule" || (!standard && schedule::builtin(Some(name), None).is_none())
        })
        .collect();
    v.sort_by_key(|(_, name)| name.to_lowercase());
    v.into_iter().map(|(id, name)| Entry::new(name, ViewKind::Table(id))).collect()
}

/// The sheet `id`'s view kind: a level's plan, a ceiling plan, a section or callout, a 3D view, a schedule or another table.
fn view_kind_of(m: &Model, id: Id) -> Option<ViewKind> {
    match m.elements.get(id)? {
        Element::Level(_) => Some(ViewKind::Plan(id)),
        Element::PlanView(v) => Some(if v.ceiling { ViewKind::Ceiling(id) } else { ViewKind::Plan(id) }),
        Element::Section(_) | Element::Elevation(_) => m.section(id).map(|_| ViewKind::Section(id)),
        Element::DetailView(_) => Some(if m.plan_level(id).is_some() { ViewKind::Plan(id) } else { ViewKind::Section(id) }),
        Element::View3D(_) => Some(ViewKind::View3D(Some(id))),
        Element::Schedule(_) => Some(schedule_kind_of(m, id)),
        Element::PanelSchedule(_) | Element::RebarDetail(_) => Some(ViewKind::Table(id)),
        _ => None,
    }
}

/// The kind the schedules group lists a schedule element under: one of the seven every project has keeps its own category,
/// every other schedule, panel schedule or reinforcement detail is a table view.
fn schedule_kind_of(m: &Model, id: Id) -> ViewKind {
    for (cat, _) in schedule::VIEWS {
        if schedule::standard_id(m, cat) == Some(id) {
            return ViewKind::Schedule(cat);
        }
    }
    ViewKind::Table(id)
}

/// A short piece of a text note for its row: its first line, cut short.
fn snippet(text: &str) -> String {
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
fn table_label(tb: &bimcraft_core::table::Table) -> String {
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
fn element_label(e: &Element) -> Option<String> {
    let titled = |kind: &str, name: &str| {
        if name.trim().is_empty() { kind.to_string() } else { tf("{}: {}", &[kind, name.trim()]) }
    };
    Some(match e {
        Element::Text(n) => titled(tc("category", "Text Note"), &snippet(&n.text)),
        Element::Annotation(a) => {
            let name = if a.type_name.trim().is_empty() { a.family.as_str() } else { a.type_name.as_str() };
            titled(t("Annotation"), name)
        }
        Element::Table(tb) => table_label(tb),
        Element::FilledRegion(r) => titled(t("Filled Region"), &r.type_name),
        Element::DetailLine(l) => titled(t("Detail Line"), &l.style),
        Element::RepeatingDetail(r) => titled(t("Repeating Detail"), &r.type_name),
        _ => return None,
    })
}

/// What sits on sheet `sheet`, in order: its viewports, then what is drawn on it in 2D (`browser::drawn_on`). Keys:
/// `sheet-<id>-viewport-<viewport id>` and `sheet-<id>-elem-<element id>`.
pub fn sheet_entries(m: &Model, sheet: Id) -> Vec<Entry> {
    if m.sheet(sheet).is_none() {
        return Vec::new();
    }
    let row =
        |label: String, kind: ViewKind, key: String, pick: Pick| Entry { label, kind, key, pick, children: Vec::new(), expanded: false };
    let views = m.on_sheet(sheet).into_iter().filter_map(|id| {
        let Some(Element::Viewport(vp)) = m.elements.get(id) else { return None };
        let kind = view_kind_of(m, m.elements.id(vp.view)?).filter(|k| exists(m, *k))?;
        Some(row(name(m, kind), kind, format!("sheet-{sheet}-viewport-{id}"), Pick::Open))
    });
    let drawn = bimcraft_core::browser::drawn_on(m, sheet).into_iter().filter_map(|id| {
        let label = element_label(m.elements.get(id)?)?;
        Some(row(label, ViewKind::Nothing, format!("sheet-{sheet}-elem-{id}"), Pick::Select(id)))
    });
    views.chain(drawn).collect()
}

/// The sheets, by number, as `A101 - Name`, each with its contents as nested rows.
fn sheets(m: &Model) -> Vec<Entry> {
    let mut v: Vec<(Id, String)> =
        m.sheets().into_iter().filter_map(|id| m.sheet(id).map(|s| (id, format!("{} - {}", s.number, s.name)))).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v.into_iter().map(|(id, label)| Entry { children: sheet_entries(m, id), ..Entry::new(label, ViewKind::Sheet(id)) }).collect()
}

/// The types of the project's families (each category's), as rows `Wall: Generic - 200mm`, by category and name; a press on one opens
/// its Type Properties. The framing types and Framing System types have groups of their own.
fn types(m: &Model) -> Vec<Entry> {
    let mut rows: Vec<(String, String, String)> = typeprops::all(m)
        .into_iter()
        .filter(|(key, _)| !matches!(key.category.as_str(), "framing" | "framingsystem"))
        .map(|(key, _)| (tc("category", &capital(&key.category)).to_string(), key.name, key.category))
        .collect();
    rows.sort_by_key(|(label, name, _)| (label.to_lowercase(), name.to_lowercase()));
    rows.into_iter()
        .map(|(label, name, category)| Entry {
            label: format!("{label}: {name}"),
            kind: ViewKind::Nothing,
            key: format!("type-{category}-{}", name.replace('/', " ")),
            pick: Pick::Type(category, name),
            children: Vec::new(),
            expanded: false,
        })
        .collect()
}

/// The types of one category, in order, each a press that opens its Type Properties.
fn type_rows(m: &Model, category: &str) -> Vec<Entry> {
    typeprops::names(m, category)
        .into_iter()
        .map(|name| Entry {
            label: name.clone(),
            kind: ViewKind::Nothing,
            key: format!("type-{category}-{}", name.replace('/', " ")),
            pick: Pick::Type(category.to_string(), name),
            children: Vec::new(),
            expanded: false,
        })
        .collect()
}

/// Every framing system in the project, empty ones too: a press selects it in the model.
fn systems(m: &Model) -> Vec<Entry> {
    let mut rows: Vec<(String, Id)> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::FramingSystem(sys) => Some((sys.name.clone(), *id)),
            _ => None,
        })
        .collect();
    rows.sort_by_key(|a| a.0.to_lowercase());
    rows.into_iter()
        .map(|(label, id)| Entry {
            label,
            kind: ViewKind::Nothing,
            key: format!("framingsystem-{id}"),
            pick: Pick::Select(id),
            children: Vec::new(),
            expanded: false,
        })
        .collect()
}

/// The linked models, each with whether it is loaded; a press on one selects it.
fn links(m: &Model) -> Vec<Entry> {
    m.rare("link")
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Link(l)) => {
                let label = if m.loaded.contains_key(&l.path) { l.name.clone() } else { tf("{} (not loaded)", &[&l.name]) };
                Some(Entry {
                    label,
                    kind: ViewKind::Nothing,
                    key: format!("link-{id}"),
                    pick: Pick::Select(id),
                    children: Vec::new(),
                    expanded: false,
                })
            }
            _ => None,
        })
        .collect()
}

/// Everything the browser lists. The floor plans, ceiling plans, 3D views, schedules and families are always there; the other groups
/// only when the project has something in them.
pub fn tree(m: &Model) -> Vec<Group> {
    let mut schedules: Vec<Entry> =
        schedule::VIEWS.iter().map(|(cat, english)| Entry::new(standard_name(m, cat, english), ViewKind::Schedule(cat))).collect();
    schedules.extend(tables(m, "schedule"));
    let always = [
        (msg!("Floor Plans"), Tab::Views, plans(m, false)),
        (msg!("Ceiling Plans"), Tab::Views, plans(m, true)),
        (msg!("3D Views"), Tab::Views, views_3d(m)),
        (msg!("Elevations (Building Elevation)"), Tab::Views, sections(m, "elevation")),
        (msg!("Sections (Building Section)"), Tab::Views, sections(m, "section")),
        (msg!("Callouts"), Tab::Views, callouts(m)),
        (msg!("Schedules/Quantities (all)"), Tab::Schedules, schedules),
        (msg!("Panel Schedules"), Tab::Schedules, tables(m, "panelschedule")),
        (msg!("Reinforcement Details"), Tab::Schedules, tables(m, "rebardetail")),
        (msg!("Sheets (all)"), Tab::Sheets, sheets(m)),
        (FRAMING_RULES, Tab::Families, type_rows(m, "framing")),
        (FRAMING_SYSTEM_TYPES, Tab::Families, type_rows(m, "framingsystem")),
        (FAMILIES, Tab::Families, types(m)),
        (FRAMING_SYSTEMS, Tab::All, systems(m)),
        (msg!("Linked Models"), Tab::All, links(m)),
    ];
    let kept = ["Floor Plans", "Ceiling Plans", "3D Views", "Schedules/Quantities (all)", FAMILIES, FRAMING_SYSTEM_TYPES];
    always
        .into_iter()
        .filter(|(label, _, entries)| kept.contains(label) || !entries.is_empty())
        .map(|(label, tab, entries)| Group { label, tab, entries })
        .collect()
}

#[cfg(test)]
mod tests;
