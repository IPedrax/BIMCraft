//! The oracle: random edits of a small tower, each checked by what changed and by the whole model. The engine holds the
//! two checks to the same answer after every command a test runs (`Session::execute`); this drives it through edits
//! no other test makes, valid and not, from a seed, so a failure can be run again.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};
use crate::sample::tower::{Plate, tower_on};

/// xorshift64*: enough to pick edits, the same every run.
pub(crate) struct Dice(pub(crate) u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub(crate) fn mm(&mut self, span: i64) -> i64 {
        (self.next() % (2 * span as u64 + 1)) as i64 - span
    }
}

/// An element of one of `categories`, picked by the dice.
fn pick(s: &Session, dice: &mut Dice, categories: &[&str]) -> Option<Id> {
    let ids: Vec<Id> = s.model.elements.iter().filter(|(_, e)| categories.contains(&e.category())).map(|(id, _)| *id).collect();
    ids.get(dice.below(ids.len())).copied()
}

/// Frames the walls of the tower's type with a structure layer (`framing.rs`), its first slab on joists over a beam
/// (`framing/floor.rs`) and a gable roof beside it on rafters over another (`framing/roof.rs`), so random edits move, copy and
/// delete framed walls, the windows in them, the walls standing on the floor, the beams under it and the roof: their members
/// are worked out from them, and every cache must follow.
pub(crate) fn frame_some(s: &mut Session) {
    let walls: Vec<Id> = s
        .model
        .elements
        .iter()
        .filter(|(_, e)| matches!(e, Element::Wall(w) if w.type_name == "Exterior - 300mm"))
        .map(|(id, _)| *id)
        .collect();
    assert!(!walls.is_empty(), "the tower has walls to frame");
    s.execute("frame", &json!({"ids": walls})).unwrap_or_else(|e| panic!("{e}"));
    let floor = s.model.elements.iter().find(|(_, e)| matches!(e, Element::Floor(_))).map(|(id, _)| *id).expect("the tower has a slab");
    let joists =
        json!({"category": "floor", "name": "Joists 184", "layers": [{"function": "structure", "material": "Timber", "thickness": 184}]});
    for (cmd, p) in [
        ("type", joists),
        ("modify", json!({"id": floor, "type": "Joists 184"})),
        ("beam", json!({"points": [[0, 15_000], [36_000, 15_000]], "offset": -184})),
        ("frame", json!({"id": floor, "angle": 90})),
    ] {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    }
    // A gable roof beside it on rafters over a beam under its south slope (`framing/roof.rs`).
    let level = s.model.levels().first().map(|(id, _)| *id).expect("the tower has a level");
    let rafters =
        json!({"category": "roof", "name": "Rafters 235", "layers": [{"function": "structure", "material": "Timber", "thickness": 235}]});
    s.execute("type", &rafters).unwrap_or_else(|e| panic!("{e}"));
    let roof = s
        .execute(
            "roof",
            &json!({"boundary": [[40_000, 0], [48_000, 0], [48_000, 6000], [40_000, 6000]], "gables": [1, 3], "slope": 30,
                    "type": "Rafters 235", "level": level, "offset": 3000, "overhang": 0}),
        )
        .unwrap_or_else(|e| panic!("{e}"))["id"]
        .clone();
    let top = 3000.0 + 1500.0 * 30f64.to_radians().tan();
    for (cmd, p) in
        [("beam", json!({"points": [[40_000, 1500], [48_000, 1500]], "level": level, "offset": top})), ("frame", json!({"id": roof}))]
    {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
    }
}

pub(crate) fn edit(s: &mut Session, dice: &mut Dice) -> (String, Value) {
    let any = ["wall", "door", "window", "component", "structuralcolumn", "beam", "pipe", "conduit", "room", "ceiling", "tag"];
    let by = |dice: &mut Dice| json!([dice.mm(3000), dice.mm(3000)]);
    match dice.below(9) {
        0 | 1 => ("move".into(), json!({"ids": [pick(s, dice, &any)], "by": by(dice)})),
        2 => ("copy".into(), json!({"ids": [pick(s, dice, &any)], "by": by(dice)})),
        3 => ("delete".into(), json!({"ids": [pick(s, dice, &any)]})),
        4 => {
            let (x, y) = (dice.mm(18_000) + 18_000, dice.mm(18_000) + 18_000);
            ("wall".into(), json!({"points": [[x, y], [x + dice.mm(6000), y + dice.mm(6000)]], "height": 4000}))
        }
        5 => ("door".into(), json!({"at": [dice.mm(18_000) + 18_000, dice.mm(18_000) + 18_000]})),
        6 => (
            "rotate".into(),
            json!({"ids": [pick(s, dice, &["component", "structuralcolumn"])], "about": [18_000, 18_000], "angle": dice.mm(180)}),
        ),
        7 => {
            let wall = pick(s, dice, &["wall"]);
            ("move".into(), json!({"ids": [wall], "by": by(dice), "end": if dice.below(2) == 0 { "start" } else { "end" }}))
        }
        _ => ("room".into(), json!({"point": [dice.mm(18_000) + 18_000, dice.mm(18_000) + 18_000]})),
    }
}

