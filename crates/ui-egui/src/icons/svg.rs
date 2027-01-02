//! Render each visible SVG once per physical size. A small icon's texture describes ink coverage, so it can be shared by
//! disabled, selected and themed buttons; a large one's is in colour, one for each set of colours. Both work in the software
//! renderer.

use std::collections::HashMap;

use egui::{Color32, ColorImage, Id, Painter, Rect, TextureHandle, TextureOptions, pos2, vec2};
use resvg::{tiny_skia, usvg};

use super::{Icon, colours::Colours};

type Key = (Icon, u32);

/// The sets of colours kept at once: the window's and the one before it. An accent dragged through a hundred colours leaves
/// no more than that behind.
const KEPT: usize = 2;

/// The icons drawn so far, by their size in pixels.
#[derive(Clone, Default)]
struct Textures {
    inked: HashMap<Key, TextureHandle>,
    shaded: Vec<(Colours, HashMap<Key, TextureHandle>)>,
}

impl Textures {
    fn get(&self, key: &Key, colours: Option<&Colours>) -> Option<TextureHandle> {
        match colours {
            None => self.inked.get(key),
            Some(of) => self.shaded.iter().find(|(c, _)| c == of).and_then(|(_, m)| m.get(key)),
        }
        .cloned()
    }

    fn insert(&mut self, key: Key, colours: Option<Colours>, texture: TextureHandle) {
        let Some(of) = colours else {
            self.inked.insert(key, texture);
            return;
        };
        match self.shaded.iter_mut().find(|(c, _)| *c == of) {
            Some((_, m)) => {
                m.insert(key, texture);
            }
            None => {
                self.shaded.insert(0, (of, HashMap::from([(key, texture)])));
                self.shaded.truncate(KEPT);
            }
        }
    }
}

/// The textures last as long as the context does — kept in its own data, not in egui's per-frame caches: a
/// `FramePublisher`'s entries are evicted when another viewport ends a pass in the same frame (a dialog in its own window
/// does), and the icons were then rasterized again on every pass.
fn store_id() -> Id {
    Id::unique("bimcraft-svg-icon-textures")
}

fn render(svg: &str, pixels: u32) -> Option<tiny_skia::Pixmap> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let mut image = tiny_skia::Pixmap::new(pixels, pixels)?;
    let scale = pixels as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut image.as_mut());
    Some(image)
}

/// The compact drawing as ink coverage.
fn inked(icon: Icon, pixels: u32) -> Option<ColorImage> {
    let image = render(icon.svg(true), pixels)?;
    // tiny-skia returns premultiplied grey. Paper contributes no ink, and the masters'
    // darkest line (#353535) contributes full ink, including at antialiased edges.
    let colors = image.pixels().iter().map(|p| {
        let density = u32::from(p.alpha() - p.red());
        let coverage = ((density * 255 + 101) / (255 - 0x35)).min(255);
        Color32::from_white_alpha(coverage as u8)
    });
    Some(ColorImage::new([pixels as usize; 2], colors.collect()))
}

/// The large drawing in `colours`.
fn shaded(icon: Icon, colours: &Colours, pixels: u32) -> Option<ColorImage> {
    let image = render(&colours.dress(icon.svg(false)), pixels)?;
    let colors = image.pixels().iter().map(|p| Color32::from_rgba_premultiplied(p.red(), p.green(), p.blue(), p.alpha()));
    Some(ColorImage::new([pixels as usize; 2], colors.collect()))
}

/// The compact drawing in `ink`, or the large one in `colours`, as faded as `ink` is.
pub(super) fn paint(painter: &Painter, icon: Icon, allocation: Rect, ink: Color32, colours: Option<Colours>) {
    let side = allocation.width().min(allocation.height());
    if !allocation.is_finite() || !side.is_finite() || side <= 0.0 || !painter.is_visible() || !painter.clip_rect().intersects(allocation) {
        return;
    }
    let pixels = (side * painter.pixels_per_point()).round().clamp(1.0, 512.0) as u32;
    let key = (icon, pixels);
    let ctx = painter.ctx();
    let cached = ctx.data(|d| d.get_temp::<Textures>(store_id())).and_then(|t| t.get(&key, colours.as_ref()));
    let texture = match cached {
        Some(texture) => texture,
        None => {
            let image = match &colours {
                Some(c) => shaded(icon, c, pixels),
                None => inked(icon, pixels),
            };
            let Some(image) = image else { return };
            let texture = ctx.load_texture(icon.name(), image, TextureOptions::LINEAR);
            let mut all = ctx.data(|d| d.get_temp::<Textures>(store_id())).unwrap_or_default();
            all.insert(key, colours, texture.clone());
            ctx.data_mut(|d| d.insert_temp(store_id(), all));
            texture
        }
    };
    let tint = if colours.is_some() { Color32::from_white_alpha(ink.a()) } else { ink };
    painter.image(
        texture.id(),
        Rect::from_center_size(allocation.center(), vec2(side, side)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        tint,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::DARK;

    #[test]
    fn both_svg_masters_render_inside_their_native_cells() -> Result<(), String> {
        let colours = Colours::of(&DARK);
        let mut over = Vec::new();
        for &icon in Icon::ALL {
            for (image, size) in [(inked(icon, 16), 16_usize), (shaded(icon, &colours, 32), 32)] {
                let image = image.ok_or_else(|| format!("Invalid SVG for {icon:?} at {size}"))?;
                assert!(image.pixels().iter().any(|p| p.a() > 150), "{icon:?} at {size}");
                let edge = size - 1;
                let most = (0..=edge).flat_map(|i| [(0, i), (edge, i), (i, 0), (i, edge)]).map(|xy| image[xy].a()).max();
                if most.is_some_and(|a| a >= 40) {
                    over.push((icon, size, most));
                }
            }
        }
        assert!(over.is_empty(), "these run over their cells: {over:?}");
        Ok(())
    }

    #[test]
    fn a_large_icon_follows_the_accent_and_old_colours_are_let_go() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let cell = Rect::from_min_size(pos2(0.0, 0.0), vec2(32.0, 32.0));
            for r in 0..20 {
                let colours = Colours::of(&crate::style::Palette { accent: Color32::from_rgb(r * 12, 90, 60), ..DARK });
                paint(ui.painter(), Icon::Wall, cell, Color32::WHITE, Some(colours));
                paint(ui.painter(), Icon::Wall, cell, Color32::WHITE, None);
            }
        });
        out.textures_delta.clear();
        let kept = ctx.data(|d| d.get_temp::<Textures>(store_id())).unwrap_or_default();
        assert_eq!((kept.inked.len(), kept.shaded.len()), (1, KEPT));
        let red =
            |c: u32| shaded(Icon::Wall, &Colours::of(&crate::style::Palette { accent: Color32::from_rgb(c as u8, 60, 60), ..DARK }), 32);
        assert_ne!(red(60).map(|i| i.pixels().to_vec()), red(240).map(|i| i.pixels().to_vec()));
    }
}
