//! Manage > Project Location > Map System (egui's `coordinates.rs`: the map tab and its `system_picker`): the projected coordinate system the
//! active location's shared coordinates are a grid of, picked by a search of places and of EPSG's systems, and the Survey Point placed by
//! latitude and longitude. All of it is the `location` command's: a map system is its `crs`, a place by latitude and longitude its
//! `latitude` and `longitude`. The dial of project north and true north, and the offline world map (dragged to pan, scrolled to zoom, a
//! click puts its latitude and longitude in the boxes, each location a pin) are drawn cells (`Cell::Canvas`, `mapdraw.rs`), as egui's are.

use bimcraft_core::crs::{self, Info};
use bimcraft_core::model::Model;
use bimcraft_core::places::{self, Kind as PlaceKind, Place};
use rune::TextEdit;
use serde_json::json;

use super::mapdraw::{self, Pin, View};
use super::{Cell, Discipline, Foot, Gesture, Host, Outcome, Section, typed};
use crate::lang::{t, tf};

/// How many systems a search lists.
const FOUND: usize = 40;
/// How many places a search lists, each with its systems.
const PLACES: usize = 6;
/// The map's size and the dial's, points.
const MAP: (f32, f32) = (560.0, 300.0);
const DIAL: f32 = 76.0;
/// The most a pointer may travel and still have pressed rather than dragged, points.
const CLICK: f32 = 3.0;

/// A system the search listed: under the place that offers it, or alone.
struct Listed {
    info: Info,
    place: Option<Place>,
    /// The first of a place's systems is the one to pick.
    first: bool,
}

pub struct MapSystem {
    /// The active location and its map system as the project has them.
    location: String,
    now: Option<Info>,
    /// What is typed: the search, the latitude and the longitude.
    edits: [TextEdit; 3],
    /// What the last search found: the systems of the places first, then the systems alone.
    listed: Vec<Listed>,
    searched: bool,
    /// Where the map looks, the longitude and latitude it was looking at when the press now dragging it began, and the locations on it.
    view: View,
    grab: Option<(f32, f32)>,
    pins: Vec<Pin>,
    /// The degrees from project north to true north, clockwise.
    angle: f64,
    said: Option<String>,
    error: Option<String>,
}

/// The locations of the project as pins on the map of the active one's map system: none without a map system.
fn pins_of(m: &Model) -> Vec<Pin> {
    let Some(code) = m.site().map().map(|i| i.code) else { return Vec::new() };
    let survey = m.coordinates.survey;
    m.coordinates
        .names()
        .into_iter()
        .filter_map(|name| {
            let at = m.site_named(name)?.location(survey);
            let (lon, lat) = crs::to_wgs84(code, at.east, at.north).ok()?;
            Some(Pin { at: (lon as f32, lat as f32), active: name == m.coordinates.active })
        })
        .collect()
}

impl MapSystem {
    pub fn open(m: &Model) -> MapSystem {
        let edits = [TextEdit::new(""), TextEdit::new(""), TextEdit::new("")];
        let (now, pins) = (m.site().map(), pins_of(m));
        // Fitted to the world, or to a continent round the active location once there is a map system.
        let at = pins.iter().find(|p| p.active).map_or((0.0, 0.0), |p| p.at);
        let zoom = if now.is_some() { MAP.0 / 60.0 } else { View::fit(MAP) };
        MapSystem {
            location: m.coordinates.active.clone(),
            now,
            edits,
            listed: Vec::new(),
            searched: false,
            view: View { at, zoom, size: MAP },
            grab: None,
            pins,
            angle: m.site().rotation,
            said: None,
            error: None,
        }
    }

    /// The latitude and longitude typed, as the map's cross (longitude first): none unless both are numbers.
    fn typed_at(&self) -> Option<(f32, f32)> {
        let (lat, lon) = (self.degrees(1, "").ok()?, self.degrees(2, "").ok()?);
        Some((lon as f32, lat as f32))
    }

    /// The map's middle moved to a place, a city close and a country wide.
    fn go_to(&mut self, p: &Place) {
        let width = if p.kind == PlaceKind::City { 8.0 } else { 40.0 };
        let zoom = (MAP.0 / width).clamp(View::fit(MAP), View::fit(MAP) * mapdraw::ZOOM_IN);
        self.view = View { at: (p.lon as f32, p.lat as f32), zoom, size: MAP };
    }

