//! BIMCraft's plugins: folders of a manifest and a WebAssembly module that run in a sandbox and reach the
//! application only through commands. This crate reads the folder, checks the manifests, compiles the modules,
//! registers their functions as commands of a [`Session`] and runs them under [`runtime`]'s limits.
//!
//! A plugin of ABI 2 may also declare dockable panels, which the window draws from the manifest; ABI 3 adds the host's
//! search and list widgets, icons, a Settings window and the read-only script folder. The guest still writes no UI code
//! and imports nothing beyond the command bridge, the update pair a plugin that declares the `update` permission may
//! call, and ABI 3's `settings`, `scripts_list` and `scripts_read`.
//!
//! The core knows nothing of WASM: it only has a session's registry of external commands (`engine::ExternalCommand`),
//! which is what [`Plugins::register`] fills. Without a plugin folder nothing changes, and the catalog, the errors and
//! the undo history are exactly as they were.

pub mod answer;
pub mod clock;
pub mod host;
pub mod host_identity;
pub mod manifest;
pub mod runtime;
pub mod scripts;
pub mod storage;
pub mod testing;
pub mod update;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use bimcraft_core::engine::{ExternalCommand, Session};

pub use answer::{DialogAnswer, DialogLink, DialogTone, ListAction, ListRow, PanelAnswer, PanelList, PanelTable};
pub use manifest::{
    Align, Choice, Column, Described, Dock, EnabledWhen, Function, FunctionUi, ICONS, Manifest, Panel, Scripts, Settings, Unit, Widget,
};

/// The manifest's file name, in a plugin's folder.
pub const MANIFEST: &str = "plugin.json";
/// The file that keeps the plugins the user switched off and the permissions they granted, in the plugin folder.
pub const STATE: &str = "state.json";
/// The folder beside the plugins that holds each plugin's own data: its storage and its installation's id.
pub const DATA: &str = ".data";
/// The state file's former name, which an older version wrote: it kept the switched-off list alone, and is
/// still read when `state.json` isn't there.
pub const LEGACY_STATE: &str = "disabled.json";
/// The most log lines kept, so a plugin that logs in a loop can't grow it without end.
pub const MAX_LOG: usize = 2000;
/// The most disabled ids the state file keeps, and its size.
const MAX_DISABLED: usize = 1000;
/// The most permissions one plugin's state keeps.
const MAX_GRANTS: usize = 8;
/// The most update events the state file keeps: the newest ones, oldest dropped.
pub const MAX_HISTORY: usize = 50;
/// The most backup copies kept for one plugin unless the user says otherwise.
pub const DEFAULT_BACKUPS: usize = 3;
const MAX_STATE: u64 = 64 << 10;
/// The most plugin settings one plugin may keep: a window's fields and no more.
const MAX_SETTINGS: usize = 64;

/// How important a log line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

/// One line of the plugin log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The plugin's id, or its file's name when the manifest couldn't be read.
    pub plugin: String,
    pub level: Level,
    pub text: String,
}

/// The plugin log: what was loaded, what was refused and why, and what the plugins themselves wrote.
#[derive(Debug, Default)]
pub struct Log {
    entries: Mutex<Vec<Entry>>,
}

impl Log {
    pub fn new() -> Log {
        Log::default()
    }

    /// Adds a line, dropping the oldest when the log is full.
    pub fn note(&self, plugin: &str, level: Level, text: impl Into<String>) {
        if let Ok(mut entries) = self.entries.lock() {
            if entries.len() >= MAX_LOG {
                entries.remove(0);
            }
            entries.push(Entry { plugin: plugin.to_string(), level, text: text.into() });
        }
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.entries.lock().map(|e| e.clone()).unwrap_or_default()
    }

    pub fn of(&self, plugin: &str) -> Vec<Entry> {
        self.entries().into_iter().filter(|e| e.plugin == plugin).collect()
    }
}

/// What became of a plugin at the last read of the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Its module is loaded and its commands are registered.
    Loaded,
    /// Switched off by the user: its manifest is read, its module is not.
    Disabled,
    /// It couldn't be loaded; the reason says why, and is in the log too.
    Failed(String),
}

impl Status {
    pub fn is_loaded(&self) -> bool {
        matches!(self, Status::Loaded)
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Status::Failed(why) => Some(why),
            _ => None,
        }
    }
}

/// A plugin that couldn't even be read far enough to have a manifest, as the window lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broken {
    pub name: String,
    pub reason: String,
}

/// A plugin in the folder.
#[derive(Clone)]
pub struct Plugin {
    pub manifest: Manifest,
    /// The folder its manifest and module are in.
    pub folder: PathBuf,
    /// The manifest's own path: a plugin may also be a single `*.json` in the plugin folder.
    pub manifest_path: PathBuf,
    pub status: Status,
    runtime: Option<Arc<runtime::Runtime>>,
    log: Arc<Log>,
}

impl Plugin {
    /// The commands this plugin contributes to the catalog, when it is loaded.
    pub fn command_ids(&self) -> Vec<String> {
        self.manifest.functions.iter().map(|f| command_id(&self.manifest.id, &f.id)).collect()
    }

    /// The lines this plugin wrote to the log.
    pub fn log(&self) -> Vec<Entry> {
        self.log.of(&self.manifest.id)
    }
}

/// The command a plugin's function answers to: `plugin:<plugin id>:<function id>`.
pub fn command_id(plugin: &str, function: &str) -> String {
    format!("plugin:{plugin}:{function}")
}

/// A command on the ribbon, as a plugin declared it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonCommand {
    /// The full command id (`plugin:<plugin>:<function>`).
    pub id: String,
    pub label: String,
    /// Its button's icon: one of [`ICONS`], or none for `code`.
    pub icon: Option<String>,
    pub order: i64,
}

/// A command of a declared tab, on its way to [`Plugins::tabs`]: the tab's name, its plugin, the plugin's icon, the
/// panel's name, and the command.
type TabbedCommand = (Option<String>, String, Option<String>, String, RibbonCommand);

/// A panel of a plugin tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonPanel {
    pub name: String,
    pub commands: Vec<RibbonCommand>,
}

/// A tab a plugin declared. A plugin that declares none has its functions in the common `Plugins` section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RibbonTab {
    /// The plugin's own tab name; none for the common Plugins section.
    pub name: Option<String>,
    /// The tab's icon: the first plugin's `Manifest.icon`, or none for `code`.
    pub icon: Option<String>,
    /// The plugins whose functions are on the tab, once each: their Settings buttons go with them.
    pub plugins: Vec<String>,
    pub panels: Vec<RibbonPanel>,
}

