//! Co-Work on screen: the dialog (host this project or join another's, and in a session who is in it), the window that asks the host to let
//! someone in, and the top bar's badges of the others (a press follows them). The state and what each button does are `app/cowork.rs`;
//! this only draws. After egui's `cowork.rs` and `cowork/door.rs`; its English strings are theirs.

use std::collections::{BTreeMap, HashSet};
use std::net::IpAddr;

use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::render::{Drawing, Rgb};
use bimcraft_cowork::lan_address;
use rune::tok::{Theme, type_};
use rune::{El, Tx, canvas, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, TextInput};

use crate::app::App;
use crate::cowork::{Lending, Live, Marks, colour, marks, on_screen, others_of};
use crate::lang::{t, tf};
use crate::paint;

/// The dialog's width, points.
const WIDTH: f32 = 520.0;

fn line(k: &Kit, name: &str, control: El) -> El {
    row()
        .w_full()
        .gap(12.0)
        .items_start()
        .child(text(name.to_string()).font(k.ty.ui).color(k.c.text_base).w(110.0).mt(4.0))
        .child(control.grow(1.0))
}

fn note(k: &Kit, key: &'static str, words: String) -> El {
    text(words).key(key).font(k.ty.ui).color(k.c.text_base).wrap().w_full()
}

fn faint(k: &Kit, key: &'static str, words: String) -> El {
    text(words).key(key).font(k.ty.ui).color(k.c.text_muted).wrap().w_full()
}

fn heading(k: &Kit, key: &'static str, words: String) -> El {
    text(words).key(key).font(k.ty.ui).color(k.c.text_base).w_full()
}

fn host_part(s: &App, k: &Kit, rows: &mut Vec<El>) {
    let Some(Live::Host(h)) = &s.cowork.live else { return };
    rows.push(note(
        k,
        "cowork-says",
        t("You host this project. Others join with this code; on another network they need this machine's address and port too.")
            .to_string(),
    ));
    let code = h.host().code().to_string();
    let copy = code.clone();
    rows.push(
        row()
            .key("cowork-code-row")
            .w_full()
            .gap(12.0)
            .items_center()
            .child(text(t("Code:").to_string()).font(k.ty.ui).color(k.c.text_base))
            .child(text(code).key("cowork-code").font(k.ty.mono).color(k.c.text_base))
            .child(
                Button::new(t("Copy").to_string())
                    .on_press_tx(move |_: &mut App, tx: &mut Tx| tx.copy(copy.clone()))
                    .build(k)
                    .key("cowork-copy"),
            ),
    );
    // The address it listens on, or for all of them (0.0.0.0) the one the LAN reaches it by.
    let listen = s.cowork.prefs.addr.parse::<IpAddr>().ok().filter(|ip| !ip.is_unspecified());
    let at = listen.or_else(lan_address).map_or_else(|| t("this machine").to_string(), |ip| ip.to_string());
    rows.push(note(k, "cowork-address", tf("Address: {}, port {}", &[&at, &h.host().port().to_string()])));
    if s.cowork.prefs.visible && s.cowork.discover && h.host().discovery_port().is_none() {
        rows.push(faint(k, "cowork-hidden", t("Not visible on this network: another session on this machine has the port").to_string()));
    }
    let edit = h.edit;
    rows.push(
        Checkbox::new(edit)
            .label(t("Guests may edit").to_string())
            .on_toggle(move |s: &mut App| s.cowork_set_edit(!edit))
            .build(k)
            .key("cowork-edit"),
    );
    let knocks = s.cowork.prefs.knocks;
    rows.push(
        Checkbox::new(knocks)
            .label(t("Others may ask to join without the code").to_string())
            .on_toggle(move |s: &mut App| s.cowork_set_knocks(!knocks))
            .build(k)
            .key("cowork-knocks"),
    );
    let lend = s.cowork.prefs.lend_key;
    rows.push(
        Checkbox::new(lend)
            .label(t("Guests without an AI key may use mine").to_string())
            .on_toggle(move |s: &mut App| s.cowork_set_lend_key(!lend))
            .build(k)
            .key("cowork-lend-key"),
    );
    let people = h.people();
    if people.is_empty() {
        rows.push(faint(k, "cowork-nobody", t("Nobody has joined yet.").to_string()));
    }
    for (id, name) in people {
        rows.push(
            row()
                .key(format!("cowork-person-{id}"))
                .w_full()
                .gap(8.0)
                .items_center()
                .child(text(name).font(k.ty.ui).color(k.c.text_base).grow(1.0))
                .child(
                    Button::new(t("Kick").to_string())
                        .on_press(move |s: &mut App| s.cowork_kick(id))
                        .build(k)
                        .key(format!("cowork-kick-{id}")),
                )
                .child(
                    Button::new(t("Make Host").to_string())
                        .on_press(move |s: &mut App| s.cowork_make_host(id))
                        .build(k)
                        .key(format!("cowork-make-host-{id}")),
                ),
        );
    }
}

