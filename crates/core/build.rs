use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;

const BUILD_ID: &str = "BIMCRAFT_BUILD_ID";

fn main() -> Result<(), String> {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?;
    let root = Path::new(&manifest).join("../..");
    let out = std::env::var("OUT_DIR").map_err(|e| e.to_string())?;
    println!("cargo:rerun-if-env-changed={BUILD_ID}");
    let id = match git_id(&root) {
        Some(sha) => sha,
        None => match std::env::var(BUILD_ID) {
            Ok(id) if (1..=128).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)) => id,
            Err(std::env::VarError::NotPresent) => source_id(&root)?,
            _ => return Err(format!("{BUILD_ID} must be 1 to 128 ASCII letters, digits, hyphens, underscores or periods")),
        },
    };
    println!("cargo:rustc-env={BUILD_ID}={id}");
    bimcraft_i18n::catalog::compile(&root.join("translations/project"), &Path::new(&out).join("catalogs.rs"))
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok().map(|text| text.trim_end().to_owned())
}

fn git_id(root: &Path) -> Option<String> {
    // An archive extracted inside another repository still has its own source identity.
    let marker = root.join(".git");
    if marker.is_file() {
        watch(&marker);
    } else if !marker.is_dir() {
        return None;
    }
    // Ask Git for paths so linked worktrees track their own HEAD and the common store's refs.
    let paths = git(root, &["rev-parse", "--git-path", "HEAD", "--git-path", "packed-refs", "--git-path", "commondir"])?;
    for path in paths.lines().map(|p| root.join(p)) {
        if path.is_file() {
            watch(&path);
        }
        if let Some(dir) = path.parent() {
            let tables = dir.join("reftable/tables.list");
            if tables.is_file() {
                watch(&tables);
            }
        }
    }
    if let Some(name) = git(root, &["symbolic-ref", "--quiet", "HEAD"])
        && let Some(path) = git(root, &["rev-parse", "--git-path", &name])
    {
        let path = root.join(path);
        // A commit makes a packed branch loose again, so watch for the ref's creation too.
        if let Some(path) = path.ancestors().find(|p| p.exists()) {
            watch(path);
        }
    }
    let sha = git(root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    (matches!(sha.len(), 40 | 64) && sha.bytes().all(|c| c.is_ascii_hexdigit())).then_some(sha)
}

fn watch(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

/// A stable fingerprint of the inputs to the core when the source has no Git metadata.
fn source_id(root: &Path) -> Result<String, String> {
    let paths = [
        "Cargo.toml",
        "Cargo.lock",
        "assets",
        "crates/core/Cargo.toml",
        "crates/core/build.rs",
        "crates/core/assets",
        "crates/core/data",
        "crates/core/src",
        "crates/i18n/Cargo.toml",
        "crates/i18n/src",
        "translations/project",
    ];
    let mut hash = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58du128;
    for path in paths {
        watch(&root.join(path));
        hash_input(root, Path::new(path), &mut hash).map_err(|e| format!("build identity input {path}: {e}"))?;
    }
    Ok(format!("source-{hash:032x}"))
}

fn hash_input(root: &Path, relative: &Path, hash: &mut u128) -> std::io::Result<()> {
    let path = root.join(relative);
    let metadata = fs::symlink_metadata(&path)?;
    if metadata.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(&path)?.map(|e| e.map(|e| relative.join(e.file_name()))).collect::<Result<_, _>>()?;
        files.sort();
        for file in files {
            hash_input(root, &file, hash)?;
        }
    } else if metadata.is_file() {
        // Frame each file by the relative path and byte length. Use the same path separator on every host.
        let name = relative.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("/");
        hash_bytes(hash, &(name.len() as u64).to_le_bytes());
        hash_bytes(hash, name.as_bytes());
        hash_bytes(hash, &metadata.len().to_le_bytes());
        let mut reader = BufReader::new(fs::File::open(path)?);
        loop {
            let bytes = reader.fill_buf()?;
            if bytes.is_empty() {
                break;
            }
            hash_bytes(hash, bytes);
            let n = bytes.len();
            reader.consume(n);
        }
    }
    Ok(())
}

fn hash_bytes(hash: &mut u128, bytes: &[u8]) {
    // FNV-1a, a fixed source fingerprint independent of the compiler's default hasher.
    const PRIME: u128 = (1 << 88) + 0x13b;
    for &byte in bytes {
        *hash = (*hash ^ u128::from(byte)).wrapping_mul(PRIME);
    }
}
