//! Folder paths in the status box are links: hovering shows a pointing hand, clicking opens the folder, dragging still
//! selects the text, and Copy and Ctrl+C keep copying plain text.

use super::*;

/// A byte index of the UTF-8 character nearest to `byte` that is not after it.
fn char_byte_at(text: &str, byte: usize) -> usize {
    let mut b = byte.min(text.len().saturating_sub(1));
    while b > 0 && !text.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// The status box's own Copy button: the Copy inside the view's bottom-right corner.
fn status_copy_button(h: &Harness<BimApp>) -> egui::Rect {
    let view = h.state().view_rect;
    h.get_all_by_label("Copy")
        .map(|n| n.rect())
        .filter(|r| view.contains(r.center()) && r.center().y > view.center().y && r.center().x > view.center().x)
        .max_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the status box has its own Copy button")
}

fn status_with_text(text: String, folders: Vec<std::path::PathBuf>, error: bool) -> crate::Status {
    crate::Status { text, error, folders }
}

#[test]
fn the_test_folder_opener_records_folders_and_refuses_non_folders() {
    crate::platform::clear_opened_folders();
    let dir = tempfile::tempdir().unwrap();
    crate::platform::open_folder(dir.path()).unwrap();
    assert_eq!(crate::platform::opened_folders(), vec![dir.path().to_path_buf()]);
    let missing = dir.path().join("missing");
    let before = crate::platform::opened_folders();
    assert_eq!(crate::platform::open_folder(&missing), Err(format!("{} is not a folder", missing.display())));
    assert_eq!(crate::platform::opened_folders(), before);
    crate::platform::clear_opened_folders();
    assert!(crate::platform::opened_folders().is_empty());
}

#[test]
fn clicking_a_folder_path_opens_it_and_leaves_the_popup_status_and_selection() {
    let mut h = app(BOX);
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_path_buf();
    click(&mut h, P2(4000.0, 0.0));
    let selected = h.state().selection.clone();
    let tool = h.state().tool.clone();
    let text = format!("Exported Sample House.pdf to {}.", folder.display());
    h.state_mut().status = status_with_text(text.clone(), vec![folder.clone()], false);
    h.run();
    crate::platform::clear_opened_folders();
    click_status_text(&mut h, &folder.display().to_string());
    assert_eq!(crate::platform::opened_folders(), vec![folder.clone()]);
    assert_eq!(h.state().status.text, text, "the note stays as it was");
    assert!(!h.state().status.error);
    assert_eq!(h.state().status.folders, vec![folder.clone()]);
    assert_eq!(h.state().selection, selected, "the model's selection is untouched");
    assert_eq!(h.state().tool, tool);
    assert!(h.query_by_label(&text).is_some(), "the popup stays up");
    // A click on the word before the path and on the full stop after it opens nothing.
    crate::platform::clear_opened_folders();
    click_status_byte(&mut h, 0);
    assert!(crate::platform::opened_folders().is_empty());
    click_status_byte(&mut h, text.len() - 1);
    assert!(crate::platform::opened_folders().is_empty());
    assert_eq!(h.state().status.text, text);
}

#[test]
fn hovering_a_link_shows_a_pointing_hand_and_plain_text_does_not() {
    let mut h = app(BOX);
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_path_buf();
    let text = format!("Exported plan.pdf to {}.", folder.display());
    h.state_mut().status = status_with_text(text.clone(), vec![folder.clone()], false);
    h.run();
    let link = status_glyph_pos(&h, text.find(&folder.display().to_string()).unwrap());
    h.hover_at(link);
    h.run();
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand);
    let plain = status_glyph_pos(&h, 0);
    h.hover_at(plain);
    h.run();
    assert_ne!(h.output().platform_output.cursor_icon, egui::CursorIcon::PointingHand);
}

#[test]
fn dragging_across_a_link_selects_text_without_opening_and_copy_and_ctrl_c_copy_plain_text() {
    let mut h = app(BOX);
    // Short enough to stay on one line on every platform, so a horizontal drag selects the whole note.
    let folder = std::path::PathBuf::from("/tmp/out");
    let text = format!("Exported plan.pdf to {}.", folder.display());
    h.state_mut().status = status_with_text(text.clone(), vec![folder], false);
    h.run();
    crate::platform::clear_opened_folders();
    let rect = h.get_by_label(&text).rect();
    drag_screen(&mut h, rect.left_center() + vec2(1.0, 0.0), rect.right_center() - vec2(1.0, 0.0), PointerButton::Primary);
    assert!(crate::platform::opened_folders().is_empty(), "a drag selects text, it does not open the folder");
    assert_eq!(h.state().status.text, text);
    h.event(Event::Copy);
    h.step();
    assert_eq!(copied_text(&h).as_deref(), Some(text.as_str()), "Ctrl+C copies the selected plain text");
    let at = status_copy_button(&h);
    h.get_all_by_label("Copy").find(|n| n.rect() == at).expect("the status box's Copy button").click();
    h.step();
    assert_eq!(copied_text(&h).as_deref(), Some(text.as_str()), "Copy copies the whole message without markup");
    assert_eq!(h.state().status.text, text);
}

