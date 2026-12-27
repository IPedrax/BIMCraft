//! Filter on the selection (egui's `filter.rs`, the core's `selection.rs`): what is selected, counted by category or by any parameter every
//! selected element has, each value checked to keep or cleared to leave out. OK keeps what is checked selected. Nothing here changes the
//! project: the selection is the window's, so OK goes through the [`Host`].

use std::collections::BTreeSet;

use bimcraft_core::ids::Id;
use bimcraft_core::model::Model;
use bimcraft_core::selection::{self, CATEGORY, Group};
use rune::TextEdit;

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};
use crate::props::names::category;

/// The most values listed: a parameter that is different on every element of a big selection is no list to read.
const MAX_ROWS: usize = 500;

/// A value as the list shows it: a category by its name, nothing as `(none)`.
fn shown(by: &str, value: &str) -> String {
    match (by, value) {
        (_, "") => t("(none)").to_string(),
        (CATEGORY, c) => category(c, true),
        (_, v) => v.to_string(),
    }
}

pub struct Subset {
    ids: Vec<Id>,
    by: String,
    fields: Vec<String>,
    groups: Vec<Group>,
    off: BTreeSet<String>,
}

impl Subset {
    /// The filter on the selection, by category. Why not, in words, when nothing is selected.
    pub fn open(m: &Model, selection: &[Id]) -> Result<Subset, String> {
        if selection.is_empty() {
            return Err(t("Select the elements to filter first").to_string());
        }
        let ids = selection.to_vec();
        let fields = selection::common(m, &ids).into_iter().map(|(name, _)| name).collect();
        let groups = selection::groups(m, &ids, CATEGORY);
        Ok(Subset { ids, by: CATEGORY.into(), fields, groups, off: BTreeSet::new() })
    }

    fn kept_values(&self) -> Vec<String> {
        self.groups.iter().map(|g| g.value.clone()).filter(|v| !self.off.contains(v)).collect()
    }

    /// How many elements the checked values hold.
    fn kept_count(&self) -> usize {
        self.groups.iter().filter(|g| !self.off.contains(&g.value)).map(|g| g.ids.len()).sum()
    }
}

impl Discipline for Subset {
    fn title(&self) -> String {
        t("Filter").to_string()
    }

    fn about(&self) -> String {
        t("Check what stays selected; OK leaves just that.").to_string()
    }

    fn width(&self) -> f32 {
        420.0
    }

    fn sections(&self) -> Vec<Section> {
        let by = vec![Cell::text(t("Filter by:"), 100.0), Cell::Pick { pick: 0, width: 220.0 }];
        let head = vec![Cell::head(t(if self.by == CATEGORY { "Category" } else { "Value" }), 280.0), Cell::head(t("Count"), 60.0)];
        let mut rows = vec![head];
        for (i, g) in self.groups.iter().enumerate().take(MAX_ROWS) {
            let on = !self.off.contains(&g.value);
            rows.push(vec![
                Cell::Check { action: "keep", arg: i, label: shown(&self.by, &g.value), on, enabled: true },
                Cell::text(g.ids.len().to_string(), 60.0),
            ]);
        }
        let buttons = vec![Cell::button("all", 0, t("Check All"), true), Cell::button("none", 0, t("Check None"), true)];
        let total = vec![Cell::text(tf("Total selected items: {}", &[&self.kept_count().to_string()]), 300.0)];
        vec![Section::new("", vec![by]), Section::new("", rows), Section::new("", vec![buttons, total])]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        (pick == 0).then(|| Choice {
            name: t("Filter by:").to_string(),
            options: self.fields.iter().map(|f| t(f).to_string()).collect(),
            current: self.fields.iter().position(|f| *f == self.by),
        })
    }

