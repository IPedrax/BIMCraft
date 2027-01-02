//! The installation's host id: a stable 32-character id of this BIMCraft installation.
//!
//! It is not a secret and contains nothing readable of the machine: when the system offers a stable installation id, the
//! host id is the first 16 bytes of SHA-256 over a domain prefix and that id, otherwise it is 128 random bits. The value is
//! cached in `<config>/host.json`, beside `favorites.json`, so it stays the same between restarts and does not depend on
//! any plugin's data folder, on the plugins folder or on removing a plugin. A configuration folder that can't be written
//! falls back to the system id when there is one, and to one id for the session otherwise, with one warning.

use std::io::Write;
use std::path::Path;

use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};

use crate::Log;

/// The file the host id is cached in, in the user's BIMCraft configuration folder.
pub const HOST_FILE: &str = "host.json";
/// The most the cache file may be, bytes: it holds a few fields.
const MAX_HOST_FILE: u64 = 4 << 10;
/// The domain prefix that keeps the hash from being any other hash of the system id.
const DOMAIN: &[u8] = b"bimcraft-host-id-v1\0";

/// The host's id and whether it can be relied on across restarts (`host_binding` in `bimcraft.info`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostIdentity {
    /// 32 lower-case hex characters.
    pub id: String,
    /// True when the id is kept in `host.json` or is derived from a stable system installation id.
    pub binding: bool,
}

impl HostIdentity {
    /// The id for the configuration folder `config`, trying the system's installation id first.
    pub fn load(config: Option<&Path>, log: &Log) -> HostIdentity {
        load_with(config, platform_os_id().as_deref(), log)
    }

    /// A random id for one session, with no binding and no warning: for a call with no configured host.
    pub fn session() -> HostIdentity {
        HostIdentity { id: random_id(), binding: false }
    }
}

/// Whether `id` is a host id: 32 lower-case hex characters.
pub fn is_host_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Resolves the id with `os_id` as the system's identifier (tests pass their own; `None` is a system without one).
fn load_with(config: Option<&Path>, os_id: Option<&str>, log: &Log) -> HostIdentity {
    if let Some(config) = config
        && let Some(id) = read_cached(config)
    {
        return HostIdentity { id, binding: true };
    }
    let derived = os_id.and_then(normalize_os_id).map(|normalized| hash_os_id(&normalized));
    let (id, source) = match derived {
        Some(id) => (id, "os-hash"),
        None => (random_id(), "random"),
    };
    let stored = config.is_some_and(|config| write_cached(config, &id, source));
    if stored {
        return HostIdentity { id, binding: true };
    }
    // The id from the system's identifier is stable even when it can't be cached; a random one is only stable once
    // `host.json` holds it, and only that fallback warns.
    if source == "os-hash" {
        return HostIdentity { id, binding: true };
    }
    log.note("host", crate::Level::Warning, "the host id can't be stored in host.json: the configuration folder can't be written");
    HostIdentity { id, binding: false }
}

fn read_cached(config: &Path) -> Option<String> {
    let path = config.join(HOST_FILE);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_HOST_FILE {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    if value.get("v").and_then(Value::as_u64) != Some(1) {
        return None;
    }
    let id = value.get("host_id").and_then(Value::as_str)?;
    is_host_id(id).then(|| id.to_string())
}

fn write_cached(config: &Path, id: &str, source: &str) -> bool {
    let text = match serde_json::to_string(&json!({"v": 1, "host_id": id, "source": source})) {
        Ok(text) => text,
        Err(_) => return false,
    };
    if std::fs::create_dir_all(config).is_err() {
        return false;
    }
    write_atomic(&config.join(HOST_FILE), text.as_bytes()).is_ok()
}

/// Trims and lower-cases the system id; an empty value is as good as no id.
fn normalize_os_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() { None } else { Some(trimmed.to_ascii_lowercase()) }
}

/// The first 16 bytes of SHA-256 over the domain prefix and the normalized system id, in lower-case hex.
fn hash_os_id(normalized: &str) -> String {
    let mut input = Vec::with_capacity(DOMAIN.len() + normalized.len());
    input.extend_from_slice(DOMAIN);
    input.extend_from_slice(normalized.as_bytes());
    let digest = digest::digest(&digest::SHA256, &input);
    hex(&digest.as_ref()[..16])
}

