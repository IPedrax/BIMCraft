//! Type Properties of a tag type: what its tags say of what they name (parameters, with words round them), its text type, its
//! shape and its background. Edit Type opens it for a tag; for a tag of no type it starts one that draws the same.

use bimcraft_core::classification::keynotes::tags as keynotes;
use bimcraft_core::family::{Align as TextAlign, LabelPart, MAX_LABEL_PARTS};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model, Tag, TagOrientation};
use bimcraft_core::rooms::Rooms;
use bimcraft_core::spots::Arrowhead;
use bimcraft_core::tag_parts;
use bimcraft_core::tag_types::{MAX_GAP, MAX_HEAD, MAX_WIDTH, MIN_WIDTH, TagBackground, TagLeader, TagPosition, TagShape, TagType, part};
use bimcraft_i18n::msg;
use egui::{Align, Checkbox, ComboBox, Context, DragValue, Id as UiId, Layout, Role, TextEdit, TextStyle, Ui, WidgetInfo, vec2};
use serde_json::{Value, json};

use crate::lang::{self, t, tf};
use crate::popup::Modal;
use crate::typeprops::{self, Head, Naming};
use crate::{BimApp, Sheet, Status, Tool};

/// How wide the drop-down of a part's parameter is.
const PARAMETER_WIDTH: f32 = 150.0;
/// How wide the drop-down of a line's text type is.
const LINE_WIDTH: f32 = 240.0;
/// How wide a part's Move Up and Remove buttons are, at most.
const ROW_BUTTON: f32 = 28.0;

/// One tag type's values, and the tags it opened for, which OK puts on the type shown.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TagTypeDialog {
    name: String,
    t: TagType,
    elements: Vec<Id>,
    /// Whether new tags of its kind take it.
    default: bool,
    naming: Naming,
    error: Option<String>,
}

/// The clear spot found for the tag the Tag tool shows, and what it was found for.
pub(crate) struct KeptSpot {
    tag: Tag,
    model: std::sync::Weak<bimcraft_core::model::Model>,
    offset: Option<bimcraft_core::geom::P2>,
}

/// Tag All, open on a plan: the kinds of what has no tag there, how many of each, and which are ticked.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TagAllDialog {
    plan: Id,
    ceiling: bool,
    kinds: Vec<(String, usize, bool)>,
}

impl TagTypeDialog {
    /// Type `name`, or, when it is none of the project's, a new one for what `elements` tag.
    pub(crate) fn new(m: &Model, name: &str, elements: Vec<Id>) -> Option<TagTypeDialog> {
        let (name, t) = match m.tag_types.get(name) {
            Some(t) => (name.to_string(), t.clone()),
            None => {
                let of = tagged_kind(m, &elements)?;
                (fresh_name(m, &of), TagType::new(&of))
            }
        };
        let default = m.tag_defaults.values().any(|n| *n == name);
        Some(TagTypeDialog { name, t, elements, default, naming: Naming::None, error: None })
    }

    fn params(&self, name: &str, default: bool) -> Value {
        let mut p = serde_json::to_value(&self.t).unwrap_or_else(|_| json!({}));
        p["name"] = json!(name);
        // Left out when there is none: sent, or taking it away would change nothing.
        p["text_type"] = json!(self.t.text_type);
        // Nor are a tag that lies level and one for one window written.
        p["orientation"] = json!(self.t.orientation);
        p["whole_unit"] = json!(self.t.whole_unit);
        p["width"] = json!(self.t.width);
        p["align"] = json!(self.t.align);
        p["family"] = json!(self.t.family);
        p["default"] = json!(default);
        p
    }
}

/// Whether `tool` places tags of the types for `kind`: Material Tag and Keynote those of their own, Tag by Category the others.
pub(crate) fn fits_tool(tool: &Tool, kind: &str) -> bool {
    match tool {
        Tool::MaterialTag => kind == tag_parts::KIND,
        Tool::Keynote => kind == keynotes::KIND,
        _ => kind != tag_parts::KIND && kind != keynotes::KIND,
    }
}

