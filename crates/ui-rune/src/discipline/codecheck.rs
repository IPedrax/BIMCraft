//! Manage > Building Codes (egui's `codes.rs`, 1,800 lines, and `codes/tree.rs`, 3,500). Slice 1: the check, run and its findings listed.
//! Slice 2: for each of the five disciplines the base code chosen from the codes there are and the amendments laid over it, added and taken
//! away (`building_code` `set` and `amendments`). Slice 3: its sections opened to their rules, each with where it comes from and its kind,
//! a number or a text typed over for this project and a yes or no ticked, applied together (`rules`), a section's changes taken away
//! (`reset`). Slice 5, the Overview tab: a region preset that sets all five (one undo step), each discipline's code in short, and the
//! site's numbers (`site_climate`). Slice 6: a tab's code saved under a name or an amendment made (`save`, `create`), codes imported
//! from an XML file and written to one (`building_code_import`, `building_code_export`). A table or a list is shown and not edited
//! here. What is left is listed in `docs/areas/rune-ui-dialogs.md`.

use bimcraft_core::codes::{self, Discipline as Area};
use bimcraft_core::ids::Id;
use bimcraft_core::model::Model;
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::ruletree::Tree;
use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section, typed};
use crate::lang::{t, tf};
use crate::props::names::category;

/// The disciplines of a code, as the `building_code` command names them, and what the tab says. Their order is `Area::ALL`'s.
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
/// The boxes before the rules' (or the site's): the name a code is saved under and the name of a new amendment.
const FIRST: usize = 2;
/// The place of the first box of a rule's form (`ruletree.rs`) among the dialog's boxes.
const TREE: usize = 10_000;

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

/// A code the project may choose, as the library or the project has it.
struct Offer {
    code: String,
    label: String,
    /// The code it is laid over: empty for a base.
    amends: String,
    /// One of the project's own (saved, made or imported), which can be taken away; BIMCraft's cannot.
    own: bool,
}

/// The codes of one discipline, and the ones the project holds now.
struct Catalogue {
    bases: Vec<Offer>,
    amendments: Vec<Offer>,
    base: String,
    /// The amendments over the base, in the order they win.
    held: Vec<String>,
}

impl Catalogue {
    fn read(m: &Model, d: Area) -> Catalogue {
        let (mut bases, mut amendments) = (Vec::new(), Vec::new());
        for (k, own) in m.codes.all(d) {
            let label = if k.edition.is_empty() { k.name.clone() } else { format!("{} ({})", k.name, k.edition) };
            let offer = Offer { code: k.code.clone(), label, amends: k.amends.clone(), own };
            if k.amends.is_empty() { bases.push(offer) } else { amendments.push(offer) }
        }
        let held = m.codes.layers(d).iter().skip(1).map(|k| k.code.clone()).collect();
        Catalogue { bases, amendments, base: m.codes.base(d).code.clone(), held }
    }

    /// The amendments that could be added: not held, and over the base or over one that is.
    fn addable(&self) -> Vec<&Offer> {
        let held = |code: &str| self.held.iter().any(|h| h == code);
        self.amendments.iter().filter(|o| !held(&o.code) && (o.amends == self.base || held(&o.amends))).collect()
    }

    /// Of `list`, the amendments that still stand over `base` once the ones before them do.
    fn standing(&self, base: &str, list: &[String]) -> Vec<String> {
        let mut kept: Vec<String> = Vec::new();
        for a in list {
            let over = self.amendments.iter().find(|o| o.code == *a).map_or("", |o| o.amends.as_str());
            if over == base || kept.iter().any(|k| k == over) {
                kept.push(a.clone());
            }
        }
        kept
    }

    /// Whether the code is one of the project's own.
    fn is_own(&self, code: &str) -> bool {
        self.amendments.iter().chain(&self.bases).any(|o| o.own && o.code == code)
    }

    fn label_of(&self, code: &str) -> String {
        self.amendments.iter().chain(&self.bases).find(|o| o.code == code).map_or_else(|| code.to_string(), |o| o.label.clone())
    }
}

/// What is typed for a rule of the open section.
enum Draft {
    /// A number or a text: the place of its box.
    Typed(usize),
    /// A yes or no, as it is ticked now.
    Flag(bool),
    /// A table or a list: shown, not edited here.
    Fixed,
}

