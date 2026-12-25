//! A developer's tool to try the real services, which no test does: Overpass for a box's buildings, and the ground's heights,
//! written to a file. It is not part of BIMCraft and is not shipped.
//!
//! ```text
//! cargo run -p bimcraft-geofetch --example fetch -- osm SOUTH WEST NORTH EAST out.json
//! cargo run -p bimcraft-geofetch --example fetch -- terrain SOUTH WEST NORTH EAST out.bimc
//! ```
//!
//! Replies and tiles are kept in a folder of the temp folder, so a second run is the cache's.

use std::sync::Arc;

use bimcraft_core::geo::{Bbox, GeoSource, Layers, overpass_query};
use bimcraft_geofetch::Geofetch;
use bimcraft_geofetch::cache::Cache;
use bimcraft_geofetch::net::{Allow, OVERPASS, Ureq};

fn number(args: &[String], i: usize, what: &str) -> Result<f64, String> {
    args.get(i).and_then(|a| a.parse().ok()).ok_or_else(|| format!("{what}: a number is wanted"))
}

fn run(args: &[String]) -> Result<(), String> {
    let kind = args.first().map(String::as_str).unwrap_or_default();
    let bbox = Bbox::new(number(args, 1, "south")?, number(args, 2, "west")?, number(args, 3, "north")?, number(args, 4, "east")?)?;
    bbox.check_area()?;
    let cache = Arc::new(Cache::new(Some(std::env::temp_dir().join("bimcraft-geofetch-cache"))));
    let fetcher = Geofetch::new(Arc::new(Ureq::new(Allow::standard())), cache, OVERPASS);
    match kind {
        "osm" => {
            let out = args.get(5).ok_or("the file to write is wanted")?;
            let reply = fetcher.overpass(&bbox, &overpass_query(&bbox, Layers::default()))?;
            std::fs::write(out, &reply.text).map_err(|e| format!("{out}: {e}"))?;
            println!(
                "{} bytes{} to {out}\n{}",
                reply.text.len(),
                if reply.cached { " (from the cache)" } else { "" },
                fetcher.attribution("osm")
            );
        }
        "terrain" => {
            // The command itself, over the real tiles, in a project placed in the box's middle.
            let out = args.get(5).ok_or("the project to write is wanted")?;
            let mut s = bimcraft_core::engine::Session::new();
            s.geo = Some(Arc::new(fetcher));
            let (lon, lat) = bbox.centre();
            let crs = format!("EPSG:{}", bimcraft_core::geo::utm_epsg(lon, lat));
            let name = s.model.coordinates.active.clone();
            s.execute("location", &serde_json::json!({"name": name, "crs": crs, "latitude": lat, "longitude": lon}))?;
            println!("{}", s.execute("fetch_elevation", &serde_json::json!({"bbox": bbox.as_array()}))?);
            s.execute("save", &serde_json::json!({"path": out}))?;
        }
        _ => return Err("the first argument is osm or terrain".into()),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(why) = run(&args) {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
