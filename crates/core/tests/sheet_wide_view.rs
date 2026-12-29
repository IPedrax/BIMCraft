//! A section or elevation longer on paper than the largest picture is drawn whole on a sheet.
#[cfg(test)]
mod tests {
    use bimcraft_core::engine::Session;
    use bimcraft_core::render::{Drawing, Prim};
    use bimcraft_core::sheet;

    /// A building `long` mm by 4 m, its south elevation on an A0 sheet at 1:50.
    fn elevation(long: u32) -> Drawing {
        let mut s = Session::new();
        let mut family: serde_json::Value = serde_json::from_str(include_str!("fixtures/title_block.json")).unwrap();
        family["types"]["A0"] = serde_json::json!({"Sheet Width": 1189, "Sheet Height": 841});
        s.execute("family", &family).unwrap();
        s.script(&format!(
            r#"wall {{"points":[[0,0],[{long},0],[{long},4000],[0,4000]],"closed":true}}
            elevation {{"facing":"south","name":"South"}}
            scale {{"view":"South","scale":50}}
            sheet {{"number":"A1","name":"Elevation","title_block":"Test Title Block: A0"}}
            place {{"sheet":"A1","view":"South","at":[594,420]}}"#
        ))
        .unwrap();
        sheet::draw(&s.model, s.model.sheet_numbered("A1").unwrap()).unwrap()
    }

    /// The elevation's picture: its width, its height, and whether each of its columns has ink.
    fn picture(d: &Drawing) -> (u32, u32, Vec<bool>) {
        let mut found = d.prims.iter().filter_map(|p| match p {
            Prim::Image { width, height, rgba, .. } => Some((*width, *height, rgba)),
            _ => None,
        });
        let (w, h, rgba) = found.next().unwrap();
        assert!(found.next().is_none(), "one picture, however many parts it is drawn in");
        let inked = |x: u32| {
            (0..h).any(|y| {
                let i = ((y * w + x) * 4) as usize;
                rgba[i + 3] > 200 && rgba[i..i + 3].iter().any(|c| *c < 200)
            })
        };
        (w, h, (0..w).map(inked).collect())
    }

    #[test]
    fn a_long_elevation_is_whole_on_a_sheet() {
        // 45 m at 1:50 is 900 mm of paper, 4,500 pixels: past the largest picture, 4,096.
        let (w, _, inked) = picture(&elevation(45_000));
        assert!(w > 4_500, "{w} px");
        let (first, last) = (inked.iter().position(|i| *i).unwrap(), inked.iter().rposition(|i| *i).unwrap());
        assert!((4_480..=4_520).contains(&(last - first)), "both ends of the wall show: from {first} to {last} of {w}");
    }

    #[test]
    fn the_parts_of_a_long_elevation_join_without_a_seam() {
        let d = elevation(45_000);
        let Some(Prim::Image { width, height, rgba, .. }) = d.prims.iter().find(|p| matches!(p, Prim::Image { .. })) else {
            panic!("no picture")
        };
        // A plain wall: along the middle of its height every pixel between its ends is the same.
        let y = (0..*height)
            .find(|y| {
                let i = ((y * width + width / 4) * 4) as usize;
                rgba[i + 3] > 200 && rgba[i..i + 3].iter().any(|c| *c < 200)
            })
            .unwrap()
            + 100;
        let at = |x: u32| {
            let i = ((y * width + x) * 4) as usize;
            &rgba[i..i + 4]
        };
        let odd: Vec<u32> = (200..4_400).filter(|x| at(*x) != at(200)).collect();
        assert!(odd.is_empty(), "a line down the wall at {odd:?}");
    }
}
