//! Starter Library (Manage, and Insert): what a new BIMCraft project starts with, and the projects of the user's own kept as
//! libraries, listed by category with a picture of each entry, and brought into this project with what they need. What it lists
//! is the core's `starters`; Add runs the `starters` command. The list is worked out when the window opens and when the
//! project or the library's file changed, and a picture once, on a thread of its own; nothing of either is done per frame.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Weak};
use std::time::SystemTime;

use bimcraft_core::engine::Session;
use bimcraft_core::files;
use bimcraft_core::library::Kind;
use bimcraft_core::model::Model;
use bimcraft_core::starters::{self, Have, Item, Library, On};
use bimcraft_core::texture::Sampler;
use bimcraft_i18n::msg;
use egui::{
    Align, Align2, Button, Checkbox, Color32, ColorImage, ComboBox, Context, Id as UiId, Layout, Rect, RichText, Role, ScrollArea, Sense,
    TextEdit, TextStyle, TextWrapMode, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};
use serde_json::{Value, json};

use crate::icons::{self, Icon};
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::select_title_block::SelectTitleBlock;
use crate::style::pal;
use crate::{BimApp, Status, big_button};

/// The window is of one size whatever it lists: its width, the categories' and the lists' height, px.
const WIDTH: f32 = 740.0;
const CATEGORIES: f32 = 190.0;
const LIST: f32 = 400.0;
/// A row's height, its picture's side on the screen, and the side it is drawn at.
const ROW: f32 = 44.0;
const PICTURE: f32 = 36.0;
const DRAWN: u32 = 96;

/// An entry, by its category and its name.
type Key = (String, String);

/// The tool that opened the window, which takes what is added.
pub(crate) enum Back {
    /// None: the window stays open for more.
    Stay,
    /// Load Family, placing a component: the Component tool takes the family.
    Component,
    /// Select Title Block, which comes back with the title block picked.
    TitleBlock(SelectTitleBlock),
}

/// A library read: when its file was last changed, and how much of the file this version couldn't read.
struct Held {
    library: Library,
    changed: Option<SystemTime>,
    left_out: usize,
}

/// The window: the library shown (a file, or BIMCraft's own), its entries, those chosen, and their pictures.
pub(crate) struct StarterLibrary {
    source: Option<PathBuf>,
    held: Option<Held>,
    reading: Option<Receiver<Result<Held, String>>>,
    pub(crate) error: Option<String>,
    pub(crate) items: Vec<Item>,
    /// What is said under each entry's name.
    under: Vec<String>,
    /// The entries shown, by their place in `items`, and the categories, both worked out for `sought`.
    shown: Vec<usize>,
    groups: Vec<Group>,
    /// The search and the category those were worked out for.
    sought: Option<(String, String)>,
    /// The project the entries were last held against.
    listed: Weak<Model>,
    pub(crate) category: String,
    /// Whether the list of categories has yet to be scrolled to the one shown.
    reveal: bool,
    /// The category clicked while searching, whose heading the entries have yet to be scrolled to.
    heading: Option<String>,
    pub(crate) search: String,
    pub(crate) chosen: BTreeSet<Key>,
    /// Each entry's picture; none for one with nothing to show.
    pictures: HashMap<Key, Option<(TextureHandle, On)>>,
    /// What was brought in beside the project's own from this window, and its name here.
    beside: HashMap<Key, String>,
    /// What the last Add has to say: what came in and uses the project's own in place of the library's.
    pub(crate) note: Option<String>,
    /// What the thread that draws them has done, and the rows it was started for.
    drawing: Option<Drawing>,
    back: Back,
}

/// A category of the library: its key and name, how many entries it has, how many of them the search finds, and how many the
/// project lacks or has otherwise.
pub(crate) struct Group {
    category: String,
    label: String,
    all: usize,
    found: usize,
    pub(crate) missing: usize,
}

/// What the thread that draws pictures sends, and the entries it was started for.
type Drawing = (Receiver<(Key, Option<Drawn>)>, Vec<Key>);

/// A picture as the thread hands it back, and what it stands on.
type Drawn = (ColorImage, On);

fn key(i: &Item) -> Key {
    (i.category.clone(), i.name.clone())
}

