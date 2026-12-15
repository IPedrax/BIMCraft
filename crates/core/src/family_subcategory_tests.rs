//! Subcategories a family defines (#472, part 2): each with its own pens, colour and pattern, which its symbols name, merged
//! into the project's when the family is loaded or reloaded, the project's style kept, and hidden and restyled by
//! Visibility/Graphics, filters and view templates as a category's built-in ones are. Their line patterns are named: a
//! family's among its own, merged into the project's by name, the project's definition kept.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::family::Family;
use crate::graphics::graphics_of;
use crate::lines::{LinePattern, Segment};
use crate::model::{Id, Model};
use crate::pen::Pen;
use crate::render::{self, Drawing, Prim, Rgb, View};
use crate::styles::ObjectStyle;
use crate::subcategory::{FamilySubcategory, Subcategory};

const RED: [u8; 3] = [220, 0, 0];
const BLUE: [u8; 3] = [0, 0, 230];
const GREEN: [u8; 3] = [0, 160, 0];
const YELLOW: [u8; 3] = [255, 210, 0];
const INK: Rgb = Rgb(25, 25, 25);
const LENS: &str = "lighting:lens";
/// The family's own pattern that the project hasn't got, and its own reading of one the project has.
const LENS_DASH: &str = "Lens Dash";

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id} {p}: {e}"))
}

/// A luminaire whose circle is in its own subcategory Lens (as `lens` defines it) and whose X is in its category; a short
/// yellow dash of its own colour in Lens too, named in capitals. Its line patterns: Lens Dash, its own, and Dash, which it
/// reads otherwise than a project does.
fn luminaire(name: &str, lens: Value) -> Value {
    json!({"name": name, "category": "lighting", "types": {"Standard": {}},
    "line_patterns": {LENS_DASH: [{"dash": 6}, {"space": 2}], "Dash": [{"dash": 9}, {"space": 9}]},
    "subcategories": [lens],
    "symbols": [
        {"arc": {"centre": [0, 0], "radius": 200, "from": 0, "to": 360}, "subcategory": "Lens"},
        {"line": [[-140, -140], [140, 140]]},
        {"line": [[-140, 140], [140, -140]]},
        {"line": [[-50, 0], [50, 0]], "subcategory": "LENS", "color": YELLOW}
    ]})
}

/// Lens: pen 5 seen, red, in Lens Dash.
fn lens() -> Value {
    json!({"name": "Lens", "projection": 5, "color": RED, "pattern": LENS_DASH})
}

fn place(s: &mut Session, family: &str) -> Id {
    run(s, "component", json!({"family": family, "at": [1000, 1000]}))["id"].as_u64().unwrap()
}

/// A plan of Level 1 round (1000, 1000): a px a mm.
fn plan(s: &Session) -> Drawing {
    render::draw(&s.model, 100000, View { angle: 0.0, scale: 1.0, cx: 1000.0, cy: 1000.0, width: 800, height: 800 })
}

/// The lines `id` draws in subcategory `sub` (none: its category), each with its colour, its pen and whether it is dashed.
fn lines(d: &Drawing, id: Id, sub: Option<&str>) -> Vec<(Rgb, Option<Pen>, bool)> {
    (0..d.prims.len())
        .filter(|i| d.owners[*i] == Some(id) && d.subs.get(*i).copied().flatten() == sub)
        .filter_map(|i| match &d.prims[i] {
            Prim::Line { color, dash, .. } => Some((*color, d.pens.get(i).copied().flatten(), dash.is_some())),
            _ => None,
        })
        .collect()
}

fn rgb([r, g, b]: [u8; 3]) -> Rgb {
    Rgb(r, g, b)
}

