//! File > Settings (Ctrl+,): the window's own settings, the user's and never a project's. They live in
//! `settings.json` beside the favorites and the update settings ([`beside`]), which the desktop's `main` hands the app
//! ([`BimApp::use_settings`]); a window that wasn't given the file (every test's) keeps them for as long as it's open.
//! What it keeps: the theme and whether the drawing stays light in a dark one, the user's own accent, panel, canvas and text colours,
//! the profile, the layout, interface language, ribbon, palettes, the
//! window's size, the background autosave interval, the colour High Contrast Point Clouds draws scans in, whether plans show the
//! origin marker and their view's name in the corner, the shortcuts the user made, and the control port
//! for agents (whether the window opens it, on which port, and whether agents may edit the project or only read it), and the
//! assistant's provider, model and, only if the user asks, key (scrambled, or encrypted under a passphrase: never as typed).
//! The pages for what is still to come (performance and graphics) show what they will hold, greyed out.

use crate::popup::Modal;

use bimcraft_i18n::msg;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use egui::{
    Align, Color32, ComboBox, Context, Grid, Id as UiId, Layout, Rect, RichText, Role, ScrollArea, Sense, Stroke, ThemePreference, Ui,
    WidgetInfo, pos2, vec2,
};
use serde_json::{Value, json};

use bimcraft_assistant::{Provider, Usage, model_ok, seal};

use crate::BimApp;
use crate::assistant::Secret;
use crate::dock::{Docking, Palette, Policy};
use crate::lang::{Lang, t, tf};
use crate::presets::{Discipline, Preset, hidden_from_json, panels_from_json, presets_from_json, tabs_from_json};
use crate::style::{GuideStyle, Profile, Scheme, pal};
use crate::updates::failed;

/// The settings file's name, in the folder of the favorites.
pub const FILE: &str = "settings.json";
/// The most of it that's read: a full set of 4096 bindings still fits.
const MAX_FILE: u64 = 1 << 20;
/// The most shortcuts of the user's own that are read back: the file is the user's, but also a hand's or a damage's.
pub const MAX_SHORTCUTS: usize = 4096;
/// The most actions a settings file may name.
pub const MAX_ACTIONS: usize = 512;

/// The settings file beside the favorites file at `favorites`.
pub fn beside(favorites: &Path) -> PathBuf {
    favorites.with_file_name(FILE)
}

/// The interface's language the settings file at `path` keeps, if it keeps one: a blank project starts in it.
pub fn language_in(path: &Path) -> Option<Lang> {
    read(path)?["language"].as_str().and_then(Lang::from_code)
}

/// Whether the window opens for the first time: no settings file at `path`, and no doubt about it (a folder that cannot be read is
/// no newcomer's). `main` opens the welcome then (`welcome.rs`).
pub fn first_run(path: &Path) -> bool {
    matches!(path.try_exists(), Ok(false))
}

/// How the window was left: its size in points and whether it was maximized.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    pub size: Option<[f32; 2]>,
    pub maximized: bool,
}

impl Window {
    /// The sizes believed: a window is never smaller than this, nor larger than the biggest screens.
    const SIZES: std::ops::RangeInclusive<f32> = 300.0..=16_000.0;

    fn to_json(self) -> Value {
        match self.size {
            Some([width, height]) => json!({"width": width, "height": height, "maximized": self.maximized}),
            None => json!({"maximized": self.maximized}),
        }
    }

    /// Reads back what [`to_json`](Self::to_json) wrote over `base`: whatever is missing, not a number or not a size a window can
    /// be keeps `base`'s.
    fn from_json(v: &Value, base: Window) -> Window {
        let side = |key: &str| v[key].as_f64().map(|n| n as f32).filter(|n| Self::SIZES.contains(n));
        Window {
            size: side("width").zip(side("height")).map(|(w, h)| [w, h]).or(base.size),
            maximized: v["maximized"].as_bool().unwrap_or(base.maximized),
        }
    }
}

/// Whether the settings file at `path` asks for the system's title bar, as `use_settings` reads it: `main` calls that before the
/// window opens, and builds the window from `BimApp::system_title_bar`. This reads the file alone, for the tests.
pub fn system_title_bar_in(path: &Path) -> bool {
    read(path).and_then(|v| v["system_title_bar"].as_bool()).unwrap_or(false)
}

/// What the settings file at `path` asks the window to be drawn on: `main` reads it before the window opens.
pub fn drawing_in(path: &Path) -> crate::software::Drawing {
    read(path).and_then(|v| v["drawing"].as_str().and_then(crate::software::Drawing::from_code)).unwrap_or_default()
}

/// The window the settings file at `path` keeps, if it keeps one: the app starts at its size.
pub fn window_in(path: &Path) -> Option<Window> {
    Some(Window::from_json(&read(path)?["window"], Window::default()))
}

/// What the settings file keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: ThemePreference,
    /// Keep the drawing light inside a dark interface. Only the dark theme has the choice: `from_json` drops it from any other.
    pub light_canvas: bool,
    /// Sheets drawn dark where the canvas is dark, on screen only; white when off, as they print.
    pub dark_sheets: bool,
    /// Edit Railing's cut across with its plain stretch left out (Detail), not the whole height (Full).
    pub railing_section_detail: bool,
    /// The Compact layout: the bars and palettes flush to the window's edges, not floating cards.
    pub compact: bool,
    pub profile: Profile,
    /// The chosen scheme and the user's accent.
    pub scheme: Scheme,
    pub accent: Option<[u8; 3]>,
    /// The user's own panel, canvas and text colours, over any scheme.
    pub panel_colour: Option<[u8; 3]>,
    pub canvas_colour: Option<[u8; 3]>,
    pub text_colour: Option<[u8; 3]>,
    /// The discipline the window is laid out for, the tabs, tools and panels taken out of it, and the presets (`presets.rs`).
    pub discipline: Discipline,
    pub tabs_hidden: BTreeSet<String>,
    pub tools_hidden: BTreeSet<String>,
    /// The ribbon panels taken out of the window (`tab:<tab>/<panel>`); palettes are the layout's own list.
    pub panels_hidden: BTreeSet<String>,
    pub presets: Vec<Preset>,
    pub language: Lang,
    pub ribbon_minimized: bool,
    pub docking: Docking,
    pub other_dock: Option<Docking>,
    pub autosave_minutes: u32,
    /// Draw the 3D view on the graphics card, when there is one.
    pub gpu_3d: bool,
    /// The most frames a second the window draws (`pacing::Limit`).
    pub frame_limit: crate::pacing::Limit,
    /// What the window is drawn on, from the next start (`software::Drawing`).
    pub drawing: crate::software::Drawing,
    /// Fill what the 3D view's section box cuts.
    pub cut_fills_3d: bool,
    /// The view house's roof, walls, door and window (House Colors).
    pub house_colours: crate::view_house::Colours,
    /// The gizmo in the corner of the project's 3D views and of the families', the view house or the triad.
    pub gizmos: crate::view_house::Gizmos,
    pub window: Window,
    /// What High Contrast Point Clouds fills a view's scans with.
    pub high_contrast: [u8; 3],
    /// What the caches of scans' indexes may take, MB, and how many of their points the 3D view draws: none for Auto.
    pub cloud_memory_mb: Option<u32>,
    pub cloud_points_3d: Option<u32>,
    /// The folder scans' indexes are kept in, and looked for in: none for beside each project.
    pub cloud_index_dir: Option<String>,
    /// Grid snapping applies to every view, using the active view's enabled lattice.
    pub grid_snapping: bool,
    /// Select Elements by Face, in a family document's plans and elevations: a face selects what it is of.
    pub select_by_face: bool,
    /// Drag Elements on Selection, beside it: a drag from the face of what isn't selected is that element's, and selects it.
    pub drag_on_selection: bool,
    /// Where a selected wall's temporary dimensions open: on the faces or centre lines their grips were last put on.
    pub wall_witnesses: bimcraft_core::placing::Habit,
    /// Select Pinned Elements (PE), in a family document: a click and a box take what is pinned.
    pub select_pinned: bool,
    /// The Dimension tools' Prefer: which of a wall's lines a click over it measures to.
    pub dim_prefer: bimcraft_core::dims::Prefer,
    /// How guides and the live drawing's aids are drawn: the refined look, or the classic one to compare it with.
    pub guide_style: GuideStyle,
    /// Colorized tabs: the switch and the colours assigned in order to open projects and families.
    pub tab_colors: crate::tabcolors::TabColors,
    /// Keep tabs of the same project next to each other (the tab right-click menu's checkbox).
    pub tab_groups: bool,
    /// Save and Save As write the project zipped (`bimcraft_core::bimc`): a much smaller file, slower to save and open.
    pub compressed_save: bool,
    /// The projects and templates the Asset Manager lists as libraries, and the one it showed last (none for BIMCraft's own).
    pub library_files: Vec<PathBuf>,
    pub library_shown: Option<PathBuf>,
    /// The plans' old origin marker (now the Internal Origin, Site's in Visibility/Graphics: kept so a settings file reads
    /// back as it was written), and the view's name in their corner, a working aid on the screen.
    pub origin_marker: bool,
    pub view_name: bool,
    /// The tool in hand drawn as a small symbol beside the pointer (`cursor.rs`).
    pub tool_symbol: bool,
    pub show_animated_splash: bool,
    /// The key held with the primary button to orbit a 3D view (Settings > Graphics), for a hand with no middle button.
    pub orbit_modifier: crate::orbit::OrbitModifier,
    /// What two fingers on a trackpad do over a view (Settings > Mouse and Trackpad).
    pub two_fingers: crate::scrolling::TwoFingers,
    /// What a double click on an element edits (Settings > Mouse and Trackpad).
    pub double_click: crate::double_click::Edits,
    /// Show the unit beside a dimensional value in Properties, family parameters and Family Types.
    pub show_units: bool,
    /// The shortcuts: chords and sequences, many per action, saved as a full effective set.
    pub shortcuts: crate::shortcuts::Config,
    /// The system's title bar rather than the window's own, where the window can draw its own.
    pub system_title_bar: bool,
    /// Agents: the window opens the control port (on `agents_port`, 0 for any free one), and they may edit or only read.
    pub agents_listen: bool,
    pub agents_port: u16,
    pub agents_edit: bool,
    /// Agents may move what the window shows.
    pub agents_show: bool,
    /// The Assistant's provider and model, and the key if the user asked for it to be kept: scrambled or under a passphrase (`seal`), never as typed.
    pub assistant_provider: Provider,
    pub assistant_model: String,
    pub assistant_sealed: Option<String>,
    /// Tokens the providers counted, by the project's file (none for one not yet saved): `usage_from` reads them back.
    pub assistant_usage: BTreeMap<String, Usage>,
    /// Co-Work: the name the others see, where a host listens, whether it is visible on the network, whether guests may edit.
    pub cowork: crate::cowork::Prefs,
}

