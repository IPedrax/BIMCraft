//! Derive openings and wall infills from the phases of their doors, windows and walls.
//!
//! A view fills an opening before its door or window is created, after it is demolished, or when the phase filter hides
//! its status. Hiding a door or window in Visibility/Graphics leaves its opening visible.

use super::{CREATED, DEMOLISHED, PhaseFilter, Presentation, index, status_at, value};
use crate::model::{Element, Model};

/// When an element stands, as places in the project's phases: the phase it is made in, and the one it comes down in (none:
/// never). A door or window with no phase of its own takes its wall's ([`value`]).
pub(crate) type Lifetime = (usize, Option<usize>);

pub(crate) fn lifetime(m: &Model, e: &Element) -> Lifetime {
    let created = value(m, e, CREATED).and_then(|n| index(m, n)).unwrap_or(0);
    (created, value(m, e, DEMOLISHED).and_then(|n| index(m, n)))
}

/// Whether two openings can occupy the same wall in the same phase. An opening established in an earlier phase
/// can be replaced during its demolition phase. Openings created in the same phase still overlap.
pub(crate) fn coexist(a: Lifetime, b: Lifetime) -> bool {
    let replaced_by = |x: Lifetime, y: Lifetime| x.0 < y.0 && x.1.is_some_and(|d| d <= y.0);
    !replaced_by(a, b) && !replaced_by(b, a)
}

/// Distinguishes infills from family visibility settings, framing pieces and wall layers.
pub(crate) const INFILL: u32 = 1 << 7;
/// Reserved lifetime encoding for a cell with no second opening.
const NO_SECOND: u32 = 0xffd;
const LIFETIME_MASK: u32 = 0xfff;
const _: () = assert!(super::MAX_PHASES <= 64);

/// Where opening `e` stands, where that isn't wherever its wall `wall` does, so that its hole may need filling: none where
/// it is there whenever its wall is.
pub(crate) fn apart(m: &Model, e: &Element, wall: &Element) -> Option<Lifetime> {
    let (c, d) = lifetime(m, e);
    let (wc, wd) = lifetime(m, wall);
    let gone_with_wall = match (d, wd) {
        (None, _) => true,
        (Some(d), Some(wd)) => wd <= d,
        (Some(_), None) => false,
    };
    (!(c <= wc && gone_with_wall)).then_some((c, d))
}

/// Store each phase in six bits. A demolition phase before creation is invalid, so those encodings can serve as sentinels.
fn pack_one((created, demolished): Lifetime) -> Option<u32> {
    let c = u32::try_from(created).ok().filter(|c| *c < 64)?;
    match demolished {
        Some(d) => {
            let d = u32::try_from(d).ok().filter(|d| (c..64).contains(d))?;
            Some((c << 6) | d)
        }
        None if c == 0 => Some(63 << 6),
        None => Some((c << 6) | (c - 1)),
    }
}

fn unpack_one(bits: u32) -> Lifetime {
    let (c, d) = ((bits >> 6) as usize, (bits & 0x3f) as usize);
    if c == 63 && d == 0 {
        return (0, None);
    }
    (c, (d >= c).then_some(d))
}

/// Pack two lifetimes in bits 0–6, 8–23 and 27. Leave bits 24–26 for wall layers and bits 29–30 for framing.
pub(crate) fn pack(a: Lifetime, b: Option<Lifetime>) -> Option<u32> {
    let second = match b {
        Some(b) => pack_one(b)?,
        None => NO_SECOND,
    };
    let lives = pack_one(a)? | (second << 12);
    Some(INFILL | (lives & 0x7f) | ((lives & 0x7fff80) << 1) | ((lives & 0x800000) << 4))
}

