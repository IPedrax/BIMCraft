//! Check Spelling: the words typed in a project that no dictionary holds, and those near each. The dictionary is English: SCOWL's
//! word lists (`data/spelling/make.py` makes the file, `NOTICE` holds their licence), words of building written for BIMCraft, and
//! the project's own. It is unpacked the first time a word is looked up.

use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::io::Read;
use std::sync::OnceLock;

use super::find::{Query, read};
use crate::language::Language;
use crate::model::Model;
use crate::units::Units;

/// The words a project's own dictionary holds at most, and the letters of one.
pub const MAX_WORDS: usize = 5000;
pub const MAX_WORD: usize = 60;
/// Different misspelled words said at most, and suggestions for one.
const MAX_FOUND: usize = 1000;
const MAX_SUGGESTED: usize = 6;
/// What the dictionary may unpack to.
const MAX_BYTES: u64 = 8 << 20;
/// The words of one or two letters that are run together with the next.
const SHORT: [&str; 16] = ["a", "an", "as", "at", "be", "by", "if", "in", "is", "it", "no", "of", "on", "or", "to", "we"];
/// Capitals up to this long are an abbreviation's: GWB, TYP, HVAC.
const ABBREVIATION: usize = 4;

/// Whose spelling is right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum English {
    American,
    British,
    Both,
}

impl English {
    pub const ALL: [English; 3] = [English::American, English::British, English::Both];

    pub fn key(self) -> &'static str {
        match self {
            English::American => "american",
            English::British => "british",
            English::Both => "both",
        }
    }

    /// A project's: American where it measures in feet or inches. None where its language is another.
    pub fn of(m: &Model) -> Option<English> {
        (m.language == Language::English).then_some(match m.units {
            Units::Inches | Units::Feet | Units::FeetInches => English::American,
            Units::Millimetres | Units::Centimetres | Units::Metres => English::Both,
        })
    }

    /// Whether it spells so a word marked `by`.
    fn takes(self, by: u8) -> bool {
        match self {
            English::American => by != b'>',
            English::British => by != b'<',
            English::Both => true,
        }
    }
}

struct Word<'a> {
    word: &'a str,
    /// Who spells it so: `<` American, `>` British, `=` both.
    by: u8,
    /// How common it is: 0, the most, to 6.
    rank: u8,
}

/// The dictionary's words, in order.
fn words() -> &'static [Word<'static>] {
    static WORDS: OnceLock<Vec<Word<'static>>> = OnceLock::new();
    static TEXT: OnceLock<String> = OnceLock::new();
    WORDS.get_or_init(|| {
        let text = TEXT.get_or_init(|| {
            let packed: &[u8] = include_bytes!("../../data/spelling/english.txt.gz");
            let mut text = String::new();
            // It ships with the program and a test reads it: one that can't be read would hold no words.
            let _ = flate2::read::GzDecoder::new(packed).take(MAX_BYTES).read_to_string(&mut text);
            text
        });
        let english = text.lines().filter_map(|l| {
            let (word, how) = l.split_at_checked(l.len().checked_sub(2)?)?;
            Some(Word { word, by: *how.as_bytes().first()?, rank: how.as_bytes().get(1)?.saturating_sub(b'0') })
        });
        let building = include_str!("../../data/spelling/building.txt").lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
        let mut all: Vec<Word> = english.chain(building.map(|word| Word { word, by: b'=', rank: 2 })).collect();
        all.sort_by(|a, b| a.word.cmp(b.word));
        all
    })
}

fn holds(word: &str, english: English) -> bool {
    let all = words();
    let from = all.partition_point(|w| w.word.cmp(word) == Ordering::Less);
    all.get(from..).unwrap_or_default().iter().take_while(|w| w.word == word).any(|w| english.takes(w.by))
}

