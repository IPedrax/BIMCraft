//! A sheet's orientation: landscape by default, portrait with the paper's width and height swapped, in the model, in
//! what it draws and in its PDF.
#![allow(clippy::unwrap_used)] // Test fixture creation must succeed.

use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Model, SheetOrientation};
use serde_json::{Value, json};

fn sheet_id(session: &mut Session, params: Value) -> u64 {
    session.execute("sheet", &params).unwrap()["id"].as_u64().unwrap()
}

/// Whether the PDF's one page is `want` points wide and high (`"1368.000 936.000"`), whatever spacing and digits the
/// writer gives its MediaBox.
fn media_box_is(text: &str, want: &str) -> bool {
    let got: Vec<f64> = text
        .split("/MediaBox")
        .nth(1)
        .and_then(|r| r.split(']').next())
        .map(|b| b.trim_start_matches([' ', '[']).split_whitespace().filter_map(|x| x.parse().ok()).collect())
        .unwrap_or_default();
    let want: Vec<f64> = [0.0, 0.0].into_iter().chain(want.split_whitespace().filter_map(|x| x.parse().ok())).collect();
    got.len() == 4 && want.len() == 4 && got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.01)
}

fn pdf(session: &mut Session) -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sheet.pdf");
    session.execute("save", &json!({"path": path})).unwrap();
    String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned()
}

fn without_orientation(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.remove("orientation");
            for x in m.values_mut() {
                without_orientation(x);
            }
        }
        Value::Array(a) => {
            for x in a {
                without_orientation(x);
            }
        }
        _ => {}
    }
}

#[test]
fn landscape_is_the_default_and_portrait_swaps_the_paper() {
    let mut session = Session::new();
    let id = sheet_id(&mut session, json!({"size": "A4"}));
    let sheet = session.model.sheet(id).unwrap();
    assert_eq!(sheet.orientation, SheetOrientation::Landscape);
    assert_eq!(sheet.paper(), Some(P2(297.0, 210.0)));
    // The sheets, that is: a cable tray's bend has an orientation of its own.
    let file: Value = serde_json::from_str(&session.model.to_json().unwrap()).unwrap();
    assert!(!file["elements"].to_string().contains("\"orientation\""), "a landscape sheet writes no field");

    session.execute("modify", &json!({"id": id, "orientation": "portrait"})).unwrap();
    let sheet = session.model.sheet(id).unwrap();
    assert_eq!(sheet.orientation, SheetOrientation::Portrait);
    assert_eq!(sheet.paper(), Some(P2(210.0, 297.0)));
    assert!(session.model.to_json().unwrap().contains("\"orientation\":\"portrait\""));
}

#[test]
fn a_portrait_sheet_exports_a_portrait_page_and_draws_unrotated_content() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new();
    let id = sheet_id(&mut session, json!({"size": "A4", "orientation": "portrait"}));
    // Five pixels a millimetre at DENSITY 5: A4 is 210 x 297 mm, so 1050 x 1485 px.
    let drawing = bimcraft_core::sheet::draw(&session.model, id).unwrap();
    assert_eq!((drawing.view.width, drawing.view.height), (1050, 1485));
    assert!(media_box_is(&pdf(&mut session), "595.276 841.890"));
    let png = |s: &mut Session| {
        let path = dir.path().join("sheet.png");
        s.execute("render", &json!({"view": "A101", "path": path})).unwrap();
        let png = std::fs::read(path).unwrap();
        (u32::from_be_bytes(png[16..20].try_into().unwrap()), u32::from_be_bytes(png[20..24].try_into().unwrap()))
    };
    assert_eq!(png(&mut session), (1050, 1485));

    // A sheet with a title block has its type's paper; with none, its own orientation turns it.
    session.execute("modify", &json!({"id": id, "orientation": "landscape"})).unwrap();
    assert_eq!(session.model.sheet_paper(id), Some(P2(210.0, 297.0)), "the title block type's paper");
    session.execute("title_block", &json!({"sheet": id, "type": "none"})).unwrap();
    let drawing = bimcraft_core::sheet::draw(&session.model, id).unwrap();
    assert_eq!((drawing.view.width, drawing.view.height), (1485, 1050));
    assert!(media_box_is(&pdf(&mut session), "841.890 595.276"));
    assert_eq!(png(&mut session), (1485, 1050));
}

