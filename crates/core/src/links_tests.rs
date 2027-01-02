//! Manage Links through the commands every front end drives: `links` lists each file the project reads from elsewhere, by
//! kind, with its path, its status and the instances that place it.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::engine::Session;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A folder of this test's own, empty.
fn dir(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-links-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A box of walls saved in `dir` as `name` (a .bimc or an .ifc): its path.
fn architect(dir: &std::path::Path, name: &str) -> String {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}));
    let path = dir.join(name).to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": path}));
    path
}

/// A DXF of one line, in `dir`: its path.
fn drawing(dir: &std::path::Path, name: &str) -> String {
    let text = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1000\n21\n0\n0\nENDSEC\n0\nEOF\n";
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

fn ids(row: &Value) -> Vec<u64> {
    row["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

#[test]
fn two_links_of_one_file_are_one_row_with_two_instances() {
    let dir = dir("two");
    let path = architect(&dir, "Architecture.bimc");
    let mut s = Session::new();
    let a = run(&mut s, "link", json!({"path": path}))["id"].as_u64().unwrap();
    let b = run(&mut s, "link", json!({"path": path, "name": "Architecture East", "at": [20_000, 0]}))["id"].as_u64().unwrap();
    let v = run(&mut s, "links", json!({}));
    let rows = v["projects"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{v}");
    let row = &rows[0];
    assert_eq!(row["name"], "Architecture");
    assert_eq!(row["path"], path);
    assert_eq!(row["path_type"], "absolute");
    assert_eq!(row["status"], "loaded");
    assert_eq!(row["instances"], 2);
    assert_eq!(ids(row), vec![a, b]);
    assert_eq!(row["names"], json!(["Architecture", "Architecture East"]), "each instance by its own name");
    // Every tab is there, the empty ones too, so a front end draws each.
    for kind in ["ifc", "cad", "pdf", "images", "clouds", "models"] {
        assert_eq!(v[kind], json!([]), "{kind}: {v}");
    }
}

#[test]
fn a_link_whose_file_is_gone_is_not_found() {
    let dir = dir("gone");
    let path = architect(&dir, "Gone.bimc");
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    let v = run(&mut s, "links", json!({}));
    assert_eq!(v["projects"][0]["status"], "not found", "{v}");
}

#[test]
fn a_link_saved_beside_the_project_is_relative() {
    let dir = dir("relative");
    architect(&dir, "Structure.bimc");
    let mut s = Session::new();
    run(&mut s, "save", json!({"path": dir.join("Host.bimc").to_string_lossy()}));
    run(&mut s, "link", json!({"path": "Structure.bimc"}));
    let v = run(&mut s, "links", json!({}));
    let row = &v["projects"][0];
    assert_eq!((row["path"].clone(), row["path_type"].clone()), (json!("Structure.bimc"), json!("relative")), "{v}");
    assert_eq!(row["resolved"], dir.join("Structure.bimc").to_string_lossy().as_ref());
    assert_eq!(row["status"], "loaded");
}

#[test]
fn an_ifc_link_is_on_the_ifc_tab() {
    let dir = dir("ifc");
    let path = architect(&dir, "Survey.ifc");
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path}));
    let v = run(&mut s, "links", json!({}));
    assert_eq!(v["projects"], json!([]), "{v}");
    assert_eq!((v["ifc"][0]["name"].clone(), v["ifc"][0]["instances"].clone()), (json!("Survey"), json!(1)), "{v}");
}

#[test]
fn cad_drawings_are_linked_or_imported_with_their_instances() {
    let dir = dir("cad");
    let linked = drawing(&dir, "Site.dxf");
    let imported = drawing(&dir, "Detail.dxf");
    let mut s = Session::new();
    let a = run(&mut s, "import_cad", json!({"path": linked, "link": true}))["id"].as_u64().unwrap();
    let b = run(&mut s, "import_cad", json!({"cad": "Site", "at": [5000, 0]}))["id"].as_u64().unwrap();
    run(&mut s, "import_cad", json!({"path": imported}));
    let v = run(&mut s, "links", json!({"kind": "cad"}));
    assert!(v.get("projects").is_none(), "`kind` answers its tab alone: {v}");
    let rows = v["cad"].as_array().unwrap();
    let site = rows.iter().find(|r| r["name"] == "Site").unwrap();
    assert_eq!((site["status"].clone(), site["instances"].clone(), ids(site)), (json!("loaded"), json!(2), vec![a, b]), "{v}");
    assert_eq!(site["path"], linked);
    let detail = rows.iter().find(|r| r["name"] == "Detail").unwrap();
    assert_eq!(detail["status"], "imported", "{v}");
    assert_eq!(detail["path"], Value::Null, "an import keeps no path: {v}");
}

#[test]
fn a_kind_it_has_no_tab_for_is_refused() {
    let mut s = Session::new();
    let e = s.execute("links", &json!({"kind": "dwf"})).unwrap_err();
    assert!(e.contains("projects, ifc, cad, pdf, images, clouds or models"), "{e}");
}

/// The corners of the box `r` says a view is cut to.
fn corners(r: &Value) -> ([f64; 3], [f64; 3]) {
    let at = |k: &str| std::array::from_fn(|i| r[k][i].as_f64().unwrap_or_else(|| panic!("{k} of {r}")));
    (at("min"), at("max"))
}

/// Issue 1207: a section box turned on is fitted round what the 3D view draws, its links' elements too, with nothing or
/// with little of the project's own beside them.
#[test]
fn a_section_box_is_fitted_round_the_links_too() {
    let dir = dir("section-box");
    let path = architect(&dir, "Architecture.bimc");
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path, "at": [20_000, 0]}));
    let (lo, hi) = corners(&run(&mut s, "section_box", json!({})));
    assert!((lo[0] - 19_600.0).abs() < 1.0 && (hi[0] - 28_400.0).abs() < 1.0, "300 mm clear of the link's walls: {lo:?} {hi:?}");
    // Beside a small wall of the project's own, round the two.
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path, "at": [20_000, 0]}));
    run(&mut s, "wall", json!({"points": [[0, 0], [1000, 0]]}));
    let (lo, hi) = corners(&run(&mut s, "section_box", json!({})));
    assert!(lo[0] <= -300.0 && hi[0] > 28_300.0 && hi[1] > 6300.0, "{lo:?} {hi:?}");
    // An unloaded link isn't drawn, so it isn't boxed.
    let mut s = Session::new();
    let link = run(&mut s, "link", json!({"path": path}))["id"].clone();
    run(&mut s, "unload", json!({"id": link}));
    let e = s.execute("section_box", &json!({})).unwrap_err();
    assert!(e.contains("nothing in the project"), "{e}");
}

