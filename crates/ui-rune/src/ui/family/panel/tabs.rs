//! The ribbon: a row of tabs (Create, Insert, Annotate, View, Manage, Modify, and the contextual one named for what is selected), and under
//! it the panels of the tab shown, each its buttons over its name. A button that is a tool of a later slice, or Revit's own that BIMCraft
//! has not, is drawn greyed and does nothing. The old rows of buttons the earlier slices left in the window stay as they are.

use rune::tok::{Theme, type_};
use rune::{El, Tx, col, el, row, text};

use crate::app::App;
use crate::family::DocId;
use crate::family::FamilyDoc;
use crate::family::props::num::slug;
use crate::family::ribbon::{self, Act, Button, Panel, Tab};
use crate::lang::t;
use crate::ui::family::window::{HEIGHT, button, save};

/// What a press on a button does: Save asks the system's dialog when the document has no file, and the rest is the method of `App`.
fn press(s: &mut App, tx: &mut Tx, id: DocId, b: &Button) {
    if b.act == Act::Save {
        save(s, tx, id);
    } else {
        s.family_act(b.act, b.label);
    }
}

/// A greyed button: there, and named, but not in this window yet.
fn dim(key: String, label: &str, th: &Theme) -> El {
    let words = t(label).to_string();
    el().key(key)
        .role("button")
        .label(words.clone())
        .px(12.0)
        .h(26.0)
        .center()
        .radius(6.0)
        .fill(th.control_track)
        .child(text(words).font(type_::LABEL).color(th.text_secondary))
}

fn panel_of(doc: &FamilyDoc, panel: &Panel, th: &Theme) -> El {
    let id = doc.id;
    let mut buttons = row().gap(4.0).flex_wrap();
    for b in &panel.buttons {
        let key = format!("family-ribbon-{}", b.id);
        buttons = buttons.child(if ribbon::enabled(&b.act, doc) {
            let b = b.clone();
            button(key, t(b.label).to_string(), false, th, move |s: &mut App, tx: &mut Tx| press(s, tx, id, &b))
        } else {
            dim(key, b.label, th)
        });
    }
    col()
        .key(format!("family-ribbon-panel-{}", slug(panel.name)))
        .gap(2.0)
        .px(6.0)
        .child(buttons)
        .child(text(t(panel.name).to_string()).font(type_::LABEL).color(th.text_secondary))
}

/// The ribbon of the document: the tabs, then the panels of the one shown.
pub fn bar(_s: &App, doc: &FamilyDoc, th: &Theme) -> El {
    let context = ribbon::context(doc);
    let shown = doc.ribbon.shown(context);
    let mut tabs = row().key("family-ribbon-tabs").w_full().h(HEIGHT).px(10.0).gap(6.0).center_y().fill(th.card);
    for tab in Tab::PLAIN {
        tabs = tabs.child(button(
            format!("family-ribbon-tab-{}", tab.key()),
            t(tab.label()).to_string(),
            shown == tab,
            th,
            move |s: &mut App, _: &mut Tx| s.family_ribbon_tab(tab),
        ));
    }
    if let Some(name) = context {
        tabs = tabs.child(button(
            format!("family-ribbon-tab-{}", Tab::Context.key()),
            t(name).to_string(),
            shown == Tab::Context,
            th,
            |s: &mut App, _: &mut Tx| s.family_ribbon_tab(Tab::Context),
        ));
    }
    let panels = ribbon::panels(shown, doc);
    col().key("family-ribbon").w_full().fill(th.card).child(tabs).child(
        row()
            .key("family-ribbon-panels")
            .w_full()
            // Create wraps to three lines; the other tabs rise to its height so a tab never resizes the canvas below.
            .min_h(151.0)
            .px(10.0)
            .pb(6.0)
            .gap(8.0)
            .flex_wrap()
            .children(panels.iter().map(|p| panel_of(doc, p, th))),
    )
}
