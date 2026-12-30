//! What a formula being typed may go on with, as Family Types offers it under the cell: the family's other parameters, then the
//! functions a formula calls. Text in, text out: nothing here reads or changes a family, so any front end may ask.
use super::{Category, Kind, nameable, names};
use std::collections::BTreeSet;
use std::ops::Range;

/// The functions a formula calls, each with what goes between its parentheses, as a list shows them. `FUNCTIONS` says the same
/// names in a refusal, and `every_function_offered_reads` holds the two together.
pub const SIGNATURES: [(&str, &str); 21] = [
    ("if", "condition, then, else"),
    ("and", "a, b"),
    ("or", "a, b"),
    ("not", "a"),
    ("min", "a, b"),
    ("max", "a, b"),
    ("abs", "x"),
    ("sqrt", "x"),
    ("round", "x"),
    ("roundup", "x"),
    ("rounddown", "x"),
    ("sin", "angle"),
    ("cos", "angle"),
    ("tan", "angle"),
    ("asin", "x"),
    ("acos", "x"),
    ("atan", "x"),
    ("exp", "x"),
    ("ln", "x"),
    ("log", "x"),
    ("pi", ""),
];

/// A parameter as the list needs it: its formula is as typed, and may not read yet.
#[derive(Clone, Copy, Debug)]
pub struct Known<'a> {
    pub name: &'a str,
    pub formula: &'a str,
    pub kind: Kind,
    /// A family type's category.
    pub of: Option<Category>,
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// The parameter's or the function's name.
    pub name: String,
    /// What goes between a function's parentheses, to show; none for a parameter.
    pub takes: Option<&'static str>,
    /// What takes the word's place.
    pub text: String,
    /// Where the caret goes, in characters from the start of `text`: between a function's parentheses.
    pub caret: usize,
}

/// The list for a word: the characters of the formula it takes the place of, and its lines, best first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestions {
    pub word: Range<usize>,
    /// The word is a name already, a parameter's or that of a function called: the list only says what else begins as it does, and
    /// no line is to be taken unless it was stepped to.
    pub whole: bool,
    pub list: Vec<Suggestion>,
}

impl Suggestions {
    /// `formula` with line `i` in the word's place, and where the caret goes, in characters.
    pub fn take(&self, formula: &str, i: usize) -> Option<(String, usize)> {
        let s = self.list.get(i)?;
        let before = formula.chars().take(self.word.start);
        let after = formula.chars().skip(self.word.end);
        Some((before.chain(s.text.chars()).chain(after).collect(), self.word.start + s.caret))
    }
}

/// The word of `formula` the caret (in characters) is in or at the end of, and what was typed of it before the caret. A name may
/// hold spaces, so it goes back to the operator before it; a number, with or without its unit, is no word.
fn word(chars: &[char], caret: usize) -> Option<(Range<usize>, String)> {
    let named = |c: &char| c.is_alphanumeric() || matches!(c, '_' | ' ');
    let caret = caret.min(chars.len());
    let mut start = caret;
    while start > 0 && chars.get(start - 1).is_some_and(named) {
        start -= 1;
    }
    while start < caret && chars.get(start) == Some(&' ') {
        start += 1;
    }
    // `1.5e3`'s letters are the number's, as `2 mm`'s are.
    let first = chars.get(start).filter(|_| start < caret)?;
    if first.is_ascii_digit() || (start > 0 && chars.get(start - 1) == Some(&'.')) {
        return None;
    }
    let mut end = caret;
    while chars.get(end).is_some_and(|c| c.is_alphanumeric() || *c == '_') {
        end += 1;
    }
    Some((start..end, chars.get(start..caret)?.iter().collect()))
}

/// How well `name` answers `typed` (both in lower case), least best: it begins with it, one of its words does, it holds it.
fn rank(name: &str, typed: &str) -> Option<u8> {
    if name.starts_with(typed) {
        Some(0)
    } else if name.match_indices(typed).any(|(i, _)| name[..i].ends_with([' ', '_'])) {
        Some(1)
    } else {
        name.contains(typed).then_some(2)
    }
}

