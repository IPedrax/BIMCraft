//! Revisions: the project's list of what was issued, in order, and the clouds that belong to it.
//!
//! [`Model::revisions`] is the list. A revision is a part of the project ([`crate::library::HasPart`]), with an id and a GUID;
//! both a hand-drawn [`DetailLine`] and a project [`ElementCloud`] hold their revision by GUID, so renumbering changes
//! no cloud. A revision's number is worked out from its place in the list by its numbering ([`Numbering`], a library entry),
//! or is the one typed for it.
//!
//! The list may hold several systems' revisions ([`System`]), of which views and sheets show the current one's.
//!
//! A sheet's revisions ([`Model::revisions_on`]) are those of the clouds it shows, those ticked for it by hand
//! ([`crate::model::Sheet::revisions`]) and those it was issued with ([`Revision::issued_sheets`]), so a cloud deleted after
//! its issue doesn't take the row off the sheet. Once issued, a revision's row, number and clouds are held as they were
//! ([`guard`]) until `issued` is cleared.

use std::collections::{BTreeMap, BTreeSet};

use bimcraft_i18n::msg;
use serde::{Deserialize, Serialize, de};
use serde_json::json;

use crate::geom::P2;
use crate::ids::Guid;
use crate::language::Language;
use crate::lines::DetailLine;
use crate::model::{Element, Id, Key, MAX_TEXT, Model, Tag};

pub mod compare;
mod elements;
pub use elements::ElementCloud;
mod systems;
pub use systems::{MAIN, MAX_SYSTEMS, System, main, systems};

/// The most revisions a project lists.
pub const MAX_REVISIONS: usize = 1000;
/// The most values a list numbering holds.
pub const MAX_VALUES: usize = 1000;
/// The longest arcs of a cloud on paper, mm, and the shortest.
pub const ARC_RANGE: [f64; 2] = [1.0, 200.0];
/// A cloud's arcs on paper in a new project, mm: 3/4 inch.
pub const ARC: f64 = 19.05;
/// [`ARC`], for a file that leaves it out.
pub fn arc() -> f64 {
    ARC
}

/// The category a cloud goes by: a detail line's own, so views show, hide and schedule clouds apart from lines.
pub const CLOUD: &str = "revisioncloud";
/// What a schedule of the project's revisions is of, as element categories are named.
pub const LIST: &str = "revision";

/// The numbering new projects number by, by its English name.
pub const NUMBERS: &str = bimcraft_i18n::msg!("Numbers");
/// The other one they start with.
pub const LETTERS: &str = bimcraft_i18n::msg!("Letters");

/// What of a revision its views and sheets draw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Show {
    #[default]
    CloudAndTag,
    Tag,
    None,
}

impl Show {
    pub const ALL: [(&'static str, Show); 3] = [("cloud_and_tag", Show::CloudAndTag), ("tag", Show::Tag), ("none", Show::None)];
}

/// One row of the project's list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Revision {
    pub id: Id,
    pub guid: Guid,
    /// The number typed for it, in place of the one its numbering gives it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The numbering it is numbered by, by name; none, it has no number but one typed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub numbering: Option<String>,
    /// The system it is of, by name ([`System`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub system: String,
    /// Its date, as typed.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub issued_to: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub issued_by: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub issued: bool,
    #[serde(skip_serializing_if = "is_shown")]
    pub show: Show,
    /// The sheets it was on as it was issued, whatever becomes of its clouds.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub issued_sheets: BTreeSet<Guid>,
}

fn is_shown(s: &Show) -> bool {
    *s == Show::CloudAndTag
}

impl crate::library::HasPart for Revision {
    fn ident(&mut self) -> (&mut Id, &mut Guid) {
        (&mut self.id, &mut self.guid)
    }
}

impl Revision {
    /// Its row as issued: everything but its ids, its system ([`guard`] asks) and the sheets it was on.
    fn row(&self) -> impl PartialEq + '_ {
        (&self.number, &self.numbering, &self.date, &self.description, &self.issued_to, &self.issued_by, self.show)
    }
}

/// Why a sheet lists a revision ([`Model::why_on_sheet`]); more than one can hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Why {
    /// It shows a cloud of it.
    pub cloud: bool,
    /// It was put on the sheet by hand.
    pub ticked: bool,
    /// It was issued with the sheet.
    pub issued: bool,
}

/// How a numbering counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Count {
    /// 1, 2, 3.
    #[default]
    Numbers,
    /// A, B, C … Z, AA, AB.
    Letters,
    /// The values given, in order.
    List,
}

impl Count {
    pub const ALL: [(&'static str, Count); 3] = [("numbers", Count::Numbers), ("letters", Count::Letters), ("list", Count::List)];
}

/// How a run of revisions is numbered: a library entry ([`crate::library::Kind::RevisionNumbering`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Numbering {
    pub count: Count,
    /// The first number, or the place of the first letter among those it uses (1 is the first).
    pub start: u32,
    /// The fewest digits a number is written with: 2 gives 01.
    pub digits: u8,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    /// The letters it leaves out, as `IO` does those read as 1 and 0.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub skip: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<String>,
}

impl Default for Numbering {
    fn default() -> Numbering {
        Numbering {
            count: Count::Numbers,
            start: 1,
            digits: 1,
            prefix: String::new(),
            suffix: String::new(),
            skip: String::new(),
            values: Vec::new(),
        }
    }
}

impl Numbering {
    /// The number of the `n`th revision (from 0) numbered by it; none past the end of a list.
    pub fn text(&self, n: usize) -> Option<String> {
        let at = u64::from(self.start) + n as u64;
        let core = match self.count {
            Count::Numbers => format!("{at:0width$}", width = usize::from(self.digits)),
            Count::Letters => {
                let letters: Vec<char> = ('A'..='Z').filter(|c| !self.skips(*c)).collect();
                let base = letters.len() as u64;
                let mut left = at;
                let mut out = Vec::new();
                while left > 0 && base > 0 {
                    left -= 1;
                    out.push(letters.get((left % base) as usize).copied()?);
                    left /= base;
                }
                out.iter().rev().collect()
            }
            Count::List => self.values.get(n)?.clone(),
        };
        Some(format!("{}{core}{}", self.prefix, self.suffix))
    }

    fn skips(&self, c: char) -> bool {
        self.skip.chars().any(|s| s.eq_ignore_ascii_case(&c))
    }

