//! PDF for sheets and views, written with krilla (MIT/Apache, the PDF writer Typst uses): a page a drawing, its lines and
//! fills as paths, its pictures as images; or each page a picture of itself (`raster`). The lettering is our strokes, so a
//! page needs no fonts. A file may be an archive (PDF/A-1b, 2b, 2u, 3b, 4), which krilla checks as it writes: a file that
//! wouldn't be one is refused, not written.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::configure::{Archival, ConfigurationBuilder, PdfVersion};
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::{BitsPerComponent, CustomImage, Image, ImageColorspace};
use krilla::metadata::{DateTime, Metadata};
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, Stroke, StrokeDash};
use krilla::surface::Surface;
use krilla::{Document, SerializeSettings};
use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::render::{Drawing, Prim, Rgb};

/// Where a drawing lies on its page: `k` paper mm to the drawing's pixel, its pixel (0, 0) `at` mm from the paper's top left
/// corner, and drawn only inside `clip` (left, top, width, height, mm from the top left) when there is one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub k: f64,
    pub at: P2,
    pub clip: Option<[f64; 4]>,
}

/// A page made a picture: width and height in pixels and their RGBA, covering the whole paper.
pub type Picture = (u32, u32, Vec<u8>);

/// A part of a page that, clicked, goes to a place on another page or on its own. Nothing is drawn for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    /// Left, top, width and height, mm from the paper's top left corner.
    pub area: [f64; 4],
    /// The page it goes to, from 0, and the point of it that comes to the top left of the reader's window, mm from its top left
    /// corner.
    pub page: usize,
    pub at: P2,
    /// What is there, in words, which a reader may show or say.
    pub says: String,
}

/// A page: a drawing on `paper` mm, where `place` puts it (none, at full size from the corner: a sheet on its own paper), and
/// its title in the file's bookmarks, if it has one. `marks` are hairlines on the paper (mm from its top left: a tiled page's
/// cut marks), and `picture`, when there is one, is printed in the drawing's place: the page made a picture. `links` go to
/// other places in the file.
pub struct Page<'a> {
    pub drawing: &'a Drawing,
    pub paper: P2,
    pub place: Option<Place>,
    pub title: Option<String>,
    pub marks: Vec<[P2; 2]>,
    pub picture: Option<Picture>,
    pub links: Vec<Link>,
}

impl<'a> Page<'a> {
    /// `drawing` at full size from the corner of `paper`, untitled.
    pub fn new(drawing: &'a Drawing, paper: P2) -> Page<'a> {
        Page { drawing, paper, place: None, title: None, marks: Vec::new(), picture: None, links: Vec::new() }
    }
}

/// Which archive standard a file keeps to. The `a` levels (tagged, for accessibility) are not offered: a drawing has no
/// reading order to tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Archive {
    /// An ordinary PDF.
    #[default]
    None,
    /// PDF/A-1b (ISO 19005-1): PDF 1.4, nothing see-through (a picture's clear parts are made white).
    A1b,
    /// PDF/A-2b (ISO 19005-2), the usual archive: PDF 1.7.
    A2b,
    /// PDF/A-2u: 2b, every letter mapped to Unicode (a drawing's letters are strokes, so the same file).
    A2u,
    /// PDF/A-3b (ISO 19005-3): 2b, and files may be attached.
    A3b,
    /// PDF/A-4 (ISO 19005-4): PDF 2.0.
    A4,
}

impl Archive {
    pub const ALL: [Archive; 6] = [Archive::None, Archive::A1b, Archive::A2b, Archive::A2u, Archive::A3b, Archive::A4];

    pub fn label(self) -> &'static str {
        match self {
            Archive::None => "None",
            Archive::A1b => "PDF/A-1b",
            Archive::A2b => "PDF/A-2b",
            Archive::A2u => "PDF/A-2u",
            Archive::A3b => "PDF/A-3b",
            Archive::A4 => "PDF/A-4",
        }
    }

    fn krilla(self) -> Option<Archival> {
        match self {
            Archive::None => None,
            Archive::A1b => Some(Archival::A1_B),
            Archive::A2b => Some(Archival::A2_B),
            Archive::A2u => Some(Archival::A2_U),
            Archive::A3b => Some(Archival::A3_B),
            Archive::A4 => Some(Archival::A4),
        }
    }
}

