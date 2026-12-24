//! LuxCoreRender integration: a disposable scene built from the current 3D view, an external
//! `luxcoreconsole` job, its progress and its cancellation.
//!
//! The plugin never names the executable, its arguments or the environment: the host resolves
//! `luxcoreconsole` from Settings, `BIMCRAFT_LUXCORE_CONSOLE` (for headless hosts) or the platform's
//! usual places, and runs it directly without a shell.

mod job;
mod preview;
mod probe;
mod scene;

pub(crate) use preview::preview;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Guid, Id, Model};

pub const DEFAULT_MAX_TRIANGLES: u64 = 10_000_000;
pub const DEFAULT_SUN_LATITUDE: f64 = 55.75;
pub const DEFAULT_SUN_LONGITUDE: f64 = 37.62;
pub const DEFAULT_SUN_DATE: &str = "2026-06-21";
pub const DEFAULT_SUN_TIME: &str = "12:00";
/// Terminal jobs are kept for at least this long, then forgotten on the next query.
const RETENTION: Duration = Duration::from_secs(600);
/// What the settings file calls the host's binary: `render.luxcore.console`, and the description
/// in `luxcore_render_info` is built from the same defaults.
const ENV_CONSOLE: &str = "BIMCRAFT_LUXCORE_CONSOLE";

/// The error of a job, as `luxcore_render_status` reports it.
#[derive(Clone, Debug)]
pub(crate) struct JobError {
    pub code: String,
    pub message: String,
}

/// A job's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl State {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Running => "running",
            State::Done => "done",
            State::Failed => "failed",
            State::Cancelled => "cancelled",
        }
    }

    pub(crate) fn active(self) -> bool {
        matches!(self, State::Queued | State::Running)
    }

    pub(crate) fn terminal(self) -> bool {
        !self.active()
    }
}

/// Where a job writes its image, and how big it is.
#[derive(Clone, Debug)]
pub(crate) struct OutputInfo {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

impl OutputInfo {
    fn to_json(&self) -> Value {
        json!({"path": self.path.to_string_lossy(), "width": self.width, "height": self.height})
    }
}

/// One render job, in the order it was made.
pub(crate) struct JobRecord {
    pub job: String,
    pub seq: u64,
    pub started: Instant,
    pub finished: Option<Instant>,
    pub state: State,
    pub phase: &'static str,
    pub progress: f64,
    pub samples_done: Option<u32>,
    pub samples_total: Option<u32>,
    pub output: OutputInfo,
    pub warnings: Vec<String>,
    pub error: Option<JobError>,
    pub open: bool,
    pub cancel_requested: bool,
    pub temp: PathBuf,
    pub keep_temp: bool,
    pub pid: Option<u32>,
    pub cleanup_done: bool,
}

impl JobRecord {
    fn status_json(&self) -> Value {
        let elapsed = self.finished.unwrap_or_else(Instant::now).saturating_duration_since(self.started);
        json!({
            "job": self.job,
            "state": self.state.as_str(),
            "phase": self.phase,
            "progress": self.progress.clamp(0.0, 1.0),
            "samples_done": self.samples_done,
            "samples_total": self.samples_total,
            "elapsed_ms": elapsed.as_millis().min(u128::from(u64::MAX)) as u64,
            "output": self.output.to_json(),
            "warnings": self.warnings,
            "error": self.error.as_ref().map(|e| json!({"code": e.code, "message": e.message})),
        })
    }
}

struct ProbeCache {
    config: Option<PathBuf>,
    probe: probe::Probe,
}

#[derive(Default)]
struct Registry {
    next: u64,
    jobs: BTreeMap<String, JobRecord>,
    probe: Option<ProbeCache>,
}

pub(crate) struct JobsShared {
    reg: Mutex<Registry>,
    done: Condvar,
    /// Last 64 software material previews, keyed by the effective parameters that drew them.
    previews: Mutex<BTreeMap<u64, Value>>,
}

/// A session's LuxCore jobs, cached console probe and cached material previews. Cloning shares them
/// (`Session` is cloned in tests); dropping the last owner cancels active jobs and removes their temporary folders.
#[derive(Clone)]
pub struct Jobs(Arc<JobsShared>);

impl Default for Jobs {
    fn default() -> Self {
        Jobs(Arc::new(JobsShared { reg: Mutex::new(Registry::default()), done: Condvar::new(), previews: Mutex::new(BTreeMap::new()) }))
    }
}

impl Jobs {
    /// A preview for these effective parameters, if it was drawn recently in this session.
    pub(crate) fn cached_preview(&self, key: u64) -> Option<Value> {
        let cache = match self.0.previews.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        cache.get(&key).cloned()
    }

