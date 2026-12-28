//! A picture another program copied, pasted into plans and onto sheets, and each picture on the graphics card once.

use super::*;
use bimcraft_core::model::PlacedImage;
use bimcraft_core::render::View;
use egui::{Color32, ColorImage};

const LEVEL: Id = 100000;

fn image(w: usize, h: usize) -> Arc<ColorImage> {
    Arc::new(ColorImage::filled([w, h], Color32::from_rgb(200, 30, 30)))
}

fn paste(h: &mut Harness<BimApp>, w: usize, high: usize) {
    h.event(Event::PasteImage(image(w, high)));
    h.run();
}

fn placed(h: &Harness<BimApp>) -> Vec<(Id, PlacedImage)> {
    let of = |(id, e): (&Id, &Element)| if let Element::Image(im) = e { Some((*id, im.clone())) } else { None };
    h.state().session.model.elements.iter().filter_map(of).collect()
}

/// The app with sheet A101 open.
fn sheet() -> (Harness<'static, BimApp>, Id) {
    let mut h = app("sheet {\"name\": \"Site\"}");
    let id = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(id));
    h.run();
    (h, id)
}

fn near(a: P2, b: P2, by: f64) -> bool {
    (a.0 - b.0).abs() < by && (a.1 - b.1).abs() < by
}

#[test]
fn a_picture_pasted_in_a_plan_goes_under_the_pointer_and_is_selected() {
    let mut h = app(BOX);
    let held = h.state().session.model.images.len();
    let at = P2(3000.0, 2000.0);
    hover(&mut h, at);
    paste(&mut h, 96, 48);
    let (id, im) = placed(&h).pop().expect("a picture in the plan");
    let level = h.state().session.model.guid(LEVEL);
    assert_eq!((im.level, im.view), (Some(level), Some(level)), "in this plan only");
    assert!(near(im.at, at, 30.0), "{:?}", im.at);
    let scale = bimcraft_core::graphics::scale_of(&h.state().session.model, LEVEL);
    assert!((im.width - 25.4 * scale).abs() < 1e-6, "an inch of paper: {}", im.width);
    assert!(!im.front);
    assert_eq!(h.state().selection, [id]);
    assert_eq!(h.state().tool, Tool::Modify);
    // One step back.
    h.state_mut().run("undo", json!({}));
    h.run();
    assert!(placed(&h).is_empty() && h.state().session.model.images.len() == held);
}

#[test]
fn a_large_picture_takes_two_thirds_of_what_the_view_shows() {
    let mut h = app(BOX);
    paste(&mut h, 4000, 40);
    let (_, im) = placed(&h).pop().unwrap();
    let shown = f64::from(h.state().canvas.rect.width()) / h.state().canvas.current_view(LEVEL).unwrap().scale;
    assert!((im.width / shown - 2.0 / 3.0).abs() < 0.01, "{} of {shown}", im.width);
}

#[test]
fn a_picture_pasted_on_a_sheet_stands_on_its_paper_and_drags_there() {
    let (mut h, id) = sheet();
    hover(&mut h, P2(200.0, 150.0));
    paste(&mut h, 192, 96);
    let (pic, im) = placed(&h).pop().expect("a picture on the sheet");
    assert_eq!((im.level, im.view), (None, Some(h.state().session.model.guid(id))));
    assert!(near(im.at, P2(200.0, 150.0), 2.0) && (im.width - 50.8).abs() < 1e-6, "{im:?}");
    assert_eq!(h.state().selection, [pic]);
    let rows = ["Constraints", "Scale (1 : n)", "Draw in Front of Lines"].map(|l| h.query_by_label(l).is_some());
    assert_eq!(rows, [false, false, true], "its properties");
    drag(&mut h, P2(200.0, 150.0), P2(260.0, 180.0));
    let to = placed(&h)[0].1.at;
    assert!(near(to, im.at + P2(60.0, 30.0), 2.0), "{to:?} {}", h.state().status.text);
    // Off the paper's edge, it stays whole on it.
    let P2(wide, _) = h.state().session.model.sheet_paper(id).unwrap();
    hover(&mut h, P2(wide - 2.0, 150.0));
    paste(&mut h, 192, 96);
    let last = placed(&h).pop().unwrap().1;
    assert!((last.at.0 + last.width / 2.0 - wide).abs() < 1e-6, "{last:?}");
}

#[test]
fn bimcrafts_own_copy_pastes_as_elements_and_other_text_gives_way_to_a_picture() {
    let mut h = app(BOX);
    h.state_mut().clipboard_picture = || Some(Arc::new(ColorImage::filled([96, 48], Color32::BLUE)));
    click(&mut h, P2(4000.0, 0.0));
    h.event(Event::Copy);
    h.run();
    let own = h.state().copied.clone().unwrap();
    h.event(Event::Paste(own));
    h.run();
    assert_eq!(h.state().tool, Tool::Paste, "the wall follows the pointer");
    assert!(placed(&h).is_empty());
    key(&mut h, Key::Escape);
    // Cells copied from a spreadsheet: text, and a picture of them.
    h.event(Event::Paste("Room\tArea".into()));
    h.run();
    assert_eq!(placed(&h).len(), 1, "{}", h.state().status.text);
}

