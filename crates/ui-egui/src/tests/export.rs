//! File > Export… (Ctrl+P): the dialog, its preview, and an export written on a thread of its own while the status bar shows
//! it and Cancel stops it.

use super::*;
use egui_kittest::kittest::NodeT;
use std::sync::Arc;
use std::time::Duration;

/// Frames until `done` says so, a few seconds at most: the preview and the export are made on threads of their own. While
/// an export or a print is written the window asks for a frame every frame, so `Harness::run`, which stops only when it asks
/// for none and gives up after 32, would fail on a slow machine: wait for one with this.
fn until(h: &mut Harness<BimApp>, done: impl Fn(&BimApp) -> bool) {
    for _ in 0..2000 {
        if done(h.state()) {
            return;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it never came: {}", h.state().status.text);
}

fn answer(h: &mut Harness<BimApp>, path: &std::path::Path) {
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("a file dialog was begun");
    tx.send(Some(vec![path.to_path_buf()])).unwrap();
    // One frame takes the answer and starts the export; `until` waits for it.
    h.step();
}

#[test]
fn ctrl_p_opens_the_export_dialog_on_the_plan_and_export_writes_the_pdf_on_a_thread_while_editing_goes_on() {
    let mut h = app_tall(SAMPLE);
    assert!(matches!(h.state().sheet, Sheet::Plan(_)), "the sample opens on a plan");
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.step(); // The preview is still rendering; `until` waits for it below.
    let d = h.state().export_dialog.as_ref().expect("Ctrl+P opens the Export dialog");
    assert_eq!(d.format, "pdf");
    assert_eq!(d.source, h.state().export_source());
    until(&mut h, |app| app.export_dialog.as_ref().is_some_and(|d| d.preview_ready()));
    // The plan at its own scale is one page; fitted to A4 it is one too, at the scale that fills it.
    assert!(h.query_by_label_contains("1 page").is_some(), "the dialog says how many pages");
    // As tall as its form, not the window: the button sits under the form, not at the screen's foot.
    let (top, bottom) = (h.get_by_label("Format").rect().top(), h.get_by_label("Export…").rect().bottom());
    assert!(bottom - top < 800.0, "the dialog is {} tall", bottom - top);
    h.get_by_role_and_label(Role::RadioButton, "Fit to page").click_accesskit();
    h.step();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().options.page.scale, bimcraft_core::export::page::Scale::Fit);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plan {1}.pdf");
    h.get_by_label("Export…").click_accesskit();
    h.step();
    assert!(h.state().export_dialog.is_none(), "Export… closes the dialog and asks where");
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("a file dialog was begun");
    tx.send(Some(vec![file.clone()])).unwrap();
    h.step();
    assert!(h.state().exporting(), "the file is written on a thread of its own");
    // The project can be edited while it is written: the export is of the project as it was.
    h.state_mut().session.execute("level", &json!({"elevation": 9000})).unwrap();
    until(&mut h, |app| !app.exporting());
    h.run();
    let bytes = std::fs::read(&file).unwrap_or_else(|e| panic!("{e}: {}", h.state().status.text));
    assert!(bytes.starts_with(b"%PDF"), "a PDF, named as the dialog gave it, braces and all");
    assert!(!h.state().status.error && h.state().status.text.contains("plan {1}.pdf"), "{}", h.state().status.text);
    let folder = dir.path().to_path_buf();
    assert_eq!(h.state().status.folders, vec![folder.clone()], "{}", h.state().status.text);
    crate::platform::clear_opened_folders();
    click_status_text(&mut h, &folder.display().to_string());
    assert_eq!(crate::platform::opened_folders(), vec![folder], "the folder in the note opens on a click");
    // Its settings are kept for the next export.
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.step();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().options.page.scale, bimcraft_core::export::page::Scale::Fit);
}

const SHEET_3D: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
sheet {"number": "A101", "name": "3D Sheet"}
place {"sheet": "A101", "view": "{3D}", "at": [100, 100], "scale": 100}"#;

