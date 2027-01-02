//! Sheet numbering and the cost of checking model clouds after an edit.
use super::{Element, Session, field, id_of, json, on, refused, revision, run};
use crate::geom::P2;

#[test]
fn moving_a_cloud_host_obeys_the_same_issued_numbers_as_placing_a_view() {
    for starts_inside in [true, false] {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points":[[0,0],[4000,0]]}));
        let wall = *s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).unwrap().0;
        run(&mut s, "sheet", json!({"number":"A1","name":"Plan"}));
        run(&mut s, "crop", json!({"view":"Level 1","region":[[-1000,-1000],[6000,6000]]}));
        run(&mut s, "place", json!({"sheet":"A1","view":"Level 1"}));
        if !starts_inside {
            run(&mut s, "move", json!({"ids":[wall],"by":[0,10000]}));
        }
        run(&mut s, "revision_settings", json!({"by_sheet":true}));
        let open = revision(&mut s, "Open");
        run(&mut s, "revision_cloud", json!({"revision":open,"hosts":[wall]}));
        let issued = revision(&mut s, "Permit");
        run(&mut s, "revision", json!({"id":issued,"add_to":["A1"],"issued":true}));
        let number = if starts_inside { "2" } else { "1" };
        assert_eq!(field(&s, "A1", "Current Revision"), number);
        // An ordinary move is fine. Crossing the crop would renumber an issued row.
        run(&mut s, "move", json!({"ids":[wall],"by":[100,0]}));
        let crossing = json!({"ids":[wall],"by":[0,if starts_inside {10000} else {-10000}]});
        let err = refused(&mut s, "move", crossing.clone());
        assert!(err.contains("on sheet A1") && err.contains("was issued as"), "{err}");
        assert_eq!(field(&s, "A1", "Current Revision"), number);
        run(&mut s, "revision", json!({"id":issued,"issued":false}));
        run(&mut s, "move", crossing);
        assert_eq!(on(&mut s, "A1").len(), if starts_inside { 1 } else { 2 });
        if !starts_inside {
            // Once issued with its own sheet record, the earlier row no longer depends on the wall.
            run(&mut s, "revision", json!({"id":open,"issued":true}));
            run(&mut s, "revision", json!({"id":issued,"issued":true}));
            run(&mut s, "move", json!({"ids":[wall],"by":[0,10000]}));
            assert_eq!(field(&s, "A1", "Current Revision"), "2");
            assert!(
                s.model.revision_targets(s.model.revisions[0].guid, Some(s.model.guid(s.model.sheet_numbered("A1").unwrap()))).is_empty()
            );
        }
    }
}

/// Run with --ignored --nocapture. Measure the first read after each edit and then a second
/// read with the same model. Keep the fixture and the command validation outside the read timers.
#[test]
#[ignore = "timing exercise for sheet revision membership"]
fn time_clouds_on_eight_sheets_after_a_wall_edit() {
    use std::time::Instant;
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points":[[0,0],[1200,0]]}));
    let (host, sample) = s
        .model
        .elements
        .iter()
        .find_map(|(id, e)| match e {
            Element::Wall(w) => Some((*id, w.clone())),
            _ => None,
        })
        .unwrap();
    let mut changed = host;
    for i in 1..1000 {
        let start = P2(f64::from(i % 40) * 1600., f64::from(i / 40) * 2000.);
        changed = s.model_mut().insert(Element::Wall(crate::model::Wall { start, end: start + P2(1200., 0.), ..sample.clone() }));
    }
    let mut sheets = Vec::new();
    let mut plans = Vec::new();
    for i in 0..8 {
        let name = format!("View {i}");
        let number = format!("A{i}");
        let view = if i < 6 {
            run(&mut s, "duplicate_view", json!({"view":"Level 1","mode":"detailing","name":name}));
            let v = s.model.view_named(&name).unwrap();
            plans.push(v);
            v
        } else {
            let eye = if i == 6 { [-40000, -50000, 50000] } else { [80000, -60000, 45000] };
            id_of(&run(&mut s, "camera", json!({"name":name,"eye":eye,"target":[32000,24000,1500],"parallel":true})))
        };
        run(&mut s, "sheet", json!({"number":number,"name":name}));
        run(&mut s, "place", json!({"sheet":number,"view":view,"scale":200}));
        sheets.push(number);
    }
    let r = revision(&mut s, "Design");
    let base = s.model.clone();
    for case in ["plain", "free", "plans", "all", "issued"] {
        s.adopt_shared(base.clone());
        match case {
            "plain" => (),
            "free" => {
                run(&mut s, "revision_cloud", json!({"revision":r,"region":[[0,0,0],[1200,200,3000]]}));
            }
            "plans" => {
                run(&mut s, "revision_cloud", json!({"revision":r,"hosts":[host],"views":plans}));
            }
            _ => {
                run(&mut s, "revision_cloud", json!({"revision":r,"hosts":[host]}));
            }
        }
        if case == "issued" {
            run(&mut s, "revision_settings", json!({"by_sheet":true}));
            run(&mut s, "revision", json!({"id":r,"issued":true}));
        }
        for i in 0..3 {
            let start = Instant::now();
            run(&mut s, "move", json!({"ids":[changed],"by":[0,10]}));
            let edit = start.elapsed();
            let read = |s: &mut Session| {
                let t = Instant::now();
                let mut count = 0;
                let mut titles = std::time::Duration::ZERO;
                for sheet in &sheets {
                    let started = Instant::now();
                    let title = field(s, sheet, "Current Revision Description");
                    let id = s.model.sheet_numbered(sheet).unwrap();
                    let members = s.model.revisions_on(id);
                    let numbers = s.model.revision_numbers_on(id);
                    assert!(members.iter().all(|i| !numbers[*i].is_empty()));
                    titles += started.elapsed();
                    let table = run(s, "schedule", json!({"category":"revision","sheet":sheet}));
                    let rows = table["rows"].as_array().unwrap().len();
                    assert_eq!(usize::from(!title.is_empty()), rows);
                    count += rows;
                }
                (t.elapsed(), count, titles)
            };
            let (cold, n, titles) = read(&mut s);
            let (warm, same, _) = read(&mut s);
            assert_eq!(n, same);
            eprintln!("{case} {i} sheets={n} edit={edit:.2?} first={cold:.2?} repeat={warm:.2?} paper={titles:.2?}");
        }
    }
}
