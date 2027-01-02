//! File operations for a central folder on a local disk or a mounted file share.

use super::claim::{self, Claim, held_open};
use super::{PublishError, Share};
use crate::memory::Budget;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::thread;
use std::time::{Duration, Instant};

const PROBE_ROUNDS: u64 = 24;
const PROBE_VISIBILITY: Duration = Duration::from_secs(2);
const PROBE_INTERVAL: Duration = Duration::from_millis(20);
const MAX_REPORTED_STAGING: usize = 1024;
const INITIAL_LAYOUT: [&str; 5] = ["log", "tmp", "live", "files", "links"];

/// A central folder reached through standard filesystem operations.
#[derive(Clone, Debug)]
pub struct LocalShare {
    root: PathBuf,
    claim: Claim,
}

impl super::Folder<LocalShare> {
    /// Build and probe privately, then publish the version-zero snapshot and its companion together.
    pub fn initialize_at(path: &Path, model: crate::model::Model) -> Result<Self, String> {
        let created = match fs::create_dir(path) {
            Ok(()) => true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
            Err(e) => return Err(file_error(path, e)),
        };
        let result = Self::initialize_in(path, model);
        if created && result.is_err() {
            let _ = fs::remove_dir(path);
        }
        result
    }

    fn initialize_in(path: &Path, model: crate::model::Model) -> Result<Self, String> {
        let root = root_directory(path)?;
        for name in ["HEAD", "snapshots"] {
            let part = root.join(name);
            match fs::symlink_metadata(&part) {
                Ok(_) => return Err(format!("the central folder already contains {name}")),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(file_error(&part, e)),
            }
        }
        let mut has_tmp = false;
        for name in INITIAL_LAYOUT {
            let dir = root.join(name);
            match check_directory(&dir) {
                Ok(()) => {
                    if name == "log" {
                        for entry in fs::read_dir(&dir).map_err(|e| file_error(&dir, e))? {
                            if !hidden(&entry.map_err(|e| file_error(&dir, e))?.file_name()) {
                                return Err("the central folder already contains log entries".into());
                            }
                        }
                    }
                    has_tmp |= name == "tmp";
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(file_error(&dir, e)),
            }
        }

        let staging = tempfile::Builder::new().prefix(".initialize-").tempdir_in(&root).map_err(|e| file_error(&root, e))?;
        let mut folder = Self::create_at(staging.path(), model)?;
        if has_tmp {
            // A pre-existing tmp may have different permissions or be on another filesystem.
            let probe = Path::new("probe");
            let staged = claim::stage(folder.writer(), &root.join("tmp"), probe, b"central initialization probe")?;
            if !claim::take(staged, &staging.path().join(probe))? {
                return Err(format!("{}: cannot rename a folder out of tmp", root.display()));
            }
        }

        // Every creator publishes a nonempty directory. A losing rename cannot replace it.
        let snapshots = root.join("snapshots");
        if !claim::rename_folder(&staging.path().join("snapshots"), &snapshots).map_err(|e| file_error(&snapshots, e))? {
            return Err("the central folder already contains snapshots".into());
        }
        claim::sync_renamed(&snapshots).map_err(|e| format!("version zero is published, but may not survive a power cut: {e}"))?;
        // An opener can finish preparing the layout if initialization stops after publication.
        prepare_layout(&root).map_err(|e| format!("version zero is published. Retry central_open to complete the layout: {e}"))?;
        folder.share = LocalShare::new(&root);
        folder.hint();
        let _ = remove_folder(&staging.keep());
        Ok(folder)
    }
}

impl LocalShare {
    /// Point to an existing folder. Joining and publishing are separate operations.
    pub fn new(root: &Path) -> Self {
        Self::claiming(root, Claim::default())
    }

    fn claiming(root: &Path, claim: Claim) -> Self {
        Self { root: root.to_path_buf(), claim }
    }

    pub(super) fn canonical_root(&self) -> Result<PathBuf, String> {
        root_directory(&self.root)
    }

