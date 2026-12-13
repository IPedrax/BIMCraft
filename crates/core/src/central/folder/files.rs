//! Only a local replica imports from the user's disk. The authority receives
//! relative names and checks them again after script references are resolved.

use super::{LocalShare, Share, content_name, hash};
use crate::central::{Replica, folder::Folder};
use crate::engine::{Session, find, script_line};
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

const MAX_IMPORT: u64 = 1 << 30;

fn imports(command: &str) -> bool {
    matches!(command, "image" | "insert" | "import_mesh" | "import_cad" | "point_cloud" | "import_fill_patterns")
}

fn permitted(command: &str) -> bool {
    imports(command) || matches!(command, "link" | "reload" | "reload_from" | "reload_mesh" | "reload_cad" | "reload_image")
}

fn paths(v: &Value) -> &[Value] {
    match v {
        Value::Array(values) => values,
        _ => std::slice::from_ref(v),
    }
}

/// Keep user-supplied link paths portable and published imports immutable.
pub(crate) fn resolve(root: &Path, name: &str) -> Result<PathBuf, String> {
    let bad = || format!("on a central folder, use a relative path under files/ or links/ ({name})");
    let (area, rest) = name.split_once('/').ok_or_else(bad)?;
    if !matches!(area, "files" | "links")
        || rest.is_empty()
        || rest.contains(['\\', ':'])
        || !Path::new(rest).components().all(|c| matches!(c, Component::Normal(_)))
    {
        return Err(bad());
    }
    let base = root.join(area);
    if base.canonicalize().ok().as_ref() != Some(&base) {
        return Err(bad());
    }
    let path = base.join(rest).canonicalize().map_err(|why| format!("cannot read {name} in the central folder: {why}"))?;
    if !path.starts_with(&base) || !path.is_file() {
        return Err(bad());
    }
    if area == "files" {
        let (digest, ext) = rest.split_once('.').ok_or_else(bad)?;
        if digest.len() != 64
            || !digest.bytes().all(|v| v.is_ascii_hexdigit())
            || ext.is_empty()
            || !ext.bytes().all(|v| v.is_ascii_alphanumeric())
        {
            return Err(bad());
        }
        let bytes = LocalShare::new(root).read(name, MAX_IMPORT)?.ok_or_else(bad)?;
        if hash(&bytes) != digest {
            return Err(format!("the central import {name} failed its SHA-256 check"));
        }
    }
    Ok(path)
}

pub(crate) fn check(root: &Path, id: &str, params: &Value) -> Result<(), String> {
    let given = |k: &str| params.get(k).is_some_and(|v| !v.is_null());
    if !permitted(id) || given("save") || given("file") || params.pointer("/texture/path").is_some() {
        return Err(format!("the session is on a central folder and cannot run this file command: {id}"));
    }
    if id == "point_cloud" && params.get("index") != Some(&Value::Bool(false)) && given("path") {
        return Err("a central folder imports scan data without writing an external index".into());
    }
    for key in ["path", "from"] {
        if given(key) {
            for path in paths(&params[key]) {
                let name = path.as_str().ok_or("a central file path must be a string")?;
                resolve(root, name)?;
            }
        }
    }
    Ok(())
}

pub(in crate::central) fn configure(session: &mut Session, root: &Path) {
    session.path = Some(root.join("project.bimc"));
    session.central_root = Some(root.to_path_buf());
}

/// Commands which normally read from the current working directory use the
/// project directory on a folder. Other sessions keep their original behavior.
pub(crate) fn source(session: &Session, name: &str) -> Result<PathBuf, String> {
    if let Some(root) = &session.central_root { resolve(root, name) } else { Ok(PathBuf::from(name)) }
}

