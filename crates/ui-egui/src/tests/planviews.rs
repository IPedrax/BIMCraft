//! Plan views besides a level's own, driven as a user drives them: Duplicate View on the View tab, DV, the Project Browser's
//! right-click menu, and annotation made in one.

use super::*;
use egui_kittest::kittest::NodeT;

const HOUSE: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
door {"at": [4000, 0]}
level {"elevation": 3000}"#;

fn views(h: &Harness<BimApp>) -> Vec<(Id, String)> {
    let m = &h.state().session.model;
    let plan_views = m.elements.iter().filter(|(_, e)| matches!(e, Element::PlanView(_)));
    plan_views.map(|(id, _)| (*id, m.view_name(*id).unwrap_or_default().to_string())).collect()
}

/// The first entry named `label` in the Project Browser: a button left of the views' tabs (Properties names a view too, but in a
/// label).
pub(super) fn in_browser<'a>(h: &'a Harness<BimApp>, label: &'a str) -> egui_kittest::Node<'a> {
    let entries = h
        .get_all_by_label(label)
        .filter(|n| n.rect().center().x < 290.0 && matches!(n.accesskit_node().role(), Role::Button | Role::DisclosureTriangle));
    entries.min_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y)).unwrap()
}

/// The Project Browser's row `label`, opened by a double click: it may lie below the palette's fold.
fn open_in_browser(h: &mut Harness<BimApp>, label: &str) {
    h.run_steps(15);
    in_browser(h, label).scroll_to_me();
    h.run();
    let pos = in_browser(h, label).rect().center();
    double_click_at(h, pos);
}

#[test]
fn browser_duplicates_an_elevation_and_opens_it_as_an_elevation() {
    for ceiling in [false, true] {
        let mut h = app(&format!("{HOUSE}\nelevation {{\"facing\": \"north\", \"name\": \"North Elevation\"}}"));
        let source = h.state().session.model.view_named("North Elevation").unwrap();
        let original = h.state().session.model.section(source).unwrap().clone();
        if ceiling {
            let level = h.state().session.model.levels()[0].0;
            h.state_mut().open_sheet(Sheet::Ceiling(level));
            h.run();
        }
        in_browser(&h, "North Elevation").scroll_to_me();
        h.run();
        in_browser(&h, "North Elevation").click_secondary();
        h.run();
        assert!(h.query_by_label("Duplicate").is_some());
        assert!(h.query_by_label("Duplicate with Detailing").is_some());
        assert!(h.query_by_label("Duplicate as Dependent").is_none());
        assert_eq!(h.query_by_label("Show as Underlay").is_some(), !ceiling);
        press(&mut h, "Duplicate");
        let m = &h.state().session.model;
        let copy = m.view_named("North Elevation Copy 1").unwrap();
        assert_ne!(m.guid(copy), m.guid(source));
        assert!(matches!(m.elements.get(copy), Some(Element::Elevation(_))));
        assert_eq!(h.state().sheet, Sheet::Section(copy));
        let mut expected = original.clone();
        expected.name = "North Elevation Copy 1".into();
        assert_eq!(m.section(copy), Some(&expected));
        assert_eq!(m.section(source), Some(&original));
        assert!(views(&h).is_empty());
        assert!(h.get_all_by_label("North Elevation Copy 1").count() >= 2);
        h.state_mut().run("scale", json!({"view": copy, "scale": 50})).unwrap();
        h.run();
        assert_eq!(h.state().session.model.section(source), Some(&original));
        assert_eq!(h.state().session.model.section(copy).unwrap().graphics.scale, Some(50.0));
        // Opening the Browser row again keeps its elevation type and independent settings.
        h.state_mut().open_sheet(Sheet::Section(source));
        h.run();
        open_in_browser(&mut h, "North Elevation Copy 1");
        assert_eq!(h.state().sheet, Sheet::Section(copy));
    }
}

