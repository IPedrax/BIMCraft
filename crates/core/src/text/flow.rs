//! Notes that carry on in others: the first note of a run holds the text, and each after it is laid out with what the one
//! before has no room for, its numbering going on. The first lists the others in order (`Note::then`); each of them points
//! back at it (`Note::continues`) and knows which it is (`Note::part`), so any of them is laid out from itself alone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use super::paragraphs::{self, List, ParagraphFormat, Paragraphs};
use super::{Block, Layout, Run, TextType, layout_block, styles};
use crate::ids::{Changed, Guid};
use crate::model::{Element, Id, Model, Note};

/// How many notes one text may carry on through, beside the first.
pub const MAX_PARTS: usize = 100;

fn note(m: &Model, g: Guid) -> Option<&Note> {
    match m.elements.get(g) {
        Some(Element::Text(n)) => Some(n),
        _ => None,
    }
}

/// The note that holds what `n` says: itself, or the first of its run.
pub fn story<'a>(m: &'a Model, n: &'a Note) -> &'a Note {
    n.continues.and_then(|g| note(m, g)).unwrap_or(n)
}

/// What a run is laid out by: its text's type, the note that holds it, and how each of its notes is set.
#[derive(PartialEq)]
struct Key {
    kind: TextType,
    text: String,
    runs: Vec<Run>,
    paragraphs: Vec<Paragraphs>,
    override_format: bool,
    spacing: (Option<f64>, Option<f64>),
    notes: Vec<(Option<f64>, u32, Option<f64>, Option<f64>)>,
}

impl Key {
    /// Whether it is that of `notes`, the first of them holding the text, in `kind`.
    fn is(&self, kind: &TextType, notes: &[&Note]) -> bool {
        let Some(head) = notes.first() else { return false };
        self.notes.len() == notes.len()
            && self.notes.iter().zip(notes).all(|(k, n)| *k == Key::of_note(n))
            && self.text == head.text
            && self.runs == head.runs
            && self.paragraphs == head.paragraphs
            && self.override_format == head.override_format
            && self.spacing == (head.line_spacing, head.paragraph_spacing)
            && self.kind == *kind
    }

    fn of_note(n: &Note) -> (Option<f64>, u32, Option<f64>, Option<f64>) {
        (n.width, n.columns, n.column_gap, n.column_height)
    }
}

type Laid = Arc<Vec<Arc<Layout>>>;

/// The runs laid out last, the newest first: a drawing asks for each note of a run, and a front end for them on every frame.
static LAID: Mutex<Vec<(Key, Laid)>> = Mutex::new(Vec::new());
const KEPT: usize = 16;

/// Each of `notes`, a run, laid out from where the one before stopped; kept while what they are laid out by is as it was.
fn laid(kind: &TextType, notes: &[&Note]) -> Laid {
    {
        let mut kept = LAID.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = kept.iter().position(|(k, _)| k.is(kind, notes)) {
            kept[..=i].rotate_right(1);
            if let Some((_, l)) = kept.first() {
                return Arc::clone(l);
            }
        }
    }
    let Some(head) = notes.first() else { return Laid::default() };
    let styles = styles(kind, &head.text, head.override_format, &head.runs);
    let (mut from, mut out) = (0, Vec::with_capacity(notes.len()));
    for (i, n) in notes.iter().enumerate() {
        let block = Block {
            line_spacing: head.line_spacing,
            paragraph_spacing: head.paragraph_spacing,
            paragraphs: &head.paragraphs,
            from,
            cut: i + 1 < notes.len(),
            ..n.block()
        };
        let l = layout_block(kind, &head.text, &styles, &block);
        from = l.next.unwrap_or(head.text.chars().count() + 1);
        out.push(Arc::new(l));
    }
    let out = Arc::new(out);
    let key = Key {
        kind: kind.clone(),
        text: head.text.clone(),
        runs: head.runs.clone(),
        paragraphs: head.paragraphs.clone(),
        override_format: head.override_format,
        spacing: (head.line_spacing, head.paragraph_spacing),
        notes: notes.iter().map(|n| Key::of_note(n)).collect(),
    };
    let mut kept = LAID.lock().unwrap_or_else(PoisonError::into_inner);
    kept.insert(0, (key, Arc::clone(&out)));
    kept.truncate(KEPT);
    out
}

