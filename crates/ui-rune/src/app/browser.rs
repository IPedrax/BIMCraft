//! The Project Browser's handlers on `App`: a press on a row (a view opens, or several are picked together; a type opens its Type
//! Properties; a linked model is selected), the tab, and the right-click menu with what its items do. What the browser lists, and the
//! search, are `views.rs`; the elements are `ui/browser.rs`.

use bimcraft_core::ids::Id;
use rune::{Key, KeyEvent, Mods, Tx};
use serde_json::json;

use super::App;
use crate::context::{self, Action, Item};
use crate::lang::{t, tf};
use crate::typeprops::TypeKey;
use crate::views::{self, Entry, Pick, Tab, Target, ViewKind};

/// How a browser key moves the keyboard cursor over the rows that are visible now.
enum BrowserMove {
    Up,
    Down,
    Home,
    End,
}

impl App {
    /// The text typed in the browser's search.
    pub fn views_find_text(&self) -> &str {
        &self.views_find.text
    }

    pub fn set_browser_tab(&mut self, tab: Tab) {
        self.views.set_tab(tab);
    }

    /// Whether keyboard focus is anywhere in the Project Browser.
    pub fn browser_focused(&self) -> bool {
        self.views.focus
    }

    /// Notes that focus entered or left the browser, so the browser owns the keys and its highlight while it has them.
    pub fn browser_set_focus(&mut self, within: bool) {
        self.views.set_focus(within);
    }

    /// Marks the row clicked as the browser's cursor and gives the browser focus, as a click on any list row does.
    pub fn browser_click(&mut self, key: &str) {
        self.views.set_cursor(key);
    }

    /// Whether a manual tool is in hand, so Enter belongs to the tool and not to the browser.
    pub fn browser_manual_tool(&self) -> bool {
        self.tool.is_some() || self.framing.outline.is_some() || self.framing.place.is_some()
    }

    fn browser_rows(&self) -> Vec<Entry> {
        self.views.visible_rows(&self.views_find.text)
    }

    /// Opens the row under the cursor through its own press action. False when no visible row is under the cursor.
    pub fn browser_open_cursor(&mut self) -> bool {
        let rows = self.browser_rows();
        let Some(entry) = self.views.cursor.as_deref().and_then(|key| rows.iter().find(|e| e.key == key).cloned()) else {
            return false;
        };
        self.press_row(&entry.pick, entry.kind, false, false);
        true
    }

    fn browser_move_to(&mut self, rows: &[Entry], to: BrowserMove, current: Option<&str>) -> Option<String> {
        let last = rows.len().checked_sub(1)?;
        let at = |key: Option<&str>| key.and_then(|key| rows.iter().position(|e| e.key == key));
        let at = at(current).or_else(|| at(self.views.cursor.as_deref()));
        let index = match to {
            BrowserMove::Up => match at {
                Some(i) if i > 0 => i - 1,
                Some(i) => i,
                None => last,
            },
            BrowserMove::Down => match at {
                Some(i) if i < last => i + 1,
                Some(i) => i,
                None => 0,
            },
            BrowserMove::Home => 0,
            BrowserMove::End => last,
        };
        let entry = rows.get(index)?.clone();
        self.views.cursor_pick(&entry);
        Some(entry.key)
    }

