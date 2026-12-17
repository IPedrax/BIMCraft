use bimcraft_core::engine::Session;
use serde_json::{Value, json};

fn run(s: &mut Session, command: &str, args: Value) -> Result<Value, String> {
    s.execute(command, &args).map_err(|why| format!("{command} {args}: {why}"))
}

#[test]
fn elements_filters_by_intersecting_3d_bounds_before_paging() -> Result<(), String> {
    let mut s = Session::new();
    let a = run(&mut s, "wall", json!({"points":[[0,0],[3000,0]]}))?["ids"][0].clone();
    let b = run(&mut s, "wall", json!({"points":[[0,1000],[3000,1000]]}))?["ids"][0].clone();
    run(&mut s, "wall", json!({"points":[[0,0],[3000,0]],"level":"Level 2"}))?;
    run(&mut s, "wall", json!({"points":[[4000,0],[7000,0]]}))?;
    let hits = run(
        &mut s,
        "elements",
        json!({
            "category":"walls","bounds":[[1000,-100,1000],[2000,1100,1000]],"limit":1,"offset":1,
        }),
    )?;
    assert_eq!(hits["count"], 2, "{hits}");
    assert_eq!(hits["returned"], 1);
    assert_eq!(hits["elements"][0]["id"], b);
    let narrow = run(&mut s, "elements", json!({"category":"wall","bounds":[[1000,0,1000],[1000,0,1000]]}))?;
    assert_eq!(narrow["count"], 1, "{narrow}");
    assert_eq!(narrow["elements"][0]["id"], a);

    let levels = run(&mut s, "elements", json!({"category":"level","bounds":[[0,0,0],[1000,1000,1000]]}))?;
    assert_eq!(levels["count"], 0);
    assert_eq!(levels["without_3d_bounds"], 2);
    let ordinary = run(&mut s, "elements", json!({"category":"wall"}))?;
    assert_eq!(ordinary["count"], 4);
    assert!(ordinary.get("without_3d_bounds").is_none());
    assert!(s.execute("elements", &json!({"bounds":[[2,0,0],[1,1,1]]})).is_err());
    Ok(())
}
