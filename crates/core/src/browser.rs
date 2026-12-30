//! The Project Browser's organization: how its views, sheets and schedules are grouped, as Revit's Browser Organization
//! and Archicad's View Map folders.
//!
//! The project is organized one of two ways ([`Mode`]), the same for its three trees ([`Tree`]): by parameters, each tree
//! grouped by the [`Scheme`] in force for it (the default groups views and schedules by their type, as the browser always
//! has, and leaves sheets as one list), or by hand, in [`Folder`]s nested as deep as wanted. Turned to folders, the grouping
//! in force becomes the folders; turned back, the folders go and each tree is grouped by its default again. A row a folder
//! doesn't hold is at the top of its tree, so a new view lands there.
//!
//! A scheme is a library entry ([`crate::library::Kind::BrowserScheme`]); a folder is a part, with an id and a GUID of its
//! own ([`crate::library::HasPart`]). A folder holds its rows as [`Item`]s, by GUID: a view deleted leaves its folder
//! ([`Model::prune_browser`]). What a front end draws is [`organize`]: the rows of a tree ([`rows`]) in their groups or
//! folders.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use bimcraft_i18n::ui_msg;
use serde::{Deserialize, Serialize};

use crate::ids::{Guid, Id};
use crate::model::{Element, Model};

pub(crate) mod run;

/// The longest name of a folder or a scheme, in characters.
pub const MAX_NAME: usize = 128;
/// The most folders a project holds, in its three trees together.
pub const MAX_FOLDERS: usize = 5000;
/// How deep folders nest.
pub const MAX_DEPTH: usize = 16;
/// The most rows the folders hold, together.
pub const MAX_ITEMS: usize = 200_000;
/// The most schemes a project holds.
pub const MAX_SCHEMES: usize = 200;
/// The most levels of grouping a scheme has.
pub const MAX_LEVELS: usize = 6;
/// The most leading characters a level of grouping takes of a value.
pub const MAX_CHARS: u8 = 64;

/// One of the browser's trees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tree {
    #[default]
    Views,
    Sheets,
    Schedules,
}

impl Tree {
    pub const ALL: [Tree; 3] = [Tree::Views, Tree::Sheets, Tree::Schedules];

    /// Its name in a command's parameters and replies.
    pub fn key(self) -> &'static str {
        match self {
            Tree::Views => "views",
            Tree::Sheets => "sheets",
            Tree::Schedules => "schedules",
        }
    }

    pub fn parse(s: &str) -> Option<Tree> {
        Tree::ALL.into_iter().find(|t| t.key() == s)
    }

    /// The fields its schemes may group by.
    pub fn fields(self) -> &'static [Field] {
        match self {
            Tree::Views => {
                &[Field::Type, Field::Level, Field::Scale, Field::Detail, Field::Template, Field::Phase, Field::Sheet, Field::Name]
            }
            Tree::Sheets => &[Field::Number, Field::Name, Field::Size, Field::TitleBlock],
            Tree::Schedules => &[Field::Type, Field::Category, Field::Sheet, Field::Name],
        }
    }
}

/// How the browser is organized: by parameters, or by hand in folders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Parameters,
    Folders,
}

impl Mode {
    pub fn is_parameters(&self) -> bool {
        *self == Mode::Parameters
    }
}

/// What a level of grouping groups by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// A view's type (Floor Plans, Sections…; a callout under the view it is of), a schedule's (Panel Schedules…).
    Type,
    /// A plan's level.
    Level,
    /// A view's scale, 1 : n.
    Scale,
    /// A view's detail level.
    Detail,
    /// A view's template.
    Template,
    /// The phase a view shows.
    Phase,
    /// The sheet a view or a schedule is placed on.
    Sheet,
    /// A schedule's category.
    Category,
    /// A sheet's number.
    Number,
    /// The row's name.
    Name,
    /// A sheet's paper size.
    Size,
    /// A sheet's title block.
    TitleBlock,
    /// A sheet's value of a field the sheet list has (Approved By, a project parameter for sheets), by the field's name.
    Field(String),
}

impl Field {
    /// What it is called, in English.
    pub fn label(&self) -> String {
        match self {
            Field::Type => ui_msg!("Type").into(),
            Field::Level => ui_msg!("Associated Level").into(),
            Field::Scale => ui_msg!("View Scale").into(),
            Field::Detail => ui_msg!("Detail Level").into(),
            Field::Template => ui_msg!("View Template").into(),
            Field::Phase => ui_msg!("Phase").into(),
            Field::Sheet => ui_msg!("Sheet").into(),
            Field::Category => ui_msg!("Category").into(),
            Field::Number => ui_msg!("Sheet Number").into(),
            Field::Name => ui_msg!("Name").into(),
            Field::Size => ui_msg!("Sheet Size").into(),
            Field::TitleBlock => ui_msg!("Title Block").into(),
            Field::Field(name) => name.clone(),
        }
    }
}

/// A level of a scheme's grouping: a field, by its whole value or its first `chars` characters (0, the whole).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupBy {
    pub by: Field,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub chars: u8,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// A named way to group one tree: Revit's browser organization of views, sheets or schedules.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scheme {
    pub tree: Tree,
    /// Its levels of grouping, outermost first; none, one list.
    pub by: Vec<GroupBy>,
}

