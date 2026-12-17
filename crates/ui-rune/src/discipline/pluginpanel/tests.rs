//! A plugin's panel with no window: the widgets as rows, the values as a call's parameters, an answer filling them, and a button waiting for its condition.

use bimcraft_plugin::{Choice as Offer, Column, Dock, EnabledWhen};
use serde_json::json;

use super::*;
use crate::app::App;

fn widgets() -> Vec<Widget> {
    vec![
        Widget::Label { text: "Totals".into() },
        Widget::Level { id: "level".into(), label: "Level".into() },
        Widget::Number { id: "min".into(), label: "Min".into(), unit: Unit::Length, min: Some(0.0), max: Some(100000.0), decimals: None },
        Widget::Checkbox { id: "outer".into(), label: "Outer only".into() },
        Widget::Select {
            id: "mode".into(),
            label: "Mode".into(),
            options: vec![Offer { value: json!("sum"), label: "Sum".into() }, Offer { value: json!("list"), label: "List".into() }],
        },
        Widget::Text { id: "name".into(), label: "Name".into(), readonly: false, multiline: false, unit: Unit::None },
        Widget::Button {
            id: "run".into(),
            label: "Summarise".into(),
            function: "summary".into(),
            enabled_when: Some(EnabledWhen { widget: "outer".into(), equals: json!(true) }),
        },
        Widget::Table {
            id: "rows".into(),
            columns: vec![
                Column { key: "level".into(), label: "Level".into(), width: Some(120.0), align: Default::default() },
                Column { key: "area".into(), label: "Area".into(), width: None, align: Default::default() },
            ],
        },
        Widget::TextPanel { id: "note".into(), height: None },
    ]
}

fn panel() -> PluginPanel {
    PluginPanel {
        plugin: "rooms".into(),
        plugin_name: "Rooms".into(),
        id: "areas".into(),
        title: "Area Summary".into(),
        order: 0,
        dock: Dock::Right,
        on_open: None,
        refresh: Some("summary".into()),
        widgets: widgets(),
    }
}

/// The dialog on the sample house, looked at as `opened` does.
fn dialog(app: &App) -> PanelDialog {
    let mut d = PanelDialog::new(panel());
    d.look(Info::of(app));
    d
}

fn cells(d: &PanelDialog) -> Vec<Cell> {
    d.sections().into_iter().flat_map(|s| s.rows).flatten().collect()
}

