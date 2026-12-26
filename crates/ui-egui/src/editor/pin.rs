//! Pin and Unpin apply to the current selection in an ordinary family. Datums stay pinned.
//! Pinned parts resist moves and deletion. Copies start unpinned. The Select Pinned Elements
//! setting controls whether clicks, drags and selection boxes include pinned parts.
use super::select_box::Picked;
use super::*;
use bimcraft_core::family::select;

/// What a refusal says of `what`, pinned.
pub(super) fn pinned_said(what: &str) -> String {
    tf("{} is pinned. Unpin it before moving or deleting it.", &[what])
}

impl FamilyEditor {
    /// Whether `p` is pinned in the draft: a datum always.
    pub(crate) fn is_pinned(&self, p: Picked) -> bool {
        match p {
            Picked::Form(i) => self.forms.get(i).is_some_and(|f| f.original.pinned),
            Picked::Plane(g) => self.planes.iter().any(|x| x.guid == g && (x.pinned || x.datum())),
            Picked::Line(g) => self.lines.iter().any(|x| x.guid == g && x.pinned),
            Picked::ModelLine(_) => false,
            Picked::Dimension(g) => self.dimensions.iter().any(|x| x.guid == g && x.pinned),
            Picked::Symbol(i) => self.symbols.get(i).is_some_and(|x| x.pinned),
            Picked::Connector(i) => self.connectors.get(i).is_some_and(|x| x.pinned()),
            Picked::Nested(i) => self.nested_instances.get(i).is_some_and(|x| x.pinned),
        }
    }

    /// The first of `items` pinned, named as a refusal says it; none where none is. A datum, pinned always, has refusals of
    /// its own ("is a datum"), and Delete leaves it where it is: it isn't one.
    pub(super) fn pinned_refusal(&self, items: &[Picked]) -> Option<String> {
        let p = items.iter().copied().find(|p| self.is_pinned(*p) && !self.is_datum(*p))?;
        Some(match self.family() {
            Ok(f) => pinned_said(&select::said(&f, p)),
            Err(_) => t("This element is pinned. Unpin it before moving or deleting it.").to_string(),
        })
    }

    /// Whether deleting `items` would directly or indirectly remove a pinned element.
    pub(super) fn deletion_refusal(&self, items: &[Picked]) -> Option<String> {
        if let Some(reason) = self.pinned_refusal(items) {
            return Some(reason);
        }
        let gone: Vec<_> = items
            .iter()
            .filter_map(|p| match *p {
                Picked::Form(i) => self.forms.get(i).map(|f| f.original.guid).filter(|g| !g.is_nil()),
                Picked::Plane(g) if self.holds(*p) && !self.is_datum(*p) => Some(g),
                Picked::Line(g) if self.holds(*p) => Some(g),
                _ => None,
            })
            .collect();
        if gone.is_empty() {
            return None;
        }
        if let Some(why) = self.followed_refusal(&gone) {
            return Some(why);
        }
        let pinned = self.dimensions.iter().find(|d| d.pinned && d.would_be_dropped_without(&gone))?;
        self.pinned_refusal(&[Picked::Dimension(pinned.guid)])
    }

    /// Whether Pin (`on`) or Unpin has something selected to change: something not pinned, or pinned and not a datum. A
    /// model line has no pin.
    pub(crate) fn can_pin(&self, on: bool) -> bool {
        self.adaptive.is_none()
            && self.sketch.is_none()
            && self
                .selection
                .items()
                .iter()
                .any(|p| self.holds(*p) && self.is_pinned(*p) != on && !self.is_datum(*p) && !matches!(p, Picked::ModelLine(_)))
    }

    fn is_datum(&self, p: Picked) -> bool {
        matches!(p, Picked::Plane(g) if self.planes.iter().any(|x| x.guid == g && x.datum()))
    }

    /// Pin (PN) or Unpin (UP, `on` false): what is selected pinned where it is, or not, a datum left pinned; one step of the
    /// history where anything changed, the selection kept. Nothing while a form is sketched or in an adaptive family.
    pub(crate) fn pin_selected(&mut self, on: bool) {
        if !self.can_pin(on) {
            return;
        }
        for p in self.selection.items().to_vec() {
            match p {
                Picked::Form(i) => {
                    if let Some(f) = self.forms.get_mut(i) {
                        f.original.pinned = on;
                    }
                }
                Picked::Plane(g) => {
                    if let Some(x) = self.planes.iter_mut().find(|x| x.guid == g && !x.datum()) {
                        x.pinned = on;
                    }
                }
                // It has no pin.
                Picked::ModelLine(_) => {}
                Picked::Line(g) => {
                    if let Some(x) = self.lines.iter_mut().find(|x| x.guid == g) {
                        x.pinned = on;
                    }
                }
                Picked::Dimension(g) => {
                    if let Some(x) = self.dimensions.iter_mut().find(|x| x.guid == g) {
                        x.pinned = on;
                    }
                }
                Picked::Symbol(i) => {
                    if let Some(x) = self.symbols.get_mut(i) {
                        x.pinned = on;
                    }
                }
                Picked::Connector(i) => {
                    if let Some(x) = self.connectors.get_mut(i) {
                        x.set_pinned(on);
                    }
                }
                Picked::Nested(i) => {
                    if let Some(x) = self.nested_instances.get_mut(i) {
                        x.pinned = on;
                    }
                }
            }
        }
    }
}

#[test]
fn pin_refusal_names_the_part_unless_the_draft_is_incomplete() {
    let mut ed = FamilyEditor::blank(Category::Furniture);
    ed.forms[0].original.pinned = true;
    let selected = [Picked::Form(0)];
    assert_eq!(ed.pinned_refusal(&selected).as_deref(), Some("form 1 is pinned. Unpin it before moving or deleting it."));

    // Duplicate type names prevent rebuilding the family while its draft is being edited.
    ed.types.push(ed.types[0].clone());
    assert!(ed.family().is_err());
    assert_eq!(ed.pinned_refusal(&selected).as_deref(), Some("This element is pinned. Unpin it before moving or deleting it."));
}
