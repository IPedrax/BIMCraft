//! The table of where each tool works (`tool_views.rs`): every tool, in every kind of view.
use super::*;
use crate::Status;
use crate::tool_views::{DRAFTING, LEVEL, NOTHING_HERE, PLANS, SHEETS, SPACE, Views, views};
use bimcraft_core::curtain::GridWay;

const HOUSE: &str = r#"family {"name": "Band", "category": "profile", "types": {"Small": {}}, "profile": [{"start": [0, 0], "end": [100, 0]}, {"start": [100, 0], "end": [100, 200]}, {"start": [100, 200], "end": [0, 200]}, {"start": [0, 200], "end": [0, 0]}]}
wall {"points": [[0,0],[8000,0],[8000,6000],[0,6000]], "closed": true, "height": 3000}
roof {"boundary": [[-500, -500], [8500, -500], [8500, 6500], [-500, 6500]], "slope": 30}
type {"category":"wall","name":"Glass","curtain":{"columns":{"segments":[1000]},"rows":{"segments":[1500]}}}
wall {"points": [[0,9000],[8000,9000]], "height": 3000, "type": "Glass"}
elevation {"at": [4000, -4000], "facing": "south"}
drafting_view {"name": "Detail"}
sheet {"name": "Plans", "number": "A1"}"#;

fn member() -> crate::framing_ui::MemberPlacement {
    let word = String::new;
    let (role, material, elevation) = (word(), word(), word());
    let (width, depth, plies) = ("38".into(), "235".into(), "1".into());
    crate::framing_ui::MemberPlacement { system: None, host: None, role, width, depth, plies, material, elevation, start: None }
}