/// The textures the app uploaded, kept whole so the preview's pictures can be read back.
#[derive(Clone, Default)]
struct PreviewPictures(Arc<std::sync::Mutex<Vec<(egui::TextureId, egui::ColorImage)>>>);

impl egui_kittest::TestRenderer for PreviewPictures {
    fn handle_delta(&mut self, delta: &mut egui::TexturesDelta) {
        let mut kept = self.0.lock().unwrap();
        for (id, deltas) in &delta.set {
            for d in deltas.iter().filter(|d| d.pos.is_none()) {
                let egui::ImageData::Color(image) = &d.image;
                kept.push((*id, (**image).clone()));
            }
        }
        delta.clear();
    }

    fn render(&mut self, _: &egui::Context, _: &egui::FullOutput) -> Result<image::RgbaImage, String> {
        Err("this renderer only keeps pictures".into())
    }
}

fn export_harness(script: &str) -> (Harness<'static, BimApp>, PreviewPictures) {
    let mut s = Session::new();
    s.script(script).unwrap();
    s.mark_saved();
    let mut app = BimApp::new(s);
    (app.profile, app.docking) = (crate::style::Profile::Rev, crate::dock::Docking::revit());
    let pictures = PreviewPictures::default();
    // Without the checks of names and glyphs, as every harness of the window (`harness_in`).
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .with_size([1280.0, 800.0])
        .with_max_steps(32)
        .with_step_dt(0.25)
        .renderer(pictures.clone())
        .build_ui_state(|ui, app: &mut BimApp| app.show(ui), app);
    h.run();
    (h, pictures)
}

/// The uploaded preview textures still owned by the app, named `"export preview picture"`.
fn preview_pictures(h: &Harness<BimApp>, pictures: &PreviewPictures) -> Vec<(egui::TextureId, egui::ColorImage)> {
    let manager = h.ctx.tex_manager();
    let read = manager.read();
    pictures
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(id, _)| read.meta(*id).is_some_and(|m| m.name == "export preview picture"))
        .cloned()
        .collect()
}

/// The preview's textured meshes using `texture`, as their screen rectangle and first vertex's tint.
fn preview_meshes(h: &Harness<BimApp>, texture: egui::TextureId) -> Vec<(egui::Rect, egui::Color32)> {
    fn walk(shape: &egui::Shape, texture: egui::TextureId, out: &mut Vec<(egui::Rect, egui::Color32)>) {
        match shape {
            egui::Shape::Mesh(m) if m.texture_id == texture && !m.vertices.is_empty() => {
                let rect = egui::Rect::from_points(&m.vertices.iter().map(|v| v.pos).collect::<Vec<_>>());
                out.push((rect, m.vertices[0].color));
            }
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, texture, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, texture, &mut out);
    }
    out
}

