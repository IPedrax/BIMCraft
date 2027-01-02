//! The Site tab's context tools, driven as a user drives them: the fetch of OpenStreetMap's buildings runs on a thread of its own
//! over a fake fetcher (no test reaches the network) and comes out of the same command, round the place Manage > Location gave the
//! site; Build Shell works on the selection.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bimcraft_core::geo::{Bbox, GeoSource, Reply};
use egui_kittest::kittest::NodeT;

use super::*;

const HOME: (f64, f64) = (-46.6333, -23.5505);

/// A fetcher that answers from what it holds, after `delay`, and notes what it was asked.
struct Fake {
    osm: String,
    delay: Duration,
    fail: Option<String>,
    asked: Mutex<usize>,
    /// The map tiles asked for, in order, and whether there are none.
    tiles: Mutex<Vec<(u8, u32, u32)>>,
    no_tiles: bool,
}

impl Fake {
    fn new() -> Fake {
        Fake { osm: overpass_reply(), delay: Duration::ZERO, fail: None, asked: Mutex::new(0), tiles: Mutex::default(), no_tiles: false }
    }
}

impl GeoSource for Fake {
    fn overpass(&self, _: &Bbox, _: &str) -> Result<Reply, String> {
        *self.asked.lock().unwrap() += 1;
        std::thread::sleep(self.delay);
        match &self.fail {
            Some(why) => Err(why.clone()),
            None => Ok(Reply { text: self.osm.clone(), cached: false }),
        }
    }

    fn tile(&self, zoom: u8, x: u32, y: u32) -> Result<bimcraft_core::geo::Tile, String> {
        self.tiles.lock().unwrap().push((zoom, x, y));
        if self.no_tiles {
            return Err("no map tiles here".into());
        }
        let rgba = [(x % 256) as u8, (y % 256) as u8, 90, 255].repeat(256 * 256);
        Ok(bimcraft_core::geo::Tile { rgba, side: 256, cached: false })
    }

    /// A hill: 60 m over the ground round it, its top at the middle of the tile, 700 m over the sea.
    fn heights(&self, _: u8, _: u32, _: u32) -> Result<bimcraft_core::geo::HeightTile, String> {
        *self.asked.lock().unwrap() += 1;
        std::thread::sleep(self.delay);
        if let Some(why) = &self.fail {
            return Err(why.clone());
        }
        let side = bimcraft_core::geo::HEIGHT_TILE_SIDE;
        let far = |v: u32| (f64::from(v) - 128.0) / 60.0;
        let metres = (0..side * side).map(|i| (640.0 + 60.0 * (-far(i % side).powi(2) - far(i / side).powi(2)).exp()) as f32).collect();
        Ok(bimcraft_core::geo::HeightTile { metres, side, cached: false })
    }

    fn attribution(&self, what: &str) -> String {
        match what {
            "osm" => "Data (c) OpenStreetMap contributors (ODbL)".into(),
            other => format!("Credit: {other}"),
        }
    }
}

