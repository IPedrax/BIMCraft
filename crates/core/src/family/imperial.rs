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
///
/// Straight after a `*`, `/` or `^`, `2-1/2"` could be meant either way, so it is refused.
pub(super) fn quantity(chars: &[char], at: usize) -> Result<Option<Quantity>, String> {
    let q = read(chars, at);
    let dashed = q.as_ref().is_some_and(|q| q.length) && matches!(amount(chars, at), Some((_, _, Joined::Dash)));
    let before = chars.get(..at).unwrap_or_default().iter().rev().find(|c| !c.is_whitespace());
    if let Some(op) = before.filter(|c| dashed && matches!(c, '*' | '/' | '^')) {
        return Err(format!("a dash after a number `{op}` works on may join a fraction or take it away: write `2 1/2\"` or `2 - 1/2\"`"));
    }
    Ok(q)
}

fn read(chars: &[char], at: usize) -> Option<Quantity> {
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
/// one, compared with one, or what makes a product come to what is wanted of it. `Width / 2 - 3` in a length said in feet is
/// `Width / 2 - 3'`, and `rounddown(Width / 16) + 1` in a number, said in inches, `rounddown(Width / 16") + 1`. `of` is what each
/// parameter holds. One that doesn't read, or would read as anything but itself with those units, is as it was.
pub fn say_lengths(formula: &str, kind: Kind, of: &dyn Fn(&str) -> Option<Kind>, unit: &str) -> String {
    let as_it_was = || formula.to_string();
    if formula.chars().count() > MAX_FORMULA {
        return as_it_was();
    }
    let mut r = Reader::new(formula);
    let Ok(mut node) = r.whole() else { return as_it_was() };
    let mut say = Say { numbers: &r.numbers, next: 0, of, lengths: Vec::new() };
    say.walk(&node, power(kind));
    let lengths = say.lengths;
    let Ok(Node::Number(mm, 1)) = parse(&format!("1{unit}")) else { return as_it_was() };
    // A mark goes after the whole of a fraction: `3/4"`.
    let fractions = !unit.contains(char::is_alphabetic);
    let mut wanted =
        Wanted { chars: &r.chars, numbers: &r.numbers, next: 0, lengths: &lengths, fractions, mm, at: Vec::new(), slashes: Vec::new() };
    wanted.give(&mut node);
    let (at, slashes) = (wanted.at, wanted.slashes);
    // As it is typed; else, where a mark would join what it stands against (`Width/2-1/2"` is Width over 2 1/2"), with spaces
    // round the dashes and slashes after its bare numbers.
    [false, true]
        .into_iter()
        .map(|apart| written(&r, (&at, &slashes), unit, apart))
        .find(|said| said.chars().count() <= MAX_FORMULA && parse(said).is_ok_and(|n| same(&n, &node)))
        .unwrap_or_else(as_it_was)
}

/// The formula read by `r` with `unit` at each place of `at`, `apart` with spaces round a dash or a slash tight after a bare number
/// (but for a fraction's own, `slashes`).
fn written(r: &Reader, (at, slashes): (&[usize], &[usize]), unit: &str, apart: bool) -> String {
    let mut out = String::new();
    for (i, c) in r.chars.iter().enumerate() {
        if at.contains(&i) {
            out.push_str(unit);
        }
        if apart && matches!(c, '-' | '/') && r.numbers.contains(&Some(i)) && !slashes.contains(&i) {
            out.extend([' ', *c]);
            if r.chars.get(i + 1).is_some_and(|c| !c.is_whitespace()) {
                out.push(' ');
            }
        } else {
            out.push(*c);
        }
    }
    if at.contains(&r.chars.len()) {
        out.push_str(unit);
    }
    out
}

/// Whether two formulas read alike, their numbers to a rounding.
fn same(a: &Node, b: &Node) -> bool {
    match (a, b) {
        (Node::Number(x, d), Node::Number(y, e)) => d == e && (x - y).abs() <= 1e-9 * x.abs().max(y.abs()),
        (Node::Name(a), Node::Name(b)) => a == b,
        (Node::Minus(a), Node::Minus(b)) => same(a, b),
        (Node::Chain(a, x), Node::Chain(b, y)) => {
            same(a, b) && x.len() == y.len() && x.iter().zip(y).all(|((p, a), (q, b))| p == q && same(a, b))
        }
        (Node::Op(p, a, x), Node::Op(q, b, y)) => p == q && same(a, b) && same(x, y),
        (Node::Call(f, x), Node::Call(g, y)) => f == g && x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        _ => false,
    }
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

/// Which bare numbers are lengths.
struct Say<'a> {
    /// Where each number ends in the order read, none for one that says its unit.
    numbers: &'a [Option<usize>],
    /// The number the walk comes to next.
    next: usize,
    of: &'a dyn Fn(&str) -> Option<Kind>,
    /// The numbers that are, by their place in `numbers`.
    lengths: Vec<usize>,
}

impl Say<'_> {
    /// How many lengths multiplied `n` is, by what it reads; none where a bare number in it could make it another.
    fn power(&self, n: &Node) -> Option<i32> {
        match n {
            Node::Number(_, 0) => None,
            Node::Number(_, d) => Some(i32::from(*d)),
            Node::Text(_) => None,
            Node::Name(name) => (self.of)(name).map(power),
            Node::Minus(a) => self.power(a),
            Node::Chain(first, rest) if sums(rest) => shared(terms(first, rest).map(|(_, n)| self.power(n))),
            Node::Chain(first, rest) => {
                terms(first, rest).try_fold(0i32, |sum, (op, n)| self.power(n).map(|p| sum.saturating_add(signed(op, p))))
            }
            Node::Op('^', a, b) => raised(self.power(a)?, b),
            Node::Op(..) => Some(0),
            Node::Call(f, args) => match (f.to_lowercase().as_str(), args.as_slice()) {
                ("if", [_, a, b]) => shared([self.power(a), self.power(b)].into_iter()),
                ("min" | "max", args) => shared(args.iter().map(|a| self.power(a))),
                ("abs" | "round" | "roundup" | "rounddown", [a]) => self.power(a),
                ("sqrt", [a]) => self.power(a).map(|p| p / 2),
                _ => Some(0),
            },
        }
    }

    /// What `n` most likely is where nothing beside it says: its bare factors numbers (`Width / 2` a length), but in a rounding,
    /// which counts, a bare divisor a length (`rounddown(Width / 16)` a number); none where it is bare numbers alone.
    fn likely(&self, n: &Node) -> Option<i32> {
        if let Some(p) = self.power(n) {
            return Some(p);
        }
        match n {
            Node::Minus(a) => self.likely(a),
            Node::Chain(first, rest) if sums(rest) => shared(terms(first, rest).map(|(_, n)| self.likely(n))),
            Node::Chain(first, rest) => {
                terms(first, rest).filter_map(|(op, n)| self.likely(n).map(|p| signed(op, p))).reduce(|a, b| a.saturating_add(b))
            }
            Node::Op('^', a, b) => raised(self.likely(a)?, b),
            Node::Call(f, args) => match (f.to_lowercase().as_str(), args.as_slice()) {
                ("if", [_, a, b]) => shared([self.likely(a), self.likely(b)].into_iter()),
                ("min" | "max", args) => shared(args.iter().map(|a| self.likely(a))),
                ("round" | "roundup" | "rounddown", [a]) => {
                    let p = self.likely(a)?;
                    let counts = matches!(a, Node::Chain(first, rest) if p == 1 && !sums(rest)
                        && terms(first, rest).any(|(op, n)| op == '/' && self.likely(n).is_none()));
                    Some(if counts { 0 } else { p })
                }
                ("abs", [a]) => self.likely(a),
                ("sqrt", [a]) => self.likely(a).map(|p| p / 2),
                _ => None,
            },
            _ => None,
        }
    }

    /// Goes through `n`, wanted as `want` lengths multiplied, in the order it was read.
    fn walk(&mut self, n: &Node, want: i32) {
        match n {
            Node::Number(x, _) => {
                if want == 1 && *x != 0.0 && self.numbers.get(self.next).is_some_and(Option::is_some) {
                    self.lengths.push(self.next);
                }
                self.next += 1;
            }
            Node::Name(_) | Node::Text(_) => {}
            Node::Minus(a) => self.walk(a, want),
            Node::Chain(first, rest) if sums(rest) => {
                let want = self.power(n).unwrap_or(want);
                for (_, n) in terms(first, rest) {
                    self.walk(n, want);
                }
            }
            Node::Chain(first, rest) => {
                let mut own: Vec<i32> = Vec::new();
                let (mut short, mut top, mut bottom, mut other) = (want, None, None, None);
                for (i, (op, n)) in terms(first, rest).enumerate() {
                    let p = self.likely(n);
                    own.push(p.unwrap_or(0));
                    short = short.saturating_sub(signed(op, p.unwrap_or(0)));
                    match (p, op) {
                        (None, '*') => top = Some(i),
                        (None, _) => bottom = Some(i),
                        _ if self.power(n).is_none() => other = Some((i, op)),
                        _ => {}
                    }
                }
                // What it is short of, or has too many of, is a bare factor's; or one's that could be either.
                let bare = if short > 0 { top } else { bottom };
                match (bare, other) {
                    (Some(i), _) if short != 0 => own[i] = short.saturating_abs(),
                    (None, Some((i, op))) => own[i] = own[i].saturating_add(signed(op, short)),
                    _ => {}
                }
                for ((_, n), own) in terms(first, rest).zip(own) {
                    self.walk(n, own);
                }
            }
            Node::Op('^', a, b) => {
                let root = match **b {
                    Node::Number(x, 0) if (1.0..=3.0).contains(&x) && x.fract() == 0.0 && want % x as i32 == 0 => want / x as i32,
                    _ => 0,
                };
                let base = self.power(a).unwrap_or(root);
                self.walk(a, base);
                self.walk(b, 0);
            }
            Node::Op(_, a, b) => {
                let known = shared([self.power(a), self.power(b)].into_iter());
                let want = known.or_else(|| shared([self.likely(a), self.likely(b)].into_iter())).unwrap_or(0);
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
                ("sqrt", [a]) => {
                    let want = self.power(a).unwrap_or(want.saturating_mul(2));
                    self.walk(a, want);
                }
                (_, args) => args.iter().for_each(|a| self.walk(a, 0)),
            },
        }
    }
}

