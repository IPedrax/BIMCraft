//! Splayed opening commands shared by the room daylight tests.

use super::{Id, Session, Value, json, run};

fn line(a: [i32; 2], b: [i32; 2]) -> Value {
    json!({"start": a, "end": b})
}

fn rect(half_width: i32, bottom: i32, top: i32) -> Vec<Value> {
    let (left, right) = (-half_width, half_width);
    vec![
        line([left, bottom], [right, bottom]),
        line([right, bottom], [right, top]),
        line([right, top], [left, top]),
        line([left, top], [left, bottom]),
    ]
}

/// A width-only splay in a 5000 × 3000 × 300 wall. Width and Height describe the fitted unit.
pub(crate) fn width_splay(category: &str) -> (Session, Id, Id) {
    width_splay_with(category, &[("-Wall Thickness / 2", 600, "Wall Thickness / 2", 500)])
}

/// Each cutter's endpoints through the wall, paired with its half width there.
pub(crate) fn width_splay_with(category: &str, cutters: &[(&str, i32, &str, i32)]) -> (Session, Id, Id) {
    let forms: Vec<_> = cutters
        .iter()
        .map(|&(from, a, to, b)| {
            json!({"host":{"plane":crate::family::CENTER_FRONT_BACK},"void":true,"cuts":"host",
               "from":from,"to":to,"sketch":rect(a,0,2100),"top":rect(b,0,2100)})
        })
        .collect();
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name":"Width Splay","category":category,"types":{"T":{}},
        "parameters":[{"name":"Width","value":1050},{"name":"Height","value":2100},{"name":"Sill Height","value":0}],
        "forms":forms}),
    );
    run(&mut s, "type", json!({"category":"wall","name":"Test 300","thickness":300}));
    let wall = run(&mut s, "wall", json!({"points":[[0,0],[5000,0]],"type":"Test 300","height":3000}))["ids"][0].as_u64().unwrap();
    let unit = run(&mut s, category, json!({"at":[2500,0],"family":"Width Splay"}))["id"].as_u64().unwrap();
    (s, wall, unit)
}
