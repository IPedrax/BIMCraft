//! Type Properties, one look for every kind of type: Family and Type with Duplicate and Rename, the parameters in a table
//! under the bars of their groups, OK, Cancel and Apply; the same size for a wall's type, a family's, a text type and a filled
//! region type.

use super::*;

const CHAIR: &str = r#"family {"name": "Chair", "category": "furniture", "parameters": [{"name": "Seat", "kind": "length", "value": 450}], "types": {"Small": {}, "Large": {}}, "forms": [{"plane": "xy", "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "to": 450}]}
component {"family": "Chair", "type": "Small", "at": [2000, 2000]}
text {"text": "Note", "at": [5000, 3000]}
filled_region {"sketch": [[[1000,4000],[2000,4000]],[[2000,4000],[2000,5000]],[[2000,5000],[1000,4000]]]}"#;

/// The dialog `id` is open, where on the screen.
fn area(h: &Harness<BimApp>, id: &str) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique(id))).unwrap_or_else(|| panic!("{id} is not open"))
}

#[test]
fn every_kind_of_type_opens_in_one_dialog_of_one_size_with_family_type_duplicate_and_rename() {
    let mut h = app(&format!("{BOX}\n{CHAIR}"));
    let m = h.state().session.model.clone();
    let opened = [
        ("type-properties", "wall"),
        ("family-type-properties", "component"),
        ("text-type-properties", "text"),
        ("fill-patterns", "region"),
    ];
    let mut widths = Vec::new();
    for (id, category) in opened {
        let of = ids(&h, category)[0];
        h.state_mut().select_and_edit_type(of);
        h.run();
        for label in ["Type Properties", "Family:", "Type Parameters", "OK", "Cancel"] {
            assert!(h.query_by_label(label).is_some(), "{id}: no `{label}`");
        }
        for label in ["Duplicate…", "Rename…"] {
            assert!(h.query_by_role_and_label(Role::Button, label).is_some(), "{id}: no `{label}`");
        }
        widths.push(area(&h, id).width());
        h.key_press(Key::Escape);
        h.run();
        let s = h.state_mut();
        (s.type_dialog, s.family_dialog, s.text_type_dialog, s.fill_patterns_dialog) = (None, None, None, None);
        h.run();
    }
    // One width, but that a type of layers is wider by the drawing of them beside their table.
    let drawing = crate::typeprops::SECTION;
    assert!(
        (widths[0] - drawing - widths[1]).abs() <= 1.0 && widths[1..].iter().all(|w| (w - widths[1]).abs() <= 1.0),
        "one width: {widths:?}"
    );
    assert_eq!(h.state().session.model.to_json().unwrap(), m.to_json().unwrap(), "looking changes nothing");
}

#[test]
fn wall_type_fields_layer_and_actions_share_the_footer_edge_at_each_scale() {
    // Tall enough that the dialog, with its layers' strips and total, does not scroll at the largest scale.
    let mut h = app_wide_tall(BOX);
    let wall = ids(&h, "wall")[0];
    h.state_mut().select_and_edit_type(wall);
    for scale in [1.0, 1.25, 1.5] {
        h.set_pixels_per_point(scale);
        h.run();
        let dialog = area(&h, "type-properties");
        let rect = |role, name| {
            h.get_all_by_role_and_label(role, name)
                .map(|n| n.rect())
                .find(|r| dialog.contains(r.center()))
                .unwrap_or_else(|| panic!("{name} in {dialog:?}"))
        };
        let button = |name| rect(Role::Button, name);
        let edge = button("Apply").right();
        assert!((button("Rename…").right() - edge).abs() <= 1.0, "Rename… at {scale}, expected right edge {edge}");
        // A wall's rows are more than fit, so they end where their scroll bar starts: all of them at one edge.
        let rows = rect(Role::DisclosureTriangle, "Construction").right();
        assert!((0.0..=17.0).contains(&(edge - rows)), "rows to {rows}, the footer to {edge}, at {scale}");
        for (role, name) in [
            (Role::TextInput, "Width"),
            (Role::Button, "Edit Framing Type"),
            (Role::Button, "Insert Layer"),
            (Role::Button, "Delete"),
            (Role::TextInput, "Type Mark"),
        ] {
            let r = rect(role, name);
            assert!((r.right() - rows).abs() <= 1.0, "{name} at {scale}: {r:?}, expected right edge {rows}");
        }
        let same_row = |a: egui::Rect, b: egui::Rect| {
            assert!(
                a.right() < b.left() && (a.top() - b.top()).abs() <= 1.0 && (a.bottom() - b.bottom()).abs() <= 1.0,
                "{a:?} and {b:?} at {scale}"
            );
        };
        same_row(button("Duplicate…"), button("Rename…"));
        let function = rect(Role::ComboBox, "Function");
        let material = rect(Role::ComboBox, "Material");
        let thickness = rect(Role::TextInput, "Thickness");
        same_row(function, material);
        same_row(material, thickness);
        same_row(thickness, button("Delete"));
        assert!(button("Insert Layer").bottom() < function.top());
    }
}

