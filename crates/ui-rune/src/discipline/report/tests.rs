//! A plugin's report, with no window: what its answer says it is, how Markdown is laid out as rows, and what Copy takes.

use serde_json::json;

use super::*;
use crate::app::App;

/// Every cell of the report's rows as its words, one row a line.
fn lines(r: &Report) -> Vec<String> {
    let cell = |c: &Cell| if let Cell::Text { text, .. } = c { text.clone() } else { String::new() };
    r.sections().into_iter().flat_map(|s| s.rows).map(|row| row.iter().map(cell).collect::<Vec<_>>().join(" | ")).collect()
}

#[test]
fn a_report_is_a_string_or_an_object_with_its_text_and_a_format_this_version_knows() {
    assert_eq!(parts(&json!("plain")), Ok(("plain".to_string(), Format::Text)));
    assert_eq!(parts(&json!({"text": "# H", "format": "markdown"})), Ok(("# H".to_string(), Format::Markdown)));
    assert_eq!(parts(&json!({"text": "x"})), Ok(("x".to_string(), Format::Text)), "no format is text");
    assert!(parts(&json!({"text": "x", "format": "html"})).err().unwrap_or_default().contains("html"));
    assert!(parts(&json!({"format": "markdown"})).err().unwrap_or_default().contains("report.text"));
    assert!(parts(&json!({"text": "x", "format": 3})).err().unwrap_or_default().contains("must be a string"));
    assert!(parts(&json!(7)).is_err());
}

#[test]
fn markdown_is_laid_out_as_rows_a_heading_strong_a_list_item_a_row_and_a_table_side_by_side() {
    let text = "# Report\n\nIntro **bold** and [a link](https://example.com) and [no](javascript:x).\n\n- one\n- two\n\n> quoted\n\n| Category | Count |\n|---|---:|\n| Walls | 12 |\n\n```\ncode line\n```\n";
    let r = Report::new("Walls".to_string(), text, Format::Markdown);
    assert!(r.notes().is_empty());
    let all = lines(&r);
    assert_eq!(all[0], "Report");
    assert!(all[1].starts_with("Intro bold and a link (https://example.com) and no."), "{}", all[1]);
    assert!(all.contains(&"\u{2022} one".to_string()) && all.contains(&"\u{2022} two".to_string()), "{all:?}");
    assert!(
        all.contains(&"> quoted".to_string()) && all.contains(&"Category | Count".to_string()) && all.contains(&"Walls | 12".to_string()),
        "{all:?}"
    );
    assert!(all.iter().any(|l| l.trim() == "code line"), "{all:?}");
    let head = &r.sections()[0].rows[0][0];
    assert!(matches!(head, Cell::Text { strong: true, .. }), "a heading is strong");
}

#[test]
fn text_is_a_line_a_row_and_an_unclosed_fence_falls_back_to_the_source_with_a_warning() {
    let r = Report::new("T".to_string(), "one\ntwo", Format::Text);
    assert_eq!(lines(&r), ["one", "two"]);
    let r = Report::new("T".to_string(), "```\nnever closed", Format::Markdown);
    assert!(r.notes().iter().any(|w| w.contains("couldn't be read")), "{:?}", r.notes());
    assert_eq!(lines(&r), ["```", "never closed"], "the source as text");
    let long = "x".repeat(MAX_REPORT_TEXT + 10);
    let r = Report::new("T".to_string(), &long, Format::Text);
    assert!(r.notes().iter().any(|w| w.contains("256 KiB")) && r.source().len() == MAX_REPORT_TEXT, "cut to the limit");
    let many = "line\n".repeat(MOST_ROWS + 20);
    let r = Report::new("T".to_string(), &many, Format::Text);
    assert!(lines(&r).last().is_some_and(|l| l.contains("20 more lines")), "the rest is what Copy takes");
}

#[test]
fn copy_puts_the_source_on_the_clipboard_and_says_it_was_pressed_and_close_closes() {
    let mut app = App::sample();
    let mut r = Report::new("T".to_string(), "# H\n\nbody", Format::Markdown);
    let foot = r.foot();
    assert_eq!(foot.iter().map(|f| f.action).collect::<Vec<_>>(), ["save", "copy", "close"], "Save, Copy, Close left to right");
    assert_eq!(foot[0].label, "Save");
    assert_eq!(foot[1].label, "Copy");
    assert_eq!(r.press("copy", 0, &mut app), Outcome::Keep);
    assert_eq!(app.clip_out.as_deref(), Some("# H\n\nbody"), "what the plugin wrote, not what is drawn");
    assert_eq!(r.foot()[1].label, "Copied");
    assert_eq!(r.press("close", 0, &mut app), Outcome::Close);
    app.open_report("Found".to_string(), "text", Format::Text);
    assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.title() == "Found"));
}