/// Issue 1207: what a view doesn't limit is the extent of what is drawn, links too; what it limits is still its own.
#[test]
fn orient_to_view_boxes_the_links_too() {
    let dir = dir("orient");
    let path = architect(&dir, "Architecture.bimc");
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path, "at": [20_000, 0]}));
    run(&mut s, "wall", json!({"points": [[0, 0], [1000, 0]]}));
    let r = run(&mut s, "orient_to_view", json!({"to": "Level 1"}));
    let (lo, hi) = corners(&r["section_box"]);
    assert!(lo[0] <= -300.0 && hi[0] > 28_300.0 && hi[1] > 6300.0, "{r}");
    let level = s.model.view_named("Level 1").unwrap();
    assert_eq!(hi[2], s.model.plan_range(level).cut, "its cut plane is its own: {r}");
    // A section looking north without a far clip reaches the link's far wall.
    let id = run(&mut s, "section", json!({"start": [-1000, 3000], "end": [30_000, 3000]}))["id"].clone();
    run(&mut s, "modify", json!({"id": id, "depth": null}));
    let r = run(&mut s, "orient_to_view", json!({"to": id}));
    assert!(corners(&r["section_box"]).1[1] > 6300.0, "{r}");
}

/// How many walls the views draw: the project's and its links'.
fn walls_seen(s: &Session) -> usize {
    let seen = crate::link::seen(&s.model);
    seen.elements.values().filter(|e| matches!(e, crate::model::Element::Wall(_))).count()
}

