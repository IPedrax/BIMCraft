//! The window's elements, each a function of the app's state: the plan, the Properties panel and the status bar. A handler here
//! only calls a method of `App`; what it does, and every change to the model, is `app`'s.

use std::time::Duration;

use rune::tok;
use rune::{Cx, El, Key, KeyEvent, Tx, col, row};

use bimcraft_core::shortcuts;

use crate::app::App;
use crate::keys;
use crate::profile::Profile;

mod assistant;
mod browser;
mod canvas;
mod choose;
pub mod control;
mod cowork;
mod dialog;
mod discipline;
mod draw_bar;
mod export;
pub mod family;
mod find;
pub mod guard;
mod library;
mod menu;
mod options_bar;
mod plan;
mod properties;
mod revit;
mod ribbon;
mod schedule;
mod section;
mod settings;
mod sheet;
mod start;
mod status_bar;
mod swap;
mod tempdim;
mod tools;
mod topbar;
mod types;
mod updater;
mod view3d;
mod workplane;

/// The Properties panel's width, points.
pub const PANEL_WIDTH: f32 = 300.0;

pub fn view(s: &App, _: &mut Cx<App>) -> El {
    // A family document takes the whole window, as egui's does.
    if s.families.active.is_some() {
        return family::view(s);
    }
    let th = tok::theme(s.dark());
    // The plan's right-click menu, and the Project Browser's, when one is open, put their elements in `layer`, which go over the whole window.
    let mut layer = Vec::new();
    // The right-hand column both profiles share: the selected element's properties over the project's views.
    let side = col().w(PANEL_WIDTH).h_full().child(properties::panel(s, &th)).child(browser::panel(s, &th, &mut layer));
    let canvas = menu::with_menu(s, canvas::canvas(s, &th), &mut layer);
    // The Assistant's panel, when it is shown, stands between the plan and the Properties.
    let chat = assistant::panel(s, &th, &mut layer);
    let middle = match s.profile {
        Profile::Bimcraft => row().grow(1.0).min_h(0.0).child(tools::palette(s, &th)).child(canvas).children(chat).child(side),
        Profile::Rev => row().grow(1.0).min_h(0.0).child(canvas).children(chat).child(side),
    };
    let top = match s.profile {
        Profile::Bimcraft => None,
        Profile::Rev => Some(ribbon::ribbon(s, &th)),
    };
    // A dialog that is open is a scrim and a panel over the whole window: absolute children of the root, so nothing wraps the plan.
    let mut dialogs = Vec::new();
    // Someone who asks to join is a window of its own, over whatever is open.
    if s.dialogs.any() || s.cowork_asking() || s.importing() {
        dialog::layers(s, &rune_kit::Kit::neutral(s.dark()), &mut dialogs);
    }
    // The question about unsaved changes and the recovery copies are windows of their own, over whatever is open.
    guard::layers(s, &mut dialogs);
    let body = col()
        .key("root")
        .w_full()
        .h_full()
        .fill(th.bg)
        .on_layout(|s: &mut App, r| s.window_seen(r[2], r[3]))
        // A fly key coming up is let go, wherever the focus is.
        .on_key_up(|s: &mut App, key: &KeyEvent, _| s.orbit_fly_key_up(key))
        .child(topbar::bar(s, &th))
        .children(top)
        .children(updater::banner(s, &th))
        .children(swap::banner(s, &th))
        .child(middle)
        .child(status_bar::bar(s, &th))
        .children(dialogs);
    // Files dropped anywhere on the window open as ones the system asked for.
    let body = guard::drops(body);
    if layer.is_empty() { body } else { rune_kit::root(body, layer) }
}

