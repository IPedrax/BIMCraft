//! Read BCF issues and open their viewpoints against the current project.
#![cfg_attr(not(feature = "xlsx"), allow(dead_code, unused_imports))]

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use zip::ZipArchive;

use crate::commands::{bad, only, string};
use crate::engine::Session;
use crate::export::formats::coordination::Version;
use crate::ids::{Guid, Id};
use crate::model::{Element, MAX_COORD, MAX_TEXT, Perspective, View3D, ViewCamera};
use crate::view3d::{FILM, MAX_LENS, MIN_LENS, P3, add, cross, dot, mul, sub, unit};

const MAX_ARCHIVE: u64 = 256 << 20;
const MAX_XML: u64 = 4 << 20;
const MAX_TOTAL_XML: u64 = 64 << 20;
const MAX_TOPICS: usize = 10_000;
const MAX_ENTRIES: usize = 40_000;

#[derive(Deserialize)]
struct VersionXml {
    #[serde(rename = "@VersionId")]
    id: String,
}

#[derive(Deserialize)]
struct MarkupXml {
    #[serde(rename = "Topic")]
    topic: TopicXml,
    #[serde(rename = "Viewpoints", default)]
    views: Vec<ViewpointXml>,
}

#[derive(Deserialize)]
struct TopicXml {
    #[serde(rename = "@Guid")]
    guid: String,
    #[serde(rename = "@TopicType", default)]
    kind: String,
    #[serde(rename = "@TopicStatus", default)]
    status: String,
    #[serde(rename = "Title")]
    title: String,
    #[serde(rename = "Description", default)]
    description: String,
    #[serde(rename = "Viewpoints", default)]
    viewpoints: Option<ViewpointsXml>,
}

#[derive(Deserialize)]
struct ViewpointsXml {
    #[serde(rename = "ViewPoint", default)]
    views: Vec<ViewpointXml>,
}

#[derive(Deserialize)]
struct ViewpointXml {
    #[serde(rename = "@Guid")]
    guid: String,
    #[serde(rename = "Viewpoint", default)]
    visual: Option<String>,
    #[serde(rename = "Snapshot", default)]
    snapshot: Option<String>,
}

#[derive(Deserialize)]
struct VisualXml {
    #[serde(rename = "@Guid")]
    guid: String,
    #[serde(rename = "PerspectiveCamera")]
    perspective: Option<CameraXml>,
    #[serde(rename = "OrthogonalCamera")]
    orthogonal: Option<CameraXml>,
    #[serde(rename = "Components", default)]
    components: ComponentsXml,
}

#[derive(Deserialize)]
struct CameraXml {
    #[serde(rename = "CameraViewPoint")]
    eye: Xyz,
    #[serde(rename = "CameraDirection")]
    direction: Xyz,
    #[serde(rename = "CameraUpVector")]
    up: Xyz,
    #[serde(rename = "AspectRatio")]
    aspect: Option<f64>,
    #[serde(rename = "FieldOfView")]
    fov: Option<f64>,
    #[serde(rename = "ViewToWorldScale")]
    scale: Option<f64>,
}

#[derive(Deserialize)]
struct Xyz {
    #[serde(rename = "X")]
    x: f64,
    #[serde(rename = "Y")]
    y: f64,
    #[serde(rename = "Z")]
    z: f64,
}

impl From<Xyz> for P3 {
    fn from(p: Xyz) -> P3 {
        [p.x, p.y, p.z]
    }
}

#[derive(Default, Deserialize)]
struct ComponentsXml {
    #[serde(rename = "Selection", default)]
    selection: ComponentList,
    #[serde(rename = "Visibility")]
    visibility: Option<VisibilityXml>,
}

#[derive(Default, Deserialize)]
struct ComponentList {
    #[serde(rename = "Component", default)]
    items: Vec<Component>,
}

#[derive(Deserialize)]
struct VisibilityXml {
    #[serde(rename = "@DefaultVisibility", default)]
    default: bool,
    #[serde(rename = "Exceptions", default)]
    exceptions: ComponentList,
}

#[derive(Deserialize, Serialize)]
struct Component {
    #[serde(rename(deserialize = "@IfcGuid"), default)]
    ifc_guid: String,
    #[serde(rename(deserialize = "OriginatingSystem"), default)]
    originating_system: String,
    #[serde(rename(deserialize = "AuthoringToolId"), default)]
    authoring_tool_id: String,
}

#[derive(Serialize)]
struct Issue {
    guid: String,
    kind: String,
    status: String,
    title: String,
    description: String,
    viewpoints: Vec<Viewpoint>,
}

