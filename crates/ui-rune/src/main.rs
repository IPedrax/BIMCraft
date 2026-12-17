//! `bimcraft-rune`: BIMCraft's desktop window drawn by Rune. `--snap out.png`, `--tree out.json` and `--script` are Rune's own
//! flags for looking at it without a screen (docs/areas/looking-at-results.md).

// A release build on Windows is a window, not a console program: no console opens behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

/// Counts what this program allocates, so a file being read is held to the memory the machine has free (the core's `memory.rs`).
#[global_allocator]
static ALLOC: cap::Cap<std::alloc::System> = cap::Cap::new(std::alloc::System, usize::MAX);

/// What the core measures a file being read by: what this program has allocated, and what the machine has free (less, where a
/// container holds it to less).
fn meter() -> bimcraft_core::memory::Meter {
    bimcraft_core::memory::Meter { used: || ALLOC.allocated(), free: free_memory }
}

fn free_memory() -> Option<u64> {
    let mut s = sysinfo::System::new().ok()?;
    s.refresh_memory();
    let free = s.cgroup_limits().map_or(s.available_memory(), |c| c.free_memory.min(s.available_memory()));
    (free > 0).then_some(free)
}

/// The machine's swap (a pagefile on Windows) and memory, which the core's `SwapWatch` reads to say when it starts swapping.
fn pressure() -> Option<bimcraft_core::memory::Pressure> {
    let mut s = sysinfo::System::new().ok()?;
    s.refresh_memory();
    Some(bimcraft_core::memory::Pressure { swap_used: s.used_swap(), available: s.available_memory(), total: s.total_memory() })
}

fn main() -> ExitCode {
    bimcraft_core::memory::install(meter());
    bimcraft_core::memory::install_pressure(pressure);
    // An update runs the installer from a copy of this program, once the app has exited: nothing else here applies to it.
    if let Some(finish) = bimcraft_update::install::parse(std::env::args_os().skip(1)) {
        return bimcraft_update::install::run(&finish);
    }
    // Started as the child that reads one DWG for a window (`bimcraft-dwg`): no window of its own. It runs before `run`, because the
    // command line parser would refuse its `--dwg-to-dxf`.
    if let Some(code) = bimcraft_ui_rune::dwg::child() {
        return code;
    }
    bimcraft_ui_rune::run()
}
