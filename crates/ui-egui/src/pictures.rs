//! Pictures in the window: each of the project's sent to the graphics card once, for every view that shows it ([`Pictures`]), and
//! one on the system clipboard, or in a file dropped on the window, put in a view or onto a sheet, and copied out again ([copy and
//! paste](../../../docs/areas/copy-paste.md)).

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model, PlacedImage};
use bimcraft_core::render::{Drawing, Full, Prim, View};
use bimcraft_core::texture::{MAX_IMAGES, MAX_PLACED_SIDE, Picture};
use bimcraft_core::{clipboard, graphics, photos, render};
use bimcraft_i18n::msg;
use egui::{Color32, ColorImage, Context, TextureFilter, TextureHandle, TextureId, TextureOptions};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::{BimApp, Sheet, Status};

/// The most pixels a side a schedule's photo is drawn from, in its grid or on a sheet: one 30 mm wide, sharp zoomed in to four
/// times its size.
pub(crate) const PHOTO: u32 = 512;
/// The most a placed picture is drawn from until a view shows it larger than that, and then all of it is.
const PLACED: u32 = 2048;
/// The most bytes of pictures kept on the graphics card that no view is showing.
const ROOM: usize = 256 << 20;
/// The most of what a view shows a pasted picture takes, across and up.
const SHARE: f64 = 2.0 / 3.0;

/// How many pixels a side of its picture image `p` of a drawing is drawn from, in a view that draws each of the drawing's pixels
/// `k` of the screen's large; none for one that has pixels of its own alone.
pub(crate) fn side(p: &Prim, k: f64) -> Option<(&Picture, u32)> {
    let Prim::Image { full: Some(full), rgba, width, height, .. } = p else { return None };
    if !rgba.is_empty() {
        return Some((&full.picture, PHOTO));
    }
    // As large as the whole picture stands there, the part in view being what it is.
    let [l, t, r, b] = full.part;
    let whole = |shown: u32, from: f64, to: f64| f64::from(shown) * k / (to - from).abs().max(f64::MIN_POSITIVE);
    let larger = whole(*width, l, r).max(whole(*height, t, b));
    Some((&full.picture, if larger > f64::from(PLACED) { MAX_PLACED_SIDE as u32 } else { PLACED }))
}

/// One picture on the graphics card.
struct Sent {
    picture: Picture,
    /// The larger side asked for when it was sent.
    side: u32,
    texture: TextureHandle,
    bytes: usize,
}

/// The project's pictures on the graphics card, the last asked for at the end: each sent once, however many views, sheets and
/// cells show it, and kept through pans, zooms and edits.
#[derive(Default)]
pub(crate) struct Pictures {
    sent: Vec<Sent>,
    /// The bytes kept, where not [`ROOM`].
    pub(crate) room: Option<usize>,
    /// How many times a picture was sent.
    #[cfg(test)]
    pub(crate) uploads: usize,
}

impl Pictures {
    /// The texture of `picture`, whole, at most `side` pixels a side; sent again only where a larger one is wanted than was.
    pub(crate) fn texture(&mut self, ctx: &Context, picture: &Picture, side: u32) -> TextureHandle {
        let (w, h) = picture.size();
        let longest = u32::try_from(w.max(h)).unwrap_or(u32::MAX);
        let most = u32::try_from(ctx.input(|i| i.max_texture_side)).unwrap_or(u32::MAX);
        let side = side.min(longest).min(most).max(1);
        if let Some(i) = self.sent.iter().position(|s| s.picture == *picture) {
            let there = self.sent.remove(i);
            if there.side >= side {
                let texture = there.texture.clone();
                self.sent.push(there);
                return texture;
            }
        }
        let to = f64::from(side) / f64::from(longest.max(1));
        let scaled = |n: usize| (n as f64 * to).round().max(1.0) as usize;
        let size = [scaled(w), scaled(h)];
        let image = ColorImage::from_rgba_unmultiplied(size, &picture.rgba(size[0] as u32, size[1] as u32));
        let options = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
        let texture = ctx.load_texture("picture", image, options);
        #[cfg(test)]
        {
            self.uploads += 1;
        }
        self.sent.push(Sent { picture: picture.clone(), side, texture: texture.clone(), bytes: size[0] * size[1] * 4 });
        // Let go of those asked for longest ago that no view holds: one let go while a view shows it would be sent again with
        // the view's next drawing, and push out another.
        let mut over = self.sent.iter().map(|s| s.bytes).sum::<usize>().saturating_sub(self.room.unwrap_or(ROOM));
        if over > 0 {
            let textures = ctx.tex_manager();
            let textures = textures.read();
            self.sent.retain(|s| {
                let free = over > 0 && textures.meta(s.texture.id()).is_none_or(|m| m.retain_count <= 1);
                over = if free { over.saturating_sub(s.bytes) } else { over };
                !free
            });
        }
        texture
    }
}

