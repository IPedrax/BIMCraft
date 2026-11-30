//! Manage > Building Codes, the first slice (egui's `codes.rs`, 1,800 lines, and `codes/tree.rs`, 3,500): the check, run and its findings
//! listed, and for each of the five disciplines the code in force with its sections and their rules, read from `code_rules`. Nothing here
//! edits a code: choosing one (`set`, `amendments`), a rule's value and the project's own codes are `building_code`'s form, which Find
//! opens. What is left is listed in `docs/areas/rune-ui-dialogs.md`.

use bimcraft_core::ids::Id;
use rune::TextEdit;
use serde_json::{Value, json};

use super::{Cell, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};
use crate::props::names::category;

/// The disciplines of a code, as the `building_code` command names them, and what the tab says.
const DISCIPLINES: [(&str, &str); 5] = [
    ("architectural", "Architectural"),
    ("structural", "Structural"),
    ("electrical", "Electrical"),
    ("mechanical", "Mechanical"),
    ("plumbing", "Plumbing"),
];
/// The most elements whose findings are listed: a project with every stair outside a rule is no list to read.
const MAX_ELEMENTS: usize = 200;
/// The most rules of a section listed.
const MAX_RULES: usize = 80;
/// The most characters of a rule's value shown.
const MAX_VALUE: usize = 90;

/// One element outside a rule and what it broke.
struct Outside {
    id: Id,
    category: String,
    findings: Vec<String>,
}

/// What `code_check` found, as the last run left it.
struct Run {
    outside: Vec<Outside>,
    count: usize,
    /// Whether it was asked of the selection only.
    selected: bool,
}

pub struct CodeCheck {
    /// 0 is the check; 1 to 5 are the disciplines.
    tab: usize,
    /// The check is asked of what is selected, not of the whole project.
    selection_only: bool,
    run: Option<Run>,
    /// What `code_rules` said of each discipline, once its tab has been shown.
    rules: [Option<Value>; 5],
    /// The section of the tab shown whose rules are listed.
    open: Option<usize>,
    error: Option<String>,
}

impl CodeCheck {
    pub fn open() -> CodeCheck {
        CodeCheck { tab: 0, selection_only: false, run: None, rules: Default::default(), open: None, error: None }
    }

    /// The findings of a `code_check` reply, whatever shape it comes in: what is not an element with findings is left out.
    fn read(reply: &Value) -> Vec<Outside> {
        let elements = reply.get("elements").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        elements
            .iter()
            .filter_map(|e| {
                let id = e.get("id").and_then(Value::as_u64)?;
                let category = e.get("category").and_then(Value::as_str).unwrap_or_default().to_string();
                let findings = e.get("findings").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
                let findings: Vec<String> = findings
                    .iter()
                    .filter_map(|f| f.get("message").or_else(|| f.get("rule")).and_then(Value::as_str))
                    .map(str::to_string)
                    .collect();
                Some(Outside { id, category, findings })
            })
            .collect()
    }