/// The parameters whose formulas come, through others' or not, to read `own`: named in `own`'s they would come back to it. A
/// formula that doesn't read names none.
fn readers<'a>(own: &'a str, known: &[Known<'a>]) -> BTreeSet<&'a str> {
    let read: Vec<(&str, Vec<String>)> =
        known.iter().filter(|p| !p.formula.trim().is_empty()).map(|p| (p.name, names(p.formula).unwrap_or_default())).collect();
    let mut out = BTreeSet::from([own]);
    loop {
        let more: Vec<&str> =
            read.iter().filter(|(n, r)| !out.contains(n) && r.iter().any(|x| out.contains(x.as_str()))).map(|(n, _)| *n).collect();
        if more.is_empty() {
            return out;
        }
        out.extend(more);
    }
}

/// What parameter `own`'s `formula` may go on with at `caret` (in characters): the parameters of `known` whose names hold what is
/// typed of the word there, whatever its case, then the functions that begin with it. Left out: `own`, what would come back to
/// it, what no formula can name, and words, which a number's formula can't read (a family type's reads those of its category). None
/// where no word is being typed, and where the one there is whole and nothing else goes on from it.
pub fn suggest(formula: &str, caret: usize, own: &str, known: &[Known]) -> Option<Suggestions> {
    let chars: Vec<char> = formula.chars().collect();
    let (word, typed) = word(&chars, caret)?;
    let typed = typed.to_lowercase();
    let me = known.iter().find(|p| p.name == own);
    let round = readers(own, known);
    let reads = |p: &Known| !p.kind.text() || p.kind == Kind::FamilyType && me.is_some_and(|m| m.kind == Kind::FamilyType && m.of == p.of);
    let mut found: Vec<(u8, String, &str)> = known
        .iter()
        .filter(|p| nameable(p.name) && reads(p) && !round.contains(p.name))
        .filter_map(|p| {
            let lower = p.name.to_lowercase();
            rank(&lower, &typed).map(|r| (r, lower, p.name))
        })
        .collect();
    found.sort();
    let whole: String = chars.get(word.clone())?.iter().collect();
    // The spaces after a name are typed on the way to what follows it.
    let whole = whole.trim_end();
    let mut list: Vec<Suggestion> = found
        .into_iter()
        .filter(|(_, _, n)| *n != whole)
        .map(|(_, _, n)| Suggestion { name: n.into(), takes: None, text: n.into(), caret: n.chars().count() })
        .collect();
    let called = chars.iter().skip(word.end).find(|c| **c != ' ') == Some(&'(');
    for (name, takes) in SIGNATURES {
        if !name.starts_with(&typed) || called && name == whole.to_lowercase() {
            continue;
        }
        let n = name.chars().count();
        // Its parentheses come with it, the caret between them; past them where it takes nothing, or has them already.
        let (text, caret) = match (called, takes.is_empty()) {
            (true, _) => (name.to_string(), n),
            (_, true) => (format!("{name}()"), n + 2),
            _ => (format!("{name}()"), n + 1),
        };
        list.push(Suggestion { name: name.into(), takes: Some(takes), text, caret });
    }
    let whole = known.iter().any(|p| p.name == whole) || called && SIGNATURES.iter().any(|(n, _)| *n == whole);
    (!list.is_empty()).then_some(Suggestions { word, whole, list })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p<'a>(name: &'a str, formula: &'a str) -> Known<'a> {
        Known { name, formula, kind: Kind::Length, of: None }
    }

    fn at_end(formula: &str, own: &str, known: &[Known]) -> Vec<String> {
        let s = suggest(formula, formula.chars().count(), own, known);
        s.map(|s| s.list.into_iter().map(|x| x.name).collect()).unwrap_or_default()
    }

    #[test]
    fn parameters_come_first_best_first_then_functions() {
        let known = [p("Height", ""), p("Inner Mast", ""), p("Mast", ""), p("Mullion", ""), p("Sum", "")];
        assert_eq!(at_end("Height + m", "Height", &known), ["Mast", "Mullion", "Inner Mast", "Sum", "min", "max"]);
        assert_eq!(at_end("RO", "Height", &known), ["round", "roundup", "rounddown"], "a function by its beginning, whatever the case");
        assert!(at_end("zz", "Height", &known).is_empty());
    }

    #[test]
    fn a_name_with_spaces_is_one_word_and_a_number_is_none() {
        let known = [p("Leg Height", ""), p("Width", "")];
        let s = suggest("Width - Leg He", 14, "Top", &known).unwrap();
        assert_eq!((s.word.clone(), s.take("Width - Leg He", 0)), (8..14, Some(("Width - Leg Height".into(), 18))));
        for (formula, caret) in [("", 0), ("Width + ", 8), ("2 m", 3), ("1.5e", 4), (".5e", 3), ("Width", 5)] {
            assert_eq!(suggest(formula, caret, "Top", &known), None, "`{formula}`");
        }
    }

    #[test]
    fn a_word_is_replaced_whole_and_a_function_leaves_the_caret_in_its_parentheses() {
        let known = [p("Width", "")];
        let s = suggest("2 * Wixx / 3", 6, "Top", &known).unwrap();
        assert_eq!(s.take("2 * Wixx / 3", 0), Some(("2 * Width / 3".into(), 9)));
        let s = suggest("sq", 2, "Top", &known).unwrap();
        assert_eq!(s.take("sq", 0), Some(("sqrt()".into(), 5)));
        let s = suggest("p", 1, "Top", &known).unwrap();
        assert_eq!(s.take("p", 0), Some(("pi()".into(), 4)), "it takes nothing: past them");
        let s = suggest("sq(Width)", 2, "Top", &known).unwrap();
        assert_eq!(s.take("sq(Width)", 0), Some(("sqrt(Width)".into(), 4)), "it has its parentheses");
        assert_eq!(suggest("sqrt(Width)", 4, "Top", &known), None, "it is whole");
        // Characters, not bytes; a caret past the end is at the end.
        let known = [p("Größe", "")];
        assert_eq!(suggest("2 * grö", 99, "Top", &known).unwrap().take("2 * grö", 0), Some(("2 * Größe".into(), 9)));
    }

    #[test]
    fn a_word_that_is_a_name_already_is_whole_and_says_so() {
        let known = [p("W", ""), p("Width", ""), p("a", ""), p("Top", ""), p("Top Step", "")];
        let whole = |formula: &str, caret| suggest(formula, caret, "Depth", &known).map(|s| (s.whole, s.list[0].name.clone()));
        assert_eq!(whole("2 * W", 5), Some((true, "Width".into())));
        assert_eq!(whole("2 * a", 5), Some((true, "and".into())));
        assert_eq!(whole("Top ", 4), Some((true, "Top Step".into())), "a space after it");
        assert_eq!(whole("2 * w", 5), Some((false, "W".into())), "a name's case is its own");
        assert_eq!(whole("2 * Wi", 6), Some((false, "Width".into())));
        assert_eq!(whole("round(W)", 5), Some((true, "roundup".into())), "a function called");
        assert_eq!(whole("round", 5), Some((false, "round".into())), "one that lacks its parentheses");
    }

    #[test]
    fn what_would_come_back_to_it_and_what_no_formula_reads_are_left_out() {
        let known = [
            p("Wa", ""),
            p("Wb", "Wa * 2"),
            p("Wc", "if(Wb > 3, 1, 2)"),
            p("Wd", "Wb +"),
            p("W-e", ""),
            Known { kind: Kind::Text, ..p("Wf", "") },
            p("Wg", ""),
        ];
        assert_eq!(at_end("w", "Wa", &known), ["Wd", "Wg"], "Wb and Wc read Wa; what doesn't read names none");
        assert_eq!(at_end("w", "Wg", &known), ["Wa", "Wb", "Wc", "Wd"]);
    }

    #[test]
    fn a_family_types_formula_is_offered_those_of_its_category() {
        let ty = |name, of| Known { name, formula: "", kind: Kind::FamilyType, of: Some(of) };
        let known = [ty("Handle", Category::Door), ty("Handle 2", Category::Door), ty("Handle 3", Category::Window)];
        assert_eq!(at_end("han", "Handle", &known), ["Handle 2"]);
        assert!(at_end("han", "Width", &known).is_empty());
    }

    #[test]
    fn every_function_offered_reads() {
        for (name, takes) in SIGNATURES {
            let args = vec!["1"; takes.split(',').filter(|a| !a.is_empty()).count()].join(", ");
            assert_eq!(names(&format!("{name}({args})")), Ok(Vec::new()), "{name}");
            assert!(super::super::FUNCTIONS.contains(name));
        }
        let said = super::super::FUNCTIONS.replace(" and pi()", ", pi");
        assert_eq!(said.split(", ").collect::<Vec<_>>(), SIGNATURES.map(|(n, _)| n));
    }

    #[test]
    fn nothing_typed_panics() {
        let known = [p("Wa", "(((("), p("", ""), p("é", "é")];
        for formula in ["", " ", "((((", "é é", "a.b.c", "_", "1e", "🦀 w", "\u{0}w", "if(if(if("] {
            for caret in 0..12 {
                if let Some(s) = suggest(formula, caret, "é", &known) {
                    (0..s.list.len()).for_each(|i| assert!(s.take(formula, i).is_some()));
                }
            }
        }
    }
}
