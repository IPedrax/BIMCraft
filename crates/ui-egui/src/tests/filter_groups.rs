//! Schedule Properties > Filter with rules joined by all, by any and in groups, and the grid's own filters beside them.

use super::*;
use bimcraft_core::schedule::Op;
use bimcraft_core::schedule::matching::Match;

/// Six doors marked D-1 to D-6, scheduled by mark, with Schedule Properties open on its Filter tab.
fn open() -> Harness<'static, BimApp> {
    let mut script = BOX.to_string();
    for i in 0..6 {
        script += &format!("\ndoor {{\"at\": [{}, {}], \"mark\": \"D-{}\"}}", 1200 + (i % 3) * 2400, if i < 3 { 0 } else { 6000 }, i + 1);
    }
    let mut h = app(&script);
    h.set_size(vec2(1500.0, 900.0));
    h.state_mut().run("schedule", json!({"name": "Doors", "category": "door", "fields": ["Mark", "Level", "Width"]}));
    h.run();
    browse(&mut h, "Doors");
    press(&mut h, "Schedule Fields");
    pick(&mut h, Role::Button, "Filter");
    h
}

fn filters(h: &Harness<BimApp>) -> (Match, Vec<(String, Op, Value, u8)>) {
    let sc = h.state().shown_schedule().unwrap().1;
    (sc.matching, sc.filters.into_iter().map(|f| (f.field, f.op, f.value, f.group)).collect())
}

fn rows(h: &Harness<BimApp>) -> Vec<String> {
    let sc = h.state().shown_schedule().unwrap().1;
    let t = bimcraft_core::schedule::table(&h.state().session.model, &sc).unwrap();
    t.rows.iter().map(|r| r[0].as_str().unwrap().to_string()).collect()
}

/// The first filter, `Mark equals D-2`, by hand.
fn first(h: &mut Harness<BimApp>) {
    press(h, "Add Filter");
    pick(h, Role::ComboBox, "Comparison");
    press(h, "equals");
    type_role(h, Role::TextInput, "Filter by:", "D-2");
    assert_eq!(rows(h), ["D-2"]);
}

#[test]
fn or_beside_a_filter_makes_a_choice_of_two() {
    let mut h = open();
    first(&mut h);
    assert!(h.query_by_label("Show the rows that match").is_none(), "one filter has nothing to join");
    press(&mut h, "+ Or");
    assert_eq!(rows(&h), ["D-2"], "the same again shows no row more until it is changed");
    type_role(&mut h, Role::TextInput, "Or:", "D-5");
    assert_eq!(rows(&h), ["D-2", "D-5"]);
    // A filter under them holds for both.
    press(&mut h, "Add Filter");
    let mark = |v: &str, group: u8| ("Mark".to_string(), Op::Equals, json!(v), group);
    let (how, of) = filters(&h);
    assert_eq!((how, &of[..2], of[2].3), (Match::All, &[mark("D-2", 1), mark("D-5", 1)][..], 0));
    assert!(h.query_by_role_and_label(Role::ComboBox, "And:").is_some());
    // One of the two gone, the other stands alone.
    h.get_all_by_label("Remove").next().unwrap().click();
    h.run();
    assert_eq!(filters(&h).1[0], mark("D-5", 0));
    // It is the first now, and nothing is left that joins by or.
    assert!(h.query_by_role_and_label(Role::TextInput, "Filter by:").is_some() && h.query_by_label("Or:").is_none());
}

#[test]
fn any_of_these_shows_what_matches_one_and_a_cells_filter_narrows_it() {
    let mut h = open();
    first(&mut h);
    press(&mut h, "Add Filter");
    assert_eq!(rows(&h), ["D-2"]);
    pick(&mut h, Role::ComboBox, "Show the rows that match");
    press(&mut h, "Any of these");
    let (how, of) = filters(&h);
    assert_eq!((how, of.len()), (Match::Any, 2));
    // The second, any mark there is, now shows them all.
    assert_eq!(rows(&h).len(), 6);
    press(&mut h, "Close");
    let at = h.get_by_label("D-3").rect().center();
    right_click_at(&mut h, at);
    choose_item(&mut h, "Leave Out This Value");
    assert_eq!(rows(&h), ["D-1", "D-2", "D-4", "D-5", "D-6"], "left out of every choice");
}

/// The tab in the three looks: `SHOTS=<folder> cargo test … filter_groups_shots -- --ignored`.
#[test]
#[ignore = "needs a graphics card or Mesa, and someone to look"]
fn filter_groups_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    for (look, dark) in [("light", false), ("dark", true)] {
        let mut h = open();
        h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
        h.state_mut().light_canvas = !dark;
        let rule = |f: &str, op: &str, v: Value, g: u8| json!({"field": f, "op": op, "value": v, "group": g});
        for (name, how, of) in [
            ("1-one", "all", json!([rule("Mark", "equals", json!("D-2"), 0)])),
            (
                "2-all-with-a-group",
                "all",
                json!([
                    rule("Mark", "equals", json!("D-2"), 1),
                    rule("Mark", "equals", json!("D-5"), 1),
                    rule("Level", "equals", json!("Level 1"), 0),
                    rule("Comments", "has-no-value", Value::Null, 0)
                ]),
            ),
            (
                "3-any-with-two-groups",
                "any",
                json!([
                    rule("Mark", "begins-with", json!("D-1"), 1),
                    rule("Width", "greater", json!(700), 1),
                    rule("Mark", "equals", json!("D-6"), 2),
                    rule("Level", "equals", json!("Level 1"), 2),
                    rule("Mark", "equals", json!("D-3"), 0)
                ]),
            ),
        ] {
            h.state_mut().run("schedule", json!({"name": "Doors", "match": how, "filters": of})).unwrap();
            h.run_steps(5);
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}-{look}.png"))).unwrap();
        }
    }
}