#[test]
fn a_family_defines_subcategories_that_its_symbols_name_saved_and_read_back() {
    let mut v = luminaire("L", lens());
    v.as_object_mut().unwrap().remove("name");
    let mut f: Family = serde_json::from_value(v).unwrap();
    f.check(&|_| true).unwrap();
    f.subcategories[0].cut = Some(Pen(7));
    assert_eq!(
        f.subcategories,
        [FamilySubcategory {
            name: "Lens".into(),
            projection: Some(Pen(5)),
            cut: Some(Pen(7)),
            color: Some(RED),
            pattern: Some(LENS_DASH.into())
        }]
    );
    assert_eq!(f.line_patterns[LENS_DASH], LinePattern(vec![Segment::Dash(6.0), Segment::Space(2.0)]));
    // Written only where it has some, and read back as it was.
    let v = serde_json::to_value(&f).unwrap();
    assert_eq!(v["subcategories"], json!([{"name": "Lens", "projection": 5, "cut": 7, "color": RED, "pattern": LENS_DASH}]));
    assert_eq!(v["line_patterns"][LENS_DASH], json!([{"dash": 6.0}, {"space": 2.0}]));
    assert_eq!(serde_json::from_value::<Family>(v).unwrap(), f);
    let none = serde_json::to_value(Family::default()).unwrap();
    assert!(none.get("subcategories").is_none() && none.get("line_patterns").is_none());
    // A symbol naming one, in any case, is drawn in it; a built-in name still finds the built-in one.
    assert_eq!(f.subcategory_key("lens"), Some(LENS));
    assert_eq!(f.subcategory_key(" LENS "), Some(LENS));
    assert_eq!(f.subcategory_key("Glass"), None);
    let tagged = f.marks_tagged(&f.values("Standard", &Default::default()).unwrap()).unwrap();
    let subs: Vec<Option<&str>> = tagged.iter().map(|(_, s, _)| *s).collect();
    assert_eq!(subs, [Some(LENS), None, None, Some(LENS)]);
    // A field a subcategory doesn't have is refused, as an older build refuses the whole field: nothing is left out silently.
    let bad = json!({"category": "lighting", "subcategories": [{"name": "Lens", "colour": RED}]});
    assert!(serde_json::from_value::<Family>(bad).unwrap_err().to_string().contains("colour"));
}

#[test]
fn what_isnt_a_subcategory_is_refused_saying_why() {
    let mut s = Session::new();
    let before = s.model.clone();
    let lum = |subs: Value, symbol_sub: &str| {
        json!({"name": "Bad", "category": "lighting", "types": {"A": {}}, "subcategories": subs,
               "symbols": [{"line": [[0, 0], [100, 0]], "subcategory": symbol_sub}]})
    };
    for (p, says) in [
        (lum(json!([{"name": ""}]), "Lens"), "1 to 100 characters"),
        (lum(json!([{"name": "Two\nlines"}]), "Lens"), "one line"),
        (lum(json!([{"name": "x".repeat(101)}]), "Lens"), "1 to 100 characters"),
        (lum(json!([{"name": "Lens"}, {"name": "LENS"}]), "Lens"), "defined twice"),
        (lum(json!([{"name": "Lens", "projection": 17}]), "Lens"), "0 (a hairline) to 16"),
        (lum(json!([{"name": "Lens", "pattern": "dashed"}]), "Lens"), "the family has no line pattern `dashed`; it has Solid"),
        (lum(json!([{"name": "Lens"}]), "Glass"), "isn't one of its category's (Lens)"),
        (
            json!({"name": "Bad Door", "category": "door", "types": {"A": {}}, "subcategories": [{"name": "opening"}],
                   "parameters": [{"name": "Width", "value": 900}, {"name": "Height", "value": 2100}],
                   "symbols": [{"line": [[0, 0], [100, 0]]}]}),
            "its category has one of that name already",
        ),
    ] {
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
    let many: Vec<Value> = (0..65).map(|i| json!({"name": format!("S{i}")})).collect();
    let e = s.execute("family", &lum(json!(many), "S1")).unwrap_err();
    assert!(e.contains("up to 64"), "{e}");
    // Its line patterns are named as a project's are, and are patterns.
    for (patterns, says) in [
        (json!({"Solid": [{"dash": 1}, {"space": 1}]}), "Solid is a line with no pattern"),
        (json!({" Dash": [{"dash": 1}, {"space": 1}]}), "no spaces round it"),
        (json!({"Dash": []}), "1 to 32 segments"),
    ] {
        let selected = patterns.as_object().unwrap().keys().next().unwrap();
        let mut p = lum(json!([{"name": "Lens", "pattern": selected}]), "Lens");
        p["line_patterns"] = patterns.clone();
        let e = s.execute("family", &p).unwrap_err();
        assert!(e.contains(says), "{patterns}: {e}");
    }
    assert_eq!(*s.model, *before);
    // A project's own record is checked too: a row of Object Styles needs the subcategory it styles.
    let mut m: Model = (*s.model).clone();
    m.object_styles.insert(LENS.into(), ObjectStyle::pens(Pen(3), Pen(3)));
    assert!(m.check().unwrap_err().contains("lighting:lens"));
    m.subcategories.push(Subcategory { category: "lighting".into(), name: "Lens".into() });
    assert_eq!(m.check(), Ok(()));
    m.subcategories.push(Subcategory { category: "lighting".into(), name: "LENS".into() });
    assert!(m.check().unwrap_err().contains("twice"));
    m.subcategories.truncate(1);
    m.subcategories.push(Subcategory { category: "wall".into(), name: "Lens".into() });
    assert!(m.check().unwrap_err().contains("a family's category"));
}

#[test]
fn loading_a_family_merges_its_subcategories_into_the_projects_and_undo_takes_them_back() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire("Luminaire", lens()));
    assert_eq!(s.model.subcategories, [Subcategory { category: "lighting".into(), name: "Lens".into() }]);
    // Its style the family's: pen 5 seen, its category's cut, red, dashed.
    let lighting = s.model.object_style("lighting");
    assert_eq!(
        s.model.object_style(LENS),
        ObjectStyle { projection: Pen(5), cut: lighting.cut, color: Some(RED), pattern: Some(LENS_DASH.into()) }
    );
    // A row of Object Styles, named, after the built-in ones.
    let rows = run(&mut s, "object_styles", json!({}));
    let rows = rows["categories"].as_array().unwrap();
    assert_eq!(
        rows.last().unwrap(),
        &json!({"category": LENS, "name": "Lens", "projection": 5, "cut": lighting.cut, "own": true, "color": RED, "pattern": LENS_DASH})
    );
    // One defined with nothing of its own draws in its category's style and keeps no row of its own.
    run(
        &mut s,
        "family",
        json!({"name": "Plain", "category": "lighting", "types": {"A": {}}, "subcategories": [{"name": "Diffuser"}],
               "symbols": [{"line": [[0, 0], [100, 0]], "subcategory": "diffuser"}]}),
    );
    assert!(s.model.subcategory("lighting:diffuser").is_some());
    assert!(!s.model.object_styles.contains_key("lighting:diffuser"));
    assert_eq!(s.model.object_style("lighting:diffuser"), lighting);
    // Undone, the load takes its subcategory with it.
    run(&mut s, "undo", json!({}));
    assert!(s.model.subcategory("lighting:diffuser").is_none());
    assert!(s.model.subcategory(LENS).is_some());
}

