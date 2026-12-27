//! Find/Replace: words found in the text typed on a project's drawings, and others put in their place. [`replaced`] is a
//! family's too, whose text names parameters in braces that are never found nor changed.

use std::collections::BTreeSet;

use unicode_general_category::{GeneralCategory, get_general_category};

use super::{flow, formats, runs};
use crate::model::{Element, Id, Model};

/// The longest text found or put in place of one, characters.
pub const MAX_FIND: usize = 1000;

/// Where `find` is in `text`, the first character of each, as `case` and `whole` say; with `braces`, never in what is in braces.
fn places(text: &[char], find: &[char], case: bool, whole: bool, braces: bool) -> Vec<usize> {
    if find.is_empty() {
        return Vec::new();
    }
    let same = |a: char, b: char| if case { a == b } else { a.to_lowercase().eq(b.to_lowercase()) };
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mark = |c: char| {
        matches!(get_general_category(c), GeneralCategory::NonspacingMark | GeneralCategory::SpacingMark | GeneralCategory::EnclosingMark)
    };
    let whole_word = |start: usize, end: usize| {
        // Marks before the match inherit their base's boundary. A mark just after it still belongs to the matched text.
        let previous = text[..start].iter().rev().copied().find(|&c| !mark(c));
        !previous.is_some_and(word) && !text.get(end).is_some_and(|&c| word(c) || mark(c))
    };
    let (mut out, mut i, mut depth) = (Vec::new(), 0, 0usize);
    while let Some(&c) = text.get(i) {
        if depth == 0
            && let Some(at) = text.get(i..i + find.len())
            && find.iter().zip(at).all(|(w, c)| same(*w, *c))
            && !(braces && at.contains(&'{'))
            && (!whole || whole_word(i, i + find.len()))
        {
            out.push(i);
            i += find.len();
            continue;
        }
        match c {
            '{' if braces => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    out
}

/// `text` with what is at `places`, `len` characters each, replaced by `with`.
fn put(text: &[char], places: &[usize], len: usize, with: &str) -> String {
    let (mut out, mut from) = (String::new(), 0);
    for &p in places {
        out.extend(text.get(from..p).unwrap_or_default());
        out.push_str(with);
        from = p + len;
    }
    out.extend(text.get(from..).unwrap_or_default());
    out
}

/// `text` with each `find` in it (as `case` and `whole` say) replaced by `with`, and how many were; none of what is in braces.
pub fn replaced(text: &str, find: &str, with: &str, case: bool, whole: bool) -> (String, usize) {
    let (chars, wanted): (Vec<char>, Vec<char>) = (text.chars().collect(), find.chars().collect());
    let at = places(&chars, &wanted, case, whole, true);
    (put(&chars, &at, wanted.len(), with), at.len())
}

/// The kinds of text it looks in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Notes,
    /// What is typed at dimensions: before, after, above and below their numbers, and in place of them.
    Dimensions,
    /// Note blocks, text tables and the headings over tables and legends.
    Tables,
    Rooms,
    Sheets,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Notes, Kind::Dimensions, Kind::Tables, Kind::Rooms, Kind::Sheets];

    /// Its name in the `find_replace` command.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Notes => "notes",
            Kind::Dimensions => "dimensions",
            Kind::Tables => "tables",
            Kind::Rooms => "rooms",
            Kind::Sheets => "sheets",
        }
    }

    fn of(e: &Element) -> Option<Kind> {
        Some(match e {
            Element::Text(_) => Kind::Notes,
            Element::Dimension(_) => Kind::Dimensions,
            Element::Table(_) => Kind::Tables,
            Element::Room(_) => Kind::Rooms,
            Element::Sheet(_) => Kind::Sheets,
            _ => return None,
        })
    }
}

/// What to find, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    pub find: String,
    pub case: bool,
    pub whole: bool,
    pub kinds: Vec<Kind>,
    /// In what view `view` shows of them alone.
    pub view: Option<Id>,
    /// In these elements alone.
    pub ids: Option<BTreeSet<Id>>,
}

