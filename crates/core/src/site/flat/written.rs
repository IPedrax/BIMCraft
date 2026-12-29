//! The heights written in a drawing by its contours ([the site](../../../../../docs/areas/site.md#ground-from-flat-contours)):
//! which contour each belongs to, and what they are apart from one contour to the next.

use std::collections::{BTreeMap, HashMap};

use crate::dxf::{Align, Horizontal, Vertical};
use crate::geom::P2;
use crate::site::flat::join::{Grid, Joined};
use crate::site::flat::rise::{Rise, segments};

/// The most texts read, and the most compared two by two.
pub const MAX_TEXTS: usize = 20_000;
const MAX_COMPARED: usize = 600;

/// A number written: the middle of its lettering, how high that is, and what it says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Text {
    pub at: P2,
    pub size: f64,
    pub value: f64,
}

/// A height written by a contour, in the drawing's own unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Written {
    pub contour: usize,
    pub value: f64,
}

/// What the written heights are from one contour to the next, and one that is a whole number of steps from the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub step: f64,
    pub base: f64,
}

/// The number `words` say, as one written at `at` in drawing units, `height` high at `angle`.
pub fn text(at: P2, height: f64, angle: f64, words: &str, align: Align) -> Option<Text> {
    let said = words.trim().trim_end_matches(['m', 'M', '\'']).trim_end();
    let said = if said.contains('.') { said.to_string() } else { said.replacen(',', ".", 1) };
    let plain = said.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+'));
    let value = said.parse::<f64>().ok().filter(|v| plain && v.is_finite() && v.abs() <= 1e6)?;
    // From where it is placed to its middle: digits are about three quarters as wide as they are high.
    let wide = height * 0.75 * words.trim().chars().count() as f64;
    let x = match align.h {
        Horizontal::Left => wide / 2.0,
        Horizontal::Center => 0.0,
        Horizontal::Right => -wide / 2.0,
    };
    let y = match align.v {
        Vertical::Baseline | Vertical::Bottom => height / 2.0,
        Vertical::Middle => 0.0,
        Vertical::Top => -height / 2.0,
    };
    let way = P2(angle.to_radians().cos(), angle.to_radians().sin());
    Some(Text { at: at + way * x + way.perp() * y, size: height, value })
}

/// Which contour each of `texts` is written in or against: that whose gap it stands in, else the one it touches, where no
/// other is about as near.
pub fn read(contours: &[Joined], texts: &[Text]) -> Vec<Written> {
    let widest = contours.iter().flat_map(|c| &c.bridges).map(|[a, b]| a.dist(*b)).fold(1.0, f64::max);
    let square = |p: P2| ((p.0 / widest).floor() as i64, (p.1 / widest).floor() as i64);
    // The middle of each gap by square, how wide it is and whose.
    type Gap = (P2, f64, usize);
    let mut gaps: HashMap<(i64, i64), Vec<Gap>> = HashMap::new();
    for (k, [a, b]) in contours.iter().enumerate().flat_map(|(k, c)| c.bridges.iter().map(move |b| (k, *b))) {
        let mid = (a + b) * 0.5;
        gaps.entry(square(mid)).or_default().push((mid, a.dist(b), k));
    }
    let grid = Grid::new(segments(contours));
    let most = grid.across() * 0.02;
    let of = |t: &Text| {
        let (x, y) = square(t.at);
        let gap = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(|c| gaps.get(&c))
            .flatten()
            .map(|(mid, wide, k)| (mid.dist(t.at) / wide, *k))
            .filter(|(off, _)| *off <= 0.5)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, k)) = gap {
            return Some(k);
        }
        let mut by: BTreeMap<usize, f64> = BTreeMap::new();
        for (d, k) in grid.near(t.at, (t.size * 2.0).min(most)) {
            let e = by.entry(k).or_insert(d);
            *e = e.min(d);
        }
        let mut near: Vec<(f64, usize)> = by.into_iter().map(|(k, d)| (d, k)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        match near[..] {
            [(d, k)] if d <= t.size => Some(k),
            [(d, k), (next, _), ..] if d <= t.size && next > d * 2.0 => Some(k),
            _ => None,
        }
    };
    // The value most written at a contour; where two are as often, neither says anything.
    let mut said: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
    texts.iter().filter_map(|t| Some((of(t)?, t.value))).for_each(|(k, v)| said.entry(k).or_default().push(v));
    let most = |(contour, mut values): (usize, Vec<f64>)| {
        values.sort_by(f64::total_cmp);
        let mut runs: Vec<(usize, f64)> = values.chunk_by(|a, b| a == b).filter_map(|r| Some((r.len(), *r.first()?))).collect();
        runs.sort_by_key(|r| std::cmp::Reverse(r.0));
        match runs[..] {
            [(n, _), (m, _), ..] if n == m => None,
            [(_, value), ..] => Some(Written { contour, value }),
            [] => None,
        }
    };
    said.into_iter().filter_map(most).collect()
}

/// What `written` are from a contour to the next, by how most of them lie in `r`; none where fewer than half agree.
pub fn fit(written: &[Written], r: &Rise) -> Option<Fit> {
    // Spread over all of them where there are many.
    let every = written.len().div_ceil(MAX_COMPARED).max(1);
    let some: Vec<(usize, i64, f64)> =
        written.iter().step_by(every).filter_map(|w| Some((*r.set.get(w.contour)?, *r.level.get(w.contour)?, w.value))).collect();
    let mut steps: BTreeMap<i64, usize> = BTreeMap::new();
    for (i, a) in some.iter().enumerate() {
        for b in some[i + 1..].iter().filter(|b| b.0 == a.0 && b.1 != a.1) {
            let step = (a.2 - b.2) / (a.1 - b.1) as f64;
            // Near ones say it best: between far ones a ridge taken for a slope may lie.
            let near = 1 + 8 / (a.1 - b.1).unsigned_abs() as usize;
            if step.abs() > 1e-3 {
                *steps.entry((step.abs() * 1e3).round() as i64).or_default() += near;
            }
        }
    }
    let step = steps.into_iter().max_by_key(|(_, n)| *n).map(|(s, _)| s as f64 / 1e3)?;
    // Most stand a whole number of steps from one another.
    let mut rest: BTreeMap<i64, (usize, f64)> = BTreeMap::new();
    for (_, _, v) in &some {
        let part = ((v / step).rem_euclid(1.0) * 100.0).round() as i64 % 100;
        rest.entry(part).or_insert((0, *v)).0 += 1;
    }
    let (agree, base) = rest.into_values().max_by_key(|(n, _)| *n)?;
    (agree * 2 > some.len()).then_some(Fit { step, base })
}
