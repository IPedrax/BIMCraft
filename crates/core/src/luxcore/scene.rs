//! Building the LuxCore scene from the 3D view: clipped geometry, materials and textures, camera,
//! sun/sky or HDRI light, interior fill lights and the `.scn`/`.cfg`/`.ply` files in a job folder.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::geom;
use crate::graphics::Look;
use crate::model::{Element, Material, Model, Room, View3D, ViewCamera};
use crate::texture::{Kind, Picture};
use crate::view3d::{self, Camera, ObliqueView, Scene};

type P3 = [f64; 3];
type P2 = [f64; 2];

pub(crate) struct BuildOptions<'a> {
    pub width: u32,
    pub height: u32,
    pub engine: &'a str,
    pub samples: u32,
    pub denoise: bool,
    pub exposure: f64,
    pub lighting: &'a str,
    pub hdri: Option<&'a Path>,
    pub hdri_rotation: f64,
    pub sun_date: &'a str,
    pub sun_time: &'a str,
    pub interior_fill: bool,
    pub interior_intensity: f64,
    pub render_mode: &'a str,
    pub materials: &'a std::collections::BTreeMap<String, MatOverride>,
    pub background: &'a str,
    pub background_color: [u8; 3],
    pub glass_preset: &'a str,
    pub glass_ior: f64,
    pub glass_roughness: f64,
    pub threads: u32,
    pub sun_latitude: f64,
    pub sun_longitude: f64,
}

/// Per-material overrides for one LuxCore render: the model and its Undo history stay untouched.
#[derive(Clone, Debug, Default)]
pub(crate) struct MatOverride {
    pub color: Option<[u8; 3]>,
    pub transparency: Option<u8>,
    pub glass_preset: Option<String>,
    pub glass_ior: Option<f64>,
    pub glass_roughness: Option<f64>,
    pub use_texture: Option<bool>,
}

#[derive(Clone)]
struct GlassStyle {
    preset: String,
    ior: f64,
    roughness: f64,
}

fn glass_style(base: &GlassStyle, override_of: Option<&MatOverride>) -> GlassStyle {
    let mut style = base.clone();
    if let Some(override_of) = override_of {
        if let Some(preset) = &override_of.glass_preset {
            style.preset = preset.clone();
        }
        if let Some(ior) = override_of.glass_ior {
            style.ior = ior;
        }
        if let Some(roughness) = override_of.glass_roughness {
            style.roughness = roughness;
        }
    }
    style
}

/// Render speed presets: path depth, variance clamping, adaptive sampling strength and film filter.
#[derive(Clone, Copy, Default)]
struct ModeOptions {
    depth: Option<[i32; 4]>,
    clamp: Option<f64>,
    adaptive: Option<f64>,
    filter: Option<(&'static str, f64)>,
}

fn mode_options(mode: &str) -> ModeOptions {
    match mode {
        "fast" => ModeOptions { depth: Some([6, 2, 3, 4]), clamp: Some(10.0), adaptive: Some(0.9), filter: Some(("BOX", 0.5)) },
        "balanced" => ModeOptions { depth: Some([6, 3, 4, 6]), adaptive: Some(0.5), ..ModeOptions::default() },
        _ => ModeOptions::default(),
    }
}

pub(crate) struct Built {}

type BuildErr = (String, String);

fn err(code: &str, message: impl std::fmt::Display) -> BuildErr {
    (code.to_string(), message.to_string())
}

fn write_err(e: impl std::fmt::Display) -> BuildErr {
    err("write_failed", e)
}

fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn vadd(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul(a: P3, k: f64) -> P3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 && l.is_finite() { mul(a, 1.0 / l) } else { [0.0; 3] }
}

fn finite3(p: P3) -> bool {
    p.iter().all(|x| x.is_finite())
}

fn fmt(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return "0".into();
    }
    let s = format!("{x:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn fmt3(p: P3) -> String {
    format!("{} {} {}", fmt(p[0]), fmt(p[1]), fmt(p[2]))
}

fn linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub(super) fn linear_rgb(c: [u8; 3]) -> P3 {
    [linear(c[0]), linear(c[1]), linear(c[2])]
}

fn rgb_text(c: [u8; 3]) -> String {
    fmt3(linear_rgb(c))
}

pub(super) fn lighten(c: [u8; 3], k: f64) -> [u8; 3] {
    c.map(|v| (f64::from(v) + (255.0 - f64::from(v)) * k).round().clamp(0.0, 255.0) as u8)
}

pub(super) fn darken(c: [u8; 3], k: f64) -> [u8; 3] {
    c.map(|v| (f64::from(v) * (1.0 - k)).round().clamp(0.0, 255.0) as u8)
}

fn push_warning(warnings: &mut Vec<String>, text: String) {
    if !warnings.contains(&text) {
        warnings.push(text);
    }
}

/// One more than where the material is in the library, as `Facet::material` stores it.
pub(crate) fn material_ordinal(m: &Model, ordinal: u32) -> Option<(&str, &Material)> {
    let index = usize::try_from(ordinal.checked_sub(1)?).ok()?;
    m.materials.iter().nth(index).map(|(name, mat)| (name.as_str(), mat))
}

/// Clip one triangle to `section` (min, max mm), interpolating normals. Winding is preserved; a
/// triangle outside gives no fragments.
pub(crate) fn clip_triangle(corners: [P3; 3], normals: [P3; 3], section: Option<(P3, P3)>) -> Vec<([P3; 3], [P3; 3])> {
    let Some((lo, hi)) = section else { return vec![(corners, normals)] };
    let mut poly: Vec<(P3, P3)> = corners.into_iter().zip(normals).collect();
    for axis in 0..3 {
        poly = clip_plane(poly, axis, lo[axis], true);
        if poly.len() < 3 {
            return Vec::new();
        }
        poly = clip_plane(poly, axis, hi[axis], false);
        if poly.len() < 3 {
            return Vec::new();
        }
    }
    let mut out = Vec::with_capacity(poly.len().saturating_sub(2));
    for i in 1..poly.len().saturating_sub(1) {
        let (a, b, c) = (poly[0], poly[i], poly[i + 1]);
        let face = unit(cross(sub(b.0, a.0), sub(c.0, a.0)));
        let mut ns = [a.1, b.1, c.1];
        for n in &mut ns {
            let u = unit(*n);
            *n = if u.iter().all(|v| v.is_finite()) && dot(u, u) > 0.5 { u } else { face };
        }
        out.push(([a.0, b.0, c.0], ns));
    }
    out
}

fn clip_plane(poly: Vec<(P3, P3)>, axis: usize, bound: f64, keep_above: bool) -> Vec<(P3, P3)> {
    if poly.is_empty() {
        return poly;
    }
    let inside = |p: P3| if keep_above { p[axis] >= bound - 1e-9 } else { p[axis] <= bound + 1e-9 };
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let (ia, ib) = (inside(a.0), inside(b.0));
        if ia {
            out.push(a);
        }
        if ia != ib {
            let denom = b.0[axis] - a.0[axis];
            let t = if denom.abs() > 1e-18 { ((bound - a.0[axis]) / denom).clamp(0.0, 1.0) } else { 0.0 };
            let p = vadd(a.0, mul(sub(b.0, a.0), t));
            let n = vadd(a.1, mul(sub(b.1, a.1), t));
            out.push((p, n));
        }
    }
    out
}