    /// What is wrong with numbering `name`, if anything.
    pub fn check(&self, name: &str) -> Result<(), String> {
        let who = format!("revision numbering `{name}`");
        if name.trim().is_empty() || name.chars().count() > MAX_TEXT {
            return Err(format!("a revision numbering's name is 1 to {MAX_TEXT} characters"));
        }
        if self.start > 1_000_000 || (self.count == Count::Letters && self.start == 0) {
            return Err(format!("{who}: `start` is up to 1000000, and 1 or more for letters, not {}", self.start));
        }
        if !(1..=9).contains(&self.digits) {
            return Err(format!("{who}: `digits` is 1 to 9, not {}", self.digits));
        }
        for (what, text) in [("prefix", &self.prefix), ("suffix", &self.suffix)] {
            line(&who, what, text)?;
        }
        if let Some(c) = self.skip.chars().find(|c| !c.is_ascii_alphabetic()) {
            return Err(format!("{who}: `skip` is letters from A to Z, not `{c}`"));
        }
        if self.count == Count::Letters && ('A'..='Z').filter(|c| !self.skips(*c)).count() < 2 {
            return Err(format!("{who}: `skip` leaves fewer than two letters to number by"));
        }
        if self.values.len() > MAX_VALUES || (self.count == Count::List && self.values.is_empty()) {
            return Err(format!("{who}: a list has 1 to {MAX_VALUES} `values`, not {}", self.values.len()));
        }
        self.values.iter().try_for_each(|v| line(&who, "values", v))
    }
}

/// One line of text of at most [`MAX_TEXT`] characters.
fn line(who: &str, what: &str, text: &str) -> Result<(), String> {
    if text.chars().count() > MAX_TEXT || text.chars().any(char::is_control) {
        return Err(format!("{who}: its `{what}` is one line of at most {MAX_TEXT} characters"));
    }
    Ok(())
}

/// The numberings a project starts with, named in `language`.
pub fn numberings(language: Language) -> BTreeMap<String, Numbering> {
    [(NUMBERS, Count::Numbers), (LETTERS, Count::Letters)]
        .into_iter()
        .map(|(name, count)| (language.word(name).to_string(), Numbering { count, ..Numbering::default() }))
        .collect()
}

/// The numbering a first revision takes of `all`: Numbers, in the project's language or English, else whichever comes first.
pub fn default_numbering(all: &BTreeMap<String, Numbering>, language: Language) -> Option<String> {
    [language.word(NUMBERS), NUMBERS].into_iter().find_map(|n| all.get_key_value(n).map(|(k, _)| k)).or_else(|| all.keys().next()).cloned()
}

/// The revision a cloud belongs to. The model holds a GUID; text is what a command typed or a file of before the list held,
/// and [`Model::settle_revisions`] puts the revision of that number in its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevisionRef {
    Of(Guid),
    Named(String),
}

impl RevisionRef {
    pub fn parse(text: &str) -> RevisionRef {
        match Guid::parse(text).filter(|g| g.pending().is_none()) {
            Some(g) => RevisionRef::Of(g),
            None => RevisionRef::Named(text.trim().to_string()),
        }
    }

    pub fn guid(&self) -> Option<Guid> {
        match self {
            RevisionRef::Of(g) => Some(*g),
            RevisionRef::Named(_) => None,
        }
    }
}

impl Serialize for RevisionRef {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            RevisionRef::Of(g) => g.serialize(s),
            RevisionRef::Named(n) => s.serialize_str(n),
        }
    }
}

impl<'de> Deserialize<'de> for RevisionRef {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<RevisionRef, D::Error> {
        match serde_json::Value::deserialize(d)? {
            serde_json::Value::String(s) => Ok(RevisionRef::parse(&s)),
            serde_json::Value::Number(n) => Ok(RevisionRef::Named(n.to_string())),
            v => Err(de::Error::custom(format!("a revision is its number, id or GUID, not {v}"))),
        }
    }
}

/// How long a cloud's arcs are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CloudArc {
    /// The project's length on paper ([`Model::cloud_arc`]), at its view's scale: `paper` in a file.
    Paper,
    /// This long, mm in the view's terms.
    View(f64),
}

/// What a file and a command call [`CloudArc::Paper`].
pub const PAPER: &str = "paper";

impl Serialize for CloudArc {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            CloudArc::Paper => s.serialize_str(PAPER),
            CloudArc::View(a) => s.serialize_f64(*a),
        }
    }
}

impl<'de> Deserialize<'de> for CloudArc {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<CloudArc, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        match (v.as_f64(), v.as_str()) {
            (Some(a), _) => Ok(CloudArc::View(a)),
            (_, Some(PAPER)) => Ok(CloudArc::Paper),
            _ => Err(de::Error::custom(format!("a cloud's arcs are `{PAPER}` or a length in mm, not {v}"))),
        }
    }
}

/// The revision the clouds of files from before the list held as text, in the order they were issued: the shorter first,
/// then in order, so `Rev 9` comes before `Rev 10` and `B` before `C`.
fn old_order(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars().count().cmp(&b.chars().count()).then_with(|| a.cmp(b))
}

/// The name of the tag type a project's first cloud makes, and of the family that draws it.
pub const TAG: &str = msg!("Revision Tag");

/// A new Revision Tag: an annotation family like any other, a triangle with the revision's number in it. It holds a parameter for
/// all else a revision says, so a label of the date is a label placed and a parameter picked.
pub fn tag_family() -> Result<crate::family::Family, String> {
    let text = |name: &str, value: &str| json!({"name": name, "kind": "text", "instance": true, "value": value});
    // Its origin is the triangle's middle; 7/16 inch wide, its number 3/32 inch tall.
    let (half, foot, top) = (5.55625, -3.175, 6.35);
    let corners = json!([[-half, foot], [half, foot], [0.0, top]]);
    let around = json!([[-half, foot], [half, foot], [0.0, top], [-half, foot]]);
    let mut f: crate::family::Family = serde_json::from_value(json!({
        "category": "annotation",
        "parameters": [
            text("Revision", "1"), text("Revision Date", ""), text("Revision Description", ""), text("Issued To", ""),
            text("Issued By", ""),
        ],
        "types": {"Standard": {}},
        "text_types": {"Number": {"size": 2.38125}},
        "symbols": [
            {"fill": {"rings": [corners], "type": crate::fills::MASKING}},
            {"line": around},
            {"text": {
                "at": [0.0, -0.79375], "height": 2.38125, "value": "", "align": "center", "valign": "middle", "text_type": "Number",
                "parts": [{"parameter": "Revision", "sample": "1"}],
            }},
        ],
    }))
    .map_err(|e| e.to_string())?;
    f.settle_labels();
    f.check(&|_| true)?;
    Ok(f)
}

/// Today's year, month and day, in UTC.
pub fn today() -> (i64, u32, u32) {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
    civil(i64::try_from(days).unwrap_or(0))
}

