//! The Truss tool (Structure > Framing > Truss): two clicks in a plan, from bearing to bearing, and the rows of a truss type's
//! Type Properties. Where a truss goes and what it is made of are the core's (`truss.rs`); this only asks and draws.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::truss::{self, Section, Truss, TrussType};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{TextEdit, Ui};
use serde_json::{Value, json};

use crate::lang::{t, tf};
use crate::properties::OriginalLength;
use crate::{BimApp, Status, Tool, typeprops};

/// The groups of a truss type's parameters, in order: how it is laid out, then each section.
pub(crate) const GROUPS: [&str; 4] = ["Construction", msg!("Top Chord"), msg!("Bottom Chord"), msg!("Webs")];
const SECTIONS: [&str; 3] = ["top_chord", "bottom_chord", "web"];

impl BimApp {
    /// How many trusses side by side the Options Bar asks for, or why it can't be read.
    fn truss_plies(&self) -> Result<u32, String> {
        let typed = self.truss_plies.trim();
        let most = truss::MAX_PLIES;
        let n = if typed.is_empty() { Some(1) } else { typed.parse::<u32>().ok() };
        n.filter(|n| (1..=most).contains(n)).ok_or_else(|| tf("Plies: a whole number from 1 to {}, not `{}`", &[&most.to_string(), typed]))
    }

    /// The Options Bar of the Truss tool: how many stand side by side, as a girder's do.
    pub(crate) fn truss_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Plies:"));
        ui.add(TextEdit::singleline(&mut self.truss_plies).desired_width(40.0)).labelled_by(l.id);
    }

    /// The truss a second click at `end` would make, drawn from `start` on the plan of `level`: on the walls, under the roof.
    pub(crate) fn truss_sketch(&self, m: &Model, level: Id, start: P2, end: P2) -> Option<Element> {
        if start.dist(end) < truss::SHORTEST {
            return None;
        }
        let found = truss::place::between(m, m.elements.guid(level)?, start, end);
        let mut made = Truss::plain(found.level, found.start, found.end);
        made.type_name = self.types.get("truss").cloned().or_else(|| m.default_type("truss").map(String::from))?;
        (made.offset, made.attach_top, made.plies) = (found.offset, found.roof, self.truss_plies().unwrap_or(1));
        [made.overhang_start, made.overhang_end] = found.overhangs;
        Some(Element::Truss(made))
    }

    /// A click of the Truss tool: its start, then its end, which makes it. The tool stays on for the next one.
    pub(crate) fn place_truss(&mut self, level: Id, p: P2) {
        let Tool::Truss(start) = self.tool else { return };
        let Some(a) = start else {
            self.tool = Tool::Truss(Some(p));
            return;
        };
        if a.dist(p) <= bimcraft_core::model::TOL {
            return;
        }
        let plies = match self.truss_plies() {
            Ok(n) => n,
            Err(text) => {
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            }
        };
        // On the level of the plan it is drawn in, which shows it whatever roof or wall it is on.
        let params = json!({"start": [a.0, a.1], "end": [p.0, p.1], "level": level, "on_walls": true, "plies": plies});
        let params = self.typed("truss", params);
        let Some(made) = self.run("truss", params) else { return };
        self.tool = Tool::Truss(None);
        let notes: Vec<&str> = made["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let text = match (notes.is_empty(), made["attach_top"].is_null()) {
            (false, _) => tf("Truss: {}", &[&notes.join("; ")]),
            // With no roof over it, it is a plain gable: said, since most are drawn for a roof.
            (true, true) => t("No roof covers this truss, so it is a plain gable. Draw it under a roof to follow the roof's shape.").into(),
            (true, false) => return,
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }
}

/// What a command's reply says of trusses it left other than whole, for the status line.
pub(crate) fn notes(reply: &Value) -> impl Iterator<Item = String> + '_ {
    let said = reply["trusses"].as_array().into_iter().flatten();
    said.filter_map(|x| Some(tf("Truss {}: {}", &[&x["id"].as_u64()?.to_string(), x["note"].as_str()?])))
}

/// One section's rows, as typed: what it is called, its sizes, and its wood.
#[derive(Clone, Debug, PartialEq)]
struct SectionRows {
    size: String,
    width: String,
    depth: String,
    material: String,
    species: String,
    grade: String,
    original: [OriginalLength; 2],
}

impl SectionRows {
    fn new(m: &Model, s: &Section) -> SectionRows {
        SectionRows {
            size: s.size.clone().unwrap_or_default(),
            width: m.field(s.width),
            depth: m.field(s.depth),
            material: s.material.clone(),
            species: s.species.clone().unwrap_or_default(),
            grade: s.grade.clone().unwrap_or_default(),
            original: [OriginalLength::new(m, s.width), OriginalLength::new(m, s.depth)],
        }
    }
}