fn changed(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// A category's name over its entries.
fn category_label(category: &str) -> String {
    match category {
        "profile" => t("Profiles").to_string(),
        "annotation" => t("Generic Annotation").to_string(),
        // A family's category is `title_block`, an element's `titleblock`.
        other => crate::lang::category(&other.replace('_', ""), true),
    }
}

/// The library in the file at `path`, read as `open` reads a project.
fn read(path: &Path) -> Result<Held, String> {
    let changed = changed(path);
    let mut s = Session::new();
    let reply = s.execute("open", &json!({"path": path.to_string_lossy()})).map_err(|e| e.trim_start_matches("open: ").to_string())?;
    let left_out = reply["left_out"].as_array().map_or(0, Vec::len);
    Ok(Held { library: Library { model: Arc::clone(&s.model), own: false }, changed, left_out })
}

/// The picture of `item`: a material's texture, else what the core draws of it.
fn draw(library: &Library, item: &Item) -> Option<Drawn> {
    let side = DRAWN as usize;
    if item.kind == Kind::Material {
        let m = library.model.materials.get(&item.name)?;
        let sampler = Sampler::new(m.texture.as_ref()?, m.color, &library.model.images)?;
        return Some((ColorImage::from_rgb([side, side], &sampler.swatch(side)), On::Paper));
    }
    let p = starters::picture(library, item, DRAWN)?;
    let side = p.side as usize;
    Some((ColorImage::from_rgba_unmultiplied([side, side], &p.rgba), p.on))
}

impl StarterLibrary {
    /// The entries shown: the category's, or with something typed all whose name, type or category has it.
    pub(crate) fn rows(&self) -> impl Iterator<Item = &Item> {
        self.shown.iter().filter_map(|i| self.items.get(*i))
    }

    /// Works out the entries shown and the categories' counts, where the search, the category or the entries changed.
    fn seek(&mut self) {
        if self.sought.as_ref().is_some_and(|(search, category)| *search == self.search && *category == self.category) {
            return;
        }
        let mut by: BTreeMap<&str, Group> = BTreeMap::new();
        for i in &self.items {
            let g = by.entry(&i.category).or_insert_with(|| Group {
                category: i.category.clone(),
                label: category_label(&i.category),
                all: 0,
                found: 0,
                missing: 0,
            });
            g.all += 1;
            g.missing += usize::from(!self.here(i));
        }
        let find = self.search.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&find);
        let (mut shown, mut category) = (Vec::new(), self.category.clone());
        // While a file is read there is nothing yet, and the category asked for is kept.
        if !by.is_empty() && !by.contains_key(category.as_str()) {
            let first = by.values().min_by_key(|g| crate::lang::sort_key(&g.label));
            category = first.map_or_else(String::new, |g| g.category.clone());
        }
        for (at, i) in self.items.iter().enumerate() {
            let Some(g) = by.get_mut(i.category.as_str()) else { continue };
            let is =
                if find.is_empty() { i.category == category } else { has(&i.name) || i.types.iter().any(|(t, _)| has(t)) || has(&g.label) };
            if is {
                shown.push(at);
                g.found += 1;
            }
        }
        let mut groups: Vec<Group> = by.into_values().collect();
        groups.sort_by_key(|g| crate::lang::sort_key(&g.label));
        (self.shown, self.groups, self.category) = (shown, groups, category);
        self.sought = Some((self.search.clone(), self.category.clone()));
    }

    /// Whether the project has entry `i` as the library does, its own or one brought in beside its own.
    fn here(&self, i: &Item) -> bool {
        i.have == Have::Same || self.beside.contains_key(&key(i))
    }

    /// Whether every entry shown has its picture, or was found to have none (tests wait for it).
    #[cfg(test)]
    pub(crate) fn settled(&self) -> bool {
        self.reading.is_none() && self.drawing.is_none() && self.rows().all(|i| self.pictures.contains_key(&key(i)))
    }

    /// The library `source` shown in place of the one that was.
    fn show(&mut self, ctx: &Context, source: Option<PathBuf>, language: bimcraft_core::language::Language) {
        (self.held, self.reading, self.error, self.drawing) = (None, None, None, None);
        self.items.clear();
        self.sought = None;
        self.note = None;
        self.beside.clear();
        self.chosen.clear();
        self.pictures.clear();
        self.listed = Weak::new();
        match &source {
            None => self.held = Some(Held { library: starters::own(language), changed: None, left_out: 0 }),
            Some(path) => self.start_reading(ctx, path.clone()),
        }
        self.source = source;
    }

    /// Reads the file at `path` on a thread of its own: a library may be a big project.
    fn start_reading(&mut self, ctx: &Context, path: PathBuf) {
        let (tx, rx) = channel();
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new().name("starter-library".into()).spawn(move || {
            let _ = tx.send(read(&path));
            wake.request_repaint();
        });
        match spawned {
            Ok(_) => self.reading = Some(rx),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Takes the library read, holds its entries against project `m` when either changed, and has the pictures of the rows
    /// shown drawn.
    fn refresh(&mut self, ctx: &Context, m: &Arc<Model>) {
        if let Some(rx) = &self.reading {
            let answer = match rx.try_recv() {
                Ok(answer) => Some(answer),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(t("The read stopped without an answer.").to_string())),
            };
            if let Some(answer) = answer {
                self.reading = None;
                self.pictures.clear();
                self.listed = Weak::new();
                match answer {
                    Ok(held) => self.held = Some(held),
                    Err(e) => (self.held, self.error) = (None, Some(e)),
                }
            }
        }
        let Some(held) = &self.held else { return };
        if self.listed.as_ptr() != Arc::as_ptr(m) {
            self.items = starters::list(&held.library, m);
            self.under = beneath(&self.items, held, m);
            self.listed = Arc::downgrade(m);
            self.sought = None;
            // What was brought in beside the project's own and is gone since is offered again.
            let kinds: HashMap<Key, &Kind> = self.items.iter().map(|i| (key(i), &i.kind)).collect();
            self.beside.retain(|k, name| kinds.get(k).is_some_and(|kind| m.library.id(kind, name).is_some()));
            // What came into the project meanwhile isn't chosen any more.
            let offered: BTreeSet<Key> = self.items.iter().filter(|i| !self.here(i)).map(key).collect();
            self.chosen.retain(|k| offered.contains(k));
        }
        self.seek();
        self.draw_pictures(ctx);
    }

    /// Draws the pictures of the rows shown that have none yet on a thread, one after another, and takes what it has done.
    fn draw_pictures(&mut self, ctx: &Context) {
        if let Some((rx, _)) = &self.drawing {
            loop {
                match rx.try_recv() {
                    Ok((k, image)) => {
                        let shown = image
                            .map(|(image, on)| (ctx.load_texture(format!("starter-{}-{}", k.0, k.1), image, TextureOptions::LINEAR), on));
                        self.pictures.insert(k, shown);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        // What it didn't get to (it stopped) has no picture.
                        for k in self.drawing.take().map_or(Vec::new(), |(_, todo)| todo) {
                            self.pictures.entry(k).or_insert(None);
                        }
                        break;
                    }
                }
            }
        }
        let todo: Vec<Item> = self.rows().filter(|i| !self.pictures.contains_key(&key(i))).cloned().collect();
        // Other rows are shown than those being drawn: those go first now (the thread stops where nobody listens).
        let drawn = |i: &Item| self.drawing.as_ref().is_some_and(|(_, for_)| for_.contains(&key(i)));
        let Some(held) = self.held.as_ref().filter(|_| !todo.iter().all(drawn)) else { return };
        let (tx, rx) = channel();
        let (library, wake) = (held.library.clone(), ctx.clone());
        let keys = todo.iter().map(key).collect();
        let spawned = std::thread::Builder::new().name("starter-pictures".into()).spawn(move || {
            for i in todo {
                let image = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw(&library, &i))).ok().flatten();
                if tx.send((key(&i), image)).is_err() {
                    return;
                }
                wake.request_repaint();
            }
            drop(tx);
            wake.request_repaint();
        });
        if spawned.is_ok() {
            self.drawing = Some((rx, keys));
        }
    }
}