/// Year, month and day as project `m` writes them: month first where it is in feet or inches, else as its language does: ISO's
/// year, month and day in English and Swedish, day first in the rest, with dots in German, Czech and Ukrainian.
pub fn date(m: &Model, (y, month, d): (i64, u32, u32)) -> String {
    if m.units.imperial() {
        return format!("{month}/{d}/{y}");
    }
    match m.language {
        Language::English | Language::Swedish => format!("{y:04}-{month:02}-{d:02}"),
        Language::German | Language::Czech | Language::Ukrainian => format!("{d:02}.{month:02}.{y:04}"),
        Language::Dutch => format!("{d:02}-{month:02}-{y:04}"),
        _ => format!("{d:02}/{month:02}/{y:04}"),
    }
}

/// The year, month and day `days` days after 1 January 1970 (Howard Hinnant's civil-from-days).
pub(crate) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

impl Model {
    /// Revision `g`, and its place in the list from 0.
    pub fn revision(&self, g: Guid) -> Option<(usize, &Revision)> {
        self.revisions.iter().enumerate().find(|(_, r)| r.guid == g)
    }

    /// The number of each revision, in order: the one typed, else what its numbering gives its place among those of its system
    /// numbered by it. Empty for one with neither; and numbered by sheet, for one with none typed, whose number each sheet has its own
    /// of ([`Model::revision_numbers_on`]).
    pub fn revision_numbers(&self) -> Vec<String> {
        let all = if self.revisions_by_sheet { BTreeSet::new() } else { (0..self.revisions.len()).collect() };
        self.numbers_among(&all)
    }

    /// The number of each revision, in order, on sheet `on` or in view `on`. By project it is the same on all; by sheet it is
    /// its place among those there ([`Model::revisions_in`]), empty for one that isn't.
    pub fn revision_numbers_on(&self, on: impl Key) -> Vec<String> {
        if self.revisions_by_sheet { self.numbers_among(&self.revisions_in(on).into_iter().collect()) } else { self.revision_numbers() }
    }

