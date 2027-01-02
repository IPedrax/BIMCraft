//! Several projects open at once in one window: each with its own session, model, undo history, view tabs, selection and
//! autosave. The active project lives in `BimApp`'s own fields as it always did; the others are [`OpenProject`] snapshots in
//! `BimApp::projects`. All open tabs of the projects and family documents share the window's one tab row (`BimApp::tabs`):
//! each remembers its owning document, so a tab has its document's colour and, when tab grouping is on, tabs of the same
//! project sit next to each other. Switching projects carries the window's own state across through [`BimApp::carried`] and
//! puts the other project's state in place.
//!
//! Family documents stay the window's (beside the projects, in any order); their view tabs are kept across project switches and
//! a family document loads into the project the user picks when several are open.

use super::*;

/// The document a tab belongs to: an open project by its window id (its opening order), or a family document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TabOwner {
    Project(u64),
    Family(editor::tabs::DocId),
}

/// One tab of the window's one tab row: its document and its view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OpenTab {
    pub(crate) owner: TabOwner,
    pub(crate) sheet: Sheet,
}

/// A project open behind the active one: its session and the per-project window state that moves with it.
pub(crate) struct OpenProject {
    pub(crate) uid: u64,
    /// When it was opened, in order with the families: which colour tint its tabs.
    pub(crate) seq: u64,
    pub(crate) session: Session,
    /// The writer, pending edits and grants belong to this session even while its views are in the background.
    pub(crate) central: Option<Box<central::Project>>,
    /// Its project views (never a family document's tabs, which the window keeps).
    pub(crate) views: Vec<Sheet>,
    pub(crate) front: Sheet,
    pub(crate) sheet: Sheet,
    pub(crate) floating: Vec<dock::FloatView>,
    pub(crate) arrange: dock::Arrange,
    pub(crate) selection: Vec<Id>,
    pub(crate) selections: crate::selection_history::History,
    pub(crate) active_3d: Option<Id>,
    pub(crate) temporary: HashMap<Sheet, footer::Temp>,
    pub(crate) autosave: autosave::State,
}

/// A family document's Load into Project waiting for the user to pick which of several open projects takes it.
pub(crate) struct FamilyLoadPick {
    pub(crate) doc: editor::tabs::DocId,
    pub(crate) close: bool,
    pub(crate) place: bool,
    pub(crate) apply_placement: bool,
}

impl BimApp {
    /// Whether the active project is an untouched blank one: no file, nothing changed, nothing in it but its two default
    /// levels.
    pub(crate) fn active_is_blank_project(&self) -> bool {
        let m = &self.session.model;
        self.session.path.is_none()
            && !self.session.dirty()
            && self.session.history().is_empty()
            && m.elements.len() == 2
            && m.elements.values().all(|e| matches!(e, Element::Level(_)))
    }

    /// Whether the active project gives way to the next one opened or started: the window's own blank, untouched. That is the
    /// one it starts with, or makes when the last project closes; it has no tab of its own to keep, so the first project
    /// opened or started takes its place rather than leaving a second empty `Level 1` tab beside it. A blank project the
    /// user started (New, or a template) is theirs: it stays open like any other.
    pub(crate) fn active_gives_way(&self) -> bool {
        self.own_blank && self.central.is_none() && self.active_is_blank_project()
    }

    /// The open project whose file is `path`, if any: opening it again brings it forward rather than opening a second copy.
    pub(crate) fn project_of_path(&self, path: &Path) -> Option<u64> {
        // The same file by another route to it (a symlink, a differently cased name) is the same project.
        let target = std::fs::canonicalize(path).ok();
        let is_same = |p: &Path| p == path || target.as_ref().is_some_and(|t| std::fs::canonicalize(p).is_ok_and(|c| &c == t));
        if self.session.path.as_deref().is_some_and(is_same) {
            return Some(self.project_seq);
        }
        self.projects.iter().find(|p| p.session.path.as_deref().is_some_and(is_same)).map(|p| p.uid)
    }

