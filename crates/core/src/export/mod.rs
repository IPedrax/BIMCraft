//! The export engine: every file the project is written out as, other than its own, goes through here.
//!
//! An export is of a *source* (a view, a sheet, a schedule, or the whole project) to a *format*. A format says which kind of
//! content it takes ([`Takes`]): a drawing on pages (PDF, pictures, SVG, DXF), a table (CSV, XLSX), or the model (IFC, OBJ,
//! glTF). The engine makes that content of the source once ([`prepare`]) and hands it to the format's writer, which knows
//! nothing of views. A new file type is a new [`Format`] in [`formats`] (or one an app registers, as the DWG writer is,
//! from a crate the core may not depend on), and every front end gets it: the `export` command, the desktop's Export
//! dialog and its Publisher.
//!
//! A [`Job`] is many exports with a folder, a file name template ([`naming`]) and the page setup ([`page`]); [`run`] works
//! through it on whatever thread calls it, asking [`Ctx::cancelled`] between steps and telling [`Ctx::progress`] where it is,
//! and writes each file whole or not at all. Area: [export](../../../docs/areas/export.md).

pub mod formats;
pub mod links;
pub mod naming;
pub mod page;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::geom::P2;
use crate::ids::Guid;
use crate::model::{Element, Id, Model};
use crate::render::Drawing;

pub use formats::builtin;

/// The groups the formats are listed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// Documents of pages: PDF.
    Document,
    /// Drawings kept as lines: SVG.
    Vector,
    /// Pictures: PNG, JPEG, JPEG XL.
    Raster,
    /// Line drawings for CAD: DXF, DWG.
    Line,
    /// The model in 3D: IFC, OBJ, STL, glTF, U3D.
    Model,
    /// Tables: CSV, XLSX, ODS.
    Schedule,
    /// Coordination with others: BCF.
    Coordination,
}

/// How far along a format is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Stable,
    /// It writes files, but they have not been proven in the programs that read them.
    Experimental,
    /// Listed, not written yet: an export to it says so.
    Planned,
}

/// The kinds of content a format may take, in the order it prefers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Takes {
    /// A drawing laid on pages (a sheet, a plan, a section, a 3D view's picture, a schedule's table drawn).
    Drawing,
    /// A table's rows (a schedule).
    Table,
    /// The model, or what a 3D view shows of it.
    Model,
}

/// What kind of thing an export is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Plan,
    Section,
    Elevation,
    View3D,
    Sheet,
    Schedule,
    /// A reinforced member's detail drawing.
    RebarDetail,
    /// The columns drawn against the levels.
    ColumnSchedule,
    /// A drafting view: drawing of the project's own, showing no model.
    Drafting,
    /// The whole project.
    Project,
}

impl Kind {
    /// What a project calls it, in English: `{ViewType}` in a file name.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Plan => "Floor Plan",
            Kind::Section => "Section",
            Kind::Elevation => "Elevation",
            Kind::View3D => "3D View",
            Kind::Sheet => "Sheet",
            Kind::Schedule => "Schedule",
            Kind::RebarDetail => "Reinforcement Detail",
            Kind::ColumnSchedule => "Graphical Column Schedule",
            Kind::Drafting => "Drafting View",
            Kind::Project => "Project",
        }
    }

    /// What content it can be made into.
    pub fn gives(self) -> &'static [Takes] {
        match self {
            Kind::Plan | Kind::Section | Kind::Elevation | Kind::Sheet | Kind::RebarDetail | Kind::ColumnSchedule | Kind::Drafting => {
                &[Takes::Drawing]
            }
            Kind::View3D => &[Takes::Drawing, Takes::Model],
            Kind::Schedule => &[Takes::Table, Takes::Drawing],
            Kind::Project => &[Takes::Model],
        }
    }
}

/// What kind of export element `id` would be, if it is something that exports.
pub fn kind_of(m: &Model, id: Option<Id>) -> Option<Kind> {
    let Some(id) = id else { return Some(Kind::Project) };
    Some(match m.elements.get(id)? {
        Element::Level(_) | Element::PlanView(_) => Kind::Plan,
        // A reference section is a mark: what exports is the section it opens.
        Element::Section(v) if v.target.is_none() => Kind::Section,
        Element::Elevation(_) => Kind::Elevation,
        Element::View3D(_) => Kind::View3D,
        Element::Sheet(_) => Kind::Sheet,
        Element::Schedule(_) => Kind::Schedule,
        Element::RebarDetail(_) => Kind::RebarDetail,
        Element::ColumnSchedule(_) => Kind::ColumnSchedule,
        Element::DraftingView(_) => Kind::Drafting,
        _ => return None,
    })
}

