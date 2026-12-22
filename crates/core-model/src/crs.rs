//! A map's coordinate reference system: a projected CRS of EPSG's dataset, which shared coordinates are in, and the way from
//! them to WGS84 (longitude and latitude), for the map and the sun ([coordinates](../../../docs/areas/coordinates.md)).
//!
//! The definitions are EPSG's, as proj strings (`crs-definitions`, CC0, from the EPSG Geodetic Parameter Dataset of IOGP), and
//! the projections pure Rust (`proj4rs`, a transcription of PROJ.4). Datum shifts are the definitions' seven Helmert parameters,
//! good to a metre or so: plenty for a map and the sun, and survey numbers never go through them, only shown ones.

#[cfg(feature = "proj")]
use proj4rs::proj::Proj;

/// EPSG's WGS84, longitude and latitude.
#[cfg(feature = "proj")]
const WGS84: &str = "+proj=longlat +datum=WGS84 +no_defs";

/// A projected CRS, as the project shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub code: u32,
    /// Its name, as EPSG gives it: "SIRGAS 2000 / UTM zone 23S".
    pub name: String,
    /// Its grid's unit: "metre", "foot", "US survey foot" or "<n> m".
    pub unit: String,
    /// Metres per unit of its grid.
    pub to_meter: f64,
}

impl Info {
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"code": self.code, "name": self.name, "unit": self.unit, "to_meter": self.to_meter})
    }

    /// Millimetres per unit of its grid.
    pub fn mm(&self) -> f64 {
        self.to_meter * 1000.0
    }
}

fn def(code: u32) -> Option<crs_definitions::Def> {
    crs_definitions::from_code(u16::try_from(code).ok()?)
}

/// Its name: the first quoted text of its WKT.
#[cfg(feature = "proj")]
fn name_of(d: &crs_definitions::Def) -> String {
    d.wkt.split('"').nth(1).unwrap_or("").to_string()
}

/// The name EPSG gives projected CRS `code`, from its WKT; none for a code that isn't projected.
pub fn projected_name(code: u32) -> Option<String> {
    let d = def(code)?;
    let rest = d.wkt.strip_prefix("PROJCS[\"")?;
    rest.split('"').next().map(str::to_string)
}

#[cfg(feature = "proj")]
fn unit_of(to_meter: f64) -> String {
    if (to_meter - 1.0).abs() < 1e-12 {
        "metre".into()
    } else if (to_meter - 0.3048).abs() < 1e-12 {
        "foot".into()
    } else if (to_meter - 1200.0 / 3937.0).abs() < 1e-12 {
        "US survey foot".into()
    } else {
        format!("{to_meter} m")
    }
}

/// The EPSG code a coordinate reference system's name gives: `EPSG:31983`, `epsg:31983` or `31983`.
pub fn code(name: &str) -> Option<u32> {
    let t = name.trim();
    t.strip_prefix("EPSG:").or_else(|| t.strip_prefix("epsg:")).unwrap_or(t).trim().parse().ok()
}

/// Whether EPSG's dataset as this version has it holds code `code`, projected or not.
pub fn known(code: u32) -> bool {
    def(code).is_some()
}

/// The projected CRS of EPSG code `code`; else why not.
#[cfg(feature = "proj")]
pub fn lookup(code: u32) -> Result<Info, String> {
    let d = def(code).ok_or_else(|| format!("EPSG:{code} isn't a CRS this version knows"))?;
    let p = Proj::from_proj_string(d.proj4).map_err(|e| format!("EPSG:{code} ({}) can't be projected: {e}", name_of(&d)))?;
    if p.is_latlong() || p.is_geocent() {
        return Err(format!(
            "EPSG:{code} ({}) is geographic, not projected: shared coordinates need a map grid of eastings and northings, as a UTM zone's",
            name_of(&d)
        ));
    }
    Ok(Info { code, name: name_of(&d), unit: unit_of(p.to_meter()), to_meter: p.to_meter() })
}