    /// [`Model::revision_numbers`], those whose places are `among` alone counted; one typed is its number everywhere.
    fn numbers_among(&self, among: &BTreeSet<usize>) -> Vec<String> {
        let mut used: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        self.revisions
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let given = r.numbering.as_deref().filter(|_| among.contains(&i)).and_then(|name| {
                    let n = used.entry((&r.system, name)).or_default();
                    *n += 1;
                    self.revision_numberings.get(name)?.text(*n - 1)
                });
                r.number.clone().or(given).unwrap_or_default()
            })
            .collect()
    }

    /// The number revision `g` has in view or on sheet `on`.
    pub fn revision_number(&self, g: Guid, on: impl Key) -> Option<String> {
        let (i, r) = self.revision(g)?;
        match &r.number {
            Some(n) => Some(n.clone()),
            None => self.revision_numbers_on(on).into_iter().nth(i),
        }
    }

    /// The last of sheet `sheet`'s revisions in the list, Revit's Current Revision; none for a sheet with none.
    pub fn current_revision(&self, sheet: impl Key) -> Option<&Revision> {
        self.revisions_on(sheet).last().and_then(|i| self.revisions.get(*i))
    }

    /// What sheet `sheet`'s Revision says: the number of the last of its revisions, or, while it has none, the text typed for it
    /// ([`crate::model::Sheet::revision`]), which the file keeps either way.
    pub fn sheet_revision(&self, sheet: impl Key) -> String {
        match self.current_revision(sheet) {
            Some(r) => self.revision_number(r.guid, sheet).unwrap_or_default(),
            None => self.sheet(sheet).map(|s| s.revision.clone()).unwrap_or_default(),
        }
    }

    /// What the last of sheet `sheet`'s revisions says of itself, each a built-in parameter of the sheet's: its name, as title
    /// blocks' labels and schedules call it, and its key. All blank for a sheet with none.
    pub fn current_revision_said(&self, sheet: impl Key) -> [(&'static str, &'static str, String); 5] {
        let last = self.current_revision(sheet);
        let said = |f: fn(&Revision) -> &String| last.map(f).cloned().unwrap_or_default();
        [
            (msg!("Current Revision"), "current_revision", last.and_then(|r| self.revision_number(r.guid, sheet)).unwrap_or_default()),
            (msg!("Current Revision Date"), "current_revision_date", said(|r| &r.date)),
            (msg!("Current Revision Description"), "current_revision_description", said(|r| &r.description)),
            (msg!("Current Revision Issued To"), "current_revision_issued_to", said(|r| &r.issued_to)),
            (msg!("Current Revision Issued By"), "current_revision_issued_by", said(|r| &r.issued_by)),
        ]
    }

    /// The revisions of sheet `on`, or of the sheet view `on` is on, whatever their system; a view on none counts as a sheet of
    /// its own, with those of its clouds.
    fn revisions_in(&self, on: impl Key) -> Vec<usize> {
        let at = self.guid(on);
        if self.sheet(at).is_some() {
            return self.all_revisions_on(at);
        }
        let sheet = self.rare("viewport").into_iter().find_map(|id| match self.elements.get(id) {
            Some(Element::Viewport(v)) if v.view == at => Some(v.sheet),
            _ => None,
        });
        if let Some(sheet) = sheet {
            return self.all_revisions_on(sheet);
        }
        let mut of: BTreeSet<Guid> = self
            .clouds_drawn()
            .filter(|(_, l)| l.view == at)
            .filter_map(|(_, l)| l.revision.as_ref().and_then(RevisionRef::guid))
            .collect();
        if self.has_element_clouds() {
            of.extend(self.element_marks_in(at, crate::graphics::scale_of(self, at)).into_keys());
        }
        self.revisions.iter().enumerate().filter(|(_, r)| of.contains(&r.guid)).map(|(i, _)| i).collect()
    }

    /// The revision text `named` means: one's id or GUID, else the last of the current system of that number.
    pub fn revision_named(&self, named: &str) -> Option<Guid> {
        let named = named.trim();
        if let RevisionRef::Of(g) = RevisionRef::parse(named) {
            return self.revision(g).map(|(_, r)| r.guid);
        }
        // An id has six digits: a shorter number is a revision's own.
        if let Some(r) = named.parse::<Id>().ok().filter(|id| *id != 0).and_then(|id| self.revisions.iter().find(|r| r.id == id)) {
            return Some(r.guid);
        }
        let numbers = self.revision_numbers();
        // By sheet, a number no revision was given is its place in the list.
        if self.revisions_by_sheet
            && !self.current_revisions().any(|(i, _)| numbers.get(i).is_some_and(|n| n == named))
            && let Some((_, r)) = named.parse::<usize>().ok().and_then(|n| self.current_revisions().nth(n.checked_sub(1)?))
        {
            return Some(r.guid);
        }
        let of = |(i, _): &(usize, &Revision)| !named.is_empty() && numbers.get(*i).is_some_and(|n| n == named);
        self.current_revisions().filter(of).last().map(|(_, r)| r.guid)
    }

    /// The revision a new cloud goes on: the current system's last not issued.
    pub fn open_revision(&self) -> Option<Guid> {
        self.current_revisions().filter(|(_, r)| !r.issued).last().map(|(_, r)| r.guid)
    }

    /// A new revision of the current system, as the one after its last: numbered by its numbering, or the project's first.
    pub fn next_revision(&self) -> Revision {
        self.next_revision_of(&self.revision_system)
    }

    /// [`Model::next_revision`], of system `system`.
    pub fn next_revision_of(&self, system: &str) -> Revision {
        let numbering = match self.revisions_of(system).last() {
            Some((_, r)) => r.numbering.clone().filter(|n| self.revision_numberings.contains_key(n)),
            None => default_numbering(&self.revision_numberings, self.language),
        };
        Revision { guid: self.elements.fresh(), numbering, system: system.to_string(), ..Revision::default() }
    }

    /// [`Model::next_revision`] put in the list: what a cloud goes on where no revision is open.
    pub(crate) fn start_revision(&mut self) -> Guid {
        let r = self.next_revision();
        let g = r.guid;
        self.revisions.push(r);
        g
    }

    /// Why revision `g` is on sheet `sheet`: of a cloud it shows, ticked for it, issued with it.
    pub fn why_on_sheet(&self, g: Guid, sheet: Guid) -> Why {
        Why {
            cloud: self.clouds_drawn().any(|(id, l)| {
                l.revision == Some(RevisionRef::Of(g)) && self.sheets_of_cloud_in(id, l, &self.on_sheet(sheet)).contains(&sheet)
            }) || (self.project_clouds().any(|(_, c)| c.revision == g)
                && self.on_sheet(sheet).into_iter().any(|id| self.marks_in_viewport(id).contains_key(&g))),
            ticked: self.sheet(sheet).is_some_and(|s| s.revisions.contains(&g)),
            issued: self.revision(g).is_some_and(|(_, r)| r.issued_sheets.contains(&sheet)),
        }
    }

    /// Every cloud placed in a view or on a sheet.
    pub fn clouds_drawn(&self) -> impl Iterator<Item = (Id, &DetailLine)> {
        self.rare(CLOUD).into_iter().filter_map(|id| match self.elements.get(id) {
            Some(Element::DetailLine(l)) if l.cloud.is_some() => Some((id, l)),
            _ => None,
        })
    }

    /// How long cloud `l`'s arcs are, mm in its view's terms.
    pub fn cloud_arc_of(&self, l: &DetailLine) -> Option<f64> {
        Some(match l.cloud? {
            CloudArc::View(a) => a,
            CloudArc::Paper => match self.elements.get(l.view) {
                Some(Element::Sheet(_)) => self.cloud_arc,
                _ => self.cloud_arc * crate::graphics::scale_of(self, l.view),
            },
        })
    }

    /// Revision cloud `id`; none for anything else.
    pub fn cloud(&self, id: impl Key) -> Option<&DetailLine> {
        match self.elements.get(id)? {
            Element::DetailLine(l) if l.cloud.is_some() => Some(l),
            _ => None,
        }
    }

    /// The tags of cloud `id`, where its revision lets them be drawn.
    pub fn cloud_tags(&self, id: Id) -> Vec<(Id, &Tag)> {
        if !self.cloud(id).is_some_and(|l| self.cloud_tag_shown(l)) {
            return Vec::new();
        }
        let of = |id: Id| match self.elements.get(id) {
            Some(Element::Tag(t)) => Some((id, t)),
            _ => None,
        };
        self.lookup().referrers(&self.guid(id)).filter_map(of).collect()
    }

    /// Whether its revision lets cloud `l`'s tags be drawn: one of another system than the current draws none.
    pub fn cloud_tag_shown(&self, l: &DetailLine) -> bool {
        let of = l.revision.as_ref().and_then(RevisionRef::guid).and_then(|g| self.revision(g));
        of.is_none_or(|(_, r)| r.show != Show::None && self.is_current(r))
    }

    /// The tag type a new cloud's tag takes, none when new clouds get none: the default of clouds; in a project with no tag type
    /// for them, [`TAG`], made now, drawn by the family of that name ([`tag_family`]).
    pub(crate) fn cloud_tag_type(&mut self) -> Option<String> {
        if self.tag_types.values().any(|t| t.of == CLOUD) {
            return self.tag_defaults.get(CLOUD).cloned();
        }
        let word = self.language.word(TAG);
        let free = |k: usize| if k == 1 { word.to_string() } else { format!("{word} {k}") };
        let name = (1..).map(free).find(|n| !self.tag_types.contains_key(n))?;
        if !self.families.get(&name).is_some_and(crate::family::Family::is_annotation) {
            if self.families.contains_key(&name) {
                return None;
            }
            self.families.insert(name.clone(), tag_family().ok()?);
        }
        let family = serde_json::from_value(serde_json::json!({"family": name})).ok()?;
        self.tag_types.insert(name.clone(), crate::tag_types::TagType { family: Some(family), ..crate::tag_types::TagType::new(CLOUD) });
        self.tag_defaults.insert(CLOUD.into(), name.clone());
        Some(name)
    }

    /// Whether its revision lets cloud `l` be drawn, as [`Model::cloud_tag_shown`].
    pub fn cloud_shown(&self, l: &DetailLine) -> bool {
        let of = l.revision.as_ref().and_then(RevisionRef::guid).and_then(|g| self.revision(g));
        l.cloud.is_none() || of.is_none_or(|(_, r)| r.show == Show::CloudAndTag && self.is_current(r))
    }

    /// The sheets that show cloud `id`, `l`: its own, or those its view is on, where their crop leaves any of it and it isn't
    /// hidden there by itself. Hidden with its category, or by its revision's Show, it still counts, as in Revit.
    pub fn sheets_of_cloud(&self, id: Id, l: &DetailLine) -> BTreeSet<Guid> {
        self.sheets_of_cloud_in(id, l, &self.rare("viewport"))
    }

    /// [`Model::sheets_of_cloud`], of those of `viewports` alone, and the sheet it is drawn on.
    fn sheets_of_cloud_in(&self, id: Id, l: &DetailLine, viewports: &[Id]) -> BTreeSet<Guid> {
        if matches!(self.elements.get(l.view), Some(Element::Sheet(_))) {
            return BTreeSet::from([l.view]);
        }
        let e = Element::DetailLine(l.clone());
        let cloud = self.guid(id);
        let hidden = |view: Guid| crate::graphics::graphics_of(self, view).and_then(|g| g.elements.get(&cloud)).is_some_and(|o| o.hidden);
        let pts = l.curve.points();
        let first = [P2(f64::INFINITY, f64::INFINITY), P2(f64::NEG_INFINITY, f64::NEG_INFINITY)];
        let [lo, hi] = pts.iter().fold(first, |[a, b], p| [P2(a.0.min(p.0), a.1.min(p.1)), P2(b.0.max(p.0), b.1.max(p.1))]);
        viewports
            .iter()
            .filter_map(|id| match self.elements.get(*id) {
                Some(Element::Viewport(v)) => Some(v),
                _ => None,
            })
            .filter(|v| self.annotation_in(&e, v.view, l.ceiling) && !hidden(v.view))
            .filter(|v| {
                crate::render::crop_region(self, v.view).is_none_or(|[a, b]| {
                    let (x, y) = ([a.0.min(b.0), a.0.max(b.0)], [a.1.min(b.1), a.1.max(b.1)]);
                    hi.0 >= x[0] && lo.0 <= x[1] && hi.1 >= y[0] && lo.1 <= y[1]
                })
            })
            .map(|v| v.sheet)
            .collect()
    }

    /// The sheets revision `g` is on, by GUID ([`Model::revisions_on`] the other way round).
    pub fn sheets_of_revision(&self, g: Guid) -> BTreeSet<Guid> {
        let mut out: BTreeSet<Guid> = self.revision(g).map(|(_, r)| r.issued_sheets.clone()).unwrap_or_default();
        for id in self.sheets() {
            if self.sheet(id).is_some_and(|s| s.revisions.contains(&g)) {
                out.insert(self.guid(id));
            }
        }
        for (id, l) in self.clouds_drawn().filter(|(_, l)| l.revision == Some(RevisionRef::Of(g))) {
            out.extend(self.sheets_of_cloud(id, l));
        }
        if self.project_clouds().any(|(_, c)| c.revision == g) {
            for id in self.rare("viewport") {
                if let Some(Element::Viewport(v)) = self.elements.get(id)
                    && self.marks_in_viewport(id).contains_key(&g)
                {
                    out.insert(v.sheet);
                }
            }
        }
        out
    }

    /// The current system's revisions of sheet `sheet`, by their places in the list, in order: of the clouds it shows, ticked for
    /// it, or it was issued with.
    pub fn revisions_on(&self, sheet: impl Key) -> Vec<usize> {
        let mut on = self.all_revisions_on(sheet);
        on.retain(|i| self.revisions.get(*i).is_some_and(|r| self.is_current(r)));
        on
    }

    /// [`Model::revisions_on`], of every system: what numbers by sheet are counted among, so that switching changes none.
    fn all_revisions_on(&self, sheet: impl Key) -> Vec<usize> {
        let at = self.guid(sheet);
        let mut on: BTreeSet<Guid> = self.sheet(at).map(|s| s.revisions.clone()).unwrap_or_default();
        let viewports = self.on_sheet(at);
        // A ticked or previously issued row is already on this sheet. Finding its visible
        // hosts again cannot change a title block or the membership of a revision table.
        on.extend(self.revisions.iter().filter(|r| r.issued_sheets.contains(&at)).map(|r| r.guid));
        for (id, l) in self.clouds_drawn() {
            if let Some(g) = l.revision.as_ref().and_then(RevisionRef::guid)
                && !on.contains(&g)
                && self.sheets_of_cloud_in(id, l, &viewports).contains(&at)
            {
                on.insert(g);
            }
        }
        if self.has_element_clouds() {
            let mut missing: BTreeSet<_> = self.project_clouds().map(|(_, c)| c.revision).filter(|g| !on.contains(g)).collect();
            for id in &viewports {
                if missing.is_empty() {
                    break;
                }
                for g in self.marks_in_viewport(*id).into_keys() {
                    missing.remove(&g);
                    on.insert(g);
                }
            }
        }
        self.revisions.iter().enumerate().filter(|(_, r)| on.contains(&r.guid)).map(|(i, _)| i).collect()
    }

    /// The clouds of revision `g` drawn, those sheet `on` shows where it is given: what its row of a schedule picks.
    pub fn clouds_of(&self, g: Guid, on: Option<Guid>) -> Vec<Id> {
        self.clouds_drawn()
            .filter(|(id, l)| l.revision == Some(RevisionRef::Of(g)) && on.is_none_or(|s| self.sheets_of_cloud(*id, l).contains(&s)))
            .map(|(id, _)| id)
            .collect()
    }

    /// Changes the revision of every cloud whose revision is `wanted`, group types' members among them. Nothing else is touched.
    fn change_clouds(&mut self, wanted: impl Fn(&RevisionRef) -> bool, to: impl Fn(&RevisionRef) -> Option<RevisionRef>) {
        let is = |l: &DetailLine| l.cloud.is_some() && l.revision.as_ref().is_some_and(&wanted);
        let drawn: Vec<Id> = self.clouds_drawn().filter(|(_, l)| is(l)).map(|(id, _)| id).collect();
        for id in drawn {
            if let Some(Element::DetailLine(l)) = self.elements.get_mut(id) {
                l.revision = l.revision.as_ref().and_then(&to);
            }
        }
        for m in self.detail_groups.values_mut().chain(self.model_groups.values_mut()).flat_map(|g| g.members.iter_mut()) {
            if let Element::DetailLine(l) = &mut m.element
                && is(l)
            {
                l.revision = l.revision.as_ref().and_then(&to);
            }
        }
    }

    /// Every cloud's revision, group types' members' among them.
    fn cloud_refs(&self) -> impl Iterator<Item = &RevisionRef> {
        let members = self.detail_groups.values().chain(self.model_groups.values()).flat_map(|g| g.members.iter().map(|m| &m.element));
        let member_refs = members.filter_map(|e| match e {
            Element::DetailLine(l) if l.cloud.is_some() => l.revision.as_ref(),
            _ => None,
        });
        self.clouds_drawn().filter_map(|(_, l)| l.revision.as_ref()).chain(member_refs)
    }

    /// The first group type with a cloud of revision `g` among its members.
    pub fn group_with_cloud_of(&self, g: Guid) -> Option<&str> {
        let of = |e: &Element| matches!(e, Element::DetailLine(l) if l.cloud.is_some() && l.revision == Some(RevisionRef::Of(g)));
        self.detail_groups.iter().chain(&self.model_groups).find(|(_, t)| t.members.iter().any(|m| of(&m.element))).map(|(n, _)| n.as_str())
    }

    /// Whether any cloud, drawn or in a group type, is of revision `g`.
    pub fn revision_clouded(&self, g: Guid) -> bool {
        self.project_clouds().any(|(_, c)| c.revision == g) || self.cloud_refs().any(|r| *r == RevisionRef::Of(g))
    }

    /// Gives every cloud that says its revision as text the revision it means: the one of that id or number, or a new one,
    /// last in the list, with that number typed. Files from before the list hold only such text.
    pub fn settle_revisions(&mut self) {
        let mut names: Vec<String> = self
            .cloud_refs()
            .filter_map(|r| match r {
                RevisionRef::Named(n) => Some(n.clone()),
                RevisionRef::Of(_) => None,
            })
            .collect();
        if names.is_empty() {
            return;
        }
        names.sort_by(|a, b| old_order(a, b));
        names.dedup();
        let mut meant: BTreeMap<String, Guid> = BTreeMap::new();
        for n in names.into_iter().filter(|n| !n.trim().is_empty()) {
            let g = self.revision_named(&n).unwrap_or_else(|| {
                let mut r = self.next_revision();
                while self.revisions.iter().any(|o| o.guid == r.guid) {
                    r.guid = self.elements.fresh();
                }
                r.number = Some(n.trim().to_string());
                let g = r.guid;
                self.revisions.push(r);
                g
            });
            meant.insert(n, g);
        }
        self.change_clouds(
            |r| matches!(r, RevisionRef::Named(_)),
            |r| match r {
                RevisionRef::Named(n) => meant.get(n).copied().map(RevisionRef::Of),
                RevisionRef::Of(g) => Some(RevisionRef::Of(*g)),
            },
        );
    }

    /// Revision `g` put on sheet `sheet` by hand, or taken off it: what was ticked, and the record of being issued with it.
    pub(crate) fn tick_revision(&mut self, g: Guid, sheet: Guid, on: bool) {
        if let Some(Element::Sheet(s)) = self.elements.id(sheet).and_then(|id| self.elements.get_mut(id)) {
            if on {
                s.revisions.insert(g);
            } else {
                s.revisions.remove(&g);
            }
        }
        if !on && let Some(r) = self.revisions.iter_mut().find(|r| r.guid == g) {
            r.issued_sheets.remove(&sheet);
        }
    }

    /// Revision `g` ticked for no sheet.
    pub(crate) fn untick_revision(&mut self, g: Guid) {
        for id in self.sheets().into_iter().filter(|id| self.sheet(*id).is_some_and(|s| s.revisions.contains(&g))).collect::<Vec<_>>() {
            if let Some(Element::Sheet(s)) = self.elements.get_mut(id) {
                s.revisions.remove(&g);
            }
        }
    }

    /// Revision `from` merged into `into`: its clouds and sheets, and its words where `into` has none.
    pub(crate) fn merge_revisions(&mut self, from: Guid, into: Guid) {
        let Some(at) = self.revisions.iter().position(|r| r.guid == from) else { return };
        let ticked: Vec<Id> = self.sheets().into_iter().filter(|id| self.sheet(*id).is_some_and(|s| s.revisions.contains(&from))).collect();
        let gone = self.revisions.remove(at);
        self.change_clouds(|r| *r == RevisionRef::Of(from), |_| Some(RevisionRef::Of(into)));
        for id in ticked {
            if let Some(Element::Sheet(s)) = self.elements.get_mut(id) {
                s.revisions.remove(&from);
                s.revisions.insert(into);
            }
        }
        if let Some(r) = self.revisions.iter_mut().find(|r| r.guid == into) {
            for (kept, other) in [
                (&mut r.date, gone.date),
                (&mut r.description, gone.description),
                (&mut r.issued_to, gone.issued_to),
                (&mut r.issued_by, gone.issued_by),
            ] {
                if kept.is_empty() {
                    *kept = other;
                }
            }
            r.issued_sheets.extend(gone.issued_sheets);
        }
        // Keep the identity, comments and scope of each cloud, including two on the same hosts.
        let moved: Vec<_> = self.project_clouds().filter(|(_, c)| c.revision == from).map(|(id, _)| id).collect();
        for id in moved {
            if let Some(Element::RevisionCloud(c)) = self.elements.get_mut(id) {
                c.revision = into;
            }
        }
    }

    /// Whether a revision's record holds a sheet the project no longer has.
    fn revision_sheets_dangle(&self) -> bool {
        self.revisions.iter().flat_map(|r| &r.issued_sheets).any(|g| !self.elements.contains_key(*g))
    }

    /// Everything that must hold of the list, its numberings and the clouds of group types; a cloud in a view is held to it
    /// by [`check_cloud`](Model::check_cloud), and a sheet's by [`check_ticked`](Model::check_ticked).
    pub(crate) fn check_revisions(&self) -> Result<(), String> {
        for (id, c) in self.project_clouds() {
            c.check(self).map_err(|why| format!("revision cloud {id}: {why}"))?;
        }
        if self.revisions.len() > MAX_REVISIONS {
            return Err(format!("the project lists {} revisions; the most is {MAX_REVISIONS}", self.revisions.len()));
        }
        if !(ARC_RANGE[0]..=ARC_RANGE[1]).contains(&self.cloud_arc) {
            return Err(format!("revision clouds' arcs are {} to {} mm on paper, not {}", ARC_RANGE[0], ARC_RANGE[1], self.cloud_arc));
        }
        self.check_revision_systems()?;
        for (name, n) in &self.revision_numberings {
            n.check(name)?;
        }
        let mut seen = BTreeSet::new();
        let mut used: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        for (i, r) in self.revisions.iter().enumerate() {
            let who = format!("revision {} of the list", i + 1);
            if r.guid.is_nil() || r.guid.pending().is_some() || !seen.insert(r.guid) {
                return Err(format!("{who}: it has no GUID of its own"));
            }
            let number = r.number.as_deref().unwrap_or_default();
            for (what, text) in [
                ("number", number),
                ("date", r.date.as_str()),
                ("description", r.description.as_str()),
                ("issued_to", r.issued_to.as_str()),
                ("issued_by", r.issued_by.as_str()),
            ] {
                line(&who, what, text)?;
            }
            let Some(name) = r.numbering.as_deref() else { continue };
            let Some(n) = self.revision_numberings.get(name) else {
                return Err(format!("{who}: there's no revision numbering `{name}`"));
            };
            let at = used.entry((&r.system, name)).or_default();
            if n.count == Count::List && *at >= n.values.len() {
                return Err(format!(
                    "{who}: numbering `{name}` lists {} values and more revisions use it: add to its `values`",
                    n.values.len()
                ));
            }
            *at += 1;
        }
        let gone = |r: &RevisionRef| r.guid().is_none_or(|g| !seen.contains(&g));
        let members = self.detail_groups.iter().chain(&self.model_groups);
        for (name, g) in members {
            for m in &g.members {
                if let Element::DetailLine(l) = &m.element
                    && l.revision.as_ref().is_some_and(gone)
                {
                    return Err(format!("group type `{name}`: a revision cloud's revision isn't in the project's list"));
                }
            }
        }
        Ok(())
    }

    /// The revisions ticked for sheet `s` are of the list.
    pub(crate) fn check_ticked(&self, s: &crate::model::Sheet) -> Result<(), String> {
        match s.revisions.iter().find(|g| self.revision(**g).is_none()) {
            Some(g) => Err(format!("sheet {}: revision {g} isn't in the project's list", s.number)),
            None => Ok(()),
        }
    }

    /// Detail line `who`'s revision is one of the list.
    pub(crate) fn check_cloud(&self, who: &str, l: &DetailLine) -> Result<(), String> {
        for (what, text) in [("mark", &l.mark), ("comments", &l.comments)] {
            line(who, what, text)?;
        }
        match &l.revision {
            Some(r) if r.guid().and_then(|g| self.revision(g)).is_none() => {
                Err(format!("{who}: its revision isn't in the project's list; see `revisions`"))
            }
            _ => Ok(()),
        }
    }
}

