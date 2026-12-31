//! Manage > Project Location > Location: where the project stands in the world, as one window ([coordinates](../../../docs/areas/coordinates.md)).
//!
//! On top, always in sight, a summary of the active location: a dial of project north and true north, the Survey Point's
//! shared coordinates in the map's own unit, and the map system with the latitude and longitude it gives. Under it five tabs:
//! the locations as a table typed into, the three points side by side, internal and shared, the map system picked by search,
//! Manage (Specify, Shift, Acquire, Rotate Project North and Reset, each a card that folds), and a converter. Everything is a draft until OK or Apply, which run
//! the `crs`, `location` and `coordinates` commands as one undo step.

use std::collections::BTreeSet;
use std::sync::Arc;

use bimcraft_core::coordinates::{Coordinates, Frame, Frames, Location, MAX_LOCATIONS, Move, NONE, Point};
use bimcraft_core::crs::{self, Info};
use bimcraft_core::geom::P2;
use bimcraft_core::library::Kind;
use bimcraft_core::model::{Element, Georeference, Id, Model};
use bimcraft_core::places::{self, Kind as PlaceKind, Place, Suggestion};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{
    Align, Button, ComboBox, Context, CornerRadius, DragValue, Frame as UiFrame, Grid, Id as UiId, Layout, Margin, RichText, Role,
    ScrollArea, Sense, Stroke, TextEdit, Ui, WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::renames;
use crate::style::{ERROR_HEIGHT, boxed_text, pal};
use crate::{BimApp, Status};

/// The window's tabs.
const TABS: [&str; 5] = [msg!("Locations"), msg!("Points"), msg!("Map System"), msg!("Manage"), msg!("Convert")];
/// The Manage tab's place among them.
pub(crate) const MANAGE: usize = 3;

/// How many systems a search lists.
const FOUND: usize = 40;

/// How many places a search lists, each with its systems.
const PLACES: usize = 6;

/// The frames the converter goes between, and what each is called.
const FRAMES: [(Frame, &str); 4] = [
    (Frame::Internal, msg!("Internal (the model's own)")),
    (Frame::Base, msg!("From the Project Base Point")),
    (Frame::Shared, msg!("Shared (the survey's, the site's)")),
    (Frame::Wgs84, msg!("GPS (WGS84 longitude, latitude)")),
];

/// A site as the window holds it: what it was called when the window opened (none, a new one), what it is called now, its
/// numbers at the Survey Point, mm and degrees, as Revit shows a site, and its map system (a georeference's `crs`).
#[derive(Clone, Debug, PartialEq)]
struct Row {
    /// Its id in the project's library (`Kind::Location`), shown; none until a new one is applied.
    id: Option<String>,
    was: Option<String>,
    name: String,
    at: Location,
    crs: String,
}

/// The site a row is, with the Survey Point at `survey`: where it puts the internal origin, as the core keeps it.
fn site_of(r: &Row, survey: [f64; 3]) -> Georeference {
    let mut g = Georeference { crs: r.crs.clone(), rotation: r.at.angle, scale: r.at.scale, ..NONE.clone() };
    g.specify(survey, [r.at.east, r.at.north, r.at.elevation]);
    g
}

/// The Location window: its tab, and the project's coordinates as edited and not yet applied.
pub(crate) struct CoordinatesDialog {
    tab: usize,
    rows: Vec<Row>,
    /// The locations taken away, by the names they had.
    gone: Vec<String>,
    /// The row of the active location.
    active: usize,
    base: [f64; 3],
    survey: [f64; 3],
    /// How a Survey Point typed elsewhere moves: the point alone (the world stays), or the shared system with it.
    survey_moves: Move,
    /// Shift All's amounts, mm.
    shift: [f64; 3],
    /// Specify Coordinates at a Point: the internal point, its shared coordinates, and the angle if it's given too.
    specify_at: [f64; 3],
    specify_shared: [f64; 3],
    specify_angle: Option<f64>,
    /// The map system's search: what is typed, what it found, for the text it found it for.
    search: String,
    found: Vec<Info>,
    /// The countries and cities it names, each with the systems its surveys use.
    places: Vec<(Place, Vec<Suggestion>)>,
    searched: String,
    /// Place by latitude and longitude.
    lat_lon: [f64; 2],
    /// The converter: from, to, the point typed.
    from: Frame,
    to: Frame,
    point: [f64; 3],
    /// The world map's view: the longitude and latitude at its middle, and pixels per degree (0 until it is first fitted).
    map_at: (f32, f32),
    map_zoom: f32,
    /// Specify Coordinates at a Point is picking its point in the view: the window steps aside until it's picked.
    picking: bool,
    /// What the Manage tab asked for, done by the window once it is drawn: acquire from a link or a drawing (its id), pick
    /// one in the view, ask whether to reset, reset.
    acquire: Option<Id>,
    pick_acquire: bool,
    rotate_north: bool,
    confirm_reset: bool,
    reset: bool,
    /// The links and CAD drawings to acquire from: their ids and names.
    sources: Vec<(Id, String)>,
    error: Option<String>,
}

impl CoordinatesDialog {
    /// Which tab it shows.
    #[cfg(test)]
    pub(crate) fn tab(&self) -> usize {
        self.tab
    }

    /// Open on the project's coordinates.
    pub(crate) fn new(m: &Model) -> CoordinatesDialog {
        let co = &m.coordinates;
        let mut names = co.names();
        names.sort_unstable();
        let rows: Vec<Row> = names
            .iter()
            .filter_map(|n| {
                let g = m.site_named(n)?;
                Some(Row {
                    id: m.library.id(&Kind::Location, n).map(|i| i.to_string()),
                    was: Some(n.to_string()),
                    name: n.to_string(),
                    at: g.location(co.survey),
                    crs: g.crs.clone(),
                })
            })
            .collect();
        let active = rows.iter().position(|r| r.name == co.active).unwrap_or(0);
        let here = m.frames().location();
        let lat_lon =
            m.site().map().and_then(|i| crs::to_wgs84(i.code, here.east, here.north).ok()).map_or([0.0; 2], |(lon, lat)| [lat, lon]);
        CoordinatesDialog {
            tab: 0,
            rows,
            gone: Vec::new(),
            active,
            base: co.base,
            survey: co.survey,
            survey_moves: Move::Point,
            shift: [0.0; 3],
            specify_at: co.survey,
            specify_shared: m.frames().to_shared(co.survey),
            specify_angle: None,
            acquire: None,
            pick_acquire: false,
            rotate_north: false,
            confirm_reset: false,
            reset: false,
            sources: m
                .elements
                .iter()
                .filter_map(|(id, e)| match e {
                    Element::Link(l) => Some((*id, tf("{} (linked model)", &[&l.name]))),
                    Element::CadImport(c) => Some((*id, tf("{} (CAD drawing)", &[&c.cad]))),
                    _ => None,
                })
                .collect(),
            search: String::new(),
            found: Vec::new(),
            places: Vec::new(),
            searched: String::new(),
            lat_lon,
            from: Frame::Internal,
            to: Frame::Shared,
            point: [0.0; 3],
            map_at: (lat_lon[1] as f32, lat_lon[0] as f32),
            map_zoom: 0.0,
            picking: false,
            error: None,
        }
    }

    /// Open on the project's coordinates, stepped aside at once for Specify Coordinates' point to be picked in the view (CP).
    pub(crate) fn picking_a_point(m: &Model) -> CoordinatesDialog {
        CoordinatesDialog { tab: MANAGE, picking: true, ..CoordinatesDialog::new(m) }
    }

    /// Whether the window has stepped aside for a point to be picked in the view.
    pub(crate) fn picking(&self) -> bool {
        self.picking
    }

    /// The shared coordinates a point picked will get, as the cursor's label says them.
    pub(crate) fn pick_label(&self) -> String {
        let grid = self.grid();
        let [e, n, z] = self.specify_shared;
        format!("E {}  N {}  Elev {}", shown(e, &grid), shown(n, &grid), shown(z, &grid))
    }

    /// The latitude and longitude Place would put the Survey Point at.
    #[cfg(test)]
    pub(crate) fn lat_lon(&self) -> [f64; 2] {
        self.lat_lon
    }

    /// What stopped OK or Apply, if anything did.
    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The draft's points, as the core's coordinates.
    fn points(&self) -> Coordinates {
        Coordinates { base: self.base, survey: self.survey, ..Coordinates::default() }
    }

    /// The active row's site, to work things out with.
    fn site(&self) -> Georeference {
        self.rows.get(self.active).map_or_else(|| NONE.clone(), |r| site_of(r, self.survey))
    }

    fn active_location(&self) -> Location {
        self.rows.get(self.active).map_or_else(|| NONE.location(self.survey), |r| r.at)
    }

    /// The active site's map system, if it names one this version knows.
    fn info(&self) -> Option<Info> {
        self.site().map()
    }

    /// Its EPSG code.
    fn code(&self) -> Option<u32> {
        self.info().map(|i| i.code)
    }

    /// The active site's map system set, or taken away.
    fn set_crs(&mut self, code: Option<u32>) {
        if let Some(r) = self.rows.get_mut(self.active) {
            r.crs = code.map_or_else(String::new, |c| format!("EPSG:{c}"));
        }
    }

    /// The map's grid unit: mm per unit, and its symbol. Metres without a map system.
    fn grid(&self) -> (f64, String) {
        match self.info() {
            Some(i) => (i.mm(), unit_symbol(&i.unit)),
            None => (1000.0, "m".into()),
        }
    }

    fn add(&mut self) {
        let names: Vec<&str> = self.rows.iter().map(|r| r.name.as_str()).collect();
        let name = spare(&names, t("New Location"));
        let (at, crs) = (self.active_location(), self.rows.get(self.active).map(|r| r.crs.clone()).unwrap_or_default());
        self.rows.push(Row { id: None, was: None, name, at, crs });
    }

    fn delete(&mut self, i: usize) {
        if i == self.active || i >= self.rows.len() {
            return;
        }
        if let Some(was) = self.rows.remove(i).was {
            self.gone.push(was);
        }
        if self.active > i {
            self.active -= 1;
        }
    }

    /// Shift All: the amounts added to every location.
    fn shift_all(&mut self) {
        for r in &mut self.rows {
            r.at.east += self.shift[0];
            r.at.north += self.shift[1];
            r.at.elevation += self.shift[2];
        }
        self.shift = [0.0; 3];
    }

    /// The Survey Point moved to `to`, as `survey_moves` says.
    /// Every site is anchored at the internal origin: moved alone, the point's numbers in each change; with the system, they
    /// stay.
    fn move_survey(&mut self, to: [f64; 3]) {
        if self.survey_moves == Move::Point {
            for r in &mut self.rows {
                r.at = site_of(r, self.survey).location(to);
            }
        }
        self.survey = to;
    }

    fn specify(&mut self) {
        let survey = self.survey;
        let (at, shared, angle) = (self.specify_at, self.specify_shared, self.specify_angle);
        if let Some(r) = self.rows.get_mut(self.active) {
            let mut g = site_of(r, survey);
            if let Some(a) = angle {
                g.rotation = a;
            }
            g.specify(at, shared);
            r.at = g.location(survey);
        }
    }

    /// The active location's Survey Point placed at the latitude and longitude typed.
    fn place(&mut self) -> Result<(), String> {
        let code =
            self.code().ok_or_else(|| t("Pick a map system first: latitude and longitude reach the grid through it.").to_string())?;
        let (e, n) = crs::from_wgs84(code, self.lat_lon[1], self.lat_lon[0])?;
        if let Some(r) = self.rows.get_mut(self.active) {
            (r.at.east, r.at.north) = (e, n);
        }
        Ok(())
    }

    /// A system picked from under a place: the map system, and the place as the latitude and longitude to Place by, the map
    /// gone to it. The Survey Point itself waits for Place: a city's middle is rarely the site.
    fn pick_for(&mut self, code: u32, place: &Place) {
        self.set_crs(Some(code));
        self.lat_lon = [place.lat, place.lon];
        self.map_at = (place.lon as f32, place.lat as f32);
        // Fitted again when the map is drawn: a country wide, a city close.
        self.map_zoom = if place.kind == PlaceKind::City { -8.0 } else { -40.0 };
    }

    /// The search's results, worked out again only when what is typed changes.
    fn find(&mut self) {
        let text = self.search.trim().to_string();
        if text != self.searched {
            let short = text.chars().count() < 2 && text.parse::<u32>().is_err();
            self.found = if short { Vec::new() } else { crs::search(&text, FOUND) };
            self.places = if short {
                Vec::new()
            } else {
                places::find(&text, PLACES).into_iter().map(|p| (places::systems(&p), p)).map(|(s, p)| (p, s)).collect()
            };
            self.searched = text;
        }
    }

    /// The draft is something the core may be asked for: every location has a name, and no two share one.
    fn check(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for r in &self.rows {
            let n = r.name.trim();
            if n.is_empty() {
                return Err(t("A location needs a name.").to_string());
            }
            if !seen.insert(n) {
                return Err(tf("Two locations are called {}.", &[n]));
            }
        }
        Ok(())
    }

    /// What the draft asks of the project, in an order the core can do it in: the renames (by `renames::plan`, which gets
    /// chains and swaps right); the points, their numbers kept (`move: system`), since the sites' own come next, as the draft
    /// worked them out, each with its map system; the active one; and last what was taken away.
    fn commands(&self, m: &Model) -> Result<Vec<(&'static str, Value)>, String> {
        self.check()?;
        let co = &m.coordinates;
        let mut out: Vec<(&'static str, Value)> = Vec::new();
        let rows: Vec<renames::Row> = self
            .rows
            .iter()
            .map(|r| renames::Row { was: r.was.as_deref(), name: r.name.trim(), gone: false })
            .chain(self.gone.iter().map(|n| renames::Row { was: Some(n.as_str()), name: n.as_str(), gone: true }))
            .collect();
        let plan = renames::plan(&co.names().into_iter().map(String::from).collect(), &rows);
        out.extend(plan.renames.iter().map(|(from, to)| ("location", json!({"name": from, "rename": to}))));
        if self.base != co.base || self.survey != co.survey {
            out.push(("coordinates", json!({"base": self.base, "survey": self.survey, "move": "system"})));
        }
        for r in &self.rows {
            let was = r.was.as_deref().and_then(|n| m.site_named(n));
            if was.map(|g| g.location(co.survey)) != Some(r.at) || was.map(|g| g.crs.as_str()) != Some(r.crs.as_str()) {
                let l = &r.at;
                let mut p = json!({"name": r.name.trim(), "east": l.east, "north": l.north, "elevation": l.elevation, "angle": l.angle, "scale": l.scale});
                if was.map(|g| g.crs.as_str()) != Some(r.crs.as_str()) {
                    p["crs"] = json!(r.crs);
                }
                out.push(("location", p));
            }
        }
        if let Some(r) = self.rows.get(self.active)
            && r.name.trim() != co.active
        {
            out.push(("location", json!({"name": r.name.trim(), "activate": true})));
        }
        out.extend(plan.deletes.iter().map(|n| ("location", json!({"name": n, "delete": true}))));
        Ok(out)
    }
}

/// A name no row has: `base`, `base 2`…
fn spare(names: &[&str], base: &str) -> String {
    std::iter::once(base.to_string()).chain((2..).map(|i| format!("{base} {i}"))).find(|n| !names.contains(&n.as_str())).unwrap_or_default()
}

/// A grid unit as a field's suffix shows it.
fn unit_symbol(unit: &str) -> String {
    match unit {
        "metre" => "m".into(),
        "foot" => "ft".into(),
        "US survey foot" => "US ft".into(),
        other => other.into(),
    }
}

/// A shared value, mm, as the grid shows it: in its unit, to the millimetre.
fn shown(mm: f64, (per, unit): &(f64, String)) -> String {
    format!("{:.3} {unit}", mm / per)
}

/// A field for a shared value, kept in mm and typed in the grid's unit.
fn grid_field(ui: &mut Ui, mm: &mut f64, (per, unit): &(f64, String), name: String) -> bool {
    let mut v = *mm / per;
    let r = ui.add(DragValue::new(&mut v).speed(0.01).fixed_decimals(3).suffix(format!(" {unit}")).min_decimals(3));
    r.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, name.clone()));
    let changed = r.changed() && v.is_finite();
    if changed {
        *mm = v * per;
    }
    changed
}

