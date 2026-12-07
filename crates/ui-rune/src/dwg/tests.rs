//! What a window's session is given for DWG, and that an ordinary start is no child. The child itself, the program started as
//! `bimcraft-dwg` starts it, is read through the real binary in `tests/dwg_child.rs`.

use super::*;

#[test]
fn a_session_the_window_starts_has_the_dwg_reader_and_writer_when_the_build_has_the_feature() {
    let (session, why) = crate::project::load(&crate::project::Source::Sample);
    assert!(why.is_none(), "{why:?}");
    let writer = session.exports.find("dwg").map(|f| f.status());
    if cfg!(feature = "dwg") {
        assert!(session.dwg.is_some(), "the reader is the program itself, started as the child that reads one");
        // The core lists DWG as planned until a program registers a writer for it.
        assert_eq!(writer, Ok(bimcraft_core::export::Status::Experimental));
    } else {
        assert!(session.dwg.is_none());
        assert_eq!(writer, Ok(bimcraft_core::export::Status::Planned), "no writer: DWG stays planned");
    }
}

#[test]
fn attach_gives_a_bare_session_the_same() {
    let mut session = Session::new();
    assert!(session.dwg.is_none());
    attach(&mut session);
    assert_eq!(session.dwg.is_some(), cfg!(feature = "dwg"));
}

#[test]
fn a_program_started_with_no_child_arguments_goes_on_as_itself() {
    // The test program's own arguments are never `--dwg-to-dxf FILE` or `--dxf-to-dwg`.
    assert!(child().is_none());
}

#[cfg(not(feature = "dwg"))]
#[test]
fn a_build_without_the_feature_says_to_save_a_dwg_as_dxf_and_changes_nothing() {
    let mut session = Session::new();
    attach(&mut session);
    let before = session.model.elements.len();
    let dir = std::env::temp_dir().join(format!("rune-dwg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let file = dir.join("plan.dwg");
    std::fs::write(&file, b"AC1018 not a drawing").expect("a file");
    let refusal = session.execute("import_cad", &serde_json::json!({"path": file})).expect_err("no reader, no import");
    assert!(refusal.contains("DXF"), "{refusal}");
    assert_eq!(session.model.elements.len(), before);
    let _ = std::fs::remove_dir_all(&dir);
}
