//! A toposurface from heights on a grid of latitude and longitude (Site > Import Toposurface > From Elevation Data): the tiles an
//! app fetches, or a grid given ([the site](../../../../docs/areas/site.md#terrain-from-elevation-data)).
//!
//! The core never touches the network: `fetch_elevation` asks the app's hook ([`crate::geo::GeoSource::heights`]), as `fetch_osm`
//! does, and a build without one refuses it. `toposurface_from_heights` takes the heights themselves, from anywhere.

use serde_json::{Value, json};

use super::scanned::MAX_GROUND_POINTS;
use crate::commands::{absent, bad, credit_data, fetch_bbox, num, only, string};
use crate::engine::Session;
use crate::geo::{self, Bbox, HeightTiles, MAX_HEIGHT_M, Projector};
use crate::geom::P2;
use crate::model::{Element, MAX_COORD};

/// How far apart the heights read are unless told, mm: a kilometre's box makes ground a toposolid can hold.
pub const SPACING: f64 = 20_000.0;
/// The nearest they may be, mm: the finest tiles have one every few metres.
const MIN_SPACING: f64 = 1000.0;

/// Heights on a grid: `rows` from the south, `cols` from the west, in metres above the sea; none where there is no data.
struct Grid {
    west: f64,
    south: f64,
    step: (f64, f64),
    rows: usize,
    cols: usize,
    metres: Vec<Option<f64>>,
}

impl Grid {
    fn at(&self, row: usize, col: usize) -> Option<f64> {
        self.metres.get(row * self.cols + col).copied().flatten()
    }

    fn lonlat(&self, row: usize, col: usize) -> (f64, f64) {
        (self.west + self.step.0 * col as f64, self.south + self.step.1 * row as f64)
    }

    /// The height at a place, between the four round it.
    fn height(&self, lon: f64, lat: f64) -> Option<f64> {
        let (x, y) = ((lon - self.west) / self.step.0, (lat - self.south) / self.step.1);
        let (w, h) = ((self.cols - 1) as f64, (self.rows - 1) as f64);
        if !((0.0..=w).contains(&x) && (0.0..=h).contains(&y)) {
            return None;
        }
        let (i, j) = ((x.floor() as usize).min(self.cols - 2), (y.floor() as usize).min(self.rows - 2));
        let (u, v) = (x - i as f64, y - j as f64);
        let low = self.at(j, i)? * (1.0 - u) + self.at(j, i + 1)? * u;
        let top = self.at(j + 1, i)? * (1.0 - u) + self.at(j + 1, i + 1)? * u;
        Some(low * (1.0 - v) + top * v)
    }
}

/// Which height is the project's zero.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Zero {
    /// The site's own height ([`crate::model::Georeference::height`]).
    Site,
    /// The ground at the project's origin (its lowest point where the origin is off it).
    Ground,
}

fn zero(c: &str, p: &Value, site: f64) -> Result<Zero, String> {
    match string(c, p, "zero")?.as_deref() {
        // A site given a height knows how high it stands; one at 0 most likely was never told.
        None if site == 0.0 => Ok(Zero::Ground),
        None | Some("site") => Ok(Zero::Site),
        Some("ground") => Ok(Zero::Ground),
        Some(other) => Err(bad(c, format!("`zero` is site or ground, not `{other}`"))),
    }
}

