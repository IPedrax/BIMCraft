//! The Truss tool (Structure > Framing > Truss): two clicks in a plan, from bearing to bearing, and the rows of a truss type's
//! Type Properties. Where a truss goes and what it is made of are the core's (`truss.rs`); this only asks and draws.

use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, Id, Model};
use bimcraft_core::truss::{self, Section, Truss, TrussType};
use bimcraft_core::units::Units;
use bimcraft_i18n::msg;
use egui::{ComboBox, TextEdit, Ui};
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

    /// How far apart the Options Bar asks for, or why it can't be read: left empty, the usual.
    fn truss_apart(&self) -> Result<f64, String> {
        let (m, typed) = (&self.session.model, self.truss_spacing.trim());
        if typed.is_empty() {
            return Ok(truss::usual_spacing(m.units));
        }
        let by = m.units.parse(typed).filter(|x| *x >= truss::CLOSEST);
        by.ok_or_else(|| tf("Spacing: {} or more, not `{}`", &[&m.length(truss::CLOSEST), typed]))
    }

    /// The Options Bar of the Truss tool: how many stand side by side, as a girder's do; one of them or a row, and how far apart.
    pub(crate) fn truss_options(&mut self, ui: &mut Ui) {
        let l = ui.label(t("Plies:"));
        ui.add(TextEdit::singleline(&mut self.truss_plies).desired_width(40.0)).labelled_by(l.id);
        let l = ui.label(t("Lay Out:"));
        let before = self.truss_lay;
        let c = ComboBox::from_id_salt("truss-lay").selected_text(t(self.truss_lay.name())).width(150.0).show_ui(ui, |ui| {
            for lay in Lay::ALL {
                ui.selectable_value(&mut self.truss_lay, lay, t(lay.name()));
            }
        });
        c.response
            .on_hover_text(t("One truss; a row of them to a third click; or a row along all of the walls it stands on"))
            .labelled_by(l.id);
        // A row half drawn is no other kind's.
        if before != self.truss_lay && matches!(self.tool, Tool::TrussRun(_)) {
            self.tool = Tool::Truss(None);
        }
        // The usual spacing until another is typed: emptied, it comes back.
        let m = &self.session.model;
        ui.add_enabled_ui(self.truss_lay != Lay::One, |ui| {
            let l = ui.label(t("Spacing:"));
            let field = egui::Id::unique("truss-spacing");
            let typing = ui.memory(|x| x.has_focus(field));
            let mut shown = match self.truss_spacing.trim() {
                "" if !typing => m.field(truss::usual_spacing(m.units)),
                _ => self.truss_spacing.clone(),
            };
            let r = ui.add(TextEdit::singleline(&mut shown).id(field).desired_width(64.0)).labelled_by(l.id);
            if r.changed() || r.gained_focus() {
                self.truss_spacing = shown;
            }
        });
    }

    /// The truss a second click at `end` would make, drawn from `start` on the plan of `level`: on the walls, under the roof, a row
    /// along them where that is asked for.
    pub(crate) fn truss_sketch(&self, m: &Model, level: Id, start: P2, end: P2) -> Option<Element> {
        self.truss_run_sketch(m, level, [start, end], None)
    }

    /// [`Self::truss_sketch`] between `ends`, and with `to` the row a third click there would make.
    pub(crate) fn truss_run_sketch(&self, m: &Model, level: Id, [start, end]: [P2; 2], to: Option<P2>) -> Option<Element> {
        if start.dist(end) < truss::SHORTEST {
            return None;
        }
        let mut found = truss::place::between(m, m.elements.guid(level)?, start, end);
        let type_name = self.types.get("truss").cloned().or_else(|| m.default_type("truss").map(String::from))?;
        let (plies, by) = (self.truss_plies().unwrap_or(1), self.truss_apart().unwrap_or_else(|_| truss::usual_spacing(m.units)));
        let mut run = to.map(|to| Truss::plain(found.level, found.start, found.end).off(to)).filter(|x| x.abs() >= truss::CLOSEST);
        if self.truss_lay == Lay::Walls {
            let wide = m.types.truss.get(&type_name).map_or(0.0, truss::ply_width) * f64::from(plies);
            if let Some((first, far)) = truss::place::along(m, &found, wide) {
                (found, run) = (first, Some(far));
            }
        }
        let mut made = Truss::plain(found.level, found.start, found.end);
        (made.type_name, made.plies, made.offset, made.attach_top) = (type_name, plies, found.offset, found.roof);
        [made.overhang_start, made.overhang_end] = found.overhangs;
        (made.run, made.spacing) = (run, run.map(|_| by));
        Some(Element::Truss(made))
    }

    /// What is said at the cursor of truss `t` as it is drawn: its span, or how many it is and how far they go.
    pub(crate) fn truss_run_label(&self, m: &Model, t: &Truss) -> String {
        let Some(run) = t.run else { return m.length(t.span()) };
        let wide = m.types.truss.get(&t.type_name).map_or(0.0, truss::ply_width) * f64::from(t.plies);
        tf("{} trusses, {}", &[&t.stations(wide).len().to_string(), &m.length(run.abs())])
    }

    /// A click of the Truss tool: its start, then its end, which makes it, or the row of them along its walls; to a third click, where
    /// a row at a spacing is asked for. The tool stays on for the next one.
    pub(crate) fn place_truss(&mut self, level: Id, p: P2) {
        let (ends, to) = match self.tool {
            Tool::Truss(None) => {
                self.tool = Tool::Truss(Some(p));
                return;
            }
            Tool::Truss(Some(a)) => {
                if a.dist(p) <= bimcraft_core::model::TOL {
                    return;
                }
                if self.truss_lay == Lay::Spaced {
                    self.tool = Tool::TrussRun([a, p]);
                    return;
                }
                ([a, p], None)
            }
            Tool::TrussRun(ends) => (ends, Some(p)),
            _ => return,
        };
        let (plies, by) = match (self.truss_plies(), self.truss_apart()) {
            (Ok(n), Ok(by)) => (n, by),
            (Err(text), _) | (_, Err(text)) if self.truss_lay != Lay::One || self.truss_plies().is_err() => {
                self.status = Status { text, error: true, folders: Vec::new() };
                return;
            }
            (n, _) => (n.unwrap_or(1), 0.0),
        };
        // On the level of the plan it is drawn in, which shows it whatever roof or wall it is on.
        let [a, b] = ends;
        let mut params = json!({"start": [a.0, a.1], "end": [b.0, b.1], "level": level, "on_walls": true, "plies": plies});
        if self.truss_lay == Lay::Walls {
            // With no wall under it and no roof over it there is nothing to go along: it is one, as the preview showed.
            let shown = self.truss_sketch(&self.session.model, level, a, b);
            if matches!(shown, Some(Element::Truss(Truss { run: None, .. }))) {
                (params["run"], params["spacing"]) = (Value::Null, Value::Null);
            } else {
                (params["run"], params["spacing"]) = (json!("walls"), json!(by));
            }
        } else if let Some(to) = to {
            let run = Truss::plain(self.session.model.guid(level), a, b).off(to);
            if run.abs() < truss::CLOSEST {
                return;
            }
            (params["run"], params["spacing"]) = (json!((run * 1e3).round() / 1e3), json!(by));
        }
        let params = self.typed("truss", params);
        let Some(made) = self.run("truss", params) else { return };
        self.tool = Tool::Truss(None);
        let notes: Vec<&str> = made["notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let text = match (notes.is_empty(), made["attach_top"].is_null()) {
            (false, _) => tf("Truss: {}", &[&notes.join("; ")]),
            // With no roof over it, it is a plain gable: said, since most are drawn for a roof.
            (true, true) => t("No roof covers this truss, so it is a plain gable. Draw it under a roof to follow the roof's shape.").into(),
            (true, false) => match made["trusses"].as_u64() {
                Some(n) => tf(
                    "{} trusses laid. Right-click one to split it off, or call them out with Annotate > Framing Callout.",
                    &[&n.to_string()],
                ),
                None => return,
            },
        };
        self.status = Status { text, error: false, folders: Vec::new() };
    }

    /// The truss of the selected run nearest to plan point `at`: whose run, and its number.
    pub(crate) fn truss_under(&self, m: &Model, at: P2) -> Option<(Id, u32)> {
        let &[id] = self.selection.as_slice() else { return None };
        let laid = truss::callout::is_run(m, id).then(|| truss::worked(m, id)).flatten()?;
        Some((id, laid.as_ref().as_ref().ok()?.nearest(at)?))
    }

    /// Whether a run of trusses is selected alone, whether the menu opened over one of them, and whether they have more than one shape.
    pub(crate) fn trusses_to_split(&self) -> Option<(bool, bool)> {
        let &[id] = self.selection.as_slice() else { return None };
        let m = &self.session.model;
        let laid = truss::callout::is_run(m, id).then(|| truss::worked(m, id)).flatten()?;
        let laid = laid.as_ref().as_ref().ok()?;
        Some((self.truss_here.is_some_and(|(of, _)| of == id), laid.alike().len() > 1 || laid.places.len() < laid.asked))
    }

    /// Splits the selected run: the truss the menu opened over by itself, or a run for each shape; then what was made is selected.
    pub(crate) fn split_trusses(&mut self, shapes: bool) {
        let &[id] = self.selection.as_slice() else { return };
        let here = self.truss_here.filter(|(of, _)| *of == id).map(|(_, n)| n);
        let at = match (shapes, here) {
            (true, _) => json!("changes"),
            (false, Some(n)) => json!(n),
            (false, None) => return,
        };
        let Some(made) = self.run("truss_split", json!({"id": id, "at": at})) else { return };
        let ids: Vec<Id> = made["ids"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
        // The one split off, to be made another type or given its plies; of shapes, all of them.
        let one = here.filter(|_| !shapes).and_then(|n| {
            let numbers = made["numbers"].as_array()?;
            ids.get(numbers.iter().position(|x| x[0] == json!(n) && x[1] == json!(n))?).copied()
        });
        self.selection = one.map_or(ids, |id| vec![id]);
    }
}

/// How the Truss tool lays them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Lay {
    One,
    /// A row to a third click.
    Spaced,
    /// A row along all of the walls it stands on: what the tool is for nearly every time.
    #[default]
    Walls,
}

impl Lay {
    const ALL: [Lay; 3] = [Lay::One, Lay::Spaced, Lay::Walls];

    fn name(self) -> &'static str {
        match self {
            Lay::One => msg!("One Truss"),
            Lay::Spaced => msg!("At a Spacing"),
            Lay::Walls => msg!("Along the Walls"),
        }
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