#[test]
fn random_edits_of_a_tower_check_the_same_by_what_changed_as_whole() {
    let model = tower_on(Plate::SMALL, 1).unwrap();
    for seed in [1u64, 2, 3] {
        let mut s = Session::new();
        s.reset(model.clone(), None);
        // The first command checks the whole tower; from then on, the engine checks what each changes and, here, both.
        frame_some(&mut s);
        let mut dice = Dice(0x9e37_79b9_7f4a_7c15 ^ seed);
        let (mut done, mut refused) = (0, 0);
        for _ in 0..60 {
            let (cmd, p) = edit(&mut s, &mut dice);
            match s.execute(&cmd, &p) {
                Ok(_) => done += 1,
                Err(_) => refused += 1,
            }
        }
        assert!(done > 10 && refused > 0, "seed {seed}: {done} done, {refused} refused: the edits should do both");
        assert_eq!(s.model.check(), Ok(()));
        assert!(s.model.elements.values().any(|e| matches!(e, Element::Room(_))));
    }
}

/// A 2D edit of a plan: a detail line, a note, a filled region or a dimension made, moved, copied or taken away, a wall
/// its dimensions measure moved, an edit undone or redone.
fn edit_2d(s: &mut Session, dice: &mut Dice) -> (String, Value) {
    let any = ["line", "text", "region", "dimension"];
    let at = |dice: &mut Dice| [dice.mm(18_000) + 18_000, dice.mm(18_000) + 18_000];
    let by = |dice: &mut Dice| json!([dice.mm(3000), dice.mm(3000)]);
    match dice.below(12) {
        0 => {
            let a = at(dice);
            ("detail_line".into(), json!({"start": a, "end": [a[0] + dice.mm(4000), a[1] + dice.mm(4000)]}))
        }
        1 => ("text".into(), json!({"text": "Note", "at": at(dice)})),
        2 => {
            let [x, y] = at(dice);
            let (w, h) = (dice.mm(2000), dice.mm(2000));
            let c = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
            ("filled_region".into(), json!({"sketch": [[c[0], c[1]], [c[1], c[2]], [c[2], c[3]], [c[3], c[0]]]}))
        }
        // Across an office, from wall to wall: one of the long sides' rows.
        3 => {
            let (k, y) = (dice.below(12) as i64, if dice.below(2) == 0 { 2000 } else { 34_000 });
            ("dimension".into(), json!({"refs": [[3000 * k, y], [3000 * k + 3000, y]], "at": [3000 * k + 1500, y - 500]}))
        }
        4 | 5 => ("move".into(), json!({"ids": [pick(s, dice, &any)], "by": by(dice)})),
        6 => ("copy".into(), json!({"ids": [pick(s, dice, &any)], "by": by(dice)})),
        7 => ("delete".into(), json!({"ids": [pick(s, dice, &any)]})),
        // A wall slid along itself or moved across: the dimensions on it follow, or can't, and the edit is refused.
        8 => {
            let wall = pick(s, dice, &["wall"]);
            ("move".into(), json!({"ids": [wall], "by": if dice.below(2) == 0 { json!([dice.mm(500), 0]) } else { by(dice) }}))
        }
        9 => ("undo".into(), json!({})),
        10 => ("redo".into(), json!({})),
        _ => ("delete".into(), json!({"ids": [pick(s, dice, &["wall", "door"])]})),
    }
}

