//! A double click on an element in Modify edits it, as Revit's does: the same as the button its contextual tab has for it, in a
//! plan and the 3D view, and in a section or an elevation where it can be edited there. A group opens in Edit Group, an element
//! drawn as a sketch opens the sketch, a wall its profile, and a family's instance the family. What a double click opened before
//! (a view by its mark, a note, a dimension's text, a keynote) is taken earlier, where each view reads its clicks. The user may turn
//! it off, or for one kind ([`Edits`], Settings > Mouse and Trackpad).

use bimcraft_core::model::{Element, Id};
use serde_json::{Value, json};

use crate::lang::t;
use crate::sketch::Of;
use crate::{BimApp, Sheet, Status, Tool};

/// What a double click on an element edits, the user's choice: nothing with `on` off, and nothing for a kind left out. The kinds
/// keep their choice while it is off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edits {
    pub on: bool,
    pub groups: bool,
    /// What is drawn as a sketch: a boundary, a profile, a path.
    pub sketches: bool,
    pub families: bool,
}

impl Default for Edits {
    fn default() -> Self {
        Edits { on: true, groups: true, sketches: true, families: true }
    }
}

impl Edits {
    pub fn to_json(self) -> Value {
        json!({"on": self.on, "groups": self.groups, "sketches": self.sketches, "families": self.families})
    }

    /// As the settings file keeps it; `base`'s for what it doesn't say.
    pub fn from_json(v: &Value, base: Edits) -> Edits {
        let read = |key: &str, base: bool| v[key].as_bool().unwrap_or(base);
        Edits {
            on: read("on", base.on),
            groups: read("groups", base.groups),
            sketches: read("sketches", base.sketches),
            families: read("families", base.families),
        }
    }

    fn allows(self, opens: &Opens) -> bool {
        self.on
            && match opens {
                Opens::Group => self.groups,
                Opens::Family(_) => self.families,
                _ => self.sketches,
            }
    }
}

/// What a double click on the element selected opens.
#[derive(Clone, Debug, PartialEq)]
enum Opens {
    Group,
    Boundary,
    RoofProfile,
    WallProfile(Id),
    RailingPath(Id),
    HedgeLine(Id),
    RampSketch(Id),
    DormerCut(Id),
    Family(String),
}

impl BimApp {
    /// Whether what is picked is a part of the element selected, which has no sketch of its own: a wall's sweep or reveal, a roof's
    /// fascia or gutter, a curtain wall's panel or mullion, a framing member, a railing's post, a toposolid's contour labels.
    fn part_picked(&self) -> bool {
        self.parts_lit_alone().iter().any(Option::is_some)
            || self.curtain_part.is_some()
            || self.framing_member.is_some()
            || self.railing_part.is_some()
            || self.site.label_picked.is_some()
    }

    /// What a double click opens for the one element selected; none for what has no sketch, no family and no members to edit (a
    /// level, a grid, a duct), nor for a part picked of it ([`Self::part_picked`]).
    fn double_click_opens(&self) -> Option<Opens> {
        let &[id] = self.selection.as_slice() else { return None };
        if self.tool != Tool::Modify || self.sketch.is_some() || self.group_pick().is_some() || self.railing_hosts.is_some() {
            return None;
        }
        if self.part_picked() {
            return None;
        }
        if !self.groups_selected().is_empty() {
            return self.editing_group().is_none().then_some(Opens::Group);
        }
        if self.roof_profile_selected().is_some() {
            return Some(Opens::RoofProfile);
        }
        let m = &self.session.model;
        if self.boundary_selected() {
            // A filled region of a section or a drafting view has no other view to be sketched in.
            let region = matches!(m.elements.get(id), Some(Element::FilledRegion(_)));
            return (!region || !matches!(self.sheet, Sheet::Section(_) | Sheet::Drafting(_))).then_some(Opens::Boundary);
        }
        match m.elements.get(id)? {
            Element::Wall(_) => crate::profile::profile_editable(m, id).then_some(Opens::WallProfile(id)),
            Element::Railing(_) => Some(Opens::RailingPath(id)),
            Element::Hedge(_) => Some(Opens::HedgeLine(id)),
            Element::Ramp(r) => (!r.sketch.is_empty()).then_some(Opens::RampSketch(id)),
            Element::DormerCut(_) => Some(Opens::DormerCut(id)),
            // A tag is read and moved where it stands; its family opens from the ribbon.
            Element::Tag(_) => None,
            _ => self.family_in_hand().map(Opens::Family),
        }
    }

    /// A double click in Modify has just picked the selection: what it opens, opened. A floor or a ceiling that follows a room
    /// has the room's outline, and says so.
    pub(crate) fn open_double_clicked(&mut self) {
        let opens = self.double_click_opens().filter(|o| self.double_click.allows(o));
        // A section or an elevation draws the sketch of a wall's face alone, and an extrusion roof's opens the 3D view for itself.
        let flat = matches!(
            opens,
            Some(Opens::Boundary | Opens::RailingPath(_) | Opens::HedgeLine(_) | Opens::RampSketch(_) | Opens::DormerCut(_))
        );
        if flat && matches!(self.sheet, Sheet::Section(_) | Sheet::Drafting(_)) {
            let text = t("Its sketch is drawn in a plan or the 3D view: open one to edit it").to_string();
            self.status = Status { text, error: false, folders: Vec::new() };
            return;
        }
        match opens {
            Some(Opens::Group) => self.edit_group(),
            Some(Opens::Boundary) if self.follows_a_room(&self.selection) => {
                let text = t("Its outline is its room's: disconnect it in Properties to sketch it").to_string();
                self.status = Status { text, error: false, folders: Vec::new() };
            }
            Some(Opens::Boundary) => self.edit_boundary(),
            Some(Opens::RoofProfile) => self.edit_roof_profile(),
            Some(Opens::WallProfile(id)) => self.edit_profile(id),
            Some(Opens::RailingPath(id)) => self.edit_railing_path(id),
            Some(Opens::HedgeLine(id)) => self.edit_hedge_line(id),
            Some(Opens::RampSketch(id)) => {
                if let Some(Element::Ramp(r)) = self.session.model.elements.get(id) {
                    let lines = r.sketch.clone();
                    self.start_sketch(Of::RampEdit(id), lines);
                }
            }
            Some(Opens::DormerCut(id)) => self.edit_dormer_cut(id),
            Some(Opens::Family(name)) => self.edit_family(&name),
            None => {}
        }
    }
}
