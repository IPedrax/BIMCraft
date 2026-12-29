//! Thai lettering: a vowel or a tone mark stands on the letter before it, a tone over an upper vowel stands higher than one
//! straight on its letter, and sara am lays its ring under the tone. Where each goes is the font's to say (its OpenType
//! `GSUB` and `GPOS` tables), read by `harfrust`; each character keeps a shape and a place of its own, so a caret, a
//! selection and a run's formatting count characters as they do in any other script.

use super::{Face, Glyph, Shape, Source, heavier, heights, rings, stand_ins, system};
use harfrust::font::Blob;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The most characters laid out at once: a longer stretch is cut, so what is kept of one stays small.
const LONGEST: usize = 256;

/// Sara am: a ring over the letter before it, and a stem after.
const SARA_AM: char = '\u{e33}';

/// Whether `c` is of the Thai script.
pub fn is_thai(c: char) -> bool {
    matches!(c, '\u{e01}'..='\u{e3a}' | '\u{e40}'..='\u{e5b}')
}

/// Whether `c` is a Thai vowel or mark drawn over or under the letter before it.
pub fn is_mark(c: char) -> bool {
    matches!(c, '\u{e31}' | '\u{e34}'..='\u{e3a}' | '\u{e47}'..='\u{e4e}')
}

/// Whether `c` is drawn on the letter before it, wholly or, as sara am's ring, in part: no line breaks before it.
pub fn joins(c: char) -> bool {
    is_mark(c) || c == SARA_AM
}

/// How each character of `run`, all of it Thai, is drawn in `face`, or in the first of the faces after it that has every
/// one of them; none where no face has.
pub fn shapes(face: &Face, run: &str) -> Option<Vec<Arc<Shape>>> {
    let mut out = Vec::new();
    let mut rest = run;
    while !rest.is_empty() {
        // Cut before a letter, never before its mark, unless marks alone go on for longer than that.
        let whole = |c: char| !joins(c);
        let end = rest.char_indices().enumerate().skip(LONGEST).find(|&(n, (_, c))| whole(c) || n >= 2 * LONGEST);
        let end = end.map_or(rest.len(), |(_, (i, _))| i);
        let (now, after) = rest.split_at(end);
        out.extend(kept(face, now)?.iter().cloned());
        rest = after;
    }
    Some(out)
}

type Shapes = Option<Arc<[Arc<Shape>]>>;

fn kept(face: &Face, run: &str) -> Shapes {
    type Kept = Mutex<HashMap<(Face, String), Shapes>>;
    static KEPT: OnceLock<Kept> = OnceLock::new();
    let kept = KEPT.get_or_init(Default::default);
    let key = (face.clone(), run.to_string());
    if let Some(s) = kept.lock().ok().and_then(|m| m.get(&key).cloned()) {
        return s;
    }
    let s: Shapes = std::iter::once(face.clone()).chain(stand_ins(face, system::THAI)).find_map(|f| set(&f, run)).map(Arc::from);
    if let Ok(mut m) = kept.lock() {
        if m.len() > 2_000 {
            m.clear();
        }
        m.insert(key, s.clone());
    }
    s
}

/// `run` set in `face`, if it has a letter for each of its characters. Neither IBM Plex font here has Thai, so only a
/// font's file can.
fn set(face: &Face, run: &str) -> Option<Vec<Arc<Shape>>> {
    let Source::File { path, index, .. } = &face.source else { return None };
    let (file, index) = (system::load(path)?, *index);
    let mut parsed = ttf_parser::Face::parse(file.as_slice(), index).ok()?;
    if !run.chars().all(|c| parsed.glyph_index(c).is_some_and(|g| g.0 != 0)) {
        return None;
    }
    let whole: Arc<dyn AsRef<[u8]> + Send + Sync> = file.clone();
    let mut font = harfrust::Font::new(Blob::from(whole), index)?;
    if let Some(w) = face.weight {
        parsed.set_variation(ttf_parser::Tag::from_bytes(b"wght"), f32::from(w));
        font = font.instance_builder().variations([(harfrust::Tag::new(b"wght"), f32::from(w))]).build();
    }
    let mut buffer = harfrust::Buffer::new();
    buffer.set_cluster_level(harfrust::ClusterLevel::Characters);
    buffer.set_flags(harfrust::BufferFlags::DO_NOT_INSERT_DOTTED_CIRCLE);
    buffer.push_str(run);
    buffer.guess_segment_properties();
    harfrust::shape(&harfrust::ShaperFont::new(&font), &mut buffer, harfrust::ShapeOptions::new()).ok()?;

    let (em, cap) = heights(&parsed);
    let starts: Vec<usize> = run.char_indices().map(|(i, _)| i).collect();
    // The glyphs each character is drawn with, where each stands from the run's left end, and the room it takes. Sara am is
    // two, its ring set before the tone and its stem after.
    let mut glyphs: Vec<Vec<(ttf_parser::GlyphId, f32, f32)>> = vec![Vec::new(); starts.len()];
    let mut advances = vec![0.0_f32; starts.len()];
    let mut pen = 0.0_f32;
    for (g, at) in buffer.glyph_infos().iter().zip(buffer.glyph_positions()) {
        let i = starts.partition_point(|&s| s <= g.cluster as usize).checked_sub(1)?;
        glyphs.get_mut(i)?.push((ttf_parser::GlyphId(u16::try_from(g.glyph_id).ok()?), pen + at.x_offset as f32, at.y_offset as f32));
        *advances.get_mut(i)? += at.x_advance as f32;
        pen += at.x_advance as f32;
    }
    let mut left = 0.0_f32;
    let mut out = Vec::with_capacity(starts.len());
    for (of, advance) in glyphs.iter().zip(&advances) {
        let mut fill = Vec::new();
        for &(id, x, y) in of {
            let (dx, dy) = ((x - left) / cap, y / cap);
            fill.extend(rings(&parsed, id, cap).into_iter().map(|r| r.into_iter().map(|(x, y)| (x + dx, y + dy)).collect::<Vec<_>>()));
        }
        let (strokes, stroke) = heavier(face, &fill);
        // One glyph where the font itself draws it is that glyph; one moved, or two, are only their outlines.
        let glyph = match of.as_slice() {
            &[(id, x, y)] if x == left && y == 0.0 => Some(Glyph { face: face.clone(), id: id.0, cap_to_em: em / cap }),
            _ => None,
        };
        let room = if *advance > 0.0 { advance / cap + stroke } else { 0.0 };
        out.push(Arc::new(Shape { glyph, fill, strokes, stroke, advance: room }));
        left += advance;
    }
    Some(out)
}

#[cfg(test)]
#[path = "thai_tests.rs"]
mod tests;