/// A field for an internal length, mm, shown and typed in the project's units.
fn length_field(ui: &mut Ui, mm: &mut f64, units: Units, name: String) -> bool {
    let r = ui.add(
        DragValue::new(mm)
            .speed(10.0)
            .range(-1e9..=1e9)
            .custom_formatter(move |v, _| units.length(v))
            .custom_parser(move |s| units.parse(s)),
    );
    r.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, name.clone()));
    r.changed()
}

/// A field for an angle, degrees.
fn angle_field(ui: &mut Ui, deg: &mut f64, name: String) -> bool {
    let r = ui.add(DragValue::new(deg).speed(0.1).range(-360.0..=360.0).max_decimals(6).suffix("°"));
    r.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, name.clone()));
    r.changed()
}

/// The heads of a table's columns.
fn heads(ui: &mut Ui, heads: &[String]) {
    for h in heads {
        ui.label(RichText::new(h).strong());
    }
    ui.end_row();
}

/// A note under a heading: what a part of the window is for.
fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(t(text)).color(pal().muted));
    ui.add_space(4.0);
}

/// A part of a tab: a heading in the theme's band colour, and what's under it.
fn section<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(8.0);
    crate::style::section(ui, t(title));
    ui.add_space(2.0);
    add(ui)
}

/// One of the Manage tab's tools: a rounded card, as the summary's, whose title folds it open and closed (closed at first).
fn fold<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    ui.add_space(6.0);
    crate::style::card([false; 4])
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new(t(title)).strong().size(14.0))
                .id_salt(("coordinates-manage", title))
                .default_open(false)
                .show(ui, |ui| {
                    ui.add_space(2.0);
                    add(ui)
                })
                .body_returned
        })
        .inner
}

