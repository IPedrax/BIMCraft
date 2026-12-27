//! Text notes edited where they are, as in Revit: the Text tool's click, or a double click on a note, opens its text on
//! the canvas (a plan, a section or a sheet) with a caret. Typing writes, Shift+Enter breaks the line, Enter, Esc or a
//! click outside it finishes, and the note is one `text` or `modify` command then. With Override Formatting, Ctrl+B,
//! Ctrl+I and Ctrl+U (or the Options Bar's B, I and U) make the selected part bold, italic or underlined, or not. The Options
//! Bar's List numbers paragraphs, and a selected note's grips set its columns' width and height. What it
//! draws is the core's: the note as it will be (`render::sketch`), laid out by `render::note_layout`, so the caret and
//! the selection stand on its letters. And Text Type Properties, the dialog Edit Type opens for a note.

use std::sync::Arc;

use crate::popup::Modal;

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, LeaderKind, Model, Note};
use bimcraft_core::render::{self, Drawing};
use bimcraft_core::text::flow;
use bimcraft_core::text::paragraphs::{self, List, MAX_LEVEL, ParagraphFormat};
use bimcraft_core::text::paste::{self, Pasted};
use bimcraft_core::text::{self, Format, Layout, Style, TextType};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{Button, ComboBox, Context, Event, Id as UiId, Key, PointerButton, Pos2, Response, RichText, Shape, Stroke, Ui, vec2};
use serde_json::{Value, json};

use crate::canvas::{Place, paint};
use crate::icons::Icon;
use crate::lang::{t, tf};
use crate::style::{Palette, lit_pal, pal};
use crate::typeprops::{self, Head, Naming};
use crate::{BimApp, Status};

/// Which of a note's formatting a key or a button flips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    Bold,
    Italic,
    Underline,
}

/// A note being written or rewritten on the canvas: its characters and what each overrides, the caret and the other
/// end of the selection (character places), and the rest of the note it will be.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NoteEdit {
    /// The note edited; none for a new one.
    pub id: Option<Id>,
    /// The view it is in.
    pub view: Id,
    /// Where it is written in a note that carries its text on: that one, `id` being the first, which holds the text.
    pub place: Option<Id>,
    pub note: Note,
    pub chars: Vec<char>,
    pub formats: Vec<Format>,
    /// Each paragraph's list and indent: one more than there are line breaks.
    pub paras: Vec<ParagraphFormat>,
    pub caret: usize,
    pub anchor: usize,
    /// A drag selecting is on.
    pub(crate) drag: bool,
    /// A drag of one of its frame's grips is on.
    pub(crate) grip: Option<Grip>,
}

impl NoteEdit {
    /// A new note of type `type_name` in view `view` at `at`, empty.
    pub(crate) fn new(m: &Model, view: Id, at: P2, type_name: String) -> NoteEdit {
        // In a ceiling plan the command it makes says so (`BimApp::in_ceiling`).
        let note = Note::new(m.guid(view), at, String::new(), type_name);
        NoteEdit {
            id: None,
            view,
            note,
            chars: Vec::new(),
            formats: Vec::new(),
            paras: vec![ParagraphFormat::default()],
            caret: 0,
            anchor: 0,
            drag: false,
            grip: None,
            place: None,
        }
    }

    /// Text `text` to write over, its whole selected, as Revit opens a note: no note of a project's, but what a family's text
    /// is written with on the Family Editor's canvas (`editor/writing.rs`).
    pub(crate) fn plain(text: &str) -> NoteEdit {
        let note = Note::new(bimcraft_core::ids::Guid::default(), P2(0.0, 0.0), String::new(), String::new());
        let chars: Vec<char> = text.chars().collect();
        let (formats, paras) = (vec![Format::default(); chars.len()], vec![ParagraphFormat::default(); paragraphs::count(text)]);
        let mut e = NoteEdit { id: None, view: 0, note, chars, formats, paras, caret: 0, anchor: 0, drag: false, grip: None, place: None };
        e.select_all();
        e
    }

    /// Note `id` of `m`, its whole text selected, as Revit opens one.
    pub(crate) fn of(m: &Model, id: Id) -> Option<NoteEdit> {
        let Some(Element::Text(shown)) = m.elements.get(id) else { return None };
        let view = m.elements.id(shown.view)?;
        let place = shown.continues.is_some().then_some(id);
        let id = shown.continues.map_or(Some(id), |g| m.elements.id(g))?;
        let n = flow::story(m, shown);
        let chars: Vec<char> = n.text.chars().collect();
        let formats = text::formats(&n.runs, chars.len());
        // All of it, or what the note opened shows.
        let (from, end) = if shown.linked() { flow::shown(m, shown) } else { (0, chars.len()) };
        let paras = paragraphs::formats(&n.paragraphs, paragraphs::count(&n.text));
        Some(NoteEdit {
            id: Some(id),
            view,
            note: n.clone(),
            chars,
            formats,
            paras,
            caret: end,
            anchor: from,
            drag: false,
            grip: None,
            place,
        })
    }

    pub(crate) fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// The note as it stands now.
    pub(crate) fn draft(&self) -> Note {
        Note { text: self.text(), runs: text::runs(&self.formats), paragraphs: paragraphs::paragraphs(&self.paras), ..self.note.clone() }
    }

    /// The selection, first place first.
    pub(crate) fn range(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub(crate) fn selected(&self) -> String {
        let (a, b) = self.range();
        self.chars[a..b].iter().collect()
    }

    /// `s` typed in place of the selection, its line breaks as they are, other control characters left out. What is typed
    /// takes the format of the character before it, as a word processor does.
    pub(crate) fn insert(&mut self, s: &str) {
        let (a, b) = self.range();
        let typed: Vec<char> = s.replace("\r\n", "\n").chars().filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).collect();
        let room = text::MAX_NOTE.saturating_sub(self.chars.len() - (b - a));
        let typed = &typed[..typed.len().min(room)];
        let format = a.checked_sub(1).and_then(|i| self.formats.get(i)).copied().unwrap_or_default();
        let (from, to) = (self.paragraph_at(a), self.paragraph_at(b));
        let came = typed.iter().filter(|c| **c == '\n').count();
        if let Some(f) = self.paras.get(from).copied() {
            self.paras.splice(from + 1..=to, std::iter::repeat_n(f.next(), came));
        }
        self.chars.splice(a..b, typed.iter().copied());
        self.formats.splice(a..b, std::iter::repeat_n(format, typed.len()));
        self.caret = a + typed.len();
        self.anchor = self.caret;
    }

    /// What was pasted put in place of the selection, its lists, indents and lettering its own: the paragraph it is put in keeps
    /// its own but where it is empty before it. Whether all of it had room.
    pub(crate) fn insert_pasted(&mut self, p: &Pasted) -> bool {
        let start = self.range().0;
        let first = self.paragraph_at(start);
        let fresh = start == 0 || self.chars.get(start - 1) == Some(&'\n');
        let was = self.chars.len() - (self.range().1 - start);
        if p.is_plain() {
            self.insert(&p.text);
        } else {
            self.insert(&p.text);
            for (at, f) in self.formats.iter_mut().skip(start).take(self.caret - start).zip(&p.formats) {
                *at = *f;
            }
            let last = self.paragraph_at(self.caret);
            let skip = usize::from(!fresh);
            if let Some(of) = self.paras.get_mut(first..=last) {
                for (at, f) in of.iter_mut().zip(&p.paragraphs).skip(skip) {
                    *at = *f;
                }
            }
            self.note.override_format |= p.lettered();
        }
        !p.cut && self.chars.len() == was + p.text.chars().count()
    }

