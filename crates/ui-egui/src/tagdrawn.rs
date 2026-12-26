//! Tag as You Draw: the kinds a plan tags as they are drawn in it, ticked in a list. One row in a plan's Properties and in View
//! Templates opens it; a template that includes it says it for every plan following it (`Group::Tags`), and those can't change it.

use std::collections::BTreeMap;

use bimcraft_core::graphics::{self, Group};
use bimcraft_core::model::{Id, Model};
use bimcraft_core::tag_drawn::{self, Ticks};
use bimcraft_core::tag_types;
use bimcraft_i18n::msg;
use egui::{Align, Context, Layout, RichText};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::tagtypes::kind_words;

/// What the dialog ticks kinds for: a plan, or a view template in the View Templates dialog, whose draft it writes.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    View(Id),
    Template(String),
}

/// The dialog while it's open: what it is for, what that ticks now, the dialog's draft, the kinds it lists, how many of each have no tag
/// in the plan, and what stopped the last OK.
pub(crate) struct TagDrawnDialog {
    target: Target,
    own: Ticks,
    draft: Ticks,
    kinds: Vec<String>,
    waiting: BTreeMap<String, usize>,
    /// How many of the kinds stand first, over a line: those ticked as it opened, or there to tag.
    first: usize,
    error: Option<String>,
}

/// `kinds` with those `first` says ahead of the rest, and how many they are: the list is longer than the window.
fn ordered(mut kinds: Vec<String>, first: impl Fn(&String) -> bool) -> (Vec<String>, usize) {
    kinds.sort_by_key(|k| !first(k));
    let count = kinds.iter().filter(|k| first(k)).count();
    (kinds, count)
}

/// A kind's words, how many have no tag in a weaker ink after its name.
fn kind_label(ui: &egui::Ui, name: &str, open: usize) -> egui::text::LayoutJob {
    let text = match open {
        0 => name.to_string(),
        n => tf("{} ({} without a tag)", &[name, &n.to_string()]),
    };
    let font = egui::TextStyle::Button.resolve(ui.style());
    let format = |ink| egui::TextFormat::simple(font.clone(), ink);
    let mut job = egui::text::LayoutJob::default();
    let (name, rest) = text.split_at(if text.starts_with(name) { name.len() } else { text.len() });
    job.append(name, 0.0, format(pal().text));
    job.append(rest, 0.0, format(pal().muted));
    job
}

/// The kinds to offer: those a new tag has a type for, components' by the categories of the project's families; and any ticked already.
fn kinds(m: &Model, own: &Ticks) -> Vec<String> {
    let used: Vec<String> = m.families.values().filter_map(|f| tag_types::component_kind(f.category)).collect();
    let has_type = |k: &str| m.tag_defaults.contains_key(k) || m.tag_defaults.contains_key(tag_types::category_of(k));
    let offered = |k: &String| own.contains_key(k) || (has_type(k) && (tag_types::category_of(k) == k || used.contains(k)));
    let mut all: Vec<String> = tag_types::kinds().into_iter().filter(offered).collect();
    all.sort_by_cached_key(|k| kind_words(k, true));
    all
}

/// The kinds `ticks` names, in words: `Doors, Windows`; `None` for none.
pub(crate) fn said(ticks: &Ticks) -> String {
    if ticks.is_empty() {
        return t("None").to_string();
    }
    let mut names: Vec<String> = ticks.keys().map(|k| kind_words(k, true)).collect();
    names.sort();
    names.join(", ")
}

/// What a command's reply says of the tags views placed and took away, for the status line: none when it says nothing of them, or only
/// that the plan in sight, `here`, tagged the one thing just drawn, which shows.
pub(crate) fn told(m: &Model, reply: &Value, here: Option<Id>) -> Option<String> {
    let empty = Vec::new();
    let views = reply["tagged"].as_array().unwrap_or(&empty);
    let placed: usize = views.iter().filter_map(|v| v["tags"].as_array()).map(Vec::len).sum();
    let gone = reply["untagged"].as_u64().unwrap_or(0);
    let shown = here.map(|id| m.plan_source(id)).and_then(|g| m.elements.id(g));
    let elsewhere = views.iter().filter(|v| v["view"].as_u64() != shown).count();
    let mut said = Vec::new();
    if placed > 1 || elsewhere > 0 {
        said.push(match views.len() {
            1 => tf("Tags placed: {}.", &[&placed.to_string()]),
            n => tf("Tags placed: {}, in {} views.", &[&placed.to_string(), &n.to_string()]),
        });
    }
    if gone > 0 {
        said.push(match reply["kept_tags"].as_u64().unwrap_or(0) {
            0 => tf("Tags removed: {}.", &[&gone.to_string()]),
            n => tf("Tags removed: {}. Those you placed or changed stay: {}.", &[&gone.to_string(), &n.to_string()]),
        });
    }
    (!said.is_empty()).then(|| said.join(" "))
}

