//! A note's paragraphs, each a line of its text up to a line break: the lists they are numbered or marked in, how deep
//! they stand, their hanging indents, and the numbers they come to. The numbers are worked out from the text each time
//! it is laid out, never stored, so a paragraph taken out or put in renumbers the rest.

use serde::{Deserialize, Serialize};

/// How deep a paragraph may stand: 0, at the note's left, to this.
pub const MAX_LEVEL: u8 = 8;
/// The columns a note may be laid out in.
pub const MAX_COLUMNS: u32 = 12;
/// How wide a note's columns may be, and how high, mm on paper.
pub const COLUMN_RANGE: std::ops::RangeInclusive<f64> = 1.0..=5000.0;
/// How far apart a note's columns stand unless told, mm on paper.
pub const COLUMN_GAP: f64 = 6.0;
/// What a note's lines may be apart, times the usual [`super::LINE_PITCH`].
pub const LINE_SPACING_RANGE: std::ops::RangeInclusive<f64> = 0.5..=5.0;
/// The room there may be after a paragraph, mm on paper.
pub const PARAGRAPH_SPACING_RANGE: std::ops::RangeInclusive<f64> = 0.0..=100.0;
/// The greatest hanging indent, mm on paper.
pub const MAX_HANGING: f64 = 500.0;
/// The greatest number a list may start at.
pub const MAX_START: u32 = 9999;

/// What a list puts before each of its paragraphs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum List {
    /// A round bullet.
    Bullet,
    /// 1. 2. 3.
    Number,
    /// A. B. C.
    Letter,
    /// a. b. c.
    LowerLetter,
    /// I. II. III.
    Roman,
    /// i. ii. iii.
    LowerRoman,
}

impl List {
    /// Every kind, as a front end lists them.
    pub const ALL: [List; 6] = [List::Bullet, List::Number, List::Letter, List::LowerLetter, List::Roman, List::LowerRoman];

    /// What stands before its `n`-th paragraph.
    pub fn mark(self, n: u32) -> String {
        match self {
            List::Bullet => "•".into(),
            List::Number => format!("{n}."),
            List::Letter => format!("{}.", letters(n)),
            List::LowerLetter => format!("{}.", letters(n).to_lowercase()),
            List::Roman => format!("{}.", roman(n)),
            List::LowerRoman => format!("{}.", roman(n).to_lowercase()),
        }
    }
}

/// `n` in letters, as a spreadsheet's columns: A to Z, then AA.
fn letters(mut n: u32) -> String {
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(char::from(b'A' + (n % 26) as u8));
        n /= 26;
    }
    out.iter().rev().collect()
}

/// `n` in Roman numerals, or in digits where they have none for it.
fn roman(mut n: u32) -> String {
    if !(1..=3999).contains(&n) {
        return n.to_string();
    }
    let mut out = String::new();
    for (value, word) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= value {
            out.push_str(word);
            n -= value;
        }
    }
    out
}

/// The number `s` is, in Roman capitals as [`List::mark`] writes them.
pub fn of_roman(s: &str) -> Option<u32> {
    let value = |c| {
        Some(match c {
            'I' => 1,
            'V' => 5,
            'X' => 10,
            'L' => 50,
            'C' => 100,
            'D' => 500,
            'M' => 1000,
            _ => return None,
        })
    };
    if s.len() > 15 {
        return None;
    }
    let of: Vec<i64> = s.chars().map(value).collect::<Option<_>>()?;
    let n: i64 = of.iter().enumerate().map(|(i, v)| if of.get(i + 1).is_some_and(|n| n > v) { -v } else { *v }).sum();
    u32::try_from(n).ok().filter(|n| *n > 0 && roman(*n) == s)
}

/// `formats` of `text` given the `start`s that make its numbers `want`, where it says one.
pub fn number_as(text: &str, formats: &mut [ParagraphFormat], want: &[Option<u32>]) {
    // Each item is numbered by those before it alone, so one pass from the first sets them all.
    let mut count = Counter::default();
    for (i, line) in text.split('\n').enumerate() {
        let Some(f) = formats.get_mut(i) else { break };
        let was = count;
        let n = count.next(line, *f);
        let start = want.get(i).copied().flatten().filter(|s| n.is_some() && n != Some(*s) && (1..=MAX_START).contains(s));
        if start.is_some() && f.list != Some(List::Bullet) {
            (f.start, f.resume) = (start, false);
            count = was;
            count.next(line, *f);
        }
    }
}