fn first_up(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Whether `word`, as it is written, is right.
pub fn right(m: &Model, word: &str, english: English) -> bool {
    let word = word.replace('’', "'");
    let known = |w: &str| {
        let low = w.to_lowercase();
        let up = first_up(&low);
        let caps = !w.chars().any(char::is_lowercase);
        // A name is written with a capital: Smith, and SMITH in capitals. Any word may be.
        holds(w, english)
            || (caps || w == low || w == up) && holds(&low, english)
            || caps && holds(&up, english)
            || m.spelling_words.iter().any(|x| x.to_lowercase() == low)
    };
    let owner = word.strip_suffix("'s").or_else(|| word.strip_suffix("'S")).or_else(|| word.strip_suffix('\''));
    known(&word) || owner.is_some_and(known)
}

/// The words of `text` to look up: no numbers or marks (2x4, A-101), web addresses, short capitals or names like BIMCraft.
fn read_words(text: &str, mut each: impl FnMut(&str)) {
    for chunk in text.split_whitespace() {
        if chunk.contains(['@', '\\', '{', '}']) || chunk.contains("://") || chunk.starts_with("www.") {
            continue;
        }
        for word in chunk.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '\'' | '’'))) {
            let word = word.trim_matches(['\'', '’']);
            let letters = word.chars().count();
            let ups = word.chars().filter(|c| c.is_uppercase()).count();
            let all_up = !word.chars().any(char::is_lowercase);
            let latin = word.chars().all(|c| matches!(c, '\'' | '’') || c.is_alphabetic() && c < '\u{250}');
            let named = !all_up && word.chars().skip(1).any(char::is_uppercase);
            if letters > 1 && letters <= MAX_WORD && latin && !named && !(all_up && ups <= ABBREVIATION) {
                each(word);
            }
        }
    }
}

/// The words `q` looks at (whatever its `find`) that are not right, each as it is written and how many times, as they come.
pub fn misspelled(m: &Model, q: &Query, english: English) -> Vec<(String, usize)> {
    let mut seen: std::collections::HashMap<String, Option<usize>> = std::collections::HashMap::new();
    let mut out: Vec<(String, usize)> = Vec::new();
    read(m, q, |text| {
        read_words(text, |word| {
            if let Some(at) = seen.get(word) {
                if let Some((_, n)) = at.and_then(|i| out.get_mut(i)) {
                    *n += 1;
                }
                return;
            }
            let wrong = out.len() < MAX_FOUND && !right(m, word, english);
            seen.insert(word.to_string(), wrong.then_some(out.len()));
            if wrong {
                out.push((word.to_string(), 1));
            }
        });
    });
    out
}

/// How many letters put in, taken out, changed or swapped with the next make `a` into `b`; None past `most`.
fn apart(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let (mut before, mut last): (Vec<usize>, Vec<usize>) = (Vec::new(), (0..=b.len()).collect());
    for (i, x) in a.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let at = |r: &[usize], k: usize| r.get(k).copied().unwrap_or(usize::MAX / 2);
            let mut d = (at(&last, j) + usize::from(x != y)).min(at(&last, j + 1) + 1).min(at(&row, j) + 1);
            if i > 0 && j > 0 && a.get(i - 1) == Some(y) && b.get(j - 1) == Some(x) {
                d = d.min(at(&before, j - 1) + 1);
            }
            row.push(d);
        }
        if row.iter().min().is_none_or(|d| *d > most) {
            return None;
        }
        before = std::mem::replace(&mut last, row);
    }
    last.last().copied().filter(|d| *d <= most)
}

