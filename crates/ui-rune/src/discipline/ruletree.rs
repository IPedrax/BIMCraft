//! Building Codes, slice 4 (egui's `codes/tree.rs`): a rule whose value is more than a number, as a form of boxes. An object is a row for each
//! of its keys, a list of plain values one box holding them, a list of rows a row of boxes each with Delete (and Add Row under them), a
//! list of objects a card for each, each shown the same way inside. What is typed is read back over the value the rule had, so a number
//! stays a number, a text a text and a tick a tick; the code's shape is its own (rows are added and taken away, keys are not). The whole
//! value goes back as the rule (a table is given whole). Boxes are capped, and what is not shown keeps the value it had.

use rune::TextEdit;
use serde_json::{Map, Value, json};

use super::Cell;
use crate::lang::{t, tf};

/// The most boxes one rule shows; the rest of it is kept as it is.
const MOST: usize = 800;
/// The most plain values one box holds.
const SHORT: usize = 64;
/// How deep a rule is shown as a form before what is inside is words.
const DEEP: usize = 6;
/// The width of a label, and of the box of a plain row's cell, points.
const LABEL: f32 = 190.0;
const CELL: f32 = 72.0;

/// A step into a value: a key of an object, or a place in a list.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Key(String),
    At(usize),
}

type Path = Vec<Step>;

/// What a button of the form does.
enum Op {
    /// Takes row `at` out of the list at `list`.
    Delete { list: Path, at: usize },
    /// Puts a blank row, as the last is, at the end of the list at `list`.
    Add { list: Path },
}

/// A key as a person reads it: `breaker_a` is "Breaker a", `up_to` "Up to".
fn human(key: &str) -> String {
    let words = key.replace(['_', '.'], " ");
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn scalar(v: &Value) -> bool {
    matches!(v, Value::Number(_) | Value::String(_) | Value::Bool(_) | Value::Null)
}

/// A list of plain values, shown as one box when it is short enough to be read there.
fn plain_list(v: &Value) -> bool {
    v.as_array().is_some_and(|a| !a.is_empty() && a.len() <= SHORT && a.iter().all(scalar))
}

/// A plain value as it is typed.
fn word(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(x) if x.is_finite() && (x - x.round()).abs() < 1e-9 && x.abs() < 1e15 => format!("{x:.0}"),
            _ => n.to_string(),
        },
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A list of plain values as it is typed: separated by commas.
fn list_word(v: &Value) -> String {
    v.as_array().map_or_else(String::new, |a| a.iter().map(word).collect::<Vec<_>>().join(", "))
}

/// What was typed for a plain value that was `was`: a number as a number, a tick as true or false, a text as it is; a null stays null until
/// something is typed. None when it cannot be read as what it was.
fn plain_over(was: &Value, text: &str) -> Option<Value> {
    let text = text.trim();
    match was {
        Value::Number(_) => text.replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite()).map(|x| json!(x)),
        Value::Bool(_) => match text.to_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Some(json!(true)),
            "false" | "no" | "off" | "0" => Some(json!(false)),
            _ => None,
        },
        Value::Null if text.is_empty() => Some(Value::Null),
        Value::Null => Some(text.replace(',', ".").parse::<f64>().ok().filter(|x| x.is_finite()).map_or_else(|| json!(text), |x| json!(x))),
        _ => Some(json!(text)),
    }
}

/// A list typed as words separated by commas, each read as the item of the same place was (the last item's kind for the places past it).
fn list_over(was: &Value, text: &str) -> Option<Value> {
    let had = was.as_array()?;
    let items: Vec<&str> = text.split(',').map(str::trim).filter(|w| !w.is_empty()).collect();
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let like = had.get(i).or(had.last()).unwrap_or(&Value::Null);
        out.push(plain_over(like, item)?);
    }
    Some(Value::Array(out))
}

fn value_at<'a>(v: &'a Value, path: &[Step]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, step| match step {
        Step::Key(k) => v.get(k.as_str()),
        Step::At(i) => v.get(*i),
    })
}

fn value_at_mut<'a>(v: &'a mut Value, path: &[Step]) -> Option<&'a mut Value> {
    path.iter().try_fold(v, |v, step| match step {
        Step::Key(k) => v.get_mut(k.as_str()),
        Step::At(i) => v.get_mut(*i),
    })
}

