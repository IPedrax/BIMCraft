//! A hosted family's voids cut its host: a door's or a window's void that cuts none of its own forms (one listed before
//! them all, say) is the hole it makes in its wall, in the wall's solids (so the 3D view and sections), in plan where the cut
//! plane passes through it, and as the body of the IFC opening, in place of the rectangle of its width and height. A family
//! with no such void still cuts the rectangle.

mod daylight_extents;
pub(crate) mod daylight_fixtures;
mod offset_origin;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::Id;
use crate::render::{self, POCHE, Prim, View};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn id_of(v: Value) -> Id {
    v["id"].as_u64().unwrap()
}

/// An arched window: an opening 1000 wide and 1500 tall, whose void is a rectangle 1000 tall under a half circle of radius
/// 500, `Void Depth` (an instance length, 400 unless given) deep across the wall, listed first so it cuts none of the
/// window's own forms; then a sill board.
fn arched(s: &mut Session) {
    let mut profile = vec![json!([-500, 0]), json!([500, 0])];
    for k in 0..=16 {
        let a = std::f64::consts::PI * f64::from(k) / 16.0;
        profile.push(json!([(500.0 * a.cos()).round(), (1000.0 + 500.0 * a.sin()).round()]));
    }
    run(
        s,
        "family",
        json!({"name": "Arched", "category": "window", "types": {"A": {}},
            "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}, {"name": "Sill Height", "value": 900},
                {"name": "Void Depth", "instance": true, "value": 400}],
            "forms": [
                {"void": true, "plane": "xz", "profile": profile, "from": "-Void Depth / 2", "to": "Void Depth / 2"},
                {"profile": [[-500, -40], [500, -40], [500, 40], [-500, 40]], "from": 0, "to": 40, "material": ""}
            ],
            "symbols": [{"line": [[-500, 0], [500, 0]], "subcategory": "Opening"}]}),
    );
}

/// A wall along x from 0 to 6000 of `thickness` mm, 3000 tall, and an arched window in its middle.
fn wall_with(s: &mut Session, thickness: f64, family: &str) -> (Id, Id) {
    let ty = format!("Test {thickness}");
    run(s, "type", json!({"category": "wall", "name": ty, "thickness": thickness}));
    let wall = run(s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": ty, "height": 3000}))["ids"][0].as_u64().unwrap();
    let window = id_of(run(s, "window", json!({"at": [3000, 0], "family": family})));
    (wall, window)
}

/// Whether the wall is filled in the section along it `across` mm off its middle at (x, z): a point inside one of its fills.
fn wall_filled_at(s: &mut Session, wall: Id, across: f64) -> impl Fn(f64, f64) -> bool + use<> {
    let sec = id_of(run(s, "section", json!({"start": [0, across], "end": [6000, across]})));
    let view = render::section_fit(&s.model, sec, 1200, 800);
    let d = render::section(&s.model, sec, view);
    let rings: Vec<Vec<P2>> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(_, o)| **o == Some(wall))
        .flat_map(|(p, _)| match p {
            Prim::Fill { rings, .. } => rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect()).collect(),
            _ => Vec::new(),
        })
        .collect();
    run(s, "delete", json!({"ids": [sec]}));
    move |x, z| rings.iter().any(|r| crate::geom::contains(r, P2(x, z)))
}

#[test]
fn an_arched_windows_void_cuts_its_wall_in_its_own_shape() {
    let mut s = Session::new();
    arched(&mut s);
    let (wall, _) = wall_with(&mut s, 200.0, "Arched");
    let at = wall_filled_at(&mut s, wall, 10.0);
    assert!(at(1000.0, 1500.0) && at(3000.0, 500.0), "the wall round it");
    assert!(!at(3000.0, 1500.0) && !at(3000.0, 2300.0), "the hole, up into the arch");
    // Off the arch's middle, over its curve but under the rectangle's head: wall, where the rectangle would have cut it.
    assert!(at(2550.0, 2300.0), "the arch's haunch is wall");
    assert!(!at(2550.0, 2050.0), "under the curve, the hole");
    // The section's picture: poché at the haunch.
    let sec = id_of(run(&mut s, "section", json!({"start": [0, 10], "end": [6000, 10]})));
    let view = render::section_fit(&s.model, sec, 1200, 800);
    let pm = tiny_skia::Pixmap::decode_png(&render::section_png(&s.model, sec, view).unwrap()).unwrap();
    let px = |x: f64, z: f64| {
        let (u, v) = view.px(P2(x, z));
        let c = pm.pixel(u as u32, v as u32).unwrap();
        (c.red(), c.green(), c.blue())
    };
    assert_eq!(px(2550.0, 2300.0), (POCHE.0, POCHE.1, POCHE.2));
    assert_ne!(px(3000.0, 2300.0), (POCHE.0, POCHE.1, POCHE.2));
}