impl Scheme {
    /// What is wrong with scheme `name`, if anything.
    pub fn check(&self, name: &str) -> Result<(), String> {
        check_name(name, "a scheme")?;
        if self.by.len() > MAX_LEVELS {
            return Err(format!("scheme `{name}` groups by {} fields; a scheme groups by up to {MAX_LEVELS}", self.by.len()));
        }
        for g in &self.by {
            let fits = match &g.by {
                Field::Field(f) => self.tree == Tree::Sheets && !f.trim().is_empty() && f.chars().count() <= MAX_NAME,
                f => self.tree.fields().contains(f),
            };
            if !fits {
                return Err(format!("scheme `{name}` of {} can't group by `{}`", self.tree.key(), g.by.label()));
            }
            if g.chars > MAX_CHARS {
                return Err(format!("scheme `{name}` takes up to {MAX_CHARS} leading characters, not {}", g.chars));
            }
        }
        Ok(())
    }
}

/// What a row of a tree is, as a folder holds it: a view, a sheet or a schedule by its GUID (a level's for its own plan); a
/// ceiling plan by its level's or plan view's GUID; the default `{3D}` and the schedules every project has, before they are
/// elements, by name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    View(Guid),
    Ceiling(Guid),
    /// `{3D}`, or a schedule's category (`room`, `door`…).
    Builtin(String),
}

/// A folder of the browser, organized by hand: its name, the folders in it and the rows it holds, as Archicad's View Map.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Folder {
    /// Its id and GUID, as an element's: given when it's made, kept while it stays where it is.
    #[serde(skip_serializing_if = "crate::ids::unset")]
    pub id: Id,
    #[serde(skip_serializing_if = "Guid::is_nil")]
    pub guid: Guid,
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item>,
}

impl crate::library::HasPart for Folder {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl Folder {
    pub fn new(name: &str) -> Folder {
        Folder { name: name.to_string(), ..Folder::default() }
    }

    /// It and every folder in it, outermost first.
    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Folder>) {
        out.push(self);
        for f in &self.folders {
            f.walk(out);
        }
    }

    fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Folder)) {
        f(self);
        for k in &mut self.folders {
            k.walk_mut(f);
        }
    }

    fn depth(&self) -> usize {
        1 + self.folders.iter().map(Folder::depth).max().unwrap_or(0)
    }
}

/// One tree's organization: the scheme in force when organized by parameters, its folders when by hand.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Branch {
    /// The scheme in force, by name; none, the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheme: Option<String>,
    /// Its folders, outermost, when organized by hand.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<Folder>,
}

impl Branch {
    fn is_default(&self) -> bool {
        self.scheme.is_none() && self.folders.is_empty()
    }
}

/// The project's browser organization.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Organization {
    #[serde(skip_serializing_if = "Mode::is_parameters")]
    pub mode: Mode,
    #[serde(skip_serializing_if = "Branch::is_default")]
    pub views: Branch,
    #[serde(skip_serializing_if = "Branch::is_default")]
    pub sheets: Branch,
    #[serde(skip_serializing_if = "Branch::is_default")]
    pub schedules: Branch,
}

impl Organization {
    pub fn is_default(&self) -> bool {
        *self == Organization::default()
    }

    pub fn branch(&self, tree: Tree) -> &Branch {
        match tree {
            Tree::Views => &self.views,
            Tree::Sheets => &self.sheets,
            Tree::Schedules => &self.schedules,
        }
    }

    pub fn branch_mut(&mut self, tree: Tree) -> &mut Branch {
        match tree {
            Tree::Views => &mut self.views,
            Tree::Sheets => &mut self.sheets,
            Tree::Schedules => &mut self.schedules,
        }
    }

    /// Every folder of `tree`, outermost first, each before what is in it: the order its parts are listed in.
    pub fn folders(&self, tree: Tree) -> Vec<&Folder> {
        let mut out = Vec::new();
        for f in &self.branch(tree).folders {
            f.walk(&mut out);
        }
        out
    }

    /// Each folder, in the order [`Organization::folders`] lists them, tree by tree, to change.
    pub fn folders_mut(&mut self, f: &mut dyn FnMut(&mut Folder)) {
        for tree in Tree::ALL {
            for k in &mut self.branch_mut(tree).folders {
                k.walk_mut(f);
            }
        }
    }

    /// The tree and the place of the folder `key` names: its id or its GUID.
    pub fn find(&self, key: Guid) -> Option<(Tree, Vec<usize>)> {
        if key.is_nil() {
            return None;
        }
        fn find_in(list: &[Folder], key: Guid, path: &mut Vec<usize>) -> bool {
            for (i, f) in list.iter().enumerate() {
                path.push(i);
                if (!f.guid.is_nil() && f.guid == key) || key.pending() == Some(f.id) || find_in(&f.folders, key, path) {
                    return true;
                }
                path.pop();
            }
            false
        }
        Tree::ALL.into_iter().find_map(|tree| {
            let mut path = Vec::new();
            find_in(&self.branch(tree).folders, key, &mut path).then_some((tree, path))
        })
    }

    /// The folder of `tree` named by `path`, the names of the folders down to it.
    pub fn find_path(&self, tree: Tree, path: &[&str]) -> Option<Vec<usize>> {
        let mut list = &self.branch(tree).folders;
        let mut out = Vec::new();
        for name in path {
            let i = list.iter().position(|f| f.name == *name)?;
            out.push(i);
            list = &list[i].folders;
        }
        (!out.is_empty()).then_some(out)
    }