/// A drawing ready to lay on pages: drawn at 1 : `n` on paper at [`crate::sheet::DENSITY`] px to the mm (its view's
/// `scale`), so a pixel is `n / scale` of its own mm; a sheet at 1 : 1 on its own paper.
pub struct Paged {
    pub drawing: Drawing,
    pub n: f64,
    pub own: Option<P2>,
    /// What a pixel of the drawing is in the model, for a plan, a section or an elevation: its frame's view, so a line format
    /// writes model millimetres where they are. None for a sheet and a schedule, whose pixels are the paper's.
    pub world: Option<crate::render::View>,
    /// The element each primitive draws, by place: its owner, or on a sheet the element in a viewport (which owns it for a pick).
    pub drawn: Vec<Option<Id>>,
    /// The category of each element drawn, for a line format's layers.
    pub categories: BTreeMap<Id, &'static str>,
    /// The imported CAD drawings a plan shows, from their own entities in the model's mm, so a line format writes them on
    /// their own layers and their text as text rather than as what the plan draws of them. Empty for other drawings.
    pub cad: Vec<CadDrawn>,
    /// The marks drawn that open a view and the views printed, for a format whose pages link to one another.
    pub links: links::Links,
}

/// One entity of an imported CAD drawing as a plan shows it: on its own layer, in the model's mm.
#[derive(Clone, Debug, PartialEq)]
pub struct CadDrawn {
    /// The element that places the drawing.
    pub owner: Id,
    pub layer: String,
    pub color: crate::render::Rgb,
    pub shape: CadShape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CadShape {
    /// A line or a ring, with its pen's width on paper (mm) and its dash and gap in the model's mm.
    Path {
        pts: Vec<P2>,
        closed: bool,
        pen: f64,
        dash: Option<[f64; 2]>,
    },
    Fill {
        rings: Vec<Vec<P2>>,
    },
    /// One line of lettering: its height in the model's mm, its angle in degrees, its alignment as the drawing gave it.
    Text {
        at: P2,
        height: f64,
        angle: f64,
        text: String,
        align: crate::dxf::Align,
    },
}

impl CadShape {
    /// Whether it may show in `b`, a view's extent in mm: its bounds meet it, so a line crossing the view with both ends
    /// outside stays (the writer keeps the whole shape; what the view cuts is the reader's).
    fn within(&self, [lo, hi]: [P2; 2]) -> bool {
        let pts: Vec<P2> = match self {
            CadShape::Path { pts, .. } => pts.clone(),
            CadShape::Fill { rings } => rings.iter().flatten().copied().collect(),
            CadShape::Text { at, .. } => vec![*at],
        };
        let min = |f: fn(&P2) -> f64| pts.iter().map(f).fold(f64::INFINITY, f64::min);
        let max = |f: fn(&P2) -> f64| pts.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
        min(|p| p.0) <= hi.0 && max(|p| p.0) >= lo.0 && min(|p| p.1) <= hi.1 && max(|p| p.1) >= lo.1
    }
}

/// A view's extent in the model's mm: its corners, the lowest and the highest.
fn extent_mm(v: &crate::render::View) -> [P2; 2] {
    let corners = [(0.0, 0.0), (v.width as f32, 0.0), (0.0, v.height as f32), (v.width as f32, v.height as f32)].map(|q| {
        let p = v.mm(q);
        P2(p.0, p.1)
    });
    let lo = P2(corners.iter().map(|p| p.0).fold(f64::INFINITY, f64::min), corners.iter().map(|p| p.1).fold(f64::INFINITY, f64::min));
    let hi =
        P2(corners.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max), corners.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max));
    [lo, hi]
}

