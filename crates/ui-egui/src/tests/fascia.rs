//! Roof: Fascia in the 3D view: the eave's line under the cursor lights along the whole eave, no halftone; clicks add eaves to
//! the roof's fascia of that profile, which mitres at the corner, and a click on an eave that has it takes it off. In plan it
//! says where it works; it is offered under Roof in the Build panel.
use super::*;
use bimcraft_core::fascia::FasciaAt;

const ROOF: &str = r#"family {"name": "Cornice", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [100, -200]}, {"start": [100, -200], "end": [100, 0]}, {"start": [100, 0], "end": [0, 0]}]}
type {"category": "fascia", "name": "Cornice", "profile": "Cornice", "profile_type": "Small"}
roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30}"#;

fn the_roof(h: &Harness<BimApp>) -> (Id, bimcraft_core::model::Roof) {
    let id = ids(h, "roof")[0];
    match h.state().session.model.elements.get(id) {
        Some(bimcraft_core::model::Element::Roof(r)) => (id, r.clone()),
        _ => panic!("no roof"),
    }
}

/// Roof: Fascia, with the script's Cornice picked in the Type Selector (a new project's own 1x6 comes first).
fn cornice_tool(h: &mut Harness<BimApp>) {
    h.state_mut().types.insert("fascia", "Cornice".into());
    h.state_mut().set_tool(Tool::Fascia);
}

fn hover(h: &mut Harness<BimApp>, q: [f64; 3]) -> Pos2 {
    let at = h.state().screen3(q);
    for _ in 0..3 {
        h.hover_at(at);
        h.run();
    }
    at
}

#[test]
fn fascia_lights_the_eave_under_the_cursor_and_clicks_add_and_take_off_its_eaves() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    cornice_tool(&mut h);
    h.run();
    assert_eq!(h.state().fascia_type(), Some("Cornice".to_string()));
    let (id, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    // The south eave: its underside lights along the whole eave, from corner to corner.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    let (line, on, removing) = h.state().fascia_lit().expect("the eave lit");
    assert!(!removing && on == FasciaAt::Bottom);
    let mut xs = [line[0][0], line[1][0]];
    xs.sort_by(f64::total_cmp);
    assert_eq!((xs, line[0][1], line[0][2]), ([0.0, 8000.0], 0.0, z), "the whole eave, at the deck's underside");
    let undo = h.state().session.history().len();
    click_at(&mut h, at);
    assert_eq!(h.state().session.history().len(), undo + 1, "one command");
    assert_eq!(the_roof(&h).1.fascias.len(), 1);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![0]);
    // The east eave joins the same fascia, mitred at the corner.
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!((f.len(), f[0].edges.clone()), (1, vec![0, 1]));
    // Back on the south eave, which has it: a click takes it off.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(true), "it says it would take it off");
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![1]);
    let _ = id;
}

#[test]
fn restart_fascia_starts_a_new_fascia_and_later_clicks_go_on_with_it() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    cornice_tool(&mut h);
    h.run();
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    // As Revit's Restart Fascia, on the Placement panel: the click after it starts a fascia of its own.
    press(&mut h, "Restart Fascia");
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(false), "it adds");
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![0], vec![1]], "two fascias");
    // The click after that goes on with the new one, not the roof's first.
    let at = hover(&mut h, [4000.0, 6000.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![0], vec![1, 2]]);
    // An eave of the first, clicked, is taken off the fascia that has it.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(true));
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![1, 2]]);
}

#[test]
fn fascia_lights_the_roofs_top_or_bottom_edge_nearest_the_cursor_and_hangs_from_it() {
    // As Revit: a roof's eave has two edges to pick, its underside and its top; the one nearest the cursor lights.
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    cornice_tool(&mut h);
    h.run();
    let (_, r) = the_roof(&h);
    let m = h.state().session.model.clone();
    let z = m.roof_eave_height(&r);
    let up = m.types.roof.get(&r.type_name).map_or(0.0, |t| t.thickness) / 30f64.to_radians().cos();
    for (k, on) in [(0.0, FasciaAt::Bottom), (1.0, FasciaAt::Top)] {
        let at = hover(&mut h, [4000.0, 0.0, z + k * up]);
        let (line, lit, _) = h.state().fascia_lit().expect("an edge lit");
        assert_eq!(lit, on, "{k}");
        assert!((line[0][2] - z - k * up).abs() < 1e-6, "{k}: {line:?}");
        if on == FasciaAt::Top {
            click_at(&mut h, at);
            let f = the_roof(&h).1.fascias;
            assert_eq!(f.iter().map(|f| f.at).collect::<Vec<_>>(), vec![FasciaAt::Top], "hung from the top edge");
        }
    }
}