#[test]
fn the_right_click_menus_paste_goes_where_it_was_opened() {
    let mut h = app(BOX);
    let pos = h.state().screen(P2(2000.0, 4000.0));
    right_click_at(&mut h, pos);
    assert_eq!(h.state().menu_at, Some(pos));
    h.get_all_by(|n| n.label().is_some_and(|x| x.starts_with("Paste"))).last().unwrap().click();
    // Before the window gives up waiting for the system clipboard.
    while h.state().paste_asked.is_none() {
        h.step();
    }
    // The system clipboard's answer.
    paste(&mut h, 96, 48);
    let im = placed(&h).pop().unwrap().1;
    assert!(near(im.at, P2(2000.0, 4000.0), 30.0), "{:?}", im.at);
}

#[test]
fn a_paste_while_a_note_is_written_goes_to_the_note() {
    let mut h = app(BOX);
    h.state_mut().clipboard_picture = || Some(Arc::new(ColorImage::filled([96, 48], Color32::BLUE)));
    h.state_mut().set_tool(Tool::Text);
    click(&mut h, P2(3000.0, 3000.0));
    h.event(Event::Paste("SEE DETAIL".into()));
    h.run();
    paste(&mut h, 96, 48);
    assert!(placed(&h).is_empty());
    assert!(h.state().note_edit.as_ref().is_some_and(|e| e.chars.iter().collect::<String>() == "SEE DETAIL"));
}

#[test]
fn where_no_picture_goes_a_paste_says_so_and_changes_nothing() {
    let mut h = app(BOX);
    let before = Arc::clone(&h.state().session.model);
    for (view, says) in [
        (Sheet::View3D, "Pictures go in floor plans"),
        (Sheet::Ceiling(LEVEL), "A ceiling plan shows no pictures"),
        (Sheet::Schedule("door"), "A photo goes in a column of photos"),
    ] {
        h.state_mut().open_sheet(view);
        h.run();
        paste(&mut h, 96, 48);
        assert!(h.state().status.text.contains(says) && h.state().status.error, "{view:?}: {}", h.state().status.text);
        assert!(Arc::ptr_eq(&before, &h.state().session.model), "{view:?}");
    }
}

#[test]
fn a_picture_goes_on_the_card_once_through_pans_zooms_edits_and_views() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Site\"}}"));
    let held = h.state().session.model.images.len();
    hover(&mut h, P2(3000.0, 2000.0));
    paste(&mut h, 96, 48);
    assert_eq!(h.state().pictures.uploads, 1);
    // Zoom, pan, and an edit elsewhere.
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 150.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    h.run();
    let from = h.state().screen(P2(3000.0, 2000.0));
    drag_screen(&mut h, from, from + vec2(80.0, 40.0), PointerButton::Middle);
    h.state_mut().run("wall", json!({"points": [[0, 9000], [4000, 9000]]}));
    h.run();
    // The same picture in another view: the sheet.
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    paste(&mut h, 96, 48);
    assert_eq!(placed(&h).len(), 2);
    assert_eq!(h.state().session.model.images.len(), held + 1, "one picture in the project");
    h.state_mut().open_sheet(Sheet::Plan(LEVEL));
    h.run();
    assert_eq!(h.state().pictures.uploads, 1);
    // Another is one more.
    paste(&mut h, 48, 96);
    assert_eq!(h.state().pictures.uploads, 2);
}

#[test]
fn pictures_past_the_room_kept_for_them_stay_while_a_view_shows_them() {
    let (mut h, id) = sheet();
    // Room for two of the three.
    h.state_mut().pictures.room = Some(2 * 96 * 48 * 4);
    for (i, colour) in [Color32::RED, Color32::GREEN, Color32::BLUE].into_iter().enumerate() {
        hover(&mut h, P2(100.0 + 60.0 * i as f64, 150.0));
        h.event(Event::PasteImage(Arc::new(ColorImage::filled([96, 48], colour))));
        h.run();
    }
    assert_eq!(h.state().pictures.uploads, 3);
    for x in 0..3 {
        h.state_mut().run("text", json!({"view": id, "at": [100 + x * 20, 60], "text": "NOTE"}));
        h.run();
    }
    assert_eq!((placed(&h).len(), h.state().pictures.uploads), (3, 3), "{}", h.state().status.text);
}

#[test]
fn a_large_picture_is_sent_whole_only_once_a_view_zooms_in_on_it() {
    let (mut h, id) = sheet();
    // What a graphics card takes, of which a test's window has none to say.
    h.input_mut().max_texture_side = Some(8192);
    hover(&mut h, P2(200.0, 150.0));
    paste(&mut h, 3000, 30);
    let sizes = |h: &Harness<BimApp>| -> Vec<usize> {
        let textures = h.ctx.tex_manager();
        let textures = textures.read();
        textures.allocated().filter(|(_, m)| m.name == "picture").map(|(_, m)| m.resolution[0]).collect()
    };
    assert_eq!(sizes(&h), [2048]);
    h.state_mut().canvas.set_view(id, 200.0, 150.0, 40.0);
    h.run();
    assert_eq!((sizes(&h), h.state().pictures.uploads), (vec![3000], 2));
    h.state_mut().canvas.set_view(id, 200.0, 150.0, 2.0);
    h.run();
    assert_eq!(h.state().pictures.uploads, 2, "kept zoomed out");
}

