use serde_json::json;

use super::*;

/// The place, among a tree's own boxes, of the one called `name`.
fn box_of(t: &Tree, name: &str) -> usize {
    let base = t.base;
    t.rows()
        .into_iter()
        .flatten()
        .find_map(|c| match c {
            Cell::Field { edit, name: n, .. } if n == name => Some(edit - base),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a box called {name}"))
}

fn type_in(t: &mut Tree, name: &str, text: &str) {
    let at = box_of(t, name);
    t.edits.get_mut(at).expect("the box").text = text.to_string();
}

fn buttons(t: &Tree) -> Vec<(usize, String)> {
    t.rows()
        .into_iter()
        .flatten()
        .filter_map(|c| match c {
            Cell::Button { action: "tree_op", arg, label, .. } => Some((arg, label)),
            _ => None,
        })
        .collect()
}

#[test]
fn an_object_is_a_row_for_each_key_and_what_is_typed_goes_back_over_the_kinds_it_had() {
    let v = json!({"width_min": 1100.0, "walk_line": "centre", "open": false, "ratios": [1.5, 2, 3], "limits": {"low": 10, "high": 20}});
    let mut t = Tree::new(&v, 100);
    assert_eq!(t.edits.len(), 6, "a box each, and one for a list of plain values");
    let text = |t: &Tree, name: &str| t.edits.get(box_of(t, name)).map(|e| e.text.clone());
    assert_eq!(text(&t, "Width min").as_deref(), Some("1100"));
    assert_eq!(text(&t, "Ratios").as_deref(), Some("1.5, 2, 3"));
    assert_eq!(text(&t, "High").as_deref(), Some("20"));
    assert!(
        t.rows().iter().flatten().any(|c| matches!(c, Cell::Field { edit, .. } if *edit >= 100)),
        "the boxes are numbered from the base"
    );

    type_in(&mut t, "Width min", "1250,5");
    type_in(&mut t, "Walk line", "narrow_side");
    type_in(&mut t, "Open", "yes");
    type_in(&mut t, "Ratios", "4, 5");
    type_in(&mut t, "High", "25");
    let now = t.value().expect("every box can be read");
    assert_eq!(now["width_min"].as_f64(), Some(1250.5));
    assert_eq!(now["walk_line"], "narrow_side");
    assert_eq!(now["open"], true);
    assert_eq!(now["ratios"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()), Some(vec![4.0, 5.0]));
    assert_eq!((now["limits"]["low"].as_f64(), now["limits"]["high"].as_f64()), (Some(10.0), Some(25.0)));
}

#[test]
fn a_box_that_cannot_be_read_is_named_and_changes_nothing() {
    let v = json!({"width_min": 1100.0, "open": false, "limits": {"high": 20}, "ratios": [1, 2]});
    let mut t = Tree::new(&v, 0);
    type_in(&mut t, "Width min", "tall");
    assert!(t.value().is_err_and(|e| e.contains("Width min") && e.contains("tall")), "{:?}", t.value());
    type_in(&mut t, "Width min", "1100");
    type_in(&mut t, "High", "much");
    assert!(t.value().is_err_and(|e| e.contains("Limits / High")), "{:?}", t.value());
    type_in(&mut t, "High", "20");
    type_in(&mut t, "Open", "maybe");
    assert!(t.value().is_err());
    type_in(&mut t, "Open", "off");
    type_in(&mut t, "Ratios", "1, x");
    assert!(t.value().is_err(), "a list's item that is no number");
    type_in(&mut t, "Ratios", "");
    assert_eq!(t.value().expect("an empty list").get("ratios"), Some(&json!([])));
}

#[test]
fn a_table_of_plain_rows_has_a_row_of_boxes_each_and_rows_are_added_and_taken_away_keeping_what_was_typed() {
    let mut t = Tree::new(&json!([[1, 2, 3], [4, 5, 6]]), 0);
    assert_eq!(t.edits.len(), 6);
    assert_eq!(buttons(&t), [(0, "Delete".to_string()), (1, "Delete".to_string()), (2, "Add Row".to_string())]);
    type_in(&mut t, "2 3", "60");
    assert!(t.press(0).is_ok(), "the first row goes");
    assert_eq!(t.edits.len(), 3);
    assert_eq!(
        t.value().expect("a value").pointer("/0/2").and_then(Value::as_f64),
        Some(60.0),
        "what was typed in the row that stayed is kept"
    );
    assert!(t.press(1).is_ok(), "a row like the last, blank");
    let rows = t.value().expect("a value");
    assert_eq!(rows.as_array().map(Vec::len), Some(2));
    assert_eq!(rows.pointer("/1").and_then(Value::as_array).map(|r| r.iter().filter_map(Value::as_f64).sum::<f64>()), Some(0.0));
    assert!(t.press(99).is_ok(), "a button that is not there does nothing");
    type_in(&mut t, "1 1", "x");
    assert!(t.press(0).is_err() && t.edits.len() == 6, "a box that cannot be read stops a row going, and stays as typed");
}

#[test]
fn a_list_of_objects_is_a_card_each_named_by_its_name_with_delete_and_add_row() {
    let v = json!({"rooms": [{"name": "Kitchen", "area_min": 6}, {"name": "Bath", "area_min": 3}]});
    let mut t = Tree::new(&v, 0);
    let heads: Vec<String> = t
        .rows()
        .into_iter()
        .flatten()
        .filter_map(|c| if let Cell::Text { text, strong: true, .. } = c { Some(text) } else { None })
        .collect();
    assert!(heads.iter().any(|h| h == "Kitchen") && heads.iter().any(|h| h == "Bath"), "{heads:?}");
    assert_eq!(t.edits.len(), 4);
    let delete_bath = buttons(&t).into_iter().filter(|(_, l)| l == "Delete").nth(1).expect("a Delete for Bath").0;
    assert!(t.press(delete_bath).is_ok());
    assert_eq!(t.value().expect("a value")["rooms"].as_array().map(Vec::len), Some(1));
    let add = buttons(&t).into_iter().find(|(_, l)| l == "Add Row").expect("Add Row").0;
    assert!(t.press(add).is_ok());
    let rooms = t.value().expect("a value");
    assert_eq!(rooms.pointer("/rooms/1/name").and_then(Value::as_str), Some(""));
    assert_eq!(rooms.pointer("/rooms/1/area_min").and_then(Value::as_f64), Some(0.0), "a blank card has what the last had, empty");
}

#[test]
fn a_rule_with_more_boxes_than_a_form_takes_is_cut_short_and_the_rest_is_kept_and_a_deep_one_ends_in_words() {
    let many: Vec<Value> = (0..2_000).map(|i| json!([i, i])).collect();
    let mut t = Tree::new(&json!({"x": many}), 0);
    assert!(t.partial && t.edits.len() == MOST);
    assert_eq!(t.value().expect("a value")["x"].as_array().map(Vec::len), Some(2_000), "the rows that are not shown stay");

    let mut deep = json!(1);
    for _ in 0..12 {
        deep = json!({ "in": deep });
    }
    let t = Tree::new(&deep, 0);
    assert!(t.edits.len() < 12 && !t.rows().is_empty(), "it ends in words, not a hang");
}

#[test]
fn a_plain_value_is_read_as_the_kind_it_was() {
    assert_eq!(plain_over(&json!(5), " 4,5 "), Some(json!(4.5)));
    assert_eq!(plain_over(&json!(5), "abc"), None);
    assert_eq!(plain_over(&json!(5), "inf"), None);
    assert_eq!(plain_over(&json!(true), "No"), Some(json!(false)));
    assert_eq!(plain_over(&json!("a"), " b "), Some(json!("b")));
    assert_eq!(plain_over(&Value::Null, ""), Some(Value::Null), "a null stays null");
    assert_eq!(plain_over(&Value::Null, "7"), Some(json!(7.0)));
    assert_eq!(plain_over(&Value::Null, "seven"), Some(json!("seven")));
    assert_eq!(list_over(&json!([1, 2]), "3, 4, 5"), Some(json!([3.0, 4.0, 5.0])), "past the old length, as the last was");
    assert_eq!(list_over(&json!("not a list"), "1"), None);
    assert_eq!(human("breaker_a"), "Breaker a");
    assert_eq!(human(""), "");
}
