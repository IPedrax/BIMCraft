//! Manage > Run Script: a script of commands, one a line as the command line and agents write them (`id {json params}`, `#` a comment), tried
//! first and then run on the open project. Try is the core's dry run: what it would make, change and take away, and the warnings it would leave,
//! with the project untouched. Run is all or nothing and one undo step, `Script`, and only after the same dry run passes, so a script never
//! opens, saves or replaces the project behind the window's back. egui's `script.rs` is the model.

use rune::TextEdit;
use serde_json::Value;

use super::{Cell, Discipline, Foot, Host, Outcome, Section, typed};
use crate::lang::{t, tf};

/// What a dry run's reply says in a line: how many elements it would make, change and take away, whether it would change anything else, and
/// the warnings the model would have.
pub fn summary(dry: &Value) -> String {
    let n = |k: &str| dry[k].as_array().map_or(0, Vec::len).to_string();
    let mut s = tf("Would make {}, change {} and remove {} elements.", &[&n("made"), &n("changed"), &n("removed")]);
    if dry["other_changes"].as_bool() == Some(true) {
        s.push(' ');
        s.push_str(t("It changes the project's settings or library too."));
    }
    let warnings = dry["warnings"].as_array().map_or(0, Vec::len);
    if warnings > 0 {
        s.push(' ');
        s.push_str(&tf("The project would then have {} warnings.", &[&warnings.to_string()]));
    }
    s
}

/// Whether a script has a command in it: a line that is neither blank nor a comment.
fn any(text: &str) -> bool {
    text.lines().any(|l| !l.trim().is_empty() && !l.trim().starts_with('#'))
}

/// The Run Script dialog: the script as typed or pasted, and what the last Try said of it.
pub struct Script {
    edit: TextEdit,
    /// The script the last Try was of and what it found: said only while the text is still that script's.
    tried: Option<(String, String)>,
    error: Option<String>,
}

impl Script {
    pub fn open() -> Script {
        let mut edit = TextEdit::new("");
        // The text box takes the keys when the dialog opens.
        edit.focused = true;
        Script { edit, tried: None, error: None }
    }
}

impl Discipline for Script {
    fn title(&self) -> String {
        t("Run Script").to_string()
    }

    fn width(&self) -> f32 {
        680.0
    }

    fn sections(&self) -> Vec<Section> {
        vec![Section::new(
            t("Commands, one a line (id {json params}; # starts a comment):"),
            vec![
                vec![Cell::Area {
                    edit: 0,
                    name: t("Script").to_string(),
                    hint: "wall {\"points\": [[0, 0], [5000, 0]]}".to_string(),
                    width: 640.0,
                    rows: 10,
                }],
                vec![Cell::text(t("Try shows what it would do and changes nothing. Run does it as one undo step."), 640.0)],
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
        let text = typed(&self.edit);
        match action {
            "try" => match host.script_try(&text) {
                Ok(dry) => {
                    self.tried = Some((text, summary(&dry)));
                    self.error = None;
                }
                Err(why) => (self.tried, self.error) = (None, Some(why)),
            },
            "run" => {
                // Run goes ahead only once the dry run passes: the same one Try makes.
                let done = host.script_try(&text).and_then(|dry| host.script_run(&text).map(|made| (dry, made.len())));
                match done {
                    Ok((dry, lines)) => {
                        host.say(tf("Ran {} lines as one undo step. {}", &[&lines.to_string(), &summary(&dry)]));
                        return Outcome::Close;
                    }
                    Err(why) => (self.tried, self.error) = (None, Some(why)),
                }
            }
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let on = any(&self.edit.text);
        vec![
            Foot { on, ..Foot::new("try", t("Try"), false) },
            Foot { on, ..Foot::new("run", t("Run"), false) },
            Foot::new("close", t("Close"), true),
        ]
    }

    fn notes(&self) -> Vec<String> {
        match &self.tried {
            Some((script, said)) if *script == self.edit.text => vec![said.clone()],
            _ => Vec::new(),
        }
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