    /// Keeps at most 64 previews, dropping the oldest key when full.
    pub(crate) fn remember_preview(&self, key: u64, value: Value) {
        let mut cache = match self.0.previews.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        if !cache.contains_key(&key)
            && cache.len() >= 64
            && let Some(oldest) = cache.keys().next().copied()
        {
            cache.remove(&oldest);
        }
        cache.insert(key, value);
    }
}

impl Drop for JobsShared {
    fn drop(&mut self) {
        let mut reg = match self.reg.lock() {
            Ok(g) => g,
            Err(e) => e.into_inner(),
        };
        for job in reg.jobs.values_mut() {
            let active = job.state.active();
            if active {
                job.cancel_requested = true;
                if let Some(pid) = job.pid.take() {
                    kill_tree(pid);
                }
            }
            if (!job.keep_temp || active) && !job.temp.as_os_str().is_empty() {
                let _ = std::fs::remove_dir_all(&job.temp);
            }
        }
    }
}

fn lock(shared: &JobsShared) -> std::sync::MutexGuard<'_, Registry> {
    match shared.reg.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    }
}

fn prune(reg: &mut Registry) {
    let now = Instant::now();
    reg.jobs.retain(|_, job| {
        !job.state.terminal() || !job.cleanup_done || job.finished.is_none_or(|at| now.saturating_duration_since(at) < RETENTION)
    });
}

/// Response of the `luxcore_render_info` command.
pub(crate) fn info(s: &mut Session, p: &Value) -> Result<Value, String> {
    reject_unknown(p, &[])?;
    let probe = probe_for(s);
    Ok(probe_json(&probe))
}

fn probe_json(probe: &probe::Probe) -> Value {
    let mut out = json!({
        "available": probe.available,
        "binary": probe.binary.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "version": if probe.available { Some(probe.version.clone().unwrap_or_else(|| "unknown".into())) } else { probe.version.clone() },
        "engines": probe.engines,
        "opencl": {
            "available": probe.opencl.available,
            "devices": probe.opencl.devices.iter().map(|d| json!({"index": d.index, "name": d.name, "type": d.kind})).collect::<Vec<_>>(),
        },
        "defaults": {
            "width": 1920,
            "height": 1080,
            "engine": "PATHCPU",
            "samples": 128,
            "denoise": true,
            "exposure": 0.0,
            "lighting": "sun_sky",
            "timeout_s": 3600,
            "interior_intensity": 10.0,
            "background": "scene",
            "background_color": "#78a6d6",
            "glass_preset": "auto",
            "glass_ior": 1.5,
            "glass_roughness": 0.15,
        },
        "reason": probe.reason,
    });
    if !probe.warnings.is_empty() {
        out["warnings"] = json!(probe.warnings);
    }
    out
}

fn probe_for(s: &Session) -> probe::Probe {
    let config = s.luxcore_console.clone();
    {
        let reg = lock(&s.luxcore.0);
        if let Some(cached) = &reg.probe
            && cached.config == config
        {
            return cached.probe.clone();
        }
    }
    let probe = probe::probe(config.as_deref().filter(|p| !p.as_os_str().is_empty()), ENV_CONSOLE);
    let mut reg = lock(&s.luxcore.0);
    reg.probe = Some(ProbeCache { config, probe: probe.clone() });
    probe
}

/// Forget the cached probe; call when the configured console path changes.
pub fn invalidate_probe(s: &Session) {
    lock(&s.luxcore.0).probe = None;
}

/// The console path `probe` used, resolved once so a job runs the same file it probed.
fn fail(code: &str, message: impl std::fmt::Display) -> String {
    format!("{code}: {message}")
}

fn reject_unknown(p: &Value, keys: &[&str]) -> Result<(), String> {
    let Some(obj) = p.as_object() else {
        return Err(fail("bad_param", "parameters must be an object"));
    };
    if let Some(extra) = obj.keys().find(|k| !keys.contains(&k.as_str())) {
        return Err(fail("bad_param", format!("unknown parameter `{extra}`")));
    }
    Ok(())
}

fn opt_string(p: &Value, key: &str, max: usize) -> Result<Option<String>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.chars().count() <= max => Ok(Some(s.clone())),
        Some(Value::String(_)) => Err(fail("bad_param", format!("`{key}` is too long (at most {max} characters)"))),
        Some(v) => Err(fail("bad_param", format!("`{key}` must be a string, got {v}"))),
    }
}