#[test]
fn a_picture_selected_in_one_view_is_framed_and_gripped_in_no_other() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Site\"}}"));
    let sheet = ids(&h, "sheet")[0];
    hover(&mut h, P2(3000.0, 2000.0));
    paste(&mut h, 96, 48);
    let picked = h.state().selection.clone();
    assert!(h.state().image_gripped(LEVEL).is_some());
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    assert_eq!(h.state().selection, picked, "the selection is every view's");
    assert!(h.state().image_gripped(sheet).is_none());
    paste(&mut h, 96, 48);
    assert!(h.state().image_gripped(sheet).is_some() && h.state().image_gripped(LEVEL).is_none());
}

#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("a test's file is not read".into())
    }
}

/// Files of the pictures `sizes`, each its own colour, in a folder of their own.
fn files(sizes: &[(usize, usize)]) -> (tempfile::TempDir, Vec<std::path::PathBuf>) {
    let dir = tempfile::tempdir().unwrap();
    let write = |(i, (w, h)): (usize, &(usize, usize))| {
        let path = dir.path().join(format!("photo {i}.PNG"));
        image::RgbaImage::from_pixel(*w as u32, *h as u32, image::Rgba([40 * i as u8, 90, 200, 255]))
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();
        path
    };
    let paths = sizes.iter().enumerate().map(write).collect();
    (dir, paths)
}

fn drop_files(h: &mut Harness<BimApp>, paths: &[std::path::PathBuf]) {
    h.input_mut().dropped_files.extend(paths.iter().map(|p| Arc::new(Dropped(p.clone())) as _));
    h.run();
}

#[test]
fn picture_files_dropped_on_a_view_stand_side_by_side_under_the_pointer() {
    let (mut h, id) = sheet();
    let (_dir, paths) = files(&[(192, 96), (96, 96)]);
    hover(&mut h, P2(200.0, 150.0));
    drop_files(&mut h, &paths);
    let there = placed(&h);
    assert_eq!(there.len(), 2, "{}", h.state().status.text);
    let sheet = h.state().session.model.guid(id);
    assert!(there.iter().all(|(_, im)| im.view == Some(sheet) && im.path.is_none()));
    let (a, b) = (&there[0].1, &there[1].1);
    assert!((a.width - 50.8).abs() < 1e-6 && (b.width - 25.4).abs() < 1e-6);
    assert!((b.at.0 - b.width / 2.0 - (a.at.0 + a.width / 2.0) - 5.0).abs() < 1e-6, "5 mm apart");
    assert!(near(P2((a.at.0 - 25.4 + b.at.0 + 12.7) / 2.0, a.at.1), P2(200.0, 150.0), 2.0), "{a:?} {b:?}");
    assert_eq!(h.state().selection, there.iter().map(|(id, _)| *id).collect::<Vec<_>>());
    let m = &h.state().session.model;
    assert_eq!(m.images[&a.picture].name(), "photo 0");
    h.state_mut().run("undo", json!({}));
    assert!(placed(&h).is_empty(), "one step");
}

#[test]
fn files_dropped_wait_for_the_pointer_and_else_go_in_the_middle() {
    let mut h = app(BOX);
    let (_dir, paths) = files(&[(96, 48)]);
    // The pointer is off the window while a file is dragged from another.
    h.event(Event::PointerGone);
    h.run();
    h.input_mut().dropped_files.push(Arc::new(Dropped(paths[0].clone())));
    h.step();
    h.step();
    assert!(placed(&h).is_empty() && h.state().opens.is_empty());
    hover(&mut h, P2(3000.0, 2000.0));
    let first = placed(&h).pop().expect("placed once the pointer is back").1;
    assert!(near(first.at, P2(3000.0, 2000.0), 30.0), "{:?}", first.at);
    h.event(Event::PointerGone);
    h.run();
    h.input_mut().dropped_files.push(Arc::new(Dropped(paths[0].clone())));
    for _ in 0..12 {
        h.step();
    }
    assert_eq!(placed(&h).len(), 2, "{}", h.state().status.text);
    assert_eq!(h.state().session.model.images.values().filter(|p| p.name().starts_with("photo")).count(), 1, "one picture");
}