    /// How many projects are open, the active one included.
    pub(crate) fn project_count(&self) -> usize {
        1 + self.projects.len()
    }

    /// Every open project's uid, label and opening order: the active one and the others, in the order they were opened.
    pub(crate) fn open_project_list(&self) -> Vec<(u64, u64, String, bool)> {
        let mut out = vec![(self.project_seq, self.project_seq, self.project_label_current(), true)];
        out.extend(self.projects.iter().map(|p| (p.uid, p.seq, project_label_of(&p.session), false)));
        out.sort_by_key(|(_, seq, _, _)| *seq);
        out
    }

    fn project_label_current(&self) -> String {
        project_label_of(&self.session)
    }

    /// The owner a sheet has in the active project or a family document.
    pub(crate) fn tab_owner(&self, sheet: Sheet) -> TabOwner {
        match sheet {
            Sheet::Family(id, _) => TabOwner::Family(id),
            _ => TabOwner::Project(self.project_seq),
        }
    }

    /// Tints a tab by its document's colour in open order.
    pub(crate) fn tab_tint(&self, owner: TabOwner) -> Option<[u8; 3]> {
        match owner {
            TabOwner::Project(id) => self.project_tint(id),
            TabOwner::Family(id) => self.family_tint(id),
        }
    }

    /// Adds one tab to the window's row: ungrouped, always at the last position; grouped, after the other tabs of its project.
    pub(crate) fn insert_open_tab(&mut self, owner: TabOwner, sheet: Sheet) {
        if self.tabs.iter().any(|t| t.owner == owner && t.sheet == sheet) {
            return;
        }
        let tab = OpenTab { owner, sheet };
        if self.tab_groups
            && let Some(at) = self.tabs.iter().rposition(|t| t.owner == owner)
        {
            self.tabs.insert(at + 1, tab);
        } else {
            self.tabs.push(tab);
        }
    }

    pub(crate) fn remove_tab(&mut self, owner: TabOwner, sheet: Sheet) {
        self.tabs.retain(|t| !(t.owner == owner && t.sheet == sheet));
    }

    pub(crate) fn remove_owner_tabs(&mut self, owner: TabOwner) {
        self.tabs.retain(|t| t.owner != owner);
    }

    /// Reorders the tabs so every project's or family's tabs are next to one another, groups in the order first seen.
    pub(crate) fn regroup_tabs(&mut self) {
        let old = std::mem::take(&mut self.tabs);
        let mut owners: Vec<TabOwner> = Vec::new();
        for t in &old {
            if !owners.contains(&t.owner) {
                owners.push(t.owner);
            }
        }
        for owner in owners {
            self.tabs.extend(old.iter().copied().filter(|t| t.owner == owner));
        }
        self.sync_views_from_tabs();
    }

    /// Keeps `tabs` covering every open docked view of the active project, the family documents and the projects behind,
    /// in their order, and drops what has closed. Entries new to the row are placed as `insert_tab` says.
    pub(crate) fn reconcile_tabs(&mut self) {
        let active_owner = TabOwner::Project(self.project_seq);
        let views = self.views.clone();
        let families: Vec<editor::tabs::DocId> = self.families.iter().map(|d| d.id).collect();
        let backgrounds: Vec<(u64, Vec<Sheet>)> = self.projects.iter().map(|p| (p.uid, p.views.clone())).collect();
        self.tabs.retain(|t| match t.owner {
            TabOwner::Project(id) if id == self.project_seq => !matches!(t.sheet, Sheet::Family(..)) && views.contains(&t.sheet),
            TabOwner::Family(id) => families.contains(&id) && views.contains(&t.sheet),
            TabOwner::Project(id) => backgrounds.iter().any(|(pid, pv)| *pid == id && pv.contains(&t.sheet)),
        });
        for sheet in views.clone() {
            let owner = match sheet {
                Sheet::Family(id, _) => TabOwner::Family(id),
                _ => active_owner,
            };
            if !self.tabs.iter().any(|t| t.owner == owner && t.sheet == sheet) {
                self.insert_open_tab(owner, sheet);
            }
        }
        for (id, pv) in backgrounds {
            for sheet in pv {
                let owner = TabOwner::Project(id);
                if !self.tabs.iter().any(|t| t.owner == owner && t.sheet == sheet) {
                    self.tabs.push(OpenTab { owner, sheet });
                }
            }
        }
    }