/// A chain's terms, each with the operator before it: the first's, `*` (or `+`, which nothing asks).
fn terms<'n>(first: &'n Node, rest: &'n [(char, Node)]) -> impl Iterator<Item = (char, &'n Node)> {
    std::iter::once(('*', first)).chain(rest.iter().map(|(op, n)| (*op, n)))
}

/// What a factor of `p` lengths brings after `op`.
fn signed(op: char, p: i32) -> i32 {
    if op == '/' { p.saturating_neg() } else { p }
}

/// What terms added or compared all are: a size where one is.
fn shared(powers: impl Iterator<Item = Option<i32>>) -> Option<i32> {
    powers.flatten().reduce(|a, b| if a == 0 { b } else { a })
}

/// What `p` lengths multiplied come to raised to `by`, where that is a number written there.
fn raised(p: i32, by: &Node) -> Option<i32> {
    match by {
        Node::Number(x, 0) if x.abs() <= 3.0 => Some((f64::from(p) * x).round() as i32),
        _ => Some(0),
    }
}

/// Gives the numbers that are lengths their unit, in the formula read, and finds where each unit is written.
struct Wanted<'a> {
    chars: &'a [char],
    numbers: &'a [Option<usize>],
    next: usize,
    lengths: &'a [usize],
    /// Whether a fraction takes its unit after it.
    fractions: bool,
    mm: f64,
    /// Where each unit goes, and the slash of each fraction that takes one.
    at: Vec<usize>,
    slashes: Vec<usize>,
}

