//! The architectural sections beyond stairs, and the checks of the elements they hold to a rule: ramps (`RampRules`), doors
//! (`DoorRules`) and rooms (`RoomRules`). Each check reads the element alone, its layout or its room's region: fast and local,
//! as every code check must be (`docs/areas/building-codes.md`). Nothing is refused: what is outside a rule is a finding.

use bimcraft_i18n::ui_msg;
use serde::{Deserialize, Serialize};

use super::{Discipline, Finding, Section};
use crate::model::{Element, Model, Opening, Ramp, Room, RoomArea, WallArea};

/// Lengths nearer than this are the same.
const EPS: f64 = 1e-6;

fn mm(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// The rules ramps are held to, and what a new ramp starts with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RampRules {
    /// A new ramp's slope (per cent) and width (mm).
    pub slope: f64,
    pub width: f64,
    /// The steepest slope, per cent.
    pub slope_max: f64,
    /// The steepest slope by a run's rise: `[rise up to (mm), slope (%)]`, the first row whose rise holds the run's; a run
    /// rising past the last row is due a landing. Empty: `slope_max` whatever the rise.
    #[serde(default)]
    pub slope_by_rise: Vec<[f64; 2]>,
    /// The most a run may rise between landings, mm; 0 for no limit.
    pub run_rise_max: f64,
    /// The least clear width, and the least length of a landing, mm.
    pub width_min: f64,
    pub landing_length_min: f64,
}

impl Section for RampRules {
    const DISCIPLINE: Discipline = Discipline::Architectural;
    const KEY: &'static str = "ramps";
    fn check(&self) -> Result<(), String> {
        for (k, v, most) in [
            ("slope", self.slope, 100.0),
            ("slope_max", self.slope_max, 100.0),
            ("width", self.width, 100_000.0),
            ("run_rise_max", self.run_rise_max, 100_000.0),
            ("width_min", self.width_min, 100_000.0),
            ("landing_length_min", self.landing_length_min, 100_000.0),
        ] {
            if !v.is_finite() || !(0.0..=most).contains(&v) {
                return Err(format!("ramps: `{k}` is from 0 to {most}, not {v}"));
            }
        }
        if self.slope <= 0.0 || self.width <= 0.0 {
            return Err("ramps: a new ramp's `slope` and `width` are more than 0".into());
        }
        if self.slope_by_rise.len() > 50
            || self.slope_by_rise.iter().any(|[r, s]| !r.is_finite() || !s.is_finite() || *r <= 0.0 || !(0.0..=100.0).contains(s))
            || self.slope_by_rise.windows(2).any(|w| w[0][0] >= w[1][0])
        {
            return Err("ramps: `slope_by_rise` is [rise mm, slope %] rows, rises from the lowest up, 50 at most".into());
        }
        Ok(())
    }
}

impl RampRules {
    /// The steepest slope (%) a run rising `rise` mm may have, and whether the table holds the rise at all.
    pub fn slope_for(&self, rise: f64) -> (f64, bool) {
        if self.slope_by_rise.is_empty() {
            return (self.slope_max, true);
        }
        match self.slope_by_rise.iter().find(|[r, _]| rise <= r + EPS) {
            Some([_, s]) => (s.min(self.slope_max), true),
            None => (self.slope_max, false),
        }
    }
}

