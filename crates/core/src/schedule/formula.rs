//! A schedule's formulas: a family's, read by the same reader ([`crate::family`]), which here work with text and yes or no as
//! well as numbers. Text is written in quotes and joined with `&`; an `if` gives either; a condition may compare text. What is
//! of numbers alone is worked out as before, over its units ([`super::reckon`]) or, in an older field without them, as a
//! family's formula is: each piece of text a number is made from is worked out first and stands as that number.

use std::cmp::Ordering;

use serde_json::Value;

use super::reckon::{self, FormulaUnits};
use super::{Kind, natural_text};
use crate::family::{self, Node};
use crate::model::MAX_TEXT;

/// The functions of text, how many values each takes, and what each gives.
const TEXT: [(&str, usize, Gives); 10] = [
    ("upper", 1, Gives::Text),
    ("lower", 1, Gives::Text),
    ("trim", 1, Gives::Text),
    ("len", 1, Gives::Number),
    ("left", 2, Gives::Text),
    ("right", 2, Gives::Text),
    ("mid", 3, Gives::Text),
    ("contains", 2, Gives::YesNo),
    ("number", 1, Gives::Number),
    ("hasvalue", 1, Gives::YesNo),
];

/// The functions of a whole column, for a formula worked out from the row as shown: what a field adds up to over the schedule,
/// and over the row's group by the first sort field.
const COLUMN: [&str; 2] = ["total", "subtotal"];

/// Between a column's function and the field it is of, where the two are asked for as one name.
const OF: char = '\u{1f}';

/// The function and the field asked for by `name`, where it asks what a whole column adds up to.
pub(super) fn of_column(name: &str) -> Option<(&str, &str)> {
    name.split_once(OF)
}

/// The field `name` is of, a column's function taken off.
fn field(name: &str) -> &str {
    of_column(name).map_or(name, |(_, n)| n)
}

/// What a formula comes to, before any element's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gives {
    Number,
    Text,
    YesNo,
}

impl Gives {
    fn of(kind: Kind) -> Gives {
        match kind {
            Kind::Text | Kind::Image => Gives::Text,
            Kind::YesNo => Gives::YesNo,
            _ => Gives::Number,
        }
    }

    fn said(self) -> &'static str {
        match self {
            Gives::Number => "a number",
            Gives::Text => "text",
            Gives::YesNo => "yes or no",
        }
    }
}

fn text_function(f: &str) -> Option<(&'static str, usize, Gives)> {
    let f = f.to_lowercase();
    TEXT.iter().find(|(n, ..)| *n == f).copied()
}

/// `formula`, read, each `total(Area)` in it the one name [`of_column`] takes apart.
fn read(formula: &str) -> Result<Node, String> {
    fn folded(n: Node) -> Result<Node, String> {
        let boxed = |n: Box<Node>| folded(*n).map(Box::new);
        Ok(match n {
            Node::Number(..) | Node::Text(_) | Node::Name(_) => n,
            Node::Minus(a) => Node::Minus(boxed(a)?),
            Node::Chain(a, rest) => {
                Node::Chain(boxed(a)?, rest.into_iter().map(|(op, n)| Ok((op, folded(n)?))).collect::<Result<_, String>>()?)
            }
            Node::Op(op, a, b) => Node::Op(op, boxed(a)?, boxed(b)?),
            Node::Call(f, args) => {
                let name = f.to_lowercase();
                if COLUMN.contains(&name.as_str()) {
                    return match args.as_slice() {
                        [Node::Name(n)] => Ok(Node::Name(format!("{name}{OF}{n}"))),
                        _ => Err(format!("`{f}` takes the name of one field")),
                    };
                }
                match text_function(&f) {
                    Some((_, takes, _)) if args.len() != takes => return Err(format!("`{f}` doesn't take {} values", args.len())),
                    Some(_) => {}
                    None => family::takes(&f, args.len()).map_err(|e| format!("{e}; and of text: {}", TEXT.map(|(n, ..)| n).join(", ")))?,
                }
                Node::Call(f, args.into_iter().map(folded).collect::<Result<_, String>>()?)
            }
        })
    }
    folded(family::parse_text(formula)?).map_err(|e| format!("formula `{formula}`: {e}"))
}

