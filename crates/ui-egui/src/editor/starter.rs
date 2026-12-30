//! The door and window starters and their hosted openings.
use super::{CENTER_FRONT_BACK, CENTER_LEFT_RIGHT, Category, Expr, Family, Form, PlaneRef, REF_LEVEL, RefPlane, t};
use bimcraft_core::family::{Cuts, DimKind, DimRef, DimView, FamilyDimension, HEIGHT, WIDTH, sketch::profile_lines};
use bimcraft_core::ids::Guid;
use bimcraft_core::model::Lock;
use bimcraft_core::units::Units;
use serde_json::json;

fn rectangle(corners: [[Expr; 2]; 4], from: Expr, to: Expr) -> Form {
    let mut sketch = profile_lines(&corners);
    for line in &mut sketch {
        line.guid = Guid::new();
    }
    Form { guid: Guid::new(), sketch, from, to, ..Form::default() }
}

pub(super) fn hosted(category: Category, units: Units) -> Family {
    let length = |name: &str, value: f64| json!({"name": name, "value": value});
    let feet = units.imperial();
    let size = |metric: f64, inches: f64| if feet { inches * 25.4 } else { metric };
    let block = |x: [&str; 2], y: [&str; 2], z: [&str; 2]| json!({"profile": [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]], "from": z[0], "to": z[1]});
    let flip = |way: &str, at: [&str; 2]| json!({"flip": {"way": way, "at": at}});
    let door = category == Category::Door;
    let (width, height) = (size(900.0, 36.0), if door { size(2100.0, 80.0) } else { size(1200.0, 48.0) });
    let name = if feet { format!("{} x {}", units.with_unit(width), units.with_unit(height)) } else { "900".into() };
    let definition = json!({"category": category, "parameters": [length("Width", width), length("Height", height), length("Sill Height", if door { 0.0 } else { size(900.0, 36.0) })],
           "types": {name: {}},
           "forms": [block(["-Width / 2", "-Width / 2 + 50"], ["-Wall Thickness / 2", "Wall Thickness / 2"], ["0", "Height"]),
                     block(["Width / 2 - 50", "Width / 2"], ["-Wall Thickness / 2", "Wall Thickness / 2"], ["0", "Height"]),
                     block(["-Width / 2 + 50", "Width / 2 - 50"], ["-20", "20"], ["0", "Height - 50"])],
           "symbols": [flip("hand", ["0", if category == Category::Door { "Wall Thickness / 2 + 150" } else { "-Wall Thickness / 2 - 150" }]),
                       flip("facing", ["Width / 4", "0"])]});
    let mut family: Family = serde_json::from_value(definition).unwrap_or_default();
    let half = width / 2.0;
    let mut plane = |name: &str, start, end, up| {
        let guid = Guid::new();
        family.planes.push(RefPlane {
            id: 0,
            guid,
            name: name.into(),
            start,
            end,
            up,
            pinned: false,
            reference: Default::default(),
            defines_origin: false,
            subcategory: None,
            level: false,
            pivot: None,
            turned: None,
        });
        DimRef::Plane(guid)
    };
    let left = plane(t("Left"), [-half, -1500., 0.], [-half, 1500., 0.], [0., 0., 1.]);
    let right = plane(t("Right"), [half, -1500., 0.], [half, 1500., 0.], [0., 0., 1.]);
    let head = plane(t("Head"), [-1500., 0., height], [1500., 0., height], [0., 1., 0.]);
    let floor = DimRef::Plane(REF_LEVEL);
    let bottom = if !door {
        let sill = plane(t("Sill"), [-1500., 0., 0.], [1500., 0., 0.], [0., 1., 0.]);
        family.dimensions.push(alignment(floor, sill, [1300., 0., 0.]));
        sill
    } else {
        floor
    };
    family.dimensions.extend([
        FamilyDimension { label: Some(WIDTH.into()), ..dimension(DimView::Plan, vec![left, right], [0., -1300., 0.]) },
        FamilyDimension { equal: true, ..dimension(DimView::Plan, vec![left, DimRef::Plane(CENTER_LEFT_RIGHT), right], [0., -1600., 0.]) },
        FamilyDimension { label: Some(HEIGHT.into()), ..dimension(DimView::Front, vec![bottom, head], [-1700., 0., height / 2.]) },
    ]);

    // On Center (Front/Back) the profile rises from the sill and extrusion depth runs toward the interior wall face.
    let corners = [[-half, 0.], [half, 0.], [half, height], [-half, height]];
    // The wall curves away from the tangent at insertion. Give the cutter room to reach the face near either jamb.
    let mut void = rectangle(
        corners.map(|p| p.map(Expr::Number)),
        Expr::Formula("-Wall Thickness / 2 - 100".into()),
        Expr::Formula("Wall Thickness / 2 + 100".into()),
    );
    void.host = PlaneRef::Plane(CENTER_FRONT_BACK);
    void.void = true;
    void.cuts = Some(Cuts::Host);
    for (reference, line, at) in
        [(left, 3, [-half, 0., height / 2.]), (right, 1, [half, 0., height / 2.]), (bottom, 0, [0., 0., 0.]), (head, 2, [0., 0., height])]
    {
        family.dimensions.push(alignment(reference, DimRef::Sketch(void.guid, void.sketch[line].guid), at));
    }
    family.forms.push(void);
    family
}

fn dimension(view: DimView, refs: Vec<DimRef>, at: [f64; 3]) -> FamilyDimension {
    FamilyDimension {
        id: 0,
        guid: Guid::new(),
        pinned: false,
        view,
        refs,
        at,
        label: None,
        locked: Vec::new(),
        equal: false,
        alignment: false,
        kind: DimKind::Aligned,
    }
}

fn alignment(reference: DimRef, target: DimRef, at: [f64; 3]) -> FamilyDimension {
    FamilyDimension {
        locked: vec![Lock { segment: 0, length: 0. }],
        alignment: true,
        ..dimension(DimView::Front, vec![reference, target], at)
    }
}
