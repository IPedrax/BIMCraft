//! Graphic Display Options (GD), as Revit's for a 3D view: whether it shows its edges, a silhouette round what stands in front
//! of what is behind and how wide, and ambient shadows where faces meet. GD opens it, and so does the view control bar's Visual
//! Style menu, in both looks of the window; OK and Apply run `graphic_display_options` on the view the 3D tab shows, which both
//! painters (the processor's and the card's) draw as it says. A project's 3D view also chooses its light here: the viewer's, a
//! fixed direction, or the sun for a date and a time at the project's place.

use bimcraft_core::graphics::VisualStyle;
use bimcraft_core::model::Element;
use bimcraft_core::view3d::light::{self, Light};
use bimcraft_core::view3d::{DisplayOptions, MAX_SILHOUETTE};
use egui::{Align, Checkbox, ComboBox, Context, DragValue, Id as UiId, Layout, RadioButton, RichText, TextEdit};
use serde_json::json;

use crate::lang::{t, tf};
use crate::popup::Modal;
use crate::style::pal;
use crate::{BimApp, Sheet, Status};

/// The options as the dialog has them, until OK, Apply or Cancel; and why the last Apply was refused.
pub(crate) struct DisplayDialog {
    pub(crate) options: DisplayOptions,
    error: Option<String>,
    /// Opened on a family document's {3D}: OK and Apply hand the options back to it rather than run a command.
    family: Option<crate::editor::tabs::DocId>,
    /// Where the light comes from, as chosen; each kind's numbers and words stay as typed while another is chosen.
    kind: Kind,
    /// A fixed light: degrees clockwise from project north, and above the horizon.
    azimuth: f64,
    altitude: f64,
    /// The sun's date and time as typed, and the clock's offset from UTC, hours.
    date: String,
    time: String,
    offset: f64,
    /// Ticking Cast Shadows stood the light still, where the viewer's was: said under the tick.
    stood: bool,
}

/// Where a view's light comes from, as the dialog's three choices.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Viewer,
    Fixed,
    Sun,
}

/// This year, for the date the sun's row starts with: the sun stands nearly alike on a date year after year.
fn this_year() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    1970 + now / 31_556_952
}

/// An offset from UTC as the row shows it: `UTC+2`, `UTC-3:30`.
fn utc(hours: f64) -> String {
    let minutes = (hours * 60.0).round() as i64;
    let sign = if minutes < 0 { '-' } else { '+' };
    if minutes % 60 == 0 {
        format!("UTC{sign}{}", minutes.abs() / 60)
    } else {
        format!("UTC{sign}{}:{:02}", minutes.abs() / 60, minutes.abs() % 60)
    }
}

impl DisplayDialog {
    /// The dialog on family document `doc`'s {3D}, its options `options`.
    pub(crate) fn for_family(options: DisplayOptions, doc: crate::editor::tabs::DocId) -> DisplayDialog {
        DisplayDialog { family: Some(doc), ..DisplayDialog::new(options, None) }
    }

    /// The dialog on `options`, of a project that stands at `place` (latitude and longitude) if it has one: the sun's clock
    /// starts at the place's own hour, never at UTC.
    fn new(options: DisplayOptions, place: Option<(f64, f64)>) -> DisplayDialog {
        let hour = place.map_or(0.0, |(_, longitude)| (longitude / 15.0).round().clamp(-12.0, 14.0));
        let mut d = DisplayDialog {
            options,
            error: None,
            family: None,
            kind: Kind::Viewer,
            azimuth: 135.0,
            altitude: 45.0,
            date: format!("{:04}-06-21", this_year()),
            time: "12:00".into(),
            offset: hour,
            stood: false,
        };
        match light::File::from(options.light) {
            light::File::Word(_) => {}
            light::File::Fixed(f) => (d.kind, d.azimuth, d.altitude) = (Kind::Fixed, f.azimuth, f.altitude),
            light::File::Sun(f) => {
                (d.kind, d.date, d.time) = (Kind::Sun, f.date, f.time);
                d.offset = f.utc_offset_minutes.map_or(hour, |m| f64::from(m) / 60.0);
            }
        }
        d
    }

    /// The light the dialog has; what is wrong with the sun's date or time when they don't read.
    fn light(&self) -> Result<Light, String> {
        match self.kind {
            Kind::Viewer => Ok(Light::Viewer),
            Kind::Fixed => Ok(Light::Fixed { azimuth: self.azimuth.rem_euclid(360.0), altitude: self.altitude.clamp(0.0, 90.0) }),
            Kind::Sun => light::moment(self.date.trim(), self.time.trim(), Some((self.offset * 60.0).round() as i32)),
        }
    }