/// The grid of `toposurface_from_heights`' params.
fn grid_of(c: &str, p: &Value) -> Result<Grid, String> {
    let g = p.get("grid").filter(|g| g.is_object()).ok_or_else(|| {
        bad(c, "`grid` {origin_lonlat: [lon, lat], step: [degrees east, degrees north], rows, cols, heights: [m, …]} is required")
    })?;
    only(c, g, &["origin_lonlat", "step", "rows", "cols", "heights"])?;
    let pair = |key: &str| -> Result<(f64, f64), String> {
        let v: Option<Vec<f64>> = g.get(key).and_then(Value::as_array).and_then(|a| a.iter().map(Value::as_f64).collect());
        match v.as_deref() {
            Some(&[a, b]) if a.is_finite() && b.is_finite() => Ok((a, b)),
            _ => Err(bad(c, format!("`grid.{key}` is two numbers, in degrees: east, then north"))),
        }
    };
    let (west, south) = pair("origin_lonlat")?;
    let step = pair("step")?;
    let count = |key: &str| {
        g.get(key).and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).filter(|n| (2..=MAX_GROUND_POINTS).contains(n))
    };
    let (Some(rows), Some(cols)) = (count("rows"), count("cols")) else {
        return Err(bad(c, "`grid.rows` and `grid.cols` are 2 at least"));
    };
    let all = rows.saturating_mul(cols);
    if all > MAX_GROUND_POINTS {
        return Err(bad(
            c,
            format!("a grid of {rows} x {cols} has {all} heights, more than the {MAX_GROUND_POINTS} a surface made of one has"),
        ));
    }
    if !(step.0 > 0.0 && step.1 > 0.0) {
        return Err(bad(
            c,
            "`grid.step` is above 0 both ways: rows run north and columns east from `origin_lonlat`, the south-west corner",
        ));
    }
    Bbox::new(south, west, south + step.1 * (rows - 1) as f64, west + step.0 * (cols - 1) as f64)
        .map_err(|_| bad(c, "the grid runs off the Earth: `origin_lonlat` is its south-west corner, longitude first"))?;
    let given = g.get("heights").and_then(Value::as_array).ok_or_else(|| bad(c, "`grid.heights` is a list of heights in metres"))?;
    if given.len() != all {
        return Err(bad(c, format!("`grid.heights` has {} heights for {rows} rows of {cols}", given.len())));
    }
    let metres = given
        .iter()
        .map(|v| match v {
            Value::Null => Ok(None),
            v => v
                .as_f64()
                .filter(|h| h.is_finite() && h.abs() <= MAX_HEIGHT_M)
                .map(Some)
                .ok_or_else(|| bad(c, format!("`grid.heights`: {v} is no height in metres (null where there is none)"))),
        })
        .collect::<Result<_, _>>()?;
    Ok(Grid { west, south, step, rows, cols, metres })
}

