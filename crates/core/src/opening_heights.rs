//! How high a door or a window stands that is placed by a point of its wall, as a section or an elevation places it: on the story
//! that point is on, a window about the point, taking the height its type's sill has there or that of a neighbour's head or
//! sill in the same view when it comes near one. What `door` and `window` take as `level` and `sill` is [`Stand`].

use std::sync::OnceLock;

use crate::ids::{Guid, Id};
use crate::model::{Element, Model, Opening, TOL, Wall};
use crate::view3d::{P3, Sight};

/// A height one door or window of a view has, which another can take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Height {
    pub opening: Id,
    host: Id,
    /// The middle of its opening at that height, in its wall.
    pub at: P3,
    /// Its head, not its sill.
    pub head: bool,
}

/// The heights of the openings one view shows, and which of them a wall was found to hide there: asked of each once, the first
/// time a window comes near it, since the pointer doesn't change the answer.
#[derive(Default)]
pub struct Heights(Vec<Asked>);

/// A height, and whether no wall hides it, once asked.
type Asked = (Height, OnceLock<bool>);

/// The most walls-in-front questions one move of the pointer asks: each goes through the model's walls.
const ASKED: usize = 4;

/// Every height a window can take from the doors and windows `shown`: their heads, and the windows' sills. Of the whole model,
/// so a front end keeps it until the model or the view changes.
pub fn heights(m: &Model, shown: &dyn Fn(Id) -> bool) -> Heights {
    let mut out = Vec::new();
    for (id, e) in m.elements.iter() {
        let (Element::Door(o) | Element::Window(o)) = e else { continue };
        let Some(host) = m.elements.id(o.host).filter(|_| shown(*id)) else { continue };
        let Some((size, placed)) = m.opening_type(e).zip(m.opening_placement(o)) else { continue };
        let [x, y, sill] = placed.origin;
        let mut add = |z: f64, head| out.push(Height { opening: *id, host, at: [x, y, z], head });
        add(sill + size.height, true);
        if matches!(e, Element::Window(_)) {
            add(sill, false);
        }
    }
    out.retain(|h: &Height| h.at.iter().all(|v| v.is_finite()));
    Heights(out.into_iter().map(|h| (h, OnceLock::new())).collect())
}

/// What a sill nothing holds rounds to with a snap reaching `near` mm: a free point's step ([`crate::snap::step`]), or in a
/// project in feet and inches a whole inch, a half or a quarter zoomed in.
pub fn step(m: &Model, near: f64) -> f64 {
    let step = crate::snap::step(crate::snap::Reach { point: near, line: near });
    match m.units.imperial() {
        false => step,
        true if step >= 10.0 => 25.4,
        true if step >= 5.0 => 12.7,
        true => 6.35,
    }
}

/// How a door or a window stands in its wall, mm of the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub level: Guid,
    /// Its sill above that level.
    pub sill: f64,
    /// The height of its sill in the model.
    pub z: f64,
    /// The neighbour whose head or sill it took.
    pub with: Option<Height>,
}

/// The story of wall `w` that height `z` is on: the highest at or below it that the wall goes past, else the one it starts on.
fn story(m: &Model, w: &Wall, z: f64) -> Guid {
    let first = m.base_story(w);
    m.stands_on(z).filter(|l| m.elevation(*l) > m.elevation(first) + TOL && m.elevation(*l) < m.top_z(w) - TOL).unwrap_or(first)
}