fn opt_int(p: &Value, key: &str) -> Result<Option<i64>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_u64().and_then(|n| i64::try_from(n).ok()))
            .map(Some)
            .ok_or_else(|| fail("bad_param", format!("`{key}` must be a whole number, got {n}"))),
        Some(v) => Err(fail("bad_param", format!("`{key}` must be a whole number, got {v}"))),
    }
}

fn opt_num(p: &Value, key: &str) -> Result<Option<f64>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|x| x.is_finite())
            .map(Some)
            .ok_or_else(|| fail("bad_param", format!("`{key}` must be a finite number, got {n}"))),
        Some(v) => Err(fail("bad_param", format!("`{key}` must be a number, got {v}"))),
    }
}

fn opt_bool(p: &Value, key: &str) -> Result<Option<bool>, String> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(v) => Err(fail("bad_param", format!("`{key}` must be true or false, got {v}"))),
    }
}

fn range_int(p: &Value, key: &str, min: i64, max: i64, default: i64) -> Result<i64, String> {
    let v = opt_int(p, key)?.unwrap_or(default);
    if (min..=max).contains(&v) { Ok(v) } else { Err(fail("bad_param", format!("`{key}` must be from {min} to {max}, got {v}"))) }
}

fn range_num(p: &Value, key: &str, min: f64, max: f64, default: f64) -> Result<f64, String> {
    let v = opt_num(p, key)?.unwrap_or(default);
    if (min..=max).contains(&v) { Ok(v) } else { Err(fail("bad_param", format!("`{key}` must be from {min} to {max}, got {v}"))) }
}

struct RenderParams {
    view: String,
    path: Option<PathBuf>,
    width: u32,
    height: u32,
    engine: String,
    samples: u32,
    denoise: bool,
    exposure: f64,
    lighting: String,
    hdri_path: Option<PathBuf>,
    hdri_rotation: f64,
    sun_date: String,
    sun_time: String,
    interior_fill: bool,
    interior_intensity: f64,
    render_mode: String,
    materials: Option<Value>,
    background: String,
    background_color: [u8; 3],
    glass_preset: String,
    glass_ior: f64,
    glass_roughness: f64,
    open: bool,
    timeout_s: u64,
}

fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

