//! The Assistant's settings, a page of its panel (egui's Settings > Assistant): the provider and the model, the key (the environment's,
//! one typed, kept sealed when the user ticks Remember, or one saved under a passphrase and locked), the tokens counted by project and the
//! saved chats. A handler only calls a method of `App` (`app/assistant.rs`); the key is shown as dots and never shown back.

use bimcraft_assistant::{Provider, seal};
use rune::tok::{Theme, type_};
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, Select, SelectAppearance, TextInput};

use crate::app::App;
use crate::assistant::{Open, grouped};
use crate::lang::{t, tf};

fn heading(words: &str, th: &Theme) -> El {
    text(t(words).to_string()).font(type_::TITLE).color(th.text)
}

fn note(words: String, k: &Kit) -> El {
    text(words).font(k.ty.caption()).color(k.c.text_muted).wrap().w_full()
}

/// One select: `options` are (what is shown, the value), `current` the value chosen, and `apply` what choosing a value does.
#[allow(clippy::too_many_arguments)]
fn select(
    k: &Kit,
    layer: &mut Vec<El>,
    key: &'static str,
    label: &str,
    options: Vec<(String, String)>,
    current: &str,
    which: Open,
    open: bool,
    apply: fn(&mut App, &str),
) -> El {
    let shown: Vec<String> = options.iter().map(|(shown, _)| shown.clone()).collect();
    let current_shown: String = options.iter().find(|(_, value)| value == current).map(|(shown, _)| shown.clone()).unwrap_or_default();
    let picked = Select::new(key, &shown)
        .label(label.to_string())
        .current(Some(current_shown.as_str()))
        .appearance(SelectAppearance::Field)
        .width(220.0)
        .open(open)
        .on_toggle(move |s: &mut App| s.assistant_toggle_list(which))
        .on_close(|s: &mut App| s.assistant_close_list())
        .on_choose(move |s: &mut App, chosen: &str, _: &mut Tx| {
            if let Some((_, value)) = options.iter().find(|(shown, _)| shown == chosen) {
                apply(s, value);
            }
        })
        .build(k, layer);
    row()
        .key(format!("{key}-row"))
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(label.to_string()).font(k.ty.ui).color(k.c.text_base).w(70.0))
        .child(picked.grow(1.0))
}

/// A box for a secret: dots for what is typed.
fn secret(
    k: &Kit,
    key: &'static str,
    label: &str,
    hint: String,
    edit: &rune::TextEdit,
    on_edit: for<'x> fn(&'x mut App) -> &'x mut rune::TextEdit,
) -> El {
    TextInput::new(edit).label(label.to_string()).placeholder(hint).width(None).secure().on_edit(on_edit).build(k).key(key)
}

fn button(k: &Kit, key: &'static str, label: &str, on: bool, press: fn(&mut App)) -> El {
    Button::new(label.to_string()).disabled(!on).on_press(move |s: &mut App| press(s)).build(k).key(key)
}

fn check(k: &Kit, key: &'static str, label: &str, on: bool, press: fn(&mut App, bool)) -> El {
    Checkbox::new(on).label(label.to_string()).on_toggle(move |s: &mut App| press(s, !on)).build(k).key(key)
}

