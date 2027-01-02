//! Join into Polyline: a family's straight symbolic lines that meet end to end made one polyline of them, so a drawing of many short lines
//! takes few of the [`super::MAX_SYMBOLS`] a family holds. Two are joined only where nothing of how the family looks changes: they
//! are alike in all but their points (line style, colour, subcategory, `visible`, Visibility Settings, plane), drawn solid with
//! round ends, and nothing of another ink is drawn between them. What something else holds stays as it is: a line pinned, one a
//! dimension or a lock measures to, and one in a group.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::constraints::DimRef;
use super::{DEFAULT_WALL, Expr, Family, MAX_PROFILE, Symbol, Val, worth};
use crate::geom::P2;
use crate::ids::Guid;
use crate::lines::LineCap;
use crate::model::Model;

/// How near two lines' ends are one point, mm: a drawing's points rounded as a file keeps them.
const MEET: f64 = 1e-3;
/// How far a polyline's corner, which is mitred, may stand past the round ends of the lines it is made of, mm of paper: under
/// what a print shows. A right angle passes in every pen up to 0.28 mm, a sharper one in a finer pen, none past [`SHARPEST`].
const CORNER: f64 = 0.06;
/// The most a corner may turn, degrees: past it a polyline's corner is cut short.
const SHARPEST: f64 = 135.0;

/// What [`Family::join_lines`] did, by the places the symbols had before: those that took others in, and those gone into them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub longer: BTreeSet<usize>,
    pub gone: BTreeSet<usize>,
}

/// What a symbol's line is drawn in.
#[derive(Clone, Copy, PartialEq)]
struct Ink {
    /// Its pen, mm of paper.
    width: f64,
    color: [u8; 3],
    /// Whether it is solid, with round ends: what is joined looks as it did.
    plain: bool,
}

/// One coordinate of a line's end, to find those that meet it by: a number by the step of [`MEET`] it is in, a formula by its words.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Coord {
    Near(i64),
    Says(String),
}

type Point = [Expr; 2];

fn coord(e: &Expr) -> Coord {
    match e {
        Expr::Number(x) => Coord::Near((x / MEET).floor() as i64),
        Expr::Formula(f) => Coord::Says(f.trim().to_string()),
    }
}

/// Those a coordinate that meets `e` may be: its own step and the ones either side.
fn round(e: &Expr) -> Vec<Coord> {
    match coord(e) {
        Coord::Near(n) => (-1..=1).map(|d| Coord::Near(n.saturating_add(d))).collect(),
        says => vec![says],
    }
}

fn meet(a: &Point, b: &Point) -> bool {
    a.iter().zip(b).all(|(a, b)| match (a, b) {
        (Expr::Number(a), Expr::Number(b)) => (a - b).abs() <= MEET,
        (Expr::Formula(a), Expr::Formula(b)) => a.trim() == b.trim(),
        _ => false,
    })
}

/// Whether symbol `y` is a line through points and nothing else.
fn is_line(y: &Symbol) -> bool {
    y.line.len() >= 2
        && *y
            == Symbol {
                line: y.line.clone(),
                arc: None,
                curve: None,
                text: None,
                dot: None,
                fill: None,
                revisions: None,
                flip: None,
                ..y.clone()
            }
}

impl Family {
    /// What symbol `y`'s line is drawn in: its line style's pen, colour, pattern and ends, or with none its subcategory's or its
    /// category's; a style's by this family's own definition first (`own`), as its editor draws it, or by project `m`'s.
    fn ink(&self, m: &Model, y: &Symbol, own: bool) -> Ink {
        let style = y.style.as_deref().and_then(|n| {
            let (mine, project) = (self.line_styles.get(n), m.line_styles.get(n));
            if own { mine.or(project) } else { project.or(mine) }
        });
        if let Some(s) = style {
            return Ink { width: s.pen.mm(), color: y.color.unwrap_or(s.color), plain: s.pattern.is_none() && s.cap == LineCap::Round };
        }
        let category = m.object_style(self.category.graphics_category());
        let named = y.subcategory.as_deref();
        let mine = named.and_then(|n| self.subcategories.iter().find(|s| s.name.trim().eq_ignore_ascii_case(n.trim())));
        let look = match (mine, named.and_then(|n| self.subcategory_key(n))) {
            (Some(s), _) if own => s.style(category),
            (_, Some(key)) => m.object_style(key),
            _ => category,
        };
        Ink { width: look.projection.mm(), color: y.color.or(look.color).unwrap_or_default(), plain: look.pattern.is_none() }
    }

