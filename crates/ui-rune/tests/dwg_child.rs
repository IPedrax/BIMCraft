//! The DWG child, through the real program. `bimcraft-dwg` reads a drawing in a child of the program itself (`current_exe`, started as
//! `PROGRAM --dwg-to-dxf FILE`) because its decoder can't be interrupted, so the program must answer that before it makes any window:
//! `main`'s first line (`bimcraft_ui_rune::dwg::child`). A program that opened a window instead would never answer, and the read would
//! end at its time limit. Only a test of the built program proves the line is there, and first.

#![cfg(feature = "dwg")]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bimcraft_core::engine::Session;
use bimcraft_core::export::formats::Dxf;
use bimcraft_core::export::{Ctx, Format, Options, Takes, prepare};
use serde_json::json;

/// The program cargo built for this test, whatever it is called (the packaging renames it to `bimcraft`).
const EXE: Option<&str> = match option_env!("CARGO_BIN_EXE_bimcraft") {
    Some(path) => Some(path),
    None => option_env!("CARGO_BIN_EXE_bimcraft-rune"),
};

/// More than a read of a small drawing takes: a program that opens a window instead is stopped at this, and the test fails.
const TIME: Duration = Duration::from_secs(120);

fn scratch(name: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("rune-dwg-child-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// The core's DXF of the plan of a box of walls with a door, as an export writes it, which DWG's writer takes.
fn plan_dxf() -> Result<Vec<u8>, String> {
    let mut s = Session::new();
    s.script(
        r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
           door {"at": [2000, 0]}"#,
    )?;
    let m = bimcraft_core::link::seen(&s.model);
    let p = prepare(&s.model, &m, m.view_named("Level 1"), Takes::Drawing)?;
    let mut written = Dxf.write(&[p], &Options::default(), &Ctx::quiet())?;
    if written.is_empty() {
        return Err("the export wrote nothing".to_string());
    }
    Ok(written.remove(0).bytes)
}

/// A DWG made of that plan, in a file.
fn plan_dwg(dir: &Path) -> Result<PathBuf, String> {
    let dwg = bimcraft_dwg::to_dwg(&plan_dxf()?, bimcraft_dwg::Limits::DEFAULT)?;
    let file = dir.join("plan.dwg");
    std::fs::write(&file, dwg).map_err(|e| e.to_string())?;
    Ok(file)
}

/// A session handed the reader `bimcraft-dwg` hands a window's, with the program under test as the child.
fn session_with_child(exe: &Path) -> Session {
    let exe = exe.to_path_buf();
    let mut session = Session::new();
    session.dwg = Some(Arc::new(move |path: &Path| bimcraft_dwg::in_child(&exe, path, TIME).map(|read| (read.dxf, read.notes))));
    session
}

#[test]
fn the_program_started_as_the_dwg_child_reads_a_drawing_as_dxf_and_opens_no_window() -> Result<(), String> {
    let exe = Path::new(EXE.ok_or("cargo gave the test no path to the program")?);
    let dir = scratch("read")?;
    let file = plan_dwg(&dir)?;
    let read = bimcraft_dwg::in_child(exe, &file, TIME)?;
    let drawing = bimcraft_core::dxf::read(&read.dxf)?;
    for layer in ["wall", "door"] {
        assert!(drawing.entities.iter().any(|e| e.layer == layer), "the plan's {layer} layer came through the child: {:?}", read.notes);
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn a_drawing_the_child_reads_is_imported_by_the_window_and_a_hostile_file_is_refused_with_the_model_unchanged() -> Result<(), String> {
    let exe = Path::new(EXE.ok_or("cargo gave the test no path to the program")?);
    let dir = scratch("import")?;
    let file = plan_dwg(&dir)?;
    let mut session = session_with_child(exe);
    let empty = session.model.elements.len();
    let reply = session.execute("import_cad", &json!({"path": file}))?;
    assert!(reply["entities"].as_u64().is_some_and(|n| n > 0), "{reply}");
    let imported = session.model.elements.len();
    assert!(imported > empty, "the drawing is an element of the project now");
    // A file that is not a drawing, and one cut short: refused in words, and the project is as it was.
    let junk = dir.join("junk.dwg");
    std::fs::write(&junk, b"AC1018 this is not a drawing").map_err(|e| e.to_string())?;
    let refusal = session.execute("import_cad", &json!({"path": junk})).err().ok_or("a junk file was imported")?;
    assert!(refusal.contains("junk.dwg") && refusal.contains("DWG"), "the refusal names the file and is the DWG bridge's: {refusal}");
    assert_eq!(session.model.elements.len(), imported, "a refused file changed nothing");
    let whole = std::fs::read(&file).map_err(|e| e.to_string())?;
    let cut = dir.join("cut.dwg");
    std::fs::write(&cut, &whole[..whole.len() / 3]).map_err(|e| e.to_string())?;
    let _ = session.execute("import_cad", &json!({"path": cut}));
    assert!(session.execute("import_cad", &json!({"path": dir.join("missing.dwg")})).is_err());
    // A cut file may or may not read, but what the project held stays.
    assert!(session.model.elements.len() >= imported, "{} of {imported}", session.model.elements.len());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn a_hostile_file_alone_is_refused_by_the_child_with_a_message() -> Result<(), String> {
    let exe = Path::new(EXE.ok_or("cargo gave the test no path to the program")?);
    let dir = scratch("junk")?;
    let junk = dir.join("junk.dwg");
    std::fs::write(&junk, vec![0xff_u8; 4096]).map_err(|e| e.to_string())?;
    let refusal = bimcraft_dwg::in_child(exe, &junk, TIME).err().ok_or("junk was read as a drawing")?;
    // Only the child's own check says this (a program that never answered as the child gives a timeout or an exit status instead).
    assert!(refusal.contains("isn't a DWG file"), "{refusal}");
    assert!(bimcraft_dwg::in_child(exe, &dir.join("missing.dwg"), TIME).is_err());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
