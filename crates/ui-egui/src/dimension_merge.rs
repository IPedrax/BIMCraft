//! Merge Dimension Strings: the dimensions selected made one string, from the Modify tab and the right-click menu
//! ([the desktop](../../../docs/areas/desktop.md)).

use bimcraft_core::model::Element;
use bimcraft_i18n::msg;
use serde_json::json;

use crate::lang::{t, tf};
use crate::{BimApp, Status};

impl BimApp {
    /// Whether the selection is two dimensions or more, and then whether they make one string, or why not.
    pub(crate) fn dimensions_to_merge(&self) -> Option<Result<(), String>> {
        let m = &self.session.model;
        let all = self.selection.len() > 1 && self.selection.iter().all(|id| matches!(m.elements.get(*id), Some(Element::Dimension(_))));
        all.then(|| bimcraft_core::dims::merge::merge(m, &self.selection).map(|_| ()))
    }

    pub(crate) fn merge_dimensions(&mut self) {
        let Some(r) = self.run("merge_dimensions", json!({"ids": self.selection})) else { return };
        self.selection = r["id"].as_u64().into_iter().collect();
        let released = r["released"].as_u64().unwrap_or(0);
        let text = if released > 0 {
            tf("Dimensions merged; {} locks or equalities went, as the string is divided there now.", &[&released.to_string()])
        } else {
            t(msg!("Dimensions merged into one string.")).to_string()
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }
}
