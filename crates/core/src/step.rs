//! ISO 10303-21, the STEP physical file IFC files are written in: a header naming the schema, then
//! numbered entity instances, `#12=IFCWALL('2O2Fr$t4X7Zf8NOew3FLOH',#5,'Wall',$,…);`. The whole
//! file is read into memory: each entity's name, in upper case, and its parameters.

use std::collections::HashMap;

/// A parameter.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    /// `$` (unset) or `*` (derived).
    Null,
    Int(i64),
    Real(f64),
    Str(String),
    /// `.T.`, `.ELEMENT.`: the name between the dots.
    Enum(String),
    /// `#12`.
    Ref(u64),
    List(Vec<V>),
    /// `IFCLABEL('Wall')`: a value of a named type.
    Typed(String, Box<V>),
}

#[derive(Debug, PartialEq)]
pub struct Entity {
    pub name: String,
    pub args: Vec<V>,
}

pub struct File {
    /// The schema FILE_SCHEMA names first, upper case: `IFC4`, `IFC2X3`.
    pub schema: String,
    pub entities: HashMap<u64, Entity>,
}

/// Lists nest no deeper than this.
const DEPTH: usize = 32;

pub fn parse(text: &[u8]) -> Result<File, String> {
    parse_within(text, &crate::memory::Budget::none())
}

/// [`parse`], stopped with an error when reading takes more memory than `budget` allows (`memory.rs`).
pub fn parse_within(text: &[u8], budget: &crate::memory::Budget) -> Result<File, String> {
    let header = find(text, b"HEADER;").ok_or("not a STEP file: it has no HEADER section")?;
    let mut p = Parser { s: text, i: header + 7, budget };
    let mut schema = String::new();
    loop {
        p.skip();
        if p.word(b"ENDSEC") {
            p.skip();
            p.expect(b';')?;
            break;
        }
        let name = p.keyword()?;
        let args = p.list(0)?;
        p.skip();
        p.expect(b';')?;
        if name == "FILE_SCHEMA" {
            schema = first_string(&args).unwrap_or_default().trim().to_ascii_uppercase();
        }
    }
    p.skip();
    if !p.word(b"DATA") {
        return Err(p.error("expected the DATA section"));
    }
    p.skip();
    // Edition 3 can name the section: `DATA('name', ('IFC4'));`.
    if p.peek() == Some(b'(') {
        p.list(0)?;
        p.skip();
    }
    p.expect(b';')?;
    if let Some(p) = budget.progress() {
        p.stage(bimcraft_i18n::ui_msg!("Reading the IFC file"), text.len() as u64);
    }
    if let Some(entities) = on_every_core(text, p.i, budget)? {
        return Ok(File { schema, entities });
    }
    let entities = one_by_one(&mut p)?;
    Ok(File { schema, entities })
}

/// The entities of a DATA section, `p` at its first, read one at a time up to its ENDSEC.
fn one_by_one(p: &mut Parser) -> Result<HashMap<u64, Entity>, String> {
    let mut entities = HashMap::new();
    loop {
        p.budget.check()?;
        p.skip();
        if p.word(b"ENDSEC") {
            break;
        }
        p.expect(b'#')?;
        let id = p.uint()?;
        p.skip();
        p.expect(b'=')?;
        p.skip();
        // A complex instance, `(A(…)B(…))`, is one entity made of several; IFC has none to read.
        let entity = if p.peek() == Some(b'(') {
            p.complex()?;
            None
        } else {
            let name = p.keyword()?;
            Some(Entity { name, args: p.list(0)? })
        };
        p.skip();
        p.expect(b';')?;
        if let Some(e) = entity {
            entities.insert(id, e);
        }
    }
    Ok(entities)
}

/// Past this many bytes of entities, a file is read on every core ([`on_every_core`]).
const ON_EVERY_CORE: usize = 4 << 20;
/// About how many bytes each core reads at a time.
const PIECE: usize = 1 << 20;