/// Random 2D edits of a tower's annotated plan, each checked by what changed and whole, and its library synced by what
/// changed and whole (the engine holds both to the same answer in tests).
#[test]
fn random_2d_edits_of_an_annotated_plan_check_and_sync_the_same_by_what_changed_as_whole() {
    let model = crate::sample::tower::annotated(Plate::SMALL, 1).unwrap_or_else(|e| panic!("{e}"));
    for seed in [1u64, 2, 3] {
        let mut s = Session::new();
        s.reset(model.clone(), None);
        s.execute("move", &json!({"ids": [], "by": [0, 0]})).ok();
        let mut dice = Dice(0x2d2d_2d2d_1234_5678 ^ seed);
        let (mut done, mut refused) = (0, 0);
        for _ in 0..80 {
            let (cmd, p) = edit_2d(&mut s, &mut dice);
            match s.execute(&cmd, &p) {
                Ok(_) => done += 1,
                Err(_) => refused += 1,
            }
        }
        assert!(done > 30 && refused > 0, "seed {seed}: {done} done, {refused} refused: the edits should do both");
        assert_eq!(s.model.check(), Ok(()));
        assert!(s.model.library_in_step());
    }
}

/// What a point given to a dimension measures to, found among the walls near it, is what every wall, door, window, column
/// and grid of the project would give: at the ends, faces, jambs and corners of a small tower's storey, and between them.
#[test]
fn a_point_finds_the_reference_and_the_end_near_it_that_every_element_would_give() {
    use crate::commands::{endpoint_near, endpoint_near_everywhere, reference_near, reference_near_everywhere};
    use crate::geom::P2;
    let mut s = Session::new();
    s.reset(crate::sample::tower::annotated(Plate::SMALL, 1).unwrap_or_else(|e| panic!("{e}")), None);
    s.execute("grid", &json!({"start": [-2000, 18_050], "end": [38_000, 18_050]})).unwrap();
    // A wall at a sharp angle to another, its mitre running far past its end.
    s.execute("wall", &json!({"points": [[9000, 30_000], [16_000, 30_400]], "height": 4000})).unwrap();
    // Footings round a corner of the plan: a pad, and two strips mitred at a sharp angle.
    s.execute("footing", &json!({"at": [-6000, -6000]})).unwrap();
    s.execute("strip_footing", &json!({"points": [[-14_000, -6000], [-9000, -6000], [-13_000, -5000]]})).unwrap();
    let m = &s.model;
    let level = m.guid(m.levels()[0].0);
    let mut dice = Dice(0x005e_edd1);
    let mut points = Vec::new();
    for (_, e) in m.elements.iter().filter(|(_, e)| matches!(e, Element::Wall(_) | Element::Door(_))).step_by(3) {
        let near = match e {
            Element::Wall(w) => [w.start, w.end, (w.start + w.end) * 0.5][dice.below(3)],
            Element::Door(o) => m.wall(o.host).map_or(P2(0.0, 0.0), |w| w.start + (w.end - w.start).unit() * o.offset),
            _ => continue,
        };
        points.push(near + P2(dice.mm(400) as f64, dice.mm(400) as f64));
    }
    // Round its columns, one at every grid crossing.
    let columns: Vec<P2> =
        m.elements.values().filter_map(|e| if let Element::StructuralColumn(c) = e { Some(c.at) } else { None }).collect();
    assert!(columns.len() > 10);
    for at in columns.into_iter().step_by(4) {
        points.push(at + P2(dice.mm(400) as f64, dice.mm(400) as f64));
    }
    points.push(P2(9000.0, 18_100.0));
    points.push(P2(16_050.0, 30_380.0));
    for at in [P2(-6000.0, -6000.0), P2(-9000.0, -6000.0), P2(-12_000.0, -6000.0)] {
        points.extend((0..12).map(|_| at + P2(dice.mm(900) as f64, dice.mm(900) as f64)));
    }
    assert!(points.len() > 40);
    let (mut found, mut ends, mut on_columns) = (0, 0, 0);
    for p in points {
        let first = reference_near(m, level, p, |_| true);
        assert_eq!(first, reference_near_everywhere(m, level, p, |_| true), "at {p:?}");
        found += usize::from(first.is_some());
        on_columns += usize::from(first.is_some_and(|r| matches!(m.elements.get(r.id), Some(Element::StructuralColumn(_)))));
        // Then one parallel to it, as a dimension's second reference is found.
        if let Some(line) = first.and_then(|r| m.reference_line(&r).ok()) {
            let keep = |l: crate::model::Line| crate::geom::parallel(line.0, line.1, l.0, l.1);
            let q = p + P2(0.0, 3000.0);
            assert_eq!(reference_near(m, level, q, keep), reference_near_everywhere(m, level, q, keep), "at {q:?}");
        }
        let end = endpoint_near(m, level, None, p);
        assert_eq!(end, endpoint_near_everywhere(m, level, None, p), "the end at {p:?}");
        ends += usize::from(end.is_some());
    }
    assert!(found > 20 && ends > 5 && on_columns > 2, "{found} references ({on_columns} on columns) and {ends} ends found");
}