#[derive(Serialize)]
struct Viewpoint {
    guid: String,
    snapshot: Option<String>,
    camera: Option<Camera>,
    selection: Vec<Component>,
    default_visibility: bool,
    exceptions: Vec<Component>,
}

#[derive(Serialize)]
struct Camera {
    /// In BIMCraft millimetres; BCF coordinates are in metres.
    eye: P3,
    direction: P3,
    up: P3,
    vertical_fov: Option<f64>,
    height: Option<f64>,
    aspect_ratio: Option<f64>,
}

fn point_ok(p: P3) -> bool {
    p.into_iter().all(|x| x.is_finite() && x.abs() <= MAX_COORD)
}

fn direction(v: P3) -> Option<P3> {
    let len = v[0].hypot(v[1]).hypot(v[2]);
    (len.is_finite() && len > 1e-9).then(|| mul(v, 1.0 / len))
}

impl Camera {
    fn from_xml(x: CameraXml, perspective: bool) -> Result<Self, String> {
        let eye = mul(x.eye.into(), 1000.0);
        let error = "incomplete or invalid BCF camera";
        let direction = direction(x.direction.into()).ok_or(error)?;
        let up = self::direction(x.up.into()).ok_or(error)?;
        let vertical_fov = x.fov.filter(|&n| n > 0.0 && n < 180.0);
        let height = x.scale.map(|n| n * 1000.0).filter(|n| (0.001..=MAX_COORD).contains(n));
        if !point_ok(eye)
            || dot(direction, up).abs() > 0.999999
            || (if perspective { vertical_fov.is_none() } else { height.is_none() })
            || x.aspect.is_some_and(|n| !n.is_finite() || n <= 0.0)
        {
            return Err(error.to_string());
        }
        Ok(Self {
            eye,
            direction,
            up,
            vertical_fov: if perspective { vertical_fov } else { None },
            height: if perspective { None } else { height },
            aspect_ratio: x.aspect,
        })
    }
}

#[cfg(feature = "xlsx")]
fn xml<R: Read + Seek, T: serde::de::DeserializeOwned>(archive: &mut ZipArchive<R>, name: &str, remaining: &mut u64) -> Result<T, String> {
    let mut entry = archive.by_name(name).map_err(|e| format!("{name}: {e}"))?;
    let cap = (*remaining).min(MAX_XML);
    if entry.size() > cap {
        return Err(format!("{name}: BCF XML size limit exceeded"));
    }
    let mut bytes = Vec::new();
    (&mut entry).take(cap + 1).read_to_end(&mut bytes).map_err(|e| format!("{name}: {e}"))?;
    if bytes.len() as u64 > cap {
        return Err(format!("{name}: BCF XML size limit exceeded"));
    }
    *remaining -= bytes.len() as u64;
    quick_xml::de::from_reader(bytes.as_slice()).map_err(|e| format!("{name}: {e}"))
}

fn archive_name(folder: &str, leaf: &str) -> Result<String, String> {
    if leaf.is_empty() || leaf.len() > 255 || leaf.contains(['/', '\\', ':', '\0']) || matches!(leaf, "." | "..") {
        return Err("a BCF viewpoint or snapshot must name a file in its topic folder".to_string());
    }
    Ok(format!("{folder}/{leaf}"))
}

