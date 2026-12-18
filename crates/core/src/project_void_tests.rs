//! Cut Geometry in the project (T23): a component of a family set to Cut with Voids When Loaded, standing on a level where its
//! voids pass through a wall, cuts the wall once `cut_geometry` names it, and stops when `uncut_geometry` does. The cut
//! shows in section, in plan, in 3D and as an IFC opening, is saved, undone and redone, follows the component, sleeps while
//! the family's flag is off, and goes with either element.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::face_void_tests::{filled, id_of, ifc, run, voided};
use crate::geom::P2;
use crate::model::{Element, Id};
use crate::render::{self, POCHE, View};

/// The first level, whose plan the first view is.
const LEVEL: Id = 100000;

/// The forms of a cutter: a void 400 along x, 800 along y, from 900 to 1500 up, which cuts a host (`cuts` `both`, the
/// default); then a small marker solid 600 to the south, clear of the void and of any wall along y 0.
fn cutter_forms() -> Value {
    json!([
        {"void": true, "profile": [[-200, -400], [200, -400], [200, 400], [-200, 400]], "from": 900, "to": 1500},
        {"profile": [[-50, -650], [50, -650], [50, -550], [-50, -550]], "from": 0, "to": 50}
    ])
}

/// Family `name`, a generic model on a level with the cutter's forms, Cut with Voids When Loaded as `cuts` says.
fn cutter_family(s: &mut Session, name: &str, cuts: bool) {
    run(
        s,
        "family",
        json!({"name": name, "category": "generic", "types": {"A": {}},
               "options": {"cut_with_voids_when_loaded": cuts}, "forms": cutter_forms()}),
    );
}