impl Wanted<'_> {
    fn give(&mut self, n: &mut Node) {
        match n {
            Node::Number(x, d) => {
                if self.lengths.contains(&self.next)
                    && let Some(Some(end)) = self.numbers.get(self.next)
                {
                    self.at.push(*end);
                    (*x, *d) = (*x * self.mm, 1);
                }
                self.next += 1;
            }
            Node::Name(_) | Node::Text(_) => {}
            Node::Minus(a) => self.give(a),
            Node::Chain(first, rest) => {
                self.give(first);
                let mut k = 0;
                while k < rest.len() {
                    // The number a fraction's top is, with its unit already; the fraction is one number.
                    let bottom = (self.fractions && rest[k].0 == '/').then(|| self.fraction(&rest[k].1)).flatten();
                    let top = if k == 0 { &mut **first } else { &mut rest[k - 1].1 };
                    if let (Some((bottom, end)), Some(x)) = (bottom, bare(top)) {
                        *x /= bottom;
                        if let Some(at) = self.at.last_mut() {
                            self.slashes.push(*at);
                            *at = end;
                        }
                        self.next += 1;
                        rest.remove(k);
                        continue;
                    }
                    self.give(&mut rest[k].1);
                    k += 1;
                }
                if rest.is_empty() {
                    let only = std::mem::replace(&mut **first, Node::Number(0.0, 0));
                    *n = only;
                }
            }
            Node::Op(_, a, b) => {
                self.give(a);
                self.give(b);
            }
            Node::Call(_, args) => args.iter_mut().for_each(|a| self.give(a)),
        }
    }

    /// `n` as the bottom of the fraction whose top was just given its unit (`3/4`, whole numbers with nothing between them): how
    /// much it is and where it ends.
    fn fraction(&self, n: &Node) -> Option<(f64, usize)> {
        let Node::Number(bottom, 0) = n else { return None };
        let end = self.at.last().copied().filter(|end| self.next > 0 && self.numbers.get(self.next - 1) == Some(&Some(*end)))?;
        let to = self.numbers.get(self.next).copied().flatten().filter(|_| !self.lengths.contains(&self.next))?;
        let digits = |cs: &[char]| !cs.is_empty() && cs.iter().all(char::is_ascii_digit);
        let top = self.chars.get(..end)?.iter().rev().take_while(|c| c.is_ascii_digit()).count();
        let before = end.checked_sub(top + 1).and_then(|at| self.chars.get(at));
        let whole = top > 0 && !before.is_some_and(|c| matches!(c, '.' | 'e' | 'E'));
        (whole && self.chars.get(end) == Some(&'/') && digits(self.chars.get(end + 1..to)?) && *bottom != 0.0).then_some((*bottom, to))
    }
}

/// The number `n` is, or takes away from nothing.
fn bare(n: &mut Node) -> Option<&mut f64> {
    match n {
        Node::Number(x, 1) => Some(x),
        Node::Minus(a) => bare(a),
        _ => None,
    }
}

/// Whether a chain adds and takes away, rather than multiplies and divides.
fn sums(rest: &[(char, Node)]) -> bool {
    rest.first().is_some_and(|(op, _)| matches!(op, '+' | '-'))
}
