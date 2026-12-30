//! The Plumbing, Electrical, Lightning Protection and Data tabs, driven the way a user drives them. Their tools share the
//! Structure tab's run and standing tools and one fixture tool, so the checks that every tab passes are in tables.

use super::*;

/// A tool from a tab: its contextual tab takes the ribbon, as in Revit.
fn from_tab(h: &mut Harness<BimApp>, tab: &str, label: &str) {
    press(h, tab);
    press(h, label);
}

fn axis(h: &Harness<BimApp>, id: Id) -> Value {
    field(h, id, "axis")
}

/// A run tab's tool: the tab, the button, the category it makes, its contextual tab, the type it starts with and how wide its
/// section is.
struct RunTool {
    tab: &'static str,
    button: &'static str,
    category: &'static str,
    /// The command that makes it.
    command: &'static str,
    context: &'static str,
    letters: &'static str,
    default_type: &'static str,
    width: f64,
    /// Another type the Type Selector lists.
    other: &'static str,
    /// Whether the default type is round (a diameter) or not (a width and a depth).
    round: bool,
}

const RUN_TOOLS: &[RunTool] = &[
    RunTool {
        tab: "Plumbing",
        button: "Pipe",
        category: "pipe",
        command: "pipe",
        context: "Modify | Place Pipe",
        letters: "PI",
        default_type: "PVC 50",
        width: 50.0,
        other: "Copper 22",
        round: true,
    },
    RunTool {
        tab: "Electrical",
        button: "Conduit",
        category: "conduit",
        command: "conduit",
        context: "Modify | Place Conduit",
        letters: "CN",
        default_type: "PVC 25",
        width: 25.0,
        other: "Steel 25",
        round: true,
    },
    RunTool {
        tab: "Electrical",
        button: "Cable Tray",
        category: "cabletray",
        command: "cable_tray",
        context: "Modify | Place Cable Tray",
        letters: "CT",
        default_type: "Perforated 100 x 50",
        width: 100.0,
        other: "Perforated 200 x 50",
        round: false,
    },
    RunTool {
        tab: "Electrical",
        button: "Wire",
        category: "wire",
        command: "wire",
        context: "Modify | Place Wire",
        letters: "EW",
        default_type: "Wire 2.5",
        width: 4.0,
        other: "Wire 4",
        round: true,
    },
    RunTool {
        tab: "Lightning Protection",
        button: "Down Conductor",
        category: "downconductor",
        command: "down_conductor",
        context: "Modify | Place Down Conductor",
        letters: "DC",
        default_type: "Steel 8",
        width: 8.0,
        other: "Copper 8",
        round: true,
    },
    RunTool {
        tab: "Lightning Protection",
        button: "Earthing Conductor",
        category: "groundconductor",
        command: "ground_conductor",
        context: "Modify | Place Earthing Conductor",
        letters: "GC",
        default_type: "Copper 9",
        width: 9.0,
        other: "Steel 8",
        round: true,
    },
    RunTool {
        tab: "Data",
        button: "Cabling",
        category: "cable",
        command: "cabling",
        context: "Modify | Place Cabling",
        letters: "CB",
        default_type: "Cat6",
        width: 6.0,
        other: "Cat6A",
        round: true,
    },
];

/// What Visibility/Graphics lists the categories of these tabs as.
const CATEGORY_NAMES: &[&str] = &["Pipes", "Conduits", "Cable Trays", "Wires", "Down Conductors", "Earthing Conductors", "Cables"];

/// A fixture tab's tool: the tab, the button, its contextual tab, the shortcut, the families it places and one it doesn't.
struct FixtureTool {
    tab: &'static str,
    button: &'static str,
    key: &'static str,
    context: &'static str,
    letters: &'static str,
    /// A "Family: Type" the Type Selector lists, and one it doesn't.
    listed: &'static str,
    not_listed: &'static str,
    /// The family placed when none is picked.
    first: &'static str,
}

const FIXTURE_TOOLS: &[FixtureTool] = &[
    FixtureTool {
        tab: "Plumbing",
        button: "Plumbing Fixture",
        key: "plumbing",
        context: "Modify | Place Plumbing Fixture",
        letters: "PX",
        listed: "WC: 400 x 650",
        not_listed: "Table: 1600 x 900",
        first: "Bathtub",
    },
    FixtureTool {
        tab: "Plumbing",
        button: "Pipe Fitting",
        key: "fitting",
        context: "Modify | Place Pipe Fitting",
        letters: "PF",
        listed: "Elbow 90: 50",
        not_listed: "WC: 400 x 650",
        first: "Elbow 90",
    },
    FixtureTool {
        tab: "Plumbing",
        button: "Pipe Accessory",
        key: "accessory",
        context: "Modify | Place Pipe Accessory",
        letters: "PA",
        listed: "Gate Valve: 25",
        not_listed: "Tee: 50",
        first: "Gate Valve",
    },
    FixtureTool {
        tab: "Electrical",
        button: "Electrical Equipment",
        key: "equipment",
        context: "Modify | Place Electrical Equipment",
        letters: "EE",
        listed: "Distribution Board: 24 circuits",
        not_listed: "Outlet: Low 300",
        first: "Distribution Board",
    },
    FixtureTool {
        tab: "Electrical",
        button: "Device",
        key: "device",
        context: "Modify | Place Device",
        letters: "DV",
        listed: "Switch: Medium 1100",
        not_listed: "Ceiling Luminaire: 300",
        first: "Outlet",
    },
    FixtureTool {
        tab: "Electrical",
        button: "Lighting Fixture",
        key: "lighting",
        context: "Modify | Place Lighting Fixture",
        letters: "LF",
        listed: "Recessed Luminaire: 600 x 600",
        not_listed: "Switch: Medium 1100",
        first: "Ceiling Luminaire",
    },
    FixtureTool {
        tab: "Lightning Protection",
        button: "Air Terminal",
        key: "airterminal",
        context: "Modify | Place Air Terminal",
        letters: "AT",
        listed: "Air Terminal: 1000",
        not_listed: "Distribution Board: 24 circuits",
        first: "Air Terminal",
    },
    FixtureTool {
        tab: "Lightning Protection",
        button: "Earthing Electrode",
        key: "earthing",
        context: "Modify | Place Earthing Electrode",
        letters: "EG",
        listed: "Earthing Electrode: 3000",
        not_listed: "Air Terminal: 500",
        first: "Earthing Electrode",
    },
    FixtureTool {
        tab: "Lightning Protection",
        button: "Inspection Box",
        key: "inspection",
        context: "Modify | Place Inspection Box",
        letters: "IB",
        listed: "Inspection Box: 300",
        not_listed: "Earthing Electrode: 3000",
        first: "Inspection Box",
    },
    FixtureTool {
        tab: "Data",
        button: "Data Outlet",
        key: "dataoutlet",
        context: "Modify | Place Data Outlet",
        letters: "DT",
        listed: "Data Outlet: Medium 1100",
        not_listed: "Rack: 600 x 1000",
        first: "Data Outlet",
    },
    FixtureTool {
        tab: "Data",
        button: "Voice Outlet",
        key: "voiceoutlet",
        context: "Modify | Place Voice Outlet",
        letters: "VO",
        listed: "Voice Outlet: Medium 1100",
        not_listed: "Data Outlet: Medium 1100",
        first: "Voice Outlet",
    },
    FixtureTool {
        tab: "Data",
        button: "Rack",
        key: "rack",
        context: "Modify | Place Rack",
        letters: "RK",
        listed: "Rack: 800 x 1000",
        not_listed: "Patch Panel: 24 ports",
        first: "Rack",
    },
    FixtureTool {
        tab: "Data",
        button: "Patch Panel",
        key: "patchpanel",
        context: "Modify | Place Patch Panel",
        letters: "PB",
        listed: "Patch Panel: 48 ports",
        not_listed: "Rack: 600 x 1000",
        first: "Patch Panel",
    },
];