/// Every frame: the plan on screen, which the camera moves through Rune's live offset and scale, is drawn exactly once the camera has
/// been still for `app::SETTLE`. True when it was, so the view runs again; else asks for a frame when it is due.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    s.tick(clock);
    let zoomed = s.zoom_tick();
    if zoomed {
        tx.wake_after(Duration::from_millis(16));
    }
    let drawn = s.settle_if_still();
    // Fly mode: the keys held fly the camera, a frame at a time. A camera view that has been still keeps where it stands.
    let flew = s.orbit_fly_tick();
    if s.orbit_fly_moving() {
        tx.wake_after(Duration::from_millis(16));
    }
    // Co-Work: what the session's threads said, where this window is, who is followed. A window in no session has nothing to do here.
    let (talked, cowork_due) = s.cowork_pump();
    if let Some(due) = cowork_due {
        tx.wake_after(Duration::from_secs_f64(due));
    }
    let (kept, still) = s.orbit_camera_settle();
    if let Some(due) = still {
        tx.wake_after(Duration::from_secs_f64(due));
    }
    if let Some(due) = s.settle_in() {
        tx.wake_after(Duration::from_secs_f64(due));
    }
    // The window's size is kept in the settings once it has held still: nothing the view reads changes, so no frame is asked for. Whether it
    // is maximized is kept as it changes, and the size of a maximized window is not kept.
    s.window_maximized(tx.window_maximized());
    s.save_window_if_still();
    if let Some(due) = s.window_due() {
        tx.wake_after(Duration::from_secs_f64(due));
    }
    // A view made on a thread of its own (a section): its picture comes in when it is made, and the window comes back for it. Whether it
    // is busy is read before the answer is taken: an answer is queued before the thread says it is through, so a thread that is not
    // busy has its answer in the queue for this very call, and one that is gets a frame to come back in.
    let busy = s.views_busy();
    let made = s.poll_views();
    if busy {
        tx.wake_after(Duration::from_millis(16));
    }
    // The letters of a shortcut that waited too long are dropped, and the status bar stops showing them.
    let typed = s.expire_typed();
    if let Some(due) = s.typed_in() {
        tx.wake_after(Duration::from_secs_f64(due));
    }
    // The plugin folder, read on a thread: its plugins are taken in when the thread is done.
    let plugged = s.poll_plugins();
    if s.plugins_loading() {
        tx.wake_after(Duration::from_millis(50));
    }
    // What a script that is running said, and the frames to hear it in.
    let ran = s.discipline_tick();
    if s.discipline_busy() {
        tx.wake_after(Duration::from_millis(30));
    }
    // What the updater's threads finished: a check, a download, an install that went through (the window closes for the new version).
    let (updated, installed) = s.poll_updater();
    if installed {
        tx.quit();
    }
    if s.updater_busy() {
        tx.wake_after(Duration::from_millis(200));
    }
    // The Assistant's chat: what the provider answered, and the tools it asked for run on the project; the frames to hear a reply in.
    let chatted = s.poll_assistant();
    s.cowork_chat_flush();
    if s.assistant_busy() {
        tx.wake_after(Duration::from_millis(50));
    }
    // What agents asked of the project through the control port, each run as a command from a button is, and answered.
    let (agents, agents_due) = s.control_pump();
    if let Some(due) = agents_due {
        tx.wake_after(Duration::from_secs_f64(due));
    }
    // What a menu item asked of the clipboard (a copy to put on it, a paste to read from it).
    clipboard_io(s, tx);
    // The family documents' own: nothing yet (the plans' and the {3D} view's workers will be polled here).
    let designed = s.poll_families(tx) | revit::poll(s, tx);
    // The recovery copies' worker and timer, the swap warning, and a close that waited for a family document's answer.
    let guarded = guard::poll(s, tx);
    drawn || made || typed || ran || plugged || updated || flew || kept || talked || chatted || designed || guarded || agents || zoomed
}

