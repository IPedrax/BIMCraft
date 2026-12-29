//! Site > Flat Contours, driven as a user drives it: the sample drawing of `tools/contours/flat_contours.py`.

use super::*;
use crate::site::flat::Holds;
use bimcraft_core::geom::P2;
use bimcraft_core::site::flat::By;

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/tests/files/flat-contours.dxf");
const VALLEYS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/tests/files/flat-contours-valleys.dxf");

fn drawing() -> Harness<'static, BimApp> {
    let mut h = app(&format!("import_cad {}", json!({"path": SAMPLE, "position": "origin"})));
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Flat Contours");
    h
}

/// A click in the box's picture at a place in the project, metres.
fn click(h: &mut Harness<BimApp>, (x, y): (f64, f64)) {
    let b = h.state().site.flat.as_ref().unwrap();
    let d = (P2(x * 1000.0, y * 1000.0) - b.middle) * b.scale;
    let at = b.rect.center() + vec2(d.0 as f32, -d.1 as f32);
    h.hover_at(at);
    h.run();
    h.drag_at(at);
    h.run();
    h.drop_at(at);
    h.run();
}

fn found<'a>(h: &'a Harness<'_, BimApp>) -> &'a bimcraft_core::site::flat::Heights {
    &h.state().site.flat.as_ref().unwrap().found
}

#[test]
fn a_drawing_with_its_heights_written_makes_ground_at_one_click() {
    let mut h = drawing();
    {
        let b = h.state().site.flat.as_ref().expect("the box, on the only drawing");
        let of = |n: &str| b.asked.layers.iter().find(|(l, _)| l == n).map(|(_, h)| *h);
        assert_eq!(of("TOPO-CONTOUR-MAJOR"), Some(Holds::Main));
        assert_eq!(of("TOPO-CONTOUR-MINOR"), Some(Holds::Between));
        assert_eq!(of("SHEET-FRAME"), Some(Holds::Other));
        assert_eq!(of("TOPO-CONTOUR-TEXT"), None, "a layer with no lines is not asked about");
        assert_eq!((b.asked.interval.as_str(), b.found.by, b.found.issues.len()), ("1000", By::Written, 0));
        assert!(!b.found.contours.is_empty() && b.found.contours.iter().all(|c| c.z.is_some()));
    }
    assert!(h.query_by_label("Turn Upside Down").is_none(), "the drawing says which way is up");
    type_into(&mut h, "Height at Project Zero", "100000");
    press(&mut h, "Make Toposolid");
    assert!(h.state().site.flat.is_none());
    let ground = ids(&h, "toposolid");
    assert_eq!((ground.len(), &h.state().selection), (1, &ground));
    let z = bimcraft_core::site::ground::Ground::of(&h.state().session.model, None).height(P2(60000.0, 75000.0)).unwrap();
    assert!((z - 7280.0).abs() < 700.0, "{z}");
}

#[test]
fn with_no_heights_written_the_lowest_or_two_contours_are_told() {
    let folder = std::env::temp_dir().join(format!("bimcraft-flat-ui-{}.dxf", std::process::id()));
    // The same drawing with its heights' lettering left out.
    // Windows checks the file out with its own line ends.
    let written = std::fs::read_to_string(SAMPLE).unwrap().replace("\r\n", "\n");
    assert!(written.contains("\nTEXT\n"), "the drawing has lettering to leave out");
    std::fs::write(&folder, written.replace("\nTEXT\n", "\nPOINT\n")).unwrap();
    let mut h = app(&format!("import_cad {}", json!({"path": folder, "position": "origin"})));
    std::fs::remove_file(&folder).unwrap();
    press(&mut h, "Site");
    press(&mut h, "Flat Contours");
    assert_eq!((found(&h).by, found(&h).guessed, found(&h).interval), (By::Lowest, true, 1000.0));
    type_into(&mut h, "Lowest contour at", "100000");
    let (lo, hi) = found(&h).range().unwrap();
    assert_eq!(lo, 100000.0);
    let first = found(&h).contours[0].z.unwrap();
    press(&mut h, "Turn Upside Down");
    assert_eq!(found(&h).contours[0].z, Some(lo + hi - first));
    // The hill's top contour and the hollow's bottom, on contours the picture shows them at.
    let place = |h: &Harness<BimApp>, inside: (f64, f64)| {
        let to = P2(inside.0 * 1000.0, inside.1 * 1000.0);
        let all = found(h).contours.iter().flat_map(|c| &c.points);
        let p = *all.min_by(|a, b| a.dist(to).total_cmp(&b.dist(to))).unwrap();
        (p.0 / 1000.0, p.1 / 1000.0)
    };
    for (n, (inside, z)) in [((105.0, 75.0), "119000"), ((42.0, 34.0), "100000")].into_iter().enumerate() {
        let at = place(&h, inside);
        click(&mut h, at);
        assert_eq!(h.state().site.flat.as_ref().unwrap().asked.known.len(), n + 1);
        h.state_mut().site.flat.as_mut().unwrap().asked.known[n].z = z.into();
        h.run();
    }
    assert_eq!(
        (found(&h).by, found(&h).guessed, found(&h).range(), found(&h).issues.len()),
        (By::Known, false, Some((100000.0, 119000.0)), 0)
    );
}

#[test]
fn create_from_import_leads_to_flat_contours() {
    let mut h = app(&format!("import_cad {}", json!({"path": SAMPLE, "position": "origin"})));
    press(&mut h, "Site");
    press(&mut h, "Create from Import");
    press(&mut h, "Its contours are flat? Give them heights…");
    assert!(h.state().site.flat.is_some() && h.query_by_label("Known heights").is_some());
    press(&mut h, "Cancel");
    assert!(h.state().site.flat.is_none());
}

#[test]
fn with_no_drawing_flat_contours_says_what_to_do() {
    let mut h = app("");
    press(&mut h, "Site");
    press(&mut h, "Flat Contours");
    assert!(h.state().site.flat.is_none());
    assert!(h.state().status.error && h.state().status.text.contains("Import CAD"));
}

#[test]
fn flat_contours_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    let drawing = std::env::var("BIMCRAFT_CONTOURS_DXF").unwrap_or(VALLEYS.into());
    for look in ["Light", "Dark", "Dark UI, Light Canvas", "DTG Light", "DTG Dark"] {
        let mut h = app(&format!("import_cad {}", json!({"path": drawing, "position": "center"})));
        press(&mut h, "View");
        press(&mut h, "Dark Mode");
        pick(&mut h, Role::RadioButton, look);
        press(&mut h, "Site");
        h.run();
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("flat-{tag}-{name}.png"))).unwrap();
        };
        press(&mut h, "Flat Contours");
        save(&mut h, "written");
        press(&mut h, "Make Toposolid");
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        save(&mut h, "3d");
    }
}
