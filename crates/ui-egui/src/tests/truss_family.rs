//! A truss family in the Family Editor: New Family > Trusses opens a sample truss, Web draws lines held to its chords, a web is
//! dragged, typed and made to repeat, and the family loaded is the one a truss type names.
use super::family_drag_move::{ed, press_and_move, release, status};
use super::family_views::{click_family, editor};
use super::*;
use crate::editor::select_box::{How, Picked};
use bimcraft_core::family::{Category, Expr, Family};

/// A new truss family, in its plan: 7200 long, its peak 1800 high at 3600, its panels 1800.
fn new() -> Harness<'static, BimApp> {
    let mut h = app("");
    h.state_mut().new_family(Category::Truss);
    h.run();
    h.run();
    h
}

fn family(h: &Harness<BimApp>) -> Family {
    editor(h).stored().unwrap()
}

/// Its webs: foot, head and whether each repeats.
fn webs(h: &Harness<BimApp>) -> Vec<(String, String, bool)> {
    let said = |e: &Expr| match e {
        Expr::Number(v) => v.to_string(),
        Expr::Formula(f) => f.clone(),
    };
    family(h).webs.iter().map(|w| (said(&w.bottom), said(&w.top), w.repeat)).collect()
}

fn web(foot: &str, head: &str, repeat: bool) -> (String, String, bool) {
    (foot.into(), head.into(), repeat)
}

fn draw(h: &mut Harness<BimApp>, points: &[[f64; 2]]) {
    press(h, "Web");
    for p in points {
        click_family(h, [p[0], p[1], 0.0]);
    }
    key(h, Key::Escape);
    key(h, Key::Escape);
}

fn typed(h: &mut Harness<BimApp>, label: &str, text: &str) {
    type_into(h, label, text);
    key(h, Key::Enter);
    h.run();
}

#[test]
fn webs_are_lines_from_chord_to_chord_that_flex_with_the_truss() {
    let mut h = new();
    assert!(editor(&h).is_truss() && webs(&h).is_empty(), "{}", status(&h));
    for no in ["Extrusion", "Connector", "Cut Geometry", "Model Line"] {
        assert!(h.query_by_label(no).is_none(), "a truss family is flat: no {no}");
    }
    // The Fink's left W, chained: a little off the chords and off the thirds.
    draw(&mut h, &[[1810.0, 880.0], [2390.0, 20.0], [3590.0, 1780.0]]);
    let fink = [web("Peak * 2 / 3", "Peak / 2", false), web("Peak * 2 / 3", "Peak", false)];
    assert_eq!(webs(&h), fink, "{}", status(&h));
    // One step of the history for each line drawn, held to the chords in it.
    h.state_mut().family_undo();
    h.run();
    assert_eq!(webs(&h), fink[..1]);
    h.state_mut().family_redo();
    h.run();
    assert_eq!(webs(&h), fink);
    // Another web's foot, drawn near this one's, is this one's.
    draw(&mut h, &[[2410.0, 0.0], [5400.0, 900.0]]);
    assert_eq!(webs(&h)[2], web("Peak * 2 / 3", "Peak + (Span - Peak) / 2", false));
}

