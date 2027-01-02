//! The sandbox: the wasmi interpreter, the host functions of ABIs 1 and 2, and the limits a plugin call runs under.
//!
//! A plugin call gets a fresh instance, its own memory, fuel for about a second of work, a command budget and
//! a reply cap. It sees no files, no clock, no randomness and no network: those are not imported, so they are
//! not there to be called. A trap, an out-of-fuel error, a memory limit or bad JSON is an error of the call;
//! the application and the session stay up.
//!
//! A plugin that runs out of fuel or traps never gets to say where it was, and "all fuel consumed by
//! WebAssembly" names nothing. So every call keeps the last steps the plugin took — each command with its
//! parameters, each log line, `info` — with the fuel left when each began: a stopped call's error names the last,
//! and the plugin log keeps the whole trail, which says what the fuel went on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use wasmi::{Caller, Config, Engine, Error, Extern, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};

use bimcraft_core::engine::{self, Session};
use bimcraft_core::progress::Progress;
use bimcraft_update::HttpRequest;

use crate::Log;
use crate::host::Host;
use crate::manifest::{ABI, NET_METHODS};
use crate::storage::{self, Store as DataStore};
use crate::update::{NOT_ALLOWED, UpdateCall};

/// Fuel of one call: wasmi counts an instruction as about one. It is the only mechanism that stops a guest's code; a host
/// command runs as long as it needs and spends no fuel.
pub const DEFAULT_FUEL: u64 = 500_000_000;
/// The smallest fuel budget a plugin may ask for in its Settings, in millions of instructions.
pub const MIN_FUEL_M: u64 = 500;
/// The default fuel budget in millions of instructions.
pub const DEFAULT_FUEL_M: u64 = DEFAULT_FUEL / 1_000_000;
/// The largest fuel budget a plugin may ask for in its Settings, in millions of instructions: 10 billion fuel.
pub const MAX_FUEL_M: u64 = 10000;
/// The most memory a guest may have, bytes.
pub const MEMORY: usize = 64 << 20;
/// The most elements a guest's tables may hold, in all: a host keeps room for a call's own tables, and no plugin
/// needs more than the few thousand a function table takes.
pub const TABLE_ELEMENTS: usize = 16_384;
/// The most tables, instances and memories a guest's instance may declare.
pub const TABLES: usize = 4;
pub const INSTANCES: usize = 8;
pub const MEMORIES: usize = 1;
/// The most commands one plugin call may run.
pub const DEFAULT_COMMANDS: usize = 5_000;
/// The most a plugin's reply may be, bytes (the bridge's line limit).
pub const MAX_REPLY: usize = 16 << 20;
/// The most bytes one ABI 6 file may hold: a larger read or write is `file_too_large`.
pub const MAX_FILE_BYTES: usize = 8 << 20;
/// The most bytes all file reads and writes may move in one call: a larger total is `file_too_large`.
pub const MAX_FILE_CALL_BYTES: usize = 32 << 20;
/// The most bytes one JSON file request may hold: one file plus its path and JSON framing.
const MAX_FILE_REQUEST: usize = MAX_FILE_BYTES + (64 << 10);
/// The most one log line may be, characters.
pub const MAX_LOG: usize = 4096;
/// How long one batch may really take before it is stopped: a hang guard, not a work limit. Thirty minutes is far
/// above a normal call; a host command that runs longer is reported after it returns.
pub const MAX_BATCH: Duration = Duration::from_secs(30 * 60);

/// The budget of one plugin call: how much interpreted work and how many model commands it may use. There is one budget
/// for every plugin and every call; the wall clock is not a limit — a host command may take as long as it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub fuel: u64,
    pub commands: usize,
    /// The budget's name in an error: `default`, `settings` or `describe`.
    pub profile: &'static str,
}

impl Limits {
    /// What every call gets: 500 M fuel and 5000 commands.
    pub const DEFAULT: Limits = Limits { fuel: DEFAULT_FUEL, commands: DEFAULT_COMMANDS, profile: "default" };
    /// The budget of `describe`: a plugin only describes itself, so it runs no model commands.
    pub const DESCRIBE: Limits = Limits { fuel: 50_000_000, commands: 0, profile: "describe" };
    /// The budget from a plugin's Settings `fuel_budget`, in millions of fuel, clamped to `MIN_FUEL_M..=MAX_FUEL_M`.
    /// Without it, or with a bad value, every plugin gets [`Limits::DEFAULT`]. The command count and the batch guard
    /// never change; only this plugin's calls use its own budget.
    pub fn from_plugin_settings(settings: &Value) -> Limits {
        let Some(m) = settings.get("fuel_budget").and_then(Value::as_u64).filter(|m| *m > 0) else {
            return Limits::DEFAULT;
        };
        Limits { fuel: m.clamp(MIN_FUEL_M, MAX_FUEL_M).saturating_mul(1_000_000), commands: DEFAULT_COMMANDS, profile: "settings" }
    }
}
/// The most steps of a call the trace keeps: the last ones are the ones an error is about.
const MAX_TRACE: usize = 8;
/// The most of a step's text the trace keeps, characters: a command's parameters can be long.
const MAX_STEP: usize = 160;

/// The exports a plugin module must have.
const EXPORTS: [&str; 3] = ["memory", "bimcraft_alloc", "bimcraft_run"];
/// The host functions the ABIs provide: `execute`, `log` and `info`, the `update_check`/`update_apply` pair a plugin
/// that declares the `update` permission may call, and the ABI 3 settings and scripts reads. ABI 5 adds the network, the
/// plugin's storage and the installation's id. ABI 6 adds file reads and writes in the plugin's own data folder.
/// ABI 2 adds panels in the answer, not an import.
const HOST: [&str; 17] = [
    "execute",
    "log",
    "info",
    "update_check",
    "update_apply",
    "settings",
    "scripts_list",
    "scripts_read",
    "http",
    "storage_get",
    "storage_set",
    "storage_remove",
    "instance_id",
    "file_read",
    "file_write",
    "file_list",
    "file_exists",
];
/// The most names an ABI 5 module may import: the thirteen it had.
const HOST_BEFORE_6: usize = 13;
/// The most names an ABI 3 or 4 module may import: the eight it had.
const HOST_BEFORE_5: usize = 8;
/// The most names an ABI 1 or 2 module may import.
const HOST_BEFORE_3: usize = 5;

/// The most HTTP calls one plugin call may make.
pub const MAX_HTTP_CALLS: usize = 3;
/// The most one plugin may make in an hour, across its calls.
pub const MAX_HTTP_PER_HOUR: usize = 60;
/// The most a request's body may be, bytes.
pub const MAX_HTTP_BODY: usize = 64 << 10;
/// The most a request may carry in all, bytes read from the guest: method, URL, headers and body.
const MAX_HTTP_REQUEST: usize = 128 << 10;
/// The most an answer's body may be, bytes.
pub const MAX_HTTP_REPLY: usize = 256 << 10;
/// The headers a plugin may set. The host sets the rest: `host`, `cookie`, `user-agent`, `content-length`, `connection`.
pub const HTTP_HEADERS: [&str; 3] = ["content-type", "accept", "authorization"];

/// The hour's budget of a plugin's requests, shared by its calls: at most [`MAX_HTTP_PER_HOUR`] in any hour.
#[derive(Debug)]
pub struct HourlyBudget {
    window: std::sync::Mutex<(Instant, usize)>,
}

impl Default for HourlyBudget {
    fn default() -> Self {
        HourlyBudget { window: std::sync::Mutex::new((Instant::now(), 0)) }
    }
}

impl HourlyBudget {
    /// Takes one of the hour's requests, answering whether one was left.
    pub fn take(&self) -> bool {
        let mut window = self.window.lock().unwrap_or_else(|p| p.into_inner());
        if window.0.elapsed() >= Duration::from_secs(60 * 60) {
            *window = (Instant::now(), 0);
        }
        if window.1 >= MAX_HTTP_PER_HOUR {
            return false;
        }
        window.1 += 1;
        true
    }
}

/// The network a plugin of ABI 5 may reach, when the user allowed it: the hosts and methods its manifest declares, the
/// network itself and the hour's budget. A call makes its own count of [`MAX_HTTP_CALLS`].
pub struct NetGrant {
    pub net: Arc<dyn bimcraft_update::Net>,
    pub hosts: Vec<String>,
    pub methods: Vec<String>,
    pub hour: Arc<HourlyBudget>,
}

impl NetGrant {
    /// Whether the manifest declared `method`: no methods at all means GET alone.
    pub fn allows(&self, method: &str) -> bool {
        if self.methods.is_empty() { method == "GET" } else { self.methods.iter().any(|m| m == method) }
    }
}

/// The commands that touch the disk are marked on the [`bimcraft_core::engine::Command`] itself, next to their
/// parameters, and [`engine::touches_files`] reads the mark and, for a command that only sometimes takes a path,
/// its parameters. The plugin crate keeps no list of its own, so a command added since cannot slip through.
fn needs_files(cmd: &bimcraft_core::engine::Command, params: &Value) -> Option<bimcraft_core::engine::Files> {
    engine::touches_files(cmd, params)
}

/// A compiled module, and the engine it belongs to. One is made per plugin at load and shared by its calls.
pub struct Runtime {
    engine: Engine,
    module: Module,
    /// The ABI this module was compiled for: only ABI 5 has storage and a failure journal.
    abi: u32,
    /// A store kept between clean calls of this exact compiled module, so a guest can hold decoded bytecode in
    /// its own static memory across `@next` batches. Dropped on any trap, out-of-fuel or timeout; a new module
    /// (a new plugin version) has a new Runtime and therefore a new store.
    store: std::sync::Mutex<Option<Store<HostState>>>,
}

/// What one plugin call brings: its permissions, its parameters, the log, the user's limit profile and, when the user
/// allowed it, its update channel and the read-only script folder.
pub struct Call<'a> {
    pub files: bool,
    pub update: Option<Arc<UpdateCall>>,
    pub params: &'a Value,
    pub log: &'a std::sync::Arc<Log>,
    /// The budget of this call: [`Limits::DEFAULT`].
    pub limits: Limits,
    /// The values the user saved in the plugin's Settings window: `{}` when it has none.
    pub settings: Value,
    /// The folder the user chose for the plugin's debug scripts, when it may read them.
    pub scripts: Option<Arc<ScriptsAccess>>,
    /// How far a script says it has got, and its Cancel: shared with the panel that started the call.
    pub progress: Option<Arc<Progress>>,
    /// The network the plugin may reach, when the user granted `net` and the manifest declares its hosts.
    pub net: Option<Arc<NetGrant>>,
    /// The plugin's data folder: its storage and its installation's id.
    pub data: Option<Arc<DataStore>>,
    /// The id one session falls back to when the data folder can't be written.
    pub instance: Arc<std::sync::Mutex<Option<String>>>,
    /// The front end's selection when this call started: element ids, read only through `host_info`.
    pub selection: Vec<bimcraft_core::model::Id>,
    /// The installation's host id and trusted clock, shared by the plugins of this folder.
    pub host: Arc<Host>,
    /// One-line hints this plugin declared in `describe` for the host's own sandbox errors.
    pub error_hints: std::collections::BTreeMap<String, String>,
}