/// The dial: project north straight up, true north turned `angle` degrees clockwise from it (east positive).
fn dial(ui: &mut Ui, angle: f64) {
    let size = 76.0;
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let p = ui.painter_at(rect.expand(2.0));
    let c = rect.center();
    let radius = size / 2.0 - 12.0;
    p.circle(c, radius, pal().surface, Stroke::new(1.0, pal().border));
    for k in 0..12 {
        let a = (k as f32 * 30.0).to_radians();
        let (s, co) = a.sin_cos();
        let inner = if k % 3 == 0 { radius - 5.0 } else { radius - 3.0 };
        p.line_segment([c + vec2(s * inner, -co * inner), c + vec2(s * radius, -co * radius)], Stroke::new(1.0, pal().border));
    }
    // Project north: up the sheet, muted, a notch past the ring; true north is the one lettered.
    p.line_segment([c, c + vec2(0.0, -(radius + 6.0))], Stroke::new(1.0, pal().muted));
    p.add(egui::Shape::convex_polygon(
        vec![c + vec2(0.0, -(radius + 7.0)), c + vec2(3.0, -(radius + 2.0)), c + vec2(-3.0, -(radius + 2.0))],
        pal().muted,
        Stroke::NONE,
    ));
    // True north: an arrow in the accent, lettered at its tip.
    let (s, co) = (angle.to_radians() as f32).sin_cos();
    let dir = vec2(s, -co);
    let tip = c + dir * radius;
    let side = vec2(-dir.y, dir.x);
    p.line_segment([c - dir * (radius * 0.35), tip], Stroke::new(2.0, pal().accent));
    p.add(egui::Shape::convex_polygon(
        vec![tip + dir * 2.0, tip - dir * 7.0 + side * 4.0, tip - dir * 7.0 - side * 4.0],
        pal().accent,
        Stroke::NONE,
    ));
    p.circle_filled(c, 2.5, pal().accent);
    let label = c + dir * (radius + 7.0);
    p.text(label, egui::Align2::CENTER_CENTER, "N", egui::FontId::proportional(11.0), pal().accent);
    let tip = tf("True north is {}° from project north, clockwise", &[&format!("{angle:.3}")]);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, tip.clone()));
    r.on_hover_text(tip);
}

/// A small rounded tag: the map system's code, a frame's name.
fn chip(ui: &mut Ui, text: &str, strong: bool) {
    let (fill, ink) = if strong { (pal().select_fill, pal().accent_ink) } else { (pal().bar, pal().muted) };
    UiFrame::new().fill(fill).corner_radius(CornerRadius::same(9)).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.label(RichText::new(text).color(ink).size(12.0));
    });
}

/// The summary across the top: the dial, the active location, the Survey Point's numbers, the map system.
fn summary(ui: &mut Ui, d: &mut CoordinatesDialog) {
    let grid = d.grid();
    let l = d.active_location();
    let info = d.info();
    let at = d.site().to_shared(d.survey);
    crate::style::card([false; 4]).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            dial(ui, l.angle);
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let label = ui.label(RichText::new(t("Active location")).color(pal().muted));
                    let names: Vec<String> = d.rows.iter().map(|r| r.name.clone()).collect();
                    let shown = names.get(d.active).cloned().unwrap_or_default();
                    let c = ComboBox::from_id_salt("coordinates-active").selected_text(RichText::new(shown).strong()).width(200.0).show_ui(
                        ui,
                        |ui| {
                            for (i, n) in names.iter().enumerate() {
                                ui.selectable_value(&mut d.active, i, n);
                            }
                        },
                    );
                    c.response.labelled_by(label.id);
                    ui.add_space(8.0);
                    match &info {
                        Some(i) => {
                            chip(ui, &format!("EPSG:{}", i.code), true);
                            ui.label(RichText::new(&i.name).color(pal().muted));
                        }
                        None => chip(ui, t("No map system"), false),
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for (label, v) in [(msg!("East"), at[0]), (msg!("North"), at[1]), (msg!("Elevation"), at[2])] {
                        ui.vertical(|ui| {
                            ui.label(RichText::new(t(label)).color(pal().muted).size(11.0));
                            ui.label(RichText::new(shown(v, &grid)).monospace().size(17.0).color(pal().text));
                        });
                        ui.add_space(14.0);
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(t("Angle to true north")).color(pal().muted).size(11.0));
                        ui.label(RichText::new(format!("{:.3}°", l.angle)).monospace().size(17.0));
                    });
                    if let Some(i) = &info
                        && let Ok((lon, lat)) = crs::to_wgs84(i.code, at[0], at[1])
                    {
                        ui.add_space(14.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(t("Latitude, longitude")).color(pal().muted).size(11.0));
                            ui.label(RichText::new(format!("{lat:.6}°, {lon:.6}°")).monospace().size(17.0));
                        });
                    }
                });
                ui.label(RichText::new(t("The Survey Point's shared coordinates, in the active location.")).color(pal().muted).size(11.0));
            });
        });
    });
}

/// The locations: a table typed into, the active one marked, and Shift All under it.
fn locations_tab(ui: &mut Ui, d: &mut CoordinatesDialog) {
    note(
        ui,
        msg!(
            "Each location gives the Survey Point's shared coordinates and the angle to true north, so one building can stand on several sites. Type any value; the model never moves."
        ),
    );
    let grid = d.grid();
    let mut delete = None;
    let one = d.rows.len() <= 1;
    Grid::new("coordinates-locations").striped(true).spacing([10.0, 4.0]).show(ui, |ui| {
        let unit = &grid.1;
        heads(
            ui,
            &[
                t("Active").into(),
                t("ID").into(),
                t("Name").into(),
                tf("East ({})", &[unit]),
                tf("North ({})", &[unit]),
                tf("Elevation ({})", &[unit]),
                t("Angle").into(),
                t("Scale").into(),
                String::new(),
            ],
        );
        for (i, r) in d.rows.iter_mut().enumerate() {
            let n = (i + 1).to_string();
            let radio = ui.radio(d.active == i, "");
            radio.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, d.active == i, tf("Location {} active", &[&n])));
            if radio.clicked() {
                d.active = i;
            }
            let id = r.id.clone().unwrap_or_else(|| "—".into());
            ui.label(RichText::new(id).monospace().color(pal().muted))
                .on_hover_text(t("Its id in the project, as every element and library entry has"));
            // As tall as the numbers beside it: a lower one is pushed down in its cell.
            let name = ui.add_sized([170.0, ui.spacing().interact_size.y], TextEdit::singleline(&mut r.name));
            name.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, tf("Location {} name", &[&n])));
            grid_field(ui, &mut r.at.east, &grid, tf("Location {} east", &[&n]));
            grid_field(ui, &mut r.at.north, &grid, tf("Location {} north", &[&n]));
            grid_field(ui, &mut r.at.elevation, &grid, tf("Location {} elevation", &[&n]));
            angle_field(ui, &mut r.at.angle, tf("Location {} angle", &[&n]));
            let s = ui.add(DragValue::new(&mut r.at.scale).speed(0.0001).range(0.9..=1.1).fixed_decimals(6));
            s.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, tf("Location {} scale", &[&n])));
            let del = ui.add_enabled(!one && d.active != i, Button::new(t("Delete")).small());
            del.widget_info(|| WidgetInfo::labeled(Role::Button, !one && d.active != i, tf("Delete location {}", &[&n])));
            if del.clicked() {
                delete = Some(i);
            }
            ui.end_row();
        }
    });
    if let Some(i) = delete {
        d.delete(i);
    }
    ui.add_space(6.0);
    let add = ui.add_enabled(d.rows.len() < MAX_LOCATIONS, Button::new(t("Add Location")));
    if add.on_hover_text(t("A new location, a copy of the active one")).clicked() {
        d.add();
    }
}

