//! The ribbon, the window's one chrome: a row of tabs (Create, Insert, Annotate, View, Manage, Modify, and the contextual one named for what
//! is selected), and under it the panels of the tab shown, each its buttons over its name. Every tool and dialog of the family editor is a
//! button here, keyed as the older row's button was; a button of Revit's that BIMCraft has not is drawn greyed and does nothing. A button
//! says its name and its typed shortcut when it hovers; a run of buttons that are one list in egui (Void Forms, Connector, Symbolic Line,
//! Paste's Aligned options) is one button that drops a menu of them down, each row keyed as its button was. While a form is sketched the
//! sketch's bars are the contextual tab: the tabs go, and the panels are Select and Properties alone.

use rune::tok::{Theme, type_};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Kit, Menu, MenuItem};

use crate::app::App;
use crate::family::DocId;
use crate::family::FamilyDoc;
use crate::family::props::num::slug;
use crate::family::ribbon::{self, Act, Button, Panel, Slot, Tab};
use crate::lang::{t, tf};
use crate::ui::family::tools::load_family;
use crate::ui::family::window::{HEIGHT, button, save};

/// What a press on a button does: Save asks the system's dialog when the document has no file, Load Family always asks it, Copy and Cut
/// put their text on the system clipboard, which a handler can reach only through the window's `Tx`; the rest is the method of `App`.
fn press(s: &mut App, tx: &mut Tx, id: DocId, b: &Button) {
    match b.act {
        Act::Save => save(s, tx, id),
        Act::Tool("load-family") => load_family(tx),
        Act::Tool("clip-copy" | "clip-cut") => {
            s.family_act(b.act, b.label);
            if let Some(text) = s.take_family_clip_out() {
                tx.copy(text);
            }
        }
        _ => {
            s.family_act(b.act, b.label);
        }
    }
}

/// A greyed button: there, and named, but not in this window yet (its tooltip says so).
fn dim(key: String, label: &str, th: &Theme) -> El {
    let words = t(label).to_string();
    el().key(key)
        .role("button")
        .label(words.clone())
        .help(tf("{} is not in this window yet", &[&words]))
        .px(12.0)
        .h(26.0)
        .center()
        .radius(6.0)
        .fill(th.control_track)
        .child(text(words).font(type_::LABEL).color(th.text_secondary))
}

/// One button of a panel: lit or not, with its name and its shortcut for a tooltip, or greyed.
fn one(doc: &FamilyDoc, b: &Button, th: &Theme) -> El {
    let id = doc.id;
    if !ribbon::enabled(&b.act, doc) {
        return dim(b.key.clone(), b.label, th);
    }
    let pressed = b.clone();
    let words = t(b.label).to_string();
    let made = button(b.key.clone(), words.clone(), ribbon::lit(&b.act, doc), th, move |s: &mut App, tx: &mut Tx| {
        press(s, tx, id, &pressed);
    });
    match ribbon::shortcut(b) {
        Some(code) => made.help(words).help_keys(code.chars()),
        None => made,
    }
}

/// A list's button and, while it is down, its menu: a row for each member, keyed as the member's button is, with its shortcut beside it.
fn dropdown(doc: &FamilyDoc, list: &'static str, title: &str, items: &[&Button], th: &Theme, kit: &Kit, layer: &mut Vec<El>) -> El {
    let id = doc.id;
    let open = doc.ribbon.list == Some(list);
    let words = t(title).to_string();
    let trigger = button(ribbon::list_key(list), format!("{words} \u{25be}"), open, th, move |s: &mut App, _: &mut Tx| {
        s.family_ribbon_list(list);
    });
    let mut menu =
        Menu::new(format!("family-list-{list}")).trigger(trigger).open(open).on_close(|s: &mut App| s.family_ribbon_list_close());
    for b in items {
        let pressed = (*b).clone();
        let mut row = MenuItem::new(t(b.label).to_string()).key(b.key.clone()).disabled(!ribbon::enabled(&b.act, doc)).on_select_tx(
            move |s: &mut App, tx: &mut Tx| {
                press(s, tx, id, &pressed);
                s.family_ribbon_list_close();
            },
        );
        if let Some(code) = ribbon::shortcut(b) {
            row = row.shortcut(code);
        }
        menu = menu.item(row);
    }
    menu.build(kit, layer)
}

fn panel_of(doc: &FamilyDoc, panel: &Panel, th: &Theme, kit: &Kit, layer: &mut Vec<El>) -> El {
    let mut buttons = row().gap(4.0).flex_wrap();
    for slot in ribbon::slots(panel) {
        buttons = buttons.child(match slot {
            Slot::One(b) => one(doc, b, th),
            Slot::List { id, title, items } => dropdown(doc, id, title, &items, th, kit, layer),
        });
    }
    col()
        .key(format!("family-ribbon-panel-{}", slug(panel.name)))
        .gap(2.0)
        .px(6.0)
        .child(buttons)
        .child(text(t(panel.name).to_string()).font(type_::LABEL).color(th.text_secondary))
}

/// The row of tabs: the six, and the contextual one named `context` when there is one.
fn tabs(shown: Tab, context: Option<&'static str>, th: &Theme) -> El {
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
    tabs
}

/// The ribbon of the document: the tabs, then the panels of the one shown; the menu of a list that is down goes in `layer`.
pub fn bar(_s: &App, doc: &FamilyDoc, th: &Theme, kit: &Kit, layer: &mut Vec<El>) -> El {
    let context = ribbon::context(doc);
    let shown = doc.ribbon.shown(context);
    let sketching = doc.sketching();
    let panels = row()
        .key("family-ribbon-panels")
        .w_full()
        .px(10.0)
        .pb(6.0)
        .gap(8.0)
        .flex_wrap()
        .children(ribbon::panels(shown, doc).iter().map(|p| panel_of(doc, p, th, kit, layer)));
    let chrome = col().key("family-ribbon").w_full().fill(th.card);
    if sketching {
        return chrome.child(panels.pt(4.0));
    }
    chrome.child(tabs(shown, context, th)).child(panels.min_h(MIN_PANELS))
}

/// How tall the panels of a tab are at least, points: four lines of panels (about 43 each, 8 between and 6 under the last), which is what
/// Create wraps to at 1280 wide, so every tab is as tall as Create and the canvas does not move when a tab is clicked. A narrower window
/// wraps Create to more lines and grows the row past this.
const MIN_PANELS: f32 = 202.0;