/// The read-only script folder the user chose for a plugin: what it may list and read, and how much.
#[derive(Clone, Debug)]
pub struct ScriptsAccess {
    /// The folder the Settings window saved.
    pub folder: std::path::PathBuf,
    /// The extensions it may read, without the dot (`py`).
    pub extensions: Vec<String>,
    /// The catalog's file name, `scripts.json`.
    pub catalog: String,
    /// The most files `scripts_list` names.
    pub max_files: usize,
    /// The most bytes one file may be.
    pub max_bytes: u64,
}

/// What a host function sees of the call: the session the plugin works on, its permissions, how many commands
/// it has run, and the log.
struct HostState {
    /// The session the call works on: in the store while the interpreter runs, and back in the caller's slot after
    /// it, whatever way the call ends ([`Runtime::invoke`]).
    session: Option<Session>,
    /// The front end's selection snapshot for this call, read by `host_info`: never changed by the plugin.
    selection: Vec<bimcraft_core::model::Id>,
    plugin: String,
    files: bool,
    /// The plugin's update channel, when the user let it update itself: the host does the network and the disk.
    update: Option<Arc<UpdateCall>>,
    calls: usize,
    /// When this batch began: its hang guard counts from here.
    started: Instant,
    log: std::sync::Arc<Log>,
    limits: StoreLimits,
    /// The budget of this call: fuel and commands.
    budget: Limits,
    /// The user's settings for the plugin, as `bimcraft.settings` answers them.
    settings: Value,
    /// The script folder the plugin may read, when the user granted `files` and chose one.
    scripts: Option<Arc<ScriptsAccess>>,
    /// Where a script reports its progress, and its Cancel.
    progress: Option<Arc<Progress>>,
    /// The network the plugin may reach, when the user granted `net`: its manifest's hosts and methods, and the budget.
    net: Option<Arc<NetGrant>>,
    /// The plugin's own data folder, for its storage and its installation's id.
    data: Option<Arc<DataStore>>,
    /// The id one session falls back to when the data folder can't be written: the same for every call of the session.
    instance: Arc<std::sync::Mutex<Option<String>>>,
    /// The HTTP calls this call has made: at most [`MAX_HTTP_CALLS`].
    http: usize,
    /// The host ABI the module was built for: ABI 6 gates the file imports.
    abi: u32,
    /// The bytes all ABI 6 file calls have moved in this call: at most [`MAX_FILE_CALL_BYTES`].
    file_bytes: usize,
    /// The last valid `@progress <done>/<total>` a script reported, for the fuel estimate when it stops.
    progress_done: Option<(u64, u64)>,
    /// The last things the plugin did, for the error and the log of a call the sandbox stops: a plugin that
    /// runs out of fuel or traps never gets to say where it was.
    trace: Vec<Step>,
    /// The installation's host id and trusted clock.
    host: Arc<Host>,
    /// The batch's hang guard; [`MAX_BATCH`] for every real call, shorter only for a test.
    batch_limit: Duration,
}

/// What a plugin did in a call: the host function it called, with its arguments, and the fuel that was left
/// when it called it. Two of them read together say what the first one used.
#[derive(Clone, Debug)]
struct Step {
    /// `execute elements {"category":"wall"}`, `log …` or `info`.
    text: String,
    /// Fuel left when the step began.
    fuel: u64,
}

/// Why a call failed: what to say, and whether the sandbox stopped it before the plugin could say anything
/// itself, which is when the steps it took are worth showing.
struct Failed {
    why: String,
    stopped: bool,
}

impl Failed {
    /// The plugin's own error: it said why, so where it was adds nothing.
    fn said(why: impl Into<String>) -> Failed {
        Failed { why: why.into(), stopped: false }
    }

    /// The sandbox's: a trap, the fuel or the memory. The plugin never got to say where it was.
    fn halted(why: impl Into<String>) -> Failed {
        Failed { why: why.into(), stopped: true }
    }
}

/// A safe classification of a sandbox stop: its stable `kind` and a short fixed English message that never repeats the
/// raw `why`, command parameters, paths or the project. The strings match wasmi's stable messages; an unknown one is a
/// trap.
fn failure_kind(why: &str) -> (&'static str, &'static str) {
    let lower = why.to_ascii_lowercase();
    if lower.contains("all fuel consumed") || lower.contains("out of fuel") {
        ("fuel", "all fuel consumed")
    } else if lower.contains("took more than") && lower.contains("min") && lower.contains("stopped") {
        ("timeout", "batch exceeded 30 min")
    } else if lower.contains("isn't json") || lower.contains("is not json") || (lower.contains("reply") && lower.contains("json")) {
        ("reply", "reply is not JSON")
    } else if lower.contains("reply is over")
        || lower.contains("reply is up to")
        || lower.contains("a reply is up to")
        || lower.contains("reply is too large")
    {
        ("reply", "reply is too large")
    } else if lower.contains("reply")
        && (lower.contains("pointer") || lower.contains("length") || lower.contains("couldn't be read") || lower.contains("malformed"))
    {
        ("reply", "reply is malformed")
    } else if lower.contains("out of system memory")
        || lower.contains("growth operation limited")
        || lower.contains("out of bounds memory growth")
        || lower.contains("resource limiter denied")
        || lower.contains("tried to allocate more virtual memory")
        || lower.contains("its tables hold")
        || (lower.contains("more than") && lower.contains("mb of memory"))
    {
        ("memory", "memory limit exceeded")
    } else if lower.contains("no exported memory") || lower.contains("memory export is not") {
        ("module", "module has no exported memory")
    } else if lower.contains("doesn't export") || lower.contains("does not export") {
        ("module", "module is missing an export")
    } else if lower.contains("wrong signature") {
        ("module", "module export has the wrong signature")
    } else if lower.contains("didn't start") || lower.contains("doesn't load") {
        ("module", "module failed to start")
    } else if lower.contains("the parameters aren't json") || lower.contains("the parameters are over") {
        ("host", "host error")
    } else {
        ("trap", "wasm trap")
    }
}

/// Adds one safe failure record to the plugin's storage for ABI 5 plugins with a data folder. A storage failure is one
/// warning and never changes the call's own error; ABI 1–4 have no storage and nothing is written.
#[allow(clippy::too_many_arguments)]
fn record_call_failure(
    abi: u32,
    data: Option<&Arc<DataStore>>,
    host: &Arc<Host>,
    log: &Arc<Log>,
    plugin: &str,
    function: &str,
    kind: &'static str,
    message: &str,
) {
    if abi < 5 {
        return;
    }
    let Some(store) = data else { return };
    let at = host.facts().clock.unix_seconds();
    match store.record_failure(at, function, kind, message) {
        Ok(size) => {
            log.note(plugin, crate::Level::Info, format!("recorded a plugin failure in host.errors: `{function}` {kind} ({size} B)"))
        }
        Err(failure) => {
            log.note(plugin, crate::Level::Warning, format!("a plugin failure couldn't be recorded in host.errors: {}", failure.message))
        }
    }
}

/// Keeps the last steps of a call, dropping the oldest, with a step's text cut so a long parameter list can't
/// fill the log.
fn remember(state: &mut HostState, text: String, fuel: u64) {
    if state.trace.len() == MAX_TRACE {
        state.trace.remove(0);
    }
    let text = if text.chars().count() <= MAX_STEP {
        text
    } else {
        let mut short: String = text.chars().take(MAX_STEP).collect();
        short.push('…');
        short
    };
    state.trace.push(Step { text, fuel });
}

/// The fuel estimate to finish from the last `@progress <done>/<total>`: approximate, because steps can differ
/// widely in cost. None when no usable progress was reported.
fn fuel_estimate(used: u64, progress: Option<(u64, u64)>) -> Option<u64> {
    let (done, total) = progress?;
    if done == 0 || total < done {
        return None;
    }
    let estimate = (used as u128).saturating_mul(total as u128).div_ceil(done as u128);
    Some(u64::try_from(estimate).unwrap_or(u64::MAX))
}

/// The fuel exhaustion message: how much was spent of the budget, how many commands ran, the profile, the last
/// step and its cost, and a rough estimate from `@progress` when the script reported one.
fn fuel_report(trace: &[Step], calls: usize, left: u64, budget: Limits, progress: Option<(u64, u64)>) -> String {
    let used = budget.fuel.saturating_sub(left);
    let pct = (used as f64 / budget.fuel.max(1) as f64 * 100.0).round() as u64;
    let mut text = format!(
        "all fuel consumed: used {:.1} of {:.1} M fuel ({}%) in {calls} command(s), {} profile",
        used as f64 / 1e6,
        budget.fuel as f64 / 1e6,
        pct,
        budget.profile
    );
    if let Some(last) = trace.last() {
        text.push_str(&format!(
            "; last step cost {:.1} M fuel; it stopped at `{}`",
            last.fuel.saturating_sub(left) as f64 / 1e6,
            last.text
        ));
    }
    if let Some((done, total)) = progress
        && let Some(estimate) = fuel_estimate(used, progress)
    {
        text.push_str(&format!(
            "; estimated fuel to finish ≈ {:.1} M (approximate, based on reported progress {done}/{total})",
            estimate as f64 / 1e6
        ));
    } else {
        text.push_str("; no progress reported, so no estimate is available");
    }
    text
}

/// The steps of a failed call as one log line: how much of the call's fuel went, what each of the last steps left,
/// the cost of the last step and the fuel estimate when `@progress` was reported.
fn trail(trace: &[Step], calls: usize, left: u64, budget: Limits, progress: Option<(u64, u64)>) -> String {
    let used = budget.fuel.saturating_sub(left);
    let mut text = format!(
        "the call ran {calls} command(s) and used {:.1} of {:.1} M fuel; the last steps, and the fuel left when each ran:",
        used as f64 / 1e6,
        budget.fuel as f64 / 1e6
    );
    for step in trace {
        text.push_str(&format!(" `{}` {:.1} M,", step.text, step.fuel as f64 / 1e6));
    }
    if let Some((done, total)) = progress.filter(|(d, t)| *d > 0 && *t >= *d)
        && let Some(estimate) = fuel_estimate(used, Some((done, total)))
    {
        text.push_str(&format!(
            " estimated fuel to finish ≈ {:.1} M (approximate, based on reported progress {done}/{total})",
            estimate as f64 / 1e6
        ));
    } else if let Some(last) = trace.last() {
        text.push_str(&format!(
            " last step `{}` cost {:.1} M fuel; no progress reported, so no estimate is available",
            last.text,
            last.fuel.saturating_sub(left) as f64 / 1e6
        ));
    } else {
        text.pop();
    }
    text
}

impl Runtime {
    /// Compiles `bytes` for the newest host ABI. The module must export the ABI's memory, allocation and run functions, and
    /// may import only the host's functions: anything else is refused before it can run.
    pub fn new(bytes: &[u8]) -> Result<Runtime, String> {
        Runtime::new_for(ABI, bytes)
    }

