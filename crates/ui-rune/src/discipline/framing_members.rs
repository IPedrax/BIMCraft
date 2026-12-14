//! Framing Members (Structure > Place Members): the members of a system, of one member or of a wall, floor or roof as a table of
//! keys, roles, ends, sections and materials, made or changed by `framing_members` in one step. Insert adds a row, × takes one away,
//! Copy puts them on the clipboard as TSV, Prune takes away the system's members not listed, and Place by 2 Clicks hands the window
//! the tool and closes the dialog.

use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use bimcraft_core::units::Units;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, edits, typed};
use crate::framing;
use crate::lang::{t, tf};

/// The fields of one row, in the order the table shows them after its role.
const FIELDS: usize = 12;
const KEY: usize = 0;
const SX: usize = 1;
const SY: usize = 2;
const SZ: usize = 3;
const EX: usize = 4;
const EY: usize = 5;
const EZ: usize = 6;
const WIDTH: usize = 7;
const DEPTH: usize = 8;
const PLIES: usize = 9;
const MATERIAL: usize = 10;
const DENSITY: usize = 11;

/// The role's list is the first of the dialog's lists; each row's is the next.
const ROLE_PICK: usize = 100;

const HEADERS: [&str; FIELDS + 1] =
    ["Key", "Role", "Start X", "Start Y", "Start Z", "End X", "End Y", "End Z", "Width", "Depth", "Plies", "Material", "Density"];

#[derive(Clone, Debug)]
struct Row {
    role: String,
}

/// The dialog: the rows, the system or host they join, and whether pruning is ticked.
pub struct MembersDialog {
    system: Option<Id>,
    host: Option<Id>,
    units: Units,
    edits: Vec<TextEdit>,
    rows: Vec<Row>,
    prune: bool,
    error: Option<String>,
    copied: bool,
}

impl MembersDialog {
    pub fn open(m: &Model, selection: &[Id]) -> Result<MembersDialog, String> {
        let system = framing::selected_system(m, selection);
        let member = framing::selected_member(m, selection);
        let host = framing::selected_host(m, selection).or_else(|| match member.and_then(|id| m.elements.get(id)) {
            Some(Element::FramingMember(mb)) => mb.host.and_then(|g| m.elements.id(g)),
            _ => None,
        });
        let system = system.or_else(|| match member.and_then(|id| m.elements.get(id)) {
            Some(Element::FramingMember(mb)) => mb.system.and_then(|g| m.elements.id(g)),
            _ => None,
        });
        if system.is_none() && host.is_none() && member.is_none() {
            return Err(t("Select a framing system, a framing member, a wall, a floor or a roof first.").to_string());
        }
        let units = m.units;
        let mut rows = Vec::new();
        let mut edits = Vec::new();
        let members: Vec<&bimcraft_core::model::FramingMember> = match member {
            Some(id) => match m.elements.get(id) {
                Some(Element::FramingMember(mb)) => vec![mb],
                _ => Vec::new(),
            },
            None => match system {
                Some(id) => m
                    .elements
                    .values()
                    .filter_map(|e| match e {
                        Element::FramingMember(mb) if mb.system == Some(m.guid(id)) => Some(mb),
                        _ => None,
                    })
                    .collect(),
                None => Vec::new(),
            },
        };
        for mb in members {
            rows.push(Row { role: mb.role.name().to_string() });
            let n = |x: f64| units.length(x);
            let values = [
                mb.key.clone(),
                n(mb.start[0]),
                n(mb.start[1]),
                n(mb.start[2]),
                n(mb.end[0]),
                n(mb.end[1]),
                n(mb.end[2]),
                units.length(mb.width),
                units.length(mb.depth),
                mb.plies.to_string(),
                mb.material.clone(),
                mb.density.map(|d| format!("{d}")).unwrap_or_default(),
            ];
            edits.extend(edits_of(values));
        }
        Ok(MembersDialog { system, host, units, edits, rows, prune: false, error: None, copied: false })
    }

    fn cell(&self, row: usize, field: usize) -> String {
        self.edits.get(row * FIELDS + field).map(typed).unwrap_or_default()
    }

    fn push_row(&mut self, values: [String; FIELDS], role: String) {
        self.rows.push(Row { role });
        self.edits.extend(edits_of(values));
    }