    /// The search typed, asked of EPSG's systems and of the places: a word too short to mean anything finds nothing.
    fn search(&mut self) {
        let text = typed(&self.edits[0]).trim().to_string();
        let short = text.chars().count() < 2 && text.parse::<u32>().is_err();
        self.listed.clear();
        if !short {
            for p in places::find(&text, PLACES) {
                for (k, s) in places::systems(&p).into_iter().enumerate() {
                    self.listed.push(Listed { info: s.info, place: Some(p.clone()), first: k == 0 });
                }
            }
            self.listed.extend(crs::search(&text, FOUND).into_iter().map(|info| Listed { info, place: None, first: false }));
        }
        self.searched = true;
    }

    /// `params` asked of `location` for the active one; the map system is read again from the project.
    fn locate(&mut self, mut params: serde_json::Value, host: &mut dyn Host) -> bool {
        params["name"] = json!(self.location);
        match host.execute("location", &params) {
            Ok(_) => {
                self.now = host.model().site().map();
                self.pins = pins_of(host.model());
                self.angle = host.model().site().rotation;
                (self.said, self.error) = (Some(t("Applied").to_string()), None);
                true
            }
            Err(why) => {
                (self.said, self.error) = (None, Some(crate::forms::cut(&why, 2_000)));
                false
            }
        }
    }

    /// A box read as degrees: why it is none.
    fn degrees(&self, i: usize, name: &str) -> Result<f64, String> {
        let text = typed(&self.edits[i]);
        match text.trim().replace(',', ".").parse::<f64>() {
            Ok(x) if x.is_finite() => Ok(x),
            _ => Err(format!("{name}: {}", tf("{} is not a number", &[text.trim()]))),
        }
    }

    /// A system's line: its code, name and unit.
    fn line(i: &Info) -> String {
        format!("EPSG:{} {}, {}", i.code, i.name, i.unit)
    }
}

impl Discipline for MapSystem {
    fn title(&self) -> String {
        t("Map System").to_string()
    }

    fn about(&self) -> String {
        t("The projected coordinate system the shared coordinates are a grid of: a UTM zone, a State Plane zone, a national grid. It shows them in its unit, and takes them to latitude and longitude for the map and the sun.")
            .to_string()
    }

    fn width(&self) -> f32 {
        700.0
    }

