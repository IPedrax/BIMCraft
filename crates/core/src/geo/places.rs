//! A place a person names by a link: OpenStreetMap's own, the OSM Simple 3D Editor's, a `geo:` address, or a pair of coordinates.
//! What a link names by its id alone is looked up (`object_query`, `found`). And the example places the map offers.

use bimcraft_i18n::ui_msg;

use super::{Bbox, parse_coordinates};

/// The longest link read.
const MAX_LINK: usize = 2000;
/// How far round what a link names the box to fetch goes, degrees: about ten metres.
const ROUND: f64 = 0.0001;

/// Something in OpenStreetMap: its kind (`way`, `relation` or `node`) and id.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub kind: &'static str,
    pub id: u64,
}

impl std::fmt::Display for Object {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.kind, self.id)
    }
}

/// What a text or a link names: a point, an object, or both.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    /// Latitude and longitude, degrees.
    pub at: Option<(f64, f64)>,
    pub zoom: Option<f64>,
    pub object: Option<Object>,
}

/// Places to try an import on, most of them mapped in more than their outline: what each is, and its link.
pub const EXAMPLES: &[(&str, &str)] = &[
    (
        ui_msg!("Louisville, USA: a building from the OSM Simple 3D Editor"),
        "https://felispimeja.github.io/osm-simple3d-editor/?server=osm&edit=r21943115&level=1#19.35/38.0628453/-85.7037017/-39",
    ),
    (ui_msg!("Moscow: a shop with its rooms, doors and columns"), "https://www.openstreetmap.org/relation/17963272"),
    (ui_msg!("Moscow: a two-storey building made of parts"), "https://www.openstreetmap.org/relation/17747395"),
    (ui_msg!("Moscow: a block of flats with its stairs"), "https://www.openstreetmap.org/relation/17948426"),
    (ui_msg!("Burgos, Spain: the old town round the cathedral"), "https://www.openstreetmap.org/#map=18/42.3408/-3.7044"),
];

/// The pair of degrees `lat` and `lon` say, if they are on the Earth.
fn pair(lat: &str, lon: &str) -> Option<(f64, f64)> {
    let number = |t: &str| t.trim().parse::<f64>().ok().filter(|x| x.is_finite());
    let (lat, lon) = (number(lat)?, number(lon)?);
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

/// `zoom/lat/lon`, whatever follows it (a bearing and a pitch): what a map's link ends in.
fn view(text: &str) -> Option<((f64, f64), Option<f64>)> {
    let mut parts = text.split('/');
    let (zoom, lat, lon) = (parts.next()?, parts.next()?, parts.next()?);
    let zoom = zoom.trim().parse::<f64>().ok().filter(|z| (0.0..=30.0).contains(z))?;
    Some((pair(lat, lon)?, Some(zoom)))
}

fn object(kind: &str, id: &str) -> Option<Object> {
    let kind = ["way", "relation", "node"].into_iter().find(|k| *k == kind)?;
    Some(Object { kind, id: id.parse().ok().filter(|id| (1..=1_u64 << 53).contains(id))? })
}

/// The place `text` names: a pair of coordinates (`parse_coordinates`), `way/123`, or a link of
/// openstreetmap.org (`/way/123`, `/relation/456`, `/node/7`, `#map=19/lat/lon`, `?mlat=…&mlon=…`), of the OSM Simple 3D Editor
/// (`?edit=w123` or `r456`, `#19/lat/lon`), or `geo:lat,lon`.
pub fn parse_place(text: &str) -> Result<Place, String> {
    let t = text.trim();
    if t.chars().count() > MAX_LINK {
        return Err("that is too long to be a link or a pair of coordinates".into());
    }
    let mut words = t.split('/');
    if let (Some(kind), Some(id), None) = (words.next(), words.next(), words.next())
        && let Some(object) = object(kind, id)
    {
        return Ok(Place { object: Some(object), ..Place::default() });
    }
    let lower = t.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("geo:") {
        let (place, asked) = rest.split_once('?').unwrap_or((rest, ""));
        let mut n = place.split(';').next().unwrap_or_default().split(',');
        let at = n.next().zip(n.next()).and_then(|(lat, lon)| pair(lat, lon)).ok_or("this `geo:` address has no place on the Earth")?;
        let zoom = asked.split('&').find_map(|q| q.strip_prefix("z=")?.parse::<f64>().ok()).filter(|z| (0.0..=30.0).contains(z));
        return Ok(Place { at: Some(at), zoom, object: None });
    }
    let link = ["https://", "http://", "www.", "openstreetmap.org/"].iter().any(|p| lower.starts_with(p));
    if !link {
        let (lat, lon) = parse_coordinates(t)?;
        return Ok(Place { at: Some((lat, lon)), ..Place::default() });
    }
    // An encoded slash is one: a link pasted from a message may have them.
    let t = t.replace("%2F", "/").replace("%2f", "/");
    let (before, hash) = t.split_once('#').unwrap_or((&t, ""));
    let (path, query) = before.split_once('?').unwrap_or((before, ""));
    let asked = |key: &str| query.split('&').find_map(|q| q.strip_prefix(key)?.strip_prefix('='));
    if let Some(server) = asked("server").filter(|s| !s.is_empty() && *s != "osm") {
        let server: String = server.chars().take(20).collect();
        return Err(format!("this link is of another map (`{server}`), not OpenStreetMap's: only OpenStreetMap is fetched"));
    }
    let map = hash.split('&').find_map(|h| view(h.strip_prefix("map=").unwrap_or(h)));
    let marker = || Some((pair(asked("mlat")?, asked("mlon")?)?, asked("zoom").and_then(|z| z.parse().ok())));
    let edited = || {
        let edit = asked("edit")?;
        let id = edit.get(1..)?;
        match edit.get(..1)? {
            "w" => object("way", id),
            "r" => object("relation", id),
            _ => None,
        }
    };
    let on_site = || {
        let host = path.split("//").last()?.split('/').next()?.to_ascii_lowercase();
        if host != "openstreetmap.org" && !host.ends_with(".openstreetmap.org") {
            return None;
        }
        let words: Vec<&str> = path.split('/').collect();
        words.windows(2).find_map(|w| match w {
            [kind, id] => object(kind, id),
            _ => None,
        })
    };
    let (at, zoom) = map.or_else(marker).map_or((None, None), |(at, zoom)| (Some(at), zoom.filter(|z| (0.0..=30.0).contains(z))));
    let place = Place { at, zoom, object: edited().or_else(on_site) };
    if place.at.is_none() && place.object.is_none() {
        return Err("this link names no place: give one of openstreetmap.org (a building's, or the map's), of the OSM Simple 3D Editor, \
                    or a latitude and longitude"
            .into());
    }
    Ok(place)
}

/// The Overpass QL that asks where `o` is and what it is, with none of its geometry: a relation's own members too, as a building
/// relation holds other relations.
pub fn object_query(o: &Object) -> String {
    let Object { kind, id } = o;
    match *kind {
        "relation" => format!("[out:json][timeout:25];relation({id})->.a;(.a;relation(r.a););out tags bb;"),
        "node" => format!("[out:json][timeout:25];node({id});out;"),
        kind => format!("[out:json][timeout:25];{kind}({id});out tags bb;"),
    }
}

/// An object looked up.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The box round it, with some ten metres to spare.
    pub bbox: Bbox,
    /// Its `name`, or nothing.
    pub name: String,
    /// It is a building, or a part of one: what an import can bring in alone.
    pub building: bool,
}