    /// Compiles `bytes` for a plugin of host ABI `abi`: a module of ABI 1 or 2 may import only the five functions those
    /// versions had, so an old manifest can't reach ABI 3's settings or script folder through an import.
    pub fn new_for(abi: u32, bytes: &[u8]) -> Result<Runtime, String> {
        // An older ABI keeps exactly the imports it had: a manifest of ABI 4 can't reach the network or the storage.
        let allowed: &[&str] = if abi >= 6 {
            &HOST
        } else if abi >= 5 {
            &HOST[..HOST_BEFORE_6]
        } else if abi >= 3 {
            &HOST[..HOST_BEFORE_5]
        } else {
            &HOST[..HOST_BEFORE_3]
        };
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes).map_err(|e| format!("the module doesn't load: {e}"))?;
        for name in EXPORTS {
            if module.get_export(name).is_none() {
                return Err(format!("the module doesn't export `{name}`: build it with the host ABI {ABI} SDK"));
            }
        }
        if !matches!(module.get_export("memory"), Some(wasmi::ExternType::Memory(_))) {
            return Err("the module's `memory` export is not a linear memory".to_string());
        }
        for import in module.imports() {
            if import.module() != "bimcraft" || !allowed.contains(&import.name()) {
                return Err(format!(
                    "the module imports `{}` `{}`; host ABI {abi} has only {}",
                    import.module(),
                    import.name(),
                    allowed.iter().map(|h| format!("`bimcraft.{h}`")).collect::<Vec<_>>().join(", ")
                ));
            }
            if !matches!(import.ty(), wasmi::ExternType::Func(_)) {
                return Err(format!("`bimcraft.{}` is imported as something other than a function", import.name()));
            }
        }
        Ok(Runtime { engine, module, abi, store: std::sync::Mutex::new(None) })
    }

    /// Runs one function of the plugin on `session`, in the transaction its caller opened. The result is the
    /// JSON the guest returned; any trap, limit or malformed reply is the call's error.
    pub fn invoke(
        &self,
        session: &mut Session,
        plugin: &str,
        function: &str,
        files: bool,
        params: &Value,
        log: &std::sync::Arc<Log>,
    ) -> Result<Value, String> {
        self.invoke_call(
            session,
            plugin,
            function,
            Call {
                files,
                update: None,
                params,
                log,
                limits: Limits::DEFAULT,
                settings: json!({}),
                scripts: None,
                progress: None,
                net: None,
                data: None,
                instance: Arc::new(std::sync::Mutex::new(None)),
                selection: Vec::new(),
                host: Host::session(Arc::clone(log)),
                error_hints: std::collections::BTreeMap::new(),
            },
        )
    }

    /// Asks an ABI 4 module what it is before any call: `bimcraft_run("describe", {})` with no session and no model
    /// commands. `info` and `log` work; `execute`, files, update and scripts do not.
    pub fn describe(&self, plugin: &str, log: &std::sync::Arc<Log>, host: &Arc<Host>) -> Result<Value, String> {
        let budget = Limits::DESCRIBE;
        let limits = StoreLimitsBuilder::new()
            .memory_size(MEMORY)
            .table_elements(TABLE_ELEMENTS)
            .tables(TABLES)
            .instances(INSTANCES)
            .memories(MEMORIES)
            .trap_on_grow_failure(true)
            .build();
        let state = HostState {
            session: None,
            selection: Vec::new(),
            plugin: plugin.to_string(),
            files: false,
            update: None,
            calls: 0,
            started: Instant::now(),
            log: std::sync::Arc::clone(log),
            limits,
            budget,
            settings: json!({}),
            scripts: None,
            progress: None,
            net: None,
            data: None,
            instance: Arc::new(std::sync::Mutex::new(None)),
            http: 0,
            abi: self.abi,
            file_bytes: 0,
            progress_done: None,
            trace: Vec::new(),
            host: Arc::clone(host),
            batch_limit: MAX_BATCH,
        };
        // Reuse the guest's store between clean calls: its HostState is replaced whole, so no call data, trace,
        // fuel, file byte count or progress leaks from the previous call, while the guest's own memory persists.
        let mut store = match self.store.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(mut reused) => {
                *reused.data_mut() = state;
                reused
            }
            None => {
                let mut fresh = Store::new(&self.engine, state);
                fresh.limiter(|s: &mut HostState| &mut s.limits);
                fresh
            }
        };
        if let Err(e) = store.set_fuel(budget.fuel) {
            return Err(format!("plugin `{plugin}`, describe: couldn't set the fuel: {e}"));
        }
        let mut linker: Linker<HostState> = Linker::new(&self.engine);
        if let Err(e) = install(&mut linker) {
            return Err(format!("plugin `{plugin}`, describe: {e}"));
        }
        let outcome = self.run(&mut store, &linker, "describe", &json!({}));
        let left = store.get_fuel().unwrap_or(0);
        let (trace, calls) = {
            let HostState { trace, calls, .. } = store.data();
            (trace.clone(), *calls)
        };
        outcome.map_err(|failed| {
            if failed.stopped && !trace.is_empty() {
                log.note(plugin, crate::Level::Error, trail(&trace, calls, left, budget, None));
            }
            let mut why = format!("plugin `{plugin}`, describe: {}", failed.why);
            if failed.why.contains("all fuel consumed") {
                why.push_str(&format!(" ({} profile: {} M fuel)", budget.profile, budget.fuel / 1_000_000));
            }
            if failed.stopped
                && let Some(last) = trace.last()
            {
                why.push_str(&format!("; it stopped at `{}`", last.text));
            }
            why
        })
    }

    /// A call with everything it carries: a plugin whose user allowed updating gets its channel, one that didn't
    /// gets none and its update functions answer not allowed. A module that never imports them is unchanged.
    pub fn invoke_call(&self, session: &mut Session, plugin: &str, function: &str, call: Call<'_>) -> Result<Value, String> {
        self.invoke_call_with_batch(session, plugin, function, call, MAX_BATCH)
    }

    /// As [`Runtime::invoke_call`], with a batch budget other than [`MAX_BATCH`] for the timeout test.
    fn invoke_call_with_batch(
        &self,
        session: &mut Session,
        plugin: &str,
        function: &str,
        call: Call<'_>,
        batch_limit: Duration,
    ) -> Result<Value, String> {
        let Call {
            files,
            update,
            params,
            log,
            limits: budget,
            settings,
            scripts,
            progress,
            net,
            data,
            instance,
            selection,
            host,
            error_hints,
        } = call;
        let failure_host = Arc::clone(&host);
        let failure_data = data.clone();
        let failure_log = Arc::clone(log);
        let failure_progress = progress.clone();
        let limits = StoreLimitsBuilder::new()
            .memory_size(MEMORY)
            .table_elements(TABLE_ELEMENTS)
            .tables(TABLES)
            .instances(INSTANCES)
            .memories(MEMORIES)
            .trap_on_grow_failure(true)
            .build();
        let state = HostState {
            session: None,
            selection,
            plugin: plugin.to_string(),
            files,
            update,
            calls: 0,
            started: Instant::now(),
            log: std::sync::Arc::clone(log),
            limits,
            budget,
            settings,
            scripts,
            progress,
            net,
            data,
            instance,
            http: 0,
            abi: self.abi,
            file_bytes: 0,
            progress_done: None,
            trace: Vec::new(),
            host,
            batch_limit,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s: &mut HostState| &mut s.limits);
        if let Err(e) = store.set_fuel(budget.fuel) {
            record_call_failure(self.abi, failure_data.as_ref(), &failure_host, &failure_log, plugin, function, "host", "host error");
            return Err(format!("plugin `{plugin}`: couldn't set the fuel: {e}"));
        }
        let mut linker: Linker<HostState> = Linker::new(&self.engine);
        if let Err(e) = install(&mut linker) {
            record_call_failure(self.abi, failure_data.as_ref(), &failure_host, &failure_log, plugin, function, "host", "host error");
            return Err(format!("plugin `{plugin}`: {e}"));
        }
        // The session is in the store only while the interpreter runs, and a guard takes it out again on every way
        // out — the end of the call, an early return, or a panic the interpreter raises: the caller's slot gets the
        // session back, with its path and the registry of the plugins' commands, whatever ended the call.
        let mut guard = SessionGuard { slot: session, store: &mut store };
        guard.take_in();
        let outcome = self.run(guard.store, &linker, function, params);
        // A batch that stayed past the hang guard is stopped even if the guest came back: a host command may block for
        // minutes without spending fuel, and the buffer here is when it returns.
        let outcome = match outcome {
            Ok(_) if guard.store.data().started.elapsed() > batch_limit => {
                Err(Failed::halted(format!("the batch took more than {} min and was stopped", batch_limit.as_secs() / 60)))
            }
            other => other,
        };
        let left = guard.store.get_fuel().unwrap_or(0);
        let (trace, calls, progress_done, call_log) = {
            let HostState { trace, calls, progress_done, log, .. } = guard.store.data();
            (trace.clone(), *calls, *progress_done, std::sync::Arc::clone(log))
        };
        guard.give_back();
        drop(guard);
        // Only a clean call keeps the store: a trap, out-of-fuel or timeout may have left the guest's memory
        // inconsistent, so it is dropped and the next call starts from a fresh store.
        if outcome.is_ok()
            && let Ok(mut slot) = self.store.lock()
        {
            *slot = Some(store);
        }
        let cancelled = failure_progress.as_ref().is_some_and(|progress| progress.cancelled());
        outcome.map_err(|failed| {
            // The log keeps what the sandbox's error can't: the steps the plugin took and what each cost, which
            // is where a call that runs out of fuel or traps actually went. A plugin's own error said its why.
            if failed.stopped && !trace.is_empty() {
                call_log.note(plugin, crate::Level::Error, trail(&trace, calls, left, budget, progress_done));
            }
            // The host's failure journal records what the guest couldn't report: a sandbox stop, never the plugin's own
            // `bimcraftError` and never the user's cancellation. The call's error is unchanged either way.
            if failed.stopped && !cancelled {
                let (kind, message) = failure_kind(&failed.why);
                let detail = if kind == "fuel" { fuel_report(&trace, calls, left, budget, progress_done) } else { message.to_string() };
                record_call_failure(self.abi, failure_data.as_ref(), &failure_host, &failure_log, plugin, function, kind, &detail);
            }
            let mut why = if failed.why.contains("all fuel consumed") {
                format!("plugin `{plugin}`, function `{function}`: {}", fuel_report(&trace, calls, left, budget, progress_done))
            } else {
                let mut why = format!("plugin `{plugin}`, function `{function}`: {}", failed.why);
                if failed.stopped
                    && let Some(last) = trace.last()
                {
                    why.push_str(&format!("; it stopped at `{}`", last.text));
                }
                why
            };
            if failed.stopped
                && let Some(hint) = error_hints.get(failure_kind(&failed.why).0)
            {
                why.push_str(&format!("; hint: {hint}"));
            }
            why
        })
    }

    fn run(&self, store: &mut Store<HostState>, linker: &Linker<HostState>, function: &str, params: &Value) -> Result<Value, Failed> {
        let instance =
            linker.instantiate_and_start(&mut *store, &self.module).map_err(|e| Failed::halted(format!("it didn't start: {e}")))?;
        // A module may declare more memory than the limit asks for: the limit is on the instance, not only on growth.
        let memory = instance
            .get_export(&mut *store, "memory")
            .and_then(Extern::into_memory)
            .ok_or_else(|| Failed::halted("it has no exported memory"))?;
        if memory.data(&*store).len() > MEMORY {
            return Err(Failed::halted(format!("it asks for more than {} MB of memory", MEMORY >> 20)));
        }
        // A table the limiter doesn't measure at declaration is measured here: one element a page.
        let mut elements = 0usize;
        for name in instance.exports(&*store).map(|e| e.name().to_string()).collect::<Vec<_>>() {
            let Some(table) = instance.get_export(&mut *store, &name).and_then(Extern::into_table) else { continue };
            elements += table.size(&*store) as usize;
        }
        if elements > TABLE_ELEMENTS {
            return Err(Failed::halted(format!("its tables hold {elements} elements, more than the call's {TABLE_ELEMENTS}")));
        }
        let input = serde_json::to_string(params).map_err(|e| Failed::halted(format!("the parameters aren't JSON: {e}")))?;
        if input.len() > MAX_REPLY {
            return Err(Failed::halted(format!("the parameters are over {} MB", MAX_REPLY >> 20)));
        }
        let (name_ptr, name_len) = write_guest(store, instance, function.as_bytes()).map_err(Failed::halted)?;
        let (params_ptr, params_len) = write_guest(store, instance, input.as_bytes()).map_err(Failed::halted)?;
        let run = instance
            .get_typed_func::<(i32, i32, i32, i32), i64>(&mut *store, "bimcraft_run")
            .map_err(|e| Failed::halted(format!("`bimcraft_run` has the wrong signature: {e}")))?;
        let packed =
            run.call(&mut *store, (name_ptr, name_len, params_ptr, params_len)).map_err(|e| Failed::halted(format!("it failed: {e}")))?;
        let (out_ptr, out_len) = unpack(packed).map_err(Failed::halted)?;
        let reply = read_guest(store, instance, out_ptr, out_len).map_err(Failed::halted)?;
        // The buffers are the guest's; give them back when it offers a free.
        free_guest(store, instance, name_ptr, name_len);
        free_guest(store, instance, params_ptr, params_len);
        free_guest(store, instance, out_ptr, out_len);
        let value: Value = serde_json::from_slice(&reply).map_err(|e| Failed::halted(format!("its reply isn't JSON: {e}")))?;
        // A handler's error, as the SDK writes it: the call failed, so the transaction takes everything back.
        if let Some(e) = value.get("bimcraftError").and_then(Value::as_str) {
            return Err(Failed::said(e));
        }
        Ok(value)
    }
}