#[test]
fn browser_duplicates_a_section_and_opens_it_as_a_section() {
    for ceiling in [false, true] {
        let mut h = app(r#"section {"name": "Building cut", "start": [0,0], "end": [8000,0], "depth": 6000}"#);
        let source = h.state().session.model.view_named("Building cut").unwrap();
        let original = h.state().session.model.section(source).unwrap().clone();
        if ceiling {
            let level = h.state().session.model.levels()[0].0;
            h.state_mut().open_sheet(Sheet::Ceiling(level));
            h.run();
        }
        // Sections sit below the plan groups: an accessible row can still be clipped by the Browser's scroll area.
        in_browser(&h, "Building cut").scroll_to_me();
        h.run();
        // Re-query after scrolling so the right click uses the row's visible position.
        in_browser(&h, "Building cut").click_secondary();
        h.run();
        assert!(h.query_by_label("Duplicate").is_some(), "the section's context menu should offer Duplicate (ceiling: {ceiling})");
        assert!(h.query_by_label("Duplicate with Detailing").is_some());
        assert!(h.query_by_label("Duplicate as Dependent").is_none());
        assert_eq!(h.query_by_label("Show as Underlay").is_some(), !ceiling);
        press(&mut h, "Duplicate");

        let m = &h.state().session.model;
        let copy = m.view_named("Building cut Copy 1").unwrap();
        assert_ne!(m.guid(copy), m.guid(source));
        assert_eq!(h.state().sheet, Sheet::Section(copy));
        let mut expected = original.clone();
        expected.name = "Building cut Copy 1".into();
        assert_eq!(m.section(copy), Some(&expected));
        assert_eq!(m.section(source), Some(&original));
        assert!(views(&h).is_empty());
        assert!(h.get_all_by_label("Building cut Copy 1").count() >= 2, "the copy is listed in the Browser and its tab");
    }
}

#[test]
fn browser_duplicates_sections_and_elevations_with_their_notes() {
    for view in [
        r#"section {"name": "Source view", "start": [0,0], "end": [8000,0], "depth": 6000}"#,
        r#"elevation {"name": "Source view", "facing": "north"}"#,
    ] {
        let note = r#"text {"view": "Source view", "at": [1000,2000], "text": "Detail note"}"#;
        let mut h = app(&format!("{HOUSE}\n{view}\n{note}"));
        let source = h.state().session.model.view_named("Source view").unwrap();
        in_browser(&h, "Source view").scroll_to_me();
        h.run();
        in_browser(&h, "Source view").click_secondary();
        h.run();
        press(&mut h, "Duplicate with Detailing");

        let m = &h.state().session.model;
        let copy = m.view_named("Source view Copy 1").unwrap();
        assert_eq!(h.state().sheet, Sheet::Section(copy));
        let notes: Vec<_> = m
            .elements
            .values()
            .filter_map(|e| match e {
                Element::Text(n) if n.text == "Detail note" => Some(n.view),
                _ => None,
            })
            .collect();
        assert_eq!(notes.len(), 2);
        assert!(notes.contains(&m.guid(source)));
        assert!(notes.contains(&m.guid(copy)));
    }
}

#[test]
fn duplicate_view_on_the_view_tab_makes_a_plan_view_and_opens_it() {
    let mut h = app(HOUSE);
    press(&mut h, "View");
    press(&mut h, "Duplicate View");
    press(&mut h, "Duplicate");
    let made = views(&h);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].1, "Level 1 Copy 1");
    assert_eq!(h.state().sheet, Sheet::Plan(made[0].0), "the copy is the view on screen");
    // With detailing, and as a dependent, from the copy now on screen.
    press(&mut h, "Duplicate View");
    press(&mut h, "Duplicate as Dependent");
    let names: Vec<String> = views(&h).into_iter().map(|(_, n)| n).collect();
    assert!(names.contains(&"Level 1 Copy 1 Dependent 1".to_string()), "{names:?}");
    assert_eq!(h.state().sheet, Sheet::Plan(views(&h).iter().find(|(_, n)| n.ends_with("Dependent 1")).unwrap().0), "and it is on screen");
}

#[test]
fn dp_duplicates_the_plan_on_screen_and_a_ceiling_plan_stays_a_ceiling_plan() {
    let mut h = app(HOUSE);
    shortcut(&mut h, "DP");
    assert_eq!(views(&h).len(), 1);
    let copy = views(&h)[0].0;
    h.state_mut().sheet = Sheet::Ceiling(copy);
    h.run();
    shortcut(&mut h, "DP");
    assert_eq!(views(&h).len(), 2);
    assert!(matches!(h.state().sheet, Sheet::Ceiling(id) if id != copy), "{:?}", h.state().sheet);
    // On a schedule it is a schedule's; on a sheet, which has no duplicate yet, it says so.
    h.state_mut().open_sheet(Sheet::Schedule("door"));
    h.run();
    shortcut(&mut h, "DP");
    assert!(matches!(h.state().sheet, Sheet::Table(_)), "{:?}", h.state().sheet);
    let sheet = h.state_mut().run("sheet", json!({"number": "A101"})).and_then(|r| r["id"].as_u64()).unwrap();
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    shortcut(&mut h, "DP");
    assert_eq!(views(&h).len(), 2);
    assert!(h.state().status.error && h.state().status.text.contains("open a plan"), "{}", h.state().status.text);
}

