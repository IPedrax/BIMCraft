//! A sheet's paper is its title block type's Sheet Width by Sheet Height, as Revit's: named, custom and portrait papers print
//! exact PDF pages and survive reopening, and a sheet with no title block is on the standard's default paper.
use bimcraft_core::engine::Session;
use serde_json::{Value, json};

fn save_pdf(session: &mut Session, path: &std::path::Path) -> Result<Vec<u8>, String> {
    session.execute("save", &json!({"path": path}))?;
    std::fs::read(path).map_err(|e| e.to_string())
}

/// Whether the PDF's one page is `want` points wide and high (`"1368.000 936.000"`), whatever spacing and digits the writer
/// gives its MediaBox.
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

/// The tests' title block family with one more type, `name`, of paper `w` by `h` mm.
fn title_block_of(session: &mut Session, name: &str, w: f64, h: f64) -> Result<(), String> {
    let mut f: Value = serde_json::from_str(include_str!("fixtures/title_block.json")).map_err(|e| e.to_string())?;
    f["types"][name] = json!({"Sheet Width": w, "Sheet Height": h});
    session.execute("family", &f).map(|_| ())
}

#[test]
fn a_title_block_types_paper_prints_exact_media_boxes_and_survives_reopening() {
    // Points (1/72 inch), independently tabulated from the paper dimensions; PDF writes three decimals.
    let cases: &[(f64, f64, &str)] = &[
        (841.0, 594.0, "2383.937 1683.780"),
        (420.0, 297.0, "1190.551 841.890"),
        (210.0, 297.0, "595.276 841.890"),
        (914.4, 609.6, "2592.000 1728.000"),
        (482.6, 330.2, "1368.000 936.000"),
        (1219.2, 100.0, "3456.000 283.465"),
    ];
    let dir = tempfile::tempdir().unwrap();
    for (w, h, media_box) in cases {
        let mut session = Session::new();
        title_block_of(&mut session, "Paper", *w, *h).unwrap();
        session.execute("sheet", &json!({"title_block": "Test Title Block: Paper"})).unwrap();
        let bytes = save_pdf(&mut session, &dir.path().join("paper.pdf")).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(text.matches("/MediaBox").count(), 1, "{w} x {h}");
        assert!(media_box_is(&text, media_box), "{w} x {h}: expected {media_box}");
        let file = dir.path().join("paper.bimc");
        session.execute("save", &json!({"path": file})).unwrap();
        let mut reopened = Session::new();
        reopened.execute("open", &json!({"path": file})).unwrap();
        let id = reopened.model.sheet_numbered("A101").unwrap();
        assert_eq!(reopened.model.sheet_paper(id), Some(bimcraft_core::geom::P2(*w, *h)));
        assert_eq!(save_pdf(&mut reopened, &dir.path().join("reopened.pdf")).unwrap(), bytes, "{w} x {h}");
    }
}

#[test]
fn a_paper_outside_what_a_sheet_takes_is_refused_in_the_title_block() {
    let mut session = Session::new();
    let mut f: Value = serde_json::from_str(include_str!("fixtures/title_block.json")).unwrap();
    for (w, h) in [(99.9, 200.0), (200.0, 1219.3), (0.0, 200.0), (-420.0, 297.0)] {
        f["types"]["Paper"] = json!({"Sheet Width": w, "Sheet Height": h});
        assert!(session.execute("family", &f).is_err(), "{w} x {h}");
    }
    assert!(!session.model.families.contains_key("Test Title Block"), "nothing changed");
}

#[test]
fn a_sheet_with_no_title_block_is_on_the_standards_paper_landscape() {
    let mut session = Session::new();
    let id = session.execute("sheet", &json!({})).unwrap()["id"].as_u64().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let bytes = save_pdf(&mut session, &dir.path().join("none.pdf")).unwrap();
    assert!(media_box_is(&String::from_utf8_lossy(&bytes), "1190.551 841.890"));
    assert_eq!(session.model.sheet_paper(id), Some(bimcraft_core::geom::P2(420.0, 297.0)));
}
