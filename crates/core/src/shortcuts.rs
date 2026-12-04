//! The desktop's shortcuts, Revit's two letters and the chords beside them, as data any front end matches what is typed against. They
//! were the window's own code once (the removed egui front end's `SHORTCUTS`, `EXTRA_SEQUENCES` and `DEFAULT_CHORDS`, and the MEP
//! fixtures' letters); the table is here so a front end holds none of its own, and the desktop's tests run every code and chord of it
//! (`crates/ui-rune/src/app/keys/tests.rs`).
//!
//! A sequence is two typed letters or digits, in any case. What one *does* is the front end's: this table says only which action it
//! names, either a core command (by id: a tool, a form, an immediate command) or one of the desktop's own, by its English label
//! (`Zoom to Fit`, `3D View`, `Snap to Endpoints`). The commands' own aliases (`CR` for Section) are in `commands::ALL`; [`table`] is
//! them and the lists below together.

use std::sync::OnceLock;

use bimcraft_i18n::ui_msg;

use crate::commands::ALL;

/// The desktop's own two-letter shortcuts and what they are called. A label that is a command's label is that command.
pub const DESKTOP: &[(&str, &str)] = &[
    ("3D", ui_msg!("3D View")),
    ("MD", ui_msg!("Modify")),
    ("SB", ui_msg!("Floor: Structural")),
    ("RF", ui_msg!("Reinforce")),
    ("MM", ui_msg!("Mirror Pick Axis")),
    ("DM", ui_msg!("Mirror Draw Axis")),
    ("AL", ui_msg!("Align")),
    ("OF", ui_msg!("Offset")),
    ("DW", ui_msg!("Demolish")),
    ("ZF", ui_msg!("Zoom to Fit")),
    ("ZE", ui_msg!("Zoom to Fit")),
    ("ZA", ui_msg!("Zoom to Fit")),
    ("TL", ui_msg!("Thin Lines")),
    ("CS", ui_msg!("Create Similar")),
    ("PP", ui_msg!("Properties")),
    ("VP", ui_msg!("Properties")),
    ("NP", ui_msg!("Project Browser")),
    ("SA", ui_msg!("Select All Instances")),
    ("AG", ui_msg!("Alignment Guides")),
    ("OG", ui_msg!("Orthogonal Guides")),
    ("SE", ui_msg!("Snap to Endpoints")),
    ("SM", ui_msg!("Snap to Midpoints")),
    ("SI", ui_msg!("Snap to Intersections")),
    ("SC", ui_msg!("Snap to Centres")),
    ("SP", ui_msg!("Snap to Perpendiculars")),
    ("SQ", ui_msg!("Snap to Quadrants")),
    ("ST", ui_msg!("Snap to Tangents")),
    ("SN", ui_msg!("Snap to Nearest")),
    ("SO", ui_msg!("Snaps Off")),
    ("SS", ui_msg!("Turn Snap Override Off")),
    ("VV", ui_msg!("Visibility/Graphics")),
    ("VG", ui_msg!("Visibility/Graphics")),
    ("EH", ui_msg!("Hide Element")),
    ("VH", ui_msg!("Hide Category")),
    ("HH", ui_msg!("Temporary Hide Element")),
    ("HC", ui_msg!("Temporary Hide Category")),
    ("HI", ui_msg!("Temporary Isolate Element")),
    ("IC", ui_msg!("Temporary Isolate Category")),
    ("HR", ui_msg!("Reset Temporary Hide/Isolate")),
    ("RH", ui_msg!("Reveal Hidden Elements")),
    ("EU", ui_msg!("Unhide Elements")),
    ("UE", ui_msg!("Unhide Elements")),
    ("VU", ui_msg!("Unhide Category")),
    ("EO", ui_msg!("Override Graphics by Element")),
    ("FT", ui_msg!("Filters")),
    ("VT", ui_msg!("View Templates")),
    ("PH", ui_msg!("Phasing")),
    ("DO", ui_msg!("Design Options")),
    ("WF", ui_msg!("Wireframe")),
    ("HL", ui_msg!("Hidden Line")),
    ("SD", ui_msg!("Shaded")),
    ("KS", ui_msg!("Keyboard Shortcuts")),
    // Revit has none for Manage > Location; BIMCraft's window of it.
    ("LO", ui_msg!("Location")),
    ("AI", ui_msg!("Assistant")),
    ("CW", ui_msg!("Co-Work")),
    ("BX", ui_msg!("Section Box")),
    ("GD", ui_msg!("Graphic Display Options")),
    // Revit's fly has none; the 3D view's fly mode.
    ("FY", ui_msg!("Fly Mode")),
    // Revit has none for its title blocks; no command or tool takes TB.
    ("TB", ui_msg!("Title Blocks")),
    // Revit has no building codes, and none of these for its stairs; letters it doesn't use.
    ("BC", ui_msg!("Building Codes")),
    ("CK", ui_msg!("Code Check")),
    ("TS", ui_msg!("Convert to Sketch")),
    ("SY", ui_msg!("Separate Storeys")),
    // Revit has no PyAddins: letters free in both, Reload as Load Scripts and Stop as eXit Script.
    ("PY", ui_msg!("Player")),
    ("RS", ui_msg!("Run Script")),
    ("LS", ui_msg!("Reload")),
    ("NS", ui_msg!("New Script")),
    ("XS", ui_msg!("Stop")),
    // Revit has no Classification Manager; CI is free there and here.
    ("CI", ui_msg!("Classification Manager")),
    // Revit has no Underlay Settings of this kind (its Underlay is a plan's range of levels); UD is free there and here.
    ("UD", ui_msg!("Underlay Settings")),
];

