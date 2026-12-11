//! A plugin's panel (egui's plugin palette, `plugin_panels.rs`): the widgets its manifest declares, in a dialog of the discipline framework. The
//! plugin declares and the window draws: a label, a box to type in (a text, or a number in the project's units), a check box, a list (a choice, a
//! level, a name from the library), the selection's size, a button that calls a function of the plugin, a table and a block of text its answers fill.
//! The values are the call's `params`; the answer's `panel` fills the widgets, the table and the text, and a `report` in the answer is shown under
//! them. A call goes through the session as any plugin function does (one undo step). The panel is a dialog, not a docked palette: Rune's window
//! has no dock yet. A child of `discipline`, with no window in it, so it is tested with no window.

use std::collections::BTreeMap;

use bimcraft_core::units::Units;
use bimcraft_plugin::{Column, EnabledWhen, Level, PanelAnswer, PanelTable, PluginPanel, Unit, Widget};
use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::report::{self, Report};
use super::{Cell, Choice, Discipline, Foot, Host, Outcome, Section};
use crate::lang::{t, tf};

const WIDTH: f32 = 520.0;
const LABEL: f32 = 150.0;
const FIELD: f32 = 230.0;
/// The most rows a table or a block of text shows.
const MOST_ROWS: usize = 200;

/// What a panel's widgets are drawn against: the project's levels and library, the selection's size and the units.
#[derive(Clone, Default)]
struct Info {
    levels: Vec<String>,
    library: Vec<(String, String)>,
    selected: usize,
    units: Units,
}

impl Info {
    fn of(host: &dyn Host) -> Info {
        let m = host.model();
        Info {
            levels: m.levels().iter().map(|(_, level)| level.name.clone()).collect(),
            library: m.library.entries().map(|(_, e)| (e.kind.to_string(), e.name.clone())).collect(),
            selected: host.selection().len(),
            units: m.units,
        }
    }
}

enum PickKind {
    Select,
    Level,
    Library(String),
}

/// A list of the panel: what it offers (a value for the call, and the words) and the one in force.
struct Pick {
    kind: PickKind,
    options: Vec<(Value, String)>,
    current: usize,
}

impl Pick {
    fn json(&self) -> Value {
        self.options.get(self.current).map_or_else(|| Value::String(String::new()), |(v, _)| v.clone())
    }
}

/// A button of the panel: the function it calls and when it may be pressed.
struct Press {
    function: String,
    when: Option<EnabledWhen>,
}

/// The dialog: the panel, what is typed, ticked and picked in it, and what the last answer filled.
pub struct PanelDialog {
    panel: PluginPanel,
    info: Info,
    edits: Vec<TextEdit>,
    /// Whether edit `i` is a number (its value is read in the widget's unit when the call is made).
    numeric: Vec<bool>,
    edit_of: BTreeMap<String, usize>,
    checks: Vec<bool>,
    check_of: BTreeMap<String, usize>,
    picks: Vec<Pick>,
    pick_of: BTreeMap<String, usize>,
    presses: Vec<Press>,
    press_of: BTreeMap<String, usize>,
    /// What the text panels and the read-only texts show.
    texts: BTreeMap<String, String>,
    table: Option<PanelTable>,
    report: Option<Report>,
    error: Option<String>,
}

impl PanelDialog {
    pub fn new(panel: PluginPanel) -> PanelDialog {
        let mut d = PanelDialog {
            panel,
            info: Info::default(),
            edits: Vec::new(),
            numeric: Vec::new(),
            edit_of: BTreeMap::new(),
            checks: Vec::new(),
            check_of: BTreeMap::new(),
            picks: Vec::new(),
            pick_of: BTreeMap::new(),
            presses: Vec::new(),
            press_of: BTreeMap::new(),
            texts: BTreeMap::new(),
            table: None,
            report: None,
            error: None,
        };
        let widgets = d.panel.widgets.clone();
        d.allocate(&widgets);
        d
    }

