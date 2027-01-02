//! Text written where it goes: the Text tool's click opens a note on the canvas, typing writes it, Shift+Enter breaks a
//! line, Enter finishes; a double click on a note rewrites it; Override Formatting lets Ctrl+B, Ctrl+I and Ctrl+U make a
//! part bold, italic or underlined, which a new type keeps; Edit Type opens Text Type Properties, where a type is renamed.

use super::*;

fn text_tool(h: &mut Harness<BimApp>) {
    press(h, "Annotate");
    press(h, "Text");
}

fn typed(h: &mut Harness<BimApp>, s: &str) {
    h.event(Event::Text(s.into()));
    h.run();
}

fn chord(h: &mut Harness<BimApp>, modifiers: Modifiers, k: Key) {
    h.key_press_modifiers(modifiers, k);
    h.run();
}

fn note(h: &Harness<BimApp>, id: Id) -> bimcraft_core::model::Note {
    match h.state().session.model.elements.get(id) {
        Some(Element::Text(n)) => n.clone(),
        e => panic!("{id} is {e:?}"),
    }
}

#[test]
fn a_click_of_the_text_tool_opens_a_note_on_the_canvas_where_typing_writes_it_and_enter_finishes_it() {
    let mut h = app(BOX);
    text_tool(&mut h);
    click(&mut h, P2(2000.0, 2000.0));
    assert!(h.state().note_edit.is_some(), "{}", h.state().status.text);
    // The tool's shortcuts are letters it takes as text now: WA is no wall.
    typed(&mut h, "WA ");
    typed(&mut h, "Árvíztűrő");
    chord(&mut h, Modifiers::SHIFT, Key::Enter);
    typed(&mut h, "Жx");
    key(&mut h, Key::Backspace);
    assert_eq!(h.state().tool, Tool::Text);
    assert!(ids(&h, "text").is_empty(), "nothing is made until it's finished");
    key(&mut h, Key::Enter);
    let notes = ids(&h, "text");
    assert_eq!(notes.len(), 1, "{}", h.state().status.text);
    let n = note(&h, notes[0]);
    assert_eq!((n.text.as_str(), n.at, n.type_name.as_str()), ("WA Árvíztűrő\nЖ", P2(2000.0, 2000.0), "2.5mm"));
    assert!(h.state().note_edit.is_none() && h.state().tool == Tool::Text && ids(&h, "wall").len() == 4);
    // One step undoes it all.
    chord(&mut h, Modifiers::COMMAND, Key::Z);
    assert!(ids(&h, "text").is_empty());
}

#[test]
fn a_click_outside_the_note_finishes_it_and_an_empty_one_makes_nothing() {
    let mut h = app(BOX);
    text_tool(&mut h);
    click(&mut h, P2(1000.0, 1000.0));
    click(&mut h, P2(6000.0, 5000.0));
    assert!(ids(&h, "text").is_empty(), "an empty note is no note");
    // That click opened another; written in, a click away makes it.
    typed(&mut h, "Hall");
    click(&mut h, P2(1000.0, 1000.0));
    let notes = ids(&h, "text");
    assert_eq!(notes.len(), 1);
    assert_eq!(note(&h, notes[0]).at, P2(6000.0, 5000.0));
}

#[test]
fn a_double_click_on_a_note_rewrites_it_and_overridden_parts_keep_their_formatting_through_a_new_type() {
    let script = format!("{BOX}\ntext {{\"text\": \"Bold word\", \"at\": [2000, 3000], \"type\": \"5mm\"}}");
    let mut h = app_at(&script, 0.05);
    let id = ids(&h, "text")[0];
    double_click(&mut h, P2(2400.0, 2800.0));
    let e = h.state().note_edit.clone().unwrap_or_else(|| panic!("no editor: {}", h.state().status.text));
    assert_eq!((e.id, e.selected().as_str()), (Some(id), "Bold word"), "it opens with all of it selected");
    // Formatting asks for Override Formatting first.
    chord(&mut h, Modifiers::COMMAND, Key::B);
    assert!(h.state().status.error);
    // The Options Bar's, at the top of the view (Properties has one too).
    let at =
        h.query_all_by_role_and_label(Role::CheckBox, "Override Formatting").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top()));
    click_at(&mut h, at.unwrap().center());
    key(&mut h, Key::Home);
    for _ in 0..4 {
        chord(&mut h, Modifiers::SHIFT, Key::ArrowRight);
    }
    chord(&mut h, Modifiers::COMMAND, Key::B);
    key(&mut h, Key::End);
    typed(&mut h, "s");
    key(&mut h, Key::Enter);
    let n = note(&h, id);
    assert_eq!((n.text.as_str(), n.override_format), ("Bold words", true));
    assert_eq!((n.runs.len(), n.runs[0].from, n.runs[0].to, n.runs[0].bold), (1, 0, 4, Some(true)));
    // Another type in the Type Selector keeps them.
    press(&mut h, "Type Selector");
    press(&mut h, "3.5mm");
    let n = note(&h, id);
    assert_eq!((n.type_name.as_str(), n.runs[0].bold), ("3.5mm", Some(true)));
}