impl Settings {
    /// The Assistant's part of the file: the key only as sealed, and the token counts only once there are any.
    fn assistant_json(&self) -> Value {
        let mut v = json!({"provider": self.assistant_provider.key(), "model": self.assistant_model, "key_sealed": self.assistant_sealed});
        if !self.assistant_usage.is_empty() {
            v["usage"] =
                self.assistant_usage.iter().map(|(k, u)| (k.clone(), json!([u.input, u.output]))).collect::<serde_json::Map<_, _>>().into();
        }
        v
    }

    pub fn to_json(&self) -> Value {
        let theme = match self.theme {
            ThemePreference::Dark => "dark",
            ThemePreference::Light => "light",
            ThemePreference::System => "system",
        };
        let tab_colors = self.tab_colors.to_json();
        let mut settings = json!({
            "theme": theme,
            "light_canvas": self.light_canvas,
            "dark_sheets": self.dark_sheets,
            "railing_section_detail": self.railing_section_detail,
            "layout": if self.compact { "compact" } else { "floating" },
            "profile": self.profile.code(),
            "scheme": self.scheme.code(),
            "accent": self.accent,
            "panel_colour": self.panel_colour,
            "canvas_colour": self.canvas_colour,
            "text_colour": self.text_colour,
            "discipline": self.discipline.code(),
            "tools_hidden": self.tools_hidden,
            "panels_hidden": self.panels_hidden,
            "presets": self.presets.iter().map(Preset::to_json).collect::<Vec<_>>(),
            "language": self.language.code(),
            "ribbon_minimized": self.ribbon_minimized,
            "palettes": self.docking.to_json(&Palette::known()),
            "autosave_minutes": self.autosave_minutes,
            "gpu_3d": self.gpu_3d,
            "frame_limit": self.frame_limit.to_json(),
            "drawing": self.drawing.code(),
            "cut_fills_3d": self.cut_fills_3d,
            "view_house": self.house_colours.to_json(),
            "view_gizmo": self.gizmos.to_json(),
            "window": self.window.to_json(),
            "high_contrast": self.high_contrast,
            "point_clouds": {"memory_mb": self.cloud_memory_mb, "points_3d": self.cloud_points_3d, "index_dir": self.cloud_index_dir},
            "grid_snapping": self.grid_snapping,
            "guide_style": self.guide_style.code(),
            "tab_colors": tab_colors,
            "tab_groups": self.tab_groups,
            "compressed_save": self.compressed_save,
            "libraries": {"files": self.library_files, "shown": self.library_shown},
            "origin_marker": self.origin_marker,
            "view_name": self.view_name,
            "tool_symbol": self.tool_symbol,
            "show_animated_splash": self.show_animated_splash,
            "orbit_modifier": self.orbit_modifier.key(),
            "two_fingers": self.two_fingers.key(),
            "double_click": self.double_click.to_json(),
            "show_units": self.show_units,
            "shortcuts": self.shortcuts.to_json(),
            "system_title_bar": self.system_title_bar,
            "agents": {"listen": self.agents_listen, "port": self.agents_port, "edit": self.agents_edit, "show": self.agents_show},
            // The key, only when the user asked for it to be kept, and then only sealed.
            "assistant": self.assistant_json(),
            "cowork": self.cowork.to_json(),
        });
        settings["tabs_hidden"] = json!(self.tabs_hidden);
        if let Some(other) = &self.other_dock {
            settings["alternate_palettes"] = other.to_json(&Palette::known());
        }
        settings["select_by_face"] = Value::Bool(self.select_by_face);
        settings["drag_on_selection"] = Value::Bool(self.drag_on_selection);
        settings["witness_lines"] = json!({"wall": self.wall_witnesses});
        settings["select_pinned"] = Value::Bool(self.select_pinned);
        settings["dimension_prefer"] = json!(self.dim_prefer.key());
        settings
    }

    /// Reads back what [`to_json`](Self::to_json) wrote over `base`: whatever is missing or not understood keeps
    /// `base`'s.
    pub fn from_json(v: &Value, base: Settings) -> Settings {
        let theme = match v["theme"].as_str() {
            Some("dark") => ThemePreference::Dark,
            Some("light") => ThemePreference::Light,
            Some("system") => ThemePreference::System,
            _ => base.theme,
        };
        // A colour of the user's: none (the scheme's) when the file has one this can't read.
        let own = |key: &str, base: Option<[u8; 3]>| if v.get(key).is_some() { colour(&v[key]) } else { base };
        Settings {
            theme,
            light_canvas: theme == ThemePreference::Dark && v["light_canvas"].as_bool().unwrap_or(base.light_canvas),
            dark_sheets: v["dark_sheets"].as_bool().unwrap_or(base.dark_sheets),
            railing_section_detail: v["railing_section_detail"].as_bool().unwrap_or(base.railing_section_detail),
            compact: match v["layout"].as_str() {
                Some("compact") => true,
                Some("floating") => false,
                _ => base.compact,
            },
            profile: v["profile"].as_str().and_then(Profile::from_code).unwrap_or(base.profile),
            scheme: v["scheme"].as_str().and_then(Scheme::from_code).unwrap_or(base.scheme),
            accent: own("accent", base.accent),
            panel_colour: own("panel_colour", base.panel_colour),
            canvas_colour: own("canvas_colour", base.canvas_colour),
            text_colour: own("text_colour", base.text_colour),
            discipline: v["discipline"].as_str().and_then(Discipline::from_code).unwrap_or(base.discipline),
            tabs_hidden: if v["tabs_hidden"].is_array() { tabs_from_json(&v["tabs_hidden"]) } else { base.tabs_hidden },
            tools_hidden: if v["tools_hidden"].is_array() { hidden_from_json(&v["tools_hidden"]) } else { base.tools_hidden },
            panels_hidden: if v["panels_hidden"].is_array() { panels_from_json(&v["panels_hidden"]) } else { base.panels_hidden },
            presets: if v["presets"].is_array() { presets_from_json(&v["presets"]) } else { base.presets },
            language: v["language"].as_str().and_then(Lang::from_code).unwrap_or(base.language),
            ribbon_minimized: v["ribbon_minimized"].as_bool().unwrap_or(base.ribbon_minimized),
            other_dock: v["alternate_palettes"]
                .is_object()
                .then(|| Docking::from_json(&v["alternate_palettes"], Policy::Live, &Palette::known())),
            docking: if v["palettes"].is_object() {
                Docking::from_json(&v["palettes"], Policy::Live, &Palette::known())
            } else if v["profile"] == "archicad" {
                Docking::archicad()
            } else {
                base.docking
            },
            autosave_minutes: v["autosave_minutes"].as_u64().filter(|n| *n <= 120).map_or(base.autosave_minutes, |n| n as u32),
            gpu_3d: v["gpu_3d"].as_bool().unwrap_or(base.gpu_3d),
            frame_limit: crate::pacing::Limit::from_json(&v["frame_limit"]).unwrap_or(base.frame_limit),
            drawing: v["drawing"].as_str().and_then(crate::software::Drawing::from_code).unwrap_or(base.drawing),
            cut_fills_3d: v["cut_fills_3d"].as_bool().unwrap_or(base.cut_fills_3d),
            house_colours: crate::view_house::Colours::from_json(&v["view_house"], base.house_colours),
            gizmos: crate::view_house::Gizmos::from_json(&v["view_gizmo"], base.gizmos),
            window: Window::from_json(&v["window"], base.window),
            high_contrast: colour(&v["high_contrast"]).unwrap_or(base.high_contrast),
            cloud_memory_mb: auto_or(&v["point_clouds"], "memory_mb", MEMORY_MB, base.cloud_memory_mb),
            cloud_points_3d: auto_or(&v["point_clouds"], "points_3d", POINTS_3D, base.cloud_points_3d),
            cloud_index_dir: match &v["point_clouds"]["index_dir"] {
                serde_json::Value::Null => None,
                serde_json::Value::String(d) if !d.trim().is_empty() && d.len() <= 4096 => Some(d.clone()),
                _ => base.cloud_index_dir.clone(),
            },
            grid_snapping: v["grid_snapping"].as_bool().unwrap_or(base.grid_snapping),
            guide_style: v["guide_style"].as_str().and_then(GuideStyle::from_code).unwrap_or(base.guide_style),
            tab_colors: crate::tabcolors::TabColors::from_json(&v["tab_colors"], base.tab_colors),
            tab_groups: v["tab_groups"].as_bool().unwrap_or(base.tab_groups),
            compressed_save: v["compressed_save"].as_bool().unwrap_or(base.compressed_save),
            library_files: match v["libraries"]["files"].as_array() {
                Some(files) => files.iter().filter_map(Value::as_str).map(PathBuf::from).collect(),
                None => base.library_files,
            },
            library_shown: v["libraries"]["shown"].as_str().map(PathBuf::from),
            select_by_face: v["select_by_face"].as_bool().unwrap_or(base.select_by_face),
            drag_on_selection: v["drag_on_selection"].as_bool().unwrap_or(base.drag_on_selection),
            wall_witnesses: serde_json::from_value(v["witness_lines"]["wall"].clone()).unwrap_or(base.wall_witnesses),
            select_pinned: v["select_pinned"].as_bool().unwrap_or(base.select_pinned),
            dim_prefer: v["dimension_prefer"].as_str().and_then(bimcraft_core::dims::Prefer::from_key).unwrap_or(base.dim_prefer),
            origin_marker: v["origin_marker"].as_bool().unwrap_or(base.origin_marker),
            view_name: v["view_name"].as_bool().unwrap_or(base.view_name),
            tool_symbol: v["tool_symbol"].as_bool().unwrap_or(base.tool_symbol),
            show_animated_splash: v["show_animated_splash"].as_bool().unwrap_or(false),
            orbit_modifier: v["orbit_modifier"].as_str().and_then(crate::orbit::OrbitModifier::from_key).unwrap_or(base.orbit_modifier),
            two_fingers: v["two_fingers"].as_str().and_then(crate::scrolling::TwoFingers::from_key).unwrap_or(base.two_fingers),
            double_click: crate::double_click::Edits::from_json(&v["double_click"], base.double_click),
            show_units: v["show_units"].as_bool().unwrap_or(base.show_units),
            shortcuts: if v["profile"] == "archicad" && !v["shortcuts"].is_object() {
                crate::shortcuts::Config::defaults(crate::shortcuts::Profile::Archicad)
            } else {
                shortcuts_from(&v["shortcuts"], base.shortcuts)
            },
            system_title_bar: v["system_title_bar"].as_bool().unwrap_or(base.system_title_bar),
            agents_listen: v["agents"]["listen"].as_bool().unwrap_or(base.agents_listen),
            agents_port: v["agents"]["port"].as_u64().and_then(|p| u16::try_from(p).ok()).unwrap_or(base.agents_port),
            agents_edit: v["agents"]["edit"].as_bool().unwrap_or(base.agents_edit),
            agents_show: v["agents"]["show"].as_bool().unwrap_or(base.agents_show),
            assistant_provider: v["assistant"]["provider"].as_str().and_then(Provider::from_key).unwrap_or(base.assistant_provider),
            assistant_model: v["assistant"]["model"].as_str().filter(|m| model_ok(m)).map_or(base.assistant_model, str::to_string),
            // A text that is no sealed key (a damaged file, a hand's edit, the plain key an earlier build kept) is none.
            assistant_sealed: match v["assistant"].get("key_sealed") {
                None => base.assistant_sealed,
                Some(sealed) => sealed.as_str().filter(|s| seal::well_formed(s)).map(str::to_string),
            },
            assistant_usage: usage_from(&v["assistant"]["usage"], base.assistant_usage),
            cowork: crate::cowork::Prefs::from_json(&v["cowork"], base.cowork),
        }
    }
}