/// A rule of the open section as `code_rules` listed it, and what is typed for it.
struct Row {
    name: String,
    value: Value,
    /// `base`, `amendment`, `library` or `project`: where it comes from.
    layer: String,
    source: String,
    kind: String,
    draft: Draft,
}

/// A rule's value as it is typed: a whole number without its `.0`.
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.is_finite() && (x - x.round()).abs() < 1e-9 && x.abs() < 1e15 => format!("{x:.0}"),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

/// What was typed for a rule that was `was`: the new value, none when it says what the rule says already, or why it is no value.
fn typed_value(was: &Value, text: &str) -> Result<Option<Value>, String> {
    match was {
        Value::Number(n) => {
            let x: f64 = match text.trim().replace(',', ".").parse() {
                Ok(x) if f64::is_finite(x) => x,
                _ => return Err(tf("{} is not a number", &[text.trim()])),
            };
            Ok(if n.as_f64().is_some_and(|w| (w - x).abs() < 1e-9) { None } else { Some(json!(x)) })
        }
        Value::String(s) => Ok((s != text).then(|| json!(text))),
        _ => Ok(None),
    }
}

pub struct CodeCheck {
    /// 0 is the check; 1 to 5 are the disciplines.
    tab: usize,
    /// The check is asked of what is selected, not of the whole project.
    selection_only: bool,
    run: Option<Run>,
    /// What `code_rules` said of each discipline, once its tab has been shown.
    rules: [Option<Value>; 5],
    /// The codes of the tab's discipline and the ones the project holds.
    cat: Option<Catalogue>,
    /// The Overview's: what each discipline holds, in `Area::ALL`'s order, and what `site_climate` said.
    cats: Vec<Catalogue>,
    site: Value,
    /// The name the tab's code would be saved under, and the name of an amendment to make.
    save_as: TextEdit,
    new_amend: TextEdit,
    /// The section of the tab shown whose rules are listed, its key, its rules and the boxes typed in for them.
    open: Option<usize>,
    key: String,
    rows: Vec<Row>,
    edits: Vec<TextEdit>,
    /// The rule being edited as a form (a table, a list of cards, an object), and its name.
    tree: Option<Tree>,
    tree_rule: String,
    said: Option<String>,
    error: Option<String>,
}

impl CodeCheck {
    pub fn open() -> CodeCheck {
        CodeCheck {
            tab: 0,
            selection_only: false,
            run: None,
            rules: Default::default(),
            cat: None,
            cats: Vec::new(),
            site: Value::Null,
            save_as: TextEdit::new(""),
            new_amend: TextEdit::new(""),
            open: None,
            key: String::new(),
            rows: Vec::new(),
            edits: Vec::new(),
            tree: None,
            tree_rule: String::new(),
            said: None,
            error: None,
        }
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

    /// The tab's discipline.
    fn area(&self) -> Option<Area> {
        self.tab.checked_sub(1).and_then(|i| Area::ALL.get(i).copied())
    }

    /// What `code_rules` said of the tab's discipline.
    fn reply(&self) -> Option<&Value> {
        self.tab.checked_sub(1).and_then(|i| self.rules.get(i)).and_then(Option::as_ref)
    }

    /// The tab's discipline: its codes read from the project, and its rules asked of the core the first time it is shown.
    fn load(&mut self, host: &mut dyn Host) {
        let Some(d) = self.area() else {
            self.cat = None;
            if self.tab > DISCIPLINES.len() {
                self.load_overview(host);
            }
            return;
        };
        self.cat = Some(Catalogue::read(host.model(), d));
        let i = self.tab - 1;
        if self.rules.get(i).is_none_or(Option::is_some) {
            return;
        }
        match host.execute("code_rules", &json!({"discipline": d.key()})) {
            Ok(reply) => {
                self.rules[i] = Some(reply);
                self.error = None;
            }
            Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
        }
    }

    /// The Overview: what each discipline holds, and the site's numbers asked of the core, one box for each.
    fn load_overview(&mut self, host: &mut dyn Host) {
        self.cats = Area::ALL.iter().map(|d| Catalogue::read(host.model(), *d)).collect();
        match host.execute("site_climate", &json!({})) {
            Ok(site) => {
                self.edits = Self::site_fields()
                    .iter()
                    .map(|(key, _)| TextEdit::new(site.get(*key).filter(|v| !v.is_null()).map(shown).unwrap_or_default()))
                    .collect();
                self.site = site;
            }
            Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
        }
    }

    /// The site's numbers, then its texts: the key `site_climate` has them under and the unit of a number.
    fn site_fields() -> Vec<(&'static str, &'static str)> {
        let numbers = codes::SITE_NUMBERS.iter().filter(|(k, ..)| *k != "_").map(|(k, unit, ..)| (*k, *unit));
        numbers.chain(codes::SITE_TEXTS.iter().map(|(k, _)| (*k, ""))).collect()
    }

    /// The site's boxes that are not what the core has: a number or text, or null where it was emptied; or why a box is no number.
    fn site_changes(&self) -> Result<Map<String, Value>, String> {
        let mut out = Map::new();
        for (i, (key, _)) in Self::site_fields().into_iter().enumerate() {
            let typed = self.edits.get(i).map(typed).unwrap_or_default();
            let text = typed.trim();
            let was = self.site.get(key).filter(|v| !v.is_null());
            if text.is_empty() {
                if was.is_some() {
                    out.insert(key.to_string(), Value::Null);
                }
                continue;
            }
            let new = if codes::SITE_NUMBERS.iter().any(|(k, ..)| *k == key) {
                match text.replace(',', ".").parse::<f64>() {
                    Ok(x) if x.is_finite() => json!(x),
                    _ => return Err(format!("{key}: {}", tf("{} is not a number", &[text]))),
                }
            } else {
                json!(text)
            };
            let same = was.is_some_and(|w| match (w.as_f64(), new.as_f64()) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                _ => *w == new,
            });
            if !same {
                out.insert(key.to_string(), new);
            }
        }
        Ok(out)
    }

