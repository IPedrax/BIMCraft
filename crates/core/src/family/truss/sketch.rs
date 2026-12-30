//! A truss family as the Family Editor draws it: each web a symbolic line of its plan, from the bottom chord of a sample truss to
//! its top one ([`Family::truss_twin`]), so lines are drawn, picked, moved and copied with the tools that are there, and taken back
//! as webs ([`Family::from_truss_twin`]). The sample is a gable of the family's own `Span`, `Peak` and `Height`, so another number
//! typed there shows the webs flex.
//!
//! A line drawn is held to the chords ([`settle`]): each end goes to the chord it is nearer to and is kept as a share of the stretch
//! it is on, from a bearing to the peak or along a panel, so a web drawn at the middle of a slope is there on every truss. A web that
//! repeats is drawn once, in the panel next to the peak ([`REPEATS`] is its line's subcategory); [`Sample::repeats`] is where the
//! others go.
//!
//! What tells a settled line from one just drawn or moved is its height: the formula of the chord it is on.

use super::*;
use crate::geom::P2;

/// The subcategory of a line that is a web in every panel; any other is drawn once.
pub const REPEATS: &str = bimcraft_i18n::msg!("Repeating Webs");

/// A panel's origin along the sample: the one next to the peak.
const PANEL_FROM: &str = "Peak - Panel + (";

/// The height of the bottom chord, written so no point drawn has it.
const BOTTOM: &str = "Height * 0";

/// The shares of a stretch an end is held to when it is near one, as a formula's divisor and factor: a thing's third is a third.
const SHARES: [(f64, &str); 5] =
    [(1.0 / 4.0, " / 4"), (1.0 / 3.0, " / 3"), (1.0 / 2.0, " / 2"), (2.0 / 3.0, " * 2 / 3"), (3.0 / 4.0, " * 3 / 4")];

/// The truss a family is drawn against, mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub span: f64,
    pub peak: f64,
    pub height: f64,
    pub panel: f64,
}

impl Sample {
    /// The one `values` say; none where a length isn't one, or the peak is off the truss.
    pub fn of(values: &BTreeMap<String, Val>) -> Option<Sample> {
        let get = |name: &str| match values.get(name) {
            Some(Val::Number(v)) if v.is_finite() && *v >= 0.0 => Some(*v),
            _ => None,
        };
        let s = Sample { span: get(SPAN)?, peak: get(PEAK)?, height: get(HEIGHT)?, panel: get(PANEL)? };
        (s.span > TOL && s.height > TOL && s.panel > TOL && s.peak <= s.span + TOL).then_some(s)
    }

    /// How high its top is `x` along.
    pub fn top(&self, x: f64) -> f64 {
        let share = if x < self.peak {
            x / self.peak
        } else if x > self.peak && self.span > self.peak {
            (self.span - x) / (self.span - self.peak)
        } else {
            1.0
        };
        share.clamp(0.0, 1.0) * self.height
    }

    /// Its chords, seen from the side: the bottom one, then the top.
    pub fn outline(&self) -> [Vec<P2>; 2] {
        let mut top = vec![P2(0.0, 0.0), P2(self.peak.min(self.span), self.height), P2(self.span, 0.0)];
        // A peak at a bearing: a top of one slope, and its end's height.
        top.dedup_by(|a, b| a.dist(*b) <= TOL);
        [vec![P2(0.0, 0.0), P2(self.span, 0.0)], top]
    }

    /// The panels the peak has either side of it, as each's lower end and which way it runs up, the one a repeated web is drawn in
    /// left out.
    fn panels(&self) -> Vec<(f64, f64)> {
        let side = |long: f64| ((long + TOL) / self.panel).floor().clamp(0.0, 64.0) as usize;
        let left = (2..=side(self.peak)).map(|k| (self.peak - self.panel * k as f64, 1.0));
        let right = (1..=side(self.span - self.peak)).map(|k| (self.peak + self.panel * k as f64, -1.0));
        left.chain(right).collect()
    }