/// The caller's slot and the store of one call: the session is moved between them, and put back however the call
/// ends — the guard's `Drop` runs on a panic too, which `Store::into_data` alone would not.
struct SessionGuard<'a> {
    slot: &'a mut Session,
    store: &'a mut Store<HostState>,
}

impl SessionGuard<'_> {
    /// Moves the caller's session into the store, for the host functions that run on it.
    fn take_in(&mut self) {
        self.store.data_mut().session = Some(std::mem::replace(self.slot, Session::new()));
    }

    /// Moves it back: whatever the call did, the caller's session is the one it had, with its path and its commands.
    fn give_back(&mut self) {
        if let Some(host) = self.store.data_mut().session.take() {
            *self.slot = host;
        }
    }
}

impl Drop for SessionGuard<'_> {
    fn drop(&mut self) {
        self.give_back();
    }
}

fn install(linker: &mut Linker<HostState>) -> Result<(), String> {
    linker.func_wrap("bimcraft", "execute", host_execute).map_err(|e| format!("bimcraft.execute: {e}"))?;
    linker.func_wrap("bimcraft", "log", host_log).map_err(|e| format!("bimcraft.log: {e}"))?;
    linker.func_wrap("bimcraft", "info", host_info).map_err(|e| format!("bimcraft.info: {e}"))?;
    linker.func_wrap("bimcraft", "update_check", host_update_check).map_err(|e| format!("bimcraft.update_check: {e}"))?;
    linker.func_wrap("bimcraft", "update_apply", host_update_apply).map_err(|e| format!("bimcraft.update_apply: {e}"))?;
    linker.func_wrap("bimcraft", "settings", host_settings).map_err(|e| format!("bimcraft.settings: {e}"))?;
    linker.func_wrap("bimcraft", "scripts_list", host_scripts_list).map_err(|e| format!("bimcraft.scripts_list: {e}"))?;
    linker.func_wrap("bimcraft", "scripts_read", host_scripts_read).map_err(|e| format!("bimcraft.scripts_read: {e}"))?;
    linker.func_wrap("bimcraft", "http", host_http).map_err(|e| format!("bimcraft.http: {e}"))?;
    linker.func_wrap("bimcraft", "storage_get", host_storage_get).map_err(|e| format!("bimcraft.storage_get: {e}"))?;
    linker.func_wrap("bimcraft", "storage_set", host_storage_set).map_err(|e| format!("bimcraft.storage_set: {e}"))?;
    linker.func_wrap("bimcraft", "storage_remove", host_storage_remove).map_err(|e| format!("bimcraft.storage_remove: {e}"))?;
    linker.func_wrap("bimcraft", "instance_id", host_instance_id).map_err(|e| format!("bimcraft.instance_id: {e}"))?;
    linker.func_wrap("bimcraft", "file_read", host_file_read).map_err(|e| format!("bimcraft.file_read: {e}"))?;
    linker.func_wrap("bimcraft", "file_write", host_file_write).map_err(|e| format!("bimcraft.file_write: {e}"))?;
    linker.func_wrap("bimcraft", "file_list", host_file_list).map_err(|e| format!("bimcraft.file_list: {e}"))?;
    linker.func_wrap("bimcraft", "file_exists", host_file_exists).map_err(|e| format!("bimcraft.file_exists: {e}"))?;
    Ok(())
}

/// `bimcraft.update_check`: the channel's newest version, from memory when this session already checked.
fn host_update_check(mut caller: Caller<'_, HostState>) -> Result<i64, Error> {
    update_reply(&mut caller, false)
}

/// `bimcraft.update_apply`: install the version the check found. It asks [`crate::update::Consent`] when the
/// channel is new, the key changed or the version asks for more; a refusal is the call's envelope, not a trap.
fn host_update_apply(mut caller: Caller<'_, HostState>) -> Result<i64, Error> {
    update_reply(&mut caller, true)
}

fn update_reply(caller: &mut Caller<'_, HostState>, apply: bool) -> Result<i64, Error> {
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), if apply { "update_apply".to_string() } else { "update_check".to_string() }, fuel);
    let update = caller.data().update.clone();
    let reply = match update {
        Some(call) => {
            let result = if apply {
                call.service
                    .apply(&call.target, false, crate::update::By::Manual)
                    .map(|installed| json!({"installed": installed.installed, "restart": installed.restart}))
            } else {
                call.service.check(&call.target, false, false).map(|check| {
                    json!({
                        "current": check.current,
                        "available": check.available,
                        "released": check.released,
                        "size": check.size,
                        "notes": check.notes,
                        "host": check.host,
                        "key": check.key,
                    })
                })
            };
            match result {
                Ok(value) => json!({"ok": true, "result": value}),
                Err(e) => json!({"ok": false, "error": e}),
            }
        }
        None => json!({"ok": false, "error": NOT_ALLOWED}),
    };
    // A feed's network wait is not the plugin's budget: no fuel is spent on it.
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(caller, &text)
}

