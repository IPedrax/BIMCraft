//! The family's browser, under its Properties: a list each for its forms, plan symbols, connectors and nested components, one row each,
//! which a click selects (so Properties show it), and for what is selected alone a row of the menu's items: Move Up and Move Down for a
//! form (the order of the forms says which a void cuts), and Delete. egui's right-click menu is these buttons here, as Rune's has no menu
//! over a list yet.

use rune::tok::{Theme, type_};
use rune::{El, Tx, col, row, text};

use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::props::browser::{Entry, lists};
use crate::family::select::Picked;
use crate::lang::t;
use crate::ui::family::window::button;

/// A list under its heading: its rows, the selected ones lit.
fn section(doc: &FamilyDoc, key: &str, name: &str, entries: &[Entry], th: &Theme) -> Vec<El> {
    if entries.is_empty() {
        return Vec::new();
    }
    let mut out = vec![text(t(name).to_string()).key(format!("family-browse-{key}")).font(type_::SECTION).color(th.text_secondary)];
    for (i, entry) in entries.iter().enumerate() {
        let picked = entry.picked;
        let item = row()
            .key(format!("family-browse-{key}-{i}"))
            .role("button")
            .label(entry.label.clone())
            .focusable(true)
            .w_full()
            .h(24.0)
            .px(8.0)
            .center_y()
            .radius(4.0)
            .child(text(entry.label.clone()).key(format!("family-browse-{key}-{i}-label")).font(type_::BODY).color(th.text).truncate())
            .on_press(move |s: &mut App| s.family_browse(picked));
        out.push(if doc.selection.contains(picked) { item.fill(th.control_off) } else { item });
    }
    out
}

/// The browser, with the menu's items for what is selected alone.
pub fn browser(doc: &FamilyDoc, th: &Theme) -> El {
    let Some(family) = doc.family() else { return col().key("family-browser") };
    let all = lists(family);
    let mut c = col().key("family-browser").w_full().gap(2.0);
    for (key, name, entries) in [
        ("forms", "Forms", &all.forms),
        ("symbols", "Symbols", &all.symbols),
        ("connectors", "Connectors", &all.connectors),
        ("nested", "Components", &all.nested),
    ] {
        c = c.children(section(doc, key, name, entries, th));
    }
    let mut menu = row().key("family-browse-menu").w_full().gap(6.0);
    let mut any = false;
    match doc.selection.only() {
        Some(Picked::Form(i)) => {
            if i > 0 {
                menu = menu.child(button("family-browse-up".into(), t("Move Up").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                    s.family_browse_move(-1);
                }));
            }
            if i + 1 < all.forms.len() {
                menu = menu.child(button("family-browse-down".into(), t("Move Down").to_string(), false, th, |s: &mut App, _: &mut Tx| {
                    s.family_browse_move(1);
                }));
            }
            any = true;
        }
        Some(Picked::Symbol(_) | Picked::Connector(_) | Picked::Nested(_)) => any = true,
        _ => {}
    }
    if any {
        menu = menu.child(button("family-browse-delete".into(), t("Delete").to_string(), false, th, |s: &mut App, _: &mut Tx| {
            s.family_browse_delete();
        }));
        c = c.child(menu);
    }
    c
}