fn words(d: &PanelDialog) -> Vec<String> {
    cells(d)
        .into_iter()
        .filter_map(|c| match c {
            Cell::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn the_widgets_are_rows_of_words_boxes_lists_a_check_box_a_button_and_a_table() {
    let app = App::sample();
    let d = dialog(&app);
    let all = cells(&d);
    let count = |is: fn(&Cell) -> bool| all.iter().filter(|c| is(c)).count();
    assert_eq!(count(|c| matches!(c, Cell::Field { .. })), 2, "the number and the text");
    assert_eq!(count(|c| matches!(c, Cell::Pick { .. })), 2, "the level and the choice");
    assert_eq!(count(|c| matches!(c, Cell::Check { .. })), 1);
    assert_eq!(count(|c| matches!(c, Cell::Button { .. })), 1);
    let said = words(&d);
    assert!(said.contains(&"Totals".to_string()) && said.contains(&"Min (mm)".to_string()), "{said:?}");
    assert!(said.contains(&"Level".to_string()) && said.contains(&"Area".to_string()), "the table has its headings: {said:?}");
    let level = d.choice(1).expect("the choice of the second list");
    assert_eq!(level.options, vec!["Sum".to_string(), "List".to_string()]);
    let levels = d.choice(0).expect("the levels of the house");
    assert_eq!(levels.options.len(), app.session.model.levels().len(), "the project's levels");
    assert_eq!((d.title().as_str(), d.about().as_str()), ("Area Summary", "Rooms"));
    assert_eq!(d.foot().iter().map(|f| f.action).collect::<Vec<_>>(), ["refresh", "close"], "a panel that has a refresh offers it");
}

#[test]
fn a_call_gets_what_the_widgets_hold_and_a_number_that_is_none_names_its_field() {
    let mut app = App::sample();
    let mut d = dialog(&app);
    let first = app.session.model.levels().first().map(|(_, l)| l.name.clone()).unwrap_or_default();
    let p = d.params().unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(p.get("level"), Some(&json!(first)), "a list holds its first entry at once");
    assert_eq!((p.get("outer"), p.get("mode"), p.get("name")), (Some(&json!(false)), Some(&json!("sum")), Some(&json!(""))));
    assert!(!p.contains_key("min"), "a number left blank is not sent");

    d.edits[0] = TextEdit::new("1500");
    assert_eq!(d.press("check", 0, &mut app), Outcome::Keep);
    d.choose(1, 1, &mut app);
    let p = d.params().unwrap_or_else(|why| panic!("{why}"));
    let mm = app.session.model.units.parse("1500").unwrap_or_default();
    assert_eq!((p.get("min"), p.get("outer"), p.get("mode")), (Some(&json!(mm)), Some(&json!(true)), Some(&json!("list"))));

    d.edits[0] = TextEdit::new("far");
    assert_eq!(d.params().err().as_deref(), Some("Min: A number is expected"));
    d.edits[0] = TextEdit::new("200000");
    assert_eq!(d.params().err().as_deref(), Some("Min: Out of range"));
}

#[test]
fn an_answer_fills_the_widgets_the_table_and_the_text_and_an_id_the_panel_lacks_goes_to_the_log() {
    let app = App::sample();
    let mut d = dialog(&app);
    let reply = json!({"panel": {
        "values": {"min": 2000, "outer": true, "mode": "list", "name": "Zed", "nope": 1},
        "text": "Counted 3",
        "table": {"rows": [["L1", 12.5], ["L2"]]},
    }});
    let notes = d.answered(&reply);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].0 == Level::Info && notes[0].1.contains("nope"), "{notes:?}");
    assert_eq!(d.edits[0].text, app.session.model.units.field(2000.0));
    assert_eq!((d.edits[1].text.as_str(), d.checks[0], d.picks[1].current), ("Zed", true, 1));
    let said = words(&d);
    assert!(said.contains(&"Counted 3".to_string()) && said.contains(&"L1".to_string()) && said.contains(&"12.5".to_string()), "{said:?}");
    assert!(d.error().is_none());
    // An answer that is an error says so in red, and takes nothing back.
    d.answered(&json!({"panel": {"error": "No rooms"}}));
    assert_eq!(d.error(), Some("No rooms"));
    assert!(d.checks[0] && words(&d).contains(&"L1".to_string()));
}

#[test]
fn an_answer_that_is_not_a_panel_is_said_in_the_panel_and_a_report_is_shown_under_it() {
    let app = App::sample();
    let mut d = dialog(&app);
    let notes = d.answered(&json!({"panel": 5}));
    assert!(notes.iter().any(|(level, _)| *level == Level::Warning), "{notes:?}");
    assert!(d.error().is_some_and(|e| e.contains("couldn't be shown")), "{:?}", d.error());
    let notes = d.answered(&json!({"report": {"text": "# Rooms\n\nall fine", "format": "markdown"}}));
    assert!(notes.is_empty(), "{notes:?}");
    let sections = d.sections();
    assert_eq!(sections.last().map(|s| s.title.as_str()), Some("Report"));
    assert!(words(&d).iter().any(|w| w.contains("all fine")), "{:?}", words(&d));
    let notes = d.answered(&json!({"report": 7}));
    assert_eq!(notes.len(), 1, "a report that cannot be read is one line in the log: {notes:?}");
}

#[test]
fn a_button_waits_for_its_condition_and_a_call_the_core_refuses_is_said_in_the_panel() {
    let mut app = App::sample();
    let mut d = dialog(&app);
    let on = |d: &PanelDialog| cells(d).iter().find_map(|c| if let Cell::Button { on, .. } = c { Some(*on) } else { None });
    assert_eq!(on(&d), Some(false), "it waits for Outer only");
    assert_eq!(d.press("call", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_none(), "a button that is not ready calls nothing");
    d.press("check", 0, &mut app);
    assert_eq!(on(&d), Some(true));
    // The plugin is not in this session, so the core refuses the call and the panel says it.
    assert_eq!(d.press("call", 0, &mut app), Outcome::Keep);
    assert!(d.error().is_some(), "{:?}", d.error());
    assert_eq!(d.press("close", 0, &mut app), Outcome::Close);
}

#[test]
fn the_lists_of_levels_and_names_follow_the_project_and_keep_the_one_in_force_by_its_words() {
    let mut app = App::sample();
    let mut d = dialog(&app);
    let info = |levels: &[&str]| Info { levels: levels.iter().map(|s| s.to_string()).collect(), ..Info::default() };
    d.look(info(&["A", "B", "C"]));
    d.choose(0, 1, &mut app);
    assert_eq!(d.picks[0].current, 1);
    d.look(info(&["C", "B"]));
    assert_eq!(d.picks[0].current, 1, "B is still B, though it moved");
    d.look(info(&["X"]));
    assert_eq!(d.picks[0].current, 0, "and a level that is gone leaves the first");
    d.look(info(&[]));
    assert!(d.choice(0).is_none(), "no levels, no list to choose from");
    d.choose(1, 7, &mut app);
    assert_eq!(d.picks[1].current, 0, "a choice that is not there changes nothing");
}

#[test]
fn numbers_in_other_units_are_read_and_shown_as_the_widget_says() {
    let m = Units::Millimetres;
    assert_eq!(read_number(m, Unit::Angle, "90\u{b0}"), Some(90.0));
    assert_eq!(read_number(m, Unit::None, "1e999"), None, "a number that is not finite is none");
    assert_eq!(read_number(m, Unit::Length, "3 m"), m.parse("3 m"));
    assert!(read_number(m, Unit::Area, "42.5 m2").is_some());
    assert_eq!(show_number(m, Unit::Angle, 45.0), "45");
    assert!(caption("Area", Unit::Area, m).starts_with("Area ("), "{}", caption("Area", Unit::Area, m));
}