/// A panel a plugin declares: a palette the window docks and draws, in the order the plugins were read, then the
/// panel's `order`, then its id.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginPanel {
    /// The plugin's id.
    pub plugin: String,
    /// The plugin's name, for the palette's tooltip.
    pub plugin_name: String,
    /// The panel's id within the plugin.
    pub id: String,
    /// The palette's title: the plugin's data, not translated.
    pub title: String,
    /// The palette's icon in its title: one of [`ICONS`], or none for `code`.
    pub icon: Option<String>,
    /// The plugin's own icon: its tab and rail use it, and its panel when it names none.
    pub plugin_icon: Option<String>,
    /// Whether the plugin declares a Settings window: the window draws its button with a gear.
    pub has_settings: bool,
    pub order: i64,
    pub dock: Dock,
    /// The function called once, when the palette is first shown.
    pub on_open: Option<String>,
    /// The function called by Refresh and after each of the panel's buttons.
    pub refresh: Option<String>,
    /// Its widgets, top to bottom.
    pub widgets: Vec<Widget>,
}

impl PluginPanel {
    /// The palette's stable name, as the layout keeps it: `plugin:<plugin id>:<panel id>`.
    pub fn name(&self) -> String {
        format!("plugin:{}:{}", self.plugin, self.id)
    }
}

/// Where a plugin's folder is: `BIMCRAFT_PLUGINS` if it is set (empty disables plugins), else `plugins`
/// beside the favorites file, in the user's configuration folder.
pub fn default_folder() -> Option<PathBuf> {
    match std::env::var_os("BIMCRAFT_PLUGINS") {
        Some(path) if path.is_empty() => None,
        Some(path) => Some(PathBuf::from(path)),
        None => bimcraft_core::favorites::default_path().and_then(|favorites| favorites.parent().map(|p| p.join("plugins"))),
    }
}

/// The plugin folder of this machine, read. A missing folder is no plugins, not an error.
pub fn load() -> Plugins {
    Plugins::load_from(default_folder().as_deref())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StateFile {
    #[serde(default)]
    pub(crate) disabled: Vec<String>,
    /// What the user let each plugin do, by plugin id: `{"sample": ["files"]}`. A manifest may only ask;
    /// the grant is the user's, and none is granted until they do it in Manage > Plugins.
    #[serde(default)]
    pub(crate) permissions: BTreeMap<String, Vec<String>>,
    /// The publisher's key each plugin was first installed with: fixed on the first update (TOFU), and kept here
    /// beside the permission. A new key is a new publisher until the user says otherwise.
    #[serde(default)]
    pub(crate) update: BTreeMap<String, PinnedKey>,
    /// The newest update events, all plugins together: at most [`MAX_HISTORY`].
    #[serde(default)]
    pub(crate) updates: Vec<UpdateRecord>,
    /// What the user chose about updating plugins.
    #[serde(default)]
    pub(crate) settings: UpdateSettings,
    /// An older `state.json` kept a per-plugin execution profile here. There is one budget now: the field is read and
    /// dropped, so an old file loads, and it is never written back.
    #[serde(default, rename = "limits", skip_serializing)]
    pub(crate) _limits: Option<Value>,
    /// The values the user saved in each plugin's Settings window, by plugin id and field id.
    #[serde(default)]
    pub(crate) plugin_settings: BTreeMap<String, BTreeMap<String, Value>>,
}

/// The key a plugin's updates were first accepted with, and whether the user has confirmed the channel.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedKey {
    /// `ed25519:BASE64`, or empty when the feed isn't signed and the user allowed that.
    #[serde(default)]
    pub key: String,
    /// The user saw the channel, its key, a version and a size and agreed; later installs need no question.
    #[serde(default, rename = "update_confirmed")]
    pub confirmed: bool,
}

/// One update that was installed or rolled back, as the history keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateRecord {
    pub id: String,
    pub from: String,
    pub to: String,
    /// UTC date and time, `YYYY-MM-DDTHH:MM:SSZ`.
    #[serde(default)]
    pub at: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub host: String,
    /// `auto` for a check at startup, `manual` for a button or a plugin's own call.
    #[serde(default)]
    pub by: String,
}

/// What the user chose about plugins that update themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateSettings {
    /// Ask before every installed version, not only the first one and the unusual ones. Off by default.
    #[serde(default)]
    pub ask_before_every: bool,
    /// Let a feed without a signature install anything. Off by default, and asked every time.
    #[serde(default)]
    pub allow_unsigned: bool,
    /// Let a feed live at a loopback or link-local address, for local development. Off by default.
    #[serde(default)]
    pub allow_private: bool,
    /// How many `<id>.backup-*` folders to keep for one plugin.
    #[serde(default = "default_backups")]
    pub backups: usize,
}

fn default_backups() -> usize {
    DEFAULT_BACKUPS
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings { ask_before_every: false, allow_unsigned: false, allow_private: false, backups: DEFAULT_BACKUPS }
    }
}

/// The plugins of one folder, with what became of each and the log of the last read.
#[derive(Clone)]
pub struct Plugins {
    pub folder: Option<PathBuf>,
    pub plugins: Vec<Plugin>,
    /// Manifests that couldn't be read at all.
    pub broken: Vec<Broken>,
    log: Arc<Log>,
    /// The folder's `state.json`: switched-off plugins, grants, pinned keys, history and settings. The updater
    /// holds the same file, so an install it makes and a grant the window makes can't overwrite each other.
    state: Arc<Mutex<StateFile>>,
    /// The channels, the network and the checks of this reading of the folder.
    updater: Arc<update::Updater>,
    /// The plugins whose new version is on disk and waits to be loaded by the running app.
    restart: Arc<Mutex<BTreeSet<String>>>,
    /// Where the updater's requests go, kept across a re-read of the folder.
    link: Link,
    /// The hour's budget of each plugin's HTTP requests, kept across a re-read of the folder: 60 an hour, per plugin.
    net_hours: Arc<Mutex<BTreeMap<String, Arc<runtime::HourlyBudget>>>>,
    /// The id one session falls back to when a plugin's data folder can't be written.
    session_instance: Arc<Mutex<Option<String>>>,
    /// The installation's host id and trusted clock, in the user's configuration folder, never in a plugin's data.
    host: Arc<host::Host>,
}

/// The network of one reading of the folder. Only the desktop reaches the network, so every way of reading the folder
/// is offline but [`Plugins::load_online`].
#[derive(Clone)]
enum Link {
    /// Nowhere: the CLI and the MCP server.
    Offline,
    /// The desktop's HTTPS.
    Https,
    /// A test's or an embedder's own.
    Given(Arc<dyn bimcraft_update::Net>),
}

impl Link {
    fn net(&self, allow_private: bool) -> Arc<dyn bimcraft_update::Net> {
        match self {
            Link::Offline => Arc::new(Offline),
            Link::Https => Arc::new(bimcraft_update::net::Ureq::for_feed(allow_private)),
            Link::Given(net) => Arc::clone(net),
        }
    }
}

struct Offline;

impl bimcraft_update::Net for Offline {
    fn get(&self, _: &str, _: u64, _: &mut dyn std::io::Write) -> Result<(), String> {
        Err("only the desktop app reaches the network, and never with BIMCRAFT_NO_UPDATE_CHECK set".into())
    }
}

impl Default for Plugins {
    fn default() -> Self {
        Plugins::empty()
    }
}