#[test]
fn each_discipline_tab_has_its_tools_and_none_of_the_architecture_tabs() {
    let tabs: [(&str, &[&str]); 5] = [
        ("Plumbing", &["Pipe", "Plumbing Fixture", "Pipe Fitting", "Pipe Accessory"]),
        ("HVAC", &["Duct", "Hanger"]),
        ("Electrical", &["Electrical Equipment", "Device", "Lighting Fixture", "Conduit", "Cable Tray", "Wire"]),
        ("Lightning Protection", &["Air Terminal", "Down Conductor", "Earthing Electrode", "Inspection Box", "Earthing Conductor"]),
        ("Data", &["Data Outlet", "Voice Outlet", "Rack", "Patch Panel", "Cable Tray", "Cabling"]),
    ];
    for (tab, labels) in tabs {
        let mut h = app(BOX);
        press(&mut h, tab);
        for label in labels {
            assert!(h.query_by_label(label).is_some(), "{tab}: {label}");
        }
        assert!(h.query_by_label("Door").is_none(), "{tab} has the Architecture tab's tools");
    }
}

#[test]
fn runs_of_the_mep_go_between_two_clicks_centred_on_their_height_and_chain_on() {
    for c in RUN_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        assert!(h.query_by_label(c.context).is_some(), "{}", c.context);
        click(&mut h, P2(1000.0, 1000.0));
        click(&mut h, P2(5000.0, 1000.0));
        let made = ids(&h, c.category);
        assert_eq!(made.len(), 1, "{}", c.button);
        assert_eq!((field(&h, made[0], "type"), field(&h, made[0], "justify")), (json!(c.default_type), json!("centre")));
        assert_eq!(axis(&h, made[0]), json!([[1000.0, 1000.0, 0.0], [5000.0, 1000.0, 0.0]]));
        // Chain: the next starts where it ended; Esc drops it, then the tool.
        assert_eq!(h.state().tool, Tool::Run(c.category, Some(P2(5000.0, 1000.0))));
        click(&mut h, P2(5000.0, 4000.0));
        assert_eq!(ids(&h, c.category).len(), 2);
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        assert_eq!(h.state().tool, Tool::Modify);
        assert_eq!(h.state().session.history().last().copied(), Some(c.button));
    }
}

#[test]
fn the_options_of_a_run_tool_set_its_justification_height_and_type_and_are_its_own() {
    for c in RUN_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        press(&mut h, "Chain");
        h.get_by_role_and_label(Role::ComboBox, "Justification:").click();
        h.run();
        press(&mut h, "Bottom");
        type_into(&mut h, "Offset:", "2400");
        press(&mut h, "Type Selector");
        press(&mut h, c.other);
        click(&mut h, P2(1000.0, 1000.0));
        click(&mut h, P2(5000.0, 1000.0));
        let made = ids(&h, c.category)[0];
        assert_eq!((field(&h, made, "type"), field(&h, made, "justify")), (json!(c.other), json!("bottom")));
        assert_eq!(field(&h, made, "offset"), json!(2400.0));
        // What isn't a height is said, and makes nothing.
        type_into(&mut h, "Offset:", "high");
        click(&mut h, P2(1000.0, 2000.0));
        click(&mut h, P2(5000.0, 2000.0));
        assert!(h.state().status.error && h.state().status.text.contains("high"), "{:?}", h.state().status);
        assert_eq!(ids(&h, c.category).len(), 1);
        // The options a beam was left with are not this tool's: it starts centred, at the level.
        key(&mut h, Key::Escape);
        key(&mut h, Key::Escape);
        press(&mut h, "Structure");
        press(&mut h, "Beam");
        assert_eq!(h.state().run_justify, bimcraft_core::model::Justify::Top);
        key(&mut h, Key::Escape);
        from_tab(&mut h, c.tab, c.button);
        assert_eq!(h.state().run_justify, bimcraft_core::model::Justify::Bottom, "each tool keeps its own");
    }
}

#[test]
fn a_run_tool_shows_the_run_a_click_would_make_and_how_long_it_is() {
    for c in RUN_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        click(&mut h, P2(1000.0, 1000.0));
        h.hover_at(h.state().screen(P2(5000.0, 1000.0)));
        h.run();
        let outlines = tests_previewed(&h);
        let (a, b) = (h.state().screen(P2(0.0, 0.0)), h.state().screen(P2(1000.0, 0.0)));
        let width = f64::from(b.x - a.x) / 1000.0 * c.width;
        assert!(
            outlines.iter().any(|o| {
                let (lo, hi) = o.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
                ((hi - lo) as f64 - width).abs() < 1.5 && o.len() == 4
            }),
            "{}: {outlines:?}",
            c.button
        );
        assert!(painted_text(&h).contains(&"4000".to_string()), "{:?}", painted_text(&h));
        assert!(ids(&h, c.category).is_empty(), "a sketch isn't an element");
    }
}