/// The textures of the pictures a drawing holds, for as long as it is the one shown.
#[derive(Clone, Default)]
pub(crate) struct Loaded(Option<(Weak<Drawing>, Vec<TextureHandle>)>);

impl Loaded {
    /// The textures loaded.
    #[cfg(test)]
    pub(crate) fn textures(&self) -> &[TextureHandle] {
        self.0.as_ref().map_or(&[], |(_, t)| t)
    }

    /// The pictures drawing `d` holds, in order, loaded once for as long as it is the one shown.
    pub(crate) fn of(&mut self, ctx: &Context, d: &Arc<Drawing>, sent: &mut Pictures) -> Vec<TextureId> {
        if !matches!(&self.0, Some((shown, _)) if shown.ptr_eq(&Arc::downgrade(d))) {
            let k = f64::from(ctx.pixels_per_point());
            let loaded = d
                .prims
                .iter()
                .filter_map(|p| match p {
                    // A placed picture is the project's own, sent once for all the views.
                    Prim::Image { full: Some(_), .. } => side(p, k).map(|(picture, side)| sent.texture(ctx, picture, side)),
                    Prim::Image { width, height, rgba, .. } => {
                        let pixels = ColorImage::from_rgba_unmultiplied([*width as usize, *height as usize], rgba);
                        Some(ctx.load_texture("plan picture", pixels, TextureOptions::NEAREST))
                    }
                    _ => None,
                })
                .collect();
            self.0 = Some((Arc::downgrade(d), loaded));
        }
        self.0.as_ref().map(|(_, t)| t.iter().map(TextureHandle::id).collect()).unwrap_or_default()
    }
}

/// The picture on the system clipboard, if it holds one.
fn on_clipboard() -> Option<Arc<ColorImage>> {
    let image = arboard::Clipboard::new().ok()?.get_image().ok()?;
    let size = [image.width, image.height];
    let whole = image.width.checked_mul(image.height)?.checked_mul(4)? == image.bytes.len();
    whole.then(|| Arc::new(ColorImage::from_rgba_unmultiplied(size, &image.bytes)))
}

/// What reads the system clipboard's picture, which a paste of text asks. A test's window has none: its clipboard is the events
/// it is sent.
pub(crate) fn reader() -> fn() -> Option<Arc<ColorImage>> {
    if cfg!(test) { || None } else { on_clipboard }
}

/// What `view` shows: the least and greatest corners of the box round it.
fn seen(view: &View) -> [P2; 2] {
    let (w, h) = (view.width as f32, view.height as f32);
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].map(|q| view.mm(q));
    let least = |of: fn(&P2) -> f64| corners.iter().map(of).fold(f64::INFINITY, f64::min);
    let most = |of: fn(&P2) -> f64| corners.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
    [P2(least(|p| p.0), least(|p| p.1)), P2(most(|p| p.0), most(|p| p.1))]
}

/// `view` of view `key` in the coordinates its pictures are kept in: a detail of a section's are its section's.
pub(crate) fn own_place(m: &Model, key: Id, view: View) -> View {
    View { cx: view.cx + render::section_shift(m, key), ..view }
}

/// The part of `a` in `b`; `a` where they share none.
fn within(a: [P2; 2], b: [P2; 2]) -> [P2; 2] {
    let c = [P2(a[0].0.max(b[0].0), a[0].1.max(b[0].1)), P2(a[1].0.min(b[1].0), a[1].1.min(b[1].1))];
    if c[0].0 < c[1].0 && c[0].1 < c[1].1 { c } else { a }
}

