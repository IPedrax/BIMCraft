//! The family window's tools (slice 6): the Create, Modify and Clipboard rows of buttons (a button runs one method of `App`, as the other rows
//! do), the Options Bar of the tool in hand (its prompt, its switches and the boxes Rotate's angle, Scale's factor and Offset's distance are
//! typed in, and the nested types Component may place), what the tool lays over the canvas (`layers`: points, lines, the selection where a
//! click would put it, Measure's ruler and its reading), and the clipboard's keys.

use rune::tok::{Theme, type_};
use rune::{Color, El, FileDialogOptions, Key, KeyEvent, LineCap, Shape, Tx, canvas as shapes, row, text};
use rune_kit::{Kit, TextInput};

use super::window::button;
use crate::app::App;
use crate::family::FamilyDoc;
use crate::family::tools::{Hand, Paste, Tool, create, marks, modify};
use crate::lang::t;
use crate::paint::Palette;

/// A row of buttons that goes on to the next line where the window is not wide enough for it.
fn wrapped(key: &'static str, th: &Theme) -> El {
    row().key(key).w_full().padding(6.0).gap(6.0).fill(th.card).flex_wrap()
}

/// Reference Plane, Reference Line, the symbols Detail draws, the connectors, Component and Load Family.
fn create_row(doc: &FamilyDoc, th: &Theme) -> El {
    let hand = &doc.tools.hand;
    let mut r = wrapped("family-tools-create", th);
    r = r.child(button(
        "family-tool-plane".into(),
        t("Reference Plane").to_string(),
        matches!(hand, Some(Hand::Datum { line: false, .. })),
        th,
        |s: &mut App, _: &mut Tx| {
            s.family_datum_tool(false);
        },
    ));
    r = r.child(button(
        "family-tool-ref-line".into(),
        t("Reference Line").to_string(),
        matches!(hand, Some(Hand::Datum { line: true, .. })),
        th,
        |s: &mut App, _: &mut Tx| {
            s.family_datum_tool(true);
        },
    ));
    for (part, key, label) in create::PARTS {
        r = r.child(button(format!("family-tool-{key}"), t(label).to_string(), false, th, move |s: &mut App, _: &mut Tx| {
            s.family_add_symbol(part);
        }));
    }
    for (kind, key, label) in create::KINDS {
        r = r.child(button(format!("family-tool-{key}"), t(label).to_string(), false, th, move |s: &mut App, _: &mut Tx| {
            s.family_add_connector(kind);
        }));
    }
    r = r.child(button(
        "family-tool-component".into(),
        t("Component").to_string(),
        matches!(hand, Some(Hand::Component { .. })),
        th,
        |s: &mut App, _: &mut Tx| {
            s.family_component_tool();
        },
    ));
    r.child(button("family-tool-load".into(), t("Load Family").to_string(), false, th, |_: &mut App, tx: &mut Tx| {
        let options = FileDialogOptions { title: t("Load Family").to_string(), ..Default::default() }
            .filter(t("BIMCraft family"), &bimcraft_core::files::FAMILIES);
        tx.open_file(options, |s: &mut App, answer, _| match answer {
            Ok(Some(path)) => {
                s.family_nest_file(&path);
            }
            Ok(None) => {}
            Err(why) => s.message = Some(why.to_string()),
        });
    }))
}

/// The Modify tools and Measure.
fn modify_row(doc: &FamilyDoc, th: &Theme) -> El {
    let hand = &doc.tools.hand;
    let mut r = wrapped("family-tools-modify", th);
    for tool in modify::ALL {
        let lit = matches!(hand, Some(Hand::Modify(h)) if h.same(&tool));
        r = r.child(button(format!("family-tool-{}", tool.key()), t(tool.label()).to_string(), lit, th, move |s: &mut App, _: &mut Tx| {
            s.family_modify_tool(tool);
        }));
    }
    r.child(button(
        "family-tool-measure".into(),
        t("Measure").to_string(),
        matches!(hand, Some(Hand::Measure(_))),
        th,
        |s: &mut App, _: &mut Tx| {
            s.family_measure_tool();
        },
    ))
}