#[test]
fn fascias_clicked_on_neighbouring_eaves_of_a_thick_roof_meet_at_the_corner() {
    // A roof thick enough that its two lines are well apart on screen: a click near the next eave's other line went to it, a
    // second fascia at another height that missed the first at the corner.
    let thick = r#"type {"category": "roof", "name": "Thick", "layers": [{"function": "structure", "thickness": 250, "material": "Wood"}]}
modify {"id": ROOF_ID, "type": "Thick"}"#;
    let mut h = app(ROOF);
    let (id, _) = the_roof(&h);
    for line in thick.replace("ROOF_ID", &id.to_string()).lines() {
        let (cmd, params) = line.split_once(' ').unwrap();
        h.state_mut().run(cmd, serde_json::from_str(params).unwrap()).unwrap_or_else(|| panic!("{line}"));
    }
    press(&mut h, "Default 3D View");
    cornice_tool(&mut h);
    h.run();
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    let top = z + 250.0 / 30f64.to_radians().cos();
    let at = hover(&mut h, [4000.0, 0.0, top]);
    click_at(&mut h, at);
    let (low, high) = (h.state().screen3([8000.0, 3000.0, z]), h.state().screen3([8000.0, 3000.0, top]));
    assert!(low.y - high.y > 14.0 && low.y - high.y < 30.0, "{low:?} {high:?}");
    let at = low - vec2(0.0, 6.0);
    h.hover_at(at);
    h.run();
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| (f.at, f.edges.clone())).collect::<Vec<_>>(), vec![(FasciaAt::Top, vec![0, 1])]);
}

#[test]
fn fascia_places_the_type_the_type_selector_picks_and_edit_type_sets_its_profile_and_material() {
    // As Revit: the fascia type holds the profile and the material; the Type Selector picks it, and the Options Bar has no
    // profile of its own.
    let script = format!(
        "{ROOF}\n{}",
        r#"family {"name": "Board", "category": "profile", "types": {"1x8": {}}, "profile": [{"start": [0, 0], "end": [0, -184]}, {"start": [0, -184], "end": [19, -184]}, {"start": [19, -184], "end": [19, 0]}, {"start": [19, 0], "end": [0, 0]}]}
type {"category": "fascia", "name": "Board 1x8", "profile": "Board", "profile_type": "1x8"}"#
    );
    let mut h = app(&script);
    press(&mut h, "Default 3D View");
    cornice_tool(&mut h);
    h.run();
    assert!(h.query_by_label("Profile:").is_none(), "no Profile on the Options Bar");
    press(&mut h, "Type Selector");
    press(&mut h, "Board 1x8");
    assert_eq!(h.state().fascia_type(), Some("Board 1x8".to_string()));
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].type_name, "Board 1x8");
    // Edit Type: its Profile and Material, as Revit's Fascia Type Properties.
    press(&mut h, "Edit Type");
    assert!(h.query_by_label("Profile").is_some() && h.query_by_label("Material").is_some(), "the type's Profile and Material");
    let d = h.state_mut().type_dialog.as_mut().expect("Type Properties");
    d.fascia_profile = Some(Some(bimcraft_core::family::profile::Choice::new("Cornice", "Small")));
    press(&mut h, "OK");
    let t = &h.state().session.model.types.fascia["Board 1x8"];
    assert_eq!((t.profile.as_str(), t.profile_type.as_str()), ("Cornice", "Small"), "{}", h.state().status.text);
}

#[test]
fn fascia_is_listed_under_roof_and_says_where_it_works_in_plan() {
    let mut h = bimcraft(ROOF);
    press(&mut h, "Roof: Fascia");
    assert_eq!(h.state().tool, Tool::Fascia);
    click(&mut h, P2(4000.0, 0.0));
    assert!(h.state().status.text.contains("3D"), "{}", h.state().status.text);
    assert!(the_roof(&h).1.fascias.is_empty());
}

/// Roof on the Architecture tab, its name clicked: its drop-down open.
fn open_roof_drop_down(h: &mut Harness<BimApp>) {
    press(h, "Architecture");
    let roof = h.get_all_by_label("Roof").map(|n| n.rect()).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    click_at(h, egui::pos2(roof.center().x, roof.bottom() - 4.0));
}

#[test]
fn roofs_drop_down_lists_the_roofs_kinds_then_what_hangs_on_their_eaves_as_revits() {
    // As Revit's Roof drop-down: Roof by Footprint, Roof by Extrusion, Roof by Face; a rule; then Roof: Fascia (Soffit
    // before it and Gutter after it where those tools are built). Wide, so Roof stands on the ribbon.
    let mut h = wide(ROOF);
    open_roof_drop_down(&mut h);
    let rows = ["Roof by Footprint", "Roof by Extrusion", "Roof by Face", "Roof: Fascia", "Roof: Gutter"];
    let tops: Vec<f32> = rows
        .iter()
        .map(|l| h.get_all_by_label(l).map(|n| n.rect().top()).max_by(f32::total_cmp).unwrap_or_else(|| panic!("{l}")))
        .collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "in Revit's order: {tops:?}");
    press(&mut h, "Roof: Fascia");
    assert_eq!(h.state().tool, Tool::Fascia);
    // Roof by Face makes a roof on the selected masses, as the Massing tab's.
    open_roof_drop_down(&mut h);
    press(&mut h, "Roof by Face");
    assert!(h.state().status.text.contains("mass"), "{}", h.state().status.text);
}