fn valid_triangle(corners: &[P3; 3]) -> bool {
    if !corners.iter().all(|p| finite3(*p)) {
        return false;
    }
    let n = cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]));
    let d = dot(n, n);
    d.is_finite() && d > 1e-18
}

/// A material/texture key: one PLY object and one material in the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct MatKey {
    material: u32,
    color: [u8; 3],
    clearness: u8,
    textured: bool,
}

#[derive(Clone)]
pub(super) struct ResolvedTex {
    pub(super) kind: Kind,
    pub(super) size: [f64; 2],
    pub(super) angle: f64,
    pub(super) offset: [f64; 2],
    pub(super) image: Option<(Vec<u8>, &'static str)>,
}

pub(super) fn resolve_texture(
    material_name: &str,
    material: &Material,
    images: &BTreeMap<String, Picture>,
    warnings: &mut Vec<String>,
) -> Option<ResolvedTex> {
    let texture = material
        .texture
        .as_ref()
        .or_else(|| material.surface_image.as_ref().filter(|t| t.kind == Kind::Image && images.contains_key(&t.image)))?;
    match texture.kind {
        Kind::Image => match images.get(&texture.image) {
            Some(picture) => Some(ResolvedTex {
                kind: Kind::Image,
                size: texture.size,
                angle: texture.angle,
                offset: texture.offset,
                image: Some((picture.file().to_vec(), picture.extension())),
            }),
            None => {
                push_warning(
                    warnings,
                    format!("texture picture '{}' of material '{material_name}' is missing: using base colour", texture.image),
                );
                None
            }
        },
        Kind::Brick | Kind::Block | Kind::Boards | Kind::Roof | Kind::Tile => {
            Some(ResolvedTex { kind: texture.kind, size: texture.size, angle: texture.angle, offset: texture.offset, image: None })
        }
        kind => {
            push_warning(
                warnings,
                format!("procedural texture '{}' of material '{material_name}' has no LuxCore equivalent: using base colour", kind.name()),
            );
            None
        }
    }
}

fn mat_key(
    m: &Model,
    surface_images: &BTreeMap<([u8; 3], u8), u32>,
    facet: &view3d::Facet,
    textures: &mut BTreeMap<u32, Option<ResolvedTex>>,
    warnings: &mut Vec<String>,
    overrides: &BTreeMap<String, MatOverride>,
) -> MatKey {
    let mut color = [facet.color.0, facet.color.1, facet.color.2];
    let mut clearness = facet.clearness.min(100);
    let mut ord = facet.material;
    if ord == 0 {
        // A material with only a surface picture has no texture ordinal in its skin; find it by the
        // colour and transparency the facet kept.
        ord = surface_images.get(&(color, clearness)).copied().unwrap_or(0);
    }
    let mut textured = false;
    if ord > 0 {
        let textures = textures
            .entry(ord)
            .or_insert_with(|| material_ordinal(m, ord).and_then(|(name, mat)| resolve_texture(name, mat, &m.images, warnings)));
        if let Some(tex) = textures
            && let Some((_, mat)) = material_ordinal(m, ord)
            && color == mat.color
        {
            // A view can paint a surface a colour of its own; then the material's texture is not drawn there,
            // matching the 3D view's shading.
            let _ = tex;
            textured = true;
        }
    }
    if ord > 0
        && let Some((name, _)) = material_ordinal(m, ord)
        && let Some(override_of) = overrides.get(name)
    {
        if let Some(c) = override_of.color {
            color = c;
        }
        if let Some(t) = override_of.transparency {
            clearness = t;
        }
        if override_of.use_texture == Some(false) {
            textured = false;
        }
    }
    MatKey { material: ord, color, clearness, textured }
}

/// Camera exactly where `render` puts it for this view and picture size.
fn camera_for(m: &Model, view: Option<crate::model::Id>, scene: &Scene, look: &Look, width: u32, height: u32) -> Result<Camera, BuildErr> {
    let held: Option<View3D> = view.and_then(|id| match m.elements.get(id) {
        Some(Element::View3D(v)) => Some(v.clone()),
        _ => None,
    });
    let lens = held.as_ref().and_then(View3D::lens);
    let fitted = match held.as_ref() {
        Some(v) if v.lens().is_none() && v.parallel_frame.is_none() && (v.oblique.is_some() || v.active_camera().is_some()) => {
            let base = if let Some(oblique) = ObliqueView::from_view(v) {
                Camera {
                    azimuth: v.azimuth,
                    elevation: v.elevation.clamp(-view3d::STEEPEST, view3d::STEEPEST),
                    scale: 1.0,
                    target: [0.0; 3],
                    width,
                    height,
                    lens: None,
                    oblique: Some(oblique),
                }
            } else {
                let c = v.active_camera().unwrap_or(ViewCamera { eye: [0.0, -1000.0, 0.0], target: [0.0; 3] });
                Camera::parallel_at(c.eye, c.target, 1.0, width, height)
            };
            scene.fit_from(base, look)
        }
        Some(v) if v.lens().is_none() && (v.active_camera().is_some() || v.parallel_frame.is_some()) => {
            view3d::placed_camera(v, width, height).unwrap_or_else(|| {
                scene.fit_from(
                    Camera {
                        azimuth: v.azimuth,
                        elevation: v.elevation.clamp(-view3d::STEEPEST, view3d::STEEPEST),
                        scale: 1.0,
                        target: [0.0; 3],
                        width,
                        height,
                        lens: None,
                        oblique: ObliqueView::from_view(v),
                    },
                    look,
                )
            })
        }
        _ => held.as_ref().and_then(|v| view3d::placed_camera(v, width, height)).unwrap_or_else(|| {
            let (azimuth, elevation) = held.as_ref().map_or((view3d::AZIMUTH, view3d::ELEVATION), |v| (v.azimuth, v.elevation));
            scene.fit_from(Camera { lens, ..scene.fit_in(azimuth, elevation, width, height, look) }, look)
        }),
    };
    let finite = fitted.azimuth.is_finite()
        && fitted.elevation.is_finite()
        && fitted.scale.is_finite()
        && fitted.scale > 0.0
        && finite3(fitted.target)
        && fitted.lens.is_none_or(|l| l.is_finite() && l > 0.0)
        && fitted.eye_distance().is_none_or(|d| d.is_finite() && d > 0.0);
    if !finite {
        return Err(err("no_camera", "the 3D view has no usable camera"));
    }
    Ok(fitted)
}

fn uv_for(tex: &ResolvedTex, normal: P3, p: P3) -> P2 {
    let n = unit(normal);
    let [across, up] = if n[2].abs() > 0.5 {
        // Plan-projected paving, as view3d textures floors and roofs.
        [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    } else {
        let level = cross([0.0, 0.0, 1.0], n);
        let across = if dot(level, level) < 1e-8 { [1.0, 0.0, 0.0] } else { unit(level) };
        [across, unit(cross(n, across))]
    };
    let x = dot(p, across) - tex.offset[0];
    let y = dot(p, up) - tex.offset[1];
    let (sin, cos) = tex.angle.to_radians().sin_cos();
    let xr = x * cos + y * sin;
    let yr = y * cos - x * sin;
    let sx = if tex.size[0].is_finite() && tex.size[0] > 0.0 { tex.size[0] } else { 1000.0 };
    let sy = if tex.size[1].is_finite() && tex.size[1] > 0.0 { tex.size[1] } else { 1000.0 };
    [xr / sx, -yr / sy]
}

struct PlyOut {
    file: BufWriter<File>,
    triangles: usize,
    written: usize,
    has_uv: bool,
}

impl PlyOut {
    fn create(path: &Path, triangles: usize, has_uv: bool) -> Result<PlyOut, BuildErr> {
        let file = File::create(path).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
        let mut file = BufWriter::new(file);
        let header = format!(
            "ply\nformat binary_little_endian 1.0\ncomment BIMCraft LuxCore scene\n\
             element vertex {}\nproperty float x\nproperty float y\nproperty float z\n\
             property float nx\nproperty float ny\nproperty float nz\n{}\
             element face {triangles}\nproperty list uchar int vertex_indices\nend_header\n",
            triangles.saturating_mul(3),
            if has_uv { "property float s\nproperty float t\n" } else { "" }
        );
        file.write_all(header.as_bytes()).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
        Ok(PlyOut { file, triangles, written: 0, has_uv })
    }

    fn vertex(&mut self, path: &Path, p: P3, n: P3, uv: Option<P2>) -> Result<(), BuildErr> {
        let to = |v: f64| (v as f32).to_le_bytes();
        for v in [p[0] * 0.001, p[1] * 0.001, p[2] * 0.001] {
            self.file.write_all(&to(v)).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
        }
        for v in n {
            self.file.write_all(&to(v)).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
        }
        if self.has_uv
            && let Some(uv) = uv
        {
            for v in uv {
                self.file.write_all(&to(v)).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
            }
        }
        Ok(())
    }

    fn triangle(&mut self, path: &Path, corners: [P3; 3], normals: [P3; 3], uvs: Option<[P2; 3]>) -> Result<(), BuildErr> {
        for i in 0..3 {
            self.vertex(path, corners[i], normals[i], uvs.map(|u| u[i]))?;
        }
        self.written += 1;
        Ok(())
    }

    fn finish(&mut self, path: &Path) -> Result<(), BuildErr> {
        for i in 0..self.triangles {
            self.file.write_all(&[3u8]).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
            let base = u32::try_from(i.saturating_mul(3)).unwrap_or(u32::MAX);
            for k in [base, base.saturating_add(1), base.saturating_add(2)] {
                self.file.write_all(&k.to_le_bytes()).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
            }
        }
        self.file.flush().map_err(|e| write_err(format!("{}: {e}", path.display())))
    }
}

fn ply_quad_lights(dir: &Path, name: &str, x0: f64, x1: f64, y0: f64, y1: f64, z: f64) -> Result<(), BuildErr> {
    let path = dir.join(name);
    let file = File::create(&path).map_err(|e| write_err(format!("{}: {e}", path.display())))?;
    let mut f = BufWriter::new(file);
    writeln!(f, "ply").map_err(write_err)?;
    writeln!(f, "format binary_little_endian 1.0").map_err(write_err)?;
    writeln!(f, "comment BIMCraft interior fill light").map_err(write_err)?;
    writeln!(f, "element vertex 4").map_err(write_err)?;
    for p in ["x", "y", "z"] {
        writeln!(f, "property float {p}").map_err(write_err)?;
    }
    writeln!(f, "element face 2").map_err(write_err)?;
    writeln!(f, "property list uchar int vertex_indices").map_err(write_err)?;
    writeln!(f, "end_header").map_err(write_err)?;
    let vertices = [
        [x0 * 0.001, y0 * 0.001, z * 0.001],
        [x0 * 0.001, y1 * 0.001, z * 0.001],
        [x1 * 0.001, y1 * 0.001, z * 0.001],
        [x1 * 0.001, y0 * 0.001, z * 0.001],
    ];
    for p in vertices {
        for v in p {
            f.write_all(&(v as f32).to_le_bytes()).map_err(write_err)?;
        }
    }
    for [a, b, c] in [[0u32, 1, 2], [2, 3, 0]] {
        f.write_all(&[3u8]).map_err(write_err)?;
        for k in [a, b, c] {
            f.write_all(&k.to_le_bytes()).map_err(write_err)?;
        }
    }
    f.flush().map_err(write_err)
}

fn room_light(dir: &Path, index: usize, room: &Room, m: &Model, intensity: f64) -> Result<Option<(String, String, String, f64)>, BuildErr> {
    let (ring, bounded) = m.room_outline(room);
    if !bounded || ring.len() < 3 {
        return Ok(None);
    }
    let area_mm2 = geom::area(&ring).abs();
    if !area_mm2.is_finite() || area_mm2 <= 1e-6 {
        return Ok(None);
    }
    let (bottom, top) = m.room_span(room);
    if !bottom.is_finite() || !top.is_finite() || top <= bottom + 1.0 {
        return Ok(None);
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &ring {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    let (dx, dy) = (x1 - x0, y1 - y0);
    if !(dx > 1e-6 && dy > 1e-6) {
        return Ok(None);
    }
    let scale = (area_mm2 / (dx * dy)).clamp(0.01, 1.0).sqrt();
    let (w, h) = (dx * scale, dy * scale);
    let (cx, cy) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    let z = top - (top - bottom).min(100.0);
    let name = format!("fill_{index}.ply");
    ply_quad_lights(dir, &name, cx - w * 0.5, cx + w * 0.5, cy - h * 0.5, cy + h * 0.5, z)?;
    let area_m2 = area_mm2 / 1_000_000.0;
    let watts = area_m2 * intensity;
    let material = format!("fill_mat_{index}");
    let shape = format!("fill_shape_{index}");
    let object = format!("fill_obj_{index}");
    let _ = room;
    Ok(Some((material, shape, object, watts)))
}

fn project_sun(m: &Model, opt: &BuildOptions) -> Result<P3, BuildErr> {
    let position = m.frames().convert([0.0; 3], crate::coordinates::Frame::Internal, crate::coordinates::Frame::Wgs84);
    let (latitude, longitude) = match position {
        Ok([lon, lat, _]) if lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) => {
            (lat, lon)
        }
        _ => (opt.sun_latitude, opt.sun_longitude),
    };
    let (azimuth, altitude) = crate::sun::azimuth_altitude(opt.sun_date, opt.sun_time, latitude, longitude).ok_or_else(|| {
        err("bad_param", format!("`sun_date`/`sun_time` can't give the sun's position: {} {}", opt.sun_date, opt.sun_time))
    })?;
    let (az, alt) = (azimuth.to_radians(), altitude.to_radians());
    let dir = [az.sin() * alt.cos(), az.cos() * alt.cos(), alt.sin()];
    Ok(unit(dir))
}

fn hdri_transformation(rotation_degrees: f64) -> String {
    let (s, c) = rotation_degrees.to_radians().sin_cos();
    format!("{} {} 0 0  {} {} 0 0  0 0 1 0  0 0 0 1", fmt(c), fmt(-s), fmt(s), fmt(c))
}

/// Build all scene files in `dir`.
pub(crate) fn build(
    m: &Model,
    view: Option<crate::model::Id>,
    dir: &Path,
    opt: &BuildOptions,
    denoise_available: bool,
    max_triangles: u64,
    warnings: &mut Vec<String>,
) -> Result<Built, BuildErr> {
    let scene = Scene::new_for_view(m, view);
    let look = Look::of_3d_view(m, view);
    let section = look.section_box();
    if m.elements.iter().any(|(id, e)| matches!(e, Element::PointCloud(pc) if pc.visible) && look.shows(*id)) {
        push_warning(warnings, "point clouds are not rendered".into());
    }

    let mut textures: BTreeMap<u32, Option<ResolvedTex>> = BTreeMap::new();
    let mut surface_images: BTreeMap<([u8; 3], u8), u32> = BTreeMap::new();
    for (i, (_, material)) in m.materials.iter().enumerate() {
        if material.texture.is_none()
            && material.surface_image.as_ref().is_some_and(|t| t.kind == Kind::Image && m.images.contains_key(&t.image))
        {
            surface_images.entry((material.color, material.transparency.min(100))).or_insert((i + 1) as u32);
        }
    }
    let mut counts: BTreeMap<MatKey, usize> = BTreeMap::new();
    let mut total = 0usize;
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for facet in scene.facets(&look) {
        let key = mat_key(m, &surface_images, &facet, &mut textures, warnings, opt.materials);
        for (corners, _) in clip_triangle(facet.corners, facet.normals, section) {
            if !valid_triangle(&corners) {
                continue;
            }
            for p in corners {
                for (a, v) in lo.iter_mut().zip(p) {
                    *a = a.min(v);
                }
                for (a, v) in hi.iter_mut().zip(p) {
                    *a = a.max(v);
                }
            }
            *counts.entry(key).or_default() += 1;
            total += 1;
        }
    }
    if total == 0 {
        return Err(err("scene_empty", "the 3D view shows no renderable triangles; show some geometry in the 3D view first"));
    }
    if total as u64 > max_triangles {
        return Err(err(
            "scene_too_large",
            format!(
                "the 3D view shows {total} triangles, more than the configured limit of {max_triangles}; hide some of the model in the 3D view or raise the limit in Settings"
            ),
        ));
    }
    let camera = camera_for(m, view, &scene, &look, opt.width, opt.height)?;
    let glass = GlassStyle { preset: opt.glass_preset.to_string(), ior: opt.glass_ior, roughness: opt.glass_roughness };
    let range = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let diagonal_m = (range[0] * range[0] + range[1] * range[1] + range[2] * range[2]).sqrt().max(1.0) * 0.001;

    let mut sdl = String::new();
    let mut add = |line: String| {
        sdl.push_str(&line);
        sdl.push('\n');
    };

    // Camera.
    let (back, _right, up) = camera.axes();
    let back = unit(back);
    let target_mm = camera.target;
    let target_m = mul(target_mm, 0.001);
    let up = unit(up);
    let eye_m = if camera.lens.is_some() {
        let eye = camera.eye().ok_or_else(|| err("no_camera", "the perspective camera has no eye"))?;
        if !finite3(eye) {
            return Err(err("no_camera", "the perspective camera has no usable eye"));
        }
        mul(eye, 0.001)
    } else {
        // Any origin along the view direction sees an orthographic projection the same; put it clear of the geometry.
        let reach = (0..8)
            .map(|i| {
                let p = [
                    if i & 1 == 0 { lo[0] } else { hi[0] },
                    if i & 2 == 0 { lo[1] } else { hi[1] },
                    if i & 4 == 0 { lo[2] } else { hi[2] },
                ];
                dot(sub(mul(p, 0.001), target_m), back).abs()
            })
            .fold(0.0f64, f64::max);
        vadd(target_m, mul(back, reach.max(diagonal_m) * 2.0 + 1.0))
    };
    add(format!("scene.camera.type = {}", if camera.lens.is_some() { "perspective" } else { "orthographic" }));
    add(format!("scene.camera.lookat.orig = {}", fmt3(eye_m)));
    add(format!("scene.camera.lookat.target = {}", fmt3(target_m)));
    add(format!("scene.camera.up = {}", fmt3(up)));
    if let Some(lens) = camera.lens {
        let fov = 2.0 * (view3d::FILM / (2.0 * lens)).atan().to_degrees();
        let aspect = f64::from(opt.height) / f64::from(opt.width);
        add(format!("scene.camera.fieldofview = {}", fmt(fov)));
        add(format!("scene.camera.screenwindow = -1 1 {} {}", fmt(-aspect), fmt(aspect)));
    } else {
        let half_x = f64::from(opt.width) / (2.0 * camera.scale * 1000.0);
        let half_y = f64::from(opt.height) / (2.0 * camera.scale * 1000.0);
        if !half_x.is_finite() || !half_y.is_finite() || half_x <= 0.0 || half_y <= 0.0 {
            return Err(err("no_camera", "the parallel camera has no usable scale"));
        }
        add(format!("scene.camera.screenwindow = {} {} {} {}", fmt(-half_x), fmt(half_x), fmt(-half_y), fmt(half_y)));
    }
    add("scene.camera.cliphither = 0.001".to_string());
    add("scene.camera.clipyon = 100000".to_string());
    add("scene.camera.autovolume.enable = 1".to_string());

    // Textures and materials, one object per material key.
    let keys: Vec<MatKey> = counts.keys().copied().collect();
    let index_of: BTreeMap<MatKey, usize> = keys.iter().enumerate().map(|(i, k)| (*k, i)).collect();
    let mut writers: Vec<PlyOut> = Vec::with_capacity(keys.len());
    let mut uv_textures: Vec<Option<ResolvedTex>> = Vec::with_capacity(keys.len());
    for (idx, key) in keys.iter().enumerate() {
        let tex = if key.textured { textures.get(&key.material).and_then(|t| t.as_ref()).cloned() } else { None };
        let has_uv = tex.is_some();
        let mesh_name = format!("mesh_{idx}.ply");
        let mesh_path = dir.join(&mesh_name);
        writers.push(PlyOut::create(&mesh_path, counts[key], has_uv)?);
        uv_textures.push(tex.clone());

        let shape = format!("shape_{idx}");
        let object = format!("object_{idx}");
        let material = format!("mat_{idx}");
        add(format!("scene.shapes.{shape}.type = mesh"));
        add(format!("scene.shapes.{shape}.ply = \"{mesh_name}\""));
        add(format!("scene.objects.{object}.shape = {shape}"));
        add(format!("scene.objects.{object}.material = {material}"));

        let mut kd = rgb_text(key.color);
        if let Some(tex) = &tex {
            let tex_name = format!("tex_{idx}");
            define_texture(&mut add, dir, &tex_name, tex, key.color)?;
            kd = tex_name;
        }
        let override_of = material_ordinal(m, key.material).and_then(|(name, _)| opt.materials.get(name));
        let style = glass_style(&glass, override_of);
        define_material(&mut add, &material, key, &kd, &style);
    }

    // Write geometry.
    let mut written = vec![0usize; keys.len()];
    for facet in scene.facets(&look) {
        let key = mat_key(m, &surface_images, &facet, &mut textures, warnings, opt.materials);
        let idx = *index_of.get(&key).ok_or_else(|| err("internal", "a material appeared between passes"))?;
        let mesh_path = dir.join(format!("mesh_{idx}.ply"));
        for (corners, normals) in clip_triangle(facet.corners, facet.normals, section) {
            if !valid_triangle(&corners) {
                continue;
            }
            let n = unit(cross(sub(corners[1], corners[0]), sub(corners[2], corners[0])));
            let uvs = uv_textures[idx].as_ref().map(|tex| corners.map(|p| uv_for(tex, n, p)));
            writers[idx].triangle(&mesh_path, corners, normals, uvs)?;
            written[idx] += 1;
        }
    }
    for (idx, writer) in writers.iter_mut().enumerate() {
        let mesh_path = dir.join(format!("mesh_{idx}.ply"));
        if writer.written != writer.triangles {
            return Err(err("internal", format!("triangle count changed while writing mesh_{idx}.ply")));
        }
        writer.finish(&mesh_path)?;
    }

    // Interior fill lights, one emissive ceiling quad per closed room.
    if opt.interior_fill {
        let mut fill = 0usize;
        for e in m.elements.values() {
            let Element::Room(room) = e else { continue };
            match room_light(dir, fill, room, m, opt.interior_intensity)? {
                Some((material, shape, object, watts)) => {
                    let mesh = format!("fill_{fill}.ply");
                    add(format!("scene.shapes.{shape}.type = mesh"));
                    add(format!("scene.shapes.{shape}.ply = \"{mesh}\""));
                    add(format!("scene.objects.{object}.shape = {shape}"));
                    add(format!("scene.objects.{object}.material = {material}"));
                    add(format!("scene.materials.{material}.type = matte"));
                    add(format!("scene.materials.{material}.kd = 0 0 0"));
                    add(format!("scene.materials.{material}.emission = 1 1 1"));
                    add(format!("scene.materials.{material}.emission.gain = 1 1 1"));
                    add(format!("scene.materials.{material}.emission.power = {}", fmt(watts)));
                    add(format!("scene.materials.{material}.emission.efficiency = 1"));
                    add(format!("scene.materials.{material}.emission.normalizebycolor = 1"));
                    add(format!("scene.materials.{material}.emission.theta = 90"));
                    fill += 1;
                }
                None => {
                    let name = if room.name.trim().is_empty() { "unnamed" } else { room.name.trim() };
                    push_warning(warnings, format!("room '{name}' has no closed outline and is skipped for interior fill"));
                }
            }
        }
        if fill == 0 {
            push_warning(warnings, "no closed rooms for interior fill".into());
        }
    }

    // Lighting.
    if opt.lighting == "hdri" {
        let source = opt.hdri.ok_or_else(|| err("hdri_missing", "`hdri_path` is required when `lighting` is hdri"))?;
        let ext = source.extension().and_then(|e| e.to_str()).unwrap_or("hdr").to_ascii_lowercase();
        let name = format!("hdri.{ext}");
        std::fs::copy(source, dir.join(&name)).map_err(|e| write_err(format!("{}: {e}", source.display())))?;
        add("scene.lights.hdri.type = infinite".to_string());
        add(format!("scene.lights.hdri.file = \"{name}\""));
        add("scene.lights.hdri.gain = 1 1 1".to_string());
        add("scene.lights.hdri.gamma = 1.0".to_string());
        add(format!("scene.lights.hdri.transformation = {}", hdri_transformation(opt.hdri_rotation)));
    } else {
        let dir_vec = project_sun(m, opt)?;
        let dir_text = fmt3(dir_vec);
        add("scene.lights.sky.type = sky2".to_string());
        add(format!("scene.lights.sky.dir = {dir_text}"));
        add("scene.lights.sky.turbidity = 2.2".to_string());
        add("scene.lights.sky.groundalbedo = 0.5 0.5 0.5".to_string());
        add("scene.lights.sky.ground.enable = 0".to_string());
        add("scene.lights.sky.gain = 0.00002 0.00002 0.00002".to_string());
        add("scene.lights.sun.type = sun".to_string());
        add(format!("scene.lights.sun.dir = {dir_text}"));
        add("scene.lights.sun.turbidity = 2.2".to_string());
        add("scene.lights.sun.relsize = 1".to_string());
        add("scene.lights.sun.gain = 0.00002 0.00002 0.00002".to_string());
    }

    // Background picture for `solid` and `view`; `transparent` uses the RGBA output and `scene` keeps the lighting.
    let view_bg = if opt.background == "view" {
        view.and_then(|id| match m.elements.get(id) {
            Some(Element::View3D(v)) => Some(&v.background),
            _ => None,
        })
        .or_else(|| {
            m.default_3d().and_then(|id| match m.elements.get(id) {
                Some(Element::View3D(v)) => Some(&v.background),
                _ => None,
            })
        })
    } else {
        None
    };
    let mut background = opt.background;
    let mut bg_png: Option<Vec<u8>> = None;
    match background {
        "solid" => {
            let c = opt.background_color;
            bg_png = Some(png_bytes(1, 1, vec![c[0], c[1], c[2], 255])?);
        }
        "view" => {
            if let Some(bg) = view_bg.filter(|b| !b.is_none()) {
                let Some(rgba) = bg.pixels(opt.width, opt.height, &m.images, &camera) else {
                    return Err(err("internal", "the 3D view background is out of range for this image size"));
                };
                bg_png = Some(png_bytes(opt.width, opt.height, rgba)?);
            } else {
                background = "scene";
                push_warning(warnings, "the 3D view has no background; using the lighting background".into());
            }
        }
        _ => {}
    }
    let use_bg_image = bg_png.is_some();
    let transparent = background == "transparent";
    if let Some(png) = &bg_png {
        std::fs::write(dir.join("background.png"), png).map_err(|e| write_err(format!("background.png: {e}")))?;
    }

    std::fs::write(dir.join("scene.scn"), sdl).map_err(|e| write_err(format!("scene.scn: {e}")))?;

    // Render configuration.
    let mut cfg = String::new();
    cfg.push_str(&format!("film.width = {}\nfilm.height = {}\nscene.file = \"scene.scn\"\n", opt.width, opt.height));
    cfg.push_str(&format!("renderengine.type = \"{}\"\n", opt.engine));
    cfg.push_str(&format!("batch.haltspp = {}\nbatch.halttime = 0\n", opt.samples));
    let mode = mode_options(opt.render_mode);
    let (filter_name, filter_width) = mode.filter.unwrap_or(("BLACKMANHARRIS", 1.5));
    cfg.push_str(&format!(
        "film.filter.type = \"{filter_name}\"\nfilm.filter.width = {}\nrenderengine.seed = 1\nscreen.refresh.interval = 250\n",
        fmt(filter_width)
    ));
    if let Some([total, diffuse, glossy, specular]) = mode.depth {
        cfg.push_str(&format!(
            "path.pathdepth.total = {total}\npath.pathdepth.diffuse = {diffuse}\npath.pathdepth.glossy = {glossy}\npath.pathdepth.specular = {specular}\n"
        ));
    }
    let clamp = mode.clamp;
    let adaptive = mode.adaptive;
    if let Some(clamp) = clamp {
        cfg.push_str(&format!("path.clamping.variance.maxvalue = {}\n", fmt(clamp)));
    }
    if let Some(strength) = adaptive {
        cfg.push_str("sampler.type = \"SOBOL\"\n");
        cfg.push_str(&format!("sampler.sobol.adaptive.strength = {}\n", fmt(strength)));
    }
    if opt.threads > 0 {
        cfg.push_str(&format!("native.threads.count = {}\n", opt.threads));
        cfg.push_str(&format!("opencl.native.threads.count = {}\n", opt.threads));
    }
    let scale = 2.0f64.powf(opt.exposure);
    let use_denoise = opt.denoise && denoise_available;
    cfg.push_str("film.imagepipelines.0.0.type = NOP\n");
    cfg.push_str("film.imagepipelines.0.1.type = TONEMAP_LINEAR\n");
    cfg.push_str(&format!("film.imagepipelines.0.1.scale = {}\n", fmt(scale)));
    if use_bg_image {
        cfg.push_str("film.imagepipelines.0.2.type = BACKGROUND_IMG\n");
        cfg.push_str("film.imagepipelines.0.2.file = \"background.png\"\n");
        cfg.push_str("film.imagepipelines.0.2.gamma = 2.2\n");
        cfg.push_str("film.imagepipelines.0.2.storage = byte\n");
        cfg.push_str("film.imagepipelines.0.3.type = GAMMA_CORRECTION\nfilm.imagepipelines.0.3.value = 2.2\n");
    } else {
        cfg.push_str("film.imagepipelines.0.2.type = GAMMA_CORRECTION\nfilm.imagepipelines.0.2.value = 2.2\n");
    }
    let output_index = if use_denoise {
        cfg.push_str("film.imagepipelines.1.0.type = INTEL_OIDN\n");
        cfg.push_str("film.imagepipelines.1.1.type = NOP\n");
        cfg.push_str("film.imagepipelines.1.2.type = TONEMAP_LINEAR\n");
        cfg.push_str(&format!("film.imagepipelines.1.2.scale = {}\n", fmt(scale)));
        if use_bg_image {
            cfg.push_str("film.imagepipelines.1.3.type = BACKGROUND_IMG\n");
            cfg.push_str("film.imagepipelines.1.3.file = \"background.png\"\n");
            cfg.push_str("film.imagepipelines.1.3.gamma = 2.2\n");
            cfg.push_str("film.imagepipelines.1.3.storage = byte\n");
            cfg.push_str("film.imagepipelines.1.4.type = GAMMA_CORRECTION\nfilm.imagepipelines.1.4.value = 2.2\n");
        } else {
            cfg.push_str("film.imagepipelines.1.3.type = GAMMA_CORRECTION\nfilm.imagepipelines.1.3.value = 2.2\n");
        }
        1
    } else {
        0
    };
    if transparent {
        cfg.push_str("film.outputs.0.type = RGBA_IMAGEPIPELINE\n");
    } else {
        cfg.push_str("film.outputs.0.type = RGB_IMAGEPIPELINE\n");
    }
    cfg.push_str(&format!("film.outputs.0.index = {output_index}\n"));
    cfg.push_str("film.outputs.0.filename = \"result.png\"\n");
    if use_bg_image {
        // The BACKGROUND_IMG plugin needs the alpha channel to know where geometry is absent.
        cfg.push_str("film.outputs.1.type = ALPHA\n");
        cfg.push_str("film.outputs.1.filename = \"background-alpha.png\"\n");
    }
    if adaptive.is_some() {
        // Adaptive sampling reads the film's NOISE channel to stop converged pixels early.
        let noise_index = if use_bg_image { 2 } else { 1 };
        cfg.push_str(&format!("film.outputs.{noise_index}.type = NOISE\n"));
        cfg.push_str(&format!("film.outputs.{noise_index}.filename = \"noise.exr\"\n"));
    }
    std::fs::write(dir.join("scene.cfg"), cfg).map_err(|e| write_err(format!("scene.cfg: {e}")))?;
    Ok(Built {})
}

fn png_bytes(width: u32, height: u32, rgba: Vec<u8>) -> Result<Vec<u8>, BuildErr> {
    let size = tiny_skia::IntSize::from_wh(width, height).ok_or_else(|| err("internal", "the background picture has no valid size"))?;
    let pixmap =
        tiny_skia::Pixmap::from_vec(rgba, size).ok_or_else(|| err("internal", "the background picture's pixels don't match its size"))?;
    pixmap.encode_png().map_err(|e| write_err(format!("background.png: {e}")))
}

fn define_texture(add: &mut impl FnMut(String), dir: &Path, name: &str, tex: &ResolvedTex, color: [u8; 3]) -> Result<(), BuildErr> {
    match &tex.image {
        Some((bytes, ext)) => {
            let file = format!("{name}.{ext}");
            std::fs::write(dir.join(&file), bytes).map_err(|e| write_err(format!("{file}: {e}")))?;
            add(format!("scene.textures.{name}.type = imagemap"));
            add(format!("scene.textures.{name}.file = \"{file}\""));
            add(format!("scene.textures.{name}.gamma = 2.2"));
            add(format!("scene.textures.{name}.gain = 1.0"));
            add(format!("scene.textures.{name}.mapping.type = uvmapping2d"));
            add(format!("scene.textures.{name}.mapping.rotation = 0"));
            add(format!("scene.textures.{name}.mapping.uvscale = 1 1"));
            add(format!("scene.textures.{name}.mapping.uvdelta = 0 0"));
        }
        None => {
            let base = color;
            match tex.kind {
                Kind::Tile => {
                    add(format!("scene.textures.{name}.type = checkerboard2d"));
                    add(format!("scene.textures.{name}.texture1 = {}", rgb_text(base)));
                    add(format!("scene.textures.{name}.texture2 = {}", rgb_text(darken(base, 0.35))));
                    add(format!("scene.textures.{name}.mapping.type = uvmapping2d"));
                    add(format!("scene.textures.{name}.mapping.uvscale = 1 1"));
                    add(format!("scene.textures.{name}.mapping.rotation = 0"));
                    add(format!("scene.textures.{name}.mapping.uvdelta = 0 0"));
                }
                kind => {
                    let (bw, bh, md) = match kind {
                        Kind::Brick => (0.25, 0.125, 0.01),
                        Kind::Block => (0.4, 0.2, 0.012),
                        Kind::Boards => (1.0, 0.14, 0.004),
                        Kind::Roof => (0.35, 0.18, 0.008),
                        _ => (0.25, 0.125, 0.01),
                    };
                    add(format!("scene.textures.{name}.type = brick"));
                    add(format!("scene.textures.{name}.bricktex = {}", rgb_text(base)));
                    add(format!("scene.textures.{name}.mortartex = {}", rgb_text(lighten(base, 0.55))));
                    add(format!("scene.textures.{name}.brickmodtex = {}", rgb_text(darken(base, 0.22))));
                    add(format!("scene.textures.{name}.brickmodbias = 0.5"));
                    add(format!("scene.textures.{name}.brickwidth = {}", fmt(bw)));
                    add(format!("scene.textures.{name}.brickheight = {}", fmt(bh)));
                    add(format!("scene.textures.{name}.brickdepth = {}", fmt(bh)));
                    add(format!("scene.textures.{name}.mortarsize = {}", fmt(md)));
                    add(format!("scene.textures.{name}.brickrun = 0.5"));
                    // Brick reads 3D coordinates: UVMapping3D maps the PLY's (u, v) to (u, v, 0).
                    add(format!("scene.textures.{name}.mapping.type = uvmapping3d"));
                    add(format!("scene.textures.{name}.mapping.uvindex = 0"));
                }
            }
        }
    }
    Ok(())
}

fn glass_kind(clearness: u8, style: &GlassStyle) -> (&'static str, Option<f64>) {
    match style.preset.as_str() {
        "clear" => ("glass", None),
        "frosted" => ("roughglass", Some(style.roughness.clamp(0.0, 1.0))),
        "matte" => ("matte", None),
        _ => {
            if !(50..100).contains(&clearness) {
                ("glass", None)
            } else {
                ("roughglass", Some(0.02 + (100 - clearness) as f64 / 100.0 * 0.3))
            }
        }
    }
}

fn add_glass_material(add: &mut impl FnMut(String), name: &str, kd: &str, clearness: u8, style: &GlassStyle) {
    let (kind, roughness) = glass_kind(clearness, style);
    add(format!("scene.materials.{name}.type = {kind}"));
    add(format!("scene.materials.{name}.kr = 1 1 1"));
    add(format!("scene.materials.{name}.kt = {kd}"));
    add(format!("scene.materials.{name}.exteriorior = 1"));
    add(format!("scene.materials.{name}.interiorior = {}", fmt(style.ior)));
    if let Some(r) = roughness {
        add(format!("scene.materials.{name}.uroughness = {}", fmt(r)));
        add(format!("scene.materials.{name}.vroughness = {}", fmt(r)));
    }
}

fn define_material(add: &mut impl FnMut(String), name: &str, key: &MatKey, kd: &str, style: &GlassStyle) {
    if style.preset == "matte" {
        add(format!("scene.materials.{name}.type = matte"));
        add(format!("scene.materials.{name}.kd = {kd}"));
        return;
    }
    match key.clearness {
        0 => {
            add(format!("scene.materials.{name}.type = matte"));
            add(format!("scene.materials.{name}.kd = {kd}"));
        }
        1..=49 => {
            let diff = format!("{name}_diffuse");
            let glass = format!("{name}_glass");
            add(format!("scene.materials.{diff}.type = matte"));
            add(format!("scene.materials.{diff}.kd = {kd}"));
            add_glass_material(add, &glass, kd, key.clearness, style);
            add(format!("scene.materials.{name}.type = mix"));
            add(format!("scene.materials.{name}.material1 = {diff}"));
            add(format!("scene.materials.{name}.material2 = {glass}"));
            add(format!("scene.materials.{name}.amount = {}", fmt(f64::from(key.clearness) / 100.0)));
        }
        clear => {
            add_glass_material(add, name, kd, clear, style);
        }
    }
}
