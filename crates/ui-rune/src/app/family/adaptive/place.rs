//! The Test Placement of an adaptive family's document (egui's panel of that name in `editor/document.rs`): the family tried on a
//! placement of its own, `Definition::preview`. Replay Instance takes the placement, type and parameters of the instance the document was
//! opened from (Edit Family on a selected instance), Capture Placement the points of the adaptive instances selected in the project,
//! Apply to Instance gives the placement back to that instance, and Place Instance puts a new instance of the family on it. The last two
//! load the family into the project first, as Load into Project does, so they ask "Family Already Exists" when the project has another
//! version: answer it, then press again (the family is then in, and nothing is asked).

use bimcraft_core::adaptive::{Host, Operation, Placement};
use bimcraft_core::model::Element;
use serde_json::{Value, json};

use crate::app::App;
use crate::lang::t;

impl App {
    /// The selected adaptive instances' points, as `adaptive_capture` takes them, in each instance's number order.
    pub fn capture_sources(&self) -> Vec<Value> {
        let base = &self.session.model;
        self.selection
            .iter()
            .flat_map(|id| {
                let Some(Element::Component(c)) = base.elements.get(*id) else { return Vec::new() };
                let Some(d) = base.families.get(&c.family).and_then(|f| f.adaptive.as_ref()) else { return Vec::new() };
                let mut points: Vec<(u32, String)> = d
                    .nodes
                    .iter()
                    .filter_map(|n| match &n.operation {
                        Operation::Point { host: Host::Adaptive { number, .. }, .. } => Some((*number, n.id.clone())),
                        _ => None,
                    })
                    .collect();
                points.sort_by_key(|p| p.0);
                points.into_iter().map(|(_, point)| json!({"id": id, "host": {"type": "frame", "point": point}})).collect::<Vec<_>>()
            })
            .collect()
    }

    /// Edit Family on a selected instance: the document remembers it, for Replay Instance.
    pub(in crate::app) fn family_remember_instance(&mut self) {
        let Some(name) = self.families.active_doc().and_then(|d| d.original.clone()) else { return };
        let m = &self.session.model;
        let instance = self
            .selection
            .iter()
            .copied()
            .find(|id| m.elements.get(*id).and_then(|e| e.family()).is_some_and(|(family, _)| family == name));
        if let Some(doc) = self.families.active_doc_mut() {
            doc.adaptive.source = instance;
        }
    }

    /// Replay Instance: the test placement becomes the placement, the type and the instance parameters of the instance the document was
    /// opened from, to see it as it is (deformed, or not building) or to start modelling from it; Apply to Instance gives it back. False
    /// when the document was opened on none.
    pub fn family_replay_instance(&mut self) -> bool {
        let Some(id) = self.families.active_doc().and_then(|d| d.adaptive.source) else { return false };
        let Some(Element::Component(c)) = self.session.model.elements.get(id) else { return false };
        let (placement, params, type_name) = (c.adaptive.clone().unwrap_or_default(), c.params.clone(), c.type_name.clone());
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(mut d) = doc.family().and_then(|f| f.adaptive.clone()) else { return false };
        d.preview = placement;
        doc.adaptive.set_params(params);
        doc.views.type_name = Some(type_name);
        let result = doc.set_adaptive(&d);
        if result.is_ok() {
            doc.adaptive.replay = Some(id);
        }
        doc.refresh_adaptive();
        self.said(result)
    }

    /// Capture Placement: the points of the adaptive instances selected in the project become the test placement (the frames the project
    /// has them at, so what is built on them builds where they stand). A message says so when none is selected.
    pub fn family_capture_placement(&mut self) -> bool {
        let sources = self.capture_sources();
        if sources.is_empty() {
            self.message = Some(t("Capture Placement: select adaptive instances in the project first").to_string());
            return false;
        }
        let placement = match self.exec("adaptive_capture", &json!({"sources": sources})) {
            Ok(value) => serde_json::from_value::<Placement>(value).map_err(|e| e.to_string()),
            Err(why) => Err(why),
        };
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let adaptive = doc.family().and_then(|f| f.adaptive.clone());
        let result = match (placement, adaptive) {
            (Ok(placement), Some(mut d)) => {
                d.preview = placement;
                let made = doc.set_adaptive(&d);
                if made.is_ok() {
                    doc.adaptive.replay = None;
                }
                made
            }
            (Err(why), _) => Err(why),
            (Ok(_), None) => Err(t("The family is not adaptive").to_string()),
        };
        doc.refresh_adaptive();
        self.said(result)
    }

    /// Reset test placement to definition frames: each adaptive point is where the family has it.
    pub fn family_reset_placement(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let Some(mut d) = doc.family().and_then(|f| f.adaptive.clone()) else { return false };
        d.preview = Placement::default();
        let result = doc.set_adaptive(&d);
        doc.refresh_adaptive();
        self.said(result)
    }

    /// Place Instance: a new instance of the family on the test placement, in the project.
    pub fn family_place_instance(&mut self) -> bool {
        self.place_or_apply(false)
    }

    /// Apply to Instance: the instance the document was opened on takes the test placement (`modify`, in its own axes).
    pub fn family_apply_to_instance(&mut self) -> bool {
        self.place_or_apply(true)
    }

    /// The family loaded into the project (which asks first when the project has another version), then the instance placed or changed.
    fn place_or_apply(&mut self, apply: bool) -> bool {
        let Some(id) = self.families.active else { return false };
        let (name, type_name, params, preview, whole, replay) = {
            let Some(doc) = self.families.get(id) else { return false };
            let Some(d) = doc.family().and_then(|f| f.adaptive.as_ref()) else { return false };
            (doc.name(), doc.preview_type(), doc.adaptive.params.clone(), d.preview.clone(), d.completed(&d.preview), doc.adaptive.replay)
        };
        if apply && replay.is_none() {
            return false;
        }
        if !self.load_family(id, false) {
            return false;
        }
        if self.families.asking.is_some() {
            return true;
        }
        match (apply, replay) {
            (true, Some(instance)) => self.run("modify", &json!({"id": instance, "adaptive": preview})),
            _ => self
                .run("adaptive_place", &json!({"family": name, "type": type_name, "placements": [{"params": params, "adaptive": whole}]})),
        }
    }

    /// A result said in the strip when it failed, and the strip cleared when it did not.
    fn said(&mut self, result: Result<(), String>) -> bool {
        match result {
            Ok(()) => {
                self.message = None;
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }
}
