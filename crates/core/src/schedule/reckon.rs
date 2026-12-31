//! A schedule's formula worked out over what its fields are, not only how many: a length times a length is an area, whatever
//! the project's units. A number with no unit beside a length, an area or a volume is counted in the units the formula was
//! written in (`FormulaUnits`), which its field keeps. A field without them is an older one, worked out by `family::eval` in
//! mm, m² and m³ as it was.

use serde::{Deserialize, Serialize};

use super::Kind;
use crate::family::Node;
use crate::model::Model;
use crate::units::{AreaUnit, Units, VolumeUnit};

/// What a formula's bare numbers count: `150` beside an area is 150 of `area`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormulaUnits {
    pub length: Units,
    pub area: AreaUnit,
    pub volume: VolumeUnit,
}

impl FormulaUnits {
    /// Those project `m` shows: a length as one typed with no unit is read, so feet where it shows feet and inches.
    pub fn of(m: &Model) -> FormulaUnits {
        let imperial = m.units.imperial();
        FormulaUnits {
            length: if m.units == Units::FeetInches { Units::Feet } else { m.units },
            area: m.display.area.unwrap_or(if imperial { AreaUnit::SquareFeet } else { AreaUnit::SquareMetres }),
            volume: m.display.volume.unwrap_or(if imperial { VolumeUnit::CubicFeet } else { VolumeUnit::CubicMetres }),
        }
    }

    /// One unit of dimension `d` in mm, mm² or mm³; of one there's no name for, that power of the length's.
    fn per(&self, d: i32) -> f64 {
        match d {
            0 => 1.0,
            2 => self.area.mm2_per(),
            3 => self.volume.mm3_per(),
            d => self.length.counted().0.powi(d),
        }
    }
}

/// A value in mm, mm², mm³ (…) and which: 0 a plain number, 1 a length, 2 an area, 3 a volume.
type Measure = (f64, i32);

/// The dimension and the size in mm of one of what a field holding `kind` is kept in; none for text.
pub(super) fn held(kind: Kind) -> Option<(i32, f64)> {
    match kind {
        Kind::Text | Kind::Image => None,
        // A power counts in watts and an airflow in m³/h, as plain numbers: neither is made of lengths.
        Kind::Number | Kind::YesNo | Kind::Power | Kind::Airflow => Some((0, 1.0)),
        Kind::Length => Some((1, 1.0)),
        Kind::Area => Some((2, 1e6)),
        Kind::Volume => Some((3, 1e9)),
    }
}

fn what(d: i32) -> String {
    match d {
        0 => "a number".into(),
        1 => "a length".into(),
        2 => "an area".into(),
        3 => "a volume".into(),
        d => format!("a length to the power {d}"),
    }
}

/// The most a dimension goes to on the way to a result.
const MOST: i32 = 12;

fn within(d: i32) -> Result<i32, String> {
    if d.abs() <= MOST { Ok(d) } else { Err("it multiplies or divides too many lengths together".into()) }
}

/// What both sides of a sum or a comparison come to: the same, or a plain number's other side.
fn both(a: i32, b: i32) -> Result<i32, String> {
    match (a, b) {
        (a, b) if a == b => Ok(a),
        (0, d) | (d, 0) => Ok(d),
        (a, b) => Err(format!("{} and {} can't be added or compared: divide or multiply one first", what(a), what(b))),
    }
}

/// A power written as a number: what a length, an area or a volume may be raised to.
fn written(n: &Node) -> Option<i32> {
    match n {
        Node::Number(x, 0) if x.fract() == 0.0 && x.abs() <= f64::from(MOST) => Some(*x as i32),
        Node::Minus(a) => written(a).map(|x| -x),
        _ => None,
    }
}

