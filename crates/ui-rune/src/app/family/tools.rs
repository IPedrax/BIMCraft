//! The family window's tools in the app (slice 6): putting a Create or Modify tool or Measure in hand, what a press, a drag and a click over
//! the canvas do with one in hand or with none (a drag from an element moves the selection, with Ctrl copies it), the Clipboard, and the
//! shortcuts that start a tool (RP, CM, ME, MV, CO, RO, RE, OF, MM, DM). The tools themselves are `family::tools`' (methods of `FamilyDoc`,
//! each worked out on a family and put in the draft as one step): this reaches the document shown and says what came of it in the strip.

use std::path::Path;

use bimcraft_core::family::ConnectorKind;

use crate::app::{App, CLICK};
use crate::family::ribbon::Act;
use crate::family::select::{How, Pt};
use crate::family::tools::create::Part;
use crate::family::tools::{Hand, Paste, Tool, modify};

fn finite(p: Pt) -> bool {
    p.0.is_finite() && p.1.is_finite()
}

impl App {
    /// What came of a tool's work, in the strip: a refusal, or what it has to say (a measure's reading), or nothing, which clears the last
    /// refusal. True when it was done.
    fn family_said(&mut self, done: Result<Option<String>, String>) -> bool {
        match done {
            Ok(said) => {
                self.message = said;
                true
            }
            Err(why) => {
                self.message = Some(why);
                false
            }
        }
    }