    fn check(&mut self, host: &mut dyn Host) {
        let selected = self.selection_only && !host.selection().is_empty();
        let params = if selected { json!({"ids": host.selection()}) } else { json!({}) };
        match host.execute("code_check", &params) {
            Ok(reply) => {
                let count = reply.get("count").and_then(Value::as_u64).map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX));
                self.run = Some(Run { outside: Self::read(&reply), count, selected });
                self.error = None;
            }
            Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
        }
    }

    /// The tab's discipline: its rules asked of the core the first time it is shown.
    fn load(&mut self, host: &mut dyn Host) {
        let Some(i) = self.tab.checked_sub(1) else { return };
        if self.rules.get(i).is_none_or(Option::is_some) {
            return;
        }
        match host.execute("code_rules", &json!({"discipline": DISCIPLINES[i].0})) {
            Ok(reply) => {
                self.rules[i] = Some(reply);
                self.error = None;
            }
            Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
        }
    }

    fn check_tab(&self) -> Vec<Section> {
        let ask = vec![
            Cell::button("run", 0, t("Check"), true),
            Cell::Check { action: "scope", arg: 0, label: t("Selected elements only").to_string(), on: self.selection_only, enabled: true },
        ];
        let mut sections = vec![Section::new("", vec![ask])];
        let Some(run) = &self.run else {
            sections.push(Section::new("", vec![vec![Cell::text(t("Not checked yet"), 520.0)]]));
            return sections;
        };
        if run.outside.is_empty() {
            let said = if run.selected { "Nothing selected is outside a rule" } else { "Nothing is outside a rule" };
            sections.push(Section::new("", vec![vec![Cell::text(t(said), 520.0)]]));
            return sections;
        }
        let total = tf("{} findings in {} elements", &[&run.count.to_string(), &run.outside.len().to_string()]);
        let all = vec![Cell::text(total, 300.0), Cell::button("select_all", 0, t("Select All"), true)];
        sections.push(Section::new("", vec![all]));
        for (i, o) in run.outside.iter().enumerate().take(MAX_ELEMENTS) {
            let mut rows = vec![vec![Cell::button("select", i, t("Select"), true)]];
            for f in &o.findings {
                rows.push(vec![Cell::text(format!("\u{2022} {f}"), 500.0)]);
            }
            sections.push(Section::new(format!("{} {}", category(&o.category, false), o.id), rows));
        }
        if run.outside.len() > MAX_ELEMENTS {
            let more = run.outside.len() - MAX_ELEMENTS;
            sections.push(Section::new("", vec![vec![Cell::text(tf("and {} more", &[&more.to_string()]), 300.0)]]));
        }
        sections
    }

    fn discipline_tab(&self) -> Vec<Section> {
        let Some(reply) = self.tab.checked_sub(1).and_then(|i| self.rules.get(i)).and_then(Option::as_ref) else {
            return vec![Section::new("", vec![vec![Cell::text(t("The code could not be read"), 520.0)]])];
        };
        let text = |key: &str| reply.get(key).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
        let head = tf("Code in force: {} {}", &[&text("code"), &text("edition")]);
        let mut sections = vec![Section::new("", vec![vec![Cell::text(head, 520.0)]])];
        let list = reply.get("sections").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        for (i, s) in list.iter().enumerate() {
            let rules = s.get("rules").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
            let label = s.get("label").and_then(Value::as_str).unwrap_or_default();
            let reference = s.get("reference").and_then(Value::as_bool).unwrap_or(false);
            let name = format!("{label} ({})", rules.len());
            let about = s.get("about").and_then(Value::as_str).unwrap_or_default();
            let mut rows = vec![vec![Cell::button("section", i, name, true)]];
            if self.open == Some(i) {
                if !about.is_empty() {
                    rows.push(vec![Cell::text(about.to_string(), 500.0)]);
                }
                if reference {
                    rows.push(vec![Cell::text(t("A reference: shown and kept, checked by nothing yet"), 500.0)]);
                }
                for r in rules.iter().take(MAX_RULES) {
                    let rule = r.get("rule").and_then(Value::as_str).unwrap_or_default();
                    let value = r.get("value").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
                    let kind = r.get("kind").and_then(Value::as_str).unwrap_or_default();
                    rows.push(vec![
                        Cell::text(rule.to_string(), 180.0),
                        Cell::text(crate::forms::cut(&value, MAX_VALUE), 240.0),
                        Cell::text(kind.to_string(), 90.0),
                    ]);
                }
                if rules.len() > MAX_RULES {
                    rows.push(vec![Cell::text(tf("and {} more", &[&(rules.len() - MAX_RULES).to_string()]), 300.0)]);
                }
            }
            sections.push(Section::new("", rows));
        }
        sections
    }
}

impl Discipline for CodeCheck {
    fn title(&self) -> String {
        t("Building Codes").to_string()
    }

    fn about(&self) -> String {
        t("Where elements are outside the project's codes, and each discipline's code. To choose a code or change a rule, use the building_code form.")
            .to_string()
    }

    fn width(&self) -> f32 {
        620.0
    }

    fn tabs(&self) -> Vec<String> {
        std::iter::once(t("Check")).chain(DISCIPLINES.iter().map(|(_, label)| t(label))).map(str::to_string).collect()
    }

    fn tab(&self) -> usize {
        self.tab
    }

    fn sections(&self) -> Vec<Section> {
        if self.tab == 0 { self.check_tab() } else { self.discipline_tab() }
    }

    fn edit(&self, _i: usize) -> Option<&TextEdit> {
        None
    }