#[test]
fn edit_type_on_a_note_opens_text_type_properties_where_its_font_and_border_change_every_note_of_it() {
    let script = format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [2000, 3000]}}");
    let mut h = app(&script);
    let id = ids(&h, "text")[0];
    click(&mut h, P2(2100.0, 2950.0));
    assert_eq!(h.state().selection, vec![id]);
    press(&mut h, "Edit Type");
    assert!(h.state().text_type_dialog.is_some());
    // Where it is from its first frame, so a click lands on the row it was meant for.
    let at = |h: &Harness<BimApp>| h.ctx.memory(|m| m.area_rect(egui::Id::unique("text-type-properties")));
    let first = at(&h);
    h.step();
    assert_eq!(at(&h), first, "the dialog doesn't move after it opens");
    pick(&mut h, Role::CheckBox, "Show Border");
    // Rename, as Revit's: the note follows.
    press(&mut h, "Rename…");
    type_into(&mut h, "New name", "Small");
    press(&mut h, "Rename");
    assert!(h.state().text_type_dialog.as_ref().is_some_and(|d| d.error().is_none()));
    press(&mut h, "OK");
    assert!(h.state().text_type_dialog.is_none(), "{}", h.state().status.text);
    assert!(h.state().session.model.text_types["Small"].border, "what was typed before the rename is kept, and applied");
    assert!(matches!(h.state().session.model.elements.get(id), Some(Element::Text(n)) if n.type_name == "Small"));
}

#[test]
fn text_type_properties_sets_letter_spacing() {
    let script = format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [2000, 3000]}}");
    let mut h = app(&script);
    let id = ids(&h, "text")[0];
    click(&mut h, P2(2100.0, 2950.0));
    let before = h.state().session.history().len();
    press(&mut h, "Edit Type");
    assert!(h.state().text_type_dialog.is_some());
    type_into(&mut h, "Letter Spacing", "1.25");
    press(&mut h, "OK");
    assert!(h.state().text_type_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.text_types["2.5mm"].letter_spacing, 1.25);
    assert_eq!(h.state().session.history().len(), before + 1, "one undo step");
    // Undo takes the type's spacing back; the note stays.
    chord(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(h.state().session.model.text_types["2.5mm"].letter_spacing, 0.0);
    assert!(matches!(h.state().session.model.elements.get(id), Some(Element::Text(_))));
    // Cancel keeps what was typed out of the type.
    press(&mut h, "Edit Type");
    type_into(&mut h, "Letter Spacing", "2");
    press(&mut h, "Cancel");
    assert!(h.state().text_type_dialog.is_none());
    assert_eq!(h.state().session.model.text_types["2.5mm"].letter_spacing, 0.0);
    // The field takes the range -2 to 20 mm: values beyond it are clamped as they are entered.
    press(&mut h, "Edit Type");
    type_into(&mut h, "Letter Spacing", "25");
    key(&mut h, Key::Enter);
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.text_types["2.5mm"].letter_spacing, 20.0);
    press(&mut h, "Edit Type");
    type_into(&mut h, "Letter Spacing", "-5");
    key(&mut h, Key::Enter);
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.text_types["2.5mm"].letter_spacing, -2.0);
}

#[test]
fn text_type_properties_picks_what_a_notes_leader_ends_with() {
    let script = format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [2000, 3000], \"leader\": [3500, 2000]}}");
    let mut h = app(&script);
    click(&mut h, P2(2100.0, 2950.0));
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Leader Arrowhead").is_some(), "{}", h.state().status.text);
    h.get_by_label("Leader Arrowhead").click();
    h.run();
    for name in ["Arrow Filled", "Arrow Filled Wide", "Arrow Empty", "Dot Filled", "Dot Empty", "None"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name} is offered");
    }
    press(&mut h, "Dot Filled");
    type_into(&mut h, "Arrowhead Size", "4");
    press(&mut h, "OK");
    let t = &h.state().session.model.text_types["2.5mm"];
    assert_eq!((t.leader_arrowhead, t.arrowhead_size), (bimcraft_core::spots::Arrowhead::Dot, 4.0));
    // Nothing at the end has no size to give.
    press(&mut h, "Edit Type");
    h.get_by_label("Leader Arrowhead").click();
    h.run();
    press(&mut h, "None");
    assert!(h.query_by_label("Arrowhead Size").is_none());
    press(&mut h, "OK");
    assert_eq!(h.state().session.model.text_types["2.5mm"].leader_arrowhead, bimcraft_core::spots::Arrowhead::None);
}

#[test]
fn text_type_properties_under_a_built_in_standard_are_read_only_until_duplicated() {
    use egui_kittest::kittest::NodeT;
    let script = format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [2000, 3000]}}");
    let mut h = app(&script);
    h.state_mut().run("standard", json!({"set": "nbr"}));
    click(&mut h, P2(2100.0, 2950.0));
    press(&mut h, "Edit Type");
    assert!(h.state().text_type_dialog.is_some());
    assert!(h.query_by_label("Built-in — read-only").is_some(), "{}", h.state().status.text);
    assert!(h.get_by_label("Letter Spacing").accesskit_node().is_disabled(), "Letter Spacing is disabled with the rest");
    assert!(h.get_by_label("Text Size").accesskit_node().is_disabled());
    // Duplicate Standard… makes an editable copy and the dialog stays open on it.
    press(&mut h, "Duplicate Standard…");
    assert!(!h.state().session.model.standard_locked(), "{}", h.state().status.text);
    assert!(h.state().text_type_dialog.is_some(), "{}", h.state().status.text);
    assert!(!h.get_by_label("Letter Spacing").accesskit_node().is_disabled());
    type_into(&mut h, "Letter Spacing", "1.5");
    press(&mut h, "OK");
    assert!(h.state().text_type_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(h.state().session.model.text_types["2.5mm"].letter_spacing, 1.5);
}

