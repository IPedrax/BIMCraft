//! A workbook of several sheets, as Office Open XML: cells with looks of their own, headings that stay in sight, a filter,
//! choices to pick from, hidden and locked cells ([`write`]); and any workbook read back sheet by sheet, with what each cell
//! holds ([`read`]). `super` has the zip, the XML and the workbook of one plain sheet.

use std::collections::BTreeMap;

use crate::texture::Picture;

use super::{Cell, Part, attribute, column, column_index, entries, escape, sheet_name, tag_bodies, unescape, zip};

/// The most rows a sheet holds, in the format itself.
pub const MAX_ROWS: usize = 1_048_576;
/// The most columns read from a sheet.
pub const MAX_COLUMNS: usize = 1_024;
/// The most cells read from a workbook, all its sheets together.
const MAX_CELLS: usize = 8_000_000;
/// The most sheets read.
const MAX_SHEETS: usize = 256;
/// The most bytes its parts inflate to, together.
const MAX_BYTES: u64 = 256 << 20;
/// The longest text a cell holds, in the format itself.
const MAX_CELL_TEXT: usize = 32_767;

/// How a cell looks, and whether a protected sheet lets it be typed in.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub color: Option<[u8; 3]>,
    pub fill: Option<[u8; 3]>,
    /// `left`, `center` or `right`; none, as the spreadsheet does it.
    pub across: Option<&'static str>,
    pub wrap: bool,
    /// A number format, as a spreadsheet writes one: `0.00`, `@` for text; empty, the general one.
    pub format: String,
    pub open: bool,
    /// At the foot of its cell, under a picture; else in the middle.
    pub low: bool,
    /// A thin rule under it.
    pub ruled: bool,
}

/// A cell written: what it holds, a formula it is worked out by, and its look, by its place among the workbook's.
#[derive(Clone, Debug, PartialEq)]
pub struct Put {
    pub cell: Cell,
    pub formula: Option<String>,
    pub style: usize,
}

/// Choices for the cells of `cells` (`C2:C40`), from the cells of `source` (`'Lists'!$A$1:$A$9`).
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub cells: String,
    pub source: String,
    /// Whether nothing else may be typed.
    pub only: bool,
}

/// A picture over the cell at row `row` and column `col`, drawn `size` points wide and high: the workbook's `of`th.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub row: usize,
    pub col: usize,
    pub of: usize,
    pub size: (f64, f64),
}

/// How high, in points, a row with pictures is; how many characters wide their column; and how wide and high a picture is at most,
/// which leaves the line under it for its name.
pub const PICTURE_ROW: f64 = 96.0;
pub const PICTURE_COLUMN: f64 = 22.0;
const PICTURE_ROOM: (f64, f64) = (112.0, 76.0);
/// English Metric Units a point: what a drawing is measured in.
const EMU: f64 = 12_700.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// Out of sight, and out of the list of what may be shown.
    pub hidden: bool,
    /// Each column's width in characters; none, a hidden one.
    pub widths: Vec<Option<f64>>,
    pub rows: Vec<Vec<Put>>,
    /// The rows higher than a line of text, and how high, in points.
    pub heights: BTreeMap<usize, f64>,
    pub pictures: Vec<Placed>,
    /// The rows and columns that stay in sight.
    pub frozen: (usize, usize),
    /// The cells with filter buttons in their first row, `A1:D20`.
    pub filter: Option<String>,
    pub choices: Vec<Choices>,
    /// Whether only its open cells may be typed in, until it is unprotected (there is no password).
    pub protected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    pub sheets: Vec<Sheet>,
    styles: Vec<Style>,
    known: BTreeMap<Style, usize>,
    /// The picture files its sheets place, each once.
    pictures: Vec<Picture>,
}

impl Book {
    /// The place of `style` among the workbook's looks.
    pub fn style(&mut self, style: Style) -> usize {
        if self.styles.is_empty() {
            self.styles.push(Style::default());
            self.known.insert(Style::default(), 0);
        }
        *self.known.entry(style).or_insert_with_key(|s| {
            self.styles.push(s.clone());
            self.styles.len() - 1
        })
    }

