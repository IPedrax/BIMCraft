//! Toposurfaces in the window: Import Toposurface > From LandXML and its box, Create Toposolid on one selected, and what
//! a toposurface is not offered.

use super::*;

/// A LandXML file of two surfaces, written where a test may read it: its path.
fn landxml(name: &str) -> String {
    let surface = |name: &str, up: f64| {
        format!(
            "<Surface name=\"{name}\"><Definition surfType=\"TIN\"><Pnts>\
             <P id=\"1\">0 0 {a}</P><P id=\"2\">0 20 {a}</P><P id=\"3\">10 20 {a}</P><P id=\"4\">10 0 {a}</P><P id=\"5\">5 10 {b}</P>\
             </Pnts><Faces><F>1 2 5</F><F>2 3 5</F><F>3 4 5</F><F>4 1 5</F></Faces></Definition></Surface>",
            a = up,
            b = up + 3.0
        )
    };
    let text = format!(
        "<?xml version=\"1.0\"?><LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" version=\"1.2\">\
         <Units><Metric linearUnit=\"meter\" areaUnit=\"squareMeter\" volumeUnit=\"cubicMeter\"/></Units>\
         <CoordinateSystem name=\"Local grid\" epsgCode=\"31983\"/>\
         <Alignments><Alignment name=\"Road\" length=\"10\" staStart=\"0\"><CoordGeom/></Alignment></Alignments>\
         <Surfaces>{}{}</Surfaces></LandXML>",
        surface("Existing", 100.0),
        surface("Proposed", 101.0)
    );
    let path = std::env::temp_dir().join(format!("bimcraft-ui-landxml-{}-{name}.xml", std::process::id()));
    std::fs::write(&path, text).unwrap();
    path.display().to_string()
}

fn surfaces(h: &Harness<BimApp>) -> Vec<(Id, bimcraft_core::site::toposurface::Toposurface)> {
    h.state().session.model.toposurfaces().map(|(id, t)| (id, t.clone())).collect()
}

#[test]
fn import_toposurface_from_landxml_lists_its_surfaces_and_brings_in_the_ticked_ones() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Import Toposurface");
    press(&mut h, "From LandXML…");
    assert!(h.state().landxml_box_open());
    assert!(h.query_by_label("Import LandXML").is_some());
    // OK with no file says so, in the box.
    press(&mut h, "OK");
    assert!(h.state().landxml_box_open());
    assert_eq!(h.state().landxml_listed().1.as_deref(), Some("Choose the LandXML file."));
    // The file chosen: its surfaces listed with what they hold, both ticked, and what the file says of itself.
    let path = landxml("two");
    h.state_mut().set_landxml_path(&path);
    h.run();
    let (rows, error) = h.state().landxml_listed();
    assert_eq!(error, None);
    assert_eq!(
        rows,
        vec![("Existing".to_string(), "5 points, 4 faces".to_string()), ("Proposed".to_string(), "5 points, 4 faces".to_string())]
    );
    assert!(h.query_by_label("Units: meter").is_some());
    assert!(h.query_by_label("Coordinate system: Local grid (EPSG:31983)").is_some());
    assert!(h.query_by_label("Not read: 1 Alignment").is_some());
    // Proposed unticked: only Existing comes in, a toposurface, selected, in one undo step.
    pick(&mut h, Role::CheckBox, "Proposed");
    let steps = h.state().session.history().len();
    press(&mut h, "OK");
    assert!(!h.state().landxml_box_open(), "{:?}", h.state().landxml_listed());
    let made = surfaces(&h);
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(made[0].1.name, "Existing");
    assert_eq!(made[0].1.source, "landxml:Existing");
    assert_eq!(made[0].1.triangles.len(), 4);
    assert_eq!(h.state().selection, vec![made[0].0]);
    assert_eq!(h.state().session.history().len(), steps + 1);
    assert!(
        h.state().status.text.contains("Imported 1 surfaces from LandXML") && h.state().status.text.contains("1 Alignment"),
        "{}",
        h.state().status.text
    );
    // Centered: its middle on the origin, its lowest point on the level.
    assert_eq!(made[0].1.extent(), [P2(-10000.0, -5000.0), P2(10000.0, 5000.0)]);
    assert_eq!(made[0].1.range(), (0.0, 3000.0));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn import_landxml_as_a_toposolid_and_a_file_that_is_none_is_refused_in_the_box() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    press(&mut h, "Import Toposurface");
    press(&mut h, "From LandXML…");
    // A file that is no LandXML: said in the box, nothing listed.
    let bad = std::env::temp_dir().join(format!("bimcraft-ui-landxml-{}-bad.xml", std::process::id()));
    std::fs::write(&bad, "<gml/>").unwrap();
    h.state_mut().set_landxml_path(&bad.display().to_string());
    h.run();
    let (rows, error) = h.state().landxml_listed();
    assert!(rows.is_empty());
    assert!(error.is_some_and(|e| e.contains("not a LandXML file")));
    let _ = std::fs::remove_file(&bad);
    // A real one, as toposolids: ground to edit, no toposurface kept.
    let path = landxml("solid");
    h.state_mut().set_landxml_path(&path);
    h.run();
    pick(&mut h, Role::RadioButton, "Toposolid: ground to edit");
    press(&mut h, "OK");
    assert!(!h.state().landxml_box_open(), "{:?}", h.state().landxml_listed());
    assert!(surfaces(&h).is_empty());
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 2, "{}", h.state().status.text);
    assert_eq!(h.state().selection, made);
    let _ = std::fs::remove_file(&path);
}

