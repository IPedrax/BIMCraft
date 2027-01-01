use super::testing::*;
use crate::engine::Session;
use crate::geom::P2;
use crate::model::Model;
use crate::render::{self, Drawing, Part, Prim, View};
use serde_json::{Value, json};

/// Level 2's plan, and a window round what [`storeys`] puts in it.
const UPPER: u64 = 100001;
const VIEW: View = View { cx: 3000.0, cy: 0.0, scale: 0.2, angle: 0.0, width: 1600, height: 1000 };

/// A wall of the storey above, 400 mm thick along x from 0 to 8000, over two columns of the storey below, 300 square, that stop
/// 400 mm under it: one under its middle, at x 2000, one half out of its south face, at x 5000; and a plan that looks down to them.
fn storeys() -> (Session, u64, [u64; 2]) {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category": "wall", "name": "Thick", "thickness": 400}));
    run(&mut s, "type", json!({"category": "structuralcolumn", "name": "Post", "width": 300, "depth": 300}));
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [8000, 0]], "level": "Level 2", "type": "Thick"}))["ids"][0].as_u64().unwrap();
    let mut column = |at: Value| {
        run(&mut s, "structural_column", json!({"at": at, "level": "Level 1", "height": 2600, "type": "Post"}))["id"].as_u64().unwrap()
    };
    let columns = [column(json!([2000, 0])), column(json!([5000, -200]))];
    run(&mut s, "modify", json!({"id": UPPER, "view_range": {"cut": 1200, "bottom": -600, "depth": -600}}));
    (s, wall, columns)
}

fn show(s: &mut Session) {
    run(s, "graphics", json!({"view": UPPER, "discipline": "structural"}));
}

/// The dashed lines element `id` draws, mm, each from its least end to its greatest, rounded.
fn dashed(d: &Drawing, id: u64) -> Vec<[i64; 4]> {
    let mut out: Vec<[i64; 4]> = (d.prims.iter().zip(&d.owners))
        .filter(|(_, o)| **o == Some(id))
        .filter_map(|(p, _)| match p {
            Prim::Line { pts, dash: Some(_), .. } => Some(pts),
            _ => None,
        })
        .flat_map(|pts| pts.windows(2).map(|w| [d.view.mm(w[0]), d.view.mm(w[1])]).collect::<Vec<_>>())
        .map(|[a, b]| {
            let (a, b) = ([a.0.round() as i64, a.1.round() as i64], [b.0.round() as i64, b.1.round() as i64]);
            let (a, b) = (a.min(b), a.max(b));
            [a[0], a[1], b[0], b[1]]
        })
        .collect();
    out.sort_unstable();
    out
}

#[test]
fn a_column_under_a_wall_of_the_storey_above_shows_dashed_through_the_cut_where_the_view_says() {
    let (mut s, wall, [under, half_out]) = storeys();
    let draw = |s: &Session| render::draw(&s.model, UPPER, VIEW);
    let plain = draw(&s);
    assert!(!owned(&plain, under).is_empty(), "the plan looks down to it");
    assert!(dashed(&plain, under).is_empty() && dashed(&plain, half_out).is_empty(), "the cut hides it");
    show(&mut s);
    let d = draw(&s);
    // Its four sides under the wall's middle; of the one half out of the wall, what the wall covers.
    assert_eq!(dashed(&d, under), [[1850, -150, 1850, 150], [1850, -150, 2150, -150], [1850, 150, 2150, 150], [2150, -150, 2150, 150]]);
    assert_eq!(dashed(&d, half_out), [[4850, -200, 4850, -50], [4850, -50, 5150, -50], [5150, -200, 5150, -50]]);
    // Over the wall's poché, not under it.
    let last_fill = (d.prims.iter().zip(&d.owners)).rposition(|(p, o)| *o == Some(wall) && matches!(p, Prim::Fill { .. })).unwrap();
    let first_dash =
        (d.prims.iter().zip(&d.owners)).position(|(p, o)| *o == Some(under) && matches!(p, Prim::Line { dash: Some(_), .. })).unwrap();
    assert!(first_dash > last_fill, "{first_dash} is under the fill {last_fill}");
    // It is the column that is picked there, and what the plan drew without is as it was.
    assert!(d.pick_all(d.view.px(P2(1850.0, 0.0)), 2.0).contains(&under));
    let added =
        |p: &Prim, o: &Option<u64>| o.is_some_and(|id| [under, half_out].contains(&id)) && matches!(p, Prim::Line { dash: Some(_), .. });
    let kept = d.prims.iter().zip(&d.owners).filter(|(p, o)| !added(p, o)).map(|(p, _)| p).collect::<Vec<_>>();
    assert_eq!(kept.len(), plain.prims.len(), "nothing else changes");
    assert!(kept.iter().zip(&plain.prims).all(|(a, b)| a.same_as(b)), "nothing else changes");
    // Past the view depth there is nothing to show.
    run(&mut s, "modify", json!({"id": UPPER, "view_range": {"bottom": -300, "depth": -300}}));
    assert!(owned(&draw(&s), under).is_empty());
}