#[test]
fn clicking_a_missing_folder_shows_an_error_without_links() {
    let mut h = app(BOX);
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("gone");
    let text = format!("Exported plan.pdf to {}.", missing.display());
    h.state_mut().status = status_with_text(text, vec![missing.clone()], false);
    h.run();
    crate::platform::clear_opened_folders();
    click_status_text(&mut h, &missing.display().to_string());
    let status = h.state().status.clone();
    assert!(crate::platform::opened_folders().is_empty(), "the test opener records no call for a missing folder");
    assert!(status.error);
    assert_eq!(status.text, format!("Could not open the folder: {} is not a folder", missing.display()));
    assert!(status.folders.is_empty(), "the old link is gone with the old message");
    let at = status_glyph_pos(&h, 0);
    click_at(&mut h, at);
    assert!(crate::platform::opened_folders().is_empty());
    assert_eq!(h.state().status.text, status.text, "a further click opens nothing and leaves the error");
}

#[test]
fn several_folders_and_repeated_paths_each_open_their_folder() {
    let mut h = app(BOX);
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (pa, pb) = (a.path().display().to_string(), b.path().display().to_string());
    let text = format!("Copied {pa} to {pb} and back to {pa}.");
    h.state_mut().status = status_with_text(text.clone(), vec![a.path().to_path_buf(), b.path().to_path_buf()], false);
    h.run();
    crate::platform::clear_opened_folders();
    click_status_text(&mut h, &pa);
    assert_eq!(crate::platform::opened_folders(), vec![a.path().to_path_buf()]);
    crate::platform::clear_opened_folders();
    click_status_text(&mut h, &pb);
    assert_eq!(crate::platform::opened_folders(), vec![b.path().to_path_buf()]);
    crate::platform::clear_opened_folders();
    let again = text.rfind(&pa).expect("the second occurrence");
    click_status_byte(&mut h, again);
    assert_eq!(crate::platform::opened_folders(), vec![a.path().to_path_buf()]);
}

#[test]
fn wrapped_unicode_paths_and_multiline_messages_open_from_every_part() {
    let mut h = app(BOX);
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("My Exports").join("Проект с длинным именем папки");
    std::fs::create_dir_all(&folder).unwrap();
    let shown = folder.display().to_string();
    let text = format!("Export cancelled: 2 files written to {shown} before it stopped.");
    h.state_mut().status = status_with_text(text.clone(), vec![folder.clone()], false);
    h.run();
    let status = h.state().status.clone();
    let (galley, spans) = status_layout(&h, &status);
    assert!(galley.rows.len() > 1, "the message wraps onto more than one line");
    let (range, _) = &spans[0];
    for byte in [range.start, char_byte_at(&text, (range.start + range.end) / 2), char_byte_at(&text, range.end - 1)] {
        crate::platform::clear_opened_folders();
        let at = status_glyph_pos(&h, byte);
        click_at(&mut h, at);
        assert_eq!(crate::platform::opened_folders(), vec![folder.clone()], "wrapped byte {byte}");
    }
    let text = format!("Couldn't export:\n{shown}: Permission denied");
    h.state_mut().status = status_with_text(text.clone(), vec![folder.clone()], true);
    h.run();
    let start = text.find(&shown).unwrap();
    for byte in [start, char_byte_at(&text, start + shown.len() / 2), char_byte_at(&text, start + shown.len() - 1)] {
        crate::platform::clear_opened_folders();
        let at = status_glyph_pos(&h, byte);
        click_at(&mut h, at);
        assert_eq!(crate::platform::opened_folders(), vec![folder.clone()], "multiline byte {byte}");
    }
}

#[test]
fn a_folder_path_inside_a_file_path_is_not_a_link() {
    let mut h = app(BOX);
    let text = "Fill patterns exported to /tmp/a.pat".to_string();
    h.state_mut().status = status_with_text(text.clone(), vec![std::path::PathBuf::from("/tmp")], false);
    h.run();
    crate::platform::clear_opened_folders();
    let at = status_glyph_pos(&h, text.find("/tmp").unwrap() + 1);
    click_at(&mut h, at);
    assert!(crate::platform::opened_folders().is_empty());
}

#[test]
fn a_new_status_without_folders_shows_no_old_links() {
    let mut h = app(BOX);
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_path_buf();
    let text = format!("Exported plan.pdf to {}.", folder.display());
    h.state_mut().status = status_with_text(text.clone(), vec![folder.clone()], false);
    h.run();
    h.state_mut().status = status_with_text(text.clone(), Vec::new(), false);
    h.run();
    crate::platform::clear_opened_folders();
    click_status_text(&mut h, &folder.display().to_string());
    assert!(crate::platform::opened_folders().is_empty());
    assert_eq!(h.state().status.folders.len(), 0);
}