#[test]
fn tag_all_in_a_duplicate_tags_that_view_and_not_the_levels_plan() {
    let mut h = app(HOUSE);
    shortcut(&mut h, "DP");
    let copy = views(&h)[0].0;
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Tag", "Tag All");
    press(&mut h, "OK");
    let guid = h.state().session.model.guid(copy);
    let tags: Vec<Option<_>> = h
        .state()
        .session
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Tag(t) => Some(t.view),
            _ => None,
        })
        .collect();
    assert_eq!(tags, vec![Some(guid)], "the door's tag is in the copy");
}

#[test]
fn the_project_browser_lists_plan_views_and_deletes_one_from_its_right_click_menu() {
    let mut h = app_wide(HOUSE);
    shortcut(&mut h, "DP");
    let (copy, name) = views(&h).remove(0);
    h.state_mut().sheet = Sheet::Plan(h.state().session.model.levels()[0].0);
    h.run();
    // Listed under Floor Plans and under Ceiling Plans, beside its tab.
    assert_eq!(h.get_all_by_label(&name).count(), 3);
    // A right click offers the duplicates, and Delete for a plan view.
    in_browser(&h, &name).click_secondary();
    h.run();
    for item in ["Duplicate", "Duplicate with Detailing", "Duplicate as Dependent", "Delete"] {
        assert!(h.query_by_label(item).is_some(), "{item}");
    }
    press(&mut h, "Delete");
    assert!(views(&h).is_empty() && h.state().session.model.elements.get(copy).is_none());
}

#[test]
fn a_levels_own_plan_offers_delete_which_delete_refuses_while_elements_use_it() {
    let mut h = app(HOUSE);
    in_browser(&h, "Level 1").click_secondary();
    h.run();
    assert!(h.query_by_label("Duplicate").is_some());
    assert!(h.query_by_label("Delete").is_some(), "a level's plan deletes its level");
    press(&mut h, "Delete");
    assert!(h.state().status.error, "the walls still stand on it");
    assert!(h.state().session.model.levels().iter().any(|(_, l)| l.name == "Level 1"));
}

#[test]
fn a_plan_views_properties_name_its_level_and_a_dependents_name_its_parent() {
    let mut h = app(HOUSE);
    shortcut(&mut h, "DP");
    assert!(h.query_by_label("View Name").is_some());
    assert!(h.query_by_label("Edit View Range").is_some(), "an independent view has its own range");
    press(&mut h, "View");
    press(&mut h, "Duplicate View");
    press(&mut h, "Duplicate as Dependent");
    h.run();
    assert!(h.query_by_label("Parent View").is_some());
    assert!(h.query_by_label("Edit View Range").is_none(), "a dependent follows its parent's range");
    // Visibility/Graphics is its parent's to open.
    let vg = h.get_by_label("Visibility/Graphics");
    assert!(vg.accesskit_node().is_disabled());
}

#[test]
fn a_plan_in_the_window_carries_no_title_of_its_own_as_the_tab_names_it() {
    let s = app(HOUSE);
    let model = Arc::clone(&s.state().session.model);
    let level = model.levels()[0].0;
    let view = bimcraft_core::render::plan(&model, level, 800, 600).view;
    let mut cache = crate::canvas::PlanCache::default();
    for ceiling in [false, true] {
        let d = cache.drawing(&model, level, view, ceiling);
        assert_ne!(d.owners.last(), Some(&None), "nothing is lettered at its bottom left (ceiling: {ceiling})");
    }
}

#[test]
fn a_plan_paints_the_scan_it_sees() {
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-scan-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("floor.xyz");
    let floor: String =
        (0..=50).flat_map(|i| (0..=50).map(move |k| format!("{} {} 0.5 255 0 0\n", f64::from(i) * 0.04, f64::from(k) * 0.04))).collect();
    std::fs::write(&path, floor).unwrap();
    let mut h = app(&format!("{HOUSE}\npoint_cloud {}", json!({"path": path, "origin": "file"})));
    h.run();
    let loaded = h.state().canvas.drawing.pictures.textures().len();
    assert_eq!(loaded, 1, "the scan's picture is on the card");
}