#[test]
fn the_wall_solids_round_a_void_are_its_own_shape_in_3d() {
    let mut s = Session::new();
    arched(&mut s);
    let (wall, _) = wall_with(&mut s, 200.0, "Arched");
    let solids = crate::view3d::solids(&s.model);
    let mine: Vec<_> = solids.iter().filter(|x| x.owner() == wall).collect();
    assert!(mine.iter().any(|x| matches!(x, crate::view3d::Solid::Mesh { cut: true, .. })), "cut by the void, a mesh a section cuts");
    // Up through the wall's middle at the haunch: solid to the top; at the arch's crown, open from the sill to the crown.
    let spans = |x: f64| {
        // A little off the void's corners and the wall's middle, so no ray runs down an edge.
        let q = P2(x + 0.37, 13.1);
        let mut zs: Vec<(f64, f64)> = Vec::new();
        for solid in &mine {
            let tris = match solid {
                crate::view3d::Solid::Mesh { tris, .. } => tris.clone(),
                _ => continue,
            };
            let mut hits: Vec<f64> = tris
                .iter()
                .filter_map(|[a, b, c]| {
                    let (pa, pb, pc) = (P2(a[0], a[1]), P2(b[0], b[1]), P2(c[0], c[1]));
                    let area = (pb - pa).cross(pc - pa);
                    if area.abs() < 1e-9 {
                        return None;
                    }
                    let (u, v) = ((q - pa).cross(pc - pa) / area, (pb - pa).cross(q - pa) / area);
                    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| a[2] + (b[2] - a[2]) * u + (c[2] - a[2]) * v)
                })
                .collect();
            hits.sort_by(f64::total_cmp);
            hits.dedup_by(|x, y| (*x - *y).abs() < 1e-3);
            zs.extend(hits.as_chunks::<2>().0.iter().map(|[a, b]| (*a, *b)));
        }
        zs
    };
    let crown = spans(3000.0);
    assert!(crown.iter().any(|(lo, hi)| (*hi - 900.0).abs() < 1.0 && *lo < 1.0), "wall under the sill: {crown:?}");
    assert!(crown.iter().any(|(lo, _)| (*lo - 2400.0).abs() < 1.0), "wall over the crown at 2400: {crown:?}");
    let haunch = spans(2550.0);
    assert!(haunch.iter().any(|(lo, _)| (*lo - 2118.0).abs() < 5.0), "wall over the curve at about 2118: {haunch:?}");
}

#[test]
fn a_void_deeper_than_the_wall_cuts_right_through_and_an_instance_depth_follows() {
    let mut s = Session::new();
    arched(&mut s);
    let (wall, window) = wall_with(&mut s, 500.0, "Arched");
    // 400 deep in a wall 500 thick: a niche 200 each way of its middle; near the faces, wall.
    let near_face = wall_filled_at(&mut s, wall, 230.0);
    assert!(near_face(3000.0, 1500.0), "400 deep leaves the wall's outer 50");
    assert!(!wall_filled_at(&mut s, wall, 0.0)(3000.0, 1500.0), "and its middle open");
    // This window's own depth past the wall's thickness: right through it.
    run(&mut s, "modify", json!({"id": window, "params": {"Void Depth": 700}}));
    assert!(!wall_filled_at(&mut s, wall, 230.0)(3000.0, 1500.0), "700 deep cuts through 500");
    assert!(!wall_filled_at(&mut s, wall, -230.0)(3000.0, 1500.0), "both faces");
    // Another window of the same family, its own depth as it was: a niche still.
    run(&mut s, "window", json!({"at": [5000, 0], "family": "Arched"}));
    let at = wall_filled_at(&mut s, wall, 230.0);
    assert!(!at(3000.0, 1500.0) && at(5000.0, 1500.0), "each window its own depth");
}

#[test]
fn a_plan_cuts_the_wall_where_the_void_is_at_its_cut_plane() {
    let mut s = Session::new();
    arched(&mut s);
    let (_, window) = wall_with(&mut s, 500.0, "Arched");
    let view = View { angle: 0.0, scale: 0.5, cx: 3000.0, cy: 0.0, width: 1200, height: 1200 };
    let pixel = |s: &Session, p: P2| {
        let pm = tiny_skia::Pixmap::decode_png(&render::png(&render::draw(&s.model, 100000, view)).unwrap()).unwrap();
        let (x, y) = view.px(p);
        let c = pm.pixel(x as u32, y as u32).unwrap();
        render::Rgb(c.red(), c.green(), c.blue())
    };
    // A niche 400 deep in 500: the wall's middle open, poché left near its faces; away from the window, all poché.
    assert_eq!(pixel(&s, P2(1000.0, 0.0)), POCHE);
    assert_ne!(pixel(&s, P2(3000.0, 0.0)), POCHE, "the void's place in the wall is open");
    assert_eq!(pixel(&s, P2(3000.0, 230.0)), POCHE, "past the niche, wall");
    run(&mut s, "modify", json!({"id": window, "params": {"Void Depth": 700}}));
    assert_ne!(pixel(&s, P2(3000.0, 230.0)), POCHE, "through, open to the face");
    // Nothing past the wall's faces is cleared: what lies there still shows.
    let d = render::draw(&s.model, 100000, view);
    let paper_past = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter(|(p, o)| {
            **o == Some(window)
                && matches!(p, Prim::Fill { rings, color } if *color == render::PAPER
                    && rings.iter().flatten().any(|q| view.mm(*q).1.abs() > 260.0))
        })
        .count();
    assert_eq!(paper_past, 0, "the gap stops at the wall's faces");
}