#[test]
fn a_picture_dropped_where_none_goes_or_that_is_none_says_so() {
    let mut h = app(BOX);
    let (dir, paths) = files(&[(96, 48)]);
    let heic = dir.path().join("IMG_1.heic");
    std::fs::write(&heic, b"\0\0\0\x18ftypheic\0\0\0\0").unwrap();
    hover(&mut h, P2(3000.0, 2000.0));
    drop_files(&mut h, &[heic, paths[0].clone()]);
    assert_eq!(placed(&h).len(), 1, "the good one is placed");
    assert!(h.state().status.error && h.state().status.text.contains("HEIC"), "{}", h.state().status.text);
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    drop_files(&mut h, &paths);
    assert_eq!(placed(&h).len(), 1);
    assert!(h.state().status.text.starts_with("Pictures go in floor plans"), "{}", h.state().status.text);
}

/// The picture the window put on the system clipboard this frame, if any.
fn copied_image(h: &Harness<BimApp>) -> Option<ColorImage> {
    h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyImage(image) => Some(image.clone()),
        _ => None,
    })
}

#[test]
fn one_picture_copied_is_a_picture_for_other_programs_and_itself_for_this_one() {
    let mut h = app(&format!("{BOX}\nsheet {{\"name\": \"Site\"}}"));
    hover(&mut h, P2(3000.0, 2000.0));
    let mut two = ColorImage::filled([96, 48], Color32::RED);
    two.pixels_mut()[0] = Color32::BLUE;
    h.event(Event::PasteImage(Arc::new(two)));
    h.run();
    let id = placed(&h)[0].0;
    h.state_mut().run("modify", json!({"id": id, "width": 1234.0}));
    h.state_mut().run("mirror", json!({"ids": [id], "axis": [[3000, 0], [3000, 1000]], "copy": false}));
    h.state_mut().selection = vec![id];
    h.event(Event::Copy);
    h.step();
    let image = copied_image(&h).expect("a picture on the system clipboard");
    assert_eq!(
        (image.resolution(), image.pixels()[95], image.pixels()[0]),
        ([96, 48], Color32::BLUE, Color32::RED),
        "as it stands, mirrored"
    );
    let image = Arc::new(image);
    // Back in a plan it is the element it was, at its size, and follows the pointer.
    h.event(Event::PasteImage(Arc::clone(&image)));
    h.run();
    assert_eq!(h.state().tool, Tool::Paste);
    click(&mut h, P2(6000.0, 4000.0));
    let widths: Vec<f64> = placed(&h).iter().map(|(_, im)| im.width).collect();
    assert_eq!(widths, [1234.0, 1234.0]);
    // On a sheet too, as large on paper, and the project keeps the one picture.
    let sheet = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    let held = h.state().session.model.images.len();
    h.event(Event::PasteImage(image));
    h.run();
    click(&mut h, P2(200.0, 150.0));
    let (last, scale) = (placed(&h).pop().unwrap().1, bimcraft_core::graphics::scale_of(&h.state().session.model, LEVEL));
    assert_eq!((placed(&h).len(), last.level), (3, None), "{}", h.state().status.text);
    assert!((last.width - 1234.0 / scale).abs() < 1e-6 && h.state().session.model.images.len() == held, "{last:?}");
    // With anything else, elements are copied.
    h.state_mut().open_sheet(Sheet::Plan(LEVEL));
    h.state_mut().selection = vec![id, ids(&h, "wall")[0]];
    h.event(Event::Copy);
    h.step();
    assert!(copied_image(&h).is_none());
    // A linked file's is copied as the element, which keeps its file.
    let (_dir, paths) = files(&[(96, 48)]);
    let made = h.state_mut().run("image", json!({"path": paths[0], "link": true, "view": LEVEL})).unwrap();
    h.state_mut().selection = vec![made["id"].as_u64().unwrap()];
    h.event(Event::Copy);
    h.step();
    assert!(copied_image(&h).is_none() && h.state().status.text.starts_with("Copied 1"), "{}", h.state().status.text);
}

#[test]
fn the_right_click_menu_brings_a_picture_to_the_front_and_sends_it_back() {
    let mut h = app(BOX);
    hover(&mut h, P2(3000.0, 2000.0));
    paste(&mut h, 192, 96);
    let id = placed(&h)[0].0;
    let offered = |h: &Harness<BimApp>| -> Vec<bool> {
        let items = h.state().context_items().concat();
        items.iter().filter(|i| matches!(i.action, Action::BringToFront | Action::SendToBack)).map(|i| i.enabled).collect()
    };
    assert_eq!(offered(&h), [true, false]);
    h.state_mut().act(Action::BringToFront);
    assert!(placed(&h)[0].1.front);
    assert_eq!((offered(&h), h.state().selection.clone()), (vec![false, true], vec![id]));
    h.state_mut().act(Action::SendToBack);
    assert!(!placed(&h)[0].1.front);
    h.state_mut().selection = vec![ids(&h, "wall")[0]];
    assert!(offered(&h).is_empty(), "pictures only");
}

