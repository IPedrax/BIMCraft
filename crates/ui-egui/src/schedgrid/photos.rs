//! Photos in the schedule's grid: drawn in their cells, pasted from another program, loaded from files down a column, and the
//! column of them added in one step. A photo is a value like any other, given through `schedule_edit`; what one is and where a
//! type or an element keeps it is the core's (`bimcraft_core::photos`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bimcraft_core::ids::Guid;
use bimcraft_core::model::{Model, Scope};
use bimcraft_core::photos;
use bimcraft_core::schedule::{Alignment, Kind, Table};
use bimcraft_core::texture::{MAX_IMAGES, Picture};
use bimcraft_i18n::msg;
use egui::{Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions, Ui, pos2, vec2};
use serde_json::Value;

use super::{Asked, ROW, View, edit};
use crate::lang::{t, tf};
use crate::{BimApp, Status};

/// A row's height at zoom 1 where the schedule has a column of photos, and that column's width.
const TALL: f32 = 76.0;
pub(super) const WIDTH: f32 = 112.0;
/// The most pixels a side a photo is drawn from: a cell at the closest zoom on a fine screen.
const SIDE: f32 = 384.0;

/// What an empty photo cell says while it is picked, and on hover.
pub(super) const HINT: &str = msg!("Paste a photo");
pub(super) const TIP: &str = msg!("Paste a photo here, or double-click to load it from a file");

/// A row's height in the schedule `table` is of, at zoom 1.
pub(super) fn row(table: &Table) -> f32 {
    if table.columns.iter().any(|c| c.kind == Kind::Image) { TALL } else { ROW }
}

/// The photos on the graphics card, by picture: each scaled and sent once, however often its cell is drawn, scrolled or zoomed.
#[derive(Default)]
pub(crate) struct Shown(HashMap<String, TextureHandle>);

impl Shown {
    /// Draws `photo`, the project's picture `id`, whole in `cell`, of which `area` is in sight.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, ui: &Ui, id: &str, photo: &Picture, cell: Rect, area: Rect, alignment: Alignment, k: f32) {
        let (w, h) = photo.size();
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        if !self.0.contains_key(id) {
            // Another project's, or what was taken away: let go, and what is in sight comes back.
            if self.0.len() >= MAX_IMAGES {
                self.0.clear();
            }
            let to = (SIDE / w.max(h)).min(1.0);
            let (tw, th) = ((w * to).round().max(1.0) as u32, (h * to).round().max(1.0) as u32);
            let image = ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &photo.rgba(tw, th));
            let options = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
            self.0.insert(id.to_string(), ui.ctx().load_texture("schedule photo", image, options));
        }
        let Some(texture) = self.0.get(id) else { return };
        let room = cell.shrink(3.0 * k);
        if !room.is_positive() {
            return;
        }
        let size = vec2(w, h) * (room.width() / w).min(room.height() / h);
        let x = match alignment {
            Alignment::Left => room.left(),
            Alignment::Center => room.center().x - size.x / 2.0,
            Alignment::Right => room.right() - size.x,
        };
        let at = Rect::from_min_size(pos2(x, room.center().y - size.y / 2.0), size);
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().with_clip_rect(area.intersect(ui.clip_rect())).image(texture.id(), at, whole, Color32::WHITE);
    }
}

impl super::Shown<'_> {
    pub(super) fn is_photo(&self, c: usize) -> bool {
        self.table.columns.get(c).is_some_and(|c| c.kind == Kind::Image)
    }

    /// The photo in a cell, as a command takes it.
    pub(super) fn photo(&self, r: usize, c: usize) -> Option<Value> {
        let field = &self.table.columns.get(c).filter(|_| self.is_photo(c))?.field;
        photos::of_row(self.m, self.ids(r), field).map(|(id, _)| photos::value(id))
    }

    /// What a photo of row `r` is called when it comes with no name: its family's type, or just a photo.
    fn called(&self, r: usize) -> String {
        let of = self.ids(r).first().and_then(|id| self.m.elements.get(*id)).and_then(|e| e.family());
        of.map_or_else(|| t(msg!("Photo")).to_string(), |(_, kind)| kind.to_string())
    }
}

