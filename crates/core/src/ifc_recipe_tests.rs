//! Components written to IFC4 from their families' recipes ([`crate::family::exact`]): extrusions and revolves as swept
//! solids over profiles with their arcs, holes through an extrusion in its profile, other cuts as boolean differences, and
//! anything else as triangles, as before. IFC2x3 is written as it was. A file read back in still brings every component in.
//! Synthetic families only.

use crate::engine::Session;
use crate::ifc::{Origin, Schema, exact::faceted, export_as};
use crate::model::Element;
use serde_json::{Value as Json, json};

/// A slot 600 by 200 with round ends, swept `H` up; a round hole right through it and one part way.
fn panel() -> Json {
    json!([
        {"sketch":[{"start":[0,-100],"end":[400,-100]}, {"start":[400,-100],"end":[400,100],"turn":180},
                   {"start":[400,100],"end":[0,100]}, {"start":[0,100],"end":[0,-100],"turn":180}],
         "from":0,"to":"H","material":"Timber"},
        {"sketch":[{"centre":[100,0],"radius":40}],"from":-10,"to":"H + 10","void":true},
        {"sketch":[{"centre":[300,0],"radius":40}],"from":10,"to":"H + 10","void":true}
    ])
}

/// A post: a square base and a ring turned round it.
fn post() -> Json {
    json!([
        {"sketch":[{"start":[-150,-150],"end":[150,-150]}, {"start":[150,-150],"end":[150,150]},
                   {"start":[150,150],"end":[-150,150]}, {"start":[-150,150],"end":[-150,-150]}],
         "from":0,"to":50,"material":"Metal"},
        {"host":{"plane":crate::family::CENTER_FRONT_BACK.to_string()},
         "sketch":[{"start":[40,50],"end":[100,50]}, {"start":[100,50],"end":[100,"H"],"turn":40},
                   {"start":[100,"H"],"end":[40,"H"]}, {"start":[40,"H"],"end":[40,50]},
                   {"start":[0,0],"end":[0,1],"axis":true}],
         "from":0,"to":270,"material":"Metal"}
    ])
}

/// A pinwheel: four arms 100 wide round a square 100 across, each run out 250 and hooked anticlockwise, its hook's end
/// round, swept up `H`. It turns one way, but its hand shows in none of its volume, area, centre, second moments and box.
fn pinwheel() -> Json {
    let arm = [
        ([50, -50], [300, -50], 0),
        ([300, -50], [300, 200], 0),
        ([300, 200], [200, 200], 180),
        ([200, 200], [200, 50], 0),
        ([200, 50], [50, 50], 0),
    ];
    let turn = |p: [i32; 2], k: usize| (0..k).fold(p, |p, _| [-p[1], p[0]]);
    let sketch: Vec<Json> = (0..4)
        .flat_map(|k| {
            arm.iter().map(move |&(a, b, t)| {
                let line = json!({"start": turn(a, k), "end": turn(b, k)});
                if t == 0 { line } else { json!({"start": turn(a, k), "end": turn(b, k), "turn": t}) }
            })
        })
        .collect();
    json!([{"sketch": sketch, "from": 0, "to": "H", "material": "Metal"}])
}

/// A knob, shared if `shared`: a ring with a round outer side, 5 to 15 out from its upright axis and 20 high, turned all
/// the way round.
pub(crate) fn knob(shared: bool) -> Json {
    json!({"category": "generic", "shared": shared, "types": {"K": {}},
           "forms": [{"host": {"plane": crate::family::CENTER_FRONT_BACK.to_string()},
                      "sketch": [{"start": [5, 0], "end": [15, 0]}, {"start": [15, 0], "end": [15, 20], "turn": 90},
                                 {"start": [15, 20], "end": [5, 20]}, {"start": [5, 20], "end": [5, 0]},
                                 {"start": [0, 0], "end": [0, 1], "axis": true}],
                      "from": 0, "to": 360, "material": "Metal"}]})
}

/// A lever, shared if `shared`: a slot 20 wide whose round ends' centres are `W` apart, 20 thick.
pub(crate) fn lever(shared: bool) -> Json {
    json!({"category": "generic", "shared": shared, "parameters": [{"name": "W", "value": 120}], "types": {"L": {}},
           "forms": [{"sketch": [{"start": [0, -10], "end": ["W", -10]}, {"start": ["W", -10], "end": ["W", 10], "turn": 180},
                                 {"start": ["W", 10], "end": [0, 10]}, {"start": [0, 10], "end": [0, -10], "turn": 180}],
                      "from": 0, "to": 20, "material": "Metal"}]})
}

/// A tapered pull, shared if `shared`: a blend from a square 40 across to a circle, which has no exact solid.
pub(crate) fn tapered_pull(shared: bool) -> Json {
    json!({"category": "generic", "shared": shared, "types": {"P": {}},
           "forms": [{"sketch": [{"start": [-20, -20], "end": [20, -20]}, {"start": [20, -20], "end": [20, 20]},
                                 {"start": [20, 20], "end": [-20, 20]}, {"start": [-20, 20], "end": [-20, -20]}],
                      "top": [{"centre": [0, 0], "radius": 12}], "from": 0, "to": 40, "material": "Metal"}]})
}

/// A handle, shared if `shared` (its knobs too): a bar `Length` long, 30 deep and 20 high, a knob on its top near each end.
pub(crate) fn handle(shared: bool) -> Json {
    json!({"category": "generic", "shared": shared, "parameters": [{"name": "Length", "value": 200}], "types": {"H": {}},
           "forms": [{"profile": [[0, 0], ["Length", 0], ["Length", 30], [0, 30]], "to": 20, "material": "Metal"}],
           "nested": [{"name": "Knob", "family": knob(shared)}],
           "nested_instances": [{"family": "Knob", "type": "K", "at": [20, 15], "offset": 20},
                                {"family": "Knob", "type": "K", "at": ["Length - 20", 15], "offset": 20}]})
}