/// Every tool there is, as its button starts it.
fn every(wall: Id, roof: Id, glass: Id) -> Vec<Tool> {
    let o = P2(0.0, 0.0);
    vec![
        Tool::Modify,
        Tool::PickNewHost,
        Tool::Wall(vec![]),
        Tool::Door,
        Tool::DormerCut,
        Tool::AlignMaterial,
        Tool::Connection(None),
        Tool::CeilingSlopes(None),
        Tool::Window,
        Tool::WallSweep,
        Tool::WallReveal,
        Tool::Fascia,
        Tool::Gutter,
        Tool::Soffit,
        Tool::Downspout,
        Tool::SweepReturns { wall, sweep: 0 },
        Tool::SweepWalls { wall, sweep: 0 },
        Tool::FasciaSegments { roof, fascia: 0 },
        Tool::Room,
        Tool::RoomSeparator(None),
        Tool::Area,
        Tool::AreaWalls,
        Tool::Level,
        Tool::Grid(None),
        Tool::RevisionRegion(None),
        Tool::ScopeBox(None),
        Tool::ReferencePlane(None),
        Tool::Move(None),
        Tool::CurtainGrid { wall: glass, way: GridWay::Vertical },
        Tool::CurtainGrid { wall: glass, way: GridWay::Horizontal },
        Tool::CurtainSegment { wall: glass },
        Tool::Copy(None),
        Tool::Paste,
        Tool::PickLevel,
        Tool::Rotate { centre: o, start: None, place: false },
        Tool::RotateNorth { centre: o, start: None, place: false },
        Tool::SpecifyPoint,
        Tool::ExportRegion(None),
        Tool::Acquire,
        Tool::Scale(crate::scale::Step::First),
        Tool::Array(crate::array::Step::First),
        Tool::Mirror { draw: false, start: None },
        Tool::Align(None),
        Tool::Trim(None),
        Tool::TrimTo { boundary: None, many: false },
        Tool::Vertex { delete: false },
        Tool::Split,
        Tool::CutGeometry { uncut: false, target: None },
        Tool::JoinGeometry { mode: crate::JoinMode::Join, first: None },
        Tool::Offset,
        Tool::Demolish,
        Tool::Linework,
        Tool::DetailGroup,
        Tool::ModelGroup,
        Tool::RepeatingDetail(None),
        Tool::Paint,
        Tool::Unpaint,
        Tool::Dimension(DimMode::Auto, vec![]),
        Tool::Angular(vec![]),
        Tool::Round(DimKind::Radial, vec![]),
        Tool::Text,
        Tool::Table,
        Tool::Legend,
        Tool::GraphicLegend,
        Tool::NoteBlock,
        Tool::Spot,
        Tool::SpotSlope,
        Tool::SpotCoordinate(None),
        Tool::NorthArrow,
        Tool::Measure(None),
        Tool::LabelContours(roof, None),
        Tool::GroundHeight,
        Tool::InterpolatePoint(roof, vec![]),
        Tool::Grade(roof, None),
        Tool::Excavate(roof, vec![]),
        Tool::CurbEdges(false),
        Tool::AnalysisLegend,
        Tool::IrrigationLegend,
        Tool::Tag,
        Tool::MaterialTag,
        Tool::Keynote,
        Tool::FramingCallout(None),
        Tool::FramingTag,
        Tool::Section(None),
        Tool::DetailView(None),
        Tool::Elevation,
        Tool::Camera(None),
        Tool::Column,
        Tool::Run("beam", None),
        Tool::Run("pipe", None),
        Tool::ConnectInto(wall),
        Tool::Member(member()),
        Tool::Truss(None),
        Tool::TrussRun([P2(0.0, 0.0), P2(1000.0, 0.0)]),
        Tool::Stand("footing"),
        Tool::Component,
        Tool::Fixture(crate::mep::FIXTURES[0].key),
        Tool::Fixture("hanger"),
        Tool::Stair(vec![]),
        Tool::Ramp(vec![]),
        Tool::Railing(vec![]),
        Tool::Roof,
        Tool::ExtrusionRoof(vec![]),
        Tool::Dormer,
        Tool::RoofEdge { slopes: true },
        Tool::JoinRoofs,
        Tool::Attach,
        Tool::Floor,
        Tool::Ceiling,
        Tool::Shaft(None),
        Tool::Mass(vec![]),
        Tool::DetailLine(vec![]),
        Tool::SlopeArrow(None),
        Tool::ModifySubElements,
        Tool::AddPoint,
        Tool::AddRemovePoint,
        Tool::AddSplitLine(None),
        Tool::ToposolidPoints { points: vec![], undo: false },
        Tool::SketchLine(vec![]),
        Tool::SketchPick,
        Tool::SketchPickRoof,
        Tool::PatternCorner(None),
    ]
}

/// The kinds of view, each with one of [`HOUSE`].
fn sheets(h: &Harness<BimApp>) -> Vec<(Views, Sheet)> {
    let level = h.state().session.model.levels()[0].0;
    vec![
        (PLANS, Sheet::Plan(level)),
        (PLANS, Sheet::Ceiling(level)),
        (LEVEL, Sheet::Section(ids(h, "elevation")[0])),
        (SPACE, Sheet::View3D),
        (DRAFTING, Sheet::Drafting(ids(h, "drafting")[0])),
        (SHEETS, Sheet::Paper(ids(h, "sheet")[0])),
    ]
}

#[test]
fn the_list_these_tests_run_over_has_every_tool() {
    let source = include_str!("../lib.rs");
    // To the closing brace, whichever line ends the file was checked out with.
    let body = source.split_once("pub enum Tool {").unwrap().1.split_once("\n}").unwrap().0;
    // A variant's line is one step in and starts with a capital.
    let named = body.lines().filter(|l| l.starts_with("    ") && l[4..].starts_with(|c: char| c.is_ascii_uppercase())).count();
    let mut listed: Vec<_> = every(1, 2, 3).iter().map(std::mem::discriminant).collect();
    listed.dedup();
    assert_eq!(listed.len(), named, "a new tool goes in `every` too");
}

