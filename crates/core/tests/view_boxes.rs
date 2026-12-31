//! What the views on sheets are framed by is carried on through edits that can't move it, and asked again where one may have.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::{Element, Id};
    use bimcraft_core::sheet::{self, kept::views_asked};
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, p: Value) -> Value {
        s.execute(command, &p).unwrap_or_else(|e| panic!("{command} {p}: {e}"))
    }

    /// A house of two storeys with a roof, its plan, a cropped plan, two elevations and a section on a sheet.
    fn house() -> (Session, Vec<Id>) {
        bimcraft_core::sheet::kept::HELD.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut s = Session::new();
        let shell = json!([[0, 0], [12000, 0], [12000, 8000], [0, 8000]]);
        run(&mut s, "wall", json!({"points": shell, "closed": true, "height": 3000}));
        run(&mut s, "wall", json!({"points": shell, "closed": true, "height": 3000, "level": "Level 2"}));
        run(&mut s, "roof", json!({"boundary": shell, "level": "Level 2", "offset": 3000, "slope": 30}));
        run(&mut s, "elevation", json!({"reference": [[0, 0], [12000, 0]], "at": [6000, -3000], "name": "South"}));
        run(&mut s, "elevation", json!({"reference": [[12000, 0], [12000, 8000]], "at": [15000, 4000], "name": "East"}));
        run(&mut s, "section", json!({"start": [-500, 4000], "end": [12500, 4000], "name": "Across"}));
        run(&mut s, "sheet", json!({"number": "A1", "name": "Sheet", "title_block": "none"}));
        let mut on = Vec::new();
        for (i, view) in ["Level 1", "Level 2", "South", "East", "Across"].iter().enumerate() {
            let p = json!({"sheet": "A1", "view": view, "scale": 100, "at": [150 + 150 * (i % 3), 120 + 200 * (i / 3)]});
            on.push(run(&mut s, "place", p)["id"].as_u64().unwrap());
        }
        (s, on)
    }

    /// Each frame is the one a model that has kept nothing gives.
    #[track_caller]
    fn true_frames(s: &Session, on: &[Id], what: &str) {
        let fresh = s.model.as_ref().clone();
        for id in on.iter().filter(|id| s.model.elements.contains_key(**id)) {
            assert_eq!(sheet::frame(&s.model, *id), sheet::frame(&fresh, *id), "{what}: viewport {id}");
        }
    }

    fn asked(s: &mut Session, command: &str, p: Value) -> u64 {
        let was = views_asked();
        run(s, command, p);
        views_asked() - was
    }

    #[test]
    fn an_edit_inside_asks_no_view_and_one_outside_each_once() {
        let (mut s, on) = house();
        run(&mut s, "wall", json!({"points": [[4000, 0], [4000, 8000]], "height": 3000}));
        true_frames(&s, &on, "the first wall");
        let inside = asked(&mut s, "wall", json!({"points": [[8000, 0], [8000, 8000]], "height": 3000}));
        assert_eq!(inside, 0, "a wall inside");
        let was = views_asked();
        assert!(on.iter().all(|id| sheet::frame(&s.model, *id).is_some()));
        assert_eq!(views_asked(), was, "nor to frame them after it");
        true_frames(&s, &on, "a wall inside");
        let wall = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).max().unwrap();
        assert_eq!(asked(&mut s, "door", json!({"host": wall, "at": [8000, 4000]})), 0, "a door inside");
        assert_eq!(asked(&mut s, "move", json!({"ids": [wall], "by": [-1000, 0]})), 0, "a wall moved inside");
        true_frames(&s, &on, "moved");
        let outside = asked(&mut s, "wall", json!({"points": [[4000, -9000], [6000, -9000]], "height": 2500}));
        assert!((1..=5).contains(&outside), "a wall south of all asks a view once at most: {outside} asked");
        true_frames(&s, &on, "a wall outside");
        assert_eq!(asked(&mut s, "wall", json!({"points": [[2000, 0], [2000, 8000]], "height": 3000})), 0, "and one inside after it");
        true_frames(&s, &on, "inside again");
    }

    #[test]
    fn the_frames_are_the_models_whatever_changes() {
        let (mut s, on) = house();
        let step = |s: &mut Session, command: &str, p: Value| {
            let made = run(s, command, p.clone());
            true_frames(s, &on, &format!("{command} {p}"));
            made
        };
        let far = step(&mut s, "wall", json!({"points": [[0, 20000], [3000, 20000]], "height": 9500}))["ids"][0].clone();
        step(&mut s, "door", json!({"host": far, "at": [1500, 20000]}));
        step(&mut s, "modify", json!({"ids": [far], "height": 12000}));
        step(&mut s, "move", json!({"ids": [far], "by": [0, -5000]}));
        step(&mut s, "delete", json!({"ids": [far]}));
        for _ in 0..3 {
            step(&mut s, "undo", json!({}));
        }
        step(&mut s, "redo", json!({}));
        step(&mut s, "text", json!({"text": "A note", "at": [-6000, 3000], "view": "Level 1"}));
        step(&mut s, "room", json!({"point": [6000, 4000], "name": "Hall"}));
        let walls: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).collect();
        step(&mut s, "dimension", json!({"refs": [{"id": walls[1]}, {"id": walls[3]}], "at": [6000, -9000], "view": "Level 1"}));
        step(&mut s, "grid", json!({"start": [-20000, 1000], "end": [20000, 1000]}));
        step(&mut s, "level", json!({"name": "Ridge", "elevation": 15000}));
        step(&mut s, "column", json!({"at": [-9000, 4000]}));
        step(&mut s, "floor", json!({"boundary": [[-14000, 0], [0, 0], [0, 8000], [-14000, 8000]]}));
        let south = s.model.elements.iter().find(|(id, _)| s.model.view_name(**id) == Some("South")).map(|(id, _)| *id).unwrap();
        step(&mut s, "modify", json!({"ids": [south], "crop": [0, 4000]}));
        step(&mut s, "wall", json!({"points": [[-30000, -2000], [-25000, -2000]], "height": 30000}));
        // A type's thickness, which is the walls' of it.
        let ty = s.model.elements.values().find_map(|e| if let Element::Wall(w) = e { Some(w.type_name.clone()) } else { None }).unwrap();
        step(&mut s, "type", json!({"category": "wall", "name": ty, "thickness": 700}));
    }

    /// A component drawn mostly by a model line of its family, far longer than its solids, takes the plan's edge with it.
    #[test]
    fn a_components_model_lines_and_a_doors_equipment_move_the_frame() {
        let (mut s, on) = house();
        run(
            &mut s,
            "family",
            json!({"name": "Long", "category": "generic", "types": {"A": {}},
                   "forms": [{"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 100}],
                   "model_lines": [{"start": [0, 50, 0], "end": [6000, 50, 0]}]}),
        );
        let step = |s: &mut Session, command: &str, p: Value| {
            let made = run(s, command, p.clone());
            true_frames(s, &on, &format!("{command} {p}"));
            made
        };
        let c = step(&mut s, "component", json!({"family": "Long", "at": [2000, 4000]}))["id"].clone();
        step(&mut s, "move", json!({"ids": [c], "by": [8000, 0]}));
        step(&mut s, "modify", json!({"id": c, "angle": 90}));
        step(&mut s, "move", json!({"ids": [c], "by": [0, 3000]}));
        step(&mut s, "mirror", json!({"ids": [c], "axis": [[0, 4000], [12000, 4000]], "copy": false}));
        step(&mut s, "delete", json!({"ids": [c]}));
        // A narrow tall sectional door, whose tracks reach in or out about as far as it is high.
        step(&mut s, "type", json!({"category": "door", "name": "Gate", "width": 900, "height": 2900, "operation": "sectional"}));
        let d = step(&mut s, "door", json!({"at": [3000, 0], "type": "Gate"}))["id"].clone();
        for flipped in [true, false] {
            step(&mut s, "modify", json!({"id": d, "flip_facing": flipped}));
        }
        step(&mut s, "move", json!({"ids": [d], "by": [4000, 0]}));
        step(&mut s, "delete", json!({"ids": [d]}));
    }

    /// A callout prints the number and the sheet of the view it opens: numbering that view, moving it to another number and renaming
    /// its sheet take the edge of the callout's plan with them.
    #[test]
    fn a_callouts_reference_moves_the_frame_of_its_plan() {
        let (mut s, on) = house();
        let step = |s: &mut Session, command: &str, p: Value| {
            let made = run(s, command, p.clone());
            true_frames(s, &on, &format!("{command} {p}"));
            made
        };
        let size = |s: &Session| {
            let (view, _) = sheet::frame(&s.model, on[0]).unwrap();
            (view.width, view.height)
        };
        let details = step(&mut s, "sheet", json!({"number": "A2", "name": "Details", "title_block": "none"}))["id"].clone();
        let edge = step(&mut s, "drafting_view", json!({"name": "Edge"}))["id"].clone();
        step(&mut s, "detail_line", json!({"view": edge, "start": [0, 0], "end": [1000, 0]}));
        step(&mut s, "detail_view", json!({"parent": "Level 1", "region": [[14500, 7500], [15500, 8500]], "drafting": edge}));
        let bare = size(&s);
        let place = json!({"sheet": "A2", "view": edge, "at": [100, 100], "detail_number": 1});
        let vp = step(&mut s, "place", place.clone())["id"].clone();
        let short = size(&s);
        assert!(short.0 > bare.0 && short.1 > bare.1, "{bare:?}, {short:?}");
        step(&mut s, "modify", json!({"id": vp, "detail_number": 1_234_567_890}));
        let long = size(&s);
        assert!(long.0 > short.0 && long.1 == short.1, "{short:?}, {long:?}");
        step(&mut s, "modify", json!({"id": details, "number": "A2-DETAILS"}));
        assert!(size(&s).0 > long.0);
        // Moved on its sheet, the view keeps both.
        let asks = asked(&mut s, "move", json!({"ids": [vp], "by": [20, 0]}));
        assert_eq!(asks, 0, "a view moved on its sheet moves no plan's edge");
        // Another view in its place, whose callout stands at the same spot of the storey above, takes the reference there.
        let above = step(&mut s, "drafting_view", json!({"name": "Edge above"}))["id"].clone();
        step(&mut s, "detail_line", json!({"view": above, "start": [0, 0], "end": [1000, 0]}));
        step(&mut s, "detail_view", json!({"parent": "Level 2", "region": [[14500, 7500], [15500, 8500]], "drafting": above}));
        step(&mut s, "replace_view", json!({"sheet": details, "view": edge, "with": above}));
        assert_eq!(size(&s), bare);
        step(&mut s, "undo", json!({}));
        assert!(size(&s).0 > long.0);
        step(&mut s, "modify", json!({"id": vp, "detail_number": null}));
        assert_eq!(size(&s), bare);
        step(&mut s, "undo", json!({}));
        step(&mut s, "delete", json!({"ids": [vp]}));
        assert_eq!(size(&s), bare);
    }
}
