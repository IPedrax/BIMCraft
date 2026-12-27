//! Text pasted from a word processor, as a note's text, lists, indents and lettering. [`from_html`] reads what Word, Google
//! Docs, LibreOffice and browsers put on the clipboard beside the plain text; [`from_text`] reads the numbers typed or
//! pasted as text. What comes in is hostile: any text gives a note's text of at most [`MAX_NOTE`] characters, or none.

use std::collections::{HashMap, HashSet};

use super::paragraphs::{self, List, MAX_HANGING, MAX_LEVEL, MAX_START, ParagraphFormat};
use super::{Format, MAX_NOTE, MAX_RUNS, runs};

/// The longest HTML read, in bytes.
pub const MAX_HTML: usize = 8 << 20;
/// How many elements may be open in one another, and how many rules of a style sheet are kept.
const MAX_OPEN: usize = 256;
const MAX_RULES: usize = 2000;
/// How many elements are read, and how far into one a quote is looked for the end of.
const MAX_TOKENS: usize = 400_000;
const MAX_TAG: usize = 4096;
/// How far in Word sets one level of an indent, mm: half an inch.
const STEP: f64 = 12.7;

/// What was pasted: its text, and each paragraph's and each character's format.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pasted {
    pub text: String,
    pub paragraphs: Vec<ParagraphFormat>,
    pub formats: Vec<Format>,
    /// It was longer than a note holds, and the rest was left out.
    pub cut: bool,
}

impl Pasted {
    /// Whether it is text alone, with no list, indent or lettering of its own.
    pub fn is_plain(&self) -> bool {
        self.paragraphs.iter().all(|p| *p == ParagraphFormat::default()) && !self.lettered()
    }

    /// Whether parts of it are bold, italic or underlined.
    pub fn lettered(&self) -> bool {
        self.formats.iter().any(|f| !f.is_empty())
    }
}

/// One paragraph as it is read, and the number it had where it came from.
#[derive(Default)]
struct Para {
    chars: Vec<(char, Format)>,
    format: ParagraphFormat,
    number: Option<u32>,
    /// Something was written in it, if only a space: an empty line, and not an element that says nothing.
    kept: bool,
}

/// `paras` as they go into a note: what stands empty round them left out, no more than a note holds, each list numbered as it was.
fn pasted(mut paras: Vec<Para>) -> Pasted {
    for p in &mut paras {
        while p.chars.last().is_some_and(|c| c.0.is_whitespace()) {
            p.chars.pop();
        }
    }
    let empty = |p: &Para| p.chars.is_empty() && p.format.list.is_none();
    while paras.last().is_some_and(empty) {
        paras.pop();
    }
    let blank = paras.iter().take_while(|p| empty(p)).count();
    paras.drain(..blank);
    let (mut out, mut numbers, mut len) = (Pasted::default(), Vec::new(), 0);
    for (i, p) in paras.into_iter().enumerate() {
        if i > 0 {
            if len + 1 > MAX_NOTE {
                out.cut = true;
                break;
            }
            out.text.push('\n');
            out.formats.push(Format::default());
            len += 1;
        }
        out.paragraphs.push(p.format);
        numbers.push(p.number);
        for (c, f) in p.chars {
            if len >= MAX_NOTE {
                out.cut = true;
                break;
            }
            out.text.push(c);
            out.formats.push(f);
            len += 1;
        }
    }
    if out.paragraphs.is_empty() {
        out.paragraphs.push(ParagraphFormat::default());
    }
    if runs(&out.formats).len() > MAX_RUNS {
        out.formats.iter_mut().for_each(|f| *f = Format::default());
    }
    paragraphs::number_as(&out.text, &mut out.paragraphs, &numbers);
    out
}

