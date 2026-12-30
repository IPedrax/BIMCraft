//! The Project Browser: its tabs (All, Views, Schedules, Sheets, Families), the search with wildcards, and the tree in the groups egui's
//! browser has (`views::Views::rows`), a row to a view, a type of a family or a linked model, the view on screen lit (or the views
//! picked together with Ctrl or Shift). A press on a row opens the view, a press on a group's name folds it, a right click opens the menu
//! of `context::browser_items`. The list is one element kept by `memo` while the tree, the folds, the view shown, the tab, what is
//! picked and what is typed are the same.

use rune::tok::{Theme, type_};
use rune::{Color, El, Key, KeyEvent, Mods, ScrollSpec, Tx, col, memo, row, text};
use rune_kit::{Kit, Menu, MenuItem, TextInput};

use crate::app::App;
use crate::lang::t;
use crate::views::{self, Entry, Group, Pick, Tab, Target};

pub const HEIGHT: f32 = 300.0;

/// The browser, with its menu open over it when there is one: the menu's own elements go in `layer`, to be mounted over the window.
pub fn panel(s: &App, th: &Theme, layer: &mut Vec<El>) -> El {
    let shown = s.view;
    let views = &s.views;
    let find = s.views_find_text().to_string();
    let list = memo("browser-views", (shown, views.rev, find.clone()), || {
        let rows = views.rows(&find);
        let words = views::words(&find);
        let searching = !find.trim().is_empty();
        // Keeping to one kind, its group is all there is: what is in it, without it.
        let flat = views.tab != Tab::All && rows.len() == 1;
        let lit = |e: &Entry| {
            if views.focus && views.cursor.as_deref() == Some(e.key.as_str()) {
                return true;
            }
            match e.pick {
                Pick::Open if views.picked.len() > 1 => views.picked.contains(&e.kind),
                Pick::Open => shown == e.kind,
                _ => false,
            }
        };
        col().gap(2.0).children(rows.iter().flat_map(|(g, entries)| {
            // What is typed opens every group it finds something in, and a group with no name to press has no fold.
            let folded = !flat && views.folded.contains(g.label) && !searching;
            let left = views::remaining(t(g.label), &words);
            group(g, entries, &left, searching, &lit, folded, flat, th)
        }))
    });
    let kit = Kit::neutral(s.dark());
    let search = TextInput::new(&s.views_find)
        .placeholder(t("Search\u{2026}"))
        .clear_button()
        .width(None)
        .on_edit(|s: &mut App| &mut s.views_find)
        .build(&kit)
        .key("browser-find");
    let body = col()
        .key("browser")
        .w_full()
        .h(HEIGHT)
        .fill(th.card)
        .padding(12.0)
        .gap(8.0)
        .on_focus_within_change(|s: &mut App, within: bool, _: &mut Tx| s.browser_set_focus(within))
        .child(text(t("Project Browser")).font(type_::TITLE).color(th.text))
        .child(tabs(s, th))
        .child(search)
        .child(list.scroll(ScrollSpec::default()).grow(1.0).min_h(0.0));
    with_menu(s, body, layer)
}

/// One button a tab, the one in force lit.
fn tabs(s: &App, th: &Theme) -> El {
    row().key("browser-tabs").w_full().gap(2.0).children(Tab::ALL.into_iter().map(|tab| {
        let on = s.views.tab == tab;
        let name = t(tab.name()).to_string();
        row()
            .key(tab.key())
            .role("button")
            .label(name.clone())
            .focusable(true)
            .h(22.0)
            .px(6.0)
            .center_y()
            .radius(5.0)
            .fill(if on { th.control_off } else { Color::TRANSPARENT })
            .child(text(name).font(type_::LABEL).color(if on { th.text } else { th.text_secondary }).truncate())
            .on_press(move |s: &mut App| s.set_browser_tab(tab))
    }))
}