/// Screenshots of Roof: Fascia for a look (not a check), in Rev and BIMCraft, light and dark and Dark UI with a Light Canvas:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui fascia_shots -- --ignored`.
#[test]
#[ignore]
fn fascia_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script = r#"wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000],[0,0]], "height": 3000}
family {"name": "Cornice", "category": "profile", "types": {"Classical": {}}, "profile": [{"start": [40, 0], "end": [40, -50]}, {"start": [40, -50], "end": [25, -80]}, {"start": [25, -80], "end": [25, -220]}, {"start": [25, -220], "end": [-250, -220]}, {"start": [-250, -220], "end": [-250, -200]}, {"start": [-250, -200], "end": [-20, -200]}, {"start": [-20, -200], "end": [-20, 0]}, {"start": [-20, 0], "end": [40, 0]}]}
type {"category": "fascia", "name": "Cornice", "profile": "Cornice", "profile_type": "Classical"}
roof {"boundary": [[-600, -600], [8600, -600], [8600, 6600], [-600, 6600]], "slope": 35}"#;
    let looks = [
        ("rev-light", Profile::Rev, false, false),
        ("rev-dark", Profile::Rev, true, false),
        ("bimcraft-dark", Profile::BimCraft, true, false),
        ("bimcraft-dark-light-canvas", Profile::BimCraft, true, true),
        ("bimcraft-light", Profile::BimCraft, false, false),
    ];
    for (name, profile, dark, light_canvas) in looks {
        let mut h = super::software::drawn(script, profile, dark, light_canvas);
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        cornice_tool(&mut h);
        h.run();
        let (_, r) = the_roof(&h);
        let z = h.state().session.model.roof_eave_height(&r);
        for q in [[4000.0, -600.0, z], [8600.0, 3000.0, z]] {
            let at = hover(&mut h, q);
            click_at(&mut h, at);
        }
        hover(&mut h, [-600.0, 3000.0, z]);
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("fascia-{name}.png")));
        // Close up at the south-east corner, a little from below: the two eaves' fascias mitred under the deck.
        if let Some(cam) = h.state().orbit.camera {
            h.state_mut().orbit.camera =
                Some(bimcraft_core::view3d::Camera { target: [8600.0, -600.0, z - 150.0], scale: cam.scale * 5.0, elevation: 12.0, ..cam });
        }
        hover(&mut h, [8600.0, 3000.0, z]);
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("fascia-corner-{name}.png")));
        // The south fascia picked in Modify, wide enough for the whole tab: Modify | Fascias, its Properties.
        let id = the_roof(&h).0;
        h.set_size(vec2(1600.0, 900.0));
        h.state_mut().set_tool(Tool::Modify);
        press(&mut h, "Default 3D View");
        for _ in 0..4 {
            h.run();
        }
        let q = on_fascia(&h, id, 0);
        let at = hover(&mut h, q);
        click_at(&mut h, at);
        hover(&mut h, [4000.0, 3000.0, z + 3000.0]);
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("fascia-selected-{name}.png")));
        // Where the tool is found: Roof's drop-down on the ribbon (Rev), or the Build list (BIMCraft's palette).
        let mut h = super::software::drawn(script, profile, dark, light_canvas);
        h.set_size(vec2(1600.0, 900.0));
        h.run();
        if profile == Profile::Rev {
            open_roof_drop_down(&mut h);
        } else {
            press(&mut h, "Architecture");
        }
        let shot = h.render().unwrap();
        let _ = shot.save(std::path::Path::new(&folder).join(format!("fascia-finding-it-{name}.png")));
    }
}

/// A point on the outer face of roof `id`'s fascia `n`: the middle of its southernmost triangle, the face the default 3D view
/// looks at on the south eave.
fn on_fascia(h: &Harness<BimApp>, id: Id, n: usize) -> [f64; 3] {
    let m = &h.state().session.model;
    let (_, r) = the_roof(h);
    let tris = bimcraft_core::fascia::preview(m, id, &r.fascias[n]);
    let mid = |t: &[[f64; 3]; 3]| [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
    tris.iter().map(mid).min_by(|a, b| a[1].total_cmp(&b[1])).expect("its triangles")
}

#[test]
fn a_fascia_picked_is_lit_alone_not_its_whole_roof() {
    // As a wall sweep picked: the fascia is what's lit in the 3D view, and its roof takes neither the selection's tint nor
    // the hover's; the roof picked by its slope is lit as ever.
    let mut h = wide(ROOF);
    let (id, _) = the_roof(&h);
    let r = h.state_mut().session.execute("fascia", &json!({"roof": id, "edges": [0], "type": "Cornice"}));
    assert!(r.is_ok(), "{r:?}");
    press(&mut h, "Default 3D View");
    let q = on_fascia(&h, id, 0);
    let at = hover(&mut h, q);
    click_at(&mut h, at);
    assert_eq!(h.state().fascia_selected(), Some((id, 0)));
    assert!(!h.state().lit_in_3d().contains(&id), "the roof isn't lit");
    assert_eq!(h.state().fascia_lit_alone(), Some((id, 0)), "the fascia is");
    // Add/Remove Segments keeps it so.
    press(&mut h, "Add/Remove Segments");
    assert!(!h.state().lit_in_3d().contains(&id));
    assert_eq!(h.state().fascia_lit_alone(), Some((id, 0)));
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().fascia_selected(), None);
    h.state_mut().selection = vec![id];
    h.run();
    assert!(h.state().lit_in_3d().contains(&id), "the roof itself picked is lit");
}