/// Where a pasted picture `size` mm large goes: as large as that, or as [`SHARE`] of what is `seen`; its middle `at` or as near as
/// keeps it in `room`, where it goes in it, or the middle of what is seen. Its width and its middle.
fn spot(size: (f64, f64), at: Option<P2>, seen: [P2; 2], room: Option<[P2; 2]>) -> (f64, P2) {
    let (across, up) = (seen[1].0 - seen[0].0, seen[1].1 - seen[0].1);
    let k = (across * SHARE / size.0).min(up * SHARE / size.1).min(1.0);
    let (w, h) = (size.0 * k, size.1 * k);
    let at = at.unwrap_or(P2((seen[0].0 + seen[1].0) / 2.0, (seen[0].1 + seen[1].1) / 2.0));
    let keep = |v: f64, lo: f64, hi: f64, half: f64| if hi - lo > 2.0 * half { v.clamp(lo + half, hi - half) } else { (lo + hi) / 2.0 };
    let at = room.map_or(at, |[lo, hi]| P2(keep(at.0, lo.0, hi.0, w / 2.0), keep(at.1, lo.1, hi.1, h / 2.0)));
    (w, at)
}

/// The kinds of file a picture may come in, those refused in plain words with them.
const FILES: [&str; 11] = ["png", "jpg", "jpeg", "webp", "heic", "heif", "avif", "gif", "bmp", "tif", "tiff"];
/// How long files dropped wait for the pointer, seconds, before they go in the middle of the view.
const DROP_WAIT: f64 = 1.0;
/// The space between pictures dropped together, mm of paper.
const GAP: f64 = 5.0;
/// The most pictures dropped together that stand in one row.
const ROW: usize = 4;

fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|e| FILES.iter().any(|f| e.eq_ignore_ascii_case(f)))
}

/// Picture files dropped on the window, until where is known: the system says nothing of the pointer while files are dragged, and
/// tells the window of it again once they are let go.
#[derive(Default)]
pub(crate) struct Drop {
    files: Vec<PathBuf>,
    /// When they were let go.
    at: f64,
    /// Whether the window has drawn a frame knowing where the pointer is, and so what is under it.
    seen: bool,
}

/// A picture of the project's put on the system clipboard: what tells it when it comes back, and whether every plan of its level
/// shows it, so that it goes on no sheet as itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Copied {
    pixels: u64,
    in_every_plan: bool,
}

/// What tells `image` from any other.
fn mark(image: &ColorImage) -> u64 {
    let mut h = DefaultHasher::new();
    (image.resolution(), image.pixels()).hash(&mut h);
    h.finish()
}

/// Where each picture of `sizes` stands side by side, [`ROW`] to a row and rows downward, `gap` apart, from the block's upper left
/// corner: their middles. And the block's size.
fn side_by_side(sizes: &[(f64, f64)], gap: f64) -> (Vec<P2>, (f64, f64)) {
    let (mut middles, mut wide, mut top) = (Vec::new(), 0.0_f64, 0.0);
    for row in sizes.chunks(ROW) {
        let high = row.iter().fold(0.0_f64, |most, s| most.max(s.1));
        let mut left = 0.0;
        for (w, _) in row {
            middles.push(P2(left + w / 2.0, top - high / 2.0));
            left += w + gap;
        }
        wide = wide.max(left - gap);
        top -= high + gap;
    }
    (middles, (wide, -top - gap))
}

/// The view on screen, as one that takes a picture.
struct Place {
    key: Id,
    /// Where on it was asked for, if somewhere.
    at: Option<P2>,
    /// What it shows.
    shown: [P2; 2],
    /// Where a picture has to stay: the paper, or the plan's crop.
    room: Option<[P2; 2]>,
    /// How much of it a millimetre of paper is.
    scale: f64,
    /// Whether a picture put there comes in front: in a section or an elevation, where the building would hide it.
    front: bool,
}

impl BimApp {
    /// The plan, the section, the elevation, the drafting view or the sheet on screen, to put a picture in: at `point`, where on
    /// the window it was asked for, or else under the pointer. None in any other view.
    fn picture_place(&self, point: Option<egui::Pos2>) -> Option<Place> {
        let m = &self.session.model;
        let (key, on_paper, section) = match self.sheet {
            _ if self.active_family().is_some() => return None,
            Sheet::Plan(k) if matches!(m.elements.get(k), Some(Element::Level(_) | Element::PlanView(_) | Element::DetailView(_))) => {
                (k, false, false)
            }
            Sheet::Section(k) => (k, false, true),
            Sheet::Drafting(k) => (k, false, false),
            Sheet::Paper(k) => (k, true, false),
            _ => return None,
        };
        let view = own_place(m, key, self.canvas.view(key)?);
        let rect = self.canvas.rect;
        let asked = point.filter(|q| rect.contains(*q)).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        let at = asked.or(self.cowork_seen.pointer.filter(|(of, _)| *of == key).map(|(_, p)| P2(p.0 + render::section_shift(m, key), p.1)));
        let paper = m.sheet_paper(key).map(|corner| [P2(0.0, 0.0), corner]);
        // A crop on a turned scope box is in its own turned terms: the picture goes under the pointer there.
        let region = match m.elements.get(key) {
            Some(Element::DetailView(v)) if section => Some(v.region),
            _ => None,
        };
        let crop = region.or(m.shown_crop(key)).filter(|_| bimcraft_core::scope_box::crop_turn(m, key).is_none_or(|turn| turn == 0.0));
        let room = if on_paper { paper } else { crop };
        let shown = seen(&view);
        let shown = room.map_or(shown, |room| within(shown, room));
        Some(Place { key, at, shown, room, scale: if on_paper { 1.0 } else { graphics::scale_of(m, key) }, front: section })
    }