/// The PDF version of a file that isn't an archive (an archive's is its standard's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Version {
    #[serde(rename = "1.4")]
    V14,
    #[serde(rename = "1.5")]
    V15,
    #[serde(rename = "1.6")]
    V16,
    #[default]
    #[serde(rename = "1.7")]
    V17,
    #[serde(rename = "2.0")]
    V20,
}

impl Version {
    pub const ALL: [Version; 5] = [Version::V14, Version::V15, Version::V16, Version::V17, Version::V20];

    pub fn label(self) -> &'static str {
        match self {
            Version::V14 => "1.4",
            Version::V15 => "1.5",
            Version::V16 => "1.6",
            Version::V17 => "1.7",
            Version::V20 => "2.0",
        }
    }

    fn krilla(self) -> PdfVersion {
        match self {
            Version::V14 => PdfVersion::Pdf14,
            Version::V15 => PdfVersion::Pdf15,
            Version::V16 => PdfVersion::Pdf16,
            Version::V17 => PdfVersion::Pdf17,
            Version::V20 => PdfVersion::Pdf20,
        }
    }
}

/// The creating application's default name.
pub const CREATOR: &str = "BIMCraft";

/// The producing application's default name, including this build's version.
pub fn producer() -> String {
    format!("{CREATOR} {}", env!("CARGO_PKG_VERSION"))
}

/// How a PDF file is written, besides its pages.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub archive: Archive,
    /// Ignored for an archive, which has its standard's.
    pub version: Version,
    /// Each page a picture at the page setup's resolution instead of lines: for a printer or a reader that struggles
    /// with a big drawing, or a file nobody should take the lines out of.
    pub raster: bool,
    /// On a drawing tiled across pages, a hairline in the margin at each edge that meets another page: where to cut it.
    pub cut_marks: bool,
    /// The document's title (none, the first page's bookmark or the file's name), author, subject and keywords.
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Vec<String>,
    /// The creating and producing tools: none keeps BIMCraft's defaults, a blank string omits the entry,
    /// any other string is used as given (in both Info and XMP).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    /// When it was made, seconds since 1970 (UTC); none, no date.
    pub created: Option<u64>,
}

/// Points to the mm.
const PT: f64 = 72.0 / 25.4;

/// A picture of RGB pixels and, when any isn't all there, their alpha: an image krilla writes as it is.
#[derive(Clone)]
struct Pixels {
    size: (u32, u32),
    rgb: Arc<Vec<u8>>,
    alpha: Option<Arc<Vec<u8>>>,
    hash: u64,
}

impl Hash for Pixels {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.hash.hash(state);
    }
}

impl CustomImage for Pixels {
    fn color_channel(&self) -> &[u8] {
        &self.rgb
    }
    fn alpha_channel(&self) -> Option<&[u8]> {
        self.alpha.as_deref().map(Vec::as_slice)
    }
    fn bits_per_component(&self) -> BitsPerComponent {
        BitsPerComponent::Eight
    }
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn icc_profile(&self) -> Option<&[u8]> {
        None
    }
    fn color_space(&self) -> ImageColorspace {
        ImageColorspace::Rgb
    }
}

/// Channel `c` of a colour `a` opaque (0 to 255) as it is on white.
fn over_white(c: u8, a: u8) -> u8 {
    ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8
}

/// RGBA pixels as an image: their alpha kept where any isn't opaque, unless `opaque` asks it laid on white (PDF/A-1 has
/// nothing see-through). None when the pixels aren't as many as the size says.
fn image(width: u32, height: u32, rgba: &[u8], opaque: bool) -> Option<Image> {
    let n = (width as usize).checked_mul(height as usize)?;
    if width == 0 || height == 0 || rgba.len() != n.checked_mul(4)? {
        return None;
    }
    let pixels = rgba.as_chunks::<4>().0;
    let clear = clear(rgba);
    let rgb: Vec<u8> = if clear && opaque {
        pixels.iter().flat_map(|[r, g, b, a]| [over_white(*r, *a), over_white(*g, *a), over_white(*b, *a)]).collect()
    } else {
        pixels.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]).collect()
    };
    let alpha = (clear && !opaque).then(|| pixels.iter().map(|[.., a]| *a).collect::<Vec<u8>>());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (width, height, &rgb, &alpha).hash(&mut h);
    let pixels = Pixels { size: (width, height), rgb: Arc::new(rgb), alpha: alpha.map(Arc::new), hash: h.finish() };
    Image::from_custom(pixels, false).ok()
}