#[test]
fn reloading_keeps_the_projects_style_and_adds_what_is_new_and_two_families_share_a_name() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire("Luminaire", lens()));
    // The project changes Lens: pen 9, blue, solid.
    run(&mut s, "object_styles", json!({"categories": {"Lighting:LENS": {"projection": 9, "color": BLUE, "pattern": "solid"}}}));
    let kept = ObjectStyle { projection: Pen(9), cut: s.model.object_style("lighting").cut, color: Some(BLUE), pattern: None };
    assert_eq!(s.model.object_style(LENS), kept);
    // Reloaded from a definition that gives Lens another style and adds Glow: Lens keeps the project's, Glow is added.
    let mut again = luminaire("Luminaire", json!({"name": "lens", "projection": 2, "color": GREEN}));
    again["subcategories"].as_array_mut().unwrap().push(json!({"name": "Glow", "projection": 3}));
    let name = again.as_object_mut().unwrap().remove("name").unwrap();
    run(&mut s, "family", json!({"name": name, "definition": again, "overwrite": "version_and_values"}));
    assert_eq!(s.model.families["Luminaire"].subcategories.len(), 2);
    assert_eq!(s.model.object_style(LENS), kept, "the project's style wins on reload");
    assert_eq!(s.model.subcategory(LENS).map(|x| x.name.as_str()), Some("Lens"), "the name as first brought");
    assert_eq!(s.model.object_style("lighting:glow").projection, Pen(3));
    // Edited in the project (the family command, as the Family Editor's Load into Project), the same.
    let mut edited = luminaire("Luminaire", json!({"name": "Lens", "projection": 1}));
    edited["subcategories"].as_array_mut().unwrap().push(json!({"name": "Glow", "projection": 3}));
    run(&mut s, "family", edited);
    assert_eq!(s.model.object_style(LENS), kept);
    // A second family naming LENS, in its own case, shares the one subcategory and draws in it.
    run(&mut s, "family", luminaire("Downlight", json!({"name": "LENS", "projection": 12})));
    assert_eq!(s.model.subcategories_of("lighting").count(), 2, "Lens and Glow");
    assert_eq!(s.model.object_style(LENS), kept);
    let id = place(&mut s, "Downlight");
    let lens = lines(&plan(&s), id, Some(LENS));
    assert!(lens.iter().any(|(c, p, _)| *c == rgb(BLUE) && *p == Some(Pen(9))), "{lens:?}");
    // Two families of different categories naming the same name have one each.
    run(
        &mut s,
        "family",
        json!({"name": "Socket", "category": "outlet", "types": {"A": {}}, "subcategories": [{"name": "Lens"}],
               "symbols": [{"line": [[0, 0], [100, 0]], "subcategory": "Lens"}]}),
    );
    assert!(s.model.subcategory("outlet:lens").is_some());
    assert_eq!(s.model.subcategories.len(), 3);
}