impl Plugins {
    /// No folder at all: no plugins, and nothing changes.
    pub fn empty() -> Plugins {
        let log = Arc::new(Log::new());
        let state = Arc::new(Mutex::new(StateFile::default()));
        let restart = Arc::new(Mutex::new(BTreeSet::new()));
        let updater =
            Arc::new(update::Updater::new(None, Link::Offline.net(false), Arc::clone(&state), Arc::clone(&log), Arc::clone(&restart)));
        Plugins {
            folder: None,
            plugins: Vec::new(),
            broken: Vec::new(),
            log: Arc::clone(&log),
            state,
            updater,
            restart,
            link: Link::Offline,
            net_hours: Arc::new(Mutex::new(BTreeMap::new())),
            session_instance: Arc::new(Mutex::new(None)),
            host: host::Host::new(host::default_config(), log),
        }
    }

    /// The folder at `folder`, read; none is no plugins. The host's `host.json` and `clock.json` live in the user's
    /// BIMCraft configuration folder, beside `favorites.json`.
    pub fn load_from(folder: Option<&Path>) -> Plugins {
        let log = Arc::new(Log::new());
        let host = host::Host::new(host::default_config(), Arc::clone(&log));
        Plugins::load_into(folder, log, host)
    }

    /// The folder at `folder`, read, with the host's `host.json` and `clock.json` in `config` instead of the user's
    /// configuration folder: how a test or an embedder keeps them apart from the machine's own.
    pub fn load_from_with_config(folder: Option<&Path>, config: Option<&Path>) -> Plugins {
        let log = Arc::new(Log::new());
        let host = host::Host::new(config.map(Path::to_path_buf), Arc::clone(&log));
        Plugins::load_into(folder, log, host)
    }

    /// The folder at `folder`, read, with `net` in place of the desktop's network: how a test answers updates
    /// from a table and never touches the internet.
    pub fn load_from_with_net(folder: Option<&Path>, net: Arc<dyn bimcraft_update::Net>) -> Plugins {
        let log = Arc::new(Log::new());
        let host = host::Host::new(host::default_config(), Arc::clone(&log));
        Plugins::load_into_with_net(folder, log, None, Link::Given(net), host)
    }

    /// The folder at `folder`, read, with HTTPS for the update channels of the plugins the user allowed to update: for
    /// the desktop app alone, and not where its own updater may make no request.
    pub fn load_online(folder: Option<&Path>) -> Plugins {
        let link = if bimcraft_update::may_phone_home() { Link::Https } else { Link::Offline };
        let log = Arc::new(Log::new());
        let host = host::Host::new(host::default_config(), Arc::clone(&log));
        Plugins::load_into_with_net(folder, log, None, link, host)
    }

    /// The plugins loaded, each with `module` in place of its own module. It is how a test or an embedder runs
    /// a module it builds (a WAT, a file in `target/`) under a manifest in a folder, without a build of that
    /// module beside the manifest: the folder's manifests say what the plugin is, `module` is what runs.
    pub fn load_from_with_module(folder: Option<&Path>, module: Vec<u8>) -> Plugins {
        let log = Arc::new(Log::new());
        let host = host::Host::new(host::default_config(), Arc::clone(&log));
        let compiled = match runtime::Runtime::new(&module) {
            Ok(rt) => Arc::new(rt),
            Err(e) => {
                log.note("plugins", Level::Error, format!("the module given: {e}"));
                return Plugins::empty();
            }
        };
        // Built once, and what every plugin the folder loads runs: the file its manifest names is never read.
        let mut plugins = Plugins::load_into_with(folder, log, Some(Arc::clone(&compiled)), host);
        for plugin in plugins.plugins.iter_mut().filter(|p| p.status.is_loaded()) {
            plugin.runtime = Some(Arc::clone(&compiled));
        }
        plugins
    }

    fn load_into(folder: Option<&Path>, log: Arc<Log>, host: Arc<host::Host>) -> Plugins {
        Plugins::load_into_with(folder, log, None, host)
    }

    fn load_into_with(folder: Option<&Path>, log: Arc<Log>, module: Option<Arc<runtime::Runtime>>, host: Arc<host::Host>) -> Plugins {
        Plugins::load_into_with_net(folder, log, module, Link::Offline, host)
    }

    /// Reads `folder` with `module` for every plugin the caller gave one: the plugin's module is compiled from it,
    /// and its own file isn't read. `link` is the updater's network.
    fn load_into_with_net(
        folder: Option<&Path>,
        log: Arc<Log>,
        module: Option<Arc<runtime::Runtime>>,
        link: Link,
        host: Arc<host::Host>,
    ) -> Plugins {
        let mut plugins = Plugins::empty();
        plugins.host = host;
        plugins.folder = folder.map(Path::to_path_buf);
        plugins.log = Arc::clone(&log);
        plugins.link = link.clone();
        let Some(folder) = folder else {
            plugins.updater =
                Arc::new(update::Updater::new(None, link.net(false), Arc::clone(&plugins.state), log, Arc::clone(&plugins.restart)));
            return plugins;
        };
        let state = read_state(folder, &plugins.log);
        let allow_private = state.settings.allow_private;
        *lock(&plugins.state) = state;
        let net = link.net(allow_private);
        plugins.updater = Arc::new(update::Updater::new(
            Some(folder.to_path_buf()),
            net,
            Arc::clone(&plugins.state),
            Arc::clone(&plugins.log),
            Arc::clone(&plugins.restart),
        ));
        let list = match std::fs::read_dir(folder) {
            Ok(list) => list,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return plugins,
            Err(e) => {
                plugins.log.note("plugins", Level::Error, format!("{}: {e}", folder.display()));
                return plugins;
            }
        };
        let mut paths: Vec<PathBuf> = list.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                // The updater's own folders aren't plugins: a backup holds the previous version's `plugin.json`
                // with the same id, and reading it would say "another plugin is already `<id>`" on every start.
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if is_update_work(name) || name == DATA {
                    continue;
                }
                let manifest = path.join(MANIFEST);
                if manifest.is_file() {
                    plugins.add(&manifest, module.as_ref());
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
                && path.file_name().is_none_or(|n| n != STATE && n != LEGACY_STATE)
            {
                plugins.add(&path, module.as_ref());
            }
        }
        // A plugin that is gone leaves its data behind; the next reading of the folder takes it out, never the data of a
        // plugin that is still there, switched off or failed to load as it may be.
        gc_data(folder, &plugins.plugins, &plugins.log);
        plugins.log.note("plugins", Level::Info, format!("{} plugin(s) in {}", plugins.plugins.len(), folder.display()));
        plugins
    }