    fn sections(&self) -> Vec<Section> {
        let now = match &self.now {
            Some(i) => Self::line(i),
            None => t("None: shared coordinates in metres, and no latitude or longitude. Choose one…").to_string(),
        };
        let current = vec![Cell::text(now, 520.0), Cell::button("clear", 0, t("Clear"), self.now.is_some())];
        let north = tf("True north is {}° from project north, clockwise", &[&format!("{:.3}", self.angle)]);
        let dial = vec![Cell::canvas(0, DIAL, DIAL, north.clone(), false), Cell::text(north, 420.0)];
        let mut sections = vec![Section::new(t("Map system"), vec![dial, current])];
        let find = vec![
            Cell::field(
                0,
                t("Find a map system"),
                t("A city, a country, an EPSG code or words of a name: São Paulo, Germany, 31983, UTM 23S"),
                520.0,
            ),
            Cell::button("search", 0, t("Search"), true),
        ];
        sections.push(Section::new("", vec![find]));
        if self.searched && self.listed.is_empty() {
            sections.push(Section::new("", vec![vec![Cell::text(t("No place, and no projected system of EPSG's, matches."), 600.0)]]));
        }
        let mut under: Option<String> = None;
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut flush = |title: &Option<String>, rows: &mut Vec<Vec<Cell>>| {
            if !rows.is_empty() {
                sections.push(Section::new(title.clone().unwrap_or_else(|| t("Systems").to_string()), std::mem::take(rows)));
            }
        };
        for (i, l) in self.listed.iter().enumerate() {
            let place = l.place.as_ref().map(Place::label);
            if place != under {
                flush(&under, &mut rows);
                under = place;
            }
            let tag = if l.first { format!(" ({})", t("Recommended")) } else { String::new() };
            let on = self.now.as_ref().is_none_or(|n| n.code != l.info.code);
            rows.push(vec![Cell::button("pick", i, format!("{}{tag}", Self::line(&l.info)), on)]);
        }
        flush(&under, &mut rows);
        let place = vec![
            Cell::text(t("Latitude"), 80.0),
            Cell::field(1, t("Latitude"), "", 130.0),
            Cell::text(t("Longitude"), 80.0),
            Cell::field(2, t("Longitude"), "", 130.0),
            Cell::button("place", 0, t("Place"), self.now.is_some()),
        ];
        let note = vec![Cell::text(
            t("Where the Survey Point is on the globe, in WGS84 degrees: the active location's east and north are worked out from it."),
            600.0,
        )];
        let map = vec![Cell::canvas(1, MAP.0, MAP.1, t("World map"), true)];
        sections.push(Section::new(t("Place by latitude and longitude"), vec![note, map, place]));
        sections
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn drawing(&self, id: usize, dark: bool) -> Option<rune::Shape> {
        match id {
            0 => Some(mapdraw::dial(self.angle, DIAL, dark)),
            1 => Some(mapdraw::world_map(&self.view, &self.pins, self.typed_at(), dark)),
            _ => None,
        }
    }

    /// The dial changes with the angle, the map with where it looks, its pins and the degrees typed.
    fn stamp(&self, id: usize) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let (at, zoom) = (self.view.at, self.view.zoom);
        let pins: Vec<(u32, u32, bool)> = self.pins.iter().map(|p| (p.at.0.to_bits(), p.at.1.to_bits(), p.active)).collect();
        (id, self.angle.to_bits(), at.0.to_bits(), at.1.to_bits(), zoom.to_bits(), pins, typed(&self.edits[1]), typed(&self.edits[2]))
            .hash(&mut h);
        h.finish()
    }

    /// The map dragged to pan, scrolled to zoom about the cursor, and pressed to put the latitude and longitude there, for Place.
    fn gesture(&mut self, id: usize, gesture: Gesture, _host: &mut dyn Host) {
        if id != 1 {
            return;
        }
        match gesture {
            Gesture::Down { .. } => self.grab = Some(self.view.at),
            Gesture::Move { dx, dy, .. } => {
                if let Some(from) = self.grab {
                    self.view = self.view.panned(from, dx, dy);
                }
            }
            Gesture::Up { x, y, dx, dy, cancelled } => {
                let from = self.grab.take();
                if cancelled {
                    if let Some(from) = from {
                        self.view = View { at: from, ..self.view };
                    }
                } else if dx.abs() < CLICK && dy.abs() < CLICK && x.is_finite() && y.is_finite() {
                    let (lon, lat) = self.view.from_px(x, y);
                    self.edits[1] = TextEdit::new(format!("{:.6}", lat.clamp(-90.0, 90.0)));
                    self.edits[2] = TextEdit::new(format!("{:.6}", lon.clamp(-180.0, 180.0)));
                }
            }
            Gesture::Wheel { x, y, dy } => self.view = self.view.zoomed(x, y, dy.exp()),
        }
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        (self.said, self.error) = (None, None);
        match action {
            "search" => self.search(),
            "pick" => {
                let Some(l) = self.listed.get(arg) else { return Outcome::Keep };
                let (code, place) = (l.info.code, l.place.clone());
                if self.locate(json!({"crs": format!("EPSG:{code}")}), host)
                    && let Some(p) = place
                {
                    // The place is where to Place by; the Survey Point itself waits for Place: a city's middle is rarely the site.
                    self.edits[1] = TextEdit::new(format!("{}", p.lat));
                    self.edits[2] = TextEdit::new(format!("{}", p.lon));
                    self.go_to(&p);
                }
            }
            "clear" => {
                self.locate(json!({"crs": ""}), host);
            }
            "place" => match (self.degrees(1, t("Latitude")), self.degrees(2, t("Longitude"))) {
                (Ok(latitude), Ok(longitude)) => {
                    self.locate(json!({"latitude": latitude, "longitude": longitude}), host);
                }
                (Err(why), _) | (_, Err(why)) => self.error = Some(why),
            },
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("close", t("Close"), true)]
    }