/// Copy, Cut and Paste (the keys Ctrl+C, Ctrl+X and Ctrl+V do the same, through the system clipboard).
fn clipboard_row(doc: &FamilyDoc, th: &Theme) -> El {
    let copy = |cut: bool| {
        move |s: &mut App, tx: &mut Tx| {
            s.family_copy(cut);
            if let Some(text) = s.take_family_clip_out() {
                tx.copy(text);
            }
        }
    };
    let paste = |how: Paste| {
        move |s: &mut App, _: &mut Tx| {
            s.family_pasted(None, how);
        }
    };
    wrapped("family-tools-clipboard", th)
        .child(button("family-clip-copy".into(), t("Copy to Clipboard").to_string(), false, th, copy(false)))
        .child(button("family-clip-cut".into(), t("Cut to Clipboard").to_string(), false, th, copy(true)))
        .child(button("family-clip-paste".into(), t("Paste from Clipboard").to_string(), doc.tool_pasting(), th, paste(Paste::Manual)))
        .child(button("family-clip-same".into(), t("Aligned to Same Place").to_string(), false, th, paste(Paste::SamePlace)))
        .child(button("family-clip-view".into(), t("Aligned to Current View").to_string(), false, th, paste(Paste::CurrentView)))
}

/// A switch of the Options Bar, by what `App::family_tool_option` calls it.
fn toggle(key: &'static str, label: &str, on: bool, th: &Theme) -> El {
    button(format!("family-opt-{key}"), t(label).to_string(), on, th, move |s: &mut App, _: &mut Tx| s.family_tool_option(key))
}

/// A box of the Options Bar. `which` says which of the document's boxes it is (`angle`, `factor`, `offset`).
fn field(kit: &Kit, doc: &FamilyDoc, which: &'static str, label: &str, hint: &str) -> El {
    let edit = match which {
        "angle" => &doc.tools.angle,
        "factor" => &doc.tools.factor,
        _ => &doc.tools.offset,
    };
    TextInput::new(edit)
        .label(t(label).to_string())
        .placeholder(hint.to_string())
        .width(Some(72.0))
        .on_edit(move |s: &mut App| match s.families.active_doc_mut() {
            Some(d) => match which {
                "angle" => &mut d.tools.angle,
                "factor" => &mut d.tools.factor,
                _ => &mut d.tools.offset,
            },
            None => &mut s.palette.scratch,
        })
        .on_submit(move |s: &mut App, _: &mut Tx| {
            if which == "angle" {
                s.family_rotate_typed();
            }
        })
        .build(kit)
        .key(format!("family-opt-{which}"))
}

/// What the tool in hand asks: its prompt, and what can be set before the click.
fn options(s: &App, doc: &FamilyDoc, th: &Theme) -> Option<El> {
    let hand = doc.tools.hand.as_ref()?;
    let o = &doc.tools.options;
    let kit = Kit::neutral(s.dark());
    let mut r = wrapped("family-tools-options", th).center_y();
    r = r.child(text(hand.prompt(o)).key("family-prompt").font(type_::LABEL).color(th.text_secondary));
    match hand {
        Hand::Modify(Tool::Move { copy, .. }) => {
            r = r.child(toggle("constrain", "Constrain", o.constrain, th));
            if *copy {
                r = r.child(toggle("multiple", "Multiple", o.multiple, th));
            }
        }
        Hand::Modify(Tool::Rotate { placing, .. }) => {
            r = r.child(field(&kit, doc, "angle", "Angle:", "°"));
            r = r.child(button("family-opt-place".into(), t("Place Centre").to_string(), *placing, th, |s: &mut App, _: &mut Tx| {
                s.family_place_centre();
            }));
            r = r.child(toggle("rotate-copy", "Copy", o.rotate_copy, th));
        }
        Hand::Modify(Tool::Mirror { .. }) => r = r.child(toggle("mirror-copy", "Copy", o.mirror_copy, th)),
        Hand::Modify(Tool::Scale { .. }) => {
            r = r.child(button("family-opt-graphical".into(), t("Graphical").to_string(), !o.numerical, th, |s: &mut App, _: &mut Tx| {
                s.family_tool_numerical(false);
            }));
            r = r.child(button("family-opt-numerical".into(), t("Numerical").to_string(), o.numerical, th, |s: &mut App, _: &mut Tx| {
                s.family_tool_numerical(true);
            }));
            r = r.child(field(&kit, doc, "factor", "Scale:", "2"));
        }
        Hand::Modify(Tool::Offset) => {
            r = r.child(field(&kit, doc, "offset", "Offset:", s.session.model.units.name()));
            r = r.child(toggle("offset-copy", "Copy", o.offset_copy, th));
        }
        Hand::Component { family, type_name } => {
            if let Some(f) = doc.family() {
                for (i, (name, ty)) in create::nested_types(f).into_iter().enumerate() {
                    let lit = name == *family && ty == *type_name;
                    let label = format!("{name} : {ty}");
                    r = r.child(button(format!("family-opt-nested-{i}"), label, lit, th, move |s: &mut App, _: &mut Tx| {
                        s.family_component_is(&name, &ty);
                    }));
                }
            }
        }
        _ => {}
    }
    Some(r)
}

