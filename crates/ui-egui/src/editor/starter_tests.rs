//! The hosted starter as a family document, compared with the independently scripted F10 window.
use super::*;
use bimcraft_core::family::{Cuts, DATUMS, DimRef};

fn plane<'a>(family: &'a Family, name: &str) -> &'a RefPlane {
    family.planes.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("missing {name}"))
}

fn check_types(editor: &FamilyEditor, mut family: Family, default_height: f64) {
    assert_eq!(family.types.keys().map(String::as_str).collect::<Vec<_>>(), ["900"]);
    assert_eq!(family.forms.len(), 4);
    assert!(family.forms[..3].iter().all(|form| !form.void));
    let void = &family.forms[3];
    assert!(void.void);
    assert_eq!((void.host, void.cuts()), (PlaneRef::Plane(CENTER_FRONT_BACK), Cuts::Host));

    for (name, width, height) in [("1200 x 1500", 1200., 1500.), ("600 x 600", 600., 600.)] {
        family.types.insert(name.into(), [("Width".into(), json!(width)), ("Height".into(), json!(height))].into());
    }
    family.check(&|_| true).unwrap();
    editor.scratch(&Session::new().model, &family).unwrap();
    for (name, width, height) in [("900", 900., default_height), ("1200 x 1500", 1200., 1500.), ("600 x 600", 600., 600.)] {
        for depth in [100., 300.] {
            let values = family.values_in(name, &BTreeMap::new(), depth).unwrap();
            let flexed = family.flexed(&values).unwrap();
            assert_eq!(
                [plane(&flexed, "Left").start[0], plane(&flexed, "Right").start[0], plane(&flexed, "Head").start[2]],
                [-width / 2., width / 2., height],
                "{name}"
            );
            if family.category == Category::Window {
                assert_eq!(plane(&flexed, "Sill").start[2], 0.);
            }
            let corners = [[-width / 2., 0.], [width / 2., 0.], [width / 2., height], [-width / 2., height]];
            assert_eq!(flexed.forms[3].corners().unwrap(), corners.map(|corner| corner.map(Expr::Number)), "{name}");
            let cuts = family.host_voids(&values).unwrap();
            assert_eq!(cuts.len(), 1);
            let extent = |fold: fn(f64, f64) -> f64, initial| cuts[0].iter().flatten().map(|p| p[1]).fold(initial, fold);
            let face = depth / 2.;
            assert_eq!([extent(f64::min, f64::INFINITY), extent(f64::max, f64::NEG_INFINITY)], [-face - 100., face + 100.], "{name}");
            let solids: Vec<_> = family.shapes(&values).into_iter().filter(|s| !s.void).map(|s| [s.min[1], s.max[1]]).collect();
            assert_eq!(solids, [[-face, face], [-face, face], [-20., 20.]], "two jambs and the centre panel of {name}");
        }
    }
}

#[test]
fn the_window_starter_is_the_exit_tests_window_without_its_frame() {
    let mut session = Session::new();
    session.script(include_str!("../../../../ci/family-window.txt")).unwrap();
    let exit = &session.model.families["Exit Window"];
    let editor = FamilyEditor::blank(Category::Window);
    let starter = editor.family().unwrap();
    assert_eq!(starter.planes.iter().filter(|p| !p.datum()).count(), 4);
    for name in ["Left", "Right", "Head", "Sill"] {
        let (got, expected) = (plane(&starter, name), plane(exit, name));
        assert_eq!((got.start, got.end, got.up), (expected.start, expected.end, expected.up), "{name}");
    }

    let frame = exit.forms.iter().find(|f| !f.void).unwrap();
    let original = exit.forms.iter().find(|f| f.void).unwrap();
    let void = starter.forms.iter().find(|f| f.void).unwrap();
    assert_eq!((&original.from, &original.to), (&Expr::Number(-300.), &Expr::Number(300.)), "the F10 cutter has its own fixed depth");
    assert_eq!(void.corners().unwrap(), original.corners().unwrap());
    assert_eq!(void.sketch.len(), 4);
    for (got, expected) in void.sketch.iter().zip(&original.sketch) {
        assert_eq!(got.curve, expected.curve);
    }
    let remap = |r: &DimRef| match *r {
        DimRef::Plane(g) if DATUMS.contains(&g) => *r,
        DimRef::Plane(g) => {
            let source = exit.planes.iter().find(|p| p.guid == g).unwrap();
            DimRef::Plane(plane(&starter, &source.name).guid)
        }
        DimRef::Sketch(form, line) if form == original.guid => {
            let i = original.sketch.iter().position(|l| l.guid == line).unwrap();
            DimRef::Sketch(void.guid, void.sketch[i].guid)
        }
        other => panic!("unexpected exit window reference {other:?}"),
    };
    let kept: Vec<_> =
        exit.dimensions.iter().filter(|d| !d.refs.iter().any(|r| matches!(r, DimRef::Sketch(g, _) if *g == frame.guid))).collect();
    assert_eq!((kept.len(), starter.dimensions.len()), (8, 8));
    for (expected, got) in kept.iter().zip(&starter.dimensions) {
        assert_eq!(got.refs, expected.refs.iter().map(remap).collect::<Vec<_>>());
        assert_eq!(
            (got.view, &got.label, got.equal, got.alignment, &got.locked),
            (expected.view, &expected.label, expected.equal, expected.alignment, &expected.locked)
        );
    }
    check_types(&editor, starter, 1200.);
}