    /// The straight symbolic lines that meet end to end made polylines of up to [`MAX_PROFILE`] points, as the module says: of the
    /// symbols at the places `among`, or of them all with none. Each is the first of those it is made of, with that one's id, GUID
    /// and place in the list. `m` is the project whose line styles and object styles draw them.
    pub fn join_lines(&mut self, among: Option<&BTreeSet<usize>>, m: &Model) -> Joined {
        let mut done = Joined::default();
        let measured: BTreeSet<Guid> = self
            .dimensions
            .iter()
            .flat_map(|d| &d.refs)
            .filter_map(|r| match r {
                DimRef::Symbol(g, ..) => Some(*g),
                _ => None,
            })
            .chain(self.groups.iter().flat_map(|g| g.symbols.iter().copied()))
            .filter(|g| !g.is_nil())
            .collect();
        // What each symbol is drawn in, by its own styles and by the project's; none for what hides a line drawn before it, or is
        // hidden by one after it, whatever its colour. A filled area is drawn under every line and a flip arrow by no plan.
        let inks: Vec<Option<[Ink; 2]>> = self
            .symbols
            .iter()
            .map(|y| (y.text.is_none() && y.revisions.is_none()).then(|| [true, false].map(|own| self.ink(m, y, own))))
            .collect();
        let under = |y: &Symbol| y.fill.is_some() || y.flip.is_some();
        // The lines that may be joined, by what they are but for their points.
        let mut kinds: HashMap<String, usize> = HashMap::new();
        let kind: Vec<Option<usize>> = self
            .symbols
            .iter()
            .enumerate()
            .map(|(i, y)| {
                let plain = inks[i].is_some_and(|k| k.iter().all(|k| k.plain));
                if !plain || y.pinned || !is_line(y) || measured.contains(&y.guid) || among.is_some_and(|a| !a.contains(&i)) {
                    return None;
                }
                let bare = Symbol { id: 0, guid: Guid::default(), line: Vec::new(), ..y.clone() };
                let next = kinds.len();
                Some(*kinds.entry(serde_json::to_string(&bare).ok()?).or_insert(next))
            })
            .collect();
        // Where each of them ends.
        let mut ends: HashMap<[Coord; 2], Vec<usize>> = HashMap::new();
        for (i, y) in self.symbols.iter().enumerate().filter(|(i, _)| kind[*i].is_some()) {
            for p in [y.line.first(), y.line.last()].into_iter().flatten() {
                ends.entry([coord(&p[0]), coord(&p[1])]).or_default().push(i);
            }
        }
        // The values its formulas are worked out for, each type's: asked for once a formula is met.
        let types: std::cell::OnceCell<Vec<BTreeMap<String, Val>>> = std::cell::OnceCell::new();
        let types =
            || types.get_or_init(|| self.types.keys().filter_map(|t| self.values_in(t, &BTreeMap::new(), DEFAULT_WALL).ok()).collect());
        let mut lines: Vec<Vec<Point>> = self.symbols.iter().map(|y| y.line.clone()).collect();
        for i in 0..lines.len() {
            let (Some(k), Some(ink)) = (kind[i], inks[i]) else { continue };
            if done.gone.contains(&i) {
                continue;
            }
            // How far down the list one may come from: up to what is drawn in another ink, which it would go under.
            let same = |j: usize| {
                let (a, b) = (&self.symbols[i], &self.symbols[j]);
                under(b) || a.subcategory == b.subcategory && inks[j].is_some_and(|o| (0..2).all(|n| o[n].color == ink[n].color))
            };
            let stop = (i + 1..lines.len()).find(|j| !done.gone.contains(j) && !same(*j)).unwrap_or(lines.len());
            let width = ink[0].width.max(ink[1].width);
            loop {
                let line = &lines[i];
                // The end it grows at, last then first: each as a line that arrives there, its last two points.
                let grown = [false, true].into_iter().find_map(|first| {
                    let [end, before] = if first { [line.first()?, line.get(1)?] } else { [line.last()?, line.get(line.len() - 2)?] };
                    let near = round(&end[0]).into_iter().flat_map(|x| round(&end[1]).into_iter().map(move |y| [x.clone(), y]));
                    let mut found: Vec<usize> = near.filter_map(|at| ends.get(&at)).flatten().copied().collect();
                    found.sort_unstable();
                    found.dedup();
                    found.into_iter().filter(|j| *j > i && *j < stop && kind[*j] == Some(k) && !done.gone.contains(j)).find_map(|j| {
                        let other = &lines[j];
                        if line.len() + other.len() - 1 > MAX_PROFILE {
                            return None;
                        }
                        [false, true].into_iter().find_map(|turned| {
                            let mut next: Vec<Point> = other.clone();
                            if turned {
                                next.reverse();
                            }
                            (meet(next.first()?, end) && corner_holds([before, end, next.get(1)?], width, &types))
                                .then_some((first, j, next))
                        })
                    })
                });
                let Some((first, j, next)) = grown else { break };
                let line = &mut lines[i];
                if first {
                    line.reverse();
                }
                line.extend(next.into_iter().skip(1));
                if first {
                    line.reverse();
                }
                done.gone.insert(j);
                done.longer.insert(i);
            }
        }
        for (i, line) in lines.into_iter().enumerate().filter(|(i, _)| done.longer.contains(i)) {
            self.symbols[i].line = line;
        }
        let mut place = 0..;
        self.symbols.retain(|_| place.next().is_none_or(|i| !done.gone.contains(&i)));
        done
    }
}