fn guest_part(s: &App, k: &Kit, rows: &mut Vec<El>) {
    let Some(Live::Guest(j)) = &s.cowork.live else { return };
    rows.push(note(
        k,
        "cowork-says",
        tf("You are in {}'s session. Your edits go to the host; the project stays read-only here when the session ends.", &[j.host()]),
    ));
    rows.push(note(k, "cowork-people", tf("In it: {} and {}", &[j.host(), &j.people().join(", ")])));
}

fn outside_part(s: &App, k: &Kit, rows: &mut Vec<El>) {
    let c = &s.cowork;
    rows.push(heading(k, "cowork-host-heading", t("Host this project").to_string()));
    rows.push(faint(
        k,
        "cowork-host-says",
        t("Others on this network find it; on another, they join with this machine's address and port.").to_string(),
    ));
    rows.push(Button::new(t("Start Co-Work").to_string()).on_press(|s: &mut App| s.cowork_start()).build(k).key("cowork-start"));
    rows.push(faint(k, "cowork-lending-says", t("As a guest, lend my AI key to those without one:").to_string()));
    rows.push(row().key("cowork-lending").w_full().gap(8.0).children(Lending::ALL.map(|l| {
        let words = t(l.label()).to_string();
        Button::new(if c.prefs.lending == l { format!("\u{25cf} {words}") } else { words })
            .on_press(move |s: &mut App| s.cowork_set_lending(l))
            .build(k)
            .key(format!("cowork-lending-{}", l.key()))
    })));
    rows.push(heading(k, "cowork-join-heading", t("Join a session").to_string()));
    if c.found.is_empty() {
        rows.push(faint(k, "cowork-looking", t("Looking for sessions on this network…").to_string()));
    }
    for (i, f) in c.found.iter().enumerate() {
        let addr = f.addr.to_string();
        let picked = c.address.text == addr;
        let words = format!("{} \u{b7} {} \u{b7} {addr}", f.name, f.project);
        rows.push(
            Button::new(if picked { format!("\u{25cf} {words}") } else { words })
                .on_press(move |s: &mut App| s.cowork_pick(i))
                .build(k)
                .key(format!("cowork-found-{i}")),
        );
    }
    let name = TextInput::new(&c.name)
        .label(t("Your name:").to_string())
        .width(None)
        .on_edit(|s: &mut App| &mut s.cowork.name)
        .build(k)
        .key("cowork-name");
    let code = TextInput::new(&c.code)
        .label(t("Code:").to_string())
        .width(None)
        .on_edit(|s: &mut App| &mut s.cowork.code)
        .on_submit(|s: &mut App, _: &mut Tx| s.cowork_join())
        .build(k)
        .key("cowork-code-box");
    let address = TextInput::new(&c.address)
        .label(t("Address:").to_string())
        .width(None)
        .on_edit(|s: &mut App| &mut s.cowork.address)
        .on_submit(|s: &mut App, _: &mut Tx| s.cowork_join())
        .build(k)
        .key("cowork-address-box");
    rows.push(line(k, t("Your name:"), name));
    rows.push(line(k, t("Code:"), code));
    rows.push(line(k, t("Address:"), address));
    if let (Some(digits), true) = (&c.shown, c.joining.is_some()) {
        let said =
            bimcraft_i18n::msg!("Asking the host to let you in. Read out these digits: the host lets you in only if they see the same: {}");
        rows.push(note(k, "cowork-digits", tf(said, &[digits])));
    } else if c.joining.is_some() {
        rows.push(faint(k, "cowork-joining", t("Joining…").to_string()));
    } else {
        rows.push(
            row()
                .key("cowork-join-row")
                .w_full()
                .gap(8.0)
                .child(
                    Button::new(t("Join").to_string())
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut App| s.cowork_join())
                        .build(k)
                        .key("cowork-join"),
                )
                .child(Button::new(t("Ask to Join").to_string()).on_press(|s: &mut App| s.cowork_knock()).build(k).key("cowork-ask")),
        );
    }
}