/// Two-letter bindings the Revit-style table does not have but the command catalog names.
pub const EXTRA: &[(&str, &str)] = &[
    ("DU", ui_msg!("Duct")),
    ("FI", ui_msg!("Isolated Footing")),
    ("FW", ui_msg!("Wall Footing")),
    ("BM", ui_msg!("Beam")),
    ("PI", ui_msg!("Pipe")),
    ("CN", ui_msg!("Conduit")),
    ("CT", ui_msg!("Cable Tray")),
    ("DC", ui_msg!("Down Conductor")),
    ("GC", ui_msg!("Earthing Conductor")),
    ("CB", ui_msg!("Cabling")),
    ("DL", ui_msg!("Detail Line")),
    ("FR", ui_msg!("Filled Region")),
    ("GP", ui_msg!("Create Group")),
    ("UG", ui_msg!("Ungroup")),
    ("LW", ui_msg!("Linework")),
    ("PT", ui_msg!("Paint")),
    ("PJ", ui_msg!("Join into Polyline")),
    ("EX", ui_msg!("Explode Polyline")),
    ("DE", ui_msg!("Delete")),
    ("UN", ui_msg!("Project Units")),
    ("GD", ui_msg!("Graphic Display Options")),
    ("PU", ui_msg!("Purge Unused")),
    ("LK", ui_msg!("Link Model")),
    ("DP", ui_msg!("Duplicate View")),
    ("CR", ui_msg!("Section")),
    ("TG", ui_msg!("Tag by Category")),
    ("MA", ui_msg!("Match Properties")),
];

/// The MEP fixtures' letters, and what each places.
pub const FIXTURES: &[(&str, &str)] = &[
    ("PX", ui_msg!("Plumbing Fixture")),
    ("PF", ui_msg!("Pipe Fitting")),
    ("PA", ui_msg!("Pipe Accessory")),
    ("EE", ui_msg!("Electrical Equipment")),
    ("DV", ui_msg!("Device")),
    ("LF", ui_msg!("Lighting Fixture")),
    ("AT", ui_msg!("Air Terminal")),
    ("EG", ui_msg!("Earthing Electrode")),
    ("IB", ui_msg!("Inspection Box")),
    ("DT", ui_msg!("Data Outlet")),
    ("VO", ui_msg!("Voice Outlet")),
    ("RK", ui_msg!("Rack")),
    ("PB", ui_msg!("Patch Panel")),
];