    fn edit_mut(&mut self, _i: usize) -> Option<&mut TextEdit> {
        None
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "tab" => {
                self.tab = arg.min(DISCIPLINES.len());
                self.open = None;
                self.load(host);
            }
            "run" => self.check(host),
            "scope" => self.selection_only = !self.selection_only,
            "select" => {
                if let Some(o) = self.run.as_ref().and_then(|r| r.outside.get(arg)) {
                    host.keep_selected(vec![o.id]);
                }
            }
            "select_all" => {
                if let Some(r) = &self.run {
                    host.keep_selected(r.outside.iter().map(|o| o.id).collect());
                }
            }
            "section" => self.open = if self.open == Some(arg) { None } else { Some(arg) },
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        vec![Foot::new("close", t("Close"), true)]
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

    fn sections(app: &App) -> Vec<Section> {
        app.dialogs.discipline.as_ref().map(|o| o.dialog.sections()).unwrap_or_default()
    }

    fn texts(app: &App) -> Vec<String> {
        sections(app)
            .iter()
            .flat_map(|s| s.rows.iter().flatten())
            .filter_map(|c| match c {
                Cell::Text { text, .. } => Some(text.clone()),
                Cell::Button { label, .. } => Some(label.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_reply_is_read_by_what_it_holds_and_what_is_not_an_element_with_findings_is_left_out() {
        let reply = json!({"elements": [
            {"id": 100_100, "category": "stair", "findings": [{"rule": "riser", "message": "Riser 190 over 180"}, {"rule": "tread"}, 7]},
            {"category": "stair", "findings": []},
            "nonsense",
        ], "count": 2});
        let found = CodeCheck::read(&reply);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id, found[0].findings.clone()), (100_100, vec!["Riser 190 over 180".to_string(), "tread".to_string()]));
        assert!(CodeCheck::read(&json!(null)).is_empty() && CodeCheck::read(&json!({"elements": 3})).is_empty());
    }

    #[test]
    fn the_check_runs_through_the_command_and_a_finding_selects_its_element() {
        let mut app = App::sample();
        assert!(app.open_discipline(Kind::BuildingCodes));
        assert!(texts(&app).iter().any(|s| s == "Not checked yet"), "{:?}", texts(&app));
        app.discipline_press("run", 0);
        assert!(!texts(&app).iter().any(|s| s == "Not checked yet"), "it ran: {:?}", texts(&app));
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.error().is_none()));
        app.discipline_press("scope", 0);
        app.discipline_press("run", 0);
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.error().is_none()), "nothing selected: the whole project");

        // A run with findings, made by hand: its rows, and the elements a press selects.
        let outside = |id: Id| Outside { id, category: "stair".into(), findings: vec!["Riser 190 over 180".into()] };
        let mut c = CodeCheck::open();
        c.run = Some(Run { outside: vec![outside(100_001), outside(100_002)], count: 2, selected: false });
        let titles: Vec<String> = c.sections().into_iter().map(|s| s.title).collect();
        assert!(titles.iter().any(|t| t.ends_with("100001")) && titles.iter().any(|t| t.ends_with("100002")), "{titles:?}");
        c.press("select", 1, &mut app);
        assert_eq!(app.selection, [100_002]);
        c.press("select_all", 0, &mut app);
        assert_eq!(app.selection, [100_001, 100_002]);
        c.press("select", 99, &mut app);
        assert_eq!(app.selection, [100_001, 100_002], "a row that is not there selects nothing");
    }

    #[test]
    fn each_discipline_tab_lists_its_code_and_a_section_opens_to_its_rules() {
        let mut app = App::sample();
        app.open_discipline(Kind::BuildingCodes);
        let tabs = app.dialogs.discipline.as_ref().map(|o| o.dialog.tabs()).unwrap_or_default();
        assert_eq!(tabs.len(), 1 + DISCIPLINES.len());
        for (i, name) in tabs.iter().enumerate().skip(1) {
            app.discipline_press("tab", i);
            let said = texts(&app);
            assert!(said.iter().any(|s| s.starts_with("Code in force")), "{name}: {said:?}");
            assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.error().is_none()), "{name}");
        }
        app.discipline_press("tab", 1);
        let closed = texts(&app).len();
        app.discipline_press("section", 0);
        assert!(texts(&app).len() > closed, "a section opened lists its rules");
        app.discipline_press("section", 0);
        assert_eq!(texts(&app).len(), closed);
        app.discipline_press("tab", 99);
        assert!(app.dialogs.discipline.is_some());
    }
}