/// The STEP text of the project as IFC.
fn ifc(s: &mut Session) -> String {
    let path = std::env::temp_dir().join(format!("bimcraft-host-void-{}-{:?}.ifc", std::process::id(), std::thread::current().id()));
    run(s, "save", json!({"path": path}));
    let text = crate::bimc::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    text
}

/// The entity `#n` of STEP text `text`.
fn entity<'a>(text: &'a str, n: &str) -> &'a str {
    text.lines().find(|l| l.starts_with(&format!("{n}="))).unwrap_or_else(|| panic!("no {n}"))
}

/// The body items of the opening element: the entity types its representation's items are.
fn opening_items(text: &str) -> Vec<String> {
    let opening = text.lines().find(|l| l.contains("IFCOPENINGELEMENT(") && l.contains("'Opening'")).unwrap();
    // IFCOPENINGELEMENT(guid,$,'Opening',$,$,#place,#shape,…)
    let args: Vec<&str> = opening.split(',').collect();
    let shape = args[6].trim();
    let reps = entity(text, shape);
    let rep = reps.split("(#").nth(1).unwrap().split(')').next().unwrap();
    let rep = entity(text, &format!("#{rep}"));
    // …,'Body','Tessellation',(#a,#b)); its items, the last list.
    let items = rep.rsplit('(').next().unwrap().split(')').next().unwrap();
    items
        .split(',')
        .map(|r| {
            let e = entity(text, r.trim());
            e.split('=').nth(1).unwrap().split('(').next().unwrap().to_string()
        })
        .collect()
}

#[test]
fn the_ifc_openings_body_is_the_void() {
    let mut s = Session::new();
    arched(&mut s);
    wall_with(&mut s, 200.0, "Arched");
    let text = ifc(&mut s);
    let items = opening_items(&text);
    // Its profile's lines swept across the wall, as IFC4 writes a family's extrusion exactly.
    assert_eq!(items, ["IFCEXTRUDEDAREASOLID"], "the void's own shape: {items:?}");
    assert_eq!(text.matches("IFCRELVOIDSELEMENT(").count(), 1);
    assert_eq!(text.matches("IFCRELFILLSELEMENT(").count(), 1);
    // Written as triangles, a closed face set.
    let text = crate::ifc::exact::faceted(|| ifc(&mut s));
    let items = opening_items(&text);
    assert_eq!(items, ["IFCTRIANGULATEDFACESET"], "the void's own shape: {items:?}");
}

#[test]
fn a_family_with_no_void_of_its_own_still_cuts_the_rectangle() {
    for family in ["Fixed Window", "Casement Window"] {
        let mut s = Session::new();
        let (wall, _) = wall_with(&mut s, 200.0, family);
        // Its opening 1200 x 1500 at a sill of 900: open right up to its head's corners.
        let at = wall_filled_at(&mut s, wall, 10.0);
        assert!(!at(2450.0, 2350.0) && !at(3000.0, 1500.0), "{family}: the rectangle");
        assert!(at(2350.0, 1500.0) && at(3000.0, 2450.0), "{family}: wall round it");
        let solids = crate::view3d::solids(&s.model);
        assert!(solids.iter().filter(|x| x.owner() == wall).all(|x| matches!(x, crate::view3d::Solid::Prism { .. })), "{family}");
        let items = opening_items(&ifc(&mut s));
        assert_eq!(items, ["IFCEXTRUDEDAREASOLID"], "{family}: {items:?}");
    }
}

