//! The document's canvas. Slice 1 only holds the place: the plans and elevations (slice 2) and the {3D} view (slice 3) fill it.

use rune::tok::{Theme, type_};
use rune::{El, el, text};

use crate::family::FamilyDoc;

pub fn canvas(doc: &FamilyDoc, th: &Theme) -> El {
    el().key("family-canvas")
        .grow(1.0)
        .h_full()
        .fill(th.bg)
        .center()
        .child(text(doc.name()).key("family-canvas-name").font(type_::LABEL).color(th.text_secondary))
}
