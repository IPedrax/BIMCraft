//! The selection set with no window: what a click or a box does to it, in the order picked, and what follows an edit.

use bimcraft_core::engine::Session;
use bimcraft_core::family::Category;
use bimcraft_core::ids::Guid;

use super::*;
use crate::family::{DocId, FamilyDoc};

fn forms(items: &[usize]) -> Vec<Picked> {
    items.iter().map(|i| Picked::Form(*i)).collect()
}

#[test]
fn replace_add_and_remove_keep_the_order_and_each_thing_once() {
    let mut s = Selection::default();
    s.apply(&forms(&[2, 0]), How::Replace);
    assert_eq!(s.items(), forms(&[2, 0]));
    s.apply(&forms(&[0, 1]), How::Add);
    assert_eq!(s.items(), forms(&[2, 0, 1]), "one already there is not added twice");
    s.apply(&forms(&[0, 7]), How::Remove);
    assert_eq!(s.items(), forms(&[2, 1]), "what is not selected takes nothing away");
    s.apply(&forms(&[5]), How::Replace);
    assert_eq!((s.only(), s.len()), (Some(Picked::Form(5)), 1));
    s.apply(&[], How::Add);
    s.apply(&[], How::Remove);
    assert_eq!(s.items(), forms(&[5]), "finding nothing adds and takes away nothing");
    s.apply(&[], How::Replace);
    assert!(s.is_empty() && s.only().is_none(), "a plain click on nothing lets everything go");
    s.apply(&forms(&[1, 2]), How::Add);
    assert!(s.only().is_none() && s.contains(Picked::Form(2)));
}

#[test]
fn a_form_taken_out_of_its_list_moves_those_after_it_up_and_a_plane_stays() {
    let plane = Picked::Plane(Guid::new());
    let mut s = Selection::default();
    s.apply(&[Picked::Form(0), Picked::Form(2), Picked::Symbol(3), plane, Picked::Nested(1)], How::Replace);
    s.taken_out(Picked::Form(0));
    assert_eq!(s.items(), [Picked::Form(1), Picked::Symbol(3), plane, Picked::Nested(1)], "the form went, the others of its list moved up");
    s.taken_out(Picked::Symbol(1));
    assert_eq!(s.items(), [Picked::Form(1), Picked::Symbol(2), plane, Picked::Nested(1)]);
}

#[test]
fn prune_lets_go_of_what_the_family_no_longer_holds() {
    let base = Session::new();
    let doc = FamilyDoc::blank(DocId(1), &base.model, Category::Door, "Gate").expect("a document");
    let family = doc.family().expect("the family");
    let mut s = Selection::default();
    s.apply(&[Picked::Form(0), Picked::Form(2), Picked::Form(3), Picked::Symbol(0), Picked::Plane(Guid::new())], How::Replace);
    s.prune(family);
    assert_eq!(s.items(), forms(&[0, 2]), "a door has three forms and no symbols, and the plane is made up");
    s.retain(|p| *p == Picked::Form(2));
    assert_eq!(s.items(), forms(&[2]));
}
