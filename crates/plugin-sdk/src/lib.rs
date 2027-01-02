//! The guest SDK of BIMCraft's WASM plugins (host ABIs 1–5): typed calls to the host, the exported entry points a
//! plugin module needs, and a macro that turns safe Rust handlers into the module's functions.
//!
//! A plugin crate is a `cdylib` for `wasm32-unknown-unknown`:
//!
//! ```ignore
//! use serde_json::{Value, json};
//!
//! fn describe(_: &Value) -> Result<Value, String> {
//!     Ok(json!({"settings": null, "panels": [], "functions": [{"id": "summary", "label": "Summary"}]}))
//! }
//!
//! fn summary(_: &Value) -> Result<Value, String> {
//!     let rooms = bimcraft_plugin_sdk::execute("elements", &json!({"category": "room"}))?;
//!     Ok(json!({"rooms": rooms["count"]}))
//! }
//!
//! bimcraft_plugin_sdk::export! { "describe" => describe, "summary" => summary }
//! ```
//!
//! The host calls `bimcraft_run` with the function's name and its parameters as JSON, both in the guest's linear memory.
//! What the handler returns is the call's JSON; an `Err` comes back to the caller as a failed call and, inside the
//! plugin's transaction, as nothing changed. `execute` is the way to the model: the plugin has no files, no clock and
//! no randomness, because the host doesn't import them. Its only network is the update channel it declares, and even
//! there the host does the request ([`check_update`], [`apply_update`]).
//!
//! The module is the contract ([`ABI`]); a manifest whose `abi` is 1, 2, 3, 4 or 5 is read by this host, and one built
//! for another is refused at load.
//!
//! A plugin of ABI 2 may also declare **panels**: dockable palettes the app draws, with fields, buttons, a table and text.
//! ABI 3 adds the host's `search` and `list` (rows that open into a form and call an action), icons from a fixed set,
//! a Settings window whose values `settings()` reads, and the read-only script folder `scripts_list`/`scripts_read`.
//! The guest writes no UI code: it declares the widgets in `plugin.json`, and a function answers with `panel`:
//!
//! ```json
//! {"panel": {"values": {"level": "Level 1"}, "text": "3 rooms, 42.5 m²",
//!            "table": {"rows": [["Level 1", "42.5"]]}, "badge": "5", "error": null}}
//! ```
//!
//! ABI 4 makes the plugin describe itself: `plugin.json` is minimal (`id`, `version`, `name`, `abi`, `module`, and
//! `permissions`/`update` when needed), and the host calls `describe` once before any command. That call has no session
//! (a model command, files, update and scripts are unavailable), runs with 50 M fuel and zero commands, and answers the
//! description/author/license/link/icon, the Settings window, the panels and the functions. The host checks the answer
//! by the manifest's rules and builds the UI from it. The metadata fields and `icon` are optional; `settings` (which
//! may be `null`), `panels` and `functions` are required.
//!
//! ABI 5 adds [`http`] (HTTPS to one to four hosts the manifest declares under `net`, with the user's permission),
//! the plugin's own storage ([`storage_get`], [`storage_set`], [`storage_remove`]) and [`instance_id`], a stable id of
//! the installation. An ABI 5 manifest carries `net` when it asks for it; ABI 1–4 are read as before. An ABI 5 host
//! may also draw a function's optional `dialog` answer as a modal list of rows whose actions call this plugin's
//! functions; check `host_info().plugin_dialogs` and keep a panel list fallback when an older host leaves it out.
//! The dialog may carry a `tone` (`info`, `warning`, `error` or `success`) and a `link` (`{"url": "https://…",
//! "label": "Buy Pro"}`) for an informational notice with a main button that opens the http(s) URL in the user's
//! browser on a click; check `host_info().dialog_tones` and `host_info().dialog_links` before sending them, and keep
//! the plain dialog on an older host. A list may be empty (`"rows": []`) for a notice without rows.
//!
//! ABI 6 adds [`file_read`], [`file_write`], [`file_list`] and [`file_exists`] for UTF-8 files inside the plugin's own
//! data folder, when the user granted `files`; check `host_info().file_io` before calling them. Paths are relative to
//! that folder, with caps of 8 MiB per file and 32 MiB per call; the host never creates subfolders.
//!
//! ABI 3's `list` answers with rows the host draws; a row opens into the form its `fields` describe and calls one of
//! this plugin's functions with `{"row": "<id>", ...the form's values}`. A row may also carry `preview`, a small PNG
//! of up to 128 by 128 pixels as `data:image/png;base64,…` (at most 128 KiB) drawn beside its title, or a short file
//! name drawn as text beside its icon:
//!
//! ```json
//! {"panel": {"list": {"rows": [
//!   {"id": "02", "title": "02. Rooms on a level", "subtitle": "level, min area", "icon": "script",
//!    "fields": [{"id": "level", "type": "string", "x-bimcraft": {"kind": "level"}},
//!               {"id": "min_area", "type": "number", "unit": "area", "default": 0}],
//!    "actions": [{"label": "Run", "function": "run_script", "icon": "play"}]}
//! ]}}}
//! ```
//!
//! The widget values are the call's `params`, exactly as a function's own parameters: a button of the panel calls a
//! function of the same plugin, and the app passes the panel's values. See `docs/areas/plugins.md` for the manifest and
//! the answer.

