# bimcraft-update

The updater, one of the two crates that reach the network (the other is [`bimcraft-assistant`](../assistant/CLAUDE.md)): `crates/ui-rune`'s
`start` attaches it and starts the check on a thread, and the core, the CLI and the MCP server do not depend on it (a test reads every manifest). What it takes from the network is hostile:
the reply and the download are capped, the installer's address is built from the release's tag and never read from the reply, an
asset is taken only if it is named exactly for the version and the kind of install (`Target::asset_name`), uploaded, and carries its
`sha256:` digest, and nothing runs that failed a check. The write-up of each platform's sequence (Windows hand-over, AppImage, macOS app) is
[updates](../../docs/areas/updates.md); the modules are in the root `CLAUDE.md`.

- A new check is a pure function with a test; the network stays behind `Net` (`testing::Fake` in tests; `net::Ureq` is tested
  against a server on this machine, never GitHub).
- The release workflow tests on Windows, Linux and macOS, so a test with Unix paths, a shell script, `chmod` or a link is gated
  `#[cfg(unix)]`; the script tests take the `serial()` guard against ETXTBSY. A helper only such tests call is gated too, or clippy
  on Windows stops on it as dead code.
- Rename a release asset in `.github/workflows/release.yml` and updates quietly stop installing: keep it as `Target::asset_name` names it.
- The program that is updated is the desktop's `bimcraft` (`crates/ui-rune`). An installed copy runs a new AppImage or macOS app with
  `--version` and installs it only when it prints exactly `version_line(..)`, `bimcraft <version>`: `crates/ui-rune/src/cli.rs` answers it
  before any window, `tests/entry.rs` holds the manifest's version to the root's, and `packaging/env.sh`'s `expect_version_line` asserts it
  for every package. On Windows the exe stays `Program Files\BIMCraft\bimcraft.exe` (`installed_here`), and `main` takes
  `--finish-update` before anything else. A change to any of these breaks the update of every copy already installed.
- `cargo test -p bimcraft-update` runs in about five seconds.

## Modules

Moved from the root `CLAUDE.md`'s map: `updater.rs` the state the banner draws; `net.rs` HTTPS to GitHub; `detect.rs` which install
this is; `install.rs` Windows, `appimage.rs` Linux, `macos.rs` macOS; `exec.rs`, `prefs.rs`, `testing.rs`.