    /// Where a repeated web goes beside the panel it is drawn in: each foot and head.
    pub fn repeats(&self, webs: &[Drawn]) -> Vec<[P2; 2]> {
        let at = |w: &Drawn, (low, way): (f64, f64)| {
            let (foot, head) = (low + w.bottom * way, low + w.top * way);
            [P2(foot, 0.0), P2(head, self.top(head))]
        };
        self.panels().into_iter().flat_map(|p| webs.iter().map(move |w| at(w, p))).filter(|[a, b]| a.dist(*b) > TOL).collect()
    }

    /// How far along its panel `x` is, for a line whose middle is at `middle`: the panel that is in, whichever it was drawn in.
    fn along_panel(&self, x: f64, middle: f64) -> f64 {
        let k = ((middle - self.peak).abs() / self.panel).floor();
        let from = if middle <= self.peak { x - (self.peak - self.panel * (k + 1.0)) } else { self.peak + self.panel * (k + 1.0) - x };
        from.clamp(0.0, self.panel)
    }
}

/// `e` as text in a formula.
fn said(e: &Expr) -> String {
    match e {
        Expr::Number(v) => format!("{v}"),
        Expr::Formula(f) => f.clone(),
    }
}

/// The formula of how high the top is at `x`.
fn top_formula(x: &str) -> String {
    format!("if(({x}) < Peak, ({x}) / Peak, if(({x}) > Peak, (Span - ({x})) / (Span - Peak), 1)) * Height")
}

/// `w` as the two points of its line, its foot first.
pub fn points(w: &Web) -> Vec<[Expr; 2]> {
    let along = |e: &Expr| if w.repeat { Expr::Formula(format!("{PANEL_FROM}{})", said(e))) } else { e.clone() };
    let (foot, head) = (along(&w.bottom), along(&w.top));
    let top = Expr::Formula(top_formula(&said(&head)));
    vec![[foot, Expr::Formula(BOTTOM.into())], [head, top]]
}

/// Symbol `y`, its line that of `w`: its kind and its two points.
pub fn drawn(y: Symbol, w: &Web) -> Symbol {
    Symbol { line: points(w), subcategory: w.repeat.then(|| REPEATS.to_string()), ..y }
}

/// Symbol `y` with the points of its line as numbers, for a drag to move: it settles again where it is let go.
pub fn loosened(y: &Symbol, values: &BTreeMap<String, Val>) -> Option<Symbol> {
    let mut y = y.clone();
    for e in y.line.iter_mut().flatten() {
        *e = Expr::Number(number(e, values, &mut HashMap::new()).ok().filter(|v| v.is_finite())?);
    }
    Some(y)
}

/// Whether `s`'s brackets pair up within it.
fn paired(s: &str) -> bool {
    let mut open = 0;
    s.chars().all(|c| {
        open += i32::from(c == '(') - i32::from(c == ')');
        open >= 0
    }) && open == 0
}

/// Whether `y` is a line, which a truss family has as its webs.
fn is_line(y: &Symbol) -> bool {
    !y.line.is_empty() && y.fill.is_none()
}

/// The web `y` is the line of; none where it isn't settled: a line just drawn, moved, or turned from one kind to the other.
pub fn web(y: &Symbol) -> Option<Web> {
    let [a, b] = y.line.as_slice() else { return None };
    let low = |p: &[Expr; 2]| matches!(&p[1], Expr::Formula(f) if f == BOTTOM);
    let (foot, head) = if low(a) { (a, b) } else { (b, a) };
    let on_top = matches!(&head[1], Expr::Formula(f) if *f == top_formula(&said(&head[0])));
    if !is_line(y) || !low(foot) || !on_top {
        return None;
    }
    let repeat = y.subcategory.as_deref() == Some(REPEATS);
    let along = |e: &Expr| {
        let inner = |f: &str| f.strip_prefix(PANEL_FROM)?.strip_suffix(')').filter(|f| paired(f)).map(str::to_string);
        match (e, repeat) {
            (Expr::Formula(f), true) => inner(f).map(|f| f.trim().parse().map_or_else(|_| Expr::Formula(f), Expr::Number)),
            (_, true) => None,
            (Expr::Formula(f), false) if f.starts_with(PANEL_FROM) => None,
            (e, false) => Some(e.clone()),
        }
    };
    Some(Web { id: y.id, guid: y.guid, bottom: along(&foot[0])?, top: along(&head[0])?, repeat })
}

