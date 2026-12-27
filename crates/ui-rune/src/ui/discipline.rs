//! The discipline dialogs, drawn: one widget for every `Discipline` (`discipline.rs`), from what the dialog says is on it. Tabs over the
//! sections, a section's rows of cells (words, boxes, lists, check boxes, buttons), then what the dialog notes and what stopped it, then
//! its foot. A handler only calls a method of `App` (`app/discipline.rs`); a refusal is said inside the dialog, where no status line can
//! cover it.

use rune::{Color, El, FileDialogOptions, Phase, ScrollSpec, Tx, canvas, col, el, memo, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Dialog, Kit, SegmentedControl, Select, SelectAppearance, TextArea, TextInput};

use crate::app::App;
use crate::discipline::{Cell, Discipline, Foot, Gesture, Picture};
use crate::lang::t;
use crate::paint::{Palette, rgb8};

/// Whose dialog it is: the project's (`App::dialogs`) or the family document's (`FamilyDoc::dialogs`). The widget is the same; what a
/// handler calls on `App` is not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Project,
    Family,
}

impl Route {
    fn press(self, s: &mut App, action: &str, arg: usize) -> bool {
        match self {
            Route::Project => s.discipline_press(action, arg),
            Route::Family => s.family_dialog_press(action, arg),
        }
    }

    fn toggle(self, s: &mut App, pick: usize) {
        match self {
            Route::Project => s.discipline_toggle(pick),
            Route::Family => s.family_dialog_toggle(pick),
        }
    }

    fn close_list(self, s: &mut App) {
        match self {
            Route::Project => s.discipline_close_list(),
            Route::Family => s.family_dialog_close_list(),
        }
    }

    fn choose(self, s: &mut App, pick: usize, option: usize) {
        match self {
            Route::Project => s.discipline_choose(pick, option),
            Route::Family => s.family_dialog_choose(pick, option),
        }
    }

    fn picked(self, s: &mut App, action: &str, arg: usize, path: std::path::PathBuf) -> bool {
        match self {
            Route::Project => s.discipline_picked(action, arg, path),
            Route::Family => s.family_dialog_picked(action, arg, path),
        }
    }

    fn saved(self, s: &mut App, action: &str, path: std::path::PathBuf) -> bool {
        match self {
            Route::Project => s.discipline_saved(action, path),
            Route::Family => s.family_dialog_saved(action, path),
        }
    }

    fn gesture(self, s: &mut App, id: usize, gesture: Gesture) {
        match self {
            Route::Project => s.discipline_gesture(id, gesture),
            Route::Family => s.family_dialog_gesture(id, gesture),
        }
    }

    fn edit(self, s: &mut App, i: usize) -> &mut rune::TextEdit {
        match self {
            Route::Project => s.dialogs.discipline_edit(i),
            Route::Family => s.family_dialog_edit(i),
        }
    }

    fn submit(self, s: &mut App) {
        if self == Route::Project {
            s.discipline_submit();
        }
    }

    fn close(self, s: &mut App) {
        match self {
            Route::Project => s.close_dialogs(),
            Route::Family => {
                s.family_dialog_close();
            }
        }
    }
}

/// A dialog to draw: what it says is on it, the list of it that is open, and whose it is.
pub struct Shown<'a> {
    pub dialog: &'a dyn Discipline,
    pub open: Option<usize>,
    pub route: Route,
}

/// A picture to scale: each patch takes a press (Shift adds to what is picked), the labels sit where the dialog said.
fn picture(p: &Picture, route: Route, k: &Kit) -> El {
    let pal = Palette::dark();
    let ink = rgb8(60, 60, 60);
    let mut frame = el().key("discipline-picture").w(p.width).h(p.height).fill(pal.paper);
    frame = frame.child(text(p.hint.clone()).font(k.ty.caption()).color(ink).inert().pin(Some(8.0), Some(4.0), None, None));
    for (i, q) in p.patches.iter().enumerate() {
        let [x, y, w, h] = q.rect;
        let arg = q.arg;
        let fill = rgb8(q.fill[0], q.fill[1], q.fill[2]);
        let patch =
            el().key(format!("discipline-patch-{i}")).label(q.name.clone()).pin(Some(x), Some(y), None, None).w(w.max(1.0)).h(h.max(1.0));
        let patch = if q.bar > 0.0 {
            // A line: a press near it is its, so the rectangle is wider than the bar.
            let (bw, bh) = if w < h { (q.bar, h) } else { (w, q.bar) };
            patch.fill(Color::TRANSPARENT).center().child(el().size(bw, bh).fill(fill))
        } else {
            patch.fill(fill)
        };
        let patch = if q.picked { patch.border(2.0, pal.accent) } else { patch };
        frame = frame.child(patch.on_press_tx(move |s: &mut App, tx: &mut Tx| {
            let add = tx.mods().shift;
            route.press(s, if add { "pick_add" } else { "pick" }, arg);
        }));
    }
    for (i, (x, y, words)) in p.labels.iter().enumerate() {
        frame = frame.child(text(words.clone()).key(format!("discipline-label-{i}")).font(k.ty.caption()).color(ink).inert().pin(
            Some(*x),
            Some(*y),
            None,
            None,
        ));
    }
    frame
}

