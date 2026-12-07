//! BIMCraft's desktop front end in Rune, a thin shell over the core's `Session` (see `docs/areas/rune-ui.md`: stage 1 of a migration
//! the egui front end stays the shipped UI through). The core knows no UI toolkit and this crate is no dependency of it.
//!
//! The layout: `app` is the hub, the state and what its handlers do, which meets the core and holds no widget; `ui` is the
//! elements, a function of that state; the rest are what both need and a test reaches without a window: `camera` (pan and zoom),
//! `paint` (a plan's display list as shapes), `props` (the Properties rows), `select` (what a click or a box does to the
//! selection), `snapping` (where a picked point lands), `tooling` (what the points a tool picks make), `status` (the status line)
//! and `lang` (the words).

#![forbid(unsafe_code)]

pub mod app;
pub mod assistant;
pub mod boundary;
pub mod camera;
pub mod cli;
pub mod clip;
pub mod context;
pub mod control;
pub mod cowork;
pub mod discipline;
pub mod dragmove;
pub mod dwg;
pub mod family;
pub mod finder;
pub mod forms;
pub mod grips;
pub mod identity;
pub mod keys;
pub mod lang;
pub mod library;
pub mod markdown;
pub mod messages;
pub mod options;
pub mod orbit;
pub mod paint;
pub mod paper;
#[cfg(test)]
pub(crate) mod plugin_fixture;
pub mod profile;
pub mod project;
pub mod props;
pub mod reading;
pub mod recent;
pub mod renames;
pub mod revit;
pub mod sched;
pub mod section;
pub mod select;
pub mod settings;
pub mod snapping;
pub mod software;
pub mod stand;
pub mod status;
pub mod tempdim;
pub mod tempview;
pub mod tooling;
pub mod tools;
pub mod typeprops;
pub mod ui;
pub mod viewgrips;
pub mod views;
pub mod worker;

use rune::AppSpec;

/// The window's title and size, points.
pub const TITLE: &str = "BIMCraft";
pub const SIZE: (f32, f32) = (1280.0, 800.0);

/// The state the window opens with: the arguments Rune did not take, which `run` has checked (`cli::parse`), and the project they ask for.
fn start() -> app::App {
    let args: Vec<std::ffi::OsString> = rune::extra_args().iter().map(std::ffi::OsString::from).collect();
    let options = cli::parse(&args).unwrap_or_default();
    let mut app = app::App::start(&project::parse(&options.project));
    // Revit's .rvt files are read through `bimcraft-rvt`, handed to the window here and never to the core (the fence in docs/rvt-provenance.md).
    app.use_revit(revit::reader());
    // The user's settings: the language, the theme and the profile (unless the arguments asked for one), and the window's size.
    if let Some(path) = settings::default_path() {
        let asked = args.iter().any(|a| a == "--rev" || a == "--bimcraft");
        app.use_settings(path, asked);
    }
    // Recovery copies: snapshots of the project while it has unsaved changes, and the offer to bring back what an earlier window left (the
    // project that would not open has its own looked for). After the settings, which say how often.
    app.enable_autosave(std::env::temp_dir().join("bimcraft-autosave"), &project::parse(&options.project));
    // The Assistant: what settings.json kept of it, and the network it talks to the provider on (HTTPS to the three API hosts, only once the user
    // has a key and sends a message). The window comes back for a reply while the chat is busy (`ui::poll`), so it needs no wake of its own.
    app.use_assistant_settings();
    app.attach_assistant(std::sync::Arc::new(bimcraft_assistant::net::Ureq::new()));
    // The plugin folder is read on a thread of its own: the window comes up at once, and the plugins' commands are put in place a frame or two later.
    app.load_plugins_soon(bimcraft_plugin::default_folder());
    // PyAddins' folder: the ribbon's buttons made of its scripts are read from it.
    app.use_pyaddins(bimcraft_pyaddins::Store::default_store());
    // The updater looks for a newer release on a thread of its own, once a start, unless the user switched that off or this machine must not
    // phone home. The window comes back for its answer while it works (`ui::poll`), so it needs no wake of its own.
    if let Some(favorites) = bimcraft_core::favorites::default_path() {
        let prefs = bimcraft_update::prefs::beside(&favorites);
        if let Some(mut updater) = bimcraft_update::Updater::desktop(Some(prefs.clone()), || {}) {
            updater.check_at_startup();
            app.attach_updater(updater, Some(prefs));
        }
    }
    // The measurement opens a window on a view other than the plan: BIMCRAFT_RUNE_VIEW=section, sheet, schedule, ceiling or 3d.
    if let Ok(name) = std::env::var("BIMCRAFT_RUNE_VIEW") {
        app.open_named(&name);
    }
    app
}

/// The window's size: the one the settings kept, else [`SIZE`].
fn size() -> (f32, f32) {
    settings::default_path().and_then(|path| settings::load(&path).window.size).map_or(SIZE, |[w, h]| (w, h))
}

/// Whether the window was left maximized: the settings say.
fn maximized() -> bool {
    settings::default_path().is_some_and(|path| settings::load(&path).window.maximized)
}

/// The window gave the threads a way to wake it: Co-Work's call it when something has come in, and its Join list may ask the network who hosts
/// (a test never does).
fn setup(s: &mut app::App, wake: rune::Waker) {
    // The agents' door: the control port, opened when the arguments or Settings ask, wakes the window for a request.
    s.control_from_process(std::sync::Arc::clone(&wake));
    s.cowork_wake_with(wake);
    s.cowork_discover(true);
}

/// Opens the window on the sample house, in the system's language, and returns what the program exits with: `--version` and `--help` make no window
/// at all, and an option nobody knows is an error (2). With `--software` the window stays on Rune's CPU renderer (`RUNE_CPU_FIRST` overrides).
pub fn run() -> std::process::ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    // Before Rune reads the arguments (it answers `--help` with its own text) and before any App, window or GPU exists.
    if let Some(text) = cli::early(&args) {
        println!("{text}");
        return std::process::ExitCode::SUCCESS;
    }
    // Rune takes its own flags out first (`--snap`, `--tree`, `--script`); what is left is BIMCraft's to read.
    let rest: Vec<std::ffi::OsString> = rune::extra_args().iter().map(std::ffi::OsString::from).collect();
    if let Err(e) = cli::parse(&rest) {
        eprintln!("bimcraft: {e}\n\n{}", cli::USAGE);
        return std::process::ExitCode::from(2);
    }
    let cpu_first = software::mode(&args, std::env::var("BIMCRAFT_SOFTWARE").ok().as_deref());
    lang::set(lang::from_system());
    identity::apply();
    rune::App::new(AppSpec {
        on_key: Some(ui::on_key),
        poll: Some(ui::poll),
        setup: Some(setup),
        ..AppSpec::new(TITLE, size(), start, ui::view)
    })
    .cpu_first(cpu_first)
    .maximized(maximized())
    // A close, a macOS Quit and a file the system opens with the app ask first about unsaved changes (`ui/guard.rs`).
    .on_close_request(ui::guard::close_request)
    .on_quit_request(ui::guard::quit_request)
    .on_close(ui::guard::closed)
    .on_open_files(ui::guard::open_files)
    .on_quit(ui::control::on_quit)
    .run();
    std::process::ExitCode::SUCCESS
}