fn parse_render(s: &Session, p: &Value) -> Result<RenderParams, String> {
    const KEYS: &[&str] = &[
        "view",
        "path",
        "width",
        "height",
        "engine",
        "samples",
        "denoise",
        "exposure",
        "lighting",
        "hdri_path",
        "hdri_rotation",
        "sun_date",
        "sun_time",
        "interior_fill",
        "interior_intensity",
        "render_mode",
        "materials",
        "background",
        "background_color",
        "glass_preset",
        "glass_ior",
        "glass_roughness",
        "open",
        "timeout_s",
    ];
    reject_unknown(p, KEYS)?;
    let view = opt_string(p, "view", 512)?.unwrap_or_else(|| "{3D}".into());
    let path = match opt_string(p, "path", 4096)? {
        Some(s) if s.trim().is_empty() => None,
        Some(s) => Some(PathBuf::from(s)),
        None => None,
    };
    let width = range_int(p, "width", 64, 8192, 1920)? as u32;
    let height = range_int(p, "height", 64, 8192, 1080)? as u32;
    let engine = opt_string(p, "engine", 64)?.unwrap_or_else(|| "PATHCPU".into());
    if engine != "PATHCPU" && engine != "PATHOCL" {
        return Err(fail("bad_param", format!("`engine` must be PATHCPU or PATHOCL, got `{engine}`")));
    }
    let samples = range_int(p, "samples", 1, 100_000, 128)? as u32;
    let denoise = opt_bool(p, "denoise")?.unwrap_or(true);
    let exposure = range_num(p, "exposure", -5.0, 5.0, 0.0)?;
    let lighting = opt_string(p, "lighting", 64)?.unwrap_or_else(|| "sun_sky".into());
    if lighting != "sun_sky" && lighting != "hdri" {
        return Err(fail("bad_param", format!("`lighting` must be sun_sky or hdri, got `{lighting}`")));
    }
    let hdri_path = opt_string(p, "hdri_path", 4096)?.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    let hdri_rotation = range_num(p, "hdri_rotation", 0.0, 360.0, 0.0)?;
    let sun_date = match opt_string(p, "sun_date", 64)? {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => DEFAULT_SUN_DATE.to_string(),
    };
    if !crate::sun::valid_date(&sun_date) {
        return Err(fail("bad_param", format!("`sun_date` must be a Gregorian date in YYYY-MM-DD form, got `{sun_date}`")));
    }
    let sun_time = match opt_string(p, "sun_time", 64)? {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => DEFAULT_SUN_TIME.to_string(),
    };
    if !crate::sun::valid_time(&sun_time) {
        return Err(fail("bad_param", format!("`sun_time` must be HH:MM or HH:MM:SS, got `{sun_time}`")));
    }
    let interior_fill = opt_bool(p, "interior_fill")?.unwrap_or(false);
    let interior_intensity = range_num(p, "interior_intensity", 0.0, 100.0, 10.0)?;
    let render_mode = opt_string(p, "render_mode", 64)?.unwrap_or_else(|| "custom".into());
    if !matches!(render_mode.as_str(), "fast" | "balanced" | "quality" | "custom") {
        return Err(fail("bad_param", format!("`render_mode` must be fast, balanced, quality or custom, got `{render_mode}`")));
    }
    let materials = match p.get("materials") {
        None | Some(Value::Null) => None,
        Some(Value::Object(map)) => {
            if map.len() > 256 {
                return Err(fail("bad_param", "a `materials` override names at most 256 materials"));
            }
            for (name, value) in map {
                if name.is_empty() || name.chars().count() > 200 {
                    return Err(fail("bad_param", format!("`materials` names an invalid material `{name}`")));
                }
                let Some(override_object) = value.as_object() else {
                    return Err(fail("bad_param", format!("`materials.{name}` must be an object")));
                };
                const KEYS: &[&str] = &["color", "transparency", "glass_preset", "glass_ior", "glass_roughness", "use_texture"];
                for key in override_object.keys() {
                    if !KEYS.contains(&key.as_str()) {
                        return Err(fail("bad_param", format!("`materials.{name}` has unknown key `{key}`")));
                    }
                }
                if let Some(color) = override_object.get("color").and_then(Value::as_str)
                    && parse_hex_color(color).is_none()
                {
                    return Err(fail("bad_param", format!("`materials.{name}.color` must be #rrggbb, got `{color}`")));
                }
                if let Some(transparency) = override_object.get("transparency")
                    && transparency.as_i64().is_none_or(|n| !(0..=100).contains(&n))
                {
                    return Err(fail("bad_param", format!("`materials.{name}.transparency` must be 0 to 100, got `{transparency}`")));
                }
                if let Some(preset) = override_object.get("glass_preset").and_then(Value::as_str)
                    && !matches!(preset, "auto" | "matte" | "clear" | "frosted")
                {
                    return Err(fail(
                        "bad_param",
                        format!("`materials.{name}.glass_preset` must be auto, matte, clear or frosted, got `{preset}`"),
                    ));
                }
                if let Some(ior) = override_object.get("glass_ior").and_then(Value::as_f64)
                    && !(1.0..=3.0).contains(&ior)
                {
                    return Err(fail("bad_param", format!("`materials.{name}.glass_ior` must be 1 to 3, got `{ior}`")));
                }
                if let Some(roughness) = override_object.get("glass_roughness").and_then(Value::as_f64)
                    && !(0.0..=1.0).contains(&roughness)
                {
                    return Err(fail("bad_param", format!("`materials.{name}.glass_roughness` must be 0 to 1, got `{roughness}`")));
                }
                if let Some(use_texture) = override_object.get("use_texture")
                    && !use_texture.is_boolean()
                {
                    return Err(fail("bad_param", format!("`materials.{name}.use_texture` must be true or false")));
                }
            }
            Some(Value::Object(map.clone()))
        }
        Some(other) => return Err(fail("bad_param", format!("`materials` must be an object, not {other}"))),
    };
    let background = opt_string(p, "background", 64)?.unwrap_or_else(|| "scene".into());
    if !matches!(background.as_str(), "scene" | "view" | "solid" | "transparent") {
        return Err(fail("bad_param", format!("`background` must be scene, view, solid or transparent, got `{background}`")));
    }
    let background_color = match opt_string(p, "background_color", 32)? {
        Some(text) if !text.trim().is_empty() => {
            parse_hex_color(&text).ok_or_else(|| fail("bad_param", format!("`background_color` must be #rrggbb, got `{text}`")))?
        }
        _ => [0x78, 0xa6, 0xd6],
    };
    let glass_preset = opt_string(p, "glass_preset", 64)?.unwrap_or_else(|| "auto".into());
    if !matches!(glass_preset.as_str(), "auto" | "clear" | "frosted") {
        return Err(fail("bad_param", format!("`glass_preset` must be auto, clear or frosted, got `{glass_preset}`")));
    }
    let glass_ior = range_num(p, "glass_ior", 1.0, 3.0, 1.5)?;
    let glass_roughness = range_num(p, "glass_roughness", 0.0, 1.0, 0.15)?;
    let open = opt_bool(p, "open")?.unwrap_or(true);
    let timeout_s = range_int(p, "timeout_s", 1, 86_400, 3600)? as u64;
    let _ = s;
    Ok(RenderParams {
        view,
        path,
        width,
        height,
        engine,
        samples,
        denoise,
        exposure,
        lighting,
        hdri_path,
        hdri_rotation,
        sun_date,
        sun_time,
        interior_fill,
        interior_intensity,
        render_mode,
        materials,
        background,
        background_color,
        glass_preset,
        glass_ior,
        glass_roughness,
        open,
        timeout_s,
    })
}