/// A wall along x from 0 to 6000, 3000 high, of the starter type (200 thick, centred on y 0).
fn wall(s: &mut Session) -> Id {
    run(s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap()
}

fn place(s: &mut Session, family: &str, at: [f64; 2]) -> Id {
    id_of(&run(s, "component", json!({"family": family, "at": at})))
}

fn cut(s: &mut Session, w: Id, c: Id) -> Result<Value, String> {
    s.execute("cut_geometry", &json!({"target": w, "cutter": c}))
}

/// Whether the wall is solid at (x, 1200) in the section along it, just in front of its centre line.
fn solid_at(s: &mut Session, w: Id, x: f64) -> bool {
    filled(s, w, [0.0, 10.0], [8000.0, 10.0])(x, 1200.0)
}

/// The colour of the level's plan at (x, y), at a scale that shows the wall's poché.
fn plan_pixel(s: &Session, x: f64, y: f64) -> render::Rgb {
    let view = View { scale: 0.5, cx: 3000.0, cy: 0.0, width: 1200, height: 1200, angle: 0.0 };
    let pm = tiny_skia::Pixmap::decode_png(&render::png(&render::draw(&s.model, LEVEL, view)).unwrap()).unwrap();
    let (u, v) = view.px(P2(x, y));
    let c = pm.pixel(u as u32, v as u32).unwrap();
    render::Rgb(c.red(), c.green(), c.blue())
}

/// A horizontal line across the wall at (x, z), along y: how often it crosses the wall's 3D triangles (0 through a hole).
fn across(s: &Session, w: Id, x: f64, z: f64) -> usize {
    let (x, z) = (x + 0.37, z + 0.13);
    let tris: Vec<[[f64; 3]; 3]> = crate::view3d::solids(&s.model).iter().filter(|t| t.owner() == w).flat_map(|t| t.triangles()).collect();
    let mut hits: Vec<f64> = tris
        .iter()
        .filter_map(|[a, b, c]| {
            // In the (x, z) plane, where the line is a point.
            let (pa, pb, pc) = (P2(a[0], a[2]), P2(b[0], b[2]), P2(c[0], c[2]));
            let area = (pb - pa).cross(pc - pa);
            if area.abs() < 1e-9 {
                return None;
            }
            let q = P2(x, z);
            let (u, v) = ((q - pa).cross(pc - pa) / area, (pb - pa).cross(q - pa) / area);
            (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| a[1] + (b[1] - a[1]) * u + (c[1] - a[1]) * v)
        })
        .collect();
    hits.sort_by(f64::total_cmp);
    hits.dedup_by(|x, y| (*x - *y).abs() < 1e-3);
    hits.len()
}

#[test]
fn a_cutter_cuts_a_wall_only_once_cut_geometry_names_it_and_uncut_takes_it_back() {
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let w = wall(&mut s);
    let c = place(&mut s, "Cutter", [3000.0, 0.0]);
    // A free-standing cutter cuts nothing until Cut Geometry names its target.
    assert!(solid_at(&mut s, w, 3000.0), "not cut until named");
    assert_eq!(across(&s, w, 3000.0, 1200.0), 2);
    assert_eq!(voided(&ifc(&mut s), "IFCWALL"), 0);
    let reply = cut(&mut s, w, c).unwrap();
    assert_eq!((reply["id"].as_u64(), reply["cutter"].as_u64()), (Some(w), Some(c)));
    assert_eq!(s.model.wall(w).unwrap().void_cuts, vec![s.model.guid(c)]);
    // Section: the hole 400 wide at the void's height, the wall round it.
    assert!(!solid_at(&mut s, w, 3000.0), "the hole");
    assert!(solid_at(&mut s, w, 1000.0) && solid_at(&mut s, w, 3300.0), "the wall either side");
    let at = filled(&mut s, w, [0.0, 10.0], [8000.0, 10.0]);
    assert!(at(3000.0, 600.0) && at(3000.0, 2000.0), "under and over the void");
    // 3D: a line across the wall through the hole meets nothing; one beside it, both faces.
    assert_eq!(across(&s, w, 3000.0, 1200.0), 0);
    assert_eq!(across(&s, w, 1000.0, 1200.0), 2);
    // Plan, cut at 1200: open where the void is, poché beside it.
    assert_eq!(plan_pixel(&s, 1000.0, 0.0), POCHE);
    assert_ne!(plan_pixel(&s, 3000.0, 0.0), POCHE);
    // IFC: an opening of the void's shape voiding the wall.
    assert_eq!(voided(&ifc(&mut s), "IFCWALL"), 1);
    // Uncut: whole again, everywhere.
    let (gw, gc) = (s.model.guid(w), s.model.guid(c));
    run(&mut s, "uncut_geometry", json!({"target": gw, "cutter": gc}));
    assert!(s.model.wall(w).unwrap().void_cuts.is_empty());
    assert!(solid_at(&mut s, w, 3000.0));
    assert_eq!(across(&s, w, 3000.0, 1200.0), 2);
    assert_eq!(plan_pixel(&s, 3000.0, 0.0), POCHE);
    assert_eq!(voided(&ifc(&mut s), "IFCWALL"), 0);
}

#[test]
fn the_cut_is_saved_undone_and_redone() {
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let w = wall(&mut s);
    let c = place(&mut s, "Cutter", [3000.0, 0.0]);
    cut(&mut s, w, c).unwrap();
    let g = s.model.guid(c);
    run(&mut s, "undo", json!({}));
    assert!(s.model.wall(w).unwrap().void_cuts.is_empty(), "undone");
    assert_eq!(across(&s, w, 3000.0, 1200.0), 2);
    run(&mut s, "redo", json!({}));
    assert_eq!(s.model.wall(w).unwrap().void_cuts, vec![g], "redone");
    assert_eq!(across(&s, w, 3000.0, 1200.0), 0);
    // Saved and opened again, the wall still names it and is still cut.
    let path = std::env::temp_dir().join(format!("bimcraft-t23-{}-{:?}.bimc", std::process::id(), std::thread::current().id()));
    run(&mut s, "save", json!({"path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("void_cuts"), "written");
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    let w2 = t.model.elements.id(s.model.guid(w)).unwrap();
    assert_eq!(t.model.wall(w2).unwrap().void_cuts, vec![g]);
    assert_eq!(across(&t, w2, 3000.0, 1200.0), 0);
    // A wall that is cut by nothing writes no `void_cuts`.
    let mut u = Session::new();
    wall(&mut u);
    run(&mut u, "save", json!({"path": path}));
    assert!(!std::fs::read_to_string(&path).unwrap().contains("void_cuts"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn the_cut_follows_the_cutter_sleeps_while_the_flag_is_off_and_goes_with_either_element() {
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let w = wall(&mut s);
    let c = place(&mut s, "Cutter", [3000.0, 0.0]);
    cut(&mut s, w, c).unwrap();
    // Moved, the hole goes with it.
    run(&mut s, "move", json!({"ids": [c], "by": [1000, 0]}));
    assert_eq!(across(&s, w, 3000.0, 1200.0), 2, "where it was, wall");
    assert_eq!(across(&s, w, 4000.0, 1200.0), 0, "where it is, the hole");
    // Moved off the wall, the tie stays and cuts nothing; back on, it cuts again.
    run(&mut s, "move", json!({"ids": [c], "by": [0, 3000]}));
    assert_eq!(s.model.wall(w).unwrap().void_cuts.len(), 1);
    assert_eq!(across(&s, w, 4000.0, 1200.0), 2);
    run(&mut s, "move", json!({"ids": [c], "by": [0, -3000]}));
    assert_eq!(across(&s, w, 4000.0, 1200.0), 0);
    // The family's flag off: the tie sleeps, the wall is whole; on again, cut.
    run(&mut s, "family", json!({"name": "Cutter", "options": {"cut_with_voids_when_loaded": false}}));
    assert_eq!(s.model.wall(w).unwrap().void_cuts.len(), 1, "kept");
    assert_eq!(across(&s, w, 4000.0, 1200.0), 2, "asleep");
    run(&mut s, "family", json!({"name": "Cutter", "options": {"cut_with_voids_when_loaded": true}}));
    assert_eq!(across(&s, w, 4000.0, 1200.0), 0, "awake");
    // Copied together, the copy of the wall is cut by the copy of the cutter.
    let copies = run(&mut s, "copy", json!({"ids": [w, c], "by": [0, 5000]}));
    let ids: Vec<Id> = copies["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    let (w2, c2) = (ids[0], ids[1]);
    assert!(matches!(s.model.elements.get(c2), Some(Element::Component(_))));
    assert_eq!(s.model.wall(w2).unwrap().void_cuts, vec![s.model.guid(c2)]);
    // Deleting the cutter frees the wall; deleting the other wall leaves the other cutter as it was.
    run(&mut s, "delete", json!({"ids": [c]}));
    assert!(s.model.wall(w).unwrap().void_cuts.is_empty());
    assert_eq!(across(&s, w, 4000.0, 1200.0), 2);
    run(&mut s, "delete", json!({"ids": [w2]}));
    assert!(s.model.elements.contains_key(c2));
}

#[test]
fn cut_geometry_refuses_what_it_cannot_cut_and_says_why() {
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    cutter_family(&mut s, "Off", false);
    // A void that cuts only the family's own forms (`cuts`: `forms`) never cuts a project's wall.
    run(
        &mut s,
        "family",
        json!({"name": "Attached", "category": "generic", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true},
               "forms": [{"profile": [[-300, -300], [300, -300], [300, 300], [-300, 300]], "from": 1000, "to": 1400},
                         {"void": true, "cuts": "forms", "profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "from": 900, "to": 1500}]}),
    );
    let w = wall(&mut s);
    let c = place(&mut s, "Cutter", [3000.0, 0.0]);
    let off = place(&mut s, "Off", [2000.0, 0.0]);
    let attached = place(&mut s, "Attached", [1000.0, 0.0]);
    let far = place(&mut s, "Cutter", [3000.0, 3000.0]);
    let err = |s: &mut Session, w: Id, c: Id| cut(s, w, c).unwrap_err();
    assert!(err(&mut s, c, c).contains("itself"), "{}", err(&mut s, c, c));
    assert!(err(&mut s, w, w).contains("not a component"), "{}", err(&mut s, w, w));
    let e = err(&mut s, w, off);
    assert!(e.contains("Cut with Voids When Loaded") && e.contains("cut_with_voids_when_loaded"), "{e}");
    let e = err(&mut s, w, attached);
    assert!(e.contains("no void to cut with"), "{e}");
    let e = err(&mut s, w, far);
    assert!(e.contains("don't pass into"), "{e}");
    assert!(s.execute("cut_geometry", &json!({"target": w})).unwrap_err().contains("`cutter` is required"));
    assert!(s.execute("cut_geometry", &json!({"target": w, "cutter": c, "extra": 1})).is_err(), "a misspelled key");
    cut(&mut s, w, c).unwrap();
    assert!(err(&mut s, w, c).contains("already cuts"));
    run(&mut s, "uncut_geometry", json!({"target": w, "cutter": c}));
    let e = s.execute("uncut_geometry", &json!({"target": w, "cutter": c})).unwrap_err();
    assert!(e.contains("nothing to uncut"), "{e}");
    // Nothing refused changed the wall.
    assert!(s.model.wall(w).unwrap().void_cuts.is_empty());
}

#[test]
fn a_concave_void_whose_outline_spans_the_wall_but_misses_it_is_refused() {
    let mut s = Session::new();
    // An L in plan: an arm along x north of the wall (y 150 to 450) and an arm down its west side past the wall's start, so the
    // L's hull crosses the wall's first 300 or so while the L itself stays clear of it.
    run(
        &mut s,
        "family",
        json!({"name": "Ell", "category": "generic", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true},
               "forms": [{"void": true, "profile": [[-500, -400], [-300, -400], [-300, 150], [300, 150], [300, 450], [-500, 450]],
                          "from": 900, "to": 1500}]}),
    );
    let w = wall(&mut s);
    let ell = place(&mut s, "Ell", [200.0, 0.0]);
    let e = cut(&mut s, w, ell).unwrap_err();
    assert!(e.contains("don't pass into"), "{e}");
    assert!(s.model.wall(w).unwrap().void_cuts.is_empty());
    // Moved 300 south, its arm along x (y -150 to 150) passes right through the wall: then it cuts.
    run(&mut s, "move", json!({"ids": [ell], "by": [0, -300]}));
    cut(&mut s, w, ell).unwrap();
    assert_eq!(across(&s, w, 300.0, 1200.0), 0);
}

#[test]
fn a_wall_names_only_components_and_each_once() {
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let w = wall(&mut s);
    let c = place(&mut s, "Cutter", [3000.0, 0.0]);
    let level = s.model.guid(LEVEL);
    let mut m = (*s.model).clone();
    if let Some(Element::Wall(x)) = m.elements.get_mut(w) {
        x.void_cuts = vec![level];
    }
    assert!(m.check().unwrap_err().contains("isn't a component"));
    let g = s.model.guid(c);
    if let Some(Element::Wall(x)) = m.elements.get_mut(w) {
        x.void_cuts = vec![g, g];
    }
    assert!(m.check().unwrap_err().contains("twice"));
}

#[test]
fn many_cutters_on_one_wall_each_cut_their_own_hole() {
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [40000, 0]], "height": 3000}))["ids"][0].as_u64().unwrap();
    let cutters: Vec<Id> = (0..30).map(|i| place(&mut s, "Cutter", [1000.0 + 1200.0 * f64::from(i), 0.0])).collect();
    for c in &cutters {
        cut(&mut s, w, *c).unwrap();
    }
    assert_eq!(s.model.wall(w).unwrap().void_cuts.len(), 30);
    for i in [0, 14, 29] {
        let x = 1000.0 + 1200.0 * f64::from(i);
        assert_eq!(across(&s, w, x, 1200.0), 0, "hole {i}");
        assert_eq!(across(&s, w, x + 600.0, 1200.0), 2, "wall after hole {i}");
    }
    assert_eq!(voided(&ifc(&mut s), "IFCWALL"), 30);
}

#[test]
fn the_tool_picks_a_void_only_cutter_by_its_outline_and_a_sleeping_tie_by_its_place() {
    use crate::project_geometry::{cutters, pick};
    let mut s = Session::new();
    // A family that is only a void: a plan draws nothing of it.
    run(
        &mut s,
        "family",
        json!({"name": "Hole", "category": "generic", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true},
               "forms": [{"void": true, "profile": [[-200, -400], [200, -400], [200, 400], [-200, 400]], "from": 900, "to": 1500}]}),
    );
    let w = wall(&mut s);
    let c = place(&mut s, "Hole", [3000.0, 0.0]);
    let found = cutters(&s.model, w, false);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id, found[0].anchor, found[0].edges.len()), (c, P2(3000.0, 0.0), 4), "{:?}", found[0].edges);
    // Its outline picks it (the east side at x 3200), and its place; inside, away from both, nothing.
    assert_eq!(pick(&found, P2(3203.0, 300.0), 10.0), Some(c));
    assert_eq!(pick(&found, P2(3000.0, 5.0), 10.0), Some(c));
    assert_eq!(pick(&found, P2(3100.0, 200.0), 10.0), None);
    cut(&mut s, w, c).unwrap();
    assert!(cutters(&s.model, w, false).is_empty(), "Cut no longer offers what cuts already");
    assert_eq!(cutters(&s.model, w, true).len(), 1);
    // The flag off, the tie sleeps and Uncut still offers it by its outline.
    run(&mut s, "family", json!({"name": "Hole", "options": {"cut_with_voids_when_loaded": false}}));
    let asleep = cutters(&s.model, w, true);
    assert_eq!((asleep.len(), asleep[0].edges.len()), (1, 4));
    // Its void taken out of the family: no outline left, only its place, which Uncut picks it by.
    run(
        &mut s,
        "family",
        json!({"name": "Hole", "forms": [{"profile": [[-50, -50], [50, -50], [50, 50], [-50, 50]], "from": 0, "to": 50}]}),
    );
    let bare = cutters(&s.model, w, true);
    assert!(bare.len() == 1 && bare[0].edges.is_empty(), "{bare:?}");
    assert_eq!(pick(&bare, P2(3004.0, 0.0), 10.0), Some(c));
    run(&mut s, "uncut_geometry", json!({"target": w, "cutter": c}));
    assert!(cutters(&s.model, w, true).is_empty());
}

#[test]
fn a_void_must_reach_the_wall_where_it_leans_at_the_cut_height() {
    let mut s = Session::new();
    let w = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "height": 3000, "slant": 30}))["ids"][0].as_u64().unwrap();
    cutter_family(&mut s, "Cutter", true);
    // At 1200 the wall has leant 693 mm. The void's nearest edge is 300 mm from the foot.
    let c = place(&mut s, "Cutter", [3000.0, 700.0]);
    let section = |s: &mut Session| filled(s, w, [0.0, 700.0], [8000.0, 700.0]);
    assert!(section(&mut s)(3000.0, 1200.0));
    cut(&mut s, w, c).unwrap();
    assert!(!section(&mut s)(3000.0, 1200.0));
    assert!(section(&mut s)(2000.0, 1200.0));
    // At the foot's centre line, the same void ends before the solid even at its lowest height.
    let miss = place(&mut s, "Cutter", [2000.0, 0.0]);
    assert!(cut(&mut s, w, miss).is_err());
}

