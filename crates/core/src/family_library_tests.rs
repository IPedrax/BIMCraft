//! The family library: its files found and listed, drawn without loading, and what one brings into a project.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family_library as library;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn scratch(test: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("bimcraft-family-library-{test}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(dir.join("Seating/Stools")).unwrap();
    dir
}

/// A box of a family, of a material its file brings and one it doesn't need.
fn stool() -> Value {
    json!({
        "name": "Stool", "category": "furniture",
        "parameters": [{"name": "Height", "value": 450}, {"name": "Seat Material", "kind": "material", "value": "Clay"}],
        "types": {"Low": {"Height": 300}, "High": {}},
        "forms": [{"code": "[box(400, 300, p.Height).material(p.Seat_Material), box(9, 9, 9).material(\"Tin\")]"}],
        "materials": {"Clay": {"color": [190, 122, 92]}, "Tin": {"color": [170, 172, 176]}, "Unused": {"color": [1, 2, 3]}, "Broken": {"colour": 5}}
    })
}

#[test]
fn a_folder_is_listed_by_its_folders_and_what_is_no_family_left_out() {
    let dir = scratch("list");
    std::fs::write(dir.join("Seating/Stools/Stool.bimf"), stool().to_string()).unwrap();
    std::fs::write(dir.join("Seating/Broken.bimf"), "{").unwrap();
    std::fs::write(dir.join("Seating/Notes.txt"), "not one").unwrap();
    let mut s = Session::new();
    let r = run(&mut s, "family_library", json!({"path": dir}));
    assert_eq!(r["folders"], json!(["Seating/Stools"]));
    let f = r["families"].as_array().unwrap();
    assert_eq!(f.len(), 1, "{r}");
    assert_eq!((&f[0]["name"], &f[0]["category"], &f[0]["types"]), (&json!("Stool"), &json!("furniture"), &json!(["High", "Low"])));
    let count = |s: &mut Session, p: Value| run(s, "family_library", p)["families"].as_array().map_or(0, Vec::len);
    assert_eq!(count(&mut s, json!({"path": dir, "folder": "Seating"})), 1);
    assert_eq!(count(&mut s, json!({"path": dir, "folder": "Seat"})), 0, "a folder's name whole");
    assert_eq!(count(&mut s, json!({"path": dir, "query": "stool LOW"})), 1);
    assert_eq!(count(&mut s, json!({"path": dir, "query": "stool sofa"})), 0);
    assert!(s.model.families.get("Stool").is_none(), "listing loads nothing");
    assert!(s.execute("family_library", &json!({"path": dir.join("none")})).is_err());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_family_file_brings_the_materials_it_is_made_of_and_the_projects_own_stay() {
    let dir = scratch("materials");
    let file = dir.join("Stool.bimf");
    std::fs::write(&file, stool().to_string()).unwrap();
    let mut s = Session::new();
    let r = run(&mut s, "family", json!({"path": file}));
    assert_eq!(r["warnings"], json!([]), "{r}");
    assert_eq!(s.model.materials["Clay"].color, [190, 122, 92]);
    assert_eq!(s.model.materials["Tin"].color, [170, 172, 176], "named only in its code");
    assert!(!s.model.materials.contains_key("Unused"), "only what the family is made of");
    // Undone with the family, one step.
    run(&mut s, "undo", json!({}));
    assert!(!s.model.materials.contains_key("Clay") && !s.model.families.contains_key("Stool"));
    // A project's own Clay stays as it is.
    run(&mut s, "material", json!({"name": "Clay", "color": [9, 9, 9]}));
    run(&mut s, "family", json!({"path": file}));
    assert_eq!(s.model.materials["Clay"].color, [9, 9, 9]);
    // Nested, its materials come too.
    let mut n = Session::new();
    run(&mut n, "family", json!({"name": "Test Desk", "parameters": [], "types": {"A": {}}, "forms": [{"code": "box(9, 9, 9)"}]}));
    run(&mut n, "family", json!({"name": "Test Desk", "nest": {"path": file}}));
    assert_eq!(n.model.materials["Clay"].color, [190, 122, 92]);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_files_family_is_drawn_alone_filling_its_picture_and_nothing_is_loaded() {
    let dir = scratch("picture");
    let file = dir.join("Stool.bimf");
    std::fs::write(&file, stool().to_string()).unwrap();
    for side in [library::Side::Plan, library::Side::Front, library::Side::Round] {
        let px = library::picture(&file, Some("High"), side, 120, 90).unwrap();
        assert_eq!(px.len(), 120 * 90 * 4);
        let row = |y: usize| (0..120).filter(|x| px[(y * 120 + x) * 4..][..3].iter().any(|c| *c < 200)).count();
        let inked: Vec<usize> = (0..90).filter(|y| row(*y) > 0).collect();
        let tall = inked.last().unwrap() - inked.first().unwrap();
        assert!(tall > 55, "{side:?}: {tall} of 90 px");
    }
    let mut s = Session::new();
    let before = s.model.families.len();
    run(&mut s, "render", json!({"file": file, "bare": true, "width": 60, "height": 60}));
    assert_eq!(s.model.families.len(), before);
    assert!(library::picture(&file, Some("None"), library::Side::Plan, 60, 60).is_err());
    std::fs::remove_dir_all(dir).ok();
}

/// Every family BIMCraft comes with: named as its file, sound, of materials it brings, and each type of it built and placed.
#[test]
fn every_family_of_the_library_loads_and_builds_each_of_its_types() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/families");
    let all = library::list(&root);
    let files = |d: &std::path::Path| {
        fn count(d: &std::path::Path) -> usize {
            std::fs::read_dir(d).unwrap().flatten().map(|e| if e.path().is_dir() { count(&e.path()) } else { 1 }).sum()
        }
        count(d)
    };
    assert_eq!(all.len(), files(&root), "a file of the library isn't a family");
    assert!(all.len() > 100);
    let mut names = std::collections::BTreeSet::new();
    for e in &all {
        assert!(names.insert(e.name.clone()), "two families named {}", e.name);
        assert_eq!(e.path.file_stem().unwrap().to_string_lossy(), e.name.as_str());
    }
    // Four at a time: each family loads into a project of its own.
    let parts: Vec<Vec<&library::Entry>> = (0..4).map(|n| all.iter().skip(n).step_by(4).collect()).collect();
    let wrong: Vec<String> = std::thread::scope(|t| {
        let runs: Vec<_> = parts.iter().map(|p| t.spawn(|| p.iter().flat_map(|e| wrong_with(e)).collect::<Vec<_>>())).collect();
        runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What is wrong with a family of the library, loaded into an empty project and each of its types placed.
fn wrong_with(e: &library::Entry) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut s = Session::new();
    let starters = s.model.families.len();
    let known: Vec<String> = s.model.materials.keys().cloned().collect();
    let r = run(&mut s, "family", json!({"path": e.path}));
    if s.model.families.len() != starters + 1 {
        wrong.push(format!("{}: a starter family has its name", e.name));
    }
    // A casing, a sill or a shutter's box stands proud of its wall on purpose.
    let proud = |w: &Value| w.as_str().is_some_and(|w| w.contains("mm thick across the wall"));
    for w in r["warnings"].as_array().into_iter().flatten().filter(|w| !proud(w)) {
        wrong.push(format!("{}: {w}", e.name));
    }
    let f = &s.model.families[&e.name];
    for m in f.materials() {
        let plain = !known.contains(&m.to_string()) && s.model.materials[m] == crate::model::Material::default();
        if plain {
            wrong.push(format!("{}: its file doesn't bring `{m}`", e.name));
        }
    }
    if f.category == crate::family::Category::Generic {
        wrong.push(format!("{}: a generic family: say what it is in ci/family_library/categories.py", e.name));
    }
    let hosted = f.category.hosted();
    if hosted {
        run(&mut s, "wall", json!({"points": [[0, 0], [200_000, 0]], "height": 6000}));
    }
    for (i, t) in e.types.iter().enumerate() {
        let at = json!([9000.0 * (i as f64 + 0.7), 0.0]);
        let kind = if hosted { e.category.as_str() } else { "component" };
        if let Err(x) = s.execute(kind, &json!({"family": e.name, "type": t, "at": at})) {
            wrong.push(format!("{} : {t}: {x}", e.name));
        }
    }
    wrong
}