impl BimApp {
    /// The ribbon's Starter Library button, on Manage and on Insert.
    pub(crate) fn starter_library_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Starter Library: the families, types and materials a new project starts with, and those of your own library files, brought into this project"
        );
        if big_button(ui, Icon::StarterLibrary, "Starter Library", self.starter_library.is_some(), tip).clicked() {
            self.open_starter_library(ui.ctx(), None, Back::Stay);
        }
    }

    /// Opens the Starter Library on `category` (none, its first), for the tool `back`; on the library shown last.
    pub(crate) fn open_starter_library(&mut self, ctx: &Context, category: Option<&str>, back: Back) {
        let mut d = StarterLibrary {
            source: None,
            held: None,
            reading: None,
            error: None,
            items: Vec::new(),
            under: Vec::new(),
            shown: Vec::new(),
            groups: Vec::new(),
            sought: None,
            listed: Weak::new(),
            category: category.unwrap_or_default().to_string(),
            reveal: true,
            heading: None,
            search: String::new(),
            chosen: BTreeSet::new(),
            pictures: HashMap::new(),
            beside: HashMap::new(),
            note: None,
            drawing: None,
            back,
        };
        let source = self.library_shown.clone().filter(|p| self.library_files.contains(p));
        d.show(ctx, source, self.session.model.language);
        self.starter_library = Some(d);
    }

    /// The project or template at `path` kept as a library, and shown.
    pub(crate) fn add_library_file(&mut self, ctx: &Context, path: PathBuf) {
        if !self.library_files.contains(&path) {
            self.library_files.push(path.clone());
        }
        self.library_shown = Some(path.clone());
        let language = self.session.model.language;
        if let Some(d) = &mut self.starter_library {
            d.show(ctx, Some(path), language);
        }
    }

    /// Entries `chosen` of the window's library brought into the project in one step, those the project has otherwise beside
    /// its own under another name: what the command replied.
    fn add_starters(&mut self, d: &mut StarterLibrary, chosen: &BTreeSet<Key>) -> Option<Value> {
        let names: Vec<Value> = chosen.iter().map(|(c, n)| json!({"category": c, "name": n})).collect();
        let mut p = json!({"names": names, "existing": "rename"});
        if let (Some(path), Some(held)) = (&d.source, &d.held) {
            p["path"] = json!(path.to_string_lossy());
            // The file as it was read, not read again, unless it was saved since.
            if held.changed.is_some() && held.changed == changed(path) {
                self.session.ready = Some((path.clone(), Arc::clone(&held.library.model)));
            }
        }
        let made = self.run("starters", p);
        self.session.ready = None;
        let Some(made) = made else {
            d.error = Some(std::mem::take(&mut self.status).text);
            return None;
        };
        d.error = None;
        d.chosen.clear();
        for (category, name) in chosen {
            let renamed = made["renamed"].as_array().into_iter().flatten().find(|r| r["from"] == *name && kind_of(d, category, r));
            if let Some(to) = renamed.and_then(|r| r["to"].as_str()) {
                d.beside.insert((category.clone(), name.clone()), to.to_string());
            }
        }
        d.sought = None;
        d.note = uses_yours(&made);
        let what = match chosen.iter().next() {
            Some((_, name)) if chosen.len() == 1 => named_here(&made, name),
            _ => chosen.len().to_string(),
        };
        let mut text = tf("Added {} to the project", &[&what]);
        // The file's own left-outs are said in the window; these are what couldn't come.
        let left = made["left_out"].as_array().map_or(0, Vec::len);
        if left > 0 {
            text += ". ";
            text += &tf("{} left out: this BIMCraft can't read them.", &[&left.to_string()]);
        }
        if let Some(note) = &d.note {
            text += ". ";
            text += note;
        }
        self.status = Status { text, error: false, folders: Vec::new() };
        Some(made)
    }

    /// What was added handed to the tool that opened the window; whether the window closes for it.
    fn starters_to_tool(&mut self, d: &mut StarterLibrary, chosen: &BTreeSet<Key>, made: &Value) -> bool {
        let m = Arc::clone(&self.session.model);
        let first = |of: &dyn Fn(&bimcraft_core::family::Family) -> bool| {
            chosen.iter().map(|(_, n)| named_here(made, n)).find_map(|n| {
                let f = m.families.get(&n).filter(|f| of(f))?;
                Some((n, f.types.keys().next()?.clone()))
            })
        };
        match &mut d.back {
            Back::Stay => false,
            Back::Component => {
                let placed = first(&|f| !f.category.hosted() && !f.is_paper() && !f.is_profile());
                let got = placed.is_some();
                if let Some((family, ty)) = placed {
                    self.reveal_family(&family);
                    self.component = Some((family, ty));
                }
                got
            }
            Back::TitleBlock(select) => {
                let Some((family, ty)) = first(&|f| f.is_title_block()) else { return false };
                select.picked = Some(format!("{family}: {ty}"));
                true
            }
        }
    }

    /// The Starter Library window, while it's open.
    pub(crate) fn starter_library_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.starter_library.take() else { return };
        let m = Arc::clone(&self.session.model);
        d.refresh(ctx, &m);
        let (mut close, mut add, mut more, mut forget) = (false, None, false, false);
        let mut pick: Option<Option<PathBuf>> = None;
        let kept = self.library_files.clone();
        let r = Modal::new(UiId::unique("starter-library"), t("Starter Library")).width(WIDTH).min_height(LIST + 90.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.horizontal(|ui| {
                    sources(ui, &d, &kept, &mut pick, &mut more, &mut forget);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let hint = t("Search every category");
                        let r = ui.add(TextEdit::singleline(&mut d.search).hint_text(hint).desired_width(220.0));
                        r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, hint));
                    });
                });
                ui.separator();
                ui.allocate_ui_with_layout(vec2(ui.available_width(), LIST), Layout::left_to_right(Align::Min), |ui| {
                    ui.allocate_ui_with_layout(vec2(CATEGORIES, LIST), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_size(vec2(CATEGORIES, LIST));
                        ScrollArea::vertical().id_salt("starter-categories").auto_shrink([false, false]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let searching = !d.search.trim().is_empty();
                            let mut clicked = None;
                            for g in &d.groups {
                                let on = !searching && d.category == g.category;
                                let r = category_row(ui, g, searching, on);
                                // Opened on a category further down, the list shows it.
                                if on && std::mem::take(&mut d.reveal) {
                                    r.scroll_to_me(Some(Align::Center));
                                }
                                if r.clicked() {
                                    clicked = Some((g.category.clone(), g.found));
                                }
                            }
                            // While searching, a click goes to that category's hits.
                            match clicked {
                                Some((category, found)) if searching => d.heading = (found > 0).then_some(category),
                                Some((category, _)) => d.category = category,
                                None => {}
                            }
                        });
                    });
                    ui.separator();
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), LIST), Layout::top_down(Align::Min), |ui| {
                        ui.set_min_height(LIST);
                        // A category or a letter typed since this frame began shows now, not on the next.
                        d.seek();
                        let salt = ("starter-entries", &d.category, d.search.is_empty());
                        ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            entries(ui, &mut d, &mut add);
                        });
                    });
                });
                if let Some(held) = d.held.as_ref().filter(|h| h.left_out > 0) {
                    let text = tf("{} things in this file are left out: this BIMCraft can't read them.", &[&held.left_out.to_string()]);
                    ui.label(RichText::new(text).color(pal().muted));
                }
                if let Some(note) = &d.note {
                    ui.add(egui::Label::new(RichText::new(note).color(pal().muted)).wrap());
                }
                if let Some(e) = &d.error {
                    ui.add(egui::Label::new(RichText::new(e).color(pal().error)).wrap());
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.horizontal(|ui| {
                    let n = d.chosen.len();
                    ui.label(RichText::new(tf("{} chosen", &[&n.to_string()])).color(pal().muted));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.button(t("Close")).clicked();
                        if ui.add_enabled(n > 0, Button::new(t("Add to Project"))).clicked() {
                            add = Some(d.chosen.clone());
                        }
                    });
                });
            });
        });
        if let Some(chosen) = add
            && let Some(made) = self.add_starters(&mut d, &chosen)
        {
            close |= self.starters_to_tool(&mut d, &chosen, &made);
            // Its file saved since it was read: read it again, so the window shows what the command took.
            if let (Some(path), Some(held)) = (d.source.clone(), &d.held)
                && held.changed != changed(&path)
            {
                d.start_reading(ctx, path);
            }
        }
        if forget && let Some(path) = &d.source {
            self.library_files.retain(|p| p != path);
            pick = Some(None);
        }
        if let Some(source) = pick {
            self.library_shown = source.clone();
            d.show(ctx, source, m.language);
        }
        if more {
            let kinds = [files::PROJECT, files::TEMPLATE, files::OLD_PROJECT];
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft project or template"), &kinds);
            let c = ctx.clone();
            self.ask_file(ctx, dialog, false, move |app, path| app.add_library_file(&c, path));
        }
        if close || r.should_close() {
            if let Back::TitleBlock(select) = d.back {
                self.select_title_block = Some(select);
            }
        } else {
            self.starter_library = Some(d);
        }
    }
}

