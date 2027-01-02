//! Shared nested instances as elements of their own (T6b): each component of a family placing an instance of a shared nested
//! family exposes it as an element, turned and mirrored with its host, scheduled and counted among the components, tagged,
//! written to IFC aggregated into its host, and found again by its GUID after the file is saved and read; nothing of it is
//! in the file. An instance of a family that isn't shared stays part of its host.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::engine::Session;
use crate::ids::Id;
use crate::model::{Element, Model};
use crate::nested_elements::NestedElement;
mod ifc_metadata;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A handle `W` wide, as a family file holds it, shared or not.
fn handle(shared: bool) -> Value {
    json!({"category": "generic", "shared": shared, "parameters": [{"name": "W", "value": 40}], "types": {"Lever": {}},
           "forms": [{"profile": [[0, 0], ["W", 0], ["W", 20], [0, 20]], "to": 30}]})
}

/// A cabinet 600 wide whose handle (shared, or not) is placed at (100, 50), as wide as a tenth of the cabinet, and a
/// component of it at (5000, 0), turned 90 degrees.
fn cabinet(shared: bool) -> (Session, Id) {
    cabinet_with(handle(shared))
}

/// [`cabinet`], its handle the family `definition` holds.
fn cabinet_with(definition: Value) -> (Session, Id) {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "category": "furniture", "parameters": [{"name": "Width", "value": 600}],
               "types": {"Small": {"Width": 600}},
               "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}),
    );
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"definition": definition, "name": "Handle"}}));
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50], "params": {"W": "Width / 10"}}}),
    );
    let id = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [5000, 0], "angle": 90}))["id"].as_u64().unwrap();
    (s, id)
}

/// The nested elements of the model, by id.
fn nested(m: &Model) -> Vec<(Id, NestedElement)> {
    m.elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Nested(n) => Some((*id, n.clone())),
            _ => None,
        })
        .collect()
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

#[test]
fn a_shared_nested_instance_is_an_element_turned_and_mirrored_with_its_host() {
    let (mut s, host) = cabinet(true);
    let found = nested(&s.model);
    assert_eq!(found.len(), 1, "one element for the handle of the one cabinet");
    let (id, n) = &found[0];
    assert_eq!(n.host, s.model.guid(host));
    assert_eq!((n.family.as_str(), n.type_name.as_str()), ("Handle", "Lever"));
    assert_eq!(n.path, vec![s.model.families["Cabinet"].nested_instances[0].guid]);
    // (100, 50) in the cabinet's axes, turned 90 degrees about (5000, 0): (4950, 100); its x along the cabinet's y.
    assert!(near(n.origin, [4950.0, 100.0, 0.0]), "{:?}", n.origin);
    assert!(near(n.axes[0], [0.0, 1.0, 0.0]), "{:?}", n.axes);
    // Its own solids: the handle, 60 wide (a tenth of 600), where it stands; the cabinet's aren't among them.
    let pieces = s.model.nested_pieces(n);
    assert_eq!(pieces.len(), 1);
    let ys: Vec<f64> = pieces[0].tris.iter().flatten().map(|p| p[1]).collect();
    let (lo, hi) = ys.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| (a.min(*y), b.max(*y)));
    assert!((lo - 100.0).abs() < 1e-6 && (hi - 160.0).abs() < 1e-6, "{lo} to {hi}");
    // Its element is in the selection's words: a component of family Handle.
    let json = crate::commands::element_json(&s.model, *id);
    assert_eq!((json["category"].as_str(), json["family"].as_str()), (Some("nested"), Some("Handle")));
    // Mirrored across y = 0, the host takes it along: (4950, -100), its axes left-handed. The same element, by its GUID.
    let guid = s.model.guid(*id);
    run(&mut s, "mirror", json!({"ids": [host], "axis": [[0, 0], [10000, 0]]}));
    let (after, n) = nested(&s.model).pop().unwrap();
    assert_eq!(s.model.guid(after), guid);
    assert!(near(n.origin, [4950.0, -100.0, 0.0]), "{:?}", n.origin);
    let [x, y, z] = n.axes;
    let cross = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    assert!(cross[0] * z[0] + cross[1] * z[1] + cross[2] * z[2] < 0.0, "mirrored: {:?}", n.axes);
    // Undone, it is where it was.
    run(&mut s, "undo", json!({}));
    assert!(near(nested(&s.model)[0].1.origin, [4950.0, 100.0, 0.0]));
}

#[test]
fn a_shared_nested_element_is_scheduled_and_counted_among_the_components() {
    let (mut s, _) = cabinet(true);
    run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0]}));
    let r = run(&mut s, "schedule", json!({"name": "By Family", "category": "component", "fields": ["Family", "Type", "Count"]}));
    let rows = r["rows"].as_array().unwrap().clone();
    let count = |family: &str| rows.iter().filter(|row| row[0] == json!(family)).map(|row| row[2].as_f64().unwrap()).sum::<f64>();
    assert_eq!(count("Cabinet"), 2.0, "{rows:?}");
    assert_eq!(count("Handle"), 2.0, "a handle for each cabinet: {rows:?}");
    // The rows pick what they list: the handles' are the nested elements.
    let handles: Vec<Id> = nested(&s.model).into_iter().map(|(id, _)| id).collect();
    let listed: Vec<Id> =
        r["elements"].as_array().unwrap().iter().flat_map(|ids| ids.as_array().unwrap().iter().map(|v| v.as_u64().unwrap())).collect();
    assert!(handles.iter().all(|h| listed.contains(h)), "{listed:?} lists {handles:?}");
}

