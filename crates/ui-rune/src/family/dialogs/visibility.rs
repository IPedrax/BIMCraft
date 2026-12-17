//! Revit's Family Element Visibility Settings (egui's `visibility.rs`) for the form or the symbol selected: View Specific Display (Plan/RCP,
//! Front/Back, Left/Right, Only shown when cut) and Detail Levels (Coarse, Medium, Fine). Default ticks them as a new element is, OK sends
//! them as one `family` command (a step of the draft's history), Cancel leaves them. A symbol takes only the detail levels, as Revit's
//! symbolic lines have them. What it sets is the core's `family::visibility`: drawing only, never the model's or IFC's.

use bimcraft_core::family::Visibility;
use bimcraft_core::family::visibility::SYMBOL_DEFAULT;
use bimcraft_core::ids::Guid;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::MAX_REFUSAL;
use crate::discipline::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::family::FamilyDoc;
use crate::family::select::Picked;
use crate::forms::cut;
use crate::lang::t;

pub struct Settings {
    /// The patch's key (`form` or `symbol`) and the part's GUID.
    key: &'static str,
    guid: Guid,
    symbol: bool,
    /// What the part has now, and what is ticked.
    base: Visibility,
    ticked: Visibility,
    error: Option<String>,
}

impl Settings {
    /// Opened on the form or symbol selected alone, ticked as it is now (none is Revit's default: everything ticked, a symbol's Medium and
    /// Fine).
    pub fn open(doc: &FamilyDoc) -> Result<Settings, String> {
        let family = doc.family().ok_or_else(|| t("The document has no family.").to_string())?;
        let (key, guid, symbol, now) = match doc.selection.only() {
            Some(Picked::Form(i)) => {
                let f = family.forms.get(i).ok_or_else(|| t("That form is gone.").to_string())?;
                ("form", f.guid, false, f.visibility.unwrap_or_default())
            }
            Some(Picked::Symbol(i)) => {
                let y = family.symbols.get(i).ok_or_else(|| t("That symbol is gone.").to_string())?;
                ("symbol", y.guid, true, y.visibility.unwrap_or(SYMBOL_DEFAULT))
            }
            _ => return Err(t("Select one form or one symbol to set its visibility.").to_string()),
        };
        Ok(Settings { key, guid, symbol, base: now, ticked: now, error: None })
    }

    fn check(&self, action: &'static str, label: &str, on: bool, enabled: bool) -> Cell {
        Cell::Check { action, arg: 0, label: t(label).to_string(), on, enabled }
    }
}

impl Discipline for Settings {
    fn title(&self) -> String {
        t("Family Element Visibility Settings").to_string()
    }

    fn about(&self) -> String {
        t("What a view leaves out stays in the model, its schedules and IFC.").to_string()
    }

    fn width(&self) -> f32 {
        420.0
    }

    fn sections(&self) -> Vec<Section> {
        let (v, plain) = (&self.ticked, !self.symbol);
        let mut display = vec![vec![Cell::text(t("Display in 3D views and:"), 360.0)]];
        display.push(vec![self.check("plan", "Plan/RCP", v.plan, plain)]);
        display.push(vec![self.check("front_back", "Front/Back", v.front_back, plain)]);
        display.push(vec![self.check("left_right", "Left/Right", v.left_right, plain)]);
        display.push(vec![self.check("only_when_cut", "Only shown when cut", v.only_when_cut, plain)]);
        if self.symbol {
            display.push(vec![Cell::text(t("A symbol is drawn only in plan: only its detail levels change"), 360.0)]);
        }
        let levels = vec![vec![
            self.check("coarse", "Coarse", v.coarse, true),
            self.check("medium", "Medium", v.medium, true),
            self.check("fine", "Fine", v.fine, true),
        ]];
        vec![Section::new(t("View Specific Display"), display), Section::new(t("Detail Levels"), levels)]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, _arg: usize, host: &mut dyn Host) -> Outcome {
        self.error = None;
        let v = &mut self.ticked;
        match action {
            "plan" => v.plan = !v.plan,
            "front_back" => v.front_back = !v.front_back,
            "left_right" => v.left_right = !v.left_right,
            "only_when_cut" => v.only_when_cut = !v.only_when_cut,
            "coarse" => v.coarse = !v.coarse,
            "medium" => v.medium = !v.medium,
            "fine" => v.fine = !v.fine,
            "default" => *v = if self.symbol { SYMBOL_DEFAULT } else { Visibility::default() },
            "ok" => {
                // Left as it was when it ticks what it has.
                if self.ticked == self.base {
                    return Outcome::Close;
                }
                let mut part = Map::new();
                part.insert("guid".into(), json!(self.guid));
                // Every key said, so no default left out of the JSON is read as what the part had; a symbol's are its detail levels only.
                let v = self.ticked;
                let mut said = Map::new();
                if !self.symbol {
                    for (key, on) in
                        [("plan", v.plan), ("front_back", v.front_back), ("left_right", v.left_right), ("only_when_cut", v.only_when_cut)]
                    {
                        said.insert(key.into(), json!(on));
                    }
                }
                for (key, on) in [("coarse", v.coarse), ("medium", v.medium), ("fine", v.fine)] {
                    said.insert(key.into(), json!(on));
                }
                part.insert("visibility".into(), Value::Object(said));
                let mut patch = Map::new();
                patch.insert(self.key.into(), Value::Object(part));
                match host.execute("family", &Value::Object(patch)) {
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
        vec![Foot::new("cancel", t("Cancel"), false), Foot::new("default", t("Default"), false), Foot::new("ok", t("OK"), true)]
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
