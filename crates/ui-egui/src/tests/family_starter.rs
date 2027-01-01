//! A new window's host cut survives sketch editing, loading and placement.
use super::family_views::{editor, view};
use super::*;
use bimcraft_core::family::views::{Side, Which};
use bimcraft_core::render::{self, POCHE, View};
use bimcraft_core::step::{self, V};

#[test]
fn the_starter_void_can_be_edited_and_still_cuts_a_project_wall() {
    let mut h = wide(r#"wall {"points":[[0,0],[6000,0]]}"#);
    new_family_of(&mut h, "Window");
    type_into(&mut h, "Family name", "Starter Window");
    key(&mut h, Key::Enter);
    let front = Some(Which::Elevation(Side::Front));
    view(&mut h, front);
    let refs = |h: &Harness<BimApp>| editor(h).dimensions.iter().map(|d| (d.guid, d.refs.clone())).collect::<Vec<_>>();
    let before = refs(&h);
    h.get_by_label("4. Extrusion (void)").scroll_to_me();
    h.run();
    press(&mut h, "4. Extrusion (void)");
    press(&mut h, "Edit Extrusion");
    assert_eq!(editor(&h).views.shown, front);
    assert!(editor(&h).sketching());
    assert_eq!(editor(&h).sketch.as_ref().unwrap().sketch.lines.len(), 4);
    let locks = editor(&h).sketch_padlocks_shown();
    assert_eq!(locks.len(), 4);
    assert!(locks.iter().all(|(_, lock)| matches!(lock, crate::editor::sketch::Padlock::Had(_))));
    press(&mut h, "Finish Edit Mode");
    assert!(!editor(&h).sketching());
    assert_eq!(refs(&h), before);
    let family = editor(&h).draft_family().unwrap();
    assert_eq!(family.host_voids(&family.values("900", &Default::default()).unwrap()).unwrap().len(), 1);

    press(&mut h, "Load into Project and Close");
    assert!(h.state().active_family().is_none());
    let session = &mut h.state_mut().session;
    session.execute("window", &json!({"at":[3000,0],"family":"Starter Window","type":"900"})).unwrap();
    let viewport = View { scale: 0.25, cx: 3000., cy: 0., width: 800, height: 200, angle: 0. };
    let drawing = render::draw(&session.model, 100000, viewport);
    let rgba = render::rgba(&drawing, None).unwrap();
    let pixel = |p| {
        let (x, y) = viewport.px(p);
        let i = (y.round() as usize * viewport.width as usize + x.round() as usize) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let poche = [POCHE.0, POCHE.1, POCHE.2];
    assert_eq!(pixel(P2(4000., 60.)), poche, "wall beyond the jamb");
    assert_ne!(pixel(P2(3000., 60.)), poche, "opening clear of the centre panel");

    let file = step::parse(bimcraft_core::ifc::export(&session.model).as_bytes()).unwrap();
    let mut openings = file.entities.values().filter(|e| e.name == "IFCOPENINGELEMENT");
    let opening = openings.next().expect("the window's opening");
    assert!(openings.next().is_none());
    let entity = |v: &V| match v {
        V::Ref(id) => &file.entities[id],
        other => panic!("expected entity reference, got {other:?}"),
    };
    let shape = entity(&opening.args[6]);
    assert_eq!(shape.name, "IFCPRODUCTDEFINITIONSHAPE");
    let V::List(reps) = &shape.args[2] else { panic!("expected shape representations") };
    let body = reps.iter().map(entity).find(|r| r.args.get(1) == Some(&V::Str("Body".into()))).expect("the opening body");
    assert_eq!(body.name, "IFCSHAPEREPRESENTATION");
    let V::List(items) = &body.args[3] else { panic!("expected body items") };
    assert_eq!(items.len(), 1);
    assert_eq!(body.args[2], V::Str("SweptSolid".into()));
    assert_eq!(entity(&items[0]).name, "IFCEXTRUDEDAREASOLID");
}

/// Load an untouched 900 mm starter through the File menu. Its cutter must reach the concave side at the jamb on first placement.
fn place_a_new_starter_on_a_curved_wall(category: &str, command: &str, height: u16, sill: u16) {
    let mut h = wide("");
    new_family_of(&mut h, category);
    type_into(&mut h, "Family name", "Starter on Curve");
    key(&mut h, Key::Enter);
    press(&mut h, "Load into Project and Close");
    assert!(h.state().active_family().is_none());
    let session = &mut h.state_mut().session;
    session.execute("type", &json!({"category":"wall","name":"Wall 300","thickness":300})).unwrap();
    session.execute("type", &json!({"category":command,"name":"Nominal 900","width":900,"height":height,"sill":sill})).unwrap();
    let placed = session.execute("wall", &json!({"points":[[0,0],[4000,0]],"arc":180,"type":"Wall 300","height":3000})).unwrap();
    let wall = placed["ids"][0].as_u64().unwrap();
    session.execute("modify", &json!({"id":100000,"view_range":{"cut":1200}})).unwrap();
    let view = View { scale: 0.5, cx: 2000., cy: -2000., width: 800, height: 400, angle: 0. };
    let picks = |s: &Session| {
        let drawing = render::draw(&s.model, 100000, view);
        // First near the inner jamb, then central wall material, then beyond the jamb.
        [P2(2380., -1830.), P2(2380., -1980.), P2(2600., -1900.)].map(|p| drawing.pick(view.px(p), 0.0))
    };
    assert_eq!(picks(session), [Some(wall); 3]);
    let nominal =
        session.execute(command, &json!({"wall":wall,"at":[2000,-2000],"type":"Nominal 900","sill":sill})).unwrap()["id"].as_u64().unwrap();
    assert_eq!(picks(session), [Some(nominal), Some(nominal), Some(wall)], "nominal project {command}");
    session.execute("delete", &json!({"ids":[nominal]})).unwrap();
    let new = session.execute(command, &json!({"wall":wall,"at":[2000,-2000],"family":"Starter on Curve","type":"900"})).unwrap()["id"]
        .as_u64()
        .unwrap();
    assert_eq!(picks(session), [Some(new), Some(new), Some(wall)], "new 900 mm {command} on a 2 m radius host");
}

#[test]
fn the_new_window_starter_opens_the_curved_host_near_its_jamb() {
    place_a_new_starter_on_a_curved_wall("Window", "window", 1200, 900);
}

#[test]
fn the_new_door_starter_opens_the_curved_host_near_its_jamb() {
    place_a_new_starter_on_a_curved_wall("Door", "door", 2100, 0);
}