#[test]
fn an_unloaded_link_draws_nothing_and_stays_unloaded_when_the_project_opens() {
    let dir = dir("unload");
    let path = architect(&dir, "Architecture.bimc");
    let mut s = Session::new();
    let a = run(&mut s, "link", json!({"path": path}))["id"].as_u64().unwrap();
    run(&mut s, "link", json!({"path": path, "name": "Architecture East", "at": [20_000, 0]}));
    assert_eq!(walls_seen(&s), 8);
    // Unloading one instance unloads its file, as Revit unloads a link's type: both instances go.
    let v = run(&mut s, "unload", json!({"id": a}));
    assert_eq!(v["unloaded"], json!(["Architecture", "Architecture East"]), "{v}");
    assert_eq!(walls_seen(&s), 0);
    let row = run(&mut s, "links", json!({"kind": "projects"}))["projects"][0].clone();
    assert_eq!((row["status"].clone(), row["instances"].clone()), (json!("unloaded"), json!(2)), "it stays where it stands: {row}");
    // Saved and opened again, it isn't read.
    let host = dir.join("Host.bimc").to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": host}));
    let mut t = Session::new();
    run(&mut t, "open", json!({"path": host}));
    assert_eq!(walls_seen(&t), 0, "an unloaded link isn't read when the project opens");
    assert!(t.model.loaded.is_empty());
    // Reload loads it again, both instances.
    let v = run(&mut t, "reload", json!({"id": a}));
    assert_eq!(v["reloaded"], json!(["Architecture", "Architecture East"]), "{v}");
    assert_eq!(walls_seen(&t), 8);
    assert_eq!(run(&mut t, "links", json!({"kind": "projects"}))["projects"][0]["status"], "loaded");
}

#[test]
fn unload_is_undone_and_reload_of_all_leaves_an_unloaded_link_alone() {
    let dir = dir("unload-undo");
    let a_path = architect(&dir, "A.bimc");
    let b_path = architect(&dir, "B.bimc");
    let mut s = Session::new();
    let a = run(&mut s, "link", json!({"path": a_path}))["id"].as_u64().unwrap();
    run(&mut s, "link", json!({"path": b_path, "at": [20_000, 0]}));
    run(&mut s, "unload", json!({"id": a}));
    assert_eq!(walls_seen(&s), 4);
    let v = run(&mut s, "reload", json!({}));
    assert_eq!(v["reloaded"], json!(["B"]), "reloading every link reads those that are loaded: {v}");
    assert_eq!(walls_seen(&s), 4);
    run(&mut s, "undo", json!({}));
    assert_eq!(walls_seen(&s), 8, "undo loads it again");
}

#[test]
fn unload_names_a_link() {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [1000, 0]]}));
    let wall = *s.model.elements.keys().last().unwrap();
    let e = s.execute("unload", &json!({"id": wall})).unwrap_err();
    assert!(e.contains("is not a link"), "{e}");
}

#[test]
fn reload_from_reads_another_file_for_every_instance() {
    let dir = dir("reload-from");
    let old = architect(&dir, "Scheme A.bimc");
    // Scheme B is one wall.
    let mut b = Session::new();
    run(&mut b, "wall", json!({"points": [[0, 0], [5000, 0]]}));
    let new = dir.join("Scheme B.bimc").to_string_lossy().into_owned();
    run(&mut b, "save", json!({"path": new}));
    let mut s = Session::new();
    let a = run(&mut s, "link", json!({"path": old}))["id"].as_u64().unwrap();
    run(&mut s, "link", json!({"path": old, "name": "East", "at": [20_000, 0]}));
    let v = run(&mut s, "reload_from", json!({"id": a, "path": new}));
    assert_eq!((v["path"].clone(), v["links"].clone()), (json!(new), json!(["Scheme A", "East"])), "{v}");
    assert_eq!(walls_seen(&s), 2, "both instances draw the new file");
    let rows = run(&mut s, "links", json!({"kind": "projects"}))["projects"].clone();
    assert_eq!((rows[0]["name"].clone(), rows[0]["instances"].clone()), (json!("Scheme B"), json!(2)), "{rows}");
    assert_eq!(s.model.loaded.keys().collect::<Vec<_>>(), vec![&new], "the old file's model is let go");
    // A file that can't be read changes nothing.
    let e = s.execute("reload_from", &json!({"id": a, "path": dir.join("missing.bimc").to_string_lossy()})).unwrap_err();
    assert!(e.starts_with("reload_from"), "{e}");
    assert_eq!(run(&mut s, "links", json!({"kind": "projects"}))["projects"][0]["path"], new);
    // Undone, it reads the old file again.
    run(&mut s, "undo", json!({}));
    assert_eq!(walls_seen(&s), 8);
}

