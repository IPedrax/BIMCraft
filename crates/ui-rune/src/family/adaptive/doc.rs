//! What a family document reads of its adaptive side, and the one command that changes it. The definition lives in the draft's family
//! (`Family::adaptive`), so Undo, Redo, Save and Load into Project carry it; an edit is `family {adaptive}` with the whole definition, one
//! step of the document's history. What the view draws is an evaluation kept in `Adaptive::seen` while nothing it was made from changed.

use std::sync::Arc;

use bimcraft_core::adaptive::Definition;
use serde_json::json;

use super::geometry::fit;
use super::{Basis, Seen};
use crate::family::FamilyDoc;

impl FamilyDoc {
    /// Whether the family is adaptive: placed by its points, modelled in the modelling view.
    pub fn is_adaptive(&self) -> bool {
        self.family().is_some_and(|f| f.adaptive.is_some())
    }

    /// Whether the window shows the modelling view: the family is adaptive and {3D}, its seventh view, is the one chosen.
    pub fn modelling(&self) -> bool {
        self.scene.on && self.is_adaptive()
    }

    /// The definition as it stands now (a drag's working copy, else the draft's), with the values of the type previewed (and the instance
    /// parameters replayed) and the family's planes and lines: none while the family is not adaptive.
    pub fn adaptive_basis(&self) -> Option<Basis> {
        let family = self.family()?;
        let d = self.adaptive.work.clone().or_else(|| family.adaptive.clone())?;
        let values = family.values(&self.preview_type(), &self.adaptive.params).unwrap_or_default();
        Some(Basis { d, values, planes: family.planes.clone(), lines: family.lines.clone() })
    }

    /// `d` made the family's definition, as one step of the document's history. A refusal is the core's words and changes nothing.
    pub fn set_adaptive(&mut self, d: &Definition) -> Result<(), String> {
        let value = serde_json::to_value(d).map_err(|e| e.to_string())?;
        self.edit(json!({"adaptive": value}))?;
        self.adaptive.set_work(None);
        Ok(())
    }

    /// Brings what the view is made from up to date: the evaluation of the definition (made again only when the draft's model, the type
    /// previewed or the working copy changed), what is selected still there, and a camera that frames the family once it has none.
    pub fn refresh_adaptive(&mut self) {
        if !self.is_adaptive() {
            self.adaptive.seen = None;
            self.adaptive.work = None;
            return;
        }
        let type_name = self.preview_type();
        let current = self
            .adaptive
            .seen
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(&s.model, self.model()) && s.type_name == type_name && s.revision == self.adaptive.revision)
            && self.adaptive.modeller.camera.is_some();
        if current {
            return;
        }
        let Some(basis) = self.adaptive_basis() else {
            self.adaptive.seen = None;
            return;
        };
        let eval = basis.evaluate();
        let model = Arc::clone(self.model());
        let revision = self.adaptive.revision;
        let m = &mut self.adaptive.modeller;
        m.selection.retain(|id| basis.d.nodes.iter().any(|n| &n.id == id));
        if m.camera.is_none() {
            m.camera = Some(fit(&eval, m.size.0, m.size.1));
            m.fitted = true;
        }
        self.adaptive.seen = Some(Seen { model, type_name, revision, basis, eval });
    }
}