/// The imported drawings view `id` of `m` shows (those that own something `drawn`), each entity it shows of them as
/// [`CadDrawn`]: less the layers the import or the view hides, and what lies outside `seen`, the view's extent in mm.
fn cad_drawn(m: &Model, id: Id, drawn: &[Option<Id>], seen: Option<[P2; 2]>) -> Vec<CadDrawn> {
    use crate::dxf::Shape;
    let look = crate::graphics::Look::of(m, id);
    let mut placed: Vec<Id> =
        drawn.iter().flatten().copied().filter(|id| matches!(m.elements.get(*id), Some(Element::CadImport(_)))).collect();
    placed.sort_unstable();
    placed.dedup();
    let pale = |v: u8| v + (255 - v) / 4 * 3;
    let mut out = Vec::new();
    for owner in placed {
        let Some(Element::CadImport(ci)) = m.elements.get(owner) else { continue };
        let Some(cad) = m.cads.get(&ci.cad) else { continue };
        let place = crate::model::cad_place(ci);
        let hidden = look.hidden_layers(&ci.cad);
        for ent in &cad.dxf().entities {
            if !cad.shows(ent, &ci.hidden) || hidden.is_some_and(|l| l.contains(&ent.layer)) {
                continue;
            }
            let mut color = cad.color(ent, ci.colors).unwrap_or(crate::render::Rgb(0, 0, 0));
            let shape = match &ent.shape {
                Shape::Text { at, height, angle, text, align, .. } => {
                    let height = height * ci.scale;
                    if !(height.is_finite() && height > 0.0) || text.trim().is_empty() {
                        continue;
                    }
                    vec![CadShape::Text { at: place(*at), height, angle: angle + ci.angle, text: text.clone(), align: *align }]
                }
                Shape::Point(_) => continue,
                Shape::Fill { rings, solid } => {
                    let rings: Vec<Vec<P2>> = rings.iter().map(|r| r.iter().map(|p| place(*p)).collect()).collect();
                    // A patterned hatch as the plan draws it: filled pale.
                    if !*solid {
                        color = crate::render::Rgb(pale(color.0), pale(color.1), pale(color.2));
                    }
                    vec![CadShape::Fill { rings }]
                }
                shape => {
                    let dash = cad.dash(ent).map(|[a, b]| [a * ci.scale, b * ci.scale]).filter(|[a, b]| *a > 0.0 && *b > 0.0);
                    let pen = cad.pen(ent).mm();
                    crate::cad::paths(shape)
                        .into_iter()
                        .map(|(pts, closed)| CadShape::Path { pts: pts.iter().map(|p| place(*p)).collect(), closed, pen, dash })
                        .collect()
                }
            };
            out.extend(shape.into_iter().filter(|s| seen.is_none_or(|b| s.within(b))).map(|shape| CadDrawn {
                owner,
                layer: ent.layer.clone(),
                color,
                shape,
            }));
        }
    }
    out
}

/// The category of each element in `drawn`.
fn categories(m: &Model, drawn: &[Option<Id>]) -> BTreeMap<Id, &'static str> {
    // A title block on a sheet is on a layer of its own, `titleblock`, as its project parameters' category is.
    drawn.iter().flatten().filter_map(|id| Some((*id, m.parameter_category(m.elements.get(*id)?)))).collect()
}

impl Paged {
    /// Its size in its own mm (a plan's, the model's).
    pub fn extent(&self) -> P2 {
        let v = self.drawing.view;
        let e = P2(f64::from(v.width) / v.scale * self.n, f64::from(v.height) / v.scale * self.n);
        // On paper of its own it is that paper: its whole pixels round the paper's edge up by less than one (Letter's 215.9 mm
        // is 1080 px at 5 to the mm, 216 mm), which is no second page.
        let px = self.n / v.scale;
        match self.own {
            Some(p) if (e.0 - p.0).abs() <= px && (e.1 - p.1).abs() <= px => p,
            _ => e,
        }
    }

    /// What of it lies inside `region`, two opposite corners in its own coordinates (a plan's model mm, a section's along its
    /// line and up, a sheet's paper mm): cut there, each point where it was ([`Drawing::cropped`]).
    pub fn cropped(&self, region: [f64; 4]) -> Result<Paged, String> {
        if !region.iter().all(|v| v.is_finite()) {
            return Err(format!("`region` is two corners, four numbers, not {region:?}"));
        }
        let map = self.world.unwrap_or(self.drawing.view);
        let (a, b) = (map.px(P2(region[0], region[1])), map.px(P2(region[2], region[3])));
        let (w, h) = (self.drawing.view.width as f32, self.drawing.view.height as f32);
        let lo = (a.0.min(b.0).max(0.0), a.1.min(b.1).max(0.0));
        let hi = (a.0.max(b.0).min(w), a.1.max(b.1).min(h));
        if hi.0 - lo.0 < 1.0 || hi.1 - lo.1 < 1.0 {
            return Err("the region holds nothing of the view: it lies outside it, or has no size".to_string());
        }
        let (drawing, from) = self.drawing.cropped(lo, hi);
        let drawn = from.iter().map(|i| self.drawn.get(*i).copied().flatten()).collect();
        Ok(Paged {
            drawing,
            n: self.n,
            own: self.own,
            world: self.world.map(|v| v.cropped(lo, hi)),
            drawn,
            categories: self.categories.clone(),
            cad: match self.world.map(|v| v.cropped(lo, hi)) {
                Some(v) => self.cad.iter().filter(|c| c.shape.within(extent_mm(&v))).cloned().collect(),
                None => Vec::new(),
            },
            links: self.links.clone(),
        })
    }

    /// How it lies on the pages `setup` asks for.
    pub fn layout(&self, setup: &page::PageSetup) -> Result<page::Layout, String> {
        page::layout(setup, self.extent(), self.n, self.own)
    }

