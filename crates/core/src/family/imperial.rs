//! Feet and inches in a formula, read as drawings write them (`2'-6 1/2"`), and [`say_lengths`], which gives a formula's bare
//! lengths the unit they were typed in, so that what is stored says it.

use super::{Kind, MAX_FORMULA, Node, Reader, parse, unit_word};
use crate::units::{FOOT, INCH};

/// What a number's own reading comes to: how much, where it ends, and whether it said its unit (then it is in mm).
pub(super) struct Quantity {
    pub x: f64,
    pub end: usize,
    pub length: bool,
}

/// The foot or inch mark at `at`, spaces before it allowed, or its word: what one of it is in mm, and where it ends.
pub(super) fn mark(chars: &[char], at: usize) -> Option<(f64, usize)> {
    let at = spaces(chars, at);
    match chars.get(at)? {
        // Two foot marks are how a keyboard without an inch mark writes one.
        '\'' if chars.get(at + 1) == Some(&'\'') => Some((INCH, at + 2)),
        '\'' | '’' | '′' => Some((FOOT, at + 1)),
        '"' | '”' | '″' => Some((INCH, at + 1)),
        _ => {
            let word = chars.get(at..at + unit_word(chars.get(at..)?)?)?;
            match word {
                ['f', 't'] => Some((FOOT, at + 2)),
                ['i', 'n'] => Some((INCH, at + 2)),
                _ => None,
            }
        }
    }
}

/// The number at `at` where it is in feet, inches or both, or a whole one and a fraction (`3 1/2`), which no other reading of a
/// formula has. A dash with no space before it joins what it stands between, as in `2'-6"` and `6-1/2"`; with one it takes away.
pub(super) fn quantity(chars: &[char], at: usize) -> Option<Quantity> {
    let (x, end, joined) = amount(chars, at)?;
    let Some((unit, end)) = mark(chars, end) else {
        // `3-1/2` alone is a difference, and `1/2` a quotient.
        return (joined == Joined::Space).then_some(Quantity { x, end, length: false });
    };
    let feet = Quantity { x: x * unit, end, length: true };
    if unit != FOOT {
        return Some(feet);
    }
    let mut next = spaces(chars, end);
    if chars.get(next) == Some(&'-') {
        if next > end {
            return Some(feet);
        }
        next = spaces(chars, next + 1);
    }
    let Some((x, end, _)) = amount(chars, next) else { return Some(feet) };
    let end = match mark(chars, end) {
        Some((unit, end)) if unit == INCH => end,
        Some(_) => return Some(feet),
        // Inches may leave their mark out after feet (`3'-6`), unless what follows makes them something else.
        None => match chars.get(spaces(chars, end)) {
            Some(c) if c.is_alphanumeric() || matches!(c, '*' | '/' | '^' | '°' | 'º' | '.' | '_' | '(') => return Some(feet),
            _ => end,
        },
    };
    Some(Quantity { x: feet.x + x * INCH, end, length: true })
}

fn spaces(chars: &[char], at: usize) -> usize {
    at + chars.iter().skip(at).take_while(|c| c.is_whitespace()).count()
}

/// How a fraction hangs on the whole number before it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Joined {
    /// One number, or a fraction alone.
    Not,
    Space,
    Dash,
}

/// The amount at `at`: `6`, `6.5`, `1/2`, `6 1/2` or `6-1/2`; and where it ends.
fn amount(chars: &[char], at: usize) -> Option<(f64, usize, Joined)> {
    let run = |from: usize, dot: bool| {
        let n = chars.iter().skip(from).take_while(|c| c.is_ascii_digit() || (dot && **c == '.')).count();
        let text: String = chars.get(from..from + n)?.iter().collect();
        Some((text.parse::<f64>().ok()?, from + n))
    };
    let fraction = |from: usize| {
        let (top, end) = run(from, false)?;
        (chars.get(end) == Some(&'/')).then_some(())?;
        let (bottom, end) = run(end + 1, false)?;
        (bottom != 0.0 && chars.get(end) != Some(&'.')).then_some((top / bottom, end))
    };
    if let Some((x, end)) = fraction(at) {
        return Some((x, end, Joined::Not));
    }
    let (x, end) = run(at, true)?;
    if chars.get(at..end)?.contains(&'.') {
        return Some((x, end, Joined::Not));
    }
    let (from, joined) = match chars.get(end) {
        Some('-') => (end + 1, Joined::Dash),
        Some(c) if c.is_whitespace() => (spaces(chars, end), Joined::Space),
        _ => return Some((x, end, Joined::Not)),
    };
    Some(fraction(from).map_or((x, end, Joined::Not), |(part, end)| (x + part, end, joined)))
}