/// Pastes `image` into the range's cells of its first column of photos: all of them, as one text pasted over a range.
pub(super) fn paste(shown: &super::Shown, view: &View, image: &ColorImage, asked: &mut Asked) {
    let Some([(r0, r1), (c0, c1)]) = view.range() else { return };
    let Some(c) = (c0..=c1).find(|c| shown.is_photo(*c)) else {
        let some = (0..shown.table.columns.len()).any(|c| shown.is_photo(c));
        let says = if some {
            msg!("A photo goes in a column of photos: pick one of its cells, then paste.")
        } else {
            msg!("A photo needs a column of its own: Insert Photo Column in a heading's menu adds one.")
        };
        asked.said = Some(t(says).to_string());
        return;
    };
    let mut cells = (r0..=r1).filter_map(|r| shown.set(r, c, Value::Null));
    let Some(mut set) = cells.next() else {
        asked.said = shown.can(r0, c).err().map(|why| t(why).to_string());
        return;
    };
    set.ids.extend(cells.flat_map(|s| s.ids));
    let [w, h] = image.resolution();
    let rgba: Vec<u8> = image.pixels().iter().flat_map(Color32::to_srgba_unmultiplied).collect();
    match photos::given_pixels(&shown.called(r0), w, h, &rgba) {
        Ok(v) => {
            set.value = v;
            asked.set.push(set);
        }
        Err(e) => asked.said = Some(e),
    }
}

/// Which photo a cell shows: a type's, or an element's.
fn kept(m: &Model, set: &edit::Set) -> Option<Guid> {
    let id = *set.ids.first()?;
    let of_type = m.parameters.get(&set.field).is_some_and(|p| p.scope == Scope::Type);
    if of_type { bimcraft_core::parameters::type_guid(m, m.elements.get(id)?) } else { Some(m.guid(id)) }
}

impl BimApp {
    /// Gives the schedule on screen a column of photos as its field number `at`: one undo step.
    pub(super) fn add_photo_column(&mut self, at: usize) {
        let Some((_, sc)) = self.shown_schedule() else { return };
        let Some(commands) = photos::column(&self.session.model, &sc, at) else { return };
        self.status = match self.exec_batch("Insert Photo Column", &commands) {
            Ok(_) => Status::default(),
            Err(e) => Status { text: e, error: true, folders: Vec::new() },
        };
    }

    /// Asks for picture files and puts them in column `c`: the first in row `r`, each other in the next row that shows another
    /// photo (rows of one type share theirs).
    pub(super) fn load_photos(&mut self, ctx: &Context, shown: &super::Shown, r: usize, c: usize) {
        let mut there = HashSet::new();
        let cells: Vec<edit::Set> = (r..shown.rows.len())
            .filter_map(|r| shown.set(r, c, Value::Null))
            .filter(|set| kept(shown.m, set).is_none_or(|of| there.insert(of)))
            .take(MAX_IMAGES)
            .collect();
        let name = shown.sc.name.clone();
        let files = rfd::AsyncFileDialog::new().add_filter(t("Images (PNG, JPEG, WebP)"), &["png", "jpg", "jpeg", "webp"]);
        self.ask_files(ctx, files, move |app, paths| app.put_photos(&name, cells, &paths));
    }

    /// The photos at `paths` in `cells` of the schedule `name`, one in each: one undo step.
    fn put_photos(&mut self, name: &str, cells: Vec<edit::Set>, paths: &[PathBuf]) {
        let mut wrong: Vec<String> = Vec::new();
        let mut read = |path: &PathBuf| photos::given_file(Path::new(path)).map_err(|e| wrong.push(e)).ok();
        let left = paths.len().saturating_sub(cells.len());
        let given: Vec<Value> = paths.iter().take(cells.len()).filter_map(&mut read).collect();
        let set: Vec<edit::Set> = cells.into_iter().zip(given).map(|(set, value)| edit::Set { value, ..set }).collect();
        if !set.is_empty() {
            self.write_cells_of(name, &set);
        }
        if left > 0 {
            wrong.push(tf("Photos left out, with no row to go in: {}", &[&left.to_string()]));
        }
        if !wrong.is_empty() {
            let said = std::mem::take(&mut self.status.text);
            let text = std::iter::once(said).filter(|s| !s.is_empty()).chain(wrong).collect::<Vec<_>>().join("\n");
            self.status = Status { text, error: true, folders: Vec::new() };
        }
    }
}
