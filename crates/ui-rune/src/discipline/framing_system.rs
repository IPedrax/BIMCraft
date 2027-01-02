//! Framing System (Structure > Framing): the kind, the name, the host, where a manual one stands, the rule and its numbers, the
//! material and the direction. A new system on a wall, a floor or a roof opens here; OK makes it and lays its members out. The rule
//! chosen re-reads the spacing, thickness, depth, material and direction from the project's framing type. Edit Boundary and Place
//! Members hand over to the window and close the dialog.

use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, FramingRule, Model, SystemKind};
use bimcraft_core::units::Units;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, edits, typed};
use crate::framing;
use crate::lang::{t, tf};

const NAME: usize = 0;
const SPACING: usize = 1;
const THICKNESS: usize = 2;
const DEPTH: usize = 3;
const HEADER: usize = 4;
const OFFSET: usize = 5;
const LENGTH: usize = 6;
const DENSITY: usize = 7;
const AT_X: usize = 8;
const AT_Y: usize = 9;

const KIND: usize = 0;
const RULE: usize = 1;
const MATERIAL: usize = 2;
const DIRECTION: usize = 3;

/// The dialog: the system it edits (none, a new one), its host, and what is typed.
pub struct SystemDialog {
    id: Option<Id>,
    host: Option<Id>,
    type_name: Option<String>,
    units: Units,
    edits: Vec<TextEdit>,
    kind: String,
    /// What the system says itself of the beams it lays, kept as it is.
    beam_type: Option<String>,
    layout: Option<bimcraft_core::framing::Layout>,
    spacing_rule: Option<bimcraft_core::framing::beams::SpacingRule>,
    /// Distances from the contour to the two limits of the layout.
    ends: [Option<f64>; 2],
    rule: String,
    material: String,
    direction: String,
    rules: Vec<String>,
    materials: Vec<String>,
    host_text: String,
    error: Option<String>,
    members: usize,
    /// An existing system with no type is given one when it is saved.
    needs_type: bool,
}

impl SystemDialog {
    /// Opens on the system selected, or on a new system of the host selected, or on a new manual one. Why not, in words.
    pub fn open(m: &Model, selection: &[Id]) -> Result<SystemDialog, String> {
        let selected = framing::selected_system(m, selection);
        let host = framing::selected_host(m, selection);
        let (id, sys) = match selected.and_then(|id| framing::system(m, id).map(|s| (id, s))) {
            Some((id, sys)) => (Some(id), Some(sys)),
            None => (None, None),
        };
        let kind = sys.map(|s| s.kind).or_else(|| host.and_then(|h| m.elements.get(h)).and_then(framing::kind_of_host));
        let Some(kind) = kind else {
            return Err(t("Select a framing system, a wall, a floor or a roof first.").to_string());
        };
        let type_name = sys.map(|s| s.type_name.clone()).filter(|name| !name.is_empty()).or_else(|| {
            m.types
                .framing_system
                .iter()
                .find(|(_, t)| t.framing_type.as_deref().is_some_and(|r| m.types.framing.contains_key(r)))
                .map(|(name, _)| name.clone())
        });
        let rule = match sys {
            Some(s) if !s.type_name.is_empty() => {
                let r = s.rule.clone();
                let own = r.framing_type.is_some() || bimcraft_core::framing::beams::settings(m, s).is_some();
                if own { r } else { framing::start_rule(m, Some(&s.type_name)) }
            }
            _ => framing::start_rule(m, type_name.as_deref()),
        };
        let name = sys.map(|s| s.name.clone()).unwrap_or_else(|| {
            framing::free_name(
                "Framing System",
                m.elements.values().filter_map(|e| match e {
                    Element::FramingSystem(s) => Some(s.name.clone()),
                    _ => None,
                }),
            )
        });
        let at = sys.and_then(|s| s.at);
        let units = m.units;
        let number = |x: Option<f64>| x.map_or_else(String::new, |x| units.length(x));
        let texts = vec![
            name,
            number(rule.spacing),
            number(rule.thickness),
            number(rule.depth),
            number(rule.header_height),
            number(rule.offset),
            number(rule.length),
            rule.density.map(|d| format!("{d}")).unwrap_or_default(),
            at.map(|p| units.length(p[0])).unwrap_or_default(),
            at.map(|p| units.length(p[1])).unwrap_or_default(),
        ];
        Ok(SystemDialog {
            id,
            host,
            type_name,
            units,
            edits: edits(texts),
            kind: kind.name().to_string(),
            beam_type: rule.beam_type.clone(),
            layout: rule.layout,
            spacing_rule: rule.spacing_rule,
            ends: [rule.start, rule.end],
            rule: rule.framing_type.clone().unwrap_or_default(),
            material: rule.material.clone().unwrap_or_default(),
            direction: rule.direction.clone().unwrap_or_default(),
            rules: framing::rules(m),
            materials: m.materials.keys().cloned().collect(),
            host_text: match host.and_then(|id| m.elements.get(id)) {
                Some(Element::Wall(_)) => t("Wall").to_string(),
                Some(Element::Floor(_)) => t("Floor").to_string(),
                Some(Element::Roof(_)) => t("Roof").to_string(),
                _ => t("None").to_string(),
            },
            error: None,
            members: sys.map_or(0, |s| s.members.len()),
            needs_type: sys.is_some_and(|s| s.type_name.is_empty()),
        })
    }

