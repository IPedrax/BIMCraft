//! A small picture of a library's entry, for a front end's list: a profile's shape, a family standing on its own, a type's
//! profile. An entry with nothing of its own to show (a wall type) has none, and the front end shows its category's icon.

use std::collections::BTreeSet;

use super::{Item, Library, bare, needs};
use crate::family::{Family, annotation};
use crate::geom::P2;
use crate::graphics::Look;
use crate::library::Kind;
use crate::model::Element;
use crate::view3d::Scene;

/// The longest side a picture is made at, px.
const MAX_SIDE: u32 = 512;
/// Samples along each side of a pixel of a profile's shape, for smooth edges.
const SAMPLES: u32 = 4;

/// Pixels, row by row: red, green, blue and alpha.
pub struct Picture {
    pub side: u32,
    pub rgba: Vec<u8>,
    pub on: On,
}

/// What a picture stands on: it is clear where there is nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// A shape in white, to be tinted with the front end's ink.
    Ink,
    /// A thing in its own colours, for the ground a 3D view has.
    Canvas,
    /// A sheet, which is white whatever the canvas is.
    Paper,
}

/// The picture of `item`, `side` px square; none for what has nothing of its own to show.
pub fn picture(library: &Library, item: &Item, side: u32) -> Option<Picture> {
    let side = side.clamp(8, MAX_SIDE);
    let m = &*library.model;
    match &item.kind {
        Kind::Family => {
            let family = m.families.get(&item.name)?;
            let ty = family.types.keys().next()?;
            if family.is_profile() { shape(family, ty, side) } else { alone(library, &item.name, ty, side) }
        }
        // A type made with a profile shows it: a fascia, a gutter, a mullion.
        Kind::Type(_) => {
            let mut one = bare(m);
            crate::insert::copy_definition(&mut one, m, &item.kind, &item.name, &item.name).then_some(())?;
            needs(&one).into_keys().filter(|(k, _)| *k == Kind::FamilyType).find_map(|(_, n)| {
                let (family, ty) = m.families.iter().filter(|(_, f)| f.is_profile()).find_map(|(f, family)| {
                    let ty = n.strip_prefix(f.as_str())?.strip_prefix(": ")?;
                    family.types.contains_key(ty).then_some((family, ty))
                })?;
                shape(family, ty, side)
            })
        }
        _ => None,
    }
}