    fn notes(&self) -> Vec<String> {
        self.said.iter().cloned().collect()
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;

    #[test]
    fn a_search_lists_systems_and_one_picked_is_the_active_locations_map_system() {
        let mut app = App::sample();
        let mut d = MapSystem::open(&app.session.model);
        assert!(d.now.is_none() && !d.location.is_empty());
        d.press("search", 0, &mut app);
        assert!(d.listed.is_empty() && d.searched, "nothing typed finds nothing");
        d.edit_mut(0).expect("the search box").text = "31983".to_string();
        d.press("search", 0, &mut app);
        let at = d.listed.iter().position(|l| l.info.code == 31983 && l.place.is_none()).expect("EPSG:31983 is found by its code");
        d.press("pick", at, &mut app);
        assert!(d.error().is_none(), "{:?}", d.error());
        assert_eq!(app.session.model.site().map().map(|i| i.code), Some(31983));
        assert_eq!(d.now.as_ref().map(|i| i.code), Some(31983), "the dialog follows the project");
        assert!(
            d.sections().iter().any(|s| s.rows.iter().flatten().any(|c| matches!(c, Cell::Button { action: "pick", on: false, .. }))),
            "the one in force is not offered again"
        );
        d.press("pick", 999, &mut app);
        assert!(d.error().is_none(), "a row that is not there does nothing");
        assert!(app.undo() && app.session.model.site().map().is_none(), "one undo step");
        app.redo();
        d.press("clear", 0, &mut app);
        assert!(d.error().is_none() && d.now.is_none() && app.session.model.site().map().is_none(), "{:?}", d.error());
    }

    #[test]
    fn a_place_is_a_heading_over_its_systems_and_latitude_and_longitude_place_the_survey_point() {
        let mut app = App::sample();
        let mut d = MapSystem::open(&app.session.model);
        d.edit_mut(0).expect("the search box").text = "Germany".to_string();
        d.press("search", 0, &mut app);
        let at = d.listed.iter().position(|l| l.place.is_some()).expect("Germany is a place with systems");
        assert!(d.listed[at].first, "the first of a place's systems is the one to pick");
        assert!(
            d.sections().iter().any(|s| !s.title.is_empty() && s.title != t("Systems") && s.title != t("Map system")),
            "a place heads its systems"
        );
        // Latitude and longitude need a map system to reach the grid through.
        d.edit_mut(1).expect("latitude").text = "52.52".to_string();
        d.edit_mut(2).expect("longitude").text = "13.405".to_string();
        d.press("place", 0, &mut app);
        assert!(d.error().is_some(), "no map system, no place");
        d.press("pick", at, &mut app);
        assert!(d.error().is_none(), "{:?}", d.error());
        let (lat, lon) = (typed(&d.edits[1]), typed(&d.edits[2]));
        assert!(lat.parse::<f64>().is_ok() && lon.parse::<f64>().is_ok(), "the place's own degrees are typed in: {lat} {lon}");
        let survey = app.session.model.coordinates.survey;
        let before = app.session.model.site().location(survey);
        d.edit_mut(1).expect("latitude").text = "52.52".to_string();
        d.edit_mut(2).expect("longitude").text = "13.405".to_string();
        d.press("place", 0, &mut app);
        assert!(d.error().is_none(), "{:?}", d.error());
        assert!(app.session.model.site().location(survey) != before, "the Survey Point moved to where the degrees are");
        d.edit_mut(1).expect("latitude").text = "north".to_string();
        d.press("place", 0, &mut app);
        assert!(d.error().is_some_and(|e| e.starts_with("Latitude")), "{:?}", d.error());
    }

    #[test]
    fn the_dialog_is_found_by_name_and_opens_on_the_active_location() {
        let mut app = App::sample();
        assert!(crate::finder::find("map system", &[]).iter().any(|h| h.found == crate::finder::Found::Discipline(Kind::MapSystem)));
        assert!(app.open_discipline(Kind::MapSystem));
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.title() == t("Map System") && o.dialog.error().is_none()));
    }

    #[test]
    fn the_dial_follows_true_north_and_the_map_is_panned_zoomed_and_pressed_to_put_the_degrees_in_the_boxes() {
        let mut app = App::sample();
        let active = app.session.model.coordinates.active.clone();
        let turned = app.session.execute("location", &json!({"name": active, "angle": 30}));
        assert!(turned.is_ok(), "{turned:?}");
        let mut d = MapSystem::open(&app.session.model);
        assert!((d.angle - 30.0).abs() < 1e-9, "the dial reads the project's rotation: {}", d.angle);
        assert!(d.sections().iter().any(|s| s.rows.iter().flatten().any(|c| matches!(c, Cell::Canvas { id: 0, live: false, .. }))));
        assert!(d.sections().iter().any(|s| s.rows.iter().flatten().any(|c| matches!(c, Cell::Canvas { id: 1, live: true, .. }))));
        assert!(d.drawing(0, true).is_some() && d.drawing(1, false).is_some() && d.drawing(2, false).is_none());

        let before = d.stamp(1);
        d.gesture(1, Gesture::Wheel { x: 400.0, y: 80.0, dy: 0.5 }, &mut app);
        assert!(d.view.zoom > View::fit(MAP), "a notch in zooms in");
        assert_ne!(d.stamp(1), before, "the picture is made again when the map moved");
        let at = d.view.at;
        d.gesture(1, Gesture::Down { x: 100.0, y: 100.0 }, &mut app);
        d.gesture(1, Gesture::Move { x: 150.0, y: 100.0, dx: 50.0, dy: 0.0 }, &mut app);
        assert!(d.view.at.0 < at.0, "dragged right shows what is west");
        d.gesture(1, Gesture::Up { x: 150.0, y: 100.0, dx: 50.0, dy: 0.0, cancelled: false }, &mut app);
        assert!(d.edits[1].text.is_empty(), "a drag is no press");
        d.gesture(1, Gesture::Down { x: 100.0, y: 100.0 }, &mut app);
        d.gesture(1, Gesture::Move { x: 130.0, y: 100.0, dx: 30.0, dy: 0.0 }, &mut app);
        d.gesture(1, Gesture::Up { x: 130.0, y: 100.0, dx: 30.0, dy: 0.0, cancelled: true }, &mut app);
        assert!((d.view.at.0 - at.0).abs() > 0.0 && d.grab.is_none(), "a drag that was cancelled puts the map back where the press began");

        d.gesture(1, Gesture::Down { x: 280.0, y: 150.0 }, &mut app);
        d.gesture(1, Gesture::Up { x: 280.0, y: 150.0, dx: 0.0, dy: 0.0, cancelled: false }, &mut app);
        let (lat, lon) = (d.degrees(1, "").expect("a latitude"), d.degrees(2, "").expect("a longitude"));
        assert!(
            (lat - f64::from(d.view.at.1)).abs() < 1e-4 && (lon - f64::from(d.view.at.0)).abs() < 1e-4,
            "a press at the middle is where the map looks"
        );
        assert!(d.typed_at().is_some(), "and is the cross on the map");
        d.gesture(0, Gesture::Wheel { x: 1.0, y: 1.0, dy: 1.0 }, &mut app);
        d.gesture(9, Gesture::Down { x: 1.0, y: 1.0 }, &mut app);
    }

    #[test]
    fn a_place_picked_takes_the_map_to_it_and_a_location_is_a_pin() {
        let mut app = App::sample();
        let mut d = MapSystem::open(&app.session.model);
        assert!(d.pins.is_empty(), "no map system, no pins");
        d.edit_mut(0).expect("the search box").text = "Germany".to_string();
        d.press("search", 0, &mut app);
        let at = d.listed.iter().position(|l| l.place.is_some()).expect("Germany is a place with systems");
        d.press("pick", at, &mut app);
        assert!(d.error().is_none(), "{:?}", d.error());
        assert!(d.view.zoom > View::fit(MAP), "a country, close enough to see");
        let germany = d.listed[at].place.clone().expect("the place");
        assert!((d.view.at.0 - germany.lon as f32).abs() < 1e-4 && (d.view.at.1 - germany.lat as f32).abs() < 1e-4);
        d.press("place", 0, &mut app);
        assert!(d.error().is_none(), "{:?}", d.error());
        assert_eq!(d.pins.len(), 1, "the project's location is on the map");
        assert!(d.pins[0].active);
    }
}