    /// Backspace (`forward` false) or Delete: the selection, else the character before or after the caret.
    pub(crate) fn erase(&mut self, forward: bool) {
        let (a, b) = self.range();
        let (a, b) = match (a == b, forward) {
            (false, _) => (a, b),
            (true, false) if a > 0 => (a - 1, a),
            (true, true) if b < self.chars.len() => (b, b + 1),
            _ => return,
        };
        let (from, to) = (self.paragraph_at(a), self.paragraph_at(b));
        // Whole paragraphs erased take their lists with them; else the paragraph erased from keeps its own.
        let start = |i: usize| i == 0 || self.chars.get(i - 1) == Some(&'\n');
        self.paras.drain(if start(a) && start(b) { from..to } else { from + 1..to + 1 });
        self.chars.drain(a..b);
        self.formats.drain(a..b);
        self.caret = a;
        self.anchor = a;
    }

    /// The paragraph place `i` is in.
    fn paragraph_at(&self, i: usize) -> usize {
        self.chars.iter().take(i).filter(|c| **c == '\n').count()
    }

    /// The paragraphs the selection takes in, or the caret is in.
    fn picked(&self) -> std::ops::RangeInclusive<usize> {
        let (a, b) = self.range();
        self.paragraph_at(a)..=self.paragraph_at(b)
    }

    /// The format of the first paragraph picked.
    pub(crate) fn paragraph(&self) -> ParagraphFormat {
        self.paras.get(*self.picked().start()).copied().unwrap_or_default()
    }

    /// Each picked paragraph set anew.
    fn set_paragraphs(&mut self, set: impl Fn(&mut ParagraphFormat)) {
        let picked = self.picked();
        if let Some(of) = self.paras.get_mut(picked) {
            of.iter_mut().for_each(set);
        }
    }

    /// The picked paragraphs put in `list`, or taken out of theirs.
    pub(crate) fn set_list(&mut self, list: Option<List>) {
        self.set_paragraphs(|f| *f = ParagraphFormat { list, level: f.level, hanging: f.hanging, ..ParagraphFormat::default() });
    }

    /// The first picked paragraph's number: 1, or one on from the list before; those after it follow.
    pub(crate) fn number_from(&mut self, resume: bool) {
        let first = *self.picked().start();
        if let Some(f) = self.paras.get_mut(first).filter(|f| !matches!(f.list, None | Some(List::Bullet))) {
            (f.start, f.resume) = if resume { (None, true) } else { (Some(1), false) };
        }
    }

    /// The picked paragraphs a level deeper, or less deep. A numbered one takes the numbers of the list it comes into: those
    /// of the item before it at that level, else going deeper 1. a. i.
    pub(crate) fn indent(&mut self, deeper: bool) {
        for i in self.picked() {
            let Some(f) = self.paras.get(i).copied() else { return };
            let level = if deeper { (f.level + 1).min(MAX_LEVEL) } else { f.level.saturating_sub(1) };
            if level == f.level {
                continue;
            }
            let before = self.paras[..i].iter().rev().take_while(|b| b.list.is_some() && b.level >= level).find(|b| b.level == level);
            let list = match (f.list, before) {
                (None, _) => None,
                (_, Some(b)) => b.list,
                (Some(List::Number), None) if deeper => Some(List::LowerLetter),
                (Some(List::LowerLetter), None) if deeper => Some(List::LowerRoman),
                (Some(List::LowerRoman), None) if deeper => Some(List::Number),
                _ => f.list,
            };
            let numbered = list != Some(List::Bullet);
            self.paras[i] = ParagraphFormat { level, list, start: f.start.filter(|_| numbered), resume: f.resume && numbered, ..f };
        }
    }

    /// How much further in than their first line the picked paragraphs' others start, mm on paper; 0, as they come.
    pub(crate) fn hang(&mut self, by: f64) {
        self.set_paragraphs(|f| f.hanging = Some(by).filter(|x| *x > 0.0));
    }

    /// Tab, or Shift+Tab: in a list, or over several paragraphs, their level; whether it was that and no tab to type.
    fn tab(&mut self, back: bool) -> bool {
        let several = self.picked().count() > 1;
        if !(back || several || self.paragraph().list.is_some()) {
            return false;
        }
        self.indent(!back);
        true
    }

    /// Enter in a list: the next item, or the end of the list on an empty one. Whether it was that, and doesn't finish the note.
    fn next_item(&mut self) -> bool {
        let f = self.paragraph();
        if f.list.is_none() {
            return false;
        }
        let (a, b) = self.range();
        let starts = a == 0 || self.chars.get(a - 1) == Some(&'\n');
        let ends = matches!(self.chars.get(b), None | Some('\n'));
        match (a == b && starts && ends, f.level) {
            (true, 0) => self.set_list(None),
            (true, _) => self.indent(false),
            _ => self.insert("\n"),
        }
        true
    }

    /// Backspace at a paragraph's start: its number goes and its text stays where it is, then its indent goes. Whether there was one.
    fn unlist(&mut self) -> bool {
        let (a, b) = self.range();
        let f = self.paragraph();
        if a != b || !(a == 0 || self.chars.get(a - 1) == Some(&'\n')) {
            return false;
        }
        match (f.list, f.level) {
            (Some(_), level) => {
                self.set_paragraphs(|f| *f = ParagraphFormat { level: (level + 1).min(MAX_LEVEL), ..ParagraphFormat::default() });
            }
            (None, 0) => return false,
            (None, _) => self.indent(false),
        }
        true
    }

    /// The caret put at `to`; with `extend`, the selection's other end stays.
    pub(crate) fn put(&mut self, to: usize, extend: bool) {
        self.caret = to.min(self.chars.len());
        if !extend {
            self.anchor = self.caret;
        }
    }

    /// Left or Right: a selection given up on its side, else a character.
    pub(crate) fn step(&mut self, right: bool, extend: bool) {
        let (a, b) = self.range();
        let to = match (a != b && !extend, right) {
            (true, false) => a,
            (true, true) => b,
            (false, false) => self.caret.saturating_sub(1),
            (false, true) => self.caret + 1,
        };
        self.put(to, extend);
    }

    /// Up or Down: the line above or below, as near across as the caret is.
    pub(crate) fn line_step(&mut self, layout: &Layout, down: bool, extend: bool) {
        let (x, ..) = layout.caret(self.caret);
        let line = layout.line_of(self.caret);
        // As far across the next column as it is across this one.
        let x = x - layout.lines.get(line).map_or(0.0, |l| layout.column_left(l.column));
        let on = |l: &text::Line| layout.index_at((x + layout.column_left(l.column), l.top + 0.5 * layout.size));
        let to = match (down, layout.lines.get(line + 1)) {
            (true, Some(l)) => on(l),
            (true, None) => self.chars.len(),
            (false, _) if line == 0 => 0,
            (false, _) => layout.lines.get(line - 1).map_or(0, on),
        };
        self.put(to, extend);
    }

    /// Home or End: the caret's line's start or end.
    pub(crate) fn line_end(&mut self, layout: &Layout, end: bool, extend: bool) {
        let to = layout.lines.get(layout.line_of(self.caret)).map_or(0, |l| if end { l.last() } else { l.start });
        self.put(to, extend);
    }