#[test]
fn cut_geometry_refuses_a_curtain_wall() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "CW", "curtain": {"columns": {"segments": [2000]}, "rows": {"segments": [1000]}}}),
    );
    let cw = run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0]], "type": "CW", "height": 3000}))["ids"][0].as_u64().unwrap();
    cutter_family(&mut s, "Cutter", true);
    let c = place(&mut s, "Cutter", [3000.0, 0.0]);
    let e = cut(&mut s, cw, c).unwrap_err();
    assert!(e.contains("is a curtain wall"), "{e}");
}

#[test]
fn a_cut_kept_after_its_wall_became_a_curtain_one_is_warned_of_and_uncut_takes_it_off() {
    let mut s = Session::new();
    run(
        &mut s,
        "type",
        json!({"category": "wall", "name": "CW", "curtain": {"columns": {"segments": [2000]}, "rows": {"segments": [1000]}}}),
    );
    let w = wall(&mut s);
    cutter_family(&mut s, "Cutter", true);
    let c = place(&mut s, "Cutter", [3000.0, 0.0]);
    let plain = s.model.wall(w).unwrap().type_name.clone();
    // Cut while the wall is a plain one: no warning.
    cut(&mut s, w, c).unwrap();
    assert!(!s.model.warnings().iter().any(|x| x.contains("Cut Geometry")), "{:?}", s.model.warnings());
    // Its type made a curtain one: the tie is kept, cutting nothing, and `warnings` says so.
    run(&mut s, "modify", json!({"id": w, "type": "CW", "location": "exterior-finish"}));
    assert_eq!(s.model.wall(w).unwrap().void_cuts.len(), 1);
    let said: Vec<String> = s.model.warnings().into_iter().filter(|x| x.contains("Cut Geometry")).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("is a curtain wall") && said[0].contains("`uncut_geometry`"), "{said:?}");
    // A guest can open this project too, then restore the plain wall and its cut.
    let mut guest = Session::new();
    guest.model = crate::cowork::apply(&guest.model, &crate::cowork::whole(&s.model).unwrap()).unwrap().into();
    assert_eq!(guest.model.wall(w).unwrap().void_cuts, [guest.model.guid(c)]);
    assert!(guest.model.hosted_voids(w).is_empty());
    run(&mut guest, "modify", json!({"id": w, "type": plain, "location": "centre"}));
    assert!(!solid_at(&mut guest, w, 3000.0));
    assert!(solid_at(&mut guest, w, 2000.0));
    // Uncut Geometry takes it off, and the warning goes with it.
    run(&mut s, "uncut_geometry", json!({"target": w, "cutter": c}));
    assert!(s.model.wall(w).unwrap().void_cuts.is_empty());
    assert!(!s.model.warnings().iter().any(|x| x.contains("Cut Geometry")), "{:?}", s.model.warnings());
}

