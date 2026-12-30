//! Insert > Insert Family: the family library looked through as pictures ([the area](../../../docs/areas/family-library.md)):
//! its folders on the left, the families of the one picked on the right, each drawn from its file on threads of their own,
//! so nothing is loaded until a family is inserted. What's in the library, and the pictures, are the core's `family_library`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use bimcraft_core::family_library::{self, Entry, Side};
use bimcraft_i18n::msg;
use egui::{
    Align, Button, Color32, ComboBox, Context, Id as UiId, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2, pos2, vec2,
};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Tool};

/// A picture's size on the screen, points, and as it is drawn, px: sharp on a screen of twice the density.
const PICTURE: Vec2 = vec2(176.0, 132.0);
const PIXELS: (u32, u32) = (352, 264);
/// A tile: its picture, its name and how many types it has.
const TILE: Vec2 = vec2(PICTURE.x + 12.0, PICTURE.y + 46.0);
/// The window's width, its least where the app's is smaller, and the folders'.
const WIDTH: f32 = 1060.0;
const FOLDERS: f32 = 218.0;
/// How many pictures are kept, and the threads that draw them.
const KEPT: usize = 700;
const DRAWERS: usize = 2;

/// The ways the pictures look at a family, and what the window calls each.
const SIDES: [(Side, &str); 3] = [(Side::Round, msg!("3D")), (Side::Plan, msg!("Plan")), (Side::Front, msg!("Elevation"))];

/// A picture asked for: the family's file, the type (none, its first) and the side it is seen from.
type Key = (PathBuf, Option<String>, Side);
type Drawn = (Key, Option<Vec<u8>>);