    pub(crate) fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.chars.len());
    }

    /// The word at place `i` selected.
    pub(crate) fn select_word(&mut self, i: usize) {
        let word = |c: &char| c.is_alphanumeric() || *c == '_';
        let start = self.chars[..i.min(self.chars.len())].iter().rposition(|c| !word(c)).map_or(0, |p| p + 1);
        let end = self.chars[i.min(self.chars.len())..].iter().position(|c| !word(c)).map_or(self.chars.len(), |p| i + p);
        (self.anchor, self.caret) = (start, end);
    }

    /// The selection made bold, italic or underlined, or not: not when all of it is already, as its type `base` and what
    /// it overrides letter it. Each character keeps it whatever type the note gets.
    pub(crate) fn toggle(&mut self, base: Style, which: Which) {
        let (a, b) = self.range();
        if a == b {
            return;
        }
        let get = |s: Style| match which {
            Which::Bold => s.bold,
            Which::Italic => s.italic,
            Which::Underline => s.underline,
        };
        let on = !self.formats[a..b].iter().all(|f| get(f.over(base)));
        for f in &mut self.formats[a..b] {
            match which {
                Which::Bold => f.bold = Some(on),
                Which::Italic => f.italic = Some(on),
                Which::Underline => f.underline = Some(on),
            }
        }
    }

    /// Whether every selected character is bold, italic or underlined, as its type `base` and its format letter it.
    pub(crate) fn all(&self, base: Style, which: Which) -> bool {
        let (a, b) = self.range();
        let get = |f: &Format| {
            let s = f.over(base);
            match which {
                Which::Bold => s.bold,
                Which::Italic => s.italic,
                Which::Underline => s.underline,
            }
        };
        a < b && self.formats[a..b].iter().all(get)
    }

    /// The command that makes the note as written: a new note's `text`, else a `modify` of what changed; none when there
    /// is nothing to make (a new note left empty, or one as it was).
    pub(crate) fn command(&self, m: &Model) -> Option<(&'static str, Value)> {
        let n = self.draft();
        if n.text.trim().is_empty() {
            return None;
        }
        let runs = serde_json::to_value(&n.runs).unwrap_or_default();
        let mut p = json!({"text": n.text, "at": [n.at.0, n.at.1], "type": n.type_name,
                           "override_format": n.override_format, "runs": runs, "leader_kind": n.leader_kind.name()});
        // What a plain note has none of goes unsaid.
        p["paragraphs"] = serde_json::to_value(&n.paragraphs).unwrap_or_default();
        for (key, x) in [("width", n.width), ("column_height", n.column_height)] {
            if x.is_some() || self.id.is_some() {
                p[key] = json!(x);
            }
        }
        if let Some(l) = n.leader {
            p["leader"] = json!([l.0, l.1]);
        }
        match self.id {
            None => {
                p["view"] = json!(self.view);
                Some(("text", p))
            }
            Some(id) => {
                let was = match m.elements.get(id) {
                    Some(Element::Text(was)) => was,
                    _ => return None,
                };
                (*was != n).then(|| {
                    p["id"] = json!(id);
                    ("modify", p)
                })
            }
        }
    }
}

impl BimApp {
    /// Note `n` laid out, kept while it and its type are as they were: a view asks for the same one frame after frame.
    fn note_laid(&mut self, m: &Model, n: &Note) -> Arc<Layout> {
        let kind = m.text_types.get(&flow::story(m, n).type_name).cloned().unwrap_or_default();
        // A run's layouts the core keeps.
        if n.linked() {
            return flow::layout(m, n);
        }
        if let Some(i) = self.note_layouts.iter().position(|(was, t, _)| was == n && *t == kind) {
            self.note_layouts[..=i].rotate_right(1);
            if let Some((_, _, l)) = self.note_layouts.first() {
                return Arc::clone(l);
            }
        }
        let l = Arc::new(render::note_layout(m, n));
        // The note, and as a drag is making it.
        self.note_layouts.truncate(1);
        self.note_layouts.insert(0, (n.clone(), kind, Arc::clone(&l)));
        l
    }

    /// The project with the note being written as it stands, and that note as it is shown where it is written: itself, or the
    /// one that carries its text on. The project is the session's but for a run of notes, and kept while nothing changes.
    fn note_written(&mut self) -> Option<(Arc<Model>, Note)> {
        let e = self.note_edit.as_ref()?;
        let (draft, id, place) = (e.draft(), e.id, e.place);
        let now = &self.session.model;
        let Some(id) = id.filter(|_| draft.linked()) else { return Some((Arc::clone(now), draft)) };
        let kept = self.note_model.as_ref().filter(|(of, n, _)| Arc::ptr_eq(of, now) && *n == draft).map(|(_, _, m)| Arc::clone(m));
        let m = kept.unwrap_or_else(|| flow::with(now, id, &draft));
        self.note_model = Some((Arc::clone(now), draft.clone(), Arc::clone(&m)));
        let shown = match place.and_then(|p| m.elements.get(p)) {
            Some(Element::Text(n)) => n.clone(),
            _ => draft,
        };
        Some((m, shown))
    }

    /// The note being written followed to where its caret is, when the text has moved it into another note of the run: there
    /// where that is in the same view, else the status bar says where.
    fn follow_caret(&mut self) {
        let Some((m, shown)) = self.note_written() else { return };
        if !shown.linked() {
            return;
        }
        let l = self.note_laid(&m, &shown);
        let Some(e) = self.note_edit.as_mut() else { return };
        let Some(head) = e.id else { return };
        if e.caret >= l.from && l.next.is_none_or(|n| e.caret < n) {
            return;
        }
        let holds = |id: &Id| match m.elements.get(*id) {
            Some(Element::Text(n)) => {
                let l = flow::layout(&m, n);
                (e.caret >= l.from && l.next.is_none_or(|x| e.caret < x)).then(|| (*id, m.elements.id(n.view)))
            }
            _ => None,
        };
        let Some((id, view)) = flow::run_of(&m, head).iter().find_map(holds) else { return };
        if view == Some(e.view) {
            e.place = (id != head).then_some(id);
        } else if let Some(v) = view {
            let text = tf("The text goes on in {}", &[m.view_name(v).unwrap_or_default()]);
            self.status = Status { text, error: false, folders: Vec::new() };
        }
    }

    /// Continue in Another Note: the next click, in this view or another, places the note that carries note `id`'s text on.
    pub(crate) fn continue_note(&mut self, id: Id) {
        self.finish_note();
        self.set_tool(crate::Tool::Text);
        self.note_after = Some(id);
        self.status = Status {
            text: t("Click where the text goes on: in this view, or open another sheet or view first. Esc cancels.").into(),
            error: false,
            folders: Vec::new(),
        };
    }

    /// The click of Continue in Another Note, in view `view` at `at`. The note placed is selected, its grips ready.
    pub(crate) fn place_continued(&mut self, after: Id, view: Id, at: P2) {
        let made = self.run("text", json!({"continues": after, "view": view, "at": [at.0, at.1]}));
        if let Some(id) = made.and_then(|v| v["id"].as_u64()) {
            self.set_tool(crate::Tool::Modify);
            self.selection = vec![id];
        } else {
            self.note_after = Some(after);
        }
    }

    /// The text type the Text tool writes in: the one picked in the Type Selector, while the project has it, else 2.5mm.
    pub(crate) fn note_type(&self) -> String {
        let m = &self.session.model;
        match self.types.get("text") {
            Some(t) if m.text_types.contains_key(t) => t.clone(),
            _ => m.default_type("text").unwrap_or_default().to_string(),
        }
    }

    /// A new note opened for writing in view `view` at `at`.
    pub(crate) fn start_note(&mut self, view: Id, at: P2) {
        self.finish_note();
        let mut e = NoteEdit::new(&self.session.model, view, at, self.note_type());
        // A note placed with a leader keeps the kind the Options Bar showed; one without says nothing about a leader.
        if self.note_leader {
            e.note.leader_kind = self.note_leader_kind;
        }
        self.note_edit = Some(e);
        // The click that opens this one finished another as it was pressed: when the view hides that, it is the news, and stays.
        if self.status.text == t(crate::ANNOTATION_HIDDEN) {
            return;
        }
        self.status = Status {
            text: t("Type the note: Shift+Enter breaks the line, Enter or a click outside it finishes.").into(),
            error: false,
            folders: Vec::new(),
        };
    }