#[test]
fn reload_from_takes_an_unloaded_link_back() {
    let dir = dir("reload-from-unloaded");
    let old = architect(&dir, "A.bimc");
    let new = architect(&dir, "B.bimc");
    let mut s = Session::new();
    let a = run(&mut s, "link", json!({"path": old}))["id"].as_u64().unwrap();
    run(&mut s, "unload", json!({"id": a}));
    run(&mut s, "reload_from", json!({"id": a, "path": new}));
    assert_eq!(walls_seen(&s), 4);
    assert_eq!(run(&mut s, "links", json!({"kind": "projects"}))["projects"][0]["status"], "loaded");
}

#[test]
fn reload_cad_from_another_drawing() {
    let dir = dir("cad-from");
    let first = drawing(&dir, "Site.dxf");
    let text = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1000\n21\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n0\n21\n1000\n0\nENDSEC\n0\nEOF\n";
    let second = dir.join("Site rev B.dxf");
    std::fs::write(&second, text).unwrap();
    let second = second.to_string_lossy().into_owned();
    let mut s = Session::new();
    run(&mut s, "import_cad", json!({"path": first, "link": true}));
    let v = run(&mut s, "reload_cad", json!({"cad": "Site", "path": second}));
    assert_eq!((v["changed"].clone(), v["entities"].clone()), (json!(true), json!(2)), "{v}");
    assert_eq!(run(&mut s, "links", json!({"kind": "cad"}))["cad"][0]["path"], second);
    // An imported drawing can be reloaded from a file too: it is linked to it from then on.
    let imported = drawing(&dir, "Detail.dxf");
    run(&mut s, "import_cad", json!({"path": imported}));
    run(&mut s, "reload_cad", json!({"cad": "Detail", "path": imported}));
    let rows = run(&mut s, "links", json!({"kind": "cad"}))["cad"].clone();
    let detail = rows.as_array().unwrap().iter().find(|r| r["name"] == "Detail").unwrap().clone();
    assert_eq!(detail["status"], "loaded", "{rows}");
}