    /// The members the rows name, and why one could not be read.
    fn members(&self) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        for (r, row) in self.rows.iter().enumerate() {
            let key = self.cell(r, KEY);
            if key.trim().is_empty() {
                continue;
            }
            let length = |field: usize, what: &str| -> Result<f64, String> {
                let text = self.cell(r, field);
                let text = text.trim();
                self.units
                    .parse(text)
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| tf("`{}` row {}: {} is not a length", &[&key, &(r + 1).to_string(), what]))
            };
            let plies = self
                .cell(r, PLIES)
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=8).contains(n))
                .ok_or_else(|| tf("`{}`: plies is a whole number from 1 to 8", &[&key]))?;
            let width = length(WIDTH, "width")?;
            let depth = length(DEPTH, "depth")?;
            if width <= 0.0 || depth <= 0.0 {
                return Err(tf("`{}`: width and depth are lengths above zero", &[&key]));
            }
            let density = self.cell(r, DENSITY);
            let density = density.trim();
            let density = if density.is_empty() {
                Value::Null
            } else {
                json!(
                    density
                        .replace(',', ".")
                        .parse::<f64>()
                        .ok()
                        .filter(|d| d.is_finite() && *d >= 0.0)
                        .ok_or_else(|| tf("`{}`: density is kg/m³", &[&key]))?
                )
            };
            out.push(json!({
                "key": key.trim(),
                "role": row.role,
                "start": [length(SX, "start x")?, length(SY, "start y")?, length(SZ, "start z")?],
                "end": [length(EX, "end x")?, length(EY, "end y")?, length(EZ, "end z")?],
                "width": width,
                "depth": depth,
                "plies": plies,
                "material": self.cell(r, MATERIAL).trim(),
                "density": density
            }));
        }
        Ok(out)
    }

    fn params(&self) -> Result<Value, String> {
        let members = self.members()?;
        let mut p = json!({"members": members});
        if let Some(id) = self.system {
            p["system"] = json!(id);
            if self.prune {
                p["prune"] = json!(true);
            }
        }
        if let Some(id) = self.host {
            p["host"] = json!(id);
        }
        Ok(p)
    }

    /// The rows as tab-separated text, for Copy.
    fn tsv(&self) -> String {
        let mut out = String::new();
        out.push_str(&HEADERS.join("\t"));
        out.push('\n');
        for (r, row) in self.rows.iter().enumerate() {
            out.push_str(&self.cell(r, KEY));
            out.push('\t');
            out.push_str(&row.role);
            for field in 1..FIELDS {
                out.push('\t');
                out.push_str(&self.cell(r, field));
            }
            out.push('\n');
        }
        out
    }
}

fn edits_of(values: [String; FIELDS]) -> Vec<TextEdit> {
    edits(values)
}

impl Discipline for MembersDialog {
    fn title(&self) -> String {
        t("Framing Members").to_string()
    }

    fn about(&self) -> String {
        t("Each member by its key: a key that stays keeps its id and GUID while its place and section change.").to_string()
    }

    fn width(&self) -> f32 {
        1180.0
    }

