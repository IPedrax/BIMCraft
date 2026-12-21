//! LandXML through commands: surfaces read as toposurfaces and written again ([LandXML](../../../docs/areas/landxml.md)).
//! Every file here is written in the test: none is a real project's.

use serde_json::{Value, json};

use crate::engine::Session;
use crate::model::{Element, Id};
use crate::site::toposurface::Toposurface;

fn run(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn refused(s: &mut Session, id: &str, p: Value) -> String {
    let before = run(s, "elements", json!({}));
    let e = match s.execute(id, &p) {
        Ok(v) => panic!("{id} was taken: {v}"),
        Err(e) => e,
    };
    assert_eq!(run(s, "elements", json!({})), before, "{id} refused, but the project changed");
    e
}

fn surface_of(s: &Session, id: &Value) -> Toposurface {
    match s.model.elements.get(id.as_u64().unwrap_or_default() as Id) {
        Some(Element::Toposurface(t)) => t.clone(),
        other => panic!("{id} is no toposurface: {other:?}"),
    }
}

/// A LandXML file of `units` (the `<Units>` child, whole) holding `body`.
fn landxml(units: &str, body: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\" version=\"1.2\" date=\"2026-01-01\" \
         time=\"00:00:00\" language=\"English\" readOnly=\"false\">\n<Units>{units}</Units>\n{body}\n</LandXML>"
    )
}

const METRES: &str = "<Metric linearUnit=\"meter\" areaUnit=\"squareMeter\" volumeUnit=\"cubicMeter\"/>";

/// A tent: a 20 m (east) by 10 m (north) rectangle at 100 m, rising to 103 m at its middle. Northing first, ids out of
/// order and not from 1, one face marked invisible.
fn tent() -> String {
    landxml(
        METRES,
        "<CoordinateSystem name=\"SIRGAS 2000 / UTM zone 23S\" epsgCode=\"31983\"/>
         <Surfaces><Surface name=\"EG\">
           <SourceData><Breaklines><Breakline brkType=\"standard\"><PntList3D>5000 1000 100 5005 1010 103 5010 1020 100</PntList3D></Breakline></Breaklines></SourceData>
           <Definition surfType=\"TIN\">
             <Pnts>
               <P id=\"10\">5000.000 1000.000 100.000</P>
               <P id=\"20\">5000.000 1020.000 100.000</P>
               <P id=\"30\">5010.000 1020.000 100.000</P>
               <P id=\"40\">5010.000 1000.000 100.000</P>
               <P id=\"7\">5005.000 1010.000 103.000</P>
             </Pnts>
             <Faces>
               <F>10 20 7</F>
               <F>20 30 7</F>
               <F i=\"1\">10 20 30</F>
               <F>30 40 7</F>
               <F>40 10 7</F>
             </Faces>
           </Definition>
         </Surface></Surfaces>",
    )
}