/// The token counts a settings file holds: an object of project path to [in, out], at most `MAX_PROJECTS` of them (one that is not
/// that is left out). Not an object leaves `base`'s.
fn usage_from(v: &Value, base: BTreeMap<String, Usage>) -> BTreeMap<String, Usage> {
    let Some(map) = v.as_object() else { return base };
    map.iter()
        .filter(|(k, _)| k.len() <= 4096)
        .filter_map(|(k, v)| Some((k.clone(), Usage { input: v.get(0)?.as_u64()?, output: v.get(1)?.as_u64()? })))
        .take(crate::assistant::MAX_PROJECTS + 1)
        .collect()
}

/// The shortcuts a settings file holds: version 2 keeps its full set; an old object of key to
/// action is migrated over the base profile.
fn shortcuts_from(v: &Value, base: crate::shortcuts::Config) -> crate::shortcuts::Config {
    if v.is_object() { crate::shortcuts::Config::from_json(v, &base) } else { base }
}

/// What the Point cloud memory setting may be, MB, and the Points drawn in 3D.
pub(crate) const MEMORY_MB: std::ops::RangeInclusive<u32> = 64..=262_144;
pub(crate) const POINTS_3D: std::ops::RangeInclusive<u32> = 100_000..=200_000_000;

/// A setting of `v[key]` that is Auto (null) or a number in `range`: what is missing or out of range keeps `base`'s.
fn auto_or(v: &Value, key: &str, range: std::ops::RangeInclusive<u32>, base: Option<u32>) -> Option<u32> {
    match v.get(key) {
        Some(Value::Null) => None,
        Some(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| range.contains(n)).map_or(base, Some),
        None => base,
    }
}

/// `[r, g, b]`, each 0 to 255: a colour; anything else, none.
fn colour(v: &Value) -> Option<[u8; 3]> {
    let parts: Vec<u8> = v.as_array()?.iter().map(|c| c.as_u64().and_then(|c| u8::try_from(c).ok())).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// The settings file as JSON: none if it isn't there, is too big or isn't JSON.
fn read(path: &Path) -> Option<Value> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(MAX_FILE + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > MAX_FILE {
        return None;
    }
    serde_json::from_str(&text).ok()
}

/// Writes the settings file, its folder made if need be, through a file beside it so a crash never leaves half of one.
fn write(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&settings.to_json()).map_err(|e| e.to_string())?;
    let staged = path.with_extension("json.new");
    std::fs::write(&staged, text).map_err(|e| e.to_string())?;
    std::fs::rename(&staged, path).map_err(|e| e.to_string())
}

/// The height of the Settings window's body, and the width of its rail of pages.
const SIZE: f32 = 520.0;
const RAIL: f32 = 177.0;

/// A page of the Settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Interface,
    Hand,
    Performance,
    Graphics,
    Rendering,
    Files,
    Templates,
    Agents,
    Assistant,
    Cowork,
    Updates,
}

impl Page {
    pub const ALL: [Page; 11] = [
        Page::Interface,
        Page::Hand,
        Page::Performance,
        Page::Graphics,
        Page::Rendering,
        Page::Files,
        Page::Templates,
        Page::Agents,
        Page::Assistant,
        Page::Cowork,
        Page::Updates,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Page::Interface => "User Interface",
            Page::Hand => msg!("Mouse and Trackpad"),
            Page::Performance => msg!("Performance"),
            Page::Graphics => "Graphics",
            Page::Rendering => msg!("Rendering"),
            Page::Files => msg!("Files"),
            Page::Templates => msg!("Templates"),
            Page::Agents => msg!("Agents"),
            Page::Assistant => msg!("Assistant"),
            Page::Cowork => msg!("Co-Work"),
            Page::Updates => msg!("Updates"),
        }
    }
}

/// A precision a project's lengths are shown at: rounded before the point (`Before`: 1 is 10, 2 is 100, 3 is 1000), whole
/// (`Whole`), or so many places after it (`After`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Precision {
    Before(u8),
    Whole,
    After(u8),
}

/// The choices the Decimal Places list offers in `units`: rounding to 10, 100 and 1000, whole ones, then each count of
/// places after the point it allows.
pub(crate) fn precision_choices(units: bimcraft_core::units::Units) -> Vec<Precision> {
    use bimcraft_core::units::Units;
    if matches!(units, Units::Inches | Units::FeetInches) {
        // Fractions of an inch, from a whole inch to a sixteenth.
        return (0..=4).map(Precision::After).collect();
    }
    let Some(range) = units.decimals() else { return Vec::new() };
    let mut out = vec![Precision::Before(1), Precision::Before(2), Precision::Before(3), Precision::Whole];
    out.extend((1..=*range.end()).map(Precision::After));
    out
}

/// What a model holds now, as a [`Precision`]: its rounding before the point, whole ones, or its places after it.
pub(crate) fn precision_of(m: &bimcraft_core::model::Model) -> Precision {
    use bimcraft_core::units::Units;
    if matches!(m.units, Units::Inches | Units::FeetInches) {
        return Precision::After(m.decimals.unwrap_or(4).min(4));
    }
    if let Some(digits) = m.rounding {
        Precision::Before(digits)
    } else if m.decimals == Some(0) || (m.decimals.is_none() && m.units.fewest() == Some(0)) {
        Precision::Whole
    } else {
        // A unit whose fewest places is 0 (millimetres) is whole; any other has at least one.
        Precision::After(m.decimals.or_else(|| m.units.fewest()).unwrap_or(1).max(1))
    }
}

