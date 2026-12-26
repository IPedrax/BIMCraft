//! Groups and arrays in a family (`family/groups.rs`): an array repeats its group wherever the family is drawn, as many
//! times as its count, a number or a formula of the family's parameters, comes to for each type; a group of the same name
//! as another is made what that one is.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::{Family, Mark};
use crate::ids::Guid;

const A: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
const B: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3302";
const G: &str = "7c9e6679-7425-40de-944b-e07fc1f90ae1";
const H: &str = "7c9e6679-7425-40de-944b-e07fc1f90ae2";

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A generic family with a line in a group, arrayed `Number` times 100 mm apart; types of 3 and of 5.
fn shelves() -> Value {
    json!({
        "name": "Shelves", "category": "generic",
        "parameters": [{"name": "Number", "kind": "integer", "value": 3}],
        "types": {"Three": {}, "Five": {"Number": 5}},
        "symbols": [{"guid": A, "line": [[0, 0], [500, 0]]}],
        "groups": [{"guid": G, "name": "Shelf", "symbols": [A]}],
        "arrays": [{"group": G, "kind": "linear", "count": "Number", "to": [0, 100]}],
    })
}

fn lines(f: &Family, t: &str) -> Vec<Vec<crate::geom::P2>> {
    let v = f.values(t, &BTreeMap::new()).unwrap();
    f.marks(&v)
        .unwrap()
        .into_iter()
        .filter_map(|m| match m {
            Mark::Line { pts, .. } => Some(pts),
            _ => None,
        })
        .collect()
}

#[test]
fn an_array_repeats_its_group_as_many_times_as_its_count_comes_to_for_each_type() {
    let mut s = Session::new();
    run(&mut s, "family", shelves());
    let f = &s.model.families["Shelves"];
    let three = lines(f, "Three");
    assert_eq!(three.len(), 3, "the group and two copies");
    let mut ys: Vec<f64> = three.iter().map(|l| l[0].1).collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys, [0.0, 100.0, 200.0], "100 mm apart");
    assert_eq!(lines(f, "Five").len(), 5, "a type of five draws five");
    // Distributed: the last at `to`, the others spread between.
    let mut p = shelves();
    p["arrays"][0]["fit"] = json!("last");
    p["arrays"][0]["to"] = json!([0, 400]);
    run(&mut s, "family", p);
    let mut ys: Vec<f64> = lines(&s.model.families["Shelves"], "Five").iter().map(|l| l[0].1).collect();
    ys.sort_by(f64::total_cmp);
    assert_eq!(ys, [0.0, 100.0, 200.0, 300.0, 400.0]);
}

#[test]
fn a_radial_array_turns_its_copies_round_its_centre() {
    let mut s = Session::new();
    let mut p = shelves();
    p["arrays"][0] = json!({"group": G, "kind": "radial", "count": 4, "centre": [0, 0], "angle": 90});
    run(&mut s, "family", p);
    let ends: Vec<(i64, i64)> =
        lines(&s.model.families["Shelves"], "Three").iter().map(|l| (l[1].0.round() as i64, l[1].1.round() as i64)).collect();
    for e in [(500, 0), (0, 500), (-500, 0), (0, -500)] {
        assert!(ends.contains(&e), "{e:?} in {ends:?}");
    }
}

#[test]
fn groups_and_arrays_that_dont_hold_are_refused_saying_why() {
    let mut s = Session::new();
    for (key, value, says) in [
        ("groups", json!([{"guid": G, "name": "Shelf", "symbols": [B]}]), "a symbol the family hasn't"),
        ("groups", json!([{"guid": G, "name": "", "symbols": [A]}]), "its name"),
        ("arrays", json!([{"group": H, "kind": "linear", "count": 2, "to": [0, 100]}]), "a group the family hasn't"),
        ("arrays", json!([{"group": G, "kind": "linear", "count": 0, "to": [0, 100]}]), "it takes 1 to"),
        ("arrays", json!([{"group": G, "kind": "linear", "count": 2}]), "needs `to`"),
        ("arrays", json!([{"group": G, "kind": "path", "count": 2}]), "follows no path"),
        ("arrays", json!([{"group": G, "kind": "linear", "count": 2, "to": [0, 1e12]}]), "not a usable number"),
    ] {
        let mut p = shelves();
        p[key] = value;
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{key}: {e}");
    }
}