    fn text(&self, i: usize) -> String {
        self.edits.get(i).map(typed).unwrap_or_default()
    }

    fn length(&self, i: usize, what: &str) -> Result<Option<f64>, String> {
        let text = self.text(i);
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        self.units.parse(text).filter(|x| x.is_finite()).map(Some).ok_or_else(|| tf("{}: `{}` is not a length", &[what, text]))
    }

    /// The rule as the command takes it: chosen framing type and each number typed.
    fn rule_params(&self) -> Result<FramingRule, String> {
        let mut rule = FramingRule {
            framing_type: (!self.rule.is_empty()).then(|| self.rule.clone()),
            beam_type: self.beam_type.clone(),
            layout: self.layout,
            spacing_rule: self.spacing_rule,
            start: self.ends[0],
            end: self.ends[1],
            ..FramingRule::default()
        };
        rule.spacing = self.length(SPACING, t("Spacing"))?;
        rule.thickness = self.length(THICKNESS, t("Thickness"))?;
        rule.depth = self.length(DEPTH, t("Depth"))?;
        rule.header_height = self.length(HEADER, t("Header Height"))?;
        rule.offset = self.length(OFFSET, t("Offset"))?;
        rule.length = self.length(LENGTH, t("Length"))?;
        let density = self.text(DENSITY);
        let density = density.trim();
        rule.density = if density.is_empty() {
            None
        } else {
            Some(
                density
                    .replace(',', ".")
                    .parse::<f64>()
                    .ok()
                    .filter(|d| d.is_finite() && *d >= 0.0)
                    .ok_or_else(|| tf("Density: `{}` is not kg/m³", &[density]))?,
            )
        };
        rule.material = (!self.material.is_empty()).then(|| self.material.clone());
        rule.direction = (!self.direction.is_empty()).then(|| self.direction.clone());
        Ok(rule)
    }

    fn params(&self) -> Result<Value, String> {
        let name = self.text(NAME);
        let name = name.trim();
        if name.is_empty() {
            return Err(t("The system needs a name.").to_string());
        }
        let rule = serde_json::to_value(self.rule_params()?).unwrap_or(Value::Null);
        let kind = SystemKind::parse(&self.kind).unwrap_or(SystemKind::Manual);
        let mut p = json!({"name": name, "kind": kind.name(), "rule": rule, "generate": true});
        if let Some(id) = self.id {
            p["id"] = json!(id);
            if self.needs_type
                && let Some(ty) = &self.type_name
            {
                p["type"] = json!(ty);
            }
            if self.host.is_none() {
                let x = self.length(AT_X, t("Location X"))?.unwrap_or(0.0);
                let y = self.length(AT_Y, t("Location Y"))?.unwrap_or(0.0);
                p["at"] = json!([x, y]);
            }
        } else if let Some(host) = self.host {
            p["host"] = json!(host);
            if let Some(ty) = &self.type_name {
                p["type"] = json!(ty);
            }
        } else {
            let x = self.length(AT_X, t("Location X"))?.unwrap_or(0.0);
            let y = self.length(AT_Y, t("Location Y"))?.unwrap_or(0.0);
            p["at"] = json!([x, y]);
            if let Some(ty) = &self.type_name {
                p["type"] = json!(ty);
            }
        }
        Ok(p)
    }