/// The app with a toposurface, a tent 10 m square, selected.
fn on_surface() -> (Harness<'static, BimApp>, Id) {
    let points = json!([[0, 0, 0], [10000, 0, 0], [10000, 10000, 0], [0, 10000, 0], [5000, 5000, 2000]]);
    let triangles = json!([[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]);
    let mut h = app(&format!("toposurface {}", json!({"points": points, "triangles": triangles, "source": "landxml:EG", "name": "EG"})));
    let id = surfaces(&h)[0].0;
    h.state_mut().selection = vec![id];
    h.run();
    (h, id)
}

#[test]
fn a_toposurface_selected_offers_create_toposolid_and_no_shape_editing() {
    let (mut h, surface) = on_surface();
    press(&mut h, "Modify | Toposurfaces");
    // It is not edited: no shape tools, no boundary to edit, nothing to split.
    for tool in ["Modify Sub Elements", "Add Point", "Edit Boundary", "Split Toposolid"] {
        assert!(h.query_by_label(tool).is_none(), "{tool} is offered on a toposurface");
    }
    let steps = h.state().session.history().len();
    press(&mut h, "Create Toposolid");
    let made = ids(&h, "toposolid");
    assert_eq!(made.len(), 1, "{}", h.state().status.text);
    assert_eq!(h.state().selection, made, "the ground made is selected");
    assert_eq!(h.state().session.history().len(), steps + 1);
    // The toposurface is still there, as it came.
    assert_eq!(surfaces(&h).len(), 1);
    assert_eq!(surfaces(&h)[0].0, surface);
    let ground = match h.state().session.model.elements.get(made[0]) {
        Some(Element::Toposolid(t)) => t.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(ground.boundary.len(), 4);
    assert!(ground.shape.points.iter().any(|p| p.at == P2(5000.0, 5000.0) && (p.z - 2000.0).abs() < 1e-6));
}

#[test]
fn properties_show_a_toposurface_and_change_what_shows_it() {
    let (mut h, surface) = on_surface();
    // What it is: its area, how many points and triangles, where it came from.
    for label in ["Points", "Triangles", "Source", "Contour Interval", "Smooth Shading", "Area"] {
        assert!(h.query_by_label(label).is_some(), "Properties has no {label}");
    }
    type_into(&mut h, "Contour Interval", "250");
    key(&mut h, Key::Enter);
    let t = surfaces(&h)[0].1.clone();
    assert_eq!(t.interval, 250.0, "{}", h.state().status.text);
    assert_eq!(surfaces(&h)[0].0, surface);
    assert_eq!(t.points.len(), 5);
}

/// The Site tab with a toposurface, in the three looks, written to `BIMCRAFT_SITE_DUMP` when it is set (nothing
/// otherwise): the ribbon and the plan's contours, Modify | Toposurfaces with Properties, and the Import LandXML box
/// with a file's surfaces listed.
#[test]
fn toposurface_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let path = landxml("shots");
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let (mut h, id) = on_surface();
        h.state_mut().run("modify", json!({"id": id, "interval": 100})).unwrap();
        let level = h.state().session.model.levels()[0].0;
        h.state_mut().run("modify", json!({"id": level, "view_range": {"cut": 5000, "top": 6000}})).unwrap();
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        h.state_mut().selection = vec![id];
        press(&mut h, "Site");
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("toposurface-{tag}-{name}.png"))).unwrap();
        };
        save(&mut h, "site");
        press(&mut h, "Modify | Toposurfaces");
        save(&mut h, "modify");
        press(&mut h, "Site");
        press(&mut h, "Import Toposurface");
        press(&mut h, "From LandXML…");
        h.state_mut().set_landxml_path(&path);
        h.run();
        save(&mut h, "landxml");
        press(&mut h, "Cancel");
    }
    let _ = std::fs::remove_file(&path);
}
