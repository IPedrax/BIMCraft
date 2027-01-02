//! `bimcraft`: the BIMCraft desktop app.

// A release build on Windows is a window, not a console program: no console opens behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use bimcraft_i18n::ui_msg;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bimcraft_core::cad::DwgReader;
use bimcraft_core::engine::Session;
use bimcraft_core::sample::SAMPLE;
use bimcraft_ui_egui::control::Control;
use bimcraft_ui_egui::revit::{Importer, is_revit};
use bimcraft_ui_egui::{BimApp, Status, lang, software};
use serde_json::json;

mod headless;
mod startup;
mod wgpu_log;

const USAGE: &str = "USAGE: bimcraft [FILE] [--sample | --highrise | --tower] [--control PORT] [--bench SCENARIO [--bench-out FILE]]
       bimcraft [FILE] [--sample | --highrise | --tower] --cowork-host NAME [--save FILE]
  FILE       a .bimc project (or a .bimt or earlier .bimcraft) to open, a .bimf family, or an .ifc or .rvt (Revit) file to import
  --sample   start on the sample house
  --highrise start on the original 20-storey performance sample
  --tower    start on the 100-storey reference tower with its annotation (1.2 million elements)
  --control  let an agent work on this window's project: `bimcraft-cli mcp --connect PORT` (0: any free port). Only this
             machine can reach it, and the port and a token are in bridge.json beside the favorites. File > Settings >
             Agents opens it too, and may let agents only read the project
  --bench    run a scenario on the window and time its frames: steps a user takes, one a line (open, wait, zoom,
             pan, view, orbit, idle, screenshot, quit; `bimcraft_ui_egui::bench`), the report as JSON to --bench-out
  --cowork-host  host the project in Co-Work with no window, as NAME, on every address (port 41730, seen on the LAN, guests
             may edit): it prints the code and what happens, and saves the shared project to --save as it changes
  --version  the release

It looks for a newer version when it starts (File > Check for updates at startup switches that off).
Set BIMCRAFT_NO_UPDATE_CHECK=1 to stop update checks, BIMCRAFT_NO_NETWORK=1 to stop map downloads.";

/// What the desktop knows the app by: Wayland's app id and X11's window class, which a Linux desktop
/// matches to the `.desktop` file of that name for the window's icon, and the macOS bundle's identifier.
const APP_ID: &str = "io.github.ipedrax.bimcraft";

/// The arguments without `--control PORT`, and the port it names: a number, 0 for one that is free.
fn control_port(mut args: Vec<String>) -> Result<(Vec<String>, Option<u16>), String> {
    let Some(at) = args.iter().position(|a| a == "--control") else { return Ok((args, None)) };
    args.remove(at);
    let port = (at < args.len()).then(|| args.remove(at)).ok_or("--control needs a port")?;
    let port = port.parse().map_err(|_| format!("`{port}` is not a port: a number up to 65535, or 0 for one that is free"))?;
    Ok((args, Some(port)))
}

/// The arguments without `NAME VALUE`, and the value: none when `NAME` isn't there.
fn option(mut args: Vec<String>, name: &str) -> Result<(Vec<String>, Option<String>), String> {
    let Some(at) = args.iter().position(|a| a == name) else { return Ok((args, None)) };
    args.remove(at);
    let value = (at < args.len()).then(|| args.remove(at)).ok_or_else(|| format!("{name} needs a value"))?;
    Ok((args, Some(value)))
}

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

/// The machine's swap (a pagefile on Windows) and memory, which the window watches to say when it starts swapping.
fn pressure() -> Option<bimcraft_core::memory::Pressure> {
    let mut s = sysinfo::System::new().ok()?;
    s.refresh_memory();
    Some(bimcraft_core::memory::Pressure { swap_used: s.used_swap(), available: s.available_memory(), total: s.total_memory() })
}