#[test]
fn both_pattern_edit_buttons_fit_their_type_rows() {
    let mut h = app(CHAIR);
    let region = ids(&h, "region")[0];
    h.state_mut().select_and_edit_type(region);
    h.run();
    let edge = h.get_by_role_and_label(Role::Button, "Rename…").rect().right();
    for label in ["Foreground Pattern", "Background Pattern"] {
        let picker = h.get_by_role_and_label(Role::ComboBox, label).rect();
        let button = h.get_by_role_and_label(Role::Button, &format!("{label}: Edit Patterns")).rect();
        assert!((button.right() - edge).abs() <= 1.0, "{label} edit at {button:?}, expected right edge {edge}");
        assert!(picker.right() < button.left() && picker.y_range() == button.y_range(), "{picker:?} beside {button:?}");
    }
}

#[test]
fn rename_in_type_properties_renames_a_wall_type_and_a_family_type_and_what_is_of_them_follows() {
    let mut h = app(&format!("{BOX}\n{CHAIR}"));
    let wall = ids(&h, "wall")[0];
    h.state_mut().select_and_edit_type(wall);
    h.run();
    // The groups are bars that fold.
    assert!(h.query_by_role_and_label(Role::TextInput, "Width").is_some());
    h.get_by_label("Construction").click();
    h.run();
    assert!(h.query_by_role_and_label(Role::TextInput, "Width").is_none(), "folded");
    h.get_by_label("Construction").click();
    h.run();
    press(&mut h, "Rename…");
    type_into(&mut h, "New name", "Party Wall");
    key(&mut h, Key::Enter);
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    assert_eq!(field(&h, wall, "type"), json!("Party Wall"));
    // A family's type: the component follows.
    let chair = ids(&h, "component")[0];
    h.state_mut().select_and_edit_type(chair);
    h.run();
    assert!(h.query_all_by_label("Dimensions").next().is_some(), "a length is a dimension");
    press(&mut h, "Rename…");
    type_into(&mut h, "New name", "Child");
    press(&mut h, "Rename");
    press(&mut h, "OK");
    assert_eq!(field(&h, chair, "type"), json!("Child"));
    // A name another type has is said in the dialog, which stays open.
    h.state_mut().select_and_edit_type(chair);
    h.run();
    press(&mut h, "Rename…");
    type_into(&mut h, "New name", "Large");
    press(&mut h, "Rename");
    assert!(h.query_all_by_label_contains("already").next().is_some());
    assert!(h.state().family_dialog.is_some());
}

impl BimApp {
    pub(super) fn select_and_edit_type(&mut self, id: Id) {
        self.selection = vec![id];
        self.edit_type();
    }
}

