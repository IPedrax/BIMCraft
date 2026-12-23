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

/// The legend's own strokes and fills on sheet A101, by colour.
fn legend_shows(s: &Session, color: crate::render::Rgb) -> bool {
    let legend = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Table(_)).then_some(*id));
    let sheet = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Sheet(_)).then_some(*id)).unwrap();
    let d = crate::sheet::draw(&s.model, sheet).unwrap();
    d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == legend).any(|(p, _)| match p {
        crate::render::Prim::Fill { color: c, .. } | crate::render::Prim::Line { color: c, .. } => *c == color,
        _ => false,
    })
}

#[test]
fn a_legend_of_filled_regions_shows_each_type_s_pattern_in_its_colour() {
    let mut s = Session::new();
    s.execute("sheet", &json!({"name": "KD"})).unwrap();
    s.execute("filled_region_type", &json!({"name": "Earth", "foreground": "Diagonal Up", "foreground_color": "#805020"})).unwrap();
    s.execute(
        "filled_region_type",
        &json!({"name": "Grass", "foreground": "Diagonal Up", "background": "Solid fill", "background_color": "#20a040"}),
    )
    .unwrap();
    s.execute("filled_region_type", &json!({"name": "Paving", "foreground": "Brick 225 x 75", "foreground_color": "#123456"})).unwrap();
    let r = s.execute("legend", &json!({"sheet": "A101", "at": [20, 220], "category": "region"})).unwrap();
    assert!(legend_shows(&s, crate::render::Rgb(0x12, 0x34, 0x56)), "a pattern of the building's size, small enough to show");
    assert!(legend_shows(&s, crate::render::Rgb(0x80, 0x50, 0x20)), "the pattern's lines, in the type's colour");
    assert!(legend_shows(&s, crate::render::Rgb(0x20, 0xa0, 0x40)), "the background, filled");
    // A region has no thickness, so a legend that isn't told its columns doesn't leave one empty.
    let table = crate::commands::element_json(&s.model, r["id"].as_u64().unwrap());
    assert_eq!(table["columns"].as_array().unwrap().len(), 1, "{table}");
    // Of names alone it is still as wide as its title.
    let wide =
        |s: &mut Session, title: &str| s.execute("legend", &json!({"id": r["id"], "title": title})).unwrap()["size"][0].as_f64().unwrap();
    assert!(wide(&mut s, "The site's hatches, as the landscape drawings have them") > 2.0 * wide(&mut s, "Site"));
}

#[test]
fn a_legend_of_walls_shows_the_layers_each_type_is_built_of() {
    let mut s = Session::new();
    s.execute("sheet", &json!({"name": "KD"})).unwrap();
    s.execute("material", &json!({"name": "Clay", "cut": "Diagonal Up", "cut_color": "#aa3311"})).unwrap();
    s.execute("material", &json!({"name": "Studs"})).unwrap();
    s.execute(
        "type",
        &json!({"category": "wall", "name": "Brick on stud", "layers": [
            {"material": "Clay", "thickness": 100, "function": "finish"}, {"material": "Studs", "thickness": 140, "function": "structure"}
        ]}),
    )
    .unwrap();
    let r = s.execute("legend", &json!({"sheet": "A101", "at": [20, 220], "category": "wall", "types": ["Brick on stud"]})).unwrap();
    assert!(legend_shows(&s, crate::render::Rgb(0xaa, 0x33, 0x11)), "the brick's own cut pattern");
    assert!(legend_shows(&s, crate::render::POCHE), "the structure, as a plan fills it");
    let table = crate::commands::element_json(&s.model, r["id"].as_u64().unwrap());
    assert_eq!(table["columns"].as_array().unwrap().len(), 2, "a wall has a thickness: {table}");
}