#[test]
fn a_tag_on_a_shared_nested_element_survives_saving_and_reading_the_file() {
    let (mut s, host) = cabinet(true);
    let (id, _) = nested(&s.model)[0].clone();
    let guid = s.model.guid(id);
    let tag = run(&mut s, "tag", json!({"ids": [id]}))["ids"][0].as_u64().unwrap();
    assert_eq!(crate::schedule::field_text(&s.model, id, "Type").as_deref(), Some("Lever"), "what its tag shows");
    // Nothing of the element is in the file; the tag holds its GUID.
    let text = s.model.to_json().unwrap();
    assert!(!text.contains("\"category\":\"nested\""), "no nested element written");
    assert!(text.contains(&guid.to_string()), "the tag holds the element's GUID");
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    back.check().unwrap();
    let again = back.elements.id(guid).expect("the element, by the same GUID");
    assert!(matches!(back.elements.get(again), Some(Element::Nested(_))));
    let Some(Element::Tag(t)) = back.elements.get(back.elements.id(s.model.guid(tag)).unwrap()) else { panic!("the tag") };
    assert_eq!(t.host, guid);
    // Its host deleted, it goes, and its tag with it.
    run(&mut s, "delete", json!({"ids": [host]}));
    assert!(nested(&s.model).is_empty());
    assert!(!s.model.elements.values().any(|e| matches!(e, Element::Tag(_))));
}

#[test]
fn a_shared_nested_element_cant_be_deleted_apart_from_its_host() {
    let (mut s, _) = cabinet(true);
    let (id, _) = nested(&s.model)[0].clone();
    let e = s.execute("delete", &json!({"ids": [id]})).unwrap_err();
    assert!(e.contains("part of component"), "{e}");
}

#[test]
fn ifc_writes_a_shared_nested_element_of_its_own_aggregated_into_its_host() {
    let (s, host) = cabinet(true);
    let (id, _) = nested(&s.model)[0].clone();
    let file = crate::ifc::export(&s.model);
    let global = |id: Id| crate::ifc::compress(s.model.guid(id).as_u128());
    let entity = |gid: &str| {
        file.lines()
            .find(|l| l.contains(&format!("'{gid}'")) && !l.contains("IFCREL"))
            .and_then(|l| l.split('=').next())
            .map(str::to_string)
            .unwrap_or_else(|| panic!("an entity with GlobalId {gid}"))
    };
    let (whole, part) = (entity(&global(host)), entity(&global(id)));
    let aggregates = file.lines().filter(|l| l.contains("IFCRELAGGREGATES")).find(|l| l.contains(&format!(",{whole},(")));
    let aggregates = aggregates.unwrap_or_else(|| panic!("the cabinet aggregates its parts:\n{file}"));
    assert!(
        aggregates.contains(&format!("({part})")) || aggregates.contains(&format!("{part},")) || aggregates.contains(&format!(",{part})"))
    );
    // A part is in its whole, not in the storey.
    let contained = file
        .lines()
        .filter(|l| l.contains("IFCRELCONTAINEDINSPATIALSTRUCTURE"))
        .any(|l| l.contains(&format!("{part},")) || l.contains(&format!("{part})")));
    assert!(!contained, "the handle is in the cabinet, not in the storey");
    // The handle's solid is in its own body, not in the cabinet's too: one body each, both swept solids.
    let bodies = |file: &str| file.lines().filter(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains("'Body'")).count();
    let sets = |file: &str| file.lines().filter(|l| l.contains("IFCTRIANGULATEDFACESET")).count();
    assert_eq!((bodies(&file), sets(&file)), (2, 0));
    assert_eq!(file.lines().filter(|l| l.contains("'Body','SweptSolid'")).count(), 2);
    let line = file.lines().find(|l| l.starts_with(&format!("{part}="))).unwrap();
    assert!(line.contains("'Handle:Lever'"), "{line}");
    // Written as triangles, the handle's are its own face set.
    let flat = crate::ifc::exact::faceted(|| crate::ifc::export(&s.model));
    assert_eq!((bodies(&flat), sets(&flat)), (2, 2));
}

#[test]
fn an_instance_of_a_family_that_isnt_shared_stays_part_of_its_host() {
    let (s, host) = cabinet(false);
    assert!(nested(&s.model).is_empty());
    let Some(Element::Component(c)) = s.model.elements.get(host) else { panic!("a component") };
    assert!(s.model.component_pieces(c).iter().all(|p| p.nested.is_empty()));
    let file = crate::ifc::export(&s.model);
    assert!(!file.contains("'Handle:Lever'"));
    let r = crate::schedule::table(&s.model, &crate::model::Schedule { of: "component".into(), ..Default::default() }).unwrap();
    assert_eq!(r.ids.len(), 1, "the cabinet alone");
}