#[test]
fn custom_paper_keeps_its_order_in_landscape_and_swaps_it_in_portrait() {
    let mut session = Session::new();
    let id = sheet_id(&mut session, json!({"size": "500 x 400"}));
    assert_eq!(session.model.sheet(id).unwrap().paper(), Some(P2(500.0, 400.0)));
    assert!(media_box_is(&pdf(&mut session), "1417.323 1133.858"));

    session.execute("modify", &json!({"id": id, "orientation": "portrait"})).unwrap();
    assert_eq!(session.model.sheet(id).unwrap().paper(), Some(P2(400.0, 500.0)));
    assert!(media_box_is(&pdf(&mut session), "1133.858 1417.323"));
}

#[test]
fn orientation_survives_saving_and_reopening_and_an_old_file_is_landscape() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new();
    sheet_id(&mut session, json!({"size": "A3", "orientation": "portrait"}));
    let file = dir.path().join("portrait.bimcraft");
    session.execute("save", &json!({"path": file})).unwrap();
    let mut reopened = Session::new();
    reopened.execute("open", &json!({"path": file})).unwrap();
    let id = reopened.model.sheet_numbered("A101").unwrap();
    assert_eq!(reopened.model.sheet(id).unwrap().orientation, SheetOrientation::Portrait);
    assert_eq!(reopened.model.sheet(id).unwrap().paper(), Some(P2(297.0, 420.0)));

    let mut old: Value = serde_json::from_str(&session.model.to_json().unwrap()).unwrap();
    without_orientation(&mut old);
    let (old, left_out) = Model::read(&old.to_string()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let id = old.sheet_numbered("A101").unwrap();
    assert_eq!(old.sheet(id).unwrap().orientation, SheetOrientation::Landscape);
    assert_eq!(old.sheet(id).unwrap().paper(), Some(P2(420.0, 297.0)));
}

#[test]
fn views_keep_their_paper_coordinates_when_the_orientation_changes() {
    let mut session = Session::new();
    let id = sheet_id(&mut session, json!({"size": "A4"}));
    let view = session.model.levels()[0].0;
    let placed = session.execute("place", &json!({"sheet": id, "view": view, "at": [50.0, 40.0]})).unwrap();
    let vp = placed["id"].as_u64().unwrap();
    let Some(Element::Viewport(before)) = session.model.elements.get(vp) else { panic!("no viewport") };
    let at = before.at;
    session.execute("modify", &json!({"id": id, "orientation": "portrait"})).unwrap();
    let Some(Element::Viewport(after)) = session.model.elements.get(vp) else { panic!("no viewport") };
    assert_eq!(after.at, at, "a view stays at its paper coordinates");
}

#[test]
fn an_unknown_orientation_and_a_rotation_are_refused() {
    let mut session = Session::new();
    let id = sheet_id(&mut session, json!({}));
    let before = session.model.to_json().unwrap();
    let error = session.execute("sheet", &json!({"orientation": "sideways"})).unwrap_err();
    assert!(error.contains("`orientation` is landscape or portrait"), "{error}");
    let error = session.execute("modify", &json!({"id": id, "orientation": "sideways"})).unwrap_err();
    assert!(error.contains("`orientation` is landscape or portrait"), "{error}");
    assert_eq!(session.model.to_json().unwrap(), before);
    let error = session.execute("modify", &json!({"id": id, "rotation": 90})).unwrap_err();
    assert!(error.contains("rotation"), "{error}");
    assert_eq!(session.model.to_json().unwrap(), before);
}