fn exec(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// Family `name`, a cabinet 400 deep and 800 high, `Width` wide (type A 600, B 900), its hardware nested, shared if
/// `shared`: a handle (two knobs on it) on its top turned 30 degrees, `Width / 3` long; on its front, the pull its type
/// picks (A a lever `Width / 6` long, B a knob); and a knob left out by its `visible`.
pub(crate) fn cabinet(s: &mut Session, name: &str, shared: bool) {
    exec(
        s,
        "family",
        json!({"name": name, "category": "furniture",
               "parameters": [{"name": "Width", "value": 600}, {"name": "Pull", "kind": "familytype", "of": "generic"}],
               "types": {"A": {"Width": 600}, "B": {"Width": 900}},
               "forms": [{"profile": [[0, 0], ["Width", 0], ["Width", 400], [0, 400]], "to": 800, "material": "Timber"}]}),
    );
    for (nested, definition) in [("Handle", handle(shared)), ("Lever", lever(shared)), ("Knob", knob(shared))] {
        // A shared knob came in with the handle: one definition at every depth.
        if s.model.families[name].nested.iter().all(|n| n.name != nested) {
            exec(s, "family", json!({"name": name, "nest": {"definition": definition, "name": nested}}));
        }
    }
    let front = json!({"plane": crate::family::CENTER_FRONT_BACK.to_string()});
    for instance in [
        json!({"family": "Handle", "type": "H", "at": [100, 300], "offset": 800, "angle": 30, "params": {"Length": "Width / 3"}}),
        json!({"family": "Lever", "type": "L", "host": front, "at": [200, 500], "params": {"W": "Width / 6"}, "label": "Pull"}),
        json!({"family": "Knob", "type": "K", "at": [50, 50], "offset": 800, "visible": 0}),
    ] {
        exec(s, "family", json!({"name": name, "nested_instance": instance}));
    }
    let pick = |family: &str, ty: &str| json!({"family": family, "type": ty});
    exec(s, "family", json!({"name": name, "types": {"A": {"Pull": pick("Lever", "L")}, "B": {"Pull": pick("Knob", "K")}}}));
}

/// The reference line of the lever doors along the leaf's front face, as it is asked for: a session gives a family a GUID
/// of its own where another has this one.
const FRONT_LINE: &str = "4c0a5e00-0000-4000-8000-0000000000d1";

/// Family `name`, a door `Width` (900) wide whose leaf is 50 thick and `Height` (2100) high, a lever nested on each side of
/// it, shared if `shared`: one on Center (Front/Back) turned 30 degrees, `Width / 10` long; one on the vertical face of a
/// reference line along the leaf's front. Each of `more`, a nested family's definition, placed on the leaf's front above.
pub(crate) fn lever_door(s: &mut Session, name: &str, shared: bool, more: &[(&str, Json)]) {
    exec(
        s,
        "family",
        json!({"name": name, "category": "door", "types": {"A": {}},
               "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
               "ref_lines": [{"guid": FRONT_LINE, "start": [-450, -25, 0], "end": [450, -25, 0]}],
               "forms": [{"profile": [[-450, -25], [450, -25], [450, 25], [-450, 25]], "to": 2100, "material": "Timber"}]}),
    );
    exec(s, "family", json!({"name": name, "nest": {"definition": lever(shared), "name": "Lever"}}));
    let front = json!({"plane": crate::family::CENTER_FRONT_BACK.to_string()});
    let line = json!({"line": s.model.families[name].lines[0].guid.to_string(), "face": "vertical"});
    for instance in [
        json!({"family": "Lever", "type": "L", "host": front, "at": [300, 1000], "offset": 25, "angle": 30, "params": {"W": "Width / 10"}}),
        json!({"family": "Lever", "type": "L", "host": line, "at": [150, 1050], "params": {"W": 80}}),
    ] {
        exec(s, "family", json!({"name": name, "nested_instance": instance}));
    }
    for (nested, definition) in more {
        let ty = definition["types"].as_object().and_then(|t| t.keys().next().cloned()).unwrap();
        exec(s, "family", json!({"name": name, "nest": {"definition": definition, "name": nested}}));
        let at = json!({"family": nested, "type": ty, "host": front, "at": [-300, 1400], "offset": 25});
        exec(s, "family", json!({"name": name, "nested_instance": at}));
    }
}

/// A session with family `name` of `forms` and one component of it at `at`, mirrored if `mirrored`.
fn placed(name: &str, forms: Json, mirrored: bool) -> Session {
    let mut s = Session::new();
    let family = json!({"name": name, "category": "furniture", "parameters": [{"name": "H", "value": 300}],
                        "types": {"A": {}}, "forms": forms});
    s.script(&format!("family {family}")).unwrap();
    let c = json!({"family": name, "type": "A", "at": [1000, 2000], "angle": 30, "mirrored": mirrored});
    s.script(&format!("component {c}")).unwrap();
    s
}

fn count(f: &str, entity: &str) -> usize {
    f.matches(&format!("={entity}(")).count()
}

/// The `Body` representation lines of the file.
fn bodies(f: &str) -> Vec<&str> {
    f.lines().filter(|l| l.contains("=IFCSHAPEREPRESENTATION(") && l.contains("'Body'")).collect()
}

#[test]
fn an_extrusion_with_holes_is_a_swept_solid_over_its_arcs_its_hole_through_in_its_profile_and_the_other_a_difference() {
    let s = placed("Panel", panel(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "nothing of it as triangles");
    assert_eq!(count(&f, "IFCEXTRUDEDAREASOLID"), 2, "the panel and the void part way");
    assert_eq!(count(&f, "IFCARBITRARYPROFILEDEFWITHVOIDS"), 1);
    assert_eq!(count(&f, "IFCBOOLEANRESULT"), 1);
    assert!(f.contains("IFCBOOLEANRESULT(.DIFFERENCE.,"));
    // The slot's two ends, and two halves of each circle.
    assert_eq!(count(&f, "IFCTRIMMEDCURVE"), 2 + 2 + 2);
    assert_eq!(count(&f, "IFCCIRCLE"), 6);
    assert!(bodies(&f).iter().any(|l| l.contains("'CSG'")), "{:?}", bodies(&f));
    // Styled in its material.
    assert!(f.lines().any(|l| l.contains("=IFCSTYLEDITEM(") && !l.contains("$,$)")));
}

#[test]
fn a_revolve_is_a_revolved_solid_about_its_axis() {
    let s = placed("Post", post(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!([count(&f, "IFCEXTRUDEDAREASOLID"), count(&f, "IFCREVOLVEDAREASOLID")], [1, 1]);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0);
    let revolved = f.lines().find(|l| l.contains("=IFCREVOLVEDAREASOLID(")).unwrap();
    assert!(revolved.trim_end_matches(';').ends_with(&format!("{})", crate::ifc::ratio(270f64.to_radians()))), "{revolved}");
    assert!(bodies(&f).iter().any(|l| l.contains("'SweptSolid'")));
}

#[test]
fn ifc4x3_writes_the_same_solids_and_ifc2x3_writes_triangles_as_before() {
    let s = placed("Panel", panel(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4x3);
    assert_eq!([count(&f, "IFCARBITRARYPROFILEDEFWITHVOIDS"), count(&f, "IFCBOOLEANRESULT")], [1, 1]);
    let old = export_as(&s.model, Origin::Internal, Schema::Ifc2x3);
    for entity in ["IFCEXTRUDEDAREASOLID", "IFCBOOLEANRESULT", "IFCTRIMMEDCURVE", "IFCCOMPOSITECURVE"] {
        assert_eq!(count(&old, entity), 0, "{entity}");
    }
    assert!(count(&old, "IFCFACETEDBREP") > 0);
}

/// The export's text with what differs from run to run taken out: its timestamp and owner history lines, and every GlobalId
/// and GUID (a 22-character or a 36-character quoted string of their alphabets), each as `'G'`.
fn steady(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines().filter(|l| !l.starts_with("FILE_NAME") && !l.contains("IFCOWNERHISTORY")) {
        let mut rest = line;
        while let Some(at) = rest.find('\'') {
            out.push_str(&rest[..at]);
            let tail = &rest[at + 1..];
            let end = tail.find('\'').unwrap_or(tail.len());
            let inner = &tail[..end];
            let global = inner.len() == 22 && inner.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$');
            let uuid = inner.len() == 36 && inner.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-');
            out.push('\'');
            out.push_str(if global || uuid { "G" } else { inner });
            out.push('\'');
            rest = tail.get(end + 1..).unwrap_or("");
        }
        out.push_str(rest);
        out.push('\n');
    }
    out
}

/// `text` ([`steady`]) with the order the writer happens to put things in taken out: each line without its entity number,
/// each list of references in it sorted, and the lines sorted. Two storeys, say, come in either order run to run.
fn unordered(text: &str) -> String {
    let refs = |inner: &str| {
        let parts: Vec<&str> = inner.split(',').collect();
        parts.len() >= 2 && parts.iter().all(|p| p.len() > 1 && p.starts_with('#') && p[1..].bytes().all(|c| c.is_ascii_digit()))
    };
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| {
            let l = match l.split_once('=') {
                Some((n, rest)) if n.len() > 1 && n.starts_with('#') && n[1..].bytes().all(|c| c.is_ascii_digit()) => rest,
                _ => l,
            };
            let mut out = String::with_capacity(l.len());
            let mut rest = l;
            while let Some(open) = rest.find('(') {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
                let Some(close) = rest.find(')') else { continue };
                let inner = &rest[..close];
                if !inner.contains('(') && refs(inner) {
                    let mut parts: Vec<&str> = inner.split(',').collect();
                    parts.sort_unstable();
                    out.push_str(&parts.join(","));
                    out.push(')');
                    rest = &rest[close + 1..];
                }
            }
            out.push_str(rest);
            out
        })
        .collect();
    lines.sort();
    lines.join("\n")
}

/// A family of a slot with a hole through and a void part way, a square base and a part-turn ring, placed twice, the second
/// copy of a type of its own mirrored; and the sample house.
fn golden_model() -> crate::engine::Session {
    let mut s = crate::engine::Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    s.script(GOLDEN_FAMILY).unwrap();
    s
}

const GOLDEN_FAMILY: &str = r#"family {"name": "Golden", "category": "furniture", "parameters": [{"name": "H", "value": 300}], "types": {"A": {}, "B": {"H": 400}}, "forms": [{"sketch": [{"start": [0, -100], "end": [400, -100]}, {"start": [400, -100], "end": [400, 100], "turn": 180}, {"start": [400, 100], "end": [0, 100]}, {"start": [0, 100], "end": [0, -100], "turn": 180}], "from": 0, "to": "H", "material": "Timber"}, {"sketch": [{"centre": [100, 0], "radius": 40}], "from": -10, "to": "H + 10", "void": true}, {"sketch": [{"centre": [300, 0], "radius": 40}], "from": 10, "to": "H + 10", "void": true}, {"sketch": [{"start": [500, 0], "end": [600, 0]}, {"start": [600, 0], "end": [600, 200], "turn": 40}, {"start": [600, 200], "end": [500, 200]}, {"start": [500, 200], "end": [500, 0]}, {"start": [450, 0], "end": [450, 1], "axis": true}], "from": 30, "to": 300, "material": "Metal"}]}
component {"family": "Golden", "type": "A", "at": [20000, 0], "angle": 30}
component {"family": "Golden", "type": "B", "at": [22000, 0], "mirrored": true}"#;

/// Families with nested ones: a cabinet with a handle two levels deep, a tapered pull (a blend) and a shared rail of two
/// materials, placed as it is and mirrored; a box with a knob; one that is a shared rail alone; and a door with a lever, in a
/// wall as it is and flipped. One shared part to a host: several come in either order run to run.
fn golden_nested_model() -> crate::engine::Session {
    let mut s = crate::engine::Session::new();
    s.script(GOLDEN_NESTED).unwrap();
    s
}

const GOLDEN_NESTED: &str = r#"family {"name": "Nest Cabinet", "category": "furniture", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 800, "material": "Timber"}]}
family {"name": "Nest Cabinet", "nest": {"name": "Handle", "definition": {"category": "generic", "types": {"H": {}}, "forms": [{"profile": [[0, 0], [200, 0], [200, 30], [0, 30]], "to": 20, "material": "Metal"}], "nested": [{"name": "Knob", "family": {"category": "generic", "types": {"K": {}}, "forms": [{"sketch": [{"centre": [0, 0], "radius": 12}], "from": 0, "to": 20, "material": "Glass"}]}}], "nested_instances": [{"family": "Knob", "type": "K", "at": [20, 15], "offset": 20}, {"family": "Knob", "type": "K", "at": [180, 15], "offset": 20}]}}}
family {"name": "Nest Cabinet", "nest": {"name": "Pull", "definition": {"category": "generic", "types": {"P": {}}, "forms": [{"sketch": [{"start": [-20, -20], "end": [20, -20]}, {"start": [20, -20], "end": [20, 20]}, {"start": [20, 20], "end": [-20, 20]}, {"start": [-20, 20], "end": [-20, -20]}], "top": [{"centre": [0, 0], "radius": 12}], "from": 0, "to": 40, "material": "Metal"}]}}}
family {"name": "Nest Cabinet", "nest": {"name": "Rail", "definition": {"category": "generic", "shared": true, "types": {"R": {}}, "forms": [{"profile": [[0, 0], [300, 0], [300, 20], [0, 20]], "to": 20, "material": "Metal"}, {"profile": [[0, 0], [300, 0], [300, 20], [0, 20]], "from": 20, "to": 25, "material": "Timber"}]}}}
family {"name": "Nest Cabinet", "nested_instance": {"family": "Handle", "type": "H", "at": [100, 300], "offset": 800, "angle": 30}}
family {"name": "Nest Cabinet", "nested_instance": {"family": "Pull", "type": "P", "at": [400, 150], "offset": 800, "angle": 15}}
family {"name": "Nest Cabinet", "nested_instance": {"family": "Rail", "type": "R", "at": [150, 50], "offset": 800}}
family {"name": "Nest Box", "category": "furniture", "types": {"A": {}}, "forms": [{"profile": [[0, 0], [300, 0], [300, 200], [0, 200]], "to": 100, "material": "Timber"}]}
family {"name": "Nest Box", "nest": {"name": "Knob", "definition": {"category": "generic", "types": {"K": {}}, "forms": [{"sketch": [{"centre": [0, 0], "radius": 12}], "from": 0, "to": 20, "material": "Glass"}]}}}
family {"name": "Nest Box", "nested_instance": {"family": "Knob", "type": "K", "at": [60, 40], "offset": 100}}
family {"name": "Nest Rails", "category": "furniture", "types": {"A": {}}, "forms": []}
family {"name": "Nest Rails", "nest": {"name": "Rail", "definition": {"category": "generic", "shared": true, "types": {"R": {}}, "forms": [{"profile": [[0, 0], [300, 0], [300, 20], [0, 20]], "to": 20, "material": "Metal"}]}}}
family {"name": "Nest Rails", "nested_instance": {"family": "Rail", "type": "R", "at": [0, 0], "angle": 10}}
family {"name": "Nest Door", "category": "door", "types": {"A": {}}, "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}], "forms": [{"profile": [[-450, -25], [450, -25], [450, 25], [-450, 25]], "to": 2100, "material": "Timber"}]}
family {"name": "Nest Door", "nest": {"name": "Lever", "definition": {"category": "generic", "types": {"L": {}}, "forms": [{"sketch": [{"start": [0, -10], "end": [120, -10]}, {"start": [120, -10], "end": [120, 10], "turn": 180}, {"start": [120, 10], "end": [0, 10]}, {"start": [0, 10], "end": [0, -10], "turn": 180}], "from": 0, "to": 20, "material": "Metal"}]}}}
family {"name": "Nest Door", "nested_instance": {"family": "Lever", "type": "L", "at": [250, 40], "offset": 1000, "angle": 20}}
component {"family": "Nest Cabinet", "type": "A", "at": [0, 0], "angle": 30}
component {"family": "Nest Cabinet", "type": "A", "at": [3000, 0], "mirrored": true}
component {"family": "Nest Box", "type": "A", "at": [6000, 0]}
component {"family": "Nest Rails", "type": "A", "at": [8000, 0], "mirrored": true}
@doors = wall {"points": [[0, 5000], [6000, 5000]], "height": 3000}
door {"wall": "@doors.ids.0", "offset": 1500, "family": "Nest Door", "type": "A"}
door {"wall": "@doors.ids.0", "offset": 4000, "family": "Nest Door", "type": "A", "flip_hand": true}"#;

#[test]
fn ifc2x3_is_the_same_with_or_without_exact_solids() {
    let text = |t: String| unordered(&steady(&t));
    for model in [golden_model, golden_nested_model] {
        let ifc2x3 = || text(export_as(&model().model, Origin::Internal, Schema::Ifc2x3));
        assert!(ifc2x3() == faceted(ifc2x3));
    }
}

#[test]
fn faceted_ifc4_writes_triangles_as_before() {
    let s = placed("Panel", panel(), false);
    let f = faceted(|| export_as(&s.model, Origin::Internal, Schema::Ifc4));
    assert_eq!([count(&f, "IFCTRIANGULATEDFACESET"), count(&f, "IFCEXTRUDEDAREASOLID")], [1, 0]);
}

#[test]
fn a_component_with_a_form_that_has_no_exact_solid_is_its_solids_beside_that_forms_closed_brep() {
    let mut forms = post();
    forms.as_array_mut().unwrap().push(json!({"sketch":[{"start":[0,0],"end":[100,0]}, {"start":[100,0],"end":[100,100]},
        {"start":[100,100],"end":[0,100]}, {"start":[0,100],"end":[0,0]}], "top":[{"centre":[50,50],"radius":30}], "from":0, "to":80}));
    let s = placed("Mixed", forms, false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!([count(&f, "IFCTRIANGULATEDFACESET"), count(&f, "IFCREVOLVEDAREASOLID"), count(&f, "IFCFACETEDBREP")], [0, 1, 1]);
    assert!(bodies(&f).iter().all(|l| l.contains("'SolidModel'")), "{:?}", bodies(&f));
    let flat = faceted(|| export_as(&s.model, Origin::Internal, Schema::Ifc4));
    assert_eq!([count(&flat, "IFCTRIANGULATEDFACESET"), count(&flat, "IFCREVOLVEDAREASOLID")], [3, 0]);
}

#[test]
fn a_body_of_solids_with_and_without_cuts_is_a_solid_model_its_differences_csg_solids() {
    let mut forms = post();
    forms.as_array_mut().unwrap().extend(panel().as_array().unwrap().iter().cloned());
    // The voids cut what is listed before them: the post's base and ring too, where they reach.
    let s = placed("Both", forms, false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0);
    let body = bodies(&f);
    assert!(body.iter().any(|l| l.contains("'SolidModel'")), "{body:?}");
    // The ring and the panel are cut; the base only drilled through, its hole in its profile.
    assert_eq!([count(&f, "IFCCSGSOLID"), count(&f, "IFCARBITRARYPROFILEDEFWITHVOIDS")], [2, 2], "{body:?}");
    // Every difference with a second solid of its own, each held by a CSG solid at its root.
    for l in f.lines().filter(|l| l.contains("=IFCCSGSOLID(")) {
        let inner = l.split("(#").nth(1).unwrap().trim_end_matches(");");
        assert!(f.contains(&format!("#{inner}=IFCBOOLEANRESULT(.DIFFERENCE.,")), "{l}");
    }
}

/// A session with family `name` of `forms`, types A (H 300) and B (H 400), and copies A at x 0, A mirrored at 5000 and B at
/// 9000.
fn copies(name: &str, forms: Json) -> Session {
    let mut s = Session::new();
    let family = json!({"name": name, "category": "furniture", "parameters": [{"name": "H", "value": 300}],
                        "types": {"A": {}, "B": {"H": 400}}, "forms": forms});
    s.script(&format!("family {family}")).unwrap();
    for (t, x, mirrored) in [("A", 0, false), ("A", 5000, true), ("B", 9000, false)] {
        let c = json!({"family": name, "type": t, "at": [x, 0], "angle": 20, "mirrored": mirrored});
        s.script(&format!("component {c}")).unwrap();
    }
    s
}

#[test]
fn a_mirrored_copy_is_written_exactly_on_a_reflected_place() {
    let s = copies("Post", post());
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    // Every copy's base and ring, the mirrored one's too.
    assert_eq!([count(&f, "IFCREVOLVEDAREASOLID"), count(&f, "IFCTRIANGULATEDFACESET")], [3, 0]);
    // The mirrored ring turns the other way round its axis, on its reflected plane: the same volume, the mirror image of
    // the unmirrored one's.
    let components: Vec<&crate::model::Component> = s
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Component(c) => Some(c),
            _ => None,
        })
        .collect();
    let ring = |c: &crate::model::Component| {
        let solids = s.model.component_family_solids(c);
        solids
            .into_iter()
            .find_map(|(_, e)| e.filter(|e| matches!(e[0].body.motion, crate::family::exact::Motion::Revolve { .. })))
            .unwrap()
    };
    let (plain, mirrored) = (ring(components[0]), ring(components[1]));
    assert!(components[1].mirrored);
    let (a, b) = (plain[0].volume().unwrap(), mirrored[0].volume().unwrap());
    assert!((a - b).abs() < 1e-9 * a, "{a} vs {b}");
    for (p, q) in plain[0].body.sampled().iter().zip(&mirrored[0].body.sampled()) {
        assert!((p[0] - q[0]).abs() < 1e-9 && (p[1] + q[1]).abs() < 1e-9 && (p[2] - q[2]).abs() < 1e-9, "{p:?} {q:?}");
    }
}

#[test]
fn a_mirrored_copy_written_exactly_comes_back_as_its_type_mirrored() {
    for (name, forms) in [("Post", post()), ("Panel", panel()), ("Pinwheel", pinwheel())] {
        let s = copies(name, forms);
        let text = export_as(&s.model, Origin::Internal, Schema::Ifc4);
        assert_eq!(count(&text, "IFCTRIANGULATEDFACESET"), 0, "{name}");
        let back = crate::import::ifc(text.as_bytes(), "back").unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut came: Vec<(f64, String, bool, f64)> = back
            .model
            .elements
            .values()
            .filter_map(|e| match e {
                Element::Component(c) => {
                    let v: f64 = back.model.component_local_pieces(c).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum();
                    Some((c.at.0, c.type_name.clone(), c.mirrored, v))
                }
                _ => None,
            })
            .collect();
        came.sort_by(|a, b| a.0.total_cmp(&b.0));
        let kinds: Vec<(&str, bool)> = came.iter().map(|c| (c.1.as_str(), c.2)).collect();
        // The panel is its own mirror image across its x axis, yet its mirrored copy, cut into the mirror image of its
        // triangles, comes back mirrored; the pinwheel's mirror image hooks the other way and must.
        assert_eq!(kinds, [("A", false), ("A", true), ("B", false)], "{name}");
        let was: Vec<f64> = [0, 1, 2]
            .map(|i| {
                let c =
                    s.model.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None }).nth(i).unwrap();
                s.model.component_local_pieces(c).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum()
            })
            .into();
        for (c, v) in came.iter().zip(was) {
            assert!((c.3 - v).abs() < 0.02 * v, "{name} {}: {} back for {v}", c.1, c.3);
        }
    }
}

#[test]
fn the_import_cuts_a_differences_second_solid_from_its_first() {
    // A box 1000 x 600 x 300 less a cylinder 100 across standing 200 into it from its top, both swept solids.
    let mut g = crate::ifc_geometry_tests::G::new();
    let block = g.add("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1000.,600.)");
    let body = g.add(&format!("IFCEXTRUDEDAREASOLID(#{block},#5,#8,300.)"));
    let round = g.add("IFCCIRCLEPROFILEDEF(.AREA.,$,$,100.)");
    let o = g.add("IFCCARTESIANPOINT((0.,0.,100.))");
    let at = g.add(&format!("IFCAXIS2PLACEMENT3D(#{o},$,$)"));
    let tool = g.add(&format!("IFCEXTRUDEDAREASOLID(#{round},#{at},#8,300.)"));
    let cut = g.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{body},#{tool})"));
    g.proxy("Cut", &[cut]);
    let m = g.import().model;
    let volume = crate::ifc_geometry_tests::volume(&crate::ifc_geometry_tests::mesh(&m, "Cut"));
    // The import draws the circle in 24 chords: a polygon of area 12 sin(15°) r².
    let hole = 24.0 / 2.0 * (std::f64::consts::TAU / 24.0).sin() * 100.0 * 100.0 * 200.0;
    let want = 1000.0 * 600.0 * 300.0 - hole;
    assert!((volume - want).abs() < 1e-6 * want, "{volume} for {want}");
}

#[test]
fn every_placement_of_an_exact_solid_has_square_axes() {
    let s = placed("Post", post(), false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    // Every placement's axis and reference are square to each other: an IFC reader builds its y as their cross product.
    let dirs: std::collections::BTreeMap<&str, [f64; 3]> = f
        .lines()
        .filter_map(|l| {
            let (id, rest) = l.split_once("=IFCDIRECTION((")?;
            let v: Vec<f64> = rest.trim_end_matches("));").split(',').map(|x| x.parse().unwrap()).collect();
            (v.len() == 3).then(|| (id, [v[0], v[1], v[2]]))
        })
        .collect();
    let mut checked = 0;
    for l in f.lines().filter(|l| l.contains("=IFCAXIS2PLACEMENT3D(") && !l.contains(",$,$)")) {
        let args: Vec<&str> = l.split('(').nth(1).unwrap().trim_end_matches(");").split(',').collect();
        let (a, b) = (dirs[args[1]], dirs[args[2]]);
        assert!(crate::view3d::dot(a, b).abs() < 1e-9, "{l}");
        checked += 1;
    }
    assert!(checked >= 2, "the base's and the ring's");
}

#[test]
fn a_file_read_back_brings_every_component_in_with_its_volume() {
    for (name, forms) in [("Post", post()), ("Panel", panel())] {
        for mirrored in [false, true] {
            let s = placed(name, forms.clone(), mirrored);
            let text = export_as(&s.model, Origin::Internal, Schema::Ifc4);
            let back = crate::import::ifc(text.as_bytes(), "back").unwrap_or_else(|e| panic!("{name}: {e}"));
            let volume = |m: &crate::model::Model| -> f64 {
                m.elements
                    .values()
                    .filter_map(|e| match e {
                        Element::Component(c) => Some(c),
                        _ => None,
                    })
                    .flat_map(|c| m.component_local_pieces(c))
                    .map(|p| crate::ifc_geometry_tests::volume(&p.tris))
                    .sum()
            };
            let (was, is) = (volume(&s.model), volume(&back.model));
            assert!(is > 0.0, "{name}: nothing came back: {:?}", back.skipped);
            // The import draws arcs in its own chords and cuts a difference's second solid from its first: the void
            // part way comes back.
            assert!((is - was).abs() < 0.02 * was, "{name} {mirrored}: {is} back for {was}");
        }
    }
}

/// Copies of cabinet `name` ([`cabinet`], shared if `shared`): A at x 0, A mirrored at 5000 and B at 9000, each turned 20
/// degrees.
fn cabinets(name: &str, shared: bool) -> Session {
    let mut s = Session::new();
    cabinet(&mut s, name, shared);
    for (t, x, mirrored) in [("A", 0, false), ("A", 5000, true), ("B", 9000, false)] {
        exec(&mut s, "component", json!({"family": name, "type": t, "at": [x, 0], "angle": 20, "mirrored": mirrored}));
    }
    s
}

/// The model's components, in their order.
fn components(m: &crate::model::Model) -> Vec<&crate::model::Component> {
    m.elements
        .values()
        .filter_map(|e| match e {
            Element::Component(c) => Some(c),
            _ => None,
        })
        .collect()
}

/// The box round `pts`.
fn bounds(pts: impl IntoIterator<Item = [f64; 3]>) -> ([f64; 3], [f64; 3]) {
    pts.into_iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(lo, hi), p| {
        (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k])))
    })
}