fn host_execute(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let text = read_guest_caller(&mut caller, ptr, len, MAX_REPLY)?;
    if let Some(why) = stopped(&caller, "before a command") {
        caller.data().log.note(&caller.data().plugin, crate::Level::Error, why.clone());
        return Err(Error::new(why));
    }
    let reply = match request(&mut caller, &text) {
        Ok(value) => json!({"ok": true, "result": value}),
        Err(e) => json!({"ok": false, "error": e}),
    };
    // A command that ran past the guard: the call ends here, and its transaction rolls the command back.
    if let Some(why) = stopped(&caller, "after a command") {
        caller.data().log.note(&caller.data().plugin, crate::Level::Error, why.clone());
        return Err(Error::new(why));
    }
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

/// Why a host call must not go on: the user's Cancel, or a batch past its hang guard. `at` says where it was stopped.
fn stopped(caller: &Caller<'_, HostState>, at: &str) -> Option<String> {
    let state = caller.data();
    if let Some(progress) = &state.progress
        && progress.cancelled()
    {
        return Some(progress.why());
    }
    (state.started.elapsed() > state.batch_limit)
        .then(|| format!("the batch took more than {} min and was stopped {at}", state.batch_limit.as_secs() / 60))
}

/// `@progress <done>/<total>[ <stage>]`: a valid line of a script's log, with a stage of at most 80 characters and no
/// control characters. An invalid one is an ordinary log line.
fn progress_line(text: &str) -> Option<(u64, u64, &str)> {
    let rest = text.strip_prefix("@progress ")?;
    let (counts, stage) = rest.split_once(' ').unwrap_or((rest, ""));
    let (done, total) = counts.split_once('/')?;
    let (done, total) = (done.parse::<u64>().ok()?, total.parse::<u64>().ok()?);
    if total == 0 || done > total || stage.chars().count() > 80 || stage.chars().any(char::is_control) {
        return None;
    }
    Some((done, total, stage))
}

/// A script's `@batch <n>`: the batch number shown under the progress bar, positive and alone on the line. None for
/// anything else, which is an ordinary log line.
fn batch_line(text: &str) -> Option<u64> {
    let rest = text.trim().strip_prefix("@batch ")?.trim();
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = rest.parse::<u64>().ok()?;
    (n > 0).then_some(n)
}

/// The request a plugin makes of `bimcraft.execute`: `{"command": "...", "params": {...}}`.
fn request(caller: &mut Caller<'_, HostState>, text: &str) -> Result<Value, String> {
    let request: Value = serde_json::from_str(text).map_err(|e| format!("`execute` takes JSON: {e}"))?;
    let command = request.get("command").and_then(Value::as_str).ok_or("`execute` needs `command`, a string")?.to_string();
    let params = match request.get("params") {
        None | Some(Value::Null) => json!({}),
        Some(p @ Value::Object(_)) => p.clone(),
        Some(_) => return Err("`params` is an object".to_string()),
    };
    let fuel = caller.get_fuel().unwrap_or(0);
    let state = caller.data_mut();
    remember(state, format!("{command} {params}"), fuel);
    if state.calls >= state.budget.commands {
        state.log.note(
            &state.plugin,
            crate::Level::Error,
            format!("`{command}` refused: the call's {} commands are used ({} profile)", state.budget.commands, state.budget.profile),
        );
        return Err(format!("the call may run {} commands, and it has ({} profile)", state.budget.commands, state.budget.profile));
    }
    let Some(cmd) = engine::find(&command) else {
        let why = match state.session.as_ref().and_then(|s| s.external_command(&command)) {
            Some(_) => format!("a plugin may call BIMCraft's commands, not another plugin's (`{command}`)"),
            None => format!("unknown command `{command}`"),
        };
        state.log.note(&state.plugin, crate::Level::Error, why.clone());
        return Err(why);
    };
    let touched = needs_files(cmd, &params);
    if touched.is_some() && !state.files {
        let what = match touched {
            Some(bimcraft_core::engine::Files::Read) => "read files",
            Some(bimcraft_core::engine::Files::Write) => "write files",
            _ => "use files",
        };
        let why = format!("`{}` needs to {what}, and the plugin isn't given the files permission", cmd.id);
        state.log.note(&state.plugin, crate::Level::Warning, why.clone());
        return Err(why);
    }
    state.calls += 1;
    let Some(session) = state.session.as_mut() else {
        return Err("the call has no session to run the command on".to_string());
    };
    // A plugin's only network is its update channel: a command it runs finds no fetcher.
    let geo = session.geo.take();
    let result = session.execute(cmd.id, &params);
    session.geo = geo;
    result
}

fn host_log(mut caller: Caller<'_, HostState>, level: i32, ptr: i32, len: i32) -> Result<(), Error> {
    let text = read_guest_caller(&mut caller, ptr, len, MAX_LOG)?;
    if let Some(why) = stopped(&caller, "at a log line") {
        return Err(Error::new(why));
    }
    if let Some((done, total, stage)) = progress_line(&text) {
        if let Some(progress) = &caller.data().progress {
            progress.reported(done, total, stage);
        }
        caller.data_mut().progress_done = Some((done, total));
        return Ok(());
    }
    if let Some(batch) = batch_line(&text) {
        if let Some(progress) = &caller.data().progress {
            progress.reported_batch(batch);
        }
        return Ok(());
    }
    let text = text.chars().take(MAX_LOG).collect::<String>();
    let fuel = caller.get_fuel().unwrap_or(0);
    let state = caller.data_mut();
    let level = match level {
        0 => crate::Level::Info,
        1 => crate::Level::Warning,
        _ => crate::Level::Error,
    };
    remember(state, format!("log {text}"), fuel);
    state.log.note(&state.plugin, level, text);
    Ok(())
}

fn host_info(mut caller: Caller<'_, HostState>) -> Result<i64, Error> {
    if let Some(why) = stopped(&caller, "at info") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "info".to_string(), fuel);
    let info = {
        let state = caller.data();
        let facts = state.host.facts();
        let (selection, selection_guids) = match &state.session {
            Some(session) => {
                let mut seen = std::collections::BTreeSet::new();
                let mut ids = Vec::new();
                let mut guids = Vec::new();
                for &id in &state.selection {
                    if !seen.insert(id) || session.model.elements.get(id).is_none() {
                        continue;
                    }
                    if let Some(guid) = session.model.elements.guid(id) {
                        ids.push(id);
                        guids.push(guid.to_string());
                    }
                }
                (ids, guids)
            }
            None => (Vec::new(), Vec::new()),
        };
        json!({
            "app": "bimcraft",
            "version": env!("CARGO_PKG_VERSION"),
            "abi": state.abi,
            "units": "mm",
            "project": state.session.as_ref().map(|s| s.model.name.clone()).unwrap_or_default(),
            // What the front end had selected when this call started: a snapshot, filtered to existing elements.
            "selection": selection,
            "selection_guids": selection_guids,
            // What this host can do with a report: a plugin may answer `{"text": …, "format": "markdown"}`.
            "markdown_reports": true,
            // What this host can draw of a function's `dialog` answer: a modal list whose rows call this plugin's functions,
            // a checked link button and the tone accent.
            "plugin_dialogs": true,
            "dialog_links": true,
            "dialog_tones": true,
            // What this host can show of a script's `@batch <n>`: the batch label under the progress bar.
            "progress_batches": true,
            // Optional `elements` parameters this host accepts, and the native query commands it runs.
            "elements_options": {
                "count_only": true,
                "only": true,
                "categories": true,
            },
            "box_hits": true,
            "room_dimension_plan": true,
            "door_dimension_plan": true,
            "building_dimension_plan": true,
            "luxcore_render": true,
            "material_preview": true,
            // Axes group in `building_dimension_plan` and replanning axis chains when grids change.
            "building_dimension_axes": true,
            // The installation's stable id and the trusted clock, extensions of ABI 5 with no new import.
            "host_id": facts.id,
            "host_binding": facts.binding,
            "trusted_clock": facts.clock.is_trusted(),
            "plugin_failures": true,
            // ABI 6 file reads and writes in the plugin's own data folder, when the user granted `files`.
            "file_io": state.abi >= 6 && state.files,
            // The exact absolute path of that data folder, so a script can print the real location of the files it wrote.
            "data_dir": (state.abi >= 6 && state.files)
                .then(|| state.data.as_ref().and_then(|d| std::path::absolute(d.dir()).ok().map(|p| p.to_string_lossy().into_owned())))
                .flatten(),
            // The fuel this call has used and has left, in raw instructions, so a script can report its own spend.
            "fuel_used": state.budget.fuel.saturating_sub(caller.get_fuel().unwrap_or(0)),
            "fuel_left": caller.get_fuel().unwrap_or(0),
            // The budget this call runs under, so a guest's own VM can agree with it: a plugin can't ask for one.
            "limits": {
                "profile": state.budget.profile,
                "fuel": state.budget.fuel,
                "commands": state.budget.commands,
                "batch_seconds": MAX_BATCH.as_secs(),
            },
            // The trusted clock: local time of the effective time, seconds since 1970 and the process's monotonic ms.
            // An extension of ABI 4: a guest has none, and a report takes its times here.
            "now": facts.clock.now_json(),
        })
    };
    let text = serde_json::to_string(&info).map_err(|e| Error::new(format!("the host info isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

/// `bimcraft.settings`: the values the user saved in the plugin's Settings window, or `{}`.
fn host_settings(mut caller: Caller<'_, HostState>) -> Result<i64, Error> {
    if let Some(why) = stopped(&caller, "at settings") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "settings".to_string(), fuel);
    let settings = caller.data().settings.clone();
    let text = serde_json::to_string(&settings).map_err(|e| Error::new(format!("the settings aren't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

/// `bimcraft.scripts_list`: the files of the folder the user chose, one level, the allowed extensions and the catalog.
fn host_scripts_list(mut caller: Caller<'_, HostState>) -> Result<i64, Error> {
    if let Some(why) = stopped(&caller, "at scripts_list") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "scripts_list".to_string(), fuel);
    let reply = match scripts_list(&caller) {
        Ok(value) => json!({"ok": true, "result": value}),
        Err(why) => {
            let state = caller.data();
            state.log.note(&state.plugin, crate::Level::Warning, format!("scripts_list: {why}"));
            json!({"ok": false, "error": why})
        }
    };
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

/// The files of the selected folder: a regular file whose extension is allowed, or the catalog; never a symlink, never a
/// subfolder, never more than the manifest's count. The names alone reach the guest.
fn scripts_list(caller: &Caller<'_, HostState>) -> Result<Value, String> {
    let access = caller.data().scripts.as_ref().ok_or_else(|| {
        "PermissionError: the plugin isn't allowed to read a scripts folder (grant `files` and choose one in Settings)".to_string()
    })?;
    let list = std::fs::read_dir(&access.folder).map_err(|e| format!("PermissionError: {}: {e}", access.folder.display()))?;
    let mut files = Vec::new();
    for entry in list {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if !kind.is_file() || kind.is_symlink() {
            continue;
        }
        if !allowed_name(&name, access) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if meta.len() > access.max_bytes {
            continue;
        }
        files.push(json!({"name": name, "size": meta.len()}));
        if files.len() >= access.max_files {
            break;
        }
    }
    files.sort_by(|a, b| a["name"].as_str().unwrap_or_default().cmp(b["name"].as_str().unwrap_or_default()));
    Ok(json!({"files": files}))
}

/// `bimcraft.scripts_read`: the text of one allowed file of the selected folder.
fn host_scripts_read(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let name = read_guest_caller(&mut caller, ptr, len, MAX_SCRIPT_NAME)?;
    if let Some(why) = stopped(&caller, "at scripts_read") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), format!("scripts_read {name}"), fuel);
    let reply = match scripts_read(&caller, &name) {
        Ok(text) => json!({"ok": true, "result": text}),
        Err(why) => {
            let state = caller.data();
            state.log.note(&state.plugin, crate::Level::Warning, format!("scripts_read: {why}"));
            json!({"ok": false, "error": why})
        }
    };
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

fn scripts_read(caller: &Caller<'_, HostState>, name: &str) -> Result<String, String> {
    let access = caller.data().scripts.as_ref().ok_or_else(|| {
        "PermissionError: the plugin isn't allowed to read a scripts folder (grant `files` and choose one in Settings)".to_string()
    })?;
    let path = script_path(&access.folder, name, access)?;
    let meta = std::fs::symlink_metadata(&path).map_err(|e| format!("PermissionError: {name}: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(format!("PermissionError: `{name}` isn't a regular file"));
    }
    if meta.len() > access.max_bytes {
        return Err(format!("PermissionError: `{name}` is over {} bytes", access.max_bytes));
    }
    std::fs::read_to_string(&path).map_err(|e| format!("PermissionError: {name}: {e}"))
}

/// The most a script's name may be, characters.
const MAX_SCRIPT_NAME: usize = 255;

/// Whether a name in the folder is one the plugin may read: the catalog's, or an allowed extension.
fn allowed_name(name: &str, access: &ScriptsAccess) -> bool {
    if name == access.catalog {
        return true;
    }
    std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| access.extensions.iter().any(|allowed| allowed.eq_ignore_ascii_case(e)))
}

/// The path of a file the guest named: one plain file name of the selected folder. `..`, an absolute path, a separator
/// and a name that isn't the catalog or an allowed extension are refused before the disk is read.
fn script_path(folder: &std::path::Path, name: &str, access: &ScriptsAccess) -> Result<std::path::PathBuf, String> {
    if name.is_empty() || name.chars().count() > MAX_SCRIPT_NAME {
        return Err("PermissionError: a script's name is 1 to 255 characters".to_string());
    }
    let path = std::path::Path::new(name);
    if path.is_absolute() || path.components().count() != 1 || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err(format!("PermissionError: `{name}` isn't a file name of the scripts folder"));
    }
    if !allowed_name(name, access) {
        return Err(format!(
            "PermissionError: `{name}` isn't the catalog or a file of the extension {}",
            access.extensions.iter().map(|e| format!("`.{e}`")).collect::<Vec<_>>().join(", ")
        ));
    }
    Ok(folder.join(name))
}

/// An error reply: the code and a short English line, as an ABI 5 host function answers a refusal it checked for.
fn error_reply(code: &str, message: &str) -> Value {
    json!({"error": {"code": code, "message": message}})
}

/// The plugin's own data folder for ABI 6 file calls: allowed only with ABI 6 and the user's `files` permission.
fn file_root(caller: &Caller<'_, HostState>) -> Result<std::path::PathBuf, Value> {
    let state = caller.data();
    if state.abi < 6 || !state.files {
        return Err(error_reply("permission_denied", "file access needs ABI 6 and the `files` permission"));
    }
    let Some(data) = &state.data else {
        return Err(error_reply("permission_denied", "the plugin's data folder isn't available"));
    };
    if std::fs::create_dir_all(data.dir()).is_err() {
        return Err(error_reply("permission_denied", "the plugin's data folder isn't available"));
    }
    Ok(data.dir().to_path_buf())
}

/// A path inside `root`, checked for absolute paths, `..` and symlinks on the way. `need_parent` requires the
/// parent folder to exist: the host never creates folders for a plugin.
fn safe_file_path(root: &std::path::Path, relative: &str, need_parent: bool) -> Result<std::path::PathBuf, Value> {
    use std::path::Component;

    if relative.is_empty() || relative.contains('\0') {
        return Err(error_reply("bad_param", "`path` is a non-empty relative path"));
    }
    let path = std::path::Path::new(relative);
    if path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_))) {
        return Err(error_reply("permission_denied", "a file path must stay inside the plugin's data folder"));
    }
    let Ok(canonical_root) = root.canonicalize() else {
        return Err(error_reply("permission_denied", "the plugin's data folder isn't available"));
    };
    // A symlink in any component could lead outside the root, even when the text has no `..`.
    let mut cursor = canonical_root.clone();
    for component in path.components() {
        cursor.push(component.as_os_str());
        if let Ok(meta) = std::fs::symlink_metadata(&cursor)
            && meta.file_type().is_symlink()
        {
            return Err(error_reply("permission_denied", "a path through a symlink is refused"));
        }
    }
    let target = canonical_root.join(path);
    if need_parent {
        let parent = target.parent().unwrap_or(&canonical_root);
        let Ok(canonical_parent) = parent.canonicalize() else {
            return Err(error_reply("parent_missing", "the file's parent folder doesn't exist"));
        };
        if !canonical_parent.starts_with(&canonical_root) {
            return Err(error_reply("permission_denied", "a file path must stay inside the plugin's data folder"));
        }
    }
    Ok(target)
}

/// The JSON request's `path`, checked as a string.
fn file_path_of(value: &Value) -> Result<&str, Value> {
    value.get("path").and_then(Value::as_str).ok_or_else(|| error_reply("bad_param", "`path` is a string"))
}

fn file_reply(caller: &mut Caller<'_, HostState>, reply: Value) -> Result<i64, Error> {
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(caller, &text)
}

/// `bimcraft.file_read`: `{"path": "..."}` -> `{"ok": true, "text": "..."}` or an `error` reply.
fn host_file_read(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let text = read_guest_caller(&mut caller, ptr, len, MAX_FILE_REQUEST)?;
    if let Some(why) = stopped(&caller, "at file_read") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "file_read".to_string(), fuel);
    let reply = file_read(&mut caller, &text);
    file_reply(&mut caller, reply)
}

fn file_read(caller: &mut Caller<'_, HostState>, text: &str) -> Value {
    let root = match file_root(caller) {
        Ok(root) => root,
        Err(refusal) => return refusal,
    };
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(e) => return error_reply("bad_param", &format!("`file_read` takes a JSON request: {e}")),
    };
    let path = match file_path_of(&value) {
        Ok(path) => path,
        Err(refusal) => return refusal,
    };
    let target = match safe_file_path(&root, path, true) {
        Ok(target) => target,
        Err(refusal) => return refusal,
    };
    let bytes = match std::fs::read(&target) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return error_reply("not_found", "the file doesn't exist"),
        Err(_) => return error_reply("permission_denied", "the file couldn't be read"),
    };
    if bytes.len() > MAX_FILE_BYTES {
        return error_reply("file_too_large", &format!("a file is up to {} MiB", MAX_FILE_BYTES >> 20));
    }
    let state = caller.data_mut();
    if state.file_bytes + bytes.len() > MAX_FILE_CALL_BYTES {
        return error_reply("file_too_large", &format!("a call moves up to {} MiB of files", MAX_FILE_CALL_BYTES >> 20));
    }
    state.file_bytes += bytes.len();
    match String::from_utf8(bytes) {
        Ok(text) => json!({"ok": true, "text": text}),
        Err(_) => error_reply("bad_text", "the file isn't UTF-8"),
    }
}

