//! Sketch mode in the family window, driven as a person drives it, headless: Rune's `Runtime` on the app's real state and view. Create
//! Extrusion's button (on the ribbon's Create tab) begins a sketch and its bars take the ribbon's place, the pointer over the canvas draws
//! with a shape from the Draw row, Finish Edit Mode makes the form and the ribbon is back, and Cancel Edit Mode leaves the draft as it was.

use std::time::Duration;

use bimcraft_core::family::Category;
use bimcraft_core::geom::P2;
use rune::{Env, Runtime};

use crate::app::App;
use crate::family::sketch::plane;
use crate::ui::family::tests::find_on_ribbon;
use crate::ui::{on_key, poll, view};

fn window() -> Runtime<App> {
    let mut rt = Runtime::new(App::sample(), view, (1280.0, 900.0), Env::new(true, 1.0));
    rt.on_key = Some(on_key);
    rt.poll = Some(poll);
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt.update(|s, _| {
        s.new_family(Category::Furniture);
    });
    for _ in 0..3 {
        rt.frame(0.0);
    }
    rt
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let at = find_on_ribbon(rt, key).unwrap_or_else(|| panic!("an element keyed {key}"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.2);
    }
}

/// Frames of 0.2 s, with a moment between them for the thread, until the plan shown is made for the canvas's size as it is now.
fn settled(rt: &mut Runtime<App>) {
    for _ in 0..1000 {
        rt.frame(0.2);
        let done = rt.state.families.active_doc().is_some_and(|d| {
            d.views.current().is_some_and(|m| m.size == [d.views.size.0 as u32, d.views.size.1 as u32]) && !d.views.busy()
        });
        if done {
            for _ in 0..3 {
                rt.frame(0.2);
            }
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the plan was never made: {:?}", rt.state.families.active_doc().and_then(|d| d.views.error.clone()));
}

fn text_of(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text)
}

/// Plane point `q` of the plane being sketched on, as a window point: the canvas's middle is what `find` gives, and its size is what the
/// layout told the document.
fn on_plane(rt: &Runtime<App>, q: P2) -> (f32, f32) {
    let doc = rt.state.families.active_doc().expect("a document");
    let frame = doc.sketch.form.as_ref().and_then(|s| s.frame(doc.family()?, &doc.sketch_values())).expect("a plane");
    let px = plane::in_made(doc.views.current().expect("a view"), &frame, q);
    let (cx, cy) = rt.find("family-canvas").expect("the canvas");
    (cx - doc.views.size.0 / 2.0 + px.0, cy - doc.views.size.1 / 2.0 + px.1)
}

fn click(rt: &mut Runtime<App>, q: P2) {
    let at = on_plane(rt, q);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    for _ in 0..3 {
        rt.frame(0.2);
    }
}

fn forms(rt: &Runtime<App>) -> usize {
    rt.state.families.active_doc().and_then(|d| d.family()).map_or(0, |f| f.forms.len())
}

fn lines(rt: &Runtime<App>) -> usize {
    rt.state.families.active_doc().and_then(|d| d.sketch.form.as_ref()).map_or(0, |s| s.lines.lines.len())
}

#[test]
fn create_extrusion_draws_with_the_pointer_and_finish_edit_mode_makes_the_form() {
    let mut rt = window();
    settled(&mut rt);
    assert!(
        find_on_ribbon(&mut rt, "family-create-extrusion").is_some() && rt.find("family-sketch-finish").is_none(),
        "the Create tab, no sketch"
    );
    tap(&mut rt, "family-create-extrusion");
    assert!(rt.find("family-sketch-finish").is_some() && rt.find("family-create-extrusion").is_none(), "the sketch's bars take its place");
    assert!(
        rt.find("family-ribbon-tabs").is_none() && rt.find("family-ribbon-properties").is_some(),
        "the ribbon keeps Select and Properties alone"
    );
    assert_eq!(text_of(&rt, "family-sketch-title").as_deref(), Some("Modify | Create Extrusion"));
    // The bars' layout has changed the canvas: the plan is made again for it before the pointer is used.
    settled(&mut rt);
    tap(&mut rt, "family-sketch-shape-rectangle");
    for q in [P2(-1000.0, -800.0), P2(-600.0, -500.0)] {
        click(&mut rt, q);
    }
    assert_eq!(lines(&rt), 4, "{:?}", rt.state.message);
    assert_eq!(forms(&rt), 1, "nothing in the draft until Finish");
    tap(&mut rt, "family-sketch-finish");
    assert_eq!(forms(&rt), 2, "{:?}", rt.state.message);
    assert!(
        find_on_ribbon(&mut rt, "family-create-extrusion").is_some() && rt.find("family-sketch-finish").is_none(),
        "the Create tab is back"
    );
    // The form made is selected, and Edit on it is offered.
    assert!(find_on_ribbon(&mut rt, "family-edit-form").is_some());
}

#[test]
fn cancel_edit_mode_leaves_the_draft_as_it_was_and_a_refusal_is_said_in_the_strip() {
    let mut rt = window();
    settled(&mut rt);
    tap(&mut rt, "family-create-extrusion");
    settled(&mut rt);
    // Finish with no lines: refused, said, the sketch still open.
    tap(&mut rt, "family-sketch-finish");
    assert!(rt.find("family-sketch-finish").is_some(), "still sketching");
    assert!(text_of(&rt, "family-message").is_some_and(|m| m.contains("no lines")), "{:?}", text_of(&rt, "family-message"));
    tap(&mut rt, "family-sketch-cancel");
    assert!(find_on_ribbon(&mut rt, "family-create-extrusion").is_some() && rt.find("family-sketch-finish").is_none());
    assert_eq!(forms(&rt), 1);
    assert!(!rt.state.families.active_doc().is_some_and(|d| d.unsaved()));
}

#[test]
fn a_sweep_has_its_path_and_profile_buttons_a_revolve_its_axis_line_and_a_blend_its_top() {
    let mut rt = window();
    settled(&mut rt);
    tap(&mut rt, "family-create-sweep");
    assert!(
        rt.find("family-sketch-part-path").is_some()
            && rt.find("family-sketch-part-profile").is_some()
            && rt.find("family-sketch-pick-path").is_some()
    );
    assert!(rt.find("family-sketch-axis").is_none() && rt.find("family-sketch-twist-left").is_none());
    tap(&mut rt, "family-sketch-cancel");
    tap(&mut rt, "family-create-revolve");
    assert!(rt.find("family-sketch-axis").is_some());
    tap(&mut rt, "family-sketch-cancel");
    tap(&mut rt, "family-create-blend");
    assert!(rt.find("family-sketch-part-blend").is_some() && rt.find("family-sketch-twist-left").is_some());
    assert_eq!(text_of(&rt, "family-sketch-twist").as_deref(), Some("Twist: 0"));
    tap(&mut rt, "family-sketch-twist-left");
    assert_eq!(text_of(&rt, "family-sketch-twist").as_deref(), Some("Twist: 1"));
    tap(&mut rt, "family-sketch-part-blend");
    assert_eq!(text_of(&rt, "family-sketch-title").as_deref(), Some("Modify | Create Blend Top Boundary"));
}