/// A precision as the list writes it: `1000`, `100`, `10`, `1`, `0.0`, `0.00`, with the unit only when the user's setting
/// shows units in values.
pub(crate) fn precision_label(units: bimcraft_core::units::Units, show_units: bool, precision: Precision) -> String {
    use bimcraft_core::units::Units;
    if matches!(units, Units::Inches | Units::FeetInches)
        && let Precision::After(digits) = precision
    {
        let number = if digits == 0 { "1".to_string() } else { format!("1/{}", 1u32 << digits.min(10)) };
        return if show_units { format!("{number}\"") } else { number };
    }
    let number = match precision {
        Precision::Before(digits) => format!("{}", 10u64.pow(u32::from(digits))),
        Precision::Whole => "1".to_string(),
        Precision::After(0) => "1".to_string(),
        Precision::After(digits) => format!("0.{}", "0".repeat(usize::from(digits))),
    };
    if !show_units {
        return number;
    }
    match units {
        bimcraft_core::units::Units::Millimetres | bimcraft_core::units::Units::Centimetres | bimcraft_core::units::Units::Metres => {
            format!("{number} {}", units.name())
        }
        bimcraft_core::units::Units::Feet => format!("{number}'"),
        bimcraft_core::units::Units::Inches => format!("{number}\""),
        bimcraft_core::units::Units::FeetInches => number,
    }
}

/// The `units` command's parameters for a precision.
pub(crate) fn precision_params(precision: Precision) -> Value {
    match precision {
        Precision::Before(digits) => json!({"rounding": digits, "decimals": 0}),
        Precision::Whole => json!({"rounding": null, "decimals": 0}),
        Precision::After(digits) => json!({"rounding": null, "decimals": digits}),
    }
}

/// A theme the user can pick: light or dark, whether the canvas stays light in a dark one, and a preset's colours.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ThemeChoice {
    pub label: &'static str,
    pub theme: ThemePreference,
    pub light_canvas: bool,
    pub scheme: Scheme,
}

impl ThemeChoice {
    const fn own(label: &'static str, theme: ThemePreference, light_canvas: bool) -> ThemeChoice {
        ThemeChoice { label, theme, light_canvas, scheme: Scheme::Own }
    }

    /// DTG's colours, in its light or its dark.
    const fn dtg(label: &'static str, theme: ThemePreference) -> ThemeChoice {
        ThemeChoice { label, theme, light_canvas: false, scheme: Scheme::Dtg }
    }

    /// One of `Scheme::DARK_PRESETS`: picked, it puts the window dark in its colours.
    const fn preset(scheme: Scheme) -> ThemeChoice {
        ThemeChoice { label: scheme.name(), theme: ThemePreference::Dark, light_canvas: false, scheme }
    }

    /// What it is called: a preset by its name alone, which is never translated, and DTG with its light or dark after it.
    pub(crate) fn name(self) -> String {
        match self.scheme {
            Scheme::Own => t(self.label).to_owned(),
            Scheme::Dtg => format!("{} {}", self.scheme.name(), t(self.label)),
            Scheme::Dracula | Scheme::Midnight | Scheme::Amoled => self.label.to_owned(),
        }
    }

    /// Whether the window, in `theme`, with its canvas light or not and in `scheme`, wears this one.
    pub(crate) fn is(self, (theme, light_canvas, scheme): (ThemePreference, bool, Scheme)) -> bool {
        self.scheme == scheme && self.theme == theme && (scheme != Scheme::Own || self.light_canvas == light_canvas)
    }
}

/// The themes, as Settings, the View tab's popup and the welcome list them.
pub(crate) const THEMES: [ThemeChoice; 9] = [
    ThemeChoice::own(msg!("As the System"), ThemePreference::System, false),
    ThemeChoice::own(msg!("Light"), ThemePreference::Light, false),
    ThemeChoice::own(msg!("Dark"), ThemePreference::Dark, false),
    ThemeChoice::own(msg!("Dark UI, Light Canvas"), ThemePreference::Dark, true),
    ThemeChoice::dtg(msg!("Light"), ThemePreference::Light),
    ThemeChoice::dtg(msg!("Dark"), ThemePreference::Dark),
    ThemeChoice::preset(Scheme::Dracula),
    ThemeChoice::preset(Scheme::Midnight),
    ThemeChoice::preset(Scheme::Amoled),
];

impl BimApp {
    /// Puts the interface in `lang`. The fonts with the hanzi and the Hangul are already behind the window's own, whatever it
    /// speaks. Chinese needs its glyphs: where the system has none the language stays as it was, and the status says why.
    pub(crate) fn set_lang(&mut self, ctx: &Context, lang: Lang) {
        let hanzi = crate::lang::use_cjk_font(ctx, self.font_finder);
        if lang.is_chinese() && !hanzi {
            self.status = failed(t(crate::lang::NO_CHINESE_FONT).to_string());
        } else {
            self.lang = lang;
        }
    }

    /// Keeps the settings in `path`: what it holds now, and from now on what changes.
    pub fn use_settings(&mut self, path: PathBuf) {
        let now = self.settings_now(ThemePreference::System);
        let raw = read(&path);
        // An old key-to-action object is migrated to version 2, and the file is written back.
        let migrating = raw
            .as_ref()
            .and_then(|v| v.get("shortcuts"))
            .and_then(Value::as_object)
            .is_some_and(|o| o.get("version").and_then(Value::as_u64) != Some(2));
        let kept = match raw {
            Some(v) => Settings::from_json(&v, now),
            None => now,
        };
        (self.lang, self.ribbon_min, self.docking) = (kept.language, kept.ribbon_minimized, kept.docking.clone());
        (self.compact, self.profile, self.discipline) = (kept.compact, kept.profile, kept.discipline);
        self.tabs_hidden = kept.tabs_hidden.clone();
        (self.scheme, self.accent) = (kept.scheme, kept.accent);
        (self.panel_colour, self.canvas_colour, self.text_colour) = (kept.panel_colour, kept.canvas_colour, kept.text_colour);
        (self.tools_hidden, self.presets) = (kept.tools_hidden.clone(), kept.presets.clone());
        self.panels_hidden = kept.panels_hidden.clone();
        self.theme_wanted = Some(kept.theme);
        self.light_canvas = kept.light_canvas;
        self.dark_sheets = kept.dark_sheets;
        self.railing_section_detail = kept.railing_section_detail;
        self.autosave.interval_minutes = kept.autosave_minutes;
        self.card.wanted = kept.gpu_3d;
        self.frame_limit = kept.frame_limit;
        self.draw_on = kept.drawing;
        self.cut_fills_3d = kept.cut_fills_3d;
        self.house_colours = kept.house_colours;
        self.gizmos = kept.gizmos;
        self.window.kept = kept.window;
        self.scan_contrast = kept.high_contrast;
        (self.scan_memory_mb, self.scan_points) = (kept.cloud_memory_mb, kept.cloud_points_3d);
        self.use_scan_memory();
        self.session.index_dir = kept.cloud_index_dir.as_ref().map(std::path::PathBuf::from);
        self.grid_snapping = kept.grid_snapping;
        self.guide_style = kept.guide_style;
        self.tab_colors = kept.tab_colors.clone();
        self.tab_groups = kept.tab_groups;
        self.compressed_save = kept.compressed_save;
        (self.library_files, self.library_shown) = (kept.library_files.clone(), kept.library_shown.clone());
        (self.select_by_face, self.drag_on_selection) = (kept.select_by_face, kept.drag_on_selection);
        self.select_pinned = kept.select_pinned;
        self.dim_prefer = kept.dim_prefer;
        self.wall_witnesses = kept.wall_witnesses;
        (self.show_origin, self.show_view_name) = (kept.origin_marker, kept.view_name);
        self.tool_symbol = kept.tool_symbol;
        self.show_animated_splash = kept.show_animated_splash;
        self.orbit_modifier = kept.orbit_modifier;
        self.two_fingers = kept.two_fingers;
        self.double_click = kept.double_click;
        self.show_units = kept.show_units;
        self.ac.other_dock = kept.other_dock.clone();
        self.shortcuts = crate::shortcuts::Shortcuts::from_config(&kept.shortcuts);
        self.shortcut_presets = kept.shortcuts.presets.clone();
        self.active_shortcut_preset = kept.shortcuts.active_preset.clone();
        crate::shortcuts::publish(&self.shortcuts);
        self.system_title_bar = kept.system_title_bar;
        (self.agents.listen, self.agents.port) = (kept.agents_listen, kept.agents_port);
        (self.agents.edit, self.agents.show) = (kept.agents_edit, kept.agents_show);
        self.cowork_prefs = kept.cowork.clone();
        let a = &mut self.assistant;
        (a.provider, a.model, a.sealed) = (kept.assistant_provider, kept.assistant_model.clone(), kept.assistant_sealed.clone());
        a.usage = kept.assistant_usage.clone();
        // A saved key is opened for the session, unless it is under a passphrase: then it stays locked until the user types it. One this build
        // cannot open (another kind of build saved it, or the file was changed) is forgotten, and the user types it again.
        (a.protect, a.key_saved) = (false, false);
        match a.sealed.as_deref() {
            Some(sealed) if seal::needs_passphrase(sealed) => (a.remember, a.protect) = (true, true),
            Some(sealed) => match seal::open(sealed) {
                Ok(key) => (a.key, a.remember, a.key_saved) = (Secret(key), true, true),
                Err(_) => (a.sealed, a.remember) = (None, false),
            },
            None => a.remember = false,
        }
        self.settings_kept = if migrating { None } else { Some(kept) };
        self.settings_path = Some(path);
    }

    /// Lets the 3D view be drawn on the card `state` is the window's, when the user asks (Settings > Performance).
    pub fn use_graphics_card(&mut self, state: &eframe::egui_wgpu::RenderState) {
        self.card.set_device(state);
    }