/// Screenshots for a look (not a check) of Text Type Properties with the arrowheads listed, in Rev and BIMCraft, light, dark and
/// Dark UI with a Light Canvas: `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui note_arrowhead_shots -- --ignored`.
#[test]
#[ignore]
fn note_arrowhead_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!("{BOX}\ntext {{\"text\": \"Note\", \"at\": [2000, 3000], \"leader\": [3500, 2000]}}");
    for (name, profile, dark, light_canvas) in [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("rev-dark-light-canvas", Profile::Rev, true, true),
        ("bimcraft-light", Profile::BimCraft, false, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
        ("bimcraft-dark-light-canvas", Profile::BimCraft, true, true),
    ] {
        let mut h = super::software::drawn(&script, profile, dark, light_canvas);
        click(&mut h, P2(2100.0, 2950.0));
        press(&mut h, "Edit Type");
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("text-type-{name}.png"))).unwrap();
        h.get_by_label("Leader Arrowhead").click();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("text-type-list-{name}.png"))).unwrap();
    }
}

/// Lists while writing: the Options Bar's List numbers the paragraph, Enter starts the next item, Tab makes a sub-item,
/// Backspace at an item's start takes its number away, and Enter on an empty item ends the list.
#[test]
fn a_list_is_written_item_by_item_with_enter_tab_and_backspace() {
    use bimcraft_core::text::paragraphs::List;
    let mut h = app_at(BOX, 0.05);
    text_tool(&mut h);
    click(&mut h, P2(2000.0, 2000.0));
    typed(&mut h, "Verify");
    h.get_by_label("List").click();
    h.run();
    press(&mut h, "1. 2. 3.");
    key(&mut h, Key::Enter);
    assert!(h.state().note_edit.is_some(), "Enter in a list doesn't finish the note");
    typed(&mut h, "Sub");
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    typed(&mut h, "Protect");
    let marks = |h: &Harness<BimApp>| {
        let e = h.state().note_edit.clone().unwrap();
        bimcraft_core::text::paragraphs::marks(&e.text(), &e.paras).into_iter().map(Option::unwrap_or_default).collect::<Vec<_>>()
    };
    assert_eq!(marks(&h), ["1.", "a.", "2."], "an empty sub-item's Enter takes it up a level");
    key(&mut h, Key::Home);
    key(&mut h, Key::Backspace);
    assert_eq!(marks(&h), ["1.", "a.", ""]);
    key(&mut h, Key::End);
    key(&mut h, Key::Enter);
    let n = note(&h, ids(&h, "text")[0]);
    assert_eq!(n.text, "Verify\nSub\nProtect");
    let set: Vec<_> = n.paragraphs.iter().map(|p| (p.from, p.to, p.list, p.level)).collect();
    assert_eq!(set, [(0, 1, Some(List::Number), 0), (1, 2, Some(List::LowerLetter), 1), (2, 3, None, 1)]);
    // An empty item at the first level: Enter ends the list, and the next finishes.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    double_click(&mut h, P2(2200.0, 1900.0));
    h.state_mut().note_edit.as_mut().unwrap().put(6, false);
    key(&mut h, Key::Enter);
    key(&mut h, Key::Enter);
    assert_eq!(marks(&h), ["1.", "", "a.", ""]);
    key(&mut h, Key::Enter);
    assert!(h.state().note_edit.is_none());
}

/// With the pointer over the drawing, where the click that began the note left it, Tab is the list's; Esc closes an open menu
/// and leaves the note.
#[test]
fn tab_sets_a_lists_level_with_the_pointer_over_the_drawing_and_esc_closes_its_menu_first() {
    use bimcraft_core::text::paragraphs::List;
    let mut h = app_at(BOX, 0.05);
    text_tool(&mut h);
    click(&mut h, P2(2000.0, 2000.0));
    typed(&mut h, "One");
    h.state_mut().note_edit.as_mut().unwrap().set_list(Some(List::Number));
    hover(&mut h, P2(3000.0, 1000.0));
    assert!(h.state().canvas.hovering());
    let at = |h: &Harness<BimApp>| {
        let f = h.state().note_edit.as_ref().unwrap().paragraph();
        (f.level, f.list)
    };
    key(&mut h, Key::Tab);
    assert_eq!(at(&h), (1, Some(List::LowerLetter)));
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run();
    assert_eq!(at(&h).0, 0);
    h.get_by_label("List").click();
    h.run();
    assert!(egui::Popup::is_any_open(&h.ctx));
    key(&mut h, Key::Escape);
    assert!(!egui::Popup::is_any_open(&h.ctx) && h.state().note_edit.is_some());
}

/// Find (Ctrl+K) opens the windows the ribbon's buttons do, one in the other's place; Esc closes the one open, its field in use
/// or not, after a tool in hand.
#[test]
fn find_opens_find_replace_and_spelling() {
    let mut h = app(BOX);
    let find = |h: &mut Harness<'_, BimApp>, query: &str| {
        chord(h, Modifiers::COMMAND, Key::K);
        h.event(egui::Event::Text(query.to_string()));
        h.run();
        key(h, Key::Enter);
    };
    let open = |h: &Harness<'_, BimApp>| (h.state().spelling.is_some(), h.state().find_replace.is_some());
    find(&mut h, "spell");
    assert_eq!(open(&h), (true, false));
    find(&mut h, "find/");
    assert_eq!(open(&h), (false, true));
    assert!(h.ctx.text_edit_focused());
    key(&mut h, Key::Escape);
    assert_eq!(open(&h), (false, false));
    find(&mut h, "spell");
    text_tool(&mut h);
    key(&mut h, Key::Escape);
    assert_eq!((open(&h), h.state().tool.clone()), ((true, false), Tool::Modify));
    key(&mut h, Key::Escape);
    assert_eq!(open(&h), (false, false));
}

