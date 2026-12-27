//! Flip arrows: what turns an element over from the plan it is in. A family's author places them among its plan symbols
//! ([`FlipArrow`]), each turning it left to right (`hand`) or front to back (`facing`); a door's or a window's family with none
//! has both, unless it says it has none ([`Family::flip_arrows`]). They are never drawn or printed: a front end shows them on
//! the one element selected ([`Model::flip_arrows`]) and turns it with the `flip` command.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::family::{DEFAULT_WALL, Expr, Family, Mark, Node, Val, WALL, WIDTH, number};
use crate::geom::P2;
use crate::hosting::{FaceRole, HostRef};
use crate::ids::Id;
use crate::model::{Component, Element, Flips, Model, Opening, Operation};

/// The ink a flip arrow is drawn in, in the Family Editor and over a plan.
pub const INK: [u8; 3] = [30, 110, 220];
/// Half the length of a flip arrow in the Family Editor's plan, mm.
const HALF: f64 = 75.0;
/// How far a door's or a window's own left/right arrow stands off its wall's face, mm.
const OFF_FACE: f64 = 150.0;

/// Which way a flip arrow turns its element over: left to right (`hand`, a door's hinge) or front to back (`facing`, the
/// side a door opens to).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FlipWay {
    #[default]
    Hand,
    Facing,
}

impl FlipWay {
    /// The way it points in its family's axes: along x, or along y.
    pub fn along(self) -> P2 {
        match self {
            FlipWay::Hand => P2(1.0, 0.0),
            FlipWay::Facing => P2(0.0, 1.0),
        }
    }

    /// The `flip` command's parameter for it.
    pub fn key(self) -> &'static str {
        match self {
            FlipWay::Hand => "hand",
            FlipWay::Facing => "facing",
        }
    }
}

/// A flip arrow among a family's symbols: which way it turns the family's instances over, and where it stands in the
/// family's axes, mm, numbers or formulas.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlipArrow {
    pub way: FlipWay,
    pub at: [Expr; 2],
}

impl FlipArrow {
    /// A door's (`door`) or a window's usual arrow for `way`, its family's origin at `origin`: on the line it turns its element
    /// about, so it stays where it was clicked. Left/right at the middle, off the wall's face, on the side a door opens to and
    /// inside a window, away from its tag; front/back in the opening, halfway from its middle to a jamb.
    pub fn usual(way: FlipWay, door: bool, origin: [f64; 3]) -> FlipArrow {
        let at = match way {
            FlipWay::Hand if door => [Expr::Number(origin[0]), Expr::Formula(format!("{WALL} / 2 + {OFF_FACE}"))],
            FlipWay::Hand => [Expr::Number(origin[0]), Expr::Formula(format!("-{WALL} / 2 - {OFF_FACE}"))],
            FlipWay::Facing => [Expr::Formula(format!("{WIDTH} / 4")), Expr::Number(origin[1])],
        };
        FlipArrow { way, at }
    }

    /// Where `values` put it, in its family's axes; none for a formula that doesn't work out.
    fn place<'a>(&'a self, values: &BTreeMap<String, Val>, read: &mut HashMap<&'a str, Result<Node, String>>) -> Option<P2> {
        Some(P2(number(&self.at[0], values, read).ok()?, number(&self.at[1], values, read).ok()?))
    }

    /// What the Family Editor draws for one at `at`: an arrow with a head at each end, one closed line.
    pub(crate) fn glyph(way: FlipWay, at: P2) -> Mark {
        let u = way.along();
        let n = u.perp();
        let (neck, barb, shaft) = (HALF * 0.45, HALF * 0.4, HALF * 0.12);
        let outline = [
            (-HALF, 0.0),
            (-neck, barb),
            (-neck, shaft),
            (neck, shaft),
            (neck, barb),
            (HALF, 0.0),
            (neck, -barb),
            (neck, -shaft),
            (-neck, -shaft),
            (-neck, -barb),
            (-HALF, 0.0),
        ];
        Mark::Line { pts: outline.map(|(a, b)| at + u * a + n * b).to_vec(), style: None }
    }
}

/// A flip arrow of an element where it stands in plan: which way it turns the element, its middle, and the way it points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedArrow {
    pub way: FlipWay,
    pub at: P2,
    pub along: P2,
}

impl Flips {
    /// Whether it can be turned over that way.
    pub fn can(self, way: FlipWay) -> bool {
        match way {
            FlipWay::Hand => self.hand,
            FlipWay::Facing => self.facing,
        }
    }

    pub(crate) const BOTH: Flips = Flips { hand: true, facing: true };
    pub(crate) const FACING: Flips = Flips { hand: false, facing: true };
}

