//! Tables, legends, graphic legends and note blocks on sheets and in views, through the commands an agent runs.

use crate::engine::Session;
use crate::model::{Element, Id, Model};
use crate::table::{Graphic, TableKind};
use serde_json::{Value, json};

fn run(s: &mut Session, c: &str, p: Value) -> Value {
    s.execute(c, &p).unwrap_or_else(|e| panic!("{c} {p}: {e}"))
}

fn err(s: &mut Session, c: &str, p: Value) -> String {
    s.execute(c, &p).err().unwrap_or_else(|| panic!("{c} {p} was accepted"))
}

fn id_of(v: &Value) -> Id {
    v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
}

/// A Graphic Schedule of `category`, a schedule view in the Project Browser (not placed on a sheet yet).
fn graphic_schedule(s: &mut Session, category: &str, extra: Value) -> (Id, Value) {
    let mut params = json!({"category": category});
    if let (Some(dst), Some(src)) = (params.as_object_mut(), extra.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    let made = run(s, "graphic_schedule", params);
    (id_of(&made), made)
}

/// Graphic Schedule `id`'s content.
fn schedule_graphic(m: &crate::model::Model, id: Id) -> crate::table::GraphicSchedule {
    match m.elements.get(id) {
        Some(Element::Schedule(sc)) => sc.graphic.clone().unwrap_or_else(|| panic!("{id} isn't a graphic schedule")),
        _ => panic!("{id} isn't a graphic schedule"),
    }
}

/// Graphic Schedule `id` as the table it draws.
fn schedule_table(m: &crate::model::Model, id: Id) -> crate::table::Table {
    schedule_graphic(m, id).table(m)
}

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

#[test]
fn a_graphic_schedule_lists_door_and_window_types_with_elevations() {
    let mut s = Session::new();
    let (id, made) = graphic_schedule(&mut s, "door", json!({}));
    let Some(Element::Schedule(sc)) = s.model.elements.get(id) else { panic!("{id} isn't a schedule") };
    assert!(sc.graphic.is_some());
    assert_eq!(sc.of, "door");
    assert_eq!(made["kind"], "graphicschedule");
    assert_eq!(made["graphic"], "elevation");
    let t = schedule_table(&s.model, id);
    assert_eq!((t.kind, t.graphic), (TableKind::GraphicSchedule, Some(Graphic::Elevation)));
    let sh = crate::table::shown(&s.model, &t);
    assert!(sh.graphic_schedule);
    assert_eq!(sh.headings[0], "Graphic");
    assert_eq!(sh.headings[1..].iter().map(String::as_str).collect::<Vec<_>>(), ["Type", "Width", "Height"]);
    assert_eq!(sh.graphics.len(), sh.rows.len());
    assert!(sh.rows.len() > 2, "the project's own door types and the starter door family's types");
    for (row, g) in sh.rows.iter().zip(&sh.graphics) {
        assert!(row[0].is_empty(), "the graphic column holds the drawing, not text");
        let g = g.as_ref().unwrap_or_else(|| panic!("no elevation for {:?}", row[1]));
        assert!(!g.lines.is_empty());
        assert!(g.bounds[2] - g.bounds[0] > 1.0 && g.bounds[3] - g.bounds[1] > 1.0);
    }
    // The starter Single Door's 900 x 2100 type draws its family's elevation; its bounds are the opening's size.
    let (row, g) = sh.rows.iter().zip(&sh.graphics).find(|(r, _)| r[1] == "900 x 2100").expect("Single Door's 900 x 2100 type");
    assert_eq!((row[2].as_str(), row[3].as_str()), ("900", "2100"));
    let g = g.as_ref().unwrap();
    assert!((g.bounds[2] - g.bounds[0] - 900.0).abs() < 1.0);
    assert!((g.bounds[3] - g.bounds[1] - 2100.0).abs() < 1.0);
    // Its edges are the frame's and leaf's outlines, without triangulation diagonals: every edge is upright or level.
    for line in &g.lines {
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!((a.0 - b.0).abs() < 1e-6 || (a.1 - b.1).abs() < 1e-6, "a diagonal edge {:?} in {:?}", pair, line);
        }
    }
    // A window's family type too.
    let (wid, _) = graphic_schedule(&mut s, "window", json!({}));
    let w = schedule_table(&s.model, wid);
    let wsh = crate::table::shown(&s.model, &w);
    let (wrow, wg) = wsh.rows.iter().zip(&wsh.graphics).find(|(r, _)| r[1] == "1200 x 1500").expect("Fixed Window's 1200 x 1500 type");
    assert_eq!((wrow[2].as_str(), wrow[3].as_str()), ("1200", "1500"));
    let wg = wg.as_ref().unwrap();
    assert!((wg.bounds[2] - wg.bounds[0] - 1200.0).abs() < 1.0);
    assert!((wg.bounds[3] - wg.bounds[1] - 1500.0).abs() < 1.0);
}

#[test]
fn a_project_owned_type_draws_its_clear_opening_rectangle() {
    let mut s = Session::new();
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": ["Single 900 x 2100"]}));
    let t = schedule_table(&s.model, id);
    let sh = crate::table::shown(&s.model, &t);
    assert_eq!(sh.rows.len(), 1);
    assert_eq!(sh.rows[0][1], "Single 900 x 2100");
    assert_eq!(sh.rows[0][2], "900");
    assert_eq!(sh.rows[0][3], "2100");
    let g = sh.graphics[0].as_ref().expect("a project type draws its opening");
    assert_eq!(g.bounds, [-450.0, 0.0, 450.0, 2100.0]);
    assert_eq!(g.lines.len(), 1);
    assert_eq!(g.lines[0].len(), 5, "a closed rectangle");
}

