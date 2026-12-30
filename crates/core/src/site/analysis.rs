//! Terrain analysis: how steep and how high a ground is, read off its top's planes ([`crate::site::topo::top`]) and
//! sorted into bands, each with the area it covers ([the site](../../../../docs/areas/site.md#terrain-analysis)).
//!
//! A top is flat pieces, so a piece has one slope and falls whole into one slope band; by height it is cut where its
//! plane crosses a break ([`geom::clip`], exact for a plane), so a band's area is what truly lies between its heights.

use serde_json::{Value, json};

use crate::commands::{absent, bad, hundredth, ids_param, m2, only, optional_flag};
use crate::engine::Session;
use crate::geom;
use crate::model::{Element, Id, MAX_COORD, Model, Toposolid};
use crate::site::topo::{self, Piece};

/// The most breaks a list of slopes or elevations has, and the bands made when none is given.
pub const MAX_BREAKS: usize = 100;
const OWN_BANDS: f64 = 5.0;

/// A band of slopes (%) or of elevations (mm): from `from` up to `to`, either open when None, and the plan area in it, mm².
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub area: f64,
}

/// What a ground's top measures.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// Its area in plan and on the slope, mm².
    pub area: f64,
    pub surface: f64,
    /// Its lowest, highest and mean height (by plan area), mm in the project's z.
    pub low: f64,
    pub high: f64,
    pub mean: f64,
    /// Its mean (by plan area) and steepest slope, rise over run.
    pub mean_slope: f64,
    pub max_slope: f64,
    pub slopes: Vec<Band>,
    pub elevations: Vec<Band>,
}

/// A piece's slope, rise over run.
fn slope((_, plane): &Piece) -> f64 {
    plane.g.0.hypot(plane.g.1)
}

/// A round step no smaller than `x`: 1, 2 or 5 times a power of ten.
fn round_step(x: f64) -> f64 {
    if !(x.is_finite() && x > 0.0) {
        return 1.0;
    }
    let unit = 10f64.powf(x.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * unit).find(|s| *s >= x * (1.0 - 1e-9)).unwrap_or(10.0 * unit)
}

/// Breaks of its own between `lo` and `hi`: round steps, a handful of bands, none where the two are one.
fn own_breaks(lo: f64, hi: f64) -> Vec<f64> {
    if !(lo.is_finite() && hi.is_finite()) || hi - lo < 1e-6 {
        return Vec::new();
    }
    let step = round_step((hi - lo) / OWN_BANDS);
    let mut at = (lo / step).floor() * step + step;
    let mut out = Vec::new();
    while at < hi - step * 1e-9 && out.len() < MAX_BREAKS {
        out.push(at);
        at += step;
    }
    out
}

/// The bands `breaks` (ascending) make: under the first when `open_below`, between each two, and over the last.
fn empty_bands(breaks: &[f64], open_below: bool) -> Vec<Band> {
    let mut out = Vec::with_capacity(breaks.len() + 1);
    let mut from = if open_below { None } else { Some(0.0) };
    for b in breaks {
        out.push(Band { from, to: Some(*b), area: 0.0 });
        from = Some(*b);
    }
    out.push(Band { from, to: None, area: 0.0 });
    out
}

/// The top's `pieces` measured: slopes sorted by `slopes` (rise over run, ascending) and heights by `elevations` (mm,
/// ascending); a list left out is made to fit ([`own_breaks`]). None when there is no top.
pub fn measure(pieces: &[Piece], slopes: Option<&[f64]>, elevations: Option<&[f64]>) -> Option<Analysis> {
    let (mut area, mut surface, mut height, mut steep) = (0.0, 0.0, 0.0, 0.0);
    let (mut low, mut high, mut max_slope) = (f64::INFINITY, f64::NEG_INFINITY, 0.0f64);
    for piece in pieces {
        let (ring, plane) = piece;
        let a = geom::area(ring).abs();
        if !(a.is_finite() && a > 0.0) {
            continue;
        }
        let s = slope(piece);
        area += a;
        surface += a * (1.0 + s * s).sqrt();
        height += a * plane.at(geom::centroid(ring));
        steep += a * s;
        max_slope = max_slope.max(s);
        for q in ring {
            let z = plane.at(*q);
            low = low.min(z);
            high = high.max(z);
        }
    }
    if !(area > 0.0 && low.is_finite() && high.is_finite()) {
        return None;
    }
    let slope_breaks =
        slopes.map(<[f64]>::to_vec).unwrap_or_else(|| own_breaks(0.0, max_slope * 100.0).iter().map(|p| p / 100.0).collect());
    let elevation_breaks = elevations.map(<[f64]>::to_vec).unwrap_or_else(|| own_breaks(low, high));
    let mut slope_bands = empty_bands(&slope_breaks, false);
    let mut elevation_bands = empty_bands(&elevation_breaks, true);
    for piece in pieces {
        let (ring, plane) = piece;
        let a = geom::area(ring).abs();
        if !(a.is_finite() && a > 0.0) {
            continue;
        }
        // Its one slope's band: the first whose end is over it (a hair's allowance, so 20 % is not 19.999 %).
        let s = slope(piece);
        let i = slope_breaks.iter().position(|b| s < *b - 1e-9).unwrap_or(slope_breaks.len());
        if let Some(b) = slope_bands.get_mut(i) {
            b.area += a;
        }
        // By height, each band takes the part of it between its two heights.
        let mut rest = ring.clone();
        for (i, b) in elevation_breaks.iter().enumerate() {
            let under = geom::clip(&rest, |q| b - plane.at(q));
            if let Some(band) = elevation_bands.get_mut(i) {
                band.area += geom::area(&under).abs();
            }
            rest = geom::clip(&rest, |q| plane.at(q) - b);
            if rest.len() < 3 {
                break;
            }
        }
        if rest.len() >= 3
            && let Some(band) = elevation_bands.last_mut()
        {
            band.area += geom::area(&rest).abs();
        }
    }
    Some(Analysis {
        area,
        surface,
        low,
        high,
        mean: height / area,
        mean_slope: steep / area,
        max_slope,
        slopes: slope_bands,
        elevations: elevation_bands,
    })
}

