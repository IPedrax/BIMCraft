//! A ramp type's own page (egui's `RampDraft`, beside the type's layers): whether it is solid down to its level or a slab of its layers, its
//! material, and how plans draw it, as a stair type's Graphics: the ways it shows on the level below, its own and the level above, the lines, fill
//! and symbols. The type is the selected ramp's. OK or Apply sends it as one `type` command, which changes the type everywhere it is used.

use bimcraft_core::ids::Id;
use bimcraft_core::model::{Element, Model};
use rune::TextEdit;
use serde_json::json;

use super::stairtype::{ARROWS, CUT_MARKS, WALK_STARTS, WAYS, key_of, usual_style, word};
use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};

/// The lists, by place.
const MATERIAL: usize = 0;
const FILL: usize = 1;
const LINE_VISIBLE: usize = 2;
const LINE_HIDDEN: usize = 3;
const ARROW: usize = 4;
const WALK_START: usize = 5;
const CUT_MARK: usize = 6;
/// The three ways it shows in plan: this and the two after it.
const PLAN: usize = 7;
const PICKS: usize = PLAN + 3;

/// The checks, by the place `press("check", ..)` is given.
const SOLID: usize = 0;
const WALK_ROUNDED: usize = 1;

/// A ramp type as it is being made.
pub struct RampType {
    name: String,
    checks: [bool; 2],
    /// What each list has chosen, as the core's word (a name for the lines, the fill and the material).
    picked: Vec<String>,
    lines: Vec<String>,
    fills: Vec<String>,
    materials: Vec<String>,
    error: Option<String>,
}

impl RampType {
    /// Opens on the type of the ramp selected. Why not, in words.
    pub fn open(m: &Model, selection: &[Id]) -> Result<RampType, String> {
        if let [id] = selection
            && matches!(m.elements.get(*id), Some(Element::Ramp(r)) if r.type_name.is_empty())
        {
            return Err(t("That ramp has no type: it is solid down to its level.").to_string());
        }
        let name = match selection {
            [id] => crate::typeprops::of_element(m, *id).filter(|k| k.category == "ramp").map(|k| k.name),
            _ => None,
        };
        let Some(name) = name else { return Err(t("Select one ramp to edit its type first.").to_string()) };
        let kind = m.types.ramp.get(&name).cloned().unwrap_or_default();
        let plan = |w: &str| key_of(&WAYS, &word(serde_json::to_value(kind.plan).map(|p| p[w].clone()))).to_string();
        let mut picked = vec![String::new(); PICKS];
        picked[MATERIAL] = kind.material.clone();
        picked[FILL] = kind.fill.clone();
        picked[LINE_VISIBLE] = usual_style(m, kind.line_visible.clone(), bimcraft_core::lines::MEDIUM);
        picked[LINE_HIDDEN] = usual_style(m, kind.line_hidden.clone(), bimcraft_core::lines::HIDDEN);
        picked[ARROW] = key_of(&ARROWS, &word(serde_json::to_value(kind.arrow))).to_string();
        picked[WALK_START] = key_of(&WALK_STARTS, &word(serde_json::to_value(kind.walk_start))).to_string();
        picked[CUT_MARK] = key_of(&CUT_MARKS, &word(serde_json::to_value(kind.cut_mark))).to_string();
        for (i, w) in ["below", "same", "above"].into_iter().enumerate() {
            picked[PLAN + i] = plan(w);
        }
        Ok(RampType {
            name,
            checks: [kind.solid, kind.walk_rounded],
            picked,
            lines: m.line_styles.keys().cloned().collect(),
            fills: m.fill_patterns.keys().cloned().collect(),
            materials: m.materials.keys().cloned().collect(),
            error: None,
        })
    }

    /// What the `type` command takes for what is picked.
    pub fn params(&self) -> serde_json::Value {
        json!({
            "category": "ramp", "name": self.name,
            "solid": self.checks[SOLID],
            "material": self.picked[MATERIAL],
            "plan": {"below": self.picked[PLAN], "same": self.picked[PLAN + 1], "above": self.picked[PLAN + 2]},
            "line_visible": self.picked[LINE_VISIBLE], "line_hidden": self.picked[LINE_HIDDEN], "fill": self.picked[FILL],
            "arrow": self.picked[ARROW], "walk_start": self.picked[WALK_START], "cut_mark": self.picked[CUT_MARK],
            "walk_rounded": self.checks[WALK_ROUNDED],
        })
    }

