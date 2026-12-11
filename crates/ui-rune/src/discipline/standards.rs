//! Manage > Technical Standards (egui's `standards.rs`): the project's drafting standard (NBR, ISO, ANSI, EU, JIS), what each says, and
//! what applying one adapts. Everything shown is the core's own (`TechnicalStandard`), so egui's tables of each standard's pens, margins
//! and folds (strings written in that window) are not repeated here; Apply is the `standard` command.

use bimcraft_core::model::Model;
use bimcraft_core::standards::TechnicalStandard;
use rune::TextEdit;
use serde_json::json;

use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::lang::t;

/// The widest a line of description gets before it wraps, points.
const WIDE: f32 = 540.0;

pub struct Standards {
    /// The project's standard now.
    current: TechnicalStandard,
    /// The one the list is on.
    chosen: TechnicalStandard,
    /// Adapt line weights, object styles and units.
    adapt: [bool; 3],
    said: Option<String>,
    error: Option<String>,
}

impl Standards {
    pub fn open(m: &Model) -> Standards {
        let current = m.standard();
        Standards { current, chosen: current, adapt: [true; 3], said: None, error: None }
    }

    fn line(label: &str, value: &str) -> Vec<Cell> {
        vec![Cell::text(t(label), 150.0), Cell::text(value.to_string(), WIDE - 150.0)]
    }
}

impl Discipline for Standards {
    fn title(&self) -> String {
        t("Technical Standards").to_string()
    }

    fn about(&self) -> String {
        t("The numbers each standard sets (margins, folds, pens) came with a contribution and have not been checked against the standards named.")
            .to_string()
    }

    fn width(&self) -> f32 {
        WIDE + 40.0
    }

    fn sections(&self) -> Vec<Section> {
        let c = self.chosen;
        let now = if c == self.current { t("The project's standard").to_string() } else { String::new() };
        let which = vec![Cell::text(t("Standard"), 150.0), Cell::Pick { pick: 0, width: 280.0 }, Cell::text(now, 160.0)];
        let mut facts = vec![
            Self::line("Region", c.region()),
            Self::line("Governing Body:", c.governing_body()),
            Self::line("Default Sheet Size:", c.default_sheet_size()),
            Self::line("Default units", t(c.default_units().label())),
            Self::line("Projection", c.projection_method().name()),
            Self::line("References", &c.reference_standards().join(", ")),
        ];
        facts.push(vec![Cell::text(c.description(), WIDE)]);
        let adapt = [("Adapt Line Weights", self.adapt[0]), ("Adapt Object Styles", self.adapt[1]), ("Adapt Project Units", self.adapt[2])];
        let checks = adapt
            .iter()
            .enumerate()
            .map(|(i, (label, on))| vec![Cell::Check { action: "adapt", arg: i, label: t(label).to_string(), on: *on, enabled: true }])
            .collect();
        vec![Section::new("", vec![which]), Section::new("", facts), Section::new(t("Apply"), checks)]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        (pick == 0).then(|| Choice {
            name: t("Standard").to_string(),
            options: TechnicalStandard::ALL.iter().map(|s| t(s.label()).to_string()).collect(),
            current: TechnicalStandard::ALL.iter().position(|s| *s == self.chosen),
        })
    }

    fn choose(&mut self, _pick: usize, option: usize, _host: &mut dyn Host) {
        if let Some(s) = TechnicalStandard::ALL.get(option) {
            self.chosen = *s;
            (self.said, self.error) = (None, None);
        }
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "adapt" => {
                if let Some(on) = self.adapt.get_mut(arg) {
                    *on = !*on;
                }
            }
            "apply" => {
                let params = json!({
                    "set": self.chosen.code(),
                    "adapt_line_weights": self.adapt[0],
                    "adapt_object_styles": self.adapt[1],
                    "adapt_units": self.adapt[2],
                });
                match host.execute("standard", &params) {
                    Ok(_) => {
                        self.current = host.model().standard();
                        self.said = Some(t("Applied").to_string());
                        self.error = None;
                    }
                    Err(why) => (self.said, self.error) = (None, Some(crate::forms::cut(&why, 2_000))),
                }
            }
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("close", t("Close"), false), Foot::new("apply", t("Apply"), true)]
    }

    fn notes(&self) -> Vec<String> {
        self.said.iter().cloned().collect()
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::discipline::Kind;

    #[test]
    fn it_opens_on_the_projects_standard_and_apply_sets_the_one_chosen_through_the_command() {
        let mut app = App::sample();
        let now = app.session.model.standard();
        let other = TechnicalStandard::ALL.iter().position(|s| *s != now).expect("another standard");
        assert!(app.open_discipline(Kind::TechnicalStandards));
        let open = app.dialogs.discipline.as_ref().expect("open");
        assert_eq!(open.dialog.choice(0).and_then(|c| c.current), TechnicalStandard::ALL.iter().position(|s| *s == now));
        app.discipline_choose(0, other);
        assert_eq!(app.session.model.standard(), now, "choosing only looks at one");
        app.discipline_press("adapt", 2);
        app.discipline_press("apply", 0);
        assert_eq!(app.session.model.standard(), TechnicalStandard::ALL[other]);
        let open = app.dialogs.discipline.as_ref().expect("still open");
        assert_eq!(open.dialog.notes(), [t("Applied").to_string()]);
        assert!(open.dialog.error().is_none());
    }

    #[test]
    fn each_standard_reads_without_a_panic() {
        let app = App::sample();
        for (i, _) in TechnicalStandard::ALL.iter().enumerate() {
            let mut s = Standards::open(&app.session.model);
            s.chosen = TechnicalStandard::ALL[i];
            assert!(s.sections().iter().all(|sec| !sec.rows.is_empty()));
        }
        assert!(!app.session.model.standard().name().is_empty());
    }
}
