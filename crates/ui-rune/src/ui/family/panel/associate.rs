//! Associate Family Parameter, the dialog a row's "=" opens over the family window (egui's `adaptive_editor::associate`): the family's
//! parameters that hold what the row does, `<None>`, and New Parameter, which turns the dialog to Parameter Properties (a name, and whether
//! the type or each instance has it). A modal over the window, mounted as an absolute child of its root, as the questions' are.

use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit, TextInput};

use crate::app::App;
use crate::family::props::associate::{Associating, choices, kind_name};
use crate::lang::{t, tf};

/// A line of the dialog's words.
fn said(k: &Kit, words: String) -> El {
    text(words).font(k.ty.ui).color(k.c.text_base).wrap().w_full()
}

/// A row of the list of parameters: the one chosen lit.
fn choice(k: &Kit, key: String, label: String, on: bool, which: Option<String>) -> El {
    let item = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .w_full()
        .h(26.0)
        .px(8.0)
        .center_y()
        .radius(4.0)
        .child(text(label).font(k.ty.ui).color(k.c.text_base).truncate())
        .on_press(move |s: &mut App| s.family_assoc_choose(which.clone()));
    if on { item.fill(k.c.hover) } else { item }
}

/// The list of parameters of a kind the row may be tied to.
fn list_page(k: &Kit, a: &Associating, params: &[String]) -> El {
    let mut list = col().key("family-associate-list").w_full().gap(2.0).padding(4.0).radius(6.0).border(1.0, k.c.border_base);
    list = list.child(choice(k, "family-associate-none".into(), t("<None>").to_string(), a.chosen.is_none(), None));
    for (i, name) in params.iter().enumerate() {
        let on = a.chosen.as_deref() == Some(name.as_str());
        list = list.child(choice(k, format!("family-associate-{i}"), name.clone(), on, Some(name.clone())));
    }
    col()
        .key("family-associate-body")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .child(said(k, tf("Family parameter: {}", &[a.label.as_str()])))
        .child(said(k, tf("Parameter type: {}", &[t(kind_name(a.holds))])))
        .child(said(k, t("Existing family parameters of compatible type:").to_string()))
        .child(list)
        .child(
            Button::new(t("New Parameter").to_string()).on_press(|s: &mut App| s.family_assoc_new()).build(k).key("family-associate-new"),
        )
}

/// Parameter Properties: the new parameter's name, whether it is the type's or each instance's, and its kind.
fn new_page(k: &Kit, a: &Associating, instance: bool) -> El {
    let which = |key: &'static str, label: &str, on: bool, instance: bool| {
        Button::new(t(label).to_string())
            .variant(if on { ButtonVariant::Submit } else { ButtonVariant::default() })
            .on_press(move |s: &mut App| s.family_assoc_instance(instance))
            .build(k)
            .key(key)
    };
    col()
        .key("family-associate-body")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .child(said(k, t("Name:").to_string()))
        .child(
            TextInput::new(&a.name)
                .label(t("Name:").to_string())
                .width(None)
                .on_edit(|s: &mut App| s.family_assoc_name())
                .on_submit(|s: &mut App, _: &mut Tx| {
                    s.family_assoc_ok();
                })
                .build(k),
        )
        .child(row().gap(8.0).child(which("family-associate-type", "Type", !instance, false)).child(which(
            "family-associate-instance",
            "Instance",
            instance,
            true,
        )))
        .child(said(k, tf("Type of Parameter: {}", &[t(kind_name(a.holds))])))
}

/// The dialog, when Associate Family Parameter is open on the document shown.
pub fn layers(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(doc) = s.families.active_doc() else { return };
    let Some(a) = doc.props.associating.as_ref() else { return };
    let params = doc.family().map(|f| choices(f, a.holds)).unwrap_or_default();
    let (title, body) = match a.new {
        Some(instance) => ("Parameter Properties", new_page(k, a, instance)),
        None => ("Associate Family Parameter", list_page(k, a, &params)),
    };
    let mut footer = col().key("family-associate-footer").w_full().padding(16.0).gap(8.0);
    if let Some(why) = &a.error {
        footer = footer.child(text(why.clone()).key("family-associate-error").font(k.ty.ui).color(k.c.text_base).wrap().w_full());
    }
    footer = footer.child(
        row()
            .gap(8.0)
            .justify_end()
            .child(
                Button::new(t("Cancel").to_string())
                    .on_press(|s: &mut App| {
                        s.family_assoc_cancel();
                    })
                    .build(k)
                    .key("family-associate-cancel"),
            )
            .child(
                Button::new(t("OK").to_string())
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut App| {
                        s.family_assoc_ok();
                    })
                    .build(k)
                    .key("family-associate-ok"),
            ),
    );
    Dialog::new("family-associate", t(title).to_string())
        .width(420.0)
        .fit()
        .open(true)
        .on_close(|s: &mut App| {
            s.family_assoc_cancel();
        })
        .child(body)
        .child(footer)
        .build(k, layer);
}
