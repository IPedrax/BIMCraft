//! A long schedule on sheets, through `place`, `modify` and `delete`: its blocks, what they leave over, and where that goes on.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::model::{Element, Id, Model, Viewport};
    use bimcraft_core::sheet::{draw, split, viewport_size};
    use serde_json::{Value, json};

    fn run(s: &mut Session, cmd: &str, p: Value) -> Value {
        s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
    }

    fn id(v: &Value) -> Id {
        v["id"].as_u64().unwrap_or_else(|| panic!("no id in {v}"))
    }

    /// `n` walls, each its own mark, in a schedule by mark with a total, and a sheet.
    fn walls(n: usize) -> (Session, Id, Id) {
        let mut s = Session::new();
        run(&mut s, "parameter", json!({"name": "Mark", "kind": "text", "categories": ["wall"]}));
        for i in 0..n {
            let y = i as f64 * 1000.0;
            let w = run(&mut s, "wall", json!({"points": [[0.0, y], [4000.0, y]]}))["ids"][0].clone();
            run(&mut s, "modify", json!({"id": w, "params": {"Mark": format!("W{i:02}")}}));
        }
        let sc = json!({"name": "Walls", "category": "wall", "fields": ["Mark", {"name": "Length", "total": true}], "sort": ["Mark"]});
        let schedule = id(&run(&mut s, "schedule", sc));
        let sheet = id(&run(&mut s, "sheet", json!({"name": "Lists"})));
        (s, schedule, sheet)
    }

    fn viewport(s: &Session, id: Id) -> Viewport {
        match s.model.elements.get(id) {
            Some(Element::Viewport(v)) => v.clone(),
            _ => panic!("{id} is no viewport"),
        }
    }

    fn size(s: &Session, id: Id) -> (f64, f64) {
        let p = viewport_size(&s.model, &viewport(s, id)).unwrap();
        (p.0, p.1)
    }

    /// How many lines come before viewport `id`'s, and how many each of its blocks has.
    fn shown(s: &Session, id: Id) -> (usize, Vec<usize>) {
        split::shown(&s.model, id).unwrap_or_else(|| panic!("{id} splits nothing"))
    }

    #[test]
    fn blocks_alone_stand_as_even_as_they_come_and_hold_every_row() {
        let (mut s, schedule, sheet) = walls(10);
        let whole = run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "at": [200, 150]}));
        assert!(whole.get("rows_left").is_none(), "nothing is split");
        let (vp, one) = (id(&whole), size(&s, id(&whole)));
        run(&mut s, "modify", json!({"id": vp, "split": {"blocks": 3}}));
        assert_eq!(shown(&s, vp), (0, vec![4, 4, 3]), "ten walls and their total");
        let three = size(&s, vp);
        assert!((three.0 - (3.0 * one.0 + 10.0)).abs() < 0.5, "three wide and two gaps of 5 mm: {one:?} and {three:?}");
        assert!(three.1 < one.1 / 2.0 + 10.0);
        // Its top left corner is where it was.
        let at = viewport(&s, vp).at;
        assert!((at.0 - three.0 / 2.0 - (200.0 - one.0 / 2.0)).abs() < 1e-6, "{at:?}");
        assert!((at.1 + three.1 / 2.0 - (150.0 + one.1 / 2.0)).abs() < 1e-6, "{at:?}");
        // Split no more, it is as it was.
        run(&mut s, "modify", json!({"id": vp, "split": null}));
        assert_eq!((size(&s, vp), viewport(&s, vp).split), (one, None));
    }

    #[test]
    fn rows_left_over_run_on_to_the_next_sheet_and_follow_an_edit() {
        let (mut s, schedule, sheet) = walls(10);
        let first = run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "split": {"height": 45, "blocks": 1}}));
        let here = shown(&s, id(&first)).1[0];
        assert!(here > 1 && here < 10, "{here} lines");
        assert_eq!((&first["blocks"], &first["rows_left"]), (&json!([here]), &json!(10 - here)));
        assert_eq!(first["lines_left"], json!(11 - here), "and the total");
        assert_eq!(split::lost(&s.model, sheet).len(), 1);
        assert!(draw(&s.model, sheet).unwrap().notes.iter().any(|n| n.contains("not all on sheets")));
        assert!(size(&s, id(&first)).1 <= 45.1, "no taller than it may be");
        let other = id(&run(&mut s, "sheet", json!({"name": "More"})));
        let more = id(&run(&mut s, "place", json!({"sheet": other, "continues": id(&first)})));
        let kept = viewport(&s, more).split.unwrap();
        assert_eq!((kept.height, kept.blocks), (Some(45.0), None), "as tall, and as many as it takes");
        let (from, blocks) = shown(&s, more);
        assert_eq!((from, blocks.iter().sum::<usize>()), (here, 11 - here), "all that was left over");
        assert!(split::lost(&s.model, sheet).is_empty() && split::lost(&s.model, other).is_empty());
        assert!(draw(&s.model, sheet).unwrap().notes.is_empty());
        assert_eq!(split::next(&s.model, s.model.guid(id(&first))), Some(more));
        // The second is given what is left, however many there are.
        run(&mut s, "modify", json!({"id": more, "split": {"blocks": 2}}));
        let all = |s: &Session| shown(s, more).1.iter().sum::<usize>();
        assert_eq!(all(&s), 11 - here);
        // A wall gone, every row after it moves up, over the sheets.
        let wall = s.model.elements.iter().find(|(_, e)| e.category() == "wall").map(|(id, _)| *id).unwrap();
        run(&mut s, "delete", json!({"ids": [wall]}));
        assert_eq!((shown(&s, id(&first)).1[0], shown(&s, more).0, all(&s)), (here, here, 10 - here));
        assert!(!draw(&s.model, other).unwrap().prims.is_empty());
    }

    #[test]
    fn a_continuation_may_stand_on_the_same_sheet_and_outlives_what_it_carries_on() {
        let (mut s, schedule, sheet) = walls(12);
        let a = id(&run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "split": {"height": 30, "blocks": 1}})));
        let b = id(&run(&mut s, "place", json!({"sheet": sheet, "continues": a, "split": {"height": 30, "blocks": 1}})));
        let c = id(&run(&mut s, "place", json!({"sheet": sheet, "continues": b})));
        let second = shown(&s, b).0;
        assert!(shown(&s, c).0 > second && second > 0);
        run(&mut s, "delete", json!({"ids": [b]}));
        assert_eq!((viewport(&s, c).continues, shown(&s, c).0), (Some(s.model.guid(a)), second), "it closes the gap");
        run(&mut s, "delete", json!({"ids": [a]}));
        assert_eq!((viewport(&s, c).continues, shown(&s, c).0), (None, 0));
    }

    #[test]
    fn a_continuation_takes_the_blocks_its_sheet_has_room_for_and_the_rest_goes_on() {
        let (mut s, schedule, sheet) = walls(90);
        let mut last = id(&run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "split": {"height": 60, "blocks": 1}})));
        let mut sheets = 1;
        loop {
            let next = id(&run(&mut s, "sheet", json!({"name": format!("More {sheets}")})));
            let on = run(&mut s, "place", json!({"sheet": next, "continues": last}));
            assert!(on.get("warning").is_none(), "{on}");
            assert_eq!(split::past_edge(&s.model, id(&on)), Some((0, 0)), "all of it on the paper");
            (last, sheets) = (id(&on), sheets + 1);
            assert_eq!(split::lost(&s.model, next).is_empty(), on["lines_left"] == 0, "what has no room is said");
            if on["lines_left"] == 0 {
                break;
            }
            assert!(sheets < 20);
        }
        assert!(sheets > 2, "too many for one sheet");
        // Pushed past the edge, its rows are on no sheet.
        run(&mut s, "move", json!({"ids": [last], "by": [5000, 0]}));
        let on = viewport(&s, last).sheet;
        let (_, lost) = split::lost(&s.model, on)[0];
        assert_eq!(lost.lines, shown(&s, last).1.iter().sum::<usize>());
    }

    #[test]
    fn a_heading_never_ends_a_block() {
        let (mut s, schedule, sheet) = walls(6);
        run(&mut s, "schedule", json!({"name": "Walls", "sort": [{"field": "Mark", "header": true}]}));
        // A heading and a wall, six times, and the total.
        for height in 15..60 {
            let vp = run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "split": {"height": height}}));
            let (_, blocks) = shown(&s, id(&vp));
            assert_eq!(blocks.iter().sum::<usize>(), 13, "with no number of blocks, every line");
            let mut end = 0;
            for n in &blocks {
                end += n;
                assert!(*n == 1 || end == 13 || end % 2 == 0, "{height} mm: a heading ends a block of {blocks:?}");
            }
            run(&mut s, "delete", json!({"ids": [id(&vp)]}));
        }
    }

    #[test]
    fn a_groups_totals_never_start_a_block() {
        let (mut s, schedule, sheet) = walls(12);
        let sort = json!([{"field": "Type", "header": true, "footer": true}, {"field": "Level", "footer": true}, "Mark"]);
        run(&mut s, "schedule", json!({"name": "Walls", "sort": sort}));
        // A heading, twelve walls, two totals and the grand total: 13, 14 and 15 are sums.
        for height in 30..70 {
            let vp = run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "split": {"height": height}}));
            let (_, blocks) = shown(&s, id(&vp));
            assert_eq!(blocks.iter().sum::<usize>(), 16, "every line");
            // The three totals and a wall over them take four lines.
            let room = blocks.iter().max() >= Some(&4);
            let mut start = 0;
            for n in &blocks {
                assert!(!room || start < 13, "{height} mm: totals start a block of {blocks:?}");
                start += n;
            }
            run(&mut s, "delete", json!({"ids": [id(&vp)]}));
        }
    }

    #[test]
    fn a_continuation_with_nothing_left_draws_nothing_and_says_so() {
        let (mut s, schedule, sheet) = walls(10);
        let first = id(&run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "split": {"height": 45, "blocks": 1}})));
        let other = id(&run(&mut s, "sheet", json!({"name": "More"})));
        let bare = draw(&s.model, other).unwrap().prims.len();
        let more = id(&run(&mut s, "place", json!({"sheet": other, "continues": first})));
        assert!(split::lost(&s.model, other).is_empty());
        run(&mut s, "modify", json!({"id": first, "split": {"height": 500, "blocks": 1}}));
        let d = draw(&s.model, other).unwrap();
        assert_eq!(d.prims.len(), bare + 1, "the paper under it alone, no headings");
        assert!(d.notes.iter().any(|n| n.contains("nothing is left for it")), "{:?}", d.notes);
        let lost = split::lost(&s.model, other);
        assert_eq!(lost.iter().map(|(id, l)| (*id, l.idle, l.lines)).collect::<Vec<_>>(), [(more, true, 0)]);
        // Rows come again, and it shows them.
        run(&mut s, "modify", json!({"id": first, "split": {"height": 45, "blocks": 1}}));
        assert!(split::lost(&s.model, other).is_empty() && draw(&s.model, other).unwrap().prims.len() > bare + 1);
    }

    #[test]
    fn a_file_with_one_is_of_a_format_an_older_build_refuses_as_newer() {
        let (mut s, schedule, sheet) = walls(12);
        let a = id(&run(&mut s, "place", json!({"sheet": sheet, "view": schedule, "split": {"height": 30, "blocks": 1}})));
        let b = id(&run(&mut s, "place", json!({"sheet": sheet, "continues": a})));
        let file = s.model.to_json().unwrap();
        assert!(serde_json::from_str::<Value>(&file).unwrap()["format"].as_u64().unwrap() >= 32);
        let (back, left_out) = Model::read(&file).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(split::shown(&back, b), split::shown(&s.model, b));
    }

    #[test]
    fn a_graphic_schedule_is_placed_whole_and_duplicated() {
        let (mut s, _, sheet) = walls(1);
        let of = id(&run(&mut s, "graphic_schedule", json!({"category": "door"})));
        let e = s.execute("place", &json!({"sheet": sheet, "view": of, "split": {"blocks": 2}})).unwrap_err();
        assert!(e.contains("drawings, not rows"), "{e}");
        run(&mut s, "place", json!({"sheet": sheet, "view": of}));
        let copy = id(&run(&mut s, "duplicate_view", json!({"view": of})));
        assert!(matches!(s.model.elements.get(copy), Some(Element::Schedule(sc)) if sc.graphic.is_some()));
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        let (mut s, schedule, sheet) = walls(8);
        for split in [
            json!({}),
            json!({"height": 1}),
            json!({"height": 1e9}),
            json!({"blocks": 0}),
            json!({"blocks": 51}),
            json!({"blocks": 2, "gap": -1}),
            json!({"tall": 3}),
        ] {
            assert!(s.execute("place", &json!({"sheet": sheet, "view": schedule, "split": split})).is_err(), "{split}");
        }
        assert!(s.execute("place", &json!({"sheet": sheet, "view": 100000, "split": {"blocks": 2}})).is_err(), "a plan has no rows");
        let whole = id(&run(&mut s, "place", json!({"sheet": sheet, "view": schedule})));
        let e = s.execute("place", &json!({"sheet": sheet, "continues": whole})).unwrap_err();
        assert!(e.contains("leaves no rows over"), "{e}");
        run(&mut s, "modify", json!({"id": whole, "split": {"height": 30, "blocks": 1}}));
        let e = s.execute("modify", &json!({"id": whole, "continues": whole})).unwrap_err();
        assert!(e.contains("can't carry itself on"), "{e}");
        let e = s.execute("modify", &json!({"id": whole, "split": {"height": 1e308}})).unwrap_err();
        assert!(e.len() < 200, "{e}");
        let b = id(&run(&mut s, "place", json!({"sheet": sheet, "continues": whole})));
        assert!(s.execute("place", &json!({"sheet": sheet, "continues": whole})).is_err(), "carried on twice");
        assert!(s.execute("modify", &json!({"id": whole, "continues": b})).is_err(), "round to itself");
        assert!(s.execute("modify", &json!({"id": whole, "split": null})).is_err(), "it would leave nothing over");
        assert!(s.execute("place", &json!({"sheet": sheet, "view": schedule})).is_err(), "once on a sheet, as ever");
    }
}
