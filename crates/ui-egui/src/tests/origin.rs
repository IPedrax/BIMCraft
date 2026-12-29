//! The view's name in the corner of a plan, a section or an elevation: a working aid drawn on the screen, never in a drawing that is printed or exported, hidden
//! by a box in File > Settings that `settings.json` keeps. The old origin marker is gone: where the project's 0, 0 is is the
//! Internal Origin's mark, Site's in Visibility/Graphics, hidden until a view shows it.

use super::*;
use crate::settings::{Page, Settings};
use crate::style::canvas_pal;
use egui::{Color32, Shape};
use egui_kittest::kittest::NodeT;

/// Where the arms of a marker drawn from `o` end: its x arm in the canvas's red, its y arm in its green. Nothing else on the
/// screen is a line in those colours that starts at the origin.
fn arms(h: &Harness<BimApp>, o: Pos2) -> (Option<Pos2>, Option<Pos2>) {
    fn find(s: &Shape, o: Pos2, colour: Color32, out: &mut Option<Pos2>) {
        match s {
            Shape::LineSegment { points, stroke } if stroke.color == colour && points[0].distance(o) < 0.2 => *out = Some(points[1]),
            Shape::Vec(v) => v.iter().for_each(|s| find(s, o, colour, out)),
            _ => {}
        }
    }
    let (mut x, mut y) = (None, None);
    for c in &h.output().shapes {
        find(&c.shape, o, canvas_pal().error, &mut x);
        find(&c.shape, o, canvas_pal().context, &mut y);
    }
    (x, y)
}

/// The lettering of the marker's arms, X and Y, in the arms' colours.
fn letters(h: &Harness<BimApp>) -> Vec<String> {
    fn walk(s: &Shape, out: &mut Vec<String>) {
        match s {
            Shape::Text(t) if [canvas_pal().error, canvas_pal().context].contains(&t.fallback_color) => {
                out.push(t.galley.text().to_string())
            }
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    out.sort();
    out
}

/// Whether `name` is lettered in the plan canvas's bottom left corner, as the view's name is (the view control bar, whose scale and
/// detail level are in that corner too, is not it).
fn in_corner(h: &Harness<BimApp>, name: &str) -> bool {
    fn walk(s: &Shape, near: &dyn Fn(Pos2) -> bool, out: &mut Vec<String>) {
        match s {
            Shape::Text(t) if near(t.pos) => out.push(t.galley.text().to_string()),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, near, out)),
            _ => {}
        }
    }
    let view = h.state().view_rect;
    let near = |at: Pos2| at.x >= view.left() && at.x < view.left() + 80.0 && at.y > view.bottom() - 120.0 && at.y < view.bottom();
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|c| walk(&c.shape, &near, &mut out));
    out.iter().any(|t| t == name)
}

/// A way to build the app on a script: Rev's, or BIMCraft's own.
type Build = fn(&str) -> Harness<'static, BimApp>;

