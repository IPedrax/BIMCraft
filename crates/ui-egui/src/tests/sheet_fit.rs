//! The existing Place View control fits an unscaled 3D view to paper.
use super::*;

#[test]
fn place_view_fits_a_large_3d_view_above_the_sheet_title_block() {
    let mut h = app_at(
        &format!("{}\nwall {{\"points\": [[0,0],[60000,0],[60000,40000],[0,40000]], \"closed\": true}}", title_block_family()),
        0.05,
    );
    press(&mut h, "View");
    press(&mut h, "Sheet");
    // New Sheet: the title block picked, the project's first.
    press(&mut h, "OK");
    let page = ids(&h, "sheet")[0];
    assert_eq!(h.state().sheet, Sheet::Paper(page));
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    press(&mut h, "3D View: {3D}");
    let vp = ids(&h, "viewport");
    assert_eq!(vp.len(), 1);
    assert_eq!(field(&h, vp[0], "scale"), 200.0);
    let (frame, (x, y)) = bimcraft_core::sheet::frame(&h.state().session.model, vp[0]).unwrap();
    // A3 at 5 px a mm: the title block's border 10 mm in (50 to 2050 px across, 50 to 1435 down), its title box the bottom
    // right 180 by 50 mm (1150 to 2050 across, 1185 to 1435 down).
    let (w, hgt) = (frame.width as f32, frame.height as f32);
    assert!(x >= 50.0 && x + w <= 2050.0 && y >= 50.0 && y + hgt <= 1435.0, "the picture stays within the border: {x} {y} {w} {hgt}");
    assert!(y + hgt <= 1185.0, "the picture stays above the title box, its drawing area: {x} {y} {w} {hgt}");
    assert_eq!(h.state().sheet, Sheet::Paper(page));
    // The placed view disappears from the choices, completing the same journey as other views.
    press(&mut h, "View");
    press_in_panel(&mut h, "Sheet Composition", "Place View");
    assert!(h.query_by_label("3D View: {3D}").is_none());
}

/// A view the sheet has no room left for goes past the paper's edge, selected, and the status bar says so; one it has room for says
/// nothing of it.
#[test]
fn place_view_says_when_the_view_is_past_the_papers_edge() {
    // A sheet's paper is its title block's: an A3 whose title block draws nothing.
    let mut h = app_at(
        r#"wall {"points": [[0,0],[20000,0],[20000,14000],[0,14000]], "closed": true}
        family {"name":"Paper","category":"title_block","parameters":[{"name":"Sheet Width","kind":"length","value":420},{"name":"Sheet Height","kind":"length","value":297}],"types":{"A3":{}}}
        sheet {"number": "A1", "name": "Plans", "title_block": "Paper: A3"}"#,
        0.05,
    );
    let page = ids(&h, "sheet")[0];
    h.state_mut().open_sheet(Sheet::Paper(page));
    h.run();
    let mut said = Vec::new();
    for view in ["Floor Plan: Level 1", "Floor Plan: Level 2"] {
        press(&mut h, "View");
        press_in_panel(&mut h, "Sheet Composition", "Place View");
        press(&mut h, view);
        said.push(h.state().status.text.clone());
    }
    let vp = ids(&h, "viewport");
    assert_eq!(vp.len(), 2);
    assert!(!said[0].contains("past the paper"), "{said:?}");
    assert!(said[1].contains("Level 2") && said[1].contains("past the paper"), "{said:?}");
    assert_eq!(h.state().selection, vec![vp[1]]);
    assert!(!h.state().status.error, "it was placed: a note, not an error");
    // Zoom to Fit takes it in with the paper, and so finds it again once its scale is smaller.
    for scale in [100, 200] {
        h.state_mut().session.execute("modify", &json!({"id": vp[1], "scale": scale})).unwrap();
        h.run();
        shortcut(&mut h, "ZF");
        let window = h.ctx.content_rect();
        let corners = bimcraft_core::sheet::corners(&h.state().session.model, vp[1]).unwrap();
        for p in corners.into_iter().chain([P2(0.0, 0.0), P2(420.0, 297.0)]) {
            assert!(window.contains(h.state().screen(p)), "at 1 : {scale}, {p:?} is out of the view");
        }
    }
}