/// The lists a typed number may be of, and the number it is of each: `4.`, `(b)`, `iv)`, `•`.
fn mark(s: &str) -> Vec<(List, u32)> {
    let s = s.trim();
    // Word's bullets, as text and as the letters of its symbol fonts.
    if matches!(
        s,
        "•" | "·"
            | "◦"
            | "▪"
            | "■"
            | "□"
            | "●"
            | "○"
            | "o"
            | "§"
            | "–"
            | "—"
            | "-"
            | "*"
            | "➢"
            | "✓"
            | "ü"
            | "Ø"
            | "\u{f0b7}"
            | "\u{f0a7}"
    ) {
        return vec![(List::Bullet, 0)];
    }
    let inner = s.strip_prefix('(').unwrap_or(s);
    let Some(inner) = inner.strip_suffix(['.', ')']) else { return Vec::new() };
    if inner.is_empty() || inner.len() > 12 || !inner.is_ascii() {
        return Vec::new();
    }
    if inner.bytes().all(|b| b.is_ascii_digit()) {
        let n = inner.parse().ok().filter(|n| (1..=MAX_START).contains(n));
        return n.map(|n| (List::Number, n)).into_iter().collect();
    }
    let upper = inner.bytes().all(|b| b.is_ascii_uppercase());
    if !(upper || inner.bytes().all(|b| b.is_ascii_lowercase())) {
        return Vec::new();
    }
    let up = inner.to_ascii_uppercase();
    let mut out = Vec::new();
    // Word counts on past Z with AA, BB; a spreadsheet, and a note, with AA, AB.
    let first = up.as_bytes()[0];
    if up.len() <= 3 && up.bytes().all(|b| b == first) {
        let n = u32::from(first - b'A') + 1 + 26 * (up.len() as u32 - 1);
        out.push((if upper { List::Letter } else { List::LowerLetter }, n));
    }
    if let Some(n) = paragraphs::of_roman(&up) {
        out.push((if upper { List::Roman } else { List::LowerRoman }, n));
    }
    out
}

/// Which of `of` a number is, after `last` of its level: the next of that list, else the first of a Roman one (i.), else the first there is.
fn choose(of: &[(List, u32)], last: Option<(List, u32)>) -> Option<(List, u32)> {
    let next = last.and_then(|(l, n)| of.iter().find(|x| x.0 == l && (l == List::Bullet || x.1 == n + 1)));
    let same = last.and_then(|(l, _)| of.iter().find(|x| x.0 == l));
    let one = of.iter().find(|x| x.1 == 1);
    next.or(one).or(same).or(of.first()).copied()
}