    /// Pastes `image`, a picture another program copied, into the plan or onto the sheet on screen: under the pointer, or in the
    /// middle of the view when it is elsewhere, and selected. `point`, where on the window it was asked for, if somewhere.
    pub(crate) fn paste_picture(&mut self, image: &ColorImage, point: Option<egui::Pos2>) {
        let Some(place) = self.picture_place(point) else {
            let text = match self.sheet {
                _ if self.active_family().is_some() => {
                    msg!("Pictures go in floor plans, sections, elevations, drafting views and sheets: open one, then paste.")
                }
                Sheet::Ceiling(_) => msg!("A ceiling plan shows no pictures: paste it in a floor plan or on a sheet."),
                Sheet::Schedule(_) | Sheet::Table(_) => msg!("A photo goes in a column of photos: pick one of its cells, then paste."),
                _ => msg!("Pictures go in floor plans, sections, elevations, drafting views and sheets: open one, then paste."),
            };
            self.status = Status { text: t(text).into(), error: true, folders: Vec::new() };
            return;
        };
        let [w, h] = image.resolution();
        let px = photos::SCREEN_PX * place.scale;
        let (width, at) = spot((w.max(1) as f64 * px, h.max(1) as f64 * px), place.at, place.shown, place.room);
        let rgba: Vec<u8> = image.pixels().iter().flat_map(Color32::to_srgba_unmultiplied).collect();
        let data = match photos::placed_pixels(w, h, &rgba) {
            Ok(data) => data,
            Err(text) => {
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            }
        };
        let Some(made) =
            self.run("image", json!({"data": data, "view": place.key, "at": [at.0, at.1], "width": width, "front": place.front}))
        else {
            return;
        };
        self.set_tool(crate::Tool::Modify);
        self.selection = made["id"].as_u64().into_iter().collect();
        self.status = Status { text: t(msg!("Picture pasted. Drag it to move it.")).into(), error: false, folders: Vec::new() };
    }

    /// Takes the pictures out of `dropped`, files let go over the window, to put in the view under the pointer; the rest open as
    /// projects. On the start page there is no view, and all of them do.
    pub(crate) fn take_dropped_pictures(&mut self, ctx: &Context, dropped: &mut Vec<PathBuf>) {
        if !self.home.shown {
            let (pictures, rest) = std::mem::take(dropped).into_iter().partition(|p| is_picture(p));
            *dropped = rest;
            if !Vec::is_empty(&pictures) {
                self.dropped = Some(Drop { files: pictures, at: ctx.input(|i| i.time), seen: false });
            }
        }
        let Some(mut drop) = self.dropped.take() else { return };
        // Now that the pointer is known, it may be over the Assistant, whose files these are then.
        self.drop_on_assistant(ctx, &mut drop.files);
        if drop.files.is_empty() {
            return;
        }
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let waited = ctx.input(|i| i.time) - drop.at >= DROP_WAIT;
        if (pointer.is_some() && drop.seen) || waited {
            self.drop_pictures(&drop.files, pointer);
            return;
        }
        drop.seen = pointer.is_some();
        self.dropped = Some(drop);
        ctx.request_repaint();
    }