#[test]
fn a_component_whose_parts_nest_two_deep_is_written_exactly_its_mirrored_copy_too() {
    let s = cabinets("Cabinet", false);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "{:?}", bodies(&f));
    // Each handle's two knobs and B's knob of a pull turned; the cabinets, the handles' bars and A's levers swept.
    assert_eq!([count(&f, "IFCREVOLVEDAREASOLID"), count(&f, "IFCEXTRUDEDAREASOLID")], [2 + 2 + 3, 3 + 3 + 2]);
    assert!(bodies(&f).iter().all(|l| l.contains("'SweptSolid'")), "{:?}", bodies(&f));
    // Every piece's solids, the nested ones where they stand, mirrored with their copy: their box and volume its mesh's,
    // within the chords.
    for c in components(&s.model) {
        let (solids, pieces) = (s.model.component_family_solids(c), s.model.component_family_pieces(c));
        assert_eq!(solids.iter().map(|(p, _)| p).collect::<Vec<_>>(), pieces.iter().collect::<Vec<_>>());
        assert!(solids.iter().filter(|(p, _)| !p.path.is_empty()).count() >= 3, "a handle, its knobs and a pull");
        for (piece, e) in &solids {
            let e = e.as_ref().unwrap_or_else(|| panic!("{} {}: a piece with no solid", c.type_name, c.mirrored));
            let exact = bounds(e.iter().flat_map(|x| x.body.sampled()));
            let mesh = bounds(piece.tris.iter().flatten().copied());
            assert!((0..3).all(|k| (exact.0[k] - mesh.0[k]).abs() < 0.1 && (exact.1[k] - mesh.1[k]).abs() < 0.1), "{exact:?} vs {mesh:?}");
            let v: f64 = e.iter().map(|x| x.volume().unwrap()).sum();
            let m = crate::ifc_geometry_tests::volume(&piece.tris);
            // The knobs' round sides turn 90 degrees on a radius of 14: their chords fall inside by up to 2 %.
            assert!(m <= v * (1.0 + 1e-9) && (v - m) / v < 0.02, "{m} vs {v}");
        }
    }
    let flat = faceted(|| export_as(&s.model, Origin::Internal, Schema::Ifc4));
    assert_eq!([count(&flat, "IFCREVOLVEDAREASOLID"), count(&flat, "IFCTRIANGULATEDFACESET")], [0, 3 + 3 + 3 * 2 + 2 + 1]);
}

