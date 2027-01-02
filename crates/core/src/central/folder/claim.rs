//! How writers settle which of them gets a name in a central folder.

use super::local::{file_error, sync_parent};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

/// Milliseconds to wait before each new attempt at a rename that an open file may be holding up.
pub(super) const RENAME_PAUSES: [u64; 5] = [10, 20, 40, 80, 160];

/// The folder records this as its layout number, so that all its writers claim names the same way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Claim {
    /// Layout 1: link the finished file to its name. Needs a filesystem with hard links.
    HardLink,
    /// Layout 2: rename a folder that holds the finished file. A rename never replaces a folder with something in it,
    /// with or without hard links.
    #[default]
    Folder,
}

impl Claim {
    pub(super) fn of(layout: u32) -> Option<Self> {
        match layout {
            1 => Some(Self::HardLink),
            2 => Some(Self::Folder),
            _ => None,
        }
    }

    pub(super) fn layout(self) -> u32 {
        match self {
            Self::HardLink => 1,
            Self::Folder => 2,
        }
    }
}

/// The file in the folder that claims `name`. It keeps the extension, so that a snapshot still opens as a project.
pub(super) fn inside(name: &Path) -> PathBuf {
    name.join("entry").with_extension(name.extension().unwrap_or_default())
}

/// Write, sync and close the claim on `name` under a name of the writer's own.
pub(super) fn stage(writer: &str, staging: &Path, name: &Path, bytes: &[u8]) -> Result<tempfile::TempDir, String> {
    let mut builder = tempfile::Builder::new();
    let prefix = format!("{writer}-");
    builder.prefix(&prefix);
    // The shared group reads entries, subject to the directory's default ACL or the process umask.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o770));
    }
    let staged = builder.tempdir_in(staging).map_err(|e| file_error(staging, e))?;
    let path = staged.path().join(inside(name).file_name().unwrap_or_default());
    shared_file().open(&path).and_then(|file| write_synced(file, bytes)).map_err(|e| file_error(&path, e))?;
    sync_folder(staged.path()).map_err(|e| file_error(staged.path(), e))?;
    Ok(staged)
}

/// Whether the staged folder got the name. False can also mean that an earlier, lost reply was a success, so the caller
/// has to read the entry.
pub(super) fn take(staged: tempfile::TempDir, target: &Path) -> Result<bool, String> {
    let won = rename_folder(staged.path(), target).map_err(|e| file_error(target, e))?;
    if won {
        let _ = staged.keep();
        sync_renamed(target)?;
    }
    Ok(won)
}

/// Rename a folder with something in it to a name that nothing has.
pub(super) fn rename_folder(from: &Path, to: &Path) -> io::Result<bool> {
    // A rename does replace an empty folder. One can be left by a program that took the entry away.
    if exists(to)? {
        return Ok(false);
    }
    let mut pauses = RENAME_PAUSES.iter();
    loop {
        let Err(error) = fs::rename(from, to) else { return Ok(true) };
        if lost(&error, to)? {
            return Ok(false);
        }
        match pauses.next() {
            Some(pause) if held_open(&error) => thread::sleep(Duration::from_millis(*pause)),
            _ => return Err(error),
        }
    }
}

/// Make a rename survive a power cut. Linux puts the place of a renamed folder's contents on a FAT disk only when the
/// folder itself is synced. Until then only its name is there, and the entry cannot be read after the cut.
pub(super) fn sync_renamed(folder: &Path) -> Result<(), String> {
    sync_folder(folder).map_err(|e| file_error(folder, e))?;
    sync_parent(folder)
}

/// Whether a rename was refused because another writer has the name.
fn lost(refusal: &io::Error, to: &Path) -> io::Result<bool> {
    if matches!(refusal.kind(), ErrorKind::AlreadyExists | ErrorKind::DirectoryNotEmpty) {
        return Ok(true);
    }
    // Samba answers "access denied" while someone reads the winning entry, so look whether there is one.
    look_again(to);
    exists(to)
}

/// Opening a folder makes an NFS or SMB client check it with the server. Until then the client can go on answering that
/// a name in it is missing, for 30 seconds over NFS.
pub(super) fn look_again(path: &Path) {
    if let Some(parent) = path.parent()
        && let Ok(mut entries) = fs::read_dir(parent)
    {
        let _ = entries.next();
    }
}

fn exists(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether a rename may have been refused only because a program, such as a virus scanner, has one of the files open.
/// Windows does this on every disk, and a file server does it to clients of any system.
pub(super) fn held_open(error: &io::Error) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    error.kind() == ErrorKind::PermissionDenied || (cfg!(windows) && error.raw_os_error() == Some(SHARING_VIOLATION))
}

