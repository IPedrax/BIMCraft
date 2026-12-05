//! The sun's place in the sky for the project's georeferenced location, from NOAA's public formulas (the Global
//! Monitoring Division's solar calculator): the equation of time, the declination and the hour angle, giving
//! the azimuth clockwise from true north and the altitude above the horizon, degrees. Pure arithmetic, no network.

/// Days from 1970-01-01 to the civil date `y`-`m`-`d` (Howard Hinnant's `days_from_civil`).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The civil date of `days` since 1970-01-01 (Howard Hinnant's `civil_from_days`).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The sun's azimuth (clockwise from true north) and altitude (above the horizon), degrees, at WGS84 `lat`, `lon`
/// (degrees) on day-of-year `doy` (1-based, a leap year counts 366) at `utc_min` minutes past midnight UTC.
/// NOAA's formulas.
pub fn position(lat: f64, lon: f64, doy: u32, utc_min: f64) -> (f64, f64) {
    let gamma = 2.0 * std::f64::consts::PI / 365.0 * (doy as f64 - 1.0 + (utc_min - 720.0) / 1440.0);
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos() - 0.032077 * gamma.sin() - 0.014615 * (2.0 * gamma).cos() - 0.040849 * (2.0 * gamma).sin());
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin() - 0.006758 * (2.0 * gamma).cos() + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    // True solar time, minutes: UTC plus the zone's offset and the longitude's, less the equation of time's correction.
    let tst = utc_min + eqtime + 4.0 * lon;
    let ha = (tst / 4.0 - 180.0).to_radians();
    let lat = lat.to_radians();
    let cos_zenith = lat.sin() * decl.sin() + lat.cos() * decl.cos() * ha.cos();
    let zenith = cos_zenith.clamp(-1.0, 1.0).acos();
    let altitude = 90.0 - zenith.to_degrees();
    let az = ha.sin().atan2(ha.cos() * lat.sin() - decl.tan() * lat.cos()) + std::f64::consts::PI;
    let azimuth = az.to_degrees().rem_euclid(360.0);
    (azimuth, altitude)
}

/// Day of year (1-based) of the civil date.
pub fn day_of_year(y: i64, m: u32, d: u32) -> u32 {
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let cum: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let mut doy = cum[(m - 1) as usize] + d;
    if leap && m > 2 {
        doy += 1;
    }
    doy
}

/// The current UTC day of year and minutes past midnight, from the system clock.
pub fn now_utc() -> (u32, f64) {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86400) as i64;
    let mins = (secs % 86400) as f64 / 60.0;
    let (y, m, d) = civil_from_days(days);
    (day_of_year(y, m, d), mins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equinox_near_noon_at_the_equator_is_near_the_zenith() {
        // 2026-03-20, 12:00 UTC, lat 0, lon 9 (the UTM 31N meridian): altitude about 83 degrees, sun in the west.
        let (az, alt) = position(0.0, 9.0, day_of_year(2026, 3, 20), 720.0);
        assert!((82.0..84.5).contains(&alt), "altitude {alt}");
        assert!((255.0..285.0).contains(&az), "azimuth {az}");
    }

    #[test]
    fn winter_solstice_noon_in_london_is_low() {
        // 2026-12-21, 12:00 UTC, lat 51.5, lon -0.13: altitude about 15 degrees.
        let (az, alt) = position(51.5, -0.13, day_of_year(2026, 12, 21), 720.0);
        assert!((14.0..16.5).contains(&alt), "altitude {alt}");
        assert!((170.0..190.0).contains(&az), "azimuth {az}");
    }

    #[test]
    fn polar_night_has_the_sun_under_the_horizon() {
        let (_, alt) = position(80.0, 0.0, day_of_year(2026, 12, 21), 720.0);
        assert!(alt < 0.0, "altitude {alt}");
    }

    #[test]
    fn civil_dates_count_right() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
        assert_eq!(civil_from_days(11017), (2000, 3, 1));
        assert_eq!(day_of_year(2026, 3, 20), 79);
        assert_eq!(day_of_year(2024, 12, 31), 366);
    }
}