    /// The folder at `path` in `tree`.
    pub fn at(&self, tree: Tree, path: &[usize]) -> Option<&Folder> {
        let (first, rest) = path.split_first()?;
        let mut f = self.branch(tree).folders.get(*first)?;
        for i in rest {
            f = f.folders.get(*i)?;
        }
        Some(f)
    }

    /// The list of folders `path` is in (the tree's own for an empty path's), to change.
    pub fn list_mut(&mut self, tree: Tree, path: &[usize]) -> Option<&mut Vec<Folder>> {
        let mut list = &mut self.branch_mut(tree).folders;
        for i in path {
            list = &mut list.get_mut(*i)?.folders;
        }
        Some(list)
    }

    /// The folder at `path` in `tree`, to change.
    pub fn at_mut(&mut self, tree: Tree, path: &[usize]) -> Option<&mut Folder> {
        let (last, parent) = path.split_last()?;
        self.list_mut(tree, parent)?.get_mut(*last)
    }

    /// Takes `item` out of whichever folder holds it, and any other name of the same row (`aliases`).
    pub fn take_out(&mut self, tree: Tree, items: &[Item]) {
        for f in &mut self.branch_mut(tree).folders {
            f.walk_mut(&mut |f| f.items.retain(|i| !items.contains(i)));
        }
    }

    /// What is wrong with it, if anything, in `m`.
    pub fn check(&self, m: &Model) -> Result<(), String> {
        let mut count = 0;
        let mut items = 0;
        for tree in Tree::ALL {
            let b = self.branch(tree);
            if let Some(s) = &b.scheme {
                match m.browser_schemes.get(s) {
                    None => return Err(format!("the {} are organized by scheme `{s}`, which the project doesn't have", tree.key())),
                    Some(scheme) if scheme.tree != tree => {
                        return Err(format!("scheme `{s}` organizes {}, not {}", scheme.tree.key(), tree.key()));
                    }
                    Some(_) => {}
                }
            }
            if self.mode == Mode::Parameters && !b.folders.is_empty() {
                return Err(format!("the {} have folders while the browser is organized by parameters", tree.key()));
            }
            if b.folders.iter().map(Folder::depth).max().unwrap_or(0) > MAX_DEPTH {
                return Err(format!("the {}' folders nest deeper than {MAX_DEPTH}", tree.key()));
            }
            check_siblings(&b.folders)?;
            let mut seen = BTreeSet::new();
            for f in self.folders(tree) {
                count += 1;
                check_name(&f.name, "a folder")?;
                if f.name.contains('/') {
                    return Err(format!("folder `{}`: a folder's name has no `/`", f.name));
                }
                check_siblings(&f.folders)?;
                for i in &f.items {
                    items += 1;
                    if !seen.insert(i) {
                        return Err(format!("the {}' folders hold {} twice", tree.key(), item_text(i)));
                    }
                    if let Item::Builtin(b) = i
                        && b != DEFAULT_3D
                        && !crate::schedule::VIEWS.iter().any(|(c, _)| c == b)
                    {
                        return Err(format!("`{b}` is neither {{3D}} nor a schedule every project has"));
                    }
                }
            }
        }
        if count > MAX_FOLDERS {
            return Err(format!("the browser has {count} folders; it holds up to {MAX_FOLDERS}"));
        }
        if items > MAX_ITEMS {
            return Err(format!("the browser's folders hold {items} rows; they hold up to {MAX_ITEMS}"));
        }
        Ok(())
    }
}

/// The default 3D view's name, which names it before it is an element.
pub const DEFAULT_3D: &str = "{3D}";

fn check_name(name: &str, what: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.trim() != name || name.chars().count() > MAX_NAME {
        return Err(format!("{what}'s name is 1 to {MAX_NAME} characters, with no space at either end, not `{name}`"));
    }
    Ok(())
}

fn check_siblings(list: &[Folder]) -> Result<(), String> {
    let mut names = BTreeSet::new();
    for f in list {
        if !names.insert(f.name.as_str()) {
            return Err(format!("two folders side by side are named `{}`", f.name));
        }
    }
    Ok(())
}

fn item_text(i: &Item) -> String {
    match i {
        Item::View(g) => g.to_string(),
        Item::Ceiling(g) => format!("the ceiling plan {g}"),
        Item::Builtin(b) => b.clone(),
    }
}

/// What a row is, for its icon and its type's group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    FloorPlan,
    /// A plan of an area set, on a level.
    AreaPlan,
    CeilingPlan,
    View3D,
    Elevation,
    Section,
    /// A callout, of the view `parent` is.
    Callout,
    /// A drafting view: a drawing of the project's own.
    Drafting,
    Schedule,
    PanelSchedule,
    RebarDetail,
    /// A graphical column schedule.
    ColumnSchedule,
    /// A Graphic Schedule: door or window types with their elevations.
    GraphicSchedule,
    Sheet,
}