#[test]
fn a_group_of_anothers_name_is_made_what_the_other_is_where_it_stands() {
    let mut f: Family = serde_json::from_value(json!({
        "category": "generic", "types": {"T": {}},
        "symbols": [{"guid": A, "line": [[0, 0], [100, 0]]}, {"guid": B, "line": [[1000, 0], [1000, 100]]}],
        "groups": [{"guid": G, "name": "Pair", "symbols": [A]}, {"guid": H, "name": "Pair", "symbols": [B]}],
    }))
    .unwrap();
    // The second stands as the first turned a quarter left about the origin, moved 1000 east. The first made longer, the
    // second is made what it is, turned as it stands.
    let before = vec![f.symbols[0].clone()];
    f.symbols[0].line[1] = [crate::family::Expr::Number(200.0), crate::family::Expr::Number(0.0)];
    f.regroup(Guid::parse(G).unwrap(), &before, &BTreeMap::new());
    let b = f.symbols.iter().find(|y| y.guid == Guid::parse(B).unwrap()).expect("its symbol keeps its GUID");
    let end = serde_json::to_value(&b.line[1]).unwrap();
    let xy: Vec<f64> = end.as_array().unwrap().iter().map(|v| v.as_f64().unwrap().round()).collect();
    assert_eq!(xy, [1000.0, 200.0]);
}

#[test]
fn an_annotation_familys_array_draws_its_copies_where_its_symbols_are_picked() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({
            "name": "Ticks", "category": "annotation", "types": {"A": {}},
            "symbols": [{"guid": A, "line": [[0, 0], [0, 5]]}],
            "groups": [{"guid": G, "name": "Tick", "symbols": [A]}],
            "arrays": [{"group": G, "kind": "linear", "count": 4, "to": [10, 0]}],
        }),
    );
    let f = &s.model.families["Ticks"];
    let v = f.values("A", &BTreeMap::new()).unwrap();
    let marks = crate::family::annotation::marks_indexed(f, &v).unwrap();
    assert_eq!(marks.len(), 4);
    assert!(marks.iter().all(|(i, _)| *i == 0), "each picks the group's symbol");
}

#[test]
fn a_copy_of_a_whole_group_is_another_group_of_its_name() {
    let mut s = Session::new();
    run(&mut s, "family", shelves());
    let f = &s.model.families["Shelves"];
    let copying = crate::family::constraints::Copying { symbols: vec![0], ..Default::default() };
    let c = f.copies(&copying).unwrap();
    assert_eq!(c.groups.len(), 1);
    assert_eq!(c.groups[0].name, "Shelf", "the same type");
    assert_eq!(c.groups[0].symbols, [c.symbols[0].guid], "of the copy");
    assert_ne!(c.groups[0].guid, Guid::parse(G).unwrap(), "a group of its own");
}

const F1: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3311";
const F2: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3312";
const N1: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3321";

/// The plane Center (Front/Back): its x the family's, its y up.
fn upright() -> Value {
    json!({"plane": crate::family::CENTER_FRONT_BACK})
}

/// A sash 900 wide and 600 tall with a 20 mm bar drawn at its left edge, `Bars` of them spaced between its edges.
fn sash() -> Value {
    json!({
        "name": "Sash", "category": "generic",
        "parameters": [{"name": "Width", "value": 900}, {"name": "Bars", "kind": "integer", "value": 2}],
        "types": {"Two": {}, "None": {"Bars": 0}, "Wide": {"Width": 1200, "Bars": 5}},
        "forms": [{"guid": F1, "host": upright(), "profile": [[-10, 0], [10, 0], [10, 600], [-10, 600]], "from": -10, "to": 10}],
        "groups": [{"guid": G, "name": "Bar", "forms": [F1]}],
        "arrays": [{"group": G, "count": "Bars", "to": ["Width", 0], "fit": "between", "host": upright()}],
    })
}