/// An OBJ of one object, `name`, a triangle `size` m wide, in `dir`: its path.
fn model(dir: &std::path::Path, file: &str, name: &str, size: f64) -> String {
    let text = format!("o {name}\nv 0 0 0\nv {size} 0 0\nv 0 0 -{size}\nf 1 2 3\n");
    let path = dir.join(file);
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn a_3d_model_is_listed_with_its_families_and_reloaded() {
    let dir = dir("models");
    let path = model(&dir, "Bench.obj", "Bench", 1.0);
    let mut s = Session::new();
    let v = run(&mut s, "import_mesh", json!({"path": path}));
    let component = v["components"][0].as_u64().unwrap();
    let rows = run(&mut s, "links", json!({"kind": "models"}))["models"].clone();
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    let row = &rows[0];
    assert_eq!(
        (row["name"].clone(), row["families"].clone(), row["status"].clone()),
        (json!("Bench.obj"), json!(["Bench"]), json!("loaded"))
    );
    assert_eq!((row["instances"].clone(), ids(row)), (json!(1), vec![component]));
    let before = s.model.families["Bench"].forms[0].mesh.clone();
    // The file changes: the triangle is twice as wide. Reload rebuilds the family about where it stood.
    model(&dir, "Bench.obj", "Bench", 2.0);
    let v = run(&mut s, "reload_mesh", json!({"path": path}));
    assert_eq!((v["reloaded"].clone(), v["missing"].clone()), (json!(["Bench"]), json!([])), "{v}");
    let after = s.model.families["Bench"].forms[0].mesh.clone();
    assert_ne!(before, after);
    assert_eq!(before[0][0], after[0][0], "the corner the file didn't move stays where it was");
    // Reload From another file, whose object of that name it reads.
    let other = model(&dir, "Bench v2.obj", "Bench", 3.0);
    let v = run(&mut s, "reload_mesh", json!({"path": path, "from": other}));
    assert_eq!(v["path"], other, "{v}");
    assert_eq!(run(&mut s, "links", json!({"kind": "models"}))["models"][0]["path"], other);
    // A file without the object leaves the family as it was.
    let empty = model(&dir, "Chair.obj", "Chair", 1.0);
    let v = run(&mut s, "reload_mesh", json!({"path": other, "from": empty}));
    assert_eq!(v["missing"], json!(["Bench"]), "{v}");
    std::fs::remove_file(&empty).unwrap();
    let e = s.execute("reload_mesh", &json!({"path": "nowhere.obj"})).unwrap_err();
    assert!(e.contains("no family"), "{e}");
}

/// A plan of level 1, wide enough for two houses side by side.
fn plan(s: &Session) -> crate::render::Drawing {
    let view = crate::render::View { angle: 0.0, scale: 0.03, cx: 14_000.0, cy: 3000.0, width: 1000, height: 300 };
    crate::render::draw(&crate::link::seen(&s.model), s.model.levels()[0].0, view)
}

/// The darkest channel of any pixel of the drawing between `x` mm, its PNG read back.
fn darkest(d: &crate::render::Drawing, x: [f64; 2]) -> u8 {
    use crate::geom::P2;
    let pm = tiny_skia::Pixmap::decode_png(&crate::render::png(d).unwrap()).unwrap();
    let [from, to] = x.map(|x| d.view.px(P2(x, 0.0)).0 as usize);
    let rows = pm.pixels().chunks(pm.width() as usize);
    rows.flat_map(|row| &row[from..to]).map(|c| c.red().min(c.green()).min(c.blue())).min().unwrap()
}

/// Where each of [`twice`]'s houses stands in plan, x mm.
const WEST: [f64; 2] = [-500.0, 8500.0];
const EAST: [f64; 2] = [15_500.0, 24_500.0];

/// The project that links `path` twice, the second 16 m east: the links' ids.
fn twice(path: &str) -> (Session, [u64; 2]) {
    let mut s = Session::new();
    let a = run(&mut s, "link", json!({"path": path}))["id"].as_u64().unwrap();
    let b = run(&mut s, "link", json!({"path": path, "at": [16_000, 0]}))["id"].as_u64().unwrap();
    (s, [a, b])
}

#[test]
fn a_link_is_drawn_pixel_for_pixel_as_the_same_walls_of_the_project() {
    let dir = dir("same");
    let path = architect(&dir, "House.bimc");
    let mut own = Session::new();
    run(&mut own, "open", json!({"path": path}));
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path}));
    assert_eq!(crate::render::png(&plan(&s)).unwrap(), crate::render::png(&plan(&own)).unwrap(), "in plan");
    let image = |s: &Session| {
        let m = crate::link::seen(&s.model);
        let scene = crate::view3d::Scene::new(&m);
        let cam = scene.fit(30.0, 30.0, 200, 150);
        let image = scene.render_in(&cam, &[], &crate::graphics::Look::of_3d(&m));
        (0..200).flat_map(|x| (0..150).map(move |y| (x, y))).map(|(x, y)| image.color(f64::from(x), f64::from(y))).collect::<Vec<_>>()
    };
    assert!(image(&s) == image(&own), "in 3D");
}

#[test]
fn a_view_halftones_a_link_type_or_one_of_its_links_and_hides_either() {
    let dir = dir("halftone");
    let path = architect(&dir, "House.bimc");
    let (mut s, [a, b]) = twice(&path);
    let dark = |s: &Session| (darkest(&plan(s), WEST), darkest(&plan(s), EAST));
    let (full, _) = dark(&s);
    assert_eq!(dark(&s), (full, full));
    assert!(full < 60);
    let say = |s: &mut Session, links: Value| run(s, "graphics", json!({"view": "Level 1", "links": links}));
    say(&mut s, json!({b.to_string(): {"halftone": true}}));
    let (west, east) = dark(&s);
    assert!(west == full && east > 100, "one link alone: {west} {east}");
    say(&mut s, json!({b.to_string(): null, "House": {"halftone": true}}));
    let (west, east) = dark(&s);
    assert!(west > 100 && east > 100, "both, by their type: {west} {east}");
    say(&mut s, json!({"House": null, a.to_string(): {"hidden": true}}));
    assert_eq!(dark(&s), (255, full), "one hidden");
    let v = say(&mut s, json!({a.to_string(): null, "House": {"hidden": true}}));
    assert_eq!(v["links"]["types"]["House"], json!({"hidden": true}), "{v}");
    assert_eq!(dark(&s), (255, 255), "both");
    say(&mut s, json!({"House": null}));
    assert!(crate::graphics::graphics_of(&s.model, s.model.levels()[0].0).unwrap().links.is_empty(), "nothing said is nothing kept");
    let e = s.execute("graphics", &json!({"view": "Level 1", "links": {"Barn": {"hidden": true}}})).unwrap_err();
    assert!(e.contains("no link type"), "{e}");
    let e = s.execute("graphics", &json!({"view": "Level 1", "links": {"House": {"half": true}}})).unwrap_err();
    assert!(e.contains("half"), "{e}");
}