/// The accent-coloured closed outlines the window drew, as the Structure tests find a preview.
fn tests_previewed(h: &Harness<BimApp>) -> Vec<Vec<Pos2>> {
    fn walk(s: &egui::Shape, out: &mut Vec<Vec<Pos2>>) {
        match s {
            egui::Shape::Path(p) if p.closed && p.stroke.color == egui::epaint::ColorMode::Solid(crate::style::pal().accent) => {
                out.push(p.points.clone())
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|c| walk(&c.shape, &mut out));
    // On the drawing: a ribbon button that is on draws its icon in the accent too.
    let view = h.state().view_rect;
    out.retain(|o| o.iter().all(|p| view.contains(*p)));
    out
}

#[test]
fn a_fixture_tool_places_a_family_of_its_kind_where_clicked_and_lists_only_those() {
    for c in FIXTURE_TOOLS {
        let mut h = app(BOX);
        from_tab(&mut h, c.tab, c.button);
        assert!(h.query_by_label(c.context).is_some(), "{}", c.context);
        assert_eq!(h.state().tool, Tool::Fixture(c.key));
        // With none picked, the first of its kind goes where clicked.
        click(&mut h, P2(2000.0, 2000.0));
        let placed = ids(&h, "component");
        assert_eq!((placed.len(), field(&h, placed[0], "family")), (1, json!(c.first)), "{}", c.button);
        // The Type Selector lists the families of its kind, and no others; the one picked is the one placed, turned by Space.
        press(&mut h, "Type Selector");
        assert!(h.query_by_label(c.listed).is_some(), "{} lists {}", c.button, c.listed);
        assert!(h.query_by_label(c.not_listed).is_none(), "{} lists {}", c.button, c.not_listed);
        press(&mut h, c.listed);
        key(&mut h, Key::Space);
        click(&mut h, P2(4000.0, 2000.0));
        let (family, ty) = c.listed.split_once(": ").unwrap_or_default();
        let second = ids(&h, "component")[1];
        assert_eq!((field(&h, second, "family"), field(&h, second, "type")), (json!(family), json!(ty)), "{}", c.button);
        assert_eq!(field(&h, second, "angle"), json!(90.0), "{}", c.button);
        key(&mut h, Key::Escape);
        assert_eq!(h.state().tool, Tool::Modify);
    }
}

#[test]
fn the_fixture_tool_shows_the_fixture_a_click_would_place() {
    let mut h = app(BOX);
    from_tab(&mut h, "Plumbing", "Plumbing Fixture");
    // Shapes in the accent over the drawing: the ribbon's button that is on has its icon in the accent too, which this must not count.
    let in_accent = |h: &Harness<BimApp>| {
        fn walk(s: &egui::Shape, view: egui::Rect, n: &mut usize) {
            let accent = egui::epaint::ColorMode::Solid(crate::style::pal().accent);
            match s {
                egui::Shape::Path(p) if p.stroke.color == accent && p.points.iter().all(|q| view.contains(*q)) => *n += 1,
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == crate::style::pal().accent && points.iter().all(|q| view.contains(*q)) =>
                {
                    *n += 1
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, view, n)),
                _ => {}
            }
        }
        let mut n = 0;
        h.output().shapes.iter().for_each(|c| walk(&c.shape, h.state().view_rect, &mut n));
        n
    };
    let before = in_accent(&h);
    h.hover_at(h.state().screen(P2(3000.0, 3000.0)));
    h.run();
    assert!(in_accent(&h) > before, "the bathtub it would place is drawn in the accent: {before} before, {} after", in_accent(&h));
    assert!(ids(&h, "component").is_empty());
}

#[test]
fn revits_shortcuts_pick_the_tools_of_the_discipline_tabs() {
    let mut h = app(BOX);
    for c in RUN_TOOLS {
        shortcut(&mut h, c.letters);
        assert_eq!(h.state().tool, Tool::Run(c.category, None), "{}", c.letters);
        key(&mut h, Key::Escape);
    }
    for c in FIXTURE_TOOLS {
        shortcut(&mut h, c.letters);
        assert_eq!(h.state().tool, Tool::Fixture(c.key), "{}", c.letters);
        key(&mut h, Key::Escape);
    }
    let listed: Vec<(&str, &str)> = crate::shortcuts();
    // Each is listed by its button's name, which the command's label (Conduit, Cable Tray, Wire…) is.
    let names = RUN_TOOLS.iter().map(|c| (c.letters, c.button)).chain(FIXTURE_TOOLS.iter().map(|c| (c.letters, c.button)));
    for (letters, name) in names {
        assert!(listed.contains(&(letters, name)), "{letters} {name}");
    }
}

#[test]
fn a_selected_run_of_the_mep_has_its_palette_and_edit_type_changes_its_round_section_and_material() {
    for c in RUN_TOOLS {
        let mut h = app(&format!("{BOX}\n{} {{\"points\": [[1000, 1000], [5000, 1000]], \"offset\": 2400}}", c.command));
        let a = ids(&h, c.category)[0];
        click(&mut h, P2(3000.0, 1000.0));
        assert_eq!(h.state().selection, [a]);
        for row in ["Reference Level", "Start Level Offset", "End Level Offset", "Z Justification", "Length"] {
            assert!(h.query_by_label(row).is_some(), "{row}");
        }
        // Its system is its type's, no row of its own; a wire is of no carrier.
        let routed = bimcraft_core::routing::Carrier::of(c.category).is_some();
        assert_eq!(h.query_by_label("System").is_none(), routed, "{}", c.category);
        // Edit Type: a round type says its diameter, not a depth; a rectangular one its width and its depth; and its roundness and
        // material can change.
        press(&mut h, "Edit Type");
        let (size, depth) = if c.round { ("Diameter", "Depth") } else { ("Width", "Diameter") };
        assert!(h.query_by_label(size).is_some() && h.query_by_label(depth).is_none(), "{}", c.category);
        type_into(&mut h, size, "63");
        h.get_by_role_and_label(Role::ComboBox, "Material").click();
        h.run();
        press(&mut h, "Copper");
        press(&mut h, "OK");
        let t = h.state().session.model.types.runs[c.category][c.default_type].clone();
        let (d, round) = if c.round { (63.0, true) } else { (t.depth, false) };
        assert_eq!((t.width, t.depth, t.round, t.material.as_str()), (63.0, d, round, "Copper"), "{}", c.category);
        assert_eq!(field(&h, a, "width"), json!(63.0));
        // Made round or not, it takes the other shape.
        press(&mut h, "Edit Type");
        press(&mut h, "Round");
        if c.round {
            type_into(&mut h, "Depth", "40");
        } else {
            type_into(&mut h, "Diameter", "80");
        }
        press(&mut h, "OK");
        let t = h.state().session.model.types.runs[c.category][c.default_type].clone();
        let expected = if c.round { (63.0, 40.0, false) } else { (80.0, 80.0, true) };
        assert_eq!((t.width, t.depth, t.round), expected, "{}", c.category);
    }
}

#[test]
fn a_duplicated_run_type_can_change_its_roundness_and_material() {
    let mut h = app("pipe {\"points\": [[0, 0], [4000, 0]], \"offset\": 2400}");
    let a = ids(&h, "pipe")[0];
    click(&mut h, P2(2000.0, 0.0));
    press(&mut h, "Edit Type");
    press(&mut h, "Duplicate…");
    type_into(&mut h, "New type", "Tray 100 x 50");
    press(&mut h, "Create");
    press(&mut h, "Round");
    type_into(&mut h, "Width", "100");
    type_into(&mut h, "Depth", "50");
    h.get_by_role_and_label(Role::ComboBox, "Material").click();
    h.run();
    press(&mut h, "Copper");
    press(&mut h, "OK");
    let made = h.state().session.model.types.runs["pipe"]["Tray 100 x 50"].clone();
    assert_eq!((made.width, made.depth, made.round, made.material.as_str()), (100.0, 50.0, false, "Copper"));
    assert_eq!(field(&h, a, "type"), json!("Tray 100 x 50"));
    // And the type it copied is as it was.
    let was = h.state().session.model.types.runs["pipe"]["PVC 50"].clone();
    assert_eq!((was.width, was.round, was.material.as_str()), (50.0, true, "PVC"));
}

#[test]
fn create_similar_and_the_view_lists_know_the_categories_of_the_discipline_tabs() {
    let mut h = app("pipe {\"points\": [[0, 0], [4000, 0]], \"type\": \"Copper 22\"}");
    let a = ids(&h, "pipe")[0];
    h.state_mut().selection = vec![a];
    shortcut(&mut h, "CS");
    assert_eq!(h.state().tool, Tool::Run("pipe", None));
    click(&mut h, P2(100.0, 100.0));
    click(&mut h, P2(2100.0, 100.0));
    assert_eq!(field(&h, *ids(&h, "pipe").last().unwrap(), "type"), json!("Copper 22"), "the type of what it copies");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    shortcut(&mut h, "VV");
    for name in CATEGORY_NAMES {
        assert!(h.query_by_label(name).is_some(), "{name}");
    }
}

#[test]
fn the_new_schedule_dialog_lists_the_categories_of_the_discipline_tabs_and_names_a_schedule_after_one() {
    let mut h = app("pipe {\"points\": [[0, 0], [4000, 0]], \"system\": \"Esgoto\"}");
    press(&mut h, "View");
    press(&mut h, "Schedules");
    press(&mut h, "Schedule/Quantities…");
    // The list scrolls: its entry is there for a screen reader if not under the pointer.
    h.get_by_role_and_label(Role::Button, "Pipes").click_accesskit();
    h.run();
    let named = {
        use egui_kittest::kittest::NodeT;
        h.get_by_role_and_label(Role::TextInput, "Name:").accesskit_node().value()
    };
    assert_eq!(named.as_deref(), Some("Pipe Schedule"));
    press(&mut h, "OK");
    assert_eq!(ids(&h, "schedule").len(), 1);
}

#[test]
fn the_discipline_tabs_speak_portuguese_and_spanish_and_leave_no_english() {
    use crate::lang::Lang;
    use egui_kittest::kittest::{By, NodeT};
    let english = |h: &Harness<BimApp>, l: Lang| -> Vec<String> {
        h.query_all(By::new())
            .filter_map(|n| n.accesskit_node().label().or_else(|| n.accesskit_node().value()))
            .filter(|s| crate::lang::translated_in(l, s).is_some_and(|x| x != s))
            .collect()
    };
    let script = format!(
        "{BOX}\npipe {{\"points\": [[1000, 1000], [5000, 1000]], \"offset\": 2400}}\nconduit {{\"points\": [[1000, 2000], [5000, 2000]], \"offset\": 2400}}\n\
         cable_tray {{\"points\": [[1000, 3000], [5000, 3000]], \"offset\": 2600}}\nwire {{\"points\": [[1000, 4000], [5000, 4000]], \"offset\": 2400}}\n\
         component {{\"family\": \"WC\", \"at\": [7000, 1000]}}\ncomponent {{\"family\": \"Outlet\", \"type\": \"Low 300\", \"at\": [7000, 3000]}}\n\
         down_conductor {{\"points\": [[6000, 5000], [6000, 5000]], \"offset\": 0, \"end_offset\": 3000}}\n\
         component {{\"family\": \"Air Terminal\", \"type\": \"1000\", \"at\": [7000, 5000]}}\n\
         cabling {{\"points\": [[500, 5000], [2000, 5000]], \"offset\": 2400}}"
    );
    let mut h = app(&script);
    assert!(english(&h, Lang::Spanish).contains(&"Plumbing".to_string()), "the probe finds what it looks for");
    let expected = [
        (
            Lang::Portuguese,
            [
                ("Hidrossanitário", vec!["Tubulação", "Peça sanitária", "Conexão de tubulação", "Acessório de tubulação"]),
                ("Elétrico", vec!["Equipamento elétrico", "Dispositivo", "Luminária", "Eletroduto", "Eletrocalha", "Fio"]),
                ("SPDA", vec!["Captor", "Condutor de descida", "Haste de aterramento", "Caixa de inspeção", "Condutor de aterramento"]),
                ("Lógica, Dados e Voz", vec!["Ponto de dados", "Ponto de voz", "Rack", "Patch panel", "Eletrocalha", "Cabeamento"]),
            ],
        ),
        (
            Lang::Spanish,
            [
                ("Fontanería", vec!["Tubería", "Aparato sanitario", "Conexión de tubería", "Accesorio de tubería"]),
                ("Eléctrico", vec!["Equipo eléctrico", "Dispositivo", "Luminaria", "Tubo conduit", "Bandeja portacables", "Cable"]),
                (
                    "SPDA",
                    vec![
                        "Terminal aéreo",
                        "Conductor de bajada",
                        "Electrodo de puesta a tierra",
                        "Caja de inspección",
                        "Conductor de puesta a tierra",
                    ],
                ),
                ("Datos y Voz", vec!["Punto de datos", "Punto de voz", "Rack", "Panel de parcheo", "Bandeja portacables", "Cableado"]),
            ],
        ),
    ];
    for (l, tabs) in expected {
        h.state_mut().lang = l;
        h.run();
        let mut missed = english(&h, l);
        for (tab, labels) in tabs {
            press(&mut h, tab);
            missed.extend(english(&h, l));
            for label in labels {
                assert!(h.query_by_label(label).is_some(), "{label}");
                press(&mut h, label);
                missed.extend(english(&h, l));
                click(&mut h, P2(100.0, 100.0));
                missed.extend(english(&h, l));
                key(&mut h, Key::Escape);
                key(&mut h, Key::Escape);
            }
        }
        // What they made, selected: the palette and the contextual tab; and a pipe's type dialog.
        for point in [
            P2(3000.0, 1000.0),
            P2(3000.0, 2000.0),
            P2(3000.0, 3000.0),
            P2(3000.0, 4000.0),
            P2(7000.0, 3000.0),
            P2(7000.0, 1000.0),
            P2(6000.0, 5000.0),
            P2(7000.0, 5000.0),
            P2(1000.0, 5000.0),
        ] {
            click(&mut h, point);
            missed.extend(english(&h, l));
            key(&mut h, Key::Escape);
        }
        click(&mut h, P2(3000.0, 1000.0));
        press(&mut h, crate::lang::translated_in(l, "Edit Type").unwrap_or("Edit Type"));
        missed.extend(english(&h, l));
        press(&mut h, crate::lang::translated_in(l, "Cancel").unwrap_or("Cancel"));
        key(&mut h, Key::Escape);
        missed.sort();
        missed.dedup();
        assert!(missed.is_empty(), "{l:?}: {missed:?}");
    }
    h.state_mut().lang = Lang::English;
    h.run();
    use crate::lang::category;
    assert_eq!([category("pipe", false), category("cabletray", true)], ["Pipe", "Cable Trays"]);
    h.state_mut().lang = Lang::Portuguese;
    h.run();
    assert_eq!(
        [category("pipe", true), category("conduit", false), category("cabletray", false)],
        ["Tubulações", "Eletroduto", "Eletrocalha"]
    );
}

#[test]
fn the_electrical_tab_loads_the_iec_60617_symbols_on_request_and_only_once() {
    let mut h = app(BOX);
    // A new project doesn't come with them.
    assert!(!h.state().session.model.families.contains_key("Switch (IEC 60617)"));
    press(&mut h, "Electrical");
    press(&mut h, "Load IEC 60617 Symbols");
    let families = |h: &Harness<BimApp>| h.state().session.model.families.clone();
    let loaded = families(&h);
    assert!(loaded.contains_key("Switch (IEC 60617)") && loaded.contains_key("Socket (IEC 60617)"));
    assert!(!h.state().status.error, "{}", h.state().status.text);
    // Again changes nothing, and the Device tool lists the symbols of its kinds.
    press(&mut h, "Load IEC 60617 Symbols");
    assert_eq!(families(&h), loaded);
    press(&mut h, "Device");
    press(&mut h, "Type Selector");
    assert!(h.query_by_label("Switch (IEC 60617): Single-pole").is_some());
    assert!(h.query_by_label("Cooker: Standard").is_none(), "a cooker is not a device");
    // And one placed on the plan is a component of its family.
    h.get_by_label("Switch (IEC 60617): Single-pole").scroll_to_me();
    h.run();
    press(&mut h, "Switch (IEC 60617): Single-pole");
    click(&mut h, P2(2000.0, 2000.0));
    let placed = ids(&h, "component");
    assert_eq!(field(&h, placed[0], "family"), json!("Switch (IEC 60617)"));
}

/// A plan with a box of walls, a ceiling luminaire, an outlet and a switch.
const FIXTURES_PLAN: &str = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true}
component {"family": "Ceiling Luminaire", "at": [2000, 2000], "offset": -2000}
component {"family": "Outlet", "type": "Low 300", "at": [1000, 300]}
component {"family": "Switch", "type": "Low 300", "at": [3000, 300]}"#;