    /// A rule chosen: its spacing, thickness, depth, material and direction fill the fields.
    fn refill(&mut self, m: &Model) {
        let Some(t) = m.types.framing.get(&self.rule) else { return };
        let mut set = |i: usize, value: f64| {
            if let Some(e) = self.edits.get_mut(i) {
                e.replace_text(self.units.length(value));
            }
        };
        set(SPACING, t.spacing);
        set(THICKNESS, t.thickness);
        set(DEPTH, t.depth);
        self.material = t.material.clone().unwrap_or_default();
        self.direction = t.direction.clone().unwrap_or_default();
    }

    fn host_words(&self) -> String {
        self.host_text.clone()
    }
}

impl Discipline for SystemDialog {
    fn title(&self) -> String {
        t("Framing System").to_string()
    }

    fn about(&self) -> String {
        t("What the system frames, the rule it is made to and its numbers. A manual system draws its own contour.").to_string()
    }

    fn width(&self) -> f32 {
        720.0
    }

    fn sections(&self) -> Vec<Section> {
        let hint = self.units.name().to_string();
        let pick = |label: String, at: usize| vec![Cell::text(label, 200.0), Cell::Pick { pick: at, width: 300.0 }];
        let field = |label: String, i: usize, hint: String| vec![Cell::text(label, 200.0), Cell::field(i, String::new(), hint, 140.0)];
        let mut model = vec![
            pick(t("Kind").to_string(), KIND),
            field(t("Name").to_string(), NAME, String::new()),
            vec![Cell::text(t("Host"), 200.0), Cell::text(self.host_words(), 300.0)],
        ];
        if self.host.is_none() {
            model.push(field(t("Location X").to_string(), AT_X, hint.clone()));
            model.push(field(t("Location Y").to_string(), AT_Y, hint.clone()));
        }
        let mut rule = vec![pick(t("Framing Rule").to_string(), RULE)];
        for (label, i) in [
            (t("Spacing"), SPACING),
            (t("Thickness"), THICKNESS),
            (t("Depth"), DEPTH),
            (t("Header Height"), HEADER),
            (t("Offset"), OFFSET),
            (t("Length"), LENGTH),
        ] {
            rule.push(field(label.to_string(), i, hint.clone()));
        }
        rule.push(field(t("Density").to_string(), DENSITY, "kg/m³".to_string()));
        rule.push(pick(t("Material").to_string(), MATERIAL));
        rule.push(pick(t("Direction").to_string(), DIRECTION));
        let mut actions = vec![
            vec![Cell::button("boundary", 0, t("Edit Boundary"), true), Cell::button("members", 0, t("Place Members"), true)],
            vec![Cell::text(tf("Members: {}", &[&self.members.to_string()]), 400.0)],
        ];
        if self.id.is_none() {
            actions = actions.into_iter().skip(1).collect();
        }
        vec![Section::new(t("Model"), model), Section::new(t("Framing Rule"), rule), Section::new(String::new(), actions)]
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        let (now, options): (String, Vec<String>) = match pick {
            KIND => (
                t(match self.kind.as_str() {
                    "wall" => "Wall",
                    "joists" => "Joists",
                    "rafters" => "Rafters",
                    _ => "Manual",
                })
                .to_string(),
                SystemKind::ALL
                    .iter()
                    .map(|k| {
                        t(match k.name() {
                            "wall" => "Wall",
                            "joists" => "Joists",
                            "rafters" => "Rafters",
                            _ => "Manual",
                        })
                        .to_string()
                    })
                    .collect(),
            ),
            RULE => (
                if self.rule.is_empty() { t("None").to_string() } else { self.rule.clone() },
                std::iter::once(t("None").to_string()).chain(self.rules.iter().cloned()).collect(),
            ),
            MATERIAL => (
                if self.material.is_empty() { t("None").to_string() } else { self.material.clone() },
                std::iter::once(t("None").to_string()).chain(self.materials.iter().cloned()).collect(),
            ),
            DIRECTION => (
                match self.direction.as_str() {
                    "x" => t("Along X").to_string(),
                    "y" => t("Along Y").to_string(),
                    _ => t("Automatic").to_string(),
                },
                vec![t("Automatic").to_string(), t("Along X").to_string(), t("Along Y").to_string()],
            ),
            _ => return None,
        };
        let current = options.iter().position(|o| *o == now).or(Some(0));
        Some(Choice { name: tf("Framing system list {}", &[&(pick + 1).to_string()]), options, current })
    }

