//! The railing types of the starter library that a new project doesn't start with: guards with a handrail for public stairs, and
//! handrails for walls, wide stairs and ramps. Sizes a designer would start from, each to be changed; what a building code
//! asks is in its data, and `code_check` compares.

use crate::language::Language;
use crate::model::{
    AtPosts, Bracket, BracketTo, Material, Model, PanelPart, PartShape, Pattern, PostKind, PostPart, RailEnd, RailPart, RailRole,
    RailingType, RunOn, Transition, WireMesh,
};
use crate::texture::Texture;

pub const PICKETS: &str = "Guard with Handrail - Pickets";
pub const GLASS: &str = "Guard with Handrail - Glass";
pub const MESH: &str = "Guard with Handrail - Wire Mesh";
pub const PERFORATED: &str = "Guard with Handrail - Perforated Panels";
pub const PIPE: &str = "Pipe Railing - Three Rails";
pub const WALL: &str = "Wall Handrail";
pub const MIDDLE: &str = "Middle Handrail";
pub const RAMP: &str = "Ramp Handrail with Curb";
/// All of them, and the material only they are made of.
pub const TYPES: [&str; 8] = [PICKETS, GLASS, MESH, PERFORATED, PIPE, WALL, MIDDLE, RAMP];
pub const PERFORATED_METAL: &str = "Perforated Metal";

/// Inches, in millimetres.
const INCH: f64 = 25.4;
const GUARD: f64 = 42.0 * INCH;
const HAND: f64 = 36.0 * INCH;
/// The pipe a hand holds, and how far its middle stands from what carries it.
const PIPE_SIZE: f64 = 1.5 * INCH;
const OFF: f64 = 3.0 * INCH;
/// The posts' section, and how far apart they are at most.
const POST: f64 = 1.5 * INCH;
const BAY: f64 = 48.0 * INCH;
/// How far the bottom rail stands off the floor and the steps' nosings: near enough that no 6 inch ball gets in at a step's corner.
const LOW: f64 = 1.0 * INCH;

const TOP_RAIL: &str = "Top Rail";
const BOTTOM_RAIL: &str = "Bottom Rail";
const HANDRAIL: &str = "Handrail";

/// What they are made of, in the library's own words.
const METAL: &str = "Metal";

fn metal() -> String {
    METAL.into()
}

fn rail(name: &str, size: f64, height: f64) -> RailPart {
    RailPart { name: name.into(), width: size, depth: size, height, material: metal(), ..RailPart::default() }
}

/// The rail a hand holds, turned round its corners, running on past the stair and ending as `ends` says.
fn hand(ends: RailEnd) -> RailPart {
    RailPart {
        shape: PartShape::Circle,
        depth: 0.0,
        role: RailRole::Handrail,
        corner: 2.0 * PIPE_SIZE,
        bend: 2.0 * PIPE_SIZE,
        run_on: Some(RunOn { top: 12.0 * INCH, bottom: 1.0, ends }),
        ..rail(HANDRAIL, PIPE_SIZE, HAND)
    }
}

fn post(top: &str) -> PostPart {
    PostPart {
        name: "Post".into(),
        kind: PostKind::Post,
        width: POST,
        depth: POST,
        spacing: BAY,
        top: Some(top.into()),
        material: metal(),
        ..PostPart::default()
    }
}

/// A guard with its handrail on brackets from the posts, on the stair's side.
fn guard() -> RailingType {
    let carried = RailPart {
        offset: -OFF,
        at_posts: AtPosts::Beside,
        bracket: Some(Bracket { material: metal(), ..Bracket::default() }),
        ..hand(RailEnd::Guard)
    };
    let top = RailPart { role: RailRole::Guard, extend_start: POST / 2.0, extend_end: POST / 2.0, ..rail(TOP_RAIL, POST, GUARD) };
    RailingType {
        height: GUARD,
        rails: vec![top, rail(BOTTOM_RAIL, POST, LOW + POST), carried],
        posts: vec![post(TOP_RAIL)],
        transition: Transition::Raised,
        ..RailingType::default()
    }
}

fn panel(thickness: f64, material: String) -> PanelPart {
    PanelPart { thickness, bottom: LOW + POST, top: Some(TOP_RAIL.into()), material, ..PanelPart::default() }
}