/// What the library's `name` is called in the project after the command that replied `made`.
fn named_here(made: &Value, name: &str) -> String {
    let renamed = made["renamed"].as_array().into_iter().flatten().find(|r| r["from"] == name).and_then(|r| r["to"].as_str());
    renamed.unwrap_or(name).to_string()
}

/// Whether row `r` of the command's reply is of the kind `category` lists.
fn kind_of(d: &StarterLibrary, category: &str, r: &Value) -> bool {
    d.items.iter().any(|i| i.category == category && r["from"] == i.name && r["kind"] == i.kind.label())
}

/// What the command that replied `made` brought in that uses the project's own where the library's differs, in words.
fn uses_yours(made: &Value) -> Option<String> {
    const SAID: usize = 3;
    let rows: Vec<(&str, &str)> =
        made["uses_yours"].as_array()?.iter().filter_map(|r| Some((r["name"].as_str()?, r["uses"].as_str()?))).collect();
    let mut text: Vec<String> = rows
        .iter()
        .take(SAID)
        .map(|(name, uses)| tf("{} uses this project's {}, which differs from the library's.", &[name, uses]))
        .collect();
    if rows.len() > SAID {
        text.push(tf("And {} more like it.", &[&(rows.len() - SAID).to_string()]));
    }
    (!text.is_empty()).then(|| text.join(" "))
}