/// A level-based cutter passes through two overlapping occurrences of the same target type.
fn check_project_void_target(category: &str) {
    use crate::face_void_tests::plumb;

    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let panel = json!([[0, -1000], [3000, -1000], [3000, 1000], [0, 1000]]);
    if category == "component" {
        run(
            &mut s,
            "family",
            json!({"name":"Cut target panel","types":{"A":{}},
            "forms":[{"profile":panel,"from":1050,"to":1250}]}),
        );
    }
    let mut target = |x: i32, dz: i32| {
        let params = if category == "component" {
            json!({"family":"Cut target panel","type":"A","at":[x,0],"offset":dz})
        } else {
            let mut p = json!({"boundary":[[x,-1000],[x+3000,-1000],[x+3000,1000],[x,1000]],"offset":1150+dz,"level":LEVEL});
            if category == "roof" {
                p["slope"] = json!(0);
                p["overhang"] = json!(0);
            }
            p
        };
        id_of(&run(&mut s, category, params))
    };
    let first = target(0, 0);
    let second = target(500, 40);

    // Each ray sees only the named owner's triangles. The two owners overlap both at the cutter
    // and 800 mm to its east, where a cut must leave the selected target solid.
    let hits = |s: &Session| {
        [(first, 1500.), (second, 1500.), (first, 2300.), (second, 2300.)]
            .map(|(owner, x)| plumb(s, owner, x, 0.).into_iter().map(|z| (z * 1000.).round() as i64).collect::<Vec<_>>())
    };
    let solid = hits(&s);
    assert!(solid.iter().all(|v| v.len() >= 2), "{category}: both occurrences must be present at both rays: {solid:?}");
    let low = solid[..2].iter().flatten().min().unwrap();
    let high = solid[..2].iter().flatten().max().unwrap();
    assert!(high - low < 600_000, "{category}: both targets must fit inside the cutter");
    let middle = (*low as f64 + *high as f64) / 2000.;
    let cutter = id_of(&run(&mut s, "component", json!({"family":"Cutter","at":[1500,0],"offset":middle - 1200.})));
    assert_eq!(hits(&s), solid, "{category}: merely placing the cutter must leave both targets solid");

    let mut drilled = solid.clone();
    drilled[0].clear();
    run(&mut s, "cut_geometry", json!({"target":first,"cutter":cutter}));
    assert_eq!(hits(&s), drilled, "{category}: only the selected occurrence has a through hole");

    let file = s.model.to_json().unwrap();
    assert_eq!(serde_json::from_str::<Value>(&file).unwrap()["format"], crate::model::FORMAT);
    let (reopened, left_out) = crate::model::Model::read(&file).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    let mut reopened_session = Session::new();
    reopened_session.model = reopened.into();
    assert_eq!(hits(&reopened_session), drilled, "{category}: persistent cut");
    let mut before: Value = serde_json::from_str(&file).unwrap();
    before["elements"][&first.to_string()].as_object_mut().unwrap().remove("void_cuts");
    let (before, left_out) = crate::model::Model::read(&before.to_string()).unwrap();
    assert!(left_out.is_empty());
    reopened_session.model = before.into();
    assert_eq!(hits(&reopened_session), solid, "{category}: a FORMAT 22 file without the extension");
    // Embedding the cutter in the target's IFC frame keeps only that occurrence cut on reimport.
    for schema in [crate::ifc::Schema::Ifc2x3, crate::ifc::Schema::Ifc4, crate::ifc::Schema::Ifc4x3] {
        let text = crate::ifc::export_as(&s.model, crate::ifc::Origin::Internal, schema);
        assert_eq!(text.matches(crate::ifc::PROJECT_VOID).count(), 1);
        let imported = crate::import::ifc(text.as_bytes(), "project void").unwrap();
        let (a, b) = (imported.model.elements.id(s.model.guid(first)).unwrap(), imported.model.elements.id(s.model.guid(second)).unwrap());
        let mut t = Session::new();
        t.model = imported.model.into();
        assert!(plumb(&t, a, 1500.0, 0.0).is_empty(), "{category} {schema:?} at cut");
        for (id, x) in [(b, 1500.0), (a, 2300.0), (b, 2300.0)] {
            assert!(plumb(&t, id, x, 0.0).len() >= 2, "{category} {schema:?} owner {id} at {x}");
        }
        assert!(t.model.elements.values().all(|e| !matches!(e, Element::Shaft(_))));
    }

    run(&mut s, "uncut_geometry", json!({"target":first,"cutter":cutter}));
    assert_eq!(hits(&s), solid, "{category}: uncut restores the selected target");
    let mut other = solid.clone();
    other[1].clear();
    run(&mut s, "cut_geometry", json!({"target":second,"cutter":cutter}));
    assert_eq!(hits(&s), other, "{category}: the same cutter can select the other occurrence");
    run(&mut s, "undo", json!({}));
    assert_eq!(hits(&s), solid, "{category}: undo restores the second occurrence");
}

