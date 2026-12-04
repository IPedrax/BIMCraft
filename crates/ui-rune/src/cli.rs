//! The program's own command line, as `apps/bimcraft/src/main.rs` read it for the egui window. Rune takes its tooling flags first
//! (`rune::extra_args()` leaves what it did not take: `--snap`, `--tree` and `--script` never get here), and what is left is read here:
//! `--version` and `--help` before anything else, then every flag and file, where a flag nobody knows is an error and not ignored.
//! `--version` is the update gate: an installed copy runs the new build with it and refuses the update unless it prints exactly
//! `bimcraft <version>` (`bimcraft_update::version_line`).

use std::ffi::OsString;

/// What `--help` prints, and what follows an error.
pub const USAGE: &str = "USAGE: bimcraft [FILE] [--sample | --highrise] [--rev | --bimcraft] [--software] [--control PORT]
  FILE       a project to open (a .bimc, or an earlier .bimcraft), the last one named wins
  --sample   start on the sample house (the default)
  --highrise start on the original 20-storey performance sample
  --rev      the ribbon across the top, as Revit has it; --bimcraft is the palette at the left (the default)
  --software draw on the CPU renderer, as a machine with no graphics card does (BIMCRAFT_SOFTWARE=1 asks the same)
  --control  let an agent work on this window's project: `bimcraft-cli mcp --connect PORT` (0: any free port)
  --version  the release
Rune's own tools take the rest, with no window: --snap OUT.png, --tree OUT.json, --script FILE.json, --size WxH.

It looks for a newer version when it starts (Settings switches that off).
Set BIMCRAFT_NO_UPDATE_CHECK=1 and it never makes a request.";

/// What `--version` or `--help` prints, when `args` (the program's, after its own name) ask for one: the first of them named wins.
/// Asked before Rune reads the arguments, because Rune answers `--help` with its own text, and before any window, `App` or GPU is made.
pub fn early(args: &[OsString]) -> Option<String> {
    args.iter().find_map(|arg| match arg.to_str() {
        Some("-V" | "--version") => Some(bimcraft_update::version_line(env!("CARGO_PKG_VERSION"))),
        Some("-h" | "--help") => Some(USAGE.to_string()),
        _ => None,
    })
}

/// What the arguments ask besides the window's size and profile.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// `--control PORT`: where an agent may reach this window's project, 0 for any free port. Read here and used by the control port.
    pub control: Option<u16>,
    /// The project flags and files, in order, as `project::parse` reads them.
    pub project: Vec<OsString>,
}

/// Reads `args`, which Rune has taken its own flags out of. A flag nobody knows is an error that names it.
pub fn parse(args: &[OsString]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        // A file, whatever its name's bytes are: a path need not be text.
        let Some(flag) = arg.to_str().filter(|a| a.starts_with('-')) else {
            options.project.push(arg.clone());
            continue;
        };
        match flag {
            "--sample" | "--highrise" | "--rev" | "--bimcraft" => options.project.push(arg.clone()),
            // Read from the program's own arguments (`software::mode`).
            "--software" => {}
            "--control" => options.control = Some(port(args.next())?),
            "--tower" => {
                return Err("--tower is not in this window: make the tower with `bimcraft-cli run --cmd 'tower {\"annotation\":true}' \
                            --save tower.bimc` and open the file"
                    .into());
            }
            "--bench" | "--bench-out" => {
                return Err(
                    "--bench was the egui window's frame timer: `--script FILE.json` replays the steps a user takes with no window \
                            (docs/areas/looking-at-results.md)"
                        .into(),
                );
            }
            // macOS may hand a first launch from Finder its process serial number.
            psn if psn.starts_with("-psn_") => {}
            unknown => return Err(format!("unknown option `{unknown}`")),
        }
    }
    Ok(options)
}