/// Note `n` laid out: whole, or what it has room for of the text it carries on.
pub fn layout(m: &Model, n: &Note) -> Arc<Layout> {
    let head = story(m, n);
    let part = if n.continues.is_some() { n.part as usize } else { 0 };
    // The one asked for as it was given, which may be on its way to the model.
    let first = if part == 0 { n } else { head };
    let rest = head.then.iter().enumerate().filter_map(|(i, g)| if i + 1 == part { Some(n) } else { note(m, *g) });
    let notes: Vec<&Note> = std::iter::once(first).chain(rest).collect();
    let kind = m.text_types.get(&head.type_name).cloned().unwrap_or_default();
    match laid(&kind, &notes).get(part) {
        Some(l) => Arc::clone(l),
        None => Arc::new(layout_block(&kind, "", &[], &Block::default())),
    }
}

/// What `n` shows of its text: characters from the first up to the second.
pub fn shown(m: &Model, n: &Note) -> (usize, usize) {
    let l = layout(m, n);
    let end = story(m, n).text.chars().count();
    (l.from.min(end), l.next.unwrap_or(end).min(end))
}

/// What a note shows, as text: the whole of a plain one's.
pub fn shown_text(m: &Model, n: &Note) -> String {
    if !n.linked() {
        return n.text.clone();
    }
    let (a, b) = shown(m, n);
    story(m, n).text.chars().skip(a).take(b - a).collect::<String>().trim_end_matches('\n').to_string()
}

/// `n` as a note by itself that says what it shows, its numbers as they are there; none where it shows nothing.
pub fn alone(m: &Model, n: &Note) -> Option<Note> {
    let head = story(m, n);
    let (a, b) = if n.linked() { shown(m, n) } else { (0, head.text.chars().count()) };
    let chars: Vec<char> = head.text.chars().collect();
    let mut b = b;
    while b > a && chars.get(b - 1) == Some(&'\n') {
        b -= 1;
    }
    let text: String = chars.get(a..b)?.iter().collect();
    if text.trim().is_empty() {
        return None;
    }
    let first = chars[..a].iter().filter(|c| **c == '\n').count();
    let inside = a > 0 && chars.get(a - 1) != Some(&'\n');
    let whole = paragraphs::formats(&head.paragraphs, paragraphs::count(&head.text));
    let numbers = paragraphs::numbers(&head.text, &whole);
    let count = paragraphs::count(&text);
    let mut formats: Vec<ParagraphFormat> = whole.iter().skip(first).take(count).copied().collect();
    // One broken off in the middle goes on under its text, with no number of its own.
    if inside && let Some(f) = formats.first_mut() {
        let level = if f.list.is_some() { (f.level + 1).min(paragraphs::MAX_LEVEL) } else { f.level };
        *f = ParagraphFormat { level, ..ParagraphFormat::default() };
    }
    // Lists that began before it go on from where they were: each first item whose number would differ says it.
    for _ in 0..count {
        let now = paragraphs::numbers(&text, &formats);
        let differs = |i: &usize| {
            formats[*i].list.is_some_and(|l| l != List::Bullet)
                && now.get(*i).copied().flatten() != numbers.get(first + i).copied().flatten()
        };
        let Some(i) = (0..formats.len()).find(differs) else { break };
        let start = numbers.get(first + i).copied().flatten().filter(|n| *n <= paragraphs::MAX_START);
        if formats[i].start == start {
            break;
        }
        (formats[i].start, formats[i].resume) = (start, false);
    }
    let runs = super::formats(&head.runs, chars.len());
    Some(Note {
        text,
        type_name: head.type_name.clone(),
        override_format: head.override_format,
        runs: super::runs(runs.get(a..b)?),
        line_spacing: head.line_spacing,
        paragraph_spacing: head.paragraph_spacing,
        paragraphs: paragraphs::paragraphs(&formats),
        continues: None,
        part: 0,
        then: Vec::new(),
        ..n.clone()
    })
}