#[test]
fn project_void_target_floor() {
    check_project_void_target("floor");
}

#[test]
fn project_void_target_roof() {
    check_project_void_target("roof");
}

#[test]
fn project_void_target_ceiling() {
    check_project_void_target("ceiling");
}

#[test]
fn project_void_target_component() {
    check_project_void_target("component");
}

#[test]
fn reciprocal_component_cuts_use_each_tools_authored_void_and_recover_on_delete_and_undo() {
    use crate::face_void_tests::plumb;
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name":"Perforated beams","types":{"A":{}},
      "options":{"cut_with_voids_when_loaded":true},
      "forms":[{"profile":[[-1200,-400],[1200,-400],[1200,400],[-1200,400]],"from":0,"to":300},
               {"void":true,"cuts":"host","profile":[[-100,-180],[100,-180],[100,180],[-100,180]],"from":-100,"to":450}]}),
    );
    let a = place(&mut s, "Perforated beams", [1000.0, 100.0]);
    let b = place(&mut s, "Perforated beams", [1800.0, 100.0]);
    for (target, cutter) in [(a, b), (b, a)] {
        cut(&mut s, target, cutter).unwrap();
    }
    assert!(plumb(&s, a, 1800.0, 100.0).is_empty() && plumb(&s, b, 1000.0, 100.0).is_empty());
    assert_eq!(plumb(&s, a, 1000.0, 100.0).len(), 2);
    assert_eq!(plumb(&s, b, 1800.0, 100.0).len(), 2);
    let file = s.model.to_json().unwrap();
    let (round, left) = crate::model::Model::read(&file).unwrap();
    assert!(left.is_empty());
    round.check().unwrap();
    run(&mut s, "delete", json!({"ids":[b]}));
    assert_eq!(plumb(&s, a, 1800.0, 100.0).len(), 2);
    run(&mut s, "undo", json!({}));
    assert!(plumb(&s, a, 1800.0, 100.0).is_empty());
    let copies = run(&mut s, "copy", json!({"ids":[a,b],"by":[0,4000]}));
    let ids: Vec<_> = copies["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    for (i, j) in [(0, 1), (1, 0)] {
        assert_eq!(s.model.elements.get(ids[i]).unwrap().void_cuts().unwrap(), &[s.model.guid(ids[j])]);
    }
    let mut dst = crate::model::Model::new("inserted");
    let made = crate::insert::insert(&mut dst, &round, &[a, b]).unwrap();
    for (i, j) in [(a, b), (b, a)] {
        assert_eq!(dst.elements.get(made.ids[&i]).unwrap().void_cuts().unwrap(), &[dst.guid(made.ids[&j])]);
    }
}