/// `formula`, which works out a `kind`, with `unit` after each bare number that is a length by what it stands with: added to
/// one, compared with one, or one of what the formula comes to. `Width / 2 - 3` said in feet is `Width / 2 - 3'`. `of` is what
/// each parameter holds. One that doesn't read, or would grow too long, is as it was.
pub fn say_lengths(formula: &str, kind: Kind, of: &dyn Fn(&str) -> Option<Kind>, unit: &str) -> String {
    if formula.chars().count() > MAX_FORMULA {
        return formula.to_string();
    }
    let mut r = Reader::new(formula);
    let Ok(node) = r.whole() else { return formula.to_string() };
    let mut say = Say { chars: &r.chars, numbers: &r.numbers, next: 0, of, marks: !unit.contains(char::is_alphabetic), at: Vec::new() };
    say.walk(&node, power(kind));
    let mut chars = r.chars.clone();
    for at in say.at.iter().rev() {
        chars.splice(*at..*at, unit.chars());
    }
    let said: String = chars.iter().collect();
    if chars.len() <= MAX_FORMULA && parse(&said).is_ok() { said } else { formula.to_string() }
}

/// How many lengths multiplied a parameter of `kind` holds: 0 for what is no size.
fn power(kind: Kind) -> i32 {
    match kind {
        Kind::Length => 1,
        Kind::Area => 2,
        Kind::Volume => 3,
        _ => 0,
    }
}

struct Say<'a> {
    chars: &'a [char],
    /// Where each number ends in the order read, none for one that says its unit.
    numbers: &'a [Option<usize>],
    /// The number the walk comes to next.
    next: usize,
    of: &'a dyn Fn(&str) -> Option<Kind>,
    /// Whether the unit is a mark, which a fraction takes after it: `3/4"`.
    marks: bool,
    /// Where a unit goes.
    at: Vec<usize>,
}