/// The dots to an inch a photo prints at, where it has them.
const PHOTO_DPI: f64 = 300.0;

/// Photo `p`, drawn `size` pixels of `mm` each, as a JPEG as fine as it prints; none where the drawing's own pixels are as fine.
fn finer(p: &crate::render::Full, size: (u32, u32), mm: f64) -> Option<Image> {
    let (w, h) = p.picture.size();
    let [l, t, r, b] = p.part;
    let (w, h) = (w as f64 * (r - l).abs(), h as f64 * (b - t).abs());
    let most = (w / f64::from(size.0)).min(h / f64::from(size.1));
    let by = (mm / 25.4 * PHOTO_DPI).min(most);
    if by.is_nan() || by <= 1.0 {
        return None;
    }
    let px = |n: u32| (f64::from(n) * by).round().clamp(1.0, 65_535.0) as u16;
    let (w, h) = (px(size.0), px(size.1));
    let rgba = p.rgba(w.into(), h.into());
    let mut file = Vec::new();
    jpeg_encoder::Encoder::new(&mut file, 90).encode(&rgba, w, h, jpeg_encoder::ColorType::Rgba).ok()?;
    Image::from_jpeg(file.into(), false).ok()
}

/// Whether any of the pixels of `rgba` is see-through.
fn clear(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().any(|[.., a]| *a < 255)
}

/// A placed picture, drawn `size` pixels of `mm` each: its own pixels, as many as print, a PNG's as they are; and where on the
/// image it lies, 0 to 1 across and down (the image may reach a part of a pixel past it).
fn placed(p: &crate::render::Full, size: (u32, u32), mm: f64, opaque: bool) -> Option<(Image, [f64; 4])> {
    let there = p.there()?;
    let [l, t, r, b] = there;
    // What it is cut to is the page's path, so a photo stays a JPEG, which has nothing see-through.
    let p = crate::render::Full { cut: None, ..p.clone().within((l, t), (r, b)) };
    let (pw, ph) = p.picture.size();
    let px = |of: usize, share: f64, drawn: u32, shown: f64| {
        let print = f64::from(drawn) * shown * mm / 25.4 * PHOTO_DPI;
        (of as f64 * share.abs()).min(print).round().clamp(1.0, 65_535.0) as u16
    };
    let (w, h) = (px(pw, p.part[2] - p.part[0], size.0, r - l), px(ph, p.part[3] - p.part[1], size.1, b - t));
    let rgba = p.rgba(w.into(), h.into());
    let image = if p.picture.is_jpeg() {
        let mut file = Vec::new();
        jpeg_encoder::Encoder::new(&mut file, 90).encode(&rgba, w, h, jpeg_encoder::ColorType::Rgba).ok()?;
        Image::from_jpeg(file.into(), false).ok()?
    } else {
        image(w.into(), h.into(), &rgba, opaque)?
    };
    Some((image, there))
}

fn colour(c: Rgb) -> krilla::color::rgb::Color {
    krilla::color::rgb::Color::new(c.0, c.1, c.2)
}

/// A path through `pts`, closed or not; none when it has no length to draw.
fn path(rings: &[&[(f32, f32)]], closed: bool) -> Option<krilla::geom::Path> {
    let mut pb = PathBuilder::new();
    for pts in rings {
        let mut points = pts.iter().filter(|(x, y)| x.is_finite() && y.is_finite());
        let Some((x, y)) = points.next() else { continue };
        pb.move_to(*x, *y);
        for (x, y) in points {
            pb.line_to(*x, *y);
        }
        if closed {
            pb.close();
        }
    }
    pb.finish()
}