#[test]
fn discipline_and_hidden_lines_belong_to_each_plan_and_can_follow_a_template() {
    let (mut s, _, [under, _]) = storeys();
    let second = run(&mut s, "duplicate_view", json!({"view": UPPER}))["id"].as_u64().unwrap();
    let shows = |s: &Session, plan: u64| !dashed(&render::draw(&s.model, plan, VIEW), under).is_empty();
    let defaults = run(&mut s, "graphics", json!({"view": UPPER}));
    assert_eq!(defaults["discipline"], "architectural");
    assert_eq!(defaults["show_hidden_lines"], "by_discipline");
    for (discipline, on) in [
        ("structural", true),
        ("mechanical", true),
        ("electrical", true),
        ("plumbing", true),
        ("coordination", false),
        ("architectural", false),
    ] {
        run(&mut s, "graphics", json!({"view": second, "discipline": discipline, "show_hidden_lines": "by_discipline"}));
        assert_eq!(shows(&s, second), on, "{discipline}");
        assert!(!shows(&s, UPPER));
    }
    run(&mut s, "graphics", json!({"view": second, "show_hidden_lines": "all"}));
    assert!(shows(&s, second));
    run(&mut s, "graphics", json!({"view": second, "discipline": "structural", "show_hidden_lines": "none"}));
    assert!(!shows(&s, second));
    run(&mut s, "graphics", json!({"view": second, "show_hidden_lines": null}));
    assert!(shows(&s, second));
    run(&mut s, "template", json!({"name":"Structure","from":second,"controls":["discipline","show_hidden_lines"]}));
    run(&mut s, "graphics", json!({"view":UPPER,"template":"Structure"}));
    assert!(shows(&s, UPPER));
    assert!(s.execute("graphics", &json!({"view":UPPER,"discipline":"architectural"})).is_err());
    assert!(s.execute("graphics", &json!({"view":UPPER,"show_hidden_lines":"none"})).is_err());
    run(&mut s, "template", json!({"name":"Structure","show_hidden_lines":"none"}));
    assert!(!shows(&s, UPPER) && shows(&s, second));
    run(&mut s, "graphics", json!({"view":second, "categories":{"structuralcolumn":{"projection":{"color":[200,0,0],"dash":"dotted"}}}}));
    let d = render::draw(&s.model, second, VIEW);
    assert!(!dashed(&d, under).is_empty());
    assert!(lines(&d, under).iter().all(|(_, c, dash)| *c == render::Rgb(200, 0, 0) && dash.as_ref().is_some_and(|k| *k != [10.0, 5.0])));
    let saved = s.model.to_json().unwrap();
    let (back, left) = Model::read(&saved).unwrap();
    assert!(left.is_empty() && back == *s.model, "{left:?}");
    for bad in [
        json!({"view":second,"discipline":"floor"}),
        json!({"view":second,"show_hidden_lines":true}),
        json!({"view":"{3D}","show_hidden_lines":"all"}),
        json!({"view":second,"categories":{"wall":{"projection":{"hidden_lines":true}}}}),
    ] {
        assert!(s.execute("graphics", &bad).is_err(), "{bad}");
        assert_eq!(back, *s.model);
    }
}

