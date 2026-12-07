//! A row of the family's Properties and the editor it takes: read-only text, a box committed with Enter, a tick, a list (opened in place,
//! under its row, so no popup is over the window), a button that opens a dialog, and at the row's end Revit's "=" (Associate Family
//! Parameter). A handler only calls a method of `App` (`app/family/props.rs`).

use rune::tok::{Theme, type_};
use rune::{El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Checkbox, Kit, TextInput};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::props::{Editor, Field, Row, Tie};
use crate::lang::tf;
use crate::ui::family::window::button;

/// The label's width, points.
const LABEL: f32 = 110.0;
/// How tall an open list grows before it scrolls, points.
const LIST: f32 = 220.0;

/// The row: its label, its editor, and its "=" when it has one.
pub fn row_of(doc: &FamilyDoc, r: &Row, th: &Theme, kit: &Kit) -> El {
    let value = match &r.editor {
        Editor::Read => text(r.shown.clone()).key(format!("fprop-value-{}", r.key)).font(type_::BODY).color(th.text_secondary).truncate(),
        Editor::Text(_) => field(doc, r, kit),
        Editor::Check(field, on) => {
            let (field, on) = (field.clone(), *on);
            Checkbox::new(on)
                .label(r.label.clone())
                .hide_label()
                .on_toggle(move |s: &mut App| {
                    s.family_prop_check(&field, !on);
                })
                .build(kit)
        }
        Editor::Choice(field, current, options) => list(doc, r, field, *current, options, th),
        Editor::Press(press) => {
            let press = *press;
            button(format!("fprop-press-{}", r.key), r.shown.clone(), false, th, move |s: &mut App, _: &mut Tx| {
                s.family_prop_press(press);
            })
        }
    };
    let mut line = row()
        .key(format!("fprop-{}", r.key))
        .gap(8.0)
        .center_y()
        .child(text(r.label.clone()).font(type_::LABEL).color(th.text_secondary).truncate().w(LABEL))
        .child(value.grow(1.0));
    if let Some(tie) = &r.tie {
        line = line.child(equals(r, tie, th));
    }
    line
}

/// Revit's "=" at the end of a row, lit while the row is tied to a parameter.
fn equals(r: &Row, tie: &Tie, th: &Theme) -> El {
    let (asked, label) = (tie.clone(), r.label.clone());
    el().key(format!("fprop-eq-{}", r.key))
        .role("button")
        .label(tf("Associate Family Parameter: {}", &[&label]))
        .focusable(true)
        .w(24.0)
        .h(26.0)
        .center()
        .radius(6.0)
        .fill(if tie.bound { th.control_off } else { th.control_track })
        .child(text("=").font(type_::LABEL).color(th.text))
        .on_press(move |s: &mut App| s.family_assoc_open(&asked, &label))
}

/// A box, committed with Enter. A box made for what the row showed before (the draft changed) is not used: the row says what it shows.
fn field(doc: &FamilyDoc, r: &Row, kit: &Kit) -> El {
    let found = doc.props.fields.iter().position(|f| f.key == r.key && f.shown == r.shown);
    let Some((i, f)) = found.and_then(|i| doc.props.fields.get(i).map(|f| (i, f))) else {
        return text(r.shown.clone()).font(type_::BODY).truncate();
    };
    TextInput::new(&f.edit)
        .label(r.label.clone())
        .width(None)
        .on_edit(move |s: &mut App| s.family_prop_edit(i))
        .on_submit(move |s: &mut App, _: &mut Tx| {
            s.family_prop_commit(i);
        })
        .build(kit)
}

/// A list: what is in force, which opens the options in place under it.
fn list(doc: &FamilyDoc, r: &Row, field: &Field, current: Option<usize>, options: &[String], th: &Theme) -> El {
    let key = r.key.clone();
    let open = doc.props.open.as_deref() == Some(key.as_str());
    let toggled = key.clone();
    let trigger = row()
        .key(format!("fprop-pick-{key}"))
        .role("button")
        .label(r.label.clone())
        .expanded(open)
        .focusable(true)
        .w_full()
        .h(26.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .fill(th.control_track)
        .child(text(r.shown.clone()).font(type_::BODY).color(th.text).truncate().grow(1.0))
        .child(text(if open { "▴" } else { "▾" }).font(type_::LABEL).color(th.text_secondary))
        .on_press(move |s: &mut App| s.family_prop_open(&toggled));
    if !open {
        return col().w_full().child(trigger);
    }
    let items = options.iter().enumerate().map(|(i, o)| {
        let field = field.clone();
        let item = row()
            .key(format!("fprop-opt-{key}-{i}"))
            .role("button")
            .label(o.clone())
            .focusable(true)
            .w_full()
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(4.0)
            .child(text(o.clone()).font(type_::BODY).color(th.text).truncate())
            .on_press(move |s: &mut App| {
                s.family_prop_choose(&field, i);
            });
        if current == Some(i) { item.fill(th.control_off) } else { item }
    });
    let shown = col()
        .key(format!("fprop-list-{key}"))
        .w_full()
        .gap(1.0)
        .padding(4.0)
        .radius(6.0)
        .fill(th.card)
        .border(1.0, th.card_border)
        .max_h(LIST)
        .children(items)
        .scroll(ScrollSpec::default());
    col().w_full().gap(4.0).child(trigger).child(shown)
}