/// Where ramp `r` is outside the project's rules.
pub fn ramp_findings(m: &Model, r: &Ramp) -> Vec<Finding> {
    let rules = m.rules::<RampRules>();
    let mut out = Vec::new();
    let lay = crate::stairs::ramp(m, r);
    let width = |w: f64| if w > 0.0 { w } else { r.width };
    let narrowest = lay.runs.iter().map(|x| width(x.width)).fold(r.width, f64::min);
    if narrowest < rules.width_min - EPS {
        out.push(Finding {
            rule: "width_min",
            value: mm(narrowest),
            limit: rules.width_min,
            message: format!("ramp: {} mm wide, under the {} mm `width_min`: make it wider", mm(narrowest), rules.width_min),
        });
    }
    if r.slope > rules.slope_max + EPS {
        out.push(Finding {
            rule: "slope_max",
            value: mm(r.slope),
            limit: rules.slope_max,
            message: format!("ramp: a slope of {} %, steeper than the {} % `slope_max`: make it gentler", mm(r.slope), rules.slope_max),
        });
    }
    let mut steep = false;
    for run in &lay.runs {
        let rise = run.z.1 - run.z.0;
        let (allowed, held) = rules.slope_for(rise);
        if !held || (rules.run_rise_max > 0.0 && rise > rules.run_rise_max + EPS) {
            let most = if rules.run_rise_max > 0.0 { rules.run_rise_max } else { rules.slope_by_rise.last().map_or(0.0, |r| r[0]) };
            out.push(Finding {
                rule: "run_rise_max",
                value: mm(rise),
                limit: most,
                message: format!("ramp: a run rises {} mm, more than the {most} mm a run may rise: add a landing", mm(rise)),
            });
            break;
        }
        if !steep && r.slope > allowed + EPS && allowed < rules.slope_max - EPS {
            steep = true;
            out.push(Finding {
                rule: "slope_by_rise",
                value: mm(r.slope),
                limit: allowed,
                message: format!(
                    "ramp: a run rising {} mm may slope {allowed} % at most, and this one slopes {} %: make it gentler, or add a landing",
                    mm(rise),
                    mm(r.slope)
                ),
            });
        }
    }
    for l in &r.landings {
        let depth = if l.length > 0.0 { l.length } else { r.width };
        if depth < rules.landing_length_min - EPS {
            out.push(Finding {
                rule: "landing_length_min",
                value: mm(depth),
                limit: rules.landing_length_min,
                message: format!(
                    "ramp: a landing {} mm long, under the {} mm `landing_length_min`: make it longer",
                    mm(depth),
                    rules.landing_length_min
                ),
            });
            break;
        }
    }
    out
}

/// The rules doors are held to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorRules {
    /// The least clear width and height, mm.
    pub clear_width_min: f64,
    pub clear_height_min: f64,
    /// The widest leaf, mm; 0 for no limit.
    pub leaf_width_max: f64,
    /// What a door's width loses to its frame and stops: its clear width is its type's width less this, mm.
    pub frame_allowance: f64,
    /// Doors whose type's name holds one of these (any case) are not held to the rules: a closet's, a shaft's.
    #[serde(default)]
    pub exempt: Vec<String>,
}

impl Section for DoorRules {
    const DISCIPLINE: Discipline = Discipline::Architectural;
    const KEY: &'static str = "doors";
    fn check(&self) -> Result<(), String> {
        for (k, v) in [
            ("clear_width_min", self.clear_width_min),
            ("clear_height_min", self.clear_height_min),
            ("leaf_width_max", self.leaf_width_max),
            ("frame_allowance", self.frame_allowance),
        ] {
            if !v.is_finite() || !(0.0..=100_000.0).contains(&v) {
                return Err(format!("doors: `{k}` is from 0 to 100000 mm, not {v}"));
            }
        }
        if self.exempt.len() > 50 || self.exempt.iter().any(|t| t.trim().is_empty() || t.chars().count() > 64) {
            return Err("doors: 50 `exempt` names at most, each 1 to 64 characters".into());
        }
        Ok(())
    }
}

/// Where door `e` is outside the project's rules.
pub fn door_findings(m: &Model, e: &crate::model::Element, o: &Opening) -> Vec<Finding> {
    let rules = m.rules::<DoorRules>();
    let name = o.family.as_deref().unwrap_or(&o.type_name).to_lowercase();
    if rules.exempt.iter().any(|x| name.contains(&x.to_lowercase())) {
        return Vec::new();
    }
    let Ok(t) = m.opening_dims(e) else { return Vec::new() };
    let mut out = Vec::new();
    let clear = t.width - rules.frame_allowance;
    if clear < rules.clear_width_min - EPS {
        out.push(Finding {
            rule: "clear_width_min",
            value: mm(clear),
            limit: rules.clear_width_min,
            message: format!("door: {} mm clear, under the {} mm `clear_width_min`: use a wider door", mm(clear), rules.clear_width_min),
        });
    }
    if t.height < rules.clear_height_min - EPS {
        out.push(Finding {
            rule: "clear_height_min",
            value: mm(t.height),
            limit: rules.clear_height_min,
            message: format!(
                "door: {} mm high, under the {} mm `clear_height_min`: use a taller door",
                mm(t.height),
                rules.clear_height_min
            ),
        });
    }
    if rules.leaf_width_max > 0.0 && t.width > rules.leaf_width_max + EPS {
        out.push(Finding {
            rule: "leaf_width_max",
            value: mm(t.width),
            limit: rules.leaf_width_max,
            message: format!(
                "door: a leaf {} mm wide, over the {} mm `leaf_width_max`: use a pair of leaves",
                mm(t.width),
                rules.leaf_width_max
            ),
        });
    }
    out
}