    /// Reads one manifest and its module, adding it to the list or saying why not. `given` is the module the caller
    /// supplied for every plugin ([`Plugins::load_from_with_module`]): it runs in place of the plugin's own, which
    /// isn't read.
    fn add(&mut self, manifest_path: &Path, given: Option<&Arc<runtime::Runtime>>) {
        let name = manifest_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let manifest = match Manifest::read(manifest_path) {
            Ok(m) => m,
            Err(e) => {
                self.log.note(&name, Level::Error, e.clone());
                self.broken.push(Broken { name, reason: e });
                return;
            }
        };
        let id = manifest.id.clone();
        if self.plugins.iter().any(|p| p.manifest.id == id) {
            let why = format!("another plugin is already `{id}`");
            self.log.note(&id, Level::Error, why.clone());
            self.broken.push(Broken { name: manifest.name, reason: why });
            return;
        }
        let folder = manifest_path.parent().map(Path::to_path_buf).unwrap_or_default();
        let disabled = lock(&self.state).disabled.iter().any(|d| d == &id);
        let status = if disabled { Status::Disabled } else { Status::Loaded };
        let mut plugin =
            Plugin { manifest, folder, manifest_path: manifest_path.to_path_buf(), status, runtime: None, log: Arc::clone(&self.log) };
        if disabled {
            self.log.note(&id, Level::Info, "switched off: its commands aren't registered");
            self.plugins.push(plugin);
            return;
        }
        let loaded = match given {
            Some(rt) => Ok(Arc::clone(rt)),
            None => load_runtime(&plugin.manifest, manifest_path).map(Arc::new),
        };
        match loaded {
            Ok(rt) => {
                if plugin.manifest.abi >= 4
                    && let Err(e) = describe_into(&mut plugin, rt.as_ref(), &self.log, &self.host)
                {
                    plugin.status = Status::Failed(e.clone());
                    self.log.note(&id, Level::Error, e);
                    self.plugins.push(plugin);
                    return;
                }
                plugin.runtime = Some(rt);
                self.log.note(&id, Level::Info, format!("loaded `{}` {}", plugin.manifest.name, plugin.manifest.version));
                if plugin.manifest.asks_for_files() {
                    self.log.note(
                        &id,
                        Level::Info,
                        "asks to read and write files; the user hasn't allowed it until they do in Manage > Plugins",
                    );
                }
                if plugin.manifest.asks_for_update() {
                    self.log.note(&id, Level::Info, "asks to update itself; the user hasn't allowed it until they do in Manage > Plugins");
                }
                if plugin.manifest.asks_net() {
                    self.log.note(
                        &id,
                        Level::Info,
                        "asks to reach the network; the user hasn't allowed it until they do in Manage > Plugins",
                    );
                }
            }
            Err(e) => {
                plugin.status = Status::Failed(e.clone());
                self.log.note(&id, Level::Error, e);
            }
        }
        self.plugins.push(plugin);
    }

    /// Reads the folder again, keeping the log. The modules are read anew, so a version installed a moment ago runs
    /// now: no restart is needed, and the marks of a version waiting to be loaded are dropped.
    pub fn refresh(&mut self) {
        let log = Arc::clone(&self.log);
        let folder = self.folder.clone();
        // The hour's request budgets and the session's fallback id belong to the window, not to one reading of the folder:
        // a grant or an update must not give a plugin a fresh hour.
        let hours = Arc::clone(&self.net_hours);
        let instance = Arc::clone(&self.session_instance);
        // The host's id and trusted clock belong to the installation too: a refresh keeps the same monotonic process
        // clock and the same resolved host.
        let host = Arc::clone(&self.host);
        *self = Plugins::load_into_with_net(folder.as_deref(), log, None, self.link.clone(), host);
        self.net_hours = hours;
        self.session_instance = instance;
    }

