//! Tables, legends and note blocks on sheets, through the commands an agent runs.

use crate::engine::Session;
use crate::model::Element;
use serde_json::json;

#[test]
fn a_table_reads_a_formula_over_its_columns_and_refreshes() {
    let mut s = Session::new();
    s.execute("sheet", &json!({"name": "KD"})).unwrap();
    s.execute(
        "table",
        &json!({"sheet": "A101", "at": [20, 200],
                "columns": ["Item", "Quantity"],
                "rows": [["Screw 8×220", "900"], ["Nail 3.1×90", "4500"], ["Total", ""]]}),
    )
    .unwrap();
    let id = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Table(_)).then_some(*id)).unwrap();
    // The table's total is a formula over the quantity column.
    let rows = json!([
        ["Screw 8×220", "900"],
        ["Nail 3.1×90", "4500"],
        ["Total", {"value": "", "source": {"formula": "{Quantity} * 2"}}]
    ]);
    s.execute("table", &json!({"id": id, "rows": rows})).unwrap();
    let reply = s.execute("refresh_table", &json!({"id": id})).unwrap();
    let rows = reply["tables"][0]["rows"].as_array().unwrap();
    assert_eq!(rows[2][1], "10800");
    let e = crate::commands::element_json(&s.model, id);
    assert_eq!(e["kind"], "table");
    assert!(e["size"][0].as_f64().unwrap_or(0.0) > 0.0);
}

#[test]
fn a_legend_lists_a_categorys_types_and_a_note_block_numbers_its_items() {
    let mut s = Session::new();
    s.execute("wall", &json!({"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true})).unwrap();
    s.execute("sheet", &json!({"name": "KD"})).unwrap();
    s.execute("legend", &json!({"sheet": "A101", "at": [20, 220], "category": "wall", "columns": ["Type", "Thickness"]})).unwrap();
    s.execute("note_block", &json!({"sheet": "A101", "at": [20, 120], "width": 90, "items": ["Fire protection", "Install as drawn"]}))
        .unwrap();
    let ids: Vec<u64> = s.model.elements.iter().filter_map(|(id, e)| matches!(e, Element::Table(_)).then_some(*id)).collect();
    assert_eq!(ids.len(), 2);
    let legend = s.execute("refresh_table", &json!({"id": ids[0]})).unwrap();
    assert!(legend["tables"][0]["rows"].as_array().is_some_and(|r| !r.is_empty()));
    let notes = s.execute("refresh_table", &json!({"id": ids[1]})).unwrap();
    let rows = notes["tables"][0]["rows"].as_array().unwrap();
    assert_eq!(rows[0][0], "1. Fire protection");
    assert_eq!(rows[1][0], "2. Install as drawn");
}

#[test]
fn a_table_survives_save_and_open() {
    let mut s = Session::new();
    s.execute("sheet", &json!({"name": "KD"})).unwrap();
    s.execute("table", &json!({"sheet": "A101", "at": [20, 200], "columns": ["Item"], "rows": [["Screw"]]})).unwrap();
    let path = std::env::temp_dir().join(format!("bimcraft-table-{}.bimc", std::process::id()));
    s.execute("save", &json!({"path": path})).unwrap();
    let mut t = Session::new();
    t.execute("open", &json!({"path": path})).unwrap();
    let _ = std::fs::remove_file(&path);
    assert!(t.model.elements.values().any(|e| matches!(e, Element::Table(_))));
}
