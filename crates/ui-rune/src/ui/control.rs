//! The agents' door on screen: the rows Settings holds for it (let agents work on this project, the port, whether they may edit) and
//! the status bar's word on the port while it is open. A handler only calls a method of `App` (`app/control.rs`), which does the work.

use rune::tok::{Theme, type_};
use rune::{El, Tx, el, row, text};
use rune_kit::{Checkbox, Kit, TextInput};

use crate::app::App;
use crate::lang::{t, tf};

/// The status bar's word on the port, with the room that pushes it to the right: nothing while the port is shut. A press opens Settings.
pub fn indicator(s: &App, th: &Theme) -> Vec<El> {
    if s.agents.control.is_none() {
        return Vec::new();
    }
    let words = s.agents_state();
    vec![
        el().grow(1.0),
        el().key("agents-indicator")
            .role("button")
            .label(words.clone())
            .focusable(true)
            .px(8.0)
            .h(super::status_bar::HEIGHT)
            .center()
            .child(text(words).key("agents-word").font(type_::LABEL).color(th.text_secondary))
            .on_press(|s: &mut App| s.open_agents_settings()),
    ]
}

/// Settings' rows for the agents' door, after the updater's.
pub fn settings_rows(s: &App, k: &Kit, th: &Theme) -> Vec<El> {
    let a = &s.agents;
    let (on, edit) = (a.control.is_some(), a.kept.edit);
    let said = |key: &'static str, words: String| text(words).key(key).font(type_::LABEL).color(th.text_secondary).wrap();
    // What stopped the port comes before how it is, so that a port that could not move says so.
    let state = match (&a.failed, &a.control) {
        (Some(why), _) => why.clone(),
        (None, Some(c)) => {
            let port = c.entry.port.to_string();
            tf("Listening on 127.0.0.1, port {}: agents connect with bimcraft-cli mcp --connect {}", &[&port, &port])
        }
        (None, None) => t("Off: no agent can reach this window").to_string(),
    };
    let port = row()
        .key("agents-port-row")
        .w_full()
        .gap(12.0)
        .center_y()
        .child(text(t("Port").to_string()).font(k.ty.ui).color(k.c.text_base).w(140.0))
        .child(
            TextInput::new(&a.port_edit)
                .width(Some(120.0))
                .on_edit(|s: &mut App| &mut s.agents.port_edit)
                .on_submit(|s: &mut App, _: &mut Tx| s.agents_port_typed())
                .on_blur(|s: &mut App, _: &mut Tx| s.agents_port_typed())
                .build(k)
                .key("agents-port"),
        )
        .child(text(t("0: any free port").to_string()).font(k.ty.ui).color(k.c.text_muted));
    let mut rows = vec![
        text(t("Agents").to_string()).key("agents-heading").font(k.ty.ui).color(k.c.text_base),
        Checkbox::new(on)
            .label(t("Let agents work on this project").to_string())
            .on_toggle(move |s: &mut App| s.set_agents(!on))
            .build(k)
            .key("agents-listen"),
        port,
        said("agents-state", state),
    ];
    if let Some(c) = &a.control {
        rows.push(said("agents-connected", tf("Agents connected: {}", &[&c.agents().to_string()])));
    }
    rows.push(
        Checkbox::new(edit)
            .label(t("Allow agents to edit this project").to_string())
            .on_toggle(move |s: &mut App| s.set_agents_edit(!edit))
            .build(k)
            .key("agents-edit"),
    );
    if !edit {
        rows.push(said("agents-read-only", t("Agents may only read this project.").to_string()));
    }
    rows
}

/// Rune's quit (`App::on_quit`, which runs while the window can still act): the port is closed, so its bridge file does not outlive the
/// window. Rune ends the process with no destructors, so a `Drop` would never run.
pub fn on_quit(s: &mut App, _: &mut Tx) {
    s.control_close();
}

#[cfg(test)]
mod tests;