/// The rows the tools take over the canvas: Create, Modify, Clipboard, and the Options Bar of the tool in hand.
pub fn bars(s: &App, doc: &FamilyDoc, th: &Theme) -> Vec<El> {
    let mut rows = vec![create_row(doc, th), modify_row(doc, th), clipboard_row(doc, th)];
    rows.extend(options(s, doc, th));
    rows
}

fn circle(c: (f32, f32), radius: f32) -> Vec<[f32; 2]> {
    (0..16)
        .map(|k| {
            let a = std::f32::consts::TAU * (k as f32) / 16.0;
            [c.0 + radius * a.cos(), c.1 + radius * a.sin()]
        })
        .collect()
}

fn stroke(shape: Shape, pts: Vec<[f32; 2]>, closed: bool, width: f32, color: Color) -> Shape {
    shape.stroke_with(pts, closed, width, LineCap::Round, color)
}

/// What the tool in hand, or the drag held, lays over the canvas (the tool's points, lines, ghosts, ruler and its reading); none while
/// there is nothing to draw.
pub fn layers(s: &App, doc: &FamilyDoc) -> Vec<El> {
    if doc.scene.on || (doc.tools.hand.is_none() && doc.tools.moving.is_none()) {
        return Vec::new();
    }
    let m = marks(doc, s.session.model.units);
    if m.is_empty() {
        return Vec::new();
    }
    let pal = Palette::dark();
    let mut shape = Shape::new();
    for [a, b] in &m.ghosts {
        shape = stroke(shape, vec![[a.0, a.1], [b.0, b.1]], false, 1.5, pal.hover);
    }
    for [a, b] in &m.lines {
        shape = stroke(shape, vec![[a.0, a.1], [b.0, b.1]], false, 1.5, pal.accent);
    }
    for c in &m.dots {
        shape = stroke(shape, circle(*c, 5.0), true, 2.0, pal.accent);
    }
    for c in &m.squares {
        let pts = vec![[c.0 - 4.0, c.1 - 4.0], [c.0 + 4.0, c.1 - 4.0], [c.0 + 4.0, c.1 + 4.0], [c.0 - 4.0, c.1 + 4.0]];
        shape = stroke(shape, pts, true, 2.0, pal.accent);
    }
    let mut out = vec![shapes(shape).key("family-tool-marks").inert().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))];
    if let Some((at, said)) = m.label {
        out.push(text(said).key("family-tool-reading").font(type_::LABEL).color(pal.accent).inert().pin(
            Some(at.0),
            Some(at.1),
            None,
            None,
        ));
    }
    out
}

/// Ctrl+C, Ctrl+X and Ctrl+V over the document: Copy and Cut hold what is selected and put its text on the system clipboard; Paste reads
/// the system clipboard, so a copy made in another window is known for what it is. True when it was one of them.
pub fn clipboard_key(s: &mut App, key: &KeyEvent, tx: &mut Tx) -> bool {
    if !key.mods.cmd || key.mods.shift {
        return false;
    }
    match key.key {
        Key::Command('c') => {
            s.family_copy(false);
        }
        Key::Command('x') => {
            s.family_copy(true);
        }
        Key::Command('v') => {
            tx.read_clipboard(|s: &mut App, content, _| {
                s.family_pasted(Some(content.text().to_string()), Paste::Manual);
            });
            return true;
        }
        _ => return false,
    }
    if let Some(text) = s.take_family_clip_out() {
        tx.copy(text);
    }
    true
}

#[cfg(test)]
mod tests;
