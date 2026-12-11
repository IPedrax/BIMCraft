//! Revit's Work Plane dialog (egui's `work_plane.rs`), for a form's (Edit Work Plane: the form moves with the plane, `edit_work_plane` on
//! the draft, one step) and for the document's own (Work Plane > Set: kept in `Dialogs::work_plane` for the tools of the later slices to
//! draw on). Current Work Plane names it; Specify a new Work Plane lists the family's planes by name, as the core names them. Not here
//! yet: Pick a plane and Pick a line (a click in a view, slice 6), Show (a tint in a view), Go To View (the view's work plane needs the
//! views of the later slices) and the work plane of a form being sketched (slice 8).

use bimcraft_core::family::{PlaneRef, Planes};
use bimcraft_core::ids::Guid;
use rune::TextEdit;
use serde_json::json;

use super::MAX_REFUSAL;
use crate::discipline::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::family::FamilyDoc;
use crate::family::select::Picked;
use crate::forms::cut;
use crate::lang::t;

pub struct WorkPlane {
    /// The form it is of (its GUID), none for the document's.
    form: Option<Guid>,
    family: String,
    listed: Vec<(PlaneRef, String)>,
    current: PlaneRef,
    chosen: PlaneRef,
    error: Option<String>,
}

impl WorkPlane {
    /// Opened on the form selected alone (Edit Work Plane), else on the document's own work plane.
    pub fn open(doc: &FamilyDoc) -> Result<WorkPlane, String> {
        let family = doc.family().ok_or_else(|| t("The document has no family.").to_string())?;
        let form = match doc.selection.only() {
            Some(Picked::Form(i)) => family.forms.get(i).map(|f| (f.guid, f.host)),
            _ => None,
        };
        let current = form.map_or(doc.dialogs.work_plane, |(_, host)| host);
        let listed = Planes { planes: &family.planes, lines: &family.lines }.listed();
        Ok(WorkPlane { form: form.map(|(g, _)| g), family: doc.name(), listed, current, chosen: current, error: None })
    }

    /// The name the dialog gives plane `r`: a plane of the family's own with no name is a Reference Plane.
    fn label(&self, r: PlaneRef) -> String {
        let found = self.listed.iter().find(|(p, _)| *p == r).map(|(_, l)| t(l).to_string());
        found.unwrap_or_else(|| t("Reference Plane").to_string())
    }
}

impl Discipline for WorkPlane {
    fn title(&self) -> String {
        t(if self.form.is_some() { "Edit Work Plane" } else { "Work Plane" }).to_string()
    }

    fn width(&self) -> f32 {
        460.0
    }

    fn sections(&self) -> Vec<Section> {
        let now = vec![vec![Cell::text(t("Name:"), 80.0), Cell::head(self.label(self.current), 340.0)]];
        let next = vec![vec![Cell::text(t("Name"), 80.0), Cell::Pick { pick: 0, width: 300.0 }]];
        vec![Section::new(t("Current Work Plane"), now), Section::new(t("Specify a new Work Plane"), next)]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        (pick == 0).then(|| Choice {
            name: t("Work Plane").to_string(),
            options: self.listed.iter().map(|(_, l)| t(l).to_string()).collect(),
            current: self.listed.iter().position(|(p, _)| *p == self.chosen),
        })
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        if let (0, Some((plane, _))) = (pick, self.listed.get(option)) {
            self.chosen = *plane;
        }
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        self.error = None;
        match action {
            "ok" => {
                if self.chosen == self.current {
                    return Outcome::Close;
                }
                let made = match self.form {
                    // The form moves with the plane (it keeps its profile in the new plane's axes).
                    Some(guid) => host.execute("edit_work_plane", &json!({"family": self.family, "form": guid, "host": self.chosen})),
                    None => host.execute("work_plane", &json!({"plane": self.chosen})),
                };
                match made {
                    Ok(_) => return Outcome::Close,
                    Err(why) => self.error = Some(cut(&why, MAX_REFUSAL)),
                }
            }
            "cancel" | "escape" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("cancel", t("Cancel"), false), Foot::new("ok", t("OK"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