/// The library shown, in a list: BIMCraft's, the user's files by name, and Add Library….
fn sources(ui: &mut Ui, d: &StarterLibrary, files: &[PathBuf], pick: &mut Option<Option<PathBuf>>, more: &mut bool, forget: &mut bool) {
    let label = |p: &Path| p.file_stem().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
    let shown = d.source.as_deref().map_or_else(|| "BIMCraft".to_string(), label);
    let r = ComboBox::from_id_salt("starter-source").selected_text(shown).width(CATEGORIES).truncate().show_ui(ui, |ui| {
        if ui.selectable_label(d.source.is_none(), "BIMCraft").clicked() {
            *pick = Some(None);
        }
        for f in files {
            if ui.selectable_label(d.source.as_ref() == Some(f), label(f)).on_hover_text(f.display().to_string()).clicked() {
                *pick = Some(Some(f.clone()));
            }
        }
        ui.separator();
        *more = ui.selectable_label(false, t("Add Library…")).clicked();
    });
    r.response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Library")));
    r.response.on_hover_text(t("The library shown: BIMCraft's own, or a project or template of yours"));
    if d.source.is_some() {
        let tip = t("Take this library off the list; its file stays");
        *forget = ui.button(t("Remove")).on_hover_text(tip).clicked();
    }
}