/// Plain text, the numbers and bullets typed before its lines read as lists: those a tab follows, as Word's plain text has
/// them, and those a space follows where the text counts on (1., 2.), so a line that begins with an initial is left as it is.
pub fn from_text(text: &str) -> Pasted {
    // More than a note can hold is cut before it is read.
    let text: String = text.replace("\r\n", "\n").replace('\r', "\n").chars().take(MAX_NOTE + 1).collect();
    type Item<'a> = (Vec<(List, u32)>, bool, &'a str);
    /// The numbers and bullets a line begins with, whether a tab follows them, and where its own words begin.
    type Start = (Vec<(List, u32)>, bool, usize);
    let item = |line: &str| -> Option<Start> {
        let start = line.len() - line.trim_start().len();
        let rest = &line[start..];
        let end = rest.find(['\t', ' '])?;
        let of = mark(&rest[..end]);
        let after = &rest[end..];
        let body = after.trim_start();
        let tab = after[..after.len() - body.len()].contains('\t');
        (!of.is_empty() && !body.is_empty()).then(|| (of, tab, line.len() - body.len()))
    };
    let lines: Vec<(&str, Option<Item>)> =
        text.split('\n').map(|l| (l, item(l).and_then(|(of, tab, at)| Some((of, tab, l.get(at..)?))))).collect();
    let mut seen: HashSet<(List, u32)> = HashSet::new();
    let mut bullets = 0;
    for (of, ..) in lines.iter().filter_map(|l| l.1.as_ref()) {
        seen.extend(of.iter().copied());
        bullets += usize::from(of.iter().any(|x| x.0 == List::Bullet));
    }
    let counts = |of: &[(List, u32)]| {
        of.iter().any(
            |&(l, n)| if l == List::Bullet { bullets > 1 } else { seen.contains(&(l, n + 1)) || (n > 1 && seen.contains(&(l, n - 1))) },
        )
    };
    // The lists the last item is in, outermost first, and the number each is at.
    let mut open: Vec<(List, u32)> = Vec::new();
    let mut paras = Vec::with_capacity(lines.len());
    for (line, item) in lines {
        let Some((of, _, body)) = item.filter(|(of, tab, _)| *tab || counts(of)) else {
            if !line.trim().is_empty() {
                open.clear();
            }
            paras.push(Para { chars: plain(line), kept: true, ..Para::default() });
            continue;
        };
        let goes_on = |(l, n): &(List, u32)| of.iter().any(|x| x.0 == *l && (*l == List::Bullet || x.1 == n + 1));
        let level = match open.iter().rposition(goes_on) {
            Some(at) => {
                open.truncate(at + 1);
                at
            }
            // The first of a list deeper than the one before it.
            None if of.iter().any(|x| x.1 <= 1) => open.len().min(usize::from(MAX_LEVEL)),
            None => 0,
        };
        let Some((list, n)) = choose(&of, open.get(level).copied()) else { continue };
        open.truncate(level);
        open.push((list, n));
        paras.push(Para {
            chars: plain(body),
            format: ParagraphFormat { list: Some(list), level: level as u8, ..ParagraphFormat::default() },
            number: (list != List::Bullet).then_some(n),
            kept: true,
        });
    }
    pasted(paras)
}

fn plain(s: &str) -> Vec<(char, Format)> {
    s.chars().filter(|c| *c == '\t' || !c.is_control()).map(|c| (c, Format::default())).collect()
}

/// What a style says that a note can: none where it says nothing of it. Lengths in mm.
#[derive(Clone, Debug, Default)]
struct Css {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    upper: Option<bool>,
    hidden: Option<bool>,
    left: Option<f64>,
    indent: Option<f64>,
    list: Option<List>,
    /// Word's: the level of the list the paragraph is in, from 1; that what is in it is its number; how many tabs it stands for.
    word_level: Option<u8>,
    word_mark: bool,
    tabs: usize,
}

impl Css {
    fn read(s: &str) -> Css {
        let mut c = Css::default();
        for (k, v) in s.split(';').filter_map(|d| d.split_once(':')) {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
            match k.as_str() {
                "font-weight" => c.bold = Some(matches!(v.as_str(), "bold" | "bolder") || v.parse::<u32>().is_ok_and(|n| n >= 600)),
                "font-style" => c.italic = Some(v.starts_with("italic") || v.starts_with("oblique")),
                "text-decoration" | "text-decoration-line" => c.underline = Some(v.contains("underline")),
                "text-transform" => c.upper = Some(v == "uppercase"),
                "display" if v == "none" => c.hidden = Some(true),
                "mso-hide" if v == "all" => c.hidden = Some(true),
                "margin-left" => c.left = mm(&v),
                "margin" => {
                    let sides: Vec<&str> = v.split_whitespace().collect();
                    c.left = match sides.as_slice() {
                        [all] => mm(all),
                        [_, x] | [_, x, _] | [_, _, _, x, ..] => mm(x),
                        [] => None,
                    };
                }
                "text-indent" => c.indent = mm(&v),
                "list-style-type" | "list-style" => c.list = v.split_whitespace().find_map(kind),
                "mso-list" if v.starts_with("ignore") => c.word_mark = true,
                "mso-list" => c.word_level = v.split_whitespace().find_map(|w| w.strip_prefix("level")?.parse().ok()),
                "mso-tab-count" => c.tabs = v.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(1).min(20),
                _ => {}
            }
        }
        c
    }