/// Create a new file for the shared group, subject to the directory's default ACL or the process umask.
pub(super) fn shared_file() -> fs::OpenOptions {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o660);
    }
    options
}

fn write_synced(mut file: File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    sync_file(&file)
}

pub(super) fn sync_file(file: &File) -> io::Result<()> {
    let synced = file.sync_all();
    // Rust asks macOS to flush the drive itself, which macOS cannot do over SMB. A plain sync reaches the server.
    #[cfg(target_os = "macos")]
    if synced.as_ref().is_err_and(not_supported) {
        return rustix::fs::fsync(file).map_err(io::Error::from);
    }
    synced
}

/// Some filesystems cannot sync a folder. Their entries are as safe as the filesystem makes them.
pub(super) fn sync_folder(_path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    match File::open(_path).and_then(|folder| sync_file(&folder)) {
        Err(e) if e.kind() == ErrorKind::InvalidInput || not_supported(&e) => {}
        result => return result,
    }
    Ok(())
}

#[cfg(unix)]
fn not_supported(error: &io::Error) -> bool {
    // Rust 1.95 has no kind for this error of macOS. Elsewhere it is the same as EOPNOTSUPP.
    #[cfg(target_os = "macos")]
    if error.raw_os_error() == Some(rustix::io::Errno::NOTSUP.raw_os_error()) {
        return true;
    }
    error.kind() == ErrorKind::Unsupported
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staged(root: &Path, bytes: &[u8]) -> tempfile::TempDir {
        stage("writer-a", root, Path::new("log/1.json"), bytes).unwrap()
    }

    #[test]
    fn a_claimed_name_keeps_the_extension_of_its_file() {
        assert_eq!(inside(Path::new("snapshots/1.bimc")), Path::new("snapshots/1.bimc/entry.bimc"));
        assert_eq!(inside(Path::new("log/1.json")), Path::new("log/1.json/entry.json"));
        assert_eq!(inside(Path::new("probe")), Path::new("probe/entry"));
    }

    #[test]
    fn a_name_goes_to_one_writer_even_while_its_entry_is_read() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("1.json");
        assert!(take(staged(root.path(), b"first"), &target).unwrap());
        let reader = File::open(target.join("entry.json")).unwrap();
        // Past the check that the name is free, as when the winner came a moment later.
        let late = staged(root.path(), b"second");
        assert!(fs::rename(late.path(), &target).is_err());
        assert!(!take(late, &target).unwrap());
        drop(reader);
        assert_eq!(fs::read(target.join("entry.json")).unwrap(), b"first");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1, "the loser leaves nothing staged");
    }

    #[test]
    fn a_refusal_means_a_lost_race_only_if_something_has_the_name() {
        let root = tempfile::tempdir().unwrap();
        let refusal = io::Error::from(ErrorKind::PermissionDenied);
        assert!(lost(&refusal, root.path()).unwrap());
        assert!(!lost(&refusal, &root.path().join("free")).unwrap());
        assert!(lost(&ErrorKind::DirectoryNotEmpty.into(), &root.path().join("not seen yet")).unwrap());
    }

    #[test]
    fn a_folder_whose_entry_was_taken_away_is_not_a_free_name() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("1.json");
        fs::create_dir(&target).unwrap();
        assert!(!take(staged(root.path(), b"entry"), &target).unwrap());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
    }

    #[test]
    fn a_claim_waits_for_a_program_that_reads_the_staged_entry() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("1.json");
        let staged = staged(root.path(), b"entry");
        let scanner = File::open(staged.path().join("entry.json")).unwrap();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(50));
                drop(scanner);
            });
            assert!(take(staged, &target).unwrap());
        });
        assert_eq!(fs::read(target.join("entry.json")).unwrap(), b"entry");
    }

    #[test]
    fn a_refusal_of_access_is_worth_another_try() {
        assert!(held_open(&ErrorKind::PermissionDenied.into()));
        assert!(!held_open(&ErrorKind::NotFound.into()));
        #[cfg(windows)]
        for (code, again) in [(5, true), (32, true), (3, false)] {
            assert_eq!(held_open(&io::Error::from_raw_os_error(code)), again, "{code}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_claim_lets_in_everyone_the_umask_does() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let usual = root.path().join("usual");
        fs::create_dir(&usual).unwrap();
        let staged = staged(root.path(), b"entry");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o770;
        assert_eq!(mode(staged.path()), mode(&usual));
        assert_eq!(mode(&staged.path().join("entry.json")), mode(&usual) & 0o660);
    }
}