    /// The pairs a list offers: the core's word and what it reads.
    fn pairs(&self, pick: usize) -> Vec<(String, String)> {
        let of = |list: &[(&str, &str)]| list.iter().map(|(k, l)| (k.to_string(), t(l).to_string())).collect();
        let names = |list: &[String], none: bool| -> Vec<(String, String)> {
            none.then(|| (String::new(), String::new())).into_iter().chain(list.iter().map(|n| (n.clone(), n.clone()))).collect()
        };
        match pick {
            MATERIAL => names(&self.materials, true),
            FILL => names(&self.fills, true),
            LINE_VISIBLE | LINE_HIDDEN => names(&self.lines, false),
            ARROW => of(&ARROWS),
            WALK_START => of(&WALK_STARTS),
            CUT_MARK => of(&CUT_MARKS),
            p if (PLAN..PLAN + 3).contains(&p) => of(&WAYS),
            _ => Vec::new(),
        }
    }

    fn apply(&mut self, host: &mut dyn Host) -> bool {
        match host.execute("type", &self.params()) {
            Ok(_) => {
                self.error = None;
                true
            }
            Err(why) => {
                self.error = Some(why);
                false
            }
        }
    }
}

impl Discipline for RampType {
    fn title(&self) -> String {
        tf("Ramp Type: {}", &[&self.name])
    }

    fn about(&self) -> String {
        t("Whether the ramp is solid down to its level or a slab of its layers, and how plans draw ramps of this type.").to_string()
    }

    fn width(&self) -> f32 {
        700.0
    }

    fn sections(&self) -> Vec<Section> {
        let pick = |label: &str, pick: usize| vec![Cell::text(t(label), 220.0), Cell::Pick { pick, width: 300.0 }];
        let check = |label: &str, at: usize| {
            vec![Cell::Check { action: "check", arg: at, label: t(label).to_string(), on: self.checks[at], enabled: true }]
        };
        let mut graphics = Vec::new();
        for (i, label) in ["On the Level Below", "On Its Own Level", "On the Level Above"].into_iter().enumerate() {
            graphics.push(pick(label, PLAN + i));
        }
        for (label, at) in [
            ("Visible Line Style", LINE_VISIBLE),
            ("Hidden Line Style", LINE_HIDDEN),
            ("Fill of the Visible Part", FILL),
            ("Walk Line Arrow", ARROW),
            ("Walk Line Start", WALK_START),
        ] {
            graphics.push(pick(label, at));
        }
        graphics.push(check("Rounded Walk Line", WALK_ROUNDED));
        graphics.push(pick("Cut Mark", CUT_MARK));
        vec![
            Section::new(t("Structure"), vec![check("Solid to Level", SOLID), pick("Solid Material", MATERIAL)]),
            Section::new(t("Graphics"), graphics),
        ]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        let pairs = self.pairs(pick);
        if pairs.is_empty() {
            return None;
        }
        let now = self.picked.get(pick)?;
        let options: Vec<String> =
            pairs.iter().map(|(_, label)| if label.is_empty() { t("None").to_string() } else { label.clone() }).collect();
        Some(Choice {
            name: tf("Ramp type list {}", &[&(pick + 1).to_string()]),
            current: pairs.iter().position(|(k, _)| k == now),
            options,
        })
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        let key = self.pairs(pick).get(option).map(|(k, _)| k.clone());
        if let (Some(key), Some(slot)) = (key, self.picked.get_mut(pick)) {
            *slot = key;
        }
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "check" => {
                if let Some(c) = self.checks.get_mut(arg) {
                    *c = !*c;
                }
            }
            "apply" => {
                self.apply(host);
            }
            "ok" => {
                if self.apply(host) {
                    return Outcome::Close;
                }
            }
            "cancel" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("cancel", t("Cancel"), false), Foot::new("apply", t("Apply"), false), Foot::new("ok", t("OK"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