    /// The bindings and the presets as the settings file keeps them: the current set, the user's
    /// snapshots, and the preset the set came from.
    fn shortcuts_config(&self) -> crate::shortcuts::Config {
        let mut config = self.shortcuts.to_config();
        config.presets = self.shortcut_presets.clone();
        config.active_preset = self.active_shortcut_preset.clone();
        config
    }

    pub(crate) fn settings_now(&self, theme: ThemePreference) -> Settings {
        Settings {
            theme,
            light_canvas: self.light_canvas,
            dark_sheets: self.dark_sheets,
            railing_section_detail: self.railing_section_detail,
            compact: self.compact,
            profile: self.profile,
            scheme: self.scheme,
            accent: self.accent,
            panel_colour: self.panel_colour,
            canvas_colour: self.canvas_colour,
            text_colour: self.text_colour,
            discipline: self.discipline,
            tabs_hidden: self.tabs_hidden.clone(),
            tools_hidden: self.tools_hidden.clone(),
            panels_hidden: self.panels_hidden.clone(),
            presets: self.presets.clone(),
            language: self.lang,
            ribbon_minimized: self.ribbon_min,
            docking: self.docking.clone(),
            other_dock: self.ac.other_dock.clone(),
            autosave_minutes: self.autosave.interval_minutes,
            gpu_3d: self.card.wanted,
            frame_limit: self.frame_limit,
            drawing: self.draw_on,
            cut_fills_3d: self.cut_fills_3d,
            house_colours: self.house_colours,
            gizmos: self.gizmos,
            window: self.window.kept,
            high_contrast: self.scan_contrast,
            cloud_memory_mb: self.scan_memory_mb,
            cloud_points_3d: self.scan_points,
            cloud_index_dir: self.session.index_dir.as_ref().map(|d| d.to_string_lossy().into_owned()),
            grid_snapping: self.grid_snapping,
            guide_style: self.guide_style,
            tab_colors: self.tab_colors.clone(),
            tab_groups: self.tab_groups,
            compressed_save: self.compressed_save,
            library_files: self.library_files.clone(),
            library_shown: self.library_shown.clone(),
            select_by_face: self.select_by_face,
            drag_on_selection: self.drag_on_selection,
            select_pinned: self.select_pinned,
            dim_prefer: self.dim_prefer,
            wall_witnesses: self.wall_witnesses,
            origin_marker: self.show_origin,
            view_name: self.show_view_name,
            tool_symbol: self.tool_symbol,
            show_animated_splash: self.show_animated_splash,
            orbit_modifier: self.orbit_modifier,
            two_fingers: self.two_fingers,
            double_click: self.double_click,
            show_units: self.show_units,
            shortcuts: self.shortcuts_config(),
            system_title_bar: self.system_title_bar,
            agents_listen: self.agents.listen,
            agents_port: self.agents.port,
            agents_edit: self.agents.edit,
            agents_show: self.agents.show,
            assistant_provider: self.assistant.provider,
            assistant_model: self.assistant.model.clone(),
            assistant_sealed: self.assistant.sealed.clone(),
            assistant_usage: self.assistant.usage.clone(),
            cowork: self.cowork_prefs.clone(),
        }
    }

    /// Writes the settings file when what it keeps has changed, between drags: once a frame.
    pub(crate) fn keep_settings(&mut self, ctx: &Context) {
        let Some(path) = self.settings_path.clone() else { return };
        // The welcome's choices are kept when it ends, or not at all.
        if self.welcome.is_some() || self.dragging.is_some() || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let now = self.settings_now(ctx.options(|o| o.theme_preference));
        if self.settings_kept.as_ref() == Some(&now) {
            return;
        }
        if let Err(e) = write(&path, &now) {
            self.status = failed(crate::lang::tf("Couldn't save the setting: {}", &[&e]));
        }
        self.settings_kept = Some(now);
    }