#[test]
fn component_void_uses_rotated_mirrored_target_axes_in_ifc_and_plan() {
    use crate::face_void_tests::plumb;
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    run(
        &mut s,
        "family",
        json!({"name":"Slotted frame","types":{"A":{}},"forms":[{"profile":[[0,0],[2800,0],[2800,1100],[0,1100]],"from":1000,"to":1450}]}),
    );
    let t = id_of(&run(&mut s, "component", json!({"family":"Slotted frame","at":[6000,2500],"angle":90,"mirrored":true})));
    let tool = place(&mut s, "Cutter", [6500.0, 3800.0]);
    cut(&mut s, t, tool).unwrap();
    assert!(plumb(&s, t, 6500.0, 3800.0).is_empty());
    assert_eq!(plumb(&s, t, 6500.0, 4450.0).len(), 2);
    let v = View { scale: 0.3, cx: 6500.0, cy: 3800.0, width: 1250, height: 900, angle: 0.0 };
    let d = render::draw(&s.model, LEVEL, v);
    assert!(d.pick_all(v.px(P2(6300.0, 3800.0)), 2.0).contains(&t), "hole edge belongs to the cut occurrence");
    assert!(!d.pick_all(v.px(P2(6500.0, 3800.0)), 2.0).contains(&t), "no face or diagonal across the aperture");
    for schema in [crate::ifc::Schema::Ifc2x3, crate::ifc::Schema::Ifc4, crate::ifc::Schema::Ifc4x3] {
        let text = crate::ifc::export_as(&s.model, crate::ifc::Origin::Internal, schema);
        let imported = crate::import::ifc(text.as_bytes(), "rotated target").unwrap().model;
        let id = imported.elements.id(s.model.guid(t)).unwrap();
        let mut t = Session::new();
        t.model = imported.into();
        assert!(plumb(&t, id, 6500.0, 3800.0).is_empty(), "{schema:?}");
        assert_eq!(plumb(&t, id, 6500.0, 4450.0).len(), 2, "{schema:?}");
    }
}

