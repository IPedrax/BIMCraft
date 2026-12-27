//! Which face of its form each triangle of a built piece is, keyed by what the form was drawn with, so a face is
//! named the same across flexes and edits that keep the sketch's lines: a cap ([`FormFace::Start`], [`FormFace::End`]),
//! the side a profile line sweeps ([`FormFace::Side`], by the line's GUID; an arc or a circle is one face, all its chords
//! the line's), the side a blend's top line alone makes ([`FormFace::TopSide`]), an edge of a profile whose lines have no
//! GUID ([`FormFace::Edge`], by the line's place), a face a void or a solid cut into it ([`FormFace::Cut`], by the cutter's
//! GUID and its own face), and anything else ([`FormFace::All`]: a mesh form). Nothing here is kept in a file: the tags are
//! worked out with the triangles ([`super::Piece::faces`]) and never change them.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::geom::{P2, Region};
use crate::ids::Guid;

/// A face of a form, as its triangles are tagged. In JSON: `"start"`, `"end"`, `"all"`, `{"side": L}`,
/// `{"side": L, "along": P}`, `{"top_side": T}`, `{"edge": i}`, `{"cut": G, "face": …}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FormFace {
    /// The cap at its start: an extrusion's `from` end, a blend's base, a sweep's or a swept blend's path start, a part
    /// revolve's first end.
    Start,
    /// The cap at its end: an extrusion's `to` end, a blend's top, a path's end, a part revolve's last end.
    End,
    /// The whole form: a mesh's, or a face nothing else names.
    All,
    /// The side swept from profile line `line`; a Sweep's (and a Swept Blend's) as it goes `along` a line of its path.
    Side { line: Guid, along: Option<Guid> },
    /// A blend's side that comes from a line of its top alone (the base's corner held while the top's line passes). A top
    /// line without a GUID has no key of its own here (there is no top edge by place): its sides are [`FormFace::All`]. A
    /// Swept Blend's are keyed so too, with no path line: one key for that side along the whole path.
    TopSide(Guid),
    /// The side swept from the profile line at this place in the profile, where the lines have no GUID.
    Edge(usize),
    /// A face made by cutter `by`, a void or solid. `face` names a face of the cutter's original geometry. A cutter without
    /// a GUID makes faces keyed as [`FormFace::All`].
    Cut { by: Guid, face: Box<FormFace> },
}

impl FormFace {
    /// The side profile line `line` sweeps.
    pub fn side(line: Guid) -> FormFace {
        FormFace::Side { line, along: None }
    }

    /// This key with each GUID it names (a side's line and path line, a top side's line, a cut's form, at every depth) given
    /// to `to`, which may put another in its place: as a copy of the form, or a staged copy of the family, names it.
    pub fn renamed(&self, to: &dyn Fn(Guid) -> Guid) -> FormFace {
        match self {
            FormFace::Side { line, along } => FormFace::Side { line: to(*line), along: along.map(to) },
            FormFace::TopSide(t) => FormFace::TopSide(to(*t)),
            FormFace::Cut { by, face } => FormFace::Cut { by: to(*by), face: Box::new(face.renamed(to)) },
            k => k.clone(),
        }
    }

    /// This side as it goes along path line `path`: a side keeps its line and takes the path's; anything else stays.
    pub fn along(self, path: Option<Guid>) -> FormFace {
        match (self, path) {
            (FormFace::Side { line, along: None }, Some(p)) => FormFace::Side { line, along: Some(p) },
            (k, _) => k,
        }
    }
}

/// What a bad key is told: every shape a face takes, and what it got (cut short).
fn shapes(got: &serde_json::Value) -> String {
    let mut said = got.to_string();
    if said.chars().count() > 60 {
        said = said.chars().take(60).collect::<String>() + "…";
    }
    format!(
        r#"a face is "start", "end", "all", {{"side": L}}, {{"side": L, "along": P}}, {{"top_side": T}}, {{"edge": i}} or {{"cut": G, "face": …}}; got {said}"#
    )
}

impl FormFace {
    /// A key from its JSON; a value that is none of the shapes refused, naming them all.
    fn read(v: &serde_json::Value) -> Result<FormFace, String> {
        use serde_json::Value;
        let guid = |x: Option<&Value>| x.and_then(|g| serde_json::from_value::<Guid>(g.clone()).ok());
        let found = match v {
            Value::String(s) => match s.as_str() {
                "start" => Some(FormFace::Start),
                "end" => Some(FormFace::End),
                "all" => Some(FormFace::All),
                _ => None,
            },
            Value::Object(o) => {
                let mut keys: Vec<&str> = o.keys().map(String::as_str).collect();
                keys.sort_unstable();
                match keys.as_slice() {
                    ["side"] => guid(o.get("side")).map(FormFace::side),
                    ["along", "side"] => {
                        guid(o.get("side")).zip(guid(o.get("along"))).map(|(line, p)| FormFace::Side { line, along: Some(p) })
                    }
                    ["top_side"] => guid(o.get("top_side")).map(FormFace::TopSide),
                    ["edge"] => o.get("edge").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).map(FormFace::Edge),
                    ["cut", "face"] => match (guid(o.get("cut")), o.get("face")) {
                        (Some(by), Some(face)) => return Ok(FormFace::Cut { by, face: Box::new(FormFace::read(face)?) }),
                        _ => None,
                    },
                    _ => None,
                }
            }
            _ => None,
        };
        found.ok_or_else(|| shapes(v))
    }

    /// Its JSON.
    fn json(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            FormFace::Start => json!("start"),
            FormFace::End => json!("end"),
            FormFace::All => json!("all"),
            FormFace::Side { line, along: None } => json!({"side": line}),
            FormFace::Side { line, along: Some(p) } => json!({"side": line, "along": p}),
            FormFace::TopSide(t) => json!({"top_side": t}),
            FormFace::Edge(i) => json!({"edge": i}),
            FormFace::Cut { by, face } => json!({"cut": by, "face": face.json()}),
        }
    }
}