impl Default for Query {
    fn default() -> Query {
        Query { find: String::new(), case: false, whole: false, kinds: Kind::ALL.to_vec(), view: None, ids: None }
    }
}

/// A text it was found in.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// The element whose text it is, and the one that shows the first of them: of notes that carry on, another.
    pub id: Id,
    pub shown: Id,
    pub kind: Kind,
    /// The view or the sheet it is on, or a room's level.
    pub view: Option<Id>,
    /// How many there are, and the words round the first.
    pub count: usize,
    pub snippet: String,
    /// Where the first is in [`Hit::snippet`], characters.
    pub at: (usize, usize),
}

/// Each text element `e` has typed in it.
fn texts(e: &mut Element, mut each: impl FnMut(&mut String)) {
    match e {
        Element::Dimension(d) => {
            [&mut d.prefix, &mut d.suffix, &mut d.above, &mut d.below, &mut d.replace].into_iter().for_each(&mut each);
            for t in &mut d.texts {
                [&mut t.prefix, &mut t.suffix, &mut t.above, &mut t.below, &mut t.replace].into_iter().for_each(&mut each);
            }
        }
        Element::Table(t) => {
            each(&mut t.title);
            t.items.iter_mut().for_each(&mut each);
            // A legend's headings and a graphic schedule's are named by the program, but for the names given in their place.
            let typed = t.kind == crate::table::TableKind::Table && t.graphic.is_none();
            for c in &mut t.columns {
                if typed {
                    each(&mut c.heading);
                }
                each(&mut c.label);
            }
            // A cell that shows something of the project's is that thing's to change.
            t.rows.iter_mut().flatten().filter(|c| c.source.is_none()).for_each(|c| each(&mut c.value));
        }
        Element::Room(r) => each(&mut r.name),
        Element::Sheet(s) => each(&mut s.name),
        _ => {}
    }
}

/// The words round `len` characters at `at` of `text`, on one line, and where those are in them.
fn snippet(text: &[char], at: usize, len: usize) -> (String, (usize, usize)) {
    const ROUND: usize = 30;
    let from = at.saturating_sub(ROUND);
    let to = (at + len + ROUND).min(text.len());
    let mut out: Vec<char> = Vec::new();
    if from > 0 {
        out.push('…');
    }
    let start = out.len() + at - from;
    out.extend(text.get(from..to).unwrap_or_default().iter().map(|c| if c.is_control() { ' ' } else { *c }));
    if to < text.len() {
        out.push('…');
    }
    (out.into_iter().collect(), (start, start + len))
}

/// Where element `e` is: its view, its own sheet, or its room's level.
fn place(m: &Model, id: Id, e: &Element) -> Option<Id> {
    match e {
        Element::Sheet(_) => Some(id),
        Element::Room(r) => m.elements.id(r.level),
        _ => m.annotation_plan(e).and_then(|v| m.elements.id(v)),
    }
}

/// Whether `view` shows what is at `place`: a view of a level its rooms.
fn in_view(m: &Model, e: &Element, place: Option<Id>, view: Id) -> bool {
    match e {
        Element::Room(_) => m.plan_level(view).is_some_and(|l| place == Some(l)),
        _ => place == Some(view),
    }
}