    /// A Modify tool picked: in hand, or why not (said in the strip).
    pub fn family_modify_tool(&mut self, tool: Tool) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_modify_on(tool).map(|()| None);
        self.family_said(done)
    }

    /// Reference Plane, or Reference Line (`line`), in hand.
    pub fn family_datum_tool(&mut self, line: bool) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_datum_on(line).map(|()| None);
        self.family_said(done)
    }

    /// Measure in hand.
    pub fn family_measure_tool(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_measure_on().map(|()| None);
        self.family_said(done)
    }

    /// Component in hand, with the first nested family's first type.
    pub fn family_component_tool(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_component_on().map(|()| None);
        self.family_said(done)
    }

    /// The nested family and type Component places, picked.
    pub fn family_component_is(&mut self, family: &str, type_name: &str) -> bool {
        self.families.active_doc_mut().is_some_and(|d| d.tool_component_is(family, type_name))
    }

    /// A symbol of `part` made and selected.
    pub fn family_add_symbol(&mut self, part: Part) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_add_symbol(part).map(|()| None);
        self.family_said(done)
    }

    /// A connector of `kind` made and selected.
    pub fn family_add_connector(&mut self, kind: ConnectorKind) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_add_connector(kind).map(|()| None);
        self.family_said(done)
    }

    /// Load Family: the family file at `path` nested in the document shown, to place with Component.
    pub fn family_nest_file(&mut self, path: &Path) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_nest_file(path).map(Some);
        self.family_said(done)
    }

    /// The typed angle of Rotate's box, Enter: the selection turned by it.
    pub fn family_rotate_typed(&mut self) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let text = doc.tools.angle.text.clone();
        let done = doc.tool_rotate_typed(&text).map(|()| None);
        self.family_said(done)
    }

    /// A switch of the Options Bar turned over (Constrain, Multiple, and each tool's Copy).
    pub fn family_tool_option(&mut self, key: &str) {
        let Some(doc) = self.families.active_doc_mut() else { return };
        let o = &mut doc.tools.options;
        match key {
            "constrain" => o.constrain = !o.constrain,
            "multiple" => o.multiple = !o.multiple,
            "rotate-copy" => o.rotate_copy = !o.rotate_copy,
            "mirror-copy" => o.mirror_copy = !o.mirror_copy,
            "offset-copy" => o.offset_copy = !o.offset_copy,
            _ => {}
        }
    }

    /// Scale's Graphical (`false`) or Numerical (`true`), as the Options Bar picks it.
    pub fn family_tool_numerical(&mut self, on: bool) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.tools.options.numerical = on;
        }
    }

    /// Rotate's Place Centre: its next click is the centre of rotation.
    pub fn family_place_centre(&mut self) {
        if let Some(Hand::Modify(Tool::Rotate { placing, .. })) = self.families.active_doc_mut().and_then(|d| d.tools.hand.as_mut()) {
            *placing = true;
        }
    }

    /// Escape over the document: a drag or press given up, the points of the tool in hand let go, the tool put down. False when there was
    /// none, and the document's own Escape goes on.
    pub fn family_tools_escape(&mut self) -> bool {
        self.families.active_doc_mut().is_some_and(|d| d.tools_escape())
    }

    /// Shift held or not: what a drag, a move's second click, Reference Plane's and Measure's points are kept square by.
    pub fn family_tool_hold(&mut self, shift: bool) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.tools.shift = shift;
        }
    }

    /// The pointer over the canvas at `x`, `y`: what a tool's preview is drawn to.
    pub fn family_tool_hover(&mut self, x: f32, y: f32) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.tools.pointer = finite((x, y)).then_some((x, y));
        }
    }

    /// The pointer left the canvas.
    pub fn family_tool_leave(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.tools.pointer = None;
        }
    }

    /// The primary button went down at `at`: on an element with no tool in hand, a drag from here moves the selection.
    pub fn family_tool_press(&mut self, at: Pt, how: How) {
        // A padlock, the EQ toggle or a dimension under the press is slice 7's click, done as the button comes up: nothing is selected here.
        if self.family_dims_takes(at) {
            return;
        }
        if let Some(doc) = self.families.active_doc_mut() {
            doc.tool_press(at, how);
        }
    }

    /// The primary button is dragging: true when a tool or a drag takes it, so no box is dragged out.
    pub fn family_tool_sweep(&mut self, from: Pt, to: Pt) -> bool {
        self.families.active_doc_mut().is_some_and(|d| d.tool_sweep(from, to))
    }

    /// The press that held a drag or a tool's click was cancelled: the drag is given up, everything as it was.
    pub fn family_tool_cancel(&mut self) {
        if let Some(doc) = self.families.active_doc_mut() {
            doc.tools.moving = None;
            doc.tools.pressed = None;
        }
    }

    /// A press that began at `from` ended at `to`: true when a tool or a drag took it. A drag held is made (a copy if Ctrl is held as the
    /// button comes up, which `how` says), one step; a tool in hand takes a click, and nothing else.
    pub fn family_tool_release(&mut self, from: Pt, to: Pt, how: How) -> bool {
        let units = self.session.model.units;
        let Some(doc) = self.families.active_doc_mut() else { return false };
        if doc.tools.moving.is_some() {
            let done = doc.tool_release(how == How::Add);
            if let Some(Err(why)) = done {
                self.message = Some(why);
            }
            return true;
        }
        doc.tools.pressed = None;
        if doc.tools.hand.is_none() {
            return false;
        }
        if !finite(from) || !finite(to) || (to.0 - from.0).hypot(to.1 - from.1) > CLICK {
            return true;
        }
        let done = doc.tool_click(to, units);
        self.family_said(done);
        true
    }

    /// Copy to Clipboard, or Cut: what is selected held for Paste, its text queued for the system clipboard.
    pub fn family_copy(&mut self, cut: bool) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_copy(cut).map(Some);
        self.family_said(done)
    }

    /// A paste of `text` (the system clipboard's, where it gave any), placed as `how` says.
    pub fn family_pasted(&mut self, text: Option<String>, how: Paste) -> bool {
        let Some(doc) = self.families.active_doc_mut() else { return false };
        let done = doc.tool_pasted(text.as_deref(), how);
        self.family_said(done)
    }

    /// The text a copy left for the system clipboard, once.
    pub fn take_family_clip_out(&mut self) -> Option<String> {
        self.families.active_doc_mut().and_then(|d| d.tools.clip_out.take())
    }

    /// What a core command's shortcut starts in the family window (`MV`, `CO`, `RO`, `RE`, `OF`, `RP`, `CM`, `ME`, and `MM` and `DM`, which
    /// the core's table gives to `mirror` both: `code`, what was typed, says which). False for one it doesn't.
    pub fn family_tool_command(&mut self, id: &str, code: &str) -> bool {
        match id {
            "move" => self.family_modify_tool(modify::ALL[0]),
            "copy" => self.family_modify_tool(modify::ALL[1]),
            "rotate" => self.family_modify_tool(modify::ALL[2]),
            "mirror" if code.ends_with("DM") => self.family_modify_tool(modify::ALL[4]),
            "mirror" => self.family_modify_tool(modify::ALL[3]),
            "scale_elements" => self.family_modify_tool(modify::ALL[5]),
            "offset" => self.family_modify_tool(modify::ALL[6]),
            "reference_plane" => self.family_datum_tool(false),
            "component" => self.family_component_tool(),
            "measure" => self.family_measure_tool(),
            _ => false,
        }
    }

    /// What a desktop action's shortcut starts in the family window (`MM`, `DM`). False for one it doesn't.
    pub fn family_tool_label(&mut self, label: &str) -> bool {
        match label {
            "Mirror Pick Axis" => self.family_modify_tool(modify::ALL[3]),
            "Mirror Draw Axis" => self.family_modify_tool(modify::ALL[4]),
            "Offset" => self.family_modify_tool(modify::ALL[6]),
            // MD and PP are the ribbon's Modify and Properties.
            "Modify" => self.family_act(Act::Select, label),
            "Properties" => self.family_act(Act::Properties, label),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