#[test]
fn the_door_starter_locks_its_threshold_to_ref_level_and_flexes_its_opening() {
    let editor = FamilyEditor::blank(Category::Door);
    let door = editor.family().unwrap();
    assert_eq!(door.planes.iter().filter(|p| !p.datum()).count(), 3);
    assert!(door.planes.iter().all(|p| p.name != "Sill"));
    let (left, right, head) = (plane(&door, "Left").guid, plane(&door, "Right").guid, plane(&door, "Head").guid);
    let dims = &door.dimensions;
    assert_eq!(dims.len(), 7);
    assert_eq!(dims[0].label.as_deref(), Some("Width"));
    assert_eq!(dims[0].refs, [DimRef::Plane(left), DimRef::Plane(right)]);
    assert!(dims[1].equal);
    assert_eq!(dims[1].refs, [DimRef::Plane(left), DimRef::Plane(CENTER_LEFT_RIGHT), DimRef::Plane(right)]);
    assert_eq!(dims[2].label.as_deref(), Some("Height"));
    assert_eq!(dims[2].refs, [DimRef::Plane(REF_LEVEL), DimRef::Plane(head)]);
    let void = door.forms.iter().find(|f| f.void).unwrap();
    assert_eq!(void.sketch.len(), 4);
    for (line, reference) in void.sketch.iter().zip([REF_LEVEL, right, head, left]) {
        let refs = [DimRef::Plane(reference), DimRef::Sketch(void.guid, line.guid)];
        assert!(dims[3..].iter().any(|d| d.alignment && d.is_locked(0) && d.refs == refs), "missing lock {refs:?}");
    }
    check_types(&editor, door, 2100.);
}

#[test]
fn imperial_starters_keep_their_named_sizes_and_cut_openings_to_match() {
    use bimcraft_core::family::Val;
    use bimcraft_core::units::Units;

    let units = Units::FeetInches;
    let width = 36.0 * 25.4;
    for (category, height, sill) in [(Category::Door, 80.0 * 25.4, 0.0), (Category::Window, 48.0 * 25.4, width)] {
        let family = starter::hosted(category, units);
        let name = format!("{} x {}", units.with_unit(width), units.with_unit(height));
        assert_eq!(family.types.keys().collect::<Vec<_>>(), [&name]);
        family.check(&|_| true).unwrap();
        let values = family.values_in(&name, &BTreeMap::new(), 300.0).unwrap();
        assert_eq!(values["Sill Height"], Val::Number(sill));
        let shape = family.shapes(&values).into_iter().find(|s| s.void).unwrap();
        for (actual, expected) in shape.min.into_iter().chain(shape.max).zip([-width / 2.0, -250.0, 0.0, width / 2.0, 250.0, height]) {
            assert!((actual - expected).abs() < 1e-6, "{category:?}: {actual} instead of {expected}");
        }
        let flips = family.flips();
        assert!(flips.hand && flips.facing);
    }
}