    /// Puts the active project's own tabs first in `views`, then the family documents', each in their tab row's order.
    pub(crate) fn sync_views_from_tabs(&mut self) {
        let active_owner = TabOwner::Project(self.project_seq);
        let families: Vec<editor::tabs::DocId> = self.families.iter().map(|d| d.id).collect();
        let own: Vec<Sheet> = self.tabs.iter().filter(|t| t.owner == active_owner).map(|t| t.sheet).collect();
        let fam: Vec<Sheet> =
            self.tabs.iter().filter(|t| matches!(t.owner, TabOwner::Family(id) if families.contains(&id))).map(|t| t.sheet).collect();
        if own.is_empty() && fam.is_empty() {
            return;
        }
        // Keep sheets still in `views` that aren't in the row (a floating view never is, and neither is a just-opened one).
        let keep = self.views.clone();
        self.views = own;
        for s in &fam {
            if !self.views.contains(s) {
                self.views.push(*s);
            }
        }
        for s in keep {
            if !self.views.contains(&s) && !matches!(s, Sheet::Family(..)) {
                // A project view that isn't in the row was floated; it stays out of `views`.
                let _ = s;
            }
        }
        self.sync_background_views_from_tabs();
    }

    fn sync_background_views_from_tabs(&mut self) {
        for p in &mut self.projects {
            let owner = TabOwner::Project(p.uid);
            let ordered: Vec<Sheet> = self.tabs.iter().filter(|t| t.owner == owner).map(|t| t.sheet).collect();
            if ordered.is_empty() {
                continue;
            }
            let mut views = ordered;
            for s in &p.views {
                if !views.contains(s) {
                    views.push(*s);
                }
            }
            p.views = views;
            let floating = |sheet: Sheet| p.floating.iter().any(|f| f.sheet == sheet);
            if !p.views.contains(&p.front) && !floating(p.front) {
                p.front = p.views.last().copied().unwrap_or(p.front);
            }
            if !p.views.contains(&p.sheet) && !floating(p.sheet) {
                p.sheet = p.front;
            }
        }
    }

    /// Brings tab `(owner, sheet)` forward: its project becomes active if it isn't, then its view opens.
    pub(crate) fn activate_tab(&mut self, owner: TabOwner, sheet: Sheet) {
        match owner {
            TabOwner::Project(id) => {
                if id != self.project_seq && !self.switch_project_uid(id) {
                    return;
                }
                self.open_sheet(sheet);
            }
            TabOwner::Family(id) => {
                if self.doc(id).is_some() {
                    self.open_sheet(sheet);
                }
            }
        }
        if self.home.shown {
            self.home.shown = false;
        }
    }

    /// Moves the dragged tab before the tab at row position `to` (its index among the visible tabs, which are the first
    /// ones). Grouped, the projects are put back next to each other again; ungrouped the order is as shuffled.
    pub(crate) fn reorder_tab(&mut self, owner: TabOwner, sheet: Sheet, to: usize) {
        let Some(from) = self.tabs.iter().position(|t| t.owner == owner && t.sheet == sheet) else { return };
        let tab = self.tabs.remove(from);
        let at = if from < to { to.saturating_sub(1) } else { to }.min(self.tabs.len());
        self.tabs.insert(at, tab);
        if self.tab_groups {
            self.regroup_tabs();
        }
        self.sync_views_from_tabs();
    }