    /// Where a page of `layout` puts it: paper mm to its pixel, its pixel (0, 0) from the page's top left corner, and the
    /// printable area it is cut to.
    pub fn place(&self, layout: &page::Layout, tile: &page::Tile) -> crate::pdf::Place {
        let unit = self.n / self.drawing.view.scale;
        let m = layout.margin;
        crate::pdf::Place {
            k: layout.factor * unit,
            at: P2(m - tile.at.0 * layout.factor, m - tile.at.1 * layout.factor),
            clip: Some([m, m, layout.paper.0 - 2.0 * m, layout.paper.1 - 2.0 * m]),
        }
    }
}

/// The photos in a table's cells, each with its row and column.
pub type InTable = Vec<((usize, usize), crate::texture::Picture)>;

/// What a writer is given, made of a source.
pub enum Content {
    /// Boxed: a drawing's display list is far bigger than the others.
    Drawing(Box<Paged>),
    /// A schedule's table, the units its file is written in (the project's), and the photos it shows.
    Table(Box<crate::schedule::Table>, crate::schedule::FileUnits, InTable),
    /// The model as its links make it, and the 3D view it is seen through, if it is one's.
    Model { model: Arc<Model>, view: Option<Id> },
}

/// One source made ready for a writer: its content, its name, and the kind it is.
pub struct Prepared {
    pub title: String,
    pub kind: Kind,
    pub content: Content,
}

/// What a writer makes: a file's bytes, and the words put after its name when one source makes several (a page's number).
#[derive(Debug)]
pub struct Out {
    pub suffix: Option<String>,
    pub bytes: Vec<u8>,
}

/// What the writers are asked to do besides the page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub page: page::PageSetup,
    /// A JPEG's quality, 1 to 100; none, 90.
    pub quality: Option<u8>,
    /// Where an IFC file's coordinates have their origin: internal (the default), base, survey or shared.
    pub ifc_origin: crate::ifc::Origin,
    /// The elements selected, by GUID: what a BCF topic is about.
    pub selected: Vec<crate::ids::Guid>,
    /// A PDF's own: an archive standard, its version, pages as pictures, cut marks, and the document's title and author.
    pub pdf: crate::pdf::Settings,
}

/// What a running export is told and asked.
pub struct Ctx<'a> {
    /// Whether to stop: asked between files and pages, so it stops soon after.
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
    /// Where it is: steps done of the steps there are, and what it is on now.
    pub progress: &'a (dyn Fn(usize, usize, &str) + Sync),
}

impl Ctx<'static> {
    /// One that is never stopped and tells no one.
    pub fn quiet() -> Ctx<'static> {
        Ctx { cancelled: &|| false, progress: &|_, _, _| {} }
    }
}

/// A file type the project can be exported as.
pub trait Format: Send + Sync {
    /// Its id, which commands and saved export sets name it by: `pdf`, `ifc4`, `dxf`.
    fn id(&self) -> &'static str;
    /// What the dialog lists it as.
    fn label(&self) -> &'static str;
    /// The extension of the files it writes, without the dot.
    fn extension(&self) -> &'static str;
    fn family(&self) -> Family;
    fn status(&self) -> Status {
        Status::Stable
    }
    /// The content it takes, in the order it prefers.
    fn takes(&self) -> &'static [Takes];
    /// Whether it can put several sources in one file (a PDF's pages); otherwise each is a file of its own.
    fn combines(&self) -> bool {
        false
    }
    /// Whether it lays drawings on pages, so the page setup applies.
    fn paged(&self) -> bool {
        false
    }
    /// The files of `items`, one or more (a picture a page). `items` is one, unless the format [`combines`](Format::combines).
    fn write(&self, items: &[Prepared], options: &Options, ctx: &Ctx) -> Result<Vec<Out>, String>;
}

/// The formats a session can export to: the built-in ones, and any an app registers.
#[derive(Clone)]
pub struct Registry {
    formats: Vec<Arc<dyn Format>>,
}

impl Default for Registry {
    fn default() -> Registry {
        Registry { formats: builtin() }
    }
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.formats.iter().map(|x| x.id())).finish()
    }
}

impl Registry {
    /// `format` added, or put in the place of the one of its id.
    pub fn register(&mut self, format: Arc<dyn Format>) {
        match self.formats.iter_mut().find(|f| f.id() == format.id()) {
            Some(slot) => *slot = format,
            None => self.formats.push(format),
        }
    }

    pub fn all(&self) -> &[Arc<dyn Format>] {
        &self.formats
    }