/// `bimcraft.file_write`: `{"path": "...", "text": "..."}` -> `{"ok": true}` or an `error` reply.
fn host_file_write(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let text = read_guest_caller(&mut caller, ptr, len, MAX_FILE_REQUEST)?;
    if let Some(why) = stopped(&caller, "at file_write") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "file_write".to_string(), fuel);
    let reply = file_write(&mut caller, &text);
    file_reply(&mut caller, reply)
}

fn file_write(caller: &mut Caller<'_, HostState>, text: &str) -> Value {
    let root = match file_root(caller) {
        Ok(root) => root,
        Err(refusal) => return refusal,
    };
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(e) => return error_reply("bad_param", &format!("`file_write` takes a JSON request: {e}")),
    };
    let path = match file_path_of(&value) {
        Ok(path) => path,
        Err(refusal) => return refusal,
    };
    let body = match value.get("text").and_then(Value::as_str) {
        Some(body) => body,
        None => return error_reply("bad_param", "`text` is a string"),
    };
    if body.len() > MAX_FILE_BYTES {
        return error_reply("file_too_large", &format!("a file is up to {} MiB", MAX_FILE_BYTES >> 20));
    }
    if caller.data().file_bytes + body.len() > MAX_FILE_CALL_BYTES {
        return error_reply("file_too_large", &format!("a call moves up to {} MiB of files", MAX_FILE_CALL_BYTES >> 20));
    }
    if caller.data().session.as_ref().is_some_and(|s| s.in_dry_run()) {
        return error_reply("permission_denied", "a dry run doesn't write files");
    }
    let target = match safe_file_path(&root, path, true) {
        Ok(target) => target,
        Err(refusal) => return refusal,
    };
    if let Err(e) = std::fs::write(&target, body.as_bytes()) {
        return if e.kind() == std::io::ErrorKind::NotFound {
            error_reply("parent_missing", "the file's parent folder doesn't exist")
        } else {
            error_reply("permission_denied", "the file couldn't be written")
        };
    }
    caller.data_mut().file_bytes += body.len();
    json!({"ok": true})
}

/// `bimcraft.file_exists`: `{"path": "..."}` -> `{"ok": true, "exists": true|false}` or an `error` reply.
fn host_file_exists(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let text = read_guest_caller(&mut caller, ptr, len, MAX_FILE_REQUEST)?;
    if let Some(why) = stopped(&caller, "at file_exists") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "file_exists".to_string(), fuel);
    let root = match file_root(&caller) {
        Ok(root) => root,
        Err(refusal) => return file_reply(&mut caller, refusal),
    };
    let reply = match serde_json::from_str::<Value>(&text) {
        Err(e) => error_reply("bad_param", &format!("`file_exists` takes a JSON request: {e}")),
        Ok(value) => match file_path_of(&value).and_then(|path| safe_file_path(&root, path, false)) {
            Err(refusal) => refusal,
            Ok(target) => json!({"ok": true, "exists": target.exists()}),
        },
    };
    file_reply(&mut caller, reply)
}

/// `bimcraft.file_list`: `{"path": "..."}` (empty for the root) -> `{"ok": true, "entries": [...]}` or an `error` reply.
fn host_file_list(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let text = read_guest_caller(&mut caller, ptr, len, MAX_FILE_REQUEST)?;
    if let Some(why) = stopped(&caller, "at file_list") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "file_list".to_string(), fuel);
    let root = match file_root(&caller) {
        Ok(root) => root,
        Err(refusal) => return file_reply(&mut caller, refusal),
    };
    let reply = match serde_json::from_str::<Value>(&text) {
        Err(e) => error_reply("bad_param", &format!("`file_list` takes a JSON request: {e}")),
        Ok(value) => {
            let path = value.get("path").and_then(Value::as_str).unwrap_or("");
            match safe_file_path(&root, path, false) {
                Err(refusal) => refusal,
                Ok(target) => match std::fs::read_dir(&target) {
                    Err(_) => error_reply("parent_missing", "the folder doesn't exist"),
                    Ok(entries) => {
                        let mut listed: Vec<Value> = Vec::new();
                        for entry in entries.flatten() {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            let meta = match entry.metadata() {
                                Ok(meta) => meta,
                                Err(_) => continue,
                            };
                            if meta.file_type().is_symlink() {
                                continue;
                            }
                            listed.push(json!({"name": name, "dir": meta.is_dir(), "size": meta.len()}));
                            if listed.len() > 256 {
                                return file_reply(&mut caller, error_reply("file_too_large", "a folder lists up to 256 entries"));
                            }
                        }
                        listed.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
                        json!({"ok": true, "entries": listed})
                    }
                },
            }
        }
    };
    file_reply(&mut caller, reply)
}

/// `bimcraft.http`: one HTTPS request to a host the manifest declares, when the user allowed the network. A refusal is
/// the answer's `error`, not a trap; a request that isn't JSON is the call's error, as every bad reply is.
fn host_http(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let text = read_guest_caller(&mut caller, ptr, len, MAX_HTTP_REQUEST)?;
    if let Some(why) = stopped(&caller, "at http") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "http".to_string(), fuel);
    let reply = http(&mut caller, &text).map_err(Error::new)?;
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

fn http(caller: &mut Caller<'_, HostState>, text: &str) -> Result<Value, String> {
    let Some(grant) = caller.data().net.clone() else {
        return Ok(error_reply("net_denied", "the plugin isn't allowed to reach the network"));
    };
    let value: Value = serde_json::from_str(text).map_err(|e| format!("`http` takes a JSON request: {e}"))?;
    let Some(object) = value.as_object() else {
        return Err("`http` takes a JSON object".to_string());
    };
    let method = object.get("method").and_then(Value::as_str).unwrap_or("GET").to_ascii_uppercase();
    if !NET_METHODS.contains(&method.as_str()) {
        return Ok(error_reply("net_method", "a request is GET or POST"));
    }
    if !grant.allows(&method) {
        return Ok(error_reply("net_method", &format!("the plugin didn't declare `{method}`")));
    }
    let url = object.get("url").and_then(Value::as_str).ok_or("a request needs `url`")?;
    let (host, path) = match check_http_url(url, &grant.hosts) {
        Ok(found) => found,
        Err((code, message)) => return Ok(error_reply(code, &message)),
    };
    let body = object.get("body").and_then(Value::as_str).unwrap_or("");
    if method == "GET" && !body.is_empty() {
        return Ok(error_reply("net_body", "a GET carries no body"));
    }
    if body.len() > MAX_HTTP_BODY {
        return Ok(error_reply("net_body", &format!("a request's body is up to {MAX_HTTP_BODY} bytes")));
    }
    let mut headers = Vec::new();
    if let Some(map) = object.get("headers").and_then(Value::as_object) {
        for (name, value) in map {
            let lower = name.to_ascii_lowercase();
            if !HTTP_HEADERS.contains(&lower.as_str()) {
                return Ok(error_reply("net_header", &format!("the header `{name}` isn't one a plugin may set")));
            }
            let Some(value) = value.as_str() else {
                return Err(format!("the header `{name}` isn't a string"));
            };
            if value.contains(['\r', '\n']) {
                return Ok(error_reply("net_header", &format!("the header `{name}` has a line break")));
            }
            headers.push((lower, value.to_string()));
        }
    }
    if caller.data().http >= MAX_HTTP_CALLS {
        return Ok(error_reply("net_budget", &format!("a plugin call makes up to {MAX_HTTP_CALLS} requests")));
    }
    if !grant.hour.take() {
        return Ok(error_reply("net_budget", &format!("a plugin makes up to {MAX_HTTP_PER_HOUR} requests an hour")));
    }
    caller.data_mut().http += 1;
    let started = Instant::now();
    let mut out = Vec::new();
    let request = HttpRequest { method: method.clone(), url: url.to_string(), headers, body: body.as_bytes().to_vec() };
    let result = grant.net.request(&request, MAX_HTTP_REPLY as u64, &mut out);
    let millis = started.elapsed().as_millis();
    let state = caller.data();
    match result {
        Ok(response) => {
            state.log.note(
                &state.plugin,
                crate::Level::Info,
                format!("http {method} {host}{path} → {}, {} B, {millis} ms", response.status, out.len()),
            );
            let headers: serde_json::Map<String, Value> =
                response.headers.into_iter().map(|(name, value)| (name, Value::String(value))).collect();
            Ok(json!({
                "status": response.status,
                "headers": Value::Object(headers),
                "body": String::from_utf8_lossy(&out),
            }))
        }
        Err(error) => {
            let code = net_code(&error);
            state.log.note(&state.plugin, crate::Level::Warning, format!("http {method} {host}{path} → {code}"));
            Ok(error_reply(code, &error))
        }
    }
}