/// A truss type's parameters, as picked and typed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TrussRows {
    /// The truss family that draws its webs, and which of its types.
    family: String,
    family_type: String,
    /// Edit Family pressed: the family is opened once the type is saved.
    edit: bool,
    panel: String,
    panel_was: OriginalLength,
    sections: [SectionRows; 3],
    /// As it was when the dialog opened: only what differs is sent.
    was: Option<Box<TrussRows>>,
}

impl TrussRows {
    pub(crate) fn new(m: &Model, name: &str) -> Option<TrussRows> {
        let ty: &TrussType = m.types.truss.get(name).or_else(|| m.types.truss.values().next())?;
        let rows = TrussRows {
            family: ty.family.clone(),
            family_type: ty.family_type.clone(),
            edit: false,
            panel: m.field(ty.panel),
            panel_was: OriginalLength::new(m, ty.panel),
            sections: [&ty.top_chord, &ty.bottom_chord, &ty.web].map(|s| SectionRows::new(m, s)),
            was: None,
        };
        Some(TrussRows { was: Some(Box::new(rows.clone())), ..rows })
    }

    /// Its rows under `group`.
    pub(crate) fn rows(&mut self, tb: &mut typeprops::Table, group: &str, m: &Model, materials: &[String]) {
        let hint = m.units.name();
        let Some(at) = GROUPS.iter().position(|g| *g == group) else { return };
        let Some(at) = at.checked_sub(1) else {
            let names: Vec<String> = m.families.iter().filter(|(_, f)| f.is_truss()).map(|(n, _)| n.clone()).collect();
            let was = self.family.clone();
            tb.row(t(msg!("Truss Family")), |ui, l| {
                self.edit |= typeprops::picker_with_button(ui, t("Edit Family"), |ui| {
                    if let Some(picked) =
                        crate::properties::combo(ui, (egui::Id::unique("truss-type").value(), "family"), l, &self.family, &names)
                    {
                        self.family = picked;
                    }
                    m.families.contains_key(&self.family)
                });
            });
            let Some(family) = m.families.get(&self.family) else { return };
            // Another family's types are its own.
            if self.family != was && !family.types.contains_key(&self.family_type) {
                self.family_type = family.types.keys().next().cloned().unwrap_or_default();
            }
            if family.types.len() > 1 {
                let types: Vec<String> = family.types.keys().cloned().collect();
                tb.pick(t(msg!("Truss Family Type")), &mut self.family_type, &types);
            }
            // A family whose webs are all drawn once, as a Fink's, has the joints it has.
            if family.webs.iter().any(|w| w.repeat) {
                self.panel_was.edited |= tb.text_changed(
                    t(msg!("Longest Panel")),
                    &mut self.panel,
                    hint,
                    t(msg!("The farthest a chord runs between two joints: a longer truss gets more of them")),
                );
            }
            return;
        };
        let s = &mut self.sections[at];
        tb.text(t("Size"), &mut s.size, "2x4");
        s.original[0].edited |= tb.text_changed(t("Width"), &mut s.width, hint, "");
        s.original[1].edited |= tb.text_changed(t("Depth"), &mut s.depth, hint, "");
        tb.pick(t("Material"), &mut s.material, materials);
        tb.text(t("Species"), &mut s.species, "");
        tb.text(t("Grade"), &mut s.grade, "");
    }

    /// The family Edit Family was pressed on, once.
    pub(crate) fn take_edit(&mut self) -> Option<String> {
        std::mem::take(&mut self.edit).then(|| self.family.clone())
    }

    /// What the `type` command is given for them: all of it for a copy, else what changed.
    pub(crate) fn params(&self, p: &mut Value, units: Units, copy: bool) -> Result<(), String> {
        let was = self.was.as_deref().filter(|_| !copy);
        let length = |original: &OriginalLength, label: &str, typed: &str| {
            original.parse(units, typed).ok_or_else(|| tf("{}: `{}` is not a length", &[t(label), typed]))
        };
        if was.is_none_or(|w| (&w.family, &w.family_type) != (&self.family, &self.family_type)) {
            p["family"] = json!(self.family);
            p["family_type"] = json!(self.family_type);
        }
        if was.is_none_or(|w| w.panel != self.panel) {
            p["panel"] = json!(length(&self.panel_was, "Longest Panel", &self.panel)?);
        }
        for (i, (key, s)) in SECTIONS.iter().zip(&self.sections).enumerate() {
            let was = was.map(|w| &w.sections[i]);
            if was == Some(s) {
                continue;
            }
            let text = |x: &str| if x.trim().is_empty() { Value::Null } else { json!(x.trim()) };
            let resized = was.is_some_and(|w| (&w.width, &w.depth) != (&s.width, &s.depth));
            let mut given = json!({
                "width": length(&s.original[0], "Width", &s.width)?, "depth": length(&s.original[1], "Depth", &s.depth)?,
                "material": s.material, "species": text(&s.species), "grade": text(&s.grade),
            });
            // Another size typed and its name left as it was: the old name isn't the new size's.
            if !(resized && was.is_some_and(|w| w.size == s.size)) {
                given["size"] = text(&s.size);
            }
            p[*key] = given;
        }
        Ok(())
    }
}