/// The middles of a family's pieces for type `t`, whole millimetres, in order.
fn middles(f: &Family, t: &str) -> Vec<[i64; 3]> {
    let pieces = f.pieces(&f.values(t, &BTreeMap::new()).unwrap()).unwrap();
    let mut out: Vec<[i64; 3]> = pieces.iter().map(middle).collect();
    out.sort();
    out
}

fn middle(p: &crate::family::Piece) -> [i64; 3] {
    std::array::from_fn(|k| {
        let along = || p.tris.iter().flatten().map(|q| q[k]);
        ((along().fold(f64::INFINITY, f64::min) + along().fold(f64::NEG_INFINITY, f64::max)) / 2.0).round() as i64
    })
}

/// The volume a type's pieces hold, mm³, by their triangles turned out.
fn volume(f: &Family, t: &str) -> f64 {
    let pieces = f.pieces(&f.values(t, &BTreeMap::new()).unwrap()).unwrap();
    let six = |[a, b, c]: &[[f64; 3]; 3]| {
        a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])
    };
    pieces.iter().flat_map(|p| &p.tris).map(six).sum::<f64>() / 6.0
}

#[test]
fn bars_between_two_ends_divide_the_width_evenly_and_may_be_none() {
    let mut s = Session::new();
    run(&mut s, "family", sash());
    let f = &s.model.families["Sash"];
    assert_eq!(middles(f, "Two"), [[300, 0, 300], [600, 0, 300]], "two bars, three equal lights, none where the bar is drawn");
    assert_eq!(middles(f, "Wide").iter().map(|m| m[0]).collect::<Vec<_>>(), [200, 400, 600, 800, 1000]);
    assert!(middles(f, "None").is_empty(), "a sash of no bars");
    assert!((volume(f, "Two") - 2.0 * 20.0 * 20.0 * 600.0).abs() < 1.0, "each a whole solid, turned out");
}

#[test]
fn shelves_go_up_and_a_maximum_spacing_sets_how_many() {
    let mut s = Session::new();
    let mut p = sash();
    p["name"] = json!("Bookcase");
    p["parameters"] = json!([{"name": "Height", "value": 2100}, {"name": "Most", "value": 400}]);
    p["types"] = json!({"T": {}});
    p["forms"] = json!([{"guid": F1, "profile": [[0, 0], [800, 0], [800, 300], [0, 300]], "from": 0, "to": 20}]);
    p["arrays"] = json!([{"group": G, "count": "roundup(Height / Most) + 1", "to": [0, "Height"], "fit": "last", "host": upright()}]);
    run(&mut s, "family", p);
    let up: Vec<i64> = middles(&s.model.families["Bookcase"], "T").iter().map(|m| m[2]).collect();
    assert_eq!(up, [10, 360, 710, 1060, 1410, 1760, 2110], "350 apart, the first and the last at the ends");
}

#[test]
fn a_spacing_sets_how_many_items_whatever_the_reach_and_the_fit() {
    use crate::array::Fit;
    use crate::family::Expr;
    use crate::family::groups::{GroupArray, Spacing};
    let reach = |n: f64| BTreeMap::from([("Height".to_string(), crate::family::Val::Number(n))]);
    let mut a = GroupArray { to: Some([Expr::Number(0.0), Expr::Formula("Height".into())]), ..GroupArray::default() };
    // 2100 by 400 is 5.25 spaces: 6 of 350 at most, 5 of 420 at least; and one that divides evenly is itself.
    for (fit, most, least, even) in [(Fit::Last, 7, 6, 6), (Fit::LastSpace, 6, 5, 5), (Fit::Between, 5, 4, 4)] {
        a.fit = fit;
        for (by, n) in [(Spacing::Most(Expr::Number(400.0)), most), (Spacing::Least(Expr::Number(400.0)), least)] {
            a.spacing = Some(by);
            assert_eq!(a.item_motions(&reach(2100.0)).unwrap().len(), n, "{a:?}");
            assert_eq!(a.item_motions(&reach(2000.0)).unwrap().len(), even, "{a:?}");
        }
    }
    // Less room than one spacing: no bars, never a count below none.
    assert_eq!(a.item_motions(&reach(300.0)).unwrap().len(), 0);
    a.spacing = Some(Spacing::Most(Expr::Number(0.0)));
    assert!(a.item_motions(&reach(300.0)).unwrap_err().contains("its spacing comes to 0"));
}