    /// The format of id `name`, or the first ready one that writes files with that extension (`ifc` is IFC4), whatever the
    /// case and with or without its dot.
    pub fn find(&self, name: &str) -> Result<&Arc<dyn Format>, String> {
        let name = name.trim().trim_start_matches('.').to_ascii_lowercase();
        let ready = |f: &&Arc<dyn Format>| f.status() != Status::Planned;
        self.formats
            .iter()
            .find(|f| f.id() == name)
            .or_else(|| self.formats.iter().filter(ready).find(|f| f.extension() == name))
            .or_else(|| self.formats.iter().find(|f| f.extension() == name))
            .ok_or_else(|| {
                let ids: Vec<&str> = self.formats.iter().map(|f| f.id()).collect();
                format!("`{name}` isn't a format this exports to; there are: {}", ids.join(", "))
            })
    }
}

/// What a source makes for a format that takes `takes`: its drawing, table or model. `project` is the project itself, what a
/// model's writer is given (a writer that wants its links' elements too asks `link::seen`); `m` is it as its links make it,
/// what its views draw.
pub fn prepare(project: &Arc<Model>, m: &Arc<Model>, id: Option<Id>, takes: Takes) -> Result<Prepared, String> {
    prepare_with_projection(project, m, id, takes, false)
}

/// Like [`prepare`], with optional projected edge tracing for sheets. Enable only for vector PDF.
pub fn prepare_with_projection(
    project: &Arc<Model>,
    m: &Arc<Model>,
    id: Option<Id>,
    takes: Takes,
    vector_edges: bool,
) -> Result<Prepared, String> {
    let kind = kind_of(m, id).ok_or_else(|| match id {
        Some(id) => format!("element {id} isn't a view, a sheet or a schedule to export"),
        None => "nothing to export".to_string(),
    })?;
    let title = title(m, id, kind);
    let content = match (takes, id) {
        (Takes::Model, _) => Content::Model { model: project.clone(), view: id.filter(|_| kind == Kind::View3D) },
        (Takes::Table, Some(id)) => match m.elements.get(id) {
            Some(Element::Schedule(sc)) => {
                let t = crate::schedule::groups::laid_out(m, sc, crate::schedule::as_printed(m, sc, crate::schedule::table(m, sc)?));
                let photos = crate::photos::in_table(m, &t);
                Content::Table(Box::new(t), crate::schedule::FileUnits::of(m), photos)
            }
            _ => return Err(format!("{title} has no table to write")),
        },
        (Takes::Drawing, Some(id)) if kind == Kind::Sheet => {
            let own = m.sheet_paper(id);
            let edges = if vector_edges { crate::sheet::Edges::Traced } else { crate::sheet::Edges::Pictured };
            let (drawing, traced) = crate::sheet::draw_with_projection(m, id, edges)
                .map_err(|viewport| format!("viewport {viewport} exceeded the projected edge trace budget"))?
                .ok_or_else(|| format!("sheet {title} can't be drawn"))?;
            let mut drawn = drawing.owners.clone();
            for (i, element) in traced {
                if let Some(d) = drawn.get_mut(i) {
                    *d = Some(element);
                }
            }
            let categories = categories(m, &drawn);
            let links = links::Links::of(m, id, kind, &drawing, &drawn);
            Content::Drawing(Box::new(Paged { drawing, n: 1.0, own, world: None, drawn, categories, cad: Vec::new(), links }))
        }
        (Takes::Drawing, Some(id)) => {
            // A schedule keeps its own size; a view is drawn at its scale.
            let n = if kind == Kind::Schedule { 1.0 } else { crate::graphics::scale_of(m, id) };
            let n = if n.is_finite() && n > 0.0 { n } else { 100.0 };
            let drawing = crate::sheet::draw_view(m, id, n).ok_or_else(|| format!("{title} has nothing to draw"))?;
            let world = match kind {
                Kind::Plan | Kind::Section | Kind::Elevation => crate::sheet::framing_alone(m, id, n),
                _ => None,
            };
            let drawn = drawing.owners.clone();
            let categories = categories(m, &drawn);
            // A plan's imported drawings, from their own entities, for a line format.
            let cad = match (kind, world) {
                (Kind::Plan, Some(v)) => cad_drawn(m, id, &drawn, Some(extent_mm(&v))),
                _ => Vec::new(),
            };
            let links = links::Links::of(m, id, kind, &drawing, &drawn);
            Content::Drawing(Box::new(Paged { drawing, n, own: None, world, drawn, categories, cad, links }))
        }
        (_, None) => return Err("the whole project exports only as a model (IFC, glTF, OBJ, STL)".to_string()),
    };
    Ok(Prepared { title, kind, content })
}

/// What a source is called: a sheet's number and name, a view's name, the project's.
pub fn title(m: &Model, id: Option<Id>, kind: Kind) -> String {
    match (id, kind) {
        (Some(id), Kind::Sheet) => m.sheet(id).map(|s| format!("{} - {}", s.number, s.name)).unwrap_or_default(),
        (Some(id), _) => m.view_name(id).unwrap_or_default().to_string(),
        (None, _) => m.name.clone(),
    }
}