/// The chords the BIMCraft profile starts with, by the action each runs. Ctrl is the platform's primary modifier (Cmd on a Mac).
pub const CHORDS: &[(&str, &[&str])] = &[
    ("cmd.save", &["Ctrl+S"]),
    ("ui.file.save_as", &["Ctrl+Shift+S"]),
    ("cmd.open", &["Ctrl+O"]),
    ("cmd.new", &["Ctrl+N"]),
    ("ui.find", &["Ctrl+K"]),
    ("ui.settings", &["Ctrl+,"]),
    ("ui.settings.shortcuts", &["Ctrl+Shift+K"]),
    ("ui.palette.properties", &["Ctrl+1"]),
    ("ui.palette.browser", &["Ctrl+2"]),
    ("ui.file.export_pdf", &["Ctrl+P"]),
    ("ui.view.home", &["Ctrl+D"]),
    ("cmd.undo", &["Ctrl+Z"]),
    ("cmd.redo", &["Ctrl+Shift+Z", "Ctrl+Y"]),
    ("cmd.delete", &["Delete"]),
    ("cmd.copy", &["Ctrl+Shift+D"]),
    ("cmd.rotate", &["Ctrl+R"]),
    ("cmd.mirror", &["Ctrl+M"]),
    ("ui.tool.mirror_draw", &["Ctrl+Shift+M"]),
    ("cmd.offset", &["Ctrl+Shift+O"]),
    ("cmd.corner", &["Ctrl+T"]),
    ("cmd.split", &["Ctrl+Shift+T"]),
    ("cmd.align", &["Ctrl+Shift+A"]),
    ("ui.view.zoom_fit", &["Ctrl+0"]),
    ("ui.view.3d", &["F3"]),
    ("ui.view.plan", &["F2"]),
    ("ui.view.alignment_guides", &["F8"]),
];

/// What a shortcut names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A core command, by id (`wall`, `undo`): a tool, a form or an immediate command, as the front end has it.
    Command(&'static str),
    /// One of the desktop's own actions, by its English label.
    Desktop(&'static str),
}

/// Appends `code` for `target` unless an earlier claimant has it: the order of [`table`] is the precedence.
fn claim(out: &mut Vec<(&'static str, Target)>, code: &'static str, target: Target) {
    if !out.iter().any(|(c, _)| c.eq_ignore_ascii_case(code)) {
        out.push((code, target));
    }
}

/// Labels the desktop does itself though a command has them: `modify` edits fields by id and `select_instances` reads ids, where
/// `Modify` puts the tool down and `Select All Instances` selects by the selection's category and type.
const OWN: &[&str] = &["Modify", "Select All Instances"];

fn built() -> Vec<(&'static str, Target)> {
    let lists: [&[(&'static str, &'static str)]; 3] = [DESKTOP, EXTRA, FIXTURES];
    let mut out = Vec::new();
    // A command's own aliases first, each command followed by the codes the lists give its label, in the order of the command table.
    for c in ALL {
        for &alias in c.aliases {
            claim(&mut out, alias, Target::Command(c.id));
        }
        for list in lists {
            for &(code, label) in list {
                if label == c.label && !OWN.contains(&label) {
                    claim(&mut out, code, Target::Command(c.id));
                }
            }
        }
    }
    // Then the desktop's own actions, which no command has the label of.
    for list in lists {
        for &(code, label) in list {
            claim(&mut out, code, Target::Desktop(label));
        }
    }
    out
}

/// Every two-letter shortcut and what it names: a code once, claimed by the first of the commands' aliases (in the command table's
/// order), the codes of a command's label, and then the desktop's own lists.
pub fn table() -> &'static [(&'static str, Target)] {
    static TABLE: OnceLock<Vec<(&'static str, Target)>> = OnceLock::new();
    TABLE.get_or_init(built)
}

/// What `typed` names, in any case: none for a code that is not a shortcut.
pub fn target(typed: &str) -> Option<Target> {
    table().iter().find(|(code, _)| code.eq_ignore_ascii_case(typed)).map(|(_, target)| *target)
}

/// Whether some shortcut starts with `typed` and is longer, so the next letter may still come. Nothing typed begins nothing.
pub fn begins(typed: &str) -> bool {
    !typed.is_empty() && table().iter().any(|(code, _)| code.len() > typed.len() && code[..typed.len()].eq_ignore_ascii_case(typed))
}

/// The action a chord names (`Ctrl+Z`, `F3`, `Delete`), as an action id: `cmd.<command id>` or `ui.<area>.<action>`. A chord is
/// written as the shortcuts dialog writes it: modifiers in the order Ctrl, Shift, Alt, then the key.
pub fn chord(written: &str) -> Option<&'static str> {
    CHORDS.iter().find(|(_, keys)| keys.iter().any(|k| k.eq_ignore_ascii_case(written))).map(|(action, _)| *action)
}

#[cfg(test)]
mod tests;