#[test]
fn a_wall_drawn_over_a_scan_snaps_to_where_the_plan_cuts_it_unless_manage_snaps_says_not() {
    use bimcraft_core::snap::Kind;
    let dir = std::env::temp_dir().join(format!("bimcraft-ui-snap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("face.xyz");
    // A scanned wall face a metre south of the house (clear of the Options Bar floating over the view's top), along x from
    // 2 m to 6 m and 2 m tall.
    let face: String =
        (0..=100).flat_map(|i| (0..=50).map(move |k| format!("{} -1 {}\n", 2.0 + f64::from(i) * 0.04, f64::from(k) * 0.04))).collect();
    std::fs::write(&path, face).unwrap();
    let mut h = app(&format!("{HOUSE}\npoint_cloud {}", json!({"path": path, "origin": "file"})));
    tool(&mut h, "Wall");
    let f = hover(&mut h, P2(4010.0, -970.0)).unwrap();
    assert_eq!((f.kind, f.at), (Kind::Point, P2(4000.0, -1000.0)));
    key(&mut h, egui::Key::Escape);
    press(&mut h, "Manage");
    press(&mut h, "Snaps");
    pick(&mut h, Role::CheckBox, "Point Cloud");
    press(&mut h, "Close");
    assert!(!h.state().snaps.cloud);
    tool(&mut h, "Wall");
    assert_ne!(hover(&mut h, P2(4010.0, -970.0)).map(|f| f.kind), Some(Kind::Point));
}

#[test]
fn a_rooms_outline_stays_lit_without_being_found_again_until_the_model_changes() {
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0, 0], [4000, 0], [4000, 4000], [0, 4000], [0, 0]]})).unwrap();
    let id = |made: serde_json::Value| made["id"].as_u64().unwrap() as bimcraft_core::model::Id;
    let bounded = id(s.execute("room", &json!({"point": [2000, 2000]})).unwrap());
    let open = id(s.execute("room", &json!({"point": [9000, 9000]})).unwrap());
    let wall = s.model.elements.iter().find_map(|(i, e)| matches!(e, bimcraft_core::model::Element::Wall(_)).then_some(*i)).unwrap();
    let mut cache = crate::canvas::PlanCache::default();
    let lit = [wall, bounded, open];
    let found = cache.room_outlines(&s.model, &lit);
    assert!(!found.contains_key(&wall), "only rooms have one");
    for room in [bounded, open] {
        let Some(bimcraft_core::model::Element::Room(r)) = s.model.elements.get(room) else { panic!("a room") };
        assert_eq!(found[&room], s.model.room_outline(r), "what the model says it covers");
    }
    assert!(found[&bounded].1 && !found[&open].1);
    let kept = found[&bounded].0.as_ptr();
    assert_eq!(cache.room_outlines(&s.model, &lit)[&bounded].0.as_ptr(), kept, "the next frame finds nothing");
    let before = cache.room_outlines(&s.model, &lit)[&bounded].0.clone();
    s.execute("wall", &json!({"points": [[2000, 0], [2000, 4000]]})).unwrap();
    let Some(bimcraft_core::model::Element::Room(r)) = s.model.elements.get(bounded) else { panic!("a room") };
    let after = &cache.room_outlines(&s.model, &lit)[&bounded];
    assert_eq!(*after, s.model.room_outline(r), "an edit is seen");
    assert_ne!(after.0, before, "the wall split the room");
}

#[test]
fn the_browser_lists_the_same_from_the_lookup_as_from_every_element() {
    let mut s = Session::new();
    s.script(bimcraft_core::sample::SAMPLE).unwrap();
    let level = s.model.levels()[0].0;
    s.execute("duplicate_view", &json!({"view": level})).unwrap();
    let scanned = |m: &bimcraft_core::model::Model| -> Vec<bimcraft_core::model::Id> {
        m.elements
            .iter()
            .filter(|(_, e)| matches!(e, bimcraft_core::model::Element::PlanView(v) if m.same(v.level, level)))
            .map(|(i, _)| *i)
            .collect()
    };
    let _ = s.model.lookup();
    let looked: Vec<_> = s.model.plan_views(level).into_iter().map(|(i, _)| i).collect();
    assert!(!looked.is_empty());
    assert_eq!(looked, scanned(&s.model));
}

