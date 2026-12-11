//! The Coordination dialog through the Manage ribbon and the native file chooser's test seam.

use super::*;

#[test]
fn coordination_checks_a_pair_and_opens_a_bcf_topic() {
    let mut h = app(r#"
beam {"points":[[0,0],[4000,0]]}
pipe {"points":[[2000,-800],[2000,800]],"offset":-250}
"#);
    press(&mut h, "Manage");
    if h.query_by_label("Coordination").is_some() {
        press(&mut h, "Coordination");
    } else {
        from_list(&mut h, "Inquiry", "Coordination");
    }
    press(&mut h, "Run Clash Check");
    for _ in 0..500 {
        if h.query_by_label("1 clash").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    assert!(h.query_by_label("1 clash").is_some(), "{}", h.state().status.text);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("coordination.bcfzip");
    h.state_mut().session.execute("clash_export", &json!({"a":["beam"],"b":["pipe"],"path":path,"version":"3.0"})).unwrap();
    press(&mut h, "BCF Issues");
    press(&mut h, "Open BCF file");
    let tx = crate::dialog::BEGUN.with(|b| b.borrow_mut().pop()).expect("the open file dialog");
    tx.send(Some(vec![path])).unwrap();
    h.run();
    let topic = h.get_by_label_contains("beam ");
    topic.click();
    h.run();
    press(&mut h, "Open Viewpoint");
    assert_eq!(h.state().sheet, Sheet::View3D);
    assert!(h.state().active_3d().is_some());
    assert_eq!(h.state().selection.len(), 2);
}