#[test]
fn a_stair_type_shows_its_model_then_its_graphics_and_only_the_sizes_its_construction_uses() {
    let mut h = app(r#"stair {"start": [0, 0], "angle": 0, "type": "Monolithic 150mm"}"#);
    let of = ids(&h, "stair")[0];
    h.state_mut().select_and_edit_type(of);
    h.run();
    for label in ["Model", "Graphics", "Slab Thickness", "Walk Line Arrow", "Cut Mark", "Finish Edge Profile"] {
        assert!(h.query_by_label(label).is_some(), "no `{label}`");
    }
    // A monolithic stair has no stringers to size.
    assert!(h.query_by_label("Stringer Width").is_none());
    h.state_mut().type_dialog.as_mut().unwrap().set_construction("stringers");
    h.run();
    assert!(h.query_by_label("Stringer Width").is_some() && h.query_by_label("Slab Thickness").is_none());
    press(&mut h, "OK");
    let m = &h.state().session.model;
    assert_eq!(m.types.stair["Monolithic 150mm"].built(), bimcraft_core::model::Construction::Stringers);
}

#[test]
fn a_stair_type_has_a_list_for_each_side_and_its_return_once_one_is_open() {
    let mut h = app(
        r#"type {"category": "stair", "name": "Cut", "construction": "stringers", "tread_thickness": 30, "riser_thickness": 19, "nosing": 30, "stringer_width": 38, "stringer_depth": 286}
stair {"start": [0, 0], "angle": 0, "type": "Cut"}"#,
    );
    let of = ids(&h, "stair")[0];
    h.state_mut().select_and_edit_type(of);
    h.run();
    assert!(h.query_by_label("Tread Return").is_none(), "both sides closed");
    let row = h.get_by_role_and_label(Role::ComboBox, "Right Side");
    row.scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::ComboBox, "Right Side").click();
    h.run();
    h.get_by_label("Open (Cut to the Steps)").click();
    h.run();
    retype(&mut h, "Tread Return", 0, "32");
    retype(&mut h, "Cove Under Nosing", 0, "20");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let kind = &h.state().session.model.types.stair["Cut"];
    use bimcraft_core::model::StringerSide::{Closed, Open};
    assert_eq!((kind.left_stringer, kind.right_stringer, kind.nosing_return, kind.nosing_cove), (Closed, Open, 32.0, 20.0));
}

/// A stair type whose treads are steel pans between channel stringers, and a stair of it.
const PAN: &str = r#"type {"category": "stair", "name": "Pan", "construction": "stringers", "tread_thickness": 53, "pan": 3, "riser_thickness": 3, "nosing": 25, "stringer_width": 75, "stringer_depth": 300, "stringer_web": 8, "stringer_flange": 12}
stair {"start": [0, 0], "angle": 0, "type": "Pan"}"#;

#[test]
fn a_steel_pan_stair_type_shows_its_pan_and_channel_rows_and_none_a_pan_rules_out() {
    let mut h = app(PAN);
    let of = ids(&h, "stair")[0];
    h.state_mut().select_and_edit_type(of);
    h.run();
    for label in [
        "Pan Thickness",
        "Tread Thickness (Pan and Fill)",
        "Riser Plate Thickness",
        "Channel Web Thickness",
        "Channel Flange Thickness",
        "Fill Material",
    ] {
        assert!(h.query_by_label(label).is_some(), "no `{label}`");
    }
    for label in ["Left Side", "Right Side", "Cove Under Nosing", "Tread Return", "Riser Finish Thickness", "Finish Side Overhang"] {
        assert!(h.query_by_label(label).is_none(), "`{label}` is nothing a pan has");
    }
    assert!(h.query_by_label("Centre Stringer Width (Optional)").is_some(), "a pan stair may have a stringer down its middle");
    // A channel is a web and flanges: one without the other is said in the dialog, and nothing is changed.
    retype(&mut h, "Channel Flange Thickness", 0, "0");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_some(), "a web with no flange was let through");
    assert_eq!(h.state().session.model.types.stair["Pan"].stringer_flange, 12.0);
    retype(&mut h, "Channel Flange Thickness", 0, "12");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let kind = &h.state().session.model.types.stair["Pan"];
    assert_eq!((kind.pan, kind.stringer_web, kind.stringer_flange, kind.pans()), (3.0, 8.0, 12.0, true));
}