/// The words nearest `word`, the likeliest first, in its case.
pub fn suggest(word: &str, english: English) -> Vec<String> {
    let low: Vec<char> = word.replace('’', "'").to_lowercase().chars().collect();
    if low.is_empty() || low.len() > MAX_WORD {
        return Vec::new();
    }
    let most = if low.len() < 4 { 1 } else { 2 };
    let mut near: Vec<(usize, String)> = Vec::new();
    for w in words().iter().filter(|w| english.takes(w.by)) {
        // A word's bytes are at least its letters, and at most twice as many in Latin.
        if w.word.len() + most < low.len() || w.word.len() > 2 * (low.len() + most) {
            continue;
        }
        let its: Vec<char> = w.word.chars().flat_map(char::to_lowercase).collect();
        if let Some(d) = apart(&low, &its, most) {
            let first = if its.first() == low.first() { 0 } else { 8 };
            // The likeliest slips of all: the same letters in another order, and other vowels between the same consonants.
            let bare = |w: &[char]| w.iter().copied().filter(|c| !"aeiouy".contains(*c)).collect::<Vec<char>>();
            let vowels = bare(&low) == bare(&its);
            let (mut a, mut b) = (low.clone(), its);
            a.sort_unstable();
            b.sort_unstable();
            // The word itself, but for its capital: a day or a name.
            let likely = if d == 0 {
                8
            } else if a == b || vowels {
                12
            } else {
                16
            };
            near.push((d * 10 + usize::from(w.rank) + first + likely, w.word.to_string()));
        }
    }
    // Two words run together.
    let common = |w: &[char]| {
        let w: String = w.iter().collect();
        words()
            .binary_search_by(|x| x.word.cmp(&w))
            .ok()
            .and_then(|i| words().get(i))
            .is_some_and(|x| x.rank < 2 && (w.len() > 2 || SHORT.contains(&w.as_str())))
    };
    for i in 1..low.len() {
        if let Some((a, b)) = low.split_at_checked(i)
            && common(a)
            && common(b)
        {
            near.push((17, a.iter().chain(&[' ']).chain(b).collect()));
        }
    }
    near.sort();
    let caps = word.chars().count() > 1 && !word.chars().any(char::is_lowercase);
    let up = word.chars().next().is_some_and(char::is_uppercase);
    let mut out: Vec<String> = Vec::new();
    for (_, w) in near {
        let w = if caps {
            w.to_uppercase()
        } else if up {
            first_up(&w)
        } else {
            w
        };
        if !out.contains(&w) && w != word {
            out.push(w);
        }
        if out.len() == MAX_SUGGESTED {
            break;
        }
    }
    out
}

/// Whether a project may hold `words` as its own.
pub fn check_words(words: &BTreeSet<String>) -> Result<(), String> {
    if words.len() > MAX_WORDS {
        return Err(format!("the project's dictionary holds at most {MAX_WORDS} words"));
    }
    match words.iter().find(|w| w.is_empty() || w.chars().count() > MAX_WORD || !w.chars().all(|c| c.is_alphabetic() || c == '\'')) {
        Some(w) => Err(format!("`{w}` is no word for the project's dictionary: letters alone, at most {MAX_WORD}")),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dictionary_unpacks_in_order_and_knows_each_english() {
        assert!(words().len() > 90_000);
        assert!(words().windows(2).all(|w| w[0].word <= w[1].word));
        let m = Model::new("Words");
        for w in ["color", "Color", "COLOR", "don't", "don’t", "architect's", "Smith", "SMITH", "muntin", "Soffits", "façade", "facade"]
        {
            assert!(right(&m, w, English::American), "{w}");
        }
        for w in ["colour", "teh", "smith's'x", "recieve", "RECIEVE", "cOlor"] {
            assert!(!right(&m, w, English::American), "{w}");
        }
        assert!(right(&m, "colour", English::British) && !right(&m, "color", English::British) && right(&m, "color", English::Both));
    }

    #[test]
    fn the_likeliest_word_is_suggested_first_in_the_case_of_the_one_typed() {
        for (typed, meant) in [
            ("recieve", "receive"),
            ("Teh", "The"),
            ("CONTRACTER", "CONTRACTOR"),
            ("verfy", "verify"),
            ("dimentions", "dimensions"),
            ("alot", "a lot"),
            ("wainscotting", "wainscoting"),
            ("seperate", "separate"),
            ("monday", "Monday"),
            ("inthe", "in the"),
            ("metre", "meter"),
            ("centre", "center"),
        ] {
            let near = suggest(typed, English::American);
            assert_eq!(near.first().map(String::as_str), Some(meant), "{typed}: {near:?}");
        }
        // Of a word that is right, others near it.
        assert!(!suggest("wall", English::American).is_empty());
        assert!(suggest("xqzvbkjw", English::Both).is_empty() && suggest(&"a".repeat(500), English::Both).is_empty());
    }

    #[test]
    fn numbers_marks_addresses_and_abbreviations_are_no_words() {
        let mut got = Vec::new();
        read_words("GWB TYP. 2x4 A-101 @ 16\" o.c. (see www.exampel.com/abot) me@exampel.com BIMCraft {Naem} 'half-roudn' VERFY", |w| {
            got.push(w.to_string())
        });
        assert_eq!(got, ["see", "half", "roudn", "VERFY"]);
    }
}
