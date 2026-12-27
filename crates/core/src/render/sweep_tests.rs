use super::*;
use crate::engine::Session;
use serde_json::json;

fn swept_arc() -> (Session, Id, P2, f64) {
    let mut s = Session::new();
    s.execute(
        "family",
        &json!({"name": "Hollow band", "category": "profile", "types": {"A": {}}, "profile": [
            {"start": [0, 0], "end": [100, 0]}, {"start": [100, 0], "end": [100, 200]},
            {"start": [100, 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, 0]},
            {"start": [25, 50], "end": [25, 150]}, {"start": [25, 150], "end": [75, 150]},
            {"start": [75, 150], "end": [75, 50]}, {"start": [75, 50], "end": [25, 50]}
        ]}),
    )
    .unwrap();
    let id = s.execute("wall", &json!({"points": [[2000, 0], [0, 2000]], "arc": 90, "height": 3000})).unwrap()["ids"][0].as_u64().unwrap();
    let w = s.model.wall(id).unwrap();
    let (center, radius, _, _) = walls::Axis::of(w).arc().unwrap();
    let face = radius - walls::faces(&s.model, w).1;
    s.execute(
        "wall_sweep",
        &json!({"walls": [id], "profile": "Hollow band", "type": "A", "face": "interior", "offset": 40, "height": 1100}),
    )
    .unwrap();
    (s, id, center, face + 40.0)
}

#[test]
fn curved_sweep_plan_draws_two_cut_bands_and_projects_one_footprint() {
    let (mut s, id, center, inner) = swept_arc();
    let level = s.model.levels()[0].0;
    let view = View { angle: 0.0, cx: 1000.0, cy: 1000.0, scale: 0.5, width: 1400, height: 1400 };
    let outlines = |d: &Drawing, part: Part, bands: &[(f64, f64)]| {
        let mut radii: Vec<(f64, f64)> = d
            .prims
            .iter()
            .zip(&d.owners)
            .zip(&d.parts)
            .filter_map(|((p, &owner), &drawn_part)| match p {
                Prim::Line { pts, closed: true, .. } if owner == Some(id) && pts.len() > 4 => {
                    let radii: Vec<_> = pts.iter().map(|&px| view.mm(px).dist(center) - inner).collect();
                    if radii.iter().any(|&radius| radius < -0.01) {
                        return None;
                    }
                    assert_eq!(drawn_part, part);
                    for &radius in &radii {
                        assert!(
                            bands.iter().any(|&(lo, hi)| (radius - lo).abs() < 0.01 || (radius - hi).abs() < 0.01),
                            "radial offset {radius}"
                        );
                    }
                    Some(radii.into_iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), r| (lo.min(r), hi.max(r))))
                }
                _ => None,
            })
            .collect();
        radii.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(radii.len(), bands.len(), "visible sweep bands {radii:?}");
        for ((lo, hi), &(expected_lo, expected_hi)) in radii.into_iter().zip(bands) {
            assert!((lo - expected_lo).abs() < 0.01 && (hi - expected_hi).abs() < 0.01, "radial range {lo}..{hi}");
        }
    };
    outlines(&draw(&s.model, level, view), Part::Cut, &[(0.0, 25.0), (75.0, 100.0)]);
    s.execute("wall_sweep_remove", &json!({"wall": id, "sweep": 0})).unwrap();
    s.execute(
        "wall_sweep",
        &json!({"walls": [id], "profile": "Hollow band", "type": "A", "face": "interior", "offset": 40, "height": 700}),
    )
    .unwrap();
    outlines(&draw(&s.model, level, view), Part::Projection, &[(0.0, 100.0)]);
}

#[test]
fn curved_sweep_section_cuts_at_the_two_circle_intersections_near_a_tangent() {
    let (mut s, wall, center, inner) = swept_arc();
    let r = inner + 100.0;
    let radial = P2(0.37_f64.cos(), 0.37_f64.sin());
    let tangent = radial.perp();
    let depth = r - 0.1;
    let p = center + radial * depth - tangent * 500.0;
    let q = p + tangent * 1000.0;
    let id = s.execute("section", &json!({"start": [p.0, p.1], "end": [q.0, q.1]})).unwrap()["id"].as_u64().unwrap() as Id;
    let view = View { angle: 0.0, cx: 500.0, cy: 1200.0, scale: 4.0, width: 400, height: 900 };
    let d = section(&s.model, id, view);
    let xs: Vec<f64> = d
        .prims
        .iter()
        .zip(&d.owners)
        .filter_map(|(p, &owner)| match p {
            Prim::Fill { rings, .. } if owner == Some(wall) => Some(rings),
            _ => None,
        })
        .flatten()
        .flatten()
        .map(|&p| view.mm(p).0)
        .collect();
    let hit = ((r - depth) * (r + depth)).sqrt();
    let (min, max) = xs.into_iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
    assert!((min - (500.0 - hit)).abs() < 0.001 && (max - (500.0 + hit)).abs() < 0.001, "cut at {min}..{max}");
}