    /// A place for each widget that holds a value, in the order they come.
    fn allocate(&mut self, widgets: &[Widget]) {
        for w in widgets {
            match w {
                Widget::Text { id, readonly: false, .. } | Widget::Number { id, .. } => {
                    self.edit_of.insert(id.clone(), self.edits.len());
                    self.edits.push(TextEdit::new(""));
                    self.numeric.push(matches!(w, Widget::Number { .. }));
                }
                Widget::Checkbox { id, .. } => {
                    self.check_of.insert(id.clone(), self.checks.len());
                    self.checks.push(false);
                }
                Widget::Select { id, options, .. } => {
                    let options = options.iter().map(|c| (c.value.clone(), c.label.clone())).collect();
                    self.add_pick(id, Pick { kind: PickKind::Select, options, current: 0 });
                }
                Widget::Level { id, .. } => self.add_pick(id, Pick { kind: PickKind::Level, options: Vec::new(), current: 0 }),
                Widget::Library { id, kind, .. } => {
                    self.add_pick(id, Pick { kind: PickKind::Library(kind.clone()), options: Vec::new(), current: 0 })
                }
                Widget::Button { id, function, enabled_when, .. } => {
                    self.press_of.insert(id.clone(), self.presses.len());
                    self.presses.push(Press { function: function.clone(), when: enabled_when.clone() });
                }
                Widget::Row { widgets } | Widget::Group { widgets, .. } => self.allocate(widgets),
                _ => {}
            }
        }
    }

    fn add_pick(&mut self, id: &str, pick: Pick) {
        self.pick_of.insert(id.to_string(), self.picks.len());
        self.picks.push(pick);
    }

    /// The project's levels and library as they are now: the lists of levels and names are made again, each keeping the one in force by its words.
    fn look(&mut self, info: Info) {
        for pick in &mut self.picks {
            let words = pick.options.get(pick.current).map(|(_, w)| w.clone());
            match &pick.kind {
                PickKind::Select => continue,
                PickKind::Level => pick.options = info.levels.iter().map(|n| (Value::String(n.clone()), n.clone())).collect(),
                PickKind::Library(kind) => {
                    pick.options =
                        info.library.iter().filter(|(k, _)| k == kind).map(|(_, n)| (Value::String(n.clone()), n.clone())).collect();
                }
            }
            pick.current = words.and_then(|w| pick.options.iter().position(|(_, o)| *o == w)).unwrap_or(0);
        }
        self.info = info;
    }

    fn text_of(&self, id: &str) -> String {
        self.edit_of.get(id).and_then(|&i| self.edits.get(i)).map(|e| e.text.clone()).unwrap_or_default()
    }

    /// A widget's value as a button's condition reads it.
    fn json_of(&self, id: &str) -> Option<Value> {
        if let Some(&i) = self.check_of.get(id) {
            return self.checks.get(i).map(|c| Value::Bool(*c));
        }
        if let Some(&i) = self.pick_of.get(id) {
            return self.picks.get(i).map(Pick::json);
        }
        let i = *self.edit_of.get(id)?;
        let text = self.edits.get(i)?.text.clone();
        if self.numeric.get(i).copied().unwrap_or(false) {
            return Some(match text.trim() {
                "" => Value::Null,
                n => n.parse::<f64>().map_or_else(|_| Value::String(n.to_string()), |n| json!(n)),
            });
        }
        Some(Value::String(text))
    }

    /// The parameters a call gets: each writable widget's id and its value. A number that is none is an error naming the field; a read-only widget is not sent.
    pub fn params(&self) -> Result<Map<String, Value>, String> {
        let mut out = Map::new();
        self.collect(&self.panel.widgets, &mut out)?;
        Ok(out)
    }

