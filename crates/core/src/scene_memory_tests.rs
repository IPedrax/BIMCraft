//! A 3D view holds every element of its model, however big: what it is told it needs ([`crate::view3d::estimate`]) only
//! says so, and the scene of a big model is the whole scene.

use std::collections::{BTreeSet, HashSet};

use crate::engine::Session;
use crate::model::Element;
use crate::view3d::{Scene, estimate};

fn tower(storeys: u32) -> Session {
    let mut s = Session::new();
    s.execute("tower", &serde_json::json!({"storeys": storeys, "plate": "small"})).unwrap();
    s
}

#[test]
fn a_bigger_model_is_estimated_to_need_more_and_its_scene_holds_every_element() {
    let (small, big) = (tower(2), tower(4));
    assert!(estimate(&big.model) > estimate(&small.model));
    // Every element that has triangles is in the scene: none is left out for its size.
    let scene = Scene::new(&big.model);
    let all: HashSet<_> = big.model.elements.keys().copied().collect();
    let held: BTreeSet<_> = scene.boxes(&all).into_keys().collect();
    for (id, e) in &big.model.elements {
        if matches!(e, Element::Component(_)) || e.run().is_some() {
            assert!(held.contains(id), "{} {id} is in the scene", e.category());
        }
    }
}

#[test]
fn copies_of_one_type_are_estimated_to_need_less_than_as_many_components_each_of_its_own() {
    let shared = tower(2).model;
    let mut unique = (*shared).clone();
    for (n, (_, e)) in unique.elements.iter_mut().enumerate() {
        if let Element::Component(c) = e {
            c.type_name = format!("{} {n}", c.type_name);
        }
    }
    // A scene holds each copy of a shape once, so a type's many components need a fraction of what as many unique ones do.
    assert!(estimate(&unique) > 2 * estimate(&shared), "{} against {}", estimate(&unique), estimate(&shared));
}