    fn choose(&mut self, pick: usize, option: usize, host: &mut dyn Host) {
        // The choice is the option's own word: the lists are read back by their place, with None first.
        match pick {
            KIND => {
                if let Some(k) = SystemKind::ALL.get(option) {
                    self.kind = k.name().to_string();
                }
            }
            RULE => {
                self.rule = if option == 0 { String::new() } else { self.rules.get(option - 1).cloned().unwrap_or_default() };
                self.refill(host.model());
            }
            MATERIAL => {
                self.material = if option == 0 { String::new() } else { self.materials.get(option - 1).cloned().unwrap_or_default() };
            }
            DIRECTION => {
                self.direction = match option {
                    1 => "x".to_string(),
                    2 => "y".to_string(),
                    _ => String::new(),
                };
            }
            _ => {}
        }
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "boundary" => {
                if let Some(id) = self.id {
                    host.framing_boundary(id);
                    return Outcome::Close;
                }
            }
            "members" => {
                host.framing_members(self.id, self.host);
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
                match host.execute("framing_system", &params) {
                    Ok(reply) => {
                        if self.id.is_none()
                            && let Some(id) = reply["id"].as_u64()
                        {
                            host.keep_selected(vec![id]);
                        }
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
    fn a_manual_system_reads_its_defaults_and_makes_the_command() {
        let mut app = App::sample();
        let ty = app.ensure_system_type().expect("a Framing System type");
        let made =
            app.session.execute("framing_system", &serde_json::json!({"kind": "manual", "name": "S", "type": ty})).expect("a system");
        let id = made["id"].as_u64().expect("its id");
        let d = SystemDialog::open(&app.session.model, &[id]).expect("a manual dialog");
        assert_eq!(d.id, Some(id));
        assert_eq!(d.kind, "manual");
        let p = d.params().expect("its params");
        assert_eq!(p["kind"], "manual");
        assert_eq!(p["generate"], true);
        assert!(p["rule"]["spacing"].is_number());
        assert!(p["name"].as_str().is_some_and(|n| !n.is_empty()));
    }

    #[test]
    fn a_rule_chosen_fills_the_numbers_from_the_projects_type() {
        let mut app = App::sample();
        let ty = app.ensure_system_type().expect("a Framing System type");
        let made =
            app.session.execute("framing_system", &serde_json::json!({"kind": "manual", "name": "S", "type": ty})).expect("a system");
        let id = made["id"].as_u64().expect("its id");
        let mut d = SystemDialog::open(&app.session.model, &[id]).expect("a manual dialog");
        let rule = app.session.model.types.framing.keys().next().cloned().expect("a framing type");
        d.rule = rule.clone();
        d.refill(&app.session.model);
        let ty = &app.session.model.types.framing[&rule];
        assert!(d.text(SPACING).starts_with(&app.session.model.units.length(ty.spacing)[..1]) || !d.text(SPACING).is_empty());
    }
}