    /// What `over` says, and this where it says nothing.
    fn under(self, over: Css) -> Css {
        Css {
            bold: over.bold.or(self.bold),
            italic: over.italic.or(self.italic),
            underline: over.underline.or(self.underline),
            upper: over.upper.or(self.upper),
            hidden: over.hidden.or(self.hidden),
            left: over.left.or(self.left),
            indent: over.indent.or(self.indent),
            list: over.list.or(self.list),
            word_level: over.word_level.or(self.word_level),
            word_mark: over.word_mark || self.word_mark,
            tabs: over.tabs.max(self.tabs),
        }
    }
}

/// A CSS length in mm; none for one that isn't finite, or of a unit that depends on something else.
fn mm(s: &str) -> Option<f64> {
    let at = s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len());
    let n: f64 = s[..at].trim().parse().ok()?;
    let k = match s[at..].trim() {
        "in" => 25.4,
        "cm" => 10.0,
        "mm" => 1.0,
        "pt" => 25.4 / 72.0,
        "pc" => 25.4 / 6.0,
        "px" => 25.4 / 96.0,
        "" if n == 0.0 => 0.0,
        _ => return None,
    };
    Some(n * k).filter(|x| x.is_finite())
}

/// A list's kind, by CSS's name of it.
fn kind(s: &str) -> Option<List> {
    Some(match s {
        "disc" | "circle" | "square" => List::Bullet,
        "decimal" | "decimal-leading-zero" => List::Number,
        "upper-alpha" | "upper-latin" => List::Letter,
        "lower-alpha" | "lower-latin" => List::LowerLetter,
        "upper-roman" => List::Roman,
        "lower-roman" => List::LowerRoman,
        _ => return None,
    })
}

/// The rules of a style sheet that are for an element, a class or an element of a class.
fn sheet(s: &str, rules: &mut HashMap<String, Css>) {
    let mut text = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        text.push_str(&rest[..i]);
        rest = rest[i..].find("*/").map_or("", |j| &rest[i + j + 2..]);
    }
    text.push_str(rest);
    let text = text.replace("<!--", "").replace("-->", "");
    for (names, body) in text.split('}').filter_map(|r| r.split_once('{')) {
        let css = Css::read(body);
        for name in names.split(',').map(str::trim) {
            let simple = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'));
            if simple && (rules.len() < MAX_RULES || rules.contains_key(&name.to_lowercase())) {
                let was = rules.remove(&name.to_lowercase()).unwrap_or_default();
                rules.insert(name.to_lowercase(), was.under(css.clone()));
            }
        }
    }
}

/// A piece of HTML.
enum Token<'a> {
    Text(&'a str),
    Open { name: String, attrs: &'a str, closed: bool },
    Close(String),
}

/// The pieces of `html`, comments and what isn't an element left out.
struct Tokens<'a>(&'a str);

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            let s = self.0;
            if s.is_empty() {
                return None;
            }
            let Some(tag) = s.strip_prefix('<') else {
                let end = s.find('<').unwrap_or(s.len());
                self.0 = &s[end..];
                return Some(Token::Text(&s[..end]));
            };
            if let Some(c) = tag.strip_prefix("!--") {
                self.0 = c.find("-->").map_or("", |i| &c[i + 3..]);
                continue;
            }
            // Looked at before its end is: a < that begins nothing may come again and again.
            if !tag.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
                self.0 = tag;
                return Some(Token::Text("<"));
            }
            // Its end is a > outside its attributes' quotes.
            let mut quote = None;
            let end = tag.char_indices().take(MAX_TAG).find(|&(_, c)| {
                match (quote, c) {
                    (None, '"' | '\'') => quote = Some(c),
                    (Some(q), c) if q == c => quote = None,
                    (None, '>') => return true,
                    _ => {}
                }
                false
            });
            let end = end.map(|e| e.0).or_else(|| tag.find('>'));
            let Some(end) = end else {
                self.0 = "";
                return None;
            };
            self.0 = &tag[end + 1..];
            let body = &tag[..end];
            let (close, body) = body.strip_prefix('/').map_or((false, body), |b| (true, b));
            let n = body.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(body.len());
            let name = body[..n].to_ascii_lowercase();
            if name.is_empty() || name.starts_with(['!', '?']) {
                continue;
            }
            return Some(if close { Token::Close(name) } else { Token::Open { name, attrs: &body[n..], closed: body.ends_with('/') } });
        }
    }
}