/// The toposurface of `grid` at the site's coordinates, put in the project, and the reply.
fn surface(c: &str, s: &mut Session, p: &Value, grid: &Grid, source: &str) -> Result<Value, String> {
    let place = Projector::of(&s.model).map_err(|e| bad(c, e))?;
    let zero = zero(c, p, place.height())?;
    let lowest = grid.metres.iter().flatten().copied().fold(f64::INFINITY, f64::min);
    let datum = match zero {
        Zero::Site => place.height(),
        Zero::Ground => {
            let (lon, lat) = place.origin().map_err(|e| bad(c, e))?;
            grid.height(lon, lat).unwrap_or(lowest) * 1000.0
        }
    };
    if !datum.is_finite() {
        return Err(bad(c, "the grid has no height at all"));
    }
    let mut points = Vec::new();
    let mut names: Vec<Option<u32>> = vec![None; grid.metres.len()];
    // Two triangles a cell, along its flatter diagonal; one where a corner has no height. A height no triangle takes is left out.
    let cells = |row: usize, col: usize| [(row, col), (row, col + 1), (row + 1, col + 1), (row + 1, col)];
    let mut corners: Vec<[usize; 3]> = Vec::new();
    for row in 0..grid.rows - 1 {
        for col in 0..grid.cols - 1 {
            let ring = cells(row, col).map(|(r, k)| (r * grid.cols + k, grid.at(r, k)));
            let have: Vec<usize> = ring.iter().filter(|(_, h)| h.is_some()).map(|(i, _)| *i).collect();
            match (have.as_slice(), ring.map(|(_, h)| h)) {
                (&[a, b, c, d], [Some(ha), Some(hb), Some(hc), Some(hd)]) => {
                    if (ha - hc).abs() <= (hb - hd).abs() {
                        corners.extend([[a, b, c], [a, c, d]]);
                    } else {
                        corners.extend([[a, b, d], [b, c, d]]);
                    }
                }
                (&[a, b, c], _) => corners.push([a, b, c]),
                _ => {}
            }
        }
    }
    let mut triangles = Vec::with_capacity(corners.len());
    for t in corners {
        let mut named = [0u32; 3];
        for (n, i) in named.iter_mut().zip(t) {
            let slot = names.get_mut(i).ok_or("a corner is off the grid")?;
            *n = match *slot {
                Some(k) => k,
                None => {
                    let (row, col) = (i / grid.cols, i % grid.cols);
                    let (lon, lat) = grid.lonlat(row, col);
                    let P2(x, y) = place.point(lon, lat).map_err(|e| bad(c, e))?;
                    let z = grid.at(row, col).unwrap_or(0.0) * 1000.0 - datum;
                    if z.abs() > MAX_COORD {
                        return Err(bad(c, format!("a height of {z} mm is too far from the project's zero")));
                    }
                    let k = u32::try_from(points.len()).map_err(|_| "too many points".to_string())?;
                    points.push([x, y, z]);
                    *slot = Some(k);
                    k
                }
            };
        }
        triangles.push(named);
    }
    if triangles.is_empty() {
        return Err(bad(c, "no three heights of the grid stand side by side, so they make no surface"));
    }
    let t = super::toposurface::make(points, Some(triangles), Vec::new(), source).map_err(|e| bad(c, e))?;
    let name = string(c, p, "name")?;
    let id = super::toposurface::insert(s, t, name.as_deref());
    let Some(Element::Toposurface(t)) = s.model.elements.get(id) else { return Err(bad(c, "the toposurface went missing as it was made")) };
    let mut reply = super::toposurface::told(&s.model, id, t);
    reply["zero"] = json!(if zero == Zero::Site { "site" } else { "ground" });
    reply["zero_height_m"] = json!((datum / 1000.0 * 1000.0).round() / 1000.0);
    Ok(reply)
}

/// The `toposurface_from_heights` command.
pub fn toposurface_from_heights(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "toposurface_from_heights";
    only(c, p, &["grid", "zero", "name", "source", "attribution"])?;
    let grid = grid_of(c, p)?;
    let source = string(c, p, "source")?.unwrap_or_else(|| "heights".into());
    let mut reply = surface(c, s, p, &grid, &source)?;
    if let Some(credit) = string(c, p, "attribution")?.filter(|t| !t.trim().is_empty()) {
        credit_data(s.model_mut(), &credit, &credit)?;
        reply["attribution"] = json!(credit);
    }
    Ok(reply)
}

/// How far apart the heights read are, mm, as `p` says.
fn spacing(c: &str, p: &Value) -> Result<f64, String> {
    let given = num(c, p, "spacing")?.unwrap_or(SPACING);
    if (MIN_SPACING..=1_000_000.0).contains(&given) {
        Ok(given)
    } else {
        Err(bad(c, format!("`spacing` is how far apart the heights are, mm: {MIN_SPACING} to 1000000, not {given}")))
    }
}

/// How `bbox` is read every `spacing` mm: rows, columns and the step between them, degrees. Its edges are on the grid.
fn lattice(bbox: &Bbox, spacing: f64) -> Result<(usize, usize, (f64, f64)), String> {
    let lat = bbox.centre().1.to_radians();
    let radius = 6_371_008.8;
    let (wide, high) = ((bbox.east - bbox.west).to_radians() * radius * lat.cos(), (bbox.north - bbox.south).to_radians() * radius);
    let count = |metres: f64| (metres * 1000.0 / spacing).round().clamp(1.0, 1e6) as usize + 1;
    let (rows, cols) = (count(high), count(wide));
    if rows.saturating_mul(cols) > MAX_GROUND_POINTS {
        return Err(format!(
            "a height every {spacing} mm makes {} of them, more than the {MAX_GROUND_POINTS} a surface made of them has: use a larger \
             `spacing` or a smaller box",
            rows.saturating_mul(cols)
        ));
    }
    Ok((rows, cols, ((bbox.east - bbox.west) / (cols - 1) as f64, (bbox.north - bbox.south) / (rows - 1) as f64)))
}

