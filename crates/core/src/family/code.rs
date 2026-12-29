//! Model by Code: a family form whose shape a script makes, in [Rhai](https://rhai.rs), from the family's parameters. The
//! script reads them through `p` (`p.Width`, `p["Rough Width"]`), builds profiles, solids and surfaces with the functions
//! [`api`] registers, and its last line is the form: a shape, or a list of them. Several solids may each have a material
//! of their own; a form of surfaces (a cutout person, a plant) has one or two of them and no solid.
//!
//! The script is hostile, as a file or a command is: it runs in a thread of its own with a stack of its own, held to a
//! count of operations, a depth of calls and of nesting, sizes of strings, arrays and maps, a count of triangles everything
//! it makes may have together, a boolean budget, and a time. It has no files, no clock, no modules and no `eval`; the
//! same parameters make the same triangles every time. What it can't do is an error naming the line, never a crash.

pub mod api;
pub mod shapes;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use super::{Kind, Parameter, Val, fineness};
use crate::view3d::P3;

/// The most a form's code may be, in bytes.
pub const MAX_CODE: usize = 256 * 1024;
/// The most surfaces a form of surfaces has: a cutout's one, or two crossed.
pub const MAX_SURFACES: usize = 2;
/// The most lines `print` may leave, and characters a line.
pub const MAX_PRINTED: usize = 200;
const MAX_PRINTED_LINE: usize = 1000;
/// Operations of the script's own: past them it is stopped (a loop without end).
const MAX_OPERATIONS: u64 = 20_000_000;
/// How deep its functions may call each other, and its expressions nest (at the top, in a function).
const MAX_CALL_LEVELS: usize = 48;
const MAX_EXPR_DEPTH: usize = 64;
const MAX_FN_EXPR_DEPTH: usize = 48;
/// How big its strings, arrays and maps may be, nested ones counted in.
const MAX_STRING: usize = 64 * 1024;
const MAX_ARRAY: usize = 200_000;
const MAX_MAP: usize = 10_000;
/// Triangles all the shapes it makes may have together, those it throws away counted: what holds its memory.
pub const MAX_MADE: usize = 4_000_000;
/// How long it may run, seconds.
const MAX_SECONDS: u64 = 20;
/// The stack its thread has: the script's calls nest on it.
const STACK: usize = 256 << 20;

/// A parameter's value as the script reads it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A length (mm), an angle (degrees), a number, an area (mm²) or a volume (mm³).
    Number(f64),
    Integer(i64),
    YesNo(bool),
    /// A material's name, text, a URL, or a family type as `Family : Type`.
    Text(String),
}

/// The values a form's code reads, by parameter name: `values` (a type's or a component's, worked out) read as each
/// parameter's kind says.
pub fn inputs(parameters: &[Parameter], values: &BTreeMap<String, Val>) -> BTreeMap<String, Value> {
    let kinds: BTreeMap<&str, Kind> = parameters.iter().map(|p| (p.name.as_str(), p.kind)).collect();
    values
        .iter()
        .map(|(name, v)| {
            let value = match (kinds.get(name.as_str()), v) {
                (Some(Kind::YesNo), Val::Number(x)) => Value::YesNo(*x != 0.0),
                (Some(Kind::Integer), Val::Number(x)) if x.abs() < 9e15 => Value::Integer(x.round() as i64),
                (_, Val::Number(x)) => Value::Number(*x),
                (_, Val::Text(t)) => Value::Text(t.clone()),
                // A price reads as its number; an image left empty as no words.
                (_, Val::Currency(amount)) => Value::Number(amount.number()),
                (_, Val::Empty) => Value::Text(String::new()),
                (_, v @ Val::Choice { .. }) => Value::Text(super::said_choice(v)),
            };
            (name.clone(), value)
        })
        .collect()
}

/// One shape the code made: its triangles in the family's own axes, the material it said (none: the form's), and the line
/// that made it.
#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    pub tris: Vec<[P3; 3]>,
    pub material: Option<String>,
    pub line: usize,
}

/// What a form's code made: its solids, or its surfaces (`surfaces`), never both; what it printed; and the parameters it
/// read, by their names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Made {
    pub bodies: Vec<Body>,
    pub surfaces: bool,
    pub printed: Vec<String>,
    pub read: BTreeSet<String>,
}

/// What tells one script from another: its code, the names of the parameters it could read (which `p.Frame_Width` means one of)
/// and the fineness its curves are drawn at.
type Script = (String, Vec<String>, fineness::Fineness);

/// What a script made, over the values it read: the same again for any others, since it reads nothing else ([`run`]).
struct Kept {
    read: Vec<(String, Value)>,
    made: Arc<Made>,
    needs: fineness::Needs,
}

/// The shapes scripts made lately. A manufacturer's catalog has hundreds of types that differ in what no shape reads (an article
/// number), and the check of a family makes every type's.
#[derive(Default)]
struct Shelf {
    scripts: HashMap<Script, Vec<Kept>>,
    /// How many shapes there are, and their triangles together.
    count: usize,
    triangles: usize,
}