/// The points: each internal and shared, side by side; how the Survey Point moves.
fn points_tab(ui: &mut Ui, d: &mut CoordinatesDialog, units: Units) {
    note(
        ui,
        msg!(
            "Internal coordinates are the file's own, where the geometry is. The Project Base Point is a reference that elevations, spot coordinates and links measure from: moving it moves nothing else."
        ),
    );
    let grid = d.grid();
    let co = d.site();
    let mut survey = d.survey;
    Grid::new("coordinates-points").striped(true).spacing([10.0, 5.0]).show(ui, |ui| {
        heads(
            ui,
            &[
                t("Point").into(),
                "X".into(),
                "Y".into(),
                "Z".into(),
                tf("East ({})", &[&grid.1]),
                tf("North ({})", &[&grid.1]),
                tf("Elevation ({})", &[&grid.1]),
            ],
        );
        let shared = |ui: &mut Ui, p: [f64; 3]| {
            let q = co.to_shared(p);
            for v in q {
                ui.label(RichText::new(format!("{:.3}", v / grid.0)).monospace().color(pal().muted));
            }
        };
        ui.label(t("Internal Origin"));
        for _ in 0..3 {
            ui.label(RichText::new(units.length(0.0)).color(pal().muted));
        }
        shared(ui, [0.0; 3]);
        ui.end_row();
        ui.label(t("Project Base Point"));
        for (k, axis) in ["x", "y", "z"].iter().enumerate() {
            length_field(ui, &mut d.base[k], units, tf("Project Base Point {}", &[axis]));
        }
        shared(ui, d.base);
        ui.end_row();
        ui.label(t("Survey Point"));
        for (k, axis) in ["x", "y", "z"].iter().enumerate() {
            length_field(ui, &mut survey[k], units, tf("Survey Point {}", &[axis]));
        }
        shared(ui, d.survey);
        ui.end_row();
    });
    if survey != d.survey {
        d.move_survey(survey);
    }
    section(ui, msg!("When the Survey Point moves"), |ui| {
        let choices = [
            (
                Move::Point,
                msg!("Move the point only"),
                msg!("The building stays where it is in the world: every location's numbers are worked out again."),
            ),
            (
                Move::System,
                msg!("Move the shared coordinates with it"),
                msg!("Its numbers stay, and the building moves in the world, as the point does."),
            ),
        ];
        for (how, label, says) in choices {
            ui.horizontal(|ui| {
                if ui.radio(d.survey_moves == how, t(label)).clicked() {
                    d.survey_moves = how;
                }
                ui.label(RichText::new(t(says)).color(pal().muted));
            });
        }
    });
}

/// Manage: Specify Coordinates at a Point, Shift every location, Acquire Coordinates from a link or a drawing, Rotate Project
/// North and Reset, each a
/// card of its own that folds, closed until opened.
fn manage_tab(ui: &mut Ui, d: &mut CoordinatesDialog, units: Units) {
    let grid = d.grid();
    fold(ui, msg!("Specify Coordinates at a Point"), |ui| {
        note(
            ui,
            msg!(
                "Know the survey coordinates of one spot, such as a site corner or a benchmark? Type them here, press Pick Point and Specify, and click that spot in the view. The window hides while you pick and comes back so you can check before OK. A wall's corner gives its bottom; a floor, roof or ceiling gives its top."
            ),
        );
        Grid::new("coordinates-specify").spacing([10.0, 5.0]).show(ui, |ui| {
            ui.label(t("Shared coordinates"));
            for (k, axis) in ["east", "north", "elevation"].iter().enumerate() {
                grid_field(ui, &mut d.specify_shared[k], &grid, tf("Specify {}", &[axis]));
            }
            ui.end_row();
            ui.label(t("Angle to true north"));
            let mut turn = d.specify_angle.is_some();
            ui.horizontal(|ui| {
                ui.checkbox(&mut turn, t("Set it too"));
                let mut a = d.specify_angle.unwrap_or(d.active_location().angle);
                if turn {
                    angle_field(ui, &mut a, t("Specify angle").to_string());
                }
                d.specify_angle = turn.then_some(a);
            });
            ui.end_row();
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(t("Pick Point and Specify")).clicked() {
                d.picking = true;
            }
            if d.specify_at != d.survey {
                let [x, y, z] = d.specify_at;
                let at = format!("{}, {}, {}", units.length(x), units.length(y), units.length(z));
                ui.label(RichText::new(tf("Last specified at the internal point {}", &[&at])).color(pal().muted));
            }
        });
    });
    fold(ui, msg!("Shift every location"), |ui| {
        note(
            ui,
            msg!(
                "Did the surveyor's numbers change by a fixed amount? Type the change here and every location moves by it in one go, for example 5 m more elevation."
            ),
        );
        ui.horizontal(|ui| {
            let [e, n, z] = &mut d.shift;
            for (label, v) in [(msg!("East"), e), (msg!("North"), n), (msg!("Elevation"), z)] {
                ui.label(t(label));
                grid_field(ui, v, &grid, tf("Shift {}", &[&t(label).to_lowercase()]));
                ui.add_space(6.0);
            }
            if ui.add_enabled(d.shift != [0.0; 3], Button::new(t("Shift All"))).clicked() {
                d.shift_all();
            }
        });
    });
    fold(ui, msg!("Acquire Coordinates"), |ui| {
        note(
            ui,
            msg!(
                "Have a survey drawing or a linked model already sitting in the right place? Acquire takes its coordinates for this project, so the two agree. Choose one below, or pick it in the view. It happens straight away and can be undone; anything typed in this window and not applied yet is cleared."
            ),
        );
        if d.sources.is_empty() {
            ui.label(RichText::new(t("The project has no linked model or CAD drawing.")).color(pal().muted));
        }
        for (id, name) in &d.sources {
            ui.horizontal(|ui| {
                let b = ui.button(t("Acquire"));
                b.widget_info(|| WidgetInfo::labeled(Role::Button, true, tf("Acquire from {}", &[name])));
                if b.clicked() {
                    d.acquire = Some(*id);
                }
                ui.label(name);
            });
        }
        if ui.button(t("Pick in the View")).on_hover_text(t("The window steps aside: click a linked model or a drawing")).clicked() {
            d.pick_acquire = true;
        }
    });
    fold(ui, msg!("Rotate Project North"), |ui| {
        note(
            ui,
            msg!(
                "Turn the whole model on the plan, say to square the building up with the screen, without changing where it is in the world: true north turns back by the same amount. The window closes and you pick the angle on the plan, as with Rotate; you can also type it."
            ),
        );
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            crate::icons::paint(ui.painter(), crate::icons::Icon::ProjectNorth, rect, pal().text);
            if ui.button(t("Rotate Project North")).clicked() {
                d.rotate_north = true;
            }
        });
    });
    fold(ui, msg!("Reset Coordinates"), |ui| {
        note(
            ui,
            msg!(
                "Start the project's coordinates over: they become the model's own again, with no offset and no turn. Nothing in the model moves, and linked models stay exactly where they are, even when their file isn't loaded. You are asked to confirm first."
            ),
        );
        if ui.button(t("Reset Coordinates…")).clicked() {
            d.confirm_reset = true;
        }
    });
}