impl BimApp {
    /// Tag as You Draw for plan `view`: what it ticks now, its template's where that controls it.
    pub(crate) fn open_tag_drawn(&mut self, view: Id) {
        let m = &self.session.model;
        let own = tag_drawn::ticks_of(m, view).cloned().unwrap_or_default();
        let waiting = tag_drawn::waiting(m, view);
        let (kinds, first) = ordered(kinds(m, &own), |k| own.contains_key(k) || waiting.contains_key(k));
        let (target, draft) = (Target::View(view), own.clone());
        self.tag_drawn_dialog = Some(TagDrawnDialog { target, draft, own, kinds, waiting, first, error: None });
    }

    /// Tag as You Draw for view template `name`, which ticks `own` as the View Templates dialog has it.
    pub(crate) fn open_template_tag_drawn(&mut self, name: String, own: Ticks) {
        let (kinds, first) = ordered(kinds(&self.session.model, &own), |k| own.contains_key(k));
        let (target, draft, waiting) = (Target::Template(name), own.clone(), BTreeMap::new());
        self.tag_drawn_dialog = Some(TagDrawnDialog { target, own, draft, kinds, waiting, first, error: None });
    }

    /// Whether the dialog is open on a view template, standing in the View Templates dialog's place.
    pub(crate) fn template_tag_drawn_open(&self) -> bool {
        self.tag_drawn_dialog.as_ref().is_some_and(|d| matches!(d.target, Target::Template(_)))
    }

    /// Tag as You Draw, while it's open: a tick for each kind, with how many a tick would tag now; OK and Apply set them.
    pub(crate) fn tag_drawn_window(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.tag_drawn_dialog.take() else { return };
        let m = std::sync::Arc::clone(&self.session.model);
        let (title, controlled) = match &dialog.target {
            Target::View(view) => (
                m.view_name(*view).unwrap_or("").to_string(),
                graphics::graphics_of(&m, *view).and_then(|g| g.controlled_by(&m, Group::Tags)).map(crate::graphics::controlled_note),
            ),
            Target::Template(name) => (tf("View template {}", &[name]), None),
        };
        let (mut ok, mut apply, mut cancel) = (false, false, false);
        let r = Modal::new(egui::Id::unique("tag-as-you-draw"), t("Tag as You Draw")).icon(crate::icons::Icon::Tag).width(400.0).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(&title);
                    if let Some(note) = &controlled {
                        ui.label(note);
                    }
                    let muted = |s: &str| RichText::new(s).color(pal().muted);
                    ui.label(muted(t("What you draw of these kinds has a tag. Ticking one tags what is there already.")));
                    ui.add_space(6.0);
                    if dialog.kinds.is_empty() {
                        ui.label(t("No kind has a tag type yet. Make one with Edit Type on a tag."));
                    }
                    ui.add_enabled_ui(controlled.is_none(), |ui| {
                        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                            for (i, kind) in dialog.kinds.iter().enumerate() {
                                if i > 0 && i == dialog.first {
                                    ui.separator();
                                }
                                let open = dialog.waiting.get(kind).copied().unwrap_or(0);
                                let label = kind_label(ui, &kind_words(kind, true), open);
                                let mut on = dialog.draft.contains_key(kind);
                                if ui.checkbox(&mut on, label).changed() {
                                    if on {
                                        // Ticked again, it is as it was.
                                        dialog.draft.insert(kind.clone(), dialog.own.get(kind).cloned().flatten());
                                    } else {
                                        dialog.draft.remove(kind);
                                    }
                                }
                            }
                        });
                    });
                    crate::typeprops::error(ui, dialog.error.as_deref());
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                        apply = ui.add_enabled(controlled.is_none() && dialog.draft != dialog.own, egui::Button::new(t("Apply"))).clicked();
                        ok = ui.add_enabled(controlled.is_none(), crate::popup::primary(t("OK"))).clicked();
                    });
                });
            },
        );
        if (ok || apply) && dialog.draft != dialog.own {
            let done = match &dialog.target {
                Target::View(view) => {
                    let done = self.run("graphics", json!({"view": view, "tag_new": dialog.draft})).is_some();
                    dialog.waiting = tag_drawn::waiting(&self.session.model, *view);
                    done
                }
                // A template's: back to the View Templates dialog's draft, sent with its OK.
                Target::Template(name) => {
                    let slot = self.templates_dialog.as_mut().and_then(|td| td.draft(&m, name));
                    slot.map(|slot| slot.graphics.tag_new.clone_from(&dialog.draft)).is_some()
                }
            };
            if done {
                dialog.own.clone_from(&dialog.draft);
                dialog.error = None;
            } else {
                dialog.error = Some(self.status.text.clone());
                ok = false;
            }
        }
        if !(ok || cancel || r.should_close()) {
            self.tag_drawn_dialog = Some(dialog);
        }
    }
}

/// The hint of the row that opens it.
pub(crate) const HINT: &str =
    msg!("The kinds this plan tags: what you draw of them has a tag, and ticking a kind tags what is there already");