#[test]
fn nested_families_bring_their_subcategories_too() {
    let mut s = Session::new();
    let mut nested = luminaire("Lamp", lens());
    nested.as_object_mut().unwrap().remove("name");
    run(
        &mut s,
        "family",
        json!({"name": "Fixture Bar", "category": "generic", "types": {"A": {}},
               "nested": [{"name": "Lamp", "family": nested}],
               "symbols": [{"line": [[0, 0], [100, 0]]}]}),
    );
    assert!(s.model.subcategory(LENS).is_some(), "{:?}", s.model.subcategories);
    assert_eq!(s.model.object_style(LENS).color, Some(RED));
}

#[test]
fn the_object_styles_colour_and_pattern_draw_the_subcategorys_lines_and_a_symbols_own_colour_stays() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire("Luminaire", lens()));
    let id = place(&mut s, "Luminaire");
    let d = plan(&s);
    let lens = lines(&d, id, Some(LENS));
    // The circle red, pen 5, dashed; the yellow dash its own colour, dashed as Lens is.
    assert!(lens.iter().any(|(c, p, dashed)| *c == rgb(RED) && *p == Some(Pen(5)) && *dashed), "{lens:?}");
    assert!(lens.iter().any(|(c, _, dashed)| *c == rgb(YELLOW) && *dashed), "{lens:?}");
    // The X in its category: ink, solid, its category's pen.
    let x = lines(&d, id, None);
    let pen = s.model.object_style("lighting").projection;
    assert!(!x.is_empty() && x.iter().all(|(c, p, dashed)| *c == INK && *p == Some(pen) && !dashed), "{x:?}");
    // On paper too: red on the circle.
    let pm = tiny_skia::Pixmap::decode_png(&render::png(&d).unwrap()).unwrap();
    let reds = pm.pixels().iter().filter(|c| c.red() > 180 && c.green() < 60 && c.blue() < 60).count();
    assert!(reds > 50, "red on the circle: {reds}");
    // And in SVG.
    let dir = std::env::temp_dir().join(format!("bimcraft-subcat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let svg = dir.join("plan.svg");
    run(&mut s, "export", json!({"format": "svg", "view": "Level 1", "path": svg}));
    let text = std::fs::read_to_string(&svg).unwrap().to_lowercase();
    assert!(text.contains("#dc0000"), "the red lens in the SVG");
    let _ = std::fs::remove_dir_all(dir);
    // A category's own colour and pattern draw its lines too, where they are ink and solid: a pattern of the project's.
    run(&mut s, "object_styles", json!({"categories": {"lighting": {"color": GREEN, "pattern": "Dot"}}}));
    let x = lines(&plan(&s), id, None);
    assert!(x.iter().all(|(c, _, dashed)| *c == rgb(GREEN) && *dashed), "{x:?}");
    // Given back, nothing is kept.
    run(&mut s, "object_styles", json!({"categories": {"lighting": {"color": null, "pattern": null}}}));
    assert!(!s.model.object_styles.contains_key("lighting"));
    for (p, says) in [
        (json!({"categories": {"lighting": {"color": "red"}}}), "isn't a colour"),
        (json!({"categories": {"lighting": {"pattern": "dotted"}}}), "isn't one of the project's line patterns: Solid, "),
        (json!({"categories": {"lighting:glass": {"cut": 3}}}), "isn't a model category"),
    ] {
        let e = s.execute("object_styles", &p).unwrap_err();
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn visibility_graphics_filters_and_templates_hide_and_restyle_a_familys_subcategory() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire("Luminaire", lens()));
    let id = place(&mut s, "Luminaire");
    // Its row overrides the lens's lines and nothing else of the luminaire.
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {"Lighting:Lens": {"projection": {"color": BLUE, "weight": 2}}}}));
    assert!(graphics_of(&s.model, 100000).unwrap().categories.contains_key(LENS));
    let d = plan(&s);
    let lens = lines(&d, id, Some(LENS));
    assert!(!lens.is_empty() && lens.iter().all(|(c, p, _)| *c == rgb(BLUE) && *p == Some(Pen(2))), "{lens:?}");
    assert!(lines(&d, id, None).iter().all(|(c, ..)| *c == INK));
    // A filter picking the luminaire prevails over the subcategory's row where it says something, as over a built-in one's.
    run(&mut s, "filter", json!({"name": "Lights", "categories": ["component"]}));
    run(&mut s, "graphics", json!({"view": "Level 1", "filters": [{"filter": "Lights", "projection": {"color": GREEN}}]}));
    let lens = lines(&plan(&s), id, Some(LENS));
    assert!(lens.iter().all(|(c, p, _)| *c == rgb(GREEN) && *p == Some(Pen(2))), "{lens:?}");
    run(&mut s, "graphics", json!({"view": "Level 1", "filters": []}));
    // Hidden, the lens is gone and the X stays; its category hidden hides it too.
    run(&mut s, "graphics", json!({"view": "Level 1", "hide": ["lighting:lens"]}));
    let d = plan(&s);
    assert!(lines(&d, id, Some(LENS)).is_empty());
    assert!(!lines(&d, id, None).is_empty());
    run(&mut s, "graphics", json!({"view": "Level 1", "show": ["lighting:lens"], "hide": ["lighting"]}));
    assert!(graphics_of(&s.model, 100000).unwrap().hides(LENS));
    // A key no family brought is refused.
    let e = s.execute("graphics", &json!({"view": "Level 1", "hide": ["lighting:glass"]})).unwrap_err();
    assert!(e.contains("isn't a category views draw"), "{e}");
    // A view template that controls categories carries the row to the view that follows it.
    run(&mut s, "graphics", json!({"view": "Level 1", "show": ["lighting"], "categories": {LENS: null}}));
    assert!(!lines(&plan(&s), id, Some(LENS)).is_empty());
    run(&mut s, "template", json!({"name": "No Lens", "from": 100000, "controls": ["categories"]}));
    run(&mut s, "template", json!({"name": "No Lens", "categories": {LENS: {"hidden": true}}}));
    run(&mut s, "graphics", json!({"view": "Level 1", "template": "No Lens"}));
    assert!(lines(&plan(&s), id, Some(LENS)).is_empty(), "hidden by the template");
    assert!(!lines(&plan(&s), id, None).is_empty());
}