#[test]
fn a_landxml_tin_comes_in_with_its_faces_and_northing_first() {
    let mut s = Session::new();
    // By its own coordinates: easting is x, northing is y.
    let r = run(&mut s, "landxml_import", json!({"text": tent(), "position": "origin"}));
    assert_eq!(r["names"], json!(["EG"]));
    assert_eq!(r["units"], "meter");
    assert_eq!(r["crs"]["epsg"], "31983");
    assert_eq!(r["crs"]["name"], "SIRGAS 2000 / UTM zone 23S");
    let row = &r["surfaces"][0];
    assert_eq!((row["name"].clone(), row["surface"].clone(), row["category"].clone()), (json!("EG"), json!("EG"), json!("toposurface")));
    assert_eq!((row["points"].clone(), row["faces"].clone(), row["invisible"].clone()), (json!(5), json!(4), json!(1)));
    assert_eq!(row["made_from"], "tin");
    assert_eq!(row["area_m2"], 200.0);
    assert_eq!(row["top"], json!([100_000.0, 103_000.0]));
    let t = surface_of(&s, &row["id"]);
    assert_eq!(t.source, "landxml:EG");
    // 20 m along x (east), 10 m along y (north): northing came first in the file.
    assert_eq!(t.points[0], [1_000_000.0, 5_000_000.0, 100_000.0]);
    assert_eq!(t.points[1], [1_020_000.0, 5_000_000.0, 100_000.0]);
    assert_eq!(t.points[4], [1_010_000.0, 5_005_000.0, 103_000.0]);
    // Its faces as the file has them, by the points' places, the invisible one left out.
    assert_eq!(t.triangles, vec![[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]);
    // Its breakline runs through three of its points.
    assert_eq!(t.breaklines, vec![vec![0, 4, 2]]);
    // By its middle, the default: on the origin, its lowest point on the level.
    let r = run(&mut s, "landxml_import", json!({"text": tent()}));
    let t = surface_of(&s, &r["surfaces"][0]["id"]);
    assert_eq!(t.points[0], [-10_000.0, -5_000.0, 0.0]);
    assert_eq!(t.points[4], [0.0, 0.0, 3000.0]);
    assert_eq!(r["moved"], json!([-1_010_000.0, -5_005_000.0, -100_000.0]));
    assert_eq!(r["surfaces"][0]["name"], "EG 2", "a second of the name takes the next");
    // As a toposolid: ground to edit, no toposurface kept.
    let before = s.model.toposurfaces().count();
    let r = run(&mut s, "landxml_import", json!({"text": tent(), "as": "toposolid"}));
    assert_eq!(r["surfaces"][0]["category"], "toposolid");
    assert_eq!(s.model.toposurfaces().count(), before);
    let ground = r["surfaces"][0]["id"].as_u64().unwrap();
    assert!(matches!(s.model.elements.get(ground as Id), Some(Element::Toposolid(_))));
    let z = run(&mut s, "ground_at", json!({"at": [0, 0], "id": ground}))["points"][0]["z"].as_f64().unwrap();
    assert!((z - 3000.0).abs() < 0.02, "{z}");
}

#[test]
fn feet_and_us_survey_feet_convert_exactly() {
    let body = "<Surfaces><Surface name=\"S\"><Definition surfType=\"TIN\">
        <Pnts><P id=\"1\">0 0 0</P><P id=\"2\">0 100 0</P><P id=\"3\">3937 0 10</P></Pnts>
        <Faces><F>1 2 3</F></Faces></Definition></Surface></Surfaces>";
    let mut s = Session::new();
    // The international foot is 304.8 mm.
    let feet = landxml("<Imperial linearUnit=\"foot\" areaUnit=\"squareFoot\" volumeUnit=\"cubicYard\"/>", body);
    let r = run(&mut s, "landxml_import", json!({"text": feet, "position": "origin"}));
    assert_eq!(r["units"], "foot");
    let t = surface_of(&s, &r["surfaces"][0]["id"]);
    assert_eq!(t.points[1], [30_480.0, 0.0, 0.0]);
    assert_eq!(t.points[2], [0.0, 3937.0 * 304.8, 3048.0]);
    // The US survey foot is 1200/3937 m: 3937 of them are 1200 m to the last digit.
    let survey = landxml("<Imperial linearUnit=\"USSurveyFoot\" areaUnit=\"squareFoot\" volumeUnit=\"cubicYard\"/>", body);
    let r = run(&mut s, "landxml_import", json!({"text": survey, "position": "origin"}));
    let t = surface_of(&s, &r["surfaces"][0]["id"]);
    assert_eq!(t.points[2][1], 1_200_000.0);
    assert!((t.points[1][0] - 30_480.060_960_121_92).abs() < 1e-6, "{}", t.points[1][0]);
    // Millimetres, and a unit that is none.
    let mm = landxml("<Metric linearUnit=\"millimeter\" areaUnit=\"squareMeter\" volumeUnit=\"cubicMeter\"/>", body);
    let r = run(&mut s, "landxml_import", json!({"text": mm, "position": "origin"}));
    assert_eq!(surface_of(&s, &r["surfaces"][0]["id"]).points[1], [100.0, 0.0, 0.0]);
    let odd = landxml("<Metric linearUnit=\"furlong\" areaUnit=\"squareMeter\" volumeUnit=\"cubicMeter\"/>", body);
    let e = refused(&mut s, "landxml_import", json!({"text": odd}));
    assert!(e.contains("`linearUnit` is `furlong`"), "{e}");
    // None named: metres, and said.
    let none = format!("<LandXML version=\"1.2\">{body}</LandXML>");
    let r = run(&mut s, "landxml_import", json!({"text": none, "position": "origin"}));
    assert_eq!(surface_of(&s, &r["surfaces"][0]["id"]).points[1], [100_000.0, 0.0, 0.0]);
    assert!(r["notes"][0].as_str().unwrap().contains("metres assumed"), "{}", r["notes"]);
}

#[test]
fn contours_only_surfaces_are_triangulated() {
    // Three square contours round a hill, 100, 101 and 102 m, and a spot on top at 102.5.
    let ring = |half: f64| {
        let c = 50.0;
        format!(
            "{} {} {} {} {} {} {} {} {} {}",
            c - half,
            c - half,
            c - half,
            c + half,
            c + half,
            c + half,
            c + half,
            c - half,
            c - half,
            c - half
        )
    };
    let body = format!(
        "<Surfaces><Surface name=\"Hill\"><SourceData>
           <Contours>
             <Contour elev=\"100\"><PntList2D>{}</PntList2D></Contour>
             <Contour elev=\"101\"><PntList2D>{}</PntList2D></Contour>
             <Contour elev=\"102\"><PntList2D>{}</PntList2D></Contour>
           </Contours>
           <DataPoints><PntList3D>50 50 102.5</PntList3D></DataPoints>
         </SourceData></Surface></Surfaces>",
        ring(30.0),
        ring(20.0),
        ring(10.0)
    );
    let mut s = Session::new();
    let r = run(&mut s, "landxml_import", json!({"text": landxml(METRES, &body), "position": "origin"}));
    let row = &r["surfaces"][0];
    assert_eq!(row["made_from"], "contours");
    assert_eq!(row["area_m2"], 3600.0);
    assert_eq!(row["top"], json!([100_000.0, 102_500.0]));
    let t = surface_of(&s, &row["id"]);
    let kept = s.model.toposurface_kept(&t);
    let at = |x: f64, y: f64| kept.height(crate::geom::P2(x * 1000.0, y * 1000.0)).unwrap();
    assert!((at(50.0, 50.0) - 102_500.0).abs() < 1e-6);
    // On a contour, its height; between two, between theirs.
    assert!((at(30.0, 50.0) - 101_000.0).abs() < 1e-6, "{}", at(30.0, 50.0));
    assert!((at(25.0, 50.0) - 100_500.0).abs() < 1.0, "{}", at(25.0, 50.0));
    // A surface with nothing to make it from is refused by its name.
    let empty = landxml(METRES, "<Surfaces><Surface name=\"Nothing\"/></Surfaces>");
    let e = refused(&mut s, "landxml_import", json!({"text": empty}));
    assert!(e.contains("surface `Nothing`") && e.contains("no faces, contours"), "{e}");
}

#[test]
fn a_face_naming_a_missing_point_is_refused_with_its_index() {
    let mut s = Session::new();
    let body = "<Surfaces><Surface name=\"Broken\"><Definition surfType=\"TIN\">
        <Pnts><P id=\"1\">0 0 0</P><P id=\"2\">0 10 0</P><P id=\"3\">10 0 1</P></Pnts>
        <Faces><F>1 2 3</F><F>1 3 99</F></Faces></Definition></Surface></Surfaces>";
    let e = refused(&mut s, "landxml_import", json!({"text": landxml(METRES, body)}));
    assert!(e.contains("surface `Broken`: face 1 names point `99`, which it has not"), "{e}");
    // A number that is none, a point of two numbers, a face of two.
    let e = refused(&mut s, "landxml_import", json!({"text": landxml(METRES, &body.replace("10 0 1", "10 NaN 1"))}));
    assert!(e.contains("is no number"), "{e}");
    let e = refused(&mut s, "landxml_import", json!({"text": landxml(METRES, &body.replace("10 0 1", "10 0"))}));
    assert!(e.contains("threes"), "{e}");
    let e = refused(&mut s, "landxml_import", json!({"text": landxml(METRES, &body.replace("1 3 99", "1 3"))}));
    assert!(e.contains("face 1 names fewer than three points"), "{e}");
    // Not LandXML, not XML, neither file nor text, both.
    let e = refused(&mut s, "landxml_import", json!({"text": "<gml/>"}));
    assert!(e.contains("not a LandXML file: its root is <gml>"), "{e}");
    let e = refused(&mut s, "landxml_import", json!({"text": "0 0 0\n1 1 1"}));
    assert!(e.contains("not XML"), "{e}");
    let e = refused(&mut s, "landxml_import", json!({}));
    assert!(e.contains("give `file`"), "{e}");
    let e = refused(&mut s, "landxml_import", json!({"file": "/nonexistent/terrain.xml"}));
    assert!(e.contains("/nonexistent/terrain.xml"), "{e}");
    // A surface asked for that the file has not.
    let e = refused(&mut s, "landxml_import", json!({"text": tent(), "surfaces": ["FG"]}));
    assert!(e.contains("no surface `FG` (it has: EG)"), "{e}");
    // Faces one over another: refused by the surface's name.
    let over = "<Surfaces><Surface name=\"Folded\"><Definition surfType=\"TIN\">
        <Pnts><P id=\"1\">0 0 0</P><P id=\"2\">0 10 0</P><P id=\"3\">10 0 1</P><P id=\"4\">2 2 5</P></Pnts>
        <Faces><F>1 2 3</F><F>1 2 4</F></Faces></Definition></Surface></Surfaces>";
    let e = refused(&mut s, "landxml_import", json!({"text": landxml(METRES, over)}));
    assert!(e.contains("surface `Folded` has triangles 0 and 1 overlapping in plan"), "{e}");
}

#[test]
fn a_document_type_is_refused_so_no_entity_expands() {
    let mut s = Session::new();
    // A billion laughs, cut short: the reader takes no document type at all.
    let bomb = "<?xml version=\"1.0\"?><!DOCTYPE LandXML [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;\">]>\
                <LandXML><Surfaces><Surface name=\"&b;\"/></Surfaces></LandXML>";
    let e = refused(&mut s, "landxml_import", json!({"text": bomb}));
    assert!(e.contains("not XML a LandXML reader takes"), "{e}");
    // Nor one naming a file of the machine.
    let outside =
        "<?xml version=\"1.0\"?><!DOCTYPE LandXML [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><LandXML><Project name=\"&x;\"/></LandXML>";
    let e = refused(&mut s, "landxml_import", json!({"text": outside}));
    assert!(e.contains("not XML a LandXML reader takes") && !e.contains("root:"), "{e}");
}

#[test]
fn shared_position_lands_at_the_sites_coordinates() {
    let mut s = Session::new();
    // The site: the project's origin at 1,000 m east, 5,000 m north and 100 m up.
    run(&mut s, "georeference", json!({"eastings": 1_000_000.0, "northings": 5_000_000.0, "height": 100_000.0}));
    let r = run(&mut s, "landxml_import", json!({"text": tent(), "position": "shared"}));
    let t = surface_of(&s, &r["surfaces"][0]["id"]);
    assert_eq!(t.points[0], [0.0, 0.0, 0.0]);
    assert_eq!(t.points[2], [20_000.0, 10_000.0, 0.0]);
    assert_eq!(t.points[4], [10_000.0, 5_000.0, 3000.0]);
    // With no site, Acquire sets one from the file: its middle lands on the origin.
    let mut s = Session::new();
    let r = run(&mut s, "landxml_import", json!({"text": tent(), "position": "shared", "acquire": true}));
    let t = surface_of(&s, &r["surfaces"][0]["id"]);
    assert_eq!(t.points[4], [0.0, 0.0, 3000.0]);
    assert_eq!((r["acquired"]["east"].clone(), r["acquired"]["north"].clone()), (json!(1_010_000.0), json!(5_005_000.0)), "{r}");
    assert_eq!(s.model.site().eastings, 1_010_000.0);
}

#[test]
fn alignments_and_parcels_are_reported_as_left_out() {
    let body = "<Alignments><Alignment name=\"Road A\" length=\"10\" staStart=\"0\"><CoordGeom/></Alignment><Alignment name=\"Road B\" length=\"5\" staStart=\"0\"><CoordGeom/></Alignment></Alignments>
        <Parcels><Parcel name=\"Lot 1\"/><Parcel name=\"Lot 2\"/><Parcel name=\"Lot 3\"/></Parcels>
        <PipeNetworks><PipeNetwork name=\"Storm\" pipeNetType=\"storm\"/></PipeNetworks>
        <CgPoints><CgPoint name=\"1\">1 2 3</CgPoint><CgPoint name=\"2\">4 5 6</CgPoint></CgPoints>
        <Surfaces>
          <Surface name=\"EG\"><SourceData><Boundaries><Boundary bndType=\"outer\" edgeTrim=\"true\"><PntList3D>0 0 0 0 10 0 10 0 0</PntList3D></Boundary></Boundaries></SourceData>
            <Definition surfType=\"TIN\"><Pnts><P id=\"1\">0 0 0</P><P id=\"2\">0 10 0</P><P id=\"3\">10 0 1</P></Pnts><Faces><F>1 2 3</F></Faces></Definition>
            <Watersheds/></Surface>
          <Surface name=\"FG\"><Definition surfType=\"TIN\"><Pnts><P id=\"1\">0 0 2</P><P id=\"2\">0 10 2</P><P id=\"3\">10 0 3</P></Pnts><Faces><F>1 2 3</F></Faces></Definition></Surface>
        </Surfaces>";
    let mut s = Session::new();
    let r = run(&mut s, "landxml_import", json!({"text": landxml(METRES, body), "position": "origin", "surfaces": ["FG"]}));
    assert_eq!(r["names"], json!(["EG", "FG"]));
    assert_eq!(r["surfaces"].as_array().unwrap().len(), 1);
    assert_eq!(r["surfaces"][0]["surface"], "FG");
    assert_eq!(r["left_out"], json!({"Alignment": 2, "Parcel": 3, "PipeNetwork": 1}));
    assert_eq!(r["cg_points"], 2);
    // Both, and what a surface holds besides its definition is counted too.
    let r = run(&mut s, "landxml_import", json!({"text": landxml(METRES, body), "position": "origin"}));
    assert_eq!(r["surfaces"].as_array().unwrap().len(), 2);
    assert_eq!(r["left_out"], json!({"Alignment": 2, "Boundaries": 1, "Parcel": 3, "PipeNetwork": 1, "Watersheds": 1}));
    // A file of points alone: one surface of them.
    let points = "<CgPoints><CgPoint name=\"1\">0 0 0</CgPoint><CgPoint name=\"2\">0 10 0</CgPoint><CgPoint name=\"3\">10 0 1</CgPoint><CgPoint name=\"4\">10 10 2</CgPoint><CgPoint name=\"5\">5 5</CgPoint></CgPoints>";
    let r = run(&mut s, "landxml_import", json!({"text": landxml(METRES, points), "position": "origin"}));
    assert_eq!(r["surfaces"][0]["made_from"], "points");
    assert_eq!(r["surfaces"][0]["points"], 4);
    assert_eq!(r["surfaces"][0]["area_m2"], 100.0);
}

fn temp(name: &str) -> String {
    std::env::temp_dir().join(format!("bimcraft-landxml-{}-{name}", std::process::id())).to_string_lossy().into_owned()
}

#[test]
fn export_then_import_round_trips_points_and_faces() {
    let mut s = Session::new();
    // A surface with points to the micron and a face given clockwise.
    let points =
        json!([[0, 0, 0], [10000.125, 0, 250.5], [10000.125, 8000.062, 1000], [0, 8000.062, 499.999], [4000.001, 3000.002, 2000.003]]);
    let triangles = json!([[0, 1, 4], [4, 2, 1], [2, 3, 4], [3, 0, 4]]);
    let made =
        run(&mut s, "toposurface", json!({"points": points, "triangles": triangles, "breaklines": [[0, 4, 2]], "name": "EG & <survey>"}));
    let before = surface_of(&s, &made["id"]);
    let path = temp("round.xml");
    let out = run(&mut s, "landxml_export", json!({"path": path, "shared": false}));
    assert_eq!(out["surfaces"][0]["points"], 5);
    assert_eq!(out["surfaces"][0]["faces"], 4);
    let mut again = Session::new();
    let r = run(&mut again, "landxml_import", json!({"file": path, "position": "origin"}));
    let after = surface_of(&again, &r["surfaces"][0]["id"]);
    assert_eq!(after.name, "EG & <survey>");
    assert_eq!(after.points, before.points, "to the micron");
    // The faces in their order; the one given clockwise is written counter-clockwise, as the format's faces are.
    assert_eq!(after.triangles, vec![[0, 1, 4], [4, 1, 2], [2, 3, 4], [3, 0, 4]]);
    assert_eq!(after.breaklines, before.breaklines);
    // By the site's coordinates, the default: out and in again through the site lands where it was.
    run(
        &mut s,
        "georeference",
        json!({"eastings": 333_000_000.0, "northings": 7_394_000_000.0, "height": 760_000.0, "rotation": 30.0, "crs": "EPSG:31983"}),
    );
    run(&mut s, "landxml_export", json!({"path": path}));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("<CoordinateSystem name=\"EPSG:31983\" epsgCode=\"31983\"/>"), "{}", &text[..600]);
    let r = run(&mut s, "landxml_import", json!({"file": path, "position": "shared"}));
    assert_eq!(r["crs"]["epsg"], "31983");
    let back = surface_of(&s, &r["surfaces"][0]["id"]);
    for (a, b) in back.points.iter().zip(&before.points) {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 0.01), "{a:?}, not {b:?}");
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn export_writes_northing_first() {
    let mut s = Session::new();
    // A toposolid's ground and, when named, a floor's top go out too.
    let ground = run(
        &mut s,
        "toposolid",
        json!({"boundary": [[0, 0], [20000, 0], [20000, 10000], [0, 10000]], "points": [[0, 0, 0], [20000, 0, 2000], [20000, 10000, 2000], [0, 10000, 0]], "name": "Site"}),
    );
    let path = temp("north.xml");
    let out = run(&mut s, "landxml_export", json!({"path": path, "shared": false}));
    assert_eq!(out["surfaces"][0]["name"], "Site");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<LandXML xmlns=\"http://www.landxml.org/schema/LandXML-1.2\""),
        "{}",
        &text[..200]
    );
    assert!(text.contains("linearUnit=\"meter\""));
    assert!(text.contains("<Application name=\"BIMCraft\""));
    assert!(text.contains("<Surface name=\"Site\">") && text.contains("surfType=\"TIN\""));
    // The corner 20 m east and 0 north, 2 m up, is written northing first: "0 20 2".
    assert!(text.contains(">0 20 2</P>"), "{text}");
    assert!(text.contains(">10 20 2</P>") && text.contains(">10 0 0</P>") && text.contains(">0 0 0</P>"), "{text}");
    assert!(!text.contains(">20 0 2</P>"));
    // Read back, it is the ground's top.
    let mut again = Session::new();
    let r = run(&mut again, "landxml_import", json!({"file": path, "position": "origin"}));
    assert_eq!(r["surfaces"][0]["area_m2"], 200.0);
    assert_eq!(r["surfaces"][0]["top"], json!([0.0, 2000.0]));
    let t = surface_of(&again, &r["surfaces"][0]["id"]);
    let kept = again.model.toposurface_kept(&t);
    assert!((kept.height(crate::geom::P2(10_000.0, 5000.0)).unwrap() - 1000.0).abs() < 1e-6);
    // A floor, by its id; a wall is refused, and so is a project with no terrain.
    let floor = run(&mut s, "floor", json!({"boundary": [[0, 0], [6000, 0], [6000, 4000], [3000, 4000], [3000, 2000], [0, 2000]]}));
    let out = run(&mut s, "landxml_export", json!({"path": path, "ids": [floor["id"], ground["id"]], "shared": false}));
    assert_eq!(out["surfaces"].as_array().unwrap().len(), 2);
    let r = run(&mut again, "landxml_import", json!({"file": path, "position": "origin", "surfaces": [out["surfaces"][0]["name"]]}));
    assert_eq!(r["surfaces"][0]["area_m2"], 18.0, "an L of 18 m²");
    let wall = run(&mut s, "wall", json!({"points": [[0, 0], [5000, 0]]}));
    let e = refused(&mut s, "landxml_export", json!({"path": path, "ids": [wall["ids"][0]]}));
    assert!(e.contains("is a wall"), "{e}");
    let mut empty = Session::new();
    let e = refused(&mut empty, "landxml_export", json!({"path": path}));
    assert!(e.contains("no toposurface or toposolid to write"), "{e}");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn landxml_info_lists_a_files_surfaces_and_changes_nothing() {
    let mut s = Session::new();
    let before = run(&mut s, "elements", json!({}));
    let r = run(&mut s, "landxml_info", json!({"text": tent()}));
    assert_eq!(r["surfaces"].as_array().unwrap().len(), 1);
    let row = &r["surfaces"][0];
    assert_eq!(
        (row["name"].clone(), row["made_from"].clone(), row["points"].clone(), row["faces"].clone()),
        (json!("EG"), json!("tin"), json!(5), json!(4))
    );
    assert_eq!(row["breaklines"], 1);
    assert_eq!(row["top"], json!([100_000.0, 103_000.0]));
    assert_eq!((r["units"].clone(), r["units_named"].clone()), (json!("meter"), json!(true)));
    assert_eq!(r["crs"]["epsg"], "31983");
    assert_eq!(run(&mut s, "elements", json!({})), before);
    let e = refused(&mut s, "landxml_info", json!({"text": "<gml/>"}));
    assert!(e.contains("not a LandXML file"), "{e}");
}