#[test]
fn a_click_on_a_fascia_selects_it_with_its_properties_flips_and_add_remove_segments() {
    // As Revit's Modify | Fascias: the fascia picked, not its roof; its Properties its type's and its own; Delete takes it alone.
    // Wide, so the Modify tab's panels stand on the ribbon rather than folding into lists.
    let mut h = wide(ROOF);
    let (id, _) = the_roof(&h);
    let r = h.state_mut().session.execute("fascia", &json!({"roof": id, "edges": [0], "type": "Cornice"}));
    assert!(r.is_ok(), "{r:?}");
    press(&mut h, "Default 3D View");
    let q = on_fascia(&h, id, 0);
    let at = hover(&mut h, q);
    click_at(&mut h, at);
    assert_eq!(h.state().selection, vec![id]);
    assert_eq!(h.state().fascia_selected(), Some((id, 0)), "the fascia, not only the roof");
    assert_eq!(h.state().context().as_deref(), Some("Modify | Fascias"));
    for label in ["Add/Remove Segments", "Flip About Horizontal Axis", "Flip About Vertical Axis", "Vertical Profile Offset", "Length"] {
        assert!(h.query_by_label(label).is_some(), "{label}");
    }
    // Its rows stand under group headers, as a wall sweep's and a soffit's do.
    for group in ["Constraints", "Dimensions", "Identity Data"] {
        assert!(h.query_by_label(group).is_some(), "{group}");
    }
    // Its Length printed with its unit, as a soffit's rows are.
    let m = &h.state().session.model;
    let length = m.units.with_unit(bimcraft_core::fascia::length(m, id, 0));
    assert!(length.ends_with("mm") || length.contains('\'') || length.contains('"'), "{length}");
    assert!(h.query_by_label(&length).is_some(), "{length}");
    // None of its roof's tools or Properties: Modify | Fascias is the fascia's.
    for label in ["No Slope", "Defines Slope", "Edit Boundary", "Edit roof pitches"] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
    press(&mut h, "Flip About Vertical Axis");
    assert!(the_roof(&h).1.fascias[0].flip);
    press(&mut h, "Flip About Horizontal Axis");
    assert!(the_roof(&h).1.fascias[0].upside_down);
    // Add/Remove Segments: an eave of the roof clicked joins the fascia; Esc ends with the fascia still selected.
    press(&mut h, "Add/Remove Segments");
    assert!(matches!(h.state().tool, Tool::FasciaSegments { roof, fascia: 0 } if roof == id));
    let z = h.state().session.model.roof_eave_height(&the_roof(&h).1);
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(false), "it adds");
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![0, 1]);
    let at = hover(&mut h, [4000.0, 0.0, z]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(true), "it takes it off");
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].edges, vec![1]);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(h.state().fascia_selected(), Some((id, 0)));
    // Delete: the fascia goes, and the roof stays.
    key(&mut h, Key::Delete);
    assert!(the_roof(&h).1.fascias.is_empty());
    assert!(h.state().session.model.elements.get(id).is_some(), "the roof kept");
    // Nor does a second Delete take it: nothing is left selected.
    assert!(h.state().selection.is_empty());
    key(&mut h, Key::Delete);
    assert!(h.state().session.model.elements.get(id).is_some(), "the roof still kept");
}

#[test]
fn a_fascia_under_the_pointer_is_what_lights_and_tab_goes_on_to_its_roof() {
    let mut h = wide(ROOF);
    let (id, _) = the_roof(&h);
    let r = h.state_mut().session.execute("fascia", &json!({"roof": id, "edges": [0], "type": "Cornice"}));
    assert!(r.is_ok(), "{r:?}");
    press(&mut h, "Default 3D View");
    let q = on_fascia(&h, id, 0);
    let at = hover(&mut h, q);
    assert_eq!(h.state().sweep_hot(), Some((id, 0)), "the fascia, not its roof");
    // On the roof's slope nothing of it lights but the roof.
    let z = h.state().session.model.roof_eave_height(&the_roof(&h).1);
    hover(&mut h, [4000.0, 1500.0, z + 1500.0 * 30f64.to_radians().tan() + 300.0]);
    assert_eq!(h.state().sweep_hot(), None);
    // Tab goes on to the roof, and a click there takes the roof.
    hover(&mut h, q);
    key(&mut h, Key::Tab);
    assert_eq!(h.state().sweep_hot(), None, "Tab goes on to the roof");
    click_at(&mut h, at);
    assert_eq!((h.state().selection.clone(), h.state().fascia_selected()), (vec![id], None), "the roof itself");
}

