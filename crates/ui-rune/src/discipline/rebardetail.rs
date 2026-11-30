//! Structure > Reinforcement > Detail (DD): the Reinforcement Detail dialog over the `rebar_detail` command, for the reinforced beams, columns, footings
//! or floors selected. It asks where the sections are cut (stations), the scale, whether the steel list is on it and which sheet it goes on (none, a new one,
//! or one of the project's), and makes the details, with the sheet if asked, as one undo step. egui's `rebar_detail.rs` is the model; what the detail looks
//! like as a view is the sheet and schedule views'.

use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use bimcraft_core::units::Units;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, edits, typed};
use crate::lang::{t, tf};

/// The edits: where the sections are cut, and the n of 1 : n.
const STATIONS: usize = 0;
const SCALE: usize = 1;
/// The list of sheets to place the details on.
const ONTO: usize = 0;

/// The first sheet number A101, A102, ... that no sheet has.
fn free_number(m: &Model) -> String {
    let taken: std::collections::BTreeSet<&str> = m.sheets().into_iter().filter_map(|id| m.sheet(id)).map(|s| s.number.as_str()).collect();
    (101..).map(|n| format!("A{n}")).find(|n| !taken.contains(n.as_str())).unwrap_or_default()
}

/// The dialog: the members it is for, what is typed, and where the details go.
pub struct RebarDetail {
    hosts: Vec<Id>,
    edits: Vec<TextEdit>,
    list: bool,
    /// 0 no sheet, 1 a new one, 2 and up the project's sheets in the order of `sheets`.
    onto: usize,
    /// The numbers of the project's sheets, and what each reads as.
    sheets: Vec<(String, String)>,
    units: Units,
    error: Option<String>,
}

impl RebarDetail {
    /// Opens on the members selected, which must be beams, columns, footings or floors, all of them. Why not, in words.
    pub fn open(m: &Model, selection: &[Id]) -> Result<RebarDetail, String> {
        let ok = |id: &Id| {
            matches!(
                m.elements.get(*id),
                Some(Element::Beam(_) | Element::Column(_) | Element::StructuralColumn(_) | Element::Footing(_) | Element::Floor(_))
            )
        };
        if selection.is_empty() || !selection.iter().all(ok) {
            return Err(t("Select the reinforced beams, columns, footings or floors to detail first.").to_string());
        }
        let sheets =
            m.sheets().into_iter().filter_map(|id| m.sheet(id)).map(|s| (s.number.clone(), format!("{} - {}", s.number, s.name))).collect();
        Ok(RebarDetail {
            hosts: selection.to_vec(),
            edits: edits([String::new(), "50".to_string()]),
            list: true,
            onto: 0,
            sheets,
            units: m.units,
            error: None,
        })
    }

    /// The command's parameters from the fields.
    pub fn params(&self) -> Result<Value, String> {
        let mut p = json!({"hosts": self.hosts, "list": self.list});
        let stations = typed(&self.edits[STATIONS]);
        let pieces: Vec<&str> = stations.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()).collect();
        if !pieces.is_empty() {
            let mut at = Vec::new();
            for piece in pieces {
                at.push(
                    self.units
                        .parse(piece)
                        .filter(|x| x.is_finite())
                        .ok_or_else(|| tf("{} is not {}: `{}`", &[t("A station"), t("a length"), piece]))?,
                );
            }
            p["stations"] = json!(at);
        }
        let scale = typed(&self.edits[SCALE]);
        let scale = scale.trim();
        if !scale.is_empty() {
            p["scale"] = json!(
                self.units.parse_scale(scale).ok_or_else(|| tf("{} is not {}: `{}`", &[t("The scale"), t("a scale such as 50"), scale]))?
            );
        }
        Ok(p)
    }

    /// Makes the details the dialog says, with a sheet for them if asked, as one undo step.
    fn make(&mut self, host: &mut dyn Host) -> Outcome {
        self.error = None;
        let mut p = match self.params() {
            Ok(p) => p,
            Err(why) => {
                self.error = Some(why);
                return Outcome::Keep;
            }
        };
        let mut batch: Vec<(&'static str, Value)> = Vec::new();
        let number = match self.onto {
            0 => None,
            1 => {
                let n = free_number(host.model());
                batch.push(("sheet", json!({"number": n})));
                Some(n)
            }
            i => self.sheets.get(i - 2).map(|(n, _)| n.clone()),
        };
        if let Some(n) = &number {
            p["sheet"] = json!(n);
        }
        batch.push(("rebar_detail", p));
        match host.batch("Reinforcement Detail", &batch) {
            Ok(made) => {
                host.say(t("Made the Reinforcement Detail.").to_string());
                // The sheet it went on, where it prints; with none, the first detail made.
                let m = host.model();
                let sheet = number.and_then(|n| m.sheets().into_iter().find(|id| m.sheet(*id).is_some_and(|s| s.number == n)));
                let detail = made.last().and_then(|r| r["views"][0]["id"].as_u64());
                if let Some(id) = sheet.or(detail) {
                    host.show_made(id);
                }
                Outcome::Close
            }
            Err(why) => {
                self.error = Some(why);
                Outcome::Keep
            }
        }
    }
}

impl Discipline for RebarDetail {
    fn title(&self) -> String {
        t("Reinforcement Detail").to_string()
    }

    fn width(&self) -> f32 {
        560.0
    }

    fn sections(&self) -> Vec<Section> {
        let hosts: Vec<String> = self.hosts.iter().map(Id::to_string).collect();
        vec![Section::new(
            tf("Members: {}", &[&hosts.join(", ")]),
            vec![
                vec![
                    Cell::text(tf("{}:", &[t("Stations")]), 90.0),
                    Cell::field(STATIONS, t("Stations"), self.units.name(), 160.0),
                    Cell::text(tf("{}:", &[t("Scale 1 :")]), 80.0),
                    Cell::field(SCALE, t("Scale 1 :"), "", 56.0),
                ],
                vec![Cell::text(
                    t(
                        "Stations are where the sections are cut, along a beam or a column; blank is the middle of each zone of stirrups of a beam, and the foot, middle and head of a column. A footing and a floor take none.",
                    ),
                    520.0,
                )],
                vec![Cell::Check { action: "list", arg: 0, label: t("Include the steel list").to_string(), on: self.list, enabled: true }],
                vec![Cell::text(t("Place on:"), 90.0), Cell::Pick { pick: ONTO, width: 260.0 }],
            ],
        )]
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        if pick != ONTO {
            return None;
        }
        let options: Vec<String> = [t("No sheet").to_string(), t("A new sheet").to_string()]
            .into_iter()
            .chain(self.sheets.iter().map(|(_, label)| label.clone()))
            .collect();
        Some(Choice { name: t("Place on:").to_string(), current: Some(self.onto).filter(|i| *i < options.len()), options })
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        if pick == ONTO && option < self.sheets.len() + 2 {
            self.onto = option;
        }
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "list" => self.list = !self.list,
            "make" => return self.make(host),
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("make", t("Make"), true), Foot::new("close", t("Close"), false)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
