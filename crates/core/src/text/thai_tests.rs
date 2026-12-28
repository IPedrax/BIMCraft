//! Thai lettering in IBM Plex Sans Thai (OFL, `test-fonts/OFL.txt`), read from its file so that no system font counts.

use super::super::{Block, Face, Shape, Source, Style, TextType, block_in, layout_in, pick, resolve, shapes, system};
use std::path::Path;
use std::sync::Arc;

fn plex_thai() -> Face {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/text/test-fonts/IBMPlexSansThai-Regular.ttf");
    assert!(path.is_file(), "{path:?}");
    let source = Source::File { path: Arc::from(path), index: 0, family: Arc::from("IBM Plex Sans Thai") };
    Face { source, weight: None, heavy: false, slant: false }
}

/// How low and high each ring over the letters of `word` reaches, the highest last: its upper vowel's and its tone's. A
/// font may draw the two as one glyph, so which character holds a ring isn't asked.
fn above(face: &Face, word: &str) -> Vec<(f32, f32)> {
    let shapes = shapes(face, word);
    assert_eq!(shapes.len(), word.chars().count(), "{word}: one shape a character");
    let reach = |r: &Vec<(f32, f32)>| r.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
    let mut out: Vec<_> = shapes.iter().flat_map(|s| s.fill.iter().map(reach)).filter(|r| r.0 > 0.7).collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

/// How far a tone of a system's font may reach into the vowel under it, in capitals' heights: Tahoma's own drawing lets the tail of
/// one touch the vowel's loop (0.015).
const TOUCH: f32 = 0.05;

/// The tone over `word`'s upper vowel stands clear of it, or reaches into it by no more than `touch`.
fn is_clear(face: &Face, word: &str, touch: f32) {
    let rings = above(face, word);
    let tone = rings.last().unwrap_or_else(|| panic!("{word}: nothing over its letters"));
    // Not the tone's own loop, which lies in it.
    let under: Vec<_> = rings.iter().filter(|r| r.0 < tone.0).collect();
    assert!(!under.is_empty() && under.iter().all(|r| r.1 < tone.0 + touch), "{word} in {face:?}: the tone {tone:?} runs into {under:?}");
}

// A letter, a vowel over it and a tone over that ("floor" and "storey" among them), then sara am, its ring under the tone.
const TONED: [&str; 7] = ["ที่", "พื้น", "ชั้น", "นิ้ว", "กี่", "น้ำ", "ซ้ำ"];

#[test]
fn a_tone_stands_clear_over_an_upper_vowel_and_lower_with_none() {
    for word in TONED {
        is_clear(&plex_thai(), word, 0.0);
    }
    let s = shapes(&plex_thai(), "พื้น");
    assert!(s[0].advance > 0.0 && s[1].advance == 0.0 && s[2].advance == 0.0, "marks take no room");
    let (low, high) = (above(&plex_thai(), "ท่"), above(&plex_thai(), "ที่"));
    assert!(low[0].0 < high[high.len() - 1].0, "a tone straight on its letter is lower: {low:?}, {high:?}");
}

#[test]
fn the_systems_own_thai_fonts_keep_a_tone_clear_too() {
    // Whichever of them this system has: they place their marks each in its own way.
    let faces = system::THAI.iter().filter_map(|f| pick(system::index().family(f)?, false, false));
    for (face, word) in faces.flat_map(|f| TONED.map(|w| (f.clone(), w))) {
        is_clear(&face, word, TOUCH);
    }
}

#[test]
fn thai_beside_other_letters_keeps_every_characters_place() {
    let t = TextType { font: "Thai".into(), size: 2.5, ..TextType::default() };
    let text = "WC2 ห้องน้ำ 2\nชั้น";
    let l = layout_in(&t, text, &[], &|_, _, _| plex_thai());
    let placed: Vec<_> = l.lines.iter().flat_map(|l| &l.chars).collect();
    let expected: Vec<_> = text.char_indices().enumerate().filter(|(_, (_, c))| *c != '\n').collect();
    assert_eq!(placed.len(), expected.len());
    for (p, (index, (byte, c))) in placed.iter().zip(expected) {
        assert_eq!((p.index, p.ch, p.text_range.clone()), (index, c, byte..byte + c.len_utf8()));
    }
    assert!(l.lines.iter().all(|l| l.chars.windows(2).all(|w| w[0].x <= w[1].x)), "the caret never goes back");
    // A bold stretch that ends inside a word is a face of its own, and keeps its characters.
    let bold = Style { bold: true, ..Style::default() };
    let heavy = |_: &str, b: bool, _: bool| Face { heavy: b, ..plex_thai() };
    let l = layout_in(&t, "ชั้น", &[bold, bold, bold, Style::default()], &heavy);
    let c = &l.lines[0].chars;
    assert_eq!(c.len(), 4);
    assert!(!c[0].shape.strokes.is_empty() && c[3].shape.strokes.is_empty());
    assert_eq!(c[2].advance, 0.0, "a mark made bold still takes no room");
}

#[test]
fn letter_spacing_goes_between_letters_and_not_before_a_mark() {
    let width = |letter_spacing: f64| {
        let t = TextType { font: "Thai".into(), size: 2.0, letter_spacing, ..TextType::default() };
        layout_in(&t, "ชั้น", &[], &|_, _, _| plex_thai()).width
    };
    assert!((width(1.0) - width(0.0) - 1.0).abs() < 1e-6, "one space between two letters");
}

/// A note set in a width narrower than its words: a line breaks between letters, never before a mark or sara am, and a caret at a
/// broken line's end stays off a letter's marks.
#[test]
fn a_line_is_never_broken_between_a_letter_and_what_stands_on_it() {
    let t = TextType { letter_spacing: 0.4, ..TextType::default() };
    let text = "ชั้นน้ำชั้นน้ำชั้น";
    for tenths in 1..200 {
        let width = f64::from(tenths) / 10.0;
        let l = block_in(&t, text, &[], &Block { width: Some(width), ..Block::default() }, &|_, _, _| plex_thai());
        for line in &l.lines {
            assert!(
                line.chars.first().is_some_and(|c| !super::joins(c.ch)),
                "{width}: a line starts with {:?}",
                line.chars.first().map(|c| c.ch)
            );
            assert!(line.chars.iter().find(|c| c.index == line.last()).is_none_or(|c| !super::is_mark(c.ch)), "{width}: the caret");
        }
        let shown: String = l.lines.iter().flat_map(|l| l.chars.iter().map(|c| c.ch)).collect();
        assert_eq!(shown, text, "{width}: every character once");
    }
}

#[test]
fn a_click_on_a_letter_never_puts_the_caret_between_it_and_its_marks() {
    let t = TextType { font: "Thai".into(), size: 2.5, ..TextType::default() };
    let l = layout_in(&t, "ชั้น", &[], &|_, _, _| plex_thai());
    let end = l.lines[0].chars[0].advance;
    assert_eq!([0.1, 0.4, 0.6, 0.9].map(|part| l.index_at((end * part, 0.0))), [0, 0, 3, 3]);
}

#[test]
fn hostile_marks_are_drawn_whatever_is_under_them() {
    let stacked = "ก้้้้".to_string();
    for text in ["\u{e49}", "\u{e33}", stacked.as_str(), "a\u{e49}b", "เ", "\u{e5b}\u{e5c}\u{e7f}", ""] {
        let s = shapes(&plex_thai(), text);
        assert_eq!(s.len(), text.chars().count(), "{text:?}");
        let finite = |s: &Shape| s.advance.is_finite() && s.fill.iter().flatten().all(|p| p.0.is_finite() && p.1.is_finite());
        assert!(s.iter().all(|s| finite(s)), "{text:?}");
    }
    assert_eq!(shapes(&plex_thai(), &"ที่".repeat(4000)).len(), 12_000);
}

#[test]
fn arial_letters_thai_from_a_font_of_the_systems_that_has_it() {
    // Arial has no Thai: nothing to see on a system with no Thai font.
    let arial = resolve("Arial", false, false);
    if !system::THAI.iter().any(|f| system::index().family(f).is_some()) {
        return;
    }
    let s = shapes(&arial, "ชั้น");
    let unknown = shapes(&arial, "\u{10fffd}");
    assert!(s.iter().all(|s| **s != *unknown[0]), "Thai is drawn as question marks");
    is_clear(&arial, "ชั้น", TOUCH);
}