fn both_profiles() -> [(&'static str, Build); 2] {
    [("Rev", app), ("BIMCraft", bimcraft)]
}

#[test]
fn a_plan_shows_its_name_in_the_corner_until_the_settings_say_not_and_no_marker_of_its_own_at_the_origin() {
    for (profile, build) in both_profiles() {
        let mut h = build(BOX);
        assert!(h.state().show_view_name, "{profile}: on by default");
        assert!(in_corner(&h, "Level 1"), "{profile}");
        // The Internal Origin is Site's, hidden in Visibility/Graphics until a view shows it: the screen draws nothing there.
        let o = h.state().screen(P2(0.0, 0.0));
        assert_eq!(arms(&h, o), (None, None), "{profile}: no screen-only marker");
        assert!(letters(&h).is_empty(), "{profile}");
        h.state_mut().show_view_name = false;
        h.run();
        assert!(!in_corner(&h, "Level 1"), "{profile}: off, no name in the corner");
    }
}

#[test]
fn a_ceiling_plan_has_its_name_too_and_the_3d_view_does_not() {
    for (profile, build) in both_profiles() {
        let mut h = build(BOX);
        h.state_mut().open_sheet(Sheet::Ceiling(100000));
        h.run();
        assert_eq!(h.state().sheet, Sheet::Ceiling(100000), "{profile}");
        assert!(in_corner(&h, "Level 1 (Ceiling Plan)"), "{profile}: its name says what it is");
        shortcut(&mut h, "3D");
        assert_eq!(h.state().sheet, Sheet::View3D, "{profile}");
        assert!(!in_corner(&h, "Level 1"), "{profile}");
    }
}

#[test]
fn a_section_and_an_elevation_show_their_names_as_a_plan_does_until_the_settings_say_not() {
    for (profile, build) in both_profiles() {
        let mut h = build(&format!("{BOX}\nsection {{\"start\": [-1000,2000], \"end\": [9000,2000], \"name\": \"Across\"}}"));
        let across = ids(&h, "section")[0];
        h.state_mut().open_sheet(Sheet::Section(across));
        h.run();
        assert!(in_corner(&h, "Across"), "{profile}: a section's name, in the plan's label");
        // Compact, the view control bar is under the view, and the name sits in the view's own corner.
        h.state_mut().compact = true;
        h.run();
        assert!(in_corner(&h, "Across"), "{profile}: compact");
        h.state_mut().compact = false;
        h.state_mut().show_view_name = false;
        h.run();
        assert!(!in_corner(&h, "Across"), "{profile}: off, no name in the corner");
    }
}

#[test]
fn the_name_is_the_corner_s_wherever_the_plan_is() {
    let mut h = app("wall {\"points\": [[50000,50000],[58000,50000]]}");
    h.run();
    assert!(in_corner(&h, "Level 1"));
}

#[test]
fn the_box_in_settings_turns_the_name_off_and_the_file_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    for (profile, build) in both_profiles() {
        let _ = std::fs::remove_file(&file);
        let mut h = build(BOX);
        h.state_mut().use_settings(file.clone());
        h.state_mut().settings_page = Some(Page::Interface);
        h.run();
        assert!(h.query_by_label("Show the origin marker in plans").is_none(), "{profile}: Visibility/Graphics has it now");
        let label = "Show the view's name in the corner of plans, sections and elevations";
        let box_ = h.get_by_role_and_label(Role::CheckBox, label);
        assert_eq!(box_.accesskit_node().toggled(), Some(egui::accesskit::Toggled::True), "{profile}: on to begin with");
        box_.scroll_to_me();
        h.run();
        pick(&mut h, Role::CheckBox, label);
        assert!(!h.state().show_view_name, "{profile}");
        press(&mut h, "Close");
        assert!(!in_corner(&h, "Level 1"), "{profile}: the box took the name off the plan");
        let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(kept["view_name"].as_bool(), Some(false), "{profile}");
        let mut again = build(BOX);
        again.state_mut().use_settings(file.clone());
        again.run();
        assert!(!again.state().show_view_name && !in_corner(&again, "Level 1"), "{profile}");
    }
}

#[test]
fn file_new_and_open_keep_the_boxes() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app(BOX);
    h.state_mut().use_settings(dir.path().join("settings.json"));
    (h.state_mut().show_origin, h.state_mut().show_view_name) = (false, false);
    h.run();
    h.state_mut().reopened();
    h.run();
    assert!(!h.state().show_origin && !h.state().show_view_name, "a new project is drawn as the last was");
}

#[test]
fn a_settings_file_that_does_not_say_or_says_nonsense_leaves_both_on() {
    let mut h = app("");
    h.state_mut().use_settings(tempfile::tempdir().unwrap().path().join("settings.json"));
    let base = h.state().settings_kept.clone().unwrap();
    assert!(base.origin_marker && base.view_name, "on to begin with");
    for text in [json!({}), json!({"origin_marker": "no", "view_name": 0}), json!({"origin_marker": null, "view_name": [false]})] {
        let read = Settings::from_json(&text, base.clone());
        assert!(read.origin_marker && read.view_name, "{text}");
    }
    let read = Settings::from_json(&json!({"origin_marker": false}), base.clone());
    assert!(!read.origin_marker && read.view_name, "each is read on its own");
}

/// Pictures of the name in the corner of a plan and of a section, for a look (not a check):
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui view_name_shots -- --ignored`.
#[test]
#[ignore = "writes pictures"]
fn view_name_shots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!(
        "{BOX}\ndoor {{\"at\": [2000, 0]}}\nwindow {{\"at\": [5500, 0]}}\nsection {{\"start\": [-1000, 3000], \"end\": [9000, 3000], \"name\": \"Section 1\"}}\nsection {{\"start\": [-1000, -3000], \"end\": [9000, -3000], \"name\": \"North\"}}"
    );
    for (dark, light_canvas, look) in [(false, false, "light"), (true, false, "dark"), (true, true, "dark-light-canvas")] {
        for profile in [crate::style::Profile::Rev, crate::style::Profile::BimCraft] {
            let layout = if profile == crate::style::Profile::Rev { "ribbon" } else { "palette" };
            for (compact, cards) in [(false, "floating"), (true, "compact")] {
                let mut h = super::software::drawn(&script, profile, dark, light_canvas);
                h.state_mut().compact = compact;
                let save = |h: &mut Harness<BimApp>, name: &str| {
                    for _ in 0..40 {
                        h.run();
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    let file = format!("{look}-{layout}-{cards}-{name}.png");
                    h.render().unwrap().save(std::path::Path::new(&folder).join(file)).unwrap();
                };
                save(&mut h, "1-plan");
                for (i, id) in ids(&h, "section").into_iter().enumerate() {
                    h.state_mut().open_sheet(Sheet::Section(id));
                    save(&mut h, if i == 0 { "2-section" } else { "3-elevation" });
                }
            }
        }
    }
}