impl Family {
    /// What its instances can turn over: the ways its flip arrows say, hidden for some types or not; with none, a door or a
    /// window both ways, unless its `flip_arrows` is off, and any other family nothing.
    pub fn flips(&self) -> Flips {
        let mut flips = Flips::default();
        for arrow in self.symbols.iter().filter_map(|y| y.flip.as_ref()) {
            match arrow.way {
                FlipWay::Hand => flips.hand = true,
                FlipWay::Facing => flips.facing = true,
            }
        }
        if !flips.any() && self.category.hosted() && self.flip_arrows { Flips::BOTH } else { flips }
    }

    /// Its own flip arrows as `values` place and show them, in its axes: what the Family Editor's plan shows.
    pub fn placed_arrows(&self, values: &BTreeMap<String, Val>) -> Vec<PlacedArrow> {
        self.arrows_at(values).into_iter().map(|(way, at)| PlacedArrow { way, at, along: way.along() }).collect()
    }

    /// Its own flip arrows as `values` place and show them. One whose formula doesn't work out is left out.
    fn arrows_at(&self, values: &BTreeMap<String, Val>) -> Vec<(FlipWay, P2)> {
        let mut read = HashMap::new();
        self.symbols
            .iter()
            .filter_map(|y| {
                let arrow = y.flip.as_ref()?;
                if let Some(v) = &y.visible
                    && number(v, values, &mut read).ok()? == 0.0
                {
                    return None;
                }
                Some((arrow.way, arrow.place(values, &mut read)?))
            })
            .collect()
    }

    /// Why its flip arrows aren't sound, if they aren't: an arrow turns an instance that stands somewhere, so a 2D family and
    /// one its points place have none.
    pub(crate) fn check_flip_arrows(&self) -> Result<(), String> {
        let Some(i) = self.symbols.iter().position(|y| y.flip.is_some()) else { return Ok(()) };
        if self.is_paper() {
            return Err(format!("symbol {}: a flip arrow is a door's, a window's or a component's; a 2D family has none", i + 1));
        }
        if self.adaptive.is_some() {
            return Err(format!(
                "symbol {}: an adaptive family is placed by its points, which nothing turns over; it has no flip arrow",
                i + 1
            ));
        }
        if !self.flip_arrows {
            return Err(format!(
                "symbol {}: a flip arrow in a family whose `options` `flip_arrows` is false, which has none; set it true or take the arrow out",
                i + 1
            ));
        }
        let mut seen = Vec::new();
        for (i, y) in self.symbols.iter().enumerate() {
            let Some(arrow) = &y.flip else { continue };
            // It is never drawn in a project, so nothing says how.
            let drawn = [
                ("style", y.style.is_some()),
                ("color", y.color.is_some()),
                ("subcategory", y.subcategory.is_some()),
                ("visibility", y.visibility.is_some()),
            ];
            if let Some((key, _)) = drawn.into_iter().find(|(_, set)| *set) {
                return Err(format!("symbol {}: a flip arrow is never printed, so it has no `{key}`; leave it out", i + 1));
            }
            if seen.contains(&arrow.way) {
                return Err(format!("symbol {}: the family has a `{}` flip arrow already; it takes one a way", i + 1, arrow.way.key()));
            }
            seen.push(arrow.way);
        }
        Ok(())
    }
}

/// Where a door's or a window's arrows stand when its family places none ([`FlipArrow::usual`]).
fn own_arrows(flips: Flips, is_door: bool, origin: [f64; 3], width: f64, thickness: f64) -> Vec<(FlipWay, P2)> {
    let values = BTreeMap::from([(WIDTH.to_string(), Val::Number(width)), (WALL.to_string(), Val::Number(thickness))]);
    [FlipWay::Hand, FlipWay::Facing]
        .into_iter()
        .filter(|way| flips.can(*way))
        .filter_map(|way| Some((way, FlipArrow::usual(way, is_door, origin).place(&values, &mut HashMap::new())?)))
        .collect()
}

impl Model {
    /// What a door of this family or project type can turn over: a family's as its arrows say ([`Family::flips`]); one of a
    /// project type its hinge and its face, but for a sectional or roller door, the same left and right, its face alone.
    pub fn door_flips(&self, family: Option<&str>, type_name: &str) -> Flips {
        match family {
            Some(name) => self.families.get(name).map_or(Flips::BOTH, Family::flips),
            None if self.types.door.get(type_name).and_then(|t| t.operation).is_some_and(Operation::industrial) => Flips::FACING,
            None => Flips::BOTH,
        }
    }

    /// What a window of this family can turn over: as its arrows say; one of a project type is the same left and right.
    pub fn window_flips(&self, family: Option<&str>) -> Flips {
        family.and_then(|name| self.families.get(name)).map_or(Flips::FACING, Family::flips)
    }

    /// What a door or a window can turn over, as `flip` and the Space key offer it: its family's ways, and a way it is turned
    /// already, so one whose family has since lost its arrow can still go back. `None` for anything else.
    pub fn opening_flips(&self, e: &Element) -> Option<Flips> {
        let (Element::Door(o) | Element::Window(o)) = e else { return None };
        let flips = self.opening_ways(e)?;
        Some(Flips { hand: flips.hand || o.flip_hand, facing: flips.facing || o.flip_facing })
    }