    /// Closes tab `(owner, sheet)`: a family's tab through its document's rules, the active project's through `close_view`,
    /// and a project behind through its own views (its last view stays).
    pub(crate) fn close_tab(&mut self, owner: TabOwner, sheet: Sheet) {
        match owner {
            TabOwner::Family(_) => self.close_family_tab(sheet),
            TabOwner::Project(id) if id == self.project_seq => self.close_view(sheet),
            TabOwner::Project(id) => {
                if self.tabs.iter().filter(|t| t.owner == owner).count() < 2 {
                    return;
                }
                self.tabs.retain(|t| !(t.owner == owner && t.sheet == sheet));
                if let Some(p) = self.projects.iter_mut().find(|p| p.uid == id) {
                    p.views.retain(|v| *v != sheet);
                    if p.sheet == sheet {
                        p.sheet = p.views.last().copied().unwrap_or(p.sheet);
                    }
                    if p.front == sheet {
                        p.front = p.sheet;
                    }
                }
            }
        }
    }

    /// Makes the owner of `(owner, sheet)` active, for floating or snapping a tab of a project that isn't in front.
    pub(crate) fn bring_owner_forward(&mut self, owner: TabOwner, sheet: Sheet) -> bool {
        match owner {
            TabOwner::Project(id) => {
                if id != self.project_seq && !self.switch_project_uid(id) {
                    return false;
                }
                self.open_sheet(sheet);
                true
            }
            TabOwner::Family(_) => false,
        }
    }

    /// A tab's shown name, read from its own project's model when its project isn't the active one.
    pub(crate) fn tab_caption(&self, tab: &OpenTab) -> String {
        // A sheet's tab names the view edited on it.
        if matches!(tab.owner, TabOwner::Project(id) if id == self.project_seq)
            && let Some(name) = self.tab_name_through(tab.sheet)
        {
            return name;
        }
        match tab.owner {
            TabOwner::Project(id) if id != self.project_seq => {
                let Some(p) = self.projects.iter().find(|p| p.uid == id) else { return String::new() };
                let m = &p.session.model;
                match tab.sheet {
                    Sheet::Plan(key) => m.view_name(key).map_or_else(|| "Floor Plan".into(), String::from),
                    Sheet::Ceiling(key) => {
                        let name = if m.level(key).is_some() { m.ceiling_view_name(key) } else { m.view_name(key) };
                        tf("Ceiling Plan: {}", &[name.unwrap_or("Ceiling Plan")])
                    }
                    Sheet::View3D => p.active_3d.and_then(|id| m.view_name(id).map(String::from)).unwrap_or_else(|| "{3D}".into()),
                    Sheet::Section(id) => m.view_name(id).map_or_else(|| "Section".into(), String::from),
                    Sheet::Drafting(id) => m.view_name(id).map_or_else(|| "Drafting View".into(), String::from),
                    Sheet::Paper(id) => m.sheet(id).map_or_else(|| "Sheet".into(), |s| format!("{} - {}", s.number, s.name)),
                    Sheet::Schedule(cat) => match schedule::standard(m, cat) {
                        (Some(_), sc) => sc.name,
                        (None, _) => crate::lang::t(SCHEDULES.iter().find(|(c, _)| *c == cat).map_or(cat, |(_, name)| name)).to_string(),
                    },
                    Sheet::Table(id) => match m.elements.get(id) {
                        Some(Element::Schedule(sc)) => sc.name.clone(),
                        Some(Element::PanelSchedule(ps)) => ps.name.clone(),
                        Some(Element::RebarDetail(rd)) => rd.name.clone(),
                        Some(Element::ColumnSchedule(cs)) => cs.name.clone(),
                        _ => "Schedule".into(),
                    },
                    Sheet::Family(..) => String::new(),
                }
            }
            _ => {
                if matches!(tab.sheet, Sheet::Ceiling(_)) {
                    self.view_title(tab.sheet)
                } else {
                    self.view_name(tab.sheet)
                }
            }
        }
    }

    pub(crate) fn family_tabs(&self) -> Vec<Sheet> {
        self.views.iter().copied().filter(|s| matches!(s, Sheet::Family(..))).collect()
    }

