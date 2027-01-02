//! Fast software material swatch for `luxcore_material_preview`: a shaded sphere on a neutral
//! gradient, drawn into memory with `tiny_skia`. No `luxcoreconsole`, no files, no model changes.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::Material;
use crate::texture::Kind;

use super::scene::{self, ResolvedTex};
use super::{fail, opt_bool, opt_int, opt_num, opt_string, parse_hex_color, reject_unknown};

/// The largest PNG a dialog preview may carry, matching `MAX_ROW_PREVIEW` in the plugin crate.
const MAX_PREVIEW_BYTES: usize = 128 << 10;
/// Retry size when a larger swatch's PNG exceeds [`MAX_PREVIEW_BYTES`].
const SMALL_FALLBACK: u32 = 96;
/// A swatch must be quick enough to redraw a dialog on a button click.
const MAX_DRAW_TIME: Duration = Duration::from_millis(200);

type Rgb = [f64; 3];

/// The effective parameters of one swatch, after applying render-only overrides to the material.
#[derive(Clone)]
struct Swatch<'a> {
    name: Option<&'a str>,
    color: [u8; 3],
    clearness: u8,
    preset: &'a str,
    ior: f64,
    roughness: f64,
    use_texture: Option<bool>,
    width: u32,
    height: u32,
    tex: Option<Sample>,
}

#[derive(Clone, Copy)]
enum Sample {
    Image([u8; 3]),
    Pattern(Kind),
}

/// A fast, render-only preview of one material. `name` picks the material in the project; the other
/// parameters override its look for this swatch only, with the same keys and ranges as
/// `luxcore_render.materials`. The model, history, view, camera and selection stay untouched.
pub(crate) fn preview(s: &mut Session, p: &Value) -> Result<Value, String> {
    const KEYS: &[&str] =
        &["name", "color", "transparency", "glass_preset", "glass_ior", "glass_roughness", "use_texture", "width", "height"];
    reject_unknown(p, KEYS)?;
    let name = opt_string(p, "name", 200)?.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let color = match opt_string(p, "color", 32)? {
        Some(text) => Some(parse_hex_color(&text).ok_or_else(|| fail("bad_param", format!("`color` must be #rrggbb, got `{text}`")))?),
        None => None,
    };
    let transparency = match opt_int(p, "transparency")? {
        Some(v) if (0..=100).contains(&v) => Some(v as u8),
        Some(v) => return Err(fail("bad_param", format!("`transparency` must be 0 to 100, got `{v}`"))),
        None => None,
    };
    let glass_preset = match opt_string(p, "glass_preset", 64)? {
        Some(preset) if matches!(preset.as_str(), "auto" | "matte" | "clear" | "frosted") => Some(preset),
        Some(preset) => {
            return Err(fail("bad_param", format!("`glass_preset` must be auto, matte, clear or frosted, got `{preset}`")));
        }
        None => None,
    };
    let glass_ior = match opt_num(p, "glass_ior")? {
        Some(v) if (1.0..=3.0).contains(&v) => Some(v),
        Some(_) => return Err(fail("bad_param", "`glass_ior` must be from 1 to 3")),
        None => None,
    };
    let glass_roughness = match opt_num(p, "glass_roughness")? {
        Some(v) if (0.0..=1.0).contains(&v) => Some(v),
        Some(_) => return Err(fail("bad_param", "`glass_roughness` must be from 0 to 1")),
        None => None,
    };
    let use_texture = opt_bool(p, "use_texture")?;
    let width = opt_int(p, "width")?.unwrap_or(128);
    let height = opt_int(p, "height")?.unwrap_or(128);
    if !(32..=256).contains(&width) || !(32..=256).contains(&height) {
        return Err(fail("bad_param", "`width` and `height` must be from 32 to 256"));
    }

    let fallback = Material::default();
    let base = name.as_deref().and_then(|n| s.model.materials.get(n)).unwrap_or(&fallback);
    if let Some(n) = &name
        && !s.model.materials.contains_key(n)
    {
        return Err(fail("unknown_material", format!("there's no material `{n}` in the project")));
    }
    let mut warnings = Vec::new();
    let tex = if use_texture == Some(false) {
        None
    } else {
        let label = name.as_deref().unwrap_or("preview");
        scene::resolve_texture(label, base, &s.model.images, &mut warnings).and_then(|resolved| texture_sample(&resolved, &mut warnings))
    };
    let swatch = Swatch {
        name: name.as_deref(),
        color: color.unwrap_or(base.color),
        clearness: transparency.unwrap_or_else(|| base.transparency.min(100)),
        preset: glass_preset.as_deref().unwrap_or("auto"),
        ior: glass_ior.unwrap_or(1.5),
        roughness: glass_roughness.unwrap_or(0.15),
        use_texture,
        width: width as u32,
        height: height as u32,
        tex,
    };
    let key = cache_key(&swatch);
    if let Some(hit) = s.luxcore.cached_preview(key) {
        return Ok(hit);
    }

    let png = draw(&swatch, (swatch.width, swatch.height))?;
    let answer = json!({
        "image": format!("data:image/png;base64,{}", crate::commands::base64(&png)),
        "width": swatch.width,
        "height": swatch.height,
        "warnings": warnings,
    });
    s.luxcore.remember_preview(key, answer.clone());
    Ok(answer)
}

