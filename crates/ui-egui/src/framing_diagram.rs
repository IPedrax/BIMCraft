//! A framing type's picture in its Type Properties, of what it frames ([`On`]): a framed wall in elevation, a window and a
//! door in it, a floor in plan, with a stair's opening and a partition on it, a roof in plan, with a skylight, or the contour of
//! a framing system, with an opening, where it lays joists and nothing round the opening. Each kind of
//! member is drawn where it stands (studs, plates, kings, jacks, headers; joists, rims, trimmers; rafters, a ridge), as many
//! and as thick as the type's settings make them, so a change shows as it is typed. A click on a member picks it, and the rows
//! of the type's settings that member is built by light up in the list beside it.

use bimcraft_core::framing::{FramingType, Layout, Role, beams};
use bimcraft_core::geom::P2;
use bimcraft_core::model::{Element, FramingSystem, Id, Model, SystemKind};
use bimcraft_i18n::msg;
use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::lang::t;
use crate::style::pal;

/// What a framing type frames: walls, floors, roofs or the contours of framing systems, each with the settings that build it and a
/// picture of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum On {
    #[default]
    Walls,
    Floors,
    Roofs,
    /// A framing system's own contour: joists at a spacing, cut at its openings, with no rim, trimmer or header.
    Contours,
}

impl On {
    /// What a rule is given to, each with a tab of its own in the rule's window. A framing system's contour is no such thing: a
    /// rule opened from one shows what its contour takes, and no tabs.
    pub(crate) const TABS: [(On, &str); 3] = [(On::Walls, "Walls"), (On::Floors, msg!("Floors")), (On::Roofs, msg!("Roofs"))];

    /// The roles its members have, the first the one there are most of.
    pub(crate) fn roles(self) -> &'static [Role] {
        match self {
            On::Walls => &[
                Role::Stud,
                Role::BottomPlate,
                Role::TopPlate,
                Role::King,
                Role::Jack,
                Role::Cripple,
                Role::Header,
                Role::Sill,
                Role::Blocking,
            ],
            On::Floors => &[Role::Joist, Role::Rim, Role::Trimmer, Role::Header, Role::Blocking],
            On::Roofs => &[Role::Rafter, Role::Ridge, Role::Rim, Role::Trimmer, Role::Header, Role::Blocking],
            On::Contours => &[Role::Joist],
        }
    }

    /// What element `e` has framed, if it can be.
    fn of_element(m: &Model, e: &Element) -> Option<On> {
        match e {
            Element::Wall(_) => Some(On::Walls),
            Element::Floor(_) => Some(On::Floors),
            Element::Roof(_) => Some(On::Roofs),
            Element::FramingSystem(sys) => Some(On::of_system(m, sys)),
            _ => None,
        }
    }

    /// What framing type `name` frames: `elements` it was opened from, else the types and then the elements framed by it, else
    /// what the systems that follow it are on. One nothing uses frames walls.
    pub(crate) fn of(m: &Model, name: &str, elements: &[Id]) -> On {
        let picked = elements.iter().filter_map(|id| m.elements.get(*id)).find_map(|e| On::of_element(m, e));
        let types = || {
            let by = |f: &Option<String>| f.as_deref() == Some(name);
            let walls = m.types.wall.values().any(|t| by(&t.framing)).then_some(On::Walls);
            let floors = || m.types.floor.values().any(|t| by(&t.framing)).then_some(On::Floors);
            let roofs = || m.types.roof.values().any(|t| by(&t.framing)).then_some(On::Roofs);
            walls.or_else(floors).or_else(roofs)
        };
        let framed = || {
            m.elements.values().find_map(|e| match e {
                Element::Floor(f) if f.framing.as_deref() == Some(name) => Some(On::Floors),
                Element::Roof(r) if r.framing.as_deref() == Some(name) => Some(On::Roofs),
                Element::FramingSystem(sys) if sys.rule.framing_type.as_deref() == Some(name) => Some(On::of_system(m, sys)),
                _ => None,
            })
        };
        picked.or_else(types).or_else(framed).unwrap_or_default()
    }

    /// What framing system `sys` frames: a floor as its framing works it out only where the floor is framed, else its contour.
    pub(crate) fn of_system(m: &Model, sys: &FramingSystem) -> On {
        let framed = || {
            let host = sys.host.and_then(|g| m.elements.id(g));
            host.is_some_and(|id| matches!(bimcraft_core::framing::of(m, id), Ok(Some(_))))
        };
        match On::of_kind(sys.kind) {
            On::Floors if !framed() => On::Contours,
            on => on,
        }
    }

    /// What framing systems of `kind` frame.
    pub(crate) fn of_kind(kind: SystemKind) -> On {
        match kind {
            SystemKind::Wall => On::Walls,
            SystemKind::Joists => On::Floors,
            SystemKind::Rafters => On::Roofs,
            SystemKind::Manual => On::Contours,
        }
    }

    /// Whether the setting `key` of a framing type builds it: a contour's joists take no size, species or grade to be written with.
    pub(crate) fn takes(self, key: &str) -> bool {
        self != On::Contours || !matches!(key, "size" | "species" | "grade")
    }
}

/// A kind of member the picture shows, or an opening's rough opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Stud,
    TopPlate,
    BottomPlate,
    King,
    Jack,
    Header,
    Cripple,
    Sill,
    Blocking,
    Window,
    Door,
    /// A floor's.
    Joist,
    Rim,
    Partition,
    /// A roof's.
    Rafter,
    Ridge,
    EaveBoard,
    /// A floor's and a roof's: beside an opening and across its ends, between the joists or the rafters, and the opening.
    Trimmer,
    CrossHeader,
    Bridging,
    Opening,
}

