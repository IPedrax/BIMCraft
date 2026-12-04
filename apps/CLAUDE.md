# The apps

`bimcraft-cli` is the engine from a terminal: `run` (scripts and commands), `convert`, `info`, and `mcp`, the MCP server for agents, whose
tools run the same commands. It adds no behaviour of its own: a feature is a command in the core. It is the only app in this folder.
The desktop is not here: `crates/ui-rune` builds the `bimcraft` binary (its start, arguments, close guard and recovery copies are in
[crates/ui-rune/CLAUDE.md](../crates/ui-rune/CLAUDE.md)). The egui app that lived here as `apps/bimcraft` was removed on 2026-12-04.

- Only the desktop reaches the network, and only through `crates/update` (the updater), `crates/assistant` (the AI chat, on the user's key and
  message) and `crates/cowork`; the CLI and the MCP server never do (a test reads every manifest).
- The desktop listens only when asked (`--control PORT`, or Settings > Agents), only on 127.0.0.1, and lets in only a connection that
  says the token in the file only the user reads; an agent through it may not replace the project (`bimcraft_core::bridge`), and while the
  user lets agents only read (Settings > Agents) the engine runs its requests read-only. The listening half is `crates/ui-rune/src/control.rs`;
  `mcp --connect` is the asking side (`window.rs`).
- `mcp --read-only [FILE]` is a headless server that opens FILE and then only reads it (`Session::read_only`); `mcp --connect --read-only`
  asks the window to run each request read-only. The refusals say what lets the agent edit, and the instructions say it may only read.
  Either way, or with a window that lets agents only read, the `pyaddin_*` tools only list and read: a script is Python that no
  session's read-only reaches, so saving, deleting, running one and changing a button are refused ([PyAddins](../docs/areas/pyaddins.md#agents)).
- The CLI and the desktop's `main.rs` both count what they allocate (`cap`, the global allocator) and read what the machine has free
  (`sysinfo`), and install that as the core's meter first thing in `main`, so a file opened is held to the memory there is
  (`bimcraft_core::memory`).
- A release build of the desktop on Windows has no console: `--version` and an option error print nowhere there (only the exit code is
  read), and a start that fails has no log. egui's `startup.rs` and `bimcraft.log` went with it; Rune retries a failed graphics card
  and then draws on its CPU painter ([the Rune UI](../docs/areas/rune-ui.md)).
- `cargo test -p bimcraft-cli` runs in a few seconds.
