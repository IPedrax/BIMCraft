//! Fascias in IFC: each fascia a covering of its roof (`IfcCovering` USERDEFINED, object type FASCIA, as IFC has no value
//! for one), its body a closed face set for each run it is built along, its GlobalId from the fascia's GUID, its Tag its
//! Mark; related to its roof and contained in the roof's storey, typed by its profile's type, with its own values and
//! quantities. The writer is the wall sweeps' (`ifc/coverings.rs`). Read through the STEP file's entity references.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::ifc::{self, Origin, Schema};
use crate::ifc_sweep_tests::{File, bounds, near, reference, refs};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A 4 m square hip roof, 30°, its edges south 0, east 1, north 2, west 3, the profile family "Cornice": 100 out by 200
/// down from its origin (type `Small`), 150 by 300 (`Large`), and a fascia type of each, named as it.
fn hip() -> (Session, Id) {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Cornice", "category": "profile",
               "parameters": [{"name": "Depth", "kind": "length", "value": 100}, {"name": "Height", "kind": "length", "value": 200}],
               "types": {"Small": {}, "Large": {"Depth": 150, "Height": 300}},
               "profile": [{"start": [0, 0], "end": [0, "-Height"]}, {"start": [0, "-Height"], "end": ["Depth", "-Height"]},
                           {"start": ["Depth", "-Height"], "end": ["Depth", 0]}, {"start": ["Depth", 0], "end": [0, 0]}]}),
    );
    for t in ["Small", "Large"] {
        run(&mut s, "type", json!({"category": "fascia", "name": t, "profile": "Cornice", "profile_type": t}));
    }
    let id =
        run(&mut s, "roof", json!({"boundary": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "slope": 30}))["id"].as_u64().unwrap() as Id;
    (s, id)
}

fn fascia_guid(s: &Session, id: Id, i: usize) -> String {
    let Some(crate::model::Element::Roof(r)) = s.model.elements.get(id) else { panic!("no roof") };
    format!("'{}'", ifc::compress(r.fascias[i].guid.as_u128()))
}

#[test]
fn a_fascia_is_a_user_defined_fascia_covering_of_its_roof_one_item_for_each_run() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small", "mark": "F1"}));
    let f = File::read(&ifc::export(&s.model));
    let c = f.of("IFCCOVERING");
    assert_eq!(c.len(), 1, "one product for the fascia, round all four eaves");
    let a = f.args(c[0]);
    assert_eq!(a[0], fascia_guid(&s, id, 0));
    assert_eq!([a[2].as_str(), a[4].as_str(), a[7].as_str(), a[8].as_str()], ["'Small'", "'FASCIA'", "'F1'", ".USERDEFINED."]);
    let items = f.items(c[0]);
    let built = crate::fascia::built(&s.model, id);
    assert_eq!(items.len(), 4);
    for (item, piece) in items.iter().zip(&built) {
        assert_eq!(f.class(*item), "IFCTRIANGULATEDFACESET");
        assert!(near(bounds(f.points(c[0], *item)), bounds(piece.tris.iter().flatten().copied())));
    }
    let covers = f.relating("IFCRELCOVERSBLDGELEMENTS", 5, c[0]);
    assert_eq!(covers.len(), 1);
    let roof = reference(&f.args(covers[0])[4]);
    assert_eq!(f.class(roof), "IFCROOF");
    let held =
        |p: u64| -> Vec<u64> { f.relating("IFCRELCONTAINEDINSPATIALSTRUCTURE", 4, p).iter().map(|r| reference(&f.args(*r)[5])).collect() };
    assert_eq!(held(c[0]), held(roof), "in its roof's storey");
    // Its type, named by its fascia type: none defined, since a type object can't be USERDEFINED without saying what it is.
    let t = f.of("IFCCOVERINGTYPE");
    assert_eq!(t.len(), 1);
    assert_eq!([f.args(t[0])[2].as_str(), f.args(t[0])[9].as_str()], ["'Small'", ".NOTDEFINED."]);
    // Its own values and quantities: its length the fascia's own (Revit's Length, along its origin round the four mitres).
    let own = f.set(c[0], "BIMCraft_Fascia");
    assert_eq!(own["Profile"], "IFCLABEL('Cornice')");
    assert_eq!(own["Type"], "IFCLABEL('Small')", "the profile's type the fascia type carries");
    assert_eq!(own["Edges"], "IFCLABEL('0 1 2 3')");
    assert_eq!(own["At"], "IFCLABEL('bottom')");
    assert_eq!(own["Angle"], "IFCPLANEANGLEMEASURE(0.)");
    assert_eq!(own["Host"], format!("IFCIDENTIFIER({})", f.args(roof)[0]));
    let q = f.set(c[0], "BIMCraft_CoveringQuantities");
    let length: f64 = q["Length"].parse().unwrap();
    assert!((length - crate::fascia::length(&s.model, id, 0)).abs() < 1e-6, "{length}");
    assert!((length - 16000.0).abs() < 0.5, "{length}");
}