/// The names `n` reads, as it asks for them, each once.
fn asked(n: &Node, out: &mut Vec<String>) {
    match n {
        Node::Number(..) | Node::Text(_) => {}
        Node::Name(name) => {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        Node::Minus(a) => asked(a, out),
        Node::Chain(a, rest) => {
            asked(a, out);
            rest.iter().for_each(|(_, n)| asked(n, out));
        }
        Node::Op(_, a, b) => {
            asked(a, out);
            asked(b, out);
        }
        Node::Call(_, args) => args.iter().for_each(|n| asked(n, out)),
    }
}

/// The fields `formula` reads, each once; or why it doesn't read.
pub(super) fn names(formula: &str) -> Result<Vec<String>, String> {
    let mut all = Vec::new();
    asked(&read(formula)?, &mut all);
    let mut out: Vec<String> = Vec::new();
    for n in all.iter().map(|n| field(n)) {
        if !out.iter().any(|o| o == n) {
            out.push(n.to_string());
        }
    }
    Ok(out)
}

/// Whether `formula` asks what a whole column adds up to.
pub(super) fn totals(formula: &str) -> bool {
    let mut all = Vec::new();
    if let Ok(n) = read(formula) {
        asked(&n, &mut all);
    }
    all.iter().any(|n| of_column(n).is_some())
}

/// What says what each field holds.
type Kinds<'a> = &'a dyn Fn(&str) -> Kind;

/// What `n` gives. Sound or not, it gives one.
fn gives(n: &Node, kinds: Kinds) -> Gives {
    match n {
        Node::Text(_) => Gives::Text,
        Node::Name(name) if of_column(name).is_some() => Gives::Number,
        Node::Name(name) => Gives::of(kinds(name)),
        Node::Chain(_, rest) if rest.iter().any(|(op, _)| *op == '&') => Gives::Text,
        Node::Number(..) | Node::Minus(_) | Node::Chain(..) | Node::Op('^', ..) => Gives::Number,
        Node::Op(..) => Gives::YesNo,
        Node::Call(f, args) => match (text_function(f), f.to_lowercase().as_str(), args.as_slice()) {
            (Some((.., g)), ..) => g,
            (_, "if", [_, a, b]) => match (gives(a, kinds), gives(b, kinds)) {
                (a, b) if a == b => a,
                (Gives::Text, _) | (_, Gives::Text) => Gives::Text,
                _ => Gives::Number,
            },
            (_, "and" | "or" | "not", _) => Gives::YesNo,
            _ => Gives::Number,
        },
    }
}

/// `n`, which gives a number or a yes or no, with a 0 for each piece of it that is worked out from text.
fn blank(n: &Node, kinds: Kinds) -> Node {
    let of = |n: &Node| blank(n, kinds);
    match n {
        Node::Op(_, a, b) if [a, b].into_iter().any(|n| gives(n, kinds) == Gives::Text) => Node::Number(0.0, 0),
        Node::Call(f, _) if text_function(f).is_some() => Node::Number(0.0, 0),
        Node::Number(..) | Node::Text(_) | Node::Name(_) => n.clone(),
        Node::Minus(a) => Node::Minus(Box::new(of(a))),
        Node::Chain(a, rest) => Node::Chain(Box::new(of(a)), rest.iter().map(|(op, n)| (*op, of(n))).collect()),
        Node::Op(op, a, b) => Node::Op(*op, Box::new(of(a)), Box::new(of(b))),
        Node::Call(f, args) => Node::Call(f.clone(), args.iter().map(of).collect()),
    }
}

/// Why `n`, or a piece of it, mixes what doesn't go together; none when it doesn't. `measured`: its numbers have units, whose
/// lengths and areas are held apart too.
fn sound(n: &Node, kinds: Kinds, measured: bool) -> Result<(), String> {
    let number = |n: &Node, what: &str| match gives(n, kinds) {
        // A picture says that it is one, below.
        Gives::Text if matches!(n, Node::Name(name) if of_column(name).is_none() && kinds(name) == Kind::Image) => Ok(()),
        Gives::Text => Err(format!("{what} takes a number, not text")),
        _ => Ok(()),
    };
    match n {
        Node::Number(..) | Node::Text(_) => {}
        Node::Name(name) if of_column(name).is_none() && kinds(name) == Kind::Image => {
            return Err(format!("`{name}` is a picture, and a formula reads numbers, text and yes or no"));
        }
        Node::Name(name) => {
            if let Some((f, of)) = of_column(name)
                && Gives::of(kinds(of)) != Gives::Number
            {
                return Err(format!("`{f}` adds up a field of numbers, and `{of}` holds none"));
            }
        }
        Node::Minus(a) => {
            number(a, "`-`")?;
            sound(a, kinds, measured)?;
        }
        Node::Chain(first, rest) => {
            for (k, n) in std::iter::once(&**first).chain(rest.iter().map(|(_, n)| n)).enumerate() {
                let op = rest.get(k.saturating_sub(1)).map_or('+', |(op, _)| *op);
                if op != '&' {
                    number(n, &format!("`{op}`"))?;
                }
                piece(n, kinds, measured)?;
            }
        }
        Node::Op(op, a, b) => {
            let (x, y) = (gives(a, kinds), gives(b, kinds));
            if *op == '^' {
                number(a, "`^`")?;
                number(b, "`^`")?;
            } else if (x == Gives::Text) != (y == Gives::Text) {
                return Err(format!("it compares {} with {}", x.said(), y.said()));
            }
            sound(a, kinds, measured)?;
            sound(b, kinds, measured)?;
        }
        Node::Call(f, args) => {
            match (text_function(f), f.to_lowercase().as_str(), args.as_slice()) {
                (Some(_), "left" | "right" | "mid", [_, rest @ ..]) => rest.iter().try_for_each(|n| number(n, &format!("`{f}`")))?,
                (Some(_), ..) => {}
                (_, "if", [c, a, b]) => {
                    number(c, "a condition")?;
                    if (gives(a, kinds) == Gives::Text) != (gives(b, kinds) == Gives::Text) {
                        return Err("the two values of an `if` are both text or neither".into());
                    }
                }
                _ => args.iter().try_for_each(|n| number(n, &format!("`{f}`")))?,
            }
            args.iter().try_for_each(|n| if text_function(f).is_some() { piece(n, kinds, measured) } else { sound(n, kinds, measured) })?;
        }
    }
    Ok(())
}

/// [`sound`], of a piece that is made into text: a number there is one a field could hold.
fn piece(n: &Node, kinds: Kinds, measured: bool) -> Result<(), String> {
    sound(n, kinds, measured)?;
    if measured && gives(n, kinds) != Gives::Text && !matches!(n, Node::Name(_)) {
        let of = |n: &str| kinds(field(n));
        return reckon::dimensions(&blank(n, kinds), &of);
    }
    Ok(())
}

/// Why `formula` can't come to what a field of `kind` holds, its fields' kinds from `kinds`; none when it can. `units`: what its
/// bare numbers are in, where it says.
pub(super) fn check(formula: &str, units: Option<FormulaUnits>, kind: Kind, kinds: Kinds) -> Result<(), String> {
    let node = read(formula)?;
    sound(&node, kinds, units.is_some()).map_err(|e| format!("formula `{formula}`: {e}"))?;
    let comes = gives(&node, kinds);
    if comes == Gives::Text && kind != Kind::Text {
        return Err(format!("it comes to text, and the field holds {}: give it the `kind` text", super::holding(kind)));
    }
    if units.is_none() || comes == Gives::Text {
        return Ok(());
    }
    let kind = if kind == Kind::Text { Kind::Number } else { kind };
    reckon::check(&blank(&node, kinds), kind, &|n| kinds(field(n)))
}

/// What a formula comes to for one row.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Val {
    Number(f64),
    Text(String),
}

