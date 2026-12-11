//! The questions a family document asks: "Family Already Exists" (a load into a project that has the family, defined otherwise) and "Save
//! changes to {family}?" (closing a document whose changes were not saved or loaded). Modal dialogs over the family window, mounted as
//! absolute children of its root, as the project's are.

use rune::{El, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Kit};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::exists::{Asking, Choice, Overwrite};
use crate::lang::{t, tf};

/// The dialog now open, if one is.
pub fn layers(s: &App, k: &Kit, layer: &mut Vec<El>) {
    if let Some(asked) = &s.families.asking {
        exists(k, asked, layer);
    } else if let Some(doc) = s.families.closing.and_then(|id| s.families.get(id)) {
        closing(k, doc, layer);
    }
}

fn exists(k: &Kit, asked: &Asking, layer: &mut Vec<El>) {
    let choice = |key: &'static str, label: &str, how: Overwrite| {
        Button::new(t(label).to_string())
            .on_press(move |s: &mut App| {
                s.answer_exists(Some(how));
            })
            .build(k)
            .key(key)
            .w_full()
    };
    let body = rune::col()
        .key("family-exists-body")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(
            text(tf(
                "The family {} you are loading is already in this project, defined differently. What would you like to do?",
                &[asked.name.as_str()],
            ))
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap()
            .w_full(),
        )
        .child(choice("family-overwrite", "Overwrite the existing version", Overwrite::Version))
        .child(choice("family-overwrite-values", "Overwrite the existing version and its parameter values", Overwrite::VersionAndValues));
    let footer = row().key("family-exists-footer").w_full().padding(16.0).gap(8.0).justify_end().child(
        Button::new(t("Cancel").to_string())
            .on_press(|s: &mut App| {
                s.answer_exists(None);
            })
            .build(k)
            .key("family-exists-cancel"),
    );
    Dialog::new("family-exists", t("Family Already Exists").to_string())
        .width(520.0)
        .fit()
        .open(true)
        .on_close(|s: &mut App| {
            s.answer_exists(None);
        })
        .child(body)
        .child(footer)
        .build(k, layer);
}

fn closing(k: &Kit, doc: &FamilyDoc, layer: &mut Vec<El>) {
    let answer = |key: &'static str, label: &str, choice: Choice, variant: ButtonVariant| {
        Button::new(t(label).to_string())
            .variant(variant)
            .on_press(move |s: &mut App| {
                s.answer_close(choice);
            })
            .build(k)
            .key(key)
    };
    let body = rune::col().key("family-unsaved-body").w_full().padding(16.0).child(
        text(t("The family has changes that are not loaded. If you close it without loading, they are lost.").to_string())
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap()
            .w_full(),
    );
    let footer = row()
        .key("family-unsaved-footer")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(answer("family-unsaved-load", "Load into Project and Close", Choice::Load, ButtonVariant::Submit))
        .child(answer("family-unsaved-discard", "Close Without Loading", Choice::Discard, ButtonVariant::default()))
        .child(answer("family-unsaved-cancel", "Cancel", Choice::Cancel, ButtonVariant::default()));
    Dialog::new("family-unsaved", tf("Save changes to {}?", &[doc.name().as_str()]))
        .width(620.0)
        .fit()
        .open(true)
        .on_close(|s: &mut App| {
            s.answer_close(Choice::Cancel);
        })
        .child(body)
        .child(footer)
        .build(k, layer);
}