/// Puts them in `m`, the starter library.
pub(crate) fn add(m: &mut Model, language: Language) {
    let holes = Material {
        color: [150, 152, 158],
        cut: Pattern::Solid,
        surface: Pattern::Grid,
        transparency: 45,
        texture: Some(Texture::new(crate::texture::Kind::Metal)),
        ..Material::default()
    };
    m.materials.entry(PERFORATED_METAL.into()).or_insert(holes);

    let mut pickets = guard();
    pickets.posts.push(PostPart {
        name: "Picket".into(),
        kind: PostKind::Baluster,
        width: INCH / 2.0,
        depth: INCH / 2.0,
        spacing: 4.375 * INCH,
        bottom: Some(BOTTOM_RAIL.into()),
        top: Some(TOP_RAIL.into()),
        material: metal(),
        ..PostPart::default()
    });

    // The glass stands in a shoe at the floor and carries the cap and the handrail: no posts.
    let mut glass = guard();
    glass.posts.clear();
    for r in &mut glass.rails {
        match r.name.as_str() {
            BOTTOM_RAIL => {
                (r.name, r.width, r.depth, r.height) = ("Base Shoe".into(), 2.5 * INCH, 4.0 * INCH, 4.0 * INCH);
            }
            HANDRAIL => {
                if let Some(b) = &mut r.bracket {
                    b.spacing = BAY;
                }
            }
            _ => {}
        }
    }
    glass.panel = Some(PanelPart { bottom: INCH, ..panel(0.75 * INCH, language.word("Glass").into()) });

    let mesh = WireMesh { wire: 0.192 * INCH, across: 2.0 * INCH, up: 2.0 * INCH };
    let wires = RailingType { panel: Some(PanelPart { mesh: Some(mesh), ..panel(0.192 * INCH, metal()) }), ..guard() };
    let perforated = RailingType { panel: Some(panel(0.125 * INCH, PERFORATED_METAL.into())), ..guard() };

    let pipe = |name: &str, height: f64| RailPart { shape: PartShape::Circle, depth: 0.0, ..rail(name, PIPE_SIZE, height) };
    let round = |top: &str| PostPart { shape: PartShape::Circle, ..post(top) };
    let three = RailingType {
        height: GUARD,
        rails: vec![
            RailPart { role: RailRole::Guard, ..pipe(TOP_RAIL, GUARD) },
            pipe("Middle Rail", GUARD / 2.0),
            RailPart { depth: 4.0 * INCH, ..rail("Toe Board", 0.25 * INCH, 4.25 * INCH) },
        ],
        posts: vec![round(TOP_RAIL)],
        ..RailingType::default()
    };

    let to_wall = Bracket { to: BracketTo::Wall, spacing: BAY, reach: 2.25 * INCH, material: metal(), ..Bracket::default() };
    let wall = RailingType {
        height: HAND,
        rails: vec![RailPart { at_posts: AtPosts::Beside, bracket: Some(to_wall), ..hand(RailEnd::Wall) }],
        ..RailingType::default()
    };
    let middle = RailingType { height: HAND, rails: vec![hand(RailEnd::Floor)], posts: vec![round(HANDRAIL)], ..RailingType::default() };
    let curb = RailPart { depth: 4.0 * INCH, ..rail("Curb", 2.0 * INCH, 4.0 * INCH) };
    let ramp =
        RailingType { height: HAND, rails: vec![hand(RailEnd::Floor), curb], posts: vec![round(HANDRAIL)], ..RailingType::default() };

    let mut all = [pickets, glass, wires, perforated, three, wall, middle, ramp];
    // The library's metal by its name in this language.
    let named = language.word("Metal").to_string();
    for t in &mut all {
        let rails = t.rails.iter_mut().flat_map(|r| r.bracket.as_mut().map(|b| &mut b.material).into_iter().chain([&mut r.material]));
        let panel = t.panel.as_mut().map(|p| &mut p.material);
        for made_of in rails.chain(t.posts.iter_mut().map(|p| &mut p.material)).chain(panel) {
            if *made_of == METAL {
                made_of.clone_from(&named);
            }
        }
    }
    m.types.railing.extend(TYPES.into_iter().map(String::from).zip(all));
}