/// `script`'s project as one from before the starter fascias: no fascia type, and none of the profiles in `script` but its own.
fn with_no_fascia_type(h: &mut Harness<BimApp>) {
    let s = &mut h.state_mut().session;
    let mut m = (*s.model).clone();
    let board = m.types.fascia["1x6"].profile.clone();
    m.types.fascia.clear();
    m.families.remove(&board);
    m.sync_library();
    s.reset(m, None);
    h.run();
}

const HOUSE: &str = r#"roof {"boundary": [[0, 0], [8000, 0], [8000, 6000], [0, 6000]], "slope": 30}"#;
const PROFILE: &str = r#"family {"name": "Cornice", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [0, -200]}, {"start": [0, -200], "end": [100, -200]}, {"start": [100, -200], "end": [100, 0]}, {"start": [100, 0], "end": [0, 0]}]}"#;

/// The middle of the south eave, under the cursor.
fn south_eave(h: &mut Harness<BimApp>) -> Pos2 {
    let z = h.state().session.model.roof_eave_height(&the_roof(h).1);
    hover(h, [4000.0, 0.0, z])
}

#[test]
fn a_new_project_places_a_fascia_at_once() {
    for mut h in [app(HOUSE), bimcraft(HOUSE)] {
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        h.state_mut().set_tool(Tool::Fascia);
        h.run();
        assert_eq!(h.state().status.text, "");
        assert!(h.query_by_label("Add 1x6 and 1x8").is_none(), "nothing to add");
        let at = south_eave(&mut h);
        click_at(&mut h, at);
        assert_eq!(the_roof(&h).1.fascias[0].type_name, "1x6", "{}", h.state().status.text);
    }
}

#[test]
fn fascia_with_no_type_says_so_as_it_starts_and_adds_the_boards_from_the_options_bar() {
    for mut h in [app(HOUSE), bimcraft(HOUSE)] {
        with_no_fascia_type(&mut h);
        h.state_mut().open_sheet(Sheet::View3D);
        h.run();
        h.state_mut().set_tool(Tool::Fascia);
        h.run();
        let status = &h.state().status;
        assert!(status.text.contains("no fascia type yet") && !status.error, "said as the tool starts: {}", status.text);
        // The eave lights under the cursor all the same, and a click says it again.
        let at = south_eave(&mut h);
        assert!(h.state().fascia_lit().is_some(), "the eave lights");
        click_at(&mut h, at);
        assert!(h.state().status.text.contains("Add 1x6 and 1x8"), "{}", h.state().status.text);
        assert!(the_roof(&h).1.fascias.is_empty());
        press(&mut h, "Add 1x6 and 1x8");
        assert_eq!(h.state().fascia_type().as_deref(), Some("1x6"), "{}", h.state().status.text);
        assert!(h.query_by_label("Add 1x6 and 1x8").is_none(), "gone once it is done");
        let at = south_eave(&mut h);
        click_at(&mut h, at);
        assert_eq!(the_roof(&h).1.fascias[0].type_name, "1x6", "{}", h.state().status.text);
    }
}

#[test]
fn picking_a_loaded_profile_in_the_type_selector_makes_its_fascia_type() {
    let mut h = app(&format!("{PROFILE}\n{HOUSE}"));
    with_no_fascia_type(&mut h);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    press(&mut h, "Type Selector");
    press(&mut h, "Cornice : Small");
    assert_eq!(h.state().fascia_type().as_deref(), Some("Cornice : Small"), "{}", h.state().status.text);
    let t = &h.state().session.model.types.fascia["Cornice : Small"];
    assert_eq!((t.profile.as_str(), t.profile_type.as_str()), ("Cornice", "Small"));
    let at = south_eave(&mut h);
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].type_name, "Cornice : Small", "{}", h.state().status.text);
    // Carried by a type now, it is offered as one no more.
    assert!(h.state().fascia_profiles().is_empty());
}

