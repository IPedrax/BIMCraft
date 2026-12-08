# Updates and installs

Moved from the root `CLAUDE.md`, word for word: the root keeps the rules and the map, and this file is read when the area is touched.

Updates (`crates/update`, drawn by `crates/ui-egui/src/updates.rs`). At startup the desktop asks `api.github.com` for the latest
release (`LATEST_URL`: never a draft or a pre-release) on a thread of its own, and compares its tag, `vMAJOR.MINOR.PATCH`, with the
running version as semver (`tag_version`, `is_newer`). Errors are quiet at startup and said in the status box when the user
asked (File > Check for Updates Now). A release whose installer isn't sound is still told of, with a Download button. The user's
choices are `update.json` beside the favorites (`Prefs`, `prefs::beside` the path `favorites::default_path` finds: `%APPDATA%\BIMCraft`,
`~/Library/Application Support/BIMCraft`, `$XDG_CONFIG_HOME/bimcraft` else `~/.config/bimcraft`, or the folder of the file
`BIMCRAFT_FAVORITES` names; the desktop's `main` hands it to `Updater::desktop`, because this crate doesn't depend on the core), never a project: whether to
check at startup, and the version they skipped (it and anything older are quiet at startup, a newer one is offered). The
environment variable `BIMCRAFT_NO_UPDATE_CHECK`, set to anything but empty, leaves the app with no updater at all. The release workflow must keep naming its
assets as `Target::asset_name` does (`bimcraft-<version>-windows-x64.msi` and the other two) and publish them with `gh release
create`, which is what makes GitHub give each a digest; rename an asset and updates quietly stop being installable. Which file of a release updates an install is the
`Target`: the Windows MSI, a Linux AppImage per `Arch` (`bimcraft-<version>-linux-<arch>.AppImage`) or the macOS disk image
(`bimcraft-<version>-macos-universal.dmg`); `parse_release(json, target)` takes that one and ignores the rest (the `.zsync`, the
packages, the tarball, the CLI's zip). `Install::detect()` (`detect.rs`) says which this program is and what an update would replace
(`Install { target, place }`: the AppImage file, the `.app` bundle, or the Windows program). It is none, so the release is only
told of, with a Download button, for a deb, rpm or Arch install (root's files), a tarball and a build from source. An AppImage or
a macOS app in a folder this user can't write in is told of the same way: `Install::replaceable` probes the folder, but only once
a check has found an update to offer (`fit`), never at startup, because the probe creates a file and some macOS folders (Documents,
Desktop) ask the user before an app may. A Flatpak has no network, so `Updater::desktop` makes no updater there
(`detect::in_flatpak`, `phones_home`). A release's `SHA256SUMS` (the
same workflow's, in `sha256sum`'s format), when it lists one, is asked for before the file (`cross_check`, `checksum_of`) and must
give the same sum as the API's digest; the API digest stays the one that has to exist. Restart and install is `Pending::Update`, so
unsaved changes are asked about first, and `Updater::install` then puts the update in place on a thread of its own: `State::Installing`,
then `Note::Installed` (the window closes) or `Note::InstallFailed` (the update is ready again, to try once more). While it runs a
box holds the window (`installing_box`; `guard`, `keys` and a close request all stand down while `installing()`), because the window
closes itself when the install is in and anything done meanwhile would be lost. The thread runs `Install::hand_over`, which
hashes the file again (it sat in the temp folder), replaces the install, and removes the update's `bimcraft-update-*` folder
(`detect::spent`: not the Windows one, which its copy still needs) only if that worked, so a failed install can be tried again.
On Windows, only the copy the installer put in
`%ProgramFiles%\BIMCraft` updates itself (`install::is_installed`). `install::start` copies the running program beside the
downloaded installer and starts the copy with
`--finish-update` (which `main` handles before anything else), with a pipe that ends when the app exits: the copy, which nothing
installs over, waits for that, checks that its arguments are what an update makes (`plausible`: anyone can run
`bimcraft --finish-update`, so the installer must be named for a version, in a `bimcraft-update-*` folder, and the program to
start again the one in Program Files), hashes the installer again through a handle held with `FILE_SHARE_READ` so that nothing can
swap it (should msiexec exit 1620, it lets go, checks again and runs unheld), runs `%SystemRoot%\System32\msiexec.exe /i …
/passive /norestart` by that full path (the copy's own folder is user-writable) and starts the app again with the project that
was open, whatever msiexec did. `installed_here` also refuses a copy that can write to its own folder (`writable`: that is an
administrator's, and the copy would run elevated from the temp folder). Folders `bimcraft-update-*` in the temp folder older
than a day are swept at each check, except the one an update ready to install (or being installed) is in, since the Windows copy can't remove itself.
A Linux AppImage replaces itself (`appimage.rs`), because Linux lets a running program's file be replaced: no helper copy.
`APPIMAGE` and `APPDIR` count only together with `current_exe()` lying under `APPDIR` (`detect::appimage_file`), and the file is
canonicalised, so a link updates the file it points to. The new file is copied beside the old (the same filesystem, so the last
`rename` is atomic), given the old one's mode plus execute, and run with `--version` as the user would run it and, if that fails,
once more with `APPIMAGE_EXTRACT_AND_RUN=1` (no FUSE needed), each under a time limit (`exec::run`: no input, 16 KiB of output kept,
killed at the limit). It must print `bimcraft <version>` exactly (`exec::says_version`, with `version_line`, which the desktop's
`--version` prints too so that rewording one can't strand the other; a release tagged without bumping `Cargo.toml` is refused,
rightly, since it would offer itself again) before it is renamed over the old one and started with the project (made absolute by
`Updater::install`, since macOS's `open` starts the app with `/` as its folder) and none of the old run's `APPIMAGE`, `APPDIR`,
`ARGV0` or `OWD`, and asked to unpack itself too if it had to be to run. The staged names are predictable (they hold the process
id), so they are made exclusively (`create_new`, `create_dir`): a name someone planted as a link is an error, never written through.
The macOS app (`macos.rs`) is the same idea with more steps: `hdiutil attach -readonly -nobrowse -noverify`, `ditto` of BIMCraft.app
to a hidden `.BIMCraft-update-<pid>.app` beside the installed one, `hdiutil detach -force` whatever happened, `codesign --verify
--strict --deep` (as `packaging/macos/package.sh` does), the program the copy's Info.plist names run with `--version`, then `swap`:
two renames, the old app put back if the second fails and deleted once the new one is in, and `open -n <bundle> --args <project>`.
The tools are run by absolute path (`macos::Tools`), so tests point them at shell scripts (`tests::macos`; `tests::appimage` for the
AppImage; the one test that hands a file to the real `hdiutil` is skipped on a Mac, where nobody has seen what that does). Nothing of the macOS side has run on a Mac, and the AppImage side has run only against scripts that stand in for one.
None of the Windows side runs here: its sequencing is tested with shell scripts for
msiexec and the app (`tests::unix`), and what can't be tested is UAC, the real upgrade and the Program Files check on a real install.

## What the user sees, and what the check protects against

The desktop app looks for a newer release when it starts: one HTTPS request to `api.github.com` for this repository's latest
release, made on a thread of its own with a 15 second timeout, so the window never waits for it. Being offline, being rate
limited, or getting a reply that isn't a release is ignored without a word. It sends nothing of yours beyond what any HTTPS
request carries: your address, and a `User-Agent` naming BIMCraft's version (it follows `HTTPS_PROXY` and `ALL_PROXY` like
other tools do). A release counts when it's published (not a draft, not a pre-release) and its tag, `vMAJOR.MINOR.PATCH`, is
a later version than the one running, as semver orders them. A banner then offers it: Update now, Later (it asks again next
time), or Skip this version (it stays quiet until a newer one comes). File > Check for Updates Now looks by hand, and says
when there's nothing newer or the check failed.

The check is switched off in File > Check for updates at startup; that choice is kept in `update.json` beside your
favorites, in your own configuration folder (`%APPDATA%\BIMCraft`, `~/Library/Application Support/BIMCraft`, or
`$XDG_CONFIG_HOME/bimcraft`, else `~/.config/bimcraft`; `BIMCRAFT_FAVORITES` moves both), not in a project. Setting the environment variable `BIMCRAFT_NO_UPDATE_CHECK` (to anything but empty)
keeps the app from making any request, and hides the menu items. `bimcraft-cli` and the MCP server never check for anything.

**Windows.** Update now works for the copy the installer put in `Program Files\BIMCraft`; a copy in a folder you picked is
told of the new version with a Download button, and the new installer offers that folder again. It downloads
`bimcraft-<ver>-windows-x64.msi` from the release into a new folder in your temp folder and checks it. Restart and install
then asks to save any unsaved changes, closes BIMCraft, and hands over to a copy of itself that waits for BIMCraft to be
gone, checks the file once more, runs Windows' own `msiexec` on it while holding the file open, so that nothing can change it
(`/passive`: a progress bar, and Windows asks permission, because the installer is for every user) and starts BIMCraft again
with the project that was open. If you cancel the permission prompt the old version starts again, and the offer comes back at
the next start unless you skipped it. The installer's log is `install.log` in that folder, which BIMCraft removes at a start
a day or more later.

**Linux.** Update now works for an AppImage whose folder you can write to, on x86_64 or aarch64 (if you start it through a
link, the file the link points to is the one replaced). It downloads `bimcraft-<ver>-linux-<arch>.AppImage` into a new folder
in your temp folder and checks it. Restart and install then asks to save, checks the file once more, and copies it next to your
AppImage under a hidden name, on the same disk, so that the last step can't be left half done. It runs that copy with
`--version`, as you would run it and, if that fails (no FUSE, say), once more asking it to unpack itself first, which needs
none, giving each try at most a minute; the copy must print `bimcraft <version>` for the release's version. Only then is it
renamed over your AppImage, and the new one starts (unpacking itself, if it had to for the check) with the project that was
open as BIMCraft closes. The file keeps its name, so a shortcut to it keeps working, even when the name holds the old version.
If the new build doesn't run, or says another version, your AppImage is as it was, the hidden copy is deleted and a note says
why. A package from your distribution (`.deb`, `.rpm`, Arch) is files that belong to root and to your package manager, so it is
told of the newer release and not replaced; so are the tarball, a build from source, and an AppImage in a folder you can't
write to. A Flatpak has no network and never checks. None of this has run against a real AppImage: it is tested with scripts
that stand in for one, which is what the checks on the new file and the swap need, but not the AppImage runtime itself.

**macOS.** Update now works for BIMCraft.app when its folder is one you can write to (Applications, for an administrator, or
`~/Applications`). It downloads `bimcraft-<ver>-macos-universal.dmg` into a new folder in your temp folder and checks it.
Restart and install then asks to save, checks the file once more, mounts the disk image read-only and out of Finder's sight,
copies BIMCraft.app out of it with `ditto` to a hidden app beside yours, lets the image go, and runs `codesign --verify
--strict --deep` on the copy, as the release script does. It runs the copy once with `--version`, which must print `bimcraft
<version>`, and swaps it in by two renames: the old app is put back if the second fails, and deleted once the new one is in.
The new app starts with the project that was open as BIMCraft closes. If a step before the swap fails, your app is as it was, and
a note says why; if the new app is in but won't start, the note says that, and BIMCraft stays open. **This has not run on a Mac.** The steps are tested only against shell scripts that stand in for `hdiutil`, `ditto`,
`codesign` and `open`, so three things stay open until someone tries it. Whether macOS asks permission, or refuses, when an
app signed ad hoc replaces its own bundle (macOS 13 and later guard apps against changes by others; if it refuses, the update
fails with that error and the old app stays). Whether Gatekeeper asks again about the new app: it is signed ad hoc like the
old one, and the copy BIMCraft makes carries no mark from a download. And whether `open` hands the project to the new app: Finder
hands projects over another way, which the app also reads, and if `open` doesn't do it the new version starts with a blank
project, while the project is still in the file you saved. An app run from the disk image itself, or from the folder it was
downloaded to, can't be replaced (macOS runs a downloaded app from a read-only copy until it is moved): it is told of the newer
version and sent to the page, so move BIMCraft to Applications first.

**Everything else.** A build from source, a copy kept anywhere else, and a Windows copy running as an administrator are told
of a newer release, and the banner's Download button opens its page. Replacing a program that came from `cargo` or a package
manager is not the updater's to do, and the copy that runs the Windows installer would have an administrator's rights, in a
folder other programs can write to. Run BIMCraft as yourself.

**What the check protects against.** The update is fetched only from this repository's release on github.com and GitHub's
release CDN, over HTTPS: the address is built from the release's tag, never taken from the reply, redirects are followed one
by one and only into this repository's releases on github.com or to the CDN, and an asset is taken only if it's named exactly
for that version and kind of install. The reply is read up to 1 MiB, and the download is held to the size GitHub lists for the
file (at most 128 MiB) and must match it to the byte. Its SHA-256 must equal the digest GitHub's API gives for that asset, when
it arrives and again just before it is installed; and where the release lists a `SHA256SUMS` file, the sum in it must be the
same one. The two come from different places (the release workflow writes the file, GitHub works out the digest when an asset is
uploaded), so a file replaced afterwards without the other being updated is refused. Nothing runs that failed a check, and the
file is deleted. A damaged or truncated download, a cache or a mirror serving something else, and a server that sends more than
it should are all stopped by this. On Linux and macOS the new build must also run and say its version before it takes the old
one's place, which shows that it loads here, though not that its window opens.

**What it doesn't.** None of the three files is signed by a developer identity that BIMCraft checks: the Windows installer isn't
code-signed (so Windows can't say who made it), the macOS app is signed ad hoc (which says that it is intact, not who made it),
and the AppImage isn't signed. The digest says only that the file is the one GitHub lists: someone who could publish a release
in this repository (a stolen token or account), or GitHub itself, would publish a digest that matches their file. On Linux and
macOS the new build is run once, as you, with `--version` before it replaces the old one; that is no more trust than starting it
after, and the digest check comes first, but it is a program from the internet that runs because you clicked. A program already
running as you could swap the file in your temp folder after the first check, and the second check, made just before the install,
catches that. On Linux and macOS nothing holds the file between that check and its use, which is a matter of moments, and a
program that could win that race could replace your AppImage or your app directly. On Windows the copy that runs the installer
holds the file open so that nothing can write to it until Windows Installer is done. If Windows Installer won't open a file held
that way, the copy lets go, checks it once more and runs it unheld, and then a swap is possible for as long as you take over the
permission prompt, which looks the same either way, since it can't say whose file it is. The updater doesn't mark the file as
downloaded from the internet, so SmartScreen doesn't ask as it does for one saved by a browser; the permission prompt still
comes from Windows. The certificates it trusts are Mozilla's, built in, so a network that inspects HTTPS with a certificate of
its own makes the check fail, quietly, and a corporate root isn't consulted. Signed installers are on the roadmap.