#[test]
fn a_slab_hides_only_the_covered_parts_of_a_beam_and_leaves_its_opening_clear() {
    let mut s = Session::new();
    run(&mut s, "type", json!({"category":"beam","name":"Test","width":200,"depth":200}));
    let slab = run(
        &mut s,
        "floor",
        json!({"level":"Level 2","boundary":[[500,-900],[3500,-900],[3500,900],[500,900]],
        "openings":[[[1500,-300],[1500,300],[2500,300],[2500,-300]]]}),
    )["id"]
        .as_u64()
        .unwrap();
    let beam =
        run(&mut s, "beam", json!({"points":[[0,0],[4000,0]],"level":"Level 2","offset":-300,"type":"Test"}))["ids"][0].as_u64().unwrap();
    run(&mut s, "modify", json!({"id":UPPER,"view_range":{"cut":1200,"bottom":-700,"depth":-700}}));
    let draw = |s: &Session| render::draw(&s.model, UPPER, VIEW);
    let hits = |d: &Drawing, x: f64| d.pick_all(d.view.px(P2(x, 100.0)), 1.0).contains(&beam);
    let arch = draw(&s);
    assert!(hits(&arch, 250.0) && hits(&arch, 2000.0) && !hits(&arch, 1000.0));
    show(&mut s);
    let st = draw(&s);
    let spans = dashed(&st, beam);
    for y in [-100, 100] {
        assert!(spans.contains(&[500, y, 1500, y]) && spans.contains(&[2500, y, 3500, y]), "{spans:?}");
    }
    assert!(hits(&st, 1000.0));
    assert!(!spans.iter().any(|&[x, y, end, _]| y == 0 && x < 1500 && end > 500), "no centre line through the slab: {spans:?}");
    // A solid project style must still be confined to the two stretches under the slab.
    run(&mut s, "line_style", json!({"name":"Below slab","pen":5,"color":[30,40,50]}));
    run(&mut s, "graphics", json!({"view":UPPER,"hidden_line_style":"Below slab"}));
    let styled = draw(&s);
    let mut covered = 0;
    for prim in owned(&styled, beam) {
        if let Prim::Line { pts, color: render::Rgb(30, 40, 50), dash, .. } = prim {
            assert!(dash.is_none());
            assert!(pts.iter().all(|p| {
                let x = styled.view.mm(*p).0.round() as i64;
                (500..=1500).contains(&x) || (2500..=3500).contains(&x)
            }));
            covered += 1;
        }
    }
    assert_eq!(covered, 4);
    run(&mut s, "graphics", json!({"view":UPPER,"hidden_line_style":null}));
    let (_, kept) = render::draw_near_kept(&s.model, UPPER, VIEW, false, None);
    run(&mut s, "move", json!({"ids":[slab],"by":[0,2500]}));
    let (away, _) = render::draw_near_kept(&s.model, UPPER, VIEW, false, Some(kept));
    assert!(hits(&away, 1000.0) && !dashed(&away, beam).contains(&[500, 100, 1500, 100]));
    run(&mut s, "undo", json!({}));
    run(&mut s, "graphics", json!({"view":UPPER,"show_hidden_lines":"none"}));
    assert!(!hits(&draw(&s), 1000.0));
    run(&mut s, "graphics", json!({"view":UPPER,"hide":["floor"]}));
    assert!(hits(&draw(&s), 1000.0));
    run(&mut s, "graphics", json!({"view":UPPER,"show":["floor"],"show_hidden_lines":"all","hide":["beam"]}));
    assert!(owned(&draw(&s), beam).is_empty());
}

#[test]
fn a_beams_hidden_lines_show_and_a_wall_left_unfilled_hides_nothing() {
    let (mut s, _, [under, _]) = storeys();
    run(&mut s, "type", json!({"category": "beam", "name": "Lintel", "width": 200, "depth": 200}));
    let beam = run(&mut s, "beam", json!({"points": [[500, 0], [1500, 0]], "level": "Level 2", "offset": -200, "type": "Lintel"}));
    let beam = beam["ids"][0].as_u64().or_else(|| beam["id"].as_u64()).unwrap();
    let plain = dashed(&render::draw(&s.model, UPPER, VIEW), beam).len();
    show(&mut s);
    let shown = dashed(&render::draw(&s.model, UPPER, VIEW), beam);
    assert!(shown.len() >= plain + 4 && shown.contains(&[500, -100, 500, 100]), "{plain}: {shown:?}");
    // The wall drawn as its outline covers nothing: the column's own lines are seen, and not drawn twice.
    run(&mut s, "graphics", json!({"view": "Level 2", "categories": {"wall": {"cut": {"no_fill": true}}}}));
    let d = render::draw(&s.model, UPPER, VIEW);
    assert!(dashed(&d, under).is_empty() && !owned(&d, under).is_empty());
    let parts: Vec<Part> = d.owners.iter().zip(&d.parts).filter(|(o, _)| **o == Some(under)).map(|(_, p)| *p).collect();
    assert!(parts.iter().all(|p| *p == Part::Projection), "{parts:?}");
}