    /// Switches a plugin on or off, keeps it in the folder's state file, and reads the folder again.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        {
            let mut state = lock(&self.state);
            if enabled {
                state.disabled.retain(|d| d != id);
            } else if !state.disabled.iter().any(|d| d == id) {
                state.disabled.push(id.to_string());
            }
        }
        self.save_state()?;
        self.refresh();
        Ok(())
    }

    fn save_state(&self) -> Result<(), String> {
        let Some(folder) = &self.folder else { return Ok(()) };
        write_state(folder, &lock(&self.state))
    }

    /// Whether the user granted `permission` to the plugin `id`. A manifest only asks for one; none is granted
    /// until the user says so in Manage > Plugins, and then it is kept in the folder's state file.
    pub fn permission_granted(&self, id: &str, permission: &str) -> bool {
        lock(&self.state).permissions.get(id).is_some_and(|list| list.iter().any(|p| p == permission))
    }

    /// Grants or takes back `permission` for the plugin `id`, keeps it in the state file, and reads the folder
    /// again so the plugin's commands carry the new answer. A plugin that doesn't ask for it in its manifest
    /// can't be granted it: the manifest is the request, the user the grant.
    pub fn set_permission(&mut self, id: &str, permission: &str, granted: bool) -> Result<(), String> {
        if granted {
            let asks = self.plugins.iter().find(|p| p.manifest.id == id).is_some_and(|p| p.manifest.asks_for(permission));
            if !asks {
                return Err(format!("`{id}` doesn't ask for the `{permission}` permission in its manifest, so it can't be granted"));
            }
        }
        if granted {
            let mut state = lock(&self.state);
            let list = state.permissions.entry(id.to_string()).or_default();
            if !list.iter().any(|p| p == permission) {
                list.push(permission.to_string());
            }
        } else {
            let mut state = lock(&self.state);
            if let Some(list) = state.permissions.get_mut(id) {
                list.retain(|p| p != permission);
                if list.is_empty() {
                    state.permissions.remove(id);
                }
            }
        }
        self.save_state()?;
        self.log.note(
            id,
            Level::Info,
            if granted {
                format!("the user granted the `{permission}` permission")
            } else {
                format!("the user took back the `{permission}` permission")
            },
        );
        self.refresh();
        Ok(())
    }

    /// The values the user saved in a plugin's Settings window, as the guest reads them: `{}` when it has none.
    pub fn plugin_settings(&self, id: &str) -> Value {
        match lock(&self.state).plugin_settings.get(id) {
            Some(values) => Value::Object(values.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
            None => Value::Object(serde_json::Map::new()),
        }
    }

    /// Keeps the values of a plugin's Settings window in `state.json`. The window checks them first: a path exists, is a
    /// folder and can be read. Nothing goes into the project.
    pub fn set_plugin_settings(&mut self, id: &str, values: BTreeMap<String, Value>) -> Result<(), String> {
        if let Some(budget) = values.get("fuel_budget") {
            match budget.as_u64() {
                Some(m) if m > 0 => {
                    if m > runtime::MAX_FUEL_M {
                        self.log.note(
                            id,
                            Level::Warning,
                            format!("`fuel_budget` {m} is above the ceiling of {} million fuel; clamped to it", runtime::MAX_FUEL_M),
                        );
                    }
                }
                Some(_) => return Err("`fuel_budget` must be a positive whole number of millions of fuel".to_string()),
                None => {
                    return Err(format!(
                        "`fuel_budget` must be a whole number of millions of fuel ({} to {}), not {budget}",
                        runtime::MIN_FUEL_M,
                        runtime::MAX_FUEL_M
                    ));
                }
            }
        }
        {
            let mut state = lock(&self.state);
            if values.len() > MAX_SETTINGS {
                return Err(format!("a plugin keeps at most {MAX_SETTINGS} settings, not {}", values.len()));
            }
            if values.is_empty() {
                state.plugin_settings.remove(id);
            } else {
                state.plugin_settings.insert(id.to_string(), values);
            }
        }
        self.save_state()?;
        // No `refresh`: the settings don't change the folder or the manifests, and the commands read them when they run.
        // Re-reading would replace the shared state and re-register the commands, which rebuilt the palettes.
        Ok(())
    }

    /// The Settings window a plugin declares, for the window to draw. None: no button.
    pub fn settings_of(&self, id: &str) -> Option<Settings> {
        self.plugins.iter().find(|p| p.manifest.id == id && p.status.is_loaded()).and_then(|p| p.manifest.settings.clone())
    }

    /// Whether a loaded plugin declares a Settings window: its button is added to the ribbon automatically.
    pub fn has_settings(&self, id: &str) -> bool {
        self.settings_of(id).is_some()
    }

    /// The read-only folder a plugin may list and read, when the user granted `files` and chose one: the manifest's
    /// `settings.scripts`, the saved folder, and the limits the manifest declared.
    fn scripts_access(&self, plugin: &Plugin) -> Option<Arc<runtime::ScriptsAccess>> {
        if plugin.manifest.abi < 3 || !self.permission_granted(&plugin.manifest.id, "files") {
            return None;
        }
        let scripts = plugin.manifest.settings.as_ref()?.scripts.clone()?;
        let folder = lock(&self.state).plugin_settings.get(&plugin.manifest.id)?.get("folder")?.as_str()?.to_string();
        if folder.trim().is_empty() {
            return None;
        }
        Some(Arc::new(runtime::ScriptsAccess {
            folder: PathBuf::from(folder),
            extensions: scripts.extensions.clone(),
            catalog: scripts.catalog.clone(),
            max_files: scripts.max_files,
            max_bytes: scripts.max_bytes,
        }))
    }

    /// The read-only folder of a loaded plugin, worked out now: a call after Save sees the folder of the moment, without
    /// the commands being registered again.
    fn scripts_access_of(&self, id: &str) -> Option<Arc<runtime::ScriptsAccess>> {
        let plugin = self.plugins.iter().find(|p| p.manifest.id == id && p.status.is_loaded())?;
        self.scripts_access(plugin)
    }

    /// The plugin's own data folder, when the folder has one: `<plugins>/.data/<id>/`.
    fn data_store(&self, id: &str) -> Option<Arc<storage::Store>> {
        let folder = self.folder.as_ref()?;
        Some(Arc::new(storage::Store::new(folder.join(DATA).join(id), id.to_string(), Arc::clone(&self.log))))
    }

    /// The network a plugin may reach, when the user granted `net` and the manifest declares its hosts: the manifest's
    /// allowlist, the desktop's network and the hour's budget, which every call of the plugin shares.
    fn net_grant(&self, plugin: &Plugin) -> Option<Arc<runtime::NetGrant>> {
        let m = &plugin.manifest;
        if m.abi < 5 || !m.asks_net() || !self.permission_granted(&m.id, "net") {
            return None;
        }
        let net = m.net.as_ref()?;
        let allow_private = lock(&self.state).settings.allow_private;
        let hour = {
            let mut hours = lock(&self.net_hours);
            Arc::clone(hours.entry(m.id.clone()).or_insert_with(|| Arc::new(runtime::HourlyBudget::default())))
        };
        Some(Arc::new(runtime::NetGrant {
            net: self.link.net(allow_private),
            hosts: net.hosts.clone(),
            methods: net.methods.clone(),
            hour,
        }))
    }

    /// How much a plugin's data folder holds, bytes: what Manage > Plugins shows as "Plugin data".
    pub fn plugin_data_size(&self, id: &str) -> u64 {
        let Some(folder) = &self.folder else { return 0 };
        let mut total = 0;
        if let Ok(list) = std::fs::read_dir(folder.join(DATA).join(id)) {
            for entry in list.flatten() {
                if let Ok(meta) = entry.metadata()
                    && meta.is_file()
                {
                    total += meta.len();
                }
            }
        }
        total
    }

    /// Clears a plugin's own data — its storage and its installation's id — and nothing of the plugin itself. The next
    /// call makes a new installation id and an empty storage.
    pub fn clear_plugin_data(&mut self, id: &str) -> Result<(), String> {
        let Some(folder) = &self.folder else { return Ok(()) };
        let dir = folder.join(DATA).join(id);
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("the plugin's data can't be removed: {e}")),
        }
        *lock(&self.session_instance) = None;
        self.log.note(id, Level::Info, "the user cleared the plugin's data");
        Ok(())
    }

    /// Registers every loaded plugin's functions in `session`, as commands of it. A session keeps the commands
    /// of the plugins of the moment; a plugin switched off since the last call has none.
    pub fn register(&self, session: &mut Session) {
        session.clear_external();
        // The commands read the settings (and so the scripts folder) when they run, not when they are registered: saving
        // a Settings window changes `state.json` and nothing else, so the palettes are not rebuilt and don't flicker.
        let plugins = Arc::new(self.clone());
        for plugin in self.plugins.iter().filter(|p| p.status.is_loaded()) {
            let Some(rt) = &plugin.runtime else { continue };
            // What the call gets besides its parameters: the plugin's data folder, its network when allowed, and the
            // session's fallback id. Worked out once per plugin, not once per function.
            let data = if plugin.manifest.abi >= 5 { self.data_store(&plugin.manifest.id) } else { None };
            let net = self.net_grant(plugin);
            let instance = Arc::clone(&self.session_instance);
            let host = Arc::clone(&self.host);
            for f in &plugin.manifest.functions {
                let id = command_id(&plugin.manifest.id, &f.id);
                let params = serde_json::to_string(&f.params).unwrap_or_else(|_| "{}".to_string());
                let menu = f.tab.as_ref().map(|tab| format!("{tab} > {}", plugin.manifest.panel_name(f)));
                let step = format!("{}: {}", plugin.manifest.name, f.label);
                // The manifest asks for the permission; only the user's grant lets the call through.
                let files = plugin.manifest.asks_for_files() && self.permission_granted(&plugin.manifest.id, "files");
                let update = self.update_call(plugin);
                let (plugin_id, function, log) = (plugin.manifest.id.clone(), f.id.clone(), Arc::clone(&self.log));
                let error_hints = plugin.manifest.error_hints.clone();
                // Each command's closure owns its copies: one plugin's functions share the data folder and the network.
                let (net, data, instance, host) = (net.clone(), data.clone(), Arc::clone(&instance), Arc::clone(&host));
                let rt = Arc::clone(rt);
                let plugins = Arc::clone(&plugins);
                let run = move |session: &mut Session, params: &Value| {
                    let progress = session.progress.clone();
                    let selection = session.selection.clone();
                    let settings = plugins.plugin_settings(&plugin_id);
                    // Read the saved budget on every call: changing Settings takes effect without re-registering.
                    let limits = runtime::Limits::from_plugin_settings(&settings);
                    let call = runtime::Call {
                        files,
                        update: update.clone(),
                        params,
                        log: &log,
                        limits,
                        settings,
                        scripts: plugins.scripts_access_of(&plugin_id),
                        progress,
                        net: net.clone(),
                        data: data.clone(),
                        instance: Arc::clone(&instance),
                        selection,
                        host: Arc::clone(&host),
                        error_hints: error_hints.clone(),
                    };
                    session.transaction(&step, |s| rt.invoke_call(s, &plugin_id, &function, call))
                };
                let command = ExternalCommand {
                    id,
                    label: f.label.clone(),
                    aliases: Vec::new(),
                    params,
                    menu,
                    plugin: plugin.manifest.id.clone(),
                    run: Arc::new(run),
                };
                if let Err(e) = session.register(command) {
                    self.log.note(&plugin.manifest.id, Level::Error, e);
                }
            }
        }
    }

    /// The update call a loaded plugin's functions carry, when the user let it update itself. No grant: none,
    /// and the host functions answer that the plugin isn't allowed.
    fn update_call(&self, plugin: &Plugin) -> Option<Arc<update::UpdateCall>> {
        let m = &plugin.manifest;
        if !m.asks_for_update() || !self.permission_granted(&m.id, "update") {
            return None;
        }
        let feed = m.update.as_ref().map(|u| u.feed.clone()).unwrap_or_default();
        let public_key = m.update.as_ref().and_then(|u| u.public_key.clone());
        Some(Arc::new(update::UpdateCall {
            service: Arc::clone(&self.updater),
            target: update::UpdateTarget {
                id: m.id.clone(),
                name: m.name.clone(),
                version: m.version.clone(),
                folder: plugin.folder.clone(),
                manifest_path: plugin.manifest_path.clone(),
                feed,
                public_key,
                abi: m.abi,
            },
        }))
    }

    /// The update settings the user chose: asked before every install, unsigned feeds, local addresses, backups.
    pub fn update_settings(&self) -> UpdateSettings {
        lock(&self.state).settings.clone()
    }

    /// Keeps the user's update settings in `state.json`.
    pub fn set_update_settings(&self, settings: UpdateSettings) -> Result<(), String> {
        lock(&self.state).settings = settings;
        self.save_state()
    }

    /// The updater, for the window's checks: the same network, folder and state the plugins' calls use.
    pub fn updater(&self) -> &Arc<update::Updater> {
        &self.updater
    }

    /// Whether the plugin's new version is installed on disk and waits to be loaded.
    pub fn restart_required(&self, id: &str) -> bool {
        lock(&self.restart).iter().any(|p| p == id)
    }

    /// The plugins whose installed version waits to be loaded by the running app.
    pub fn restarts(&self) -> Vec<String> {
        lock(&self.restart).iter().cloned().collect()
    }

    /// The update history of one plugin, newest last.
    pub fn update_history(&self, id: &str) -> Vec<UpdateRecord> {
        lock(&self.state).updates.iter().filter(|r| r.id == id).cloned().collect()
    }

    /// Checks one plugin's channel. `force` is the window's button, once a minute; a plugin's own call is cached
    /// for an hour. Only the button's check enables [`Plugins::manual_check_ready`].
    pub fn check_update(&self, id: &str, force: bool) -> Result<update::Check, String> {
        let target = self.update_target(id)?;
        self.updater.check(&target, force, false)
    }

    /// Whether the user pressed Check for update for this plugin: Update now waits for that, while the startup
    /// check alone never lights the button.
    pub fn manual_check_ready(&self, id: &str) -> bool {
        self.updater.manual_check_ready(id)
    }

    /// Installs the version a check found. `approved` is the user's answer in the window; a plugin's own call
    /// leaves it false and the updater asks [`Consent`](update::Consent) when it must.
    pub fn apply_update(&self, id: &str, approved: bool) -> Result<update::Installed, String> {
        let target = self.update_target(id)?;
        self.updater.apply(&target, approved, update::By::Manual)
    }

    /// What Update now would install and why it needs a yes, with nothing installed.
    pub fn review_update(&self, id: &str) -> Result<update::ConsentPrompt, String> {
        let target = self.update_target(id)?;
        self.updater.review(&target)
    }

    /// Installs what [`Plugins::review_update`] showed, and refuses when the channel offers something else now.
    pub fn apply_reviewed(&self, shown: &update::ConsentPrompt) -> Result<update::Installed, String> {
        let target = self.update_target(&shown.plugin)?;
        self.updater.apply_reviewed(&target, shown)
    }

    /// Swaps a plugin's folder with its newest backup (or `backup`, when given) and marks it for a reload.
    pub fn rollback_update(&self, id: &str, backup: Option<&Path>) -> Result<update::Installed, String> {
        let target = self.update_target(id)?;
        self.updater.rollback(&target, backup)
    }

    /// The backup folders of a plugin, newest first.
    pub fn backups(&self, id: &str) -> Vec<update::BackupInfo> {
        match self.update_target(id) {
            Ok(target) => self.updater.backups(&target),
            Err(_) => Vec::new(),
        }
    }

    fn update_target(&self, id: &str) -> Result<update::UpdateTarget, String> {
        let plugin = self.plugins.iter().find(|p| p.manifest.id == id).ok_or_else(|| format!("there is no plugin `{id}`"))?;
        let m = &plugin.manifest;
        let feed = m.update.as_ref().map(|u| u.feed.clone()).unwrap_or_default();
        let public_key = m.update.as_ref().and_then(|u| u.public_key.clone());
        Ok(update::UpdateTarget {
            id: m.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            folder: plugin.folder.clone(),
            manifest_path: plugin.manifest_path.clone(),
            feed,
            public_key,
            abi: m.abi,
        })
    }

    /// Whether any loaded plugin both asks for and was granted updating: the start's check has work to do.
    pub fn has_update_grants(&self) -> bool {
        self.plugins
            .iter()
            .any(|p| p.status.is_loaded() && p.manifest.asks_for_update() && self.permission_granted(&p.manifest.id, "update"))
    }

    /// The once-a-start check: each plugin the user allowed to update is checked in turn and a newer version is
    /// installed without a question. "Enable automatic updates" is the answer to the first channel too; a changed key, new
    /// permissions, an unsigned feed or the "ask every time" setting still stop it. No timer follows. Each failure
    /// is one line in the log, never a modal window.
    pub fn updates_on_start(&self) -> Vec<String> {
        let mut done = Vec::new();
        let ids: Vec<String> = self
            .plugins
            .iter()
            .filter(|p| p.status.is_loaded() && p.manifest.asks_for_update() && self.permission_granted(&p.manifest.id, "update"))
            .map(|p| p.manifest.id.clone())
            .collect();
        for id in ids {
            let Ok(target) = self.update_target(&id) else { continue };
            match self.updater.check(&target, false, false) {
                Ok(check) if check.available != check.current => {
                    // No button is pressed at start: the permission is the answer, and the version is installed and loaded
                    // before the window comes up. Only a changed key, new permissions, an unsigned feed or "ask every
                    // time" can still refuse, and then the automatic install stops with one log line.
                    match self.updater.apply(&target, false, update::By::Auto) {
                        Ok(installed) => done.push(format!("{id}: {} installed", installed.installed)),
                        Err(e) => self.log.note(&id, Level::Info, format!("update: {e}")),
                    }
                }
                Ok(_) => {}
                Err(e) => self.log.note(&id, Level::Warning, format!("update check: {e}")),
            }
        }
        done
    }

    /// The log of the folder: load failures and what the plugins wrote.
    pub fn log(&self) -> Vec<Entry> {
        self.log.entries()
    }

    /// Adds a line to the folder's log under a plugin's name: what the window says about an answer it couldn't show,
    /// such as a report whose format it doesn't know.
    pub fn note(&self, plugin: &str, level: Level, text: impl Into<String>) {
        self.log.note(plugin, level, text);
    }

    /// The ribbon tabs the loaded plugins declare, in the order the plugins were read. The common `Plugins`
    /// section comes last. A plugin whose functions are all panel-only but that declares settings gets a tab of its
    /// own, so the window can put the automatic Settings button there.
    pub fn tabs(&self) -> Vec<RibbonTab> {
        let mut tabs: Vec<RibbonTab> = Vec::new();
        let mut common = Vec::new();
        let mut commands: Vec<TabbedCommand> = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.status.is_loaded()) {
            for f in &plugin.manifest.functions {
                // A function only a panel calls has no button on the ribbon.
                if !f.ui.on_ribbon() {
                    continue;
                }
                let tab = plugin.manifest.tab_name(f);
                let panel = plugin.manifest.panel_name(f);
                let order = f.order.unwrap_or(0);
                let command =
                    RibbonCommand { id: command_id(&plugin.manifest.id, &f.id), label: f.label.clone(), icon: f.icon.clone(), order };
                match &tab {
                    Some(_) => commands.push((tab, plugin.manifest.id.clone(), plugin.manifest.icon.clone(), panel, command)),
                    None => common.push((plugin.manifest.id.clone(), panel, command)),
                }
            }
        }
        for (tab_name, plugin_id, icon, panel_name, command) in commands {
            let index = match tabs.iter().position(|t| t.name == tab_name) {
                Some(i) => i,
                None => {
                    tabs.push(RibbonTab { name: tab_name, icon, plugins: Vec::new(), panels: Vec::new() });
                    tabs.len() - 1
                }
            };
            if !tabs[index].plugins.contains(&plugin_id) {
                tabs[index].plugins.push(plugin_id);
            }
            push_command(&mut tabs[index].panels, panel_name, command);
        }
        if !common.is_empty() {
            let mut panels = Vec::new();
            let mut plugins = Vec::new();
            for (plugin_id, panel, command) in common {
                if !plugins.contains(&plugin_id) {
                    plugins.push(plugin_id);
                }
                push_command(&mut panels, panel, command);
            }
            tabs.push(RibbonTab { name: None, icon: None, plugins, panels });
        }
        // A plugin that brings only panels and a Settings window still gets its tab: the host adds
        // the automatic Settings button there, with the plugin's name and icon. A plugin with a
        // ribbon function is already in a tab, common or named, and is left there.
        for plugin in self.plugins.iter().filter(|p| p.status.is_loaded()) {
            if plugin.manifest.settings.is_none() {
                continue;
            }
            if tabs.iter().any(|tab| tab.plugins.contains(&plugin.manifest.id)) {
                continue;
            }
            tabs.push(RibbonTab {
                name: Some(plugin.manifest.name.clone()),
                icon: plugin.manifest.icon.clone(),
                plugins: vec![plugin.manifest.id.clone()],
                panels: Vec::new(),
            });
        }
        for tab in &mut tabs {
            for panel in &mut tab.panels {
                panel.commands.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase())));
            }
        }
        tabs
    }

    /// The panels the loaded plugins declare, the order the plugins were read, then each panel's `order`, then its id.
    pub fn panels(&self) -> Vec<PluginPanel> {
        let mut out = Vec::new();
        for plugin in self.plugins.iter().filter(|p| p.status.is_loaded()) {
            let mut panels: Vec<&Panel> = plugin.manifest.panels.iter().collect();
            panels.sort_by(|a, b| a.order.unwrap_or(0).cmp(&b.order.unwrap_or(0)).then_with(|| a.id.cmp(&b.id)));
            for panel in panels {
                out.push(PluginPanel {
                    plugin: plugin.manifest.id.clone(),
                    plugin_name: plugin.manifest.name.clone(),
                    id: panel.id.clone(),
                    title: panel.title.clone(),
                    icon: panel.icon.clone().or_else(|| plugin.manifest.icon.clone()),
                    plugin_icon: plugin.manifest.icon.clone(),
                    has_settings: plugin.manifest.settings.is_some(),
                    order: panel.order.unwrap_or(0),
                    dock: panel.dock,
                    on_open: panel.on_open.clone(),
                    refresh: panel.refresh.clone(),
                    widgets: panel.widgets.clone(),
                });
            }
        }
        out
    }

    /// A map from a command id to the plugin that brings it, for the window's lists.
    pub fn owners(&self) -> BTreeMap<String, String> {
        let mut owners = BTreeMap::new();
        for p in self.plugins.iter().filter(|p| p.status.is_loaded()) {
            for f in &p.manifest.functions {
                owners.insert(command_id(&p.manifest.id, &f.id), p.manifest.name.clone());
            }
        }
        owners
    }
}