impl Part {
    /// What it's called, on hover and under the picture.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Part::Stud => msg!("Stud"),
            Part::TopPlate => msg!("Top Plate"),
            Part::BottomPlate => msg!("Bottom Plate"),
            Part::King => msg!("King Stud"),
            Part::Jack => msg!("Jack Stud"),
            Part::Header => msg!("Header"),
            Part::Cripple => msg!("Cripple Stud"),
            Part::Sill => msg!("Sill"),
            Part::Blocking => msg!("Blocking"),
            Part::Window => msg!("Window Rough Opening"),
            Part::Door => msg!("Door Rough Opening"),
            Part::Joist => msg!("Joist"),
            Part::Rim => msg!("Rim Joist"),
            Part::Partition => msg!("Partition Along the Joists"),
            Part::Rafter => msg!("Rafter"),
            Part::Ridge => msg!("Ridge Board"),
            Part::EaveBoard => msg!("Eave Board"),
            Part::Trimmer => msg!("Trimmer"),
            Part::CrossHeader => msg!("Header"),
            Part::Bridging => msg!("Bridging"),
            Part::Opening => msg!("Opening"),
        }
    }

    /// Whether it is no member but a place for one: an opening, or a partition stood on a floor.
    fn place(self) -> bool {
        matches!(self, Part::Window | Part::Door | Part::Opening | Part::Partition)
    }

    /// The labels of the settings rows it is built by, as the list shows them (English; the caller translates).
    pub(crate) fn rows(self) -> &'static [&'static str] {
        match self {
            Part::Stud => &[msg!("Spacing"), msg!("Thickness"), msg!("Depth"), msg!("Layout"), msg!("Material"), msg!("Stock Lengths")],
            Part::TopPlate => &[msg!("Top Plates"), msg!("Thickness")],
            Part::BottomPlate => &[msg!("Bottom Plates"), msg!("Thickness")],
            Part::King => &[msg!("Kings"), msg!("Thickness")],
            Part::Jack => &[msg!("Jacks"), msg!("Thickness")],
            Part::Header => &[msg!("Headers")],
            Part::Cripple => &[msg!("Spacing"), msg!("Thickness")],
            Part::Sill => &[msg!("Sill Plates"), msg!("Thickness")],
            Part::Blocking => &[msg!("Blocking Heights"), msg!("Thickness")],
            Part::Window => &[msg!("Window Rough Opening: Added Width"), msg!("Window Rough Opening: Added Height")],
            Part::Door => &[msg!("Door Rough Opening: Added Width"), msg!("Door Rough Opening: Added Height")],
            Part::Joist | Part::Rafter => &[
                msg!("Spacing"),
                msg!("Thickness"),
                msg!("Depth"),
                msg!("Layout"),
                msg!("Lap at Supports"),
                msg!("Material"),
                msg!("Stock Lengths"),
            ],
            Part::Rim | Part::EaveBoard => &[msg!("Rim Joists and Eave Boards"), msg!("Thickness")],
            Part::Partition => &[msg!("Joists Under Partitions")],
            Part::Ridge => &[msg!("Ridge Board"), msg!("Thickness")],
            Part::Trimmer | Part::CrossHeader | Part::Opening => &[msg!("Trimmer and Header Plies"), msg!("Thickness")],
            Part::Bridging => &[msg!("Bridging Spacing"), msg!("Thickness")],
        }
    }
}

/// How the picture draws its wall: how long (mm; as tall as a storey, `TALL`), how many times thicker than they are its members
/// are (true to scale a 2x would be a hairline, so a little thicker, but each in proportion: thicknesses, plies, spacing,
/// depths and rough openings are all the type's, so a change to any shows), and where along it the window's and the door's
/// middles are.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scale {
    pub(crate) long: f64,
    pub(crate) thicker: f64,
    pub(crate) window_at: f64,
    pub(crate) door_at: f64,
}

/// What the dialog shows: a wall long enough for a run of studs each side of the window and the door.
pub(crate) const SCALE: Scale = Scale { long: 6000.0, thicker: 1.75, window_at: 2100.0, door_at: 4300.0 };
const TALL: f64 = 2700.0;
/// The floor and the roof the pictures show in plan, from edge to edge along the joists and from eave to eave over the ridge:
/// long enough that a bridging row stands where one is usual.
const FLOOR: f64 = 4200.0;
const ROOF: f64 = 5200.0;
/// The openings in them (across the joists, then along them), and where about the middle of each is ([`over_a_member`]).
const STAIR: [f64; 2] = [1100.0, 1900.0];
const SKYLIGHT: [f64; 2] = [900.0, 1000.0];
const STAIR_AT: [f64; 2] = [1900.0, 2300.0];
const SKYLIGHT_AT: [f64; 2] = [1900.0, 1250.0];
/// Where along the floor a partition stands on it, and how thick it is.
const PARTITION: (f64, f64) = (4700.0, 100.0);
/// The window's and the door's sizes, their rough openings adding the type's to them; the window's sill height.
const WINDOW: (f64, f64, f64) = (1200.0, 1200.0, 900.0);
const DOOR: (f64, f64) = (900.0, 2100.0);
/// The most of one kind drawn, past which the type says more than a picture can.
const MOST: u32 = 6;

/// The picture's members as framing type `t` lays them out: each a kind and its rectangle `[x0, z0, x1, z1]`, mm along the wall
/// and up from its base. The rough openings first, so a member over one is what a click there takes.
#[cfg(test)]
pub(crate) fn layout(t: &FramingType) -> Vec<(Part, [f64; 4])> {
    layout_in(t, SCALE)
}