    /// Note `id` opened for rewriting where it is.
    pub(crate) fn edit_note(&mut self, id: Id) {
        self.finish_note();
        self.note_edit = NoteEdit::of(&self.session.model, id);
        if let Some(e) = &self.note_edit {
            let id = e.place.unwrap_or(id);
            let listed = e.paras.iter().any(|f| f.list.is_some());
            self.selection = vec![id];
            if listed {
                self.list_hint();
            }
        }
    }

    /// What the keys do in a list, in the status bar.
    fn list_hint(&mut self) {
        self.status = Status {
            text: t("In a list, Enter starts the next item and ends the list on an empty one; Tab and Shift+Tab change the level. A click outside finishes.").into(),
            error: false,
            folders: Vec::new(),
        };
    }

    /// The note being written made, and the editor closed. A new note stays selected; the Text tool stays on for the next.
    pub(crate) fn finish_note(&mut self) {
        let Some(e) = self.note_edit.take() else { return };
        let Some((id, params)) = e.command(&self.session.model) else { return };
        if let Some(made) = self.run(id, params)
            && let Some(new) = made["id"].as_u64().filter(|_| e.id.is_none())
        {
            self.selection = vec![new];
        }
    }

    /// Whether a note is being written in view `view`.
    pub(crate) fn writing_in(&self, view: Id) -> bool {
        self.note_edit.as_ref().is_some_and(|e| e.view == view)
    }

    /// The note being written's id while it is drawn: its own, or the one it will have.
    pub(crate) fn writing(&self) -> Option<Id> {
        self.note_edit.as_ref().map(|e| e.place.or(e.id).unwrap_or(self.session.model.next_id))
    }

    /// The type a note being written is lettered in.
    fn edited_type(&self, e: &NoteEdit) -> TextType {
        self.session.model.text_types.get(&e.note.type_name).cloned().unwrap_or_default()
    }