/// A note joined with the one before it on another sheet: that sheet opens, where its text is now.
#[test]
fn joining_a_note_goes_to_where_its_text_is() {
    let script = format!(
        "{BOX}\nsheet {{\"number\": \"A1\", \"name\": \"Notes\"}}\nsheet {{\"number\": \"A2\", \"name\": \"More\"}}\n\
         @a = text {{\"text\": \"One\\nTwo\\nThree\", \"view\": \"A1\", \"at\": [40, 200], \"width\": 30, \"column_height\": 6}}\n\
         text {{\"continues\": \"@a\", \"view\": \"A2\", \"at\": [40, 200]}}"
    );
    let mut h = app(&script);
    let (sheets, notes) = (ids(&h, "sheet"), ids(&h, "text"));
    h.state_mut().open_sheet(Sheet::Paper(sheets[1]));
    h.state_mut().selection = vec![notes[1]];
    h.run();
    press(&mut h, "Join with Previous Note");
    assert_eq!((h.state().sheet, h.state().selection.clone()), (Sheet::Paper(sheets[0]), vec![notes[0]]));
}

/// A selected note's side dragged sets its width, in a plan and on a sheet, and its lines break to it; in columns, its
/// foot sets their height. Each is one step to undo.
#[test]
fn a_notes_side_and_foot_are_dragged_to_its_columns_width_and_height() {
    let words = "one two three four five six seven eight nine ten eleven twelve";
    let script = format!("{BOX}\ntext {{\"text\": \"{words}\", \"at\": [1000, 5000]}}");
    let mut h = app(&script);
    let id = ids(&h, "text")[0];
    click(&mut h, P2(1100.0, 4950.0));
    assert_eq!(h.state().selection, vec![id]);
    let grip = |h: &Harness<BimApp>, i: usize| h.state().note_grips_at[i].1;
    assert_eq!(h.state().note_grips_at.len(), 1);
    let from = grip(&h, 0);
    let steps = h.state().session.history().len();
    let first = h.state().screen(P2(1000.0, 5000.0));
    drag_screen(&mut h, from, egui::pos2(first.x + (from.x - first.x) / 3.0, from.y), PointerButton::Primary);
    let n = note(&h, id);
    let w = n.width.unwrap_or_else(|| panic!("no width: {}", h.state().status.text));
    assert_eq!((w * 2.0).fract(), 0.0, "to the half millimetre");
    assert!(w > 5.0 && h.state().session.history().len() == steps + 1);
    assert_eq!(n.at, P2(1000.0, 5000.0), "the note stays where it is");
    assert!(bimcraft_core::render::note_layout(&h.state().session.model, &n).lines.len() >= 3);
    h.state_mut().run("modify", json!({"id": id, "columns": 2}));
    h.run();
    let foot = grip(&h, 1);
    drag_screen(&mut h, foot, foot + egui::vec2(0.0, 40.0), PointerButton::Primary);
    assert!(note(&h, id).column_height.is_some(), "{}", h.state().status.text);
    chord(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(note(&h, id).column_height, None);
    // With a height too small for what it says, the last column runs on past it: the grip stays at the height.
    h.state_mut().run("modify", json!({"id": id, "column_height": 8}));
    h.run();
    let (foot, top) = (grip(&h, 1), h.state().screen(P2(1000.0, 5000.0)));
    drag_screen(&mut h, foot, foot + egui::vec2(0.0, (foot.y - top.y) / 2.0), PointerButton::Primary);
    let tall = note(&h, id).column_height.unwrap();
    assert!((11.0..14.0).contains(&tall), "half as high again as 8: {tall}");
    // The layout is kept from frame to frame.
    let kept = |h: &Harness<BimApp>| std::sync::Arc::as_ptr(&h.state().note_layouts[0].2);
    let was = kept(&h);
    h.run_steps(3);
    assert_eq!(kept(&h), was);
}

/// A selected note shows two points on its leader, whichever way that runs: one at its tip, one at its elbow. Each is dragged
/// with the mouse alone, and the text dragged leaves the tip where it points.
#[test]
fn a_leaders_tip_and_elbow_are_dragged_whichever_way_it_runs() {
    use crate::notes::Handle;
    use bimcraft_core::model::LeaderKind;

    for kind in [LeaderKind::Straight, LeaderKind::TwoSegment, LeaderKind::Curved] {
        let script = format!(
            r#"drafting_view {{"name":"Example","scale":100,"crop":[[0,0],[8000,6000]]}}
text {{"view":"Example","text":"Seal","at":[3000,3800],"leader":[6000,1300],"leader_kind":"{}"}}"#,
            kind.name()
        );
        let mut h = app_at(&script, 0.05);
        let view = ids(&h, "drafting")[0];
        let id = ids(&h, "text")[0];
        h.state_mut().open_sheet(Sheet::Drafting(view));
        h.run();
        click(&mut h, P2(3100.0, 3700.0));
        assert_eq!(h.state().selection, [id], "{kind:?}: {}", h.state().status.text);
        let handle = |h: &Harness<BimApp>, handle: Handle| {
            let found = h.state().note_grips_at.iter().find(|(g, _)| *g == handle);
            found.unwrap_or_else(|| panic!("{kind:?}: no {handle:?}")).1
        };
        let pull = |h: &mut Harness<BimApp>, from: Handle, to: P2| {
            h.run();
            let (from, to) = (handle(h, from), h.state().screen(to));
            drag_screen(h, from, to, PointerButton::Primary);
        };
        let steps = h.state().session.history().len();
        // The text dragged on its own: the tip stays.
        drag(&mut h, P2(3100.0, 3700.0), P2(3600.0, 4200.0));
        let n = note(&h, id);
        assert!(n.at.dist(P2(3000.0, 3800.0)) > 400.0, "{kind:?}: {:?}", n.at);
        let on = n.at + P2(100.0, -100.0);
        assert_eq!(n.leaders().map(|l| l.end()).collect::<Vec<_>>(), [P2(6000.0, 1300.0)], "{kind:?}");
        // The elbow, then the tip: each leaves the other where it is.
        pull(&mut h, Handle::Elbow(0), P2(5600.0, 3700.0));
        let n = note(&h, id);
        assert_eq!((n.leaders.len(), n.leader, n.leader_kind), (1, None, kind));
        let elbow = n.leaders[0].elbow().unwrap();
        assert!(elbow.dist(P2(5600.0, 3700.0)) < 1.0, "{kind:?}: {elbow:?}");
        assert_eq!(n.leaders[0].end(), P2(6000.0, 1300.0), "{kind:?}");
        pull(&mut h, Handle::End(0), P2(6500.0, 2000.0));
        let n = note(&h, id);
        assert!(n.leaders[0].end().dist(P2(6500.0, 2000.0)) < 1.0, "{kind:?}: {:?}", n.leaders);
        assert_eq!(n.leaders[0].elbow(), Some(elbow), "{kind:?}");
        assert_eq!(h.state().session.history().len(), steps + 3, "{kind:?}: one step each");
        // The text again: both points stay.
        drag(&mut h, on, on + P2(-400.0, 300.0));
        assert_eq!(note(&h, id).leaders, n.leaders, "{kind:?}");
        assert_ne!(note(&h, id).at, n.at, "{kind:?}");
    }
}

/// An elbow dropped back on the line between a straight leader's ends goes, and the leader is straight again.
#[test]
fn an_elbow_dropped_on_the_line_straightens_a_straight_leader() {
    use crate::notes::Handle;

    let script = r#"drafting_view {"name":"Example","scale":100,"crop":[[0,0],[8000,6000]]}
text {"view":"Example","text":"Seal","at":[3000,3800],"leader":[6000,1300]}"#;
    let mut h = app_at(script, 0.05);
    let view = ids(&h, "drafting")[0];
    let id = ids(&h, "text")[0];
    h.state_mut().open_sheet(Sheet::Drafting(view));
    h.run();
    h.state_mut().selection = vec![id];
    h.run();
    let elbow = |h: &Harness<BimApp>| h.state().note_grips_at.iter().find(|(g, _)| *g == Handle::Elbow(0)).unwrap().1;
    let middle = elbow(&h);
    let away = h.state().screen(P2(5600.0, 3400.0));
    drag_screen(&mut h, middle, away, PointerButton::Primary);
    assert!(note(&h, id).leaders[0].elbow().is_some(), "{}", h.state().status.text);
    h.run();
    let from = elbow(&h);
    drag_screen(&mut h, from, middle, PointerButton::Primary);
    let n = note(&h, id);
    assert_eq!((n.leaders[0].elbow(), n.leaders[0].end()), (None, P2(6000.0, 1300.0)));
    h.run();
    assert!(elbow(&h).distance(middle) < 1.0);
}

#[test]
fn add_drag_and_remove_leaders_on_the_same_note() {
    use crate::notes::Handle;

    let script = r#"drafting_view {"name":"Example","scale":100,"crop":[[0,0],[8000,6000]]}
text {"view":"Example","text":"Seal","at":[3000,3800],"leader":[1200,1300],"leader_kind":"two_segment"}"#;
    let mut h = app_at(script, 0.05);
    let view = ids(&h, "drafting")[0];
    let id = ids(&h, "text")[0];
    h.state_mut().open_sheet(Sheet::Drafting(view));
    h.run();
    h.state_mut().selection = vec![id];
    h.run();
    let steps = h.state().session.history().len();
    press(&mut h, "Add Leader");
    click(&mut h, P2(5700.0, 1400.0));
    assert_eq!(ids(&h, "text"), [id]);
    assert_eq!(h.state().selection, [id], "{}", h.state().status.text);
    let added = note(&h, id);
    assert_eq!(added.leaders.len(), 2);
    assert_eq!(added.leaders[0].end(), P2(1200.0, 1300.0));
    assert!(added.leaders[1].end().dist(P2(5700.0, 1400.0)) < 20.0);
    let drag = |h: &mut Harness<BimApp>, handle: Handle, to: P2| {
        h.run();
        let from = h.state().note_grips_at.iter().find(|(g, _)| *g == handle).unwrap().1;
        let pos = h.state().screen(to);
        drag_screen(h, from, pos, PointerButton::Primary);
    };
    drag(&mut h, Handle::Elbow(1), P2(4900.0, 3200.0));
    let bent = note(&h, id);
    assert!(bent.leaders[1].elbow().unwrap().dist(P2(4900.0, 3200.0)) < 1.0);
    assert_eq!(bent.leaders[1].end(), added.leaders[1].end());
    drag(&mut h, Handle::End(1), P2(6200.0, 2000.0));
    let moved = note(&h, id);
    assert_eq!(moved.leaders[0], added.leaders[0]);
    assert_eq!(moved.leaders[1].elbow(), bent.leaders[1].elbow());
    assert!(moved.leaders[1].end().dist(P2(6200.0, 2000.0)) < 1.0);
    assert_eq!(h.state().session.history().len(), steps + 3);
    press(&mut h, "Remove Leader");
    let u = h.state().session.model.units;
    press(&mut h, &format!("1   ({}, {})", u.length(1200.0), u.length(1300.0)));
    assert_eq!(note(&h, id).leaders, [moved.leaders[1]]);
    chord(&mut h, Modifiers::COMMAND, Key::Z);
    assert_eq!(note(&h, id), moved);
    double_click(&mut h, P2(3100.0, 3700.0));
    assert!(h.state().note_edit.is_some());
    typed(&mut h, "Seal both joints");
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(note(&h, id).text, "Seal both joints");
    assert_eq!(note(&h, id).leaders, moved.leaders);
}

/// Continue in Another Note: a click places the note the rest goes in, both are written in as one text, and the caret goes over
/// with what is typed.
#[test]
fn a_note_is_continued_in_another_with_a_click_and_written_across_both() {
    let words = (1..=8).map(|i| format!("Item {i}")).collect::<Vec<_>>().join("\\n");
    let script = format!(
        "{BOX}\ntext {{\"text\": \"{words}\", \"at\": [1000, 5000], \"width\": 30, \"paragraphs\": [{{\"from\": 0, \"to\": 8, \"list\": \"number\"}}]}}"
    );
    let mut h = app_at(&script, 0.05);
    let first = ids(&h, "text")[0];
    click(&mut h, P2(1900.0, 4900.0));
    assert_eq!(h.state().selection, vec![first]);
    let steps = h.state().session.history().len();
    press(&mut h, "Continue in Another Note");
    click(&mut h, P2(5000.0, 5000.0));
    let second = ids(&h, "text")[1];
    assert_eq!((h.state().selection.clone(), h.state().tool.clone()), (vec![second], Tool::Modify), "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), steps + 1);
    let text = |h: &Harness<BimApp>| note(h, first).text;
    let shown = |h: &Harness<BimApp>, id: Id| bimcraft_core::text::flow::shown_text(&h.state().session.model, &note(h, id));
    assert_eq!(
        (shown(&h, first).as_str(), shown(&h, second).as_str()),
        ("Item 1\nItem 2\nItem 3\nItem 4", "Item 5\nItem 6\nItem 7\nItem 8")
    );
    // Written in the second, it is the one text.
    double_click(&mut h, P2(5900.0, 4900.0));
    let e = h.state().note_edit.clone().unwrap();
    assert_eq!((e.id, e.place, e.selected().as_str()), (Some(first), Some(second), "Item 5\nItem 6\nItem 7\nItem 8"));
    key(&mut h, Key::End);
    typed(&mut h, " and more");
    h.state_mut().finish_note();
    assert!(text(&h).ends_with("Item 8 and more"), "{}", text(&h));
    // An item written at the foot of the first goes over to the second, and the caret with it.
    double_click(&mut h, P2(1900.0, 4900.0));
    h.state_mut().note_edit.as_mut().unwrap().put(27, false);
    assert_eq!(h.state().note_edit.as_ref().unwrap().place, None);
    key(&mut h, Key::Enter);
    typed(&mut h, "New");
    assert_eq!(h.state().note_edit.as_ref().unwrap().place, Some(second));
    h.state_mut().finish_note();
    assert!(shown(&h, second).starts_with("New\nItem 5"), "{}", text(&h));
    // The second joined with the first again, that says it all.
    h.state_mut().selection = vec![second];
    h.run();
    press(&mut h, "Join with Previous Note");
    assert_eq!((h.state().selection.clone(), ids(&h, "text").len()), (vec![first], 1));
    assert!(h.query_by_label("Remove Empty Notes").is_none());
    let made = h.state_mut().run("text", json!({"continues": first, "at": [9000, 0]})).unwrap()["id"].as_u64().unwrap();
    h.state_mut().run("modify", json!({"id": first, "column_height": null}));
    h.state_mut().selection = vec![made];
    h.run();
    press(&mut h, "Remove Empty Notes");
    assert_eq!((h.state().selection.clone(), ids(&h, "text").len()), (vec![first], 1));
    assert_eq!(shown(&h, first), text(&h));
}

/// Properties: a note's columns, width and spacing, blank as its type says.
#[test]
fn properties_set_a_notes_columns_and_spacing() {
    let script = format!("{BOX}\ntext {{\"text\": \"a\\nb\\nc\\nd\", \"at\": [2000, 3000]}}");
    let mut h = app(&script);
    let id = ids(&h, "text")[0];
    click(&mut h, P2(2020.0, 2950.0));
    for (field, value) in [("Column Width", "40"), ("Columns", "2"), ("Line Spacing", "1.5"), ("Paragraph Spacing", "1")] {
        type_into(&mut h, field, value);
        key(&mut h, Key::Enter);
        assert!(!h.state().status.error, "{field}: {}", h.state().status.text);
    }
    let n = note(&h, id);
    assert_eq!((n.width, n.columns, n.line_spacing, n.paragraph_spacing), (Some(40.0), 2, Some(1.5), Some(1.0)));
    type_into(&mut h, "Line Spacing", " ");
    key(&mut h, Key::Enter);
    assert_eq!(note(&h, id).line_spacing, None);
    // Columns asked for first take their width from the note as it stands.
    h.state_mut().run("modify", json!({"id": id, "columns": 1, "width": null}));
    h.run();
    type_into(&mut h, "Columns", "3");
    key(&mut h, Key::Enter);
    assert!(note(&h, id).columns == 3 && note(&h, id).width.is_some(), "{}", h.state().status.text);
}

/// Pictures for a look (not a check) of a note written in columns of numbered lists, on a sheet, in both layouts, light and dark:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui note_list_shots -- --ignored`.
#[test]
#[ignore]
fn note_list_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let text = "GENERAL\\nVerify all dimensions and conditions at the site before starting work, and report differences at once.\\n\
                Written dimensions govern over scaled ones.\\nDimensions are to:\\nthe face of studs at walls\\nthe center line of \
                openings\\nProtect finished work until the building is handed over.\\nSITE\\nSlope the ground away from the building \
                on every side.\\nKeep topsoil that is stripped for use in planting beds.\\nCall for a survey of buried services \
                before digging.\\nABBREVIATIONS\\nA.F.F.\\tabove finished floor\\nO.C.\\ton center\\nTYP.\\ttypical, unless noted \
                otherwise in another drawing";
    let paragraphs = json!([
        {"from": 1, "to": 4, "list": "number"}, {"from": 4, "to": 6, "list": "lower_letter", "level": 1},
        {"from": 6, "to": 7, "list": "number"}, {"from": 8, "to": 11, "list": "number"}, {"from": 12, "to": 15, "hanging": 14}]);
    let runs = json!([{"from": 0, "to": 7, "bold": true}]);
    let script = format!(
        "{BOX}\nsheet {{\"number\": \"A0.1\", \"name\": \"General Notes\"}}\ntext {{\"text\": \"{text}\", \"view\": \"A0.1\", \
         \"at\": [40, 260], \"width\": 80, \"columns\": 3, \"column_gap\": 10, \"paragraph_spacing\": 1.5, \"override_format\": true, \
         \"runs\": {runs}, \"paragraphs\": {paragraphs}}}"
    );
    for (name, profile, dark) in [
        ("rev-light", Profile::Rev, false),
        ("rev-dark", Profile::Rev, true),
        ("bimcraft-light", Profile::BimCraft, false),
        ("bimcraft-dark", Profile::BimCraft, true),
    ] {
        let mut h = super::software::drawn(&script, profile, dark, false);
        let sheet = ids(&h, "sheet")[0];
        let id = ids(&h, "text")[0];
        h.state_mut().open_sheet(Sheet::Paper(sheet));
        h.state_mut().selection = vec![id];
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("note-selected-{name}.png"))).unwrap();
        h.state_mut().edit_note(id);
        h.state_mut().note_edit.as_mut().unwrap().put(20, false);
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("note-writing-{name}.png"))).unwrap();
        h.get_by_label("List").click();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("note-list-{name}.png"))).unwrap();
    }
}

