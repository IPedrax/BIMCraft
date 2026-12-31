//! A schedule's groups in its grid and in Schedule Properties, the headings columns share, a schedule split on its sheet, and a
//! schedule duplicated.

use super::*;

/// A box with six doors, two kinds of mark, in a schedule grouped by mark.
fn grouped() -> Harness<'static, BimApp> {
    let mut script = BOX.to_string();
    for i in 0..6 {
        script += &format!("\ndoor {{\"at\": [{}, {}]}}", 1000 + (i % 3) * 2200, if i < 3 { 0 } else { 6000 });
    }
    script += "\nparameter {\"name\": \"Comments\", \"kind\": \"text\", \"categories\": [\"door\"]}";
    let mut h = app(&script);
    for (i, id) in ids(&h, "door").into_iter().enumerate() {
        let mark = if i < 4 { "Ground" } else { "Upper" };
        h.state_mut().session.execute("modify", &json!({"id": id, "params": {"Comments": mark}})).unwrap();
    }
    let fields = json!(["Mark", "Comments", {"name": "Width", "total": true}, "Height"]);
    let sort = json!([{"field": "Comments", "header": true, "footer": true, "count": true}, "Mark"]);
    h.state_mut().session.execute("schedule", &json!({"name": "Doors", "category": "door", "fields": fields, "sort": sort})).unwrap();
    h.run();
    browse(&mut h, "Doors");
    h
}

fn on_screen(h: &Harness<BimApp>) -> bimcraft_core::model::Schedule {
    h.state().shown_schedule().expect("a schedule on screen").1
}

/// Where the line that says `label` stands in the grid.
fn at(h: &Harness<BimApp>, label: &str) -> egui::Rect {
    let view = h.state().view_rect;
    let mut there: Vec<egui::Rect> = h.get_all_by_label_contains(label).map(|n| n.rect()).filter(|r| view.contains(r.center())).collect();
    there.sort_by(|a, b| a.top().total_cmp(&b.top()));
    *there.first().unwrap_or_else(|| panic!("nothing says {label}"))
}

#[test]
fn groups_stand_between_the_rows_and_are_no_row_to_pick() {
    let mut h = grouped();
    let rows: Vec<egui::Rect> = h.state().schedule_rows.iter().map(|r| r.1).collect();
    assert_eq!(rows.len(), 6);
    let (first, foot, second) = (at(&h, "Ground (4)"), at(&h, "Total Ground (4)"), at(&h, "Upper (2)"));
    assert!(first.bottom() <= rows[0].top() + 0.5 && rows[3].bottom() <= foot.top() + 0.5, "{first} {foot}");
    assert!(foot.bottom() <= second.top() + 0.5 && second.bottom() <= rows[4].top() + 0.5, "{second}");
    // A click on a row picks its door; one on a group's heading or totals, nothing.
    click_at(&mut h, rows[4].center());
    let picked = h.state().selection.clone();
    assert_eq!(picked, h.state().schedule_rows[4].2);
    let here = h.state_mut().schedule_view().at;
    click_at(&mut h, foot.center());
    assert_eq!((h.state().selection.clone(), h.state_mut().schedule_view().at), (picked, here));
    // Nor does a double click there open a cell to type in.
    double_click_at(&mut h, foot.center());
    assert!(!h.state_mut().schedule_view().typing());
    // The keys go from row to row, over what stands between.
    click_at(&mut h, rows[3].center());
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state_mut().schedule_view().to.0, 4);
    assert_eq!(h.state().selection, h.state().schedule_rows[4].2);
}

