//! Manage > Keynotes: where the project's keynotes come from (its own, or a linked project's), the list of them, writing and
//! changing one, giving one to what's selected, and syncing a link's with its file. It stays open beside the views, so the
//! selection can change under it. The logic is the core's (`bimcraft_core::classification::keynote_links`).

use std::sync::Arc;

use bimcraft_core::classification::keynote_links::{self as links, Change, Source};
use bimcraft_core::ids::Guid;
use bimcraft_i18n::msg;
use egui::{
    Align, Button, Color32, ComboBox, Context, CursorIcon, Frame, Layout, RichText, Role, ScrollArea, Sense, Stroke, TextEdit, Ui,
    WidgetInfo, vec2,
};
use serde_json::{Value, json};

use crate::BimApp;
use crate::lang::{t, tf};
use crate::style::pal;

/// How tall the list of keynotes is.
const LIST_HEIGHT: f32 = 280.0;

#[derive(Default)]
pub(crate) struct KeynotesDialog {
    search: String,
    /// The keynote in the fields; none, a new one.
    pub(crate) picked: Option<Guid>,
    pub(crate) key: String,
    pub(crate) text: String,
    under: String,
    /// What the last sync left to decide.
    pub(crate) conflicts: Vec<Value>,
    pub(crate) message: Option<(String, bool)>,
}

/// A row of the list.
struct Row {
    guid: Guid,
    key: String,
    text: String,
    under: String,
    /// What waits for a sync, as the list says it.
    waits: Option<&'static str>,
    removed: bool,
}

/// A source as the list of them names it.
fn source_label(s: &Source) -> String {
    match (&s.link, &s.table) {
        (Some(l), _) => tf("{} (link)", &[&l.name]),
        (None, Some(table)) if table != "Keynote" => tf("This project: {}", &[table]),
        _ => t("This project").to_string(),
    }
}

impl KeynotesDialog {
    fn show(&mut self, row: &Row) {
        self.picked = Some(row.guid);
        (self.key, self.text, self.under) = (row.key.clone(), row.text.clone(), row.under.clone());
    }

    fn clear(&mut self) {
        self.picked = None;
        self.key.clear();
        self.text.clear();
    }
}

impl BimApp {
    /// Manage > Keynotes, opened; one already open stays as it is.
    pub(crate) fn open_keynotes_window(&mut self) {
        if self.keynotes_dialog.is_none() {
            self.keynotes_dialog = Some(KeynotesDialog::default());
        }
    }

    /// Runs a command for the window: an error is said in it, not behind it.
    fn keynoting(&mut self, d: &mut KeynotesDialog, id: &str, p: Value) -> Option<Value> {
        let r = self.run(id, p);
        d.message = r.is_none().then(|| (self.status.text.clone(), true));
        r
    }

    /// The keynotes synced with their link's file, `take` saying whose stands of those changed in both.
    pub(crate) fn sync_keynotes(&mut self, d: &mut KeynotesDialog, table: &str, take: Option<(Value, &str)>) {
        let mut p = json!({"table": table});
        if let Some((id, whose)) = take {
            let id = id.as_str().unwrap_or_default().to_string();
            p["ids"] = json!([id]);
            p["take"] = json!({id.as_str(): whose});
            // The rest of what waits to be decided stays listed.
            d.conflicts.retain(|c| c["id"] != json!(id));
        } else {
            d.conflicts.clear();
        }
        let Some(r) = self.keynoting(d, "keynote_sync", p) else { return };
        let written = r["written"].as_array().map_or(0, Vec::len);
        let left = r["conflicts"].as_array().cloned().unwrap_or_default();
        let mut text = tf("{} keynotes written to the file, {} taken from it.", &[&written.to_string(), &r["received"].to_string()]);
        if !left.is_empty() {
            text = format!("{text} {}", tf("{} to decide below.", &[&left.len().to_string()]));
        }
        d.conflicts.extend(left);
        d.message = Some((text, false));
        d.clear();
    }

