//! Geometric position of the sun using NOAA's General Solar Position Calculations.

use serde_json::{Value, json};

use crate::{
    commands::{bad, num, only, string},
    coordinates::Frame,
    engine::Session,
};

const DAY: i32 = 86_400;

fn digits(text: &str, len: usize) -> Option<u32> {
    (text.len() == len && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok()).flatten()
}

fn leap(year: u32) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn year_days(year: u32) -> i32 {
    if leap(year) { 366 } else { 365 }
}

/// Return the zero-based day of the year.
pub(crate) fn date(text: &str) -> Option<(u32, i32)> {
    let (year, rest) = text.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    let year = digits(year, 4).filter(|&y| y > 0)?;
    let month = digits(month, 2)?.checked_sub(1)? as usize;
    let day = digits(day, 2)? as i32;
    let months = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    (1..=*months.get(month)?).contains(&day).then(|| months[..month].iter().sum::<i32>() + day - 1).map(|d| (year, d))
}

/// The date a zero-based day of a year is, as [`date`] reads it.
pub(crate) fn date_text(year: u32, day: i32) -> String {
    let months = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let (mut month, mut left) = (1, day.max(0));
    for len in months {
        if left < len {
            break;
        }
        (month, left) = (month + 1, left - len);
    }
    format!("{year:04}-{:02}-{:02}", month.min(12), left + 1)
}

/// The time of day so many seconds past midnight are, as [`time`] reads it.
pub(crate) fn time_text(seconds: i32) -> String {
    let s = seconds.rem_euclid(DAY);
    if s % 60 == 0 { format!("{:02}:{:02}", s / 3600, s / 60 % 60) } else { format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
}

/// Where the project stands on Earth, degrees: its latitude and longitude, from its internal origin.
pub(crate) fn place(m: &crate::model::Model) -> Result<(f64, f64), String> {
    let [lon, lat, _] = m.frames().convert([0.0; 3], Frame::Internal, Frame::Wgs84)?;
    Ok((lat, lon))
}

pub(crate) fn time(text: &str) -> Option<i32> {
    let (hour, rest) = text.split_once(':')?;
    let (minute, second) = rest.split_once(':').unwrap_or((rest, "00"));
    let h = digits(hour, 2).filter(|&n| n < 24)?;
    let m = digits(minute, 2).filter(|&n| n < 60)?;
    let s = digits(second, 2).filter(|&n| n < 60)?;
    Some((h * 3600 + m * 60 + s) as i32)
}

pub(crate) fn utc(mut year: u32, mut day: i32, seconds: i32, offset_minutes: i32) -> (u32, i32, i32) {
    let shifted = seconds - offset_minutes * 60;
    day += shifted.div_euclid(DAY);
    if day < 0 {
        year -= 1;
        day += year_days(year);
    } else if day >= year_days(year) {
        day -= year_days(year);
        year += 1;
    }
    (year, day, shifted.rem_euclid(DAY))
}

pub(crate) fn position(year: u32, day: i32, seconds: i32, latitude: f64, longitude: f64) -> (Option<f64>, f64) {
    // NOAA GMD, https://gml.noaa.gov/grad/solcalc/solareqns.PDF
    let gamma = std::f64::consts::TAU * (f64::from(day) + f64::from(seconds) / f64::from(DAY) - 0.5) / f64::from(year_days(year));
    let (s1, c1) = gamma.sin_cos();
    let (s2, c2) = (2.0 * gamma).sin_cos();
    let (s3, c3) = (3.0 * gamma).sin_cos();
    let equation = 229.18 * (0.000075 + 0.001868 * c1 - 0.032077 * s1 - 0.014615 * c2 - 0.040849 * s2);
    let declination = 0.006918 - 0.399912 * c1 + 0.070257 * s1 - 0.006758 * c2 + 0.000907 * s2 - 0.002697 * c3 + 0.00148 * s3;
    let solar_minutes = (f64::from(seconds) / 60.0 + equation + 4.0 * longitude).rem_euclid(1440.0);
    let hour_angle = (solar_minutes / 4.0 - 180.0).to_radians();
    let (sin_lat, cos_lat) = latitude.to_radians().sin_cos();
    let (sin_decl, cos_decl) = declination.sin_cos();
    let (sin_hour, cos_hour) = hour_angle.sin_cos();

    // Horizontal components give a clockwise azimuth throughout the day, without dividing
    // by the cosine of latitude or the sine of the zenith angle.
    let east = -cos_decl * sin_hour;
    let north = cos_lat * sin_decl - sin_lat * cos_decl * cos_hour;
    let up = sin_lat * sin_decl + cos_lat * cos_decl * cos_hour;
    let horizontal = east.hypot(north);
    let azimuth = (horizontal > 1e-12).then(|| (east.atan2(north).to_degrees() + 360.0) % 360.0);
    (azimuth, up.atan2(horizontal).to_degrees())
}

/// Whether `text` is a Gregorian date in `YYYY-MM-DD` form.
pub(crate) fn valid_date(text: &str) -> bool {
    date(text).is_some()
}

/// Whether `text` is a 24-hour time in `HH:MM` or `HH:MM:SS` form.
pub(crate) fn valid_time(text: &str) -> bool {
    time(text).is_some()
}

/// The sun's azimuth (degrees clockwise from north) and altitude (degrees above the horizon) at local time
/// `date`/`time`, for a place at `latitude` and `longitude` degrees. The caller has already checked both formats.
pub(crate) fn azimuth_altitude(date_text: &str, time_text: &str, latitude: f64, longitude: f64) -> Option<(f64, f64)> {
    let (year, day) = date(date_text)?;
    let seconds = time(time_text)?;
    let (Some(azimuth), altitude) = position(year, day, seconds, latitude, longitude) else {
        return None;
    };
    Some((azimuth, altitude))
}

pub(crate) fn command(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "sun";
    only(c, p, &["date", "time", "utc_offset_minutes", "latitude", "longitude"])?;
    let (year, day) =
        string(c, p, "date")?.as_deref().and_then(date).ok_or_else(|| bad(c, "date must be a valid Gregorian date in YYYY-MM-DD form"))?;
    let seconds =
        string(c, p, "time")?.as_deref().and_then(time).ok_or_else(|| bad(c, "time must be HH:MM or HH:MM:SS on a 24-hour clock"))?;
    let offset = num(c, p, "utc_offset_minutes")?.unwrap_or(0.0);
    if !(offset.fract() == 0.0 && (-840.0..=840.0).contains(&offset)) {
        return Err(bad(c, "utc_offset_minutes must be a whole number between -840 and 840"));
    }
    let latitude = num(c, p, "latitude")?;
    let longitude = num(c, p, "longitude")?;
    let (latitude, longitude) = match (latitude, longitude) {
        (Some(lat), Some(lon)) => {
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
                return Err(bad(c, "latitude must be from -90 to 90 and longitude from -180 to 180 degrees"));
            }
            (lat, lon)
        }
        (None, None) => {
            let [lon, lat, _] = s
                .model
                .frames()
                .convert([0.0; 3], Frame::Internal, Frame::Wgs84)
                .map_err(|why| bad(c, format!("the project position is unavailable ({why}). Give latitude and longitude together")))?;
            (lat, lon)
        }
        _ => return Err(bad(c, "give latitude and longitude together")),
    };
    let (year, day, seconds) = utc(year, day, seconds, offset as i32);
    let (azimuth, altitude) = position(year, day, seconds, latitude, longitude);
    Ok(json!({"azimuth": azimuth, "altitude": altitude, "latitude": latitude, "longitude": longitude}))
}