#[test]
fn a_spacing_is_kept_true_by_the_family_command_and_follows_a_renamed_parameter() {
    let mut s = Session::new();
    let mut p = sash();
    p["parameters"] = json!([{"name": "Width", "value": 900}, {"name": "Clear", "value": 200}]);
    p["types"] = json!({"T": {}});
    let array = |fit: &str, to: Value| json!([{"group": G, "spacing": {"least": "Clear"}, "to": [to, 0], "fit": fit, "host": upright()}]);
    p["arrays"] = array("last", json!("Width"));
    run(&mut s, "family", p);
    let xs = |s: &Session| middles(&s.model.families["Sash"], "T").iter().map(|m| m[0]).collect::<Vec<_>>();
    assert_eq!(xs(&s), [0, 225, 450, 675, 900]);
    // Another fit, and another reach: the spacing still holds.
    run(&mut s, "family", json!({"name": "Sash", "arrays": array("between", json!("Width"))}));
    assert_eq!(xs(&s), [225, 450, 675]);
    run(&mut s, "family", json!({"name": "Sash", "arrays": array("between", json!(1200))}));
    assert_eq!(xs(&s), [200, 400, 600, 800, 1000]);
    // To the second item, its reach is the spacing: refused, saying so.
    let e = s.execute("family", &json!({"name": "Sash", "arrays": array("second", json!(1200))})).unwrap_err();
    assert!(e.contains("whole reach"), "{e}");
}

#[test]
fn a_radial_array_turns_solids_round_its_planes_normal_and_a_matrix_goes_both_ways() {
    let mut s = Session::new();
    let mut p = sash();
    p["forms"][0]["profile"] = json!([[100, -10], [500, -10], [500, 10], [100, 10]]);
    p["arrays"] = json!([{"group": G, "kind": "radial", "count": 3, "centre": [0, 0], "angle": 180, "fit": "last", "host": upright()}]);
    run(&mut s, "family", p.clone());
    assert_eq!(middles(&s.model.families["Sash"], "Two"), [[-300, 0, 0], [0, 0, 300], [300, 0, 0]], "a fanlight's bars");
    let a =
        json!({"group": G, "kind": "matrix", "count": 2, "rows": 2, "to": [900, 0], "to2": [0, 600], "fit": "between", "host": upright()});
    p["arrays"] = json!([a]);
    run(&mut s, "family", p);
    assert_eq!(middles(&s.model.families["Sash"], "Two"), [[600, 0, 200], [600, 0, 400], [900, 0, 200], [900, 0, 400]]);
}

#[test]
fn an_arrayed_void_cuts_at_each_item_and_a_cut_form_is_cut_at_each() {
    let mut s = Session::new();
    let slab = json!({"guid": F2, "profile": [[0, 0], [1000, 0], [1000, 100], [0, 100]], "from": 0, "to": 50});
    let hole = json!({"guid": F1, "void": true, "profile": [[50, 20], [100, 20], [100, 80], [50, 80]], "from": -10, "to": 60});
    let of = |group: Value, count: u32, to: Value| {
        json!({"name": "Slab", "category": "generic", "types": {"T": {}}, "forms": [slab, hole],
            "groups": [{"guid": G, "name": "Cut", "forms": group}], "arrays": [{"group": G, "count": count, "to": to}]})
    };
    let (whole, one) = (1000.0 * 100.0 * 50.0, 50.0 * 60.0 * 50.0);
    run(&mut s, "family", of(json!([F1]), 6, json!([150, 0])));
    let f = &s.model.families["Slab"];
    assert_eq!(f.pieces(&f.values("T", &BTreeMap::new()).unwrap()).unwrap().len(), 1);
    assert!((volume(f, "T") - (whole - 6.0 * one)).abs() < 1.0, "six holes: {}", volume(f, "T"));
    // The slab and its hole repeated together: three slabs, each with its hole.
    run(&mut s, "family", of(json!([F2, F1]), 3, json!([0, 200])));
    assert!((volume(&s.model.families["Slab"], "T") - 3.0 * (whole - one)).abs() < 1.0);
}