/// Where `o` is, by the `reply` to its `object_query`.
pub fn found(o: &Object, reply: &str) -> Result<Found, String> {
    use serde_json::Value;
    let v: Value = serde_json::from_str(reply).map_err(|_| "the reply is not what was asked for".to_string())?;
    let all: Vec<&Value> = v["elements"].as_array().into_iter().flatten().take(2000).collect();
    let own = all.iter().find(|e| e["type"] == *o.kind && e["id"].as_u64() == Some(o.id));
    let own = own.ok_or_else(|| format!("OpenStreetMap has no {o}: it may have been deleted"))?;
    let (mut s, mut w, mut n, mut e) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for x in &all {
        let b = &x["bounds"];
        let corners = [(&b["minlat"], &b["minlon"]), (&b["maxlat"], &b["maxlon"]), (&x["lat"], &x["lon"])];
        for (lat, lon) in corners.into_iter().filter_map(|(lat, lon)| lat.as_f64().zip(lon.as_f64())) {
            (s, w, n, e) = (s.min(lat), w.min(lon), n.max(lat), e.max(lon));
        }
    }
    if s > n {
        return Err(format!("OpenStreetMap does not say where {o} is"));
    }
    let bbox = Bbox::new(s - ROUND, w - ROUND, n + ROUND, e + ROUND)?;
    let tag = |k: &str| own["tags"][k].as_str().filter(|v| !matches!(*v, "" | "no"));
    let name = tag("name").unwrap_or_default().chars().take(100).collect();
    Ok(Found { bbox, name, building: tag("building").is_some() || tag("building:part").is_some() || tag("type") == Some("building") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relation(id: u64) -> Option<Object> {
        Some(Object { kind: "relation", id })
    }

    #[test]
    fn links_of_openstreetmap_and_of_the_3d_editor_name_places_and_buildings() {
        let editor =
            "https://felispimeja.github.io/osm-simple3d-editor/?server=osm&edit=r21943115&level=1#19.35/38.0628453/-85.7037017/-39";
        assert_eq!(parse_place(editor), Ok(Place { at: Some((38.0628453, -85.7037017)), zoom: Some(19.35), object: relation(21943115) }));
        for (text, at, zoom, object) in [
            ("https://www.openstreetmap.org/#map=19/38.06285/-85.70370", Some((38.06285, -85.7037)), Some(19.0), None),
            ("https://www.openstreetmap.org/#map=5/-23.5/-46.6&layers=N", Some((-23.5, -46.6)), Some(5.0), None),
            ("https://www.openstreetmap.org/relation/17963272#map=19/55.8/37.6", Some((55.8, 37.6)), Some(19.0), relation(17963272)),
            (" openstreetmap.org/relation/5/history ", None, None, relation(5)),
            ("https://www.openstreetmap.org/way/80", None, None, Some(Object { kind: "way", id: 80 })),
            ("https://www.openstreetmap.org/node/7", None, None, Some(Object { kind: "node", id: 7 })),
            ("https://www.openstreetmap.org/?mlat=52.5&mlon=13.4#map=12/1/2", Some((1.0, 2.0)), Some(12.0), None),
            ("http://openstreetmap.org/?mlat=52.5&mlon=13.4&zoom=17", Some((52.5, 13.4)), Some(17.0), None),
            ("https://felispimeja.github.io/osm-simple3d-editor/?edit=w12", None, None, Some(Object { kind: "way", id: 12 })),
            ("geo:52.5,13.4;u=35?z=18", Some((52.5, 13.4)), Some(18.0), None),
            ("relation/9", None, None, relation(9)),
            ("52.5200, 13.4050", Some((52.52, 13.405)), None, None),
        ] {
            assert_eq!(parse_place(text), Ok(Place { at, zoom, object }), "{text}");
        }
    }

    #[test]
    fn what_names_no_place_is_refused_saying_what_to_give() {
        for (text, why) in [
            ("https://example.org/", "names no place"),
            ("https://example.org/way/80", "names no place"),
            ("https://evil-openstreetmap.org/way/80", "names no place"),
            ("https://www.openstreetmap.org/way/0", "names no place"),
            ("https://www.openstreetmap.org/#map=19/95/200", "names no place"),
            ("https://www.openstreetmap.org/#map=1e999/nan/inf", "names no place"),
            ("https://x.github.io/?server=ohm&edit=w5#19/1/2", "another map (`ohm`)"),
            ("https://x.github.io/?edit=é5", "names no place"),
            ("geo:abc", "no place"),
            ("somewhere", "two numbers"),
            ("", "latitude"),
        ] {
            let said = parse_place(text).expect_err(text);
            assert!(said.contains(why), "{text}: {said}");
        }
        assert!(parse_place(&"https://".repeat(1000)).is_err());
    }

    #[test]
    fn an_object_looked_up_has_a_box_round_all_of_it() {
        let o = Object { kind: "relation", id: 5 };
        assert!(object_query(&o).contains("relation(5)"));
        let reply = r#"{"elements":[{"type":"relation","id":5,"tags":{"type":"building","name":"Mall"}},
            {"type":"relation","id":6,"bounds":{"minlat":1,"minlon":2,"maxlat":1.5,"maxlon":2.5}},
            {"type":"relation","id":7,"bounds":{"minlat":1.2,"minlon":2.2,"maxlat":1.7,"maxlon":2.3}}]}"#;
        let f = found(&o, reply).unwrap();
        assert_eq!((f.name.as_str(), f.building), ("Mall", true));
        let near = |a: f64, b: f64| (a - b).abs() < 0.0002;
        assert!(near(f.bbox.south, 1.0) && near(f.bbox.west, 2.0) && near(f.bbox.north, 1.7) && near(f.bbox.east, 2.5), "{:?}", f.bbox);
        let node = Object { kind: "node", id: 7 };
        let f = found(&node, r#"{"elements":[{"type":"node","id":7,"lat":3,"lon":4,"tags":{"shop":"yes"}}]}"#).unwrap();
        assert!(!f.building && f.bbox.contains(4.0, 3.0));
        for (reply, why) in [
            (r#"{"elements":[]}"#, "no relation/5"),
            (r#"{"elements":[{"type":"relation","id":5}]}"#, "does not say where"),
            (r#"{"elements":[{"type":"relation","id":5,"bounds":{"minlat":-1e300,"minlon":0,"maxlat":1,"maxlon":1}}]}"#, ""),
            ("<html>", "not what was asked"),
            ("[]", "no relation/5"),
        ] {
            assert!(found(&o, reply).expect_err(reply).contains(why), "{reply}");
        }
    }

    #[test]
    fn the_examples_are_places_the_map_goes_to() {
        for (name, link) in EXAMPLES {
            assert!(parse_place(link).is_ok(), "{name}");
        }
    }
}