fn report_path(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-rune-report-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_save_button_offers_the_title_as_a_name_and_writes_the_exact_source() {
    let mut app = App::sample();
    let dir = report_path("save");
    let mut r = Report::new("01. Project report".to_string(), "# Report\n\nline", Format::Markdown);
    let foot = r.foot();
    assert_eq!(foot[0].file.as_deref(), Some("01. Project report.md"));
    assert_eq!(foot[0].filters.len(), 1);
    assert_eq!(foot[0].filters[0], ("Markdown", &["md"][..]));
    let chosen = dir.join("report");
    assert_eq!(r.saved("save", chosen, &mut app), Outcome::Keep);
    let saved = dir.join("report.md");
    assert_eq!(std::fs::read(&saved).unwrap(), b"# Report\n\nline", "the exact source, no BOM or added newline");
    let said = app.message.clone().unwrap_or_default();
    assert!(said.starts_with("Written to ") && said.contains("report.md"), "{said}");
    assert!(r.error().is_none(), "success clears the error");

    let mut text = Report::new("A/B: *?".to_string(), "one\ntwo", Format::Text);
    assert_eq!(text.foot()[0].file.as_deref(), Some("A-B- --.txt"), "text gets .txt");
    assert_eq!(text.foot()[0].filters.len(), 1);
    assert_eq!(text.foot()[0].filters[0], ("Text", &["txt"][..]));
    let exact = dir.join("exact");
    assert_eq!(text.saved("save", exact, &mut app), Outcome::Keep);
    assert_eq!(std::fs::read(dir.join("exact.txt")).unwrap(), b"one\ntwo");
    let mut empty = Report::new(String::new(), "", Format::Markdown);
    assert_eq!(empty.foot()[0].file.as_deref(), Some("report.md"));
    assert_eq!(empty.saved("save", dir.join("empty.md"), &mut app), Outcome::Keep);
    assert_eq!(std::fs::read(dir.join("empty.md")).unwrap(), b"");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_failed_save_is_kept_in_the_report_until_the_next_attempt_or_a_success() {
    let mut app = App::sample();
    let dir = report_path("fail");
    let mut r = Report::new("R".to_string(), "body", Format::Markdown);
    let missing = dir.join("missing").join("report.md");
    assert_eq!(r.saved("save", missing, &mut app), Outcome::Keep, "Close and the report stays open");
    let why = r.error().unwrap_or_default().to_string();
    assert!(why.starts_with("Couldn't save the report: "), "{why}");
    assert!(app.message.is_none(), "no status message for an error shown in the dialog");
    assert_eq!(r.press("save", 0, &mut app), Outcome::Keep);
    assert!(r.error().is_none(), "a new save attempt clears the error");
    assert_eq!(r.saved("save", dir.join("ok"), &mut app), Outcome::Keep);
    assert!(r.error().is_none());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_wide_table_or_code_line_widens_the_report_body_and_a_narrow_one_keeps_its_width() {
    let wide = format!("| A | B |\n|---|---|\n| {} | {} |\n\n```\n{}\n```\n", "x".repeat(120), "y".repeat(120), "z".repeat(200));
    let r = Report::new("W".to_string(), &wide, Format::Markdown);
    let widths: Vec<f32> = r
        .sections()
        .into_iter()
        .flat_map(|s| s.rows)
        .flat_map(|row| row.into_iter())
        .filter_map(|c| if let Cell::Text { width, .. } = c { Some(width) } else { None })
        .collect();
    assert!(widths.iter().any(|w| *w > WIDTH), "a wide row gets a width wider than the dialog: {widths:?}");
    let narrow = Report::new("N".to_string(), "# H\n\nsome words\n\n| A | B |\n|---|---|\n| one | two |\n", Format::Markdown);
    let narrow: Vec<f32> = narrow
        .sections()
        .into_iter()
        .flat_map(|s| s.rows)
        .flat_map(|row| row.into_iter())
        .filter_map(|c| if let Cell::Text { width, .. } = c { Some(width) } else { None })
        .collect();
    assert!(narrow.iter().all(|w| *w <= WIDTH), "a narrow report keeps the dialog width: {narrow:?}");
}