/// Decode an infill's opening lifetimes.
pub(crate) fn infill_of(bits: u32) -> Option<(Lifetime, Option<Lifetime>)> {
    if bits & INFILL == 0 || is_framing_layout(bits) {
        return None;
    }
    let lives = (bits & 0x7f) | ((bits & 0xffff00) >> 1) | ((bits & 0x8000000) >> 4);
    let second = lives >> 12;
    Some((unpack_one(lives & LIFETIME_MASK), (second != NO_SECOND).then(|| unpack_one(second))))
}

// Bit 28 distinguishes a conditional wall framing member from an infill. Bits 24 and 25 specify
// which openings must stand. Members do not carry layer tags.
const FRAMING_LAYOUT: u32 = 1 << 28;
const STANDING_SHIFT: u32 = 24;

pub(crate) fn framing_layout(a: Lifetime, b: Option<Lifetime>, standing: u32) -> Option<u32> {
    Some(pack(a, b)? | FRAMING_LAYOUT | crate::family::visibility::MEMBER | (standing << STANDING_SHIFT))
}

pub(crate) fn layout_shown(bits: u32, phase: Option<(usize, Option<&PhaseFilter>)>) -> bool {
    let Some((a, b)) = infill_of(bits & !FRAMING_LAYOUT) else { return false };
    let stands = |life| phase.is_none_or(|(at, filter)| !filled(life, at, filter));
    let standing = u32::from(stands(a)) | (u32::from(b.is_some_and(stands)) << 1);
    standing == (bits >> STANDING_SHIFT) & 0b11
}

pub(crate) fn is_framing_layout(bits: u32) -> bool {
    bits & (INFILL | FRAMING_LAYOUT) == INFILL | FRAMING_LAYOUT
}

/// Whether a view of the phase at `at` through `filter` fills what an infill whose `vis` reads `lives` stands for: each of
/// its openings not there, or not displayed.
pub(crate) fn fills((a, b): (Lifetime, Option<Lifetime>), at: usize, filter: Option<&PhaseFilter>) -> bool {
    filled(a, at, filter) && b.is_none_or(|b| filled(b, at, filter))
}

