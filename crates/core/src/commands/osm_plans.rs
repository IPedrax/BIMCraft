//! `osm_floor_plans`: what OpenStreetMap maps inside the buildings an import brought in (`osm::indoor`), made into each building's
//! levels, partitions, doors, windows and rooms.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    MAX_FILE, Mapped, OSM_CREDIT, R, Session, Value, bad, building_shell, credit_data, cut_doors, declare_text, delete_ids, flag, flag_or,
    ids_param, json, level, num, only, param_number, read_text_file, room, room_separator, string, wall, window,
};
use crate::geo::{Bbox, MAX_PLANNED, Projector};
use crate::geom::{self, P2, Region, Similarity};
use crate::massing::{self, Face};
use crate::model::{Element, Guid, Id, MAX_COORD, Mass, Model};
use crate::osm::indoor::{self, Indoor, Kind, Space, Standing};
use crate::osm::place;

/// The most elements one command makes.
const MAX_MADE: usize = 20_000;
/// The parameter that says which building's floor plans an element is of: the building's OSM id.
const PLAN: &str = "OSM Floor Plan";
/// How far round the buildings is fetched, degrees: about ten metres, so an outline mapped a little off is whole.
const ROUND: f64 = 0.0001;
/// A storey's height where nothing says, mm.
const STOREY: f64 = 3000.0;
/// How far from a wall a door is still in it, mm.
const DOOR_REACH: f64 = 400.0;
/// How wide a passage and a column are where nothing says, mm.
const PASSAGE: f64 = 900.0;
const COLUMN: f64 = 400.0;
/// A window's width where nothing says, mm; its height and its sill as shares of a storey's.
const WINDOW: f64 = 1000.0;
const WINDOW_HEIGHT: f64 = 0.5;
const WINDOW_SILL: f64 = 0.3;
/// The lowest a window is made, mm: one its wall's top leaves less of is left out.
const LOWEST_WINDOW: f64 = 100.0;
/// The most window types an import makes.
const MAX_WINDOW_TYPES: usize = 64;
/// Levels nearer than this are one, mm.
const SAME_LEVEL: f64 = 10.0;

/// A building: all the masses that are pieces or parts of one outline.
struct Building {
    osm_id: String,
    name: String,
    masses: Vec<(Id, Mass)>,
    /// What took it from where it is mapped to where it stands: nothing, until it is moved.
    to: Similarity,
}

impl Building {
    /// Where the building stands, by the corners its masses keep of where they are mapped ([`place`]). Why it can't be told: its
    /// masses are apart, or its outline is neither where it was nor what it was.
    fn stand(&mut self, map: &Projector) -> Result<(), String> {
        const SAME: f64 = 20.0;
        let all: Vec<place::Stands> = self.masses.iter().filter_map(|(_, ms)| place::stands(map, &ms.params, &ms.footprint())).collect();
        let still = |k: &place::Stands| k.to.is_some_and(|to| k.mapped.iter().all(|p| to.at(*p).dist(*p) <= SAME));
        // One that says nothing was imported before it was kept, and is taken to stand where it is mapped.
        if all.is_empty() || all.iter().any(still) {
            return Ok(());
        }
        let Some(to) = all.iter().find_map(|k| k.to) else {
            // Its outline was edited. Over where it was mapped, that is all that was done to it.
            let there = |k: &place::Stands| self.holds(k.mapped.iter().fold(P2(0.0, 0.0), |a, p| a + *p * (1.0 / k.mapped.len() as f64)));
            if all.iter().any(there) {
                return Ok(());
            }
            return Err(format!(
                "{} was moved and its footprint changed since it was imported, so where its rooms go can't be told: import it again",
                self.osm_id
            ));
        };
        let together = |k: &place::Stands| k.to.is_none_or(|own| k.mapped.iter().all(|p| own.at(*p).dist(to.at(*p)) <= SAME));
        if !all.iter().all(together) {
            return Err(format!(
                "the masses of {} were moved apart since they were imported, so where its rooms go can't be told: import it again",
                self.osm_id
            ));
        }
        self.to = to;
        Ok(())
    }

    fn holds(&self, p: P2) -> bool {
        self.masses.iter().any(|(_, ms)| geom::contains(&ms.footprint(), p))
    }

    /// How far `p` is from the building's outline, mm.
    fn off(&self, p: P2) -> f64 {
        let edges = |ring: Vec<P2>| {
            let next: Vec<P2> = ring.iter().cycle().skip(1).take(ring.len()).copied().collect();
            ring.into_iter().zip(next).map(|(a, z)| geom::dist_to_segment(p, a, z)).fold(f64::MAX, f64::min)
        };
        self.masses.iter().map(|(_, ms)| edges(ms.footprint())).fold(f64::MAX, f64::min)
    }
}

/// The OSM building a mass is of: the outline its part belongs to, else its own id less the piece's number.
fn building_of(ms: &Mass) -> Option<String> {
    let text = |k: &str| ms.params.get(k).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
    let id = text("OSM Id")?;
    Some(text("OSM Part Of").unwrap_or(id.split('~').next().unwrap_or(id)).to_string())
}

