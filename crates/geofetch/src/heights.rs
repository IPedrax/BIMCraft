//! The ground's heights: Terrain Tiles, open elevation data on AWS (https://registry.opendata.aws/terrain-tiles/), fetched a tile at a
//! time when `fetch_elevation` asks for the few an area takes, decoded to metres and kept a month (they were last made in 2017).
//!
//! A tile is a 256 x 256 PNG of the Web Mercator map in the Terrarium encoding, which its makers publish
//! (https://github.com/tilezen/joerd/blob/master/docs/formats.md): `(red * 256 + green + blue / 256) - 32768` metres. What it is made of
//! differs by country, and each source asks to be credited: [`ATTRIBUTION`], as its page words it.

use std::sync::Arc;

use bimcraft_core::geo::HeightTile;

use crate::cache::{Cache, key};
use crate::net::Net;

/// How long a tile is kept, seconds: thirty days.
pub const TTL: u64 = 30 * 24 * 3600;
/// The most a tile's file may be, bytes: one of rough ground takes some 100 KB, and one with nothing to compress 200.
pub const MAX_TILE: u64 = 512 << 10;
/// The finest zoom the tiles go to.
pub const MAX_ZOOM: u8 = 15;
/// Where the tiles are.
pub const BASE: &str = "https://elevation-tiles-prod.s3.amazonaws.com/terrarium";
/// What the tiles' makers ask to be said where they are used (https://github.com/tilezen/joerd/blob/master/docs/attribution.md).
pub const ATTRIBUTION: &str = "Terrain Tiles: ArcticDEM terrain data DEM(s) were created from DigitalGlobe, Inc., imagery and funded under National Science \
     Foundation awards 1043681, 1559691, and 1542736; Australia terrain data © Commonwealth of Australia (Geoscience Australia) 2017; \
     Austria terrain data © offene Daten Österreichs – Digitales Geländemodell (DGM) Österreich; Canada terrain data contains information \
     licensed under the Open Government Licence – Canada; Europe terrain data produced using Copernicus data and information funded by the \
     European Union - EU-DEM layers; Global ETOPO1 terrain data U.S. National Oceanic and Atmospheric Administration; Mexico terrain data \
     source: INEGI, Continental relief, 2016; New Zealand terrain data Copyright 2011 Crown copyright (c) Land Information New Zealand and \
     the New Zealand Government (All rights reserved); Norway terrain data © Kartverket; United Kingdom terrain data © Environment Agency \
     copyright and/or database right 2015. All rights reserved; United States 3DEP (formerly NED) and global GMTED2010 and SRTM terrain \
     data courtesy of the U.S. Geological Survey.";

pub struct Heights {
    net: Arc<dyn Net>,
    cache: Arc<Cache>,
}

/// A tile's picture as heights, or why it is none: the picture is read as a map tile's is, under the same limits.
pub fn decode(bytes: &[u8]) -> Result<HeightTile, String> {
    let picture = crate::tiles::decode(bytes)?;
    let metres = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|[r, g, b, _]| f32::from(*r) * 256.0 + f32::from(*g) + f32::from(*b) / 256.0 - 32768.0)
        .collect();
    let tile = HeightTile { metres, side: picture.side, cached: false };
    tile.check()?;
    Ok(tile)
}

impl Heights {
    pub fn new(net: Arc<dyn Net>, cache: Arc<Cache>) -> Heights {
        Heights { net, cache }
    }

    /// The address of a tile, or why there is no such tile.
    pub fn url(zoom: u8, x: u32, y: u32) -> Result<String, String> {
        if zoom > MAX_ZOOM {
            return Err(format!("the elevation data has no tiles finer than zoom {MAX_ZOOM}, not {zoom}"));
        }
        let n = 1u64 << zoom;
        if u64::from(x) >= n || u64::from(y) >= n {
            return Err(format!("there is no tile {x}/{y} at zoom {zoom}: there are {n} columns and rows"));
        }
        Ok(format!("{BASE}/{zoom}/{x}/{y}.png"))
    }

    /// A tile, from the cache or the network. What is kept is only what decodes.
    pub fn tile(&self, zoom: u8, x: u32, y: u32) -> Result<HeightTile, String> {
        let url = Self::url(zoom, x, y)?;
        let name = key(&[b"terrarium", url.as_bytes()]);
        if let Some(mut tile) = self.cache.read(&name, TTL).and_then(|b| decode(&b).ok()) {
            tile.cached = true;
            return Ok(tile);
        }
        let reply = self.net.get(&url, MAX_TILE).map_err(|e| format!("elevation tile {zoom}/{x}/{y}: {e}"))?;
        let tile = decode(&reply.body).map_err(|e| format!("elevation tile {zoom}/{x}/{y}: {e}"))?;
        self.cache.write(&name, &reply.body);
        Ok(tile)
    }
}

#[cfg(test)]
mod tests {
    use bimcraft_core::geo::GeoSource;

    use super::*;
    use crate::testing::{Fake, Scratch};

    /// A tile that is one colour all over.
    fn plain(rgb: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, 256, 256);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = (0..256 * 256).flat_map(|_| rgb).collect();
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&data).unwrap();
        w.finish().unwrap();
        out
    }

    #[test]
    fn terrarium_pixels_decode_to_metres() {
        // The makers' own example, the sea, and a trench.
        for (rgb, metres) in [([137, 219, 68], 2_523.265_6), ([128, 0, 0], 0.0), ([85, 0, 128], -11_007.5)] {
            let t = decode(&plain(rgb)).unwrap();
            assert_eq!((t.side, t.metres.len()), (256, 256 * 256));
            assert!((t.metres[777] - metres).abs() < 0.001, "{rgb:?}: {}", t.metres[777]);
        }
        // White is 32 km up, which no ground is.
        assert!(decode(&plain([255; 3])).unwrap_err().contains("none on Earth"));
        assert!(decode(b"<html>").is_err());
    }

    #[test]
    fn geofetch_fetches_elevation_tiles_through_the_fake_net() {
        let url = Heights::url(12, 2200, 1343).unwrap();
        assert_eq!(url, "https://elevation-tiles-prod.s3.amazonaws.com/terrarium/12/2200/1343.png");
        assert!(crate::net::Allow::standard().allows(&url));
        // Nothing else of that service, nor another bucket.
        for no in [
            "https://elevation-tiles-prod.s3.amazonaws.com/geotiff/12/2200/1343.tif",
            "https://s3.amazonaws.com/other/terrarium/1/1/1.png",
            "https://elevation-tiles-prod.s3.amazonaws.com/terrarium/1/1/1.png?x=1",
        ] {
            assert!(!crate::net::Allow::standard().allows(no), "{no}");
        }
        let dir = Scratch::new("heights");
        let net = Arc::new(Fake::new().get(&url, &plain([128, 100, 0])));
        let f = crate::Geofetch::new(net.clone(), Arc::new(Cache::new(Some(dir.0.clone()))), crate::net::OVERPASS);
        let first = f.heights(12, 2200, 1343).unwrap();
        assert_eq!((first.metres[0], first.cached), (100.0, false));
        // The second is the one kept.
        assert!(f.heights(12, 2200, 1343).unwrap().cached);
        assert_eq!(net.asked().len(), 1);
        assert!(f.attribution("elevation").contains("U.S. Geological Survey"));
        assert!(f.heights(16, 0, 0).unwrap_err().contains("zoom 15"));
        assert!(f.heights(1, 2, 0).unwrap_err().contains("no tile"));
        assert!(f.heights(12, 1, 1).is_err(), "a tile that does not come is said");
    }
}