#[test]
fn a_fascias_angle_is_written_in_the_files_plane_angle_unit_and_its_length_is_the_one_it_reports() {
    let (mut s, id) = hip();
    let placed = run(&mut s, "fascia", json!({"roof": id, "type": "Small", "angle": 15, "horizontal": 50}));
    let f = File::read(&ifc::export(&s.model));
    // The file's plane angle unit is the radian, so 15° goes out as 0.2618.
    let units = f.of("IFCSIUNIT");
    assert!(units.iter().any(|u| f.args(*u)[1] == ".PLANEANGLEUNIT." && f.args(*u)[3] == ".RADIAN."));
    let c = f.of("IFCCOVERING")[0];
    let own = f.set(c, "BIMCraft_Fascia");
    // Written to six places, as the writer's other angles are.
    let angle = own["Angle"].trim_start_matches("IFCPLANEANGLEMEASURE(").trim_end_matches(')');
    let angle: f64 = angle.parse().unwrap();
    assert!((angle - 15f64.to_radians()).abs() < 1e-6, "{angle}");
    // Its Length is what the fascia command and Properties report, not its volume over its section.
    let q = f.set(c, "BIMCraft_CoveringQuantities");
    let length: f64 = q["Length"].parse().unwrap();
    let reported = placed["length"].as_f64().unwrap();
    assert!((length - reported).abs() < 1e-6, "{length} against {reported}");
}

#[test]
fn two_fascias_on_one_roof_are_two_coverings_of_it_and_one_goes_up_an_edge_made_a_gable() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 2], "type": "Small"}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [1, 3], "type": "Large"}));
    let f = File::read(&ifc::export(&s.model));
    let c = f.of("IFCCOVERING");
    assert_eq!(c.len(), 2);
    // With no Mark, its Tag is its id.
    let Some(crate::model::Element::Roof(r)) = s.model.elements.get(id) else { panic!("no roof") };
    let tags: Vec<String> = r.fascias.iter().map(|x| format!("'{}'", x.id)).collect();
    assert!(c.iter().all(|c| tags.contains(&f.args(*c)[7])), "{tags:?}");
    let roof = f.of("IFCROOF")[0];
    let covers = f.relating("IFCRELCOVERSBLDGELEMENTS", 4, roof);
    assert_eq!(covers.len(), 1, "one relation for the roof");
    assert_eq!(refs(&f.args(covers[0])[5]).len(), 2);
    assert_eq!(f.of("IFCCOVERINGTYPE").len(), 2);
    // The east edge made a gable: the second fascia is its west run and a board up each of the gable's slopes.
    run(&mut s, "modify", json!({"id": id, "gables": [1]}));
    as_drawn(&s, id, 1, 3);
    // Both of its edges gables: four boards, and the first fascia still its two eaves.
    run(&mut s, "modify", json!({"id": id, "gables": [1, 3]}));
    as_drawn(&s, id, 1, 4);
    as_drawn(&s, id, 0, 2);
}

