//! Projected-edge export through the same command used by CLI and MCP.

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use bimcraft_core::engine::Session;
    use hayro::hayro_syntax::{
        Pdf,
        content::{TypedIter, ops::TypedInstruction as Op},
    };
    use serde_json::{Value, json};

    fn export(s: &mut Session, dir: &Path, name: &str, format: &str, view: &str, flag: Option<bool>, raster: bool) -> Vec<u8> {
        let path = dir.join(format!("{name}.{format}"));
        let mut pdf = json!({"title": "Synthetic bay", "creator": "Test", "producer": "Test", "created": 1700000000, "raster": raster});
        if let Some(flag) = flag {
            pdf["vector_projected_edges"] = json!(flag);
        }
        s.execute("export", &json!({"path": path, "format": format, "view": view, "pdf": pdf, "page": {"dpi": 72}})).unwrap();
        fs::read(path).unwrap()
    }

    fn stroke_widths_mm(bytes: Vec<u8>) -> Vec<f64> {
        let pdf = Pdf::new(bytes).unwrap();
        assert_eq!(pdf.pages().len(), 1);
        let mut widths = Vec::new();
        let mut stack = Vec::new();
        let (mut width, mut scale) = (1.0, 1.0);
        let mut ops = TypedIter::new(pdf.pages()[0].page_stream().unwrap());
        while let Some(op) = ops.next() {
            match op {
                Op::SaveState(_) => stack.push((width, scale)),
                Op::RestoreState(_) => (width, scale) = stack.pop().unwrap(),
                // The sheet's paths use uniform scale; image transforms are scoped by q/Q.
                Op::Transform(t) => scale *= t.0.as_f64().hypot(t.1.as_f64()),
                Op::LineWidth(w) => width = w.0.as_f64(),
                Op::StrokePath(_) | Op::CloseAndStrokePath(_) => widths.push(width * scale * 25.4 / 72.0),
                _ => (),
            }
        }
        widths
    }

    #[test]
    fn only_opted_in_vector_pdf_sheets_trace_projection() {
        let mut s = Session::new();
        s.script(
            r#"
        roof {"extrusion":{"line":[[0,0],[8000,0]],"profile":[[-500,0],[3000,2000],[8500,0]],"from":0,"to":2700}}
        column {"at":[1200,700],"type":"Round 300"}
        component {"family":"Base Cabinet","at":[4200,900]}
        object_styles {"categories":{"roof":{"projection":12},"column":{"projection":13},"casework":{"projection":14}}}
        section {"name":"Projected Bay","start":[-900,-1000],"end":[8900,-1000]}
        sheet {"name":"Mixed views","title_block":"none"}
        place {"sheet":"A101","view":"Projected Bay","at":[120,150],"scale":50}
        place {"sheet":"A101","view":"Level 1","at":[315,150],"scale":100}
    "#,
        )
        .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let save = |s: &mut Session, name| {
            let path = dir.join(name);
            s.execute("save", &json!({"path": path})).unwrap();
            fs::read(path).unwrap()
        };
        let before = save(&mut s, "before.json");
        let omitted = export(&mut s, dir, "omitted", "pdf", "A101", None, false);
        // FNV-1a of the same command on the version before this feature: without the option the file is byte for byte the same.
        // A change meant to alter how a sheet is written changes it: since then the section's mark is a link to its view, and
        // the papers of the views lie under all of them.
        // Issue 1310 did too: the column's cut has the fill of the cut's union over its own, as its plan draws it.
        let hash = omitted.iter().fold(0xcbf29ce484222325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3));
        assert_eq!(hash, 0x77c6_6c1b_f430_6586);
        assert!(omitted == export(&mut s, dir, "off", "pdf", "A101", Some(false), false));
        let on = export(&mut s, dir, "on", "pdf", "A101", Some(true), false);
        let legacy = stroke_widths_mm(omitted);
        let traced = stroke_widths_mm(on);
        // The stock 1:50 model widths for roof, column and casework (pens 12, 13 and 14).
        for mm in [0.59, 0.83, 1.19] {
            let at_width = |w: &f64| (w - mm).abs() < 0.001;
            assert!(!legacy.iter().any(at_width) && traced.iter().any(at_width), "missing new {mm} mm stroke: {traced:?}");
        }
        for (format, view, raster) in [("png", "A101", false), ("pdf", "Projected Bay", false), ("pdf", "A101", true)] {
            let off = export(&mut s, dir, "other-off", format, view, None, raster);
            assert!(off == export(&mut s, dir, "other-on", format, view, Some(true), raster), "changed {format} {view} raster={raster}");
        }
        for value in [Value::Null, json!(1), json!("true")] {
            let path = dir.join("invalid.pdf");
            let err = s
                .execute("export", &json!({"path": path, "format": "pdf", "view": "A101", "pdf": {"vector_projected_edges": value}}))
                .unwrap_err();
            assert!(err.contains("vector_projected_edges") && err.contains("boolean"), "{err}");
            assert!(!path.exists());
        }
        assert!(before == save(&mut s, "after.json"));
    }
}
