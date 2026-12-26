//! The Keynote tool: a click numbers the layer, the trim or the element under the pointer, or, with a number picked in the Options
//! Bar, the place itself. What has no number yet, and a tag whose number is to change, is asked in a small dialog, which says
//! whose the number is before it changes every tag of that. What a tag says is the core's (`bimcraft_core::classification::keynotes::tags`).

use bimcraft_core::classification::Table;
use bimcraft_core::classification::keynotes::KEYNOTE;
use bimcraft_core::classification::keynotes::tags::{self as keynotes, Keeper, Note};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model, Tag};
use bimcraft_i18n::msg;
use egui::{Align, Context, Id as UiId, Layout, RichText, Ui, vec2};
use serde_json::json;

use crate::classification::{ClassificationManager, Tab};
use crate::key_tables::{Picked, Words, pick_row};
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::tagtypes::kind_words;
use crate::{BimApp, Sheet, Status, Tool};

/// How wide the Options Bar's list of numbers is.
const NOTE_WIDTH: f32 = 220.0;

/// What the dialog gives a number to.
#[derive(Clone, Debug, PartialEq)]
enum For {
    /// A tag not placed yet: what was clicked, in which view, at which point of it.
    New { host: Id, view: Id, at: P2 },
    /// A tag there is.
    Tag(Id),
}

/// Keynote, while it asks for a number.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeynoteDialog {
    of: For,
    /// The tag it is about, as it is or would be placed.
    tag: Tag,
    key: Option<String>,
    /// The number for this place alone.
    here: bool,
    error: Option<String>,
}

/// The keynote tag `tag`, the tool's in hand, would be on element `host` at `at` of view `view`: of its layer there, or, `whole`, of
/// all of it. None where it has no number and nothing to keep one.
pub(crate) fn keynote_at(m: &Model, tag: &Tag, host: Id, view: Id, at: P2, whole: bool) -> Option<Tag> {
    if matches!(m.elements.get(host), None | Some(Element::Tag(_))) {
        return None;
    }
    let on = m.keynote_tag(Tag { host: m.guid(host), ..tag.clone() }, m.guid(view), (!whole).then_some(at), None).ok()?;
    (m.tagged_keynote(&on).is_some() || m.keynote_keeper(&on).is_some()).then_some(on)
}

/// Whether element `id` is drawn detail, which has no type or material of its own to keep a number: a click on it asks for a note on that
/// place.
pub(crate) fn is_detail(m: &Model, id: Id) -> bool {
    matches!(m.elements.get(id), Some(Element::FilledRegion(_) | Element::DetailLine(_)))
}

/// Why the dialog asks: `keeper` has no number, or has `now`.
fn said(keeper: &Keeper, now: Option<&str>) -> String {
    let name = match keeper {
        Keeper::Material(name) => tf("Material “{}”", &[name]),
        Keeper::Type(_, category, name) => tf("{} type “{}”", &[&kind_words(category, false), name]),
        Keeper::Element(_) => t("This element").into(),
        Keeper::Place => return t("A note on this place").into(),
    };
    match now {
        Some(key) => tf("{} has keynote number {}.", &[&name, key]),
        None => tf("{} has no keynote number yet.", &[&name]),
    }
}

/// What giving `keeper` a number does, and what `key` does there: `None` for a note on a place, which has one tag.
fn everywhere(keeper: &Keeper, key: Option<&str>) -> Option<(String, Option<String>)> {
    let (what, shows) = match keeper {
        Keeper::Material(name) => {
            (tf("Give this number to “{}” everywhere", &[name]), msg!("Every keynote on this material shows {}, in every view."))
        }
        Keeper::Type(_, _, name) => {
            (tf("Give this number to “{}” everywhere", &[name]), msg!("Every keynote on this type shows {}, in every view."))
        }
        Keeper::Element(_) => {
            (t("Give this number to this element").into(), msg!("Every keynote on this element shows {}, in every view."))
        }
        Keeper::Place => return None,
    };
    Some((what, key.map(|k| tf(shows, &[k]))))
}

/// A line under a choice, saying what it does.
fn under(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
        ui.add(egui::Label::new(RichText::new(text).color(pal().muted)).wrap());
    });
}

/// What number `key` of the list says.
fn text_of<'a>(m: &'a Model, key: &str) -> Option<&'a str> {
    m.keynote_row(key).ok().map(|i| i.title.as_str())
}

/// A number picked from `list`, with the words of each; `nothing` for none.
fn pick_number(ui: &mut Ui, salt: &str, list: &Table, now: Option<&str>, label: &str, nothing: &str) -> Option<Picked> {
    let rows = || list.items.iter().map(|i| (i.code.as_str(), i.title.clone())).collect();
    pick_row(ui, salt, (list.items.len(), &rows), now, false, &Words { label, nothing, edit: Some(t("Edit Keynotes…")) })
}

impl BimApp {
    /// The number the Options Bar has for notes on places; none while the tool names what is under the pointer.
    pub(crate) fn keynote_of_place(&self) -> Option<&String> {
        let (_, list) = keynotes::list(&self.session.model)?;
        self.keynote_note.as_ref().filter(|k| list.items.iter().any(|i| i.code == **k))
    }

