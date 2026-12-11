//! Opening the user's PyAddins folder in the system's file manager, so its scripts can be added, renamed or removed by
//! hand where they live.

use std::path::Path;
use std::process::{Command, Stdio};

/// Opens `dir` in the system's file manager.
pub fn show(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} is not a folder", dir.display()));
    }
    #[cfg(target_os = "windows")]
    {
        spawn(Command::new("explorer").arg(dir))
    }
    #[cfg(target_os = "macos")]
    {
        spawn(Command::new("open").arg(dir))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        spawn(Command::new("gio").arg("open").arg(dir)).or_else(|_| spawn(Command::new("xdg-open").arg(dir)))
    }
}

/// Starts the file manager, which keeps running after this returns, and says only whether it could be started.
fn spawn(c: &mut Command) -> Result<(), String> {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = c.spawn().map_err(|e| format!("the file manager could not be started: {e}"))?;
    // A thread waits for it, so the process leaves no zombie behind as it runs.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