/// A paste into a note being written: what the clipboard's HTML says of lists and bold, its text's own numbers without one, and
/// the text alone with Shift.
#[test]
fn a_paste_brings_its_lists_and_bold_and_ctrl_shift_v_the_text_alone() {
    let mut h = app_at(BOX, 0.05);
    let open = |h: &mut Harness<'_, BimApp>| {
        h.state_mut().run("text", json!({"text": "NOTES", "at": [1000, 5000]}));
        let id = *ids(h, "text").last().unwrap();
        h.state_mut().edit_note(id);
        h.state_mut().note_edit.as_mut().unwrap().put(5, false);
        key(h, Key::Enter);
        id
    };
    let first = open(&mut h);
    // Enter finished it: text typed is one line; Shift+Enter breaks it.
    assert!(h.state().note_edit.is_none());
    h.state_mut().edit_note(first);
    h.state_mut().note_edit.as_mut().unwrap().put(5, false);
    h.state_mut().note_edit.as_mut().unwrap().insert("\n");
    h.state_mut().note_clipboard =
        |html| Some(if html { "<ol start=2><li>Verify <b>all</b></li><li>Paint</li></ol>" } else { "2. Verify all\n3. Paint" }.into());
    h.event(Event::Paste("2.\tVerify all\r\n3.\tPaint\r\n".into()));
    h.run();
    let d = h.state().note_edit.as_ref().unwrap().draft();
    assert_eq!((d.text.as_str(), d.override_format, d.runs.len()), ("NOTES\nVerify all\nPaint", true, 1));
    assert_eq!((d.paragraphs[0].from, d.paragraphs[0].start), (1, Some(2)));
    h.state_mut().note_edit.as_mut().unwrap().insert("\n");
    h.state_mut().note_edit.as_mut().unwrap().set_list(None);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::V);
    h.run();
    assert!(h.state().note_edit.as_ref().unwrap().text().ends_with("Paint\n2. Verify all\n3. Paint"));
    h.state_mut().finish_note();
    // HTML that isn't of what is pasted is left alone; the text's own numbers are read.
    h.state_mut().note_clipboard = |_| Some("<ul><li>Another thing</li></ul>".into());
    h.state_mut().edit_note(first);
    h.event(Event::Paste("1.\tOne\n2.\tTwo".into()));
    h.run();
    let d = h.state().note_edit.as_ref().unwrap().draft();
    assert_eq!((d.text.as_str(), d.paragraphs.len()), ("One\nTwo", 1), "{:?}", d.paragraphs);
}