#[test]
fn forms_hidden_in_the_front_elevation_are_not_drawn() {
    let mut s = Session::new();
    let door = |name: &str, vis: Value| {
        json!({
            "name": name,
            "category": "door",
            "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
            "types": {"900 x 2100": {}},
            "forms": [{
                "profile": [[-300, -20], [300, -20], [300, 20], [-300, 20]],
                "to": 1000,
                "visibility": vis
            }]
        })
    };
    run(&mut s, "family", door("Hidden Door", json!({"front_back": false})));
    run(&mut s, "family", door("Cut Door", json!({"only_when_cut": true})));
    run(&mut s, "family", door("Coarse Door", json!({"medium": false})));
    run(&mut s, "family", door("Shown Door", json!({"front_back": true, "medium": true})));
    let (id, _) = graphic_schedule(
        &mut s,
        "door",
        json!({"types": ["Hidden Door: 900 x 2100", "Cut Door: 900 x 2100", "Coarse Door: 900 x 2100", "Shown Door: 900 x 2100"]}),
    );
    let t = schedule_table(&s.model, id);
    let sh = crate::table::shown(&s.model, &t);
    assert_eq!(sh.rows.len(), 4);
    for (i, label) in ["Hidden Door", "Cut Door", "Coarse Door"].iter().enumerate() {
        let g = sh.graphics[i].as_ref().unwrap_or_else(|| panic!("{label} has no fallback"));
        // A hidden form leaves nothing, so the type falls back to its clear opening's rectangle.
        assert_eq!(g.bounds, [-450.0, 0.0, 450.0, 2100.0], "{label}");
        assert_eq!(g.lines.len(), 1);
    }
    let shown = sh.graphics[3].as_ref().expect("Shown Door");
    assert!(shown.bounds[2] - shown.bounds[0] <= 600.0 + 1e-6, "the visible form is twice 300 wide");
    assert!(shown.bounds[3] - shown.bounds[1] <= 1000.0 + 1e-6);
    assert!(shown.lines.len() > 1, "not the fallback rectangle");
}

#[test]
fn an_empty_or_degenerate_family_falls_back_safely() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Empty Door", "category": "door",
               "parameters": [{"name": "Width", "value": 800}, {"name": "Height", "value": 2100}],
               "types": {"800 x 2100": {}}, "forms": []}),
    );
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": ["Empty Door: 800 x 2100"]}));
    let t = schedule_table(&s.model, id);
    let g = crate::table::shown(&s.model, &t).graphics[0].clone().expect("fallback rectangle");
    assert_eq!(g.bounds, [-400.0, 0.0, 400.0, 2100.0]);
    // Fitting handles an empty or degenerate graphic without dividing by zero.
    let degenerate =
        crate::table::TypeGraphic { bounds: [0.0, 0.0, 0.0, 0.0], lines: vec![vec![crate::geom::P2(0.0, 0.0), crate::geom::P2(1.0, 1.0)]] };
    assert!(crate::table::fit_graphic(&degenerate, 32.0, 40.0, 2.0).is_empty());
    assert!(crate::table::opening_rectangle(0.0, 2100.0).is_none());
    let fitted = crate::table::fit_graphic(&g, 32.0, 40.0, 2.0);
    assert_eq!(fitted.len(), 1);
    for p in &fitted[0] {
        assert!(p.0 >= 1.9 && p.0 <= 30.1 && p.1 >= 1.9 && p.1 <= 38.1);
    }
    // Equal padding on each side, centred.
    let xs: Vec<f64> = fitted[0].iter().map(|p| p.0).collect();
    let zs: Vec<f64> = fitted[0].iter().map(|p| p.1).collect();
    let (xmin, xmax) = (xs.iter().cloned().fold(f64::INFINITY, f64::min), xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    let (zmin, zmax) = (zs.iter().cloned().fold(f64::INFINITY, f64::min), zs.iter().cloned().fold(f64::NEG_INFINITY, f64::max));
    assert!(((xmin + xmax) / 2.0 - 16.0).abs() < 1e-6);
    assert!(((zmin + zmax) / 2.0 - 20.0).abs() < 1e-6);
}

#[test]
fn a_graphic_schedule_is_made_in_the_browser_validates_and_is_placed_with_place() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Doors"})));
    let sheet = id_of(&run(&mut s, "sheet", json!({"number": "A-101"})));
    // Made in the Project Browser: no sheet, view or position is taken.
    for bad in [
        json!({"sheet": sheet, "category": "door"}),
        json!({"view": view, "category": "door"}),
        json!({"at": [10, 10], "category": "door"}),
    ] {
        let e = err(&mut s, "graphic_schedule", bad);
        assert!(e.contains("Project Browser") && e.contains("place"), "{e}");
    }
    let e = err(&mut s, "graphic_schedule", json!({"category": "room"}));
    assert!(e.contains("door or window"), "{e}");
    let e = err(&mut s, "graphic_schedule", json!({}));
    assert!(e.contains("category"), "{e}");
    let e = err(&mut s, "graphic_schedule", json!({"category": "door", "types": ["Nope"]}));
    assert!(e.contains("there's no door type `Nope`"), "{e}");
    let e = err(&mut s, "graphic_schedule", json!({"category": "door", "columns": ["Thickness"]}));
    assert!(e.contains("isn't a graphic schedule column"), "{e}");
    let e = err(&mut s, "graphic_schedule", json!({"category": "door", "graphic": "plan"}));
    assert!(e.contains("`graphic` is elevation"), "{e}");
    let e = err(&mut s, "graphic_schedule", json!({"category": "door", "graphic_width": 4}));
    assert!(e.contains("graphic_width"), "{e}");
    // A new one is a schedule view, not a table, and not on a sheet yet.
    let id = id_of(&run(&mut s, "graphic_schedule", json!({"category": "door"})));
    assert!(matches!(s.model.elements.get(id), Some(Element::Schedule(sc)) if sc.graphic.is_some() && sc.name == "Door Graphic Schedule"));
    assert!(!s.model.elements.values().any(|e| matches!(e, Element::Viewport(_))));
    // `place` puts it on a sheet through a viewport, as any schedule.
    let e = err(&mut s, "place", json!({"sheet": view, "view": id}));
    assert!(e.contains("sheet"), "{e}");
    let vp = id_of(&run(&mut s, "place", json!({"sheet": sheet, "view": id, "at": [100, 150]})));
    assert!(matches!(s.model.elements.get(vp), Some(Element::Viewport(v)) if v.view == s.model.guid(id)));
    // A table of another kind has no graphic, and `table`/`legend` don't take one.
    let e = err(&mut s, "legend", json!({"view": view, "at": [10, 10], "category": "wall", "graphic": "elevation"}));
    assert!(e.contains("graphic"), "{e}");
    let tid = id_of(&run(&mut s, "table", json!({"view": view, "at": [10, 10], "columns": ["A"], "rows": [["x"]]})));
    let Some(Element::Table(mut t)) = s.model.elements.get(tid).cloned() else { panic!() };
    t.graphic = Some(Graphic::Elevation);
    let e = crate::table::check(&s.model, &t).unwrap_err();
    assert!(e.contains("graphic schedule"), "{e}");
    t.graphic = None;
    t.kind = TableKind::GraphicSchedule;
    let e = crate::table::check(&s.model, &t).unwrap_err();
    assert!(e.contains("graphic"), "{e}");
}

