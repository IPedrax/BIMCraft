//! The cutting by material of what isn't a plain box in a plain place: framed walls, floors that slope or are shaped, walls that
//! follow a roof, elements in the very same place or a hair apart, and sizes and coordinates at the ends of what is allowed.

use serde_json::{Value, json};

use super::P3;
use super::weave_tests::{BRICK, Piece, check, pieces, put, session, set, told, wall};
use crate::engine::Session;
use crate::face_void_tests::{id_of, run};
use crate::ids::Id;

const AROUND: (P3, P3) = ([2300.0, 1300.0, -150.0], [3700.0, 2700.0, 1100.0]);

fn rect() -> Value {
    json!([[0, 0], [6000, 0], [6000, 4000], [0, 4000]])
}

/// A floor that slopes, one shaped to a drain, and a wall that follows a sloped roof, each crossed by a wall, a column and a beam.
#[test]
fn what_slopes_and_what_is_shaped_is_cut_as_any() {
    let made = |s: &mut Session, k: &str| -> Id {
        match k {
            "sloped floor" => id_of(&run(
                s,
                "floor",
                json!({"boundary": rect(), "type": "Slab", "offset": 500, "slope": 4, "arrow": [[0, 2000], [6000, 2000]]}),
            )),
            "shaped floor" => {
                let f = id_of(&run(s, "floor", json!({"boundary": rect(), "type": "Slab", "offset": 600})));
                run(s, "edit_shape", json!({"id": f, "points": [{"at": [2900, 1900], "z": -60}]}));
                f
            }
            _ => {
                let w = wall(
                    s,
                    json!({"points": [[0, 2000], [6000, 2000]], "type": BRICK, "height": 3000, "base_offset": -1000, "join": false}),
                );
                let r = put(s, "sloped roof");
                run(s, "modify", json!({"id": w, "attach_top": r}));
                w
            }
        }
    };
    let mut wrong = Vec::new();
    for a in ["sloped floor", "shaped floor", "attached wall"] {
        for b in ["concrete wall", "round column", "steel column", "beam"] {
            told(&mut wrong, || {
                let mut s = session();
                made(&mut s, a);
                put(&mut s, b);
                assert!(check(&mut s, &format!("{a} and {b}"), AROUND) > 20, "{a} and {b}: nothing is shared");
            });
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A concrete column in a timber frame takes the place of its layers and of the studs in them; nothing else goes.
#[test]
fn a_column_in_a_framed_wall_has_its_place_to_itself() {
    let mut s = session();
    let w = wall(&mut s, json!({"points": [[0, 2000], [6000, 2000]], "type": "Timber Frame - 205mm", "height": 2700}));
    run(&mut s, "frame", json!({"id": w, "type": crate::framing::EUROPEAN_TYPE}));
    let col = put(&mut s, "column");
    set(&mut s, true);
    let all = pieces(&s);
    let mut seen = 0;
    for z in [300.0, 1200.0, 1900.0] {
        for (dx, dy) in [(0.0, 0.0), (-60.0, 40.0), (70.0, -50.0), (20.0, 60.0)] {
            let owners: Vec<Id> = all.iter().filter(|x| x.holds([3000.0 + dx, 2000.0 + dy, z])).map(|x| x.owner).collect();
            assert_eq!(owners, [col], "{dx} {dy} {z}");
        }
        // A metre away the wall is as it was.
        seen += usize::from(all.iter().any(|x| x.owner == w && x.holds([4111.0, 2000.0, z])));
    }
    assert_eq!(seen, 3);
}

/// The same element twice, moved by nothing, by a hair and by a tenth of a millimetre: each place is still one's.
#[test]
fn what_stands_in_the_very_same_place_is_shared_out_once() {
    let mut wrong = Vec::new();
    for k in [
        "wall",
        "concrete wall",
        "curved wall",
        "floor",
        "ceiling",
        "sloped ceiling",
        "sloped roof",
        "column",
        "round column",
        "beam",
        "footing",
    ] {
        for by in [0.0, 1e-4, 0.1] {
            told(&mut wrong, || {
                let mut s = session();
                put(&mut s, k);
                let other = put(&mut s, k);
                if by > 0.0 {
                    run(&mut s, "move", json!({"ids": [other], "by": [by, by]}));
                }
                check(&mut s, &format!("two of {k}, {by} apart"), AROUND);
            });
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// As thin, as big and as far as commands allow: nothing panics, every view draws, and off it is what it was.
#[test]
fn sizes_and_places_at_the_ends_of_what_is_allowed_are_drawn() {
    let far = crate::model::MAX_COORD * 0.99;
    let thin = json!([{"function": "finish", "material": "Plaster", "thickness": 0.1}, {"function": "structure", "material": "Concrete", "thickness": 0.1}]);
    for (x, long) in [(0.0, 1.0), (0.0, far), (far - 5000.0, 4000.0)] {
        let mut s = session();
        run(&mut s, "type", json!({"category": "wall", "name": "Foil", "layers": thin}));
        run(&mut s, "type", json!({"category": "floor", "name": "Foil", "layers": thin}));
        let ends = [[x, 0.0], [x + long, 0.0]];
        for (id, p) in [
            ("wall", json!({"points": ends, "type": "Foil", "height": 3000, "join": false})),
            ("wall", json!({"points": ends, "type": BRICK, "height": 1, "join": false})),
            ("wall", json!({"points": [[x, -1], [x, 1]], "type": "Core", "height": 3000})),
            ("floor", json!({"boundary": [[x, -1], [x + long, -1], [x + long, 1], [x, 1]], "type": "Foil"})),
            ("column", json!({"at": [x, 0], "height": 1})),
            ("beam", json!({"points": ends})),
        ] {
            // One a command won't have is refused, as it is with priorities off.
            let _ = s.execute(id, &p);
        }
        let off = super::solids(&s.model).len();
        set(&mut s, true);
        assert!(!super::solids(&s.model).is_empty() && off > 0);
        run(&mut s, "render", json!({"view": "Level 1", "width": 200, "height": 200}));
        run(&mut s, "section", json!({"start": [x - 100.0, -300.0], "end": [x + 100.0, 300.0], "name": "Skew"}));
        run(&mut s, "render", json!({"view": "Skew", "width": 200, "height": 200}));
        run(&mut s, "elements", json!({}));
        set(&mut s, false);
        assert_eq!(super::solids(&s.model).len(), off);
    }
}

/// A roof a dormer opens is cut by what goes through it beside the hole, and holds nothing in the hole.
#[test]
fn a_roof_a_dormer_opens_is_cut_beside_the_hole_and_has_nothing_in_it() {
    let mut s = session();
    let roof = |s: &mut Session, p: Value| id_of(&run(s, "roof", p));
    let main = roof(
        &mut s,
        json!({"level": "Level 2", "boundary": [[0, 0], [12000, 0], [12000, 8000], [0, 8000]], "type": "Warm", "slope": 45, "gables": [1, 3]}),
    );
    let dormer = roof(
        &mut s,
        json!({"level": "Level 2", "boundary": [[4700, 700], [7300, 700], [7300, 5000], [4700, 5000]], "type": "Warm", "slope": 30,
               "gables": [0, 2], "offset": 2000}),
    );
    let walls: Vec<Id> = [[[5000, 1000], [7000, 1000]], [[7000, 1000], [7000, 3000]], [[5000, 3000], [5000, 1000]]]
        .iter()
        .map(|p| wall(&mut s, json!({"points": p, "level": "Level 2", "type": "Core", "height": 3000})))
        .collect();
    run(&mut s, "column", json!({"at": [9000, 2000], "level": "Level 2", "height": 4000}));
    let picked = json!(walls.iter().map(|w| json!({"wall": w, "face": "inside"})).collect::<Vec<_>>());
    run(&mut s, "dormer_cut", json!({"roof": main, "dormer": dormer, "walls": picked}));
    let z = s.model.elevation(s.model.levels()[1].0);
    // Round the column, over the dormer's corner and in the hole.
    for (what, lo, hi) in [
        ("the column", [8600.0, 1600.0, z + 1200.0], [9400.0, 2400.0, z + 3000.0]),
        ("the dormer's corner", [4800.0, 800.0, z + 500.0], [5600.0, 1700.0, z + 3000.0]),
    ] {
        assert!(check(&mut s, what, (lo, hi)) > 20, "{what}: nothing is shared");
    }
    let hole = |x: &Piece| (0..40).any(|k| x.holds([6000.0, 1500.0, z + 900.0 + f64::from(k) * 20.0]));
    assert!(!pieces(&s).iter().any(|x| x.owner == main && hole(x)), "the roof is open under the dormer");
}