#[test]
fn with_a_profile_loaded_and_no_fascia_type_the_first_click_makes_the_type() {
    let mut h = app(&format!("{PROFILE}\n{HOUSE}"));
    with_no_fascia_type(&mut h);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    assert!(h.state().status.text.contains("Cornice : Small"), "says of what: {}", h.state().status.text);
    let steps = h.state().session.history().len();
    let at = south_eave(&mut h);
    click_at(&mut h, at);
    assert_eq!(the_roof(&h).1.fascias[0].type_name, "Cornice : Small", "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), steps + 1, "one step to undo");
    // The next click goes on with it, round the corner.
    let z = h.state().session.model.roof_eave_height(&the_roof(&h).1);
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!((f.len(), f[0].edges.len()), (1, 2), "{}", h.state().status.text);
}

#[test]
fn edit_type_with_no_fascia_type_makes_one_and_opens_it() {
    // Of the project's own profile where it has one, else the starter boards; Duplicate then makes another.
    for (script, name) in [(format!("{PROFILE}\n{HOUSE}"), "Cornice : Small"), (HOUSE.to_string(), "1x6")] {
        let mut h = app(&script);
        with_no_fascia_type(&mut h);
        press(&mut h, "Default 3D View");
        h.state_mut().set_tool(Tool::Fascia);
        h.run();
        press(&mut h, "Edit Type");
        assert!(h.state().type_dialog.is_some(), "Type Properties: {}", h.state().status.text);
        assert_eq!(h.state().fascia_type().as_deref(), Some(name));
        press(&mut h, "Duplicate…");
        press(&mut h, "Create");
        press(&mut h, "OK");
        assert_eq!(h.state().session.model.types.fascia.len(), if name == "1x6" { 3 } else { 2 }, "{}", h.state().status.text);
    }
}

#[test]
fn a_placed_fascia_takes_a_loaded_profile_in_one_step() {
    let mut h = app(&format!("{PROFILE}\n{HOUSE}"));
    press(&mut h, "Default 3D View");
    let id = the_roof(&h).0;
    h.state_mut().run("fascia", json!({"roof": id, "type": "1x6"}));
    h.state_mut().selection = vec![id];
    h.state_mut().fascia_sel = Some((id, 0));
    h.run();
    let steps = h.state().session.history().len();
    h.get_all_by_label("Type").last().expect("the fascia's type").click();
    h.run();
    press(&mut h, "Cornice : Small");
    assert_eq!(the_roof(&h).1.fascias[0].type_name, "Cornice : Small", "{}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), steps + 1, "one step to undo");
}

/// Screenshots of Roof: Fascia in a project with no fascia type, for a look (not a check).
#[test]
#[ignore]
fn fascia_no_type_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let script =
        format!("{}\n{PROFILE}\n{HOUSE}", r#"wall {"points": [[600,600],[7400,600],[7400,5400],[600,5400],[600,600]], "height": 3000}"#);
    for (name, profile, dark) in [("rev-light", Profile::Rev, false), ("bimcraft-dark", Profile::BimCraft, true)] {
        let mut h = super::software::drawn(&script, profile, dark, false);
        with_no_fascia_type(&mut h);
        h.state_mut().open_sheet(Sheet::View3D);
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().set_tool(Tool::Fascia);
        south_eave(&mut h);
        let shoot = |h: &mut Harness<BimApp>, what: &str| {
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("fascia-no-type-{what}-{name}.png")));
        };
        shoot(&mut h, "start");
        press(&mut h, "Type Selector");
        shoot(&mut h, "profiles");
        h.key_press(Key::Escape);
        h.run();
        h.state_mut().set_tool(Tool::Fascia);
        h.run();
        press(&mut h, "Add 1x6 and 1x8");
        let at = south_eave(&mut h);
        click_at(&mut h, at);
        shoot(&mut h, "placed");
    }
}

#[test]
fn a_click_on_a_gables_edge_runs_a_board_up_both_slopes_and_the_ribbon_and_properties_cut_its_foot() {
    let mut h = app(ROOF);
    // Room for End Cut, which folds to its list before the other panels of a full tab.
    h.set_size(vec2(2200.0, 900.0));
    h.run();
    let (id, _) = the_roof(&h);
    h.state_mut().run("modify", serde_json::json!({"id": id, "gables": [1, 3]})).expect("a gable at each end");
    press(&mut h, "Default 3D View");
    cornice_tool(&mut h);
    h.run();
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    // The south eave, then the east gable, pointed at half way up its south slope: both slopes light.
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    let at = hover(&mut h, [8000.0, 1500.0, z + 1500.0 * 30f64.to_radians().tan()]);
    assert_eq!(h.state().fascia_lit().map(|g| (g.1, g.2)), Some((FasciaAt::Bottom, false)));
    assert_eq!(h.state().fascia_lit_stretches(), 2, "the whole edge, up one slope and down the other");
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![0, 1]], "one fascia, eave and gable");
    hover(&mut h, [8000.0, 4500.0, z + 1500.0 * 30f64.to_radians().tan()]);
    assert_eq!(h.state().fascia_lit().map(|g| g.2), Some(true), "on its other slope, the same edge: a click takes it off");
    // Picked in Modify, it has an End Cut, on the ribbon and in Properties, with the level one's height.
    press(&mut h, "Modify");
    let at = hover(&mut h, [8060.0, 1500.0, z - 100.0 + 1500.0 * 30f64.to_radians().tan()]);
    click_at(&mut h, at);
    h.run();
    assert_eq!(h.state().fascia_selected(), Some((id, 0)));
    assert!(h.query_all_by_label("End Cut Offset").next().is_none());
    let cut = |h: &Harness<BimApp>| the_roof(h).1.fascias[0].rake_cut;
    press(&mut h, "Horizontal");
    assert_eq!(cut(&h), bimcraft_core::fascia::RakeCut::Horizontal);
    h.run();
    assert!(h.query_all_by_label("End Cut Offset").next().is_some());
    // In a window too narrow for all three, the panel's name says which one is on.
    h.set_size(vec2(1280.0, 900.0));
    h.run();
    h.run();
    assert!(h.query_all_by_label("End Cut: Horizontal ▾").next().is_some());
    h.set_size(vec2(2200.0, 900.0));
    h.run();
    h.run();
    assert!(h.query_all_by_label("End Cut: Horizontal ▾").next().is_none());
    press(&mut h, "Perpendicular");
    assert_eq!(cut(&h), bimcraft_core::fascia::RakeCut::Perpendicular);
    press(&mut h, "Horizontal");
    // Off the gable, it has none: the ribbon's buttons stay in their place, greyed.
    h.state_mut().run("fascia_modify", serde_json::json!({"roof": id, "fascia": 0, "edges": [0]})).unwrap();
    h.run();
    assert!(h.query_all_by_label("End Cut Offset").next().is_none());
    assert!(named_node(&h, "Horizontal").accesskit_node().is_disabled());
}

