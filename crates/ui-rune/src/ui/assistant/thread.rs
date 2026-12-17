//! The thread of a conversation: what the user wrote in a box, the model's reasoning folded apart from its answers, each tool call with its
//! result under it, a note, and the checklist the model is working through. It is drawn from what it is given and holds nothing of the
//! Assistant's (the unfolded lines and what a press on one does are the caller's), so Co-Work's shared chat draws with it too.

use std::collections::BTreeSet;

use bimcraft_assistant::{Line, Status, Todo, clip};
use rune::tok::Theme;
use rune::{Color, El, col, el, row, text};
use rune_kit::Kit;

use crate::app::App;
use crate::lang::t;

/// What a thread shows.
pub struct Thread<'a> {
    /// What its elements' keys begin with (`{key}-line-3`).
    pub key: &'static str,
    pub lines: &'a [Line],
    pub todos: &'a [Todo],
    /// A message is being worked on: the thread says so under its last line.
    pub busy: bool,
    /// The lines of thinking that are unfolded, and what a press on one does.
    pub open: &'a BTreeSet<usize>,
    pub fold: fn(&mut App, usize),
}

/// A round marker, drawn as a box with its corners taken off, since a font may lack the bullets and circles.
fn marker(color: Color) -> El {
    el().w(10.0).h(10.0).radius(5.0).fill(color)
}

/// One line of the conversation.
fn line(spec: &Thread, i: usize, l: &Line, th: &Theme, k: &Kit) -> El {
    let key = format!("{}-line-{i}", spec.key);
    let words = |s: &str, color: Color| text(s.to_string()).font(k.ty.ui).color(color).wrap().grow(1.0).min_w(0.0);
    match l {
        Line::You(said) => row()
            .key(key)
            .w_full()
            .gap(6.0)
            .padding(6.0)
            .radius(6.0)
            .fill(th.control_off)
            .items_start()
            .child(text("\u{203a}".to_string()).font(k.ty.ui).color(k.c.text_base))
            .child(words(said, k.c.text_base)),
        Line::Files(names) => {
            row().key(key).w_full().gap(6.0).children(names.iter().map(|n| text(format!("@{n}")).font(k.ty.mono).color(k.c.text_muted)))
        }
        Line::Thinks(said) => {
            let open = spec.open.contains(&i);
            let fold = spec.fold;
            let head = row()
                .key(format!("{key}-head"))
                .role("button")
                .label(t("Thinking").to_string())
                .focusable(true)
                .gap(4.0)
                .child(text(if open { "\u{25be}" } else { "\u{25b8}" }).font(k.ty.ui).color(k.c.text_muted))
                .child(text(t("Thinking").to_string()).font(k.ty.ui).color(k.c.text_muted))
                .on_press(move |s: &mut App| fold(s, i));
            let c = col().key(key).w_full().gap(2.0).child(head);
            if open { c.child(words(said, k.c.text_muted)) } else { c }
        }
        Line::Says(said) => row().key(key).w_full().gap(8.0).items_start().child(marker(th.text)).child(words(said, k.c.text_base)),
        Line::Used { name, args, result, error } => {
            let (dot, ink) = if *error { (k.c.danger.fg, k.c.danger.fg) } else { (th.text_secondary, k.c.text_muted) };
            let head = row()
                .w_full()
                .gap(8.0)
                .items_start()
                .child(marker(dot))
                .child(text(name.clone()).font(k.ty.ui).color(k.c.text_base))
                .child(text(clip(args, 120)).font(k.ty.mono).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0));
            col().key(key).w_full().gap(2.0).child(head).child(row().w_full().px(18.0).child(words(result, ink)))
        }
        Line::Note(said) => row().key(key).w_full().child(words(said, k.c.danger.fg)),
    }
}

/// The model's checklist: one step to a row, a marker before it that says where the step stands, in a bordered panel.
fn checklist(key: &str, todos: &[Todo], th: &Theme, k: &Kit) -> Option<El> {
    if todos.is_empty() {
        return None;
    }
    let steps = todos.iter().map(|todo| {
        let (mark, ink) = match todo.status {
            Status::Completed => (th.text_secondary, k.c.text_muted),
            Status::InProgress => (th.text, k.c.text_base),
            Status::Pending => (th.control_off, k.c.text_base),
        };
        row()
            .w_full()
            .gap(8.0)
            .items_start()
            .child(marker(mark))
            .child(text(todo.content.clone()).font(k.ty.mono).color(ink).wrap().grow(1.0).min_w(0.0))
    });
    Some(col().key(format!("{key}-todos")).w_full().gap(4.0).padding(10.0).radius(8.0).fill(th.card).children(steps))
}

/// The thread: its lines, the checklist, and a line that says the model is working while it is.
pub fn thread(spec: &Thread, th: &Theme, k: &Kit) -> El {
    let lines = spec.lines.iter().enumerate().map(|(i, l)| line(spec, i, l, th, k));
    let working =
        spec.busy.then(|| text(t("Working…").to_string()).key(format!("{}-working", spec.key)).font(k.ty.ui).color(k.c.text_muted));
    col().key(spec.key).w_full().gap(6.0).children(lines).children(checklist(spec.key, spec.todos, th, k)).children(working)
}