    /// `picture` over the cell at `row` and `col`, as large as fits there with its name under it.
    pub fn place(&mut self, picture: &Picture, row: usize, col: usize) -> Placed {
        let of = self.pictures.iter().position(|p| p.file() == picture.file()).unwrap_or_else(|| {
            self.pictures.push(picture.clone());
            self.pictures.len() - 1
        });
        let (w, h) = picture.size();
        let (w, h) = (w.max(1) as f64, h.max(1) as f64);
        let by = (PICTURE_ROOM.0 / w).min(PICTURE_ROOM.1 / h);
        Placed { row, col, of, size: (w * by, h * by) }
    }

    /// `name` as a sheet of this workbook may be called: its characters, its length, and no other's.
    pub fn free_name(&self, name: &str) -> String {
        let first = sheet_name(name);
        let taken = |n: &str| self.sheets.iter().any(|s| s.name.to_lowercase() == n.to_lowercase());
        let mut n = first.clone();
        for i in 2..=self.sheets.len() + 2 {
            if !taken(&n) {
                break;
            }
            let end = format!(" ({i})");
            n = format!("{}{end}", first.chars().take(31 - end.len()).collect::<String>());
        }
        n
    }

    pub fn write(&self) -> Vec<u8> {
        let count = self.sheets.len();
        let mut types = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#,
        );
        let mut rels = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        let mut book = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>"#,
        );
        let mut names = String::new();
        let mut parts: Vec<(String, String)> = Vec::new();
        for (extension, kind) in [("png", "image/png"), ("jpg", "image/jpeg")] {
            if self.pictures.iter().any(|p| p.extension() == extension) {
                types.push_str(&format!(r#"<Default Extension="{extension}" ContentType="{kind}"/>"#));
            }
        }
        for (i, s) in self.sheets.iter().enumerate() {
            let n = i + 1;
            types.push_str(&format!(
                r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
            ));
            rels.push_str(&format!(
                r#"<Relationship Id="rId{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{n}.xml"/>"#
            ));
            let state = if s.hidden { r#" state="veryHidden""# } else { "" };
            book.push_str(&format!(r#"<sheet name="{}" sheetId="{n}"{state} r:id="rId{n}"/>"#, escape(&s.name)));
            // What a spreadsheet keeps beside a filter, by the sheet's place.
            if let Some((from, to)) = s.filter.as_deref().and_then(|f| f.split_once(':')) {
                let fixed = |at: &str| {
                    let letters = at.trim_end_matches(|c: char| c.is_ascii_digit());
                    format!("${letters}${}", at.get(letters.len()..).unwrap_or("1"))
                };
                names.push_str(&format!(
                    r#"<definedName name="_xlnm._FilterDatabase" localSheetId="{i}" hidden="1">{}!{}:{}</definedName>"#,
                    escape(&quoted(&s.name)),
                    fixed(from),
                    fixed(to)
                ));
            }
            parts.push((format!("xl/worksheets/sheet{n}.xml"), sheet_xml(s, i == 0)));
            if !s.pictures.is_empty() {
                types.push_str(&format!(
                    r#"<Override PartName="/xl/drawings/drawing{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawing+xml"/>"#
                ));
                let to_drawing = related([("drawing", format!("../drawings/drawing{n}.xml"))].into_iter());
                parts.push((format!("xl/worksheets/_rels/sheet{n}.xml.rels"), to_drawing));
                parts.push((format!("xl/drawings/drawing{n}.xml"), drawing_xml(s, &self.pictures)));
                let files = self.pictures.iter().enumerate().map(|(i, p)| ("image", format!("../media/image{}.{}", i + 1, p.extension())));
                parts.push((format!("xl/drawings/_rels/drawing{n}.xml.rels"), related(files)));
            }
        }
        types.push_str("</Types>");
        rels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#,
            count + 1
        ));
        book.push_str("</sheets>");
        if !names.is_empty() {
            book.push_str(&format!("<definedNames>{names}</definedNames>"));
        }
        // What is worked out in it is worked out anew when it is opened.
        book.push_str(r#"<calcPr calcId="0" fullCalcOnLoad="1"/></workbook>"#);
        let mut all = vec![
            ("[Content_Types].xml".to_string(), types),
            ("_rels/.rels".to_string(), super::RELS.to_string()),
            ("xl/workbook.xml".to_string(), book),
            ("xl/_rels/workbook.xml.rels".to_string(), rels),
            ("xl/styles.xml".to_string(), self.styles_xml()),
        ];
        all.append(&mut parts);
        let media: Vec<String> =
            self.pictures.iter().enumerate().map(|(i, p)| format!("xl/media/image{}.{}", i + 1, p.extension())).collect();
        let files = media.iter().zip(&self.pictures).map(|(name, p)| Part { name, data: p.file(), store: true });
        let parts: Vec<Part> = all.iter().map(|(name, body)| Part { name, data: body.as_bytes(), store: false }).chain(files).collect();
        zip(&parts)
    }

    fn styles_xml(&self) -> String {
        let plain = [Style::default()];
        let styles: &[Style] = if self.styles.is_empty() { &plain } else { &self.styles };
        let (mut fonts, mut fills) = (
            vec![font(&Style::default())],
            vec![
                r#"<fill><patternFill patternType="none"/></fill>"#.to_string(),
                r#"<fill><patternFill patternType="gray125"/></fill>"#.to_string(),
            ],
        );
        let mut formats: Vec<String> = Vec::new();
        let place = |all: &mut Vec<String>, one: String| {
            all.iter().position(|x| *x == one).unwrap_or_else(|| {
                all.push(one);
                all.len() - 1
            })
        };
        let mut xfs = String::new();
        for s in styles {
            let font = place(&mut fonts, font(s));
            let fill = s.fill.map_or(0, |c| {
                place(
                    &mut fills,
                    format!(
                        r#"<fill><patternFill patternType="solid"><fgColor rgb="{}"/><bgColor indexed="64"/></patternFill></fill>"#,
                        rgb(c)
                    ),
                )
            });
            let format = match s.format.as_str() {
                "" => 0,
                "@" => 49,
                // Numbers of the user's own start at 164.
                f => 164 + place(&mut formats, f.to_string()),
            };
            let across = s.across.map(|a| format!(r#" horizontal="{a}""#)).unwrap_or_default();
            let down = if s.low { "bottom" } else { "center" };
            let wrap = if s.wrap { r#" wrapText="1""# } else { "" };
            xfs.push_str(&format!(
                r#"<xf numFmtId="{format}" fontId="{font}" fillId="{fill}" borderId="{}" xfId="0" applyNumberFormat="1" applyFont="1" applyFill="1" applyBorder="1" applyAlignment="1" applyProtection="1"><alignment vertical="{down}"{across}{wrap}/><protection locked="{}"/></xf>"#,
                usize::from(s.ruled),
                u8::from(!s.open)
            ));
        }
        let formats: String =
            formats.iter().enumerate().map(|(i, f)| format!(r#"<numFmt numFmtId="{}" formatCode="{}"/>"#, 164 + i, escape(f))).collect();
        let n = formats.matches("<numFmt ").count();
        let formats = if n == 0 { String::new() } else { format!(r#"<numFmts count="{n}">{formats}</numFmts>"#) };
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{formats}<fonts count="{}">{}</fonts><fills count="{}">{}</fills><borders count="2"><border><left/><right/><top/><bottom/><diagonal/></border><border><left/><right/><top/><bottom style="thin"><color rgb="FF808080"/></bottom><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="{}">{xfs}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#,
            fonts.len(),
            fonts.concat(),
            fills.len(),
            fills.concat(),
            styles.len(),
        )
    }
}

/// What a part refers to, `rId1` on: each one's kind and where it is.
fn related(to: impl Iterator<Item = (&'static str, String)>) -> String {
    let each = to.enumerate().map(|(i, (kind, target))| {
        format!(
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}" Target="{target}"/>"#,
            i + 1
        )
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{}</Relationships>"#,
        each.collect::<String>()
    )
}

/// The pictures over a sheet's cells, each held by the corner of its own, so it moves with it and keeps its shape.
fn drawing_xml(s: &Sheet, pictures: &[Picture]) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
    );
    for (i, p) in s.pictures.iter().enumerate() {
        let emu = |points: f64| (points * EMU).round() as i64;
        let name = escape(pictures.get(p.of).map_or("", |p| p.name()));
        let (cx, cy) = (emu(p.size.0), emu(p.size.1));
        out.push_str(&format!(
            r#"<xdr:oneCellAnchor><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{gap}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{gap}</xdr:rowOff></xdr:from><xdr:ext cx="{cx}" cy="{cy}"/><xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{}" name="{name}" descr="{name}"/><xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId{}"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic><xdr:clientData/></xdr:oneCellAnchor>"#,
            p.col,
            p.row,
            i + 2,
            p.of + 1,
            gap = emu(3.0),
        ));
    }
    out.push_str("</xdr:wsDr>");
    out
}

fn rgb([r, g, b]: [u8; 3]) -> String {
    format!("FF{r:02X}{g:02X}{b:02X}")
}

fn font(s: &Style) -> String {
    let (b, i) = (if s.bold { "<b/>" } else { "" }, if s.italic { "<i/>" } else { "" });
    let color = s.color.map(|c| format!(r#"<color rgb="{}"/>"#, rgb(c))).unwrap_or_default();
    format!(r#"<font>{b}{i}<sz val="11"/>{color}<name val="Calibri"/></font>"#)
}

/// A sheet's name as a formula says it.
pub fn quoted(name: &str) -> String {
    format!("'{}'", name.replace('\'', "''"))
}

/// The cell at `row` and `col`, both from 0: `C5`.
pub fn place(row: usize, col: usize) -> String {
    format!("{}{}", column(col), row + 1)
}

/// The cells from `from` to `to`, each a row and a column from 0, however a formula is moved: `$A$1:$A$9`.
pub fn fixed(from: (usize, usize), to: (usize, usize)) -> String {
    let at = |(r, c): (usize, usize)| format!("${}${}", column(c), r + 1);
    format!("{}:{}", at(from), at(to))
}

/// Text as a cell holds it: cut to what one may, and a `_x0041_` of the text's own kept from being read as a character.
fn text(t: &str) -> String {
    let t: String = t.chars().take(MAX_CELL_TEXT).collect();
    let mut out = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(at) = rest.find("_x") {
        out.push_str(rest.get(..at).unwrap_or(""));
        let tail = rest.get(at..).unwrap_or("");
        out.push_str(if coded(tail).is_some() { "_x005F_x" } else { "_x" });
        rest = tail.get(2..).unwrap_or("");
    }
    out.push_str(rest);
    escape(&out)
}

/// The character a text starting `_xHHHH_` codes.
fn coded(s: &str) -> Option<char> {
    let hex = s.strip_prefix("_x")?.get(..4)?;
    (s.get(6..7) == Some("_") && hex.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok().and_then(char::from_u32))
        .flatten()
}

/// A cell's text as it was written, its `_xHHHH_` the characters they code; a line's end a line feed alone.
fn untext(xml: &str) -> String {
    let t = unescape(xml);
    let mut out = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(at) = rest.find("_x") {
        out.push_str(rest.get(..at).unwrap_or(""));
        let tail = rest.get(at..).unwrap_or("");
        let (c, used) = coded(tail).map_or(('_', 1), |c| (c, 7));
        out.push(c);
        rest = tail.get(used..).unwrap_or("");
    }
    out.push_str(rest);
    if out.contains('\r') { out.replace("\r\n", "\n").replace('\r', "\n") } else { out }
}

fn sheet_xml(s: &Sheet, first: bool) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#,
    );
    let (down, along) = s.frozen;
    let chosen = if first { r#" tabSelected="1""# } else { "" };
    if down + along == 0 {
        out.push_str(&format!(r#"<sheetViews><sheetView{chosen} workbookViewId="0"/></sheetViews>"#));
    } else {
        let split = |name: &str, n: usize| if n > 0 { format!(r#" {name}="{n}""#) } else { String::new() };
        let pane = match (down > 0, along > 0) {
            (true, true) => "bottomRight",
            (true, false) => "bottomLeft",
            _ => "topRight",
        };
        out.push_str(&format!(
            r#"<sheetViews><sheetView{chosen} workbookViewId="0"><pane{}{} topLeftCell="{}" activePane="{pane}" state="frozen"/><selection pane="{pane}"/></sheetView></sheetViews>"#,
            split("xSplit", along),
            split("ySplit", down),
            place(down, along)
        ));
    }
    if !s.widths.is_empty() {
        out.push_str("<cols>");
        for (i, w) in s.widths.iter().enumerate() {
            let n = i + 1;
            out.push_str(&match w {
                Some(w) => format!(r#"<col min="{n}" max="{n}" width="{:.2}" customWidth="1"/>"#, w.clamp(1.0, 255.0)),
                None => format!(r#"<col min="{n}" max="{n}" width="0" hidden="1" customWidth="1"/>"#),
            });
        }
        out.push_str("</cols>");
    }
    out.push_str("<sheetData>");
    for (r, row) in s.rows.iter().enumerate() {
        let high = s.heights.get(&r).map(|h| format!(r#" ht="{h}" customHeight="1""#)).unwrap_or_default();
        out.push_str(&format!(r#"<row r="{}"{high}>"#, r + 1));
        for (c, put) in row.iter().enumerate() {
            let head = format!(r#"<c r="{}" s="{}""#, place(r, c), put.style);
            let formula = put.formula.as_deref().map(|f| format!("<f>{}</f>", escape(f))).unwrap_or_default();
            match &put.cell {
                Cell::Text(t) if formula.is_empty() => {
                    out.push_str(&format!(r#"{head} t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#, text(t)));
                }
                Cell::Text(t) => out.push_str(&format!(r#"{head} t="str">{formula}<v>{}</v></c>"#, text(t))),
                Cell::Number(x) if x.is_finite() => out.push_str(&format!("{head}>{formula}<v>{x}</v></c>")),
                Cell::Number(_) | Cell::Empty => out.push_str(&format!("{head}/>")),
            }
        }
        out.push_str("</row>");
    }
    out.push_str("</sheetData>");
    if s.protected {
        out.push_str(
            r#"<sheetProtection sheet="1" objects="1" scenarios="1" formatCells="0" formatColumns="0" formatRows="0" sort="0" autoFilter="0"/>"#,
        );
    }
    if let Some(f) = &s.filter {
        out.push_str(&format!(r#"<autoFilter ref="{f}"/>"#));
    }
    if !s.choices.is_empty() {
        out.push_str(&format!(r#"<dataValidations count="{}">"#, s.choices.len()));
        for c in &s.choices {
            out.push_str(&format!(
                r#"<dataValidation type="list" allowBlank="1" showInputMessage="1" showErrorMessage="{}" sqref="{}"><formula1>{}</formula1></dataValidation>"#,
                u8::from(c.only),
                c.cells,
                escape(&c.source)
            ));
        }
        out.push_str("</dataValidations>");
    }
    if !s.pictures.is_empty() {
        out.push_str(r#"<drawing r:id="rId1"/>"#);
    }
    out.push_str("</worksheet>");
    out
}

/// What a cell read holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Said {
    #[default]
    Empty,
    Text(String),
    Number(f64),
    YesNo(bool),
    /// An error of the spreadsheet's: `#REF!`.
    Error(String),
}

impl Said {
    /// Its text, for a cell that names something; a number as it is written.
    pub fn text(&self) -> String {
        match self {
            Said::Empty => String::new(),
            Said::Text(t) | Said::Error(t) => t.clone(),
            Said::Number(x) => x.to_string(),
            Said::YesNo(b) => (if *b { "TRUE" } else { "FALSE" }).to_string(),
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, Said::Empty) || matches!(self, Said::Text(t) if t.is_empty())
    }
}

/// A sheet read: its rows with something in them, each by its place from 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub name: String,
    pub hidden: bool,
    pub rows: Vec<(usize, Vec<Said>)>,
}

/// The sheets of a workbook, in their order, a spreadsheet's own or ours. A workbook is hostile: its offsets are checked, its
/// parts inflate only so far, its rows, columns and cells are capped, and what isn't one is an error.
pub fn read(bytes: &[u8]) -> Result<Vec<Read>, String> {
    const REFUSED: &str = "the workbook's sheets come to";
    let find = |parts: &[(String, Vec<u8>)], name: &str| {
        parts.iter().find(|(n, _)| n == name).map(|(_, b)| String::from_utf8_lossy(b).into_owned())
    };
    let first =
        entries(bytes, MAX_BYTES, REFUSED, |n| matches!(n, "xl/workbook.xml" | "xl/_rels/workbook.xml.rels" | "xl/sharedStrings.xml"))?;
    let book = find(&first, "xl/workbook.xml").ok_or("it isn't a workbook")?;
    let rels = find(&first, "xl/_rels/workbook.xml.rels").unwrap_or_default();
    let shared: Vec<String> = find(&first, "xl/sharedStrings.xml").map_or_else(Vec::new, |x| {
        tag_bodies(&x, "si").map(|(_, si)| tag_bodies(si, "t").map(|(_, t)| untext(t)).collect::<String>()).take(MAX_CELLS).collect()
    });
    let targets: BTreeMap<&str, String> = tag_bodies(&rels, "Relationship")
        .filter_map(|(head, _)| {
            let target = attribute(head, "Target")?;
            let target = target.strip_prefix('/').map_or_else(|| format!("xl/{target}"), String::from);
            Some((attribute(head, "Id")?, target))
        })
        .collect();
    let listed: Vec<(String, bool, String)> = tag_bodies(&book, "sheet")
        .take(MAX_SHEETS)
        .filter_map(|(head, _)| {
            let target = targets.get(attribute(head, "r:id")?)?.clone();
            let hidden = attribute(head, "state").is_some_and(|s| s != "visible");
            Some((unescape(attribute(head, "name")?), hidden, target))
        })
        .collect();
    let used: u64 = first.iter().map(|(_, b)| b.len() as u64).sum();
    drop(first);
    let parts = entries(bytes, MAX_BYTES.saturating_sub(used), REFUSED, |n| listed.iter().any(|(_, _, t)| t == n))?;
    let mut left = MAX_CELLS;
    let mut out = Vec::new();
    for (name, hidden, target) in listed {
        // A chart's own sheet has no cells.
        let Some(xml) = find(&parts, &target) else { continue };
        out.push(Read { name, hidden, rows: rows(&xml, &shared, &mut left)? });
    }
    if out.is_empty() { Err("it has no worksheet".into()) } else { Ok(out) }
}

fn rows(xml: &str, shared: &[String], left: &mut usize) -> Result<Vec<(usize, Vec<Said>)>, String> {
    let mut out: Vec<(usize, Vec<Said>)> = Vec::new();
    let mut next = 0;
    for (head, row) in tag_bodies(xml, "row") {
        let at = attribute(head, "r").and_then(|r| r.parse::<usize>().ok()).and_then(|r| r.checked_sub(1)).unwrap_or(next);
        if at >= MAX_ROWS {
            break;
        }
        next = at + 1;
        let mut cells: Vec<Said> = Vec::new();
        for (head, cell) in tag_bodies(row, "c") {
            let c = attribute(head, "r").map_or(cells.len(), column_index);
            if c >= MAX_COLUMNS {
                continue;
            }
            let value = || tag_bodies(cell, "v").next().map(|(_, v)| v);
            let said = match attribute(head, "t") {
                Some("s") => {
                    value().and_then(|v| v.trim().parse::<usize>().ok()).and_then(|i| shared.get(i)).map(|t| Said::Text(t.clone()))
                }
                Some("inlineStr") => Some(Said::Text(tag_bodies(cell, "t").map(|(_, t)| untext(t)).collect())),
                Some("str" | "d") => value().map(|v| Said::Text(untext(v))),
                Some("b") => value().map(|v| Said::YesNo(v.trim() == "1")),
                Some("e") => value().map(|v| Said::Error(unescape(v))),
                _ => value().and_then(|v| v.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).map(Said::Number),
            };
            let Some(said) = said else { continue };
            if cells.len() <= c {
                *left = left.checked_sub(c + 1 - cells.len()).ok_or_else(|| format!("it has more than {MAX_CELLS} cells"))?;
                cells.resize(c + 1, Said::Empty);
            }
            if let Some(slot) = cells.get_mut(c) {
                *slot = said;
            }
        }
        if !cells.is_empty() {
            out.push((at, cells));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::unzip;
    use super::*;

    fn put(cell: Cell, style: usize) -> Put {
        Put { cell, formula: None, style }
    }

    fn book() -> Book {
        let mut b = Book::default();
        let head = b.style(Style { bold: true, fill: Some([230, 230, 230]), ..Style::default() });
        let open = b.style(Style { format: "0.00".into(), open: true, ..Style::default() });
        let rows = vec![
            vec![put(Cell::Text("Key".into()), head), put(Cell::Text("Width & more".into()), head)],
            vec![put(Cell::Text("a_x0041_\nb".into()), 0), put(Cell::Number(1.25), open)],
            vec![put(Cell::Empty, 0), Put { cell: Cell::Number(1.25), formula: Some("SUM(B2:B2)".into()), style: 0 }],
        ];
        b.sheets.push(Sheet {
            name: "Bob's doors".into(),
            widths: vec![None, Some(12.0)],
            rows,
            frozen: (1, 1),
            filter: Some("A1:B2".into()),
            choices: vec![Choices { cells: "B2".into(), source: "'L'!$A$1:$A$2".into(), only: true }],
            protected: true,
            ..Sheet::default()
        });
        b.sheets.push(Sheet { name: "L".into(), hidden: true, rows: vec![vec![put(Cell::Text("x".into()), 0)]], ..Sheet::default() });
        b
    }

    #[test]
    fn a_book_reads_back_sheet_by_sheet_with_what_its_cells_hold() {
        let read = read(&book().write()).unwrap();
        assert_eq!(read.iter().map(|s| (s.name.as_str(), s.hidden)).collect::<Vec<_>>(), [("Bob's doors", false), ("L", true)]);
        let rows = &read[0].rows;
        assert_eq!(rows[0], (0, vec![Said::Text("Key".into()), Said::Text("Width & more".into())]));
        assert_eq!(rows[1], (1, vec![Said::Text("a_x0041_\nb".into()), Said::Number(1.25)]));
        assert_eq!(rows[2], (2, vec![Said::Empty, Said::Number(1.25)]));
    }

    #[test]
    fn its_headings_stay_its_first_column_hides_and_only_open_cells_are_typed_in() {
        let parts = unzip(&book().write());
        let sheet = &parts["xl/worksheets/sheet1.xml"];
        // In the order the format has them, or a spreadsheet calls the file broken.
        let order = ["<sheetViews>", "<cols>", "<sheetData>", "<sheetProtection", "<autoFilter", "<dataValidations"];
        let at: Vec<usize> = order.iter().map(|t| sheet.find(t).unwrap_or_else(|| panic!("{t}"))).collect();
        assert!(at.is_sorted(), "{at:?}");
        assert!(sheet.contains(r#"<pane xSplit="1" ySplit="1" topLeftCell="B2""#) && sheet.contains(r#"hidden="1""#));
        assert!(sheet.contains("<f>SUM(B2:B2)</f>"));
        let styles = &parts["xl/styles.xml"];
        assert!(styles.contains(r#"<protection locked="0"/>"#) && styles.contains(r#"formatCode="0.00""#), "{styles}");
        assert!(parts["xl/workbook.xml"].contains("&apos;Bob&apos;&apos;s doors&apos;!$A$1:$B$2"), "{}", parts["xl/workbook.xml"]);
        assert!(parts["xl/workbook.xml"].contains(r#"name="L" sheetId="2" state="veryHidden""#));
    }

    #[test]
    fn a_spreadsheets_own_book_is_read_by_its_sheets_names_and_order() {
        let z = |ps: &[(&str, &str)]| zip(&ps.iter().map(|(n, d)| Part { name: n, data: d.as_bytes(), store: false }).collect::<Vec<_>>());
        let cells = r#"<worksheet><sheetData><row r="3"><c r="B3" t="s"><v>0</v></c><c r="C3" t="b"><v>1</v></c><c r="D3" t="e"><v>#REF!</v></c><c r="E3" t="str"><f>A1</f><v>x</v></c><c r="F3" s="2"/></row></sheetData></worksheet>"#;
        let b = z(&[
            (
                "xl/workbook.xml",
                r#"<workbook><sheets><sheet name="Two" sheetId="2" r:id="rId9"/><sheet name="One" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/><Relationship Id="rId9" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#,
            ),
            ("xl/sharedStrings.xml", "<sst><si><t>Hall</t></si></sst>"),
            ("xl/worksheets/sheet1.xml", "<worksheet/>"),
            ("xl/worksheets/sheet2.xml", cells),
        ]);
        let read = read(&b).unwrap();
        assert_eq!(read[0].name, "Two");
        let want = vec![Said::Empty, Said::Text("Hall".into()), Said::YesNo(true), Said::Error("#REF!".into()), Said::Text("x".into())];
        assert_eq!(read[0].rows, [(2, want)]);
        assert_eq!((read[1].name.as_str(), read[1].rows.len()), ("One", 0));
        for junk in [&b""[..], b"PK", &[0xFF; 100], &b[..b.len() - 40]] {
            assert!(super::read(junk).is_err());
        }
    }

    #[test]
    fn sheets_of_one_name_are_told_apart() {
        let mut b = Book::default();
        for _ in 0..3 {
            let name = b.free_name(&"Doors ".repeat(8));
            assert!(name.chars().count() <= 31);
            b.sheets.push(Sheet { name, ..Sheet::default() });
        }
        assert_ne!(b.sheets[1].name, b.sheets[0].name);
        assert!(b.sheets[2].name.ends_with("(3)"), "{}", b.sheets[2].name);
    }
}
