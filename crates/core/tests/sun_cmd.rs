#![allow(clippy::unwrap_used)]

use bimcraft_core::engine::Session;
use serde_json::json;

#[test]
fn sun_reads_the_georeferenced_place_and_gives_azimuth_and_altitude() {
    let mut s = Session::new();
    // No georeference: refused, saying how to set one.
    assert!(s.execute("sun", &json!({"date": "2026-03-20", "time": "12:00"})).unwrap_err().contains("georeference"));
    // UTM 31N (EPSG:32631), the origin at the central meridian on the equator: 500 km east, 0 north.
    s.execute("georeference", &json!({"crs": "EPSG:32631", "eastings": 500_000_000.0, "northings": 0.0})).unwrap();
    let r = s.execute("sun", &json!({"date": "2026-03-20", "time": "12:00"})).unwrap();
    assert!((r["latitude"].as_f64().unwrap() - 0.0).abs() < 0.01, "lat {}", r["latitude"]);
    assert!((r["longitude"].as_f64().unwrap() - 3.0).abs() < 0.01, "lon {}", r["longitude"]);
    // Equinox, 12:00 UTC at 3°E (zone 31N central meridian): the sun is near the zenith.
    let alt = r["altitude"].as_f64().unwrap();
    let az = r["azimuth"].as_f64().unwrap();
    assert!((87.5..90.0).contains(&alt), "altitude {alt}");
    assert!((180.0..300.0).contains(&az), "azimuth {az}");
    // Bad inputs.
    assert!(s.execute("sun", &json!({"date": "20/03/2026"})).is_err());
    assert!(s.execute("sun", &json!({"time": "25:00"})).is_err());
    assert!(s.execute("sun", &json!({"zone": 99})).is_err());
}
