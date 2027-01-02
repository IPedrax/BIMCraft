//! A title block's labels typed over on their sheet (`title_block_labels.rs`): the first click selects the title block, the next
//! one on a label opens a field over it, and what is typed goes where the label's parameter is kept.
use super::*;
use bimcraft_core::family::title_block::labels;

/// Two sheets of a title block with a label for each of the parameters named, ten millimetres apart, and the first sheet open.
fn office() -> (Harness<'static, BimApp>, [Id; 2]) {
    let label = |k: usize, name: &str| json!({"text": {"at": [40, 40 + 20 * k], "height": 6, "value": "", "parts": [{"parameter": name}]}});
    let names = ["Project Name", "Project Address", "Sheet Name", "Checked By", "Stamp", "Scale"];
    let mut symbols: Vec<Value> = names.iter().enumerate().map(|(k, name)| label(k, name)).collect();
    symbols.push(json!({"text": {"at": [200, 40], "height": 6, "value": "",
        "parts": [{"parameter": "Project Number", "suffix": " / "}, {"parameter": "Sheet Number"}]}}));
    symbols.push(json!({"line": [[5, 5], [415, 5], [415, 292], [5, 292], [5, 5]]}));
    let family = json!({
        "name": "Office", "category": "title_block", "types": {"A3": {}}, "symbols": symbols,
        "parameters": [
            {"name": "Sheet Width", "kind": "length", "value": 420}, {"name": "Sheet Height", "kind": "length", "value": 297},
            {"name": "Checked By", "kind": "text", "instance": true, "value": ""},
            {"name": "Stamp", "kind": "text", "instance": true, "value": "DRAFT"},
        ],
    });
    let sheet = |n: &str| json!({"number": n, "name": "Plans", "title_block": "Office: A3"});
    let mut h = app(&format!("family {family}\nsheet {}\nsheet {}\nproject_info {{\"name\": \"Mill\"}}", sheet("S-1"), sheet("S-2")));
    let sheets = ids(&h, "sheet");
    h.state_mut().open_sheet(Sheet::Paper(sheets[0]));
    h.run();
    (h, [sheets[0], sheets[1]])
}

fn says(h: &Harness<BimApp>, sheet: Id, name: &str) -> String {
    let all = labels::on(&h.state().session.model, sheet).unwrap();
    all.into_iter().find(|l| l.reads.iter().any(|r| r.name == name)).unwrap().text
}

