//! PyAddins in the window: the ribbon's PyAddins tab (the Player, Python and New Script, and a button for each button the folder keeps, a script run
//! with the inputs it keeps) and what pressing one does. The dialog is `discipline/pyaddins.rs`; a button opens it with its script already running, so the
//! run is the dialog's (polled each frame, one undo step, Stop in the dialog). A child of `app` so it reaches the private fields.

use std::collections::BTreeMap;

use bimcraft_plugin::{RibbonCommand, RibbonPanel, RibbonTab};
use bimcraft_pyaddins::{Button, Store};

use super::App;
use super::discipline::Open;
use crate::discipline::Discipline;
use crate::discipline::pyaddins::PyAddins;
use crate::lang::{t, tf};

/// The PyAddins tab of the ribbon: the window's own buttons, then the folder's buttons in panels, in the order the panels first come.
pub(super) fn tab_of(buttons: &[Button]) -> RibbonTab {
    let own = |id: &str, label: &str, order: i64| RibbonCommand { id: format!("pyaddin:{id}"), label: t(label).to_string(), order };
    let mut panels = vec![RibbonPanel {
        name: t("Scripts").to_string(),
        commands: vec![own("player", "Player", 0), own("python", "Python", 1), own("new", "New Script", 2)],
    }];
    let mut by_panel: BTreeMap<&str, usize> = BTreeMap::new();
    for b in buttons {
        let at = *by_panel.entry(b.panel.as_str()).or_insert_with(|| {
            panels.push(RibbonPanel { name: b.panel.clone(), commands: Vec::new() });
            panels.len() - 1
        });
        let order = panels[at].commands.len() as i64;
        panels[at].commands.push(RibbonCommand { id: format!("pyaddin:run:{}", b.label), label: b.label.clone(), order });
    }
    RibbonTab { name: Some(t("PyAddins").to_string()), panels }
}

impl App {
    /// Puts the PyAddins folder in place and reads its buttons. None: no folder, and no buttons.
    pub fn use_pyaddins(&mut self, store: Option<Store>) {
        self.pyaddin_store = store;
        self.reload_pyaddin_buttons();
    }

    /// The folder's buttons read again, and the ribbon made again.
    pub fn reload_pyaddin_buttons(&mut self) {
        self.pyaddin_buttons = self.pyaddin_store.as_ref().map(Store::buttons).unwrap_or_default();
        self.make_tabs();
    }

    /// What a button of the PyAddins tab does, by what comes after `pyaddin:` in its id: `player`, `python` and `new` open the dialog on that page,
    /// and `run:<label>` runs the button of that label.
    pub(super) fn press_pyaddin(&mut self, what: &str) -> bool {
        match what {
            "player" => self.open_pyaddins(None),
            "python" => self.open_pyaddins(Some("python")),
            "new" => self.open_pyaddins(Some("new")),
            other => match other.strip_prefix("run:") {
                Some(label) => self.run_pyaddin_button(label),
                None => false,
            },
        }
    }

    /// Opens the Player, on the page `first` presses a button for (New Script, the Python settings), the samples put in the folder once.
    fn open_pyaddins(&mut self, first: Option<&str>) -> bool {
        if let Some(store) = &self.pyaddin_store {
            store.seed();
        }
        self.close_menu();
        self.dialogs.clear();
        let mut dialog = Box::new(PyAddins::open(self.pyaddin_store.clone(), &self.session.model));
        if let Some(action) = first {
            dialog.press(action, 0, self);
        }
        self.dialogs.discipline = Some(Open { dialog, open: None });
        true
    }

    /// Runs the script of the button labelled `label` with the inputs it keeps: the Player opens on it, already running.
    pub fn run_pyaddin_button(&mut self, label: &str) -> bool {
        let Some(button) = self.pyaddin_buttons.iter().find(|b| b.label == label).cloned() else {
            self.message = Some(tf("There is no button {}", &[label]));
            return false;
        };
        self.close_menu();
        self.dialogs.clear();
        let mut dialog = Box::new(PyAddins::open(self.pyaddin_store.clone(), &self.session.model));
        dialog.run_button(&button.script, &button.inputs, self);
        self.dialogs.discipline = Some(Open { dialog, open: None });
        true
    }
}

#[cfg(test)]
#[path = "pyaddins_tests.rs"]
mod tests;
