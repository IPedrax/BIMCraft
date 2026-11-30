//! Manage > Project Location > Map System (egui's `coordinates.rs`: the map tab and its `system_picker`): the projected coordinate system the
//! active location's shared coordinates are a grid of, picked by a search of places and of EPSG's systems, and the Survey Point placed by
//! latitude and longitude. All of it is the `location` command's: a map system is its `crs`, a place by latitude and longitude its
//! `latitude` and `longitude`. egui's world map and dial are drawn; here the latitude and longitude are typed.

use bimcraft_core::crs::{self, Info};
use bimcraft_core::model::Model;
use bimcraft_core::places::{self, Place};
use rune::TextEdit;
use serde_json::json;

use super::{Cell, Discipline, Foot, Host, Outcome, Section, typed};
use crate::lang::{t, tf};

/// How many systems a search lists.
const FOUND: usize = 40;
/// How many places a search lists, each with its systems.
const PLACES: usize = 6;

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
    said: Option<String>,
    error: Option<String>,
}

impl MapSystem {
    pub fn open(m: &Model) -> MapSystem {
        let edits = [TextEdit::new(""), TextEdit::new(""), TextEdit::new("")];
        MapSystem {
            location: m.coordinates.active.clone(),
            now: m.site().map(),
            edits,
            listed: Vec::new(),
            searched: false,
            said: None,
            error: None,
        }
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
        let mut sections = vec![Section::new(t("Map system"), vec![current])];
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
        sections.push(Section::new(t("Place by latitude and longitude"), vec![note, place]));
        sections
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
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
                }
            }
            "clear" => {
                self.locate(json!({"crs": ""}), host);
            }
            "place" => match (self.degrees(1, &t("Latitude")), self.degrees(2, &t("Longitude"))) {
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
}