pub(crate) fn layout_in(t: &FramingType, sc: Scale) -> Vec<(Part, [f64; 4])> {
    let long = sc.long;
    let th = t.thickness.clamp(10.0, 120.0) * sc.thicker;
    let count = |n: u32| f64::from(n.min(MOST));
    let bottom = count(t.bottom_plates) * th;
    let top = TALL - count(t.top_plates) * th;
    let (kings, jacks) = (count(t.kings), count(t.jacks));
    // A header for a rough opening `wide`: the first whose Up To holds it, else the last; on edge it shows its depth, flat its
    // plies stacked.
    let header = |wide: f64| {
        let h = t.headers.iter().find(|h| h.up_to.is_none_or(|u| wide <= u)).or(t.headers.last());
        h.map_or((th, 1), |h| if h.flat { (th, h.plies.clamp(1, MOST)) } else { (h.depth.clamp(th, 600.0), 1) })
    };
    let mut out = Vec::new();
    // The rough openings: the window's over its sill, the door's from the floor; neither up into its header's room.
    let rough = |(w, h): (f64, f64), add: [f64; 2], z0: f64, mid: f64| {
        let w = (w + add[0]).clamp(300.0, 1600.0);
        let (depth, plies) = header(w);
        let z1 = (z0 + h + add[1]).min(top - depth * f64::from(plies) - th);
        [mid - w / 2.0, z0, mid + w / 2.0, z1.max(z0 + 300.0)]
    };
    let window = rough((WINDOW.0, WINDOW.1), t.window_rough, WINDOW.2, sc.window_at);
    let door = rough(DOOR, t.door_rough, 0.0, sc.door_at);
    out.push((Part::Window, window));
    out.push((Part::Door, door));
    // The plates: the bottom ones cut across the door's rough opening, under its jacks either side.
    for i in 0..t.bottom_plates.min(MOST) {
        let z = f64::from(i) * th;
        out.push((Part::BottomPlate, [0.0, z, door[0], z + th]));
        out.push((Part::BottomPlate, [door[2], z, long, z + th]));
    }
    for i in 0..t.top_plates.min(MOST) {
        let z = top + f64::from(i) * th;
        out.push((Part::TopPlate, [0.0, z, long, z + th]));
    }
    // Each opening's kings outside its jacks, its header on them, cripples over it on the grid, and the window's sill and the
    // cripples under it.
    let grid = grid(t, th, long);
    let mut zones = Vec::new();
    for (ro, sill) in [(window, true), (door, false)] {
        let (x0, x1) = (ro[0] - jacks * th, ro[2] + jacks * th);
        for i in 0..t.jacks.min(MOST) {
            let k = f64::from(i);
            out.push((Part::Jack, [ro[0] - (k + 1.0) * th, bottom, ro[0] - k * th, ro[3]]));
            out.push((Part::Jack, [ro[2] + k * th, bottom, ro[2] + (k + 1.0) * th, ro[3]]));
        }
        for i in 0..t.kings.min(MOST) {
            let k = f64::from(i);
            out.push((Part::King, [x0 - (k + 1.0) * th, bottom, x0 - k * th, top]));
            out.push((Part::King, [x1 + k * th, bottom, x1 + (k + 1.0) * th, top]));
        }
        let (depth, plies) = header(ro[2] - ro[0]);
        for i in 0..plies {
            let z = ro[3] + depth * f64::from(i);
            out.push((Part::Header, [x0, z, x1, z + depth]));
        }
        let over = ro[3] + depth * f64::from(plies);
        let sills = if sill { count(t.sill_plates) } else { 0.0 };
        for i in 0..t.sill_plates.min(MOST).min(if sill { MOST } else { 0 }) {
            let z = ro[1] - f64::from(i + 1) * th;
            out.push((Part::Sill, [ro[0], z, ro[2], z + th]));
        }
        for &x in grid.iter().filter(|x| **x - th / 2.0 > ro[0] && **x + th / 2.0 < ro[2]) {
            if top - over > th {
                out.push((Part::Cripple, [x - th / 2.0, over, x + th / 2.0, top]));
            }
            if sill && ro[1] - sills * th - bottom > th {
                out.push((Part::Cripple, [x - th / 2.0, bottom, x + th / 2.0, ro[1] - sills * th]));
            }
        }
        zones.push((x0 - kings * th, x1 + kings * th));
    }
    // The studs on the grid, but where an opening's framing stands, and one at each end.
    let clear = |x: f64| zones.iter().all(|(a, b)| x + th / 2.0 <= *a || x - th / 2.0 >= *b);
    let mut studs: Vec<f64> = grid.into_iter().filter(|x| clear(*x)).collect();
    studs.extend([th / 2.0, long - th / 2.0]);
    studs.sort_by(f64::total_cmp);
    studs.dedup_by(|a, b| (*a - *b).abs() < th);
    for &x in &studs {
        out.push((Part::Stud, [x - th / 2.0, bottom, x + th / 2.0, top]));
    }
    // A row of blocking at each height, flat between each two full-height members not an opening apart.
    let mut uprights: Vec<[f64; 2]> = studs.iter().map(|x| [x - th / 2.0, x + th / 2.0]).collect();
    uprights.extend(out.iter().filter(|(p, _)| *p == Part::King).map(|(_, r)| [r[0], r[2]]));
    uprights.sort_by(|a, b| a[0].total_cmp(&b[0]));
    for &z in t.blocking.iter().take(MOST as usize).filter(|z| **z > bottom + th && **z < top - th) {
        for pair in uprights.windows(2) {
            let (a, b) = (pair[0][1], pair[1][0]);
            if b - a > th && zones.iter().all(|(z0, z1)| b <= *z0 || a >= *z1) {
                out.push((Part::Blocking, [a, z - th / 2.0, b, z + th / 2.0]));
            }
        }
    }
    out
}

/// The stud grid's centres along a picture's wall `long` mm, as the type lays it out: from its start, its end or its middle,
/// `spacing` apart (no closer than two members, so a picture's grid never runs solid).
fn grid(t: &FramingType, th: f64, long: f64) -> Vec<f64> {
    let step = t.spacing.max(2.0 * th).max(100.0);
    let from = match t.layout {
        Layout::Start => 0.0,
        Layout::End => long,
        Layout::Centre => long / 2.0,
    };
    let back = (from / step).floor();
    (0..=((long / step).ceil() as i64 + 1)).map(|i| from - back * step + step * i as f64).filter(|x| *x > th && *x < long - th).collect()
}