/// The kind of what tags `ids` name, while they name one: a material's for those of materials, components' family category's when it is
/// one, else their category.
pub(crate) fn tagged_kind(m: &Model, ids: &[Id]) -> Option<String> {
    let mut kinds: Option<Vec<String>> = None;
    for id in ids {
        let Some(Element::Tag(t)) = m.elements.get(*id) else { continue };
        // A material's or a keynote's is one of those, whatever its host is.
        let own = if m.tags_material(t) {
            vec![tag_parts::KIND.to_string()]
        } else if m.tags_keynote(t) {
            vec![keynotes::KIND.to_string()]
        } else {
            m.tag_kinds(t.host)
        };
        match &mut kinds {
            None => kinds = Some(own),
            Some(k) => k.retain(|x| own.contains(x)),
        }
    }
    kinds?.into_iter().next()
}

/// The room tag `id` names; none for anything else.
pub(crate) fn tagged_room(m: &Model, id: Id) -> Option<Id> {
    let Some(Element::Tag(t)) = m.elements.get(id) else { return None };
    m.elements.id(t.host).filter(|h| matches!(m.elements.get(*h), Some(Element::Room(_))))
}

/// Kind `kind` in words, one or many: `Door`, `Plumbing Fixtures`.
pub(crate) fn kind_words(kind: &str, many: bool) -> String {
    let own = kind.strip_prefix("component/").and_then(|c| serde_json::from_value(json!(c)).ok());
    own.map_or_else(|| lang::category(kind, many), crate::editor::category_label)
}

/// A name no tag type has, for a new one of `kind`: `Door Tag`, `Door Tag 2`…
fn fresh_name(m: &Model, kind: &str) -> String {
    let base = tf("{} Tag", &[&kind_words(kind, false)]);
    std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}"))).find(|n| !m.tag_types.contains_key(n)).unwrap_or(base)
}

/// A row that picks one of `all`, each with its English name.
fn one_of<T: Copy + PartialEq>(tb: &mut typeprops::Table<'_>, label: &str, now: &mut T, all: &[(T, &'static str)]) {
    let names: Vec<String> = all.iter().map(|(_, n)| t(n).to_string()).collect();
    let at = all.iter().position(|(x, _)| x == now).unwrap_or(0);
    let mut picked = names.get(at).cloned().unwrap_or_default();
    tb.pick(t(label), &mut picked, &names);
    if let Some((x, _)) = names.iter().position(|n| *n == picked).and_then(|k| all.get(k)) {
        *now = *x;
    }
}