    /// The tag a click at `at` of view `view`, over `host`, would place, for its preview.
    pub(crate) fn keynote_previewed(&self, host: Option<Id>, view: Id, at: P2) -> Option<Tag> {
        let m = &self.session.model;
        let tag = self.material_tag_in_hand(view);
        match self.keynote_of_place() {
            Some(key) => Some(Tag {
                view: Some(m.guid(view)),
                note: Some(Note { key: key.clone(), title: text_of(m, key).unwrap_or_default().to_string(), at }),
                ..tag
            }),
            None => keynote_at(m, &tag, host?, view, at, self.keynote_whole),
        }
    }

    /// Whether the tool in hand lights one layer of what is under the pointer, not all of it.
    pub(crate) fn lights_a_layer(&self, host: Option<Id>, view: Id, at: P2) -> bool {
        match self.tool {
            Tool::MaterialTag => true,
            Tool::Keynote => self.keynote_previewed(host, view, at).is_some_and(|t| t.part.is_some()),
            _ => false,
        }
    }

    /// A click of the Keynote tool at `at` of view `view`, over `host`.
    pub(crate) fn keynote_click(&mut self, host: Option<Id>, view: Id, at: P2) {
        if keynotes::list(&self.session.model).is_none_or(|(_, l)| l.items.is_empty()) {
            self.open_keynotes_to_number();
            return;
        }
        if let Some(key) = self.keynote_of_place().cloned() {
            self.keynote_place(view, json!({"note": key, "at": [at.0, at.1]}));
            return;
        }
        let Some(host) = host else { return };
        if is_detail(&self.session.model, host) {
            let note = Some(Note { key: String::new(), title: String::new(), at });
            let tag = Tag { view: Some(self.session.model.guid(view)), note, ..self.material_tag_in_hand(view) };
            self.keynote_dialog = Some(KeynoteDialog { of: For::New { host, view, at }, tag, key: None, here: true, error: None });
            return;
        }
        let Some(tag) = self.keynote_previewed(Some(host), view, at) else { return };
        if self.session.model.tagged_keynote(&tag).is_some() {
            let asked = self.keynote_asked(host, at);
            self.keynote_place(view, asked);
        } else {
            self.keynote_dialog = Some(KeynoteDialog { of: For::New { host, view, at }, tag, key: None, here: false, error: None });
        }
    }

    /// What `tag` is asked for `host` clicked at `at`.
    fn keynote_asked(&self, host: Id, at: P2) -> serde_json::Value {
        let mut p = json!({"ids": [host], "keynote": true});
        if !self.keynote_whole {
            p["at"] = json!([at.0, at.1]);
        }
        p
    }

    /// Place one in view `view`, as the Options Bar and the Type Selector say.
    fn keynote_place(&mut self, view: Id, mut p: serde_json::Value) -> bool {
        let has_type = |app: &BimApp| app.session.model.tag_types.values().any(|t| t.of == keynotes::KIND);
        if !has_type(self) {
            self.run("tag_type", json!({"starters": true}));
        }
        let m = &self.session.model;
        p[if m.vertical_view(m.guid(view)) { "view" } else { "level" }] = json!(view);
        if matches!(self.sheet, Sheet::Ceiling(_)) {
            p["ceiling"] = json!(true);
        }
        if let Some(o) = self.tag_orientation {
            p["orientation"] = json!(o);
        }
        if let Some(name) = self.material_tag_in_hand(view).type_name {
            p["type"] = json!(name);
        }
        self.run("tag", p).is_some()
    }

    /// The Classification Manager, on the project's keynotes.
    pub(crate) fn open_keynotes_to_number(&mut self) {
        let d = self.classification.get_or_insert_with(|| ClassificationManager::new(&self.session.model));
        (d.system, d.tab) = (KEYNOTE.to_string(), Tab::Setup);
        self.status = Status {
            text: t("Load your keynotes here, or write them, then number the drawing.").into(),
            error: false,
            folders: Vec::new(),
        };
    }

    /// The one keynote tag selected.
    pub(crate) fn keynote_selected(&self) -> Option<Id> {
        let [id] = self.selection[..] else { return None };
        matches!(self.session.model.elements.get(id), Some(Element::Tag(t)) if self.session.model.tags_keynote(t)).then_some(id)
    }

    /// Ask which number keynote tag `id` is to say.
    pub(crate) fn change_keynote(&mut self, id: Id) {
        let m = &self.session.model;
        let Some(Element::Tag(tag)) = m.elements.get(id) else { return };
        if keynotes::list(m).is_none() {
            self.open_keynotes_to_number();
            return;
        }
        let key = m.tagged_keynote(tag).map(|k| k.number.to_string());
        self.keynote_dialog = Some(KeynoteDialog { of: For::Tag(id), tag: tag.clone(), key, here: false, error: None });
    }