/// Fascia `n` of roof `id` goes out as `items` closed bodies, in every schema, the very corners the 3D view draws; its own set
/// in IFC4.
fn as_drawn(s: &Session, id: Id, n: usize, items: usize) -> std::collections::BTreeMap<String, String> {
    let mut own = Default::default();
    let scene = crate::view3d::Scene::new(&s.model);
    let drawn: Vec<[[f64; 3]; 3]> = (0..).map_while(|i| scene.face_of(i).map(|f| f.corners)).collect();
    for schema in [Schema::Ifc2x3, Schema::Ifc4, Schema::Ifc4x3] {
        let f = File::read(&ifc::export_as(&s.model, Origin::default(), schema));
        let c = f.of("IFCCOVERING").into_iter().find(|c| f.args(*c)[0] == fascia_guid(s, id, n)).expect("a covering of the fascia");
        let written = f.items(c);
        let (_, built) = crate::fascia::built_each(&s.model, id).into_iter().find(|(i, _)| *i == n).expect("the fascia built");
        assert_eq!([written.len(), built.len()], [items; 2], "{schema:?}");
        for (item, piece) in written.iter().zip(&built) {
            assert!(!piece.tris.is_empty() && piece.tris.iter().all(|t| drawn.contains(t)), "the 3D view draws the piece");
            let points = f.points(c, *item);
            let has = |p: &[f64; 3]| points.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 0.002));
            assert!(piece.tris.iter().flatten().all(has), "{schema:?}: every corner drawn is written");
            // Closed: each side of a triangle is run once each way.
            let key = |p: [f64; 3]| p.map(|v| (v * 1e3).round() as i64);
            let sides: Vec<_> =
                piece.tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).map(|(a, b)| (key(a), key(b))).collect();
            assert!(sides.iter().all(|(a, b)| a == b || sides.iter().any(|(c, d)| a == d && b == c)), "a closed body");
        }
        if schema == Schema::Ifc4 {
            own = f.set(c, "BIMCraft_Fascia");
            let length: f64 = f.set(c, "BIMCraft_CoveringQuantities")["Length"].parse().unwrap();
            assert!((length - crate::fascia::length(&s.model, id, n)).abs() < 1e-3, "{length}");
        }
    }
    own
}

#[test]
fn a_gables_boards_go_out_with_each_end_cut_as_the_3d_view_draws_them() {
    let (mut s, id) = hip();
    run(&mut s, "modify", json!({"id": id, "gables": [1, 3]}));
    run(&mut s, "fascia", json!({"roof": id, "edges": "all", "type": "Small"}));
    let mut bodies = Vec::new();
    for cut in ["vertical", "horizontal", "perpendicular"] {
        run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "rake_cut": cut}));
        let built = crate::fascia::built(&s.model, id);
        let own = as_drawn(&s, id, 0, built.len());
        assert_eq!(own["RakeCut"], format!("IFCLABEL('{cut}')"));
        assert_eq!(own.contains_key("RakeCutOffset"), cut == "horizontal");
        assert!(!own.contains_key("Gable"));
        bodies.push(built.into_iter().map(|b| b.tris).collect::<Vec<_>>());
    }
    assert!(bodies[0] != bodies[1] && bodies[0] != bodies[2] && bodies[1] != bodies[2], "each cut a body of its own");
    // On a two cut it runs level round the corner first: more pieces, each written.
    run(&mut s, "modify", json!({"id": id, "rafter_cut": "two_cut_plumb", "fascia_depth": 60}));
    let pieces = crate::fascia::built(&s.model, id).len();
    assert!(pieces > bodies[2].len(), "{pieces}");
    as_drawn(&s, id, 0, pieces);
    // On the eaves alone it has no end cut to say.
    run(&mut s, "fascia_modify", json!({"roof": id, "fascia": 0, "edges": [0, 2]}));
    assert!(!as_drawn(&s, id, 0, 2).contains_key("RakeCut"));
}