/// The parts of `parts`, each its parameter (one of `fields`), its words, whether the next starts a line, and, where it starts one, the
/// text type of that line (one of `texts`, each a name and what the list says).
fn parts_rows(ui: &mut Ui, parts: &mut Vec<LabelPart>, fields: &[String], texts: &[(String, String)]) {
    let (mut gone, mut up) = (None, None);
    let count = parts.len();
    // One line has the type's own Text Type, under Graphics: to set it here too would say one thing twice.
    let lines = parts.iter().take(count.saturating_sub(1)).any(|p| p.line_break) || parts.iter().any(|p| p.text_type.is_some());
    let mut starts = true;
    for (k, p) in parts.iter_mut().enumerate() {
        let n = (k + 1).to_string();
        if lines && starts {
            // A line's text type and its parameters read as one.
            if k > 0 {
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(t("Text Type")).color(crate::style::pal().muted));
                let as_tag = t("Tag's Text Type");
                // As wide for a long name as for the others.
                let c = ui.scope(|ui| {
                    ui.set_max_width(LINE_WIDTH);
                    ComboBox::from_id_salt(("tag-type-line", k))
                        .selected_text(p.text_type.as_deref().unwrap_or(as_tag))
                        .width(LINE_WIDTH)
                        .truncate()
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut p.text_type, None, as_tag);
                            for (name, said) in texts {
                                ui.selectable_value(&mut p.text_type, Some(name.clone()), said);
                            }
                        })
                });
                let c = c.inner;
                c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{} {n}", t("Line's Text Type"))));
            });
        }
        starts = p.line_break;
        ui.horizontal(|ui| {
            // The words before and after share what the row's other fields leave.
            let after = ui
                .painter()
                .layout_no_wrap(t("New line after").into(), TextStyle::Button.resolve(ui.style()), egui::Color32::PLACEHOLDER)
                .size()
                .x;
            let gaps = ui.spacing().item_spacing.x * 5.0 + ui.spacing().icon_width + ui.spacing().icon_spacing;
            let wide = ((ui.available_width() - PARAMETER_WIDTH - after - 2.0 * ROW_BUTTON - gaps) / 2.0).clamp(72.0, 240.0);
            let words = |ui: &mut Ui, what: &str, typed: &mut String| {
                let r = ui.add_sized(
                    vec2(wide, 22.0),
                    TextEdit::singleline(typed).hint_text(t(what)).id_salt(("tag-type-part", what.to_string(), k)),
                );
                r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, format!("{} {n}", t(what))));
            };
            words(ui, "Prefix", &mut p.prefix);
            let c = ComboBox::from_id_salt(("tag-type-parameter", k)).selected_text(p.parameter.as_str()).width(PARAMETER_WIDTH).show_ui(
                ui,
                |ui| {
                    for f in fields {
                        ui.selectable_value(&mut p.parameter, f.clone(), f);
                    }
                },
            );
            c.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{} {n}", t("Parameter"))));
            words(ui, "Suffix", &mut p.suffix);
            let r = ui.add(Checkbox::new(&mut p.line_break, t("New line after")));
            r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, p.line_break, format!("{} {n}", t("New line after"))));
            r.on_hover_text(t("The next parameter starts a new line."));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // One glyph each, not padded as a dialog's buttons are: [`ROW_BUTTON`] is what the row leaves them.
                ui.spacing_mut().button_padding.x = 4.0;
                let r = ui.add_enabled(count > 1, egui::Button::new("×").min_size(vec2(24.0, 22.0)));
                r.widget_info(|| WidgetInfo::labeled(Role::Button, count > 1, format!("{} {n}", t("Remove Parameter"))));
                if r.on_hover_text(t("Remove Parameter")).clicked() {
                    gone = Some(k);
                }
                let r = ui.add_enabled(k > 0, egui::Button::new("↑").min_size(vec2(24.0, 22.0)));
                r.widget_info(|| WidgetInfo::labeled(Role::Button, k > 0, format!("{} {n}", t("Move Up"))));
                if r.on_hover_text(t("Move Up")).clicked() {
                    up = Some(k);
                }
            });
        });
    }
    if let Some(k) = gone {
        parts.remove(k);
    }
    if let Some(k) = up {
        // The lines stay where they break, so a part that is a line of its own goes over the one above it as one.
        parts.swap(k, k - 1);
        (parts[k].line_break, parts[k - 1].line_break) = (parts[k - 1].line_break, parts[k].line_break);
    }
    if ui.add_enabled(parts.len() < MAX_LABEL_PARTS, egui::Button::new(t("Add Parameter"))).clicked() {
        let next = fields.iter().find(|f| !parts.iter().any(|p| p.parameter == **f)).or(fields.first());
        parts.extend(next.map(|f| part(f)));
    }
    settle_lines(parts);
}

/// A part that starts a line no more hands its text type to the one that does, when that has none.
fn settle_lines(parts: &mut [LabelPart]) {
    let mut first = 0;
    for k in 0..parts.len() {
        if k == 0 || parts[k - 1].line_break {
            first = k;
        } else if let Some(own) = parts[k].text_type.take() {
            parts[first].text_type.get_or_insert(own);
        }
    }
}

