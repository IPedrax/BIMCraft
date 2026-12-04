#!/usr/bin/env bash
# The desktop app's measurement (docs/areas/rune-ui.md), twice over, one run after another on the same machine (a shared runner varies,
# so a single run proves little). usage: ci/measure-all.sh BINS RESULTS   (DISPLAY: an X server)
set -euo pipefail

bins=$1
out=$2
rune="$bins/bimcraft/bimcraft"
mkdir -p "$out"

# A run that fails to find its window, or whose window goes while it is being moved, is tried again, up to three times.
try() {
    for attempt in 1 2 3; do
        "$@" && return 0
        echo "attempt $attempt failed: $*" >&2
        sleep 3
    done
    return 0
}

tower="$bins/tower-project/tower.bimc"
# Seconds a big project gets to open (the workflow's `settle` input; 45 for the three storeys).
settle="${TOWER_SETTLE:-45}"

for round in 1 2; do
    try ci/measure-ui.sh "rune-gpu-$round" "$out" -- "$rune"
    try env RUNE_CPU_FIRST=only ci/measure-ui.sh "rune-cpu-$round" "$out" -- "$rune"
    # `--software` (CpuFirst::Only through the App's builder, no variable): it should cost what the variable's leg above costs.
    try ci/measure-ui.sh "rune-software-$round" "$out" -- "$rune" --software
    try env BIMCRAFT_RUNE_PLAN=pixels ci/measure-ui.sh "rune-gpu-pixels-$round" "$out" -- "$rune"
    try env BIMCRAFT_RUNE_PLAN=pixels RUNE_CPU_FIRST=only ci/measure-ui.sh "rune-cpu-pixels-$round" "$out" -- "$rune"
    # Rev's profile: a ribbon (a tab, its tools and the Modify group) across the top besides the top bar, the browser and Properties.
    try env RUNE_CPU_FIRST=only ci/measure-ui.sh "rune-cpu-rev-$round" "$out" -- "$rune" --rev
    try env ci/measure-ui.sh "rune-gpu-rev-$round" "$out" -- "$rune" --rev
    # The views other than a plan, each opened as the window starts (BIMCRAFT_RUNE_VIEW), on the CPU renderer: the thread that makes the
    # picture of a section, a sheet or the 3D view counts in the process's CPU time, so a wheel notch or a pan step is what it costs.
    for view in section sheet schedule 3d; do
        try env BIMCRAFT_RUNE_VIEW="$view" RUNE_CPU_FIRST=only ci/measure-ui.sh "rune-cpu-view-$view-$round" "$out" -- "$rune"
    done
    # A big project, a three-storey annotated tower saved by the command line (the plan of a storey: about 100,000 instances), which
    # takes a while to open: a longer settle.
    if [ -f "$tower" ]; then
        try env SETTLE="$settle" RUNE_CPU_FIRST=only ci/measure-ui.sh "rune-cpu-tower-$round" "$out" -- "$rune" "$tower"
        try env SETTLE="$settle" ci/measure-ui.sh "rune-gpu-tower-$round" "$out" -- "$rune" "$tower"
    fi
done