/// The map system: the one picked, a search of EPSG's, and the Survey Point placed by latitude and longitude.
fn map_tab(ui: &mut Ui, d: &mut CoordinatesDialog) {
    note(
        ui,
        msg!(
            "The projected coordinate system the shared coordinates are a grid of: a UTM zone, a State Plane zone, a national grid. It shows them in its unit, and takes them to latitude and longitude for the map and the sun."
        ),
    );
    section(ui, msg!("Map system"), |ui| system_picker(ui, d));
    section(ui, msg!("Place by latitude and longitude"), |ui| {
        note(
            ui,
            msg!("Where the Survey Point is on the globe, in WGS84 degrees: the active location's east and north are worked out from it."),
        );
        world_map(ui, d);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            for (k, label, range) in [(0, msg!("Latitude"), 90.0), (1, msg!("Longitude"), 180.0)] {
                let l = ui.label(t(label));
                let r = ui.add(DragValue::new(&mut d.lat_lon[k]).speed(0.0001).range(-range..=range).fixed_decimals(7).suffix("°"));
                r.labelled_by(l.id);
                ui.add_space(8.0);
            }
            if ui.add_enabled(d.info().is_some(), Button::new(t("Place"))).clicked() {
                d.error = d.place().err();
            }
        });
    });
}

/// A system the search found, as a row of the list: its code, its name, and its unit (or why it's offered), in columns;
/// picked by a click. Under a place, `place` names it for screen readers and it sits indented.
fn found_row(ui: &mut Ui, i: &Info, on: bool, place: Option<&str>, why: Option<&str>, first: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    let label = format!("EPSG:{} {}, {}", i.code, i.name, i.unit);
    let label = place.map_or_else(|| label.clone(), |p| format!("{p}: {label}"));
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label.clone()));
    let p = ui.painter();
    if on || r.hovered() {
        p.rect_filled(rect, 4.0, if on { pal().select_fill } else { pal().hover_fill });
    }
    let y = rect.center().y;
    let left = rect.left() + if place.is_some() { 26.0 } else { 8.0 };
    let font = egui::FontId::proportional(13.0);
    let code = if on { pal().accent_ink } else { pal().accent };
    p.text(pos2(left, y), egui::Align2::LEFT_CENTER, format!("EPSG:{}", i.code), egui::FontId::monospace(12.5), code);
    let name = p.text(pos2(left + 96.0, y), egui::Align2::LEFT_CENTER, &i.name, font.clone(), pal().text);
    if first {
        // The one to pick: a small tag after its name.
        let tag = p.layout_no_wrap(t("Recommended").to_string(), egui::FontId::proportional(11.0), pal().accent_ink);
        let at = egui::Rect::from_min_size(pos2(name.right() + 8.0, y - tag.size().y / 2.0 - 1.0), tag.size() + vec2(12.0, 2.0));
        p.rect_filled(at, 8.0, pal().select_fill);
        p.galley(at.min + vec2(6.0, 1.0), tag, pal().accent_ink);
    }
    let right = match why {
        Some(w) => format!("{} · {}", t(w), unit_symbol(&i.unit)),
        None => unit_symbol(&i.unit),
    };
    p.text(pos2(rect.right() - 8.0, y), egui::Align2::RIGHT_CENTER, right, font, pal().muted);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A place the search found, as a heading over its systems: a pin, its name, where it is.
fn place_row(ui: &mut Ui, p: &Place) {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let label = p.label();
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, label.clone()));
    let painter = ui.painter();
    let y = rect.center().y + 1.0;
    // A pin: a dot with a ring, as on the map.
    let c = pos2(rect.left() + 13.0, y);
    painter.circle(c, 4.5, pal().accent, Stroke::new(1.5, pal().surface));
    let name = painter.text(pos2(rect.left() + 26.0, y), egui::Align2::LEFT_CENTER, &p.name, egui::FontId::proportional(13.5), pal().text);
    let mut rest: Vec<&str> = Vec::new();
    if p.kind == PlaceKind::City {
        if !p.region.is_empty() && p.region != p.name {
            rest.push(&p.region);
        }
        rest.push(&p.country);
    }
    let rest = if p.kind == PlaceKind::Country { t("Country").to_string() } else { rest.join(", ") };
    painter.text(pos2(name.right() + 8.0, y), egui::Align2::LEFT_CENTER, rest, egui::FontId::proportional(12.0), pal().muted);
    let deg = format!("{:.3}°, {:.3}°", p.lat, p.lon);
    painter.text(pos2(rect.right() - 8.0, y), egui::Align2::RIGHT_CENTER, deg, egui::FontId::monospace(11.0), pal().muted);
}

/// The map system as a dropdown: the one picked (or none) on a button, which opens a search of places and of EPSG's
/// systems. A place lists the systems its surveys use under it, the one to pick first tagged; a system picked under a place
/// takes the place too, for Place. Clear beside it takes the map system away.
fn system_picker(ui: &mut Ui, d: &mut CoordinatesDialog) {
    let info = d.info();
    let mut button = egui::Rect::NOTHING;
    let r = ui.horizontal(|ui| {
        let clear = 70.0;
        let (rect, r) = ui.allocate_exact_size(vec2((ui.available_width() - clear).max(200.0), 40.0), Sense::click());
        button = rect;
        r.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, t("Choose a map system")));
        let open = egui::Popup::is_id_open(ui.ctx(), UiId::unique("coordinates-system-list"));
        let p = ui.painter();
        let fill = if r.hovered() || open { pal().hover_fill } else { pal().surface };
        p.rect_filled(rect, 6.0, fill);
        p.rect_stroke(rect, 6.0, Stroke::new(1.0, if open { pal().accent } else { pal().border }), egui::StrokeKind::Inside);
        let y = rect.center().y;
        match &info {
            Some(i) => {
                let code = p.layout_no_wrap(format!("EPSG:{}", i.code), egui::FontId::proportional(12.0), pal().accent_ink);
                let chip = egui::Rect::from_min_size(pos2(rect.left() + 10.0, y - 10.0), vec2(code.size().x + 16.0, 20.0));
                p.rect_filled(chip, 9.0, pal().select_fill);
                p.galley(pos2(chip.left() + 8.0, y - code.size().y / 2.0), code, pal().accent_ink);
                let name =
                    p.text(pos2(chip.right() + 10.0, y), egui::Align2::LEFT_CENTER, &i.name, egui::FontId::proportional(15.0), pal().text);
                let unit = tf("Unit: {}", &[&i.unit]);
                p.text(pos2(name.right() + 12.0, y), egui::Align2::LEFT_CENTER, unit, egui::FontId::proportional(12.5), pal().muted);
            }
            None => {
                let none = t("None: shared coordinates in metres, and no latitude or longitude. Choose one…");
                p.text(pos2(rect.left() + 12.0, y), egui::Align2::LEFT_CENTER, none, egui::FontId::proportional(13.0), pal().muted);
            }
        }
        let c = pos2(rect.right() - 16.0, y);
        let caret = if open {
            [c + vec2(-4.0, 2.0), c + vec2(4.0, 2.0), c + vec2(0.0, -3.0)]
        } else {
            [c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
        };
        p.add(egui::Shape::convex_polygon(caret.to_vec(), pal().icon, Stroke::NONE));
        if r.has_focus() {
            p.rect_stroke(rect, 6.0, crate::style::focus_ring(), egui::StrokeKind::Inside);
        }
        if ui
            .add_enabled(info.is_some(), Button::new(t("Clear")))
            .on_hover_text(t("No map system: shared coordinates in metres, and no latitude or longitude"))
            .clicked()
        {
            d.set_crs(None);
        }
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    });
    let r = r.inner;
    let id = UiId::unique("coordinates-system-list");
    let opened = r.clicked() && !egui::Popup::is_id_open(ui.ctx(), id);
    let mut picked: Option<(u32, Option<Place>)> = None;
    egui::Popup::from_toggle_button_response(&r)
        .id(id)
        .width(button.width())
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(button.width() - 16.0);
            let s = ui.add(
                TextEdit::singleline(&mut d.search)
                    .hint_text(t("A city, a country, an EPSG code or words of a name: São Paulo, Germany, 31983, UTM 23S"))
                    .desired_width(f32::INFINITY),
            );
            s.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, t("Find a map system")));
            if opened {
                s.request_focus();
            }
            d.find();
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt("coordinates-found")
                .max_height(360.0)
                .min_scrolled_height(360.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    if d.searched.is_empty() {
                        ui.label(RichText::new(t("Type where the project is, or the system's name or code.")).color(pal().muted));
                    } else if d.found.is_empty() && d.places.is_empty() {
                        ui.label(RichText::new(t("No place, and no projected system of EPSG's, matches.")).color(pal().muted));
                    }
                    if !d.places.is_empty() {
                        group_head(ui, msg!("Places"));
                        for (place, systems) in &d.places {
                            ui.add_space(2.0);
                            place_row(ui, place);
                            for (k, s) in systems.iter().enumerate() {
                                if found_row(ui, &s.info, d.code() == Some(s.info.code), Some(&place.name), Some(s.why), k == 0) {
                                    picked = Some((s.info.code, Some(place.clone())));
                                }
                            }
                        }
                    }
                    if !d.found.is_empty() {
                        group_head(ui, msg!("Systems"));
                        for i in &d.found {
                            if found_row(ui, i, d.code() == Some(i.code), None, None, false) {
                                picked = Some((i.code, None));
                            }
                        }
                    }
                });
        });
    if let Some((code, place)) = picked {
        match place {
            Some(p) => d.pick_for(code, &p),
            None => d.set_crs(Some(code)),
        }
        egui::Popup::close_id(ui.ctx(), id);
    }
}