/// `x` along a stretch `long`, as a share of it: `of` is the stretch's length as a formula, and `from` where it starts.
fn share(x: f64, long: f64, of: &str, from: &str, reach: f64) -> Expr {
    let start = |e: String| if from.is_empty() { Expr::Formula(e) } else { Expr::Formula(format!("{from} + {e}")) };
    if x <= reach {
        return if from.is_empty() { Expr::Number(0.0) } else { Expr::Formula(from.into()) };
    }
    if x >= long - reach {
        // The whole of `Span - Peak` past the peak is the truss's end.
        return Expr::Formula(if from.is_empty() { of } else { SPAN }.into());
    }
    let near = SHARES
        .iter()
        .filter(|(k, _)| (x - long * k).abs() <= reach)
        .min_by(|a, b| (x - long * a.0).abs().total_cmp(&(x - long * b.0).abs()));
    let of = if of.contains(' ') { format!("({of})") } else { of.to_string() };
    match near {
        Some((_, say)) => start(format!("{of}{say}")),
        None => start(format!("{of} * {}", (x / long * 1e3).round() / 1e3)),
    }
}

/// `symbols`, each line among them that isn't a web yet made one: its ends on the chords they are nearer to, at the share of their
/// stretch they are drawn at, or at a half, a third or a quarter of it, or where another web already ends, within `reach`, mm. A line
/// of more than one stretch is a web for each. None where there is nothing to settle; what `values` can't work out stays as it is.
pub fn settle(symbols: &[Symbol], values: &BTreeMap<String, Val>, reach: f64) -> Option<Vec<Symbol>> {
    if symbols.iter().all(|y| !is_line(y) || web(y).is_some()) {
        return None;
    }
    let s = Sample::of(values)?;
    let worth = |e: &Expr| number(e, values, &mut HashMap::new()).ok().filter(|v| v.is_finite());
    // Where the settled webs end, on the bottom chord and on the top, and whether in a panel.
    let mut ends: Vec<(bool, bool, f64, Expr)> = Vec::new();
    for w in symbols.iter().filter_map(web) {
        for (top, e) in [(false, &w.bottom), (true, &w.top)] {
            if let Some(v) = worth(e) {
                ends.push((w.repeat, top, v, e.clone()));
            }
        }
    }
    let mut out = Vec::new();
    for y in symbols {
        let at: Option<Vec<P2>> = y.line.iter().map(|p| Some(P2(worth(&p[0])?, worth(&p[1])?))).collect();
        let Some(at) = at.filter(|at| at.len() >= 2 && is_line(y) && web(y).is_none()) else {
            out.push(y.clone());
            continue;
        };
        let repeat = y.subcategory.as_deref() == Some(REPEATS);
        for (k, w) in at.windows(2).enumerate() {
            // How much nearer the top chord than the bottom one an end is: the one that is more so is the web's head.
            let nearer = |p: P2| p.1 - s.top(p.0.clamp(0.0, s.span)) / 2.0;
            let (foot, head) = if nearer(w[0]) <= nearer(w[1]) { (w[0], w[1]) } else { (w[1], w[0]) };
            let middle = (foot.0 + head.0) / 2.0;
            let mut along = |top: bool, x: f64| {
                let x = if repeat { s.along_panel(x, middle) } else { x.clamp(0.0, s.span) };
                let near = ends.iter().filter(|(r, t, v, _)| *r == repeat && *t == top && (v - x).abs() <= reach);
                if let Some((.., e)) = near.min_by(|a, b| (a.2 - x).abs().total_cmp(&(b.2 - x).abs())) {
                    return e.clone();
                }
                let e = match repeat {
                    true => share(x, s.panel, PANEL, "", reach),
                    false if x <= s.peak => share(x, s.peak, PEAK, "", reach),
                    false => share(x - s.peak, s.span - s.peak, "Span - Peak", PEAK, reach),
                };
                ends.push((repeat, top, x, e.clone()));
                e
            };
            let web = Web { bottom: along(false, foot.0), top: along(true, head.0), repeat, ..Web::default() };
            // The first keeps the line's own id.
            let (id, guid) = if k == 0 { (y.id, y.guid) } else { Default::default() };
            out.push(Symbol { id, guid, line: points(&web), ..y.clone() });
        }
    }
    Some(out)
}

