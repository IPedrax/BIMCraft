//! Putting a tool in hand and putting it down: the document's side of Create, Modify and Measure's buttons and keys. Each tool in hand puts
//! the others down; the selection goes with Reference Plane, Reference Line and Measure, as egui's does; a Modify tool starts again when
//! another view is shown or the selection changes otherwise than by what the tool did.

use std::collections::BTreeMap;

use bimcraft_core::family::Val;
use bimcraft_core::family::clipboard::Clip;

use super::clip::Pasting;
use super::measure::Measuring;
use super::modify::{self, Tool};
use super::{Hand, Reading, create};
use crate::family::FamilyDoc;
use crate::lang::{t, tf};

/// How a paste is placed: following the pointer (Paste from Clipboard), or Aligned to Same Place or to the Current View.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paste {
    Manual,
    SamePlace,
    CurrentView,
}

impl FamilyDoc {
    /// The family's values for the type previewed: what the core's move, copy and transform are worked out for.
    pub(super) fn tool_values(&self) -> Result<BTreeMap<String, Val>, String> {
        let f = self.family().ok_or_else(|| t("The document has no family.").to_string())?;
        f.values(&self.preview_type(), &BTreeMap::new())
    }

    /// Every tool in hand and every press or drag put down.
    pub fn tool_down(&mut self) {
        self.tools.hand = None;
        self.tools.pressed = None;
        self.tools.moving = None;
    }

    /// `hand` in hand in the view shown, the rest put down; refused in {3D}, where there is no plan or elevation to click in.
    fn tool_in(&mut self, hand: Hand) -> Result<(), String> {
        // The canvas is the sketch's while a form is sketched (slice 8): a tool in hand would never see a click.
        if self.sketching() {
            return Err(t("Finish or cancel the sketch first.").to_string());
        }
        if self.scene.on {
            return Err(t("The tools draw and pick in a plan or an elevation: show one first.").to_string());
        }
        self.tool_down();
        // A dimension tool, Align or Pivot (slice 7) is put down: one tool is in hand at a time.
        self.dims.drop_tools();
        self.tools.view = self.views.shown;
        self.tools.seen = self.selection.items().to_vec();
        self.tools.hand = Some(hand);
        Ok(())
    }

    /// A Modify tool picked from the panel or by its key: in hand, Rotate's centre where the selection is shown; or why it can't be.
    pub fn tool_modify_on(&mut self, tool: Tool) -> Result<(), String> {
        if self.scene.on {
            return Err(tf("{} picks from the view, which {3D} can't do yet: use it in a plan or an elevation.", &[t(tool.label())]));
        }
        if let Some(why) = modify::blocked(&tool, self.selection.items()) {
            return Err(why);
        }
        self.tool_in(Hand::Modify(tool.fresh()))?;
        self.tool_refresh();
        Ok(())
    }

    /// Reference Plane (RP), or Reference Line (`line`): the tool; the selection goes.
    pub fn tool_datum_on(&mut self, line: bool) -> Result<(), String> {
        self.tool_in(Hand::Datum { line, first: None })?;
        self.selection.clear();
        self.tools.seen.clear();
        Ok(())
    }

    /// Measure (ME): the tool; the selection goes.
    pub fn tool_measure_on(&mut self) -> Result<(), String> {
        self.tool_in(Hand::Measure(Measuring::default()))?;
        self.selection.clear();
        self.tools.seen.clear();
        Ok(())
    }

    /// Component (CM): the first nested family's first type in hand; or why there is none.
    pub fn tool_component_on(&mut self) -> Result<(), String> {
        let first = self.family().and_then(|f| create::nested_types(f).into_iter().next());
        let Some((family, type_name)) = first else {
            return Err(t("Component places a family nested in this one: load one first (Load Family).").to_string());
        };
        self.tool_in(Hand::Component { family, type_name })
    }

    /// The family and type Component places, now: another picked from the list.
    pub fn tool_component_is(&mut self, family: &str, type_name: &str) -> bool {
        match &mut self.tools.hand {
            Some(Hand::Component { family: f, type_name: n }) => {
                (*f, *n) = (family.to_string(), type_name.to_string());
                true
            }
            _ => false,
        }
    }

    /// Paste following the pointer, of `clip`.
    pub(super) fn tool_paste_on(&mut self, clip: Clip) -> Result<(), String> {
        self.tool_in(Hand::Paste(Box::new(Pasting { clip })))
    }

    /// The tool in hand starts again where the view it was clicked in is not the one shown, or the selection it saw is not the one held
    /// (a click, Delete): its points are let go. Rotate's centre is found where the selection is shown.
    pub fn tool_refresh(&mut self) {
        let shown = self.views.shown;
        let held = self.selection.items();
        let modifying = matches!(self.tools.hand, Some(Hand::Modify(_)));
        if self.tools.hand.is_some() && (self.tools.view != shown || (modifying && self.tools.seen != held)) {
            self.tools.seen = held.to_vec();
            self.tools.view = shown;
            self.tools.hand = self.tools.hand.take().map(Hand::fresh);
        }
        if matches!(self.tools.hand, Some(Hand::Modify(Tool::Rotate { centre: None, .. }))) {
            let centre = Reading::of(self).and_then(|r| r.centre(&r.shown(self.selection.items())));
            if let Some(Hand::Modify(Tool::Rotate { centre: c, .. })) = self.tools.hand.as_mut() {
                *c = centre;
            }
        }
    }

    /// Escape: a drag or a press given up, else the points of the tool in hand let go, else the tool put down. Whether there was anything.
    pub fn tools_escape(&mut self) -> bool {
        let (moving, pressed) = (self.tools.moving.take().is_some(), self.tools.pressed.take().is_some());
        if moving || pressed {
            return true;
        }
        let Some(hand) = self.tools.hand.take() else { return false };
        self.tools.hand = match hand {
            Hand::Modify(tool) => tool.back().map(Hand::Modify),
            Hand::Datum { line, first: Some(_) } => Some(Hand::Datum { line, first: None }),
            Hand::Measure(mut m) => m.escape().then_some(Hand::Measure(m)),
            _ => None,
        };
        true
    }
}