#[test]
fn choosing_steel_pan_closes_the_sides_and_takes_off_what_a_pan_cannot_have_and_stringers_takes_the_pan_off() {
    let mut h = app(
        r#"type {"category": "stair", "name": "Cut", "construction": "stringers", "tread_thickness": 30, "riser_thickness": 19, "nosing": 30, "stringer_width": 38, "stringer_depth": 286, "right_stringer": "open", "nosing_return": 32, "nosing_cove": 20, "riser_cover": 6, "tread_cover": 6}
stair {"start": [0, 0], "angle": 0, "type": "Cut"}"#,
    );
    let of = ids(&h, "stair")[0];
    h.state_mut().select_and_edit_type(of);
    h.run();
    // Plain stringers may be channels too, and have no pan to size.
    assert!(h.query_by_label("Channel Web Thickness").is_some() && h.query_by_label("Pan Thickness").is_none());
    h.state_mut().type_dialog.as_mut().unwrap().set_construction("pan");
    h.run();
    // A pan new to the type starts with a sheet, never at 0.
    assert!(h.query_by_label("Pan Thickness").is_some());
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let kind = h.state().session.model.types.stair["Cut"].clone();
    use bimcraft_core::model::StringerSide::Closed;
    assert!(kind.pans() && kind.pan > 0.0 && kind.pan < kind.tread_thickness);
    assert_eq!((kind.left_stringer, kind.right_stringer), (Closed, Closed));
    assert_eq!((kind.nosing_return, kind.nosing_cove, kind.riser_cover, kind.tread_cover), (0.0, 0.0, 0.0, 6.0));
    h.state_mut().select_and_edit_type(of);
    h.run();
    h.state_mut().type_dialog.as_mut().unwrap().set_construction("stringers");
    h.run();
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let kind = &h.state().session.model.types.stair["Cut"];
    assert!(!kind.pans() && kind.pan == 0.0);
}

/// Screenshots for a look (not a check) of a steel pan stair's Type Properties, in both layouts, light and dark:
/// `BIMCRAFT_SHOTS=/dir cargo test -p bimcraft-ui-egui steel_pan_type_shots -- --ignored`.
#[test]
#[ignore]
fn steel_pan_type_shots() {
    use crate::style::Profile;
    let Ok(folder) = std::env::var("BIMCRAFT_SHOTS") else { return };
    std::fs::create_dir_all(&folder).unwrap();
    for (name, profile, dark, light_canvas) in [
        ("ribbon-light", Profile::Rev, false, false),
        ("ribbon-dark", Profile::Rev, true, false),
        ("tools-dark-light-canvas", Profile::BimCraft, true, true),
    ] {
        let mut h = super::software::drawn(&format!("units {{\"length\": \"ft-in\"}}\n{PAN}"), profile, dark, light_canvas);
        let of = ids(&h, "stair")[0];
        h.state_mut().select_and_edit_type(of);
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("pan-{name}.png"))).unwrap();
        if name == "ribbon-light" {
            h.get_by_role_and_label(Role::ComboBox, "Construction").click();
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join("pan-construction-list.png")).unwrap();
        }
    }
}