use serde_json::json;

/// The host ABI this SDK speaks: the manifest's `abi` for a plugin using its ABI 6 calls ([`http`], storage,
/// [`instance_id`] and the file functions [`file_read`], [`file_write`], [`file_list`], [`file_exists`]);
/// manifests of ABI 1–5 keep working on the same host.
pub const ABI: u32 = 6;

/// The level of a log line: an information, a warning or an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    #[cfg(target_arch = "wasm32")]
    fn code(self) -> i32 {
        match self {
            Level::Info => 0,
            Level::Warning => 1,
            Level::Error => 2,
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "bimcraft")]
unsafe extern "C" {
    #[link_name = "execute"]
    fn host_execute(ptr: u32, len: u32) -> i64;
    #[link_name = "log"]
    fn host_log(level: i32, ptr: u32, len: u32);
    #[link_name = "info"]
    fn host_info_raw() -> i64;
    #[link_name = "update_check"]
    fn host_update_check_raw() -> i64;
    #[link_name = "update_apply"]
    fn host_update_apply_raw() -> i64;
    #[link_name = "settings"]
    fn host_settings_raw() -> i64;
    #[link_name = "scripts_list"]
    fn host_scripts_list_raw() -> i64;
    #[link_name = "scripts_read"]
    fn host_scripts_read_raw(ptr: u32, len: u32) -> i64;
    #[link_name = "http"]
    fn host_http_raw(ptr: u32, len: u32) -> i64;
    #[link_name = "storage_get"]
    fn host_storage_get_raw(ptr: u32, len: u32) -> i64;
    #[link_name = "storage_set"]
    fn host_storage_set_raw(key_ptr: u32, key_len: u32, value_ptr: u32, value_len: u32) -> i64;
    #[link_name = "storage_remove"]
    fn host_storage_remove_raw(ptr: u32, len: u32) -> i64;
    #[link_name = "instance_id"]
    fn host_instance_id_raw() -> i64;
    #[link_name = "file_read"]
    fn host_file_read_raw(ptr: u32, len: u32) -> i64;
    #[link_name = "file_write"]
    fn host_file_write_raw(ptr: u32, len: u32) -> i64;
    #[link_name = "file_list"]
    fn host_file_list_raw(ptr: u32, len: u32) -> i64;
    #[link_name = "file_exists"]
    fn host_file_exists_raw(ptr: u32, len: u32) -> i64;
}

/// The error in a host JSON answer, as `"code: message"`.
fn file_error(reply: &Value) -> String {
    match (&reply["error"]["code"], &reply["error"]["message"]) {
        (Value::String(code), Value::String(message)) => format!("{code}: {message}"),
        _ => reply.to_string(),
    }
}

/// `bimcraft.file_read`: read a UTF-8 text file relative to the plugin's own data folder.
/// The host answers `{"ok": true, "text": "..."}` or `{"error": {"code", "message"}}`.
pub fn file_read(request: &Value) -> Result<Value, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let text = serde_json::to_string(request).map_err(|e| format!("the request isn't JSON: {e}"))?;
        let packed = unsafe { host_file_read_raw(text.as_ptr() as u32, text.len() as u32) };
        let reply = take(packed)?;
        serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = request;
        Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
    }
}

/// `bimcraft.file_write`: write a UTF-8 text file relative to the plugin's own data folder.
/// The host answers `{"ok": true}` or `{"error": {"code", "message"}}`.
pub fn file_write(request: &Value) -> Result<Value, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let text = serde_json::to_string(request).map_err(|e| format!("the request isn't JSON: {e}"))?;
        let packed = unsafe { host_file_write_raw(text.as_ptr() as u32, text.len() as u32) };
        let reply = take(packed)?;
        serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = request;
        Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
    }
}