    /// The Keynotes window, while it's open.
    pub(crate) fn keynotes_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.keynotes_dialog.take() else { return };
        let mut open = true;
        let shown = crate::popup::Modal::new(egui::Id::unique("keynotes"), t("Keynotes"))
            .icon(crate::icons::Icon::Keynotes)
            .width(680.0)
            .min_height(520.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| self.keynotes_body(ui, &mut d));
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t("Close")).clicked() {
                            open = false;
                        }
                    });
                });
            });
        if open && !shown.should_close() {
            self.keynotes_dialog = Some(d);
        }
    }

    fn keynotes_body(&mut self, ui: &mut Ui, d: &mut KeynotesDialog) {
        let model = Arc::clone(&self.session.model);
        let sources = links::sources(&model);
        let using = links::using(&model).map(String::from);
        let current = sources.iter().find(|s| s.table.is_some() && s.table == using);
        let mut chosen: Option<Source> = None;
        ui.horizontal(|ui| {
            let from = ui.label(t("Keynotes from"));
            let shown = current.map_or_else(|| t("none").to_string(), source_label);
            let list = ComboBox::from_id_salt("keynote-source").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                for s in &sources {
                    if ui.selectable_label(current == Some(s), source_label(s)).clicked() {
                        chosen = Some(s.clone());
                    }
                }
            });
            list.response.labelled_by(from.id);
            if let Some(s) = current {
                ui.label(RichText::new(tf("{} keynotes", &[&s.keynotes.to_string()])).color(pal().muted));
            }
        });
        if let Some(s) = chosen {
            let p = match (&s.table, &s.link) {
                (Some(table), _) => json!({"table": table}),
                (None, Some(l)) => json!({"link": l.id, "table": l.table}),
                _ => json!({}),
            };
            d.clear();
            d.conflicts.clear();
            if let Some(r) = self.keynoting(d, "keynote_source", p) {
                if let Some(why) = r["warning"].as_str() {
                    d.message = Some((why.to_string(), true));
                } else if let Some(n) = r["not_in_it_count"].as_u64().filter(|n| *n > 0) {
                    d.message = Some((tf("{} keys in use aren't among these keynotes.", &[&n.to_string()]), false));
                }
            }
            return;
        }
        if let Some(l) = current.and_then(|s| s.link.as_ref()) {
            let pending = current.map_or(0, |s| s.pending);
            ui.horizontal(|ui| {
                let why = match l.status {
                    "not linked" => t("The project no longer links their file."),
                    "gone from its file" => t("Their file no longer holds them."),
                    _ => t("Write what was changed here to the link's file, and take in what others changed there"),
                };
                let can = !matches!(l.status, "not linked" | "gone from its file");
                let sync = ui.add_enabled(can, Button::new(t("Sync with File"))).on_hover_text(why).on_disabled_hover_text(why);
                ui.label(if pending == 0 {
                    RichText::new(t("Nothing changed here waits to be synced.")).color(pal().muted)
                } else {
                    // A path may have been written on Windows.
                    let file = l.path.rsplit(['/', '\\']).next().unwrap_or(&l.path);
                    RichText::new(tf("{} changed here, not in {} yet", &[&pending.to_string(), file]))
                })
                .on_hover_text(&l.path);
                if sync.clicked()
                    && let Some(table) = &using
                {
                    self.sync_keynotes(d, table, None);
                }
            });
        }
        self.keynote_conflicts(ui, d, using.as_deref());
        if sources.is_empty() {
            ui.label(
                RichText::new(t(
                    "Link a project that holds keynotes, load your office's file in the Classification Manager, or write the first here.",
                ))
                .color(pal().muted),
            );
        }
        let rows: Vec<Row> = using
            .as_ref()
            .and_then(|n| model.classification.tables.get(n))
            .map(|table| {
                let held = table.items.iter().map(|i| Row {
                    guid: i.guid,
                    key: i.code.clone(),
                    text: i.title.clone(),
                    under: i.parent.clone().unwrap_or_default(),
                    waits: match i.change {
                        Some(Change::Added) => Some(msg!("new")),
                        Some(Change::Edited(_)) => Some(msg!("edited")),
                        None => None,
                    },
                    removed: false,
                });
                let gone = table.link.iter().flat_map(|l| &l.removed).map(|r| Row {
                    guid: r.guid,
                    key: r.was.key.clone(),
                    text: r.was.text.clone(),
                    under: String::new(),
                    waits: Some(msg!("removed")),
                    removed: true,
                });
                held.chain(gone).collect()
            })
            .unwrap_or_default();
        // An undo, a sync or a reload may have taken out the one in the fields.
        if d.picked.is_some_and(|g| rows.iter().all(|r| r.guid != g)) {
            d.clear();
        }
        ui.horizontal(|ui| {
            let l = ui.label(t("Search"));
            ui.add(TextEdit::singleline(&mut d.search).desired_width(240.0).hint_text(t("key or text"))).labelled_by(l.id);
        });
        let needle = d.search.trim().to_lowercase();
        let list: Vec<&Row> = rows
            .iter()
            .filter(|r| needle.is_empty() || r.key.to_lowercase().contains(&needle) || r.text.to_lowercase().contains(&needle))
            .collect();
        if let Some(n) = keynote_list(ui, &list, d.picked) {
            d.show(list[n]);
            d.message = None;
        }
        self.keynote_fields(ui, d, using.as_deref(), &rows);
        if let Some((text, error)) = &d.message {
            ui.add_space(4.0);
            ui.label(if *error { RichText::new(text).color(pal().error) } else { RichText::new(text) });
        }
    }

    /// What was changed here and in the file: each with both, and whose stands.
    fn keynote_conflicts(&mut self, ui: &mut Ui, d: &mut KeynotesDialog, using: Option<&str>) {
        let (Some(table), false) = (using, d.conflicts.is_empty()) else { return };
        let mut take = None;
        Frame::new().stroke(Stroke::new(1.0, pal().border)).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
            ui.label(RichText::new(t("Changed here and in the file: whose stands?")).strong());
            ScrollArea::vertical().id_salt("keynote-conflicts").max_height(150.0).show(ui, |ui| {
                for c in &d.conflicts {
                    let told = |v: &Value| match v["key"].as_str() {
                        Some(key) => format!("{key}  {}", v["text"].as_str().unwrap_or_default()),
                        None => t("taken out").to_string(),
                    };
                    let key = c["key"].as_str().unwrap_or_default();
                    ui.label(format!("{key}: {}", c["why"].as_str().unwrap_or_default()));
                    ui.horizontal(|ui| {
                        // One that would leave the file with a key twice is changed, not kept.
                        if c["can_keep_mine"] == json!(true) && ui.button(t("Keep Mine")).on_hover_text(told(&c["mine"])).clicked() {
                            take = Some((c["id"].clone(), "mine"));
                        }
                        if ui.button(t("Take Theirs")).on_hover_text(told(&c["theirs"])).clicked() {
                            take = Some((c["id"].clone(), "theirs"));
                        }
                        ui.label(RichText::new(tf("Mine: {}", &[&told(&c["mine"])])).color(pal().muted));
                        ui.label(RichText::new(tf("Theirs: {}", &[&told(&c["theirs"])])).color(pal().muted));
                    });
                }
            });
        });
        if let Some(take) = take {
            self.sync_keynotes(d, table, Some(take));
        }
    }

    /// The keynote picked, or a new one, and what can be done with it.
    fn keynote_fields(&mut self, ui: &mut Ui, d: &mut KeynotesDialog, using: Option<&str>, rows: &[Row]) {
        let row = d.picked.and_then(|g| rows.iter().find(|r| r.guid == g));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let l = ui.label(t("Key"));
            ui.add(TextEdit::singleline(&mut d.key).desired_width(110.0)).labelled_by(l.id);
            let l = ui.label(t("Under"));
            ui.add(TextEdit::singleline(&mut d.under).desired_width(110.0).hint_text(t("no group")))
                .on_hover_text(t("The key of the keynote it is listed under"))
                .labelled_by(l.id);
        });
        ui.horizontal(|ui| {
            let l = ui.label(t("Text"));
            ui.add(TextEdit::singleline(&mut d.text).desired_width(f32::INFINITY)).labelled_by(l.id);
        });
        let (mut set, mut remove, mut revert, mut give) = (false, false, false, false);
        ui.horizontal(|ui| {
            let gone = row.is_some_and(|r| r.removed);
            let label = if row.is_some() { t("Save Keynote") } else { t("Add Keynote") };
            set = ui.add_enabled(!gone && !d.key.trim().is_empty(), crate::popup::primary(label)).clicked();
            if ui.add_enabled(row.is_some(), Button::new(t("New"))).clicked() {
                d.clear();
                d.message = None;
            }
            remove = ui.add_enabled(row.is_some() && !gone, Button::new(t("Delete"))).clicked();
            if row.is_some_and(|r| r.waits.is_some()) {
                revert = ui.button(t("Revert")).on_hover_text(t("Take back what was changed here and isn't in the file yet")).clicked();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can = row.is_some() && !gone && !self.selection.is_empty();
                give = ui
                    .add_enabled(can, Button::new(t("Give to Selection")))
                    .on_hover_text(t("The types of what's selected take this keynote; tags and legends show it"))
                    .on_disabled_hover_text(t("Pick a keynote here, and select elements in a view"))
                    .clicked();
            });
        });
        let of = |mut p: Value| {
            if let Some(table) = using {
                p["table"] = json!(table);
            }
            p
        };
        let id = row.map(|r| r.guid);
        if set {
            let mut x = json!({"key": d.key.trim(), "text": d.text.trim()});
            // What wasn't changed isn't said: a group whose key the table hasn't stays as it is.
            if row.is_none_or(|r| r.under != d.under.trim()) {
                x["under"] = json!(d.under.trim());
            }
            if let Some(id) = id {
                x["id"] = json!(id);
            }
            if let Some(r) = self.keynoting(d, "keynote_edit", of(json!({"set": [x]}))) {
                // The project's own first keynote: in use from now on.
                if using.is_none() {
                    self.keynoting(d, "keynote_source", json!({"table": r["table"]}));
                }
                if id.is_none() {
                    d.clear();
                }
            }
        } else if remove || revert {
            let p = if remove { json!({"remove": [id]}) } else { json!({"revert": [id]}) };
            if self.keynoting(d, "keynote_edit", of(p)).is_some() {
                d.clear();
            }
        } else if give && let (Some(table), Some(r)) = (using, row) {
            let assign: Vec<Value> =
                self.selection.iter().map(|id| json!({"target": id.to_string(), "table": table, "code": r.key})).collect();
            let n = assign.len().to_string();
            if self.keynoting(d, "classify", json!({"assign": assign})).is_some() {
                d.message = Some((tf("{} given {}.", &[&n, &r.key]), false));
            }
        }
    }
}

