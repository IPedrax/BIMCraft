//! Where a 3D view's light comes from: over the viewer's shoulder, turning with the camera, as ever; a direction that stands
//! still on the building; or the sun, for a date and a time at the project's place (`sun.rs`). One function shades a face for
//! the processor's picture, a section box's caps and the card, which is given the same vector.

use serde::{Deserialize, Serialize};

use super::{Camera, P3, add, dot, mul, unit};
use crate::coordinates::Frame;
use crate::model::Model;

/// What a face turned away from the light keeps, and what one square to it gains.
const SHADE: f64 = 0.62;
const GAIN: f64 = 0.38;
/// What a face loses as it turns its back on a light that stands in the model: without it every face such a light doesn't reach
/// is one tone, and seen from the shaded side two walls at a corner are told apart by their edge alone.
pub const FILL: f64 = 0.10;

/// A date and a time of day, as the clock at the place shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub year: u32,
    /// The day of the year, from 0.
    pub day: i32,
    /// Seconds past midnight.
    pub seconds: i32,
    /// The clock's offset from UTC, minutes; none: the place's longitude to the nearest hour ([`Moment::offset`]).
    pub utc_offset_minutes: Option<i32>,
}

/// Where a 3D view's light comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "File", into = "File")]
pub enum Light {
    /// From over the viewer's left shoulder: it turns with the camera.
    #[default]
    Viewer,
    /// From a direction that stands still in the model: `azimuth` degrees clockwise from project north, `altitude` degrees
    /// above the horizon.
    Fixed { azimuth: f64, altitude: f64 },
    /// From the sun at the project's place.
    Sun(Moment),
}

/// A light as a file and a command hold it: `"viewer"`, `{azimuth, altitude}` or `{date, time, utc_offset_minutes?}`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum File {
    Word(String),
    Fixed(FixedFile),
    Sun(SunFile),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixedFile {
    pub azimuth: f64,
    pub altitude: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SunFile {
    pub date: String,
    pub time: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utc_offset_minutes: Option<i32>,
}

impl From<Light> for File {
    fn from(light: Light) -> File {
        match light {
            Light::Viewer => File::Word("viewer".into()),
            Light::Fixed { azimuth, altitude } => File::Fixed(FixedFile { azimuth, altitude }),
            Light::Sun(at) => File::Sun(SunFile {
                date: crate::sun::date_text(at.year, at.day),
                time: crate::sun::time_text(at.seconds),
                utc_offset_minutes: at.utc_offset_minutes,
            }),
        }
    }
}

impl TryFrom<File> for Light {
    type Error = String;

    fn try_from(file: File) -> Result<Light, String> {
        match file {
            File::Word(w) if w.eq_ignore_ascii_case("viewer") => Ok(Light::Viewer),
            File::Word(w) => Err(format!("a light is `viewer`, {{azimuth, altitude}} or {{date, time}}, not `{w}`")),
            File::Fixed(FixedFile { azimuth, altitude }) => {
                if !azimuth.is_finite() || azimuth.abs() > 360.0 {
                    return Err(format!("a light's `azimuth` is degrees clockwise from project north, -360 to 360, not {azimuth}"));
                }
                if !(0.0..=90.0).contains(&altitude) {
                    return Err(format!("a light's `altitude` is degrees above the horizon, 0 to 90, not {altitude}"));
                }
                Ok(Light::Fixed { azimuth: azimuth.rem_euclid(360.0), altitude })
            }
            File::Sun(SunFile { date, time, utc_offset_minutes }) => {
                let (year, day) =
                    crate::sun::date(&date).ok_or_else(|| format!("a light's `date` is a date as YYYY-MM-DD, not `{date}`"))?;
                let seconds = crate::sun::time(&time)
                    .ok_or_else(|| format!("a light's `time` is HH:MM or HH:MM:SS on a 24-hour clock, not `{time}`"))?;
                if utc_offset_minutes.is_some_and(|o| !(-840..=840).contains(&o)) {
                    return Err("a light's `utc_offset_minutes` is a whole number between -840 and 840".into());
                }
                Ok(Light::Sun(Moment { year, day, seconds, utc_offset_minutes }))
            }
        }
    }
}

/// Where the sun stands for a [`Moment`] at the project's place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunAt {
    /// Degrees clockwise from true north; none straight overhead or underfoot.
    pub azimuth: Option<f64>,
    /// Degrees above the horizon: below it, the sun is down.
    pub altitude: f64,
    /// The clock's offset from UTC that was used, minutes, and whether it was worked out from the place's longitude.
    pub utc_offset_minutes: i32,
    pub offset_from_longitude: bool,
    /// Toward the sun in the model, a unit vector: project north is y.
    pub toward: P3,
}

impl SunAt {
    pub fn down(&self) -> bool {
        self.altitude <= 0.0
    }
}

impl Moment {
    /// The clock's offset from UTC at longitude `longitude`, minutes: the one given, else the longitude's to the nearest hour,
    /// a first guess that knows no borders and no daylight saving time.
    pub fn offset(&self, longitude: f64) -> i32 {
        self.utc_offset_minutes.unwrap_or_else(|| ((longitude / 15.0).round() as i32).clamp(-12, 14) * 60)
    }