/// What a command left of the clouds' revisions put right, from `before`: text made the revision it means; a cloud copied
/// from an issued one, which holds its clouds as issued, on the open revision, or one made for it as for a new cloud; sheets gone out of the records.
pub(crate) fn settle(s: &mut crate::engine::Session, before: &Model) {
    let m = &s.model;
    // A cloud made a plain line again has nothing to tag.
    let plain = |id: &Id| matches!(m.elements.get(*id), Some(Element::DetailLine(l)) if l.cloud.is_none());
    let plain: Vec<Guid> = before.rare(CLOUD).into_iter().filter(plain).map(|id| m.guid(id)).collect();
    if !plain.is_empty() {
        let lookup = m.lookup();
        let tags = plain.iter().flat_map(|g| lookup.referrers(g));
        let gone: BTreeSet<Id> = tags.filter(|id| matches!(m.elements.get(*id), Some(Element::Tag(_)))).collect();
        for id in gone {
            s.model_mut().elements.remove(id);
        }
    }
    let m = &s.model;
    if m.revisions.is_empty() && m.rare(CLOUD).is_empty() && m.detail_groups.is_empty() && m.model_groups.is_empty() {
        return;
    }
    if m.cloud_refs().any(|r| matches!(r, RevisionRef::Named(_))) {
        s.model_mut().settle_revisions();
    }
    elements::prune(before, s);
    let m = &s.model;
    if !m.revisions.iter().any(|r| r.issued) && !m.revision_sheets_dangle() {
        return;
    }
    let held = |g: Guid| before.revision(g).is_some_and(|(_, r)| r.issued) && m.revision(g).is_some_and(|(_, r)| r.issued);
    let copied: Vec<Id> = m
        .rare(CLOUD)
        .into_iter()
        .filter(|id| {
            !before.elements.contains_key(*id)
                && match m.elements.get(*id) {
                    Some(Element::DetailLine(l)) => l.revision.as_ref().and_then(RevisionRef::guid).is_some_and(held),
                    Some(Element::RevisionCloud(c)) => held(c.revision),
                    _ => false,
                }
        })
        .collect();
    let open = m.open_revision();
    let dangle = m.revision_sheets_dangle();
    if copied.is_empty() && !dangle {
        return;
    }
    let m = s.model_mut();
    if !copied.is_empty() {
        let on = open.unwrap_or_else(|| m.start_revision());
        for id in copied {
            match m.elements.get_mut(id) {
                Some(Element::DetailLine(l)) => l.revision = Some(RevisionRef::Of(on)),
                Some(Element::RevisionCloud(c)) => c.revision = on,
                _ => {}
            }
        }
    }
    let Model { revisions, elements, .. } = m;
    for r in revisions {
        r.issued_sheets.retain(|g| elements.contains_key(*g));
    }
}