/// A saved key under a passphrase and not yet opened: the passphrase opens it for this session, or it is forgotten.
fn unlock(s: &App, k: &Kit) -> Vec<El> {
    let a = &s.assistant;
    let mut out = vec![
        note(t("A saved key is locked. Type its passphrase to use it in this session.").to_string(), k),
        secret(k, "assistant-passphrase", t("Passphrase:"), String::new(), &a.passphrase, |s| &mut s.assistant.passphrase),
        button(k, "assistant-unlock", t("Unlock"), !a.passphrase.text.is_empty(), |s| s.assistant_unlock()),
    ];
    if let Some(problem) = &a.problem {
        out.push(text(problem.clone()).key("assistant-problem").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    out.push(button(k, "assistant-forget", t("Forget the saved key"), true, |s| s.assistant_forget()));
    out
}

/// The key box, Remember, and the passphrase that may go with it.
fn key_box(s: &App, k: &Kit) -> Vec<El> {
    let a = &s.assistant;
    let mut out = vec![
        TextInput::new(&a.key)
            .label(t("API key:").to_string())
            .placeholder(a.provider.env().to_string())
            .width(None)
            .secure()
            .on_edit(|s: &mut App| &mut s.assistant.key)
            .on_change(|s: &mut App, _: &mut Tx| s.assistant_key_edited())
            .build(k)
            .key("assistant-key"),
        check(k, "assistant-remember", t("Remember the key"), a.remember, |s, on| s.assistant_remember(on)),
    ];
    if !a.remember {
        return out;
    }
    out.push(check(k, "assistant-protect", t("Also protect it with a passphrase"), a.protect, |s, on| s.assistant_protect(on)));
    if !a.protect {
        let said = "Kept in settings.json scrambled with a key built into BIMCraft: it can't be read at a glance, but anyone who has BIMCraft can unscramble it. A passphrase makes it encryption. Leave Remember off on a computer others use.";
        out.push(note(t(said).to_string(), k));
        return out;
    }
    let said = "Kept in settings.json encrypted with the passphrase alone (AES-256-GCM, PBKDF2 with 600,000 rounds): it is as safe as the passphrase is hard to guess, and it opens in any build. You type it once a session. If you forget it, the key can't be recovered: type the key again.";
    out.push(note(t(said).to_string(), k));
    let hint = tf("At least {} characters", &[&seal::PASSPHRASE_MIN.to_string()]);
    out.push(secret(k, "assistant-passphrase", t("Passphrase:"), hint, &a.passphrase, |s| &mut s.assistant.passphrase));
    out.push(
        Button::new(t("Save the key").to_string())
            .variant(ButtonVariant::Submit)
            .disabled(!a.can_seal())
            .on_press(|s: &mut App| s.assistant_seal())
            .build(k)
            .key("assistant-seal"),
    );
    let status = match (&a.problem, a.key_saved) {
        (Some(problem), _) => text(problem.clone()).font(k.ty.ui).color(k.c.danger.fg).wrap().w_full(),
        (None, true) => text(t("Saved, encrypted with the passphrase.").to_string()).font(k.ty.ui).color(k.c.text_muted),
        (None, false) => text(t("Not saved with the passphrase yet.").to_string()).font(k.ty.ui).color(k.c.text_muted),
    };
    out.push(status.key("assistant-key-status"));
    out
}

/// What the providers have counted: the tokens that went in and came out, for one project or all, from what each reply reported.
fn usage(s: &App, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    let a = &s.assistant;
    let name_of = |key: &str| {
        if key.is_empty() {
            t("Untitled project").to_string()
        } else {
            std::path::Path::new(key).file_name().map_or_else(|| key.to_string(), |n| n.to_string_lossy().into_owned())
        }
    };
    // The open project is offered even before it has used any, so the first look says none.
    let mut keys: std::collections::BTreeSet<String> = a.usage.keys().cloned().collect();
    keys.extend(s.session.path.as_ref().map(|p| p.to_string_lossy().into_owned()));
    let mut options = vec![(t("All projects").to_string(), String::new())];
    options.extend(keys.iter().map(|key| (name_of(key), key.clone())));
    let filter = a.usage_filter.clone().unwrap_or_default();
    let u = a.usage_of();
    let sum = tf("{} in \u{b7} {} out \u{b7} {} total", &[&grouped(u.input), &grouped(u.output), &grouped(u.total())]);
    vec![
        select(k, layer, "assistant-project", t("Show"), options, &filter, Open::Projects, a.open == Some(Open::Projects), |s, v| {
            s.assistant_usage_filter(v)
        }),
        text(sum).key("assistant-usage").font(k.ty.ui).color(k.c.text_base),
        note(t("Counted from what each reply reports, on this computer. The provider's own page is the bill.").to_string(), k),
        button(k, "assistant-reset-usage", t("Reset the counts"), true, |s| s.assistant_reset_usage()),
    ]
}

/// The page.
pub fn page(s: &App, k: &Kit, th: &Theme, layer: &mut Vec<El>) -> El {
    let a = &s.assistant;
    let providers: Vec<(String, String)> = Provider::ALL.iter().map(|p| (p.name().to_string(), p.key().to_string())).collect();
    let models: Vec<(String, String)> = a.provider.models().iter().map(|m| ((*m).to_string(), (*m).to_string())).collect();
    let mut c = col().key("assistant-page").w_full().gap(8.0);
    c = c.child(heading("Provider and model", th)).child(select(
        k,
        layer,
        "assistant-provider",
        t("Provider"),
        providers,
        a.provider.key(),
        Open::Provider,
        a.open == Some(Open::Provider),
        |s, v| {
            if let Some(p) = Provider::from_key(v) {
                s.assistant_choose_provider(p);
            }
        },
    ));
    c = c
        .child(
            TextInput::new(&a.model)
                .label(t("Model").to_string())
                .placeholder(a.provider.default_model().to_string())
                .width(None)
                .on_edit(|s: &mut App| &mut s.assistant.model)
                .on_change(|s: &mut App, _: &mut Tx| s.assistant_model_edited())
                .build(k)
                .key("assistant-model"),
        )
        .child(select(
            k,
            layer,
            "assistant-models",
            t("Suggested"),
            models,
            a.model_id(),
            Open::Models,
            a.open == Some(Open::Models),
            |s, v| s.assistant_choose_model(v),
        ));
    c = c.child(heading("API key", th));
    if let Some(var) = a.env_key().map(|_| a.provider.env()) {
        c = c.child(text(tf("Using the key in {}", &[var])).key("assistant-env").font(k.ty.ui).color(k.c.text_muted));
    } else if a.locked() {
        c = c.children(unlock(s, k));
    } else {
        c = c.children(key_box(s, k));
    }
    c = c.child(heading("Tokens used", th)).children(usage(s, k, layer));
    if s.assistant_chats_dir().is_some() {
        c = c.child(heading("Saved chats", th)).child(note(
            t("A chat is kept for each saved project, on this computer, beside settings.json (never in the project). A picture sent in it is not kept.")
                .to_string(),
            k,
        ));
        c = c.child(button(k, "assistant-delete-chats", t("Delete the saved chats"), true, |s| s.assistant_delete_chats()));
    }
    c.child(note(
        t("The assistant sends your messages, and what it reads of the open project, to this provider, and only when you send a message. The Assistant panel (AI) asks once before the first.")
            .to_string(),
        k,
    ))
}
