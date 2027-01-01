//! What shows through the doors, the windows and the voids of the walls a plan cuts: an area's colour and the flooring, where
//! nothing of the wall is under the gap; the colours alone over a window's sill.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::P2;
    use bimcraft_core::model::{Element, Id};
    use bimcraft_core::render::{self, Drawing, PAPER, Prim, Rgb, View};
    use serde_json::{Value, json};

    const FLOORING: Rgb = Rgb(30, 180, 50);
    /// What the starter type Livable fills its areas in.
    const LIVABLE: Rgb = Rgb(205, 225, 242);
    const LEVEL: Id = 100000;

    fn run(s: &mut Session, id: &str, p: Value) -> Value {
        s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
    }

    fn id_of(v: &Value) -> Id {
        v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}")) as Id
    }

    /// A 10 × 8 m house with a wall across it, a door in that wall and one outside, a window, and flooring to the walls' outsides.
    fn house() -> Session {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [10_000, 0], [10_000, 8_000], [0, 8_000]], "closed": true}));
        run(&mut s, "wall", json!({"points": [[5_000, 0], [5_000, 8_000]]}));
        run(&mut s, "door", json!({"at": [5_000, 4_000]}));
        run(&mut s, "door", json!({"at": [2_000, 0]}));
        run(&mut s, "window", json!({"at": [7_500, 0]}));
        s
    }

    fn floored(s: &mut Session) {
        run(s, "floor", json!({"boundary": [[-100, -100], [10_100, -100], [10_100, 8_100], [-100, 8_100]]}));
        let solid = json!({"pattern": "Solid fill", "color": [30, 180, 50]});
        run(s, "graphics", json!({"categories": {"floor": {"projection": {"background": solid}}}}));
    }

    fn draw(s: &Session, view: Id) -> Drawing {
        render::draw(&s.model, view, View { angle: 0.0, scale: 0.1, cx: 5_000.0, cy: 4_000.0, width: 1400, height: 1200 })
    }

    fn colours(d: &Drawing) -> impl Fn(f64, f64) -> Rgb + use<> {
        let pm = tiny_skia::Pixmap::decode_png(&render::png(d).expect("a picture")).expect("a png");
        let view = d.view;
        move |x, y| {
            let (x, y) = view.px(P2(x, y));
            let c = pm.pixel(x as u32, y as u32).expect("inside the picture");
            Rgb(c.red(), c.green(), c.blue())
        }
    }

    #[test]
    fn flooring_runs_through_a_doorway_and_stops_at_a_window() {
        let mut s = house();
        floored(&mut s);
        let d = draw(&s, LEVEL);
        let at = colours(&d);
        // Across the inside door's gap: in the wall, at its faces and just past them, where the gap was painted over.
        for x in [4_880.0, 4_960.0, 5_000.0, 5_040.0, 5_120.0] {
            assert_eq!(at(x, 3_950.0), FLOORING, "the doorway at {x}");
        }
        assert_eq!(at(2_050.0, 30.0), FLOORING, "the outside doorway");
        assert_ne!(at(5_000.0, 1_500.0), FLOORING, "the wall beside it hides the floor");
        assert_eq!(at(7_300.0, 70.0), PAPER, "the sill hides the floor under the window");
        assert_eq!(at(7_300.0, 130.0), FLOORING, "and nothing past the wall's face");
    }

    #[test]
    fn an_areas_colour_covers_its_doorways_and_windows() {
        let mut s = house();
        floored(&mut s);
        run(&mut s, "area_line", json!({"walls": "exterior"}));
        run(&mut s, "area", json!({"point": [2_500, 6_000], "name": "MAIN LEVEL", "type": "Livable"}));
        let plan = id_of(&run(&mut s, "area_plan", json!({"level": "Level 1"})));
        let d = draw(&s, plan);
        let at = colours(&d);
        assert_eq!(at(2_500.0, 3_000.0), LIVABLE, "the room");
        for x in [4_880.0, 5_000.0, 5_120.0] {
            assert_eq!(at(x, 3_950.0), LIVABLE, "the doorway at {x}");
        }
        assert_eq!(at(2_050.0, 30.0), LIVABLE, "the outside doorway");
        for y in [70.0, 130.0] {
            assert_eq!(at(7_300.0, y), LIVABLE, "the window at {y}");
        }
        let window = d.pick(d.view.px(P2(7_310.0, 40.0)), 1.0);
        assert!(matches!(window.and_then(|id| s.model.elements.get(id)), Some(Element::Window(_))), "the window is picked in its gap");
        assert_ne!(at(5_000.0, 1_500.0), LIVABLE, "a cut wall keeps its own fill over the colour");
        // No paper is left in any opening of a building all of whose plan is the area's.
        let inside = |q: &(f32, f32)| {
            let P2(x, y) = d.view.mm(*q);
            (0.0..10_000.0).contains(&x) && (0.0..8_000.0).contains(&y)
        };
        // Those at the start are under all the rest: what a click in a doorway finds.
        let first = d.prims.iter().position(|p| matches!(p, Prim::Fill { color, .. } if *color == LIVABLE)).expect("its fill");
        let bare = d.prims.iter().skip(first).any(|p| match p {
            Prim::Fill { rings, color } => *color == PAPER && rings.iter().any(|r| r.iter().all(inside)),
            _ => false,
        });
        assert!(!bare, "paper over the area's colour");
    }

    #[test]
    fn a_rooms_colour_measured_at_the_walls_centres_shows_in_a_window_and_a_doorway() {
        let mut s = house();
        for (name, colour, x) in [("West", [200, 220, 180], 2_500), ("East", [230, 200, 160], 7_500)] {
            run(&mut s, "type", json!({"category": "room", "name": name, "colour": colour}));
            run(&mut s, "room", json!({"point": [x, 4_000], "name": name, "type": name}));
        }
        let d = draw(&s, LEVEL);
        let at = colours(&d);
        let (west, east) = (at(3_000.0, 2_000.0), at(8_500.0, 2_000.0));
        assert!(west != PAPER && east != PAPER && west != east, "{west:?} {east:?}");
        assert_eq!((at(4_960.0, 3_950.0), at(5_040.0, 3_950.0)), (west, east), "each half of the doorway");
        assert_eq!(at(7_300.0, 70.0), east, "the window, inside the wall's centre");
    }

    #[test]
    fn a_doorway_is_still_picked_in_its_gap() {
        let mut s = house();
        let door = id_of(&run(&mut s, "door", json!({"at": [5_000, 6_500]})));
        let d = draw(&s, LEVEL);
        assert_eq!(d.pick(d.view.px(P2(5_010.0, 6_480.0)), 1.0), Some(door));
        let across = s.model.elements.iter().find_map(|(id, e)| match e {
            Element::Wall(w) if w.start.0 == 5_000.0 && w.end.0 == 5_000.0 => Some(*id),
            _ => None,
        });
        let wall = across.expect("the wall across the house");
        assert_eq!(d.pick_all(d.view.px(P2(5_010.0, 6_480.0)), 1.0), [door, wall], "then the wall it is in, which Tab reaches");
    }

    /// A door taken down and another made in its place: what fills the old one's opening leaves the new one's clear.
    #[test]
    fn a_doorway_replaced_in_a_later_phase_is_clear() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [10_000, 0]]}));
        let old = id_of(&run(&mut s, "door", json!({"at": [5_000, 0]})));
        run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": "New Construction"}}));
        let show = json!({"view": LEVEL, "phase": "New Construction", "phase_filter": "Show Previous + New"});
        run(&mut s, "graphics", show);
        assert_ne!(colours(&draw(&s, LEVEL))(5_000.0, 0.0), PAPER, "filled, with no door in its place");
        s.phase = Some("New Construction".into());
        run(&mut s, "door", json!({"at": [5_000, 0]}));
        for filter in ["Show Previous + New", "Show All", "Show Complete"] {
            run(&mut s, "graphics", json!({"view": LEVEL, "phase_filter": filter}));
            assert_eq!(colours(&draw(&s, LEVEL))(5_000.0, 0.0), PAPER, "{filter}");
        }
    }

    /// A window taken down and a door made in its place in the same phase: none of the window lies across the doorway.
    #[test]
    fn a_door_made_where_a_window_comes_down_is_clear() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [10_000, 0]]}));
        let old = id_of(&run(&mut s, "window", json!({"at": [5_000, 0]})));
        run(&mut s, "modify", json!({"id": old, "params": {"Phase Demolished": "New Construction"}}));
        floored(&mut s);
        s.phase = Some("New Construction".into());
        run(&mut s, "door", json!({"at": [5_000, 0]}));
        run(&mut s, "graphics", json!({"view": LEVEL, "phase": "New Construction", "phase_filter": "Show All"}));
        let d = draw(&s, LEVEL);
        let at = colours(&d);
        // The floor's own edge is along the wall's outside face.
        for y in (-80..=120).step_by(10) {
            assert_eq!(at(5_050.0, f64::from(y)), FLOORING, "at {y}");
        }
        assert!(d.owners.contains(&Some(old)), "beside it the window is still drawn");
    }

    /// A curved wall's gap is cut in pieces: no dot of its outline is left where two of them meet.
    #[test]
    fn a_doorway_in_a_curved_wall_is_clear() {
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[5_000, 1_000], [5_000, 7_000]], "arc": 180}));
        let wall = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Wall(_))).map(|(id, _)| *id).expect("a wall");
        run(&mut s, "door", json!({"wall": wall, "offset": 3_000}));
        for scale in [0.1, 0.02, 0.5] {
            let d = render::draw(&s.model, LEVEL, View { angle: 0.0, scale, cx: 5_000.0, cy: 4_000.0, width: 1400, height: 1200 });
            let short = d.prims.iter().zip(&d.owners).filter(|(p, o)| match p {
                Prim::Line { pts, .. } => {
                    let long: f32 = pts.windows(2).map(|w| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1)).sum();
                    **o == Some(wall) && f64::from(long) < 200.0 * scale
                }
                _ => false,
            });
            assert_eq!(short.count(), 0, "at {scale}");
        }
    }

    /// A plan drawn again after each edit is the plan drawn whole: the colour over a window's sill goes with its room's, however far
    /// from the window the edit that changed the room is.
    #[test]
    fn a_rooms_colour_over_a_sill_is_drawn_again_with_the_room() {
        use std::sync::Arc;
        let mut s = Session::new();
        run(&mut s, "wall", json!({"points": [[0, 0], [10_000, 0], [10_000, 8_000], [0, 8_000]], "closed": true}));
        run(&mut s, "window", json!({"at": [10_000, 4_000]}));
        run(&mut s, "window", json!({"at": [7_500, 8_000]}));
        let room = id_of(&run(&mut s, "room", json!({"point": [2_000, 2_000], "name": "West"})));
        let colour = |c: [u8; 3]| json!({"category": "room", "name": "Standard", "colour": c});
        run(&mut s, "type", colour([200, 120, 40]));
        floored(&mut s);
        let view = View { angle: 0.0, scale: 0.1, cx: 5_000.0, cy: 4_000.0, width: 1400, height: 1200 };
        let whole = |s: &Session| render::draw_near_kept(&Arc::clone(&s.model), LEVEL, view, false, None);
        let sill = |d: &Drawing| colours(d)(9_950.0, 3_700.0);
        let (first, mut kept) = whole(&s);
        let painted = sill(&first);
        let steps = [
            ("wall", json!({"points": [[5_000, 0], [5_000, 8_000]]}), false),
            ("undo", json!({}), true),
            ("redo", json!({}), false),
            ("room", json!({"point": [8_000, 2_000], "name": "East"}), true),
            ("delete", json!({"ids": [room]}), true),
            ("undo", json!({}), true),
            ("undo", json!({}), false),
        ];
        for (command, params, coloured) in steps {
            run(&mut s, command, params.clone());
            let (again, k) = render::draw_near_kept(&Arc::clone(&s.model), LEVEL, view, false, Some(kept));
            assert_eq!(sill(&again) == painted, coloured, "the sill after {command} {params}");
            assert!(render::png(&again).expect("a picture") == render::png(&whole(&s).0).expect("a picture"), "{command} {params}");
            kept = k;
        }
    }

    #[test]
    fn a_compound_walls_layers_stop_at_a_doorway() {
        let mut s = Session::new();
        run(
            &mut s,
            "type",
            json!({"category": "wall", "name": "Framed", "layers": [
                {"function": "finish", "thickness": 100}, {"function": "structure", "thickness": 200}, {"function": "finish", "thickness": 50}]}),
        );
        run(&mut s, "wall", json!({"points": [[0, 4_000], [10_000, 4_000]], "type": "Framed"}));
        run(&mut s, "door", json!({"at": [5_000, 4_000]}));
        floored(&mut s);
        for detail in ["coarse", "medium", "fine"] {
            run(&mut s, "graphics", json!({"detail_level": detail}));
            let d = draw(&s, LEVEL);
            let at = colours(&d);
            for y in (3_790..4_210).step_by(10) {
                assert_eq!(at(5_200.0, f64::from(y)), FLOORING, "{detail}, at {y}");
            }
        }
    }
}