/// `tag`, the Material Tag tool's in hand, on element `host` at `at` of view `key`; what is wrong when nothing there has a material.
pub(crate) fn material_tag_at(m: &Model, tag: &Tag, host: Id, key: Id, at: P2) -> Result<Tag, String> {
    let on = Tag { host: m.guid(host), ..tag.clone() };
    let mut on = m.material_tag(on, m.guid(key), Some(at), None)?;
    if on.type_name.is_none() {
        on.offset = Some(m.tag_rest(&on));
    }
    Ok(on)
}

impl BimApp {
    /// The selected tags of a type that somebody moved by hand.
    pub(crate) fn moved_tags(&self) -> Vec<Id> {
        let moved =
            |id: &Id| matches!(self.session.model.elements.get(*id), Some(Element::Tag(t)) if t.type_name.is_some() && t.offset.is_some());
        self.selection.iter().copied().filter(moved).collect()
    }

    /// The rooms the tags among `ids` name, each once.
    pub(crate) fn tagged_rooms(&self, ids: &[Id]) -> Vec<Id> {
        let mut rooms = Vec::new();
        for room in ids.iter().filter_map(|id| tagged_room(&self.session.model, *id)) {
            if !rooms.contains(&room) {
                rooms.push(room);
            }
        }
        rooms
    }

    /// The type the Tag tool gives a tag of `host`: the one picked in the Type Selector, when it is for what `host` is, else the
    /// default of what it is; none with a field typed for its label.
    pub(crate) fn tag_type_for(&self, host: Id) -> Option<String> {
        if !self.tag_label.trim().is_empty() {
            return None;
        }
        let m = &self.session.model;
        let picked = self.types.get("tag").filter(|n| m.tag_types.get(*n).is_some_and(|t| m.tag_kinds(host).contains(&t.of)));
        picked.or_else(|| m.default_tag_type(host)).cloned()
    }

    /// The type picked in the Type Selector for the tool in hand, one it places tags of: none, each kind's default.
    pub(crate) fn tag_type_picked(&self) -> Option<&String> {
        let of = |n: &&String| self.session.model.tag_types.get(*n).is_some_and(|t| fits_tool(&self.tool, &t.of));
        self.types.get("tag").filter(of)
    }

    /// The tag the Material Tag or the Keynote tool has in hand in view `key`, on nothing yet.
    pub(crate) fn material_tag_in_hand(&self, key: Id) -> Tag {
        let m = &self.session.model;
        let shown = m.guid(key);
        let kind = if self.tool == Tool::Keynote { keynotes::KIND } else { tag_parts::KIND };
        let type_name = self.tag_type_picked().or_else(|| m.tag_defaults.get(kind)).cloned();
        Tag {
            host: shown,
            view: (m.plan_view(key).is_some() || m.vertical_view(shown)).then_some(shown),
            ceiling: matches!(self.sheet, Sheet::Ceiling(_)),
            offset: None,
            orientation: m.new_tag_orientation(type_name.as_ref(), self.tag_orientation),
            type_name,
            leader: None,
            leader_bend: None,
            leader_end: None,
            leader_side: None,
            prefix: String::new(),
            suffix: String::new(),
            above: String::new(),
            below: String::new(),
            found: false,
            by_view: false,
            note: None,
            part: None,
            label: None,
            member: None,
            span: None,
            attach: bimcraft_core::model::Attach::Middle,
        }
    }

    /// The tag the Material Tag tool would place on element `host` at `at` of view `key`: of its layer there, or its face in an elevation.
    pub(crate) fn material_tag(&self, host: Id, key: Id, at: P2) -> Result<Tag, String> {
        material_tag_at(&self.session.model, &self.material_tag_in_hand(key), host, key, at)
    }

