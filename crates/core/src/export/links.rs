//! Links from page to page of a file: the head of a section's, an elevation's or a callout's mark goes to where the view it
//! opens is printed, on its sheet or on a page of its own.
//!
//! A writer knows nothing of views, so what a drawing says of them is taken with it, when it is made ([`Links::of`]): the
//! marks on it that open a view, and the views on it. Where a mark's head stands is read off what was drawn of it
//! ([`heads`]): the link is over the head whatever draws it, a built-in mark or an annotation family, and wherever its label
//! was moved.

use std::collections::BTreeMap;

use super::page::Layout;
use super::{Kind, Paged};
use crate::geom::P2;
use crate::model::{Element, Id, Model};
use crate::pdf::{Link, Place};
use crate::render::pick::bounds;
use crate::render::{Drawing, Prim};

/// The room round a mark's head that is clicked as it is, mm at the drawing's own size.
const ROUND: f64 = 1.0;
/// The least a link takes of the page across and down, mm: a head cut to less at the page's edge is no link.
const LEAST: f64 = 0.5;
/// The room shown above a view and left of it, once a link has gone to it, mm.
const ROOM: f64 = 5.0;

/// How a mark is drawn, so its head is told from the lines that run from it, which cross the drawing and are no link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A section's: its line, dashed, then a head at each end.
    Section,
    /// An elevation's: all of it is its head.
    Elevation,
    /// A callout's: the outline of its fragment and a leader, then its bubble.
    Callout,
}

impl Mark {
    /// The boxes of its heads, px, among `prims`, what is drawn of one mark.
    fn heads(self, prims: &[Prim]) -> Vec<[f32; 4]> {
        match self {
            Mark::Elevation => around(prims).into_iter().collect(),
            Mark::Callout => {
                let bubble = prims.iter().position(|p| !matches!(p, Prim::Line { .. }));
                bubble.and_then(|i| around(prims.get(i..)?)).into_iter().collect()
            }
            Mark::Section => {
                // More than one where something breaks the line.
                let line: Vec<&Vec<(f32, f32)>> = prims
                    .iter()
                    .map_while(|p| match p {
                        Prim::Line { pts, dash: Some(_), .. } => Some(pts),
                        _ => None,
                    })
                    .collect();
                let rest = prims.get(line.len()..).unwrap_or_default();
                let ends = (line.first().and_then(|l| l.first()), line.last().and_then(|l| l.last()));
                let (Some(a), Some(b)) = ends else { return around(rest).into_iter().collect() };
                let away = |[x0, y0, x1, y1]: [f32; 4], end: &(f32, f32)| ((x0 + x1) / 2.0 - end.0).hypot((y0 + y1) / 2.0 - end.1);
                let (start, end): (Vec<&Prim>, Vec<&Prim>) = rest.iter().partition(|p| away(bounds(p), a) <= away(bounds(p), b));
                [around(start), around(end)].into_iter().flatten().collect()
            }
        }
    }
}

/// The box round `prims`, px: left, top, right, bottom. None where they paint nothing.
fn around<'a>(prims: impl IntoIterator<Item = &'a Prim>) -> Option<[f32; 4]> {
    prims
        .into_iter()
        .map(bounds)
        .filter(|b| b.iter().all(|v| v.is_finite()) && b[0] <= b[2] && b[1] <= b[3])
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// What a drawing says of the project's views, for the links between a file's pages.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    /// The marks drawn on it that open a view, and that view.
    opens: BTreeMap<Id, (Mark, Id)>,
    /// The views it prints, each with its corners on the paper of the sheet it is on, mm; none for one printed by itself, which
    /// is all of the drawing.
    prints: Vec<(Id, Option<[P2; 4]>)>,
}