/// `new`, a note with no text of its own, put in `m` to carry on from note `after`, before what carried on from that.
/// `after` is given a height where it has none, half what it is high, so there is something to carry on.
pub fn carry_on(m: &mut Model, after: Id, mut new: Note) -> Result<Id, String> {
    let Some(Element::Text(from)) = m.elements.get(after) else { return Err(format!("{after} isn't a text note to carry on from")) };
    let head = from.continues.unwrap_or(m.guid(after));
    let part = if from.continues.is_some() { from.part as usize } else { 0 };
    let first = note(m, head).ok_or("the note it carries on from is gone")?;
    if first.then.len() >= MAX_PARTS {
        return Err(format!("a note carries on through up to {MAX_PARTS} others"));
    }
    let l = layout(m, from);
    let half = from.column_height.is_none().then(|| ((l.height / 2.0).max(1.3 * l.size) * 2.0).ceil() / 2.0);
    if let Some(h) = half.filter(|h| !paragraphs::COLUMN_RANGE.contains(h)) {
        return Err(format!("note {after} is {h} mm high at half its height; give it a `column_height` first"));
    }
    // Lines of no width would be as long as they are written; what carries on is as wide as what it carries on from.
    if new.width.is_none() {
        (new.width, new.columns, new.column_gap) = (from.width, from.columns, from.column_gap);
    }
    new.text = String::new();
    (new.type_name, new.override_format) = (first.type_name.clone(), first.override_format);
    (new.line_spacing, new.paragraph_spacing) = (first.line_spacing, first.paragraph_spacing);
    (new.runs, new.paragraphs) = (Vec::new(), Vec::new());
    (new.continues, new.part, new.then) = (Some(head), part as u32 + 1, Vec::new());
    let id = m.insert(Element::Text(new));
    let own = m.guid(id);
    let mut then = Vec::new();
    if let Some(Element::Text(h)) = m.elements.get_mut(head) {
        h.then.insert(part.min(h.then.len()), own);
        then.clone_from(&h.then);
    }
    renumber(m, head, &then);
    if let (Some(h), Some(Element::Text(n))) = (half, m.elements.get_mut(after)) {
        n.column_height = Some(h);
    }
    Ok(id)
}

/// Each of `then` told which part of note `head`'s run it is.
fn renumber(m: &mut Model, head: Guid, then: &[Guid]) {
    for (i, g) in then.iter().enumerate() {
        let part = i as u32 + 1;
        if note(m, *g).is_some_and(|n| n.part != part || n.continues != Some(head))
            && let Some(Element::Text(n)) = m.elements.get_mut(*g)
        {
            (n.part, n.continues) = (part, Some(head));
        }
    }
}

/// The runs a command changed put in order, its `before` the model it began from:
/// - a first note deleted leaves its text to the next; one after it deleted, its text to those round it;
/// - the type or spacing a command gives any of them is given to all;
/// - copies of a whole run are a run, and of a part of one, notes by themselves that say what that part shows.
pub fn settle(s: &mut crate::engine::Session, before: &Model) {
    let changed = changed(&s.model, before);
    let mut heads: BTreeSet<Guid> = BTreeSet::new();
    for &id in &changed {
        heads.extend([linked(&s.model, id), linked(before, id)].into_iter().flatten().map(|(_, h)| h));
    }
    if !heads.is_empty() {
        settle_runs(s.model_mut(), before, &changed, heads);
    }
}

/// The elements that aren't as they were in `before`.
fn changed(m: &Model, before: &Model) -> Vec<Id> {
    match m.elements.changed_since(&before.elements) {
        Changed::Ids(ids) => ids.into_iter().collect(),
        Changed::All => m.elements.keys().chain(before.elements.keys()).copied().collect::<BTreeSet<Id>>().into_iter().collect(),
    }
}