    /// Takes the active project out of the window into an [`OpenProject`], leaving a valid empty placeholder behind.
    pub(crate) fn take_active_project(&mut self) -> OpenProject {
        self.leave_view();
        let all_views = std::mem::take(&mut self.views);
        let floating = std::mem::take(&mut self.floating);
        let views: Vec<Sheet> = all_views.into_iter().filter(|s| !matches!(s, Sheet::Family(..))).collect();
        let front_ok = !matches!(self.front, Sheet::Family(..)) && views.contains(&self.front);
        let front = if front_ok { self.front } else { views.last().copied().unwrap_or(self.front) };
        let sheet_ok =
            !matches!(self.sheet, Sheet::Family(..)) && (views.contains(&self.sheet) || floating.iter().any(|f| f.sheet == self.sheet));
        let sheet = if sheet_ok { self.sheet } else { front };
        let project = OpenProject {
            uid: self.project_seq,
            seq: self.project_seq,
            session: std::mem::take(&mut self.session),
            central: self.central.take(),
            views,
            front,
            sheet,
            floating,
            arrange: self.arrange,
            selection: std::mem::take(&mut self.selection),
            selections: std::mem::take(&mut self.selections),
            active_3d: self.active_3d.take(),
            temporary: std::mem::take(&mut self.temporary),
            autosave: std::mem::take(&mut self.autosave),
        };
        // Keep the placeholder consistent for the frame or two the caller takes to put a real project in.
        self.selection.clear();
        self.active_3d = None;
        self.temporary.clear();
        self.arrange = dock::Arrange::Tabs;
        self.project = self.session.model.uid;
        project
    }

    /// Makes `target` the active project in a freshly built window state, carrying the window's globals over and putting
    /// `family_tabs` back beside the project's own view tabs. `self.projects` must already hold the remaining background list.
    pub(crate) fn activate_project(&mut self, target: OpenProject, shared: autosave::Shared, family_tabs: Vec<Sheet>) {
        let OpenProject {
            uid: _,
            seq,
            session,
            central,
            views,
            front,
            sheet,
            floating,
            arrange,
            selection,
            selections,
            active_3d,
            temporary,
            autosave,
        } = target;
        let mut fresh = self.carried(session);
        fresh.central = central;
        fresh.autosave = autosave;
        fresh.autosave.put_shared(shared);
        fresh.project = fresh.session.model.uid;
        fresh.project_seq = seq;
        fresh.own_blank = false;
        let owner = TabOwner::Project(seq);
        let ordered: Vec<Sheet> = fresh.tabs.iter().filter(|t| t.owner == owner).map(|t| t.sheet).collect();
        fresh.views = if ordered.is_empty() { views } else { ordered };
        let fams: Vec<Sheet> =
            fresh.tabs.iter().filter(|t| matches!(t.owner, TabOwner::Family(id) if fresh.doc(id).is_some())).map(|t| t.sheet).collect();
        for s in fams.into_iter().chain(family_tabs) {
            if !fresh.views.contains(&s) {
                fresh.views.push(s);
            }
        }
        fresh.reconcile_tabs();
        fresh.floating = floating;
        fresh.arrange = arrange;
        fresh.selection = selection;
        fresh.selections = selections;
        fresh.active_3d = active_3d;
        fresh.temporary = temporary;
        if !fresh.views.contains(&front) {
            fresh.front = fresh.views.first().copied().unwrap_or(sheet);
        } else {
            fresh.front = front;
        }
        fresh.sheet = if fresh.views.contains(&sheet) || fresh.floats(sheet) { sheet } else { fresh.front };
        if !fresh.views.contains(&fresh.sheet) && !fresh.floats(fresh.sheet) {
            fresh.views.push(fresh.sheet);
        }
        *self = fresh;
    }

