use bimcraft_core::engine::Session;
use bimcraft_core::geom::P2;
use bimcraft_core::ids::Id;
use bimcraft_core::{render, sheet};
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, args: Value) -> Result<Value, String> {
    s.execute(command, &args).map_err(|err| format!("{command} {args}: {err}"))
}

fn id(reply: &Value) -> Result<Id, String> {
    reply["id"].as_u64().ok_or_else(|| format!("missing id in {reply}"))
}

fn shaft(drawing: &render::Drawing, owner: Id, at: (f32, f32)) -> Result<[(f32, f32); 2], String> {
    drawing
        .prims
        .iter()
        .zip(&drawing.owners)
        .find_map(|(prim, &id)| match prim {
            render::Prim::Line { pts, .. } if id == Some(owner) => match pts.as_slice() {
                [a, b] if (a.0 - at.0).hypot(a.1 - at.1) < 0.1 => Some([*a, *b]),
                _ => None,
            },
            _ => None,
        })
        .ok_or_else(|| format!("missing arrow shaft at {at:?} for {owner}"))
}

fn assert_direction([a, b]: [(f32, f32); 2], clockwise: f32) {
    let delta = (b.0 - a.0, a.1 - b.1);
    assert!(delta.0.hypot(delta.1) > 1.0, "{delta:?}");
    assert!((delta.0.atan2(delta.1).to_degrees() - clockwise).abs() < 0.1, "{delta:?}, wanted {clockwise} degrees");
}

#[test]
fn north_arrow_points_to_true_north_in_the_plan_and_the_exported_sheet() -> Result<(), String> {
    let mut s = Session::new();
    run(&mut s, "wall", json!({"points": [[0, 0], [6000, 0], [6000, 4000]]}))?;
    run(&mut s, "location", json!({"name": "Internal", "angle": 30}))?;
    let at = P2(2000.0, 2000.0);
    let plan = s.model.levels()[0].0;
    let arrow = id(&run(&mut s, "north_arrow", json!({"at": at, "view": plan}))?)?;
    let other = s.model.levels()[1].0;
    assert!(!render::plan(&s.model, other, 800, 600).owners.contains(&Some(arrow)));

    let sheet = id(&run(&mut s, "sheet", json!({}))?)?;
    let viewport = id(&run(&mut s, "place", json!({"sheet": sheet, "view": plan}))?)?;
    let dir = tempfile::tempdir().map_err(|err| err.to_string())?;
    for (orientation, angle) in [("project_north", 30.0), ("true_north", 0.0)] {
        run(&mut s, "graphics", json!({"view": plan, "orientation": orientation}))?;
        let drawing = render::plan(&s.model, plan, 800, 600);
        let stroke = shaft(&drawing, arrow, drawing.view.px(at))?;
        assert_direction(stroke, angle);
        assert_eq!(drawing.pick(stroke[1], 2.0), Some(arrow));

        let (frame, offset) = sheet::frame(&s.model, viewport).ok_or("missing viewport frame")?;
        let base = frame.px(at);
        let page = sheet::draw(&s.model, sheet).ok_or("missing sheet drawing")?;
        let stroke = shaft(&page, viewport, (base.0 + offset.0, base.1 + offset.1))?;
        assert_direction(stroke, angle);
        let path = dir.path().join(format!("{orientation}.svg"));
        run(&mut s, "export", json!({"format": "svg", "view": sheet, "path": path}))?;
        let svg = std::fs::read_to_string(path).map_err(|err| err.to_string())?;
        let [a, b] = stroke;
        let svg_shaft = format!("d=\"M{:.1} {:.1} L{:.1} {:.1}\"", a.0, a.1, b.0, b.1);
        assert!(svg.contains(&svg_shaft), "missing {orientation} arrow in the exported SVG: {svg_shaft}");
    }

    run(&mut s, "graphics", json!({"view": plan, "orientation": "project_north"}))?;
    run(&mut s, "location", json!({"name": "Second site", "angle": -40, "activate": true}))?;
    let drawing = render::plan(&s.model, plan, 800, 600);
    assert_direction(shaft(&drawing, arrow, drawing.view.px(at))?, -40.0);
    Ok(())
}

#[test]
fn north_arrow_rejects_a_sheet_as_its_host_view() -> Result<(), String> {
    let mut s = Session::new();
    let sheet = id(&run(&mut s, "sheet", json!({}))?)?;
    let err = s.execute("north_arrow", &json!({"view": sheet, "at": [0, 0]})).expect_err("a sheet cannot host a north arrow");
    assert!(err.contains("place a north arrow in a plan"), "{err}");
    Ok(())
}

#[test]
fn north_arrows_persist_and_follow_their_plan_when_duplicated_or_deleted() -> Result<(), String> {
    let mut s = Session::new();
    let plan = s.model.levels()[0].0;
    let arrow = id(&run(&mut s, "north_arrow", json!({"at": [1200, 2100], "view": plan}))?)?;
    let copied = id(&run(&mut s, "duplicate_view", json!({"view": plan, "mode": "detailing"}))?)?;
    let dir = tempfile::tempdir().map_err(|err| err.to_string())?;
    let path = dir.path().join("north.bimc");
    run(&mut s, "save", json!({"path": path}))?;
    let mut reopened = Session::new();
    run(&mut reopened, "open", json!({"path": path}))?;
    let at = P2(1200.0, 2100.0);
    let original = render::plan(&reopened.model, plan, 800, 600);
    shaft(&original, arrow, original.view.px(at))?;
    let copy = render::plan(&reopened.model, copied, 800, 600);
    let copied_arrow = copy.pick(copy.view.px(at), 2.0).ok_or("missing arrow in copied plan")?;
    assert_ne!(copied_arrow, arrow);
    shaft(&copy, copied_arrow, copy.view.px(at))?;
    run(&mut reopened, "delete", json!({"ids": [copied]}))?;
    assert!(!reopened.model.elements.contains_key(copied_arrow));
    assert!(reopened.model.elements.contains_key(arrow));
    Ok(())
}