/// Whether element `id` can change which revisions a sheet has: a cloud, a sheet, or what puts a view on one and crops it.
fn places_revisions(m: &Model, id: Id) -> bool {
    match m.elements.get(id) {
        Some(Element::DetailLine(l)) => l.cloud.is_some(),
        Some(
            Element::Sheet(_)
            | Element::Viewport(_)
            | Element::Level(_)
            | Element::PlanView(_)
            | Element::Section(_)
            | Element::Elevation(_)
            | Element::DetailView(_)
            | Element::DraftingView(_),
        ) => true,
        _ => false,
    }
}

/// Whether `id` is a viewport that only stands elsewhere on its sheet, as one is put to keep what it shows still: what it shows,
/// and the clouds in it, are as they were.
fn only_moved(before: &Model, now: &Model, id: Id) -> bool {
    before.elements.get(id).zip(now.elements.get(id)).is_some_and(|(was, is)| stands_elsewhere(was, is))
}

/// [`only_moved`], of a viewport as it `was` and as it `is`.
pub(crate) fn stands_elsewhere(was: &Element, is: &Element) -> bool {
    let (Element::Viewport(was), Element::Viewport(is)) = (was, is) else { return false };
    crate::model::Viewport { at: is.at, title_offset: is.title_offset, ..was.clone() } == *is
}