/// A value as blank as it is shaped: numbers 0, texts and nulls empty, ticks off, lists of what they held blank.
fn blank(v: &Value) -> Value {
    match v {
        Value::Number(_) => json!(0),
        Value::String(_) => json!(""),
        Value::Bool(_) => json!(false),
        Value::Array(a) => Value::Array(a.iter().map(blank).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), blank(v))).collect::<Map<_, _>>()),
        Value::Null => Value::Null,
    }
}

/// What names a card: its `name`, `label` or `id` where it has one, else its place.
fn title(row: &Value, i: usize) -> String {
    ["name", "label", "id", "kind", "room"]
        .iter()
        .find_map(|k| row.get(k).and_then(Value::as_str))
        .map_or_else(|| (i + 1).to_string(), str::to_string)
}

/// A rule's value as a form: the working copy, where each box's text goes back into it, and the rows to draw.
pub struct Tree {
    draft: Value,
    /// The place of each box in the draft, and the text typed in it (`edits[i]` is the box `i`).
    paths: Vec<Path>,
    pub edits: Vec<TextEdit>,
    /// What each box said when it was made: a box left as it was keeps the value it stands for, exactly.
    shown: Vec<String>,
    /// Whether the box is a list of plain values.
    lists: Vec<bool>,
    ops: Vec<Op>,
    rows: Vec<Vec<Cell>>,
    /// The first box's place among the dialog's boxes.
    base: usize,
    /// Some of the rule is not shown: it has more boxes than a form takes.
    pub partial: bool,
}

impl Tree {
    /// The form of `value`, its boxes numbered from `base` among the dialog's.
    pub fn new(value: &Value, base: usize) -> Tree {
        let mut tree = Tree {
            draft: value.clone(),
            paths: Vec::new(),
            edits: Vec::new(),
            shown: Vec::new(),
            lists: Vec::new(),
            ops: Vec::new(),
            rows: Vec::new(),
            base,
            partial: false,
        };
        tree.layout();
        tree
    }

    /// The rows to draw.
    pub fn rows(&self) -> Vec<Vec<Cell>> {
        self.rows.clone()
    }

    /// The value as it stands, with what is typed in it, or why a box cannot be read.
    pub fn value(&mut self) -> Result<Value, String> {
        self.sync()?;
        Ok(self.draft.clone())
    }

    /// What is typed goes back into the draft, over the value each place had; the first box that cannot be read is said.
    fn sync(&mut self) -> Result<(), String> {
        for i in 0..self.paths.len() {
            let (Some(path), Some(text), Some(&list)) =
                (self.paths.get(i).cloned(), self.edits.get(i).map(|e| e.text.clone()), self.lists.get(i))
            else {
                continue;
            };
            if self.shown.get(i) == Some(&text) {
                continue;
            }
            let Some(was) = value_at(&self.draft, &path) else { continue };
            let read = if list { list_over(was, &text) } else { plain_over(was, &text) };
            let Some(now) = read else { return Err(tf("{} cannot be read: {}", &[&self.label(i), text.trim()])) };
            if let Some(slot) = value_at_mut(&mut self.draft, &path) {
                *slot = now;
            }
        }
        Ok(())
    }

    /// What box `i` is called: the keys that lead to it.
    fn label(&self, i: usize) -> String {
        let keys: Vec<String> = self.paths.get(i).map_or_else(Vec::new, |p| {
            p.iter()
                .map(|s| match s {
                    Step::Key(k) => human(k),
                    Step::At(n) => (n + 1).to_string(),
                })
                .collect()
        });
        keys.join(" / ")
    }

    /// A button of the form pressed: a row added or taken away. What is typed is kept; one that cannot be read is said and nothing changes.
    pub fn press(&mut self, op: usize) -> Result<(), String> {
        self.sync()?;
        match self.ops.get(op) {
            Some(Op::Delete { list, at }) => {
                if let Some(Value::Array(a)) = value_at_mut(&mut self.draft, list)
                    && *at < a.len()
                {
                    a.remove(*at);
                }
            }
            Some(Op::Add { list }) => {
                if let Some(Value::Array(a)) = value_at_mut(&mut self.draft, list)
                    && let Some(last) = a.last()
                {
                    let row = blank(last);
                    a.push(row);
                }
            }
            None => return Ok(()),
        }
        self.layout();
        Ok(())
    }

