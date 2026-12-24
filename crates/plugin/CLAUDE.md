# bimcraft-plugin: the sandbox

The plugin folder (`lib.rs`), the manifest (`manifest.rs`), the WASM runtime (`runtime.rs`), the update channel
(`update.rs`) and the MCP script tools' host logic (`scripts.rs`: the list panels' rows, field values checked
against a row's schema, the `next` batch loop, joined reports and the undo step names). The core knows nothing of
WASM: this crate fills `Session`'s external command registry and calls `Session::execute` for everything a plugin does.

- **Everything a plugin gets is a command, except its update channel.** A new host function is a change to the ABI: bump
  `manifest::ABI`, add it to `runtime::HOST` and `install`, its limit and its log line, cover it with a test in
  `tests/plugins.rs` (a WAT module in `tests/fixtures`), and write it in `docs/areas/plugins.md`. The guest side goes in
  `crates/plugin-sdk`. `update_check` and `update_apply` are the exception to "everything is a command": the host reads
  the installed manifest's `update.feed`, and `update.rs` owns the network, the signature, the archive and the atomic
  folder swap; the guest never receives a URL, a file or a socket.
- **ABI 5 adds the network, the storage, the instance id, the host's id and trusted clock, and the failure journal.**
  `manifest::Net` is the allowlist, `runtime::HOST` has thirteen names (an ABI 1–2 module may import five, ABI 3–4
  eight, ABI 5 all thirteen), and `storage.rs` owns `.data/<id>/`. `Plugins::net_grant` and `Plugins::data_store` hand
  a call what it may use; the hour's request budget is the window's, kept across readings of the folder.
  `host_identity.rs` keeps the installation's `host_id` in `<config>/host.json`, `clock.rs` keeps the trusted clock's
  high-water mark in `<config>/clock.json` and `host.rs` shares both lazily across calls and folder reloads; neither
  depends on a plugin's data. `storage::Store::record_failure` appends safe records to the reserved `host.errors` key
  (at most 32 records / 8 KiB) when an ABI 5 call stops in the sandbox; `bimcraftError` and cancellation write nothing.
- **ABI 4 is described by the plugin.** An ABI 4 `plugin.json` carries only `id`, `version`, `name`, `abi`, `module`,
  `permissions` and `update`; `Plugins::add` runs `Runtime::describe` once before registering anything, with no session
  and `Limits::DESCRIBE` (50 M fuel, 0 commands), parses `Described`, merges it into the manifest and checks the
  manifest again. A missing or invalid answer fails the plugin (no panel, no commands) with the reason; ABI 1–3 keep
  the full-manifest path.
- **No network unless `net` is granted, and only its hosts.** Only `Plugins::load_online`, which the desktop alone calls,
  gives the updater HTTPS and an ABI 5 plugin its `net` network (and not with `BIMCRAFT_NO_UPDATE_CHECK` or in a Flatpak);
  every other way of reading the folder is offline, so a grant made in the window never lets the CLI or the MCP server reach
  the network. `bimcraft.http` is checked here — the manifest's hosts and methods, the user's grant, HTTPS only, three
  headers, 64 KiB in, 256 KiB out, 15 s, 3 a call and 60 an hour — and never follows a redirect. A command a plugin runs
  finds no fetcher (`Session::geo`).
- **Storage is sandboxed.** `.data/<id>/` holds a plugin's storage and its installation id, and nothing else is reachable
  from there: not the project, not `state.json`, not another plugin's folder. A write is atomic, the quota is checked here
  (64 KiB, 256 keys, 8 KiB a value), and a file that doesn't parse is empty with one line in the log. It is not a
  permission: every ABI 5 plugin has one, and Manage > Plugins clears it whole.
- **No global state.** Plugins belong to a `Plugins` value and its commands to one `Session`; tests make a folder in a
  temporary directory, so two tests and two sessions never share a plugin.
- **The disk is the core's word, not a list here.** A command that reads or writes files is marked on `Command.files`
  (`crates/core/src/commands.rs`), and `engine::touches_files` decides by its parameters for a `Conditional` one. The
  mark is what the `files` permission guards; a core test fails when a command takes a `path`, `save` or a texture's
  picture and isn't marked. The permission itself is the user's: a manifest only asks (`Manifest::asks_for`), and
  `Plugins::set_permission` (Manage > Plugins) grants it, kept in the folder's `state.json`.
- **The host trusts nothing.** A manifest, a module and every byte a guest returns are hostile: sizes capped, imports
  limited to `bimcraft`, replies capped, fuel, memory, wall-clock and command budgets, permissions checked here before
  `execute`, and every refusal logged. A trap, a limit or bad JSON is a `Result::Err`, never a panic.
- **The budget is one, and it is not weakened.** `runtime::Limits::DEFAULT` (500 M fuel, 5000 commands, 64 MiB, 16 MiB
  reply) is what every call gets; there is no profile to switch. `runtime::MAX_BATCH` (30 min) is only a hang guard for
  one batch, checked before each host function and after a command returns — a host command itself may take as long as
  it needs and spends no fuel. Raise a default only with a measurement in `docs/areas/plugins.md`.
- **A call is a transaction.** `Plugins::register` wraps the runtime in `Session::transaction`, so a successful change is
  one undo step and a failed one leaves model, history, phase and path as they were. A read creates no step.
- **The module is compiled once and instantiated per call.** A guest gets no state between calls; the compiled `Engine`
  and `Module` are shared through an `Arc`. Keep it that way unless persistent state is designed and documented.
- **Tests first.** `tests/plugins.rs` holds the sandbox (forwarded command, hang, trap, memory, bad reply, command storm,
  permissions, folder, disabled state), `tests/update.rs` holds the channel (signature, archive, version, atomic swap,
  backup, rollback, lock; `bimcraft_update::testing::Fake` is the network), and `tests/sample.rs` runs a plugin built with
  the guest SDK — the fixture in
  `tests/sample-plugin`, which isn't in the repository as a module: `cargo build --manifest-path
  crates/plugin/tests/sample-plugin/Cargo.toml --target wasm32-unknown-unknown --release` before the tests. Without
  the build they skip with the command to run; in CI (`CI=1`) a skip is a failure.