fn wait_for_preview(h: &mut Harness<BimApp>) {
    let start = std::time::Instant::now();
    while !h.state().export_dialog.as_ref().is_some_and(|d| d.preview_ready()) {
        assert!(start.elapsed() < Duration::from_secs(120), "the preview never came: {}", h.state().status.text);
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run();
}

#[test]
fn the_export_preview_shows_the_3d_viewport_of_a_sheet() {
    let (mut h, pictures) = export_harness(SHEET_3D);
    let sheet = h.state().session.model.sheets()[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    h.state_mut().open_export(Some("pdf"));
    h.step();
    wait_for_preview(&mut h);
    let loaded = preview_pictures(&h, &pictures);
    let (id, image) = loaded.last().expect("the preview uploaded the sheet's picture");
    assert!(image.resolution()[0] > 0 && image.resolution()[1] > 0);
    assert!(image.pixels().iter().any(|p| p.a() == 255 && (p.r() < 250 || p.g() < 250 || p.b() < 250)), "the 3D view has drawn pixels");
    let meshes = preview_meshes(&h, *id);
    assert!(!meshes.is_empty(), "the preview draws the picture with its texture");
    assert!(meshes.iter().all(|(r, tint)| r.width() > 0.0 && r.height() > 0.0 && *tint == egui::Color32::WHITE));
}

#[test]
fn the_export_preview_shows_a_standalone_3d_view_as_a_picture() {
    // The project's own {3D}, made once its camera is set: one never made isn't a view to export.
    let script = format!("{BOX}\ncamera {{\"view\": \"{{3D}}\", \"eye\": [-6000, -9000, 6000], \"target\": [4000, 3000, 1500]}}");
    let (mut h, pictures) = export_harness(&script);
    h.state_mut().open_sheet(Sheet::View3D);
    h.run();
    h.state_mut().open_export(Some("pdf"));
    assert!(h.state().export_dialog.is_some(), "the standalone 3D view opens the export dialog");
    h.step();
    wait_for_preview(&mut h);
    let loaded = preview_pictures(&h, &pictures);
    let (id, _) = loaded.last().expect("the preview uploaded the 3D view's picture");
    assert!(!preview_meshes(&h, *id).is_empty());
}

#[test]
fn the_export_preview_keeps_pictures_between_frames_and_reloads_them_for_the_setup() {
    let (mut h, pictures) = export_harness(SHEET_3D);
    let sheet = h.state().session.model.sheets()[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    h.state_mut().open_export(Some("pdf"));
    h.step();
    wait_for_preview(&mut h);
    let first = preview_pictures(&h, &pictures).last().cloned().expect("the picture was uploaded");
    let uploads = pictures.0.lock().unwrap().len();
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(pictures.0.lock().unwrap().len(), uploads, "an unchanged preview uploads no texture again");
    assert!(!preview_meshes(&h, first.0).is_empty());
    // Greyscale reloads the picture from the styled drawing.
    pick(&mut h, Role::RadioButton, "Greyscale");
    let grey = preview_pictures(&h, &pictures).last().cloned().expect("the grey picture was uploaded");
    assert_ne!(grey.0, first.0, "the colour texture was replaced");
    assert!(grey.1.pixels().iter().all(|p| p.r() == p.g() && p.g() == p.b()), "every grey pixel has r == g == b");
    assert!(preview_meshes(&h, first.0).is_empty(), "the old texture is no longer drawn");
    assert!(!preview_meshes(&h, grey.0).is_empty());
    // A model change rebuilds the drawing and uploads the new picture.
    h.state_mut()
        .session
        .execute("wall", &json!({"points": [[-12000,-12000],[-4000,-12000],[-4000,-4000],[-12000,-4000]], "closed": true}))
        .unwrap();
    h.step();
    wait_for_preview(&mut h);
    let changed = preview_pictures(&h, &pictures).last().cloned().expect("the changed picture was uploaded");
    assert_ne!(changed.0, grey.0, "model changes reload the texture");
    assert!(changed.1.resolution() != grey.1.resolution() || changed.1.pixels() != grey.1.pixels(), "the picture follows the edited model");
    assert!(!preview_meshes(&h, changed.0).is_empty());
    // Closing the dialog releases the textures.
    h.state_mut().export_dialog = None;
    h.run();
    assert!(preview_pictures(&h, &pictures).is_empty(), "the textures are released with the dialog");
}

/// A picture placed on a sheet holds no pixels of its own until something asks for them, and its painter crops the whole of it.
#[test]
fn the_export_preview_shows_a_placed_picture_whole_and_grey_as_the_file_will_be() {
    let (mut h, pictures) = export_harness("sheet {\"name\": \"Site\"}");
    let sheet = h.state().session.model.sheets()[0];
    let red = [220, 20, 20, 255].repeat(96 * 48);
    let data = bimcraft_core::photos::placed_pixels(96, 48, &red).unwrap();
    h.state_mut().session.execute("image", &json!({"data": data, "view": sheet, "at": [200, 150]})).unwrap();
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.run();
    h.state_mut().open_export(Some("pdf"));
    h.step();
    wait_for_preview(&mut h);
    let (id, image) = preview_pictures(&h, &pictures).last().cloned().expect("the picture was uploaded");
    assert_eq!(image.resolution(), [96, 48], "all of it, at its own size");
    assert!(image.pixels().iter().all(|p| p.r() > 200 && p.g() < 40), "in its own colours");
    assert!(!preview_meshes(&h, id).is_empty());
    pick(&mut h, Role::RadioButton, "Greyscale");
    let (id, image) = preview_pictures(&h, &pictures).last().cloned().expect("the grey picture was uploaded");
    assert!(image.pixels().iter().all(|p| p.r() == p.g() && p.g() == p.b() && p.r() < 120), "grey, as the file prints it");
    assert!(!preview_meshes(&h, id).is_empty());
}

#[test]
fn a_cancelled_export_writes_nothing_more_and_says_so() {
    let mut h = app(SAMPLE);
    let dir = tempfile::tempdir().unwrap();
    let m = &h.state().session.model;
    let items = m
        .sheets()
        .into_iter()
        .chain(m.levels().into_iter().map(|(id, _)| id))
        .map(|id| bimcraft_core::export::Item { view: Some(m.guid(id)), format: "png".into() })
        .collect::<Vec<_>>();
    assert!(items.len() > 1);
    let job = bimcraft_core::export::Job { items, folder: dir.path().to_path_buf(), ..Default::default() };
    let (open, gate) = std::sync::mpsc::channel();
    assert!(h.state_mut().start_export_after(job, Some(gate)));
    // While it runs the status bar shows it, with its Cancel. (A frame at a time: the window looks again while it runs.)
    h.step();
    h.get_by_label("Cancel Export").click();
    h.step();
    h.step();
    assert!(h.query_by_label("Cancelling…").is_some());
    open.send(()).unwrap();
    until(&mut h, |app| !app.exporting());
    h.run();
    let status = &h.state().status.text;
    assert!(status.starts_with("Export cancelled"), "{status}");
    let folder = dir.path().to_path_buf();
    assert_eq!(h.state().status.folders, vec![folder.clone()], "{status}");
    crate::platform::clear_opened_folders();
    click_status_text(&mut h, &folder.display().to_string());
    assert_eq!(crate::platform::opened_folders(), vec![folder]);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "nothing was written: it was stopped before the first");
}

#[test]
fn the_format_list_offers_what_the_view_can_be_written_as_and_a_model_format_writes_the_project() {
    let mut h = app(SAMPLE);
    h.state_mut().open_export(Some("dxf"));
    h.run();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().format, "dxf", "a plan is a line drawing");
    // A table format can't take a plan, so the dialog doesn't open on it but on one that can.
    h.state_mut().export_dialog = None;
    h.state_mut().open_export(Some("csv"));
    h.run();
    assert_ne!(h.state().export_dialog.as_ref().unwrap().format, "csv");
    // IFC from a plan is the whole project.
    h.state_mut().export_dialog = None;
    h.state_mut().open_export(Some("ifc"));
    h.run();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().format, "ifc4");
    assert!(h.query_by_label_contains("The whole project").is_some());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("house.ifc");
    press(&mut h, "Export…");
    answer(&mut h, &file);
    until(&mut h, |app| !app.exporting());
    assert!(std::fs::read_to_string(&file).unwrap().contains("FILE_SCHEMA(('IFC4'))"));
}

