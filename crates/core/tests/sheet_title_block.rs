//! A sheet drawn with no title block (`title_block: "none"`, or `false`) and with a title block family placed on it: inspect
//! the actual PDF streams. An empty sheet with none paints nothing; placed content survives taking it off and putting it back.
use std::io::Read as _;

use bimcraft_core::engine::Session;
use flate2::read::ZlibDecoder;
use serde_json::{Value, json};

fn printed(session: &mut Session) -> Result<(Vec<u8>, String), String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("sheet.pdf");
    session.execute("save", &json!({"path": path}))?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let start = bytes.windows(7).position(|b| b == b"stream\n").ok_or("PDF has no stream")?;
    let header = String::from_utf8_lossy(&bytes[..start]);
    let length: usize = header
        .rsplit("/Length ")
        .next()
        .map(|s| s.chars().take_while(char::is_ascii_digit).collect::<String>())
        .filter(|d| !d.is_empty())
        .ok_or("PDF stream has no length")?
        .parse::<usize>()
        .map_err(|e| e.to_string())?;
    let compressed = bytes.get(start + 7..start + 7 + length).ok_or("PDF stream is truncated")?;
    let mut contents = String::new();
    ZlibDecoder::new(compressed).read_to_string(&mut contents).map_err(|e| e.to_string())?;
    Ok((bytes, contents))
}

