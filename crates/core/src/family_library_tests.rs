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
    // Eight at a time: each family loads into a project of its own.
    let parts: Vec<Vec<&library::Entry>> = (0..8).map(|n| all.iter().skip(n).step_by(8).collect()).collect();
    let wrong: Vec<String> = std::thread::scope(|t| {
        let runs: Vec<_> = parts.iter().map(|p| t.spawn(|| p.iter().flat_map(|e| wrong_with(e)).collect::<Vec<_>>())).collect();
        runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A decorative column has a `Height` of each one's own, so it stands between two levels; a structural one is a component, as
/// tall as it says.
#[test]
fn a_column_of_the_library_is_held_between_levels_and_loads_again_unchanged() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/families");
    let of = |category: &str| library::list(&root).into_iter().filter(|e| e.category == category).collect::<Vec<_>>();
    let (decorative, structural) = (of("column"), of("structuralcolumn"));
    assert!(decorative.len() > 5 && structural.len() > 5);
    for e in &decorative {
        let mut s = Session::new();
        run(&mut s, "family", json!({"path": e.path}));
        assert!(s.model.families[&e.name].top_level().is_some(), "{}", e.name);
        let again = run(&mut s, "family", json!({"path": e.path, "overwrite": "version", "dry_run": true}));
        assert_eq!(again["overwritten"], json!(false), "{}: loading it again asks nothing", e.name);
        let id = run(&mut s, "column", json!({"family": e.name, "at": [0, 0], "level": 100000}))["id"].as_u64().unwrap();
        let rise = |s: &Session| {
            let Some(crate::model::Element::Component(c)) = s.model.elements.get(id) else { panic!("{}", e.name) };
            assert!(c.top_level.is_some(), "{}", e.name);
            c.params[crate::family::HEIGHT].as_f64().unwrap()
        };
        let was = rise(&s);
        run(&mut s, "modify", json!({"id": id, "top_offset": 250}));
        assert_eq!(rise(&s), was + 250.0, "{}", e.name);
    }
    let e = &structural[0];
    let mut s = Session::new();
    run(&mut s, "family", json!({"path": e.path}));
    assert!(s.model.families[&e.name].top_level().is_none());
    let id = run(&mut s, "component", json!({"family": e.name, "at": [0, 0]}))["id"].as_u64().unwrap();
    assert_eq!(crate::graphics::named_category(&s.model, s.model.elements.get(id).unwrap()), "structuralcolumn");
    let refused = s.execute("column", &json!({"family": e.name, "at": [0, 0]})).unwrap_err();
    assert!(refused.contains("isn't a column family"), "{refused}");
}

/// The families of a service's category that join nothing.
const UNJOINED: [&str; 1] = ["Fire Extinguisher"];

/// What is wrong with a family's connectors, type by type: one missing where a service comes in, one that isn't on the
/// object (nothing of it within 3 mm), or one whose pipe, duct or cable would run into the object it leaves.
fn wrong_joins(name: &str, f: &crate::family::Family, types: &[String]) -> Vec<String> {
    use crate::family::{Category, ConnectorKind};
    let served = matches!(
        f.category,
        Category::Plumbing
            | Category::Drain
            | Category::Mechanical
            | Category::Lighting
            | Category::Equipment
            | Category::AudioVisual
            | Category::FireProtection
            | Category::FireAlarm
    );
    let mut wrong = Vec::new();
    if served && f.connectors.is_empty() && !UNJOINED.contains(&name) {
        wrong.push(format!("{name}: no connector, though a service comes to it"));
    }
    for t in types.iter().filter(|_| !f.connectors.is_empty()) {
        let none = std::collections::BTreeMap::new();
        let tris: Vec<[[f64; 3]; 3]> = f.pieces(&f.values(t, &none).unwrap()).unwrap().into_iter().flat_map(|p| p.tris).collect();
        for c in f.connector_values(t, &none).unwrap() {
            let who = format!("{name} : {t}: {}", c.name);
            let (Some(at), Some(way)) = (c.at, c.direction) else {
                wrong.push(format!("{who}: no place or no direction"));
                continue;
            };
            if matches!(c.kind, ConnectorKind::Pipe | ConnectorKind::Duct) && c.size.is_none() && c.width.is_none() {
                wrong.push(format!("{who}: no size"));
            }
            let mut off = nearest(at, &tris);
            // A duct on an opening, a chimney's flue, has nothing at its middle: its rim is on the object.
            if let (true, ConnectorKind::Duct, Some(size)) = (off > 3.0, c.kind, c.size) {
                off = rim(at, way, size / 2.0).into_iter().map(|p| nearest(p, &tris)).fold(0.0, f64::max);
            }
            if off > 3.0 {
                wrong.push(format!("{who}: {off:.0} mm off the object, at {at:?}"));
            }
            if let Some(d) = tris.iter().filter_map(|t| ahead(at, way, t)).filter(|d| (3.0..60.0).contains(d)).reduce(f64::min) {
                wrong.push(format!("{who}: faces into the object, {d:.0} mm on, at {at:?}"));
            }
        }
    }
    wrong
}

fn less(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Eight points round a circle about `at` that faces `way`.
fn rim(at: [f64; 3], way: [f64; 3], r: f64) -> Vec<[f64; 3]> {
    let side = cross(way, if way[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] });
    let long = dot(side, side).sqrt();
    let u = side.map(|v| v / long);
    let v = cross(way, u);
    (0..8)
        .map(|i| (f64::from(i) * 45.0).to_radians().sin_cos())
        .map(|(s, c)| std::array::from_fn(|k| at[k] + r * (c * u[k] + s * v[k])))
        .collect()
}

/// How far `p` is from the nearest of `tris`.
fn nearest(p: [f64; 3], tris: &[[[f64; 3]; 3]]) -> f64 {
    // No nearer than the box round it, which is quick to know.
    let box_off = |t: &[[f64; 3]; 3]| {
        (0..3).map(|k| (t[0][k].min(t[1][k]).min(t[2][k]) - p[k]).max(p[k] - t[0][k].max(t[1][k]).max(t[2][k]))).fold(0.0, f64::max)
    };
    tris.iter().fold(f64::MAX, |best, t| if box_off(t) >= best { best } else { best.min(away(p, t)) })
}

/// How far `p` is from a triangle.
fn away(p: [f64; 3], t: &[[f64; 3]; 3]) -> f64 {
    let n = cross(less(t[1], t[0]), less(t[2], t[0]));
    let long = dot(n, n).sqrt();
    let over = (0..3).all(|i| dot(cross(less(t[(i + 1) % 3], t[i]), less(p, t[i])), n) >= 0.0);
    if long > 1e-9 && over {
        return (dot(less(p, t[0]), n) / long).abs();
    }
    (0..3)
        .map(|i| {
            let (a, e) = (less(p, t[i]), less(t[(i + 1) % 3], t[i]));
            let k = (dot(a, e) / dot(e, e).max(1e-12)).clamp(0.0, 1.0);
            let d = less(a, [e[0] * k, e[1] * k, e[2] * k]);
            dot(d, d).sqrt()
        })
        .fold(f64::MAX, f64::min)
}

/// How far on from `p`, going `way`, a triangle is met.
fn ahead(p: [f64; 3], way: [f64; 3], t: &[[f64; 3]; 3]) -> Option<f64> {
    let (a, b) = (less(t[1], t[0]), less(t[2], t[0]));
    let h = cross(way, b);
    let k = dot(a, h);
    if k.abs() < 1e-9 {
        return None;
    }
    let s = less(p, t[0]);
    let u = dot(s, h) / k;
    let q = cross(s, a);
    let v = dot(way, q) / k;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0).then(|| dot(b, q) / k)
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
    wrong.extend(wrong_joins(&e.name, f, &e.types));
    let f = f.clone();
    let hosted = f.category.hosted();
    if hosted {
        run(&mut s, "wall", json!({"points": [[0, 0], [200_000, 0]], "height": 6000}));
    }
    for (i, t) in e.types.iter().enumerate() {
        let at = json!([9000.0 * (i as f64 + 0.7), 0.0]);
        // A column goes up from its level to the one above.
        let column = f.category == crate::family::Category::Column;
        let kind = if hosted || column { e.category.as_str() } else { "component" };
        if let Err(x) = s.execute(kind, &json!({"family": e.name, "type": t, "at": at})) {
            wrong.push(format!("{} : {t}: {x}", e.name));
        }
    }
    wrong
}