/// What a row opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// A level's floor plan (the level, or its own plan view once it is one) or a plan view.
    Plan(Id),
    Ceiling(Id),
    /// A section, an elevation, or a callout of one.
    Section(Id),
    /// A drafting view, or the one a reference callout refers to.
    Drafting(Id),
    /// A 3D view; none, the default `{3D}` before it is an element.
    View3D(Option<Id>),
    /// One of the schedules every project has, before it is the project's own, by category.
    Builtin(&'static str),
    /// A schedule, a panel schedule, a reinforcement detail or a graphical column schedule.
    Table(Id),
    Sheet(Id),
}

/// A row of a tree: what a folder holds it as, the other names a folder may hold it by, what it opens, its kind and its name.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub item: Item,
    /// The names a folder may hold it by besides `item`: a level's own plan by its plan view's GUID once it is one, `{3D}`
    /// and a schedule every project has by the element's once they are.
    pub aliases: Vec<Item>,
    pub opens: Opens,
    pub kind: RowKind,
    pub name: String,
    /// The element whose values it groups by (a level for its plan before it is a view of its own); none for a built-in row.
    pub element: Option<Id>,
    /// A callout's parent view.
    pub parent: Option<Id>,
}

impl Row {
    /// Whether a folder holding `item` holds it.
    pub fn is(&self, item: &Item) -> bool {
        self.item == *item || self.aliases.contains(item)
    }
}

/// The rows of `tree`, in the order the browser has always listed them: plans level by level, `{3D}` first, sections and
/// elevations by name, sheets by number, the schedules every project has before the project's own.
pub fn rows(m: &Model, tree: Tree) -> Vec<Row> {
    match tree {
        Tree::Views => view_rows(m),
        Tree::Sheets => {
            let mut out: Vec<Row> = m
                .sheets()
                .into_iter()
                .filter_map(|id| {
                    let s = m.sheet(id)?;
                    Some(Row {
                        item: Item::View(m.guid(id)),
                        aliases: Vec::new(),
                        opens: Opens::Sheet(id),
                        kind: RowKind::Sheet,
                        name: format!("{} - {}", s.number, s.name),
                        element: Some(id),
                        parent: None,
                    })
                })
                .collect();
            out.sort_by(|a, b| a.name.cmp(&b.name));
            out
        }
        Tree::Schedules => schedule_rows(m),
    }
}

fn view_rows(m: &Model) -> Vec<Row> {
    let mut out = Vec::new();
    let row = |item, aliases, opens, kind, name: &str, element: Id| Row {
        item,
        aliases,
        opens,
        kind,
        name: name.to_string(),
        element: Some(element),
        parent: None,
    };
    let levels = m.levels();
    for ceiling in [false, true] {
        for (level, l) in &levels {
            let lg = m.guid(*level);
            let primary = m.primary_plan(*level, ceiling);
            let own = primary.unwrap_or(*level);
            let name = if ceiling && primary.is_none() {
                m.ceiling_view_name(*level).unwrap_or(&l.name).to_string()
            } else {
                m.view_name(own).unwrap_or(&l.name).to_string()
            };
            let (item, alias, opens, kind) = if ceiling {
                (Item::Ceiling(lg), primary.map(|p| Item::Ceiling(m.guid(p))), Opens::Ceiling(own), RowKind::CeilingPlan)
            } else {
                (Item::View(lg), primary.map(|p| Item::View(m.guid(p))), Opens::Plan(own), RowKind::FloorPlan)
            };
            out.push(row(item, alias.into_iter().collect(), opens, kind, &name, own));
            for (v, pv) in m.plan_views(*level) {
                let area = pv.area_set.is_some();
                // An area plan has no ceiling plan.
                if ceiling && area {
                    continue;
                }
                let g = m.guid(v);
                let (item, opens, kind) = if ceiling {
                    (Item::Ceiling(g), Opens::Ceiling(v), RowKind::CeilingPlan)
                } else {
                    (Item::View(g), Opens::Plan(v), if area { RowKind::AreaPlan } else { RowKind::FloorPlan })
                };
                out.push(row(item, Vec::new(), opens, kind, &pv.name, v));
            }
        }
    }
    // `{3D}`, shown before it is an element, then each camera view.
    let default = m.default_3d();
    out.push(Row {
        item: Item::Builtin(DEFAULT_3D.into()),
        aliases: default.map(|id| Item::View(m.guid(id))).into_iter().collect(),
        opens: Opens::View3D(default),
        kind: RowKind::View3D,
        name: DEFAULT_3D.into(),
        element: default,
        parent: None,
    });
    for id in m.lookup().rare("view3d") {
        if let Some(Element::View3D(v)) = m.elements.get(id)
            && v.name != DEFAULT_3D
        {
            out.push(row(Item::View(m.guid(id)), Vec::new(), Opens::View3D(Some(id)), RowKind::View3D, &v.name, id));
        }
    }
    for (category, kind) in [("elevation", RowKind::Elevation), ("section", RowKind::Section)] {
        let mut v: Vec<(Id, String)> = m.rare(category).into_iter().filter_map(|id| Some((id, m.section(id)?.name.clone()))).collect();
        v.sort_by(|a, b| a.1.cmp(&b.1));
        out.extend(v.into_iter().map(|(id, name)| row(Item::View(m.guid(id)), Vec::new(), Opens::Section(id), kind, &name, id)));
    }
    // Callouts, each of the view it is a fragment of.
    let mut details: Vec<(String, String, Id, Id)> = m
        .rare("detail")
        .into_iter()
        .filter_map(|id| {
            let Some(Element::DetailView(v)) = m.elements.get(id) else { return None };
            let parent = m.elements.id(v.parent)?;
            // A reference callout is named by the drafting view it opens.
            let name = m.view_name(id).unwrap_or(&v.name).to_string();
            Some((m.view_name(parent).unwrap_or_default().to_string(), name, id, parent))
        })
        .collect();
    details.sort();
    for (_, name, id, parent) in details {
        let target = match m.elements.get(id) {
            Some(Element::DetailView(v)) => v.target.and_then(|t| m.elements.id(t)),
            _ => None,
        };
        let opens = match target {
            Some(t) => Opens::Drafting(t),
            None if m.plan_level(id).is_some() => Opens::Plan(id),
            None => Opens::Section(id),
        };
        out.push(Row { parent: Some(parent), ..row(Item::View(m.guid(id)), Vec::new(), opens, RowKind::Callout, &name, id) });
    }
    let mut drawings: Vec<(String, Id)> = m
        .rare("drafting")
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::DraftingView(v)) => Some((v.name.clone(), id)),
            _ => None,
        })
        .collect();
    drawings.sort();
    out.extend(
        drawings.into_iter().map(|(name, id)| row(Item::View(m.guid(id)), Vec::new(), Opens::Drafting(id), RowKind::Drafting, &name, id)),
    );
    out
}

