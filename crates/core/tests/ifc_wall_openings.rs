//! Empty IFC wall openings stay in the wall's solids and quantities through import and export.

#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::geom::{P2, contains};
    use bimcraft_core::model::{Element, Id};
    use bimcraft_core::render::{self, Prim};
    use bimcraft_core::step::{self, V};
    use serde_json::{Value, json};
    use std::path::Path;

    // The wall runs north from (10000, 20000), on a storey 3000 mm above zero. The rectangular
    // opening crosses the wall at stations 1000–2000, from 500 to 2500 mm above the storey.
    fn fixture(schema: &str, related: bool, filled: bool) -> String {
        let (wall_type, opening_type, door_type) =
            if schema == "IFC4" { (",.STANDARD.", ",.OPENING.", ",.DOOR.,$,$") } else { ("", "", "") };
        let voids = if related { "#51=IFCRELVOIDSELEMENT('0000000000000000000006',$,$,$,#28,#50);" } else { "" };
        let door = if filled {
            format!(
                "#52=IFCLOCALPLACEMENT(#43,#4);
#53=IFCDOOR('0000000000000000000007',$,'Door',$,$,#52,$,$,2000.,1000.{door_type});
#54=IFCRELFILLSELEMENT('0000000000000000000008',$,$,$,#50,#53);"
            )
        } else {
            String::new()
        };
        format!(
            "ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Wall openings'),'2;1');
FILE_NAME('wall-openings.ifc','',(''),(''),'','','');
FILE_SCHEMA(('{schema}'));
ENDSEC;
DATA;
#1=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);
#2=IFCUNITASSIGNMENT((#1));
#3=IFCCARTESIANPOINT((0.,0.,0.));
#4=IFCAXIS2PLACEMENT3D(#3,$,$);
#5=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#4,$);
#6=IFCPROJECT('0000000000000000000001',$,'Wall openings',$,$,$,$,(#5),#2);
#7=IFCDIRECTION((0.,0.,1.));
#8=IFCDIRECTION((0.,1.,0.));
#9=IFCDIRECTION((0.,-1.,0.));
#10=IFCDIRECTION((1.,0.,0.));
#11=IFCCARTESIANPOINT((0.,0.,3000.));
#12=IFCAXIS2PLACEMENT3D(#11,$,$);
#13=IFCLOCALPLACEMENT($,#12);
#14=IFCBUILDINGSTOREY('0000000000000000000002',$,'Level 1',$,$,#13,$,$,.ELEMENT.,3000.);
#20=IFCCARTESIANPOINT((10000.,20000.,0.));
#21=IFCAXIS2PLACEMENT3D(#20,#7,#8);
#22=IFCLOCALPLACEMENT(#13,#21);
#23=IFCCARTESIANPOINT((2000.,0.));
#24=IFCAXIS2PLACEMENT2D(#23,$);
#25=IFCRECTANGLEPROFILEDEF(.AREA.,$,#24,4000.,200.);
#26=IFCEXTRUDEDAREASOLID(#25,#4,#7,3000.);
#27=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#26));
#28=IFCWALL('0000000000000000000003',$,'Wall',$,$,#22,#29,${wall_type});
#29=IFCPRODUCTDEFINITIONSHAPE($,$,(#27));
#30=IFCRELCONTAINEDINSPATIALSTRUCTURE('0000000000000000000004',$,$,$,(#28),#14);
#41=IFCCARTESIANPOINT((1500.,200.,500.));
#42=IFCAXIS2PLACEMENT3D(#41,$,$);
#43=IFCLOCALPLACEMENT(#22,#42);
#44=IFCAXIS2PLACEMENT3D(#3,#9,#10);
#45=IFCCARTESIANPOINT((0.,1000.));
#46=IFCAXIS2PLACEMENT2D(#45,$);
#47=IFCRECTANGLEPROFILEDEF(.AREA.,$,#46,1000.,2000.);
#48=IFCEXTRUDEDAREASOLID(#47,#44,#7,400.);
#49=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#48));
#50=IFCOPENINGELEMENT('0000000000000000000005',$,'Opening',$,$,#43,#55,${opening_type});
{voids}
{door}
#55=IFCPRODUCTDEFINITIONSHAPE($,$,(#49));
ENDSEC;
END-ISO-10303-21;
"
        )
    }

    fn open(path: &Path) -> (Session, Value) {
        let mut session = Session::new();
        let reply = session.execute("open", &json!({"path": path})).unwrap();
        (session, reply)
    }

    fn open_fixture(text: &str) -> (Session, Value) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wall-openings.ifc");
        std::fs::write(&path, text).unwrap();
        open(&path)
    }

    fn only_wall(session: &Session) -> Id {
        let mut walls = session.model.elements.with_guids().filter_map(|(id, _, e)| matches!(e, Element::Wall(_)).then_some(id));
        let wall = walls.next().expect("imported wall");
        assert!(walls.next().is_none());
        wall
    }

    fn assert_quantities(session: &mut Session, volume: f64, openings: f64) {
        let q = session.model.quantities(only_wall(session)).unwrap();
        assert!((q.volume / 1e9 - volume).abs() < 1e-6, "{q:?}");
        assert!((q.areas.openings / 1e6 - openings).abs() < 1e-6, "{q:?}");
        let walls = session.execute("elements", &json!({"category": "wall"})).unwrap();
        assert_eq!(walls["elements"][0]["volume_m3"], json!(volume), "{walls}");
        assert_eq!(walls["elements"][0]["openings_area_m2"], json!(openings), "{walls}");
    }

    fn assert_section_has_opening(session: &mut Session) {
        let wall = only_wall(session);
        // The section runs 13 mm off the wall's center line, between both faces.
        let x = 10013.0;
        let section = session.execute("section", &json!({"start": [x, 20000], "end": [x, 24000]})).unwrap()["id"].as_u64().unwrap();
        let view = render::section_fit(&session.model, section, 1200, 800);
        let drawing = render::section(&session.model, section, view);
        let filled = |y, z| {
            let at = view.mm(render::section_px(&session.model, section, view, [x, y, z]).unwrap());
            drawing.prims.iter().zip(&drawing.owners).any(|(prim, owner)| {
                *owner == Some(wall)
                    && matches!(prim, Prim::Fill { rings, .. } if rings.iter().filter(|r| {
                    let ring: Vec<P2> = r.iter().map(|p| view.mm(*p)).collect();
                    contains(&ring, at)
                }).count() % 2 == 1)
            })
        };
        assert!(!filled(21500.0, 4500.0), "the opening in the wall");
        assert!(filled(20500.0, 4500.0) && filled(22500.0, 4500.0), "wall on both sides");
        assert!(filled(21500.0, 3250.0) && filled(21500.0, 5750.0), "wall below and above the opening");
    }

    fn assert_exported_opening(path: &Path, schema: &str, filled: bool) {
        let file = step::parse(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(file.schema, schema);
        let (opening, _) = file.entities.iter().find(|(_, e)| e.name == "IFCOPENINGELEMENT").expect("exported opening");
        assert_eq!(file.entities.values().filter(|e| e.name == "IFCOPENINGELEMENT").count(), 1);
        let voids: Vec<_> = file.entities.values().filter(|e| e.name == "IFCRELVOIDSELEMENT").collect();
        assert_eq!(voids.len(), 1);
        let V::Ref(wall) = voids[0].args[4] else { panic!("void's wall reference") };
        assert_eq!(file.entities[&wall].name, "IFCWALL");
        assert_eq!(voids[0].args[5], V::Ref(*opening));
        let fills: Vec<_> = file.entities.values().filter(|e| e.name == "IFCRELFILLSELEMENT").collect();
        assert_eq!(fills.len(), usize::from(filled));
        if filled {
            assert_eq!(fills[0].args[4], V::Ref(*opening));
            let V::Ref(door) = fills[0].args[5] else { panic!("opening's door reference") };
            assert_eq!(file.entities[&door].name, "IFCDOOR");
        }
    }

    #[test]
    fn empty_wall_openings_cut_the_wall_and_survive_both_ifc_exports() {
        for schema in ["IFC2X3", "IFC4"] {
            let (mut reference, _) = open_fixture(&fixture(schema, false, false));
            assert_quantities(&mut reference, 2.4, 0.0);

            let (mut session, reply) = open_fixture(&fixture(schema, true, false));
            assert_eq!(reply["format"], schema);
            assert_eq!(reply["skipped"], json!([]), "{reply}");
            assert_quantities(&mut session, 2.0, 2.0);

            assert_section_has_opening(&mut session);
            let dir = tempfile::tempdir().unwrap();
            for output in ["IFC2X3", "IFC4"] {
                let path = dir.path().join(format!("{output}.ifc"));
                session.execute("export", &json!({"format": output.to_lowercase(), "path": path})).unwrap();
                assert_exported_opening(&path, output, false);
                let (mut reopened, reply) = open(&path);
                assert_eq!(reply["skipped"], json!([]), "{reply}");
                assert_quantities(&mut reopened, 2.0, 2.0);
                assert_section_has_opening(&mut reopened);
            }
        }
    }

    #[test]
    fn an_opening_filled_by_a_door_cuts_its_host_once() {
        let (mut session, reply) = open_fixture(&fixture("IFC4", true, true));
        assert_eq!(reply["skipped"], json!([]), "{reply}");
        assert_eq!(reply["elements"]["door"], 1, "{reply}");
        assert_quantities(&mut session, 2.0, 2.0);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("door.ifc");
        session.execute("save", &json!({"path": path})).unwrap();
        assert_exported_opening(&path, "IFC4", true);
    }

    #[test]
    fn an_open_shell_reports_which_opening_was_skipped() {
        let text = fixture("IFC4", true, false).replace(
            "#49=IFCSHAPEREPRESENTATION(#5,'Body','SweptSolid',(#48));",
            "#49=IFCSHAPEREPRESENTATION(#5,'Body','SurfaceModel',(#63));
#56=IFCCARTESIANPOINT((-500.,0.,0.));
#57=IFCCARTESIANPOINT((500.,0.,0.));
#58=IFCCARTESIANPOINT((500.,0.,2000.));
#59=IFCCARTESIANPOINT((-500.,0.,2000.));
#60=IFCPOLYLOOP((#56,#57,#58,#59));
#61=IFCFACEOUTERBOUND(#60,.T.);
#62=IFCFACE((#61));
#63=IFCSHELLBASEDSURFACEMODEL((#64));
#64=IFCOPENSHELL((#62));",
        );
        let (mut session, reply) = open_fixture(&text);
        let skipped = reply["skipped"].as_array().unwrap();
        assert!(
            skipped.iter().filter_map(Value::as_str).any(|note| {
                let note = note.to_ascii_lowercase();
                note.contains("openingelement #50") && note.split_once(':').is_some_and(|(_, why)| why.contains("closed"))
            }),
            "{reply}"
        );
        assert_quantities(&mut session, 2.4, 0.0);
    }

    #[test]
    fn the_opening_moves_with_its_wall_and_only_cuts_as_deep_as_its_body() {
        // The extrusion starts 100 mm outside the face. Stop halfway through the wall.
        let text = fixture("IFC4", true, false).replace("#44,#7,400.", "#44,#7,200.");
        let (mut session, reply) = open_fixture(&text);
        assert_eq!(reply["skipped"], json!([]), "{reply}");
        assert_quantities(&mut session, 2.2, 1.0);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recess.bimc");
        session.execute("save", &json!({"path": path})).unwrap();
        let (mut session, _) = open(&path);
        let wall = only_wall(&session);
        session.execute("move", &json!({"ids":[wall],"by":[5000,0]})).unwrap();
        assert_quantities(&mut session, 2.2, 1.0);
    }

    #[test]
    fn an_opening_that_misses_its_wall_is_reported() {
        let text = fixture("IFC4", true, false).replace("(1500.,200.,500.)", "(5500.,200.,500.)");
        let (mut session, reply) = open_fixture(&text);
        let skipped = reply["skipped"].as_array().unwrap();
        assert_eq!(skipped.len(), 1, "{reply}");
        assert!(skipped[0].as_str().unwrap().contains("IFCOPENINGELEMENT #50"), "{reply}");
        assert_quantities(&mut session, 2.4, 0.0);
    }

    #[test]
    fn a_triangular_opening_keeps_its_shape() {
        let text = fixture("IFC4", true, false).replace("IFCOPENINGELEMENT(", "IFCOPENINGSTANDARDCASE(").replace(
            "#47=IFCRECTANGLEPROFILEDEF(.AREA.,$,#46,1000.,2000.);",
            "#60=IFCCARTESIANPOINT((-500.,0.));
#61=IFCCARTESIANPOINT((500.,0.));
#62=IFCCARTESIANPOINT((0.,2000.));
#63=IFCPOLYLINE((#60,#61,#62,#60));
#47=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#63);",
        );
        let (mut session, reply) = open_fixture(&text);
        assert_eq!(reply["skipped"], json!([]), "{reply}");
        assert_quantities(&mut session, 2.2, 1.0);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("triangle.ifc");
        session.execute("save", &json!({"path": path})).unwrap();
        assert_exported_opening(&path, "IFC4", false);
        let (mut reopened, _) = open(&path);
        assert_quantities(&mut reopened, 2.2, 1.0);
    }

    #[test]
    fn overlapping_cuts_count_the_shared_volume_once() {
        // The second opening overlaps half of the first, which may be filled.
        for filled in [false, true] {
            let text = fixture("IFC4", true, filled).replace(
                "ENDSEC;\nEND-ISO",
                "#70=IFCCARTESIANPOINT((2000.,200.,500.));
#71=IFCAXIS2PLACEMENT3D(#70,$,$);
#72=IFCLOCALPLACEMENT(#22,#71);
#73=IFCOPENINGELEMENT('0000000000000000000009',$,'Second',$,$,#72,#55,$,.OPENING.);
#74=IFCRELVOIDSELEMENT('0000000000000000000010',$,$,$,#28,#73);
ENDSEC;
END-ISO",
            );
            let (mut session, reply) = open_fixture(&text);
            assert_eq!(reply["skipped"], json!([]), "{reply}");
            assert_quantities(&mut session, 1.8, 3.0);
        }
    }
}