/// The most shapes kept, and triangles in them (about 30 MB): past either, all go and it starts again.
const MAX_KEPT: usize = 2000;
const MAX_KEPT_TRIANGLES: usize = 400_000;

static SHELF: LazyLock<Mutex<Shelf>> = LazyLock::new(Mutex::default);

fn shelf() -> MutexGuard<'static, Shelf> {
    SHELF.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the two are the same to a script, numbers bit for bit: a shape is never given for a value that is only near its own.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.to_bits() == b.to_bits(),
        (a, b) => a == b,
    }
}

impl Shelf {
    fn find(&self, script: &Script, values: &BTreeMap<String, Value>) -> Option<(Arc<Made>, fineness::Needs)> {
        let fits = |k: &&Kept| k.read.iter().all(|(n, v)| values.get(n).is_some_and(|w| same(v, w)));
        self.scripts.get(script)?.iter().find(fits).map(|k| (k.made.clone(), k.needs))
    }

    fn keep(&mut self, script: Script, kept: Kept) {
        let triangles = kept.made.bodies.iter().map(|b| b.tris.len()).sum::<usize>();
        if triangles > MAX_KEPT_TRIANGLES / 4 {
            return;
        }
        if self.count >= MAX_KEPT || self.triangles + triangles > MAX_KEPT_TRIANGLES {
            *self = Shelf::default();
        }
        self.count += 1;
        self.triangles += triangles;
        self.scripts.entry(script).or_default().push(kept);
    }
}

/// How many shapes of `code` are kept, for the tests.
#[cfg(test)]
pub(crate) fn kept(code: &str) -> usize {
    shelf().scripts.iter().filter(|((c, ..), _)| c == code).map(|(_, k)| k.len()).sum()
}

/// `code` run over `values`, at the fineness curves are drawn now: what it made, or why it made nothing, naming the line. Run
/// before over the same of what it reads, it is what it made then.
pub fn run(code: &str, values: BTreeMap<String, Value>) -> Result<Made, String> {
    if code.len() > MAX_CODE {
        return Err(format!("its code is {} bytes; it may be {MAX_CODE}", code.len()));
    }
    if code.trim().is_empty() {
        return Err("it has no code: write what it makes, its last line a shape or a list of them".into());
    }
    let now = fineness::Fineness::now();
    let script = (code.to_string(), values.keys().cloned().collect(), now);
    let held = shelf().find(&script, &values);
    if let Some((made, needs)) = held {
        fineness::note(needs);
        return Ok(Made::clone(&made));
    }
    let given = values.clone();
    let (made, needs) = std::thread::scope(|s| {
        let job = std::thread::Builder::new()
            .name("model-by-code".into())
            .stack_size(STACK)
            .spawn_scoped(s, || now.scoped(|| fineness::recording(|| api::evaluate(code, values))));
        match job {
            Ok(handle) => handle.join().unwrap_or_else(|_| (Err("its code stopped unexpectedly".to_string()), None)),
            Err(e) => (Err(format!("its code couldn't be started: {e}")), None),
        }
    });
    fineness::note(needs);
    if let Ok(made) = &made {
        let read = made.read.iter().filter_map(|n| Some((n.clone(), given.get(n)?.clone()))).collect();
        shelf().keep(script, Kept { read, made: Arc::new(made.clone()), needs });
    }
    made
}

/// A name written after `p` in `code`: as written (`Frame_Width`, or `Frame Width` in brackets), its line, and where the
/// whole reading stands in the code (from `p` to the name's end, or the bracket's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub name: String,
    pub line: usize,
    pub span: std::ops::Range<usize>,
}