/// An edit of the kinds the other mixes leave out: 3D dimensions and camera views, how a 3D view draws and
/// what it sketches on, a wall's top offset, a room's colour, a floor's shape points, split lines and falls, a roof with a
/// slope for each edge, a schedule of several categories, a length typed into a dimension and a segment locked, bars a beam is
/// reinforced with, plan symbols and a component of them, a spot slope, the project's voltages; then moved, copied, deleted,
/// undone and redone.
pub(crate) fn edit_more(s: &mut Session, dice: &mut Dice) -> (String, Value) {
    let at = |dice: &mut Dice| [dice.mm(15_000) + 18_000, dice.mm(15_000) + 18_000];
    let level = |s: &Session, dice: &mut Dice| {
        let levels = s.model.levels();
        levels.get(dice.below(levels.len())).map(|(id, _)| *id)
    };
    let new = ["dimension3d", "view3d", "roof", "rebar", "spot", "component", "schedule"];
    match dice.below(24) {
        0 => {
            let ([x, y], z) = (at(dice), dice.mm(2000) + 2000);
            let to = [x + dice.mm(6000), y, z];
            ("dimension_3d".into(), json!({"refs": [{"at": [x, y, z]}, {"at": to}], "at": [x, y - 1000 - dice.mm(500), z]}))
        }
        1 => {
            let [x, y] = at(dice);
            let p = json!({"eye": [x - 20_000, y - 20_000, 1700 + dice.mm(1000)], "target": [x, y, 1500]});
            ("camera".into(), p)
        }
        // A camera view's eye and target written back, as the 3D view does once the hand lets it be.
        2 => match pick(s, dice, &["view3d"]) {
            Some(v) => {
                let [x, y] = at(dice);
                ("camera".into(), json!({"view": v, "eye": [x - 15_000, y + 15_000, 3000], "target": [x, y, dice.mm(1000) + 1000]}))
            }
            None => ("camera".into(), json!({"eye": [-10_000, -10_000, 2000], "target": [18_000, 18_000, 0]})),
        },
        3 => (
            "graphic_display_options".into(),
            json!({"edges": dice.below(2) == 0, "silhouette": dice.below(5), "ambient_shadows": dice.below(2) == 0}),
        ),
        4 => ("work_plane".into(), json!({"level": level(s, dice), "offset": dice.mm(1000)})),
        5 => {
            let wall = pick(s, dice, &["wall"]);
            ("modify".into(), json!({"ids": [wall], "top_level": level(s, dice), "top_offset": dice.mm(1500)}))
        }
        6 => {
            ("type".into(), json!({"category": "room", "name": "Standard", "colour": [dice.below(256), dice.below(256), dice.below(256)]}))
        }
        7 => ("add_point".into(), json!({"id": pick(s, dice, &["floor", "roof"]), "at": at(dice), "offset": dice.mm(80)})),
        8 => {
            let a = at(dice);
            ("add_split_line".into(), json!({"id": pick(s, dice, &["floor", "roof"]), "a": a, "b": [a[0] + dice.mm(9000), a[1]]}))
        }
        9 => ("falls".into(), json!({"id": pick(s, dice, &["floor", "roof"]), "drains": [at(dice)], "fall": 1.5})),
        10 => ("reset_shape".into(), json!({"id": pick(s, dice, &["floor", "roof"])})),
        11 => {
            let [x, y] = at(dice);
            let (w, d) = (6000 + dice.below(6000) as i64, 6000 + dice.below(6000) as i64);
            let slopes: Vec<usize> = (0..4).map(|_| dice.below(4) * 10).collect();
            ("roof".into(), json!({"boundary": [[x, y], [x + w, y], [x + w, y + d], [x, y + d]], "slope": 0, "slopes": slopes}))
        }
        12 => {
            let roof = pick(s, dice, &["roof"]);
            ("modify".into(), json!({"ids": [roof], "slopes": [dice.below(3) * 15, 0, dice.below(3) * 15, 0]}))
        }
        13 => {
            let n = dice.below(1000);
            let categories = json!(["walls", "doors", "rooms"]);
            ("schedule".into(), json!({"name": format!("Mixed {n}"), "category": "multicategory", "categories": categories}))
        }
        // A length typed into a dimension (an office is 3000 wide, and less leaves its windows no room); or, now and then, one
        // across an office, from wall to wall.
        14 => match pick(s, dice, &["dimension"]) {
            Some(d) if dice.below(3) > 0 => ("dimension_value".into(), json!({"id": d, "value": 3000 + dice.below(3000)})),
            _ => {
                let k = dice.below(10) as i64;
                ("dimension".into(), json!({"refs": [[3000 * k, 2000], [3000 * k + 3000, 2000]], "at": [3000 * k + 1500, 1500]}))
            }
        },
        15 => ("dimension_constraint".into(), json!({"id": pick(s, dice, &["dimension"]), "locked": [0]})),
        16 => {
            let bars =
                json!({"cover": 25, "bottom": {"count": 2 + dice.below(3), "diameter": 16}, "stirrup": {"diameter": 5, "spacing": 150}});
            let mut p = json!({"host": pick(s, dice, &["beam"])});
            if let (Some(p), Some(bars)) = (p.as_object_mut(), bars.as_object()) {
                p.extend(bars.clone());
            }
            ("reinforce".into(), p)
        }
        17 => ("symbol_set".into(), json!({"set": "arei"})),
        18 => {
            let symbols: Vec<String> =
                s.model.families.iter().filter(|(_, f)| f.forms.is_empty() && !f.symbols.is_empty()).map(|(n, _)| n.clone()).collect();
            match symbols.get(dice.below(symbols.len())) {
                Some(family) => ("component".into(), json!({"family": family, "at": at(dice), "level": level(s, dice)})),
                None => ("symbol_set".into(), json!({"set": "arei"})),
            }
        }
        19 => ("spot_slope".into(), json!({"at": at(dice)})),
        20 => ("voltage".into(), json!({"name": format!("{} V", 100 + dice.below(300)), "nominal": 100 + dice.below(300)})),
        21 => {
            let by = json!([dice.mm(3000), dice.mm(3000)]);
            if dice.below(2) == 0 {
                ("move".into(), json!({"ids": [pick(s, dice, &new)], "by": by}))
            } else {
                ("copy".into(), json!({"ids": [pick(s, dice, &new)], "by": by}))
            }
        }
        22 => ("delete".into(), json!({"ids": [pick(s, dice, &new)]})),
        _ => (if dice.below(2) == 0 { "undo" } else { "redo" }.into(), json!({})),
    }
}

