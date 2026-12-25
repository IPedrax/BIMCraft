//! Stair Display: how a plan shows stairs on the level below them, on their own level and on the level above, as each stair's
//! type says (its Floor Plan Display) or as the view says. One row in a plan's Properties and in View Templates opens it; a
//! template that includes it says it for every plan following it (`Group::Stairs`), and those plans can't change it.

use bimcraft_core::graphics::{self, Group};
use bimcraft_core::model::{Id, PlanShow, PlanShows};
use bimcraft_i18n::msg;
use egui::{Align, Context, Layout};
use serde_json::json;

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;

/// What the dialog says the stairs of: a plan view, or a view template in the View Templates dialog, whose draft it writes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    View(Id),
    Template(String),
}

/// The dialog while it's open: what it is for, what that says now, the dialog's draft (none: by each stair's type), and what
/// stopped the last OK.
pub(crate) struct StairDialog {
    target: Target,
    own: Option<PlanShows>,
    draft: Option<PlanShows>,
    error: Option<String>,
}

/// How wide each level's drop-down is, the same for the three: wide enough for the longest way's name.
const WAY_WIDTH: f32 = 250.0;

/// The three rows: what each says of, its key in `stair_display`, and its name.
const LEVELS: [(&str, &str); 3] = [
    ("below", msg!("Stairs on the Level Below")),
    ("same", msg!("Stairs on Their Own Level")),
    ("above", msg!("Stairs on the Level Above")),
];

/// The way `shows` has for row `i` of [`LEVELS`].
fn way(shows: &PlanShows, i: usize) -> PlanShow {
    match i {
        0 => shows.below,
        1 => shows.same,
        _ => shows.above,
    }
}

fn set_way(shows: &mut PlanShows, i: usize, w: PlanShow) {
    match i {
        0 => shows.below = w,
        1 => shows.same = w,
        _ => shows.above = w,
    }
}

impl BimApp {
    /// Stair Display for plan `view`: what it shows now, its template's where that controls it.
    pub(crate) fn open_stair_display(&mut self, view: Id) {
        let m = &self.session.model;
        let own = graphics::graphics_of(m, view).and_then(|g| g.resolved(m).stairs);
        self.stair_dialog = Some(StairDialog { target: Target::View(view), own, draft: own, error: None });
    }

    /// Stair Display for view template `name`, which says `own` as the View Templates dialog has it.
    pub(crate) fn open_template_stair_display(&mut self, name: String, own: Option<PlanShows>) {
        self.stair_dialog = Some(StairDialog { target: Target::Template(name), own, draft: own, error: None });
    }

    /// Whether the dialog is open on a view template, standing in the View Templates dialog's place.
    pub(crate) fn template_stairs_open(&self) -> bool {
        self.stair_dialog.as_ref().is_some_and(|d| matches!(d.target, Target::Template(_)))
    }

    /// The view template that says how plan `view` shows stairs, as a note to show: none where the view says it itself.
    pub(crate) fn stairs_controlled(&self, view: Id) -> Option<String> {
        let m = &self.session.model;
        graphics::graphics_of(m, view).and_then(|g| g.controlled_by(m, Group::Stairs)).map(crate::graphics::controlled_note)
    }

    /// Stair Display, while it's open: By Type, or the way stairs show on each of the three levels; OK and Apply set it.
    pub(crate) fn stair_display_window(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.stair_dialog.take() else { return };
        let (title, controlled) = match &dialog.target {
            Target::View(view) => (self.session.model.view_name(*view).unwrap_or("").to_string(), self.stairs_controlled(*view)),
            Target::Template(name) => (tf("View template {}", &[name]), None),
        };
        let ways = crate::stairtype::plan_ways();
        let (mut ok, mut apply, mut cancel) = (false, false, false);
        let r = Modal::new(egui::Id::unique("stair-display"), t("Stair Display")).icon(crate::icons::Icon::Stair).width(460.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(&title);
                    if let Some(note) = &controlled {
                        ui.label(note);
                    }
                    ui.add_enabled_ui(controlled.is_none(), |ui| {
                        let mut by_type = dialog.draft.is_none();
                        let tip = t("Each stair as its type's Floor Plan Display says");
                        if ui.checkbox(&mut by_type, t("By Type")).on_hover_text(tip).changed() {
                            // Leaving By Type starts from what the view had, else as the usual type has it.
                            dialog.draft = if by_type { None } else { Some(dialog.own.unwrap_or_default()) };
                        }
                        let shown = dialog.draft.unwrap_or_default();
                        crate::properties::grid(ui, "stair-display-grid", |ui| {
                            for (i, (key, label)) in LEVELS.into_iter().enumerate() {
                                let l = ui.label(t(label));
                                let now = way(&shown, i);
                                let said = ways.iter().find(|(w, _)| *w == now).map_or("", |(_, s)| *s);
                                let said = if by_type { t("By Type").to_string() } else { t(said).to_string() };
                                ui.add_enabled_ui(!by_type, |ui| {
                                    egui::ComboBox::from_id_salt(("stair-display", key))
                                        .selected_text(said)
                                        .width(WAY_WIDTH)
                                        .show_ui(ui, |ui| {
                                            for (w, name) in &ways {
                                                if ui.selectable_label(now == *w, t(name)).clicked()
                                                    && let Some(d) = dialog.draft.as_mut()
                                                {
                                                    set_way(d, i, *w);
                                                }
                                            }
                                        })
                                        .response
                                        .labelled_by(l.id);
                                });
                                ui.end_row();
                            }
                        });
                    });
                    crate::typeprops::error(ui, dialog.error.as_deref());
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.add_enabled(controlled.is_none() && dialog.draft != dialog.own, egui::Button::new(t("Apply"))).clicked();
                        ok = ui.add_enabled(controlled.is_none(), egui::Button::new(t("OK"))).clicked();
                    });
                });
            },
        );
        if (ok || apply) && dialog.draft != dialog.own {
            let done = match &dialog.target {
                Target::View(view) => {
                    let p = match dialog.draft {
                        None => json!({"view": view, "by_type": true}),
                        Some(w) => json!({"view": view, "below": w.below, "same": w.same, "above": w.above}),
                    };
                    self.run("stair_display", p).is_some()
                }
                // A template's: back to the View Templates dialog's draft, sent with its OK.
                Target::Template(name) => {
                    let model = std::sync::Arc::clone(&self.session.model);
                    let slot = self.templates_dialog.as_mut().and_then(|td| td.draft(&model, name));
                    slot.map(|slot| slot.graphics.stairs = dialog.draft).is_some()
                }
            };
            if done {
                dialog.own = dialog.draft;
                dialog.error = None;
            } else {
                dialog.error = Some(self.status.text.clone());
                ok = false;
            }
        }
        if !(ok || cancel || r.should_close()) {
            self.stair_dialog = Some(dialog);
        }
    }
}