/// `key`, a list of numbers in ascending order, each within `lo` to `hi`, if given.
fn breaks(c: &str, p: &Value, key: &str, lo: f64, hi: f64, what: &str) -> Result<Option<Vec<f64>>, String> {
    let list = match p.get(key) {
        v if absent(v) => return Ok(None),
        Some(Value::Array(a)) => a,
        _ => return Err(bad(c, format!("`{key}` is a list of numbers, {what}"))),
    };
    if list.len() > MAX_BREAKS {
        return Err(bad(c, format!("`{key}` has {} breaks; it has at most {MAX_BREAKS}", list.len())));
    }
    let mut out = Vec::with_capacity(list.len());
    for v in list {
        let x = v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad(c, format!("`{key}` is a list of numbers, {what}; got {v}")))?;
        if x < lo || x > hi {
            return Err(bad(c, format!("`{key}`: {x} is not {what}")));
        }
        if out.last().is_some_and(|last| x <= *last) {
            return Err(bad(c, format!("`{key}` must be in ascending order, each break once")));
        }
        out.push(x);
    }
    Ok(Some(out))
}

/// The toposolids `ids` name, and with `subdivisions` the sub-divisions of each that is a ground of its own, each once.
fn grounds<'m>(c: &str, m: &'m Model, ids: &[Id], subdivisions: bool) -> Result<Vec<(Id, &'m Toposolid)>, String> {
    let mut out: Vec<(Id, &Toposolid)> = Vec::new();
    for id in ids {
        let Some(Element::Toposolid(t)) = m.elements.get(*id) else {
            return Err(bad(c, format!("{id} is not a toposolid")));
        };
        if !out.iter().any(|(x, _)| x == id) {
            out.push((*id, t));
        }
        if subdivisions && t.host.is_none() {
            for (sub, s) in topo::subdivisions(m, m.guid(*id)) {
                if !out.iter().any(|(x, _)| *x == sub) {
                    out.push((sub, s));
                }
            }
        }
    }
    Ok(out)
}

fn bands_json(bands: &[Band], total: f64, scale: f64) -> Vec<Value> {
    bands
        .iter()
        .map(|b| {
            json!({
                "from": b.from.map(|x| hundredth(x * scale)),
                "to": b.to.map(|x| hundredth(x * scale)),
                "area_m2": m2(b.area),
                "share": if total > 0.0 { hundredth(b.area / total * 100.0) } else { 0.0 },
            })
        })
        .collect()
}

/// The `terrain_analysis` command.
pub fn terrain_analysis(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "terrain_analysis";
    only(c, p, &["id", "ids", "slopes", "elevations", "subdivisions"])?;
    if absent(p.get("id")) && absent(p.get("ids")) {
        return Err(bad(c, "`id`, a toposolid, or `ids`, several, is required"));
    }
    let m = &s.model;
    let ids = ids_param(c, m, p)?;
    let subdivisions = optional_flag(c, p, "subdivisions")?.unwrap_or(true);
    // Slopes are given and told in percent, and held as rise over run.
    let slopes = breaks(c, p, "slopes", 0.0, 1e6, "percent, 0 or more")?.map(|v| v.iter().map(|x| x / 100.0).collect::<Vec<f64>>());
    let elevations = breaks(c, p, "elevations", -MAX_COORD, MAX_COORD, "mm in the project's z")?;
    let grounds = grounds(c, m, &ids, subdivisions)?;
    let pieces: Vec<Piece> = grounds.iter().flat_map(|(_, t)| topo::top(m, t).to_vec()).collect();
    let Some(a) = measure(&pieces, slopes.as_deref(), elevations.as_deref()) else {
        return Err(bad(c, "there is no ground to read: a sub-division whose toposolid is gone, or an outline with no area"));
    };
    Ok(json!({
        "ids": grounds.iter().map(|(id, _)| *id).collect::<Vec<Id>>(),
        "area_m2": m2(a.area),
        "surface_m2": m2(a.surface),
        "elevation": {"min": hundredth(a.low), "max": hundredth(a.high), "mean": hundredth(a.mean)},
        "slope": {
            "mean": hundredth(a.mean_slope * 100.0),
            "max": hundredth(a.max_slope * 100.0),
            "mean_degrees": hundredth(a.mean_slope.atan().to_degrees()),
        },
        "slope_bands": bands_json(&a.slopes, a.area, 100.0),
        "elevation_bands": bands_json(&a.elevations, a.area, 1.0),
    }))
}
