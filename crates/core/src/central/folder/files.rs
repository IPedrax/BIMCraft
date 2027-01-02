//! Only a local replica imports from the user's disk. The authority receives
//! relative names and checks them again after script references are resolved.

use super::claim::inside;
use super::content::{ITEM_LIMIT, content_name_for_digest};
use super::{LocalShare, Share, hash, hex};
use crate::central::{Replica, folder::Folder};
use crate::engine::{Session, find, script_line};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

fn imports(command: &str) -> bool {
    matches!(command, "image" | "insert" | "import_mesh" | "import_cad" | "point_cloud" | "import_fill_patterns")
}

fn permitted(command: &str) -> bool {
    imports(command) || matches!(command, "link" | "reload" | "reload_from" | "reload_mesh" | "reload_cad" | "reload_image")
}

pub(in crate::central) fn names_by_stem(command: &str) -> bool {
    find(command).is_some_and(|c| matches!(c.id, "import_cad" | "point_cloud" | "image" | "import_mesh"))
}

fn paths(v: &Value) -> &[Value] {
    match v {
        Value::Array(values) => values,
        _ => std::slice::from_ref(v),
    }
}

fn invalid_path(name: &str) -> String {
    format!("on a central folder, use a relative path under files/ or links/ ({name})")
}

fn split_name(name: &str) -> Result<(&str, &str), String> {
    let bad = || invalid_path(name);
    let (area, rest) = name.split_once('/').ok_or_else(bad)?;
    if !matches!(area, "files" | "links") || rest.contains(['\\', ':', '\0']) || rest.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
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
    }
    Ok((area, rest))
}

fn verified_path(base: &Path, area: &str, rest: &str, name: &str, output: impl Write) -> Result<PathBuf, String> {
    let bad = || invalid_path(name);
    if base.canonicalize().ok().as_deref() != Some(base) {
        return Err(bad());
    }
    let mut target = base.join(rest);
    if area == "files" && target.is_dir() {
        target = inside(&target);
    }
    let path = target.canonicalize().map_err(|why| format!("cannot read {name} in the central folder: {why}"))?;
    if !path.starts_with(base) || !path.is_file() || (area == "files" && path != target) {
        return Err(bad());
    }
    if area == "files" {
        let digest = &rest[..64];
        let file = File::open(&path).map_err(|why| format!("cannot read {name} in the central folder: {why}"))?;
        if stream_digest(file, output).map_err(|why| format!("cannot verify {name}: {why}"))? != digest {
            return Err(format!("the central import {name} failed its SHA-256 check"));
        }
    }
    Ok(path)
}

fn stream_digest(input: File, mut output: impl Write) -> io::Result<String> {
    let too_large = || io::Error::other(format!("a central import needs a regular file of at most {} MiB", ITEM_LIMIT >> 20));
    let meta = input.metadata()?;
    if !meta.is_file() || meta.len() > ITEM_LIMIT {
        return Err(too_large());
    }
    let mut input = input.take(ITEM_LIMIT + 1);
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = [0; 16 * 1024];
    let mut copied = 0;
    loop {
        let n = match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        copied += n as u64;
        if copied > ITEM_LIMIT {
            return Err(too_large());
        }
        digest.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
    }
    Ok(hex(digest.finish().as_ref()))
}

/// Check policy and path syntax at admission. The command verifies bytes when it reads them.
pub(crate) fn check(id: &str, params: &Value) -> Result<(), String> {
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
                split_name(name)?;
            }
        }
    }
    Ok(())
}

pub(in crate::central) fn configure(session: &mut Session, root: &Path) {
    session.path = Some(root.join("project.bimc"));
    session.central_root = Some(root.to_path_buf());
}

/// Keep the bytes verified from the share alive while a path-based reader opens them.
/// A command can refer to the same digest several times, for example in a scan list.
#[derive(Default)]
pub(crate) struct ImportSources {
    copies: Option<Staging>,
}