    /// The keys while a note is being written: typing, the caret, the selection, the clipboard, its formatting, and
    /// finishing. They are the editor's alone.
    pub(crate) fn note_keys(&mut self, ctx: &Context) {
        let Some((m, shown)) = self.note_written() else { return };
        let layout = self.note_laid(&m, &shown);
        let Some(mut e) = self.note_edit.take() else { return };
        let base = self.edited_type(&e).style();
        // Esc closes a menu that is open, such as the lists', before it finishes the note.
        let menu = egui::Popup::is_any_open(ctx);
        let events = ctx.input_mut(|i| {
            let (mine, rest): (Vec<Event>, Vec<Event>) = std::mem::take(&mut i.events).into_iter().partition(|ev| {
                !(menu && matches!(ev, Event::Key { key: Key::Escape, .. }))
                    && matches!(ev, Event::Text(_) | Event::Key { .. } | Event::Copy | Event::Cut | Event::Paste(_))
            });
            i.events = rest;
            mine
        });
        // Tab is the note's: it doesn't take the keyboard to the window's first button, which the next Enter would press.
        if events.iter().any(|ev| matches!(ev, Event::Key { key: Key::Tab, .. })) {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        let typed = !events.is_empty();
        let mut finish = false;
        let (mut hint, mut came) = (None, None);
        for ev in events {
            match ev {
                Event::Text(s) => e.insert(&s),
                Event::Paste(s) => {
                    let p = pasted(&s, (self.note_clipboard)(true));
                    let lettered = p.lettered() && !e.note.override_format;
                    if !e.insert_pasted(&p) {
                        hint = Some(t("The note is full: the end of what was pasted was left out."));
                    } else if lettered {
                        came = Some(t(
                            "Pasted with its bold, italic and underline: Override Formatting is on. Ctrl+Shift+V pastes the text alone.",
                        ));
                    } else if !p.is_plain() {
                        came = Some(t("Pasted with its lists and indents. Ctrl+Shift+V pastes the text alone."));
                    }
                }
                Event::Copy => ctx.copy_text(e.selected()),
                Event::Cut => {
                    ctx.copy_text(e.selected());
                    e.erase(false);
                }
                Event::Key { key, pressed: true, modifiers, .. } => {
                    let (shift, command) = (modifiers.shift, modifiers.command);
                    match key {
                        Key::Enter if shift => e.insert("\n"),
                        Key::Enter if !command && e.next_item() => {}
                        Key::Enter | Key::Escape => finish = true,
                        Key::Backspace if e.unlist() => {}
                        Key::Backspace => e.erase(false),
                        Key::Delete => e.erase(true),
                        Key::ArrowLeft => e.step(false, shift),
                        Key::ArrowRight => e.step(true, shift),
                        Key::ArrowUp => e.line_step(&layout, false, shift),
                        Key::ArrowDown => e.line_step(&layout, true, shift),
                        Key::Home => e.line_end(&layout, false, shift),
                        Key::End => e.line_end(&layout, true, shift),
                        Key::Tab if e.tab(shift) => {}
                        Key::Tab => e.insert("\t"),
                        // The text alone, as it is.
                        Key::V if command && shift => {
                            if let Some(s) = (self.note_clipboard)(false) {
                                e.insert(&s);
                            }
                        }
                        Key::A if command => e.select_all(),
                        Key::B | Key::I | Key::U if command => {
                            let which = match key {
                                Key::B => Which::Bold,
                                Key::I => Which::Italic,
                                _ => Which::Underline,
                            };
                            if e.note.override_format {
                                e.toggle(base, which);
                            } else {
                                hint = Some(t("Check Override Formatting in the Options Bar to make a part bold, italic or underlined."));
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        self.note_edit = Some(e);
        if typed {
            self.follow_caret();
        }
        if let Some(h) = hint {
            self.status = Status { text: h.into(), error: true, folders: Vec::new() };
        } else if let Some(h) = came {
            self.status = Status { text: h.into(), error: false, folders: Vec::new() };
        }
        if finish {
            self.finish_note();
        }
    }

    /// The note being written in view `view`, over drawing `d` shown at `at` in `p`: the note as it will be, its selection
    /// and caret, and what the pointer does to them. A press outside it finishes it.
    pub(crate) fn note_canvas(&mut self, ui: &Ui, response: &Response, p: &egui::Painter, at: Place, d: &Drawing) {
        let Some(id) = self.writing() else { return };
        let Some((model, draft)) = self.note_written() else { return };
        let shown = render::sketch(&model, d.view, id, &Element::Text(draft.clone()));
        paint(p, Place { hide: None, ..at }, &shown, &[], None, self.thin, &[]);
        let frame = shown.note_frame(&draft);
        let layout = self.note_laid(&model, &draft);
        let Some(e) = self.note_edit.as_mut() else { return };
        let pal = note_pal(&model, e.view);
        let screen = |q: (f64, f64)| at.pos(frame.px(q));
        // Its box, a dashed frame round what it says.
        let [l, top, r, b] = layout.frame(0.5 * layout.size);
        let corners: Vec<Pos2> = [(l, top), (r, top), (r, b), (l, b), (l, top)].into_iter().map(screen).collect();
        p.extend(Shape::dashed_line(&corners, Stroke::new(1.0, pal.accent), 4.0, 3.0));
        let (a, z) = e.range();
        for [x0, y0, x1, y1] in layout.boxes(a, z) {
            let quad = vec![screen((x0, y0)), screen((x1, y0)), screen((x1, y1)), screen((x0, y1))];
            p.add(Shape::convex_polygon(quad, pal.accent.gamma_multiply(0.3), Stroke::NONE));
        }
        // One that carries on from another is written there; its own width and height wait until it is only selected.
        let grips = if e.place.is_some() { Vec::new() } else { Grip::of(&draft, &layout) };
        for g in &grips {
            grip_square(p, pal, screen(g.place(&draft, &layout)), e.grip == Some(*g));
        }
        if e.caret >= layout.from && layout.next.is_none_or(|n| e.caret < n) {
            let (x, y0, y1) = layout.caret(e.caret);
            p.line_segment([screen((x, y0)), screen((x, y1))], Stroke::new(1.5, pal.accent));
        }
        // The pointer: a press in it puts the caret (Shift: takes the selection to it), a drag selects, a double click
        // takes a word; a press outside it finishes it.
        let inside = |q: (f64, f64)| q.0 >= l && q.0 <= r && q.1 >= top && q.1 <= b;
        let (pressed, down, double, shift, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.button_double_clicked(PointerButton::Primary),
                i.modifiers.shift,
                i.pointer.interact_pos(),
            )
        });
        let local = pos.map(|q| frame.mm(((q.x - at.origin.x) / at.k, (q.y - at.origin.y) / at.k)));
        if pressed
            && response.hovered()
            && let Some(q) = pos
        {
            e.grip = grips.into_iter().find(|g| screen(g.place(&draft, &layout)).distance(q) <= REACH);
        }
        if let Some(g) = e.grip {
            match local.filter(|_| down) {
                Some(q) => g.pull(&mut e.note, &layout, q, model.units),
                None => e.grip = None,
            }
            return;
        }
        match local {
            Some(q) if pressed && response.hovered() && inside(q) => {
                e.put(layout.index_at(q), shift);
                e.drag = true;
            }
            Some(_) if pressed && response.hovered() => {
                self.finish_note();
                return;
            }
            Some(q) if e.drag && down => e.put(layout.index_at(q), true),
            _ => e.drag = false,
        }
        if double && local.is_some_and(inside) {
            e.select_word(e.caret);
        }
    }

    /// The Options Bar while a note is being written: Finish, its type, Override Formatting, B, I and U, and its lists.
    pub(crate) fn note_options(&mut self, ui: &mut Ui) {
        let names: Vec<String> = self.session.model.text_types.keys().cloned().collect();
        let Some(mut e) = self.note_edit.take() else { return };
        let base = self.edited_type(&e).style();
        // First, so that it neither moves nor wraps away.
        let finish = ui.button(t("Finish")).clicked();
        ui.separator();
        let l = ui.label(t("Type:"));
        ComboBox::from_id_salt("note-type")
            .selected_text(&e.note.type_name)
            .show_ui(ui, |ui| {
                for n in &names {
                    ui.selectable_value(&mut e.note.type_name, n.clone(), n);
                }
            })
            .response
            .labelled_by(l.id);
        ui.checkbox(&mut e.note.override_format, t("Override Formatting"));
        // A note that has a leader may have it run a different way, as Revit's Properties does.
        if e.note.leader.is_some() {
            leader_type(ui, &mut e.note.leader_kind);
        }
        let fmt = e.note.override_format;
        for (which, label, tip) in [
            (Which::Bold, "B", msg!("Bold (Ctrl+B)")),
            (Which::Italic, "I", msg!("Italic (Ctrl+I)")),
            (Which::Underline, "U", msg!("Underline (Ctrl+U)")),
        ] {
            let mut text = RichText::new(label).strong();
            text = match which {
                Which::Bold => text,
                Which::Italic => text.italics(),
                Which::Underline => text.underline(),
            };
            let on = e.all(base, which);
            let r = ui.add_enabled(fmt, Button::new(text).selected(on).min_size(vec2(24.0, 22.0))).on_hover_text(t(tip));
            if r.clicked() {
                e.toggle(base, which);
            }
        }
        let units = self.session.model.units;
        if list_options(ui, &mut e, units) {
            self.list_hint();
        }
        self.note_edit = Some(e);
        if finish {
            self.finish_note();
        }
    }
}

/// The Options Bar's paragraph controls while a note is written: the list its picked paragraphs are in, their level, and
/// their hanging indent. Whether a list was picked.
fn list_options(ui: &mut Ui, e: &mut NoteEdit, units: bimcraft_core::units::Units) -> bool {
    let f = e.paragraph();
    let mut listed = false;
    let name = |l: Option<List>| match l {
        None => t("None").to_string(),
        Some(List::Bullet) => format!("•  {}", t("Bullets")),
        Some(l) => format!("{} {} {}", l.mark(1), l.mark(2), l.mark(3)),
    };
    let r = ComboBox::from_id_salt("note-list")
        .selected_text(tf("List: {}", &[&name(f.list)]))
        .width(110.0)
        .height(320.0)
        .show_ui(ui, |ui| {
            for list in std::iter::once(None).chain(List::ALL.map(Some)) {
                if ui.selectable_label(f.list == list, name(list)).clicked() {
                    e.set_list(list);
                    listed |= list.is_some();
                }
            }
            ui.separator();
            let numbered = !matches!(f.list, None | Some(List::Bullet));
            ui.add_enabled_ui(numbered, |ui| {
                if ui.selectable_label(f.start == Some(1), t("Start at 1")).clicked() {
                    e.number_from(false);
                }
                if ui.selectable_label(f.resume, t("Continue Numbering")).clicked() {
                    e.number_from(true);
                }
            });
        })
        .response;
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, t("List")));
    for (deeper, icon, name, tip) in [
        (false, Icon::DecreaseIndent, msg!("Decrease Indent"), msg!("Decrease Indent (Shift+Tab)")),
        (true, Icon::IncreaseIndent, msg!("Increase Indent"), msg!("Increase Indent (Tab, in a list)")),
    ] {
        let can = if deeper { f.level < MAX_LEVEL } else { f.level > 0 };
        let r = ui.add_enabled(can, Button::new("").min_size(vec2(24.0, 22.0))).on_hover_text(t(tip));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can, t(name)));
        let ink = if can { ui.visuals().text_color() } else { ui.visuals().weak_text_color() };
        crate::icons::paint(ui.painter(), icon, egui::Rect::from_center_size(r.rect.center(), vec2(16.0, 16.0)), ink);
        if r.clicked() {
            e.indent(deeper);
        }
    }
    // One widget with its name in it, so that the bar never wraps between them.
    let mut by = f.hanging.unwrap_or(0.0);
    let field = egui::DragValue::new(&mut by).range(0.0..=paragraphs::MAX_HANGING).speed(0.2).max_decimals(2);
    let r = ui.add(crate::textformat::on_paper(field, units).prefix(format!("{} ", t("Hanging:")))).on_hover_text(t(
        "Hanging indent: how much further in the other lines start than the first; a tab in the first line reaches there. 0: automatic",
    ));
    if r.changed() {
        e.hang(by);
    }
    listed
}

/// How near a press must be to a grip, screen points.
const REACH: f32 = 8.0;

/// A grip of a note's frame: its right side's, how wide its columns are; its foot's, how high they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grip {
    Width,
    Height,
}

impl Grip {
    /// Those note `n` laid out as `l` has: a note of one column is as high as what it says, unless it carries on in another.
    pub(crate) fn of(n: &Note, l: &Layout) -> Vec<Grip> {
        if l.columns > 1 || n.linked() { vec![Grip::Width, Grip::Height] } else { vec![Grip::Width] }
    }

    /// Where it stands on note `n` laid out as `l`, in the layout's mm: the foot's at the height the note says its columns
    /// are, though the last runs on past it.
    pub(crate) fn place(self, n: &Note, l: &Layout) -> (f64, f64) {
        let [_, top, right, bottom] = l.frame(0.5 * l.size);
        match self {
            Grip::Width => (right, (top + bottom) / 2.0),
            Grip::Height => (l.column_width.map_or(right, |w| w / 2.0), n.column_height.map_or(bottom, |h| h + 0.5 * l.size)),
        }
    }