#[test]
fn a_template_says_how_links_show_in_the_views_that_follow_it() {
    let dir = dir("template");
    let path = architect(&dir, "House.bimc");
    let (mut s, [a, _]) = twice(&path);
    run(&mut s, "template", json!({"name": "Base", "controls": ["links"], "links": {"House": {"halftone": true}}}));
    run(&mut s, "graphics", json!({"view": "Level 1", "template": "Base"}));
    assert!(darkest(&plan(&s), WEST) > 100);
    let e = s.execute("graphics", &json!({"view": "Level 1", "links": {a.to_string(): {"hidden": true}}})).unwrap_err();
    assert!(e.contains("Base"), "the template's to change: {e}");
    run(&mut s, "template", json!({"name": "Base", "links": {"House": null}}));
    assert!(darkest(&plan(&s), WEST) < 60);
}

#[test]
fn a_links_own_display_settings_go_in_place_of_the_host_views() {
    let dir = dir("custom");
    let path = architect(&dir, "House.bimc");
    let (mut s, [a, b]) = twice(&path);
    let dark = |s: &Session| (darkest(&plan(s), WEST), darkest(&plan(s), EAST));
    let (full, _) = dark(&s);
    let say = |s: &mut Session, p: Value| run(s, "graphics", p);
    // The type hides its walls, and one link of it goes by the host view.
    say(&mut s, json!({"view": "Level 1", "links": {"House": {"display": {"by": "custom", "model": {"wall": {"hidden": true}}}}}}));
    assert_eq!(dark(&s), (255, 255));
    say(&mut s, json!({"view": "Level 1", "links": {a.to_string(): {"display": {"by": "host_view"}}}}));
    assert_eq!(dark(&s), (full, 255));
    // The host view hides walls, its own and that link's; one with its own categories shows them.
    say(&mut s, json!({"view": "Level 1", "hide": ["walls"], "links": {b.to_string(): {"display": {"by": "custom", "model": {}}}}}));
    assert_eq!(dark(&s), (255, full));
    // A filter of the host view reaches a link unless its settings say none.
    say(&mut s, json!({"view": "Level 1", "reset": true}));
    run(&mut s, "filter", json!({"name": "All walls", "categories": ["wall"]}));
    say(&mut s, json!({"view": "Level 1", "filters": [{"filter": "All walls", "hidden": true}]}));
    assert_eq!(dark(&s), (255, 255));
    say(&mut s, json!({"view": "Level 1", "links": {b.to_string(): {"display": {"by": "custom", "no_filters": true}}}}));
    assert_eq!(dark(&s), (255, full));
    // Whole categories alone: the parts of one show for every element of a view alike.
    let p = json!({"view": "Level 1", "links": {"House": {"display": {"by": "custom", "model": {"dooropening": {"hidden": true}}}}}});
    assert!(s.execute("graphics", &p).unwrap_err().contains("dooropening"));
}

#[test]
fn a_file_linked_again_is_one_more_link_of_its_type_and_the_type_goes_with_its_last() {
    let dir = dir("types");
    let path = architect(&dir, "House.bimc");
    let (mut s, [a, b]) = twice(&path);
    assert_eq!(s.model.link_types.len(), 1);
    assert_eq!(run(&mut s, "links", json!({}))["projects"][0]["names"], json!(["House", "House 2"]), "named apart");
    run(&mut s, "graphics", json!({"view": "Level 1", "links": {"House": {"halftone": true}, b.to_string(): {"hidden": true}}}));
    let links = |s: &Session| crate::graphics::graphics_of(&s.model, s.model.levels()[0].0).unwrap().links.clone();
    let copy = run(&mut s, "copy", json!({"ids": [a], "by": [0, 9000]}))["ids"][0].as_u64().unwrap();
    assert_eq!(s.model.link_types.len(), 1, "a copy is one more");
    run(&mut s, "delete", json!({"ids": [b, copy]}));
    assert!(links(&s).instances.is_empty() && links(&s).types.contains_key("House"));
    run(&mut s, "delete", json!({"ids": [a]}));
    assert!(s.model.link_types.is_empty() && links(&s).is_empty() && s.model.loaded.is_empty());
    run(&mut s, "undo", json!({}));
    assert!(s.model.link_types.contains_key("House") && links(&s).types.contains_key("House"));
    assert!(darkest(&plan(&s), WEST) < 255, "drawn again");
}