fn random_id() -> String {
    let mut bytes = [0u8; 16];
    let random = SystemRandom::new();
    if random.fill(&mut bytes).is_err() {
        // A system without a random source is no place for a secret; the id is not one, and a fixed value would still
        // tell two installations apart. Falling back keeps the host id available.
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = (std::process::id() as usize >> (i % 8)) as u8 ^ (i as u8).wrapping_mul(31);
        }
    }
    hex(&bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes `bytes` to `path` whole or not at all: a temporary file beside it, flushed, then renamed over it.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension("part");
    let result = (|| {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        let _ = file.sync_all();
        drop(file);
        std::fs::rename(&part, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// The system's stable installation id, when the platform has one. The raw value never leaves this module.
#[cfg(target_os = "linux")]
fn platform_os_id() -> Option<String> {
    for path in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Some(id) = normalize_os_id(&text)
        {
            return Some(id);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn platform_os_id() -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new("reg")
        .args(["query", r"HKLM\SOFTWARE\Microsoft\Cryptography", "/v", "MachineGuid"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once("MachineGuid") {
            let value = rest.split_whitespace().last()?;
            return normalize_os_id(value);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn platform_os_id() -> Option<String> {
    let output = std::process::Command::new("ioreg").args(["-rd1", "-c", "IOPlatformExpertDevice"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some((_, rest)) = line.split_once("\"IOPlatformUUID\"") {
            let value = rest.split('"').nth(1)?;
            return normalize_os_id(value);
        }
    }
    None
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn platform_os_id() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> crate::testing::Scratch {
        crate::testing::Scratch::new(name)
    }

    #[test]
    fn a_host_id_is_32_hex_and_a_hash_of_the_normalized_system_id_is_stable() {
        let config = scratch("host-os-hash");
        let log = Log::new();
        let raw = "  ABCDEF-1234  ";
        let first = load_with(Some(&config.0), Some(raw), &log);
        assert!(is_host_id(&first.id), "{}", first.id);
        assert!(first.binding);
        assert!(!first.id.contains("abcdef"), "the id is a hash, not the system id");
        assert!(log.entries().is_empty(), "{:?}", log.entries());
        // The cache is used even when the system id isn't available later.
        let cached = load_with(Some(&config.0), None, &Log::new());
        assert_eq!(cached.id, first.id);
        assert!(cached.binding, "a cached id is bound across restarts");
        let text = std::fs::read_to_string(config.0.join(HOST_FILE)).unwrap();
        let j: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(j["v"], json!(1));
        assert_eq!(j["source"], json!("os-hash"));
        assert_eq!(j["host_id"], json!(first.id));
        // A different system id (or no system id in another config) gives another id.
        let other = scratch("host-os-other");
        let second = load_with(Some(&other.0), Some("other-machine"), &Log::new());
        assert_ne!(second.id, first.id);
        let third = scratch("host-os-third");
        let none = load_with(Some(&third.0), Some("other-machine"), &Log::new());
        assert_eq!(none.id, second.id, "the same normalized system id hashes the same");
    }

    #[test]
    fn without_a_system_id_a_random_host_id_is_cached_and_stays_put() {
        let config = scratch("host-random");
        let first = load_with(Some(&config.0), None, &Log::new());
        assert!(is_host_id(&first.id));
        assert!(first.binding, "a random id written to host.json is bound");
        let again = load_with(Some(&config.0), None, &Log::new());
        assert_eq!(again.id, first.id);
        let text = std::fs::read_to_string(config.0.join(HOST_FILE)).unwrap();
        let j: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(j["source"], json!("random"));
        let other = load_with(Some(&scratch("host-random-other").0), None, &Log::new());
        assert_ne!(other.id, first.id, "different configurations make different random ids");
    }

    #[test]
    fn a_read_only_config_without_a_system_id_falls_back_to_a_session_id_and_warns_once() {
        let config = scratch("host-readonly");
        let blocked = config.0.join("blocked");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let log = Log::new();
        let first = load_with(Some(&blocked), None, &log);
        assert!(is_host_id(&first.id));
        assert!(!first.binding, "a session id is not bound across restarts");
        let entries = log.entries();
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].level, crate::Level::Warning);
        let second = load_with(Some(&blocked), None, &Log::new());
        assert_ne!(second.id, first.id, "without a cached file each session is new");
    }

    #[test]
    fn a_read_only_config_keeps_a_system_derived_id_bound_without_logging_the_raw_id() {
        let config = scratch("host-readonly-os");
        let blocked = config.0.join("blocked");
        std::fs::write(&blocked, b"not a folder").unwrap();
        let log = Log::new();
        let raw = "raw-machine-identifier-987654";
        let id = load_with(Some(&blocked), Some(raw), &log);
        assert!(is_host_id(&id.id));
        assert!(id.binding, "a system-derived id doesn't need the cache to stay stable");
        assert!(log.entries().is_empty(), "a bound id doesn't fall back to a session id: {:?}", log.entries());
        assert!(!id.id.contains("raw") && !id.id.contains("987654"));
        let again = load_with(Some(&blocked), Some(raw), &Log::new());
        assert_eq!(again.id, id.id, "the same system id gives the same host id without a cache");
    }

    #[test]
    fn a_corrupt_host_file_is_ignored_and_rewritten() {
        let config = scratch("host-corrupt");
        std::fs::write(config.0.join(HOST_FILE), r#"{"v":1,"host_id":"not hex"}"#).unwrap();
        let id = load_with(Some(&config.0), Some("machine"), &Log::new());
        assert!(is_host_id(&id.id));
        assert!(id.binding);
        let text = std::fs::read_to_string(config.0.join(HOST_FILE)).unwrap();
        let j: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(j["host_id"], json!(id.id));
        assert_eq!(j["source"], json!("os-hash"));
    }
}