    /// Probe publication, prepare the layout, and clear what this writer itself left staged.
    pub fn join(&self, writer: &str) -> Result<(), String> {
        validate_writer(writer)?;
        let root = root_directory(&self.root)?;
        probe_claim(&root, self.claim)?;
        ensure_directory(&root.join("snapshots"))?;
        prepare_layout(&root)?;
        let staging = root.join("tmp");
        for entry in fs::read_dir(&staging).map_err(|e| file_error(&staging, e))? {
            let entry = entry.map_err(|e| file_error(&staging, e))?;
            let name = entry.file_name();
            // The final hyphen separates the writer from tempfile's alphanumeric suffix. A writer whose ID
            // begins with this writer's ID still owns different files.
            let own = name
                .to_str()
                .and_then(|n| n.rsplit_once('-'))
                .is_some_and(|(owner, nonce)| owner == writer && !nonce.is_empty() && nonce.bytes().all(|b| b.is_ascii_alphanumeric()));
            if own && let Some(kind) = staging_entry_kind(&entry)?.filter(|kind| kind.is_file() || kind.is_dir()) {
                let path = entry.path();
                match if kind.is_dir() { remove_folder(&path) } else { fs::remove_file(&path) } {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(file_error(&path, e)),
                }
            }
        }
        Ok(())
    }

    fn read_bounded(&self, name: &str, limit: u64, heartbeat: bool) -> Result<Option<Vec<u8>>, String> {
        let name = relative(name)?;
        let root = root_directory(&self.root)?;
        let disk_path = match locate(&root, name) {
            Ok(path) => path,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(file_error(&root.join(name), e)),
        };
        let file = match File::open(&disk_path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(file_error(&disk_path, e)),
        };
        let metadata = file.metadata().map_err(|e| file_error(&disk_path, e))?;
        if !metadata.is_file() {
            return Err(format!("{} is not a regular file", disk_path.display()));
        }
        let too_large = || format!("{} exceeds the {limit}-byte read limit", disk_path.display());
        let size = metadata.len();
        if size > limit {
            return if heartbeat { Ok(Some(Vec::new())) } else { Err(too_large()) };
        }
        let capacity = usize::try_from(size).map_err(|_| too_large())?;
        let budget = Budget::start(size, 2)?.unwrap_or_else(Budget::none);
        let mut data = Vec::new();
        let allocation_error = |_| format!("not enough memory to read {}", disk_path.display());
        data.try_reserve_exact(capacity).map_err(allocation_error)?;
        let mut reader = file.take(limit.saturating_add(1));
        let mut chunk = [0; 64 * 1024];
        loop {
            let count = match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(file_error(&disk_path, e)),
            };
            if (data.len() as u64).saturating_add(count as u64) > limit {
                return if heartbeat { Ok(Some(Vec::new())) } else { Err(too_large()) };
            }
            data.try_reserve(count).map_err(allocation_error)?;
            data.extend_from_slice(&chunk[..count]);
            budget.check()?;
        }
        Ok(Some(data))
    }
}

impl Share for LocalShare {
    fn project_root(&self) -> Result<Option<PathBuf>, String> {
        self.canonical_root().map(Some)
    }

    fn adopt(&mut self, claim: Claim) {
        self.claim = claim;
    }

    fn prepare(&self, writer: &str) -> Result<(), String> {
        self.join(writer)
    }

    fn read(&self, name: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        self.read_bounded(name, limit, false)
    }

    fn read_heartbeat(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        self.read_bounded(name, super::SMALL, true)
    }