/// Material overrides for one render only: validated against the model's material library.
fn parse_material_overrides(m: &Model, raw: Option<&Value>) -> Result<std::collections::BTreeMap<String, scene::MatOverride>, String> {
    let Some(Value::Object(map)) = raw else {
        return Ok(std::collections::BTreeMap::new());
    };
    let mut out = std::collections::BTreeMap::new();
    for (name, value) in map {
        if !m.materials.contains_key(name) {
            let known: Vec<&str> = m.materials.keys().map(String::as_str).take(8).collect();
            return Err(fail("bad_param", format!("`materials` names unknown material `{name}` (known: {})", known.join(", "))));
        }
        let Some(object) = value.as_object() else { continue };
        let color = object.get("color").and_then(Value::as_str).and_then(parse_hex_color);
        let transparency = object.get("transparency").and_then(Value::as_i64).map(|n| n.clamp(0, 100) as u8);
        let glass_preset = object.get("glass_preset").and_then(Value::as_str).map(str::to_string);
        let glass_ior = object.get("glass_ior").and_then(Value::as_f64);
        let glass_roughness = object.get("glass_roughness").and_then(Value::as_f64);
        let use_texture = object.get("use_texture").and_then(Value::as_bool);
        out.insert(name.clone(), scene::MatOverride { color, transparency, glass_preset, glass_ior, glass_roughness, use_texture });
    }
    Ok(out)
}

/// A read-only list of the project's materials with the properties LuxCore uses: colour, transparency and texture.
/// It changes nothing and makes no Undo step; the plugin uses it to offer per-material render overrides.
pub(crate) fn materials(m: &Model) -> Result<Value, String> {
    let mut list = crate::assets::list(m, Some("materials"));
    let Some(rows) = list.get_mut("materials").and_then(Value::as_array_mut) else {
        return Err("internal: the material list has no `materials`".to_string());
    };
    for row in rows.iter_mut() {
        let Some(name) = row.get("name").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if let Some(mat) = m.materials.get(&name) {
            row["color"] = json!(format!("#{:02x}{:02x}{:02x}", mat.color[0], mat.color[1], mat.color[2]));
            row["transparency"] = json!(mat.transparency.min(100));
            row["texture"] = json!(mat.texture.as_ref().map_or("", |t| t.kind.name()));
        }
    }
    Ok(list)
}

fn resolve_view(m: &Model, text: &str) -> Result<Option<Id>, String> {
    let t = text.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("{3D}") || t.eq_ignore_ascii_case("3D") {
        return Ok(m.default_3d());
    }
    if let Some(id) = m.view_named(t) {
        if matches!(m.elements.get(id), Some(Element::View3D(_))) {
            return Ok(Some(id));
        }
        return Err(fail("unsupported_view", format!("`{t}` isn't a 3D view")));
    }
    if let Ok(g) = serde_json::from_value::<Guid>(Value::String(t.to_string()))
        && let Some(id) = m.elements.id(g)
    {
        if matches!(m.elements.get(id), Some(Element::View3D(_))) {
            return Ok(Some(id));
        }
        return Err(fail("unsupported_view", format!("`{t}` isn't a 3D view")));
    }
    if let Ok(id) = t.parse::<u64>()
        && let Some(e) = m.elements.get(id)
    {
        if matches!(e, Element::View3D(_)) {
            return Ok(Some(id));
        }
        return Err(fail("unsupported_view", format!("`{t}` isn't a 3D view")));
    }
    Err(fail("unsupported_view", format!("there's no 3D view `{t}`")))
}