    /// The Settings window, while it's open: its pages down the left, the one picked beside them.
    pub(crate) fn settings_window(&mut self, ctx: &Context) {
        let Some(mut page) = self.settings_page else { return };
        let mut close = false;
        let r = Modal::new(UiId::unique("settings"), t("Settings")).icon(crate::icons::Icon::Settings).width(760.0).show(ctx, |ui| {
            // A fixed size, so the window doesn't grow or move under the pointer from one frame or page to the next; shorter
            // where the window is.
            let height = SIZE.min(crate::popup::body_room(ui) - 2.0).max(300.0);
            let line = ui.available_rect_before_wrap();
            let (row, _) = ui.allocate_exact_size(vec2(line.width(), height), Sense::hover());
            // The rail of pages runs from the title's hairline to the footer's and out to the window's edge, as the Studio
            // dialogs set it; the page is beside it.
            let gap = crate::popup::gap(ctx);
            let top = crate::popup::title_line(ctx).map_or(row.top() - gap, |y| y + 1.0);
            let (edge_left, edge_right) = (line.left() - crate::popup::PAD, line.right() + crate::popup::PAD);
            let rail = Rect::from_min_max(pos2(edge_left, top), pos2(edge_left + RAIL, row.bottom() + gap));
            let clip = ctx.content_rect();
            let out = ui.painter().clone().with_clip_rect(clip);
            out.rect_filled(rail, 0.0, pal().panel);
            out.vline(rail.right(), rail.y_range(), Stroke::new(1.0, crate::popup::soft_line()));
            let mut pages = ui.new_child(egui::UiBuilder::new().max_rect(rail.shrink2(vec2(10.0, 14.0))));
            pages.set_clip_rect(clip);
            pages.spacing_mut().item_spacing.y = 0.0;
            for p in Page::ALL {
                let on = page == p;
                let (spot, r) = pages.allocate_exact_size(vec2(pages.available_width(), 30.0), Sense::click());
                let label = t(p.name());
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
                if on || r.hovered() {
                    pages.painter().rect_filled(spot, 3.0, if on { pal().select_fill } else { pal().hover_fill });
                }
                if on {
                    pages.painter().rect_filled(Rect::from_min_size(spot.min, vec2(2.0, spot.height())), 0.0, pal().accent);
                }
                let (ink, font) =
                    if on { (pal().accent_ink, crate::style::semibold(13.0)) } else { (pal().muted, egui::FontId::proportional(13.0)) };
                pages.painter().text(pos2(spot.left() + 9.0, spot.center().y), egui::Align2::LEFT_CENTER, label, font, ink);
                if r.clicked() {
                    page = p;
                }
            }
            let form = Rect::from_min_max(pos2(rail.right() + 1.0 + 22.0, top + 18.0), pos2(edge_right - 22.0, row.bottom() + gap - 14.0));
            let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(form));
            inside.set_clip_rect(clip);
            ScrollArea::vertical().id_salt("settings-page").auto_shrink([false, false]).show(&mut inside, |ui| match page {
                Page::Interface => self.interface_page(ui, ctx),
                Page::Hand => self.hand_page(ui),
                Page::Performance => self.performance_page(ui),
                Page::Graphics => self.graphics_page(ui),
                Page::Rendering => self.rendering_page(ui, ctx),
                Page::Files => self.files_page(ui),
                Page::Templates => self.templates_page(ui, ctx),
                Page::Agents => self.agents_page(ui),
                Page::Assistant => self.assistant_page(ui),
                Page::Cowork => self.cowork_page(ui),
                Page::Updates => self.updates_page(ui),
            });
            crate::popup::footer(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| close = ui.add(crate::popup::primary(t("Close"))).clicked());
            });
        });
        self.settings_page = if close || r.should_close() { None } else { Some(page) };
    }

    /// The same choices in the ribbon's popup and File > Settings.
    pub(crate) fn theme_choices(&mut self, ui: &mut Ui, menu: bool) {
        let now = (ui.ctx().options(|o| o.theme_preference), self.light_canvas, self.scheme);
        for choice in THEMES {
            if ui.radio(choice.is(now), choice.name()).clicked() {
                self.pick_theme(ui.ctx(), choice);
                if menu {
                    ui.close();
                }
            }
        }
        ui.separator();
        let tip = msg!("Draw sheets dark where the canvas is dark. On screen only: what is printed or exported stays white");
        if ui.checkbox(&mut self.dark_sheets, t(msg!("Dark Sheets"))).on_hover_text(t(tip)).changed() {
            ui.ctx().request_repaint();
        }
    }

    /// Puts the window in `choice`'s colours.
    pub(crate) fn pick_theme(&mut self, ctx: &Context, choice: ThemeChoice) {
        (self.light_canvas, self.scheme) = (choice.light_canvas, choice.scheme);
        ctx.set_theme(choice.theme);
        ctx.request_repaint();
    }

    /// A box for each palette, shown or closed, and the layout the profile starts in: Settings > User Interface's, and the
    /// app bar's Palettes menu. The Tools palette is no palette but the tools' surface, so it is left out here as the ribbon is; a
    /// layout that closed it (a preset, an older file) comes back with **Reset Palette Layout**.
    pub(crate) fn palette_switches(&mut self, ui: &mut Ui) {
        for p in Palette::switchable() {
            let mut on = self.docking.shown(p);
            if ui.checkbox(&mut on, p.title()).changed() {
                self.show_palette(p, on);
            }
        }
        let (tip, layout) = match self.profile {
            Profile::BimCraft => (
                msg!("The tools on the left, the Inspector over the Navigator on the right, every panel and tool shown again, as at first"),
                Docking::default(),
            ),
            Profile::Archicad => (msg!("Toolbox on the left, Navigator above Properties on the right"), Docking::archicad()),
            Profile::Rev => {
                (msg!("Properties over the Project Browser on the left, every panel and tool shown again, as at first"), Docking::revit())
            }
        };
        if ui.button(t("Reset Palette Layout")).on_hover_text(t(tip)).clicked() {
            self.docking = layout;
            // The standard layout shows every panel and every tool again: what Edit Tools took out is put back.
            self.panels_hidden.clear();
            self.tools_hidden.clear();
        }
    }

    fn interface_page(&mut self, ui: &mut Ui, ctx: &Context) {
        heading(ui, msg!("Startup"));
        ui.checkbox(&mut self.show_animated_splash, t("Show animated splashscreen at startup"));
        heading(ui, msg!("Profile"));
        ui.horizontal(|ui| {
            for (profile, tip) in [
                (Profile::BimCraft, msg!("BIMCraft's own: the tools in a palette, the Inspector and the Navigator on the right")),
                (Profile::Rev, msg!("The ribbon over the view, Properties and the Project Browser on the left")),
                (Profile::Archicad, msg!("Toolbox, Info Box and Navigator. Unmodified default shortcuts follow this profile.")),
            ] {
                if ui.radio(self.profile == profile, profile.name()).on_hover_text(t(tip)).clicked() {
                    self.change_profile(profile);
                }
            }
        });
        heading(ui, msg!("Presets"));
        self.presets_section(ui);
        heading(ui, msg!("Theme"));
        self.theme_choices(ui, false);
        // Colours of the user's own over any theme, each showing what is drawn now until one is picked.
        let (now, ground) = (pal(), crate::canvas::color(bimcraft_core::render::PAPER));
        let rgb = |c: Color32| [c.r(), c.g(), c.b()];
        // The labels in a column and the colours in the next, one under another.
        Grid::new("settings-colours").num_columns(3).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
        for (label, tip, reset, kept, shown) in [
            (
                msg!("Accent colour"),
                msg!(
                    "What is picked and what has focus are drawn in it, in every theme; its lettering is made dark or light enough to read"
                ),
                msg!("Reset Accent"),
                &mut self.accent,
                now.accent,
            ),
            (
                msg!("Panel colour"),
                msg!("The ground of the ribbon, the palettes, the bars and the dialogs; their bands and buttons are a step off it"),
                msg!("Reset Panels"),
                &mut self.panel_colour,
                now.panel,
            ),
            (
                msg!("Canvas colour"),
                msg!("What the views are drawn on; the drawing's lines turn light on a dark one and dark on a light one"),
                msg!("Reset Canvas"),
                &mut self.canvas_colour,
                ground,
            ),
            (
                msg!("Text colour"),
                msg!("The interface's lettering, made darker or lighter where it would not read at 4.5:1 on the panels"),
                msg!("Reset Text"),
                &mut self.text_colour,
                now.text,
            ),
        ] {
                let label = ui.label(t(label));
                let mut picked = kept.unwrap_or(rgb(shown));
                if crate::colour::srgb(ui, &mut picked).labelled_by(label.id).on_hover_text(t(tip)).changed() {
                    *kept = Some(picked);
                }
                if kept.is_some() && ui.button(t(reset)).clicked() {
                    *kept = None;
                }
                ui.end_row();
            }
        });
        if self.text_colour.is_some_and(|c| c != rgb(now.text)) {
            let why = t("Your text colour was too close to the panels: it is made darker or lighter to read at 4.5:1");
            ui.label(RichText::new(why).color(now.muted));
        }
        heading(ui, msg!("Layout"));
        ui.horizontal(|ui| {
            let tip = msg!("The ribbon, the palettes and the bars as cards floating over the view");
            ui.radio_value(&mut self.compact, false, t("Floating")).on_hover_text(t(tip));
            let tip = msg!("The ribbon, the palettes and the bars flush to the window's edges");
            ui.radio_value(&mut self.compact, true, t("Compact")).on_hover_text(t(tip));
        });
        heading(ui, "Language");
        ComboBox::from_id_salt("settings-language").selected_text(self.lang.label()).width(200.0).show_ui(ui, |ui| {
            for l in Lang::ALL {
                if ui.selectable_label(self.lang == l, l.label()).clicked() {
                    self.set_lang(ctx, l);
                }
            }
        });
        heading(ui, msg!("Ribbon"));
        ui.checkbox(&mut self.ribbon_min, t("Minimize the ribbon to its tabs"))
            .on_hover_text(t("Double-clicking a tab's name does the same; a click on a tab then shows its tools until one is picked"));
        if self.own_title_bar {
            heading(ui, msg!("Title bar"));
            let mut system = self.system_title_bar;
            if ui
                .checkbox(&mut system, t("Use the system's title bar"))
                .on_hover_text(t("The system's own title bar and frame, rather than the window's: the app bar then sits under it"))
                .changed()
            {
                self.use_system_title_bar(ctx, system);
            }
        }
        heading(ui, msg!("Palettes"));
        self.palette_switches(ui);
        heading(ui, msg!("Pointer"));
        ui.checkbox(&mut self.tool_symbol, t("Show the tool in hand beside the pointer")).on_hover_text(t(
            "A small symbol of the tool beside the arrow while it is over a view. The crosshair and the knife are pointers of their \
             own and stay",
        ));
        heading(ui, msg!("Plans"));
        ui.checkbox(&mut self.show_view_name, t("Show the view's name in the corner of plans, sections and elevations")).on_hover_text(t(
            "The name of the plan, section or elevation in its bottom left corner. It is drawn on the screen only, and the view's tab \
             names it too",
        ));
        let was = self.wall_witnesses.location_lines;
        ui.checkbox(&mut self.wall_witnesses.location_lines, t("Measure a selected wall from its location line")).on_hover_text(t(
            "The temporary dimensions across a selected wall open from its location line to the next wall's. Off, they open between \
             the faces, or where their ends were last put",
        ));
        if self.wall_witnesses.location_lines != was {
            // The wall selected now opens its again.
            self.canvas.witnesses = Default::default();
        }
        later(ui, |ui| {
            let (mut scale, mut keys, mut reopen, mut views) = (100.0, true, false, false);
            ui.horizontal(|ui| {
                ui.label(t("Interface scale"));
                ui.add(egui::Slider::new(&mut scale, 75.0..=200.0).suffix(" %"));
            });
            ui.checkbox(&mut keys, t("Show shortcut keys in tooltips"));
            ui.checkbox(&mut reopen, t("Open the last project at startup"));
            ui.checkbox(&mut views, t("Reopen the views that were open"));
        });
        heading(ui, msg!("Tabs"));
        let mut colored = self.tab_colors.enabled;
        if ui
            .checkbox(&mut colored, t("Enable colored tabs"))
            .on_hover_text(t("Tint the tabs of open projects and families with up to 10 colours, assigned in the order they were opened"))
            .changed()
        {
            self.tab_colors.enabled = colored;
        }
        if ui
            .button(t("Tab Colors…"))
            .on_hover_text(t("Pick the colours assigned in order to the open projects' and families' tabs"))
            .clicked()
        {
            self.tab_colors_open = true;
        }
        let mut grouped = self.tab_groups;
        if ui
            .checkbox(&mut grouped, t("Group Tabs"))
            .on_hover_text(t("Keep the tabs of the same project next to each other; new tabs open within their project's group"))
            .changed()
        {
            self.tab_groups = grouped;
            if grouped {
                self.regroup_tabs();
            }
        }
    }

    fn updates_page(&mut self, ui: &mut Ui) {
        if self.updates.is_some() {
            self.update_menu(ui);
        } else {
            ui.label(RichText::new(t("This copy doesn't look for updates.")).color(pal().muted));
        }
    }
}