#[test]
fn a_corner_dragged_resizes_a_picture_on_a_sheet() {
    let (mut h, _) = sheet();
    hover(&mut h, P2(200.0, 150.0));
    paste(&mut h, 192, 96);
    let was = placed(&h)[0].1.clone();
    let (w, tall) = (was.width / 2.0, was.width / 4.0);
    // Its upper right corner, out to twice its size: the lower left stays.
    drag(&mut h, was.at + P2(w, tall), was.at + P2(3.0 * w, 3.0 * tall));
    let now = placed(&h)[0].1.clone();
    assert!((now.width - 2.0 * was.width).abs() < 2.0, "{now:?}");
    assert!(near(now.at - P2(now.width / 2.0, now.width / 4.0), was.at - P2(w, tall), 0.5), "{now:?}");
}

/// The app with a section open that looks at a wall 9 m long from 2 m in front of it, with room beside it.
fn section() -> (Harness<'static, BimApp>, Id) {
    let mut h = app(
        "wall {\"points\": [[0, 0], [9000, 0]], \"height\": 3000}\nsection {\"start\": [-9000, -2000], \"end\": [18000, -2000], \"depth\": 5000}",
    );
    let id = ids(&h, "section")[0];
    h.state_mut().open_sheet(Sheet::Section(id));
    h.run();
    (h, id)
}

#[test]
fn a_picture_pasted_in_a_section_comes_in_front_and_drags_there() {
    let (mut h, id) = section();
    let at = P2(12000.0, 1500.0);
    hover(&mut h, at);
    paste(&mut h, 192, 96);
    let (pic, im) = placed(&h).pop().expect("a picture in the section");
    assert_eq!((im.level, im.view, im.front), (None, Some(h.state().session.model.guid(id)), true));
    assert!(near(im.at, at, 60.0), "{:?}", im.at);
    assert_eq!(h.state().selection, [pic]);
    assert_eq!(h.state().pictures.uploads, 1);
    assert_eq!(["Constraints", "Draw in Front of Model"].map(|l| h.query_by_label(l).is_some()), [false, true], "its properties");
    drag(&mut h, im.at, im.at + P2(0.0, 2000.0));
    let now = placed(&h)[0].1.clone();
    assert!(near(now.at, im.at + P2(0.0, 2000.0), 60.0), "{now:?} {}", h.state().status.text);
    // Sent to the back it is under the wall, seen and picked where no wall stands.
    h.state_mut().act(Action::SendToBack);
    h.run();
    h.state_mut().selection.clear();
    click(&mut h, now.at);
    assert_eq!(h.state().selection, [pic], "picked behind");
    h.state_mut().run("modify", json!({"id": pic, "at": [13500, 1500]}));
    h.run();
    click(&mut h, P2(17500.0, 1500.0));
    let wall = ids(&h, "wall")[0];
    assert_eq!(h.state().selection, [wall], "the wall is over it");
    assert_eq!(h.state().pictures.uploads, 1, "sent once, behind and in front");
}

#[test]
fn a_picture_in_a_detail_of_a_section_goes_where_the_pointer_is() {
    let (mut h, id) = section();
    let v = h.state_mut().run("detail_view", json!({"parent": id, "region": [[11000, 1000], [13000, 3000]]})).unwrap();
    let detail = v["id"].as_u64().unwrap();
    h.state_mut().open_sheet(Sheet::Section(detail));
    h.run();
    // The detail starts at 0 where its region does.
    hover(&mut h, P2(1000.0, 2000.0));
    paste(&mut h, 192, 96);
    let im = placed(&h).pop().expect("a picture in the detail").1;
    assert!(near(im.at, P2(12000.0, 2000.0), 60.0), "{im:?}");
    drag(&mut h, P2(1000.0, 2000.0), P2(1300.0, 2000.0));
    let now = placed(&h)[0].1.clone();
    assert!(near(now.at, P2(12300.0, 2000.0), 60.0), "{now:?}");
}

