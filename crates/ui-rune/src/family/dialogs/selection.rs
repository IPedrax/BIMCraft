//! The selection's dialogs of a family document (egui's `selection.rs`), over the document's one selection set: Filter (the kinds the
//! selection holds, each with how many of it, ticked to keep; OK keeps what is ticked), Select by ID (the parts a list of ids and GUIDs
//! names, selected or added to the selection; what names nothing is said as it is typed) and IDs of Selection (what names each thing
//! selected, to read or copy: the only place a family document shows an id). None is a step of the document's history: the selection
//! is the window's, so a dialog says what it chose through the `select` pseudo-command of its host (`DocHost`).

use bimcraft_core::family::Family;
use bimcraft_core::family::select::{self, Group, Kind};
use bimcraft_core::ids::{Guid, Id, unset};
use rune::TextEdit;
use serde_json::{Value, json};

use super::{MAX_REFUSAL, encode};
use crate::discipline::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::family::FamilyDoc;
use crate::family::select::Picked;
use crate::forms::cut;
use crate::lang::{t, tf};

/// What a dialog says to the document: these parts are the selection (`how` is `replace` or `add`).
fn select_parts(host: &mut dyn Host, parts: &[Picked], how: &str) -> Result<(), String> {
    host.execute("select", &json!({"how": how, "items": parts.iter().map(|p| encode(*p)).collect::<Vec<Value>>()})).map(|_| ())
}

fn family_of(doc: &FamilyDoc) -> Result<Family, String> {
    doc.family().cloned().ok_or_else(|| t("The document has no family.").to_string())
}

/// Filter on the selection.
pub struct Filter {
    family: Family,
    items: Vec<Picked>,
    groups: Vec<Group>,
    on: Vec<bool>,
}

impl Filter {
    /// Opened on what is selected, every kind ticked.
    pub fn open(doc: &FamilyDoc) -> Result<Filter, String> {
        let family = family_of(doc)?;
        let items = doc.selection.items().to_vec();
        if items.is_empty() {
            return Err(t("Select something to filter.").to_string());
        }
        let groups = select::groups(&family, &items);
        let on = vec![true; groups.len()];
        Ok(Filter { family, items, groups, on })
    }
}

impl Discipline for Filter {
    fn title(&self) -> String {
        t("Filter").to_string()
    }

    fn width(&self) -> f32 {
        380.0
    }