#[test]
fn a_custom_region_is_drawn_in_the_plan_while_the_dialog_steps_aside_and_the_export_holds_only_it() {
    let mut h = app(SAMPLE);
    h.state_mut().open_export(Some("dxf"));
    h.run();
    // A CAD drawing takes the colour setting too, though it has no pages.
    assert!(h.query_by_label("Greyscale").is_some());
    pick(&mut h, Role::RadioButton, "Custom region");
    assert!(h.query_by_label("No region drawn yet").is_some());
    press(&mut h, "Draw region…");
    assert!(h.state().export_dialog.as_ref().is_some_and(|d| d.picking), "the dialog steps aside");
    assert!(h.query_by_label("Export…").is_none());
    assert!(matches!(h.state().tool, Tool::ExportRegion(None)));
    // Two corners, opposite: the second brings the dialog back with them.
    click(&mut h, P2(-500.0, 2500.0));
    assert!(matches!(h.state().tool, Tool::ExportRegion(Some(_))));
    click(&mut h, P2(6200.0, 7800.0));
    let d = h.state().export_dialog.as_ref().expect("the dialog is back");
    assert!(!d.picking && d.custom);
    let r = d.region().expect("the region drawn");
    // Where the clicks were, give or take the snap.
    for (got, want) in r.iter().zip([-500.0, 2500.0, 6200.0, 7800.0]) {
        assert!((got - want).abs() < 300.0, "{r:?}");
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("kitchen.dxf");
    press(&mut h, "Export…");
    answer(&mut h, &file);
    until(&mut h, |app| !app.exporting());
    let dxf = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}: {}", h.state().status.text));
    // Its extents are the region's, in the model's millimetres.
    let after = |key: &str| -> f64 {
        let at = dxf.find(key).unwrap();
        dxf[at..].lines().nth(2).unwrap().trim().parse().unwrap()
    };
    assert!(after("$EXTMIN") >= r[0] - 1.0 && after("$EXTMAX") <= r[2] + 1.0, "{} to {}", after("$EXTMIN"), after("$EXTMAX"));
    // Esc while drawing brings the dialog back as it was.
    h.state_mut().open_export(Some("pdf"));
    h.run();
    pick(&mut h, Role::RadioButton, "Custom region");
    press(&mut h, "Draw region…");
    key(&mut h, Key::Escape);
    h.run();
    assert!(h.query_by_label("Export…").is_some(), "back, the region still to draw");
    assert!(!h.state().export_dialog.as_ref().unwrap().picking);
}