#[test]
fn a_picture_pasted_in_a_drafting_view_goes_behind_its_lines_and_drags_there() {
    let mut h = app("");
    let id = h.state_mut().run("drafting_view", json!({"name": "Eave", "scale": 5})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().run("detail_line", json!({"view": id, "points": [[-300, 0], [300, 0]]}));
    h.state_mut().open_sheet(Sheet::Drafting(id));
    h.run();
    hover(&mut h, P2(200.0, 100.0));
    paste(&mut h, 192, 96);
    let (pic, im) = placed(&h).pop().expect("a picture in the drafting view");
    assert_eq!((im.level, im.view, im.front), (None, Some(h.state().session.model.guid(id)), false));
    assert!(near(im.at, P2(200.0, 100.0), 10.0) && (im.width - 254.0).abs() < 0.1, "{im:?}");
    assert_eq!(h.state().selection, [pic]);
    assert!(h.query_by_label("Draw in Front of Lines").is_some(), "its properties");
    drag(&mut h, im.at, im.at + P2(300.0, 0.0));
    let now = placed(&h)[0].1.clone();
    assert!(near(now.at, im.at + P2(300.0, 0.0), 10.0), "{now:?}");
    // A corner resizes it, and moves nothing else.
    let corner = now.corners(&h.state().session.model).unwrap()[1];
    drag(&mut h, corner, corner + P2(254.0, -127.0));
    let larger = placed(&h)[0].1.clone();
    assert!((larger.width / now.width - 2.0).abs() < 0.1, "{larger:?}");
    // Sent once, and the view drawn again only when something changed.
    assert_eq!(h.state().pictures.uploads, 1);
    let times = h.state().drafted.times;
    hover(&mut h, P2(-100.0, -100.0));
    hover(&mut h, P2(-200.0, -100.0));
    assert_eq!(h.state().drafted.times, times);
}

#[test]
fn a_drafting_view_is_drawn_once_across_a_pan_and_once_after_a_zoom() {
    let mut h = app("");
    let id = h.state_mut().run("drafting_view", json!({"name": "Eave", "scale": 5})).unwrap()["id"].as_u64().unwrap();
    let line = h.state_mut().run("detail_line", json!({"view": id, "points": [[-300, 0], [300, 0]]})).unwrap();
    h.state_mut().open_sheet(Sheet::Drafting(id));
    h.run();
    let times = h.state().drafted.times;
    // Every step of a pan moves the drawing there is, and a click finds the line where it now shows.
    let before = h.state().canvas.view(id).unwrap();
    let from = h.state().canvas.rect.center();
    drag_screen(&mut h, from, from + vec2(80.0, 40.0), PointerButton::Middle);
    drag_screen(&mut h, from, from + vec2(60.0, -90.0), PointerButton::Middle);
    let panned = h.state().canvas.view(id).unwrap();
    assert!(panned.scale == before.scale && ((panned.cx - before.cx) * before.scale).abs() > 100.0, "{panned:?}");
    assert_eq!(h.state().drafted.times, times, "a pan draws nothing again");
    click(&mut h, P2(100.0, 0.0));
    assert_eq!(h.state().selection, [line["id"].as_u64().unwrap()]);
    assert_eq!(h.state().drafted.times, times);
    // A zoom moves it too, and draws it once when it ends.
    for step in 1..=4 {
        h.state_mut().canvas.zoom(id, 1.05);
        h.step();
        assert_eq!(h.state().drafted.times, times, "step {step}");
    }
    h.run();
    assert_eq!(h.state().drafted.times, times + 1);
    // Past what is drawn, it is drawn again.
    h.state_mut().canvas.centre(id, P2(50_000.0, 0.0));
    h.run();
    assert_eq!(h.state().drafted.times, times + 2);
}

#[test]
fn a_picture_copied_in_a_plan_pastes_in_a_drafting_view_as_itself() {
    let mut h = app(BOX);
    hover(&mut h, P2(3000.0, 2000.0));
    paste(&mut h, 96, 48);
    let width = placed(&h)[0].1.width;
    let held = h.state().session.model.images.len();
    h.event(Event::Copy);
    h.step();
    let copied = copied_image(&h).expect("the picture copied");
    h.run();
    let id = h.state_mut().run("drafting_view", json!({"name": "Eave", "scale": 5})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().open_sheet(Sheet::Drafting(id));
    h.run();
    h.event(Event::PasteImage(Arc::new(copied)));
    h.run();
    click(&mut h, P2(500.0, 300.0));
    let all = placed(&h);
    let there = all.iter().map(|(_, im)| im).find(|im| im.view == Some(h.state().session.model.guid(id))).expect("pasted there");
    assert!(near(there.at, P2(500.0, 300.0), 20.0) && there.width == width, "{there:?}");
    assert_eq!((all.len(), h.state().session.model.images.len()), (2, held), "the one picture");
}

#[test]
fn a_pictures_grips_crop_it_and_turn_it() {
    let (mut h, id) = sheet();
    hover(&mut h, P2(200.0, 150.0));
    paste(&mut h, 384, 192);
    let was = placed(&h)[0].1.clone();
    let w = was.width / 2.0;
    // Its right edge half way in: the left half is left, where it was.
    drag(&mut h, was.at + P2(w, 0.0), was.at);
    let cut = placed(&h)[0].1.clone();
    assert!(cut.crop.is_some_and(|c| (c[2] - 0.5).abs() < 0.01 && c[0] == 0.0), "{cut:?}");
    assert!((cut.width - w).abs() < 1.0 && near(cut.at, was.at - P2(w / 2.0, 0.0), 0.5), "{cut:?}");
    // What the clipboard gets is what shows.
    let copied = h.state().selected_picture().unwrap().0;
    assert!(copied.resolution()[0].abs_diff(192) <= 4 && copied.resolution()[1] == 192, "{:?}", copied.resolution());
    // Whole again, where it was.
    assert!(h.state().context_items().concat().iter().any(|i| i.action == Action::ResetCrop && i.enabled));
    h.state_mut().act(Action::ResetCrop);
    h.run();
    let whole = placed(&h)[0].1.clone();
    assert!(whole.crop.is_none() && (whole.width - was.width).abs() < 1e-3 && near(whole.at, was.at, 1e-3), "{whole:?}");
    // The round grip over its top, a quarter turn clockwise: it stops square.
    let (rect, view) = (h.state().canvas.rect, h.state().canvas.view(id).unwrap());
    let spot = |h: &Harness<BimApp>| {
        let q = h.state().image_grip_spots(rect, &view, id).into_iter().find(|(g, _)| *g == crate::image_grips::Grip::Turn).unwrap().1;
        view.mm((q.x - rect.min.x, q.y - rect.min.y))
    };
    let from = spot(&h);
    let reach = from.dist(was.at);
    drag(&mut h, from, was.at + P2(reach, 1.0));
    let turned = placed(&h)[0].1.clone();
    assert_eq!((turned.angle, turned.width), (-90.0, whole.width), "{turned:?}");
    // A corner still resizes it, about the one across, along its own sides.
    let c = turned.corners(&h.state().session.model).unwrap();
    drag(&mut h, c[2], c[2] + (c[2] - c[0]));
    let now = placed(&h)[0].1.clone();
    assert!((now.width - 2.0 * turned.width).abs() < 3.0, "{now:?}");
    assert!(near(now.corners(&h.state().session.model).unwrap()[0], c[0], 0.5), "{now:?}");
}

/// A made-up house's plan and its sheet with a picture pasted, to look at: `BIMCRAFT_PICTURES_DUMP=<folder>`, in both layouts, light and
/// dark. `BIMCRAFT_PICTURES_FILE`, a PNG or JPEG to paste.
#[test]
fn pasted_pictures_in_every_look() {
    let (Ok(folder), Ok(file)) = (std::env::var("BIMCRAFT_PICTURES_DUMP"), std::env::var("BIMCRAFT_PICTURES_FILE")) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let picture = bimcraft_core::texture::Picture::import_at("photo", &std::fs::read(file).unwrap(), 4096).unwrap();
    let (w, hi) = picture.size();
    let photo = Arc::new(ColorImage::from_rgba_unmultiplied([w, hi], &picture.rgba(w as u32, hi as u32)));
    let script = format!(
        "{BOX}\nwall {{\"points\": [[4500, 0], [4500, 6000]]}}\ndoor {{\"at\": [2000, 0]}}\nwindow {{\"at\": [6500, 0]}}\n\
         window {{\"at\": [2000, 6000]}}\nsheet {{\"name\": \"Site\"}}\nplace {{\"sheet\": \"A101\", \"view\": \"Level 1\", \"at\": [120, 190]}}"
    );
    for (layout, profile) in [("bimcraft", crate::style::Profile::BimCraft), ("ribbon", crate::style::Profile::Rev)] {
        let mut h = harness(&script, 0.25, profile);
        h.set_size(vec2(1500.0, 950.0));
        h.run();
        let id = ids(&h, "sheet")[0];
        for (view, name, at) in [(Sheet::Plan(LEVEL), "plan", P2(4000.0, 3000.0)), (Sheet::Paper(id), "sheet", P2(290.0, 190.0))] {
            h.state_mut().open_sheet(view);
            h.run();
            hover(&mut h, at);
            h.event(Event::PasteImage(Arc::clone(&photo)));
            h.run();
            for (look, theme) in [("light", egui::ThemePreference::Light), ("dark", egui::ThemePreference::Dark)] {
                h.ctx.set_theme(theme);
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{layout}-{name}-{look}.png"))).unwrap();
                let pos = h.state().screen(at);
                right_click_at(&mut h, pos);
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{layout}-{name}-{look}-menu.png"))).unwrap();
                // Shut by a press of Esc, which leaves the picture selected.
                h.key_press(Key::Escape);
                h.run();
            }
        }
    }
}

/// A made-up house's elevation with a picture behind it, and one in front, turned and cropped, to look at:
/// `BIMCRAFT_PICTURES_DUMP` and `BIMCRAFT_PICTURES_FILE` as above.
#[test]
fn pictures_in_an_elevation_in_every_look() {
    let (Ok(folder), Ok(file)) = (std::env::var("BIMCRAFT_PICTURES_DUMP"), std::env::var("BIMCRAFT_PICTURES_FILE")) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!(
        "{BOX}\ndoor {{\"at\": [2000, 0]}}\nwindow {{\"at\": [6500, 0]}}\nroof {{\"boundary\": [[-500, -500], [9500, -500], [9500, 6500], [-500, 6500]], \"slope\": 30}}\n\
         section {{\"start\": [-6000, -2000], \"end\": [15000, -2000], \"depth\": 12000}}\nsheet {{\"name\": \"Front\"}}"
    );
    for (layout, profile) in [("bimcraft", crate::style::Profile::BimCraft), ("ribbon", crate::style::Profile::Rev)] {
        let mut h = harness(&script, 0.25, profile);
        h.set_size(vec2(1500.0, 950.0));
        h.run();
        let (section, sheet) = (ids(&h, "section")[0], ids(&h, "sheet")[0]);
        h.state_mut().run("image", json!({"path": file, "view": section, "at": [10500, 3500], "width": 20000})).unwrap();
        let made =
            h.state_mut().run("image", json!({"path": file, "view": section, "at": [2500, 2500], "width": 6000, "front": true})).unwrap();
        h.state_mut().run("modify", json!({"id": made["id"], "crop": [0.2, 0.1, 0.1, 0.2], "angle": 12})).unwrap();
        h.state_mut().run("place", json!({"sheet": "A101", "view": section, "at": [250, 180], "scale": 100})).unwrap();
        for (view, name) in [(Sheet::Section(section), "section"), (Sheet::Paper(sheet), "section-on-sheet")] {
            h.state_mut().open_sheet(view);
            h.run();
            h.state_mut().selection = made["id"].as_u64().into_iter().collect();
            h.run();
            for (look, theme) in [("light", egui::ThemePreference::Light), ("dark", egui::ThemePreference::Dark)] {
                h.ctx.set_theme(theme);
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{layout}-{name}-{look}.png"))).unwrap();
            }
        }
    }
}

/// A drafting view traced over a scan, to look at, and on its sheet: `BIMCRAFT_PICTURES_DUMP` as above, and `BIMCRAFT_SCAN_FILE`,
/// a detail 1400 by 1000 px at 1.5 mm a pixel.
#[test]
fn a_detail_traced_over_a_scan_in_every_look() {
    let (Ok(folder), Ok(file)) = (std::env::var("BIMCRAFT_PICTURES_DUMP"), std::env::var("BIMCRAFT_SCAN_FILE")) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (layout, profile) in [("bimcraft", crate::style::Profile::BimCraft), ("ribbon", crate::style::Profile::Rev)] {
        let mut h = harness("sheet {\"name\": \"Details\"}", 0.25, profile);
        h.set_size(vec2(1500.0, 950.0));
        h.run();
        let sheet = ids(&h, "sheet")[0];
        let app = h.state_mut();
        let view = app.run("drafting_view", json!({"name": "Footing", "scale": 10})).unwrap()["id"].as_u64().unwrap();
        let made = app.run("image", json!({"path": file, "view": view, "at": [0, 0], "width": 2100})).unwrap();
        for points in [
            json!([[-450, -600], [450, -600], [450, -300], [-450, -300], [-450, -600]]),
            json!([[-150, -300], [-150, 570]]),
            json!([[150, 570], [150, 210], [945, 210]]),
            json!([[945, 90], [150, 90], [150, -300]]),
        ] {
            app.run("detail_line", json!({"view": view, "points": points})).unwrap();
        }
        app.run("text", json!({"view": view, "text": "Strip footing 900 x 300", "at": [500, -650]})).unwrap();
        app.run("place", json!({"sheet": "A101", "view": view, "at": [250, 180]})).unwrap();
        for (open, name) in [(Sheet::Drafting(view), "drafting"), (Sheet::Paper(sheet), "drafting-on-sheet")] {
            h.state_mut().open_sheet(open);
            h.run();
            h.state_mut().selection = made["id"].as_u64().into_iter().collect();
            h.run();
            for (look, theme) in [("light", egui::ThemePreference::Light), ("dark", egui::ThemePreference::Dark)] {
                h.ctx.set_theme(theme);
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{layout}-{name}-{look}.png"))).unwrap();
            }
        }
    }
}

#[test]
fn a_dense_pattern_in_a_drafting_view_is_drawn_whole_though_less_is_drawn_past_the_canvas() {
    let mut h = app("");
    // 18 000 dashes on a canvas of a thousand by six hundred pixels, and nine times as many on the three by three drawn round it,
    // where a drawing holds 50 000 of a pattern.
    let dots = json!({"name": "Dots", "target": "model", "lines": [{"angle": 0, "spacing": 6, "dashes": [3, -2.5]}]});
    h.state_mut().run("fill_pattern", dots).unwrap();
    h.state_mut().run("filled_region_type", json!({"name": "Dots", "foreground": "Dots"})).unwrap();
    let id = h.state_mut().run("drafting_view", json!({"name": "Eave", "scale": 5})).unwrap()["id"].as_u64().unwrap();
    let ring = json!([{"points": [[-9000, -9000], [9000, -9000], [9000, 9000], [-9000, 9000]], "closed": true}]);
    let region = h.state_mut().run("filled_region", json!({"view": id, "sketch": ring, "type": "Dots"})).unwrap()["id"].as_u64().unwrap();
    let view = View { scale: 1.0, cx: 0.0, cy: 0.0, width: 1000, height: 600, angle: 0.0 };
    let model = Arc::clone(&h.state().session.model);
    let drawn = &mut h.state_mut().drafted;
    drawn.times = 0;
    let lines = |d: &bimcraft_core::render::Drawing| d.owners.iter().filter(|o| **o == Some(region)).count();
    let d = drawn.of(&model, id, view);
    assert!(!d.limited && lines(&d) > 30_000, "{} {:?}", lines(&d), d.notes);
    assert_eq!((d.view.width, drawn.times), (1500, 2), "a quarter of the canvas past each side");
    // The next one goes by what this one found.
    let on = drawn.of(&model, id, View { cx: 900.0, ..view });
    assert!(!on.limited);
    assert_eq!(drawn.times, 3);
}