    /// Brings project `uid` to the front, its tabs, selection and undo history with it. Whether it was open.
    pub(crate) fn switch_project_uid(&mut self, uid: u64) -> bool {
        if uid == self.project_seq {
            return true;
        }
        self.reconcile_tabs();
        let Some(pos) = self.projects.iter().position(|p| p.uid == uid) else { return false };
        let family_tabs = self.family_tabs();
        let mut current = self.take_active_project();
        let shared = current.autosave.take_shared();
        self.projects.push(current);
        let pos = self.projects.iter().position(|p| p.uid == uid).unwrap_or(pos);
        let target = self.projects.remove(pos);
        self.activate_project(target, shared, family_tabs);
        true
    }

    /// A new project's session: empty, with what the window's sessions share, the DWG reader, the folder point clouds are
    /// indexed in, and the network fetcher (OpenStreetMap, map tiles, a plant's picture; none where the network is not
    /// wanted), so a project opened or started in a tab of its own reaches what the first one did.
    pub(crate) fn fresh_session(&self) -> Session {
        let mut s = Session::new();
        s.dwg = self.session.dwg.clone();
        s.index_dir = self.session.index_dir.clone();
        s.geo = self.session.geo.clone();
        s
    }

    /// Makes a freshly opened session a new project tab beside the current one, which stays open; an untouched blank project
    /// (the window's first or New's) gives way to it instead of leaving a second empty tab. Returns its opening order.
    pub(crate) fn install_new_project(&mut self, session: Session) -> u64 {
        let seq = self.next_open_seq;
        self.next_open_seq = self.next_open_seq.saturating_add(1);
        let family_tabs = self.family_tabs();
        let replace_blank = self.active_gives_way();
        let shared;
        let mut fresh;
        if replace_blank {
            self.retire_autosave();
            let old_seq = self.project_seq;
            let mut current = self.take_active_project();
            shared = current.autosave.take_shared();
            drop(current);
            self.remove_owner_tabs(TabOwner::Project(old_seq));
            fresh = self.carried(session);
        } else {
            let mut current = self.take_active_project();
            shared = current.autosave.take_shared();
            self.projects.push(current);
            fresh = self.carried(session);
        }
        fresh.autosave.put_shared(shared);
        fresh.project_seq = seq;
        fresh.own_blank = false;
        // A project is behind the family documents now, wherever they were opened from: they no longer stand over the
        // start page, and their closing doesn't go back to it.
        fresh.family_from_home = false;
        let own = fresh.views.clone();
        for s in own {
            if !matches!(s, Sheet::Family(..)) {
                fresh.insert_open_tab(TabOwner::Project(seq), s);
            }
        }
        for s in family_tabs {
            if !fresh.views.contains(&s) {
                fresh.views.push(s);
            }
        }
        *self = fresh;
        self.reconcile_tabs();
        self.autosave_document();
        seq
    }

    /// Closes project `uid` (its unsaved changes already dealt with): the next open project comes forward, or a blank
    /// project if it was the last. Family documents stay open.
    pub(crate) fn close_project_uid(&mut self, uid: u64, ctx: &Context) {
        // Even a clean tab may own grants after Undo. Bring its writer forward so a failed release
        // leaves that project open for a retry. The previously active tab is the next one restored.
        if self.projects.iter().any(|p| p.uid == uid && p.central.is_some()) {
            self.switch_project_uid(uid);
        }
        if uid == self.project_seq && !self.leave_central() {
            return;
        }
        if uid != self.project_seq {
            if let Some(pos) = self.projects.iter().position(|p| p.uid == uid) {
                self.retire_background_autosave(uid);
                self.projects.remove(pos);
                self.remove_owner_tabs(TabOwner::Project(uid));
            }
            return;
        }
        self.retire_autosave();
        let family_tabs = self.family_tabs();
        let closing = self.project_seq;
        let mut current = self.take_active_project();
        let shared = current.autosave.take_shared();
        drop(current);
        self.remove_owner_tabs(TabOwner::Project(closing));
        if let Some(target) = self.projects.pop() {
            self.activate_project(target, shared, family_tabs);
            return;
        }
        // Last project: the window's own blank one, which the next project opened or started takes the place of. With family
        // documents open they stay over it (as one opened from the start page is), and the start page comes back once the
        // last of them closes.
        let mut s = self.fresh_session();
        let _ = s.execute("new", &json!({"language": self.lang.project().code()}));
        let seq = self.next_open_seq;
        self.next_open_seq = self.next_open_seq.saturating_add(1);
        // (`carried` moves the family documents over to the new state: asked of `self` before it.)
        let families_open = !self.families.is_empty();
        let mut fresh = self.carried(s);
        fresh.autosave.put_shared(shared);
        fresh.project_seq = seq;
        fresh.own_blank = true;
        fresh.family_from_home = families_open;
        let own = fresh.views.clone();
        for sheet in own {
            if !matches!(sheet, Sheet::Family(..)) {
                fresh.insert_open_tab(TabOwner::Project(seq), sheet);
            }
        }
        for sheet in family_tabs {
            if !fresh.views.contains(&sheet) {
                fresh.views.push(sheet);
            }
        }
        *self = fresh;
        self.reconcile_tabs();
        if self.families.is_empty() {
            self.home.shown = true;
        }
        self.autosave_document();
        let _ = ctx;
    }