/// How one paragraph is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParagraphFormat {
    pub list: Option<List>,
    /// How deep it stands, 0 to [`MAX_LEVEL`]: one deeper starts where the text of the one above it does.
    pub level: u8,
    /// The number it takes, its list counting on from there.
    pub start: Option<u32>,
    /// It counts on from the last list of its level, though other paragraphs came between.
    pub resume: bool,
    /// How much further in than its first line its other lines start (in a list, how far its text is from its number), mm
    /// on paper; unless told, a list's by its widest number and none in other paragraphs.
    pub hanging: Option<f64>,
}

impl ParagraphFormat {
    /// The format the paragraph after this one takes when it is broken off it: the same, its number the next.
    pub fn next(self) -> ParagraphFormat {
        ParagraphFormat { start: None, resume: false, ..self }
    }
}

/// Paragraphs `from` up to `to` of a note (counted from 0), set alike.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paragraphs {
    pub from: usize,
    pub to: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list: Option<List>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub level: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resume: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hanging: Option<f64>,
}

fn is_zero(x: &u8) -> bool {
    *x == 0
}

impl Paragraphs {
    pub fn format(&self) -> ParagraphFormat {
        ParagraphFormat { list: self.list, level: self.level, start: self.start, resume: self.resume, hanging: self.hanging }
    }
}

/// How many paragraphs `text` has: its line breaks, and one.
pub fn count(text: &str) -> usize {
    text.matches('\n').count() + 1
}

/// An error saying what to fix, unless `set` is in order, each of some of a note's `count` paragraphs, none overlapping.
pub fn check(who: &str, set: &[Paragraphs], count: usize) -> Result<(), String> {
    let mut end = 0;
    for (i, p) in set.iter().enumerate() {
        let who = format!("{who}: `paragraphs[{i}]`");
        if p.from >= p.to || p.to > count {
            return Err(format!("{who} is {} to {}; give some of the text's {count}, counted from 0", p.from, p.to));
        }
        if p.from < end {
            return Err(format!("{who} starts at {}, inside those before it; give them in order, apart", p.from));
        }
        if p.format() == ParagraphFormat::default() {
            return Err(format!("{who} sets nothing; give `list`, `level` or `hanging`"));
        }
        if p.level > MAX_LEVEL {
            return Err(format!("{who} is at level {}; a level is 0 to {MAX_LEVEL}", p.level));
        }
        let numbered = !matches!(p.list, None | Some(List::Bullet));
        if (p.start.is_some() || p.resume) && !(numbered && p.to == p.from + 1) {
            return Err(format!("{who}: `start` and `resume` are for one numbered paragraph, the first of its list"));
        }
        if p.start.is_some() && p.resume {
            return Err(format!("{who} has both `start` and `resume`; give one"));
        }
        if p.start.is_some_and(|n| !(1..=MAX_START).contains(&n)) {
            return Err(format!("{who}: `start` is 1 to {MAX_START}"));
        }
        if p.hanging.is_some_and(|h| !(0.0..=MAX_HANGING).contains(&h)) {
            return Err(format!("{who}: `hanging` is 0 to {MAX_HANGING} mm on paper"));
        }
        end = p.to;
    }
    Ok(())
}

/// Each of `count` paragraphs' format, from `set`.
pub fn formats(set: &[Paragraphs], count: usize) -> Vec<ParagraphFormat> {
    let mut out = vec![ParagraphFormat::default(); count];
    for p in set {
        for f in out.iter_mut().take(p.to.min(count)).skip(p.from) {
            *f = p.format();
        }
    }
    out
}