    /// The light as `graphic_display_options` takes it: the sun's date and time as typed, for the command to refuse.
    fn light_param(&self) -> serde_json::Value {
        match self.kind {
            Kind::Viewer => json!("viewer"),
            Kind::Fixed => json!({"azimuth": self.azimuth.rem_euclid(360.0), "altitude": self.altitude.clamp(0.0, 90.0)}),
            Kind::Sun => json!({"date": self.date.trim(), "time": self.time.trim(), "utc_offset_minutes": (self.offset * 60.0).round()}),
        }
    }

    /// What the row under Cast Shadows says while it is ticked, and whether it is a warning: why nothing is cast, or that
    /// the tick stood the light still.
    fn shadows_told(&self, m: &bimcraft_core::model::Model) -> Option<(String, bool)> {
        if !self.options.cast_shadows {
            return None;
        }
        match self.kind {
            Kind::Viewer => Some((t("The viewer's light casts no shadows: choose a fixed direction or the sun").to_string(), true)),
            Kind::Fixed if self.stood => Some((t("The light now stands still where the view's light was").to_string(), false)),
            Kind::Fixed => None,
            Kind::Sun => match self.light() {
                Ok(Light::Sun(at)) if at.sun(m).is_ok_and(|sun| sun.down()) => {
                    Some((t("The sun is down at this time: nothing casts a shadow").to_string(), true))
                }
                _ => None,
            },
        }
    }

    /// What the row under the sun's date and time says, and whether it is a warning: where the sun stands then, that it is
    /// down, or what is wrong with what was typed.
    fn sun_told(&self, m: &bimcraft_core::model::Model) -> Option<(String, bool)> {
        if self.kind != Kind::Sun {
            return None;
        }
        Some(match self.light() {
            Ok(Light::Sun(at)) => match at.sun(m) {
                Ok(sun) if sun.down() => (t("The sun is down at this time: the view is lit from the viewer").to_string(), true),
                Ok(sun) => {
                    let from = sun.azimuth.map_or_else(|| "0".to_string(), |a| format!("{a:.0}"));
                    (tf("The sun stands {}° from true north, {}° above the horizon", &[&from, &format!("{:.0}", sun.altitude)]), false)
                }
                Err(_) => (t("The sun needs the project's place: set it in Location").to_string(), true),
            },
            _ => (t("A date is typed as YYYY-MM-DD and a time as HH:MM, on a 24-hour clock").to_string(), true),
        })
    }
}

/// A silhouette's width as the list shows it.
fn width(px: u32) -> String {
    if px == 0 { t("<None>").to_string() } else { tf("{} px", &[&px.to_string()]) }
}

impl BimApp {
    /// The options of the 3D view the 3D tab shows: the default's until something sets them.
    pub(crate) fn display_now(&self) -> DisplayOptions {
        let m = &self.session.model;
        match self.active_3d().and_then(|v| m.elements.get(v)) {
            Some(Element::View3D(v)) => v.display,
            _ => DisplayOptions::default(),
        }
    }

    /// Graphic Display Options (GD) for the 3D view; in another view, says they are the 3D view's.
    pub(crate) fn open_display(&mut self) {
        if self.sheet == Sheet::View3D {
            self.display_dialog = Some(DisplayDialog::new(self.display_now(), light::place(&self.session.model)));
        } else {
            let text = t("graphic display options are for the 3D view: open it from the Project Browser");
            self.status = Status { text: text.into(), error: true, folders: Vec::new() };
        }
    }