#[test]
fn a_windows_arrayed_voids_each_cut_its_wall() {
    let mut s = Session::new();
    let p = json!({"name": "Slits", "category": "window", "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 1200}],
        "types": {"T": {}},
        "forms": [{"guid": F1, "void": true, "cuts": "host", "host": upright(), "profile": [[-400, 0], [-300, 0], [-300, 1200], [-400, 1200]], "from": -500, "to": 500}],
        "groups": [{"guid": G, "name": "Slit", "forms": [F1]}], "arrays": [{"group": G, "count": 4, "to": [200, 0], "host": upright()}]});
    run(&mut s, "family", p);
    let f = &s.model.families["Slits"];
    let v = f.values("T", &BTreeMap::new()).unwrap();
    assert_eq!(f.host_voids(&v).unwrap().len(), 4);
    assert!((f.host_void_area(&v).unwrap() - 4.0 * 100.0 * 1200.0).abs() < 1.0);
}

#[test]
fn a_nested_familys_items_carry_its_symbols_and_shared_ones_keep_who_they_are() {
    let mut s = Session::new();
    let post = json!({"category": "generic", "types": {"P": {}}, "shared": true,
        "symbols": [{"line": [[-10, -10], [10, 10]]}],
        "forms": [{"profile": [[-10, -10], [10, -10], [10, 10], [-10, 10]], "from": 0, "to": 900}]});
    let rail = |count: u32| {
        json!({"name": "Rail", "category": "generic", "types": {"R": {}}, "nest": {"name": "Post", "definition": post},
        "nested_instances": [{"guid": N1, "family": "Post", "type": "P", "at": [50, 0]}],
        "groups": [{"guid": G, "name": "Posts", "instances": [N1]}], "arrays": [{"group": G, "count": count, "to": [100, 0]}]})
    };
    run(&mut s, "family", rail(3));
    let f = &s.model.families["Rail"];
    assert_eq!(middles(f, "R").iter().map(|m| m[0]).collect::<Vec<_>>(), [50, 150, 250]);
    assert_eq!(lines(f, "R").len(), 3, "each item's own symbols in plan");
    let v = f.values("R", &BTreeMap::new()).unwrap();
    let before: Vec<Vec<Guid>> = f.shared_instances(&v).into_iter().map(|x| x.path).collect();
    assert_eq!(before.len(), 3);
    assert_eq!(before[0][0].to_string(), N1, "the first is the instance itself");
    assert!(before.iter().all(|p| f.nested_values(p, &v).is_some()), "each names the family it shows");
    let shown: Vec<Vec<Guid>> = f.pieces(&v).unwrap().into_iter().map(|p| p.nested).collect();
    assert_eq!(shown, before, "the pieces say which item they are of");
    let mut more = f.clone();
    more.arrays[0].count = crate::family::Expr::Number(5.0);
    let after: Vec<Vec<Guid>> = more.shared_instances(&v).into_iter().map(|x| x.path).collect();
    assert_eq!((after.len(), &after[..3]), (5, &before[..]), "more posts, and the first three the same as they were");
    // In rows and columns, another column leaves the second row's items who they were.
    let mut grid = f.clone();
    let number = crate::family::Expr::Number;
    grid.arrays[0].kind = crate::array::Kind::Matrix;
    (grid.arrays[0].rows, grid.arrays[0].to2) = (Some(number(2.0)), Some([number(0.0), number(500.0)]));
    let three: Vec<Vec<Guid>> = grid.shared_instances(&v).into_iter().map(|x| x.path).collect();
    grid.arrays[0].count = number(4.0);
    let four: Vec<Vec<Guid>> = grid.shared_instances(&v).into_iter().map(|x| x.path).collect();
    assert_eq!((three.len(), four.len()), (6, 8));
    assert_eq!(three[3..], four[4..7]);
}

