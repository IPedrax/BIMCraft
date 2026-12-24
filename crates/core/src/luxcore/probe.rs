//! Finding and probing `luxcoreconsole`: its path comes only from the host's settings, the
//! `BIMCRAFT_LUXCORE_CONSOLE` environment variable used by headless hosts, or the platform's
//! standard places and `PATH`, never from a plugin parameter.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const PROBE_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_PROBE_OUTPUT: u64 = 128 * 1024;

#[derive(Clone, Debug)]
pub(crate) struct OpenClDevice {
    pub index: u32,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct OpenClInfo {
    pub available: bool,
    pub devices: Vec<OpenClDevice>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Probe {
    pub available: bool,
    pub binary: Option<PathBuf>,
    pub version: Option<String>,
    pub engines: Vec<String>,
    pub opencl: OpenClInfo,
    pub reason: Option<String>,
    pub detail: Option<String>,
    pub warnings: Vec<String>,
    pub oidn: bool,
}

fn missing(detail: impl Into<String>) -> Probe {
    Probe { available: false, reason: Some("luxcore_missing".into()), detail: Some(detail.into()), ..Probe::default() }
}

fn configured_name() -> &'static str {
    if cfg!(windows) { "luxcoreconsole.exe" } else { "luxcoreconsole" }
}

fn executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// The executable path the host should run, or none when nothing was found.
pub(crate) fn resolve(configured: Option<&Path>, env_name: &str) -> Option<PathBuf> {
    if let Some(path) = configured.filter(|p| !p.as_os_str().is_empty()) {
        // Search relative to the working directory for the name only, as a command line would:
        // users type `luxcoreconsole` for PATH or a full path from the file dialog.
        let text = path.to_string_lossy();
        if !text.contains(['/', '\\']) {
            if let Some(found) = search_path(&text) {
                return Some(found);
            }
            let exe = format!("{}.exe", text.trim_end_matches(".exe"));
            if cfg!(windows)
                && let Some(found) = search_path(&exe)
            {
                return Some(found);
            }
            return Some(path.to_path_buf());
        }
        return Some(path.to_path_buf());
    }
    if let Some(env) = std::env::var_os(env_name).filter(|v| !v.is_empty()) {
        let path = PathBuf::from(env);
        let text = path.to_string_lossy();
        if !text.contains(['/', '\\'])
            && let Some(found) = search_path(&text)
        {
            return Some(found);
        }
        return Some(path);
    }
    if let Some(found) = search_path(configured_name()) {
        return Some(found);
    }
    standard_paths().into_iter().find(|p| executable_file(p))
}

fn search_path(name: &str) -> Option<PathBuf> {
    let mut names = vec![name.to_string()];
    if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
        names.push(format!("{name}.exe"));
    }
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        for name in &names {
            let candidate = dir.join(name);
            if executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn standard_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "linux")]
    {
        let name = configured_name();
        for dir in [
            "/usr/local/bin",
            "/usr/bin",
            "/bin",
            "/opt/LuxCoreRender",
            "/opt/LuxCoreRender/bin",
            "/opt/luxcore",
            "/opt/luxcore/bin",
            "/opt/luxcorerender",
            "/snap/bin",
        ] {
            out.push(Path::new(dir).join(name));
        }
    }
    #[cfg(target_os = "macos")]
    {
        for path in [
            "/Applications/LuxCoreRender.app/Contents/MacOS/luxcoreconsole",
            "/Applications/LuxCore.app/Contents/MacOS/luxcoreconsole",
            "/usr/local/bin/luxcoreconsole",
            "/opt/homebrew/bin/luxcoreconsole",
        ] {
            out.push(PathBuf::from(path));
        }
    }
    #[cfg(windows)]
    {
        let name = configured_name();
        for root in [std::env::var_os("ProgramFiles"), std::env::var_os("ProgramFiles(x86)"), std::env::var_os("LOCALAPPDATA")]
            .into_iter()
            .flatten()
        {
            let root = PathBuf::from(root);
            for sub in ["LuxCoreRender", "LuxCoreRender\\luxcoreconsole", "LuxCore", "Programs\\LuxCoreRender", "Programs\\LuxCore"] {
                out.push(root.join(sub).join(name));
            }
        }
    }
    out
}

struct RunOutput {
    ran: bool,
    code: Option<i32>,
    text: String,
}