#[test]
fn schedule_properties_gives_a_sort_field_its_header_its_footer_and_its_count() {
    let mut h = grouped();
    h.state_mut().run("schedule", json!({"name": "Doors", "sort": ["Comments"]}));
    h.state_mut().open_schedule_properties(2, None, Default::default());
    h.run();
    for label in ["Header", "Footer", "Show count"] {
        h.get_by_label(label).click();
        h.run();
    }
    let s = on_screen(&h).sort[0].clone();
    assert!(s.header && s.footer && s.count, "{s:?}");
    h.get_by_label("Grand totals").click();
    h.run();
    assert!(on_screen(&h).no_grand_total);
    // With neither header nor footer there is nothing to say the count.
    for label in ["Header", "Footer"] {
        h.get_by_label(label).click();
        h.run();
    }
    let s = on_screen(&h).sort[0].clone();
    assert!(!s.header && !s.footer && !s.count, "{s:?}");
}

#[test]
fn a_heading_is_written_over_the_columns_picked() {
    let mut h = grouped();
    // Width and Height, from the first row.
    h.state_mut().schedule_view().at = Some((0, 2));
    h.state_mut().schedule_view().to = (0, 3);
    let button = h.get_by_label("Column: Width").rect().center();
    click_at(&mut h, button);
    choose_item(&mut h, "Heading Above…");
    h.run();
    h.event(Event::Text("Size".into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
    let over: Vec<Option<String>> = on_screen(&h).fields.iter().map(|f| f.over.clone()).collect();
    assert_eq!(over, [None, None, Some("Size".into()), Some("Size".into())]);
    let (size, width, height, mark) = (at(&h, "Size"), at(&h, "Column: Width"), at(&h, "Column: Height"), at(&h, "Column: Mark"));
    assert!(size.bottom() <= width.top() + 0.5 && size.right() >= height.left(), "over both: {size} {width} {height}");
    assert!(mark.top() < width.top(), "the others are as tall as both");
    // Escape gives up what is being written.
    double_click_at(&mut h, size.center());
    h.run();
    h.event(Event::Text("Nothing".into()));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(on_screen(&h).fields[2].over.as_deref(), Some("Size"));
    // Its own menu takes it away.
    let size = at(&h, "Size").center();
    right_click_at(&mut h, size);
    choose_item(&mut h, "Remove");
    h.run();
    assert!(on_screen(&h).fields.iter().all(|f| f.over.is_none()));
}

#[test]
fn a_schedule_on_a_sheet_is_split_and_goes_on_on_the_next_from_properties() {
    let mut h = grouped();
    let doors = h.state().sheet;
    let Sheet::Table(schedule) = doors else { panic!("the schedule's page") };
    let sheets: Vec<Id> =
        ["A1", "A2"].iter().map(|n| h.state_mut().run("sheet", json!({"number": n, "name": n})).unwrap()["id"].as_u64().unwrap()).collect();
    let vp = h.state_mut().run("place", json!({"sheet": sheets[0], "view": schedule})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().open_sheet(Sheet::Paper(sheets[0]));
    h.state_mut().selection = vec![vp];
    h.run();
    let fill = |h: &mut Harness<BimApp>, label: &str, text: &str| {
        h.get_by_label(label).scroll_to_me();
        h.run();
        type_into(h, label, text);
        h.key_press(Key::Enter);
        h.run();
    };
    let split = |h: &Harness<BimApp>| match h.state().session.model.elements.get(vp) {
        Some(Element::Viewport(v)) => v.split,
        _ => panic!("the viewport"),
    };
    fill(&mut h, "Block Height", "35");
    assert_eq!(split(&h).map(|s| (s.height, s.blocks)), Some((Some(35.0), None)));
    fill(&mut h, "Blocks", "1");
    assert_eq!(split(&h).map(|s| (s.height, s.blocks)), Some((Some(35.0), Some(1))));
    // Said on the sheet too, without picking the schedule.
    h.state_mut().selection.clear();
    h.run();
    // It says what to do, and a click on it offers the sheets.
    h.get_by_label_contains("Continue on Sheet places them.").click();
    h.run();
    assert!(h.query_all_by_label("A2 - A2").count() > 1, "the browser's, and the menu's");
    h.key_press(Key::Escape);
    h.run();
    h.state_mut().selection = vec![vp];
    h.run();
    h.get_by_label("Continue on Sheet").scroll_to_me();
    h.run();
    h.get_by_label("Continue on Sheet").click();
    h.run();
    // The menu's, not the browser's.
    let there = h.get_all_by_label("A2 - A2").next().expect("the sheets to continue on");
    there.click();
    h.run();
    h.run();
    let on: Vec<bool> = h
        .state()
        .session
        .model
        .elements
        .values()
        .filter_map(|e| match e {
            Element::Viewport(v) => Some(v.continues.is_some()),
            _ => None,
        })
        .collect();
    assert_eq!(on, [false, true]);
    assert!(h.query_all_by_label("Continued on sheet A2").next().is_some());
    assert_eq!(h.state().status.text, "Continued on sheet A2");
    assert!(h.query_by_label_contains("no sheet").is_none(), "the next holds all that is left");
    // Carried on, it may not be told to leave nothing over.
    type_into(&mut h, "Blocks", "1");
    h.key_press(Key::Backspace);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(split(&h).map(|s| s.blocks), Some(Some(1)));
    let status = &h.state().status;
    assert!(status.error && status.text.starts_with("The rest of this schedule is placed elsewhere"), "{}", status.text);
    // Tall enough for every row, it leaves the next nothing, which is said there.
    fill(&mut h, "Block Height", "500");
    h.state_mut().open_sheet(Sheet::Paper(sheets[1]));
    h.state_mut().selection.clear();
    h.run();
    assert!(h.query_by_label("Nothing is left to continue here").is_some());
}

/// A schedule that finds no room on a sheet is placed there all the same, and the status bar says so without a command's words.
#[test]
fn a_schedule_past_the_papers_edge_is_said_in_plain_words() {
    let mut h = grouped();
    let fields = json!(["Mark", "Type", "Level", "Width", "Height", "Comments", "Count", "Opening Area"]);
    let doors = json!({"name": "All Doors", "category": "door", "fields": fields});
    let schedule = h.state_mut().run("schedule", doors).unwrap()["id"].as_u64().unwrap();
    let parameters =
        json!([{"name": "Sheet Width", "kind": "length", "value": 100}, {"name": "Sheet Height", "kind": "length", "value": 100}]);
    let block = json!({"name": "Tiny", "category": "title_block", "parameters": parameters, "types": {"Tiny": {}}});
    h.state_mut().run("family", block).unwrap();
    let sheet = |h: &mut Harness<BimApp>, n: &str, block: &str| {
        h.state_mut().run("sheet", json!({"number": n, "name": "Doors", "title_block": block})).unwrap()["id"].as_u64().unwrap()
    };
    let small = sheet(&mut h, "S1", "Tiny: Tiny");
    let large = sheet(&mut h, "L1", "none");
    let plain = |h: &Harness<BimApp>| {
        let status = &h.state().status;
        assert!(!status.error && !status.text.contains(['`', '×']), "{}", status.text);
        status.text.clone()
    };
    h.state_mut().place_view(small, "All Doors", json!({"sheet": small, "view": schedule}));
    assert!(plain(&h).starts_with("All Doors goes past the paper's edge on S1 - Doors: move it,"), "{}", plain(&h));
    let split = json!({"height": 35.0, "blocks": 1});
    let vp = h.state_mut().run("place", json!({"sheet": large, "view": schedule, "split": split})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().continue_on(vp, small);
    assert!(plain(&h).starts_with("Continued on sheet S1, past the paper's edge: move it,"), "{}", plain(&h));
}

#[test]
fn a_schedule_is_duplicated_from_the_browser_one_every_project_has_too() {
    let mut h = grouped();
    let doors = h.state().sheet;
    h.state_mut().duplicate_schedule(doors);
    h.run();
    assert_eq!(on_screen(&h).name, "Doors Copy 1");
    assert!(on_screen(&h).sort[0].header);
    h.state_mut().duplicate_schedule(Sheet::Schedule("wall"));
    h.run();
    assert_eq!(on_screen(&h).name, "Wall Schedule Copy 1");
    assert!(matches!(h.state().sheet, Sheet::Table(_)), "{:?}", h.state().status.text);
}

/// Pictures of the grid, of Schedule Properties and of a sheet, light and dark: `SHOTS=<folder> … schedule_group_shots -- --ignored`.
#[test]
#[ignore = "writes pictures"]
fn schedule_group_shots() {
    let folder = std::env::var("SHOTS").expect("SHOTS names a folder");
    let mut script = String::new();
    for level in 0..3 {
        if level > 1 {
            script += &format!("level {{\"name\": \"Level {}\", \"elevation\": {}}}\n", level + 1, level * 4000);
        }
        let on = format!("\"level\": \"Level {}\"", level + 1);
        script += &format!("wall {{\"points\": [[0,0],[24000,0],[24000,9000],[0,9000]], \"closed\": true, {on}}}\n");
        for i in 0..(9 - level * 2) {
            script += &format!("door {{\"at\": [{}, {}], {on}}}\n", 1500 + (i % 5) * 4400, if i < 5 { 0 } else { 9000 });
        }
    }
    for theme in ["light", "dark"] {
        let mut h = app(&script);
        h.set_size(vec2(1600.0, 1000.0));
        if theme == "dark" {
            h.ctx.set_theme(egui::Theme::Dark);
        }
        let fields = json!([{"name": "Mark"}, {"name": "Type"}, {"name": "Width", "over": "Size"}, {"name": "Height", "over": "Size"}, {"name": "Opening Area", "total": true}, {"name": "Count", "total": true}]);
        let sort = json!([{"field": "Level", "header": true, "footer": true, "count": true}, "Mark"]);
        let sc = json!({"name": "Doors by Level", "category": "door", "fields": fields, "sort": sort});
        let id = h.state_mut().run("schedule", sc).unwrap_or_else(|| panic!("{}", h.state().status.text))["id"].as_u64().unwrap();
        h.run();
        h.state_mut().open_sheet(Sheet::Table(id));
        h.run_steps(3);
        h.render().unwrap().save(format!("{folder}/grid-{theme}.png")).unwrap();
        h.state_mut().open_schedule_properties(2, None, Default::default());
        h.run_steps(3);
        h.render().unwrap().save(format!("{folder}/properties-{theme}.png")).unwrap();
        h.key_press(Key::Escape);
        h.run();
        let a = h.state_mut().run("sheet", json!({"number": "A601", "name": "Door Schedule"})).unwrap()["id"].as_u64().unwrap();
        let b = h.state_mut().run("sheet", json!({"number": "A602", "name": "Door Schedule"})).unwrap()["id"].as_u64().unwrap();
        let split = json!({"height": 90, "blocks": 2});
        let vp = h.state_mut().run("place", json!({"sheet": a, "view": id, "split": split})).unwrap()["id"].as_u64().unwrap();
        h.state_mut().open_sheet(Sheet::Paper(a));
        h.run_steps(3);
        h.render().unwrap().save(format!("{folder}/lost-{theme}.png")).unwrap();
        h.state_mut().run("place", json!({"sheet": b, "continues": vp}));
        h.state_mut().selection = vec![vp];
        h.run_steps(3);
        h.render().unwrap().save(format!("{folder}/sheet-{theme}.png")).unwrap();
        for (n, sheet) in [(1, a), (2, b)] {
            let png = bimcraft_core::render::png(&bimcraft_core::sheet::draw(&h.state().session.model, sheet).unwrap()).unwrap();
            std::fs::write(format!("{folder}/paper-{n}.png"), png).unwrap();
        }
    }
}