/// Where opening `o`, as `door` or `window` makes it with no `sill`, stands when it is placed at height `z` of wall `host`: a
/// door on the floor of the story there, a window with its middle at `z`, or within `near` mm of it at its type's sill above
/// the story or level with one of `others` that `sight` shows. A window's height is otherwise rounded to `step` above its
/// level. None for a curtain wall's, which fills its panel.
pub fn stand(
    m: &Model,
    (door, host, o): (bool, Id, &Opening),
    z: f64,
    others: &Heights,
    (sight, shown): (&Sight, &dyn Fn(Id) -> bool),
    (near, step): (f64, f64),
) -> Option<Stand> {
    let w = m.wall(host).filter(|w| crate::curtain::pattern(m, w).is_none())?;
    let e = if door { Element::Door(o.clone()) } else { Element::Window(o.clone()) };
    let tall = m.opening_type(&e)?.height;
    let (base, top) = (m.own_base(w), m.top_z(w));
    // Its type's sill, above whichever story it stands on.
    let usual = base + o.sill - m.elevation(m.base_story(w));
    let on = |level: Guid, z: f64, with| Stand { level, sill: ((z - m.elevation(level)) * 1e3).round() / 1e3 + 0.0, z, with };
    if door {
        let level = story(m, w, z);
        // Over the wall's top it would be refused: on the story under it then.
        let level = if m.elevation(level) + usual + tall > top + TOL { m.base_story(w) } else { level };
        return Some(on(level, m.elevation(level) + usual, None));
    }
    let free = z - tall / 2.0;
    let fits = |sill: f64| sill >= base - TOL && sill + tall <= top + TOL;
    let level = story(m, w, z);
    let own = Some(m.elevation(level) + usual).filter(|s| (s - free).abs() <= near && fits(*s));
    // Nearest in height first, then nearest along: the first the view shows.
    let sill_with = |h: &Height| if h.head { h.at[2] - tall } else { h.at[2] };
    let from = sight.project(point_in(m, w, o, z)).0;
    let mut by: Vec<(f64, f64, &Asked)> = others
        .0
        .iter()
        .map(|other| ((sill_with(&other.0) - free).abs(), other))
        .filter(|(off, (h, _))| *off <= near && fits(sill_with(h)) && within(h, sight))
        .map(|(off, other)| (off, (sight.project(other.0.at).0 - from).abs(), other))
        .collect();
    by.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut asked = 0;
    let with = by.into_iter().map(|(.., other)| other).find(|(h, clear)| {
        h.host == host
            || clear.get().copied().unwrap_or_else(|| {
                asked += 1;
                asked <= ASKED && *clear.get_or_init(|| unhidden(m, h, sight, shown))
            })
    });
    if let Some(h) = with.map(|(h, _)| h).filter(|h| own.is_none_or(|s| (sill_with(h) - free).abs() <= (s - free).abs() + TOL)) {
        let z = sill_with(h);
        return Some(on(story(m, w, z), z, Some(*h)));
    }
    if let Some(z) = own {
        return Some(on(level, z, None));
    }
    let free = free.min(top - tall).max(base);
    let level = story(m, w, free);
    let datum = m.elevation(level);
    let rounded = if step > 0.0 { datum + ((free - datum) / step).round() * step } else { free };
    Some(on(level, if fits(rounded) { rounded } else { free }, None))
}

/// The point of wall `w` opening `o` is at, at height `z`.
fn point_in(m: &Model, w: &Wall, o: &Opening, z: f64) -> P3 {
    let at = crate::walls::Axis::of(w).at(o.offset, crate::walls::centre(m, w));
    [at.0, at.1, z]
}

/// Just over a head or under a sill, where the wall is whole.
fn beside(h: &Height) -> P3 {
    let [x, y, z] = h.at;
    [x, y, if h.head { z + 1.0 } else { z - 1.0 }]
}

/// Whether height `h` is within what `sight`, a section's or an elevation's, shows of the model.
fn within(h: &Height, sight: &Sight) -> bool {
    let [x, y, z] = beside(h);
    sight.line([[x, y, z - 0.5], [x, y, z + 0.5]]).is_some()
}

