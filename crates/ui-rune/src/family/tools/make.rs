//! What the Create panel's buttons and the Clipboard's make of the document that no click is for (slice 6): a symbolic line, arc, text or dot
//! and a connector of each kind (made where egui's buttons make them, selected, their numbers for Properties), a family file loaded into
//! this one to place with Component (`family {nest}`), and Copy, Cut and Paste.

use std::path::Path;

use bimcraft_core::family::ConnectorKind;
use bimcraft_core::ids::Guid;
use serde_json::json;

use super::clip::{self, Held};
use super::create::{self, Part};
use super::edit::{self, Moved};
use super::{Hand, Paste};
use crate::family::FamilyDoc;
use crate::family::select::{How, Picked};
use crate::lang::{t, tf};

fn no_family() -> String {
    t("The document has no family.").to_string()
}

impl FamilyDoc {
    /// A symbol of `part` made at the family's origin and selected.
    pub fn tool_add_symbol(&mut self, part: Part) -> Result<(), String> {
        let mut f = self.family().cloned().ok_or_else(no_family)?;
        f.symbols.push(create::symbol(part)?);
        edit::put(self, &f)?;
        self.selection.apply(&[Picked::Symbol(f.symbols.len() - 1)], How::Replace);
        Ok(())
    }

    /// A connector of `kind` made at the family's origin and selected.
    pub fn tool_add_connector(&mut self, kind: ConnectorKind) -> Result<(), String> {
        let mut f = self.family().cloned().ok_or_else(no_family)?;
        f.connectors.push(create::connector(kind, f.category));
        edit::put(self, &f)?;
        self.selection.apply(&[Picked::Connector(f.connectors.len() - 1)], How::Replace);
        Ok(())
    }

    /// The family in the file at `path` loaded into this one as a nested family, to place with Component: one step. The core says why it
    /// can't (a family can't nest itself, nor one it nests; one it nests already defined otherwise is refused).
    pub fn tool_nest_file(&mut self, path: &Path) -> Result<String, String> {
        self.edit(json!({"nest": {"path": path.to_string_lossy()}}))?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(tf("Loaded {} into the family: place it with Component.", &[&name]))
    }

    /// Copy to Clipboard, or Cut (`cut`: what is taken is taken away as Delete takes it, one step): what is selected held for Paste, its text
    /// queued for the system clipboard. What to say; or why not, nothing changed.
    pub fn tool_copy(&mut self, cut: bool) -> Result<String, String> {
        let items = self.selection.items().to_vec();
        if items.is_empty() {
            return Err(t("Select what to copy first.").to_string());
        }
        let clip = clip::take(self.family().ok_or_else(no_family)?, &items)?;
        let said = tf("{} element(s) on the clipboard.", &[&clip.count().to_string()]);
        let held = Held { family: self.name(), copy: Guid::new(), clip };
        let text = held.text()?;
        if cut {
            self.delete_selection()?;
        }
        self.tools.held = Some(held);
        self.tools.clip_out = Some(text);
        Ok(said)
    }

    /// The family `moved` makes the draft's, as one step, and its copies selected: what to say.
    fn tool_pasted_now(&mut self, moved: Moved) -> Result<Option<String>, String> {
        edit::put(self, &moved.family)?;
        self.selection.apply(&moved.selected, How::Replace);
        Ok(moved.said)
    }

    /// Paste of what Copy took, placed as `how` says: following the pointer (begun here, a click puts it down), or at once, to the same
    /// place or, for dimensions copied alone, in the view shown. What to say; or why not, nothing changed.
    pub fn tool_paste(&mut self, how: Paste) -> Result<Option<String>, String> {
        let held = self.tools.held.clone();
        if let Some(why) = clip::blocked(held.as_ref(), &self.name()) {
            return Err(why);
        }
        let Some(held) = held else { return Ok(None) };
        let alone = held.clip.view_specific();
        let by_view =
            || t("Dimensions copied alone are pasted into views: use Aligned to Current View or Aligned to Selected Views.").to_string();
        match how {
            Paste::Manual | Paste::SamePlace if alone => Err(by_view()),
            Paste::Manual if self.scene.on => {
                Err(t("Paste from Clipboard follows the pointer in a plan or an elevation; in {3D}, use Aligned to Same Place.").to_string())
            }
            Paste::Manual => {
                self.tool_paste_on(held.clip)?;
                Ok(None)
            }
            Paste::SamePlace => {
                let values = self.tool_values()?;
                let moved = edit::paste(self.family().ok_or_else(no_family)?, &values, &held.clip, None)?;
                self.tool_pasted_now(moved)
            }
            Paste::CurrentView if !alone => Err(t(
                "Aligned to Current View and to Selected Views paste dimensions copied alone; forms, planes and lines go Aligned to Same Place.",
            )
            .to_string()),
            Paste::CurrentView if self.scene.on => Err(t("Dimensions are drawn in a plan or an elevation, not in {3D}.").to_string()),
            Paste::CurrentView => {
                let moved = edit::paste_into_view(self.family().ok_or_else(no_family)?, &held.clip, self.views.shown)?;
                self.tool_pasted_now(moved)
            }
        }
    }

    /// A paste of `text` (the system clipboard's, where it gave any), placed as `how` says: this document's own copy where the text is it or
    /// isn't BIMCraft's at all; refused, naming the family, where it is a copy made in another window.
    pub fn tool_pasted(&mut self, text: Option<&str>, how: Paste) -> Result<Option<String>, String> {
        if let Some(why) = text.and_then(|x| clip::foreign(x, self.tools.held.as_ref())) {
            return Err(why);
        }
        self.tool_paste(how)
    }

    /// Whether a paste is following the pointer.
    pub fn tool_pasting(&self) -> bool {
        matches!(self.tools.hand, Some(Hand::Paste(_)))
    }
}