/// The buildings the masses `ids` are of, each with every mass it has.
fn buildings(c: &str, m: &Model, ids: &[Id]) -> Result<Vec<Building>, String> {
    if ids.is_empty() {
        return Err(bad(c, "`ids` [id, …] is required: the buildings' masses, as `import_osm` makes them"));
    }
    let mut wanted = Vec::new();
    for id in ids {
        let Some(Element::Mass(ms)) = m.elements.get(*id) else { return Err(bad(c, format!("{id} isn't a mass"))) };
        let osm_id = building_of(ms).ok_or_else(|| {
            bad(c, format!("mass {id} isn't a building from OpenStreetMap (it has no `OSM Id`): `import_osm` and `fetch_osm` make them"))
        })?;
        if !wanted.contains(&osm_id) {
            wanted.push(osm_id);
        }
        if wanted.len() > MAX_PLANNED {
            return Err(bad(c, format!("more than {MAX_PLANNED} buildings, the most one command takes: choose fewer (`ids`)")));
        }
    }
    let mut masses: BTreeMap<String, Vec<(Id, Mass)>> = BTreeMap::new();
    for (id, e) in &m.elements {
        if let Element::Mass(ms) = e
            && let Some(of) = building_of(ms).filter(|of| wanted.contains(of))
        {
            masses.entry(of).or_default().push((*id, ms.clone()));
        }
    }
    Ok(wanted
        .into_iter()
        .map(|osm_id| {
            let mut masses = masses.remove(&osm_id).unwrap_or_default();
            // The biggest first: it says how high the storeys are.
            masses.sort_by(|a, b| geom::area(&b.1.footprint()).total_cmp(&geom::area(&a.1.footprint())));
            let name = masses.iter().find_map(|(_, ms)| ms.params.get("OSM Name")?.as_str().filter(|n| !n.is_empty()).map(str::to_string));
            Building { name: name.unwrap_or_else(|| osm_id.clone()), osm_id, masses, to: Similarity::STILL }
        })
        .collect())
}

/// The box round where `buildings` are mapped, degrees.
fn box_round(map: &Projector, buildings: &[Building]) -> Result<Bbox, String> {
    let (mut s, mut w, mut n, mut e) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mapped = |b: &Building| -> Vec<P2> { b.masses.iter().flat_map(|(_, ms)| ms.footprint()).map(|p| b.to.back(p)).collect() };
    for p in buildings.iter().flat_map(mapped) {
        let (lon, lat) = map.lonlat(p)?;
        (s, w, n, e) = (s.min(lat), w.min(lon), n.max(lat), e.max(lon));
    }
    let bbox = Bbox::new(s - ROUND, w - ROUND, n + ROUND, e + ROUND)?;
    bbox.check_area()?;
    Ok(bbox)
}

/// The box `osm_floor_plans` fetches for the masses `ids`: what a front end that fetches ahead of the command asks for.
pub(crate) fn floor_plans_bbox(m: &Model, ids: &[Id]) -> Result<Bbox, String> {
    let mut all = buildings("osm_floor_plans", m, ids)?;
    let map = Projector::of(m)?;
    all.iter_mut().try_for_each(|b| b.stand(&map))?;
    box_round(&map, &all)
}

/// How high a building's storeys are: as told, else as its shell has them, else its height over its levels, else 3 m.
fn rise(m: &Model, b: &Building, told: Option<f64>) -> f64 {
    let shell = || {
        m.elements.values().find_map(|e| match massing::face_of(e)? {
            (mass, Face::Storey { rise, .. }) if b.masses.iter().any(|(id, _)| m.same(*id, mass)) => Some(rise),
            _ => None,
        })
    };
    let tagged = || {
        b.masses.iter().find_map(|(_, ms)| {
            let levels = param_number(ms, "OSM Levels").map(f64::round).filter(|n| *n >= 1.0)?;
            let (bottom, top) = m.span(ms.level, ms.base_offset, ms.top_level, ms.height);
            // The levels count from the ground, whatever the mass is lifted off it.
            Some((top - bottom + ms.base_offset.max(0.0)) / levels)
        })
    };
    told.or_else(shell).or_else(tagged).filter(|r| (1000.0..=20_000.0).contains(r)).unwrap_or(STOREY)
}

/// How thick the building's floors are, which its partitions stop under: 0 where it has none.
/// (`Model::same`: what the shell made in this command names its mass by id still.)
fn slab(m: &Model, b: &Building) -> f64 {
    let of = |e: &Element| match (e, massing::face_of(e)) {
        (Element::Floor(f), Some((mass, Face::Storey { .. }))) if b.masses.iter().any(|(id, _)| m.same(*id, mass)) => {
            m.types.floor.get(&f.type_name).map(|t| t.thickness)
        }
        _ => None,
    };
    m.elements.values().filter_map(of).fold(0.0, f64::max)
}

/// The wall type partitions are made of when none is given: the thinnest a person would build one of.
fn partition_type(m: &Model) -> Option<String> {
    let plain = |t: &&crate::model::WallType| t.curtain.is_none() && t.thickness >= 50.0;
    m.types.wall.iter().filter(|(_, t)| plain(t)).min_by(|a, b| a.1.thickness.total_cmp(&b.1.thickness)).map(|(n, _)| n.clone())
}

/// A space in the project's plan.
struct Placed<'a> {
    space: &'a Space,
    outer: Vec<P2>,
    holes: Vec<Vec<P2>>,
    inside: P2,
}

/// The straight walls that stand at `z` near `within`.
fn standing(m: &Model, z: f64, within: [f64; 4]) -> Vec<Standing> {
    let near = |p: P2| p.0 >= within[0] && p.1 >= within[1] && p.0 <= within[2] && p.1 <= within[3];
    m.elements
        .values()
        .filter_map(|e| match e {
            Element::Wall(w) if w.arc == 0.0 && (near(w.start) || near(w.end)) => {
                let (bottom, top) = m.span(w.level, w.base_offset, w.top_level, w.height);
                let thickness = m.types.wall.get(&w.type_name).map_or(0.0, |t| t.thickness);
                let centre = (w.end - w.start).unit().perp() * crate::walls::centre(m, w);
                (bottom <= z && z <= top).then_some(Standing { start: w.start, end: w.end, thickness, centre })
            }
            _ => None,
        })
        .collect()
}