    /// Whether any open project, active or behind, has unsaved changes.
    pub(crate) fn any_project_dirty(&self) -> bool {
        self.dirty() || self.projects.iter().any(|p| p.session.dirty())
    }

    /// The colour of the document opened at `rank`: the active project's and each project's and family's colour index in the
    /// order the open documents were opened.
    pub(crate) fn document_color_ranks(&self) -> Vec<u64> {
        let mut seqs: Vec<u64> = Vec::with_capacity(2 + self.projects.len() + self.families.len());
        seqs.push(self.project_seq);
        seqs.extend(self.projects.iter().map(|p| p.seq));
        seqs.extend(self.families.iter().map(|f| f.seq));
        seqs.sort_unstable();
        seqs
    }

    /// Asks first when project `uid` has unsaved changes, then closes its tab.
    pub(crate) fn request_close_project(&mut self, uid: u64, ctx: &Context) {
        let dirty = if uid == self.project_seq {
            self.dirty()
        } else {
            self.projects.iter().find(|p| p.uid == uid).is_some_and(|p| p.session.dirty())
        };
        if dirty {
            if uid != self.project_seq {
                self.switch_project_uid(uid);
            }
            self.pending = Some(Pending::CloseProject(uid));
        } else {
            self.close_project_uid(uid, ctx);
        }
    }

    /// The tint of the active project's own view tabs and its document tab, when colorized tabs are on.
    #[cfg(test)]
    pub(crate) fn active_project_tint(&self) -> Option<[u8; 3]> {
        let ranks = self.document_color_ranks();
        let rank = ranks.iter().position(|s| *s == self.project_seq)?;
        self.tab_colors.color_for(rank)
    }

    /// The tint of family document `id`'s tabs, when colorized tabs are on.
    pub(crate) fn family_tint(&self, id: editor::tabs::DocId) -> Option<[u8; 3]> {
        let seq = self.doc(id)?.seq;
        let ranks = self.document_color_ranks();
        let rank = ranks.iter().position(|s| *s == seq)?;
        self.tab_colors.color_for(rank)
    }

    /// The tint of an open project (active or behind) by its uid.
    pub(crate) fn project_tint(&self, uid: u64) -> Option<[u8; 3]> {
        let seq = if uid == self.project_seq { self.project_seq } else { self.projects.iter().find(|p| p.uid == uid)?.seq };
        let ranks = self.document_color_ranks();
        let rank = ranks.iter().position(|s| *s == seq)?;
        self.tab_colors.color_for(rank)
    }
}

/// A project tab's label: its file's stem when it has one, else the project's name.
pub(crate) fn project_label_of(session: &Session) -> String {
    session
        .path
        .as_deref()
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| session.model.name.clone())
}