impl Links {
    /// What `drawing`, of source `id`, says of them; `drawn` is what each of its primitives draws.
    pub(crate) fn of(m: &Model, id: Id, kind: Kind, drawing: &Drawing, drawn: &[Option<Id>]) -> Links {
        // A mark's primitives follow one another: each run is looked up once.
        let mut runs: Vec<Id> = drawn.iter().flatten().copied().collect();
        runs.dedup();
        let opens = runs.into_iter().filter_map(|id| Some((id, opened(m, id)?))).collect();
        let prints = match kind {
            Kind::Sheet => drawing
                .frames
                .iter()
                .filter_map(|f| match m.elements.get(f.id) {
                    Some(Element::Viewport(v)) => Some((m.elements.id(v.view)?, Some(f.corners))),
                    _ => None,
                })
                .collect(),
            _ => vec![(id, None)],
        };
        Links { opens, prints }
    }
}

/// The view the mark of element `id` opens, and how the mark is drawn. None for what is no such mark.
fn opened(m: &Model, id: Id) -> Option<(Mark, Id)> {
    match m.elements.get(id)? {
        // A reference section opens the section it refers to.
        Element::Section(v) => Some((Mark::Section, v.target.map_or(Some(id), |t| m.elements.id(t))?)),
        Element::Elevation(_) => Some((Mark::Elevation, id)),
        // A reference callout opens the drafting view it refers to.
        Element::DetailView(v) => Some((Mark::Callout, v.target.map_or(Some(id), |t| m.elements.id(t))?)),
        _ => None,
    }
}

/// The heads of the marks on `paged`, each a box in its pixels (left, top, right, bottom), and the view it opens.
pub(crate) fn heads(paged: &Paged) -> Vec<(Id, [f32; 4])> {
    let d = &paged.drawing;
    // On a sheet, the viewport too: the plans of two levels side by side both have a section's mark.
    let who = |i: usize| (d.owners.get(i).copied().flatten(), paged.drawn.get(i).copied().flatten());
    let round = (ROUND * crate::sheet::DENSITY) as f32;
    let mut out = Vec::new();
    let mut from = 0;
    while from < d.prims.len() {
        let one = who(from);
        let to = (from + 1..d.prims.len()).find(|i| who(*i) != one).unwrap_or(d.prims.len());
        if let Some((mark, view)) = one.1.and_then(|id| paged.links.opens.get(&id)) {
            let boxes = mark.heads(d.prims.get(from..to).unwrap_or_default());
            out.extend(boxes.into_iter().map(|[x0, y0, x1, y1]| (*view, [x0 - round, y0 - round, x1 + round, y1 + round])));
        }
        from = to;
    }
    out
}

/// Where a view is printed in a file.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot<'a> {
    /// The page, from 0, and the point of it a little above the view and left of it, mm from the page's top left corner.
    page: usize,
    at: P2,
    /// What that page prints: `A102 - Sections`.
    title: &'a str,
    /// On a sheet, not by itself.
    sheet: bool,
}

/// Where each view is printed among a file's sources: its title, its drawing and the pages that takes, in the file's order. A
/// view both on a sheet and by itself is found on its sheet.
pub(crate) fn printed<'a>(sources: impl IntoIterator<Item = (&'a str, &'a Paged, &'a Layout)>) -> BTreeMap<Id, Spot<'a>> {
    let mut out: BTreeMap<Id, Spot<'a>> = BTreeMap::new();
    let mut first = 0;
    for (title, paged, layout) in sources {
        let view = &paged.drawing.view;
        for (id, corners) in &paged.links.prints {
            let sheet = corners.is_some();
            let whole = [0.0, 0.0, view.width as f32, view.height as f32];
            let b = corners.map_or(whole, |c| {
                let c = c.map(|p| view.px(p));
                let (xs, ys) = (c.map(|p| p.0), c.map(|p| p.1));
                let least = |v: [f32; 4]| v.into_iter().fold(f32::INFINITY, f32::min);
                let most = |v: [f32; 4]| v.into_iter().fold(f32::NEG_INFINITY, f32::max);
                [least(xs), least(ys), most(xs), most(ys)]
            });
            // Of a drawing tiled across pages, the first that shows some of it.
            let found = layout.pages.iter().enumerate().find_map(|(i, tile)| Some((i, on_page(&paged.place(layout, tile), b)?)));
            let Some((i, [x, y, ..])) = found else { continue };
            if out.get(id).is_none_or(|old| sheet && !old.sheet) {
                out.insert(*id, Spot { page: first + i, at: P2((x - ROOM).max(0.0), (y - ROOM).max(0.0)), title, sheet });
            }
        }
        first += layout.pages.len();
    }
    out
}

