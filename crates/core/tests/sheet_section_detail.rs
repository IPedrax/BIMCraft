//! A detail of an elevation, on a sheet: its region in the middle of its frame, wherever along the elevation it was taken.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::render::{Drawing, Prim};
    use bimcraft_core::sheet;

    /// The right corner of a 10 m wall, 7 m along its south elevation, on an A3 sheet at 1:50.
    fn sheet_of_a_corner() -> Drawing {
        let mut s = Session::new();
        s.script(
            r#"wall {"points":[[0,0],[10000,0],[10000,5000],[0,5000]],"closed":true}
            elevation {"facing":"south","name":"South"}
            @corner = detail_view {"view":"South","region":[[7000,0],[11000,3000]]}
            scale {"view":"@corner","scale":50}
            family {"name":"Paper","category":"title_block","parameters":[{"name":"Sheet Width","kind":"length","value":420},{"name":"Sheet Height","kind":"length","value":297}],"types":{"A3":{}}}
            sheet {"number":"A1","name":"Details","title_block":"Paper: A3"}
            place {"sheet":"A1","view":"@corner","at":[200,150]}"#,
        )
        .unwrap();
        sheet::draw(&s.model, s.model.sheet_numbered("A1").unwrap()).unwrap()
    }

    #[test]
    fn a_detail_of_an_elevation_is_in_its_frame() {
        let d = sheet_of_a_corner();
        // Its picture has the wall in it: 3 m of the 4 m across, 300 of the 400 px.
        let Some(Prim::Image { width, height, rgba, .. }) = d.prims.iter().find(|p| matches!(p, Prim::Image { .. })) else {
            panic!("no picture")
        };
        let inked = |x: u32| {
            (0..*height).any(|y| {
                let i = ((y * width + x) * 4) as usize;
                rgba[i + 3] > 200 && rgba[i..i + 3].iter().any(|c| *c < 200)
            })
        };
        let columns: Vec<u32> = (0..*width).filter(|x| inked(*x)).collect();
        assert!(columns.len() > 250, "the wall shows: {} of {width} columns", columns.len());
        // Its levels' lines run across it, round the point it was placed at, 200 mm along the paper.
        let dashed = d.prims.iter().filter_map(|p| match p {
            Prim::Line { pts, dash: Some(_), .. } => Some(pts),
            _ => None,
        });
        let xs: Vec<f32> = dashed.flatten().map(|p| p.0).collect();
        assert!(!xs.is_empty() && xs.iter().any(|x| *x < 1_000.0) && xs.iter().any(|x| *x > 1_000.0), "{xs:?}");
    }
}