#[test]
fn arrays_of_3d_parts_that_dont_hold_are_refused_saying_why() {
    let mut s = Session::new();
    let big: Vec<Value> = (0..3)
        .map(|k| json!({"guid": format!("3f2504e0-4f89-41d3-9a0c-0305e82c33a{k}"), "profile": [[0, 0], [9, 0], [9, 9]], "to": 9}))
        .collect();
    let all: Vec<Value> = big.iter().map(|f| f["guid"].clone()).collect();
    for (change, says) in [
        (json!({"groups": [{"guid": G, "name": "Bar", "forms": [F2]}]}), "a form the family hasn't"),
        (json!({"groups": [{"guid": G, "name": "Bar"}]}), "it holds no symbols, forms"),
        (
            json!({"symbols": [{"guid": A, "line": [[0, 0], [9, 0]]}], "groups": [{"guid": G, "name": "Bar", "forms": [F1], "symbols": [A]}]}),
            "not both",
        ),
        (
            json!({"symbols": [{"guid": A, "line": [[0, 0], [9, 0]]}], "groups": [{"guid": G, "name": "Bar", "symbols": [A]}]}),
            "for an array of forms",
        ),
        (json!({"arrays": [{"group": G, "count": -1, "to": [100, 0]}]}), "it takes 0 to 1000"),
        (json!({"arrays": [{"group": G, "count": 2, "to": [100, 0], "host": {"plane": H}}]}), "its host"),
        (json!({"arrays": [{"group": G, "count": "Bras", "to": [100, 0]}]}), "Bras"),
        (
            json!({"arrays": [{"group": G, "kind": "matrix", "count": 900, "rows": 900, "to": [1, 0], "to2": [0, 1]}]}),
            "more than 1000 items",
        ),
        (
            json!({"forms": big, "groups": [{"guid": G, "name": "Bar", "forms": all}], "arrays": [{"group": G, "count": 900, "to": [1, 0]}]}),
            "more than 2000 copies",
        ),
    ] {
        let mut p = sash();
        for (k, v) in change.as_object().unwrap() {
            p[k] = v.clone();
        }
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{change}: {e}");
    }
}

#[test]
fn an_array_follows_a_renamed_parameter_and_goes_with_its_last_form() {
    let mut s = Session::new();
    run(&mut s, "family", sash());
    let mut f = s.model.families["Sash"].clone();
    f.rename_parameter("Bars", "Vertical Bars");
    f.rename_parameter("Width", "Glass Width");
    assert_eq!(middles(&f, "Two").len(), 2);
    assert!(f.unknown_names().is_empty(), "{:?}", f.unknown_names());
    run(&mut s, "family", json!({"name": "Sash", "delete_form": [F1]}));
    let f = &s.model.families["Sash"];
    assert!(f.groups.is_empty() && f.arrays.is_empty());
}

#[test]
fn a_cutter_outside_the_array_cuts_each_item_where_it_stands() {
    let mut s = Session::new();
    // Bars 100 apart through a void 250 wide over the first three.
    let bar = json!({"guid": F1, "profile": [[0, 0], [20, 0], [20, 20], [0, 20]], "from": 0, "to": 500});
    let notch = json!({"guid": F2, "void": true, "profile": [[-10, -10], [240, -10], [240, 30], [-10, 30]], "from": 400, "to": 600});
    run(
        &mut s,
        "family",
        json!({"name": "Bars", "category": "generic", "types": {"T": {}}, "forms": [bar, notch],
        "groups": [{"guid": G, "name": "Bar", "forms": [F1]}], "arrays": [{"group": G, "count": 5, "to": [100, 0]}]}),
    );
    let f = &s.model.families["Bars"];
    let tops: Vec<f64> = f.pieces(&f.values("T", &BTreeMap::new()).unwrap()).unwrap().iter().map(|p| p.top).collect();
    assert_eq!(tops, [400.0, 400.0, 400.0, 500.0, 500.0]);
}