/// A half dormer: the south eave broken from x 3000 to 5000, back to a wall behind it. Edges 0 and 4 the eave, 1 and 3 the
/// short edges back.
fn half_dormer(h: &mut Harness<BimApp>) -> (Id, f64) {
    let (id, _) = the_roof(h);
    h.state_mut().run("delete", serde_json::json!({"ids": [id]})).expect("the plain roof gone");
    let p = serde_json::json!({"boundary": [[0, 0], [3000, 0], [3000, 1000], [5000, 1000], [5000, 0], [8000, 0], [8000, 6000], [0, 6000]],
        "slope": 30, "gables": [1, 2, 3, 5, 7], "offset": 2500});
    h.state_mut().run("roof", p).expect("a roof with a notch in its eave");
    h.state_mut().run("wall", serde_json::json!({"points": [[2000, 1200], [6000, 1200]], "height": 9000})).expect("its wall");
    let (id, r) = the_roof(h);
    (id, h.state().session.model.roof_eave_height(&r))
}

#[test]
fn level_return_takes_the_fascia_round_a_half_dormers_corner_to_the_wall_in_any_order() {
    use bimcraft_core::fascia::GableRun;
    let mut h = app(ROOF);
    let (id, z) = half_dormer(&mut h);
    press(&mut h, "Default 3D View");
    cornice_tool(&mut h);
    h.run();
    // The short edge first, then the eave it turns from.
    h.state_mut().fascia_gable = GableRun::Return;
    h.run();
    assert!(h.query_all_by_label("Along a gable:").next().is_some());
    let edge = [3000.0, 300.0, z + 300.0 * 30f64.to_radians().tan()];
    let at = hover(&mut h, edge);
    let (line, _, removing) = h.state().fascia_lit().expect("the return lights");
    assert!(!removing && line.iter().all(|p| (p[2] - z).abs() < 1e-6), "level at the eave's height: {line:?}");
    assert!(line.iter().any(|p| p[1] > 1000.0), "on to the wall: {line:?}");
    click_at(&mut h, at);
    let at = hover(&mut h, [1500.0, 0.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.len(), 1, "one fascia: {f:?}");
    let mut edges = f[0].edges.clone();
    edges.sort_unstable();
    assert_eq!((edges, f[0].gable), (vec![0, 1], GableRun::Return));
    // Following the roof now, a click on that edge says where the way it goes is changed, and changes nothing.
    h.state_mut().fascia_gable = GableRun::Roof;
    let at = hover(&mut h, edge);
    click_at(&mut h, at);
    assert!(h.state().status.error && h.state().status.text.contains("Along a Gable"), "{}", h.state().status.text);
    assert_eq!(the_roof(&h).1.fascias[0].edges.len(), 2);
    // In Properties: its way and its length, to the wall until one is typed.
    press(&mut h, "Modify");
    h.state_mut().select_fascia(id, 0);
    h.run();
    assert!(h.query_all_by_label("Along a Gable").next().is_some());
    let field = |h: &Harness<BimApp>| h.get_by_role_and_label(Role::TextInput, "Return Length").value();
    assert_eq!(field(&h).unwrap_or_default(), "", "blank: its hint says to the wall");
    h.state_mut().run("fascia_modify", serde_json::json!({"roof": id, "fascia": 0, "return_length": 600})).unwrap();
    h.run();
    assert!(field(&h).is_some_and(|v| v.contains("600")));
    h.state_mut().run("fascia_modify", serde_json::json!({"roof": id, "fascia": 0, "gable": "roof"})).unwrap();
    h.run();
    assert!(h.query_all_by_label("Return Length").next().is_none(), "only a level return has it");
}

/// Pictures of End Cut for looking at, in both looks and layouts: a board on a gable, one on an eave (greyed) and a narrow
/// window. `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui fascia_end_cut_shots -- --ignored`.
#[test]
#[ignore]
fn fascia_end_cut_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let looks = [
        ("rev-light", Profile::Rev, false, 1920.0, 1),
        ("rev-dark", Profile::Rev, true, 1920.0, 1),
        ("rev-eave", Profile::Rev, false, 1920.0, 0),
        ("rev-1280", Profile::Rev, false, 1280.0, 1),
        ("bimcraft-light", Profile::BimCraft, false, 1920.0, 1),
        ("bimcraft-dark", Profile::BimCraft, true, 1920.0, 1),
    ];
    for (name, profile, dark, width, edge) in looks {
        let mut h = super::software::drawn(ROOF, profile, dark, false);
        h.set_size(vec2(width, 900.0));
        let (id, _) = the_roof(&h);
        h.state_mut().run("modify", serde_json::json!({"id": id, "gables": [1, 3]})).expect("a gable at each end");
        h.state_mut().run("fascia", serde_json::json!({"roof": id, "edges": [edge], "type": "Cornice"})).expect("a fascia");
        h.state_mut().open_sheet(Sheet::View3D);
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().selection = vec![id];
        h.state_mut().fascia_sel = Some((id, 0));
        h.run();
        if matches!(profile, Profile::Rev) {
            press(&mut h, "Modify | Fascias");
        }
        for _ in 0..3 {
            h.run();
        }
        let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("end-cut-{name}.png")));
    }
}