#[test]
fn a_web_is_dragged_by_its_end_typed_in_properties_and_made_to_repeat() {
    let mut h = new();
    draw(&mut h, &[[1800.0, 0.0], [1800.0, 900.0]]);
    assert_eq!(webs(&h), [web("Peak / 2", "Peak / 2", false)]);
    // Its head along the top chord, to the peak.
    let at = press_and_move(&mut h, [1800.0, 900.0, 0.0], [1790.0, 880.0, 0.0], Modifiers::NONE);
    release(&mut h, at);
    assert_eq!(webs(&h), [web("Peak / 2", "Peak", false)], "{}", status(&h));
    ed(&mut h).selection.apply(&[Picked::Symbol(0)], How::Replace);
    h.run();
    typed(&mut h, "Foot", "Peak / 3");
    assert_eq!(webs(&h), [web("Peak / 3", "Peak", false)], "{}", status(&h));
    // A number typed stays the number, and one off the truss is refused, saying so.
    typed(&mut h, "Foot", "1000");
    assert_eq!(webs(&h), [web("1000", "Peak", false)]);
    typed(&mut h, "Head", "9000");
    assert_eq!(webs(&h), [web("1000", "Peak", false)]);
    assert!(status(&h).contains("head") && status(&h).contains("9000"), "{}", status(&h));
    // In every panel: where it is drawn, from 1800 to 3600, is the panel next to the peak.
    typed(&mut h, "Foot", "Peak / 2");
    // The ribbon's and Properties' do the same.
    let boxes = h.query_all_by_role_and_label(Role::CheckBox, "In Every Panel").collect::<Vec<_>>();
    assert_eq!(boxes.len(), 2);
    boxes[1].click();
    drop(boxes);
    h.run();
    h.run();
    assert_eq!(webs(&h), [web("0", "Panel", true)], "{}", status(&h));
    assert!(editor(&h).stored().unwrap().check(&|_| true).is_ok());
}

#[test]
fn a_family_drawn_and_loaded_is_the_one_a_truss_type_takes() {
    let mut h = new();
    ed(&mut h).views.lines.repeats = true;
    draw(&mut h, &[[1800.0, 0.0], [2700.0, 1350.0], [3600.0, 0.0]]);
    assert_eq!(webs(&h), [web("0", "Panel / 2", true), web("Panel", "Panel / 2", true)]);
    let name = editor(&h).title().to_string();
    press(&mut h, "Load into Project");
    h.run();
    assert!(h.state().session.model.families[&name].is_truss(), "{}", status(&h));
    h.state_mut().run("type", json!({"category": "truss", "name": "Warren 2x4", "family": name}));
    assert_eq!(h.state().session.model.types.truss["Warren 2x4"].family, name, "{}", status(&h));
    // Opened again it is the same, and nothing of it is a component to place.
    let was = h.state().session.model.families[&name].clone();
    h.state_mut().edit_family(&name);
    h.run();
    h.run();
    let bare = |f: &Family| f.webs.iter().map(|w| (w.guid, w.bottom.clone(), w.top.clone(), w.repeat)).collect::<Vec<_>>();
    assert_eq!(bare(&family(&h)), bare(&was));
    // The canvas draws it: no ready-made family of the project is refused in the editor either.
    for name in bimcraft_core::truss::starters::LAYOUTS.map(|(_, n)| n) {
        h.state_mut().edit_family(name);
        h.run();
        h.run();
        assert_eq!(editor(&h).problem(), None, "{name}");
    }
    assert!(h.state().placing().is_none_or(|(f, _)| f != name));
}

/// Pictures of the template and of Type Properties, for a look (not a check): `BIMCRAFT_SHOTS=/dir`.
#[test]
#[ignore]
fn truss_family_shots() {
    use crate::style::Profile::{BimCraft, Rev};
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    for (name, profile, dark) in [("rev-light", Rev, false), ("rev-dark", Rev, true), ("bim-light", BimCraft, false)] {
        let mut h = super::software::drawn("", profile, dark, false);
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            for _ in 0..4 {
                h.run();
            }
            h.render().unwrap().save(format!("{folder}/{what}--{name}.png")).unwrap();
        };
        h.state_mut().new_family_dialog = Some(crate::editor::Template::Of(Category::Truss));
        shot(&mut h, "1-new-family");
        h.state_mut().new_family_dialog = None;
        // Feet, as most of those who asked for it work in.
        h.state_mut().run("units", json!({"length": "ft-in"}));
        h.state_mut().new_family(Category::Truss);
        shot(&mut h, "2-template");
        for (family, what) in [("Fink Truss", "3-fink"), ("Howe Truss", "4-howe")] {
            h.state_mut().edit_family(family);
            shot(&mut h, what);
            ed(&mut h).selection.apply(&[Picked::Symbol(2)], How::Replace);
            shot(&mut h, &format!("{what}-web"));
        }
        press(&mut h, "Family Types");
        shot(&mut h, "5-family-types");
        press(&mut h, "Cancel");
    }
}