/// Where along a picture's floor or roof the middle of an opening `wide` stands: on the member of the type's grid nearest `at`
/// that leaves it, with its trimmers, within `room`. What the opening cuts then lies the same on both its sides at any spacing:
/// a tail beside the trimmers of one side only would read as one trimmer more there. `at` where the grid has none for it.
fn over_a_member(t: &FramingType, at: f64, wide: f64, [from, to]: [f64; 2]) -> f64 {
    let th = t.thickness.clamp(10.0, 120.0) * SCALE.thicker;
    let half = wide / 2.0 + f64::from(t.trimmers.clamp(1, MOST)) * th;
    let mut on = grid(t, th, SCALE.long);
    on.retain(|x| x - half >= from + th && x + half <= to - th);
    on.into_iter().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())).unwrap_or(at)
}

/// The most rows of bridging drawn, however close they are asked for.
const MOST_ROWS: f64 = 12.0;

/// The joists or the rafters of a bay `[from, to]` along them, on the type's grid across it, one at each end of it, and what
/// `opening` in it does to them: trimmers beside it, headers across its ends, those between cut there. `row` is where a row of
/// bridging stands along each, over the length between supports the type allows without one.
fn bay(t: &FramingType, kind: Part, [from, to]: [f64; 2], opening: Option<[f64; 4]>) -> Vec<(Part, [f64; 4])> {
    let th = t.thickness.clamp(10.0, 120.0) * SCALE.thicker;
    let long = SCALE.long;
    let plies = f64::from(t.trimmers.clamp(1, MOST)) * th;
    let mut out = Vec::new();
    let mut at = grid(t, th, long);
    at.retain(|x| *x >= 1.5 * th && *x <= long - 1.5 * th);
    at.extend([th / 2.0, long - th / 2.0]);
    at.sort_by(f64::total_cmp);
    // What is left between two members for a piece across them.
    let mut clear: Vec<[f64; 2]> = at.windows(2).map(|w| [w[0] + th / 2.0, w[1] - th / 2.0]).collect();
    if let Some([x0, y0, x1, y1]) = opening {
        let (left, right) = (x0 - plies, x1 + plies);
        out.push((Part::Opening, [x0, y0, x1, y1]));
        at.retain(|x| x + th / 2.0 <= left || x - th / 2.0 >= right || (x - th / 2.0 >= x0 && x + th / 2.0 <= x1));
        for x in at.iter().filter(|x| **x > x0 && **x < x1) {
            for [a, b] in [[from, y0 - plies], [y1 + plies, to]] {
                if b - a > th {
                    out.push((kind, [x - th / 2.0, a, x + th / 2.0, b]));
                }
            }
        }
        at.retain(|x| *x < x0 || *x > x1);
        for ply in 0..t.trimmers.clamp(1, MOST) {
            let k = f64::from(ply) * th;
            out.push((Part::Trimmer, [left + k, from, left + k + th, to]));
            out.push((Part::Trimmer, [x1 + k, from, x1 + k + th, to]));
            out.push((Part::CrossHeader, [x0, y0 - plies + k, x1, y0 - plies + k + th]));
            out.push((Part::CrossHeader, [x0, y1 + k, x1, y1 + k + th]));
        }
        clear.retain(|[a, b]| *b <= left || *a >= right);
    }
    for x in &at {
        out.push((kind, [x - th / 2.0, from, x + th / 2.0, to]));
    }
    if t.bridging > 0.0 {
        let spans = ((to - from) / t.bridging).ceil().clamp(1.0, MOST_ROWS);
        for row in 1..spans as u32 {
            let y = from + (to - from) * f64::from(row) / spans;
            out.extend(clear.iter().filter(|[a, b]| b - a > 1.0).map(|[a, b]| (Part::Bridging, [*a, y - th / 2.0, *b, y + th / 2.0])));
        }
    }
    out
}

/// The picture of a floor in plan as framing type `t` lays its members out: `[x0, y0, x1, y1]`, mm across the joists and along
/// them. What isn't a member comes first, so a member over it is what a click there takes.
pub(crate) fn layout_floor(t: &FramingType) -> Vec<(Part, [f64; 4])> {
    let th = t.thickness.clamp(10.0, 120.0) * SCALE.thicker;
    let edge = if t.rim { th } else { 0.0 };
    let ([w, l], [x, y], (at, thick)) = (STAIR, STAIR_AT, PARTITION);
    let x = over_a_member(t, x, w, [0.0, at - thick / 2.0 - th / 2.0]);
    let mut out = bay(t, Part::Joist, [edge, FLOOR - edge], Some([x - w / 2.0, y - l / 2.0, x + w / 2.0, y + l / 2.0]));
    if t.under_partitions {
        let pair = [at - thick / 2.0, at + thick / 2.0].map(|x| [x - th / 2.0, x + th / 2.0]);
        // As a floor's: a joist of the grid that would overlap one of the pair is left out.
        out.retain(|(p, r)| *p != Part::Joist || pair.iter().all(|[a, b]| r[2] <= *a || r[0] >= *b));
        out.extend(pair.map(|[a, b]| (Part::Joist, [a, edge, b, FLOOR - edge])));
    }
    out.insert(0, (Part::Partition, [at - thick / 2.0, edge, at + thick / 2.0, FLOOR - edge]));
    if t.rim {
        out.push((Part::Rim, [0.0, 0.0, SCALE.long, th]));
        out.push((Part::Rim, [0.0, FLOOR - th, SCALE.long, FLOOR]));
    }
    out
}