fn square(east: f64, north: f64, size: f64) -> String {
    let (lon, lat) = (HOME.0 + east, HOME.1 + north);
    let (dx, dy) = (size * 0.000_01, size * 0.000_009);
    let at = |x: f64, y: f64| format!(r#"{{"lat":{y},"lon":{x}}}"#);
    [at(lon, lat), at(lon + dx, lat), at(lon + dx, lat + dy), at(lon, lat + dy), at(lon, lat)].join(",")
}

fn overpass_reply() -> String {
    let way = |id: u32, east: f64, north: f64, tags: &str| {
        format!(r#"{{"type":"way","id":{id},"geometry":[{}],"tags":{{{tags}}}}}"#, square(east, north, 20.0))
    };
    // The house's main door, on the middle of its south wall.
    let door = format!(r#"{{"type":"node","id":9,"lat":{},"lon":{},"tags":{{"entrance":"main"}}}}"#, HOME.1, HOME.0 + 0.0001);
    format!(
        r#"{{"version":0.6,"elements":[{},{},{door}]}}"#,
        way(1, 0.0, 0.0, r#""building":"house","height":"12""#),
        way(2, 0.0003, 0.0002, r#""building":"yes","building:levels":"3""#)
    )
}

/// The window over the box's project, placed at `HOME` and given `fake`.
fn located(fake: Arc<Fake>) -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    let name = h.state().session.model.coordinates.active.clone();
    let crs = format!("EPSG:{}", bimcraft_core::geo::utm_epsg(HOME.0, HOME.1));
    h.state_mut().session.execute("location", &json!({"name": name, "crs": crs, "latitude": HOME.1, "longitude": HOME.0})).unwrap();
    h.state_mut().session.geo = Some(fake);
    h.run();
    h
}

fn count(h: &Harness<BimApp>, category: &str) -> usize {
    h.state().session.model.elements.values().filter(|e| e.category() == category).count()
}

/// Steps frames until the fetch is over (its thread has answered and the command has run), or fails.
fn until_fetched(h: &mut Harness<BimApp>) {
    let start = Instant::now();
    while h.state().fetching() {
        assert!(start.elapsed() < Duration::from_secs(20), "the fetch never ended");
        std::thread::sleep(Duration::from_millis(5));
        // A spinner keeps asking for frames: `run` would never settle.
        h.step();
    }
    h.run();
}

/// Presses Fetch, and lets one frame go by: the thread has been started.
fn fetch(h: &mut Harness<BimApp>) {
    h.get_by_label("Fetch").click();
    h.step();
    h.step();
}

/// The Overpass query a box shows, whole (its label).
fn query_shown(h: &Harness<BimApp>) -> String {
    let n = h.get_by_label_contains("[out:json]");
    n.accesskit_node().label().or_else(|| n.accesskit_node().value()).unwrap_or_default().to_string()
}

#[test]
fn the_site_tab_has_the_ground_and_the_context_and_massing_keeps_the_masses() {
    let mut h = app(BOX);
    press(&mut h, "Site");
    for label in [
        "Toposolid",
        "Create from Import",
        "Property Line",
        "Sub-Divide",
        "Simplify Surface",
        "Label Contours",
        "Import from OpenStreetMap",
        "Build Shell",
    ] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    press(&mut h, "Massing");
    assert!(h.query_by_label("Mass").is_some());
    for label in ["Property Line", "Import from OpenStreetMap", "Build Shell", "Indoor Plans"] {
        assert!(h.query_by_label(label).is_none(), "{label} moved to the Site tab");
    }
    // Location stays on Manage.
    press(&mut h, "Manage");
    // Its button, its panel's name, or both, as the window has room.
    assert!(h.query_all_by_label_contains("Location").next().is_some());
}

/// The area box of Import from OpenStreetMap on a box of degrees, and its map open.
fn area_map(fake: Arc<Fake>) -> Harness<'static, BimApp> {
    let mut h = located(fake);
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    pick(&mut h, Role::RadioButton, "A box of degrees");
    press(&mut h, "Pick on Map…");
    h
}

#[test]
fn the_map_asks_for_the_tiles_it_shows_once_each_and_opens_at_the_sites_place() {
    let fake = Arc::new(Fake::new());
    let mut h = area_map(fake.clone());
    until_tiles(&mut h);
    // The tiles come on worker threads: the first one being ready says nothing of the others, so wait until the fake has
    // been asked for every tile the map asked for before counting them.
    let start = Instant::now();
    while fake.tiles.lock().unwrap().len() < h.state().map().unwrap().asked() {
        assert!(start.elapsed() < Duration::from_secs(20), "the fake was never asked for every tile");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    let m = h.state().map().unwrap();
    let asked = fake.tiles.lock().unwrap().clone();
    assert!(!asked.is_empty() && asked.len() <= 40, "{}", asked.len());
    assert!(asked.iter().all(|(z, _, _)| *z == 15), "the zoom it opens at: {asked:?}");
    let mut once = asked.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), asked.len(), "no tile twice");
    assert_eq!(m.asked(), asked.len());
    let v = m.view();
    assert!((v.lon - HOME.0).abs() < 1e-6 && (v.lat - HOME.1).abs() < 1e-6, "at the site's place: {v:?}");
}

#[test]
fn go_to_takes_a_pair_pasted_from_a_map_and_says_when_it_is_not_one() {
    let mut h = area_map(Arc::new(Fake::new()));
    type_into(&mut h, "Go to", "52.5200, 13.4050");
    press(&mut h, "Go");
    let v = h.state().map().unwrap().view();
    assert!((v.lon - 13.405).abs() < 1e-9 && (v.lat - 52.52).abs() < 1e-9 && v.zoom >= 14.0, "{v:?}");
    type_into(&mut h, "Go to", "somewhere");
    press(&mut h, "Go");
    assert!(h.query_by_label_contains("two numbers").is_some());
    assert_eq!(h.state().map().unwrap().view().lon, v.lon, "the map stays");
}

#[test]
fn a_buildings_link_picks_it_and_it_alone_is_imported() {
    /// Answers a look-up with where the first building is, and anything else as the other fake does.
    struct Finds(Fake);
    impl GeoSource for Finds {
        fn overpass(&self, b: &Bbox, query: &str) -> Result<Reply, String> {
            let (s, w, n, e) = (HOME.1 - 0.001, HOME.0 - 0.001, HOME.1 + 0.001, HOME.0 + 0.001);
            if query.contains("way(1)") {
                let bounds = format!(r#"{{"minlat":{s},"minlon":{w},"maxlat":{n},"maxlon":{e}}}"#);
                let text =
                    format!(r#"{{"elements":[{{"type":"way","id":1,"bounds":{bounds},"tags":{{"building":"yes","name":"Casa"}}}}]}}"#);
                return Ok(Reply { text, cached: false });
            }
            if query.contains("way(404)") {
                return Ok(Reply { text: r#"{"elements":[]}"#.into(), cached: false });
            }
            self.0.overpass(b, query)
        }

        fn attribution(&self, what: &str) -> String {
            self.0.attribution(what)
        }
    }
    let settle = |h: &mut Harness<BimApp>, done: &dyn Fn(&Harness<BimApp>) -> bool| {
        let start = Instant::now();
        while !done(h) {
            assert!(start.elapsed() < Duration::from_secs(20), "nothing came");
            std::thread::sleep(Duration::from_millis(5));
            h.step();
        }
        h.run();
    };
    let mut h = located(Arc::new(Fake::new()));
    h.state_mut().session.geo = Some(Arc::new(Finds(Fake::new())));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    pick(&mut h, Role::RadioButton, "A box of degrees");
    press(&mut h, "Pick on Map…");
    type_into(&mut h, "Go to", "https://www.openstreetmap.org/way/404");
    press(&mut h, "Go");
    settle(&mut h, &|h| h.query_by_label_contains("no way/404").is_some());
    type_into(&mut h, "Go to", "https://www.openstreetmap.org/way/1");
    press(&mut h, "Go");
    settle(&mut h, &|h| h.state().map().unwrap().area().is_some());
    // The example places are one click away.
    assert!(h.query_by_label("Examples").is_some());
    press(&mut h, "Use This Box");
    assert!(h.query_by_label_contains("Only this building: way/1, Casa").is_some());
    fetch(&mut h);
    until_fetched(&mut h);
    assert_eq!(count(&h, "mass"), 1, "and not its neighbour");
}

#[test]
fn with_no_fetcher_or_no_tiles_the_map_is_lines_and_the_box_can_still_be_drawn() {
    // No fetcher at all: a project placed, with nothing to fetch with.
    let mut h = app(BOX);
    let name = h.state().session.model.coordinates.active.clone();
    h.state_mut()
        .session
        .execute("location", &json!({"name": name, "crs": "EPSG:32723", "latitude": HOME.1, "longitude": HOME.0}))
        .unwrap();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    pick(&mut h, Role::RadioButton, "A box of degrees");
    press(&mut h, "Pick on Map…");
    assert_eq!((h.state().map().unwrap().asked(), h.state().map().unwrap().ready()), (0, 0));
    assert!(h.query_by_label_contains("can still be drawn").is_some(), "the map says it has no picture");
    let m = h.state().map().unwrap();
    let v = m.view();
    let (a, b) = (m.screen_of(v.lon, v.lat).unwrap() + vec2(-60.0, -40.0), m.screen_of(v.lon, v.lat).unwrap() + vec2(60.0, 40.0));
    drag_screen(&mut h, a, b, PointerButton::Primary);
    assert!(h.state().map().unwrap().area().is_some());
    assert!(!is_disabled(&h, Role::Button, "Use This Box"));
    // A fetcher that has no tiles: the reason is said and nothing breaks.
    let fake = Arc::new(Fake { no_tiles: true, ..Fake::new() });
    let mut h = area_map(fake);
    let start = Instant::now();
    while h.state().map().is_some_and(|m| m.asked() > 0) && h.query_by_label_contains("no map tiles here").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "the reason never came");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    assert_eq!(h.state().map().unwrap().ready(), 0);
    // Cancel is in both boxes; the map's is the one drawn last.
    h.get_all_by_label("Cancel").last().unwrap().click();
    h.run();
    assert!(h.state().map().is_none());
    assert!(h.query_by_label("Fetch").is_some(), "the area box is still there");
}

#[test]
fn import_from_openstreetmap_fetches_on_a_thread_and_makes_the_buildings_in_one_step() {
    let fake = Arc::new(Fake::new());
    let mut h = located(fake.clone());
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    until_fetched(&mut h);
    assert_eq!(count(&h, "mass"), 2);
    assert_eq!(*fake.asked.lock().unwrap(), 1, "the real fetcher was asked once, on the thread");
    assert!(h.query_by_label_contains("2 buildings made").is_some(), "the box says what it did");
    assert!(h.query_by_label_contains("OpenStreetMap contributors").is_some(), "and the credit the data is owed");
    // The fetcher is the session's own again, and the project one step back.
    assert!(h.state().session.geo.is_some());
    press(&mut h, "Close");
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    assert_eq!(count(&h, "mass"), 0);
}

#[test]
fn a_fetch_that_fails_says_why_in_the_box_and_changes_nothing() {
    let fake = Arc::new(Fake { fail: Some("the server is busy".into()), ..Fake::new() });
    let mut h = located(fake);
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    until_fetched(&mut h);
    assert!(h.query_by_label_contains("the server is busy").is_some(), "in the box, which is back");
    assert_eq!(count(&h, "mass"), 0);
    press(&mut h, "Cancel");
    assert!(h.query_by_label("Fetch").is_none());
}

#[test]
fn a_box_over_the_area_cap_cannot_be_fetched_and_without_a_place_is_refused() {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    type_into(&mut h, "Distance round the origin (m)", "20000");
    assert!(is_disabled(&h, Role::Button, "Fetch"), "Fetch is off over the cap");
    // No place on Earth: a box to draw on the map or type, never a distance round an origin there is not.
    let mut h = app(BOX);
    h.state_mut().session.geo = Some(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    assert!(is_disabled(&h, Role::Button, "Fetch"), "the box needs its degrees");
    assert!(h.query_by_label_contains("No site location is set").is_some());
    assert!(h.query_by_label_contains("no place on Earth yet").is_none(), "one thing said, not two");
    assert!(h.query_by_label("A distance round the project's origin").is_none());
    assert!(h.query_by_label("South (°)").is_some() && h.query_by_label("Pick on Map…").is_some());
}

#[test]
fn without_a_fetcher_the_box_says_so_and_fetches_nothing() {
    let mut h = app(BOX);
    let name = h.state().session.model.coordinates.active.clone();
    h.state_mut()
        .session
        .execute("location", &json!({"name": name, "crs": "EPSG:32723", "latitude": HOME.1, "longitude": HOME.0}))
        .unwrap();
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    assert!(h.query_by_label_contains("no network access").is_some());
    assert!(is_disabled(&h, Role::Button, "Fetch"));
}

#[test]
fn cancel_drops_what_the_fetch_brings() {
    let fake = Arc::new(Fake { delay: Duration::from_millis(300), ..Fake::new() });
    let mut h = located(fake.clone());
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    assert!(h.state().fetching());
    assert!(h.query_by_label_contains("Fetching buildings").is_some());
    h.get_by_label("Cancel").click();
    h.step();
    h.step();
    assert!(!h.state().fetching());
    // The thread finishes after; nothing is made from it.
    std::thread::sleep(Duration::from_millis(500));
    h.run();
    assert_eq!(count(&h, "mass"), 0);
}

#[test]
fn agents_wait_while_a_fetch_runs() {
    let fake = Arc::new(Fake { delay: Duration::from_millis(200), ..Fake::new() });
    let mut h = located(fake);
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    assert!(h.state().fetching(), "a fetch holds the window's keys and the agents' requests, as a Revit file does");
    until_fetched(&mut h);
    assert!(!h.state().fetching());
}

#[test]
fn the_import_box_shows_the_overpass_query_that_will_be_asked() {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    assert!(h.query_by_label_contains("[out:json]").is_some(), "the query is there before anything is fetched");
    // A building is its parts: the parts and the columns that hold a roof up are always in it.
    assert!(h.query_by_label_contains("building:part").is_some() && h.query_by_label_contains("man_made").is_some());
    assert!(h.query_by_label_contains("type\"=\"building").is_some());
    // And the area: 10 times the distance, a box 10 times as wide.
    let before = query_shown(&h);
    type_into(&mut h, "Distance round the origin (m)", "900");
    let after = query_shown(&h);
    assert_ne!(before, after, "it follows the area");
}

#[test]
fn what_was_fetched_with_is_said_when_it_is_done() {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    let shown = query_shown(&h);
    fetch(&mut h);
    until_fetched(&mut h);
    assert!(h.query_by_label("Query used").is_some());
    let said = query_shown(&h);
    assert_eq!(shown, said, "the query shown before is the one that was asked");
}

// ---- the map ----

/// Steps frames until the map has a picture of a tile, or fails.
fn until_tiles(h: &mut Harness<BimApp>) {
    let start = Instant::now();
    // Every tile asked for answered, not just the first: the map asks them all in one frame, and its two fetching
    // threads bring them one at a time.
    while h.state().map().is_none_or(|m| m.ready() == 0 || m.pending()) {
        assert!(start.elapsed() < Duration::from_secs(20), "not every tile came");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    h.run();
}

#[test]
fn dragging_moves_the_map_and_the_wheel_zooms_about_the_pointer() {
    let mut h = area_map(Arc::new(Fake::new()));
    pick(&mut h, Role::RadioButton, "Move map");
    let before = h.state().map().unwrap().view();
    let from = h.state().map().unwrap().canvas_centre();
    drag_screen(&mut h, from, from + vec2(120.0, 0.0), PointerButton::Primary);
    let after = h.state().map().unwrap().view();
    assert!(after.lon < before.lon, "dragged east, so what was west of the middle comes in: {} {}", before.lon, after.lon);
    assert!(h.state().map().unwrap().area().is_none(), "moving the map draws no box");
    // The wheel zooms in; the place under the pointer stays under it.
    let m = h.state().map().unwrap();
    let pointer = from + vec2(150.0, 60.0);
    let (lon, lat) = (m.view().lon, m.view().lat);
    let _ = (lon, lat);
    h.hover_at(pointer);
    h.run();
    let under = {
        let m = h.state().map().unwrap();
        let r = m.canvas_rect();
        m.view().from_screen(((pointer.x - r.min.x) as f64, (pointer.y - r.min.y) as f64), (r.width() as f64, r.height() as f64))
    };
    h.event(Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 240.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Unknown,
    });
    for _ in 0..8 {
        h.step();
    }
    let m = h.state().map().unwrap();
    assert!(m.view().zoom > after.zoom, "{} {}", m.view().zoom, after.zoom);
    let there = m.screen_of(under.0, under.1).unwrap();
    assert!((there - pointer).length() < 1.5, "the place under the pointer stays: {there:?} {pointer:?}");
}

#[test]
fn a_box_drawn_on_the_map_is_the_one_fetched_though_the_area_box_was_on_a_distance() {
    let fake = Arc::new(Fake::new());
    let mut h = located(fake.clone());
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    // The area box opens on "A distance round the project's origin": the box drawn takes its place.
    press(&mut h, "Pick on Map…");
    until_tiles(&mut h);
    let m = h.state().map().unwrap();
    let v = m.view();
    let (a, b) = (m.screen_of(v.lon, v.lat).unwrap() + vec2(-80.0, -60.0), m.screen_of(v.lon, v.lat).unwrap() + vec2(90.0, 70.0));
    drag_screen(&mut h, a, b, PointerButton::Primary);
    let drawn = h.state().map().unwrap().area().expect("a box");
    press(&mut h, "Use This Box");
    let shown = |h: &Harness<BimApp>, label: &str| h.get_by_role_and_label(Role::TextInput, label).value().unwrap_or_default();
    assert!((shown(&h, "South (°)").parse::<f64>().unwrap() - drawn.south).abs() < 1e-6, "the four degrees are the box's");
    fetch(&mut h);
    until_fetched(&mut h);
    let query = query_shown(&h);
    assert!(query.contains(&format!("{}", drawn.south)) || query.contains(&format!("{:.5}", drawn.south)), "{query}");
}

#[test]
fn a_box_is_drawn_by_a_drag_and_used_by_the_area_box_which_fetches_it() {
    let fake = Arc::new(Fake::new());
    let mut h = located(fake.clone());
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    pick(&mut h, Role::RadioButton, "A box of degrees");
    press(&mut h, "Pick on Map…");
    until_tiles(&mut h);
    assert!(is_disabled(&h, Role::Button, "Use This Box"), "no box yet");
    let m = h.state().map().unwrap();
    let v = m.view();
    let (a, b) = (m.screen_of(v.lon, v.lat).unwrap() + vec2(-80.0, -60.0), m.screen_of(v.lon, v.lat).unwrap() + vec2(90.0, 70.0));
    drag_screen(&mut h, a, b, PointerButton::Primary);
    let drawn = h.state().map().unwrap().area().expect("a box");
    assert!(drawn.contains(v.lon, v.lat) && drawn.area_km2() > 0.1 && drawn.area_km2() < 25.0, "{drawn:?}");
    assert!(h.query_by_label_contains("km² (at most 25)").is_some());
    press(&mut h, "Use This Box");
    // The four degrees are in the area box now, and fetching takes that box.
    fetch(&mut h);
    until_fetched(&mut h);
    assert_eq!(count(&h, "mass"), 2);
    assert!(h.query_by_label_contains("[out:json]").is_some());
    let query = query_shown(&h);
    assert!(query.contains(&format!("{}", drawn.south)) || query.contains(&format!("{:.5}", drawn.south)), "{query}");
}

#[test]
fn a_box_over_what_one_fetch_may_cover_is_red_and_cannot_be_used() {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    pick(&mut h, Role::RadioButton, "A box of degrees");
    press(&mut h, "Pick on Map…");
    until_tiles(&mut h);
    for _ in 0..3 {
        press(&mut h, "−");
    }
    let m = h.state().map().unwrap();
    let r = m.canvas_rect();
    drag_screen(&mut h, r.min + vec2(40.0, 40.0), r.max - vec2(40.0, 40.0), PointerButton::Primary);
    let drawn = h.state().map().unwrap().area().expect("a box");
    assert!(drawn.area_km2() > 25.0, "{}", drawn.area_km2());
    assert!(is_disabled(&h, Role::Button, "Use This Box"));
    assert!(h.query_by_label_contains("km² (at most 25)").is_some());
}

fn masses_of(h: &Harness<BimApp>) -> Vec<Id> {
    h.state().session.model.elements.iter().filter(|(_, e)| e.category() == "mass").map(|(id, _)| *id).collect()
}

/// A window with the fake's two buildings imported (house of 12 m, and a building of 3 levels), closed, and both selected.
fn imported_and_selected() -> Harness<'static, BimApp> {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    until_fetched(&mut h);
    press(&mut h, "Close");
    let masses = masses_of(&h);
    assert_eq!(masses.len(), 2);
    h.state_mut().selection = masses;
    h.run();
    h
}

#[test]
fn build_shell_makes_the_walls_floors_and_roofs_of_the_buildings_selected_in_one_step() {
    let mut h = imported_and_selected();
    press(&mut h, "Build Shell");
    press(&mut h, "OK");
    // The project has its box of four walls already; each building has 4 and a roof; a 12 m house is four storeys, the
    // three-level building three.
    assert_eq!((count(&h, "wall"), count(&h, "floor"), count(&h, "roof")), (4 + 8, 7, 2));
    assert!(h.query_by_label_contains("8 walls, 7 floors and 2 roofs").is_some(), "the box says what it made");
    press(&mut h, "Close");
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    assert_eq!((count(&h, "wall"), count(&h, "floor"), count(&h, "roof")), (4, 0, 0));
    assert_eq!(count(&h, "mass"), 2, "the buildings stay");
}

#[test]
fn build_shell_leaves_out_what_is_unticked_and_a_second_run_skips_what_has_a_shell() {
    let mut h = imported_and_selected();
    press(&mut h, "Build Shell");
    pick(&mut h, Role::CheckBox, "Floors at each storey");
    pick(&mut h, Role::CheckBox, "Roof (the shape the OpenStreetMap tags give, else flat)");
    press(&mut h, "OK");
    assert_eq!((count(&h, "wall"), count(&h, "floor"), count(&h, "roof")), (4 + 8, 0, 0));
    press(&mut h, "Close");
    // Again: the buildings have walls by face already.
    press(&mut h, "Build Shell");
    press(&mut h, "OK");
    assert_eq!(count(&h, "wall"), 4 + 8);
    assert!(h.query_by_label_contains("already have").is_some());
}

#[test]
fn build_shell_needs_buildings_selected_and_a_storey_height_that_is_a_length() {
    let mut h = imported_and_selected();
    h.state_mut().selection.clear();
    press(&mut h, "Build Shell");
    assert!(h.state().status.error && h.state().status.text.contains("Select the buildings"), "{:?}", h.state().status);
    assert!(h.query_by_label("OK").is_none(), "no box opens");
    h.state_mut().selection = masses_of(&h);
    h.run();
    press(&mut h, "Build Shell");
    type_into(&mut h, "Storey height", "tall");
    press(&mut h, "OK");
    assert!(h.query_by_label_contains("is not a length").is_some());
    assert_eq!(count(&h, "wall"), 4);
    type_into(&mut h, "Storey height", "4000");
    press(&mut h, "OK");
    assert_eq!(count(&h, "wall"), 4 + 8);
    // 4 m storeys: the 12 m house has three, and the three-level building keeps its levels (3), 4 m apart.
    assert_eq!(count(&h, "floor"), 6);
}

#[test]
fn build_shell_paints_the_buildings_colours_unless_unticked() {
    let mut h = imported_and_selected();
    let id = h.state().selection[0];
    h.state_mut().session.execute("modify", &json!({"id": id, "params": {"OSM Colour": "red"}})).unwrap();
    h.run();
    let painted = |h: &Harness<'static, BimApp>| {
        h.state().session.model.elements.values().filter(|e| e.params().is_some_and(|p| p.contains_key("Paint"))).count()
    };
    press(&mut h, "Build Shell");
    pick(&mut h, Role::CheckBox, "Colours of the walls and the roof");
    press(&mut h, "OK");
    assert_eq!(painted(&h), 0);
    press(&mut h, "Close");
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    press(&mut h, "Build Shell");
    press(&mut h, "OK");
    assert_eq!(painted(&h), 4);
}

#[test]
fn an_import_says_how_many_entrances_it_placed_and_build_shell_cuts_them_as_doors() {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    until_fetched(&mut h);
    assert!(h.query_by_label_contains("1 entrances and exits placed").is_some(), "the box says what it placed");
    press(&mut h, "Close");
    h.state_mut().selection = masses_of(&h);
    h.run();
    press(&mut h, "Build Shell");
    press(&mut h, "OK");
    assert_eq!(count(&h, "door"), 1);
    assert!(h.query_by_label_contains("1 doors at the entrances").is_some());
    press(&mut h, "Close");
    // Without the check there is a shell and no door.
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    assert_eq!(count(&h, "door"), 0);
    press(&mut h, "Build Shell");
    pick(&mut h, Role::CheckBox, "Doors at the entrances");
    press(&mut h, "OK");
    assert_eq!((count(&h, "wall"), count(&h, "door")), (4 + 8, 0));
}

#[test]
fn a_box_with_no_place_proposes_crs_for_the_region_and_sets_location_on_fetch() {
    let fake = Arc::new(Fake::new());
    let mut h = app(BOX);
    h.state_mut().session.geo = Some(fake.clone());
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    type_into(&mut h, "South (°)", "50.87");
    type_into(&mut h, "West (°)", "4.69");
    type_into(&mut h, "North (°)", "50.89");
    type_into(&mut h, "East (°)", "4.71");
    // Belgian Lambert 2008 (most recent) and Belgian Lambert 72 (older) are both proposed, newest first.
    assert!(h.query_by_label_contains("EPSG:3812 —").is_some());
    assert!(h.query_by_label_contains("EPSG:31370 —").is_some());
    // Selecting an older version (Belgian Lambert 72) and fetching sets Manage > Location automatically.
    h.get_by_label_contains("EPSG:31370 —").click();
    h.run();
    assert!(h.query_by_label_contains("The site location will be set to 50.880000, 4.700000, EPSG:31370").is_some(), "said before");
    let steps = h.state().session.history().len();
    fetch(&mut h);
    until_fetched(&mut h);
    press(&mut h, "Close");
    assert_eq!(h.state().session.model.site().crs, "EPSG:31370");
    // The place and the buildings are one undo step.
    assert_eq!(h.state().session.history().len(), steps + 1);
    h.state_mut().session.execute("undo", &json!({})).unwrap();
    assert_ne!(h.state().session.model.site().crs, "EPSG:31370");
}

/// The area box of a project with no place, on a box near `HOME` with a system chosen.
fn unplaced(fake: Arc<Fake>) -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    h.state_mut().session.geo = Some(fake);
    h.run();
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    type_into(&mut h, "South (°)", "-23.56");
    type_into(&mut h, "West (°)", "-46.64");
    type_into(&mut h, "North (°)", "-23.54");
    type_into(&mut h, "East (°)", "-46.62");
    assert!(h.query_by_label_contains("The site location will be set to").is_some());
    h
}

#[test]
fn a_fetch_that_fails_or_is_cancelled_leaves_a_site_with_no_place_as_it_was() {
    let mut h = unplaced(Arc::new(Fake { fail: Some("the server is busy".into()), ..Fake::new() }));
    let (crs, steps) = (h.state().session.model.site().crs.clone(), h.state().session.history().len());
    fetch(&mut h);
    until_fetched(&mut h);
    assert!(h.query_by_label_contains("the server is busy").is_some());
    assert_eq!((h.state().session.model.site().crs.clone(), h.state().session.history().len()), (crs.clone(), steps));

    let mut h = unplaced(Arc::new(Fake { delay: Duration::from_millis(300), ..Fake::new() }));
    fetch(&mut h);
    h.get_by_label("Cancel").click();
    h.step();
    h.step();
    std::thread::sleep(Duration::from_millis(500));
    h.run();
    assert_eq!((h.state().session.model.site().crs.clone(), h.state().session.history().len()), (crs, steps));
}

#[test]
fn an_import_selects_its_buildings_and_offers_build_shell_for_them() {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    until_fetched(&mut h);
    let mut masses = masses_of(&h);
    let mut selected = h.state().selection.clone();
    masses.sort();
    selected.sort();
    assert_eq!(selected, masses, "what it made is selected");
    press(&mut h, "Build Shell for These…");
    assert!(h.query_by_label_contains("of 2 buildings").is_some(), "the Build Shell box, for them");
    press(&mut h, "OK");
    assert_eq!(count(&h, "wall"), 4 + 8);
}

#[test]
fn an_import_offers_indoor_plans_for_its_buildings_or_says_how_to_get_them() {
    let import = |osm: Option<String>| {
        let mut fake = Fake::new();
        fake.osm = osm.unwrap_or(fake.osm);
        let mut h = located(Arc::new(fake));
        press(&mut h, "Site");
        press(&mut h, "Import from OpenStreetMap");
        fetch(&mut h);
        until_fetched(&mut h);
        h
    };
    let mut h = import(None);
    h.state_mut().session.geo = Some(Arc::new(Fake { osm: indoor_reply(), ..Fake::new() }));
    let rooms = count(&h, "room");
    press(&mut h, "Indoor Plans for These…");
    assert!(query_shown(&h).contains("way[\"indoor\"]"), "the Indoor Plans box");
    fetch(&mut h);
    until_fetched(&mut h);
    assert_eq!(count(&h, "room") - rooms, 3);
    // More buildings than it takes: the box says to select some.
    let at = |x: f64, y: f64| format!(r#"{{"lat":{},"lon":{}}}"#, HOME.1 + y * 0.000_18, HOME.0 + x * 0.000_2);
    let houses: Vec<String> = (0..=bimcraft_core::geo::MAX_PLANNED)
        .map(|i| {
            let x = i as f64 * 2.0;
            let ring = [at(x, 0.0), at(x + 1.0, 0.0), at(x + 1.0, 1.0), at(x, 1.0), at(x, 0.0)].join(",");
            format!(r#"{{"type":"way","id":{},"geometry":[{ring}],"tags":{{"building":"yes"}}}}"#, i + 1)
        })
        .collect();
    let h = import(Some(format!(r#"{{"version":0.6,"elements":[{}]}}"#, houses.join(","))));
    assert!(h.query_by_label("Indoor Plans for These…").is_none());
    assert!(h.query_by_label_contains("select up to 20 of them").is_some());
    assert!(h.query_by_label("Build Shell for These…").is_some());
}

/// The first house's own inside: two rooms and the door between them, on the ground, and one room over both.
fn indoor_reply() -> String {
    let at = |x: f64, y: f64| format!(r#"{{"lat":{},"lon":{}}}"#, HOME.1 + y * 0.000_18, HOME.0 + x * 0.000_2);
    let room = |id: u32, x0: f64, x1: f64, tags: &str| {
        let ring = [at(x0, 0.0), at(x1, 0.0), at(x1, 1.0), at(x0, 1.0), at(x0, 0.0)].join(",");
        format!(r#"{{"type":"way","id":{id},"geometry":[{ring}],"tags":{{"indoor":"room",{tags}}}}}"#)
    };
    let door =
        format!(r#"{{"type":"node","id":40,"lat":{},"lon":{},"tags":{{"door":"yes","level":"0"}}}}"#, HOME.1 + 0.000_09, HOME.0 + 0.000_1);
    let window = format!(r#"{{"type":"node","id":41,"lat":{},"lon":{},"tags":{{"window":"yes","level":"0"}}}}"#, HOME.1, HOME.0 + 0.000_05);
    format!(
        r#"{{"version":0.6,"elements":[{},{},{},{door},{window}]}}"#,
        room(30, 0.0, 0.5, r#""level":"0","name":"Kitchen""#),
        room(31, 0.5, 1.0, r#""level":"0","name":"Parlour""#),
        room(32, 0.0, 1.0, r#""level":"1","name":"Attic""#)
    )
}

#[test]
fn floor_plans_are_fetched_for_the_building_selected_and_its_ground_floor_is_shown() {
    let mut h = located(Arc::new(Fake::new()));
    press(&mut h, "Site");
    press_in_panel(&mut h, "Context", "Indoor Plans");
    assert!(h.state().status.error, "nothing is selected: {}", h.state().status.text);
    press(&mut h, "Import from OpenStreetMap");
    fetch(&mut h);
    until_fetched(&mut h);
    press(&mut h, "Close");
    let house = |e: &Element| matches!(e, Element::Mass(m) if m.params.get("OSM Id") == Some(&json!("way/1")));
    let mass = h.state().session.model.elements.iter().find(|(_, e)| house(e)).map(|(id, _)| *id).unwrap();
    h.state_mut().selection = vec![mass];
    let fake = Arc::new(Fake { osm: indoor_reply(), ..Fake::new() });
    h.state_mut().session.geo = Some(fake.clone());
    let (steps, rooms) = (h.state().session.steps(false).len(), count(&h, "room"));
    press(&mut h, "Site");
    press_in_panel(&mut h, "Context", "Indoor Plans");
    assert!(query_shown(&h).contains("way[\"indoor\"]"), "what will be asked is shown");
    fetch(&mut h);
    until_fetched(&mut h);
    assert_eq!((*fake.asked.lock().unwrap(), h.state().session.steps(false).len()), (1, steps + 1), "asked once, one undo step");
    assert_eq!((count(&h, "room") - rooms, count(&h, "door")), (3, 2), "the shell's entrance, and the door inside");
    assert!(h.query_by_label_contains("3 rooms").is_some(), "what was made is said");
    assert_eq!(count(&h, "window"), 1);
    assert!(h.query_by_label_contains("1 windows").is_some(), "and the window");
    assert!(h.query_by_label_contains("OpenStreetMap contributors").is_some(), "with its credit");
    press(&mut h, "Close");
    // Again, it says there are plans already, in the box, until they are to be made again.
    h.state_mut().selection = vec![mass];
    press(&mut h, "Site");
    press_in_panel(&mut h, "Context", "Indoor Plans");
    fetch(&mut h);
    until_fetched(&mut h);
    assert!(h.query_by_label_contains("has floor plans already").is_some());
    pick(&mut h, Role::CheckBox, "Make again the plans a building has already");
    fetch(&mut h);
    until_fetched(&mut h);
    assert_eq!(count(&h, "room") - rooms, 3);
}

/// Site > Import Toposurface > `source`.
fn terrain_from(h: &mut Harness<BimApp>, source: &str) {
    press(h, "Site");
    press(h, "Import Toposurface");
    press(h, source);
}

#[test]
fn terrain_from_elevation_data_is_fetched_on_a_thread_and_comes_in_as_one_step() {
    let mut h = located(Arc::new(Fake::new()));
    let steps = h.state().session.steps(false).len();
    terrain_from(&mut h, "From Elevation Data…");
    assert!(h.query_by_label_contains("[out:json]").is_none(), "no query for buildings");
    type_into(&mut h, "Distance round the origin (m)", "300");
    type_into(&mut h, "A height every", "20000");
    fetch(&mut h);
    until_fetched(&mut h);
    assert_eq!((count(&h, "toposurface"), h.state().session.steps(false).len()), (1, steps + 1));
    // What came in is said, with the credit it is owed, and selected.
    assert!(h.query_by_label_contains("A toposurface of 961 points").is_some());
    assert!(h.query_by_label("Credit: elevation").is_some());
    assert_eq!(h.state().selection, ids(&h, "toposurface"));
    press(&mut h, "Close");
    // A fetch that fails says why in the box and changes nothing.
    let mut h = located(Arc::new(Fake { fail: Some("the service is away".into()), ..Fake::new() }));
    terrain_from(&mut h, "From Elevation Data…");
    type_into(&mut h, "A height every", "wide");
    fetch(&mut h);
    assert!(h.query_by_label_contains("is not a length").is_some());
    type_into(&mut h, "A height every", "20000");
    fetch(&mut h);
    until_fetched(&mut h);
    assert!(h.query_by_label_contains("the service is away").is_some());
    assert_eq!(count(&h, "toposurface"), 0);
}

/// The window over a project with a scan of 10 m of ground, 2 a class, and bushes over it; its file, written here.
fn with_scan(classified: bool) -> Harness<'static, BimApp> {
    let mut bytes = vec![0u8; 227];
    bytes[..4].copy_from_slice(b"LASF");
    (bytes[24], bytes[25]) = (1, 2);
    bytes[94..96].copy_from_slice(&227u16.to_le_bytes());
    bytes[96..100].copy_from_slice(&227u32.to_le_bytes());
    bytes[105..107].copy_from_slice(&20u16.to_le_bytes());
    for k in 0..3 {
        bytes[131 + 8 * k..139 + 8 * k].copy_from_slice(&1f64.to_le_bytes());
    }
    let mut n = 0u32;
    for i in 0..=40i32 {
        for j in 0..=40i32 {
            let z = 40 * i + (600.0 * (f64::from(j) / 9.0).sin()) as i32;
            for (up, class) in [(0, 2u8), (1800, 4)] {
                if up > 0 && (i % 4 != 1 || j % 5 != 2) {
                    continue;
                }
                let mut r = [0u8; 20];
                for (k, v) in [i * 250, j * 250, z + up].into_iter().enumerate() {
                    r[4 * k..4 * k + 4].copy_from_slice(&v.to_le_bytes());
                }
                r[15] = if classified { class } else { 0 };
                bytes.extend(r);
                n += 1;
            }
        }
    }
    bytes[107..111].copy_from_slice(&n.to_le_bytes());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("survey.las");
    std::fs::write(&path, bytes).unwrap();
    let mut h = app("");
    let level = h.state().session.model.levels()[0].0;
    h.state_mut().run("point_cloud", json!({"path": path, "units": "mm", "level": level, "spacing": 0})).expect("the scan is placed");
    h.run();
    h
}

#[test]
fn ground_from_a_point_cloud_reads_its_ground_points_and_leaves_the_rest() {
    let mut h = with_scan(true);
    terrain_from(&mut h, "From Point Cloud…");
    assert!(h.query_by_label("2  Ground").is_some() && h.query_by_label("4  Medium Vegetation").is_some());
    type_into(&mut h, "One point every", "500");
    press(&mut h, "OK");
    let made = ids(&h, "toposurface");
    assert_eq!((made.len(), &h.state().selection), (1, &made), "{}", h.state().status.text);
    let Some(Element::Toposurface(t)) = h.state().session.model.elements.get(made[0]) else { panic!("none") };
    let hi = t.points.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    let lo = t.points.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    assert!(hi - lo < 2900.0, "no bush is ground: {lo} to {hi}");
    // One nobody classified is read whole, and says so; none placed is said on the status bar.
    let mut h = with_scan(false);
    terrain_from(&mut h, "From Point Cloud…");
    assert!(h.query_by_label_contains("This scan has no classification").is_some());
    press(&mut h, "OK");
    assert_eq!(count(&h, "toposurface"), 1);
    let mut h = app(BOX);
    terrain_from(&mut h, "From Point Cloud…");
    assert!(h.state().status.error && h.state().status.text.contains("No point cloud is placed"));
}

/// The list, the two boxes and what they make, in the window's three looks: with `BIMCRAFT_SITE_DUMP` set to a folder.
#[test]
fn ground_from_elsewhere_screenshots() {
    let Ok(folder) = std::env::var("BIMCRAFT_SITE_DUMP") else { return };
    for look in ["Light", "Dark", "Dark UI, Light Canvas"] {
        let tag = look.replace([' ', ','], "");
        let save = |h: &mut Harness<BimApp>, name: &str| {
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("elsewhere-{tag}-{name}.png"))).unwrap();
        };
        let dress = |h: &mut Harness<BimApp>| {
            h.set_size(egui::vec2(1280.0, 800.0));
            press(h, "View");
            press(h, "Dark Mode");
            pick(h, Role::RadioButton, look);
        };
        let mut h = with_scan(true);
        dress(&mut h);
        press(&mut h, "Site");
        press(&mut h, "Import Toposurface");
        save(&mut h, "list");
        press(&mut h, "From Point Cloud…");
        save(&mut h, "cloud-box");
        press(&mut h, "OK");
        save(&mut h, "cloud-made");
        let mut h = located(Arc::new(Fake::new()));
        dress(&mut h);
        terrain_from(&mut h, "From Elevation Data…");
        save(&mut h, "terrain-box");
        fetch(&mut h);
        until_fetched(&mut h);
        save(&mut h, "terrain-said");
        press(&mut h, "Close");
        save(&mut h, "terrain-made");
    }
}