fn schedule_rows(m: &Model) -> Vec<Row> {
    let mut out = Vec::new();
    for (cat, _) in crate::schedule::VIEWS {
        let (id, sc) = crate::schedule::standard(m, cat);
        out.push(Row {
            item: Item::Builtin(cat.to_string()),
            aliases: id.map(|id| Item::View(m.guid(id))).into_iter().collect(),
            opens: Opens::Builtin(cat),
            kind: RowKind::Schedule,
            name: sc.name,
            element: id,
            parent: None,
        });
    }
    let mut own: Vec<(String, Id, RowKind)> = Vec::new();
    let lookup = m.lookup();
    for id in lookup.rare("schedule") {
        if let Some(Element::Schedule(sc)) = m.elements.get(id)
            && sc.is_graphic()
        {
            own.push((sc.name.clone(), id, RowKind::GraphicSchedule));
        } else if let Some(Element::Schedule(sc)) = m.elements.get(id)
            && !sc.standard
            && crate::schedule::builtin(Some(&sc.name), None).is_none()
        {
            own.push((sc.name.clone(), id, RowKind::Schedule));
        }
    }
    for id in lookup.rare("panelschedule") {
        if let Some(Element::PanelSchedule(ps)) = m.elements.get(id) {
            own.push((ps.name.clone(), id, RowKind::PanelSchedule));
        }
    }
    for id in lookup.rare("rebardetail") {
        if let Some(Element::RebarDetail(rd)) = m.elements.get(id) {
            own.push((rd.name.clone(), id, RowKind::RebarDetail));
        }
    }
    for id in lookup.rare("columnschedule") {
        if let Some(Element::ColumnSchedule(cs)) = m.elements.get(id) {
            own.push((cs.name.clone(), id, RowKind::ColumnSchedule));
        }
    }
    let rank = |k: RowKind| match k {
        RowKind::Schedule => 0,
        RowKind::PanelSchedule => 1,
        RowKind::RebarDetail => 2,
        RowKind::GraphicSchedule => 4,
        _ => 3,
    };
    own.sort_by(|a, b| rank(a.2).cmp(&rank(b.2)).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    out.extend(own.into_iter().map(|(name, id, kind)| Row {
        item: Item::View(m.guid(id)),
        aliases: Vec::new(),
        opens: Opens::Table(id),
        kind,
        name,
        element: Some(id),
        parent: None,
    }));
    out
}

/// The tree a row of an element is in, if it is one.
pub fn tree_of(m: &Model, id: Id) -> Option<Tree> {
    match m.elements.get(id)? {
        // A reference section is a mark, with no row.
        Element::Section(v) if v.target.is_some() => None,
        Element::Sheet(_) => Some(Tree::Sheets),
        Element::Schedule(_) | Element::PanelSchedule(_) | Element::RebarDetail(_) | Element::ColumnSchedule(_) => Some(Tree::Schedules),
        Element::Level(_)
        | Element::PlanView(_)
        | Element::Section(_)
        | Element::Elevation(_)
        | Element::View3D(_)
        | Element::DetailView(_)
        | Element::DraftingView(_) => Some(Tree::Views),
        _ => None,
    }
}

/// A group a row is in: its label, whether it is a word to translate (a type's group) or a value (a level's name), and
/// what it is ordered by, before its label.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupKey {
    pub label: String,
    pub translate: bool,
    /// What stands in the word's `{}`, a value: the area set of `Area Plans ({})`.
    pub of: Option<String>,
    pub rank: f64,
}

impl GroupKey {
    /// Its label in English, with what stands in it.
    fn text(&self) -> String {
        filled(&self.label, self.of.as_deref())
    }
}

/// `label` with `of` in its `{}`, if it has one.
pub fn filled(label: &str, of: Option<&str>) -> String {
    of.map_or_else(|| label.to_string(), |of| label.replacen("{}", of, 1))
}