/// The stream's operators and operands one space apart, whatever lines the writer breaks them into.
fn ops(stream: &str) -> String {
    format!(" {} ", stream.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Whether the stream paints anything: a stroke, a fill, text, an image or a shading.
fn paints(stream: &str) -> bool {
    stream.split_whitespace().any(|t| matches!(t, "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "Tj" | "TJ" | "Do" | "sh"))
}

/// A sheet S101 given `title_block` (left out when none), and with `decorated` a view, a note and a detail line on it.
fn fixture(title_block: Option<Value>, decorated: bool) -> Result<(Session, u64), String> {
    let mut session = Session::new();
    let mut params = json!({"number": "S101", "name": "Example sheet"});
    if let Some(choice) = title_block {
        params["title_block"] = choice;
    }
    let id = session.execute("sheet", &params)?["id"].as_u64().ok_or("sheet has no id")?;
    if decorated {
        session.execute("wall", &json!({"points": [[0,0],[4000,0]]}))?;
        session.execute("place", &json!({"sheet": "S101", "view": "Level 1", "at": [150,160], "scale": 100}))?;
        session.execute("text", &json!({"view": "S101", "text": "Example note", "at": [20,40]}))?;
        session.execute("detail_line", &json!({"view": "S101", "start": [20,20], "end": [80,20]}))?;
    }
    Ok((session, id))
}

/// What the one sheet's `title_block` is, as `elements` lists it.
fn listed(session: &mut Session) -> Result<Value, String> {
    Ok(session.execute("elements", &json!({"category": "sheet"}))?["elements"][0]["title_block"].clone())
}

/// Sheet `id` given title block `which` (`Family: Type`, or `none`).
fn put(session: &mut Session, id: u64, which: &str) -> Result<Value, String> {
    session.execute("title_block", &json!({"sheet": id, "type": which}))
}

#[test]
fn no_title_block_means_no_pdf_painting_and_the_default_title_block_is_what_a_sheet_gets() {
    let (mut off, _) = fixture(Some(json!("none")), false).unwrap();
    let (none_pdf, empty) = printed(&mut off).unwrap();
    // The page's own setup (its clip), and no paths painted, fills, text or images at all.
    assert!(!paints(&empty), "unexpected content: {empty}");
    // `false` is `none`, in any case.
    for same in [json!(false), json!("None"), json!(" NONE ")] {
        assert_eq!(printed(&mut fixture(Some(same.clone()), false).unwrap().0).unwrap().0, none_pdf, "{same}");
    }
    // Under NBR, a sheet with none has no folding marks either; with the Default Title Block it prints.
    let mut nbr = Session::new();
    nbr.execute("standard", &json!({"set": "nbr", "adapt_all": true})).unwrap();
    nbr.execute("sheet", &json!({"number": "S101", "title_block": "none"})).unwrap();
    assert!(!paints(&printed(&mut nbr).unwrap().1), "no folding marks either");
    let id = nbr.model.sheets()[0];
    nbr.execute("title_block", &json!({"sheet": id, "type": ""})).unwrap();
    assert!(paints(&printed(&mut nbr).unwrap().1));
    for decorated in [false, true] {
        let (mut default, _) = fixture(None, decorated).unwrap();
        let (default_pdf, default_stream) = printed(&mut default).unwrap();
        // The project's first title block family, by `""` or `true`, is what a sheet has unless it says.
        for on in [json!(""), json!(true)] {
            assert_eq!(printed(&mut fixture(Some(on), decorated).unwrap().0).unwrap().0, default_pdf, "leaving it out keeps its look");
        }
        assert!(ops(&default_stream).contains(" S "), "the Default Title Block prints its lines");
    }
}

#[test]
fn no_title_block_keeps_viewports_and_sheet_annotations_and_round_trips() {
    let (mut session, id) = fixture(None, true).unwrap();
    let (on_pdf, on) = printed(&mut session).unwrap();
    let on_type = listed(&mut session).unwrap();
    let on_type = on_type.as_str().unwrap().to_string();
    put(&mut session, id, "none").unwrap();
    let views: Vec<u64> = session.model.on_sheet(id);
    let (off_pdf, off) = printed(&mut session).unwrap();
    let (_, empty) = printed(&mut fixture(Some(json!("none")), false).unwrap().0).unwrap();
    // What follows the page's own setup, an empty sheet's stream short of its closing Q: the view, the note and the line.
    let setup = empty.trim_end().strip_suffix('Q').unwrap_or(&empty);
    let retained = off.strip_prefix(setup).unwrap();
    assert!(paints(retained) && ops(retained).contains(" S "), "the note, line and view must print");
    assert!(on.len() > retained.len(), "the title block prints over what stays");
    assert_ne!(off_pdf, on_pdf);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sheet.bimcraft");
    session.execute("save", &json!({"path": file})).unwrap();
    let mut reopened = Session::new();
    let opened = reopened.execute("open", &json!({"path": file})).unwrap();
    assert!(opened.get("left_out").is_none(), "{opened}");
    assert_eq!(reopened.model.on_sheet(id), views);
    assert_eq!(printed(&mut reopened).unwrap().0, off_pdf);
    // Put back, it prints what it did, drawn after what was placed meanwhile.
    put(&mut reopened, id, &on_type).unwrap();
    let again = printed(&mut reopened).unwrap().1;
    let mut again: Vec<&str> = again.split("\nQ\n").collect();
    let mut before: Vec<&str> = on.split("\nQ\n").collect();
    again.sort_unstable();
    before.sort_unstable();
    assert_eq!(again, before);
    put(&mut reopened, id, "none").unwrap();
    assert_eq!(printed(&mut reopened).unwrap().0, off_pdf);
}

#[test]
fn bad_title_block_options_roll_back() {
    let (mut session, sheet) = fixture(None, true).unwrap();
    for bad in [json!("Nothing"), json!(0), json!([]), json!({})] {
        let model = session.model.to_json().unwrap();
        assert!(session.execute("sheet", &json!({"title_block": bad})).is_err(), "{bad}");
        assert!(session.execute("title_block", &json!({"sheet": sheet, "type": bad})).is_err(), "{bad}");
        assert_eq!(session.model.to_json().unwrap(), model);
    }
    // A sheet's title block isn't a field of it to `modify`.
    let e = session.execute("modify", &json!({"id": sheet, "title_block": "none"})).unwrap_err();
    assert!(e.contains("title_block {sheet, type}"), "{e}");
}

#[test]
fn a_sheets_title_block_is_reported() {
    for (option, none) in [
        (None, false),
        (Some(json!(true)), false),
        (Some(json!("")), false),
        (Some(json!(false)), true),
        (Some(json!("none")), true),
        (Some(json!("NONE")), true),
    ] {
        let (mut session, _) = fixture(option.clone(), false).unwrap();
        let said = listed(&mut session).unwrap();
        if none {
            assert_eq!(said, Value::Null, "{option:?}");
        } else {
            assert!(said.as_str().is_some_and(|t| t.ends_with(": A3")), "{option:?}: {said}");
        }
    }
}

#[test]
fn a_sheets_title_block_creation_and_edits_undo_and_redo_in_the_printed_output() {
    let (mut session, id) = fixture(Some(json!("none")), false).unwrap();
    let off = printed(&mut session).unwrap().0;
    session.execute("undo", &json!({})).unwrap();
    assert!(session.model.sheet(id).is_none());
    session.execute("redo", &json!({})).unwrap();
    assert!(session.model.title_block_on(id).is_none());
    assert_eq!(printed(&mut session).unwrap().0, off);
    session.execute("title_block", &json!({"sheet": id, "type": ""})).unwrap();
    let on = printed(&mut session).unwrap().0;
    assert_ne!(on, off);
    session.execute("undo", &json!({})).unwrap();
    assert_eq!(printed(&mut session).unwrap().0, off);
    session.execute("redo", &json!({})).unwrap();
    assert_eq!(printed(&mut session).unwrap().0, on);
    session.execute("undo", &json!({})).unwrap();
    assert_eq!(printed(&mut session).unwrap().0, off);
}

#[test]
fn a_title_block_family_on_a_sheet_isnt_purged_and_one_on_none_is() {
    let mut session = Session::new();
    let a = session.execute("sheet", &json!({"number": "A1"})).unwrap()["id"].as_u64().unwrap();
    let family = listed(&mut session).unwrap().as_str().unwrap().split(':').next().unwrap().trim().to_string();
    let dry = session.execute("purge", &json!({"kinds": ["family"], "dry_run": true})).unwrap();
    assert!(!dry.to_string().contains(&family), "{dry}");
    put(&mut session, a, "none").unwrap();
    session.execute("purge", &json!({"kinds": ["family"]})).unwrap();
    assert!(!session.model.families.contains_key(&family));
}