/// A room listed, one of those listed put on the plan, or one taken off it, moved, deleted, undone or redone; or an edit of
/// the building about them.
pub(crate) fn edit_rooms(s: &mut Session, dice: &mut Dice) -> (String, Value) {
    let at = |dice: &mut Dice| [dice.mm(18_000) + 18_000, dice.mm(18_000) + 18_000];
    let listed: Vec<Id> = s.model.elements.iter().filter(|(_, e)| matches!(e, Element::UnplacedRoom(_))).map(|(id, _)| *id).collect();
    let one = listed.get(dice.below(listed.len().max(1))).copied();
    match dice.below(8) {
        0 | 1 => ("room_add".into(), json!({"rooms": [{"name": format!("Listed {}", dice.below(100))}]})),
        2 | 3 => ("room".into(), json!({"point": at(dice), "place": one})),
        4 => ("room_unplace".into(), json!({"ids": [pick(s, dice, &["room"])]})),
        5 => ("delete".into(), json!({"ids": [one]})),
        6 => (if dice.below(2) == 0 { "undo" } else { "redo" }.into(), json!({})),
        _ => edit(s, dice),
    }
}

/// Rooms listed, placed and taken off their plans at random, each command checked by what changed and whole.
#[test]
fn random_rooms_listed_placed_and_unplaced_check_the_same_by_what_changed_as_whole() {
    let model = tower_on(Plate::SMALL, 1).unwrap();
    let mut taken = std::collections::BTreeSet::new();
    for seed in [1u64, 2, 3] {
        let mut s = Session::new();
        s.reset(model.clone(), None);
        let mut dice = Dice(0x5100_c0de_7a11_0113 ^ seed);
        for _ in 0..60 {
            let (cmd, p) = edit_rooms(&mut s, &mut dice);
            if s.execute(&cmd, &p).is_ok() {
                taken.insert(if p.get("place").is_some_and(|v| !v.is_null()) { "place".into() } else { cmd });
            }
        }
        assert_eq!(s.model.check(), Ok(()));
        assert!(s.model.library_in_step());
    }
    for cmd in ["room_add", "place", "room_unplace", "delete", "undo"] {
        assert!(taken.contains(cmd), "no `{cmd}` was taken: {taken:?}");
    }
}

