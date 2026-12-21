//! Simplify Toposolid: a toposolid's top kept to a share of its points, those that shape it least let go
//! ([the site](../../../../docs/areas/site.md#simplify)).

use serde_json::{Value, json};

use crate::commands::{bad, id_opt, num, only};
use crate::engine::Session;
use crate::model::{Element, Model, Shape, TOL, Toposolid};
use crate::triangulation;

/// Toposolid `t`'s shape with `keep` (0 to 1) of its points: those whose height strays least from the plane fitted through
/// their neighbours are let go first; a point a split line ends at is always kept, and so is every split line.
pub fn simplified(m: &Model, t: &Toposolid, keep: f64) -> Result<Shape, String> {
    if !keep.is_finite() || keep <= 0.0 || keep > 1.0 {
        return Err(format!("`keep` must be more than 0 and at most 1, got {keep}"));
    }
    let points = &t.shape.points;
    if points.is_empty() {
        return Ok(t.shape.clone());
    }
    let _ = m;
    let n = points.len();
    let forced: Vec<bool> = points.iter().map(|p| t.shape.lines.iter().any(|l| p.at.dist(l.a) <= TOL || p.at.dist(l.b) <= TOL)).collect();
    let forced_count = forced.iter().filter(|&&f| f).count();
    let target = ((n as f64) * keep).round().clamp(0.0, n as f64) as usize;
    let target = target.max(forced_count).min(n);

    let ats: Vec<_> = points.iter().map(|p| p.at).collect();
    let lines: Vec<_> = t.shape.lines.iter().map(|l| (l.a, l.b)).collect();
    let tri = triangulation::constrained(&t.boundary, &[], &ats, &lines)?;

    // Which corner each shape point is, and each corner's height (0 for a boundary corner with no shape point).
    let mut corner_of = vec![None; n];
    let mut z_of = vec![0.0; tri.points.len()];
    let mut has_point = vec![false; tri.points.len()];
    // The triangulation's corners by where they are, on a grid of TOL: each point's found in its cell or one beside it,
    // never by a search through them all (a survey has thousands).
    let cell = |q: crate::geom::P2| ((q.0 / TOL).round() as i64, (q.1 / TOL).round() as i64);
    let mut corners: std::collections::HashMap<(i64, i64), usize> = std::collections::HashMap::with_capacity(tri.points.len());
    for (c, q) in tri.points.iter().enumerate() {
        corners.entry(cell(*q)).or_insert(c);
    }
    let corner = |q: crate::geom::P2| {
        let (x, y) = cell(q);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(|k| corners.get(&k).copied())
            .find(|&c| tri.points.get(c).is_some_and(|r| r.dist(q) <= TOL))
    };
    for (i, p) in points.iter().enumerate() {
        if let Some(c) = corner(p.at) {
            corner_of[i] = Some(c);
            if !has_point.get(c).copied().unwrap_or(true) {
                has_point[c] = true;
                z_of[c] = p.z;
            }
        }
    }

    // Neighbours of each corner, once, from the triangles' edges.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); tri.points.len()];
    for &[a, b, c] in &tri.triangles {
        for (u, v) in [(a, b), (b, c), (c, a)] {
            if let Some(au) = adj.get_mut(u) {
                au.push(v);
            }
            if let Some(av) = adj.get_mut(v) {
                av.push(u);
            }
        }
    }
    for ns in &mut adj {
        ns.sort_unstable();
        ns.dedup();
    }

    // Each point's height against the least-squares plane through its neighbours.
    let mut errors = vec![0.0; n];
    for (i, p) in points.iter().enumerate() {
        let Some(c) = corner_of.get(i).copied().flatten() else {
            continue;
        };
        let Some(ns) = adj.get(c) else { continue };
        let mut k = 0.0;
        let (mut sx, mut sy, mut sz) = (0.0, 0.0, 0.0);
        let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
        let (mut sxz, mut syz) = (0.0, 0.0);
        for &j in ns {
            let Some(q) = tri.points.get(j) else { continue };
            let z = z_of.get(j).copied().unwrap_or(0.0);
            k += 1.0;
            sx += q.0;
            sy += q.1;
            sz += z;
            sxx += q.0 * q.0;
            sxy += q.0 * q.1;
            syy += q.1 * q.1;
            sxz += q.0 * z;
            syz += q.1 * z;
        }
        let mean = if k > 0.0 { sz / k } else { 0.0 };
        let plane = if k < 3.0 {
            mean
        } else {
            let a = [[k, sx, sy], [sx, sxx, sxy], [sy, sxy, syy]];
            let rhs = [sz, sxz, syz];
            let det = det3(a);
            if det.abs() < 1e-9 {
                mean
            } else {
                let r0 = [rhs[0], a[0][1], a[0][2]];
                let r1 = [rhs[1], a[1][1], a[1][2]];
                let r2 = [rhs[2], a[1][2], a[2][2]];
                let c0 = det3([r0, r1, r2]) / det;
                let r0 = [a[0][0], rhs[0], a[0][2]];
                let r1 = [a[1][0], rhs[1], a[1][2]];
                let r2 = [a[2][0], rhs[2], a[2][2]];
                let c1 = det3([r0, r1, r2]) / det;
                let r0 = [a[0][0], a[0][1], rhs[0]];
                let r1 = [a[1][0], a[1][1], rhs[1]];
                let r2 = [a[2][0], a[2][1], rhs[2]];
                let c2 = det3([r0, r1, r2]) / det;
                c0 + c1 * p.at.0 + c2 * p.at.1
            }
        };
        if let Some(e) = errors.get_mut(i) {
            *e = (p.z - plane).abs();
        }
    }

    // Keep the forced points, then the others by error, largest first, ties by lower index.
    let mut kept = forced.clone();
    let mut rest: Vec<usize> = (0..n).filter(|&i| !forced.get(i).copied().unwrap_or(false)).collect();
    rest.sort_by(|&a, &b| {
        let ea = errors.get(a).copied().unwrap_or(0.0);
        let eb = errors.get(b).copied().unwrap_or(0.0);
        eb.total_cmp(&ea).then_with(|| a.cmp(&b))
    });
    let mut count = forced_count;
    for i in rest {
        if count >= target {
            break;
        }
        if let Some(k) = kept.get_mut(i)
            && !*k
        {
            *k = true;
            count += 1;
        }
    }
    let kept_points = points.iter().zip(&kept).filter(|&(_, &k)| k).map(|(p, _)| p.clone()).collect();
    Ok(Shape { points: kept_points, lines: t.shape.lines.clone() })
}