impl ImportSources {
    pub(crate) fn source(&mut self, session: &Session, name: &str) -> Result<PathBuf, String> {
        let Some(root) = &session.central_root else { return Ok(PathBuf::from(name)) };
        let (area, rest) = split_name(name)?;
        if area == "links" {
            return verified_path(&root.join(area), area, rest, name, io::sink());
        }
        // The replica already owns this copy and keeps it for the life of the pending line.
        if let Some(staging) = &session.central_staging {
            let base = staging.join(area);
            match fs::symlink_metadata(base.join(rest)) {
                Ok(_) => return verified_path(&base, area, rest, name, io::sink()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("cannot read staged import {name}: {error}")),
            }
        }
        let copies = match &mut self.copies {
            Some(copies) => copies,
            None => self.copies.insert(Staging::new(root)?),
        };
        let path = copies.root.join(name);
        if !copies.names.contains(name) {
            let file = File::create_new(&path).map_err(|why| format!("cannot copy {name} for reading: {why}"))?;
            verified_path(&root.join(area), area, rest, name, file)?;
            copies.names.insert(name.into());
        }
        Ok(path)
    }
}

/// Staged digests live in an owner-only temporary directory and are available
/// for replay until the last pending reference is removed.
pub(in crate::central) struct Staging {
    _directory: tempfile::TempDir,
    root: PathBuf,
    names: BTreeSet<String>,
}

impl Staging {
    fn new(share: &Path) -> Result<Self, String> {
        let mut builder = tempfile::Builder::new();
        builder.prefix("bimcraft-imports-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let directory = builder.tempdir().map_err(|error| format!("cannot create private import staging: {error}"))?;
        let root = directory.path().canonicalize().map_err(|error| format!("cannot locate private import staging: {error}"))?;
        if root.starts_with(share) {
            return Err("private import staging needs a temporary directory outside the central folder".into());
        }
        fs::create_dir(root.join("files")).map_err(|error| format!("cannot prepare private import staging: {error}"))?;
        Ok(Self { _directory: directory, root, names: BTreeSet::new() })
    }

    fn add(&mut self, path: &Path) -> Result<String, String> {
        let ext = path.extension().and_then(|e| e.to_str()).ok_or("a central import needs a file extension")?;
        let meta = fs::metadata(path).map_err(|error| format!("cannot open the import: {error}"))?;
        if !meta.is_file() {
            return Err("a central import needs a regular file".into());
        }
        let file = File::open(path).map_err(|error| format!("cannot open the import: {error}"))?;
        let mut staged = tempfile::NamedTempFile::new_in(&self.root).map_err(|error| format!("cannot stage the import: {error}"))?;
        let digest = stream_digest(file, &mut staged).map_err(|error| format!("cannot stage the import: {error}"))?;
        let name = format!("files/{}", content_name_for_digest(&digest, ext)?);
        match staged.persist_noclobber(self.root.join(&name)) {
            Ok(_) => {}
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("cannot stage the import: {error}")),
        }
        self.names.insert(name.clone());
        Ok(name)
    }
}

fn relative(name: &str) -> bool {
    name.starts_with("files/") || name.starts_with("links/")
}

impl Replica {
    pub fn join_folder(folder: &Folder, author: &str) -> Result<Self, String> {
        let mut replica = Self::join(folder.central(), author);
        configure(&mut replica.session, &folder.share.canonical_root()?);
        Ok(replica)
    }

    fn stage_local(&mut self, path: &str) -> Result<String, String> {
        if relative(path) {
            return Ok(path.into());
        }
        if path.starts_with(['@', '$']) {
            return Err("imports on a central folder need a literal file path".into());
        }
        let staging = match &mut self.staging {
            Some(staging) => staging,
            slot => {
                let root = self.session.central_root.as_deref().ok_or("no central folder for the import")?;
                let staging = Staging::new(root)?;
                self.session.central_staging = Some(staging.root.clone());
                slot.insert(staging)
            }
        };
        staging.add(Path::new(path))
    }