#[test]
fn a_project_with_family_subcategories_round_trips_and_migrates_from_format_21() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire("Luminaire", lens()));
    run(&mut s, "object_styles", json!({"categories": {LENS: {"cut": 11}}}));
    run(&mut s, "graphics", json!({"view": "Level 1", "categories": {LENS: {"halftone": true}}}));
    run(&mut s, "grid_type", json!({"name": crate::grids::COMPACT, "delete": true}));
    run(&mut s, "line_pattern", json!({"name": "Grid - Compact Dash Dot", "delete": true}));
    let text = s.model.to_json().unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["format"], json!(crate::model::FORMAT));
    assert_eq!(v["subcategories"], json!([{"category": "lighting", "name": "Lens"}]));
    assert_eq!(v["object_styles"][LENS]["color"], json!(RED));
    // The family branch wrote these fields at format 21, before room measurements could be set by wall.
    v["format"] = json!(21);
    v["room_area"] = json!("finish");
    v.as_object_mut().unwrap().remove("room_area_default");
    let old_text = v.to_string();
    for (input, wall_area) in [(text, crate::model::WallArea::Centre), (old_text, crate::model::WallArea::Finish)] {
        let (m, left_out) = Model::read(&input).unwrap();
        assert!(left_out.is_empty(), "{left_out:?}");
        assert_eq!(m.format, crate::model::FORMAT);
        assert_eq!(m.room_area_default, wall_area);
        assert_eq!(m.subcategories, s.model.subcategories);
        assert_eq!(m.object_styles, s.model.object_styles);
        assert_eq!(m.line_patterns, s.model.line_patterns);
        assert_eq!(m.families["Luminaire"].subcategories, s.model.families["Luminaire"].subcategories);
        assert_eq!(m.families["Luminaire"].line_patterns, s.model.families["Luminaire"].line_patterns);
        assert!(graphics_of(&m, 100000).unwrap().categories.contains_key(LENS));
        assert_eq!(m.check(), Ok(()));
    }
}

