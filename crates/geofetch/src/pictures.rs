//! A plant's picture, found by its botanical name alone, when the user asks for pictures (off unless they tick it): the picture
//! of Wikipedia's page of that name, and where Wikipedia has none, the picture of DuckDuckGo's answer about the name. Nothing
//! says the picture is of the plant: the name is all that is asked, so the window says a picture may be wrong. A picture is
//! shown and kept in the fetcher's cache; it is never put in a project, since its licence is its owner's.
//!
//! Wikipedia's summary is its REST API (`/api/rest_v1/page/summary/<title>`, a path and no query); DuckDuckGo's is its
//! Instant Answer API (`api.duckduckgo.com/?q=…&format=json`), the one query the fetcher makes ([`crate::net::answer_query`]).
//! Both are free services: one request for a plant picked, kept a month, never ahead or in bulk.

use std::sync::Arc;

use bimcraft_core::geo::{MAX_PICTURE_SIDE, Picture};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::cache::{Cache, key};
use crate::net::{Net, answer_query};

/// How long a picture is kept, seconds: thirty days.
pub const TTL: u64 = 30 * 24 * 3600;
/// The most a summary or an answer may be, bytes.
pub const MAX_ANSWER: u64 = 512 << 10;
/// The most a picture's file may be, bytes.
pub const MAX_FILE: u64 = 4 << 20;
/// The most a picture's file may be across before it is brought down, pixels.
const MAX_SOURCE_SIDE: usize = 4096;
/// The side a picture is brought down to, pixels: the window shows it small.
pub const SIDE: u32 = 512;

const WIKIPEDIA: &str = "https://en.wikipedia.org/api/rest_v1/page/summary/";
const ANSWERS: &str = "https://api.duckduckgo.com/";
const DUCK: &str = "https://duckduckgo.com";

pub struct Pictures {
    net: Arc<dyn Net>,
    cache: Arc<Cache>,
}

/// A picture's file as RGBA no larger than [`SIDE`] a side: a JPEG or a PNG, its size read and checked before it is decoded.
pub fn decode(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let (rgba, w, h) = if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        let options = DecoderOptions::default().set_max_width(MAX_SOURCE_SIDE).set_max_height(MAX_SOURCE_SIDE);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        decoder.decode_headers().map_err(|e| format!("it is not a JPEG BIMCraft can read: {e:?}"))?;
        let (w, h) = decoder.dimensions().ok_or("it has no size")?;
        if w == 0 || h == 0 || w > MAX_SOURCE_SIDE || h > MAX_SOURCE_SIDE {
            return Err(format!("a picture is up to {MAX_SOURCE_SIDE} pixels a side, not {w} x {h}"));
        }
        let data = decoder.decode().map_err(|e| format!("it is not a JPEG BIMCraft can read: {e:?}"))?;
        let rgba: Vec<u8> = if data.len() == w * h * 3 {
            data.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect()
        } else if data.len() == w * h {
            data.iter().flat_map(|g| [*g, *g, *g, 255]).collect()
        } else {
            return Err("it is not a JPEG of colour BIMCraft can read".into());
        };
        (rgba, w, h)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut decoder = png::Decoder::new(bytes);
        decoder.set_limits(png::Limits { bytes: MAX_SOURCE_SIDE * MAX_SOURCE_SIDE * 4 + (1 << 20) });
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|e| format!("it is not a PNG BIMCraft can read: {e}"))?;
        let (w, h) = (reader.info().width as usize, reader.info().height as usize);
        if w == 0 || h == 0 || w > MAX_SOURCE_SIDE || h > MAX_SOURCE_SIDE {
            return Err(format!("a picture is up to {MAX_SOURCE_SIDE} pixels a side, not {w} x {h}"));
        }
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut buf).map_err(|e| format!("the picture is damaged: {e}"))?;
        let data = &buf[..frame.buffer_size().min(buf.len())];
        let pixels = w * h;
        let rgba: Vec<u8> = match frame.color_type {
            png::ColorType::Rgba if data.len() == pixels * 4 => data.to_vec(),
            png::ColorType::Rgb if data.len() == pixels * 3 => {
                data.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect()
            }
            png::ColorType::GrayscaleAlpha if data.len() == pixels * 2 => {
                data.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
            }
            png::ColorType::Grayscale if data.len() == pixels => data.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
            c => return Err(format!("it is not an 8-bit colour picture: {c:?} in {} bytes for {w} x {h}", data.len())),
        };
        (rgba, w, h)
    } else {
        return Err("it is neither a JPEG nor a PNG".into());
    };
    Ok(smaller(&rgba, w, h))
}