#[test]
fn copies_of_a_component_whose_parts_nest_written_exactly_come_back_as_their_types() {
    let s = cabinets("Cabinet", false);
    let text = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    let back = crate::import::ifc(text.as_bytes(), "back").unwrap();
    let mut came: Vec<(f64, String, bool, f64)> = components(&back.model)
        .into_iter()
        .map(|c| {
            let v: f64 = back.model.component_local_pieces(c).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum();
            (c.at.0, c.type_name.clone(), c.mirrored, v)
        })
        .collect();
    came.sort_by(|a, b| a.0.total_cmp(&b.0));
    let kinds: Vec<(&str, bool)> = came.iter().map(|c| (c.1.as_str(), c.2)).collect();
    assert_eq!(kinds, [("A", false), ("A", true), ("B", false)]);
    for (c, was) in came.iter().zip(components(&s.model)) {
        let v: f64 = s.model.component_local_pieces(was).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum();
        assert!((c.3 - v).abs() < 0.02 * v, "{}: {} back for {v}", c.1, c.3);
    }
}

/// What a file brings back: each component's family, type, hand and volume, sorted.
fn came_back(text: &str) -> Vec<(String, String, bool, f64)> {
    let m = crate::import::ifc(text.as_bytes(), "back").unwrap().model;
    let mut out: Vec<_> = components(&m)
        .into_iter()
        .map(|c| {
            let v: f64 = m.component_local_pieces(c).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum();
            (c.family.clone(), c.type_name.clone(), c.mirrored, v)
        })
        .collect();
    out.sort_by(|a, b| (&a.0, &a.1, a.2).cmp(&(&b.0, &b.1, b.2)).then(a.3.total_cmp(&b.3)));
    out
}