/// A project saved before T6b, with a component of a family that nests a shared one: it opens as it was, nothing left out,
/// its elements as the file has them, with the handle's element worked out beside them.
#[test]
fn a_file_from_before_opens_unchanged() {
    let (s, _) = cabinet(true);
    let mut old: Value = serde_json::from_str(&s.model.to_json().unwrap()).unwrap();
    // What a file from before holds: no nested elements, which no file ever does.
    assert!(old["elements"].as_object().unwrap().values().all(|e| e["category"] != "nested"));
    old["format"] = json!(crate::model::FORMAT);
    let text = old.to_string();
    let (m, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    m.check().unwrap();
    for k in old["elements"].as_object().unwrap().keys() {
        assert!(m.elements.get(k.parse::<Id>().unwrap()).is_some_and(|e| !matches!(e, Element::Nested(_))), "element {k}");
    }
    assert_eq!(nested(&m).len(), 1);
    let again: Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
    assert_eq!(again["elements"], old["elements"], "written back as it was");
    assert_eq!(again["families"], old["families"]);
}

/// In the plan, a click on the handle takes the cabinet; the handle comes next, for Tab to reach.
#[test]
fn a_plan_picks_the_host_first_and_its_shared_nested_instance_next() {
    let (s, host) = cabinet(true);
    let (id, n) = nested(&s.model)[0].clone();
    let view = crate::render::View { scale: 0.5, cx: 5000.0, cy: 300.0, width: 800, height: 800, angle: 0.0 };
    let d = crate::render::draw(&s.model, n.level, view);
    assert_eq!(d.nested.len(), 1);
    assert_eq!((d.nested[0].id, d.nested[0].host), (id, host));
    // The handle's middle: (100 + 30, 50 + 10) in the cabinet's axes, turned 90 degrees about (5000, 0).
    let at = view.px(crate::geom::P2(4940.0, 130.0));
    assert_eq!(d.pick_all(at, 3.0), vec![host, id]);
    assert_eq!(d.pick(at, 3.0), Some(host));
    // Away from it, only the cabinet.
    let off = view.px(crate::geom::P2(4700.0, 500.0));
    assert!(!d.pick_all(off, 3.0).contains(&id));
}

/// A tag's prims in a drawing: the box round them, their width and height in pixels.
fn tag_size(d: &crate::render::Drawing, tag: Id) -> (f32, f32) {
    let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for (prim, owner) in d.prims.iter().zip(&d.owners) {
        if *owner != Some(tag) {
            continue;
        }
        let pts: Vec<(f32, f32)> = match prim {
            crate::render::Prim::Fill { rings, .. } => rings.iter().flatten().copied().collect(),
            crate::render::Prim::Line { pts, .. } => pts.clone(),
            crate::render::Prim::Image { .. } | crate::render::Prim::Text { .. } => Vec::new(),
        };
        for (x, y) in pts {
            (lo[0], lo[1], hi[0], hi[1]) = (lo[0].min(x), lo[1].min(y), hi[0].max(x), hi[1].max(y));
        }
    }
    (hi[0] - lo[0], hi[1] - lo[1])
}

/// A tag on the handle is drawn as a tag on the cabinet is, at the same scale: the same height, its words its own.
#[test]
fn a_tag_on_a_shared_nested_element_is_drawn_as_one_on_a_component() {
    let (mut s, host) = cabinet(true);
    let (id, n) = nested(&s.model)[0].clone();
    let on_cabinet = run(&mut s, "tag", json!({"ids": [host], "offset": [0, 1500]}))["ids"][0].as_u64().unwrap();
    let on_handle = run(&mut s, "tag", json!({"ids": [id], "offset": [0, -1500]}))["ids"][0].as_u64().unwrap();
    for scale in [0.05, 0.35] {
        let view = crate::render::View { scale, cx: 5000.0, cy: 0.0, width: 1600, height: 1600, angle: 0.0 };
        let d = crate::render::draw(&s.model, n.level, view);
        let (a, b) = (tag_size(&d, on_cabinet), tag_size(&d, on_handle));
        assert!(a.1 > 0.0 && (a.1 - b.1).abs() < 0.01, "at {scale} px a mm: the cabinet's {a:?}, the handle's {b:?}");
    }
    let text = |tag: Id| match s.model.elements.get(tag) {
        Some(Element::Tag(t)) => s.model.tag_text(t),
        _ => String::new(),
    };
    assert_eq!((text(on_cabinet), text(on_handle)), ("Small".to_string(), "Lever".to_string()));
}

/// The handle is in the cabinet's phases and design option: a schedule's phase fields say them, as the cabinet's do.
#[test]
fn a_shared_nested_element_is_in_its_hosts_phases() {
    let (mut s, host) = cabinet(true);
    run(&mut s, "modify", json!({"id": host, "params": {"Phase Created": "Existing", "Phase Demolished": "New Construction"}}));
    let (id, _) = nested(&s.model)[0].clone();
    let params = s.model.elements.get(id).and_then(Element::params).cloned().unwrap_or_default();
    assert_eq!(params.get("Phase Created"), Some(&json!("Existing")));
    let r = run(
        &mut s,
        "schedule",
        json!({"name": "Phased", "category": "component", "fields": ["Family", "Phase Created", "Phase Demolished"]}),
    );
    let rows = r["rows"].as_array().unwrap();
    assert!(
        rows.iter().all(|row| row[1] == json!("Existing") && row[2] == json!("New Construction")),
        "the cabinet's and the handle's: {rows:?}"
    );
    // Its phase is its host's: set on it, it is refused, or changes nothing.
    let _ = s.execute("modify", &json!({"id": id, "params": {"Phase Created": "New Construction"}}));
    let params = s.model.elements.get(id).and_then(Element::params).cloned().unwrap_or_default();
    assert_eq!(params.get("Phase Created"), Some(&json!("Existing")));
}

/// A project inserted into itself: the cabinet comes in as a copy with a GUID of its own, and so does its handle, which
/// the copied tag follows.
#[test]
fn insert_from_file_brings_a_tag_on_a_shared_nested_element_onto_the_copys() {
    let (mut s, _) = cabinet(true);
    let (id, _) = nested(&s.model)[0].clone();
    run(&mut s, "tag", json!({"ids": [id]}));
    let path = std::env::temp_dir().join(format!("bimcraft-t6b-insert-{}.bimcraft", std::process::id()));
    let path = path.to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": path}));
    run(&mut s, "insert", json!({"path": path}));
    let _ = std::fs::remove_file(&path);
    let handles = nested(&s.model);
    assert_eq!(handles.len(), 2, "a handle for each cabinet");
    let tags: Vec<crate::ids::Guid> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Tag(t) => Some(t.host),
            _ => None,
        })
        .collect();
    assert_eq!(tags.len(), 2, "both tags kept");
    for (h, _) in &handles {
        assert!(tags.contains(&s.model.guid(*h)), "a tag on each handle");
    }
    assert_eq!(s.model.check(), Ok(()));
}

