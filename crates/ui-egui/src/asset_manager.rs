//! Asset Manager (Insert): one window on what a project draws and builds with. Its source is this project, whose families, types,
//! materials, fill and line patterns, line styles and pictures it lists with where each is used, and takes out to a `.bima` file,
//! brings in from one or deletes; or a library, which is what a new BIMCraft project starts with or a project of the user's own,
//! whose families, types and materials it brings into this project with what they need. What it lists is the core's `assets` and
//! `starters`; its buttons run `import_assets`, `export_assets`, `delete_assets` and `starters`. The list is worked out when the
//! window opens and when the project or the library's file changed, and a picture once, on a thread of its own; nothing of
//! either is done per frame. How it is painted is in `rows.rs`.

mod rows;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Weak};
use std::time::SystemTime;

use bimcraft_core::assets::KINDS;
use bimcraft_core::engine::Session;
use bimcraft_core::files;
use bimcraft_core::library::Kind;
use bimcraft_core::model::Model;
use bimcraft_core::starters::{self, Have, Item, Library, On};
use bimcraft_core::texture::Sampler;
use bimcraft_i18n::msg;
use egui::{Align, Button, ColorImage, Context, Id as UiId, Layout, RichText, TextureHandle, TextureOptions, Ui, vec2};
use serde_json::{Value, json};

use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::select_title_block::SelectTitleBlock;
use crate::style::pal;
use crate::{BimApp, Status, big_button};

/// The window is of one size whatever it lists: its width, the columns at its sides, and the columns' height, px.
const WIDTH: f32 = 900.0;
const CATEGORIES: f32 = 190.0;
const DETAILS: f32 = 230.0;
const LIST: f32 = 400.0;
/// The side a picture is drawn at, px.
const DRAWN: u32 = 96;

/// What an import does with a name the project has, as `import_assets` names it, and what the window calls it.
pub(crate) const EXISTING: [(&str, &str); 3] =
    [("skip", msg!("Keep the project's")), ("replace", msg!("Replace with the file's")), ("rename", msg!("Bring in renamed"))];

/// An entry, by its category and its name.
pub(crate) type Key = (String, String);

/// The tool that opened the window, which takes what is added.
pub(crate) enum Back {
    /// None: the window stays open for more.
    Stay,
    /// Load Family, placing a component: the Component tool takes the family.
    Component,
    /// Select Title Block, which comes back with the title block picked.
    TitleBlock(SelectTitleBlock),
}

/// What the window lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// What this project has, with where it is used.
    Project,
    /// What a new BIMCraft project starts with.
    Own,
    /// A project or template of the user's.
    File(PathBuf),
}

/// What is listed, read: when its file was last changed, and how much of the file this version couldn't read.
struct Held {
    library: Library,
    changed: Option<SystemTime>,
    left_out: usize,
}

/// The window: its source, the entries of it, those ticked and the one picked, and their pictures.
pub(crate) struct AssetManager {
    pub(crate) source: Source,
    held: Option<Held>,
    reading: Option<Receiver<Result<Held, String>>>,
    /// Why the last read, Add or Delete was refused: said inside the window, where it was asked.
    pub(crate) error: Option<String>,
    pub(crate) items: Vec<Item>,
    /// What `assets` says of each entry of this project; nothing for a library's.
    pub(crate) uses: Vec<Value>,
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
    /// The entries ticked: to export or delete of this project, to add of a library.
    pub(crate) chosen: BTreeSet<Key>,
    /// The entry whose details are shown, and for a library's what adding it does besides.
    pub(crate) picked: Option<Key>,
    pub(crate) brings: Option<starters::Brings>,
    /// Each entry's picture; none for one with nothing to show.
    pictures: HashMap<Key, Option<(TextureHandle, On)>>,
    /// What was brought in beside the project's own from this window, and its name here.
    beside: HashMap<Key, String>,
    /// What the last Add has to say: what came in and uses the project's own in place of the library's.
    pub(crate) note: Option<String>,
    /// What the thread that draws them has done, and the rows it was started for.
    drawing: Option<Drawing>,
    /// What an import does with a name the project has, by its place in [`EXISTING`].
    pub(crate) existing: usize,
    back: Back,
}

/// A category: its key and name, how many entries it has, how many of them the search finds, and of a library how many the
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

/// The kind `category` is of those a `.bima` holds, as the asset commands name it; none for families and types.
pub(crate) fn asset_kind(category: &str) -> Option<&'static str> {
    KINDS.iter().copied().find(|k| *k == category || *k == "materials" && category == "material")
}