/// What a file name template's tokens stand for, for one source of a project.
pub struct ModelTokens<'a> {
    pub model: &'a Model,
    pub id: Option<Id>,
    pub format: &'a str,
    /// Seconds since 1970, UTC.
    pub now: u64,
    /// What a job adds, by name: a publishing set's `PrintSet` and `PublishSet`.
    pub extra: &'a BTreeMap<String, String>,
}

/// A parameter's value as a file name holds it: text as it is, a number without a needless fraction, Yes or No.
fn said(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => if *b { "Yes" } else { "No" }.to_string(),
        serde_json::Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{f:.0}"),
            _ => n.to_string(),
        },
        _ => String::new(),
    }
}

impl ModelTokens<'_> {
    /// The tokens every project has.
    pub const NAMES: [&'static str; 12] = [
        "ProjectName",
        "ViewName",
        "ViewType",
        "SheetNumber",
        "SheetName",
        "Level",
        "Scale",
        "Format",
        "Date",
        "Time",
        "PrintSet",
        "PublishSet",
    ];

    /// The tokens Project Information answers, by the names Revit gives its fields: `{Project Number}`, `{Client Name}`.
    pub fn information() -> Vec<&'static str> {
        crate::project_info::FIELDS.iter().map(|(_, label)| *label).collect()
    }

    /// The tokens the project's own parameters answer, by their names: those not taken by a token above.
    pub fn parameters(m: &Model) -> Vec<String> {
        let taken = |n: &str| Self::NAMES.contains(&n) || Self::information().contains(&n);
        m.parameters.keys().filter(|n| !taken(n) && !n.contains(['{', '}', '/', '\\'])).cloned().collect()
    }

    /// A project parameter's value: the source's own (or its type's), else the project's, in Project Information.
    fn parameter(&self, name: &str) -> Option<String> {
        let m = self.model;
        let p = m.parameters.get(name)?;
        let of = |id: Id| m.elements.get(id).and_then(|e| crate::parameters::value_of(m, e, name, p)).map(said).filter(|v| !v.is_empty());
        let own = self.id.and_then(of);
        Some(own.or_else(|| m.project_info().and_then(|(id, _)| of(id))).unwrap_or_default())
    }
}

impl naming::Tokens for ModelTokens<'_> {
    fn token(&self, name: &str) -> Option<String> {
        let m = self.model;
        let kind = kind_of(m, self.id);
        let sheet = self.id.and_then(|id| m.sheet(id));
        let (date, time) = naming::date_and_time(self.now);
        Some(match name {
            "ProjectName" => m.name.clone(),
            // A sheet's is its name: its number is `SheetNumber`'s.
            "ViewName" => match sheet {
                Some(s) => s.name.clone(),
                None => kind.map(|k| title(m, self.id, k)).unwrap_or_default(),
            },
            "ViewType" => kind.map(|k| k.name().to_string()).unwrap_or_default(),
            "SheetNumber" => sheet.map(|s| s.number.clone()).unwrap_or_default(),
            "SheetName" => sheet.map(|s| s.name.clone()).unwrap_or_default(),
            "Level" => self
                .id
                .and_then(|id| match m.elements.get(id) {
                    Some(Element::Level(l)) => Some(l.name.clone()),
                    Some(Element::PlanView(v)) => m.level(v.level).map(|l| l.name.clone()),
                    _ => None,
                })
                .unwrap_or_default(),
            "Scale" => match kind {
                Some(Kind::Plan | Kind::Section | Kind::Elevation | Kind::View3D | Kind::Drafting) => {
                    self.id.map(|id| format!("1-{}", crate::graphics::scale_of(m, id).round())).unwrap_or_default()
                }
                _ => String::new(),
            },
            "Format" => self.format.to_string(),
            "Date" => date,
            "Time" => time,
            "PrintSet" | "PublishSet" => self.extra.get(name).cloned().unwrap_or_default(),
            _ => {
                // Project Information's fields by their names, then the project's parameters by theirs.
                let field = crate::project_info::FIELDS.iter().find(|(_, label)| *label == name);
                return match field {
                    Some((key, _)) => {
                        let info = m.project_info();
                        let text = info.and_then(|(_, i)| i.get(key)).unwrap_or_default();
                        // An address has lines; a file name has one.
                        Some(text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", "))
                    }
                    None => self.parameter(name),
                };
            }
        })
    }

    fn names(&self) -> Vec<String> {
        let all = Self::NAMES.into_iter().chain(Self::information()).map(String::from);
        all.chain(Self::parameters(self.model)).collect()
    }
}

/// How the files of a job are put in folders under its folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Folders {
    /// All in the folder, as the template names them.
    #[default]
    Flat,
    /// A folder for each format (`PDF/`, `DWG/`).
    ByFormat,
}