/// The 3D views of the project, by name.
fn views_3d(h: &Harness<BimApp>) -> Vec<(Id, bimcraft_core::model::View3D)> {
    let m = &h.state().session.model;
    m.elements.iter().filter_map(|(id, e)| if let Element::View3D(v) = e { Some((*id, v.clone())) } else { None }).collect()
}

#[test]
fn browser_duplicates_the_3d_view_as_it_is_looked_at_and_opens_the_copy() {
    let mut h = app(HOUSE);
    h.state_mut().open_3d(None);
    h.run();
    assert!(views_3d(&h).is_empty(), "nothing has made the default 3D view yet");
    // Turned by hand: the default view stores none of it, the copy all of it.
    let turned = {
        let cam = h.state_mut().orbit.camera.as_mut().expect("the 3D view has its camera");
        cam.azimuth = 30.0;
        cam.elevation = 20.0;
        *cam
    };
    h.run();
    in_browser(&h, "{3D}").scroll_to_me();
    h.run();
    in_browser(&h, "{3D}").click_secondary();
    h.run();
    assert!(h.query_by_label("Duplicate with Detailing").is_some());
    assert!(h.query_by_label("Duplicate as Dependent").is_none(), "a 3D view has no dependents");
    press(&mut h, "Duplicate");
    let made = views_3d(&h);
    assert_eq!(made.len(), 1, "the copy alone: the default view is still not made");
    let (copy, view) = &made[0];
    assert_eq!(view.name, "{3D} Copy 1");
    assert_eq!((view.azimuth, view.elevation), (30.0, 20.0));
    let frame = view.parallel_frame.expect("what it showed is kept");
    assert_eq!(frame.target, turned.target);
    assert!((frame.height - f64::from(turned.height) / turned.scale).abs() < 1e-6);
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert_eq!(h.state().active_3d(), Some(*copy), "the copy is the 3D view on screen");
    h.run();
    let shown = h.state().orbit.camera.expect("the copy has its camera");
    assert!((shown.azimuth - 30.0).abs() < 1e-6 && (shown.elevation - 20.0).abs() < 1e-6, "it opens as it was left: {shown:?}");
    assert!((shown.scale - turned.scale).abs() <= turned.scale * 1e-6, "{} against {}", shown.scale, turned.scale);
    assert!(h.get_all_by_label("{3D} Copy 1").count() >= 1, "the Browser lists it");
}

#[test]
fn duplicate_view_on_the_view_tab_and_dp_copy_the_3d_view_on_screen() {
    let mut h = app(HOUSE);
    h.state_mut().run("camera", json!({"name": "Entry", "eye": [-4000.0, -4000.0, 1600.0], "target": [4000.0, 3000.0, 1200.0]}));
    let entry = h.state().session.model.view_named("Entry").unwrap();
    h.state_mut().open_3d(Some(entry));
    h.run();
    press(&mut h, "View");
    press(&mut h, "Duplicate View");
    assert!(h.query_by_label("Duplicate with Detailing").is_some());
    assert!(h.query_by_label("Duplicate as Dependent").is_none(), "a 3D view has no dependents, so the menu offers none");
    press(&mut h, "Duplicate");
    let m = &h.state().session.model;
    let copy = m.view_named("Entry Copy 1").expect("the copy is made");
    assert_eq!(h.state().active_3d(), Some(copy));
    let (Some(Element::View3D(a)), Some(Element::View3D(b))) = (m.elements.get(entry), m.elements.get(copy)) else { panic!() };
    let near = |p: [f64; 3], q: [f64; 3]| p.iter().zip(q).all(|(x, y)| (x - y).abs() < 1.0);
    let (ca, cb) = (a.camera.unwrap(), b.camera.unwrap());
    assert!(near(ca.eye, cb.eye) && near(ca.target, cb.target), "it stands where the source does: {ca:?} {cb:?}");
    assert_eq!(a.lens(), b.lens());
    h.run();
    shortcut(&mut h, "DP");
    assert!(h.state().session.model.view_named("Entry Copy 1 Copy 1").is_some(), "DP copies the 3D view on screen too");
}