/// The sheet view `id` is placed on, as `A101 - Name`.
pub fn sheet_of(m: &Model, id: Id) -> Option<Id> {
    let g = m.guid(id);
    m.lookup().referrers(&g).find_map(|r| match m.elements.get(r) {
        Some(Element::Viewport(vp)) if vp.view == g => m.elements.id(vp.sheet),
        _ => None,
    })
}

/// Whether a row's view or schedule is placed on a sheet.
pub fn on_sheet(m: &Model, row: &Row) -> bool {
    let Some(id) = row.element else { return false };
    // A viewport of a level's plan, or of a plan view, is of its floor plan unless the view is a ceiling plan.
    let ceiling = m.plan_view(id).is_some_and(|v| v.ceiling);
    let plan = matches!(row.kind, RowKind::FloorPlan | RowKind::CeilingPlan);
    (!plan || (row.kind == RowKind::CeilingPlan) == ceiling) && sheet_of(m, id).is_some()
}

/// The views and schedules placed on sheet `sheet`, by id, in the order of their viewports.
pub fn placed(m: &Model, sheet: Id) -> Vec<Id> {
    m.on_sheet(sheet)
        .into_iter()
        .filter_map(|id| match m.elements.get(id) {
            Some(Element::Viewport(vp)) => m.elements.id(vp.view),
            _ => None,
        })
        .collect()
}

/// What is drawn in 2D on sheet `sheet` itself, which its views stand beside: its tables, legends and note blocks, then its
/// notes, symbols, filled regions, detail lines and repeating details, each by id. Its title block isn't one of them.
pub fn drawn_on(m: &Model, sheet: Id) -> Vec<Id> {
    let mut on = m.on_sheet(sheet);
    on.sort_unstable();
    let kind = |id: &Id| match m.elements.get(*id) {
        Some(Element::Table(_)) => Some(0),
        // The sheet type's title block is the sheet's own.
        Some(Element::Annotation(a)) if m.families.get(&a.family).is_some_and(|f| f.is_title_block()) => None,
        Some(
            Element::Text(_) | Element::Annotation(_) | Element::FilledRegion(_) | Element::DetailLine(_) | Element::RepeatingDetail(_),
        ) => Some(1),
        _ => None,
    };
    let mut out: Vec<(i32, Id)> = on.iter().filter_map(|id| Some((kind(id)?, *id))).collect();
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, id)| id).collect()
}