/// Draws the drawing of a page on `surface`, in points from the paper's top left.
fn draw(surface: &mut Surface, d: &Drawing, place: Option<Place>, opaque: bool) {
    let Place { k, at, clip } = place.unwrap_or(Place { k: 1.0 / d.view.scale, at: P2(0.0, 0.0), clip: None });
    let mut pushed = 0;
    if let Some([l, t, w, h]) = clip {
        let rect = Rect::from_xywh((l * PT) as f32, (t * PT) as f32, (w * PT) as f32, (h * PT) as f32);
        let clip = rect.and_then(|r| {
            let mut pb = PathBuilder::new();
            pb.push_rect(r);
            pb.finish()
        });
        if let Some(clip) = clip {
            surface.push_clip_path(&clip, &FillRule::NonZero);
            pushed += 1;
        }
    }
    let s = (k * PT) as f32;
    surface.push_transform(&Transform::from_row(s, 0.0, 0.0, s, (at.0 * PT) as f32, (at.1 * PT) as f32));
    pushed += 1;
    for (i, p) in d.paint_prims() {
        match p {
            Prim::Text { .. } => continue,
            Prim::Fill { rings, color } => {
                let rings: Vec<&[(f32, f32)]> = rings.iter().map(Vec::as_slice).collect();
                let Some(path) = path(&rings, true) else { continue };
                surface.set_stroke(None);
                // A page with nothing see-through has it in the colour it is on white.
                let (color, alpha) = match d.alpha(i) {
                    a if opaque => (Rgb(over_white(color.0, a), over_white(color.1, a), over_white(color.2, a)), 255),
                    a => (*color, a),
                };
                let opacity = NormalizedF32::new(f32::from(alpha) / 255.0).unwrap_or(NormalizedF32::ONE);
                surface.set_fill(Some(Fill { paint: colour(color).into(), rule: FillRule::NonZero, opacity }));
                surface.draw_path(&path);
            }
            Prim::Line { pts, width, color, dash, closed } => {
                let Some(path) = path(&[pts], *closed) else { continue };
                let dash = dash
                    .as_ref()
                    .filter(|d| !d.is_empty() && d.iter().all(|x| x.is_finite() && *x >= 0.0) && d.iter().sum::<f32>() > 0.0)
                    .map(|d| StrokeDash { array: d.clone(), offset: 0.0 });
                let cap = d.cap(i);
                let line_cap = match cap {
                    crate::lines::LineCap::Round => LineCap::Round,
                    crate::lines::LineCap::Square => LineCap::Square,
                    crate::lines::LineCap::Butt | crate::lines::LineCap::Diamond => LineCap::Butt,
                };
                let join = if d.mitred(i) { LineJoin::Miter } else { LineJoin::Round };
                let stroke_width = if width.is_finite() { width.max(0.0) } else { 0.0 };
                surface.set_fill(None);
                surface.set_stroke(Some(Stroke {
                    paint: colour(*color).into(),
                    width: stroke_width,
                    miter_limit: 10.0,
                    line_cap,
                    line_join: join,
                    dash,
                    ..Stroke::default()
                }));
                surface.draw_path(&path);
                if cap == crate::lines::LineCap::Diamond {
                    for diamond in crate::render::diamond_caps(pts, stroke_width, *closed) {
                        if let Some(dp) = self::path(&[&diamond], true) {
                            surface.set_stroke(None);
                            surface.set_fill(Some(Fill { paint: colour(*color).into(), rule: FillRule::NonZero, ..Fill::default() }));
                            surface.draw_path(&dp);
                        }
                    }
                }
            }
            Prim::Image { at, width, height, rgba, angle, full, .. } => {
                let (img, [x0, y0, x1, y1]) = match full {
                    Some(p) if rgba.is_empty() => match placed(p, (*width, *height), k, opaque) {
                        Some((img, there)) => (Some(img), there),
                        None => continue,
                    },
                    None if opaque && *angle == 0.0 && clear(rgba) => {
                        let flat = d.under_image(i, (*at, *width, *height), rgba);
                        (image(*width, *height, flat.as_deref().unwrap_or(rgba), opaque), [0.0, 0.0, 1.0, 1.0])
                    }
                    _ => {
                        let fine = full.as_ref().and_then(|p| finer(p, (*width, *height), k));
                        (fine.or_else(|| image(*width, *height, rgba, opaque)), [0.0, 0.0, 1.0, 1.0])
                    }
                };
                let (w, h) = (f64::from(*width), f64::from(*height));
                let (Some(img), Some(size)) = (img, Size::from_wh(((x1 - x0) * w) as f32, ((y1 - y0) * h) as f32)) else {
                    continue;
                };
                surface.push_transform(&Transform::from_translate(at.0, at.1));
                if angle.is_finite() && *angle != 0.0 {
                    surface.push_transform(&Transform::from_rotate_at(angle.to_degrees(), *width as f32 / 2.0, *height as f32 / 2.0));
                }
                let ring = full
                    .as_ref()
                    .and_then(|f| f.cut.as_ref())
                    .map(|ring| ring.iter().map(|(x, y)| ((x * w) as f32, (y * h) as f32)).collect::<Vec<_>>());
                let ring = ring.and_then(|ring| path(&[&ring], true));
                if let Some(ring) = &ring {
                    surface.push_clip_path(ring, &FillRule::NonZero);
                }
                surface.push_transform(&Transform::from_translate((x0 * w) as f32, (y0 * h) as f32));
                surface.draw_image(img, size);
                surface.pop();
                if ring.is_some() {
                    surface.pop();
                }
                if angle.is_finite() && *angle != 0.0 {
                    surface.pop();
                }
                surface.pop();
            }
        }
    }
    for _ in 0..pushed {
        surface.pop();
    }
}