fn png_extension(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("png"))
}

fn sanitize_name(name: &str) -> String {
    let cleaned: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' }).collect();
    let trimmed = cleaned.trim().replace(' ', "-");
    if trimmed.is_empty() { "project".into() } else { trimmed }
}

fn output_path(s: &Session, p: &RenderParams) -> Result<PathBuf, String> {
    match &p.path {
        Some(path) => {
            if !png_extension(path) {
                return Err(fail("unsupported_format", format!("`{}` isn't a .png file", path.display())));
            }
            let abs = std::path::absolute(path).map_err(|e| fail("write_failed", format!("{}: {e}", path.display())))?;
            if abs.file_name().is_none() || abs.parent().is_none() {
                return Err(fail("write_failed", format!("`{}` isn't a file path", path.display())));
            }
            Ok(abs)
        }
        None => match &s.path {
            Some(project) => {
                let parent = project.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
                let stem = project.file_stem().and_then(|s| s.to_str()).unwrap_or("project");
                let abs_parent = std::path::absolute(parent).unwrap_or_else(|_| parent.to_path_buf());
                Ok(abs_parent.join(format!("{stem}-luxcore.png")))
            }
            None => {
                let dir = std::env::temp_dir().join("BIMCraft");
                let stem = sanitize_name(&s.model.name);
                Ok(dir.join(format!("{stem}-luxcore.png")))
            }
        },
    }
}

fn prepare_output_parent(path: &Path) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err(fail("write_failed", format!("`{}` has no folder", path.display())));
    };
    if let Err(e) = std::fs::create_dir_all(parent) {
        return Err(fail("write_failed", format!("can't create {}: {e}", parent.display())));
    }
    if path.is_dir() {
        return Err(fail("write_failed", format!("`{}` is a folder", path.display())));
    }
    Ok(())
}

