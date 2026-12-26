//! View > Schedules > Graphic Schedule: made and opened, changed in its editor from its tab, and placed on a sheet, beside the
//! other kinds of schedule.

use super::*;

const DOOR: &str = r#"wall {"start": [0, 0], "end": [4000, 0], "level": "Level 1"}
door {"at": [2000, 0]}"#;

#[test]
fn a_graphic_schedule_opens_in_a_tab_is_edited_there_and_goes_on_a_sheet() {
    let mut h = app(DOOR);
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Graphic Schedule");
    let made: Vec<(u64, String)> = h.state().graphic_schedules().into_iter().map(|(id, name)| (id, name.to_string())).collect();
    let [(id, name)] = made.as_slice() else { panic!("one graphic schedule: {made:?}") };
    assert_eq!((h.state().sheet, h.state().showing_graphic_schedule()), (Sheet::Table(*id), Some(*id)));
    assert!(h.state().paper.detail.is_some(), "its drawing is on screen");
    assert_eq!(h.state().showing_column_schedule(), None);
    assert!(browser_row_in(&h, name).is_some(), "the Project Browser lists it");
    press(&mut h, "Edit Graphic Schedule…");
    assert!(h.state().table_edit.is_some(), "its editor opens from the tab");
    h.state_mut().table_edit = None;
    let sheet = h.state_mut().run("sheet", json!({"name": "Doors"})).and_then(|r| r["id"].as_u64()).expect("a sheet");
    h.state_mut().run("place", json!({"sheet": sheet, "view": id}));
    h.run();
    assert!(!h.state().status.error, "{}", h.state().status.text);
    assert_eq!(ids(&h, "viewport").len(), 1);
}
