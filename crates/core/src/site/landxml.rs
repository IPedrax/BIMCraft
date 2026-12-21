//! LandXML 1.2, the civil exchange format (the public schema of landxml.org): its surfaces read as toposurfaces
//! (`landxml_import`) and the project's terrain written as one (`landxml_export`)
//! ([LandXML](../../../../docs/areas/landxml.md)). A file is hostile: its size, its surfaces and its points are capped,
//! every number is checked, and a document type is refused, so no entity is ever expanded.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use serde_json::{Value, json};

use crate::commands::{absent, bad, flag, hundredth, level_param, num, only, point_opt, string};
use crate::engine::Session;
use crate::geom::{self, P2};
use crate::model::{Element, Id, MAX_TEXT, Model};
use crate::site::import::{Placing, place};
use crate::site::toposurface::{self, MAX_TIN_POINTS, Toposurface};

/// The largest LandXML file read where nothing measures memory; with a meter, what the machine has free is the limit.
pub const MAX_LANDXML: u64 = 256 << 20;
/// About how many times its size a LandXML file takes in memory while it is read: its text, its tree and its points.
pub const LANDXML: u64 = 12;
/// The most surfaces one import brings in.
pub const MAX_SURFACES: usize = 64;

/// A length's unit as a file names it: a value in it times `mul` over `div` is millimetres, exactly where the unit is
/// defined so (the US survey foot is 1200/3937 m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    pub mul: f64,
    pub div: f64,
}

impl Unit {
    pub const METRE: Unit = Unit { mul: 1000.0, div: 1.0 };

    /// The unit a `linearUnit` names, in either spelling and any case.
    pub fn named(name: &str) -> Option<Unit> {
        let exact = |mul| Some(Unit { mul, div: 1.0 });
        match name.trim().to_ascii_lowercase().as_str() {
            "millimeter" | "millimetre" => exact(1.0),
            "centimeter" | "centimetre" => exact(10.0),
            "meter" | "metre" => exact(1000.0),
            "kilometer" | "kilometre" => exact(1_000_000.0),
            "inch" => exact(25.4),
            "foot" | "feet" | "internationalfoot" => exact(304.8),
            "ussurveyfoot" => Some(Unit { mul: 1_200_000.0, div: 3937.0 }),
            "mile" => exact(1_609_344.0),
            _ => None,
        }
    }

    /// `v` of it in mm, to the millionth of one: 8.000062 m is 8000.062 mm, not that and a float's last digit.
    pub fn mm(self, v: f64) -> f64 {
        let mm = v * self.mul / self.div;
        let fine = (mm * 1e6).round() / 1e6;
        if fine.is_finite() { fine } else { mm }
    }
}

/// A file's coordinate system, as it names it: kept for the reply, never reprojected.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Crs {
    pub name: Option<String>,
    pub epsg: Option<String>,
    pub wkt: Option<String>,
}

/// One `<Surface>` read: its points east, north and up in mm of the file's own coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surface {
    pub name: String,
    pub points: Vec<[f64; 3]>,
    /// Its faces as places in `points`; none where the file defines none, and the surface is made from its source data.
    pub faces: Option<Vec<[u32; 3]>>,
    /// Faces left out: marked invisible (`i="1"`), and with no area in plan.
    pub invisible: usize,
    pub flat: usize,
    pub breaklines: Vec<Vec<[f64; 3]>>,
    pub contours: Vec<(f64, Vec<P2>)>,
    /// Its source data's loose points.
    pub loose: Vec<[f64; 3]>,
}

/// A LandXML file read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    /// The linear unit it names; none, metres assumed.
    pub unit: Option<String>,
    pub crs: Option<Crs>,
    /// Every surface's name, in the file's order: those read and those not asked for.
    pub names: Vec<String>,
    pub surfaces: Vec<Surface>,
    pub cg_points: Vec<[f64; 3]>,
    /// What it holds that is not read, by element name, counted.
    pub left_out: BTreeMap<String, usize>,
}

fn short(text: &str) -> String {
    text.chars().take(60).collect()
}