    /// The ways a door's or a window's family or project type turns.
    fn opening_ways(&self, e: &Element) -> Option<Flips> {
        match e {
            Element::Door(o) => Some(self.door_flips(o.family.as_deref(), &o.type_name)),
            Element::Window(o) => Some(self.window_flips(o.family.as_deref())),
            _ => None,
        }
    }

    /// What a component can turn over: as its family's arrows say, but nothing where its points place it or it lies tilted,
    /// where its plan has no left, right, front or back of its own; and on a wall's face its left and right alone, as front to
    /// back would put it through the wall.
    pub fn component_flips(&self, c: &Component) -> Flips {
        let on_wall = c.host.is_some_and(|h| matches!(h.host, HostRef::Face { face: FaceRole::Exterior | FaceRole::Interior, .. }));
        match self.families.get(&c.family) {
            Some(f) if !self.placed_by_points(c) && self.component_placement(c).upright => {
                let flips = f.flips();
                Flips { facing: flips.facing && !on_wall, ..flips }
            }
            _ => Flips::default(),
        }
    }

    /// What element `e` can turn over with a flip arrow: a door's, a window's or a component's ways, and nothing for the rest.
    pub fn flips(&self, e: &Element) -> Flips {
        match e {
            Element::Component(c) => self.component_flips(c),
            e => self.opening_flips(e).unwrap_or_default(),
        }
    }

    /// The flip arrows of door, window or component `id` where they stand in plan, turned and turned over with it: its
    /// family's, or a door's or a window's own off its wall. None for one that turns nothing over.
    pub fn flip_arrows(&self, id: Id) -> Vec<PlacedArrow> {
        match self.elements.get(id) {
            Some(e @ (Element::Door(o) | Element::Window(o))) => self.opening_arrows(e, o).unwrap_or_default(),
            Some(Element::Component(c)) => self.component_arrows(c).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn opening_arrows(&self, e: &Element, o: &Opening) -> Option<Vec<PlacedArrow>> {
        let flips = self.opening_ways(e)?;
        if !flips.any() {
            return None;
        }
        let thickness = self.wall(o.host).map_or(DEFAULT_WALL, |w| self.thickness(w));
        let family = o.family.as_ref().and_then(|n| self.families.get(n));
        let arrows = match family.filter(|f| f.symbols.iter().any(|y| y.flip.is_some())) {
            Some(f) => f.arrows_at(&f.values_seeded(&o.type_name, &o.params, thickness, &self.opening_seeds(o)).ok()?),
            None => {
                let origin = family.map_or([0.0; 3], Family::origin);
                own_arrows(flips, matches!(e, Element::Door(_)), origin, self.opening_type(e)?.width, thickness)
            }
        };
        let placed = self.opening_placement(o)?;
        let (fx, fy) = (if o.flip_hand { -1.0 } else { 1.0 }, if o.flip_facing { -1.0 } else { 1.0 });
        let place = |q: P2| {
            let p = placed.place([fx * q.0, fy * q.1, 0.0]);
            P2(p[0], p[1])
        };
        Some(placed_as(arrows, place))
    }

    fn component_arrows(&self, c: &Component) -> Option<Vec<PlacedArrow>> {
        let flips = self.component_flips(c);
        if !flips.any() {
            return None;
        }
        let f = self.families.get(&c.family)?;
        let values = self.component_values(f, c).ok()?;
        let by = crate::family::symbol_offset(&values).unwrap_or(P2(0.0, 0.0));
        let placed = self.component_placement(c);
        let flip = if c.mirrored { -1.0 } else { 1.0 };
        let place = |q: P2| {
            let p = placed.place([q.0 + by.0, flip * (q.1 + by.1), 0.0]);
            P2(p[0], p[1])
        };
        let arrows = f.arrows_at(&values).into_iter().filter(|(way, _)| flips.can(*way)).collect();
        Some(placed_as(arrows, place))
    }
}

/// `arrows` of a family's axes where `place` puts them in plan.
fn placed_as(arrows: Vec<(FlipWay, P2)>, place: impl Fn(P2) -> P2) -> Vec<PlacedArrow> {
    arrows
        .into_iter()
        .map(|(way, q)| {
            let at = place(q);
            PlacedArrow { way, at, along: (place(q + way.along()) - at).unit() }
        })
        .collect()
}

/// `c` turned over left to right (`hand`), front to back (`facing`) or both, about its insertion point.
pub(crate) fn turn_component(c: &mut Component, hand: bool, facing: bool) {
    c.mirrored ^= hand != facing;
    // `mirrored` turns its front to its back; left to right is that, and half a turn.
    if hand {
        c.angle = (c.angle + 180.0).rem_euclid(360.0);
    }
}