#[test]
fn a_nonwall_cut_accepts_a_closed_reversed_mesh_and_leaves_an_open_sheet_dormant() {
    use crate::face_void_tests::plumb;
    let mut s = Session::new();
    cutter_family(&mut s, "Template", true);
    let f = &s.model.families["Template"];
    let mut mesh = f.face_voids(&f.values("A", &Default::default()).unwrap()).unwrap().remove(0);
    for tri in &mut mesh {
        tri.swap(1, 2);
    }
    let open = &mesh[1..];
    let forms = |m: &[[crate::view3d::P3; 3]]| json!([{"void":true,"cuts":"host","mesh":m}]);
    run(&mut s, "family", json!({"name":"Mesh tool","types":{"A":{}},"options":{"cut_with_voids_when_loaded":true},"forms":forms(open)}));
    let cutter = place(&mut s, "Mesh tool", [1500., 0.]);
    let floor = id_of(&run(&mut s, "floor", json!({"boundary":[[0,-1000],[3000,-1000],[3000,1000],[0,1000]],"level":LEVEL,"offset":1150})));
    assert!(cut(&mut s, floor, cutter).is_err());
    assert!(s.model.elements.get(floor).unwrap().void_cuts().unwrap().is_empty());
    assert_eq!(plumb(&s, floor, 1511., 17.).len(), 2);

    run(&mut s, "family", json!({"name":"Mesh tool","forms":forms(&mesh)}));
    cut(&mut s, floor, cutter).unwrap();
    assert!(plumb(&s, floor, 1511., 17.).is_empty());

    run(&mut s, "family", json!({"name":"Mesh tool","forms":forms(open)}));
    assert_eq!(plumb(&s, floor, 1511., 17.).len(), 2);
    assert!(crate::view3d::reaching_voids(&s.model, floor).is_empty());
    assert_eq!(s.model.elements.get(floor).unwrap().void_cuts().unwrap(), &[s.model.guid(cutter)]);
}

#[test]
fn explicit_floor_opening_and_an_ordinary_storey_shaft_keep_their_distinct_ifc_scope() {
    use crate::face_void_tests::plumb;
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let mut floor =
        |offset| id_of(&run(&mut s, "floor", json!({"boundary":[[0,-1000],[4000,-1000],[4000,1000],[0,1000]],"offset":offset})));
    let a = floor(1200);
    let b = floor(1240);
    let tool = place(&mut s, "Cutter", [1000.0, 0.0]);
    cut(&mut s, a, tool).unwrap();
    run(&mut s, "shaft", json!({"boundary":[[2300,-300],[2700,-300],[2700,300],[2300,300]]}));
    let imported = crate::import::ifc(crate::ifc::export(&s.model).as_bytes(), "shaft and project void").unwrap().model;
    let (a, b) = (imported.elements.id(s.model.guid(a)).unwrap(), imported.elements.id(s.model.guid(b)).unwrap());
    assert_eq!(imported.elements.values().filter(|e| matches!(e, Element::Shaft(_))).count(), 1);
    let mut t = Session::new();
    t.model = imported.into();
    assert!(plumb(&t, a, 1000.0, 0.0).is_empty());
    assert_eq!(plumb(&t, b, 1000.0, 0.0).len(), 2);
    assert!(plumb(&t, a, 2500.0, 0.0).is_empty() && plumb(&t, b, 2500.0, 0.0).is_empty());
}

/// Two exactly coincident slabs and two exactly coincident turned, mirrored panels. IFC readers
/// can verify both gross and net volume for each individual occurrence from the ordinary export.
#[test]
fn project_void_exchange_keeps_coincident_occurrences_separate_in_three_schemas() {
    let mut s = Session::new();
    cutter_family(&mut s, "Cutter", true);
    let slab = json!({"boundary":[[0,-1000],[3000,-1000],[3000,1000],[0,1000]],"offset":1150});
    let floor = id_of(&run(&mut s, "floor", slab.clone()));
    let floor_copy = id_of(&run(&mut s, "floor", slab));
    let tool = place(&mut s, "Cutter", [1500.0, 0.0]);
    cut(&mut s, floor, tool).unwrap();
    run(
        &mut s,
        "family",
        json!({"name":"Display panel","types":{"A":{}},"forms":[{"profile":[[0,0],[2800,0],[2800,1100],[0,1100]],"from":1000,"to":1450}]}),
    );
    let panel = json!({"family":"Display panel","at":[6000,2500],"angle":90,"mirrored":true});
    let selected = id_of(&run(&mut s, "component", panel.clone()));
    let other = id_of(&run(&mut s, "component", panel));
    let tool = place(&mut s, "Cutter", [6500.0, 3800.0]);
    cut(&mut s, selected, tool).unwrap();
    let owners = [("floor", floor), ("neighbor_floor", floor_copy), ("panel", selected), ("neighbor_panel", other)];
    for schema in [crate::ifc::Schema::Ifc2x3, crate::ifc::Schema::Ifc4, crate::ifc::Schema::Ifc4x3] {
        let text = crate::ifc::export_as(&s.model, crate::ifc::Origin::Internal, schema);
        assert_eq!(text.matches(crate::ifc::PROJECT_VOID).count(), 2);
        let imported = crate::import::ifc(text.as_bytes(), "coincident explicit cuts").unwrap();
        for (role, id) in owners {
            let partner = imported.model.elements.id(s.model.guid(id)).unwrap();
            assert_eq!(
                imported.model.elements.get(partner).and_then(Element::void_cuts).unwrap().len(),
                usize::from(!role.starts_with("neighbor"))
            );
        }
        if let Some(dir) = std::env::var_os("BIMCRAFT_PROJECT_VOID_IFC").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("{}.ifc", schema.name())), text).unwrap();
            let ids = owners.map(|(role, id)| (role, s.model.guid(id).to_string()));
            std::fs::write(dir.join("occurrences.json"), serde_json::to_vec(&std::collections::BTreeMap::from(ids)).unwrap()).unwrap();
        }
    }
}

