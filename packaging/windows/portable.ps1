# The portable build: bimcraft.exe, bimcraft-cli.exe, the licences and the readme in one zip, to unzip anywhere and run, for a PC
# whose user can't install software. Then it unzips the zip somewhere else and runs what is in it, as a user would.
#
#   packaging\windows\portable.ps1 -Version 1.0.0-pre.1 -BinDir target\x86_64-pc-windows-msvc\release
#   packaging\windows\portable.ps1 -Version 1.0.0-pre.1 -Architecture arm64 -BinDir target\aarch64-pc-windows-msvc\release
#
# The zip is bimcraft-<version>-windows-<architecture>-portable.zip in the current folder (its name goes to PORTABLE in $GITHUB_ENV, in
# Actions). It isn't one of the files the updater looks for (`Target::asset_name`). Its settings still go to %APPDATA%\BIMCraft,
# which needs no rights, and the updater only replaces the installer's copy in Program Files, so a portable copy is told of a
# newer version with a Download button.
param(
  [Parameter(Mandatory)][string]$Version,
  [Parameter(Mandatory)][string]$BinDir,
  [ValidateSet('x64', 'arm64')][string]$Architecture = 'x64'
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$bin = (Resolve-Path $BinDir).Path
$name = "bimcraft-$Version-windows-$Architecture-portable"
$destination = Join-Path (Get-Location) "$name.zip"
$machine = if ($Architecture -eq 'arm64') { 0xAA64 } else { 0x8664 }

function Check-Machine([string]$File, [int]$Machine) {
  $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($File))
  try {
    $stream = $reader.BaseStream
    if ($stream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5A4D) { throw "$File is not a PE executable" }
    $stream.Position = 0x3C
    $offset = $reader.ReadUInt32()
    if ($offset -gt $stream.Length - 6) { throw "$File has an invalid PE header offset" }
    $stream.Position = $offset
    if ($reader.ReadUInt32() -ne 0x4550) { throw "$File has an invalid PE signature" }
    $actual = $reader.ReadUInt16()
    if ($actual -ne $Machine) {
      throw ('{0} has PE machine 0x{1:X4}, expected 0x{2:X4}' -f $File, $actual, $Machine)
    }
  } finally {
    $reader.Dispose()
  }
}

foreach ($exe in 'bimcraft.exe', 'bimcraft-cli.exe') { Check-Machine (Join-Path $bin $exe) $machine }

$tempPath = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$tempRoot = (Resolve-Path -LiteralPath $tempPath).Path
$work = Join-Path $tempRoot ('bimcraft-portable-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
  $stage = Join-Path $work $name
  $zip = Join-Path $work "$name.zip"
  New-Item -ItemType Directory -Path $stage | Out-Null
  Copy-Item "$bin\bimcraft.exe", "$bin\bimcraft-cli.exe", "$root\LICENSE-MIT", "$root\LICENSE-APACHE", "$root\NOTICE", "$root\README.md" $stage
  # The fonts' licence, where NOTICE says it is: fonts\ibm-plex-sans\OFL.txt and fonts\ibm-plex-mono\OFL.txt.
  $licences = 'fonts\ibm-plex-sans\OFL.txt', 'fonts\ibm-plex-mono\OFL.txt'
  foreach ($licence in $licences) {
    New-Item -ItemType Directory (Split-Path (Join-Path $stage $licence)) -Force | Out-Null
    Copy-Item (Join-Path $root "assets\$licence") (Join-Path $stage $licence)
  }
  # The family library, beside the executable, where it looks for it.
  New-Item -ItemType Directory (Join-Path $stage 'library') | Out-Null
  Copy-Item (Join-Path $root 'library\families') (Join-Path $stage 'library') -Recurse
  Compress-Archive -Path $stage -DestinationPath $zip

  # What a user gets: the zip opened in a folder of its own, and the programs in it run from there.
  $opened = Join-Path $work 'opened'
  Expand-Archive -LiteralPath $zip -DestinationPath $opened
  $inside = Join-Path $opened $name
  foreach ($file in @('bimcraft.exe', 'bimcraft-cli.exe', 'LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE', 'README.md') + $licences) {
    if (-not (Test-Path (Join-Path $inside $file))) { throw "expected $file in $name.zip" }
  }
  if (-not (Get-ChildItem (Join-Path $inside 'library\families') -Recurse -Filter *.bimf -ErrorAction SilentlyContinue)) { throw "expected the family library in $name.zip" }
  $cli = Join-Path $inside 'bimcraft-cli.exe'
  $said = & $cli --version
  if ($LASTEXITCODE -ne 0 -or $said -ne "bimcraft-cli $Version") { throw "expected 'bimcraft-cli $Version' from the unzipped CLI, got '$said'" }
  $app = Start-Process (Join-Path $inside 'bimcraft.exe') -ArgumentList '--version' -WindowStyle Hidden -Wait -PassThru
  if ($app.ExitCode -ne 0) { throw "the unzipped bimcraft.exe --version exited with $($app.ExitCode)" }

  $sample = Join-Path $work 'smoke.bimc'
  & $cli run --sample --save $sample | Out-Null
  if ($LASTEXITCODE -ne 0) { throw 'the unzipped CLI could not save the sample project' }
  $info = & $cli info $sample
  if ($LASTEXITCODE -ne 0) { throw 'the unzipped CLI could not reopen the sample project' }
  if ((($info -join "`n") | ConvertFrom-Json).counts.wall -lt 1) { throw 'the reopened sample has no walls' }

  Move-Item -LiteralPath $zip -Destination $destination -Force
  Write-Host "ok: $name.zip runs and reopens the sample project after extraction"
  if ($env:GITHUB_ENV) { Add-Content -Path $env:GITHUB_ENV -Value "PORTABLE=$name.zip" }
} finally {
  $resolvedWork = (Resolve-Path -LiteralPath $work).Path
  if (-not $resolvedWork.StartsWith($tempRoot.TrimEnd('\') + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw "unexpected portable staging path: $resolvedWork"
  }
  # Windows can briefly retain a handle on an executable that just ran.
  for ($attempt = 1; $attempt -le 5; $attempt++) {
    try {
      Remove-Item -LiteralPath $resolvedWork -Recurse -Force
      break
    } catch [IO.IOException], [UnauthorizedAccessException] {
      if ($attempt -eq 5) {
        Write-Warning "Could not remove temporary package files at $resolvedWork`: $_"
        break
      }
      Start-Sleep -Seconds 1
    }
  }
}
