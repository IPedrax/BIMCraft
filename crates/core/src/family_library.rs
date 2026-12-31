//! The family library: a folder of family files (`.bimf`) that comes with BIMCraft, in subfolders, none of them part of a
//! project until it is inserted. Here: where the folder is, what's in it, a picture of a file's family without loading it,
//! and the materials a family file brings with it ([the area](../../../docs/areas/family-library.md)).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::commands;
use crate::family::Family;
use crate::model::{Material, Model};

/// The library's own folder in a package or a checkout: `library/families`.
pub const FOLDER: [&str; 2] = ["library", "families"];
/// Names a folder to read instead of the one that came with BIMCraft.
pub const VARIABLE: &str = "BIMCRAFT_FAMILY_LIBRARY";
/// How deep its subfolders go, how many files are listed, and how large one may be, bytes.
const MAX_DEPTH: usize = 6;
pub const MAX_ENTRIES: usize = 5000;
const MAX_FILE: u64 = 32 << 20;
/// The most materials one family file brings.
const MAX_MATERIALS: usize = 200;

/// A family file of the library.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// Its folder under the library's, its parts joined by `/`; empty at the top.
    pub folder: String,
    pub path: PathBuf,
    pub category: String,
    /// Its types' names, in the order a list shows them.
    pub types: Vec<String>,
}

impl Entry {
    /// Whether it is in `folder` or a folder of its; every one is in the library's own, "".
    pub fn within(&self, folder: &str) -> bool {
        folder.is_empty() || self.folder.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }

    /// Whether its name, folder or types hold every word of `query`, in any case.
    pub fn matches(&self, query: &str) -> bool {
        let held = format!("{} {} {}", self.name, self.folder, self.types.join(" ")).to_lowercase();
        query.to_lowercase().split_whitespace().all(|word| held.contains(word))
    }
}

/// The library's folder: the one [`VARIABLE`] names, else the first there is of those a package puts beside the program
/// (Windows, the portable zip and macOS's command-line tool), under `share` (Linux), in an application's Resources (macOS),
/// or in the checkout a build runs from.
pub fn folder() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os(VARIABLE).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(named)).filter(|p| p.is_dir());
    }
    let program = std::env::current_exe().ok()?;
    let program = program.canonicalize().unwrap_or(program);
    beside(program.parent()?)
}

/// The library of a program that is in `dir`.
fn beside(dir: &Path) -> Option<PathBuf> {
    let under = |base: &Path| FOLDER.iter().fold(base.to_path_buf(), |p, part| p.join(part));
    let mut places = vec![under(dir)];
    if let Some(up) = dir.parent() {
        places.push(under(&up.join("share").join("bimcraft")));
        places.push(under(&up.join("Resources")));
    }
    // A build's own: target/release and target/debug/deps, in the checkout.
    places.extend(dir.ancestors().skip(1).take(4).filter(|a| a.join("Cargo.toml").is_file()).map(under));
    places.into_iter().find(|p| p.is_dir())
}

/// The family files under `root`, by folder and then name. A file that isn't a family is left out.
pub fn list(root: &Path) -> Vec<Entry> {
    let mut out = Vec::new();
    walk(root, "", 0, &mut out);
    out.sort_by(|a, b| (&a.folder, a.name.to_lowercase(), &a.path).cmp(&(&b.folder, b.name.to_lowercase(), &b.path)));
    out
}

fn walk(dir: &Path, folder: &str, depth: usize, out: &mut Vec<Entry>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut inside: Vec<_> = read.flatten().collect();
    inside.sort_by_key(std::fs::DirEntry::file_name);
    for e in inside {
        if out.len() >= MAX_ENTRIES {
            return;
        }
        let path = e.path();
        let Ok(kind) = e.file_type() else { continue };
        // A linked folder isn't followed, so a loop of links ends.
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                let name = e.file_name().to_string_lossy().into_owned();
                let sub = if folder.is_empty() { name } else { format!("{folder}/{name}") };
                walk(&path, &sub, depth + 1, out);
            }
        } else if crate::files::is_family(&path)
            && let Some(entry) = read_entry(&path, folder)
        {
            out.push(entry);
        }
    }
}