/// The groups `row` is in by `by`: none where it has no value there (it stays a level up); a callout's type is two, Callouts
/// and the view it is of.
fn keys(m: &Model, row: &Row, by: &GroupBy) -> Vec<GroupKey> {
    let word = |label: &str, rank: f64| GroupKey { label: label.to_string(), translate: true, of: None, rank };
    let value = |label: String, rank: f64| GroupKey { label, translate: false, of: None, rank };
    let graphics = row.element.and_then(|id| crate::graphics::graphics_of(m, id));
    let mut out = match &by.by {
        Field::Type => match row.kind {
            RowKind::FloorPlan => vec![word(ui_msg!("Floor Plans"), 0.0)],
            RowKind::CeilingPlan => vec![word(ui_msg!("Ceiling Plans"), 1.0)],
            // By the area set they measure.
            RowKind::AreaPlan => {
                let set = row.element.and_then(|id| m.plan_view(id)).and_then(|v| v.area_set.clone()).unwrap_or_default();
                vec![GroupKey { of: Some(set), ..word(ui_msg!("Area Plans ({})"), 1.5) }]
            }
            RowKind::View3D => vec![word(ui_msg!("3D Views"), 2.0)],
            RowKind::Elevation => vec![word(ui_msg!("Elevations (Building Elevation)"), 3.0)],
            RowKind::Section => vec![word(ui_msg!("Sections (Building Section)"), 4.0)],
            RowKind::Callout => {
                let parent = row.parent.and_then(|p| m.view_name(p)).unwrap_or_default().to_string();
                vec![word(ui_msg!("Callouts"), 5.0), value(parent, 0.0)]
            }
            RowKind::Drafting => vec![word(ui_msg!("Drafting Views"), 6.0)],
            RowKind::PanelSchedule => vec![word(ui_msg!("Panel Schedules"), 1.0)],
            RowKind::RebarDetail => vec![word(ui_msg!("Reinforcement Details"), 2.0)],
            RowKind::ColumnSchedule => vec![word(ui_msg!("Graphical Column Schedules"), 3.0)],
            RowKind::GraphicSchedule => vec![word(ui_msg!("Graphic Schedules"), 4.0)],
            RowKind::Schedule | RowKind::Sheet => Vec::new(),
        },
        Field::Level => {
            let levels = m.levels();
            row.element
                .and_then(|id| m.plan_level(id))
                .and_then(|l| levels.iter().position(|(id, _)| *id == l).map(|i| (i, levels[i].1.name.clone())))
                .map(|(i, name)| vec![value(name, i as f64)])
                .unwrap_or_default()
        }
        Field::Scale => match (row.kind, row.element) {
            (RowKind::Schedule | RowKind::PanelSchedule | RowKind::Sheet, _) | (_, None) => Vec::new(),
            (_, Some(id)) => {
                let n = crate::graphics::scale_of(m, id);
                vec![value(m.units.scale(n), n)]
            }
        },
        Field::Detail => graphics
            .map(|g| {
                let d = g.resolved(m).detail;
                vec![word(d.name(), crate::graphics::Detail::ALL.iter().position(|x| *x == d).unwrap_or(0) as f64)]
            })
            .unwrap_or_default(),
        Field::Template => graphics.and_then(|g| g.template.clone()).map(|t| vec![value(t, 0.0)]).unwrap_or_default(),
        Field::Phase => match graphics {
            Some(g) => {
                let phase = g.phase.clone().or_else(|| m.phases.last().cloned());
                phase.map(|p| vec![value(p.clone(), m.phases.iter().position(|x| *x == p).unwrap_or(0) as f64)]).unwrap_or_default()
            }
            None => Vec::new(),
        },
        Field::Sheet => row
            .element
            .and_then(|id| sheet_of(m, id))
            .and_then(|s| m.sheet(s))
            .map(|s| vec![value(format!("{} - {}", s.number, s.name), 0.0)])
            .unwrap_or_default(),
        Field::Category => match row.element.and_then(|id| m.elements.get(id)) {
            Some(Element::Schedule(sc)) => vec![value(capitalized(&sc.of), 0.0)],
            None => match row.item {
                Item::Builtin(ref cat) => vec![value(capitalized(cat), 0.0)],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        },
        Field::Number => sheet_value(m, row, |s| s.number.clone()),
        Field::Name => match row.kind {
            RowKind::Sheet => sheet_value(m, row, |s| s.name.clone()),
            _ => vec![value(row.name.clone(), 0.0)],
        },
        // Its paper and its title block are its sheet type's.
        Field::Size => {
            sheet_value(m, row, |_| row.element.and_then(|id| m.sheet_paper(id)).map(crate::sheet::paper_size_name).unwrap_or_default())
        }
        Field::TitleBlock => sheet_value(m, row, |_| {
            row.element.and_then(|id| m.title_block_on(id)).map(|(_, a)| format!("{}: {}", a.family, a.type_name)).unwrap_or_default()
        }),
        Field::Field(f) => sheet_value(m, row, |_| row.element.and_then(|id| crate::schedule::field_text(m, id, f)).unwrap_or_default()),
    };
    out.retain(|k| !k.label.trim().is_empty());
    if by.chars > 0 {
        for k in &mut out {
            k.label = k.text().chars().take(usize::from(by.chars)).collect();
            k.of = None;
            k.rank = 0.0;
        }
    }
    out
}

fn sheet_value(m: &Model, row: &Row, f: impl Fn(&crate::model::Sheet) -> String) -> Vec<GroupKey> {
    row.element
        .and_then(|id| m.sheet(id))
        .map(|s| vec![GroupKey { label: f(s), translate: false, of: None, rank: 0.0 }])
        .unwrap_or_default()
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The levels of grouping in force for `tree`: its scheme's, or the default's (views and schedules by type, sheets one list).
pub fn grouping(m: &Model, tree: Tree) -> Vec<GroupBy> {
    match m.browser.branch(tree).scheme.as_ref().and_then(|s| m.browser_schemes.get(s)) {
        Some(s) => s.by.clone(),
        None => default_grouping(tree),
    }
}

/// The default grouping of `tree`.
pub fn default_grouping(tree: Tree) -> Vec<GroupBy> {
    match tree {
        Tree::Views | Tree::Schedules => vec![GroupBy { by: Field::Type, chars: 0 }],
        Tree::Sheets => Vec::new(),
    }
}

/// A branch of a tree as the browser shows it: a group (of a scheme's, or a folder) and what is in it, or a row.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Group(Group),
    Row(Row),
}

/// A group of rows: a scheme's, by a value, or a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub label: String,
    /// A word for the front end to translate (Floor Plans), not a value (a level's name) or a folder's name.
    pub translate: bool,
    /// What stands in the word's `{}` once translated ([`filled`]): an area set's name.
    pub of: Option<String>,
    /// The folder it is, by GUID; none for a scheme's group.
    pub folder: Option<Guid>,
    pub kids: Vec<Node>,
}

/// `tree` as the browser shows it: grouped by the scheme in force, or in its folders.
pub fn organize(m: &Model, tree: Tree) -> Vec<Node> {
    let rows = rows(m, tree);
    match m.browser.mode {
        Mode::Parameters => grouped(m, rows, &grouping(m, tree)),
        Mode::Folders => foldered(rows, &m.browser.branch(tree).folders),
    }
}

/// Rows grouped by `by`, level by level: in each group, the rows with no value at the next level first, in their order, then
/// the groups, by rank and then by name.
pub fn grouped(m: &Model, rows: Vec<Row>, by: &[GroupBy]) -> Vec<Node> {
    struct Building {
        key: GroupKey,
        rows: Vec<(Vec<GroupKey>, Row)>,
    }
    fn build(entries: Vec<(Vec<GroupKey>, Row)>) -> Vec<Node> {
        let mut here = Vec::new();
        let mut groups: Vec<Building> = Vec::new();
        for (mut path, row) in entries {
            if path.is_empty() {
                here.push(Node::Row(row));
                continue;
            }
            let first = path.remove(0);
            match groups.iter_mut().find(|g| g.key.label == first.label && g.key.translate == first.translate && g.key.of == first.of) {
                Some(g) => g.rows.push((path, row)),
                None => groups.push(Building { key: first, rows: vec![(path, row)] }),
            }
        }
        groups.sort_by(|a, b| {
            a.key
                .rank
                .partial_cmp(&b.key.rank)
                .unwrap_or(Ordering::Equal)
                .then_with(|| crate::schedule::natural_text(&a.key.text(), &b.key.text()))
        });
        here.extend(groups.into_iter().map(|g| {
            Node::Group(Group { label: g.key.label, translate: g.key.translate, of: g.key.of, folder: None, kids: build(g.rows) })
        }));
        here
    }
    let entries = rows.into_iter().map(|row| (by.iter().flat_map(|b| keys(m, &row, b)).collect(), row)).collect();
    build(entries)
}

