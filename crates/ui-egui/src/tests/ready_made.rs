//! View > Schedules > Schedule/Quantities: the ready-made schedules at the head of its list.

use super::*;

/// The box with a door and a window, and New Schedule open.
fn open(before: impl FnOnce(&mut dyn FnMut(&str, Value))) -> Harness<'static, BimApp> {
    let mut h = app(BOX);
    let s = &mut h.state_mut().session;
    let mut run = |c: &str, p: Value| {
        s.execute(c, &p).unwrap_or_else(|e| panic!("{c}: {e}"));
    };
    run("units", json!({"length": "ft-in"}));
    before(&mut run);
    h.run();
    menu(&mut h);
    h
}

fn menu(h: &mut Harness<BimApp>) {
    h.state_mut().tab = Tab::View;
    h.run();
    press(h, "Schedules");
    press(h, "Schedule/Quantities…");
    assert!(h.state().new_schedule.is_some());
}

/// The row of the list, not that name in the browser or on a view's tab: it lines up with the list's headings.
fn row(h: &Harness<BimApp>, label: &str) -> egui::Rect {
    let left = h.get_by_label("Ready-made").rect().left();
    let off = |r: &egui::Rect| (r.left() - left).abs();
    h.get_all_by_label(label).map(|n| n.rect()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap()
}

fn choose(h: &mut Harness<BimApp>, label: &str) {
    let at = row(h, label).center();
    click_at(h, at);
    h.run();
}

#[test]
fn a_room_finish_schedule_is_a_pick_and_ok() {
    let mut h = open(|_| {});
    choose(&mut h, "Room Finish Schedule");
    // What it is for, its columns, and what it adds, before anything is made.
    h.get_by_label("One row for each room, by its number, with its finishes");
    h.get_by_label("Number, Name, Floor Finish, Base Finish, Wall Finish, Ceiling Finish, Comments");
    h.get_by_label("Adds these parameters to the project: Floor Finish, Base Finish, Wall Finish, Ceiling Finish");
    assert!(h.state().session.model.parameters.is_empty());
    press(&mut h, "OK");
    let (_, sc) = h.state().shown_schedule().unwrap();
    assert_eq!((sc.name.as_str(), sc.fields.len()), ("Room Finish Schedule", 7));
    assert_eq!(h.state().session.model.parameters.len(), 4);
    // Nothing left to choose.
    assert!(h.state().new_schedule.is_none() && h.state().schedule_dialog.is_none());
    // There now, it says so, and another is made beside it.
    menu(&mut h);
    assert_eq!(h.state().new_schedule.as_ref().unwrap().there(), ["room_finish_schedule"]);
    choose(&mut h, "Room Finish Schedule");
    press(&mut h, "OK");
    assert_eq!(h.state().shown_schedule().unwrap().1.name, "Room Finish Schedule 2");
}

#[test]
fn a_double_click_makes_it_and_the_projects_own_opens_filled() {
    let mut h = open(|_| {});
    let at = row(&h, "Door Schedule").center();
    double_click_at(&mut h, at);
    h.run();
    assert!(h.state().new_schedule.is_none());
    assert!(matches!(h.state().sheet, Sheet::Schedule("door")));
    assert_eq!(h.state().shown_schedule().unwrap().1.fields.len(), 8);
}

#[test]
fn a_name_there_is_never_overwrites_it() {
    let mut h = open(|run| {
        run("schedule", json!({"name": "Finishes", "category": "rooms", "fields": ["Name"]}));
    });
    choose(&mut h, "Room Finish Schedule");
    type_into(&mut h, "Name:", "Finishes");
    press(&mut h, "OK");
    assert!(h.state().new_schedule.is_some(), "it stays open to be named again");
    assert!(h.state().status.error && h.state().status.text.contains("Finishes"));
    assert!(h.state().session.model.parameters.is_empty());
    type_into(&mut h, "Name:", "Finishes, Level 1");
    press(&mut h, "OK");
    assert_eq!(h.state().shown_schedule().unwrap().1.name, "Finishes, Level 1");
}

#[test]
fn what_it_left_out_stays_over_the_schedule_until_dismissed() {
    let mut h = open(|run| {
        run("parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["wall"]}));
    });
    choose(&mut h, "Door Schedule");
    press(&mut h, "OK");
    let said = "Fire Rating is left out. The project's Fire Rating is a number parameter of walls. To get the column, add doors to it in Project Parameters.";
    h.get_by_label(said);
    // Another view, and back.
    h.state_mut().open_sheet(Sheet::Schedule("window"));
    h.run();
    assert!(h.query_by_label(said).is_none());
    h.state_mut().open_sheet(Sheet::Schedule("door"));
    h.run();
    h.get_by_label(said);
    press(&mut h, "Dismiss");
    assert!(h.query_by_label(said).is_none());
}

#[test]
fn enter_makes_it_and_the_way_to_the_parameter_is_beside_what_is_left_out() {
    let mut h = open(|run| {
        run("parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["wall"]}));
    });
    // Nothing picked, Enter does nothing.
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().new_schedule.is_some());
    choose(&mut h, "Window Schedule");
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().new_schedule.is_none() && matches!(h.state().sheet, Sheet::Schedule("window")));
    menu(&mut h);
    choose(&mut h, "Door Schedule");
    h.get_by_role_and_label(Role::Link, "Project Parameters").click();
    h.run();
    assert!(h.state().new_schedule.is_none() && h.state().parameter_manager.is_some());
    assert_eq!(ids(&h, "schedule").len(), 1, "no door schedule is made");
    // Closed, New Schedule is back as it was, by what the project's parameters are now.
    h.state_mut().run("parameter", json!({"name": "Fire Rating", "categories": ["door", "wall"]}));
    h.state_mut().parameter_manager = None;
    h.run();
    h.get_by_label("Mark, Width, Height, Type, Operation, Fire Rating, Hardware Set, Comments");
    press(&mut h, "OK");
    assert_eq!(h.state().shown_schedule().unwrap().1.fields.len(), 8);
}

#[test]
fn a_column_left_out_is_added_in_its_place_once_there_can_be_one() {
    let mut h = open(|run| {
        run("parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["wall"]}));
        run("door", json!({"at": [1500, 0], "mark": "101"}));
    });
    choose(&mut h, "Door Schedule");
    h.get_by_label("Fills the project's Door Schedule.");
    press(&mut h, "OK");
    // Another made and seen meanwhile doesn't take the note away.
    menu(&mut h);
    choose(&mut h, "Room Finish Schedule");
    press(&mut h, "OK");
    h.state_mut().open_sheet(Sheet::Schedule("door"));
    h.run();
    assert!(h.query_by_label("Add Column").is_none());
    h.state_mut()
        .run("schedule", json!({"name": "Door Schedule", "fields": ["Mark", "Type", "Operation", "Comments"], "calculate": "exact"}));
    h.state_mut().run("parameter", json!({"name": "Fire Rating", "categories": ["door", "wall"]}));
    h.run();
    h.get_by_label("Fire Rating can be a column now.");
    press(&mut h, "Add Column");
    // In the table drawn, not only in its fields.
    h.get_by_label("Fire Rating");
    let sc = h.state().shown_schedule().unwrap().1;
    let names: Vec<&str> = sc.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Mark", "Type", "Operation", "Fire Rating", "Comments"]);
    assert!(h.query_by_label("Add Column").is_none() && h.query_by_label("Dismiss").is_none());
    // One step back and it is offered again; back to before the schedule, there is nothing to say of it.
    h.state_mut().run("undo", json!({}));
    h.run();
    h.get_by_label("Add Column");
}

#[test]
fn a_name_refused_is_said_until_the_window_closes() {
    let mut h = open(|run| {
        run("schedule", json!({"name": "Finishes", "category": "rooms", "fields": ["Name"]}));
    });
    choose(&mut h, "Room Finish Schedule");
    type_into(&mut h, "Name:", "Finishes");
    press(&mut h, "OK");
    assert!(h.state().status.error);
    press(&mut h, "Cancel");
    assert!(h.state().new_schedule.is_none() && !h.state().status.error && h.state().status.text.is_empty());
}

#[test]
fn finish_totals_makes_the_ticked_ones_in_one_step() {
    let named = |h: &Harness<BimApp>| -> Vec<String> {
        let m = &h.state().session.model;
        let all = m
            .elements
            .values()
            .filter_map(|e| if let bimcraft_core::model::Element::Schedule(sc) = e { Some(sc.name.clone()) } else { None });
        all.filter(|n| n.contains("Finish Totals")).collect()
    };
    let mut h = open(|run| run("schedule", json!({"template": "base_finish_totals"})));
    assert!(h.query_by_label("Floor Finish Totals").is_none(), "the four are one entry");
    choose(&mut h, "Finish Totals");
    h.get_by_label("Makes these schedules:");
    h.get_by_label("Adds these parameters to the project: Floor Finish, Wall Finish, Ceiling Finish");
    assert!(h.query_by_label("Name:").is_none(), "each has its own name");
    press(&mut h, "Ceiling Finish Totals");
    h.get_by_label("Adds these parameters to the project: Floor Finish, Wall Finish");
    press(&mut h, "OK");
    assert!(h.state().new_schedule.is_none());
    assert_eq!(h.state().shown_schedule().unwrap().1.name, "Floor Finish Totals", "the first is opened");
    assert_eq!(named(&h), ["Base Finish Totals", "Floor Finish Totals", "Wall Finish Totals"]);
    h.state_mut().run("undo", json!({}));
    h.run();
    assert_eq!(named(&h), ["Base Finish Totals"], "one step");
    // With all of them there, there is nothing for OK to do.
    menu(&mut h);
    choose(&mut h, "Finish Totals");
    press(&mut h, "OK");
    assert_eq!(named(&h).len(), 4);
    menu(&mut h);
    choose(&mut h, "Finish Totals");
    press(&mut h, "OK");
    assert!(h.state().new_schedule.is_some() && named(&h).len() == 4);
}

/// The window in the looks, to look at: run with `BIMCRAFT_READY_MADE_DUMP` a folder.
#[test]
fn the_ready_made_schedules_in_their_looks() {
    let Ok(folder) = std::env::var("BIMCRAFT_READY_MADE_DUMP") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let save = |h: &mut Harness<BimApp>, name: String| {
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{name}.png"))).unwrap();
    };
    for (name, dark) in [("light", false), ("dark", true)] {
        let mut h = open(|run| {
            run("parameter", json!({"name": "Fire Rating", "kind": "number", "categories": ["wall"]}));
            run("schedule", json!({"template": "room_areas"}));
            for (x, mark) in [(1500, "101"), (3500, "102"), (5500, "103")] {
                run("door", json!({"at": [x, 0], "mark": mark}));
            }
        });
        h.ctx.set_theme(if dark { egui::ThemePreference::Dark } else { egui::ThemePreference::Light });
        h.set_size(vec2(1280., 800.));
        h.run();
        save(&mut h, format!("opened-{name}"));
        for (label, file) in [
            ("Room Finish Schedule", "finishes"),
            ("Room Finish Quantities", "finish-quantities"),
            ("Finish Totals", "finish-totals"),
            ("Window Schedule", "windows"),
            ("Door Schedule", "doors"),
        ] {
            choose(&mut h, label);
            save(&mut h, format!("{file}-{name}"));
        }
        press(&mut h, "OK");
        save(&mut h, format!("door-schedule-made-{name}"));
        h.state_mut().run("parameter", json!({"name": "Fire Rating", "categories": ["door", "wall"]}));
        save(&mut h, format!("door-schedule-offered-{name}"));
    }
}