/// The entities of `text`'s DATA section, from `data` on, read on every core: the section cut into pieces at the ends of
/// entities, each piece read on its own and the pieces put together in their order, a number written twice the later's, as
/// one by one. None where the section is small, or where a piece doesn't read as entities ending exactly where the next piece
/// starts (a broken file, or one this cutting misreads): [`parse_within`] then reads it one entity at a time, as it always
/// has, and says what's wrong as it always has. An error only when the read runs out of memory or is cancelled.
fn on_every_core(text: &[u8], data: usize, budget: &crate::memory::Budget) -> Result<Option<HashMap<u64, Entity>>, String> {
    use rayon::prelude::*;
    if text.len().saturating_sub(data) < ON_EVERY_CORE {
        return Ok(None);
    }
    let cuts = ends(text, data, PIECE);
    let pieces: Vec<(usize, usize)> = cuts.windows(2).filter_map(|w| Some((*w.first()?, *w.get(1)?))).collect();
    let read: Vec<Option<Piece>> = pieces
        .par_iter()
        .map(|&(from, to)| {
            let piece = Piece::read(text, from, to, budget);
            if let Some(p) = budget.progress() {
                p.step((to - from) as u64);
            }
            piece
        })
        .collect();
    budget.check()?;
    let mut entities = HashMap::with_capacity(read.iter().flatten().map(|p| p.entities.len()).sum());
    for piece in read {
        // A piece that didn't read: the file is read one by one.
        let Some(piece) = piece else { return Ok(None) };
        entities.extend(piece.entities);
        if piece.ended {
            return Ok(Some(entities));
        }
    }
    // A section with no ENDSEC: read one by one, which says so.
    Ok(None)
}

/// Where to cut `text`'s entities, from `from` on, about every `every` bytes: `from`, then after each the first `;` that ends a
/// line whose next starts with `#` (an entity's end, as files are written), then the text's end. A cut inside a string that
/// looks so only makes its piece not read: the file is then read one by one ([`on_every_core`]).
fn ends(text: &[u8], from: usize, every: usize) -> Vec<usize> {
    let mut out = vec![from];
    let mut at = from + every;
    while let Some(k) = text.get(at..).and_then(|rest| find(rest, b"\n#")) {
        let newline = at + k;
        // Back over the line's end to what ends it.
        let end = text.get(..newline).and_then(|before| before.iter().rposition(|c| !matches!(c, b'\r' | b' ' | b'\t')));
        match end {
            Some(semicolon) if text.get(semicolon) == Some(&b';') && semicolon + 1 > *out.last().unwrap_or(&from) => {
                out.push(semicolon + 1);
                at = semicolon + 1 + every;
            }
            _ => at = newline + 1,
        }
    }
    if out.last() != Some(&text.len()) {
        out.push(text.len());
    }
    out
}

/// The entities of one piece of a DATA section, from an entity's start to the end of an entity, in order.
struct Piece {
    entities: Vec<(u64, Entity)>,
    /// Whether the section ended in it (ENDSEC), the rest of the file not read.
    ended: bool,
}