/// The dimension node `n` comes to, its fields' from `get`; or why it comes to none.
fn dimension(n: &Node, get: &dyn Fn(&str) -> i32) -> Result<i32, String> {
    let plain = |n: &Node, f: &str| match dimension(n, get)? {
        0 => Ok(0),
        d => Err(format!("`{f}` takes a number, not {}", what(d))),
    };
    match n {
        Node::Number(_, d) => Ok(i32::from(*d)),
        Node::Text(s) => Err(format!("\"{s}\" isn't a number")),
        Node::Name(name) => Ok(get(name)),
        Node::Minus(a) => dimension(a, get),
        Node::Chain(first, rest) => rest.iter().try_fold(dimension(first, get)?, |d, (op, n)| {
            let e = dimension(n, get)?;
            match op {
                '*' => within(d + e),
                '/' => within(d - e),
                _ => both(d, e),
            }
        }),
        Node::Op('^', a, b) => {
            plain(b, "^")?;
            match (dimension(a, get)?, written(b)) {
                (0, _) => Ok(0),
                (d, Some(p)) => within(d * p),
                (d, None) => Err(format!("{} is raised only to a whole number written in the formula", what(d))),
            }
        }
        Node::Op(_, a, b) => both(dimension(a, get)?, dimension(b, get)?).map(|_| 0),
        Node::Call(f, args) => {
            let all = || args.iter().try_fold(0, |d, a| both(d, dimension(a, get)?));
            match f.to_lowercase().as_str() {
                "if" => {
                    let [c, a, b] = args.as_slice() else { return Err(format!("`{f}` takes a condition and two values")) };
                    dimension(c, get)?;
                    both(dimension(a, get)?, dimension(b, get)?)
                }
                "and" | "or" | "not" => {
                    for a in args {
                        dimension(a, get)?;
                    }
                    Ok(0)
                }
                "min" | "max" | "abs" | "round" | "roundup" | "rounddown" => all(),
                "sqrt" => match all()? {
                    d if d % 2 == 0 => Ok(d / 2),
                    d => Err(format!("{} has no square root", what(d))),
                },
                _ => {
                    for a in args {
                        plain(a, f)?;
                    }
                    Ok(0)
                }
            }
        }
    }
}

/// `x`, settled to six decimals: 3.0000000004 is 3, so rounding it up isn't 4.
fn settled(x: f64) -> f64 {
    let r = (x * 1e6).round() / 1e6;
    if r.is_finite() { r } else { x }
}

struct Reckoner<'a> {
    units: FormulaUnits,
    dim: &'a dyn Fn(&str) -> i32,
}

impl Reckoner<'_> {
    /// `v` as one of dimension `d`: a plain number, that many of the formula's unit of it.
    fn as_(&self, (x, from): Measure, d: i32) -> f64 {
        if from == 0 && d != 0 { x * self.units.per(d) } else { x }
    }

    /// Node `n`'s value: its names' from `get`, in mm, mm² and mm³; an `if` works out only the branch it takes.
    fn value(&self, n: &Node, get: &mut dyn FnMut(&str) -> Result<f64, String>) -> Result<Measure, String> {
        let truth = |b: bool| (f64::from(u8::from(b)), 0);
        Ok(match n {
            Node::Number(x, d) => (*x, i32::from(*d)),
            Node::Text(s) => return Err(format!("\"{s}\" isn't a number")),
            Node::Name(name) => (get(name)?, (self.dim)(name)),
            Node::Minus(a) => {
                let (x, d) = self.value(a, get)?;
                (-x, d)
            }
            Node::Chain(first, rest) => {
                let mut sum = self.value(first, get)?;
                for (op, n) in rest {
                    let v = self.value(n, get)?;
                    sum = match op {
                        '*' => (sum.0 * v.0, within(sum.1 + v.1)?),
                        '/' => (sum.0 / v.0, within(sum.1 - v.1)?),
                        op => {
                            let d = both(sum.1, v.1)?;
                            let (x, y) = (self.as_(sum, d), self.as_(v, d));
                            (if *op == '+' { x + y } else { x - y }, d)
                        }
                    };
                }
                sum
            }
            Node::Op('^', a, b) => {
                let ((x, d), (y, _)) = (self.value(a, get)?, self.value(b, get)?);
                (x.powf(y), if d == 0 { 0 } else { within(d * written(b).ok_or("a power is a whole number")?)? })
            }
            Node::Op(op, a, b) => {
                let (a, b) = (self.value(a, get)?, self.value(b, get)?);
                let d = both(a.1, b.1)?;
                // Compared as many of the formula's unit, so 500 sq ft is 500 and not a hair over.
                let (x, y) = (settled(self.as_(a, d) / self.units.per(d)), settled(self.as_(b, d) / self.units.per(d)));
                truth(match op {
                    '<' => x < y,
                    '>' => x > y,
                    'l' => x <= y,
                    'g' => x >= y,
                    _ => x == y,
                })
            }
            Node::Call(f, args) => {
                let name = f.to_lowercase();
                if name == "if" {
                    let [c, a, b] = args.as_slice() else { return Err(format!("`{f}` takes a condition and two values")) };
                    let d = dimension(n, self.dim)?;
                    let taken = if self.value(c, get)?.0 != 0.0 { a } else { b };
                    return Ok((self.as_(self.value(taken, get)?, d), d));
                }
                let mut vs = Vec::with_capacity(args.len());
                for a in args {
                    vs.push(self.value(a, get)?);
                }
                let one = || vs.first().copied().ok_or_else(|| format!("`{f}` takes a value"));
                // To a whole number of the formula's unit.
                let whole = |to: fn(f64) -> f64| {
                    one().map(|(x, d)| {
                        let per = self.units.per(d);
                        (to(settled(x / per)) * per, d)
                    })
                };
                match name.as_str() {
                    "and" => truth(vs.iter().all(|v| v.0 != 0.0)),
                    "or" => truth(vs.iter().any(|v| v.0 != 0.0)),
                    "not" => truth(one()?.0 == 0.0),
                    "min" | "max" => {
                        let d = vs.iter().try_fold(0, |d, v| both(d, v.1))?;
                        let xs = vs.iter().map(|v| self.as_(*v, d));
                        (if name == "min" { xs.fold(f64::INFINITY, f64::min) } else { xs.fold(f64::NEG_INFINITY, f64::max) }, d)
                    }
                    "abs" => {
                        let (x, d) = one()?;
                        (x.abs(), d)
                    }
                    "sqrt" => {
                        let (x, d) = one()?;
                        (x.sqrt(), d / 2)
                    }
                    "round" => whole(f64::round)?,
                    "roundup" => whole(f64::ceil)?,
                    "rounddown" => whole(f64::floor)?,
                    // The rest take plain numbers, as they do in a family.
                    _ => {
                        let plain = Node::Call(f.clone(), vs.iter().map(|v| Node::Number(v.0, 0)).collect());
                        (crate::family::worked_out(&plain)?, 0)
                    }
                }
            }
        })
    }
}