#[test]
fn shared_parts_are_written_exactly_each_in_its_own_element_mirrored_with_their_host() {
    let s = cabinets("Shared Cabinet", true);
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    let flat = faceted(|| export_as(&s.model, Origin::Internal, Schema::Ifc4));
    // Three cabinets, each its handle, the handle's two knobs and its pull: fifteen bodies, one solid each.
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "{:?}", bodies(&f));
    assert_eq!(bodies(&f).len(), 15);
    assert!(bodies(&f).iter().all(|l| l.contains("'SweptSolid'")), "{:?}", bodies(&f));
    assert_eq!([count(&f, "IFCREVOLVEDAREASOLID"), count(&f, "IFCEXTRUDEDAREASOLID")], [7, 8]);
    assert_eq!([bodies(&flat).len(), count(&flat, "IFCTRIANGULATEDFACESET")], [15, 15]);
    // The parts are aggregated as before, and come back as the faceted file's do.
    assert_eq!(count(&f, "IFCRELAGGREGATES"), count(&flat, "IFCRELAGGREGATES"));
    let (exact, was) = (came_back(&f), came_back(&flat));
    assert_eq!(exact.len(), was.len());
    for (e, w) in exact.iter().zip(&was) {
        assert_eq!((&e.0, &e.1, e.2), (&w.0, &w.1, w.2), "{exact:?}\n{was:?}");
        assert!((e.3 - w.3).abs() < 0.02 * w.3, "{e:?} for {w:?}");
    }
}

