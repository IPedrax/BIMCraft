//! The document's view control bars (slice 3), which every one of its views takes: the Detail Level and Preview Visibility, and Temporary
//! Hide/Isolate (HH, HC, HI, IC, HR); and the frames a view wears while it hides anything for now (Revit's cyan one) or shows the family as
//! placed (Preview Visibility's orange one, and its name over it). egui puts these in a bar at the view's bottom; here they are two rows
//! of buttons under the views' own.

use bimcraft_core::graphics::Detail;
use bimcraft_core::render::Rgb;
use rune::tok::{Theme, type_};
use rune::{El, Tx, el, row, text};

use super::window::{HEIGHT, button};
use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::scene::Asked;
use crate::lang::t;
use crate::paint;

/// The project's Temporary Hide/Isolate frame, and Preview Visibility's.
const CYAN: Rgb = Rgb(0, 190, 220);
const ORANGE: Rgb = Rgb(232, 128, 0);

/// The Detail Level, one button for each level (the one in force lit), and Preview Visibility.
pub fn bar(doc: &FamilyDoc, th: &Theme) -> El {
    let display = &doc.scene.display;
    let mut bar = row()
        .key("family-controls")
        .w_full()
        .h(HEIGHT)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .fill(th.card)
        .child(text(t("Detail Level").to_string()).key("family-detail-label").font(type_::LABEL).color(th.text_secondary));
    for d in Detail::ALL {
        bar = bar.child(button(
            format!("family-detail-{}", d.name().to_lowercase()),
            t(d.name()).to_string(),
            display.detail == d,
            th,
            move |s: &mut App, _: &mut Tx| s.family_detail(d),
        ));
    }
    bar.child(button("family-preview".into(), t("Preview Visibility").to_string(), display.preview, th, |s: &mut App, _: &mut Tx| {
        s.family_preview_visibility();
    }))
}

/// Temporary Hide/Isolate: what is selected, or its categories, goes from the views until it is reset.
pub fn temp(doc: &FamilyDoc, th: &Theme) -> El {
    let mut bar = row().key("family-temp").w_full().h(HEIGHT).px(10.0).gap(8.0).center_y().fill(th.card);
    for (key, label, asked) in [
        ("family-hide-element", "Hide Element (HH)", Asked::Hide { category: false }),
        ("family-hide-category", "Hide Category (HC)", Asked::Hide { category: true }),
        ("family-isolate-element", "Isolate Element (HI)", Asked::Isolate { category: false }),
        ("family-isolate-category", "Isolate Category (IC)", Asked::Isolate { category: true }),
        ("family-temp-reset", "Reset Temporary Hide/Isolate (HR)", Asked::Reset),
    ] {
        bar = bar.child(button(key.into(), t(label).to_string(), false, th, move |s: &mut App, _: &mut Tx| {
            s.family_temp(asked);
        }));
    }
    if doc.scene.display.temp.hides() {
        bar = bar.child(
            text(t("Temporary Hide/Isolate (HR resets)").to_string()).key("family-temp-note").font(type_::LABEL).color(th.text_secondary),
        );
    }
    bar
}

/// The frames over a view: the cyan one while it hides anything for now, inside it the orange one while Preview Visibility is on, and the
/// orange one's name.
pub fn frames(doc: &FamilyDoc) -> Vec<El> {
    let display = &doc.scene.display;
    let inset = if display.temp.hides() { -6.0 } else { -3.0 };
    let frame = |key: &'static str, offset: f32, color: Rgb| {
        el().key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).outline(3.0, offset, paint::ink(color, false))
    };
    let mut out = Vec::new();
    if display.temp.hides() {
        out.push(frame("family-frame-temp", -3.0, CYAN));
    }
    if display.preview {
        out.push(frame("family-frame-preview", inset, ORANGE));
        out.push(
            text(t("Preview Visibility").to_string())
                .key("family-banner-preview")
                .font(type_::LABEL)
                .color(paint::ink(ORANGE, false))
                .inert()
                .pin(Some(12.0), Some(40.0), None, None),
        );
    }
    out
}