impl Family {
    /// This truss family as the Family Editor edits it: its webs as lines of its plan.
    pub fn truss_twin(&self) -> Option<Family> {
        if !self.is_truss() {
            return None;
        }
        let line = |w: &Web| drawn(Symbol { id: w.id, guid: w.guid, ..Symbol::default() }, w);
        let mut twin = self.clone();
        let webs: Vec<Symbol> = twin.webs.drain(..).map(|w| line(&w)).collect();
        twin.symbols.splice(0..0, webs);
        Some(twin)
    }

    /// The truss family `twin` stands for: its lines its webs, one not settled yet settled for the family's first type.
    pub fn from_truss_twin(mut twin: Family) -> Family {
        let values = twin.types.keys().next().and_then(|t| twin.values(t, &BTreeMap::new()).ok()).unwrap_or_default();
        let symbols = settle(&twin.symbols, &values, 1.0).unwrap_or_else(|| std::mem::take(&mut twin.symbols));
        (twin.webs, twin.symbols) = (Vec::new(), Vec::new());
        // A group is of symbols: a web is in none.
        (twin.groups, twin.arrays) = (Vec::new(), Vec::new());
        for y in symbols {
            match web(&y) {
                Some(w) => twin.webs.push(w),
                None => twin.symbols.push(y),
            }
        }
        twin
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(span: f64, peak: f64) -> BTreeMap<String, Val> {
        let mut f = template();
        for (name, v) in [(SPAN, span), (PEAK, peak)] {
            f.parameters.iter_mut().find(|p| p.name == name).unwrap().value = serde_json::json!(v);
        }
        f.values("Standard", &BTreeMap::new()).unwrap()
    }

    fn line(at: &[[f64; 2]], repeat: bool) -> Symbol {
        let line = at.iter().map(|p| p.map(Expr::Number)).collect();
        Symbol { line, subcategory: repeat.then(|| REPEATS.to_string()), ..Symbol::default() }
    }

    /// The webs `lines` settle to on the sample truss: 7200 long, its peak at 3600, 1800 high, its panels 1800.
    fn webs(lines: &[Symbol], reach: f64) -> Vec<(String, String)> {
        let settled = settle(lines, &values(7200.0, 3600.0), reach).unwrap();
        settled.iter().map(|y| web(y).unwrap_or_else(|| panic!("{y:?}"))).map(|w| (said(&w.bottom), said(&w.top))).collect()
    }

    fn says(foot: &str, head: &str) -> (String, String) {
        (foot.into(), head.into())
    }

    #[test]
    fn a_line_drawn_is_a_web_between_the_chords_at_shares_of_the_truss() {
        // The Fink's left half, drawn a little off, one line of two stretches; its foot is one place.
        let w = [[1790.0, 910.0], [2410.0, -15.0], [3590.0, 1790.0]];
        assert_eq!(webs(&[line(&w, false)], 30.0), [says("Peak * 2 / 3", "Peak / 2"), says("Peak * 2 / 3", "Peak")]);
        // Past the peak, and past the end.
        let right = [line(&[[5400.0, 0.0], [5400.0, 900.0]], false), line(&[[7300.0, 0.0], [4320.0, 1500.0]], false)];
        assert_eq!(
            webs(&right, 5.0),
            [says("Peak + (Span - Peak) / 2", "Peak + (Span - Peak) / 2"), says("Span", "Peak + (Span - Peak) * 0.2")]
        );
        // Near no share, another web's end is taken: they meet.
        let two = [line(&[[1500.0, 0.0], [1500.0, 750.0]], false), line(&[[1510.0, 0.0], [3600.0, 1800.0]], false)];
        assert_eq!(webs(&two, 20.0)[1].0, "Peak * 0.417");
    }

    #[test]
    fn a_repeated_web_drawn_in_any_panel_is_the_same_web() {
        // From the lower end's top to the higher end's foot: next to the peak, by the bearing, and on the other slope.
        for at in [[[1800.0, 900.0], [3600.0, 0.0]], [[0.0, 0.0], [1800.0, 0.0]], [[5400.0, 900.0], [3600.0, 0.0]]] {
            assert_eq!(webs(&[line(&at, true)], 10.0), [says("Panel", "0")], "{at:?}");
        }
        let s = Sample::of(&values(7200.0, 3600.0)).unwrap();
        // Three more panels: the bearing's has a web lying on its chord, which the truss leaves out.
        let more = s.repeats(&[Drawn { web: Guid::new(), bottom: 1800.0, top: 0.0 }]);
        assert_eq!(more, [[P2(1800.0, 0.0), P2(0.0, 0.0)], [P2(3600.0, 0.0), P2(5400.0, 900.0)], [P2(5400.0, 0.0), P2(7200.0, 0.0)]]);
    }

    #[test]
    fn a_family_opened_and_kept_is_the_same_and_its_lines_flex_with_the_sample() {
        for (name, family) in crate::truss::starters::library(crate::language::Language::English) {
            let f: Family = serde_json::from_value(family).unwrap();
            let twin = f.truss_twin().unwrap();
            assert_eq!((twin.webs.len(), twin.symbols.len()), (0, f.webs.len()), "{name}");
            // Its lines lie on the chords, whatever the truss's shape: one slope either way too.
            for v in [values(7200.0, 3600.0), values(9000.0, 3000.0), values(6000.0, 6000.0), values(6000.0, 0.0)] {
                let s = Sample::of(&v).unwrap();
                for y in twin.symbols.iter().filter(|y| y.subcategory.is_none()) {
                    let at = |p: &[Expr; 2]| p.each_ref().map(|e| number(e, &v, &mut HashMap::new()).unwrap());
                    let [foot, head] = [at(&y.line[0]), at(&y.line[1])];
                    assert!(foot[1].abs() < 1e-6 && (head[1] - s.top(head[0])).abs() < 1e-6, "{name}: {foot:?} to {head:?}");
                }
                assert_eq!(settle(&twin.symbols, &v, 50.0), None, "nothing to settle");
            }
            assert_eq!(Family::from_truss_twin(twin), f, "{name}");
        }
    }

    #[test]
    fn a_web_turned_into_a_repeating_one_stays_where_it_is_drawn() {
        let once = settle(&[line(&[[1800.0, 0.0], [3600.0, 1800.0]], false)], &values(7200.0, 3600.0), 10.0).unwrap();
        let mut y = once[0].clone();
        y.subcategory = Some(REPEATS.into());
        assert_eq!(web(&y), None);
        let again = settle(&[y], &values(7200.0, 3600.0), 10.0).unwrap();
        let w = web(&again[0]).unwrap();
        assert_eq!((said(&w.bottom).as_str(), said(&w.top).as_str(), w.repeat), ("0", "Panel", true));
        let mut y = again[0].clone();
        y.subcategory = None;
        let back = settle(&[y], &values(7200.0, 3600.0), 10.0).unwrap();
        assert_eq!(back[0].line, once[0].line);
    }
}