/// A box typed in.
fn field(edit: usize, name: &str, hint: &str, width: f32, o: &Shown, k: &Kit) -> El {
    let Some(e) = o.dialog.edit(edit) else { return el() };
    let route = o.route;
    TextInput::new(e)
        .label(name.to_string())
        .placeholder(hint.to_string())
        .width(Some(width))
        .on_edit(move |s: &mut App| route.edit(s, edit))
        .build(k)
        .key(format!("discipline-edit-{edit}"))
}

/// A box of several lines.
fn area(edit: usize, name: &str, hint: &str, width: f32, rows: usize, o: &Shown, k: &Kit) -> El {
    let Some(e) = o.dialog.edit(edit) else { return el() };
    let route = o.route;
    TextArea::new(e)
        .label(name.to_string())
        .placeholder(hint.to_string())
        .width(Some(width))
        .rows(rows)
        .on_edit(move |s: &mut App| route.edit(s, edit))
        .on_submit(move |s: &mut App, _: &mut Tx| route.submit(s))
        .build(k)
        .key(format!("discipline-area-{edit}"))
}

/// A list to choose from, its choices opened over the dialog when it is the one open.
fn pick(i: usize, width: f32, o: &Shown, k: &Kit, layer: &mut Vec<El>) -> El {
    let Some(choice) = o.dialog.choice(i) else { return el() };
    let route = o.route;
    let current = choice.current.and_then(|c| choice.options.get(c)).map(String::as_str);
    let options = choice.options.clone();
    Select::new(format!("discipline-pick-{i}"), &choice.options)
        .label(choice.name.clone())
        .current(current)
        .appearance(SelectAppearance::Field)
        .width(width)
        .open(o.open == Some(i))
        .on_toggle(move |s: &mut App| route.toggle(s, i))
        .on_close(move |s: &mut App| route.close_list(s))
        .on_choose(move |s: &mut App, picked: &str, _: &mut Tx| {
            if let Some(option) = options.iter().position(|name| name == picked) {
                route.choose(s, i, option);
            }
        })
        .build(k, layer)
}

fn cell(c: &Cell, o: &Shown, k: &Kit, layer: &mut Vec<El>) -> El {
    let route = o.route;
    match c {
        Cell::Text { text: words, strong, width } => {
            let color = if *strong { k.c.text_base } else { k.c.text_muted };
            text(words.clone()).font(k.ty.ui).color(color).wrap().w(*width)
        }
        Cell::Field { edit, name, hint, width } => field(*edit, name, hint, *width, o, k),
        Cell::Area { edit, name, hint, width, rows } => area(*edit, name, hint, *width, *rows, o, k),
        Cell::Pick { pick: i, width } => pick(*i, *width, o, k, layer),
        Cell::Button { action, arg, label, on } => {
            let (action, arg) = (*action, *arg);
            Button::new(label.clone())
                .disabled(!*on)
                .on_press(move |s: &mut App| {
                    route.press(s, action, arg);
                })
                .build(k)
                .key(format!("discipline-{action}-{arg}"))
        }
        Cell::Open { action, arg, label, on, kinds } => {
            let (action, arg, kinds, title) = (*action, *arg, *kinds, label.clone());
            Button::new(label.clone())
                .disabled(!*on)
                .on_press_tx(move |_: &mut App, tx: &mut Tx| {
                    let options = FileDialogOptions { title: title.clone(), ..Default::default() };
                    let options = if kinds.is_empty() { options } else { options.filter(t("Files of this kind"), kinds) };
                    tx.open_file(options, move |s: &mut App, answer, _| match answer {
                        Ok(Some(path)) => {
                            route.picked(s, action, arg, path);
                        }
                        Ok(None) => {}
                        Err(why) => s.message = Some(why.to_string()),
                    });
                })
                .build(k)
                .key(format!("discipline-{action}-{arg}"))
        }
        Cell::Canvas { id, width, height, label, live } => {
            let (id, live) = (*id, *live);
            let key = format!("discipline-canvas-{id}");
            let dark = k.dark;
            let drawn = memo(key.clone(), (id, o.dialog.stamp(id), dark), || {
                canvas(o.dialog.drawing(id, dark).unwrap_or_default()).inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            });
            let cell = el().key(key).w(*width).h(*height).label(label.clone()).clip_soft(0.0).child(drawn);
            if !live {
                return cell;
            }
            cell.on_drag(move |s: &mut App, d, _| {
                let g = match d.phase {
                    Phase::Down => Gesture::Down { x: d.x, y: d.y },
                    Phase::Move => Gesture::Move { x: d.x, y: d.y, dx: d.dx, dy: d.dy },
                    _ => Gesture::Up { x: d.x, y: d.y, dx: d.dx, dy: d.dy, cancelled: d.cancelled() },
                };
                route.gesture(s, id, g);
            })
            .on_wheel(move |s: &mut App, e, _| {
                route.gesture(s, id, Gesture::Wheel { x: e.x, y: e.y, dy: e.dy * 0.002 });
                true
            })
        }
        Cell::Check { action, arg, label, on, enabled } => {
            let (action, arg) = (*action, *arg);
            let check = Checkbox::new(*on).label(label.clone()).disabled(!*enabled).on_toggle(move |s: &mut App| {
                route.press(s, action, arg);
            });
            check.build(k).key(format!("discipline-{action}-{arg}"))
        }
    }
}

