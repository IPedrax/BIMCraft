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
