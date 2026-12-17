//! A machine with no graphics card. Rune opens a window on its CPU renderer and, under `CpuFirst::Auto`, makes a GPU in the background
//! (docs/areas/rune-ui.md); on a software adapter (lavapipe, WARP) the newer Rune stays on the CPU painter itself, and
//! `CpuFirst::Only` never makes the GPU at all. `--software`, or `BIMCRAFT_SOFTWARE=1` as the egui app has it since issue 628, asks for
//! `Only`. `RUNE_CPU_FIRST` (`only`, `auto`, `off`) still overrides whatever the program asks, inside Rune.

use std::ffi::OsString;

use rune::CpuFirst;

pub const FLAG: &str = "--software";

/// Whether this start asked for the CPU renderer: the flag, or `BIMCRAFT_SOFTWARE=1`.
pub fn wanted(args: &[OsString], software: Option<&str>) -> bool {
    args.iter().any(|a| a == FLAG) || software == Some("1")
}

/// What the window is told: `Only` when asked for, else Rune's own default.
pub fn mode(args: &[OsString], software: Option<&str>) -> CpuFirst {
    if wanted(args, software) { CpuFirst::Only } else { CpuFirst::Auto }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_flag_or_the_variable_asks_for_the_cpu_renderer() {
        assert_eq!(mode(&args(&["--software"]), None), CpuFirst::Only);
        assert_eq!(mode(&args(&[]), Some("1")), CpuFirst::Only);
        assert_eq!(mode(&args(&["--sample", "--software"]), None), CpuFirst::Only);
        assert_eq!(mode(&args(&["--sample"]), None), CpuFirst::Auto, "nothing asked");
        assert_eq!(mode(&args(&[]), Some("0")), CpuFirst::Auto, "only 1 asks");
    }
}
