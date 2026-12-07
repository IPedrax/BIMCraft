//! Building Codes through the app, with no window: the check, each discipline's code, a rule typed over, the Overview.

use super::*;
use crate::app::App;
use crate::discipline::Kind;

fn sections(app: &App) -> Vec<Section> {
    app.dialogs.discipline.as_ref().map(|o| o.dialog.sections()).unwrap_or_default()
}

fn texts(app: &App) -> Vec<String> {
    sections(app)
        .iter()
        .flat_map(|s| s.rows.iter().flatten())
        .filter_map(|c| match c {
            Cell::Text { text, .. } => Some(text.clone()),
            Cell::Button { label, .. } => Some(label.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_reply_is_read_by_what_it_holds_and_what_is_not_an_element_with_findings_is_left_out() {
    let reply = json!({"elements": [
        {"id": 100_100, "category": "stair", "findings": [{"rule": "riser", "message": "Riser 190 over 180"}, {"rule": "tread"}, 7]},
        {"category": "stair", "findings": []},
        "nonsense",
    ], "count": 2});
    let found = CodeCheck::read(&reply);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].id, found[0].findings.clone()), (100_100, vec!["Riser 190 over 180".to_string(), "tread".to_string()]));
    assert!(CodeCheck::read(&json!(null)).is_empty() && CodeCheck::read(&json!({"elements": 3})).is_empty());
}

#[test]
fn the_check_runs_through_the_command_and_a_finding_selects_its_element() {
    let mut app = App::sample();
    assert!(app.open_discipline(Kind::BuildingCodes));
    assert!(texts(&app).iter().any(|s| s == "Not checked yet"), "{:?}", texts(&app));
    app.discipline_press("run", 0);
    assert!(!texts(&app).iter().any(|s| s == "Not checked yet"), "it ran: {:?}", texts(&app));
    assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.error().is_none()));
    app.discipline_press("scope", 0);
    app.discipline_press("run", 0);
    assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.error().is_none()), "nothing selected: the whole project");

    // A run with findings, made by hand: its rows, and the elements a press selects.
    let outside = |id: Id| Outside { id, category: "stair".into(), findings: vec!["Riser 190 over 180".into()] };
    let mut c = CodeCheck::open();
    c.run = Some(Run { outside: vec![outside(100_001), outside(100_002)], count: 2, selected: false });
    let titles: Vec<String> = c.sections().into_iter().map(|s| s.title).collect();
    assert!(titles.iter().any(|t| t.ends_with("100001")) && titles.iter().any(|t| t.ends_with("100002")), "{titles:?}");
    c.press("select", 1, &mut app);
    assert_eq!(app.selection, [100_002]);
    c.press("select_all", 0, &mut app);
    assert_eq!(app.selection, [100_001, 100_002]);
    c.press("select", 99, &mut app);
    assert_eq!(app.selection, [100_001, 100_002], "a row that is not there selects nothing");
}

#[test]
fn each_discipline_tab_lists_its_code_and_a_section_opens_to_its_rules() {
    let mut app = App::sample();
    app.open_discipline(Kind::BuildingCodes);
    let tabs = app.dialogs.discipline.as_ref().map(|o| o.dialog.tabs()).unwrap_or_default();
    assert_eq!(tabs.len(), 2 + DISCIPLINES.len(), "the check, the five disciplines and the Overview");
    for (i, name) in tabs.iter().enumerate().skip(1).take(DISCIPLINES.len()) {
        app.discipline_press("tab", i);
        let said = texts(&app);
        assert!(said.iter().any(|s| s.starts_with("Code in force")), "{name}: {said:?}");
        assert!(app.dialogs.discipline.as_ref().is_some_and(|o| o.dialog.error().is_none()), "{name}");
    }
    app.discipline_press("tab", 1);
    let closed = texts(&app).len();
    app.discipline_press("section", 0);
    assert!(texts(&app).len() > closed, "a section opened lists its rules");
    app.discipline_press("section", 0);
    assert_eq!(texts(&app).len(), closed);
    app.discipline_press("tab", 99);
    assert!(app.dialogs.discipline.is_some());
}