/// A run of notes in the two layouts, light and dark, for looking at.
#[test]
#[ignore = "writes pictures to BIMCRAFT_SHOTS"]
fn note_run_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let words =
        (1..=14).map(|i| format!("General note {i}, long enough to take a second line of the note")).collect::<Vec<_>>().join("\\n");
    let script = format!(
        "{BOX}\nsheet {{\"number\": \"A0.1\", \"name\": \"General Notes\"}}\n@a = text {{\"text\": \"{words}\", \"view\": \"A0.1\", \"at\": \
         [40, 260], \"width\": 75, \"column_height\": 70, \"paragraphs\": [{{\"from\": 0, \"to\": 14, \"list\": \"number\"}}]}}\n\
         @b = text {{\"continues\": \"@a\", \"view\": \"A0.1\", \"at\": [130, 200], \"width\": 75, \"column_height\": 30}}\n\
         text {{\"continues\": \"@b\", \"view\": \"A0.1\", \"at\": [220, 140], \"width\": 75}}"
    );
    for (name, profile, dark) in [("rev-light", Profile::Rev, false), ("bimcraft-dark", Profile::BimCraft, true)] {
        let mut h = super::software::drawn(&script, profile, dark, false);
        let sheet = ids(&h, "sheet")[0];
        h.state_mut().open_sheet(Sheet::Paper(sheet));
        let second = ids(&h, "text")[1];
        h.state_mut().selection = vec![second];
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("note-run-{name}.png"))).unwrap();
        h.state_mut().edit_note(second);
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("note-run-writing-{name}.png"))).unwrap();
    }
}