/// Every field of an array of 3D parts given hostile values: refused, or a sound model that builds.
#[test]
fn hostile_arrays_of_3d_parts_never_panic_or_break_the_model() {
    let mut base = Session::new();
    let mut p = sash();
    p["parameters"] =
        json!([{"name": "Width", "value": 900}, {"name": "Bars", "kind": "integer", "value": 3}, {"name": "None", "value": 0}]);
    p["types"] = json!({"T": {}});
    run(&mut base, "family", p);
    let values = [
        json!(1e300),
        json!(-1e300),
        json!(f64::MAX),
        json!(1e-300),
        json!(5e-324),
        json!(0),
        json!(-1),
        json!(1.5),
        json!(1e9),
        json!(null),
        json!([]),
        json!({}),
        json!("Nope"),
        json!("None"),
        json!("1 / 0"),
        json!("0 / 0"),
        json!("(".repeat(10_000)),
    ];
    // What a linear array reads by each fit; what the other kinds read besides.
    let linear = ["count", "most", "least", "spacing", "to"].as_slice();
    let mut cases: Vec<(&str, &str, &str)> =
        ["last", "last_space", "between", "second"].iter().flat_map(|fit| linear.iter().map(move |f| ("linear", *fit, *f))).collect();
    cases.extend(["count", "centre", "angle", "host", "most"].map(|f| ("radial", "last", f)));
    cases.extend(["count", "rows", "to", "to2", "most"].map(|f| ("matrix", "last", f)));
    for (kind, fit, field) in cases {
        for v in &values {
            let mut a = json!({"group": G, "kind": kind, "count": 3, "to": [300, 0], "fit": fit, "host": upright()});
            match kind {
                "radial" => (a["centre"], a["angle"]) = (json!([50, 50]), json!(90)),
                "matrix" => (a["rows"], a["to2"]) = (json!(2), json!([0, 300])),
                _ => {}
            }
            match field {
                "most" | "least" => a["spacing"] = json!({field: v}),
                "to" | "to2" | "centre" => a[field] = json!([v, 0]),
                _ => a[field] = v.clone(),
            }
            let mut s = base.clone();
            let made = s.execute("family", &json!({"name": "Sash", "arrays": [a]})).is_ok();
            assert_eq!(s.model.check(), Ok(()), "{a} left a broken model");
            if made {
                let f = &s.model.families["Sash"];
                assert!(f.pieces(&f.values("T", &BTreeMap::new()).unwrap()).is_ok(), "{a}");
            }
        }
    }
}

/// How long a house of 100 windows takes with shared bars arrayed, against the same bars placed one by one: run it by name,
/// with `--ignored --nocapture`.
#[test]
#[ignore = "times"]
fn times_of_arrayed_shared_bars() {
    let guid = |k: usize| format!("3f2504e0-4f89-41d3-9a0c-{k:012}");
    let post = json!({"category": "generic", "types": {"P": {}}, "shared": true,
        "forms": [{"profile": [[-10, -10], [10, -10], [10, 10], [-10, 10]], "from": 0, "to": 900}]});
    for (arrays, items) in [(1, 12), (12, 5)] {
        for arrayed in [false, true] {
            let mut s = Session::new();
            let each = if arrayed { 1 } else { items };
            let bars: Vec<Value> = (0..arrays * each)
                .map(|k| json!({"guid": guid(k), "family": "Bar", "type": "P", "at": [(k % each) * 100, (k / each) * 100]}))
                .collect();
            let mut family = json!({"name": "Sash", "category": "generic", "types": {"T": {}}, "nest": {"name": "Bar", "definition": post},
                "nested_instances": bars});
            if arrayed {
                let g = |k: usize| guid(1000 + k);
                family["groups"] = (0..arrays).map(|k| json!({"guid": g(k), "name": format!("G{k}"), "instances": [guid(k)]})).collect();
                family["arrays"] = (0..arrays).map(|k| json!({"group": g(k), "count": items, "to": [100, 0]})).collect();
            }
            run(&mut s, "family", family);
            let time = std::time::Instant::now();
            let mut last = json!(null);
            for k in 0..100 {
                last = run(&mut s, "component", json!({"family": "Sash", "type": "T", "at": [(k % 10) * 3000, (k / 10) * 3000]}))["id"]
                    .clone();
            }
            let placed = time.elapsed();
            let time = std::time::Instant::now();
            run(&mut s, "move", json!({"ids": [last], "by": [10, 0]}));
            let moved = time.elapsed();
            let time = std::time::Instant::now();
            let r = run(&mut s, "schedule", json!({"name": "Bars", "category": "component", "fields": ["Family", "Type", "Count"]}));
            assert!(r["rows"].as_array().is_some_and(|x| !x.is_empty()));
            println!("{arrays} x {items} arrayed {arrayed}: place 100 {placed:?}, move one {moved:?}, schedule {:?}", time.elapsed());
        }
    }
}