/// Attribute `want` of an element's `attrs`, quoted or not, its entities read.
fn attr(attrs: &str, want: &str) -> Option<String> {
    let mut s = attrs;
    loop {
        s = s.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if s.is_empty() {
            return None;
        }
        let n = s.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(s.len());
        // An = with no name before it.
        let name = &s[..n];
        let after = s[n..].trim_start();
        let Some(v) = after.strip_prefix('=') else {
            s = if n == 0 { "" } else { after };
            continue;
        };
        let v = v.trim_start();
        let (value, rest) = match v.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let v = &v[1..];
                let e = v.find(q).unwrap_or(v.len());
                (&v[..e], v.get(e + 1..).unwrap_or(""))
            }
            _ => v.split_at(v.find(char::is_whitespace).unwrap_or(v.len())),
        };
        if name.eq_ignore_ascii_case(want) {
            return Some(entities(value));
        }
        s = rest;
    }
}

/// `s` with its character references read; those not known stay as written.
fn entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(end) = rest.char_indices().take(12).find(|c| c.1 == ';').map(|c| c.0) else {
            out.push('&');
            continue;
        };
        let name = &rest[..end];
        let number = name.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok(),
            None => n.parse().ok(),
        });
        let c = number.and_then(char::from_u32).filter(|c| *c != '\0').or(match name {
            "nbsp" => Some('\u{a0}'),
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            "lsquo" => Some('‘'),
            "rsquo" => Some('’'),
            "ldquo" => Some('“'),
            "rdquo" => Some('”'),
            "bull" => Some('•'),
            "middot" => Some('·'),
            "hellip" => Some('…'),
            "deg" => Some('°'),
            "plusmn" => Some('±'),
            "times" => Some('×'),
            "divide" => Some('÷'),
            "frac12" => Some('½'),
            "frac14" => Some('¼'),
            "frac34" => Some('¾'),
            "sup2" => Some('²'),
            "sup3" => Some('³'),
            "oslash" => Some('ø'),
            "Oslash" => Some('Ø'),
            "sect" => Some('§'),
            "para" => Some('¶'),
            "reg" => Some('®'),
            "copy" => Some('©'),
            "trade" => Some('™'),
            "le" => Some('≤'),
            "ge" => Some('≥'),
            "shy" => Some('\u{ad}'),
            _ => None,
        });
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

/// An element that is open: what it is, and how what is in it is set.
#[derive(Clone, Default)]
struct Open {
    name: String,
    bold: bool,
    italic: bool,
    underline: bool,
    upper: bool,
    hidden: bool,
    /// What is in it is a paragraph's number, as Word writes one.
    mark: bool,
    /// A list: its kind, and the number of its next item.
    list: Option<(List, u32)>,
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "li"
            | "ul"
            | "ol"
            | "table"
            | "tr"
            | "blockquote"
            | "pre"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "dl"
            | "dt"
            | "dd"
            | "hr"
            | "body"
    )
}

#[derive(Default)]
struct Reader {
    open: Vec<Open>,
    out: Vec<Para>,
    /// The paragraph being read.
    now: Option<Para>,
    /// The number Word wrote before it, as text; and the last number of each level of Word's lists.
    mark: Option<(u8, String)>,
    last: [Option<(List, u32)>; MAX_LEVEL as usize + 1],
}