/// `text` cut short to `width`, painted from `at` rightwards (or leftwards with `right`) and centred on it; the width it took.
fn line(ui: &Ui, text: RichText, at: egui::Pos2, width: f32, right: bool, ink: Color32) -> f32 {
    let g = WidgetText::from(text).into_galley(ui, Some(TextWrapMode::Truncate), width.max(8.0), TextStyle::Body);
    let size = g.size();
    let align = if right { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
    ui.painter().galley(align.anchor_size(at, size).min, g, ink);
    size.x
}

/// A row's ground: the accent of what is picked, or the light of what the pointer is over.
fn ground(ui: &Ui, rect: Rect, on: bool, hovered: bool) {
    let fill = if on {
        pal().accent.gamma_multiply(0.18)
    } else if hovered {
        pal().hover_fill
    } else {
        return;
    };
    ui.painter().rect_filled(rect, 3.0, fill);
}

/// A category at the left: its name, and in weak ink how many entries it has, or while `searching` how many are found. One with
/// nothing to add, or nothing found, is in weak ink whole.
fn category_row(ui: &mut Ui, g: &Group, searching: bool, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let n = if searching { g.found } else { g.all };
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, format!("{} {n}", g.label)));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    ground(ui, rect, on, r.hovered());
    let count = line(ui, RichText::new(n.to_string()), pos2(rect.right() - 8.0, rect.center().y), 40.0, true, pal().muted);
    let room = rect.width() - count - 24.0;
    let live = if searching { g.found > 0 } else { g.missing > 0 };
    line(ui, RichText::new(&g.label), pos2(rect.left() + 8.0, rect.center().y), room, false, if live { pal().text } else { pal().muted });
    if searching {
        return r;
    }
    r.on_hover_ui(|ui| {
        ui.label(match g.missing {
            0 => t("The project has all of these").to_string(),
            n => tf("{} of {} not in the project", &[&n.to_string(), &g.all.to_string()]),
        });
    })
}