/// The numbers of `text`, separated by white space: each finite.
fn numbers(text: &str, what: &str) -> Result<Vec<f64>, String> {
    text.split_ascii_whitespace()
        .map(|w| w.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{what}: `{}` is no number", short(w))))
        .collect()
}

/// `text`'s numbers as northing, easting, elevation triplets, turned east, north, up in mm.
fn triplets(text: &str, unit: Unit, up: Unit, what: &str) -> Result<Vec<[f64; 3]>, String> {
    let n = numbers(text, what)?;
    if !n.len().is_multiple_of(3) {
        return Err(format!("{what}: {} numbers, not northing, easting and elevation in threes", n.len()));
    }
    Ok(n.as_chunks::<3>().0.iter().map(|c| [unit.mm(c[1]), unit.mm(c[0]), up.mm(c[2])]).collect())
}

fn children<'a, 'i>(node: roxmltree::Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    node.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

/// A LandXML file's text read: its units, its coordinate system, and its surfaces (those named in `wanted`, or all).
pub fn parse(text: &str, wanted: Option<&[String]>) -> Result<Parsed, String> {
    // A document type is refused by the reader as it stands (`allow_dtd` is off): no entity is declared, so none expands.
    let doc = roxmltree::Document::parse(text).map_err(|e| format!("it is not XML a LandXML reader takes: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "LandXML" {
        return Err(format!("it is not a LandXML file: its root is <{}>", short(root.tag_name().name())));
    }
    let mut out = Parsed::default();
    let (mut unit, mut up) = (Unit::METRE, Unit::METRE);
    if let Some(units) = children(root, "Units").next().and_then(|u| u.children().find(|c| c.is_element())) {
        if let Some(name) = units.attribute("linearUnit") {
            unit = Unit::named(name).ok_or_else(|| {
                format!("its `linearUnit` is `{}`: millimeter, centimeter, meter, kilometer, inch, foot, USSurveyFoot or mile", short(name))
            })?;
            up = unit;
            out.unit = Some(short(name));
        }
        if let Some(name) = units.attribute("elevationUnit") {
            up = Unit::named(name).ok_or_else(|| format!("its `elevationUnit` is `{}`, which is no unit of length read", short(name)))?;
        }
    }
    if let Some(cs) = children(root, "CoordinateSystem").next() {
        let of =
            |key: &str| cs.attribute(key).map(str::trim).filter(|v| !v.is_empty()).map(|v| v.chars().take(MAX_TEXT).collect::<String>());
        out.crs = Some(Crs { name: of("name").or_else(|| of("desc")), epsg: of("epsgCode"), wkt: of("ogcWktCode") });
    }
    for node in root.children().filter(|c| c.is_element()) {
        match node.tag_name().name() {
            "Units" | "CoordinateSystem" | "Project" | "Application" | "FeatureDictionary" => {}
            "Surfaces" => {
                for (k, s) in children(node, "Surface").enumerate() {
                    let name: String =
                        s.attribute("name").map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| format!("Surface {}", k + 1), short);
                    out.names.push(name.clone());
                    if wanted.is_some_and(|w| !w.contains(&name)) {
                        continue;
                    }
                    if out.surfaces.len() >= MAX_SURFACES {
                        return Err(format!("it has more than {MAX_SURFACES} surfaces: name the ones to bring in (`surfaces`)"));
                    }
                    out.surfaces.push(surface(s, name, unit, up, &mut out.left_out)?);
                }
            }
            "CgPoints" => cg_points(node, unit, up, &mut out.cg_points)?,
            other => {
                // What it holds of it: its children, each by its own name (an Alignments' Alignment, a Parcels' Parcel).
                let mut any = false;
                for child in node.children().filter(|c| c.is_element()) {
                    *out.left_out.entry(short(child.tag_name().name())).or_default() += 1;
                    any = true;
                }
                if !any {
                    *out.left_out.entry(short(other)).or_default() += 1;
                }
            }
        }
    }
    Ok(out)
}

/// A `<CgPoints>`' points, and those of the groups in it.
fn cg_points(node: roxmltree::Node, unit: Unit, up: Unit, out: &mut Vec<[f64; 3]>) -> Result<(), String> {
    for child in node.children().filter(|c| c.is_element()) {
        match child.tag_name().name() {
            "CgPoints" => cg_points(child, unit, up, out)?,
            "CgPoint" => {
                let n = numbers(child.text().unwrap_or_default(), "a CgPoint")?;
                // Northing and easting alone is a point with no height: it shapes no surface.
                if let [north, east, z, ..] = n.as_slice() {
                    if out.len() >= MAX_TIN_POINTS {
                        return Err(format!("it has more than {MAX_TIN_POINTS} CgPoints"));
                    }
                    out.push([unit.mm(*east), unit.mm(*north), up.mm(*z)]);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// One `<Surface>` read.
fn surface(node: roxmltree::Node, name: String, unit: Unit, up: Unit, left_out: &mut BTreeMap<String, usize>) -> Result<Surface, String> {
    let who = format!("surface `{name}`");
    let mut s = Surface { name, ..Default::default() };
    let too_many = || format!("{who} has more than the {MAX_TIN_POINTS} points a toposurface holds");
    for part in node.children().filter(|c| c.is_element()) {
        match part.tag_name().name() {
            "Definition" => {
                // Each point's place by its id, as the faces name it.
                let mut place: HashMap<&str, u32> = HashMap::new();
                for p in children(part, "Pnts").flat_map(|pnts| children(pnts, "P")) {
                    let id = p.attribute("id").map(str::trim).unwrap_or_default();
                    let at = triplets(p.text().unwrap_or_default(), unit, up, &format!("{who}, point `{}`", short(id)))?;
                    let [q] = at.as_slice() else {
                        return Err(format!("{who}: point `{}` is northing, easting and elevation, three numbers", short(id)));
                    };
                    if s.points.len() >= MAX_TIN_POINTS {
                        return Err(too_many());
                    }
                    place.insert(id, s.points.len() as u32);
                    s.points.push(*q);
                }
                let mut faces: Vec<[u32; 3]> = Vec::new();
                for (here, f) in children(part, "Faces").flat_map(|faces| children(faces, "F")).enumerate() {
                    if f.attribute("i").map(str::trim) == Some("1") {
                        s.invisible += 1;
                        continue;
                    }
                    let mut corners = [0u32; 3];
                    let mut words = f.text().unwrap_or_default().split_ascii_whitespace();
                    for corner in &mut corners {
                        let id = words.next().ok_or_else(|| format!("{who}: face {here} names fewer than three points"))?;
                        *corner =
                            *place.get(id).ok_or_else(|| format!("{who}: face {here} names point `{}`, which it has not", short(id)))?;
                    }
                    if words.next().is_some() {
                        return Err(format!("{who}: face {here} names more than three points"));
                    }
                    let ring = corners.map(|k| s.points.get(k as usize).map_or(P2(0.0, 0.0), |q| P2(q[0], q[1])));
                    if geom::area(&ring).abs() < 1e-3 {
                        s.flat += 1;
                        continue;
                    }
                    if faces.len() >= 2 * MAX_TIN_POINTS {
                        return Err(too_many());
                    }
                    faces.push(corners);
                }
                if !faces.is_empty() {
                    s.faces = Some(faces);
                }
            }
            "SourceData" => {
                for data in part.children().filter(|c| c.is_element()) {
                    match data.tag_name().name() {
                        "Breaklines" => {
                            for list in children(data, "Breakline").flat_map(|b| children(b, "PntList3D")) {
                                let line = triplets(list.text().unwrap_or_default(), unit, up, &format!("{who}, a breakline"))?;
                                if line.len() >= 2 && s.breaklines.len() < toposurface::MAX_BREAKLINES {
                                    s.breaklines.push(line);
                                }
                            }
                        }
                        "Contours" => {
                            for c in children(data, "Contour") {
                                let elev = c.attribute("elev").and_then(|e| e.trim().parse::<f64>().ok()).filter(|e| e.is_finite());
                                let Some(elev) = elev else { return Err(format!("{who}: a contour has no `elev`")) };
                                for list in children(c, "PntList2D") {
                                    let n = numbers(list.text().unwrap_or_default(), &format!("{who}, a contour"))?;
                                    if !n.len().is_multiple_of(2) {
                                        return Err(format!("{who}: a contour's points are northing and easting in pairs"));
                                    }
                                    let line: Vec<P2> = n.as_chunks::<2>().0.iter().map(|c| P2(unit.mm(c[1]), unit.mm(c[0]))).collect();
                                    if line.len() >= 2 {
                                        s.contours.push((up.mm(elev), line));
                                    }
                                }
                            }
                        }
                        "DataPoints" => {
                            for list in children(data, "PntList3D") {
                                s.loose.extend(triplets(list.text().unwrap_or_default(), unit, up, &format!("{who}, its data points"))?);
                                if s.loose.len() > MAX_TIN_POINTS {
                                    return Err(too_many());
                                }
                            }
                        }
                        other => *left_out.entry(short(other)).or_default() += 1,
                    }
                }
            }
            other => *left_out.entry(short(other)).or_default() += 1,
        }
    }
    if s.contours.iter().map(|(_, l)| l.len()).sum::<usize>() + s.breaklines.iter().map(Vec::len).sum::<usize>() > 4 * MAX_TIN_POINTS {
        return Err(too_many());
    }
    Ok(s)
}

/// A file's text, read no further than it may be: by what the machine has free, or [`MAX_LANDXML`] where nothing
/// measures it.
fn read(c: &str, path: &str) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| bad(c, format!("{path}: {e}")))?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let cap = match crate::memory::Budget::start(size, LANDXML) {
        Ok(Some(budget)) => budget.left().map_or(MAX_LANDXML, |left| (left / LANDXML).max(1)),
        Ok(None) => MAX_LANDXML,
        Err(e) => return Err(bad(c, format!("{path}: {e}"))),
    };
    // Read to the cap whatever the file says its size is: a device or a pipe says 0 and may never end.
    let mut text = String::new();
    file.take(cap + 1).read_to_string(&mut text).map_err(|e| bad(c, format!("{path}: {e}")))?;
    if text.len() as u64 > cap {
        return Err(bad(c, format!("{path} is more than the {} a LandXML file may be here", crate::memory::bytes(cap))));
    }
    Ok(text)
}

/// A surface read, as the toposurface it makes: its faces kept as they are, or with none, its contours, breaklines and
/// loose points triangulated.
fn made(s: &Surface) -> Result<(Toposurface, &'static str), String> {
    let source = format!("landxml:{}", s.name);
    if let Some(faces) = &s.faces {
        // A breakline's vertices are named by the points that stand on them; one off every point is left out.
        let key = |q: &[f64; 3]| ((q[0] * 100.0).round() as i64, (q[1] * 100.0).round() as i64);
        let place: HashMap<(i64, i64), u32> = s.points.iter().enumerate().map(|(i, q)| (key(q), i as u32)).collect();
        let lines: Vec<Vec<u32>> = s
            .breaklines
            .iter()
            .map(|l| l.iter().filter_map(|q| place.get(&key(q)).copied()).collect::<Vec<u32>>())
            .filter(|l| l.len() >= 2)
            .collect();
        return toposurface::make(s.points.clone(), Some(faces.clone()), lines, &source).map(|t| (t, "tin"));
    }
    // No faces: what it was made from is triangulated. Contours and breaklines run along triangles' edges.
    use crate::site::surface::{Line, Options, build};
    let mut lines: Vec<Line> = s.contours.iter().map(|(z, l)| Line { points: l.clone(), z: vec![*z; l.len()], closed: false }).collect();
    lines.extend(s.breaklines.iter().map(|l| Line {
        points: l.iter().map(|q| P2(q[0], q[1])).collect(),
        z: l.iter().map(|q| q[2]).collect(),
        closed: false,
    }));
    let points: Vec<[f64; 3]> = s.points.iter().chain(&s.loose).copied().collect();
    if points.is_empty() && lines.is_empty() {
        return Err("it has no faces, contours, breaklines or points to make a surface from".into());
    }
    let from = if s.contours.is_empty() { "points" } else { "contours" };
    let built = build(&points, &lines, &Options { simplify: 0.0, ignore_loops_under: 0.0, boundary: None })?;
    let corners: Vec<[f64; 3]> = built.points.iter().zip(&built.z).map(|(q, z)| [q.0, q.1, *z]).collect();
    let faces = built.triangles.iter().map(|t| t.map(|k| k as u32)).collect();
    toposurface::make(corners, Some(faces), Vec::new(), &source).map(|t| (t, from))
}

/// The LandXML a command is given: `file`, a path, or `text`.
fn given(c: &str, p: &Value) -> Result<String, String> {
    match (absent(p.get("file")), absent(p.get("text"))) {
        (false, true) => read(c, &string(c, p, "file")?.ok_or_else(|| bad(c, "`file` must be a path"))?),
        (true, false) => match p.get("text") {
            Some(Value::String(t)) if t.len() as u64 <= MAX_LANDXML => Ok(t.clone()),
            Some(Value::String(_)) => Err(bad(c, format!("`text` is more than the {MAX_LANDXML} bytes a LandXML file may be"))),
            _ => Err(bad(c, "`text` must be the LandXML file's text")),
        },
        (true, true) => Err(bad(c, "give `file`, a LandXML file's path, or `text`, its text")),
        (false, false) => Err(bad(c, "give `file` or `text`, not both")),
    }
}

/// The `landxml_info` command: what a LandXML file holds, the project left as it is.
pub fn landxml_info(_: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "landxml_info";
    only(c, p, &["file", "text"])?;
    let parsed = parse(&given(c, p)?, None).map_err(|e| bad(c, e))?;
    let surfaces: Vec<Value> = parsed
        .surfaces
        .iter()
        .map(|x| {
            let from = if x.faces.is_some() {
                "tin"
            } else if !x.contours.is_empty() {
                "contours"
            } else {
                "points"
            };
            let points = if x.faces.is_some() {
                x.points.len()
            } else {
                x.points.len() + x.loose.len() + x.contours.iter().map(|(_, l)| l.len()).sum::<usize>()
            };
            let (lo, hi) = x
                .points
                .iter()
                .chain(&x.loose)
                .map(|q| q[2])
                .chain(x.contours.iter().map(|(z, _)| *z))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| (lo.min(z), hi.max(z)));
            let top = if lo.is_finite() { json!([hundredth(lo), hundredth(hi)]) } else { Value::Null };
            json!({
                "name": x.name,
                "made_from": from,
                "points": points,
                "faces": x.faces.as_ref().map_or(0, Vec::len),
                "breaklines": x.breaklines.len(),
                "contours": x.contours.len(),
                "top": top,
            })
        })
        .collect();
    Ok(json!({
        "surfaces": surfaces,
        "units": parsed.unit.clone().unwrap_or_else(|| "meter".into()),
        "units_named": parsed.unit.is_some(),
        "crs": parsed.crs.as_ref().map(|x| json!({"name": x.name, "epsg": x.epsg, "wkt": x.wkt})),
        "cg_points": parsed.cg_points.len(),
        "left_out": parsed.left_out,
    }))
}

/// The `landxml_import` command.
pub fn landxml_import(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "landxml_import";
    only(c, p, &["file", "text", "surfaces", "position", "at", "acquire", "level", "as", "type", "simplify"])?;
    let text = given(c, p)?;
    let wanted: Option<Vec<String>> = match p.get("surfaces") {
        v if absent(v) => None,
        Some(Value::Array(a)) if a.len() <= MAX_SURFACES && a.iter().all(Value::is_string) => {
            Some(a.iter().filter_map(|v| v.as_str().map(str::trim).map(short)).collect())
        }
        _ => return Err(bad(c, format!("`surfaces` is a list of up to {MAX_SURFACES} surfaces' names"))),
    };
    let as_solid = match string(c, p, "as")?.as_deref() {
        None | Some("toposurface") => false,
        Some("toposolid") => true,
        Some(o) => return Err(bad(c, format!("`as` is toposurface (kept as it came) or toposolid (ground to edit), not {o}"))),
    };
    if !as_solid && (!absent(p.get("type")) || !absent(p.get("simplify"))) {
        return Err(bad(c, "`type` and `simplify` are a toposolid's: give them with `as`: toposolid"));
    }
    let mut parsed = parse(&text, wanted.as_deref()).map_err(|e| bad(c, e))?;
    drop(text);
    if let Some(missing) = wanted.iter().flatten().find(|w| !parsed.names.contains(w)) {
        return Err(bad(c, format!("it has no surface `{missing}` (it has: {})", parsed.names.join(", "))));
    }
    // A file of points alone: its CgPoints are one surface.
    let mut notes: Vec<String> = Vec::new();
    if parsed.names.is_empty() && parsed.cg_points.len() >= 3 {
        parsed.surfaces.push(Surface { name: "CgPoints".into(), loose: std::mem::take(&mut parsed.cg_points), ..Default::default() });
        notes.push("it has no surface: its CgPoints were triangulated as one".into());
    }
    if parsed.surfaces.is_empty() {
        return Err(bad(c, "it has no surface to bring in (no <Surface>, and fewer than three CgPoints with a height)"));
    }
    if parsed.unit.is_none() {
        notes.push("it names no linear unit: metres assumed".into());
    }
    // Every surface is placed as one: all their points together, then each takes its own back.
    let level = level_param(c, &s.model, p, "level")?;
    let how = Placing {
        position: string(c, p, "position")?,
        at: point_opt(c, p, "at")?,
        acquire: flag(c, p, "acquire")?,
        base: s.model.elevation(level),
        site: s.model.site().clone(),
        survey: s.model.coordinates.survey,
    };
    let mut all: Vec<[f64; 3]> = Vec::new();
    for x in &parsed.surfaces {
        all.extend(&x.points);
        all.extend(&x.loose);
        all.extend(x.breaklines.iter().flatten());
        all.extend(x.contours.iter().flat_map(|(z, l)| l.iter().map(|q| [q.0, q.1, *z])));
    }
    let (all, placed) = place(all, how).map_err(|e| bad(c, e))?;
    let mut next = all.into_iter();
    let mut take = |n: usize| -> Vec<[f64; 3]> { next.by_ref().take(n).collect() };
    for x in &mut parsed.surfaces {
        x.points = take(x.points.len());
        x.loose = take(x.loose.len());
        for line in &mut x.breaklines {
            *line = take(line.len());
        }
        for (z, line) in &mut x.contours {
            let moved = take(line.len());
            *z = moved.first().map_or(*z, |q| q[2]);
            *line = moved.iter().map(|q| P2(q[0], q[1])).collect();
        }
    }
    if let Some(site) = placed.site.clone() {
        s.model_mut().set_site(site);
    }
    let mut told: Vec<Value> = Vec::new();
    for x in &parsed.surfaces {
        let (t, from) = made(x).map_err(|e| bad(c, format!("surface `{}`: {e}", x.name)))?;
        let (points, faces, breaklines) = (t.points.len(), t.triangles.len(), t.breaklines.len());
        let (lo, hi) = t.range();
        let area = (t.area() / 1e4).round() / 1e2;
        let id = toposurface::insert(s, t, Some(&x.name));
        // A surface the model would refuse is refused here, by its name in the file.
        if let Some(Element::Toposurface(t)) = s.model.elements.get(id) {
            toposurface::check(&s.model, &format!("surface `{}`", x.name), t).map_err(|e| bad(c, e))?;
        }
        let mut row = json!({
            "id": id,
            "name": s.model.toposurfaces().find(|(i, _)| *i == id).map(|(_, t)| t.name.clone()),
            "surface": x.name,
            "category": "toposurface",
            "made_from": from,
            "points": points,
            "faces": faces,
            "breaklines": breaklines,
            "invisible": x.invisible,
            "flat": x.flat,
            "area_m2": area,
            "top": [hundredth(lo), hundredth(hi)],
        });
        if as_solid {
            let mut q = json!({"id": id, "level": level, "name": x.name});
            for key in ["type", "simplify"] {
                if let Some(v) = p.get(key).filter(|v| !v.is_null()) {
                    q[key] = v.clone();
                }
            }
            let solid = toposurface::toposolid_from_toposurface(s, &q).map_err(|e| e.replacen("toposolid_from_toposurface", c, 1))?;
            s.model_mut().elements.remove(id as Id);
            row["id"] = solid["id"].clone();
            row["name"] = solid["name"].clone();
            row["category"] = json!("toposolid");
            row["kept"] = solid["points"].clone();
            row["notes"] = solid["notes"].clone();
        }
        told.push(row);
    }
    let crs = parsed.crs.as_ref().map(|x| json!({"name": x.name, "epsg": x.epsg, "wkt": x.wkt}));
    let mut reply = json!({
        "surfaces": told,
        "names": parsed.names,
        "units": parsed.unit.clone().unwrap_or_else(|| "meter".into()),
        "crs": crs,
        "cg_points": parsed.cg_points.len(),
        "left_out": parsed.left_out,
        "notes": notes,
    });
    if let Some(d) = placed.moved {
        reply["moved"] = json!(d.map(hundredth));
    }
    if let Some(l) = placed.acquired {
        reply["acquired"] = json!(l);
    }
    let _ = num(c, p, "simplify")?;
    Ok(reply)
}

/// Text safe between tags and in an attribute.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Millimetres as metres, to the micron, with no zeros it does not need.
fn metres(mm: f64) -> String {
    let text = format!("{:.6}", mm / 1000.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" || text == "-" { "0".into() } else { text.to_string() }
}

/// A surface to write: its name, its corners in the project's coordinates, its triangles counter-clockwise from above,
/// and its breaklines.
pub struct Out {
    pub name: String,
    pub points: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub breaklines: Vec<Vec<u32>>,
}

/// The pieces of a top (convex rings under planes) as one surface: each corner once, each piece its triangles.
fn of_pieces(name: &str, pieces: &[crate::site::topo::Piece]) -> Out {
    let mut out = Out { name: name.to_string(), points: Vec::new(), triangles: Vec::new(), breaklines: Vec::new() };
    let mut place: HashMap<[i64; 3], u32> = HashMap::new();
    for (ring, plane) in pieces {
        let mut ring = ring.clone();
        if geom::area(&ring) < 0.0 {
            ring.reverse();
        }
        let corners: Vec<u32> = ring
            .iter()
            .map(|q| {
                let at = [q.0, q.1, plane.at(*q)];
                let next = out.points.len() as u32;
                *place.entry(at.map(|v| (v * 1000.0).round() as i64)).or_insert_with(|| {
                    out.points.push(at);
                    next
                })
            })
            .collect();
        // A convex ring, fanned from its first corner.
        for k in 1..corners.len().saturating_sub(1) {
            if let (Some(a), Some(b), Some(c)) = (corners.first(), corners.get(k), corners.get(k + 1))
                && a != b
                && b != c
                && a != c
            {
                out.triangles.push([*a, *b, *c]);
            }
        }
    }
    out
}

/// What `landxml_export` writes of element `id`: a toposurface as it is, a toposolid's ground (its top, and its
/// sub-divisions' where they lie on it), a floor's top. None for anything else, and for a sub-division, which is part
/// of its toposolid's ground.
pub fn surface_of(m: &Model, id: Id) -> Option<Out> {
    match m.elements.get(id)? {
        Element::Toposurface(t) => {
            // Each triangle counter-clockwise from above, as the format's faces are.
            let triangles = t
                .triangles
                .iter()
                .map(|tri| {
                    let at = |k: u32| t.points.get(k as usize).map_or(P2(0.0, 0.0), |q| P2(q[0], q[1]));
                    if geom::area(&tri.map(at)) < 0.0 { [tri[0], tri[2], tri[1]] } else { *tri }
                })
                .collect();
            Some(Out { name: t.name.clone(), points: t.points.clone(), triangles, breaklines: t.breaklines.clone() })
        }
        Element::Toposolid(t) if t.host.is_none() => Some(of_pieces(&t.name, &crate::site::cutfill::ground(m, t))),
        Element::Floor(f) => {
            // A floor's faces may be any shape: each is triangulated.
            let mut pieces = Vec::new();
            for (ring, plane) in m.floor_faces(f) {
                match crate::triangulation::constrained(&ring, &[], &[], &[]) {
                    Ok(t) => pieces.extend(
                        t.triangles.iter().map(|k| (k.iter().filter_map(|i| t.points.get(*i).copied()).collect::<Vec<P2>>(), plane)),
                    ),
                    Err(_) => pieces.push((ring, plane)),
                }
            }
            Some(of_pieces(&format!("Floor {id}"), &pieces))
        }
        _ => None,
    }
}

/// `surfaces` as a LandXML 1.2 file, in metres: each point `to` gives its coordinates (the project's, or the site's).
pub fn write(m: &Model, surfaces: &[Out], to: &dyn Fn([f64; 3]) -> [f64; 3], shared: bool, now: u64) -> String {
    let stamp = crate::ifc::utc(now);
    let (date, time) = stamp.split_once('T').unwrap_or((&stamp, "00:00:00"));
    let mut x = String::new();
    x.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str(&format!(
        "<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:schemaLocation=\"http://www.landxml.org/schema/LandXML-1.2 http://www.landxml.org/schema/LandXML-1.2/LandXML-1.2.xsd\" \
         date=\"{date}\" time=\"{time}\" version=\"1.2\" language=\"English\" readOnly=\"false\">\n"
    ));
    x.push_str(
        "  <Units>\n    <Metric areaUnit=\"squareMeter\" linearUnit=\"meter\" volumeUnit=\"cubicMeter\" temperatureUnit=\"celsius\" \
         pressureUnit=\"milliBars\" angularUnit=\"decimal degrees\" directionUnit=\"decimal degrees\"/>\n  </Units>\n",
    );
    let site = m.site();
    if shared && !site.crs.trim().is_empty() {
        let crs = site.crs.trim();
        match crs.strip_prefix("EPSG:").filter(|code| !code.is_empty() && code.chars().all(|ch| ch.is_ascii_digit())) {
            Some(code) => x.push_str(&format!("  <CoordinateSystem name=\"{}\" epsgCode=\"{code}\"/>\n", escaped(crs))),
            None => x.push_str(&format!("  <CoordinateSystem name=\"{}\"/>\n", escaped(crs))),
        }
    }
    let project = Some(m.name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Project".into());
    x.push_str(&format!("  <Project name=\"{}\"/>\n", escaped(&project)));
    x.push_str(&format!("  <Application name=\"BIMCraft\" manufacturer=\"BIMCraft\" version=\"{}\"/>\n", env!("CARGO_PKG_VERSION")));
    x.push_str("  <Surfaces>\n");
    for s in surfaces {
        x.push_str(&format!("    <Surface name=\"{}\">\n", escaped(&s.name)));
        let placed: Vec<[f64; 3]> = s.points.iter().map(|q| to(*q)).collect();
        if !s.breaklines.is_empty() {
            x.push_str("      <SourceData>\n        <Breaklines>\n");
            for line in &s.breaklines {
                let list: Vec<String> = line
                    .iter()
                    .filter_map(|k| placed.get(*k as usize))
                    .map(|q| format!("{} {} {}", metres(q[1]), metres(q[0]), metres(q[2])))
                    .collect();
                x.push_str(&format!("          <Breakline brkType=\"standard\"><PntList3D>{}</PntList3D></Breakline>\n", list.join(" ")));
            }
            x.push_str("        </Breaklines>\n      </SourceData>\n");
        }
        let (lo, hi) = placed.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), q| (lo.min(q[2]), hi.max(q[2])));
        let area: f64 = s
            .triangles
            .iter()
            .map(|t| geom::area(&t.map(|k| s.points.get(k as usize).map_or(P2(0.0, 0.0), |q| P2(q[0], q[1])))).abs())
            .sum();
        x.push_str(&format!(
            "      <Definition surfType=\"TIN\" area2DSurf=\"{}\" elevMin=\"{}\" elevMax=\"{}\">\n        <Pnts>\n",
            metres(area / 1000.0),
            metres(if lo.is_finite() { lo } else { 0.0 }),
            metres(if hi.is_finite() { hi } else { 0.0 })
        ));
        // Northing first, as the format has it.
        for (k, q) in placed.iter().enumerate() {
            x.push_str(&format!("          <P id=\"{}\">{} {} {}</P>\n", k + 1, metres(q[1]), metres(q[0]), metres(q[2])));
        }
        x.push_str("        </Pnts>\n        <Faces>\n");
        for t in &s.triangles {
            x.push_str(&format!("          <F>{} {} {}</F>\n", t[0] + 1, t[1] + 1, t[2] + 1));
        }
        x.push_str("        </Faces>\n      </Definition>\n    </Surface>\n");
    }
    x.push_str("  </Surfaces>\n</LandXML>\n");
    x
}

/// The `landxml_export` command.
pub fn landxml_export(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "landxml_export";
    only(c, p, &["path", "ids", "shared"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "`path`, the .xml file to write, is required"))?;
    let m = &s.model;
    let shared = match p.get("shared") {
        v if absent(v) => true,
        _ => flag(c, p, "shared")?,
    };
    // The ones named, or every toposurface and every toposolid.
    let ids: Vec<Id> = match p.get("ids") {
        v if absent(v) => m
            .elements
            .iter()
            .filter(|(_, e)| matches!(e, Element::Toposurface(_)) || matches!(e, Element::Toposolid(t) if t.host.is_none()))
            .map(|(id, _)| *id)
            .collect(),
        Some(Value::Array(a)) if a.len() <= crate::model::MAX_POINTS => {
            a.iter().map(|v| crate::commands::element_id(c, m, v)).collect::<Result<Vec<Id>, String>>()?
        }
        _ => return Err(bad(c, "`ids` is a list of toposurfaces, toposolids and floors")),
    };
    let mut surfaces = Vec::new();
    for id in &ids {
        let out = surface_of(m, *id).ok_or_else(|| {
            let what = m.elements.get(*id).map_or("nothing", Element::category);
            bad(
                c,
                format!(
                    "{id} is a {what}: a toposurface, a toposolid (not a sub-division, which goes with its toposolid) or a floor is written"
                ),
            )
        })?;
        if out.triangles.is_empty() {
            return Err(bad(c, format!("{id} has no top to write")));
        }
        surfaces.push(out);
    }
    if surfaces.is_empty() {
        return Err(bad(c, "there is no toposurface or toposolid to write: give `ids`"));
    }
    let site = m.site().clone();
    let to = |q: [f64; 3]| if shared { site.to_shared(q) } else { q };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let text = write(m, &surfaces, &to, shared, now);
    std::fs::write(&path, text.as_bytes()).map_err(|e| bad(c, format!("{path}: {e}")))?;
    let told: Vec<Value> = ids
        .iter()
        .zip(&surfaces)
        .map(|(id, o)| json!({"id": id, "name": o.name, "points": o.points.len(), "faces": o.triangles.len()}))
        .collect();
    Ok(json!({"path": path, "surfaces": told, "shared": shared, "units": "meter", "bytes": text.len()}))
}