/// The picture of a framing system's contour as framing type `t` lays joists across it, by the core's own [`beams::lines`]: each
/// cut at the opening, and nothing round it.
pub(crate) fn layout_contour(t: &FramingType) -> Vec<(Part, [f64; 4])> {
    let th = t.thickness.clamp(10.0, 120.0) * SCALE.thicker;
    let ring = |[x0, y0, x1, y1]: [f64; 4]| vec![P2(x0, y0), P2(x1, y0), P2(x1, y1), P2(x0, y1)];
    // Up the picture, as a floor's: no closer than two members, so it never runs solid.
    let spacing = t.spacing.max(2.0 * th).max(100.0);
    let grid = beams::Grid {
        include_edges: true,
        spacing_rule: Default::default(),
        width: th,
        spacing,
        layout: t.layout,
        direction: 90.0,
        start: None,
        end: None,
    };
    let across = |holes: &[Vec<P2>]| beams::lines(&ring([0.0, 0.0, SCALE.long, FLOOR]), holes, &grid).unwrap_or_default();
    let ([w, l], [x, y]) = (STAIR, STAIR_AT);
    // Its opening is over one of them, so what it cuts is the same on both its sides.
    let clear = w / 2.0 + 2.0 * th..SCALE.long - w / 2.0 - 2.0 * th;
    let near = across(&[]).into_iter().map(|line| line.station).filter(|s| clear.contains(s));
    let x = near.min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs())).unwrap_or(x);
    let opening = [x - w / 2.0, y - l / 2.0, x + w / 2.0, y + l / 2.0];
    let joist = |line: beams::Line| (Part::Joist, [line.station - th / 2.0, line.start.1, line.station + th / 2.0, line.end.1]);
    std::iter::once((Part::Opening, opening)).chain(across(&[ring(opening)]).into_iter().map(joist)).collect()
}

/// The picture of a gable roof in plan, its ridge across the middle of it, as [`layout_floor`]'s.
pub(crate) fn layout_roof(t: &FramingType) -> Vec<(Part, [f64; 4])> {
    let th = t.thickness.clamp(10.0, 120.0) * SCALE.thicker;
    let eave = if t.rim { th } else { 0.0 };
    let ridge = if t.ridge { th / 2.0 } else { 0.0 };
    let ([w, l], [x, y]) = (SKYLIGHT, SKYLIGHT_AT);
    let x = over_a_member(t, x, w, [0.0, SCALE.long]);
    let mut out = bay(t, Part::Rafter, [eave, ROOF / 2.0 - ridge], Some([x - w / 2.0, y - l / 2.0, x + w / 2.0, y + l / 2.0]));
    out.extend(bay(t, Part::Rafter, [ROOF / 2.0 + ridge, ROOF - eave], None));
    if t.ridge {
        out.push((Part::Ridge, [0.0, ROOF / 2.0 - ridge, SCALE.long, ROOF / 2.0 + ridge]));
    }
    if t.rim {
        out.push((Part::EaveBoard, [0.0, 0.0, SCALE.long, th]));
        out.push((Part::EaveBoard, [0.0, ROOF - th, SCALE.long, ROOF]));
    }
    out
}

/// A kind's name, short, as the picture labels its members.
fn short(p: Part) -> &'static str {
    match p {
        Part::Stud => msg!("Stud"),
        Part::TopPlate => msg!("Top Plate"),
        Part::BottomPlate => msg!("Bottom Plate"),
        Part::King => msg!("King"),
        Part::Jack => msg!("Jack"),
        Part::Header => msg!("Header"),
        Part::Cripple => msg!("Cripple"),
        Part::Sill => msg!("Sill"),
        Part::Blocking => msg!("Blocking"),
        Part::Window | Part::Door => "",
        Part::Partition => msg!("Partition"),
        _ => p.name(),
    }
}

/// Where a floor's or a roof's labels go and their leaders start, as [`labels`] gives a wall's: over the picture what its far
/// edge has, under it what its near one has.
fn plan_labels(parts: &[(Part, Rect)]) -> Vec<(Part, bool, Pos2)> {
    let all = |kind: Part| parts.iter().filter(move |(p, _)| *p == kind).map(|(_, r)| *r);
    let plan = parts.iter().fold(Rect::NOTHING, |b, (_, r)| b.union(*r));
    let point = |x: f32, y: f32| pos2(plan.left() + plan.width() * x, plan.top() + plan.height() * y);
    // The one of a kind nearest a place in the picture, and the point of it that is.
    let near = |kind: Part, x: f32, y: f32| {
        let q = point(x, y);
        all(kind).map(|r| r.clamp(q)).min_by(|a, b| a.distance(q).total_cmp(&b.distance(q)))
    };
    let wanted = [
        (Part::Rim, true, 0.08, 0.0),
        (Part::EaveBoard, true, 0.08, 0.0),
        (Part::Trimmer, true, 0.28, 0.12),
        (Part::Ridge, true, 0.5, 0.5),
        (Part::Partition, true, 0.8, 0.2),
        (Part::Joist, false, 0.08, 0.85),
        (Part::Rafter, false, 0.08, 0.85),
        (Part::CrossHeader, false, 0.32, 0.8),
        (Part::Bridging, false, 0.6, 0.6),
    ];
    wanted.into_iter().filter_map(|(kind, top, x, y)| Some((kind, top, near(kind, x, y)?))).collect()
}