/// A linked project's cabinet, moved where the link puts it, takes its handle along.
#[test]
fn a_linked_cabinets_handle_stands_where_the_link_puts_it() {
    let (mut s, _) = cabinet(true);
    let path = std::env::temp_dir().join(format!("bimcraft-t6b-link-{}.bimcraft", std::process::id()));
    let path = path.to_string_lossy().into_owned();
    run(&mut s, "save", json!({"path": path}));
    let mut host = Session::new();
    run(&mut host, "link", json!({"path": path, "at": [1000, 2000]}));
    let _ = std::fs::remove_file(&path);
    let seen = crate::link::seen(&host.model);
    let found = nested(&seen);
    assert_eq!(found.len(), 1);
    assert!(near(found[0].1.origin, [5950.0, 2100.0, 0.0]), "{:?}", found[0].1.origin);
}

/// A shared nested family of plan symbols alone: a plan picks it by its lines, after its host.
#[test]
fn a_shared_nested_family_of_symbols_alone_is_picked_by_its_lines() {
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Desk", "category": "furniture", "types": {"D": {}},
               "forms": [{"profile": [[0, 0], [1200, 0], [1200, 600], [0, 600]], "to": 750}]}),
    );
    let mark = json!({"category": "generic", "shared": true, "types": {"X": {}}, "symbols": [{"line": [[0, 0], [300, 0]]}]});
    run(&mut s, "family", json!({"name": "Desk", "nest": {"definition": mark, "name": "Mark"}}));
    run(&mut s, "family", json!({"name": "Desk", "nested_instance": {"family": "Mark", "type": "X", "at": [100, 300]}}));
    let host = run(&mut s, "component", json!({"family": "Desk", "type": "D", "at": [0, 0]}))["id"].as_u64().unwrap();
    let (id, n) = nested(&s.model)[0].clone();
    let view = crate::render::View { scale: 0.5, cx: 600.0, cy: 300.0, width: 800, height: 800, angle: 0.0 };
    let d = crate::render::draw(&s.model, n.level, view);
    let at = view.px(crate::geom::P2(250.0, 300.0));
    assert_eq!(d.pick_all(at, 3.0), vec![host, id]);
    // Reflected ceiling plans have no host forms to bring the nested symbol into the view.
    for drawing in [crate::render::draw_ceiling(&s.model, n.level, view), crate::render::draw_ceiling_near(&s.model, n.level, view)] {
        assert_eq!(drawing.pick_all(at, 3.0), vec![host, id]);
    }
}

/// A cabinet whose handle, shared, stands proud of its front, 400 up: seen in an elevation looking north at it, the handle is
/// where it is drawn, after the cabinet.
#[test]
fn an_elevation_sees_a_shared_nested_instance_where_it_draws_it() {
    let (mut s, host) = cabinet(true);
    let g = s.model.families["Cabinet"].nested_instances[0].guid;
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "at": [250, -20], "offset": 400}}));
    run(&mut s, "rotate", json!({"ids": [host], "about": [5000, 0], "angle": -90}));
    let id = run(&mut s, "elevation", json!({"start": [4000, -2000], "end": [7000, -2000]}))["id"].as_u64().unwrap();
    let view = crate::render::View { scale: 0.5, cx: 1500.0, cy: 400.0, width: 800, height: 800, angle: 0.0 };
    let seen = s.model.nested_seen(host, &|p| crate::render::section_px(&s.model, id, view, p));
    assert_eq!(seen.len(), 1);
    // The handle, 60 wide (x 5250 to 5310), 400 to 430 up: 1280 along the line, 415 up.
    let at = view.px(crate::geom::P2(1280.0, 415.0));
    assert_eq!(crate::render::nested_at(&seen, at, 3.0), vec![seen[0].id]);
    assert!(crate::render::nested_at(&seen, view.px(crate::geom::P2(1100.0, 700.0)), 3.0).is_empty());
}

/// The handle stands proud of the cabinet's front, 400 up; the cabinet at (5000, 0), not turned. With `shared` or not.
fn front(shared: bool) -> (Session, Id) {
    let (mut s, host) = cabinet(shared);
    let g = s.model.families["Cabinet"].nested_instances[0].guid;
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"guid": g, "at": [250, -20], "offset": 400}}));
    run(&mut s, "rotate", json!({"ids": [host], "about": [5000, 0], "angle": -90}));
    (s, host)
}

/// A shared nested instance is still drawn as part of its host, as one that isn't shared is: its lines in an elevation, its
/// triangles in the 3D scene. Only IFC writes it apart.
#[test]
fn a_shared_nested_instance_is_drawn_in_elevations_and_in_3d() {
    for shared in [true, false] {
        let (mut s, host) = front(shared);
        let id = run(&mut s, "elevation", json!({"start": [4000, -2000], "end": [7000, -2000]}))["id"].as_u64().unwrap();
        let view = crate::render::View { scale: 1.0, cx: 1300.0, cy: 450.0, width: 600, height: 600, angle: 0.0 };
        let pm = tiny_skia::Pixmap::decode_png(&crate::render::section_png(&s.model, id, view).unwrap()).unwrap();
        // Along the handle's top edge, 430 up from 1250 to 1310 along the line (60 wide): ink, not paper.
        let dark = (1255..1305)
            .filter(|x| {
                let (u, v) = view.px(crate::geom::P2(f64::from(*x), 430.0));
                (-1..=1).any(|dv| pm.pixel(u as u32, (v as i32 + dv) as u32).is_some_and(|c| c.red() < 128))
            })
            .count();
        assert!(dark > 40, "shared {shared}: the handle's top edge is drawn in the elevation ({dark} of 50)");
        // In 3D, the cabinet's triangles reach the handle's front, 20 in front of its own.
        let reaches = crate::view3d::solids(&s.model)
            .iter()
            .filter(|x| x.owner() == host)
            .flat_map(|x| x.triangles())
            .any(|t| t.iter().any(|p| (p[1] + 20.0).abs() < 1e-6 && (p[2] - 430.0).abs() < 1e-6));
        assert!(reaches, "shared {shared}: the handle is in the 3D scene");
    }
}