/// Determinant of a 3×3 matrix given by its rows.
fn det3(a: [[f64; 3]; 3]) -> f64 {
    let a00 = a.first().and_then(|r| r.first()).copied().unwrap_or(0.0);
    let a01 = a.first().and_then(|r| r.get(1)).copied().unwrap_or(0.0);
    let a02 = a.first().and_then(|r| r.get(2)).copied().unwrap_or(0.0);
    let a10 = a.get(1).and_then(|r| r.first()).copied().unwrap_or(0.0);
    let a11 = a.get(1).and_then(|r| r.get(1)).copied().unwrap_or(0.0);
    let a12 = a.get(1).and_then(|r| r.get(2)).copied().unwrap_or(0.0);
    let a20 = a.get(2).and_then(|r| r.first()).copied().unwrap_or(0.0);
    let a21 = a.get(2).and_then(|r| r.get(1)).copied().unwrap_or(0.0);
    let a22 = a.get(2).and_then(|r| r.get(2)).copied().unwrap_or(0.0);
    a00 * (a11 * a22 - a12 * a21) - a01 * (a10 * a22 - a12 * a20) + a02 * (a10 * a21 - a11 * a20)
}

/// `simplify_toposolid`: `{id, keep}`, the toposolid's points kept to `keep` percent of them.
pub fn simplify_toposolid(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "simplify_toposolid";
    only(c, p, &["id", "keep"])?;
    let key = id_opt(c, p, "id")?.ok_or_else(|| bad(c, "`id`, the toposolid, is required"))?;
    let id = s.model.elements.id(key).ok_or_else(|| bad(c, format!("no element {key}")))?;
    let Some(Element::Toposolid(t)) = s.model.elements.get(id) else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    if t.host.is_some() {
        return Err(bad(c, "a sub-division has no points of its own"));
    }
    let keep = num(c, p, "keep")?.ok_or_else(|| bad(c, "`keep`, a percent (1 to 100), is required"))?;
    if !keep.is_finite() || keep <= 0.0 || keep > 100.0 {
        return Err(bad(c, format!("`keep` must be more than 0 and at most 100, got {keep}")));
    }
    let before = t.shape.points.len();
    let shape = simplified(&s.model, t, keep / 100.0).map_err(|e| bad(c, e))?;
    let after = shape.points.len();
    let new_t = if let Some(Element::Toposolid(t)) = s.model.elements.get(id) {
        Toposolid { shape, ..t.clone() }
    } else {
        return Err(bad(c, format!("{id} is not a toposolid")));
    };
    s.model_mut().elements.insert(id, Element::Toposolid(new_t));
    Ok(json!({"id": id, "points": before, "kept": after}))
}