/// Where a code measures a room's floor area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AreaMeasure {
    /// The code states no method: the project's Room Area Computation holds.
    #[default]
    Unstated,
    /// At the walls' centre lines (a gross-area convention).
    Centre,
    /// At the walls' finish faces: the floor inside them (net area).
    Finish,
}

impl AreaMeasure {
    pub const ALL: [AreaMeasure; 3] = [AreaMeasure::Unstated, AreaMeasure::Centre, AreaMeasure::Finish];

    pub fn name(self) -> &'static str {
        match self {
            AreaMeasure::Unstated => "unstated",
            AreaMeasure::Centre => "centre",
            AreaMeasure::Finish => "finish",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AreaMeasure::Unstated => ui_msg!("Not stated"),
            AreaMeasure::Centre => ui_msg!("At wall centre line"),
            AreaMeasure::Finish => ui_msg!("At wall finish"),
        }
    }

    pub fn parse(name: &str) -> Option<AreaMeasure> {
        AreaMeasure::ALL.into_iter().find(|a| a.name() == name)
    }

    /// The wall measurement it is, where it states one.
    pub fn wall_area(self) -> Option<WallArea> {
        match self {
            AreaMeasure::Unstated => None,
            AreaMeasure::Centre => Some(WallArea::Centre),
            AreaMeasure::Finish => Some(WallArea::Finish),
        }
    }
}

/// Where a code measures the wall shared by two separate units (dwellings, tenants).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UnitBoundary {
    #[default]
    Unstated,
    /// Each unit measures to its own face; the wall's thickness is outside both.
    Finish,
    /// Each unit measures to the wall's axis: half the wall each.
    Centre,
}

impl UnitBoundary {
    pub const ALL: [UnitBoundary; 3] = [UnitBoundary::Unstated, UnitBoundary::Finish, UnitBoundary::Centre];

    pub fn name(self) -> &'static str {
        match self {
            UnitBoundary::Unstated => "unstated",
            UnitBoundary::Finish => "finish",
            UnitBoundary::Centre => "centre",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            UnitBoundary::Unstated => ui_msg!("Not stated"),
            UnitBoundary::Finish => ui_msg!("At the finish faces"),
            UnitBoundary::Centre => ui_msg!("At the wall centre line"),
        }
    }

    pub fn parse(name: &str) -> Option<UnitBoundary> {
        UnitBoundary::ALL.into_iter().find(|a| a.name() == name)
    }
}

/// A kind of room and what it must have: rooms are of a kind by their name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomKind {
    pub kind: String,
    /// A room whose name holds one of these (any case) is of this kind; the first kind that holds a room's name wins.
    pub names: Vec<String>,
    /// The least area (m²), side (mm: the room's narrower side) and height (mm), each 0 for none.
    pub area_min: f64,
    pub side_min: f64,
    pub height_min: f64,
    /// The least area of its windows as a share of its floor's (natural light: 0.08 is 8 %), 0 for none.
    #[serde(default)]
    pub light_min: f64,
}

/// The rules rooms are held to, by kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomRules {
    /// Where the code measures a room's area; `unstated` when it says nothing.
    #[serde(default)]
    pub area_measure: AreaMeasure,
    /// Where the code measures a wall between two separate units.
    #[serde(default)]
    pub unit_boundary: UnitBoundary,
    pub kinds: Vec<RoomKind>,
}

impl Section for RoomRules {
    const DISCIPLINE: Discipline = Discipline::Architectural;
    const KEY: &'static str = "rooms";
    fn check(&self) -> Result<(), String> {
        if self.kinds.len() > 100 {
            return Err("rooms: 100 kinds at most".into());
        }
        for k in &self.kinds {
            if k.kind.trim().is_empty()
                || k.kind.chars().count() > 64
                || k.names.len() > 50
                || k.names.iter().any(|n| n.trim().is_empty() || n.chars().count() > 64)
            {
                return Err(format!("rooms: kind `{}` has a name and up to 50 names of rooms, each 1 to 64 characters", k.kind));
            }
            for (what, v) in [("area_min", k.area_min), ("side_min", k.side_min), ("height_min", k.height_min)] {
                if !v.is_finite() || !(0.0..=1.0e6).contains(&v) {
                    return Err(format!("rooms: kind `{}`'s `{what}` is from 0 to a million, not {v}", k.kind));
                }
            }
            if !k.light_min.is_finite() || !(0.0..=1.0).contains(&k.light_min) {
                return Err(format!("rooms: kind `{}`'s `light_min` is a share of the floor, from 0 to 1, not {}", k.kind, k.light_min));
            }
        }
        Ok(())
    }
}

