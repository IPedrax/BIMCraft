//! The program's front door, through the real binary: what an installed copy of the last release asks of a new build before it updates
//! (`bimcraft --version`, which must print `bimcraft <version>` and nothing else, and make no window), and what a start with options it
//! does not know does. A regression that opened a window instead would hang on a runner with a display, so each run is held to a minute.

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// The version in the root `Cargo.toml`'s `[workspace.package]`: what the release is tagged with, which the Rune manifest repeats as a
/// literal because this crate is a workspace of its own.
fn root_version() -> Result<String, String> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let text = std::fs::read_to_string(&manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let mut table = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            table = line;
        } else if table == "[workspace.package]"
            && let Some(version) = line.strip_prefix("version = \"").and_then(|v| v.strip_suffix('"'))
        {
            return Ok(version.to_string());
        }
    }
    Err("the root manifest has no [workspace.package] version".into())
}

/// The binary cargo built for these tests, whatever it is called (the packaging names it `bimcraft`).
fn exe() -> Result<&'static str, String> {
    option_env!("CARGO_BIN_EXE_bimcraft")
        .or(option_env!("CARGO_BIN_EXE_bimcraft-rune"))
        .ok_or_else(|| "cargo gave no path to the binary".to_string())
}

/// Runs the binary with `args` and no input, waits for it a minute at most.
fn run(args: &[&str]) -> Result<Output, String> {
    let mut child = Command::new(exe()?)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{args:?}: {e}"))?;
    let started = Instant::now();
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            return Err(format!("{args:?} did not end in a minute: did it open a window?"));
        }
        thread::sleep(Duration::from_millis(50));
    }
    child.wait_with_output().map_err(|e| e.to_string())
}

#[test]
fn the_manifest_version_is_the_roots() -> Result<(), String> {
    assert_eq!(env!("CARGO_PKG_VERSION"), root_version()?, "crates/ui-rune/Cargo.toml's version follows the root's [workspace.package]");
    Ok(())
}

#[test]
fn the_version_is_said_exactly_and_before_any_window() -> Result<(), String> {
    let want = format!("bimcraft {}\n", root_version()?);
    for flag in ["--version", "-V"] {
        let out = run(&[flag])?;
        assert!(out.status.success(), "{flag}: {:?}", out.status);
        assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{flag}");
    }
    // Wherever it stands among the other arguments, and ahead of an option nobody knows.
    let out = run(&["house.bimc", "--version", "--frobnicate"])?;
    assert_eq!((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned()), (true, want));
    Ok(())
}

#[test]
fn help_is_ours_and_asks_for_no_window() -> Result<(), String> {
    for flag in ["--help", "-h"] {
        let out = run(&[flag])?;
        assert!(out.status.success(), "{flag}: {:?}", out.status);
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(said.starts_with("USAGE: bimcraft "), "{flag}: {said}");
    }
    Ok(())
}

#[test]
fn an_option_nobody_knows_ends_the_start_with_code_two_and_no_window() -> Result<(), String> {
    // `--finish-update junk` is what the Windows update's copy is started with when its arguments are not an update's.
    for args in [&["--frobnicate"][..], &["--finish-update", "junk"], &["--tower"], &["--bench", "scenario.txt"], &["--control", "x"]] {
        let out = run(args)?;
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(said.starts_with("bimcraft: ") && said.contains("USAGE: bimcraft"), "{args:?}: {said}");
    }
    Ok(())
}