/// The kinds `edit` and `edit_2d` leave out edited at random on a small tower, each command checked by what changed and whole, its library
/// synced both ways, and the plan drawn now and then from the lookup's elements and from every element (the engine and the
/// plan hold both to the same answer in tests).
#[test]
fn random_edits_of_the_other_kinds_check_sync_and_draw_the_same_by_what_changed_as_whole() {
    let model = tower_on(Plate::SMALL, 2).unwrap();
    let mut kinds = std::collections::BTreeSet::new();
    for seed in [1u64, 2, 3] {
        let mut s = Session::new();
        s.reset(model.clone(), None);
        s.execute("move", &json!({"ids": [], "by": [0, 0]})).ok();
        let level = s.model.levels()[0].0;
        let mut dice = Dice(0x3d3d_7a11_c0de_0188 ^ seed);
        let (mut done, mut refused) = (0, 0);
        for n in 0..70 {
            let (cmd, p) = edit_more(&mut s, &mut dice);
            match s.execute(&cmd, &p) {
                Ok(_) => {
                    done += 1;
                    kinds.insert(cmd);
                }
                Err(_) => refused += 1,
            }
            if n % 10 == 9 {
                crate::render::plan(&s.model, level, 800, 600);
            }
        }
        assert!(done > 25 && refused > 0, "seed {seed}: {done} done, {refused} refused: the edits should do both");
        assert_eq!(s.model.check(), Ok(()));
        assert!(s.model.library_in_step());
    }
    for cmd in [
        "dimension_3d",
        "camera",
        "graphic_display_options",
        "work_plane",
        "modify",
        "add_point",
        "roof",
        "schedule",
        "dimension_value",
        "reinforce",
        "symbol_set",
    ] {
        assert!(kinds.contains(cmd), "no `{cmd}` was taken: {kinds:?}");
    }
}

/// The kinds of element the random edits above don't reach: neither in the projects they start from nor made by them. A
/// cache kept from one command to the next ([the plan](../../docs/spatial-core-plan.md), piece 6) is only held to the full
/// computation for the kinds the oracles edit, so a kind named here needs its own oracle before such a cache reads it.
const NOT_EDITED_AT_RANDOM: &[&str] = &[
    "annotation",
    "area",
    "arealine",
    "cable",
    "cadimport",
    "circuit",
    "column",
    "columnschedule",
    "connection",
    "curb",
    "detail",
    "detailgroup",
    "dormercut",
    "downconductor",
    "drafting",
    "downspout",
    "duct",
    "elevation",
    "footing",
    "framingsystem",
    "graphiclegend",
    "grid",
    "groundconductor",
    "hedge",
    "creeper",
    "image",
    // Its own oracle: `irrigation::tests::random_edits_of_a_garden_leave_every_cache_as_made_whole`.
    "irrigationpipe",
    "link",
    "mass",
    "modelgroup",
    "nested",
    "array",
    "northarrow",
    "panelschedule",
    "part",
    "plantingarea",
    "planview",
    "pointcloud",
    "project",
    "propertyline",
    "railing",
    "ramp",
    "rebardetail",
    "refplane",
    "repeatingdetail",
    "revisioncloud",
    "roomseparator",
    "scopebox",
    "section",
    "sheet",
    "stair",
    "stripfooting",
    "structuralframing",
    "table",
    "toposolid",
    "soffit",
    "toposurface",
    // Its cache: `truss_tests`.
    "truss",
    "viewport",
    "wire",
];