#[test]
fn a_graphic_schedule_types_columns_and_refresh_follow_the_commands() {
    let mut s = Session::new();
    let (id, made) = graphic_schedule(
        &mut s,
        "door",
        json!({"types": ["Single 900 x 2100", "900 x 2100"], "columns": [
            {"heading": "Type", "label": "Door Type", "width": 42}, {"heading": "Family", "width": 35},
            {"heading": "Width", "width": 25}, {"heading": "Height", "width": 25}, {"heading": "Sill", "width": 20},
            {"heading": "Operation", "width": 30}
        ], "title": "Door scheme", "graphic_heading": "Elevation", "graphic_width": 36}),
    );
    assert_eq!(made["types"], json!(["Single 900 x 2100", "900 x 2100"]));
    let g = schedule_graphic(&s.model, id);
    assert_eq!(g.title, "Door scheme");
    assert_eq!((g.columns[0].heading.as_str(), g.columns[0].width), ("Elevation", 36.0));
    assert_eq!((g.columns[1].heading.as_str(), g.columns[1].label.as_str()), ("Type", "Door Type"));
    assert_eq!(g.columns[1..].iter().map(|c| c.width).collect::<Vec<_>>(), [42.0, 35.0, 25.0, 25.0, 20.0, 30.0]);
    let t = g.table(&s.model);
    let sh = crate::table::shown(&s.model, &t);
    assert_eq!(
        sh.headings.iter().map(String::as_str).collect::<Vec<_>>(),
        ["Elevation", "Door Type", "Family", "Width", "Height", "Sill", "Operation"]
    );
    assert_eq!(sh.widths, [36.0, 42.0, 35.0, 25.0, 25.0, 20.0, 30.0]);
    assert_eq!(sh.rows.len(), 2);
    assert_eq!(sh.rows[0][1], "Single 900 x 2100");
    assert_eq!(sh.rows[0][2], "", "a project type has no family");
    assert_eq!(sh.rows[1][1], "900 x 2100");
    assert_eq!(sh.rows[1][2], "Single Door");
    let (sid, _) =
        graphic_schedule(&mut s, "window", json!({"types": ["Fixed Window: 600 x 900"], "columns": ["Type", "Sill", "Operation"]}));
    let w = schedule_table(&s.model, sid);
    let wsh = crate::table::shown(&s.model, &w);
    // Fixed Window's 600 x 900 type has its sill at 1100 and opens fixed.
    assert_eq!(wsh.rows[0][1], "600 x 900");
    assert_eq!(wsh.rows[0][2], "1100");
    assert_eq!(wsh.rows[0][3], "Fixed");
    // Editing replaces columns/types/title and widths, keeps it a schedule view, and refreshes.
    let changed = run(
        &mut s,
        "graphic_schedule",
        json!({"id": id, "columns": [{"heading": "Type", "label": "Door Type", "width": 50}, {"heading": "Width", "width": 28}],
               "types": ["900 x 2100"], "title": "Doors", "graphic_heading": "Facade"}),
    );
    assert_eq!(changed["kind"], "graphicschedule");
    let g = schedule_graphic(&s.model, id);
    assert_eq!(g.title, "Doors");
    assert_eq!(g.columns[1].label, "Door Type");
    assert_eq!(g.columns[1..].iter().map(|c| c.width).collect::<Vec<_>>(), [50.0, 28.0]);
    let t = g.table(&s.model);
    let sh = crate::table::shown(&s.model, &t);
    assert_eq!(sh.headings.iter().map(String::as_str).collect::<Vec<_>>(), ["Facade", "Door Type", "Width"]);
    assert_eq!(sh.widths, [36.0, 50.0, 28.0]);
    assert_eq!(sh.rows.len(), 1);
    assert_eq!(sh.rows[0][1], "900 x 2100");
    // `refresh_table` reads the model again for a Graphic Schedule view.
    let refreshed = run(&mut s, "refresh_table", json!({"id": id}));
    assert_eq!(refreshed["tables"][0]["kind"], "graphicschedule");
    assert_eq!(refreshed["tables"][0]["rows"].as_array().unwrap().len(), 1);
    let e = crate::commands::element_json(&s.model, id);
    assert_eq!(e["kind"], "graphicschedule");
    assert_eq!(e["graphic"], "elevation");
    assert_eq!(e["columns"][0], "Facade");
}