    /// Everything asked of the core again: the project's codes changed under all the tabs.
    fn refresh_all(&mut self, host: &mut dyn Host) {
        self.rules = Default::default();
        self.close_section();
        self.load(host);
    }

    /// The region preset whose codes the five disciplines hold, if one's.
    fn region(&self) -> Option<usize> {
        codes::presets().iter().position(|p| {
            self.cats.len() == Area::ALL.len()
                && Area::ALL.iter().zip(&self.cats).all(|(d, cat)| {
                    let pick = p.choices.get(d);
                    let code = pick.map_or_else(|| codes::default_of(*d).code.clone(), |k| k.code.clone());
                    cat.base == code && cat.held == pick.map(|k| k.amendments.clone()).unwrap_or_default()
                })
        })
    }

    /// The section's key, its rules as listed and the boxes for the ones typed over, from a `code_rules` reply.
    fn read_rows(reply: &Value, i: usize) -> (String, Vec<Row>, Vec<TextEdit>) {
        let sections = reply.get("sections").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let Some(s) = sections.get(i) else { return (String::new(), Vec::new(), Vec::new()) };
        let key = s.get("section").and_then(Value::as_str).unwrap_or_default().to_string();
        let list = s.get("rules").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let (mut rows, mut edits) = (Vec::new(), Vec::new());
        for r in list.iter().take(MAX_RULES) {
            let text = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
            let value = r.get("value").cloned().unwrap_or(Value::Null);
            let draft = match &value {
                Value::Number(_) | Value::String(_) => {
                    edits.push(TextEdit::new(shown(&value)));
                    Draft::Typed(edits.len() - 1)
                }
                Value::Bool(on) => Draft::Flag(*on),
                _ => Draft::Fixed,
            };
            let layer = r.get("from").and_then(|f| f.get("layer")).and_then(Value::as_str).unwrap_or_default().to_string();
            rows.push(Row { name: text("rule"), value, layer, source: text("source"), kind: text("kind"), draft });
        }
        (key, rows, edits)
    }

    /// Section `i` of the tab opened to its rules.
    fn open_section(&mut self, i: usize) {
        (self.tree, self.tree_rule) = (None, String::new());
        let (key, rows, edits) = self.reply().map(|r| Self::read_rows(r, i)).unwrap_or_default();
        (self.open, self.key, self.rows, self.edits) = (Some(i), key, rows, edits);
    }

    fn close_section(&mut self) {
        (self.tree, self.tree_rule) = (None, String::new());
        (self.open, self.key) = (None, String::new());
        self.rows.clear();
        self.edits.clear();
    }