#[test]
fn a_hosted_familys_void_that_cuts_none_of_its_forms_is_no_longer_said_to_cut_nothing() {
    let mut s = Session::new();
    arched(&mut s);
    let r = run(&mut s, "family", json!({"name": "Arched"}));
    let warnings = r["warnings"].to_string();
    assert!(!warnings.contains("cuts nothing"), "{warnings}");
    // A generic model's still is.
    let r = s
        .execute(
            "family",
            &json!({"name": "Lone", "category": "generic", "types": {"A": {}}, "forms": [
                {"void": true, "profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 100},
                {"profile": [[500, 0], [600, 0], [600, 100], [500, 100]], "to": 100}
            ]}),
        )
        .unwrap();
    assert!(r["warnings"].to_string().contains("cuts nothing"), "{r}");
}

#[test]
fn a_compound_walls_layers_follow_the_void_in_3d_and_section() {
    let mut s = Session::new();
    arched(&mut s);
    let wall =
        run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": "Exterior - 300mm", "height": 3000}))["ids"][0].as_u64().unwrap();
    let window = id_of(run(&mut s, "window", json!({"at": [3000, 0], "family": "Arched"})));
    run(&mut s, "modify", json!({"id": window, "params": {"Void Depth": 600}}));
    let layers = s.model.type_layers("wall", "Exterior - 300mm").iter().filter(|l| l.thickness > 0.0).count();
    assert!(layers > 1);
    // Each layer of the pieces the void cuts its own mesh, in its own material's colour (the wall, all one straight piece,
    // is all cut).
    let shaded = crate::view3d::shaded(&s.model);
    let cut: Vec<_> = shaded.iter().filter(|x| x.owner() == wall && matches!(x, crate::view3d::Solid::Mesh { .. })).collect();
    let colours: std::collections::BTreeSet<_> = cut.iter().map(|x| (x.color().0, x.color().1, x.color().2)).collect();
    let materials: std::collections::BTreeSet<_> =
        s.model.type_layers("wall", "Exterior - 300mm").iter().filter(|l| l.thickness > 0.0).map(|l| l.material.clone()).collect();
    assert!(cut.len() >= layers && colours.len() == materials.len(), "{} pieces in {colours:?}", cut.len());
    // The arch is open through every layer: the section along each face's side still finds the hole and the haunch.
    for across in [-120.0, 0.0, 120.0] {
        let at = wall_filled_at(&mut s, wall, across);
        assert!(!at(3000.0, 2300.0) && at(2550.0, 2300.0), "{across}");
    }
}

/// F10d: a window whose opening's void is listed after its frame, a box round the opening 80 deep it overlaps: `cuts`
/// as given (none: both).
fn framed(s: &mut Session, cuts: Option<&str>) {
    let mut void =
        json!({"void": true, "plane": "xz", "profile": [[-500, 0], [500, 0], [500, 1500], [-500, 1500]], "from": -300, "to": 300});
    if let Some(c) = cuts {
        void["cuts"] = json!(c);
    }
    run(
        s,
        "family",
        json!({"name": "Framed", "category": "window", "types": {"A": {}},
            "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}, {"name": "Sill Height", "value": 900}],
            "forms": [
                {"plane": "xz", "profile": [[-500, 0], [500, 0], [500, 50], [-500, 50]], "from": -40, "to": 40, "material": ""},
                void
            ],
            "symbols": [{"line": [[-500, 0], [500, 0]], "subcategory": "Opening"}]}),
    );
}

/// What window `id`'s family builds of it: its pieces' triangles, in all.
fn built_tris(s: &Session, id: Id) -> usize {
    let e = s.model.elements.get(id).unwrap();
    s.model.opening_pieces(e).iter().map(|p| p.tris.len()).sum()
}

#[test]
fn a_hosted_familys_void_cuts_the_wall_whatever_its_place_in_the_list() {
    // F10d: listed after the sill member it overlaps, the void still cuts the wall (before, only one listed before every
    // form it overlaps did), and still cuts the member, as a void cuts the forms listed before it.
    let mut s = Session::new();
    framed(&mut s, None);
    let f = s.model.families["Framed"].clone();
    let values = f.values("A", &Default::default()).unwrap();
    assert_eq!(f.host_voids(&values).unwrap().len(), 1, "it cuts the wall");
    let (wall, window) = wall_with(&mut s, 200.0, "Framed");
    let at = wall_filled_at(&mut s, wall, 10.0);
    assert!(!at(3000.0, 1500.0) && at(2000.0, 1500.0), "the void's hole in the wall");
    assert_eq!(built_tris(&s, window), 0, "the member, wholly inside the void, is cut away");
    // `host`: the wall alone; the member stands.
    let mut s = Session::new();
    framed(&mut s, Some("host"));
    let (wall, window) = wall_with(&mut s, 200.0, "Framed");
    let at = wall_filled_at(&mut s, wall, 10.0);
    assert!(!at(3000.0, 1500.0) && at(2000.0, 1500.0), "host: the hole");
    assert!(built_tris(&s, window) >= 12, "host: the member stands");
    let r = run(&mut s, "family", json!({"name": "Framed"}));
    assert!(!r["warnings"].to_string().contains("cuts nothing"), "{r}");
    // `forms`: the member alone; the wall keeps the rectangle.
    let mut s = Session::new();
    framed(&mut s, Some("forms"));
    let f = s.model.families["Framed"].clone();
    assert!(f.host_voids(&f.values("A", &Default::default()).unwrap()).unwrap().is_empty(), "forms: not the wall");
    let (_, window) = wall_with(&mut s, 200.0, "Framed");
    assert_eq!(built_tris(&s, window), 0, "forms: the member cut away");
    let items = opening_items(&ifc(&mut s));
    assert_eq!(items, ["IFCEXTRUDEDAREASOLID"], "forms: the rectangle, {items:?}");
}

#[test]
fn cuts_is_a_voids_and_a_file_of_17_keeps_what_its_voids_cut() {
    let mut s = Session::new();
    let e = s
        .execute(
            "family",
            &json!({"name": "Solid", "category": "generic", "types": {"A": {}}, "forms": [
                {"profile": [[0, 0], [100, 0], [100, 100], [0, 100]], "to": 100, "cuts": "host"}
            ]}),
        )
        .unwrap_err();
    assert!(e.contains("`cuts` says what a void cuts"), "{e}");
    // FORMAT 17 to 18: a file of 17 whose void, listed after the member it overlaps, cut the member and not the wall, reads
    // `cuts: forms` and cuts what it did; one listed first, which cut the wall, reads as it was.
    framed(&mut s, None);
    arched(&mut s);
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["format"] = json!(17);
    let dir = std::env::temp_dir().join(format!("bimcraft-f10d-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.bimcraft");
    std::fs::write(&path, file.to_string()).unwrap();
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let _ = std::fs::remove_dir_all(&dir);
    let framed = &t.model.families["Framed"];
    assert_eq!(framed.forms[1].cuts, Some(crate::family::Cuts::Forms));
    assert!(framed.host_voids(&framed.values("A", &Default::default()).unwrap()).unwrap().is_empty());
    let arched = &t.model.families["Arched"];
    assert_eq!(arched.forms[0].cuts, None, "the arch's void cut the wall before `cuts` too");
    assert_eq!(arched.host_voids(&arched.values("A", &Default::default()).unwrap()).unwrap().len(), 1);
    let saved: Value = serde_json::from_str(&t.model.to_json().unwrap()).unwrap();
    assert_eq!(saved["format"], json!(crate::model::FORMAT));
}

/// A file of 17 goes through the Family Editor's step, its connectors untouched: its door's and window's voids pinned as
/// the old rule cut, its families given their datums, and its connectors (a place for them is 18's too, and the step leaves
/// it alone) where they were in the family's axes and so in the project.
#[test]
fn a_file_of_17_goes_through_the_family_editors_step_its_connectors_as_they_were() {
    let mut s = Session::new();
    framed(&mut s, None);
    run(
        &mut s,
        "family",
        json!({"name": "Basin", "category": "plumbing", "types": {"A": {}},
        "forms": [{"profile": [[-250, -200], [250, -200], [250, 200], [-250, 200]], "from": 700, "to": 850}],
        "connectors": [
            {"kind": "pipe", "name": "Waste", "domain": "waste", "flow": "out", "at": [0, 150, 700], "direction": [0, 0, -1], "size": 40},
            {"kind": "pipe", "name": "Cold", "domain": "cold", "flow": "in", "at": [-100, 180, 600], "direction": [0, 1, 0], "size": 20}
        ]}),
    );
    let basin = id_of(run(&mut s, "component", json!({"family": "Basin", "at": [2000, 1000], "angle": 90})));
    let crate::model::Element::Component(c) = &s.model.elements[&basin] else { panic!("a component") };
    let placed = s.model.component_connectors(c);
    let connectors = s.model.families["Basin"].connectors.clone();
    // As 17 wrote a family: no planes, a form on `plane` with its `profile` (the reader takes both as shorthands).
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["format"] = json!(17);
    for f in file["families"].as_object_mut().unwrap().values_mut() {
        f.as_object_mut().unwrap().remove("planes");
    }
    let m = crate::model::Model::from_json(&file.to_string()).unwrap();
    assert_eq!(m.format, crate::model::FORMAT);
    assert_eq!(m.families["Framed"].forms[1].cuts, Some(crate::family::Cuts::Forms), "the step ran");
    assert!(m.families["Basin"].planes.iter().filter(|p| p.datum()).count() == 3, "its datums");
    assert_eq!(m.families["Basin"].connectors, connectors);
    let crate::model::Element::Component(c) = &m.elements[&basin] else { panic!("a component") };
    let after = m.component_connectors(c);
    assert_eq!(after.len(), 2);
    for ((k, at, dir), (k0, at0, dir0)) in after.iter().zip(&placed) {
        assert_eq!(k, k0);
        let near = |a: &Option<[f64; 3]>, b: &Option<[f64; 3]>| match (a, b) {
            (Some(a), Some(b)) => a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9),
            _ => a == b,
        };
        assert!(near(at, at0) && near(dir, dir0), "{at:?} {dir:?} against {at0:?} {dir0:?}");
    }
    // Turned a quarter: the waste outlet 150 to the family's left is 150 west of the basin, 700 up, still facing down.
    let (_, at, dir) = &after[0];
    let at = at.unwrap();
    assert!((at[0] - 1850.0).abs() < 1e-9 && (at[1] - 1000.0).abs() < 1e-9 && (at[2] - 700.0).abs() < 1e-9, "{at:?}");
    assert!(dir.is_some_and(|d| (d[2] + 1.0).abs() < 1e-9));
}

/// The 17 to 18 step's limit (`Family::pin_cuts`): one `cuts` is a void's for every type, and the old rule decided by type.
/// A window whose void overlaps its solid in one type (Overlap) and is clear of it in another (Clear) had the old rule cut
/// the wall in Clear alone; read from a file of 17, its void says `forms` and neither type cuts the wall, which keeps the
/// opening's rectangle, as upstream's 17 drew it.
#[test]
fn the_step_pins_a_void_that_overlapped_in_any_type_so_no_type_cuts_the_wall() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Shifted", "category": "window", "types": {"Overlap": {"Shift": 0}, "Clear": {"Shift": 300}},
        "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1000}, {"name": "Sill Height", "value": 900},
            {"name": "Shift", "value": 0}],
        "forms": [
            {"plane": "xz", "profile": [[-100, 0], [100, 0], [100, 50], [-100, 50]], "from": -40, "to": 40, "material": ""},
            {"void": true, "plane": "xz", "profile": [["Shift - 50", 0], ["Shift + 50", 0], ["Shift + 50", 1000], ["Shift - 50", 1000]],
             "from": -300, "to": 300}
        ]}),
    );
    // Today's rule, `cuts` left out (both): each type cuts the wall with it.
    let f = &s.model.families["Shifted"];
    for t in ["Overlap", "Clear"] {
        assert_eq!(f.host_voids(&f.values(t, &Default::default()).unwrap()).unwrap().len(), 1, "{t}, today");
    }
    let mut file: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    file["format"] = json!(17);
    let m = crate::model::Model::from_json(&file.to_string()).unwrap();
    let f = &m.families["Shifted"];
    assert_eq!(f.forms[1].cuts, Some(crate::family::Cuts::Forms), "overlapping in Overlap pins it for both");
    for t in ["Overlap", "Clear"] {
        assert!(f.host_voids(&f.values(t, &Default::default()).unwrap()).unwrap().is_empty(), "{t}: no wall cutter");
    }
}