fn validate_hdri(path: Option<&PathBuf>) -> Result<PathBuf, String> {
    let Some(path) = path else {
        return Err(fail("hdri_missing", "`hdri_path` is required when `lighting` is hdri"));
    };
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext != "hdr" && ext != "exr" {
        return Err(fail("hdri_missing", format!("`{}` isn't an .hdr or .exr image", path.display())));
    }
    let meta = std::fs::metadata(path).map_err(|e| fail("hdri_missing", format!("{}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(fail("hdri_missing", format!("`{}` isn't a file", path.display())));
    }
    let mut file = std::fs::File::open(path).map_err(|e| fail("hdri_missing", format!("{}: {e}", path.display())))?;
    let mut byte = [0u8; 1];
    use std::io::Read;
    file.read_exact(&mut byte).map_err(|e| fail("hdri_missing", format!("{}: {e}", path.display())))?;
    Ok(path.clone())
}

fn create_temp_dir(job: &str) -> Result<PathBuf, String> {
    let root = std::env::temp_dir();
    for attempt in 0..1000u32 {
        let suffix = if attempt == 0 { String::new() } else { format!("-{attempt}") };
        let dir = root.join(format!("bimcraft-luxcore-{job}{suffix}"));
        match std::fs::create_dir(&dir) {
            Ok(()) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
                }
                return Ok(dir);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(fail("write_failed", format!("can't create a temporary folder: {e}"))),
        }
    }
    Err(fail("write_failed", "can't create a unique temporary folder"))
}

/// Start a LuxCore render job. The scene, its camera, materials, lights and temporary files are
/// built and validated now; `luxcoreconsole` runs on its own thread afterwards.
pub(crate) fn render(s: &mut Session, p: &Value) -> Result<Value, String> {
    let params = parse_render(s, p)?;
    {
        let mut reg = lock(&s.luxcore.0);
        prune(&mut reg);
        if let Some(active) = reg.jobs.values().find(|j| j.state.active()) {
            return Err(fail("render_busy", format!("job {} is still {}", active.job, active.state.as_str())));
        }
    }
    let hdri = if params.lighting == "hdri" { Some(validate_hdri(params.hdri_path.as_ref())?) } else { None };
    let output = output_path(s, &params)?;
    let view = resolve_view(&s.model, &params.view)?;
    let probe = probe_for(s);
    if !probe.available {
        let code = probe.reason.as_deref().unwrap_or("luxcore_missing");
        return Err(fail(code, probe.detail.clone().unwrap_or_else(|| "luxcoreconsole isn't available".into())));
    }
    let binary = probe.binary.clone().ok_or_else(|| fail("luxcore_missing", "luxcoreconsole isn't available"))?;
    if params.engine == "PATHOCL" && (!probe.engines.iter().any(|e| e == "PATHOCL") || !probe.opencl.available) {
        return Err(fail("opencl_unavailable", "PATHOCL needs an OpenCL build of LuxCore with an available device; use PATHCPU instead"));
    }
    prepare_output_parent(&output)?;

    // Reserve a job number before making the scene folder so its name is deterministic and readable.
    let seq = {
        let mut reg = lock(&s.luxcore.0);
        reg.next += 1;
        reg.next
    };
    let job = format!("lx-{seq}");
    let temp = create_temp_dir(&job)?;
    let starts = Instant::now();
    let seen = s.seen();
    let m: &Model = &seen;
    let denoise_available = probe.oidn;
    let material_overrides = parse_material_overrides(m, params.materials.as_ref())?;
    let mut warnings = Vec::new();
    if params.denoise && !denoise_available {
        warnings.push("OIDN denoiser is not available in this LuxCore build; rendering without denoise".into());
    }
    let build = scene::BuildOptions {
        width: params.width,
        height: params.height,
        engine: &params.engine,
        samples: params.samples,
        denoise: params.denoise,
        exposure: params.exposure,
        lighting: &params.lighting,
        hdri: hdri.as_deref(),
        hdri_rotation: params.hdri_rotation,
        sun_date: &params.sun_date,
        sun_time: &params.sun_time,
        interior_fill: params.interior_fill,
        interior_intensity: params.interior_intensity,
        render_mode: &params.render_mode,
        materials: &material_overrides,
        background: &params.background,
        background_color: params.background_color,
        glass_preset: &params.glass_preset,
        glass_ior: params.glass_ior,
        glass_roughness: params.glass_roughness,
        threads: s.luxcore_threads,
        sun_latitude: s.luxcore_sun_latitude,
        sun_longitude: s.luxcore_sun_longitude,
    };
    let built = scene::build(m, view, &temp, &build, denoise_available, s.luxcore_max_triangles, &mut warnings);
    match built {
        Ok(_) => {}
        Err((code, message)) => {
            let _ = std::fs::remove_dir_all(&temp);
            return Err(fail(&code, message));
        }
    }
    let timeout = Duration::from_secs(params.timeout_s);
    log::info!(
        "LuxCore job {job} starting: view={:?} {}x{}, engine={}, samples={}, lighting={}, output={}",
        view,
        params.width,
        params.height,
        params.engine,
        params.samples,
        params.lighting,
        output.display()
    );
    let record = JobRecord {
        job: job.clone(),
        seq,
        started: starts,
        finished: None,
        state: State::Queued,
        phase: "preparing",
        progress: 0.0,
        samples_done: Some(0),
        samples_total: Some(params.samples),
        output: OutputInfo { path: output.clone(), width: params.width, height: params.height },
        warnings: warnings.clone(),
        error: None,
        open: params.open,
        cancel_requested: false,
        temp: temp.clone(),
        keep_temp: s.luxcore_keep_temp,
        pid: None,
        cleanup_done: false,
    };
    {
        let mut reg = lock(&s.luxcore.0);
        reg.jobs.insert(job.clone(), record);
    }
    let worker = job::Worker {
        shared: Arc::downgrade(&s.luxcore.0),
        job: job.clone(),
        binary,
        temp: temp.clone(),
        output: output.clone(),
        width: params.width,
        height: params.height,
        timeout,
        keep_temp: s.luxcore_keep_temp,
    };
    if let Err(e) = job::spawn(worker) {
        let mut reg = lock(&s.luxcore.0);
        reg.jobs.remove(&job);
        drop(reg);
        let _ = std::fs::remove_dir_all(&temp);
        return Err(fail("luxcore_start_failed", format!("couldn't start the render worker: {e}")));
    }
    Ok(json!({
        "job": job,
        "state": "queued",
        "output": {"path": output.to_string_lossy(), "width": params.width, "height": params.height},
    }))
}

fn job_param(cmd: &str, p: &Value) -> Result<String, String> {
    reject_unknown(p, &["job"])?;
    match p.get("job") {
        Some(Value::String(job)) if !job.trim().is_empty() && job.chars().count() <= 128 => Ok(job.clone()),
        Some(Value::String(_)) => Err(fail("bad_param", "`job` must be a non-empty job id")),
        Some(v) => Err(fail("bad_param", format!("`job` must be a job id string, got {v}"))),
        None => Err(fail("bad_param", format!("`{cmd}` needs `job`"))),
    }
}

/// Status of one job. Unknown and expired ids are `job_unknown`.
pub(crate) fn status(s: &mut Session, p: &Value) -> Result<Value, String> {
    let job = job_param("luxcore_render_status", p)?;
    let mut reg = lock(&s.luxcore.0);
    prune(&mut reg);
    let rec = reg.jobs.get(&job).ok_or_else(|| fail("job_unknown", format!("no job `{job}`")))?;
    Ok(rec.status_json())
}

/// Cancel a job, idempotently. Active jobs are killed with their process tree and their temporary
/// files are removed before this returns.
pub(crate) fn cancel(s: &mut Session, p: &Value) -> Result<Value, String> {
    cancel_job(&s.luxcore.0, &job_param("luxcore_render_cancel", p)?)
}

fn cancel_job(shared: &JobsShared, job: &str) -> Result<Value, String> {
    let mut reg = lock(shared);
    prune(&mut reg);
    let Some(rec) = reg.jobs.get_mut(job) else {
        return Err(fail("job_unknown", format!("no job `{job}`")));
    };
    if rec.state.terminal() {
        return Ok(json!({"job": job, "state": rec.state.as_str()}));
    }
    rec.cancel_requested = true;
    log::info!("LuxCore job {job} cancellation requested");
    if let Some(pid) = rec.pid {
        kill_tree(pid);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let done = reg.jobs.get(job).is_none_or(|r| r.cleanup_done || r.finished.is_some());
        if done {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            if let Some(r) = reg.jobs.get_mut(job)
                && r.state.active()
            {
                r.state = State::Cancelled;
                r.phase = "cancelled";
                r.finished = Some(Instant::now());
                r.error = None;
            }
            break;
        }
        let (guard, _) = match shared.done.wait_timeout(reg, left.min(Duration::from_millis(100))) {
            Ok(v) => v,
            Err(e) => e.into_inner(),
        };
        reg = guard;
    }
    let state = reg.jobs.get(job).map_or("cancelled", |r| r.state.as_str());
    Ok(json!({"job": job, "state": state}))
}

/// A job as the desktop UI sees it, including whether it asked to open its result.
#[derive(Clone, Debug)]
pub struct UiJob {
    pub job: String,
    pub state: String,
    pub open: bool,
    pub status: Value,
    pub temp: PathBuf,
    pub keep_temp: bool,
}

/// Every retained job, oldest first, for the native progress and result windows.
pub fn ui_jobs(s: &Session) -> Vec<UiJob> {
    let mut reg = lock(&s.luxcore.0);
    prune(&mut reg);
    let mut records: Vec<&JobRecord> = reg.jobs.values().collect();
    records.sort_by_key(|r| r.seq);
    records
        .into_iter()
        .map(|r| UiJob {
            job: r.job.clone(),
            state: r.state.as_str().to_string(),
            open: r.open,
            status: r.status_json(),
            temp: r.temp.clone(),
            keep_temp: r.keep_temp,
        })
        .collect()
}

/// Cancel from the desktop UI (the same operation as `luxcore_render_cancel`, without parsing JSON).
pub fn ui_cancel(s: &Session, job: &str) -> Result<Value, String> {
    cancel_job(&s.luxcore.0, job)
}

/// Kill process `pid` and its descendants. On Unix the child is started as its own process group;
/// on Windows `taskkill /T` takes the tree.
pub(crate) fn kill_tree(pid: u32) {
    #[cfg(unix)]
    {
        use rustix::process::{Pid, Signal, kill_process, kill_process_group};
        if let Some(pid) = Pid::from_raw(i32::try_from(pid).unwrap_or(0)).filter(|_| pid != 0 && pid <= i32::MAX as u32) {
            let _ = kill_process_group(pid, Signal::KILL);
            let _ = kill_process(pid, Signal::KILL);
        }
    }
    #[cfg(windows)]
    {
        use std::process::{Command as ProcessCommand, Stdio};
        let pid = pid.to_string();
        let _ = ProcessCommand::new("taskkill")
            .arg("/PID")
            .arg(&pid)
            .args(["/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
    }
}

#[cfg(test)]
mod tests;

// The scene builder's options are constructed in `render`.