    /// Where the sun stands then at the project's place; an error that says what is missing when the project has none.
    pub fn sun(&self, m: &Model) -> Result<SunAt, String> {
        let (latitude, longitude) = crate::sun::place(m).map_err(|why| format!("the project has no place on Earth ({why})"))?;
        let offset = self.offset(longitude);
        let (year, day, seconds) = crate::sun::utc(self.year, self.day, self.seconds, offset);
        let (azimuth, altitude) = crate::sun::position(year, day, seconds, latitude, longitude);
        // Project north, clockwise from true north: where a step north in the model leads on Earth.
        let frames = m.frames();
        let step = frames.convert([0.0, 100_000.0, 0.0], Frame::Internal, Frame::Wgs84)?;
        // The step's change of longitude, the short way round: at the 180th meridian the two differ by nearly a whole turn.
        let east = (step[0] - longitude + 540.0).rem_euclid(360.0) - 180.0;
        let north = (east * latitude.to_radians().cos()).atan2(step[1] - latitude);
        let (a, e) = (azimuth.unwrap_or(0.0).to_radians() - north, altitude.to_radians());
        let toward = [a.sin() * e.cos(), a.cos() * e.cos(), e.sin()];
        if toward.iter().any(|x| !x.is_finite()) {
            return Err("the sun's direction could not be worked out for the project's place".into());
        }
        Ok(SunAt { azimuth, altitude, utc_offset_minutes: offset, offset_from_longitude: self.utc_offset_minutes.is_none(), toward })
    }
}

/// A light worked out: the viewer's, or toward it in the model (a unit vector). What a picture is drawn with, and what a kept
/// picture is kept by, since the sun's also moves with the project's place and north.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lit {
    #[default]
    Viewer,
    From(P3),
}

impl Light {
    pub fn is_viewer(&self) -> bool {
        *self == Light::Viewer
    }

    /// The light worked out for model `m`. The sun while it is down, or of a project with no place, is the viewer's light:
    /// a view lit by nothing shows nothing.
    pub fn lit(&self, m: &Model) -> Lit {
        match self {
            Light::Viewer => Lit::Viewer,
            Light::Fixed { azimuth, altitude } => Lit::From(toward(*azimuth, *altitude)),
            Light::Sun(at) => at.sun(m).ok().filter(|s| !s.down()).map_or(Lit::Viewer, |s| Lit::From(s.toward)),
        }
    }

    /// The fixed light that stands where the viewer's does as `cam` looks now: what a view starts from when its light stops
    /// turning with it. A light from below the horizon is raised to it.
    pub fn fixed_from(cam: &Camera) -> Light {
        let l = viewer(cam);
        let altitude = l[2].clamp(-1.0, 1.0).asin().to_degrees().clamp(0.0, 90.0);
        let azimuth = if l[0].hypot(l[1]) < 1e-9 { 0.0 } else { l[0].atan2(l[1]).to_degrees().rem_euclid(360.0) };
        Light::Fixed { azimuth: (azimuth * 10.0).round() / 10.0 % 360.0, altitude: (altitude * 10.0).round() / 10.0 }
    }
}

/// Toward a light `azimuth` degrees clockwise from project north (y) and `altitude` degrees above the horizon.
pub fn toward(azimuth: f64, altitude: f64) -> P3 {
    let (a, e) = (azimuth.to_radians(), altitude.to_radians());
    [a.sin() * e.cos(), a.cos() * e.cos(), e.sin()]
}

/// Toward the viewer's light as `cam` looks: from over the left shoulder.
pub fn viewer(cam: &Camera) -> P3 {
    let (back, right, up) = cam.axes();
    unit(add(add(mul(right, -0.35), mul(up, 0.55)), mul(back, 0.75)))
}

/// How lit a face is, by its normal turned to the viewer: a share of its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shade {
    /// Toward the light, a unit vector in the model.
    pub toward: P3,
    /// What a face loses as it turns its back on the light: none for the viewer's, which the viewer's eye never sees the
    /// back of.
    pub fill: f64,
}

impl Shade {
    pub fn new(lit: Lit, cam: &Camera) -> Shade {
        match lit {
            Lit::Viewer => Shade { toward: viewer(cam), fill: 0.0 },
            Lit::From(toward) => Shade { toward, fill: FILL },
        }
    }

    /// The share of its colour a face whose normal is `n` shows where only `share` of the light reaches it (0 in a cast
    /// shadow, 1 in the open): in shadow, what a face turned straight from the light shows, so a shadow is as dark as the
    /// darkest wall and never darker.
    pub fn shadowed(&self, n: P3, share: f64) -> f64 {
        let (d, share) = (dot(n, self.toward), share.clamp(0.0, 1.0));
        SHADE - self.fill * (1.0 - share) + GAIN * d.max(0.0) * share + self.fill * d.min(0.0)
    }

    /// The share of its colour a face whose normal is `n` shows.
    pub fn of(&self, n: P3) -> f64 {
        let d = dot(n, self.toward);
        if self.fill == 0.0 { SHADE + GAIN * d.max(0.0) } else { SHADE + GAIN * d.max(0.0) + self.fill * d.min(0.0) }
    }
}

/// Where the project stands on Earth, its latitude and longitude in degrees; none while it has no place, when no view of it
/// can be lit by the sun.
pub fn place(m: &Model) -> Option<(f64, f64)> {
    crate::sun::place(m).ok()
}

/// A date and a time as typed (`YYYY-MM-DD`, `HH:MM`) with the clock's offset from UTC: the sun's light then, or what is
/// wrong with them.
pub fn moment(date: &str, time: &str, utc_offset_minutes: Option<i32>) -> Result<Light, String> {
    Light::try_from(File::Sun(SunFile { date: date.into(), time: time.into(), utc_offset_minutes }))
}