/// Paragraphs' formats as a note keeps them: each stretch set alike.
pub fn paragraphs(formats: &[ParagraphFormat]) -> Vec<Paragraphs> {
    let mut out: Vec<Paragraphs> = Vec::new();
    for (i, f) in formats.iter().enumerate() {
        if *f == ParagraphFormat::default() {
            continue;
        }
        let own = f.start.is_some() || f.resume;
        match out.last_mut() {
            Some(p) if p.to == i && !own && p.format() == *f => p.to = i + 1,
            _ => out.push(Paragraphs {
                from: i,
                to: i + 1,
                list: f.list,
                level: f.level,
                start: f.start,
                resume: f.resume,
                hanging: f.hanging,
            }),
        }
    }
    out
}

/// `set` of text `old`, kept on what is the same in `new`: the paragraphs before and after what changed keep theirs, and
/// those that came in take the format of the one they were put in.
pub fn remap(old: &str, new: &str, set: &[Paragraphs]) -> Vec<Paragraphs> {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[same..].iter().rev().zip(b[same..].iter().rev()).take_while(|(x, y)| x == y).count();
    let breaks = |c: &[char]| c.iter().filter(|c| **c == '\n').count();
    let (before, after) = (breaks(&a[..same]), breaks(&a[a.len() - tail..]));
    let was = formats(set, count(old));
    // Whole paragraphs taken out or put in: those round them are as they were, and what came in is as what it took the
    // place of, else as the one before.
    let (gone, came) = (&a[same..a.len() - tail], &b[same..b.len() - tail]);
    let whole = |c: &[char]| c.last().is_none_or(|c| *c == '\n');
    if whole(&a[..same]) && whole(gone) && whole(came) {
        let like = if gone.is_empty() { before.checked_sub(1).map(|i| was[i].next()) } else { Some(was[before]) };
        let mut now = was[..before].to_vec();
        let first = now.len();
        now.extend(std::iter::repeat_n(like.unwrap_or_default(), breaks(came)));
        now.iter_mut().skip(first + 1).for_each(|f| *f = f.next());
        now.extend_from_slice(&was[before + breaks(gone)..]);
        return paragraphs(&now);
    }
    let mut now = was[..=before].to_vec();
    let came = count(new).saturating_sub(before + 1 + after);
    now.extend(std::iter::repeat_n(was[before].next(), came));
    now.extend_from_slice(&was[was.len() - after..]);
    paragraphs(&now)
}

/// What stands before each paragraph of `text`, set as `formats` say. A list counts on through blank lines and through
/// what stands deeper than it, and starts anew after a paragraph no deeper that isn't of it.
pub fn marks(text: &str, formats: &[ParagraphFormat]) -> Vec<Option<String>> {
    let mark = |(i, n): (usize, Option<u32>)| Some(formats.get(i)?.list?.mark(n?));
    numbers(text, formats).into_iter().enumerate().map(mark).collect()
}

/// The number each paragraph of `text` in a list comes to, as [`marks`] writes them.
pub fn numbers(text: &str, formats: &[ParagraphFormat]) -> Vec<Option<u32>> {
    let mut count = Counter::default();
    text.split('\n').enumerate().map(|(i, line)| count.next(line, formats.get(i).copied().unwrap_or_default())).collect()
}

/// The last number of each level, and the kind it counts in; whether a paragraph after it is of the same list.
#[derive(Clone, Copy, Default)]
struct Counter([(u32, Option<List>, bool); MAX_LEVEL as usize + 1]);