/// The entries shown, under their categories' names when something is searched for.
fn entries(ui: &mut Ui, d: &mut StarterLibrary, add: &mut Option<BTreeSet<Key>>) {
    if d.reading.is_some() && d.items.is_empty() {
        ui.label(RichText::new(t("Reading the library…")).color(pal().muted));
        return;
    }
    let Some(held) = &d.held else { return };
    let searching = !d.search.trim().is_empty();
    let (mut toggled, mut under) = (None, None);
    let mut heading = d.heading.take();
    if d.shown.is_empty() {
        let none = if searching { msg!("Nothing in the library has that name.") } else { msg!("The library has nothing to add.") };
        ui.label(RichText::new(t(none)).color(pal().muted));
    }
    for at in &d.shown {
        let (Some(i), Some(beneath)) = (d.items.get(*at), d.under.get(*at)) else { continue };
        if searching && under != Some(&i.category) {
            ui.add_space(if under.is_some() { 8.0 } else { 0.0 });
            let r = ui.label(RichText::new(category_label(&i.category)).color(pal().muted));
            if heading.take_if(|c| *c == i.category).is_some() {
                r.scroll_to_me(Some(Align::Min));
            }
            under = Some(&i.category);
        }
        let k = key(i);
        let on = d.chosen.contains(&k);
        let row = Row { i, held, under: beneath, beside: d.beside.get(&k).map(String::as_str), on };
        let (r, ticked) = entry(ui, &row, d.pictures.get(&k).and_then(Option::as_ref));
        if d.here(i) {
            continue;
        }
        if r.double_clicked() {
            *add = Some(BTreeSet::from([k]));
        } else if r.clicked() || ticked {
            toggled = Some(k);
        }
    }
    if let Some(k) = toggled
        && !d.chosen.remove(&k)
    {
        d.chosen.insert(k);
    }
}

/// An entry as its row shows it: what is said under its name, what it is called here where it came in beside the project's own,
/// and whether it is chosen.
struct Row<'a> {
    i: &'a Item,
    held: &'a Held,
    under: &'a str,
    beside: Option<&'a str>,
    on: bool,
}