fn run_probe(path: &Path, args: &[&str]) -> RunOutput {
    let mut command = Command::new(path);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(_) => return RunOutput { ran: false, code: None, text: String::new() },
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    // The readers run on their own threads so neither pipe can fill and hold the probe.
    let stdout_handle = stdout.map(|p| {
        std::thread::Builder::new()
            .name("luxcore-probe-stdout".into())
            .spawn(move || {
                let mut bytes = Vec::new();
                let _ = p.take(MAX_PROBE_OUTPUT).read_to_end(&mut bytes);
                String::from_utf8_lossy(&bytes).into_owned()
            })
            .ok()
    });
    let stderr_handle = stderr.map(|p| {
        std::thread::Builder::new()
            .name("luxcore-probe-stderr".into())
            .spawn(move || {
                let mut bytes = Vec::new();
                let _ = p.take(MAX_PROBE_OUTPUT).read_to_end(&mut bytes);
                String::from_utf8_lossy(&bytes).into_owned()
            })
            .ok()
    });
    let deadline = Instant::now() + PROBE_TIMEOUT;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        if Instant::now() >= deadline {
            timed_out = true;
            super::kill_tree(child.id());
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let mut text = stdout_handle.flatten().and_then(|h| h.join().ok()).unwrap_or_default();
    if let Some(t) = stderr_handle.flatten().and_then(|h| h.join().ok()) {
        if !text.is_empty() && !t.is_empty() {
            text.push('\n');
        }
        text.push_str(&t);
    }
    if timed_out {
        text.clear();
    }
    let code = status.and_then(|s| s.code());
    RunOutput { ran: true, code, text }
}

fn version_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        let b = bytes[start];
        if !(b.is_ascii_digit() || (b.eq_ignore_ascii_case(&b'v') && bytes.get(start + 1).is_some_and(u8::is_ascii_digit))) {
            start += 1;
            continue;
        }
        let mut end = start;
        while end < bytes.len()
            && (bytes[end].is_ascii_digit() || bytes[end] == b'.' || (end == start && bytes[end].eq_ignore_ascii_case(&b'v')))
        {
            end += 1;
        }
        let token = text[start..end].trim_start_matches(['v', 'V']).trim_end_matches('.');
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() >= 2
            && parts.len() <= 4
            && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
            && let Ok(major) = parts[0].parse::<u32>()
            && (1..=99).contains(&major)
        {
            out.push(token.to_string());
        }
        start = end.max(start + 1);
    }
    out
}

fn supported(version: &str) -> bool {
    let mut parts = version.split('.');
    let major = parts.next().and_then(|p| p.parse::<u32>().ok());
    let minor = parts.next().and_then(|p| p.parse::<u32>().ok());
    match (major, minor) {
        (Some(major), Some(minor)) => major > 2 || (major == 2 && minor >= 6),
        _ => true,
    }
}

fn find_version(text: &str) -> Option<String> {
    let tokens = version_tokens(text);
    if tokens.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    // Prefer a number after "luxcore" or "version" when the output mentions one.
    for needle in ["luxcore", "version"] {
        if let Some(at) = lower.find(needle) {
            let tail = &text[at + needle.len()..];
            if let Some(found) = version_tokens(tail).into_iter().next() {
                return Some(found);
            }
        }
    }
    tokens.into_iter().next()
}

/// Scan the console binary for feature markers and an embedded LuxCore version.
///
/// `luxcoreconsole` has no `--version` option, so its version is not in the
/// probe output. LuxCore/LuxRays do embed `Created by LuxRays v<version>` in
/// the binary (the EXR/PLY comment literal uses `LUXRAYS_VERSION`, which is
/// the same as `LUXCORE_VERSION`); this gives the version without running a
/// render. The final `None` means the marker was not found.
fn binary_features(path: &Path) -> (bool, bool, bool, Option<String>) {
    let Ok(mut file) = std::fs::File::open(path) else { return (false, false, false, None) };
    let needles: [&[u8]; 5] = [b"PATHOCL", b"OpenCL", b"LUXRAYS_ENABLE_OPENCL", b"INTEL_OIDN", b"OIDN"];
    let version_marker: &[u8] = b"Created by LuxRays v";
    let mut found = [false; 5];
    let mut version: Option<String> = None;
    let mut carry: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 256 * 1024];
    while let Ok(n) = file.read(&mut buf) {
        if n == 0 {
            break;
        }
        carry.extend_from_slice(&buf[..n]);
        for (i, needle) in needles.iter().enumerate() {
            if !found[i] && carry.windows(needle.len()).any(|w| w == *needle) {
                found[i] = true;
            }
        }
        if version.is_none()
            && let Some(at) = carry.windows(version_marker.len()).position(|w| w == version_marker)
        {
            let rest = &carry[at + version_marker.len()..];
            if rest.len() >= 24 {
                let text = String::from_utf8_lossy(&rest[..rest.len().min(64)]);
                version = version_tokens(&text).into_iter().next();
            }
        }
        if carry.len() > 64 * 1024 {
            let keep = carry.len() - 64 * 1024;
            carry.drain(..keep);
        }
        if found.iter().all(|b| *b) && version.is_some() {
            break;
        }
    }
    (found[0], found[1] || found[2], found[3] || found[4], version)
}

