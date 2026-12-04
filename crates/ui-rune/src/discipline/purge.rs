//! Manage > Purge Unused (PU), egui's `purge.rs`: what nothing in the project uses, by kind, taken out together. The command is `purge`: a
//! dry run lists what the kinds checked would take out, and Purge runs the same. Types and families start checked, as Revit's does.

use bimcraft_core::library::PURGE_KINDS;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};

/// What the window names each kind it can purge (the order of `PURGE_KINDS`).
const LABELS: [&str; 7] = ["Types", "Families", "Materials", "Pictures", "View Filters", "View Templates", "Title Blocks"];
/// The most entries listed: a big project may hold thousands, and the count is the whole.
const MOST_LISTED: usize = 200;

pub struct Purge {
    kinds: [bool; 7],
    /// What the kinds checked would take out: the kind and the name, the first [`MOST_LISTED`].
    listed: Vec<(String, String)>,
    /// How many that is in all.
    count: usize,
    error: Option<String>,
}

impl Purge {
    pub fn open() -> Purge {
        Purge { kinds: [true, true, false, false, false, false, false], listed: Vec::new(), count: 0, error: None }
    }

    fn checked(&self) -> Vec<&'static str> {
        PURGE_KINDS.iter().zip(self.kinds).filter(|(_, on)| *on).map(|(k, _)| *k).collect()
    }

    /// What the checked kinds would take out: a dry run of the command.
    fn relist(&mut self, host: &mut dyn Host) {
        match host.execute("purge", &json!({"kinds": self.checked(), "dry_run": true})) {
            Ok(reply) => {
                let all = reply["removed"].as_array().map(Vec::as_slice).unwrap_or_default();
                self.count = all.len();
                let text = |e: &Value, key: &str| e[key].as_str().unwrap_or_default().to_string();
                self.listed = all.iter().take(MOST_LISTED).map(|e| (text(e, "kind"), text(e, "name"))).collect();
                self.error = None;
            }
            Err(why) => {
                (self.listed, self.count) = (Vec::new(), 0);
                self.error = Some(why);
            }
        }
    }
}

impl Discipline for Purge {
    fn title(&self) -> String {
        t("Purge Unused").to_string()
    }

    fn about(&self) -> String {
        t("Takes out what nothing in the project uses. Each category keeps a type; Undo brings it back.").to_string()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn opened(&mut self, host: &mut dyn Host) {
        self.relist(host);
    }

    fn sections(&self) -> Vec<Section> {
        let kinds = LABELS
            .iter()
            .zip(self.kinds)
            .enumerate()
            .map(|(i, (label, on))| vec![Cell::Check { action: "kind", arg: i, label: t(label).to_string(), on, enabled: true }])
            .collect();
        let mut listed: Vec<Vec<Cell>> =
            self.listed.iter().map(|(kind, name)| vec![Cell::text(format!("{}: {name}", t(kind)), 480.0)]).collect();
        if self.count > self.listed.len() {
            listed.push(vec![Cell::text(tf("and {} more", &[&(self.count - self.listed.len()).to_string()]), 480.0)]);
        }
        if listed.is_empty() {
            listed.push(vec![Cell::text(t("Nothing is unused."), 480.0)]);
        }
        vec![Section::new("", kinds), Section::new(t("Unused"), listed)]
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "kind" => {
                if let Some(on) = self.kinds.get_mut(arg) {
                    *on = !*on;
                    self.relist(host);
                }
            }
            "purge" => match host.execute("purge", &json!({"kinds": self.checked()})) {
                Ok(done) => {
                    let n = done["count"].as_u64().unwrap_or(0);
                    host.say(tf("Purged {} unused.", &[&n.to_string()]));
                    return Outcome::Close;
                }
                Err(why) => self.error = Some(why),
            },
            "cancel" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let mut purge = Foot::new("purge", tf("Purge {}", &[&self.count.to_string()]), true);
        purge.on = self.count > 0;
        vec![purge, Foot::new("cancel", t("Cancel"), false)]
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
    use crate::library::{self, Source};

    fn materials(app: &App) -> Vec<String> {
        library::entries(&app.session.model, Source::Materials).into_iter().map(|(name, _)| name).collect()
    }

    fn rows(app: &App) -> Vec<String> {
        let d = &app.dialogs.discipline.as_ref().expect("the dialog").dialog;
        d.sections()
            .iter()
            .flat_map(|s| &s.rows)
            .flatten()
            .filter_map(|c| match c {
                Cell::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_kind_checked_lists_what_it_would_take_out_and_purge_takes_it_out_in_one_undo_step() {
        let mut app = App::sample();
        assert!(app.session.execute("material", &json!({"name": "Spare Mat", "color": "#112233"})).is_ok());
        assert!(app.open_discipline(Kind::PurgeUnused));
        assert!(rows(&app).iter().all(|r| !r.contains("Spare Mat")), "materials start unchecked, as Revit's does");
        app.discipline_press("kind", 2);
        assert!(rows(&app).iter().any(|r| r.contains("Spare Mat")), "{:?}", rows(&app));
        let foot = |app: &App| {
            app.dialogs.discipline.as_ref().map(|o| o.dialog.foot().into_iter().map(|f| (f.action, f.label, f.on)).collect::<Vec<_>>())
        };
        let before = foot(&app).expect("a foot");
        assert!(before[0].2 && before[0].1.starts_with("Purge "), "{before:?}");
        app.discipline_press("kind", 99);
        assert!(!app.discipline_press("purge", 0), "Purge closes the dialog");
        assert!(!materials(&app).contains(&"Spare Mat".to_string()), "gone");
        assert!(app.message.is_none() || app.message.as_deref().is_some_and(|m| m.starts_with("Purged ")), "{:?}", app.message);
        assert!(app.undo());
        assert!(materials(&app).contains(&"Spare Mat".to_string()), "one Undo brings it back");
    }

    #[test]
    fn with_nothing_unused_the_list_says_so_and_purge_cannot_be_pressed() {
        let mut app = App::sample();
        assert!(app.open_discipline(Kind::PurgeUnused));
        assert!(!app.discipline_press("purge", 0), "types and families, which leaves none unused");
        assert!(app.open_discipline(Kind::PurgeUnused));
        assert!(rows(&app).iter().any(|r| r == "Nothing is unused."), "{:?}", rows(&app));
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.foot().iter().any(|f| f.action == "purge" && !f.on)));
        assert!(!app.discipline_press("cancel", 0), "Cancel closes it");
    }
}