/// What `fetch_elevation` will ask for: the zoom and the tiles that cover `bbox` with a height every `spacing` mm, or why it can't.
/// An app that fetches ahead ([`crate::geo::Prefetched`]) asks for the same.
pub fn tiles_wanted(bbox: &Bbox, spacing: f64) -> Result<(u8, Vec<(u32, u32)>), String> {
    lattice(bbox, spacing)?;
    let zoom = geo::zoom_for(bbox, spacing / 1000.0);
    Ok((zoom, geo::height_tiles_for(bbox, zoom)?))
}

/// The `fetch_elevation` command.
pub fn fetch_elevation(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "fetch_elevation";
    only(c, p, &["bbox", "radius", "spacing", "zero", "name"])?;
    // Asking is not enough for these: neither may make this machine reach the network.
    if s.no_files || s.read_only.is_some() {
        return Err(bad(c, "a Co-Work guest and a session that may only read never fetch: the project's owner brings the terrain in"));
    }
    let Some(source) = s.geo.clone() else {
        return Err(bad(
            c,
            "this BIMCraft has no network access built in: give heights from elsewhere to `toposurface_from_heights`, or import LandXML",
        ));
    };
    let bbox = fetch_bbox(c, p, &s.model)?;
    let spacing = spacing(c, p)?;
    zero(c, p, 0.0)?;
    let (rows, cols, step) = lattice(&bbox, spacing).map_err(|e| bad(c, e))?;
    let (zoom, wanted) = tiles_wanted(&bbox, spacing).map_err(|e| bad(c, e))?;
    let progress = s.progress.clone();
    if let Some(p) = &progress {
        p.stage(bimcraft_i18n::ui_msg!("Fetching the heights"), wanted.len() as u64);
    }
    let mut tiles = HeightTiles::new();
    let mut cached = true;
    for (x, y) in wanted {
        let t = source.heights(zoom, x, y).map_err(|e| bad(c, e))?;
        t.check().map_err(|e| bad(c, e))?;
        cached &= t.cached;
        tiles.insert((x, y), t);
        if let Some(p) = &progress {
            p.step(1);
            p.check()?;
        }
    }
    let mut grid = Grid { west: bbox.west, south: bbox.south, step, rows, cols, metres: Vec::with_capacity(rows * cols) };
    for row in 0..rows {
        for col in 0..cols {
            let (lon, lat) = grid.lonlat(row, col);
            grid.metres.push(geo::height_at(&tiles, zoom, lon, lat));
        }
    }
    let mut p = p.clone();
    if absent(p.get("name")) {
        p["name"] = json!(s.model.language.word(bimcraft_i18n::msg!("Terrain")));
    }
    let mut reply = surface(c, s, &p, &grid, "tiles")?;
    credit_data(s.model_mut(), CREDIT, "Terrain Tiles")?;
    reply["fetched"] = json!({"bbox": bbox.as_array(), "area_km2": bbox.area_km2(), "zoom": zoom, "tiles": tiles.len(), "cached": cached});
    reply["attribution"] = json!(source.attribution("elevation"));
    Ok(reply)
}

/// What the project keeps of the heights' credit: the sources differ by country, and their page names each.
const CREDIT: &str =
    "Terrain Tiles (Tilezen, on AWS); sources and their credits: https://github.com/tilezen/joerd/blob/master/docs/attribution.md";