impl RoomRules {
    /// The kind a room of name `name` is.
    pub fn kind_of(&self, name: &str) -> Option<&RoomKind> {
        let name = name.to_lowercase();
        self.kinds.iter().find(|k| k.names.iter().any(|n| name.contains(&n.to_lowercase())))
    }
}

/// How many room-bounding walls of a project measure rooms each way, when the project is `By Wall`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomAreaWalls {
    pub finish: usize,
    pub centre: usize,
}

/// How a project's Room Area Computation stands against a code's: the block `code_check` and `inspect` return, and what the
/// Rooms section's status line says.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RoomAreaStatus {
    pub project: &'static str,
    pub code: &'static str,
    pub unit_boundary: &'static str,
    /// The walls' counts; only when the project measures each wall as it is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walls: Option<RoomAreaWalls>,
    pub agrees: bool,
    pub message: String,
}

impl RoomAreaStatus {
    /// `rules` are the rooms rules in force (the code's, or the project's changes over them).
    pub fn of(m: &Model, rules: &RoomRules) -> RoomAreaStatus {
        RoomAreaStatus::of_parts(m, rules.area_measure, rules.unit_boundary)
    }

    /// The status of a code whose method is `area` and whose shared wall is `boundary`, as the Rooms section's table holds
    /// them before they are applied.
    pub fn of_parts(m: &Model, area: AreaMeasure, boundary: UnitBoundary) -> RoomAreaStatus {
        let code = area;
        let mut finish = 0;
        let mut centre = 0;
        if m.room_area == RoomArea::Wall {
            for e in m.elements.values() {
                let Element::Wall(w) = e else { continue };
                if !w.room_bounding {
                    continue;
                }
                match m.wall_area(w) {
                    WallArea::Finish => finish += 1,
                    WallArea::Centre => centre += 1,
                }
            }
        }
        let agrees = match code.wall_area() {
            None => true,
            Some(want) => match m.room_area {
                RoomArea::Centre => want == WallArea::Centre,
                RoomArea::Finish => want == WallArea::Finish,
                // Every room-bounding wall, or none to disagree.
                RoomArea::Wall => match want {
                    WallArea::Finish => centre == 0,
                    WallArea::Centre => finish == 0,
                },
            },
        };
        let at = |a: WallArea| match a {
            WallArea::Centre => "the wall centre lines",
            WallArea::Finish => "the wall finish",
        };
        let code_at = code.wall_area().map(at);
        let message = match (m.room_area, code.wall_area()) {
            (_, None) if m.room_area == RoomArea::Wall => {
                "The code states no method; the project measures each wall as it is set.".to_string()
            }
            (_, None) => "The code states no method; the project's Room Area Computation holds.".to_string(),
            (RoomArea::Wall, Some(want)) if agrees => {
                format!("The project measures each wall as it is set; every wall agrees with the code at {}.", at(want))
            }
            (RoomArea::Wall, Some(want)) => format!(
                "The project measures each wall as it is set: {finish} at the wall finish, {centre} at the wall centre line; this code measures rooms at {}.",
                at(want)
            ),
            (project, Some(_)) => {
                let project = at(project.uniform().unwrap_or(WallArea::Centre));
                if agrees {
                    format!("The project and the code both measure room areas at {project}.")
                } else {
                    format!("The project measures room areas at {project}; this code at {}.", code_at.unwrap_or("?"))
                }
            }
        };
        RoomAreaStatus {
            project: m.room_area.name(),
            code: code.name(),
            unit_boundary: boundary.name(),
            walls: (m.room_area == RoomArea::Wall).then_some(RoomAreaWalls { finish, centre }),
            agrees,
            message,
        }
    }
}