#[cfg(not(feature = "proj"))]
pub fn lookup(code: u32) -> Result<Info, String> {
    match def(code) {
        Some(d) => {
            let _ = d;
            Err(format!("EPSG:{code} needs BIMCraft built with the `proj` feature"))
        }
        None => Err(format!("EPSG:{code} isn't a CRS this version knows")),
    }
}

/// The projected CRSs whose code is `text`, or whose name has every word of it (case and punctuation aside), up to `limit`.
#[cfg(feature = "proj")]
pub fn search(text: &str, limit: usize) -> Vec<Info> {
    let fold = |s: &str| -> String { s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' }).collect() };
    let text = fold(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let code: Option<u32> = match words.as_slice() {
        [w] => w.strip_prefix("epsg").unwrap_or(w).parse().ok(),
        ["epsg", w] => w.parse().ok(),
        _ => None,
    };
    let mut out: Vec<Info> = code.and_then(|c| lookup(c).ok()).into_iter().collect();
    if words.is_empty() {
        return out;
    }
    for c in 0..=u16::MAX {
        if out.len() >= limit {
            break;
        }
        let Some(d) = crs_definitions::from_code(c) else { continue };
        if Some(u32::from(c)) == code || !d.wkt.starts_with("PROJCS") {
            continue;
        }
        let name = aliased(fold(&name_of(&d)));
        let has = |w: &&str| name.split_whitespace().any(|n| n == *w || (w.len() > 2 && n.starts_with(*w)));
        if words.iter().all(has)
            && let Ok(info) = lookup(u32::from(c))
        {
            out.push(info);
        }
    }
    out.truncate(limit);
    out
}

#[cfg(not(feature = "proj"))]
pub fn search(_: &str, _: usize) -> Vec<Info> {
    Vec::new()
}

/// A folded name with the words people search it by too: EPSG writes "TM" and "UTM" where people say transverse Mercator,
/// and a few grids go by their initials ("DLTM", Dubai Local Transverse Mercator).
#[cfg(feature = "proj")]
fn aliased(name: String) -> String {
    let mut extra = String::new();
    for w in name.split_whitespace() {
        match w {
            "tm" => extra.push_str(" transverse mercator"),
            "utm" => extra.push_str(" universal transverse mercator"),
            "mga" => extra.push_str(" map grid of australia transverse mercator"),
            _ => {}
        }
    }
    if name.contains("dubai local tm") {
        extra.push_str(" dltm");
    }
    name + extra.as_str()
}

/// A projected CRS ready to take many points: its definitions read once, where [`to_wgs84`] and [`from_wgs84`] read them for each.
#[cfg(feature = "proj")]
pub struct Projector {
    code: u32,
    /// Millimetres per unit of its grid.
    mm: f64,
    grid: Proj,
    geo: Proj,
}

#[cfg(feature = "proj")]
impl Projector {
    /// The projector of CRS `code`, refused as [`lookup`] refuses it.
    pub fn new(code: u32) -> Result<Projector, String> {
        let info = lookup(code)?;
        let d = def(code).ok_or_else(|| format!("EPSG:{code} isn't a CRS this version knows"))?;
        let grid = Proj::from_proj_string(d.proj4).map_err(|e| format!("EPSG:{code}: {e}"))?;
        let geo = Proj::from_proj_string(WGS84).map_err(|e| format!("WGS84: {e}"))?;
        Ok(Projector { code, mm: info.mm(), grid, geo })
    }

    pub fn code(&self) -> u32 {
        self.code
    }

    /// Grid point `e`, `n` (mm) in WGS84: longitude and latitude, degrees.
    pub fn to_wgs84(&self, e: f64, n: f64) -> Result<(f64, f64), String> {
        let code = self.code;
        if !(e.is_finite() && n.is_finite()) {
            return Err(format!("EPSG:{code}: [{e}, {n}] mm is not a point"));
        }
        let mut p = (e / self.mm, n / self.mm, 0.0);
        proj4rs::transform::transform(&self.grid, &self.geo, &mut p).map_err(|err| format!("EPSG:{code}: {err}"))?;
        let (lon, lat) = (p.0.to_degrees(), p.1.to_degrees());
        if !(lon.is_finite() && lat.is_finite() && lat.abs() <= 90.0) {
            return Err(format!("EPSG:{code}: [{e}, {n}] mm is off its map"));
        }
        Ok((lon, lat))
    }

    /// WGS84 `lon`, `lat` (degrees) on its grid, mm.
    pub fn from_wgs84(&self, lon: f64, lat: f64) -> Result<(f64, f64), String> {
        let code = self.code;
        if !(lat.is_finite() && lat.abs() <= 90.0) {
            return Err(format!("the latitude must be degrees from -90 to 90, not {lat}"));
        }
        if !(lon.is_finite() && lon.abs() <= 180.0) {
            return Err(format!("the longitude must be degrees from -180 to 180, not {lon}"));
        }
        let mut p = (lon.to_radians(), lat.to_radians(), 0.0);
        proj4rs::transform::transform(&self.geo, &self.grid, &mut p).map_err(|err| format!("EPSG:{code}: {err}"))?;
        let (e, n) = (p.0 * self.mm, p.1 * self.mm);
        if !(e.is_finite() && n.is_finite()) {
            return Err(format!("EPSG:{code}: {lon}, {lat} is off its map"));
        }
        Ok((e, n))
    }
}

/// A projected CRS ready to take many points; without the `proj` feature it refuses every point.
#[cfg(not(feature = "proj"))]
#[derive(Clone, Debug)]
pub struct Projector {
    code: u32,
}

#[cfg(not(feature = "proj"))]
impl Projector {
    pub fn new(code: u32) -> Result<Projector, String> {
        Err(format!("EPSG:{code} needs BIMCraft built with the `proj` feature"))
    }

    pub fn code(&self) -> u32 {
        self.code
    }

    pub fn to_wgs84(&self, _e: f64, _n: f64) -> Result<(f64, f64), String> {
        Err("converting to WGS84 needs BIMCraft built with the `proj` feature".into())
    }

    pub fn from_wgs84(&self, _lon: f64, _lat: f64) -> Result<(f64, f64), String> {
        Err("converting from WGS84 needs BIMCraft built with the `proj` feature".into())
    }
}

/// Grid point `e`, `n` (mm) of CRS `code` in WGS84: longitude and latitude, degrees.
#[cfg(feature = "proj")]
pub fn to_wgs84(code: u32, e: f64, n: f64) -> Result<(f64, f64), String> {
    Projector::new(code)?.to_wgs84(e, n)
}

/// WGS84 `lon`, `lat` (degrees) on the grid of CRS `code`, mm.
#[cfg(feature = "proj")]
pub fn from_wgs84(code: u32, lon: f64, lat: f64) -> Result<(f64, f64), String> {
    if !(lat.is_finite() && lat.abs() <= 90.0) {
        return Err(format!("the latitude must be degrees from -90 to 90, not {lat}"));
    }
    if !(lon.is_finite() && lon.abs() <= 180.0) {
        return Err(format!("the longitude must be degrees from -180 to 180, not {lon}"));
    }
    Projector::new(code)?.from_wgs84(lon, lat)
}

#[cfg(not(feature = "proj"))]
pub fn to_wgs84(_code: u32, _e: f64, _n: f64) -> Result<(f64, f64), String> {
    Err("converting to WGS84 needs BIMCraft built with the `proj` feature".into())
}

#[cfg(not(feature = "proj"))]
pub fn from_wgs84(_code: u32, _lon: f64, _lat: f64) -> Result<(f64, f64), String> {
    Err("converting from WGS84 needs BIMCraft built with the `proj` feature".into())
}