/// Hairlines on the paper, mm from its top left.
fn marks(surface: &mut Surface, marks: &[[P2; 2]]) {
    let mut pb = PathBuilder::new();
    for [a, b] in marks {
        pb.move_to((a.0 * PT) as f32, (a.1 * PT) as f32);
        pb.line_to((b.0 * PT) as f32, (b.1 * PT) as f32);
    }
    let Some(path) = pb.finish() else { return };
    surface.set_fill(None);
    surface.set_stroke(Some(Stroke { paint: colour(Rgb(0, 0, 0)).into(), width: 0.0, ..Stroke::default() }));
    surface.draw_path(&path);
}

/// `link` as krilla writes it in a file of `pages` pages. None for one of no size or to a page that isn't there, at which krilla
/// would panic.
fn link(link: &Link, pages: usize) -> Option<Annotation> {
    let [x, y, w, h] = link.area.map(|v| (v * PT) as f32);
    let area = Rect::from_xywh(x, y, w, h)?;
    if link.page >= pages {
        return None;
    }
    let to = XyzDestination::new(link.page, Point::from_xy((link.at.0 * PT) as f32, (link.at.1 * PT) as f32));
    let says = link.says.chars().take(256).collect();
    Some(Annotation::new_link(LinkAnnotation::new(area, Target::Destination(to.into())), Some(says)))
}

/// The pages, each a drawing of `paper` mm, as a PDF file.
pub fn pdf(pages: &[(&Drawing, P2)]) -> Vec<u8> {
    let pages: Vec<Page> = pages.iter().map(|(drawing, paper)| Page::new(drawing, *paper)).collect();
    // An ordinary PDF of pages that can be drawn is always written.
    document(&pages, &Settings::default()).unwrap_or_default()
}

/// A date krilla writes, of seconds since 1970.
fn date(secs: u64) -> Option<DateTime> {
    let s = crate::ifc::utc(secs);
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<u8>().ok());
    let year = s.get(0..4).and_then(|x| x.parse::<u16>().ok())?;
    Some(DateTime::new(year).month(n(5, 7)?).day(n(8, 10)?).hour(n(11, 13)?).minute(n(14, 16)?).second(n(17, 19)?))
}

/// The pages as a PDF file written as `settings` asks, with a bookmark for each that has a title. Fails when the file
/// can't be what is asked (an archive it wouldn't pass as), saying why.
pub fn document(pages: &[Page], settings: &Settings) -> Result<Vec<u8>, String> {
    document_with(pages, settings, true)
}