/// Annotate > Find/Replace: the list as it is typed, a click that opens the sheet a text is on, Replace on it alone, then Replace All.
#[test]
fn find_replace_lists_each_text_goes_to_it_and_replaces_one_or_all() {
    let script = format!(
        "{BOX}\nsheet {{\"number\": \"A1\", \"name\": \"Master Plan\"}}\ntext {{\"text\": \"Master bath\", \"at\": [1000, 5000]}}\n\
         text {{\"text\": \"See master plan\", \"view\": \"A1\", \"at\": [40, 200]}}"
    );
    let mut h = app(&script);
    let (sheet, notes) = (ids(&h, "sheet")[0], ids(&h, "text"));
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Text", "Find/Replace");
    h.state_mut().find_replace.as_mut().unwrap().find = "master".into();
    h.state_mut().find_replace.as_mut().unwrap().with = "Primary".into();
    h.run();
    assert!(h.query_by_label("Found 3 in 3 texts. Click one to see it.").is_some());
    h.get_by_label_contains("See master plan").click();
    h.run();
    assert_eq!((h.state().sheet, h.state().selection.clone()), (Sheet::Paper(sheet), vec![notes[1]]));
    h.get_by_label("Replace").click();
    h.run();
    assert_eq!((note(&h, notes[1]).text.as_str(), note(&h, notes[0]).text.as_str()), ("See Primary plan", "Master bath"));
    let steps = h.state().session.history().len();
    h.get_by_label("Replace All").click();
    h.run();
    assert_eq!((note(&h, notes[0]).text.as_str(), h.state().session.history().len()), ("Primary bath", steps + 1));
    assert_eq!(h.state().session.model.sheet(sheet).unwrap().name, "Primary Plan");
    assert!(h.query_by_label("2 replaced.").is_some());
    h.get_by_label("Close").click();
    h.run();
    assert!(h.state().find_replace.is_none());
}

