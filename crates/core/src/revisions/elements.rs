//! Project revision clouds have element identities. A free cloud owns a world-space box.
//! A linked one follows the visible geometry of its hosts. Its marks in views are projections.

use super::{BTreeMap, BTreeSet, CLOUD, Deserialize, Element, Guid, Id, Key, Model, Revision, Serialize, Show, is_shown};
use crate::{graphics, render, sheet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ElementCloud {
    /// The revision row, independent of the cloud identity.
    pub revision: Guid,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<Guid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<[[f64; 3]; 2]>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mark: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub comments: String,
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

    pub(crate) fn check(&self, m: &Model) -> Result<(), String> {
        if m.revision(self.revision).is_none() {
            return Err("give an existing revision".into());
        }
        match self.region {
            Some([lo, hi]) if self.hosts.is_empty() => {
                if lo.iter().chain(&hi).any(|x| !x.is_finite() || x.abs() > crate::model::MAX_COORD) || (0..3).any(|i| hi[i] <= lo[i]) {
                    return Err("give two opposite corners with positive width, depth and height in model coordinates".into());
                }
            }
            None if !self.hosts.is_empty() && self.hosts.len() <= graphics::MAX_ENTRIES => {
                let mut seen = BTreeSet::new();
                for host in &self.hosts {
                    if !seen.insert(*host) || !m.elements.id(*host).is_some_and(|id| m.can_revise_element(id)) {
                        return Err("give distinct model elements as hosts".into());
                    }
                }
            }
            _ => return Err("give a region or one or more model elements".into()),
        }
        if let Some(views) = &self.views
            && (views.len() > graphics::MAX_ENTRIES || views.iter().any(|g| !m.revision_view(*g)))
        {
            return Err("select only model views".into());
        }
        super::line("revision cloud", "mark", &self.mark)?;
        super::line("revision cloud", "comments", &self.comments)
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

    pub fn project_cloud(&self, id: impl Key) -> Option<&ElementCloud> {
        match self.elements.get(id)? {
            Element::RevisionCloud(c) => Some(c),
            _ => None,
        }
    }

    pub fn project_clouds(&self) -> impl Iterator<Item = (Id, &ElementCloud)> {
        self.rare(CLOUD).into_iter().filter_map(|id| Some((id, self.project_cloud(id)?)))
    }

    pub fn cloud_for_host(&self, host: Guid, revision: Guid) -> Option<(Id, &ElementCloud)> {
        self.project_clouds().find(|(_, c)| c.revision == revision && c.hosts.contains(&host))
    }

    /// The uncut model bounds at this instant. Detaching a cloud freezes the same volume.
    pub fn project_cloud_region(&self, id: Id) -> Option<[[f64; 3]; 2]> {
        let c = self.project_cloud(id)?;
        if let Some(region) = c.region {
            return Some(region);
        }
        let ids: BTreeSet<_> = c.hosts.iter().filter_map(|g| self.elements.id(*g)).collect();
        if ids.is_empty() {
            return None;
        }
        let scene = crate::view3d::Scene::new_among_cancellable(self, Some(&ids), &|| false)?;
        let (mut lo, mut hi) = scene.extent_of(&ids.into_iter().collect::<Vec<_>>())?;
        // A planar host still needs a non-zero box when it is detached.
        for i in 0..3 {
            if hi[i] - lo[i] < 1.0 {
                lo[i] -= 0.5;
                hi[i] += 0.5;
            }
        }
        Some([lo, hi])
    }

    pub fn has_element_clouds(&self) -> bool {
        self.project_clouds().next().is_some()
    }

    fn shows_element_clouds(&self, view: Guid) -> bool {
        self.has_element_clouds() && !graphics::graphics_of(self, view).is_some_and(|g| g.resolved(self).hidden_by(CLOUD).is_some())
    }

    fn cloud_show_in(&self, view: Guid, id: Id, c: &ElementCloud, r: &Revision) -> Option<Show> {
        if graphics::graphics_of(self, view).and_then(|g| g.elements.get(&self.guid(id))).is_some_and(|o| o.hidden) {
            return None;
        }
        c.in_view(self.revision_view_key(view), r.show)
    }

    /// The same cloud id owns the ink in every view. Geometry and cropping are resolved by the renderer.
    pub fn project_clouds_in(&self, view: Guid) -> impl Iterator<Item = (Id, &ElementCloud, &Revision, Show)> {
        let visible = self.shows_element_clouds(view);
        self.project_clouds().filter_map(move |(id, c)| {
            if !visible {
                return None;
            }
            let (_, r) = self.revision(c.revision)?;
            if !self.is_current(r) {
                return None;
            }
            Some((id, c, r, self.cloud_show_in(view, id, c, r)?))
        })
    }

    pub fn element_clouds_in(&self, view: Guid) -> impl Iterator<Item = (Id, &Revision, Show)> {
        self.project_clouds_in(view)
            .flat_map(move |(_, c, r, show)| c.hosts.iter().filter_map(move |g| Some((self.elements.id(*g)?, r, show))))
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
            .project_clouds_in(view)
            .filter(|(id, _, _, _)| visible(*id))
            .filter_map(|(_, _, r, _)| self.revision(r.guid).map(|(i, _)| i))
            .collect();
        self.numbers_among(&shown)
    }

    /// The revisions of visible hosts from every system, for numbering and issue records. Compute
    /// the visibility once per view at its paper scale, shared by every row and title block.
    pub(super) fn element_marks_in(&self, view: Guid, scale: f64) -> BTreeMap<Guid, BTreeSet<Id>> {
        if !self.shows_element_clouds(view) || !self.revision_view(view) {
            return BTreeMap::new();
        }
        let eligible: Vec<_> = self
            .project_clouds()
            .filter(|(id, c)| self.revision(c.revision).is_some_and(|(_, r)| self.cloud_show_in(view, *id, c, r).is_some()))
            .collect();
        if eligible.is_empty() {
            return BTreeMap::new();
        }
        // The visibility cache also depends on which cloud definitions can appear here.
        // A view limited to free regions never needs the model's rendered owner buffer.
        let linked = eligible.iter().any(|(_, c)| !c.hosts.is_empty());
        let regions = eligible.iter().any(|(_, c)| c.region.is_some());
        let clouds = eligible
            .iter()
            .map(|(id, c)| {
                let frames = c.region.is_some() && self.revision(c.revision).is_some_and(|(_, r)| self.is_current(r));
                (*id, frames)
            })
            .collect();
        let auto_regions = !linked && eligible.iter().all(|(_, c)| self.revision(c.revision).is_some_and(|(_, r)| self.is_current(r)));
        let visible = self.derived.revision_hosts(self, view, scale, clouds, || {
            if auto_regions && let Some(ids) = render::revision_clouds::regions_framing_view(self, view) {
                return ids;
            }
            let mut hosts = std::collections::HashSet::new();
            if linked {
                let look = graphics::Look::of(self, view);
                hosts.extend(
                    eligible
                        .iter()
                        .flat_map(|(_, c)| &c.hosts)
                        .filter_map(|g| self.elements.id(*g))
                        .filter(|id| self.can_revise_element(*id) && look.shows(*id)),
                );
            }
            if hosts.is_empty() && !regions {
                return BTreeSet::new();
            }
            // Framing can measure a hand-drawn cloud's tag, which itself asks for the sheet's numbers.
            // Avoid that cycle when both kinds of cloud share a view.
            let mut unnumbered;
            let source = if self.revisions_by_sheet && self.clouds_drawn().next().is_some() {
                unnumbered = self.clone();
                unnumbered.revisions_by_sheet = false;
                &unnumbered
            } else {
                self
            };
            let Some(frame) = sheet::framing(source, view, scale) else { return BTreeSet::new() };
            let mut ids =
                if hosts.is_empty() { BTreeSet::new() } else { render::revision_clouds::element_cloud_hosts(source, view, frame, &hosts) };
            if regions {
                ids.extend(render::visible_revision_regions(source, view, frame));
            }
            ids
        });
        let mut marks = BTreeMap::<Guid, BTreeSet<Id>>::new();
        for (id, c) in eligible {
            if visible.contains(&id) || c.hosts.iter().filter_map(|g| self.elements.id(*g)).any(|h| visible.contains(&h)) {
                marks.entry(c.revision).or_default().insert(id);
            }
        }
        marks
    }

    pub(crate) fn marks_in_viewport(&self, id: Id) -> BTreeMap<Guid, BTreeSet<Id>> {
        let Some(Element::Viewport(v)) = self.elements.get(id) else { return BTreeMap::new() };
        self.element_marks_in(v.view, v.scale)
    }

    /// Hand-drawn and model clouds, once per cloud even if several viewports show it.
    pub fn revision_targets(&self, revision: Guid, sheet: Option<Guid>) -> Vec<Id> {
        let mut ids = self.clouds_of(revision, sheet);
        if !self.project_clouds().any(|(_, c)| c.revision == revision) {
            return ids;
        }
        if let Some(sheet) = sheet {
            let mut selected = BTreeSet::new();
            for id in self.on_sheet(sheet) {
                if let Some(clouds) = self.marks_in_viewport(id).remove(&revision) {
                    selected.extend(clouds);
                }
            }
            ids.extend(selected);
        } else {
            ids.extend(self.project_clouds().filter(|(_, c)| c.revision == revision).map(|(id, _)| id));
        }
        ids
    }
}

/// A missing view never broadens the scope. A linked cloud follows its remaining hosts.
/// When its last host goes, preserve the volume for a demolition revision.
fn surviving(before: &Model, now: &Model, id: Id, c: &ElementCloud) -> Option<ElementCloud> {
    let mut next = c.clone();
    if let Some(views) = &mut next.views {
        views.retain(|g| now.elements.contains_key(*g));
    }
    next.hosts.retain(|g| now.elements.contains_key(*g));
    if next.region.is_none() && next.hosts.is_empty() {
        next.region = Some(before.project_cloud_region(id)?);
    }
    Some(next)
}

pub(super) fn prune(before: &Model, s: &mut crate::engine::Session) {
    let m = &s.model;
    let edits: Vec<_> = m
        .project_clouds()
        .filter(|(_, c)| c.hosts.iter().chain(c.views.iter().flatten()).any(|g| !m.elements.contains_key(*g)))
        .map(|(id, c)| (id, surviving(before, m, id, c)))
        .collect();
    for (id, c) in edits {
        if let Some(c) = c {
            s.model_mut().elements.insert(id, Element::RevisionCloud(c));
        } else {
            s.model_mut().elements.remove(id);
        }
    }
}

/// A user cannot edit, add or delete an issued cloud, including through generic element commands.
pub(super) fn unchanged(before: &Model, now: &Model, revision: Guid) -> bool {
    let mut was = before.project_clouds().filter(|(_, c)| c.revision == revision);
    let unchanged = was.all(|(id, c)| {
        let at = now.project_cloud(before.guid(id));
        at == Some(c) || surviving(before, now, id, c).as_ref() == at
    });
    unchanged
        && now
            .project_clouds()
            .filter(|(_, c)| c.revision == revision)
            .all(|(id, _)| before.project_cloud(now.guid(id)).is_some_and(|c| c.revision == revision))
}