/// An entry's row: its tick box, its picture, its name over its types or its size, and what the project has of it. A click
/// anywhere on it ticks it: the row's answer, and whether the box itself was clicked.
fn entry(ui: &mut Ui, row: &Row<'_>, picture: Option<&(TextureHandle, On)>) -> (egui::Response, bool) {
    let Row { i, held, under, beside, on } = *row;
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let offered = i.have != Have::Same && beside.is_none();
    r.widget_info(|| WidgetInfo::selected(Role::Button, offered, on, &i.name));
    if !ui.is_rect_visible(rect) {
        return (r, false);
    }
    ground(ui, rect, on, offered && r.hovered());
    let y = rect.center().y;
    let mut ticked = false;
    if offered {
        let at = Rect::from_center_size(pos2(rect.left() + 16.0, y), Vec2::splat(18.0));
        let mut on = on;
        let mut child = ui.new_child(UiBuilder::new().max_rect(at).id_salt(("tick", &i.category, &i.name)));
        let tick = child.add(Checkbox::without_text(&mut on));
        tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, tf("Choose {}", &[&i.name])));
        ticked = tick.clicked();
    }
    let square = Rect::from_center_size(pos2(rect.left() + 34.0 + PICTURE / 2.0, y), Vec2::splat(PICTURE));
    paint_picture(ui, i, held, picture, square);

    let (state, tip) = match i.have {
        _ if beside.is_some() => (tf("In project as {}", &[beside.unwrap_or_default()]), ""),
        Have::No => (String::new(), ""),
        Have::Same => (t("In project").to_string(), ""),
        Have::Partly => {
            let n = i.types.iter().filter(|(_, have)| !have).count();
            (tf("{} types not in project", &[&n.to_string()]), msg!("Adding it brings in the types the project's family lacks"))
        }
        Have::Differs | Have::Other => (
            t("Different in project").to_string(),
            msg!("The project has its own of this name, and keeps it: adding brings this one in beside it, under another name"),
        ),
    };
    let taken = if state.is_empty() { 0.0 } else { line(ui, RichText::new(state), pos2(rect.right() - 10.0, y), 170.0, true, pal().muted) };
    let left = square.right() + 10.0;
    let room = rect.right() - 20.0 - taken - left;
    let ink = if offered { pal().text } else { pal().muted };
    if under.is_empty() {
        line(ui, RichText::new(&i.name), pos2(left, y), room, false, ink);
    } else {
        line(ui, RichText::new(&i.name), pos2(left, y - 9.0), room, false, ink);
        line(ui, RichText::new(under).small(), pos2(left, y + 9.0), room, false, pal().muted);
    }
    // The whole of what the row may cut short, and what adding does.
    let r = r.on_hover_ui(|ui| {
        ui.label(RichText::new(&i.name).strong());
        for text in [under, if tip.is_empty() { "" } else { t(tip) }].into_iter().filter(|s| !s.is_empty()) {
            ui.label(text);
        }
    });
    (r, ticked)
}

/// What is said under each entry's name: a family's types, or how thick a wall, floor, roof or ceiling type is.
fn beneath(items: &[Item], held: &Held, m: &Model) -> Vec<String> {
    let thick: HashMap<(&str, &str), f64> = held.library.model.layered_types().map(|(c, name, mm, _)| ((c, name), mm)).collect();
    items
        .iter()
        .map(|i| match &i.kind {
            Kind::Family => i.types.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(", "),
            Kind::Type(c) => thick.get(&(c.as_str(), i.name.as_str())).map_or_else(String::new, |mm| m.units.length(*mm)),
            _ => String::new(),
        })
        .collect()
}

/// An entry's picture in `at`: what was drawn of it, a material's colour, or else its category's icon.
fn paint_picture(ui: &Ui, i: &Item, held: &Held, picture: Option<&(TextureHandle, On)>, at: Rect) {
    let p = ui.painter();
    match (picture, held.library.model.materials.get(&i.name).filter(|_| i.kind == Kind::Material)) {
        (Some((texture, on)), material) => {
            // A thing stands on what the 3D view's ground is; a sheet is white, and has its own edge.
            if *on == On::Canvas {
                p.rect_filled(at, 2.0, crate::canvas::color(bimcraft_core::render::PAPER));
            }
            let tint = if *on == On::Ink { pal().text } else { Color32::WHITE };
            p.image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
            if *on != On::Canvas && material.is_none() {
                return;
            }
        }
        (None, Some(m)) => {
            p.rect_filled(at, 2.0, Color32::from_rgb(m.color[0], m.color[1], m.color[2]));
        }
        (None, None) => {
            let icon = if i.kind == Kind::Family { Icon::Component } else { crate::properties::icon(&i.category) };
            icons::paint(p, icon, at.shrink(6.0), pal().muted);
            return;
        }
    }
    p.rect_stroke(at, 2.0, (1.0, pal().border), egui::StrokeKind::Inside);
}