/// The component of `family`, by its id.
fn placed(h: &Harness<BimApp>, family: &str) -> Id {
    ids(h, "component").into_iter().find(|id| field(h, *id, "family") == json!(family)).unwrap()
}

/// What the plan of Level 1 draws of element `id`, as the window's own view of it shows: its primitives.
fn drawn_of(h: &Harness<BimApp>, id: Id) -> usize {
    let d = bimcraft_core::render::plan(&h.state().session.model, 100000, 1600, 1000);
    d.owners.iter().filter(|o| **o == Some(id)).count()
}

/// Hiding Lighting Fixtures in Visibility/Graphics on the plan leaves the luminaires out of it, and the outlets and switches in.
fn lighting_hidden_in_visibility_graphics(mut h: Harness<'static, BimApp>) {
    let (lamp, outlet, switch) = (placed(&h, "Ceiling Luminaire"), placed(&h, "Outlet"), placed(&h, "Switch"));
    assert!([lamp, outlet, switch].iter().all(|id| drawn_of(&h, *id) > 0), "all three are drawn to begin with");
    shortcut(&mut h, "VV");
    // Each family category is a row of its own: Lighting, Outlets, Switches… and no Components row.
    for row in ["Lighting Fixtures", "Outlets", "Switches", "Electrical Equipment", "Data Outlets"] {
        assert!(h.query_by_role_and_label(Role::CheckBox, row).is_some(), "{row}");
    }
    assert!(h.query_by_role_and_label(Role::CheckBox, "Components").is_none());
    pick(&mut h, Role::CheckBox, "Lighting Fixtures");
    press(&mut h, "OK");
    let g = plan_graphics(&h, 100000);
    assert!(g.categories["lighting"].hidden && !g.categories.contains_key("component"));
    assert_eq!(drawn_of(&h, lamp), 0, "the luminaire is gone from the plan");
    assert!(drawn_of(&h, outlet) > 0 && drawn_of(&h, switch) > 0, "the outlet and the switch stay");
    // Level 2's plan is its own view: its luminaires are not touched.
    assert!(bimcraft_core::graphics::Look::of(&h.state().session.model, 100001).shows(lamp));
}