fn stage(share: &LocalShare, writer: &str, path: &str) -> Result<String, String> {
    if path.starts_with("files/") || path.starts_with("links/") {
        return Ok(path.into());
    }
    if path.starts_with(['@', '$']) {
        return Err("imports on a central folder need a literal file path".into());
    }
    let ext = Path::new(path).extension().and_then(|e| e.to_str()).ok_or("a central import needs a file extension")?;
    let file = std::fs::File::open(path).map_err(|e| format!("cannot open the import: {e}"))?;
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_IMPORT {
        return Err("a central import needs a regular file of at most 1 GiB".into());
    }
    let budget = crate::memory::Budget::start(meta.len(), 2)?.unwrap_or_else(crate::memory::Budget::none);
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(meta.len() as usize).map_err(|_| "not enough memory for the central import")?;
    file.take(MAX_IMPORT + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_IMPORT {
        return Err("the import grew beyond the 1 GiB limit".into());
    }
    budget.check()?;
    let name = format!("files/{}", content_name(&bytes, ext)?);
    if !share.publish(writer, &name, &bytes)? && share.read(&name, MAX_IMPORT)?.as_ref() != Some(&bytes) {
        return Err(format!("the existing content for {name} does not match the import"));
    }
    Ok(name)
}

impl Replica {
    pub fn join_folder(folder: &Folder, author: &str) -> Result<Self, String> {
        let mut replica = Self::join(folder.central(), author);
        configure(&mut replica.session, &folder.share.canonical_root()?);
        replica.writer = Some(folder.writer().into());
        Ok(replica)
    }

    pub(in crate::central) fn stage_params(&self, id: &str, params: &mut Value) -> Result<(), String> {
        let (Some(root), Some(writer), Some(command)) = (&self.session.central_root, &self.writer, find(id)) else { return Ok(()) };
        let id = command.id;
        if !imports(id) || params.get("path").is_none_or(Value::is_null) || params.get("link") == Some(&Value::Bool(true)) {
            return Ok(());
        }
        if params.get("save").is_some_and(|v| !v.is_null()) || params.get("file").is_some_and(|v| !v.is_null()) {
            return Err("a central import cannot also write a local file".into());
        }
        if id == "point_cloud" {
            if params.get("index") == Some(&Value::Bool(true)) {
                return Err("a central folder cannot create an external scan index".into());
            }
            params["index"] = json!(false);
        }
        let share = LocalShare::new(root);
        let mut copy = |path: &mut Value| -> Result<(), String> {
            let from = path.as_str().ok_or("a central import needs a file path")?;
            *path = Value::String(stage(&share, writer, from)?);
            Ok(())
        };
        match &mut params["path"] {
            Value::Array(paths) if id == "point_cloud" => paths.iter_mut().try_for_each(&mut copy),
            path => copy(path),
        }
    }

    pub(in crate::central) fn stage_script(&self, text: &str) -> Result<String, String> {
        let mut output = String::new();
        for (index, line) in text.lines().enumerate() {
            let at = |why: String| format!("line {}: {why}", index + 1);
            if let Some(l) = script_line(line).map_err(at)? {
                let mut params = if l.params.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str(l.params).map_err(|e| at(format!("bad JSON after {}: {e}", l.command)))?
                };
                self.stage_params(l.command, &mut params).map_err(at)?;
                if let Some(name) = l.name {
                    output.push_str(&format!("@{name} = "));
                }
                output.push_str(&format!("{} {}", l.command, params));
            }
            output.push('\n');
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn imports_are_replayed_from_immutable_content_with_no_machine_path_in_the_log() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let input = other.path().join("floor.PAT");
        let bytes = b"*Shared Diagonal, shared\n45, 0,0, 0,3.175\n";
        fs::write(&input, bytes).unwrap();
        let mut folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        let script = format!("import_fill_patterns {}", json!({"path": input}));
        replica.script(&script).unwrap();
        let name = format!("files/{}", content_name(bytes, "pat").unwrap());
        assert!(replica.pending().contains(&name));
        assert!(!replica.pending().contains("floor.PAT"));
        let target = root.path().join(name);
        assert_eq!(fs::read(&target).unwrap(), bytes);
        fs::remove_file(input).unwrap();
        replica.push_to(&mut folder).unwrap().unwrap();
        let record = fs::read_to_string(root.path().join(super::super::log(1))).unwrap();
        assert!(!record.contains("floor.PAT"));
        let reopened = Folder::open_at(root.path()).unwrap();
        assert!(reopened.central().head().fill_patterns.contains_key("Shared Diagonal"));
        fs::write(&target, b"wrong bytes").unwrap();
        assert!(
            replica
                .script(&format!("import_fill_patterns {}", json!({"path":format!("files/{}",content_name(bytes,"pat").unwrap())})))
                .is_err()
        );
    }

    #[test]
    fn a_link_replays_its_recorded_model_even_if_the_source_moves() {
        let root = tempfile::tempdir().unwrap();
        let mut folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let name = "links/frame.bimc";
        let target = root.path().join(name);
        let mut frame = Session::new();
        frame.execute("wall", &json!({"points":[[0,0],[2400,0]]})).unwrap();
        fs::write(&target, super::super::snapshot::encode(&frame.model).unwrap()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        assert!(replica.run("link", &json!({"path":target})).is_err());
        assert!(replica.run("link", &json!({"path":"links/../HEAD"})).is_err());
        replica.run("link", &json!({"path":name})).unwrap();
        replica.push_to(&mut folder).unwrap().unwrap();
        let raw = fs::read_to_string(root.path().join(super::super::log(1))).unwrap();
        assert!(raw.contains("files/"));
        fs::remove_file(&target).unwrap();
        let reopened = Folder::open_at(root.path()).unwrap();
        assert_eq!(reopened.central().head().loaded[name], frame.model);
        assert_eq!(reopened.central().head(), folder.central().head());
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_escape_through_another_directory_or_a_symlink() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let out = other.path().join("private.bimc");
        fs::write(&out, super::super::snapshot::encode(&Session::new().model).unwrap()).unwrap();
        symlink(&out, root.path().join("links/shortcut.bimc")).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        assert!(replica.run("link", &json!({"path":"links/shortcut.bimc"})).is_err());
        assert!(replica.run("save", &json!({"path":"links/saved.bimc"})).is_err());
        assert!(replica.run("point_cloud", &json!({"path":"links/scan.pts","index":true})).is_err());
        assert!(!root.path().join("links/saved.bimc").exists());
        assert!(replica.pending().is_empty());
    }
}