/// The dialog of tab `tab`, driven by hand on `app`'s project.
fn on_tab(app: &mut App, tab: usize) -> CodeCheck {
    let mut c = CodeCheck::open();
    c.press("tab", tab, app);
    c
}

/// The place of the box named `name` among the open dialog's cells.
fn box_named(c: &CodeCheck, name: &str) -> Option<usize> {
    c.sections().into_iter().flat_map(|s| s.rows.into_iter().flatten()).find_map(|cell| match cell {
        Cell::Field { edit, name: n, .. } if n == name => Some(edit),
        _ => None,
    })
}

#[test]
fn the_base_code_is_chosen_and_an_amendment_added_and_taken_away_through_the_command() {
    let mut app = App::sample();
    // Another base for the first discipline.
    let mut c = on_tab(&mut app, 1);
    let bases = c.choice(0).expect("the base codes");
    let now = bases.current.expect("one is in force");
    let other = (0..bases.options.len()).find(|i| *i != now).expect("another base code");
    c.choose(0, other, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    let chosen = c.cat.as_ref().map(|cat| cat.bases[other].code.clone()).expect("the codes");
    assert_eq!(app.session.model.codes.base(Area::Architectural).code, chosen);
    assert_eq!(c.choice(0).and_then(|x| x.current), Some(other), "the list follows the project");
    assert_eq!(c.notes(), [t("Applied").to_string()]);
    c.choose(0, other, &mut app);
    assert!(c.error().is_none() && c.notes() == [t("Applied").to_string()], "the base already in force is not chosen again");

    // The first discipline with an amendment over one of its bases: that base chosen, the amendment added, then taken away.
    let mut done = false;
    for (i, area) in Area::ALL.into_iter().enumerate() {
        let mut c = on_tab(&mut app, i + 1);
        assert!(c.error().is_none(), "{area:?}: {:?}", c.error());
        let Some((base, code)) = c.cat.as_ref().and_then(|cat| {
            let over = |o: &Offer| cat.bases.iter().position(|b| b.code == o.amends);
            cat.amendments.iter().find_map(|o| over(o).map(|b| (b, o.code.clone())))
        }) else {
            continue;
        };
        c.choose(0, base, &mut app);
        assert!(c.error().is_none(), "{area:?}: {:?}", c.error());
        let at = c.cat.as_ref().and_then(|cat| cat.addable().iter().position(|o| o.code == code)).expect("the amendment can be added");
        assert_eq!(c.choice(1).map(|x| x.options.len() > at), Some(true));
        let before = app.session.model.codes.layers(area).len();
        c.choose(1, at, &mut app);
        assert!(c.error().is_none(), "{area:?}: {:?}", c.error());
        assert_eq!(app.session.model.codes.layers(area).len(), before + 1, "{area:?}");
        let held = c.cat.as_ref().map_or(0, |cat| cat.held.len());
        assert!(held >= 1);
        c.press("unamend", held - 1, &mut app);
        assert!(c.error().is_none(), "{area:?}: {:?}", c.error());
        assert_eq!(app.session.model.codes.layers(area).len(), before, "{area:?}");
        c.press("unamend", 99, &mut app);
        assert!(c.error().is_none(), "an amendment that is not there takes none away");
        done = true;
        break;
    }
    assert!(done, "some discipline has an amendment over its base");
}

#[test]
fn a_rule_typed_over_is_applied_for_the_project_and_the_sections_changes_taken_away() {
    let mut app = App::sample();
    let mut c = on_tab(&mut app, 1);
    let at = c.reply().and_then(|r| r["sections"].as_array()).and_then(|l| l.iter().position(|s| s["section"] == "stairs"));
    let stairs = at.expect("a stairs section");
    c.press("section", stairs, &mut app);
    let place = box_named(&c, "riser_max").expect("a box for riser_max");
    let in_force = |app: &App| app.session.model.resolve_code(Area::Architectural, "stairs").value["riser_max"].as_f64();
    let was = in_force(&app).expect("a number");
    assert!(c.foot().iter().any(|f| f.action == "apply" && !f.on), "nothing typed, nothing to apply");

    c.press("apply", 0, &mut app);
    assert_eq!(c.notes(), [t("Nothing changed").to_string()]);
    c.edit_mut(place).expect("the box").text = "tall".to_string();
    c.press("apply", 0, &mut app);
    assert!(c.error().is_some_and(|e| e.starts_with("riser_max")), "{:?}", c.error());
    assert_eq!(in_force(&app), Some(was), "what is no number changes nothing");

    c.edit_mut(place).expect("the box").text = format!("{}", was + 1.0);
    assert!(c.foot().iter().any(|f| f.action == "apply" && f.on), "a changed box can be applied");
    c.press("apply", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert_eq!(in_force(&app), Some(was + 1.0));
    assert!(
        c.open == Some(stairs) && c.rows.iter().any(|r| r.name == "riser_max" && r.layer == "project"),
        "the section stays open and says whose the rule is now"
    );
    assert!(c.foot().iter().any(|f| f.action == "reset" && f.on));

    c.press("reset", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert_eq!(in_force(&app), Some(was), "the section's changes are the code's again");
    assert!(c.foot().iter().any(|f| f.action == "reset" && !f.on));
}

#[test]
fn a_value_is_typed_as_the_rule_it_replaces_is_and_a_tick_is_a_change() {
    assert_eq!(shown(&json!(180.0)), "180");
    assert_eq!(shown(&json!(0.5)), "0.5");
    assert_eq!(shown(&json!("centre")), "centre");
    assert_eq!(typed_value(&json!(180.0), "180"), Ok(None));
    assert_eq!(typed_value(&json!(180.0), " 175,5 "), Ok(Some(json!(175.5))));
    for no in ["abc", "inf", "NaN", ""] {
        assert!(typed_value(&json!(180.0), no).is_err(), "{no:?}");
    }
    assert_eq!(typed_value(&json!("centre"), "centre"), Ok(None));
    assert_eq!(typed_value(&json!("centre"), "narrow_side"), Ok(Some(json!("narrow_side"))));
    assert_eq!(typed_value(&json!([1, 2]), "x"), Ok(None), "a list is not typed here");

    let mut app = App::sample();
    let mut c = CodeCheck::open();
    c.rows.push(Row {
        name: "open_risers".into(),
        value: json!(false),
        layer: "base".into(),
        source: String::new(),
        kind: String::new(),
        draft: Draft::Flag(false),
    });
    assert!(c.changes().is_ok_and(|c| c.is_empty()));
    c.press("flag", 0, &mut app);
    assert_eq!(c.changes().ok().and_then(|c| c.get("open_risers").cloned()), Some(json!(true)));
    c.press("flag", 5, &mut app);
    c.press("flag", 0, &mut app);
    assert!(c.changes().is_ok_and(|c| c.is_empty()), "ticked twice is not a change");
}

#[test]
fn a_region_preset_sets_all_five_disciplines_and_the_sites_numbers_are_typed_and_taken_away() {
    let mut app = App::sample();
    let mut c = on_tab(&mut app, 6);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert_eq!(c.tabs().len(), 7);
    let regions = c.choice(2).expect("the region presets");
    assert!(!regions.options.is_empty(), "BIMCraft has region presets");
    let other = (0..regions.options.len()).find(|i| Some(*i) != regions.current).expect("another region");
    c.choose(2, other, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    for d in Area::ALL {
        let pick = codes::presets()[other].choices.get(&d);
        let want = pick.map_or_else(|| codes::default_of(d).code.clone(), |k| k.code.clone());
        assert_eq!(app.session.model.codes.base(d).code, want, "{d:?}");
    }
    assert!(c.choice(2).and_then(|x| x.current).is_some(), "the list follows the project");
    assert!(app.undo(), "a region is one undo step");
    c.choose(2, 999, &mut app);
    assert!(c.error().is_none(), "a region that is not there changes nothing");

    let rain = box_named(&c, "rain_intensity (mm/h)").expect("a box for the rainfall");
    assert!(c.foot().iter().any(|f| f.action == "site" && !f.on), "nothing typed, nothing to apply");
    c.edit_mut(rain).expect("the box").text = "120".to_string();
    assert!(c.foot().iter().any(|f| f.action == "site" && f.on));
    c.press("site", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    let site = |app: &mut App| app.session.execute("site_climate", &json!({})).expect("the site");
    assert_eq!(site(&mut app)["rain_intensity"].as_f64(), Some(120.0));
    assert!(c.foot().iter().any(|f| f.action == "site" && !f.on), "what was applied is what the box shows");

    c.edit_mut(rain).expect("the box").text = "lots".to_string();
    c.press("site", 0, &mut app);
    assert!(c.error().is_some_and(|e| e.starts_with("rain_intensity")), "{:?}", c.error());
    c.edit_mut(rain).expect("the box").text = "5000".to_string();
    c.press("site", 0, &mut app);
    assert!(c.error().is_some(), "the core refuses a rainfall out of its range");
    assert_eq!(site(&mut app)["rain_intensity"].as_f64(), Some(120.0));
    c.edit_mut(rain).expect("the box").text.clear();
    c.press("site", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert!(site(&mut app).get("rain_intensity").is_none_or(Value::is_null), "an emptied box takes the number away");
}

#[test]
fn a_tabs_code_is_saved_under_a_name_and_an_amendment_made_over_it() {
    let mut app = App::sample();
    let mut c = on_tab(&mut app, 1);
    let before = app.session.model.codes.layers(Area::Architectural).len();
    c.press("create", 0, &mut app);
    assert!(c.error().is_some(), "an amendment needs a name");
    c.edit_mut(1).expect("the name box").text = "Office amendment".to_string();
    c.press("create", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert_eq!(app.session.model.codes.layers(Area::Architectural).len(), before + 1);
    assert!(c.edit(1).is_some_and(|e| e.text.is_empty()), "the name is taken in");
    assert!(c.cat.as_ref().is_some_and(|cat| cat.held.iter().any(|h| h == "Office amendment")));

    c.press("save", 0, &mut app);
    assert!(c.error().is_some(), "a code needs a name");
    c.edit_mut(0).expect("the name box").text = "Office stairs".to_string();
    c.press("save", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert_eq!(app.session.model.codes.base(Area::Architectural).code, "Office stairs", "the project is held to what it saved");
    assert!(c.edit(0).is_some_and(|e| e.text.is_empty()));
    assert_eq!(
        c.choice(0).and_then(|x| x.current).and_then(|i| c.cat.as_ref().map(|cat| cat.bases[i].code.clone())).as_deref(),
        Some("Office stairs")
    );
}

#[test]
fn a_tab_is_written_to_an_xml_file_and_all_five_are_and_an_unreadable_file_is_said() {
    let mut app = App::sample();
    let name = |tag: &str| std::env::temp_dir().join(format!("bimcraft-rune-codes-{tag}-{}.xml", std::process::id()));
    let (one, all) = (name("one"), name("all"));
    let mut c = on_tab(&mut app, 1);
    assert!(c.foot().iter().any(|f| f.action == "export" && f.file.is_some() && !f.filters.is_empty()));
    c.saved("export", one.clone(), &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert!(std::fs::metadata(&one).is_ok_and(|m| m.len() > 0), "the code was written");
    c.press("tab", 6, &mut app);
    assert!(c.foot().iter().any(|f| f.action == "export" && f.file.is_some()));
    c.saved("export", all.clone(), &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert!(
        std::fs::metadata(&all).is_ok_and(|m| m.len() > std::fs::metadata(&one).map_or(0, |m| m.len())),
        "five disciplines are more than one"
    );
    c.saved("other", one.clone(), &mut app);
    c.picked("import", 0, name("missing"), &mut app);
    assert!(c.error().is_some(), "a file that is not there is said");
    let _ = (std::fs::remove_file(&one), std::fs::remove_file(&all));
}

#[test]
fn a_table_a_list_or_an_object_is_edited_as_a_form_and_goes_back_as_the_whole_rule() {
    let mut app = App::sample();
    // The first rule, of any discipline, that is a table, a list or an object.
    let mut found = None;
    'tabs: for tab in 1..=5 {
        let mut c = on_tab(&mut app, tab);
        let sections = c.reply().and_then(|r| r["sections"].as_array()).map_or(0, Vec::len);
        for i in 0..sections {
            c.press("section", i, &mut app);
            if let Some(at) = c.rows.iter().position(|r| {
                matches!(r.draft, Draft::Fixed)
                    && (r.value.is_array() || r.value.is_object())
                    && !Tree::new(&r.value, TREE).edits.is_empty()
            }) {
                found = Some((tab, i, at));
                break 'tabs;
            }
        }
    }
    let (tab, section, at) = found.expect("a rule that is a table, a list or an object");
    let mut c = on_tab(&mut app, tab);
    c.press("section", section, &mut app);
    c.press("edit_rule", at, &mut app);
    assert!(c.tree.is_some(), "the rule is a form now");
    assert!(
        c.sections().len() == 1
            && c.sections()[0].rows.iter().flatten().any(|cell| matches!(cell, Cell::Field { edit, .. } if *edit >= TREE))
    );
    assert!(c.foot().iter().any(|f| f.action == "tree_apply") && c.foot().iter().any(|f| f.action == "tree_back"));
    c.press("tree_back", 0, &mut app);
    assert!(c.tree.is_none() && c.open == Some(section), "Back leaves the form, and the section stays open");

    c.press("edit_rule", at, &mut app);
    let first = c.tree.as_ref().and_then(|t| t.edits.first().map(|e| e.text.clone())).expect("a box");
    let boxed = c.edit(TREE).map(|e| e.text.clone());
    assert_eq!(boxed, Some(first), "a box of the form is the dialog's box");
    c.press("tree_apply", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert!(c.tree.is_none() && c.open == Some(section), "applied, and the section is open as it was");
    assert!(c.rows.iter().all(|r| r.layer != "project"), "nothing was changed, so the rule is still the code's");
}

#[test]
fn one_of_the_projects_own_codes_can_be_taken_away_and_one_of_bimcrafts_cannot() {
    let mut app = App::sample();
    let mut c = on_tab(&mut app, 1);
    let deletes = |c: &CodeCheck| {
        c.sections()
            .iter()
            .flat_map(|s| s.rows.iter().flatten())
            .filter(|cell| matches!(cell, Cell::Button { action: "delete_code", .. }))
            .count()
    };
    assert_eq!(deletes(&c), 0, "BIMCraft's codes have no Delete");
    let before = app.session.model.codes.layers(Area::Architectural).len();
    c.edit_mut(1).expect("the name box").text = "Office amendment".to_string();
    c.press("create", 0, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert_eq!(deletes(&c), 1, "the amendment the project made is its own");
    let held = c.cat.as_ref().map_or(0, |cat| cat.held.len());
    c.press("delete_code", held, &mut app);
    assert!(c.error().is_none(), "{:?}", c.error());
    assert_eq!(app.session.model.codes.layers(Area::Architectural).len(), before, "taken away");
    assert!(!app.session.model.codes.all(Area::Architectural).any(|(k, _)| k.code == "Office amendment"));
    c.press("delete_code", 99, &mut app);
    assert!(c.error().is_none(), "a code that is not there takes none away");
}