/// The picture no larger than [`SIDE`] a side: each pixel the mean of the ones it stands for.
fn smaller(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, u32, u32) {
    let side = SIDE.min(MAX_PICTURE_SIDE) as usize;
    let longest = w.max(h);
    if longest <= side {
        return (rgba.to_vec(), w as u32, h as u32);
    }
    let (nw, nh) = ((w * side / longest).max(1), (h * side / longest).max(1));
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1).min(h));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1).min(w));
            let mut sum = [0u32; 4];
            for row in y0..y1 {
                for p in rgba.get((row * w + x0) * 4..(row * w + x1) * 4).unwrap_or_default().as_chunks::<4>().0 {
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += u32::from(*v);
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)).max(1) as u32;
            out.extend(sum.map(|s| (s / n) as u8));
        }
    }
    (out, nw as u32, nh as u32)
}

/// The text at `path` of a JSON reply, where it is one.
fn text_at<'a>(v: &'a serde_json::Value, path: &[&str]) -> Option<&'a str> {
    path.iter().try_fold(v, |v, k| v.get(k)).and_then(serde_json::Value::as_str)
}

/// An address without what follows its path: Wikimedia adds where a file was asked from, which the fetcher does not send.
fn bare(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// A page's address as a credit: a line of plain text, or the fallback.
fn credit(page: Option<&str>, fallback: &str) -> String {
    page.filter(|p| p.starts_with("https://") && p.len() <= 300 && !p.chars().any(|c| c.is_control() || c.is_whitespace()))
        .map_or_else(|| fallback.to_string(), str::to_string)
}

impl Pictures {
    pub fn new(net: Arc<dyn Net>, cache: Arc<Cache>) -> Pictures {
        Pictures { net, cache }
    }

    /// The address of Wikipedia's summary of the page of this name, or none for a name that is not plain letters.
    pub fn wikipedia(botanical: &str) -> Option<String> {
        answer_query(botanical).map(|_| format!("{WIKIPEDIA}{}", botanical.replace(' ', "_")))
    }

    /// The address of DuckDuckGo's answer about this name.
    pub fn duckduckgo(botanical: &str) -> Option<String> {
        answer_query(botanical).map(|q| format!("{ANSWERS}?{q}"))
    }

    /// Where the picture of this plant is, and its credit: Wikipedia's, then DuckDuckGo's; none where neither has one. A service
    /// that has no such page says 404, which is no picture rather than an error.
    fn find(&self, botanical: &str) -> Result<Option<(String, String)>, String> {
        let (Some(wikipedia), Some(duck)) = (Self::wikipedia(botanical), Self::duckduckgo(botanical)) else { return Ok(None) };
        let mut failed = None;
        let ask = |url: &str| match self.net.get(url, MAX_ANSWER) {
            Ok(reply) => Ok(serde_json::from_slice::<serde_json::Value>(&reply.body).ok()),
            Err(e) if e.status == Some(404) => Ok(None),
            Err(e) => Err(e.to_string()),
        };
        match ask(&wikipedia) {
            Ok(Some(v)) => {
                if let Some(source) = text_at(&v, &["thumbnail", "source"]) {
                    return Ok(Some((bare(source).to_string(), credit(text_at(&v, &["content_urls", "desktop", "page"]), "Wikipedia"))));
                }
            }
            Ok(None) => {}
            Err(e) => failed = Some(e),
        }
        match ask(&duck) {
            Ok(Some(v)) => {
                // The answer's picture is a file of DuckDuckGo's own: `/i/<name>`.
                if let Some(image) = text_at(&v, &["Image"]).filter(|i| i.starts_with("/i/")) {
                    let from = credit(text_at(&v, &["AbstractURL"]), "DuckDuckGo");
                    return Ok(Some((format!("{DUCK}{}", bare(image)), format!("DuckDuckGo: {from}"))));
                }
            }
            Ok(None) => {}
            Err(e) => failed = Some(failed.unwrap_or(e)),
        }
        failed.map_or(Ok(None), Err)
    }

    /// The picture of the plant of this name, from the cache or the network; none where nothing is found. What is kept is only
    /// what decodes, with its credit.
    pub fn plant(&self, botanical: &str) -> Result<Option<Picture>, String> {
        let name = botanical.trim();
        let (file, from) = (key(&[b"plant-picture", name.as_bytes()]), key(&[b"plant-picture-from", name.as_bytes()]));
        if let (Some(bytes), Some(credit)) = (self.cache.read(&file, TTL), self.cache.read(&from, TTL))
            && let (Ok((rgba, width, height)), Ok(credit)) = (decode(&bytes), String::from_utf8(credit))
        {
            let picture = Picture { rgba, width, height, from: credit, cached: true };
            if picture.check().is_ok() {
                return Ok(Some(picture));
            }
        }
        let Some((url, credit)) = self.find(name).map_err(|e| format!("picture of {name}: {e}"))? else { return Ok(None) };
        let reply = self.net.get(&url, MAX_FILE).map_err(|e| format!("picture of {name}: {e}"))?;
        let (rgba, width, height) = decode(&reply.body).map_err(|e| format!("picture of {name}: {e}"))?;
        let picture = Picture { rgba, width, height, from: credit, cached: false };
        picture.check().map_err(|e| format!("picture of {name}: {e}"))?;
        self.cache.write(&file, &reply.body);
        self.cache.write(&from, picture.from.as_bytes());
        Ok(Some(picture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::Allow;
    use crate::testing::{Fake, Scratch};

    fn png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&rgb.repeat((width * height) as usize)).unwrap();
        w.finish().unwrap();
        out
    }

    const THUMB: &str = "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/a1/Acer_%285098%29.jpg/330px-Acer_%285098%29.jpg";

    fn summary() -> String {
        format!(
            r#"{{"type":"standard","title":"Acer saccharum","thumbnail":{{"source":"{THUMB}?utm_source=en.wikipedia.org&utm_campaign=api","width":330,"height":248}},"content_urls":{{"desktop":{{"page":"https://en.wikipedia.org/wiki/Acer_saccharum"}}}}}}"#
        )
    }

    fn pictures(net: Arc<Fake>, dir: &Scratch) -> Pictures {
        Pictures::new(net, Arc::new(Cache::new(Some(dir.0.clone()))))
    }

    #[test]
    fn every_address_asked_is_one_the_fetcher_may_reach() {
        let allow = Allow::standard();
        for url in [Pictures::wikipedia("Acer saccharum").unwrap(), Pictures::duckduckgo("Acer saccharum").unwrap(), THUMB.to_string()] {
            assert!(allow.allows(&url), "{url}");
        }
        assert_eq!(Pictures::wikipedia("Acer saccharum").unwrap(), "https://en.wikipedia.org/api/rest_v1/page/summary/Acer_saccharum");
        assert_eq!(
            Pictures::duckduckgo("Acer saccharum").unwrap(),
            "https://api.duckduckgo.com/?q=Acer+saccharum&format=json&no_html=1&skip_disambig=1&t=bimcraft"
        );
        // A name that is not plain letters asks nothing.
        for name in ["", "Acer/../x", "Acer?x=1", "Acer&x", "Acer × freemanii", "a\nb", &"a".repeat(200)] {
            assert!(Pictures::wikipedia(name).is_none() && Pictures::duckduckgo(name).is_none(), "{name:?}");
        }
    }

    #[test]
    fn wikipedias_picture_is_fetched_once_without_its_tracking_and_then_kept() {
        let dir = Scratch::new("pictures");
        let net = Arc::new(
            Fake::new().get(&Pictures::wikipedia("Acer saccharum").unwrap(), summary().as_bytes()).get(THUMB, &png(8, 6, [10, 200, 30])),
        );
        let p = pictures(net.clone(), &dir);
        let first = p.plant("Acer saccharum").unwrap().unwrap();
        assert_eq!((first.width, first.height, first.cached), (8, 6, false));
        assert_eq!(&first.rgba[0..4], &[10, 200, 30, 255]);
        assert_eq!(first.from, "https://en.wikipedia.org/wiki/Acer_saccharum");
        first.check().unwrap();
        let asked: Vec<String> = net.asked().into_iter().map(|(_, url, _)| url).collect();
        assert_eq!(asked, [Pictures::wikipedia("Acer saccharum").unwrap(), THUMB.to_string()], "no DuckDuckGo, no query on the file");
        let again = p.plant("Acer saccharum").unwrap().unwrap();
        assert!(again.cached && again.rgba == first.rgba && again.from == first.from);
        assert_eq!(net.asked().len(), 2, "the second was the cache's");
    }

    #[test]
    fn duckduckgo_is_asked_only_where_wikipedia_has_no_picture() {
        let dir = Scratch::new("pictures-duck");
        let answer = r#"{"Heading":"Carex x","Image":"/i/abc123.jpg","AbstractURL":"https://en.wikipedia.org/wiki/Carex"}"#;
        // Wikipedia has no page (404, the fake's answer to what it does not know).
        let net = Arc::new(
            Fake::new()
                .get(&Pictures::duckduckgo("Carex x").unwrap(), answer.as_bytes())
                .get("https://duckduckgo.com/i/abc123.jpg", &png(4, 4, [1, 2, 3])),
        );
        let found = pictures(net.clone(), &dir).plant("Carex x").unwrap().unwrap();
        assert_eq!((found.width, &found.rgba[0..4]), (4, &[1, 2, 3, 255][..]));
        assert_eq!(found.from, "DuckDuckGo: https://en.wikipedia.org/wiki/Carex");
        assert_eq!(net.asked().len(), 3);
        // A page without a picture goes on to DuckDuckGo too; an answer whose picture is elsewhere is not followed.
        let net = Arc::new(
            Fake::new()
                .get(&Pictures::wikipedia("Poa y").unwrap(), br#"{"type":"standard","title":"Poa y"}"#)
                .get(&Pictures::duckduckgo("Poa y").unwrap(), br#"{"Image":"https://evil.example/x.jpg"}"#),
        );
        assert!(pictures(net.clone(), &Scratch::new("pictures-none")).plant("Poa y").unwrap().is_none());
        assert_eq!(net.asked().len(), 2);
        // Neither knows the name: no picture, and no error.
        let net = Arc::new(Fake::new());
        assert!(pictures(net, &Scratch::new("pictures-unknown")).plant("Zzyzx nonexistus").unwrap().is_none());
    }

    #[test]
    fn a_failure_says_which_plant_and_keeps_nothing() {
        let dir = Scratch::new("pictures-bad");
        let wiki = Pictures::wikipedia("Acer saccharum").unwrap();
        // The service is down for both.
        let net = Arc::new(Fake::new().status("GET", &wiki, 503, None).status(
            "GET",
            &Pictures::duckduckgo("Acer saccharum").unwrap(),
            503,
            None,
        ));
        let e = pictures(net, &dir).plant("Acer saccharum").unwrap_err();
        assert!(e.contains("picture of Acer saccharum") && e.contains("503"), "{e}");
        // What comes is not a picture.
        let net = Arc::new(Fake::new().get(&wiki, summary().as_bytes()).get(THUMB, b"<html>blocked</html>"));
        let p = pictures(net, &dir);
        let e = p.plant("Acer saccharum").unwrap_err();
        assert!(e.contains("neither a JPEG nor a PNG"), "{e}");
        assert!(p.cache.read(&key(&[b"plant-picture", b"Acer saccharum"]), TTL).is_none());
        // A reply that is not JSON is no picture.
        let net = Arc::new(Fake::new().get(&wiki, b"<html>"));
        assert!(pictures(net, &Scratch::new("pictures-html")).plant("Acer saccharum").unwrap().is_none());
    }

    #[test]
    fn a_large_picture_is_brought_down_and_a_huge_or_broken_one_refused() {
        let (rgba, w, h) = decode(&png(1200, 600, [90, 60, 30])).unwrap();
        assert_eq!((w, h, rgba.len()), (512, 256, 512 * 256 * 4));
        assert_eq!(&rgba[0..4], &[90, 60, 30, 255]);
        let mut huge = png(8, 8, [0, 0, 0]);
        huge[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        assert!(decode(&huge).is_err());
        for bytes in [&b""[..], b"GIF89a", &[0xFF, 0xD8, 0xFF, 0xE0, 0, 1, 2], &png(8, 8, [0, 0, 0])[..40]] {
            assert!(decode(bytes).is_err());
        }
    }
}