/// Find/Replace with a few texts found, for looking at.
#[test]
#[ignore = "writes pictures to BIMCRAFT_SHOTS"]
fn find_replace_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let script = format!(
        "{BOX}\nsheet {{\"number\": \"A0.1\", \"name\": \"Master Suite Notes\"}}\ntext {{\"text\": \"Master bath: tile to 7 feet\", \"at\": [1000, 5000]}}\n\
         text {{\"text\": \"Contractor shall verify all dimensions in the master bedroom and the master bath before starting any work\", \
         \"view\": \"A0.1\", \"at\": [40, 200], \"width\": 90}}"
    );
    for (name, profile, dark) in [("rev-light", Profile::Rev, false), ("bimcraft-dark", Profile::BimCraft, true)] {
        let mut h = super::software::drawn(&script, profile, dark, false);
        h.state_mut().open_find_replace();
        h.state_mut().find_replace.as_mut().unwrap().find = "master".into();
        h.state_mut().find_replace.as_mut().unwrap().with = "primary".into();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("find-replace-{name}.png"))).unwrap();
        h.state_mut().find_replace = None;
        h.state_mut().run("text", serde_json::json!({"text": "Contracter to recieve muntins, recieve wokr", "at": [1000, 3000]}));
        h.state_mut().open_spelling();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("spelling-{name}.png"))).unwrap();
        h.state_mut().spelling = None;
        press(&mut h, "Annotate");
        h.set_size(egui::vec2(1800.0, 800.0));
        h.run_steps(3);
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("annotate-{name}.png"))).unwrap();
        h.set_size(egui::vec2(1280.0, 800.0));
        h.run_steps(3);
        let note = ids(&h, "text")[0];
        h.state_mut().selection = vec![note];
        h.run();
        press(&mut h, "Edit Type");
        h.get_by_label("All Caps").scroll_to_me();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("all-caps-{name}.png"))).unwrap();
    }
}

/// Annotate > Spelling: a word picked with its suggestion ready, Change All, Add to Dictionary and Ignore, till none is left.
#[test]
fn spelling_changes_adds_and_ignores_the_words_no_dictionary_holds() {
    let script = format!(
        "{BOX}\ntext {{\"text\": \"Contractor to recieve muntins\", \"at\": [1000, 5000]}}\n\
         text {{\"text\": \"Recieve Halbrook doors, recieve wokr\", \"at\": [1000, 3000]}}"
    );
    let mut h = app(&script);
    let notes = ids(&h, "text");
    press(&mut h, "Annotate");
    press_in_panel(&mut h, "Text", "Spelling");
    let word = |h: &Harness<BimApp>| h.state().spelling.as_ref().unwrap().word.clone();
    assert_eq!(word(&h).as_deref(), Some("recieve"));
    h.get_by_label("Change All").click();
    h.run();
    assert_eq!(note(&h, notes[0]).text, "Contractor to receive muntins");
    assert_eq!(note(&h, notes[1]).text, "Recieve Halbrook doors, receive wokr");
    assert_eq!((word(&h).as_deref(), h.state().selection.clone()), (Some("Recieve"), vec![notes[1]]));
    h.get_by_label("Change").click();
    h.run();
    assert_eq!(word(&h).as_deref(), Some("Halbrook"));
    h.get_by_label("Add to Dictionary").click();
    h.run();
    assert!(h.state().session.model.spelling_words.contains("Halbrook"));
    assert_eq!(word(&h).as_deref(), Some("wokr"));
    h.get_by_label("Ignore").click();
    h.run();
    assert!(word(&h).is_none() && h.query_by_label("No misspelled words.").is_some());
    assert_eq!(note(&h, notes[1]).text, "Receive Halbrook doors, receive wokr");
    h.get_by_label("Close").click();
    h.run();
    assert!(h.state().spelling.is_none());
}
