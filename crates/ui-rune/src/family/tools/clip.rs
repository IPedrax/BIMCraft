//! The Clipboard panel of a family document (slice 6, egui's `editor/clipboard.rs` without the sketch's half): Copy to Clipboard (Ctrl+C),
//! Cut to Clipboard (Ctrl+X) and Paste (Ctrl+V). What is copied, kept and refused is the core's (`family::clipboard`): the copies are held as
//! a family of their own with new GUIDs at each paste, the constraints among them kept and those to what was left behind dropped. This is
//! the part with no window: what a copy holds (`Held`), its text on the system clipboard, what a paste would put (`preview`) and where the
//! middle of the copies is in a view (`centre`), which a paste following the pointer is put by.

use std::collections::BTreeMap;

use bimcraft_core::family::clipboard::{self as core_clip, Clip, Copied, Source};
use bimcraft_core::family::views::{Staged, Which, form_corners};
use bimcraft_core::family::{Family, Val};
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Guid;

use super::edit::{copy_said, copying_of};
use crate::family::select::Picked;
use crate::lang::t;

/// What the clipboard holds: the family it was copied in, the GUID of the copy (which its text on the system clipboard carries, so this
/// window knows its own copy), and the copy.
#[derive(Clone, Debug)]
pub struct Held {
    pub family: String,
    pub copy: Guid,
    pub clip: Clip,
}

impl Held {
    /// Its text on the system clipboard.
    pub fn text(&self) -> Result<String, String> {
        core_clip::text(&Source { family: self.family.clone(), copy: self.copy }, Copied::Elements(&self.clip))
    }
}

/// A paste following the pointer in a plan or an elevation: what it pastes.
#[derive(Clone, Debug)]
pub struct Pasting {
    pub clip: Clip,
}

/// What `items` come to as a copy for the clipboard, or why they can't be copied.
pub fn take(f: &Family, items: &[Picked]) -> Result<Clip, String> {
    let clip = f.clip(&copying_of(items)).map_err(|r| copy_said(&r, f))?;
    if clip.is_empty() {
        return Err(t("Nothing selected here can be copied.").to_string());
    }
    Ok(clip)
}

/// Why a paste of `held` cannot be made in family `name` now, if it cannot: nothing copied, or copied in another family (a copy names the
/// planes, parameters and nested families of the family it came from, so pasting into another is refused).
pub fn blocked(held: Option<&Held>, name: &str) -> Option<String> {
    let Some(held) = held else { return Some(t("Nothing has been copied to the clipboard.").to_string()) };
    (held.family != name).then(|| {
        crate::lang::tf(
            "The clipboard holds what was copied in {}: paste it there. Pasting from one family into another isn't done yet.",
            &[&held.family],
        )
    })
}

/// Whether `text` from the system clipboard is a family's copy made in another window (not `held`'s): what a paste refuses, naming the
/// family. None when it is this window's own copy, or no family's at all (this window's copy is pasted then).
pub fn foreign(text: &str, held: Option<&Held>) -> Option<String> {
    if bimcraft_core::clipboard::is_clipboard(text) {
        return Some(
            t("The clipboard holds a project's elements: paste them on the project's tab, or copy in the family again.").to_string(),
        );
    }
    if !core_clip::is_family_clipboard(text) {
        return None;
    }
    match core_clip::source(text) {
        Ok(s) if Some(s.copy) == held.map(|h| h.copy) => None,
        Ok(s) => Some(crate::lang::tf(
            "The clipboard holds what was copied in {} in another window: paste it there. Pasting from one family into another isn't done yet.",
            &[&s.family],
        )),
        Err(why) => Some(why),
    }
}

/// The copies a paste would make where they were copied, and the family with them: what its preview is drawn from.
fn preview(f: &Family, clip: &Clip) -> Option<(Family, Vec<Picked>)> {
    let c = f.paste(clip).ok()?;
    let mut g = f.clone();
    let mut items: Vec<Picked> = Vec::new();
    items.extend((0..c.forms.len()).map(|k| Picked::Form(g.forms.len() + k)));
    items.extend(c.planes.iter().map(|x| Picked::Plane(x.guid)));
    items.extend(c.lines.iter().map(|x| Picked::Line(x.guid)));
    g.forms.extend(c.forms);
    g.planes.extend(c.planes);
    g.lines.extend(c.lines);
    g.symbols.extend(c.symbols);
    g.nested_instances.extend(c.nested);
    g.connectors.extend(c.connectors);
    g.dimensions.extend(c.dimensions);
    Some((g, items))
}

/// The box round what a paste would put, in view `which` (the view's mm, lower left and upper right): its forms' corners, its planes' and
/// lines' ends. None where nothing of it is drawn there. The middle of it is what the pointer holds while the paste follows it.
pub fn extent(f: &Family, values: &BTreeMap<String, Val>, clip: &Clip, st: &Staged, which: Which) -> Option<[P2; 2]> {
    let (g, items) = preview(f, clip)?;
    let mut pts: Vec<P2> = Vec::new();
    for p in items {
        match p {
            Picked::Form(i) => pts.extend(form_corners(&g, values, i).into_iter().map(|c| st.to_view(which, c))),
            Picked::Plane(guid) => {
                if let Some(x) = g.planes.iter().find(|x| x.guid == guid) {
                    pts.extend([x.start, x.end].map(|c| st.to_view(which, c)));
                }
            }
            Picked::Line(guid) => {
                if let Some(x) = g.lines.iter().find(|x| x.guid == guid) {
                    pts.extend([x.start, x.end].map(|c| st.to_view(which, c)));
                }
            }
            _ => {}
        }
    }
    let pts: Vec<P2> = pts.into_iter().filter(|p| p.is_finite()).collect();
    let lo = pts.iter().copied().reduce(|a, p| P2(a.0.min(p.0), a.1.min(p.1)))?;
    let hi = pts.iter().copied().reduce(|a, p| P2(a.0.max(p.0), a.1.max(p.1)))?;
    Some([lo, hi])
}

/// The middle of [`extent`].
pub fn centre(f: &Family, values: &BTreeMap<String, Val>, clip: &Clip, st: &Staged, which: Which) -> Option<P2> {
    let [lo, hi] = extent(f, values, clip, st, which)?;
    Some(P2((lo.0 + hi.0) / 2.0, (lo.1 + hi.1) / 2.0))
}