    /// What a hover over it says.
    fn tip(self) -> &'static str {
        match self {
            Grip::Width => t("Drag to set the column width"),
            Grip::Height => t("Drag to set the column height"),
        }
    }

    /// Note `n`, laid out as `l`, with this grip pulled to `to`: to the half millimetre, or the 1/16" in feet or inches.
    pub(crate) fn pull(self, n: &mut Note, l: &Layout, to: (f64, f64), units: Units) {
        let step = if units.imperial() { 25.4 / 16.0 } else { 0.5 };
        let snap = |x: f64| (x / step).round() * step;
        let columns = f64::from(l.columns.max(1));
        match self {
            Grip::Width => {
                let each = (to.0 - 0.5 * l.size - l.column_gap * (columns - 1.0)) / columns;
                n.width = Some(snap(each).clamp((2.0 * l.size).max(1.0), *paragraphs::COLUMN_RANGE.end()));
            }
            Grip::Height => {
                n.column_height = Some(snap(to.1 - 0.5 * l.size).clamp((2.0 * l.size).max(1.0), *paragraphs::COLUMN_RANGE.end()));
            }
        }
    }
}

/// A grip painted at `at`.
/// The system clipboard's text, or with `html` what a word processor put there beside it, its lists and lettering.
pub(crate) fn system_clipboard(html: bool) -> Option<String> {
    let mut c = arboard::Clipboard::new().ok()?;
    let read = if html { c.get().html() } else { c.get_text() };
    read.ok().filter(|s| !s.trim().is_empty())
}

/// Text `s` pasted, as the `html` that came with it sets it where that says the same, else as its own numbers do.
fn pasted(s: &str, html: Option<String>) -> Pasted {
    let letters = |s: &str| s.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).take(40).collect::<String>();
    let rich = html.and_then(|h| paste::from_html(&h)).filter(|p| !p.is_plain());
    // The clipboard may have changed since: what is pasted is what was asked for. Its first number may be a letter.
    let same = |p: &Pasted| {
        let line = p.text.lines().find(|l| l.chars().any(char::is_alphabetic)).unwrap_or_default();
        letters(s).contains(&letters(line).chars().take(20).collect::<String>())
    };
    rich.filter(same).unwrap_or_else(|| paste::from_text(s))
}

fn grip_square(p: &egui::Painter, pal: &Palette, at: Pos2, held: bool) {
    let r = egui::Rect::from_center_size(at, vec2(9.0, 9.0));
    p.rect_filled(r, 1.0, if held { pal.accent } else { pal.surface });
    p.rect_stroke(r, 1.0, Stroke::new(1.5, pal.accent), egui::StrokeKind::Middle);
}

/// The colours a note's frame and grips are drawn in: on a sheet, its paper's.
fn note_pal(m: &Model, view: Id) -> &'static Palette {
    lit_pal(m.sheet(view).is_some())
}

/// An arrow from where one note's text leaves to just short of the next note's corner, `to`.
fn run_arrow(p: &egui::Painter, from: Pos2, to: Pos2, ink: egui::Color32) {
    let along = to - from;
    if along.length() < 16.0 {
        return;
    }
    let u = along.normalized();
    let (tip, side) = (to - 6.0 * u, 3.5 * u.rot90());
    let back = tip - 9.0 * u;
    p.line_segment([from, back], Stroke::new(1.0, ink));
    p.add(Shape::convex_polygon(vec![tip, back + side, back - side], ink, Stroke::NONE));
}

impl BimApp {
    /// The run of selected note `id` in view `view`: a frame round each note of it there, one with nothing left to show too, the
    /// others' grey, and an arrow from the foot of each, where its text leaves, to the top of the next.
    fn note_run(&mut self, p: &egui::Painter, at: Place, d: &Drawing, m: &Model, id: Id, view: Id) {
        let pal = note_pal(m, view);
        let mut last: Option<Pos2> = None;
        for part in flow::run_of(m, id) {
            let Some(Element::Text(n)) = m.elements.get(part) else { continue };
            if !m.same(n.view, view) {
                last = None;
                continue;
            }
            let l = self.note_laid(m, n);
            let frame = d.note_frame(n);
            let screen = |q: (f64, f64)| at.pos(frame.px(q));
            let [x0, y0, x1, y1] = l.frame(0.5 * l.size);
            let corners: Vec<Pos2> = [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)].into_iter().map(screen).collect();
            let ink = if part == id { pal.accent } else { pal.muted.gamma_multiply(0.5) };
            p.extend(Shape::dashed_line(&corners, Stroke::new(1.0, ink), 4.0, 3.0));
            if let Some(from) = last {
                run_arrow(p, from, screen((x0, y0)), pal.muted);
            }
            let left = l.column_left(l.lines.last().map_or(0, |l| l.column));
            last = Some(screen((left + 0.5 * l.column_width.unwrap_or(l.width), y1)) + vec2(0.0, 4.0));
        }
    }

    /// The Options Bar with a note selected: Continue in Another Note, and which of its run it is.
    pub(crate) fn note_selected_options(&mut self, ui: &mut Ui) {
        let &[id] = self.selection.as_slice() else { return };
        if !is_note(&self.session.model, id) {
            return;
        }
        let run = flow::run_of(&self.session.model, id);
        if run.len() > 1
            && let Some(i) = run.iter().position(|x| *x == id)
        {
            ui.label(RichText::new(tf("Note {} of {}", &[&(i + 1).to_string(), &run.len().to_string()])).color(pal().muted))
                .on_hover_text(t("The frames and arrows round these notes are on the screen only and never print"));
            let tip = t("Take this note away; the one before it shows its text again");
            if i > 0 && ui.button(t("Join with Previous Note")).on_hover_text(tip).clicked() {
                if self.run("delete", json!({"ids": [id]})).is_some() {
                    // It may be on another sheet: where the text is now is what's shown.
                    let to = run[i - 1];
                    let m = &self.session.model;
                    let on = m.elements.get(to).and_then(|e| m.annotation_plan(e)).and_then(|v| m.elements.id(v));
                    if let Some(view) = on.filter(|v| self.text_view() != Some(*v)) {
                        self.show_text(to, view);
                    }
                    self.selection = vec![to];
                }
                return;
            }
        }
        // One that shows nothing can't be seen or picked.
        let empty: Vec<Id> = run
            .iter()
            .copied()
            .filter(|x| matches!(self.session.model.elements.get(*x), Some(Element::Text(n)) if n.linked() && flow::layout(&self.session.model, n).lines.is_empty()))
            .collect();
        if !empty.is_empty() {
            let tip = t("Delete the notes of these that have nothing left to show");
            if ui.button(t("Remove Empty Notes")).on_hover_text(tip).clicked() {
                self.selection.retain(|x| !empty.contains(x));
                if self.selection.is_empty() {
                    self.selection.extend(run.first());
                }
                self.run("delete", json!({"ids": empty}));
                return;
            }
        }
        let tip = t("Place a note that shows what this one has no room for, here or on another sheet; the numbering goes on");
        if ui.button(t("Continue in Another Note")).on_hover_text(tip).clicked() {
            self.continue_note(id);
        }
    }

    /// A drag that begins on a grip of the selected note, where the view's last picture had it, takes hold of it. Called before
    /// the view's other drags, which wait while `note_grip` is held.
    pub(crate) fn note_grip_press(&mut self, ui: &Ui, response: &Response) {
        if response.drag_started_by(PointerButton::Primary)
            && self.tool == crate::Tool::Modify
            && self.note_edit.is_none()
            && let Some(o) = ui.input(|i| i.pointer.press_origin())
        {
            self.note_grip = self.note_grips_at.iter().find(|(_, at)| at.distance(o) <= REACH).map(|(g, _)| *g);
        }
    }

    /// The grips of the note selected alone in view `view` with Modify, over drawing `d` shown at `at`: a drag of one sets its
    /// column width or height, drawn as it will be, and is one `modify` on release.
    pub(crate) fn note_grips(&mut self, ui: &Ui, response: &Response, p: &egui::Painter, at: Place, d: &Drawing, view: Id) {
        self.note_grips_at.clear();
        let model = std::sync::Arc::clone(&self.session.model);
        let one = match (self.selection.as_slice(), &self.tool) {
            (&[id], crate::Tool::Modify) if self.note_edit.is_none() => match model.elements.get(id) {
                Some(Element::Text(n)) if model.same(n.view, view) => Some((id, n)),
                _ => None,
            },
            _ => None,
        };
        let Some((id, n)) = one else {
            self.note_grip = None;
            return;
        };
        let frame = d.note_frame(n);
        let pal = note_pal(&model, view);
        let layout = self.note_laid(&model, n);
        let screen = |q: (f64, f64)| at.pos(frame.px(q));
        if n.linked() {
            self.note_run(p, at, d, &model, id, view);
        }
        self.note_grips_at = Grip::of(n, &layout).into_iter().map(|g| (g, screen(g.place(n, &layout)))).collect();
        let pointer = ui.input(|i| i.pointer.latest_pos()).map(|q| frame.mm(((q.x - at.origin.x) / at.k, (q.y - at.origin.y) / at.k)));
        let (Some(g), Some(to)) = (self.note_grip, pointer) else {
            let hover = ui.input(|i| i.pointer.hover_pos()).filter(|_| response.hovered());
            for (g, at) in &self.note_grips_at {
                grip_square(p, pal, *at, false);
                if hover.is_some_and(|q| q.distance(*at) <= REACH) {
                    response.clone().on_hover_text_at_pointer(g.tip());
                }
            }
            return;
        };
        let mut pulled = n.clone();
        g.pull(&mut pulled, &layout, to, model.units);
        if response.drag_stopped() {
            self.note_grip = None;
            if pulled != *n {
                self.run("modify", json!({"id": id, "width": pulled.width, "column_height": pulled.column_height}));
            }
            return;
        }
        if !response.dragged() {
            self.note_grip = None;
            return;
        }
        let model = flow::with(&model, id, &pulled);
        let shown = render::sketch(&model, d.view, id, &Element::Text(pulled.clone()));
        paint(p, Place { hide: None, ..at }, &shown, &[], None, self.thin, &[]);
        let now = self.note_laid(&model, &pulled);
        let [l, top, r, b] = now.frame(0.5 * now.size);
        let corners: Vec<Pos2> = [(l, top), (r, top), (r, b), (l, b), (l, top)].into_iter().map(screen).collect();
        p.extend(Shape::dashed_line(&corners, Stroke::new(1.0, pal.accent), 4.0, 3.0));
        for g2 in Grip::of(&pulled, &now) {
            grip_square(p, pal, screen(g2.place(&pulled, &now)), g2 == g);
        }
    }
}