/// `bimcraft.file_list`: list the files of a folder relative to the plugin's own data folder.
pub fn file_list(request: &Value) -> Result<Value, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let text = serde_json::to_string(request).map_err(|e| format!("the request isn't JSON: {e}"))?;
        let packed = unsafe { host_file_list_raw(text.as_ptr() as u32, text.len() as u32) };
        let reply = take(packed)?;
        serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = request;
        Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
    }
}

/// `bimcraft.file_exists`: whether a path relative to the plugin's own data folder exists.
pub fn file_exists(request: &Value) -> Result<Value, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let text = serde_json::to_string(request).map_err(|e| format!("the request isn't JSON: {e}"))?;
        let packed = unsafe { host_file_exists_raw(text.as_ptr() as u32, text.len() as u32) };
        let reply = take(packed)?;
        serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = request;
        Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
    }
}

/// `file_read` with a plain path, giving the file's text or the host's error line.
pub fn read_text(path: &str) -> Result<String, String> {
    let reply = file_read(&json!({"path": path}))?;
    if reply["ok"] == true {
        return reply["text"].as_str().map(str::to_string).ok_or_else(|| "the host's answer has no text".to_string());
    }
    Err(file_error(&reply))
}

/// `file_write` with a plain path and text, giving `()` or the host's error line.
pub fn write_text(path: &str, text: &str) -> Result<(), String> {
    let reply = file_write(&json!({"path": path, "text": text}))?;
    if reply["ok"] == true {
        return Ok(());
    }
    Err(file_error(&reply))
}