    /// Place it: the command, as the Options Bar and the Type Selector say.
    pub(crate) fn place_material_tag(&mut self, host: Id, key: Id, at: P2) {
        let mut p = json!({"ids": [host], "material": true, "at": [at.0, at.1]});
        p[if self.session.model.vertical_view(self.session.model.guid(key)) { "view" } else { "level" }] = json!(key);
        if matches!(self.sheet, Sheet::Ceiling(_)) {
            p["ceiling"] = json!(true);
        }
        if let Some(o) = self.tag_orientation {
            p["orientation"] = json!(o);
        }
        if let Some(name) = self.tag_type_picked() {
            p["type"] = json!(name);
        }
        self.run("tag", p);
    }

    /// What the Tag tool asks of `tag` for element `id`, as its Options Bar and the Type Selector say; the view is the caller's.
    pub(crate) fn tag_asked(&self, id: Id) -> serde_json::Value {
        let label = self.tag_label.trim();
        let mut p = json!({"ids": [id]});
        if self.tag_leader {
            p["leader"] = json!(true);
        }
        if let Some(o) = self.tag_orientation {
            p["orientation"] = json!(o);
        }
        if !label.is_empty() {
            p["label"] = json!(label);
        } else if let Some(ty) = self.tag_type_for(id) {
            p["type"] = json!(ty);
        }
        p
    }