    fn publish(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<bool, String> {
        self.publish_entry(writer, name, bytes).map_err(|error| match error {
            PublishError::Before(message) | PublishError::Uncertain(message) => message,
        })
    }

    fn publish_entry(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<bool, PublishError> {
        if self.claim == Claim::Folder {
            validate_writer(writer).map_err(PublishError::Before)?;
            let (root, path, target) = self.target(name).map_err(PublishError::Before)?;
            match locate(&root, path) {
                Ok(_) => return claim::sync_renamed(&target).map(|()| false).map_err(PublishError::Before),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(PublishError::Before(file_error(&target, e))),
            }
            let staged = claim::stage(writer, &staging(&root).map_err(PublishError::Before)?, path, bytes).map_err(PublishError::Before)?;
            let won = claim::take(staged, &target).map_err(PublishError::Uncertain)?;
            if !won {
                wait_seen(&target);
                self.make_durable(name).map_err(PublishError::Uncertain)?;
            }
            return Ok(won);
        }
        let (staged, target) = self.stage(writer, name, bytes).map_err(PublishError::Before)?;
        // The server itself settles who gets a linked name. Samba answers a rename that may not replace in two steps, so
        // writers on two machines can both be told they won. The staged name goes when it drops.
        match fs::hard_link(&staged, &target) {
            Ok(()) => {
                sync_parent(&target).map_err(PublishError::Uncertain)?;
                Ok(true)
            }
            // Even AlreadyExists can be ambiguous if the server lost the reply. The caller checks the entry's nonce.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => sync_parent(&target).map(|()| false).map_err(PublishError::Uncertain),
            Err(e) => Err(PublishError::Uncertain(link_error(&target, e))),
        }
    }

    fn replace(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        let (staged, target) = self.stage(writer, name, bytes)?;
        persist(staged, &target).map_err(|e| file_error(&target, e))?;
        sync_parent(&target)
    }

    fn look_again(&self, name: &str) {
        if let Ok((_, _, target)) = self.target(name) {
            claim::look_again(&target);
        }
    }

    fn make_durable(&self, name: &str) -> Result<(), String> {
        let (root, name, target) = self.target(name)?;
        claim::look_again(&target);
        locate(&root, name).map_err(|e| file_error(&target, e))?;
        if self.claim == Claim::Folder { claim::sync_renamed(&target) } else { sync_parent(&target) }
    }
}

/// Replace a file. Windows refuses while anyone reads it, and a Linux client of Samba answers that the file is missing.
/// Readers of these files let go at once.
fn persist(mut staged: tempfile::TempPath, target: &Path) -> io::Result<()> {
    let mut pauses = claim::RENAME_PAUSES.iter();
    loop {
        let Err(refused) = staged.persist(target) else { return Ok(()) };
        match pauses.next() {
            Some(pause) if held_open(&refused.error) || refused.error.kind() == ErrorKind::NotFound => {
                thread::sleep(Duration::from_millis(*pause))
            }
            _ => return Err(refused.error),
        }
        staged = refused.path;
    }
}

/// Delete a folder with everything in it. Over SMB a Mac can find it not empty at the end, so try again.
fn remove_folder(path: &Path) -> io::Result<()> {
    let mut pauses = claim::RENAME_PAUSES.iter();
    loop {
        let Err(error) = fs::remove_dir_all(path) else { return Ok(()) };
        match pauses.next() {
            Some(pause) if error.kind() == ErrorKind::DirectoryNotEmpty => thread::sleep(Duration::from_millis(*pause)),
            _ => return Err(error),
        }
    }
}

fn link_error(target: &Path, error: io::Error) -> String {
    // A filesystem without hard links answers EPERM on Unix and "incorrect function" or "not supported" on Windows.
    // Samba turns that into a plain refusal of access, so the message has to name both causes.
    let refused = matches!(error.kind(), ErrorKind::PermissionDenied | ErrorKind::Unsupported)
        || (cfg!(windows) && matches!(error.raw_os_error(), Some(1 | 50)));
    let message = file_error(target, error);
    if refused { format!("{message}. A central folder needs write access and a filesystem with hard links") } else { message }
}

/// An SMB client can go on answering for a second that the entry it has just lost to is missing.
fn wait_seen(target: &Path) {
    let started = Instant::now();
    while fs::symlink_metadata(target).is_err_and(|e| e.kind() == ErrorKind::NotFound) && started.elapsed() < PROBE_VISIBILITY {
        claim::look_again(target);
        thread::sleep(PROBE_INTERVAL);
    }
}

pub(super) fn sync_parent(target: &Path) -> Result<(), String> {
    target.parent().map_or(Ok(()), |parent| claim::sync_folder(parent).map_err(|e| file_error(parent, e)))
}

impl LocalShare {
    fn target<'a>(&self, name: &'a str) -> Result<(PathBuf, &'a Path, PathBuf), String> {
        let name = relative(name)?;
        let root = root_directory(&self.root)?;
        let target = root.join(name);
        check_parent(&root, name).map_err(|e| file_error(&target, e))?;
        Ok((root, name, target))
    }

    fn stage(&self, writer: &str, name: &str, bytes: &[u8]) -> Result<(tempfile::TempPath, PathBuf), String> {
        validate_writer(writer)?;
        let (root, _, target) = self.target(name)?;
        match check_file(&target) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(file_error(&target, e)),
            _ => Ok((stage_file(writer, &staging(&root)?, bytes)?, target)),
        }
    }
}

fn staging(root: &Path) -> Result<PathBuf, String> {
    let staging = root.join("tmp");
    check_directory(&staging).map_err(|e| file_error(&staging, e))?;
    Ok(staging)
}