/// What the drawing threads share: the pictures waiting, the last asked for first, since that is what the list shows now.
#[derive(Default)]
struct Queue {
    waiting: Mutex<(Vec<Key>, bool)>,
    changed: Condvar,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, (Vec<Key>, bool)> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next to draw, waited for; none once the browser is gone.
    fn next(&self) -> Option<Key> {
        let mut held = self.lock();
        loop {
            if held.1 {
                return None;
            }
            if let Some(key) = held.0.pop() {
                return Some(key);
            }
            held = self.changed.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// The pictures drawn, and those on their way.
struct Pictures {
    queue: Arc<Queue>,
    from: Receiver<Drawn>,
    asked: HashSet<Key>,
    /// None for a family that can't be drawn.
    made: HashMap<Key, Option<egui::TextureHandle>>,
}

impl Pictures {
    fn new(ctx: &Context) -> Pictures {
        let queue = Arc::new(Queue::default());
        let (to, from) = channel();
        for _ in 0..DRAWERS {
            let (queue, to, wake): (_, Sender<Drawn>, _) = (Arc::clone(&queue), to.clone(), ctx.clone());
            // One that doesn't start leaves the pictures to the other, or the tiles without any.
            let _ = std::thread::Builder::new().name("family-picture".into()).spawn(move || {
                while let Some(key) = queue.next() {
                    let draw = || family_library::picture(&key.0, key.1.as_deref(), key.2, PIXELS.0, PIXELS.1).ok();
                    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(draw)).unwrap_or(None);
                    if to.send((key, drawn)).is_err() {
                        return;
                    }
                    wake.request_repaint();
                }
            });
        }
        Pictures { queue, from, asked: HashSet::new(), made: HashMap::new() }
    }

    /// The pictures drawn since the last frame, given to the card.
    fn take(&mut self, ctx: &Context) {
        while let Ok((key, drawn)) = self.from.try_recv() {
            self.asked.remove(&key);
            if self.made.len() >= KEPT {
                self.made.clear();
            }
            let texture = drawn.map(|px| {
                let image = egui::ColorImage::from_rgba_premultiplied([PIXELS.0 as usize, PIXELS.1 as usize], &px);
                ctx.load_texture("family-picture", image, egui::TextureOptions::LINEAR)
            });
            self.made.insert(key, texture);
        }
    }

    /// The picture of `key`: none yet, or none to be had.
    fn get(&mut self, key: Key) -> Option<Option<egui::TextureId>> {
        if let Some(made) = self.made.get(&key) {
            return Some(made.as_ref().map(egui::TextureHandle::id));
        }
        if self.asked.insert(key.clone()) {
            self.queue.lock().0.push(key);
            self.queue.changed.notify_one();
        }
        None
    }

    /// What was asked for and is no longer shown, forgotten.
    fn forget_waiting(&mut self) {
        for key in self.queue.lock().0.drain(..) {
            self.asked.remove(&key);
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        let mut held = self.queue.lock();
        held.0.clear();
        held.1 = true;
        drop(held);
        self.queue.changed.notify_all();
    }
}

/// The library's window: closed, it keeps its pictures and where it was for the next time.
pub(crate) struct FamilyBrowser {
    pub(crate) open: bool,
    /// The library's folder; none, this BIMCraft came without one.
    root: Option<PathBuf>,
    pub(crate) entries: Vec<Entry>,
    /// Every folder with a family in it or under it, and how many.
    folders: Vec<(String, usize)>,
    /// The folder shown, "" for all, and what the search looks for in the whole library.
    pub(crate) folder: String,
    pub(crate) query: String,
    side: Side,
    /// The family picked, by its file, and its type.
    pub(crate) picked: Option<PathBuf>,
    pub(crate) type_name: Option<String>,
    pictures: Option<Pictures>,
}

impl FamilyBrowser {
    fn new() -> FamilyBrowser {
        FamilyBrowser {
            open: false,
            root: None,
            entries: Vec::new(),
            folders: Vec::new(),
            folder: String::new(),
            query: String::new(),
            side: Side::Round,
            picked: None,
            type_name: None,
            pictures: None,
        }
    }

    /// Closed, what it was still drawing let go.
    pub(crate) fn close(&mut self) {
        self.open = false;
        if let Some(p) = &mut self.pictures {
            p.forget_waiting();
        }
    }

    /// The library in `root` read.
    pub(crate) fn read(&mut self, root: Option<PathBuf>) {
        self.entries = root.as_deref().map(family_library::list).unwrap_or_default();
        self.root = root;
        let mut names = BTreeSet::new();
        for e in &self.entries {
            let mut whole = String::new();
            for part in e.folder.split('/').filter(|p| !p.is_empty()) {
                if !whole.is_empty() {
                    whole.push('/');
                }
                whole.push_str(part);
                names.insert(whole.clone());
            }
        }
        self.folders = names
            .into_iter()
            .map(|f| {
                let n = self.entries.iter().filter(|e| e.within(&f)).count();
                (f, n)
            })
            .collect();
        if !self.folders.iter().any(|(f, _)| *f == self.folder) {
            self.folder.clear();
        }
        if self.entry().is_none() {
            (self.picked, self.type_name) = (None, None);
        }
    }

    /// The families shown: those of the folder, or, searched for, of the whole library.
    pub(crate) fn shown(&self) -> Vec<usize> {
        let searching = !self.query.trim().is_empty();
        let on = |e: &Entry| if searching { e.matches(&self.query) } else { e.within(&self.folder) };
        self.entries.iter().enumerate().filter(|(_, e)| on(e)).map(|(i, _)| i).collect()
    }

    /// The family picked.
    fn entry(&self) -> Option<&Entry> {
        let path = self.picked.as_deref()?;
        self.entries.iter().find(|e| e.path == path)
    }

    fn pick(&mut self, i: usize) {
        if let Some(e) = self.entries.get(i)
            && self.picked.as_deref() != Some(e.path.as_path())
        {
            (self.picked, self.type_name) = (Some(e.path.clone()), e.types.first().cloned());
        }
    }

    /// The folders, one under another, a folder's own shown while it or one of them is picked.
    fn tree(&mut self, ui: &mut Ui) {
        let mut pick = None;
        let searching = !self.query.trim().is_empty();
        let all = tf("All Families ({})", &[&self.entries.len().to_string()]);
        if ui.selectable_label(!searching && self.folder.is_empty(), all).clicked() {
            pick = Some(String::new());
        }
        for (folder, n) in &self.folders {
            let (parent, name) = folder.rsplit_once('/').unwrap_or(("", folder));
            let open = parent.is_empty() || self.folder == parent || self.folder.starts_with(&format!("{parent}/"));
            if !open {
                continue;
            }
            ui.horizontal(|ui| {
                ui.add_space(14.0 * (1 + folder.matches('/').count()) as f32);
                if ui.selectable_label(!searching && self.folder == *folder, format!("{name} ({n})")).clicked() {
                    pick = Some(folder.clone());
                }
            });
        }
        if let Some(folder) = pick {
            self.folder = folder;
            self.query.clear();
        }
    }

    /// The families as pictures, as many to a row as fit; whether one was double-clicked, which inserts it.
    fn tiles(&mut self, ui: &mut Ui, height: f32, loaded: &dyn Fn(&str) -> bool) -> bool {
        let shown = self.shown();
        if shown.is_empty() {
            ui.label(RichText::new(t("No family matches.")).color(pal().muted));
            return false;
        }
        let gap = ui.spacing().item_spacing;
        let columns = (((ui.available_width() - 14.0 + gap.x) / (TILE.x + gap.x)).floor() as usize).max(1);
        let mut insert = false;
        // Another folder, side or search starts at its top.
        let salt = ("family-tiles", self.folder.clone(), self.query.clone());
        ScrollArea::vertical().id_salt(salt).max_height(height).min_scrolled_height(height).auto_shrink([false, false]).show_rows(
            ui,
            TILE.y,
            shown.len().div_ceil(columns),
            |ui, rows| {
                for row in rows {
                    ui.horizontal(|ui| {
                        for i in shown.iter().skip(row * columns).take(columns) {
                            insert |= self.tile(ui, *i, loaded);
                        }
                    });
                }
            },
        );
        insert
    }

    fn tile(&mut self, ui: &mut Ui, i: usize, loaded: &dyn Fn(&str) -> bool) -> bool {
        let Some(e) = self.entries.get(i).cloned() else { return false };
        let on = self.picked.as_deref() == Some(e.path.as_path());
        let (rect, r) = ui.allocate_exact_size(TILE, Sense::click());
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &e.name));
        let fill = if on {
            pal().accent.gamma_multiply(0.18)
        } else if r.hovered() {
            pal().hover_fill
        } else {
            Color32::TRANSPARENT
        };
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 4.0, fill);
        let picture = Rect::from_min_size(rect.min + vec2(6.0, 6.0), PICTURE);
        // Drawn as on paper in every look: a picture's lines are dark.
        painter.rect_filled(picture, 3.0, Color32::WHITE);
        // The one picked is shown as its type picked.
        let key = (e.path.clone(), self.type_name.clone().filter(|_| on), self.side);
        let key = if key.1 == e.types.first().cloned() { (key.0, None, key.2) } else { key };
        match self.pictures.as_mut().and_then(|p| p.get(key)) {
            Some(Some(texture)) => {
                painter.image(texture, picture, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            Some(None) => note(ui, picture, t("No preview")),
            None => note(ui, picture, "…"),
        }
        let edge = if on { Stroke::new(1.5, pal().accent) } else { Stroke::new(1.0, pal().border) };
        painter.rect_stroke(picture, 3.0, edge, egui::StrokeKind::Inside);
        let line = |text: RichText, y: f32, color: Color32| {
            let galley =
                egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Truncate), TILE.x - 12.0, egui::TextStyle::Body);
            painter.galley(pos2(rect.left() + 6.0, y), galley, color);
        };
        line(RichText::new(&e.name), picture.bottom() + 4.0, pal().text);
        let types = if e.types.len() == 1 { t("1 type").to_string() } else { tf("{} types", &[&e.types.len().to_string()]) };
        let under = if loaded(&e.name) { format!("{types} · {}", t("in the project")) } else { types };
        line(RichText::new(under).small(), picture.bottom() + 22.0, pal().muted);
        if r.clicked() || r.double_clicked() {
            self.pick(i);
        }
        let double = r.double_clicked();
        r.on_hover_text(format!("{}\n{}", e.name, e.types.join(", ")));
        double
    }
}

