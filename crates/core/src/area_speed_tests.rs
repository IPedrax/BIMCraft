//! What a wall that area lines follow costs: the engine checks what the move changed, never the whole project, and what is kept of
//! the walls is as good as made again.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

#[test]
fn a_wall_that_area_lines_follow_is_checked_with_what_it_changed_not_the_whole_model() {
    let mut s = Session::new();
    let made = run(&mut s, "wall", json!({"points": [[0, 0], [0, 8000], [10_000, 8000], [10_000, 0]], "closed": true}));
    let walls: Vec<Id> = made["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as Id).collect();
    // Enough elements that a model copied once more shares too few of its chunks to say what changed.
    let points: Vec<Value> = (0..1500).map(|k| json!([[20_000 + 100 * k, 0], [20_000 + 100 * k, 500]])).collect();
    for p in points {
        s.model_mut().insert(Element::AreaLine(crate::areas::AreaLine {
            level: s.model.guid(s.model.levels()[0].0),
            set: "Rentable".into(),
            curve: crate::curves::Curve::line(
                crate::geom::P2(p[0][0].as_f64().unwrap(), 0.0),
                crate::geom::P2(p[1][0].as_f64().unwrap(), 500.0),
            ),
            picked: None,
        }));
    }
    run(&mut s, "area_line", json!({"walls": "exterior", "set": "Gross Building"}));
    run(&mut s, "area", json!({"point": [5000, 4000], "name": "MAIN", "type": "Livable"}));
    let fallbacks = || crate::model::FALLBACKS.with(std::cell::Cell::get);
    let before = fallbacks();
    for by in [500, 700, -300] {
        // The outlines and the index kept are held to their twins as they are asked for.
        let told = run(&mut s, "move", json!({"ids": [walls[2]], "by": [by, 0]}));
        assert!(!told["area_lines"].as_array().unwrap().is_empty(), "{told}");
    }
    assert_eq!(fallbacks(), before, "a wall moved with its area lines checked the whole model");
    let index = s.model.wall_index();
    assert!(index.same(&crate::walls::Index::new(&s.model)));
    run(&mut s, "undo", json!({}));
    run(&mut s, "move", json!({"ids": [walls[0]], "by": [-200, 0]}));
    assert_eq!(fallbacks(), before);
}