    /// The Project Browser's keys: arrows and Home/End move the cursor over the rows that are visible now; Enter opens the
    /// cursor's row through the same press a click makes. A field, a dialog or a manual tool keeps its own keys.
    pub fn browser_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.mods != Mods::default() || tx.text_focused() {
            return false;
        }
        if !matches!(key.key, Key::Up | Key::Down | Key::Home | Key::End | Key::Enter) {
            return false;
        }
        let rows = self.browser_rows();
        let focused = tx.focused();
        let focused_row = focused.and_then(|k| rows.iter().find(|e| e.key == k).cloned());
        // A focused control that is not a browser row (a dialog's, a tab's or a group's key) keeps its keys.
        if focused.is_some() && focused_row.is_none() {
            return false;
        }
        if !self.views.focus && focused_row.is_none() && !tx.focus_within("browser") {
            return false;
        }
        if key.key == Key::Enter {
            if self.browser_manual_tool() {
                return false;
            }
            let cursor_row = self.views.cursor.as_deref().and_then(|k| rows.iter().find(|e| e.key == k).cloned());
            let entry = if self.views.focus { cursor_row.or(focused_row) } else { focused_row.or(cursor_row) };
            let Some(entry) = entry else { return false };
            self.views.cursor_pick(&entry);
            tx.focus(entry.key.clone(), true);
            self.press_row(&entry.pick, entry.kind, false, false);
            return true;
        }
        let to = match key.key {
            Key::Up => BrowserMove::Up,
            Key::Down => BrowserMove::Down,
            Key::Home => BrowserMove::Home,
            Key::End => BrowserMove::End,
            _ => return false,
        };
        let current = focused_row.as_ref().map(|e| e.key.clone()).or_else(|| self.views.cursor.clone());
        let Some(next) = self.browser_move_to(&rows, to, current.as_deref()) else { return false };
        tx.focus(next.clone(), true);
        tx.scroll_into_view(next);
        true
    }

    /// A press on a row of the browser, with what was held. A view opens, and is the one picked; with Ctrl or Shift held views are picked
    /// together instead, and none opens. A type of a family opens its Type Properties; a linked model is selected.
    pub fn press_row(&mut self, pick: &Pick, kind: ViewKind, shift: bool, ctrl: bool) {
        self.views.cursor_for(pick, kind);
        match pick {
            Pick::Open if shift || ctrl => {
                let order = self.views.order(&self.views_find.text);
                self.views.pick(kind, shift, ctrl, &order, self.view);
            }
            Pick::Open => {
                self.views.pick_one(kind);
                self.open_view(kind);
            }
            Pick::Type(category, name) => {
                self.open_type(TypeKey { category: category.clone(), name: name.clone() });
            }
            Pick::Select(id) => self.select(vec![*id]),
        }
    }

    /// A right click at window point `x`, `y` over `target` opens the browser's menu there; the plan's menu closes.
    pub fn open_browser_menu(&mut self, target: Target, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.close_menu();
            self.views.menu = Some((x, y, target));
            self.views.rev += 1;
        }
    }

    pub fn close_browser_menu(&mut self) {
        if self.views.menu.take().is_some() {
            self.views.rev += 1;
        }
    }

    /// What the browser's menu offers over what the click was on.
    pub fn browser_menu_items(&self) -> Vec<Vec<Item>> {
        match &self.views.menu {
            Some((_, _, target)) => {
                let mut groups = context::browser_items(&self.session.model, target);
                // A plan can go under the plan on screen, and that plan's underlay can be taken off: before the folding items.
                if let Target::View(kind @ ViewKind::Plan(_)) = target {
                    let item = |action, enabled| Item { action, enabled };
                    let at = groups.len().saturating_sub(1);
                    groups.insert(
                        at,
                        vec![item(Action::ShowAsUnderlay, self.can_underlay(*kind)), item(Action::RemoveUnderlay, self.has_underlay())],
                    );
                }
                groups
            }
            None => Vec::new(),
        }
    }

    /// Does what an item of the browser's menu says, to what the click was over, and closes the menu.
    pub(super) fn act_browser(&mut self, action: Action) {
        let Some((_, _, target)) = self.views.menu.take() else { return };
        self.views.rev += 1;
        match (action, target) {
            (Action::ExpandAll, _) => self.views.fold_all(false),
            (Action::CollapseAll, _) => self.views.fold_all(true),
            (Action::Duplicate, Target::View(kind)) => self.duplicate_view(kind, "duplicate"),
            (Action::DuplicateDetailing, Target::View(kind)) => self.duplicate_view(kind, "detailing"),
            (Action::DuplicateDependent, Target::View(kind)) => self.duplicate_view(kind, "dependent"),
            (Action::DeleteView, Target::View(kind)) => {
                if let Some(id) = views::element_id(&self.session.model, kind) {
                    self.run("delete", &json!({"ids": [id]}));
                }
            }
            (Action::CreatePrintSet, Target::View(kind)) => self.create_print_set(kind),
            (Action::ShowAsUnderlay, Target::View(kind)) => {
                if let Some(source) = views::element_id(&self.session.model, kind) {
                    self.show_as_underlay(source);
                }
            }
            (Action::RemoveUnderlay, _) => {
                self.remove_underlay();
            }
            (Action::EditType, Target::Type(category, name)) => {
                self.open_type(TypeKey { category, name });
            }
            (Action::DeleteType, Target::Type(category, name)) => {
                self.run("delete_type", &json!({"category": category, "type": name}));
            }
            (Action::NewFramingSystemType, Target::Group(_)) => {
                self.open_command("type");
            }
            (Action::ReloadLink, Target::Link(id)) => {
                self.run("reload", &json!({"id": id}));
            }
            (Action::RemoveLink, Target::Link(id)) => {
                self.run("delete", &json!({"ids": [id]}));
            }
            _ => {}
        }
    }

    /// A new plan view of a plan, in a mode of the command's (`duplicate`, `detailing`, `dependent`), opened when it is made.
    fn duplicate_view(&mut self, kind: ViewKind, mode: &str) {
        let Some(id) = views::element_id(&self.session.model, kind) else { return };
        match self.exec("duplicate_view", &json!({"view": id, "mode": mode})) {
            Ok(reply) => {
                self.message = None;
                self.settle();
                if let Some(new) = reply["id"].as_u64() {
                    self.open_view(ViewKind::Plan(new));
                }
            }
            Err(why) => self.message = Some(why),
        }
    }

    /// A print set of the views picked together (when the click was over one of them), else of the one it was over. Named `Print Set n`.
    fn create_print_set(&mut self, kind: ViewKind) {
        let picked = if self.views.picked.len() > 1 && self.views.picked.contains(&kind) { self.views.picked.clone() } else { vec![kind] };
        let mut ids: Vec<Id> = Vec::new();
        for k in picked {
            if let Some(id) = views::element_id(&self.session.model, k)
                && !ids.contains(&id)
            {
                ids.push(id);
            }
        }
        if ids.is_empty() {
            self.message = Some(t("None of these can be printed yet.").to_string());
            return;
        }
        let sets = &self.session.model.print_sets;
        let name = (1..).map(|n| tf("Print Set {}", &[&n.to_string()])).find(|n| !sets.contains_key(n)).unwrap_or_default();
        self.run("print_set", &json!({"name": name, "views": ids}));
    }
}

#[cfg(test)]
mod tests;
