//! Pictures in the window: each of the project's sent to the graphics card once, for every view that shows it ([`Pictures`]), and
//! one on the system clipboard pasted into a plan or onto a sheet ([copy and paste](../../../docs/areas/copy-paste.md)).

use std::sync::Arc;

use bimcraft_core::geom::P2;
use bimcraft_core::model::Element;
use bimcraft_core::render::{Prim, Rgb, View};
use bimcraft_core::texture::{MAX_PLACED_SIDE, Picture};
use bimcraft_core::{graphics, photos};
use bimcraft_i18n::msg;
use egui::{Color32, ColorImage, Context, TextureFilter, TextureHandle, TextureOptions};
use serde_json::json;

use crate::lang::t;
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

/// `picture` whole and without its colours, at most `side` pixels a side.
pub(crate) fn grey(picture: &Picture, side: u32) -> ColorImage {
    let (w, h) = picture.size();
    let to = (f64::from(side) / w.max(h).max(1) as f64).min(1.0);
    let size = [w, h].map(|n| (n as f64 * to).round().max(1.0) as usize);
    let mut rgba = picture.rgba(size[0] as u32, size[1] as u32);
    for px in rgba.as_chunks_mut::<4>().0 {
        let Rgb(r, g, b) = Rgb(px[0], px[1], px[2]).grey();
        (px[0], px[1], px[2]) = (r, g, b);
    }
    ColorImage::from_rgba_unmultiplied(size, &rgba)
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

impl BimApp {
    /// Pastes `image`, a picture another program copied, into the plan or onto the sheet on screen: under the pointer, or in the
    /// middle of the view when it is elsewhere, and selected. `point`, where on the window it was asked for, if somewhere.
    pub(crate) fn paste_picture(&mut self, image: &ColorImage, point: Option<egui::Pos2>) {
        let refused = |text: &'static str| Status { text: t(text).into(), error: true, folders: Vec::new() };
        let m = &self.session.model;
        let sheet = if self.active_family().is_some() { None } else { Some(self.sheet) };
        let (key, on_paper) = match sheet {
            Some(Sheet::Plan(k)) if matches!(m.elements.get(k), Some(Element::Level(_) | Element::PlanView(_))) => (k, false),
            Some(Sheet::Paper(k)) => (k, true),
            Some(Sheet::Ceiling(_)) => {
                self.status = refused(msg!("A ceiling plan shows no pictures: paste it in a floor plan or on a sheet."));
                return;
            }
            Some(Sheet::Schedule(_) | Sheet::Table(_)) => {
                self.status = refused(msg!("A photo goes in a column of photos: pick one of its cells, then paste."));
                return;
            }
            _ => {
                self.status = refused(msg!("Pictures go in plans and sheets: open one, then paste."));
                return;
            }
        };
        let Some(view) = self.canvas.view(key) else { return };
        let rect = self.canvas.rect;
        let asked = point.filter(|q| rect.contains(*q)).map(|q| view.mm((q.x - rect.min.x, q.y - rect.min.y)));
        let at = asked.or(self.cowork_seen.pointer.filter(|(of, _)| *of == key).map(|(_, p)| p));
        let paper = m.sheet_paper(key).map(|corner| [P2(0.0, 0.0), corner]);
        // A crop on a turned scope box is in its own turned terms: the picture goes under the pointer there.
        let crop = m.shown_crop(key).filter(|_| bimcraft_core::scope_box::crop_turn(m, key).is_none_or(|turn| turn == 0.0));
        let room = if on_paper { paper } else { crop };
        let shown = seen(&view);
        let shown = room.map_or(shown, |room| within(shown, room));
        let [w, h] = image.resolution();
        let px = photos::SCREEN_PX * if on_paper { 1.0 } else { graphics::scale_of(m, key) };
        let (width, at) = spot((w.max(1) as f64 * px, h.max(1) as f64 * px), at, shown, room);
        let rgba: Vec<u8> = image.pixels().iter().flat_map(Color32::to_srgba_unmultiplied).collect();
        let data = match photos::placed_pixels(w, h, &rgba) {
            Ok(data) => data,
            Err(text) => {
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            }
        };
        let Some(made) = self.run("image", json!({"data": data, "view": key, "at": [at.0, at.1], "width": width})) else { return };
        self.set_tool(crate::Tool::Modify);
        self.selection = made["id"].as_u64().into_iter().collect();
        self.status = Status { text: t(msg!("Picture pasted. Drag it to move it.")).into(), error: false, folders: Vec::new() };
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
    fn a_pasted_picture_stays_on_its_paper() {
        let at = |p| spot((60.0, 30.0), Some(p), SEEN, Some(SEEN)).1;
        assert_eq!(at(P2(100.0, 50.0)), P2(100.0, 50.0));
        assert_eq!(at(P2(-20.0, 149.0)), P2(30.0, 135.0));
        // Zoomed in on a corner, the pointer's place is off what the paper has room for.
        assert_eq!(spot((60.0, 30.0), Some(P2(10.0, 10.0)), [P2(0.0, 0.0), P2(90.0, 45.0)], Some(SEEN)), (60.0, P2(30.0, 15.0)));
    }
}