/// Rows in `folders`: each folder with the folders in it, then its rows; the rows no folder holds after the folders.
pub fn foldered(rows: Vec<Row>, folders: &[Folder]) -> Vec<Node> {
    let mut held: HashMap<&Item, Guid> = HashMap::new();
    let mut all = Vec::new();
    for f in folders {
        f.walk(&mut all);
    }
    for f in &all {
        for i in &f.items {
            held.entry(i).or_insert(f.guid);
        }
    }
    let mut by_folder: BTreeMap<Guid, Vec<Row>> = BTreeMap::new();
    let mut root = Vec::new();
    for row in rows {
        match std::iter::once(&row.item).chain(&row.aliases).find_map(|i| held.get(i)) {
            Some(g) => by_folder.entry(*g).or_default().push(row),
            None => root.push(row),
        }
    }
    fn build(list: &[Folder], by_folder: &mut BTreeMap<Guid, Vec<Row>>) -> Vec<Node> {
        list.iter()
            .map(|f| {
                let mut kids = build(&f.folders, by_folder);
                kids.extend(by_folder.remove(&f.guid).unwrap_or_default().into_iter().map(Node::Row));
                Node::Group(Group { label: f.name.clone(), translate: false, of: None, folder: Some(f.guid), kids })
            })
            .collect()
    }
    let mut out = build(folders, &mut by_folder);
    out.extend(root.into_iter().map(Node::Row));
    out
}

/// The folders the grouping in force of `tree` comes to: each group a folder named as the browser shows it (a type's group in
/// the project's language), holding its rows; the rows in no group stay at the top.
pub fn to_folders(m: &Model, tree: Tree) -> Vec<Folder> {
    fn folders(m: &Model, nodes: &[Node], out: &mut Vec<Folder>) {
        for n in nodes {
            if let Node::Group(g) = n {
                let name = filled(if g.translate { m.language.word(&g.label) } else { &g.label }, g.of.as_deref());
                // A name a folder can't have (a `/`, spaces at its ends) is made one it can.
                let name: String = name.replace('/', "-").trim().chars().take(MAX_NAME).collect();
                let name = if name.is_empty() { "-".to_string() } else { name };
                let mut f = Folder::new(&name);
                folders(m, &g.kids, &mut f.folders);
                f.items = g
                    .kids
                    .iter()
                    .filter_map(|k| match k {
                        Node::Row(r) => Some(r.item.clone()),
                        Node::Group(_) => None,
                    })
                    .collect();
                // Two groups that come to one name (a `/` taken out) are one folder.
                match out.iter_mut().find(|o| o.name == f.name) {
                    Some(o) => {
                        o.items.extend(f.items);
                        o.folders.extend(f.folders);
                    }
                    None => out.push(f),
                }
            }
        }
    }
    let mut out = Vec::new();
    let nodes = grouped(m, rows(m, tree), &grouping(m, tree));
    folders(m, &nodes, &mut out);
    out
}

impl Model {
    /// Whether a folder holds a row the project no longer has.
    pub fn browser_dangles(&self) -> bool {
        Tree::ALL.into_iter().any(|t| {
            self.browser.folders(t).iter().flat_map(|f| &f.items).any(|i| match i {
                Item::View(g) | Item::Ceiling(g) => !self.elements.contains_key(*g),
                Item::Builtin(_) => false,
            })
        })
    }

    /// Takes out of every folder the rows the project no longer has.
    pub fn prune_browser(&mut self) {
        let Model { browser, elements, .. } = self;
        browser.folders_mut(&mut |f| {
            f.items.retain(|i| match i {
                Item::View(g) | Item::Ceiling(g) => elements.contains_key(*g),
                Item::Builtin(_) => true,
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_reads_and_writes_as_it_is() {
        let f = Folder {
            name: "Working".into(),
            folders: vec![Folder::new("Plans")],
            items: vec![Item::Builtin("{3D}".into()), Item::Ceiling(Guid::new())],
            ..Folder::default()
        };
        let text = serde_json::to_string(&f).unwrap_or_default();
        assert!(text.contains("\"builtin\":\"{3D}\""), "{text}");
        assert_eq!(serde_json::from_str::<Folder>(&text).ok(), Some(f));
    }

    #[test]
    fn a_scheme_groups_its_tree_by_its_own_fields() {
        let s = Scheme { tree: Tree::Sheets, by: vec![GroupBy { by: Field::Level, chars: 0 }] };
        assert!(s.check("By level").is_err(), "a sheet has no level");
        let s = Scheme { tree: Tree::Sheets, by: vec![GroupBy { by: Field::Number, chars: 1 }] };
        assert!(s.check("By discipline").is_ok());
        assert!(s.check(" padded").is_err());
    }
}