/// The wall must remain above the curved head inside the bounding rectangle, even with no filler solids.
#[test]
fn arched_door_and_window_sketches_cut_the_host_in_section_and_exterior_elevation() {
    for (door, window, ty) in [(false, false, "Test 200"), (true, true, "Test 200"), (false, true, "Exterior - 300mm")] {
        let mut s = Session::new();
        run(&mut s, "type", json!({"category": "wall", "name": "Test 200", "thickness": 200}));
        let wall = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": ty, "height": 3000}))["ids"][0].as_u64().unwrap();
        for (category, x, height, sill, with_void) in [("door", 1500, 2200, 0, door), ("window", 4500, 1500, 700, window)] {
            let name = format!("Round head {category}");
            let spring = height - 500;
            let mut family = json!({
                "name": name, "category": category, "types": {"A": {}},
                "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": height}],
                "forms": [{"plane": "xz", "profile": [[-500, 0], [500, 0], [500, 40], [-500, 40]], "from": -40, "to": 40}],
                "symbols": [{"line": [[-500, 0], [500, 0]], "subcategory": "Opening"}]
            });
            if category == "window" {
                family["parameters"].as_array_mut().unwrap().push(json!({"name": "Sill Height", "value": sill}));
            }
            if with_void {
                family["forms"].as_array_mut().unwrap().push(json!({
                    "plane": "xz", "void": true, "cuts": "host", "from": -200, "to": 200,
                    "sketch": [
                        {"start": [-500, 0], "end": [500, 0]},
                        {"start": [500, 0], "end": [500, spring]},
                        {"start": [500, spring], "end": [-500, spring], "turn": 180},
                        {"start": [-500, spring], "end": [-500, 0]}
                    ]
                }));
            }
            run(&mut s, "family", family);
            run(&mut s, category, json!({"at": [x, 0], "family": name, "type": "A"}));
        }
        let section = wall_filled_at(&mut s, wall, 10.0);
        let id = id_of(run(&mut s, "elevation", json!({"start": [0, -3000], "end": [6000, -3000], "name": "South"})));
        let view = View { angle: 0.0, scale: 0.18, cx: 3000.0, cy: 1500.0, width: 1280, height: 720 };
        let (cam, clip) = render::section_camera(&s.model, id, view).unwrap();
        let scene = crate::view3d::Scene::new(&s.model);
        let image = scene.cut_in(&cam, &clip, &[], &crate::graphics::Look::of(&s.model, id));
        let elevation = |x, z| {
            let (px, py) = view.px(P2(x, z));
            image.pick(f64::from(px), f64::from(py)) == Some(wall)
        };
        // A work plane picked to the left of the door spans the wall, including the part beyond the window.
        let (x, y, _) = cam.project([500.0, 0.0, 1500.0]);
        let face = scene.face_at(&cam, (x, y), &crate::graphics::Look::of_3d(&s.model)).expect("the wall face");
        assert_eq!(face.owner, wall);
        assert!(face.tris.iter().flatten().any(|p| p[0] > 5900.0), "the far side of the same flat face on {ty}");
        // A cut can leave T-junctions in the wall mesh. The flat face on either side of the door must stay clear.
        let ink = |left, right, bottom, top| {
            let (x0, y0) = view.px(P2(left, top));
            let (x1, y1) = view.px(P2(right, bottom));
            (y0 as u32..y1 as u32)
                .map(|y| (x0 as u32..x1 as u32).filter(|&x| image.color(f64::from(x), f64::from(y)) != render::PAPER).count())
                .sum::<usize>()
        };
        for (left, right) in [(100.0, 850.0), (2200.0, 3800.0), (5100.0, 5900.0)] {
            assert_eq!(ink(left, right, 250.0, 2750.0), 0, "lines between {left} and {right} on {ty}, door={door}, window={window}");
        }
        assert_eq!(ink(100.0, 5900.0, 2300.0, 2750.0), 0, "lines across the lintels on {ty}");
        for (x, with_void) in [(1500.0, door), (4500.0, window)] {
            assert!(ink(x - 525.0, x - 475.0, 950.0, 1500.0) > 0, "the jamb at {x} on {ty}");
            for (dx, z, expected) in [(0.0, 2100.0, false), (0.0, 2300.0, true), (-450.0, 2100.0, with_void), (450.0, 2100.0, with_void)] {
                assert_eq!(section(x + dx, z), expected, "section at {x} + {dx}, {z}, with_void={with_void}");
                assert_eq!(elevation(x + dx, z), expected, "elevation at {x} + {dx}, {z}, with_void={with_void}");
            }
        }
    }
}