/// What a formula is worked out with.
pub(super) struct With<'a> {
    pub(super) units: Option<FormulaUnits>,
    pub(super) kinds: Kinds<'a>,
    /// What a yes and a no are called in text.
    pub(super) words: [&'a str; 2],
}

type Get<'a> = &'a mut dyn FnMut(&str) -> Value;

/// `formula` worked out as a field of `kind` holds it (mm, m², m³; 1 and 0 for yes and no), its fields' values from `get`, null
/// for none; an error where it comes to nothing. Text joined with a field that has no value goes without it.
pub(super) fn eval(formula: &str, with: &With, kind: Kind, get: Get) -> Result<Val, String> {
    let node = read(formula)?;
    if kind == Kind::Text {
        return with.text(&node, get).map(|s| Val::Text(s.chars().take(MAX_TEXT).collect()));
    }
    with.number(&node, kind, get).map(Val::Number)
}

/// A number in text: up to two places, as a schedule's plain numbers are.
fn plain(x: f64) -> String {
    format!("{}", (x * 100.0).round() / 100.0 + 0.0)
}

impl With<'_> {
    fn is_text(&self, n: &Node) -> bool {
        gives(n, self.kinds) == Gives::Text
    }

    /// `n`, which gives a number or a yes or no, as a field of `kind` holds it.
    fn number(&self, n: &Node, kind: Kind, get: Get) -> Result<f64, String> {
        let node = self.reduced(n, get)?;
        let mut value = |n: &str| match get(n) {
            Value::Bool(b) => Ok(f64::from(u8::from(b))),
            v => v.as_f64().ok_or_else(|| format!("`{}` has no number", field(n))),
        };
        match self.units {
            Some(units) => reckon::eval(&node, units, kind, &|n| (self.kinds)(field(n)), &mut value),
            None => family::worked_node(&node, &mut value),
        }
    }

    fn holds(&self, n: &Node, get: Get) -> Result<bool, String> {
        self.number(n, Kind::YesNo, get).map(|x| x != 0.0)
    }

    /// `n` with each piece of it that is worked out from text the number it comes to; of an `if`, the branch it takes.
    fn reduced(&self, n: &Node, get: Get) -> Result<Node, String> {
        let truth = |b: bool| Node::Number(f64::from(u8::from(b)), 0);
        Ok(match n {
            Node::Number(..) | Node::Text(_) | Node::Name(_) => n.clone(),
            Node::Minus(a) => Node::Minus(Box::new(self.reduced(a, get)?)),
            Node::Chain(a, rest) => {
                let first = Box::new(self.reduced(a, get)?);
                let mut out = Vec::with_capacity(rest.len());
                for (op, n) in rest {
                    out.push((*op, self.reduced(n, get)?));
                }
                Node::Chain(first, out)
            }
            Node::Op(op, a, b) if self.is_text(a) || self.is_text(b) => {
                let (a, b) = (self.text(a, get)?, self.text(b, get)?);
                let order = if a.to_lowercase() == b.to_lowercase() { Ordering::Equal } else { natural_text(&a, &b) };
                truth(match op {
                    '<' => order == Ordering::Less,
                    '>' => order == Ordering::Greater,
                    'l' => order != Ordering::Greater,
                    'g' => order != Ordering::Less,
                    _ => order == Ordering::Equal,
                })
            }
            Node::Op(op, a, b) => Node::Op(*op, Box::new(self.reduced(a, get)?), Box::new(self.reduced(b, get)?)),
            Node::Call(f, args) => match (f.to_lowercase().as_str(), args.as_slice()) {
                // The branch not taken still says what the two are, a length or an area.
                ("if", [c, a, b]) => {
                    let yes = self.holds(c, get)?;
                    let (a, b) =
                        if yes { (self.reduced(a, get)?, blank(b, self.kinds)) } else { (blank(a, self.kinds), self.reduced(b, get)?) };
                    Node::Call(f.clone(), vec![truth(yes), a, b])
                }
                ("len", [a]) => Node::Number(self.text(a, get)?.chars().count() as f64, 0),
                ("contains", [a, b]) => truth(self.text(a, get)?.to_lowercase().contains(&self.text(b, get)?.to_lowercase())),
                ("hasvalue", [a]) => truth(self.text(a, get).is_ok_and(|s| !s.is_empty())),
                ("number", [a]) => {
                    let text = self.text(a, get)?;
                    let x = text.trim().parse::<f64>().ok().filter(|x| x.is_finite());
                    Node::Number(x.ok_or_else(|| format!("`{text}` isn't a number"))?, 0)
                }
                _ => {
                    let mut out = Vec::with_capacity(args.len());
                    for a in args {
                        out.push(self.reduced(a, get)?);
                    }
                    Node::Call(f.clone(), out)
                }
            },
        })
    }

    /// `n` as text: a number, how many of the formula's unit it is, to two places; nothing where a field has no value.
    fn text(&self, n: &Node, get: Get) -> Result<String, String> {
        match gives(n, self.kinds) {
            Gives::Number => return Ok(self.number(n, Kind::Number, get).map(plain).unwrap_or_default()),
            Gives::YesNo => {
                let [yes, no] = self.words;
                return Ok(self.holds(n, get).map(|b| if b { yes } else { no }.to_string()).unwrap_or_default());
            }
            Gives::Text => {}
        }
        Ok(match n {
            Node::Text(s) => s.clone(),
            Node::Name(name) => get(name).as_str().unwrap_or_default().to_string(),
            Node::Chain(first, rest) => {
                let mut out = self.text(first, get)?;
                for (_, n) in rest {
                    out.push_str(&self.text(n, get)?);
                    if out.len() > 4 * MAX_TEXT {
                        break;
                    }
                }
                out
            }
            Node::Call(f, args) => {
                let count = |n: &Node, get: Get| -> Result<usize, String> {
                    // Past the end is all of it, and before the start none.
                    self.number(n, Kind::Number, get).map(|x| x.clamp(0.0, MAX_TEXT as f64) as usize)
                };
                match (f.to_lowercase().as_str(), args.as_slice()) {
                    ("if", [c, a, b]) => {
                        let taken = if self.holds(c, get)? { a } else { b };
                        self.text(taken, get)?
                    }
                    ("upper", [a]) => self.text(a, get)?.to_uppercase(),
                    ("lower", [a]) => self.text(a, get)?.to_lowercase(),
                    ("trim", [a]) => self.text(a, get)?.trim().to_string(),
                    ("left", [a, n]) => {
                        let n = count(n, get)?;
                        self.text(a, get)?.chars().take(n).collect()
                    }
                    ("right", [a, n]) => {
                        let (n, s) = (count(n, get)?, self.text(a, get)?);
                        s.chars().skip(s.chars().count().saturating_sub(n)).collect()
                    }
                    ("mid", [a, from, n]) => {
                        let (from, n) = (count(from, get)?, count(n, get)?);
                        self.text(a, get)?.chars().skip(from.saturating_sub(1)).take(n).collect()
                    }
                    _ => return Err(format!("`{f}` gives no text")),
                }
            }
            _ => String::new(),
        })
    }
}

/// `formula` in stretches, each with whether it is text in quotes: a `"` after a number is its inches, and opens none.
fn stretches(formula: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let (mut from, mut quoted, mut last) = (0, false, None);
    for (at, c) in formula.char_indices() {
        if c == '"' && (quoted || !last.is_some_and(|c: char| c.is_ascii_digit())) {
            let end = if quoted { at + 1 } else { at };
            out.push((formula.get(from..end).unwrap_or_default(), quoted));
            (from, quoted) = (end, !quoted);
        }
        if !c.is_whitespace() {
            last = Some(c);
        }
    }
    out.push((formula.get(from..).unwrap_or_default(), quoted));
    out
}

/// `formula` with field `name` in it called `new`; not in text, which says what it says.
pub(crate) fn renamed(formula: &str, name: &str, new: &str) -> String {
    stretches(formula)
        .into_iter()
        .map(|(s, quoted)| if quoted { s.to_string() } else { crate::parameters::rename_in_formula(s, name, new) })
        .collect()
}

/// Whether `formula` names field `name`.
pub(crate) fn reads(formula: &str, name: &str) -> bool {
    stretches(formula).into_iter().any(|(s, quoted)| !quoted && crate::parameters::formula_names(s, name))
}