    /// The rules typed or ticked away from what is in force, by name; or the first thing typed that is no value.
    fn changes(&self) -> Result<Map<String, Value>, String> {
        let mut out = Map::new();
        for r in &self.rows {
            match r.draft {
                Draft::Typed(i) => {
                    let text = self.edits.get(i).map(typed).unwrap_or_default();
                    if let Some(v) = typed_value(&r.value, &text).map_err(|why| format!("{}: {why}", r.name))? {
                        out.insert(r.name.clone(), v);
                    }
                }
                Draft::Flag(on) => {
                    if r.value.as_bool() != Some(on) {
                        out.insert(r.name.clone(), json!(on));
                    }
                }
                Draft::Fixed => {}
            }
        }
        Ok(out)
    }

    /// `params` asked of `building_code`: the tab asks the core for its codes and rules again, and `keep_open` has the section that was
    /// open opened again. A refusal is said in the dialog.
    fn change(&mut self, params: Value, keep_open: bool, host: &mut dyn Host) -> bool {
        match host.execute("building_code", &params) {
            Ok(_) => {
                let open = self.open;
                self.close_section();
                if let Some(slot) = self.tab.checked_sub(1).and_then(|i| self.rules.get_mut(i)) {
                    *slot = None;
                }
                self.load(host);
                if keep_open && let Some(i) = open {
                    self.open_section(i);
                }
                (self.said, self.error) = (Some(t("Applied").to_string()), None);
                true
            }
            Err(why) => {
                (self.said, self.error) = (None, Some(crate::forms::cut(&why, 2_000)));
                false
            }
        }
    }