/// A knob 10 by 10 and 5 high, a shared family.
fn knob() -> Value {
    json!({"category": "generic", "shared": true, "types": {"K": {}}, "forms": [{"profile": [[0, 0], [10, 0], [10, 10], [0, 10]], "to": 5}]})
}

/// The shared handle with two shared knobs on its top, at (5, 5) and (30, 15) in its axes (the second standing 5 past its
/// back edge), as a family file written by hand holds it: its instances name no GUIDs.
fn handle_with_knobs() -> Value {
    let mut h = handle(true);
    h["nested"] = json!([{"name": "Knob", "family": knob()}]);
    h["nested_instances"] = json!([
        {"family": "Knob", "type": "K", "at": [5, 5], "offset": 30},
        {"family": "Knob", "type": "K", "at": [30, 15], "offset": 30}
    ]);
    h
}

/// Three levels: a cabinet nesting the shared handle, which nests two shared knobs.
fn three_levels() -> (Session, Id) {
    cabinet_with(handle_with_knobs())
}

/// The nested elements of family `family`.
fn of_family(m: &Model, family: &str) -> Vec<(Id, NestedElement)> {
    nested(m).into_iter().filter(|(_, n)| n.family == family).collect()
}

/// Each instance inside a nested definition is given a GUID of its own where a file names none, so each knob of each cabinet
/// is an element of its own: two knobs, two elements, each with the handle's GUID then its own on its path.
#[test]
fn three_levels_shared_nested_element_is_scheduled_and_counted() {
    let (mut s, host) = three_levels();
    let handles = of_family(&s.model, "Handle");
    let knobs = of_family(&s.model, "Knob");
    assert_eq!((handles.len(), knobs.len()), (1, 2), "{:?}", nested(&s.model));
    let b = s.model.families["Cabinet"].nested_instances[0].guid;
    let inner: Vec<crate::ids::Guid> =
        s.model.families["Cabinet"].nested_family("Handle").unwrap().family.nested_instances.iter().map(|i| i.guid).collect();
    assert!(inner.iter().all(|g| !g.is_nil()) && inner[0] != inner[1], "{inner:?}");
    for (id, n) in &knobs {
        assert_eq!(n.path.len(), 2);
        assert_eq!(n.path[0], b);
        assert!(inner.contains(&n.path[1]));
        assert_eq!(s.model.guid(*id), crate::nested_elements::guid_of(s.model.guid(host), &n.path));
        // Nested in the handle's element.
        assert_eq!(s.model.nested_parent(n), Some(handles[0].0));
    }
    assert_eq!(s.model.nested_parent(&handles[0].1), None, "the handle is the cabinet's own");
    // One definition of the shared handle: the project's, loaded with the cabinet, holds the same GUIDs.
    let project: Vec<crate::ids::Guid> = s.model.families["Handle"].nested_instances.iter().map(|i| i.guid).collect();
    assert_eq!(project, inner);
    // Each knob's own solids: one each, the handle's not among them.
    for (_, n) in &knobs {
        assert_eq!(s.model.nested_pieces(n).len(), 1);
    }
    assert_eq!(s.model.nested_pieces(&handles[0].1).len(), 1, "the handle's own solid, not the knobs'");
    run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [0, 0]}));
    let r = run(&mut s, "schedule", json!({"name": "By Family", "category": "component", "fields": ["Family", "Type", "Count"]}));
    let rows = r["rows"].as_array().unwrap().clone();
    let count = |family: &str| rows.iter().filter(|row| row[0] == json!(family)).map(|row| row[2].as_f64().unwrap()).sum::<f64>();
    assert_eq!((count("Cabinet"), count("Handle"), count("Knob")), (2.0, 2.0, 4.0), "{rows:?}");
}

/// A tag on a knob holds the GUID its cabinet and path make, which a file saved and read again gives it back.
#[test]
fn three_levels_guid_is_stable_through_save_and_read() {
    let (mut s, _) = three_levels();
    let (id, _) = of_family(&s.model, "Knob")[0].clone();
    let guid = s.model.guid(id);
    let tag = run(&mut s, "tag", json!({"ids": [id]}))["ids"][0].as_u64().unwrap();
    let text = s.model.to_json().unwrap();
    let (back, left_out) = Model::read(&text).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    back.check().unwrap();
    let again = back.elements.id(guid).expect("the knob, by the same GUID");
    assert!(matches!(back.elements.get(again), Some(Element::Nested(n)) if n.family == "Knob"));
    let Some(Element::Tag(t)) = back.elements.get(back.elements.id(s.model.guid(tag)).unwrap()) else { panic!("the tag") };
    assert_eq!(t.host, guid);
    // Read twice, the same: a file whose nested definitions name no GUIDs is given the same ones each time it is read.
    let mut bare: Value = serde_json::from_str(&text).unwrap();
    let list = bare["families"]["Cabinet"]["nested"].as_array_mut().unwrap();
    let handle = list.iter_mut().find(|n| n["name"] == "Handle").unwrap();
    for i in handle["family"]["nested_instances"].as_array_mut().unwrap() {
        i.as_object_mut().unwrap().remove("guid");
    }
    let bare = bare.to_string();
    let knobs = |m: &Model| -> Vec<crate::ids::Guid> {
        let mut g: Vec<_> = of_family(m, "Knob").into_iter().map(|(id, _)| m.guid(id)).collect();
        g.sort();
        g
    };
    let (one, _) = Model::read(&bare).unwrap();
    let (two, _) = Model::read(&bare).unwrap();
    assert_eq!(knobs(&one).len(), 2, "both knobs, each its own");
    assert_eq!(knobs(&one), knobs(&two));
}

