//! The Site tab (Revit's Massing & Site): the ground (`toposolid.rs`) and what stands round the site (Import from
//! OpenStreetMap, Build Shell). Where the project is on Earth is Manage > Location's (`coordinates.rs`): these fetch round the active site's place.
//!
//! Every button runs a command. The ones that go to the network (`fetch_osm`, `fetch_elevation`, `osm_floor_plans`) do it on a thread of its own, as reading a Revit
//! file does: the thread asks the fetcher the session holds, and what it brings is handed back to the unchanged command through
//! [`Prefetched`], so one validation, one undo step and one report, and the window never waits on the network.

mod contour_display;
pub(crate) mod creeper;
pub(crate) mod curb_pick;
mod excavate;
pub(crate) mod flat;
mod hardscape;
mod in3d;
mod irrigation;
mod irrigation_check;
mod landscape;
pub(crate) mod limits;
mod map;
mod plans;
pub(crate) mod planting;
mod scanned;
mod shell;
mod stormwater;
mod surface;
mod toposolid;
mod toposurface;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use bimcraft_core::geo::{self, Bbox, Layers, Prefetched, Reply};
use bimcraft_core::places;
use bimcraft_i18n::msg;
use egui::{Align, Button, Context, Grid, Id as UiId, Layout, Response, RichText, ScrollArea, TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::properties::number;
use crate::style::pal;
use crate::{BimApp, Icon, big_button, panel};
use bimcraft_core::model::{Element, Id, Model};

/// What a fetch brought, from its thread.
enum Fetched {
    /// Buildings: the query asked and its reply.
    Osm { query: String, reply: Reply },
    /// The ground's heights: the zoom and the tiles.
    Heights { zoom: u8, tiles: geo::HeightTiles },
}

/// A fetch running: over which box, with which command's parameters, and its answer when it comes.
struct Job {
    bbox: Bbox,
    /// The command the answer is handed to: `fetch_osm`, `fetch_elevation` or `osm_floor_plans`.
    command: &'static str,
    params: Value,
    /// The Overpass query it asks with, for a fetch of buildings; none for one of heights.
    query: Option<String>,
    /// How many tiles of heights have come, of how many.
    progress: Arc<(AtomicUsize, usize)>,
    /// Set by Cancel, so the thread asks for no more tiles.
    stopped: Arc<AtomicBool>,
    /// The `location` a site with no place on Earth is given, run with the import as one undo step once the fetch has come.
    location: Option<Value>,
    answer: Receiver<Result<Fetched, String>>,
}

/// The box for Import from OpenStreetMap and for Terrain from Elevation Data: the area, and what the command takes.
pub(crate) struct AreaBox {
    /// The ground's heights are fetched, not the buildings.
    terrain: bool,
    /// How far apart the heights are.
    spacing: String,
    /// The ground at the origin is the project's zero, rather than the height the site has.
    at_ground: bool,
    /// A distance round the origin, or a box typed.
    around: bool,
    radius: String,
    south: String,
    west: String,
    north: String,
    east: String,
    default_height: String,
    level_height: String,
    /// When the site has no place on Earth yet, the projected CRS chosen for the bbox's centre.
    selected_crs: Option<u32>,
    /// The building a link on the map named (its id and name), and whether it alone is made.
    building: Option<(String, String)>,
    only: bool,
    error: Option<String>,
}

/// What a fetch or a calculation says when it is done: kept in a box until it is closed.
pub(crate) struct Said {
    title: String,
    lines: Vec<String>,
    credit: Option<String>,
    /// The Overpass query a fetch asked with.
    query: Option<String>,
    /// The masses an import made or updated, which Build Shell is offered for.
    masses: Vec<u64>,
    /// Whether Indoor Plans is offered for them too: they are few enough buildings.
    plans: bool,
}

/// The Site tab's state.
#[derive(Default)]
pub(crate) struct Site {
    area: Option<AreaBox>,
    job: Option<Job>,
    said: Option<Said>,
    /// The map an area is picked on.
    map: Option<map::MapBox>,
    /// The Build Shell box.
    shell: Option<shell::ShellBox>,
    /// The Indoor Plans box.
    plans: Option<plans::PlansBox>,
    /// The Create from Import box.
    import: Option<toposolid::ImportBox>,
    /// The Simplify Surface box.
    simplify: Option<toposolid::SimplifyBox>,
    /// The Graded Region box.
    pub(crate) graded: Option<toposolid::GradedBox>,
    /// The Excavate box, and the steepness last typed in it, kept while the app runs.
    pub(crate) excavate: Option<excavate::ExcavateBox>,
    excavate_slope: String,
    /// The Import LandXML box.
    landxml: Option<toposurface::LandXmlBox>,
    /// The Toposurface from Point Cloud box.
    cloud_ground: Option<scanned::CloudGroundBox>,
    /// The Edit Bands box of the view's analysis colours.
    bands: Option<surface::BandsBox>,
    /// The stormwater boxes: Flow Spacing, Catchments and Drainage Check.
    pub(crate) flow_spacing: Option<stormwater::SpacingBox>,
    pub(crate) catchments: Option<stormwater::CatchmentsBox>,
    pub(crate) drainage: Option<stormwater::DrainageBox>,
    /// Grade Between Points' slope, percent, as typed on the Options Bar; blank, the ground's own between the two ends.
    pub(crate) grade_slope: String,
    /// Floor from Toposolid's offset over the ground, as typed on the Options Bar.
    pub(crate) floor_offset: String,
    /// Hardscape's Options Bar: its width and its offset.
    pub(crate) hardscape: hardscape::HardscapeOptions,
    /// What a new plant or planting area takes from the Options Bar.
    pub(crate) planting: planting::PlantingOptions,
    /// What a new creeper takes from it.
    pub(crate) creeper: creeper::CreeperOptions,
    /// The Site Check box.
    pub(crate) limits: Option<limits::LimitsBox>,
    /// The Flat Contours box.
    pub(crate) flat: Option<flat::FlatBox>,
    /// A toposolid type's Contour Display.
    contours: Option<contour_display::ContourDisplay>,
    /// Sub-Divide's offset, mm: how far a new sub-division's top stands over its toposolid's (Revit's Sub-Divide Offset),
    /// kept for the next one.
    subdivide_offset: f64,
    /// The Landscape panel's boxes.
    landscape: landscape::Landscape,
    /// The Irrigation Pipe tool's Follow Ground and Depth.
    pub(crate) irrigation: irrigation::IrrigationOptions,
    /// The Irrigation Check box.
    pub(crate) irrigation_check: Option<irrigation_check::CheckBox>,
    /// The contour label line Tab picked on the toposolid selected alone: the toposolid and the line's place in its
    /// `labels`. Delete takes that line away, never the toposolid.
    pub(crate) label_picked: Option<(Id, usize)>,
    /// Toposolid By Points' Options Bar: each point's elevation, in the project's units, and whether it is absolute
    /// (counted from the project's zero) rather than relative to the level.
    pub(crate) points_elevation: String,
    pub(crate) points_absolute: bool,
    /// Toposolid By Points' outline: the convex hull (off), or a concave hull (on).
    pub(crate) points_concave: bool,
}

/// The toposolid whose contour label lines Tab steps through: the one selected alone, when it is under the cursor; or,
/// with nothing selected and no tool running, the one the cursor is on.
pub(crate) fn labelled_toposolid(m: &Model, selection: &[Id], under: &[Id], on_cursor: Option<Id>, free: bool) -> Option<Id> {
    let labelled = |id: &Id| matches!(m.elements.get(*id), Some(Element::Toposolid(t)) if !t.labels.is_empty());
    match selection {
        [id] if under.contains(id) && labelled(id) => Some(*id),
        [] if free => on_cursor.filter(labelled),
        _ => None,
    }
}

/// The label line Tab picks next on toposolid `id`, of those under the cursor (`list`): the first, then each after the one
/// held; none after the last, so Tab goes on to what else is there.
pub(crate) fn next_label(now: Option<(Id, usize)>, id: Id, list: &[usize]) -> Option<(Id, usize)> {
    let at = now.filter(|(of, _)| *of == id).and_then(|(_, i)| list.iter().position(|x| *x == i));
    list.get(at.map_or(0, |i| i + 1)).map(|i| (id, *i))
}

/// The contour label line Tab picked (`picked`, while its toposolid alone is `selection`), marked: the line across the
/// contours, lit, a dot at each end.
pub(crate) fn mark_label(
    p: &egui::Painter,
    m: &Model,
    picked: Option<(Id, usize)>,
    selection: &[Id],
    screen: impl Fn(bimcraft_core::geom::P2) -> egui::Pos2,
) {
    let Some((id, i)) = picked.filter(|(id, _)| selection == [*id]) else { return };
    let Some(Element::Toposolid(t)) = m.elements.get(id) else { return };
    let Some(l) = t.labels.get(i) else { return };
    let color = crate::curtain::picked_part_color();
    let (a, b) = (screen(l.a), screen(l.b));
    p.add(egui::Shape::line(vec![a, b], egui::Stroke::new(2.5, color)));
    for end in [a, b] {
        p.circle_filled(end, 3.5, color);
    }
}

/// A query shown as it goes out: monospace, selectable, with a button that copies it.
fn query_view(ui: &mut Ui, query: &str) {
    ScrollArea::vertical().id_salt("site-query-text").max_height(120.0).show(ui, |ui| {
        ui.label(RichText::new(query).monospace().size(11.0));
    });
    if ui.small_button(t("Copy")).clicked() {
        ui.ctx().copy_text(query.to_string());
    }
}

fn text_field(ui: &mut Ui, label: &str, value: &mut String, hint: &str) -> Response {
    let l = ui.label(t(label));
    let r = ui.add_sized([220.0, 20.0], TextEdit::singleline(value).hint_text(hint)).labelled_by(l.id);
    ui.end_row();
    r
}

/// A number typed, or what to say about it.
fn typed(text: &str, what: &str) -> Result<f64, String> {
    number(text).ok_or_else(|| tf("{}: `{}` is not a number", &[t(what), text.trim()]))
}

/// What the site tools say when the project's site has no place on Earth yet.
fn no_place() -> String {
    t("The project's site has no place on Earth yet: give it a map system and its latitude and longitude in Manage > Project Location > Location first.")
        .to_string()
}

/// The `location` that places a site with none at the centre of `bbox`, on map system `code`.
fn location_params(site: &str, bbox: &Bbox, code: u32) -> Value {
    let (lon, lat) = ((bbox.west + bbox.east) * 0.5, (bbox.south + bbox.north) * 0.5);
    json!({"name": site, "crs": format!("EPSG:{code}"), "latitude": lat, "longitude": lon})
}

/// The window's main button, in the accent: whether it was clicked.
fn primary(ui: &mut Ui, label: &str, tip: &str) -> bool {
    ui.add(crate::popup::primary(t(label))).on_hover_text(t(tip)).clicked()
}

/// Runs `work` on a thread of its own, waking the window when it is over: where its answer comes.
fn fetch_apart(
    ctx: &Context,
    work: impl FnOnce() -> Result<Fetched, String> + Send + 'static,
) -> Result<Receiver<Result<Fetched, String>>, String> {
    let (send, answer) = channel();
    let wake = ctx.clone();
    std::thread::Builder::new()
        .name("site-fetch".into())
        .spawn(move || {
            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err("the fetcher stopped on this request".to_string()));
            let _ = send.send(got);
            wake.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(answer)
}

impl BimApp {
    /// Whether a fetch is running.
    pub fn fetching(&self) -> bool {
        self.site.job.is_some()
    }

    /// The Site tab's Context panel: what stands round the site.
    pub(crate) fn site_panels(&mut self, ui: &mut Ui) {
        panel(ui, msg!("Context"), |ui| {
            let tip =
                msg!("Import from OpenStreetMap: the buildings round the site's place, fetched from Overpass, as masses on the ground");
            if big_button(ui, Icon::FromMap, "Import from OpenStreetMap", self.site.area.as_ref().is_some_and(|b| !b.terrain), tip)
                .clicked()
            {
                self.open_area(false);
            }
            let tip = msg!(
                "Build Shell: the outer walls, a floor at each storey, the roof and the doors of the selected buildings, as their OpenStreetMap tags describe them"
            );
            if big_button(ui, Icon::Shell, "Build Shell", self.site.shell.is_some(), tip).clicked() {
                self.open_shell();
            }
            let tip = msg!(
                "Indoor Plans: the storeys, rooms, corridors, columns and doors OpenStreetMap maps inside the selected buildings, fetched from Overpass"
            );
            if big_button(ui, Icon::Plan, "Indoor Plans", self.site.plans.is_some(), tip).clicked() {
                self.open_plans();
            }
        });
    }

    // ---- The area to fetch ----

    /// Import Toposurface > From Elevation Data: the ground's heights round the site.
    pub(crate) fn open_terrain(&mut self) {
        self.open_area(true);
    }

    fn open_area(&mut self, terrain: bool) {
        let units = self.session.model.units;
        // A distance round the origin needs the site's place; with none, the area is a box, drawn on the map or typed.
        let placed = geo::Projector::of(&self.session.model).is_ok();
        let height = self.session.model.site().height;
        self.site.area = Some(AreaBox {
            terrain,
            spacing: units.length(bimcraft_core::site::heights::SPACING),
            at_ground: height == 0.0,
            around: placed,
            radius: "500".into(),
            south: String::new(),
            west: String::new(),
            north: String::new(),
            east: String::new(),
            default_height: units.length(6000.0),
            level_height: units.length(3000.0),
            selected_crs: None,
            building: None,
            only: false,
            error: None,
        });
    }

    /// Projected CRSs proposed for `(lon, lat)`, ordered from the most recent national/regional grid to older/global fallbacks.
    fn proposed_crs(&self, lon: f64, lat: f64) -> Vec<(u32, String, String)> {
        places::systems_near(lon, lat).into_iter().map(|s| (s.info.code, s.info.name, t(s.why).to_string())).collect()
    }

    /// The box the area says: a distance round the origin, or four typed degrees; and small enough.
    fn area_bbox(&self, b: &AreaBox) -> Result<Bbox, String> {
        let bbox = if b.around {
            let (lon, lat) = geo::Projector::of(&self.session.model).and_then(|p| p.origin()).map_err(|_| no_place())?;
            let metres = typed(&b.radius, "Distance round the origin (m)")?;
            Bbox::around(lon, lat, metres)?
        } else {
            Bbox::new(
                typed(&b.south, "South (°)")?,
                typed(&b.west, "West (°)")?,
                typed(&b.north, "North (°)")?,
                typed(&b.east, "East (°)")?,
            )?
        };
        bbox.check_area()?;
        Ok(bbox)
    }

    fn area_window(&mut self, ctx: &Context) {
        // While a fetch runs, its own box is the only one: the area box is back, with what went wrong, if it did.
        if self.site.job.is_some() {
            return;
        }
        let Some(b) = self.site.area.as_ref() else { return };
        let title = if b.terrain { t("Terrain from Elevation Data") } else { t("Import from OpenStreetMap") };
        let offline = self.session.geo.is_none();
        let area = self.area_bbox(b);
        let live = area.as_ref().map(|x| x.area_km2()).map_err(Clone::clone);
        let area = area.ok();
        let needs_place = geo::Projector::of(&self.session.model).is_err();
        let proposed = if needs_place {
            area.map(|x| self.proposed_crs((x.west + x.east) * 0.5, (x.south + x.north) * 0.5)).unwrap_or_default()
        } else {
            Vec::new()
        };
        let unit = self.session.model.units.name();
        let Some(b) = self.site.area.as_mut() else { return };
        if needs_place {
            b.around = false;
        }
        if needs_place && !proposed.is_empty() && !b.selected_crs.is_some_and(|c| proposed.iter().any(|(p, _, _)| *p == c)) {
            b.selected_crs = Some(proposed[0].0);
        }
        let mut pick = None;
        let (mut ok, mut close) = (false, false);
        let r = Modal::new(UiId::unique("site-area"), title).icon(crate::icons::Icon::FromMap).width(480.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                if offline {
                    ui.label(
                        RichText::new(t(
                            "This BIMCraft has no network access (BIMCRAFT_NO_NETWORK is set, or it runs in a sandbox that has none).",
                        ))
                        .color(pal().error),
                    );
                    ui.add_space(6.0);
                }
                if needs_place {
                    // First run: nothing to measure a distance from, so the map is the way in.
                    ui.label(t(
                        "No site location is set. Draw the area on the map, or type a box of degrees: the site is placed at its centre.",
                    ));
                    ui.add_space(4.0);
                    if primary(ui, "Pick on Map…", "Draw the box on a map") {
                        pick = Some(map::Pick::Area);
                    }
                    ui.add_space(4.0);
                } else {
                    ui.radio_value(&mut b.around, true, t("A distance round the project's origin"));
                    ui.radio_value(&mut b.around, false, t("A box of degrees"));
                    if ui.button(t("Pick on Map…")).on_hover_text(t("Draw the box on a map")).clicked() {
                        pick = Some(map::Pick::Area);
                    }
                }
                ui.add_space(4.0);
                Grid::new("site-area-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    if b.around {
                        text_field(ui, "Distance round the origin (m)", &mut b.radius, "500");
                    } else {
                        text_field(ui, "South (°)", &mut b.south, "-23.56");
                        text_field(ui, "West (°)", &mut b.west, "-46.64");
                        text_field(ui, "North (°)", &mut b.north, "-23.54");
                        text_field(ui, "East (°)", &mut b.east, "-46.62");
                    }
                    if b.terrain {
                        text_field(ui, "A height every", &mut b.spacing, unit)
                            .on_hover_text(t("Most of the world's data has a height about every 30 m; some countries' every 10 m or finer"));
                    } else {
                        text_field(ui, "Height of a building with none", &mut b.default_height, unit);
                        text_field(ui, "Height of a level", &mut b.level_height, unit);
                    }
                });
                if b.terrain {
                    ui.add_space(4.0);
                    ui.label(t("The project's zero"));
                    ui.radio_value(&mut b.at_ground, true, t("The ground at the project's origin"));
                    ui.radio_value(&mut b.at_ground, false, t("The height above the sea the site has in Location"));
                }
                ui.add_space(6.0);
                match &live {
                    Ok(km2) => ui.label(
                        RichText::new(tf("{} km² (at most {})", &[&format!("{km2:.2}"), &geo::MAX_FETCH_AREA_KM2.to_string()]))
                            .color(pal().muted),
                    ),
                    Err(e) => ui.label(RichText::new(e).color(pal().muted)),
                };
                if needs_place {
                    ui.add_space(6.0);
                    ui.label(RichText::new(t("Projected coordinate system")).strong());
                    if proposed.is_empty() {
                        ui.label(
                            RichText::new(t("Give the area first: the systems offered are the ones for its place.")).color(pal().muted),
                        );
                    } else {
                        for (code, name, why) in &proposed {
                            ui.horizontal(|ui| {
                                ui.radio_value(&mut b.selected_crs, Some(*code), format!("EPSG:{code} — {name}"));
                                ui.label(RichText::new(why).color(pal().muted).small());
                            });
                        }
                    }
                    // What Fetch will do to the site, said before it does it.
                    if let (Some(x), Some(code)) = (area, b.selected_crs) {
                        let (lon, lat) = ((x.west + x.east) * 0.5, (x.south + x.north) * 0.5);
                        ui.add_space(4.0);
                        let said = if b.terrain {
                            msg!("The site location will be set to {}, {}, EPSG:{}, in the same undo step as the terrain.")
                        } else {
                            msg!("The site location will be set to {}, {}, EPSG:{}, in the same undo step as the buildings.")
                        };
                        ui.label(tf(said, &[&format!("{lat:.6}"), &format!("{lon:.6}"), &code.to_string()]));
                    }
                }
                if let Some((id, name)) = b.building.as_ref().filter(|_| !b.around && !b.terrain) {
                    ui.add_space(4.0);
                    let label = if name.is_empty() { tf("Only this building: {}", &[id]) } else { tf("Only this building: {}, {}", &[id, name]) };
                    ui.checkbox(&mut b.only, label);
                }
                // What will be asked of Overpass, as it will be asked: it follows the area and the check above.
                ui.add_space(6.0);
                if b.terrain {
                    ui.label(
                        RichText::new(t(
                            "The heights come from Terrain Tiles, open data on AWS, and make a toposurface. They are for context, not for a survey: trees and roofs may be in them.",
                        ))
                        .color(pal().muted),
                    );
                } else {
                    egui::CollapsingHeader::new(t("Overpass query")).id_salt("site-query").default_open(true).show(ui, |ui| match area {
                        Some(x) => query_view(ui, &geo::overpass_query(&x, Layers::default())),
                        None => {
                            ui.label(RichText::new(t("Give the area first: the query is made from its box.")).color(pal().muted));
                        }
                    });
                }
                if let Some(e) = &b.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(e).color(pal().error));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Cancel")).clicked();
                    ok = ui.add_enabled(!offline && live.is_ok(), Button::new(t("Fetch"))).clicked();
                });
            });
        });
        if ok {
            self.start_fetch(ctx);
        } else if close || r.should_close() {
            self.site.area = None;
        } else if let Some(pick) = pick {
            self.open_map(pick);
        }
    }

    // ---- The fetch ----

    /// Starts the fetch the area box describes, on a thread; the box stays until it is over (its refusals appear in it).
    fn start_fetch(&mut self, ctx: &Context) {
        let Some(b) = self.site.area.as_ref() else { return };
        let units = self.session.model.units;
        let built = (|| -> Result<(Bbox, Value), String> {
            let bbox = self.area_bbox(b)?;
            let mut params = json!({"bbox": bbox.as_array()});
            if b.terrain {
                let every = units.parse(&b.spacing).ok_or_else(|| tf("A height every: `{}` is not a length", &[b.spacing.trim()]))?;
                params["spacing"] = json!(every);
                params["zero"] = json!(if b.at_ground { "ground" } else { "site" });
                return Ok((bbox, params));
            }
            if !b.default_height.trim().is_empty() {
                params["default_height"] = json!(
                    units
                        .parse(&b.default_height)
                        .ok_or_else(|| tf("Height of a building with none: `{}` is not a length", &[b.default_height.trim()]))?
                );
            }
            if !b.level_height.trim().is_empty() {
                params["level_height"] = json!(
                    units.parse(&b.level_height).ok_or_else(|| tf("Height of a level: `{}` is not a length", &[b.level_height.trim()]))?
                );
            }
            if let Some((id, _)) = b.building.as_ref().filter(|_| b.only && !b.around) {
                params["only"] = json!(id);
            }
            Ok((bbox, params))
        })();
        let (bbox, params) = match built {
            Ok(x) => x,
            Err(e) => return self.area_error(e),
        };
        // A site with no place on Earth is given one with the import, once the fetch has come: a fetch cancelled or failed
        // leaves the site as it was.
        let location = if geo::Projector::of(&self.session.model).is_err() {
            let Some(code) = b.selected_crs else {
                return self.area_error(no_place());
            };
            Some(location_params(&self.session.model.coordinates.active, &bbox, code))
        } else {
            None
        };
        let Some(geo) = self.session.geo.clone() else {
            return self.area_error(t("This BIMCraft has no network access.").to_string());
        };
        if self.site.job.is_some() {
            return;
        }
        // What a fetch of heights will ask for, known now: a refusal costs no fetch.
        let spacing = params["spacing"].as_f64().filter(|_| b.terrain);
        let wanted = match spacing.map(|s| bimcraft_core::site::heights::tiles_wanted(&bbox, s)).transpose() {
            Ok(w) => w,
            Err(e) => return self.area_error(e),
        };
        let progress = Arc::new((AtomicUsize::new(0), wanted.as_ref().map_or(0, |(_, all)| all.len())));
        let stopped = Arc::new(AtomicBool::new(false));
        let (told, stop) = (progress.clone(), stopped.clone());
        let query = wanted.is_none().then(|| geo::overpass_query(&bbox, Layers::default()));
        let asks = query.clone();
        let wake = ctx.clone();
        let command = if wanted.is_some() { "fetch_elevation" } else { "fetch_osm" };
        let answer = fetch_apart(ctx, move || {
            if let Some((zoom, all)) = wanted {
                let mut tiles = geo::HeightTiles::new();
                for (x, y) in all {
                    if stop.load(Ordering::Relaxed) {
                        return Err("cancelled".to_string());
                    }
                    tiles.insert((x, y), geo.heights(zoom, x, y)?);
                    told.0.fetch_add(1, Ordering::Relaxed);
                    wake.request_repaint();
                }
                return Ok(Fetched::Heights { zoom, tiles });
            }
            let query = asks.unwrap_or_default();
            geo.overpass(&bbox, &query).map(|reply| Fetched::Osm { query, reply })
        });
        match answer {
            Ok(answer) => self.site.job = Some(Job { bbox, command, params, query, progress, stopped, location, answer }),
            Err(e) => self.area_error(e),
        }
    }

    fn area_error(&mut self, e: String) {
        if let Some(b) = self.site.area.as_mut() {
            b.error = Some(e);
        }
    }

    /// What went wrong with a fetch for `command`, in the box that asked for it.
    fn fetch_error(&mut self, command: &str, e: String) {
        match self.site.plans.as_mut().filter(|_| command == "osm_floor_plans") {
            Some(b) => b.error = Some(e),
            None => self.area_error(e),
        }
    }

    /// Takes what the fetch brought, when it has come, and runs the command over it.
    pub(crate) fn poll_site(&mut self, ctx: &Context) {
        let Some(job) = &self.site.job else { return };
        let answer = match job.answer.try_recv() {
            Ok(a) => a,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("the fetch stopped without an answer".to_string()),
        };
        let Some(job) = self.site.job.take() else { return };
        let command = job.command;
        let fetched = match answer {
            Ok(f) => f,
            Err(e) => return self.fetch_error(command, e),
        };
        let Some(real) = self.session.geo.clone() else {
            return self.fetch_error(command, t("This BIMCraft has no network access.").to_string());
        };
        let held = Prefetched::new(real.clone(), job.bbox);
        let held = match fetched {
            Fetched::Osm { query, reply } => held.with_osm(query, reply),
            Fetched::Heights { zoom, tiles } => held.with_heights(zoom, tiles),
        };
        // The unchanged command, over what was fetched; the real fetcher comes back whatever it says.
        self.session.geo = Some(std::sync::Arc::new(held));
        // The site's place, where it had none, and the buildings: one undo step, all or nothing.
        let out = match job.location {
            Some(location) => {
                self.exec_batch(command, &[("location", location), (command, job.params)]).map(|mut all| all.pop().unwrap_or(Value::Null))
            }
            None => self.exec(command, &job.params),
        };
        self.session.geo = Some(real);
        match out {
            Ok(v) => {
                self.status = crate::Status::default();
                match command {
                    "osm_floor_plans" => return self.say_plans(&v),
                    "fetch_elevation" => self.say_terrain(&v),
                    _ => self.say_fetched(&v),
                }
                self.site.area = None;
            }
            Err(e) => self.fetch_error(command, e),
        }
    }

    /// The box that says what terrain came in, and the credits its data is owed. The surface is selected.
    fn say_terrain(&mut self, v: &Value) {
        let units = self.session.model.units;
        let n = |k: &str| v[k].as_u64().unwrap_or(0).to_string();
        let mut lines = vec![tf("A toposurface of {} points", &[&n("points")])];
        if let (Some(lo), Some(hi)) = (v["top"][0].as_f64(), v["top"][1].as_f64()) {
            lines.push(tf("From {} to {} over the project's zero", &[&units.length_with_unit(lo), &units.length_with_unit(hi)]));
        }
        if let Some(h) = v["zero_height_m"].as_f64() {
            lines.push(tf("The project's zero is {} m above the sea", &[&format!("{h:.1}")]));
        }
        lines.push(t("Create Toposolid, on the Modify tab, makes ground to edit from it.").to_string());
        self.selection = v["id"].as_u64().into_iter().collect();
        let credit = v["attribution"].as_str().map(str::to_string);
        self.site.said = Some(Said {
            title: t("Terrain from Elevation Data").to_string(),
            lines,
            credit,
            query: None,
            masses: Vec::new(),
            plans: false,
        });
        self.fit();
    }

    /// The box that says what a fetch did, and the credit its data is owed.
    fn say_fetched(&mut self, v: &Value) {
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        let mut lines = Vec::new();
        lines.push(tf(
            "{} buildings made, {} updated, {} left out",
            &[&n("made").to_string(), &n("updated").to_string(), &n("skipped").to_string()],
        ));
        if n("defaulted_height") > 0 {
            lines.push(tf("{} used the default height", &[&n("defaulted_height").to_string()]));
        }
        if n("courtyards_filled") > 0 {
            lines.push(tf("{} courtyards filled in", &[&n("courtyards_filled").to_string()]));
        }
        if n("pieces") > 0 {
            lines.push(tf(
                "{} buildings with courtyards cut into {} pieces that leave them open",
                &[&n("pieces_of").to_string(), &n("pieces").to_string()],
            ));
        }
        if n("outlines_replaced") > 0 {
            lines.push(tf("{} outlines replaced by their building parts", &[&n("outlines_replaced").to_string()]));
        }
        if n("entrances") > 0 {
            lines.push(tf("{} entrances and exits placed on their buildings", &[&n("entrances").to_string()]));
        }
        if n("entrances_unplaced") > 0 {
            lines.push(tf("{} entrances are not on any building", &[&n("entrances_unplaced").to_string()]));
        }
        if n("outlines_kept") > 0 {
            lines.push(tf("{} outlines kept: their parts cover too little of them", &[&n("outlines_kept").to_string()]));
        }
        if let Some(r) = v["skipped_by_reason"].as_object() {
            for (why, count) in r {
                lines.push(format!("{count} × {why}"));
            }
        }
        let title = t("Import from OpenStreetMap").to_string();
        let credit = v["attribution"].as_str().map(str::to_string);
        let query = v["fetched"]["query"].as_str().map(str::to_string);
        // What it made or updated is selected, for Build Shell.
        let masses: Vec<u64> = v["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
        if !masses.is_empty() {
            self.selection = masses.clone();
        }
        let plans = !masses.is_empty() && geo::floor_plans_bbox(&self.session.model, &masses).is_ok();
        if !masses.is_empty() && !plans {
            lines.push(tf(
                "For the rooms and walls mapped inside buildings, select up to {} of them, then press Indoor Plans",
                &[&geo::MAX_PLANNED.to_string()],
            ));
        }
        self.site.said = Some(Said { title, lines, credit, query, masses, plans });
    }

    /// The box over a fetch that is running.
    fn fetching_box(&mut self, ctx: &Context) {
        let Some(job) = &self.site.job else { return };
        let what = match job.command {
            "osm_floor_plans" => t("Fetching floor plans from OpenStreetMap…"),
            "fetch_elevation" => t("Fetching the ground's heights…"),
            _ => t("Fetching buildings from OpenStreetMap…"),
        };
        let (come, all) = (job.progress.0.load(Ordering::Relaxed), job.progress.1);
        let area = job.bbox.area_km2();
        let km2 = tf("{} km²", &[&if area < 0.1 { format!("{area:.4}") } else { format!("{area:.2}") }]);
        let mut cancel = false;
        Modal::new(UiId::unique("site-fetching"), t("Fetching")).icon(crate::icons::Icon::FromMap).width(420.0).closable(false).show(
            ctx,
            |ui| {
                crate::popup::body(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(what).strong());
                    });
                    ui.label(RichText::new(&km2).color(pal().muted));
                    ui.add_space(6.0);
                    if let Some(q) = &job.query {
                        ui.label(t("Overpass query"));
                        query_view(ui, q);
                    } else {
                        ui.label(tf("{} of {} tiles", &[&come.to_string(), &all.to_string()]));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        cancel = ui.button(t("Cancel")).clicked();
                    });
                });
            },
        );
        // What the thread brings after this is not looked at.
        if cancel && let Some(job) = self.site.job.take() {
            job.stopped.store(true, Ordering::Relaxed);
        }
    }

    fn said_window(&mut self, ctx: &Context) {
        let Some(s) = &self.site.said else { return };
        let (mut close, mut shell, mut plans) = (false, false, false);
        let r = Modal::new(UiId::unique("site-said"), s.title.clone()).icon(crate::icons::Icon::FromMap).width(480.0).show(ctx, |ui| {
            crate::popup::body(ui, |ui| {
                ui.add_space(6.0);
                for line in &s.lines {
                    ui.label(line);
                }
                if let Some(q) = &s.query {
                    ui.add_space(8.0);
                    ui.label(RichText::new(t("Query used")).strong());
                    query_view(ui, q);
                }
                if let Some(c) = &s.credit {
                    ui.add_space(8.0);
                    ui.label(RichText::new(c).color(pal().muted));
                }
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    close = ui.button(t("Close")).clicked();
                    if !s.masses.is_empty() {
                        shell = ui
                            .button(t("Build Shell for These…"))
                            .on_hover_text(t("Build Shell for the buildings this import made or updated"))
                            .clicked();
                    }
                    if s.plans {
                        plans = ui
                            .button(t("Indoor Plans for These…"))
                            .on_hover_text(t(
                                "The rooms, inner walls and doors OpenStreetMap maps inside these buildings, if any, and their shell",
                            ))
                            .clicked();
                    }
                });
            });
        });
        if plans {
            self.selection = self.site.said.take().map(|s| s.masses).unwrap_or_default();
            self.open_plans();
        } else if shell {
            let masses = self.site.said.take().map(|s| s.masses).unwrap_or_default();
            self.selection = masses;
            self.open_shell();
        } else if close || r.should_close() {
            self.site.said = None;
        }
    }

    /// Every box of the site tools.
    pub(crate) fn site_windows(&mut self, ctx: &Context) {
        self.area_window(ctx);
        self.fetching_box(ctx);
        self.said_window(ctx);
        self.map_window(ctx);
        self.shell_window(ctx);
        self.plans_window(ctx);
        self.toposolid_windows(ctx);
        self.toposurface_windows(ctx);
        self.surface_windows(ctx);
        self.stormwater_windows(ctx);
        self.limits_window(ctx);
        self.flat_contours_window(ctx);
        self.contour_display_window(ctx);
        self.landscape_windows(ctx);
        self.irrigation_check_window(ctx);
    }
}