/// Write and close a staged file. An open handle would keep other programs out of the entry once it has its final name.
fn stage_file(writer: &str, staging: &Path, bytes: &[u8]) -> Result<tempfile::TempPath, String> {
    // Opened here because tempfile marks its own files temporary on Windows, which a link would pass on to the entry.
    let mut staged = tempfile::Builder::new()
        .prefix(&format!("{writer}-"))
        .make_in(staging, |path| claim::shared_file().open(path))
        .map_err(|e| file_error(staging, e))?;
    staged.write_all(bytes).and_then(|()| claim::sync_file(staged.as_file())).map_err(|e| file_error(staged.path(), e))?;
    Ok(staged.into_temp_path())
}

/// Test a mounted folder using two handles that race to publish unique entries. Return up to 1024 paths relative to `tmp/`
/// for what writers have staged and the probe directories that are still there after this probe has cleaned up.
pub fn probe(root: &Path) -> Result<Vec<String>, String> {
    probe_claim(root, super::recorded_claim(&LocalShare::new(root))?.unwrap_or_default())
}

fn probe_claim(root: &Path, claim: Claim) -> Result<Vec<String>, String> {
    let root = root_directory(root)?;
    let staging = root.join("tmp");
    ensure_directory(&staging)?;
    let probes = staging.join("probe");
    ensure_directory(&probes)?;
    let sandbox = tempfile::Builder::new().prefix("race-").tempdir_in(&probes).map_err(|e| file_error(&probes, e))?;
    for subdir in ["tmp", "log"] {
        ensure_directory(&sandbox.path().join(subdir))?;
    }
    let a = LocalShare::claiming(sandbox.path(), claim);
    let b = a.clone();
    for round in 0..PROBE_ROUNDS {
        probe_race(&a, &b, round)?;
    }
    match remove_folder(&sandbox.keep()) {
        // The trials have passed, and what stays is among the leftovers.
        Err(e) if e.kind() != ErrorKind::DirectoryNotEmpty => return Err(file_error(&probes, e)),
        _ => {}
    }

    let mut leftovers = Vec::new();
    for entry in fs::read_dir(&probes).map_err(|e| file_error(&probes, e))? {
        let entry = entry.map_err(|e| file_error(&probes, e))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("race-") && staging_entry_kind(&entry)?.is_some_and(|kind| kind.is_dir()) {
            leftovers.push(format!("probe/{name}"));
            if leftovers.len() >= MAX_REPORTED_STAGING {
                break;
            }
        }
    }
    if leftovers.len() < MAX_REPORTED_STAGING {
        for entry in fs::read_dir(&staging).map_err(|e| file_error(&staging, e))? {
            let entry = entry.map_err(|e| file_error(&staging, e))?;
            let name = entry.file_name();
            if name != "probe" && !hidden(&name) && staging_entry_kind(&entry)?.is_some_and(|kind| kind.is_file() || kind.is_dir()) {
                leftovers.push(name.to_string_lossy().into_owned());
                if leftovers.len() >= MAX_REPORTED_STAGING {
                    break;
                }
            }
        }
    }
    leftovers.sort_unstable();
    Ok(leftovers)
}

fn probe_race(a: &LocalShare, b: &LocalShare, round: u64) -> Result<(), String> {
    let name = format!("log/{round:020}.json");
    let left = b"first writer's complete entry";
    let right = b"second writer's complete entry";
    let limit = left.len().max(right.len()) as u64;
    for share in [a, b] {
        // Warm a negative lookup as a reader may already have looked for the next log entry.
        if share.read(&name, limit)?.is_some() {
            return Err(format!("central folder probe: trial {round} already has an entry"));
        }
    }
    let barrier = Barrier::new(2);
    let (a_won, b_won) = thread::scope(|scope| {
        let other = thread::Builder::new()
            .spawn_scoped(scope, || {
                barrier.wait();
                a.publish("first", &name, left)
            })
            .map_err(|e| format!("central folder probe could not start a second writer: {e}"))?;
        barrier.wait();
        let b_won = b.publish("second", &name, right);
        let a_won = other.join().map_err(|_| "central folder probe writer did not finish".to_string())?;
        Ok::<_, String>((a_won?, b_won?))
    })?;
    let winner: &[u8] = match (a_won, b_won) {
        (true, false) => left,
        (false, true) => right,
        _ => {
            let winners = u8::from(a_won) + u8::from(b_won);
            return Err(format!("central folder probe: trial {round} must have exactly one winner, got {winners}"));
        }
    };
    let started = Instant::now();
    for share in [a, b] {
        loop {
            match share.read(&name, limit)? {
                Some(contents) if contents == winner => break,
                Some(_) => return Err(format!("central folder probe: trial {round} did not retain the winning entry")),
                None if started.elapsed() < PROBE_VISIBILITY => {
                    share.look_again(&name);
                    thread::sleep(PROBE_INTERVAL);
                }
                None => return Err(format!("central folder probe: trial {round} winner was still not visible after {PROBE_VISIBILITY:?}")),
            }
        }
    }
    Ok(())
}