/// A group's name, and under it a row for each of its views unless it is folded; without the name when it is all there is.
#[allow(clippy::too_many_arguments)]
fn group(
    g: &Group,
    entries: &[&Entry],
    left: &[String],
    searching: bool,
    lit: &dyn Fn(&Entry) -> bool,
    folded: bool,
    flat: bool,
    th: &Theme,
) -> Vec<El> {
    let label = g.label;
    let rows: Vec<El> = if folded {
        Vec::new()
    } else {
        let mut out = Vec::new();
        for e in entries {
            entry_tree(e, 0, left, searching, lit, flat, th, &mut out);
        }
        out
    };
    if flat {
        return rows;
    }
    let name = t(label).to_string();
    let head = row()
        // A slash in a key reads as a path to Rune's `find`.
        .key(format!("group-{}", label.replace('/', " ")))
        .role("button")
        .label(name.clone())
        .expanded(!folded)
        .focusable(true)
        .h(24.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .child(text(if folded { "\u{25b8}" } else { "\u{25be}" }).font(type_::LABEL).color(th.text_secondary))
        .child(text(name).font(type_::LABEL).color(th.text_secondary).truncate())
        .on_press(move |s: &mut App| s.views.toggle(label))
        .on_key(move |s: &mut App, key: &KeyEvent, _: &mut Tx| {
            if key.mods == Mods::default() && key.key == Key::Enter && !s.browser_manual_tool() && !s.dialogs.any() {
                s.views.toggle(label);
                true
            } else {
                false
            }
        })
        .on_secondary_press(move |s: &mut App, p, _| s.open_browser_menu(Target::Group(label), p.x, p.y));
    std::iter::once(head).chain(rows).collect()
}

/// A row and, for a sheet, its marker and (when open) the rows nested under it. `left` are the words still to match after the
/// group's name.
#[allow(clippy::too_many_arguments)]
fn entry_tree(
    e: &Entry,
    depth: usize,
    left: &[String],
    searching: bool,
    lit: &dyn Fn(&Entry) -> bool,
    flat: bool,
    th: &Theme,
    out: &mut Vec<El>,
) {
    let own_left = views::remaining(&e.label, left);
    let base = if flat { 8.0 } else { 22.0 };
    if !matches!(e.kind, crate::views::ViewKind::Sheet(_)) {
        out.push(entry(e, base + depth as f32 * 16.0, lit(e), th, None));
        return;
    }
    let open = e.expanded || (searching && !own_left.is_empty());
    let kind = e.kind;
    let glyph = if open { "\u{25be}" } else { "\u{25b8}" };
    let marker = row()
        .key(format!("{}-toggle", e.key))
        .role("button")
        .label(glyph.to_string())
        .focusable(true)
        .w(18.0)
        .h(24.0)
        .px(3.0)
        .center_y()
        .radius(4.0)
        .fill(Color::TRANSPARENT)
        .child(text(glyph.to_string()).font(type_::LABEL).color(th.text_secondary))
        .on_press(move |s: &mut App| s.views.toggle_sheet(kind));
    let pad = if depth == 0 { 4.0 } else { base + depth as f32 * 16.0 };
    let sheet_row = entry(e, pad, lit(e), th, Some(open));
    out.push(row().pl((base + depth as f32 * 16.0 - 16.0).max(0.0)).children([marker, sheet_row]));
    if open {
        for child in e.children.iter().filter(|c| own_left.is_empty() || views::entry_shows(c, &own_left)) {
            entry_tree(child, depth + 1, &own_left, searching, lit, flat, th, out);
        }
    }
}

/// A row: pressing it does what it is for (`App::press_row`); Ctrl and Shift pick views together.
fn entry(e: &Entry, pad: f32, lit: bool, th: &Theme, expanded: Option<bool>) -> El {
    let (kind, pick) = (e.kind, e.pick.clone());
    let row_key = e.key.clone();
    let focus_key = e.key.clone();
    let target = match &e.pick {
        Pick::Open => Target::View(e.kind),
        Pick::Type(category, name) => Target::Type(category.clone(), name.clone()),
        Pick::Select(id) => Target::Link(*id),
    };
    let mut r = row()
        .key(e.key.clone())
        .role("button")
        .label(e.label.clone())
        .focusable(true)
        .h(24.0)
        .pl(pad)
        .pr(8.0)
        .center_y()
        .radius(6.0)
        .fill(if lit { th.control_off } else { Color::TRANSPARENT });
    if let Some(open) = expanded {
        r = r.expanded(open);
    }
    r.child(text(e.label.clone()).font(type_::BODY).color(th.text).truncate())
        .on_press_tx(move |s: &mut App, tx: &mut Tx| {
            let m = tx.mods();
            s.browser_click(&row_key);
            s.press_row(&pick, kind, m.shift, m.cmd);
        })
        .on_key(|s: &mut App, key: &KeyEvent, tx: &mut Tx| s.browser_key(key, tx))
        .on_focus_change(move |s: &mut App, focused: bool, _: &mut Tx| {
            if focused {
                s.browser_click(&focus_key);
            }
        })
        .on_secondary_press(move |s: &mut App, p, _| s.open_browser_menu(target.clone(), p.x, p.y))
}

/// `body`, with the browser's menu open over it when there is one: `rune_kit`'s `Menu` at the point the right click came from.
fn with_menu(s: &App, body: El, layer: &mut Vec<El>) -> El {
    let Some((x, y, _)) = s.views.menu else { return body };
    let kit = Kit::neutral(s.dark());
    let mut menu = Menu::new("browser-menu").trigger(body).at(x, y).open(true).on_close(|s: &mut App| s.close_browser_menu());
    for (n, group) in s.browser_menu_items().into_iter().enumerate() {
        if n > 0 {
            menu = menu.separator();
        }
        for item in group {
            let action = item.action;
            menu =
                menu.item(MenuItem::new(t(action.label()).to_string()).disabled(!item.enabled).on_select(move |s: &mut App| s.act(action)));
        }
    }
    menu.build(&kit, layer)
}

#[cfg(test)]
mod tests;