/// The host and the path (without its query) of a URL the grant allows: HTTPS, no login, no fragment, the default port
/// at most, and a host exactly one of the manifest's. Anything else is `net_host`.
fn check_http_url(url: &str, hosts: &[String]) -> Result<(String, String), (&'static str, String)> {
    let refuse = |why: &str| ("net_host", why.to_string());
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(refuse("a request is HTTPS, and only that"));
    };
    if rest.contains([' ', '\t', '\r', '\n']) {
        return Err(refuse("a URL has no whitespace"));
    }
    if rest.contains('#') {
        return Err(refuse("a URL carries no fragment"));
    }
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(refuse("a URL names a host"));
    }
    if authority.contains('@') {
        return Err(refuse("a URL carries no login"));
    }
    let authority = match authority.rsplit_once(':') {
        Some((host, "443")) => host,
        Some(_) => return Err(refuse("a URL uses the default port")),
        None => authority,
    };
    let host = authority.to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Err(refuse("a URL names a host, not an address"));
    }
    if !hosts.iter().any(|declared| declared.eq_ignore_ascii_case(&host)) {
        return Err(refuse("the host isn't one the plugin declared"));
    }
    let path = path.split('?').next().unwrap_or("/");
    Ok((host, if path.is_empty() { "/".to_string() } else { path.to_string() }))
}

/// What a network's failure is, in the codes ABI 5 promises: a timeout, a certificate, a body past the cap, or a network
/// this mode doesn't have.
fn net_code(error: &str) -> &'static str {
    let lower = error.to_ascii_lowercase();
    if lower.contains("can't send requests") {
        "net_unavailable"
    } else if lower.contains("timed out") || lower.contains("timeout") {
        "net_timeout"
    } else if lower.contains("certificate") || lower.contains("tls") || lower.contains("handshake") {
        "net_tls"
    } else if lower.contains("over ") && lower.contains("bytes") {
        "net_size"
    } else {
        "net_unavailable"
    }
}

/// The most a key read from the guest may be, bytes: a longer one is refused by the key's own check.
const MAX_STORAGE_KEY: usize = 256;
/// The most a value read from the guest may be, bytes: a longer one is `storage_value`, and a far longer one the call's error.
const MAX_STORAGE_VALUE_READ: usize = storage::MAX_VALUE * 2;

/// The plugin's data folder, or the refusal every storage call answers without one.
fn data_of(caller: &Caller<'_, HostState>) -> Result<Arc<DataStore>, Value> {
    caller.data().data.clone().ok_or_else(|| error_reply("storage_unavailable", "the plugin's data folder isn't available"))
}

/// `bimcraft.storage_get`: the value under a key, `null` when there is none.
fn host_storage_get(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let key = read_guest_caller(&mut caller, ptr, len, MAX_STORAGE_KEY)?;
    if let Some(why) = stopped(&caller, "at storage_get") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), format!("storage_get {key}"), fuel);
    let reply = match data_of(&caller) {
        Err(refusal) => refusal,
        Ok(store) => match store.get(&key) {
            Ok(Some(value)) => json!({"value": value}),
            Ok(None) => json!({"value": null}),
            Err(failure) => {
                let state = caller.data();
                state.log.note(&state.plugin, crate::Level::Warning, format!("storage_get: {}", failure.code));
                error_reply(failure.code, &failure.message)
            }
        },
    };
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

/// `bimcraft.storage_set`: puts a value under a key, within the storage's quota.
fn host_storage_set(mut caller: Caller<'_, HostState>, key_ptr: i32, key_len: i32, value_ptr: i32, value_len: i32) -> Result<i64, Error> {
    let key = read_guest_caller(&mut caller, key_ptr, key_len, MAX_STORAGE_KEY)?;
    let value = read_guest_caller(&mut caller, value_ptr, value_len, MAX_STORAGE_VALUE_READ)?;
    if let Some(why) = stopped(&caller, "at storage_set") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), format!("storage_set {key}"), fuel);
    let reply = match data_of(&caller) {
        Err(refusal) => refusal,
        Ok(store) => match store.set(&key, &value) {
            Ok(()) => json!({"ok": true}),
            Err(failure) => {
                let state = caller.data();
                state.log.note(&state.plugin, crate::Level::Warning, format!("storage_set: {}", failure.code));
                error_reply(failure.code, &failure.message)
            }
        },
    };
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

/// `bimcraft.storage_remove`: takes a key out; a key that wasn't there is not an error.
fn host_storage_remove(mut caller: Caller<'_, HostState>, ptr: i32, len: i32) -> Result<i64, Error> {
    let key = read_guest_caller(&mut caller, ptr, len, MAX_STORAGE_KEY)?;
    if let Some(why) = stopped(&caller, "at storage_remove") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), format!("storage_remove {key}"), fuel);
    let reply = match data_of(&caller) {
        Err(refusal) => refusal,
        Ok(store) => match store.remove(&key) {
            Ok(()) => json!({"ok": true}),
            Err(failure) => {
                let state = caller.data();
                state.log.note(&state.plugin, crate::Level::Warning, format!("storage_remove: {}", failure.code));
                error_reply(failure.code, &failure.message)
            }
        },
    };
    let text = serde_json::to_string(&reply).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

/// `bimcraft.instance_id`: the installation's id, the same on every call and after a restart, made on the first ask.
fn host_instance_id(mut caller: Caller<'_, HostState>) -> Result<i64, Error> {
    if let Some(why) = stopped(&caller, "at instance_id") {
        return Err(Error::new(why));
    }
    let fuel = caller.get_fuel().unwrap_or(0);
    remember(caller.data_mut(), "instance_id".to_string(), fuel);
    let data = caller.data().data.clone();
    let instance = Arc::clone(&caller.data().instance);
    let id = match data {
        Some(store) => store.instance_id(&instance),
        None => {
            let state = caller.data();
            state.log.note(
                &state.plugin,
                crate::Level::Warning,
                "the installation's id can't be kept: this session's id is not kept after a restart",
            );
            storage::fallback_instance(&instance)
        }
    };
    let text = serde_json::to_string(&json!({"id": id})).map_err(|e| Error::new(format!("the reply isn't JSON: {e}")))?;
    allocate_reply(&mut caller, &text)
}

fn allocate_reply(caller: &mut Caller<'_, HostState>, text: &str) -> Result<i64, Error> {
    let bytes = text.as_bytes();
    if bytes.len() > MAX_REPLY {
        return Err(Error::new(format!("a reply is up to {} MB", MAX_REPLY >> 20)));
    }
    let (ptr, len) = allocate(caller, bytes.len())?;
    if len > 0 {
        let memory = memory_of(caller)?;
        memory.write(&mut *caller, usize::try_from(ptr).map_err(|_| Error::new("a bad pointer"))?, bytes)?;
    }
    Ok(pack(ptr, len))
}

fn memory_of(caller: &mut Caller<'_, HostState>) -> Result<wasmi::Memory, Error> {
    caller.get_export("memory").and_then(Extern::into_memory).ok_or_else(|| Error::new("the plugin has no exported memory"))
}

fn allocate(caller: &mut Caller<'_, HostState>, len: usize) -> Result<(i32, i32), Error> {
    let len = i32::try_from(len).map_err(|_| Error::new("a buffer is too long"))?;
    if len == 0 {
        return Ok((0, 0));
    }
    let alloc = caller
        .get_export("bimcraft_alloc")
        .and_then(Extern::into_func)
        .ok_or_else(|| Error::new("the plugin doesn't export `bimcraft_alloc`"))?;
    let alloc = alloc.typed::<i32, i32>(&*caller)?;
    let ptr = alloc.call(&mut *caller, len)?;
    if ptr <= 0 {
        return Err(Error::new("the plugin couldn't allocate a buffer"));
    }
    Ok((ptr, len))
}