fn push_command(panels: &mut Vec<RibbonPanel>, panel: String, command: RibbonCommand) {
    match panels.iter_mut().find(|p| p.name == panel) {
        Some(p) => p.commands.push(command),
        None => panels.push(RibbonPanel { name: panel, commands: vec![command] }),
    }
}

/// Gives an ABI 4 plugin's `describe` answer to its manifest before the commands are registered: the host validates it
/// by the manifest's rules, and a plugin whose answer is missing or wrong is failed without a UI.
fn describe_into(plugin: &mut Plugin, rt: &runtime::Runtime, log: &Arc<Log>, host: &Arc<host::Host>) -> Result<(), String> {
    let value = rt.describe(&plugin.manifest.id, log, host).map_err(|e| format!("the plugin of ABI 4 has no `describe` answer: {e}"))?;
    let described: manifest::Described =
        serde_json::from_value(value).map_err(|e| format!("the plugin of ABI 4's `describe` answer isn't valid: {e}"))?;
    described.apply_to(&mut plugin.manifest);
    plugin.manifest.check().map_err(|e| format!("the plugin of ABI 4's `describe` answer isn't valid: {e}"))
}

fn load_runtime(manifest: &Manifest, manifest_path: &Path) -> Result<runtime::Runtime, String> {
    let module = manifest.module_path(manifest_path);
    let size = std::fs::metadata(&module).map_err(|e| format!("{}: {e}", module.display()))?.len();
    if size > manifest::MAX_MODULE {
        return Err(format!("{} is too large ({size} bytes; a module is up to {} MB)", module.display(), manifest::MAX_MODULE >> 20));
    }
    let bytes = std::fs::read(&module).map_err(|e| format!("{}: {e}", module.display()))?;
    runtime::Runtime::new_for(manifest.abi, &bytes)
}