/// A window whose arched opening is stepped, as a brick wall's round a sheathed frame is: two voids of 48 sides to the arch,
/// one 1000 wide through the wall's inner part and one 1160 wide through its outer, 1 mm into each other.
pub(super) fn stepped_arch(s: &mut Session) {
    let arch = |r: f64| {
        let mut profile = vec![json!([-r, 500.0 - r]), json!([r, 500.0 - r])];
        for k in 0..=48 {
            let a = std::f64::consts::PI * f64::from(k) / 48.0;
            profile.push(json!([r * a.cos(), 1000.0 + r * a.sin()]));
        }
        profile
    };
    run(
        s,
        "family",
        json!({"name": "Stepped", "category": "window", "types": {"A": {}},
        "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}, {"name": "Sill Height", "value": 900}],
        "forms": [
            {"void": true, "cuts": "host", "plane": "xz", "profile": arch(500.0), "from": -400, "to": 41},
            {"void": true, "cuts": "host", "plane": "xz", "profile": arch(580.0), "from": 40, "to": 400},
            {"profile": [[-500, -40], [500, -40], [500, 40], [-500, 40]], "from": 0, "to": 40, "material": ""}
        ]}),
    );
}

/// The windows' voids are cut a stretch of wall at a time, so how many a wall holds doesn't decide whether they are cut.
#[test]
fn a_long_wall_of_many_arched_windows_is_cut_in_the_shape_of_each() {
    let mut s = Session::new();
    stepped_arch(&mut s);
    for name in ["Air", "Plywood", "Stud", "Plaster"] {
        run(&mut s, "material", json!({"name": name}));
    }
    let layer =
        |material: &str, thickness: f64, function: &str| json!({"material": material, "thickness": thickness, "function": function});
    let layers = [
        layer("Brick", 92.0, "finish"),
        layer("Air", 25.0, "membrane"),
        layer("Plywood", 11.0, "substrate"),
        layer("Stud", 140.0, "structure"),
        layer("Plaster", 13.0, "finish"),
    ];
    run(&mut s, "type", json!({"category": "wall", "name": "Brick on stud", "layers": layers}));
    let count = 16;
    let long = 2200.0 * f64::from(count);
    let wall =
        run(&mut s, "wall", json!({"points": [[0, 0], [long, 0]], "type": "Brick on stud", "height": 3300}))["ids"][0].as_u64().unwrap();
    for k in 0..count {
        run(&mut s, "window", json!({"at": [1100.0 + 2200.0 * f64::from(k), 0], "family": "Stepped"}));
    }
    let at = {
        let sec = id_of(run(&mut s, "section", json!({"start": [0, 10], "end": [long, 10]})));
        let view = render::section_fit(&s.model, sec, 4000, 800);
        let d = render::section(&s.model, sec, view);
        let rings: Vec<Vec<P2>> = d
            .prims
            .iter()
            .zip(&d.owners)
            .filter(|(_, o)| **o == Some(wall))
            .flat_map(|(p, _)| match p {
                Prim::Fill { rings, .. } => rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect()).collect(),
                _ => Vec::new(),
            })
            .collect();
        move |x: f64, z: f64| rings.iter().any(|r| crate::geom::contains(r, P2(x, z)))
    };
    for k in 0..count {
        let x = 1100.0 + 2200.0 * f64::from(k);
        assert!(!at(x, 1500.0) && !at(x, 2300.0), "window {k}: the hole, up into the arch");
        assert!(at(x - 470.0, 2330.0), "window {k}: the arch's haunch is wall");
    }
}

