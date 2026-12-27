//! Check Tags: what to look at in the plans' tags before they go out, each finding a click from the place. What it finds is the
//! core's ([`bimcraft_core::tag_spots::check`]).

use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::tag_drawn;
use bimcraft_i18n::msg;
use egui::accesskit::Role;
use egui::{Color32, Context, CursorIcon, FontId, Pos2, RichText, ScrollArea, Sense, StrokeKind, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use crate::classification::category_label;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Sheet};

/// A finding, as the window says it, the elements to go to, and whether what it lacks is a tag, which a button gives it.
struct Finding {
    text: String,
    ids: Vec<Id>,
    untagged: bool,
}

impl Finding {
    fn new(text: String, ids: Vec<Id>) -> Finding {
        Finding { text, ids, untagged: false }
    }
}

/// The window, open: what it looks over, and what it found in the model as it was then.
pub(crate) struct TagCheck {
    /// The plan it was opened on and whether its ceiling plan; none, the plans on sheets.
    view: Option<(Id, bool)>,
    model: Weak<Model>,
    /// The name of each plan, and what it found there.
    found: Vec<(Id, String, Vec<Finding>)>,
    /// Where it stands; none until it's shown.
    at: Option<Pos2>,
}

/// A finding's row, across the window: it lights under the cursor, a hand, and stays lit while what it names is selected, `active`.
pub(crate) fn finding_row(ui: &mut Ui, text: &str, active: bool) -> egui::Response {
    let pad = vec2(8.0, 4.0);
    let width = ui.available_width();
    let ink = if active { pal().accent_ink } else { pal().text };
    let words = ui.painter().layout(text.to_string(), FontId::proportional(13.0), ink, (width - 2.0 * pad.x).max(40.0));
    let (rect, r) = ui.allocate_exact_size(vec2(width, words.size().y + 2.0 * pad.y), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, active, text));
    let fill = match (active, r.hovered()) {
        (true, _) => pal().select_fill,
        (false, true) => pal().hover_fill,
        (false, false) => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 4.0, crate::style::focus_ring(), StrokeKind::Inside);
    }
    ui.painter().galley(rect.min + pad, words, ink);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Element `id` as a finding names it: a tag by what it says and names, a door by its mark.
fn named(m: &Model, id: Id) -> String {
    match m.elements.get(id) {
        Some(Element::Tag(tag)) => {
            let host = m.elements.get(tag.host).map_or_else(String::new, |e| category_label(e.category()));
            let says = m.tag_text(tag).replace('\n', " ");
            tf("tag “{}” ({})", &[&says, &host])
        }
        Some(e) => format!("{} {id}", category_label(e.category())),
        None => id.to_string(),
    }
}

/// Element `id` by what its tag says, as a plan's reader knows it; by its id where its tags say nothing.
fn by_its_tag(m: &Model, id: Id) -> String {
    let lookup = m.lookup();
    let mut says = lookup.referrers(&m.guid(id)).filter_map(|t| match m.elements.get(t) {
        Some(Element::Tag(tag)) => Some(m.tag_text(tag).replace('\n', " ")).filter(|s| !s.trim().is_empty()),
        _ => None,
    });
    match (m.elements.get(id), says.next()) {
        (Some(e), Some(says)) => format!("{} “{says}”", category_label(e.category())),
        _ => named(m, id),
    }
}

/// What the core's reply `v` for plan `plan` says, a line each.
fn findings(m: &Model, plan: Id, v: &Value) -> Vec<Finding> {
    let id = |v: &Value| v.as_u64().map(|id| id as Id);
    let list = |key: &str| v[key].as_array().into_iter().flatten();
    let mut rows = Vec::new();
    // First what the plan was to tag; one tagged elsewhere may be meant so, and says where.
    for a in list("missing").filter_map(id) {
        let elsewhere = tag_drawn::tagged_in(m, a, plan);
        let text = match elsewhere.first() {
            None => tf("No tag: {}", &[&named(m, a)]),
            Some(first) => {
                let more = if elsewhere.len() > 1 { ", …" } else { "" };
                tf("No tag here: {} (tagged in {})", &[&named(m, a), &format!("{}{more}", m.view_name(*first).unwrap_or_default())])
            }
        };
        rows.push(Finding { text, ids: vec![a], untagged: true });
    }
    for pair in list("overlapping") {
        if let (Some(a), Some(b)) = (id(&pair[0]), id(&pair[1])) {
            rows.push(Finding::new(tf("Overlapping: {} and {}", &[&named(m, a), &named(m, b)]), vec![a, b]));
        }
    }
    let kinds = [
        ("empty", msg!("Says nothing: {}")),
        ("cut", msg!("Cut by the crop: {}")),
        ("leader_off", msg!("Leader ends off what it names: {}")),
        ("maybe_twice", msg!("Tagged twice: {}")),
        ("maybe_missing", msg!("No tag, others here have one: {}")),
    ];
    for (key, text) in kinds {
        rows.extend(list(key).filter_map(id).map(|a| {
            // A room says its own name where it has no tag: it isn't without words.
            let room = key == "maybe_missing" && matches!(m.elements.get(a), Some(Element::Room(_)));
            let text = if room { msg!("Shows its own label, others here have a tag: {}") } else { text };
            let name = if key == "maybe_twice" { by_its_tag(m, a) } else { named(m, a) };
            Finding::new(tf(text, &[&name]), vec![a])
        }));
    }
    rows
}