impl Reader {
    fn style(&self) -> Open {
        self.open.last().cloned().unwrap_or_default()
    }

    fn within(&self, names: &[&str]) -> bool {
        self.open.iter().any(|o| names.contains(&o.name.as_str()))
    }

    /// The paragraph ends: in a table's cell, a space.
    fn end(&mut self) {
        if self.within(&["td", "th"]) {
            self.space();
            return;
        }
        self.number();
        if let Some(p) = self.now.take()
            && (p.kept || !p.chars.is_empty())
        {
            self.out.push(p);
        }
    }

    /// A space, unless one is there or the paragraph starts.
    fn space(&mut self) {
        let f = self.lettering();
        if let Some(p) = &mut self.now
            && p.chars.last().is_some_and(|c| !c.0.is_whitespace())
        {
            p.chars.push((' ', f));
        }
    }

    fn lettering(&self) -> Format {
        let s = self.style();
        let on = |b: bool| b.then_some(true);
        Format { bold: on(s.bold), italic: on(s.italic), underline: on(s.underline) }
    }

    /// The number Word wrote before the paragraph made its list's, or, one a note can't write (1.2), its text and a tab.
    fn number(&mut self) {
        let Some((level, text)) = self.mark.take() else { return };
        let i = usize::from(level.min(MAX_LEVEL));
        let Some(p) = &mut self.now else { return };
        match choose(&mark(&text), self.last[i]) {
            Some((list, n)) => {
                p.format = ParagraphFormat { list: Some(list), level: i as u8, ..ParagraphFormat::default() };
                p.number = (list != List::Bullet).then_some(n);
                self.last[i] = Some((list, n));
                self.last[i + 1..].fill(None);
            }
            None if !text.trim().is_empty() => {
                let first = p.chars.first().map(|c| c.1).unwrap_or_default();
                let typed = text.trim().chars().chain(['\t']).map(|c| (c, first)).collect::<Vec<_>>();
                p.chars.splice(0..0, typed);
            }
            None => {}
        }
        p.kept = true;
    }

