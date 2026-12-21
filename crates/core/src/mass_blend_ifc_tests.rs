use crate::engine::Session;
use crate::geom::P2;
use crate::ifc::{self, Origin, Schema};
use crate::model::{Element, Mass};
use serde_json::json;

const BOTTOM: [P2; 5] = [P2(0.0, 0.0), P2(3000.0, 0.0), P2(10000.0, 0.0), P2(10000.0, 6000.0), P2(0.0, 6000.0)];
const TOP: [P2; 6] =
    [P2(1000.0, 1000.0), P2(9000.0, 1000.0), P2(9000.0, 3500.0), P2(9000.0, 5000.0), P2(7000.0, 5000.0), P2(1000.0, 5000.0)];

fn add_mass(s: &mut Session, name: &str, bottom: &[P2], top: &[P2], clockwise: bool) {
    let order = |ring: &[P2]| -> Vec<P2> { if clockwise { ring.iter().rev().copied().collect() } else { ring.to_vec() } };
    s.execute("mass", &json!({"name": name, "boundary": order(bottom), "top": order(top), "height": 6000, "base_offset": 250})).unwrap();
}

fn loft_property(bottom: &[P2], top: &[P2]) -> String {
    format!("IFCTEXT('{}')", json!({"bottom": bottom, "top": top}))
}

#[test]
fn lofted_masses_keep_their_authored_ring_vertices_in_all_ifc_schemas() {
    let mut s = Session::new();
    let chamfer_bottom = [P2(20000.0, 0.0), P2(28000.0, 0.0), P2(28123.0, 6000.0), P2(20000.0, 6000.0)];
    let chamfer_top = [P2(21000.0, 1000.0), P2(27000.0, 1000.0), P2(27000.0, 4000.0), P2(25123.0, 5000.0), P2(21000.0, 5000.0)];
    let masses = [("Subdivided", &BOTTOM[..], &TOP[..]), ("Chamfered", &chamfer_bottom[..], &chamfer_top[..])];
    for (name, bottom, top) in masses {
        add_mass(&mut s, name, bottom, top, name == "Subdivided");
    }

    for schema in [Schema::Ifc2x3, Schema::Ifc4, Schema::Ifc4x3] {
        let file = ifc::export_as(&s.model, Origin::Internal, schema);
        let body = if schema == Schema::Ifc2x3 { "IFCFACETEDBREP" } else { "IFCTRIANGULATEDFACESET" };
        assert_eq!(file.matches(body).count(), masses.len(), "{}", schema.name());
        let imported = crate::import::ifc(file.as_bytes(), "Mass blends").unwrap();
        assert!(imported.skipped.is_empty(), "{}: {:?}", schema.name(), imported.skipped);
        let found: Vec<&Mass> =
            imported.model.elements.values().filter_map(|e| if let Element::Mass(mass) = e { Some(mass) } else { None }).collect();
        assert_eq!(found.len(), masses.len());
        for (name, bottom, top) in masses {
            assert!(file.contains(&loft_property(bottom, top)), "{name} in {}", schema.name());
            let mass = found.iter().find(|m| m.name == name).unwrap();
            assert_eq!(mass.boundary, bottom, "{name} in {}", schema.name());
            assert_eq!(mass.top.as_deref(), Some(top), "{name} in {}", schema.name());
            let span = imported.model.span(mass.level, mass.base_offset, mass.top_level, mass.height);
            assert_eq!(span, (250.0, 6250.0));
        }
    }
}

#[test]
fn differing_loft_caps_require_valid_pairing_metadata_that_matches_the_ifc_body() {
    let mut s = Session::new();
    add_mass(&mut s, "Subdivided", &BOTTOM, &TOP, false);
    let file = ifc::export(&s.model);
    let authored = loft_property(&BOTTOM, &TOP);
    let mut wrong_top = TOP;
    wrong_top[2].0 += 125.0;
    let mut reversed_top = TOP;
    reversed_top.reverse();
    for broken in [
        file.replace("'BIMCraft_Mass'", "'Other'"),
        file.replace(&authored, &loft_property(&BOTTOM, &wrong_top)),
        file.replace(&authored, &loft_property(&BOTTOM, &reversed_top)),
    ] {
        assert_ne!(broken, file);
        let imported = crate::import::ifc(broken.as_bytes(), "Invalid mass blend").unwrap();
        assert!(!imported.model.elements.values().any(|e| matches!(e, Element::Mass(_))));
        assert!(imported.skipped.iter().any(|why| why.contains("BIMCraft_Mass")), "{:?}", imported.skipped);
    }
}

#[test]
fn the_same_corners_in_a_different_order_do_not_match_an_ifc_cap() {
    let mut s = Session::new();
    let bottom = [BOTTOM[0], BOTTOM[2], BOTTOM[3], BOTTOM[4]];
    let top = [P2(1000.0, 1000.0), P2(9000.0, 1000.0), P2(9000.0, 5000.0), P2(8000.0, 4000.0), P2(1000.0, 5000.0)];
    let mut reordered = top;
    // Both rings are simple and counter-clockwise. The notch moves from the north edge to the east edge.
    reordered.swap(2, 3);
    assert!(crate::massing::loft_problem(&bottom, &reordered).is_none());
    add_mass(&mut s, "Notched", &bottom, &top, false);
    let file = ifc::export(&s.model);
    let broken = file.replace(&loft_property(&bottom, &top), &loft_property(&bottom, &reordered));
    assert_ne!(broken, file);
    let imported = crate::import::ifc(broken.as_bytes(), "Reordered mass blend").unwrap();
    assert!(!imported.model.elements.values().any(|e| matches!(e, Element::Mass(_))));
    assert!(imported.skipped.iter().any(|why| why.contains("BIMCraft_Mass")), "{:?}", imported.skipped);
}

#[test]
fn the_ifc_loop_grid_does_not_lose_an_authored_bevel() {
    let mut s = Session::new();
    let bottom = [BOTTOM[0], BOTTOM[2], BOTTOM[3], BOTTOM[4]];
    let top = [P2(1000.0, 1000.0), P2(8999.98, 1000.0), P2(9000.0, 1000.02), P2(9000.0, 5000.0), P2(1000.0, 5000.0)];
    add_mass(&mut s, "Bevel", &bottom, &top, false);
    let imported = crate::import::ifc(ifc::export(&s.model).as_bytes(), "Small bevel").unwrap();
    assert!(
        imported.model.elements.values().any(|e| matches!(e, Element::Mass(m) if m.top.as_deref() == Some(top.as_slice()))),
        "{:?}",
        imported.skipped
    );
}