impl BimApp {
    /// Look over the tags of the plan on screen; from any other view, those of the plans on sheets.
    pub(crate) fn open_tag_check(&mut self) {
        let view = match self.sheet {
            Sheet::Plan(id) => Some((id, false)),
            Sheet::Ceiling(id) => Some((id, true)),
            _ => None,
        };
        self.tag_check = Some(TagCheck { view, model: Weak::new(), found: Vec::new(), at: None });
    }

    pub(crate) fn tag_check_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.tag_check.take() else { return };
        // Looked over again when the project changed, and only then.
        if !Weak::ptr_eq(&d.model, &Arc::downgrade(&self.session.model)) {
            let ask = d.view.map_or_else(|| json!({}), |(view, ceiling)| json!({"view": view, "ceiling": ceiling}));
            let Ok(reply) = self.exec("tag_check", &ask) else { return };
            let m = &self.session.model;
            d.model = Arc::downgrade(m);
            d.found = (reply["views"].as_array().into_iter().flatten())
                .filter_map(|v| {
                    let name = v["name"].as_str().unwrap_or_default().to_string();
                    let plan = v["view"].as_u64()? as Id;
                    Some((plan, name, findings(m, plan, v)))
                })
                .collect();
        }
        let ceiling = d.view.is_some_and(|(_, ceiling)| ceiling);
        let (mut open, mut go, mut tag) = (true, None, Vec::<(Id, Id)>::new());
        // Over the plan to start with, clear of the ribbon and the views' tabs.
        let at = d.at.unwrap_or(self.canvas.rect.min + vec2(24.0, 60.0));
        let head = Modal::new(egui::Id::unique("check-tags"), t("Check Tags")).icon(crate::icons::Icon::CheckTags);
        let window = egui::Window::new(t("Check Tags"))
            .title_bar(false)
            .frame(crate::popup::studio_frame(ctx))
            .current_pos(at)
            .default_width(420.0)
            .max_width(640.0);
        let shown = window.show(ctx, |ui| {
            let (close, drag) = head.title_bar(ui);
            open = !close;
            let count: usize = d.found.iter().map(|(_, _, rows)| rows.len()).sum();
            if d.found.is_empty() {
                ui.label(RichText::new(t("No plan is on a sheet. Open a plan to check its tags.")).color(pal().muted));
            } else if count == 0 {
                ui.label(RichText::new(t("Every tag reads and none overlap.")).color(pal().muted));
            }
            ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                for (plan, name, rows) in d.found.iter().filter(|(_, _, rows)| !rows.is_empty()) {
                    ui.label(RichText::new(format!("{name} ({})", rows.len())).strong());
                    let untagged = rows.iter().filter(|r| r.untagged).count();
                    for (i, row) in rows.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let button = |ui: &mut egui::Ui| ui.small_button(t("Tag")).on_hover_text(t("Tag it at the first clear spot"));
                            if row.untagged && button(ui).clicked() {
                                tag.extend(row.ids.iter().map(|id| (*plan, *id)));
                            }
                            if finding_row(ui, &row.text, self.selection == row.ids).clicked() {
                                go = Some((*plan, row.ids.clone()));
                            }
                        });
                        // All of them at once, under the last.
                        if untagged > 1 && i + 1 == untagged && ui.small_button(tf("Tag All {}", &[&untagged.to_string()])).clicked() {
                            tag.extend(rows.iter().filter(|r| r.untagged).flat_map(|r| &r.ids).map(|id| (*plan, *id)));
                        }
                    }
                }
            });
            if count > 0 {
                let plans = d.found.iter().filter(|(_, _, rows)| !rows.is_empty()).count();
                ui.add_space(4.0);
                let foot = match (count, plans) {
                    (1, _) => t("1 finding in 1 plan").to_string(),
                    (_, 1) => tf("{} findings in 1 plan", &[&count.to_string()]),
                    _ => tf("{} findings in {} plans", &[&count.to_string(), &plans.to_string()]),
                };
                ui.label(RichText::new(foot).color(pal().muted));
            }
            drag.drag_delta()
        });
        // Where egui put it, as it keeps a window on screen, and what its title was dragged by.
        if let Some(r) = shown {
            d.at = Some(r.response.rect.min + r.inner.unwrap_or_default());
        }
        if let Some((plan, ids)) = go {
            self.go_to_tags(plan, ceiling, ids);
        }
        if !tag.is_empty() {
            self.tag_missing(&tag, ceiling);
        }
        if open {
            self.tag_check = Some(d);
        }
    }

    /// Tag `missing`, each a plan and an element, of the types those plans name for them: one undo step.
    fn tag_missing(&mut self, missing: &[(Id, Id)], ceiling: bool) {
        let mut by: BTreeMap<(Id, Option<String>), Vec<Id>> = BTreeMap::new();
        for &(plan, id) in missing {
            by.entry((plan, tag_drawn::type_for(&self.session.model, plan, ceiling, id))).or_default().push(id);
        }
        let commands: Vec<(&str, Value)> = (by.into_iter())
            .map(|((plan, name), ids)| {
                let mut p = json!({"ids": ids, "level": plan});
                if ceiling {
                    p["ceiling"] = json!(true);
                }
                if let Some(name) = name {
                    p["type"] = json!(name);
                }
                ("tag", p)
            })
            .collect();
        if let Err(e) = self.exec_batch("Tag", &commands) {
            self.status = crate::Status { text: e, error: true, ..Default::default() };
        }
    }

    /// Open plan `plan` with `ids` selected, zoomed to them.
    fn go_to_tags(&mut self, plan: Id, ceiling: bool, ids: Vec<Id>) {
        let m = &self.session.model;
        let points: Vec<_> = (ids.iter())
            .flat_map(|id| match m.elements.get(*id) {
                Some(Element::Tag(tag)) => m.tag_head(tag).map_or_else(Vec::new, |(a, b)| vec![a, b]),
                _ => m.anchor(*id).into_iter().collect(),
            })
            .collect();
        let sheet = if ceiling { Sheet::Ceiling(plan) } else { Sheet::Plan(plan) };
        if self.sheet != sheet {
            self.open_sheet(sheet);
        }
        self.selection = ids;
        if let Some(first) = points.first() {
            const ROOM: f64 = 1500.0;
            let lo = points.iter().fold(*first, |a, p| bimcraft_core::geom::P2(a.0.min(p.0), a.1.min(p.1)));
            let hi = points.iter().fold(*first, |a, p| bimcraft_core::geom::P2(a.0.max(p.0), a.1.max(p.1)));
            let room = bimcraft_core::geom::P2(ROOM, ROOM);
            self.canvas.show(plan, lo - room, hi + room);
        }
    }
}

/// How many elements the plans going out (`views`, or on the sheets among them) should tag and none of them does, said in a line of the
/// Export and Publisher windows: worked out once for a project and what goes out, not a frame.
#[derive(Default)]
pub(crate) struct Untagged {
    of: Option<(Weak<Model>, Vec<Id>)>,
    count: usize,
}

impl Untagged {
    pub(crate) fn line(&mut self, ui: &mut egui::Ui, model: &Arc<Model>, views: Vec<Id>) {
        let same = |(m, of): &(Weak<Model>, Vec<Id>)| Weak::ptr_eq(m, &Arc::downgrade(model)) && *of == views;
        if !self.of.as_ref().is_some_and(same) {
            self.count = tag_drawn::missing_from(model, &views).len();
            self.of = Some((Arc::downgrade(model), views));
        }
        if self.count > 0 {
            ui.label(RichText::new(tf("Without a tag in any of these plans: {}", &[&self.count.to_string()])).color(pal().text))
                .on_hover_text(t("Elements of the kinds these plans tag as you draw. Annotate > Check Tags lists them."));
        }
    }
}
