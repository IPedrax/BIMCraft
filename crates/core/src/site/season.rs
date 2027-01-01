//! A view's season ([planting](../../../../docs/areas/planting.md#season)): the month its plants are drawn in. A plant whose
//! database entry (or whose type, where the entry gives none) says it blooms in that month has its canopy in its flowers'
//! colour: in 3D the canopy itself, in a plan a pale round under its symbol. The model never changes, only the view.

use std::collections::BTreeMap;

use crate::family::{Category, Family};
use crate::model::{Element, Id, Model};
use crate::render::Rgb;

/// The part of an element a plant's canopy is in the 3D scene: this for a placed plant, and this and its place in the mix for
/// one of a planting area's. The parts of stairs and railings, and the subcategories of families ([`crate::subcategory::tag`]),
/// are below it.
pub const CANOPY: u8 = 224;

/// The part a piece made of `material` is of a plant whose foliage is `foliage`, the `of`th of its mix: 0 where it is no canopy.
pub fn part(foliage: Option<&str>, material: &str, of: usize) -> u8 {
    if foliage.is_some_and(|f| f == material) { u8::try_from(of).map_or(0, |of| CANOPY.saturating_add(of)) } else { 0 }
}

/// `#rrggbb` as a colour.
pub fn rgb(text: &str) -> Option<Rgb> {
    let hex = text.trim().strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let at = |i: usize| hex.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok());
    Some(Rgb(at(0)?, at(2)?, at(4)?))
}

/// A canopy of colour `leaf` in bloom in `flower`: two parts flowers to one of leaves, as a tree in flower looks.
pub fn tint(Rgb(r, g, b): Rgb, flower: Rgb) -> Rgb {
    let mix = |leaf: u8, flower: u8| ((u16::from(leaf) + 2 * u16::from(flower)) / 3) as u8;
    Rgb(mix(r, flower.0), mix(g, flower.1), mix(b, flower.2))
}

/// A flower colour as a plan fills a canopy with it: half way to white, so the symbol's lines read over it.
pub fn pale(Rgb(r, g, b): Rgb) -> Rgb {
    let lift = |c: u8| c + (255 - c) / 2;
    Rgb(lift(r), lift(g), lift(b))
}

/// The colour type `ty` of planting family `f` flowers in in month `month`: none where it doesn't bloom then, or nothing says so.
pub fn flower(m: &Model, f: &Family, ty: &str, month: u8) -> Option<Rgb> {
    if f.category != Category::Planting {
        return None;
    }
    let of = f.plants.get(ty)?;
    let entry = of.plant.and_then(|g| m.plant(g)).map(|(e, _)| e);
    let months = entry.and_then(|e| e.bloom.as_ref()).or(of.own.bloom.as_ref())?;
    if months.contains(&month) { petals(m, f, ty) } else { None }
}

/// The colour of the flowers of type `ty` of planting family `f`, whenever it blooms: its plant's, else its own; none, not said.
pub(crate) fn petals(m: &Model, f: &Family, ty: &str) -> Option<Rgb> {
    let of = f.plants.get(ty)?;
    let entry = of.plant.and_then(|g| m.plant(g)).map(|(e, _)| e);
    entry.and_then(|e| e.flower_color.as_deref()).or(of.own.flower_color.as_deref()).and_then(rgb)
}

/// Every canopy in bloom in month `month`, by its element and its part.
/// ponytail: worked out at each look of a view with a season, a pass over every element; keep it with the model if that shows.
pub fn of(m: &Model, month: u8) -> BTreeMap<(Id, u8), Rgb> {
    let mut kinds: BTreeMap<(&str, &str), Rgb> = BTreeMap::new();
    for (name, f) in m.families.iter().filter(|(_, f)| f.category == Category::Planting) {
        for ty in f.types.keys() {
            if let Some(c) = flower(m, f, ty, month) {
                kinds.insert((name, ty), c);
            }
        }
    }
    let mut out = BTreeMap::new();
    if kinds.is_empty() {
        return out;
    }
    for (&id, e) in &m.elements {
        match e {
            Element::Component(c) => {
                if let Some(rgb) = kinds.get(&(c.family.as_str(), c.type_name.as_str())) {
                    out.insert((id, CANOPY), *rgb);
                }
            }
            Element::Hedge(h) => {
                if let Some(rgb) = kinds.get(&(h.family.as_str(), h.type_name.as_str())) {
                    out.insert((id, CANOPY), *rgb);
                }
            }
            Element::Creeper(x) => {
                if let Some(rgb) = x.kind(m).and_then(|t| kinds.get(&(t.family.as_str(), t.type_name.as_str()))) {
                    out.insert((id, CANOPY), *rgb);
                }
            }
            Element::PlantingArea(a) => {
                for (i, s) in a.mix.iter().enumerate() {
                    if let (Some(rgb), Ok(i)) = (kinds.get(&(s.family.as_str(), s.type_name.as_str())), u8::try_from(i)) {
                        out.insert((id, CANOPY.saturating_add(i)), *rgb);
                    }
                }
            }
            _ => {}
        }
    }
    out
}