/// Where a category stands: families and types first, by name, then what a project draws with, in the asset commands' order.
fn place(category: &str, label: &str) -> (Option<usize>, impl Ord + use<>) {
    (KINDS.iter().position(|k| Some(*k) == asset_kind(category)), crate::lang::sort_key(label))
}

fn changed(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// A category's name over its entries.
fn category_label(category: &str) -> String {
    match category {
        "profile" => t("Profiles").to_string(),
        "annotation" => t("Generic Annotation").to_string(),
        "fill_types" => t("Fill Types").to_string(),
        "fill_patterns" => t("Fill Patterns").to_string(),
        "line_patterns" => t("Line Patterns").to_string(),
        "line_styles" => t("Line Styles").to_string(),
        "pictures" => t("Pictures").to_string(),
        // A family's category is `title_block`, an element's `titleblock`.
        other => crate::lang::category(&other.replace('_', ""), true),
    }
}

/// What project `m` has, as entries with what `assets` says of each.
fn of_project(m: &Model) -> (Vec<Item>, Vec<Value>) {
    let mut rows = Vec::new();
    let Value::Object(listed) = bimcraft_core::assets::list(m, None) else { return (Vec::new(), rows) };
    let mut items = Vec::new();
    for (list, all) in listed {
        let Value::Array(all) = all else { continue };
        for row in all {
            let said = |k: &str| row[k].as_str().unwrap_or_default().to_string();
            let (kind, category) = match list.as_str() {
                "families" => (Kind::Family, said("category")),
                "types" => (Kind::Type(said("category")), said("category")),
                "materials" => (Kind::Material, "material".to_string()),
                "fill_types" => (Kind::FilledRegionType, list.clone()),
                "fill_patterns" => (Kind::FillPattern, list.clone()),
                "line_patterns" => (Kind::LinePattern, list.clone()),
                "line_styles" => (Kind::LineStyle, list.clone()),
                "pictures" => (Kind::Picture, list.clone()),
                _ => continue,
            };
            let types = row["types"].as_array().into_iter().flatten().filter_map(|t| Some((t.as_str()?.to_string(), true))).collect();
            items.push(Item { kind, name: said("name"), category, have: Have::Same, types });
            rows.push(row);
        }
    }
    (items, rows)
}

/// The library in the file at `path`, read as `open` reads a project.
fn read(path: &Path) -> Result<Held, String> {
    let changed = changed(path);
    let mut s = Session::new();
    let reply = s.execute("open", &json!({"path": path.to_string_lossy()})).map_err(|e| e.trim_start_matches("open: ").to_string())?;
    let left_out = reply["left_out"].as_array().map_or(0, Vec::len);
    Ok(Held { library: Library { model: Arc::clone(&s.model), own: false }, changed, left_out })
}

/// The picture of `item`: a picture itself, a material's texture, else what the core draws of it.
fn draw(library: &Library, item: &Item) -> Option<Drawn> {
    let side = DRAWN as usize;
    let swatch = |s: &Sampler| (ColorImage::from_rgb([side, side], &s.swatch(side)), On::Paper);
    match item.kind {
        Kind::Material => {
            let m = library.model.materials.get(&item.name)?;
            Some(swatch(&Sampler::new(m.texture.as_ref()?, m.color, &library.model.images)?))
        }
        Kind::Family | Kind::Type(_) => {
            let p = starters::picture(library, item, DRAWN)?;
            let side = p.side as usize;
            Some((ColorImage::from_rgba_unmultiplied([side, side], &p.rgba), p.on))
        }
        Kind::Picture => {
            // The whole of it, at its own proportions.
            let p = library.model.images.get(&item.name)?;
            let (w, h) = p.size();
            let most = w.max(h).max(1);
            let fit = |x: usize| (x * side / most).clamp(1, side);
            let (w, h) = (fit(w), fit(h));
            let mut square = vec![0; side * side * 4];
            let (left, top) = ((side - w) / 2, (side - h) / 2);
            for (y, row) in p.rgba(w as u32, h as u32).chunks_exact(w * 4).enumerate() {
                let at = ((top + y) * side + left) * 4;
                square.get_mut(at..at + row.len())?.copy_from_slice(row);
            }
            Some((ColorImage::from_rgba_unmultiplied([side, side], &square), On::Paper))
        }
        _ => None,
    }
}

impl AssetManager {
    /// Whether it lists this project's own, not a library's.
    pub(crate) fn of_this_project(&self) -> bool {
        self.source == Source::Project
    }

    /// What `export_assets` and `delete_assets` take for `keys`: by kind, their names. Families and types aren't theirs.
    pub(crate) fn assets_of<'a>(keys: impl IntoIterator<Item = &'a Key>) -> Value {
        let mut p = serde_json::Map::new();
        for (category, name) in keys {
            let Some(kind) = asset_kind(category) else { continue };
            if let Some(names) = p.entry(kind).or_insert_with(|| json!([])).as_array_mut() {
                names.push(json!(name));
            }
        }
        Value::Object(p)
    }

    /// What Delete takes: the entries ticked, or with none ticked the one picked.
    fn doomed(&self) -> Vec<&Key> {
        let of: Vec<&Key> = if self.chosen.is_empty() { self.picked.iter().collect() } else { self.chosen.iter().collect() };
        of.into_iter().filter(|(category, _)| asset_kind(category).is_some()).collect()
    }

    /// Shows the details of entry `k`.
    fn pick(&mut self, k: Key) {
        if self.picked.as_ref() != Some(&k) {
            (self.picked, self.brings) = (Some(k), None);
        }
    }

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
        let new = |category: &str| Group { category: category.to_string(), label: category_label(category), all: 0, found: 0, missing: 0 };
        // What a project draws with is always listed, so that one with no pictures says so.
        if self.of_this_project() && self.held.is_some() {
            for kind in KINDS {
                let category = if kind == "materials" { "material" } else { kind };
                by.insert(category, new(category));
            }
        }
        for i in &self.items {
            let g = by.entry(&i.category).or_insert_with(|| new(&i.category));
            g.all += 1;
            g.missing += usize::from(!self.here(i));
        }
        let find = self.search.trim().to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&find);
        let (mut shown, mut category) = (Vec::new(), self.category.clone());
        // While a file is read there is nothing yet, and the category asked for is kept.
        if !by.is_empty() && !by.contains_key(category.as_str()) {
            let first = by.values().min_by_key(|g| place(&g.category, &g.label));
            category = first.map_or_else(String::new, |g| g.category.clone());
        }
        for (at, i) in self.items.iter().enumerate() {
            let Some(g) = by.get_mut(i.category.as_str()) else { continue };
            let is = if find.is_empty() {
                i.category == category
            } else {
                has(&i.name) || i.types.iter().any(|(t, _)| has(t)) || has(&g.label) || has(self.label(at))
            };
            if is {
                shown.push(at);
                g.found += 1;
            }
        }
        let mut groups: Vec<Group> = by.into_values().collect();
        groups.sort_by_key(|g| place(&g.category, &g.label));
        (self.shown, self.groups, self.category) = (shown, groups, category);
        self.sought = Some((self.search.clone(), self.category.clone()));
    }

    /// What entry `at` is called: its name, and a picture's the name it came in with.
    fn label(&self, at: usize) -> &str {
        let named = self.uses.get(at).and_then(|u| u["label"].as_str()).filter(|l| !l.is_empty());
        named.or_else(|| self.items.get(at).map(|i| i.name.as_str())).unwrap_or_default()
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

    /// `source` shown in place of the one that was.
    fn show(&mut self, ctx: &Context, source: Source, language: bimcraft_core::language::Language) {
        (self.held, self.reading, self.error, self.drawing) = (None, None, None, None);
        self.items.clear();
        self.sought = None;
        self.note = None;
        self.beside.clear();
        self.chosen.clear();
        (self.picked, self.brings) = (None, None);
        self.uses.clear();
        self.pictures.clear();
        self.listed = Weak::new();
        match &source {
            // Held against the project as it stands each time it changes.
            Source::Project => {}
            Source::Own => self.held = Some(Held { library: starters::own(language), changed: None, left_out: 0 }),
            Source::File(path) => self.start_reading(ctx, path.clone()),
        }
        self.source = source;
    }

    /// Reads the file at `path` on a thread of its own: a library may be a big project.
    fn start_reading(&mut self, ctx: &Context, path: PathBuf) {
        let (tx, rx) = channel();
        let wake = ctx.clone();
        let spawned = std::thread::Builder::new().name("asset-library".into()).spawn(move || {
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
        let changed = self.listed.as_ptr() != Arc::as_ptr(m);
        if changed && self.of_this_project() {
            self.held = Some(Held { library: Library { model: Arc::clone(m), own: false }, changed: None, left_out: 0 });
            // An entry may look otherwise now.
            (self.drawing, self.pictures) = (None, HashMap::new());
        }
        let Some(held) = &self.held else { return };
        if changed {
            (self.items, self.uses) = if self.of_this_project() { of_project(m) } else { (starters::list(&held.library, m), Vec::new()) };
            self.under = rows::beneath(&self.items, held, m);
            self.listed = Arc::downgrade(m);
            (self.sought, self.brings) = (None, None);
            // What was brought in beside the project's own and is gone since is offered again.
            let kinds: HashMap<Key, &Kind> = self.items.iter().map(|i| (key(i), &i.kind)).collect();
            self.beside.retain(|k, name| kinds.get(k).is_some_and(|kind| m.library.id(kind, name).is_some()));
            // What came into the project meanwhile isn't chosen any more.
            let offered: BTreeSet<Key> = self.items.iter().filter(|i| self.of_this_project() || !self.here(i)).map(key).collect();
            self.chosen.retain(|k| offered.contains(k));
            self.picked = self.picked.take().filter(|k| kinds.contains_key(k));
        }
        if let (None, false, Some(k)) = (&self.brings, self.of_this_project(), &self.picked) {
            let kind = self.items.iter().find(|i| i.category == k.0 && i.name == k.1).map(|i| &i.kind);
            self.brings = kind.map(|kind| starters::brings(&held.library, m, kind, &k.1));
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
                            .map(|(image, on)| (ctx.load_texture(format!("asset-{}-{}", k.0, k.1), image, TextureOptions::LINEAR), on));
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
        let spawned = std::thread::Builder::new().name("asset-pictures".into()).spawn(move || {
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
    /// The ribbon's Asset Manager button, on Insert.
    pub(crate) fn asset_manager_button(&mut self, ui: &mut Ui) {
        let tip = msg!(
            "Asset Manager: the project's families, types, materials, patterns, line styles and pictures, where each is used, and their import and export; and what BIMCraft or a project of yours has to bring into this one"
        );
        if big_button(ui, Icon::StarterLibrary, "Asset Manager", self.asset_manager.is_some(), tip).clicked() {
            self.open_asset_manager(ui.ctx());
        }
    }

    /// Opens the Asset Manager on what it showed last, this project's materials at first.
    pub(crate) fn open_asset_manager(&mut self, ctx: &Context) {
        let source = self.asset_source.clone().unwrap_or(Source::Project);
        let category = (source == Source::Project).then_some("material");
        self.open_assets_on(ctx, source, category, Back::Stay);
    }

    /// Opens the Asset Manager on the library shown last (BIMCraft's at first), on `category` (none, its first), for the tool
    /// `back`.
    pub(crate) fn open_library(&mut self, ctx: &Context, category: Option<&str>, back: Back) {
        let source = self.library_shown.clone().filter(|p| self.library_files.contains(p)).map_or(Source::Own, Source::File);
        self.open_assets_on(ctx, source, category, back);
    }

    /// Opens the window on `source`, at `category`.
    pub(crate) fn open_assets_on(&mut self, ctx: &Context, source: Source, category: Option<&str>, back: Back) {
        let mut d = AssetManager {
            source: Source::Project,
            held: None,
            reading: None,
            error: None,
            items: Vec::new(),
            uses: Vec::new(),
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
            picked: None,
            brings: None,
            pictures: HashMap::new(),
            beside: HashMap::new(),
            note: None,
            drawing: None,
            existing: 0,
            back,
        };
        let known = |p: &PathBuf| self.library_files.contains(p);
        let source = if matches!(&source, Source::File(p) if !known(p)) { Source::Own } else { source };
        d.show(ctx, source, self.session.model.language);
        self.asset_manager = Some(d);
    }

    /// `source` shown in the window, and the next time it opens.
    pub(crate) fn show_source(&mut self, ctx: &Context, d: &mut AssetManager, source: Source) {
        match &source {
            Source::Project => {}
            Source::Own => self.library_shown = None,
            Source::File(path) => self.library_shown = Some(path.clone()),
        }
        self.asset_source = Some(source.clone());
        d.show(ctx, source, self.session.model.language);
    }

    /// The project or template at `path` kept as a library, and shown.
    pub(crate) fn add_library_file(&mut self, ctx: &Context, path: PathBuf) {
        if !self.library_files.contains(&path) {
            self.library_files.push(path.clone());
        }
        if let Some(mut d) = self.asset_manager.take() {
            self.show_source(ctx, &mut d, Source::File(path));
            self.asset_manager = Some(d);
        } else {
            self.library_shown = Some(path);
        }
    }

    /// The assets `chosen` chooses (none, all of them) written to the .bima at `path`: whether it was.
    pub(crate) fn export_assets_to(&mut self, path: &std::path::Path, chosen: Value) -> bool {
        let mut p = chosen;
        p["path"] = json!(path.to_string_lossy());
        let Some(v) = self.run("export_assets", p) else { return false };
        let n: u64 = KINDS.iter().map(|k| v[*k].as_u64().unwrap_or(0)).sum();
        self.status = crate::Status { text: tf("Exported {} assets.", &[&n.to_string()]), error: false, folders: Vec::new() };
        true
    }

    /// The assets of the .bima at `path` brought in, a name the project has as `existing` says: whether they were.
    pub(crate) fn import_assets_from(&mut self, path: &std::path::Path, existing: &str) -> bool {
        let Some(v) = self.run("import_assets", json!({"path": path.to_string_lossy(), "existing": existing})) else { return false };
        let count = |k: &str| v[k].as_array().map_or(0, Vec::len);
        let (added, replaced, renamed, skipped) = (count("added"), count("replaced"), count("renamed"), count("skipped"));
        let mut text = tf(
            "Imported {} assets, replaced {}, renamed {}, kept {} of the project's.",
            &[&added.to_string(), &replaced.to_string(), &renamed.to_string(), &skipped.to_string()],
        );
        if count("left_out") > 0 {
            text += " ";
            text += &tf("{} left out: this BIMCraft can't read them.", &[&count("left_out").to_string()]);
        }
        self.status = crate::Status { text, error: false, folders: Vec::new() };
        true
    }

    /// The assets `chosen` names deleted; a refusal said in the window.
    pub(crate) fn delete_assets(&mut self, chosen: &Value, d: &mut AssetManager) {
        match self.exec("delete_assets", chosen) {
            Ok(_) => {
                d.error = None;
                d.chosen.clear();
                d.picked = None;
            }
            Err(e) => d.error = Some(e.trim_start_matches("delete_assets: ").to_string()),
        }
    }

    /// Entries `chosen` of the window's library brought into the project in one step, those the project has otherwise beside
    /// its own under another name: what the command replied.
    fn add_starters(&mut self, d: &mut AssetManager, chosen: &BTreeSet<Key>) -> Option<Value> {
        let names: Vec<Value> = chosen.iter().map(|(c, n)| json!({"category": c, "name": n})).collect();
        let mut p = json!({"names": names, "existing": "rename"});
        if let (Source::File(path), Some(held)) = (&d.source, &d.held) {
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
    fn starters_to_tool(&mut self, d: &mut AssetManager, chosen: &BTreeSet<Key>, made: &Value) -> bool {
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
                select.picked = Some(crate::select_title_block::pick_of(&m, format!("{family}: {ty}")));
                true
            }
        }
    }

    /// The Asset Manager window, while it's open.
    pub(crate) fn asset_manager_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.asset_manager.take() else { return };
        let m = Arc::clone(&self.session.model);
        d.refresh(ctx, &m);
        let mut asked = Asked::default();
        let kept = self.library_files.clone();
        // Of one size whatever it lists or shows of the entry picked, so nothing it shows moves it on the screen.
        let r = Modal::new(UiId::unique("asset-manager"), t("Asset Manager"))
            .icon(crate::icons::Icon::Component)
            .width(WIDTH)
            .min_height(LIST + 150.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    rows::columns(ui, &mut d, &kept, &mut asked);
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
                    if d.of_this_project() {
                        ui.separator();
                        asked.import = ui.button(t("Import…")).clicked();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(t("When importing duplicates:"));
                            for (i, (_, label)) in EXISTING.iter().enumerate() {
                                ui.radio_value(&mut d.existing, i, t(label));
                            }
                        });
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.horizontal(|ui| {
                        if d.of_this_project() {
                            project_foot(ui, &d, &mut asked);
                        } else if !d.chosen.is_empty() {
                            ui.label(RichText::new(tf("{} chosen", &[&d.chosen.len().to_string()])).color(pal().muted));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            asked.close = ui.button(t("Close")).clicked();
                            if !d.of_this_project() && ui.add_enabled(!d.chosen.is_empty(), Button::new(t("Add to Project"))).clicked() {
                                asked.add = Some(d.chosen.clone());
                            }
                        });
                    });
                });
            });
        let mut close = asked.close;
        if let Some(chosen) = &asked.add
            && let Some(made) = self.add_starters(&mut d, chosen)
        {
            close |= self.starters_to_tool(&mut d, chosen, &made);
            // Its file saved since it was read: read it again, so the window shows what the command took.
            if let (Source::File(path), Some(held)) = (d.source.clone(), &d.held)
                && held.changed != changed(&path)
            {
                d.start_reading(ctx, path);
            }
        }
        if asked.forget
            && let Source::File(path) = &d.source
        {
            self.library_files.retain(|p| p != path);
            asked.source = Some(Source::Own);
        }
        if let Some(source) = asked.source {
            self.show_source(ctx, &mut d, source);
        }
        if asked.delete {
            let chosen = AssetManager::assets_of(d.doomed());
            self.delete_assets(&chosen, &mut d);
        }
        self.ask_asset_files(ctx, &d, asked.more, asked.import, asked.export);
        if !(close || r.should_close()) {
            self.asset_manager = Some(d);
        } else if let Back::TitleBlock(select) = d.back {
            self.select_title_block = Some(select);
        }
    }

    /// The file dialogs of the window's buttons: a library to add, a `.bima` to import, and one to export `export` to.
    fn ask_asset_files(&mut self, ctx: &Context, d: &AssetManager, more: bool, import: bool, export: Option<Value>) {
        if more {
            let kinds = [files::PROJECT, files::TEMPLATE, files::OLD_PROJECT];
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft project or template"), &kinds);
            let c = ctx.clone();
            self.ask_file(ctx, dialog, false, move |app, path| app.add_library_file(&c, path));
        }
        if import {
            let existing = EXISTING.get(d.existing).map_or("skip", |e| e.0);
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft assets"), &[files::ASSETS]);
            self.ask_file(ctx, dialog, false, move |app, path| {
                app.import_assets_from(&path, existing);
            });
        }
        if let Some(chosen) = export {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft assets"), &[files::ASSETS]).set_file_name(format!(
                "{}.{}",
                self.session.model.name,
                files::ASSETS
            ));
            self.ask_file(ctx, dialog, true, move |app, path| {
                app.export_assets_to(&path, chosen);
            });
        }
    }
}