impl Piece {
    /// None where it doesn't read as whole entities ending exactly at `to`.
    fn read(text: &[u8], from: usize, to: usize, budget: &crate::memory::Budget) -> Option<Piece> {
        let mut p = Parser { s: text, i: from, budget };
        let mut entities = Vec::new();
        loop {
            p.skip();
            if p.word(b"ENDSEC") {
                return Some(Piece { entities, ended: true });
            }
            if p.i >= to {
                // Past the end only through white space: where the next piece starts reading. A comment across the cut (a
                // cut this misread) is read one by one.
                return (p.i == to).then_some(Piece { entities, ended: false });
            }
            p.expect(b'#').ok()?;
            let id = p.uint().ok()?;
            p.skip();
            p.expect(b'=').ok()?;
            p.skip();
            let entity = if p.peek() == Some(b'(') {
                p.complex().ok()?;
                None
            } else {
                let name = p.keyword().ok()?;
                Some(Entity { name, args: p.list(0).ok()? })
            };
            p.skip();
            p.expect(b';').ok()?;
            if let Some(e) = entity {
                entities.push((id, e));
            }
            if p.i > to {
                return None;
            }
            if p.i == to {
                return Some(Piece { entities, ended: false });
            }
        }
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn first_string(args: &[V]) -> Option<String> {
    args.iter().find_map(|v| match v {
        V::Str(s) => Some(s.clone()),
        V::List(l) => first_string(l),
        _ => None,
    })
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    budget: &'a crate::memory::Budget,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn rest(&self) -> &[u8] {
        self.s.get(self.i..).unwrap_or_default()
    }

    /// Past white space and `/* comments */`.
    fn skip(&mut self) {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\r' | b'\n') => self.i += 1,
                Some(b'/') if self.s.get(self.i + 1) == Some(&b'*') => {
                    self.i = find(self.rest(), b"*/").map_or(self.s.len(), |k| self.i + k + 2);
                }
                _ => return,
            }
        }
    }

    /// What's wrong, and on which line.
    fn error(&self, what: &str) -> String {
        let line = self.s.get(..self.i).unwrap_or(self.s).iter().filter(|&&b| b == b'\n').count() + 1;
        format!("line {line}: {what}")
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        if self.peek() == Some(b) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.error(&format!("expected `{}`", char::from(b))))
        }
    }

    /// Past the keyword `w`, if that's what comes next.
    fn word(&mut self, w: &[u8]) -> bool {
        let after = self.s.get(self.i + w.len()).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_');
        if self.rest().starts_with(w) && !after {
            self.i += w.len();
            true
        } else {
            false
        }
    }

    fn keyword(&mut self) -> Result<String, String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'!') {
            self.i += 1;
        }
        match self.s.get(start..self.i) {
            Some(k) if !k.is_empty() => Ok(String::from_utf8_lossy(k).to_ascii_uppercase()),
            _ => Err(self.error("expected a name")),
        }
    }

    fn uint(&mut self) -> Result<u64, String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
        }
        let digits = std::str::from_utf8(self.s.get(start..self.i).unwrap_or_default()).unwrap_or_default();
        digits.parse().map_err(|_| self.error(&format!("`{digits}` is not an entity number")))
    }

    fn number(&mut self) -> Result<V, String> {
        let start = self.i;
        while self.peek().is_some_and(|c| c.is_ascii_digit() || matches!(c, b'.' | b'E' | b'e' | b'+' | b'-')) {
            self.i += 1;
        }
        let t = std::str::from_utf8(self.s.get(start..self.i).unwrap_or_default()).unwrap_or_default();
        let v = if t.contains(['.', 'E', 'e']) {
            t.parse().map(V::Real).ok()
        } else {
            t.parse().map(V::Int).ok().or_else(|| t.parse().map(V::Real).ok())
        };
        v.ok_or_else(|| self.error(&format!("`{t}` is not a number")))
    }

    /// `'…'`, a quote inside doubled.
    fn string(&mut self) -> Result<V, String> {
        self.i += 1;
        let mut raw = Vec::new();
        loop {
            match self.peek() {
                None => return Err(self.error("a string doesn't end")),
                Some(b'\'') if self.s.get(self.i + 1) == Some(&b'\'') => {
                    raw.push(b'\'');
                    self.i += 2;
                }
                Some(b'\'') => {
                    self.i += 1;
                    return Ok(V::Str(decode(&String::from_utf8_lossy(&raw))));
                }
                Some(c) => {
                    raw.push(c);
                    self.i += 1;
                }
            }
        }
    }

    /// Up to and past the next `end`, as text.
    fn until(&mut self, end: u8) -> Result<String, String> {
        let k = self.rest().iter().position(|&c| c == end).ok_or_else(|| self.error(&format!("no closing `{}`", char::from(end))))?;
        let t = String::from_utf8_lossy(self.rest().get(..k).unwrap_or_default()).into_owned();
        self.i += k + 1;
        Ok(t)
    }

    fn value(&mut self, depth: usize) -> Result<V, String> {
        self.skip();
        match self.peek() {
            Some(b'$' | b'*') => {
                self.i += 1;
                Ok(V::Null)
            }
            Some(b'\'') => self.string(),
            // Binary, as hex digits.
            Some(b'"') => {
                self.i += 1;
                self.until(b'"').map(V::Str)
            }
            Some(b'#') => {
                self.i += 1;
                self.uint().map(V::Ref)
            }
            Some(b'.') => {
                self.i += 1;
                self.until(b'.').map(|e| V::Enum(e.trim().to_ascii_uppercase()))
            }
            Some(b'(') => self.list(depth + 1).map(V::List),
            Some(c) if c.is_ascii_digit() || c == b'-' || c == b'+' => self.number(),
            Some(c) if c.is_ascii_alphabetic() || c == b'_' || c == b'!' => {
                let name = self.keyword()?;
                let mut args = self.list(depth + 1)?;
                let v = if args.len() == 1 { args.pop().unwrap_or(V::Null) } else { V::List(args) };
                Ok(V::Typed(name, Box::new(v)))
            }
            _ => Err(self.error("unexpected character")),
        }
    }

    /// `(A(…)B(…))`, read past.
    fn complex(&mut self) -> Result<(), String> {
        self.expect(b'(')?;
        loop {
            self.skip();
            if self.peek() == Some(b')') {
                self.i += 1;
                return Ok(());
            }
            self.keyword()?;
            self.list(1)?;
        }
    }

    /// `(a, b, …)`.
    fn list(&mut self, depth: usize) -> Result<Vec<V>, String> {
        if depth > DEPTH {
            return Err(self.error("lists nested too deep"));
        }
        self.skip();
        self.expect(b'(')?;
        let mut out = Vec::new();
        self.skip();
        if self.peek() == Some(b')') {
            self.i += 1;
            return Ok(out);
        }
        loop {
            self.budget.check()?;
            out.push(self.value(depth)?);
            self.skip();
            match self.peek() {
                Some(b',') => self.i += 1,
                Some(b')') => {
                    self.i += 1;
                    return Ok(out);
                }
                _ => return Err(self.error("expected `,` or `)`")),
            }
        }
    }
}