#[test]
fn what_views_say_of_links_is_kept_by_a_file_and_follows_a_type_reloaded_from_another() {
    let dir = dir("kept");
    let path = architect(&dir, "House.bimc");
    let other = architect(&dir, "House v2.bimc");
    let (mut s, [a, b]) = twice(&path);
    run(&mut s, "graphics", json!({"view": "Level 1", "links": {"House": {"halftone": true}, b.to_string(): {"underlay": true}}}));
    let file = dir.join("Host.bimc").to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": file}));
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": file}));
    let links = |s: &Session| crate::graphics::graphics_of(&s.model, s.model.levels()[0].0).unwrap().links.clone();
    assert_eq!(links(&back), links(&s));
    assert!(darkest(&plan(&back), EAST) > 100);
    run(&mut back, "reload_from", json!({"id": a, "path": other}));
    let names: Vec<&String> = back.model.link_types.keys().collect();
    assert_eq!(names, ["House v2"]);
    assert!(links(&back).types.contains_key("House v2"), "{:?}", links(&back));
    assert!(darkest(&plan(&back), WEST) > 100);
}

#[test]
fn a_file_of_format_97_opens_with_a_type_for_each_path_and_its_links_in_full_colour() {
    let dir = dir("format97");
    let path = architect(&dir, "House.bimc");
    let (mut s, _) = twice(&path);
    let file = dir.join("Old.bimcraft");
    run(&mut s, "save", json!({"path": file.to_string_lossy()}));
    let mut old: Value = serde_json::to_value(&*s.model).unwrap();
    old["format"] = json!(97);
    old.as_object_mut().unwrap().remove("link_types");
    let mut made_old = 0;
    for e in old["elements"].as_object_mut().unwrap().values_mut().filter(|e| e["category"] == "link") {
        e.as_object_mut().unwrap().remove("type");
        e["path"] = json!(path);
        made_old += 1;
    }
    assert_eq!(made_old, 2);
    let (m, _) = crate::model::Model::read(&old.to_string()).unwrap();
    let links: Vec<_> = m.elements.values().filter_map(|e| if let crate::model::Element::Link(l) = e { Some(l) } else { None }).collect();
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|l| l.type_name == "House" && m.link_path(l) == path), "{links:?}");
    assert_eq!(m.link_types.len(), 1);
    assert!(m.check().is_ok());
    std::fs::write(&file, old.to_string()).unwrap();
    let mut back = Session::new();
    run(&mut back, "open", json!({"path": file.to_string_lossy()}));
    assert!(darkest(&plan(&back), WEST) < 60, "no halftone is made up for it");
}

#[test]
fn a_halftoned_link_is_lighter_in_a_dxf_too() {
    let dir = dir("dxf");
    let path = architect(&dir, "House.bimc");
    let mut s = Session::new();
    run(&mut s, "link", json!({"path": path}));
    let out = dir.join("plan.dxf").to_string_lossy().into_owned();
    let colours = |s: &mut Session| {
        run(s, "export", json!({"format": "dxf", "view": "Level 1", "path": out, "overwrite": true}));
        let text = std::fs::read_to_string(&out).unwrap();
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        lines.chunks(2).filter(|p| p[0] == "420").map(|p| p[1].to_string()).collect::<std::collections::BTreeSet<_>>()
    };
    let before = colours(&mut s);
    run(&mut s, "graphics", json!({"view": "Level 1", "links": {"House": {"halftone": true}}}));
    let after = colours(&mut s);
    assert!(!before.is_empty() && before != after, "{before:?} {after:?}");
}