    fn sections(&self) -> Vec<Section> {
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        rows.push(HEADERS.iter().enumerate().map(|(i, h)| Cell::head(t(h), if i == 0 { 150.0 } else { 62.0 })).collect());
        for (r, row) in self.rows.iter().enumerate() {
            let mut cells: Vec<Cell> = Vec::new();
            cells.push(Cell::field(r * FIELDS + KEY, t("Key"), String::new(), 150.0));
            cells.push(Cell::Pick { pick: ROLE_PICK + r, width: 110.0 });
            for (field, label) in [
                (SX, "Start X"),
                (SY, "Start Y"),
                (SZ, "Start Z"),
                (EX, "End X"),
                (EY, "End Y"),
                (EZ, "End Z"),
                (WIDTH, "Width"),
                (DEPTH, "Depth"),
            ] {
                cells.push(Cell::field(r * FIELDS + field, t(label), self.units.name().to_string(), 62.0));
            }
            cells.push(Cell::field(r * FIELDS + PLIES, t("Plies"), "1", 44.0));
            cells.push(Cell::field(r * FIELDS + MATERIAL, t("Material"), String::new(), 90.0));
            cells.push(Cell::field(r * FIELDS + DENSITY, t("Density"), "kg/m³", 62.0));
            cells.push(Cell::button("delete", r, "\u{00d7}", true));
            let _ = row;
            rows.push(cells);
        }
        if rows.len() == 1 {
            rows.push(vec![Cell::text(t("No members yet: Insert Member adds one."), 600.0)]);
        }
        let mut controls = vec![vec![
            Cell::button("insert", 0, t("Insert Member"), true),
            Cell::button("copy", 0, t("Copy"), true),
            Cell::button("place", 0, t("Place by 2 Clicks"), true),
        ]];
        if self.system.is_some() {
            controls.push(vec![Cell::Check {
                action: "prune",
                arg: 0,
                label: t("Prune members not listed").to_string(),
                on: self.prune,
                enabled: true,
            }]);
        }
        if self.copied {
            controls.push(vec![Cell::text(t("Copied."), 200.0)]);
        }
        vec![Section::new(String::new(), rows), Section::new(String::new(), controls)]
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        if pick < ROLE_PICK || pick - ROLE_PICK >= self.rows.len() {
            return None;
        }
        let at = pick - ROLE_PICK;
        let roles = framing::roles();
        let labels: Vec<String> = roles.iter().map(|r| framing::role_label(r)).collect();
        let current = roles.iter().position(|r| *r == self.rows[at].role).or(Some(0));
        Some(Choice { name: tf("Role of row {}", &[&(at + 1).to_string()]), options: labels, current })
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        if pick >= ROLE_PICK
            && let Some(row) = self.rows.get_mut(pick - ROLE_PICK)
            && let Some(role) = framing::roles().get(option)
        {
            row.role = (*role).to_string();
        }
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "insert" => {
                let zeros = [
                    String::new(),
                    self.units.length(0.0),
                    self.units.length(0.0),
                    self.units.length(0.0),
                    self.units.length(0.0),
                    self.units.length(0.0),
                    self.units.length(0.0),
                    self.units.length(38.0),
                    self.units.length(89.0),
                    "1".to_string(),
                    String::new(),
                    String::new(),
                ];
                self.push_row(zeros, framing::roles().first().copied().unwrap_or("stud").to_string());
            }
            "delete" => {
                if arg < self.rows.len() {
                    self.rows.remove(arg);
                    let from = arg * FIELDS;
                    self.edits.drain(from..(from + FIELDS).min(self.edits.len()));
                }
            }
            "prune" => self.prune = !self.prune,
            "copy" => {
                let text = self.tsv();
                host.copy_text(text);
                self.copied = true;
            }
            "place" => {
                host.framing_place(self.system, self.host);
                return Outcome::Close;
            }
            "ok" => {
                let params = match self.params() {
                    Ok(p) => p,
                    Err(why) => {
                        self.error = Some(why);
                        return Outcome::Keep;
                    }
                };
                match host.execute("framing_members", &params) {
                    Ok(done) => {
                        let made = done["created"].as_u64().unwrap_or(0);
                        let changed = done["updated"].as_u64().unwrap_or(0);
                        let gone = done["removed"].as_u64().unwrap_or(0);
                        host.say(tf(
                            "{} members made, {} changed, {} removed.",
                            &[&made.to_string(), &changed.to_string(), &gone.to_string()],
                        ));
                        return Outcome::Close;
                    }
                    Err(why) => self.error = Some(why),
                }
            }
            "cancel" => return Outcome::Close,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    #[test]
    fn a_row_with_no_key_makes_nothing_and_a_level_is_no_host() {
        let app = App::sample();
        assert!(MembersDialog::open(&app.session.model, &[app.level.unwrap()]).is_err());
    }

    #[test]
    fn the_rows_are_read_back_as_members_and_an_empty_key_is_left_out() {
        let app = App::sample();
        let mut d = MembersDialog {
            system: None,
            host: None,
            units: app.session.model.units,
            edits: Vec::new(),
            rows: Vec::new(),
            prune: false,
            error: None,
            copied: false,
        };
        d.push_row(
            [
                "a".into(),
                "0".into(),
                "0".into(),
                "0".into(),
                "1000".into(),
                "0".into(),
                "0".into(),
                "38".into(),
                "89".into(),
                "1".into(),
                String::new(),
                String::new(),
            ],
            "stud".into(),
        );
        d.push_row(
            [
                String::new(),
                "0".into(),
                "0".into(),
                "0".into(),
                "1".into(),
                "0".into(),
                "0".into(),
                "38".into(),
                "89".into(),
                "1".into(),
                String::new(),
                String::new(),
            ],
            "stud".into(),
        );
        let members = d.members().expect("read");
        assert_eq!(members.len(), 1);
        assert_eq!(members[0]["key"], "a");
    }
}
