//! Revit files with no window: which names are Revit's, how a note says what it left out, the report as text, a file read on a thread of
//! its own whatever the reader does, and (with the `rvt` feature) the real reader on the synthetic project of `bimcraft-rvt`.

use std::time::{Duration, Instant};

use super::*;

fn imported() -> Imported {
    Imported { model: Model::new("Fake"), schema: "Revit 2099".into(), skipped: Vec::new(), moved: None }
}

/// The answer of a job, waited for.
fn answer(job: &Job) -> Result<Imported, String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(answer) = job.poll() {
            return answer;
        }
        assert!(Instant::now() < deadline, "the reader never answered");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_revit_file_is_named_by_its_extension_and_only_a_project_is_read() {
    for name in ["house.rvt", "HOUSE.RVT", "chair.rfa", "plan.rte", "chair.rft", "/a/b/c.Rvt"] {
        assert!(is_revit(Path::new(name)), "{name}");
    }
    for name in ["house.bimc", "house.rvtx", "house.ifc", "rvt", "house.rvt.bak", ""] {
        assert!(!is_revit(Path::new(name)), "{name}");
    }
    assert!(is_project(Path::new("house.RVT")));
    for name in ["chair.rfa", "plan.rte", "chair.rft", "house.ifc"] {
        assert!(!is_project(Path::new(name)), "{name}");
    }
    assert_eq!(file_name(Path::new("/a/b/Barn House.rvt")), "Barn House.rvt");
}

#[test]
fn a_note_that_says_left_out_counts_its_elements_and_no_other_note_counts() {
    assert_eq!(count_left_out("2 walls left out, no host (ids 7, 9)"), Some(2));
    assert_eq!(count_left_out("14 columns left out, why"), Some(14));
    // A note about something that came in, narrowed or moved: no count.
    assert_eq!(count_left_out("3 doors: set in a curtain wall (ids 4)"), None);
    assert_eq!(count_left_out("walls left out, why"), None);
    assert_eq!(count_left_out("many walls left out, why"), None);
    assert_eq!(count_left_out(""), None);
}

#[test]
fn what_came_in_is_counted_by_category_the_most_first_and_every_element_once() {
    let mut s = bimcraft_core::engine::Session::new();
    s.script(bimcraft_core::sample::SAMPLE).expect("the sample house");
    let counts = tally(&s.model);
    assert_eq!(counts.iter().map(|(_, n)| n).sum::<usize>(), s.model.elements.len());
    assert!(counts.windows(2).all(|w| w[0].1 > w[1].1 || (w[0].1 == w[1].1 && w[0].0 < w[1].0)), "{counts:?}");
}

#[test]
fn the_report_says_what_came_in_what_was_left_out_and_what_came_in_with_a_caveat() {
    let counts = vec![("wall".to_string(), 3), ("door".to_string(), 1)];
    let notes = vec![
        "2 walls left out, no host (ids 7, 9)".to_string(),
        "1 doors: set in a curtain wall (ids 4)".to_string(),
        "1 roofs left out, a stand-in (ids 5)".to_string(),
    ];
    let text = report_text("Barn House.rvt", "Revit 2024", &counts, &notes);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "Barn House.rvt \u{b7} Revit 2024");
    assert_eq!(&lines[2..5], ["Came in: 4", "3 Walls", "1 Door"]);
    assert!(lines.contains(&"Left out: 3"), "the counts of the notes that say left out are added: {lines:?}");
    assert!(
        lines.contains(&"\u{2022} 2 walls left out, no host (ids 7, 9)")
            && lines.contains(&"\u{2022} 1 roofs left out, a stand-in (ids 5)")
    );
    let noted = lines.iter().position(|l| *l == "Noted").expect("a Noted part");
    assert_eq!(lines[noted + 1], "\u{2022} 1 doors: set in a curtain wall (ids 4)");
    assert!(text.ends_with('\n'));
    // Nothing left out and nothing to note says so, and has no Noted part.
    let clean = report_text("a.rvt", "Revit 2024", &counts, &[]);
    assert!(clean.contains("Left out: 0\nNothing was left out.\n") && !clean.contains("Noted"), "{clean}");
}

#[test]
fn a_file_is_read_on_a_thread_of_its_own_and_what_the_reader_says_comes_back() {
    let ok: Importer = Arc::new(|_: &Path| Ok(imported()));
    let job = Job::start(ok, Path::new("/a/House.rvt")).expect("a thread");
    assert_eq!(job.file, "House.rvt");
    assert_eq!(answer(&job).map(|i| i.schema), Ok("Revit 2099".to_string()));
    let no: Importer = Arc::new(|_: &Path| Err("not a Revit file".to_string()));
    let job = Job::start(no, Path::new("x.rvt")).expect("a thread");
    assert_eq!(answer(&job).map(|i| i.schema), Err("not a Revit file".to_string()));
}

#[test]
fn a_reader_that_panics_gives_a_message_and_no_one_else_notices() {
    let text: Importer = Arc::new(|_: &Path| -> Result<Imported, String> { panic!("record 7 is cut short") });
    let why = answer(&Job::start(text, Path::new("x.rvt")).expect("a thread")).map(|_| ()).expect_err("a refusal");
    assert!(why.contains("stopped on this file") && why.contains("record 7 is cut short"), "{why}");
    let string: Importer = Arc::new(|_: &Path| -> Result<Imported, String> { std::panic::panic_any(String::from("a String payload")) });
    let why = answer(&Job::start(string, Path::new("x.rvt")).expect("a thread")).map(|_| ()).expect_err("a refusal");
    assert!(why.contains("a String payload"), "{why}");
    let other: Importer = Arc::new(|_: &Path| -> Result<Imported, String> { std::panic::panic_any(7_u8) });
    let why = answer(&Job::start(other, Path::new("x.rvt")).expect("a thread")).map(|_| ()).expect_err("a refusal");
    assert_eq!(why, "the Revit reader stopped on this file");
}

#[cfg(feature = "rvt")]
mod real {
    use super::*;
    use bimcraft_rvt::project_fixture::{Lev, Project};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rune-revit-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    #[test]
    fn the_reader_the_window_is_given_reads_a_revit_project_and_names_it_for_its_file() {
        let dir = folder("reader");
        let file = dir.join("Barn House.rvt");
        std::fs::write(&file, Project::new(2024).file()).expect("a file");
        let read = reader().expect("a build with the feature has a reader");
        let imported = read(&file).expect("a project");
        assert_eq!((imported.model.name.as_str(), imported.schema.as_str()), ("Barn House", "Revit 2024"));
        // A file that is not Revit's is refused, in words, not a panic.
        std::fs::write(&file, b"not a Revit file").expect("a file");
        assert!(read(&file).is_err());
        assert!(read(&dir.join("missing.rvt")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_the_reader_leaves_out_is_what_the_window_counts_as_left_out() {
        let mut p = Project::new(2024);
        // One level the reader keeps, one inside a family and one with no name: two left out.
        p.levels = vec![
            Lev::new(10, "Level 1", 0.0),
            Lev { owner: Some(4321), ..Lev::new(11, "Inside", 5.0) },
            Lev { named: false, ..Lev::new(12, "x", 9.0) },
        ];
        let imported = bimcraft_rvt::import(&p.file(), "house").expect("a project");
        let left: usize = imported.skipped.iter().filter_map(|n| count_left_out(n)).sum();
        assert_eq!(left, 2, "{:?}", imported.skipped);
    }
}

#[cfg(not(feature = "rvt"))]
#[test]
fn a_build_without_the_feature_has_no_reader() {
    assert!(reader().is_none());
}
