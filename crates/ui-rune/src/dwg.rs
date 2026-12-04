//! DWG drawings in the window: the reader and the writer a session is given, from `bimcraft-dwg` behind the `dwg` feature, as `apps/bimcraft`
//! hands them (`dwg_reader`, `dwg_writer`). `bimcraft-dwg` reads a drawing in a child of this very program (`current_exe`, started with
//! `--dwg-to-dxf FILE`), because the decoder can't be interrupted and a hostile file may make it allocate past memory. So `main` asks
//! [`child`] first thing: a program started that way answers and exits, and opens no window. A build without the feature hands the session
//! none, and `import_cad` says to save the drawing as DXF.

use std::process::ExitCode;

use bimcraft_core::engine::Session;

/// Hands `session` the DWG reader of `bimcraft-dwg` (which `import_cad` and a linked drawing read a DWG with) and registers its writer
/// (an export to DWG, which the core lists as planned until then).
#[cfg(feature = "dwg")]
pub fn attach(session: &mut Session) {
    session.dwg = bimcraft_dwg::reader();
    if let Some(writer) = bimcraft_dwg::writer() {
        session.exports.register(writer);
    }
}

#[cfg(not(feature = "dwg"))]
pub fn attach(_: &mut Session) {}

/// What this program does when it is started as the child that reads (or writes) one DWG for a window: the answer of `bimcraft-dwg`'s
/// `child_main`, with no window of its own. None when it is started any other way, and the program goes on as itself. The arguments are read
/// lossily: a file argument that is not UTF-8 is a file's to open, and never a reason to stop.
#[cfg(feature = "dwg")]
pub fn child() -> Option<ExitCode> {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    bimcraft_dwg::child_main(&args)
}

#[cfg(not(feature = "dwg"))]
pub fn child() -> Option<ExitCode> {
    None
}

#[cfg(test)]
mod tests;