/// The Options Bar's Leader Type, for a note's leader: Straight, Two Segment or Curved.
pub(crate) fn leader_type(ui: &mut Ui, kind: &mut LeaderKind) {
    ui.label(t("Leader Type:"));
    for (k, label) in
        [(LeaderKind::Straight, msg!("Straight")), (LeaderKind::TwoSegment, msg!("Two Segment")), (LeaderKind::Curved, msg!("Curved"))]
    {
        if ui.selectable_label(*kind == k, t(label)).clicked() {
            *kind = k;
        }
    }
}

/// Text Type Properties: one text type's font, size, lettering and border, Duplicate, and OK, Cancel and Apply. OK puts
/// the notes it opened for on the type shown. Opened from a family document (`family`), it is the same dialog on that
/// family's own text types: what it changes is the document's draft, and OK puts the texts and labels it opened for on the
/// type shown.
/// What Text Type Properties changes: the notes it was opened for (on OK they take the type shown).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TextTypeTargets {
    Notes(Vec<Id>),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextTypeDialog {
    name: String,
    t: TextType,
    targets: TextTypeTargets,
    /// The family document it edits the text types of, and the symbols it opened for, by their place; none, the project's.
    family: Option<(crate::editor::tabs::DocId, Vec<usize>)>,
    naming: Naming,
    error: Option<String>,
    /// What the font list is narrowed to, typed: a system has hundreds.
    find: String,
}

impl TextTypeDialog {
    pub(crate) fn new(m: &Model, name: String, elements: Vec<Id>) -> TextTypeDialog {
        let t = m.text_types.get(&name).cloned().unwrap_or_default();
        TextTypeDialog {
            name,
            t,
            targets: TextTypeTargets::Notes(elements),
            family: None,
            naming: Naming::None,
            error: None,
            find: String::new(),
        }
    }

    /// The dialog on a family document's own text type `name` (of `types`, its draft's), for its symbols `symbols`.
    pub(crate) fn family(
        doc: crate::editor::tabs::DocId,
        types: &std::collections::BTreeMap<String, TextType>,
        name: String,
        symbols: Vec<usize>,
    ) -> TextTypeDialog {
        let t = types.get(&name).cloned().unwrap_or_default();
        TextTypeDialog {
            name,
            t,
            targets: TextTypeTargets::Notes(Vec::new()),
            family: Some((doc, symbols)),
            naming: Naming::None,
            error: None,
            find: String::new(),
        }
    }

    /// The family document it edits the text types of, if it does.
    #[cfg(test)]
    pub(crate) fn family_doc(&self) -> Option<crate::editor::tabs::DocId> {
        self.family.as_ref().map(|(doc, _)| *doc)
    }

    /// What stopped OK, Apply, Duplicate or Rename, if anything did.
    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The `text_type` command for the type as typed, under `name` (from the one shown, for a duplicate).
    fn params(&self, name: &str) -> Value {
        let like = (name != self.name).then_some(self.name.as_str());
        crate::textformat::type_params(name, like, &self.t)
    }
}