/// Given twice over, an instance's GUID inside a nested definition is made one of its own for the second; a definition
/// built by hand that still repeats one, or holds none, is refused, naming it.
#[test]
fn inner_nested_instances_get_guids_and_duplicates_are_refused() {
    let mut h = handle_with_knobs();
    let twice = "4a1d4c8e-3b1f-4c2a-9d5e-6f7a8b9c0d1e";
    for i in h["nested_instances"].as_array_mut().unwrap() {
        i["guid"] = json!(twice);
    }
    let (s, _) = cabinet_with(h);
    let inner: Vec<crate::ids::Guid> =
        s.model.families["Cabinet"].nested_family("Handle").unwrap().family.nested_instances.iter().map(|i| i.guid).collect();
    assert_eq!(inner[0].to_string(), twice, "the first keeps its GUID");
    assert!(!inner[1].is_nil() && inner[1] != inner[0], "{inner:?}");
    assert_eq!(of_family(&s.model, "Knob").len(), 2);
    // Built by hand: refused.
    let mut f = s.model.families["Cabinet"].clone();
    let at = f.nested.iter().position(|n| n.name == "Handle").unwrap();
    let g = f.nested[at].family.nested_instances[0].guid;
    f.nested[at].family.nested_instances[1].guid = g;
    let e = f.check(&|_| true).unwrap_err();
    assert!(e.contains("nested instance 2") && e.contains("GUID"), "{e}");
    f.nested[at].family.nested_instances[1].guid = crate::ids::Guid::default();
    let e = f.check(&|_| true).unwrap_err();
    assert!(e.contains("nested instance 2") && e.contains("GUID"), "{e}");
}

/// IFC writes each knob as a part of the handle, and the handle as a part of the cabinet: one aggregation for each level.
#[test]
fn three_levels_ifc_aggregates_c_into_b_into_a() {
    let (s, host) = three_levels();
    let file = crate::ifc::export(&s.model);
    let global = |id: Id| crate::ifc::compress(s.model.guid(id).as_u128());
    let entity = |gid: &str| {
        file.lines()
            .find(|l| l.contains(&format!("'{gid}'")) && !l.contains("IFCREL"))
            .and_then(|l| l.split('=').next())
            .map(str::to_string)
            .unwrap_or_else(|| panic!("an entity with GlobalId {gid}"))
    };
    let parts = |whole: &str| -> Vec<String> {
        let line = file.lines().filter(|l| l.contains("IFCRELAGGREGATES")).find(|l| l.contains(&format!(",{whole},(")));
        let Some(line) = line else { return Vec::new() };
        let list = line.rsplit_once(",(").map(|(_, l)| l.trim_end_matches([')', ';'])).unwrap_or_default();
        list.split(',').map(str::to_string).collect()
    };
    let cabinet = entity(&global(host));
    let handle = entity(&global(of_family(&s.model, "Handle")[0].0));
    let knobs: Vec<String> = of_family(&s.model, "Knob").into_iter().map(|(id, _)| entity(&global(id))).collect();
    assert_eq!(parts(&cabinet), vec![handle.clone()], "the cabinet aggregates the handle alone:\n{file}");
    let mut inside = parts(&handle);
    inside.sort();
    let mut want = knobs.clone();
    want.sort();
    assert_eq!(inside, want, "the handle aggregates the knobs:\n{file}");
    // Each knob is in one aggregation only, and in no storey.
    for k in &knobs {
        let n = file
            .lines()
            .filter(|l| l.contains("IFCRELAGGREGATES") && (l.contains(&format!("{k},")) || l.contains(&format!("{k})"))))
            .count();
        assert_eq!(n, 1, "{k}");
        let contained = file
            .lines()
            .filter(|l| l.contains("IFCRELCONTAINEDINSPATIALSTRUCTURE"))
            .any(|l| l.contains(&format!("{k},")) || l.contains(&format!("{k})")));
        assert!(!contained, "{k} is in its whole, not in the storey");
    }
    // Four bodies, each of swept solids: the cabinet's, the handle's, and each knob's.
    let bodies = |file: &str| file.lines().filter(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains("'Body'")).count();
    let sets = |file: &str| file.lines().filter(|l| l.contains("IFCTRIANGULATEDFACESET")).count();
    assert_eq!((bodies(&file), sets(&file)), (4, 0));
    assert_eq!(file.lines().filter(|l| l.contains("'Body','SweptSolid'")).count(), 4);
    // Written as triangles, each part's are its own face set.
    let flat = crate::ifc::exact::faceted(|| crate::ifc::export(&s.model));
    assert_eq!((bodies(&flat), sets(&flat)), (4, 4));
}

/// In the plan, over the knob standing past the handle's back edge (and within a pick of that edge): the cabinet first, then
/// the handle, then the knob, outer to inner, as Tab steps them.
#[test]
fn a_plan_picks_the_host_then_b_then_c() {
    let (s, host) = three_levels();
    let handle = of_family(&s.model, "Handle")[0].0;
    let knob = of_family(&s.model, "Knob").into_iter().find(|(_, n)| (n.origin[0] - 4935.0).abs() < 1e-6).expect("the back knob").0;
    let level = of_family(&s.model, "Knob")[0].1.level;
    let view = crate::render::View { scale: 0.5, cx: 4950.0, cy: 130.0, width: 800, height: 800, angle: 0.0 };
    let d = crate::render::draw(&s.model, level, view);
    // (35, 22) in the handle's axes, inside the knob, 2 past the handle: (135, 72) in the cabinet's, turned about (5000, 0).
    let at = view.px(crate::geom::P2(4928.0, 135.0));
    assert_eq!(d.pick_all(at, 3.0), vec![host, handle, knob]);
}