/// Whether a view of the phase at `at` through `filter` fills the opening of what stands `life`: where it isn't there, and
/// where the filter doesn't display it as what it is there.
pub(crate) fn filled(life: Lifetime, at: usize, filter: Option<&PhaseFilter>) -> bool {
    status_at(life.0, life.1, at).is_none_or(|status| filter.is_some_and(|f| f.of(status) == Presentation::NotDisplayed))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::engine::Session;
    use crate::geom::P2;
    use crate::graphics::testing::{PAPER, house, owned, pixel, plan, run};
    use crate::graphics::{Graphics, Look};
    use crate::view3d::Scene;

    const NEW: &str = "New Construction";

    fn id(v: Value) -> u64 {
        v["id"].as_u64().unwrap()
    }

    /// A door at x 2000 in the house's south wall, made in phase `made` (none: it follows its wall).
    fn door(s: &mut Session, made: Option<&str>) -> u64 {
        s.phase = made.map(str::to_string);
        let d = id(run(s, "door", json!({"at": [2000, 0]})));
        s.phase = None;
        d
    }

    /// Level 1's plan at `phase` through `filter`.
    fn shows(s: &mut Session, phase: &str, filter: Option<&str>) -> crate::render::Drawing {
        run(s, "graphics", json!({"view": 100000, "phase": phase, "phase_filter": filter}));
        plan(s, 100000)
    }

    /// Whether the plan at `phase` through `filter` leaves the door's opening in the south wall clear.
    fn open(s: &mut Session, phase: &str, filter: Option<&str>) -> bool {
        pixel(&shows(s, phase, filter), P2(2000.0, 0.0)) == PAPER
    }

    #[test]
    fn a_new_door_in_an_existing_wall_is_no_opening_before_it_is_made() {
        let mut s = Session::new();
        house(&mut s);
        door(&mut s, Some(NEW));
        assert!(!open(&mut s, "Existing", None), "the existing wall is whole: the door isn't made yet");
        assert!(open(&mut s, NEW, None));
        assert!(open(&mut s, NEW, Some("Show Previous + New")));
        assert!(!open(&mut s, NEW, Some("Show Previous + Demolished")), "a demolition plan doesn't show what is new, nor its hole");
    }

    #[test]
    fn a_demolished_door_is_open_where_it_comes_down_and_filled_after() {
        let mut s = Session::new();
        house(&mut s);
        let d = door(&mut s, None);
        run(&mut s, "modify", json!({"id": d, "params": {"Phase Demolished": NEW}}));
        assert!(open(&mut s, "Existing", None), "it stands in Existing");
        assert!(open(&mut s, NEW, Some("Show Previous + Demolished")), "its demolition is drawn, in an open wall");
        assert!(open(&mut s, NEW, Some("Show All")));
        assert!(!open(&mut s, NEW, Some("Show Previous + New")), "the infill: the wall is whole");
        assert!(!open(&mut s, NEW, Some("Show Complete")));
        // The infill is new where the door comes down: drawn by its category, its existing wall in halftone.
        let d = shows(&mut s, NEW, Some("Show Previous + New"));
        let (infill, wall) = (pixel(&d, P2(2000.0, 0.0)), pixel(&d, P2(4000.0, 0.0)));
        assert!(infill.0 < wall.0, "infill {infill:?}, wall {wall:?}");
        run(&mut s, "phase", json!({"name": "Fit-out"}));
        assert!(!open(&mut s, "Fit-out", None), "and stays whole after");
        let d = shows(&mut s, "Fit-out", Some("Show Previous + New"));
        assert_eq!(pixel(&d, P2(2000.0, 0.0)), pixel(&d, P2(4000.0, 0.0)), "after, it is the wall");
    }

    #[test]
    fn a_door_hidden_by_the_view_still_leaves_its_opening() {
        let mut s = Session::new();
        house(&mut s);
        door(&mut s, Some(NEW));
        run(&mut s, "graphics", json!({"view": 100000, "hide": ["doors"]}));
        assert!(open(&mut s, NEW, None));
    }

    #[test]
    fn a_door_made_where_one_comes_down_replaces_it() {
        let mut s = Session::new();
        house(&mut s);
        let old = door(&mut s, None);
        let e = s.execute("door", &json!({"at": [2000, 0]})).unwrap_err();
        assert!(e.contains("overlap"), "two doors standing at once: {e}");
        run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": NEW}}));
        s.phase = Some("Existing".into());
        let e = s.execute("door", &json!({"at": [2000, 0]})).unwrap_err();
        assert!(e.contains("overlap"), "both stand in Existing: {e}");
        s.phase = None;
        let new = door(&mut s, Some(NEW));
        assert_ne!(old, new);
        // Both are drawn where they stand together, the old one as demolished, and neither fills the other's opening.
        for filter in ["Show All", "Show Previous + Demolished", "Show Previous + New", "Show Complete"] {
            assert!(open(&mut s, NEW, Some(filter)), "{filter}");
        }
        let d = shows(&mut s, NEW, Some("Show All"));
        assert!(!owned(&d, old).is_empty() && !owned(&d, new).is_empty());
        // Nor in 3D: each keeps its hole, and neither's infill fills the other's.
        let Some(crate::model::Element::Door(o)) = s.model.elements.get(new) else { panic!("{new} is a door") };
        let wall = s.model.elements.id(o.host);
        for (phase, filter) in [("Existing", None), (NEW, Some("Show Previous + New")), (NEW, Some("Show Previous + Demolished"))] {
            let g = Graphics { phase: Some(phase.into()), phase_filter: filter.map(str::to_string), ..Graphics::default() };
            assert!(!filled_in_3d(&s, wall.unwrap(), &Look::with(&s.model, &g)), "{phase} {filter:?}");
        }
        // The replacement can't be taken down before the one it replaces is.
        let e = s.execute("modify", &json!({"id": old, "params": {"Phase Demolished": null}})).unwrap_err();
        assert!(e.contains("overlap"), "{e}");
    }

    /// Whether `look` shows anything of wall `wall` across the door's opening (x 1700 to 2300, 200 to 1800 up).
    fn filled_in_3d(s: &Session, wall: u64, look: &Look) -> bool {
        let scene = Scene::new(&s.model);
        scene.facets(look).any(|f| {
            let c = [0, 1, 2].map(|k| f.corners.iter().map(|q| q[k]).sum::<f64>() / 3.0);
            f.owner == wall && (1700.0..2300.0).contains(&c[0]) && (200.0..1800.0).contains(&c[2]) && c[1].abs() < 150.0
        })
    }

    #[test]
    fn three_d_fills_an_opening_where_the_door_isnt_there() {
        let mut s = Session::new();
        let walls = house(&mut s);
        let d = door(&mut s, None);
        run(&mut s, "modify", json!({"id": d, "params": {"Phase Demolished": NEW}}));
        let look = |phase: &str, filter: Option<&str>| {
            Look::with(&s.model, &Graphics { phase: Some(phase.into()), phase_filter: filter.map(str::to_string), ..Graphics::default() })
        };
        assert!(!filled_in_3d(&s, walls[0], &look("Existing", None)));
        assert!(!filled_in_3d(&s, walls[0], &look(NEW, Some("Show Previous + Demolished"))));
        assert!(filled_in_3d(&s, walls[0], &look(NEW, Some("Show Previous + New"))));
        assert!(!filled_in_3d(&s, walls[0], &look(NEW, None)), "with no filter, what comes down is drawn: open");
    }

    /// The look of a 3D view at `phase` through `filter`.
    fn look_at(s: &Session, phase: &str, filter: Option<&str>) -> Look {
        Look::with(&s.model, &Graphics { phase: Some(phase.into()), phase_filter: filter.map(str::to_string), ..Graphics::default() })
    }

    /// A door replaced in New Construction, the new one, of the same size, taken down in Fit-out: once both are gone the
    /// wall is whole again, in plan and in 3D, and where either stands it is open.
    #[test]
    fn a_door_replaced_and_then_taken_down_leaves_its_wall_whole() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "phase", json!({"name": "Fit-out"}));
        run(&mut s, "phase", json!({"name": "Later"}));
        let old = door(&mut s, None);
        run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": NEW}}));
        let new = door(&mut s, Some(NEW));
        run(&mut s, "modify", json!({"id": new, "params": {"Phase Demolished": "Fit-out"}}));
        for (phase, filter, whole) in [
            ("Existing", None, false),
            (NEW, Some("Show All"), false),
            (NEW, Some("Show Previous + New"), false),
            ("Fit-out", Some("Show All"), false),
            ("Fit-out", Some("Show Previous + New"), true),
            ("Later", None, true),
        ] {
            assert_eq!(!open(&mut s, phase, filter), whole, "plan, {phase} {filter:?}");
            assert_eq!(filled_in_3d(&s, walls[0], &look_at(&s, phase, filter)), whole, "3D, {phase} {filter:?}");
        }
    }

    /// Two new doors one after the other at one spot, of the same size: in Existing, before either, the wall is whole.
    #[test]
    fn two_doors_one_after_the_other_leave_the_existing_wall_whole() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "phase", json!({"name": "Fit-out"}));
        let first = door(&mut s, Some(NEW));
        run(&mut s, "modify", json!({"id": first, "params": {"Phase Demolished": "Fit-out"}}));
        door(&mut s, Some("Fit-out"));
        assert!(!open(&mut s, "Existing", None));
        assert!(filled_in_3d(&s, walls[0], &look_at(&s, "Existing", None)));
        for phase in [NEW, "Fit-out"] {
            assert!(open(&mut s, phase, None), "{phase}");
            assert!(!filled_in_3d(&s, walls[0], &look_at(&s, phase, None)), "{phase}");
        }
    }

    /// Three doors one after another at one spot: A from Existing, taken down in New Construction; B made there, taken down
    /// in Fit-out; C made in Fit-out. One stands in every phase, so no view fills the spot, in 3D or in plan.
    #[test]
    fn three_doors_one_after_another_never_fill_the_one_that_stands() {
        let mut s = Session::new();
        let walls = house(&mut s);
        run(&mut s, "phase", json!({"name": "Fit-out"}));
        run(&mut s, "phase", json!({"name": "Later"}));
        let a = door(&mut s, None);
        run(&mut s, "modify", json!({"id": a, "params": {"Phase Demolished": NEW}}));
        let b = door(&mut s, Some(NEW));
        run(&mut s, "modify", json!({"id": b, "params": {"Phase Demolished": "Fit-out"}}));
        door(&mut s, Some("Fit-out"));
        for phase in ["Existing", NEW, "Fit-out", "Later"] {
            for filter in [None, Some("Show All")] {
                assert!(!filled_in_3d(&s, walls[0], &look_at(&s, phase, filter)), "3D, {phase} {filter:?}");
                assert!(open(&mut s, phase, filter), "plan, {phase} {filter:?}");
            }
        }
    }

    #[test]
    fn a_section_cuts_the_wall_whole_where_the_door_isnt_there() {
        let mut s = Session::new();
        house(&mut s);
        door(&mut s, Some(NEW));
        // Across the south wall through the door's middle: 1500 along it is the wall's centre line, where the door's leaf is
        // drawn, so a point within the wall's thickness beside it.
        let section = id(run(&mut s, "section", json!({"start": [2000, -1500], "end": [2000, 1500]})));
        let mut at = |phase: &str| {
            run(&mut s, "graphics", json!({"view": section, "phase": phase}));
            let view = crate::render::section_fit(&s.model, section, 800, 600);
            let d = crate::render::section(&s.model, section, view);
            pixel(&d, P2(1450.0, 1000.0))
        };
        let (before, after) = (at("Existing"), at(NEW));
        assert_ne!(before, after, "cut whole in Existing, open once the door is made");
        assert_eq!(at("Existing"), before);
    }

    #[test]
    fn a_project_with_no_phases_draws_its_openings_as_before() {
        let mut s = Session::new();
        let walls = house(&mut s);
        door(&mut s, None);
        assert!(open(&mut s, NEW, None));
        assert!(!filled_in_3d(&s, walls[0], &Look::of_3d(&s.model)));
    }

    #[test]
    fn temporary_openings_overlap_other_openings_created_in_the_same_phase() {
        use super::coexist;

        assert!(coexist((1, Some(1)), (1, Some(1))));
        assert!(coexist((1, Some(1)), (1, None)));
        assert!(!coexist((1, Some(1)), (2, None)));
        assert!(!coexist((0, Some(1)), (1, Some(1))));
    }

    #[test]
    fn every_supported_lifetime_round_trips_as_either_opening() {
        let baseline = (63, None);
        for created in 0..super::super::MAX_PHASES {
            for demolished in (created..super::super::MAX_PHASES).map(Some).chain([None]) {
                let life = (created, demolished);
                for (a, b) in [(life, None), (life, Some(baseline)), (baseline, Some(life))] {
                    let bits = super::pack(a, b).unwrap();
                    assert_eq!(super::infill_of(bits), Some((a, b)));
                }
            }
        }
    }

    #[test]
    fn framing_layouts_follow_each_opening_lifetime() {
        let first = (0, Some(1));
        let second = (1, Some(2));
        for (phase, expected) in [(Some(0), 1), (Some(1), 3), (Some(2), 2), (Some(3), 0), (None, 3)] {
            for standing in 0..4 {
                let bits = super::framing_layout(first, Some(second), standing).unwrap();
                assert!(super::is_framing_layout(bits));
                assert_eq!(super::infill_of(bits), None);
                assert_eq!(super::layout_shown(bits, phase.map(|at| (at, None))), standing == expected);
            }
        }
    }

    /// Infills round-trip alongside layer tags, with distinct encodings from framing and family settings.
    #[test]
    fn infill_visibility_packing_coexists_with_layers_framing_and_family_settings() {
        use crate::family::visibility::{Visibility, packed, unpacked};
        use crate::geom::P2;
        for flags in 0u32..128 {
            let on = |k: u32| flags & (1 << k) == 0;
            let v = Visibility {
                plan: on(0),
                front_back: on(1),
                left_right: on(2),
                coarse: on(3),
                medium: on(4),
                fine: on(5),
                only_when_cut: !on(6),
            };
            for turn in [0.0, 0.3, 1.0, 1.5, 2.9, 3.1] {
                let bits = packed(Some(v), P2(f64::cos(turn), f64::sin(turn)));
                assert_eq!(bits & super::INFILL, 0, "{v:?} at {turn}");
                assert_eq!(super::infill_of(bits), None);
            }
        }
        assert_eq!(packed(None, P2(1.0, 0.0)), 0);
        for (a, b) in [((0, None), None), ((1, Some(1)), None), ((0, Some(3)), Some((3, None))), ((63, Some(63)), Some((63, None)))] {
            let bits = super::pack(a, b).unwrap();
            assert_eq!(super::infill_of(bits), Some((a, b)));
            assert_eq!(bits & (1 << 31), 0);
            assert_eq!(unpacked(bits), None, "an infill does not carry family visibility");
            use crate::family::visibility::{FRAMED, MEMBER, framing};
            assert_eq!(framing(bits), None);
            assert_eq!(framing(bits | FRAMED), Some(false));
            assert_eq!(framing(bits | MEMBER), Some(true));
            assert_eq!(super::infill_of(bits | FRAMED | MEMBER), Some((a, b)));
            for f in crate::model::Function::ALL {
                let layered = crate::family::visibility::with_layer(bits, f);
                assert_eq!(crate::family::visibility::layer(layered), Some(f));
                assert_eq!(super::infill_of(layered), Some((a, b)));
            }
        }
        assert_eq!(super::pack((64, None), None), None, "past the phases the bits hold, no infill");
    }

    /// Set `BIMCRAFT_PHASE_OPENINGS_DUMP` to an output folder to compare a replaced door, a new door and a
    /// demolished window across five phase settings in plan, section and 3D.
    #[test]
    fn phase_opening_screenshots() {
        let Ok(dir) = std::env::var("BIMCRAFT_PHASE_OPENINGS_DUMP") else { return };
        let mut s = Session::new();
        house(&mut s);
        let old = door(&mut s, None);
        run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": NEW}}));
        door(&mut s, Some(NEW));
        s.phase = Some(NEW.into());
        run(&mut s, "door", json!({"at": [5500, 0]}));
        s.phase = None;
        let window = id(run(&mut s, "window", json!({"at": [8000, 3000]})));
        run(&mut s, "modify", json!({"id": window, "params": {"Phase Demolished": NEW}}));
        run(&mut s, "section", json!({"start": [2000, -1500], "end": [2000, 1500]}));
        let shots: [(&str, &str, Option<&str>); 5] = [
            ("existing", "Existing", None),
            ("demolition", NEW, Some("Show Previous + Demolished")),
            ("new", NEW, Some("Show Previous + New")),
            ("complete", NEW, Some("Show Complete")),
            ("all", NEW, Some("Show All")),
        ];
        for (name, phase, filter) in shots {
            for view in ["Level 1", "Section 1", "{3D}"] {
                run(&mut s, "graphics", json!({"view": view, "phase": phase, "phase_filter": filter}));
                let file = format!("{dir}/{}-{name}.png", view.replace(['{', '}', ' '], ""));
                let mut p = json!({"view": view, "width": 1000, "height": 700, "path": file});
                if view == "{3D}" {
                    p["azimuth"] = json!(200);
                    p["elevation"] = json!(15);
                }
                run(&mut s, "render", p);
            }
        }
    }
}