impl BimApp {
    /// Text Type Properties, while it's open.
    pub(crate) fn text_type_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.text_type_dialog.take() else { return };
        let model = std::sync::Arc::clone(&self.session.model);
        // A family document's own text types; it closes with the document.
        let family = d.family.clone();
        let names: Vec<String> = match &family {
            Some((doc, _)) => match self.family_of(*doc) {
                Some(ed) => ed.text_types.keys().cloned().collect(),
                None => return,
            },
            None => model.text_types.keys().cloned().collect(),
        };
        let locked = family.is_none() && model.standard_locked();
        let fonts = text::families();
        let (mut ok, mut cancel, mut apply, mut asked) = (false, false, false, None);
        let mut duplicate = false;
        let r = Modal::new(UiId::unique("text-type-properties"), t("Type Properties"))
            .icon(crate::icons::Icon::TypeProperties)
            .width(crate::typeprops::WIDTH)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    if locked {
                        ui.label(egui::RichText::new(t("Built-in — read-only")).strong());
                        ui.label(t("The built-in standard owns this type: make your own copy of the standard to change it."));
                    }
                    asked = typeprops::head(
                        ui,
                        "text-type",
                        &tf("System Family: {}", &[t("Text")]),
                        &names,
                        &d.name,
                        &mut d.naming,
                        !locked,
                        !locked,
                    );
                    let below = typeprops::foot_height(ui, d.error.is_some());
                    ui.add_enabled_ui(!locked, |ui| {
                        typeprops::table(ui, "text-type", below, |tb| {
                            crate::textformat::text_format_controls(tb, &mut d.t, &fonts, &mut d.find, model.units);
                        });
                    });
                    typeprops::error(ui, d.error.as_deref());
                });
                crate::popup::footer(ui, |ui| {
                    if locked {
                        duplicate = ui.button(t("Duplicate Standard…")).clicked();
                    }
                    (ok, cancel, apply) = typeprops::foot(ui);
                });
            });
        let close = cancel || r.should_close();
        if let Some((doc, symbols)) = family {
            if !close {
                self.family_text_type(&mut d, doc, &symbols, asked, ok, apply);
            }
            let open = !(close || (ok && d.error.is_none()));
            if let Some(ed) = self.family_of_mut(doc) {
                ed.text_type_open = open;
            }
            if open {
                self.text_type_dialog = Some(d);
            }
            return;
        }
        if close {
            return;
        }
        if duplicate {
            let p = crate::standards::duplicate_params(&self.session.model);
            if self.exec("custom_standard", &p).is_ok() {
                let targets = d.targets.clone();
                d = TextTypeDialog { targets, ..TextTypeDialog::new(&self.session.model, d.name.clone(), Vec::new()) };
            } else {
                d.error = Some(self.status.text.clone());
            }
        }
        match asked {
            Some(Head::Switch(name)) => {
                let targets = d.targets.clone();
                d = TextTypeDialog { targets, ..TextTypeDialog::new(&model, name, Vec::new()) };
            }
            Some(Head::Duplicate(name)) => match self.exec("text_type", &d.params(&name)) {
                Ok(_) => {
                    let targets = d.targets.clone();
                    d = TextTypeDialog { targets, ..TextTypeDialog::new(&self.session.model, name, Vec::new()) };
                }
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match self.exec("text_type", &json!({"name": d.name, "rename": to})) {
                Ok(_) => {
                    if self.types.get("text") == Some(&d.name) {
                        self.types.insert("text", to.clone());
                    }
                    // What was typed and not yet applied stays.
                    let typed = d.t.clone();
                    let targets = d.targets.clone();
                    d = TextTypeDialog { targets, ..TextTypeDialog::new(&self.session.model, to, Vec::new()) };
                    d.t = typed;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        if ok || apply {
            let changed = model.text_types.get(&d.name) != Some(&d.t);
            let mut commands: Vec<(&str, Value)> = Vec::new();
            if changed {
                commands.push(("text_type", d.params(&d.name)));
            }
            match &d.targets {
                TextTypeTargets::Notes(elements) => {
                    if ok {
                        let moved: Vec<Id> = elements
                            .iter()
                            .copied()
                            .filter(|id| matches!(self.session.model.elements.get(*id), Some(Element::Text(n)) if n.type_name != d.name))
                            .collect();
                        if !moved.is_empty() {
                            commands.push(("modify", json!({"ids": moved, "type": d.name})));
                        }
                    }
                }
            }
            let result = match commands.as_slice() {
                [] => Ok(Vec::new()),
                [one] => self.exec(one.0, &one.1).map(|v| vec![v]),
                many => self.exec_batch("Text Type", many),
            };
            match result {
                Ok(_) if ok => return,
                Ok(_) => d.error = None,
                Err(e) => d.error = Some(e),
            }
        }
        self.text_type_dialog = Some(d);
    }
}

impl BimApp {
    /// What Text Type Properties asked of family document `doc`'s own text types: shown, duplicated or renamed (`asked`),
    /// applied (`apply`), or applied and its `symbols` put on the type shown (`ok`). A change is the draft's, made a step
    /// of its history when the document's next frame sees it.
    fn family_text_type(
        &mut self,
        d: &mut TextTypeDialog,
        doc: crate::editor::tabs::DocId,
        symbols: &[usize],
        asked: Option<Head>,
        ok: bool,
        apply: bool,
    ) {
        let Some(ed) = self.family_of_mut(doc) else { return };
        let free = |ed: &crate::editor::FamilyEditor, name: &str| -> Result<String, String> {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > bimcraft_core::model::MAX_TEXT {
                return Err(t("A text type needs a name").to_string());
            }
            if ed.text_types.contains_key(name) {
                return Err(tf("There is a text type `{}` already", &[name]));
            }
            Ok(name.to_string())
        };
        match asked {
            Some(Head::Switch(name)) => {
                let typed = ed.text_types.get(&name).cloned().unwrap_or_default();
                (d.name, d.t, d.error) = (name, typed, None);
            }
            // The copy takes what is typed; the one it was copied from stays as it was.
            Some(Head::Duplicate(name)) => match free(ed, &name) {
                Ok(name) => {
                    ed.text_types.insert(name.clone(), d.t.clone());
                    (d.name, d.error) = (name, None);
                }
                Err(e) => d.error = Some(e),
            },
            Some(Head::Rename(to)) => match free(ed, &to) {
                Ok(to) => {
                    let was = std::mem::replace(&mut d.name, to.clone());
                    if let Some(typed) = ed.text_types.remove(&was) {
                        ed.text_types.insert(to.clone(), typed);
                    }
                    ed.rename_text_type(&was, &to);
                    d.error = None;
                }
                Err(e) => d.error = Some(e),
            },
            None => {}
        }
        if ok || apply {
            if let Err(e) = d.t.check_who(&tf("Text type `{}`", &[&d.name])) {
                d.error = Some(e);
                return;
            }
            ed.text_types.insert(d.name.clone(), d.t.clone());
            if ok {
                ed.put_on_text_type(symbols, &d.name);
            }
            ed.sized_by_text_types();
            d.error = None;
        }
    }
}

/// Whether element `id` of `m` is a note, which a double click edits.
pub(crate) fn is_note(m: &Model, id: Id) -> bool {
    matches!(m.elements.get(id), Some(Element::Text(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editing(text: &str) -> (Model, NoteEdit) {
        let m = Model::new("x");
        let mut e = NoteEdit::new(&m, 100_000, P2(0.0, 0.0), "2.5mm".into());
        e.insert(text);
        (m, e)
    }

    #[test]
    fn typing_erasing_and_moving_the_caret_work_on_characters_not_bytes() {
        let (_, mut e) = editing("őz");
        e.insert("\n");
        e.insert("Жx\u{7}");
        assert_eq!(e.text(), "őz\nЖx");
        e.erase(false);
        e.step(false, false);
        e.step(false, true);
        assert_eq!(e.selected(), "\n");
        e.erase(true);
        assert_eq!(e.text(), "őzЖ");
        e.select_all();
        e.insert("new");
        assert_eq!((e.text(), e.caret), ("new".to_string(), 3));
    }

    #[test]
    fn formatting_flips_the_selection_and_typing_takes_the_format_before_it() {
        let (m, mut e) = editing("plain words");
        e.note.override_format = true;
        (e.anchor, e.caret) = (0, 5);
        let base = Style::default();
        e.toggle(base, Which::Bold);
        assert!(e.all(base, Which::Bold));
        e.toggle(base, Which::Bold);
        assert!(!e.all(base, Which::Bold) && e.formats[0].bold == Some(false), "kept, as not bold, whatever the type");
        e.toggle(base, Which::Italic);
        e.put(5, false);
        e.insert("!");
        assert_eq!(e.formats[5].italic, Some(true));
        let (c, p) = e.command(&m).unwrap();
        assert_eq!(c, "text");
        assert_eq!(p["runs"][0]["to"], 6);
        // A note left empty makes nothing.
        let (m, e) = editing("  ");
        assert!(e.command(&m).is_none());
    }

    #[test]
    fn the_caret_goes_up_and_down_lines_and_to_their_ends() {
        let (m, mut e) = editing("abc\nde\nfghij");
        let t = m.text_types["2.5mm"].clone();
        let layout = text::layout(&t, &e.text(), &text::styles(&t, &e.text(), false, &[]));
        e.put(12, false);
        e.line_step(&layout, false, false);
        assert_eq!(e.caret, 6, "the end of a shorter line");
        e.line_end(&layout, false, true);
        assert_eq!(e.range(), (4, 6));
        e.line_step(&layout, true, false);
        e.line_step(&layout, true, false);
        assert_eq!(e.caret, 12, "down from the last line, its end");
        e.select_word(9);
        assert_eq!(e.selected(), "fghij");
    }
}