/// Where each kind's label goes, in the margin over the wall (`true`) or under it, and the point of its member its leader
/// starts from, `parts` in the picture's pixels: each kind's member picked where the labels spread along the wall (the bottom
/// plate at its start, the window's king left of it and its jack right of it, a stud towards the wall's end, the door's
/// header), so few leaders cross. A kind none of is laid out has no label.
fn labels(parts: &[(Part, Rect)]) -> Vec<(Part, bool, Pos2)> {
    let all = |kind: Part| parts.iter().filter(move |(p, _)| *p == kind).map(|(_, r)| *r);
    let wall = parts.iter().fold(Rect::NOTHING, |b, (_, r)| b.union(*r));
    // The one of a kind nearest a fraction of the way along the wall.
    let near = |kind: Part, along: f32| {
        let x = wall.left() + wall.width() * along;
        all(kind).min_by(|a, b| (a.center().x - x).abs().total_cmp(&(b.center().x - x).abs()))
    };
    let window = parts.iter().find(|(p, _)| *p == Part::Window).map(|(_, r)| *r);
    let door = parts.iter().find(|(p, _)| *p == Part::Door).map(|(_, r)| *r);
    let beside = |kind: Part, of: Option<Rect>, left: bool| {
        let of = of?;
        let side = |r: &Rect| if left { r.center().x < of.left() } else { r.center().x > of.right() };
        all(kind).filter(side).min_by(|a, b| (a.center().x - of.center().x).abs().total_cmp(&(b.center().x - of.center().x).abs()))
    };
    let over = |kind: Part, of: Option<Rect>| {
        let of = of?;
        all(kind).find(|r| r.center().x > of.left() && r.center().x < of.right())
    };
    let up = |r: Rect, k: f32| pos2(r.center().x, r.bottom() - r.height() * k);
    let mut out = Vec::new();
    let mut put = |kind: Part, top: bool, at: Option<Pos2>| {
        if let Some(at) = at {
            out.push((kind, top, at));
        }
    };
    put(Part::TopPlate, true, all(Part::TopPlate).next().map(|r| pos2(r.left() + r.width() * 0.06, r.top())));
    put(Part::Cripple, true, over(Part::Cripple, window).filter(|r| window.is_some_and(|w| r.bottom() <= w.top())).map(|r| r.center()));
    put(Part::Header, true, over(Part::Header, door).or_else(|| all(Part::Header).next()).map(|r| r.center()));
    put(Part::Blocking, true, near(Part::Blocking, 0.9).map(|r| r.center()));
    put(Part::BottomPlate, false, all(Part::BottomPlate).next().map(|r| pos2(r.left() + r.width() * 0.06, r.bottom())));
    put(Part::King, false, beside(Part::King, window, true).map(|r| up(r, 0.25)));
    put(Part::Sill, false, all(Part::Sill).next().map(|r| r.center()));
    put(Part::Jack, false, beside(Part::Jack, window, false).map(|r| up(r, 0.25)));
    put(Part::Stud, false, near(Part::Stud, 0.92).map(|r| up(r, 0.25)));
    out
}

/// The picture in `ui`, `width` wide, of `framing`, a framing type as typed so far, `on` what it frames; a click picks a
/// member, its label or an opening, another on nothing lets it go. Whether `picked` changed.
pub(crate) fn show(ui: &mut Ui, width: f32, framing: &FramingType, on: On, picked: &mut Option<Part>) -> bool {
    show_in(ui, width, framing, on, picked, SCALE)
}