impl BimApp {
    fn performance_page(&mut self, ui: &mut Ui) {
        heading(ui, msg!("Graphics card"));
        let found = self.card.available();
        ui.add_enabled(found, egui::Checkbox::new(&mut self.card.wanted, t("Draw the 3D view on the graphics card")))
            .on_hover_text(t("Faster for large models. If the card fails, the 3D view is drawn on the processor"));
        let muted = |ui: &mut Ui, text: String| ui.label(RichText::new(text).color(pal().muted));
        let text = match (self.card.available(), &self.card.note) {
            (_, Some(why)) => crate::lang::tf("The 3D view is drawn on the processor: {}", &[why]),
            (false, None) => t("This copy has no graphics card it can draw the 3D view on").to_string(),
            (true, None) => crate::lang::tf("Card: {}", &[&self.card.adapter().unwrap_or_default()]),
        };
        muted(ui, text);
        heading(ui, msg!("Frame rate"));
        let name = |limit: crate::pacing::Limit| match limit {
            crate::pacing::Limit::Auto => t("Automatic").to_string(),
            crate::pacing::Limit::Hz(hz) => crate::lang::tf("{} frames a second", &[&hz.to_string()]),
        };
        ui.horizontal(|ui| {
            let l = ui.label(t("Frame rate limit"));
            ComboBox::from_id_salt("settings-frame-limit")
                .selected_text(name(self.frame_limit))
                .show_ui(ui, |ui| {
                    for limit in crate::pacing::Limit::ALL {
                        ui.selectable_value(&mut self.frame_limit, limit, name(limit));
                    }
                })
                .response
                .labelled_by(l.id)
                .on_hover_text(t(
                    "Automatic follows the monitor on a graphics card, and without one leaves half the processor to other applications. A \
                 lower limit leaves them more",
                ));
        });
        if let Some(adapter) = &self.software_adapter {
            muted(ui, crate::lang::tf("No graphics card found: the window is drawn in software, on the processor ({})", &[adapter]));
        }
        let drawing_name = |d: crate::software::Drawing| match d {
            crate::software::Drawing::Auto => t("Automatic"),
            crate::software::Drawing::Card => t("Graphics card"),
            crate::software::Drawing::Processor => t("Processor"),
        };
        ui.horizontal(|ui| {
            let l = ui.label(t("Drawing"));
            ComboBox::from_id_salt("settings-drawing")
                .selected_text(drawing_name(self.draw_on))
                .show_ui(ui, |ui| {
                    for d in crate::software::Drawing::ALL {
                        ui.selectable_value(&mut self.draw_on, d, drawing_name(d));
                    }
                })
                .response
                .labelled_by(l.id)
                .on_hover_text(t(
                    "What draws the window. Automatic draws on the processor where the machine has no graphics card, which is much \
                 faster there than drawing through a software graphics driver. Takes effect when BIMCraft starts again",
                ));
        });
        if let Some(why) = &self.drawn_on_processor {
            muted(ui, crate::lang::tf("This window is drawn on the processor: {}", &[why]));
        }
        heading(ui, msg!("3D view"));
        ui.checkbox(&mut self.cut_fills_3d, t("Fill what the section box cuts")).on_hover_text(t(
            "Each face of the box shows what it cuts in its cut pattern. Off, the faces are left hollow and moving the box is faster",
        ));
        later(ui, |ui| {
            let (mut undo, mut quality, mut smooth, mut background) = (100, 0, true, false);
            ui.horizontal(|ui| {
                ui.label(t("Undo steps kept"));
                ui.add(egui::DragValue::new(&mut undo).range(10..=1000));
            });
            ui.horizontal(|ui| {
                ui.label(t("3D view resolution"));
                ComboBox::from_id_salt("settings-3d")
                    .selected_text(t("Full"))
                    .show_index(ui, &mut quality, 2, |i| if i == 0 { t("Full") } else { t("Half") }.to_string());
            });
            ui.checkbox(&mut smooth, t("Smooth lines (anti-aliasing)"));
            ui.checkbox(&mut background, t("Redraw views in the background"));
        });
    }
}

impl BimApp {
    fn hand_page(&mut self, ui: &mut Ui) {
        heading(ui, msg!("Trackpad"));
        let names: Vec<String> = crate::scrolling::TwoFingers::ALL.iter().map(|f| t(f.name()).to_string()).collect();
        ui.horizontal(|ui| {
            let label = ui.label(t("Two fingers on a trackpad"));
            if let Some(name) = crate::properties::combo(ui, (0, "settings-two-fingers"), label.id, t(self.two_fingers.name()), &names)
                && let Some(f) = crate::scrolling::TwoFingers::ALL.into_iter().find(|f| t(f.name()) == name)
            {
                self.two_fingers = f;
            }
        });
        ui.label(RichText::new(t("A pinch zooms in every view, and so does a mouse wheel.")).small().color(pal().muted));
        ui.label(
            RichText::new(t("With Pan, hold Shift to orbit a 3D view with two fingers. Alt (Option on a Mac) and a drag pan every view."))
                .small()
                .color(pal().muted),
        );
        if !crate::scrolling::told() {
            ui.label(
                RichText::new(t("This system can't tell a trackpad from a mouse wheel, so two fingers zoom here."))
                    .small()
                    .color(pal().muted),
            );
        }
        heading(ui, msg!("Double click"));
        let edits = &mut self.double_click;
        ui.checkbox(&mut edits.on, t("A double click on an element edits it"))
            .on_hover_text(t("In Modify, as the element's own edit button does. Off, a double click only selects it"));
        ui.add_enabled_ui(edits.on, |ui| {
            ui.indent("settings-double-click", |ui| {
                ui.checkbox(&mut edits.groups, t("Groups"));
                ui.checkbox(&mut edits.sketches, t("Sketches: floors, roofs, walls, railings and others"));
                ui.checkbox(&mut edits.families, t("Families: doors, windows, components and others"));
            });
        });
    }

    fn graphics_page(&mut self, ui: &mut Ui) {
        heading(ui, msg!("3D view"));
        let names: Vec<String> = crate::orbit::OrbitModifier::ALL.iter().map(|m| m.name().to_string()).collect();
        ui.horizontal(|ui| {
            let label = ui.label(t("Orbit with the primary button and"));
            if let Some(name) = crate::properties::combo(ui, (0, "settings-orbit-modifier"), label.id, self.orbit_modifier.name(), &names)
                && let Some(m) = crate::orbit::OrbitModifier::ALL.into_iter().find(|m| m.name() == name)
            {
                self.orbit_modifier = m;
            }
        });
        ui.label(
            RichText::new(t(
                "Held with the primary button it turns the 3D view, round the point under the cursor: the way to orbit with a \
                 trackpad or a Mac's mouse, which have no middle button. Off leaves the primary button to the view's tools.",
            ))
            .small()
            .color(pal().muted),
        );
        heading(ui, "Point clouds");
        ui.horizontal(|ui| {
            let l = ui.label(t("High contrast colour"));
            crate::colour::srgb(ui, &mut self.scan_contrast)
                .labelled_by(l.id)
                .on_hover_text(t("What High Contrast Point Clouds, on the view control bar, draws a view's scans in"));
            if ui.button(t("Reset Colour")).clicked() {
                self.scan_contrast = crate::footer::HIGH_CONTRAST;
            }
        });
        let memory = auto_row(
            ui,
            "settings-cloud-memory",
            msg!("Point cloud memory"),
            &mut self.scan_memory_mb,
            (MEMORY_MB, 4096, " MB"),
            msg!("What the points read of scans' indexes may take while views draw them. Auto takes a share of the memory that's free"),
        );
        if memory {
            self.use_scan_memory();
        }
        auto_row(
            ui,
            "settings-cloud-points",
            msg!("Points drawn in 3D"),
            &mut self.scan_points,
            (POINTS_3D, 10_000_000, ""),
            msg!(
                "How many points of indexed scans the 3D view draws once it stands still. Auto: 10 million, on the graphics card or the processor"
            ),
        );
        ui.horizontal(|ui| {
            let l = ui.label(t("Point cloud index folder"));
            let at = self.session.index_dir.as_ref().map_or_else(|| t("Beside each project").to_string(), |d| d.display().to_string());
            ui.label(at).labelled_by(l.id).on_hover_text(t(
                "Where a scan's index (every point of it) is kept, and where a project copied without its indexes looks for them",
            ));
            if ui.button(t("Choose…")).clicked() {
                let dialog = rfd::AsyncFileDialog::new();
                self.ask_folder(ui.ctx(), dialog, |app, dir| app.session.index_dir = Some(dir));
            }
            if self.session.index_dir.is_some() && ui.button(t("Beside Each Project")).clicked() {
                self.session.index_dir = None;
            }
        });
        later(ui, graphics_later);
    }

    /// Sets what the caches of scans' indexes may take, as the user's setting says.
    pub(crate) fn use_scan_memory(&self) {
        bimcraft_core::cloud::lod::set_memory(self.scan_memory_mb.map(|mb| u64::from(mb) << 20));
    }
}

/// A setting that is Auto or a number: its label, an Auto check box and, unless Auto, the number (`range`; `first` when Auto is
/// turned off). Whether it changed.
fn auto_row(
    ui: &mut Ui,
    salt: &str,
    label: &'static str,
    value: &mut Option<u32>,
    (range, first, suffix): (std::ops::RangeInclusive<u32>, u32, &str),
    tip: &'static str,
) -> bool {
    let before = *value;
    ui.push_id(salt, |ui| {
        ui.horizontal(|ui| {
            let l = ui.label(t(label)).on_hover_text(t(tip));
            let mut auto = value.is_none();
            if ui.checkbox(&mut auto, t("Auto")).labelled_by(l.id).changed() {
                *value = if auto { None } else { Some(first) };
            }
            if let Some(n) = value {
                ui.add(egui::DragValue::new(n).range(range).suffix(suffix)).labelled_by(l.id).on_hover_text(t(tip));
            }
        })
    });
    *value != before
}

/// The Graphics page's settings still to come.
fn graphics_later(ui: &mut Ui) {
    let (mut color, mut hover, mut ground) = (pal().accent, true, 0);
    ui.horizontal(|ui| {
        ui.label(t("Selection colour"));
        crate::colour::srgba(ui, &mut color);
    });
    ui.checkbox(&mut hover, t("Highlight what's under the cursor"));
    ui.horizontal(|ui| {
        ui.label(t("Background of the 3D view"));
        ComboBox::from_id_salt("settings-ground")
            .selected_text(t("Plain"))
            .show_index(ui, &mut ground, 2, |i| if i == 0 { t("Plain") } else { t("Sky") }.to_string());
    });
}