#[test]
fn a_plan_drawn_again_after_an_edit_shows_what_the_cut_hides_now() {
    let (mut s, wall, [under, half_out]) = storeys();
    show(&mut s);
    let (_, mut kept) = render::draw_near_kept(&s.model, UPPER, VIEW, false, None);
    let mut again = 0;
    // Each edit's plan drawn again from the draw before is held to the whole plan by the twin in `draw_kept`.
    let edits = [
        ("move", json!({"ids": [half_out], "by": [0, 200]}), [4, 4]),
        ("move", json!({"ids": [wall], "by": [0, 1000]}), [0, 0]),
        ("undo", json!({}), [4, 4]),
        ("modify", json!({"id": under, "at": [2000, -200]}), [3, 4]),
        ("wall", json!({"points": [[2000, -1500], [2000, -200]], "level": "Level 2", "type": "Thick"}), [4, 4]),
        ("delete", json!({"ids": [half_out]}), [4, 0]),
    ];
    for (command, params, want) in edits {
        run(&mut s, command, params.clone());
        let (d, k) = render::draw_near_kept(&s.model, UPPER, VIEW, false, Some(kept));
        again += usize::from(k.again);
        assert_eq!([under, half_out].map(|id| dashed(&d, id).len()), want, "after {command} {params}");
        kept = k;
    }
    assert!(again >= 4, "only {again} of the edits drawn again rather than whole");
}

#[test]
fn a_plan_template_styles_only_the_edges_hidden_under_the_wall() {
    let (mut s, _, [under, half]) = storeys();
    run(&mut s, "type", json!({"category":"structuralcolumn","name":"Post","width":114.3,"depth":139.7}));
    run(&mut s, "line_pattern", json!({"name":"Short","segments":[{"dash":0.75},{"space":0.68}]}));
    run(&mut s, "line_style", json!({"name":"Support","pen":7,"color":[12,34,56],"pattern":"Short","cap":"butt"}));
    run(&mut s, "template", json!({"name":"Structure","kind":"plan","scale":64,"discipline":"structural","hidden_line_style":"Support"}));
    run(&mut s, "graphics", json!({"view":UPPER,"template":"Structure"}));
    let get = |s: &mut Session| run(s, "graphics", json!({"view":UPPER}))["hidden_line_style"].clone();
    assert_eq!(get(&mut s), "Support");
    let draw = render::draw(&s.model, UPPER, VIEW);
    let custom = render::Rgb(12, 34, 56);
    let k = crate::sheet::DENSITY as f32;
    for id in [under, half] {
        let strokes = lines(&draw, id);
        assert!(strokes.iter().any(|(pen, c, dash)| *pen == 7 && *c == custom && dash.as_deref() == Some(&[0.75 * k, 0.68 * k][..])));
        assert!(strokes.iter().any(|(_, c, dash)| *c != custom && dash.is_none()));
    }
    // Its sides may be drawn as one line round the corners: what counts is the edges, and that they all take the style.
    let styled_edges = |d: &Drawing| {
        assert!(lines(d, under).iter().all(|(_, c, dash)| dash.is_some() == (*c == custom)));
        dashed(d, under)
    };
    let (left, bottom, top, right) = ([1943, -70, 1943, 70], [1943, -70, 2057, -70], [1943, 70, 2057, 70], [2057, -70, 2057, 70]);
    assert_eq!(styled_edges(&draw), [left, bottom, top, right]);
    run(&mut s, "linework", json!({"view":UPPER,"id":under,"at":[2000,69.85],"invisible":true}));
    assert_eq!(styled_edges(&render::draw(&s.model, UPPER, VIEW)), [left, bottom, right]);
    run(&mut s, "linework", json!({"view":UPPER,"id":under,"at":[2000,69.85],"remove":true}));
    assert_eq!(styled_edges(&render::draw(&s.model, UPPER, VIEW)), [left, bottom, top, right]);
    assert!(s.execute("graphics", &json!({"view":UPPER,"hidden_line_style":null})).is_err());
    assert!(s.execute("line_style", &json!({"name":"Support","delete":true})).is_err());
    run(&mut s, "line_style", json!({"name":"Support","rename":"Post"}));
    assert_eq!(get(&mut s), "Post");
    run(&mut s, "template", json!({"name":"Copied","from":UPPER}));
    let copy = run(&mut s, "template", json!({"name":"Copied"}));
    assert_eq!(copy["hidden_line_style"], "Post");
    assert!(copy["controls"].as_array().unwrap().contains(&json!("hidden_line_style")));
    run(&mut s, "template", json!({"name":"Copied","delete":true}));
    let (back, left) = Model::read(&s.model.to_json().unwrap()).unwrap();
    assert!(left.is_empty() && back == *s.model);
    run(&mut s, "template", json!({"name":"Structure","hidden_line_style":null}));
    assert!(get(&mut s).is_null());
    run(&mut s, "line_style", json!({"name":"Post","delete":true}));
    assert!(s.execute("template", &json!({"name":"Structure","hidden_line_style":"missing"})).is_err());
    assert!(s.execute("graphics", &json!({"view":"{3D}","hidden_line_style":"Post"})).is_err());
}