/// One export of a job: a source (an element's id; none, the whole project) to a format (its id or extension).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    #[serde(default)]
    pub view: Option<Guid>,
    pub format: String,
}

/// Many exports at once.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Job {
    pub items: Vec<Item>,
    /// Where the files go; it is made if it isn't there.
    pub folder: PathBuf,
    /// The files' names ([`naming`]); none, `{SheetNumber} - {SheetName}` for a sheet, `{ViewName}` for a view and
    /// `{ProjectName}` for the project.
    pub name: Option<String>,
    pub folders: Folders,
    /// The name of the one file all of a format's sources go into, for formats that can hold several (PDF); none, a file
    /// each.
    pub combine: Option<String>,
    /// Whether a file already there is written over; otherwise the new one is numbered.
    pub overwrite: bool,
    pub options: Options,
    /// Trace the projected edges of placed sections and elevations in vector PDF sheets.
    pub vector_projected_edges: bool,
    /// Tokens of its own, by name, beside the project's: a publishing set's `PrintSet` and `PublishSet`.
    pub tokens: BTreeMap<String, String>,
}

/// A file a job wrote.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Written {
    pub path: PathBuf,
    pub format: String,
    /// What it is of.
    pub of: Vec<String>,
}

/// An export of a job that wrote nothing, and why.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Failed {
    pub of: String,
    pub format: String,
    pub error: String,
}

/// What a job did.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub written: Vec<Written>,
    pub failed: Vec<Failed>,
    /// Whether it was stopped before the end; what it wrote by then is whole and kept.
    pub cancelled: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub published: Vec<crate::publish::TimedEntry>,
}

/// The default file name template of a source of `kind`.
pub fn default_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Sheet => "{SheetNumber} - {SheetName}",
        Kind::Project => "{ProjectName}",
        _ => "{ViewName}",
    }
}