/// Family `name`: a box 600 by 400 and 300 high less a round void part way down from its top, a tapered pull nested on
/// its top.
fn pull_box(s: &mut Session, name: &str) {
    exec(
        s,
        "family",
        json!({"name": name, "category": "furniture", "types": {"A": {}},
               "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 300, "material": "Timber"},
                         {"sketch": [{"centre": [450, 200], "radius": 50}], "from": 200, "to": 310, "void": true}]}),
    );
    exec(s, "family", json!({"name": name, "nest": {"definition": tapered_pull(false), "name": "Pull"}}));
    exec(s, "family", json!({"name": name, "nested_instance": {"family": "Pull", "type": "P", "at": [150, 200], "offset": 300}}));
}

#[test]
fn a_component_with_a_nested_part_that_has_no_exact_solid_is_a_solid_model_its_cut_a_csg_solid_and_the_part_a_brep() {
    let mut s = Session::new();
    pull_box(&mut s, "Pull Box");
    for (x, mirrored) in [(0, false), (5000, true)] {
        exec(&mut s, "component", json!({"family": "Pull Box", "type": "A", "at": [x, 0], "angle": 30, "mirrored": mirrored}));
    }
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!(count(&f, "IFCTRIANGULATEDFACESET"), 0, "no face set in a body of solids");
    assert!(bodies(&f).iter().all(|l| l.contains("'SolidModel'")), "{:?}", bodies(&f));
    assert_eq!([count(&f, "IFCCSGSOLID"), count(&f, "IFCFACETEDBREP"), count(&f, "IFCCLOSEDSHELL")], [2, 2, 2]);
    // The pull's triangles a closed surface, mirrored with its copy too: a B-rep's shell.
    for c in components(&s.model) {
        let solids = s.model.component_family_solids(c);
        assert_eq!(solids.iter().map(|(_, e)| e.is_some()).collect::<Vec<_>>(), [true, false]);
        assert!(crate::project_geometry::occupied(&solids[1].0.tris).is_some());
    }
    // As before under the switch, and in IFC2x3.
    let flat = faceted(|| export_as(&s.model, Origin::Internal, Schema::Ifc4));
    assert_eq!([count(&flat, "IFCFACETEDBREP"), count(&flat, "IFCCSGSOLID"), count(&flat, "IFCTRIANGULATEDFACESET")], [0, 0, 4]);
    let old = export_as(&s.model, Origin::Internal, Schema::Ifc2x3);
    assert_eq!([count(&old, "IFCFACETEDBREP"), count(&old, "IFCCSGSOLID")], [4, 0]);
    // Read back, both are of one type, the second mirrored, each with its cut and its pull.
    let was: f64 = s.model.component_local_pieces(components(&s.model)[0]).iter().map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum();
    let cut = std::f64::consts::PI * 50.0 * 50.0 * 100.0;
    let back = came_back(&f);
    assert_eq!(back.iter().map(|c| (c.1.as_str(), c.2)).collect::<Vec<_>>(), [("A", false), ("A", true)], "{back:?}");
    for c in &back {
        // Well within the cut, and the pull, a twentieth of it.
        assert!((c.3 - was).abs() < 0.02 * cut, "{c:?} for {was}");
    }
}

/// A closed ball of radius 100 at `centre`, `n` rings of `2 n` steps, facing out, its poles one corner each.
fn ball(centre: [f64; 3], n: usize) -> Vec<[[f64; 3]; 3]> {
    let at = |i: usize, j: usize| {
        let (a, b) = (std::f64::consts::PI * i as f64 / n as f64, std::f64::consts::PI * (j % (2 * n)) as f64 / n as f64);
        let r = if i == 0 || i == n { 0.0 } else { a.sin() };
        [centre[0] + 100.0 * r * b.cos(), centre[1] + 100.0 * r * b.sin(), centre[2] + 100.0 * a.cos()]
    };
    let mut out = Vec::new();
    for i in 0..n {
        for j in 0..2 * n {
            let [a, b, c, d] = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            if i + 1 < n {
                out.push([a, b, c]);
            }
            if i > 0 {
                out.push([a, c, d]);
            }
        }
    }
    out
}