#[test]
fn a_stair_type_s_contrast_strip_shows_its_other_rows_once_it_has_a_width() {
    let mut h = app(r#"stair {"start": [0, 0], "angle": 0, "type": "Monolithic 150mm"}"#);
    let of = ids(&h, "stair")[0];
    let name = match h.state().session.model.elements.get(of) {
        Some(Element::Stair(st)) => st.type_name.clone(),
        _ => panic!("a stair"),
    };
    h.state_mut().select_and_edit_type(of);
    h.run();
    assert!(h.query_by_label("Strip Width").is_some(), "{}", h.state().status.text);
    assert!(h.query_by_label("Strip Setback from Front Edge").is_none() && h.query_by_label("Strip Material").is_none());
    retype(&mut h, "Strip Width", 0, "50");
    retype(&mut h, "Strip Setback from Front Edge", 0, "25");
    pick(&mut h, Role::CheckBox, "First and Last Step Only");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let kind = &h.state().session.model.types.stair[&name];
    assert_eq!((kind.strip_width, kind.strip_setback, kind.strip_ends), (50.0, 25.0, true));
}

/// A project in metres, which shows two decimals: a layer 3 mm thick reads 0.00, and a sill of 55 mm 0.06. Type Properties
/// reads its fields whole when OK or Apply is pressed, so a field left alone must not take what it shows for its value.
const FINE: &str = r#"units {"length": "m"}
type {"category": "wall", "name": "Thin", "thickness": 3.0, "layers": [{"function": "structure", "material": "", "thickness": 3.0}]}
type {"category": "wall", "name": "Thin Two", "thickness": 103.0, "layers": [{"function": "finish", "material": "", "thickness": 3.0}, {"function": "structure", "material": "", "thickness": 100.0}]}
type {"category": "window", "name": "Slot", "width": 1200.0, "height": 1003.0, "sill": 55.0}"#;

/// Type Properties of the `category` type `name`, open.
fn open_type_of(h: &mut Harness<BimApp>, category: &'static str, name: &str) {
    h.state_mut().type_dialog = Some(crate::properties::TypeDialog::new(&h.state().session.model, category, name.into(), Vec::new(), true));
    h.run();
}

/// The `n`th text field named `label` given `text` in place of what it held, as a user selecting all and typing does.
fn retype(h: &mut Harness<BimApp>, label: &str, n: usize, text: &str) {
    h.get_all_by_role_and_label(Role::TextInput, label).nth(n).expect("the field").focus();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.get_all_by_role_and_label(Role::TextInput, label).nth(n).expect("the field").type_text(text);
    h.run();
}

#[test]
fn ok_in_type_properties_keeps_a_thickness_the_project_s_units_show_as_nothing() {
    let mut h = app(&format!("{BOX}\n{FINE}"));
    open_type_of(&mut h, "wall", "Thin");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let m = &h.state().session.model;
    assert_eq!(m.types.wall["Thin"].thickness, 3.0);
    assert_eq!(m.type_layers("wall", "Thin").iter().map(|l| l.thickness).collect::<Vec<_>>(), [3.0]);
}

#[test]
fn editing_one_layer_leaves_the_thickness_of_the_others_as_it_was() {
    let mut h = app(&format!("{BOX}\n{FINE}"));
    open_type_of(&mut h, "wall", "Thin Two");
    // The second layer, the structure, to 0.2 m: the finish, 3 mm, reads 0.00 and was not touched.
    retype(&mut h, "Thickness", 1, "0.2");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let layers = h.state().session.model.type_layers("wall", "Thin Two").iter().map(|l| l.thickness).collect::<Vec<_>>();
    assert_eq!(layers, [3.0, 200.0]);
}

#[test]
fn editing_one_size_of_a_type_leaves_its_other_sizes_as_they_were() {
    let mut h = app(&format!("{BOX}\n{FINE}"));
    open_type_of(&mut h, "window", "Slot");
    retype(&mut h, "Width", 0, "1.5");
    press(&mut h, "OK");
    assert!(h.state().type_dialog.is_none(), "{}", h.state().status.text);
    let t = h.state().session.model.types.window["Slot"];
    assert_eq!((t.width, t.height, t.sill), (1500.0, 1003.0, 55.0));
    // Filled again from the model, a field says what it holds.
    open_type_of(&mut h, "window", "Slot");
    assert_eq!(h.state().type_dialog.as_ref().and_then(|d| d.field_text("sill")), Some("55 mm"));
}

#[test]
fn a_doors_type_sill_is_the_default_for_new_instances_only() {
    for (typ, label) in
        [(r#""type": "Raised""#, "Default Sill Height"), (r#""family": "Single Door", "type": "900 x 2100""#, "Sill Height")]
    {
        let mut h = app(&format!(
            r#"wall {{"points": [[0, 0], [8000, 0]], "height": 3000}}
type {{"category": "door", "name": "Raised", "width": 900, "height": 2100}}
door {{"wall": 100002, "offset": 1500, {typ}}}"#
        ));
        let first = ids(&h, "door")[0];
        h.state_mut().select_and_edit_type(first);
        h.run();
        retype(&mut h, label, if typ.contains("family") { 1 } else { 0 }, "300");
        press(&mut h, "OK");
        assert!(h.state().family_dialog.is_none(), "Type Properties did not close after OK");
        if typ.contains("family") {
            let family = &h.state().session.model.families["Single Door"];
            let sill = family.values("900 x 2100", &Default::default()).unwrap().get(bimcraft_core::family::SILL).cloned();
            assert_eq!(
                sill,
                Some(bimcraft_core::family::Val::Number(300.0)),
                "family type values after OK: {}; type: {:?}",
                h.state().status.text,
                family.types["900 x 2100"]
            );
        }
        let placed: Value = serde_json::from_str(&format!(r#"{{"wall": 100002, "offset": 3500, {typ}}}"#)).unwrap();
        let next = h.state_mut().exec("door", &placed).unwrap()["id"].as_u64().unwrap();
        assert_eq!(field(&h, first, "sill"), json!(0.0));
        assert_eq!(field(&h, next, "sill"), json!(300.0), "type spec: {typ}");
        let mut explicit = placed;
        explicit["offset"] = json!(5500);
        explicit["sill"] = json!(0);
        let overridden = h.state_mut().exec("door", &explicit).unwrap()["id"].as_u64().unwrap();
        assert_eq!(field(&h, overridden, "sill"), json!(0.0));
    }
}

/// With priorities on in the project, every type of layers shows beside each layer's material how strong it is, to read; what is of
/// one material shows it under it. Off, nothing of it is there and the dialog is no wider.
#[test]
fn a_type_shows_its_materials_priorities_while_the_project_goes_by_them() {
    use bimcraft_core::priority;
    let two = |c: &str| {
        format!(
            r#"type {{"category": "{c}", "name": "Two", "layers": [{{"function": "structure", "material": "Timber", "thickness": 40}}, {{"function": "finish", "material": "Gypsum board", "thickness": 25}}]}}"#
        )
    };
    let mut h = app_wide(&format!("{BOX}\n{}\n{}\n{}", two("ceiling"), two("floor"), two("roof")));
    let shown = |h: &Harness<BimApp>, text: &str| h.query_all_by_role_and_label(Role::Label, text).count();
    let open = |h: &mut Harness<BimApp>, category: &'static str, name: &str| {
        let s = h.state_mut();
        s.type_dialog = Some(crate::properties::TypeDialog::new(&s.session.model, category, name.into(), Vec::new(), false));
        h.run();
        area(h, "type-properties").width()
    };
    let m = h.state().session.model.clone();
    let layered: Vec<(&'static str, String)> = ["wall", "floor", "roof", "ceiling"]
        .into_iter()
        .map(|c| (c, m.layered_types().find(|(k, .., layers)| *k == c && layers.len() > 1).unwrap().1.to_string()))
        .collect();
    let whole = ["column", "structuralcolumn", "footing", "beam"].map(|c| (c, m.type_names(c)[0].to_string()));
    let mut narrow = 0.0;
    for (c, n) in &layered {
        narrow = open(&mut h, c, n);
        assert_eq!(shown(&h, "Priority"), 0, "{c}: off");
    }
    for (c, n) in &whole {
        open(&mut h, c, n);
        assert_eq!(shown(&h, "Intersection Priority"), 0, "{c}: off");
    }
    h.state_mut().type_dialog = None;
    h.state_mut().run("material_priorities", serde_json::json!({"on": true}));
    let m = h.state().session.model.clone();
    for (c, n) in &layered {
        let wide = open(&mut h, c, n);
        assert!(wide > narrow + 40.0, "{c}: {wide} is no wider than {narrow}");
        assert_eq!(shown(&h, "Priority"), 1, "{c}");
        let layers = m.type_layers(c, n);
        for l in layers {
            let same = layers.iter().filter(|o| priority::of(&m, &o.material) == priority::of(&m, &l.material)).count();
            assert_eq!(shown(&h, &priority::of(&m, &l.material).to_string()), same, "{c}: {}", l.material);
        }
        // Another material picked, its number: the metal's, before anything is applied.
        let d = h.state_mut().type_dialog.as_mut().unwrap();
        d.set_layer_material(0, "Metal");
        h.run();
        assert_eq!(shown(&h, "950"), 1, "{c}: Metal picked");
    }
    for (c, n) in &whole {
        open(&mut h, c, n);
        assert_eq!(shown(&h, "Intersection Priority"), 1, "{c}");
    }
    assert_eq!(h.state().session.model.to_json().unwrap(), m.to_json().unwrap(), "looking changes nothing");
}

/// A floor's own build-up shows them too.
#[test]
fn a_floors_own_composition_shows_its_materials_priorities() {
    let mut h = app_wide(&format!("{BOX}\n{}", r#"floor {"boundary": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]}"#));
    let of = *ids(&h, "floor").last().unwrap();
    for on in [false, true] {
        h.state_mut().run("material_priorities", serde_json::json!({"on": on}));
        h.state_mut().selection = vec![of];
        h.run();
        if !on {
            h.state_mut().act(crate::context::Action::OverrideLayers);
            h.run();
        }
        assert_eq!(h.query_all_by_role_and_label(Role::Label, "Priority").count(), usize::from(on));
    }
}

/// The text fields `names` of the Type Properties dialog, top to bottom.
fn rows_of(h: &Harness<'_, BimApp>, names: &[&'static str]) -> Vec<&'static str> {
    let dialog = area(h, "type-properties");
    let mut at: Vec<(f32, &'static str)> = names
        .iter()
        .filter_map(|n| {
            Some((
                h.get_all_by_role_and_label(Role::TextInput, n).map(|x| x.rect()).find(|r| dialog.x_range().contains(r.center().x))?.top(),
                *n,
            ))
        })
        .collect();
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    at.into_iter().map(|(_, n)| n).collect()
}

#[test]
fn what_every_type_says_of_itself_has_rows_that_stay_in_their_order() {
    const ROWS: [&str; 8] = ["Type Mark", "Type Comments", "Description", "Manufacturer", "Model", "URL", "Fire Rating", "Acoustic Rating"];
    let mut h = app_wide(BOX);
    let wall = ids(&h, "wall")[0];
    h.state_mut().select_and_edit_type(wall);
    h.run();
    assert_eq!(rows_of(&h, &ROWS), ROWS);
    assert!(h.state().session.model.parameters.is_empty(), "looking makes none");
    type_role(&mut h, Role::TextInput, "Fire Rating", "EI 60");
    type_role(&mut h, Role::TextInput, "Model", "Party 250");
    // The dialog's own, not the Properties palette's.
    let dialog = area(&h, "type-properties");
    h.get_all_by_role_and_label(Role::Button, "Apply").find(|b| dialog.contains(b.rect().center())).unwrap().click();
    h.run();
    let m = h.state().session.model.clone();
    let read = |name| bimcraft_core::schedule::field_text(&m, wall, name);
    assert_eq!((read("Fire Rating").as_deref(), read("Model").as_deref()), (Some("EI 60"), Some("Party 250")));
    assert_eq!(m.parameters.len(), 2, "those given and no other");
    assert_eq!(rows_of(&h, &ROWS), ROWS, "a row stays where it was once it has a value");
}

#[test]
fn a_room_has_its_department_and_finishes_in_properties() {
    let mut h = app_wide(&format!("{BOX}\nroom {{\"point\": [2000, 1500], \"name\": \"Office\"}}"));
    let room = ids(&h, "room")[0];
    h.state_mut().selection = vec![room];
    h.run();
    for (name, value) in [("Department", "Sales"), ("Occupancy", "B"), ("Floor Finish", "Oak")] {
        type_role(&mut h, Role::TextInput, name, value);
        assert_eq!(bimcraft_core::schedule::field_text(&h.state().session.model, room, name).as_deref(), Some(value));
    }
}

/// The dialog and the palette with them, in the three looks: `BIMCRAFT_PARAMS_DUMP=<folder>` writes the pictures.
#[test]
#[ignore]
fn the_parameters_every_project_has_are_drawn() {
    let Some(folder) = std::env::var_os("BIMCRAFT_PARAMS_DUMP") else { return };
    let script = format!("{BOX}\nroom {{\"point\": [2000, 1500], \"name\": \"Office\"}}\ndoor {{\"at\": [2000, 0]}}");
    for (name, dark, light_canvas) in [("light", false, false), ("dark", true, false), ("dark-ui", true, true)] {
        let mut h = super::software::drawn(&script, crate::style::Profile::Rev, dark, light_canvas);
        let room = ids(&h, "room")[0];
        h.state_mut().selection = vec![room];
        h.run();
        h.get_by_role_and_label(Role::TextInput, "Occupant").scroll_to_me();
        h.run();
        h.render().unwrap().save(std::path::Path::new(&folder).join(format!("room-{name}.png"))).unwrap();
        for what in ["door", "wall"] {
            let id = ids(&h, what)[0];
            h.state_mut().select_and_edit_type(id);
            h.run();
            h.render().unwrap().save(std::path::Path::new(&folder).join(format!("{what}-{name}.png"))).unwrap();
            h.state_mut().type_dialog = None;
            h.state_mut().family_dialog = None;
            h.run();
        }
    }
}

/// Aperture (Opening) in Properties is the door's own mark, born no always:
/// an opening type does not pre-mark it, and Type Properties carries no such
/// checkbox to turn it on by operation — only marking the door itself yes
/// joins, and unticking it divides again.
#[test]
fn aperture_opening_is_a_checkbox_in_properties_born_no() {
    let script = format!(
        "{BOX}\nwall {{\"points\": [[4000,0],[4000,6000]], \"type\": \"Interior - 100mm\"}}\n\
         type {{\"category\": \"door\", \"name\": \"Vão\", \"width\": 900, \"height\": 2100, \"operation\": \"opening\"}}\n\
         door {{\"at\": [4000, 3000], \"type\": \"Vão\"}}"
    );
    let mut h = app(&script);
    let door = ids(&h, "door")[0];
    h.state_mut().selection = vec![door];
    h.run();
    let stored = |h: &Harness<BimApp>| match h.state().session.model.elements.get(door) {
        Some(Element::Door(o)) => o.no_leaf,
        _ => panic!("the door stands"),
    };
    assert_eq!(stored(&h), None, "born no: an opening operation marks nothing");
    assert_eq!(field(&h, door, "no_leaf"), json!(false), "and Properties shows no");
    let check = h.get_by_role_and_label(Role::CheckBox, "Aperture (Opening)");
    check.scroll_to_me();
    h.run();
    h.get_by_role_and_label(Role::CheckBox, "Aperture (Opening)").click();
    h.run();
    assert_eq!(stored(&h), Some(true), "Properties marks the door itself yes");
    assert_eq!(field(&h, door, "no_leaf"), json!(true), "and shows it as it stands");
    h.get_by_role_and_label(Role::CheckBox, "Aperture (Opening)").click();
    h.run();
    assert_eq!(stored(&h), None, "unticked, no mark is kept");
    assert_eq!(field(&h, door, "no_leaf"), json!(false));
    // Type Properties has no Aperture (Opening) to pre-mark by operation.
    press(&mut h, "Edit Type");
    let dialog = area(&h, "type-properties");
    assert!(
        !h.get_all_by_role_and_label(Role::CheckBox, "Aperture (Opening)").any(|n| dialog.contains(n.rect().center())),
        "no Aperture (Opening) checkbox in Type Properties"
    );
}