#[test]
fn a_graphic_schedule_is_dragged_from_the_browser_onto_a_sheet_and_draws_its_elevations() {
    let mut s = Session::new();
    let (id, _) = graphic_schedule(&mut s, "door", json!({"title": "Doors"}));
    let sheet = id_of(&run(&mut s, "sheet", json!({"name": "Graphic Schedule"})));
    // Not on the sheet until placed, then a viewport as a schedule has.
    assert!(!s.model.elements.values().any(|e| matches!(e, Element::Viewport(_))));
    let vp = id_of(&run(&mut s, "place", json!({"sheet": sheet, "view": id, "at": [120, 180]})));
    let Some(Element::Viewport(v)) = s.model.elements.get(vp) else { panic!("no viewport") };
    assert_eq!(v.view, s.model.guid(id));
    let t = schedule_table(&s.model, id);
    let (w, h) = crate::table::size(&s.model, &t);
    assert!(w >= 32.0 + 12.0, "the graphic column is 32 mm wide plus data columns: {w}");
    assert!(h >= 40.0, "a data row is at least 40 mm high: {h}");
    let size = crate::sheet::size(&s.model, id, 1.0).expect("its view size");
    // The view's frame is whole pixels of paper: ceil(table mm × DENSITY) / DENSITY.
    let pixel = 1.0 / crate::sheet::DENSITY;
    assert!(
        size.0 >= w - 1e-9 && size.0 - w <= pixel + 1e-9 && size.1 >= h - 1e-9 && size.1 - h <= pixel + 1e-9,
        "{size:?} vs table {w} x {h}"
    );
    let traced =
        crate::sheet::draw_with_projection(&s.model, sheet, crate::sheet::Edges::Pictured).ok().flatten().expect("the sheet draws");
    assert!(traced.0.prims.iter().any(|p| matches!(p, crate::render::Prim::Line { .. })));
}

#[test]
fn a_table_in_a_drafting_view_extends_its_extent() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"scale": 1})));
    let plain = id_of(&run(&mut s, "table", json!({"view": view, "at": [500, 500], "columns": ["A", "B"], "rows": [["x", "y"]]})));
    let Some(Element::Table(pt)) = s.model.elements.get(plain) else { panic!() };
    let (pw, ph) = crate::table::size(&s.model, pt);
    let extent = crate::render::drafting_extent(&s.model, view).unwrap();
    assert!(extent[1].0 >= 500.0 + pw, "the plain table's width is in the extent");
    assert!(extent[0].1 <= 500.0 - ph, "the plain table's height is in the extent");
}

#[test]
fn a_graphic_schedule_is_edited_and_deleted_with_its_viewports() {
    let mut s = Session::new();
    let (id, _) = graphic_schedule(&mut s, "door", json!({}));
    let sheet = id_of(&run(&mut s, "sheet", json!({"name": "Graphic Schedule"})));
    let vp = id_of(&run(&mut s, "place", json!({"sheet": sheet, "view": id, "at": [120, 180]})));
    let changed = run(&mut s, "graphic_schedule", json!({"id": id, "title": "Doors", "columns": ["Type", "Width"]}));
    assert_eq!(changed["kind"], "graphicschedule");
    assert!(changed["sheet"].is_null());
    let g = schedule_graphic(&s.model, id);
    assert_eq!(g.title, "Doors");
    assert_eq!(crate::table::shown(&s.model, &g.table(&s.model)).rows.len(), crate::table::opening_types(&s.model, "door").len());
    // Deleting the sheet removes the viewport but keeps the schedule in the Project Browser.
    run(&mut s, "delete", json!({"ids": [sheet]}));
    assert!(s.model.elements.get(vp).is_none());
    assert!(s.model.elements.get(id).is_some());
    // Placing it again and deleting the schedule takes its viewport with it.
    let other = id_of(&run(&mut s, "sheet", json!({"name": "Other"})));
    let vp2 = id_of(&run(&mut s, "place", json!({"sheet": other, "view": id, "at": [120, 180]})));
    run(&mut s, "delete", json!({"ids": [id]}));
    assert!(s.model.elements.get(id).is_none());
    assert!(s.model.elements.get(vp2).is_none());
}