/// Whether the number a revision has on a sheet may differ in `now`: numbered by sheet in either, and more changed than what
/// no sheet's revisions come from.
pub(crate) fn sheet_numbers_may_differ(before: &Model, now: &Model) -> bool {
    if !(before.revisions_by_sheet || now.revisions_by_sheet) {
        return false;
    }
    if before.revisions_by_sheet != now.revisions_by_sheet
        || before.revisions != now.revisions
        || before.revision_numberings != now.revision_numberings
    {
        return true;
    }
    // Even an unmarked wall can occlude a revised window in a section or a 3D view.
    if now.has_element_clouds() || before.has_element_clouds() {
        return true;
    }
    match now.elements.changed_since(&before.elements) {
        crate::ids::Changed::Ids(ids) => {
            ids.into_iter().any(|id| (places_revisions(before, id) || places_revisions(now, id)) && !only_moved(before, now, id))
        }
        crate::ids::Changed::All => true,
    }
}

/// An error unless what was issued in `before` is in `now` as it was: each revision issued in both, its row, its number
/// and its clouds' shape and revision, no cloud having joined it. Clearing `issued` lets go of it; its clouds may be deleted,
/// the sheets they were on being kept by the revision ([`Revision::issued_sheets`]).
pub(crate) fn guard(before: &Model, now: &Model) -> Result<(), String> {
    if !before.revisions.iter().any(|r| r.issued) {
        return Ok(());
    }
    let by_sheet = before.revisions_by_sheet || now.revisions_by_sheet;
    let same_list = before.revisions == now.revisions && before.revision_numberings == now.revision_numberings;
    let (was, is) = if same_list || by_sheet { Default::default() } else { (before.revision_numbers(), now.revision_numbers()) };
    let mut held = BTreeMap::new();
    // The sheets the held ones were issued with, each with their places in the lists of `before` and `now`.
    let mut sheets: BTreeMap<Guid, Vec<(usize, usize, Id)>> = BTreeMap::new();
    let release = "clear its `issued` first (`revision {id, issued: false}`)";
    for (i, r) in before.revisions.iter().enumerate().filter(|(_, r)| r.issued) {
        let Some((j, n)) = now.revision(r.guid) else {
            return Err(format!("revision {} is issued, so it can't be taken off the list: {release}", r.id));
        };
        if !n.issued {
            continue;
        }
        // Its system may be renamed, and then is no longer there by its name; it stays in it.
        let moved = r.system != n.system && now.revision_systems.contains_key(&r.system);
        if moved || r.row() != n.row() || !elements::unchanged(before, now, r.guid) {
            return Err(format!("revision {} is issued, so its row stays as it is: {release}", r.id));
        }
        if let (Some(a), Some(b)) = (was.get(i), is.get(j))
            && a != b
        {
            return Err(format!("revision {} was issued as `{a}`, and this would make it `{b}`: {release}", r.id));
        }
        for sheet in &r.issued_sheets {
            sheets.entry(*sheet).or_default().push((i, j, r.id));
        }
        held.insert(r.guid, r.id);
    }
    // Numbered by sheet, on each it was issued with: a sheet's numbers are worked out once, and only where they may differ.
    if sheet_numbers_may_differ(before, now) {
        for (sheet, on) in &sheets {
            let Some(name) = now.sheet(*sheet).map(|s| s.number.as_str()) else { continue };
            // Only a preceding row in the same sequence can change an issued number. In the
            // common case all such rows are already fixed on this sheet by earlier issues.
            if same_list
                && before.revisions_by_sheet == now.revisions_by_sheet
                && on.iter().all(|&(i, _, _)| {
                    let r = &before.revisions[i];
                    r.number.is_some()
                        || r.numbering.is_none()
                        || !before.revisions[..i]
                            .iter()
                            .any(|prior| prior.system == r.system && prior.numbering == r.numbering && !prior.issued_sheets.contains(sheet))
                })
            {
                continue;
            }
            let (was, is) = (before.revision_numbers_on(*sheet), now.revision_numbers_on(*sheet));
            for (i, j, id) in on {
                let (a, b) = (was.get(*i).map_or("", String::as_str), is.get(*j).map_or("", String::as_str));
                if a != b {
                    return Err(format!("revision {id} was issued as `{a}` on sheet {name}, and this would make it `{b}`: {release}"));
                }
            }
        }
    }
    let of = |l: &DetailLine| l.revision.as_ref().and_then(RevisionRef::guid).and_then(|g| held.get(&g).copied());
    for (id, l) in before.clouds_drawn() {
        let Some(r) = of(l) else { continue };
        if let Some(Element::DetailLine(n)) = now.elements.get(id)
            && (n.curve != l.curve || n.cloud != l.cloud || n.revision != l.revision)
        {
            return Err(format!("cloud {id} is of revision {r}, which is issued, so it stays as it is: {release}"));
        }
    }
    for (id, l) in now.clouds_drawn() {
        let Some(r) = of(l) else { continue };
        match before.elements.get(id) {
            Some(Element::DetailLine(o)) if o.cloud.is_some() && o.revision == l.revision => {}
            Some(_) => return Err(format!("revision {r} is issued, so cloud {id} can't join it: {release}")),
            // `settle` puts a cloud copied by itself on the open revision; one still of it was placed by its group's type.
            None => {
                return Err(format!(
                    "revision {r} is issued, and this would place another cloud of it with its group: ungroup it, or {release}"
                ));
            }
        }
    }
    Ok(())
}