    fn text(&mut self, s: &str) {
        let style = self.style();
        if style.hidden {
            return;
        }
        let s = entities(s);
        if style.mark {
            if let Some((_, m)) = &mut self.mark
                && m.len() + s.len() < 64
            {
                m.extend(s.chars().map(|c| if c == '\u{a0}' { ' ' } else { c }));
            }
            return;
        }
        let f = self.lettering();
        for c in s.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                self.space();
                continue;
            }
            if c.is_control() || c == '\u{ad}' || c == '\u{feff}' {
                continue;
            }
            let p = self.now.get_or_insert_default();
            p.kept = true;
            let c = if c == '\u{a0}' { ' ' } else { c };
            if style.upper {
                p.chars.extend(c.to_uppercase().map(|c| (c, f)));
            } else {
                p.chars.push((c, f));
            }
        }
    }

    fn start(&mut self, name: String, attrs: &str, closed: bool, rules: &HashMap<String, Css>) {
        let mut css = rules.get(&name).cloned().unwrap_or_default();
        if let Some(classes) = attr(attrs, "class") {
            for c in classes.to_lowercase().split_whitespace().take(8) {
                for key in [format!(".{c}"), format!("{name}.{c}")] {
                    if let Some(r) = rules.get(&key) {
                        css = css.under(r.clone());
                    }
                }
            }
        }
        if let Some(s) = attr(attrs, "style") {
            css = css.under(Css::read(&s));
        }
        if attr(attrs, "aria-hidden").is_some_and(|v| v == "true") && name == "span" {
            css.hidden = Some(true);
        }
        // One begun ends the one before it, where that was left open.
        let (ends, within): (&[&str], &[&str]) = match name.as_str() {
            "td" | "th" => (&["td", "th"], &["table"]),
            "tr" => (&["tr", "td", "th"], &["table"]),
            "li" => (&["li"], &["ul", "ol", "td", "th"]),
            "p" => (&["p"], &["li", "td", "th", "div"]),
            _ => (&[], &[]),
        };
        let from = self.open.iter().rposition(|o| within.contains(&o.name.as_str())).map_or(0, |i| i + 1);
        if let Some(i) = self.open.iter().skip(from).position(|o| ends.contains(&o.name.as_str())) {
            self.open.truncate(from + i);
        }
        let cell = self.within(&["td", "th"]);
        match name.as_str() {
            "br" => {
                // A line broken in a paragraph goes on under it, with no number of its own.
                let now = self.now.as_ref().map(|p| p.format).unwrap_or_default();
                let had = self.mark.is_some();
                self.now.get_or_insert_default().kept = true;
                self.end();
                if !cell {
                    let f = self.out.last().map_or(now, |p| p.format);
                    let deeper = u8::from(f.list.is_some() || had);
                    let format = ParagraphFormat { level: (f.level + deeper).min(MAX_LEVEL), ..ParagraphFormat::default() };
                    self.now = Some(Para { format, ..Para::default() });
                }
                return;
            }
            "td" | "th" if !cell => {
                // A cell after another in its row stands a tab on.
                if let Some(p) = &mut self.now {
                    while p.chars.last().is_some_and(|c| c.0 == ' ') {
                        p.chars.pop();
                    }
                    p.chars.push(('\t', Format::default()));
                } else {
                    self.now = Some(Para::default());
                }
            }
            // What an item says may be in a paragraph of its own.
            _ if is_block(&name) => {
                let fresh = self.now.as_ref().is_some_and(|p| p.chars.is_empty() && p.format.list.is_some());
                if !(fresh && matches!(name.as_str(), "p" | "div")) {
                    self.end();
                    let li = self.within(&["li"]) && self.now.is_none() && !cell;
                    if matches!(name.as_str(), "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") && !cell {
                        self.now = Some(Para { format: indents(&css, li.then(|| self.depth())), ..Para::default() });
                    }
                }
            }
            _ => {}
        }
        if name == "li" && !cell {
            let level = self.depth().min(MAX_LEVEL);
            let value = attr(attrs, "value").and_then(|v| v.parse::<u32>().ok()).filter(|n| (1..=MAX_START).contains(n));
            let list = self.open.iter_mut().rev().find_map(|o| o.list.as_mut());
            let (kind, n) = list.map_or((List::Bullet, 1), |l| {
                let n = value.unwrap_or(l.1);
                l.1 = n.saturating_add(1);
                (css.list.unwrap_or(l.0), n)
            });
            self.now = Some(Para {
                format: ParagraphFormat { list: Some(kind), level, ..ParagraphFormat::default() },
                number: (kind != List::Bullet).then_some(n),
                ..Para::default()
            });
        }
        if let Some(level) = css.word_level.filter(|_| !css.word_mark && !cell) {
            self.mark = Some((level.saturating_sub(1).min(MAX_LEVEL), String::new()));
        }
        for _ in 0..css.tabs {
            if !self.style().mark && !self.style().hidden {
                let p = self.now.get_or_insert_default();
                p.chars.push(('\t', Format::default()));
            }
        }
        if closed || matches!(name.as_str(), "img" | "hr" | "meta" | "link" | "input" | "col" | "wbr" | "area" | "base") {
            return;
        }
        let of = self.style();
        let heading = matches!(name.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
        let start = attr(attrs, "start").and_then(|v| v.parse().ok()).filter(|n| (1..=MAX_START).contains(n)).unwrap_or(1);
        let list = match name.as_str() {
            "ul" => Some((css.list.unwrap_or(List::Bullet), 1)),
            "ol" => {
                let by_type = attr(attrs, "type").and_then(|t| match t.as_str() {
                    "1" => Some(List::Number),
                    "A" => Some(List::Letter),
                    "a" => Some(List::LowerLetter),
                    "I" => Some(List::Roman),
                    "i" => Some(List::LowerRoman),
                    _ => None,
                });
                Some((css.list.or(by_type).unwrap_or(List::Number), start))
            }
            _ => None,
        };
        let e = Open {
            bold: css.bold.unwrap_or(of.bold || heading || matches!(name.as_str(), "b" | "strong" | "th")),
            italic: css.italic.unwrap_or(of.italic || matches!(name.as_str(), "i" | "em")),
            underline: css.underline.unwrap_or(of.underline || matches!(name.as_str(), "u" | "ins")),
            upper: css.upper.unwrap_or(of.upper),
            // What was struck out by tracked changes; what a tab's or a number's element holds is said already.
            hidden: of.hidden || css.hidden == Some(true) || css.tabs > 0 || name == "del",
            mark: of.mark || css.word_mark,
            list,
            name,
        };
        if self.open.len() < MAX_OPEN {
            self.open.push(e);
        }
    }

    /// How deep the innermost list stands, from 0.
    fn depth(&self) -> u8 {
        self.open.iter().filter(|o| o.list.is_some()).count().saturating_sub(1).min(usize::from(MAX_LEVEL)) as u8
    }

    fn close(&mut self, name: &str) {
        let Some(i) = self.open.iter().rposition(|o| o.name == name) else { return };
        self.open.truncate(i);
        if is_block(name) {
            self.end();
        }
    }
}

