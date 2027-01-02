//! The picture at the head of View Range: the four planes in a section through a house, and a card that says what each does.
//! The file (`assets/help/view-range.jpg`) has no words: they are set over it, in the interface's language, each plane by the
//! name the form gives it.

use std::sync::Arc;

use bimcraft_core::view_range::Plane;
use bimcraft_i18n::msg;
use egui::text::LayoutJob;
use egui::{Align, Align2, Color32, FontId, Galley, Painter, Pos2, Rect, pos2, vec2};

use super::label;
use crate::lang::t;
use crate::style::semibold_for;

/// The picture's size, its own pixels, which every place below is in.
const SIZE: egui::Vec2 = vec2(760.0, 342.0);
/// The card's text.
const INK: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
/// The smallest lettering a text too long for its place comes down to, points.
const SMALLEST: f32 = 6.0;

/// Where plane `p`'s words go, and its colour: its line's height in the section and where that line starts, and its row of the
/// card, top and bottom.
fn place(p: Plane) -> (Color32, Pos2, (f32, f32)) {
    match p {
        Plane::Top => (Color32::from_rgb(0x05, 0x63, 0xc1), pos2(82.0, 108.0), (84.0, 129.0)),
        Plane::Cut => (Color32::from_rgb(0xe0, 0x1f, 0x1f), pos2(83.0, 181.0), (133.0, 181.0)),
        Plane::Bottom => (Color32::from_rgb(0x15, 0x96, 0x2c), pos2(84.0, 245.5), (186.0, 241.0)),
        Plane::Depth => (Color32::from_rgb(0x71, 0x2c, 0xb0), pos2(93.0, 290.0), (246.0, 301.0)),
    }
}

/// What the card says plane `p` does.
fn does(p: Plane) -> &'static str {
    match p {
        Plane::Top => msg!("Upper limit of the view. Elements above it are not shown."),
        Plane::Cut => msg!("The height at which elements are cut (walls, floors, roofs): what is shown cut, and what in projection."),
        Plane::Bottom => msg!("Lower limit of the main view. Elements between it and the cut plane are shown in projection (uncut)."),
        Plane::Depth => msg!("Additional depth below the bottom. Elements in this zone are shown, usually in halftone."),
    }
}

/// `text` wrapped to `room`, points, in lettering of `size` or, where that is too long for it, the largest that fits.
fn fitted(
    p: &Painter,
    text: &str,
    room: egui::Vec2,
    (size, halign): (f32, Align),
    color: Color32,
    font: impl Fn(f32) -> FontId,
) -> Arc<Galley> {
    let mut size = size;
    loop {
        let g = p.layout_job(LayoutJob { halign, ..LayoutJob::simple(text.to_string(), font(size), color, room.x) });
        // A word wider than the room is broken between its letters: smaller lettering keeps it whole.
        let broken = g.rows.iter().zip(g.rows.iter().skip(1)).any(|(a, b)| {
            // (Chinese breaks between any two.)
            let inside = |c: Option<&egui::epaint::text::Glyph>| c.is_some_and(|c| c.chr.is_alphanumeric() && c.chr < '\u{2e80}');
            inside(a.glyphs.last()) && inside(b.glyphs.first())
        });
        if size <= SMALLEST || (g.size().y <= room.y && !broken) {
            return g;
        }
        size -= 0.5;
    }
}

/// A plane's name on its colour, in `area`: as tall as the name needs, about the middle of it.
fn tag(p: &Painter, plane: Plane, area: Rect, scale: f32) {
    let (color, ..) = place(plane);
    let room = area.size() - vec2(8.0, 4.0) * scale;
    let name = fitted(p, t(label(plane)), room, (11.5 * scale, Align::Center), Color32::WHITE, |s| semibold_for(p, s));
    let tall = (name.size().y + 4.0 * scale).max(22.0 * scale);
    p.rect_filled(Rect::from_center_size(area.center(), vec2(area.width(), tall)), 4.0 * scale, color);
    // Set about its middle, a text's own zero is its middle too.
    p.galley(area.center() - vec2(0.0, name.size().y / 2.0), name, Color32::WHITE);
}

/// Sets the words over the picture, shown in `shown`.
pub(super) fn words(p: &Painter, shown: Rect) {
    let scale = shown.width() / SIZE.x;
    let at = |x: f32, y: f32| shown.min + vec2(x, y) * scale;
    let area = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    let head = area(436.0, 56.0, 745.0, 79.0);
    let title = fitted(p, t("The Four View Range Levels"), head.size(), (14.5 * scale, Align::Min), Color32::WHITE, |s| semibold_for(p, s));
    p.galley(Align2::LEFT_CENTER.anchor_size(head.left_center(), title.size()).min, title, Color32::WHITE);
    for plane in Plane::ALL {
        let (_, line, (top, bottom)) = place(plane);
        tag(p, plane, area(3.0, line.y - 16.0, line.x, line.y + 16.0), scale);
        tag(p, plane, area(433.0, top + 2.0, 505.0, top + 34.0), scale);
        let room = area(512.0, top, 662.0, bottom);
        let text = fitted(p, t(does(plane)), room.size(), (11.0 * scale, Align::Min), INK, FontId::proportional);
        p.galley(room.min, text, INK);
    }
}