/// A string's escapes undone: `\X2\00D6\X0\` (UTF-16), `\X4\…\X0\` (UTF-32), `\X\D6` (ISO
/// 8859-1), `\S\V` (the code page's upper half), `\\`; a code page switch, `\PA\`, dropped.
fn decode(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let hex = |h: &str| u32::from_str_radix(h, 16).ok();
    let mut out = String::new();
    let mut rest = s;
    while let Some(k) = rest.find('\\') {
        out.push_str(rest.get(..k).unwrap_or_default());
        rest = rest.get(k..).unwrap_or_default();
        if let Some(r) = rest.strip_prefix("\\\\") {
            out.push('\\');
            rest = r;
        } else if let Some((r, wide)) =
            rest.strip_prefix("\\X2\\").map(|r| (r, false)).or_else(|| rest.strip_prefix("\\X4\\").map(|r| (r, true)))
        {
            let end = r.find("\\X0\\").unwrap_or(r.len());
            let digits: Vec<char> = r.get(..end).unwrap_or_default().chars().collect();
            let width = if wide { 8 } else { 4 };
            let units = digits.chunks_exact(width).filter_map(|c| hex(&c.iter().collect::<String>()));
            if wide {
                out.extend(units.map(|u| char::from_u32(u).unwrap_or(char::REPLACEMENT_CHARACTER)));
            } else {
                let units: Vec<u16> = units.filter_map(|u| u16::try_from(u).ok()).collect();
                out.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
            }
            rest = r.get(end + 4..).unwrap_or_default();
        } else if let Some(r) = rest.strip_prefix("\\X\\")
            && let Some(byte) = r.get(..2).and_then(hex)
        {
            out.extend(char::from_u32(byte));
            rest = r.get(2..).unwrap_or_default();
        } else if let Some(r) = rest.strip_prefix("\\S\\")
            && let Some(c) = r.chars().next()
        {
            out.extend(char::from_u32(u32::from(c) + 128));
            rest = r.get(c.len_utf8()..).unwrap_or_default();
        } else if rest.starts_with("\\P") && rest.get(3..4) == Some("\\") {
            rest = rest.get(4..).unwrap_or_default();
        } else {
            out.push('\\');
            rest = rest.get(1..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DATA section past [`ON_EVERY_CORE`] of entities that make cutting it hard: strings holding `;`, quotes and
    /// comment marks, comments holding `;` and quotes, binaries, complex instances, a number written twice, and lines broken
    /// inside entities; then `tail` after it.
    fn hard_file(tail: &str) -> String {
        let mut text = String::from("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n");
        let mut n = 0;
        while text.len() < ON_EVERY_CORE * 3 {
            n += 1;
            text.push_str(&match n % 9 {
                0 => format!("#{n}=IFCWALL('a;b','it''s;'';',$,(1.5,-2.E3,#7),.T.);\n"),
                1 => format!("/* a note; with ' and ) */ #{n} = IFCX ( '/* not a comment; */' ) ;\n"),
                2 => format!("#{n}=IFCY(\"0FF;\",*,IFCLABEL('x'));\n"),
                3 => format!("#{n}=(IFCA()IFCB(';'));\n"),
                4 => format!("#{}=IFCZ('written twice, the later stays',{n});\n", n / 2),
                5 => format!("#{n}=\nIFCQ(\n(1,\n2),\n'line;\nbroken');\n"),
                6 => format!("#{n}=IFCR('{}');\n", ";".repeat(n % 300)),
                7 => format!("#{n}=IFCS('''');/* ; */\n"),
                _ => format!("#{n}=IFCT(.ENUM.,$);\n"),
            });
        }
        text.push_str("ENDSEC;\n");
        text.push_str(tail);
        text
    }

    /// The entities read one by one, from the DATA section on.
    fn one_by_one_of(text: &str) -> Result<HashMap<u64, Entity>, String> {
        let data = find(text.as_bytes(), b"DATA;").unwrap() + 5;
        let budget = crate::memory::Budget::none();
        one_by_one(&mut Parser { s: text.as_bytes(), i: data, budget: &budget })
    }

    #[test]
    fn a_big_file_read_on_every_core_reads_as_one_by_one() {
        let text = hard_file("END-ISO-10303-21;\n#999999999=IFCAFTER();\n");
        let data = find(text.as_bytes(), b"DATA;").unwrap() + 5;
        assert!(ends(text.as_bytes(), data, PIECE).len() > 10, "the file is cut into pieces");
        let budget = crate::memory::Budget::none();
        let fast = on_every_core(text.as_bytes(), data, &budget).unwrap().expect("read on every core");
        let slow = one_by_one_of(&text).unwrap();
        assert!(slow.len() > 10_000);
        assert!(fast == slow, "{} entities against {}", fast.len(), slow.len());
        assert!(parse(text.as_bytes()).unwrap().entities == slow);
    }

    #[test]
    fn a_string_that_looks_like_where_to_cut_reads_one_by_one_as_ever() {
        // Strings holding what a cut looks for, each line of it in a piece's reach.
        let mut text = hard_file("");
        let half = text.len() / 2;
        let (body, tail) = text.split_at(half + text.get(half..).unwrap().find("\n#").unwrap() + 1);
        let trap: String = (0..200).map(|i| format!("#{}=IFCTRAP('a;\n#1=IFCX();\n#2=');\n", 9_000_000 + i)).collect();
        text = format!("{body}{trap}{tail}");
        let data = find(text.as_bytes(), b"DATA;").unwrap() + 5;
        let budget = crate::memory::Budget::none();
        let slow = one_by_one_of(&text).unwrap();
        assert!(slow.contains_key(&9_000_000));
        // Read on every core where the cuts missed the strings, else one by one: the same either way.
        if let Some(fast) = on_every_core(text.as_bytes(), data, &budget).unwrap() {
            assert!(fast == slow);
        }
        assert!(parse(text.as_bytes()).unwrap().entities == slow);
    }

    #[test]
    fn a_big_broken_file_says_what_one_by_one_says() {
        let good = hard_file("");
        let (body, _) = good.rsplit_once("ENDSEC;\n").unwrap();
        for broken in [
            // An entity cut short in the middle, the file cut short, a string that doesn't end.
            good.replacen("#5000=", "#5000=IFCX(1,2;", 1),
            good.get(..good.len() * 7 / 10).unwrap().to_string(),
            format!("{body}#1=IFCX('open);\n"),
        ] {
            let data = find(broken.as_bytes(), b"DATA;").unwrap() + 5;
            assert!(on_every_core(broken.as_bytes(), data, &crate::memory::Budget::none()).unwrap().is_none());
            let said = parse(broken.as_bytes()).err().expect("an error");
            assert_eq!(Err(said), one_by_one_of(&broken).map(|_| ()));
        }
    }

    #[test]
    fn a_file_that_takes_more_memory_than_is_free_is_stopped_even_inside_one_entity() {
        let values = vec!["()"; 1000].join(",");
        let text = format!("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCX({values});\nENDSEC;\n");
        assert!(parse(text.as_bytes()).is_ok());
        let e = parse_within(text.as_bytes(), &crate::memory::testing::budget(8_000_000)).err().unwrap_or_default();
        assert!(e.starts_with("it took more than the 8 MB of memory this machine had free, so it was stopped"), "{e}");
    }

    #[test]
    fn entities_and_their_parameters_read_as_written() {
        let f = parse(
            b"ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('a;b'),'2;1');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
              #1=IFCX('it''s',$,*,-1.5E2,3.,7,.T.,#22,(1,(2,'a')),IFCLABEL('b'),1.E-05);\n\
              /* a note; with ) */ #2 = IFCY ( ) ;\n#3=(IFCA()IFCB(1));\nENDSEC;\nEND-ISO-10303-21;\n",
        )
        .unwrap();
        assert_eq!(f.schema, "IFC4");
        let x = &f.entities[&1];
        assert_eq!(x.name, "IFCX");
        use V::*;
        let nested = List(vec![Int(1), List(vec![Int(2), Str("a".into())])]);
        let label = Typed("IFCLABEL".into(), Box::new(Str("b".into())));
        let want = [Str("it's".into()), Null, Null, Real(-150.0), Real(3.0), Int(7), Enum("T".into()), Ref(22), nested, label, Real(1e-5)];
        assert_eq!(x.args, want);
        assert_eq!((f.entities[&2].name.as_str(), f.entities[&2].args.len()), ("IFCY", 0));
        assert!(!f.entities.contains_key(&3), "complex instances are passed over");
    }

    #[test]
    fn strings_decode_their_escapes() {
        assert_eq!(decode(r"\X2\00D6\X0\ffice"), "Öffice");
        assert_eq!(decode(r"caf\X\E9"), "café");
        assert_eq!(decode(r"a\\b"), r"a\b");
        assert_eq!(decode(r"\X4\0001F600\X0\!"), "😀!");
        assert_eq!(decode(r"\S\D"), "Ä");
        assert_eq!(decode(r"\PA\x"), "x");
        assert_eq!(decode(r"\X2\D83D\X0\"), "\u{FFFD}", "a lone surrogate");
        assert_eq!(decode(r"\X2\00"), "", "cut short");
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        let head = "ISO-10303-21;HEADER;FILE_SCHEMA(('IFC4'));ENDSEC;DATA;";
        let deep = format!("{head}#1=IFCX({}1{});ENDSEC;", "(".repeat(500), ")".repeat(500));
        let broken = [
            String::new(),
            "HEADER;".into(),
            format!("{head}#1=IFCX('open"),
            format!("{head}#1=IFCX(1,2"),
            format!("{head}#99999999999999999999999=IFCX();ENDSEC;"),
            format!("{head}#1=IFCX(.T);ENDSEC;"),
            format!("{head}#1=IFCX(1.2.3);ENDSEC;"),
            format!("{head}#1=IFCX(@);ENDSEC;"),
            format!("{head}#1=IFCX();"),
            deep,
        ];
        for text in broken {
            assert!(parse(text.as_bytes()).is_err(), "{text}");
        }
    }
}
