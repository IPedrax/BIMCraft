//! Site > Flat Contours, driven as a user drives it: the sample drawing of `tools/contours/flat_contours.py`.

use super::*;
use crate::site::flat::Holds;
use bimcraft_core::geom::P2;

const SAMPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../core/tests/files/flat-contours.dxf");

fn drawing() -> Harness<'static, BimApp> {
    let mut h = app(&format!("import_cad {}", json!({"path": SAMPLE, "position": "origin"})));
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Flat Contours");
    h
}

/// A line dragged in the box's picture, from one place in the project to another, in metres.
fn across(h: &mut Harness<BimApp>, from: (f64, f64), to: (f64, f64)) {
    let at = |h: &Harness<BimApp>, (x, y): (f64, f64)| {
        let b = h.state().site.flat.as_ref().unwrap();
        let d = (P2(x * 1000.0, y * 1000.0) - b.middle) * b.scale;
        b.rect.center() + vec2(d.0 as f32, -d.1 as f32)
    };
    let (a, z) = (at(h, from), at(h, to));
    h.hover_at(a);
    h.run();
    h.drag_at(a);
    h.run();
    h.hover_at(a + (z - a) * 0.5);
    h.run();
    h.hover_at(z);
    h.run();
    h.drop_at(z);
    h.run();
}

#[test]
fn a_line_dragged_across_flat_contours_makes_ground_of_them() {
    let mut h = drawing();
    {
        let b = h.state().site.flat.as_ref().expect("the box, on the only drawing");
        let of = |n: &str| b.asked.layers.iter().find(|(l, _)| l == n).map(|(_, h)| *h);
        assert_eq!(of("TOPO-CONTOUR-MAJOR"), Some(Holds::Main));
        assert_eq!(of("TOPO-CONTOUR-MINOR"), Some(Holds::Between));
        assert_eq!(of("SHEET-FRAME"), Some(Holds::Other));
        assert_eq!(of("TOPO-CONTOUR-TEXT"), None, "a layer with no lines is not asked about");
        assert!(!b.found.contours.is_empty() && b.found.contours.iter().all(|c| c.z.is_none()));
    }
    across(&mut h, (0.0, 75.0), (105.5, 75.0));
    type_into(&mut h, "Starts at", "104000");
    // A metre too high: the main contours say so, and one click puts it right.
    assert_eq!(h.state().site.flat.as_ref().unwrap().found.shift, Some(-1000.0));
    press(&mut h, "Move Every Start by -1000 mm");
    {
        let b = h.state().site.flat.as_ref().unwrap();
        assert_eq!((b.asked.lines[0].start.as_str(), b.found.shift, b.found.issues.len()), ("103000", None, 0));
    }
    // A second line from a contour the first gave a height starts at that height.
    across(&mut h, (20.0, 75.0), (45.0, 35.0));
    let start = h.state().site.flat.as_ref().unwrap().asked.lines[1].start.clone();
    assert_eq!(start, "104000");
    h.state_mut().site.flat.as_mut().unwrap().asked.lines[1].falls = true;
    type_into(&mut h, "Height at Project Zero", "100000");
    press(&mut h, "Make Toposolid");
    assert!(h.state().site.flat.is_none());
    let ground = ids(&h, "toposolid");
    assert_eq!((ground.len(), &h.state().selection), (1, &ground));
    let z = bimcraft_core::site::ground::Ground::of(&h.state().session.model, None).height(P2(60000.0, 75000.0)).unwrap();
    assert!((z - 7280.0).abs() < 700.0, "{z}");
}

#[test]
fn create_from_import_leads_to_flat_contours() {
    let mut h = app(&format!("import_cad {}", json!({"path": SAMPLE, "position": "origin"})));
    press(&mut h, "Site");
    press(&mut h, "Create from Import");
    press(&mut h, "Its contours are flat? Give them heights…");
    assert!(h.state().site.flat.is_some() && h.query_by_label("Lines across").is_some());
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
    for look in ["Light", "Dark", "Dark UI, Light Canvas", "DTG Light", "DTG Dark"] {
        let mut h = app(&format!("import_cad {}", json!({"path": SAMPLE, "position": "origin"})));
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
        save(&mut h, "none");
        across(&mut h, (0.0, 75.0), (105.5, 75.0));
        type_into(&mut h, "Starts at", "104000");
        save(&mut h, "off");
        press(&mut h, "Move Every Start by -1000 mm");
        across(&mut h, (20.0, 75.0), (45.0, 35.0));
        h.state_mut().site.flat.as_mut().unwrap().asked.lines[1].falls = true;
        across(&mut h, (105.0, 75.0), (155.0, 5.0));
        h.state_mut().site.flat.as_mut().unwrap().asked.lines[2].falls = true;
        h.run();
        save(&mut h, "set");
        type_into(&mut h, "Height at Project Zero", "100000");
        press(&mut h, "Make Toposolid");
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        save(&mut h, "3d");
    }
}