impl Serialize for FormFace {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.json().serialize(s)
    }
}

impl<'de> Deserialize<'de> for FormFace {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<FormFace, D::Error> {
        FormFace::read(&serde_json::Value::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

/// A piece's face keys, each once, numbered as its triangles' tags index them.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub keys: Vec<FormFace>,
    at: HashMap<FormFace, u32>,
}

impl Table {
    /// The table of `keys` (each once already).
    pub fn of(keys: Vec<FormFace>) -> Table {
        let at = keys.iter().enumerate().map(|(i, k)| (k.clone(), i as u32)).collect();
        Table { keys, at }
    }

    /// `key`'s number, given it the first time.
    pub fn id(&mut self, key: FormFace) -> u32 {
        if let Some(i) = self.at.get(&key) {
            return *i;
        }
        let i = self.keys.len() as u32;
        self.at.insert(key.clone(), i);
        self.keys.push(key);
        i
    }

    /// [`FormFace::All`]'s number: what a tag that names no key is.
    pub fn all(&mut self) -> u32 {
        self.id(FormFace::All)
    }

    /// Each edge of each ring of `edges` numbered; a ring or an edge `edges` lacks, [`FormFace::All`]. `rings` is how many
    /// edges each ring has, in the order the builders walk them.
    pub fn edges(&mut self, edges: &[Vec<FormFace>], rings: impl Iterator<Item = usize>) -> Vec<Vec<u32>> {
        rings
            .enumerate()
            .map(|(r, n)| (0..n).map(|e| self.id(edges.get(r).and_then(|x| x.get(e)).cloned().unwrap_or(FormFace::All))).collect())
            .collect()
    }
}

/// `faces` and `keys` with every key no triangle uses taken out, the tags renumbered to match (a full revolve's caps, a
/// cutter's face that made none of the piece's): a piece names only the faces it has.
pub fn prune(faces: &mut [u32], keys: &mut Vec<FormFace>) {
    let mut used = vec![false; keys.len()];
    for f in faces.iter() {
        if let Some(u) = used.get_mut(*f as usize) {
            *u = true;
        }
    }
    let mut to = vec![0u32; keys.len()];
    let mut next = 0u32;
    for (i, u) in used.iter().enumerate() {
        if *u {
            to[i] = next;
            next += 1;
        }
    }
    let mut i = 0;
    keys.retain(|_| {
        i += 1;
        used[i - 1]
    });
    // A tag past the keys stays past them: its piece is checked, not mended, here.
    faces.iter_mut().for_each(|f| *f = to.get(*f as usize).copied().unwrap_or(next));
}

/// The lines a profile was drawn with, each its key and the points it is drawn through (an arc's chords), to find which
/// one an edge of the loops they make lies along.
#[derive(Clone, Debug, Default)]
pub struct Traced {
    lines: Vec<(FormFace, Vec<P2>, [P2; 2])>,
}

impl Traced {
    pub fn new(lines: impl IntoIterator<Item = (FormFace, Vec<P2>)>) -> Traced {
        let grown = crate::model::TOL;
        let lines = lines
            .into_iter()
            .map(|(k, pts)| {
                let lo = pts.iter().fold(P2(f64::INFINITY, f64::INFINITY), |a, p| P2(a.0.min(p.0), a.1.min(p.1)));
                let hi = pts.iter().fold(P2(f64::NEG_INFINITY, f64::NEG_INFINITY), |a, p| P2(a.0.max(p.0), a.1.max(p.1)));
                (k, pts, [P2(lo.0 - grown, lo.1 - grown), P2(hi.0 + grown, hi.1 + grown)])
            })
            .collect();
        Traced { lines }
    }

    /// The key of the line the edge from `a` to `b` lies along: the nearest within [`crate::model::TOL`], the first of them where
    /// several are as near (a curve's chord beside a corner is shorter than that, so the line it meets there is near too);
    /// [`FormFace::All`] where none is.
    pub fn key(&self, a: P2, b: P2) -> FormFace {
        let inside = |p: P2, [lo, hi]: &[P2; 2]| p.0 >= lo.0 && p.0 <= hi.0 && p.1 >= lo.1 && p.1 <= hi.1;
        // How far the edge's ends and its middle stray from the line drawn through `pts`, at most.
        let off = |pts: &[P2]| {
            let to = |q: P2| {
                pts.windows(2)
                    .map(|w| if let [c, d] = w { crate::geom::dist_to_segment(q, *c, *d) } else { f64::INFINITY })
                    .fold(f64::INFINITY, f64::min)
            };
            to(a).max(to(b)).max(to(P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)))
        };
        self.lines
            .iter()
            .filter(|(_, _, bx)| inside(a, bx) && inside(b, bx))
            .map(|(k, pts, _)| (off(pts), k))
            .filter(|(d, _)| *d <= crate::model::TOL)
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map_or(FormFace::All, |(_, k)| k.clone())
    }

    /// Each edge of each ring of `regions` (each outline, then its holes), keyed.
    pub fn rings(&self, regions: &[Region]) -> Vec<Vec<FormFace>> {
        regions
            .iter()
            .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
            .map(|ring| crate::geom::ring_edges(ring).map(|(a, b)| self.key(a, b)).collect())
            .collect()
    }
}

/// The key of a profile's line at place `i`: its side by its GUID, or by its place where it has none.
pub fn line_key(i: usize, guid: Guid) -> FormFace {
    if guid.is_nil() { FormFace::Edge(i) } else { FormFace::side(guid) }
}