#[test]
fn explicit_openings_follow_the_material_owners_in_one_shared_assembly() {
    use crate::face_void_tests::plumb;
    for (folder, base) in [("nested-only", None), ("nested-mixed", Some(1000)), ("nested-clear", Some(400))] {
        let root_cut = base == Some(1000);
        let mut s = Session::new();
        cutter_family(&mut s, "Cutter", true);
        let profile = json!([[-1000, -900], [1000, -900], [1000, 900], [-1000, 900]]);
        let forms = base.map_or_else(|| json!([]), |from| json!([{"profile":profile,"from":from,"to":from+100}]));
        run(&mut s, "family", json!({"name":"Assembly","types":{"A":{}},"forms":forms}));
        let child = json!({"category":"generic","shared":true,"types":{"A":{}},"forms":[{"profile":profile,"from":1200,"to":1400}]});
        run(&mut s, "family", json!({"name":"Assembly","nest":{"definition":child,"name":"Panel"}}));
        run(&mut s, "family", json!({"name":"Assembly","nested_instance":{"family":"Panel","type":"A","at":[0,0]}}));
        let selected = place(&mut s, "Assembly", [1500., 0.]);
        let other = place(&mut s, "Assembly", [1500., 0.]);
        let cutter = place(&mut s, "Cutter", [1500., 0.]);
        cut(&mut s, selected, cutter).unwrap();
        let child = |id| s.model.nested_in(s.model.guid(id))[0].0;
        let owners = [("root", selected), ("neighbor_root", other), ("child", child(selected)), ("neighbor_child", child(other))];
        for schema in [crate::ifc::Schema::Ifc2x3, crate::ifc::Schema::Ifc4, crate::ifc::Schema::Ifc4x3] {
            let text = crate::ifc::export_as(&s.model, crate::ifc::Origin::Internal, schema);
            assert_eq!(text.matches(crate::ifc::PROJECT_VOID).count(), 1 + usize::from(root_cut), "{schema:?}");
            let read = crate::import::ifc(text.as_bytes(), "shared occurrence cut").unwrap();
            assert!(read.skipped.iter().any(|said| said.contains("aggregate-level Cut Geometry")), "{:?}", read.skipped);
            let mut imported = Session::new();
            imported.model = read.model.into();
            for (role, id) in owners {
                if base.is_none() && role.ends_with("root") {
                    continue;
                }
                let host = imported.model.elements.id(s.model.guid(id)).unwrap();
                let selected = role == "child" || role == "root" && root_cut;
                let cuts = imported.model.elements.get(host).and_then(Element::void_cuts).unwrap();
                assert_eq!(cuts.len(), usize::from(selected), "{schema:?} {role}");
                assert_eq!(plumb(&imported, host, 1511., 17.).len(), if selected { 0 } else { 2 }, "{schema:?} {role}");
                assert_eq!(plumb(&imported, host, 2111., 17.).len(), 2, "{schema:?} {role}");
            }
            if let Some(dir) = std::env::var_os("BIMCRAFT_PROJECT_VOID_IFC") {
                let dir = std::path::PathBuf::from(dir).join(folder);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!("{}.ifc", schema.name())), text).unwrap();
                let ids = owners.map(|(role, id)| (role, s.model.guid(id)));
                std::fs::write(dir.join("occurrences.json"), serde_json::to_vec(&std::collections::BTreeMap::from(ids)).unwrap()).unwrap();
            }
        }
    }
}

#[test]
fn a_project_cut_splits_a_painted_face_without_painting_the_new_sides() {
    use crate::component_paint_tests::{gstr, paint, project};
    use crate::render::Rgb;
    let (mut s, target) = project();
    paint(&mut s, target, json!({"side": gstr(1)}), json!("Red"));
    run(
        &mut s,
        "family",
        json!({"name": "Slot", "category": "generic", "types": {"A": {}}, "options": {"cut_with_voids_when_loaded": true},
            "forms": [{"void": true, "profile": [[450, -100], [550, -100], [550, 600], [450, 600]], "from": -10, "to": 310}]}),
    );
    let tool = place(&mut s, "Slot", [0.0, 0.0]);
    cut(&mut s, target, tool).unwrap();
    let scene = crate::view3d::Scene::new(&s.model);
    let look = crate::graphics::Look::of_3d(&s.model);
    let mut red = [false; 2];
    let mut hole = false;
    for t in scene.facets(&look).filter(|t| t.owner == target) {
        let painted = t.color == Rgb(220, 30, 30);
        let side = t.corners.iter().all(|q| q[1].abs() < 1e-6);
        assert_eq!(painted, side, "only the original face is red");
        if side {
            red[0] |= t.corners.iter().all(|q| q[0] <= 450.0 + 1e-6);
            red[1] |= t.corners.iter().all(|q| q[0] >= 550.0 - 1e-6);
        }
        hole |= t.corners.iter().all(|q| (q[0] - 450.0).abs() < 1e-6);
    }
    assert!(hole && red == [true, true]);

    // A project void creates sides with no family face key. Whole-component paint covers those too,
    // while the surviving parts of the individually painted face still take precedence.
    run(&mut s, "paint", json!({"id": target, "face": "all", "material": "Blue"}));
    let scene = crate::view3d::Scene::new(&s.model);
    let look = crate::graphics::Look::of_3d(&s.model);
    let mut blue_cut = false;
    for t in scene.facets(&look).filter(|t| t.owner == target) {
        let side = t.corners.iter().all(|q| q[1].abs() < 1e-6);
        assert_eq!(t.color, if side { Rgb(220, 30, 30) } else { Rgb(30, 40, 220) }, "{:?}", t.corners);
        blue_cut |= t.corners.iter().all(|q| (q[0] - 450.0).abs() < 1e-6);
    }
    assert!(blue_cut);
}