/// The links of a page that prints its drawing in `place`: each of `heads` it shows whose view is `printed`.
pub(crate) fn links(heads: &[(Id, [f32; 4])], place: &Place, printed: &BTreeMap<Id, Spot<'_>>) -> Vec<Link> {
    heads
        .iter()
        .filter_map(|(view, b)| {
            let spot = printed.get(view)?;
            Some(Link { area: on_page(place, *b)?, page: spot.page, at: spot.at, says: spot.title.to_string() })
        })
        .collect()
}

/// What a page that prints a drawing in `place` shows of the box `b` of its pixels: left, top, width and height, mm from the page's
/// top left corner. None when that is nothing to click.
fn on_page(place: &Place, [x0, y0, x1, y1]: [f32; 4]) -> Option<[f64; 4]> {
    let across = |v: f32| place.at.0 + f64::from(v) * place.k;
    let down = |v: f32| place.at.1 + f64::from(v) * place.k;
    let [left, top, width, height] = place.clip.unwrap_or([0.0, 0.0, f64::INFINITY, f64::INFINITY]);
    let (x0, x1) = (across(x0).max(left), across(x1).min(left + width));
    let (y0, y1) = (down(y0).max(top), down(y1).min(top + height));
    (x1 - x0 >= LEAST && y1 - y0 >= LEAST).then_some([x0, y0, x1 - x0, y1 - y0])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::engine::Session;
    use crate::export::page::{PageSetup, Pages, Scale};
    use crate::export::{Content, Prepared, Takes, prepare};

    /// A house, a section across it and an elevation of its south side; sheet A101 with its plan, A102 with the section and A103
    /// with the elevation.
    fn project() -> Session {
        let mut s = Session::new();
        s.script(
            r#"wall {"points": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "closed": true}
            section {"name": "Cut", "start": [-2000, 3000], "end": [10000, 3000]}
            elevation {"facing": "south", "name": "Front"}
            sheet {"number": "A101", "name": "Plans", "title_block": "none"}
            place {"sheet": "A101", "view": "Level 1", "scale": 50}
            sheet {"number": "A102", "name": "Sections", "title_block": "none"}
            place {"sheet": "A102", "view": "Cut", "scale": 50, "at": [200, 150]}
            sheet {"number": "A103", "name": "Elevations", "title_block": "none"}
            place {"sheet": "A103", "view": "Front", "scale": 50}"#,
        )
        .unwrap();
        s
    }

    fn sheet(s: &Session, number: &str) -> Prepared {
        source(s, s.model.sheet_numbered(number).unwrap())
    }

    fn source(s: &Session, id: Id) -> Prepared {
        prepare(&s.model, &s.model, Some(id), Takes::Drawing).unwrap()
    }

    fn paged(p: &Prepared) -> &Paged {
        let Content::Drawing(paged) = &p.content else { panic!("{} has no drawing", p.title) };
        paged
    }

    /// The links on each page of a file of `sources`, laid out by `setup`.
    fn pages(sources: &[Prepared], setup: &PageSetup) -> Vec<Vec<Link>> {
        let layouts: Vec<Layout> = sources.iter().map(|p| paged(p).layout(setup).unwrap()).collect();
        let printed = printed(sources.iter().zip(&layouts).map(|(p, l)| (p.title.as_str(), paged(p), l)));
        let on = |(p, l): (&Prepared, &Layout)| {
            let heads = heads(paged(p));
            l.pages.iter().map(|tile| links(&heads, &paged(p).place(l, tile), &printed)).collect::<Vec<_>>()
        };
        sources.iter().zip(&layouts).flat_map(on).collect()
    }

    #[test]
    fn a_marks_head_goes_to_the_sheet_its_view_is_on() {
        let s = project();
        let file = pages(&[sheet(&s, "A101"), sheet(&s, "A102"), sheet(&s, "A103")], &PageSetup::default());
        let to = |page: usize| file[0].iter().filter(|l| l.page == page).collect::<Vec<_>>();
        // A section's mark has a head at each end of its line, an elevation's is one.
        assert_eq!((to(1).len(), to(2).len(), file[0].len()), (2, 1, 3), "{:?}", file[0]);
        assert!(to(1).iter().all(|l| l.says == "A102 - Sections") && to(2)[0].says == "A103 - Elevations");
        // Over the heads alone: the line between them, 240 mm on the paper, is the plan's to read.
        assert!(to(1).iter().all(|l| l.area[2] < 60.0 && l.area[3] < 60.0), "{:?}", to(1));
        // To the section on its sheet, a little above it and left of it, not to the paper's corner.
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(v) if v.at == P2(200.0, 150.0)).then_some(*id));
        let [corner, ..] = crate::sheet::corners(&s.model, vp.unwrap()).unwrap();
        let at = to(1)[0].at;
        assert!((at.0 - (corner.0 - ROOM)).abs() < 0.5 && (at.1 - (297.0 - corner.1 - ROOM)).abs() < 0.5, "{at:?}, not by {corner:?}");
        // A section's sheet has no mark that opens another.
        assert!(file[1].is_empty(), "{:?}", file[1]);
    }

    #[test]
    fn a_view_that_isnt_in_the_file_has_no_link() {
        let s = project();
        let file = pages(&[sheet(&s, "A101"), sheet(&s, "A103")], &PageSetup::default());
        assert_eq!(file[0].iter().map(|l| l.page).collect::<Vec<_>>(), [1], "the elevation's alone");
        assert!(pages(&[sheet(&s, "A101")], &PageSetup::default())[0].is_empty());
    }

    #[test]
    fn a_view_by_itself_is_gone_to_unless_its_sheet_is_there() {
        let s = project();
        let (plan, cut) = (s.model.view_named("Level 1").unwrap(), s.model.view_named("Cut").unwrap());
        let file = pages(&[source(&s, plan), source(&s, cut)], &PageSetup::default());
        assert!(file[0].len() == 2 && file[0].iter().all(|l| l.page == 1 && l.says == "Cut"), "{:?}", file[0]);
        let file = pages(&[source(&s, plan), source(&s, cut), sheet(&s, "A102")], &PageSetup::default());
        assert!(file[0].len() == 2 && file[0].iter().all(|l| l.page == 2 && l.says == "A102 - Sections"), "{:?}", file[0]);
    }

    #[test]
    fn a_callouts_bubble_goes_to_its_detail_and_a_reference_ones_to_the_drafting_view_it_refers_to() {
        let mut s = project();
        s.script(
            r#"detail_view {"parent": "Level 1", "region": [[-300, -300], [700, 700]], "name": "Corner", "scale": 5}
            drafting_view {"name": "Typical", "scale": 5}
            detail_line {"view": "Typical", "start": [0, 0], "end": [500, 0]}
            detail_view {"parent": "Level 1", "region": [[7300, 5300], [8300, 6300]], "drafting": "Typical"}
            sheet {"number": "A104", "name": "Details", "title_block": "none"}
            place {"sheet": "A104", "view": "D-01 Corner", "at": [150, 150]}
            sheet {"number": "A105", "name": "Typical details", "title_block": "none"}
            place {"sheet": "A105", "view": "Typical", "at": [150, 150]}"#,
        )
        .unwrap();
        let file = pages(&[sheet(&s, "A101"), sheet(&s, "A104"), sheet(&s, "A105")], &PageSetup::default());
        assert_eq!(file[0].iter().map(|l| l.page).collect::<Vec<_>>(), [1, 2], "{:?}", file[0]);
        // The bubble, 8 mm across, not the outline of the fragment, 20 mm on this paper.
        assert!(file[0].iter().all(|l| (8.0..12.0).contains(&l.area[2]) && (8.0..12.0).contains(&l.area[3])), "{:?}", file[0]);
    }

    #[test]
    fn a_reference_sections_heads_go_to_the_section_it_refers_to() {
        let mut s = project();
        s.script(r#"section {"target": "Cut", "start": [5000, -2000], "end": [5000, 8000]}"#).unwrap();
        let file = pages(&[sheet(&s, "A101"), sheet(&s, "A102")], &PageSetup::default());
        assert_eq!(file[0].iter().map(|l| l.page).collect::<Vec<_>>(), [1; 4], "the section's two heads and the mark's: {:?}", file[0]);
        assert!(file[0].iter().all(|l| l.says == "A102 - Sections" && l.at == file[0][0].at), "{:?}", file[0]);
    }

    #[test]
    fn a_smaller_page_and_a_tiled_one_have_their_links_where_the_heads_are() {
        let s = project();
        let sources = || [sheet(&s, "A101"), sheet(&s, "A102")];
        // Two A3 sheets on A4 paper: every link as much smaller as the drawing, and inside the page.
        let full = pages(&sources(), &PageSetup::default());
        let fitted = pages(&sources(), &PageSetup { paper: Some("A4".into()), scale: Scale::Fit, ..PageSetup::default() });
        for (l, whole) in fitted[0].iter().zip(&full[0]) {
            assert!((l.area[2] / whole.area[2] - 0.707).abs() < 0.01, "{l:?}, not {whole:?} on a smaller page");
            assert!(l.area[0] >= 0.0 && l.area[0] + l.area[2] <= 297.0 && l.area[1] + l.area[3] <= 210.0);
        }
        // Tiled across A4 pages, each head is a link on the page that shows it, to the page that shows the section's corner.
        let tiled = PageSetup { paper: Some("A4".into()), margin: 5.0, ..PageSetup::default() };
        let count = paged(&sources()[0]).layout(&tiled).unwrap().pages.len();
        let file = pages(&sources(), &tiled);
        assert!(count > 1 && file.len() == 2 * count);
        assert!(file[..count].iter().flatten().count() >= 2);
        assert!(file[..count].iter().flatten().all(|l| l.page >= count && l.page < file.len()));
        // The page the section is on left out, there is nothing to go to.
        let first = PageSetup { pages: Some(Pages::Range([1, 1])), ..tiled };
        let away = P2(400.0, 280.0);
        let mut s = project();
        let vp = s.model.elements.iter().find_map(|(id, e)| matches!(e, Element::Viewport(v) if v.at == P2(200.0, 150.0)).then_some(*id));
        s.execute("modify", &json!({"id": vp.unwrap(), "at": away, "scale": 1000})).unwrap();
        assert!(pages(&[sheet(&s, "A101"), sheet(&s, "A102")], &first)[0].is_empty());
    }

    #[test]
    fn a_region_of_a_sheet_keeps_the_links_of_what_it_shows() {
        let s = project();
        let whole = sheet(&s, "A101");
        let [west, east] = {
            let mut heads: Vec<[f32; 4]> =
                heads(paged(&whole)).into_iter().filter(|(v, _)| s.model.view_named("Cut") == Some(*v)).map(|(_, b)| b).collect();
            heads.sort_by(|a, b| a[0].total_cmp(&b[0]));
            [heads[0], heads[1]]
        };
        // The paper's west half.
        let half = paged(&whole).cropped([0.0, 0.0, 210.0, 297.0]).unwrap();
        let there = heads(&half);
        assert!(there.iter().any(|(_, b)| (b[0] - west[0]).abs() < 0.5), "{there:?}");
        assert!(there.iter().all(|(_, b)| b[2] < east[0]), "{there:?}");
    }
}
