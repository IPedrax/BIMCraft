# The portable build: bimcraft.exe, bimcraft-cli.exe, the licences and the readme in one zip, to unzip anywhere and run, for a PC
# whose user can't install software. Then it unzips the zip somewhere else and runs what is in it, as a user would.
#
#   packaging\windows\portable.ps1 -Version 0.12.0 -BinDir bin-windows
#
# -BinDir is the folder that holds bimcraft.exe and bimcraft-cli.exe together, as release.yml gathers them into bin-windows: the two
# programs come out of different target folders (the app's workspace is crates\ui-rune's).
#
# The zip is bimcraft-<version>-windows-x64-portable.zip in the current folder (its name goes to PORTABLE in $GITHUB_ENV, in
# Actions). It isn't one of the files the updater looks for (`Target::asset_name`). Its settings still go to %APPDATA%\BIMCraft,
# which needs no rights, and the updater only replaces the installer's copy in Program Files, so a portable copy is told of a
# newer version with a Download button.
param(
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][string]$BinDir
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$bin = (Resolve-Path $BinDir).Path
$name = "bimcraft-$Version-windows-x64-portable"
$work = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$stage = Join-Path (Join-Path $work 'portable-stage') $name
$zip = Join-Path (Get-Location) "$name.zip"

Remove-Item (Split-Path $stage) -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item $zip -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $stage | Out-Null
Copy-Item "$bin\bimcraft.exe", "$bin\bimcraft-cli.exe", "$root\LICENSE-MIT", "$root\LICENSE-APACHE", "$root\NOTICE", "$root\README.md" $stage
# The fonts' licence, where NOTICE says it is: fonts\ibm-plex-sans\OFL.txt, fonts\ibm-plex-mono\OFL.txt and fonts\inter\OFL.txt.
$licences = 'fonts\ibm-plex-sans\OFL.txt', 'fonts\ibm-plex-mono\OFL.txt', 'fonts\inter\OFL.txt'
foreach ($licence in $licences) {
  New-Item -ItemType Directory (Split-Path (Join-Path $stage $licence)) -Force | Out-Null
  Copy-Item (Join-Path $root "assets\$licence") (Join-Path $stage $licence)
}
Compress-Archive -Path $stage -DestinationPath $zip

# What a user gets: the zip opened in a folder of its own, and the programs in it run from there.
$opened = Join-Path $work 'portable-opened'
Remove-Item $opened -Recurse -Force -ErrorAction SilentlyContinue
Expand-Archive $zip -DestinationPath $opened
$inside = Join-Path $opened $name
foreach ($file in @('bimcraft.exe', 'bimcraft-cli.exe', 'LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE', 'README.md') + $licences) {
  if (-not (Test-Path (Join-Path $inside $file))) { throw "expected $file in $name.zip" }
}
$said = & "$inside\bimcraft-cli.exe" --version
if ($said -ne "bimcraft-cli $Version") { throw "expected 'bimcraft-cli $Version' from the unzipped CLI, got '$said'" }
# The window's program has no console, so what it prints goes nowhere unless it is given a file to print to: its exit code says it ran,
# and what it printed, when it printed anything, must be exactly the line an update looks for (`version_line` in crates/update).
$printed = Join-Path $work 'portable-version.txt'
# A window that opened for the flag would wait for ever, so it is given a minute and then killed.
$app = Start-Process "$inside\bimcraft.exe" -ArgumentList '--version' -PassThru -RedirectStandardOutput $printed
$null = $app.Handle  # without the handle held, a process that has exited can report no ExitCode
if (-not $app.WaitForExit(60000)) {
  $app.Kill()
  throw 'the unzipped bimcraft.exe --version did not exit in 60 seconds, so it was killed (did it open a window?)'
}
if ($app.ExitCode -ne 0) { throw "the unzipped bimcraft.exe --version exited with $($app.ExitCode)" }
$line = ([string](Get-Content $printed -Raw)).Trim()
if ($line -eq '') {
  # ponytail: a program with no console may have nowhere to print even to a file; the update on Windows does not read this line (it
  # hands over with --finish-update), so this is a warning, and the AppImage and macOS checks are the ones that hold the line.
  $note = 'the unzipped bimcraft.exe --version printed nothing to its output file, so its version line was not checked'
  if ($env:GITHUB_ACTIONS) { Write-Host "::warning::$note" } else { Write-Warning $note }
} elseif ($line -ne "bimcraft $Version") {
  throw "expected 'bimcraft $Version' from the unzipped bimcraft.exe, got '$line'"
}
Remove-Item $opened -Recurse -Force
Write-Host "ok: $name.zip runs from a folder it was unzipped into"

if ($env:GITHUB_ENV) { Add-Content -Path $env:GITHUB_ENV -Value "PORTABLE=$name.zip" }