pub(crate) fn show_in(ui: &mut Ui, width: f32, framing: &FramingType, on: On, picked: &mut Option<Part>, sc: Scale) -> bool {
    let (pad, row) = (4.0, 13.0);
    let k = (width - 2.0 * pad) / sc.long as f32;
    // A row of labels over the wall, two under it.
    let (over, under_rows) = (row + 6.0, 2.0 * row + 6.0);
    let (tall, laid) = match on {
        On::Walls => (TALL, layout_in(framing, sc)),
        On::Floors => (FLOOR, layout_floor(framing)),
        On::Roofs => (ROOF, layout_roof(framing)),
        On::Contours => (FLOOR, layout_contour(framing)),
    };
    let height = tall as f32 * k + 2.0 * pad + over + under_rows;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let wall =
        Rect::from_min_max(pos2(rect.left() + pad, rect.top() + pad + over), pos2(rect.right() - pad, rect.bottom() - pad - under_rows));
    let at = |p: [f64; 4]| {
        let x = |v: f64| wall.left() + v as f32 * k;
        let y = |v: f64| wall.bottom() - v as f32 * k;
        Rect::from_min_max(pos2(x(p[0]), y(p[3])), pos2(x(p[2]), y(p[1])))
    };
    let parts: Vec<(Part, Rect)> = laid.into_iter().map(|(p, r)| (p, at(r))).collect();
    let painter = ui.painter_at(rect);
    let font = egui::FontId::proportional(10.0);
    let ink = pal().text;
    // The labels laid out first, so a click or a hover on one is its kind's: left to right in their rows, none over another.
    let mut placed: Vec<(Part, Rect, Pos2)> = Vec::new();
    let mut ends = [wall.left(); 3];
    let mut wanted = if on == On::Walls { labels(&parts) } else { plan_labels(&parts) };
    wanted.sort_by(|a, b| a.2.x.total_cmp(&b.2.x));
    for (kind, top, anchor) in wanted {
        let size = painter.layout_no_wrap(t(short(kind)).to_string(), font.clone(), ink).size();
        let rows: &[usize] = if top { &[0] } else { &[1, 2] };
        let x = (anchor.x - size.x / 2.0).clamp(rect.left() + 1.0, rect.right() - size.x - 1.0);
        // The first row it fits in where it wants to be, else the one it is least pushed along in.
        let Some(&r) = rows.iter().find(|r| ends[**r] + 6.0 <= x).or_else(|| rows.iter().min_by(|a, b| ends[**a].total_cmp(&ends[**b])))
        else {
            continue;
        };
        let x = x.max(ends[r] + 6.0).min(rect.right() - size.x - 1.0);
        let y = match r {
            0 => rect.top() + pad,
            1 => wall.bottom() + 5.0,
            _ => wall.bottom() + 5.0 + row,
        };
        let label = Rect::from_min_size(pos2(x, y), size);
        ends[r] = label.right();
        placed.push((kind, label, anchor));
    }
    let under = |q: Pos2| {
        placed
            .iter()
            .find(|(_, r, _)| r.expand(2.0).contains(q))
            .map(|(p, ..)| *p)
            .or_else(|| parts.iter().rev().find(|(_, r)| r.expand(1.0).contains(q)).map(|(p, _)| *p))
    };
    let hovered = response.hover_pos().and_then(under);
    painter.rect_filled(rect, 4.0, pal().surface);
    let wood = Color32::from_rgb(214, 160, 96);
    let edge = Color32::from_rgb(110, 70, 34);
    for (part, r) in &parts {
        let lit = *picked == Some(*part);
        let over = hovered == Some(*part);
        match part {
            place if place.place() => {
                let fill = if lit {
                    pal().accent.gamma_multiply(0.25)
                } else if over {
                    pal().hover.gamma_multiply(0.15)
                } else {
                    pal().panel
                };
                painter.rect_filled(*r, 0.0, fill);
                if lit || over {
                    painter.rect_stroke(*r, 0.0, Stroke::new(1.5, pal().accent), StrokeKind::Inside);
                } else if *part == Part::Partition {
                    painter.rect_stroke(*r, 0.0, Stroke::new(0.75, pal().muted), StrokeKind::Inside);
                }
            }
            _ => {
                let fill = if lit {
                    pal().accent
                } else if over {
                    wood.gamma_multiply(0.7)
                } else {
                    wood
                };
                painter.rect_filled(*r, 0.0, fill);
                painter.rect_stroke(*r, 0.0, Stroke::new(0.75, edge), StrokeKind::Inside);
            }
        }
    }
    // The contour and its opening, which no member runs along.
    if on == On::Contours {
        for r in std::iter::once(wall).chain(parts.iter().filter(|(p, _)| *p == Part::Opening).map(|(_, r)| *r)) {
            let edge = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            painter.extend(egui::Shape::dashed_line(&edge, Stroke::new(1.0, pal().muted), 5.0, 3.0));
        }
    }
    // Each label, small, outside the members, and a thin leader from it to the member it names.
    for (kind, label, anchor) in &placed {
        let lit = *picked == Some(*kind) || hovered == Some(*kind);
        let colour = if lit { pal().accent } else { ink };
        let foot = if label.bottom() <= wall.top() {
            pos2(label.center().x, label.bottom() + 1.0)
        } else {
            pos2(label.center().x, label.top() - 1.0)
        };
        painter.line_segment([foot, *anchor], Stroke::new(0.75, colour.gamma_multiply(0.7)));
        painter.circle_filled(*anchor, 1.5, colour);
        painter.text(label.left_top(), egui::Align2::LEFT_TOP, t(short(*kind)), font.clone(), colour);
    }
    let response = match hovered {
        Some(p) => response.on_hover_text(t(p.name())),
        None => response,
    };
    let was = *picked;
    if response.clicked() {
        *picked = response.interact_pointer_pos().and_then(under);
    }
    let shown = picked.map_or_else(|| t("Click a member to see what sets it").to_string(), |p| t(p.name()).to_string());
    ui.label(egui::RichText::new(shown).small().color(pal().muted));
    was != *picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use bimcraft_core::framing::Header;

    fn count(t: &FramingType, kind: Part) -> usize {
        layout(t).iter().filter(|(p, _)| *p == kind).count()
    }

    #[test]
    fn the_picture_follows_the_types_spacing_plates_kings_jacks_headers_and_thickness() {
        let us = FramingType::american(None);
        let studs = count(&us, Part::Stud);
        let wide = FramingType { spacing: 609.6, ..us.clone() };
        assert!(count(&wide, Part::Stud) < studs, "24 in apart: fewer studs than at 16");
        assert_eq!(count(&FramingType { top_plates: 1, ..us.clone() }, Part::TopPlate), 1);
        assert_eq!(count(&FramingType { top_plates: 3, ..us.clone() }, Part::TopPlate), 3);
        assert_eq!(count(&FramingType { kings: 2, jacks: 2, ..us.clone() }, Part::King), 8, "two each side of two openings");
        assert_eq!(count(&FramingType { jacks: 2, ..us.clone() }, Part::Jack), 8);
        assert_eq!(count(&FramingType { sill_plates: 2, ..us.clone() }, Part::Sill), 2);
        let width = |t: &FramingType| layout(t).iter().find(|(p, _)| *p == Part::Stud).map_or(0.0, |(_, r)| r[2] - r[0]);
        let kvh = FramingType::european(None);
        assert!(width(&kvh) > width(&us), "60 mm studs drawn thicker than 38s");
        let header = |t: &FramingType| layout(t).iter().filter(|(p, _)| *p == Part::Header).map(|(_, r)| r[3] - r[1]).fold(0.0, f64::max);
        let deep = FramingType { headers: vec![Header { up_to: None, depth: 300.0, plies: 2, flat: false, size: None }], ..us.clone() };
        let shallow = FramingType { headers: vec![Header { up_to: None, depth: 140.0, plies: 2, flat: false, size: None }], ..us.clone() };
        assert!(header(&deep) > header(&shallow), "a deeper header drawn deeper");
        let rows = FramingType { blocking: vec![1200.0, 1800.0], ..us.clone() };
        assert!(count(&rows, Part::Blocking) > count(&FramingType { blocking: vec![1200.0], ..us }, Part::Blocking));
    }

    /// With BIMCRAFT_FRAMING_DUMP a folder, the picture of each starter type, to look at; another `Scale` tried here.
    #[test]
    fn framing_picture_options() {
        let Ok(folder) = std::env::var("BIMCRAFT_FRAMING_DUMP") else { return };
        std::fs::create_dir_all(&folder).unwrap();
        let options = [("shown", SCALE)];
        for (name, sc) in options {
            for (kind, t) in
                [("us", FramingType::american(None)), ("kvh", FramingType::european(None)), ("exterior", FramingType::exterior(None))]
            {
                let mut h = egui_kittest::Harness::builder()
                    .with_accessibility_check(false)
                    .allow_missing_glyphs()
                    .with_size([360.0, 300.0])
                    .build_ui(move |ui| {
                        let mut picked = None;
                        show_in(ui, 340.0, &t, On::Walls, &mut picked, sc);
                    });
                h.run();
                h.render().unwrap().save(std::path::Path::new(&folder).join(format!("picture_{name}_{kind}.png"))).unwrap();
            }
        }
    }

    #[test]
    fn a_floors_and_a_roofs_picture_follow_what_builds_them() {
        let us = FramingType::american(None);
        let count = |parts: &[(Part, [f64; 4])], kind: Part| parts.iter().filter(|(p, _)| *p == kind).count();
        let floor = |change: fn(&mut FramingType)| {
            let mut t = us.clone();
            change(&mut t);
            layout_floor(&t)
        };
        assert!(count(&floor(|t| t.spacing = 609.6), Part::Joist) < count(&floor(|_| ()), Part::Joist));
        assert_eq!((count(&floor(|t| t.rim = true), Part::Rim), count(&floor(|t| t.rim = false), Part::Rim)), (2, 0));
        assert_eq!(count(&floor(|t| t.trimmers = 1), Part::Trimmer), 2, "one each side of the opening");
        assert_eq!(count(&floor(|t| t.trimmers = 3), Part::Trimmer), 6);
        assert_eq!(count(&floor(|t| t.bridging = 0.0), Part::Bridging), 0);
        assert!(count(&floor(|t| t.bridging = 1200.0), Part::Bridging) > count(&floor(|t| t.bridging = 2400.0), Part::Bridging));
        let under = |on: bool| layout_floor(&FramingType { under_partitions: on, ..us.clone() });
        assert_eq!(count(&under(true), Part::Joist), count(&under(false), Part::Joist) + 2);
        let ridge = |on: bool| count(&layout_roof(&FramingType { ridge: on, ..us.clone() }), Part::Ridge);
        assert_eq!((ridge(true), ridge(false)), (1, 0));
        for (parts, tall) in [(layout_floor(&us), FLOOR), (layout_roof(&us), ROOF)] {
            assert_eq!(count(&parts, Part::Stud) + count(&parts, Part::TopPlate) + count(&parts, Part::Window), 0, "nothing of a wall's");
            for (p, r) in parts {
                assert!(r[2] > r[0] && r[3] > r[1], "{p:?} {r:?}");
                assert!(r[0] >= -1e-6 && r[2] <= SCALE.long + 1e-6 && r[1] >= -1e-6 && r[3] <= tall + 1e-6, "{p:?} {r:?}");
            }
        }
    }

    #[test]
    fn a_contours_picture_has_joists_cut_at_its_opening_and_nothing_round_it() {
        for spacing in [406.4, 600.0, 1200.0] {
            for layout in [Layout::Start, Layout::End, Layout::Centre] {
                let t = FramingType { spacing, layout, ..FramingType::american(None) };
                let parts = layout_contour(&t);
                assert!(parts.iter().all(|(p, _)| matches!(p, Part::Joist | Part::Opening)), "{parts:?}");
                let [x0, y0, x1, y1] = parts.iter().find(|(p, _)| *p == Part::Opening).unwrap().1;
                let cut: Vec<_> = parts.iter().filter(|(p, r)| *p == Part::Joist && (r[1] == y1 || r[3] == y0)).map(|(_, r)| *r).collect();
                assert!(!cut.is_empty() && cut.len() % 2 == 0, "each cut one is in two pieces: {cut:?}");
                let (left, right) = cut.iter().fold((x1, x0), |(a, b), r| (a.min(r[0]), b.max(r[2])));
                assert!(((left - x0) - (x1 - right)).abs() < 0.1, "the same on both sides at {spacing}, {layout:?}: {cut:?}");
                let whole = parts.iter().filter(|(p, r)| *p == Part::Joist && r[1] < 1.0 && r[3] > FLOOR - 1.0).count();
                assert_eq!(whole + cut.len() + 1, parts.len(), "the others run from edge to edge");
            }
        }
    }

    #[test]
    fn an_opening_in_a_floors_and_a_roofs_picture_is_framed_the_same_on_both_its_sides() {
        for spacing in [304.8, 400.0, 406.4, 500.0, 600.0, 609.6, 900.0, 1200.0, 1500.0, 2400.0] {
            for layout in [Layout::Start, Layout::End, Layout::Centre] {
                for trimmers in 1..=3 {
                    let t = FramingType { spacing, layout, trimmers, ..FramingType::american(None) };
                    for (parts, kind) in [(layout_floor(&t), Part::Joist), (layout_roof(&t), Part::Rafter)] {
                        let [x0, y0, x1, _] = parts.iter().find(|(p, _)| *p == Part::Opening).unwrap().1;
                        let tails: Vec<_> = parts.iter().filter(|(p, r)| *p == kind && r[0] >= x0 && r[2] <= x1 && r[1] < y0).collect();
                        let (left, right) = tails.iter().fold((x1, x0), |(a, b), (_, r)| (a.min(r[0]), b.max(r[2])));
                        assert!(!tails.is_empty(), "{kind:?} at {spacing}: the opening cuts one");
                        assert!(
                            ((left - x0) - (x1 - right)).abs() < 1e-6,
                            "{kind:?} at {spacing}, {layout:?}: {left} {right} in {x0} {x1}"
                        );
                        // Nor does one member stand on another: across them all, 200 mm from the near edge.
                        let along = |p: &Part, r: &[f64; 4]| (*p == kind || *p == Part::Trimmer) && r[1] < 200.0 && r[3] > 200.0;
                        let mut across: Vec<_> = parts.iter().filter(|(p, r)| along(p, r)).map(|(_, r)| [r[0], r[2]]).collect();
                        across.sort_by(|a, b| a[0].total_cmp(&b[0]));
                        assert!(across.windows(2).all(|w| w[0][1] <= w[1][0] + 1e-6), "{kind:?} at {spacing}, {layout:?}: {across:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_member_lies_within_the_wall_and_none_has_no_size() {
        for t in [FramingType::american(None), FramingType::european(None), FramingType::exterior(None)] {
            for (p, r) in layout(&t) {
                assert!(r[2] > r[0] && r[3] > r[1], "{p:?} {r:?}");
                assert!(r[0] >= -1e-6 && r[2] <= SCALE.long + 1e-6 && r[1] >= -1e-6 && r[3] <= TALL + 1e-6, "{p:?} {r:?}");
            }
        }
    }
}