#[cfg(feature = "xlsx")]
fn archive(path: &Path) -> Result<(String, Vec<Issue>), String> {
    let f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if f.metadata().map_err(|e| e.to_string())?.len() > MAX_ARCHIVE {
        return Err("BCF archive exceeds 256 MiB".to_string());
    }
    let mut zip = ZipArchive::new(f).map_err(|e| e.to_string())?;
    if zip.len() > MAX_ENTRIES {
        return Err("too many files in the BCF archive".to_string());
    }
    let mut remaining = MAX_TOTAL_XML;
    let version: VersionXml = xml(&mut zip, "bcf.version", &mut remaining)?;
    let version_kind = Version::parse(&version.id)?;
    let mut folders: Vec<_> = zip
        .file_names()
        .filter_map(|name| {
            let name = name.ok()?;
            let folder = name.strip_suffix("/markup.bcf")?;
            (folder.len() == 36 && Guid::parse(folder).is_some()).then(|| folder.to_string())
        })
        .collect();
    folders.sort_unstable();
    if folders.len() > MAX_TOPICS {
        return Err("too many topics in the BCF archive".to_string());
    }
    let mut topics = Vec::with_capacity(folders.len());
    for folder in folders {
        let name = format!("{folder}/markup.bcf");
        let parsed: MarkupXml = xml(&mut zip, &name, &mut remaining)?;
        let topic = parsed.topic;
        if Guid::parse(&topic.guid).is_none() || !folder.eq_ignore_ascii_case(&topic.guid) {
            return Err(format!("{name}: topic GUID does not match its folder"));
        }
        let refs = match version_kind {
            Version::V21 => parsed.views,
            Version::V30 => topic.viewpoints.map_or_else(Vec::new, |v| v.views),
        };
        let mut viewpoints = Vec::new();
        for r in refs {
            let snapshot = r.snapshot.filter(|value| !value.trim().is_empty()).map(|leaf| archive_name(&folder, &leaf)).transpose()?;
            let Some(leaf) = r.visual.filter(|value| !value.trim().is_empty()) else {
                viewpoints.push(Viewpoint {
                    guid: r.guid,
                    snapshot,
                    camera: None,
                    selection: Vec::new(),
                    default_visibility: true,
                    exceptions: Vec::new(),
                });
                continue;
            };
            let name = archive_name(&folder, &leaf)?;
            let v: VisualXml = xml(&mut zip, &name, &mut remaining)?;
            if Guid::parse(&v.guid).is_none() || !v.guid.eq_ignore_ascii_case(&r.guid) {
                return Err(format!("{name}: visualization GUID does not match the topic viewpoint"));
            }
            let camera = match (v.perspective, v.orthogonal) {
                (Some(p), None) => Camera::from_xml(p, true),
                (None, Some(o)) => Camera::from_xml(o, false),
                _ => Err("BCF viewpoint must have exactly one camera".to_string()),
            }
            .map_err(|e| format!("{name}: {e}"))?;
            let (default_visibility, exceptions) = v.components.visibility.map_or((true, Vec::new()), |v| (v.default, v.exceptions.items));
            viewpoints.push(Viewpoint {
                guid: r.guid,
                snapshot,
                camera: Some(camera),
                selection: v.components.selection.items,
                default_visibility,
                exceptions,
            });
        }
        topics.push(Issue {
            guid: topic.guid,
            kind: topic.kind,
            status: topic.status,
            title: topic.title,
            description: topic.description,
            viewpoints,
        });
    }
    Ok((version.id, topics))
}

#[cfg(feature = "xlsx")]
pub(crate) fn read(_: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "bcf_read";
    only(c, p, &["path"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "path is required"))?;
    let (version, topics) = archive(Path::new(&path)).map_err(|e| bad(c, e))?;
    Ok(json!({"version": version, "topics": topics}))
}

fn index(federation: &crate::link::Federation) -> BTreeMap<Guid, Vec<Id>> {
    let mut ids = BTreeMap::<_, Vec<_>>::new();
    for (id, guid, _) in federation.model.elements.with_guids() {
        let source = federation.origins.get(&id).map_or(guid, |&(_, guid)| guid);
        ids.entry(source).or_default().push(id);
    }
    ids
}

fn resolve(r: &Component, f: &crate::link::Federation, ids: &BTreeMap<Guid, Vec<Id>>) -> Option<Id> {
    let guid = crate::ifc::expand(&r.ifc_guid).map(Guid::from_u128).or_else(|| Guid::parse(&r.authoring_tool_id))?;
    let candidates = ids.get(&guid)?;
    if r.originating_system == "BIMCraft host" {
        return candidates.iter().copied().find(|id| !crate::link::is_linked(*id));
    }
    if let Some(path) = r.originating_system.strip_prefix("BIMCraft link: ") {
        let authored = Guid::parse(&r.authoring_tool_id);
        let matches = |id: Id| {
            f.origins
                .get(&id)
                .and_then(|&(link, _)| f.links.get(link))
                .is_some_and(|l| if let Some(authored) = authored { l.guid == authored } else { l.path == path })
        };
        let mut found = candidates.iter().copied().filter(|&id| matches(id));
        let first = found.next()?;
        return found.next().is_none().then_some(first);
    }
    // An external bare IFC GUID is usable only when it identifies one placement.
    let [id] = candidates.as_slice() else { return None };
    Some(*id)
}

#[cfg(not(feature = "xlsx"))]
pub(crate) fn read(_: &mut Session, _: &Value) -> Result<Value, String> {
    Err("reading BCF issues needs BIMCraft built with the `xlsx` feature".into())
}

#[cfg(not(feature = "xlsx"))]
pub(crate) fn open(_: &mut Session, _: &Value) -> Result<Value, String> {
    Err("opening a BCF viewpoint needs BIMCraft built with the `xlsx` feature".into())
}