#[test]
fn hiding_lighting_in_visibility_graphics_hides_the_luminaires_of_the_plan_in_rev() {
    lighting_hidden_in_visibility_graphics(app(FIXTURES_PLAN));
}

#[test]
fn hiding_lighting_in_visibility_graphics_hides_the_luminaires_of_the_plan_in_bimcraft() {
    lighting_hidden_in_visibility_graphics(bimcraft(FIXTURES_PLAN));
}

/// A project from before the rows were split, which hid `component` in a view, shows its rows as hidden and lets the view show
/// one of them again.
fn an_older_components_override_is_the_rows_of_the_family_categories(mut h: Harness<'static, BimApp>) {
    let (lamp, outlet) = (placed(&h, "Ceiling Luminaire"), placed(&h, "Outlet"));
    h.state_mut().run("graphics", json!({"view": 100000, "hide": ["component"]}));
    h.run();
    assert!(drawn_of(&h, lamp) == 0 && drawn_of(&h, outlet) == 0);
    shortcut(&mut h, "VV");
    // Lighting Fixtures is shown as hidden, so a click shows it, and the rest stay hidden.
    pick(&mut h, Role::CheckBox, "Lighting Fixtures");
    press(&mut h, "OK");
    let g = plan_graphics(&h, 100000);
    assert!(!g.categories.contains_key("component") && !g.hides("lighting") && g.hides("outlet"), "{g:?}");
    assert!(drawn_of(&h, lamp) > 0 && drawn_of(&h, outlet) == 0);
}

#[test]
fn an_older_components_override_is_the_rows_of_the_family_categories_in_rev() {
    an_older_components_override_is_the_rows_of_the_family_categories(app(FIXTURES_PLAN));
}

#[test]
fn an_older_components_override_is_the_rows_of_the_family_categories_in_bimcraft() {
    an_older_components_override_is_the_rows_of_the_family_categories(bimcraft(FIXTURES_PLAN));
}

/// A distribution board placed by command, and selected.
fn board_selected(h: &mut Harness<BimApp>, at: [i32; 2]) -> Id {
    let r = h.state_mut().session.execute("component", &json!({"family": "Distribution Board", "type": "12 circuits", "at": at}));
    let id = r.expect("a board")["id"].as_u64().expect("its id");
    h.state_mut().selection = vec![id];
    h.run();
    id
}

fn panel_of(h: &Harness<BimApp>, id: Id) -> Option<bimcraft_core::electrical::Panel> {
    match h.state().session.model.elements.get(id) {
        Some(Element::Component(c)) => c.panel.clone(),
        _ => None,
    }
}

#[test]
fn a_distribution_boards_electrical_data_is_set_in_its_properties_and_undone() {
    let mut h = app(BOX);
    let main = board_selected(&mut h, [1000, 1000]);
    let sub = board_selected(&mut h, [3000, 1000]);
    assert!(h.query_by_label("Distribution System").is_some(), "the group is there for a board");
    let steps = h.state().session.history().len();
    choose(&mut h, "Distribution System", "230/400 V");
    type_role(&mut h, Role::TextInput, "Mains", "63");
    type_role(&mut h, Role::TextInput, "Max #1 Pole Breakers", "24");
    let p = panel_of(&h, sub).expect("it has data now");
    assert_eq!((p.distribution.as_deref(), p.mains, p.slots), (Some("230/400 V"), Some(63.0), Some(24)));
    assert_eq!(h.state().session.history().len(), steps + 3, "a step for each edit");
    // Supply From lists the other boards, by id and type.
    choose(&mut h, "Supply From", &format!("{main} 12 circuits"));
    assert_eq!(panel_of(&h, sub).unwrap().supply_from, Some(h.state().session.model.guid(main)));
    // The one it feeds says so.
    h.state_mut().selection = vec![main];
    h.run();
    assert!(h.query_by_label(&sub.to_string()).is_some(), "Supplies lists the board it feeds");
    // Undone, a step at a time.
    h.state_mut().selection = vec![sub];
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(panel_of(&h, sub).unwrap().supply_from, None);
    // A field emptied takes the value away; one that is no number is said, and changes nothing.
    type_role(&mut h, Role::TextInput, "Mains", "");
    assert_eq!(panel_of(&h, sub).unwrap().mains, None);
    type_role(&mut h, Role::TextInput, "Mains", "lots");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(panel_of(&h, sub).unwrap().mains, None);
}

#[test]
fn only_a_distribution_board_has_the_electrical_group() {
    let mut h = app(BOX);
    let r = h.state_mut().session.execute("component", &json!({"family": "Ceiling Luminaire", "at": [1000, 1000]}));
    h.state_mut().selection = vec![r.expect("a luminaire")["id"].as_u64().expect("its id")];
    h.run();
    assert!(h.query_by_label("Distribution System").is_none());
}

/// A board on 127/220 V and `n` luminaires (127 V, 12 VA), by command; the board and the luminaires selected.
fn board_and_lamps(h: &mut Harness<BimApp>, n: i32) -> (Id, Vec<Id>) {
    let board = board_selected(h, [1000, 1000]);
    let s = &mut h.state_mut().session;
    s.execute("panel", &json!({"id": board, "distribution": "127/220 V", "mains": 63, "slots": 24})).expect("the board's system");
    let lamps: Vec<Id> = (0..n)
        .map(|i| {
            let r = s.execute("component", &json!({"family": "Ceiling Luminaire", "at": [1000 + 1000 * i, 2000]}));
            r.expect("a luminaire")["id"].as_u64().expect("its id")
        })
        .collect();
    h.state_mut().selection = std::iter::once(board).chain(lamps.iter().copied()).collect();
    h.run();
    (board, lamps)
}

fn circuit_of(h: &Harness<BimApp>, id: Id) -> Option<bimcraft_core::electrical::Circuit> {
    match h.state().session.model.elements.get(id) {
        Some(Element::Circuit(c)) => Some(c.clone()),
        _ => None,
    }
}

#[test]
fn create_circuit_puts_the_selected_devices_on_the_selected_board_and_selects_it() {
    let mut h = app(BOX);
    let (board, lamps) = board_and_lamps(&mut h, 3);
    from_tab(&mut h, "Electrical", "Create Circuit");
    let made = h.state().selection.clone();
    let [id] = made[..] else { panic!("the circuit is selected: {made:?}") };
    let c = circuit_of(&h, id).expect("a circuit");
    let m = &h.state().session.model;
    assert_eq!(c.panel, m.guid(board));
    assert_eq!(c.devices, lamps.iter().map(|l| m.guid(*l)).collect::<Vec<_>>());
    assert_eq!((c.number, c.poles), (1, 1));
    // Its palette shows what it loads, and the group is the circuit's.
    assert!(h.query_by_label("Circuit Number").is_some());
    assert!(h.query_by_label("Distribution System").is_none());
    // Undone, it is gone.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert!(circuit_of(&h, id).is_none());
}