    /// The Options Bar's: what the tool numbers.
    pub(crate) fn keynote_options(&mut self, ui: &mut Ui) {
        let model = std::sync::Arc::clone(&self.session.model);
        let Some((_, list)) = keynotes::list(&model).filter(|(_, l)| !l.items.is_empty()) else {
            ui.label(RichText::new(t("The project has no keynotes yet.")).color(pal().muted));
            if ui.button(t("Load or Write Keynotes…")).clicked() {
                self.open_keynotes_to_number();
            }
            return;
        };
        // Another parameter has the name of the one that holds a number: only places can be numbered.
        if let Some(name) = keynotes::in_the_way(&model) {
            let why = tf("“{}” is a parameter of another kind here. Rename it in Project Parameters to number elements.", &[&name]);
            ui.label(RichText::new(why).color(pal().error));
            ui.separator();
        }
        let on_place = self.keynote_of_place().is_some();
        ui.add_enabled(!on_place, egui::Checkbox::new(&mut self.keynote_whole, t("Whole Element")))
            .on_hover_text(t("Number the element, not the layer under the pointer. Tab switches between them."));
        ui.separator();
        ui.label(t("Note:"));
        let now = self.keynote_of_place().cloned();
        let under = t("What Is Under the Pointer");
        let picked = ui
            .allocate_ui(vec2(NOTE_WIDTH, ui.spacing().interact_size.y), |ui| {
                pick_number(ui, "keynote-tool", list, now.as_deref(), t("Note:"), under)
            })
            .inner;
        match picked {
            Some(Picked::Key(key)) => self.keynote_note = Some(key),
            Some(Picked::Nothing) => self.keynote_note = None,
            Some(Picked::EditTable) => self.open_keynotes_to_number(),
            None => {}
        }
    }

    pub(crate) fn keynote_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.keynote_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        // The tag, or the list, may have gone meanwhile, by an undo.
        let gone = match d.of {
            For::Tag(id) => !matches!(model.elements.get(id), Some(Element::Tag(t)) if *t == d.tag),
            For::New { host, .. } => !model.elements.contains_key(host),
        };
        let Some((_, list)) = keynotes::list(&model).filter(|_| !gone) else { return };
        let keeper = model.keynote_keeper(&d.tag);
        let title = if matches!(d.of, For::Tag(_)) { msg!("Change Keynote") } else { msg!("Keynote") };
        let (mut ok, mut cancel, mut edit) = (false, false, false);
        // Enter is the open list's while there is one.
        let entered = !egui::Popup::is_any_open(ctx) && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let r = Modal::new(UiId::unique("keynote"), t(title)).width(440.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                match &keeper {
                    Some(k) => ui.label(RichText::new(said(k, model.tagged_keynote(&d.tag).map(|k| k.number))).strong()),
                    None => ui.label(RichText::new(t("This has no type or material to keep a number.")).color(pal().muted)),
                };
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(t("Number:"));
                    match pick_number(ui, "keynote-dialog", list, d.key.as_deref(), t("Number:"), t("(none)")) {
                        Some(Picked::Key(key)) => (d.key, d.error) = (Some(key), None),
                        Some(Picked::Nothing) => d.key = None,
                        Some(Picked::EditTable) => edit = true,
                        None => {}
                    }
                });
                if let Some(text) = d.key.as_deref().and_then(|k| text_of(&model, k)) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t("Note:")).color(pal().muted));
                        ui.add(egui::Label::new(text).wrap());
                    });
                }
                if let Some((what, shows)) = keeper.as_ref().and_then(|k| everywhere(k, d.key.as_deref())) {
                    ui.add_space(8.0);
                    ui.radio_value(&mut d.here, false, what);
                    if let Some(shows) = shows {
                        under(ui, &shows);
                    }
                    ui.add_space(4.0);
                    ui.radio_value(&mut d.here, true, t("Only this keynote"));
                    under(ui, t("It becomes a note on this spot and no longer follows the element. The others are unchanged."));
                }
                if let Some(e) = &d.error {
                    ui.colored_label(pal().error, e);
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    cancel = ui.button(t("Cancel")).clicked();
                    let button = match d.key {
                        Some(_) => egui::Button::new(RichText::new(t("OK")).color(egui::Color32::WHITE)).fill(pal().accent),
                        None => egui::Button::new(t("OK")),
                    };
                    ok = ui.add_enabled(d.key.is_some(), button).clicked() || entered && d.key.is_some();
                });
            });
        });
        if cancel || r.should_close() {
            return;
        }
        if edit {
            self.open_keynotes_to_number();
            return;
        }
        if let Some(key) = d.key.clone().filter(|_| ok) {
            let here = d.here || keeper.is_none();
            let done = match d.of {
                For::Tag(id) => self.run("keynote", json!({"id": id, "key": key, "here": here})).is_some(),
                For::New { view, at, .. } if here => self.keynote_place(view, json!({"note": key, "at": [at.0, at.1]})),
                For::New { host, view, at } => {
                    let mut p = self.keynote_asked(host, at);
                    p["key"] = json!(key);
                    self.keynote_place(view, p)
                }
            };
            if done {
                return;
            }
            d.error = Some(self.status.text.clone());
        }
        self.keynote_dialog = Some(d);
    }
}