/// A heading in the dropdown's list: Places, Systems.
fn group_head(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(t(title).to_uppercase()).size(11.0).strong().color(pal().muted));
    ui.add_space(2.0);
}

/// The world map, offline: Natural Earth's coastlines and borders on a plain latitude-longitude grid, every location a pin
/// (the active one in the accent), and the latitude and longitude typed as a cross. Dragged to pan, scrolled to zoom, and a
/// click puts the latitude and longitude there, for Place. A placeholder until a tile map.
fn world_map(ui: &mut Ui, d: &mut CoordinatesDialog) {
    let size = vec2(ui.available_width(), 300.0);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(Role::Unknown, true, t("World map")));
    if d.map_zoom < 0.0 {
        // A place picked: so many degrees across.
        d.map_zoom = rect.width() / -d.map_zoom;
    } else if d.map_zoom == 0.0 {
        // Fitted to show the whole world, or a continent round a place already set.
        d.map_zoom = if d.info().is_some() { rect.width() / 60.0 } else { rect.width() / 360.0 };
    }
    let fit = rect.width() / 360.0;
    if r.dragged() {
        let dv = r.drag_delta() / d.map_zoom;
        d.map_at = ((d.map_at.0 - dv.x).clamp(-180.0, 180.0), (d.map_at.1 + dv.y).clamp(-90.0, 90.0));
    }
    let to_px = |at: (f32, f32), zoom: f32, (lon, lat): (f32, f32)| {
        pos2(rect.center().x + (lon - at.0) * zoom, rect.center().y - (lat - at.1) * zoom)
    };
    let from_px = |at: (f32, f32), zoom: f32, p: egui::Pos2| (at.0 + (p.x - rect.center().x) / zoom, at.1 - (p.y - rect.center().y) / zoom);
    if let Some(hover) = r.hover_pos() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            // Zoomed about the cursor: the place under it stays under it.
            let under = from_px(d.map_at, d.map_zoom, hover);
            let zoom = (d.map_zoom * (scroll / 200.0).exp()).clamp(fit, fit * 400.0);
            d.map_at = (under.0 - (hover.x - rect.center().x) / zoom, under.1 + (hover.y - rect.center().y) / zoom);
            d.map_zoom = zoom;
        }
    }
    let (at, zoom) = (d.map_at, d.map_zoom);
    let p = ui.painter_at(rect);
    let sea = if crate::style::dark() { pal().surface.gamma_multiply(0.9) } else { egui::Color32::from_rgb(0xEE, 0xF4, 0xFA) };
    p.rect_filled(rect, CornerRadius::same(6), sea);
    // The graticule: every 30°, the equator a little darker.
    for k in -6..=6 {
        let deg = k as f32 * 30.0;
        let ink = Stroke::new(if k == 0 { 1.0 } else { 0.5 }, pal().border);
        let x = to_px(at, zoom, (deg, 0.0)).x;
        p.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], ink);
        if deg.abs() <= 90.0 {
            let y = to_px(at, zoom, (0.0, deg)).y;
            p.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], ink);
        }
    }
    let (coast, border) = (Stroke::new(1.1, pal().muted), Stroke::new(0.6, pal().border));
    for l in bimcraft_core::world::lines() {
        let pts: Vec<egui::Pos2> = l.points.iter().map(|q| to_px(at, zoom, *q)).collect();
        let bounds = egui::Rect::from_points(&pts);
        if !bounds.intersects(rect) {
            continue;
        }
        let stroke = if l.land { coast } else { border };
        if l.land {
            p.add(egui::Shape::closed_line(pts, stroke));
        } else {
            p.add(egui::Shape::line(pts, stroke));
        }
    }
    // The locations, as pins.
    if let Some(code) = d.code() {
        for (i, row) in d.rows.iter().enumerate() {
            let Ok((lon, lat)) = crs::to_wgs84(code, row.at.east, row.at.north) else { continue };
            let c = to_px(at, zoom, (lon as f32, lat as f32));
            if !rect.contains(c) {
                continue;
            }
            let ink = if i == d.active { pal().accent } else { pal().muted };
            p.circle(c, 5.5, ink, Stroke::new(1.5, pal().surface));
            p.text(c + vec2(8.0, -1.0), egui::Align2::LEFT_CENTER, &row.name, egui::FontId::proportional(11.5), pal().text);
        }
    }
    // The latitude and longitude typed: a cross.
    let typed = to_px(at, zoom, (d.lat_lon[1] as f32, d.lat_lon[0] as f32));
    if rect.contains(typed) {
        let s = Stroke::new(1.5, pal().error);
        p.line_segment([typed - vec2(6.0, 0.0), typed + vec2(6.0, 0.0)], s);
        p.line_segment([typed - vec2(0.0, 6.0), typed + vec2(0.0, 6.0)], s);
    }
    p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, pal().border), egui::StrokeKind::Inside);
    // What a click would set, and whose map it is.
    let credit = "Natural Earth";
    p.text(rect.right_bottom() - vec2(6.0, 4.0), egui::Align2::RIGHT_BOTTOM, credit, egui::FontId::proportional(10.0), pal().muted);
    if let Some(hover) = r.hover_pos() {
        let (lon, lat) = from_px(at, zoom, hover);
        let text = format!("{lat:.4}°, {lon:.4}°");
        p.text(rect.left_bottom() + vec2(6.0, -4.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::monospace(11.0), pal().text);
    }
    if r.clicked()
        && let Some(click) = r.interact_pointer_pos()
    {
        let (lon, lat) = from_px(at, zoom, click);
        d.lat_lon = [f64::from(lat.clamp(-90.0, 90.0)), f64::from(lon.clamp(-180.0, 180.0))];
    }
}