/// Whether two lines `width` mm of paper wide that make the corner `[before, at, after]` look the same as one polyline: in every
/// type, where its points are formulas.
fn corner_holds<'a>(corner: [&Point; 3], width: f64, types: &impl Fn() -> &'a Vec<BTreeMap<String, Val>>) -> bool {
    let holds = |values: &BTreeMap<String, Val>| {
        let at = |p: &Point| Some(P2(worth(&p[0], values).ok()?, worth(&p[1], values).ok()?));
        let [Some(a), Some(b), Some(c)] = corner.map(at) else { return false };
        let (u, v) = (b - a, c - b);
        if !(u.length() > MEET && v.length() > MEET) {
            return false;
        }
        let half = (u.0 * v.1 - u.1 * v.0).atan2(u.dot(v)).abs() / 2.0;
        half <= SHARPEST.to_radians() / 2.0 && width / 2.0 * (1.0 / half.cos() - 1.0) <= CORNER
    };
    if corner.iter().all(|p| p.iter().all(|e| matches!(e, Expr::Number(_)))) {
        return holds(&BTreeMap::new());
    }
    let types = types();
    !types.is_empty() && types.iter().all(holds)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::engine::Session;

    /// An annotation family of `symbols`, each given an id of its own, and the project it is in.
    fn family(symbols: &[Value], more: Value) -> (Family, Model) {
        let mut v = json!({"category": "annotation", "types": {"Standard": {}}, "symbols": symbols});
        for (k, x) in more.as_object().unwrap() {
            v[k] = x.clone();
        }
        let mut f: Family = serde_json::from_value(v).unwrap();
        for (i, y) in f.symbols.iter_mut().enumerate() {
            y.id = i as u64 + 1;
        }
        (f, (*Session::new().model).clone())
    }

    fn line(a: [f64; 2], b: [f64; 2]) -> Value {
        json!({"line": [a, b]})
    }

    /// Every piece of line `f` draws, whichever way it runs, sorted.
    fn pieces(f: &Family) -> Vec<String> {
        let mut all: Vec<String> = f
            .symbols
            .iter()
            .flat_map(|y| y.line.windows(2))
            .map(|w| {
                let mut ends = [format!("{:?}", w[0]), format!("{:?}", w[1])];
                ends.sort();
                ends.join(" ")
            })
            .collect();
        all.sort();
        all
    }

    fn ids(f: &Family) -> Vec<u64> {
        f.symbols.iter().map(|y| y.id).collect()
    }

    #[test]
    fn lines_that_meet_become_one_whichever_way_they_run() {
        // A rectangle, its sides out of order and two of them turned round; a line that touches none of them.
        let sides = [
            line([0.0, 0.0], [10.0, 0.0]),
            line([0.0, 5.0], [0.0, 0.0]),
            line([20.0, 0.0], [30.0, 0.0]),
            line([10.0, 5.0], [10.0, 0.0]),
            line([10.0, 5.0], [0.0, 5.0]),
        ];
        let (mut f, m) = family(&sides, json!({}));
        let was = pieces(&f);
        let done = f.join_lines(None, &m);
        assert_eq!((ids(&f), &done.longer, &done.gone), (vec![1, 3], &BTreeSet::from([0]), &BTreeSet::from([1, 3, 4])));
        assert_eq!(pieces(&f), was, "the same lines drawn");
        assert_eq!((f.symbols[0].line.len(), f.symbols[0].line.first()), (5, f.symbols[0].line.last()), "closed");
        assert_eq!(f.join_lines(None, &m), Joined::default(), "nothing more to join");
        // Those asked for alone.
        let (mut f, m) = family(&sides, json!({}));
        f.join_lines(Some(&BTreeSet::from([0, 3])), &m);
        assert_eq!(ids(&f), [1, 2, 3, 5]);
    }

    /// A curve of 300 short lines, which no family holds, is five polylines, each of as many points as one takes.
    #[test]
    fn a_long_run_is_made_of_as_many_points_as_a_line_takes() {
        let at = |i: usize| [i as f64, 40.0 * (i as f64 / 50.0).sin()];
        let short: Vec<Value> = (0..300).map(|i| line(at(i), at(i + 1))).collect();
        let (mut f, m) = family(&short, json!({}));
        assert!(f.check(&|_| true).unwrap_err().starts_with("it has 300 symbols, more than the 256 a family holds"));
        let was = pieces(&f);
        f.join_lines(None, &m);
        assert_eq!(f.symbols.iter().map(|y| y.line.len()).collect::<Vec<_>>(), [64, 64, 64, 64, 49]);
        assert_eq!(pieces(&f), was);
        assert_eq!(f.check(&|_| true), Ok(()));
    }

    /// Two lines that meet, the second given `more`: whether they are joined.
    fn joined_with(more: Value, family_fields: Value) -> bool {
        let mut second = line([10.0, 0.0], [20.0, 0.0]);
        for (k, v) in more.as_object().unwrap() {
            second[k] = v.clone();
        }
        let (mut f, m) = family(&[line([0.0, 0.0], [10.0, 0.0]), second], family_fields);
        !f.join_lines(None, &m).gone.is_empty()
    }

    #[test]
    fn lines_that_differ_in_anything_but_their_points_stay_apart() {
        assert!(joined_with(json!({}), json!({})));
        assert!(joined_with(json!({"line": [[10.0004, 0.0], [20.0, 0.0]]}), json!({})), "rounded apart");
        for more in [
            json!({"line": [[10.1, 0.0], [20.0, 0.0]]}),
            json!({"style": "Medium Lines"}),
            json!({"color": [200, 0, 0]}),
            json!({"visible": "1 = 1"}),
            json!({"visibility": {"coarse": true}}),
            json!({"subcategory": "Opening"}),
            json!({"pinned": true}),
        ] {
            assert!(!joined_with(more.clone(), json!({})), "{more}");
        }
    }

    #[test]
    fn a_line_something_holds_stays_as_it_is() {
        let guid = "7d2f3d3e-93b5-4f0e-8e0c-0d5b8a3f1c11";
        let named = json!({"guid": guid});
        assert!(joined_with(named.clone(), json!({})));
        assert!(!joined_with(named.clone(), json!({"groups": [{"name": "Group 1", "symbols": [guid]}]})), "in a group");
        let dimension =
            json!([{"view": "plan", "refs": [{"plane": crate::family::CENTER_FRONT_BACK}, {"symbol": guid, "edge": 0}], "at": [0, 0, 0]}]);
        assert!(!joined_with(named, json!({"dimensions": dimension})), "measured to");
    }

    #[test]
    fn a_dashed_line_and_one_with_other_ends_stay_apart() {
        let both = |style: Value| {
            let lines = [([0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], [20.0, 0.0])].map(|(a, b)| json!({"line": [a, b], "style": "Own"}));
            let (mut f, m) = family(&lines, json!({"line_styles": {"Own": style}}));
            !f.join_lines(None, &m).gone.is_empty()
        };
        assert!(both(json!({"pen": 4})));
        assert!(!both(json!({"pen": 4, "pattern": "Dashes"})), "its dashes would start once");
        assert!(!both(json!({"pen": 4, "cap": "square"})));
    }

    /// A polyline's corner is mitred: it is one where that shows no more than the round ends did.
    #[test]
    fn a_corner_is_joined_where_it_looks_the_same() {
        let turned = |pen: u8, degrees: f64| {
            let (s, c) = degrees.to_radians().sin_cos();
            let lines = [([0.0, 0.0], [10.0, 0.0]), ([10.0, 0.0], [10.0 + 10.0 * c, 10.0 * s])];
            let lines = lines.map(|(a, b)| json!({"line": [a, b], "style": "Own"}));
            let (mut f, m) = family(&lines, json!({"line_styles": {"Own": {"pen": pen}}}));
            !f.join_lines(None, &m).gone.is_empty()
        };
        // 0.18 mm, 0.28 mm, 0.35 mm and 2 mm wide.
        assert!(turned(4, 90.0) && turned(8, 90.0) && !turned(10, 90.0) && turned(10, 60.0));
        assert!(!turned(16, 45.0) && turned(16, 10.0));
        assert!(!turned(4, 120.0) && !turned(0, 150.0) && !turned(4, 180.0));
    }

    /// Joined, a line is drawn where the first of its run is: never under what was drawn over it in another colour.
    #[test]
    fn a_line_does_not_go_under_what_was_drawn_over() {
        let between = |what: Value| {
            let (mut f, m) = family(&[line([0.0, 0.0], [10.0, 0.0]), what, line([10.0, 0.0], [20.0, 0.0])], json!({}));
            f.join_lines(None, &m);
            f.symbols.len() == 2
        };
        assert!(between(line([5.0, -5.0], [5.0, 5.0])));
        assert!(between(json!({"arc": {"centre": [5, 0], "radius": 3, "from": 0, "to": 360}})));
        assert!(between(json!({"fill": {"sketch": [{"centre": [5, 0], "radius": 3}]}})), "under every line already");
        assert!(!between(json!({"line": [[15, -5], [15, 5]], "color": [200, 0, 0]})));
        assert!(!between(json!({"text": {"at": [15, 0], "height": 3, "value": "A"}})));
    }

    #[test]
    fn formulas_join_where_they_say_the_same_and_the_corner_holds_in_every_type() {
        let parameters = json!([{"name": "Width", "kind": "length", "value": 100.0}, {"name": "Rise", "kind": "length", "value": 0.0}]);
        let ours = |x: &str, tall: f64| {
            let lines = [json!({"line": [[0, 0], ["Width / 2", 0]]}), json!({"line": [[x, 0], ["Width", "Rise"]]})];
            let types = json!({"Flat": {}, "Steep": {"Rise": tall}});
            let (mut f, m) = family(&lines, json!({"parameters": parameters, "types": types}));
            f.join_lines(None, &m);
            f.symbols.len()
        };
        assert_eq!(ours("Width / 2", 40.0), 1);
        assert_eq!(ours("Width * 0.5", 40.0), 2, "said otherwise, it may come apart in another type");
        assert_eq!(ours("Width / 2", -1e9), 1, "a right angle");
        // In a type where the second runs back over the first the corner is too sharp.
        let lines = [json!({"line": [[0, 0], ["Width / 2", 0]]}), json!({"line": [["Width / 2", 0], ["Rise", 1]]})];
        let more = |rise: f64| json!({"parameters": parameters, "types": {"Out": {"Rise": 90.0}, "Back": {"Rise": rise}}});
        for (rise, left) in [(80.0, 1), (10.0, 2)] {
            let (mut f, m) = family(&lines, more(rise));
            f.join_lines(None, &m);
            assert_eq!(f.symbols.len(), left, "{rise}");
        }
    }

    /// Through the command: too many lines say how many they are and what to do, and joined they are taken, in one step.
    #[test]
    fn the_family_command_joins_a_drawing_of_too_many_lines() {
        let at = |i: usize| [i as f64, 40.0 * (i as f64 / 50.0).sin()];
        let short: Vec<Value> = (0..300).map(|i| line(at(i), at(i + 1))).collect();
        let mut s = Session::new();
        let mut p = json!({"name": "Profile", "category": "annotation", "types": {"Standard": {}}, "symbols": short});
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains("it has 300 symbols, more than the 256 a family holds") && e.contains("`join_lines`"), "{e}");
        assert!(!s.model.families.contains_key("Profile"));
        p["join_lines"] = json!(true);
        p["dry_run"] = json!(true);
        assert_eq!(s.execute("family", &p).unwrap()["changes"]["symbols"]["joined"], 295);
        p["dry_run"] = json!(false);
        assert_eq!(s.execute("family", &p).unwrap()["joined"], 295);
        assert_eq!(s.model.families["Profile"].symbols.len(), 5);
        // From a file as well, and of a family the project has.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Curve.json");
        p.as_object_mut().unwrap().retain(|k, _| k != "join_lines" && k != "dry_run");
        std::fs::write(&path, p.to_string()).unwrap();
        assert!(s.execute("family", &json!({"path": path, "name": "Read"})).unwrap_err().contains("`join_lines`"));
        s.execute("family", &json!({"path": path, "name": "Read", "join_lines": true})).unwrap();
        assert_eq!(s.model.families["Read"].symbols.len(), 5);
        s.execute("family", &json!({"name": "Two", "category": "annotation", "types": {"Standard": {}}, "symbols": &short[..2]})).unwrap();
        assert_eq!(s.execute("family", &json!({"name": "Two", "join_lines": true})).unwrap()["joined"], 1);
        s.execute("undo", &json!({})).unwrap();
        assert_eq!(s.model.families["Two"].symbols.len(), 2);
        // Lines that meet nowhere stay too many: they are counted, not made to fit.
        let apart: Vec<Value> = (0..257).map(|i| line([0.0, 2.0 * f64::from(i)], [100.0, 2.0 * f64::from(i)])).collect();
        let apart = json!({"name": "Apart", "category": "annotation", "types": {"Standard": {}}, "symbols": apart, "join_lines": true});
        assert!(s.execute("family", &apart).unwrap_err().contains("it has 257 symbols"));
    }
}