fn texture_sample(tex: &ResolvedTex, warnings: &mut Vec<String>) -> Option<Sample> {
    match &tex.image {
        Some((bytes, _)) => match tiny_skia::Pixmap::decode_png(bytes) {
            Ok(pixmap) => {
                // Average colour of the picture, sampled on a coarse grid so even a 1024 px texture is instant.
                let step_x = (pixmap.width() / 16).max(1);
                let step_y = (pixmap.height() / 16).max(1);
                let mut sum = [0u64; 3];
                let mut count = 0u64;
                for y in (0..pixmap.height()).step_by(step_y as usize) {
                    for x in (0..pixmap.width()).step_by(step_x as usize) {
                        if let Some(pixel) = pixmap.pixel(x, y) {
                            sum[0] += u64::from(pixel.red());
                            sum[1] += u64::from(pixel.green());
                            sum[2] += u64::from(pixel.blue());
                            count += 1;
                        }
                    }
                }
                let (Some(r), Some(g), Some(b)) = (sum[0].checked_div(count), sum[1].checked_div(count), sum[2].checked_div(count)) else {
                    warnings.push("texture picture decoded to no pixels: using the base colour".into());
                    return None;
                };
                Some(Sample::Image([r as u8, g as u8, b as u8]))
            }
            Err(why) => {
                warnings.push(format!("texture picture couldn't be decoded ({why}): using the base colour"));
                None
            }
        },
        None => match tex.kind {
            Kind::Brick | Kind::Block | Kind::Boards | Kind::Roof | Kind::Tile => Some(Sample::Pattern(tex.kind)),
            _ => None,
        },
    }
}

fn cache_key(s: &Swatch<'_>) -> u64 {
    let tex_kind = s.tex.map_or(0u8, |t| match t {
        Sample::Image(_) => 1,
        Sample::Pattern(k) => 2 + k as u8,
    });
    let tex_color = s.tex.and_then(|t| match t {
        Sample::Image(c) => Some(c),
        Sample::Pattern(_) => None,
    });
    let mut hasher = DefaultHasher::new();
    (s.name, s.color, s.clearness, s.preset, s.ior.to_bits(), s.roughness.to_bits(), s.use_texture, tex_kind, tex_color, s.width, s.height)
        .hash(&mut hasher);
    hasher.finish()
}

fn dot(a: Rgb, b: Rgb) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn norm(v: Rgb) -> Rgb {
    let len = dot(v, v).sqrt();
    if len > 0.0 { [v[0] / len, v[1] / len, v[2] / len] } else { [0.0, 0.0, 1.0] }
}