    /// The pictures at `paths` put in the plan or onto the sheet on screen, side by side with the middle of them all under
    /// `point`, and selected: one undo step.
    fn drop_pictures(&mut self, paths: &[PathBuf], point: Option<egui::Pos2>) {
        let refused = |text: &'static str| Status { text: t(text).into(), error: true, folders: Vec::new() };
        if self.sketch.is_some() {
            self.status = refused(msg!("Finish or cancel the sketch first, then drop the pictures."));
            return;
        }
        let Some(place) = self.picture_place(point) else {
            self.status = refused(msg!(
                "Pictures go in floor plans, sections, elevations, drafting views and sheets: open one, then drop them there."
            ));
            return;
        };
        let mut wrong: Vec<String> = Vec::new();
        let left = paths.len().saturating_sub(MAX_IMAGES);
        if left > 0 {
            wrong.push(tf("Pictures left out, past the most a project holds: {}", &[&left.to_string()]));
        }
        let mut read = |path: &PathBuf| photos::placed_file(path).map_err(|e| wrong.push(e)).ok();
        let files: Vec<_> = paths.iter().take(MAX_IMAGES).filter_map(&mut read).collect();
        let px = photos::SCREEN_PX * place.scale;
        let sizes: Vec<(f64, f64)> = files.iter().map(|(_, (w, h))| ((*w).max(1) as f64 * px, (*h).max(1) as f64 * px)).collect();
        if !sizes.is_empty() {
            let (middles, block) = side_by_side(&sizes, GAP * place.scale);
            let (width, middle) = spot(block, place.at, place.shown, place.room);
            let k = width / block.0;
            let corner = P2(middle.0 - width / 2.0, middle.1 + block.1 * k / 2.0);
            let commands: Vec<(&str, Value)> = files
                .into_iter()
                .zip(&sizes)
                .zip(&middles)
                .map(|(((mut p, _), size), at)| {
                    p["view"] = json!(place.key);
                    p["at"] = json!([corner.0 + at.0 * k, corner.1 + at.1 * k]);
                    p["width"] = json!(size.0 * k);
                    p["front"] = json!(place.front);
                    ("image", p)
                })
                .collect();
            // What is being written or drawn is done with first, as with any tool chosen.
            self.set_tool(crate::Tool::Modify);
            match self.exec_batch("Image", &commands) {
                Ok(made) => {
                    self.selection = made.iter().filter_map(|v| v["id"].as_u64()).collect();
                    let text = t(msg!("Pictures placed. Drag them to move them.")).into();
                    self.status = Status { text, error: false, folders: Vec::new() };
                }
                Err(e) => wrong.push(e),
            }
        }
        if !wrong.is_empty() {
            self.status = Status { text: wrong.join("\n"), error: true, folders: Vec::new() };
        }
    }

    /// The picture selected alone, as it stands in its view: what Copy to Clipboard gives other programs. None for a PDF's page
    /// and a linked file's, which another BIMCraft window takes as what they are, with their lines and their file.
    pub(crate) fn selected_picture(&self) -> Option<(ColorImage, Copied)> {
        let m = &self.session.model;
        let [id] = self.selection.as_slice() else { return None };
        let Some(Element::Image(im)) = m.elements.get(*id) else { return None };
        if im.path.is_some() || m.pdfs.contains_key(&im.picture) {
            return None;
        }
        let picture = m.images.get(&im.picture)?;
        // What its crop leaves of it.
        let [l, top, r, b] = im.crop.unwrap_or_default();
        let left = |n: usize, cut: f64| ((n as f64 * (1.0 - cut)).round() as usize).clamp(1, n.max(1));
        let (w, h) = (left(picture.size().0, l + r), left(picture.size().1, top + b));
        let shows = Full { part: [l, top, 1.0 - r, 1.0 - b], ..Full::whole(picture.clone()) };
        let mut image = ColorImage::from_rgba_unmultiplied([w, h], &shows.rgba(u32::try_from(w).ok()?, u32::try_from(h).ok()?));
        // All of it backwards is it mirrored both ways; each row backwards, left to right.
        if im.flip_y {
            image.pixels_mut().reverse();
        }
        if im.flip_x != im.flip_y {
            image.pixels_mut().chunks_mut(w.max(1)).for_each(<[Color32]>::reverse);
        }
        let copied = Copied { pixels: mark(&image), in_every_plan: im.view.is_none() };
        Some((image, copied))
    }

    /// Whether `image`, on the system clipboard, is the picture this window copied last, for a view that takes it: it pastes as
    /// the element it was, as large on paper, and the project keeps the one picture.
    pub(crate) fn own_picture(&self, image: &ColorImage) -> bool {
        self.copied_picture.is_some_and(|c| {
            // A detail takes no elements pasted, and one in every plan of its level is no view's own.
            let there = self.picture_place(None).is_some_and(|p| clipboard::Frame::of(&self.session.model, p.key).is_some());
            there && !(c.in_every_plan && !matches!(self.sheet, Sheet::Plan(_))) && c.pixels == mark(image)
        })
    }

