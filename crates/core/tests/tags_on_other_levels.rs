//! What stands through several storeys is tagged in the plan of each: a tag stays in the plan it was asked for while that plan
//! shows what it names, and a plan that doesn't show it takes none.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::{Element, Id, Tag};
    use bimcraft_core::{render, sheet};
    use serde_json::{Value, json};

    fn run(s: &mut Session, command: &str, params: Value) -> Value {
        s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
    }

    fn id(v: &Value) -> Id {
        v["id"].as_u64().or_else(|| v["ids"][0].as_u64()).unwrap_or_else(|| panic!("no id in {v}"))
    }

    fn level(s: &Session, name: &str) -> Id {
        s.model.levels().into_iter().find(|(_, l)| l.name == name).unwrap_or_else(|| panic!("no level {name}")).0
    }

    fn tag(s: &Session, id: Id) -> Tag {
        match s.model.elements.get(id) {
            Some(Element::Tag(t)) => t.clone(),
            e => panic!("{id} is no tag: {e:?}"),
        }
    }

    fn tags(s: &Session) -> usize {
        s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Tag(_))).count()
    }

    /// Whether the plan of `view`, a level or a plan view, draws anything of `id`.
    fn draws(s: &Session, view: Id, id: Id) -> bool {
        render::plan(&s.model, view, 1200, 800).owners.contains(&Some(id))
    }

    /// Levels at 0, 3000 and 6200, and a structural column from the first to the last.
    fn tower() -> (Session, Id) {
        let mut s = Session::new();
        run(&mut s, "level", json!({"name": "Above", "elevation": 6200}));
        let column = id(&run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "top_level": "Above"})));
        (s, column)
    }

    #[test]
    fn a_column_through_two_storeys_is_tagged_in_each_plan_that_shows_it() {
        let (mut s, column) = tower();
        let (one, two) = (level(&s, "Level 1"), level(&s, "Level 2"));
        assert!(draws(&s, one, column) && draws(&s, two, column));
        let upper = id(&run(&mut s, "tag", json!({"ids": [column], "level": "Level 2", "offset": [800, 800]})));
        assert!(draws(&s, two, upper), "in the plan it was asked for");
        assert!(!draws(&s, one, upper), "and in no other");
        let listed = run(&mut s, "elements", json!({"category": "tag"}));
        assert_eq!(listed["elements"][0]["level"], json!(s.model.guid(two)), "report the level of the tag, not the column");
        // In its own level's plan as ever, asked for or not: a tag of no view.
        for p in [json!({"ids": [column], "level": "Level 1"}), json!({"ids": [column]})] {
            let lower = id(&run(&mut s, "tag", p));
            assert_eq!(tag(&s, lower).view, None);
            assert!(draws(&s, one, lower) && !draws(&s, two, lower));
        }
    }

    #[test]
    fn a_plan_view_of_an_upper_level_takes_the_tag_and_its_duplicate_a_copy() {
        let (mut s, column) = tower();
        let two = level(&s, "Level 2");
        let up = id(&run(&mut s, "duplicate_view", json!({"view": two, "name": "Columns"})));
        let t = id(&run(&mut s, "tag", json!({"ids": [column], "level": up, "offset": [800, 800]})));
        assert_eq!(tag(&s, t).view, s.model.elements.guid(up));
        let listed = run(&mut s, "elements", json!({"category": "tag"}));
        assert_eq!(listed["elements"][0]["level"], json!(s.model.guid(two)));
        assert_eq!(listed["elements"][0]["view"], json!(s.model.guid(up)));
        assert!(draws(&s, up, t) && !draws(&s, two, t));
        // One in the level's own plan goes with it into a duplicate with detailing.
        let own = id(&run(&mut s, "tag", json!({"ids": [column], "level": two})));
        let copy = id(&run(&mut s, "duplicate_view", json!({"view": two, "name": "Copy", "mode": "detailing"})));
        let copied: Vec<Id> = (s.model.elements.iter())
            .filter(|(_, e)| matches!(e, Element::Tag(t) if t.view == s.model.elements.guid(copy)))
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(copied.len(), 1);
        assert!(draws(&s, copy, copied[0]) && !draws(&s, copy, own));
    }

    #[test]
    fn a_plan_that_does_not_show_the_element_takes_no_tag_of_it() {
        let mut s = Session::new();
        let short = id(&run(&mut s, "structural_column", json!({"at": [0, 0], "level": "Level 1", "height": 2000})));
        for p in [json!({"ids": [short], "level": "Level 2"}), json!({"ids": [short], "level": "Level 2", "offset": [800, 800]})] {
            let why = s.execute("tag", &p).expect_err("the plan doesn't show it");
            assert!(why.contains("Level 2 doesn't show element") && why.contains(&short.to_string()) && why.contains("Level 1"), "{why}");
        }
        assert_eq!(tags(&s), 0, "nor is one left in its level's plan instead");
        // Hidden in the view, it isn't shown either.
        let (mut s, column) = tower();
        run(&mut s, "graphics", json!({"view": "Level 2", "hide": ["structuralcolumn"]}));
        assert!(s.execute("tag", &json!({"ids": [column], "level": "Level 2"})).is_err());
    }

    #[test]
    fn the_tag_shows_while_the_plan_reaches_its_column() {
        let (mut s, column) = tower();
        let two = level(&s, "Level 2");
        let t = id(&run(&mut s, "tag", json!({"ids": [column], "level": two, "offset": [800, 800]})));
        // On a sheet too, whose view keeps its frame between edits.
        let sheet = id(&run(&mut s, "sheet", json!({"number": "S-201", "name": "Columns"})));
        run(&mut s, "place", json!({"sheet": "S-201", "view": two}));
        assert!(sheet::draw(&s.model, sheet).is_some());
        // Cut short under the level, the column isn't there to tag; the tag waits for it.
        run(&mut s, "modify", json!({"id": column, "top_level": null, "height": 2000}));
        assert!(!draws(&s, two, column) && !draws(&s, two, t));
        run(&mut s, "modify", json!({"id": column, "top_level": "Above"}));
        assert!(draws(&s, two, column) && draws(&s, two, t));
        // So with the plan's own range.
        run(&mut s, "modify", json!({"id": column, "top_level": null, "height": 4000}));
        assert!(draws(&s, two, t));
        run(&mut s, "modify", json!({"id": two, "view_range": {"cut": 2000, "bottom": 1500, "depth": 1500}}));
        assert!(!draws(&s, two, t));
    }

    #[test]
    fn a_tag_of_another_level_is_kept_by_the_file() {
        let (mut s, column) = tower();
        let t = id(&run(&mut s, "tag", json!({"ids": [column], "level": "Level 2", "offset": [800, 800]})));
        let folder = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = folder.path().join("tower.bimc");
        run(&mut s, "save", json!({"path": path}));
        let mut again = Session::new();
        run(&mut again, "open", json!({"path": path}));
        assert_eq!(tag(&again, t), tag(&s, t));
        assert!(draws(&again, level(&again, "Level 2"), t) && !draws(&again, level(&again, "Level 1"), t));
    }

    #[test]
    fn what_else_stands_through_a_level_is_tagged_there_as_well() {
        let mut s = Session::new();
        run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "T", "layers": [{"function": "structure", "material": "Brick", "thickness": 200}]}),
        );
        let wall = id(&run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": "T", "height": 6000})));
        let stair = id(&run(&mut s, "stair", json!({"start": [1000, 2000], "angle": 0})));
        let (one, two) = (level(&s, "Level 1"), level(&s, "Level 2"));
        // The layer the upper plan cuts.
        let layer = id(&run(&mut s, "tag", json!({"ids": [wall], "material": true, "at": [2000, 0], "level": two})));
        for t in [
            id(&run(&mut s, "tag", json!({"ids": [wall], "level": two}))),
            id(&run(&mut s, "tag", json!({"ids": [stair], "level": two}))),
            layer,
        ] {
            assert!(draws(&s, two, t) && !draws(&s, one, t), "tag {t}");
        }
    }
}