/// Pictures of the level return for looking at: the Options Bar's choice with the return lit over a half dormer's short edge, and
/// the fascia placed with its Properties. `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui fascia_level_return_shots -- --ignored`.
#[test]
#[ignore]
fn fascia_level_return_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    let looks = [("rev-light", Profile::Rev, false), ("rev-dark", Profile::Rev, true), ("bimcraft-light", Profile::BimCraft, false)];
    for (name, profile, dark) in looks {
        let mut h = super::software::drawn(ROOF, profile, dark, false);
        h.set_size(vec2(1920.0, 900.0));
        let (id, z) = half_dormer(&mut h);
        h.state_mut().open_sheet(Sheet::View3D);
        for _ in 0..4 {
            h.run();
        }
        h.state_mut().set_tool(Tool::Fascia);
        h.state_mut().types.insert("fascia", "Cornice".into());
        h.state_mut().fascia_gable = bimcraft_core::fascia::GableRun::Return;
        h.run();
        let at = hover(&mut h, [1500.0, 0.0, z]);
        click_at(&mut h, at);
        let at = hover(&mut h, [3000.0, 300.0, z + 300.0 * 30f64.to_radians().tan()]);
        h.run();
        let shot = |h: &mut Harness<BimApp>, what: &str| {
            let _ = h.render().unwrap().save(std::path::Path::new(&folder).join(format!("level-return-{what}-{name}.png")));
        };
        shot(&mut h, "lit");
        click_at(&mut h, at);
        press(&mut h, "Modify");
        h.state_mut().select_fascia(id, 0);
        for _ in 0..4 {
            h.run();
        }
        shot(&mut h, "placed");
    }
}

/// A pixel of the 3D view with nothing of the model under it: just inside the view's left edge, half way down.
fn sky(h: &Harness<BimApp>) -> Pos2 {
    h.state().view_rect.left_center() + egui::vec2(12.0, 0.0)
}

#[test]
fn a_click_on_white_space_finishes_place_fascia_and_goes_back_to_modify_as_revits() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    let undo = h.state().session.history().len();
    let empty = sky(&h);
    for _ in 0..3 {
        h.hover_at(empty);
        h.run();
    }
    assert!(h.state().fascia_lit().is_none(), "nothing lit over white space");
    click_at(&mut h, empty);
    assert_eq!(h.state().tool, Tool::Modify, "the tool is finished");
    assert!(h.state().status.text.is_empty(), "with no error: {:?}", h.state().status.text);
    assert_eq!(h.state().session.history().len(), undo, "and nothing changed");
}

#[test]
fn the_first_esc_ends_the_fascia_and_keeps_the_tool_the_second_goes_back_to_modify() {
    let mut h = app(ROOF);
    press(&mut h, "Default 3D View");
    h.state_mut().set_tool(Tool::Fascia);
    h.run();
    let (_, r) = the_roof(&h);
    let z = h.state().session.model.roof_eave_height(&r);
    let at = hover(&mut h, [4000.0, 0.0, z]);
    click_at(&mut h, at);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Fascia, "the tool stays on");
    // The next eave starts a fascia of its own, as after Restart Fascia.
    let at = hover(&mut h, [8000.0, 3000.0, z]);
    click_at(&mut h, at);
    let f = the_roof(&h).1.fascias;
    assert_eq!(f.iter().map(|f| f.edges.clone()).collect::<Vec<_>>(), vec![vec![0], vec![1]], "two fascias");
    key(&mut h, Key::Escape);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().tool, Tool::Modify);
}
