//! `bimcraft-rune`: BIMCraft's desktop window drawn by Rune. `--snap out.png`, `--tree out.json` and `--script` are Rune's own
//! flags for looking at it without a screen (docs/areas/looking-at-results.md).

fn main() -> std::process::ExitCode {
    // Started as the child that reads one DWG for a window (`bimcraft-dwg`): no window of its own.
    if let Some(code) = bimcraft_ui_rune::dwg::child() {
        return code;
    }
    bimcraft_ui_rune::run();
    std::process::ExitCode::SUCCESS
}