/// The level OSM's storey `n` is, at elevation `z`: the project's there, else a new one, named `named`, else as storeys count (the
/// ground's is 1). Whether it was made.
fn level_at(s: &mut Session, b: &Building, n: f64, z: f64, named: &str) -> Result<(Id, bool), String> {
    if let Some((id, _)) = s.model.levels().into_iter().find(|(_, l)| (l.elevation - z).abs() <= SAME_LEVEL) {
        return Ok((id, false));
    }
    let count = if n < 0.0 { n } else { n + 1.0 };
    let word = s.model.language.word("Level");
    let plain = if named.is_empty() { format!("{word} {count}") } else { named.to_string() };
    let own = format!("{plain} - {}", b.name.chars().take(80).collect::<String>());
    let taken: BTreeSet<&str> = s.model.levels().into_iter().map(|(_, l)| l.name.as_str()).collect();
    let name = [plain, own].into_iter().find(|t| !taken.contains(t.as_str()));
    let made = level(s, &json!({"elevation": z, "name": name}))?;
    Ok((made["id"].as_u64().ok_or("the level made has no id")?, true))
}

/// What a room is called: its name, else its use, else what it is.
fn room_name(m: &Model, s: &Space) -> String {
    if !s.name.is_empty() {
        return s.name.clone();
    }
    let lang = m.language;
    match (s.usage.as_str(), s.kind) {
        ("stairs", _) => lang.word("Stairs").to_string(),
        ("", Kind::Corridor) => lang.word("Corridor").to_string(),
        ("", Kind::Area) => lang.word("Area").to_string(),
        ("", _) => lang.word("Room").to_string(),
        (usage, _) => {
            let plain = usage.replace('_', " ");
            let mut letters = plain.chars();
            letters.next().map(|c| c.to_uppercase().chain(letters).collect()).unwrap_or_default()
        }
    }
}

/// The elements an earlier run made for the building.
fn made_before(m: &Model, b: &Building) -> Vec<Id> {
    let ours = |e: &Element| e.params().and_then(|p| p.get(PLAN)).and_then(Value::as_str) == Some(b.osm_id.as_str());
    m.elements.iter().filter(|(_, e)| ours(e)).map(|(id, _)| *id).collect()
}