/// Every kind of element is either edited at random by an oracle above or named in [`NOT_EDITED_AT_RANDOM`]: a new kind
/// fails here until whoever adds it decides which, so a cache never reads a kind no oracle holds it to unnoticed.
#[test]
fn every_kind_of_element_is_edited_at_random_or_named_as_not() {
    // serde names every variant when it meets one it doesn't know.
    let e = serde_json::from_value::<Element>(json!({"category": "nothing"})).unwrap_err().to_string();
    let kinds: std::collections::BTreeSet<&str> = e.split('`').skip(3).step_by(2).collect();
    assert!(kinds.len() > 30, "{e}");
    // What the oracles start from, and what their edits make.
    let mut framed = Session::new();
    framed.reset(tower_on(Plate::SMALL, 1).unwrap_or_else(|e| panic!("{e}")), None);
    frame_some(&mut framed);
    let annotated = crate::sample::tower::annotated(Plate::SMALL, 1).unwrap_or_else(|e| panic!("{e}"));
    let two = tower_on(Plate::SMALL, 2).unwrap_or_else(|e| panic!("{e}"));
    let made = [
        "wall",
        "door",
        "room",
        "line",
        "text",
        "region",
        "dimension",
        "dimension3d",
        "view3d",
        "roof",
        "rebar",
        "spot",
        "component",
        "schedule",
        "unplacedroom",
    ];
    let mut edited: std::collections::BTreeSet<String> = made.iter().map(|k| k.to_string()).collect();
    for m in [&framed.model, &annotated, &two] {
        for e in m.elements.values() {
            let v = serde_json::to_value(e).unwrap_or_else(|e| panic!("{e}"));
            edited.extend(v["category"].as_str().map(str::to_string));
        }
    }
    let missing: Vec<&str> = kinds.iter().copied().filter(|k| !edited.contains(*k) && !NOT_EDITED_AT_RANDOM.contains(k)).collect();
    assert!(missing.is_empty(), "no oracle edits these kinds; add them to one, or to NOT_EDITED_AT_RANDOM: {missing:?}");
    let stale: Vec<&&str> = NOT_EDITED_AT_RANDOM.iter().filter(|k| edited.contains(**k) || !kinds.contains(**k)).collect();
    assert!(stale.is_empty(), "these are edited at random now, or are no kind: take them out of NOT_EDITED_AT_RANDOM: {stale:?}");
}

/// Random edits of each kind the oracles above make, on a small tower and its annotated plan, each plan drawn again after them from
/// the draw before ([`crate::render::draw_near_kept`]), fitted and zoomed in, floor and ceiling: what is drawn again is held to the
/// whole plan drawn again, primitive for primitive, in the draw itself.
#[test]
fn random_edits_draw_a_plan_again_as_the_whole_plan_draws() {
    use crate::render::{View, draw_near_kept, plan_fit};
    type Edit = fn(&mut Session, &mut Dice) -> (String, Value);
    let towers = [
        ("edit", tower_on(Plate::SMALL, 1).unwrap(), edit as Edit),
        ("edit_2d", crate::sample::tower::annotated(Plate::SMALL, 1).unwrap_or_else(|e| panic!("{e}")), edit_2d as Edit),
        ("edit_more", tower_on(Plate::SMALL, 2).unwrap(), edit_more as Edit),
    ];
    for (name, model, edit) in towers {
        for seed in [1u64, 2] {
            let mut s = Session::new();
            s.reset(model.clone(), None);
            s.execute("move", &json!({"ids": [], "by": [0, 0]})).ok();
            let level = s.model.levels()[0].0;
            let fit = plan_fit(&s.model, level, 800, 600, false);
            let views = [fit, View { scale: fit.scale * 5.0, cx: fit.cx + 4000.0, cy: fit.cy - 3000.0, ..fit }];
            let mut kept: Vec<Option<crate::render::PlanKept>> = (0..4).map(|_| None).collect();
            let mut dice = Dice(0x5eed_a6a1_0000_0001 ^ seed);
            let (mut drawn, mut again) = (0, 0);
            for n in 0..50 {
                let (cmd, p) = edit(&mut s, &mut dice);
                let _ = s.execute(&cmd, &p);
                // Each view now and then, so a draw comes after one edit or several.
                for (k, view) in views.iter().enumerate() {
                    for (c, ceiling) in [false, true].into_iter().enumerate() {
                        let slot = k * 2 + c;
                        if (n + slot) % 3 != 0 {
                            continue;
                        }
                        let (_, next) = draw_near_kept(&s.model, level, *view, ceiling, kept[slot].take());
                        drawn += 1;
                        again += usize::from(next.again);
                        kept[slot] = Some(next);
                    }
                }
            }
            assert!(again * 3 >= drawn, "{name}, seed {seed}: only {again} of {drawn} plans drawn again");
        }
    }
}