fn document_with(pages: &[Page], settings: &Settings, compress: bool) -> Result<Vec<u8>, String> {
    let mut configuration = ConfigurationBuilder::new();
    match settings.archive.krilla() {
        Some(a) => configuration = configuration.with_archival_validator(a),
        None => configuration = configuration.with_version(settings.version.krilla()),
    }
    let configuration = configuration.finish().map_err(|e| format!("the PDF can't be written so: {e:?}"))?;
    let mut doc = Document::new_with(SerializeSettings {
        compress_content_streams: compress,
        enable_tagging: false,
        configuration,
        ..SerializeSettings::default()
    });
    let opaque = settings.archive == Archive::A1b;
    let mut outline = Outline::new();
    for (index, page) in pages.iter().enumerate() {
        let (w, h) = ((page.paper.0 * PT) as f32, (page.paper.1 * PT) as f32);
        let Some(size) = PageSettings::from_wh(w, h) else {
            return Err(format!("a page of {:.1} × {:.1} mm can't be printed", page.paper.0, page.paper.1));
        };
        let mut p = doc.start_page_with(size);
        let mut surface = p.surface();
        match &page.picture {
            Some((pw, ph, rgba)) => {
                if let (Some(img), Some(size)) = (image(*pw, *ph, rgba, true), Size::from_wh(w, h)) {
                    surface.draw_image(img, size);
                }
            }
            None => draw(&mut surface, page.drawing, page.place, opaque),
        }
        marks(&mut surface, &page.marks);
        surface.finish();
        page.links.iter().filter_map(|l| link(l, pages.len())).for_each(|l| p.add_annotation(l));
        p.finish();
        if let Some(title) = &page.title {
            let to = XyzDestination::new(index, Point::from_xy(0.0, 0.0));
            outline.push_child(OutlineNode::new(title.chars().take(256).collect(), to));
        }
    }
    doc.set_outline(outline);
    let title = settings.title.clone().or_else(|| pages.iter().find_map(|p| p.title.clone()));
    let mut metadata = Metadata::new();
    let creator = settings.creator.as_deref().unwrap_or(CREATOR);
    if !creator.trim().is_empty() {
        metadata = metadata.creator(creator.to_string());
    }
    let producer = settings.producer.clone().unwrap_or_else(producer);
    if !producer.trim().is_empty() {
        metadata = metadata.producer(producer);
    }
    let given = |s: &Option<String>| s.as_ref().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(t) = given(&title) {
        metadata = metadata.title(t);
    }
    if let Some(a) = given(&settings.author) {
        metadata = metadata.authors(vec![a]);
    }
    if let Some(s) = given(&settings.subject) {
        metadata = metadata.description(s);
    }
    let keywords: Vec<String> = settings.keywords.iter().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect();
    if !keywords.is_empty() {
        metadata = metadata.keywords(keywords);
    }
    // An archive is dated (PDF/A-1 needs it): now, unless the settings say when.
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs());
    let created = settings.created.or_else(|| (settings.archive != Archive::None).then(now).flatten());
    if let Some(d) = created.and_then(date) {
        metadata = metadata.creation_date(d);
    }
    doc.set_metadata(metadata);
    doc.finish().map_err(|e| match e {
        krilla::error::KrillaError::Validation(errors) => {
            let why: Vec<String> = errors.iter().take(5).map(|(e, _)| format!("{e:?}")).collect();
            format!("the file wouldn't be {}: {}", settings.archive.label(), why.join("; "))
        }
        e => format!("the PDF couldn't be written: {e:?}"),
    })
}

