//! A drawing under the palette's rows (`props::panel::Block`): its title, the picture to scale whose patches take a press (the layers of a wall's type
//! with the lines it can be located by, the four ways a door opens, a floor's slope presets), and the line under it. A press is `App::palette_block`.

use rune::tok::{Theme, type_};
use rune::{Color, El, col, el, text};

use crate::app::App;
use crate::paint::{Palette, rgb8};
use crate::props::panel::Block;

/// The block: title, picture and note. A picture with no patch (a floor with no slope arrow) is only its note.
pub fn block(b: &Block, th: &Theme) -> El {
    let pal = Palette::dark();
    let ink = rgb8(60, 60, 60);
    let p = &b.picture;
    let kind = b.kind;
    let mut c = col().key(format!("block-{kind}")).w_full().gap(4.0).child(text(b.title.clone()).font(type_::LABEL).color(th.text));
    if !p.patches.is_empty() {
        let mut frame = el().key(format!("block-{kind}-picture")).w(p.width).h(p.height).fill(pal.paper);
        if !p.hint.is_empty() {
            frame = frame.child(text(p.hint.clone()).font(type_::LABEL).color(ink).inert().pin(Some(4.0), Some(2.0), None, None));
        }
        for (i, q) in p.patches.iter().enumerate() {
            let [x, y, w, h] = q.rect;
            let (arg, fill) = (q.arg, rgb8(q.fill[0], q.fill[1], q.fill[2]));
            let patch = el()
                .key(format!("block-{kind}-patch-{i}"))
                .label(q.name.clone())
                .pin(Some(x), Some(y), None, None)
                .w(w.max(1.0))
                .h(h.max(1.0));
            let patch = if q.bar > 0.0 {
                // A line: a press near it is its, so the rectangle is wider than the bar.
                let (bw, bh) = if w < h { (q.bar, h) } else { (w, q.bar) };
                patch.fill(Color::TRANSPARENT).center().child(el().size(bw, bh).fill(fill))
            } else {
                patch.fill(fill)
            };
            let patch = if q.picked { patch.border(2.0, pal.accent) } else { patch };
            // The layers of a type are no place to press (their arg is past every line): no control for a screen reader either.
            frame = frame.child(if arg == usize::MAX {
                patch
            } else {
                patch.on_press(move |s: &mut App| {
                    s.palette_block(kind, arg);
                })
            });
        }
        for (i, (x, y, words)) in p.labels.iter().enumerate() {
            frame = frame.child(text(words.clone()).key(format!("block-{kind}-label-{i}")).font(type_::LABEL).color(ink).inert().pin(
                Some(*x),
                Some(*y),
                None,
                None,
            ));
        }
        c = c.child(frame);
    }
    if !b.note.is_empty() {
        c = c.child(text(b.note.clone()).font(type_::LABEL).color(th.text_secondary).wrap());
    }
    c
}