#[test]
fn a_graphic_schedule_round_trips_and_existing_tables_are_unchanged() {
    let mut s = Session::new();
    let (id, _) = graphic_schedule(
        &mut s,
        "door",
        json!({"columns": [{"heading": "Type", "width": 40}, {"heading": "Width", "width": 22}, {"heading": "Height", "width": 22}],
               "graphic_width": 34}),
    );
    let sheet = id_of(&run(&mut s, "sheet", json!({"name": "Graphic Schedule"})));
    // A plain legend still draws its placeholder and has no graphic.
    run(&mut s, "legend", json!({"sheet": sheet, "at": [200, 100], "category": "wall", "columns": ["Type", "Thickness"]}));
    let path = std::env::temp_dir().join(format!("bimcraft-graphic-legend-{}.bimc", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("\"graphic\":null"));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    let saved = schedule_graphic(&t.model, id);
    assert_eq!(saved.title, "Door Graphic Schedule");
    assert_eq!((saved.columns[0].width, saved.columns[1].heading.as_str()), (34.0, "Type"));
    assert_eq!(saved.columns[1..].iter().map(|c| c.width).collect::<Vec<_>>(), [40.0, 22.0, 22.0]);
    let sh = crate::table::shown(&t.model, &saved.table(&t.model));
    assert!(!sh.rows.is_empty() && sh.graphics.iter().any(|g| g.is_some()));
    // An older table (no `graphic`, no graphic legend) still reads as before.
    let new = crate::table::Table {
        view: s.model.guid(sheet),
        at: crate::geom::P2(10.0, 20.0),
        columns: vec![crate::table::Column { heading: "Item".into(), ..Default::default() }],
        rows: vec![vec![crate::table::Cell::literal("Screw")]],
        ..Default::default()
    };
    let mut value = serde_json::to_value(&new).unwrap();
    value.as_object_mut().unwrap().remove("graphic");
    let old: crate::table::Table = serde_json::from_value(value).unwrap();
    assert_eq!((old.kind, old.graphic), (TableKind::Table, None));
    assert_eq!(old.columns[0].heading, "Item");
}

#[test]
fn a_graphic_legend_is_one_doors_front_elevation_in_a_drafting_view() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Door", "scale": 1})));
    let made =
        run(&mut s, "graphic_legend", json!({"view": view, "at": [100, 200], "category": "door", "type": "900 x 2100", "title": "D-1"}));
    let id = id_of(&made);
    assert_eq!((made["kind"].as_str(), made["category"].as_str()), (Some("graphiclegend"), Some("door")));
    assert_eq!((made["family"].as_str(), made["type"].as_str()), (Some("Single Door"), Some("900 x 2100")));
    let Some(Element::GraphicLegend(g)) = s.model.elements.get(id) else { panic!("{id} isn't a graphic legend") };
    assert_eq!(g.view, s.model.guid(view));
    assert_eq!(
        (g.category.as_str(), g.family.as_deref(), g.type_name.as_str(), g.title.as_str()),
        ("door", Some("Single Door"), "900 x 2100", "D-1")
    );
    assert_eq!((g.at.0, g.at.1), (100.0, 200.0));
    // The elevation is drawn at actual size about `at`, the middle of the opening's bottom.
    let bounds = crate::table::graphic_legend_bounds(&s.model, g).expect("the elevation's bounds");
    assert_eq!((bounds[0].0, bounds[0].1, bounds[1].0, bounds[1].1), (-350.0, 200.0, 550.0, 2300.0));
    // The family's details are drawn: the handle forms (x 280..360, z 1000..1030) are lines of the elevation.
    let graphic = crate::table::graphic_legend_graphic(&s.model, g).expect("the elevation");
    let handle = graphic.lines.iter().any(|l| l.iter().any(|p| p.0 >= 270.0 && p.0 <= 370.0 && p.1 >= 990.0 && p.1 <= 1040.0));
    assert!(handle, "the door handle is in the elevation: {} lines", graphic.lines.len());
    let extent = crate::render::drafting_extent(&s.model, view).expect("drafting extent");
    assert!(extent[0].0 <= -350.0 && extent[1].0 >= 550.0 && extent[0].1 <= 200.0 && extent[1].1 >= 2300.0, "{extent:?}");
    let d = crate::render::drafting(&s.model, view, crate::render::drafting_fit(&s.model, view, 800, 600));
    assert!(d.prims.iter().any(|p| matches!(p, crate::render::Prim::Line { .. })));
    // A project-owned type has no family and is its clear opening's rectangle.
    let own = run(&mut s, "graphic_legend", json!({"view": view, "at": [0, 0], "category": "door", "type": "Single 900 x 2100"}));
    let own_id = id_of(&own);
    assert_eq!((own["family"].as_str(), own["type"].as_str()), (None, Some("Single 900 x 2100")));
    let Some(Element::GraphicLegend(pg)) = s.model.elements.get(own_id) else { panic!() };
    let pb = crate::table::graphic_legend_bounds(&s.model, pg).unwrap();
    assert_eq!((pb[0].0, pb[0].1, pb[1].0, pb[1].1), (-450.0, 0.0, 450.0, 2100.0));
    // A window's family type too, with its sill; no type picks the category's default family type.
    let win = run(&mut s, "graphic_legend", json!({"view": view, "at": [0, 0], "category": "window", "type": "Fixed Window: 600 x 900"}));
    let win_id = id_of(&win);
    assert_eq!((win["family"].as_str(), win["type"].as_str()), (Some("Fixed Window"), Some("600 x 900")));
    let Some(Element::GraphicLegend(wg)) = s.model.elements.get(win_id) else { panic!() };
    let wb = crate::table::graphic_legend_bounds(&s.model, wg).unwrap();
    assert!((wb[1].0 - wb[0].0 - 600.0).abs() < 1.0 && (wb[1].1 - wb[0].1 - 900.0).abs() < 1.0);
    let default = run(&mut s, "graphic_legend", json!({"view": view, "at": [0, 0], "category": "door"}));
    assert_eq!((default["family"].as_str(), default["type"].as_str()), (Some("Single Door"), Some("900 x 2100")));
}

#[test]
fn a_graphic_legend_validates_its_host_category_type_and_edits() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Door", "scale": 1})));
    let e = err(&mut s, "graphic_legend", json!({"sheet": "A101", "at": [0, 0], "category": "door"}));
    assert!(e.contains("drafting view"), "{e}");
    let sheet = id_of(&run(&mut s, "sheet", json!({"number": "A-101"})));
    let e = err(&mut s, "graphic_legend", json!({"view": sheet, "at": [0, 0], "category": "door"}));
    assert!(e.contains("drafting view"), "{e}");
    let e = err(&mut s, "graphic_legend", json!({"view": view, "at": [0, 0], "category": "room"}));
    assert!(e.contains("door or window"), "{e}");
    let e = err(&mut s, "graphic_legend", json!({"view": view, "at": [0, 0], "category": "door", "type": "Nope"}));
    assert!(e.contains("there's no door type `Nope`"), "{e}");
    let made = run(&mut s, "graphic_legend", json!({"view": view, "at": [0, 0], "category": "door"}));
    let id = id_of(&made);
    // Editing changes its place, title and type; it stays a graphic legend and is selected/validated as one.
    let changed = run(&mut s, "graphic_legend", json!({"id": id, "title": "D-2", "at": [50, 60]}));
    assert_eq!((changed["title"].as_str(), changed["type"].as_str()), (Some("D-2"), Some("900 x 2100")));
    let Some(Element::GraphicLegend(g)) = s.model.elements.get(id) else { panic!() };
    assert_eq!((g.at.0, g.at.1, g.title.as_str()), (50.0, 60.0, "D-2"));
    // `modify` moves it and edits its title as a parameter; `table` does not edit it.
    run(&mut s, "modify", json!({"id": id, "at": [70, 80], "title": "D-3"}));
    let Some(Element::GraphicLegend(g)) = s.model.elements.get(id) else { panic!() };
    assert_eq!((g.at.0, g.at.1, g.title.as_str()), (70.0, 80.0, "D-3"));
    let e = err(&mut s, "graphic_legend", json!({"id": 123456, "title": "x"}));
    assert!(e.contains("no element"), "{e}");
    let e = crate::commands::element_json(&s.model, id);
    assert_eq!((e["category"].as_str(), e["kind"].as_str()), (Some("graphiclegend"), Some("graphiclegend")));
    assert!(e["bounds"].is_array());
    // Duplicate copies it into the copied drafting view; deleting the view takes it too.
    let copy = id_of(&run(&mut s, "duplicate_view", json!({"view": view})));
    let copied = s.model.elements.iter().find_map(|(lid, e)| match e {
        Element::GraphicLegend(g) if s.model.same(g.view, copy) => Some(*lid),
        _ => None,
    });
    assert!(copied.is_some(), "the duplicate view has its own graphic legend");
    run(&mut s, "delete", json!({"ids": [view]}));
    assert!(s.model.elements.get(id).is_none(), "deleting the drafting view deletes its graphic legend");
}