#[test]
fn create_circuit_says_what_is_missing_and_makes_nothing() {
    let mut h = app(BOX);
    // The tab first: a selected board's palette has a group of the same name.
    press(&mut h, "Electrical");
    let board = board_selected(&mut h, [1000, 1000]);
    press(&mut h, "Create Circuit");
    assert!(h.state().status.error, "a board with no devices: {}", h.state().status.text);
    let r = h.state_mut().session.execute("component", &json!({"family": "Ceiling Luminaire", "at": [1000, 2000]}));
    h.state_mut().selection = vec![r.expect("a luminaire")["id"].as_u64().expect("its id")];
    h.run();
    press(&mut h, "Create Circuit");
    assert!(h.state().status.error, "devices with no board: {}", h.state().status.text);
    let n = h.state().session.model.elements.iter().filter(|(_, e)| matches!(e, Element::Circuit(_))).count();
    assert_eq!((n, board > 0), (0, true));
}

#[test]
fn a_circuits_properties_edit_it_through_the_circuit_command_and_say_what_it_loads() {
    let mut h = app(BOX);
    let (_, lamps) = board_and_lamps(&mut h, 2);
    from_tab(&mut h, "Electrical", "Create Circuit");
    let id = h.state().selection[0];
    // Two 12 VA luminaires at 127 V.
    assert!(h.query_by_label("24 VA").is_some(), "its load is shown");
    type_role(&mut h, Role::TextInput, "Circuit Number", "7");
    type_role(&mut h, Role::TextInput, "Rating", "10");
    type_role(&mut h, Role::TextInput, "Name", "Sala");
    let c = circuit_of(&h, id).expect("a circuit");
    assert_eq!((c.number, c.rating_a, c.name.as_str()), (7, 10.0, "Sala"));
    assert_eq!(c.devices.len(), lamps.len());
    // A number it is not is said, and changes nothing.
    type_role(&mut h, Role::TextInput, "Rating", "lots");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(circuit_of(&h, id).map(|c| c.rating_a), Some(10.0));
    // A value the core refuses is said too, and the circuit stays.
    type_role(&mut h, Role::TextInput, "Number of Poles", "2");
    assert!(h.state().status.error, "two poles against one-pole luminaires: {}", h.state().status.text);
    assert_eq!(circuit_of(&h, id).map(|c| c.poles), Some(1));
}

/// A board on 127/220 V with a circuit of two luminaires, selected, and its panel schedule made by the command.
fn board_with_a_circuit(h: &mut Harness<BimApp>) -> (Id, Id, Id) {
    let (board, lamps) = board_and_lamps(h, 2);
    let s = &mut h.state_mut().session;
    let circuit = s.execute("circuit", &json!({"devices": lamps, "panel": board})).expect("a circuit")["id"].as_u64().expect("its id");
    let view =
        s.execute("panel_schedule", &json!({"panel": board, "name": "QD-1"})).expect("a panel schedule")["id"].as_u64().expect("its id");
    h.state_mut().selection = vec![board];
    h.run();
    (board, circuit, view)
}

#[test]
fn electrical_panel_schedule_makes_the_selected_boards_schedule_and_opens_it() {
    let mut h = app(BOX);
    press(&mut h, "Electrical");
    let board = board_selected(&mut h, [1000, 1000]);
    press(&mut h, "Panel Schedule");
    let [view] = ids(&h, "panelschedule")[..] else { panic!("one panel schedule: {:?}", ids(&h, "panelschedule")) };
    assert_eq!(h.state().sheet, Sheet::Table(view), "it is open");
    assert_eq!(field(&h, view, "panel_id"), json!(board));
    // Its bar and its summary are there.
    for label in ["Mark as Spare", "Mark as Space", "Load Summary by Phase", "Load Summary by Classification"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // Nothing selected that is a board is said, and makes nothing.
    h.state_mut().selection.clear();
    h.run();
    h.state_mut().sheet = Sheet::Plan(100000);
    h.run();
    press(&mut h, "Panel Schedule");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(ids(&h, "panelschedule").len(), 1);
}

#[test]
fn a_panel_schedule_is_in_the_browser_and_place_view_puts_it_on_a_sheet() {
    let mut h = app_at(BOX, 0.05);
    let (_, _, view) = board_with_a_circuit(&mut h);
    assert!(h.query_by_label("QD-1").is_some(), "the project browser lists it");
    assert!(h.query_by_label("Panel Schedules").is_some());
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    press(&mut h, "Panel Schedule: QD-1");
    let [vp] = ids(&h, "viewport")[..] else { panic!("one viewport") };
    assert_eq!(field(&h, vp, "view"), json!(view));
    // Placed, it is no longer offered; a double click on it opens it.
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    assert!(h.query_by_label("Panel Schedule: QD-1").is_none());
    key(&mut h, Key::Escape);
    let at = field(&h, vp, "at");
    double_click(&mut h, P2(at[0].as_f64().unwrap(), at[1].as_f64().unwrap()));
    assert_eq!(h.state().sheet, Sheet::Table(view));
}

#[test]
fn the_panel_schedule_edits_its_circuits_in_place_and_marks_slots_as_spares_and_spaces() {
    let mut h = app(BOX);
    let (board, circuit, view) = board_with_a_circuit(&mut h);
    h.state_mut().open_sheet(Sheet::Table(view));
    h.run();
    // A cell typed in changes the circuit and the totals.
    type_role(&mut h, Role::TextInput, "Description", "Iluminação");
    type_role(&mut h, Role::TextInput, "Trip", "10");
    let c = circuit_of(&h, circuit).expect("a circuit");
    assert_eq!((c.name.as_str(), c.rating_a), ("Iluminação", 10.0));
    type_role(&mut h, Role::TextInput, "Trip", "lots");
    assert!(h.state().status.error, "{}", h.state().status.text);
    assert_eq!(circuit_of(&h, circuit).map(|c| c.rating_a), Some(10.0));
    // A slot picked is marked a spare, then a space again.
    press(&mut h, "5");
    press(&mut h, "Mark as Spare");
    let spare = h.state().session.model.elements.iter().find_map(|(i, e)| matches!(e, Element::Circuit(c) if c.number == 5).then_some(*i));
    let spare = spare.expect("a spare on slot 5");
    assert!(circuit_of(&h, spare).is_some_and(|c| c.devices.is_empty()));
    press(&mut h, "Mark as Space");
    assert!(circuit_of(&h, spare).is_none(), "a space has no breaker");
    // A circuit is moved to a phase by the bar: slot 3 is on B.
    h.state_mut().panel_slot = Some(1);
    h.run();
    press(&mut h, "Phase B");
    assert_eq!(circuit_of(&h, circuit).map(|c| c.number), Some(3));
    assert_eq!(h.state().session.model.panel_feeds(board).len(), 0);
    // Undone like any edit.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(circuit_of(&h, circuit).map(|c| c.number), Some(1));
}

/// A box with IEC 60617's symbols loaded and two switches placed, and a bed: what Label Position's keys are tried on.
fn symbols(h: &Harness<BimApp>) -> (Id, Id, Id) {
    let comps = ids(h, "component");
    let family = |id: Id| match h.state().session.model.elements.get(id) {
        Some(Element::Component(c)) => c.family.clone(),
        _ => String::new(),
    };
    let switches: Vec<Id> = comps.iter().copied().filter(|id| family(*id) == "Switch (IEC 60617)").collect();
    let bed = comps.iter().copied().find(|id| family(*id) == "Bed").expect("a bed");
    (switches[0], switches[1], bed)
}

const SYMBOLS: &str = r#"symbol_set {"set": "iec60617", "names": "en"}
component {"family": "Switch (IEC 60617)", "type": "Single-pole", "at": [2000, 2000], "params": {"Show Circuit": true, "Circuit": "C1"}}
component {"family": "Switch (IEC 60617)", "type": "Single-pole", "at": [4000, 2000], "params": {"Label Position": -7}}
component {"family": "Bed", "type": "900 x 2000", "at": [6000, 3000]}"#;

fn label_position(h: &Harness<BimApp>, id: Id) -> Value {
    field(h, id, "params")["Label Position"].clone()
}

fn ctrl_space(h: &mut Harness<BimApp>) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::Space);
    h.run();
}