#[test]
fn a_component_mostly_of_a_closed_mesh_is_all_face_sets_and_no_larger_than_before() {
    // A box with a closed ball beside it: a few triangles are a B-rep; many, five times a face set's size, are not.
    for (rings, breps) in [(6, 1), (24, 0)] {
        let mut s = Session::new();
        exec(
            &mut s,
            "family",
            json!({"name": "Ball Box", "category": "furniture", "types": {"A": {}},
                   "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 300}]}),
        );
        let mesh = ball([300.0, 200.0, 500.0], rings);
        assert_eq!(mesh.len(), 4 * rings * (rings - 1));
        assert!(crate::project_geometry::occupied(&mesh).is_some_and(|v| v > 0.0), "closed, facing out");
        let form: crate::family::Form = serde_json::from_value(json!({"mesh": mesh})).unwrap();
        s.model_mut().families.get_mut("Ball Box").unwrap().forms.push(form);
        exec(&mut s, "component", json!({"family": "Ball Box", "type": "A", "at": [0, 0]}));
        let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
        let sets = if breps == 0 { 2 } else { 0 };
        assert_eq!(
            [count(&f, "IFCFACETEDBREP"), count(&f, "IFCEXTRUDEDAREASOLID"), count(&f, "IFCTRIANGULATEDFACESET")],
            [breps, breps, sets]
        );
        if breps == 0 {
            assert_eq!(steady(&f), steady(&faceted(|| export_as(&s.model, Origin::Internal, Schema::Ifc4))));
        }
    }
}

#[test]
fn a_component_with_an_open_surface_beside_its_solids_is_all_triangles() {
    let mut s = Session::new();
    exec(
        &mut s,
        "family",
        json!({"name": "Sheet Box", "category": "furniture", "types": {"A": {}},
               "forms": [{"profile": [[0, 0], [600, 0], [600, 400], [0, 400]], "to": 300}]}),
    );
    let sheet: crate::family::Form = serde_json::from_value(
        json!({"mesh": [[[0, 0, 400], [600, 0, 400], [600, 400, 400]], [[0, 0, 400], [600, 400, 400], [0, 400, 400]]]}),
    )
    .unwrap();
    s.model_mut().families.get_mut("Sheet Box").unwrap().forms.push(sheet);
    exec(&mut s, "component", json!({"family": "Sheet Box", "type": "A", "at": [0, 0]}));
    let f = export_as(&s.model, Origin::Internal, Schema::Ifc4);
    assert_eq!([count(&f, "IFCTRIANGULATEDFACESET"), count(&f, "IFCEXTRUDEDAREASOLID"), count(&f, "IFCFACETEDBREP")], [2, 0, 0]);
}

/// A door whose void, a rectangle under a half circle, is its opening.
const ARCHED_DOOR: &str = r#"family {"name": "Arched Door", "category": "door", "types": {"A": {}}, "parameters": [{"name": "Width", "value": 1000}, {"name": "Height", "value": 1500}], "forms": [{"void": true, "plane": "xz", "sketch": [{"start": [-500, 0], "end": [500, 0]}, {"start": [500, 0], "end": [500, 1000]}, {"start": [500, 1000], "end": [-500, 1000], "turn": 180}, {"start": [-500, 1000], "end": [-500, 0]}], "from": -300, "to": 300}, {"profile": [[-450, -20], [450, -20], [450, 20], [-450, 20]], "from": 0, "to": 1400, "material": "Timber"}]}"#;

/// `n` doors and windows of the library's families in walls, flipped each of the four ways in turn; a door whose void is
/// its opening, a rectangle under a half circle, flipped too; the last wall's slanted, its doors and windows vertical.
fn doors(n: usize) -> Session {
    let mut s = Session::new();
    s.script(r#"type {"category": "wall", "name": "W200", "thickness": 200}"#).unwrap();
    s.script(ARCHED_DOOR).unwrap();
    let families = [
        ("door", "Single Door"),
        ("door", "Double Door"),
        ("door", "Sliding Door"),
        ("window", "Fixed Window"),
        ("window", "Casement Window"),
        ("window", "Sliding Window"),
        ("door", "Arched Door"),
    ];
    let per = 16;
    let walls = n.div_ceil(per);
    let mut ids = Vec::new();
    for k in 0..walls {
        let y = k as f64 * 4000.0;
        let slant = if k + 1 == walls && walls > 1 { 6 } else { 0 };
        let w = json!({"points": [[0, y], [per as f64 * 2600.0, y]], "type": "W200", "height": 3200, "slant": slant});
        let made = s.execute("wall", &w).unwrap();
        ids.push(made["ids"][0].as_u64().unwrap());
    }
    for i in 0..n {
        let (kind, family) = families[i % families.len()];
        let (hand, facing) = [(false, false), (true, false), (false, true), (true, true)][(i / families.len()) % 4];
        let o = json!({"wall": ids[i / per], "offset": 1300.0 + 2600.0 * (i % per) as f64, "family": family,
                       "flip_hand": hand, "flip_facing": facing});
        s.execute(kind, &o).unwrap();
    }
    s
}

/// Gabled curtain walls of a 1000 by 1000 pattern, their top rows' panels and mullions cut by the gable, each with a door
/// or a window filling a cell, two of them flipped.
fn curtains() -> Session {
    let mut s = Session::new();
    let c = json!({"columns": {"segments": [1000]}, "rows": {"segments": [1000]}});
    s.execute("type", &json!({"category": "wall", "name": "CW", "curtain": c})).unwrap();
    for k in 0..4 {
        let x = k as f64 * 5000.0;
        let made = s.execute("wall", &json!({"points": [[x, 0], [x + 3000.0, 0]], "type": "CW", "height": 3000})).unwrap();
        let id = made["ids"][0].as_u64().unwrap();
        let gable = json!([[[0, 0], [3000, 0], [3000, 3000], [1500, 4500], [0, 3000]]]);
        s.execute("modify", &json!({"id": id, "profile": gable})).unwrap();
        let (kind, family) = if k % 2 == 0 { ("door", "Single Door") } else { ("window", "Fixed Window") };
        s.execute(kind, &json!({"wall": id, "column": 1, "row": 0, "family": family, "flip_hand": k > 1})).unwrap();
    }
    s
}

/// `n` components whose families nest, and doors with nested parts: cabinets ([`cabinet`]) three levels deep, half of
/// them with their parts shared (each an element of its own), and a box with a nested blend beside its cut, every fifth
/// component mirrored; and in walls, lever doors ([`lever_door`]) flipped each of the four ways in turn, every third one with a nested
/// blend.
fn nested(n: usize) -> Session {
    let mut s = Session::new();
    cabinet(&mut s, "Cabinet", false);
    cabinet(&mut s, "Shared Cabinet", true);
    pull_box(&mut s, "Pull Box");
    lever_door(&mut s, "Lever Door", false, &[]);
    lever_door(&mut s, "Pull Door", false, &[("Pull", tapered_pull(false))]);
    let grid = |i: usize| [(i % 20) as f64 * 1500.0, (i / 20) as f64 * 1500.0];
    for i in 0..n {
        let family = ["Cabinet", "Shared Cabinet", "Pull Box"][i % 3];
        let ty = if family == "Pull Box" || i % 2 == 0 { "A" } else { "B" };
        let c = json!({"family": family, "type": ty, "at": grid(i), "angle": (i * 13) % 360, "mirrored": i % 5 == 1});
        exec(&mut s, "component", c);
    }
    s.script(r#"type {"category": "wall", "name": "W200", "thickness": 200}"#).unwrap();
    let per = 16;
    let doors = n / 2;
    for k in 0..doors.div_ceil(per) {
        let y = -4000.0 - k as f64 * 4000.0;
        let w = json!({"points": [[0, y], [per as f64 * 2600.0, y]], "type": "W200", "height": 3200});
        let id = exec(&mut s, "wall", w)["ids"][0].as_u64().unwrap();
        for j in 0..per.min(doors - k * per) {
            let i = k * per + j;
            let (hand, facing) = [(false, false), (true, false), (false, true), (true, true)][i % 4];
            let family = if i % 3 == 2 { "Pull Door" } else { "Lever Door" };
            let o = json!({"wall": id, "offset": 1300.0 + 2600.0 * j as f64, "family": family, "flip_hand": hand, "flip_facing": facing});
            exec(&mut s, "door", o);
        }
    }
    s
}

/// A plate 2200 by 2200 by 100 with `n` pockets 60 across and 40 deep in its top, square or `round`, apart, in rows of twenty.
fn pockets(n: usize, round: bool) -> Json {
    let square = |x: f64, y: f64, w: f64| {
        let c = [[x, y], [x + w, y], [x + w, y + w], [x, y + w]];
        (0..4).map(|i| json!({"start": c[i], "end": c[(i + 1) % 4]})).collect::<Vec<_>>()
    };
    let mut forms = vec![json!({"sketch": square(0.0, 0.0, 2200.0), "from": 0, "to": 100})];
    // Eight to a void form, each its own cut.
    for k in (0..n).step_by(8) {
        let at = |i: usize| {
            let (x, y) = (50.0 + 105.0 * (i % 20) as f64, 50.0 + 105.0 * (i / 20) as f64);
            if round { vec![json!({"centre": [x + 30.0, y + 30.0], "radius": 30})] } else { square(x, y, 60.0) }
        };
        let sketch: Vec<Json> = (k..n.min(k + 8)).flat_map(at).collect();
        forms.push(json!({"sketch": sketch, "from": 60, "to": 110, "void": true}));
    }
    json!(forms)
}

#[test]
fn a_form_of_many_cuts_comes_back_with_them_all_and_past_the_limit_is_triangles() {
    let max = crate::csg::MAX_CUTS;
    for (n, round) in [(15, false), (16, false), (17, false), (40, false), (40, true), (max, false), (max + 1, false)] {
        let s = placed("Plate", pockets(n, round), false);
        let text = export_as(&s.model, Origin::Internal, Schema::Ifc4);
        let exact = n <= max;
        assert_eq!(count(&text, "IFCBOOLEANRESULT"), if exact { n } else { 0 }, "{n}");
        assert_eq!(count(&text, "IFCTRIANGULATEDFACESET"), usize::from(!exact), "{n}");
        let back = crate::import::ifc(text.as_bytes(), "back").unwrap();
        let volume = |m: &crate::model::Model| -> f64 {
            let components = m.elements.values().filter_map(|e| if let Element::Component(c) = e { Some(c) } else { None });
            components.flat_map(|c| m.component_local_pieces(c)).map(|p| crate::ifc_geometry_tests::volume(&p.tris)).sum()
        };
        let (is, was) = (volume(&back.model), volume(&s.model));
        assert!(back.skipped.is_empty(), "{n}, round {round}: {:?}", back.skipped);
        // Less than half of one pocket.
        assert!((is - was).abs() < 50_000.0, "{n}, round {round}: {is} back for {was}");
    }
}

#[test]
fn a_body_of_more_cuts_than_the_import_reads_is_left_out_and_said_so() {
    let block = |g: &mut crate::ifc_geometry_tests::G| {
        let p = g.add("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1000.,600.)");
        g.add(&format!("IFCEXTRUDEDAREASOLID(#{p},#5,#8,300.)"))
    };
    // One cut in another, one too many; and twenty unions each of the one before with itself, two million solids in all.
    let long = |g: &mut crate::ifc_geometry_tests::G| {
        let (body, tool) = (block(g), block(g));
        (0..=256).fold(body, |b, _| g.add(&format!("IFCBOOLEANRESULT(.DIFFERENCE.,#{b},#{tool})")))
    };
    let wide = |g: &mut crate::ifc_geometry_tests::G| {
        let body = block(g);
        (0..20).fold(body, |b, _| g.add(&format!("IFCBOOLEANRESULT(.UNION.,#{b},#{b})")))
    };
    for (name, make) in [("Long", &long as &dyn Fn(&mut crate::ifc_geometry_tests::G) -> u32), ("Wide", &wide)] {
        let mut g = crate::ifc_geometry_tests::G::new();
        let item = make(&mut g);
        g.proxy(name, &[item]);
        let back = g.import();
        assert!(back.skipped.iter().any(|s| s.contains("it is cut more times than BIMCraft reads")), "{name}: {:?}", back.skipped);
    }
}

/// Synthetic models for [`write_and_time_exact_against_faceted`]: `n` panels and `n` posts, of twenty sizes, `n` of the
/// library's families, the sample house, CI's IFC coverage, the doors and windows of [`doors`], the curtain walls of
/// [`curtains`] and the nesting components and doors of [`nested`].
fn bench_models(n: usize) -> Vec<(&'static str, Session)> {
    let grid = |i: usize| [(i % 20) as f64 * 1500.0, (i / 20) as f64 * 1500.0];
    let family = |s: &mut Session, name: &str, forms: Json| {
        // Twenty sizes, as a family's types may hold so many triangles together.
        let types: serde_json::Map<String, Json> = (0..20).map(|i| (format!("T{i}"), json!({"H": 200 + 7 * i}))).collect();
        let f = json!({"name": name, "category": "furniture", "parameters": [{"name": "H", "value": 300}], "types": types, "forms": forms});
        s.script(&format!("family {f}")).unwrap();
    };
    let mut out = Vec::new();
    use crate::ifc_exact_sweep_tests::{frame, grooved, rail};
    for (label, name, forms) in [
        ("panels", "Panel", panel()),
        ("posts", "Post", post()),
        ("frames", "Frame", json!([frame()])),
        ("rails", "Rail", json!([rail()])),
        ("grooves", "Grooved", grooved()),
    ] {
        let mut s = Session::new();
        family(&mut s, name, forms);
        for i in 0..n {
            let c = json!({"family": name, "type": format!("T{}", i % 20), "at": grid(i), "angle": (i * 13) % 360});
            s.script(&format!("component {c}")).unwrap();
        }
        out.push((label, s));
    }
    let mut s = Session::new();
    let names: Vec<String> = s.model.families.keys().cloned().collect();
    for i in 0..n {
        let c = json!({"family": names[i % names.len()], "at": grid(i), "angle": (i * 13) % 360});
        let _ = s.script(&format!("component {c}"));
    }
    out.push(("library", s));
    out.push(("doors", doors(n)));
    out.push(("curtains", curtains()));
    out.push(("nested", nested(n)));
    // The sample house and CI's IFC coverage, as CI writes them.
    let mut s = Session::new();
    s.script(crate::sample::SAMPLE).unwrap();
    out.push(("house", s));
    let mut s = Session::new();
    s.script(include_str!("../../../ci/ifc-coverage.txt")).unwrap();
    out.push(("coverage", s));
    out
}

/// Writes each synthetic model exact and faceted, in IFC4 (and IFC4.3 and IFC2x3 exact) to `BIMCRAFT_IFC_BENCH` (a folder),
/// and prints the size and the export time of each, the median of seven.
#[test]
#[ignore = "writes files and times exports: run alone, with BIMCRAFT_IFC_BENCH set, --nocapture"]
fn write_and_time_exact_against_faceted() {
    let dir = std::path::PathBuf::from(std::env::var("BIMCRAFT_IFC_BENCH").expect("BIMCRAFT_IFC_BENCH, a folder"));
    std::fs::create_dir_all(&dir).unwrap();
    let n: usize = std::env::var("BIMCRAFT_IFC_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
    let time = |f: &dyn Fn() -> String| {
        let mut runs: Vec<std::time::Duration> = (0..7)
            .map(|_| {
                let t = std::time::Instant::now();
                std::hint::black_box(f());
                t.elapsed()
            })
            .collect();
        runs.sort();
        runs[3]
    };
    println!("| model | components | faceted size | exact size | faceted time | exact time |");
    for (label, s) in bench_models(n) {
        let m = &s.model;
        let exact = export_as(m, Origin::Internal, Schema::Ifc4);
        let flat = faceted(|| export_as(m, Origin::Internal, Schema::Ifc4));
        std::fs::write(dir.join(format!("{label}-exact.ifc")), &exact).unwrap();
        std::fs::write(dir.join(format!("{label}-faceted.ifc")), &flat).unwrap();
        std::fs::write(dir.join(format!("{label}-exact-ifc4x3.ifc")), export_as(m, Origin::Internal, Schema::Ifc4x3)).unwrap();
        std::fs::write(dir.join(format!("{label}-ifc2x3.ifc")), export_as(m, Origin::Internal, Schema::Ifc2x3)).unwrap();
        let te = time(&|| export_as(m, Origin::Internal, Schema::Ifc4));
        let tf = time(&|| faceted(|| export_as(m, Origin::Internal, Schema::Ifc4)));
        let components = m.elements.values().filter(|e| matches!(e, Element::Component(_))).count();
        println!("| {label} | {components} | {} | {} | {tf:?} | {te:?} |", flat.len(), exact.len());
    }
}
