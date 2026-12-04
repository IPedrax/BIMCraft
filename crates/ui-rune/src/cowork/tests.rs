use bimcraft_core::cowork::Presence;
use bimcraft_cowork::Code;

use super::*;
use crate::app::App;

fn found(code: &Code, port: u16) -> Found {
    Found {
        addr: SocketAddr::from(([192, 168, 1, 7], port)),
        name: "Ana".into(),
        project: "House".into(),
        version: "1".into(),
        tag: code.tag(),
    }
}

#[test]
fn a_join_goes_to_the_address_typed_with_the_session_port_unless_one_follows_and_to_the_host_whose_tag_is_the_codes_when_none_is_typed() {
    let code = Code::new().expect("a code");
    let other = Code::new().expect("a code");
    assert_eq!(address("192.168.1.9", &code, &[]), Ok(Some(SocketAddr::from(([192, 168, 1, 9], PORT)))));
    assert_eq!(address("  10.0.0.2:5000 ", &code, &[]), Ok(Some(SocketAddr::from(([10, 0, 0, 2], 5000)))));
    assert_eq!(address("host.example", &code, &[]), Ok(None), "a name is the join thread's to look up");
    let hosts = [found(&other, 41731), found(&code, 41732)];
    assert_eq!(address("", &code, &hosts), Ok(Some(SocketAddr::from(([192, 168, 1, 7], 41732)))), "the host that holds this code");
    assert!(address("", &code, &[found(&other, 1)]).is_err_and(|why| why.contains("No host")), "none holds it: say to type the address");
    assert!(address("", &code, &[]).is_err());
}

#[test]
fn the_others_have_nine_colours_by_their_number_and_they_come_round() {
    assert_ne!(colour(0), colour(1));
    assert_eq!(colour(0), colour(9));
    assert_eq!(colour(4), colour(4 + 9 * 3));
    let blue = Rgb(110, 170, 240);
    assert!((0..9).all(|n| colour(n) != blue), "none is the hover's blue");
}

#[test]
fn a_view_is_named_by_its_kind_and_the_guid_of_its_element_and_found_again_by_them() {
    let app = App::sample();
    let m = &app.session.model;
    let level = app.level.expect("a level");
    let on = on_screen(m, ViewKind::Plan(level)).expect("a plan names itself");
    assert_eq!((on.kind.as_str(), on.of), ("plan", m.elements.guid(level)));
    assert_eq!(view_of(m, &on), Some(ViewKind::Plan(level)));
    assert_eq!(view_of(m, &on_screen(m, ViewKind::Ceiling(level)).expect("a ceiling")), Some(ViewKind::Ceiling(level)));
    let section = m.elements.iter().find_map(|(id, e)| matches!(e, Element::Section(_)).then_some(*id)).expect("a section");
    assert_eq!(view_of(m, &on_screen(m, ViewKind::Section(section)).expect("a section")), Some(ViewKind::Section(section)));
    assert!(on_screen(m, ViewKind::Schedule("room")).is_none() && on_screen(m, ViewKind::Nothing).is_none(), "no element, no name");
    let flat = on_screen(m, ViewKind::View3D(None)).expect("the 3D view");
    assert_eq!(flat.kind, "3d");
    assert!(m.default_3d().is_some(), "the sample's sheet places the default 3D view, which makes it");
    assert_eq!(view_of(m, &flat), Some(ViewKind::View3D(m.default_3d())), "the default 3D view as the Project Browser lists it");
    let bare = bimcraft_core::engine::Session::new();
    let named = on_screen(&bare.model, ViewKind::View3D(None)).expect("a project with none still names it");
    assert_eq!(
        (named.of, view_of(&bare.model, &named)),
        (None, Some(ViewKind::View3D(None))),
        "the default 3D view before anything made it"
    );
}

#[test]
fn a_name_that_names_nothing_here_is_no_view() {
    let app = App::sample();
    let m = &app.session.model;
    let level = app.level.expect("a level");
    let guid = m.elements.guid(level);
    for kind in ["", "sheets", "PLAN", "Plan\u{0}", "x".repeat(10_000).as_str()] {
        assert_eq!(view_of(m, &On { kind: kind.into(), of: guid }), None, "{kind:?}");
    }
    assert_eq!(view_of(m, &On { kind: "plan".into(), of: None }), None, "a plan with no element");
    let gone = Some(bimcraft_core::ids::Guid::new());
    assert_eq!(view_of(m, &On { kind: "plan".into(), of: gone }), None, "an element this project has not");
    assert_eq!(view_of(m, &On { kind: "3d".into(), of: guid }), Some(ViewKind::View3D(None)), "a 3D view that is not one is the default");
}

fn other(name: &str, colour: usize, presence: Presence) -> Other {
    Other { name: name.into(), colour, presence }
}

#[test]
fn what_the_others_have_selected_changed_or_point_at_is_marked_in_their_colours_on_the_view_they_share() {
    let app = App::sample();
    let m = &app.session.model;
    let level = app.level.expect("a level");
    let here = on_screen(m, ViewKind::Plan(level)).expect("a plan");
    let walls: Vec<Id> = m.elements.iter().filter_map(|(id, e)| matches!(e, Element::Wall(_)).then_some(*id)).collect();
    let guid = |id: Id| m.elements.guid(id).expect("a guid");
    let mut others = BTreeMap::new();
    others.insert(
        0,
        other(
            "Ana",
            0,
            Presence { view: Some(here.clone()), cursor: Some(P2(1000.0, 2000.0)), selection: vec![guid(walls[0])], ..Presence::default() },
        ),
    );
    others.insert(
        1,
        other(
            "Bo",
            1,
            Presence {
                view: Some(On { kind: "3d".into(), of: None }),
                cursor: Some(P2(5.0, 5.0)),
                selection: vec![guid(walls[1])],
                ..Presence::default()
            },
        ),
    );
    let marks = marks(&others, m, &here, &[(0.0, 2, vec![walls[2]])]);
    assert_eq!(marks.lit.get(&walls[0]), Some(&0), "Ana's selection in Ana's colour");
    assert_eq!(marks.lit.get(&walls[1]), Some(&1), "Bo's selection is lit in a plan too");
    assert_eq!(marks.lit.get(&walls[2]), Some(&2), "what was changed lately, in the colour of whoever changed it");
    assert_eq!(marks.pointers, vec![("Ana".to_string(), 0, P2(1000.0, 2000.0))], "only Ana points at this plan");
    assert_eq!(super::marks(&BTreeMap::new(), m, &here, &[]), Marks::default(), "alone, nothing is marked");
}

#[test]
fn a_window_in_no_session_has_none_of_it_and_its_prefs_are_made_safe() {
    let state = State::default();
    assert!(state.live.is_none() && others_of(&state.live).is_none() && state.joining.is_none() && !state.discover);
    let p = Prefs::default();
    assert!(p.name.chars().count() <= MAX_NAME && p.addr == "0.0.0.0" && p.port == PORT && p.edit && p.knocks);
    assert_eq!(state.name.text, p.name, "the name box starts as the pref says");
}