    /// The pictures selected.
    pub(crate) fn pictures_selected(&self) -> impl Iterator<Item = (Id, &PlacedImage)> {
        let m = &self.session.model;
        self.selection.iter().filter_map(|id| if let Some(Element::Image(im)) = m.elements.get(*id) { Some((*id, im)) } else { None })
    }

    /// Reset Crop: the pictures selected shown whole, what showed of them staying where it is.
    pub(crate) fn uncrop_pictures(&mut self) {
        let ids: Vec<Id> = self.pictures_selected().filter(|(_, im)| im.crop.is_some()).map(|(id, _)| id).collect();
        if !ids.is_empty() {
            self.run("modify", json!({"ids": ids, "crop": null}));
        }
    }

    /// Bring to Front and Send to Back: the pictures selected drawn over their view's lines, or under them.
    pub(crate) fn order_pictures(&mut self, front: bool) {
        let ids: Vec<Id> = self.pictures_selected().filter(|(_, im)| im.front != front).map(|(id, _)| id).collect();
        if !ids.is_empty() {
            self.run("modify", json!({"ids": ids, "front": front}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEN: [P2; 2] = [P2(0.0, 0.0), P2(300.0, 150.0)];

    #[test]
    fn a_pasted_picture_keeps_its_size_or_shrinks_to_two_thirds_of_the_view() {
        assert_eq!(spot((60.0, 30.0), None, SEEN, None), (60.0, P2(150.0, 75.0)));
        assert_eq!(spot((600.0, 100.0), None, SEEN, None).0, 200.0);
        assert_eq!(spot((100.0, 200.0), None, SEEN, None).0, 50.0);
    }

    #[test]
    fn pictures_dropped_together_stand_side_by_side_four_to_a_row() {
        let (middles, block) = side_by_side(&[(60.0, 30.0), (20.0, 50.0)], 5.0);
        assert_eq!((middles, block), (vec![P2(30.0, -25.0), P2(75.0, -25.0)], (85.0, 50.0)));
        let (middles, block) = side_by_side(&[(10.0, 10.0); 5], 5.0);
        assert_eq!((middles[4], block), (P2(5.0, -20.0), (55.0, 25.0)));
    }

    #[test]
    fn a_pasted_picture_stays_on_its_paper() {
        let at = |p| spot((60.0, 30.0), Some(p), SEEN, Some(SEEN)).1;
        assert_eq!(at(P2(100.0, 50.0)), P2(100.0, 50.0));
        assert_eq!(at(P2(-20.0, 149.0)), P2(30.0, 135.0));
        // Zoomed in on a corner, the pointer's place is off what the paper has room for.
        assert_eq!(spot((60.0, 30.0), Some(P2(10.0, 10.0)), [P2(0.0, 0.0), P2(90.0, 45.0)], Some(SEEN)), (60.0, P2(30.0, 15.0)));
    }
}

/// The most pixels a side a placed picture is shown from in a preview, which is a few hundred points wide.
const PREVIEWED: u32 = 1024;

/// Textures for the pictures `d` holds, in the order the canvas's `paint` consumes them (one per `Prim::Image`), as a preview shows them:
/// one of the project's pictures whole, as `paint` cuts it to its part, and grey where the drawing says so.
pub(crate) fn preview(ctx: &Context, d: &Drawing) -> Vec<TextureHandle> {
    let load = |size: [usize; 2], rgba: &[u8]| {
        ctx.load_texture("export preview picture", ColorImage::from_rgba_unmultiplied(size, rgba), TextureOptions::LINEAR)
    };
    let one = |p: &Prim| match p {
        Prim::Image { full: Some(full), .. } => {
            let (w, h) = full.picture.size();
            let to = (f64::from(PREVIEWED) / w.max(h).max(1) as f64).min(1.0);
            let [w, h] = [w, h].map(|n| (n as f64 * to).round().max(1.0) as u32);
            let whole = Full { grey: full.grey, ..Full::whole(full.picture.clone()) };
            Some(load([w as usize, h as usize], &whole.rgba(w, h)))
        }
        Prim::Image { width, height, rgba, .. } => Some(load([*width as usize, *height as usize], rgba)),
        _ => None,
    };
    d.prims.iter().filter_map(one).collect()
}