impl BimApp {
    fn rendering_page(&mut self, ui: &mut Ui, ctx: &Context) {
        let previous_path = self.luxcore_path.clone();
        heading(ui, "LuxCore");
        ui.label(
            RichText::new(t("LuxCoreRender is an external renderer. BIMCraft runs luxcoreconsole from this path, or finds it on PATH \
                 and in the usual installation folders; plugins only start the host's LuxCore job. Choose the luxcoreconsole \
                 executable (luxcoreconsole.exe on Windows), not a library such as libluxcore.so: BIMCraft starts that file \
                 with --version and -h to check it."))
            .small()
            .color(pal().muted),
        );
        ui.horizontal(|ui| {
            let l = ui.label(t("luxcoreconsole executable"));
            ui.add(
                egui::TextEdit::singleline(&mut self.luxcore_path)
                    .desired_width(300.0)
                    .hint_text(t("Auto (search PATH and standard folders)")),
            )
            .labelled_by(l.id);
            if ui.button(t("Choose…")).clicked() {
                let dialog = rfd::AsyncFileDialog::new().set_title(t("Choose luxcoreconsole"));
                self.ask_file(ctx, dialog, false, |app, path| {
                    app.luxcore_path = path.to_string_lossy().into_owned();
                    app.luxcore_test = None;
                    app.sync_luxcore_settings();
                });
            }
        });
        let mut test = false;
        let mut clear = false;
        let mut forget = false;
        ui.horizontal(|ui| {
            if ui.button(t("Test")).clicked() {
                test = true;
            }
            if self.luxcore_test.is_some() && ui.button(t("Clear")).clicked() {
                clear = true;
            }
            if self.luxcore_last_console.is_some() && ui.button(t("Forget path")).clicked() {
                forget = true;
            }
        });
        if clear {
            self.luxcore_test = None;
        }
        if forget {
            self.luxcore_path.clear();
            self.luxcore_last_console = None;
            self.luxcore_test = None;
        }
        if let Some((ok, message)) = &self.luxcore_test {
            ui.add(egui::Label::new(RichText::new(message).color(if *ok { pal().success } else { pal().error })).selectable(true));
        }
        ui.add_space(8.0);
        ui.checkbox(&mut self.luxcore_keep_temp, t("Keep render temp files"))
            .on_hover_text(t("Leave the scene, config, mesh and log files of each LuxCore render in its temporary folder for debugging."));
        ui.horizontal(|ui| {
            let l = ui.label(t("Render threads"));
            ui.add(egui::DragValue::new(&mut self.luxcore_threads).range(0..=1024))
                .labelled_by(l.id)
                .on_hover_text(t("CPU threads for LuxCore; 0 lets LuxCore choose."));
            ui.label(t("0 = auto"));
        });
        ui.horizontal(|ui| {
            let l = ui.label(t("Triangle limit"));
            ui.add(egui::DragValue::new(&mut self.luxcore_max_triangles).range(1..=1_000_000_000).speed(100_000.0))
                .labelled_by(l.id)
                .on_hover_text(t("A LuxCore scene with more triangles than this is refused before the render starts."));
        });
        heading(ui, "Sun without a project position");
        ui.horizontal(|ui| {
            let l = ui.label(t("Latitude"));
            ui.add(egui::DragValue::new(&mut self.luxcore_sun_latitude).range(-90.0..=90.0).suffix("°"))
                .labelled_by(l.id)
                .on_hover_text(t("WGS84 latitude used by sun_sky when the project has no georeferenced position."));
        });
        ui.horizontal(|ui| {
            let l = ui.label(t("Longitude"));
            ui.add(egui::DragValue::new(&mut self.luxcore_sun_longitude).range(-180.0..=180.0).suffix("°"))
                .labelled_by(l.id)
                .on_hover_text(t("WGS84 longitude used by sun_sky when the project has no georeferenced position."));
        });
        if self.luxcore_path != previous_path {
            let chosen = self.luxcore_path.trim();
            if !chosen.is_empty() {
                self.luxcore_last_console = Some(chosen.to_string());
            }
        }
        self.sync_luxcore_settings();
        if test {
            let result = match self.exec("luxcore_render_info", &json!({})) {
                Ok(info) => {
                    let ok = info["available"].as_bool().unwrap_or(false);
                    let message = if ok {
                        let version = info["version"].as_str().unwrap_or("unknown version");
                        let engines: Vec<String> = info["engines"]
                            .as_array()
                            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
                            .unwrap_or_default();
                        let opencl = info["opencl"]["available"].as_bool().unwrap_or(false);
                        let devices = info["opencl"]["devices"].as_array().map_or(0, Vec::len);
                        let binary = info["binary"].as_str().unwrap_or("");
                        format!(
                            "LuxCore {version}: {}; OpenCL: {} ({devices} device(s)); {binary}",
                            engines.join(", "),
                            if opencl { "available" } else { "not available" }
                        )
                    } else {
                        let reason = info["reason"].as_str().unwrap_or("luxcore_missing");
                        if reason == "luxcore_version" {
                            format!(
                                "LuxCore {reason}: this version is too old; install LuxCore 2.6 or newer and choose luxcoreconsole here."
                            )
                        } else {
                            "LuxCore isn't available: luxcoreconsole wasn't found; choose its path above or install LuxCoreRender."
                                .to_string()
                        }
                    };
                    (ok, message)
                }
                Err(e) => (false, e),
            };
            self.luxcore_test = Some(result);
        }
    }

    fn files_page(&mut self, ui: &mut Ui) {
        heading(ui, msg!("Saving"));
        self.compressed_save_box(ui);
        ui.add_space(8.0);
        heading(ui, "Autosave");
        let mut enabled = self.autosave.interval_minutes > 0;
        if ui.checkbox(&mut enabled, t("Autosave in the background")).changed() {
            self.autosave.interval_minutes = if enabled { 2 } else { 0 };
        }
        if enabled {
            ui.horizontal(|ui| {
                ui.label(t("Save a recovery copy every"));
                if ui.add(egui::DragValue::new(&mut self.autosave.interval_minutes).range(1..=120).suffix(" min")).changed() {
                    self.autosave.next_due =
                        std::time::Instant::now() + std::time::Duration::from_secs(u64::from(self.autosave.interval_minutes) * 60);
                }
            });
        }
        ui.label(t("Recovery copies are kept beside saved projects; untitled projects use the temporary folder."));
        later(ui, |ui| {
            let mut folder = String::new();
            ui.horizontal(|ui| {
                ui.label(t("Folder for new projects"));
                ui.add(egui::TextEdit::singleline(&mut folder).desired_width(220.0));
            });
        });
    }
}

impl BimApp {
    /// The Compressed save box, with what it costs: in File > Settings > Files and, as a tick, in the File menu.
    pub(crate) fn compressed_save_box(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.compressed_save, t("Compressed save")).on_hover_text(t(
            "Save and Save As write the project zipped: the file is several times smaller. Either kind opens as before, and an \
             uncompressed project stays readable as text.",
        ));
        ui.label(
            RichText::new(t("⚠ A compressed project is much smaller, but saving and opening it take longer.")).small().color(pal().muted),
        );
    }

    /// Agents: the control port, through which an agent works on this project (`bimcraft-cli mcp --connect`), opened and closed
    /// here as `--control PORT` opens it at the start, and whether agents may change the project or only read it.
    fn agents_page(&mut self, ui: &mut Ui) {
        let muted = |ui: &mut Ui, text: &str| ui.label(RichText::new(text).color(pal().muted));
        heading(ui, msg!("Control port"));
        let mut on = self.control.is_some();
        let tip =
            t("Opens the control port now and whenever BIMCraft starts: an agent connects with bimcraft-cli mcp --connect. Only this \
             machine can reach it, and only with the token in bridge.json beside your favorites");
        if ui.checkbox(&mut on, t("Let agents work on this project")).on_hover_text(tip).changed() {
            self.set_agents(on);
        }
        ui.horizontal(|ui| {
            let l = ui.label(t("Port"));
            let r = ui
                .add(egui::DragValue::new(&mut self.agents.port).range(0..=u16::MAX).update_while_editing(false))
                .labelled_by(l.id)
                .on_hover_text(t("0 for any port that is free; an open port moves to a new one"));
            if (r.changed() && !r.dragged()) || r.drag_stopped() {
                self.control_port_changed();
            }
            muted(ui, t("0: any free port"));
        });
        let state = match (&self.control, &self.agents.failed) {
            (Some(c), _) => {
                let port = c.entry.port.to_string();
                tf("Listening on 127.0.0.1, port {}: agents connect with bimcraft-cli mcp --connect {}", &[&port, &port])
            }
            (None, Some(why)) => why.clone(),
            (None, None) => t("Off: no agent can reach this window").to_string(),
        };
        muted(ui, &state);
        if let Some(c) = &self.control {
            muted(ui, &tf("Agents connected: {}", &[&c.agents().to_string()]));
        }
        heading(ui, msg!("Editing"));
        ui.checkbox(&mut self.agents.edit, t("Allow agents to edit this project")).on_hover_text(t(
            "Off, agents only read the project: they inspect it, read its schedules, render its views and export it to new files \
             (its sheets to PDF among them), and whatever they ask that would change it, undo it, replace it or save over its file \
             is refused",
        ));
        if !self.agents.edit {
            muted(ui, t("Agents may only read this project."));
        }
        heading(ui, msg!("View"));
        ui.checkbox(&mut self.agents.show, t("Let agents move my view")).on_hover_text(t(
            "On, an agent can open a view, go to what it works on and select it, so you can watch. It waits while you draw, drag or \
             sketch, and changes nothing in the project",
        ));
    }
}

/// A group's heading on a page.
pub(crate) fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    crate::style::section(ui, t(text));
}

/// Settings still to come: shown as they will be, greyed out.
fn later(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(10.0);
    ui.label(RichText::new(t("Coming in a later version")).color(pal().muted).italics());
    ui.add_space(2.0);
    ui.add_enabled_ui(false, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        add(ui);
    });
}