/// A note of a run, element `id`: its GUID and its run's first note's.
fn linked(m: &Model, id: Id) -> Option<(Guid, Guid)> {
    match m.elements.get(id) {
        Some(Element::Text(n)) if n.linked() => Some((m.guid(id), n.continues.unwrap_or(m.guid(id)))),
        _ => None,
    }
}

fn settle_runs(m: &mut Model, before: &Model, changed: &[Id], mut heads: BTreeSet<Guid>) {
    // Copies: of a run, by the note it was of; each is a note that wasn't there.
    let fresh: Vec<Id> =
        changed.iter().copied().filter(|id| linked(m, *id).is_some_and(|(g, _)| before.elements.get(g).is_none())).collect();
    let mut copies: BTreeMap<Guid, Vec<Id>> = BTreeMap::new();
    for id in fresh {
        let Some((own, head)) = linked(m, id) else { continue };
        let Some(Element::Text(n)) = m.elements.get(id) else { continue };
        let listed = |h: Guid| note(m, h).is_some_and(|h| h.then.contains(&own));
        match n.continues {
            Some(h) if !listed(h) => copies.entry(head).or_default().push(id),
            // A copy of a first note lists the others of the one it is of.
            None => {
                let of = n.then.iter().find_map(|g| note(m, *g).or_else(|| note(before, *g))).and_then(|n| n.continues);
                if let Some(of) = of.filter(|of| *of != own) {
                    copies.entry(of).or_default().push(id);
                }
            }
            _ => {}
        }
    }
    for (of, ids) in copies {
        heads.insert(of);
        copied(m, before, of, &ids);
    }
    for head in heads {
        in_order(m, before, head);
    }
}

/// Notes `ids`, copies of notes of the run of `of`: a run where they are one of each, else each by itself.
fn copied(m: &mut Model, before: &Model, of: Guid, ids: &[Id]) {
    let part = |m: &Model, id: Id| match m.elements.get(id) {
        Some(Element::Text(n)) if n.continues.is_some() => n.part as usize,
        _ => 0,
    };
    let now = m.clone();
    let was = if note(before, of).is_some() { before } else { &now };
    let parts = note(was, of).map_or(0, |n| n.then.len()) + 1;
    let by: BTreeMap<usize, Id> = ids.iter().map(|id| (part(m, *id), *id)).collect();
    if by.len() == ids.len() && by.keys().copied().eq(0..parts) {
        let order: Vec<Guid> = by.values().map(|id| m.guid(*id)).collect();
        if let Some((head, then)) = order.split_first() {
            if let Some(Element::Text(n)) = m.elements.get_mut(*head) {
                n.then = then.to_vec();
            }
            renumber(m, *head, then);
        }
        return;
    }
    for id in ids {
        let Some(Element::Text(n)) = m.elements.get(*id) else { continue };
        // As the note it is a copy of was laid out, in its own place.
        let mut like = n.clone();
        if like.continues.is_none() {
            like.then = note(was, of).map(|n| n.then.clone()).unwrap_or_default();
        }
        match alone(was, &like) {
            Some(n) => {
                if let Some(Element::Text(to)) = m.elements.get_mut(*id) {
                    *to = n;
                }
            }
            None => {
                m.elements.remove(*id);
            }
        }
    }
}

