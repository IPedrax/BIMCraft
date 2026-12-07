//! The box a message is written in: the files picked for it as chips that take one off, the text, and a row with Attach and Send (Stop while
//! a message is worked on). It is drawn from what it is given and holds nothing of the Assistant's (the box, and what each button does, are
//! the caller's functions), so Co-Work's shared chat draws with it too.

use std::path::Path;

use rune::tok::Theme;
use rune::{El, FileDialogOptions, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use crate::app::App;
use crate::lang::t;

/// What a composer shows and what its buttons do.
pub struct Composer<'a> {
    /// What its elements' keys begin with (`{key}-send`).
    pub key: &'static str,
    pub edit: &'a rune::TextEdit,
    pub on_edit: for<'x> fn(&'x mut App) -> &'x mut rune::TextEdit,
    pub on_send: fn(&mut App),
    pub on_stop: fn(&mut App),
    /// A file picked for the message, by its path; none offers no Attach.
    pub on_attach: Option<fn(&mut App, &Path)>,
    pub on_detach: fn(&mut App, usize),
    /// The files picked, by name.
    pub files: &'a [String],
    pub busy: bool,
    /// Send says Agree and send: the user has not yet read where the message goes.
    pub agree: bool,
    /// What the empty box says.
    pub hint: String,
}

/// The composer, in a bordered box.
pub fn composer(spec: &Composer, th: &Theme, k: &Kit) -> El {
    let key = spec.key;
    let chips = spec.files.iter().enumerate().map(|(i, name)| {
        let detach = spec.on_detach;
        Button::new(format!("{name} \u{d7}"))
            .on_press(move |s: &mut App| detach(s, i))
            .build(k)
            .key(format!("{key}-file-{i}"))
            .label(format!("{} {}", t("Remove from the message"), name))
    });
    let (send, stop) = (spec.on_send, spec.on_stop);
    let area = TextArea::new(spec.edit)
        .placeholder(spec.hint.clone())
        .rows(3)
        .width(None)
        .disabled(spec.busy)
        .on_edit(spec.on_edit)
        .on_submit(move |s: &mut App, _: &mut Tx| send(s))
        .build(k)
        .key(format!("{key}-input"));
    let ready = !spec.edit.text.trim().is_empty();
    let go = if spec.busy {
        Button::new(t("Stop").to_string()).on_press(move |s: &mut App| stop(s)).build(k).key(format!("{key}-stop"))
    } else {
        let label = if spec.agree { t("Agree and send") } else { t("Send") };
        Button::new(label.to_string())
            .variant(ButtonVariant::Submit)
            .disabled(!ready)
            .on_press(move |s: &mut App| send(s))
            .build(k)
            .key(format!("{key}-send"))
    };
    let attach = spec.on_attach.map(|on| {
        Button::new(t("Attach").to_string())
            .on_press_tx(move |_: &mut App, tx: &mut Tx| {
                let options = FileDialogOptions { title: t("Attach files").to_string(), ..Default::default() };
                tx.open_file(options, move |s: &mut App, answer, _| match answer {
                    Ok(Some(path)) => on(s, &path),
                    Ok(None) => {}
                    Err(why) => s.message = Some(why.to_string()),
                });
            })
            .build(k)
            .key(format!("{key}-attach"))
    });
    let tools = row().w_full().gap(8.0).center_y().children(attach).child(row().grow(1.0)).child(go);
    col()
        .key(format!("{key}-composer"))
        .w_full()
        .gap(6.0)
        .padding(8.0)
        .radius(8.0)
        .fill(th.card)
        .child(row().w_full().gap(4.0).children(chips))
        .child(area)
        .child(tools)
        .child(text(t("Enter sends \u{b7} Shift+Enter new line").to_string()).font(k.ty.caption()).color(k.c.text_muted))
}