/// The list of keynotes, `picked` marked: the row clicked.
fn keynote_list(ui: &mut Ui, list: &[&Row], picked: Option<Guid>) -> Option<usize> {
    let mut clicked = None;
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
    let ground = if ui.visuals().dark_mode { pal().surface } else { Color32::WHITE };
    Frame::new().fill(ground).stroke(Stroke::new(1.0, pal().border)).corner_radius(4.0).inner_margin(2.0).show(ui, |ui| {
        ScrollArea::vertical().id_salt("keynotes").auto_shrink([false, false]).max_height(LIST_HEIGHT).show_rows(
            ui,
            row_h,
            list.len(),
            |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for n in range {
                    let row = list[n];
                    let indent = if row.under.is_empty() { 0.0 } else { 14.0 };
                    let label = format!("{}  {}", row.key, row.text);
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
                    let r = r.on_hover_cursor(CursorIcon::PointingHand);
                    let fill = if picked == Some(row.guid) {
                        pal().select_fill
                    } else if r.hovered() {
                        pal().hover_fill
                    } else {
                        ground
                    };
                    ui.painter().rect_filled(rect, 3.0, fill);
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let mut end = rect.right() - 6.0;
                    if let Some(word) = row.waits {
                        let g = ui.painter().layout_no_wrap(t(word).to_string(), font.clone(), pal().accent);
                        end -= g.size().x;
                        ui.painter().galley(egui::pos2(end, rect.center().y - g.size().y / 2.0), g, pal().accent);
                    }
                    let ink = if row.removed { pal().muted } else { pal().text };
                    let g = ui.painter().layout_no_wrap(label, font, ink);
                    let at = rect.left_center() + vec2(6.0 + indent, -g.size().y / 2.0);
                    let room = egui::Rect::from_min_max(rect.min, egui::pos2(end - 8.0, rect.max.y));
                    if row.removed {
                        let y = rect.center().y;
                        ui.painter().with_clip_rect(room).hline(at.x..=at.x + g.size().x, y, Stroke::new(1.0, ink));
                    }
                    ui.painter().with_clip_rect(room).galley(at, g, ink);
                    if r.clicked() {
                        clicked = Some(n);
                    }
                }
            },
        );
    });
    clicked
}