/// Whether no other wall `shown` stands before the wall at height `h`.
fn unhidden(m: &Model, h: &Height, sight: &Sight, shown: &dyn Fn(Id) -> bool) -> bool {
    let (px, py, _) = sight.project(beside(h));
    crate::walls::sweeps::wall_on_ray(m, sight.point_at((px, py), 0.0), sight.point_at((px, py), -1000.0), shown)
        .is_some_and(|(id, ..)| id == h.host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Session;
    use crate::render::{SectionWork, View, section_camera, section_surface};
    use serde_json::json;

    /// A house 8 x 6 m in walls 6 m tall over two levels 3 m apart, a south elevation of it, and its south wall.
    fn house() -> (Session, Id, Id) {
        let mut s = Session::default();
        s.script(r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 6000}"#).unwrap();
        let view = s.execute("elevation", &json!({"at": [4000, -4000], "facing": "south"})).unwrap()["id"].as_u64().unwrap();
        let south = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).unwrap();
        (s, view, south)
    }

    const VIEW: View = View { scale: 0.05, cx: 0.0, cy: 3000.0, width: 2000, height: 1000, angle: 0.0 };

    /// How a new one stands placed at `offset` along `host` at height `z`, snapping within 100 mm and rounding to 10.
    fn placed(s: &Session, view: Id, door: bool, host: Id, (offset, z): (f64, f64)) -> Stand {
        let m = &s.model;
        let sight = Sight::from(section_camera(m, view, VIEW).unwrap());
        let e = crate::opening_of(m, &json!({"wall": host, "offset": offset}), door).unwrap();
        let (Element::Door(o) | Element::Window(o)) = &e else { panic!() };
        let all = |_: Id| true;
        stand(m, (door, host, o), z, &heights(m, &all), (&sight, &all), (100.0, 10.0)).unwrap()
    }

    #[test]
    fn a_window_takes_the_cursors_height_a_neighbours_or_its_types() {
        let (mut s, view, south) = house();
        let free = placed(&s, view, false, south, (5000.0, 1914.0));
        assert_eq!((free.z % 10.0, free.with), (0.0, None));
        let w = s.execute("window", &json!({"wall": south, "offset": 1500, "sill": 1237})).unwrap()["id"].as_u64().unwrap();
        let tall = s.model.opening_type(s.model.elements.get(w).unwrap()).unwrap().height;
        let level = placed(&s, view, false, south, (5000.0, 1237.0 + tall / 2.0 + 60.0));
        assert_eq!((level.sill, level.with.map(|h| h.opening)), (1237.0, Some(w)));
        // Its own sill above Level 2, said from Level 2.
        let e = crate::opening_of(&s.model, &json!({"wall": south, "offset": 5000}), false).unwrap();
        let (Element::Door(o) | Element::Window(o)) = &e else { panic!() };
        let up = placed(&s, view, false, south, (5000.0, 3000.0 + o.sill + tall / 2.0 - 40.0));
        assert_eq!((up.sill, s.model.elevation(up.level), up.with), (o.sill, 3000.0, None));
        // By the wall's top and its foot it stays in the wall.
        assert_eq!(placed(&s, view, false, south, (5000.0, 5990.0)).z, 6000.0 - tall);
        assert_eq!(placed(&s, view, false, south, (5000.0, 5.0)).z, 0.0);
    }

    #[test]
    fn a_window_lines_up_with_what_the_view_shows_in_another_wall_and_not_with_what_a_wall_hides() {
        let (mut s, view, south) = house();
        let north = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).nth(2).unwrap();
        s.execute("window", &json!({"wall": north, "offset": 1500, "sill": 1237})).unwrap();
        let z = 1237.0 + 750.0;
        assert_eq!(placed(&s, view, false, south, (5000.0, z)).with, None, "behind the south wall");
        // A wing beside it, set back.
        let wing =
            s.execute("wall", &json!({"points": [[8500, 3000], [14000, 3000]], "height": 6000})).unwrap()["ids"][0].as_u64().unwrap();
        let w = s.execute("window", &json!({"wall": wing, "offset": 2000, "sill": 1241})).unwrap()["id"].as_u64().unwrap();
        assert_eq!(placed(&s, view, false, south, (5000.0, z)).with.map(|h| h.opening), Some(w));
    }

    #[test]
    fn a_door_takes_the_floor_of_its_story_and_the_one_below_where_the_wall_is_too_low_over_it() {
        let (mut s, view, south) = house();
        assert_eq!(placed(&s, view, true, south, (5000.0, 1500.0)).z, 0.0);
        let up = placed(&s, view, true, south, (5000.0, 3500.0));
        assert_eq!((up.z, up.sill, s.model.elevation(up.level)), (3000.0, 0.0, 3000.0));
        let low = s.execute("wall", &json!({"points": [[0, -2000], [8000, -2000]], "height": 4000})).unwrap()["ids"][0].as_u64().unwrap();
        assert_eq!(placed(&s, view, true, low, (5000.0, 3500.0)).z, 0.0);
    }

    #[test]
    fn a_section_says_which_way_the_surface_under_a_pixel_looks() {
        let (s, view, south) = house();
        let (cam, _) = section_camera(&s.model, view, VIEW).unwrap();
        let (x, y, _) = cam.project([4000.0, -100.0, 1500.0]);
        let work = SectionWork::new_for_view(&s.model, view);
        let (on, face) = section_surface(&s.model, &work, view, (VIEW, VIEW), south, (x, y)).unwrap();
        assert!((on.normal[1] + 1.0).abs() < 1e-9, "toward the eye: {on:?}");
        assert_eq!(face, Some("interior"), "the wall runs east, its exterior to its left");
        assert!((on.at[1] + 100.0).abs() < 1.0 && (on.at[2] - 1500.0).abs() < 20.0, "{on:?}");
    }

    #[test]
    fn where_a_section_cuts_an_element_no_face_of_it_shows() {
        let mut s = crate::engine::Session::new();
        let wall = |s: &mut crate::engine::Session, points: serde_json::Value| {
            s.execute("wall", &json!({"points": points, "height": 3000})).unwrap()["ids"][0].as_u64().unwrap()
        };
        // Cut across by the line, and wholly beyond it.
        let partition = wall(&mut s, json!([[4000, 1000], [4000, 5000]]));
        let beyond = wall(&mut s, json!([[6000, 4000], [8000, 4000]]));
        let slope = json!({"boundary": [[0, 0], [2000, 0], [2000, 6000], [0, 6000]], "slope": 30, "gables": [1, 2, 3]});
        s.execute("roof", &slope).unwrap();
        let roof = *s.model.elements.iter().find(|(_, e)| matches!(e, crate::model::Element::Roof(_))).unwrap().0;
        let view = s.execute("section", &json!({"start": [-1000, 3000], "end": [11000, 3000]})).unwrap()["id"].as_u64().unwrap();
        let (cam, _) = section_camera(&s.model, view, VIEW).unwrap();
        let work = SectionWork::new_for_view(&s.model, view);
        let face = |id, x: f64, z: f64| {
            let (x, y, _) = cam.project([x, 3000.0, z]);
            section_surface(&s.model, &work, view, (VIEW, VIEW), id, (x, y)).map(|(_, face)| face)
        };
        assert_eq!(face(partition, 4000.0, 1500.0), Some(None), "the cut");
        assert!(matches!(face(beyond, 7000.0, 1500.0), Some(Some("interior" | "exterior"))), "{:?}", face(beyond, 7000.0, 1500.0));
        // Down the roof's cut, no pixel is its underside's.
        let on: Vec<_> = (0..200).filter_map(|k| face(roof, 1000.0, 2500.0 + 20.0 * f64::from(k))).collect();
        assert!(on.contains(&None), "{on:?}");
        assert!(!on.contains(&Some("bottom")), "{on:?}");
    }
}