/// An arched window taken down: where it comes down, a view that doesn't show what is demolished fills its wall in the
/// arch's shape, and leaves the wall round it as it was.
#[test]
fn an_arched_window_taken_down_is_filled_in_its_own_shape() {
    let mut s = Session::new();
    arched(&mut s);
    let (wall, window) = wall_with(&mut s, 200.0, "Arched");
    run(&mut s, "modify", json!({"id": window, "params": {"Phase Demolished": "New Construction"}}));
    let mut seen = |filter: &str| {
        let sec = id_of(run(&mut s, "section", json!({"start": [0, 10], "end": [6000, 10]})));
        run(&mut s, "graphics", json!({"view": sec, "phase": "New Construction", "phase_filter": filter}));
        let view = render::section_fit(&s.model, sec, 1200, 800);
        let d = render::section(&s.model, sec, view);
        let rings: Vec<Vec<P2>> = d
            .prims
            .iter()
            .zip(&d.owners)
            .filter(|(_, o)| **o == Some(wall))
            .flat_map(|(p, _)| match p {
                Prim::Fill { rings, .. } => rings.iter().map(|r| r.iter().map(|q| view.mm(*q)).collect()).collect(),
                _ => Vec::new(),
            })
            .collect();
        run(&mut s, "delete", json!({"ids": [sec]}));
        move |x: f64, z: f64| rings.iter().any(|r| crate::geom::contains(r, P2(x, z)))
    };
    let open = seen("Show Previous + Demolished");
    assert!(!open(3000.0, 1500.0) && !open(3000.0, 2300.0) && open(1000.0, 1500.0), "the hole, where it comes down");
    let filled = seen("Show Previous + New");
    assert!(filled(3000.0, 1500.0) && filled(3000.0, 2300.0) && filled(1000.0, 1500.0), "filled up into the arch");
}