fn read_entry(path: &Path, folder: &str) -> Option<Entry> {
    /// What the list says of a family; the rest is skipped as it's read.
    #[derive(serde::Deserialize)]
    struct Head {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        category: Option<String>,
        #[serde(default)]
        types: BTreeMap<String, serde::de::IgnoredAny>,
    }
    if std::fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    let head: Head = serde_json::from_reader(std::io::BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    Some(Entry {
        name: head.name.filter(|n| !n.trim().is_empty()).unwrap_or(stem),
        folder: folder.to_string(),
        path: path.to_path_buf(),
        category: head.category.unwrap_or_else(|| "furniture".into()),
        types: head.types.into_keys().collect(),
    })
}

/// The materials a family file's `fields` bring, taken out of them: what the family is made of, as it was drawn. One this
/// version can't read is left out, and the pictures of a texture aren't kept in a family file, so neither is their texture.
pub fn take_materials(fields: &mut Map<String, Value>) -> BTreeMap<String, Material> {
    let Some(Value::Object(held)) = fields.remove("materials") else { return BTreeMap::new() };
    held.into_iter()
        .take(MAX_MATERIALS)
        .filter(|(name, _)| !name.trim().is_empty() && name.len() <= crate::model::MAX_TEXT)
        .filter_map(|(name, v)| {
            let mut m: Material = serde_json::from_value(v).ok()?;
            m.texture = m.texture.filter(|t| t.image.is_empty());
            (m.cut_image, m.surface_image) = (None, None);
            // Fill patterns are the project's own, by name.
            (m.cut_pattern, m.surface_pattern, m.cut_background, m.surface_background) = (None, None, None, None);
            Some((name, m))
        })
        .collect()
}

/// Whether the code of a form of `family`, or of a family nested in it, names material `name`, as a string of its own.
fn code_names(family: &Family, name: &str) -> bool {
    let (one, other) = (format!("\"{name}\""), format!("`{name}`"));
    family.forms.iter().any(|f| f.code.contains(&one) || f.code.contains(&other))
        || family.nested.iter().any(|n| code_names(&n.family, name))
}

/// Those of `materials` that `family` is made of (by its parameters, its forms or their code) and `m` has none of the name,
/// put in its library. What the project has under a name stays as it is.
pub fn bring_materials(m: &mut Model, family: &str, materials: &BTreeMap<String, Material>) {
    let Some(f) = m.families.get(family) else { return };
    let named = f.materials();
    let wanted: Vec<String> = materials.keys().filter(|n| named.contains(&n.as_str()) || code_names(f, n)).cloned().collect();
    for name in wanted {
        if !m.materials.contains_key(&name)
            && let Some(made) = materials.get(&name)
        {
            m.materials.insert(name, made.clone());
        }
    }
}

/// How a family's picture looks at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Plan,
    Front,
    Round,
}

impl Side {
    /// `render`'s `mode`.
    pub fn mode(self) -> &'static str {
        match self {
            Side::Plan => "plan",
            Side::Front => "elevation",
            Side::Round => "3d",
        }
    }
}

/// A picture of the family in the file at `path`, of its type `type_name` (none, its first), `width` by `height` px of
/// RGBA, row by row: the family alone, filling it. No project is touched by it; it may take tens of milliseconds, so a
/// front end asks for it off its own thread.
pub fn picture(path: &Path, type_name: Option<&str>, side: Side, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut p = serde_json::json!({"file": path.to_string_lossy(), "mode": side.mode(), "bare": true, "width": width, "height": height});
    if let Some(t) = type_name {
        p["type"] = serde_json::json!(t);
    }
    let png = commands::family_png(&p)?;
    let pm = tiny_skia::Pixmap::decode_png(&png).map_err(|e| e.to_string())?;
    if (pm.width(), pm.height()) != (width, height) {
        return Err(format!("the picture is {} x {}, not {width} x {height}", pm.width(), pm.height()));
    }
    Ok(pm.take())
}