/// Every text `q` is found in, in order of their elements.
pub fn hits(m: &Model, q: &Query) -> Vec<Hit> {
    let wanted: Vec<char> = q.find.chars().collect();
    let mut out = Vec::new();
    for (id, e) in m.elements.iter() {
        let Some(kind) = Kind::of(e).filter(|k| q.kinds.contains(k)) else { continue };
        if let Element::Text(n) = e {
            // Its text is searched in the first of a run, and found where it shows.
            if n.continues.is_some() {
                continue;
            }
            let text: Vec<char> = n.text.chars().collect();
            let at = places(&text, &wanted, q.case, q.whole, false);
            if at.is_empty() {
                continue;
            }
            let run = flow::run_of(m, *id);
            let parts: Vec<(Id, usize, usize)> = run
                .iter()
                .filter_map(|id| match m.elements.get(*id) {
                    Some(Element::Text(n)) if n.linked() => {
                        let (from, to) = flow::shown(m, n);
                        Some((*id, from, to))
                    }
                    Some(Element::Text(_)) => Some((*id, 0, text.len() + 1)),
                    _ => None,
                })
                .collect();
            for (part, from, to) in parts {
                let here: Vec<usize> = at.iter().copied().filter(|p| (from..to).contains(p)).collect();
                let view = m.elements.get(part).and_then(|e| place(m, part, e));
                let asked = q.ids.as_ref().is_none_or(|ids| ids.contains(&part)) && q.view.is_none_or(|v| view == Some(v));
                if let (Some(first), true) = (here.first(), asked) {
                    let (words, at) = snippet(&text, *first, wanted.len());
                    out.push(Hit { id: *id, shown: part, kind, view, count: here.len(), snippet: words, at });
                }
            }
            continue;
        }
        let view = place(m, *id, e);
        if q.ids.as_ref().is_some_and(|ids| !ids.contains(id)) || q.view.is_some_and(|v| !in_view(m, e, view, v)) {
            continue;
        }
        let (mut count, mut first) = (0, None);
        texts(&mut e.clone(), |t| {
            let chars: Vec<char> = t.chars().collect();
            let at = places(&chars, &wanted, q.case, q.whole, false);
            count += at.len();
            if let (Some(p), None) = (at.first(), &first) {
                first = Some(snippet(&chars, *p, wanted.len()));
            }
        });
        if let Some((words, at)) = first {
            out.push(Hit { id: *id, shown: *id, kind, view, count, snippet: words, at });
        }
    }
    out
}

/// Each text `q` looks in, whatever it finds: of notes that carry on, what each shows.
pub(super) fn read(m: &Model, q: &Query, mut each: impl FnMut(&str)) {
    for (id, e) in m.elements.iter().filter(|(_, e)| Kind::of(e).is_some_and(|k| q.kinds.contains(&k))) {
        let at = place(m, *id, e);
        if q.ids.as_ref().is_some_and(|ids| !ids.contains(id)) || q.view.is_some_and(|v| !in_view(m, e, at, v)) {
            continue;
        }
        match e {
            Element::Text(n) if n.linked() => each(&flow::shown_text(m, n)),
            Element::Text(n) => each(&n.text),
            _ => texts(&mut e.clone(), |t| each(t)),
        }
    }
}

/// Of `found`, what a group not in Edit Group (`editing`) holds to its type: changed there alone.
pub fn grouped(m: &Model, found: &[Hit], editing: Option<&crate::groups::Scope>) -> BTreeSet<Id> {
    found.iter().filter(|h| crate::groups::held(m, &[h.id, h.shown], editing).is_some()).map(|h| h.shown).collect()
}