/// A click in the middle of the label of `name` on the sheet open.
fn click_label(h: &mut Harness<BimApp>, sheet: Id, name: &str) {
    let all = labels::on(&h.state().session.model, sheet).unwrap();
    let [a, _, b, _] = all.iter().find(|l| l.reads.iter().any(|r| r.name == name)).unwrap().corners;
    click_paper(h, sheet, P2((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
}

fn click_paper(h: &mut Harness<BimApp>, sheet: Id, p: P2) {
    let c = &h.state().canvas;
    let px = c.rect.min + egui::Vec2::from(c.view(sheet).unwrap().px(p));
    click_at(h, px);
}

/// Types over what is picked in the field that has the keyboard.
fn typed(h: &mut Harness<BimApp>, text: &str) {
    h.event(Event::Text(text.into()));
    h.run();
}

fn open(h: &Harness<BimApp>, name: &str) -> bool {
    h.query_all_by_label(&format!("Label: {name}")).next().is_some()
}

#[test]
fn the_second_click_on_a_label_types_over_it_and_the_project_follows() {
    let (mut h, [first, other]) = office();
    let title_block = h.state().session.model.title_block_on(first).unwrap().0;
    click_label(&mut h, first, "Project Name");
    assert_eq!(h.state().selection, [title_block], "the first click selects");
    assert!(!open(&h, "Project Name"));
    click_label(&mut h, first, "Project Name");
    assert!(open(&h, "Project Name"), "the next one types over the label");
    let steps = h.state().session.history().len();
    typed(&mut h, "Quay House");
    key(&mut h, Key::Enter);
    assert!(!open(&h, "Project Name"));
    assert_eq!(h.state().session.model.name, "Quay House", "{}", h.state().status.text);
    assert_eq!((says(&h, first, "Project Name"), says(&h, other, "Project Name")), ("Quay House".into(), "Quay House".into()));
    assert_eq!(h.state().session.history().len(), steps + 1, "one step to undo");
    assert_eq!(h.state().selection, [title_block], "it stays selected, for the next label");
}

#[test]
fn a_label_of_the_sheet_or_the_title_block_changes_there_alone() {
    let (mut h, [first, other]) = office();
    click_label(&mut h, first, "Stamp");
    // One that says nothing is found where its parameter's name would stand.
    for (name, was, text) in [("Sheet Name", "Plans", "Cover"), ("Stamp", "DRAFT", "ISSUED"), ("Checked By", "", "A. Bell")] {
        click_label(&mut h, first, name);
        assert!(open(&h, name), "{name}");
        typed(&mut h, text);
        key(&mut h, Key::Enter);
        assert_eq!((says(&h, first, name).as_str(), says(&h, other, name).as_str()), (text, was), "{name}: {}", h.state().status.text);
    }
}

#[test]
fn a_click_elsewhere_writes_and_escape_does_not() {
    let (mut h, [first, _]) = office();
    click_label(&mut h, first, "Stamp");
    click_label(&mut h, first, "Stamp");
    typed(&mut h, "VOID");
    key(&mut h, Key::Escape);
    assert!(!open(&h, "Stamp"));
    assert_eq!(says(&h, first, "Stamp"), "DRAFT");
    // A click on another label writes this one and goes on to that one.
    click_label(&mut h, first, "Stamp");
    typed(&mut h, "ISSUED");
    click_label(&mut h, first, "Sheet Name");
    assert_eq!(says(&h, first, "Stamp"), "ISSUED");
    assert!(open(&h, "Sheet Name") && !open(&h, "Stamp"));
    typed(&mut h, "Cover");
    click_paper(&mut h, first, P2(300.0, 200.0));
    assert_eq!(says(&h, first, "Sheet Name"), "Cover");
    assert!(!open(&h, "Sheet Name") && h.state().selection.is_empty());
    // Nothing typed, nothing written.
    let steps = h.state().session.history().len();
    click_label(&mut h, first, "Stamp");
    click_label(&mut h, first, "Stamp");
    assert!(open(&h, "Stamp"));
    key(&mut h, Key::Enter);
    assert_eq!(h.state().session.history().len(), steps);
    // Nor is what is being typed lost to another view.
    click_label(&mut h, first, "Stamp");
    typed(&mut h, "FINAL");
    let plan = h.state().session.model.levels()[0].0;
    h.state_mut().open_sheet(Sheet::Plan(plan));
    h.run();
    assert_eq!(says(&h, first, "Stamp"), "FINAL");
}

#[test]
fn a_label_of_several_parameters_has_a_field_for_each_that_can_be_typed() {
    let (mut h, [first, _]) = office();
    click_label(&mut h, first, "Sheet Number");
    click_label(&mut h, first, "Sheet Number");
    assert!(open(&h, "Project Number") && open(&h, "Sheet Number"));
    typed(&mut h, "2611");
    key(&mut h, Key::Tab);
    typed(&mut h, "S-7");
    let steps = h.state().session.history().len();
    key(&mut h, Key::Enter);
    assert_eq!(h.state().session.model.sheet(first).unwrap().number, "S-7", "{}", h.state().status.text);
    assert!(says(&h, first, "Sheet Number").starts_with("2611") && says(&h, first, "Sheet Number").ends_with("S-7"));
    assert_eq!(h.state().session.history().len(), steps + 1);
}

#[test]
fn what_a_label_cant_take_is_said_and_a_refusal_keeps_the_field_open() {
    let (mut h, [first, _]) = office();
    // No view is on the sheet, so its scale says nothing: the title block is selected by a label that does.
    click_label(&mut h, first, "Stamp");
    click_label(&mut h, first, "Scale");
    assert!(!open(&h, "Scale"));
    assert!(h.state().status.text.contains("Worked out") && !h.state().status.error, "{}", h.state().status.text);
    // The other sheet's number.
    click_label(&mut h, first, "Sheet Number");
    key(&mut h, Key::Tab);
    typed(&mut h, "S-2");
    key(&mut h, Key::Enter);
    assert!(open(&h, "Sheet Number"), "still open, to put it right");
    assert_eq!(h.state().session.model.sheet(first).unwrap().number, "S-1");
    typed(&mut h, "3");
    key(&mut h, Key::Enter);
    assert!(!open(&h, "Sheet Number"));
    assert_eq!(h.state().session.model.sheet(first).unwrap().number, "S-23", "{}", h.state().status.text);
}

#[test]
fn an_address_takes_lines() {
    let (mut h, [first, _]) = office();
    click_label(&mut h, first, "Stamp");
    click_label(&mut h, first, "Project Address");
    typed(&mut h, "1 Quay St");
    h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
    h.run();
    typed(&mut h, "Quebec");
    key(&mut h, Key::Enter);
    assert_eq!(h.state().session.model.project_info().unwrap().1.address, "1 Quay St\nQuebec", "{}", h.state().status.text);
}