#[test]
fn a_graphic_legend_round_trips_and_a_graphic_schedule_is_a_schedule_view() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Door", "scale": 1})));
    let gl = id_of(&run(&mut s, "graphic_legend", json!({"view": view, "at": [100, 200], "category": "door", "title": "D-1"})));
    let (gs, _) = graphic_schedule(&mut s, "door", json!({}));
    assert!(matches!(s.model.elements.get(gs), Some(Element::Schedule(sc)) if sc.graphic.is_some()));
    let path = std::env::temp_dir().join(format!("bimcraft-graphic-legend-one-{}.bimc", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert!(matches!(t.model.elements.get(gl), Some(Element::GraphicLegend(g)) if g.title == "D-1"));
    assert!(matches!(t.model.elements.get(gs), Some(Element::Schedule(sc)) if sc.graphic.is_some()));
}

#[test]
fn a_graphic_legends_title_inserts_family_and_type_parameters() {
    let mut s = Session::new();
    let view = id_of(&run(&mut s, "drafting_view", json!({"name": "Door", "scale": 1})));
    let made = run(
        &mut s,
        "graphic_legend",
        json!({"view": view, "at": [0, 0], "category": "door", "type": "900 x 2100", "title_font": "IBM Plex Sans",
               "title": "{FamilyName} {FamilyType} {Width}x{Height} {Frame Width} {Unknown}"}),
    );
    assert_eq!(made["title_font"], "IBM Plex Sans");
    let id = id_of(&made);
    let Some(Element::GraphicLegend(g)) = s.model.elements.get(id) else { panic!() };
    assert_eq!(g.title_font, "IBM Plex Sans");
    let tokens = crate::table::graphic_legend_parameter_tokens(&s.model, g);
    assert!(tokens.iter().any(|(n, v)| n == "FamilyName" && v == "Single Door"), "{tokens:?}");
    assert!(tokens.iter().any(|(n, v)| n == "FamilyType" && v == "900 x 2100"), "{tokens:?}");
    assert!(tokens.iter().any(|(n, v)| n == "Width" && v == "900"), "{tokens:?}");
    assert!(tokens.iter().any(|(n, v)| n == "Frame Width" && v == "50"), "{tokens:?}");
    assert!(tokens.iter().any(|(n, v)| n == "Leaf Thickness" && v == "40"), "{tokens:?}");
    assert_eq!(crate::table::graphic_legend_title(&s.model, g), "Single Door 900 x 2100 900x2100 50 {Unknown}");
    // Spaces in a token don't matter either: `{FrameWidth}` names the same parameter.
    run(&mut s, "graphic_legend", json!({"id": id, "title": "{FrameWidth}"}));
    let Some(Element::GraphicLegend(g)) = s.model.elements.get(id) else { panic!() };
    assert_eq!(crate::table::graphic_legend_title(&s.model, g), "50");
    // Spaces and case in a token don't matter; the drawing uses the expanded title.
    run(&mut s, "graphic_legend", json!({"id": id, "title": "{family name} — {familytype} ({width})"}));
    let Some(Element::GraphicLegend(g)) = s.model.elements.get(id) else { panic!() };
    assert_eq!(crate::table::graphic_legend_title(&s.model, g), "Single Door — 900 x 2100 (900)");
    // Its font is a parameter changed by `modify`, as Properties does.
    run(&mut s, "modify", json!({"id": id, "title_font": "Arial"}));
    let Some(Element::GraphicLegend(g)) = s.model.elements.get(id) else { panic!() };
    assert_eq!(g.title_font, "Arial");
}

#[test]
fn a_graphic_schedules_row_height_controls_each_row_and_has_its_default() {
    let mut s = Session::new();
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": ["900 x 2100"], "style": {"row_height": 10.0}}));
    let g = schedule_graphic(&s.model, id);
    let rows = crate::table::shown(&s.model, &g.table(&s.model)).rows.len();
    let t10 = g.table(&s.model);
    let h10 = crate::table::size(&s.model, &t10).1;
    run(&mut s, "graphic_schedule", json!({"id": id, "style": {"row_height": 20.0}}));
    let g = schedule_graphic(&s.model, id);
    let t20 = g.table(&s.model);
    let h20 = crate::table::size(&s.model, &t20).1;
    // The data rows (every row but the heading) grow from 10 to 20 mm each.
    assert!((h20 - h10 - 10.0 * rows as f64).abs() < 1e-6, "10 mm: {h10}, 20 mm: {h20}, {rows} rows");
    // A row height of 0 keeps the default tall row for an elevation.
    run(&mut s, "graphic_schedule", json!({"id": id, "style": {"row_height": 0.0}}));
    let g = schedule_graphic(&s.model, id);
    let h0 = crate::table::size(&s.model, &g.table(&s.model)).1;
    assert!(h0 > h20, "automatic height: {h0}");
}

/// The piece of wall graphic schedule `id` shows round row `row`'s opening.
fn wall_of(m: &crate::model::Model, id: Id, row: usize) -> crate::table::WallPiece {
    crate::table::shown(m, &schedule_table(m, id)).walls[row].clone().expect("a piece of wall")
}

/// How many pixels of sheet `sheet`'s PNG are exactly `tone`.
fn pixels_of(s: &Session, sheet: Id, tone: crate::render::Rgb) -> usize {
    let d = crate::sheet::draw(&s.model, sheet).expect("the sheet draws");
    let png = crate::render::png(&d).expect("a picture");
    let pm = tiny_skia::Pixmap::decode_png(&png).expect("a PNG");
    pm.pixels().iter().filter(|p| (p.red(), p.green(), p.blue()) == (tone.0, tone.1, tone.2)).count()
}

#[test]
fn a_graphic_schedule_shows_a_piece_of_wall_round_each_opening_when_asked() {
    let mut s = Session::new();
    let sheet = id_of(&run(&mut s, "sheet", json!({"number": "A-101"})));
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": ["900 x 2100"]}));
    run(&mut s, "place", json!({"sheet": sheet, "view": id, "at": [100, 150]}));
    // Without asking there is none, nothing is stored, and nothing is toned on the sheet.
    assert_eq!(crate::table::shown(&s.model, &schedule_table(&s.model, id)).walls, [None]);
    assert!(!serde_json::to_string(&schedule_graphic(&s.model, id)).unwrap().contains("wall_around"));
    assert!(crate::commands::element_json(&s.model, id).get("wall_around").is_none());
    let plain = pixels_of(&s, sheet, crate::table::WALL_TONE);
    // Asked for, 300 mm shows on both sides and over the door, and the wall stops at the floor.
    run(&mut s, "graphic_schedule", json!({"id": id, "wall_around": 300}));
    let w = wall_of(&s.model, id, 0);
    assert_eq!((w.bounds, w.floor), ([-750.0, 0.0, 750.0, 2400.0], true));
    assert_eq!(w.holes.len(), 1);
    assert!((crate::geom::area(&w.holes[0]) - 900.0 * 2100.0).abs() < 1.0, "the opening is cut out");
    let toned = pixels_of(&s, sheet, crate::table::WALL_TONE);
    // Its fills keep their colours while it is selected, or the opening would be lost in the wall's tint.
    let d = crate::sheet::draw(&s.model, sheet).unwrap();
    let kept = d.parts.iter().filter(|p| **p == crate::render::Part::Picture).count();
    assert_eq!(kept, 2, "the wall and what is cut out of it");
    assert!(toned > plain + 500, "{toned} pixels of wall, {plain} without (the edges of letters)");
    assert_eq!(crate::commands::element_json(&s.model, id)["wall_around"], 300.0);
    // The elevation is fitted with its wall: the same cell, a smaller door.
    let t = schedule_table(&s.model, id);
    let sh = crate::table::shown(&s.model, &t);
    assert_eq!(sh.graphics[0].as_ref().unwrap().bounds, w.bounds);
    // An edit of something else keeps it; 0 takes it off again.
    run(&mut s, "graphic_schedule", json!({"id": id, "title": "Doors"}));
    assert_eq!(schedule_graphic(&s.model, id).wall_around, 300.0);
    run(&mut s, "graphic_schedule", json!({"id": id, "wall_around": 0}));
    assert_eq!(pixels_of(&s, sheet, crate::table::WALL_TONE), plain);
    // It is held to a sensible size, and is a graphic schedule's alone.
    for bad in [json!(-1), json!(3001), json!(1e300)] {
        let e = err(&mut s, "graphic_schedule", json!({"id": id, "wall_around": bad}));
        assert!(e.contains("wall_around"), "{e}");
    }
    let t = crate::table::Table { wall_around: 300.0, columns: vec![Default::default()], ..Default::default() };
    assert!(crate::table::check(&s.model, &t).unwrap_err().contains("graphic schedule only"));
}

#[test]
fn a_windows_piece_of_wall_goes_all_round_it_and_is_saved() {
    let mut s = Session::new();
    let (id, _) = graphic_schedule(&mut s, "window", json!({"types": ["Fixed Window: 600 x 900"], "wall_around": 200}));
    let w = wall_of(&s.model, id, 0);
    assert_eq!((w.bounds, w.floor), ([-500.0, -200.0, 500.0, 1100.0], false));
    let path = std::env::temp_dir().join(format!("bimcraft-wall-around-{}.bimc", std::process::id()));
    run(&mut s, "save", json!({"path": path}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    assert_eq!(schedule_graphic(&t.model, id).wall_around, 200.0);
}

#[test]
fn a_familys_own_void_shapes_the_opening_and_its_casing_hides_the_wall() {
    let mut s = Session::new();
    // A gabled opening, 1000 wide, 1000 to its eaves and 1500 to its point, with a casing board 200 outside its left jamb.
    run(
        &mut s,
        "family",
        json!({"name": "Gabled", "category": "window",
        "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}],
        "types": {"One": {}},
        "forms": [
            {"plane": "xz", "profile": [[-500, 0], [500, 0], [500, 1000], [0, 1500], [-500, 1000]], "from": -500, "to": 500,
             "void": true, "cuts": "host"},
            {"profile": [[-700, -120], [-500, -120], [-500, -100], [-700, -100]], "to": 1000}
        ]}),
    );
    let (id, _) = graphic_schedule(&mut s, "window", json!({"types": ["One"], "wall_around": 300}));
    let w = wall_of(&s.model, id, 0);
    let area: f64 = w.holes.iter().map(|h| crate::geom::area(h)).sum();
    assert!((area - 1_250_000.0).abs() < 1.0, "the gable, not its box: {area}");
    let over = |x: f64, z: f64| w.covers.iter().any(|c| crate::geom::contains(c, crate::geom::P2(x, z)));
    assert!(over(-600.0, 400.0) || over(-610.0, 400.0), "the casing hides the wall");
    assert!(!over(600.0, 500.0), "the other side is bare wall");
    assert!(w.covers.iter().chain(&w.holes).all(|r| crate::geom::area(r) > 0.0), "all turn one way, so overlaps add up");
}

#[test]
fn a_graphic_schedule_and_a_legend_follow_the_renames_of_the_types_they_show() {
    let mut s = Session::new();
    let (family, ty) = s
        .model
        .families
        .iter()
        .find(|(_, f)| f.category == crate::family::Category::Door)
        .map(|(n, f)| (n.clone(), f.types.keys().next().unwrap().clone()))
        .unwrap();
    // A type of the project's own, of no family, as an older file and an import have them.
    s.model_mut()
        .types
        .door
        .insert("Plain 900".into(), crate::model::OpeningType { width: 900.0, height: 2100.0, sill: 0.0, operation: None });
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": [format!("{family}: {ty}"), "Plain 900"]}));
    let view = run(&mut s, "drafting_view", json!({"name": "Doors"}))["id"].as_u64().unwrap();
    let legend =
        run(&mut s, "graphic_legend", json!({"view": view, "at": [0, 0], "type": format!("{family}: {ty}")}))["id"].as_u64().unwrap();
    run(&mut s, "rename", json!({"family": family, "rename": "Entry Door"}));
    run(&mut s, "rename", json!({"category": "door", "type": "Plain 900", "rename": "D1"}));
    let g = schedule_graphic(&s.model, id);
    assert_eq!(
        g.types.iter().map(|t| (t.family.as_deref(), t.type_name.as_str())).collect::<Vec<_>>(),
        [(Some("Entry Door"), ty.as_str()), (None, "D1")]
    );
    let Some(Element::GraphicLegend(l)) = s.model.elements.get(legend) else { panic!() };
    assert_eq!((l.family.as_deref(), l.type_name.as_str()), (Some("Entry Door"), ty.as_str()));
    // A file keeps them, whatever it holds the names as.
    let file = serde_json::to_string(&*s.model).unwrap();
    let read = Model::read(&file).unwrap().0;
    assert_eq!(schedule_graphic(&read, id).types, g.types);
}

#[test]
fn a_graphic_schedule_out_of_range_is_refused_and_its_text_is_a_table() {
    let mut s = Session::new();
    for bad in [
        json!({"category": "door", "width": 1e300}),
        json!({"category": "wall"}),
        json!({"category": "door", "types": ["No such"]}),
        json!({"category": "door", "merges": [{"row": 0, "col": 60, "span": 9}]}),
    ] {
        assert!(s.execute("graphic_schedule", &bad).is_err(), "{bad}");
    }
    let (id, _) = graphic_schedule(&mut s, "door", json!({}));
    let Some(Element::Schedule(sc)) = s.model.elements.get(id) else { panic!() };
    let t = crate::schedule::table(&s.model, sc).unwrap();
    assert_eq!(t.columns.iter().map(|c| c.heading.as_str()).collect::<Vec<_>>(), ["Type", "Width", "Height"]);
    assert_eq!(t.rows.len(), crate::table::opening_types(&s.model, "door").len());
    // The browser keeps them in a group of their own, whatever they are called.
    run(&mut s, "modify", json!({"id": id, "name": "Door Schedule 1"}));
    let rows = crate::browser::rows(&s.model, crate::browser::Tree::Schedules);
    assert!(rows.iter().any(|r| r.kind == crate::browser::RowKind::GraphicSchedule && r.element == Some(id)));
}

#[test]
fn a_boards_faces_draw_no_diagonals_where_the_front_and_the_back_split_alike() {
    let mut s = Session::new();
    // A casing round three sides, front and back triangulated alike: its two outlines and nothing across them.
    run(
        &mut s,
        "family",
        json!({"name": "Cased", "category": "door",
               "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
               "types": {"One": {}},
               "forms": [{"plane": "xz", "from": 100, "to": 130, "profile":
                   [[-550, 0], [-450, 0], [-450, 2100], [450, 2100], [450, 0], [550, 0], [550, 2200], [-550, 2200]]}]}),
    );
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": ["One"]}));
    let sh = crate::table::shown(&s.model, &schedule_table(&s.model, id));
    let lines = &sh.graphics[0].as_ref().expect("its elevation").lines;
    assert_eq!(lines.len(), 8, "one line a side: {lines:?}");
    assert!(lines.iter().all(|l| (l[0].0 - l[1].0).abs() < 1e-6 || (l[0].1 - l[1].1).abs() < 1e-6), "{lines:?}");
}

#[test]
fn two_boards_back_to_back_draw_no_diagonals() {
    let mut s = Session::new();
    // A casing in an inside and an outside half, one against the other: the face they share is the back of one and the front of
    // the other, split alike.
    let half = |from: i32, to: i32| {
        json!({"plane": "xz", "from": from, "to": to, "profile":
            [[-550, 0], [-450, 0], [-450, 2100], [450, 2100], [450, 0], [550, 0], [550, 2200], [-550, 2200]]})
    };
    run(
        &mut s,
        "family",
        json!({"name": "Halves", "category": "door",
               "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
               "types": {"One": {}},
               "forms": [half(100, 130), half(130, 160)]}),
    );
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": ["One"]}));
    let sh = crate::table::shown(&s.model, &schedule_table(&s.model, id));
    let lines = &sh.graphics[0].as_ref().expect("its elevation").lines;
    assert_eq!(lines.len(), 8, "one line a side: {lines:?}");
    assert!(lines.iter().all(|l| (l[0].0 - l[1].0).abs() < 1e-6 || (l[0].1 - l[1].1).abs() < 1e-6), "{lines:?}");
}

#[test]
fn a_doors_opening_is_cut_at_the_floor_its_wall_stands_on() {
    let mut s = Session::new();
    // Its void starts 50 mm under the floor, as one does so that no sliver of wall is left.
    run(
        &mut s,
        "family",
        json!({"name": "Deep", "category": "door",
               "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
               "types": {"One": {}},
               "forms": [{"plane": "xz", "from": -500, "to": 500, "void": true, "cuts": "host",
                          "profile": [[-450, -50], [450, -50], [450, 2100], [-450, 2100]]}]}),
    );
    let (id, _) = graphic_schedule(&mut s, "door", json!({"types": ["One"], "wall_around": 300}));
    let w = wall_of(&s.model, id, 0);
    assert_eq!(w.bounds, [-750.0, 0.0, 750.0, 2400.0]);
    assert!(w.holes.iter().flatten().all(|p| p.1 >= 0.0), "nothing hangs under the floor: {:?}", w.holes);
    assert!((w.holes.iter().map(|h| crate::geom::area(h)).sum::<f64>() - 900.0 * 2100.0).abs() < 1.0);
}