/// Ctrl+K opens Find (or closes it) and Ctrl+, the settings. Delete deletes the selection; Ctrl+Z undoes, Ctrl+Shift+Z and Ctrl+Y do again
/// (Cmd on a Mac); Tab and Shift+Tab step through what lies under the pointer; Escape drops the letters of a shortcut that wait, then puts
/// the tool down, then clears the selection; with a tool in hand Enter finishes what it has picked and Backspace gives the last point back.
/// With a dialog open the keys are its. Then Revit's two-letter shortcuts, typed plainly (`WA`), and the chords the core's table names
/// (`Ctrl+0`, `F3`, `Ctrl+S`), in every view. A key none of these takes goes on to the window.
pub fn on_key(s: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    s.tick(tx.clock());
    // A Revit file being read holds the window still: the project that comes in replaces this one (`ui/revit.rs`).
    if s.importing() {
        return false;
    }
    // While a family document is shown its keys are its own (a project dialog Manage opened over it is `family_key`'s too).
    if s.families.active.is_some() {
        return family::on_key(s, key, tx);
    }
    // The question about unsaved changes and the recovery copies are windows of their own: no other dialog opens under them, Find and
    // Settings included.
    if s.guard_asking() {
        return false;
    }
    if key.mods.cmd && matches!(key.key, Key::Command('k')) {
        s.toggle_find();
        return true;
    }
    if key.mods.cmd && matches!(key.key, Key::Command(',')) {
        s.toggle_settings();
        return true;
    }
    // With a dialog open the keys are its.
    if s.dialogs.any() {
        return false;
    }
    // Flying, W, A, S, D, Q and E are the flight's, and Escape leaves it.
    if s.orbit_fly_key(key) {
        return true;
    }
    // Digits typed while a tool has a point picked are a length, and Tab goes on to the angle.
    if let Key::Text(text) = &key.key
        && !key.mods.cmd
    {
        if s.type_text(text) {
            return true;
        }
        // Space turns the door or the window about to be placed.
        if text == " " && s.flip_opening() {
            return true;
        }
    }
    // The Project Browser's focused row takes Enter, the arrows and Home/End before a tool finishes or a shortcut runs.
    if s.browser_key(key, tx) {
        return true;
    }
    match (&key.key, key.mods.cmd, key.mods.shift) {
        (Key::Tab, false, false) if s.typed_tab() => return true,
        (Key::Tab, false, back) => return s.step(back),
        (Key::Escape, false, _) => return s.drop_typed() || s.escape(),
        (Key::Enter, false, _) => return s.finish_tool(),
        (Key::Backspace, false, _) => return s.back_point(),
        (Key::Delete, false, _) => {
            s.delete_selection();
        }
        // The clipboard's keys are not in the shortcuts' table (egui has them as the system's copy, cut and paste events): what a field
        // has focused takes them itself, and these are for the model's selection.
        (Key::Command('c'), true, false) => {
            s.copy_selection(false);
        }
        (Key::Command('x'), true, false) => {
            s.copy_selection(true);
        }
        (Key::Command('v'), true, false) => s.paste_request(crate::clip::ctrl_v(s.view)),
        (Key::Command('z'), true, false) => {
            s.undo();
        }
        (Key::Command('z'), true, true) | (Key::Command('y'), true, _) => {
            s.redo();
        }
        // A letter or digit typed plainly, with no key held but Shift, is a shortcut's.
        (Key::Text(text), false, _) if !key.mods.alt && !key.mods.ctrl && !key.mods.logo => {
            return match (text.chars().next(), text.chars().count()) {
                (Some(c), 1) => s.type_key(c),
                _ => false,
            };
        }
        _ => return chord(s, key, tx),
    }
    clipboard_io(s, tx);
    true
}

/// What the clipboard asks of the system: the text a copy left goes on the system clipboard, and a paste asked for reads it and places what
/// it holds (this window's own copy where it holds none of BIMCraft's). A key and a menu item only ask; the `Tx` is here.
fn clipboard_io(s: &mut App, tx: &mut Tx) {
    if let Some(text) = s.take_clip_out() {
        tx.copy(text);
    }
    if let Some(mode) = s.take_paste_asked() {
        tx.read_clipboard(move |s: &mut App, content, _| s.pasted_text(Some(content.text().to_string()), mode));
    }
}

/// A chord the core's table names: the ones that ask for a file are the top bar's and the export's, the rest the app's own.
fn chord(s: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(action) = keys::written(&key.key, key.mods).and_then(|w| shortcuts::chord(&w)) else { return false };
    match action {
        "cmd.save" => topbar::save(s, tx),
        "cmd.open" => topbar::open(tx),
        "ui.file.save_as" => topbar::save_as(tx),
        "ui.file.export_pdf" => export::ask(s, tx, "pdf"),
        other => {
            s.run_action(other);
        }
    }
    true
}

#[cfg(test)]
mod clip_tests;
#[cfg(test)]
mod dialog_tests;
#[cfg(test)]
mod guard_tests;
#[cfg(test)]
mod keys_tests;
#[cfg(test)]
mod reading_tests;
#[cfg(test)]
mod swap_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tooling_tests;
#[cfg(test)]
mod underlay_tests;
#[cfg(test)]
mod workplane_tests;