/// `text` in the middle of a picture not there.
fn note(ui: &Ui, rect: Rect, text: &str) {
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(13.0), Color32::from_gray(120));
}

impl BimApp {
    /// Insert > Insert Family.
    pub(crate) fn open_family_browser(&mut self) {
        self.open_family_browser_in(family_library::folder());
    }

    /// The window over the library in `root`, where it was left the last time.
    pub(crate) fn open_family_browser_in(&mut self, root: Option<PathBuf>) {
        let mut b = self.family_browser.take().unwrap_or_else(|| Box::new(FamilyBrowser::new()));
        b.read(root);
        b.open = true;
        self.family_browser = Some(b);
    }

    pub(crate) fn family_browser_open(&self) -> bool {
        self.family_browser.as_ref().is_some_and(|b| b.open)
    }

    pub(crate) fn family_browser_window(&mut self, ctx: &Context) {
        if !self.family_browser_open() {
            return;
        }
        let Some(mut b) = self.family_browser.take() else { return };
        b.pictures.get_or_insert_with(|| Pictures::new(ctx)).take(ctx);
        let families = &self.session.model.families;
        let loaded = |name: &str| families.contains_key(name);
        let (mut close, mut insert, mut from_file) = (false, false, false);
        let room = crate::popup::room(ctx);
        let width = WIDTH.min(room.x - 60.0).max(420.0);
        let r = Modal::new(UiId::unique("family-browser"), t("Insert Family")).icon(crate::icons::Icon::InsertFamily).width(width).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    if b.entries.is_empty() {
                        let said = match &b.root {
                            None => {
                                t("This BIMCraft came without its family library. Load from File loads a family of your own.").to_string()
                            }
                            Some(p) => tf("There are no families in {}.", &[&p.to_string_lossy()]),
                        };
                        ui.label(said);
                        return;
                    }
                    let top = ui.cursor().top();
                    ui.horizontal(|ui| {
                        let label = ui.label(t("Search"));
                        ui.add(egui::TextEdit::singleline(&mut b.query).desired_width(240.0)).labelled_by(label.id);
                        ui.add_space(12.0);
                        ui.label(t("Show as"));
                        for (side, name) in SIDES {
                            if ui.selectable_label(b.side == side, t(name)).clicked() && b.side != side {
                                b.side = side;
                                if let Some(p) = &mut b.pictures {
                                    p.forget_waiting();
                                }
                            }
                        }
                    });
                    ui.separator();
                    // What the row over it leaves of the window.
                    let height = (crate::popup::body_room(ui) - (ui.cursor().top() - top) - 4.0).max(150.0);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(vec2(FOLDERS, height), Layout::top_down(Align::Min), |ui| {
                            ui.set_width(FOLDERS);
                            ScrollArea::vertical()
                                .id_salt("family-folders")
                                .max_height(height)
                                .min_scrolled_height(height)
                                .auto_shrink([false, false])
                                .show(ui, |ui| b.tree(ui));
                        });
                        ui.separator();
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::top_down(Align::Min), |ui| {
                            insert |= b.tiles(ui, height, &loaded);
                        });
                    });
                });
                crate::popup::footer(ui, |ui| {
                    ui.horizontal(|ui| {
                        match b.entry().cloned() {
                            None => {
                                ui.label(RichText::new(t("Pick a family to insert.")).color(pal().muted));
                            }
                            Some(e) => {
                                ui.label(RichText::new(&e.name).strong());
                                let label = ui.label(t("Type"));
                                let now = b.type_name.clone().unwrap_or_default();
                                let r = ComboBox::from_id_salt("family-browser-type").selected_text(&now).width(220.0).show_ui(ui, |ui| {
                                    for ty in &e.types {
                                        if ui.selectable_label(*ty == now, ty).clicked() {
                                            b.type_name = Some(ty.clone());
                                        }
                                    }
                                });
                                r.response.labelled_by(label.id);
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            close = ui.button(t("Cancel")).clicked();
                            let tip = t("Load the family into the project and place it");
                            insert |= ui.add_enabled(b.picked.is_some(), Button::new(t("Insert"))).on_hover_text(tip).clicked();
                            ui.add_space(12.0);
                            let tip = t("Load families from files of your own: one is placed next, several are only loaded");
                            from_file = ui.button(t("Load from File…")).on_hover_text(tip).clicked();
                        });
                    });
                });
            },
        );
        let chosen = b.picked.clone().filter(|_| insert);
        if close || chosen.is_some() || r.should_close() {
            b.close();
        }
        let type_name = b.type_name.clone();
        self.family_browser = Some(b);
        if let Some(path) = chosen {
            self.insert_family(&path, type_name.unwrap_or_default());
        } else if from_file {
            let dialog = rfd::AsyncFileDialog::new().add_filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
            self.ask_files(ctx, dialog, |app, paths| app.load_family_files(paths));
        }
    }

    /// The family in the file at `path` loaded, asking first when the project has it otherwise, and the tool that places it
    /// started on its type `type_name`.
    pub(crate) fn insert_family(&mut self, path: &Path, type_name: String) {
        self.load_family(path, Some(type_name));
    }

    /// The tool that places family `name`, started on its type `ty`: Door, Window or Column for one of theirs, none for a
    /// title block or a profile, which are never placed on their own, else Component.
    pub(crate) fn place_family(&mut self, name: String, ty: String) {
        let category = self.session.model.families.get(&name).map(|f| f.category);
        let opening = match category {
            Some(bimcraft_core::family::Category::Door) => Some(("door", Tool::Door)),
            Some(bimcraft_core::family::Category::Window) => Some(("window", Tool::Window)),
            Some(
                bimcraft_core::family::Category::TitleBlock
                | bimcraft_core::family::Category::Profile
                | bimcraft_core::family::Category::Truss,
            ) => return,
            _ => None,
        };
        match opening {
            Some((kind, tool)) => {
                self.types.insert(kind, ty);
                self.opening_families.insert(kind, name);
                self.set_tool(tool);
            }
            None => {
                let tool = self.pick_to_place(name, ty);
                self.set_tool(tool);
            }
        }
    }
}
