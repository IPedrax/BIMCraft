//! Roof: Fascia in the 3D view: the eave under the cursor lights with the fascia a click adds, halftone; clicks add eaves to
//! the roof's fascia of that profile, which mitres at the corner, and a click on an eave that has it takes it off. In plan it
//! says where it works; it is offered under Roof in the Build panel.
use super::*;

const ROOF: &str = r#"family {"name": "Cornice", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [100, -200]}, {"start": [100, -200], "end": [100, 0]}, {"start": [100, 0], "end": [0, 0]}]}
roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30}"#;

fn the_roof(h: &Harness<BimApp>) -> (Id, bimcraft_core::model::Roof) {
    let id = ids(h, "roof")[0];
    match h.state().session.model.elements.get(id) {
        Some(bimcraft_core::model::Element::Roof(r)) => (id, r.clone()),
        _ => panic!("no roof"),
    }
}

fn hover(h: &mut Harness<BimApp>, q: [f64; 3]) -> Pos2 {
    let at = h.state().screen3(q);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    at
}

#[test]
fn fascia_lights_the_eave_under_the_cursor_and_clicks_add_and_take_off_its_eaves() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    assert_eq!(h.state().fascia_profile(), Some(("Cornice".to_string(), "Small".to_string())));
    let (id, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    // The south eave: the fascia shows halftone under it, out from its edge.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    let (ghost, removing) = h.state().fascia_ghost().map(|(t, r)| (t.to_vec(), r)).expect("the fascia to come, halftone");
    assert!(!removing && !ghost.is_empty());
    assert!(ghost.iter().flatten().all(|q| q[1] <= 1e-6 && q[2] <= z + 1e-6), "under the deck, out from the edge");
    let undo = h.state().session.history().len();
    click_at(&mut h, at);
    assert_eq!(h.state().session.history().len(), undo + 1, "one command");
    assert_eq!(the_roof(&h).1.fascias.len(), 1);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![0]);
    // The east eave joins the same fascia, mitred at the corner.
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!((f.len(), f[0].edges.clone()), (1, vec![0, 1]));
    // Back on the south eave, which has it: a click takes it off.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    assert_eq!(h.state().fascia_ghost().map(|g| g.1), Some(true), "it says it would take it off");
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![1]);
    let _ = id;
}

#[test]
fn fascia_is_listed_under_roof_and_says_where_it_works_in_plan() {
    let mut h = bimcraft(ROOF);
    press(&mut h, "Roof: Fascia");
    assert_eq!(h.state().tool, Tool::Fascia);
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.state().status.text.contains("3D"), "{}", h.state().status.text);
    assert!(the_roof(&h).1.fascias.is_empty());
}