#[test]
fn a_printer_prints_the_pdf_the_page_setup_makes_and_the_status_says_where_it_went() {
    let mut h = app(SAMPLE);
    let spooler = Arc::new(crate::export::print::Fake { names: vec!["Office".into(), "Plotter".into()], ..Default::default() });
    h.state_mut().spooler = spooler.clone();
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    until(&mut h, |app| app.export_dialog.as_ref().is_some_and(|d| d.printers_found() && d.preview_ready()));
    // The printers are listed under the file.
    h.get_all_by_role(Role::ComboBox).find(|n| n.value().as_deref() == Some("File")).expect("the destination").click_accesskit();
    h.run();
    assert!(h.query_by_label("Plotter").is_some());
    h.get_by_label("Office").click();
    h.run();
    let d = h.state().export_dialog.as_ref().unwrap();
    assert_eq!(d.destination, crate::export::Destination::Printer("Office".into()));
    assert_eq!(d.format, "pdf", "a printer prints PDF");
    h.state_mut().export_dialog.as_mut().unwrap().copies = 2;
    h.state_mut().export_dialog.as_mut().unwrap().options.page.paper = Some("A4".into());
    h.state_mut().export_dialog.as_mut().unwrap().options.page.scale = bimcraft_core::export::page::Scale::Fit;
    // One frame takes the click and starts the print; `until` waits for it.
    h.get_by_label("Print").click();
    h.step();
    assert!(h.state().export_dialog.is_none(), "Print asks for no file");
    until(&mut h, |app| !app.exporting());
    let jobs = spooler.jobs.lock().unwrap().clone();
    assert_eq!(jobs.len(), 1, "{}", h.state().status.text);
    let (printer, copies, media, head) = &jobs[0];
    assert_eq!((printer.as_str(), *copies, media.as_deref()), ("Office", 2, Some("A4")));
    assert!(head.starts_with(b"%PDF"));
    assert_eq!(h.state().status.text, "Sent to Office.");
    assert!(h.state().status.folders.is_empty(), "the temporary folder removed after printing is no link");
}