    /// Another parameter: its values, all checked.
    fn choose(&mut self, _pick: usize, option: usize, host: &mut dyn Host) {
        let Some(by) = self.fields.get(option).filter(|f| **f != self.by).cloned() else { return };
        self.groups = selection::groups(host.model(), &self.ids, &by);
        self.by = by;
        self.off.clear();
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "keep" => {
                if let Some(g) = self.groups.get(arg)
                    && !self.off.remove(&g.value)
                {
                    self.off.insert(g.value.clone());
                }
            }
            "all" => self.off.clear(),
            "none" => self.off = self.groups.iter().map(|g| g.value.clone()).collect(),
            "ok" => {
                let kept = selection::kept(host.model(), &self.ids, &self.by, &self.kept_values());
                host.keep_selected(kept);
                return Outcome::Close;
            }
            "cancel" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("cancel", t("Cancel"), false), Foot::new("ok", t("OK"), true)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;

    /// The ids of the two categories the sample house has most of, and how many of the first: a filter by category tells them apart.
    fn two_categories(app: &App) -> (Vec<Id>, usize) {
        let m = &app.session.model;
        let mut by: std::collections::BTreeMap<&str, Vec<Id>> = std::collections::BTreeMap::new();
        for id in m.elements.keys().copied() {
            if let Some(e) = m.elements.get(id) {
                by.entry(bimcraft_core::graphics::named_category(m, e)).or_default().push(id);
            }
        }
        let mut lists: Vec<Vec<Id>> = by.into_values().collect();
        lists.sort_by_key(|l| std::cmp::Reverse(l.len()));
        let first = lists.first().map_or(0, Vec::len);
        (lists.into_iter().take(2).flatten().collect(), first)
    }

    #[test]
    fn nothing_selected_is_no_filter_and_says_why() {
        let mut app = App::sample();
        assert!(!app.open_discipline(Kind::SelectionFilter));
        assert!(app.message.as_deref().is_some_and(|m| m.contains("Select")), "{:?}", app.message);
    }

    #[test]
    fn ok_keeps_what_is_checked_selected_and_check_none_then_all_is_the_whole_selection() {
        let mut app = App::sample();
        let (ids, first) = two_categories(&app);
        assert!(first > 0 && first < ids.len(), "the sample has two categories");
        app.select(ids.clone());
        assert!(app.open_discipline(Kind::SelectionFilter));
        let groups = app.dialogs.discipline.as_ref().map(|o| o.dialog.sections()[1].rows.len());
        assert_eq!(groups, Some(1 + 2), "a heading, then a row for each category");
        // The first row is the first value in natural order; its check box clears it.
        app.discipline_press("keep", 0);
        app.discipline_press("ok", 0);
        assert!(app.dialogs.discipline.is_none(), "OK closes it");
        assert!(!app.selection.is_empty() && app.selection.len() < ids.len(), "one category left: {}", app.selection.len());

        app.select(ids.clone());
        app.open_discipline(Kind::SelectionFilter);
        app.discipline_press("none", 0);
        app.discipline_press("all", 0);
        app.discipline_press("ok", 0);
        assert_eq!(app.selection.len(), ids.len());

        app.open_discipline(Kind::SelectionFilter);
        app.discipline_press("none", 0);
        app.discipline_press("cancel", 0);
        assert_eq!(app.selection.len(), ids.len(), "Cancel leaves the selection as it was");
    }

    #[test]
    fn another_parameter_lists_its_values_all_checked() {
        let mut app = App::sample();
        // One category, so the parameters its elements share are listed (two categories may share only their category).
        let (both, first) = two_categories(&app);
        app.select(both.into_iter().take(first).collect());
        app.open_discipline(Kind::SelectionFilter);
        app.discipline_press("none", 0);
        let options = app.dialogs.discipline.as_ref().and_then(|o| o.dialog.choice(0)).map_or(0, |c| c.options.len());
        assert!(options > 1, "Category and the parameters its elements share");
        app.discipline_choose(0, 1);
        let open = app.dialogs.discipline.as_ref().expect("still open");
        assert_eq!(open.dialog.choice(0).and_then(|c| c.current), Some(1));
        let rows = &open.dialog.sections()[1].rows;
        assert!(rows.len() >= 2, "a heading and at least one value");
        app.discipline_choose(0, 99);
    }
}