    pub(crate) fn display_window(&mut self, ctx: &Context) {
        // Hidden Line and Wireframe draw their edges whatever the view says, as Revit's do.
        let family = self.display_dialog.as_ref().and_then(|d| d.family);
        let style = match family.and_then(|doc| self.family_of(doc)) {
            Some(ed) => ed.views.kept.graphics_of(None).style,
            None => self.graphics_shown().style,
        };
        let shaded = style == VisualStyle::Shaded;
        // What the lighting rows need of the project and the view: its place and the camera on screen.
        let model = &self.session.model;
        let placed = light::place(model).is_some();
        let cam = self.orbit.camera;
        let Some(d) = self.display_dialog.as_mut() else { return };
        let (mut ok, mut apply, mut close, mut location) = (false, false, false, false);
        let r = Modal::new(UiId::unique("graphic-display-options"), t("Graphic Display Options"))
            .icon(crate::icons::Icon::Visibility)
            .width(420.0)
            .show(ctx, |ui| {
                crate::popup::body(ui, |ui| {
                    ui.add_space(4.0);
                    crate::style::section(ui, t("Model Display"));
                    ui.add_enabled(shaded, Checkbox::new(&mut d.options.edges, t("Show Edges")))
                        .on_hover_text(t("The lines where the surfaces meet"))
                        .on_disabled_hover_text(t("Hidden Line and Wireframe always draw their edges"));
                    ui.horizontal(|ui| {
                        let l = ui.label(t("Silhouettes"));
                        let c = ComboBox::from_id_salt("silhouettes").selected_text(width(d.options.silhouette)).show_ui(ui, |ui| {
                            for px in 0..=MAX_SILHOUETTE {
                                ui.selectable_value(&mut d.options.silhouette, px, width(px));
                            }
                        });
                        c.response.labelled_by(l.id).on_hover_text(t("An outline round what stands in front of what is behind it"));
                    });
                    ui.add_space(8.0);
                    crate::style::section(ui, t("Shadows"));
                    ui.checkbox(&mut d.options.ambient_shadows, t("Show Ambient Shadows"))
                        .on_hover_text(t("Soft shadows where faces meet inside a corner"));
                    // Begun from the viewer's light, a fixed light stands where that stood: the picture stays, and stops turning.
                    let from_view = |d: &mut DisplayDialog| {
                        if let Some(Light::Fixed { azimuth, altitude }) = cam.as_ref().map(Light::fixed_from) {
                            (d.azimuth, d.altitude) = (azimuth, altitude);
                        }
                    };
                    // A project's view casts shadows from a light that stands in the model: ticked under the viewer's, the light
                    // is stood still where it is.
                    if family.is_none() {
                        let cast = ui
                            .add_enabled(style != VisualStyle::Wireframe, Checkbox::new(&mut d.options.cast_shadows, t("Cast Shadows")))
                            .on_hover_text(t("What stands between the light and a face darkens it"))
                            .on_disabled_hover_text(t("Wireframe has no faces for a shadow to fall on"));
                        if cast.clicked() && d.options.cast_shadows && d.kind == Kind::Viewer {
                            from_view(d);
                            (d.kind, d.stood) = (Kind::Fixed, true);
                        }
                        let told = d.shadows_told(model);
                        if let Some((text, warning)) = &told {
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                ui.label(RichText::new(text).small().color(if *warning { pal().error } else { pal().muted }));
                            });
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new(t("Point Clouds")).strong());
                    ui.checkbox(&mut d.options.eye_dome, t("Eye-Dome Lighting"))
                        .on_hover_text(t("A scan's points darkened where they lie behind their neighbours, so its edges read"));
                    // A project's view chooses its light; a family's keeps the viewer's.
                    if family.is_none() {
                        ui.add_space(8.0);
                        crate::style::section(ui, t("Lighting"));
                        if ui
                            .radio(d.kind == Kind::Viewer, t("From the viewer"))
                            .on_hover_text(t("From over your shoulder: the light turns with the view"))
                            .clicked()
                        {
                            d.kind = Kind::Viewer;
                        }
                        let fixed = ui
                            .radio(d.kind == Kind::Fixed, t("Fixed direction"))
                            .on_hover_text(t("The light stands still on the building while the view turns"));
                        if fixed.clicked() && d.kind != Kind::Fixed {
                            if d.kind == Kind::Viewer {
                                from_view(d);
                            }
                            d.kind = Kind::Fixed;
                        }
                        if d.kind == Kind::Fixed {
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                let l = ui.label(t("From"));
                                ui.add(DragValue::new(&mut d.azimuth).range(0.0..=360.0).speed(1.0).max_decimals(1).suffix("°"))
                                    .labelled_by(l.id)
                                    .on_hover_text(t("Degrees clockwise from project north: 90 is east, 180 south"));
                                let l = ui.label(t("Height"));
                                ui.add(DragValue::new(&mut d.altitude).range(0.0..=90.0).speed(1.0).max_decimals(1).suffix("°"))
                                    .labelled_by(l.id)
                                    .on_hover_text(t("Degrees above the horizon: 90 is straight overhead"));
                                if ui
                                    .button(t("Use the View's Light"))
                                    .on_hover_text(t("Where the viewer's light stands as the view looks now"))
                                    .clicked()
                                {
                                    from_view(d);
                                }
                            });
                        }
                        let sun = ui
                            .add_enabled(placed, RadioButton::new(d.kind == Kind::Sun, t("Sun: date and time")))
                            .on_hover_text(t("The sun as it stands at the project's place on a date, at a time"))
                            .on_disabled_hover_text(t("The project has no place on Earth yet: set it in Location"));
                        if sun.clicked() {
                            d.kind = Kind::Sun;
                        }
                        if !placed {
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                ui.label(RichText::new(t("The sun needs the project's place on Earth.")).small().color(pal().muted));
                                location = ui.button(t("Location...")).clicked();
                            });
                        }
                        if d.kind == Kind::Sun {
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                let l = ui.label(t("Date"));
                                ui.add(TextEdit::singleline(&mut d.date).desired_width(96.0)).labelled_by(l.id);
                                let l = ui.label(t("Time"));
                                ui.add(TextEdit::singleline(&mut d.time).desired_width(58.0)).labelled_by(l.id);
                                let l = ui.label(t("Clock"));
                                ui.add(DragValue::new(&mut d.offset).range(-14.0..=14.0).speed(0.25).custom_formatter(|h, _| utc(h)))
                                    .labelled_by(l.id)
                                    .on_hover_text(t(
                                        "The clock's hours from UTC at the place: begun from its longitude, add one for daylight saving time",
                                    ));
                            });
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                let year = d
                                    .date
                                    .get(..4)
                                    .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
                                    .map_or_else(|| this_year().to_string(), str::to_string);
                                for (label, day) in [(t("21 June"), "06-21"), (t("20 March"), "03-20"), (t("21 December"), "12-21")] {
                                    if ui.small_button(label).clicked() {
                                        d.date = format!("{year}-{day}");
                                    }
                                }
                                ui.separator();
                                for hour in ["09:00", "12:00", "15:00"] {
                                    if ui.small_button(hour).clicked() {
                                        d.time = hour.into();
                                    }
                                }
                            });
                            if let Some((text, warning)) = &d.sun_told(model) {
                                ui.horizontal(|ui| {
                                    ui.add_space(18.0);
                                    ui.label(RichText::new(text).small().color(if *warning { pal().error } else { pal().muted }));
                                });
                            }
                        }
                    }
                    if let Some(e) = &d.error {
                        ui.add_space(6.0);
                        ui.label(RichText::new(e).color(pal().error));
                    }
                });
                crate::popup::footer(ui, |ui| {
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        apply = ui.button(t("Apply")).clicked();
                        close = ui.button(t("Cancel")).clicked();
                        ok = ui.add(crate::popup::primary(t("OK"))).clicked();
                    });
                });
            });
        if location {
            // The place is set in the Location window; the options come back by GD.
            self.display_dialog = None;
            self.open_location();
        } else if ok || apply {
            if self.apply_display() && ok {
                self.display_dialog = None;
            }
        } else if close || r.should_close() {
            self.display_dialog = None;
        }
    }

    /// Runs `graphic_display_options` on the 3D view with what the dialog has, unless that is what the view has: whether the
    /// view has it now. A refusal is said in the dialog.
    fn apply_display(&mut self) -> bool {
        let Some((mut o, light, light_param)) = self.display_dialog.as_ref().map(|d| (d.options, d.light(), d.light_param())) else {
            return false;
        };
        // A family document's {3D}: its options for the session.
        if let Some(doc) = self.display_dialog.as_ref().and_then(|d| d.family) {
            self.family_display_done(doc, o);
            return true;
        }
        // A date or a time that doesn't read goes to the command as typed, which says what is wrong with it.
        let reads = light.is_ok();
        if let Ok(light) = light {
            o.light = light;
        }
        if reads && o == self.display_now() {
            return true;
        }
        let view = self.active_3d().map_or_else(|| json!("{3D}"), |id| json!(id));
        let p = json!({
            "view": view, "edges": o.edges, "silhouette": o.silhouette, "ambient_shadows": o.ambient_shadows, "eye_dome": o.eye_dome,
            "cast_shadows": o.cast_shadows, "light": light_param,
        });
        if self.run("graphic_display_options", p).is_some() {
            return true;
        }
        let e = std::mem::take(&mut self.status).text;
        if let Some(d) = self.display_dialog.as_mut() {
            d.error = Some(e);
        }
        false
    }
}