/// Where some of a host's shared nested instances can't be worked out for a while (here the handle's family has lost the type
/// it shows), their elements and the tags on them are kept as they were, while the others (a knob) are worked out as usual;
/// a failing instance of a family that isn't shared (a shelf) holds nothing up. Once they work out again they follow; read
/// from a file meanwhile, they aren't made, but their tags stay and find them once they are; and only an instance really gone
/// takes its element away.
#[test]
fn elements_that_cant_be_worked_out_for_now_are_kept_with_their_tags() {
    let (mut s, host) = cabinet(true);
    let knob = json!({"category": "generic", "shared": true, "types": {"K": {}}, "forms": [{"profile": [[0, 0], [10, 0], [10, 10], [0, 10]], "to": 10}]});
    let shelf =
        json!({"category": "furniture", "types": {"S": {}}, "forms": [{"profile": [[0, 0], [100, 0], [100, 50], [0, 50]], "to": 10}]});
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"definition": knob, "name": "Knob"}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"definition": shelf, "name": "Shelf"}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"family": "Knob", "type": "K", "at": [300, 50]}}));
    run(&mut s, "family", json!({"name": "Cabinet", "nested_instance": {"family": "Shelf", "type": "S", "at": [0, 0], "offset": 400}}));
    let of = |m: &Model, family: &str| nested(m).into_iter().find(|(_, n)| n.family == family);
    let (handle, before) = of(&s.model, "Handle").unwrap();
    let handle_guid = s.model.guid(handle);
    let tag = run(&mut s, "tag", json!({"ids": [handle]}))["ids"][0].as_u64().unwrap();
    let tag_guid = s.model.guid(tag);
    let kept = s.model.families["Cabinet"].clone();
    let break_type = |m: &mut Model, nested: &str| {
        let f = m.families.get_mut("Cabinet").unwrap();
        let n = f.nested.iter_mut().find(|n| n.name == nested).unwrap();
        let t = n.family.types.pop_first().unwrap().1;
        n.family.types.insert("Other".into(), t);
    };
    let moved = |m: &mut Model, by: f64| {
        let Some(Element::Component(c)) = m.elements.get_mut(host) else { panic!("the cabinet") };
        c.at.0 += by;
    };
    // A shelf, not shared, that can't be worked out holds nothing up: the handle follows its host.
    let mut m = (*s.model).clone();
    break_type(&mut m, "Shelf");
    moved(&mut m, 1000.0);
    assert!(m.sync_nested());
    assert!(matches!(m.elements.get(handle), Some(Element::Nested(n)) if n.origin != before.origin), "the handle followed");
    // The handle can't be worked out: kept as it was, with its tag, through a move of its host; the knob follows.
    let mut m = (*s.model).clone();
    break_type(&mut m, "Handle");
    assert!(!m.sync_nested(), "nothing changed");
    let (_, knob_before) = of(&m, "Knob").unwrap();
    moved(&mut m, 1000.0);
    assert!(m.sync_nested(), "the knob followed");
    assert!(matches!(m.elements.get(handle), Some(Element::Nested(n)) if *n == before), "the handle kept as it was");
    assert!(m.elements.get(tag).is_some(), "and its tag");
    assert!((of(&m, "Knob").unwrap().1.origin[0] - knob_before.origin[0]).abs() > 999.0, "the knob moved with its host");
    // Saved and read meanwhile: the handle's element isn't made, its tag stays, and both are there once it works out.
    let (mut back, left_out) = Model::read(&m.to_json().unwrap()).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    assert!(of(&back, "Handle").is_none() && of(&back, "Knob").is_some());
    assert!(back.elements.get(tag_guid).is_some(), "the tag is kept");
    back.families.insert("Cabinet".into(), kept.clone());
    assert!(back.sync_nested());
    assert!(matches!(back.elements.get(handle_guid), Some(Element::Nested(_))), "made again, by its GUID");
    assert!(matches!(back.elements.get(tag_guid), Some(Element::Tag(t)) if t.host == handle_guid));
    // Worked out again, it follows the move made meanwhile.
    m.families.insert("Cabinet".into(), kept);
    assert!(m.sync_nested());
    assert!(matches!(m.elements.get(handle), Some(Element::Nested(n)) if n.origin != before.origin), "it followed");
    // The instance gone: its element goes, with its tag.
    let f = m.families.get_mut("Cabinet").unwrap();
    f.nested_instances.retain(|i| i.family != "Handle");
    assert!(m.sync_nested());
    assert!(m.elements.get(handle).is_none() && m.elements.get(tag).is_none());
}

fn err(s: &mut Session, id: &str, p: Value) -> String {
    s.execute(id, &p).err().unwrap_or_else(|| panic!("{id} {p} was taken"))
}

