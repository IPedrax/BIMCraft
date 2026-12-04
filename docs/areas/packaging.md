# Packages

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

- Packages: `packaging/linux/package.sh` writes the AppImage, deb, rpm and tarball into `dist/release` (build on Ubuntu
  22.04, as CI does, so they run on its glibc and later; **there is no riscv64 package** since the release that made Rune the only
  desktop: Rune asserts lock-free 128-bit atomics when it starts, which a riscv64 board very probably cannot give, so the job was removed
  and the APT index keeps riscv64 only for the older versions it still lists); `flatpak-bundle.sh` and `arch-package.sh` repackage that tarball as a Flatpak and an Arch
  package; `packaging/macos/package.sh` writes the DMG, on a Mac. After touching `packaging/`, run shellcheck on the scripts
  and actionlint on the workflow, run the Linux one through, and install the deb in a clean container. The app id is
  `io.github.ipedrax.bimcraft` everywhere (`APP_ID`, the desktop file, AppStream, the Flatpak, the bundle); the icons come
  from `packaging/icons.sh`.
- **The app in every package is `crates/ui-rune`**, built as `bimcraft` (`[[bin]] name`), beside `bimcraft-cli` from the root workspace.
  `crates/ui-rune` is a workspace of its own with its own `Cargo.lock` and toolchain (1.99.1, from its `rust-toolchain.toml`; a bump
  changes that file, `rune-ui.yml` and `release.yml`), so a release job installs 1.99.1 beside `stable`, builds the app from that
  folder with `--locked` (`build_window` in `packaging/env.sh`, the one place a script builds it; its target is `crates/ui-rune/target`,
  or `RUNE_TARGET_DIR`), and runs `cd crates/ui-rune && cargo test --locked` after `cargo test --workspace`. The Windows jobs copy both
  exes into one folder, `bin-windows`, the MSI's and the portable zip's `BinDir`; the exe stays `Program Files\BIMCraft\bimcraft.exe`,
  which the updater looks for. Linux builds on `ubuntu-22.04` and `ubuntu-22.04-arm`; the deb and rpm depend on `libxkbcommon` and
  recommend the Vulkan loader and Mesa's drivers (Rune draws with Vulkan on Linux, DX12 on Windows, its own Metal on macOS, and on its
  CPU painter when it finds no card), the Arch package depends on the Vulkan loader, and macOS is a universal app built for both targets
  and joined with `lipo`, with a floor of 11 (Rune's library falls back to wgpu on 11 and 12). The `deb-install` job installs the deb in
  a clean Ubuntu with its dependencies alone.
- **The update gate.** An installed copy runs a new build with `--version` and takes the update only if it prints exactly
  `bimcraft <version>`, the version in the root `Cargo.toml`. `expect_version_line` in `packaging/env.sh` asserts it in each package
  script, and the Windows, AppImage, Flatpak, macOS (also from the DMG, and the Intel half under Rosetta) and APT checks run it. On a root
  version bump, bump `version` in `crates/ui-rune/Cargo.toml` and its `Cargo.lock` too: the manifest's version is a literal, a test in
  `crates/ui-rune/tests/entry.rs` fails when the two differ, and a lock that does not match fails the `--locked` builds an hour in.
  What no job can prove is the update itself, from an installed 0.12.0, and a GUI start from a package ([the Rune UI](rune-ui.md)).
- File types are registered by every package, and a new extension goes in all of them (`bimcraft_core::files` names them): a
  project is `application/x-bimcraft` (the globs `*.bimc`, `*.bimt`, `*.bimb` and the old `*.bimcraft` in the MIME XML, the
  `BIMCraft.Project` ProgId's extensions in `bimcraft.wxs`, the `io.github.ipedrax.bimcraft.project` type's in `Info.plist.in`) and a
  family is `application/x-bimcraft-family` (`*.bimf`, `BIMCraft.Family`, `io.github.ipedrax.bimcraft.family`). An old extension stays
  registered while files of it are about; the desktop file, the AppStream `<provides>` and the Flatpak install the same MIME XML.
- The APT repository is `https://bimcraft.ipedrax.com` (GitHub Pages with a custom domain: a CNAME `bimcraft` to `ipedrax.github.io` at Cloudflare,
  DNS only, not proxied, and `ipedrax.com` verified for the account, whose TXT record must stay). `release.yml`'s last two jobs build it for
  a stable tag once the release exists: `apt` takes the `.deb` files of the newest three stable releases with `gh release download`, signs with
  the key in the secret `APT_SIGNING_KEY` of the environment `apt` (tags `v*` only), and runs `packaging/linux/apt-repo.sh`
  (`apt-ftparchive`, rebuilt whole each time: no database, and the pool is what fills the site's 1 GB, hence three releases), then
  `packaging/linux/apt-repo-check.sh` installs from the result as a client does; `apt-deploy` publishes it (environment `github-pages`: `main`
  and tags `v*`). A pre-release tag is skipped, and `apt-repo.sh` refuses a `~` version. The key is ed25519, with no passphrase (CI holds
  it) and no expiry (a user's copy of the keyring doesn't update itself), fingerprint `6A9E 51B6 0E71 A9FC EA58 9203 3675 9B33 3678 A8CB`;
  its backup and revocation certificate are kept offline. If it leaks, revoke it, make another and have users fetch the new keyring again.
  Users add `bimcraft.sources` and the keyring from the site's root (`index.html` has the lines). A failed `apt` job leaves the release as it
  is; a rerun uses the workflow file of the tag's commit, so a fix to these jobs takes effect with the next tag.
- A release needs the repository secret `BIMCRAFT_KEY_SECRET` (`gh secret set BIMCRAFT_KEY_SECRET`, a long random value): the assistant's saved
  key is scrambled under it, built in when BIMCraft is compiled. `release.yml` hands it to every job that compiles and sets
  `BIMCRAFT_REQUIRE_KEY_SECRET`, so a release whose secret is missing or empty fails its tests ([the assistant](assistant.md)). Change it and
  every key a user saved with the old builds is forgotten (they type it again).
- Every package ships the licences, `NOTICE` and the three fonts' `OFL.txt` (IBM Plex Sans and Mono, which the core holds, and Inter,
  which the desktop's executable holds; the OFL asks for its text with each copy of the fonts): `copy_docs` in `packaging/env.sh` puts
  them in the Linux packages (the AppImage too), the macOS app's `Contents/Resources` and the command line's zip, and `bimcraft.wxs`
  and `portable.ps1` do the same on Windows, under `fonts/ibm-plex-sans`, `fonts/ibm-plex-mono` and `fonts/inter` beside `NOTICE`. A new
  package adds its copy to the tests of `crates/update/tests/packaging_notices.rs` (`every_package_ships_the_licence_of_inter` and the
  Plex one: they read the scripts for the fonts' names, never their order). A new font goes in `NOTICE` too.