/// The run of first note `head` put in order after a command.
fn in_order(m: &mut Model, before: &Model, head: Guid) {
    let old = note(before, head);
    let Some(list) = note(m, head).or(old).map(|n| n.then.clone()) else { return };
    let mut seen = BTreeSet::new();
    let mut alive: Vec<Guid> =
        list.into_iter().filter(|g| seen.insert(*g) && note(m, *g).is_some_and(|n| n.continues == Some(head))).collect();
    let mut first = head;
    if note(m, head).is_none() {
        // The next takes the text on.
        let (Some(old), false) = (old, alive.is_empty()) else { return };
        first = alive.remove(0);
        if let Some(Element::Text(n)) = m.elements.get_mut(first) {
            n.text.clone_from(&old.text);
            n.runs.clone_from(&old.runs);
            n.paragraphs.clone_from(&old.paragraphs);
            (n.continues, n.part) = (None, 0);
        }
    }
    // What one of them was told that all of them are.
    let Some(mut say) = note(m, first).cloned() else { return };
    for g in &alive {
        let (Some(n), Some(was)) = (note(m, *g), note(before, *g)) else { continue };
        if n.type_name != was.type_name {
            say.type_name.clone_from(&n.type_name);
        }
        if n.override_format != was.override_format {
            say.override_format = n.override_format;
        }
        if n.line_spacing != was.line_spacing {
            say.line_spacing = n.line_spacing;
        }
        if n.paragraph_spacing != was.paragraph_spacing {
            say.paragraph_spacing = n.paragraph_spacing;
        }
    }
    say.then.clone_from(&alive);
    for (i, g) in alive.iter().enumerate() {
        let Some(n) = note(m, *g) else { continue };
        let want = Note {
            text: String::new(),
            runs: Vec::new(),
            paragraphs: Vec::new(),
            type_name: say.type_name.clone(),
            override_format: say.override_format,
            line_spacing: say.line_spacing,
            paragraph_spacing: say.paragraph_spacing,
            continues: Some(first),
            part: i as u32 + 1,
            then: Vec::new(),
            ..n.clone()
        };
        put(m, *g, want);
    }
    put(m, first, say);
}

/// Note `g` made `want`, unless it is that already.
fn put(m: &mut Model, g: Guid, want: Note) {
    if note(m, g).is_some_and(|n| *n != want)
        && let Some(Element::Text(n)) = m.elements.get_mut(g)
    {
        *n = want;
    }
}

/// An error, unless what note `own` says of the others of its run they say of it.
pub fn check(m: &Model, who: &str, own: Guid, n: &Note) -> Result<(), String> {
    let Some(head) = n.continues else {
        if n.part != 0 {
            return Err(format!("{who}: it carries on from another note; delete it, and what it shows goes back to the others"));
        }
        if n.then.len() > MAX_PARTS {
            return Err(format!("{who}: a note carries on through up to {MAX_PARTS} others"));
        }
        let ok = |(i, g): (usize, &Guid)| note(m, *g).is_some_and(|x| x.continues == Some(own) && x.part as usize == i + 1);
        return match n.then.iter().enumerate().position(|x| !ok(x)) {
            Some(i) => Err(format!("{who}: `then[{i}]` isn't a note that carries on from it; `text` with `continues` makes one")),
            None => Ok(()),
        };
    };
    let listed = note(m, head).is_some_and(|h| h.continues.is_none() && n.part > 0 && h.then.get(n.part as usize - 1) == Some(&own));
    if !listed {
        return Err(format!("{who}: the note it `continues` doesn't carry on in it; `text` with `continues` makes one that does"));
    }
    if !(n.text.is_empty() && n.runs.is_empty() && n.paragraphs.is_empty() && n.then.is_empty()) {
        return Err(format!("{who}: a note that carries another on has no text of its own"));
    }
    Ok(())
}

/// Every note of the run note `id` is of, first to last; it alone where it is of none.
pub fn run_of(m: &Model, id: Id) -> Vec<Id> {
    let Some(Element::Text(n)) = m.elements.get(id) else { return vec![id] };
    let head = n.continues.unwrap_or(m.guid(id));
    let then = note(m, head).map(|h| h.then.as_slice()).unwrap_or_default();
    std::iter::once(&head).chain(then).filter_map(|g| m.elements.id(*g)).collect()
}

/// `m` with note `id` as `n`: what a front end draws a run from while one of it is written or pulled.
pub fn with(m: &Arc<Model>, id: Id, n: &Note) -> Arc<Model> {
    if !n.linked() || m.elements.get(id).is_none() {
        return Arc::clone(m);
    }
    let mut m = Model::clone(m);
    if let Some(e) = m.elements.get_mut(id) {
        *e = Element::Text(n.clone());
    }
    Arc::new(m)
}