#[test]
fn an_export_error_that_names_the_job_folder_links_it_and_one_without_it_does_not() {
    let mut h = app(SAMPLE);
    let dir = tempfile::tempdir().unwrap();
    // A file where the job's folder should be: making the folder fails and the error names it.
    let blocked = dir.path().join("blocked");
    std::fs::write(&blocked, b"not a folder").unwrap();
    let item = bimcraft_core::export::Item { view: None, format: "pdf".into() };
    let job = bimcraft_core::export::Job { items: vec![item], folder: blocked.clone(), ..Default::default() };
    assert!(h.state_mut().start_export(job));
    until(&mut h, |app| !app.exporting());
    let status = h.state().status.clone();
    assert!(status.error);
    assert!(status.text.starts_with("Couldn't export:"), "{}", status.text);
    assert!(status.text.contains(&blocked.display().to_string()), "{}", status.text);
    assert_eq!(status.folders, vec![blocked]);
    // An error that names no folder gets no link.
    let job = bimcraft_core::export::Job { items: Vec::new(), folder: dir.path().to_path_buf(), ..Default::default() };
    assert!(h.state_mut().start_export(job));
    until(&mut h, |app| !app.exporting());
    let status = h.state().status.clone();
    assert!(status.error);
    assert!(status.text.starts_with("Couldn't export:"), "{}", status.text);
    assert!(status.folders.is_empty(), "{}", status.text);
}

#[test]
fn a_pdf_can_be_an_archive_with_cut_marks_and_the_dialog_says_so() {
    let mut h = app_tall(SAMPLE);
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    until(&mut h, |app| app.export_dialog.as_ref().is_some_and(|d| d.preview_ready()));
    // One page: cut marks are for a drawing across several.
    assert!(h.get_by_label("Draw cut marks").accesskit_node().is_disabled());
    {
        let d = h.state_mut().export_dialog.as_mut().unwrap();
        d.options.page.paper = Some("A4".into());
        d.options.page.scale = bimcraft_core::export::page::Scale::Custom(20.0);
        d.options.page.margin = 10.0;
        d.options.pdf.archive = bimcraft_core::pdf::Archive::A2b;
    }
    h.run();
    pick(&mut h, Role::CheckBox, "Draw cut marks");
    assert!(h.state().export_dialog.as_ref().unwrap().options.pdf.cut_marks);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("archive.pdf");
    press(&mut h, "Export…");
    answer(&mut h, &file);
    until(&mut h, |app| !app.exporting());
    let pdf = std::fs::read(&file).unwrap_or_else(|e| panic!("{e}: {}", h.state().status.text));
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("<pdfaid:part>2</pdfaid:part>") && text.contains("<pdfaid:conformance>B</pdfaid:conformance>"));
    assert!(text.matches("/Type/Page/").count() > 1, "tiled at 1 : 20");
}

#[test]
fn pdf_creator_and_producer_can_be_set_omitted_and_reset_in_the_dialog() {
    let mut h = app(SAMPLE);
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    press(&mut h, "PDF Settings…");
    h.get_by_role_and_label(Role::TextInput, "Creator");
    assert!(h.state().export_dialog.as_ref().unwrap().options.pdf.creator.is_none());
    h.get_by_role_and_label(Role::CheckBox, "Default Creator").click();
    h.run();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().options.pdf.creator.as_deref(), Some(""));
    h.get_by_role_and_label(Role::TextInput, "Creator").focus();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "Creator").type_text("Drawing tool");
    h.run();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().options.pdf.creator.as_deref(), Some("Drawing tool"));
    h.get_by_role_and_label(Role::CheckBox, "Default Producer").click();
    h.run();
    assert_eq!(h.state().export_dialog.as_ref().unwrap().options.pdf.producer.as_deref(), Some(""));
    h.get_by_role_and_label(Role::CheckBox, "Default Creator").click();
    h.run();
    assert!(h.state().export_dialog.as_ref().unwrap().options.pdf.creator.is_none());
    assert_eq!(h.state().export_dialog.as_ref().unwrap().options.pdf.producer.as_deref(), Some(""));
}