/// Each parameter `code` reads by name, `p.Name` or `p["Name"]`, outside its strings and comments: what a check of the
/// family's names reads and a rename rewrites. A name worked out as the script runs (`p[name]`) is the run's to find.
pub fn reads(code: &str) -> Vec<Read> {
    let b = code.as_bytes();
    let n = b.len();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let (mut i, mut line) = (0, 1);
    let skip_ws = |mut k: usize, line: &mut usize| {
        while k < n && b[k].is_ascii_whitespace() {
            if b[k] == b'\n' {
                *line += 1;
            }
            k += 1;
        }
        k
    };
    while i < n {
        let c = b[i];
        match c {
            b'\n' => {
                line += 1;
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                // Block comments nest in Rhai.
                let mut depth = 0;
                while i < n {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                        depth += 1;
                        i += 2;
                    } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        if b[i] == b'\n' {
                            line += 1;
                        }
                        i += 1;
                    }
                }
            }
            b'"' | b'`' | b'\'' => {
                i += 1;
                while i < n && b[i] != c {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    if i < n && b[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'p' if (i == 0 || !(ident(b[i - 1]) || b[i - 1] == b'.')) && !b.get(i + 1).is_some_and(|c| ident(*c)) => {
                let (start, at_line) = (i, line);
                let mut k = skip_ws(i + 1, &mut line);
                match b.get(k) {
                    Some(b'.') => {
                        k = skip_ws(k + 1, &mut line);
                        let from = k;
                        while k < n && ident(b[k]) {
                            k += 1;
                        }
                        if k > from && !b[from].is_ascii_digit() {
                            out.push(Read { name: code[from..k].to_string(), line: at_line, span: start..k });
                        }
                        i = k.max(i + 1);
                    }
                    Some(b'[') => {
                        k = skip_ws(k + 1, &mut line);
                        if b.get(k) == Some(&b'"') {
                            let from = k + 1;
                            let mut e = from;
                            while e < n && b[e] != b'"' && b[e] != b'\\' && b[e] != b'\n' {
                                e += 1;
                            }
                            if b.get(e) == Some(&b'"') {
                                let close = skip_ws(e + 1, &mut line);
                                if b.get(close) == Some(&b']') {
                                    out.push(Read { name: code[from..e].to_string(), line: at_line, span: start..close + 1 });
                                    i = close + 1;
                                    continue;
                                }
                            }
                        }
                        i = k.max(i + 1);
                    }
                    _ => i += 1,
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// Which of `names` a name written in code means: the one it is, else the one it is with each `_` a space.
pub fn meant<'a>(written: &str, names: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    if let Some(n) = names.clone().find(|n| *n == written) {
        return Some(n);
    }
    let spaced = written.replace('_', " ");
    names.into_iter().find(|n| *n == spaced)
}

/// How code reads parameter `name`: `p.Name` where it is a name the code can write so, else `p["Rough Width"]`.
pub fn reading(name: &str) -> String {
    let plain = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if plain { format!("p.{name}") } else { format!("p[{}]", serde_json::Value::String(name.to_string())) }
}

/// `code` with each reading of parameter `old` (as [`meant`] reads it, among `names`) reading `new`: `p.New` where `new`
/// is a name the code can write so, else `p["New"]`.
pub fn renamed(code: &str, old: &str, new: &str, names: &[&str]) -> String {
    let uses: Vec<Read> = reads(code).into_iter().filter(|r| meant(&r.name, names.iter().copied().chain([old])) == Some(old)).collect();
    if uses.is_empty() {
        return code.to_string();
    }
    let with = reading(new);
    let mut out = String::with_capacity(code.len());
    let mut at = 0;
    for r in uses {
        out.push_str(&code[at..r.span.start]);
        out.push_str(&with);
        at = r.span.end;
    }
    out.push_str(&code[at..]);
    out
}

/// What a script says first, a new form's: a box from the family's first three lengths, if it has them, each line
/// commented so it reads as a start.
pub fn starter(parameters: &[Parameter]) -> String {
    let lengths: Vec<&str> =
        parameters.iter().filter(|p| p.kind == Kind::Length && p.formula.is_none()).map(|p| p.name.as_str()).take(3).collect();
    let size = |k: usize, default: &str| lengths.get(k).map_or_else(|| default.to_string(), |n| reading(n));
    format!(
        "// Model by Code: lengths in mm, angles in degrees, in the family's axes.\n\
         // p holds the family's parameters: p.Width, or p[\"Rough Width\"].\n\
         // The last line is the form: a solid, or a list of them [a, b, c].\n\
         \n\
         let w = {};\n\
         let d = {};\n\
         let h = {};\n\
         \n\
         box(w, d, h).move(-w / 2, -d / 2, 0)\n",
        size(0, "600"),
        size(1, "400"),
        size(2, "900"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_finds_names_outside_strings_and_comments() {
        let code = "let w = p.Width; // p.Gone\n/* p.Gone /* nested */ p.Gone */ let s = \"p.Gone\";\nlet x = p [ \"Rough Width\" ] + p.H2 + top.p + up.x;";
        let got: Vec<(String, usize)> = reads(code).into_iter().map(|r| (r.name, r.line)).collect();
        assert_eq!(got, [("Width".to_string(), 1), ("Rough Width".to_string(), 3), ("H2".to_string(), 3)]);
    }

    #[test]
    fn renamed_rewrites_each_reading_as_the_new_name_can_be_written() {
        let names = ["Width", "Frame Width"];
        assert_eq!(renamed("p.Width * 2 + p[\"Width\"]", "Width", "W", &names), "p.W * 2 + p.W");
        assert_eq!(renamed("p.Frame_Width + p.Widths", "Frame Width", "Jamb \"A\"", &names), "p[\"Jamb \\\"A\\\"\"] + p.Widths");
    }

    #[test]
    fn meant_reads_underscores_as_spaces_and_the_exact_name_first() {
        let names = ["Frame Width", "Frame_Depth", "Frame Depth"];
        assert_eq!(meant("Frame_Width", names.iter().copied()), Some("Frame Width"));
        assert_eq!(meant("Frame_Depth", names.iter().copied()), Some("Frame_Depth"));
        assert_eq!(meant("Height", names.iter().copied()), None);
    }
}