    pub(in crate::central) fn stage_params(&mut self, id: &str, params: &mut Value, script: bool) -> Result<(), String> {
        let Some(command) = find(id) else { return Ok(()) };
        let id = command.id;
        if self.session.central_root.is_none()
            || !imports(id)
            || params.get("path").is_none_or(Value::is_null)
            || params.get("link") == Some(&Value::Bool(true))
        {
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
        if names_by_stem(id)
            && params.get("name").is_none_or(Value::is_null)
            && let Some(source) = paths(&params["path"]).first().and_then(Value::as_str).filter(|path| !relative(path))
            && let Some(stem) = Path::new(source).file_stem()
        {
            let mut name: String = stem.to_string_lossy().chars().take(crate::model::MAX_TEXT).collect();
            if script && name.starts_with(['@', '$']) {
                name.insert(0, name.as_bytes()[0] as char);
            }
            params["name"] = Value::String(name);
        }
        let mut copy = |path: &mut Value| -> Result<(), String> {
            let from = path.as_str().ok_or("a central import needs a file path")?;
            *path = Value::String(self.stage_local(from)?);
            Ok(())
        };
        match &mut params["path"] {
            Value::Array(paths) if id == "point_cloud" => paths.iter_mut().try_for_each(&mut copy),
            path => copy(path),
        }
    }

    pub(in crate::central) fn stage_script(&mut self, text: &str) -> Result<String, String> {
        let mut output = String::new();
        for (index, line) in text.lines().enumerate() {
            let at = |why: String| format!("line {}: {why}", index + 1);
            if let Some(l) = script_line(line).map_err(at)? {
                let mut params = if l.params.trim().is_empty() {
                    json!({})
                } else {
                    serde_json::from_str(l.params).map_err(|e| at(format!("bad JSON after {}: {e}", l.command)))?
                };
                self.stage_params(l.command, &mut params, true).map_err(at)?;
                if let Some(name) = l.name {
                    output.push_str(&format!("@{name} = "));
                }
                output.push_str(&format!("{} {}", l.command, params));
            }
            output.push('\n');
        }
        Ok(output)
    }

    pub(in crate::central) fn prune_staging(&mut self) {
        let Some(staging) = &mut self.staging else { return };
        let used: BTreeSet<&str> = self
            .lines
            .iter()
            .filter(|line| find(&line.command).is_some_and(|command| permitted(command.id)))
            .flat_map(|line| ["path", "from"].into_iter().filter_map(|key| line.params.get(key)))
            .flat_map(paths)
            .filter_map(Value::as_str)
            .collect();
        staging.names.retain(|name| {
            if used.contains(name.as_str()) {
                true
            } else {
                let _ = fs::remove_file(staging.root.join(name));
                false
            }
        });
        if staging.names.is_empty() {
            self.session.central_staging = None;
            self.staging = None;
        }
    }

    pub(in crate::central) fn publish_staging(&self, folder: &Folder) -> Result<(), String> {
        let Some(staging) = &self.staging else { return Ok(()) };
        let root = folder.share.canonical_root()?;
        if self.session.central_root.as_deref() != Some(root.as_path()) {
            return Err("pending imports belong to a different central folder".into());
        }
        let local = LocalShare::new(&staging.root);
        for name in &staging.names {
            let bytes = local.read(name, ITEM_LIMIT)?.ok_or_else(|| format!("missing staged import {name}"))?;
            let (area, rest) = split_name(name)?;
            if hash(&bytes) != rest[..64] {
                return Err(format!("the staged import {name} failed its SHA-256 check"));
            }
            if !folder.share.publish(folder.writer(), name, &bytes)? {
                verified_path(&root.join(area), area, rest, name, io::sink())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::content_name;
    use super::*;
    use crate::central::Batch;

    fn pattern(name: &str) -> String {
        format!("*{name}, shared\n45, 0,0, 0,3.175\n")
    }

    fn path_for(bytes: &[u8], extension: &str) -> String {
        format!("files/{}", content_name(bytes, extension).unwrap())
    }

    fn empty_files(root: &Path) -> bool {
        fs::read_dir(root.join("files")).unwrap().next().is_none()
    }

    #[test]
    fn path_readers_consume_the_verified_bytes_even_if_the_share_changes() {
        let share = tempfile::tempdir().unwrap();
        let root = share.path().canonicalize().unwrap();
        fs::create_dir(root.join("files")).unwrap();
        let mut session = Session::new();
        configure(&mut session, &root);
        let data = pattern("Verified Hatch");
        let name = path_for(data.as_bytes(), "pat");
        let target = root.join(&name);
        fs::write(&target, &data).unwrap();
        let mut sources = ImportSources::default();
        let path = sources.source(&session, &name).unwrap();
        fs::write(&target, pattern("Unverified Hatch")).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), data);
        assert_eq!(sources.source(&session, &name).unwrap(), path);
        drop(sources);
        assert!(!path.exists());
        assert!(ImportSources::default().source(&session, &name).unwrap_err().contains("SHA-256"));
    }

    #[test]
    fn imports_are_replayed_from_immutable_content_with_no_machine_path_in_the_log() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let input = other.path().join("floor.PAT");
        let pattern = pattern("Shared Diagonal");
        let bytes = pattern.as_bytes();
        fs::write(&input, bytes).unwrap();
        let mut folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        let script = format!("import_fill_patterns {}", json!({"path": input}));
        replica.script(&script).unwrap();
        let name = path_for(bytes, "pat");
        assert!(replica.pending().contains(&name));
        assert!(!replica.pending().contains("floor.PAT"));
        let target = root.path().join(&name);
        assert!(!target.exists());
        let staging = replica.session.central_staging.clone().unwrap();
        assert_eq!(fs::read(staging.join(&name)).unwrap(), bytes);
        let mut other_replica = Replica::join_folder(&folder, "other author").unwrap();
        assert!(other_replica.run("import_fill_patterns", &json!({"path": name})).is_err());
        fs::remove_file(input).unwrap();
        replica.push_to(&mut folder).unwrap().unwrap();
        let target = inside(&target);
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert!(!staging.exists());
        let record = fs::read_to_string(root.path().join(super::super::log(1)).join("entry.json")).unwrap();
        assert!(!record.contains("floor.PAT"));
        let reopened = Folder::open_at(root.path()).unwrap();
        assert!(reopened.central().head().fill_patterns.contains_key("Shared Diagonal"));
        fs::write(&target, b"wrong bytes").unwrap();
        assert!(replica.script(&format!("import_fill_patterns {}", json!({"path": name}))).unwrap_err().contains("SHA-256"));
    }

    #[test]
    fn failed_and_refused_work_cleans_up_its_local_imports() {
        let root = tempfile::tempdir().unwrap();
        let input_dir = tempfile::tempdir().unwrap();
        let folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        let bad = input_dir.path().join("bad.dxf");
        fs::write(&bad, b"not a DXF").unwrap();
        assert!(replica.run("import_cad", &json!({"path": bad})).is_err());
        assert!(replica.run("import_cad", &json!({"path": bad, "save": "links/escape.dxf"})).is_err());
        assert!(empty_files(root.path()));
        assert!(replica.staging.is_none());

        let valid = input_dir.path().join("valid.pat");
        fs::write(&valid, pattern("Private Hatch")).unwrap();
        let first = format!("import_fill_patterns {}", json!({"path": valid}));
        for later in ["save {\"path\":\"links/project.bimc\"}", "move {\"ids\":[999999999],\"by\":[1,2]}"] {
            assert!(replica.script(&format!("{first}\n{later}")).is_err());
            assert!(empty_files(root.path()));
            assert!(replica.staging.is_none());
            assert!(replica.pending().is_empty());
            assert!(!replica.model().fill_patterns.contains_key("Private Hatch"));
        }
    }

    #[test]
    fn pending_imports_survive_pull_and_undo_until_discarded() {
        let root = tempfile::tempdir().unwrap();
        let input_dir = tempfile::tempdir().unwrap();
        let mut folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        let add = |replica: &mut Replica, name: &str| {
            let path = input_dir.path().join(format!("{name}.pat"));
            let bytes = pattern(name);
            fs::write(&path, &bytes).unwrap();
            replica.run("import_fill_patterns", &json!({"path": path})).unwrap();
            fs::remove_file(path).unwrap();
            path_for(bytes.as_bytes(), "pat")
        };
        let first = add(&mut replica, "First Hatch");
        let second = add(&mut replica, "Second Hatch");
        let staging = replica.session.central_staging.clone().unwrap();
        assert!(staging.join(&first).is_file() && staging.join(&second).is_file());
        folder.submit("peer", 0, Batch::Commands(vec![("wall".into(), json!({"points":[[0,0],[3000,0]]}))])).unwrap().unwrap();
        assert_eq!(replica.pull_from(&mut folder).unwrap().len(), 1);
        assert!(replica.model().fill_patterns.contains_key("Second Hatch"));
        replica.undo_pending().unwrap();
        assert!(replica.model().fill_patterns.contains_key("First Hatch"));
        assert!(!replica.model().fill_patterns.contains_key("Second Hatch"));
        assert!(staging.join(first).is_file());
        assert!(!staging.join(second).exists());
        assert!(empty_files(root.path()));
        replica.discard(folder.central());
        assert!(!replica.model().fill_patterns.contains_key("First Hatch"));
        assert!(replica.pending().is_empty());
        assert!(!staging.exists());
        assert!(empty_files(root.path()));
    }

    #[test]
    fn dry_run_uses_the_same_private_and_published_inputs() {
        let root = tempfile::tempdir().unwrap();
        let input_dir = tempfile::tempdir().unwrap();
        let folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        let bytes = pattern("Preview Hatch");
        let input = input_dir.path().join("preview.pat");
        fs::write(&input, &bytes).unwrap();
        let first = format!("import_fill_patterns {}", json!({"path": input}));
        let preview = replica.script_dry_run(&folder, &first).unwrap();
        assert_eq!(preview["other_changes"], true);
        assert!(!replica.model().fill_patterns.contains_key("Preview Hatch"));
        assert!(replica.pending().is_empty());
        assert!(replica.staging.is_none());
        assert!(empty_files(root.path()));

        let name = path_for(bytes.as_bytes(), "pat");
        let second = format!("import_fill_patterns {}", json!({"path": name}));
        fs::write(root.path().join(&name), b"wrong bytes").unwrap();
        assert!(replica.script_dry_run(&folder, &second).unwrap_err().contains("SHA-256"));
        fs::write(root.path().join("links/preview.pat"), &bytes).unwrap();
        let linked = "import_fill_patterns {\"path\":\"links/preview.pat\"}";
        assert_eq!(replica.script_dry_run(&folder, linked).unwrap(), preview);
        fs::write(root.path().join(&name), bytes).unwrap();
        assert_eq!(replica.script_dry_run(&folder, &second).unwrap(), preview);
        assert!(replica.script_dry_run(&folder, "link {\"path\":\"links/../project.bimc\"}").is_err());
    }

    #[test]
    fn import_size_limit_matches_shared_content() {
        let root = tempfile::tempdir().unwrap();
        let input_dir = tempfile::tempdir().unwrap();
        let folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        let input = input_dir.path().join("too-large.pts");
        File::create(&input).unwrap().set_len(ITEM_LIMIT + 1).unwrap();
        assert!(replica.run("point_cloud", &json!({"path": input})).unwrap_err().contains("256 MiB"));
        let name = path_for(b"", "pts");
        File::create(root.path().join(&name)).unwrap().set_len(ITEM_LIMIT + 1).unwrap();
        assert!(replica.run("point_cloud", &json!({"path": name})).unwrap_err().contains("256 MiB"));
        assert!(replica.staging.is_none());
        assert!(replica.pending().is_empty());
    }

    #[test]
    fn staged_imports_keep_their_default_names_after_push() {
        let root = tempfile::tempdir().unwrap();
        let input_dir = tempfile::tempdir().unwrap();
        let mut folder = Folder::create_at(root.path(), (*Session::new().model).clone()).unwrap();
        let mut replica = Replica::join_folder(&folder, "author").unwrap();
        let wall = replica.run("wall", &json!({"points":[[0,0],[3000,0]]})).unwrap();
        let scan_name = wall["ids"][0].as_u64().unwrap().to_string();
        let scan_file = format!("{scan_name}.pts");
        let mut pixmap = tiny_skia::Pixmap::new(4, 4).unwrap();
        pixmap.fill(tiny_skia::Color::WHITE);
        let png = pixmap.encode_png().unwrap();
        let imports: [(&str, &str, &[u8]); 4] = [
            ("import_cad", "survey-plan.dxf", b"0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n10\n0\nENDSEC\n0\nEOF\n"),
            ("point_cloud", &scan_file, b"3\n0 0 0\n1 0 0\n0 1 1\n"),
            ("image", "@overlay.png", &png),
            ("import_mesh", "test-mesh.obj", b"v 0 0 0\nv 1 0 0\nv 0 1 1\nf 1 2 3\n"),
        ];
        let text: String = imports
            .iter()
            .map(|(command, name, bytes)| {
                let path = input_dir.path().join(name);
                fs::write(&path, bytes).unwrap();
                format!("{command} {}\n", json!({"path": path}))
            })
            .collect();
        let results = replica.script(&text).unwrap();
        let picture = results[2]["picture"].as_str().unwrap();
        let assert_names = |model: &crate::model::Model| {
            assert!(model.cads.contains_key("survey-plan"));
            assert!(model.clouds.contains_key(&scan_name));
            assert_eq!(model.images[picture].name(), "@overlay.png");
            assert!(model.families.contains_key("test-mesh"));
        };
        assert_names(replica.model());
        assert!(!replica.pending().contains(input_dir.path().to_str().unwrap()));
        assert!(empty_files(root.path()));
        drop(input_dir);
        replica.push_to(&mut folder).unwrap().unwrap();
        assert_names(&folder.central().head());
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
        let raw = fs::read_to_string(root.path().join(super::super::log(1)).join("entry.json")).unwrap();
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
