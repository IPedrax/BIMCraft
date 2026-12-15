//! Frame's rule: the small list of the project's framing rules shown when there is more than one, as Revit's Frame asks. The rule
//! chosen is remembered in the window until it closes, so the next Frame uses it without asking.

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::framing;
use crate::lang::{t, tf};
use bimcraft_core::model::Model;

pub struct FrameRule {
    rules: Vec<String>,
    pick: usize,
    error: Option<String>,
}

impl FrameRule {
    pub fn open(m: &Model) -> Result<FrameRule, String> {
        let rules = framing::rules(m);
        if rules.is_empty() {
            return Err(t("The project has no framing rule yet: Frame makes one.").to_string());
        }
        Ok(FrameRule { rules, pick: 0, error: None })
    }
}

impl Discipline for FrameRule {
    fn title(&self) -> String {
        t("Frame").to_string()
    }

    fn about(&self) -> String {
        t("Which framing rule the selected walls, floors and roofs are framed to.").to_string()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn sections(&self) -> Vec<Section> {
        vec![Section::new(
            t("Framing Rule"),
            vec![
                vec![Cell::text(t("Framing Rule"), 200.0), Cell::Pick { pick: 0, width: 280.0 }],
                vec![Cell::text(tf("The rule picked stays for this window's Frame.", &[]), 480.0)],
            ],
        )]
    }

    fn edit(&self, _i: usize) -> Option<&rune::TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut rune::TextEdit> {
        None
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        if pick != 0 {
            return None;
        }
        Some(Choice { name: t("Framing Rule").to_string(), options: self.rules.clone(), current: Some(self.pick) })
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        if pick == 0 && option < self.rules.len() {
            self.pick = option;
        }
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "ok" => {
                let Some(rule) = self.rules.get(self.pick).cloned() else { return Outcome::Keep };
                let ids: Vec<bimcraft_core::ids::Id> = host.selection().to_vec();
                let count = ids.len().to_string();
                match host.execute("frame", &serde_json::json!({"ids": ids, "type": rule})) {
                    Ok(done) => {
                        host.framing_chose_rule(&rule);
                        let members = done["members"].as_u64().unwrap_or(0).to_string();
                        host.say(tf("{} framed as {}: {} members.", &[&count, &rule, &members]));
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