/// The converter: a point from one frame to another, through the draft.
fn convert_tab(ui: &mut Ui, d: &mut CoordinatesDialog) {
    note(
        ui,
        msg!(
            "A calculator for coordinates: type a point as one system gives it and read it in another. Use it to check a survey point against the model, to give a contractor or a consultant the site coordinates of a point you know in the model, or to find where a GPS reading falls in the building. It only calculates: nothing in the project changes. Lengths are in mm; latitude and longitude in degrees."
        ),
    );
    let combo = |ui: &mut Ui, salt: &str, label: &str, value: &mut Frame| {
        let l = ui.label(t(label));
        let shown = FRAMES.iter().find(|(f, _)| f == value).map_or("", |(_, n)| t(n));
        let c = ComboBox::from_id_salt(salt).selected_text(shown).width(220.0).show_ui(ui, |ui| {
            for (f, n) in FRAMES {
                ui.selectable_value(value, f, t(n));
            }
        });
        c.response.labelled_by(l.id);
    };
    ui.horizontal(|ui| {
        combo(ui, "coordinates-from", msg!("From"), &mut d.from);
        ui.add_space(12.0);
        if ui.button("⇄").on_hover_text(t("Swap")).clicked() {
            std::mem::swap(&mut d.from, &mut d.to);
        }
        ui.add_space(12.0);
        combo(ui, "coordinates-to", msg!("To"), &mut d.to);
    });
    ui.add_space(6.0);
    let axes = if d.from == Frame::Wgs84 {
        [msg!("Longitude"), msg!("Latitude"), msg!("Elevation")]
    } else {
        [msg!("X / East"), msg!("Y / North"), msg!("Z / Elevation")]
    };
    ui.horizontal(|ui| {
        for (k, label) in axes.iter().enumerate() {
            let l = ui.label(t(label));
            let r = ui.add(DragValue::new(&mut d.point[k]).speed(1.0).max_decimals(7));
            r.labelled_by(l.id);
            ui.add_space(8.0);
        }
    });
    ui.add_space(8.0);
    let (co, site) = (d.points(), d.site());
    let result = Frames { co: &co, site: &site }.convert(d.point, d.from, d.to);
    UiFrame::new().fill(pal().bar).corner_radius(CornerRadius::same(6)).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        match result {
            Ok(q) => {
                let text = if d.to == Frame::Wgs84 {
                    format!("{:.8}°, {:.8}°, {:.3}", q[0], q[1], q[2])
                } else {
                    format!("{:.3}, {:.3}, {:.3}", q[0], q[1], q[2])
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&text).monospace().size(16.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(t("Copy")).clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                    });
                });
            }
            Err(e) => {
                ui.label(RichText::new(e).color(pal().muted));
            }
        }
    });
}

impl BimApp {
    /// The Location window, while it's open.
    pub(crate) fn coordinates_window(&mut self, ctx: &Context) {
        let Some(mut d) = self.coordinates_dialog.take() else { return };
        if d.picking {
            // Stepped aside: the view has the point to pick. Another tool taken meanwhile brings the window back.
            if self.tool != crate::Tool::SpecifyPoint {
                d.picking = false;
            }
            self.coordinates_dialog = Some(d);
            return;
        }
        let units = self.session.model.units;
        let (mut ok, mut apply, mut cancel) = (false, false, false);
        let r = Modal::new(UiId::unique("coordinates"), t("Location"))
            .icon(crate::icons::Icon::Coordinates)
            .width(980.0)
            .min_height(560.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(6.0);
                    summary(ui, &mut d);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for (i, label) in TABS.iter().enumerate() {
                            if ui.selectable_label(d.tab == i, t(label)).clicked() {
                                d.tab = i;
                            }
                        }
                    });
                    ui.separator();
                    match d.tab {
                        0 => locations_tab(ui, &mut d),
                        1 => points_tab(ui, &mut d, units),
                        2 => map_tab(ui, &mut d),
                        MANAGE => manage_tab(ui, &mut d, units),
                        _ => convert_tab(ui, &mut d),
                    }
                    if let Some(error) = &d.error {
                        ui.add_space(6.0);
                        boxed_text(ui, "coordinates-error", pal().error, error, ERROR_HEIGHT);
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        apply = ui.button(t("Apply")).clicked();
                        cancel = ui.button(t("Cancel")).clicked();
                        ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                    });
                });
            });
        if d.picking {
            self.coordinates_dialog = Some(d);
            self.set_tool(crate::Tool::SpecifyPoint);
            return;
        }
        if d.confirm_reset {
            self.confirm_reset(ctx, &mut d);
        }
        if let Some(from) = d.acquire.take() {
            self.acquire_from(from);
            self.manage_done(&mut d);
        }
        if std::mem::take(&mut d.reset) {
            if self.run("coordinates", serde_json::json!({"reset": true})).is_some() {
                self.status = Status {
                    text: t("Coordinates reset: shared coordinates are the file's own.").into(),
                    error: false,
                    folders: Vec::new(),
                };
            }
            self.manage_done(&mut d);
        }
        if std::mem::take(&mut d.pick_acquire) {
            // The window goes; the tool picks in the view.
            self.set_tool(crate::Tool::Acquire);
            return;
        }
        if std::mem::take(&mut d.rotate_north) {
            // The window goes; the angle is picked on the plan, about the Project Base Point.
            self.set_tool(crate::Tool::RotateNorth { centre: P2(0.0, 0.0), start: None, place: false });
            return;
        }
        let failed = (ok || apply) && !self.apply_coordinates(&mut d, apply);
        if failed || !(ok || cancel || r.should_close()) {
            self.coordinates_dialog = Some(d);
        }
    }

    /// After Acquire or Reset from the Manage tab: the window shows the project's coordinates again, on that tab; a refusal
    /// stays in it.
    fn manage_done(&mut self, d: &mut CoordinatesDialog) {
        let said = self.status.error.then(|| self.status.text.clone());
        *d = CoordinatesDialog::new(&self.session.model);
        d.tab = MANAGE;
        d.error = said;
    }

    /// Reset Coordinates' question: Reset or Cancel, saying what it does.
    fn confirm_reset(&mut self, ctx: &Context, d: &mut CoordinatesDialog) {
        let links = self
            .session
            .model
            .elements
            .values()
            .filter(|e| matches!(e, Element::Link(l) if l.by != bimcraft_core::link::By::Manual))
            .count();
        let (mut yes, mut no) = (false, false);
        let r = Modal::new(UiId::unique("coordinates-reset"), t("Reset Coordinates"))
            .icon(crate::icons::Icon::Coordinates)
            .width(460.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.label(t("Reset the project's coordinates?"));
                    ui.add_space(4.0);
                    for line in [
                        msg!("The active location goes back on the internal origin: no offset, no turn, a scale of 1."),
                        msg!("The Project Base Point and the Survey Point go back on the internal origin."),
                        msg!("Nothing in the model moves, and the other locations and the map system stay."),
                    ] {
                        ui.label(RichText::new(format!("• {}", t(line))).color(pal().muted));
                    }
                    if links > 0 {
                        let n = links.to_string();
                        ui.label(
                            RichText::new(format!(
                                "• {}",
                                tf("{} links placed by base points or shared coordinates are pinned by origin where they stand.", &[&n])
                            ))
                            .color(pal().muted),
                        );
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(t("Undo brings it back.")).color(pal().muted));
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        no = ui.button(t("Cancel")).clicked();
                        yes = ui.button(t("Reset")).clicked();
                    });
                });
            });
        if yes {
            d.reset = true;
        }
        if yes || no || r.should_close() {
            d.confirm_reset = false;
        }
    }

    /// OK and Apply: the draft, as one undo step, all or nothing; a refusal keeps the window open, saying why in itself.
    fn apply_coordinates(&mut self, d: &mut CoordinatesDialog, apply: bool) -> bool {
        d.error = None;
        let done = d.commands(&self.session.model).and_then(|commands| {
            if commands.is_empty() {
                return Ok(());
            }
            self.exec_batch("Location", &commands).map(|_| ())
        });
        if let Err(e) = done {
            d.error = Some(e.clone());
            self.status = Status { text: e, error: true, folders: Vec::new() };
            return false;
        }
        self.status = Status::default();
        if apply {
            let tab = d.tab;
            *d = CoordinatesDialog::new(&self.session.model);
            d.tab = tab;
        }
        true
    }

    /// The status bar's read out of plan point `p` in shared coordinates, in the map system's unit (metres without one):
    /// none while shared coordinates are the file's own there.
    pub(crate) fn shared_readout(&self, p: P2) -> Option<String> {
        let m = &self.session.model;
        let q = m.frames().to_shared([p.0, p.1, 0.0]);
        let map = m.site().map();
        if (q[0] - p.0).abs() < 0.5 && (q[1] - p.1).abs() < 0.5 && map.is_none() {
            return None;
        }
        let grid = match map {
            Some(i) => (i.mm(), unit_symbol(&i.unit)),
            None => (1000.0, "m".into()),
        };
        Some(format!("E {}  N {}", shown(q[0], &grid), shown(q[1], &grid)))
    }

    /// Site's points the 3D view shows (as its Visibility/Graphics says), and where each is.
    pub(crate) fn points_in_3d(&self) -> Vec<(Point, [f64; 3])> {
        let m = &self.session.model;
        let Some(v) = self.active_3d() else { return Vec::new() };
        let Some(g) = bimcraft_core::graphics::graphics_of(m, v) else { return Vec::new() };
        let g = g.resolved(m);
        Point::ALL.into_iter().filter(|p| !g.hides(p.subcategory())).map(|p| (p, p.at(&m.coordinates))).collect()
    }

    /// The point selected alone, if the selection is one of the three (by its library id, as a view picks it).
    pub(crate) fn selected_point(&self) -> Option<Point> {
        match self.selection.as_slice() {
            [id] => Point::of(&self.session.model, *id),
            _ => None,
        }
    }

    /// The selected point moved by `by` (dragged, or the Move tool): the Project Base Point alone, nothing else moving; the
    /// Survey Point as its clip says (`survey_moves`); the Internal Origin never. Whether the selection was a point.
    pub(crate) fn move_point(&mut self, by: P2) -> bool {
        let Some(p) = self.selected_point() else { return false };
        let at = p.at(&self.session.model.coordinates);
        self.place_point(p, [at[0] + by.0, at[1] + by.1, at[2]]);
        true
    }

    /// Point `p` put at internal `to`, mm, by the `coordinates` command.
    pub(crate) fn place_point(&mut self, p: Point, to: [f64; 3]) {
        let how = if self.survey_moves == Move::System { "system" } else { "point" };
        match p {
            Point::Internal => {
                self.status = Status {
                    text: t(
                        "The Internal Origin is the file's own 0, 0, 0: it never moves. Move the Project Base Point or the Survey Point.",
                    )
                    .into(),
                    error: true,
                    folders: Vec::new(),
                }
            }
            Point::Base => {
                self.run("coordinates", json!({"base": to}));
            }
            Point::Survey => {
                self.run("coordinates", json!({"survey": to, "move": how}));
            }
        }
    }

    /// Manage > Location (LO): the window, on the project's coordinates as they are.
    pub(crate) fn open_location(&mut self) {
        self.coordinates_dialog = Some(CoordinatesDialog::new(&self.session.model));
    }

    /// Specify Coordinates at a Point (CP): the Location window, stepped aside at once for the point to be picked in the view; it
    /// comes back on Manage with the draft to review.
    pub(crate) fn specify_coordinates_pick(&mut self) {
        self.coordinates_dialog = Some(CoordinatesDialog::picking_a_point(&self.session.model));
        self.set_tool(crate::Tool::SpecifyPoint);
    }

    /// Properties for a point picked in a view: its name; where it is, internal (typed, it moves; the Internal Origin's
    /// fixed) and shared (in the map's unit); the angle to true north at the Project Base Point; the Survey Point's clip.
    pub(crate) fn point_properties(&mut self, ui: &mut Ui, p: Point) {
        let m = Arc::clone(&self.session.model);
        let co = &m.coordinates;
        let units = m.units;
        let at = p.at(co);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            crate::icons::paint(ui.painter(), crate::icons::Icon::Coordinates, rect, pal().icon);
            ui.label(RichText::new(t(p.name())).strong().size(14.0));
        });
        if let Some(id) = p.id(&m) {
            ui.label(RichText::new(tf("ID {}", &[&id.to_string()])).color(pal().muted).size(11.5));
        }
        ui.add_space(6.0);
        let mut to = at;
        let mut moved = false;
        Grid::new("point-properties").num_columns(2).spacing([10.0, 4.0]).striped(true).show(ui, |ui| {
            ui.label(RichText::new(t("Internal")).strong());
            ui.end_row();
            for (k, axis) in ["X", "Y", "Z"].iter().enumerate() {
                ui.label(*axis);
                if p == Point::Internal {
                    ui.label(units.length(at[k]));
                } else {
                    moved |= length_field(ui, &mut to[k], units, tf("Point {}", &[axis]));
                }
                ui.end_row();
            }
            let map = m.site().map();
            let grid = match &map {
                Some(i) => (i.mm(), unit_symbol(&i.unit)),
                None => (1000.0, "m".into()),
            };
            let shared = m.frames().to_shared(at);
            ui.label(RichText::new(t("Shared")).strong());
            ui.end_row();
            for (k, label) in [msg!("E/W"), msg!("N/S"), msg!("Elev")].iter().enumerate() {
                ui.label(t(label));
                ui.label(RichText::new(shown(shared[k], &grid)).monospace());
                ui.end_row();
            }
            if let Some(i) = &map
                && let Ok((lon, lat)) = crs::to_wgs84(i.code, shared[0], shared[1])
            {
                ui.label(t("Latitude, longitude"));
                ui.label(RichText::new(format!("{lat:.6}°, {lon:.6}°")).monospace());
                ui.end_row();
            }
            if p == Point::Base {
                ui.label(t("Angle to True North"));
                let mut a = m.site().rotation;
                if angle_field(ui, &mut a, t("Point angle to true north").to_string()) {
                    self.run("location", json!({"name": co.active, "angle": a}));
                }
                ui.end_row();
            }
        });
        if p == Point::Survey {
            ui.add_space(6.0);
            ui.label(RichText::new(t("When it moves")).strong());
            for (how, label) in [(Move::Point, msg!("Move the point only")), (Move::System, msg!("Move the shared coordinates with it"))] {
                if ui.radio(self.survey_moves == how, t(label)).clicked() {
                    self.survey_moves = how;
                }
            }
        }
        if moved && to.iter().all(|v| v.is_finite()) {
            self.place_point(p, to);
        }
    }

    /// Specify Coordinates at a Point: the point picked in the view, internal mm, takes the shared coordinates typed; the
    /// window comes back with the draft worked out, to review.
    pub(crate) fn specify_at(&mut self, at: [f64; 3]) {
        if let Some(d) = &mut self.coordinates_dialog {
            d.specify_at = at;
            d.specify();
            d.picking = false;
        }
        self.tool = crate::Tool::Modify;
        self.status = Status::default();
    }

    /// Esc while Specify Coordinates picks: back to the window, nothing changed.
    pub(crate) fn stop_specify_pick(&mut self) -> bool {
        match &mut self.coordinates_dialog {
            Some(d) if d.picking => {
                d.picking = false;
                self.tool = crate::Tool::Modify;
                self.status = Status::default();
                true
            }
            _ => false,
        }
    }

    /// Rotate Project North, the tool's end: by `angle` (or the active location's, Align with True North), about `about`
    /// (else the Project Base Point); then back to Modify.
    pub(crate) fn rotate_project_north(&mut self, angle: Option<f64>, about: Option<P2>) {
        let mut p = match angle {
            Some(a) => json!({"angle": a}),
            None => json!({"true_north": true}),
        };
        if let Some(c) = about {
            p["about"] = json!([c.0, c.1]);
        }
        if self.run("rotate_project_north", p).is_some() {
            self.set_tool(crate::Tool::Modify);
        }
    }
}