    /// Arrange Tags: the tags selected, wherever they were put, else those of the view nobody placed by hand, each at its first clear spot.
    pub(crate) fn arrange_tags(&mut self) {
        let (Sheet::Plan(plan) | Sheet::Ceiling(plan)) = self.sheet else { return };
        let m = &self.session.model;
        let picked: Vec<Id> = self.selection.iter().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::Tag(_)))).collect();
        let ask = if picked.is_empty() {
            json!({"view": plan, "ceiling": matches!(self.sheet, Sheet::Ceiling(_))})
        } else {
            json!({"ids": picked, "moved": true})
        };
        let Some(done) = self.run("tag_arrange", ask) else { return };
        let count = |key: &str| done[key].as_array().map_or(0, Vec::len);
        let text = match (count("arranged"), count("crowded")) {
            (0, 0) => t("Every tag is clear already").to_string(),
            (n, 0) => tf("Tags moved to a clear spot: {}", &[&n.to_string()]),
            (n, crowded) => tf("Tags moved to a clear spot: {}. With no clear spot near: {}", &[&n.to_string(), &crowded.to_string()]),
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// `tag` as the Tag tool would place it: at its first clear spot.
    pub(crate) fn tag_placed(&self, tag: Tag) -> Tag {
        let mut kept = self.tag_spot.borrow_mut();
        let model = &self.session.model;
        if let Some(k) = kept.as_ref()
            && k.tag == tag
            && std::sync::Weak::ptr_eq(&k.model, &std::sync::Arc::downgrade(model))
        {
            return Tag { offset: k.offset, ..tag };
        }
        let offset = model.clear_spot(&tag);
        *kept = Some(KeptSpot { tag: tag.clone(), model: std::sync::Arc::downgrade(model), offset });
        Tag { offset, ..tag }
    }

    /// Tag All: asks which kinds of what this plan has no tag of to tag, doors and windows ticked; the kinds there are none left
    /// of aren't listed.
    pub(crate) fn tag_all(&mut self) {
        let (Sheet::Plan(plan) | Sheet::Ceiling(plan)) = self.sheet else { return };
        let ceiling = matches!(self.sheet, Sheet::Ceiling(_));
        let m = &self.session.model;
        let kinds: Vec<(String, usize, bool)> = bimcraft_core::tag_types::untagged(m, plan, ceiling)
            .into_iter()
            .map(|(k, n)| {
                let on = matches!(k, "door" | "window");
                (k.to_string(), n, on)
            })
            .collect();
        if kinds.is_empty() {
            self.status = Status { text: t("Everything in this view has a tag").into(), error: false, folders: Vec::new() };
            return;
        }
        self.tag_all_dialog = Some(TagAllDialog { plan, ceiling, kinds });
    }

    pub(crate) fn tag_all_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.tag_all_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let (mut ok, mut cancel, mut starters) = (false, false, false);
        let any = d.kinds.iter().any(|(_, _, on)| *on);
        let r = Modal::new(UiId::unique("tag-all"), t("Tag All")).icon(crate::icons::Icon::TagAll).width(420.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.label(t("What has no tag in this view yet. Each gets its kind's default tag type."));
                ui.add_space(6.0);
                egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("tag-all-kinds").num_columns(2).striped(true).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
                        for (kind, n, on) in &mut d.kinds {
                            ui.checkbox(on, format!("{} ({n})", kind_words(kind, true)));
                            let ty = model.tag_defaults.get(kind.as_str()).map_or(t("No Type"), String::as_str);
                            ui.label(egui::RichText::new(ty).color(crate::style::pal().muted));
                            ui.end_row();
                        }
                    });
                });
            });
            crate::popup::footer(ui, |ui| {
                // A project from before there were tag types has no defaults: the starters give it a new project's.
                if model.tag_defaults.is_empty() {
                    let r = ui.button(t("Load Starter Types"));
                    starters = r.on_hover_text(t("A tag type for each common kind, the default of kinds that have none.")).clicked();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    ok = ui.add_enabled(any, crate::popup::primary(t("OK"))).clicked();
                });
            });
            ok |= any && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
        if cancel || r.should_close() {
            return;
        }
        if starters {
            self.run("tag_type", json!({"starters": true}));
        }
        if ok {
            let kinds: Vec<&str> = d.kinds.iter().filter(|k| k.2).map(|k| k.0.as_str()).collect();
            let mut p = json!({"level": d.plan, "ceiling": d.ceiling, "category": kinds});
            if self.tag_leader {
                p["leader"] = json!(true);
            }
            if let Some(o) = self.tag_orientation {
                p["orientation"] = json!(o);
            }
            self.run("tag", p);
            return;
        }
        self.tag_all_dialog = Some(d);
    }

    pub(crate) fn tag_type_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.tag_type_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        let mut names: Vec<String> = model.tag_types_for(&d.t.of).cloned().collect();
        if !names.contains(&d.name) {
            names.push(d.name.clone());
        }
        let fields: Vec<String> = bimcraft_core::tag_types::fields(&model, &d.t.of).into_iter().map(|(n, _)| n).collect();
        // Annotation families as big on paper at any scale, each type of one: what a tag may be drawn by.
        let families: Vec<(String, String, String)> = model
            .families
            .iter()
            .filter(|(_, f)| f.is_annotation() && f.scale_with_view)
            .flat_map(|(n, f)| f.types.keys().map(move |ty| (if f.types.len() > 1 { format!("{n} : {ty}") } else { n.clone() }, n, ty)))
            .map(|(said, n, ty)| (said, n.clone(), ty.clone()))
            .collect();
        let mut edit = None;
        let host = d.elements.iter().find_map(|id| match model.elements.get(*id) {
            Some(Element::Tag(t)) => Some(t.host),
            _ => None,
        });
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let r = Modal::new(UiId::unique("tag-type-properties"), t("Type Properties"))
            .icon(crate::icons::Icon::TypeProperties)
            .width(typeprops::WIDTH)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    let family = tf("System Family: {}", &[&tf("{} Tag", &[&kind_words(&d.t.of, false)])]);
                    let made = model.tag_types.contains_key(&d.name);
                    asked = typeprops::head(ui, "tag-type", &family, &names, &d.name, &mut d.naming, made, made);
                    let below = typeprops::foot_height(ui, d.error.is_some());
                    typeprops::table(ui, "tag-type", below, |tb| {
                        tb.group("Label");
                        // With its size, where the name doesn't say it.
                        let texts: Vec<(String, String)> = (model.text_types.iter())
                            .map(|(name, tt)| {
                                let size = tt.size.to_string();
                                let said = if name.contains(&size) { name.clone() } else { format!("{name} ({size} mm)") };
                                (name.clone(), said)
                            })
                            .collect();
                        let words = t("Words and a shape").to_string();
                        let drawn = d.t.family.as_ref().and_then(|h| {
                            let ty = h.type_name(model.families.get(&h.family)?);
                            families.iter().find(|(_, n, x)| *n == h.family && x == ty)
                        });
                        let was = drawn.map_or_else(|| words.clone(), |f| f.0.clone());
                        let mut now = was.clone();
                        let all: Vec<String> = std::iter::once(words).chain(families.iter().map(|f| f.0.clone())).collect();
                        tb.pick(t("Drawn By"), &mut now, &all);
                        if now != was {
                            let picked = families.iter().find(|f| f.0 == now);
                            d.t.family = picked.and_then(|(_, n, ty)| serde_json::from_value(json!({"family": n, "type": ty})).ok());
                        }
                        if let Some(h) = &d.t.family {
                            tb.full(|ui| {
                                ui.label(t("Its lines, labels and lettering are the family's: change them in the Family Editor."));
                                // What is changed here is kept first.
                                if ui.button(t("Edit Family")).clicked() {
                                    edit = Some(h.family.clone());
                                }
                            });
                            tb.full(|ui| {
                                let said = format!("{}: {}", t("It can show"), fields.join(", "));
                                ui.add(egui::Label::new(egui::RichText::new(said).color(crate::style::pal().muted)).wrap());
                            });
                        } else {
                            tb.full(|ui| parts_rows(ui, &mut d.t.parts, &fields, &texts));
                        }
                        if let Some(host) = host.filter(|_| d.t.family.is_none()) {
                            let says = d.t.text(&model, host, &Rooms::new(&model)).replace('\n', " / ");
                            tb.shown(t("Preview"), &says);
                        }
                        let label = tf("Default for {}", &[&kind_words(&d.t.of, true)]);
                        if d.t.of == bimcraft_core::schedule::MULTI {
                            tb.check_about(&label, &mut d.default, t("For kinds with no default tag type of their own."));
                        } else {
                            tb.check(&label, &mut d.default);
                        }
                        if d.t.family.is_none() {
                            tb.group("Graphics");
                            let own = t("Drawing's lettering").to_string();
                            let texts: Vec<String> = std::iter::once(own.clone()).chain(model.text_types.keys().cloned()).collect();
                            let mut now = d.t.text_type.clone().unwrap_or_else(|| own.clone());
                            tb.pick(t("Text Type"), &mut now, &texts);
                            d.t.text_type = (now != own).then_some(now);
                            let shapes: Vec<String> = TagShape::ALL.iter().map(|s| t(s.name()).to_string()).collect();
                            let mut now = t(d.t.shape.name()).to_string();
                            tb.pick(t("Shape"), &mut now, &shapes);
                            d.t.shape = TagShape::ALL.into_iter().find(|s| t(s.name()) == now).unwrap_or(d.t.shape);
                            let mut wraps = d.t.width.is_some();
                            tb.check(t("Break Long Lines"), &mut wraps);
                            d.t.width = wraps.then(|| d.t.width.unwrap_or(keynotes::WIDTH));
                            if let Some(width) = &mut d.t.width {
                                let wide = DragValue::new(width).range(MIN_WIDTH..=MAX_WIDTH).speed(0.5).max_decimals(1).suffix(" mm");
                                tb.drag(t("Width on Paper"), wide);
                            }
                            let stand =
                                [(TextAlign::Left, msg!("Left")), (TextAlign::Center, msg!("Center")), (TextAlign::Right, msg!("Right"))];
                            one_of(tb, msg!("Text Alignment"), &mut d.t.align, &stand);
                            let mut clear = d.t.background == TagBackground::Clear;
                            tb.check(t("Transparent Background"), &mut clear);
                            d.t.background = if clear { TagBackground::Clear } else { TagBackground::Solid };
                        }
                        tb.group("Placement");
                        one_of(tb, msg!("Position"), &mut d.t.position, &TagPosition::ALL.map(|p| (p, p.name())));
                        // Beside and Centered keep no gap: the first is as far as a tag of no type, the second on the middle.
                        if !matches!(d.t.position, TagPosition::Beside | TagPosition::Centered) {
                            let gap =
                                crate::textformat::on_paper(DragValue::new(&mut d.t.gap).range(0.0..=MAX_GAP).speed(0.1), model.units);
                            tb.drag(t("Gap on Paper"), gap);
                        }
                        let lies = [
                            (TagOrientation::Horizontal, msg!("Horizontal")),
                            (TagOrientation::Vertical, msg!("Vertical")),
                            (TagOrientation::Model, msg!("Model")),
                        ];
                        one_of(tb, msg!("Orientation of New Tags"), &mut d.t.orientation, &lies);
                        if d.t.of == "window" {
                            tb.check(t("One Tag for Joined Windows"), &mut d.t.whole_unit);
                        }
                        one_of(tb, msg!("Leader"), &mut d.t.leader, &TagLeader::ALL.map(|l| (l, l.name())));
                        one_of(tb, "Leader Arrowhead", &mut d.t.leader_arrowhead, &crate::spots::ARROWHEADS);
                        if d.t.leader_arrowhead != Arrowhead::None {
                            let size = DragValue::new(&mut d.t.arrowhead_size).range(0.0..=MAX_HEAD).speed(0.1);
                            let size = crate::textformat::on_paper(size, model.units);
                            tb.drag(t("Arrowhead Size"), size);
                        }
                    });
                    typeprops::error(ui, d.error.as_deref());
                });
                crate::popup::footer(ui, |ui| (ok, cancel, apply) = typeprops::foot(ui));
            });
        if cancel || r.should_close() {
            return;
        }
        let shown = |app: &BimApp, name: &str, d: &TagTypeDialog| TagTypeDialog::new(&app.session.model, name, d.elements.clone());
        match asked {
            Some(Head::Switch(name)) => d = shown(self, &name, &d).unwrap_or(d),
            Some(Head::Duplicate(name)) => match self.exec("tag_type", &d.params(&name, false)) {
                Ok(_) => d = shown(self, &name, &d).unwrap_or(d),
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match self.exec("tag_type", &json!({"name": d.name, "rename": to})) {
                Ok(_) => {
                    if self.types.get("tag") == Some(&d.name) {
                        self.types.insert("tag", to.clone());
                    }
                    d.name = to;
                    d.naming = Naming::None;
                    d.error = None;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        ok |= edit.is_some();
        if ok || apply {
            let was = model.tag_defaults.values().any(|n| *n == d.name);
            let changed = model.tag_types.get(&d.name) != Some(&d.t) || was != d.default;
            let mut result = if changed { self.exec("tag_type", &d.params(&d.name, d.default)).map(|_| ()) } else { Ok(()) };
            let moved: Vec<Id> = d
                .elements
                .iter()
                .copied()
                .filter(|id| {
                    matches!(self.session.model.elements.get(*id),
                        Some(Element::Tag(t)) if t.type_name.as_deref() != Some(d.name.as_str()))
                })
                .collect();
            if ok && result.is_ok() && !moved.is_empty() {
                result = self.exec("modify", &json!({"ids": moved, "type": d.name})).map(|_| ());
            }
            match result {
                Ok(()) if edit.is_some() => {
                    if let Some(f) = edit {
                        self.edit_family(&f);
                    }
                    return;
                }
                Ok(()) if ok => return,
                Ok(()) => d.error = None,
                Err(e) => d.error = Some(e),
            }
        }
        self.tag_type_dialog = Some(d);
    }
}