/// The area of the windows that light a room, mm²: those in a wall near its outline in plan, whose middle lies on its
/// boundary (within half the wall's thickness, as rooms are measured at the finish faces or the centre lines), and whose
/// height is the room's. The walls come from the lookup by tile and height, so this costs what is round the room.
fn window_area(m: &Model, r: &Room, ring: &[crate::geom::P2]) -> f64 {
    let (lo, hi) = m.room_span(r);
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in ring {
        (x0, y0, x1, y1) = (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1));
    }
    let look = m.lookup();
    let mut total = 0.0;
    for wall in look.walls_near_at(&[([x0, y0, x1, y1], lo, hi)], 1000.0) {
        let Some(w) = m.wall(wall) else { continue };
        let half = m.thickness(w) / 2.0 + 1.0;
        let Some(g) = m.elements.guid(wall) else { continue };
        for id in look.referrers(&g) {
            let Some(e @ crate::model::Element::Window(o)) = m.elements.get(id) else { continue };
            let Some((at, _, sill)) = m.opening_frame(o) else { continue };
            // Rooms use the wall's plan boundary. Project a leaning opening back onto that line.
            let at = if w.slant == 0.0 {
                at
            } else {
                let (station, _) = m.opening_middle(o);
                crate::walls::Axis::of(w).at(station, crate::walls::centre(m, w))
            };
            let Ok(t) = m.opening_dims(e) else { continue };
            let n = ring.len();
            let on = (0..n).any(|i| crate::geom::dist_to_segment(at, ring[i], ring[(i + 1) % n]) <= half);
            if on && sill < hi && sill + t.height > lo {
                total += crate::opening_areas::clear_area(m, e, o).unwrap_or(t.width * t.height);
            }
        }
    }
    total
}

/// The narrower side of an outline: across its longest edge, the width of what it covers.
fn narrower_side(ring: &[crate::geom::P2]) -> f64 {
    let n = ring.len();
    if n < 3 {
        return 0.0;
    }
    let longest = (0..n).map(|i| (ring[i], ring[(i + 1) % n])).max_by(|a, b| a.0.dist(a.1).total_cmp(&b.0.dist(b.1)));
    let Some((a, b)) = longest else { return 0.0 };
    let len = a.dist(b);
    if len < EPS {
        return 0.0;
    }
    let (ux, uy) = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let along: Vec<f64> = ring.iter().map(|p| p.0 * ux + p.1 * uy).collect();
    let across: Vec<f64> = ring.iter().map(|p| -p.0 * uy + p.1 * ux).collect();
    let span = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max) - v.iter().copied().fold(f64::INFINITY, f64::min);
    span(&along).min(span(&across))
}

/// Where room `r` is outside the project's rules for its kind.
pub fn room_findings(m: &Model, r: &Room) -> Vec<Finding> {
    let rules = m.rules::<RoomRules>();
    let Some(kind) = rules.kind_of(&r.name) else { return Vec::new() };
    let mut out = Vec::new();
    let (ring, closed) = m.room_outline(r);
    if closed && ring.len() >= 3 {
        let area = crate::geom::area(&ring).abs() / 1.0e6;
        if kind.area_min > 0.0 && area < kind.area_min - 1e-9 {
            out.push(Finding {
                rule: "area_min",
                value: mm(area),
                limit: kind.area_min,
                message: format!("room ({}): {} m², under the {} m² a {} has at least", kind.kind, mm(area), kind.area_min, kind.kind),
            });
        }
        let side = narrower_side(&ring);
        if kind.side_min > 0.0 && side < kind.side_min - EPS {
            out.push(Finding {
                rule: "side_min",
                value: mm(side),
                limit: kind.side_min,
                message: format!(
                    "room ({}): {} mm across, under the {} mm a {} has at least",
                    kind.kind,
                    mm(side),
                    kind.side_min,
                    kind.kind
                ),
            });
        }
    }
    if kind.light_min > 0.0 && closed && ring.len() >= 3 {
        let floor = crate::geom::area(&ring).abs();
        let share = if floor > EPS { window_area(m, r, &ring) / floor } else { 0.0 };
        if share < kind.light_min - 1e-9 {
            let pc = |x: f64| (x * 1000.0).round() / 10.0;
            out.push(Finding {
                rule: "light_min",
                value: (share * 1.0e4).round() / 1.0e4,
                limit: kind.light_min,
                message: format!(
                    "room ({}): windows of {} % of its floor, under the {} % a {} has at least",
                    kind.kind,
                    pc(share),
                    pc(kind.light_min),
                    kind.kind
                ),
            });
        }
    }
    let height = m.room_height(r);
    if kind.height_min > 0.0 && height < kind.height_min - EPS {
        out.push(Finding {
            rule: "height_min",
            value: mm(height),
            limit: kind.height_min,
            message: format!("room ({}): {} mm high, under the {} mm a {} has at least", kind.kind, mm(height), kind.height_min, kind.kind),
        });
    }
    out
}