/// Random edits of each kind the oracles above make, on small towers, a section and an elevation of each brought up to date after
/// them from the work before ([`crate::render::SectionWork::update_in_place`]): its solids and points are held to the whole work's in the
/// update itself, and here the picture and the drawing over it to the whole work's, pixel for pixel.
#[test]
fn random_edits_bring_a_section_up_to_date_as_the_whole_section_draws() {
    use crate::render::{
        SectionKept, SectionOverlay, SectionWork, png, section_fit_with, section_picture_kept_cancellable, section_picture_with,
    };
    type Edit = fn(&mut Session, &mut Dice) -> (String, Value);
    let towers =
        [("edit", tower_on(Plate::SMALL, 1).unwrap(), edit as Edit), ("edit_more", tower_on(Plate::SMALL, 2).unwrap(), edit_more as Edit)];
    for (name, model, edit) in towers {
        for seed in [1u64, 2] {
            let mut s = Session::new();
            s.reset(model.clone(), None);
            let views: Vec<Id> = [
                s.execute("section", &json!({"start": [-2000, 9000], "end": [40_000, 9000]})),
                s.execute("elevation", &json!({"facing": "south"})),
            ]
            .into_iter()
            .map(|r| r.unwrap_or_else(|e| panic!("{e}"))["id"].as_u64().unwrap_or_else(|| panic!("a view's id")))
            .collect();
            let mut before = std::sync::Arc::clone(&s.model);
            let mut work = SectionWork::new_deferred(&before);
            let mut dice = Dice(0x5ec7_10f0_0000_0001 ^ seed);
            let (mut done, mut kept) = (0, 0);
            // Each view framed once, so the picture after an edit can be made from the one before it.
            let framed: Vec<_> = views.iter().map(|id| section_fit_with(&before, &work, *id, 400, 300)).collect();
            let mut pictures: Vec<Option<SectionKept>> = views.iter().map(|_| None).collect();
            let (mut drawn, mut again_drawn) = (0, 0);
            for n in 0..30 {
                let (cmd, p) = edit(&mut s, &mut dice);
                let _ = s.execute(&cmd, &p);
                // Now and then, so an update comes after one edit or several.
                if n % 2 == 1 {
                    continue;
                }
                let m = std::sync::Arc::clone(&s.model);
                let again = work.update_in_place(&before, &m, &|| false) == Some(true);
                kept += usize::from(again);
                done += 1;
                if !again {
                    work = SectionWork::new_deferred(&m);
                }
                let whole = SectionWork::new(&m);
                for &id in &views {
                    let fit = section_fit_with(&m, &whole, id, 400, 300);
                    assert_eq!(fit, section_fit_with(&m, &work, id, 400, 300), "{name} {seed} #{n}: the fit");
                    let picture = section_picture_with(&m, &work, id, fit, &[]);
                    let theirs = section_picture_with(&m, &whole, id, fit, &[]);
                    let (Some(picture), Some(theirs)) = (picture, theirs) else { panic!("{name} {seed} #{n}: no picture") };
                    if let Err(e) = picture.same_as(&theirs) {
                        panic!("{name} {seed} #{n} after {cmd} {p}: the section's picture isn't the whole work's: {e}");
                    }
                    let over = png(&SectionOverlay::new(&m, &work, id, fit).draw(&m, Some(&picture)));
                    let whole_over = png(&SectionOverlay::new(&m, &whole, id, fit).draw(&m, Some(&theirs)));
                    assert!(over == whole_over, "{name} {seed} #{n} after {cmd} {p}: the drawing over the section isn't the whole work's");
                }
                // The picture of each, framed as it was, from the one before the edit: held to the picture made whole in the call.
                for (k, &id) in views.iter().enumerate() {
                    let slot = pictures.get_mut(k).unwrap_or_else(|| panic!("a slot"));
                    let (picture, next) = section_picture_kept_cancellable(&m, &work, (id, framed[k]), &[], slot.take(), &|| false)
                        .unwrap_or_else(|| panic!("{name} {seed} #{n}: no picture"));
                    let theirs = section_picture_with(&m, &whole, id, framed[k], &[]).unwrap_or_else(|| panic!("a picture"));
                    if let Err(e) = picture.same_as(&theirs) {
                        panic!("{name} {seed} #{n} after {cmd} {p}: the section's picture from the one before isn't the whole work's: {e}");
                    }
                    drawn += 1;
                    again_drawn += usize::from(next.again());
                    *slot = Some(next);
                }
                before = m;
            }
            assert!(kept * 2 >= done, "{name}, seed {seed}: only {kept} of {done} sections brought up to date");
            assert!(again_drawn * 3 >= drawn, "{name}, seed {seed}: only {again_drawn} of {drawn} pictures made from the one before");
        }
    }
}