/// `bimcraft.http`: an HTTPS request through the host, for a plugin of ABI 5 that declared `net`.
/// The answer is `{status, headers, body}`, or a refusal in `error` with a code and a line.
#[cfg(target_arch = "wasm32")]
pub fn http(request: &Value) -> Result<Value, String> {
    let text = serde_json::to_string(request).map_err(|e| format!("the request isn't JSON: {e}"))?;
    let packed = unsafe { host_http_raw(text.as_ptr() as u32, text.len() as u32) };
    let reply = take(packed)?;
    serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn http(_request: &Value) -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

#[cfg(target_arch = "wasm32")]
pub fn storage_get(key: &str) -> Result<Value, String> {
    let packed = unsafe { host_storage_get_raw(key.as_ptr() as u32, key.len() as u32) };
    let reply = take(packed)?;
    serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn storage_get(_key: &str) -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

#[cfg(target_arch = "wasm32")]
pub fn storage_set(key: &str, value: &str) -> Result<Value, String> {
    let packed = unsafe { host_storage_set_raw(key.as_ptr() as u32, key.len() as u32, value.as_ptr() as u32, value.len() as u32) };
    let reply = take(packed)?;
    serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn storage_set(_key: &str, _value: &str) -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

#[cfg(target_arch = "wasm32")]
pub fn storage_remove(key: &str) -> Result<Value, String> {
    let packed = unsafe { host_storage_remove_raw(key.as_ptr() as u32, key.len() as u32) };
    let reply = take(packed)?;
    serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn storage_remove(_key: &str) -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

#[cfg(target_arch = "wasm32")]
pub fn instance_id() -> Result<Value, String> {
    let packed = unsafe { host_instance_id_raw() };
    let reply = take(packed)?;
    serde_json::from_slice(&reply).map_err(|e| format!("the host's answer isn't JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn instance_id() -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// Runs a BIMCraft command with JSON parameters and gives its result, exactly as `Session::execute` would: the model's
/// validation, the rollback of a failure and the plugin's undo step come with it. A command the plugin may not run
/// (a file command without the `files` permission, another plugin's command) is an error here.
#[cfg(target_arch = "wasm32")]
pub fn execute(command: &str, params: &Value) -> Result<Value, String> {
    let request =
        serde_json::to_string(&json!({"command": command, "params": params})).map_err(|e| format!("the request isn't JSON: {e}"))?;
    let packed = unsafe { host_execute(request.as_ptr() as u32, request.len() as u32) };
    let reply = take(packed)?;
    let envelope: Value = serde_json::from_slice(&reply).map_err(|e| format!("the host's reply isn't JSON: {e}"))?;
    if envelope["ok"].as_bool() == Some(true) {
        Ok(envelope.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(envelope["error"].as_str().unwrap_or("the command failed").to_string())
    }
}

/// A build for the host (a test, a `cargo check`): there is no host to call.
#[cfg(not(target_arch = "wasm32"))]
pub fn execute(_: &str, _: &Value) -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// Writes a line to the plugin's log, which the Plugins window and the command line show.
pub fn note(level: Level, text: &str) {
    #[cfg(target_arch = "wasm32")]
    unsafe {
        host_log(level.code(), text.as_ptr() as u32, text.len() as u32);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (level, text);
    }
}

pub fn info_log(text: &str) {
    note(Level::Info, text);
}

pub fn warn(text: &str) {
    note(Level::Warning, text);
}

pub fn error(text: &str) {
    note(Level::Error, text);
}

/// What the host is: the app's version, the ABI, the units (`mm`) and the project's name. Read only. `markdown_reports`
/// is `true` when a report object can ask for Markdown, `plugin_dialogs` is `true` when the host draws a function's
/// `dialog` answer as a modal list, `dialog_links` is `true` when it draws the dialog's checked http(s) link button,
/// `dialog_tones` is `true` when it shows a dialog's tone accent and label, and `progress_batches` is `true` when the
/// host shows a script's `@batch <n>` service log line under the progress bar. `elements_options` names the optional `elements` parameters this host
/// accepts (`count_only`, `only`, `categories`), and `box_hits`, `room_dimension_plan` and `door_dimension_plan`
/// are `true` when it runs those native query commands; an older host leaves any of them out, so check before
/// using that form.
/// `selection` and `selection_guids` hold the window's selected element ids and GUIDs when the call started (empty
/// without a selection or session, and absent on an older host); `selection` may be passed directly as a command's
/// `[id | GUID, …]` parameter.
#[cfg(target_arch = "wasm32")]
pub fn host_info() -> Result<Value, String> {
    let packed = unsafe { host_info_raw() };
    let info = take(packed)?;
    serde_json::from_slice(&info).map_err(|e| format!("the host's info isn't JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn host_info() -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// Asks the channel the manifest declares for its newest version. The answer has `current`, `available` (equal to
/// `current` when there is nothing newer), `released`, `size`, `notes`, `host` and `key`. It needs the user's
/// `update` permission, and the host answers from memory when this session already checked.
#[cfg(target_arch = "wasm32")]
pub fn check_update() -> Result<Value, String> {
    let packed = unsafe { host_update_check_raw() };
    envelope(packed)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn check_update() -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// Installs the version `check_update` found. The host asks the user when the channel is new, the publisher's key
/// changed or the new version asks for more; a refusal is an `Err`. On success the new version takes effect at the
/// next start, and the answer is `{"installed": "0.3.0", "restart": true}`.
#[cfg(target_arch = "wasm32")]
pub fn apply_update() -> Result<Value, String> {
    let packed = unsafe { host_update_apply_raw() };
    envelope(packed)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn apply_update() -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// The values the user saved in this plugin's Settings window, as the manifest's `settings.fields` name them: an object,
/// `{}` when the user saved nothing. ABI 3 alone; the values are the user's, so never log them.
#[cfg(target_arch = "wasm32")]
pub fn settings() -> Result<Value, String> {
    let packed = unsafe { host_settings_raw() };
    let reply = take(packed)?;
    serde_json::from_slice(&reply).map_err(|e| format!("the host's settings aren't JSON: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn settings() -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// The files of the read-only scripts folder the user chose in Settings. The answer is `{"files": [{"name", "size"}]}`;
/// only `*.py` and `scripts.json` of that folder, one level and never a symlink. It needs the user's `files` permission.
#[cfg(target_arch = "wasm32")]
pub fn scripts_list() -> Result<Value, String> {
    let packed = unsafe { host_scripts_list_raw() };
    envelope(packed)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn scripts_list() -> Result<Value, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// The text of one file `scripts_list` named: the source of a debug script, or the folder's `scripts.json`.
#[cfg(target_arch = "wasm32")]
pub fn scripts_read(name: &str) -> Result<String, String> {
    let packed = unsafe { host_scripts_read_raw(name.as_ptr() as u32, name.len() as u32) };
    let reply = envelope(packed)?;
    match reply {
        Value::String(text) => Ok(text),
        other => Err(format!("the host's reply isn't a string: {other}")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn scripts_read(_: &str) -> Result<String, String> {
    Err("a plugin runs inside WebAssembly; build it for wasm32-unknown-unknown".to_string())
}

/// The `{"ok": true, "result": …}` envelope the update functions answer with.
#[cfg(target_arch = "wasm32")]
fn envelope(packed: i64) -> Result<Value, String> {
    let reply = take(packed)?;
    let envelope: Value = serde_json::from_slice(&reply).map_err(|e| format!("the host's reply isn't JSON: {e}"))?;
    if envelope["ok"].as_bool() == Some(true) {
        Ok(envelope.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(envelope["error"].as_str().unwrap_or("the update failed").to_string())
    }
}

#[cfg(target_arch = "wasm32")]
fn take(packed: i64) -> Result<Vec<u8>, String> {
    let ptr = (packed >> 32) as u32;
    let len = (packed & 0xffff_ffff) as u32;
    if len == 0 {
        return Ok(Vec::new());
    }
    if ptr == 0 {
        return Err("the host returned no buffer".to_string());
    }
    // SAFETY: the host wrote `len` bytes at `ptr` in this module's linear memory, which is the ABI's contract, and
    // `free` gives it back at once.
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) }.to_vec();
    free(ptr, len);
    Ok(bytes)
}

/// The memory the host writes its inputs into, and reads the replies from. The ABI's allocation contract: a block of
/// exactly `len` bytes, which [`free`] takes back.
#[doc(hidden)]
pub fn alloc(len: u32) -> u32 {
    if len == 0 {
        return 0;
    }
    let mut buffer = Vec::<u8>::with_capacity(len as usize);
    let ptr = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    ptr as u32
}

/// Gives back a block [`alloc`] made.
#[doc(hidden)]
pub fn free(ptr: u32, len: u32) {
    if ptr == 0 || len == 0 {
        return;
    }
    // SAFETY: the pointer and length are `alloc`'s, whose capacity is `len` and whose contents are bytes; the vector is
    // dropped, never read.
    unsafe { drop(Vec::from_raw_parts(ptr as *mut u8, 0, len as usize)) };
}

/// The body of `bimcraft_run`: reads the name and parameters the host put in memory, calls the handler, and returns its
/// reply in a fresh block. A handler's `Err` becomes `{"bimcraftError": "..."}`, which the host turns back into a failed
/// call and rolls the whole plugin call back. An ABI 4 host also calls `describe` once before any command, with no
/// session; declare it like every other function.
#[doc(hidden)]
pub fn run(name_ptr: u32, name_len: u32, params_ptr: u32, params_len: u32, handler: impl Fn(&str, &Value) -> Result<Value, String>) -> i64 {
    let name = read(name_ptr, name_len);
    let params = read(params_ptr, params_len);
    let params: Value = serde_json::from_slice(params.as_bytes()).unwrap_or(Value::Null);
    let value = match handler(&name, &params) {
        Ok(v) => v,
        Err(e) => json!({"bimcraftError": e}),
    };
    let text = serde_json::to_vec(&value).unwrap_or_else(|_| b"{\"bimcraftError\":\"the reply isn't JSON\"}".to_vec());
    write(&text)
}

fn read(ptr: u32, len: u32) -> String {
    if ptr == 0 || len == 0 {
        return String::new();
    }
    // SAFETY: the host wrote `len` bytes at `ptr`, as the ABI says.
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    String::from_utf8_lossy(bytes).into_owned()
}

fn write(bytes: &[u8]) -> i64 {
    let ptr = alloc(bytes.len() as u32);
    if ptr != 0 && !bytes.is_empty() {
        // SAFETY: `alloc` made a block of exactly `bytes.len()` bytes in this module's memory, and nothing else holds it.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len()) };
    }
    (i64::from(ptr) << 32) | i64::from(bytes.len() as u32)
}

/// Declares the functions a plugin brings and the Rust handlers that run them, and exports the entry points the host
/// looks for: `bimcraft_run`, `bimcraft_alloc` and `bimcraft_free`. A plugin of ABI 4 also declares `describe`, which
/// answers the metadata, Settings, panels and functions its minimal `plugin.json` leaves out.
///
/// ```ignore
/// bimcraft_plugin_sdk::export! {
///     "describe" => describe,
///     "summary" => summary,
///     "write_note" => write_note,
/// }
/// ```
#[macro_export]
macro_rules! export {
    ($($name:literal => $handler:path),* $(,)?) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn bimcraft_alloc(len: u32) -> u32 {
            $crate::alloc(len)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn bimcraft_free(ptr: u32, len: u32) {
            $crate::free(ptr, len)
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn bimcraft_run(name_ptr: u32, name_len: u32, params_ptr: u32, params_len: u32) -> i64 {
            $crate::run(name_ptr, name_len, params_ptr, params_len, |name: &str, params: &$crate::Value| {
                match name {
                    $($name => $handler(params),)*
                    other => Err(format!("the plugin has no function `{other}`")),
                }
            })
        }
    };
}

/// The `Value` the macro's dispatcher speaks: re-exported so a plugin needs only this crate and `serde_json`.
#[doc(hidden)]
pub use serde_json::Value;