/// What was asked of the window in a frame.
#[derive(Default)]
struct Asked {
    source: Option<Source>,
    /// Add Library…, and Remove for the one shown.
    more: bool,
    forget: bool,
    add: Option<BTreeSet<Key>>,
    import: bool,
    export: Option<Value>,
    delete: bool,
    close: bool,
}

/// The foot's buttons for this project: Export and Delete, of what is ticked or picked.
fn project_foot(ui: &mut Ui, d: &AssetManager, asked: &mut Asked) {
    // A family or a type picked says why these are grey.
    let not_yet = d.picked.as_ref().is_some_and(|(category, _)| asset_kind(category).is_none());
    let why = t("Families and types aren't exported or deleted from here yet");
    let n = d.chosen.len();
    let r = ui.add_enabled(n > 0, Button::new(tf("Export {} Checked…", &[&n.to_string()])));
    let r = if not_yet { r.on_disabled_hover_text(why) } else { r };
    if r.clicked() {
        asked.export = Some(AssetManager::assets_of(&d.chosen));
    }
    if ui.button(t("Export All…")).on_hover_text(t("Every material, pattern, line style and picture, in a .bima file")).clicked() {
        asked.export = Some(json!({}));
    }
    let doomed = d.doomed().len();
    let tip = t("Delete the checked assets, or the one picked; refused while something uses one");
    let r = ui.add_enabled(doomed > 0, Button::new(tf("Delete {}", &[&doomed.to_string()]))).on_hover_text(tip);
    let r = if not_yet { r.on_disabled_hover_text(why) } else { r };
    asked.delete = r.clicked();
}

/// What the library's `name` is called in the project after the command that replied `made`.
fn named_here(made: &Value, name: &str) -> String {
    let renamed = made["renamed"].as_array().into_iter().flatten().find(|r| r["from"] == name).and_then(|r| r["to"].as_str());
    renamed.unwrap_or(name).to_string()
}

/// Whether row `r` of the command's reply is of the kind `category` lists.
fn kind_of(d: &AssetManager, category: &str, r: &Value) -> bool {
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
