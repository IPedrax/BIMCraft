//! Schedules of runs and fittings (WP13) and IFC's ports (WP14), through what they write: a schedule's rows, the STEP
//! file's entities and what a file reads back as.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

fn ids(r: &Value) -> Vec<Id> {
    r["ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

fn pipes(s: &mut Session, points: Value, dn: f64) -> Vec<Id> {
    ids(&run(s, "pipe", json!({"points": points, "type": "PVC Water", "size": dn, "offset": 500, "system": "Domestic Cold Water"})))
}

#[test]
fn a_pipe_schedule_lists_cut_lengths_and_a_fitting_schedule_counts_elbows_by_size_and_angle() {
    let mut s = Session::new();
    let first = pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    pipes(&mut s, json!([[0, 5000], [3000, 5000], [3000, 7000]]), 50.0);
    pipes(&mut s, json!([[0, 10000], [3000, 10000], [3000, 12000]]), 75.0);
    // A 45° turn.
    pipes(&mut s, json!([[0, 15000], [3000, 15000], [5000, 17000]]), 50.0);
    let r = run(&mut s, "schedule", json!({"category": "pipe", "fields": ["Id", "Length", "Centre Line Length"]}));
    let rows = r["rows"].as_array().unwrap();
    let row = rows.iter().find(|row| row[0].as_f64() == Some(first[0] as f64)).unwrap_or_else(|| panic!("{r}")).clone();
    // R = 1.5 × 50 and a 90° turn: the elbow takes 75 mm off the pipe and its socket 35 more.
    assert_eq!(row[1], json!(3000.0 - 110.0), "its length is between its fittings: {r}");
    assert_eq!(row[2], json!(3000.0), "its centre line's is joint to joint");
    let r = run(
        &mut s,
        "schedule",
        json!({
            "name": "Pipe Fittings",
            "category": "pipefitting",
            "fields": ["Part", "Size", "Angle", "System", "Carrier", "Count"],
            "sort": [{"field": "Size"}, {"field": "Angle"}],
            "grouped": true,
        }),
    );
    assert_eq!(
        r["rows"],
        json!([
            ["Elbow", "50 mm", 45.0, "Domestic Cold Water", "Pipe", 1.0],
            ["Elbow", "50 mm", 90.0, "Domestic Cold Water", "Pipe", 2.0],
            ["Elbow", "75 mm", 90.0, "Domestic Cold Water", "Pipe", 1.0],
        ]),
        "{r}"
    );
    // A reducer lists both its sizes.
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0]]), 75.0);
    pipes(&mut s, json!([[3000, 0], [6000, 0]]), 50.0);
    let r = run(&mut s, "schedule", json!({"category": "pipefittings", "fields": ["Part", "Size"]}));
    assert_eq!(r["rows"], json!([["Transition", "75–50 mm"]]), "{r}");
}

/// The entities of `class` in STEP file `f`: their numbers and their attributes as written.
fn entities(f: &str, class: &str) -> Vec<(u64, String)> {
    f.lines()
        .filter_map(|l| {
            let (n, rest) = l.split_once('=')?;
            let args = rest.strip_prefix(&format!("{class}("))?;
            Some((n.trim_start_matches('#').parse().ok()?, args.trim_end_matches(");").to_string()))
        })
        .collect()
}

/// The references `#n` in `args`, in order.
fn references(args: &str) -> Vec<u64> {
    args.split(|c: char| !c.is_ascii_digit() && c != '#').filter_map(|t| t.strip_prefix('#')).filter_map(|t| t.parse().ok()).collect()
}