/// `with` put in place of what `q` finds, but in `leave`, and how many there were. A note's bold and its lists stay as they are.
pub fn replace(m: &mut Model, q: &Query, with: &str, leave: &BTreeSet<Id>) -> usize {
    let found: Vec<Hit> = hits(m, q).into_iter().filter(|h| !leave.contains(&h.shown)).collect();
    let wanted: Vec<char> = q.find.chars().collect();
    let added = with.chars().count();
    let mut done = 0;
    let mut notes: BTreeSet<Id> = BTreeSet::new();
    for h in &found {
        if h.kind != Kind::Notes {
            if let Some(e) = m.elements.get_mut(h.id) {
                texts(e, |t| {
                    let chars: Vec<char> = t.chars().collect();
                    let at = places(&chars, &wanted, q.case, q.whole, false);
                    if !at.is_empty() {
                        *t = put(&chars, &at, wanted.len(), with);
                        done += at.len();
                    }
                });
            }
            continue;
        }
        if !notes.insert(h.id) {
            continue;
        }
        // Of a run of notes, in those asked for alone: each found where it shows before any is changed.
        let parts: Vec<(usize, usize)> = found
            .iter()
            .filter(|x| x.id == h.id)
            .map(|x| match m.elements.get(x.shown) {
                Some(Element::Text(n)) if n.linked() => flow::shown(m, n),
                _ => (0, usize::MAX),
            })
            .collect();
        let Some(Element::Text(n)) = m.elements.get_mut(h.id) else { continue };
        let text: Vec<char> = n.text.chars().collect();
        let at: Vec<usize> = places(&text, &wanted, q.case, q.whole, false)
            .into_iter()
            .filter(|p| parts.iter().any(|(a, b)| (*a..*b).contains(p)))
            .collect();
        // What comes in is lettered as the first character it takes the place of.
        let was = formats(&n.runs, text.len());
        let (mut now, mut from) = (Vec::with_capacity(was.len()), 0);
        for &p in &at {
            now.extend_from_slice(was.get(from..p).unwrap_or_default());
            now.extend(std::iter::repeat_n(was.get(p).copied().unwrap_or_default(), added));
            from = p + wanted.len();
        }
        now.extend_from_slice(was.get(from..).unwrap_or_default());
        n.text = put(&text, &at, wanted.len(), with);
        n.runs = runs(&now);
        done += at.len();
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_word_replacement_keeps_combining_marks_with_their_letters() {
        let labels = "cafe\u{301} café cafe, cafeteria cafe\u{301}bar {cafe}";
        assert_eq!(replaced(labels, "cafe", "lift", false, true), ("cafe\u{301} café lift, cafeteria cafe\u{301}bar {cafe}".into(), 1));
        assert_eq!(replaced(labels, "bar", "lift", false, true), (labels.into(), 0));
        assert_eq!(replaced("cafe\u{301}", "cafe\u{301}", "lift", true, true), ("lift".into(), 1));
        assert_eq!(replaced("cafeteria", "cafe", "lift", true, false), ("liftteria".into(), 1));
    }

    #[test]
    fn whole_words_can_follow_marks_on_separators() {
        for sign in ["≠", "=\u{338}", "⚠", "⚠\u{fe0e}", "⚠\u{fe0f}"] {
            let input = format!("{sign}Door Door{sign} {sign}Doorway");
            assert_eq!(replaced(&input, "Door", "Gate", true, true), (format!("{sign}Gate Gate{sign} {sign}Doorway"), 2));
            assert_eq!(replaced(&input, "Door", "Gate", true, false), (format!("{sign}Gate Gate{sign} {sign}Gateway"), 3));
        }
        let input = "a\u{301}\u{fe0f}Door";
        assert_eq!(replaced(input, "Door", "Gate", true, true), (input.into(), 0));
    }

    #[test]
    fn replaced_finds_as_asked_and_never_in_braces() {
        assert_eq!(replaced("Door A", "door", "Gate", false, true), ("Gate A".into(), 1));
        assert_eq!(replaced("Door A", "door", "Gate", true, true), ("Door A".into(), 0));
        assert_eq!(replaced("Doorway", "Door", "Gate", false, true), ("Doorway".into(), 0));
        assert_eq!(replaced("Doorway", "Door", "Gate", false, false), ("Gateway".into(), 1));
        assert_eq!(replaced("Door {Door Width}", "Door", "Gate", false, false), ("Gate {Door Width}".into(), 1));
        assert_eq!(replaced("aaa", "aa", "b", true, false), ("ba".into(), 1));
        assert_eq!(replaced("x", "", "b", true, false), ("x".into(), 0));
        assert_eq!(replaced("Ünïcode ünïcode", "ÜNÏCODE", "u", false, true), ("u u".into(), 2));
        // An underscore or a digit is part of a word: no whole word there.
        assert_eq!(replaced("a_Door Door1 Door", "Door", "X", true, true), ("a_Door Door1 X".into(), 1));
        assert_eq!(replaced("a_Door Door1 Door", "Door", "X", true, false), ("a_X X1 X".into(), 3));
        // A brace already in the text stays where it is, and what follows it past the closing one is found again.
        assert_eq!(replaced("{Door} Door", "Door", "X", true, true), ("{Door} X".into(), 1));
    }
}
