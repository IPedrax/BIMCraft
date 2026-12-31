//! An element cloud belongs to a revision and follows one model element, by GUID. Its outline and
//! number are drawn afresh from each view. No detail line, tag or copy of the geometry is stored.

use super::{BTreeMap, BTreeSet, CLOUD, Deserialize, Element, Guid, Id, Model, Revision, Serialize, Show, is_shown};
use crate::{graphics, render, sheet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ElementCloud {
    /// None includes future views. An empty set deliberately includes no views.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub views: Option<BTreeSet<Guid>>,
    #[serde(skip_serializing_if = "is_shown")]
    pub show: Show,
}

impl ElementCloud {
    fn in_view(&self, view: Guid, revision: Show) -> Option<Show> {
        if self.views.as_ref().is_some_and(|views| !views.contains(&view)) {
            return None;
        }
        match (revision, self.show) {
            (Show::None, _) | (_, Show::None) => None,
            (Show::Tag, _) | (_, Show::Tag) => Some(Show::Tag),
            _ => Some(Show::CloudAndTag),
        }
    }

    /// Combining two marks on one element must never broaden a deliberate view selection to all
    /// views unless one of the marks already applied to all.
    pub(super) fn include(&mut self, other: Self) {
        match (&mut self.views, other.views) {
            (_, None) => self.views = None,
            (Some(views), Some(also)) => views.extend(also),
            _ => {}
        }
    }
}

impl Model {
    pub fn can_revise_element(&self, id: Id) -> bool {
        self.elements.get(id).is_some_and(|e| graphics::is_model(graphics::category_of(self, e)))
    }

    pub(crate) fn revision_view(&self, view: Guid) -> bool {
        self.elements.get(view).is_some_and(|e| crate::scope_box::is_view(e) || matches!(e, Element::DetailView(v) if v.target.is_none()))
            && !self.is_reference_section(view)
    }

    /// Renaming a level's floor plan gives it a PlanView. Its annotation still belongs to
    /// the original level, including on viewports placed before the rename.
    pub fn revision_view_key(&self, view: Guid) -> Guid {
        match self.elements.get(view) {
            Some(Element::PlanView(v)) if v.primary && !v.ceiling => v.level,
            _ => view,
        }
    }

    pub fn revision_views(&self) -> Vec<Id> {
        self.views().into_iter().filter(|id| self.revision_view(self.guid(*id))).collect()
    }

    pub fn has_element_clouds(&self) -> bool {
        self.revisions.iter().any(|r| !r.elements.is_empty())
    }

    fn shows_element_clouds(&self, view: Guid) -> bool {
        self.has_element_clouds() && !graphics::graphics_of(self, view).is_some_and(|g| g.resolved(self).hidden_by(CLOUD).is_some())
    }

    /// Candidates in the current revision system. A renderer also needs visible geometry for the host.
    pub fn element_clouds_in(&self, view: Guid) -> impl Iterator<Item = (Id, &Revision, Show)> {
        let visible = self.shows_element_clouds(view);
        let view = self.revision_view_key(view);
        self.current_revisions().filter(move |_| visible).flat_map(move |(_, r)| {
            r.elements.iter().filter_map(move |(g, mark)| Some((self.elements.id(*g)?, r, mark.in_view(view, r.show)?)))
        })
    }

    /// A free 3D camera has no paper frame. When numbering by sheet, number what is
    /// actually visible from this camera, unless the view already has a sheet of its own.
    pub(crate) fn element_cloud_numbers(&self, view: Guid, visible: impl Fn(Id) -> bool) -> Vec<String> {
        if !self.revisions_by_sheet
            || !(view.is_nil() || matches!(self.elements.get(view), Some(Element::View3D(_))))
            || self.rare("viewport").into_iter().any(|id| matches!(self.elements.get(id), Some(Element::Viewport(v)) if v.view == view))
        {
            return self.revision_numbers_on(view);
        }
        let shown = self
            .element_clouds_in(view)
            .filter(|(id, _, _)| visible(*id))
            .filter_map(|(_, r, _)| self.revision(r.guid).map(|(i, _)| i))
            .collect();
        self.numbers_among(&shown)
    }

    /// The revisions of visible hosts from every system, for numbering and issue records. Compute
    /// the visibility once per view at its paper scale, shared by every row and title block.
    pub(super) fn element_marks_in(&self, view: Guid, scale: f64) -> BTreeMap<Guid, BTreeSet<Id>> {
        if !self.shows_element_clouds(view) || !self.revision_view(view) {
            return BTreeMap::new();
        }
        let key = self.revision_view_key(view);
        let eligible = |r: &Revision| r.elements.values().any(|mark| mark.in_view(key, r.show).is_some());
        if !self.revisions.iter().any(eligible) {
            return BTreeMap::new();
        }
        let visible = self.derived.revision_hosts(self, view, scale, || {
            // Framing can measure a hand-drawn cloud's tag, which itself asks for the sheet's numbers.
            // Avoid that cycle when both kinds of cloud share a view.
            let mut unnumbered;
            let source = if self.revisions_by_sheet && !self.rare(CLOUD).is_empty() {
                unnumbered = self.clone();
                unnumbered.revisions_by_sheet = false;
                &unnumbered
            } else {
                self
            };
            let Some(frame) = sheet::framing(source, view, scale) else { return BTreeSet::new() };
            render::element_cloud_hosts(source, view, frame)
        });
        let mut marks = BTreeMap::<Guid, BTreeSet<Id>>::new();
        for r in &self.revisions {
            for (g, mark) in &r.elements {
                if mark.in_view(key, r.show).is_some()
                    && let Some(id) = self.elements.id(*g)
                    && visible.contains(&id)
                {
                    marks.entry(r.guid).or_default().insert(id);
                }
            }
        }
        marks
    }

    pub(super) fn marks_in_viewport(&self, id: Id) -> BTreeMap<Guid, BTreeSet<Id>> {
        let Some(Element::Viewport(v)) = self.elements.get(id) else { return BTreeMap::new() };
        self.element_marks_in(v.view, v.scale)
    }

    /// The elements a revision schedule row selects. Keep this separate from the detail lines
    /// deleted with a revision: removing a mark never deletes the model element.
    pub fn revision_targets(&self, revision: Guid, sheet: Option<Guid>) -> Vec<Id> {
        let mut ids = self.clouds_of(revision, sheet);
        let Some((_, r)) = self.revision(revision).filter(|(_, r)| !r.elements.is_empty()) else { return ids };
        if let Some(sheet) = sheet {
            let mut selected = BTreeSet::new();
            for id in self.on_sheet(sheet) {
                if let Some(hosts) = self.marks_in_viewport(id).remove(&revision) {
                    selected.extend(hosts);
                }
            }
            ids.extend(selected);
        } else {
            ids.extend(r.elements.keys().filter_map(|host| self.elements.id(*host)));
        }
        ids
    }

    pub(super) fn check_element_clouds(&self, r: &Revision) -> Result<(), String> {
        if r.elements.len() > graphics::MAX_ENTRIES {
            return Err(format!("revision {} has more than {} element clouds", r.id, graphics::MAX_ENTRIES));
        }
        for (host, mark) in &r.elements {
            if !self.elements.id(*host).is_some_and(|id| self.can_revise_element(id)) {
                return Err(format!("revision {} needs a model element for its cloud, got {host}", r.id));
            }
            if let Some(views) = &mark.views
                && (views.len() > graphics::MAX_ENTRIES || views.iter().any(|g| !self.revision_view(*g)))
            {
                return Err(format!("revision {} needs model views for its element clouds", r.id));
            }
        }
        Ok(())
    }
}

/// A deleted host loses its mark. Deleting the last selected view leaves an empty selection.
pub(super) fn prune(m: &mut Model) {
    let Model { elements, revisions, .. } = m;
    for r in revisions {
        retain_existing(&mut r.elements, elements);
    }
}

/// No new marks or edits to one already issued. A missing host/view is pruned just like a
/// deleted hand-drawn cloud. Its sheets stay on the issue record.
pub(super) fn unchanged(was: &BTreeMap<Guid, ElementCloud>, now: &BTreeMap<Guid, ElementCloud>, m: &Model) -> bool {
    if was == now {
        return true;
    }
    let mut left = was.clone();
    retain_existing(&mut left, &m.elements);
    &left == now
}

fn retain_existing(marks: &mut BTreeMap<Guid, ElementCloud>, elements: &crate::ids::Elements) {
    marks.retain(|host, mark| {
        if let Some(views) = &mut mark.views {
            views.retain(|g| elements.contains_key(*g));
        }
        elements.contains_key(*host)
    });
}