#[test]
fn vector_projected_edges_are_opt_in_and_the_preview_follows_pdf_content() {
    use bimcraft_core::render::Prim;
    use egui::accesskit::Toggled;

    let mut h = app(r#"
        roof {"extrusion":{"line":[[0,0],[8000,0]],"profile":[[-500,0],[3000,2000],[8500,0]],"from":0,"to":2700}}
        object_styles {"categories":{"roof":{"projection":12}}}
        section {"name":"Bay","start":[-900,-1000],"end":[8900,-1000]}
        sheet {"name":"Views","title_block":"none"}
        place {"sheet":"A101","view":"Bay","at":[120,150],"scale":50}
    "#);
    let sheet = h.state().session.model.sheets()[0];
    h.state_mut().open_sheet(Sheet::Paper(sheet));
    h.state_mut().open_export(Some("pdf"));
    h.run();
    let label = "Vector projected edges";
    let node = h.get_by_role_and_label(Role::CheckBox, label);
    assert_eq!(node.accesskit_node().toggled(), Some(Toggled::False));
    assert!(!node.accesskit_node().is_disabled());
    let traced = |app: &BimApp, want: bool| {
        app.export_dialog.as_ref().and_then(|d| d.preview_drawing()).is_some_and(|d| {
            // The roof's projection pen at 1 : 50 (0.59 mm), absent from the legacy picture.
            d.prims.iter().any(|p| matches!(p, Prim::Line { width, .. } if (*width - 2.95).abs() < 0.001)) == want
        })
    };
    until(&mut h, |app| traced(app, false));
    pick(&mut h, Role::CheckBox, label);
    until(&mut h, |app| traced(app, true));
    pick(&mut h, Role::RadioButton, "Raster");
    assert!(h.get_by_role_and_label(Role::CheckBox, label).accesskit_node().is_disabled());
    until(&mut h, |app| traced(app, false));
    pick(&mut h, Role::RadioButton, "Vector");
    until(&mut h, |app| traced(app, true));
    pick(&mut h, Role::CheckBox, label);
    until(&mut h, |app| traced(app, false));

    pick(&mut h, Role::CheckBox, label);
    let page = h.state().export_dialog.as_ref().unwrap().options.page.clone();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dialog.pdf");
    press(&mut h, "Export…");
    answer(&mut h, &path);
    until(&mut h, |app| !app.exporting());
    let pdf = std::fs::read(path).unwrap();
    let path = dir.path().join("command.pdf");
    h.state_mut()
        .session
        .execute("export", &json!({"path": path, "format": "pdf", "view": "A101", "page": page, "pdf": {"vector_projected_edges": true}}))
        .unwrap();
    assert!(pdf == std::fs::read(path).unwrap(), "the dialog and the command should write the same traced PDF");
    h.state_mut().open_export(Some("pdf"));
    h.run();
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, label).accesskit_node().toggled(), Some(Toggled::False));
}

/// The Export and PDF Settings forms in both profiles and three looks, saved only when BIMCRAFT_PDF_DUMP names a folder.
#[test]
fn pdf_settings_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_PDF_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for profile in crate::style::Profile::ALL {
        for (dark, light_canvas, look) in [(false, false, "light"), (true, false, "dark"), (true, true, "dark-light-canvas")] {
            let mut h = if profile == crate::style::Profile::Rev { app(SAMPLE) } else { bimcraft(SAMPLE) };
            h.ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            h.state_mut().light_canvas = light_canvas;
            h.key_press_modifiers(Modifiers::COMMAND, Key::P);
            h.run();
            until(&mut h, |app| app.export_dialog.as_ref().is_some_and(|d| d.preview_ready()));
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("export-{profile:?}-{look}.png"))).unwrap();
            press(&mut h, "PDF Settings…");
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("pdf-{profile:?}-{look}.png"))).unwrap();
        }
    }
}