/// An arched window replaced in place by another: where the old one comes down and the new one is made, no view fills
/// the spot, whose new window stands; the old one's shape isn't filled over it.
#[test]
fn an_arched_window_replaced_in_place_is_never_filled_over() {
    let mut s = Session::new();
    arched(&mut s);
    let (wall, old) = wall_with(&mut s, 200.0, "Arched");
    run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": "New Construction"}}));
    s.phase = Some("New Construction".into());
    run(&mut s, "window", json!({"at": [3000, 0], "family": "Arched"}));
    s.phase = None;
    for filter in ["Show Previous + New", "Show Complete", "Show All"] {
        let sec = id_of(run(&mut s, "section", json!({"start": [0, 10], "end": [6000, 10]})));
        run(&mut s, "graphics", json!({"view": sec, "phase": "New Construction", "phase_filter": filter}));
        let view = render::section_fit(&s.model, sec, 1200, 800);
        let d = render::section(&s.model, sec, view);
        let filled = d.prims.iter().zip(&d.owners).filter(|(_, o)| **o == Some(wall)).any(|(p, _)| match p {
            Prim::Fill { rings, .. } => rings.iter().any(|r| {
                let r: Vec<P2> = r.iter().map(|q| view.mm(*q)).collect();
                crate::geom::contains(&r, P2(3000.0, 1500.0))
            }),
            _ => false,
        });
        run(&mut s, "delete", json!({"ids": [sec]}));
        assert!(!filled, "{filter}: the new window's hole is open");
    }
}