/// A point's mark on the screen at `c`, as plans draw it: the Internal Origin's red x and green y arrows, the Project Base
/// Point's circled cross, the Survey Point's circled triangle; in the selection's colour when `lit`.
pub(crate) fn paint_point(p: &egui::Painter, c: egui::Pos2, point: Point, lit: bool) {
    let blue = if lit { crate::style::canvas_pal().accent } else { egui::Color32::from_rgb(40, 80, 170) };
    let s = Stroke::new(if lit { 2.0 } else { 1.5 }, blue);
    match point {
        Point::Internal => {
            for (ink, d) in
                [(egui::Color32::from_rgb(200, 40, 40), vec2(1.0, 0.0)), (egui::Color32::from_rgb(30, 150, 60), vec2(0.0, -1.0))]
            {
                let ink = if lit { blue } else { ink };
                let tip = c + d * 24.0;
                let across = vec2(-d.y, d.x);
                p.line_segment([c, tip], Stroke::new(1.5, ink));
                p.line_segment([tip, tip - d * 6.0 + across * 3.5], Stroke::new(1.5, ink));
                p.line_segment([tip, tip - d * 6.0 - across * 3.5], Stroke::new(1.5, ink));
            }
        }
        Point::Base => {
            p.circle_stroke(c, 9.0, s);
            let k = 9.0 * std::f32::consts::FRAC_1_SQRT_2;
            p.line_segment([c + vec2(-k, -k), c + vec2(k, k)], s);
            p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], s);
        }
        Point::Survey => {
            p.circle_stroke(c, 9.0, s);
            let h = 7.2;
            p.add(egui::Shape::closed_line(vec![c + vec2(0.0, -h), c + vec2(h * 0.87, h * 0.5), c + vec2(-h * 0.87, h * 0.5)], s));
        }
    }
}