#[test]
fn a_subcategory_the_project_lacks_draws_in_its_category() {
    // A project that never merged a family's subcategory (its record taken away by hand) draws it in its category's style.
    let mut s = Session::new();
    run(&mut s, "family", luminaire("Luminaire", lens()));
    let id = place(&mut s, "Luminaire");
    let m = s.model_mut();
    m.subcategories.clear();
    m.object_styles.clear();
    let lens = lines(&plan(&s), id, Some(LENS));
    assert!(!lens.is_empty() && lens.iter().all(|(c, _, dashed)| (*c == INK || *c == rgb(YELLOW)) && !dashed), "{lens:?}");
}

/// Lens Dash as the luminaire reads it, and Dash as a project starts with it.
fn lens_dash() -> LinePattern {
    LinePattern(vec![Segment::Dash(6.0), Segment::Space(2.0)])
}

#[test]
fn a_familys_line_patterns_merge_into_the_projects_by_name_the_projects_kept_and_what_it_lacks_added() {
    let mut s = Session::new();
    let dash = s.model.line_patterns["Dash"].clone();
    assert!(!s.model.line_patterns.contains_key(LENS_DASH));
    // The luminaire carries a pattern nothing of it uses, which the project hasn't got either.
    let mut lum = luminaire("Luminaire", lens());
    lum["line_patterns"]["Unused Wave"] = json!([{"wave": {"length": 4, "frequency": 2, "amplitude": 0.6}}]);
    run(&mut s, "family", lum);
    // Lens Dash, which Lens uses and the project hadn't, comes as the family has it; Dash, which it had, keeps the
    // project's reading; the one nothing uses stays out.
    assert_eq!(s.model.line_patterns[LENS_DASH], lens_dash());
    assert_eq!(s.model.line_patterns["Dash"], dash);
    assert!(!s.model.line_patterns.contains_key("Unused Wave"), "a pattern the family only carries stays out");
    assert_eq!(s.model.check(), Ok(()));
    // Undone, the load takes it back with the subcategory.
    run(&mut s, "undo", json!({}));
    assert!(!s.model.line_patterns.contains_key(LENS_DASH));
    assert!(s.model.subcategory(LENS).is_none());
    run(&mut s, "redo", json!({}));
    // Reloaded with another reading of Lens Dash: the project's stays, as its style of Lens does.
    let mut again = luminaire("Luminaire", lens());
    again["line_patterns"][LENS_DASH] = json!([{"dash": 1}, {"space": 1}]);
    let name = again.as_object_mut().unwrap().remove("name").unwrap();
    run(&mut s, "family", json!({"name": name, "definition": again, "overwrite": "version_and_values"}));
    assert_eq!(s.model.line_patterns[LENS_DASH], lens_dash());
    assert_eq!(s.model.families["Luminaire"].line_patterns[LENS_DASH], LinePattern(vec![Segment::Dash(1.0), Segment::Space(1.0)]));
    // A family file carries them, and a load from it brings them, with no word of a key left out.
    let dir = std::env::temp_dir().join(format!("bimcraft-subcat-patterns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Luminaire.json");
    run(&mut s, "family", json!({"name": "Luminaire", "save": path.to_string_lossy()}));
    let mut fresh = Session::new();
    let r = run(&mut fresh, "family", json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!r["warnings"].to_string().contains("line_patterns"), "{r}");
    assert!(fresh.model.line_patterns.contains_key(LENS_DASH));
    assert_eq!(fresh.model.object_style(LENS).pattern.as_deref(), Some(LENS_DASH));
}

#[test]
fn a_subcategory_merged_from_a_family_the_project_got_otherwise_brings_the_pattern_its_style_names() {
    // A family put in the project by hand, as a library insert or a family document's scratch project does: its subcategory
    // merged after the next command brings the pattern its style names, as the family has it.
    let mut s = Session::new();
    let mut v = luminaire("Luminaire", lens());
    v.as_object_mut().unwrap().remove("name");
    let f: Family = serde_json::from_value(v).unwrap();
    s.model_mut().families.insert("Luminaire".into(), f);
    place(&mut s, "Luminaire");
    assert_eq!(s.model.object_style(LENS).pattern.as_deref(), Some(LENS_DASH));
    assert_eq!(s.model.line_patterns[LENS_DASH], lens_dash());
    assert!(!s.model.line_patterns["Dash"].0.contains(&Segment::Dash(9.0)), "only what a style names comes so");
    assert_eq!(s.model.check(), Ok(()));
}

#[test]
fn an_object_styles_pattern_is_kept_while_used_follows_a_rename_and_a_file_without_it_draws_solid() {
    let mut s = Session::new();
    run(&mut s, "object_styles", json!({"categories": {"wall": {"pattern": "Long Dash"}}}));
    assert_eq!(s.model.object_style("wall").pattern.as_deref(), Some("Long Dash"));
    // In use, a pattern isn't deleted; the Asset Manager says who uses it.
    let e = s.execute("line_pattern", &json!({"name": "Long Dash", "delete": true})).unwrap_err();
    assert!(e.contains("object style `wall`"), "{e}");
    let v = run(&mut s, "assets", json!({"kind": "line_patterns"}));
    let row = v["line_patterns"].as_array().unwrap().iter().find(|r| r["name"] == "Long Dash").unwrap().clone();
    assert!(row["used_by"].as_array().unwrap().contains(&json!({"kind": "object_style", "category": "wall"})), "{row}");
    // Renamed, the style follows.
    run(&mut s, "line_pattern", json!({"name": "Long Dash", "rename": "Longer Dash"}));
    assert_eq!(s.model.object_style("wall").pattern.as_deref(), Some("Longer Dash"));
    // Solid, in any case, is none; a name the project hasn't got is refused.
    run(&mut s, "object_styles", json!({"categories": {"wall": {"pattern": "SOLID"}}}));
    assert_eq!(s.model.object_style("wall").pattern, None);
    let e = s.execute("object_styles", &json!({"categories": {"wall": {"pattern": "Long Dash"}}})).unwrap_err();
    assert!(e.contains("isn't one of the project's line patterns"), "{e}");
    // A file naming one it doesn't hold opens, the style drawing solid, saying so; a command's model never holds one.
    let mut m: Model = (*s.model).clone();
    m.object_styles.insert("wall".into(), ObjectStyle { pattern: Some("Gone".into()), ..ObjectStyle::pens(Pen(4), Pen(10)) });
    assert!(m.check().unwrap_err().contains("no line pattern `Gone`"));
    let said = m.repair_line_patterns();
    assert_eq!(said, ["object style `wall`: line pattern `Gone` was replaced with Solid"]);
    assert_eq!(m.check(), Ok(()));
}

#[test]
fn a_pattern_of_more_than_dashes_draws_a_subcategorys_lines_piece_by_piece() {
    let mut s = Session::new();
    run(&mut s, "family", luminaire("Luminaire", lens()));
    let id = place(&mut s, "Luminaire");
    let points = |d: &Drawing| -> usize {
        (0..d.prims.len())
            .filter(|i| d.owners[*i] == Some(id) && d.subs.get(*i).copied().flatten() == Some(LENS))
            .map(|i| match &d.prims[i] {
                Prim::Line { pts, .. } => pts.len(),
                _ => 0,
            })
            .sum()
    };
    run(&mut s, "object_styles", json!({"categories": {LENS: {"pattern": null}}}));
    let solid = points(&plan(&s));
    // A wave: drawn as the line pattern draws a detail line, its pieces in Lens, in its pen, solid.
    run(&mut s, "line_pattern", json!({"name": "Wave", "segments": [{"wave": {"length": 4, "frequency": 2, "amplitude": 0.6}}]}));
    run(&mut s, "object_styles", json!({"categories": {LENS: {"pattern": "Wave"}}}));
    let d = plan(&s);
    assert!(points(&d) > 2 * solid, "{} against {solid}", points(&d));
    let lens = lines(&d, id, Some(LENS));
    assert!(lens.iter().all(|(_, p, dashed)| *p == Some(Pen(5)) && !dashed), "{lens:?}");
    assert!(lens.iter().any(|(c, ..)| *c == rgb(RED)), "{lens:?}");
}

#[test]
fn a_symbol_given_exactly_the_ink_as_its_colour_keeps_it_under_a_coloured_style() {
    // The mark is on the line, not in its colour: a symbol coloured (25, 25, 25), the ink, keeps it where Lens is red.
    let mut s = Session::new();
    let mut v = luminaire("Luminaire", lens());
    v["symbols"] = json!([
        {"arc": {"centre": [0, 0], "radius": 200, "from": 0, "to": 360}, "subcategory": "Lens"},
        {"line": [[-50, 0], [50, 0]], "subcategory": "Lens", "color": [25, 25, 25]}
    ]);
    run(&mut s, "family", v);
    let id = place(&mut s, "Luminaire");
    let lens = lines(&plan(&s), id, Some(LENS));
    assert!(lens.iter().any(|(c, ..)| *c == rgb(RED)), "the circle takes Lens's colour: {lens:?}");
    assert!(lens.iter().any(|(c, ..)| *c == INK), "the dash coloured the ink keeps it: {lens:?}");
    // Both take Lens's pen and its pattern.
    assert!(lens.iter().all(|(_, p, dashed)| *p == Some(Pen(5)) && *dashed), "{lens:?}");
}

#[test]
fn a_starter_pattern_the_project_deleted_stays_deleted_when_a_family_that_only_carries_it_is_reloaded() {
    let mut s = Session::new();
    run(&mut s, "line_pattern", json!({"name": "Long Dash", "delete": true}));
    // A family whose template set has Long Dash, which none of its subcategories names; a nested family carrying it unused.
    let mut lum = luminaire("Luminaire", lens());
    lum["line_patterns"]["Long Dash"] = json!([{"dash": 8}, {"space": 2}]);
    let mut nested = luminaire("Lamp", json!({"name": "Glow"}));
    nested.as_object_mut().unwrap().remove("name");
    nested["symbols"] = json!([{"line": [[0, 0], [100, 0]], "subcategory": "Glow"}]);
    lum["nested"] = json!([{"name": "Lamp", "family": nested}]);
    run(&mut s, "family", lum.clone());
    assert!(!s.model.line_patterns.contains_key("Long Dash"), "not brought by the load");
    assert!(s.model.line_patterns.contains_key(LENS_DASH), "the used one is");
    // Reloaded, from a definition and from a file: still deleted.
    let name = lum.as_object_mut().unwrap().remove("name").unwrap();
    run(&mut s, "family", json!({"name": name, "definition": lum, "overwrite": "version_and_values"}));
    assert!(!s.model.line_patterns.contains_key("Long Dash"));
    let dir = std::env::temp_dir().join(format!("bimcraft-subcat-deleted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Luminaire.json");
    run(&mut s, "family", json!({"name": "Luminaire", "save": path.to_string_lossy()}));
    run(&mut s, "family", json!({"path": path.to_string_lossy(), "overwrite": "version_and_values"}));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!s.model.line_patterns.contains_key("Long Dash"));
    // A nested family's pattern its own subcategory uses comes, as the family's own does.
    let mut bar = json!({"name": "Bar", "category": "generic", "types": {"A": {}}, "symbols": [{"line": [[0, 0], [100, 0]]}]});
    let mut lamp = luminaire("Lamp", json!({"name": "Lens", "pattern": "Lamp Dash"}));
    lamp.as_object_mut().unwrap().remove("name");
    lamp["line_patterns"] = json!({"Lamp Dash": [{"dash": 4}, {"space": 4}], "Long Dash": [{"dash": 8}, {"space": 2}]});
    bar["nested"] = json!([{"name": "Lamp", "family": lamp}]);
    run(&mut s, "family", bar);
    assert!(s.model.line_patterns.contains_key("Lamp Dash"));
    assert!(!s.model.line_patterns.contains_key("Long Dash"));
    assert_eq!(s.model.check(), Ok(()));
}