#[test]
fn a_level_return_goes_out_round_the_corner_as_the_3d_view_draws_it() {
    let (mut s, id) = hip();
    run(&mut s, "modify", json!({"id": id, "gables": [1, 3]}));
    run(&mut s, "fascia", json!({"roof": id, "edges": [0, 1], "type": "Small", "gable": "return", "return_length": 400}));
    let pieces = crate::fascia::built(&s.model, id).len();
    assert!(pieces > 1, "the eave's run and its return");
    let own = as_drawn(&s, id, 0, pieces);
    assert_eq!([own["Gable"].as_str(), own["ReturnLength"].as_str()], ["IFCLABEL('return')", "IFCLENGTHMEASURE(400.)"]);
}

#[test]
fn a_fascia_in_ifc2x3_and_ifc4x3() {
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    let f = File::read(&ifc::export_as(&s.model, Origin::default(), Schema::Ifc2x3));
    let c = f.of("IFCCOVERING");
    assert_eq!([f.args(c[0])[4].as_str(), f.args(c[0])[8].as_str()], ["'FASCIA'", ".USERDEFINED."]);
    assert!(f.items(c[0]).iter().all(|i| f.class(*i) == "IFCFACETEDBREP"));
    assert_eq!(f.relating("IFCRELCOVERSBLDGELEMENTS", 5, c[0]).len(), 1);
    let f = File::read(&ifc::export_as(&s.model, Origin::default(), Schema::Ifc4x3));
    let c = f.of("IFCCOVERING");
    assert!(f.of("IFCRELCOVERSBLDGELEMENTS").is_empty());
    let whole = f.relating("IFCRELAGGREGATES", 5, c[0]);
    assert_eq!(f.class(reference(&f.args(whole[0])[4])), "IFCROOF");
}

#[test]
fn a_roof_with_a_fascia_comes_back_from_its_ifc_with_the_fascia_a_generic_component() {
    use crate::model::Element;
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small"}));
    let i = crate::import::ifc(ifc::export(&s.model).as_bytes(), "fascia").unwrap();
    let m = &i.model;
    assert_eq!(m.elements.values().filter(|e| matches!(e, Element::Roof(_))).count(), 1);
    assert_eq!(m.elements.values().filter(|e| matches!(e, Element::Ceiling(_))).count(), 0);
    assert_eq!(m.elements.values().filter(|e| matches!(e, Element::Component(_))).count(), 1, "{:?}", i.skipped);
}

/// With `BIMCRAFT_IFC_OUT` set to a folder, writes a hip roof with a fascia round it and a gable roof with one on its
/// eaves and up its gables, in each schema, to open in IfcOpenShell or a viewer.
#[test]
fn fascias_written_for_a_look() {
    let Ok(dir) = std::env::var("BIMCRAFT_IFC_OUT") else { return };
    let (mut s, id) = hip();
    run(&mut s, "fascia", json!({"roof": id, "type": "Small", "mark": "F1"}));
    let gable =
        run(&mut s, "roof", json!({"boundary": [[6000, 0], [12000, 0], [12000, 4000], [6000, 4000]], "slope": 30, "gables": [1, 3]}));
    run(&mut s, "fascia", json!({"roof": gable["id"], "type": "Large", "edges": "all"}));
    for (schema, name) in [(Schema::Ifc4, "ifc4"), (Schema::Ifc4x3, "ifc4x3"), (Schema::Ifc2x3, "ifc2x3")] {
        let path = std::path::Path::new(&dir).join(format!("fascias-{name}.ifc"));
        std::fs::write(path, ifc::export_as(&s.model, Origin::default(), schema)).unwrap();
    }
}