/// The Co-Work dialog's scrim and panel, when it is open, and the window that asks the host to let someone in, when someone asks.
pub fn dialog(s: &App, k: &Kit, layer: &mut Vec<El>) {
    if s.dialogs.cowork {
        main(s, k, layer);
    }
    if let (Some((_, name, digits)), Some(Live::Host(_))) = (s.cowork.knocks.first(), &s.cowork.live) {
        knock(name, digits, k, layer);
    }
    if s.cowork_lending() {
        lend(k, layer);
    }
}

/// A guest's window, the first time this session its key would pay for someone else's message: asked once.
fn lend(k: &Kit, layer: &mut Vec<El>) {
    let body = col()
        .key("cowork-lend-rows")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(note(k, "cowork-lend-says", t("Let this session's chat use your AI key for others who have none? What they ask is billed to your account.").to_string()))
        .child(faint(
            k,
            "cowork-lend-note",
            t("The key stays on this computer: the request is made from here. The answer holds for this session; the Co-Work dialog keeps a standing one.").to_string(),
        ));
    let footer = row()
        .key("cowork-lend-footer")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(Button::new(t("Don't").to_string()).on_press(|s: &mut App| s.cowork_lend_answer(false)).build(k).key("cowork-lend-no"))
        .child(
            Button::new(t("Lend it").to_string())
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App| s.cowork_lend_answer(true))
                .build(k)
                .key("cowork-lend-yes"),
        );
    Dialog::new("cowork-lend-dialog", t("Lend your AI key?").to_string())
        .width(420.0)
        .fit()
        .open(true)
        .click_outside(false)
        .on_close(|s: &mut App| s.cowork_lend_answer(false))
        .child(body)
        .child(footer)
        .build(k, layer);
}