    /// The rows and the boxes, made again from the draft.
    fn layout(&mut self) {
        (self.paths, self.edits, self.shown) = (Vec::new(), Vec::new(), Vec::new());
        (self.lists, self.ops, self.rows, self.partial) = (Vec::new(), Vec::new(), Vec::new(), false);
        let draft = self.draft.clone();
        let mut walk = Walk { tree: self, path: Vec::new() };
        walk.value(&draft, "", 0);
    }
}

/// The recursion that makes the rows.
struct Walk<'a> {
    tree: &'a mut Tree,
    path: Path,
}

impl Walk<'_> {
    /// A box for the value at the path now, named `name`; its row is `lead` and the box.
    fn field(&mut self, name: &str, text: String, list: bool, width: f32) -> Option<Cell> {
        if self.tree.edits.len() >= MOST {
            self.tree.partial = true;
            return None;
        }
        let at = self.tree.base + self.tree.edits.len();
        self.tree.paths.push(self.path.clone());
        self.tree.shown.push(text.clone());
        self.tree.edits.push(TextEdit::new(text));
        self.tree.lists.push(list);
        Some(Cell::field(at, name.to_string(), "", width))
    }

    fn row(&mut self, cells: Vec<Cell>) {
        self.tree.rows.push(cells);
    }

    fn op(&mut self, op: Op, label: &str) -> Cell {
        self.tree.ops.push(op);
        Cell::button("tree_op", self.tree.ops.len() - 1, t(label), true)
    }

    /// The value at the path, shown as what it is; `name` is what it is called.
    fn value(&mut self, v: &Value, name: &str, depth: usize) {
        if depth > DEEP {
            self.row(vec![Cell::text(format!("{name}: {}", crate::forms::cut(&v.to_string(), 120)), 560.0)]);
            return;
        }
        match v {
            Value::Object(o) => self.object(o, depth),
            Value::Array(_) if plain_list(v) => {
                if let Some(cell) = self.field(name, list_word(v), true, 360.0) {
                    self.row(vec![Cell::text(name.to_string(), LABEL), cell]);
                }
            }
            Value::Array(a) => self.array(a, depth),
            other => {
                if let Some(cell) = self.field(name, word(other), false, 200.0) {
                    self.row(vec![Cell::text(name.to_string(), LABEL), cell]);
                }
            }
        }
    }

    fn object(&mut self, o: &Map<String, Value>, depth: usize) {
        for (k, v) in o {
            self.path.push(Step::Key(k.clone()));
            let name = human(k);
            match v {
                Value::Object(_) => {
                    self.row(vec![Cell::head(name.clone(), LABEL)]);
                    self.value(v, &name, depth + 1);
                }
                Value::Array(a) if !plain_list(v) => {
                    self.row(vec![Cell::head(format!("{name} ({})", a.len()), LABEL)]);
                    self.value(v, &name, depth + 1);
                }
                _ => self.value(v, &name, depth),
            }
            self.path.pop();
        }
    }

    /// A list that is not plain values: rows of plain values, each a row of boxes; or objects, each a card.
    fn array(&mut self, rows: &[Value], depth: usize) {
        let list = self.path.clone();
        if rows.len() > MOST {
            self.tree.partial = true;
        }
        for (i, row) in rows.iter().enumerate().take(MOST) {
            self.path.push(Step::At(i));
            match row {
                Value::Array(cells) if cells.iter().all(scalar) => {
                    let mut line = vec![Cell::text((i + 1).to_string(), 30.0)];
                    for (j, cell) in cells.iter().enumerate() {
                        self.path.push(Step::At(j));
                        if let Some(f) = self.field(&format!("{} {}", i + 1, j + 1), word(cell), false, CELL) {
                            line.push(f);
                        }
                        self.path.pop();
                    }
                    line.push(self.op(Op::Delete { list: list.clone(), at: i }, "Delete"));
                    self.row(line);
                }
                Value::Object(o) => {
                    let head = vec![Cell::head(title(row, i), LABEL), self.op(Op::Delete { list: list.clone(), at: i }, "Delete")];
                    self.row(head);
                    self.object(o, depth + 1);
                }
                other => self.value(other, &(i + 1).to_string(), depth + 1),
            }
            self.path.pop();
        }
        if !rows.is_empty() {
            let add = self.op(Op::Add { list }, "Add Row");
            self.row(vec![add]);
        }
    }
}

#[cfg(test)]
mod tests;