    fn sections(&self) -> Vec<Section> {
        let rows: Vec<Vec<Cell>> = self
            .groups
            .iter()
            .zip(&self.on)
            .enumerate()
            .map(|(i, (g, on))| {
                let label = format!("{} ({})", t(g.kind.name()), g.items.len());
                vec![Cell::Check { action: "keep", arg: i, label, on: *on, enabled: true }]
            })
            .collect();
        let all = vec![Cell::button("all", 0, t("Check All"), true), Cell::button("none", 0, t("Check None"), true)];
        vec![Section::new(t("Category"), rows), Section::new("", vec![all])]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "keep" => {
                if let Some(on) = self.on.get_mut(arg) {
                    *on = !*on;
                }
            }
            "all" => self.on.iter_mut().for_each(|on| *on = true),
            "none" => self.on.iter_mut().for_each(|on| *on = false),
            "ok" => {
                let keep: Vec<Kind> = self.groups.iter().zip(&self.on).filter(|(_, on)| **on).map(|(g, _)| g.kind).collect();
                let kept = select::kept(&self.family, &self.items, &keep);
                // The selection the dialog opened on stays when the document refuses (it never does, but a stale host says so).
                match select_parts(host, &kept, "replace") {
                    Ok(()) => return Outcome::Close,
                    Err(why) => host.say(cut(&why, MAX_REFUSAL)),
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
}

/// Select by ID.
pub struct ById {
    family: Family,
    edit: TextEdit,
    add: bool,
}

impl ById {
    pub fn open(doc: &FamilyDoc) -> Result<ById, String> {
        let mut edit = TextEdit::new("");
        // The box takes the keys when the dialog opens.
        edit.focused = true;
        Ok(ById { family: family_of(doc)?, edit, add: false })
    }

    fn found(&self) -> select::Found {
        select::find(&self.family, &self.edit.text)
    }
}

impl Discipline for ById {
    fn title(&self) -> String {
        t("Select by ID").to_string()
    }

    fn width(&self) -> f32 {
        440.0
    }

    fn sections(&self) -> Vec<Section> {
        let found = self.found();
        let summary = match (found.picked.len(), found.missing.is_empty()) {
            (0, true) => String::new(),
            (n, true) => tf("Finds {}.", &[&n.to_string()]),
            (n, false) => tf("Finds {}; nothing has these: {}", &[&n.to_string(), &found.missing.join(", ")]),
        };
        let name = t("IDs, GUIDs or IFC GlobalIds, as many as you like:");
        vec![Section::new(
            "",
            vec![
                vec![Cell::text(name, 400.0)],
                vec![Cell::Area { edit: 0, name: name.to_string(), hint: "100005, 3f2a…".to_string(), width: 400.0, rows: 4 }],
                vec![Cell::text(summary, 400.0)],
                vec![Cell::Check { action: "add", arg: 0, label: t("Add to the selection").to_string(), on: self.add, enabled: true }],
            ],
        )]
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        (i == 0).then_some(&self.edit)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        (i == 0).then_some(&mut self.edit)
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "add" => self.add = !self.add,
            "ok" => {
                let found = self.found();
                if found.picked.is_empty() {
                    return Outcome::Keep;
                }
                if let Err(why) = select_parts(host, &found.picked, if self.add { "add" } else { "replace" }) {
                    host.say(cut(&why, MAX_REFUSAL));
                    return Outcome::Keep;
                }
                let n = found.picked.len().to_string();
                host.say(if found.missing.is_empty() {
                    tf("Selected {}.", &[&n])
                } else {
                    tf("Selected {}; nothing has these: {}", &[&n, &found.missing.join(", ")])
                });
                return Outcome::Close;
            }
            "cancel" | "escape" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let mut ok = Foot::new("ok", t("OK"), true);
        ok.on = !self.found().picked.is_empty();
        vec![Foot::new("cancel", t("Cancel"), false), ok]
    }
}

/// An id or a GUID as IDs of Selection shows it: a dash for one not given yet.
fn id_text(id: Id) -> String {
    if unset(&id) { "\u{2014}".to_string() } else { id.to_string() }
}

fn guid_text(guid: Guid) -> String {
    if guid.is_nil() { "\u{2014}".to_string() } else { guid.to_string() }
}

/// IDs of Selection: what names each thing selected.
pub struct Ids {
    rows: Vec<(String, Id, Guid)>,
    /// What copying said last.
    said: Option<String>,
}

impl Ids {
    pub fn open(doc: &FamilyDoc) -> Result<Ids, String> {
        let family = family_of(doc)?;
        if doc.selection.is_empty() {
            return Err(t("Select something to see its IDs.").to_string());
        }
        let name = |names: &select::Names, i: Option<usize>| -> String {
            let kind = t(names.kind.name());
            match (names.picked, i) {
                (Picked::Plane(g), _) => match family.planes.iter().find(|q| q.guid == g) {
                    Some(q) if !q.name.trim().is_empty() => t(&q.name).to_string(),
                    _ => t("Reference Plane").to_string(),
                },
                (Picked::Line(_), _) => t("Reference Line").to_string(),
                (Picked::ModelLine(_), _) => t("Model Line").to_string(),
                (Picked::Dimension(_), _) => t("Dimension").to_string(),
                (_, Some(i)) => format!("{}. {kind}", i + 1),
                (_, None) => kind.to_string(),
            }
        };
        let rows = doc
            .selection
            .items()
            .iter()
            .filter_map(|p| select::names(&family, *p))
            .map(|n| {
                let place = match n.picked {
                    Picked::Form(i) | Picked::Symbol(i) | Picked::Connector(i) | Picked::Nested(i) => Some(i),
                    _ => None,
                };
                (name(&n, place), n.id, n.guid)
            })
            .collect();
        Ok(Ids { rows, said: None })
    }

    fn ids(&self) -> Vec<String> {
        self.rows.iter().filter(|(_, id, _)| !unset(id)).map(|(_, id, _)| id.to_string()).collect()
    }

    fn guids(&self) -> Vec<String> {
        self.rows.iter().filter(|(.., g)| !g.is_nil()).map(|(.., g)| g.to_string()).collect()
    }
}

impl Discipline for Ids {
    fn title(&self) -> String {
        t("IDs of Selection").to_string()
    }

    fn width(&self) -> f32 {
        660.0
    }

    fn sections(&self) -> Vec<Section> {
        let mut rows = vec![vec![Cell::head(t("Name"), 260.0), Cell::head(t("ID"), 100.0), Cell::head(t("GUID"), 260.0)]];
        rows.extend(self.rows.iter().map(|(name, id, guid)| {
            vec![Cell::text(name.clone(), 260.0), Cell::text(id_text(*id), 100.0), Cell::text(guid_text(*guid), 260.0)]
        }));
        vec![Section::new("", rows)]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        // What has none yet is left out of a copy: a dash names nothing.
        match action {
            "copy_ids" => {
                let ids = self.ids();
                self.said = Some(tf("Copied {} IDs.", &[&ids.len().to_string()]));
                host.copy_text(ids.join("\n"));
            }
            "copy_guids" => {
                let guids = self.guids();
                self.said = Some(tf("Copied {} GUIDs.", &[&guids.len().to_string()]));
                host.copy_text(guids.join("\n"));
            }
            "copy_all" => {
                let lines = self.rows.iter().map(|(name, id, guid)| format!("{name}\t{}\t{}", id_text(*id), guid_text(*guid)));
                let all = std::iter::once("Name\tID\tGUID".to_string()).chain(lines).collect::<Vec<_>>().join("\n");
                self.said = Some(tf("Copied {} rows, tab-separated.", &[&self.rows.len().to_string()]));
                host.copy_text(all);
            }
            "close" | "cancel" | "escape" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let mut ids = Foot::new("copy_ids", t("Copy IDs"), false);
        ids.on = !self.ids().is_empty();
        let mut guids = Foot::new("copy_guids", t("Copy GUIDs"), false);
        guids.on = !self.guids().is_empty();
        vec![ids, guids, Foot::new("copy_all", t("Copy All"), false), Foot::new("close", t("Close"), true)]
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = vec![tf("{} selected.", &[&self.rows.len().to_string()])];
        if self.rows.iter().any(|(_, id, _)| unset(id)) {
            notes.push(
                t("What was made since the family was opened has no ID yet: it is given one when the family is loaded into a project.")
                    .to_string(),
            );
        }
        notes.extend(self.said.clone());
        notes
    }
}