fn write_guest(store: &mut Store<HostState>, instance: wasmi::Instance, bytes: &[u8]) -> Result<(i32, i32), String> {
    if bytes.is_empty() {
        return Ok((0, 0));
    }
    let len = i32::try_from(bytes.len()).map_err(|_| "the input is too long".to_string())?;
    let alloc = instance
        .get_export(&*store, "bimcraft_alloc")
        .and_then(Extern::into_func)
        .ok_or_else(|| "the plugin doesn't export `bimcraft_alloc`".to_string())?
        .typed::<i32, i32>(&*store)
        .map_err(|e| format!("`bimcraft_alloc` has the wrong signature: {e}"))?;
    let ptr = alloc.call(&mut *store, len).map_err(|e| format!("it couldn't allocate: {e}"))?;
    if ptr <= 0 {
        return Err("the plugin couldn't allocate a buffer".to_string());
    }
    let memory = instance
        .get_export(&*store, "memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| "the plugin has no exported memory".to_string())?;
    memory
        .write(&mut *store, usize::try_from(ptr).map_err(|_| "a bad pointer".to_string())?, bytes)
        .map_err(|e| format!("it couldn't be written: {e}"))?;
    Ok((ptr, len))
}

fn read_guest(store: &mut Store<HostState>, instance: wasmi::Instance, ptr: i32, len: i32) -> Result<Vec<u8>, String> {
    let len = usize::try_from(len).map_err(|_| "a bad length".to_string())?;
    if len == 0 {
        return Ok(Vec::new());
    }
    if len > MAX_REPLY {
        return Err(format!("its reply is over {} MB", MAX_REPLY >> 20));
    }
    let memory = instance
        .get_export(&*store, "memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| "the plugin has no exported memory".to_string())?;
    let mut buffer = vec![0; len];
    memory
        .read(&*store, usize::try_from(ptr).map_err(|_| "a bad pointer".to_string())?, &mut buffer)
        .map_err(|e| format!("its reply couldn't be read: {e}"))?;
    Ok(buffer)
}

fn read_guest_caller(caller: &mut Caller<'_, HostState>, ptr: i32, len: i32, cap: usize) -> Result<String, Error> {
    let len = usize::try_from(len).map_err(|_| Error::new("a bad length"))?;
    if len > cap {
        return Err(Error::new(format!("a buffer is over {cap} bytes")));
    }
    if len == 0 {
        return Ok(String::new());
    }
    let memory = memory_of(caller)?;
    let mut buffer = vec![0; len];
    memory.read(&*caller, usize::try_from(ptr).map_err(|_| Error::new("a bad pointer"))?, &mut buffer)?;
    Ok(String::from_utf8_lossy(&buffer).into_owned())
}

fn free_guest(store: &mut Store<HostState>, instance: wasmi::Instance, ptr: i32, len: i32) {
    if ptr == 0 || len == 0 {
        return;
    }
    let Some(free) = instance.get_export(&*store, "bimcraft_free").and_then(Extern::into_func) else { return };
    let Ok(free) = free.typed::<(i32, i32), ()>(&*store) else { return };
    let _ = free.call(&mut *store, (ptr, len));
}

fn pack(ptr: i32, len: i32) -> i64 {
    (i64::from(ptr) << 32) | i64::from(len)
}

fn unpack(packed: i64) -> Result<(i32, i32), String> {
    let ptr = i32::try_from(packed >> 32).map_err(|_| "a bad reply pointer".to_string())?;
    let len = i32::try_from(packed & 0xffff_ffff).map_err(|_| "a bad reply length".to_string())?;
    if len < 0 || ptr < 0 {
        return Err("a bad reply pointer".to_string());
    }
    Ok((ptr, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `id` called with `params` reaches the disk, by the command's own mark in the core.
    fn reaches(id: &str, params: Value) -> bool {
        let command = engine::find(id).unwrap_or_else(|| panic!("there's no command `{id}`"));
        needs_files(command, &params).is_some()
    }

    #[test]
    fn only_the_calls_that_touch_the_disk_ask_for_the_files_permission() {
        assert!(!reaches("render", json!({})));
        assert!(reaches("render", json!({"path": "plan.png"})));
        assert!(!reaches("family", json!({"name": "Desk"})));
        assert!(reaches("family", json!({"path": "desk.json"})));
        assert!(reaches("family", json!({"name": "Desk", "save": "desk.json"})));
        assert!(!reaches("favorite", json!({"action": "list"})));
        assert!(reaches("favorite", json!({"action": "save"})));
        assert!(reaches("save", json!({"path": "x.bimcraft"})));
        assert!(!reaches("level", json!({"elevation": 0})));
    }

    /// A script's name is a plain file of the folder with an allowed extension, or the catalog: never a path.
    #[test]
    fn a_script_name_never_leaves_its_folder() {
        let access = ScriptsAccess {
            folder: std::path::PathBuf::from("/scripts"),
            extensions: vec!["py".to_string()],
            catalog: "scripts.json".to_string(),
            max_files: 200,
            max_bytes: 262_144,
        };
        assert!(script_path(&access.folder, "01.py", &access).is_ok());
        assert!(script_path(&access.folder, "scripts.json", &access).is_ok());
        for bad in ["../01.py", "sub/01.py", "/etc/passwd", "..", ".", "01.txt", "01.py/../x.py", "a\\b.py"] {
            assert!(script_path(&access.folder, bad, &access).is_err(), "`{bad}` was taken");
        }
    }

    /// A script's `@progress` line: absolute counts and an optional stage, refused when out of range.
    #[test]
    fn a_progress_line_is_read_and_held_to_its_numbers() {
        assert_eq!(progress_line("@progress 3/10 laying walls"), Some((3, 10, "laying walls")));
        assert_eq!(progress_line("@progress 10/10"), Some((10, 10, "")));
        for bad in ["progress 1/2", "@progress 0", "@progress 1/0", "@progress 2/1", "@progress a/b", "@progress 1/2\t"] {
            assert_eq!(progress_line(bad), None, "`{bad}` was taken");
        }
        let long = format!("@progress 1/2 {}", "x".repeat(81));
        assert_eq!(progress_line(&long), None, "the stage is held to 80 characters");
    }

    /// The commands the hand-kept list used to miss: a new command is now covered by its mark in the core.
    #[test]
    fn the_commands_the_old_list_missed_are_covered_by_their_mark() {
        for id in ["schedule", "export_crosscheck", "export_fill_patterns"] {
            assert!(reaches(id, json!({"path": "out.bin"})), "`{id}` writes a file");
        }
        for id in ["import_fill_patterns", "compare_crosscheck"] {
            assert!(reaches(id, json!({"path": "in.txt"})), "`{id}` reads a file");
        }
        assert!(reaches("material", json!({"texture": {"kind": "image", "path": "oak.png"}})), "a texture reads a picture");
        assert!(!reaches("material", json!({"name": "Oak"})), "a material without a picture touches no file");
    }

    /// A request reaches only a host the manifest declares, over HTTPS, on the default port and with no login or fragment.
    #[test]
    fn a_request_goes_only_to_a_declared_host_over_https() {
        let hosts = vec!["api.billing.example.org".to_string()];
        assert_eq!(
            check_http_url("https://api.billing.example.org/v1/x?y=1", &hosts).unwrap(),
            ("api.billing.example.org".to_string(), "/v1/x".to_string()),
            "the query is not the log's"
        );
        assert_eq!(check_http_url("https://API.Billing.Example.ORG", &hosts).unwrap().1, "/");
        assert!(check_http_url("https://api.billing.example.org:443/x", &hosts).is_ok(), "the default port is no other");
        for bad in [
            "http://api.billing.example.org/x",
            "https://api.billing.example.org:8443/x",
            "https://user@api.billing.example.org/x",
            "https://other.example.org/x",
            "https://127.0.0.1/x",
            "https://api.billing.example.org/x#f",
            "https://api.billing.example.org/a b",
        ] {
            let Err((code, why)) = check_http_url(bad, &hosts) else { panic!("`{bad}` was taken") };
            assert_eq!(code, "net_host", "`{bad}`: {why}");
        }
    }

    #[test]
    fn a_network_failure_is_one_of_the_codes_abi_five_promises() {
        assert_eq!(net_code("the answer is over 262144 bytes"), "net_size");
        assert_eq!(net_code("api.example.org: timed out"), "net_timeout");
        assert_eq!(net_code("api.example.org: invalid peer certificate"), "net_tls");
        assert_eq!(net_code("this network can't send requests"), "net_unavailable");
        assert_eq!(net_code("api.example.org: connection refused"), "net_unavailable");
    }

    #[test]
    fn a_batch_line_is_a_positive_number_alone() {
        assert_eq!(batch_line("@batch 1"), Some(1));
        assert_eq!(batch_line("  @batch   12  "), Some(12));
        for bad in ["@batch", "@batch ", "@batch 0", "@batch -1", "@batch x", "@batch 2 extra", "@batch 2.5"] {
            assert_eq!(batch_line(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn failure_kinds_follow_the_stable_sandbox_messages() {
        let cases = [
            ("it failed: all fuel consumed by WebAssembly", ("fuel", "all fuel consumed")),
            ("the batch took more than 30 min and was stopped", ("timeout", "batch exceeded 30 min")),
            ("it failed: wasm `unreachable` instruction executed", ("trap", "wasm trap")),
            ("it failed: out of bounds memory access", ("trap", "wasm trap")),
            ("it asks for more than 64 MB of memory", ("memory", "memory limit exceeded")),
            ("it didn't start: a resource limiter denied to allocate or grow the linear memory", ("memory", "memory limit exceeded")),
            ("it didn't start: a resource limiter denied to allocate or grow the table", ("memory", "memory limit exceeded")),
            ("it failed: growth operation limited", ("memory", "memory limit exceeded")),
            ("its tables hold 16385 elements, more than the call's 16384", ("memory", "memory limit exceeded")),
            ("it has no exported memory", ("module", "module has no exported memory")),
            ("`bimcraft_run` has the wrong signature: bad", ("module", "module export has the wrong signature")),
            ("it didn't start: bad import", ("module", "module failed to start")),
            ("its reply isn't JSON: expected value", ("reply", "reply is not JSON")),
            ("its reply is over 16 MB", ("reply", "reply is too large")),
            ("a bad reply pointer", ("reply", "reply is malformed")),
            ("the parameters aren't JSON: x", ("host", "host error")),
            ("something else entirely", ("trap", "wasm trap")),
        ];
        for (why, expected) in cases {
            assert_eq!(failure_kind(why), expected, "{why}");
        }
    }

    #[test]
    fn a_batch_past_its_guard_is_recorded_as_a_timeout() {
        let module = wat::parse_str(include_str!("../tests/fixtures/info.wat")).unwrap();
        let rt = Runtime::new_for(5, &module).unwrap();
        let log = Arc::new(Log::new());
        let scratch = crate::testing::Scratch::new("runtime-timeout");
        let store = Arc::new(crate::storage::Store::new(scratch.0.join("data"), "bad".into(), Arc::clone(&log)));
        let params = json!({});
        let mut s = Session::new();
        let request = Call {
            files: false,
            update: None,
            params: &params,
            log: &log,
            limits: Limits::DEFAULT,
            settings: json!({}),
            scripts: None,
            progress: None,
            net: None,
            data: Some(store.clone()),
            instance: Arc::new(std::sync::Mutex::new(None)),
            selection: Vec::new(),
            host: Host::session(Arc::clone(&log)),
        };
        let e = rt.invoke_call_with_batch(&mut s, "bad", "run", request, Duration::ZERO).unwrap_err();
        assert!(e.contains("took more than") || e.contains("failed"), "{e}");
        let text = std::fs::read_to_string(store.dir().join(crate::storage::STORAGE)).unwrap();
        let storage: Value = serde_json::from_str(&text).unwrap();
        let errors: Value = serde_json::from_str(storage[crate::storage::ERRORS_KEY].as_str().unwrap()).unwrap();
        assert_eq!(errors["items"][0]["kind"], json!("timeout"), "{errors}");
        assert_eq!(errors["items"][0]["message"], json!("batch exceeded 30 min"), "{errors}");
    }
    #[test]
    fn a_saved_fuel_budget_sets_only_the_fuel_and_the_settings_profile() {
        assert_eq!(Limits::from_plugin_settings(&json!({})), Limits::DEFAULT);
        assert_eq!(Limits::from_plugin_settings(&json!({"fuel_budget": null})), Limits::DEFAULT);
        for bad in [json!("1500"), json!(-1), json!(1.5), json!(0)] {
            assert_eq!(Limits::from_plugin_settings(&json!({"fuel_budget": bad})), Limits::DEFAULT, "{bad}");
        }
        assert_eq!(
            Limits::from_plugin_settings(&json!({"fuel_budget": 1500})),
            Limits { fuel: 1_500_000_000, commands: DEFAULT_COMMANDS, profile: "settings" }
        );
        assert_eq!(Limits::from_plugin_settings(&json!({"fuel_budget": 1})).fuel, MIN_FUEL_M * 1_000_000);
        assert_eq!(
            Limits::from_plugin_settings(&json!({"fuel_budget": 10000})),
            Limits { fuel: 10_000_000_000, commands: DEFAULT_COMMANDS, profile: "settings" }
        );
        assert_eq!(Limits::from_plugin_settings(&json!({"fuel_budget": 10_001})).fuel, MAX_FUEL_M * 1_000_000);
        assert_eq!(Limits::from_plugin_settings(&json!({"fuel_budget": 999_999})).fuel, MAX_FUEL_M * 1_000_000);
    }
    #[test]
    fn fuel_exhaustion_reports_spend_last_step_and_progress_estimate() {
        let budget = Limits { fuel: 500_000_000, commands: DEFAULT_COMMANDS, profile: "settings" };
        let trace = vec![
            Step { text: "execute wall".to_string(), fuel: 400_000_000 },
            Step { text: "execute roof".to_string(), fuel: 120_000_000 },
        ];
        let report = fuel_report(&trace, 7, 0, budget, Some((5, 10)));
        assert!(report.contains("used 500.0 of 500.0 M fuel (100%) in 7 command(s), settings profile"), "{report}");
        assert!(report.contains("last step cost 120.0 M fuel; it stopped at `execute roof`"), "{report}");
        assert!(report.contains("estimated fuel to finish ≈ 1000.0 M (approximate, based on reported progress 5/10)"), "{report}");
        let no_progress = fuel_report(&trace, 7, 0, budget, None);
        assert!(no_progress.contains("no progress reported, so no estimate is available"), "{no_progress}");
        assert_eq!(fuel_estimate(500_000_000, Some((0, 10))), None);
        assert_eq!(fuel_estimate(500_000_000, Some((10, 5))), None);
    }
}