/// Removes the data folders of plugins that are gone: `.data/<id>` with no plugin of that id any more. A plugin that is
/// switched off or failed to load is still there, and keeps its data.
fn gc_data(folder: &Path, plugins: &[Plugin], log: &Log) {
    let root = folder.join(DATA);
    let Ok(list) = std::fs::read_dir(&root) else { return };
    for entry in list.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if plugins.iter().any(|p| p.manifest.id == name) {
            continue;
        }
        if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) && std::fs::remove_dir_all(entry.path()).is_ok() {
            log.note("plugins", Level::Info, format!("removed the data of `{name}`, which has no plugin"));
        }
    }
}

/// Whether a folder in the plugin folder belongs to the updater rather than to a plugin: an unpacking
/// `.update-<id>-…` folder, or a `<id>.backup-<date>-<time>` kept by [`Plugins::rollback_update`].
fn is_update_work(name: &str) -> bool {
    if name.starts_with(update::TEMP_PREFIX) {
        return true;
    }
    let Some((id, stamp)) = name.rsplit_once(update::BACKUP_PREFIX) else { return false };
    !id.is_empty() && is_stamp(stamp)
}

/// `YYYY-MM-DD-HH-MM-SS`, optionally followed by `-`, or by `-<n>` when two backups fell in one second. Older
/// versions wrote a trailing `-` where the date's `Z` was; it is still recognized.
fn is_stamp(stamp: &str) -> bool {
    let bytes = stamp.as_bytes();
    if bytes.len() < 19 {
        return false;
    }
    for (i, byte) in bytes[..19].iter().enumerate() {
        let good = match i {
            4 | 7 | 10 | 13 | 16 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        };
        if !good {
            return false;
        }
    }
    match &bytes[19..] {
        [] | [b'-'] => true,
        [b'-', rest @ ..] => !rest.is_empty() && rest.iter().all(u8::is_ascii_digit),
        _ => false,
    }
}