#[test]
fn ports_are_nested_in_their_products_and_joined_pairwise() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let f = crate::ifc::export(&s.model);
    let ports = entities(&f, "IFCDISTRIBUTIONPORT");
    assert_eq!(ports.len(), 6, "two ends of each pipe and the elbow's two connectors");
    assert!(ports.iter().all(|(_, a)| a.contains(".PIPE.") && a.contains(".DOMESTICCOLDWATER.")), "{ports:?}");
    assert_eq!(ports.iter().filter(|(_, a)| a.contains(".SINK.")).count(), 2, "each pipe's start");
    let nests = entities(&f, "IFCRELNESTS");
    assert_eq!(nests.len(), 3, "the ports of each product nested in it");
    let segments: Vec<u64> = entities(&f, "IFCPIPESEGMENT").into_iter().map(|(n, _)| n).collect();
    let fitting: Vec<u64> = entities(&f, "IFCPIPEFITTING").into_iter().map(|(n, _)| n).collect();
    assert_eq!((segments.len(), fitting.len()), (2, 1));
    let port_ids: Vec<u64> = ports.iter().map(|(n, _)| *n).collect();
    for (_, a) in &nests {
        let r = references(a);
        // Relating object, then the ports.
        assert!(segments.contains(&r[0]) || fitting.contains(&r[0]), "{a}");
        assert!(r[1..].iter().all(|p| port_ids.contains(p)) && r.len() == 3, "{a}");
    }
    // The elbow's two ports each joined to a pipe's end; the open ends to nothing.
    let joins = entities(&f, "IFCRELCONNECTSPORTS");
    assert_eq!(joins.len(), 2, "{joins:?}");
    let owner = |p: u64| nests.iter().find(|(_, a)| references(a)[1..].contains(&p)).map(|(_, a)| references(a)[0]).unwrap();
    for (_, a) in &joins {
        let r = references(a);
        let (x, y) = (owner(r[0]), owner(r[1]));
        assert!((fitting.contains(&x) && segments.contains(&y)) || (fitting.contains(&y) && segments.contains(&x)), "{a}");
    }
}

#[test]
fn an_ifc_fittings_ports_read_back_as_its_joins() {
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000]]), 50.0);
    let f = crate::ifc::export(&s.model);
    let i = crate::import::ifc(f.as_bytes(), "x").unwrap();
    let m = &i.model;
    let pipes: Vec<Id> = m.elements.iter().filter(|(_, e)| e.category() == "pipe").map(|(id, _)| *id).collect();
    assert_eq!(pipes.len(), 2);
    let elbow = m
        .elements
        .values()
        .find_map(|e| match e {
            Element::Component(c) if m.families.get(&c.family).is_some_and(|f| f.category.fitting_of().is_some()) => Some(c.clone()),
            _ => None,
        })
        .expect("the elbow comes back a pipe fitting");
    let fit = elbow.fitting.as_ref().expect("which knows the runs it joins");
    assert!(!fit.auto, "as one placed by hand: the solver leaves it alone");
    let guids: Vec<_> = pipes.iter().map(|id| Some(m.guid(*id))).collect();
    assert_eq!(fit.joins.len(), 2, "{fit:?}");
    assert!(guids.iter().all(|g| fit.joins.contains(g)), "{fit:?} {guids:?}");
    // Its family took a connector at each port, so the network sees it.
    assert_eq!(m.families.get(&elbow.family).unwrap().connectors.len(), 2);
    assert!(m.check().is_ok());
}

/// IfcOpenShell, where this machine has it (`BIMCRAFT_IFCOPENSHELL`, a Python that imports `ifcopenshell`): it reads the
/// file's network back, every port nested in a product and joined to its partner. Without it the test says so and passes.
#[test]
fn ifcopenshell_reads_the_network_back() {
    let Ok(python) = std::env::var("BIMCRAFT_IFCOPENSHELL") else {
        eprintln!("ifcopenshell_reads_the_network_back: set BIMCRAFT_IFCOPENSHELL to a Python with ifcopenshell to run it");
        return;
    };
    let mut s = Session::new();
    pipes(&mut s, json!([[0, 0], [3000, 0], [3000, 2000], [6000, 2000]]), 50.0);
    let dir = std::env::temp_dir().join(format!("bimcraft-ports-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ports.ifc");
    std::fs::write(&path, crate::ifc::export(&s.model)).unwrap();
    let script = r#"
import sys, ifcopenshell
f = ifcopenshell.open(sys.argv[1])
ports = f.by_type('IfcDistributionPort')
joined = f.by_type('IfcRelConnectsPorts')
nested = {p.id() for rel in f.by_type('IfcRelNests') for p in rel.RelatedObjects}
assert all(p.id() in nested for p in ports), 'a port nested in no product'
for rel in joined:
    a, b = rel.RelatingPort, rel.RelatedPort
    assert a.Nests and b.Nests and a.Nests[0].RelatingObject != b.Nests[0].RelatingObject
print(len(ports), len(joined))
"#;
    let out = std::process::Command::new(python).arg("-I").arg("-c").arg(script).arg(&path).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "10 4", "five products, four joints");
}