/// Puts cloud `l` of `from` on its revision in `to`, the project it is brought into ([`bring_one`]). Returns what the list calls
/// the copy it made, if it made one.
pub(crate) fn bring(to: &mut Model, from: &Model, l: &mut DetailLine) -> Option<String> {
    let g = l.revision.as_ref().and_then(RevisionRef::guid)?;
    let made = bring_one(to, from, g);
    if to.revision(g).is_none() {
        l.revision = None;
    }
    made
}

/// Brings the revisions ticked for a sheet of `from` along into `to`, in the order `from` lists them, as a cloud's
/// ([`bring_one`]); one `from` doesn't list goes from the sheet. Returns what the list calls the copies it made.
pub(crate) fn bring_ticked(to: &mut Model, from: &Model, ticked: &mut BTreeSet<Guid>) -> Vec<String> {
    let made = from.revisions.iter().filter(|r| ticked.contains(&r.guid)).filter_map(|r| bring_one(to, from, r.guid)).collect();
    ticked.retain(|g| to.revision(*g).is_some());
    made
}

/// Revision `g` of `from` in `to`: the same one by its GUID, or a copy of it, not issued and last in the list, of the current
/// system. Numbers are each project's own, so one of the same number here is another revision. Returns what the list calls the
/// copy it made, if it made one.
pub(crate) fn bring_one(to: &mut Model, from: &Model, g: Guid) -> Option<String> {
    if to.revision(g).is_some() {
        return None;
    }
    let (_, r) = from.revision(g)?;
    // A number typed for it comes too, where none here has it.
    let numbers = to.revision_numbers();
    let number = r.number.clone().filter(|n| !to.current_revisions().any(|(i, _)| numbers.get(i) == Some(n)));
    let Revision { numbering, system, .. } = to.next_revision();
    to.revisions.push(Revision { id: 0, number, numbering, system, issued: false, issued_sheets: BTreeSet::new(), ..r.clone() });
    let number = to.revision_numbers().pop().unwrap_or_default();
    Some([number, r.description.clone()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" - "))
}