/// The number after `--control`: up to 65535, or 0 for a port that is free.
fn port(value: Option<&OsString>) -> Result<u16, String> {
    let text = value.ok_or("--control needs a port")?.to_string_lossy();
    text.parse().map_err(|_| format!("`{text}` is not a port: a number up to 65535, or 0 for one that is free"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use crate::project::{self, Source};

    fn args(text: &str) -> Vec<OsString> {
        text.split_whitespace().map(OsString::from).collect()
    }

    #[test]
    fn version_and_help_are_answered_before_anything_else() {
        let version = format!("bimcraft {}", env!("CARGO_PKG_VERSION"));
        assert_eq!(early(&args("--version")), Some(version.clone()));
        assert_eq!(early(&args("-V")), Some(version.clone()));
        assert_eq!(early(&args("house.bimc --sample --version")), Some(version), "wherever it stands");
        assert_eq!(early(&args("--help")), Some(USAGE.to_string()));
        assert_eq!(early(&args("-h")), Some(USAGE.to_string()));
        assert_eq!(early(&args("--help --version")), Some(USAGE.to_string()), "the first named wins, as in the egui app");
        assert_eq!(early(&args("")), None);
        assert_eq!(early(&args("house.bimc --software --snap out.png")), None, "Rune's flags and files ask nothing");
        // A file named like a flag is not one: the whole argument is compared.
        assert_eq!(early(&args("--versions -Vx")), None);
    }

    #[test]
    fn a_project_flag_or_file_goes_on_to_the_project() {
        let options = parse(&args("--rev a.bimc --highrise b.bimc")).unwrap();
        assert_eq!(options.project, args("--rev a.bimc --highrise b.bimc"));
        assert_eq!(options.control, None);
        let start = project::parse(&options.project);
        assert_eq!((start.source, start.profile), (Source::File("b.bimc".into()), Profile::Rev), "the last project wins");
        assert_eq!(parse(&args("")), Ok(Options::default()));
    }

    #[test]
    fn the_control_port_is_read_and_its_number_is_not_taken_for_a_file() {
        let options = parse(&args("--control 7000 house.bimc")).unwrap();
        assert_eq!((options.control, options.project), (Some(7000), args("house.bimc")));
        assert_eq!(parse(&args("house.bimc --sample --control 0")).unwrap().control, Some(0));
        assert_eq!(parse(&args("--control 65535")).unwrap(), Options { control: Some(65535), project: vec![] });
        assert_eq!(parse(&args("--control 1 --control 2")).unwrap().control, Some(2), "the last wins");
        for bad in ["--control", "a --control", "--control x", "--control 70000", "--control -1", "--control --sample"] {
            assert!(parse(&args(bad)).is_err(), "{bad}");
        }
        assert!(parse(&args("--control x")).unwrap_err().contains("`x` is not a port"));
    }

    #[test]
    fn a_flag_nobody_knows_is_an_error_that_names_it() {
        assert_eq!(parse(&args("--frobnicate")), Err("unknown option `--frobnicate`".to_string()));
        // What the Windows update's copy is started with when its arguments are not an update's (`bimcraft_update::install::parse`).
        assert_eq!(parse(&args("--finish-update junk")), Err("unknown option `--finish-update`".to_string()));
        assert!(parse(&args("a.bimc -x")).is_err());
        assert!(parse(&args("-")).is_err());
        // What it knows stays known: the flag `software::mode` reads, and the process serial number a Finder launch may carry.
        assert_eq!(parse(&args("--software")), Ok(Options::default()));
        assert_eq!(parse(&args("-psn_0_12345 a.bimc")).unwrap().project, args("a.bimc"));
    }

    #[test]
    fn the_egui_windows_flags_are_known_and_refused_in_words() {
        let tower = parse(&args("--tower")).unwrap_err();
        assert!(tower.contains("bimcraft-cli run") && tower.contains("tower.bimc"), "{tower}");
        for flag in ["--bench scenario.txt", "--sample --bench-out out.json"] {
            let bench = parse(&args(flag)).unwrap_err();
            assert!(bench.contains("--script"), "{flag}: {bench}");
            assert!(!bench.contains("unknown option"), "{flag}: {bench}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_whose_name_is_not_text_is_still_a_file() {
        use std::os::unix::ffi::OsStringExt;
        let name = OsString::from_vec(vec![b'a', 0xff, b'.', b'b']);
        assert_eq!(parse(std::slice::from_ref(&name)).unwrap().project, vec![name]);
    }
}