/// The folder's state: the plugins switched off and the permissions the user granted. A folder written before
/// the state kept permissions has `disabled.json`, read as the switched-off list alone; a `state.json` beside it
/// is what is saved from now on.
fn read_state(folder: &Path, log: &Log) -> StateFile {
    let state = folder.join(STATE);
    let (path, legacy) = if state.is_file() { (state, false) } else { (folder.join(LEGACY_STATE), true) };
    let text = match std::fs::metadata(&path) {
        Ok(m) if m.len() > MAX_STATE => {
            log.note("plugins", Level::Warning, format!("{} is too large: the plugins' state is ignored", path.display()));
            return StateFile::default();
        }
        Ok(_) => match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                log.note("plugins", Level::Warning, format!("{}: {e}", path.display()));
                return StateFile::default();
            }
        },
        Err(_) => return StateFile::default(),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(value) => {
            match serde_json::from_value::<StateFile>(value) {
                Ok(file) => limited(file),
                // An older file had the disabled list alone; it is still one.
                Err(e) if legacy => match serde_json::from_str::<LegacyDisabled>(&text) {
                    Ok(file) => StateFile { disabled: file.disabled, ..StateFile::default() },
                    Err(_) => {
                        log.note("plugins", Level::Warning, format!("{} isn't a plugin state: {e}", path.display()));
                        StateFile::default()
                    }
                },
                Err(e) => {
                    log.note("plugins", Level::Warning, format!("{} isn't a plugin state: {e}", path.display()));
                    StateFile::default()
                }
            }
        }
        Err(e) => {
            log.note("plugins", Level::Warning, format!("{} isn't a plugin state: {e}", path.display()));
            StateFile::default()
        }
    }
}

/// A state file read, held to the limits: long lists are cut, the newest history stays.
fn limited(mut file: StateFile) -> StateFile {
    file.disabled.truncate(MAX_DISABLED);
    file.permissions.retain(|_, list| !list.is_empty());
    file.permissions = file
        .permissions
        .into_iter()
        .take(MAX_DISABLED)
        .map(|(id, mut list)| {
            list.truncate(MAX_GRANTS);
            (id, list)
        })
        .collect();
    file.update = file.update.into_iter().take(MAX_DISABLED).collect();
    file.plugin_settings.retain(|_, values| !values.is_empty());
    file.plugin_settings = file
        .plugin_settings
        .into_iter()
        .take(MAX_DISABLED)
        .map(|(id, values)| (id, values.into_iter().take(MAX_SETTINGS).collect()))
        .collect();
    if file.updates.len() > MAX_HISTORY {
        let extra = file.updates.len() - MAX_HISTORY;
        file.updates.drain(..extra);
    }
    file.settings.backups = file.settings.backups.min(10);
    file
}

/// The state file, written whole and atomically: a crash leaves the previous one, never half a file.
pub(crate) fn write_state(folder: &Path, state: &StateFile) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let path = folder.join(STATE);
    let state = limited(state.clone());
    let text = serde_json::to_string_pretty(&state).map_err(|e| e.to_string())?;
    let part = path.with_extension("json.part");
    std::fs::write(&part, text).map_err(|e| format!("{}: {e}", part.display()))?;
    std::fs::rename(&part, &path).map_err(|e| format!("{}: {e}", path.display()))
}

/// A lock that a panic can't leave poisoned: the state is a plain file, and a half-written one is refused by
/// the parsers anyway.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// The state file an older version wrote: the switched-off list alone.
#[derive(Deserialize)]
struct LegacyDisabled {
    #[serde(default)]
    disabled: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_file_keeps_the_plugin_settings() {
        let folder = tempfile::tempdir().unwrap();
        let mut state = StateFile::default();
        state
            .plugin_settings
            .insert("bimcraft-scripts".into(), BTreeMap::from([("folder".to_string(), Value::String("/tmp/scripts".into()))]));
        write_state(folder.path(), &state).unwrap();
        let log = Log::new();
        let read = read_state(folder.path(), &log);
        assert_eq!(read.plugin_settings["bimcraft-scripts"]["folder"], Value::String("/tmp/scripts".into()));
        assert!(log.entries().is_empty(), "{:?}", log.entries());
    }

    #[test]
    fn an_old_state_file_with_profiles_loads_and_writes_none_back() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(STATE), r#"{"limits": {"bimcraft-scripts": "extended"}}"#).unwrap();
        let log = Log::new();
        let read = read_state(folder.path(), &log);
        assert!(read._limits.is_some(), "the old field is accepted");
        assert!(log.entries().is_empty(), "an old profile is no warning: there is one budget now");
        write_state(folder.path(), &read).unwrap();
        let text = std::fs::read_to_string(folder.path().join(STATE)).unwrap();
        assert!(!text.contains("limits"), "the field is not written back: {text}");
    }
}