pub(super) fn validate_writer(writer: &str) -> Result<(), String> {
    if writer.len() <= 64 && valid_component(writer) && !writer.contains('.') {
        Ok(())
    } else {
        Err("invalid writer ID for a central folder".into())
    }
}

fn valid_component(part: &str) -> bool {
    if part.is_empty()
        || part.len() > 255
        || part.starts_with('.')
        || part.ends_with('.')
        || !part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return false;
    }
    // Reserve device names on every platform so a share can be opened from Windows as well.
    let stem = part.split('.').next().unwrap_or_default().as_bytes();
    ![b"CON", b"PRN", b"AUX", b"NUL"].iter().any(|name| stem.eq_ignore_ascii_case(*name))
        && !matches!(stem, [a, b, c, digit]
            if digit.is_ascii_digit() && ([*a, *b, *c].eq_ignore_ascii_case(b"COM") || [*a, *b, *c].eq_ignore_ascii_case(b"LPT")))
}

fn relative(name: &str) -> Result<&Path, String> {
    if name.len() <= 1024 && name.split('/').all(valid_component) {
        Ok(Path::new(name))
    } else {
        Err("invalid relative file name for a central folder".into())
    }
}

pub(super) fn file_error(path: &Path, error: io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// Finder and macOS itself leave such files next to others on a share.
fn hidden(name: &std::ffi::OsStr) -> bool {
    name.to_string_lossy().starts_with('.')
}

fn staging_entry_kind(entry: &fs::DirEntry) -> Result<Option<fs::FileType>, String> {
    match entry.file_type() {
        Ok(kind) => Ok(Some(kind)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(file_error(&entry.path(), e)),
    }
}

fn root_directory(path: &Path) -> Result<PathBuf, String> {
    let root = fs::canonicalize(path).map_err(|e| file_error(path, e))?;
    check_directory(&root).map_err(|e| file_error(&root, e))?;
    Ok(root)
}

fn ensure_directory(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => check_directory(path).map_err(|e| file_error(path, e)),
        Err(e) => Err(file_error(path, e)),
    }
}

/// Entries are only as safe as the folders they are in.
fn prepare_layout(root: &Path) -> Result<(), String> {
    INITIAL_LAYOUT.iter().try_for_each(|name| ensure_directory(&root.join(name)))?;
    claim::sync_folder(root).map_err(|e| file_error(root, e))
}

fn check_parent(root: &Path, name: &Path) -> io::Result<()> {
    let mut dir = root.to_path_buf();
    if let Some(parent) = name.parent() {
        for part in parent.components() {
            dir.push(part.as_os_str());
            check_directory(&dir)?;
        }
    }
    Ok(())
}

fn check_directory(path: &Path) -> io::Result<()> {
    // Rust treats Windows junctions as symlinks. Non-redirecting reparse points retain their file type.
    let m = fs::symlink_metadata(path)?;
    if m.is_dir() { Ok(()) } else { Err(io::Error::other("expected a directory without filesystem links")) }
}

fn check_file(path: &Path) -> io::Result<()> {
    regular(&fs::symlink_metadata(path)?)
}

fn regular(m: &fs::Metadata) -> io::Result<()> {
    if m.is_file() { Ok(()) } else { Err(io::Error::other("expected a regular file without filesystem links")) }
}

/// The file behind a name: the file itself, or the one in the folder that claims the name.
fn locate(root: &Path, name: &Path) -> io::Result<PathBuf> {
    check_parent(root, name)?;
    let path = root.join(name);
    let m = fs::symlink_metadata(&path)?;
    if !m.is_dir() {
        return regular(&m).map(|()| path);
    }
    let path = claim::inside(&path);
    match check_file(&path) {
        Ok(()) => Ok(path),
        // A claim appears together with its file, so this name is not free.
        Err(e) if e.kind() == ErrorKind::NotFound => Err(io::Error::other("this name is taken, but its file is missing")),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::central::folder::Folder;
    use crate::model::Model;

    #[test]
    fn initialization_recovers_an_empty_log_and_preserves_existing_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        fs::create_dir(path.join("log")).unwrap();
        fs::create_dir(path.join("tmp")).unwrap();
        let existing = path.join("tmp/other-writer-staging");
        fs::write(&existing, b"other writer").unwrap();

        // What Finder leaves in a folder does not count as an entry.
        fs::write(path.join("log/.DS_Store"), b"finder").unwrap();
        let log_entry = path.join("log/00000000000000000001.json");
        fs::write(&log_entry, b"existing log").unwrap();
        assert!(Folder::initialize_at(path, Model::new("New")).is_err());
        assert_eq!(fs::read(&log_entry).unwrap(), b"existing log");
        assert!(!path.join("snapshots").exists());
        fs::remove_file(log_entry).unwrap();

        let initialized = Folder::initialize_at(path, Model::new("Recovered")).unwrap();
        assert_eq!(initialized.version(), 0);
        assert_eq!(Folder::open_at(path).unwrap().central().head().name, "Recovered");
        assert_eq!(fs::read(existing).unwrap(), b"other writer");
        assert!(Folder::initialize_at(path, Model::new("Replacement")).is_err());
        assert_eq!(Folder::open_at(path).unwrap().central().head().name, "Recovered");
        assert!(!fs::read_dir(path).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".initialize-")));
    }

    #[test]
    fn racing_initializers_publish_only_one_project() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        let start = Barrier::new(2);
        let (first, second) = thread::scope(|scope| {
            let first = scope.spawn(|| {
                start.wait();
                Folder::initialize_at(path, Model::new("First"))
            });
            start.wait();
            let second = Folder::initialize_at(path, Model::new("Second"));
            (first.join().unwrap(), second)
        });
        let winner = match (first, second) {
            (Ok(_), Err(_)) => "First",
            (Err(_), Ok(_)) => "Second",
            _ => panic!("expected one successful initializer"),
        };
        let reopened = Folder::open_at(path).unwrap();
        assert_eq!(reopened.central().head().name, winner);
        assert!(!fs::read_dir(path).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".initialize-")));
    }

    #[test]
    fn initialization_removes_a_new_destination_after_private_preparation_fails() {
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().join("share");
        let mut model = Model::new("Invalid");
        model.format += 1;

        assert!(Folder::initialize_at(&path, model).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn open_completes_the_layout_after_version_zero_is_published() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        let staging = tempfile::tempdir_in(path).unwrap();
        Folder::create_at(staging.path(), Model::new("Published")).unwrap();
        fs::rename(staging.path().join("snapshots"), path.join("snapshots")).unwrap();
        staging.close().unwrap();

        let opened = Folder::open_at(path).unwrap();
        assert_eq!(opened.version(), 0);
        assert_eq!(opened.central().head().name, "Published");
        for name in INITIAL_LAYOUT {
            assert!(path.join(name).is_dir());
        }
    }

    #[cfg(unix)]
    #[test]
    fn initialization_probes_existing_tmp_before_publishing() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        let tmp = path.join("tmp");
        fs::create_dir_all(tmp.join("probe")).unwrap();
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o500)).unwrap();
        if tempfile::NamedTempFile::new_in(&tmp).is_ok() {
            // Privileged processes can bypass the directory mode.
            return;
        }

        let result = Folder::initialize_at(path, Model::new("Unpublishable"));
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read_dir(path).unwrap().count(), 1);
        assert_eq!(fs::read_dir(tmp).unwrap().count(), 1);
    }

    #[test]
    fn local_share_validates_paths_and_does_not_create_its_root() {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("share");
        let share = LocalShare::new(&root);
        assert!(!root.exists());
        assert!(share.join("writer-a").is_err());
        assert!(matches!(share.publish_entry("writer-a", "HEAD", b"entry"), Err(PublishError::Before(_))));
        assert!(!root.exists());

        fs::create_dir(&root).unwrap();
        for name in ["../escape", "log/../HEAD", "/HEAD", "log\\entry", "log//entry", "C:escape", "nul.json", "HEAD."] {
            assert!(share.read(name, 10).is_err(), "read {name}");
            assert!(share.publish("writer-a", name, b"entry").is_err(), "publish {name}");
            assert!(share.replace("writer-a", name, b"hint").is_err(), "replace {name}");
        }
        for writer in ["", ".", "../writer", "writer/other", "writer.1", "COM1"] {
            assert!(share.join(writer).is_err(), "join {writer}");
            assert!(share.publish(writer, "HEAD", b"entry").is_err(), "publish {writer}");
        }
        assert!(!root.join("tmp").exists());
        assert!(!parent.path().join("escape").exists());
    }

    #[test]
    fn local_share_publishes_once_and_reads_within_the_limit() {
        let root = tempfile::tempdir().unwrap();
        for dir in ["tmp", "log"] {
            fs::create_dir(root.path().join(dir)).unwrap();
        }
        let share = LocalShare::new(root.path());
        let entry = "log/00000000000000000001.json";
        assert_eq!(share.read(entry, 20).unwrap(), None);
        assert!(share.publish("writer-a", entry, b"first").unwrap());
        assert!(!share.publish("writer-b", entry, b"second").unwrap());
        assert_eq!(share.read(entry, 5).unwrap(), Some(b"first".to_vec()));
        assert!(share.read(entry, 4).is_err());
        assert!(fs::read_dir(root.path().join("tmp")).unwrap().next().is_none());

        share.replace("writer-a", "HEAD", b"one").unwrap();
        share.replace("writer-a", "HEAD", b"two").unwrap();
        assert_eq!(share.read("HEAD", 3).unwrap(), Some(b"two".to_vec()));
    }

    #[test]
    fn local_share_probe_reports_staging_and_prepare_cleans_only_its_writer() {
        let root = tempfile::tempdir().unwrap();
        let staging = root.path().join("tmp");
        let abandoned = staging.join("probe/race-abandoned");
        fs::create_dir_all(&abandoned).unwrap();
        fs::write(abandoned.join("entry"), b"abandoned probe").unwrap();
        fs::write(staging.join("writer-a-own"), b"own").unwrap();
        fs::create_dir(staging.join("writer-a-claim")).unwrap();
        fs::write(staging.join("writer-a-claim/entry.json"), b"own").unwrap();
        fs::write(staging.join("._writer-a-claim"), b"macOS").unwrap();
        fs::write(staging.join("writer-a-other-mine"), b"other").unwrap();
        let report = probe(root.path()).unwrap();
        assert_eq!(report, ["probe/race-abandoned", "writer-a-claim", "writer-a-other-mine", "writer-a-own"]);
        assert!(staging.join("writer-a-own").exists());
        assert_eq!(fs::read(abandoned.join("entry")).unwrap(), b"abandoned probe");
        let share = LocalShare::new(root.path());
        share.prepare("writer-a").unwrap();
        assert!(!staging.join("writer-a-own").exists() && !staging.join("writer-a-claim").exists());
        assert_eq!(fs::read(staging.join("writer-a-other-mine")).unwrap(), b"other");
        assert_eq!(fs::read(abandoned.join("entry")).unwrap(), b"abandoned probe");
        assert_eq!(staging.join("probe").read_dir().unwrap().count(), 1);
        for dir in ["log", "snapshots", "live"] {
            assert!(root.path().join(dir).is_dir());
        }
    }

    #[cfg(unix)]
    #[test]
    fn local_share_refuses_links_in_share_paths() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("tmp")).unwrap();
        fs::write(outside.path().join("entry"), b"outside").unwrap();
        symlink(outside.path(), root.path().join("log")).unwrap();
        symlink(outside.path().join("entry"), root.path().join("HEAD")).unwrap();
        let share = LocalShare::new(root.path());
        assert!(share.read("log/entry", 10).is_err());
        assert!(share.read("HEAD", 10).is_err());
        assert!(share.replace("writer-a", "log/entry", b"hint").is_err());
        assert!(share.replace("writer-a", "HEAD", b"hint").is_err());
        assert!(share.publish("writer-a", "log/new", b"entry").is_err());
        assert!(!outside.path().join("new").exists());
        assert_eq!(fs::read(outside.path().join("entry")).unwrap(), b"outside");
    }

    #[test]
    fn a_published_entry_is_an_ordinary_file_and_leaves_nothing_staged() {
        for (claim, file) in [(Claim::HardLink, "log/1.json"), (Claim::Folder, "log/1.json/entry.json")] {
            let temp = tempfile::tempdir().unwrap();
            let share = LocalShare::claiming(temp.path(), claim);
            share.join("writer-a").unwrap();
            assert!(share.publish("writer-a", "log/1.json", b"first").unwrap());
            // Someone reading the entry must not turn a lost race into an error.
            let reader = File::open(temp.path().join(file)).unwrap();
            assert!(!share.publish("writer-a", "log/1.json", b"second").unwrap());
            drop(reader);
            assert_eq!(share.read("log/1.json", 10).unwrap().unwrap(), b"first");
            let staged: Vec<_> = fs::read_dir(temp.path().join("tmp")).unwrap().map(|e| e.unwrap().file_name()).collect();
            assert_eq!(staged, ["probe"]);
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const TEMPORARY: u32 = 0x100;
                assert_eq!(fs::metadata(temp.path().join(file)).unwrap().file_attributes() & TEMPORARY, 0);
            }
        }
    }

    #[test]
    fn a_claim_whose_file_is_gone_is_an_error_and_not_a_free_name() {
        let temp = tempfile::tempdir().unwrap();
        let share = LocalShare::new(temp.path());
        share.join("writer-a").unwrap();
        assert!(share.publish("writer-a", "log/1.json", b"first").unwrap());
        fs::remove_file(temp.path().join("log/1.json/entry.json")).unwrap();
        assert!(share.read("log/1.json", 10).unwrap_err().contains("its file is missing"));
        // Nothing was published, so this is not the unknown outcome of a lost reply.
        assert!(matches!(share.publish_entry("writer-b", "log/1.json", b"second"), Err(PublishError::Before(_))));
        assert!(share.make_durable("log/1.json").is_err());
    }

    #[test]
    fn an_entry_that_is_gone_does_not_survive_a_power_cut() {
        for claim in [Claim::HardLink, Claim::Folder] {
            let temp = tempfile::tempdir().unwrap();
            let share = LocalShare::claiming(temp.path(), claim);
            share.join("writer-a").unwrap();
            assert!(share.publish("writer-a", "log/1.json", b"entry").unwrap());
            share.make_durable("log/1.json").unwrap();
            assert!(share.make_durable("log/2.json").is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_still_fills_up_is_deleted_by_a_later_try() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let start = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                fs::write(folder.join("first"), b"early").unwrap();
                start.wait();
                let started = Instant::now();
                for n in 0.. {
                    if started.elapsed() > Duration::from_millis(50) || fs::write(folder.join(format!("{n}")), b"late").is_err() {
                        break;
                    }
                }
            });
            start.wait();
            remove_folder(&folder).unwrap();
        });
        assert!(!folder.exists());
    }

    #[test]
    fn a_heartbeat_is_replaced_once_its_reader_lets_go() {
        let temp = tempfile::tempdir().unwrap();
        let share = LocalShare::new(temp.path());
        share.join("writer-a").unwrap();
        share.replace("writer-a", "live/writer-a.json", b"one").unwrap();
        let reader = File::open(temp.path().join("live/writer-a.json")).unwrap();
        let start = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                thread::sleep(Duration::from_millis(50));
                drop(reader);
            });
            start.wait();
            share.replace("writer-a", "live/writer-a.json", b"two").unwrap();
        });
        assert_eq!(share.read("live/writer-a.json", 10).unwrap().unwrap(), b"two");
    }

    #[test]
    fn a_staged_file_is_closed_before_it_is_published() {
        let temp = tempfile::tempdir().unwrap();
        let staged = stage_file("writer-a", temp.path(), b"entry").unwrap();
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Refuses to share the file with a writer, as backup and antivirus programs do.
            options.share_mode(1);
        }
        let mut bytes = Vec::new();
        options.open(&staged).unwrap().read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"entry");
    }

    #[test]
    fn a_refused_link_says_what_the_folder_needs() {
        let target = Path::new("log/entry");
        let mut refusals = vec![io::Error::from(ErrorKind::PermissionDenied), ErrorKind::Unsupported.into()];
        // EPERM on Unix, "incorrect function" on Windows.
        refusals.push(io::Error::from_raw_os_error(1));
        for refusal in refusals {
            assert!(link_error(target, refusal).ends_with("a filesystem with hard links"));
        }
        assert!(!link_error(target, ErrorKind::NotFound.into()).contains("hard links"));
    }
}