/// Profile family `family`'s type `ty`, filled, as large as the square takes with a margin.
fn shape(family: &Family, ty: &str, side: u32) -> Option<Picture> {
    let regions = family.profile_regions(ty, &Default::default()).ok()?;
    let rings: Vec<&[P2]> = regions.iter().flat_map(|r| std::iter::once(&r.outer).chain(&r.holes)).map(Vec::as_slice).collect();
    let (mut lo, mut hi) = (P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in rings.iter().copied().flatten() {
        (lo, hi) = (P2(lo.0.min(p.0), lo.1.min(p.1)), P2(hi.0.max(p.0), hi.1.max(p.1)));
    }
    let size = (hi.0 - lo.0).max(hi.1 - lo.1);
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    let n = side * SAMPLES;
    let step = size / 0.84 / f64::from(n);
    let (left, top) = ((lo.0 + hi.0 - step * f64::from(n)) / 2.0, (lo.1 + hi.1 + step * f64::from(n)) / 2.0);
    let mut hits = vec![0u32; (side * side) as usize];
    // Row by row, what lies between each odd crossing of the outlines and the next.
    for row in 0..n {
        let y = top - (f64::from(row) + 0.5) * step;
        let mut at: Vec<f64> = Vec::new();
        for ring in &rings {
            for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                if (a.1 > y) != (b.1 > y) {
                    at.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
        }
        at.sort_by(f64::total_cmp);
        for pair in at.as_chunks::<2>().0 {
            let sample = |x: f64| ((x - left) / step - 0.5).ceil().clamp(0.0, f64::from(n)) as u32;
            for col in sample(pair[0])..sample(pair[1]) {
                if let Some(h) = hits.get_mut((row / SAMPLES * side + col / SAMPLES) as usize) {
                    *h += 1;
                }
            }
        }
    }
    let full = SAMPLES * SAMPLES;
    let rgba = hits.iter().flat_map(|h| [255, 255, 255, (h.min(&full) * 255 / full) as u8]).collect();
    Some(Picture { side, rgba, on: On::Ink })
}

/// Family `name`'s type `ty` as `render` previews it: standing in 3D, or on its paper when it is a drawing.
fn alone(library: &Library, name: &str, ty: &str, side: u32) -> Option<Picture> {
    let family = library.model.families.get(name)?;
    let s = crate::commands::family_alone(&library.model, name, ty, crate::family::DEFAULT_WALL).ok()?;
    let m = &*s.model;
    if !family.is_paper() {
        // It alone: not the wall or the floor it stands in, nor the levels.
        let others: BTreeSet<_> = m.elements.iter().filter(|(_, e)| e.family().is_none()).map(|(id, _)| *id).collect();
        let (scene, look) = (Scene::new(m), Look::default().without(&others));
        let mut image = scene.render_in(&scene.fill(side, &look), &[], &look);
        let empty: Vec<usize> = (0..(side * side) as usize).filter(|i| image.empty_at(*i)).collect();
        for i in empty {
            if let Some(alpha) = image.rgba.get_mut(i * 4 + 3) {
                *alpha = 0;
            }
        }
        return Some(Picture { side, rgba: image.rgba, on: On::Canvas });
    }
    let (id, sheet) = m.elements.iter().find_map(|(id, e)| match e {
        Element::Sheet(_) => Some((*id, m.sheet_paper(*id)?)),
        _ => None,
    })?;
    let d = crate::sheet::draw(m, id)?;
    // What the symbol takes of its sheet, or all of a title block's, in the drawing's pixels.
    let per_mm = f64::from(d.view.width) / sheet.0;
    let (at, size) = if let Some(paper) = family.paper(ty) {
        (P2(0.0, 0.0), paper)
    } else {
        let values = family.values_in(ty, &Default::default(), crate::family::DEFAULT_WALL).ok()?;
        let [lo, hi] = annotation::bounds(m, family, &values).ok()??;
        (P2(30.0, 40.0), P2(hi.0 - lo.0, hi.1 - lo.1))
    };
    let across = size.0.max(size.1) / 0.84 * per_mm;
    if !across.is_finite() || across <= 0.0 {
        return None;
    }
    // Drawn larger, then each pixel takes the darkest of its samples: a thin line of a large sheet stays a line.
    let n = side * SAMPLES;
    let k = f64::from(n) / across;
    let (cx, cy) = ((at.0 + size.0 / 2.0) * per_mm, f64::from(d.view.height) - (at.1 + size.1 / 2.0) * per_mm);
    let half = f64::from(n) / 2.0;
    let fine = crate::render::raster(&d, n, n, k as f32, ((half - cx * k) as f32, (half - cy * k) as f32), None).ok()?;
    let mut dark = vec![0u8; (side * side) as usize];
    for (i, px) in fine.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i as u32 % n / SAMPLES, i as u32 / n / SAMPLES);
        if let (Some(d), [r, g, b, _]) = (dark.get_mut((y * side + x) as usize), px) {
            *d = (*d).max(255 - *r.min(g).min(b));
        }
    }
    if family.paper(ty).is_none() {
        // A symbol is its lines, in ink.
        let rgba = dark.iter().flat_map(|d| [255, 255, 255, *d]).collect();
        return Some(Picture { side, rgba, on: On::Ink });
    }
    // A sheet in its own proportion, with an edge round it, its hairlines made strong enough to see.
    let middle = f64::from(side) / 2.0;
    let (w, h) = (size.0 * per_mm * k / f64::from(SAMPLES) / 2.0, size.1 * per_mm * k / f64::from(SAMPLES) / 2.0);
    let rgba = dark
        .iter()
        .enumerate()
        .flat_map(|(i, d)| {
            let (x, y) = (f64::from(i as u32 % side) + 0.5 - middle, f64::from(i as u32 / side) + 0.5 - middle);
            let inside = (w - x.abs()).min(h - y.abs());
            let v = if inside < 1.0 { 130 } else { 255 - d.saturating_mul(3).min(200) };
            [v, v, v, if inside < 0.0 { 0 } else { 255 }]
        })
        .collect();
    Some(Picture { side, rgba, on: On::Paper })
}
