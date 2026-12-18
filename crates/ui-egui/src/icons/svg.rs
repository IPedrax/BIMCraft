//! Render each visible SVG once per physical size. The texture describes ink coverage, so it
//! can be shared by disabled, selected and themed buttons, including in the software renderer.

use std::collections::HashMap;

use egui::{Color32, ColorImage, Id, Painter, Rect, TextureHandle, TextureOptions, pos2, vec2};
use resvg::{tiny_skia, usvg};

use super::Icon;

type Key = (Icon, bool, u32);
type Textures = HashMap<Key, TextureHandle>;

/// The icons never change, so their textures last as long as the context does — kept in its own data, not in egui's
/// per-frame caches: a `FramePublisher`'s entries are evicted when another viewport ends a pass in the same frame (a
/// dialog in its own window does), and the icons were then rasterized again on every pass.
fn store_id() -> Id {
    Id::unique("bimcraft-svg-icon-textures")
}

fn raster(icon: Icon, compact: bool, pixels: u32) -> Option<ColorImage> {
    let tree = usvg::Tree::from_str(icon.svg(compact), &usvg::Options::default()).ok()?;
    let mut image = tiny_skia::Pixmap::new(pixels, pixels)?;
    let scale = pixels as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut image.as_mut());
    // tiny-skia returns premultiplied grey. Paper contributes no ink, and the masters'
    // darkest line (#353535) contributes full ink, including at antialiased edges.
    let colors = image.pixels().iter().map(|p| {
        let density = u32::from(p.alpha() - p.red());
        let coverage = ((density * 255 + 101) / (255 - 0x35)).min(255);
        Color32::from_white_alpha(coverage as u8)
    });
    Some(ColorImage::new([pixels as usize; 2], colors.collect()))
}

pub(super) fn paint(painter: &Painter, icon: Icon, allocation: Rect, ink: Color32) {
    let side = allocation.width().min(allocation.height());
    if !allocation.is_finite() || !side.is_finite() || side <= 0.0 || !painter.is_visible() || !painter.clip_rect().intersects(allocation) {
        return;
    }
    let compact = side <= 19.0;
    let pixels = (side * painter.pixels_per_point()).round().clamp(1.0, 512.0) as u32;
    let key = (icon, compact, pixels);
    let ctx = painter.ctx();
    let cached = ctx.data_mut(|d| d.get_temp::<Textures>(store_id()).and_then(|m| m.get(&key).cloned()));
    let texture = match cached {
        Some(texture) => texture,
        None => {
            let Some(image) = raster(icon, compact, pixels) else { return };
            let texture = ctx.load_texture(icon.name(), image, TextureOptions::LINEAR);
            let mut map = ctx.data_mut(|d| d.get_temp::<Textures>(store_id()).unwrap_or_default());
            map.insert(key, texture.clone());
            ctx.data_mut(|d| d.insert_temp(store_id(), map));
            texture
        }
    };
    let id = texture.id();
    painter.image(
        id,
        Rect::from_center_size(allocation.center(), vec2(side, side)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        ink,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_svg_masters_render_inside_their_native_cells() -> Result<(), String> {
        for &icon in Icon::ALL {
            for (compact, size) in [(true, 16), (false, 32)] {
                let image = raster(icon, compact, size).ok_or_else(|| format!("Invalid SVG for {icon:?} at {size}"))?;
                assert!(image.pixels().iter().any(|p| p.a() > 150), "{icon:?} at {size}");
                let edge = size as usize - 1;
                for i in 0..=edge {
                    for xy in [(0, i), (edge, i), (i, 0), (i, edge)] {
                        assert!(image[xy].a() < 12, "{icon:?} touches its {size}px cell at {xy:?}");
                    }
                }
            }
        }
        Ok(())
    }
}