impl Counter {
    /// The number of the next paragraph, `line`, set as `f`.
    fn next(&mut self, line: &str, f: ParagraphFormat) -> Option<u32> {
        let last = &mut self.0;
        let level = usize::from(f.level).min(last.len() - 1);
        let Some(list) = f.list else {
            if !line.trim().is_empty() {
                last[level..].iter_mut().for_each(|l| l.2 = false);
            }
            return None;
        };
        let (n, kind, on) = last[level];
        let n = match f.start {
            Some(s) => s,
            None if f.resume || (on && kind == Some(list)) => n.saturating_add(1),
            None => 1,
        };
        last[level] = (n, Some(list), true);
        last[level + 1..].iter_mut().for_each(|l| l.2 = false);
        Some(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(list: Option<List>, level: u8) -> ParagraphFormat {
        ParagraphFormat { list, level, ..ParagraphFormat::default() }
    }

    fn marked(rows: &[(&str, ParagraphFormat)]) -> Vec<String> {
        let text = rows.iter().map(|r| r.0).collect::<Vec<_>>().join("\n");
        let f: Vec<ParagraphFormat> = rows.iter().map(|r| r.1).collect();
        marks(&text, &f).into_iter().map(Option::unwrap_or_default).collect()
    }

    #[test]
    fn numbers_are_written_in_digits_letters_and_roman_numerals() {
        assert_eq!([1, 26, 27, 703].map(|n| List::Letter.mark(n)), ["A.", "Z.", "AA.", "AAA."]);
        assert_eq!([1, 4, 9, 14, 1987].map(|n| List::LowerRoman.mark(n)), ["i.", "iv.", "ix.", "xiv.", "mcmlxxxvii."]);
        assert_eq!((List::Number.mark(12), List::LowerLetter.mark(2), List::Roman.mark(9999)), ("12.".into(), "b.".into(), "9999.".into()));
    }

    #[test]
    fn a_list_counts_through_blank_lines_and_deeper_paragraphs_and_starts_anew_after_others() {
        let (n, a, plain) = (Some(List::Number), Some(List::LowerLetter), None);
        let got = marked(&[
            ("GENERAL", set(plain, 0)),
            ("one", set(n, 0)),
            ("sub", set(a, 1)),
            ("sub", set(a, 1)),
            ("more of one", set(plain, 1)),
            ("sub", set(a, 1)),
            ("", set(plain, 0)),
            ("two", set(n, 0)),
            ("sub", set(a, 1)),
            ("SITE", set(plain, 0)),
            ("one", set(n, 0)),
            ("PAINT", set(plain, 0)),
            ("on", ParagraphFormat { resume: true, ..set(n, 0) }),
            ("ten", ParagraphFormat { start: Some(10), ..set(n, 0) }),
            ("eleven", set(n, 0)),
        ]);
        assert_eq!(got, ["", "1.", "a.", "b.", "", "a.", "", "2.", "a.", "", "1.", "", "2.", "10.", "11."]);
    }

    #[test]
    fn paragraphs_keep_their_format_when_the_text_round_them_changes() {
        let f = [set(None, 0), set(Some(List::Number), 0), set(Some(List::Number), 0), set(None, 1)];
        let p = paragraphs(&f);
        assert_eq!(p.iter().map(|p| (p.from, p.to)).collect::<Vec<_>>(), [(1, 3), (3, 4)]);
        assert_eq!(formats(&p, 4), f);
        // An item put between the two, one taken out, and a heading put before them all.
        assert_eq!(remap("H\na\nb\nx", "H\na\nnew\nb\nx", &p)[0].to, 4);
        assert_eq!(remap("H\na\nb\nx", "H\nb\nx", &p).iter().map(|p| (p.from, p.to)).collect::<Vec<_>>(), [(1, 2), (2, 3)]);
        assert_eq!(remap("H\na\nb\nx", "Top\nH\na\nb\nx", &p)[0].from, 2);
        // An item broken off one that starts at a number takes the next.
        let ten = paragraphs(&[ParagraphFormat { start: Some(10), ..set(Some(List::Number), 0) }]);
        let two = remap("ab", "a\nb", &ten);
        assert_eq!((two.len(), two[0].start, two[1].start), (2, Some(10), None));
    }

    #[test]
    fn a_paragraphs_setting_out_of_range_or_out_of_place_is_refused() {
        let p = Paragraphs { from: 0, to: 1, list: Some(List::Number), level: 0, start: None, resume: false, hanging: None };
        assert!(check("t", &[p], 1).is_ok());
        for bad in [
            Paragraphs { to: 3, ..p },
            Paragraphs { from: 1, ..p },
            Paragraphs { list: None, ..p },
            Paragraphs { level: 9, ..p },
            Paragraphs { start: Some(0), ..p },
            Paragraphs { start: Some(2), to: 2, ..p },
            Paragraphs { start: Some(2), resume: true, ..p },
            Paragraphs { list: Some(List::Bullet), start: Some(2), ..p },
            Paragraphs { hanging: Some(f64::NAN), ..p },
            Paragraphs { hanging: Some(-1.0), ..p },
        ] {
            assert!(check("t", &[bad], 2).is_err(), "{bad:?}");
        }
        assert!(check("t", &[p, p], 2).is_err());
    }
}