/// A shared nested instance's element goes only with its host: deleted or copied with it, never changed, pinned or copied
/// alone, and Copy to Clipboard leaves it out, saying why. Its values are those its host binds, and IFC writes it as its
/// family as the host nests it.
#[test]
fn a_shared_nested_element_goes_only_with_its_host_and_reads_its_hosts_values() {
    let (mut s, host) = cabinet(true);
    let (id, _) = nested(&s.model)[0].clone();
    // W is a tenth of the cabinet's 600, not the handle's own 40.
    assert_eq!(crate::commands::element_json(&s.model, id)["values"]["W"], json!(60.0));
    let ifc = crate::ifc::export(&s.model);
    assert!(ifc.lines().any(|l| l.contains("'Handle:Lever'") && !l.starts_with("IFCBUILDINGELEMENTPROXY")), "its family's class");
    for (cmd, p) in [
        ("modify", json!({"id": id, "params": {"Comments": "x"}})),
        ("pin", json!({"ids": [id]})),
        ("copy", json!({"ids": [id], "by": [1000, 0, 0]})),
        ("delete", json!({"ids": [id]})),
    ] {
        let before = s.model.clone();
        assert!(err(&mut s, cmd, p).contains("part of component"), "{cmd}");
        assert!(Arc::ptr_eq(&before, &s.model), "{cmd} changed nothing");
    }
    let clip = run(&mut s, "copy_to_clipboard", json!({"ids": [host, id]}));
    assert_eq!(clip["count"], json!(1), "{clip}");
    assert!(clip["left_out"].to_string().contains("part of its host"), "{clip}");
    // Named with its host, `pin` pins the host; a tag on it alone isn't copied, saying why.
    run(&mut s, "pin", json!({"ids": [host, id]}));
    assert!(s.model.is_pinned(host) && !s.model.is_pinned(id));
    run(&mut s, "unpin", json!({"ids": [host]}));
    let tag = run(&mut s, "tag", json!({"ids": [id]}))["ids"][0].as_u64().unwrap();
    assert!(err(&mut s, "copy", json!({"ids": [tag], "by": [1000, 0, 0]})).contains("tag on a shared nested instance"));
    // With its host: copied, the copy's own element is worked out; deleted, it goes too.
    let copied = run(&mut s, "copy", json!({"ids": [host, id], "by": [3000, 0, 0]}));
    let made: Vec<u64> = copied["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert!(made.iter().all(|m| s.model.elements.get(*m).is_some()), "{copied}");
    assert_eq!(nested(&s.model).len(), 2);
    run(&mut s, "delete", json!({"ids": [host, id]}));
    assert_eq!(nested(&s.model).len(), 1);
}

/// A plane `Right` on the shared handle, at `R` (60) from its centre left/right by a labelled dimension: a negative `R` can't
/// flex it, though it is a value the handle takes.
fn with_right(h: &mut Value) {
    const RIGHT: &str = "11111111-1111-4111-8111-000000000002";
    h["parameters"].as_array_mut().unwrap().push(json!({"name": "R", "kind": "length", "value": 60}));
    h["planes"] = json!([{"guid": RIGHT, "name": "Right", "start": [60, -100, 0], "end": [60, 100, 0], "up": [0, 0, 1]}]);
    h["dimensions"] = json!([{"view": "plan", "refs": [{"plane": crate::family::CENTER_LEFT_RIGHT}, {"plane": RIGHT}],
        "at": [0, -50, 0], "label": "R"}]);
}

/// Three levels, where the handle's own flexing fails (its `R` made negative), as a family whose nested values changed in a
/// way no command takes leaves it: the handle still stands, so its element moves with the cabinet, and its knobs, which it
/// can't place, are kept as they were; no id is given anew, and a full pass then finds nothing to do.
#[test]
fn a_shared_parent_moves_when_its_own_flex_cannot_place_its_children() {
    let mut h = handle_with_knobs();
    with_right(&mut h);
    let (s, cabinet) = cabinet_with(h);
    let (handle_id, handle) = of_family(&s.model, "Handle").pop().unwrap();
    let knobs = of_family(&s.model, "Knob");
    assert_eq!(knobs.len(), 2);
    let mut m = (*s.model).clone();
    let next_id = m.next_id;
    m.families.get_mut("Cabinet").unwrap().nested_instances[0].params.insert("R".into(), crate::family::Expr::Number(-60.0));
    let (definition, values) = m.nested_definition(&handle).unwrap();
    assert!(definition.flexed(&values).is_err(), "a negative length can't flex the dimension");
    let Some(Element::Component(c)) = m.elements.get_mut(cabinet) else { panic!("the cabinet") };
    c.at.0 += 1000.0;
    assert!(m.sync_nested());
    let Some(Element::Nested(moved)) = m.elements.get(handle_id) else { panic!("the same handle") };
    assert!((moved.origin[0] - handle.origin[0] - 1000.0).abs() < 1e-6 || (moved.origin[1] - handle.origin[1]).abs() > 999.0, "it moved");
    for (id, before) in knobs {
        assert!(matches!(m.elements.get(id), Some(Element::Nested(n)) if *n == before), "knob {id} kept");
    }
    assert_eq!(nested(&m).len(), 3, "each element once");
    assert_eq!(m.next_id, next_id, "no id given anew");
    assert!(m.nested_changes().is_none(), "a full pass finds nothing more to do");
}

/// A component can't set a value under which a shared nested instance can't be worked out (the cabinet's `HR` driving the
/// handle's `R` negative): the command is refused, the elements and the tag on the knob stay as they were. So a project saved,
/// opened or sent whole to a Co-Work guest never holds a tag waiting for an element that can't be worked out; that state is
/// only ever passing, inside a command its checks then take back, or a family changed by hand.
#[test]
fn a_value_under_which_a_shared_nested_instance_cant_be_worked_out_is_refused() {
    let mut h = handle_with_knobs();
    with_right(&mut h);
    let mut s = Session::new();
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "category": "furniture",
               "parameters": [{"name": "Width", "value": 600}, {"name": "HR", "kind": "length", "value": 60, "instance": true}],
               "types": {"Small": {"Width": 600}},
               "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800}]}),
    );
    run(&mut s, "family", json!({"name": "Cabinet", "nest": {"definition": h, "name": "Handle"}}));
    run(
        &mut s,
        "family",
        json!({"name": "Cabinet", "nested_instance": {"family": "Handle", "type": "Lever", "at": [100, 50], "params": {"R": "HR"}}}),
    );
    let host = run(&mut s, "component", json!({"family": "Cabinet", "type": "Small", "at": [5000, 0]}))["id"].as_u64().unwrap();
    let knob = of_family(&s.model, "Knob")[0].0;
    let tag = run(&mut s, "tag", json!({"ids": [knob]}))["ids"][0].as_u64().unwrap();
    let before = s.model.clone();
    let e = err(&mut s, "modify", json!({"id": host, "params": {"HR": -60}}));
    assert!(e.contains("labelled length is above 0"), "{e}");
    assert!(Arc::ptr_eq(&before, &s.model));
    assert!(s.model.elements.get(knob).is_some() && s.model.elements.get(tag).is_some());
}