/// Why the piece `node` of a formula comes to nothing a field could hold: a length and an area added, a length to the power 5.
pub(super) fn dimensions(node: &Node, kinds: &dyn Fn(&str) -> Kind) -> Result<(), String> {
    check(node, Kind::Number, kinds)
}

/// Why the formula `node` can't come to `kind`, its fields' kinds from `kinds`; none when it can.
pub(super) fn check(node: &Node, kind: Kind, kinds: &dyn Fn(&str) -> Kind) -> Result<(), String> {
    let d = dimension(node, &|n| held(kinds(n)).map_or(0, |(d, _)| d))?;
    match (kind, held(kind)) {
        (Kind::YesNo, _) => Ok(()),
        (Kind::Number, _) if !(0..=3).contains(&d) => {
            Err(format!("it comes to {}: divide or multiply it into a number, a length, an area or a volume", what(d)))
        }
        (Kind::Number, _) => Ok(()),
        (_, Some((want, _))) if d == 0 || d == want => Ok(()),
        (_, want) => Err(format!("it comes to {}, and the field is {}", what(d), what(want.map_or(0, |(d, _)| d)))),
    }
}

/// The formula `node` worked out in `units` as a field holding `kind` keeps it (mm, m², m³, or 1 and 0 for yes and no), its fields'
/// values from `get`, each as its own field keeps it.
pub(super) fn eval(
    node: &Node,
    units: FormulaUnits,
    kind: Kind,
    kinds: &dyn Fn(&str) -> Kind,
    get: &mut dyn FnMut(&str) -> Result<f64, String>,
) -> Result<f64, String> {
    let of = |n: &str| held(kinds(n)).unwrap_or((0, 1.0));
    let r = Reckoner { units, dim: &|n| of(n).0 };
    let (x, d) = r.value(node, &mut |n| Ok(get(n)? * of(n).1))?;
    let x = match (kind, held(kind)) {
        (Kind::YesNo, _) => x,
        // A number: how many of the formula's unit of what it comes to.
        (Kind::Number, _) | (_, None) => settled(x / units.per(d)),
        (_, Some((want, per))) if d == 0 || d == want => r.as_((x, d), want) / per,
        (_, Some((want, _))) => return Err(format!("it comes to {}, and the field is {}", what(d), what(want))),
    };
    if x.is_finite() { Ok(x) } else { Err(format!("it comes to {x}, which isn't a number")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEET: FormulaUnits = FormulaUnits { length: Units::Feet, area: AreaUnit::SquareFeet, volume: VolumeUnit::CubicFeet };
    const METRIC: FormulaUnits = FormulaUnits { length: Units::Millimetres, area: AreaUnit::SquareMetres, volume: VolumeUnit::CubicMetres };

    fn check(formula: &str, kind: Kind, kinds: &dyn Fn(&str) -> Kind) -> Result<(), String> {
        super::check(&crate::family::parse(formula)?, kind, kinds)
    }

    fn eval(
        formula: &str,
        units: FormulaUnits,
        kind: Kind,
        kinds: &dyn Fn(&str) -> Kind,
        get: &mut dyn FnMut(&str) -> Result<f64, String>,
    ) -> Result<f64, String> {
        super::eval(&crate::family::parse(formula)?, units, kind, kinds, get)
    }

    fn kinds(n: &str) -> Kind {
        match n {
            "W" | "H" => Kind::Length,
            "A" => Kind::Area,
            "V" => Kind::Volume,
            _ => Kind::Number,
        }
    }

    /// With a 3 by 7 ft door, 600 sq ft and 1000 cu ft.
    fn at(formula: &str, units: FormulaUnits, kind: Kind) -> f64 {
        let x = eval(formula, units, kind, &kinds, &mut |n| {
            Ok(match n {
                "W" => 914.4,
                "H" => 2133.6,
                "A" => 600.0 * 0.092_903_04,
                "V" => 28.316_846_592,
                _ => 150.0,
            })
        });
        x.unwrap_or_else(|e| panic!("{formula}: {e}"))
    }

    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} isn't {b}");
    }

    #[test]
    fn numbers_beside_a_measure_are_in_the_formulas_units() {
        near(at("roundup(A / 150)", FEET, Kind::Number), 4.0);
        near(at("A / N", FEET, Kind::Number), 4.0);
        near(at("W * H", FEET, Kind::Number), 21.0);
        near(at("W * H", FEET, Kind::Area), 21.0 * 0.092_903_04);
        near(at("W * H", METRIC, Kind::Number), 1.950_964);
        near(at("W + 2", FEET, Kind::Length), 914.4 + 609.6);
        near(at("W + 50", METRIC, Kind::Length), 964.4);
        near(at("if(A > 600, 1, 0)", FEET, Kind::Number), 0.0);
        near(at("if(A >= 600, 1, 0)", FEET, Kind::Number), 1.0);
        near(at("if(A > 500, 0, W)", FEET, Kind::Length), 0.0);
        near(at("if(A > 700, W, 2)", FEET, Kind::Length), 609.6);
        near(at("V / A", FEET, Kind::Number), 1000.0 / 600.0);
        near(at("sqrt(A) ^ 2", FEET, Kind::Number), 600.0);
        near(at("max(W, 4)", FEET, Kind::Number), 4.0);
        near(at("W + 100 mm", FEET, Kind::Length), 1014.4);
        near(at("sin(30) * 2 + pi() * 0", FEET, Kind::Number), 1.0);
        near(at("5", FEET, Kind::Area), 5.0 * 0.092_903_04);
    }

    #[test]
    fn what_makes_no_sense_is_refused_in_words() {
        let bad = |f: &str, k: Kind| check(f, k, &kinds).unwrap_err();
        assert!(bad("W + A", Kind::Number).contains("a length and an area"));
        assert!(bad("if(1, W, A)", Kind::Number).contains("a length and an area"));
        assert!(bad("W * H", Kind::Length).contains("comes to an area, and the field is a length"));
        assert!(bad("W * A * A", Kind::Number).contains("power 5"));
        assert!(bad("1 / W", Kind::Number).contains("divide or multiply"));
        assert!(bad("sqrt(W)", Kind::Number).contains("square root"));
        assert!(bad("sin(W)", Kind::Number).contains("takes a number"));
        assert!(bad("W ^ N", Kind::Number).contains("whole number"));
        assert!(check("W * H / 2", Kind::Area, &kinds).is_ok());
        assert!(check("W > H", Kind::YesNo, &kinds).is_ok());
        // Nothing comes back as more than a number is.
        assert!(eval("A / 0", FEET, Kind::Number, &kinds, &mut |_| Ok(1.0)).is_err());
        assert!(eval("1e300 * 1e300", FEET, Kind::Number, &kinds, &mut |_| Ok(1.0)).is_err());
    }
}