#[cfg(feature = "xlsx")]
pub(crate) fn open(s: &mut Session, p: &Value) -> Result<Value, String> {
    let c = "bcf_view";
    only(c, p, &["path", "topic", "viewpoint"])?;
    let path = string(c, p, "path")?.ok_or_else(|| bad(c, "path is required"))?;
    let (_, issues) = archive(Path::new(&path)).map_err(|e| bad(c, e))?;
    let topic = string(c, p, "topic")?.ok_or_else(|| bad(c, "topic GUID is required"))?;
    let issue = issues.iter().find(|i| i.guid.eq_ignore_ascii_case(&topic)).ok_or_else(|| bad(c, "BCF topic was not found"))?;
    let wanted = string(c, p, "viewpoint")?;
    let viewpoint = issue
        .viewpoints
        .iter()
        .find(|v| wanted.as_ref().map_or(v.camera.is_some(), |w| v.guid.eq_ignore_ascii_case(w)))
        .ok_or_else(|| bad(c, "BCF viewpoint was not found"))?;
    let camera = viewpoint.camera.as_ref().ok_or_else(|| bad(c, "this viewpoint has no camera"))?;
    let federation = crate::link::for_coordination(&s.model, &[]);
    let ids = index(&federation);
    let mut missing = BTreeSet::new();
    let mut resolve_ids = |components: &[Component]| -> BTreeSet<Id> {
        components
            .iter()
            .filter_map(|r| match resolve(r, &federation, &ids) {
                Some(id) => Some(id),
                None => {
                    missing.insert(if r.ifc_guid.is_empty() { r.authoring_tool_id.clone() } else { r.ifc_guid.clone() });
                    None
                }
            })
            .collect()
    };
    let selected = resolve_ids(&viewpoint.selection);
    let exceptions = resolve_ids(&viewpoint.exceptions);
    let mut view = model_view(camera).map_err(|e| bad(c, e))?;
    // Graphics overrides for a placed link need a stable placement mapping, which model graphics do not yet store.
    let hidden = s.model.elements.iter().filter_map(|(&id, e)| {
        let visible = viewpoint.default_visibility != exceptions.contains(&id);
        (!visible && !matches!(e, Element::View3D(_) | Element::Link(_))).then_some(id)
    });
    for id in hidden {
        let guid = s.model.guid(id);
        view.graphics.elements.insert(guid, crate::graphics::Override { hidden: true, ..Default::default() });
    }
    let title: String = issue.title.chars().filter(|c| !c.is_control()).take(MAX_TEXT / 8).collect();
    let title = if title.trim().is_empty() { "BCF viewpoint" } else { title.trim() };
    let name = format!("BCF - {title}");
    view.name = if s.model.view_named(&name).is_none() {
        name.clone()
    } else {
        (2..).map(|n| format!("{name} ({n})")).find(|n| s.model.view_named(n).is_none()).unwrap_or(name)
    };
    let name = view.name.clone();
    let view_id = s.model_mut().insert(Element::View3D(view));
    let warnings: Vec<_> = [
        (camera_roll(camera), "BCF camera roll is shown with the project's vertical up"),
        (
            exceptions.iter().any(|&id| crate::link::is_linked(id)) || !viewpoint.default_visibility && !federation.origins.is_empty(),
            "component visibility exceptions in linked models are not persisted in the view",
        ),
    ]
    .into_iter()
    .filter_map(|(show, message)| show.then_some(message))
    .collect();
    Ok(json!({"view":view_id, "name":name, "selected":selected, "unresolved":missing, "warnings":warnings}))
}

fn camera_roll(camera: &Camera) -> bool {
    let right = unit(cross(camera.direction, [0.0, 0.0, 1.0]));
    dot(unit(cross(right, camera.direction)), camera.up) < 0.999
}

fn model_view(camera: &Camera) -> Result<View3D, String> {
    let mut view = View3D::default_view();
    let [x, y, z] = mul(camera.direction, -1.0);
    view.azimuth = y.atan2(x).to_degrees();
    view.elevation = z.clamp(-1.0, 1.0).asin().to_degrees().clamp(-89.0, 89.0);
    let ahead = camera.height.unwrap_or(1000.0);
    let target = add(camera.eye, mul(camera.direction, ahead));
    if !point_ok(target) || dot(sub(target, camera.eye), sub(target, camera.eye)) < 1e-12 {
        return Err("BCF viewpoint lies outside the model's coordinate range".to_string());
    }
    if let Some(fov) = camera.vertical_fov {
        let aspect = camera.aspect_ratio.unwrap_or(4.0 / 3.0);
        let lens = (FILM / (2.0 * aspect * (0.5 * fov.to_radians()).tan())).clamp(MIN_LENS, MAX_LENS);
        view.perspective = Some(Perspective { lens, on: true });
        view.camera = Some(ViewCamera { eye: camera.eye, target });
    } else if let Some(height) = camera.height {
        view.parallel_frame = Some(crate::model::ParallelFrame { target, height });
    }
    Ok(view)
}