#[test]
fn ctrl_space_steps_a_symbols_label_round_right_above_left_below_one_undo_step_a_press() {
    let mut h = app(&format!("{BOX}\n{SYMBOLS}"));
    let (switch, _, _) = symbols(&h);
    assert_eq!(label_position(&h, switch), Value::Null, "the family's default, right");
    h.state_mut().selection = vec![switch];
    h.run();
    let steps = h.state().session.history().len();
    for (press, want) in [1, 2, 3, 0].into_iter().enumerate() {
        ctrl_space(&mut h);
        assert_eq!(label_position(&h, switch), json!(want));
        assert_eq!(h.state().session.history().len(), steps + press + 1, "one undo step a press");
        assert_eq!(h.state().session.history().last(), Some(&"Label Position"));
    }
    assert_eq!(field(&h, switch, "angle"), json!(0.0), "not turned");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(label_position(&h, switch), json!(3));
}

#[test]
fn space_steps_the_labels_only_where_it_would_do_nothing_else() {
    let mut h = app(&format!("{BOX}\n{SYMBOLS}"));
    let (a, b, _) = symbols(&h);
    // Two symbols, not dragged: Space has no flip and no turn for them, so it steps both labels in one undo step. A value out
    // of the four (-7) counts round from where it falls, Above.
    h.state_mut().selection = vec![a, b];
    h.run();
    let steps = h.state().session.history().len();
    key(&mut h, Key::Space);
    assert_eq!((label_position(&h, a), label_position(&h, b)), (json!(1), json!(2)));
    assert_eq!(h.state().session.history().len(), steps + 1);
    // One symbol alone: Space turns it, as it turns any component, and leaves the label.
    h.state_mut().selection = vec![a];
    h.run();
    key(&mut h, Key::Space);
    assert_eq!(field(&h, a, "angle"), json!(90.0));
    assert_eq!(label_position(&h, a), json!(1));
    assert_eq!(h.state().session.history().last(), Some(&"Rotate"));
}

#[test]
fn with_a_wall_selected_space_flips_and_ctrl_space_steps_the_symbols_label() {
    let mut h = app(&format!("{BOX}\n{SYMBOLS}"));
    let (switch, _, _) = symbols(&h);
    let wall = ids(&h, "wall")[0];
    h.state_mut().selection = vec![wall, switch];
    h.run();
    key(&mut h, Key::Space);
    assert_eq!(h.state().session.history().last(), Some(&"Flip"));
    assert_eq!(label_position(&h, switch), Value::Null, "Space flips the wall and leaves the label");
    let wall_before = element_json(&h.state().session.model, wall);
    ctrl_space(&mut h);
    assert_eq!(h.state().session.history().last(), Some(&"Label Position"));
    assert_eq!(label_position(&h, switch), json!(1));
    assert_eq!(element_json(&h.state().session.model, wall), wall_before, "Ctrl+Space leaves the wall");
}

#[test]
fn ctrl_space_leaves_components_without_a_label_position_alone() {
    let mut h = app(&format!("{BOX}\n{SYMBOLS}"));
    let (switch, _, bed) = symbols(&h);
    let bed_before = element_json(&h.state().session.model, bed);
    h.state_mut().selection = vec![bed];
    h.run();
    let steps = h.state().session.history().len();
    ctrl_space(&mut h);
    assert_eq!(h.state().session.history().len(), steps, "nothing to step");
    h.state_mut().selection = vec![bed, switch];
    h.run();
    ctrl_space(&mut h);
    assert_eq!(label_position(&h, switch), json!(1));
    assert_eq!(element_json(&h.state().session.model, bed), bed_before);
    // Space on the bed alone is the quarter turn it was.
    h.state_mut().selection = vec![bed];
    h.run();
    let steps = h.state().session.history().len();
    key(&mut h, Key::Space);
    assert_eq!(field(&h, bed, "angle"), json!(90.0), "one bed alone turns, as before");
    assert_eq!(h.state().session.history().len(), steps + 1);
}

#[test]
fn space_while_placing_a_symbol_still_turns_it() {
    let mut h = app(&format!("{BOX}\n{SYMBOLS}"));
    let (switch, _, _) = symbols(&h);
    h.state_mut().selection = vec![switch];
    tool(&mut h, "Component");
    let steps = h.state().session.history().len();
    key(&mut h, Key::Space);
    assert_eq!(h.state().component_angle, 90.0);
    assert_eq!(h.state().session.history().len(), steps, "nothing changed in the model");
    ctrl_space(&mut h);
    assert_eq!(h.state().session.history().len(), steps, "Ctrl+Space is Modify's");
    assert_eq!(label_position(&h, switch), Value::Null);
}

/// The hangers there are.
fn hangers(h: &Harness<BimApp>) -> Vec<bimcraft_core::model::Component> {
    let held = |e: &Element| if let Element::Component(c) = e { c.hangs.is_some().then(|| c.clone()) } else { None };
    h.state().session.model.elements.values().filter_map(held).collect()
}

#[test]
fn a_hanger_goes_on_the_duct_clicked_and_says_when_nothing_is_over_it() {
    let mut h = app(&format!("{BOX}\nduct {{\"points\": [[1000,1000],[6000,1000]], \"offset\": 2500}}"));
    from_tab(&mut h, "HVAC", "Hanger");
    let steps = |h: &Harness<BimApp>| h.state().session.history().len();
    let before = steps(&h);
    click(&mut h, P2(4000.0, 4000.0));
    assert!(h.state().status.error && steps(&h) == before, "on nothing: {}", h.state().status.text);
    click(&mut h, P2(3000.0, 1000.0));
    let made = hangers(&h);
    assert_eq!((made.len(), steps(&h)), (1, before + 1), "one undo step: {}", h.state().status.text);
    assert!(h.state().status.error, "nothing over it holds it: {}", h.state().status.text);
    h.state_mut().run("undo", json!({}));
    assert!(hangers(&h).is_empty());
}

const FAN_COIL: &str = r#"family {"name": "Fan Coil", "category": "mechanical", "parameters": [{"name": "Capacity", "kind": "power", "value": 3500, "instance": true}, {"name": "Flow", "kind": "airflow", "value": 600, "instance": true}, {"name": "Rated", "kind": "power", "value": 3516.853}, {"name": "Supply", "kind": "airflow", "value": 339.8021}, {"name": "Rows", "kind": "integer", "value": 2}], "types": {"Standard": {}}, "forms": [{"profile": [[-500, -300], [500, -300], [500, 300], [-500, 300]], "from": 0, "to": 300}]}
component {"family": "Fan Coil", "at": [3000, 3000]}"#;