/// A button of the foot. One that asks for a file opens the system's dialog first and tells the dialog where.
fn foot(f: &Foot, route: Route, k: &Kit) -> El {
    let (action, label, file, filters) = (f.action, f.label.clone(), f.file.clone(), f.filters);
    let b = Button::new(label.clone()).disabled(!f.on);
    let b = if f.primary { b.variant(ButtonVariant::Submit) } else { b };
    let b = match file {
        None => b.on_press(move |s: &mut App| {
            route.press(s, action, 0);
        }),
        Some(name) => b.on_press_tx(move |s: &mut App, tx: &mut Tx| {
            // A new save attempt clears the dialog's previous complaint before the system's dialog opens.
            route.press(s, action, 0);
            let mut options = FileDialogOptions { title: label.clone(), file_name: Some(name.clone()), ..Default::default() };
            for (kind, extensions) in filters {
                options = options.filter(*kind, extensions);
            }
            tx.save_file(options, move |s: &mut App, answer, _| match answer {
                Ok(Some(path)) => {
                    route.saved(s, action, path);
                }
                Ok(None) => {}
                Err(why) => s.message = Some(why.to_string()),
            });
        }),
    };
    b.build(k).key(format!("discipline-foot-{action}"))
}

/// The project's dialog's scrim and panel, when one is open.
pub fn dialog(s: &App, k: &Kit, layer: &mut Vec<El>) {
    let Some(o) = &s.dialogs.discipline else { return };
    shown(&Shown { dialog: &*o.dialog, open: o.open, route: Route::Project }, k, layer);
}

/// A dialog's scrim and panel, the project's or a document's.
pub fn shown(o: &Shown, k: &Kit, layer: &mut Vec<El>) {
    let (d, route) = (o.dialog, o.route);
    let mut body = col().key("discipline-body").w_full().padding(16.0).gap(10.0);
    let tabs = d.tabs();
    if !tabs.is_empty() {
        body = body.child(
            SegmentedControl::new(&tabs, Some(d.tab()))
                .fit()
                .on_pick(move |s: &mut App, i: usize, _: &mut Tx| {
                    route.press(s, "tab", i);
                })
                .build(k)
                .key("discipline-tabs"),
        );
    }
    let about = d.about();
    if !about.is_empty() {
        body = body.child(text(about).font(k.ty.caption()).color(k.c.text_muted).wrap().w_full());
    }
    if let Some(pic) = d.picture() {
        body = body.child(picture(&pic, route, k));
    }
    for (si, section) in d.sections().iter().enumerate() {
        if !section.title.is_empty() {
            body = body.child(
                text(section.title.clone()).key(format!("discipline-title-{si}")).font(k.ty.ui).color(k.c.text_base).wrap().w_full(),
            );
        }
        for (ri, cells) in section.rows.iter().enumerate() {
            let built: Vec<El> = cells.iter().map(|c| cell(c, o, k, layer)).collect();
            body = body.child(row().key(format!("discipline-row-{si}-{ri}")).gap(8.0).center_y().children(built));
        }
    }
    let mut status = col().key("discipline-status").w_full().px(16.0).gap(4.0);
    for note in d.notes() {
        status = status.child(text(format!("\u{2022} {note}")).font(k.ty.ui).color(k.c.text_muted).wrap().w_full());
    }
    if let Some(why) = d.error() {
        status = status.child(text(why.to_string()).key("discipline-error").font(k.ty.ui).color(k.c.danger.fg).wrap().w_full());
    }
    let feet: Vec<El> = d.foot().iter().map(|f| foot(f, route, k)).collect();
    let footer = row().key("discipline-footer").w_full().padding(16.0).gap(8.0).justify_end().children(feet);
    let scrolled = body.shrink().min_h(0.0).scroll(ScrollSpec::default());
    let scrolled = if d.scrolls_both() { scrolled.scroll_xy() } else { scrolled };
    Dialog::new(d.dialog_key(), d.title())
        .width(d.width())
        .fit()
        .open(true)
        .on_close(move |s: &mut App| route.close(s))
        .child(scrolled)
        .child(status)
        .child(footer)
        .build(k, layer);
}