pub(super) fn osm_floor_plans(s: &mut Session, p: &Value) -> R {
    let c = "osm_floor_plans";
    only(c, p, &["ids", "id", "path", "data", "storey_height", "type", "shell", "doors", "windows", "rooms", "replace"])?;
    let ids = ids_param(c, &s.model, p)?;
    let mut all = buildings(c, &s.model, &ids)?;
    let told = match num(c, p, "storey_height")? {
        Some(h) if !(1000.0..=20_000.0).contains(&h) => return Err(bad(c, format!("`storey_height` is 1000 to 20000 mm, not {h}"))),
        other => other,
    };
    let type_name = match string(c, p, "type")? {
        Some(t) if s.model.types.wall.get(&t).is_some_and(|t| t.curtain.is_none()) => t,
        Some(t) => return Err(bad(c, format!("`type` is the partitions' wall type, not a curtain wall's: there is no such `{t}`"))),
        None => partition_type(&s.model).ok_or_else(|| bad(c, "the project has no wall type for partitions: `type` makes one"))?,
    };
    let (shell, doors, rooms) = (flag_or(c, p, "shell", true)?, flag_or(c, p, "doors", true)?, flag_or(c, p, "rooms", true)?);
    let windows = flag_or(c, p, "windows", true)?;
    let replace = flag(c, p, "replace")?;
    if !replace && let Some(b) = all.iter().find(|b| !made_before(&s.model, b).is_empty()) {
        return Err(bad(c, format!("{} has floor plans already: `replace: true` takes them away and makes them again", b.osm_id)));
    }
    let map = Projector::of(&s.model).map_err(|why| bad(c, why))?;
    all.iter_mut().try_for_each(|b| b.stand(&map)).map_err(|why| bad(c, why))?;
    let bbox = box_round(&map, &all).map_err(|why| bad(c, why))?;

    // What is mapped: given, else fetched.
    let mut fetched = None;
    let text = match (p.get("path").filter(|v| !v.is_null()), p.get("data").filter(|v| !v.is_null())) {
        (Some(_), Some(_)) => return Err(bad(c, "give `path` or `data`, not both")),
        (Some(Value::String(path)), None) => read_text_file(s, c, path)?,
        (Some(path), None) => return Err(bad(c, format!("`path` must be text, got {path}"))),
        (None, Some(Value::String(t))) => t.clone(),
        (None, Some(v @ Value::Object(_))) => v.to_string(),
        (None, Some(_)) => return Err(bad(c, "`data` is the text of an OSM file, or Overpass's JSON")),
        (None, None) => {
            // Asking is not enough for these: neither may make this machine reach the network.
            if s.no_files || s.read_only.is_some() {
                return Err(bad(c, "a Co-Work guest and a session that may only read never fetch: give `data`"));
            }
            let Some(geo) = s.geo.clone() else {
                return Err(bad(
                    c,
                    "this BIMCraft has no network access built in: fetch the Overpass JSON elsewhere (Overpass Turbo, or the desktop \
                     app) and give it as `data`",
                ));
            };
            let query = crate::geo::indoor_query(&bbox);
            let reply = geo.overpass(&bbox, &query).map_err(|why| bad(c, why))?;
            fetched = Some(json!({"bbox": bbox.as_array(), "bytes": reply.text.len(), "cached": reply.cached, "query": query,
                                  "attribution": geo.attribution("osm")}));
            reply.text
        }
    };
    if text.len() as u64 > MAX_FILE {
        return Err(bad(c, format!("what is mapped is too large ({} bytes)", text.len())));
    }
    let osm = crate::osm::parse(&text).map_err(|why| bad(c, why))?;
    let options = crate::osm::Options { bbox: Some(bbox.as_array()), ..Default::default() };
    let indoor = indoor::read(&osm, &options);

    // Each thing in the plan, by the building it is in: where that stands, which may not be where it is mapped.
    let within = |p: &P2| p.0.abs() <= MAX_COORD && p.1.abs() <= MAX_COORD;
    let point = |b: &Building, q: &(f64, f64)| map.point(q.0, q.1).ok().map(|p| b.to.at(p)).filter(within);
    let ring = |b: &Building, r: &[(f64, f64)]| r.iter().map(|q| point(b, q)).collect::<Option<Vec<P2>>>();
    let placed = |b: &Building, space: &'_ Space| -> Option<(Vec<P2>, Vec<Vec<P2>>, P2)> {
        let outer = ring(b, &space.outer)?;
        let holes = space.holes.iter().map(|h| ring(b, h)).collect::<Option<Vec<_>>>()?;
        let inside = match (space.kind, outer.as_slice()) {
            (_, [at]) => *at,
            (Kind::Wall, line) => {
                let i = line.len() / 2;
                (*line.get(i.checked_sub(1)?)? + *line.get(i)?) * 0.5
            }
            _ => geom::inner_point(&Region { outer: outer.clone(), holes: holes.clone() })?,
        };
        b.holds(inside).then_some((outer, holes, inside))
    };
    let mut inside: Vec<Vec<Placed>> = all.iter().map(|_| Vec::new()).collect();
    let mut elsewhere = 0usize;
    for space in &indoor.spaces {
        match all.iter().enumerate().find_map(|(i, b)| Some((i, placed(b, space)?))) {
            Some((i, (outer, holes, at))) => {
                if let Some(list) = inside.get_mut(i) {
                    list.push(Placed { space, outer, holes, inside: at });
                }
            }
            None => elsewhere += 1,
        }
    }
    // A window is of the building it is in, else of the one whose outline it is on.
    let mut glazed: Vec<Vec<(&indoor::Window, P2)>> = all.iter().map(|_| Vec::new()).collect();
    for w in indoor.windows.iter().filter(|_| windows) {
        // Of each building, as if it were its own.
        let at: Vec<(usize, &Building, P2)> = all.iter().enumerate().filter_map(|(i, b)| Some((i, b, point(b, &w.at)?))).collect();
        let on = || {
            let off = at.iter().map(|(i, b, p)| (*i, *p, b.off(*p))).filter(|(.., d)| *d <= DOOR_REACH);
            off.min_by(|a, b| a.2.total_cmp(&b.2)).map(|(i, p, _)| (i, p))
        };
        let found = at.iter().find(|(_, b, p)| b.holds(*p)).map(|(i, _, p)| (*i, *p)).or_else(on);
        if let Some((list, p)) = found.and_then(|(i, p)| Some((glazed.get_mut(i)?, p))) {
            list.push((w, p));
        }
    }
    if glazed.iter().flatten().map(|(w, _)| w.levels.len()).sum::<usize>() > MAX_MADE {
        return Err(bad(c, format!("more than {MAX_MADE} windows: give fewer buildings")));
    }
    if inside.iter().all(Vec::is_empty) && glazed.iter().all(Vec::is_empty) {
        return Err(bad(
            c,
            "OpenStreetMap has no rooms mapped inside this building (`indoor=room` and the like), and no windows: there is nothing to make a floor plan of",
        ));
    }
    for (name, categories) in
        [(PLAN, &["wall", "door", "window", "room", "column"][..]), ("OSM Id", &["room", "door", "window"]), ("OSM Room", &["room"])]
    {
        for category in categories {
            declare_text(s.model_mut(), name, category).map_err(|why| bad(c, why))?;
        }
    }
    let mut reports = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let (mut walls_made, mut doors_made, mut windows_made, mut rooms_made, mut removed) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut selected: Vec<Id> = Vec::new();
    for ((b, spaces), glazed) in all.iter().zip(&inside).zip(&glazed) {
        if spaces.is_empty() && glazed.is_empty() {
            notes.push(format!("{}: nothing is mapped inside it", b.osm_id));
            continue;
        }
        let before = made_before(&s.model, b);
        if !before.is_empty() {
            removed += before.len();
            delete_ids(s, &before).map_err(|why| bad(c, why))?;
        }
        if shell {
            let has: BTreeSet<Guid> = s.model.elements.values().filter_map(|e| massing::face_of(e).map(|(mass, _)| mass)).collect();
            let bare: Vec<Id> = b.masses.iter().map(|(id, _)| *id).filter(|id| !has.contains(&s.model.guid(*id))).collect();
            if !bare.is_empty() {
                let made = building_shell(s, &json!({"ids": bare})).map_err(|why| why.replacen("building_shell", c, 1))?;
                notes.extend(made["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string));
            }
        }
        let report = plan_building(s, c, b, spaces, glazed, &indoor, &map, &Ask { told, type_name: &type_name, doors, rooms })?;
        let count = |k: &str| report[k].as_u64().unwrap_or(0) as usize;
        walls_made += count("walls");
        doors_made += count("doors");
        windows_made += count("windows");
        rooms_made += count("rooms");
        if walls_made + doors_made + windows_made + rooms_made > MAX_MADE {
            return Err(bad(c, format!("more than {MAX_MADE} walls, doors, windows and rooms: give fewer buildings")));
        }
        notes.extend(report["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|n| format!("{}: {n}", b.osm_id)));
        selected.extend(report["levels"].as_array().into_iter().flatten().filter_map(|l| l["id"].as_u64()));
        reports.push(report);
    }
    credit_data(s.model_mut(), OSM_CREDIT, "OpenStreetMap contributors").map_err(|why| bad(c, why))?;
    if indoor.no_level > 0 {
        notes.push(format!("{} rooms or walls say no storey (`level`): taken to be on the ground floor", indoor.no_level));
    }
    let skipped: Vec<Value> = indoor.skipped.iter().take(20).map(|k| json!({"id": k.osm_id, "why": k.why})).collect();
    selected.sort_unstable();
    selected.dedup();
    let credit = fetched.as_mut().and_then(|f| f.as_object_mut()?.remove("attribution")).unwrap_or(json!(OSM_CREDIT));
    let mut out = json!({
        "buildings": reports, "walls": walls_made, "doors": doors_made, "windows": windows_made, "rooms": rooms_made, "removed": removed, "levels": selected,
        "elsewhere": elsewhere, "skipped": indoor.skipped.len(), "skipped_list": skipped, "notes": notes, "type": type_name,
        "attribution": credit,
    });
    if let Some(f) = fetched {
        out["fetched"] = f;
    }
    Ok(out)
}

/// What a building's plans are made with.
struct Ask<'a> {
    told: Option<f64>,
    type_name: &'a str,
    doors: bool,
    rooms: bool,
}

/// The levels, partitions, doors, windows and rooms of one building.
#[allow(clippy::too_many_arguments)]
fn plan_building(
    s: &mut Session,
    c: &str,
    b: &Building,
    spaces: &[Placed],
    glazed: &[(&indoor::Window, P2)],
    indoor: &Indoor,
    map: &Projector,
    ask: &Ask,
) -> R {
    let Some((_, first)) = b.masses.first() else { return Err(bad(c, format!("{} has no mass", b.osm_id))) };
    let ground = s.model.elevation(first.level);
    let rise = rise(&s.model, b, ask.told);
    let height = rise - slab(&s.model, b);
    let mut storeys: Vec<f64> =
        spaces.iter().flat_map(|p| &p.space.levels).chain(glazed.iter().flat_map(|(w, _)| &w.levels)).copied().collect();
    storeys.sort_by(f64::total_cmp);
    storeys.dedup();
    if storeys.len() > indoor::MAX_LEVELS {
        return Err(bad(c, format!("{} has {} storeys, more than {}", b.osm_id, storeys.len(), indoor::MAX_LEVELS)));
    }
    // Every level first, so a room's upper limit is the storey over it, and the walls that stand there before any partition.
    let corners: Vec<P2> = b.masses.iter().flat_map(|(_, ms)| ms.footprint()).collect();
    let within = geom::ring_box(&corners, 2000.0);
    let mut plans = Vec::new();
    for n in storeys {
        let z = ground + n * rise;
        // Its name, or what signs call it, by the storey's outline; else what signs call it by what is on that storey alone.
        let outline = indoor.storeys.iter().filter(|k| k.levels == [n]).find(|k| {
            let corner = k.outer.first().and_then(|q| map.point(q.0, q.1).ok()).map(|q| b.to.at(q));
            corner.is_some_and(|q| q.0 >= within[0] && q.1 >= within[1] && q.0 <= within[2] && q.1 <= within[3])
        });
        let sign = || spaces.iter().map(|p| p.space).filter(|k| k.levels == [n]).chain(outline).rev().find(|k| !k.storey.is_empty());
        let named = match (outline.filter(|k| !k.name.is_empty()), sign()) {
            (Some(k), _) => k.name.clone(),
            (None, Some(k)) => format!("{} {}", s.model.language.word("Level"), k.storey),
            (None, None) => String::new(),
        };
        let (id, made) = level_at(s, b, n, z, &named).map_err(|why| bad(c, why))?;
        plans.push((n, z, id, made));
    }
    let outer: Vec<Vec<Standing>> = plans.iter().map(|(_, z, ..)| standing(&s.model, z + height / 2.0, within)).collect();
    let mut numbers: BTreeSet<String> =
        s.model.elements.values().filter_map(|e| if let Element::Room(r) = e { Some(r.number.clone()) } else { None }).collect();
    let (mut wall_count, mut door_count, mut room_count, mut separators, mut column_count, mut passages) = (0, 0, 0, 0, 0, 0);
    let mut window_count = 0;
    let (mut levels, mut notes) = (Vec::new(), Vec::new());
    for ((n, _, level_id, made), stands) in plans.into_iter().zip(&outer) {
        let here: Vec<&Placed> = spaces.iter().filter(|p| p.space.levels.contains(&n)).collect();
        let closed = |r: &Vec<P2>| r.iter().chain(r.first()).copied().collect::<Vec<P2>>();
        let (mut walled, mut corridors, mut open) = (Vec::new(), Vec::new(), Vec::new());
        for p in &here {
            match p.space.kind {
                Kind::Wall => walled.push(p.outer.clone()),
                Kind::Room => walled.extend(std::iter::once(&p.outer).chain(&p.holes).map(closed)),
                Kind::Corridor => corridors.extend(std::iter::once(&p.outer).chain(&p.holes).map(closed)),
                Kind::Area => open.extend(std::iter::once(&p.outer).chain(&p.holes).map(closed)),
                Kind::Column => match column_at(s, p, level_id, height) {
                    Ok(id) => {
                        super::mark(s, &json!(id), PLAN, json!(b.osm_id));
                        column_count += 1;
                    }
                    Err(why) => notes.push(format!("{} on storey {n} has no column: {why}", p.space.osm_id)),
                },
            }
        }
        let lines = indoor::lines(&walled, &corridors, &open).map_err(|why| bad(c, format!("{} on storey {n}: {why}", b.osm_id)))?;
        let (mut walls, mut closing): (Vec<Id>, Vec<(P2, P2)>) = (Vec::new(), Vec::new());
        for (a, z) in indoor::beside(lines.walls, stands) {
            let q = json!({"points": [geom::micron(a), geom::micron(z)], "level": level_id, "height": height, "type": ask.type_name});
            let made = wall(s, &q).map_err(|why| why.replacen("wall", c, 1))?;
            let made = super::mark(s, &made["ids"], PLAN, json!(b.osm_id));
            // At a corner of the outer walls it stands off their join (Allow Join), which it would break up, and closes it.
            let closed = [indoor::closing(z, a, stands), indoor::closing(a, z, stands)];
            if closed.iter().any(Option::is_some) {
                for id in &made {
                    if let Some(Element::Wall(w)) = s.model_mut().elements.get_mut(*id) {
                        w.join = false;
                    }
                }
            }
            closing.extend(closed.into_iter().flatten());
            walls.extend(made);
        }
        // The lines a run before this one drew, which hold no parameter to know them by, are not drawn over.
        let level_guid = s.model.guid(level_id);
        let drawn: Vec<(P2, P2)> = s
            .model
            .elements
            .values()
            .filter_map(|e| match e {
                Element::RoomSeparator(r) if r.level == level_guid => Some((r.start, r.end)),
                _ => None,
            })
            .collect();
        let between = indoor::beside(lines.open, stands);
        separators += between.len();
        for (a, z) in between.into_iter().chain(closing) {
            let same = |(p, q): &(P2, P2)| (p.dist(a) <= 1.0 && q.dist(z) <= 1.0) || (p.dist(z) <= 1.0 && q.dist(a) <= 1.0);
            if !drawn.iter().any(same) {
                room_separator(s, &json!({"points": [geom::micron(a), geom::micron(z)], "level": level_id}))
                    .map_err(|why| why.replacen("room_separator", c, 1))?;
            }
        }
        wall_count += walls.len();
        if ask.doors {
            let (made, open, said) = doors_on(s, b, n, indoor, map, &walls, stands, height);
            door_count += made;
            passages += open;
            notes.extend(said);
        }
        let on: Vec<(&indoor::Window, P2)> = glazed.iter().filter(|(w, _)| w.levels.contains(&n)).copied().collect();
        if !on.is_empty() {
            let (made, said) = windows_on(s, b, level_id, &on, within, rise);
            window_count += made;
            notes.extend(said.into_iter().map(|(id, why)| format!("{id} on storey {n} {why}")));
        }
        if ask.rooms {
            for p in here.iter().filter(|p| !matches!(p.space.kind, Kind::Wall | Kind::Column)) {
                let mut q = json!({"point": geom::micron(p.inside), "level": level_id, "name": room_name(&s.model, p.space)});
                if !p.space.number.is_empty() && numbers.insert(p.space.number.clone()) {
                    q["number"] = json!(p.space.number);
                }
                match room(s, &q) {
                    Ok(v) => {
                        super::mark(s, &v["id"], PLAN, json!(b.osm_id));
                        super::mark(s, &v["id"], "OSM Id", json!(p.space.osm_id));
                        if !p.space.usage.is_empty() {
                            super::mark(s, &v["id"], "OSM Room", json!(p.space.usage));
                        }
                        numbers.extend(v["number"].as_str().map(str::to_string));
                        notes.extend(v["warning"].as_str().map(|w| format!("{} on storey {n}: {w}", p.space.osm_id)));
                        room_count += 1;
                    }
                    Err(why) => notes.push(format!("{} on storey {n} has no room: {}", p.space.osm_id, why.replacen("room: ", "", 1))),
                }
            }
        }
        levels.push(json!({"osm": n, "id": level_id, "made": made, "name": super::level_name(&s.model, level_guid)}));
    }
    Ok(json!({"building": b.osm_id, "storey_height": rise, "levels": levels, "walls": wall_count, "separators": separators,
              "doors": door_count, "windows": window_count, "passages": passages, "columns": column_count, "rooms": room_count, "notes": notes}))
}

/// The column a space maps: its smallest rectangle, or round where it is drawn as a circle; a node's is square.
fn column_at(s: &mut Session, p: &Placed, level_id: Id, height: f64) -> Result<Id, String> {
    let (at, angle, width, depth, round) = match crate::shell::rectangle(&p.outer) {
        Some(r) => (r.centre, r.along.1.atan2(r.along.0).to_degrees(), r.long, r.short, r.fill < 0.9 && r.long < r.short * 1.1),
        None => {
            let side = p.space.width.unwrap_or(COLUMN);
            (p.inside, 0.0, side, side, false)
        }
    };
    if !(50.0..=5000.0).contains(&width) || !(50.0..=5000.0).contains(&depth) {
        return Err(format!("it is {width:.0} by {depth:.0} mm"));
    }
    // To the centimetre: what is mapped is no finer, and columns alike share a type.
    let cm = |x: f64| (x / 10.0).round() * 10.0;
    let (width, depth) = if round { (cm(width), cm(width)) } else { (cm(width), cm(depth)) };
    let types = &s.model.types.column;
    let there = types
        .iter()
        .find(|(_, t)| t.width == width && t.depth == depth && t.round == round && t.profile.is_none() && t.material.is_empty());
    let type_name = match there {
        Some((name, _)) => name.clone(),
        None => {
            let name = if round { format!("OSM {width:.0} round") } else { format!("OSM {width:.0} x {depth:.0}") };
            let new = crate::model::ColumnType { width, depth, round, profile: None, material: String::new(), ..Default::default() };
            s.model_mut().types.column.entry(name.clone()).or_insert(new);
            name
        }
    };
    let made = super::column(s, &json!({"at": geom::micron(at), "angle": angle, "level": level_id, "height": height, "type": type_name}))?;
    made["id"].as_u64().ok_or_else(|| "it has no id".into())
}

/// The ways through `at` (each a place and a width) cut in the wall `id`, `height` mm tall: how many. Its foot is notched, so the
/// wall still bounds the rooms it parts.
fn cut_passages(s: &mut Session, id: Id, at: &[(P2, f64)], height: f64) -> Result<usize, String> {
    const TALL: f64 = 2100.0;
    let Some(Element::Wall(w)) = s.model.elements.get(id) else { return Ok(0) };
    let length = w.start.dist(w.end);
    let along = (w.end - w.start).unit();
    let mut gaps: Vec<(f64, f64)> = at
        .iter()
        .filter(|(_, width)| *width + 200.0 <= length)
        .map(|(p, width)| {
            let middle = (*p - w.start).dot(along).clamp(width / 2.0 + 100.0, length - width / 2.0 - 100.0);
            (middle - width / 2.0, middle + width / 2.0)
        })
        .collect();
    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ring = vec![P2(0.0, 0.0)];
    let (mut cut, mut free) = (0, 0.0);
    let top = TALL.min(height - 100.0);
    for (from, to) in gaps {
        if from >= free {
            ring.extend([P2(from, 0.0), P2(from, top), P2(to, top), P2(to, 0.0)]);
            (cut, free) = (cut + 1, to + 100.0);
        }
    }
    if cut > 0 {
        ring.extend([P2(length, 0.0), P2(length, height), P2(0.0, height)]);
        super::edit_profile(s, &json!({"id": id, "profile": [ring]}))?;
    }
    Ok(cut)
}

/// The doors and passages mapped on storey `n`, cut into the partitions `walls`: how many of each, and a note for each that has
/// none. One on the outer wall is the shell's to make.
#[allow(clippy::too_many_arguments)]
fn doors_on(
    s: &mut Session,
    b: &Building,
    n: f64,
    indoor: &Indoor,
    map: &Projector,
    walls: &[Id],
    stands: &[Standing],
    height: f64,
) -> (usize, usize, Vec<String>) {
    let mut asked: Vec<(Mapped, &str)> = Vec::new();
    let mut ways: BTreeMap<Id, Vec<(P2, f64)>> = BTreeMap::new();
    for d in indoor.doors.iter().filter(|d| d.levels.is_empty() || d.levels.contains(&n)) {
        let Ok(at) = map.point(d.at.0, d.at.1).map(|p| b.to.at(p)) else { continue };
        let nearest = walls
            .iter()
            .filter_map(|id| match s.model.elements.get(*id) {
                Some(Element::Wall(w)) => Some((*id, geom::dist_to_segment(at, w.start, w.end))),
                _ => None,
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((wall_id, ours)) = nearest else { continue };
        let theirs = stands.iter().map(|w| geom::dist_to_segment(at, w.start, w.end)).fold(f64::MAX, f64::min);
        if ours > DOOR_REACH || (theirs < ours && theirs <= DOOR_REACH) {
            continue;
        }
        let e = &d.entrance;
        if d.passage {
            ways.entry(wall_id).or_default().push((at, e.width.unwrap_or(PASSAGE)));
            continue;
        }
        asked.push((
            Mapped {
                at,
                kind: String::new(),
                width: e.width,
                height: e.height,
                opening: if e.door == "yes" { String::new() } else { e.door.clone() },
                mark: d.number.clone(),
            },
            e.osm_id.as_str(),
        ));
    }
    let (mut made, mut notes, mut open) = (Vec::new(), Vec::new(), 0);
    for (door, osm_id) in asked {
        let (ids, said) = cut_doors(s, &[door], walls, height);
        for id in &ids {
            super::mark(s, &json!(id), PLAN, json!(b.osm_id));
            super::mark(s, &json!(id), "OSM Id", json!(osm_id));
        }
        made.extend(ids);
        notes.extend(said.into_iter().map(|n| format!("{osm_id}: {n}")));
    }
    for (id, at) in ways {
        match cut_passages(s, id, &at, height) {
            Ok(cut) => open += cut,
            Err(why) => notes.push(format!("{} passages have no opening: {why}", at.len())),
        }
    }
    (made.len(), open, notes)
}

/// A stretch of a wall an opening takes: along it from its start, and up from its base, mm.
struct Hole {
    wall: Id,
    from: f64,
    to: f64,
    foot: f64,
    head: f64,
}

/// The windows `on` a storey, whose level is `level_id` and whose height is `rise`, cut into the walls that stand there, outer ones and
/// partitions alike, but none of another building's: how many, and what to say of each that has none or is not as mapped.
fn windows_on(
    s: &mut Session,
    b: &Building,
    level_id: Id,
    on: &[(&indoor::Window, P2)],
    within: [f64; 4],
    rise: f64,
) -> (usize, Vec<(String, String)>) {
    struct Host {
        id: Id,
        start: P2,
        end: P2,
        base: f64,
        top: f64,
    }
    let m = &s.model;
    let floor = m.elevation(m.guid(level_id));
    let near = |p: P2| p.0 >= within[0] && p.1 >= within[1] && p.0 <= within[2] && p.1 <= within[3];
    let ours = |e: &Element| massing::face_of(e).is_none_or(|(mass, _)| b.masses.iter().any(|(id, _)| m.same(*id, mass)));
    let hosts: Vec<Host> = m
        .elements
        .iter()
        .filter_map(|(id, e)| match e {
            Element::Wall(w) if w.arc == 0.0 && (near(w.start) || near(w.end)) && ours(e) => {
                let plain = m.types.wall.get(&w.type_name).is_some_and(|t| t.curtain.is_none());
                let (base, top) = m.span(w.level, w.base_offset, w.top_level, w.height);
                plain.then_some(Host { id: *id, start: w.start, end: w.end, base, top })
            }
            _ => None,
        })
        .collect();
    let by_guid: BTreeMap<Guid, Id> = hosts.iter().map(|h| (m.guid(h.id), h.id)).collect();
    let mut holes: Vec<Hole> = m
        .elements
        .values()
        .filter_map(|e| {
            let (Element::Door(o) | Element::Window(o)) = e else { return None };
            // What this command made names its wall by id still.
            let wall = by_guid.get(&o.host).copied().or_else(|| hosts.iter().map(|h| h.id).find(|id| m.same(*id, o.host)))?;
            let size = m.opening_type(e)?;
            let (from, to) = (o.offset - size.width / 2.0, o.offset + size.width / 2.0);
            Some(Hole { wall, from, to, foot: o.sill, head: o.sill + size.height })
        })
        .collect();
    let cm = |x: f64| (x / 10.0).round() * 10.0;
    let (mut made, mut notes) = (0, Vec::new());
    for (w, at) in on {
        let mut say = |why: String| notes.push((w.osm_id.clone(), why));
        let (width, sill) = (cm(w.width.unwrap_or(WINDOW)), w.sill.unwrap_or(rise * WINDOW_SILL));
        let foot = floor + sill;
        // The wall it moves least along to be in, of those it is on that stand at its height.
        let nearest = hosts
            .iter()
            .filter(|h| h.base <= foot + 1.0 && foot + LOWEST_WINDOW <= h.top && geom::dist_to_segment(*at, h.start, h.end) <= DOOR_REACH)
            .filter_map(|h| {
                let (length, unit) = (h.start.dist(h.end), (h.end - h.start).unit());
                let edge = width / 2.0 + 50.0;
                (length >= edge * 2.0).then(|| (h, (*at - h.start).dot(unit).clamp(edge, length - edge), unit))
            })
            .min_by(|(g, x, u), (h, y, v)| (g.start + *u * *x).dist(*at).total_cmp(&(h.start + *v * *y).dist(*at)));
        let Some((host, along, _)) = nearest else {
            say(format!("has no window: no straight wall {width:.0} mm wide or more is near it at its height"));
            continue;
        };
        let height = cm(w.height.unwrap_or(rise * WINDOW_HEIGHT)).min(((host.top - foot) / 10.0).floor() * 10.0);
        let hole = Hole {
            wall: host.id,
            from: along - width / 2.0,
            to: along + width / 2.0,
            foot: foot - host.base,
            head: foot - host.base + height,
        };
        if holes.iter().any(|o| o.wall == hole.wall && o.from < hole.to && hole.from < o.to && o.foot < hole.head && hole.foot < o.head) {
            say("has no window: it overlaps a door or a window there".into());
            continue;
        }
        let Some(type_name) = window_type(s, width, height, sill) else {
            say(format!("has no window: the project has {MAX_WINDOW_TYPES} window types from OpenStreetMap already"));
            continue;
        };
        let q = json!({"wall": host.id, "offset": along, "level": level_id, "sill": sill, "type": type_name, "mark": w.number});
        match window(s, &q) {
            Ok(v) => {
                super::mark(s, &v["id"], PLAN, json!(b.osm_id));
                super::mark(s, &v["id"], "OSM Id", json!(w.osm_id));
                holes.push(hole);
                made += 1;
                if !w.shape.is_empty() {
                    say(format!("is `{}`: its window is a rectangle", w.shape));
                }
            }
            Err(why) => say(format!("has no window: {}", why.replacen("window: ", "", 1))),
        }
    }
    (made, notes)
}

/// The window type of this size: one the project has, else a new one named for it, up to a number of them.
fn window_type(s: &mut Session, width: f64, height: f64, sill: f64) -> Option<String> {
    let types = &s.model.types.window;
    let same = |t: &crate::model::OpeningType| (t.width - width).abs() < 1.0 && (t.height - height).abs() < 1.0;
    if let Some((name, _)) = types.iter().find(|(_, t)| same(t) && t.operation.is_none()) {
        return Some(name.clone());
    }
    if types.keys().filter(|n| n.starts_with("OSM ")).count() >= MAX_WINDOW_TYPES {
        return None;
    }
    let name = format!("OSM {width:.0} x {height:.0}");
    s.model_mut().types.window.entry(name.clone()).or_insert(crate::model::OpeningType { width, height, sill, operation: None });
    Some(name)
}