fn gamma(c: f64) -> u8 {
    (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u8
}

fn pattern_color(kind: Kind, base: [u8; 3], x: u32, y: u32, width: u32) -> [u8; 3] {
    let size = (width / 4).max(8);
    let u = x % size;
    let v = y % size;
    match kind {
        Kind::Tile => {
            if (u < size / 2) == (v < size / 2) {
                base
            } else {
                scene::darken(base, 0.18)
            }
        }
        Kind::Brick | Kind::Block | Kind::Roof => {
            let row = y / (size / 2).max(1);
            let mortar = v < 2 || (u + if row.is_multiple_of(2) { 0 } else { size / 2 }) % size < 2;
            if mortar { scene::lighten(base, 0.35) } else { base }
        }
        Kind::Boards => {
            if v < 2 {
                scene::darken(base, 0.28)
            } else {
                base
            }
        }
        _ => base,
    }
}

fn draw(s: &Swatch<'_>, (width, height): (u32, u32)) -> Result<Vec<u8>, String> {
    let started = Instant::now();
    let w = width as usize;
    let h = height as usize;
    let mut rgba = vec![0u8; w * h * 4];
    let cx = w as f64 * 0.5;
    let cy = h as f64 * 0.52;
    let radius = (w.min(h) as f64) * 0.36;
    let shadow_y = h as f64 * 0.86;
    let shadow_x = radius * 0.92;
    let shadow_r = radius * 0.16;

    let light = norm([-0.45, 0.55, 0.70]);
    let half = norm([light[0], light[1], light[2] + 1.0]);
    let f0 = ((s.ior - 1.0) / (s.ior + 1.0)).powi(2);
    let glassness = match s.preset {
        "matte" => 0.0,
        "clear" | "frosted" => 0.95,
        _ => f64::from(s.clearness.min(100)) / 100.0,
    };
    let shine = if s.preset == "frosted" || (glassness > 0.0 && s.roughness > 0.05) {
        (2.0 / (s.roughness * s.roughness + 0.015)).clamp(4.0, 128.0)
    } else {
        96.0
    };

    for y in 0..h {
        if y % 32 == 0 && started.elapsed() > MAX_DRAW_TIME {
            return Err(fail("preview_timeout", "the material preview took too long to draw"));
        }
        let fy = y as f64;
        let bg_t = fy / (h.saturating_sub(1)).max(1) as f64;
        let bg = [0.82 - 0.24 * bg_t, 0.84 - 0.23 * bg_t, 0.88 - 0.21 * bg_t];
        for x in 0..w {
            let fx = x as f64;
            let mut pixel = bg;
            // A soft contact shadow below the sphere.
            let sx = (fx - cx) / shadow_x;
            let sy = (fy - shadow_y) / shadow_r;
            let sd = sx * sx + sy * sy;
            if sd < 1.0 {
                let shade = 0.14 * (1.0 - sd).powi(2);
                pixel = pixel.map(|c| c * (1.0 - shade));
            }
            let dx = (fx - cx) / radius;
            let dy = (fy - cy) / radius;
            let d2 = dx * dx + dy * dy;
            if d2 < 1.0 {
                let nz = (1.0 - d2).sqrt();
                let normal = norm([dx, -dy, nz]);
                let diffuse = 0.18 + 0.82 * dot(normal, light).max(0.0);
                let fresnel = f0 + (1.0 - f0) * (1.0 - nz).powi(5);
                let specular = fresnel * dot(normal, half).max(0.0).powf(shine) * (0.8 + 0.6 * glassness);
                let surface = match s.tex {
                    Some(Sample::Image(c)) => c,
                    Some(Sample::Pattern(kind)) => pattern_color(kind, s.color, x as u32, y as u32, width),
                    None => s.color,
                };
                let albedo = scene::linear_rgb(surface);
                let mut shaded = [0.0; 3];
                for c in 0..3 {
                    let reflected = albedo[c] * diffuse * (1.0 - glassness * (1.0 - fresnel));
                    let through = bg[c] * glassness * (1.0 - fresnel);
                    shaded[c] = (reflected + through + specular).clamp(0.0, 1.0);
                }
                pixel = shaded;
            }
            let at = (y * w + x) * 4;
            rgba[at] = gamma(pixel[0]);
            rgba[at + 1] = gamma(pixel[1]);
            rgba[at + 2] = gamma(pixel[2]);
            rgba[at + 3] = 255;
        }
    }
    let size = tiny_skia::IntSize::from_wh(width, height).ok_or_else(|| fail("preview_too_large", "the preview size is invalid"))?;
    let pixmap =
        tiny_skia::Pixmap::from_vec(rgba, size).ok_or_else(|| fail("preview_too_large", "the preview pixels don't fit the image"))?;
    let png = pixmap.encode_png().map_err(|why| fail("preview_failed", format!("couldn't encode the preview: {why}")))?;
    if png.len() > MAX_PREVIEW_BYTES {
        if width > SMALL_FALLBACK || height > SMALL_FALLBACK {
            return draw(s, (width.min(SMALL_FALLBACK), height.min(SMALL_FALLBACK)));
        }
        return Err(fail("preview_too_large", "the material preview exceeded 128 KiB"));
    }
    Ok(png)
}