#[test]
fn every_tools_prompt_and_click_say_what_the_table_says_in_every_view() {
    let mut h = wide(HOUSE);
    let (wall, roof) = (ids(&h, "wall")[0], ids(&h, "roof")[0]);
    // What Modify | Wall Sweeps' tools and | Fascias' work on.
    h.state_mut().run("wall_sweep", json!({"walls": [wall], "profile": "Band", "type": "Small", "height": 1000})).unwrap();
    h.state_mut().run("fascia", json!({"roof": roof, "edges": [0]})).unwrap();
    let glass = ids(&h, "wall")[4];
    let tools = every(wall, roof, glass);
    let mut wrong = Vec::new();
    let model = (*h.state().session.model).clone();
    for (kind, sheet) in sheets(&h) {
        h.state_mut().open_sheet(sheet);
        h.run();
        let middle = if kind == SPACE { h.state().orbit.rect } else { h.state().canvas.rect }.center();
        for tool in &tools {
            let what = format!("{tool:?} in {sheet:?}");
            h.state_mut().sketch = None;
            h.state_mut().tool = tool.clone();
            h.state_mut().status = Status::default();
            let elsewhere = h.state().tool_elsewhere(sheet);
            assert_eq!(elsewhere.is_none(), views(h.state()).has(kind), "{what}");
            // A sketch tool with no sketch has no prompt of its own.
            assert_eq!(h.state().prompt() == elsewhere.unwrap_or("-"), elsewhere.is_some(), "{what}: {}", h.state().prompt());
            assert!(elsewhere.is_some() || !h.state().prompt().contains("open one from"), "{what}: {}", h.state().prompt());
            // In plans one match over every tool takes the clicks; elsewhere those that aren't placed fall through.
            if elsewhere.is_none() && kind == PLANS || matches!(tool, Tool::Level) {
                continue;
            }
            click_at(&mut h, middle);
            let said = h.state().status.text.clone();
            // These need a sketch, or a floor or a roof selected, to have anything to click on.
            let idle = matches!(
                tool,
                Tool::SketchLine(_)
                    | Tool::SketchPick
                    | Tool::SketchPickRoof
                    | Tool::Vertex { .. }
                    | Tool::JoinRoofs
                    | Tool::ModifySubElements
                    | Tool::AddPoint
                    | Tool::AddRemovePoint
                    | Tool::AddSplitLine(_)
            );
            let right = match elsewhere {
                Some(text) => said == text && h.state().tool == *tool,
                None => idle || said != NOTHING_HERE,
            };
            if !right {
                wrong.push(format!("{what}: {said:?}, then {:?}", h.state().tool));
            }
            if elsewhere.is_none() {
                h.state_mut().session.reset(model.clone(), None);
                h.key_press(egui::Key::Escape);
                h.run();
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn opening_a_view_keeps_the_tool_that_works_there_and_says_why_another_ended() {
    let mut h = wide(HOUSE);
    let views = sheets(&h);
    let (plan, elevation, space) = (views[0].1, views[2].1, views[3].1);
    let open = |h: &mut Harness<BimApp>, sheet: Sheet| {
        h.state_mut().open_sheet(sheet);
        h.run();
    };
    open(&mut h, plan);
    h.state_mut().set_tool(Tool::Door);
    open(&mut h, space);
    assert_eq!(h.state().tool, Tool::Door);
    open(&mut h, elevation);
    assert_eq!(h.state().tool, Tool::Door);
    h.state_mut().set_tool(Tool::Modify);
    open(&mut h, plan);
    h.state_mut().set_tool(Tool::Column);
    open(&mut h, elevation);
    assert_eq!(h.state().tool, Tool::Modify);
    assert_eq!(h.state().status.text, "This tool works in plan and 3D views: open one from the Project Browser.");
    assert!(!h.state().status.error, "a word, not a failure");
}