impl Say<'_> {
    /// How many lengths multiplied `n` is, by what it reads; none where bare numbers alone decide it.
    fn power(&self, n: &Node) -> Option<i32> {
        match n {
            Node::Number(_, 0) => None,
            Node::Number(_, d) => Some(i32::from(*d)),
            Node::Name(name) => (self.of)(name).map(power),
            Node::Minus(a) => self.power(a),
            Node::Chain(first, rest) if sums(rest) => self.shared(std::iter::once(&**first).chain(rest.iter().map(|(_, n)| n))),
            Node::Chain(first, rest) => {
                let (known, free) = self.product(first, rest);
                if known == 0 && free.is_some() { None } else { Some(known) }
            }
            Node::Op('^', a, b) => match (self.power(a)?, &**b) {
                (0, _) => Some(0),
                (p, Node::Number(x, 0)) if x.abs() <= 3.0 => Some((f64::from(p) * x).round() as i32),
                _ => Some(0),
            },
            Node::Op(..) => Some(0),
            Node::Call(f, args) => match (f.to_lowercase().as_str(), args.as_slice()) {
                ("if", [_, a, b]) => self.shared([a, b].into_iter()),
                ("min" | "max", args) => self.shared(args.iter()),
                ("abs" | "round" | "roundup" | "rounddown", [a]) => self.power(a),
                ("sqrt", [a]) => self.power(a).map(|p| p / 2),
                _ => Some(0),
            },
        }
    }

    /// What `terms`, added or compared, all are: a size where one is.
    fn shared<'n>(&self, terms: impl Iterator<Item = &'n Node>) -> Option<i32> {
        terms.filter_map(|n| self.power(n)).reduce(|a, b| if a == 0 { b } else { a })
    }

    /// How many lengths the known factors of a product multiply to, and the last factor that is bare numbers and no divisor.
    fn product(&self, first: &Node, rest: &[(char, Node)]) -> (i32, Option<usize>) {
        let (mut known, mut free) = (0i32, None);
        for (i, (op, n)) in std::iter::once((&'*', first)).chain(rest.iter().map(|(op, n)| (op, n))).enumerate() {
            match (self.power(n), op) {
                (Some(p), '*') => known = known.saturating_add(p),
                (Some(p), _) => known = known.saturating_sub(p),
                (None, '*') => free = Some(i),
                (None, _) => {}
            }
        }
        (known, free)
    }

    /// Goes through `n`, wanted as `want` lengths multiplied, in the order it was read.
    fn walk(&mut self, n: &Node, want: i32) {
        match n {
            Node::Number(x, _) => {
                let end = self.numbers.get(self.next).copied().flatten();
                self.next += 1;
                if let Some(end) = end.filter(|_| want == 1 && *x != 0.0) {
                    self.at.push(self.after_fraction(end));
                }
            }
            Node::Name(_) => {}
            Node::Minus(a) => self.walk(a, want),
            Node::Chain(first, rest) if sums(rest) => {
                let want = self.power(n).unwrap_or(want);
                self.walk(first, want);
                rest.iter().for_each(|(_, n)| self.walk(n, want));
            }
            Node::Chain(first, rest) => {
                let (known, free) = self.product(first, rest);
                for (i, n) in std::iter::once(&**first).chain(rest.iter().map(|(_, n)| n)).enumerate() {
                    let own = self.power(n).unwrap_or(if free == Some(i) { want.saturating_sub(known) } else { 0 });
                    self.walk(n, own);
                }
            }
            Node::Op('^', a, b) => {
                let base = self.power(a).unwrap_or(0);
                self.walk(a, base);
                self.walk(b, 0);
            }
            Node::Op(_, a, b) => {
                let want = self.shared([&**a, &**b].into_iter()).unwrap_or(0);
                self.walk(a, want);
                self.walk(b, want);
            }
            Node::Call(f, args) => match (f.to_lowercase().as_str(), args.as_slice()) {
                ("if", [c, a, b]) => {
                    self.walk(c, 0);
                    let want = self.power(n).unwrap_or(want);
                    self.walk(a, want);
                    self.walk(b, want);
                }
                ("min" | "max" | "abs" | "round" | "roundup" | "rounddown", args) => {
                    let want = self.power(n).unwrap_or(want);
                    args.iter().for_each(|a| self.walk(a, want));
                }
                (_, args) => {
                    for a in args {
                        let own = self.power(a).unwrap_or(0);
                        self.walk(a, own);
                    }
                }
            },
        }
    }

    /// Past the `/4` of a fraction written `3/4` whose top ends at `end`, where a mark goes; else `end`.
    fn after_fraction(&self, end: usize) -> usize {
        let whole = |from: usize| self.chars.iter().skip(from).take_while(|c| c.is_ascii_digit()).count();
        let bottom = whole(end + 1);
        // The top is digits alone, as a fraction's is.
        let top = self.chars.get(..end).unwrap_or_default().iter().rev().take_while(|c| c.is_ascii_digit()).count();
        let before = end.checked_sub(top + 1).and_then(|at| self.chars.get(at));
        let after = self.chars.get(end + 1 + bottom);
        let fraction = self.marks
            && self.chars.get(end) == Some(&'/')
            && top > 0
            && bottom > 0
            && !before.is_some_and(|c| matches!(c, '.' | '/' | 'e' | 'E'))
            && !after.is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '^'))
            && self.numbers.contains(&Some(end + 1 + bottom));
        if fraction { end + 1 + bottom } else { end }
    }
}

/// Whether a chain adds and takes away, rather than multiplies and divides.
fn sums(rest: &[(char, Node)]) -> bool {
    rest.first().is_some_and(|(op, _)| matches!(op, '+' | '-'))
}
