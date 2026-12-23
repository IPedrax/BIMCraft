//! The one profile picker: every tool that takes a profile lists the project's profiles through [`Profiles`], so each shows
//! the same list in the same order, any profile for any tool (`bimcraft_core::family::profile::choices`). A profile is shown
//! as `Family : Type`, and a pick is the family and type it was listed from, never the label split again, so a name may hold
//! the separator. Three places a profile is picked, one widget each: a tool's Options Bar ([`Profiles::bar`]), a row of a
//! type's or a part's properties ([`Profiles::row`]) and a placed piece's type selector in Properties ([`Profiles::card`]).

use crate::Icon;
use crate::lang::t;
use crate::properties::{combo, selector_card};
use bimcraft_core::family::profile::{self, Choice};
use bimcraft_core::model::{Id, Model};
use egui::{ComboBox, Id as UiId, Ui};

/// How wide the Options Bar's drop-down is: a long name is cut on the button, and shown whole in its list and under the
/// pointer.
const BAR: f32 = 160.0;

/// The project's profiles as every tool lists them.
pub(crate) struct Profiles {
    all: Vec<Choice>,
    labels: Vec<String>,
}

impl Profiles {
    pub(crate) fn of(m: &Model) -> Self {
        let all = profile::choices(m);
        let labels = all.iter().map(Choice::label).collect();
        Self { all, labels }
    }

    /// The first listed: what a tool places before one is picked.
    pub(crate) fn first(&self) -> Option<&Choice> {
        self.all.first()
    }

    /// Whether the project still has `c`.
    pub(crate) fn has(&self, c: &Choice) -> bool {
        self.all.contains(c)
    }

    /// The profile listed as `label`.
    fn named(&self, label: &str) -> Option<&Choice> {
        self.labels.iter().position(|l| l == label).and_then(|i| self.all.get(i))
    }

    /// A tool's Options Bar: `Profile:` and the list, showing `now`. The profile picked, when another is.
    pub(crate) fn bar(&self, ui: &mut Ui, salt: &str, now: Option<&Choice>) -> Option<Choice> {
        let l = ui.label(t("Profile:"));
        let shown = now.map_or_else(|| t("none in the project").to_string(), Choice::label);
        let mut picked = None;
        let c = ComboBox::from_id_salt(salt).selected_text(shown.as_str()).width(BAR).truncate().show_ui(ui, |ui| {
            // Real profiles have long names: the list is as wide as they are.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            for (c, label) in self.all.iter().zip(&self.labels) {
                let on = now == Some(c);
                if ui.selectable_label(on, label).clicked() && !on {
                    picked = Some(c.clone());
                }
            }
        });
        c.response.labelled_by(l.id).on_hover_text(shown);
        picked
    }

    /// The value of a properties row named by `label`: the list, showing `now`, under `none` where the row may have no
    /// profile (a mullion's rectangle, a rail's own shape). What was picked, when it isn't what is shown: a profile, or none.
    pub(crate) fn row(
        &self,
        ui: &mut Ui,
        salt: (Id, &str),
        label: UiId,
        now: Option<&Choice>,
        none: Option<&str>,
    ) -> Option<Option<Choice>> {
        let options: Vec<String> = none.iter().map(|n| n.to_string()).chain(self.labels.iter().cloned()).collect();
        let shown = now.map_or_else(|| none.unwrap_or_default().to_string(), Choice::label);
        let picked = combo(ui, salt, label, &shown, &options)?;
        if now.is_some() && none == Some(picked.as_str()) { Some(None) } else { self.named(&picked).cloned().map(Some) }
    }

    /// A placed piece's type selector in Properties, `top` over the profile it has. The profile picked, when another is.
    pub(crate) fn card(&self, ui: &mut Ui, icon: Icon, top: &str, now: &Choice) -> Option<Choice> {
        selector_card(ui, icon, top, &now.label(), &self.labels).and_then(|label| self.named(&label).cloned())
    }
}