/// The app with a [`FAN_COIL`] selected, in a project whose lengths are in `length`.
fn fan_coil(length: &str) -> (Harness<'static, BimApp>, bimcraft_core::ids::Id) {
    let mut h = app(&format!("{BOX}\n{FAN_COIL}\nunits {{\"length\": \"{length}\"}}"));
    let id = *h.state().session.model.elements.iter().find(|(_, e)| matches!(e, Element::Component(_))).unwrap().0;
    h.state_mut().selection = vec![id];
    h.run();
    (h, id)
}

fn field_says(h: &Harness<BimApp>, label: &str) -> String {
    text_field(h, label).accesskit_node().value().unwrap_or_default()
}

#[test]
fn a_units_capacity_and_airflow_are_shown_and_typed_in_the_projects_units() {
    for (length, capacity, flow) in [("mm", "3.5", "600"), ("ft", "11942.496", "353.147")] {
        let (mut h, id) = fan_coil(length);
        let number = |said: String| said.split(' ').next().unwrap_or_default().to_string();
        assert_eq!((number(field_says(&h, "Capacity")), number(field_says(&h, "Flow"))), (capacity.into(), flow.into()), "{length}");
        for (field, typed) in [("Capacity", "1 TR"), ("Flow", "100 l/s")] {
            type_into(&mut h, field, typed);
            key(&mut h, Key::Enter);
        }
        let m = &h.state().session.model;
        let Some(Element::Component(c)) = m.elements.get(id) else { panic!() };
        assert!((c.params["Capacity"].as_f64().unwrap() - 3516.85).abs() < 0.01, "{length}: {:?}", c.params);
        assert_eq!(c.params["Flow"], json!(360.0), "{length}");
    }
}

/// Type Properties shows a rounded kW or cfm: one left alone keeps what it is, on the type and on a copy.
#[test]
fn type_properties_keeps_a_power_and_an_airflow_nobody_typed() {
    for length in ["mm", "ft"] {
        let (mut h, _) = fan_coil(length);
        let value = |h: &Harness<BimApp>, name: &str| match h.state().session.model.families["Fan Coil"]
            .values("Standard", &Default::default())
            .unwrap()[name]
        {
            bimcraft_core::family::Val::Number(x) => x,
            _ => panic!("{name} is a number"),
        };
        h.get_by_label("Edit Type").click();
        h.run();
        type_into(&mut h, "Rows", "3");
        h.get_all_by_label("Apply").last().unwrap().click();
        h.run();
        assert_eq!((value(&h, "Rows"), value(&h, "Rated"), value(&h, "Supply")), (3.0, 3516.853, 339.8021), "{length}");
        type_into(&mut h, "Rated", "5 kW");
        h.get_all_by_label("Apply").last().unwrap().click();
        h.run();
        assert_eq!((value(&h, "Rated"), value(&h, "Supply")), (5000.0, 339.8021), "{length}");
    }
}

/// A schedule's filter and its conditional formats compare a capacity in the unit the schedule shows.
#[test]
fn a_schedules_filter_reads_a_capacity_in_the_projects_units() {
    let mut h = app(&format!(
        "{BOX}\n{FAN_COIL}\nschedule {{\"name\": \"Units\", \"category\": \"component\", \"fields\": [\"Type\", \"Capacity\"], \"filters\": [{{\"field\": \"Capacity\", \"op\": \"greater\", \"value\": 2500}}]}}"
    ));
    let id = ids(&h, "schedule")[0];
    let threshold = |h: &Harness<BimApp>| match h.state().session.model.elements.get(id) {
        Some(Element::Schedule(sc)) => sc.filters[0].value.clone(),
        _ => panic!("schedule {id} is gone"),
    };
    h.state_mut().open_sheet(Sheet::Table(id));
    h.run();
    h.get_by_label("Edit Fields").click();
    h.run();
    h.get_all_by_role_and_label(Role::Button, "Filter").last().unwrap().click();
    h.run();
    assert_eq!(field_says(&h, "Filter by:"), "2.5");
    for (typed, watts) in [("5", 5000.0), ("3500 W", 3500.0)] {
        type_into(&mut h, "Filter by:", typed);
        key(&mut h, Key::Enter);
        assert_eq!(threshold(&h), json!(watts), "{typed}");
    }
}

/// The capacities a filter lists are shown and typed in the schedule's unit.
#[test]
fn a_filter_on_a_list_of_capacities_shows_and_reads_kilowatts() {
    let mut h = app(&format!(
        "{BOX}\n{FAN_COIL}\nschedule {{\"name\": \"Units\", \"category\": \"component\", \"fields\": [\"Type\", \"Capacity\"], \"filters\": [{{\"field\": \"Capacity\", \"op\": \"one-of\", \"value\": [2500, 3500]}}]}}"
    ));
    let id = ids(&h, "schedule")[0];
    h.state_mut().open_sheet(Sheet::Table(id));
    h.run();
    h.state_mut().open_schedule_properties(1, None, Default::default());
    h.run();
    assert_eq!(field_says(&h, "Filter by:"), "2.5; 3.5");
    type_into(&mut h, "Filter by:", "2.5; 5");
    key(&mut h, Key::Enter);
    let Some(Element::Schedule(sc)) = h.state().session.model.elements.get(id) else { panic!("schedule {id} is gone") };
    assert_eq!(sc.filters[0].value, json!([2500.0, 5000.0]));
}

/// A check's range is written in the unit the schedule shows, and one nobody typed over stays as it was.
#[test]
fn a_check_of_a_capacity_is_written_in_kilowatts() {
    let mut h = app(&format!(
        "{BOX}\n{FAN_COIL}\nschedule {{\"name\": \"Units\", \"category\": \"component\", \"fields\": [\"Type\", \"Capacity\"]}}"
    ));
    let checks = json!([{"field": "Capacity", "rule": "range", "min": 2500, "max": 3000}]);
    assert!(h.state_mut().run("schedule_check", json!({"schedule": "Units", "checks": checks})).is_some());
    let id = ids(&h, "schedule")[0];
    h.state_mut().open_sheet(Sheet::Table(id));
    h.run();
    h.get_by_label("Check").click();
    h.run();
    h.get_by_label("Checks…").click();
    h.run();
    let shown: Vec<String> = h.get_all_by_role(Role::TextInput).filter_map(|n| n.value()).collect();
    assert!(shown.iter().any(|v| v == "2.5") && shown.iter().any(|v| v == "3"), "{shown:?}");
}

/// A length's unit, feet and small inches are a length's alone: copied to every field, the rest of the format goes to a capacity
/// without them.
#[test]
fn copying_a_lengths_formatting_leaves_what_is_a_lengths_alone_off_a_capacity() {
    let mut h = app(&format!("{BOX}\nunits {{\"length\": \"ft-in\"}}\n{FAN_COIL}"));
    let format = json!({"feet_inches": true, "thousands": true, "unit": "ft"});
    let make =
        json!({"category": "component", "name": "Units", "fields": [{"name": "Elevation from Level", "format": format}, "Capacity"]});
    assert!(h.state_mut().run("schedule", make).is_some());
    let id = ids(&h, "schedule")[0];
    h.state_mut().open_sheet(Sheet::Table(id));
    h.run();
    h.state_mut().open_schedule_properties(0, Some(0), Default::default());
    h.run();
    h.get_by_label("Copy formatting to all fields").click_accesskit();
    h.run();
    let Some(Element::Schedule(sc)) = h.state().session.model.elements.get(id) else { panic!("schedule {id} is gone") };
    let formats: Vec<_> = sc.fields.iter().map(|f| f.format.as_ref().map(|f| (f.feet_inches, f.thousands, f.unit.as_deref()))).collect();
    assert_eq!(formats, [Some((Some(true), Some(true), Some("ft"))), Some((None, Some(true), None))]);
}