/// On X11, drop the launcher's startup-notification token before egui-winit reads it.
///
/// `egui-winit` passes `XDG_ACTIVATION_TOKEN` / `DESKTOP_STARTUP_ID` to winit, whose X11
/// `remove_activation_token` writes `_NET_STARTUP_ID` as `STRING` instead of the `UTF8_STRING`
/// EWMH requires and sends `remove:`. GNOME Shell 46 rejects that and closes the window right
/// after it opens. The `.desktop` entry sets `StartupNotify=false`; this clears the token for
/// launchers and manual starts that still set it. Wayland's activation token is kept so the
/// compositor still grants focus to the first window.
#[cfg(target_os = "linux")]
fn drop_x11_startup_token() {
    let x11 = std::env::var("XDG_SESSION_TYPE").ok().as_deref() == Some("x11") || std::env::var_os("WAYLAND_DISPLAY").is_none();
    if x11 {
        winit::platform::startup_notify::reset_activation_token_env();
    }
}

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    drop_x11_startup_token();
    bimcraft_core::memory::install(meter());
    bimcraft_core::memory::install_pressure(pressure);
    // An update runs the installer from a copy of this program, once the app has exited: nothing else here applies to it.
    if let Some(finish) = bimcraft_update::install::parse(std::env::args_os().skip(1)) {
        return bimcraft_update::install::run(&finish);
    }
    // Started as the child that reads one DWG for a window (`bimcraft-dwg`): no window of its own.
    if let Some(code) = dwg_child(&std::env::args().skip(1).collect::<Vec<_>>()) {
        return code;
    }
    // The window's settings sit beside the favorites, in the folder the core finds for the user's own files: the theme,
    // the language picked, the ribbon and where the palettes are.
    let settings = bimcraft_core::favorites::default_path().map(|favorites| bimcraft_ui_egui::settings::beside(&favorites));
    let language = settings.as_deref().and_then(bimcraft_ui_egui::settings::language_in).unwrap_or_else(lang::from_env);
    // The window starts at the size it was left at; if that is too big for the screen the window brings itself within it (`window.rs`).
    let window = settings.as_deref().and_then(bimcraft_ui_egui::settings::window_in).unwrap_or_default();
    let taken = control_port(std::env::args().skip(1).collect()).and_then(|(args, control)| {
        let (args, bench) = option(args, "--bench")?;
        let (args, bench_out) = option(args, "--bench-out")?;
        let (args, cowork_host) = option(args, "--cowork-host")?;
        let (args, save) = option(args, "--save")?;
        if save.is_some() && cowork_host.is_none() {
            return Err("--save goes with --cowork-host".to_string());
        }
        let bench = bench
            .map(|path| bimcraft_ui_egui::bench::Bench::read(std::path::Path::new(&path), bench_out.map(PathBuf::from)))
            .transpose()?;
        let headless = cowork_host.map(|name| headless::Options::new(name, save.map(PathBuf::from)));
        Ok((args, control, bench, headless))
    });
    let (args, control, bench, headless) = match taken {
        Ok(taken) => taken,
        Err(e) => {
            eprintln!("bimcraft: {e}\n\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let mut session = Session::new();
    session.dwg = dwg_reader();
    // OpenStreetMap, when the user asks for them: none where the network is not wanted
    // (`BIMCRAFT_NO_NETWORK`, a Flatpak), and then the window says so. The cache sits beside the favorites.
    session.geo = bimcraft_geofetch::Geofetch::desktop(
        bimcraft_core::favorites::default_path().map(|favorites| bimcraft_geofetch::cache_dir(&favorites)),
        None,
    )
    .unwrap_or_else(|why| {
        eprintln!("bimcraft: no OpenStreetMap fetching: {why}");
        None
    });
    dwg_writer(&mut session);
    // A blank project starts in the interface's language: its levels named in it.
    if args.is_empty() {
        let _ = session.execute("new", &json!({"language": language.project().code()}));
    }
    let mut problem = None;
    let mut opened = Vec::new();
    // A Revit file takes minutes to read, so the window comes up first and reads it (`BimApp::open_later`): the last file wins.
    let mut later = None;
    let mut failed_project = None;
    for arg in &args {
        let done = match arg.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("{}", bimcraft_update::version_line(env!("CARGO_PKG_VERSION")));
                return ExitCode::SUCCESS;
            }
            "--sample" => session.script(SAMPLE).map(|_| ()),
            "--highrise" => session.execute("highrise", &json!({})).map(|_| ()),
            "--tower" => session.execute("tower", &json!({"annotation": true})).map(|_| ()),
            flag if flag.starts_with('-') => {
                eprintln!("bimcraft: unknown option `{flag}`\n\n{USAGE}");
                return ExitCode::FAILURE;
            }
            // A family opens in its own document, as a Revit file is read, once the window is up.
            file if is_revit(Path::new(file)) || bimcraft_core::files::is_family(Path::new(file)) => {
                later = Some(PathBuf::from(file));
                Ok(())
            }
            file => {
                later = None;
                // The arguments choose what the window starts on: the last file wins, as `--sample` before it did.
                let done = session.execute("open", &json!({ "path": file, "discard_current": true })).map(|_| ());
                if done.is_ok() {
                    opened.push(PathBuf::from(file));
                }
                done
            }
        };
        if done.is_err() && !arg.starts_with('-') && !arg.to_ascii_lowercase().ends_with(".ifc") {
            failed_project = Some(std::path::PathBuf::from(&arg));
        }
        problem = done.err().or(problem);
    }
    // No window: the project the arguments built is hosted in Co-Work until the program is stopped.
    if let Some(o) = headless {
        if let Some(e) = problem {
            eprintln!("bimcraft: {e}");
            return ExitCode::FAILURE;
        }
        let mut out = std::io::stdout();
        return match headless::serve(&mut session, &o, &mut out, &|| true, &mut |_, _| {}) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("bimcraft: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // From here the window is the point: what stops it is written down and said (`startup`), and a start that dies unseen
    // makes the next one try other graphics.
    let favorites = bimcraft_core::favorites::default_path();
    let files = favorites.as_deref().map(startup::Files::beside);
    let graphics = startup::begin(files.as_ref(), language);
    // wgpu's, egui-wgpu's and eframe's warnings (a frame dropped on a swap chain that timed out) go to the log too.
    if let Some(files) = &files {
        wgpu_log::install(files.log.clone());
    }
    // What the arguments built is where the user starts: nothing to undo, nothing unsaved, and checked as their commands left
    // it, so the first edit checks only what it changes.
    session.start_here();
    let mut app = BimApp::new(session);
    app.lang = language;
    let benching = bench.is_some();
    app.bench = bench;
    // The plugin folder is read on a thread of its own: the window comes up at once, and the plugins' tabs and commands
    // are in place a frame or two later (BIMCRAFT_PLUGINS overrides the folder; empty disables them).
    app.load_plugins_soon(bimcraft_plugin::default_folder());
    // Given nothing to open, the window opens on the start page.
    if args.is_empty() {
        app.show_start_page();
    }
    app.revit = revit_reader();
    // The user's PyAddins folder, beside the favorites: the Player's scripts and the PyAddins tab's buttons.
    if let Some(store) = bimcraft_pyaddins::Store::default_store() {
        app.use_pyaddins(store);
    }
    if let Some(file) = later {
        app.open_later(file);
    }
    if let Some(path) = settings {
        // The first time, a newcomer picks the window's layout, colours and keys; a benchmark's window is nobody's.
        let newcomer = !benching && bimcraft_ui_egui::settings::first_run(&path);
        app.use_settings(path);
        if newcomer {
            app.show_welcome();
        } else if !benching {
            app.start_animated_splash();
        }
    }
    // The recent files sit beside the favorites too; the files the arguments opened are the newest.
    if let Some(path) = &favorites {
        app.keep_recent_in(bimcraft_ui_egui::recent::beside(path));
        app.keep_templates_in(bimcraft_ui_egui::project_templates::beside(path));
        for file in &opened {
            app.note_recent(file);
        }
    }
    // An agent can work on the window's project through the control port, when it was started with one, or else when Settings >
    // Agents keeps it open; the bridge file, with its port and token, sits beside the favorites either way.
    app.use_bridge_file(bimcraft_core::bridge::entry_path());
    if let Some(port) = control {
        match Control::start(port, bimcraft_core::bridge::entry_path()) {
            Ok(control) => {
                eprintln!("bimcraft: an agent can work on this project: bimcraft-cli mcp --connect {}", control.entry.port);
                app.use_control(control);
            }
            Err(e) => problem = Some(format!("couldn't listen on port {port} for an agent: {e}")),
        }
    } else if let Err(e) = app.listen_as_kept() {
        problem = Some(e);
    }
    if let Some(text) = problem {
        app.status = Status { text, error: true, folders: Vec::new() };
    }
    // On Windows and Linux the window draws its own title bar (the app bar), unless the settings ask for the system's; macOS
    // keeps its own.
    app.own_title_bar = !cfg!(target_os = "macos");
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("BIMCraft")
        .with_decorations(!app.own_title_bar || app.system_title_bar)
        .with_app_id(APP_ID)
        .with_inner_size(window.size.unwrap_or([1440.0, 900.0]))
        .with_maximized(window.maximized)
        .with_min_inner_size(bimcraft_ui_egui::window::MIN_SIZE);
    // The logo, for the title bar and the taskbar.
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/app-icon/bimcraft-256.png")) {
        viewport = viewport.with_icon(icon);
    }
    let mut options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    // Windows' vsync held the window to a fraction of the screen's rate, so there the window presents without it and paces
    // itself (`bimcraft_ui_egui::pacing`).
    // The pacer also paces a window with no graphics card by its frames' cost, and any window to the user's limit.
    let pacing = bimcraft_ui_egui::pacing::system_policy();
    options.wgpu_options.surface.present_mode = pacing.start;
    let mut pacer = bimcraft_ui_egui::pacing::Pacer::default();
    pacer.monitor = pacing.paced;
    app.frames = Some(pacer);
    // The frames whose surface wgpu couldn't give are counted for the benchmark; what egui-wgpu does with them stays its own.
    let surface_status = std::sync::Arc::clone(&options.wgpu_options.on_surface_status);
    options.wgpu_options.on_surface_status = std::sync::Arc::new(move |status| {
        if bimcraft_ui_egui::pacing::counts_as_failure(status) {
            bimcraft_ui_egui::pacing::surface_failed();
        }
        surface_status(status)
    });
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    if let Some(backends) = graphics.backends() {
        setup.instance_descriptor.backends = backends;
    }
    // BIMCRAFT_SOFTWARE=1 draws on a software adapter (WARP on Windows), as a machine without a graphics card does.
    if bimcraft_ui_egui::pacing::software_asked() {
        if cfg!(windows) && std::env::var_os("WGPU_BACKEND").is_none() {
            setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
        }
        let log = files.as_ref().map(|f| f.log.clone());
        setup.native_adapter_selector = Some(std::sync::Arc::new(move |adapters, _surface| {
            let infos: Vec<_> = adapters.iter().map(eframe::wgpu::Adapter::get_info).collect();
            let found = bimcraft_ui_egui::pacing::software_choice(infos.iter().map(|i| (i.device_type, i.name.as_str())));
            if found.is_none()
                && let Some(log) = &log
            {
                startup::note(log, "BIMCRAFT_SOFTWARE: this system has no software adapter; drawing on the first adapter");
            }
            adapters.get(found.unwrap_or(0)).cloned().ok_or_else(|| "no graphics adapter".to_string())
        }));
    }
    // The buffers as big as the card has them, not the defaults: the 3D view draws models of any size.
    let asked = std::sync::Arc::clone(&setup.device_descriptor);
    setup.device_descriptor = std::sync::Arc::new(move |adapter| {
        let mut descriptor = asked(adapter);
        descriptor.required_limits = bimcraft_ui_egui::limits_for(adapter, descriptor.required_limits);
        // 64-bit atomics where the card has them, for the 3D view's points; a card without them draws them as quads.
        descriptor.required_features = bimcraft_ui_egui::features_for(adapter, descriptor.required_features);
        descriptor
    });
    // What draws the window: the processor where the machine has no graphics card (`bimcraft_ui_egui::software`), else eframe on
    // wgpu. BIMCRAFT_SOFTWARE asks for wgpu on a software adapter, to compare.
    // Settings > Performance > Drawing, as `use_settings` read it.
    let drawing = app.draw_on;
    let backends = setup.instance_descriptor.backends;
    let choice = if bimcraft_ui_egui::pacing::software_asked() {
        software::Choice { renderer: software::Renderer::Card, why: "BIMCRAFT_SOFTWARE asks for wgpu on a software adapter".into() }
    } else {
        let env = std::env::var("BIMCRAFT_RENDERER").ok();
        software::choose(env.as_deref(), drawing, graphics.software(), || software::adapters(backends))
    };
    if let Some(files) = &files {
        startup::note(
            &files.log,
            &format!(
                "drawing on the {}: {}",
                if choice.renderer == software::Renderer::Processor { "processor" } else { "graphics card" },
                choice.why
            ),
        );
    }
    // Where the desktop blends a window with what is behind it (macOS, Wayland) and a graphics card draws, a dialog's window is
    // see-through and painted round. eframe gives every window's surface the main window's choice, so the main window asks
    // for see-through pixels too, and is told to be opaque again on its first frame (`BimApp::round_windows`).
    app.round_windows = bimcraft_ui_egui::own_window::paints_round(
        bimcraft_ui_egui::own_window::Desktop::here(),
        choice.renderer == software::Renderer::Processor,
    );
    if app.round_windows {
        options.viewport = options.viewport.with_transparent(true);
    }
    options.wgpu_options.wgpu_setup = eframe::egui_wgpu::WgpuSetup::CreateNew(setup);
    // Registered before the window opens, to catch the event that launched the app from Finder, and
    // held until it closes.
    #[cfg(target_os = "macos")]
    let (_registration, inbox) = fmv_macos_events::Registration::install();
    let up = Up {
        failed_project,
        files: files.clone(),
        graphics,
        benching,
        #[cfg(target_os = "macos")]
        inbox,
    };
    let run = if choice.renderer == software::Renderer::Processor {
        // The processor's window paces itself to the monitor and to what its frames cost.
        if let Some(pacer) = app.frames.as_mut() {
            (pacer.monitor, pacer.software) = (true, true);
        }
        app.drawn_on_processor = Some(choice.why.clone());
        let why = choice.why;
        let start = move |app: &mut BimApp, ctx: &eframe::egui::Context| {
            up.window_up(app, ctx, &format!("drawn on the processor ({why})"));
        };
        software::window::run(app, options.viewport, Box::new(start))
    } else {
        let log = files.as_ref().map(|f| f.log.clone());
        // The update check runs on a thread of its own, started once the window exists: it never delays the start.
        let start = move |cc: &eframe::CreationContext| -> Result<Box<dyn eframe::App>, _> {
            let info = cc.wgpu_render_state.as_ref().map(|state| state.adapter.get_info());
            let adapter = info.as_ref().map(|info| {
                let kind = if bimcraft_ui_egui::pacing::software(info.device_type, &info.name) { ", software rendering" } else { "" };
                format!("{} ({:?}, {:?}{kind}, driver {} {})", info.name, info.backend, info.device_type, info.driver, info.driver_info)
            });
            up.window_up(&mut app, &cc.egui_ctx, adapter.as_deref().unwrap_or("no wgpu adapter"));
            if let (Some(log), Some(state)) = (log.as_ref(), cc.wgpu_render_state.as_ref()) {
                let by = bimcraft_ui_egui::points_drawn_by(state.device.features());
                startup::note(log, &format!("3D view's points: {by}"));
            }
            // No graphics card: the frames are paced by what they cost the processor, and the status bar says so.
            if let Some(info) = info.filter(|info| bimcraft_ui_egui::pacing::software(info.device_type, &info.name)) {
                app.software_rendering(&info.name);
            }
            // The 3D view may be drawn on the card egui draws on, if the user asks (Settings > Performance); it is made then.
            if let Some(state) = cc.wgpu_render_state.as_ref() {
                app.use_graphics_card(state);
            }
            Ok(Box::new(app))
        };
        eframe::run_native("BIMCraft", options, Box::new(start)).map_err(|e| e.to_string())
    };
    // The warnings held back are counted in the log.
    log::logger().flush();
    match run {
        Ok(()) => {
            startup::closed(files.as_ref(), graphics);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("bimcraft: {e}");
            if let Some(files) = &files {
                startup::note(&files.log, &format!("start failed on {} graphics: {e}", graphics.name()));
            }
            startup::tell(language, &e, files.as_ref());
            ExitCode::FAILURE
        }
    }
}

/// What a start does once its window is up, whatever draws it.
struct Up {
    failed_project: Option<PathBuf>,
    files: Option<startup::Files>,
    graphics: startup::Mark,
    benching: bool,
    #[cfg(target_os = "macos")]
    inbox: fmv_macos_events::Inbox,
}

impl Up {
    /// The window is up, drawn on `drawn_on`: the log says so, and the app's background work starts. The update check runs on a
    /// thread of its own: it never delays the start.
    fn window_up(self, app: &mut BimApp, ctx: &eframe::egui::Context, drawn_on: &str) {
        // The fonts before the first frame: set in a frame they'd rebuild the atlas after a discarded pass, and the stale atlas of a dialog's pass would be painted over it.
        app.prepare(ctx);
        app.enable_autosave(std::env::temp_dir().join("bimcraft-autosave"), ctx);
        if let Some(project) = self.failed_project {
            app.inspect_recovery(project);
        }
        #[cfg(target_os = "macos")]
        apple_events(app, ctx, self.inbox);
        startup::up(self.files.as_ref(), self.graphics, drawn_on);
        let repaint = ctx.clone();
        // The settings sit beside the favorites, in the folder the core finds for the user's own files.
        let prefs = bimcraft_core::favorites::default_path().map(|path| bimcraft_update::prefs::beside(&path));
        app.updates = bimcraft_update::Updater::desktop(prefs, move || repaint.request_repaint());
        // A benchmark asks nothing of the network.
        if let Some(updates) = app.updates.as_mut()
            && !self.benching
        {
            updates.check_at_startup();
        }
        // The assistant reaches the network only when the user gives it a key and sends a message (`bimcraft-assistant`).
        app.assistant.attach(std::sync::Arc::new(bimcraft_assistant::net::Ureq::new()));
        // The 3D mouse is read on a thread of its own too, which wakes the window as its cap moves.
        let repaint = ctx.clone();
        app.space_mouse = bimcraft_ui_egui::spacemouse::SpaceMouse::start(move || repaint.request_repaint());
    }
}

/// The DWG reader a session is given: `bimcraft-dwg`'s, which reads a drawing in a child process of this program, behind the
/// `dwg` feature. A build without it hands none, and a DWG says to save it as DXF.
#[cfg(feature = "dwg")]
fn dwg_reader() -> Option<DwgReader> {
    bimcraft_dwg::reader()
}

#[cfg(not(feature = "dwg"))]
fn dwg_reader() -> Option<DwgReader> {
    None
}

/// The DWG writer a session's exports are given: `bimcraft-dwg`'s, which writes a drawing in a child process of this program,
/// behind the `dwg` feature. A build without it leaves DWG listed as planned.
#[cfg(feature = "dwg")]
fn dwg_writer(session: &mut Session) {
    if let Some(w) = bimcraft_dwg::writer() {
        session.exports.register(w);
    }
}

#[cfg(not(feature = "dwg"))]
fn dwg_writer(_: &mut Session) {}

/// What this program does when it's started as the child that reads a DWG (`bimcraft_dwg::CHILD_ARG`): none when it isn't.
#[cfg(feature = "dwg")]
fn dwg_child(args: &[String]) -> Option<ExitCode> {
    bimcraft_dwg::child_main(args)
}

#[cfg(not(feature = "dwg"))]
fn dwg_child(_: &[String]) -> Option<ExitCode> {
    None
}

/// The reader of Revit files the window is given: `bimcraft-rvt`'s, which is Apache-2.0 only (docs/rvt-provenance.md) and so sits
/// behind the `rvt` feature. A build without it hands the window none, which then offers no `.rvt` and says why when given one.
#[cfg(feature = "rvt")]
fn revit_reader() -> Option<Importer> {
    Some(std::sync::Arc::new(|path: &Path| {
        let stem = path.file_stem().map_or_else(|| ui_msg!("Project").into(), |s| s.to_string_lossy().into_owned());
        bimcraft_rvt::import_path(path, &stem).map_err(|e| e.to_string())
    }))
}

#[cfg(not(feature = "rvt"))]
fn revit_reader() -> Option<Importer> {
    None
}

/// Finder, the Dock and Open With hand macOS apps their files, and the Dock its Quit, as Apple events,
/// not as arguments: the app reads them each frame, and one arriving wakes it.
#[cfg(target_os = "macos")]
fn apple_events(app: &mut BimApp, ctx: &eframe::egui::Context, inbox: fmv_macos_events::Inbox) {
    use bimcraft_ui_egui::OsEvent;
    use fmv_macos_events::Event;
    let ctx = ctx.clone();
    inbox.set_wake(move || ctx.request_repaint());
    app.os_events = Some(Box::new(move || {
        let mut events = Vec::new();
        for event in inbox.drain() {
            match event {
                Event::Open(paths) => events.extend(paths.into_iter().map(OsEvent::Open)),
                Event::Quit => events.push(OsEvent::Quit),
            }
        }
        events
    }));
}

#[cfg(test)]
#[cfg(feature = "rvt")]
mod tests {
    use super::*;

    #[test]
    fn the_reader_the_window_is_given_reads_a_revit_project_and_names_it_for_its_file() {
        let path = std::env::temp_dir().join(format!("bimcraft-desktop-rvt-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("Barn House.rvt");
        std::fs::write(&file, bimcraft_rvt::project_fixture::Project::new(2024).file()).unwrap();
        let read = revit_reader().expect("a build with the feature has a reader");
        let imported = read(&file).unwrap();
        assert_eq!((imported.model.name.as_str(), imported.schema.as_str()), ("Barn House", "Revit 2024"));
        // A file that is not Revit's is refused, in words, not a panic.
        std::fs::write(&file, b"not a Revit file").unwrap();
        assert!(read(&file).is_err());
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn what_the_reader_leaves_out_is_what_the_window_counts_as_left_out() {
        use bimcraft_rvt::project_fixture::{Lev, Project};
        let mut p = Project::new(2024);
        // One level the reader keeps, one inside a family and one with no name: two left out.
        p.levels = vec![
            Lev::new(10, "Level 1", 0.0),
            Lev { owner: Some(4321), ..Lev::new(11, "Inside", 5.0) },
            Lev { named: false, ..Lev::new(12, "x", 9.0) },
        ];
        let imported = bimcraft_rvt::import(&p.file(), "house").unwrap();
        let left: usize = imported.skipped.iter().filter_map(|n| bimcraft_ui_egui::revit::count_left_out(n)).sum();
        assert_eq!(left, 2, "{:?}", imported.skipped);
    }
}

#[cfg(test)]
mod control_tests {
    use super::control_port;

    fn control_args(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_control_port_is_taken_out_of_the_arguments_wherever_it_stands() {
        assert_eq!(control_port(control_args("house.bimcraft")), Ok((control_args("house.bimcraft"), None)));
        assert_eq!(control_port(control_args("--control 7000 house.bimcraft")), Ok((control_args("house.bimcraft"), Some(7000))));
        assert_eq!(
            control_port(control_args("house.bimcraft --sample --control 0")),
            Ok((control_args("house.bimcraft --sample"), Some(0)))
        );
        assert_eq!(
            control_port(control_args("--control 65535")),
            Ok((vec![], Some(65535))),
            "nothing else: the start page and a new project"
        );
        for bad in ["--control", "--control x", "--control 70000", "--control -1", "a --control"] {
            assert!(control_port(control_args(bad)).is_err(), "{bad}");
        }
    }
}
