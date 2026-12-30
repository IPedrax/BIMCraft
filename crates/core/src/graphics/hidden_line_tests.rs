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

fn show(s: &mut Session, shown: Value) {
    run(s, "graphics", json!({"view": "Level 2", "categories": {"structuralcolumn": {"projection": {"hidden_lines": shown}}}}));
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
    show(&mut s, json!(true));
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
fn hidden_lines_are_by_category_filter_and_element_and_a_projections_alone() {
    let (mut s, _, [under, half_out]) = storeys();
    let shows = |s: &Session, id: u64| !dashed(&render::draw(&s.model, UPPER, VIEW), id).is_empty();
    run(
        &mut s,
        "filter",
        json!({"name": "Posts", "categories": ["structuralcolumn"], "rules": [{"field": "Level", "op": "equals", "value": "Level 1"}]}),
    );
    run(&mut s, "graphics", json!({"view": "Level 2", "filters": [{"filter": "Posts", "projection": {"hidden_lines": true}}]}));
    assert!(shows(&s, under) && shows(&s, half_out));
    // An element's own goes before the filter's, false explicitly; null inherits again.
    let own = |v: Value| json!({"view": "Level 2", "elements": {under.to_string(): {"projection": {"hidden_lines": v}}}});
    run(&mut s, "graphics", own(json!(false)));
    assert!(!shows(&s, under) && shows(&s, half_out));
    let saved = s.model.to_json().unwrap();
    let (back, left) = Model::read(&saved).unwrap();
    assert!(left.is_empty() && back == *s.model, "{left:?}");
    run(&mut s, "graphics", own(json!(null)));
    assert!(shows(&s, under));
    // In the projection's own dash and colour, as the rest of its lines.
    let style = json!({"projection": {"hidden_lines": true, "dash": "dotted", "color": [200, 0, 0]}});
    run(&mut s, "graphics", json!({"view": "Level 2", "filters": [], "categories": {"structuralcolumn": style}}));
    let d = render::draw(&s.model, UPPER, VIEW);
    assert!(!dashed(&d, under).is_empty());
    assert!(lines(&d, under).iter().all(|(_, c, dash)| *c == render::Rgb(200, 0, 0) && dash.as_ref().is_some_and(|k| *k != [10.0, 5.0])));
    // What the view cuts isn't below its cut: refused there, and the model is as it was.
    let before = s.model.clone();
    let e = s.execute("graphics", &json!({"view": "Level 2", "categories": {"wall": {"cut": {"hidden_lines": true}}}})).unwrap_err();
    assert!(e.to_string().contains("projection"), "{e}");
    assert_eq!(s.model, before);
}

#[test]
fn a_beams_hidden_lines_show_and_a_wall_left_unfilled_hides_nothing() {
    let (mut s, _, [under, _]) = storeys();
    run(&mut s, "type", json!({"category": "beam", "name": "Lintel", "width": 200, "depth": 200}));
    let beam = run(&mut s, "beam", json!({"points": [[500, 0], [1500, 0]], "level": "Level 2", "offset": -200, "type": "Lintel"}));
    let beam = beam["ids"][0].as_u64().or_else(|| beam["id"].as_u64()).unwrap();
    show(&mut s, json!(true));
    let plain = dashed(&render::draw(&s.model, UPPER, VIEW), beam).len();
    run(&mut s, "graphics", json!({"view": "Level 2", "categories": {"beam": {"projection": {"hidden_lines": true}}}}));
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
    show(&mut s, json!(true));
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