/// A paragraph's level and hanging indent, by its margin and its first line's; one in an item at `item` stands under its text.
fn indents(css: &Css, item: Option<u8>) -> ParagraphFormat {
    if let Some(level) = item {
        return ParagraphFormat { level: (level + 1).min(MAX_LEVEL), ..ParagraphFormat::default() };
    }
    let (left, first) = (css.left.unwrap_or(0.0), css.indent.unwrap_or(0.0));
    let hanging = Some(-first).filter(|h| (1.0..=MAX_HANGING).contains(h));
    let from = left - hanging.unwrap_or(0.0);
    let level = (from / STEP).round().clamp(0.0, f64::from(MAX_LEVEL)) as u8;
    ParagraphFormat { level, hanging, ..ParagraphFormat::default() }
}

/// What `html`, off the clipboard, says as a note: none where it says nothing, or is longer than [`MAX_HTML`].
pub fn from_html(html: &str) -> Option<Pasted> {
    if html.len() > MAX_HTML {
        return None;
    }
    let mut rules = HashMap::new();
    let mut r = Reader::default();
    let mut tokens = Tokens(html);
    let mut length = 0;
    for _ in 0..MAX_TOKENS {
        let Some(token) = tokens.next() else { break };
        match token {
            Token::Text(s) => {
                length += s.len();
                r.text(s);
            }
            Token::Open { name, closed, .. }
                if !closed && matches!(name.as_str(), "style" | "script" | "title" | "xml" | "noscript" | "svg") =>
            {
                let end = find_close(tokens.0, &name);
                if name == "style" {
                    sheet(&tokens.0[..end], &mut rules);
                }
                tokens.0 = &tokens.0[end..];
            }
            Token::Open { name, attrs, closed } => r.start(name, attrs, closed, &rules),
            Token::Close(name) => r.close(&name),
        }
        // Far past what a note holds, the rest is not read.
        if length > 16 * MAX_NOTE && r.out.iter().map(|p| p.chars.len() + 1).sum::<usize>() > MAX_NOTE {
            break;
        }
    }
    r.open.clear();
    r.end();
    let p = pasted(r.out);
    (!p.text.is_empty()).then_some(p)
}

/// Where element `name` closes in `s`, or its end.
fn find_close(s: &str, name: &str) -> usize {
    let mut at = 0;
    while let Some(i) = s[at..].find("</") {
        let from = at + i;
        if s.as_bytes().get(from + 2..from + 2 + name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name.as_bytes())) {
            return from;
        }
        at = from + 2;
    }
    s.len()
}
