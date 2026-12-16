//! Several projects open at once in one window: each with its own session, model, undo history, view tabs, selection and
//! autosave. The active project lives in `BimApp`'s own fields as it always did; the others are [`OpenProject`] snapshots in
//! `BimApp::projects`, each a tab on the window's document bar. Switching projects carries the window's own state (settings,
//! palettes, plugins, family documents) across through [`BimApp::carried`] and puts the other project's state in place.
//!
//! Family documents stay the window's (beside the projects, in any order); their view tabs are kept across project switches and
//! a family document loads into the project the user picks when several are open.

use super::*;

/// A project open behind the active one: its session and the per-project window state that moves with it.
pub(crate) struct OpenProject {
    pub(crate) uid: u64,
    /// When it was opened, in order with the families: which colour tint its tabs.
    pub(crate) seq: u64,
    pub(crate) session: Session,
    /// Its project views (never a family document's tabs, which the window keeps).
    pub(crate) views: Vec<Sheet>,
    pub(crate) front: Sheet,
    pub(crate) sheet: Sheet,
    pub(crate) floating: Vec<dock::FloatView>,
    pub(crate) arrange: dock::Arrange,
    pub(crate) selection: Vec<Id>,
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

    pub(crate) fn family_tabs(&self) -> Vec<Sheet> {
        self.views.iter().copied().filter(|s| matches!(s, Sheet::Family(..))).collect()
    }

    /// Takes the active project out of the window into an [`OpenProject`], leaving a valid empty placeholder behind.
    pub(crate) fn take_active_project(&mut self) -> OpenProject {
        let all_views = std::mem::take(&mut self.views);
        let family: Vec<Sheet> = all_views.iter().copied().filter(|s| matches!(s, Sheet::Family(..))).collect();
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
            views,
            front,
            sheet,
            floating,
            arrange: self.arrange,
            selection: std::mem::take(&mut self.selection),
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
        let _ = family;
        project
    }

    /// Makes `target` the active project in a freshly built window state, carrying the window's globals over and putting
    /// `family_tabs` back beside the project's own view tabs. `self.projects` must already hold the remaining background list.
    pub(crate) fn activate_project(&mut self, target: OpenProject, shared: autosave::Shared, family_tabs: Vec<Sheet>) {
        let OpenProject { uid: _, seq, session, views, front, sheet, floating, arrange, selection, active_3d, temporary, autosave } =
            target;
        let mut fresh = self.carried(session);
        fresh.autosave = autosave;
        fresh.autosave.put_shared(shared);
        fresh.project = fresh.session.model.uid;
        fresh.project_seq = seq;
        fresh.views = views;
        for s in family_tabs {
            if !fresh.views.contains(&s) {
                fresh.views.push(s);
            }
        }
        fresh.floating = floating;
        fresh.arrange = arrange;
        fresh.selection = selection;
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

    /// Makes a freshly opened session a new project tab beside the current one, which stays open. Returns its opening order.
    pub(crate) fn install_new_project(&mut self, session: Session) -> u64 {
        let seq = self.next_open_seq;
        self.next_open_seq = self.next_open_seq.saturating_add(1);
        let family_tabs = self.family_tabs();
        let mut current = self.take_active_project();
        let shared = current.autosave.take_shared();
        self.projects.push(current);
        let mut fresh = self.carried(session);
        fresh.autosave.put_shared(shared);
        fresh.project_seq = seq;
        for s in family_tabs {
            if !fresh.views.contains(&s) {
                fresh.views.push(s);
            }
        }
        *self = fresh;
        self.autosave_document();
        seq
    }

    /// Closes project `uid` (its unsaved changes already dealt with): the next open project comes forward, or a blank
    /// project if it was the last. Family documents stay open.
    pub(crate) fn close_project_uid(&mut self, uid: u64, ctx: &Context) {
        if uid != self.project_seq {
            if let Some(pos) = self.projects.iter().position(|p| p.uid == uid) {
                self.projects.remove(pos);
            }
            return;
        }
        self.retire_autosave();
        let family_tabs = self.family_tabs();
        let mut current = self.take_active_project();
        let shared = current.autosave.take_shared();
        drop(current);
        if let Some(target) = self.projects.pop() {
            self.activate_project(target, shared, family_tabs);
            return;
        }
        // Last project: a fresh blank one behind the window (the start page if no family is open).
        let mut s = Session::new();
        s.dwg = self.session.dwg.clone();
        s.index_dir = self.session.index_dir.clone();
        let _ = s.execute("new", &json!({"language": self.lang.project().code()}));
        let seq = self.next_open_seq;
        self.next_open_seq = self.next_open_seq.saturating_add(1);
        let mut fresh = self.carried(s);
        fresh.autosave.put_shared(shared);
        fresh.project_seq = seq;
        for sheet in family_tabs {
            if !fresh.views.contains(&sheet) {
                fresh.views.push(sheet);
            }
        }
        *self = fresh;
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

    /// The tint of the active project's own view tabs and its document tab, when colorized tabs are on.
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