fn parse_opencl(text: &str) -> OpenClInfo {
    let mut map: std::collections::BTreeMap<u32, OpenClDevice> = std::collections::BTreeMap::new();
    let mut stated_available = false;
    for line in text.lines() {
        let line = line.trim();
        let lower = line.to_ascii_lowercase();
        if lower.contains("opencl.available")
            && (lower.contains("= true") || lower.contains("= 1") || lower.contains(": true") || lower.contains(": 1"))
        {
            stated_available = true;
        }
        if let Some(rest) = line.strip_prefix("opencl.device.") {
            let Some((idx_text, rest)) = rest.split_once('.') else { continue };
            let Ok(idx) = idx_text.parse::<u32>() else { continue };
            let Some((field, value)) = rest.split_once(['=', ':']) else { continue };
            let value = value.trim().trim_matches('"').to_string();
            if value.is_empty() {
                continue;
            }
            let entry = map.entry(idx).or_insert_with(|| OpenClDevice { index: idx, name: String::new(), kind: String::new() });
            match field.trim() {
                "name" => entry.name = value,
                "type" => entry.kind = value,
                _ => {}
            }
        } else if lower.contains("opencl") && lower.contains("device") && (lower.contains(':') || lower.contains('=')) {
            // Also accept human-readable probe output such as `OpenCL device 0: Name (GPU)`.
            if let Some((left, right)) = line.split_once(':') {
                let digits: String = left.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
                if let Ok(idx) = digits.parse::<u32>() {
                    let name = right.trim().trim_matches('"');
                    if !name.is_empty() {
                        let (name, kind) = match (name.rfind('('), name.ends_with(')')) {
                            (Some(at), true) => (name[..at].trim().to_string(), name[at + 1..name.len() - 1].trim().to_string()),
                            _ => (name.to_string(), String::new()),
                        };
                        let entry = map.entry(idx).or_insert_with(|| OpenClDevice { index: idx, name: String::new(), kind: String::new() });
                        if entry.name.is_empty() {
                            entry.name = name;
                        }
                        if entry.kind.is_empty() {
                            entry.kind = kind;
                        }
                    }
                }
            }
        }
    }
    let devices: Vec<OpenClDevice> = map
        .into_values()
        .filter(|d| !d.name.is_empty())
        .map(|mut d| {
            if d.kind.is_empty() {
                d.kind = "UNKNOWN".into();
            }
            d
        })
        .collect();
    OpenClInfo { available: stated_available || !devices.is_empty(), devices }
}

/// Probe `configured` (or the environment/PATH/standard paths) and describe what LuxCore is there.
pub(crate) fn probe(configured: Option<&Path>, env_name: &str) -> Probe {
    let Some(path) = resolve(configured, env_name) else {
        return missing("luxcoreconsole wasn't found; choose it in Settings > Rendering > LuxCore");
    };
    if !path.exists() {
        return missing(format!("{} doesn't exist; choose it in Settings > Rendering > LuxCore", path.display()));
    }
    if !path.is_file() {
        return missing(format!("{} isn't a file", path.display()));
    }
    let version_run = run_probe(&path, &["--version"]);
    let help_run = run_probe(&path, &["-h"]);
    if !version_run.ran && !help_run.ran {
        return missing(format!("{} couldn't be started; choose the luxcoreconsole executable in Settings", path.display()));
    }
    let combined = format!("{}\n{}", version_run.text, help_run.text);
    let (pathocl_in_binary, _opencl_in_binary, oidn_in_binary, binary_version) = binary_features(&path);
    let version = find_version(&version_run.text).or_else(|| find_version(&help_run.text)).or(binary_version);
    let pathocl = pathocl_in_binary || combined.contains("PATHOCL");
    let oidn = oidn_in_binary || combined.contains("INTEL_OIDN") || combined.contains("OIDN");
    let opencl = parse_opencl(&combined);
    let success = version_run.code == Some(0) || help_run.code == Some(0) || combined.contains("Usage:");
    let timed_out = version_run.code.is_none() && version_run.ran && version_runs_forever(&version_run)
        || help_run.code.is_none() && help_run.ran && version_runs_forever(&help_run);
    if timed_out && !success {
        return missing(format!("{} didn't answer a short probe; choose a working luxcoreconsole in Settings", path.display()));
    }
    if !success {
        return missing(format!(
            "{} didn't start as luxcoreconsole (exit {}); choose it in Settings > Rendering > LuxCore",
            path.display(),
            version_run.code.or(help_run.code).map_or("unknown".into(), |c| c.to_string())
        ));
    }
    let mut engines = vec!["PATHCPU".to_string()];
    if pathocl {
        engines.push("PATHOCL".to_string());
    }
    if let Some(v) = &version
        && !supported(v)
    {
        return Probe {
            available: false,
            binary: Some(path),
            version: Some(v.clone()),
            engines: Vec::new(),
            opencl: OpenClInfo::default(),
            reason: Some("luxcore_version".into()),
            detail: Some(format!("LuxCore {v} is too old; version {MIN_MAJOR}.{MIN_MINOR} or newer is supported")),
            warnings: Vec::new(),
            oidn,
        };
    }
    let mut warnings = Vec::new();
    if version.is_none() {
        warnings.push("LuxCore version couldn't be determined from the console".to_string());
    }
    Probe { available: true, binary: Some(path), version, engines, opencl, reason: None, detail: None, warnings, oidn }
}

fn version_runs_forever(run: &RunOutput) -> bool {
    // A timeout returns no output and no code; a failed spawn is `ran: false`.
    run.ran && run.code.is_none() && run.text.is_empty()
}

const MIN_MAJOR: u32 = 2;
const MIN_MINOR: u32 = 6;
