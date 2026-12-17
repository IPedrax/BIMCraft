//! The Assistant's panel (AI): a column beside the plan, as egui docks its palette. A header with the model and the buttons that matter,
//! then the conversation (`thread.rs`), the agreement said before the first send, and the box the user writes in (`composer.rs`); or,
//! with Assistant settings pressed, the page of the provider, the model and the key (`page.rs`). A handler only calls a method of `App`
//! (`app/assistant.rs`); the chat, its provider clients and its tools are `bimcraft-assistant`'s.

use bimcraft_assistant::{Line, Todo, key_ok};
use rune::tok::{Theme, type_};
use rune::{El, ScrollSpec, Tx, col, row, text};
use rune_kit::{Button, Kit};

use crate::app::App;
use crate::assistant::LOCKED;
use crate::lang::{t, tf};

mod composer;
mod page;
mod thread;

pub use composer::{Composer, composer};
pub use thread::{Thread, thread};

/// The panel's width, points.
pub const WIDTH: f32 = 340.0;

fn button(k: &Kit, key: &'static str, label: &str, on: bool, press: fn(&mut App)) -> El {
    Button::new(label.to_string()).disabled(!on).on_press(move |s: &mut App| press(s)).build(k).key(key)
}

/// The conversation, the agreement and the box.
fn chat(s: &App, k: &Kit, th: &Theme) -> El {
    let a = &s.assistant;
    let Some(chat) = a.chat.as_ref() else { return col() };
    // In a Co-Work session the chat is the host's: a guest's panel shows it as the host sent it, and says whose key it runs on.
    let (shown, session) = (s.cowork.ai.shown.as_ref(), s.cowork.live.is_some());
    let on = shown.map_or(&s.cowork.ai.on, |sh| &sh.on);
    let whose = if session && !on.is_empty() { on.clone() } else { format!("{} \u{b7} {}", a.provider.name(), a.model_id()) };
    let summary = text(whose).key("assistant-summary").font(k.ty.caption()).color(k.c.text_muted);
    let busy = shown.map_or(a.busy(), |sh| sh.busy);
    let (lines, todos): (&[Line], &[Todo]) = match shown {
        Some(sh) => (sh.log.as_slice(), sh.todos.as_slice()),
        None => (chat.log.as_slice(), chat.todos.as_slice()),
    };
    let no_key = (!session && a.env_key().is_none() && !key_ok(a.key.text.trim()))
        .then(|| if a.locked() { t(LOCKED) } else { t("No API key yet. Add one in the Assistant settings.") }.to_string());
    let spec = Thread { key: "assistant-thread", lines, todos, busy, open: &a.folds, fold: |s, i| s.assistant_fold(i) };
    let scroll = col().w_full().gap(6.0).child(thread(&spec, th, k)).scroll(ScrollSpec::stick_bottom()).grow(1.0).min_h(0.0);
    let agreed = a.agreed_in(session);
    let agree = (!agreed).then(|| {
        let said = if session {
            t("In this Co-Work session your messages, and what the assistant reads of the project, go to the provider of the key each turn runs on: yours when you have one, else one lent to you. The panel says whose.").to_string()
        } else {
            tf(
                "Your messages, and what the assistant reads of this project (its levels, elements, schedules), are sent to {}. Nothing is sent until you send a message.",
                &[a.provider.name()],
            )
        };
        text(said).key("assistant-agreement").font(k.ty.caption()).color(k.c.text_muted).wrap().w_full()
    });
    let names: Vec<String> = chat.attached.iter().map(|f| f.name.clone()).collect();
    let attached = (!names.is_empty()).then(|| {
        text(tf("Attached files go to {} with your message.", &[a.provider.name()]))
            .font(k.ty.caption())
            .color(k.c.text_muted)
            .wrap()
            .w_full()
    });
    let hint = format!("{}\n{}", t("Ask the assistant to look at or change the project"), t("Enter sends \u{b7} Shift+Enter new line"));
    let box_ = Composer {
        key: "assistant",
        edit: &a.input,
        on_edit: |s| &mut s.assistant.input,
        on_send: |s| {
            s.send_assistant();
        },
        on_stop: |s| s.stop_assistant(),
        on_attach: Some(|s, path| s.attach_assistant_file(path)),
        on_detach: |s, i| s.detach_assistant_file(i),
        files: &names,
        busy,
        agree: !agreed,
        hint,
    };
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(6.0)
        .child(summary)
        .children(no_key.map(|note| text(note).key("assistant-no-key").font(k.ty.caption()).color(k.c.text_muted).wrap().w_full()))
        .child(scroll)
        .children(agree)
        .children(attached)
        .child(composer(&box_, th, k))
}

/// The panel, when it is shown: the layer is where a list that is open puts its choices.
pub fn panel(s: &App, th: &Theme, layer: &mut Vec<El>) -> Option<El> {
    let a = &s.assistant;
    if !a.shown {
        return None;
    }
    let k = Kit::neutral(s.dark());
    let busy = s.cowork.ai.shown.as_ref().map_or(a.busy(), |sh| sh.busy);
    let settings_label = if a.settings { t("Back to the chat") } else { t("Assistant settings") };
    let header = row()
        .key("assistant-header")
        .w_full()
        .gap(6.0)
        .center_y()
        .child(text(t("Assistant").to_string()).font(type_::TITLE).color(th.text).grow(1.0))
        .child(button(&k, "assistant-settings", settings_label, a.chat.is_some(), |s| s.toggle_assistant_settings()))
        .child(button(&k, "assistant-new", t("New chat"), a.chat.is_some() && !busy && !s.cowork_guest(), |s| s.new_assistant_chat()))
        .child(button(&k, "assistant-close", t("Close"), true, |s| s.toggle_assistant()));
    let body = if a.chat.is_none() {
        text(t("The assistant needs the network, which this window was started without.").to_string())
            .key("assistant-offline")
            .font(k.ty.ui)
            .color(k.c.text_muted)
            .wrap()
            .w_full()
    } else if a.settings {
        page::page(s, &k, th, layer).scroll(ScrollSpec::default()).grow(1.0).min_h(0.0)
    } else {
        chat(s, &k, th)
    };
    let shown = col()
        .key("assistant")
        .w(WIDTH)
        .h_full()
        .fill(if a.dropping { th.control_off } else { th.card })
        .padding(8.0)
        .gap(8.0)
        .child(header)
        .child(body);
    // Files dropped on it are attached to the message, as Attach does; with no network there is no message to attach them to.
    Some(if a.chat.is_some() {
        shown
            .on_drop_files(|s: &mut App, files: &[std::path::PathBuf], _: &mut Tx| s.drop_on_assistant(files))
            .on_drop_hover(|s: &mut App, over: bool, _: &mut Tx| s.assistant.dropping = over)
    } else {
        shown
    })
}

#[cfg(test)]
mod tests;