/// A one-page file of `d` on `paper`, its content streams left as text: what the tests read.
#[cfg(test)]
pub(crate) fn contents(d: &Drawing, paper: P2) -> (String, Vec<u8>) {
    let bytes = document_with(&[Page::new(d, paper)], &Settings::default(), false).unwrap();
    (String::from_utf8_lossy(&bytes).into_owned(), bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;

    #[test]
    fn a_page_with_nothing_see_through_shows_the_picture_under_a_clear_one() {
        let png = tiny_skia::Pixmap::from_vec([220, 20, 20, 255].repeat(16), tiny_skia::IntSize::from_wh(4, 4).unwrap()).unwrap();
        let red = crate::texture::Picture::import("red", &png.encode_png().unwrap()).unwrap();
        let mut d = Drawing::new(crate::render::View { angle: 0.0, scale: 1.0, cx: 10.0, cy: 10.0, width: 20, height: 20 });
        let over = |rgba| Prim::Image { at: (5.0, 5.0), width: 2, height: 1, rgba, ink: false, angle: 0.0, full: None };
        let half = vec![0, 0, 0, 0, 10, 20, 30, 255];
        d.push(over(half.clone()));
        assert!(d.under_image(0, ((5.0, 5.0), 2, 1), &half).is_none(), "nothing under it");
        d.prims.clear();
        let full = Some(crate::render::Full::whole(red));
        d.push(Prim::Image { at: (0.0, 0.0), width: 20, height: 20, rgba: Vec::new(), ink: false, angle: 0.0, full });
        d.push(over(half.clone()));
        assert_eq!(d.under_image(1, ((5.0, 5.0), 2, 1), &half).unwrap(), [220, 20, 20, 255, 10, 20, 30, 255]);
    }

    #[test]
    fn text_carrier_sheet_pdf_matches_flattened_fallback() {
        let mut s = Session::new();
        s.script(
            r#"text_type {"name": "2.5mm", "font": "IBM Plex Sans"}
            sheet {"name": "Lettering", "title_block": "none"}
            text {"view": "A101", "text": "Review note AV 123", "at": [30,40], "angle": 17}
            text {"view": "A101", "text": "TITLE A101", "at": [300,20]}"#,
        )
        .unwrap();
        let id = s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Sheet(_))).unwrap().0;
        let d = crate::sheet::draw(&s.model, id).unwrap();
        assert_eq!(d.prims.iter().filter(|p| matches!(p, Prim::Text { .. })).count(), 2);
        let bytes = pdf(&[(&d, P2(420.0, 297.0))]);
        let mut plain = Drawing::new(d.view);
        for (i, p) in d.paint_prims() {
            plain.prims.push(p.clone());
            plain.parts.push(d.parts[i]);
        }
        assert_eq!(bytes, pdf(&[(&plain, P2(420.0, 297.0))]));
    }

    fn house() -> Drawing {
        let mut s = Session::new();
        s.script(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}"#).unwrap();
        crate::render::plan(&s.model, 100000, 400, 300)
    }

    #[test]
    fn a_file_of_two_pages_has_both_and_a_bookmark_each() {
        let d = house();
        let mut pages = vec![Page::new(&d, P2(80.0, 60.0)), Page::new(&d, P2(80.0, 60.0))];
        pages[0].title = Some("One".into());
        pages[1].title = Some("Two".into());
        let bytes = document(&pages, &Settings::default()).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.7"));
        assert_eq!(text.matches("/Type/Page/").count(), 2);
        assert!(text.contains("/Outlines"));
    }

    /// A link is written in every kind of file, an archive too; one to a page that isn't there is left out.
    #[test]
    fn a_link_goes_to_another_page() {
        let d = house();
        let link = |page| Link { area: [10.0, 20.0, 30.0, 40.0], page, at: P2(5.0, 6.0), says: "Two".into() };
        for archive in Archive::ALL {
            let mut pages = vec![Page::new(&d, P2(80.0, 60.0)), Page::new(&d, P2(80.0, 60.0))];
            pages[0].links = vec![link(1), link(2)];
            let settings = Settings { archive, created: Some(1_700_000_000), ..Settings::default() };
            let bytes = document_with(&pages, &settings, false).unwrap_or_else(|e| panic!("{archive:?}: {e}"));
            let text = String::from_utf8_lossy(&bytes);
            assert_eq!(text.matches("/Subtype/Link").count(), 1, "{archive:?}");
            // 10 mm from the paper's left edge, in points.
            assert!(text.contains("/Rect[28.3"), "{archive:?}");
        }
    }

    /// Read the metadata in the emitted bytes, not the settings that requested it. PDF/A-4 has no Info dictionary.
    fn check_creator_producer(creator: Option<&str>, producer: Option<&str>) {
        let d = house();
        for (archive, version) in Archive::ALL.into_iter().map(|a| (a, Version::default())).chain([(Archive::None, Version::V20)]) {
            let mut input = serde_json::json!({"archive": archive, "version": version, "title": "Plan", "created": 1_700_000_000});
            if let Some(value) = creator {
                input["creator"] = value.into();
            }
            if let Some(value) = producer {
                input["producer"] = value.into();
            }
            let settings: Settings = serde_json::from_value(input).unwrap();
            let bytes = document(&[Page::new(&d, P2(80.0, 60.0))], &settings).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            // Follow the trailer's reference: an output intent also has an unrelated /Info string.
            let info = text.rsplit_once("/Info ").map(|(_, reference)| {
                let id = reference.split_whitespace().next().unwrap();
                let object = format!("\n{id} 0 obj\n");
                let body = text.split_once(&object).unwrap().1;
                body.split_once("\nendobj").unwrap().0
            });
            for (key, tag, expected) in [
                ("Creator", "xmp:CreatorTool", creator.unwrap_or("BIMCraft").to_string()),
                (
                    "Producer",
                    "pdf:Producer",
                    producer.map(str::to_string).unwrap_or_else(|| format!("BIMCraft {}", env!("CARGO_PKG_VERSION"))),
                ),
            ] {
                if archive == Archive::A4 || version == Version::V20 || expected.trim().is_empty() {
                    assert!(!info.unwrap_or_default().contains(&format!("/{key}")), "{archive:?}: no {key} in Info");
                } else {
                    assert!(info.unwrap().contains(&format!("/{key}({expected})")), "{archive:?}: {key} in Info");
                }
                if expected.trim().is_empty() {
                    assert!(!text.contains(&format!("<{tag}>")), "{archive:?}: no {tag} in XMP");
                } else {
                    let escaped = expected.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                    assert!(text.contains(&format!("<{tag}>{escaped}</{tag}>")), "{archive:?}: {tag} in XMP");
                }
            }
            if archive == Archive::A4 {
                assert!(info.is_none(), "PDF/A-4 has XMP only");
            }
        }
    }

    #[test]
    fn creator_and_producer_default_in_info_and_xmp() {
        check_creator_producer(None, None);
        let settings: Settings = serde_json::from_value(serde_json::json!({"creator": null, "producer": null})).unwrap();
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn empty_creator_and_producer_are_omitted_from_info_and_xmp() {
        check_creator_producer(Some(""), None);
        check_creator_producer(None, Some(""));
        check_creator_producer(Some(""), Some(""));
        check_creator_producer(Some(" \t\n"), None);
        check_creator_producer(None, Some(" \t\n"));
    }

    #[test]
    fn custom_creator_and_producer_are_set_in_info_and_xmp() {
        check_creator_producer(Some(" Drawing tool "), None);
        check_creator_producer(None, Some(" Publishing tool "));
        check_creator_producer(Some("Drawing tool"), Some("Publishing tool"));
        check_creator_producer(Some("A & B <C>"), Some("X & Y <Z>"));
    }

    #[test]
    fn an_archive_is_written_as_one_with_its_metadata_and_colour_profile() {
        let d = house();
        for (archive, version, part) in [
            (Archive::A1b, "%PDF-1.4", "<pdfaid:part>1</pdfaid:part>"),
            (Archive::A2b, "%PDF-1.7", "<pdfaid:part>2</pdfaid:part>"),
            (Archive::A3b, "%PDF-1.7", "<pdfaid:part>3</pdfaid:part>"),
            (Archive::A4, "%PDF-2.0", "<pdfaid:part>4</pdfaid:part>"),
        ] {
            let settings = Settings { archive, title: Some("Plan".into()), created: Some(1_700_000_000), ..Settings::default() };
            let bytes = document(&[Page::new(&d, P2(80.0, 60.0))], &settings).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(bytes.starts_with(version.as_bytes()), "{archive:?}");
            assert!(text.contains(part), "{archive:?} says it is one in its XMP");
            assert!(text.contains("/OutputIntents"), "{archive:?} has an output intent");
        }
    }

    #[test]
    fn a_picture_with_clear_parts_keeps_its_mask_but_not_in_pdf_a_1() {
        let mut d = Drawing::new(crate::render::View { angle: 0.0, scale: 1.0, cx: 0.0, cy: 0.0, width: 10, height: 10 });
        d.push(Prim::Image {
            at: (0.0, 0.0),
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 0, 0],
            ink: false,
            angle: 0.0,
            full: None,
        });
        let mask = |archive| {
            let bytes = document(&[Page::new(&d, P2(10.0, 10.0))], &Settings { archive, ..Settings::default() }).unwrap();
            bytes.windows(6).any(|w| w == b"/SMask")
        };
        assert!(mask(Archive::None));
        assert!(!mask(Archive::A1b));
    }

    #[test]
    fn cut_marks_and_a_page_made_a_picture() {
        let d = house();
        let mut page = Page::new(&d, P2(80.0, 60.0));
        page.marks = vec![[P2(10.0, 0.0), P2(10.0, 8.0)]];
        page.picture = Some((2, 2, vec![255; 16]));
        let bytes = document_with(&[page], &Settings::default(), false).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Subtype/Image"));
        assert!(text.contains("0 w"), "the marks are hairlines");
        assert_eq!(text.lines().filter(|l| *l == "S").count(), 1, "the drawing isn't drawn as lines too");
    }
}