    fn collect(&self, widgets: &[Widget], out: &mut Map<String, Value>) -> Result<(), String> {
        for w in widgets {
            match w {
                Widget::Text { id, readonly: false, .. } => {
                    out.insert(id.clone(), Value::String(self.text_of(id)));
                }
                Widget::Level { id, .. } | Widget::Library { id, .. } | Widget::Select { id, .. } => {
                    out.insert(id.clone(), self.json_of(id).unwrap_or(Value::Null));
                }
                Widget::Number { id, label, unit, min, max, .. } => {
                    let text = self.text_of(id);
                    let text = text.trim();
                    if text.is_empty() {
                        continue;
                    }
                    let n = read_number(self.info.units, *unit, text).ok_or_else(|| tf("{}: A number is expected", &[label.as_str()]))?;
                    if min.is_some_and(|m| n < m) || max.is_some_and(|m| n > m) {
                        return Err(tf("{}: Out of range", &[label.as_str()]));
                    }
                    out.insert(id.clone(), json!(n));
                }
                Widget::Checkbox { id, .. } => {
                    out.insert(id.clone(), self.json_of(id).unwrap_or(Value::Bool(false)));
                }
                Widget::Row { widgets } | Widget::Group { widgets, .. } => self.collect(widgets, out)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Calls the panel's function `function` with what the widgets hold, and takes in its answer: one call, one undo step. `refresh` runs the panel's
    /// own refresh after it, as a button does.
    fn call(&mut self, host: &mut dyn Host, function: &str, refresh: bool) {
        let params = match self.params() {
            Ok(params) => params,
            Err(why) => {
                self.error = Some(why);
                return;
            }
        };
        self.error = None;
        let id = bimcraft_plugin::command_id(&self.panel.plugin, function);
        match host.execute(&id, &Value::Object(params)) {
            Ok(reply) => {
                for (level, line) in self.answered(&reply) {
                    host.plugins().note(&self.panel.plugin, level, line);
                }
            }
            Err(why) => self.error = Some(why),
        }
        if refresh && let Some(f) = self.panel.refresh.clone() {
            self.call(host, &f, false);
        }
    }

    /// A call's reply taken in: its `panel` fills the widgets, its `report` is shown under them. What the plugin log should say of it is returned.
    pub fn answered(&mut self, reply: &Value) -> Vec<(Level, String)> {
        let mut notes = Vec::new();
        if let Some(panel) = reply.get("panel") {
            match PanelAnswer::from_json(panel) {
                Ok(answer) => {
                    for id in self.apply(answer) {
                        notes.push((Level::Info, format!("the panel's answer names `{id}`, which the panel hasn't")));
                    }
                }
                Err(why) => {
                    self.error = Some(tf("The plugin's panel couldn't be shown: {}", &[why.as_str()]));
                    notes.push((Level::Warning, why));
                }
            }
        }
        if let Some(r) = reply.get("report") {
            match report::parts(r) {
                Ok((text, format)) => self.report = Some(Report::new(self.panel.title.clone(), &text, format)),
                Err(why) => notes.push((Level::Warning, why)),
            }
        }
        notes
    }

    /// An answer's values put into the widgets, its table and its text, and its error line. The ids it names that the panel hasn't are returned.
    fn apply(&mut self, answer: PanelAnswer) -> Vec<String> {
        let widgets = self.panel.widgets.clone();
        let mut known = Vec::new();
        collect_ids(&widgets, &mut known);
        let mut unknown = Vec::new();
        for (id, value) in answer.values {
            if !known.contains(&id) {
                unknown.push(id);
                continue;
            }
            if let Some(w) = find_widget(&widgets, &id) {
                self.set_value(w, &value);
            }
        }
        if let Some(text) = answer.text {
            for id in text_ids(&widgets) {
                self.texts.insert(id, text.clone());
            }
        }
        if let Some(table) = answer.table {
            self.table = Some(table);
        }
        self.error = answer.error;
        unknown
    }

    /// A value of an answer as the widget that takes it reads it: a number in the project's units, a text, a box's state or a choice of its list.
    fn set_value(&mut self, w: &Widget, value: &Value) {
        match w {
            Widget::Text { id, readonly: false, .. } => {
                if let (Some(s), Some(&i)) = (value.as_str(), self.edit_of.get(id)) {
                    self.set_edit(i, s.to_string());
                }
            }
            Widget::Text { id, readonly: true, .. } => {
                if let Some(s) = value.as_str() {
                    self.texts.insert(id.clone(), s.to_string());
                }
            }
            Widget::Number { id, unit, .. } => {
                if let (Some(mm), Some(&i)) = (value.as_f64(), self.edit_of.get(id)) {
                    self.set_edit(i, show_number(self.info.units, *unit, mm));
                }
            }
            Widget::Checkbox { id, .. } => {
                if let (Some(on), Some(&i)) = (value.as_bool(), self.check_of.get(id))
                    && let Some(c) = self.checks.get_mut(i)
                {
                    *c = on;
                }
            }
            Widget::Select { id, options, .. } => {
                if let (Some(at), Some(&i)) = (options.iter().position(|c| values_equal(&c.value, value)), self.pick_of.get(id))
                    && let Some(p) = self.picks.get_mut(i)
                {
                    p.current = at;
                }
            }
            Widget::Level { id, .. } | Widget::Library { id, .. } => {
                if let (Some(s), Some(&i)) = (value.as_str(), self.pick_of.get(id))
                    && let Some(p) = self.picks.get_mut(i)
                    && let Some(at) = p.options.iter().position(|(_, words)| words == s)
                {
                    p.current = at;
                }
            }
            _ => {}
        }
    }

    fn set_edit(&mut self, i: usize, text: String) {
        if let Some(e) = self.edits.get_mut(i) {
            *e = TextEdit::new(text);
        }
    }

    /// The cells of one widget, side by side: its caption and its box.
    fn cells(&self, w: &Widget) -> Vec<Cell> {
        let units = self.info.units;
        match w {
            Widget::Label { text } => vec![Cell::text(text.clone(), WIDTH)],
            Widget::Text { id, label, readonly: true, unit, .. } => {
                vec![Cell::text(caption(label, *unit, units), LABEL), Cell::text(self.texts.get(id).cloned().unwrap_or_default(), FIELD)]
            }
            Widget::Text { id, label, unit, .. } => {
                let at = self.edit_of.get(id).copied().unwrap_or(0);
                vec![Cell::text(caption(label, *unit, units), LABEL), Cell::field(at, label.clone(), "", FIELD)]
            }
            Widget::Number { id, label, unit, .. } => {
                let at = self.edit_of.get(id).copied().unwrap_or(0);
                let hint = if *unit == Unit::Length { units.length(0.0) } else { String::new() };
                vec![Cell::text(caption(label, *unit, units), LABEL), Cell::field(at, label.clone(), hint, FIELD)]
            }
            Widget::Checkbox { id, label } => {
                let at = self.check_of.get(id).copied().unwrap_or(0);
                let on = self.checks.get(at).copied().unwrap_or(false);
                vec![Cell::Check { action: "check", arg: at, label: label.clone(), on, enabled: true }]
            }
            Widget::Select { id, label, .. } | Widget::Level { id, label } | Widget::Library { id, label, .. } => {
                let pick = self.pick_of.get(id).copied().unwrap_or(0);
                vec![Cell::text(caption(label, Unit::None, units), LABEL), Cell::Pick { pick, width: FIELD }]
            }
            Widget::Selection { label, .. } => {
                let said = if self.info.selected == 0 {
                    t("Nothing selected").to_string()
                } else {
                    tf("{} selected", &[&self.info.selected.to_string()])
                };
                vec![Cell::text(caption(label, Unit::None, units), LABEL), Cell::text(said, FIELD)]
            }
            Widget::Button { id, label, .. } => {
                let at = self.press_of.get(id).copied().unwrap_or(0);
                vec![Cell::button("call", at, label.clone(), self.ready(at))]
            }
            Widget::Row { widgets } | Widget::Group { widgets, .. } => widgets.iter().flat_map(|w| self.cells(w)).collect(),
            Widget::Table { .. } | Widget::TextPanel { .. } | Widget::Separator => Vec::new(),
        }
    }

    /// Whether button `at` may be pressed: its condition on another widget holds, or it has none.
    fn ready(&self, at: usize) -> bool {
        let Some(Press { when: Some(when), .. }) = self.presses.get(at) else { return true };
        self.json_of(&when.widget).is_some_and(|v| values_equal(&v, &when.equals))
    }

    /// A table: its headings, then the rows of the last answer.
    fn table_rows(&self, columns: &[Column]) -> Vec<Vec<Cell>> {
        let width = |c: &Column| c.width.unwrap_or(100.0);
        let mut out: Vec<Vec<Cell>> = vec![columns.iter().map(|c| Cell::head(c.label.clone(), width(c))).collect()];
        if let Some(table) = &self.table {
            for row in table.rows.iter().take(MOST_ROWS) {
                out.push(columns.iter().enumerate().map(|(i, c)| Cell::text(cell_text(row.get(i)), width(c))).collect());
            }
        }
        out
    }

    /// The rows of `widgets`, a group each its own section under its title; a heading `title` goes on the first section.
    fn lay(&self, title: &str, widgets: &[Widget], out: &mut Vec<Section>) {
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut title = (!title.is_empty()).then(|| title.to_string());
        for w in widgets {
            match w {
                Widget::Group { title: inner, widgets, .. } => {
                    flush(out, &mut title, &mut rows);
                    self.lay(inner, widgets, out);
                }
                Widget::Table { id, columns } => {
                    rows.push(vec![Cell::head(id.clone(), WIDTH)]);
                    rows.extend(self.table_rows(columns));
                }
                Widget::TextPanel { id, .. } => {
                    let lines = self.texts.get(id).into_iter().flat_map(|text| text.lines()).take(MOST_ROWS);
                    rows.extend(lines.map(|line| vec![Cell::text(line, WIDTH)]));
                }
                other => {
                    let cells = self.cells(other);
                    if !cells.is_empty() {
                        rows.push(cells);
                    }
                }
            }
        }
        flush(out, &mut title, &mut rows);
    }
}

/// A section of the rows so far, headed once with the group's title.
fn flush(out: &mut Vec<Section>, title: &mut Option<String>, rows: &mut Vec<Vec<Cell>>) {
    if rows.is_empty() && title.is_none() {
        return;
    }
    out.push(Section::new(title.take().unwrap_or_default(), std::mem::take(rows)));
}

impl Discipline for PanelDialog {
    fn title(&self) -> String {
        self.panel.title.clone()
    }

    fn about(&self) -> String {
        self.panel.plugin_name.clone()
    }

    fn width(&self) -> f32 {
        WIDTH + 40.0
    }

    fn opened(&mut self, host: &mut dyn Host) {
        self.look(Info::of(host));
        if let Some(f) = self.panel.on_open.clone() {
            self.call(host, &f, false);
        }
    }

    fn sections(&self) -> Vec<Section> {
        let mut out = Vec::new();
        self.lay("", &self.panel.widgets, &mut out);
        if let Some(r) = &self.report {
            let mut shown = r.sections();
            if let Some(first) = shown.first_mut() {
                first.title = t("Report").to_string();
            }
            out.extend(shown);
        }
        out
    }

    fn edit(&self, i: usize) -> Option<&TextEdit> {
        self.edits.get(i)
    }

    fn edit_mut(&mut self, i: usize) -> Option<&mut TextEdit> {
        self.edits.get_mut(i)
    }

    fn choice(&self, pick: usize) -> Option<Choice> {
        let p = self.picks.get(pick)?;
        if p.options.is_empty() {
            return None;
        }
        let name = match &p.kind {
            PickKind::Select => t("Choice"),
            PickKind::Level => t("Level"),
            PickKind::Library(_) => t("Name"),
        };
        Some(Choice {
            name: name.to_string(),
            options: p.options.iter().map(|(_, words)| words.clone()).collect(),
            current: Some(p.current),
        })
    }

    fn choose(&mut self, pick: usize, option: usize, _host: &mut dyn Host) {
        if let Some(p) = self.picks.get_mut(pick).filter(|p| option < p.options.len()) {
            p.current = option;
        }
    }

    fn press(&mut self, action: &str, arg: usize, host: &mut dyn Host) -> Outcome {
        match action {
            "check" => {
                if let Some(c) = self.checks.get_mut(arg) {
                    *c = !*c;
                }
            }
            "call" => {
                if self.ready(arg)
                    && let Some(function) = self.presses.get(arg).map(|p| p.function.clone())
                {
                    self.call(host, &function, true);
                }
            }
            "refresh" => {
                if let Some(f) = self.panel.refresh.clone() {
                    self.call(host, &f, false);
                }
            }
            "close" => return Outcome::Close,
            _ => {}
        }
        // The levels, the library and the selection may be other than they were.
        self.look(Info::of(host));
        Outcome::Keep
    }

    fn foot(&self) -> Vec<Foot> {
        let mut foot = Vec::new();
        if self.panel.refresh.is_some() {
            foot.push(Foot::new("refresh", t("Refresh"), false));
        }
        foot.push(Foot::new("close", t("Close"), true));
        foot
    }

    fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

fn collect_ids(widgets: &[Widget], ids: &mut Vec<String>) {
    for w in widgets {
        if let Some(id) = w.id() {
            ids.push(id.to_string());
        }
        collect_ids(w.children(), ids);
    }
}

fn find_widget<'a>(widgets: &'a [Widget], id: &str) -> Option<&'a Widget> {
    for w in widgets {
        if w.id() == Some(id) {
            return Some(w);
        }
        if let Some(found) = find_widget(w.children(), id) {
            return Some(found);
        }
    }
    None
}

/// The ids of the widgets an answer's `text` fills.
fn text_ids(widgets: &[Widget]) -> Vec<String> {
    let mut out = Vec::new();
    for w in widgets {
        match w {
            Widget::TextPanel { id, .. } | Widget::Text { id, readonly: true, .. } => out.push(id.clone()),
            _ => out.extend(text_ids(w.children())),
        }
    }
    out
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

fn cell_text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// A widget's label, with its unit where there is one.
fn caption(label: &str, unit: Unit, units: Units) -> String {
    match unit {
        Unit::Length => format!("{label} ({})", units.name()),
        Unit::Area => format!("{label} ({})", units.area(1.0).1),
        Unit::Volume => format!("{label} ({})", if units.imperial() { "ft\u{b3}" } else { "m\u{b3}" }),
        Unit::Angle => format!("{label} (\u{b0})"),
        Unit::None => label.to_string(),
    }
}

/// A number as a box shows it: a length in the project's units, an area or a volume likewise, an angle in degrees.
fn show_number(units: Units, unit: Unit, mm: f64) -> String {
    match unit {
        Unit::Length => units.field(mm),
        Unit::Area => format!("{:.2}", mm * units.area(1.0).0),
        Unit::Volume => format!("{:.3}", mm * units.area(1.0).0 / if units.imperial() { 304.8 } else { 1000.0 }),
        Unit::Angle | Unit::None => format!("{mm}"),
    }
}

/// How many millimetres, square millimetres, cubic millimetres or degrees one of the project's units is.
fn model_unit(units: Units, unit: Unit) -> f64 {
    let area = units.area(1.0).0;
    match unit {
        Unit::Length | Unit::Angle | Unit::None => 1.0,
        Unit::Area => 1.0 / area,
        Unit::Volume => (if units.imperial() { 304.8 } else { 1000.0 }) / area,
    }
}

/// A number typed, in the widget's unit: a length with its unit (as any length box reads), an area, a volume or an angle as a number of the project's.
fn read_number(units: Units, unit: Unit, text: &str) -> Option<f64> {
    match unit {
        Unit::Length => units.parse(text),
        Unit::Area | Unit::Volume => {
            let value = plain_number(text)? * model_unit(units, unit);
            value.is_finite().then_some(value)
        }
        Unit::Angle | Unit::None => plain_number(text),
    }
}

/// A number with a unit's sign after it (`42.5 m²`, `3 m³`, `90°`): read as the number.
fn plain_number(text: &str) -> Option<f64> {
    let text = text.trim();
    for suffix in ["m\u{b2}", "m2", "m\u{b3}", "m3", "ft\u{b2}", "ft2", "ft\u{b3}", "ft3", "\u{b0}", "deg", "mm"] {
        if let Some(rest) = text.strip_suffix(suffix) {
            return rest.trim().parse::<f64>().ok().filter(|n| n.is_finite());
        }
    }
    text.parse::<f64>().ok().filter(|n| n.is_finite())
}

#[cfg(test)]
mod tests;
