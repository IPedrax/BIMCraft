//! A toposolid's contour lines and their labels: the heights its type's Contour Display (or its own interval) draws, the
//! lines where its top crosses each, and the elevations Label Contours writes across them
//! ([the site](../../../../docs/areas/site.md#contours)).

use serde_json::{Value, json};

use crate::engine::Session;
use crate::geom::P2;
use crate::model::{ContourRange, ContourSub, MAX_COORD, MIN_CONTOUR_INTERVAL, Model, Toposolid};

/// The most contour labels a toposolid holds, and the most rows a type's Contour Display has.
pub const MAX_LABELS: usize = 200;
pub const MAX_ROWS: usize = 50;

/// One height's contour lines: where a toposolid's top crosses `z`, as segments in plan, drawn in `sub`.
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub z: f64,
    pub sub: ContourSub,
    pub lines: Vec<(P2, P2)>,
}

/// An elevation Label Contours writes: at `at`, its baseline turned `angle` radians counter-clockwise from +x, reading `z`
/// (mm, the project's z); `label` is the place of the label line it is of in the toposolid's `labels`, and `sub` the
/// subcategory of the contour it labels.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelAt {
    pub at: P2,
    pub angle: f64,
    pub z: f64,
    pub label: usize,
    pub sub: ContourSub,
}

/// An error saying what to fix, unless `rows` are a Contour Display a toposolid type may have: at most [`MAX_ROWS`], each
/// from a `start` to a `stop` no lower, in mm within the model's reach, and every `interval` at least
/// [`MIN_CONTOUR_INTERVAL`] unless the row draws a `single` line.
pub fn check_rows(who: &str, rows: &[ContourRange]) -> Result<(), String> {
    if rows.len() > MAX_ROWS {
        return Err(format!("{who}: its Contour Display has {} rows; it has {MAX_ROWS} at most", rows.len()));
    }
    for (i, r) in rows.iter().enumerate() {
        let what = format!("{who}: Contour Display row {}", i + 1);
        for (name, v) in [("start", r.start), ("stop", r.stop), ("interval", r.interval)] {
            if !(v.is_finite() && v.abs() <= MAX_COORD) {
                return Err(format!("{what}: its {name} is {v}; give mm"));
            }
        }
        if r.stop < r.start {
            return Err(format!("{what}: it stops at {} mm, under where it starts, {} mm", r.stop, r.start));
        }
        if !r.single && r.interval < MIN_CONTOUR_INTERVAL {
            return Err(format!(
                "{what}: its interval is {} mm; draw a line every {MIN_CONTOUR_INTERVAL} mm at least, or make it a single line",
                r.interval
            ));
        }
    }
    Ok(())
}

/// The heights a toposolid whose top runs from `lo` to `hi` draws contour lines at, lowest first, each with its
/// subcategory: its type's `rows`, or with none, every multiple of `interval` in Primary Contours.
#[allow(clippy::todo)]
pub fn levels(rows: &[ContourRange], interval: f64, lo: f64, hi: f64) -> Vec<(f64, ContourSub)> {
    todo!("{} {interval} {lo} {hi}", rows.len())
}

/// Toposolid `t`'s contour lines, lowest first: where its own top ([`crate::site::topo::top`]) crosses each of its
/// [`levels`].
#[allow(clippy::todo)]
pub fn lines(m: &Model, t: &Toposolid) -> Vec<Contour> {
    todo!("{} {}", m.name, t.name)
}

/// The elevations toposolid `t`'s labels write: one where each label line crosses one of its contour lines.
#[allow(clippy::todo)]
pub fn labels(m: &Model, t: &Toposolid) -> Vec<LabelAt> {
    todo!("{} {}", m.name, t.name)
}

/// `label_contours`: a label line across a toposolid's contours, or its labels taken away.
#[allow(clippy::todo)]
pub fn label_contours(s: &mut Session, p: &Value) -> Result<Value, String> {
    todo!("{} {}", s.model.name, json!(p))
}
