use bimcraft_core::engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, args: Value) -> Result<Value, String> {
    s.execute(command, &args).map_err(|why| format!("{command} {args}: {why}"))
}

#[test]
fn sun_agrees_with_the_reference_and_treats_offsets_as_the_same_instant() -> Result<(), String> {
    let mut s = Session::new();
    // Published NREL SPA example in Golden, Colorado, NREL/TP-560-34302. The NOAA approximation
    // uses geometric elevation, so allow the published example's atmospheric correction as well.
    let local = run(
        &mut s,
        "sun",
        json!({
            "date":"2003-10-17", "time":"12:30:30", "utc_offset_minutes":-420,
            "latitude":39.742476, "longitude":-105.1786,
        }),
    )?;
    assert!((local["azimuth"].as_f64().unwrap() - 194.34024).abs() < 1.0, "{local}");
    assert!((local["altitude"].as_f64().unwrap() - 39.88838).abs() < 1.0, "{local}");
    let utc = run(
        &mut s,
        "sun",
        json!({
            "date":"2003-10-17", "time":"19:30:30", "latitude":39.742476, "longitude":-105.1786,
        }),
    )?;
    assert_eq!(local["azimuth"], utc["azimuth"]);
    assert_eq!(local["altitude"], utc["altitude"]);

    let rollover = run(
        &mut s,
        "sun",
        json!({
            "date":"2025-01-01", "time":"00:30", "utc_offset_minutes":60, "latitude":0, "longitude":0,
        }),
    )?;
    let previous = run(
        &mut s,
        "sun",
        json!({
            "date":"2024-12-31", "time":"23:30", "latitude":0, "longitude":0,
        }),
    )?;
    assert_eq!(rollover["azimuth"], previous["azimuth"]);
    assert!(rollover["altitude"].as_f64().unwrap() < 0.0);
    Ok(())
}

#[test]
fn sun_uses_project_wgs84_and_checks_calendar_and_coordinate_inputs() -> Result<(), String> {
    let mut s = Session::new();
    let instant = json!({"date":"2024-02-29", "time":"12:30"});
    assert!(s.execute("sun", &instant).unwrap_err().contains("project"));
    run(&mut s, "georeference", json!({"crs":"EPSG:32631","eastings":500000000,"northings":0}))?;
    let positioned = run(&mut s, "sun", instant.clone())?;
    assert!(positioned["latitude"].as_f64().unwrap().abs() < 1e-8, "{positioned}");
    assert!((positioned["longitude"].as_f64().unwrap() - 3.0).abs() < 1e-8, "{positioned}");
    for (field, value) in
        [("date", json!("2023-02-29")), ("time", json!("24:00")), ("latitude", json!(91)), ("utc_offset_minutes", json!(1.5))]
    {
        let mut invalid = instant.clone();
        invalid[field] = value;
        assert!(s.execute("sun", &invalid).is_err(), "{invalid}");
    }
    Ok(())
}