fn main(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let mut rows = Vec::new();
    match &s.cowork.live {
        Some(Live::Host(_)) => host_part(s, k, &mut rows),
        Some(Live::Guest(_)) => guest_part(s, k, &mut rows),
        None => outside_part(s, k, &mut rows),
    }
    let body = col().key("cowork-rows").w_full().padding(16.0).gap(10.0).children(rows);
    let mut status = col().key("cowork-status").w_full().px(16.0).gap(8.0);
    if let Some(why) = &s.cowork.error {
        status = status.child(text(why.clone()).key("cowork-error").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    let mut footer = row().key("cowork-footer").w_full().padding(16.0).gap(8.0).justify_end();
    match &s.cowork.live {
        Some(Live::Host(_)) => {
            footer =
                footer.child(Button::new(t("End Session").to_string()).on_press(|s: &mut App| s.cowork_end()).build(k).key("cowork-end"));
        }
        Some(Live::Guest(_)) => {
            footer = footer.child(Button::new(t("Leave").to_string()).on_press(|s: &mut App| s.cowork_end()).build(k).key("cowork-leave"));
        }
        None => {}
    }
    footer = footer.child(Button::new(t("Close").to_string()).on_press(|s: &mut App| s.close_dialogs()).build(k).key("cowork-close"));
    Dialog::new("cowork-dialog", t("Co-Work").to_string())
        .width(WIDTH)
        .fit()
        .open(true)
        .on_close(|s: &mut App| s.close_dialogs())
        .child(body)
        .child(status)
        .child(footer)
        .build(k, layer);
}

/// Someone without the code asks to join: the host lets them in only if their screen shows the same digits.
fn knock(name: &str, digits: &str, k: &Kit, layer: &mut Vec<El>) {
    let body = col()
        .key("cowork-knock-rows")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(note(k, "cowork-knock-says", tf("{} asks to join your Co-Work session without the code.", &[name])))
        .child(text(digits.to_string()).key("cowork-knock-digits").font(k.ty.mono).color(k.c.text_base).w_full())
        .child(faint(
            k,
            "cowork-knock-note",
            t("Let them in only if their screen shows these same digits: ask them to read theirs out. Others would see different ones.")
                .to_string(),
        ));
    let footer = row()
        .key("cowork-knock-footer")
        .w_full()
        .padding(16.0)
        .gap(8.0)
        .justify_end()
        .child(Button::new(t("Turn Away").to_string()).on_press(|s: &mut App| s.cowork_answer_knock(false)).build(k).key("cowork-knock-no"))
        .child(
            Button::new(t("Let In").to_string())
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut App| s.cowork_answer_knock(true))
                .build(k)
                .key("cowork-knock-yes"),
        );
    Dialog::new("cowork-knock-dialog", t("Someone asks to join").to_string())
        .width(420.0)
        .fit()
        .open(true)
        .click_outside(false)
        .on_close(|s: &mut App| s.cowork_answer_knock(false))
        .child(body)
        .child(footer)
        .build(k, layer);
}

/// The top bar's part of a session: whose it is and how many are in (a press opens the dialog), and a badge for each of the others, in their
/// colour, which a press follows. Nothing outside a session.
pub fn bar(s: &App, th: &Theme) -> Vec<El> {
    let words = match &s.cowork.live {
        Some(Live::Host(h)) => tf("Co-Work: hosting, {} in", &[&h.people().len().to_string()]),
        Some(Live::Guest(j)) => tf("Co-Work: {}'s session", &[j.host()]),
        None => return Vec::new(),
    };
    let mut items = vec![
        el().key("cowork-indicator")
            .role("button")
            .label(t("Co-Work: who is in this session (CW)").to_string())
            .focusable(true)
            .px(12.0)
            .h(26.0)
            .center()
            .radius(6.0)
            .fill(th.control_track)
            .child(text(words).font(type_::LABEL).color(th.text))
            .on_press(|s: &mut App| s.cowork_open()),
    ];
    for (id, o) in others_of(&s.cowork.live).into_iter().flatten() {
        let id = *id;
        let initial = o.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        let mut badge = el()
            .key(format!("cowork-badge-{id}"))
            .role("button")
            .label(o.name.clone())
            .focusable(true)
            .w(22.0)
            .h(22.0)
            .center()
            .radius(11.0)
            .fill(paint::ink(colour(o.colour), false))
            .child(text(initial).font(type_::LABEL).color(paint::ink(Rgb(255, 255, 255), false)))
            .on_press(move |s: &mut App| s.cowork_toggle_follow(id));
        if s.cowork.following == Some(id) {
            badge = badge.outline(2.0, 1.0, th.text);
        }
        items.push(badge);
    }
    items
}

/// What the others have on the view shown: nothing outside a session, or on a view that has no name.
fn marks_here(s: &App) -> Option<Marks> {
    let others = others_of(&s.cowork.live)?;
    let here = on_screen(&s.session.model, s.view)?;
    Some(marks(others, &s.session.model, &here, &s.cowork.flashes))
}

fn layer(key: String, shape: rune::Shape) -> El {
    canvas(shape).key(key).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
}

/// Over a plan or a section: what each of the others has selected, or has just changed, outlined again in their colour (inside the world the
/// live camera moves, as the selection's own layer is).
pub fn lit(s: &App, drawing: &Drawing, size: (f32, f32)) -> Vec<El> {
    let Some(m) = marks_here(s) else { return Vec::new() };
    let mut by_colour: BTreeMap<usize, HashSet<Id>> = BTreeMap::new();
    for (id, c) in &m.lit {
        by_colour.entry(*c).or_default().insert(*id);
    }
    by_colour
        .into_iter()
        .map(|(c, owners)| {
            let color = paint::ink(colour(c), false);
            layer(format!("cowork-lit-{c}"), paint::lit(drawing, size, &owners, color, color.alpha(0.2)).shape)
        })
        .collect()
}

/// Over a plan or a section: the pointer of each of the others on this view, an arrow with their name, where `px` puts their point.
pub fn pointers(s: &App, px: impl Fn(P2) -> (f32, f32)) -> Vec<El> {
    let Some(m) = marks_here(s).filter(|m| !m.pointers.is_empty()) else { return Vec::new() };
    let at: Vec<((f32, f32), Rgb)> = m.pointers.iter().map(|(_, c, p)| (px(*p), colour(*c))).collect();
    let mut out = vec![layer("cowork-pointers".to_string(), paint::cowork_pointers(&at).shape)];
    for (i, (name, c, _)) in m.pointers.iter().enumerate() {
        let (x, y) = at[i].0;
        if x.is_finite() && y.is_finite() {
            out.push(
                text(name.clone())
                    .key(format!("cowork-pointer-{i}"))
                    .font(type_::LABEL)
                    .color(paint::ink(Rgb(255, 255, 255), false))
                    .fill(paint::ink(colour(*c), false))
                    .px(4.0)
                    .radius(3.0)
                    .inert()
                    .pin(Some(x + 10.0), Some(y + 14.0), None, None),
            );
        }
    }
    out
}

/// Over the 3D view: for each of the others in a 3D view, where they look from, what they look at, and their name.
pub fn eyes(s: &App) -> Vec<El> {
    let (Some(others), Some(cam)) = (others_of(&s.cowork.live), s.orbit.camera) else { return Vec::new() };
    let (mut each, mut names) = (Vec::new(), Vec::new());
    for o in others.values().filter(|o| o.presence.view.as_ref().is_some_and(|v| v.kind == "3d")) {
        let Some(look) = o.presence.camera else { continue };
        let shown = |p| {
            let (x, y, _) = cam.project(p);
            (x as f32, y as f32)
        };
        let (eye, target) = (shown(look.eye()), shown(look.target));
        each.push((eye, (target.0.is_finite() && target.1.is_finite()).then_some(target), colour(o.colour)));
        names.push((o.name.clone(), eye, colour(o.colour)));
    }
    if each.is_empty() {
        return Vec::new();
    }
    let mut out = vec![layer("cowork-eyes".to_string(), paint::cowork_eyes(&each).shape)];
    for (i, (name, (x, y), c)) in names.into_iter().enumerate() {
        if x.is_finite() && y.is_finite() {
            out.push(
                text(name)
                    .key(format!("cowork-eye-{i}"))
                    .font(type_::LABEL)
                    .color(paint::ink(Rgb(255, 255, 255), false))
                    .fill(paint::ink(c, false))
                    .px(4.0)
                    .radius(3.0)
                    .inert()
                    .pin(Some(x + 9.0), Some(y - 22.0), None, None),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests;
