//! Favorite parameters: those the user ticked for a category, which Properties lists first, in a group of their own. They are the
//! user's, kept in the settings by the parameters' names, so a project without one just doesn't list it
//! ([the desktop](../../../docs/areas/desktop.md#favorite-parameters)).

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_i18n::msg;
use egui::{Response, Role, TextWrapMode, Ui, WidgetInfo};
use serde_json::Value;

use crate::BimApp;
use crate::lang::{t, tf};
use crate::properties::group_header;

/// Each category's favorites, by their names in English or as the project names them.
pub type Favorites = BTreeMap<String, BTreeSet<String>>;

/// The most favorites a category keeps, and the longest name.
const MOST: usize = 500;

/// The favorites' group in Properties.
const GROUP: &str = msg!("Favorites");

/// Which rows Properties is drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Rows {
    /// Every one, where the category has no favorites.
    #[default]
    All,
    /// Every one with a box to tick before it: the star is on.
    Pick,
    /// The favorites, at the top.
    Favorites,
    /// The rest, under their own headings.
    Others,
}

/// Which rows a pass over Properties draws, as its groups ask it before they draw a heading.
pub(crate) struct Filter {
    pub(crate) rows: Rows,
    names: BTreeSet<String>,
}

impl Filter {
    pub(crate) fn lists(&self, name: &str) -> bool {
        match self.rows {
            Rows::All | Rows::Pick => true,
            Rows::Favorites => self.names.contains(name),
            Rows::Others => !self.names.contains(name),
        }
    }

    /// Whether only the favorites are drawn: under their one heading, not each group's.
    pub(crate) fn favorites(&self) -> bool {
        self.rows == Rows::Favorites
    }

    /// Whether the rows of `names` all stand with the favorites, so their group has nothing left to head.
    pub(crate) fn took<'a>(&self, mut names: impl Iterator<Item = &'a str>) -> bool {
        self.rows == Rows::Others && names.any(|n| self.names.contains(n))
    }
}

/// Favorites as the settings file holds them, what isn't a name left out.
pub(crate) fn read(v: &Value) -> Option<Favorites> {
    let names = |v: &Value| -> BTreeSet<String> {
        let list = v.as_array().into_iter().flatten().filter_map(Value::as_str);
        list.filter(|n| !n.is_empty() && n.len() <= MOST).take(MOST).map(String::from).collect()
    };
    let all = v.as_object()?.iter().take(MOST).map(|(c, v)| (c.clone(), names(v)));
    Some(all.filter(|(_, n)| !n.is_empty()).collect())
}

impl BimApp {
    /// The filter of the pass being drawn.
    pub(crate) fn rows_filter(&self) -> Filter {
        let names = match self.rows_drawn {
            Rows::All | Rows::Pick => BTreeSet::new(),
            Rows::Favorites | Rows::Others => self.favorite_parameters.get(&self.rows_category).cloned().unwrap_or_default(),
        };
        Filter { rows: self.rows_drawn, names }
    }

    /// Begins Properties' rows for `category`: whether its favorites come first, in a pass of their own.
    pub(crate) fn begin_rows(&mut self, category: &str) -> bool {
        self.rows_category = category.to_string();
        self.favorites_headed = false;
        let some = self.favorite_parameters.get(category).is_some_and(|n| !n.is_empty());
        self.rows_drawn = match (self.picking_favorites, some) {
            (true, _) => Rows::Pick,
            (false, true) => Rows::Favorites,
            (false, false) => Rows::All,
        };
        self.rows_drawn == Rows::Favorites
    }

    /// The Favorites heading, drawn before the first favorite there is: whether the group is open.
    pub(crate) fn favorites_open(&mut self, ui: &mut Ui) -> bool {
        if !std::mem::replace(&mut self.favorites_headed, true) {
            let open = !self.collapsed.contains(GROUP);
            if group_header(ui, t(GROUP), open) && !self.collapsed.remove(GROUP) {
                self.collapsed.insert(GROUP);
            }
        }
        !self.collapsed.contains(GROUP)
    }

    /// Row `name`'s label, as `add` draws it, after the box that makes it a favorite while the star is on.
    pub(crate) fn row_label(&mut self, ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> Response) -> Response {
        if self.rows_drawn != Rows::Pick {
            return add(ui);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.style_mut().wrap_mode = Some(TextWrapMode::Wrap);
            let mut on = self.favorite_parameters.get(&self.rows_category).is_some_and(|n| n.contains(name));
            let r = ui.checkbox(&mut on, "");
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, tf("Favorite: {}", &[t(name)])));
            if r.changed() {
                let names = self.favorite_parameters.entry(self.rows_category.clone()).or_default();
                if on && names.len() < MOST {
                    names.insert(name.to_string());
                } else {
                    names.remove(name);
                }
                if names.is_empty() {
                    self.favorite_parameters.remove(&self.rows_category);
                }
            }
            add(ui)
        })
        .inner
    }
}