    /// Where a rule comes from, in words.
    fn origin(layer: &str) -> String {
        match layer {
            "base" => t("Code").to_string(),
            "amendment" => t("Amendment").to_string(),
            "library" => t("Library").to_string(),
            "project" => t("Project").to_string(),
            _ => String::new(),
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

    /// The base code, the amendments over it and the one that could be added.
    fn code_section(&self) -> Option<Section> {
        let cat = self.cat.as_ref()?;
        let mut base = vec![Cell::text(t("Base code"), 120.0), Cell::Pick { pick: 0, width: 420.0 }];
        // One of the project's own can be taken away: the project keeps its rules, as its own, over the code it was based on.
        if cat.is_own(&cat.base) {
            base.push(Cell::button("delete_code", 0, t("Delete"), true));
        }
        let mut rows = vec![base];
        for (j, code) in cat.held.iter().enumerate() {
            let mut line = vec![
                Cell::text(t("Amendment"), 120.0),
                Cell::text(cat.label_of(code), 420.0),
                Cell::button("unamend", j, t("Remove"), true),
            ];
            if cat.is_own(code) {
                line.push(Cell::button("delete_code", j + 1, t("Delete"), true));
            }
            rows.push(line);
        }
        if !cat.addable().is_empty() {
            rows.push(vec![Cell::text(t("Add amendment"), 120.0), Cell::Pick { pick: 1, width: 420.0 }]);
        }
        rows.push(vec![
            Cell::text(t("New amendment"), 120.0),
            Cell::field(1, t("New amendment"), t("A name"), 300.0),
            Cell::button("create", 0, t("Create"), true),
        ]);
        rows.push(vec![
            Cell::text(t("Save as"), 120.0),
            Cell::field(0, t("Save as"), t("A name"), 300.0),
            Cell::button("save", 0, t("Save"), true),
            Cell::open("import", 0, t("Import…"), true, &["xml"]),
        ]);
        Some(Section::new("", rows))
    }

    /// The rows of the open section: each rule with its value (a box, a tick or words), where it comes from and its kind, and its source.
    fn rule_rows(&self) -> Vec<Vec<Cell>> {
        let mut out = Vec::new();
        for (i, r) in self.rows.iter().enumerate() {
            let value = match r.draft {
                Draft::Typed(e) => Cell::field(FIRST + e, r.name.clone(), "", 130.0),
                Draft::Flag(on) => Cell::Check { action: "flag", arg: i, label: t("Yes").to_string(), on, enabled: true },
                Draft::Fixed => Cell::text(crate::forms::cut(&shown(&r.value), MAX_VALUE), 130.0),
            };
            let mut line =
                vec![Cell::text(r.name.clone(), 170.0), value, Cell::text(Self::origin(&r.layer), 90.0), Cell::text(r.kind.clone(), 90.0)];
            // A table, a list of cards or an object is edited as a form of its own.
            if matches!(r.draft, Draft::Fixed) {
                line.push(Cell::button("edit_rule", i, t("Edit…"), true));
            }
            out.push(line);
            if !r.source.is_empty() {
                out.push(vec![Cell::text(format!("    {}", r.source), 520.0)]);
            }
        }
        out
    }

    /// The Overview: the region preset, what each discipline holds (each opens its tab), and the site's numbers.
    fn overview_tab(&self) -> Vec<Section> {
        let preset = vec![
            Cell::text(t("Region preset"), 120.0),
            Cell::Pick { pick: 2, width: 300.0 },
            Cell::open("import", 0, t("Import…"), true, &["xml"]),
        ];
        let mut sections = vec![Section::new("", vec![preset])];
        let mut held = Vec::new();
        for (i, (cat, (_, label))) in self.cats.iter().zip(DISCIPLINES.iter()).enumerate() {
            let mut line = cat.label_of(&cat.base);
            for code in &cat.held {
                line = format!("{line} + {}", cat.label_of(code));
            }
            held.push(vec![Cell::button("tab", i + 1, t(label), true), Cell::text(line, 480.0)]);
        }
        sections.push(Section::new("", held));
        let mut site = Vec::new();
        for (i, (key, unit)) in Self::site_fields().into_iter().enumerate() {
            let name = if unit.is_empty() { key.to_string() } else { format!("{key} ({unit})") };
            site.push(vec![Cell::text(name.clone(), 200.0), Cell::field(FIRST + i, name, "", 160.0)]);
        }
        sections.push(Section::new(t("Site and Climate"), site));
        sections
    }

    fn discipline_tab(&self) -> Vec<Section> {
        let Some(reply) = self.reply() else {
            return vec![Section::new("", vec![vec![Cell::text(t("The code could not be read"), 520.0)]])];
        };
        let text = |key: &str| reply.get(key).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
        let head = tf("Code in force: {} {}", &[&text("code"), &text("edition")]);
        let mut sections = vec![Section::new("", vec![vec![Cell::text(head, 520.0)]])];
        sections.extend(self.code_section());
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
                rows.extend(self.rule_rows());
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
        t("Where elements are outside the project's codes, and each discipline's code: choose it, lay amendments over it and change a rule for this project. A table or a list is shown here, not edited.")
            .to_string()
    }

    fn width(&self) -> f32 {
        700.0
    }

    fn tabs(&self) -> Vec<String> {
        let labels = DISCIPLINES.iter().map(|(_, label)| t(label));
        std::iter::once(t("Check")).chain(labels).chain(std::iter::once(t("Overview"))).map(str::to_string).collect()
    }

    fn tab(&self) -> usize {
        self.tab
    }

    fn sections(&self) -> Vec<Section> {
        if let Some(tree) = &self.tree {
            let mut rows = tree.rows();
            if tree.partial {
                rows.push(vec![Cell::text(t("Only the first boxes are shown: the rest of the rule is kept as it is."), 560.0)]);
            }
            return vec![Section::new(tf("{}: {}", &[&self.key, &self.tree_rule]), rows)];
        }
        match self.tab {
            0 => self.check_tab(),
            t if t > DISCIPLINES.len() => self.overview_tab(),
            _ => self.discipline_tab(),
        }
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        match i {
            0 => Some(&self.save_as),
            1 => Some(&self.new_amend),
            n if n >= TREE => self.tree.as_ref().and_then(|tree| tree.edits.get(n - TREE)),
            _ => self.edits.get(i - FIRST),
        }
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        match i {
            0 => Some(&mut self.save_as),
            1 => Some(&mut self.new_amend),
            n if n >= TREE => self.tree.as_mut().and_then(|tree| tree.edits.get_mut(n - TREE)),
            _ => self.edits.get_mut(i - FIRST),
        }
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        if pick == 2 {
            return Some(Choice {
                name: t("Region preset").to_string(),
                options: codes::presets().iter().map(|p| t(&p.name).to_string()).collect(),
                current: self.region(),
            });
        }
        let cat = self.cat.as_ref()?;
        match pick {
            0 => Some(Choice {
                name: t("Base code").to_string(),
                options: cat.bases.iter().map(|o| o.label.clone()).collect(),
                current: cat.bases.iter().position(|o| o.code == cat.base),
            }),
            1 => Some(Choice {
                name: t("Add amendment").to_string(),
                options: cat.addable().iter().map(|o| o.label.clone()).collect(),
                current: None,
            }),
            _ => None,
        }
    }

    fn choose(&mut self, pick: usize, option: usize, host: &mut dyn Host) {
        if pick == 2 {
            // A region sets all five disciplines, as one undo step.
            let Some(p) = codes::presets().get(option) else { return };
            let commands: Vec<(&'static str, Value)> = Area::ALL
                .iter()
                .map(|d| {
                    let pick = p.choices.get(d);
                    let code = pick.map_or_else(|| codes::default_of(*d).code.clone(), |k| k.code.clone());
                    let amendments = pick.map(|k| k.amendments.clone()).unwrap_or_default();
                    ("building_code", json!({"discipline": d.key(), "set": code, "amendments": amendments}))
                })
                .collect();
            match host.batch("Region preset", &commands) {
                Ok(_) => {
                    self.refresh_all(host);
                    (self.said, self.error) = (Some(t("Applied").to_string()), None);
                }
                Err(why) => (self.said, self.error) = (None, Some(crate::forms::cut(&why, 2_000))),
            }
            return;
        }
        let Some(d) = self.area() else { return };
        let params = {
            let Some(cat) = self.cat.as_ref() else { return };
            match pick {
                0 => {
                    let Some(o) = cat.bases.get(option).filter(|o| o.code != cat.base) else { return };
                    json!({"discipline": d.key(), "set": o.code, "amendments": cat.standing(&o.code, &cat.held)})
                }
                1 => {
                    let Some(o) = cat.addable().get(option).copied() else { return };
                    let mut list = cat.held.clone();
                    list.push(o.code.clone());
                    json!({"discipline": d.key(), "amendments": list})
                }
                _ => return,
            }
        };
        self.change(params, false, host);
    }

    fn picked(&mut self, action: &str, _arg: usize, path: std::path::PathBuf, host: &mut dyn Host) -> Outcome {
        if action == "import" {
            let params = json!({"path": path.to_string_lossy(), "set": true});
            match host.execute("building_code_import", &params) {
                Ok(_) => {
                    self.refresh_all(host);
                    (self.said, self.error) = (Some(t("Applied").to_string()), None);
                }
                Err(why) => (self.said, self.error) = (None, Some(crate::forms::cut(&why, 2_000))),
            }
        }
        Outcome::Keep
    }

    fn saved(&mut self, action: &str, path: std::path::PathBuf, host: &mut dyn Host) -> Outcome {
        if action == "export" {
            let mut params = json!({"path": path.to_string_lossy()});
            match self.area() {
                Some(d) => params["discipline"] = json!(d.key()),
                None => params["all"] = json!(true),
            }
            match host.execute("building_code_export", &params) {
                Ok(_) => (self.said, self.error) = (Some(t("Exported").to_string()), None),
                Err(why) => (self.said, self.error) = (None, Some(crate::forms::cut(&why, 2_000))),
            }
        }
        Outcome::Keep
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        (self.said, self.error) = (None, None);
        match action {
            "tab" => {
                self.tab = arg.min(DISCIPLINES.len() + 1);
                self.close_section();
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
            "section" => {
                if self.open == Some(arg) {
                    self.close_section();
                } else {
                    self.open_section(arg);
                }
            }
            "edit_rule" => {
                if let Some((value, name)) = self.rows.get(arg).map(|r| (r.value.clone(), r.name.clone())) {
                    self.tree = Some(Tree::new(&value, TREE));
                    self.tree_rule = name;
                }
            }
            "tree_op" => {
                if let Some(Err(why)) = self.tree.as_mut().map(|tree| tree.press(arg)) {
                    self.error = Some(why);
                }
            }
            "tree_back" => (self.tree, self.tree_rule) = (None, String::new()),
            "tree_apply" => {
                let Some(tree) = self.tree.as_mut() else { return Outcome::Keep };
                let value = match tree.value() {
                    Ok(v) => v,
                    Err(why) => {
                        self.error = Some(why);
                        return Outcome::Keep;
                    }
                };
                let Some(d) = self.area() else { return Outcome::Keep };
                let rule = Map::from_iter([(self.tree_rule.clone(), value)]);
                let rules = Map::from_iter([(self.key.clone(), Value::Object(rule))]);
                // The whole rule goes back: a table is given whole.
                self.change(json!({"discipline": d.key(), "rules": rules}), true, host);
            }
            "flag" => {
                if let Some(Row { draft: Draft::Flag(on), .. }) = self.rows.get_mut(arg) {
                    *on = !*on;
                }
            }
            "apply" => match (self.area(), self.changes()) {
                (_, Err(why)) => self.error = Some(why),
                (Some(_), Ok(c)) if c.is_empty() => self.said = Some(t("Nothing changed").to_string()),
                (Some(d), Ok(c)) => {
                    let mut rules = Map::new();
                    rules.insert(self.key.clone(), Value::Object(c));
                    self.change(json!({"discipline": d.key(), "rules": rules}), true, host);
                }
                (None, Ok(_)) => {}
            },
            "reset" => {
                if let Some(d) = self.area().filter(|_| !self.key.is_empty()) {
                    let params = json!({"discipline": d.key(), "reset": self.key});
                    self.change(params, true, host);
                }
            }
            "site" => match self.site_changes() {
                Err(why) => self.error = Some(why),
                Ok(c) if c.is_empty() => self.said = Some(t("Nothing changed").to_string()),
                Ok(c) => match host.execute("site_climate", &Value::Object(c)) {
                    Ok(_) => {
                        self.load_overview(host);
                        self.said = Some(t("Applied").to_string());
                    }
                    Err(why) => self.error = Some(crate::forms::cut(&why, 2_000)),
                },
            },
            "create" => {
                let name = typed(&self.new_amend).trim().to_string();
                let Some(d) = self.area() else { return Outcome::Keep };
                if name.is_empty() {
                    self.error = Some(t("Name the amendment first").to_string());
                    return Outcome::Keep;
                }
                let Some(cat) = self.cat.as_ref() else { return Outcome::Keep };
                let mut list = cat.held.clone();
                list.push(name.clone());
                if self.change(json!({"discipline": d.key(), "create": name, "amendments": list}), false, host) {
                    self.new_amend = TextEdit::new("");
                }
            }
            "save" => {
                let name = typed(&self.save_as).trim().to_string();
                let Some(d) = self.area() else { return Outcome::Keep };
                if name.is_empty() {
                    self.error = Some(t("Name the code first").to_string());
                    return Outcome::Keep;
                }
                if self.change(json!({"discipline": d.key(), "save": name}), false, host) {
                    self.save_as = TextEdit::new("");
                }
            }
            "delete_code" => {
                let Some(d) = self.area() else { return Outcome::Keep };
                let code = self.cat.as_ref().and_then(|cat| match arg {
                    0 => Some(cat.base.clone()),
                    n => cat.held.get(n - 1).cloned(),
                });
                if let Some(code) = code {
                    self.change(json!({"discipline": d.key(), "delete": code}), false, host);
                }
            }
            "unamend" => {
                let Some(d) = self.area() else { return Outcome::Keep };
                let params = {
                    let Some(cat) = self.cat.as_ref() else { return Outcome::Keep };
                    let mut list = cat.held.clone();
                    if arg < list.len() {
                        list.remove(arg);
                    }
                    json!({"discipline": d.key(), "amendments": cat.standing(&cat.base, &list)})
                };
                self.change(params, false, host);
            }
            "close" => return Outcome::Close,
            _ => {}
        }
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        if self.tree.is_some() {
            return vec![Foot::new("tree_back", t("Back"), false), Foot::new("tree_apply", t("Apply"), true)];
        }
        let mut foot = Vec::new();
        let xml: &'static [(&'static str, &'static [&'static str])] = &[("XML", &["xml"])];
        if self.tab > 0 {
            let label = if self.tab > DISCIPLINES.len() { t("Export All…") } else { t("Export…") };
            foot.push(Foot { file: Some("building-code.xml".into()), filters: xml, ..Foot::new("export", label, false) });
        }
        if self.tab > 0 && self.tab <= DISCIPLINES.len() && self.open.is_some() {
            let project = self.rows.iter().any(|r| r.layer == "project");
            foot.push(Foot { on: project, ..Foot::new("reset", t("Reset Section"), false) });
            foot.push(Foot { on: self.changes().is_ok_and(|c| !c.is_empty()), ..Foot::new("apply", t("Apply"), true) });
        }
        if self.tab > DISCIPLINES.len() {
            foot.push(Foot { on: self.site_changes().is_ok_and(|c| !c.is_empty()), ..Foot::new("site", t("Apply"), true) });
        }
        foot.push(Foot::new("close", t("Close"), self.tab == 0));
        foot
    }

    fn notes(&self) -> Vec<String> {
        self.said.iter().cloned().collect()
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests;