/// `bytes` written to `path` whole or not at all: to a file beside it first, then put in its place.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    // Made as any file is, readable as the user's umask lets: a temporary file's own are the owner's alone.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(std::fs::Permissions::from_mode(0o666));
    }
    let mut staged = builder.tempfile_in(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    staged.write_all(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    staged.persist(path).map_err(|e| format!("{}: {}", path.display(), e.error))?;
    Ok(())
}

/// The job's exports, written under its folder. A source that can't be exported is reported and the rest go on; the job
/// fails only when it can't start (no folder, an unknown format, a bad template).
/// `p` cut to `region`, when there is one and it is a drawing.
fn region(p: Prepared, region: Option<[f64; 4]>) -> Result<Prepared, String> {
    match (region, p.content) {
        (Some(r), Content::Drawing(paged)) => Ok(Prepared { content: Content::Drawing(Box::new(paged.cropped(r)?)), ..p }),
        (_, content) => Ok(Prepared { content, ..p }),
    }
}

/// One format and the sources it writes, together where it combines them.
type Group = (Arc<dyn Format>, Vec<Option<Id>>);

pub fn run(model: &Arc<Model>, registry: &Registry, job: &Job, ctx: &Ctx) -> Result<Report, String> {
    if job.items.is_empty() {
        return Err("there is nothing to export: `items` is empty".to_string());
    }
    if job.folder.as_os_str().is_empty() {
        return Err("`folder` is required: where the files go".to_string());
    }
    std::fs::create_dir_all(&job.folder).map_err(|e| format!("{}: {e}", job.folder.display()))?;
    let m = crate::link::seen(model);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // Each item as a format and a source, checked before anything is written.
    let mut work: Vec<(Arc<dyn Format>, Option<Id>)> = Vec::new();
    for item in &job.items {
        let format = registry.find(&item.format)?.clone();
        let id = match item.view {
            Some(g) => Some(m.elements.id(g).ok_or_else(|| format!("there's no element {g} to export"))?),
            None => None,
        };
        work.push((format, id));
    }
    let mut report = Report::default();
    let mut taken = BTreeSet::new();
    // Combined: each format that can, its sources together, in the order given.
    let mut groups: Vec<Group> = Vec::new();
    for (format, id) in work {
        match groups.iter_mut().find(|(f, _)| job.combine.is_some() && f.combines() && f.id() == format.id()) {
            Some((_, ids)) => ids.push(id),
            None => groups.push((format, vec![id])),
        }
    }
    let total = groups.iter().map(|(_, ids)| ids.len()).sum::<usize>();
    let mut done = 0;
    for (format, ids) in groups {
        if (ctx.cancelled)() {
            report.cancelled = true;
            break;
        }
        let combined = ids.len() > 1;
        let vector_edges = job.vector_projected_edges && format.id() == "pdf" && !job.options.pdf.raster;
        let mut prepared = Vec::new();
        for id in &ids {
            let what = kind_of(&m, *id).map_or_else(String::new, |k| title(&m, *id, k));
            (ctx.progress)(done, total, &format!("{what} ({})", format.label()));
            if (ctx.cancelled)() {
                report.cancelled = true;
                break;
            }
            match prepare_for_with_projection(model, &m, *id, format.as_ref(), vector_edges)
                .and_then(|p| region(p, job.options.page.region))
            {
                Ok(p) => prepared.push(p),
                Err(error) => report.failed.push(Failed { of: what, format: format.id().to_string(), error }),
            }
            done += 1;
        }
        if report.cancelled {
            break;
        }
        // Combined, one at a time otherwise.
        let batches: Vec<Vec<Prepared>> = if combined { vec![prepared] } else { prepared.into_iter().map(|p| vec![p]).collect() };
        for batch in batches.into_iter().filter(|b| !b.is_empty()) {
            if (ctx.cancelled)() {
                report.cancelled = true;
                break;
            }
            let of: Vec<String> = batch.iter().map(|p| p.title.clone()).collect();
            let template = match (&job.combine, combined, &job.name) {
                (Some(name), true, _) => name.clone(),
                (_, _, Some(name)) => name.clone(),
                (..) => default_name(batch.first().map_or(Kind::Project, |p| p.kind)).to_string(),
            };
            // The source of a lone one names it; a combined file's are many, so only the project's tokens mean anything.
            let id = if combined { None } else { batch_id(&m, &batch, &ids) };
            let tokens = ModelTokens { model: &m, id, format: format.label(), now, extra: &job.tokens };
            let mut path = naming::expand(&template, &tokens, format.extension())?;
            if job.folders == Folders::ByFormat {
                path = Path::new(&naming::safe(format.label())).join(path);
            }
            let outs = match format.write(&batch, &job.options, ctx) {
                Ok(outs) => outs,
                Err(error) => {
                    if (ctx.cancelled)() {
                        report.cancelled = true;
                        break;
                    }
                    report.failed.push(Failed { of: of.join(", "), format: format.id().to_string(), error });
                    continue;
                }
            };
            for out in outs {
                let path = match &out.suffix {
                    Some(suffix) => {
                        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                        path.with_file_name(format!("{stem} - {}.{}", naming::safe(suffix), format.extension()))
                    }
                    None => path.clone(),
                };
                let path = if job.overwrite {
                    taken.insert(path.to_string_lossy().to_lowercase());
                    path
                } else {
                    naming::unique(&job.folder, path, &mut taken)
                };
                let full = job.folder.join(&path);
                match write_file(&full, &out.bytes) {
                    Ok(()) => report.written.push(Written { path: full, format: format.id().to_string(), of: of.clone() }),
                    Err(error) => report.failed.push(Failed { of: of.join(", "), format: format.id().to_string(), error }),
                }
            }
        }
        if report.cancelled {
            break;
        }
    }
    (ctx.progress)(done, total, "");
    Ok(report)
}

/// The source a batch of one was prepared from, found by its title among the group's (a group that isn't combined is
/// prepared in order, skipping what failed).
fn batch_id(m: &Model, batch: &[Prepared], ids: &[Option<Id>]) -> Option<Id> {
    let p = batch.first()?;
    ids.iter().copied().find(|id| kind_of(m, *id) == Some(p.kind) && title(m, *id, p.kind) == p.title).flatten()
}

/// [`prepare`] in the first kind of content `format` takes that the source gives.
pub fn prepare_for(project: &Arc<Model>, m: &Arc<Model>, id: Option<Id>, format: &dyn Format) -> Result<Prepared, String> {
    prepare_for_with_projection(project, m, id, format, false)
}

fn prepare_for_with_projection(
    project: &Arc<Model>,
    m: &Arc<Model>,
    id: Option<Id>,
    format: &dyn Format,
    vector_edges: bool,
) -> Result<Prepared, String> {
    if format.status() == Status::Planned {
        return Err(format!("{} export isn't written yet", format.label()));
    }
    let kind = kind_of(m, id).ok_or_else(|| format!("element {} isn't a view, a sheet or a schedule to export", id.unwrap_or(0)))?;
    let takes = format.takes().iter().find(|t| kind.gives().contains(t)).ok_or_else(|| {
        format!("{} can't be written as {}: it takes {}", kind.name().to_lowercase(), format.label(), describe(format.takes()))
    })?;
    prepare_with_projection(project, m, id, *takes, vector_edges)
}

fn describe(takes: &[Takes]) -> String {
    let words: Vec<&str> = takes
        .iter()
        .map(|t| match t {
            Takes::Drawing => "views and sheets",
            Takes::Table => "schedules",
            Takes::Model => "the model or a 3D view",
        })
        .collect();
    words.join(" or ")
}
