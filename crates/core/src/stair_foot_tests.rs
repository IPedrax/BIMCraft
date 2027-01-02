//! Stairs that go on below their foot (`extend_below`), to stand on the slab under a floor's finish.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Stair};
use crate::stairs;

/// A session with a stair of type `kind` east of the origin on level 0, with `own` on top, and its id.
fn stair(kind: Value, own: Value) -> (Session, u64) {
    let mut s = Session::new();
    let mut p = json!({"start": [0, 0], "end": [4000, 0], "width": 1000, "height": 3000});
    if kind.is_object() {
        let mut t = json!({"category": "stair", "name": "T"});
        t.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        s.execute("type", &t).unwrap();
        p["type"] = json!("T");
    }
    p.as_object_mut().unwrap().extend(own.as_object().unwrap().clone());
    let id = s.execute("stair", &p).unwrap()["id"].as_u64().unwrap();
    (s, id)
}

fn ifc(s: &mut Session) -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ifc");
    s.execute("save", &json!({"path": path})).unwrap();
    crate::bimc::read_to_string(&path).unwrap()
}

fn of(s: &Session, id: u64) -> Stair {
    let Some(Element::Stair(st)) = s.model.elements.get(id) else { panic!("{id} is no stair") };
    st.clone()
}

/// How low and how high the stair's solids reach, and how high its walk line goes.
fn reach(s: &Session, id: u64) -> (f64, f64) {
    let corners = stairs::solids(&s.model, &of(s, id)).unwrap().into_iter().flat_map(|x| x.shape.tris()).flatten();
    corners.fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])))
}

/// How low the stair's solids reach at `x` along it.
fn low_at(s: &Session, id: u64, x: f64) -> f64 {
    let m = &s.model;
    let mut low = f64::MAX;
    for solid in stairs::solids(m, &of(s, id)).unwrap() {
        for t in solid.shape.tris() {
            // Where the triangle crosses the plane at `x`.
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                if (a[0] - x) * (b[0] - x) < 0.0 {
                    low = low.min(a[2] + (b[2] - a[2]) * (x - a[0]) / (b[0] - a[0]));
                }
            }
        }
    }
    low
}

fn kinds() -> Vec<(&'static str, Value, Value)> {
    let stringers =
        json!({"construction": "stringers", "tread_thickness": 40, "riser_thickness": 20, "stringer_width": 40, "stringer_depth": 280});
    let with = |more: Value| {
        let mut t = stringers.clone();
        t.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        t
    };
    let bent = json!({"landings": [{"at": 6, "turn": 90, "winders": 3}]});
    let spiral = json!({"spiral": {"radius": 1200}});
    vec![
        ("slab", json!({"waist": 180, "tread_cover": 40}), json!({})),
        ("closed stringers", stringers.clone(), json!({})),
        ("open stringers", with(json!({"left_stringer": "open", "right_stringer": "open", "nosing": 25, "nosing_return": 25})), json!({})),
        ("carriage", json!({"construction": "carriage", "tread_thickness": 40, "carriage_width": 200, "carriage_depth": 250}), json!({})),
        ("steel pans", with(json!({"pan": 3, "nosing": 25})), json!({})),
        ("slab with winders", json!({"waist": 180}), bent.clone()),
        ("stringers with winders", stringers.clone(), bent),
        ("spiral slab", json!({"waist": 180}), spiral.clone()),
        ("spiral stringers", stringers.clone(), spiral.clone()),
        ("spiral post", json!({"construction": "treads", "tread_thickness": 40, "post": 100}), spiral),
        ("path", json!({"waist": 180}), json!({"path": [{"to": [2000, 0], "arc": 90}, {"to": [2000, 5000]}]})),
    ]
}

#[test]
fn a_stair_goes_on_below_its_foot_and_its_steps_stay_where_they_are() {
    for (name, kind, own) in kinds() {
        let (mut s, id) = stair(kind, own);
        let (low, high) = reach(&s, id);
        assert!(low.abs() < 1e-6, "{name} stands on its level: {low}");
        let steps = stairs::treads(&s.model, &of(&s, id));
        // Within the slab's own thickness, and far past it.
        for by in [40.0, 150.0, 900.0] {
            s.execute("modify", &json!({"id": id, "extend_below": by})).unwrap();
            let (lower, top) = reach(&s, id);
            assert!((lower + by).abs() < 1e-6, "{name} {by}: {lower}");
            assert!((top - high).abs() < 1e-6, "{name}: its top stays");
            assert_eq!(stairs::treads(&s.model, &of(&s, id)), steps, "{name}");
        }
    }
}

#[test]
fn its_first_step_alone_goes_down_to_a_slab_far_below() {
    let slab = json!({"waist": 180});
    let stringers = |open: &str| {
        json!({"construction": "stringers", "tread_thickness": 40, "riser_thickness": 20, "stringer_width": 40, "stringer_depth": 280,
            "left_stringer": open, "right_stringer": open})
    };
    for (name, kind) in [("slab", slab), ("closed", stringers("closed")), ("open", stringers("open"))] {
        let (s, id) = stair(kind.clone(), json!({"tread": 280, "extend_below": 900}));
        let (plain, on) = stair(kind, json!({"tread": 280}));
        assert!((low_at(&s, id, 150.0) + 900.0).abs() < 1e-6, "{name}");
        // Farther up its underside is where it always was.
        for x in [1300.0, 2100.0] {
            assert!((low_at(&s, id, x) - low_at(&plain, on, x)).abs() < 1e-6, "{name} at {x}");
        }
        assert!(low_at(&s, id, 420.0) > -500.0, "{name}: the second step doesn't");
    }
}

#[test]
fn a_stair_off_its_level_reaches_the_slab_in_3d_and_in_ifc_with_a_type_or_none() {
    // The slab's top is the level; the stair's foot is on 150 of finish over it.
    // In IFC heights are from its level: the slab's first step has a corner there, and the solid block of a stair of no type,
    // in a flight placed at the foot, starts 150 below it.
    for (kind, corner) in
        [(json!({"waist": 180, "tread_cover": 40, "riser_cover": 40}), "((0.,-500.,0.))"), (Value::Null, "((0.,0.,-150.))")]
    {
        let (mut s, id) = stair(kind.clone(), json!({"base_offset": -150, "height": 2850}));
        let low = |s: &Session| crate::view3d::bounds_among(&s.model, &[id].into())[&id][0][2];
        assert!((low(&s) - 150.0).abs() < 1.0, "{kind}: {}", low(&s));
        assert!(!ifc(&mut s).contains(corner), "{kind}");
        s.execute("modify", &json!({"id": id, "extend_below": 150})).unwrap();
        assert!(low(&s).abs() < 1.0, "{kind}: {}", low(&s));
        assert!(ifc(&mut s).contains(corner), "{kind}");
    }
}

#[test]
fn how_far_below_is_checked_and_an_old_file_says_nothing_of_it() {
    let (mut s, id) = stair(json!({"waist": 180}), json!({}));
    for bad in [json!(-1), json!(5001), json!("deep")] {
        assert!(s.execute("modify", &json!({"id": id, "extend_below": bad})).is_err(), "{bad}");
    }
    let said = serde_json::to_value(of(&s, id)).unwrap();
    assert!(said.get("extend_below").is_none(), "{said}");
    assert_eq!(serde_json::from_value::<Stair>(said).unwrap().extend_below, 0.0);
}
